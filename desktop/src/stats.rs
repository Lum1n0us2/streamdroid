use base64::Engine;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    mem::size_of,
    time::{Duration, Instant},
};
use windows::{
    core::{w, PCWSTR, PWSTR},
    Media::Control::*,
    Storage::Streams::DataReader,
    Win32::{
        Foundation::{CloseHandle, FILETIME},
        System::{Performance::*, SystemInformation::*, Threading::*, WinRT::*},
        UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
    },
};

fn times() -> Option<(u64, u64)> {
    fn n(t: FILETIME) -> u64 {
        ((t.dwHighDateTime as u64) << 32) + t.dwLowDateTime as u64
    }
    let (mut i, mut k, mut u) = Default::default();
    unsafe { GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u)) }.ok()?;
    Some((n(i), n(k) + n(u)))
}
fn foreground() -> Option<String> {
    unsafe {
        let mut id = 0;
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut id));
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?;
        let mut data = [0u16; 1024];
        let mut len = data.len() as u32;
        let ok = QueryFullProcessImageNameW(
            h,
            PROCESS_NAME_FORMAT(0),
            PWSTR(data.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(h);
        ok.ok()?;
        let s = String::from_utf16_lossy(&data[..len as usize]);
        Some(s.rsplit('\\').next()?.to_owned())
    }
}
fn ram() -> Option<u32> {
    let mut mem = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    unsafe { GlobalMemoryStatusEx(&mut mem) }.ok()?;
    Some(mem.dwMemoryLoad)
}
struct Gpu {
    query: isize,
    counter: isize,
}
impl Drop for Gpu {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.query);
        }
    }
}
impl Gpu {
    fn new() -> Option<Self> {
        unsafe {
            let mut query = 0;
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 {
                return None;
            }
            let mut g = Self { query, counter: 0 };
            if PdhAddEnglishCounterW(
                query,
                w!("\\GPU Engine(*)\\Utilization Percentage"),
                0,
                &mut g.counter,
            ) != 0
            {
                return None;
            }
            PdhCollectQueryData(query);
            Some(g)
        }
    }
    // Sum process contributions per physical engine; report the busiest engine.
    fn sample(&self) -> Option<u32> {
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return None;
            }
            let (mut size, mut count) = (0, 0);
            PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut size, &mut count, None);
            if size == 0 || size > 16_000_000 {
                return None;
            }
            let mut buf = vec![0u64; (size as usize).div_ceil(8)];
            let p = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            if PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut size,
                &mut count,
                Some(p),
            ) != 0
            {
                return None;
            }
            let mut engines = HashMap::new();
            for item in std::slice::from_raw_parts(p, count as usize) {
                if item.FmtValue.CStatus > 1 {
                    continue;
                }
                let name = item.szName.to_string().ok()?;
                let engine = name.split_once("_luid_").map(|x| x.1).unwrap_or(&name);
                *engines.entry(engine.to_owned()).or_insert(0.0f64) +=
                    item.FmtValue.Anonymous.doubleValue;
            }
            Some(
                engines
                    .into_values()
                    .reduce(f64::max)?
                    .clamp(0., 100.)
                    .round() as u32,
            )
        }
    }
}
fn artwork(p: &GlobalSystemMediaTransportControlsSessionMediaProperties) -> Option<String> {
    let stream = p.Thumbnail().ok()?.OpenReadAsync().ok()?.get().ok()?;
    let size = stream.Size().ok()?;
    if !(1..=512_000).contains(&size) {
        return None;
    }
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0).ok()?).ok()?;
    if reader.LoadAsync(size as u32).ok()?.get().ok()? != size as u32 {
        return None;
    }
    let mut bytes = vec![0; size as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    let mime = if bytes.starts_with(&[0xff, 0xd8]) {
        "jpeg"
    } else if bytes.starts_with(b"\x89PNG") {
        "png"
    } else {
        return None;
    };
    Some(format!(
        "data:image/{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}
type Manager = GlobalSystemMediaTransportControlsSessionManager;
fn song(m: &Manager, previous: &Value) -> Option<Value> {
    let s = m.GetCurrentSession().ok()?;
    let p = s.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
    let title = p.Title().ok()?.to_string();
    let artist = p.Artist().ok()?.to_string();
    let playing = s.GetPlaybackInfo().ok()?.PlaybackStatus().ok()?
        == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
    let cover = if previous["title"] == title && previous["artist"] == artist {
        previous["cover"].clone()
    } else {
        json!(artwork(&p))
    };
    Some(json!({"title":title,"artist":artist,"playing":playing,"cover":cover}))
}
pub fn start(app: crate::App) {
    let (tx, rx) = tokio::sync::watch::channel(Value::Null);
    std::thread::spawn(move || {
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        let mut manager = None;
        loop {
            let m =
                manager.get_or_insert_with(|| Manager::RequestAsync().and_then(|r| r.get()).ok());
            let next = m
                .as_ref()
                .and_then(|m| song(m, &tx.borrow()))
                .unwrap_or(Value::Null);
            if m.is_none() {
                manager = None
            }
            tx.send_replace(next);
            std::thread::sleep(Duration::from_millis(1500));
        }
    });
    std::thread::spawn(move || {
        let mut prev = times();
        let gpu = Gpu::new();
        let mut auto_page: Option<String> = None;
        let mut unmatched_since: Option<Instant> = None;
        loop {
            let now = times();
            let cpu = prev.zip(now).and_then(|((i, t), (j, u))| {
                let total = u.checked_sub(t)?;
                if total == 0 {
                    return None;
                }
                Some((100 * total.saturating_sub(j.saturating_sub(i)) / total).min(100))
            });
            prev = now;
            let exe = foreground().unwrap_or_default();
            let deck = app.deck.borrow();
            let mut page = deck.1.automatic(&exe).map(str::to_owned);
            if page.is_some() {
                auto_page = page.clone();
                unmatched_since = None;
            } else if deck.1.return_delay > 0 {
                let delay = deck.1.return_delay;
                if auto_page.is_some() {
                    let since = *unmatched_since.get_or_insert_with(Instant::now);
                    if since.elapsed() >= Duration::from_secs(delay as u64) {
                        page = deck.1.pages.first().map(|p| p.id.clone());
                        auto_page = None;
                        unmatched_since = None;
                    }
                }
            }
            drop(deck);
            app.stats.send_replace(json!({"type":"stats","cpu":cpu,"ram":ram(),"gpu":gpu.as_ref().and_then(Gpu::sample),"song":*rx.borrow(),"page":page}));
            std::thread::sleep(Duration::from_millis(1200));
        }
    });
}
