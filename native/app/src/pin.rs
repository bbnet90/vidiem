//! Follows a thing in a video, so that a text, a picture or an area stays on it.
use crate::{app::*, tr::*};
use egui::Rect;
use vidiem_core::model::*;
use vidiem_engine::{compositor::{Item, Layer, place}, media::Video, track::*};

/// What is moved along
#[derive(Clone)]
pub enum Pinned { /** A clip above the video, and the size of the project */ Clip { id: Id, video: Id }, Area { id: Id, area: Id } }
pub struct Way { what: Pinned, /** Second of the timeline where the box was drawn */ at: f64, list: Vec<(f64, Box2)> }

/// The visible part of a clip (0-1 of what is shown) to the upright source and back
fn to_source(c: &Clip, x: f64, y: f64) -> (f64, f64) {
    let k = c.crop.unwrap_or_default();
    let (x, y) = (if c.transform.flip_x { 1.0 - x } else { x }, if c.transform.flip_y { 1.0 - y } else { y });
    (k.left as f64 + x * (1.0 - k.left - k.right) as f64, k.top as f64 + y * (1.0 - k.top - k.bottom) as f64)
}
fn from_source(c: &Clip, x: f64, y: f64) -> (f64, f64) {
    let k = c.crop.unwrap_or_default();
    let (x, y) = ((x - k.left as f64) / ((1.0 - k.left - k.right) as f64).max(0.01), (y - k.top as f64) / ((1.0 - k.top - k.bottom) as f64).max(0.01));
    (if c.transform.flip_x { 1.0 - x } else { x }, if c.transform.flip_y { 1.0 - y } else { y })
}
/// Size of the box in parts of the source
fn wide(c: &Clip) -> (f64, f64) { let k = c.crop.unwrap_or_default(); ((1.0 - k.left - k.right) as f64, (1.0 - k.top - k.bottom) as f64) }

/// Looks through the clip forwards and backwards from `at` (seconds of the timeline). `from` and `to` are the ends that matter.
fn run(c: &Clip, s: &Source, at: f64, from: f64, to: f64, start: Box2) -> anyhow::Result<Vec<(f64, Box2)>> {
    let mut v = Video::open(&s.path)?;
    let last = (s.duration - 0.5 / s.fps.max(10.0)).max(0.0);
    let mut gray = |t: f64| -> anyhow::Result<Option<(usize, usize, Vec<u8>)>> { Ok(v.at(c.source_time(t).clamp(0.0, last), |_| true)?.map(|f| f.gray(180))) };
    let Some((w, h, d)) = gray(at)? else { anyhow::bail!("no picture") };
    let step = 1.0 / s.fps.clamp(10.0, 30.0);
    let mut list = vec![(at, Found { place: start, sure: 1.0 })];
    let no = || anyhow::anyhow!(t("The box is too small or outside of the picture."));
    let mut f = Follower::new(w, h, &d, start).ok_or_else(no)?;
    let mut n = 1;
    while at + n as f64 * step <= to { let t = at + n as f64 * step; if let Some((a, b, d)) = gray(t)? && (a, b) == (w, h) { list.push((t, f.step(&d))); } n += 1; }
    // Backwards second by second, because videos can only be read forwards
    let mut f = Follower::new(w, h, &d, start).ok_or_else(no)?;
    let per = (1.0 / step).round() as i64;
    let mut n = 1;
    while at - n as f64 * step >= from {
        let part: Vec<f64> = (n..n + per).map(|k| at - k as f64 * step).filter(|t| *t >= from).collect();
        let mut held = vec![];
        for t in part.iter().rev() { held.push(gray(*t)?); }
        for (t, g) in part.iter().zip(held.into_iter().rev()) { if let Some((a, b, d)) = g && (a, b) == (w, h) { list.push((*t, f.step(&d))); } }
        n += per;
    }
    list.sort_by(|a, b| a.0.total_cmp(&b.0));
    if list.iter().filter(|x| x.1.sure > 0.4).count() * 4 < list.len() { anyhow::bail!(t("It could not be followed. Draw the box around something with clear edges.")); }
    Ok(tidy(&list, 0.15, 0.002))
}

impl App {
    /// The video that lies under the chosen clip at the line
    pub fn below(&self, id: &str, time: f64) -> Option<Id> {
        let (t, _) = self.p.find(id)?;
        self.p.tracks[..t].iter().rev().filter(|t| !t.hidden && t.kind != TrackKind::Audio).flat_map(|t| &t.clips).find(|c| c.kind == ClipKind::Video && !c.off && c.start <= time && c.end() > time).map(|c| c.id.clone())
    }
    fn layer_of(&self, id: &str) -> Option<Layer> { self.preview.items.iter().find_map(|i| match i { Item::One(l) => Some(l), Item::Pair { from, to, .. } => from.iter().chain(to).find(|l| l.clip.id == id) }.filter(|l| l.clip.id == id)).cloned() }
    /// A box on the picture (0-1 of the project) was drawn around the thing
    pub fn pin_clip(&mut self, id: Id, r: Rect) {
        let at = self.time();
        let Some(video) = self.below(&id, at) else { return };
        let (Some(l), Some(over)) = (self.layer_of(&video), self.p.clip(&id).cloned()) else { return };
        let m = l.place(self.p.width as f64, self.p.height as f64);
        let det = m[0] * m[3] - m[1] * m[2];
        if det.abs() < 1e-6 { return; }
        let q = r.center();
        let (x, y) = (q.x as f64 * self.p.width as f64 - m[4], q.y as f64 * self.p.height as f64 - m[5]);
        let (u, v) = ((x * m[3] - y * m[2]) / det + 0.5, (y * m[0] - x * m[1]) / det + 0.5);
        let c = l.clip.clone();
        let (sx, sy) = to_source(&c, u, v);
        let (cw, ch) = wide(&c);
        let b = Box2 { x: sx as f32, y: sy as f32, w: (r.width() as f64 * self.p.width as f64 / m[0].hypot(m[1]) * cw) as f32, h: (r.height() as f64 * self.p.height as f64 / m[2].hypot(m[3]) * ch) as f32 };
        self.look(Pinned::Clip { id, video }, &c, at, over.start.max(c.start), over.end().min(c.end()), b);
    }
    pub fn pin_area(&mut self) {
        let at = self.time();
        let Some(c) = self.chosen().cloned() else { return };
        let Some(a) = c.areas.get(self.area).map(|a| a.now(c.source_time(at))) else { return };
        if at < c.start || at > c.end() { self.toast(t("Put the line on the clip first."), false); return; }
        let (x, y) = to_source(&c, a.x as f64, a.y as f64);
        let (cw, ch) = wide(&c);
        let b = Box2 { x: x as f32, y: y as f32, w: a.width * cw as f32, h: a.height * ch as f32 };
        self.look(Pinned::Area { id: c.id.clone(), area: a.id.clone() }, &c, at, c.start, c.end(), b);
    }
    fn look(&mut self, what: Pinned, c: &Clip, at: f64, from: f64, to: f64, b: Box2) {
        let Some(s) = self.p.source_of(c).cloned() else { return };
        self.player.stop();
        let c = c.clone();
        self.toast(t("Following it…"), false);
        self.post.run(move |post| post.say(match run(&c, &s, at, from, to - 0.001, b) { Ok(list) => Say::Pinned(Way { what, at, list }), Err(e) => Say::Bad(format!("{e:#}")) }));
    }
    pub fn pinned(&mut self, w: Way) {
        let (pw, ph) = (self.p.width as f64, self.p.height as f64);
        let near = w.list.iter().min_by(|a, b| (a.0 - w.at).abs().total_cmp(&(b.0 - w.at).abs())).map(|x| x.1);
        let Some(first) = near else { return };
        let done = self.edit(None, |p| {
            let ok = match &w.what {
                Pinned::Area { id, area } => p.clip(id).cloned().is_some_and(|c| {
                    let path: Vec<[f64; 4]> = w.list.iter().map(|(t, b)| { let (x, y) = from_source(&c, b.x as f64, b.y as f64); [c.source_time(*t), x, y, (b.w / first.w.max(1e-4)) as f64] }).collect();
                    p.update(&[id.clone()], |c| if let Some(a) = c.areas.iter_mut().find(|a| a.id == *area) { a.follow(path.clone()); })
                }),
                Pinned::Clip { id, video } => (|| {
                    let v = p.clip(video)?.clone();
                    let s = p.source_of(&v)?;
                    let size = (s.width as f64, s.height as f64);
                    // Where the thing is on the picture at that moment
                    let spot = |t: f64, b: &Box2| {
                        let q = Transform { x: v.value(KeyProperty::X, t), y: v.value(KeyProperty::Y, t), scale: v.value(KeyProperty::Scale, t), rotation: v.value(KeyProperty::Rotation, t), ..v.transform };
                        let m = place(&v, &q, size, pw, ph);
                        let (x, y) = from_source(&v, b.x as f64, b.y as f64);
                        ((m[4] + m[0] * (x - 0.5) + m[2] * (y - 0.5)) / pw, (m[5] + m[1] * (x - 0.5) + m[3] * (y - 0.5)) / ph)
                    };
                    let c = p.clip_mut(id)?;
                    let (x0, y0, k0) = (c.value(KeyProperty::X, w.at), c.value(KeyProperty::Y, w.at), c.value(KeyProperty::Scale, w.at));
                    let zero = spot(w.at, &first);
                    let mut keys = [vec![], vec![], vec![]];
                    for (t, b) in &w.list {
                        let n = spot(*t, b);
                        for (l, value) in keys.iter_mut().zip([x0 + n.0 - zero.0, y0 + n.1 - zero.1, k0 * (b.w / first.w.max(1e-4)) as f64]) { l.push(vidiem_core::model::Key { at: round(t - c.start), value: round(value), ease: Ease::Linear }); }
                    }
                    let grows = w.list.iter().any(|x| (x.1.w / first.w.max(1e-4) - 1.0).abs() > 0.08);
                    let [x, y, k] = keys;
                    c.keys.insert(KeyProperty::X, x);
                    c.keys.insert(KeyProperty::Y, y);
                    if grows { c.keys.insert(KeyProperty::Scale, k); }
                    Some(())
                })().is_some(),
            };
            p.changed = now_ms();
            ok
        });
        if done { self.toast(t("It now moves along."), false); }
    }
}
