//! Downloads the speech models. A download that was stopped goes on where it was, and a file is only
//! used after its checksum was right.
use crate::tr::*;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use vidiem_engine::hear::*;

pub fn place(m: &Model) -> PathBuf { crate::files::folder().join("speech").join(m.file) }
pub fn here(m: &Model) -> bool { std::fs::metadata(place(m)).is_ok_and(|f| f.len() == m.bytes) }
pub fn model(id: &str) -> &'static Model { MODELS.iter().find(|m| m.id == id).unwrap_or(&MODELS[0]) }
fn part(to: &Path) -> PathBuf { to.with_extension("part") }
/// Also takes away what a stopped download left
pub fn remove(m: &Model) -> std::io::Result<()> { let p = place(m); let _ = std::fs::remove_file(part(&p)); std::fs::remove_file(p) }

pub fn get(m: &Model, stop: &AtomicBool, step: impl FnMut(f64)) -> Result<(), String> { load(&format!("{PLACE}{}", m.file), &place(m), m.bytes, m.sha256, stop, step) }
fn load(url: &str, to: &Path, bytes: u64, sum: &str, stop: &AtomicBool, mut step: impl FnMut(f64)) -> Result<(), String> {
    let bad = |e: &dyn std::fmt::Display| tf("The download did not work: {0}", e);
    std::fs::create_dir_all(to.parent().unwrap()).map_err(|e| bad(&e))?;
    let part = part(to);
    // One that was just stopped may still be busy with its last piece
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = loop {
        match ONE.try_lock() { Ok(g) => break g, Err(std::sync::TryLockError::Poisoned(g)) => break g.into_inner(), Err(_) if stop.load(Relaxed) => return Err(String::new()), Err(_) => std::thread::sleep(std::time::Duration::from_millis(50)) }
    };
    let mut f = std::fs::OpenOptions::new().read(true).append(true).create(true).open(&part).map_err(|e| bad(&e))?;
    let mut have = f.metadata().map_err(|e| bad(&e))?.len();
    if have > bytes { f.set_len(0).map_err(|e| bad(&e))?; have = 0; }
    if have < bytes {
        // No limit for the whole, only for the silence between two pieces
        let wait = Some(std::time::Duration::from_secs(30));
        let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).timeout_connect(wait).timeout_recv_response(wait).timeout_per_read(wait).build().into();
        let mut r = agent.get(url).header("Range", &format!("bytes={have}-")).call().map_err(|e| bad(&e))?;
        // A piece from another place would spoil everything that is there already
        let place = r.headers().get("Content-Range").and_then(|x| x.to_str().ok()).map(|x| x.starts_with(&format!("bytes {have}-")));
        match r.status().as_u16() { 206 if have == 0 && place.is_none() || place == Some(true) => {} 206 | 416 => { f.set_len(0).map_err(|e| bad(&e))?; return Err(bad(&t("the connection was lost. Try again, it goes on from here."))); } 200 => { f.set_len(0).map_err(|e| bad(&e))?; have = 0; } s => return Err(bad(&s)) }
        let mut from = r.body_mut().as_reader().take(bytes - have + 1);
        let mut b = vec![0; 1 << 17];
        loop {
            if stop.load(Relaxed) { return Err(String::new()); }
            let n = from.read(&mut b).map_err(|e| bad(&e))?;
            if n == 0 { break; }
            f.write_all(&b[..n]).map_err(|e| bad(&e))?;
            have += n as u64;
            step((have as f64 / bytes as f64).min(1.0));
        }
        if have < bytes { return Err(bad(&t("the connection was lost. Try again, it goes on from here."))); }
    }
    let mut h = Sha256::new();
    std::io::copy(&mut std::fs::File::open(&part).map_err(|e| bad(&e))?, &mut h).map_err(|e| bad(&e))?;
    let got: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if got != sum { let _ = std::fs::remove_file(&part); return Err(bad(&t("the file is damaged. Try again."))); }
    f.sync_data().and_then(|_| std::fs::rename(&part, to)).map_err(|e| bad(&e))
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A server for one file that knows ranges. `cut`: ends the first answer after so many bytes
    fn serve(data: Vec<u8>, cut: usize) -> String {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let a = l.local_addr().unwrap();
        std::thread::spawn(move || for (n, c) in l.incoming().enumerate() {
            let mut c = c.unwrap();
            let mut b = [0; 4096];
            let k = c.read(&mut b).unwrap();
            let q = String::from_utf8_lossy(&b[..k]).to_lowercase();
            let from: usize = q.split("bytes=").nth(1).and_then(|x| x.split('-').next()).and_then(|x| x.parse().ok()).unwrap_or(0);
            let body = &data[from..];
            let _ = write!(c, "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {from}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", data.len() - 1, data.len(), body.len());
            let _ = c.write_all(if n == 0 { &body[..cut.min(body.len())] } else { body });
        });
        format!("http://{a}/f")
    }
    #[test] fn goes_on_and_checks() {
        let d = std::env::temp_dir().join(format!("vidiem-fetch-{}", std::process::id()));
        let data: Vec<u8> = (0..700_000u32).map(|x| (x * 7 % 251) as u8).collect();
        let sum: String = Sha256::digest(&data).iter().map(|b| format!("{b:02x}")).collect();
        let (n, go) = (data.len() as u64, AtomicBool::new(false));
        let (url, to) = (serve(data.clone(), 300_000), d.join("a.bin"));
        assert!(load(&url, &to, n, &sum, &go, |_| ()).is_err());
        assert!(!to.exists() && std::fs::metadata(part(&to)).unwrap().len() > 0);
        let mut first = None;
        load(&url, &to, n, &sum, &go, |x| { first.get_or_insert(x); }).unwrap();
        assert!(first.unwrap() > 0.2, "it began again");
        assert_eq!(std::fs::read(&to).unwrap(), data);
        // A wrong file is never used and not kept
        let to = d.join("b.bin");
        assert!(load(&url, &to, n, "00", &go, |_| ()).is_err());
        assert!(!to.exists() && !part(&to).exists());
        // Stopped
        go.store(true, Relaxed);
        assert_eq!(load(&url, &to, n, &sum, &go, |_| ()), Err(String::new()));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
