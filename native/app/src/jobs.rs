//! Slow work in other threads: small pictures, sound waves, reading files.
use crate::app::Say;
use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use parking_lot::{Condvar, Mutex};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use vidiem_core::model::*;
use vidiem_engine::{media::Video, sound};

type Key = (Id, i64);
struct Ask { key: Key, path: String, at: f64, exact: bool }
#[derive(Default)]
struct Queue { list: Vec<Ask>, known: HashSet<Key>, done: Vec<(Key, Option<ColorImage>)>, closed: bool }
struct Shared { queue: Mutex<Queue>, wake: Condvar }
/// Small pictures of the sources, made when they are first seen. The newest wish comes first.
pub struct Thumbs { shared: Arc<Shared>, ready: HashMap<Key, (TextureHandle, u64)>, count: u64 }
pub const THUMB: u32 = 72;
impl Thumbs {
    pub fn new(ctx: &Context) -> Self {
        let shared = Arc::new(Shared { queue: Mutex::default(), wake: Condvar::new() });
        for _ in 0..2 {
            let (s, ctx) = (shared.clone(), ctx.clone());
            std::thread::spawn(move || {
                let mut open: Option<(String, Video, f64)> = None;
                loop {
                    let a = { let mut q = s.queue.lock(); loop { if q.closed { return; } if let Some(a) = q.list.pop() { break a; } if open.is_some() && s.wake.wait_for(&mut q, std::time::Duration::from_secs(3)).timed_out() { open = None; } else if open.is_none() { s.wake.wait(&mut q); } } };
                    if open.as_ref().is_none_or(|o| o.0 != a.path) { open = Video::open(&a.path).ok().map(|v| (a.path.clone(), v, -1.0)); }
                    let mut picture = None;
                    if let Some((_, v, _)) = &mut open {
                        let f = if a.exact { v.at(a.at, |_| true).ok().flatten() } else { v.seek(a.at).ok().and_then(|_| v.next().ok().flatten()) };
                        if let Some(f) = f { let (w, h, d) = f.small(THUMB); picture = Some(ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &d)); }
                    }
                    s.queue.lock().done.push((a.key, picture));
                    ctx.request_repaint();
                }
            });
        }
        Self { shared, ready: HashMap::new(), count: 0 }
    }
    /// Takes what is finished. Once per picture of the window.
    pub fn poll(&mut self, ctx: &Context) {
        self.count += 1;
        let done = std::mem::take(&mut self.shared.queue.lock().done);
        for (k, p) in done { if let Some(p) = p { let t = ctx.load_texture("small", p, TextureOptions::LINEAR); self.ready.insert(k, (t, self.count)); } }
        if self.ready.len() > 3000 {
            let old = self.count.saturating_sub(300);
            let mut q = self.shared.queue.lock();
            self.ready.retain(|k, v| { let keep = v.1 > old; if !keep { q.known.remove(k); } keep });
        }
    }
    /// The picture at a second of the source. `step`: how exact it has to be; as long as it is missing, None.
    pub fn get(&mut self, s: &Source, at: f64, step: f64) -> Option<TextureHandle> {
        let n = if s.kind == SourceKind::Image { 0 } else { (at / step).floor() as i64 };
        // The step is part of the name: 1/64 second as the smallest unit
        let key = (s.id.clone(), n * (step * 64.0).round() as i64);
        if let Some(t) = self.ready.get_mut(&key) { t.1 = self.count; return Some(t.0.clone()); }
        let mut q = self.shared.queue.lock();
        if q.known.insert(key.clone()) { q.list.push(Ask { key, path: s.path.clone(), at: (n as f64 * step).min((s.duration - 0.05).max(0.0)), exact: step < 2.0 && s.width as u64 * s.height as u64 <= 1920 * 1200 }); self.shared.wake.notify_one(); }
        // Wishes that are no longer looked at must not pile up
        if q.list.len() > 400 { let old: Vec<_> = q.list.drain(..200).map(|a| a.key).collect(); for k in old { q.known.remove(&k); } }
        None
    }
    /// The pixels of one picture of the source, decoded here and now: small and only once per source
    pub fn picture(&mut self, s: &Source) -> Option<(u32, u32, Vec<u8>)> { let mut v = Video::open(&s.path).ok()?; v.seek((s.duration * 0.1).min(8.0)).ok()?; Some(v.next().ok()??.small(108)) }
    pub fn forget(&mut self, id: &str) { self.ready.retain(|k, _| k.0 != id); self.shared.queue.lock().known.retain(|k| k.0 != id); }
}
impl Drop for Thumbs { fn drop(&mut self) { self.shared.queue.lock().closed = true; self.shared.wake.notify_all(); } }

/// Loudness over time of every source with sound
#[derive(Default)]
pub struct Waves { ready: Arc<Mutex<HashMap<Id, Arc<Vec<u8>>>>>, asked: HashSet<Id> }
impl Waves {
    pub fn get(&mut self, s: &Source, ctx: &Context) -> Option<Arc<Vec<u8>>> {
        if self.asked.insert(s.id.clone()) {
            let (ready, ctx, id, path) = (self.ready.clone(), ctx.clone(), s.id.clone(), s.path.clone());
            std::thread::spawn(move || {
                let give = |v: &[u8]| { ready.lock().insert(id.clone(), Arc::new(v.to_vec())); ctx.request_repaint(); true };
                if let Ok(v) = sound::peaks(&path, give) { give(&v); }
            });
        }
        self.ready.lock().get(&s.id).cloned()
    }
    pub fn forget(&mut self, id: &str) { self.asked.remove(id); self.ready.lock().remove(id); }
}

/// The way back from other threads to the window
#[derive(Clone)]
pub struct Post { pub to: crossbeam_channel::Sender<Say>, pub ctx: Context }
impl Post {
    pub fn say(&self, s: Say) { let _ = self.to.send(s); self.ctx.request_repaint(); }
    pub fn run(&self, f: impl FnOnce(&Post) + Send + 'static) { let p = self.clone(); std::thread::spawn(move || f(&p)); }
}
