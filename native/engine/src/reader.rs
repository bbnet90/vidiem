//! Pictures for the preview: one thread per clip decodes ahead, so that the window never waits.
use crate::media::{Frame, Video};
use parking_lot::{Condvar, Mutex};
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

/// Memory that pictures ahead may take in all readers together
static MEMORY: std::sync::LazyLock<u64> = std::sync::LazyLock::new(|| {
    let all = std::fs::read_to_string("/proc/meminfo").ok().and_then(|s| s.lines().next()?.split_whitespace().nth(1)?.parse::<u64>().ok()).unwrap_or(8_000_000) * 1024;
    (all / 12).clamp(300_000_000, 1_200_000_000)
});
static USED: AtomicU64 = AtomicU64::new(0);
static RUNNING: AtomicU64 = AtomicU64::new(0);
/// Waits until the threads of dropped readers are gone. The graphics driver can hang when the program ends while one still works.
pub fn finish() { let t = Instant::now(); while RUNNING.load(Relaxed) > 0 && t.elapsed().as_secs() < 3 { std::thread::sleep(std::time::Duration::from_millis(2)); } }

#[derive(Clone, Copy, PartialEq, Debug)]
struct Want { time: f64, /** Seconds of the file per real second; 0 while standing, below 0 backwards */ speed: f64, /** The one after it too */ pair: bool, number: u64 }
struct State { want: Want, frames: VecDeque<Arc<Frame>>, /** Shown while the right one is not there yet */ near: Option<Arc<Frame>>, closed: bool, failed: Option<String>, fps: f64, /** There is no picture after the one at this moment */ vain: Option<u64>, /** Grows whenever something new has come */ came: u64 }
struct Shared { state: Mutex<State>, wake: Condvar, come: Condvar, ready: Box<dyn Fn() + Send + Sync> }

pub struct Reader { shared: Arc<Shared>, seen: u64, pub used: Instant }

impl Reader {
    /// `ready` is called from the thread when a wanted picture has come.
    pub fn new(path: String, ready: Box<dyn Fn() + Send + Sync>) -> Self {
        let shared = Arc::new(Shared { state: Mutex::new(State { want: Want { time: 0.0, speed: 0.0, pair: false, number: 0 }, frames: VecDeque::new(), near: None, closed: false, failed: None, fps: 30.0, vain: None, came: 0 }), wake: Condvar::new(), come: Condvar::new(), ready });
        let s = shared.clone();
        RUNNING.fetch_add(1, Relaxed);
        let made = std::thread::Builder::new().name("reader".into()).spawn(move || { if let Err(e) = work(&s, &path) { let mut l = s.state.lock(); l.failed = Some(e.to_string()); l.came += 1; } s.come.notify_all(); (s.ready)(); RUNNING.fetch_sub(1, Relaxed); });
        if made.is_err() { RUNNING.fetch_sub(1, Relaxed); }
        Self { shared, seen: 0, used: Instant::now() }
    }
    /// The best picture for this second of the file that is there now, and whether it is the right one.
    pub fn at(&mut self, time: f64, speed: f64) -> (Option<Arc<Frame>>, bool) { let (f, _, right) = self.get(time, speed, false); (f, right) }
    /// Also the picture after it. Behind the last one there is none, and that is right too.
    pub fn pair(&mut self, time: f64, speed: f64) -> (Option<Arc<Frame>>, Option<Arc<Frame>>, bool) { self.get(time, speed, true) }
    fn get(&mut self, time: f64, speed: f64, pair: bool) -> (Option<Arc<Frame>>, Option<Arc<Frame>>, bool) {
        self.used = Instant::now();
        let mut s = self.shared.state.lock();
        self.seen = s.came;
        if s.want.time != time || s.want.speed != speed || s.want.pair != pair {
            s.want = Want { time, speed, pair, number: s.want.number + 1 };
            self.shared.wake.notify_one();
        }
        if s.failed.is_some() { return (s.near.clone(), None, true); }
        let best = find(&s.frames, time, s.fps);
        match best {
            Some(f) => {
                s.near = Some(f.clone());
                let next = if pair { after(&s.frames, &f, s.fps) } else { None };
                // Asked for and not found: it is the end of the file or a hole
                let right = !pair || next.is_some() || f.until.is_infinite() || s.vain == Some(s.want.time.to_bits());
                (Some(f), next, right)
            }
            None => {
                let near = s.frames.iter().chain(&s.near).min_by(|a, b| (a.time - time).abs().total_cmp(&(b.time - time).abs())).cloned();
                let vain = near.is_some() && s.vain == Some(s.want.time.to_bits());
                (near, None, vain)
            }
        }
    }
    /// Sleeps until something new has come, or for this long
    pub fn wait(&self, most: std::time::Duration) { let mut s = self.shared.state.lock(); if s.came == self.seen { self.shared.come.wait_for(&mut s, most); } }
    pub fn failed(&self) -> Option<String> { self.shared.state.lock().failed.clone() }
}
impl Drop for Reader { fn drop(&mut self) { self.shared.state.lock().closed = true; self.shared.wake.notify_one(); } }

/// The picture that covers this moment
fn find(frames: &VecDeque<Arc<Frame>>, time: f64, fps: f64) -> Option<Arc<Frame>> {
    let n = frames.partition_point(|f| f.time <= time + 0.25 / fps);
    let f = frames.get(n.checked_sub(1)?)?;
    (time < f.until - 0.2 / fps).then(|| f.clone())
}

/// The picture that follows a picture
fn after(frames: &VecDeque<Arc<Frame>>, f: &Frame, fps: f64) -> Option<Arc<Frame>> {
    let g = frames.get(frames.partition_point(|x| x.time <= f.time + 1e-4))?;
    (g.time <= f.until + 0.5 / fps).then(|| g.clone())
}

fn work(shared: &Shared, path: &str) -> anyhow::Result<()> {
    let mut v = Video::open(path)?;
    let fps = v.fps.max(1.0);
    shared.state.lock().fps = fps;
    let mut kept = 0u64;
    let mut size = 1u64;
    // A wish that brought nothing new: asked again it would run in circles, as with uneven picture times
    let mut stuck: Option<(u64, u64)> = None;
    let result = (|| loop {
        // What is to be done next: a picture that is missing now, or one ahead
        let (want, job) = {
            let mut s = shared.state.lock();
            loop {
                if s.closed { return Ok(()); }
                let w = s.want;
                let step = w.speed.abs() / 60.0;
                let back = w.speed < 0.0;
                let one = 1.0 / fps;
                // The one after the wanted one may be far away
                let next = if w.pair { find(&s.frames, w.time, fps).map(|f| f.until).filter(|u| u.is_finite()) } else { None };
                let next = |f: &Frame| next.is_some_and(|u| f.time >= u - 1e-3 && f.time <= u + 0.5 * one);
                // Drop what lies behind
                if w.speed != 0.0 { s.frames.retain(|f| next(f) || if back { f.time <= w.time + one * 1.5 && f.time > w.time - ((0.25 * -w.speed).max(one * 8.0) + 1.0).max(3.0) } else { f.until.max(f.time) >= w.time - one * 1.5 && f.time < w.time + 2.0 + w.speed }); }
                else { s.frames.retain(|f| next(f) || (f.time - w.time).abs() < 0.6 || f.time <= w.time && f.until > w.time); while s.frames.len() > 12 && !next(&s.frames[s.frames.len() - 1]) { if (s.frames[0].time - w.time).abs() > (s.frames[s.frames.len() - 1].time - w.time).abs() { s.frames.pop_front(); } else { s.frames.pop_back(); } } }
                let now = s.frames.iter().map(|f| f.bytes() as u64).sum();
                USED.fetch_add(now, Relaxed);
                USED.fetch_sub(kept, Relaxed);
                kept = now;
                let vain = stuck.is_some_and(|k| k == (w.number, w.time.to_bits()));
                if !vain && find(&s.frames, w.time, fps).is_none() { break (w, if back { Job::Back(w.time) } else { Job::Now }); }
                if w.pair && let Some(f) = find(&s.frames, w.time, fps) && f.until.is_finite() && after(&s.frames, &f, fps).is_none() {
                    if !vain { break (w, Job::Ahead(f.until + 1e-3)); }
                }
                // It was tried and there is nothing better: nobody has to wait for it any longer
                if vain && s.vain != Some(w.time.to_bits()) { s.vain = Some(w.time.to_bits()); s.came += 1; shared.come.notify_all(); parking_lot::MutexGuard::unlocked(&mut s, || (shared.ready)()); continue; }
                let room = USED.load(Relaxed) + size < *MEMORY;
                if vain {
                } else if w.speed > 0.0 && room {
                    let last = s.frames.back().map_or(w.time, |f| if f.until.is_infinite() { f64::INFINITY } else { f.time });
                    // The next picture may be further away than usual
                    let next = s.frames.back().map_or(0.0, |f| if f.until.is_finite() { f.until + 1e-3 } else { 0.0 });
                    let most = (0.35 * w.speed).max(one * 5.0);
                    if last < w.time + most { break (w, Job::Ahead((last + one.max(step * 0.9)).max(next))); }
                } else if back {
                    let first = s.frames.front().map_or(w.time, |f| f.time);
                    if first > 0.5 * one && first > w.time - (0.25 * -w.speed).max(one * 8.0) && room { break (w, Job::Back(first - one)); }
                }
                shared.wake.wait(&mut s);
            }
        };
        let before = known(&shared.state.lock().frames);
        match job {
            Job::Now | Job::Ahead(_) => {
                let t = if let Job::Ahead(t) = job { t } else { want.time };
                v.skim(want.speed > 0.0 && want.speed * fps > 200.0);
                // A newer wish that lies elsewhere stops a long search; one that is on the way does not
                let mut quick = Instant::now();
                let got = v.at(t, |at| {
                    if quick.elapsed().as_millis() < 30 { return true; }
                    quick = Instant::now();
                    let s = shared.state.lock();
                    let w = s.want;
                    !s.closed && (w.number == want.number || w.time >= at - 0.1 && w.time < t + 1.5)
                })?;
                let mut s = shared.state.lock();
                match got {
                    Some(f) => { size = f.bytes() as u64; let f = Arc::new(f); s.near = Some(f.clone()); put(&mut s.frames, f); }
                    None if s.closed => return Ok(()),
                    None => anyhow::bail!("no picture at {t:.2} s"),
                }
            }
            Job::Back(t) => {
                // From a key picture forwards, keeping only the last few before the wanted one
                v.skim(false);
                let many = ((*MEMORY / 4 / size.max(1)) as f64).clamp(4.0, 48.0);
                let from = (t - many / fps).max(0.0);
                let mut list: Vec<Frame> = vec![];
                let mut f = v.at(from, |_| !shared.state.lock().closed)?;
                while let Some(g) = f {
                    size = g.bytes() as u64;
                    if let Some(l) = list.last_mut() { l.until = g.time; }
                    let done = g.time + 0.5 / fps >= t;
                    list.push(g);
                    // The size is only known now: large pictures get fewer places
                    if list.len() as u64 > (*MEMORY / 4 / size.max(1)).clamp(4, 48) + 2 { list.remove(0); }
                    if done || shared.state.lock().closed { break; }
                    f = v.next()?;
                }
                let mut s = shared.state.lock();
                if v.ended() && let Some(l) = list.last_mut() { l.until = f64::INFINITY; }
                if s.closed { return Ok(()); }
                if list.is_empty() { anyhow::bail!("no picture at {t:.2} s"); }
                for f in list { put(&mut s.frames, Arc::new(f)); }
            }
        }
        {
            let mut s = shared.state.lock();
            s.came += 1;
            stuck = (before == known(&s.frames)).then_some((want.number, want.time.to_bits()));
        }
        shared.come.notify_all();
        (shared.ready)();
    })();
    USED.fetch_sub(kept, Relaxed);
    result
}
/// Changes when something was learned about the pictures
fn known(l: &VecDeque<Arc<Frame>>) -> (Option<f64>, Option<f64>, usize, u64) { (l.front().map(|f| f.time), l.back().map(|f| f.time), l.len(), l.iter().fold(0, |a, f| a ^ f.until.to_bits().rotate_left(7) ^ f.time.to_bits())) }
enum Job { Now, Ahead(f64), Back(f64) }
/// Keeps the list in order without doubles
fn put(l: &mut VecDeque<Arc<Frame>>, f: Arc<Frame>) {
    let n = l.partition_point(|x| x.time < f.time - 1e-4);
    if l.get(n).is_some_and(|x| (x.time - f.time).abs() < 1e-4) { l[n] = f; } else { l.insert(n, f); }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    fn wait(r: &mut Reader, t: f64, v: f64) -> Arc<Frame> {
        for _ in 0..3000 { if let (Some(f), true) = r.at(t, v) { return f; } std::thread::sleep(Duration::from_millis(1)); }
        panic!("no picture for {t}: {:?}", r.failed());
    }
    /// Needs ffmpeg to make the test file
    fn file() -> Option<String> {
        let p = std::env::temp_dir().join("vidiem-reader-test.mp4");
        if !p.exists() && !std::process::Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc=s=640x360:r=30:d=6", "-pix_fmt", "yuv420p", "-g", "60"]).arg(&p).status().is_ok_and(|s| s.success()) { return None; }
        Some(p.to_string_lossy().into_owned())
    }
    #[test] fn every_moment_forwards_backwards_and_by_jumping() {
        let Some(p) = file() else { return };
        let mut r = Reader::new(p, Box::new(|| ()));
        for i in 0..90 { let t = i as f64 / 30.0; let f = wait(&mut r, t, 1.0); assert!((f.time - t).abs() < 0.02, "{t} gave {}", f.time); }
        for i in (0..90).rev() { let t = i as f64 / 30.0; let f = wait(&mut r, t, -1.0); assert!((f.time - t).abs() < 0.02, "back {t} gave {}", f.time); }
        for t in [5.5, 0.2, 3.33, 5.9, 1.0] { let f = wait(&mut r, t, 0.0); assert!(f.time <= t + 0.01 && f.time > t - 0.04, "jump {t} gave {}", f.time); }
        // Behind the end the last picture stays
        let f = wait(&mut r, 6.4, 0.0);
        assert!(f.time > 5.9);
        for i in 0..40 { let t = i as f64 * 0.13; let f = wait(&mut r, t, 8.0); assert!((f.time - t).abs() < 0.07, "fast {t} gave {}", f.time); }
        drop(r);
        finish();
    }
    /// Slow motion needs the picture and the one after it, in every direction and while standing
    #[test] fn pairs() {
        let Some(p) = file() else { return };
        let mut r = Reader::new(p, Box::new(|| ()));
        let mut both = |t: f64, v: f64| { for _ in 0..3000 { if let (Some(a), b, true) = r.pair(t, v) { return (a, b); } std::thread::sleep(Duration::from_millis(1)); } panic!("no pair for {t} at {v}") };
        for (list, v) in [((0..60).collect::<Vec<_>>(), 0.25), ((0..60).rev().collect(), -0.25), (vec![700, 20, 333, 5], 0.0)] {
            for i in list { let t = i as f64 / 120.0; let (a, b) = both(t, v); let b = b.unwrap_or_else(|| panic!("nothing after {t} at {v}")); assert!((b.time - a.time - 1.0 / 30.0).abs() < 0.002 && a.time <= t + 0.01 && b.time > t - 1e-3, "{t}: {} {}", a.time, b.time); }
        }
        assert!(both(5.99, 0.2).1.is_none());
        drop(r);
        finish();
    }
    /// Phones film with uneven times: 0.5 seconds without a picture must neither stop nor keep the reader busy
    #[test] fn uneven_picture_times() {
        let p = std::env::temp_dir().join("vidiem-reader-uneven.mp4");
        if !p.exists() && !std::process::Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc=s=320x180:r=30:d=6", "-vf", "select='lt(mod(n,30),12)+eq(mod(n,30),20)'", "-fps_mode", "vfr", "-pix_fmt", "yuv420p"]).arg(&p).status().is_ok_and(|s| s.success()) { return; }
        let mut r = Reader::new(p.to_string_lossy().into_owned(), Box::new(|| ()));
        for speed in [1.0, -1.0, 0.0] { for i in 0..150 { let i = if speed < 0.0 { 149 - i } else { i }; let f = wait(&mut r, i as f64 / 30.0, speed); assert!(f.time <= i as f64 / 30.0 + 0.02, "{i} gave {}", f.time); } }
        // The next picture lies far away: it must be kept in every direction
        for speed in [0.2, -0.2, 0.0] {
            let mut got = None;
            for _ in 0..3000 { if let (Some(a), Some(b), true) = r.pair(1.45, speed) { got = Some((a.time, b.time)); break; } std::thread::sleep(Duration::from_millis(1)); }
            let (a, b) = got.unwrap_or_else(|| panic!("no pair at {speed}"));
            assert!((a - 11.0 / 30.0 - 1.0).abs() < 0.01 && (b - 20.0 / 30.0 - 1.0).abs() < 0.01, "{a} {b}");
            std::thread::sleep(Duration::from_millis(300));
            let a = r.shared.state.lock().came;
            std::thread::sleep(Duration::from_millis(200));
            assert!(r.shared.state.lock().came - a <= 1, "busy with a pair at {speed}");
        }
        for (t, speed) in [(1.45, 1.0), (2.8, 1.0), (2.8, -1.0), (0.0, -1.0), (5.99, 1.0)] {
            wait(&mut r, t, speed);
            std::thread::sleep(Duration::from_millis(300));
            let a = r.shared.state.lock().came;
            std::thread::sleep(Duration::from_millis(200));
            assert!(r.shared.state.lock().came - a <= 1, "busy at {t} {speed}");
        }
        drop(r);
        finish();
    }
}
