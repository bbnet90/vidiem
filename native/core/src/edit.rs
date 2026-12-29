//! Every change of the timeline. The functions work in place and say whether something changed; a refused change leaves the project as it was.
use crate::model::*;
use std::collections::{HashMap, HashSet};

const TOUCH: f64 = 0.02;
/// Keys closer than this are the same key
pub const KEY_NEAR: f64 = 0.02;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge { Start, End }
#[derive(Clone, Debug, PartialEq)]
pub enum Target { Same, Track(Id), NewAbove, NewSound }

fn sort(t: &mut Track) { t.clips.sort_by(|a, b| a.start.total_cmp(&b.start)); }
fn free(clips: &[Clip], start: f64, duration: f64) -> bool {
    let end = start + duration;
    clips.iter().all(|c| c.end() <= start + EPS || c.start >= end - EPS)
}
fn pack(clips: &mut [Clip]) {
    let mut at = 0.0;
    for c in clips { c.start = at; at = c.end(); }
}
/// Puts clips between two others, at the cut that is nearest to `at`, and closes gaps.
fn insert_at_cut(track: &mut Track, mut incoming: Vec<Clip>, at: f64) {
    let mut place = 0;
    let mut best = at.abs();
    for (i, c) in track.clips.iter().enumerate() {
        let d = (c.end() - at).abs();
        if d < best { best = d; place = i + 1; }
    }
    incoming.sort_by(|a, b| a.start.total_cmp(&b.start));
    track.clips.splice(place..place, incoming);
    pack(&mut track.clips);
}
pub fn fits(clip: ClipKind, track: TrackKind) -> bool {
    match track {
        TrackKind::Main => matches!(clip, ClipKind::Video | ClipKind::Image),
        TrackKind::Overlay => matches!(clip, ClipKind::Video | ClipKind::Image | ClipKind::Shape | ClipKind::Adjust),
        TrackKind::Text => clip == ClipKind::Text,
        TrackKind::Audio => clip == ClipKind::Audio,
    }
}
fn home(kind: ClipKind) -> TrackKind {
    match kind {
        ClipKind::Video | ClipKind::Image => TrackKind::Main,
        ClipKind::Shape | ClipKind::Adjust => TrackKind::Overlay,
        ClipKind::Text => TrackKind::Text,
        ClipKind::Audio => TrackKind::Audio,
    }
}
fn beside(kind: ClipKind) -> TrackKind { if home(kind) == TrackKind::Main { TrackKind::Overlay } else { home(kind) } }
/// main < overlay < text < audio
fn rank(k: TrackKind) -> u8 { match k { TrackKind::Main => 0, TrackKind::Overlay => 1, TrackKind::Text => 2, TrackKind::Audio => 3 } }

impl Project {
    fn touch(&mut self) -> bool { self.changed = now_ms(); true }
    /// Adds a track above the others of its kind
    pub fn add_track(&mut self, kind: TrackKind) -> usize {
        let at = self.tracks.iter().rposition(|t| rank(t.kind) <= rank(kind)).map_or(0, |i| i + 1);
        self.tracks.insert(at, Track::new(kind));
        at
    }
    fn place(&mut self, clip: Clip, kind: TrackKind, preferred: Option<usize>) {
        let order = preferred.into_iter().chain(0..self.tracks.len());
        let found = order.into_iter().find(|&i| self.tracks.get(i).is_some_and(|t| !t.locked && t.kind == kind && free(&t.clips, clip.start, clip.duration)));
        let i = found.unwrap_or_else(|| self.add_track(kind));
        self.tracks[i].clips.push(clip);
        sort(&mut self.tracks[i]);
    }
    /// Removes tracks that hold nothing, except the main track and locked ones
    pub fn drop_empty(&mut self) { self.tracks.retain(|t| t.kind == TrackKind::Main || t.locked || !t.clips.is_empty()); }

    pub fn add_clip(&mut self, mut clip: Clip, track: Option<&str>, at: f64) -> bool {
        if !at.is_finite() || self.clip(&clip.id).is_some() { return false; }
        clip.start = round(at.max(0.0));
        clip.duration = round(clip.duration.max(MIN_CLIP));
        let i = match track {
            Some(id) => match self.tracks.iter().position(|t| t.id == id) {
                Some(i) if !self.tracks[i].locked && fits(clip.kind, self.tracks[i].kind) => Some(i),
                _ => return false,
            },
            None => self.tracks.iter().position(|t| t.kind == home(clip.kind) && !t.locked),
        };
        match i {
            Some(i) if self.tracks[i].kind == TrackKind::Main && self.magnet => { let at = clip.start; insert_at_cut(&mut self.tracks[i], vec![clip], at) }
            Some(i) => { let k = if self.tracks[i].kind == TrackKind::Main && !free(&self.tracks[i].clips, clip.start, clip.duration) { beside(clip.kind) } else { self.tracks[i].kind }; self.place(clip, k, Some(i)) }
            None => { let k = beside(clip.kind); self.place(clip, k, None) }
        }
        self.touch()
    }

    /// The ids and those of every clip in the same groups
    pub fn with_groups(&self, ids: &[Id]) -> Vec<Id> {
        let groups: HashSet<&Id> = self.clips().filter(|c| ids.contains(&c.id)).filter_map(|c| c.group.as_ref()).collect();
        if groups.is_empty() { return ids.to_vec(); }
        self.clips().filter(|c| ids.contains(&c.id) || c.group.as_ref().is_some_and(|g| groups.contains(g))).map(|c| c.id.clone()).collect()
    }

    pub fn move_clips(&mut self, ids: &[Id], delta: f64, target: &Target) -> bool {
        if ids.is_empty() || !delta.is_finite() { return false; }
        let goal = match target {
            Target::Track(id) => match self.tracks.iter().position(|t| &t.id == id) { Some(i) if !self.tracks[i].locked => Some(i), _ => return false },
            _ => None,
        };
        let may = |c: &Clip| match target {
            Target::Same => true,
            Target::NewAbove => matches!(c.kind, ClipKind::Video | ClipKind::Image | ClipKind::Shape | ClipKind::Adjust | ClipKind::Text),
            Target::NewSound => c.kind == ClipKind::Audio,
            Target::Track(_) => fits(c.kind, self.tracks[goal.unwrap()].kind),
        };
        // Clips of another kind than the goal track go along in their own tracks
        let mut moving: Vec<(usize, bool, Clip)> = vec![];
        for (i, t) in self.tracks.iter().enumerate().filter(|(_, t)| !t.locked) {
            moving.extend(t.clips.iter().filter(|c| ids.contains(&c.id)).map(|c| (i, may(c), c.clone())));
        }
        if !moving.iter().any(|m| m.1) { return false; }
        let first = moving.iter().map(|m| m.2.start).fold(f64::INFINITY, f64::min);
        let delta = round(round(delta).max(-first));
        if delta == 0.0 && (*target == Target::Same || goal.is_some_and(|g| moving.iter().all(|m| m.0 == g || !m.1))) { return false; }
        let before = self.tracks.clone();
        let gone: HashSet<Id> = moving.iter().map(|m| m.2.id.clone()).collect();
        for t in &mut self.tracks {
            let n = t.clips.len();
            t.clips.retain(|c| !gone.contains(&c.id));
            if n != t.clips.len() && t.kind == TrackKind::Main && self.magnet { pack(&mut t.clips); }
        }
        for m in &mut moving { m.2.start = round(m.2.start + delta); }
        moving.sort_by(|a, b| a.2.start.total_cmp(&b.2.start));
        // Track numbers stay right while tracks are added, because places are looked up by id
        let names: Vec<Id> = self.tracks.iter().map(|t| t.id.clone()).collect();
        let mut main: Vec<Clip> = vec![];
        let mut made: Vec<Id> = vec![];
        for (from, may, clip) in moving {
            let to = if may { goal.unwrap_or(from) } else { from };
            if may && matches!(target, Target::NewAbove | Target::NewSound) {
                let kind = beside(clip.kind);
                let i = made.iter().filter_map(|id| self.tracks.iter().position(|t| &t.id == id)).find(|&i| self.tracks[i].kind == kind && free(&self.tracks[i].clips, clip.start, clip.duration));
                let i = i.unwrap_or_else(|| { let i = self.add_track(kind); made.push(self.tracks[i].id.clone()); i });
                self.tracks[i].clips.push(clip);
                sort(&mut self.tracks[i]);
                continue;
            }
            let i = self.tracks.iter().position(|t| t.id == names[to]).unwrap_or(0);
            if self.tracks[i].kind == TrackKind::Main { main.push(clip); } else { let k = self.tracks[i].kind; self.place(clip, k, Some(i)); }
        }
        if !main.is_empty() {
            let i = self.tracks.iter().position(|t| t.kind == TrackKind::Main).unwrap_or(0);
            if self.magnet { let at = main[0].start; insert_at_cut(&mut self.tracks[i], main, at); }
            else if { main.sort_by(|a, b| a.start.total_cmp(&b.start)); main.windows(2).all(|w| w[0].end() <= w[1].start + EPS) && main.iter().all(|c| free(&self.tracks[i].clips, c.start, c.duration)) } { self.tracks[i].clips.extend(main); sort(&mut self.tracks[i]); }
            else { self.tracks = before; return false; }
        }
        self.drop_empty();
        for t in 0..self.tracks.len() { self.limit_transitions(t); }
        if self.tracks == before { return false; }
        self.touch()
    }

    /// `at`: the wanted new edge on the timeline
    pub fn trim(&mut self, id: &str, edge: Edge, at: f64) -> bool {
        let Some((t, i)) = self.find(id) else { return false };
        if !at.is_finite() || self.tracks[t].locked { return false; }
        let packed = self.tracks[t].kind == TrackKind::Main && self.magnet;
        let length = self.source_of(&self.tracks[t].clips[i]).map_or(0.0, |s| s.duration);
        let clips = &mut self.tracks[t].clips;
        let before = if i > 0 { clips[i - 1].end() } else { 0.0 };
        let after = clips.get(i + 1).map_or(f64::INFINITY, |c| c.start);
        let c = &mut clips[i];
        // How much more of the source there is on each side of the clip, in seconds of the timeline
        let (low, high) = if c.moves() && length > 0.0 { (c.lasts(0.0, c.input), c.lasts(c.output(), length)) } else { (f64::INFINITY, f64::INFINITY) };
        let (at_start, at_end) = if c.reverse { (high, low) } else { (low, high) };
        let old = c.duration;
        match edge {
            Edge::End => {
                let mut most = c.duration + at_end;
                if !packed { most = most.min(after - c.start); }
                let d = round((at - c.start).clamp(MIN_CLIP, most.max(MIN_CLIP)));
                if (d - c.duration).abs() < EPS { return false; }
                if c.reverse && c.moves() { c.input = round(c.advance(c.input, c.duration - d).max(0.0)); }
                c.duration = d;
            }
            Edge::Start => {
                let mut least = -at_start;
                if !packed { least = least.max(before - c.start); }
                else if at_start.is_infinite() { least = -1e5; }
                let moved = round((at - c.start).clamp(least.min(0.0), c.duration - MIN_CLIP));
                if moved.abs() < EPS { return false; }
                if !c.reverse && c.moves() { c.input = round(c.advance(c.input, moved).max(0.0)); }
                c.duration = round(c.duration - moved);
                if !packed { c.start = round(c.start + moved); }
                for k in c.keys.values_mut().flatten() { k.at = round(k.at - moved); }
                for w in &mut c.words { w.at = round(w.at - moved); w.end = round(w.end - moved); }
            }
        }
        c.limit_fades();
        let change = c.duration - old;
        if packed { for c in &mut clips[i + 1..] { c.start = round((c.start + change).max(0.0)); } }
        self.limit_transitions(t);
        self.touch()
    }

    /// Rolls the cut between a clip and the one before it, or slides the picture inside a clip.
    pub fn slip(&mut self, id: &str, by: f64) -> bool {
        let Some((t, i)) = self.find(id) else { return false };
        let length = self.source_of(&self.tracks[t].clips[i]).map_or(0.0, |s| s.duration);
        if self.tracks[t].locked || !by.is_finite() { return false; }
        let c = &mut self.tracks[t].clips[i];
        if !c.moves() { return false; }
        let used = c.output() - c.input;
        let to = round((c.input + by).clamp(0.0, (length - used).max(0.0)));
        // With a curve the used length changes with the place, so it is refused when it would not fit
        let old = std::mem::replace(&mut c.input, to);
        if c.output() > length + 1e-3 || (to - old).abs() < EPS { c.input = old; return false; }
        self.touch()
    }

    /// Cuts the given clips, or all unlocked ones, at a second of the timeline. Gives the ids of the right parts.
    pub fn split(&mut self, ids: Option<&[Id]>, at: f64) -> Vec<Id> {
        let at = round(at);
        let mut made = vec![];
        let mut groups: HashMap<Id, Id> = HashMap::new();
        if !at.is_finite() { return made; }
        for t in self.tracks.iter_mut().filter(|t| !t.locked) {
            let Some(i) = t.clips.iter().position(|c| c.start < at && c.end() > at && ids.is_none_or(|l| l.contains(&c.id))) else { continue };
            let Some(right) = cut(&mut t.clips[i], at) else { continue };
            let mut right = right;
            if let Some(g) = &right.group { right.group = Some(groups.entry(g.clone()).or_insert_with(new_id).clone()); }
            made.push(right.id.clone());
            t.clips.insert(i + 1, right);
        }
        if !made.is_empty() { self.touch(); for t in 0..self.tracks.len() { self.limit_transitions(t); } }
        made
    }

    pub fn delete(&mut self, ids: &[Id]) -> bool {
        let mut any = false;
        for t in self.tracks.iter_mut().filter(|t| !t.locked) {
            let n = t.clips.len();
            t.clips.retain(|c| !ids.contains(&c.id));
            if n != t.clips.len() { any = true; if t.kind == TrackKind::Main && self.magnet { pack(&mut t.clips); } }
        }
        if any { for t in 0..self.tracks.len() { self.limit_transitions(t); } self.drop_empty(); self.touch(); }
        any
    }

    /// Takes a stretch of time out of every unlocked track and closes the hole.
    pub fn cut_out(&mut self, from: f64, to: f64) -> bool {
        if !from.is_finite() || !to.is_finite() { return false; }
        let (from, to) = (round(from.max(0.0)), round(to.min(self.duration())));
        if to - from < MIN_CLIP { return false; }
        self.split(None, from);
        self.split(None, to);
        for t in self.tracks.iter_mut().filter(|t| !t.locked) {
            // What still reaches into it was too close to an edge to be split: less than MIN_CLIP of it goes too
            t.clips.retain(|c| c.start >= to - EPS || c.end() <= from + EPS);
            let mut end = 0.0;
            for c in &mut t.clips { if c.start >= to - EPS { c.start = round((c.start - (to - from)).max(end)); } end = c.end(); }
            if t.kind == TrackKind::Main && self.magnet { pack(&mut t.clips); }
        }
        for t in 0..self.tracks.len() { self.limit_transitions(t); }
        self.markers.retain(|m| m.at < from || m.at >= to);
        for m in &mut self.markers { if m.at >= to { m.at = round(m.at - (to - from)); } }
        self.drop_empty();
        self.touch()
    }

    /// Puts copies at `at`; the first one starts there. Gives their ids.
    pub fn paste(&mut self, clips: &[Clip], at: f64) -> Vec<Id> {
        if clips.is_empty() || !at.is_finite() { return vec![]; }
        let first = clips.iter().map(|c| c.start).fold(f64::INFINITY, f64::min);
        let mut groups: HashMap<Id, Id> = HashMap::new();
        let mut ids = vec![];
        for c in clips {
            if c.source.as_ref().is_some_and(|s| self.source(s).is_none()) { continue; }
            let mut c = c.clone();
            c.id = new_id();
            c.transition = None;
            if let Some(g) = &c.group { c.group = Some(groups.entry(g.clone()).or_insert_with(new_id).clone()); }
            for a in &mut c.areas { a.id = new_id(); }
            c.start = round((at + c.start - first).max(0.0));
            ids.push(c.id.clone());
            let i = self.tracks.iter().position(|t| t.kind == home(c.kind) && !t.locked && free(&t.clips, c.start, c.duration));
            let k = if i.is_some() { home(c.kind) } else { beside(c.kind) };
            self.place(c, k, i);
        }
        if self.magnet { for t in self.tracks.iter_mut().filter(|t| t.kind == TrackKind::Main && !t.locked) { pack(&mut t.clips); } }
        if !ids.is_empty() { self.touch(); }
        ids
    }
    /// Copies directly behind the originals
    pub fn duplicate(&mut self, ids: &[Id]) -> Vec<Id> {
        let mut made = vec![];
        for id in ids {
            let Some((t, i)) = self.find(id) else { continue };
            if self.tracks[t].locked { continue; }
            let mut c = self.tracks[t].clips[i].clone();
            c.id = new_id();
            c.group = None;
            c.transition = None;
            c.start = c.end();
            made.push(c.id.clone());
            if self.tracks[t].kind == TrackKind::Main && self.magnet { self.tracks[t].clips.insert(i + 1, c); pack(&mut self.tracks[t].clips); }
            else { let k = if self.tracks[t].kind == TrackKind::Main && !free(&self.tracks[t].clips, c.start, c.duration) { TrackKind::Overlay } else { self.tracks[t].kind }; self.place(c, k, Some(t)); }
        }
        if !made.is_empty() { self.touch(); }
        made
    }

    pub fn set_magnet(&mut self, on: bool) -> bool {
        self.magnet = on;
        if on { for t in self.tracks.iter_mut().filter(|t| t.kind == TrackKind::Main && !t.locked) { pack(&mut t.clips); } }
        self.touch()
    }

    /// Changes speed, curve or direction and keeps the used part of the source; clips after it move on the main track.
    pub fn retime(&mut self, id: &str, change: impl FnOnce(&mut Clip)) -> bool {
        let Some((t, i)) = self.find(id) else { return false };
        if self.tracks[t].locked || !self.tracks[t].clips[i].moves() { return false; }
        let packed = self.tracks[t].kind == TrackKind::Main && self.magnet;
        let length = self.source_of(&self.tracks[t].clips[i]).map_or(f64::INFINITY, |s| s.duration);
        let clips = &mut self.tracks[t].clips;
        let after = clips.get(i + 1).map_or(f64::INFINITY, |c| c.start);
        let old = clips[i].clone();
        let c = &mut clips[i];
        let (from, to) = (c.input, c.output().min(length));
        change(c);
        c.speed = if c.speed.is_finite() { round(c.speed.clamp(0.1, 10.0)) } else { old.speed };
        c.curve.retain(|q| q.at.is_finite() && q.speed.is_finite());
        for q in &mut c.curve { q.speed = q.speed.clamp(0.1, 10.0); }
        c.curve.sort_by(|a, b| a.at.total_cmp(&b.at));
        c.curve.dedup_by(|b, a| b.at - a.at < 1e-3);
        if *c == old { return false; }
        let mut d = c.lasts(from, to).max(MIN_CLIP);
        if !packed && d > after - c.start {
            d = (after - c.start).max(MIN_CLIP);
            // Backwards the clip begins at the end of its stretch, so the other end is what falls off
            if c.reverse { c.input = round(c.advance(to, -d).max(0.0)); }
        }
        c.duration = round(d);
        // The shortest clip can need more than what is left of the source
        let over = c.output() - length;
        if over > 0.0 { c.input = round((c.input - over).max(0.0)); }
        let ratio = c.duration / old.duration;
        if (ratio - 1.0).abs() > EPS {
            for k in c.keys.values_mut().flatten() { k.at = round(k.at * ratio); }
            for w in &mut c.words { w.at = round(w.at * ratio); w.end = round(w.end * ratio); }
        }
        c.limit_fades();
        if packed { pack(clips); }
        self.limit_transitions(t);
        self.touch()
    }

    /// Changes clips by id. Start and length stay: other functions change those.
    pub fn update(&mut self, ids: &[Id], mut change: impl FnMut(&mut Clip)) -> bool {
        let mut any = false;
        for c in self.tracks.iter_mut().filter(|t| !t.locked).flat_map(|t| &mut t.clips).filter(|c| ids.contains(&c.id)) {
            let old = c.clone();
            change(c);
            c.id.clone_from(&old.id);
            c.start = old.start;
            c.duration = old.duration;
            c.limit_fades();
            any |= *c != old;
        }
        if any { self.touch(); }
        any
    }

    pub fn set_key(&mut self, id: &str, k: KeyProperty, at: f64, value: f64, ease: Option<Ease>) -> bool {
        let Some((t, i)) = self.find(id) else { return false };
        if self.tracks[t].locked || !at.is_finite() || !value.is_finite() { return false; }
        let c = &mut self.tracks[t].clips[i];
        let (lo, hi) = k.limits();
        let (at, value) = (round(at.clamp(0.0, c.duration)), round(value.clamp(lo, hi)));
        let list = c.keys.entry(k).or_default();
        let near = near_key(list, at);
        let key = Key { at, value, ease: ease.or(near.map(|n| list[n].ease)).unwrap_or_default() };
        match near {
            Some(n) if list[n] == key => return false,
            Some(n) => list[n] = key,
            None => list.push(key),
        }
        list.sort_by(|a, b| a.at.total_cmp(&b.at));
        self.touch()
    }
    pub fn remove_key(&mut self, id: &str, k: KeyProperty, at: f64) -> bool {
        if self.find(id).is_none_or(|(t, _)| self.tracks[t].locked) { return false; }
        let Some(c) = self.clip_mut(id) else { return false };
        let Some(list) = c.keys.get_mut(&k) else { return false };
        let Some(n) = near_key(list, at) else { return false };
        let value = list.remove(n).value;
        if list.is_empty() { c.keys.remove(&k); c.set_plain(k, value); }
        self.touch()
    }
    /// Writes a value where it belongs: into a key when the property has keys, otherwise into the clip.
    pub fn set_value(&mut self, id: &str, k: KeyProperty, time: f64, value: f64) -> bool {
        let Some(c) = self.clip(id) else { return false };
        if c.keys.contains_key(&k) { let at = time - c.start; return self.set_key(id, k, at, value, None); }
        self.update(&[id.to_string()], |c| c.set_plain(k, value))
    }

    /// The sound of a video as its own clip below. Gives its id.
    pub fn detach_audio(&mut self, id: &str) -> Option<Id> {
        let (t, i) = self.find(id)?;
        if self.tracks[t].locked { return None; }
        let c = &self.tracks[t].clips[i];
        let s = self.source_of(c)?;
        if c.kind != ClipKind::Video || !s.has_audio { return None; }
        let mut a = Clip::new(ClipKind::Audio, Some(s));
        a.name.clone_from(&c.name);
        (a.start, a.duration, a.input, a.speed, a.reverse, a.pitch) = (c.start, c.duration, c.input, c.speed, c.reverse, c.pitch);
        (a.volume, a.fade_in, a.fade_out, a.clean, a.duck) = (c.volume, c.fade_in, c.fade_out, c.clean, c.duck);
        a.curve.clone_from(&c.curve);
        if let Some(k) = c.keys.get(&KeyProperty::Volume) { a.keys.insert(KeyProperty::Volume, k.clone()); }
        let made = a.id.clone();
        self.tracks[t].clips[i].muted = true;
        self.place(a, TrackKind::Audio, None);
        self.touch();
        Some(made)
    }

    /// Sets or removes the transition between this clip and the one before it.
    pub fn set_transition(&mut self, id: &str, t: Option<Transition>) -> bool {
        let Some((tr, i)) = self.find(id) else { return false };
        if self.tracks[tr].locked { return false; }
        if t.is_some_and(|t| !t.duration.is_finite() || t.duration <= 0.0) { return false; }
        if t.is_some() && (i == 0 || (self.tracks[tr].clips[i - 1].end() - self.tracks[tr].clips[i].start).abs() > TOUCH) { return false; }
        let old = std::mem::replace(&mut self.tracks[tr].clips[i].transition, t);
        self.limit_transitions(tr);
        if self.tracks[tr].clips[i].transition == old { return false; }
        self.touch()
    }
    /// A transition needs a touching neighbour and at most half of the shorter clip
    fn limit_transitions(&mut self, t: usize) {
        let clips = &mut self.tracks[t].clips;
        for i in 0..clips.len() {
            let Some(mut tr) = clips[i].transition else { continue };
            let most = if i == 0 || (clips[i - 1].end() - clips[i].start).abs() > TOUCH { 0.0 } else { round(clips[i - 1].duration.min(clips[i].duration) / 2.0) };
            tr.duration = tr.duration.min(most);
            clips[i].transition = (tr.duration > 0.01).then_some(tr);
        }
    }

    /// Holds the picture of this moment still for some seconds, with the rest of the clip behind it. The picture itself is a new source.
    pub fn freeze(&mut self, id: &str, at: f64, picture: Source, seconds: f64) -> Option<Id> {
        let c = self.clip(id)?.clone();
        if !at.is_finite() || !seconds.is_finite() || at < c.start - EPS || at > c.end() + EPS { return None; }
        // Too close to an edge nothing can be split: then it goes to the edge
        let at = if at - c.start < MIN_CLIP { c.start } else if c.end() - at < MIN_CLIP { c.end() } else { round(at) };
        let mut still = Clip::new(ClipKind::Image, Some(&picture));
        still.duration = round(seconds.max(MIN_CLIP));
        (still.transform, still.fit, still.crop, still.colour) = (c.transform, c.fit, c.crop, c.colour);
        still.filter.clone_from(&c.filter);
        still.areas.clone_from(&c.areas);
        still.effects.clone_from(&c.effects);
        let made = still.id.clone();
        let (t, _) = self.find(id)?;
        if self.tracks[t].locked { return None; }
        self.sources.push(picture);
        self.split(Some(&[id.to_string()]), at);
        let track = &mut self.tracks[t];
        let n = track.clips.iter().position(|x| x.start >= at - EPS).unwrap_or(track.clips.len());
        still.start = round(at);
        for x in &mut track.clips[n..] { x.start = round(x.start + still.duration); }
        track.clips.insert(n, still);
        self.limit_transitions(t);
        self.touch();
        Some(made)
    }

    /// Places that clips and the playhead stick to, in order
    pub fn snap_points(&self, except: &[Id], playhead: Option<f64>) -> Vec<f64> {
        let mut v = vec![0.0];
        v.extend(playhead.filter(|p| *p >= 0.0));
        v.extend(self.markers.iter().map(|m| m.at));
        for c in self.clips().filter(|c| !except.contains(&c.id)) { v.push(c.start); v.push(c.end()); }
        v.sort_by(f64::total_cmp);
        v.dedup_by(|a, b| (*a - *b).abs() < EPS);
        v
    }
}
/// The nearest point within reach
pub fn snap(t: f64, points: &[f64], reach: f64) -> Option<f64> {
    let n = points.partition_point(|p| *p < t);
    points[n.saturating_sub(1)..(n + 1).min(points.len())].iter().copied().filter(|p| (p - t).abs() <= reach).min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs()))
}
pub fn near_key(list: &[Key], at: f64) -> Option<usize> {
    (0..list.len()).filter(|&i| (list[i].at - at).abs() <= KEY_NEAR).min_by(|&a, &b| (list[a].at - at).abs().total_cmp(&(list[b].at - at).abs()))
}

/// Shortens a clip to its left part and gives the right one.
fn cut(c: &mut Clip, at: f64) -> Option<Clip> {
    let (l, r) = (round(at - c.start), round(c.end() - at));
    if l < MIN_CLIP - EPS || r < MIN_CLIP - EPS { return None; }
    let whole = c.clone();
    let mut right = whole.clone();
    right.id = new_id();
    for a in &mut right.areas { a.id = new_id(); }
    if c.moves() {
        if c.reverse { c.input = round(whole.advance(whole.input, r)); } else { right.input = round(whole.advance(whole.input, l)); }
    }
    c.duration = l;
    right.start = at;
    right.duration = r;
    c.fade_out = 0.0;
    c.anim_out = None;
    right.fade_in = 0.0;
    right.anim_in = None;
    right.transition = None;
    c.keys.clear();
    right.keys.clear();
    for (&k, list) in &whole.keys {
        let value = whole.value(k, at);
        let n = list.partition_point(|q| q.at < l - EPS);
        let mut a = list[..n].to_vec();
        a.push(Key { at: l, value, ease: list.get(n).map_or(Ease::Linear, |q| q.ease) });
        let mut b = vec![Key { at: 0.0, value, ease: Ease::Linear }];
        b.extend(list.iter().filter(|q| q.at > l + EPS).map(|q| Key { at: round(q.at - l), ..*q }));
        c.keys.insert(k, a);
        right.keys.insert(k, b);
    }
    c.words = whole.words.iter().filter(|w| w.at < l - EPS).map(|w| Word { end: w.end.min(l), ..w.clone() }).collect();
    right.words = whole.words.iter().filter(|w| w.end > l + EPS).map(|w| Word { at: round((w.at - l).max(0.0)), end: round(w.end - l), text: w.text.clone() }).collect();
    // A title has all its words in both halves, a caption only those that are said in it
    if !whole.caption && whole.text.as_ref().is_some_and(TextStyle::uses_words) { for x in [&mut *c, &mut right] { x.words.clear(); crate::words::settle(x); } }
    // Each half of a caption keeps the words that are said in it
    if whole.caption && let Some(x) = &whole.text {
        let list: Vec<&str> = x.content.split_whitespace().collect();
        if list.len() > 1 {
            let spread;
            let words = if list.len() == whole.words.len() { &whole.words } else { spread = crate::words::fit_words(&x.content, &[], whole.duration); &spread };
            if words.len() != list.len() { return Some(right); }
            let n = words.partition_point(|w| (w.at + w.end) / 2.0 < l).clamp(1, list.len() - 1);
            for (half, words, texts, from) in [(&mut *c, &words[..n], &list[..n], 0.0), (&mut right, &words[n..], &list[n..], l)] {
                if let Some(t) = &mut half.text { t.content = texts.join(" "); }
                half.words = words.iter().map(|w| { let at = round((w.at - from).clamp(0.0, half.duration)); Word { at, end: round((w.end - from).clamp(at, half.duration)), text: w.text.clone() } }).collect();
            }
        }
    }
    c.limit_fades();
    right.limit_fades();
    Some(right)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn video(d: f64) -> Source { Source { id: new_id(), kind: SourceKind::Video, name: "a".into(), path: "/a".into(), duration: d, width: 1920, height: 1080, fps: 30.0, has_audio: true, size: 1 } }
    fn with(n: usize) -> (Project, Vec<Id>) {
        let mut p = Project::new("t", 1920, 1080, 30.0);
        let s = video(10.0);
        p.sources.push(s.clone());
        let ids = (0..n).map(|_| { let c = Clip::new(ClipKind::Video, Some(&s)); let id = c.id.clone(); assert!(p.add_clip(c, None, 1e4)); id }).collect();
        (p, ids)
    }
    fn starts(p: &Project, t: usize) -> Vec<f64> { p.tracks[t].clips.iter().map(|c| c.start).collect() }
    fn near(a: f64, b: f64) { assert!((a - b).abs() < 1e-4, "{a} is not {b}"); }

    #[test] fn a_split_caption_keeps_its_words_apart() {
        let mut p = Project::new("x", 1920, 1080, 30.0);
        let mut t = Track::new(TrackKind::Text);
        let mut c = Clip::new(ClipKind::Text, None);
        (c.duration, c.caption) = (4.0, true);
        c.text = Some(TextStyle { content: "one two three four".into(), ..Default::default() });
        c.words = (0..4).map(|i| Word { at: i as f64, end: i as f64 + 1.0, text: "x".into() }).collect();
        t.clips.push(c.clone());
        p.tracks.push(t);
        let mut plain = Clip { words: vec![], ..c.clone() };
        let right = cut(&mut c, 2.7).unwrap();
        let text = |c: &Clip| c.text.as_ref().unwrap().content.clone();
        assert_eq!((text(&c), text(&right)), ("one two three".into(), "four".into()));
        assert_eq!((c.words.len(), right.words.len(), right.words[0].at), (3, 1, 0.3));
        // Without known times the words are shared by length
        let right = cut(&mut plain, 2.0).unwrap();
        assert_eq!((text(&plain), text(&right)), ("one two".into(), "three four".into()));
        let mut title = Clip { caption: false, duration: 4.0, text: Some(TextStyle { content: "a b c".into(), highlight: Some("#ffffff".into()), ..Default::default() }), ..c.clone() };
        let right = cut(&mut title, 2.0).unwrap();
        assert_eq!((text(&title), title.words.len(), right.words.len()), ("a b c".into(), 3, 3));
    }
    #[test] fn main_track_closes_gaps() {
        let (mut p, ids) = with(3);
        assert_eq!(starts(&p, 0), [0.0, 10.0, 20.0]);
        assert!(p.delete(&ids[..1]));
        assert_eq!(starts(&p, 0), [0.0, 10.0]);
        assert!(p.trim(&ids[1], Edge::End, 4.0));
        assert_eq!(starts(&p, 0), [0.0, 4.0]);
        assert!(p.trim(&ids[2], Edge::Start, 6.0));
        assert_eq!((p.clip(&ids[2]).unwrap().start, p.clip(&ids[2]).unwrap().input), (4.0, 2.0));
        assert!(!p.trim(&ids[2], Edge::End, 99.0), "no more source");
    }
    #[test] fn split_keeps_every_moment() {
        for reverse in [false, true] {
            let (mut p, ids) = with(1);
            p.retime(&ids[0], |c| { c.reverse = reverse; c.curve = vec![SpeedPoint { at: 2.0, speed: 1.0 }, SpeedPoint { at: 5.0, speed: 4.0 }, SpeedPoint { at: 8.0, speed: 0.5 }]; });
            let whole = p.clip(&ids[0]).unwrap().clone();
            near(whole.output(), 10.0);
            let made = p.split(None, 3.3);
            assert_eq!(made.len(), 1);
            for i in 0..40 {
                let t = i as f64 / 40.0 * whole.duration;
                let c = p.tracks[0].clips.iter().find(|c| t >= c.start && t < c.end()).unwrap();
                near(c.source_time(t), whole.source_time(t));
            }
        }
    }
    #[test] fn curve_time_goes_there_and_back() {
        let mut c = Clip::new(ClipKind::Video, Some(&video(10.0)));
        c.curve = vec![SpeedPoint { at: 1.0, speed: 0.2 }, SpeedPoint { at: 4.0, speed: 6.0 }, SpeedPoint { at: 9.0, speed: 1.0 }];
        for (a, b) in [(0.0, 10.0), (0.5, 3.0), (4.0, 9.5), (2.0, 2.1)] {
            let d = c.lasts(a, b);
            near(c.advance(a, d), b);
            near(c.advance(b, -d), a);
        }
    }
    #[test] fn trim_backwards() {
        let (mut p, ids) = with(1);
        p.retime(&ids[0], |c| c.reverse = true);
        near(p.clip(&ids[0]).unwrap().source_time(0.0), 10.0);
        p.trim(&ids[0], Edge::Start, 2.0);
        near(p.clip(&ids[0]).unwrap().source_time(0.0), 8.0);
        p.trim(&ids[0], Edge::End, 5.0);
        let c = p.clip(&ids[0]).unwrap();
        near(c.source_time(5.0), 3.0);
        near(c.input, 3.0);
        assert!(p.trim(&ids[0], Edge::Start, -9.0));
        near(p.clip(&ids[0]).unwrap().output(), 10.0);
    }
    #[test] fn moving_between_tracks() {
        let (mut p, ids) = with(3);
        assert!(p.move_clips(&ids[1..2], 0.0, &Target::NewAbove));
        assert_eq!(p.tracks.len(), 2);
        assert_eq!(starts(&p, 0), [0.0, 10.0]);
        assert_eq!(starts(&p, 1), [10.0]);
        let main = p.tracks[0].id.clone();
        assert!(p.move_clips(&ids[1..2], -10.0, &Target::Track(main)));
        assert_eq!(p.tracks.len(), 1);
        assert_eq!(p.tracks[0].clips[0].id, ids[1]);
        assert!(p.move_clips(&ids[1..2], 25.0, &Target::Same));
        assert_eq!(p.tracks[0].clips[2].id, ids[1]);
        assert_eq!(starts(&p, 0), [0.0, 10.0, 20.0]);
    }
    #[test] fn without_magnet_nothing_overlaps() {
        let (mut p, ids) = with(2);
        p.set_magnet(false);
        assert!(!p.move_clips(&ids[..1], 5.0, &Target::Same));
        assert!(p.move_clips(&ids[1..], 5.0, &Target::Same));
        assert!(p.move_clips(&ids[..1], 3.0, &Target::Same));
        assert_eq!(starts(&p, 0), [3.0, 15.0]);
        assert!(p.retime(&ids[0], |c| c.speed = 0.5));
        assert_eq!(p.clip(&ids[0]).unwrap().duration, 12.0);
    }
    #[test] fn cut_out_takes_time_from_all_tracks() {
        let (mut p, _) = with(2);
        let mut t = Clip::new(ClipKind::Text, None);
        t.text = Some(TextStyle::default());
        t.duration = 6.0;
        p.add_clip(t, None, 7.0);
        assert!(p.cut_out(8.0, 12.0));
        near(p.duration(), 16.0);
        assert_eq!(starts(&p, 0), [0.0, 8.0]);
        assert_eq!(starts(&p, 1), [7.0, 8.0]);
    }
    #[test] fn keys_and_transition() {
        let (mut p, ids) = with(2);
        assert!(p.set_key(&ids[0], KeyProperty::X, 0.0, 0.0, None));
        assert!(p.set_key(&ids[0], KeyProperty::X, 4.0, 1.0, None));
        near(p.clip(&ids[0]).unwrap().value(KeyProperty::X, 1.0), 0.25);
        p.split(None, 2.0);
        near(p.tracks[0].clips[0].value(KeyProperty::X, 2.0), 0.5);
        near(p.tracks[0].clips[1].value(KeyProperty::X, 3.0), 0.75);
        assert!(p.set_transition(&ids[1], Some(Transition { name: TransitionName::Dissolve, duration: 90.0 })));
        near(p.clip(&ids[1]).unwrap().transition.unwrap().duration, 4.0);
        assert!(!p.set_transition(&ids[0], Some(Transition { name: TransitionName::Dissolve, duration: 1.0 })));
    }
    #[test] fn saved_and_read_again() {
        let (mut p, ids) = with(2);
        p.set_key(&ids[0], KeyProperty::Opacity, 1.0, 0.5, Some(Ease::Smooth));
        p.update(&ids, |c| c.colour.contrast = 0.4);
        let q = Project::read(&p.write()).unwrap();
        assert_eq!(p, q);
        let old = r##"{"app":"vidiem","format":1,"id":"a","name":"Old","width":1920,"height":1080,"fps":30,"background":"#000000","sources":[],"tracks":[{"id":"m","kind":"main","clips":[]},{"id":"t","kind":"text","clips":[{"id":"c","kind":"text","name":"","start":1,"duration":3,"in":0,"speed":1,"volume":1,"fadeIn":0,"fadeOut":0,"opacity":1,"transform":{"x":0,"y":0.3,"scale":1,"rotation":0},"fit":"contain","colour":{"blur":0.2},"animIn":{"name":"slide-up","duration":0.5},"text":{"content":"Hi","font":"Inter","size":0.1,"colour":"#fff","bold":true,"italic":false,"align":"center","lineHeight":1.2,"letterSpacing":0,"outline":null,"shadow":null,"box":null,"maxWidth":0.9}}]}],"markers":[],"changed":1}"##;
        let q = Project::read(old).unwrap();
        assert_eq!(q.tracks[1].clips[0].anim_in.unwrap().name, AnimationName::SlideUp);
        assert_eq!(q.tracks[1].clips[0].colour.blur, 0.2);
    }
    /// Many random edits: the rules of the timeline hold after each one.
    #[test] fn rules_hold() {
        let mut seed = 7u64;
        let mut r = |n: u64| { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; seed % n };
        for round in 0..60 {
            let (mut p, _) = with(4);
            if round % 2 == 1 { p.set_magnet(false); }
            for _ in 0..80 {
                let all: Vec<Id> = p.clips().map(|c| c.id.clone()).collect();
                if all.is_empty() { break; }
                let id = all[r(all.len() as u64) as usize].clone();
                let at = r(500) as f64 / 10.0;
                match r(9) {
                    0 => { p.split(None, at); }
                    1 => { p.trim(&id, Edge::Start, at); }
                    2 => { p.trim(&id, Edge::End, at); }
                    3 => { p.move_clips(&[id], at - 25.0, &Target::Same); }
                    4 => { p.move_clips(&[id], at - 25.0, &Target::NewAbove); }
                    5 => { p.retime(&id, |c| { c.speed = at / 5.0 + 0.1; c.reverse = !c.reverse; }); }
                    6 => { p.duplicate(&[id]); }
                    7 => { p.cut_out(at, at + 1.0); }
                    _ => { p.retime(&id, |c| c.curve = vec![SpeedPoint { at: 3.0, speed: at / 5.0 + 0.1 }, SpeedPoint { at: 6.0, speed: 1.0 }]); }
                }
                for t in &p.tracks {
                    let mut end = 0.0;
                    for c in &t.clips {
                        assert!(c.start >= end - 1e-4, "overlap {} {end}", c.start);
                        assert!(c.duration >= MIN_CLIP - 1e-5 && c.input >= 0.0);
                        assert!(c.output() <= 10.0 + 0.02 + MIN_CLIP * c.speed * 10.0, "past the source: {}", c.output());
                        if t.kind == TrackKind::Main && p.magnet { assert!((c.start - end).abs() < 1e-4, "gap"); }
                        end = c.end();
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod edges {
    use super::*;
    fn project(list: &[(f64, f64)]) -> Project {
        let mut p = Project::new("x", 1920, 1080, 30.0);
let s: Source = serde_json::from_str(r#"{"id":"s","name":"s","path":"s","kind":"video","duration":100,"width":1920,"height":1080,"fps":30,"hasAudio":true,"size":0}"#).unwrap();
        p.sources.push(s.clone());
        let t = p.tracks.iter().position(|t| t.kind == TrackKind::Main).unwrap();
        for (a, b) in list { let mut c = Clip::new(ClipKind::Video, Some(&s)); (c.start, c.duration) = (*a, b - a); p.tracks[t].clips.push(c); }
        p
    }
    fn times(p: &Project) -> Vec<(f64, f64)> { p.tracks.iter().filter(|t| t.kind == TrackKind::Main).flat_map(|t| &t.clips).map(|c| (c.start, c.end())).collect() }
    #[test]
    fn cut_out_near_an_edge() {
        let mut p = project(&[(0.0, 5.0), (5.0, 8.0)]);
        assert!(p.cut_out(MIN_CLIP * 0.5, 4.0));
        let l = times(&p);
        assert!(l.len() == 2 && l[0].0 == 0.0 && (l[1].1 - 4.0).abs() <= MIN_CLIP, "{l:?}");
        let before = p.clone();
        assert!(!p.cut_out(f64::NAN, 2.0) && !p.cut_out(0.0, f64::NAN));
        assert_eq!(times(&p), times(&before));
    }
    #[test]
    fn freeze_near_an_edge_leaves_no_gap_and_no_overlap() {
        for at in [0.0, 0.03, 2.5, 4.97, 5.0] {
            let mut p = project(&[(0.0, 5.0), (5.0, 8.0)]);
            let id = p.clips().next().unwrap().id.clone();
            let mut s = p.sources[0].clone();
            (s.id, s.kind) = ("still".into(), SourceKind::Image);
            assert!(p.freeze(&id, at, s, 2.0).is_some());
            let l = times(&p);
            assert_eq!(l[0].0, 0.0, "{at} {l:?}");
            for w in l.windows(2) { assert!((w[0].1 - w[1].0).abs() < 1e-6, "{at} {l:?}"); }
            assert!((l.last().unwrap().1 - 10.0).abs() < 1e-6, "{at} {l:?}");
        }
    }
}
