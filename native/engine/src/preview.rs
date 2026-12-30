//! The picture in the window: takes what the readers have, never waits, and says when it is not exact yet.
use crate::compositor::{Compositor, Item, Mask, Steady, Target};
use crate::media::Frame;
use crate::reader::Reader;
use crate::scene::{frame_time, seen, Pictures, Scene};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use vidiem_core::model::*;

pub type Wake = Arc<dyn Fn() + Send + Sync>;
/// Results of slow work on whole files, by source: masks and movement
pub trait Extras: Send + Sync {
    fn mask(&self, source: &Source, time: f64) -> Option<Arc<Mask>>;
    fn steady(&self, clip: &Clip, source: &Source, time: f64) -> Option<Steady>;
}
pub struct NoExtras;
impl Extras for NoExtras { fn mask(&self, _: &Source, _: f64) -> Option<Arc<Mask>> { None } fn steady(&self, _: &Clip, _: &Source, _: f64) -> Option<Steady> { None } }

pub struct Preview { pub compositor: Compositor, scene: Scene, live: Live, pub items: Vec<Item> }
struct Live { readers: HashMap<Id, (String, Reader)>, wake: Wake, rate: f64, exact: bool, extras: Arc<dyn Extras>, failed: Vec<String> }
impl Live {
    fn reader(&mut self, c: &Clip, s: &Source) -> &mut Reader {
        if self.readers.get(&c.id).is_some_and(|r| r.0 != s.path) { self.readers.remove(&c.id); }
        let wake = self.wake.clone();
        &mut self.readers.entry(c.id.clone()).or_insert_with(|| (s.path.clone(), Reader::new(s.path.clone(), Box::new(move || wake())))).1
    }
}
/// How fast the file runs for this clip while the timeline runs with `rate`
fn speed(c: &Clip, time: f64, rate: f64) -> f64 {
    if rate == 0.0 || c.kind != ClipKind::Video { return 0.0; }
    let at = time.clamp(c.start, (c.end() - 0.02).max(c.start));
    (c.source_time(at + 0.02) - c.source_time(at)) / 0.02 * rate
}
impl Pictures for Live {
    fn frame(&mut self, c: &Clip, s: &Source, time: f64) -> Option<Arc<Frame>> {
        let v = self.rate;
        let r = self.reader(c, s);
        let (f, right) = r.at(time, v);
        if let Some(e) = r.failed() { let e = format!("{}: {e}", s.name); if !self.failed.contains(&e) { self.failed.push(e); } }
        self.exact &= right;
        f
    }
    fn pair(&mut self, c: &Clip, s: &Source, time: f64) -> (Option<Arc<Frame>>, Option<Arc<Frame>>) {
        let v = self.rate;
        let r = self.reader(c, s);
        let (a, b, right) = r.pair(time, v);
        if let Some(e) = r.failed() { let e = format!("{}: {e}", s.name); if !self.failed.contains(&e) { self.failed.push(e); } }
        self.exact &= right;
        (a, b)
    }
    fn mask(&mut self, _: &Clip, s: &Source, time: f64) -> Option<Arc<Mask>> { self.extras.mask(s, time) }
    fn steady(&mut self, c: &Clip, s: &Source, time: f64) -> Option<Steady> { self.extras.steady(c, s, time) }
}

impl Preview {
    /// `wake` is called from other threads when a new picture has come.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, wake: Wake, extras: Arc<dyn Extras>) -> Self {
        Self { compositor: Compositor::new(device, queue), scene: Scene::default(), live: Live { readers: HashMap::new(), wake, rate: 0.0, exact: true, extras, failed: vec![] }, items: vec![] }
    }
    /// Draws the moment. The second value says whether every picture was the right one.
    pub fn draw(&mut self, p: &Project, time: f64, rate: f64, w: u32, h: u32) -> (Arc<Target>, bool) {
        self.live.exact = true;
        let mut from = Speeds { live: &mut self.live, project: p, time, rate };
        self.items = self.scene.items(p, time, w, h, &mut from);
        // What comes next is opened before it is needed
        if rate != 0.0 {
            let now: Vec<&str> = seen(p, time).iter().flat_map(|s| [Some(s.clip.id.as_str()), s.next.map(|n| n.id.as_str())]).flatten().collect();
            let mut soon: Vec<_> = p.tracks.iter().filter(|t| !t.hidden && t.kind != TrackKind::Audio).flat_map(|t| &t.clips).filter(|c| c.kind == ClipKind::Video && !c.off && !now.contains(&c.id.as_str())).filter_map(|c| {
                let (gap, edge) = if rate > 0.0 { (c.start - time, c.start) } else { (time - c.end(), c.end() - 1e-3) };
                (gap >= 0.0 && gap < 1.0 * rate.abs()).then_some((gap, edge, c))
            }).collect();
            // Fast playing over many short clips must not open dozens of files at once
            soon.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (_, edge, c) in soon.into_iter().take(6) { if let Some(s) = p.source_of(c) { let v = speed(c, edge, rate); self.live.reader(c, s).at(frame_time(c, s, edge), v); } }
        }
        // Standing still, a closed reader costs only its next start
        // While playing, what was passed is not needed again
        let most = Duration::from_millis(if rate == 0.0 { 4000 } else { 300 });
        self.live.readers.retain(|_, r| r.1.used.elapsed() < most);
        (self.compositor.draw(&self.items, w, h, colour(&p.background), time), self.live.exact)
    }
    pub fn take_failed(&mut self) -> Vec<String> { std::mem::take(&mut self.live.failed) }
    /// After files were found again
    pub fn forget(&mut self) { self.live.readers.clear(); self.items.clear(); self.scene = Scene::default(); }
}
struct Speeds<'a> { live: &'a mut Live, project: &'a Project, time: f64, rate: f64 }
impl Pictures for Speeds<'_> {
    fn frame(&mut self, c: &Clip, s: &Source, time: f64) -> Option<Arc<Frame>> { let _ = self.project; self.live.rate = speed(c, self.time, self.rate); self.live.frame(c, s, time) }
    fn pair(&mut self, c: &Clip, s: &Source, time: f64) -> (Option<Arc<Frame>>, Option<Arc<Frame>>) { self.live.rate = speed(c, self.time, self.rate); self.live.pair(c, s, time) }
    fn mask(&mut self, c: &Clip, s: &Source, time: f64) -> Option<Arc<Mask>> { self.live.mask(c, s, time) }
    fn steady(&mut self, c: &Clip, s: &Source, time: f64) -> Option<Steady> { self.live.steady(c, s, time) }
}
