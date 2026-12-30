//! Plays the sound of a project and is the clock that the picture follows.
use crate::sound::{Mixer, RATE};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use crossbeam_queue::ArrayQueue;
use parking_lot::{Condvar, Mutex};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};
use vidiem_core::model::Project;

const AHEAD: usize = RATE / 6;
const BLOCK: usize = 2048;

struct Heard { /** Samples that left the queue since the start */ count: u64, at: Instant, delay: f64, since: u64 }
struct Work { project: Arc<Project>, /** Next sample of the timeline to mix */ next: i64, playing: bool, run: u64, closed: bool, forget: bool }
struct Shared { queue: ArrayQueue<[f32; 2]>, work: Mutex<Work>, wake: Condvar, heard: Mutex<Heard>, /** Samples that sounded while the clock was being read */ missed: AtomicU64, drain: AtomicBool, /** The device is gone */ broken: AtomicBool, level: [AtomicU32; 2], volume: AtomicU32 }

pub struct Player { shared: Arc<Shared>, stream: Option<cpal::Stream>, start: f64, began: Instant, playing: bool, rate: f64, last: f64, tried: bool, /** The sound has to be opened again after this many stalls */ lost: u32 }

impl Player {
    pub fn new(project: Arc<Project>) -> Self {
        let shared = Arc::new(Shared {
            queue: ArrayQueue::new(AHEAD + BLOCK), work: Mutex::new(Work { project, next: 0, playing: false, run: 0, closed: false, forget: false }), wake: Condvar::new(),
            heard: Mutex::new(Heard { count: 0, at: Instant::now(), delay: 0.0, since: 0 }), missed: AtomicU64::new(0), drain: AtomicBool::new(false), broken: AtomicBool::new(false), level: Default::default(), volume: AtomicU32::new(1f32.to_bits()),
        });
        let s = shared.clone();
        let _ = std::thread::Builder::new().name("sound".into()).spawn(move || mix(&s));
        Self { shared, stream: None, start: 0.0, began: Instant::now(), playing: false, rate: 1.0, last: 0.0, tried: false, lost: 0 }
    }
    fn open(&mut self) {
        if self.shared.broken.swap(false, Relaxed) { self.stream = None; }
        if self.stream.is_some() { return; }
        self.tried = true;
        let Some(d) = cpal::default_host().default_output_device() else { return };
        // Nearly everything takes this; what does not is asked for what it likes
        self.stream = stream::<f32>(&d, 2, RATE as u32, self.shared.clone());
        if self.stream.is_some() { return; }
        let Ok(c) = d.default_output_config() else { return };
        let (many, rate, s) = (c.channels(), c.sample_rate(), self.shared.clone());
        self.stream = match c.sample_format() {
            cpal::SampleFormat::F32 => stream::<f32>(&d, many, rate, s),
            cpal::SampleFormat::I16 => stream::<i16>(&d, many, rate, s),
            cpal::SampleFormat::I32 => stream::<i32>(&d, many, rate, s),
            cpal::SampleFormat::U16 => stream::<u16>(&d, many, rate, s),
            cpal::SampleFormat::U8 => stream::<u8>(&d, many, rate, s),
            _ => None,
        };
    }
    /// Call it often while playing. A device that was pulled out or that stands still is opened again; if that does not help, the picture goes on without sound.
    pub fn tend(&mut self) {
        if !self.playing || self.rate != 1.0 || self.stream.is_none() { return; }
        let still = self.shared.heard.lock().at.elapsed() > Duration::from_millis(1500);
        if !still && !self.shared.broken.load(Relaxed) { if self.shared.heard.lock().count > RATE as u64 { self.lost = 0; } return; }
        let at = self.time();
        self.shared.broken.store(true, Relaxed);
        self.lost += 1;
        if self.lost > 3 { self.stream = None; (self.start, self.began) = (at, Instant::now()); let mut w = self.shared.work.lock(); w.playing = false; w.run += 1; return; }
        self.play(at, 1.0);
    }
    pub fn playing(&self) -> bool { self.playing }
    pub fn rate(&self) -> f64 { if self.playing { self.rate } else { 0.0 } }
    /// `rate`: 1 with sound; every other speed, also backwards, is silent.
    pub fn play(&mut self, from: f64, rate: f64) {
        self.stop();
        if rate == 1.0 { self.open(); }
        (self.start, self.last, self.rate, self.began, self.playing) = (from, from, rate, Instant::now(), true);
        if rate == 1.0 && self.stream.is_some() {
            { let mut h = self.shared.heard.lock(); h.count = 0; h.since = 0; self.shared.missed.store(0, Relaxed); h.at = Instant::now(); }
            let mut w = self.shared.work.lock();
            w.next = (from * RATE as f64).round() as i64;
            w.playing = true;
            w.run += 1;
            self.shared.wake.notify_one();
            drop(w);
            if let Some(s) = &self.stream { let _ = s.play(); }
        }
    }
    pub fn stop(&mut self) {
        if !self.playing { return; }
        self.last = self.time();
        self.playing = false;
        { let mut w = self.shared.work.lock(); w.playing = false; w.run += 1; }
        while self.shared.queue.pop().is_some() {}
        for l in &self.shared.level { l.store(0, Relaxed); }
        if let Some(s) = &self.stream { let _ = s.pause(); }
    }
    /// The second of the timeline that is heard now
    pub fn time(&mut self) -> f64 {
        if !self.playing { return self.last; }
        let t = if self.rate == 1.0 && self.stream.is_some() {
            let h = self.shared.heard.lock();
            if h.count + h.since == 0 { self.start } else { self.start + (h.count as f64 / RATE as f64 + (h.at.elapsed().as_secs_f64() - h.delay).min(h.since as f64 / RATE as f64)).max(0.0) }
        } else { self.start + self.began.elapsed().as_secs_f64() * self.rate };
        // Never against the direction because of a rounded clock
        self.last = if self.rate > 0.0 { t.max(self.last) } else { t.min(self.last).max(0.0) };
        self.last
    }
    pub fn set_project(&self, p: Arc<Project>) { self.shared.work.lock().project = p; }
    pub fn set_volume(&self, v: f32) { self.shared.volume.store(v.clamp(0.0, 1.0).to_bits(), Relaxed); }
    pub fn level(&self) -> [f32; 2] { [0, 1].map(|i| f32::from_bits(self.shared.level[i].load(Relaxed))) }
    /// After files were found again
    pub fn forget(&self) { self.shared.work.lock().forget = true; }
    /// It was tried and there is no sound
    pub fn silent(&self) -> bool { self.tried && self.stream.is_none() }
}
impl Drop for Player { fn drop(&mut self) { self.stop(); self.shared.work.lock().closed = true; self.shared.wake.notify_one(); } }

fn stream<T: cpal::SizedSample + cpal::FromSample<f32>>(d: &cpal::Device, many: u16, rate: u32, s: Arc<Shared>) -> Option<cpal::Stream> {
    let config = cpal::StreamConfig { channels: many, sample_rate: rate, buffer_size: cpal::BufferSize::Default };
    let bad = s.clone();
    let (step, mut place, mut from, mut to) = (RATE as f64 / rate.max(1) as f64, 0.0f64, [0f32; 2], [0f32; 2]);
    d.build_output_stream::<T, _, _>(config, move |out: &mut [T], info| {
        if s.drain.swap(false, Relaxed) { while s.queue.pop().is_some() {} }
        let v = f32::from_bits(s.volume.load(Relaxed));
        let mut n = 0;
        let mut top = [0f32; 2];
        for o in out.chunks_mut(many.max(1) as usize) {
            let mut take = || match s.queue.pop() { Some(x) => { n += 1; for i in 0..2 { top[i] = top[i].max(x[i].abs()); } [x[0] * v, x[1] * v] } None => [0.0; 2] };
            let x = if step == 1.0 { take() } else {
                place += step;
                while place >= 1.0 { place -= 1.0; from = to; to = take(); }
                let k = place as f32;
                [from[0] + (to[0] - from[0]) * k, from[1] + (to[1] - from[1]) * k]
            };
            if o.len() == 1 { o[0] = T::from_sample((x[0] + x[1]) / 2.0); } else { for (i, o) in o.iter_mut().enumerate() { *o = T::from_sample(if i < 2 { x[i] } else { 0.0 }); } }
        }
        for i in 0..2 { let old = f32::from_bits(s.level[i].load(Relaxed)); s.level[i].store(top[i].max(old * 0.85).to_bits(), Relaxed); }
        let t = info.timestamp();
        if let Some(mut h) = s.heard.try_lock() {
            h.delay = t.playback.duration_since(t.callback).as_secs_f64().min(0.5);
            h.since += n + s.missed.swap(0, Relaxed);
            h.count += h.since;
            // The time of what starts to sound now
            h.count -= n;
            h.since = n;
            h.at = Instant::now();
        } else { s.missed.fetch_add(n, Relaxed); }
    }, move |e| { use cpal::ErrorKind::*; if !matches!(e.kind(), Xrun | RealtimeDenied | DeviceChanged | DeviceBusy) { bad.broken.store(true, Relaxed); } }, None).ok()
}

fn mix(s: &Shared) {
    let mut m = Mixer::default();
    loop {
        let (p, at, run) = {
            let mut w = s.work.lock();
            loop {
                if w.closed { return; }
                if std::mem::take(&mut w.forget) { m.forget(); }
                if w.playing && s.queue.len() + BLOCK <= AHEAD { break; }
                if w.playing { s.wake.wait_for(&mut w, Duration::from_millis(10)); } else { s.wake.wait(&mut w); }
            }
            let at = w.next;
            w.next += BLOCK as i64;
            (w.project.clone(), at, w.run)
        };
        let [l, r] = m.mix(&p, at, BLOCK);
        let w = s.work.lock();
        // Stopped or jumped in the meantime
        if w.run != run { continue; }
        for (a, b) in l.into_iter().zip(r) { let _ = s.queue.push([a, b]); }
    }
}
