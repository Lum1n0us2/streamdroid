#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod actions;
mod deck;
mod link;
mod media;
mod platform;
mod stats;
mod tray;
mod http {
    pub fn invalid(s: impl Into<String>) -> std::io::Error {
        std::io::Error::new(std::io::ErrorKind::InvalidData, s.into())
    }
}
use axum::{
    extract::{DefaultBodyLimit, Request, State},
    http::{header, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use deck::Deck;
use serde_json::{json, Value};
use std::{
    fs, io,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, Mutex, OnceLock,
    },
    time::{Duration, Instant},
};
use tokio::sync::{watch, Semaphore};

const PHONE_PORT: u16 = 48156;
const EDITOR: &str = "127.0.0.1:48155";
const URL: &str = "http://127.0.0.1:48155";
const TEST_EDITOR: &str = "127.0.0.1:49355";
const TEST_PHONE: u16 = 49356;
static DATA: OnceLock<PathBuf> = OnceLock::new();
static WEB: include_dir::Dir = include_dir::include_dir!("$CARGO_MANIFEST_DIR/../web");
fn read(name: &str) -> io::Result<Vec<u8>> {
    fs::read(DATA.get().unwrap().join(name))
}
fn store(name: &str, data: &[u8]) -> io::Result<()> {
    let root = DATA.get().unwrap();
    let tmp = root.join(format!("{name}.tmp"));
    fs::write(&tmp, data)?;
    fs::rename(tmp, root.join(name))
}
struct Core {
    editor_address: &'static str,
    deck: watch::Sender<(u64, Deck)>,
    stats: watch::Sender<Value>,
    auth: watch::Sender<String>,
    pair: Mutex<link::Pairing>,
    input: Arc<Semaphore>,
    online: AtomicUsize,
    aspect: AtomicUsize,
    listening: AtomicBool,
    secret: String,
}
type App = Arc<Core>;
fn fail(e: impl std::fmt::Display) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({"error":e.to_string()})),
    )
        .into_response()
}
async fn protect(State(app): State<App>, req: Request, next: Next) -> Response {
    {
        let header = |h: &str| {
            req.headers()
                .get(h)
                .and_then(|s| s.to_str().ok())
                .unwrap_or("")
        };
        let api = req.uri().path().starts_with("/api/");
        if header("host") != app.editor_address
            || (api && header("x-streamdroid") != app.secret)
            || (req.method() == "POST"
                && header("origin") != format!("http://{}", app.editor_address))
        {
            return StatusCode::FORBIDDEN.into_response();
        }
    }
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    h.insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    h.insert(header::X_CONTENT_TYPE_OPTIONS, "nosniff".parse().unwrap());
    h.insert(header::CONTENT_SECURITY_POLICY,"default-src 'none'; script-src 'self'; connect-src 'self'; img-src 'self' data: blob:; media-src blob:; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'".parse().unwrap());
    res
}
async fn assets(State(app): State<App>, req: Request) -> Response {
    let path = match req.uri().path() {
        "/" => "index.html",
        s => s.trim_start_matches('/'),
    };
    let Some(f) = WEB.get_file(path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mime = match path.rsplit('.').next() {
        Some("js") => "text/javascript",
        Some("css") => "text/css",
        Some("svg") => "image/svg+xml",
        _ => "text/html; charset=utf-8",
    };
    if path == "index.html" {
        return (
            [(header::CONTENT_TYPE, mime)],
            f.contents_utf8()
                .unwrap()
                .replace("_LOCAL_KEY_", &app.secret),
        )
            .into_response();
    }
    ([(header::CONTENT_TYPE, mime)], f.contents()).into_response()
}
async fn editor(State(app): State<App>) -> Json<Value> {
    let d = app.deck.borrow();
    Json(json!({"deck":d.1,"rev":d.0,"startup":tray::startup_enabled(),"dry":actions::dry_run()}))
}
async fn status(State(app): State<App>) -> Json<Value> {
    let p = app.pair.lock().unwrap();
    let mut ips = Vec::new();
    if p.remaining() > 0 {
        ips = if_addrs::get_if_addrs()
            .unwrap_or_default()
            .iter()
            .filter_map(|a| match a.ip() {
                std::net::IpAddr::V4(ip) if !ip.is_loopback() && !ip.is_link_local() => {
                    Some(ip.to_string())
                }
                _ => None,
            })
            .collect();
    }
    Json(
        json!({"stats":*app.stats.borrow(),"online":app.online.load(Ordering::Relaxed)>0,"aspect":app.aspect.load(Ordering::Relaxed),"paired":!app.auth.borrow().is_empty(),"listening":app.listening.load(Ordering::Relaxed),"remaining":p.remaining(),"pending":p.status(),"ips":ips}),
    )
}
#[derive(serde::Deserialize)]
struct Save {
    rev: u64,
    deck: Deck,
}
async fn save(State(app): State<App>, Json(data): Json<Save>) -> Response {
    if let Err(e) = data
        .deck
        .validate()
        .and_then(|_| media::check_files(&data.deck))
    {
        return fail(e);
    }
    let mut error = None;
    let ok = app.deck.send_if_modified(|d| {
        if data.rev != d.0 {
            return false;
        }
        if let Err(e) = store("deck.json", &serde_json::to_vec(&data.deck).unwrap()) {
            error = Some(e);
            return false;
        }
        *d = (d.0 + 1, data.deck);
        true
    });
    if let Some(e) = error {
        return fail(e);
    }
    if !ok {
        return fail("Se guardó en otra ventana. Haz una copia de seguridad y actualiza la página.");
    }
    Json(json!({"rev":data.rev+1})).into_response()
}
async fn control(State(app): State<App>, Json(v): Json<Value>) -> Response {
    let mut p = app.pair.lock().unwrap();
    match v["op"].as_str().unwrap_or_default() {
        "arm" => {
            p.until = Some(Instant::now() + Duration::from_secs(120));
            p.pending = None;
        }
        "close" => {
            *p = Default::default();
        }
        "approve" | "deny" => {
            if p.remaining() == 0 || p.pending.is_none() || p.status()["id"] != v["id"] {
                return fail("La solicitud de conexión ha caducado.");
            }
            let req = p.pending.take().unwrap();
            let _ = req.reply.send(v["op"] == "approve");
        }
        "revoke" => {
            *p = Default::default();
            if let Err(e) = store("phone", b"") {
                return fail(e);
            }
            app.auth.send_replace(String::new());
        }
        "startup" => {
            if let Err(e) = tray::startup(v["enabled"] == true) {
                return fail(e);
            }
        }
        _ => return fail("Solicitud no válida."),
    }
    Json(json!({"ok":true})).into_response()
}
async fn run() -> io::Result<()> {
    let flag = |s: &str| std::env::args().any(|a| a == s);
    let isolated = flag("--test-instance");
    if isolated && std::env::var_os("STREAMDROID_DATA").is_none() {
        return Err(http::invalid("Set STREAMDROID_DATA for test runs."));
    }
    let local = isolated || flag("--local-only");
    let quiet = isolated || flag("--background");
    actions::set_dry_run(isolated || flag("--dry-run"));
    let editor_address = if isolated { TEST_EDITOR } else { EDITOR };
    let phone_port = if isolated { TEST_PHONE } else { PHONE_PORT };
    let listener = match tokio::net::TcpListener::bind(editor_address).await {
        Ok(l) => l,
        Err(e) if e.kind() == io::ErrorKind::AddrInUse && !isolated => {
            if !quiet {
                platform::open(URL)?;
            }
            return Ok(());
        }
        Err(e) => return Err(e),
    };
    let root = std::env::var_os("STREAMDROID_DATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join("StreamDroid")
        });
    fs::create_dir_all(&root)?;
    DATA.set(root).unwrap();
    let deck: Deck = match read("deck.json") {
        Ok(data) => Deck::from_saved(&data)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Deck::starter(),
        Err(e) => return Err(e),
    };
    deck.validate()?;
    let app = Arc::new(Core {
        editor_address,
        deck: watch::channel((1, deck)).0,
        stats: watch::channel(json!({"type":"stats"})).0,
        auth: watch::channel(
            String::from_utf8_lossy(&read("phone").unwrap_or_default()).into_owned(),
        )
        .0,
        pair: Default::default(),
        online: AtomicUsize::new(0),
        aspect: AtomicUsize::new(0),
        listening: AtomicBool::new(false),
        secret: platform::random_token()?,
        input: Arc::new(Semaphore::new(1)),
    });
    stats::start(app.clone());
    let mobile = app.clone();
    tokio::spawn(async move {
        if let Err(e) = link::listen(mobile.clone(), local, phone_port).await {
            mobile.listening.store(false, Ordering::Relaxed);
            eprintln!("Phone connection failed: {e}");
        }
    });
    let router = Router::new()
        .route("/api/editor", get(editor))
        .route("/api/default", get(|| async { Json(Deck::starter()) }))
        .route("/api/status", get(status))
        .route("/api/save", post(save))
        .route("/api/control", post(control))
        .route(
            "/api/media",
            post(media::upload).layer(DefaultBodyLimit::max(media::MAX_BYTES)),
        )
        .route("/api/media/{name}", get(media::get_file))
        .fallback(get(assets))
        .layer(DefaultBodyLimit::max(6_000_000))
        .layer(middleware::from_fn_with_state(app.clone(), protect))
        .with_state(app);
    if !isolated && !flag("--no-tray") {
        std::thread::spawn(tray::run);
    }
    if !quiet {
        let _ = platform::open(URL);
    }
    axum::serve(listener, router).await
}
#[tokio::main(worker_threads = 3)]
async fn main() {
    if let Err(e) = run().await {
        eprintln!("{e}");
        if !std::env::args().any(|s| s == "--no-tray") {
            tray::error(&e.to_string());
        }
        std::process::exit(1);
    }
}
