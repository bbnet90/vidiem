use std::cell::RefCell;
use std::sync::Arc;

use realfft::num_complex::Complex;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};

pub const FFT: usize = 2048;
pub const HOP: usize = 512;

const BINS: usize = FFT / 2 + 1;
const LAST_BIN: usize = FFT / 2;
const OVERLAP: usize = FFT / HOP;
const TEMP_RADIUS: usize = 2;
const WIN_FRAMES: usize = TEMP_RADIUS * 2 + 1;
const MIN_FRAMES: usize = 8;
const CHUNK_FRAMES: usize = 128;
const SILENCE_ENERGY: f64 = 1e-24;

// Percentiles of stationary Gaussian noise magnitudes underestimate the mean:
// interior bins are Rayleigh, DC and Nyquist are half-normal.
const PERCENTILE: f64 = 0.15;

const FLOOR_DB_MAX: f64 = -24.0;
const OVER_SUB_MAX: f64 = 2.0;

/// Extra source samples needed before and after a block.
pub const REACH: usize = (OVERLAP + TEMP_RADIUS) * HOP;

// Synthesis scale folds in both the 1/FFT inverse transform factor and the
// 1/2 overlap-add normalization of periodic sqrt-Hann windows at 75% overlap.
const SYN_SCALE: f64 = 0.5 / FFT as f64;

fn make_analysis_window() -> Vec<f64> {
    let mut win = Vec::with_capacity(FFT);
    for n in 0..FFT {
        win.push(((std::f64::consts::PI * n as f64) / FFT as f64).sin());
    }
    win
}

fn make_synthesis_window(analysis_win: &[f64]) -> Vec<f64> {
    analysis_win.iter().map(|&w| w * SYN_SCALE).collect()
}

/// Learns the steady noise: call `add` with mono pieces of the source (any length), then `done()`.
/// The noise level of every frequency is a low percentile (about 15%) of its magnitude over time,
/// corrected so that it estimates the mean magnitude of steady noise. Ignores frames of digital
/// silence. With fewer than 8 usable frames `done()` returns `None`.
pub struct NoiseProfile {
    buf: Vec<f64>,
    r2c: Arc<dyn RealToComplex<f64>>,
    fft_in: Vec<f64>,
    fft_out: Vec<Complex<f64>>,
    scratch: Vec<Complex<f64>>,
    analysis_win: Vec<f64>,
    chunks: Vec<Vec<f32>>,
    fill: usize,
    chunk_pos: usize,
    frames: usize,
}

impl Default for NoiseProfile {
    fn default() -> Self {
        Self::new()
    }
}

impl NoiseProfile {
    pub fn new() -> Self {
        let mut planner = RealFftPlanner::<f64>::new();
        let r2c = planner.plan_fft_forward(FFT);
        let fft_in = r2c.make_input_vec();
        let fft_out = r2c.make_output_vec();
        let scratch = r2c.make_scratch_vec();
        Self {
            buf: vec![0.0; FFT],
            r2c,
            fft_in,
            fft_out,
            scratch,
            analysis_win: make_analysis_window(),
            chunks: Vec::new(),
            fill: 0,
            chunk_pos: CHUNK_FRAMES,
            frames: 0,
        }
    }

    pub fn add(&mut self, mono: &[f32]) {
        let mut pos = 0;
        let len = mono.len();
        while pos < len {
            let need = FFT - self.fill;
            let avail = len - pos;
            let take = avail.min(need);
            for i in 0..take {
                let raw = mono[pos + i];
                self.buf[self.fill + i] = if raw.is_finite() { raw as f64 } else { 0.0 };
            }
            self.fill += take;
            pos += take;
            if self.fill == FFT {
                self.process_frame();
                self.buf.copy_within(HOP..FFT, 0);
                self.fill = FFT - HOP;
            }
        }
    }

    fn process_frame(&mut self) {
        let mut sum_sq = 0.0_f64;
        for &s in &self.buf {
            sum_sq += s * s;
        }
        if !(sum_sq > SILENCE_ENERGY) {
            return;
        }

        for ((dst, &s), &w) in self
            .fft_in
            .iter_mut()
            .zip(&self.buf)
            .zip(&self.analysis_win)
        {
            *dst = s * w;
        }
        if self
            .r2c
            .process_with_scratch(&mut self.fft_in, &mut self.fft_out, &mut self.scratch)
            .is_err()
        {
            return;
        }

        if self.chunk_pos == CHUNK_FRAMES {
            self.chunks.push(vec![0.0_f32; CHUNK_FRAMES * BINS]);
            self.chunk_pos = 0;
        }
        if let Some(chunk) = self.chunks.last_mut() {
            let offset = self.chunk_pos * BINS;
            for (dst, c) in chunk[offset..offset + BINS].iter_mut().zip(&self.fft_out) {
                *dst = (c.re * c.re + c.im * c.im).sqrt() as f32;
            }
            self.chunk_pos += 1;
            self.frames += 1;
        }
    }

    pub fn done(&self) -> Option<Vec<f32>> {
        let total = self.frames;
        if total < MIN_FRAMES {
            return None;
        }

        let rayleigh_corr = (std::f64::consts::PI / (-4.0 * (1.0 - PERCENTILE).ln())).sqrt();
        let half_normal_corr = (2.0 / std::f64::consts::PI).sqrt() / 0.1891184267;

        let mut out = vec![0.0_f32; BINS];
        let mut col = vec![0.0_f32; total];
        let pos = ((total + 1) as f64 * PERCENTILE - 1.0).clamp(0.0, (total - 1) as f64);
        let lo = pos.floor() as usize;
        let frac = pos - lo as f64;

        for (k, out_bin) in out.iter_mut().enumerate() {
            let mut f = 0;
            for chunk in &self.chunks {
                let count = (total - f).min(CHUNK_FRAMES);
                for j in 0..count {
                    col[f] = chunk[j * BINS + k];
                    f += 1;
                }
            }

            let (_, pct_ref, rest) = col[..total].select_nth_unstable_by(lo, f32::total_cmp);
            let mut pct = *pct_ref as f64;
            if frac > 0.0 && !rest.is_empty() {
                let hi_val = rest
                    .iter()
                    .copied()
                    .min_by(f32::total_cmp)
                    .unwrap_or(*pct_ref) as f64;
                pct += (hi_val - pct) * frac;
            }

            let corr = if k == 0 || k == LAST_BIN {
                half_normal_corr
            } else {
                rayleigh_corr
            };
            *out_bin = (pct * corr) as f32;
        }

        Some(out)
    }
}

/// Reusable FFT planners and scratch buffers for spectral-subtraction denoising.
pub struct Denoiser {
    r2c: Arc<dyn RealToComplex<f64>>,
    c2r: Arc<dyn ComplexToReal<f64>>,
    analysis_win: Vec<f64>,
    syn_win: Vec<f64>,
    fft_in: Vec<f64>,
    time_buf: Vec<f64>,
    scratch_fwd: Vec<Complex<f64>>,
    scratch_inv: Vec<Complex<f64>>,
    raw_gain: Vec<f64>,
    ola: Vec<f64>,
    gain_ring: [Vec<f64>; WIN_FRAMES],
    spec_ring: [Vec<Complex<f64>>; WIN_FRAMES],
}

impl Default for Denoiser {
    fn default() -> Self {
        Self::new()
    }
}

impl Denoiser {
    pub fn new() -> Self {
        let mut planner = RealFftPlanner::<f64>::new();
        let r2c = planner.plan_fft_forward(FFT);
        let c2r = planner.plan_fft_inverse(FFT);
        let analysis_win = make_analysis_window();
        let syn_win = make_synthesis_window(&analysis_win);
        let fft_in = r2c.make_input_vec();
        let time_buf = c2r.make_output_vec();
        let scratch_fwd = r2c.make_scratch_vec();
        let scratch_inv = c2r.make_scratch_vec();
        let gain_ring = std::array::from_fn(|_| vec![0.0_f64; BINS]);
        let spec_ring = std::array::from_fn(|_| c2r.make_input_vec());
        Self {
            r2c,
            c2r,
            analysis_win,
            syn_win,
            fft_in,
            time_buf,
            scratch_fwd,
            scratch_inv,
            raw_gain: vec![0.0_f64; BINS],
            ola: vec![0.0_f64; FFT],
            gain_ring,
            spec_ring,
        }
    }

    pub fn clean_block(
        &mut self,
        input: &[f32],
        first: i64,
        length: usize,
        profile: &[f32],
        strength: f64,
    ) -> Vec<f32> {
        if length == 0 {
            return Vec::new();
        }

        let mut out = vec![0.0_f32; length];
        let s = if strength.is_nan() {
            0.0
        } else {
            strength.clamp(0.0, 1.0)
        };
        let input_len = input.len();

        if s == 0.0 {
            for (i, dst) in out.iter_mut().enumerate() {
                if let Some(idx) = REACH.checked_add(i) {
                    if idx < input_len {
                        *dst = input[idx];
                    }
                }
            }
            return out;
        }

        let over_sub = OVER_SUB_MAX * s;
        let floor = 10.0_f64.powf((FLOOR_DB_MAX * s) / 20.0);
        let first_i = first as i128;
        let block_end = first_i + length as i128;
        let input_start = first_i - REACH as i128;
        let hop_i = HOP as i128;
        let m_start = first_i.div_euclid(hop_i) - (OVERLAP - 1) as i128;
        let m_end = (block_end - 1).div_euclid(hop_i);
        let a_start = m_start - TEMP_RADIUS as i128;
        let a_end = m_end + TEMP_RADIUS as i128;

        self.ola.fill(0.0);
        let mut a_slot = 0_usize;

        let mut a = a_start;
        while a <= a_end {
            let in_pos = a * hop_i - input_start;
            if in_pos >= 0 && in_pos + FFT as i128 <= input_len as i128 {
                let p = in_pos as usize;
                for ((dst, &raw), &w) in self
                    .fft_in
                    .iter_mut()
                    .zip(&input[p..p + FFT])
                    .zip(&self.analysis_win)
                {
                    let val = if raw.is_finite() { raw as f64 } else { 0.0 };
                    *dst = val * w;
                }
            } else {
                let input_len_i = input_len as i128;
                for (k, (dst, &w)) in self.fft_in.iter_mut().zip(&self.analysis_win).enumerate() {
                    let idx = in_pos + k as i128;
                    let val = if idx >= 0 && idx < input_len_i {
                        let raw = input[idx as usize];
                        if raw.is_finite() { raw as f64 } else { 0.0 }
                    } else {
                        0.0
                    };
                    *dst = val * w;
                }
            }

            {
                let sp_a = &mut self.spec_ring[a_slot];
                if self
                    .r2c
                    .process_with_scratch(&mut self.fft_in, sp_a, &mut self.scratch_fwd)
                    .is_err()
                {
                    sp_a.fill(Complex::new(0.0, 0.0));
                }

                for (k, (c, g_out)) in sp_a.iter().zip(&mut self.raw_gain).enumerate() {
                    let mag2 = c.re * c.re + c.im * c.im;
                    let p_raw = profile.get(k).copied().unwrap_or(0.0);
                    let p = if p_raw.is_finite() && p_raw > 0.0 {
                        p_raw as f64
                    } else {
                        0.0
                    };
                    let thr = over_sub * p;
                    let thr2 = thr * thr;
                    *g_out = if thr2 <= 0.0 {
                        1.0
                    } else if mag2 <= thr2 {
                        floor
                    } else {
                        let g = 1.0 - thr2 / mag2;
                        if g < floor { floor } else { g }
                    };
                }
            }

            {
                let g_dst = &mut self.gain_ring[a_slot];
                g_dst[0] = 0.85 * self.raw_gain[0] + 0.15 * self.raw_gain[1];
                for k in 1..LAST_BIN {
                    g_dst[k] = 0.15 * self.raw_gain[k - 1]
                        + 0.7 * self.raw_gain[k]
                        + 0.15 * self.raw_gain[k + 1];
                }
                g_dst[LAST_BIN] =
                    0.15 * self.raw_gain[LAST_BIN - 1] + 0.85 * self.raw_gain[LAST_BIN];
            }

            if a >= m_start + TEMP_RADIUS as i128 {
                let s0 = (a_slot + 1) % WIN_FRAMES;
                let s1 = (a_slot + 2) % WIN_FRAMES;
                let s2 = (a_slot + 3) % WIN_FRAMES;
                let s3 = (a_slot + 4) % WIN_FRAMES;
                let s4 = a_slot;

                let sp = &mut self.spec_ring[s2];
                for k in 0..BINS {
                    let g = 0.1 * (self.gain_ring[s0][k] + self.gain_ring[s4][k])
                        + 0.2 * (self.gain_ring[s1][k] + self.gain_ring[s3][k])
                        + 0.4 * self.gain_ring[s2][k];
                    sp[k].re *= g;
                    sp[k].im *= g;
                }
                // realfft requires strictly zero imaginary parts at DC and Nyquist.
                sp[0].im = 0.0;
                sp[LAST_BIN].im = 0.0;

                if self
                    .c2r
                    .process_with_scratch(sp, &mut self.time_buf, &mut self.scratch_inv)
                    .is_err()
                {
                    self.time_buf.fill(0.0);
                }

                let m = a - TEMP_RADIUS as i128;
                let frame_start = m * hop_i;
                let base = frame_start.rem_euclid(FFT as i128) as usize;
                let first_part = FFT - base;
                for w in 0..first_part {
                    self.ola[base + w] += self.time_buf[w] * self.syn_win[w];
                }
                for w in first_part..FFT {
                    self.ola[w - first_part] += self.time_buf[w] * self.syn_win[w];
                }

                let flush_start = frame_start.max(first_i);
                let hop_end = frame_start + hop_i;
                let flush_end = hop_end.min(block_end);
                for idx in flush_start..flush_end {
                    out[(idx - first_i) as usize] =
                        self.ola[base + (idx - frame_start) as usize] as f32;
                }
                self.ola[base..base + HOP].fill(0.0);
            }

            a_slot = if a_slot == WIN_FRAMES - 1 {
                0
            } else {
                a_slot + 1
            };
            a += 1;
        }

        out
    }
}

thread_local! {
    static DENOISER: RefCell<Denoiser> = RefCell::new(Denoiser::new());
}

/// `input`: source samples from `first - REACH` to `first + length + REACH` (absolute source
/// sample numbers; outside the file: zeros). Returns `length` cleaned samples starting at `first`.
/// `strength` ranges from `0.0` to `1.0`.
pub fn clean_block(
    input: &[f32],
    first: i64,
    length: usize,
    profile: &[f32],
    strength: f64,
) -> Vec<f32> {
    DENOISER.with(|cell| {
        if let Ok(mut d) = cell.try_borrow_mut() {
            d.clean_block(input, first, length, profile, strength)
        } else {
            let mut d = Denoiser::new();
            d.clean_block(input, first, length, profile, strength)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;
    use std::time::Instant;

    const SR: usize = 48000;

    fn make_rng(seed: u32) -> impl FnMut() -> f64 {
        let mut state = seed;
        move || {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            (state as f64 + 0.5) / 4294967296.0
        }
    }

    fn make_gaussian_noise(length: usize, rms: f64, seed: u32) -> Vec<f32> {
        let mut rng = make_rng(seed);
        let mut out = vec![0.0_f32; length];
        let mut i = 0;
        while i < length {
            let u1 = rng().max(1e-12);
            let u2 = rng();
            let mag = rms * (-2.0 * u1.ln()).sqrt();
            let theta = 2.0 * PI * u2;
            out[i] = (mag * theta.cos()) as f32;
            if i + 1 < length {
                out[i + 1] = (mag * theta.sin()) as f32;
            }
            i += 2;
        }
        out
    }

    fn pad_block(src: &[f32], first: i64, length: usize) -> Vec<f32> {
        let mut out = vec![0.0_f32; length + 2 * REACH];
        let start = first - REACH as i64;
        for (i, dst) in out.iter_mut().enumerate() {
            let s = start + i as i64;
            if s >= 0 && (s as usize) < src.len() {
                *dst = src[s as usize];
            }
        }
        out
    }

    fn rms_range(buf: &[f32], start: usize, end: usize) -> f64 {
        let mut sum = 0.0_f64;
        for &s_f in &buf[start..end] {
            let s = s_f as f64;
            sum += s * s;
        }
        (sum / (end - start) as f64).sqrt()
    }

    fn build_profile(src: &[f32], chunk_sizes: Option<&[usize]>) -> Option<Vec<f32>> {
        let mut profile = NoiseProfile::new();
        let mut pos = 0;
        let mut ci = 0;
        while pos < src.len() {
            let size = match chunk_sizes {
                Some(sizes) => sizes[ci % sizes.len()],
                None => src.len(),
            };
            ci += 1;
            let end = src.len().min(pos + size);
            profile.add(&src[pos..end]);
            pos = end;
        }
        profile.done()
    }

    #[test]
    fn noise_profile_returns_none_for_silence_and_fewer_than_8_usable_frames() {
        let silence = vec![0.0_f32; SR * 2];
        assert!(build_profile(&silence, None).is_none());

        let seven_frames = make_gaussian_noise(FFT + 6 * HOP + (HOP - 1), 0.05, 1);
        assert!(build_profile(&seven_frames, None).is_none());

        let eight_frames = make_gaussian_noise(FFT + 7 * HOP, 0.05, 2);
        let prof = build_profile(&eight_frames, None).expect("expected valid profile");
        assert_eq!(prof.len(), FFT / 2 + 1);

        let mut mixed = vec![0.0_f32; SR + eight_frames.len()];
        mixed[SR..].copy_from_slice(&eight_frames);
        let mixed_prof =
            build_profile(&mixed, Some(&[137, 500, 1023])).expect("expected valid mixed profile");
        assert_eq!(mixed_prof.len(), FFT / 2 + 1);
    }

    #[test]
    fn one_long_block_equals_smaller_arbitrary_blocks_to_1e_5() {
        let len = 12345;
        let noise = make_gaussian_noise(len, 0.03, 10);
        let mut src = vec![0.0_f32; len];
        for i in 0..len {
            let t = i as f64 / SR as f64;
            src[i] = (noise[i] as f64 + 0.15 * (2.0 * PI * 220.0 * t).sin()) as f32;
        }

        let prof = build_profile(&noise, Some(&[300, 1025, 777])).expect("expected valid profile");
        let whole = clean_block(&pad_block(&src, 0, len), 0, len, &prof, 1.0);

        let sizes = [1usize, 13, 333, 512, 777, 1024, 2500];
        let mut pos = 0;
        let mut si = 0;
        let mut max_diff = 0.0_f64;
        while pos < len {
            let size = (len - pos).min(sizes[si % sizes.len()]);
            si += 1;
            let part = clean_block(&pad_block(&src, pos as i64, size), pos as i64, size, &prof, 1.0);
            for i in 0..size {
                let d = (part[i] as f64 - whole[pos + i] as f64).abs();
                if d > max_diff {
                    max_diff = d;
                }
            }
            pos += size;
        }
        assert!(
            max_diff <= 1e-5,
            "expected block diff <= 1e-5, got {max_diff}"
        );

        let neg_start = -777_i64;
        let neg_len = 2000;
        let neg_out = clean_block(
            &pad_block(&src, neg_start, neg_len),
            neg_start,
            neg_len,
            &prof,
            1.0,
        );
        let mut neg_diff = 0.0_f64;
        for (i, &val) in neg_out.iter().enumerate() {
            let abs = neg_start + i as i64;
            if abs >= 0 {
                let d = (val as f64 - whole[abs as usize] as f64).abs();
                if d > neg_diff {
                    neg_diff = d;
                }
            }
        }
        assert!(
            neg_diff <= 1e-5,
            "expected negative-first diff <= 1e-5, got {neg_diff}"
        );
    }

    #[test]
    fn strength_0_returns_the_input_to_1e_5() {
        let len = 8192;
        let noise = make_gaussian_noise(len, 0.04, 20);
        let mut src = vec![0.0_f32; len];
        for i in 0..len {
            src[i] = (noise[i] as f64 + 0.2 * ((2.0 * PI * 300.0 * i as f64) / SR as f64).sin())
                as f32;
        }
        let prof = build_profile(&noise, None).expect("expected valid profile");

        let first = 137_i64;
        let length = 5000;
        let out = clean_block(&pad_block(&src, first, length), first, length, &prof, 0.0);
        let mut max_diff = 0.0_f64;
        for i in 0..length {
            let d = (out[i] as f64 - src[first as usize + i] as f64).abs();
            if d > max_diff {
                max_diff = d;
            }
        }
        assert!(
            max_diff <= 1e-5,
            "expected strength-0 diff <= 1e-5, got {max_diff}"
        );
    }

    #[test]
    fn white_noise_alone_drops_by_at_least_15_db_at_strength_1() {
        let len = SR * 4;
        let noise = make_gaussian_noise(len, 0.05, 30);
        let prof =
            build_profile(&noise, Some(&[1000, 4096, 313])).expect("expected valid profile");

        let cleaned = clean_block(&pad_block(&noise, 0, len), 0, len, &prof, 1.0);
        let margin = FFT;
        let in_rms = rms_range(&noise, margin, len - margin);
        let out_rms = rms_range(&cleaned, margin, len - margin);
        let drop_db = 20.0 * (in_rms / out_rms).log10();

        assert!(
            drop_db >= 15.0,
            "expected white noise drop >= 15 dB, got {drop_db:.2} dB"
        );
    }

    #[test]
    fn speech_like_tones_keep_energy_while_pause_noise_drops_at_least_12_db() {
        let seg_len = SR / 2;
        let segments = 8;
        let len = seg_len * segments;
        let noise = make_gaussian_noise(len, 0.02, 40);
        let mut tones = vec![0.0_f32; len];
        let mut mixed = vec![0.0_f32; len];

        let mut raw_tone = vec![0.0_f32; seg_len];
        let mut raw_sq = 0.0_f64;
        for (i, slot) in raw_tone.iter_mut().enumerate() {
            let t = i as f64 / SR as f64;
            let mut v = 0.0_f64;
            for h in 1..=8 {
                v += (2.0 * PI * 150.0 * h as f64 * t).sin() / h as f64;
            }
            *slot = v as f32;
            raw_sq += v * v;
        }
        let tone_scale = 0.15 / (raw_sq / seg_len as f64).sqrt();

        for seg in 0..segments {
            let base = seg * seg_len;
            let is_tone = seg % 2 == 1;
            for i in 0..seg_len {
                let tv = if is_tone {
                    raw_tone[i] as f64 * tone_scale
                } else {
                    0.0
                };
                tones[base + i] = tv as f32;
                mixed[base + i] = (tv + noise[base + i] as f64) as f32;
            }
        }

        let prof = build_profile(&mixed, None).expect("expected valid profile");
        let cleaned = clean_block(&pad_block(&mixed, 0, len), 0, len, &prof, 1.0);

        let mut pause_in_sq = 0.0_f64;
        let mut pause_out_sq = 0.0_f64;
        let mut pause_count = 0_usize;
        let mut tone_ref_sq = 0.0_f64;
        let mut tone_out_sq = 0.0_f64;
        let mut tone_count = 0_usize;

        for seg in 0..segments {
            let start = seg * seg_len + REACH;
            let end = (seg + 1) * seg_len - REACH;
            if seg % 2 == 0 {
                for i in start..end {
                    let ni = noise[i] as f64;
                    let ci = cleaned[i] as f64;
                    pause_in_sq += ni * ni;
                    pause_out_sq += ci * ci;
                    pause_count += 1;
                }
            } else {
                for i in start..end {
                    let ti = tones[i] as f64;
                    let ci = cleaned[i] as f64;
                    tone_ref_sq += ti * ti;
                    tone_out_sq += ci * ci;
                    tone_count += 1;
                }
            }
        }

        let pause_drop_db =
            10.0 * ((pause_in_sq / pause_count as f64) / (pause_out_sq / pause_count as f64)).log10();
        let tone_change_db =
            10.0 * ((tone_out_sq / tone_count as f64) / (tone_ref_sq / tone_count as f64)).log10();

        assert!(
            pause_drop_db >= 12.0,
            "expected pause noise drop >= 12 dB, got {pause_drop_db:.2} dB"
        );
        assert!(
            tone_change_db.abs() < 1.5,
            "expected |tone change| < 1.5 dB, got {tone_change_db:.2} dB"
        );
    }

    #[test]
    fn cleans_10_s_of_48_khz_mono_in_under_600_ms() {
        let len = SR * 10;
        let noise = make_gaussian_noise(len, 0.03, 50);
        let prof = build_profile(&noise[..SR * 2], None).expect("expected valid profile");

        let padded = pad_block(&noise, 0, len);
        let t0 = Instant::now();
        let out = clean_block(&padded, 0, len, &prof, 1.0);
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;

        assert_eq!(out.len(), len);
        assert!(
            elapsed_ms < 600.0,
            "expected < 600 ms, took {elapsed_ms:.1} ms"
        );
    }
}
