//! Cutting people out takes about as long as the video itself, so it is done second by second in the
//! background, first where the line stands, and kept on the disk.
use miniz_oxide::{deflate::compress_to_vec, inflate::decompress_to_vec_with_limit};
use parking_lot::{Condvar, Mutex};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use vidiem_core::model::*;
use vidiem_engine::{compositor::Mask, media::Video, people::*};

const WORKERS: usize = 4;
/// Masks of one second of a file
struct Second { width: u32, height: u32, list: Vec<(f64, Vec<u8>)> }
type Key = (Id, i64);
#[derive(Default)]
struct Work { wanted: Vec<(Source, i64)>, busy: HashSet<Key>, failed: HashMap<Id, String>, running: usize }
#[derive(Default)]
pub struct People { ready: Mutex<HashMap<Key, Arc<Second>>>, open: Mutex<VecDeque<(Id, i64, usize, Arc<Mask>)>>, work: Mutex<Work>, wake: Condvar, last: Mutex<(i64, i64)> }

fn range(c: &Clip) -> (i64, i64) {
    if c.kind == ClipKind::Image { return (0, 0); }
    let (a, b) = (c.source_time(c.start), c.source_time(c.end() - 1e-3));
    ((a.min(b) - 0.05).max(0.0).floor() as i64, a.max(b).floor() as i64)
}
impl People {
    /// Seconds that are done and seconds that are needed
    pub fn progress(&self, c: &Clip) -> (usize, usize) { let Some(id) = &c.source else { return (0, 0) }; let (a, b) = range(c); let r = self.ready.lock(); ((a..=b).filter(|s| r.contains_key(&(id.clone(), *s))).count(), (b - a + 1) as usize) }
    pub fn failed(&self, id: &str) -> Option<String> { self.work.lock().failed.get(id).cloned() }
    /// Starts what the project needs. True when nothing is missing.
    pub fn need(self: &Arc<Self>, p: &Project, time: f64, tell: impl Fn() + Send + Clone + 'static) -> bool {
        let clips: Vec<&Clip> = p.clips().filter(|c| c.cutout && matches!(c.kind, ClipKind::Video | ClipKind::Image)).collect();
        if clips.is_empty() || kit().is_none() { return true; }
        let mut list: Vec<(f64, &Source, i64)> = vec![];
        {
            // Always this one first: the workers do the same
            let (w, r) = (self.work.lock(), self.ready.lock());
            for c in clips {
                let Some(s) = p.source_of(c) else { continue };
                if w.failed.contains_key(&s.id) { continue; }
                let (a, b) = range(c);
                let here = c.source_time(time.clamp(c.start, c.end()));
                let away = (c.start - time).max(time - c.end()).max(0.0);
                for n in a..=b {
                    if r.contains_key(&(s.id.clone(), n)) { continue; }
                    let d = n as f64 - here.floor();
                    list.push((away + if d < 0.0 { 1000.0 - d } else { d }, s, n));
                }
            }
        }
        if list.is_empty() { return true; }
        // The whole list only changes when the line or the project moves on
        let mark = (time.floor() as i64, p.changed as i64 ^ ((list.len() as i64) << 32));
        if std::mem::replace(&mut *self.last.lock(), mark) == mark { return false; }
        list.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut w = self.work.lock();
        w.wanted = list.into_iter().map(|(_, s, n)| (s.clone(), n)).collect();
        while w.running < WORKERS { w.running += 1; let (me, tell) = (self.clone(), tell.clone()); std::thread::spawn(move || me.labour(tell)); }
        self.wake.notify_all();
        false
    }
    /// The file behind this id is another one now
    pub fn forget(&self, id: &str) {
        let mut w = self.work.lock();
        w.failed.remove(id);
        w.wanted.retain(|x| x.0.id != id);
        self.ready.lock().retain(|k, _| k.0 != id);
        self.open.lock().retain(|o| o.0 != id);
        *self.last.lock() = (-1, -1);
    }
    fn labour(self: Arc<Self>, tell: impl Fn()) {
        // The window and the playing video come first
        unsafe { libc::setpriority(libc::PRIO_PROCESS, libc::syscall(libc::SYS_gettid) as libc::id_t, 15); }
        let mut tool: Option<Matter> = None;
        let mut video: Option<(String, Video)> = None;
        loop {
            let (s, n) = {
                let mut w = self.work.lock();
                loop {
                    match w.wanted.pop() {
                        Some((s, n)) => { let k = (s.id.clone(), n); if w.failed.contains_key(&s.id) || w.busy.contains(&k) || self.ready.lock().contains_key(&k) { continue; } w.busy.insert(k); break (s, n); }
                        // The model takes much memory: without work it is given back
                        None => if self.wake.wait_for(&mut w, std::time::Duration::from_secs(8)).timed_out() && w.wanted.is_empty() { w.running -= 1; return; }
                    }
                }
            };
            let r = kept(&s, n).map(Ok).unwrap_or_else(|| second(&s, n, &mut tool, &mut video));
            let mut w = self.work.lock();
            w.busy.remove(&(s.id.clone(), n));
            match r { Ok(m) => { self.ready.lock().insert((s.id.clone(), n), Arc::new(m)); } Err(e) => { video = None; w.failed.insert(s.id.clone(), format!("{e:#}")); } }
            drop(w);
            tell();
        }
    }
    pub fn mask(&self, s: &Source, time: f64) -> Option<Arc<Mask>> {
        let time = if s.kind == SourceKind::Image { 0.0 } else { time };
        let n = time.max(0.0).floor() as i64;
        let near = |n: i64| -> Option<(i64, usize, f64, Arc<Second>)> { let k = self.ready.lock().get(&(s.id.clone(), n))?.clone(); let (i, d) = k.list.iter().enumerate().map(|(i, m)| (i, (m.0 - time).abs())).min_by(|a, b| a.1.total_cmp(&b.1))?; Some((n, i, d, k)) };
        let mut best = near(n)?;
        // Next to the border of a second the closest mask may be on the other side
        if best.2 > 0.02 { for m in [n - 1, n + 1] { if let Some(b) = near(m) && b.2 < best.2 { best = b; } } }
        let (n, i, _, k) = best;
        let mut open = self.open.lock();
        if let Some(m) = open.iter().find(|o| o.0 == s.id && o.1 == n && o.2 == i) { return Some(m.3.clone()); }
        let size = (k.width * k.height) as usize;
        let data = decompress_to_vec_with_limit(&k.list[i].1, size).ok().filter(|d| d.len() == size)?;
        let m = Arc::new(Mask { width: k.width, height: k.height, data });
        open.push_back((s.id.clone(), n, i, m.clone()));
        if open.len() > 24 { open.pop_front(); }
        Some(m)
    }
}
fn second(s: &Source, n: i64, tool: &mut Option<Matter>, video: &mut Option<(String, Video)>) -> anyhow::Result<Second> {
    if tool.is_none() { *tool = Some(Matter::new(4)?); }
    if video.as_ref().is_none_or(|v| v.0 != s.path) { *video = Some((s.path.clone(), Video::open(&s.path)?)); }
    let (tool, v) = (tool.as_mut().unwrap(), &mut video.as_mut().unwrap().1);
    let (from, to) = (n as f64, (n + 1) as f64);
    let mut list: Vec<(f64, Mask)> = vec![];
    let mut f = v.at(from, |_| true)?;
    while let Some(p) = f {
        if p.time >= to - 1e-4 && !list.is_empty() { break; }
        // 30 masks a second are enough
        if list.last().is_none_or(|l| p.time - l.0 > 1.0 / 31.0) { list.push((p.time, tool.matte(&p, (s.width, s.height))?)); }
        if s.kind == SourceKind::Image { break; }
        f = v.next()?;
    }
    calm(&mut list);
    let Some((width, height)) = list.first().map(|l| (l.1.width, l.1.height)) else { return Ok(Second { width: 0, height: 0, list: vec![] }) };
    let m = Second { width, height, list: list.into_iter().map(|(t, m)| (t, compress_to_vec(&m.data, 3))).collect() };
    keep(s, n, &m);
    Ok(m)
}

fn folder() -> PathBuf { std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache")).join("vidiem/people") }
fn place(s: &Source, n: i64) -> Option<PathBuf> {
    use std::hash::{Hash, Hasher};
    let m = std::fs::metadata(&s.path).ok()?;
    let mut h = std::hash::DefaultHasher::new();
    (&s.path, m.len(), m.modified().ok()?, 1).hash(&mut h);
    Some(folder().join(format!("{:016x}", h.finish())).join(format!("{n}")))
}
fn keep(s: &Source, n: i64, m: &Second) {
    let Some(f) = place(s, n) else { return };
    let mut b = vec![];
    for v in [m.width, m.height, m.list.len() as u32] { b.extend(v.to_le_bytes()); }
    for (t, d) in &m.list { b.extend(t.to_le_bytes()); b.extend((d.len() as u32).to_le_bytes()); b.extend(d); }
    let _ = std::fs::create_dir_all(f.parent().unwrap()).and_then(|_| std::fs::write(f.with_extension("part"), b)).and_then(|_| std::fs::rename(f.with_extension("part"), &f));
}
fn kept(s: &Source, n: i64) -> Option<Second> {
    let b = std::fs::read(place(s, n)?).ok()?;
    let mut r = &b[..];
    fn take<'a>(r: &mut &'a [u8], n: usize) -> Option<&'a [u8]> { let (a, b) = r.split_at_checked(n)?; *r = b; Some(a) }
    let int = |r: &mut &[u8]| Some(u32::from_le_bytes(take(r, 4)?.try_into().ok()?));
    let (width, height, count) = (int(&mut r)?, int(&mut r)?, int(&mut r)?);
    if width > 2048 || height > 2048 || count > 200 { return None; }
    let mut list = vec![];
    for _ in 0..count { let t = f64::from_le_bytes(take(&mut r, 8)?.try_into().ok()?); let l = int(&mut r)? as usize; list.push((t, take(&mut r, l)?.to_vec())); }
    Some(Second { width, height, list })
}
/// Old masks go when there is more than about a gigabyte of them
pub fn tidy() {
    let Ok(d) = std::fs::read_dir(folder()) else { return };
    let mut v: Vec<(std::time::SystemTime, u64, PathBuf)> = d.flatten().filter_map(|e| { let t = e.metadata().ok()?.modified().ok()?; let n = std::fs::read_dir(e.path()).ok()?.flatten().filter_map(|f| f.metadata().ok()).map(|m| m.len()).sum(); Some((t, n, e.path())) }).collect();
    v.sort();
    let mut all: u64 = v.iter().map(|x| x.1).sum();
    for (_, n, p) in v { if all < 1 << 30 { break; } if std::fs::remove_dir_all(p).is_ok() { all -= n; } }
}

/// Looks where people are and gives the way of the picture: second of the clip, middle, jump
pub fn follow(c: &Clip, s: &Source, wide: bool, window: f32, mut go_on: impl FnMut(f32) -> bool) -> anyhow::Result<Vec<(f64, f32, bool)>> {
    use vidiem_engine::{reframe::*, steady::{Gray, is_cut}};
    let mut spot = Matter::new(8).ok();
    let mut v = Video::open(&s.path)?;
    let mut looks = vec![];
    let mut last: Option<Gray> = None;
    let mut known = 0.5;
    let step = if s.kind == SourceKind::Image { c.duration + 1.0 } else { 0.2 };
    let mut at = 0.0;
    let k = c.crop.unwrap_or_default();
    while at < c.duration {
        if !go_on((at / c.duration) as f32) { return Ok(vec![]); }
        if let Some(f) = v.at(c.source_time(c.start + at), |_| true)? {
            let (w, h, d) = f.gray(180);
            let cut = { let g = Gray { width: w, height: h, data: d.clone() }; let cut = last.as_ref().is_some_and(|l| is_cut(l, &g)); last = Some(g); cut };
            let (x, y, n) = match &mut spot { Some(m) => { let m = m.matte(&f, (s.width, s.height))?; middle(m.width as usize, m.height as usize, &m.data) } None => (0.5, 0.5, 0.0) };
            // Nobody there: the last place, or what has the most detail
            let (x, y) = if n > 0.004 { (x, y) } else if cut || looks.is_empty() { detail(w, h, &d) } else { (known, known) };
            let m = if wide { (x - k.left) / (1.0 - k.left - k.right) } else { (y - k.top) / (1.0 - k.top - k.bottom) }.clamp(0.0, 1.0);
            known = if n > 0.004 || cut || looks.is_empty() { if wide { x } else { y } } else { known };
            looks.push(Look { at, middle: m, cut });
        }
        at += step;
    }
    Ok(path(&looks, window))
}
