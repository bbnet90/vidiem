//! Saved projects and settings. Every file is written beside the old one first and then takes its place.
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use vidiem_core::model::*;

pub fn folder() -> PathBuf { std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")).join("vidiem") }
fn projects() -> PathBuf { folder().join("projects") }

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings { pub turkish: bool, /** The user's own key; only sent to OpenRouter */ pub key: String, pub model: String, pub speech: String, /** Captions through OpenRouter instead of on this computer */ pub online: bool, /** The speech model on this computer */ pub listen: String, /** The language model for the captions */ pub helper: String, pub export_short: u32, pub export_fps: f64, pub export_quality: u8, pub export_codec: u8, pub export_folder: String, pub sharp: u8, /** Play again from the start */ pub again: bool, /** Lines over the picture: 0 none, 1 thirds, 2 safe edge, 3 what phone apps cover */ pub lines: u8, /** Order of the files: 0 as added, 1 name, 2 length */ pub order: u8, /** Loudness while editing; the finished video does not change */ pub volume: f32, pub mute: bool }
impl Default for Settings {
    fn default() -> Self {
        let l = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty())).unwrap_or_default();
        Self { turkish: l.starts_with("tr"), key: String::new(), model: "openai/whisper-large-v3-turbo".into(), speech: String::new(), online: false, listen: "turbo".into(), helper: "anthropic/claude-haiku-5.5".into(), export_short: 1080, export_fps: 0.0, export_quality: 1, export_codec: 0, export_folder: String::new(), sharp: 0, again: false, lines: 0, order: 0, volume: 1.0, mute: false }
    }
}
/// A damaged file is put aside, so that the next save does not take away what can still be read by hand
fn kept<T: Default + serde::de::DeserializeOwned>(name: &str) -> T {
    let f = folder().join(name);
    let Ok(d) = std::fs::read(&f) else { return T::default() };
    serde_json::from_slice(&d).unwrap_or_else(|_| { let _ = std::fs::rename(&f, free(&folder(), name, "broken")); T::default() })
}
/// A file name that is not taken: nothing that was put aside earlier is overwritten
fn free(dir: &Path, name: &str, end: &str) -> PathBuf { (1..).map(|n| dir.join(if n == 1 { format!("{name}.{end}") } else { format!("{name}-{n}.{end}") })).find(|p| !p.exists()).unwrap_or_default() }
impl Settings {
    pub fn load() -> Self { kept("settings.json") }
    pub fn save(&self) -> Result<()> { write(&folder().join("settings.json"), serde_json::to_string_pretty(self)?.as_bytes()) }
}
/// A look or text style that the user keeps for other projects
#[derive(Clone, Serialize, Deserialize)]
pub struct Mine { pub name: String, pub clip: Clip }
pub fn mine() -> Vec<Mine> { kept("looks.json") }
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
/// Two threads may save: what was asked for later is never overwritten by something older
static LAST: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<Id, u64>>> = std::sync::LazyLock::new(Default::default);
pub fn turn() -> u64 { static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1); N.fetch_add(1, std::sync::atomic::Ordering::SeqCst) }
pub fn save_in_turn(p: &Project, turn: u64) -> Result<()> {
    let mut l = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if l.get(&p.id).is_some_and(|x| *x > turn) { return Ok(()); }
    save(p)?;
    l.insert(p.id.clone(), turn);
    Ok(())
}
const EVERY: f64 = 600_000.0;
const KEEP: usize = 12;
fn versions(id: &str) -> PathBuf { folder().join("versions").join(id) }
/// Earlier states of a project, the newest first, with the time in milliseconds
pub fn earlier(id: &str) -> Vec<(f64, PathBuf)> {
    if !safe(id) { return vec![]; }
    let mut v: Vec<(f64, PathBuf)> = std::fs::read_dir(versions(id)).into_iter().flatten().flatten().filter_map(|e| Some((e.path().file_stem()?.to_str()?.parse().ok()?, e.path()))).collect();
    v.sort_by(|a, b| b.0.total_cmp(&a.0));
    v
}
pub fn save(p: &Project) -> Result<()> {
    anyhow::ensure!(safe(&p.id), "bad project id");
    let to = projects().join(format!("{}.json", p.id));
    // Every ten minutes of work the state before is kept
    let old = earlier(&p.id);
    if to.exists() && old.first().is_none_or(|o| now_ms() - o.0 > EVERY) && let Ok(d) = std::fs::read(&to) && Project::read(&String::from_utf8_lossy(&d)).is_ok_and(|q| q.clips().next().is_some()) {
        if write(&versions(&p.id).join(format!("{:.0}.json", now_ms())), &d).is_ok() { for (_, f) in old.iter().skip(KEEP - 1) { let _ = std::fs::remove_file(f); } }
    }
    write(&to, p.write().as_bytes())
}
pub fn inside(f: &Path) -> bool { f.canonicalize().ok().zip(projects().canonicalize().ok()).is_some_and(|(f, d)| f.starts_with(d)) }
/// A project that is not in the list: deleted, or its file cannot be read
pub struct Gone { pub path: PathBuf, pub name: String, pub broken: bool }
pub fn gone() -> Vec<Gone> {
    let files = |d: PathBuf| std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect::<Vec<_>>();
    let mut v: Vec<Gone> = files(projects()).into_iter().filter(|f| read(f).is_err()).map(|path| Gone { name: path.file_name().unwrap_or_default().to_string_lossy().into(), path, broken: true }).collect();
    v.extend(files(folder().join("deleted")).into_iter().filter_map(|path| Some(Gone { name: read(&path).ok()?.name, path, broken: false })));
    v
}
/// Back into the list. A broken file is put aside and its last readable version takes its place.
pub fn bring_back(g: &Gone) -> Result<()> {
    let id = g.path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let to = projects().join(format!("{id}.json"));
    if g.broken {
        let p = earlier(&id).into_iter().find_map(|(_, f)| read(&f).ok()).context("no earlier version")?;
        std::fs::rename(&g.path, free(&projects(), &format!("{id}.json"), "broken"))?;
        return write(&to, p.write().as_bytes());
    }
    anyhow::ensure!(!to.exists(), "a project with this name is there already");
    std::fs::create_dir_all(projects())?;
    Ok(std::fs::rename(&g.path, to)?)
}
pub fn save_cover(id: &str, png: &[u8]) { if safe(id) { let _ = write(&projects().join(format!("{id}.png")), png); } }
pub fn read(path: &Path) -> Result<Project> {
    let mut p = Project::read(&std::fs::read_to_string(path)?).map_err(|e| anyhow::anyhow!(e))?;
    // In the list the file name counts: a copied file still has the id of the first one inside and would overwrite it
    if path.parent() == Some(&projects()) { p.id = path.file_stem().unwrap_or_default().to_string_lossy().into_owned(); }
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
pub fn remove(k: &Known) -> Result<()> { let d = folder().join("deleted"); std::fs::create_dir_all(&d)?; std::fs::rename(&k.path, free(&d, &k.id, "json"))?; let _ = std::fs::remove_file(&k.cover); Ok(()) }
/// Where recordings and single pictures go
pub fn media() -> PathBuf { let d = folder().join("media"); let _ = std::fs::create_dir_all(&d); d }

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn nothing_is_overwritten() {
        let d = std::env::temp_dir().join(format!("vidiem-files-{}", std::process::id()));
        // No other test of the program reads this
        unsafe { std::env::set_var("XDG_DATA_HOME", &d); }
        let mut p = Project::new("first", 1920, 1080, 30.0);
        p.id = "main".into();
        save(&p).unwrap();
        let (main, copy) = (projects().join("main.json"), projects().join("copy.json"));
        std::fs::copy(&main, &copy).unwrap();
        let mut q = read(&copy).unwrap();
        q.name = "second".into();
        save(&q).unwrap();
        assert_eq!((read(&main).unwrap().name.as_str(), read(&copy).unwrap().name.as_str()), ("first", "second"));
        for _ in 0..3 { save(&p).unwrap(); let l = list(); remove(l.iter().find(|k| k.id == "main").unwrap()).unwrap(); }
        assert_eq!(gone().len(), 3);
        for g in gone() { bring_back(&g).unwrap(); }
        assert_eq!(list().len(), 4);
        write(&folder().join("settings.json"), b"{\"key\": \"abc\", ").unwrap();
        assert!(Settings::load().key.is_empty());
        assert!(std::fs::read_to_string(folder().join("settings.json.broken")).unwrap().contains("abc"));
        std::fs::remove_dir_all(d).unwrap();
    }
}
