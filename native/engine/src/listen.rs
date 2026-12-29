//! Audio analysis: adaptive speech silence detection and Ellis (2007) beat tracking.

use realfft::RealFftPlanner;
use std::f64::consts::PI;

/// A time range in seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    pub from: f64,
    pub to: f64,
}

/// Detected tempo, beat times (seconds), and 4/4 downbeat flags.
#[derive(Clone, Debug, PartialEq)]
pub struct Beats {
    pub bpm: f64,
    pub beats: Vec<f64>,
    pub strong: Vec<bool>,
}

#[derive(Clone, Copy)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Biquad {
    fn lowpass(cutoff_hz: f64, rate: f64) -> Self {
        let fc = (cutoff_hz / rate).clamp(0.0005, 0.45);
        let w0 = 2.0 * PI * fc;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() * (0.5 / std::f64::consts::FRAC_1_SQRT_2);
        let a0 = 1.0 + alpha;
        let inv_a0 = 1.0 / a0;
        let b1 = (1.0 - cos_w0) * inv_a0;
        Self {
            b0: 0.5 * b1,
            b1,
            b2: 0.5 * b1,
            a1: (-2.0 * cos_w0) * inv_a0,
            a2: (1.0 - alpha) * inv_a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn highpass(cutoff_hz: f64, rate: f64) -> Self {
        let fc = (cutoff_hz / rate).clamp(0.0005, 0.45);
        let w0 = 2.0 * PI * fc;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() * (0.5 / std::f64::consts::FRAC_1_SQRT_2);
        let a0 = 1.0 + alpha;
        let inv_a0 = 1.0 / a0;
        let b0 = (1.0 + cos_w0) * 0.5 * inv_a0;
        Self {
            b0,
            b1: -2.0 * b0,
            b2: b0,
            a1: (-2.0 * cos_w0) * inv_a0,
            a2: (1.0 - alpha) * inv_a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    #[inline]
    fn process(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

#[inline]
fn percentile_sorted(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return -120.0;
    }
    let idx = ((sorted.len() - 1) as f64 * p.clamp(0.0, 1.0)).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

#[inline]
fn rms_to_db(rms: f64) -> f64 {
    20.0 * rms.max(1e-6).log10()
}

/// Mono speech -> stretches without speech, at least `least` seconds long, leaving `keep` seconds
/// on both sides of detected speech.
pub fn silences(samples: &[f32], rate: f64, least: f64, keep: f64) -> Vec<Found> {
    if samples.is_empty() || !rate.is_finite() || rate <= 0.0 {
        return Vec::new();
    }
    let duration = samples.len() as f64 / rate;
    let least = if least.is_finite() && least > 0.0 {
        least
    } else {
        0.0
    };
    let keep = if keep.is_finite() && keep > 0.0 {
        keep
    } else {
        0.0
    };
    if duration <= 0.0 || duration < least {
        return Vec::new();
    }

    // Band-pass around speech frequencies (~150 Hz .. 3800 Hz, safely clamped to Nyquist).
    let use_bp = rate >= 1000.0;
    let mut hp = Biquad::highpass(150.0, rate);
    let mut lp = Biquad::lowpass(3800.0f64.min(0.42 * rate), rate);

    // Accumulate energy in 10 ms sub-blocks, then form 20 ms overlapping RMS windows.
    let hop_len = (rate * 0.010).round().max(1.0) as usize;
    let n_blocks = samples.len().div_ceil(hop_len);
    let mut block_e = Vec::with_capacity(n_blocks);
    let mut block_n = Vec::with_capacity(n_blocks);

    let mut acc = 0.0f64;
    let mut cnt = 0usize;
    for &raw in samples {
        let s = if raw.is_finite() { raw as f64 } else { 0.0 };
        let y = if use_bp { lp.process(hp.process(s)) } else { s };
        acc += y * y;
        cnt += 1;
        if cnt == hop_len {
            block_e.push(acc);
            block_n.push(cnt);
            acc = 0.0;
            cnt = 0;
        }
    }
    if cnt > 0 {
        block_e.push(acc);
        block_n.push(cnt);
    }

    let n_frames = block_e.len();
    if n_frames == 0 {
        return Vec::new();
    }

    let mut frame_db = Vec::with_capacity(n_frames);
    for i in 0..n_frames {
        let (e, n) = if i + 1 < n_frames {
            (block_e[i] + block_e[i + 1], block_n[i] + block_n[i + 1])
        } else {
            (block_e[i], block_n[i])
        };
        let rms = if n > 0 { (e / n as f64).sqrt() } else { 0.0 };
        frame_db.push(rms_to_db(rms));
    }

    let mut sorted_db = frame_db.clone();
    sorted_db.sort_unstable_by(f64::total_cmp);

    let p02 = percentile_sorted(&sorted_db, 0.02);
    let p10 = percentile_sorted(&sorted_db, 0.10);
    let p90 = percentile_sorted(&sorted_db, 0.90);
    let p95 = percentile_sorted(&sorted_db, 0.95);
    let p98 = percentile_sorted(&sorted_db, 0.98);

    // Nearly flat signal across the entire clip: either all silent or loud everywhere.
    if (p98 - p02) < 7.0 {
        return if p90 < -45.0 {
            vec![Found {
                from: 0.0,
                to: duration,
            }]
        } else {
            Vec::new()
        };
    }

    // Choose noise floor and speech level percentiles (robust to clicks and unbalanced ratios).
    let (lo, hi) = if (p95 - p10) < 8.0 {
        (p02, p98)
    } else {
        (p10, p95)
    };
    let range = hi - lo;
    if range < 7.0 {
        return if p90 < -45.0 {
            vec![Found {
                from: 0.0,
                to: duration,
            }]
        } else {
            Vec::new()
        };
    }

    let thresh_enter = (lo + 0.42 * range).max(lo + 4.5).min(hi - 2.0);
    let hyst = (0.15 * range).clamp(1.5, 6.0);
    let thresh_exit = (thresh_enter - hyst).max(lo + 2.0);

    // Schmitt trigger hysteresis classification.
    let mut is_speech = vec![false; n_frames];
    let mut active = false;
    for (i, &db) in frame_db.iter().enumerate() {
        if active {
            if db < thresh_exit {
                active = false;
            }
        } else if db >= thresh_enter {
            active = true;
        }
        is_speech[i] = active;
    }

    // Reject short isolated clicks inside pauses (< 60 ms).
    let hop_sec = hop_len as f64 / rate;
    let frame_sec = (2 * hop_len) as f64 / rate;
    let min_speech_frames = (0.060 / hop_sec).round().max(1.0) as usize;
    let mut i = 0usize;
    while i < n_frames {
        if is_speech[i] {
            let start = i;
            while i < n_frames && is_speech[i] {
                i += 1;
            }
            if i - start < min_speech_frames {
                for flag in &mut is_speech[start..i] {
                    *flag = false;
                }
            }
        } else {
            i += 1;
        }
    }

    // Build speech intervals expanded by `keep` seconds on both sides, merging overlaps.
    let mut kept_speech: Vec<(f64, f64)> = Vec::new();
    let mut idx = 0usize;
    while idx < n_frames {
        if is_speech[idx] {
            let start = idx;
            while idx < n_frames && is_speech[idx] {
                idx += 1;
            }
            let end = idx - 1;
            let s_from = (start as f64 * hop_sec - keep).max(0.0);
            let s_to = (end as f64 * hop_sec + frame_sec + keep).min(duration);
            if let Some(last) = kept_speech.last_mut()
                && s_from <= last.1
            {
                if s_to > last.1 {
                    last.1 = s_to;
                }
                continue;
            }
            kept_speech.push((s_from, s_to));
        } else {
            idx += 1;
        }
    }

    if kept_speech.is_empty() {
        return vec![Found {
            from: 0.0,
            to: duration,
        }];
    }

    // Invert kept speech intervals into silence stretches >= `least`.
    let mut out = Vec::new();
    let mut cursor = 0.0f64;
    for (s_from, s_to) in kept_speech {
        if s_from - cursor >= least {
            out.push(Found {
                from: cursor,
                to: s_from,
            });
        }
        if s_to > cursor {
            cursor = s_to;
        }
    }
    if duration - cursor >= least {
        out.push(Found {
            from: cursor,
            to: duration,
        });
    }

    out
}

fn smooth_gaussian_1d(src: &[f64], sigma: f64, dst: &mut [f64]) {
    let n = src.len();
    if n == 0 {
        return;
    }
    let radius = (3.0 * sigma).ceil() as usize;
    let inv_2s2 = 0.5 / (sigma * sigma);
    let mut kernel = Vec::with_capacity(radius + 1);
    let mut sum = 1.0;
    kernel.push(1.0);
    for d in 1..=radius {
        let w = (-(d as f64 * d as f64) * inv_2s2).exp();
        kernel.push(w);
        sum += 2.0 * w;
    }
    let inv_sum = 1.0 / sum;
    for w in &mut kernel {
        *w *= inv_sum;
    }

    for (i, out) in dst.iter_mut().enumerate() {
        let mut acc = src[i] * kernel[0];
        let mut wsum = kernel[0];
        for (d, &w) in kernel.iter().enumerate().skip(1) {
            if i >= d {
                acc += src[i - d] * w;
                wsum += w;
            }
            if i + d < n {
                acc += src[i + d] * w;
                wsum += w;
            }
        }
        *out = acc / wsum;
    }
}

fn median_f64(values: &mut [f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_unstable_by(f64::total_cmp);
    let mid = values.len() / 2;
    if values.len() % 2 == 1 {
        values[mid]
    } else {
        0.5 * (values[mid - 1] + values[mid])
    }
}

/// Mono music -> beats via spectral flux onset envelope (`realfft`),
/// log-Gaussian tempo prior autocorrelation around 120 BPM, and Ellis (2007) dynamic programming.
/// Returns `None` when the input is too short, silent, or has no clear beat.
pub fn beats(samples: &[f32], rate: f64) -> Option<Beats> {
    if samples.is_empty() || !rate.is_finite() || rate < 1000.0 {
        return None;
    }
    let duration = samples.len() as f64 / rate;
    if duration < 2.0 {
        return None;
    }

    // Check signal is not effectively silent.
    let mut sum_sq = 0.0f64;
    for &raw in samples {
        if raw.is_finite() {
            let v = raw as f64;
            sum_sq += v * v;
        }
    }
    let rms = (sum_sq / samples.len() as f64).sqrt();
    if rms < 1e-4 || !rms.is_finite() {
        return None;
    }

    // Frame parameters: ~23-32 ms power-of-2 window, ~10 ms hop (~100 Hz onset envelope).
    let win_size = ((rate * 0.025).ceil() as usize)
        .next_power_of_two()
        .clamp(128, 4096);
    if samples.len() < win_size {
        return None;
    }
    let hop_size = ((rate * 0.010).round().max(1.0) as usize).min(win_size / 2);
    let env_rate = rate / hop_size as f64;
    let n_frames = (samples.len() - win_size) / hop_size + 1;
    if n_frames < (env_rate * 2.0) as usize {
        return None;
    }

    // Prepare FFT planner and reusable buffers (no allocations inside frame loop).
    let mut planner = RealFftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(win_size);
    let mut input = fft.make_input_vec();
    let mut spectrum = fft.make_output_vec();
    let mut scratch = fft.make_scratch_vec();
    let n_bins = spectrum.len();

    let mut window = Vec::with_capacity(win_size);
    let inv_wm1 = 1.0 / (win_size - 1).max(1) as f64;
    for i in 0..win_size {
        let w = 0.5 * (1.0 - (2.0 * PI * i as f64 * inv_wm1).cos());
        window.push(w as f32);
    }

    let bin_hz = rate / win_size as f64;
    let low_bin_end = ((250.0 / bin_hz).ceil() as usize).clamp(2, n_bins);
    let mid_bin_end = ((4000.0 / bin_hz).ceil() as usize).clamp(low_bin_end, n_bins);

    let mut prev_mag_sqrt = vec![0.0f32; n_bins];
    let mut raw_flux = Vec::with_capacity(n_frames);
    let mut low_flux = Vec::with_capacity(n_frames);

    for t in 0..n_frames {
        let start = t * hop_size;
        let frame = &samples[start..start + win_size];
        for i in 0..win_size {
            let s = frame[i];
            input[i] = if s.is_finite() { s * window[i] } else { 0.0 };
        }
        if fft
            .process_with_scratch(&mut input, &mut spectrum, &mut scratch)
            .is_err()
        {
            return None;
        }

        let mut flux = 0.0f64;
        let mut lflux = 0.0f64;
        for (k, c) in spectrum.iter().enumerate().skip(1) {
            // sqrt magnitude compression is scale-invariant and keeps transient peaks centered.
            let mag = (c.re * c.re + c.im * c.im).sqrt();
            let ms = mag.sqrt();
            let diff = ms - prev_mag_sqrt[k];
            prev_mag_sqrt[k] = ms;
            if diff > 0.0 {
                // Slightly reduce >4 kHz weight so eighth-note hi-hats don't override kick/snare beats.
                let w = if k < mid_bin_end { 1.0 } else { 0.5 };
                flux += diff as f64 * w;
                if k < low_bin_end {
                    lflux += diff as f64;
                }
            }
        }
        if t == 0 {
            raw_flux.push(0.0);
            low_flux.push(0.0);
        } else {
            raw_flux.push(flux);
            low_flux.push(lflux);
        }
    }

    // Subtract local moving average (~0.4 s) and half-wave rectify (Ellis 2007 onset enhancement).
    let half_local = (env_rate * 0.20).round().max(3.0) as usize;
    let mut prefix = Vec::with_capacity(n_frames + 1);
    prefix.push(0.0f64);
    let mut running = 0.0f64;
    for &v in &raw_flux {
        running += v;
        prefix.push(running);
    }

    let mut env_enh = Vec::with_capacity(n_frames);
    for (t, &v) in raw_flux.iter().enumerate() {
        let lo = t.saturating_sub(half_local);
        let hi = (t + half_local + 1).min(n_frames);
        let local_mean = (prefix[hi] - prefix[lo]) / (hi - lo) as f64;
        env_enh.push((v - local_mean).max(0.0));
    }

    // Gentle Gaussian smoothing (sigma = 0.8 frame ~= 8 ms) preserves peak location and cuts noise.
    let mut env = vec![0.0f64; n_frames];
    smooth_gaussian_1d(&env_enh, 0.8, &mut env);

    // Compute RMS and mean of onset envelope.
    let mut env_sum = 0.0f64;
    let mut env_sq = 0.0f64;
    for &v in &env {
        env_sum += v;
        env_sq += v * v;
    }
    let env_mean = env_sum / n_frames as f64;
    let env_rms = (env_sq / n_frames as f64).sqrt();
    if env_rms <= 1e-12 || !env_rms.is_finite() {
        return None;
    }

    // Zero-mean envelope for autocorrelation.
    let mut env_zm = Vec::with_capacity(n_frames);
    let mut r0 = 0.0f64;
    for &v in &env {
        let d = v - env_mean;
        env_zm.push(d);
        r0 += d * d;
    }
    if r0 <= 1e-12 {
        return None;
    }
    let r0_mean = r0 / n_frames as f64;

    // Tempo estimation by autocorrelation in [55, 220] BPM with log-Gaussian prior around 120 BPM.
    let min_lag = ((60.0 * env_rate / 220.0).round() as usize).max(2);
    let max_lag = ((60.0 * env_rate / 55.0).round() as usize).min(n_frames / 2);
    if min_lag >= max_lag {
        return None;
    }

    let prior_bpm = 120.0f64;
    let prior_sigma_oct = 1.0f64;
    let n_lags = max_lag - min_lag + 1;
    let mut raw_ac = Vec::with_capacity(n_lags);
    let mut weighted_ac = Vec::with_capacity(n_lags);

    let mut best_idx = 0usize;
    let mut best_weighted = f64::NEG_INFINITY;

    for lag in min_lag..=max_lag {
        let count = n_frames - lag;
        let mut acc = 0.0f64;
        for t in 0..count {
            acc += env_zm[t] * env_zm[t + lag];
        }
        let ac = (acc / count as f64) / r0_mean;
        let bpm = 60.0 * env_rate / lag as f64;
        let oct = (bpm / prior_bpm).log2() / prior_sigma_oct;
        let prior_w = (-0.5 * oct * oct).exp();
        let wac = ac * prior_w;
        let idx = lag - min_lag;
        raw_ac.push(ac);
        weighted_ac.push(wac);
        if wac > best_weighted {
            best_weighted = wac;
            best_idx = idx;
        }
    }

    // Two beats fit together even better than one when kick and snare take turns: the shorter one wins if it is nearly as clear
    let half = (min_lag + best_idx) / 2;
    if half > min_lag + 1 && 60.0 * env_rate / half as f64 <= 185.0 {
        let near = (half - 1 - min_lag..=half + 1 - min_lag).max_by(|a, b| raw_ac[*a].total_cmp(&raw_ac[*b])).unwrap_or(best_idx);
        if raw_ac[near] > 0.6 * raw_ac[best_idx] { best_idx = near; }
    }
    let best_raw = raw_ac[best_idx];
    let mut ac_copy = raw_ac.clone();
    let median_ac = median_f64(&mut ac_copy);
    if best_raw < 0.18 || (best_raw - median_ac) < 0.10 {
        return None;
    }

    // Parabolic interpolation around the autocorrelation peak for sub-frame tempo accuracy.
    let best_lag = min_lag + best_idx;
    let delta = if best_idx > 0 && best_idx + 1 < n_lags {
        let src = if raw_ac[best_idx] >= raw_ac[best_idx - 1]
            && raw_ac[best_idx] >= raw_ac[best_idx + 1]
        {
            &raw_ac
        } else {
            &weighted_ac
        };
        let y_l = src[best_idx - 1];
        let y_c = src[best_idx];
        let y_r = src[best_idx + 1];
        let denom = y_l - 2.0 * y_c + y_r;
        if denom.abs() > 1e-12 {
            (0.5 * (y_l - y_r) / denom).clamp(-0.5, 0.5)
        } else {
            0.0
        }
    } else {
        0.0
    };
    let period_frames = (best_lag as f64 + delta).max(2.0);
    let bpm_est = 60.0 * env_rate / period_frames;

    // Normalize onset envelope by its RMS for Ellis (2007) dynamic programming.
    let inv_rms = 1.0 / env_rms;
    let mut o = Vec::with_capacity(n_frames);
    for &v in &env {
        o.push(v * inv_rms);
    }

    // Ellis (2007) dynamic programming:
    // C[t] = o[t] + max_{tau in [0.5*P, 2.0*P]} (C[t - tau] - alpha * (ln(tau / P))^2)
    let tau_lo = (0.5 * period_frames).floor().max(1.0) as usize;
    let tau_hi = (2.0 * period_frames).ceil().max(tau_lo as f64 + 1.0) as usize;
    let alpha = 200.0f64;

    let mut penalties = Vec::with_capacity(tau_hi - tau_lo + 1);
    for tau in tau_lo..=tau_hi {
        let r = (tau as f64 / period_frames).ln();
        penalties.push(alpha * r * r);
    }

    let mut score = vec![0.0f64; n_frames];
    let mut back = vec![usize::MAX; n_frames];
    for t in 0..n_frames {
        let mut best_prev = 0.0f64;
        let mut best_p_idx = usize::MAX;
        if t >= tau_lo {
            let max_tau = tau_hi.min(t);
            let mut initialized = false;
            for tau in tau_lo..=max_tau {
                let prev_t = t - tau;
                let cand = score[prev_t] - penalties[tau - tau_lo];
                if !initialized || cand > best_prev {
                    best_prev = cand;
                    best_p_idx = prev_t;
                    initialized = true;
                }
            }
        }
        score[t] = o[t] + best_prev;
        back[t] = best_p_idx;
    }

    // Choose backtracking start near the end of the track (last beat period).
    let tail_start = n_frames.saturating_sub(period_frames.round() as usize);
    let mut cur = tail_start;
    let mut best_end_score = score[cur];
    for (t, &s) in score.iter().enumerate().skip(tail_start) {
        if s > best_end_score {
            best_end_score = s;
            cur = t;
        }
    }

    let mut beat_frames = Vec::new();
    while cur != usize::MAX && cur < n_frames {
        beat_frames.push(cur);
        let next = back[cur];
        if next >= cur {
            break;
        }
        cur = next;
    }
    beat_frames.reverse();

    // Trim leading/trailing pure-silence padding beats while preserving interior silent gaps.
    let local_peak = |f: usize| -> f64 {
        let lo = f.saturating_sub(2);
        let hi = (f + 3).min(n_frames);
        let mut m = 0.0f64;
        for &v in &o[lo..hi] {
            if v > m {
                m = v;
            }
        }
        m
    };
    while let Some(&first) = beat_frames.first() {
        if local_peak(first) < 0.25 {
            beat_frames.remove(0);
        } else {
            break;
        }
    }
    while let Some(&last) = beat_frames.last() {
        if local_peak(last) < 0.25 {
            beat_frames.pop();
        } else {
            break;
        }
    }
    if beat_frames.len() < 2 {
        return None;
    }

    // Convert beat frames to seconds with sub-frame parabolic interpolation.
    // Offset aligns sqrt-compressed spectral-flux peaks on a Hann window to the true transient.
    let onset_offset = 0.56 * win_size as f64 / rate;
    let mut beat_times = Vec::with_capacity(beat_frames.len());
    let mut beat_onset = Vec::with_capacity(beat_frames.len());
    let mut beat_low = Vec::with_capacity(beat_frames.len());

    for &f in &beat_frames {
        let d = if f > 0 && f + 1 < n_frames {
            let y_l = env[f - 1];
            let y_c = env[f];
            let y_r = env[f + 1];
            let denom = y_l - 2.0 * y_c + y_r;
            if y_c >= y_l && y_c >= y_r && y_c > 0.0 && denom.abs() > 1e-12 {
                (0.5 * (y_l - y_r) / denom).clamp(-0.5, 0.5)
            } else {
                0.0
            }
        } else {
            0.0
        };
        let t_sec = ((f as f64 + d) * hop_size as f64 / rate + onset_offset).clamp(0.0, duration);
        beat_times.push(t_sec);

        let lo = f.saturating_sub(2);
        let hi = (f + 3).min(n_frames);
        let mut mx_o = 0.0f64;
        let mut mx_l = 0.0f64;
        for j in lo..hi {
            if env[j] > mx_o {
                mx_o = env[j];
            }
            if low_flux[j] > mx_l {
                mx_l = low_flux[j];
            }
        }
        beat_onset.push(mx_o);
        beat_low.push(mx_l);
    }

    // Refine BPM using consistent inter-beat intervals.
    let expected_ibi = 60.0 / bpm_est;
    let mut ibis = Vec::with_capacity(beat_times.len().saturating_sub(1));
    for w in beat_times.windows(2) {
        let dt = w[1] - w[0];
        if dt >= 0.75 * expected_ibi && dt <= 1.25 * expected_ibi {
            ibis.push(dt);
        }
    }
    let bpm = if ibis.len() >= 2 {
        let med_ibi = median_f64(&mut ibis);
        if med_ibi > 0.0 && med_ibi.is_finite() {
            60.0 / med_ibi
        } else {
            bpm_est
        }
    } else {
        bpm_est
    };

    // Determine 4/4 downbeat phase (0..4) using combined onset and low-band energy.
    let max_o = beat_onset.iter().copied().fold(0.0f64, f64::max).max(1e-9);
    let max_l = beat_low.iter().copied().fold(0.0f64, f64::max).max(1e-9);
    let mut phase_score = [0.0f64; 4];
    let mut phase_count = [0usize; 4];
    for i in 0..beat_times.len() {
        let p = i % 4;
        phase_score[p] += beat_onset[i] / max_o + beat_low[i] / max_l;
        phase_count[p] += 1;
    }
    let mut best_phase = 0usize;
    let mut best_ps = f64::NEG_INFINITY;
    for p in 0..4 {
        if phase_count[p] > 0 {
            let avg = phase_score[p] / phase_count[p] as f64;
            if avg > best_ps {
                best_ps = avg;
                best_phase = p;
            }
        }
    }
    let strong = (0..beat_times.len())
        .map(|i| i % 4 == best_phase)
        .collect();

    Some(Beats {
        bpm,
        beats: beat_times,
        strong,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn next_rand(state: &mut u64) -> f32 {
        *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = *state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        ((z as f64 / u64::MAX as f64) * 2.0 - 1.0) as f32
    }

    fn make_click_track(bpm: f64, duration: f64, rate: f64, noise_amp: f32) -> (Vec<f32>, Vec<f64>) {
        let n = (duration * rate).round() as usize;
        let mut out = vec![0.0f32; n];
        let mut rng = 0xDEAD_BEEF_CAFE_BABEu64;
        for s in &mut out {
            *s = next_rand(&mut rng) * noise_amp;
        }
        let period = 60.0 / bpm;
        let mut truth = Vec::new();
        let mut k = 0usize;
        loop {
            let t = 0.25 + k as f64 * period;
            if t >= duration - 0.1 {
                break;
            }
            truth.push(t);
            let start = (t * rate).round() as usize;
            let accent = if k % 4 == 0 { 1.0f32 } else { 0.72f32 };
            let click_len = (0.008 * rate).round() as usize;
            for i in 0..click_len {
                if start + i < n {
                    let tf = i as f64 / rate;
                    let env = (-tf * 450.0).exp() as f32;
                    let tone = (2.0 * PI * 1400.0 * tf).sin() as f32;
                    out[start + i] += accent * env * tone;
                }
            }
            k += 1;
        }
        (out, truth)
    }

    fn make_drum_track(bpm: f64, duration: f64, rate: f64, noise_amp: f32) -> (Vec<f32>, Vec<f64>) {
        let n = (duration * rate).round() as usize;
        let mut out = vec![0.0f32; n];
        let mut rng = 0x0123_4567_89AB_CDEFu64;
        for s in &mut out {
            *s = next_rand(&mut rng) * noise_amp;
        }
        let period = 60.0 / bpm;
        let mut truth = Vec::new();
        let mut k = 0usize;
        loop {
            let t = 0.20 + k as f64 * period;
            if t >= duration - 0.1 {
                break;
            }
            truth.push(t);
            let start = (t * rate).round() as usize;
            let step_in_bar = k % 4;
            if step_in_bar == 0 || step_in_bar == 2 {
                // Kick drum (pitched sine sweep).
                let amp = if step_in_bar == 0 { 0.95f32 } else { 0.75f32 };
                let len = (0.10 * rate).round() as usize;
                let mut phase = 0.0f64;
                for i in 0..len {
                    if start + i < n {
                        let tf = i as f64 / rate;
                        let freq = 50.0 + 110.0 * (-tf * 35.0).exp();
                        phase += 2.0 * PI * freq / rate;
                        let env = (-tf * 26.0).exp() as f32;
                        out[start + i] += amp * env * phase.sin() as f32;
                    }
                }
            } else {
                // Snare drum (band noise + body).
                let len = (0.08 * rate).round() as usize;
                for i in 0..len {
                    if start + i < n {
                        let tf = i as f64 / rate;
                        let env = (-tf * 40.0).exp() as f32;
                        let body = (2.0 * PI * 190.0 * tf).sin() as f32 * 0.4;
                        let hiss = next_rand(&mut rng) * 0.55;
                        out[start + i] += 0.8 * env * (body + hiss);
                    }
                }
            }
            // Eighth-note hi-hat.
            for &sub in &[0.0f64, 0.5f64] {
                let ht = t + sub * period;
                if ht >= duration - 0.05 {
                    continue;
                }
                let hstart = (ht * rate).round() as usize;
                let hlen = (0.025 * rate).round() as usize;
                let mut prev = 0.0f32;
                for i in 0..hlen {
                    if hstart + i < n {
                        let tf = i as f64 / rate;
                        let env = (-tf * 160.0).exp() as f32;
                        let raw = next_rand(&mut rng);
                        let hp = raw - prev;
                        prev = raw;
                        out[hstart + i] += 0.14 * env * hp;
                    }
                }
            }
            k += 1;
        }
        (out, truth)
    }

    fn assert_beats_match(name: &str, res: Beats, expected_bpm: f64, truth: &[f64], allow_oct: bool) {
        let bpm_ok = |target: f64| ((res.bpm - target) / target).abs() < 0.03;
        let ok = bpm_ok(expected_bpm)
            || (allow_oct && (bpm_ok(expected_bpm * 0.5) || bpm_ok(expected_bpm * 2.0)));
        assert!(
            ok,
            "{name}: got bpm {:.2}, expected {expected_bpm} (allow_oct={allow_oct})",
            res.bpm
        );
        assert_eq!(res.beats.len(), res.strong.len());
        assert!(res.beats.len() >= 4, "{name}: too few beats");

        // Every interior ground-truth beat should be matched within 20 ms (unless half tempo).
        let mut matched = 0usize;
        let mut checked = 0usize;
        for &gt in truth.iter().skip(1).take(truth.len().saturating_sub(2)) {
            let best_err = res
                .beats
                .iter()
                .map(|&b| (b - gt).abs())
                .fold(f64::INFINITY, f64::min);
            if best_err <= 0.020 {
                matched += 1;
            }
            checked += 1;
        }
        let min_ratio = if allow_oct && bpm_ok(expected_bpm * 0.5) {
            0.45
        } else {
            0.85
        };
        assert!(
            matched as f64 >= checked as f64 * min_ratio,
            "{name}: only {matched}/{checked} beats within 20 ms (bpm={:.2})",
            res.bpm
        );
    }

    #[test]
    fn detects_click_tracks_with_noise() {
        let rate = 44100.0;
        for &bpm in &[80.0, 100.0, 128.0, 174.0] {
            let (audio, truth) = make_click_track(bpm, 12.0, rate, 0.03);
            let res = beats(&audio, rate).expect("should detect click beat");
            assert_beats_match(&format!("click {bpm}"), res, bpm, &truth, bpm == 174.0);
        }
    }

    #[test]
    fn detects_drum_patterns_with_noise() {
        let rate = 44100.0;
        for &bpm in &[80.0, 100.0, 128.0, 174.0] {
            let (audio, truth) = make_drum_track(bpm, 12.0, rate, 0.04);
            let res = beats(&audio, rate).expect("should detect drum beat");
            assert_beats_match(&format!("drum {bpm}"), res, bpm, &truth, bpm == 174.0);
        }
    }

    #[test]
    fn beats_returns_none_for_no_beat_or_short() {
        let rate = 16000.0;
        assert!(beats(&[], rate).is_none());
        assert!(beats(&vec![0.1; 1000], rate).is_none());
        assert!(beats(&vec![0.0; 160_000], rate).is_none());

        let mut rng = 0x5555_AAAA_3333_CCCCu64;
        let noise: Vec<f32> = (0..160_000).map(|_| next_rand(&mut rng) * 0.2).collect();
        assert!(beats(&noise, rate).is_none());
    }

    fn make_speech_like(rate: f64, bursts: &[(f64, f64)], duration: f64, amp: f32, noise: f32) -> Vec<f32> {
        let n = (duration * rate).round() as usize;
        let mut out = vec![0.0f32; n];
        let mut rng = 0xCAFE_BABE_1234_5678u64;
        for (i, s) in out.iter_mut().enumerate() {
            let t = i as f64 / rate;
            let mut v = next_rand(&mut rng) * noise;
            for &(from, to) in bursts {
                if t >= from && t <= to {
                    let edge = ((t - from) / 0.015).min((to - t) / 0.015).clamp(0.0, 1.0);
                    let voice = (2.0 * PI * 240.0 * t).sin() * 0.45
                        + (2.0 * PI * 600.0 * t).sin() * 0.35
                        + (2.0 * PI * 1400.0 * t).sin() * 0.20;
                    v += amp * (edge * voice) as f32;
                }
            }
            *s = v;
        }
        out
    }

    #[test]
    fn silences_detects_pauses_with_noise_and_clicks() {
        let rate = 16000.0;
        let bursts = [(0.8, 1.8), (3.0, 4.2), (5.5, 6.3)];
        let mut audio = make_speech_like(rate, &bursts, 7.2, 0.3, 0.015);
        // Inject a short 20 ms click in the middle of the first pause.
        let click_at = (2.4 * rate) as usize;
        for i in 0..(0.020 * rate) as usize {
            audio[click_at + i] += 0.4 * ((i as f64 / rate) * 2.0 * PI * 1000.0).sin() as f32;
        }

        let found = silences(&audio, rate, 0.3, 0.05);
        assert_eq!(found.len(), 4, "got {found:?}");
        assert!((found[0].from - 0.0).abs() < 0.05 && (found[0].to - 0.75).abs() < 0.08);
        assert!((found[1].from - 1.85).abs() < 0.08 && (found[1].to - 2.95).abs() < 0.08);
        assert!((found[2].from - 4.25).abs() < 0.08 && (found[2].to - 5.45).abs() < 0.08);
        assert!((found[3].from - 6.35).abs() < 0.08 && (found[3].to - 7.2).abs() < 0.05);
    }

    #[test]
    fn silences_handles_quiet_silent_loud_and_short() {
        let rate = 16000.0;
        assert!(silences(&[], rate, 0.3, 0.05).is_empty());
        assert!(silences(&vec![0.0; 1000], rate, 0.3, 0.05).is_empty());

        let all_zero = vec![0.0f32; 48_000];
        let s = silences(&all_zero, rate, 0.3, 0.05);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].from, 0.0);
        assert!((s[0].to - 3.0).abs() < 1e-6);

        let loud: Vec<f32> = (0..48_000)
            .map(|i| 0.3 * (2.0 * PI * 440.0 * i as f64 / rate).sin() as f32)
            .collect();
        assert!(silences(&loud, rate, 0.3, 0.05).is_empty());

        // Quiet speech recording.
        let quiet = make_speech_like(rate, &[(0.8, 1.8)], 3.0, 0.01, 0.0001);
        let qs = silences(&quiet, rate, 0.3, 0.05);
        assert_eq!(qs.len(), 2, "quiet got {qs:?}");
    }
}
