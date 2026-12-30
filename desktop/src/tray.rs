use windows::{
    core::{w, HSTRING, PCWSTR},
    Win32::{
        Foundation::*,
        System::{LibraryLoader::GetModuleHandleW, Registry::*},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
};
const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NAME: PCWSTR = w!("StreamDroid");
const EVENT: u32 = WM_APP + 42;
pub fn startup_enabled() -> bool {
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN,
            NAME,
            RRF_RT_REG_SZ,
            None,
            None,
            None,
        )
        .is_ok()
    }
}
pub fn startup(on: bool) -> std::io::Result<()> {
    let r = unsafe {
        if on {
            let path = format!("\"{}\" --background\0", std::env::current_exe()?.display())
                .encode_utf16()
                .collect::<Vec<_>>();
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN,
                NAME,
                REG_SZ.0,
                Some(path.as_ptr() as _),
                (path.len() * 2) as u32,
            )
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME)
        }
    };
    r.ok().map_err(std::io::Error::other)
}
pub fn error(s: &str) {
    unsafe {
        MessageBoxW(None, &HSTRING::from(s), NAME, MB_OK | MB_ICONERROR);
    }
}
unsafe extern "system" fn callback(h: HWND, msg: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    if msg == EVENT {
        match b.0 as u32 {
            WM_LBUTTONUP => {
                let _ = crate::platform::open(crate::URL);
            }
            WM_RBUTTONUP => {
                if let Ok(m) = CreatePopupMenu() {
                    let _ = AppendMenuW(m, MF_STRING, 1, w!("Abrir editor"));
                    let _ = AppendMenuW(m, MF_STRING, 2, w!("Salir de StreamDroid"));
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    let _ = SetForegroundWindow(h);
                    let item =
                        TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, h, None);
                    let _ = DestroyMenu(m);
                    if item.0 == 1 {
                        let _ = crate::platform::open(crate::URL);
                    }
                    if item.0 == 2 {
                        PostQuitMessage(0);
                    }
                }
            }
            _ => {}
        }
        return LRESULT(0);
    }
    DefWindowProcW(h, msg, a, b)
}
pub fn run() {
    unsafe {
        let module = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW {
            hInstance: module.into(),
            lpfnWndProc: Some(callback),
            lpszClassName: NAME,
            ..Default::default()
        };
        RegisterClassW(&wc);
        let Ok(h) = CreateWindowExW(
            Default::default(),
            NAME,
            NAME,
            Default::default(),
            0,
            0,
            0,
            0,
            None,
            None,
            wc.hInstance,
            None,
        ) else {
            return;
        };
        let mut icon = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: h,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: EVENT,
            hIcon: LoadIconW(module, PCWSTR(1 as _))
                .or_else(|_| LoadIconW(None, IDI_APPLICATION))
                .unwrap_or_default(),
            ..Default::default()
        };
        for (p, c) in icon.szTip.iter_mut().zip("StreamDroid".encode_utf16()) {
            *p = c
        }
        let _ = Shell_NotifyIconW(NIM_ADD, &icon);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            DispatchMessageW(&msg);
        }
        let _ = Shell_NotifyIconW(NIM_DELETE, &icon);
        std::process::exit(0);
    }
}
