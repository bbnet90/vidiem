use std::f64::consts::{FRAC_1_SQRT_2, PI, TAU};

const SR: f64 = 48_000.0;
const DENORMAL: f32 = 1.0e-20;
const MAX_INPUT: f32 = 1.0e4;
const MAX_OUTPUT: f32 = 2.0;
const BUTTER_Q1: f64 = 0.541_196_1;
const BUTTER_Q2: f64 = 1.306_563;
const SHIFT_WINDOW: usize = 1920; // 40 ms at 48 kHz
const SHIFT_BUF_LEN: usize = 4096;
const ECHO_DELAY: usize = 14_400; // 300 ms at 48 kHz
const ECHO_FEEDBACK: f32 = 0.35;
const ECHO_MIX: f32 = 0.5;
const CLEAR_CEILING: f32 = 0.94;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tone {
    pub low: f32,
    pub mid: f32,
    pub high: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Voice {
    None,
    Clear,
    Deep,
    High,
    Robot,
    Radio,
    Phone,
    Echo,
    Hall,
    Megaphone,
}

impl Voice {
    pub fn of(id: &str) -> Self { VOICES.iter().find(|v| v.0 == id).map_or(Voice::None, |v| v.1) }
}
/// Name in the project file, voice, name in the window
pub const VOICES: [(&str, Voice, &str); 9] = [("clear", Voice::Clear, "Clear speech"), ("deep", Voice::Deep, "Deep voice"), ("high", Voice::High, "High voice"), ("robot", Voice::Robot, "Robot"), ("radio", Voice::Radio, "Radio"), ("phone", Voice::Phone, "Phone"), ("echo", Voice::Echo, "Echo"), ("hall", Voice::Hall, "Hall"), ("megaphone", Voice::Megaphone, "Megaphone")];
pub struct Effects {
    tone: Tone,
    voice: Voice,
    amount: f32,
    passthrough: bool,
    eq: ToneEq,
    proc: VoiceProc,
}

impl Effects {
    pub fn new(tone: Tone, voice: Voice, amount: f32) -> Self {
        let tone = clean_tone(tone);
        let amount = clean_amount(amount);
        let flat = tone.low == 0.0 && tone.mid == 0.0 && tone.high == 0.0;
        let passthrough = flat && (voice == Voice::None || amount == 0.0);
        let eq = ToneEq::new(tone);
        let proc = VoiceProc::new(voice);
        Self {
            tone,
            voice,
            amount,
            passthrough,
            eq,
            proc,
        }
    }

    pub fn same(&self, tone: Tone, voice: Voice, amount: f32) -> bool {
        self.tone == clean_tone(tone) && self.voice == voice && self.amount == clean_amount(amount)
    }

    pub fn run(&mut self, left: &mut [f32], right: &mut [f32]) {
        let n = left.len().min(right.len());

        if self.passthrough {
            for i in 0..n {
                left[i] = finish(clean(left[i]));
                right[i] = finish(clean(right[i]));
            }
        } else {
            let amt = self.amount;
            for i in 0..n {
                let dl = clean(left[i]);
                let dr = clean(right[i]);
                let (el, er) = self.eq.process(dl, dr);
                if amt == 0.0 || self.voice == Voice::None { left[i] = finish(el); right[i] = finish(er); continue; }
                let (wl, wr) = self.proc.process(el, er);
                let (ol, or) = if amt == 1.0 {
                    (wl, wr)
                } else {
                    (el + amt * (wl - el), er + amt * (wr - er))
                };
                left[i] = finish(ol);
                right[i] = finish(or);
            }
        }

        if left.len() > n {
            for s in &mut left[n..] {
                *s = finish(clean(*s));
            }
        } else if right.len() > n {
            for s in &mut right[n..] {
                *s = finish(clean(*s));
            }
        }
    }

    pub fn reset(&mut self) {
        self.eq.reset();
        self.proc.reset();
    }
}

#[inline]
fn clean(x: f32) -> f32 {
    if x.is_finite() {
        x.clamp(-MAX_INPUT, MAX_INPUT)
    } else {
        0.0
    }
}

#[inline]
fn finish(x: f32) -> f32 {
    if x.is_finite() {
        x.clamp(-MAX_OUTPUT, MAX_OUTPUT)
    } else {
        0.0
    }
}

#[inline]
fn flush(x: f32) -> f32 {
    if !x.is_finite() || x.abs() < DENORMAL {
        0.0
    } else {
        x
    }
}

fn clean_signed(x: f32) -> f32 {
    if x.is_finite() {
        x.clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

fn clean_amount(x: f32) -> f32 {
    if x.is_finite() {
        x.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn clean_tone(t: Tone) -> Tone {
    Tone {
        low: clean_signed(t.low),
        mid: clean_signed(t.mid),
        high: clean_signed(t.high),
    }
}

#[inline]
fn saturate(x: f32, drive: f32) -> f32 {
    (x * drive).tanh() / drive.tanh()
}

#[derive(Clone, Copy)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    s1: [f32; 2],
    s2: [f32; 2],
}

impl Biquad {
    fn from_coeffs(b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64) -> Self {
        let inv = 1.0 / a0;
        Self {
            b0: (b0 * inv) as f32,
            b1: (b1 * inv) as f32,
            b2: (b2 * inv) as f32,
            a1: (a1 * inv) as f32,
            a2: (a2 * inv) as f32,
            s1: [0.0; 2],
            s2: [0.0; 2],
        }
    }

    fn low_pass(freq: f64, q: f64) -> Self {
        let w0 = TAU * freq / SR;
        let (sin_w0, cos_w0) = w0.sin_cos();
        let alpha = sin_w0 / (2.0 * q);
        let b0 = (1.0 - cos_w0) * 0.5;
        Self::from_coeffs(b0, 1.0 - cos_w0, b0, 1.0 + alpha, -2.0 * cos_w0, 1.0 - alpha)
    }

    fn high_pass(freq: f64, q: f64) -> Self {
        let w0 = TAU * freq / SR;
        let (sin_w0, cos_w0) = w0.sin_cos();
        let alpha = sin_w0 / (2.0 * q);
        let b0 = (1.0 + cos_w0) * 0.5;
        Self::from_coeffs(b0, -(1.0 + cos_w0), b0, 1.0 + alpha, -2.0 * cos_w0, 1.0 - alpha)
    }

    fn peaking(freq: f64, q: f64, db: f64) -> Self {
        let a = 10.0_f64.powf(db / 40.0);
        let w0 = TAU * freq / SR;
        let (sin_w0, cos_w0) = w0.sin_cos();
        let alpha = sin_w0 / (2.0 * q);
        Self::from_coeffs(
            1.0 + alpha * a,
            -2.0 * cos_w0,
            1.0 - alpha * a,
            1.0 + alpha / a,
            -2.0 * cos_w0,
            1.0 - alpha / a,
        )
    }

    fn low_shelf(freq: f64, db: f64) -> Self {
        let a = 10.0_f64.powf(db / 40.0);
        let w0 = TAU * freq / SR;
        let (sin_w0, cos_w0) = w0.sin_cos();
        let alpha = sin_w0 * FRAC_1_SQRT_2;
        let k = 2.0 * a.sqrt() * alpha;
        Self::from_coeffs(
            a * ((a + 1.0) - (a - 1.0) * cos_w0 + k),
            2.0 * a * ((a - 1.0) - (a + 1.0) * cos_w0),
            a * ((a + 1.0) - (a - 1.0) * cos_w0 - k),
            (a + 1.0) + (a - 1.0) * cos_w0 + k,
            -2.0 * ((a - 1.0) + (a + 1.0) * cos_w0),
            (a + 1.0) + (a - 1.0) * cos_w0 - k,
        )
    }

    fn high_shelf(freq: f64, db: f64) -> Self {
        let a = 10.0_f64.powf(db / 40.0);
        let w0 = TAU * freq / SR;
        let (sin_w0, cos_w0) = w0.sin_cos();
        let alpha = sin_w0 * FRAC_1_SQRT_2;
        let k = 2.0 * a.sqrt() * alpha;
        Self::from_coeffs(
            a * ((a + 1.0) + (a - 1.0) * cos_w0 + k),
            -2.0 * a * ((a - 1.0) + (a + 1.0) * cos_w0),
            a * ((a + 1.0) + (a - 1.0) * cos_w0 - k),
            (a + 1.0) - (a - 1.0) * cos_w0 + k,
            2.0 * ((a - 1.0) - (a + 1.0) * cos_w0),
            (a + 1.0) - (a - 1.0) * cos_w0 - k,
        )
    }

    #[inline]
    fn process_stereo(&mut self, l: f32, r: f32) -> (f32, f32) {
        (self.step(0, l), self.step(1, r))
    }

    #[inline]
    fn step(&mut self, ch: usize, x: f32) -> f32 {
        let y = self.b0 * x + self.s1[ch];
        let s1 = self.b1 * x - self.a1 * y + self.s2[ch];
        let s2 = self.b2 * x - self.a2 * y;
        self.s1[ch] = flush(s1);
        self.s2[ch] = flush(s2);
        y
    }

    fn reset(&mut self) {
        self.s1 = [0.0; 2];
        self.s2 = [0.0; 2];
    }
}

struct ToneEq {
    low: Option<Biquad>,
    mid: Option<Biquad>,
    high: Option<Biquad>,
}

impl ToneEq {
    fn new(tone: Tone) -> Self {
        Self {
            low: (tone.low != 0.0).then(|| Biquad::low_shelf(120.0, tone.low as f64 * 12.0)),
            mid: (tone.mid != 0.0).then(|| Biquad::peaking(1200.0, 0.8, tone.mid as f64 * 12.0)),
            high: (tone.high != 0.0).then(|| Biquad::high_shelf(7000.0, tone.high as f64 * 12.0)),
        }
    }

    #[inline]
    fn process(&mut self, mut l: f32, mut r: f32) -> (f32, f32) {
        if let Some(f) = self.low.as_mut() {
            (l, r) = f.process_stereo(l, r);
        }
        if let Some(f) = self.mid.as_mut() {
            (l, r) = f.process_stereo(l, r);
        }
        if let Some(f) = self.high.as_mut() {
            (l, r) = f.process_stereo(l, r);
        }
        (l, r)
    }

    fn reset(&mut self) {
        if let Some(f) = self.low.as_mut() {
            f.reset();
        }
        if let Some(f) = self.mid.as_mut() {
            f.reset();
        }
        if let Some(f) = self.high.as_mut() {
            f.reset();
        }
    }
}

struct DelayLine {
    buf: Vec<f32>,
    pos: usize,
}

impl DelayLine {
    fn new(len: usize) -> Self {
        Self {
            buf: vec![0.0; len.max(1)],
            pos: 0,
        }
    }

    #[inline]
    fn read(&self) -> f32 {
        self.buf[self.pos]
    }

    #[inline]
    fn write(&mut self, x: f32) {
        self.buf[self.pos] = flush(x);
        self.pos += 1;
        if self.pos == self.buf.len() {
            self.pos = 0;
        }
    }

    fn reset(&mut self) {
        self.buf.fill(0.0);
        self.pos = 0;
    }
}

struct Allpass {
    delay: DelayLine,
    gain: f32,
}

impl Allpass {
    fn new(len: usize, gain: f32) -> Self {
        Self {
            delay: DelayLine::new(len),
            gain,
        }
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let d = self.delay.read();
        let v = x + self.gain * d;
        self.delay.write(v);
        d - self.gain * v
    }

    fn reset(&mut self) {
        self.delay.reset();
    }
}

struct ClearState {
    hp: Biquad,
    cut: Biquad,
    boost: Biquad,
    env: f32,
    attack: f32,
    release: f32,
    thresh: f32,
    makeup: f32,
}

impl ClearState {
    fn new() -> Self {
        Self {
            hp: Biquad::high_pass(80.0, FRAC_1_SQRT_2),
            cut: Biquad::peaking(300.0, 1.0, -2.5),
            boost: Biquad::peaking(3500.0, 0.9, 3.0),
            env: 0.0,
            attack: (-1.0 / (0.005 * SR)).exp() as f32,
            release: (-1.0 / (0.120 * SR)).exp() as f32,
            thresh: 10.0_f64.powf(-18.0 / 20.0) as f32,
            makeup: 10.0_f64.powf(6.0 / 20.0) as f32,
        }
    }

    #[inline]
    fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        let (l, r) = self.hp.process_stereo(l, r);
        let (l, r) = self.cut.process_stereo(l, r);
        let (l, r) = self.boost.process_stereo(l, r);

        let level = l.abs().max(r.abs());
        let c = if level > self.env {
            self.attack
        } else {
            self.release
        };
        self.env = flush(c * self.env + (1.0 - c) * level);

        // Ratio 3:1 reduces gain by (thresh / env)^(2/3) above threshold.
        let comp = if self.env > self.thresh {
            let ratio = (self.thresh / self.env).cbrt();
            ratio * ratio
        } else {
            1.0
        };
        let gain = comp * self.makeup;
        let mut ol = l * gain;
        let mut or = r * gain;

        let pk = ol.abs().max(or.abs());
        if pk > CLEAR_CEILING {
            let s = CLEAR_CEILING / pk;
            ol *= s;
            or *= s;
        }
        (ol, or)
    }

    fn reset(&mut self) {
        self.hp.reset();
        self.cut.reset();
        self.boost.reset();
        self.env = 0.0;
    }
}

struct PitchShiftState {
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    pos: usize,
    phase: f64,
    inc: f64,
    down: bool,
}

impl PitchShiftState {
    fn new(semitones: f64) -> Self {
        let rate = 2.0_f64.powf(semitones / 12.0);
        Self {
            buf_l: vec![0.0; SHIFT_BUF_LEN],
            buf_r: vec![0.0; SHIFT_BUF_LEN],
            pos: 0,
            phase: 0.0,
            inc: (1.0 - rate).abs() / SHIFT_WINDOW as f64,
            down: rate < 1.0,
        }
    }

    #[inline]
    fn read_lerp(buf: &[f32], pos: usize, delay: f64) -> f32 {
        let mask = SHIFT_BUF_LEN - 1;
        let whole = delay as usize;
        let frac = (delay - whole as f64) as f32;
        let i0 = pos.wrapping_sub(whole) & mask;
        let i1 = i0.wrapping_sub(1) & mask;
        buf[i0] + frac * (buf[i1] - buf[i0])
    }

    #[inline]
    fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        self.buf_l[self.pos] = flush(l);
        self.buf_r[self.pos] = flush(r);

        let p0 = self.phase;
        let p1 = if p0 < 0.5 { p0 + 0.5 } else { p0 - 0.5 };
        let w = SHIFT_WINDOW as f64;
        let (d0, d1) = if self.down {
            (1.0 + p0 * w, 1.0 + p1 * w)
        } else {
            (1.0 + (1.0 - p0) * w, 1.0 + (1.0 - p1) * w)
        };

        let (s, c) = (p0 * PI).sin_cos();
        let w0 = s as f32;
        let w1 = c.abs() as f32;

        let ol = w0 * Self::read_lerp(&self.buf_l, self.pos, d0)
            + w1 * Self::read_lerp(&self.buf_l, self.pos, d1);
        let or = w0 * Self::read_lerp(&self.buf_r, self.pos, d0)
            + w1 * Self::read_lerp(&self.buf_r, self.pos, d1);

        self.pos = (self.pos + 1) & (SHIFT_BUF_LEN - 1);
        self.phase += self.inc;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
        (ol, or)
    }

    fn reset(&mut self) {
        self.buf_l.fill(0.0);
        self.buf_r.fill(0.0);
        self.pos = 0;
        self.phase = 0.0;
    }
}

struct RobotState {
    phase: f64,
    inc: f64,
    comb_l: DelayLine,
    comb_r: DelayLine,
}

impl RobotState {
    fn new() -> Self {
        Self {
            phase: 0.0,
            inc: 50.0 / SR,
            comb_l: DelayLine::new(240), // 5 ms
            comb_r: DelayLine::new(240),
        }
    }

    #[inline]
    fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        let carrier = (self.phase * TAU).sin() as f32;
        self.phase += self.inc;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }

        let rl = l * carrier;
        let rr = r * carrier;
        let cl = self.comb_l.read();
        let cr = self.comb_r.read();
        self.comb_l.write(rl + 0.55 * cl);
        self.comb_r.write(rr + 0.55 * cr);
        (0.65 * rl + 0.35 * cl, 0.65 * rr + 0.35 * cr)
    }

    fn reset(&mut self) {
        self.phase = 0.0;
        self.comb_l.reset();
        self.comb_r.reset();
    }
}

struct RadioState {
    hp: Biquad,
    lp: Biquad,
}

impl RadioState {
    fn new() -> Self {
        Self {
            hp: Biquad::high_pass(300.0, FRAC_1_SQRT_2),
            lp: Biquad::low_pass(4500.0, FRAC_1_SQRT_2),
        }
    }

    #[inline]
    fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        let (l, r) = self.hp.process_stereo(l, r);
        let (l, r) = self.lp.process_stereo(l, r);
        (saturate(l, 2.0) * 0.95, saturate(r, 2.0) * 0.95)
    }

    fn reset(&mut self) {
        self.hp.reset();
        self.lp.reset();
    }
}

struct PhoneState {
    hp1: Biquad,
    hp2: Biquad,
    lp1: Biquad,
    lp2: Biquad,
}

impl PhoneState {
    fn new() -> Self {
        Self {
            hp1: Biquad::high_pass(400.0, BUTTER_Q1),
            hp2: Biquad::high_pass(400.0, BUTTER_Q2),
            lp1: Biquad::low_pass(3000.0, BUTTER_Q1),
            lp2: Biquad::low_pass(3000.0, BUTTER_Q2),
        }
    }

    #[inline]
    fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        let (l, r) = self.hp1.process_stereo(l, r);
        let (l, r) = self.hp2.process_stereo(l, r);
        let (l, r) = self.lp1.process_stereo(l, r);
        self.lp2.process_stereo(l, r)
    }

    fn reset(&mut self) {
        self.hp1.reset();
        self.hp2.reset();
        self.lp1.reset();
        self.lp2.reset();
    }
}

struct EchoState {
    delay_l: DelayLine,
    delay_r: DelayLine,
}

impl EchoState {
    fn new() -> Self {
        Self {
            delay_l: DelayLine::new(ECHO_DELAY),
            delay_r: DelayLine::new(ECHO_DELAY),
        }
    }

    #[inline]
    fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        let dl = self.delay_l.read();
        let dr = self.delay_r.read();
        self.delay_l.write(l + ECHO_FEEDBACK * dl);
        self.delay_r.write(r + ECHO_FEEDBACK * dr);
        (l + ECHO_MIX * dl, r + ECHO_MIX * dr)
    }

    fn reset(&mut self) {
        self.delay_l.reset();
        self.delay_r.reset();
    }
}

struct HallState {
    ap_l: Allpass,
    ap_r: Allpass,
    lines: [DelayLine; 4],
    lp: [f32; 4],
    damp: f32,
    feedback: f32,
}

impl HallState {
    fn new() -> Self {
        Self {
            ap_l: Allpass::new(347, 0.5),
            ap_r: Allpass::new(373, 0.5),
            lines: [
                DelayLine::new(1423),
                DelayLine::new(1777),
                DelayLine::new(2111),
                DelayLine::new(2503),
            ],
            lp: [0.0; 4],
            damp: 0.35,
            feedback: 0.80,
        }
    }

    #[inline]
    fn damp_one(&mut self, i: usize, x: f32) -> f32 {
        let y = x * (1.0 - self.damp) + self.lp[i] * self.damp;
        let y = flush(y);
        self.lp[i] = y;
        y
    }

    #[inline]
    fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        let dl = self.ap_l.process(l);
        let dr = self.ap_r.process(r);

        let y0 = self.lines[0].read();
        let y1 = self.lines[1].read();
        let y2 = self.lines[2].read();
        let y3 = self.lines[3].read();

        let f0 = self.damp_one(0, y0);
        let f1 = self.damp_one(1, y1);
        let f2 = self.damp_one(2, y2);
        let f3 = self.damp_one(3, y3);

        let t0 = f0 + f1;
        let t1 = f0 - f1;
        let t2 = f2 + f3;
        let t3 = f2 - f3;
        let g = 0.5 * self.feedback;
        let m0 = (t0 + t2) * g;
        let m1 = (t1 + t3) * g;
        let m2 = (t0 - t2) * g;
        let m3 = (t1 - t3) * g;

        self.lines[0].write(m0 + 0.5 * dl);
        self.lines[1].write(m1 + 0.5 * dr);
        self.lines[2].write(m2 + 0.35 * (dl + dr));
        self.lines[3].write(m3 + 0.35 * (dl - dr));

        let rev_l = 0.4 * (y0 + y2) + 0.2 * (y1 - y3);
        let rev_r = 0.4 * (y1 + y3) + 0.2 * (y0 - y2);
        (l + 0.9 * rev_l, r + 0.9 * rev_r)
    }

    fn reset(&mut self) {
        self.ap_l.reset();
        self.ap_r.reset();
        for line in &mut self.lines {
            line.reset();
        }
        self.lp = [0.0; 4];
    }
}

struct MegaphoneState {
    hp: Biquad,
    lp: Biquad,
    peak: Biquad,
    comb_l: DelayLine,
    comb_r: DelayLine,
}

impl MegaphoneState {
    fn new() -> Self {
        Self {
            hp: Biquad::high_pass(500.0, FRAC_1_SQRT_2),
            lp: Biquad::low_pass(3500.0, FRAC_1_SQRT_2),
            peak: Biquad::peaking(2000.0, 1.2, 4.0),
            comb_l: DelayLine::new(144), // 3 ms
            comb_r: DelayLine::new(144),
        }
    }

    #[inline]
    fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        let (l, r) = self.hp.process_stereo(l, r);
        let (l, r) = self.lp.process_stereo(l, r);
        let (l, r) = self.peak.process_stereo(l, r);

        let sl = saturate(l, 6.0) * 0.9;
        let sr = saturate(r, 6.0) * 0.9;
        let cl = self.comb_l.read();
        let cr = self.comb_r.read();
        self.comb_l.write(sl + 0.35 * cl);
        self.comb_r.write(sr + 0.35 * cr);
        (0.75 * sl + 0.25 * cl, 0.75 * sr + 0.25 * cr)
    }

    fn reset(&mut self) {
        self.hp.reset();
        self.lp.reset();
        self.peak.reset();
        self.comb_l.reset();
        self.comb_r.reset();
    }
}

enum VoiceProc {
    None,
    Clear(ClearState),
    Shift(PitchShiftState),
    Robot(RobotState),
    Radio(RadioState),
    Phone(PhoneState),
    Echo(EchoState),
    Hall(HallState),
    Megaphone(MegaphoneState),
}

impl VoiceProc {
    fn new(voice: Voice) -> Self {
        match voice {
            Voice::None => Self::None,
            Voice::Clear => Self::Clear(ClearState::new()),
            Voice::Deep => Self::Shift(PitchShiftState::new(-4.0)),
            Voice::High => Self::Shift(PitchShiftState::new(5.0)),
            Voice::Robot => Self::Robot(RobotState::new()),
            Voice::Radio => Self::Radio(RadioState::new()),
            Voice::Phone => Self::Phone(PhoneState::new()),
            Voice::Echo => Self::Echo(EchoState::new()),
            Voice::Hall => Self::Hall(HallState::new()),
            Voice::Megaphone => Self::Megaphone(MegaphoneState::new()),
        }
    }

    #[inline]
    fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        match self {
            Self::None => (l, r),
            Self::Clear(s) => s.process(l, r),
            Self::Shift(s) => s.process(l, r),
            Self::Robot(s) => s.process(l, r),
            Self::Radio(s) => s.process(l, r),
            Self::Phone(s) => s.process(l, r),
            Self::Echo(s) => s.process(l, r),
            Self::Hall(s) => s.process(l, r),
            Self::Megaphone(s) => s.process(l, r),
        }
    }

    fn reset(&mut self) {
        match self {
            Self::None => {}
            Self::Clear(s) => s.reset(),
            Self::Shift(s) => s.reset(),
            Self::Robot(s) => s.reset(),
            Self::Radio(s) => s.reset(),
            Self::Phone(s) => s.reset(),
            Self::Echo(s) => s.reset(),
            Self::Hall(s) => s.reset(),
            Self::Megaphone(s) => s.reset(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLAT: Tone = Tone {
        low: 0.0,
        mid: 0.0,
        high: 0.0,
    };

    const ALL_VOICES: [Voice; 10] = [
        Voice::None,
        Voice::Clear,
        Voice::Deep,
        Voice::High,
        Voice::Robot,
        Voice::Radio,
        Voice::Phone,
        Voice::Echo,
        Voice::Hall,
        Voice::Megaphone,
    ];

    fn make_sine(freq: f64, amp: f32, len: usize) -> Vec<f32> {
        (0..len)
            .map(|i| amp * (TAU * freq * i as f64 / SR).sin() as f32)
            .collect()
    }

    fn rms(xs: &[f32]) -> f64 {
        let sum: f64 = xs.iter().map(|&x| (x as f64) * (x as f64)).sum();
        (sum / xs.len() as f64).sqrt()
    }

    fn measure_gain_db(fx: &mut Effects, freq: f64, amp: f32) -> f64 {
        let skip = 4800;
        let len = skip + 24_000;
        let input = make_sine(freq, amp, len);
        let mut l = input.clone();
        let mut r = input.clone();
        fx.run(&mut l, &mut r);
        let in_rms = rms(&input[skip..]);
        let out_rms = rms(&l[skip..]);
        20.0 * (out_rms / in_rms).log10()
    }

    fn measure_pitch_hz(voice: Voice) -> f64 {
        let skip = 4800;
        let len = 48_000;
        let mut l = make_sine(440.0, 0.5, len);
        let mut r = l.clone();
        let mut fx = Effects::new(FLAT, voice, 1.0);
        fx.run(&mut l, &mut r);
        let seg = &l[skip..];
        let crossings = seg
            .windows(2)
            .filter(|w| w[0] <= 0.0 && w[1] > 0.0)
            .count();
        crossings as f64 * SR / (seg.len() - 1) as f64
    }

    fn make_signal(len: usize) -> (Vec<f32>, Vec<f32>) {
        let mut l = Vec::with_capacity(len);
        let mut r = Vec::with_capacity(len);
        for i in 0..len {
            let t = i as f64 / SR;
            let a = 0.35 * (TAU * 220.0 * t).sin() + 0.2 * (TAU * 1300.0 * t).sin();
            let b = 0.3 * (TAU * 330.0 * t).sin() + 0.25 * (TAU * 2100.0 * t).cos();
            l.push(a as f32);
            r.push(b as f32);
        }
        (l, r)
    }

    #[test]
    fn identity_and_same() {
        let (orig_l, orig_r) = make_signal(512);

        let mut fx_none = Effects::new(FLAT, Voice::None, 1.0);
        let mut l = orig_l.clone();
        let mut r = orig_r.clone();
        fx_none.run(&mut l, &mut r);
        assert_eq!(l, orig_l);
        assert_eq!(r, orig_r);

        let tone = Tone {
            low: 1.0,
            mid: -0.7,
            high: 0.9,
        };
        let mut fx_zero = Effects::new(tone, Voice::Hall, 0.0);
        let mut l = orig_l.clone();
        let mut r = orig_r.clone();
        fx_zero.run(&mut l, &mut r);
        // No voice, but the tone is still heard
        let mut fx_tone = Effects::new(tone, Voice::None, 1.0);
        let (mut a, mut b) = (orig_l.clone(), orig_r.clone());
        fx_tone.run(&mut a, &mut b);
        assert_eq!(l, a);
        assert_eq!(r, b);
        assert_ne!(l, orig_l);
        let mut fx_off = Effects::new(FLAT, Voice::Hall, 0.0);
        let (mut a, mut b) = (orig_l.clone(), orig_r.clone());
        fx_off.run(&mut a, &mut b);
        assert_eq!((a, b), (orig_l.clone(), orig_r.clone()));

        assert!(fx_zero.same(tone, Voice::Hall, 0.0));
        assert!(fx_zero.same(tone, Voice::Hall, -2.0));
        assert!(fx_zero.same(tone, Voice::Hall, f32::NAN));
        assert!(!fx_zero.same(FLAT, Voice::Hall, 0.0));
        assert!(!fx_zero.same(tone, Voice::Echo, 0.0));
        assert!(!fx_zero.same(tone, Voice::Hall, 0.5));
    }

    #[test]
    fn tone_band_gains() {
        let cases = [
            (
                Tone {
                    low: 1.0,
                    mid: 0.0,
                    high: 0.0,
                },
                60.0,
                12.0,
            ),
            (
                Tone {
                    low: -1.0,
                    mid: 0.0,
                    high: 0.0,
                },
                60.0,
                -12.0,
            ),
            (
                Tone {
                    low: 0.5,
                    mid: 0.0,
                    high: 0.0,
                },
                60.0,
                6.0,
            ),
            (
                Tone {
                    low: 0.0,
                    mid: 1.0,
                    high: 0.0,
                },
                1200.0,
                12.0,
            ),
            (
                Tone {
                    low: 0.0,
                    mid: -1.0,
                    high: 0.0,
                },
                1200.0,
                -12.0,
            ),
            (
                Tone {
                    low: 0.0,
                    mid: 0.0,
                    high: 1.0,
                },
                14_000.0,
                12.0,
            ),
            (
                Tone {
                    low: 0.0,
                    mid: 0.0,
                    high: -1.0,
                },
                14_000.0,
                -12.0,
            ),
        ];

        for (tone, freq, expected_db) in cases {
            let mut fx = Effects::new(tone, Voice::None, 1.0);
            let measured = measure_gain_db(&mut fx, freq, 0.2);
            assert!(
                (measured - expected_db).abs() < 1.0,
                "tone {tone:?} at {freq} Hz: expected {expected_db} dB, got {measured:.2} dB"
            );
        }
    }

    #[test]
    fn pitch_shift_deep_and_high() {
        let deep_target = 440.0 * 2.0_f64.powf(-4.0 / 12.0);
        let deep_hz = measure_pitch_hz(Voice::Deep);
        assert!(
            ((deep_hz - deep_target) / deep_target).abs() < 0.03,
            "deep expected ~{deep_target:.2} Hz, got {deep_hz:.2} Hz"
        );

        let high_target = 440.0 * 2.0_f64.powf(5.0 / 12.0);
        let high_hz = measure_pitch_hz(Voice::High);
        assert!(
            ((high_hz - high_target) / high_target).abs() < 0.03,
            "high expected ~{high_target:.2} Hz, got {high_hz:.2} Hz"
        );
    }

    #[test]
    fn phone_bandpass_attenuation() {
        let mut fx_low = Effects::new(FLAT, Voice::Phone, 1.0);
        let g100 = measure_gain_db(&mut fx_low, 100.0, 0.5);
        assert!(g100 < -18.0, "100 Hz gain was {g100:.2} dB");

        let mut fx_high = Effects::new(FLAT, Voice::Phone, 1.0);
        let g8000 = measure_gain_db(&mut fx_high, 8000.0, 0.5);
        assert!(g8000 < -18.0, "8000 Hz gain was {g8000:.2} dB");

        let mut fx_mid = Effects::new(FLAT, Voice::Phone, 1.0);
        let g1000 = measure_gain_db(&mut fx_mid, 1000.0, 0.5);
        assert!(g1000 > -3.0, "1000 Hz passband gain was {g1000:.2} dB");
    }

    #[test]
    fn echo_second_impulse_at_14400() {
        let mut l = vec![0.0; 30_000];
        let mut r = vec![0.0; 30_000];
        l[0] = 1.0;
        r[0] = 1.0;

        let mut fx = Effects::new(FLAT, Voice::Echo, 1.0);
        fx.run(&mut l, &mut r);

        assert!((l[0] - 1.0).abs() < 1e-6);
        assert!(l[1..14_400].iter().all(|&x| x == 0.0));
        assert!((l[14_400] - 0.5).abs() < 1e-6);
        assert!((r[14_400] - 0.5).abs() < 1e-6);
        assert!(l[14_401..28_800].iter().all(|&x| x == 0.0));
        assert!((l[28_800] - 0.175).abs() < 1e-6);
    }

    #[test]
    fn block_size_invariance() {
        let (orig_l, orig_r) = make_signal(5000);
        let tone = Tone {
            low: 0.4,
            mid: -0.3,
            high: 0.5,
        };

        for voice in ALL_VOICES {
            let mut ref_l = orig_l.clone();
            let mut ref_r = orig_r.clone();
            let mut ref_fx = Effects::new(tone, voice, 0.8);
            ref_fx.run(&mut ref_l, &mut ref_r);

            for &block in &[1usize, 7, 480, 4096] {
                let mut l = orig_l.clone();
                let mut r = orig_r.clone();
                let mut fx = Effects::new(tone, voice, 0.8);
                for (lc, rc) in l.chunks_mut(block).zip(r.chunks_mut(block)) {
                    fx.run(lc, rc);
                }
                for i in 0..ref_l.len() {
                    assert!(
                        (l[i] - ref_l[i]).abs() < 1e-6 && (r[i] - ref_r[i]).abs() < 1e-6,
                        "mismatch for {voice:?} block {block} at {i}"
                    );
                }
            }
        }
    }

    #[test]
    fn reset_restores_initial_state() {
        let (orig_l, orig_r) = make_signal(2048);
        let (dirty_l, dirty_r) = make_signal(1500);
        let tone = Tone {
            low: -0.5,
            mid: 0.6,
            high: -0.2,
        };

        for voice in ALL_VOICES {
            let mut fx = Effects::new(tone, voice, 0.9);
            let mut l1 = orig_l.clone();
            let mut r1 = orig_r.clone();
            fx.run(&mut l1, &mut r1);

            let mut dl = dirty_l.clone();
            let mut dr = dirty_r.clone();
            fx.run(&mut dl, &mut dr);

            fx.reset();
            let mut l2 = orig_l.clone();
            let mut r2 = orig_r.clone();
            fx.run(&mut l2, &mut r2);

            assert_eq!(l1, l2, "left mismatch after reset for {voice:?}");
            assert_eq!(r1, r2, "right mismatch after reset for {voice:?}");
        }
    }

    #[test]
    fn nan_inf_and_edge_inputs() {
        let weird_l = vec![
            f32::NAN,
            0.25,
            f32::INFINITY,
            f32::NEG_INFINITY,
            1.0e20,
            -1.0e20,
            0.0,
            -0.5,
            f32::NAN,
            0.1,
        ];
        let weird_r = vec![
            -0.1,
            f32::NAN,
            -1.0e20,
            1.0e20,
            f32::NEG_INFINITY,
            f32::INFINITY,
            0.5,
            0.0,
            -0.25,
            f32::NAN,
        ];
        let tone = Tone {
            low: 1.0,
            mid: 1.0,
            high: 1.0,
        };

        for voice in ALL_VOICES {
            let mut fx = Effects::new(tone, voice, 1.0);
            let mut l = weird_l.clone();
            let mut r = weird_r.clone();
            fx.run(&mut l, &mut r);
            for &s in l.iter().chain(r.iter()) {
                assert!(s.is_finite() && s.abs() <= 2.0, "bad output {s} for {voice:?}");
            }

            let mut empty_l = [];
            let mut empty_r = [];
            fx.run(&mut empty_l, &mut empty_r);

            let mut short_l = [0.2, f32::NAN];
            let mut long_r = [0.2, 0.3, f32::NAN, 5.0];
            fx.run(&mut short_l, &mut long_r);
            for &s in short_l.iter().chain(long_r.iter()) {
                assert!(s.is_finite() && s.abs() <= 2.0);
            }
        }

        let mut fx_nan = Effects::new(
            Tone {
                low: f32::NAN,
                mid: f32::INFINITY,
                high: f32::NEG_INFINITY,
            },
            Voice::None,
            f32::NAN,
        );
        let mut l = [f32::NAN, 0.5];
        let mut r = [0.5, f32::INFINITY];
        fx_nan.run(&mut l, &mut r);
        assert_eq!(l, [0.0, 0.5]);
        assert_eq!(r, [0.5, 0.0]);
    }

    #[test]
    fn clear_boosts_quiet_and_limits_peaks() {
        let mut quiet = make_sine(1000.0, 0.05, 16_000);
        let mut quiet_r = quiet.clone();
        let in_rms = rms(&quiet[4000..]);
        let mut fx = Effects::new(FLAT, Voice::Clear, 1.0);
        fx.run(&mut quiet, &mut quiet_r);
        let out_rms = rms(&quiet[4000..]);
        assert!(out_rms > in_rms * 1.5, "quiet speech not lifted enough");

        let mut loud = make_sine(1000.0, 1.0, 16_000);
        let mut loud_r = loud.clone();
        fx.reset();
        fx.run(&mut loud, &mut loud_r);
        let peak = loud.iter().fold(0.0_f32, |m, &x| m.max(x.abs()));
        assert!(peak < 0.95, "peak {peak} exceeded 0.95");
    }

    #[test]
    fn hall_produces_stereo_tail() {
        let mut l = vec![0.0; 12_000];
        let mut r = vec![0.0; 12_000];
        l[0] = 1.0;

        let mut fx = Effects::new(FLAT, Voice::Hall, 1.0);
        fx.run(&mut l, &mut r);

        let tail_l = rms(&l[1000..]);
        let tail_r = rms(&r[1000..]);
        assert!(tail_l > 1e-3 && tail_r > 1e-3);
        assert!(l[1000..].iter().zip(&r[1000..]).any(|(a, b)| (a - b).abs() > 1e-4));
    }

    #[test]
    fn robot_radio_megaphone_are_active_and_bounded() {
        let (orig_l, orig_r) = make_signal(4000);
        for voice in [Voice::Robot, Voice::Radio, Voice::Megaphone] {
            let mut l = orig_l.clone();
            let mut r = orig_r.clone();
            let mut fx = Effects::new(FLAT, voice, 1.0);
            fx.run(&mut l, &mut r);
            assert!(rms(&l) > 1e-2);
            assert!(l.iter().all(|&x| x.is_finite() && x.abs() <= 2.0));
            assert!(r.iter().all(|&x| x.is_finite() && x.abs() <= 2.0));
            assert!(l.iter().zip(&orig_l).any(|(a, b)| (a - b).abs() > 1e-2));
        }
    }
}
