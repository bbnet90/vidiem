//! Reads sound from files and mixes a stretch of the timeline. Playing and exporting both use it, so they sound the same.
use crate::denoise::{clean_block, NoiseProfile, REACH};
use crate::loudness::{duck_gains, even_gain, Loudness, DUCK_AFTER, DUCK_BEFORE};
use crate::media::{file_start, seconds};
use crate::stretch::{source_needed, stretch_block};
use anyhow::{anyhow, Result};
use ff::ffi;
use ffmpeg_next as ff;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use crate::voice::{Effects, Tone, Voice};
use vidiem_core::model::*;

pub const RATE: usize = 48000;
const R: f64 = RATE as f64;
pub type Pair = [Vec<f32>; 2];
fn silence(n: usize) -> Pair { [vec![0.0; n], vec![0.0; n]] }

const BLOCK: i64 = 32768;
const KEPT: usize = 48;

/// One file, read in blocks that are kept for a while
pub struct SoundFile {
    input: ff::format::context::Input,
    decoder: ff::decoder::Audio,
    resampler: Option<ff::software::resampling::Context>,
    stream: usize,
    base: ff::Rational,
    start: f64,
    /// Number of the sample that comes next out of the decoder
    next: Option<i64>,
    /// Samples that were decoded for the following block
    rest: Pair,
    ended: bool,
    blocks: BTreeMap<i64, (u64, Arc<Pair>)>,
    count: u64,
}
unsafe impl Send for SoundFile {}

impl SoundFile {
    pub fn open(path: &str) -> Result<Self> {
        crate::media::init();
        let input = crate::media::open(path)?;
        let s = input.streams().best(ff::media::Type::Audio).ok_or_else(|| anyhow!("no sound in {path}"))?;
        let (stream, base) = (s.index(), s.time_base());
        let mut c = ff::codec::context::Context::from_parameters(s.parameters())?;
        unsafe { (*c.as_mut_ptr()).pkt_timebase = (*s.as_ptr()).time_base; }
        let start = file_start(&input);
        Ok(Self { decoder: c.decoder().audio()?, input, resampler: None, stream, base, start, next: None, rest: silence(0), ended: false, blocks: BTreeMap::new(), count: 0 })
    }
    fn seek(&mut self, sample: i64) {
        // A little earlier: the first sound after a jump is not exact
        let ts = ((sample as f64 / R - 0.15 + self.start) / f64::from(self.base)) as i64;
        unsafe { if ffi::av_seek_frame(self.input.as_mut_ptr(), self.stream as i32, ts, ffi::AVSEEK_FLAG_BACKWARD as i32) < 0 { ffi::av_seek_frame(self.input.as_mut_ptr(), self.stream as i32, 0, ffi::AVSEEK_FLAG_BACKWARD as i32); } }
        self.decoder.flush();
        self.resampler = None;
        self.rest = silence(0);
        self.next = None;
        self.ended = false;
    }
    /// Adds the next decoded samples to `rest`. False at the end.
    fn more(&mut self) -> bool {
        let mut f = ff::frame::Audio::empty();
        let (mut broken, mut over) = (0, false);
        loop {
            match self.decoder.receive_frame(&mut f) {
                Ok(()) => break,
                Err(ff::Error::Eof) => { self.ended = true; return false; }
                Err(ff::Error::Other { errno }) if errno == ff::error::EAGAIN => {}
                Err(_) => { broken += 1; if broken > 3000 { self.ended = true; return false; } }
            }
            let mut p = ff::Packet::empty();
            match p.read(&mut self.input) {
                Ok(()) => if p.stream() == self.stream { let _ = self.decoder.send_packet(&p); },
                Err(_) => { if over { self.ended = true; return false; } over = true; let _ = self.decoder.send_eof(); }
            }
        }
        if f.channel_layout().is_empty() { f.set_channel_layout(ff::ChannelLayout::default(f.channels() as i32)); }
        let ts = f.timestamp().or(f.pts());
        let at = ts.map(|t| ((seconds(t, self.base) - self.start) * R).round() as i64);
        let have = self.next.map(|n| n + self.rest[0].len() as i64);
        if let Some(at) = at {
            match have {
                None => self.next = Some(at),
                // A hole in the file: silence, so that the rest keeps its place
                // A jump of minutes is a broken time, not a hole
                Some(h) if at > h + RATE as i64 * 600 => {}
                Some(h) if at > h + 2400 => { let n = (at - h) as usize; for s in &mut self.rest { s.resize(s.len() + n, 0.0); } }
                _ => {}
            }
        } else if have.is_none() { self.next = Some(0); }
        let to = ff::format::Sample::F32(ff::format::sample::Type::Planar);
        let same = self.resampler.as_ref().is_some_and(|r| { let i = r.input(); i.format == f.format() && i.rate == f.rate() && i.channel_layout == f.channel_layout() });
        if !same { self.resampler = ff::software::resampling::Context::get(f.format(), f.channel_layout(), f.rate(), to, ff::ChannelLayout::STEREO, RATE as u32).ok(); }
        let Some(r) = &mut self.resampler else { return true };
        // Room for everything: what does not fit would wait inside and come too late
        let wait = r.delay().map_or(0, |d| d.output.max(0) as usize);
        let room = (f.samples() * RATE).div_ceil(f.rate().max(1) as usize) + wait + 64;
        let mut out = ff::frame::Audio::new(to, room, ff::ChannelLayout::STEREO);
        out.set_rate(RATE as u32);
        if r.run(&f, &mut out).is_ok() && out.samples() > 0 {
            let n = out.samples();
            for i in 0..2 { self.rest[i].extend_from_slice(&out.plane::<f32>(i)[..n]); }
        }
        true
    }
    fn block(&mut self, b: i64) -> Arc<Pair> {
        self.count += 1;
        if let Some(x) = self.blocks.get_mut(&b) { x.0 = self.count; return x.1.clone(); }
        let (from, to) = (b * BLOCK, (b + 1) * BLOCK);
        if self.next.is_none_or(|n| n > from || from - n > BLOCK * 3) { self.seek(from); }
        while !self.ended && self.next.is_none_or(|n| n + (self.rest[0].len() as i64) < to) { self.more(); }
        let mut out = silence(BLOCK as usize);
        if let Some(n) = self.next {
            let have = self.rest[0].len() as i64;
            let (a, z) = ((from - n).clamp(0, have), (to - n).clamp(0, have));
            for i in 0..2 {
                if z > a { let o = (n + a - from) as usize; out[i][o..o + (z - a) as usize].copy_from_slice(&self.rest[i][a as usize..z as usize]); }
                self.rest[i].drain(..z as usize);
            }
            self.next = Some(n + z);
        }
        let out = Arc::new(out);
        if self.blocks.len() >= KEPT && let Some(old) = self.blocks.iter().min_by_key(|x| x.1.0).map(|x| *x.0) { self.blocks.remove(&old); }
        self.blocks.insert(b, (self.count, out.clone()));
        out
    }
    /// `n` samples from sample number `from`; outside the file they are silent.
    pub fn read(&mut self, from: i64, n: usize) -> Pair {
        let mut out = silence(n);
        let mut at = from.max(0);
        let end = from + n as i64;
        while at < end {
            let b = self.block(at / BLOCK);
            let o = (at % BLOCK) as usize;
            let k = (BLOCK as usize - o).min((end - at) as usize);
            let d = (at - from) as usize;
            for i in 0..2 { out[i][d..d + k].copy_from_slice(&b[i][o..o + k]); }
            at += k as i64;
        }
        out
    }
}

/// Loudness of a clip at a moment, with fades and keys.
pub fn gain_at(c: &Clip, time: f64) -> f32 {
    let (into, left) = (time - c.start, c.end() - time);
    let mut g = c.value(KeyProperty::Volume, time);
    let quarter = std::f64::consts::FRAC_PI_2;
    if c.fade_in > 0.0 && into < c.fade_in { g *= ((into / c.fade_in).max(0.0) * quarter).sin(); }
    if c.fade_out > 0.0 && left < c.fade_out { g *= ((left / c.fade_out).max(0.0) * quarter).sin(); }
    g as f32
}
/// In a transition one clip gets quieter while the other one gets louder
fn cross(c: &Clip, before: f64, after: f64, t: f64) -> f32 {
    let up = |x: f64, half: f64| if half <= 0.0 { 1.0 } else { ((x / (half * 2.0)).clamp(0.0, 1.0) * std::f64::consts::FRAC_PI_2).sin() };
    (up(t - (c.start - before), before) * up(c.end() + after - t, after)) as f32
}
fn voiced(c: &Clip) -> bool { c.equal != [0.0; 3] || c.voice.as_ref().is_some_and(|v| v.amount > 0.0 && Voice::of(&v.id) != Voice::None) }
/// A clip, its file, and the seconds that a transition lets it sound before its start and after its end
type Part<'a> = (&'a Clip, &'a Source, f64, f64);
fn heard<'a>(p: &'a Project, from: f64, to: f64) -> impl Iterator<Item = Part<'a>> {
    let straight = |c: &Clip| c.curve.is_empty() && !c.reverse;
    p.heard().flat_map(move |t| t.clips.iter().enumerate().map(move |(n, c)| {
        if !straight(c) { return (c, 0.0, 0.0); }
        let with = |a: Option<&Clip>, b: Option<&Clip>| a.zip(b).and_then(|(a, b)| crate::scene::half(a, b)).unwrap_or(0.0);
        (c, with(n.checked_sub(1).and_then(|n| t.clips.get(n)), Some(c)), with(Some(c), t.clips.get(n + 1)))
    })).filter(move |(c, a, b)| !c.off && !c.muted && c.start - a < to && c.end() + b > from).filter_map(|(c, a, b)| p.source_of(c).filter(|s| s.has_audio).map(|s| (c, s, a, b)))
}

/// Sound files that are open at the same time
const OPEN: usize = 24;
#[derive(Default)]
pub struct Mixer { files: HashMap<Id, (Option<SoundFile>, u64)>, count: u64, noise: HashMap<Id, Option<Arc<Vec<f32>>>>, /** Effects with a memory, and the sample each one expects next */ voices: HashMap<Id, (Effects, i64)>, bare: bool }

impl Mixer {
    fn file(&mut self, s: &Source) -> Option<&mut SoundFile> {
        self.count += 1;
        // Every open file holds memory: in a project with hundreds of them the one not heard for longest is closed
        if self.files.len() >= OPEN && !self.files.contains_key(&s.id) && let Some(old) = self.files.iter().min_by_key(|x| x.1.1).map(|x| x.0.clone()) { self.files.remove(&old); }
        let f = self.files.entry(s.id.clone()).or_insert_with(|| (SoundFile::open(&s.path).ok(), 0));
        f.1 = self.count;
        f.0.as_mut()
    }
    /// After a file was found again somewhere else
    pub fn forget(&mut self) { self.files.clear(); self.noise.clear(); self.voices.clear(); }

    /// Left and right samples from sample number `first` of the timeline. Loud peaks are rounded off instead of cracking.
    pub fn mix(&mut self, p: &Project, first: i64, n: usize) -> Pair {
        let (from, to) = (first as f64 / R, (first + n as i64) as f64 / R);
        let parts: Vec<_> = heard(p, from, to).collect();
        let mut out;
        if parts.iter().all(|x| x.0.duck.is_none()) { out = self.layer(&parts, first, n); }
        else {
            // Everything that is not lowered itself counts as speech, also just before and after this stretch
            let (before, after) = ((DUCK_BEFORE * R).round() as usize, (DUCK_AFTER * R).round() as usize);
            let loud: Vec<_> = heard(p, from - DUCK_BEFORE, to + DUCK_AFTER).filter(|x| x.0.duck.is_none()).collect();
            // The wide look jumps back every time, which effects with a memory cannot do: it is taken without them
            self.bare = true;
            let speech = self.layer(&loud, first - before as i64, n + before + after);
            self.bare = false;
            out = if loud.iter().any(|x| voiced(x.0)) { let l: Vec<_> = parts.iter().copied().filter(|x| x.0.duck.is_none()).collect(); self.layer(&l, first, n) }
                else { [speech[0][before..before + n].to_vec(), speech[1][before..before + n].to_vec()] };
            for x in parts.iter().filter(|x| x.0.duck.is_some()) {
                let music = self.layer(&[*x], first, n);
                let g = duck_gains(&speech[0], &speech[1], first, n, x.0.duck.unwrap_or(1.0) as f64, R);
                for i in 0..2 { for ((o, m), g) in out[i].iter_mut().zip(&music[i]).zip(&g) { *o += m * g; } }
            }
        }
        for v in out.iter_mut().flatten() { let a = v.abs(); if a > 0.9 { *v = v.signum() * (0.9 + 0.1 * ((a - 0.9) / 0.1).tanh()); } }
        out
    }
    fn layer(&mut self, parts: &[Part], first: i64, n: usize) -> Pair {
        let mut out = silence(n);
        for x in parts { self.add(x, first, &mut out); }
        out
    }
    fn profile(&mut self, s: &Source) -> Option<Arc<Vec<f32>>> {
        if let Some(p) = self.noise.get(&s.id) { return p.clone(); }
        let end = (s.duration.min(120.0) * R) as i64;
        let mut p = NoiseProfile::new();
        if let Some(f) = self.file(s) { let mut at = 0; while at < end { let [mut l, r] = f.read(at, (end - at).min(BLOCK) as usize); for (a, b) in l.iter_mut().zip(&r) { *a = (*a + b) / 2.0; } p.add(&l); at += BLOCK; } }
        let p = p.done().map(Arc::new);
        self.noise.insert(s.id.clone(), p.clone());
        p
    }
    /// Samples of the file, cleaned when the clip asks for it
    fn load(&mut self, c: &Clip, s: &Source, from: i64, n: usize) -> Pair {
        let noise = c.clean.filter(|k| *k > 0.0).and_then(|k| self.profile(s).map(|p| (p, k)));
        let Some(f) = self.file(s) else { return silence(n) };
        match noise {
            None => f.read(from, n),
            Some((p, k)) => { let raw = f.read(from - REACH as i64, n + 2 * REACH); raw.map(|x| clean_block(&x, from, n, &p, k as f64)) }
        }
    }
    fn add(&mut self, &(c, s, before, after): &Part, first: i64, out: &mut Pair) {
        let n = out[0].len();
        let start = ((c.start - before) * R).ceil() as i64;
        let a = (start - first).clamp(0, n as i64) as usize;
        let b = ((((c.end() + after) * R).floor() as i64) - first).clamp(0, n as i64) as usize;
        if b <= a { return; }
        let many = b - a;
        let got = if voiced(c) && !self.bare { self.voice(c, s, first + a as i64, many) } else { self.raw(c, s, first + a as i64, many) };
        const STEP: usize = 64;
        let mut i = 0;
        while i < many {
            let k = STEP.min(many - i);
            let t = (first + (a + i) as i64) as f64 / R;
            let gain = |t: f64| gain_at(c, t.clamp(c.start, c.end())) * cross(c, before, after, t);
            let (g, h) = (gain(t), gain(t + STEP as f64 / R));
            for side in 0..2 { for j in 0..k { out[side][a + i + j] += got[side].get(i + j).copied().unwrap_or(0.0) * (g + (h - g) * j as f32 / STEP as f32); } }
            i += k;
        }
    }
    /// With the voice and the tone. After a jump the effects first hear a little of what came before.
    fn voice(&mut self, c: &Clip, s: &Source, at: i64, n: usize) -> Pair {
        let tone = Tone { low: c.equal[0], mid: c.equal[1], high: c.equal[2] };
        let (kind, amount) = c.voice.as_ref().map_or((Voice::None, 0.0), |v| (Voice::of(&v.id), v.amount));
        let known = self.voices.remove(&c.id).filter(|e| e.1 == at && e.0.same(tone, kind, amount));
        let mut e = match known { Some(e) => e.0, None => {
            let mut e = Effects::new(tone, kind, amount);
            let before = (at - (c.start * R).ceil() as i64).clamp(0, RATE as i64 / 2);
            if before > 0 { let [mut l, mut r] = self.raw(c, s, at - before, before as usize); e.run(&mut l, &mut r); }
            e
        } };
        let [mut l, mut r] = self.raw(c, s, at, n);
        e.run(&mut l, &mut r);
        if self.voices.len() > 64 { self.voices.clear(); }
        self.voices.insert(c.id.clone(), (e, at + n as i64));
        [l, r]
    }
    /// Samples of the clip at its speed, from sample number `at` of the timeline
    fn raw(&mut self, c: &Clip, s: &Source, at: i64, many: usize) -> Pair {
        let local = at as f64 / R - c.start;
        let plain = c.curve.is_empty() && !c.reverse;
        if plain && c.speed == 1.0 {
            let from = ((c.input + local) * R).round() as i64;
            self.load(c, s, from, many)
        } else if plain && !c.pitch {
            // Counted from a moment before the clip: a transition also needs the sound before its start
            const AHEAD: i64 = RATE as i64 * 60;
            let zero = (c.input * R).round() as i64 - (AHEAD as f64 * c.speed).round() as i64;
            let f0 = (local * R).round() as i64 + AHEAD;
            let need = source_needed(f0, many, c.speed, R);
            let from = (need.from * R).floor() as i64;
            let [l, r] = self.load(c, s, zero + from, ((need.to * R).ceil() as i64 - from).max(0) as usize);
            let (l, r) = stretch_block(&l, &r, from as f64 / R, f0, many, c.speed, R);
            [l, r]
        } else { self.warp(c, s, (local * R).round() as i64, many) }
    }
    /// Changing speed, backwards, or a pitch that follows the speed. `f0`: sample number in the clip.
    fn warp(&mut self, c: &Clip, s: &Source, f0: i64, n: usize) -> Pair {
        // Place in the file, turned round for a clip that runs backwards so that it always grows
        let high = c.output();
        let place = |k: f64| { let t = c.source_time(c.start + k / R); (if c.reverse { high - t } else { t - c.input }) * R };
        const HOP: i64 = 1024;
        const SEARCH: i64 = 512;
        const ANCHOR: i64 = 16;
        let (g0, g1) = (f0.div_euclid(HOP) - 1, (f0 + n as i64 - 1).div_euclid(HOP));
        let begin = g0.div_euclid(ANCHOR) * ANCHOR;
        let (lo, hi) = if c.pitch { (place(f0 as f64).floor() as i64 - 2, place((f0 + n as i64) as f64).ceil() as i64 + 3) } else { (place((begin * HOP) as f64) as i64 - SEARCH - 2, place(((g1 + 1) * HOP) as f64) as i64 + SEARCH + 3 * HOP) };
        let size = (hi - lo).clamp(0, RATE as i64 * 40) as usize;
        let src = if c.reverse {
            let from = (high * R).round() as i64 - lo - size as i64;
            let mut x = self.load(c, s, from, size);
            for v in &mut x { v.reverse(); }
            x
        } else { self.load(c, s, (c.input * R).round() as i64 + lo, size) };
        let mut out = silence(n);
        if c.pitch {
            for i in 0..n {
                let x = place((f0 + i as i64) as f64) - lo as f64;
                let k = x.floor();
                let (k, f) = (k as usize, (x - k) as f32);
                for side in 0..2 { if let Some(&[a, b]) = src[side].get(k..k + 2).and_then(|v| v.first_chunk::<2>()) { out[side][i] = a * (1.0 - f) + b * f; } }
            }
            return out;
        }
        let at = |side: usize, i: i64| src[side].get(usize::try_from(i - lo).unwrap_or(usize::MAX)).copied().unwrap_or(0.0);
        let mut last: Option<i64> = None;
        for g in begin..=g1 {
            let want = place((g * HOP) as f64).round() as i64;
            let from = match last {
                // The place near the wanted one that goes on best where the grain before stops
                Some(p) if g.rem_euclid(ANCHOR) != 0 => {
                    let go = p + HOP;
                    let score = |d: i64| { let (mut x, mut e) = (0.0f32, 1e-6f32); let mut i = 0; while i < HOP { let a = at(0, go + i) + at(1, go + i); let b = at(0, want + d + i) + at(1, want + d + i); x += a * b; e += b * b; i += 8; } x / e.sqrt() };
                    let mut best = (0, f32::MIN);
                    let mut d = -SEARCH;
                    while d <= SEARCH { let s = score(d); if s > best.1 { best = (d, s); } d += 16; }
                    let mid = best.0;
                    for d in mid - 15..=mid + 15 { let s = score(d); if s > best.1 { best = (d, s); } }
                    want + best.0
                }
                _ => want,
            };
            last = Some(from);
            if g < g0 { continue; }
            for i in 0..2 * HOP {
                let o = g * HOP + i - f0;
                if o < 0 || o >= n as i64 { continue; }
                let w = 0.5 - 0.5 * (std::f32::consts::PI * (i as f32 + 0.5) / HOP as f32).cos();
                for side in 0..2 { out[side][o as usize] += at(side, from + i) * w; }
            }
        }
        out
    }

    /// The volume that makes a clip as loud as speech on the web usually is (-16 LUFS).
    pub fn even_volume(&mut self, c: &Clip, s: &Source) -> f64 {
        let mut plain = Clip { start: 0.0, volume: 1.0, fade_in: 0.0, fade_out: 0.0, muted: false, ..c.clone() };
        plain.keys.clear();
        let mut m = Loudness::new(R);
        let end = (plain.duration.min(1800.0) * R) as i64;
        let mut at = 0;
        while at < end { let [l, r] = self.layer(&[(&plain, s, 0.0, 0.0)], at, (end - at).min(RATE as i64 * 2) as usize); m.add(&l, &r); at += RATE as i64 * 2; }
        even_gain(m.value(), m.peak(), -16.0).min(2.0)
    }
    /// One mono stretch of a clip for captions, at 16 kHz
    pub fn speech(&mut self, p: &Project, first: f64, last: f64) -> Vec<f32> {
        let mut out = vec![];
        let (mut at, end) = ((first * R) as i64, (last * R) as i64);
        while at < end {
            let [l, r] = self.mix(p, at, (end - at).min(RATE as i64) as usize);
            out.extend(l.as_chunks::<3>().0.iter().zip(r.as_chunks::<3>().0).map(|(a, b)| (a.iter().sum::<f32>() + b.iter().sum::<f32>()) / 6.0));
            at += RATE as i64;
        }
        out
    }
}

/// Loudest value for each of `PEAKS` parts of a second, for the wave on the timeline
pub const PEAKS: usize = 100;
pub fn peaks(path: &str, mut go_on: impl FnMut(&[u8]) -> bool) -> Result<Vec<u8>> {
    let mut f = SoundFile::open(path)?;
    f.next = Some(0);
    let step = RATE / PEAKS;
    let mut out: Vec<u8> = vec![];
    let mut told = 0;
    while !f.ended {
        f.more();
        let whole = f.rest[0].len() / step * step;
        for i in (0..whole).step_by(step) { let m = (i..i + step).map(|k| f.rest[0][k].abs().max(f.rest[1][k].abs())).fold(0.0, f32::max); out.push((m.min(1.0) * 255.0).round() as u8); }
        for s in &mut f.rest { s.drain(..whole); }
        f.next = f.next.map(|n| n + whole as i64);
        if out.len() > told + PEAKS * 30 { told = out.len(); if !go_on(&out) { anyhow::bail!("stopped"); } }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tone() -> Option<(Project, Clip)> {
        let p = std::env::temp_dir().join("vidiem-tone-test.wav");
        if !p.exists() && !std::process::Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", "sine=f=440:r=44100:d=8"]).arg(&p).status().is_ok_and(|s| s.success()) { return None; }
        let s = crate::media::probe(&p).unwrap();
        let mut q = Project::new("t", 1920, 1080, 30.0);
        let c = Clip::new(ClipKind::Audio, Some(&s));
        q.sources.push(s);
        Some((q, c))
    }
    /// Crossings of zero per second, halved: the pitch of a clean tone
    fn pitch(x: &[f32]) -> f64 { x.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count() as f64 / (x.len() as f64 / R) }
    fn whole(p: &Project, size: usize) -> Vec<f32> { let mut m = Mixer::default(); let n = (p.duration() * R) as usize; let mut v = vec![]; while v.len() < n { v.extend(m.mix(p, v.len() as i64, size.min(n - v.len()))[0].iter()); } v }
    #[test] fn same_sound_in_any_pieces() {
        let Some((p, c)) = tone() else { return };
        for (name, speed, curve, reverse, tape, hz) in [("plain", 1.0, false, false, false, 440.0), ("fast", 2.0, false, false, false, 440.0), ("curve", 1.0, true, false, false, 440.0), ("back", 1.0, false, true, false, 440.0), ("tape", 2.0, false, false, true, 880.0)] {
            let mut p = p.clone();
            let mut c = c.clone();
            (c.speed, c.reverse, c.pitch) = (speed, reverse, tape);
            if curve { c.curve = vec![SpeedPoint { at: 2.0, speed: 1.0 }, SpeedPoint { at: 4.0, speed: 3.0 }, SpeedPoint { at: 6.0, speed: 0.6 }]; }
            c.duration = round(c.lasts(0.0, 8.0));
            p.add_clip(c, None, 0.0);
            let (a, b) = (whole(&p, 4096), whole(&p, 7001));
            let worst = a.iter().zip(&b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max);
            assert!(worst < 2e-3, "{name}: pieces differ by {worst}");
            let mid = &a[RATE..a.len() - RATE / 2];
            assert!((pitch(mid) - hz).abs() < 6.0, "{name}: {} Hz", pitch(mid));
            // No holes and no cracks
            let quiet = mid.chunks(480).map(|c| c.iter().fold(0.0f32, |m, v| m.max(v.abs()))).fold(1.0, f32::min);
            let jump = mid.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
            let top = mid.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            assert!(quiet > top * 0.6, "{name}: hole {quiet} of {top}");
            assert!(jump < top * 0.2, "{name}: crack {jump} of {top}");
        }
    }
    #[test] fn a_fast_clip_is_heard_before_its_start() {
        let Some((p, mut c)) = tone() else { return };
        for speed in [0.5, 1.0, 1.5] {
            (c.speed, c.input, c.start) = (speed, 2.0, 5.0);
            let x = Mixer::default().raw(&c, &p.sources[0], (4.5 * R) as i64, RATE);
            let quiet = x[0].chunks(480).map(|c| c.iter().fold(0.0f32, |m, v| m.max(v.abs()))).fold(1.0, f32::min);
            assert!(quiet > 0.05, "{speed}: hole {quiet}");
        }
    }
    #[test] fn only_some_files_stay_open() {
        let Some((p, _)) = tone() else { return };
        let mut m = Mixer::default();
        for n in 0..100 { let s = Source { id: format!("s{n}"), ..p.sources[0].clone() }; assert!(m.file(&s).is_some()); }
        assert_eq!(m.files.len(), OPEN);
        assert!(m.files.contains_key("s99"));
    }
    #[test] fn wave_is_whole() { let Some((p, _)) = tone() else { return }; let v = peaks(&p.sources[0].path, |_| true).unwrap(); assert!((v.len() as i64 - 800).abs() < 5, "{}", v.len()); assert!(v[400] > 20); }
    #[test] fn a_transition_mixes_both_sounds() {
        let mut a = Clip::new(ClipKind::Video, None);
        a.duration = 4.0;
        assert_eq!(cross(&a, 0.0, 0.0, 0.0), 1.0);
        // The loudness of both together stays even
        for n in 0..=10 { let t = 3.5 + n as f64 * 0.1; let mut b = a.clone(); b.start = 4.0; let (x, y) = (cross(&a, 0.0, 0.5, t), cross(&b, 0.5, 0.0, t)); assert!((x * x + y * y - 1.0).abs() < 1e-3, "{t}: {x} {y}"); }
        assert!(cross(&a, 0.0, 0.5, 4.5) < 1e-3);
    }
}
