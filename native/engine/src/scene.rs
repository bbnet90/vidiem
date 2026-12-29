//! Which clips are seen at a moment, with their values. Preview and export both use it.
use crate::compositor::{Item, Layer, Mask, Picture, Raster, Steady};
use crate::media::Frame;
use crate::text::{shape, title, Moment};
use std::collections::HashMap;
use std::sync::Arc;
use vidiem_core::model::*;

/// Where the pictures come from: the player gives what it has, the export waits for the right one.
pub trait Pictures {
    fn frame(&mut self, clip: &Clip, source: &Source, time: f64) -> Option<Arc<Frame>>;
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

struct Drawn { style: TextStyle, words: Vec<Word>, shape: Option<Shape>, moment: Moment, size: (u32, u32), sharp: f32, picture: Arc<Raster>, used: u64 }
#[derive(Default)]
pub struct Scene { drawn: HashMap<Id, Drawn>, count: u64 }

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
        if now % 64 == 0 { self.drawn.retain(|_, d| d.used + 300 > now); }
        out
    }
    pub fn layer(&mut self, p: &Project, c: &Clip, time: f64, w: u32, h: u32, from: &mut dyn Pictures) -> Option<Layer> {
        let at = time.clamp(c.start, c.end());
        let (into, left) = (at - c.start, c.end() - at);
        let v = |k| c.value(k, at);
        let transform = Transform { x: v(KeyProperty::X), y: v(KeyProperty::Y), scale: v(KeyProperty::Scale), rotation: v(KeyProperty::Rotation), ..c.transform };
        let start = c.anim_in.map_or(1.0, |a| (into / a.duration.max(1e-3)).min(1.0));
        let end = c.anim_out.map_or(0.0, |a| (1.0 - left / a.duration.max(1e-3)).max(0.0));
        let mut l = Layer { picture: None, clip: Arc::new(c.clone()), transform, opacity: v(KeyProperty::Opacity) as f32, into: start as f32, out: end as f32, aspect: None, cutout: None, steady: None };
        if c.areas.iter().any(|a| !a.path.is_empty()) { let s = c.source_time(at); let l2 = Arc::make_mut(&mut l.clip); l2.areas = c.areas.iter().map(|a| a.now(s)).collect(); }
        match c.kind {
            ClipKind::Audio => return None,
            ClipKind::Adjust => {}
            ClipKind::Text | ClipKind::Shape => l.picture = Some(Picture::Raster(self.draw(c, transform.scale, start, end, into, w, h)?)),
            ClipKind::Video | ClipKind::Image => {
                let s = p.source_of(c)?;
                let t = frame_time(c, s, time);
                l.picture = Some(Picture::Frame(from.frame(c, s, t)?));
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
        let style = c.text.clone().unwrap_or_default();
        let letters = if typed >= 1.0 || c.kind == ClipKind::Shape { usize::MAX } else { (typed * style.content.chars().filter(|c| *c != '\n').count() as f64) as usize };
        let said = if style.highlight.is_some() { c.words.iter().filter(|x| x.at <= into).count() } else { 0 };
        let moment = Moment { letters, said };
        if let Some(d) = self.drawn.get_mut(&c.id) && d.moment == moment && d.size == (w, h) && d.sharp == sharp && d.shape == c.shape && d.style == style && d.words == c.words { d.used = self.count; return Some(d.picture.clone()); }
        let r = if c.kind == ClipKind::Shape { shape(c.shape.as_ref()?, h as f32, sharp) } else { title(&style, &c.words, w as f32, h as f32, sharp, moment) };
        let picture = Arc::new(r);
        self.drawn.insert(c.id.clone(), Drawn { style, words: c.words.clone(), shape: c.shape.clone(), moment, size: (w, h), sharp, picture: picture.clone(), used: self.count });
        Some(picture)
    }
}

/// Opens files itself and waits for the exact picture. For export and single pictures.
#[derive(Default)]
pub struct Exact { open: HashMap<Id, (crate::media::Video, Option<Arc<Frame>>)>, pub failed: Vec<String> }
impl Pictures for Exact {
    fn frame(&mut self, c: &Clip, s: &Source, time: f64) -> Option<Arc<Frame>> {
        if !self.open.contains_key(&c.id) {
            match crate::media::Video::open(&s.path) {
                Ok(v) => { self.open.insert(c.id.clone(), (v, None)); }
                Err(e) => { let e = format!("{}: {e}", s.name); if !self.failed.contains(&e) { self.failed.push(e); } return None; }
            }
        }
        let (v, last) = self.open.get_mut(&c.id)?;
        // The same picture again: photos, slow motion, or more pictures per second than the file has
        if let Some(f) = last && (s.kind == SourceKind::Image || time >= f.time - 1e-4 && time < f.until - 0.2 / v.fps) { return last.clone(); }
        match v.at(time, |_| true) {
            Ok(Some(f)) => *last = Some(Arc::new(f)),
            Ok(None) => {}
            Err(e) => { let e = format!("{}: {e}", s.name); if !self.failed.contains(&e) { self.failed.push(e); } }
        }
        last.clone()
    }
}
impl Exact {
    /// Closes files of clips that are not needed any more
    pub fn keep(&mut self, needed: impl Fn(&str) -> bool) { self.open.retain(|id, _| needed(id)); }
}
