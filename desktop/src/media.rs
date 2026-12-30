use crate::{fail, http::invalid, link::digest, platform, DATA};
use axum::{
    body::Bytes,
    extract::Path,
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;
use std::{fs, io, path::PathBuf};

pub const MAX_BYTES: usize = 100 * 1024 * 1024;

fn detect(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(b"\xff\xd8\xff") {
        return Some("jpg");
    }
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some("png");
    }
    if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        return Some("gif");
    }
    if b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP") {
        return Some("webp");
    }
    if b.get(4..8) == Some(b"ftyp") && b.len() >= 16 {
        return Some("mp4");
    }
    if b.starts_with(b"\x1aE\xdf\xa3") && b[..b.len().min(128)].windows(4).any(|s| s == b"webm") {
        return Some("webm");
    }
    None
}

fn mime(name: &str) -> Option<&'static str> {
    let (hash, ext) = name.split_once('.')?;
    if hash.len() != 64
        || !hash
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    {
        return None;
    }
    Some(match ext {
        "jpg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        _ => return None,
    })
}
pub fn path(name: &str) -> Option<PathBuf> {
    mime(name)?;
    Some(DATA.get()?.join("media").join(name))
}
pub fn valid(reference: &str) -> bool {
    reference.strip_prefix("asset:").and_then(mime).is_some()
}
pub fn check_files(deck: &crate::deck::Deck) -> io::Result<()> {
    for name in deck
        .pages
        .iter()
        .flat_map(|p| &p.items)
        .filter_map(|t| t.image.strip_prefix("asset:"))
    {
        if !path(name).is_some_and(|p| p.is_file()) {
            return Err(invalid(
                "No se encuentra el archivo multimedia. Vuelve a elegirlo.",
            ));
        }
    }
    Ok(())
}
fn persist(bytes: Bytes) -> io::Result<String> {
    let ext = detect(&bytes)
        .ok_or_else(|| invalid("Elige un archivo JPG, PNG, GIF, WebP, MP4 o WebM."))?;
    let name = format!("{}.{ext}", digest(&bytes));
    let dest = path(&name).unwrap();
    fs::create_dir_all(dest.parent().unwrap())?;
    let tmp = dest.with_extension(format!("{}.tmp", platform::random_token()?));
    let result = fs::write(&tmp, &bytes).and_then(|_| fs::rename(&tmp, &dest));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result?;
    Ok(name)
}
pub async fn upload(bytes: Bytes) -> Response {
    match tokio::task::spawn_blocking(move || persist(bytes)).await {
        Ok(Ok(name)) => Json(json!({"id":name})).into_response(),
        Ok(Err(e)) => fail(e),
        Err(_) => fail("No se pudo guardar el archivo multimedia."),
    }
}
pub async fn get_file(Path(name): Path<String>) -> Response {
    if let Some(file) = path(&name) {
        if let Ok(bytes) = tokio::fs::read(file).await {
            return ([(header::CONTENT_TYPE, mime(&name).unwrap())], bytes).into_response();
        }
    }
    StatusCode::NOT_FOUND.into_response()
}
// A transfer uses a separate authenticated TLS socket, never the button channel.
// Prefix the original bytes with their big-endian length; the client verifies the hash.
pub async fn transfer(
    app: &crate::App,
    token: String,
    name: String,
    mut w: impl tokio::io::AsyncWrite + Unpin,
) -> io::Result<()> {
    use tokio::io::AsyncWriteExt;
    let mut auth = app.auth.subscribe();
    let mut deck = app.deck.subscribe();
    let hash = digest(token.as_bytes());
    if *auth.borrow_and_update() != hash || !deck.borrow_and_update().1.references(&name) {
        return Err(invalid("not authorized"));
    }
    let mut f =
        tokio::fs::File::open(path(&name).ok_or_else(|| invalid("invalid media id"))?).await?;
    let size = f.metadata().await?.len();
    if !(1..=MAX_BYTES as u64).contains(&size) {
        return Err(invalid("invalid size"));
    }
    w.write_u32(size as u32).await?;
    let copy = tokio::io::copy(&mut f, &mut w);
    tokio::pin!(copy);
    loop {
        tokio::select! {
            result=&mut copy=>{result?;break;}
            _=auth.changed()=>return Err(invalid("revoked")),
            _=deck.changed()=>if !deck.borrow_and_update().1.references(&name){return Err(invalid("removed"))},
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restrict_names() {
        let hash = "a".repeat(64);
        for ext in ["jpg", "png", "gif", "webp", "mp4", "webm"] {
            assert!(valid(&format!("asset:{hash}.{ext}")))
        }
        for ext in ["txt", "/../phone", "jpg.exe", "html", "mp4/.."] {
            assert!(!valid(&format!("asset:{hash}.{ext}")))
        }
        assert!(!valid("asset:../identity.json"));
    }
    #[test]
    fn formats() {
        assert_eq!(detect(b"GIF89a"), Some("gif"));
        assert_eq!(detect(b"RIFF1234WEBP"), Some("webp"));
        assert_eq!(detect(b"\0\0\0\x18ftypisom1234"), Some("mp4"));
        assert_eq!(detect(b"\x1aE\xdf\xa3....webm"), Some("webm"));
        assert_eq!(detect(b"<html>"), None);
    }
}
