//! Which clips are seen at a moment, with their values. Preview and export both use it.
use crate::compositor::{Between, Item, Layer, Mask, Picture, Raster, Steady};
use crate::media::Frame;
use crate::text::{shape, title, Moment};
use std::collections::HashMap;
use std::sync::Arc;
use vidiem_core::{model::*, words::part};

/// Where the pictures come from: the player gives what it has, the export waits for the right one.
pub trait Pictures {
    fn frame(&mut self, clip: &Clip, source: &Source, time: f64) -> Option<Arc<Frame>>;
    /// With the picture after it
    fn pair(&mut self, clip: &Clip, source: &Source, time: f64) -> (Option<Arc<Frame>>, Option<Arc<Frame>>) { (self.frame(clip, source, time), None) }
    fn mask(&mut self, _clip: &Clip, _source: &Source, _time: f64) -> Option<Arc<Mask>> { None }
    fn steady(&mut self, _clip: &Clip, _source: &Source, _time: f64) -> Option<Steady> { None }
}

pub struct Seen<'a> { pub clip: &'a Clip, /** The later side of a transition */ pub next: Option<&'a Clip>, pub progress: f32 }

/// Clips that are seen at a moment, bottom first. In a transition both sides are there.
pub fn seen(p: &Project, time: f64) -> Vec<Seen<'_>> {
    let mut out = vec![];
    for t in p.tracks.iter().filter(|t| t.kind != TrackKind::Audio && !t.hidden) {
        // The clip that begins last before this moment, and its neighbours because of transitions
        let n = t.clips.partition_point(|c| c.start <= time);
        for i in [n.wrapping_sub(1), n] {
            let Some(b) = t.clips.get(i) else { continue };
            let Some((a, half)) = i.checked_sub(1).and_then(|j| t.clips.get(j)).and_then(|a| half(a, b).map(|h| (a, h))) else { continue };
            if time >= b.start - half && time < b.start + half {
                out.push(Seen { clip: a, next: Some(b), progress: ((time - b.start + half) / (half * 2.0)) as f32 });
                break;
            }
        }
        if out.last().is_some_and(|s| s.next.is_some_and(|x| t.clips.iter().any(|c| c.id == x.id))) { continue; }
        if let Some(c) = n.checked_sub(1).map(|i| &t.clips[i]) && time < c.end() && !c.off { out.push(Seen { clip: c, next: None, progress: 0.0 }); }
    }
    out
}
/// Half the length of the transition between two clips
pub fn half(a: &Clip, b: &Clip) -> Option<f64> {
    let t = b.transition?;
    ((b.start - a.end()).abs() < 0.02 && !a.off && !b.off).then(|| t.duration.min(a.duration).min(b.duration) / 2.0)
}
/// The second of the file for a clip, also a little before and after it, for transitions.
pub fn frame_time(c: &Clip, s: &Source, time: f64) -> f64 {
    if s.kind == SourceKind::Image { return 0.0; }
    c.source_time(time).clamp(0.0, (s.duration - 0.5 / s.fps.max(10.0)).max(0.0))
}

/// Fewer pictures come from the file than the project shows
fn slowed(p: &Project, c: &Clip, s: &Source, at: f64) -> bool {
    let (a, b) = ((at - 0.01).max(c.start), (at + 0.01).min(c.end()));
    let v = ((c.source_time(b) - c.source_time(a)) / (b - a).max(1e-6)).abs();
    v < 0.995 && v * s.fps < p.fps * 0.99
}
/// The film was cut between these two: nothing moves from one to the other
fn other_scene(a: &Frame, b: &Frame) -> bool {
    let look = |f: &Frame| -> Vec<f32> {
        let q = f.plane(0);
        let wide = match (f.layout, f.deep) { (crate::media::Layout::Rgba, _) => 4, (_, true) => 2, _ => 1 };
        (0..27 * 48).map(|i| { let (x, y) = (((i % 48) * 2 + 1) * q.width as usize / 96, ((i / 48) * 2 + 1) * q.height as usize / 54); let o = y * q.stride + x * wide; if wide == 2 { u16::from_le_bytes([q.data[o], q.data[o + 1]]) as f32 * f.scale / 65535.0 } else { q.data[o + (wide / 4)] as f32 / 255.0 } }).collect()
    };
    let (a, b) = (look(a), look(b));
    let bars = |v: &[f32]| { let mut h = [0f32; 16]; for x in v { h[((x * 16.0) as usize).min(15)] += 1.0 / v.len() as f32; } h };
    let far: f32 = bars(&a).iter().zip(bars(&b)).map(|(x, y)| (x - y).abs()).sum::<f32>() / 2.0;
    let diff: f32 = a.iter().zip(&b).map(|(x, y)| (x - y).abs()).sum::<f32>() / a.len() as f32;
    diff > 0.1 && far > 0.35 || diff > 0.25
}

struct Drawn { style: TextStyle, shape: Option<Shape>, moment: Moment, size: (u32, u32), sharp: f32, picture: Arc<Raster>, used: u64 }
#[derive(Default)]
pub struct Scene { drawn: HashMap<Id, Drawn>, cuts: HashMap<Id, (Id, f64, f64, bool)>, count: u64 }

impl Scene {
    pub fn items(&mut self, p: &Project, time: f64, w: u32, h: u32, from: &mut dyn Pictures) -> Vec<Item> {
        self.count += 1;
        let mut out = vec![];
        for s in seen(p, time) {
            let a = self.layer(p, s.clip, time, w, h, from);
            match s.next {
                Some(n) => { let b = self.layer(p, n, time, w, h, from); out.push(Item::Pair { from: a, to: b, name: n.transition.map_or(TransitionName::Dissolve, |t| t.name), progress: s.progress }) }
                None => out.extend(a.map(Item::One)),
            }
        }
        let now = self.count;
        if now % 64 == 0 { self.drawn.retain(|_, d| d.used + 300 > now); if self.cuts.len() > 64 { self.cuts.clear(); } }
        out
    }
    pub fn layer(&mut self, p: &Project, c: &Clip, time: f64, w: u32, h: u32, from: &mut dyn Pictures) -> Option<Layer> {
        let at = time.clamp(c.start, c.end());
        let (into, left) = (at - c.start, c.end() - at);
        let v = |k| c.value(k, at);
        let transform = Transform { x: v(KeyProperty::X), y: v(KeyProperty::Y), scale: v(KeyProperty::Scale), rotation: v(KeyProperty::Rotation), ..c.transform };
        let start = c.anim_in.map_or(1.0, |a| (into / a.duration.max(1e-3)).min(1.0));
        let end = c.anim_out.map_or(0.0, |a| (1.0 - left / a.duration.max(1e-3)).max(0.0));
        let mut l = Layer { picture: None, clip: Arc::new(c.clone()), transform, opacity: v(KeyProperty::Opacity) as f32, into: start as f32, out: end as f32, aspect: None, cutout: None, steady: None, between: None };
        if c.areas.iter().any(|a| !a.path.is_empty()) { let s = c.source_time(at); let l2 = Arc::make_mut(&mut l.clip); l2.areas = c.areas.iter().map(|a| a.now(s)).collect(); }
        match c.kind {
            ClipKind::Audio => return None,
            ClipKind::Adjust => {}
            ClipKind::Text | ClipKind::Shape => l.picture = Some(Picture::Raster(self.draw(c, transform.scale, start, end, into, w, h)?)),
            ClipKind::Video | ClipKind::Image => {
                let s = p.source_of(c)?;
                let t = frame_time(c, s, time);
                if let Some(kind) = c.smooth && s.kind == SourceKind::Video && slowed(p, c, s, at) {
                    let (a, b) = from.pair(c, s, t);
                    let a = a?;
                    l.picture = Some(Picture::Frame(a.clone()));
                    if let Some(b) = b && b.time > a.time && b.time - a.time < 0.5 {
                        let k = (((t - a.time) / (b.time - a.time)) as f32).clamp(0.0, 1.0);
                        let known = self.cuts.get(&c.id).filter(|q| q.0 == s.id && (q.1, q.2) == (a.time, b.time)).map(|q| q.3);
                        let cut = known.unwrap_or_else(|| { let v = other_scene(&a, &b); self.cuts.insert(c.id.clone(), (s.id.clone(), a.time, b.time, v)); v });
                        if k > 0.98 || cut && k >= 0.5 { l.picture = Some(Picture::Frame(b)); }
                        else if k > 0.02 && !cut { l.between = Some(Between { next: Picture::Frame(b), at: k, flow: kind == Smooth::Flow }); }
                    }
                } else { l.picture = Some(Picture::Frame(from.frame(c, s, t)?)); }
                if s.height > 0 { l.aspect = Some(s.width as f32 / s.height as f32); }
                if c.cutout { l.cutout = from.mask(c, s, t); }
                if c.steady > 0.0 { l.steady = from.steady(c, s, t); }
            }
        }
        Some(l)
    }
    fn draw(&mut self, c: &Clip, scale: f64, start: f64, end: f64, into: f64, w: u32, h: u32) -> Option<Arc<Raster>> {
        let typed = match (c.anim_in, c.anim_out) {
            (Some(Animation { name: AnimationName::Typewriter, .. }), _) if start < 1.0 => start,
            (_, Some(Animation { name: AnimationName::Typewriter, .. })) => 1.0 - end,
            _ => 1.0,
        };
        // Sharp when enlarged, in steps so that a zoom does not draw it anew for every picture
        let sharp = if scale <= 1.0 { 1.0 } else { 2f64.powf((scale.log2() * 2.0).ceil() / 2.0).min(8.0) } as f32;
        let mut style = c.text.clone().unwrap_or_default();
        let (mut said, mut step) = (0, 1.0);
        if style.uses_words() {
            let p = part(&style, &c.words, into);
            (style.content, said) = (p.text, p.said);
            // Only what moves is drawn anew, at most 60 times in a second
            if style.motion.is_some() || style.plate.is_some() { let n = if style.motion == Some(WordMotion::Fill) { 30.0 } else { 14.0 }; step = (p.step * n).round() / n; }
        }
        let letters = if typed >= 1.0 || c.kind == ClipKind::Shape { usize::MAX } else { (typed * style.content.chars().filter(|c| *c != '\n').count() as f64) as usize };
        let moment = Moment { letters, said, step: step as f32 };
        if let Some(d) = self.drawn.get_mut(&c.id) && d.moment == moment && d.size == (w, h) && d.sharp == sharp && d.shape == c.shape && d.style == style { d.used = self.count; return Some(d.picture.clone()); }
        let r = if c.kind == ClipKind::Shape { shape(c.shape.as_ref()?, h as f32, sharp) } else { title(&style, w as f32, h as f32, sharp, moment) };
        let picture = Arc::new(r);
        self.drawn.insert(c.id.clone(), Drawn { style, shape: c.shape.clone(), moment, size: (w, h), sharp, picture: picture.clone(), used: self.count });
        Some(picture)
    }
}

/// Opens files itself and waits for the exact picture. For export and single pictures.
#[derive(Default)]
pub struct Exact { open: HashMap<Id, (crate::media::Video, Vec<Arc<Frame>>)>, pub failed: Vec<String> }
impl Pictures for Exact {
    fn frame(&mut self, c: &Clip, s: &Source, time: f64) -> Option<Arc<Frame>> {
        if !self.open.contains_key(&c.id) {
            match crate::media::Video::open(&s.path) {
                Ok(v) => { self.open.insert(c.id.clone(), (v, vec![])); }
                Err(e) => { let e = format!("{}: {e}", s.name); if !self.failed.contains(&e) { self.failed.push(e); } return None; }
            }
        }
        let (v, kept) = self.open.get_mut(&c.id)?;
        // The same picture again: photos, slow motion, or more pictures per second than the file has
        if let Some(f) = kept.iter().find(|f| s.kind == SourceKind::Image || time >= f.time - 1e-4 && time < f.until - 0.2 / v.fps) { return Some(f.clone()); }
        match v.at(time, |_| true) {
            Ok(Some(f)) => { if kept.len() > 1 { kept.remove(0); } kept.push(Arc::new(f)); }
            Ok(None) => {}
            Err(e) => { let e = format!("{}: {e}", s.name); if !self.failed.contains(&e) { self.failed.push(e); } }
        }
        kept.last().cloned()
    }
    fn pair(&mut self, c: &Clip, s: &Source, time: f64) -> (Option<Arc<Frame>>, Option<Arc<Frame>>) {
        let a = self.frame(c, s, time);
        let b = a.as_ref().filter(|a| a.until.is_finite()).and_then(|a| self.frame(c, s, a.until + 1e-3)).filter(|b| b.time > a.as_ref().unwrap().time + 1e-4);
        (a, b)
    }
}
impl Exact {
    /// Closes files of clips that are not needed any more
    pub fn keep(&mut self, needed: impl Fn(&str) -> bool) { self.open.retain(|id, _| needed(id)); }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Needs ffmpeg to make the test file
    #[test] fn slow_clips_get_pictures_between() {
        let f = std::env::temp_dir().join("vidiem-between-test.mp4");
        if !f.exists() && !std::process::Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc=s=320x180:r=10:d=1", "-f", "lavfi", "-i", "color=white:s=320x180:r=10:d=1", "-filter_complex", "concat=n=2", "-pix_fmt", "yuv420p"]).arg(&f).status().is_ok_and(|s| s.success()) { return; }
        let s = crate::media::probe(&f).unwrap();
        let mut p = Project::new("x", 320, 180, 40.0);
        let mut c = Clip::new(ClipKind::Video, Some(&s));
        (c.speed, c.duration, c.smooth) = (0.5, 4.0, Some(Smooth::Flow));
        p.sources = vec![s];
        p.tracks[0].clips = vec![c];
        let (mut scene, mut from) = (Scene::default(), Exact::default());
        let mut at = |p: &Project, t: f64| { let i = scene.items(p, t, 320, 180, &mut from); let Some(Item::One(l)) = i.into_iter().next() else { panic!("nothing at {t}") }; l.between.map(|b| (b.at * 100.0).round() / 100.0) };
        assert_eq!(at(&p, 0.25), Some(0.25));
        assert_eq!(at(&p, 0.3), Some(0.5));
        assert_eq!(at(&p, 0.4), None);
        // The film is cut at 1 s: nothing is made up from one side to the other
        assert_eq!(at(&p, 1.9), None);
        // Behind the last picture there is no next one
        assert_eq!(at(&p, 3.95), None);
        p.tracks[0].clips[0].speed = 1.0;
        assert_eq!(at(&p, 0.05), None);
        p.tracks[0].clips[0].speed = 0.5;
        p.tracks[0].clips[0].smooth = None;
        assert_eq!(at(&p, 0.3), None);
    }
}
