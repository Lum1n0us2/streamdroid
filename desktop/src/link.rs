use crate::{actions, http::invalid, platform, read, store, App};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    io,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    sync::{oneshot, Semaphore},
    time::timeout,
};
use tokio_rustls::{
    rustls::{
        pki_types::{CertificateDer, PrivatePkcs8KeyDer},
        ServerConfig,
    },
    TlsAcceptor,
};
type Writer = tokio::io::WriteHalf<tokio_rustls::server::TlsStream<TcpStream>>;
#[derive(Default)]
pub struct Pairing {
    pub until: Option<Instant>,
    pub pending: Option<Request>,
}
pub struct Request {
    pub id: String,
    pub code: String,
    pub ip: String,
    pub reply: oneshot::Sender<bool>,
}
impl Pairing {
    pub fn remaining(&self) -> u64 {
        self.until
            .map(|t| t.saturating_duration_since(Instant::now()).as_secs())
            .unwrap_or(0)
    }
    pub fn status(&self) -> Value {
        self.pending
            .as_ref()
            .filter(|r| self.remaining() > 0 && !r.reply.is_closed())
            .map(|r| json!({"code":r.code,"id":r.id,"ip":r.ip}))
            .unwrap_or(Value::Null)
    }
}
pub fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
async fn send(w: &mut (impl AsyncWrite + Unpin), v: &Value) -> io::Result<()> {
    let mut bytes = serde_json::to_vec(v)?;
    bytes.push(b'\n');
    timeout(Duration::from_secs(10), w.write_all(&bytes)).await??;
    Ok(())
}
async fn pair(
    app: &App,
    w: &mut Writer,
    cert: &str,
    ip: String,
    reader: &mut (impl tokio::io::AsyncBufRead + Unpin),
) -> io::Result<String> {
    let nonce = platform::random_token()?;
    let code = digest(format!("{cert}:{nonce}").as_bytes())[..8].to_uppercase();
    let id = platform::random_token()?;
    let (reply, answer) = oneshot::channel();
    let wait = {
        let mut p = app.pair.lock().unwrap();
        if p.remaining() == 0 || !p.status().is_null() {
            return Err(invalid("pairing closed"));
        }
        p.pending = Some(Request {
            id,
            code,
            ip,
            reply,
        });
        p.remaining()
    };
    send(w, &json!({"type":"compare","nonce":nonce})).await?;
    let approved = tokio::select! {
        r=timeout(Duration::from_secs(wait), answer)=>r?.unwrap_or(false),
        _=reader.fill_buf()=>false,
    };
    if !approved {
        return Err(invalid("not approved"));
    }
    let token = platform::random_token()?;
    let hash = digest(token.as_bytes());
    {
        let mut p = app.pair.lock().unwrap();
        if p.remaining() == 0 {
            return Err(invalid("expired"));
        }
        store("phone", hash.as_bytes())?;
        p.until = None;
        app.auth.send_replace(hash.clone());
    }
    send(w, &json!({"type":"paired","token":token})).await?;
    Ok(hash)
}
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
enum Hello {
    Pair,
    Login { token: String },
    Media { token: String, name: String },
}
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
enum Event {
    Ping,
    Screen { width: u32, height: u32 },
    Press { rev: u64, id: String, key: String },
}
struct Active(App);
impl Drop for Active {
    fn drop(&mut self) {
        self.0
            .online
            .fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
    }
}
async fn session(app: App, accept: TlsAcceptor, sock: TcpStream, cert: String) -> io::Result<()> {
    let ip = sock.peer_addr()?.ip().to_string();
    sock.set_nodelay(true)?;
    let tls = timeout(Duration::from_secs(6), accept.accept(sock)).await??;
    let (r, mut w) = tokio::io::split(tls);
    let mut reader = BufReader::new(r);
    let mut buf = vec![];
    let hello: Hello = serde_json::from_slice(
        &timeout(Duration::from_secs(6), read_line(&mut reader, &mut buf)).await??,
    )?;
    let hash = match hello {
        Hello::Pair => match pair(&app, &mut w, &cert, ip, &mut reader).await {
            Ok(h) => h,
            Err(e) => {
                send(&mut w, &json!({"type":"denied"})).await?;
                return Err(e);
            }
        },
        Hello::Login { token } => digest(token.as_bytes()),
        Hello::Media { token, name } => {
            return timeout(
                Duration::from_secs(180),
                crate::media::transfer(&app, token, name, w),
            )
            .await?
        }
    };
    let mut auth = app.auth.subscribe();
    if *auth.borrow_and_update() != hash {
        send(&mut w, &json!({"type":"revoked"})).await?;
        return Ok(());
    }
    let _active = Active(app.clone());
    app.online
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut deck = app.deck.subscribe();
    let mut stats = app.stats.subscribe();
    let mut last = Instant::now();
    let mut prev_cover = Value::Null;
    let mut need_deck = true;
    let mut need_stats = true;
    let mut last_action = Instant::now() - Duration::from_secs(1);
    loop {
        if *auth.borrow() != hash {
            return Ok(());
        }
        if last.elapsed() > Duration::from_secs(25) {
            return Ok(());
        }
        if need_deck {
            let data = {
                let d = deck.borrow_and_update();
                json!({"type":"deck","rev":d.0,"deck":d.1.public()})
            };
            send(&mut w, &data).await?;
            need_deck = false;
        }
        if need_stats {
            let mut data = stats.borrow_and_update().clone();
            let cover = data["song"]["cover"].clone();
            if prev_cover == cover {
                if let Some(obj) = data["song"].as_object_mut() {
                    obj.remove("cover");
                }
            } else {
                prev_cover = cover;
            }
            send(&mut w, &data).await?;
            need_stats = false;
        }
        tokio::select! {
            _=auth.changed()=>{send(&mut w,&json!({"type":"revoked"})).await?;return Ok(())},
            _=deck.changed()=>need_deck=true,
            _=stats.changed()=>need_stats=true,
            _=tokio::time::sleep(Duration::from_secs(10))=>{},
            line=read_line(&mut reader,&mut buf)=>{
                let event:Event=serde_json::from_slice(&line?)?;
                last=Instant::now();
                if let Event::Screen{width,height}=event{
                    if (1..=16000).contains(&width) && (1..=16000).contains(&height){
                        app.aspect.store((width as usize*1000/height as usize).clamp(1000,3000),std::sync::atomic::Ordering::Relaxed);
                    }
                }
                if let Event::Press{rev,id,key}=event{
                    let action={
                        let d=app.deck.borrow();
                        if d.0==rev && *auth.borrow()==hash && last_action.elapsed()>=Duration::from_millis(45){d.1.resolve(&id,&key)}else{None}
                    };
                    let ok=if let Some(a)=action{
                        last_action=Instant::now();
                        if let crate::actions::Action::PhoneApp{package}=&a{
                            send(&mut w,&json!({"type":"openapp","package":package})).await.is_ok()
                        }else{
                            let lock=app.input.clone();
                            if let Ok(permit)=lock.try_acquire_owned(){
                                tokio::task::spawn_blocking(move||{
                                    let _permit=permit;
                                    actions::execute(&a,&mut None).is_ok()
                                }).await.unwrap_or(false)
                            }else{false}
                        }
                    }else{false};
                    send(&mut w,&json!({"type":"ack","id":id,"ok":ok})).await?;
                }
            }
        }
    }
}
// Keep partial bytes across select! cancellation; never allocate an unbounded input line.
async fn read_line<R: tokio::io::AsyncBufRead + Unpin>(
    r: &mut R,
    buf: &mut Vec<u8>,
) -> io::Result<Vec<u8>> {
    loop {
        let chunk = r.fill_buf().await?;
        if chunk.is_empty() {
            return Err(invalid("disconnected"));
        }
        let end = chunk.iter().position(|c| *c == b'\n');
        let n = end.unwrap_or(chunk.len());
        if n + buf.len() > 2048 {
            return Err(invalid("oversized line"));
        }
        buf.extend_from_slice(&chunk[..n]);
        r.consume(n + usize::from(end.is_some()));
        if end.is_some() {
            return Ok(std::mem::take(buf));
        }
    }
}
pub async fn listen(app: App, local: bool, port: u16) -> io::Result<()> {
    let (der, key) = match read("identity.json") {
        Ok(bytes) => serde_json::from_slice::<(Vec<u8>, Vec<u8>)>(&bytes)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let c = rcgen::generate_simple_self_signed(vec!["streamdroid.local".to_owned()])
                .map_err(|e| invalid(e.to_string()))?;
            let pair = (c.cert.der().to_vec(), c.key_pair.serialize_der());
            store("identity.json", &serde_json::to_vec(&pair)?)?;
            pair
        }
        Err(e) => return Err(e),
    };
    let hash = digest(&der);
    let cfg = ServerConfig::builder_with_provider(
        tokio_rustls::rustls::crypto::ring::default_provider().into(),
    )
    .with_safe_default_protocol_versions()
    .map_err(|e| invalid(e.to_string()))?
    .with_no_client_auth()
    .with_single_cert(
        vec![CertificateDer::from(der)],
        PrivatePkcs8KeyDer::from(key).into(),
    )
    .map_err(|e| invalid(e.to_string()))?;
    let accept = TlsAcceptor::from(Arc::new(cfg));
    let server = TcpListener::bind((if local { "127.0.0.1" } else { "0.0.0.0" }, port)).await?;
    let limit = Arc::new(Semaphore::new(12));
    app.listening
        .store(true, std::sync::atomic::Ordering::Relaxed);
    loop {
        let (sock, _) = server.accept().await?;
        if let Ok(permit) = limit.clone().try_acquire_owned() {
            let (app, accept, hash) = (app.clone(), accept.clone(), hash.clone());
            tokio::spawn(async move {
                let _guard = permit;
                let _ = session(app, accept, sock, hash).await;
            });
        }
    }
}
