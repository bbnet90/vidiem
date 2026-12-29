//! Slow looks at whole files: how the camera shakes, and later who is in front.
use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use vidiem_core::model::*;
use vidiem_engine::{compositor::{Mask, Steady}, media::Video, preview::Extras, steady::*};

/// Movement of a source: picture times and moves. Several scenes are smoothed one by one.
struct Moves { times: Vec<f64>, moves: Vec<Move>, cuts: Vec<usize>, fps: f64 }
type Fixed = (Vec<Move>, f32);
#[derive(Default)]
pub struct Store { pub people: Arc<crate::people::People>, moves: Mutex<HashMap<Id, Arc<Moves>>>, smooth: Mutex<HashMap<(Id, i32), Arc<Vec<Fixed>>>>, asked: Mutex<HashMap<Id, f32>>, failed: Mutex<HashSet<Id>> }

impl Store {
    /// 0-1 while the file is looked through, None when nothing is running
    pub fn progress(&self, id: &str) -> Option<f32> { if self.moves.lock().contains_key(id) { None } else { self.asked.lock().get(id).copied() } }
    pub fn ask(self: &Arc<Self>, s: &Source, tell: impl Fn() + Send + 'static) {
        if self.moves.lock().contains_key(&s.id) || self.asked.lock().insert(s.id.clone(), 0.0).is_some() { return; }
        let (me, s) = (self.clone(), s.clone());
        std::thread::spawn(move || {
            match look(&s, |k| { me.asked.lock().insert(s.id.clone(), k); tell(); }) { Ok(m) => { me.moves.lock().insert(s.id.clone(), Arc::new(m)); } Err(_) => { me.failed.lock().insert(s.id.clone()); } }
            me.asked.lock().remove(&s.id);
            tell();
        });
    }
    /// Starts every look the project needs. True when nothing is missing any more.
    pub fn need(self: &Arc<Self>, p: &Project, time: f64, tell: impl Fn() + Send + Clone + 'static) -> bool {
        let mut all = self.people.need(p, time, tell.clone());
        for c in p.clips().filter(|c| c.steady > 0.0 && c.kind == ClipKind::Video) {
            let Some(s) = p.source_of(c) else { continue };
            if self.moves.lock().contains_key(&s.id) || self.failed(&s.id) { continue; }
            all = false;
            self.ask(s, tell.clone());
        }
        all
    }
    pub fn forget(&self, id: &str) { self.people.forget(id); self.moves.lock().remove(id); self.smooth.lock().retain(|k, _| k.0 != id); self.failed.lock().remove(id); }
    pub fn failed(&self, id: &str) -> bool { self.failed.lock().contains(id) }
}
fn look(s: &Source, mut tell: impl FnMut(f32)) -> anyhow::Result<Moves> {
    let mut v = Video::open(&s.path)?;
    let mut m = Moves { times: vec![], moves: vec![], cuts: vec![0], fps: s.fps.max(1.0) };
    let mut tr = Tracker::new();
    let mut last: Option<Gray> = None;
    while let Some(f) = v.next()? {
        let (w, h, d) = f.gray(180);
        let g = Gray { width: w, height: h, data: d };
        if let Some(l) = &last && is_cut(l, &g) { m.cuts.push(m.times.len()); tr = Tracker::new(); }
        last = Some(Gray { width: w, height: h, data: g.data.clone() });
        m.moves.push(tr.step(g));
        m.times.push(f.time);
        if m.times.len() % 30 == 0 { tell((f.time / s.duration.max(0.1)) as f32); }
    }
    Ok(m)
}
impl Extras for Store {
    fn mask(&self, s: &Source, time: f64) -> Option<Arc<Mask>> { self.people.mask(s, time) }
    fn steady(&self, c: &Clip, s: &Source, time: f64) -> Option<Steady> {
        let m = self.moves.lock().get(&s.id)?.clone();
        let key = (s.id.clone(), (c.steady * 100.0).round() as i32);
        let known = self.smooth.lock().get(&key).cloned();
        let fixed = known.unwrap_or_else(|| {
            let v: Vec<Fixed> = m.cuts.iter().enumerate().map(|(n, a)| { let b = m.cuts.get(n + 1).copied().unwrap_or(m.moves.len()); let mut part = m.moves[*a..b].to_vec(); if let Some(f) = part.first_mut() { *f = Move::default(); } smooth(&part, m.fps, c.steady) }).collect();
            let v = Arc::new(v);
            self.smooth.lock().insert(key, v.clone());
            v
        });
        let n = m.times.partition_point(|t| *t <= time + 1e-4).saturating_sub(1);
        let part = m.cuts.partition_point(|a| *a <= n).saturating_sub(1);
        let (moves, zoom) = fixed.get(part)?;
        let k = moves.get(n - m.cuts[part])?;
        // The place in the file moves the other way than the content
        Some(Steady { x: -k.x, y: -k.y, turn: -k.turn, zoom: zoom * k.grow.exp() })
    }
}
