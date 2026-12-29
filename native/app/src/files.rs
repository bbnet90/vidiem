//! Saved projects and settings. Every file is written beside the old one first and then takes its place.
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use vidiem_core::model::*;

pub fn folder() -> PathBuf { std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")).join("vidiem") }
fn projects() -> PathBuf { folder().join("projects") }

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings { pub turkish: bool, /** The user's own key; only sent to OpenRouter */ pub key: String, pub model: String, pub speech: String, /** Captions through OpenRouter instead of on this computer */ pub online: bool, /** The speech model on this computer */ pub listen: String, /** The language model for the captions */ pub helper: String, pub export_short: u32, pub export_fps: f64, pub export_quality: u8, pub export_codec: u8, pub export_folder: String, pub sharp: u8, /** Play again from the start */ pub again: bool, /** Lines over the picture: 0 none, 1 thirds, 2 safe edge, 3 what phone apps cover */ pub lines: u8, /** Order of the files: 0 as added, 1 name, 2 length */ pub order: u8 }
impl Default for Settings {
    fn default() -> Self {
        let l = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty())).unwrap_or_default();
        Self { turkish: l.starts_with("tr"), key: String::new(), model: "openai/whisper-large-v3-turbo".into(), speech: String::new(), online: false, listen: "turbo".into(), helper: "anthropic/claude-haiku-5.5".into(), export_short: 1080, export_fps: 0.0, export_quality: 1, export_codec: 0, export_folder: String::new(), sharp: 0, again: false, lines: 0, order: 0 }
    }
}
impl Settings {
    pub fn load() -> Self { std::fs::read_to_string(folder().join("settings.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default() }
    pub fn save(&self) -> Result<()> { write(&folder().join("settings.json"), serde_json::to_string_pretty(self)?.as_bytes()) }
}
/// A look or text style that the user keeps for other projects
#[derive(Clone, Serialize, Deserialize)]
pub struct Mine { pub name: String, pub clip: Clip }
pub fn mine() -> Vec<Mine> { std::fs::read_to_string(folder().join("looks.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default() }
pub fn keep_mine(l: &[Mine]) -> Result<()> { write(&folder().join("looks.json"), serde_json::to_string(l)?.as_bytes()) }
/// Only the user can read what is written
pub fn write(path: &Path, data: &[u8]) -> Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let dir = path.parent().context("no folder")?;
    std::fs::create_dir_all(dir)?;
    // Every write has a name of its own: the project and its picture are written at the same time
    static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let part = dir.join(format!("{}.{}-{}.part", path.file_name().context("no name")?.to_string_lossy(), std::process::id(), COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&part)?;
    let done = f.write_all(data).and_then(|_| f.sync_data()).and_then(|_| std::fs::rename(&part, path));
    if done.is_err() { let _ = std::fs::remove_file(&part); }
    Ok(done?)
}
fn safe(id: &str) -> bool { !id.is_empty() && id.len() < 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') }
pub fn save(p: &Project) -> Result<()> { anyhow::ensure!(safe(&p.id), "bad project id"); write(&projects().join(format!("{}.json", p.id)), p.write().as_bytes()) }
pub fn save_cover(id: &str, png: &[u8]) { if safe(id) { let _ = write(&projects().join(format!("{id}.png")), png); } }
pub fn read(path: &Path) -> Result<Project> {
    let mut p = Project::read(&std::fs::read_to_string(path)?).map_err(|e| anyhow::anyhow!(e))?;
    if !safe(&p.id) { p.id = new_id(); }
    Ok(p)
}
pub struct Known { pub id: Id, pub path: PathBuf, pub cover: PathBuf, pub name: String, pub length: f64, pub changed: f64 }
pub fn list() -> Vec<Known> {
    let mut v: Vec<Known> = std::fs::read_dir(projects()).into_iter().flatten().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "json")).filter_map(|e| { let p = read(&e.path()).ok()?; Some(Known { cover: e.path().with_extension("png"), path: e.path(), length: p.duration(), changed: p.changed, name: p.name, id: p.id }) }).collect();
    v.sort_by(|a, b| b.changed.total_cmp(&a.changed));
    v
}
/// Into the folder "deleted", so that a mistake can be repaired by hand
pub fn remove(k: &Known) -> Result<()> { let d = folder().join("deleted"); std::fs::create_dir_all(&d)?; std::fs::rename(&k.path, d.join(format!("{}.json", k.id)))?; let _ = std::fs::remove_file(&k.cover); Ok(()) }
/// Where recordings and single pictures go
pub fn media() -> PathBuf { let d = folder().join("media"); let _ = std::fs::create_dir_all(&d); d }
