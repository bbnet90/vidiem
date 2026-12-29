// ITU-R BS.1770-4 constants: -0.691 compensates for the K-weighting gain at 997 Hz.
const REL_GATE_FACTOR: f64 = 0.1; // -10 dB in linear energy

const FRAME_SEC: f64 = 0.02;
const HOLD_BEFORE_FRAMES: usize = 18; // 0.36 s at 20 ms/frame, covers 0.35 s
const HOLD_AFTER_FRAMES: usize = 8; // 0.16 s at 20 ms/frame, covers 0.15 s
const SMOOTH_HALF: usize = 5; // 11-frame (0.22 s) centered moving average
const SMOOTH_LEN: usize = SMOOTH_HALF * 2 + 1;

pub const DUCK_BEFORE: f64 = 0.6;
pub const DUCK_AFTER: f64 = 0.4;

#[inline]
fn js_round(x: f64) -> f64 {
    let f = x.floor();
    if x - f >= 0.5 { f + 1.0 } else { f }
}

#[derive(Debug, Clone, Copy)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}

impl Biquad {
    fn is_valid(&self) -> bool {
        self.b0.is_finite()
            && self.b1.is_finite()
            && self.b2.is_finite()
            && self.a1.is_finite()
            && self.a2.is_finite()
    }
}

// Bilinear transform of the ITU-R BS.1770-4 analog K-weighting stages for any rate.
fn make_pre_filter(rate: f64) -> Biquad {
    let f0 = 1681.974450955533_f64;
    let g_db = 3.999843853973347_f64;
    let q = 0.7071752369554196_f64;
    let k = ((std::f64::consts::PI * f0) / rate).tan();
    let vh = 10.0_f64.powf(g_db / 20.0);
    let vb = vh.powf(0.4996667741545416);
    let a0 = 1.0 + k / q + k * k;
    Biquad {
        b0: (vh + (vb * k) / q + k * k) / a0,
        b1: (2.0 * (k * k - vh)) / a0,
        b2: (vh - (vb * k) / q + k * k) / a0,
        a1: (2.0 * (k * k - 1.0)) / a0,
        a2: (1.0 - k / q + k * k) / a0,
    }
}

fn make_rlb_filter(rate: f64) -> Biquad {
    let f0 = 38.13547087602444_f64;
    let q = 0.5003270373238773_f64;
    let k = ((std::f64::consts::PI * f0) / rate).tan();
    let a0 = 1.0 + k / q + k * k;
    Biquad {
        // BS.1770-4 keeps the RLB numerator unnormalized (matches the -0.691 offset).
        b0: 1.0,
        b1: -2.0,
        b2: 1.0,
        a1: (2.0 * (k * k - 1.0)) / a0,
        a2: (1.0 - k / q + k * k) / a0,
    }
}

/// ITU-R BS.1770-4 integrated loudness meter (stereo).
pub struct Loudness {
    valid: bool,
    pre: Biquad,
    rlb: Biquad,
    step_size: usize,
    block_size: usize,

    // Direct Form II Transposed filter states (double precision for stability at low f0/rate).
    p1_l: f64,
    p2_l: f64,
    r1_l: f64,
    r2_l: f64,
    p1_r: f64,
    p2_r: f64,
    r1_r: f64,
    r2_r: f64,

    // Last four 100 ms subblock energy sums form each 400 ms block without cancellation drift.
    sum0: f64,
    sum1: f64,
    sum2: f64,
    sum3: f64,
    sub_sum: f64,
    sub_count: usize,
    sub_blocks: usize,

    blocks: Vec<f64>,
    max_peak: f64,
}

impl Loudness {
    pub fn new(rate: f64) -> Self {
        let zero = Biquad {
            b0: 0.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
        };
        if !rate.is_finite() || rate <= 0.0 {
            return Self {
                valid: false,
                pre: zero,
                rlb: zero,
                step_size: 1,
                block_size: 4,
                p1_l: 0.0,
                p2_l: 0.0,
                r1_l: 0.0,
                r2_l: 0.0,
                p1_r: 0.0,
                p2_r: 0.0,
                r1_r: 0.0,
                r2_r: 0.0,
                sum0: 0.0,
                sum1: 0.0,
                sum2: 0.0,
                sum3: 0.0,
                sub_sum: 0.0,
                sub_count: 0,
                sub_blocks: 0,
                blocks: Vec::new(),
                max_peak: 0.0,
            };
        }

        let pre = make_pre_filter(rate);
        let rlb = make_rlb_filter(rate);
        let step_f = js_round(rate * 0.1).max(1.0);
        let max_step = (usize::MAX / 4) as f64;
        let valid = pre.is_valid() && rlb.is_valid() && step_f.is_finite() && step_f <= max_step;
        let step_size = if valid { step_f as usize } else { 1 };
        let block_size = step_size.saturating_mul(4);

        Self {
            valid,
            pre,
            rlb,
            step_size,
            block_size,
            p1_l: 0.0,
            p2_l: 0.0,
            r1_l: 0.0,
            r2_l: 0.0,
            p1_r: 0.0,
            p2_r: 0.0,
            r1_r: 0.0,
            r2_r: 0.0,
            sum0: 0.0,
            sum1: 0.0,
            sum2: 0.0,
            sum3: 0.0,
            sub_sum: 0.0,
            sub_count: 0,
            sub_blocks: 0,
            blocks: if valid {
                Vec::with_capacity(1024)
            } else {
                Vec::new()
            },
            max_peak: 0.0,
        }
    }

    pub fn add(&mut self, left: &[f32], right: &[f32]) {
        if !self.valid {
            return;
        }
        let n = left.len().min(right.len());
        if n == 0 {
            return;
        }

        let Biquad {
            b0: pb0,
            b1: pb1,
            b2: pb2,
            a1: pa1,
            a2: pa2,
        } = self.pre;
        let Biquad {
            b0: rb0,
            b1: rb1,
            b2: rb2,
            a1: ra1,
            a2: ra2,
        } = self.rlb;
        let step_size = self.step_size;
        let inv_block_size = 1.0 / self.block_size as f64;

        let mut p1_l = self.p1_l;
        let mut p2_l = self.p2_l;
        let mut r1_l = self.r1_l;
        let mut r2_l = self.r2_l;
        let mut p1_r = self.p1_r;
        let mut p2_r = self.p2_r;
        let mut r1_r = self.r1_r;
        let mut r2_r = self.r2_r;

        let mut sum0 = self.sum0;
        let mut sum1 = self.sum1;
        let mut sum2 = self.sum2;
        let mut sum3 = self.sum3;
        let mut sub_sum = self.sub_sum;
        let mut sub_count = self.sub_count;
        let mut sub_blocks = self.sub_blocks;
        let mut max_peak = self.max_peak;

        for (&l_raw, &r_raw) in left[..n].iter().zip(&right[..n]) {
            let l = if l_raw.is_finite() { l_raw as f64 } else { 0.0 };
            let r = if r_raw.is_finite() { r_raw as f64 } else { 0.0 };
            let al = l.abs();
            let ar = r.abs();
            if al > max_peak {
                max_peak = al;
            }
            if ar > max_peak {
                max_peak = ar;
            }

            let pl = pb0 * l + p1_l;
            p1_l = pb1 * l - pa1 * pl + p2_l;
            p2_l = pb2 * l - pa2 * pl;
            let yl = rb0 * pl + r1_l;
            r1_l = rb1 * pl - ra1 * yl + r2_l;
            r2_l = rb2 * pl - ra2 * yl;

            let pr = pb0 * r + p1_r;
            p1_r = pb1 * r - pa1 * pr + p2_r;
            p2_r = pb2 * r - pa2 * pr;
            let yr = rb0 * pr + r1_r;
            r1_r = rb1 * pr - ra1 * yr + r2_r;
            r2_r = rb2 * pr - ra2 * yr;

            sub_sum += yl * yl + yr * yr;
            sub_count += 1;

            if sub_count == step_size {
                sum0 = sum1;
                sum1 = sum2;
                sum2 = sum3;
                sum3 = sub_sum;
                sub_sum = 0.0;
                sub_count = 0;
                sub_blocks = sub_blocks.saturating_add(1);

                if sub_blocks >= 4 {
                    self.blocks.push((sum0 + sum1 + sum2 + sum3) * inv_block_size);
                }
            }
        }

        self.p1_l = p1_l;
        self.p2_l = p2_l;
        self.r1_l = r1_l;
        self.r2_l = r2_l;
        self.p1_r = p1_r;
        self.p2_r = p2_r;
        self.r1_r = r1_r;
        self.r2_r = r2_r;

        self.sum0 = sum0;
        self.sum1 = sum1;
        self.sum2 = sum2;
        self.sum3 = sum3;
        self.sub_sum = sub_sum;
        self.sub_count = sub_count;
        self.sub_blocks = sub_blocks;
        self.max_peak = max_peak;
    }

    /// LUFS, or `-inf` for silence.
    pub fn value(&self) -> f64 {
        if self.blocks.is_empty() {
            return f64::NEG_INFINITY;
        }
        let abs_gate_z = 10.0_f64.powf((-70.0 + 0.691) / 10.0);

        let mut abs_sum = 0.0_f64;
        let mut abs_count = 0_usize;
        for &z in &self.blocks {
            if z > abs_gate_z {
                abs_sum += z;
                abs_count += 1;
            }
        }
        if abs_count == 0 {
            return f64::NEG_INFINITY;
        }

        let rel_gate_z = (abs_sum / abs_count as f64) * REL_GATE_FACTOR;
        let gate_z = if rel_gate_z > abs_gate_z {
            rel_gate_z
        } else {
            abs_gate_z
        };

        let mut rel_sum = 0.0_f64;
        let mut rel_count = 0_usize;
        for &z in &self.blocks {
            if z > gate_z {
                rel_sum += z;
                rel_count += 1;
            }
        }
        if rel_count == 0 {
            return f64::NEG_INFINITY;
        }
        -0.691 + 10.0 * (rel_sum / rel_count as f64).log10()
    }

    /// Highest absolute sample.
    pub fn peak(&self) -> f64 {
        self.max_peak
    }
}

/// The factor that brings `lufs` to `target` (default `-16.0`), but never lets the peak pass
/// `0.98` and stays between `0.1` and `4.0`. Returns `1.0` for silence.
pub fn even_gain(lufs: f64, peak: f64, target: f64) -> f64 {
    if !lufs.is_finite() || !target.is_finite() {
        return 1.0;
    }
    let mut gain = 10.0_f64.powf((target - lufs) / 20.0);
    if !gain.is_finite() {
        return if target > lufs { 4.0 } else { 0.1 };
    }
    if gain > 4.0 {
        gain = 4.0;
    }
    if peak.is_finite() && peak > 0.0 && gain * peak > 0.98 {
        gain = 0.98 / peak;
    }
    if gain < 0.1 {
        gain = 0.1;
    }
    gain
}

/// `speech_l`/`speech_r` start `DUCK_BEFORE` seconds before the output sample `first` (an
/// absolute sample number on the timeline) and end `DUCK_AFTER` after the block.
/// Returns `length` gains between `low` and `1.0`.
pub fn duck_gains(
    speech_l: &[f32],
    speech_r: &[f32],
    first: i64,
    length: usize,
    low: f64,
    rate: f64,
) -> Vec<f32> {
    if length == 0 {
        return Vec::new();
    }
    if !rate.is_finite() || rate <= 0.0 || !low.is_finite() {
        return vec![1.0_f32; length];
    }

    let frame_size_f = js_round(rate * FRAME_SEC).max(1.0);
    let duck_before_f = js_round(DUCK_BEFORE * rate);
    if !frame_size_f.is_finite()
        || frame_size_f > (i64::MAX / 4) as f64
        || !duck_before_f.is_finite()
        || duck_before_f.abs() > 1e20
    {
        return vec![1.0_f32; length];
    }

    let frame_size = frame_size_f as usize;
    let frame_size_i = frame_size as i128;
    let half_frame = frame_size as f64 * 0.5;
    let inv_frame = 1.0 / frame_size as f64;
    let first_i = first as i128;
    let len_i = length as i128;

    // Each frame k is centered at sample (k + 0.5) * frame_size on the global timeline.
    // Use exact integer floor division: floor((x - frame_size/2) / frame_size).
    let den = 2_i128 * frame_size_i;
    let smooth_start = (2_i128 * first_i - frame_size_i).div_euclid(den);
    let smooth_end = (2_i128 * (first_i + len_i - 1) - frame_size_i).div_euclid(den) + 1;
    let smooth_count_i = smooth_end - smooth_start + 1;
    if smooth_count_i <= 0 {
        return vec![1.0_f32; length];
    }
    let Ok(smooth_count) = usize::try_from(smooth_count_i) else {
        return vec![1.0_f32; length];
    };

    let held_start = smooth_start - SMOOTH_HALF as i128;
    let held_count = smooth_count + SMOOTH_LEN - 1;

    let hold_len = HOLD_BEFORE_FRAMES + HOLD_AFTER_FRAMES + 1;
    let speech_start = held_start - HOLD_BEFORE_FRAMES as i128;
    let speech_count = held_count + hold_len - 1;

    let mut speech = vec![0_u8; speech_count];
    let speech_threshold_sq = 10.0_f64.powf(-40.0 / 10.0);
    let threshold_sq = speech_threshold_sq * 2.0 * frame_size as f64;
    let buf_len = speech_l.len().min(speech_r.len()) as i128;
    let speech_origin = first_i - duck_before_f as i128;

    for (i, slot) in speech.iter_mut().enumerate() {
        let start = (speech_start + i as i128) * frame_size_i - speech_origin;
        let end = start + frame_size_i;
        let s0 = start.max(0).min(buf_len);
        let s1 = end.max(0).min(buf_len);
        let mut sum_sq = 0.0_f64;
        if s0 < s1 {
            let a = s0 as usize;
            let b = s1 as usize;
            for (&l_raw, &r_raw) in speech_l[a..b].iter().zip(&speech_r[a..b]) {
                let l = if l_raw.is_finite() { l_raw as f64 } else { 0.0 };
                let r = if r_raw.is_finite() { r_raw as f64 } else { 0.0 };
                sum_sq += l * l + r * r;
            }
        }
        *slot = u8::from(sum_sq > threshold_sq);
    }

    let mut held = vec![0_u8; held_count];
    let mut active = 0_usize;
    for &s in &speech[..hold_len - 1] {
        active += s as usize;
    }
    for (h, slot) in held.iter_mut().enumerate() {
        active += speech[h + hold_len - 1] as usize;
        *slot = u8::from(active > 0);
        active -= speech[h] as usize;
    }

    // Count integer held frames inside the moving average to avoid floating-point drift.
    let mut smooth = vec![0.0_f64; smooth_count];
    let diff = 1.0 - low;
    let mut ducked = 0_usize;
    for &h in &held[..SMOOTH_LEN - 1] {
        ducked += h as usize;
    }
    for (j, slot) in smooth.iter_mut().enumerate() {
        ducked += held[j + SMOOTH_LEN - 1] as usize;
        *slot = if ducked == 0 {
            1.0
        } else if ducked == SMOOTH_LEN {
            low
        } else {
            1.0 - diff * (ducked as f64 / SMOOTH_LEN as f64)
        };
        ducked -= held[j] as usize;
    }

    let mut out = Vec::with_capacity(length);
    let mut ki = 0_usize;
    let max_ki = smooth_count - 1;
    let mut offset = (first_i - smooth_start * frame_size_i) as f64 - half_frame;
    for _ in 0..length {
        let a = smooth[ki.min(max_ki)];
        let b = smooth[(ki + 1).min(max_ki)];
        out.push((a + (b - a) * (offset * inv_frame)) as f32);
        offset += 1.0;
        if offset >= frame_size as f64 {
            offset -= frame_size as f64;
            ki += 1;
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    fn make_sine(length: usize, freq: f64, amp: f64, rate: f64) -> Vec<f32> {
        let mut buf = Vec::with_capacity(length);
        let step = (2.0 * PI * freq) / rate;
        for i in 0..length {
            buf.push((amp * (step * i as f64).sin()) as f32);
        }
        buf
    }

    fn concat(a: &[f32], b: &[f32]) -> Vec<f32> {
        let mut out = Vec::with_capacity(a.len() + b.len());
        out.extend_from_slice(a);
        out.extend_from_slice(b);
        out
    }

    fn slice_padded(src: &[f32], start: i64, end: i64) -> Vec<f32> {
        let len = (end - start).max(0) as usize;
        let mut out = vec![0.0_f32; len];
        let copy_start = start.max(0);
        let copy_end = (src.len() as i64).min(end);
        if copy_end > copy_start {
            let n = (copy_end - copy_start) as usize;
            let dst = (copy_start - start) as usize;
            let src_i = copy_start as usize;
            out[dst..dst + n].copy_from_slice(&src[src_i..src_i + n]);
        }
        out
    }

    fn call_duck(
        track_l: &[f32],
        track_r: &[f32],
        first: i64,
        length: usize,
        low: f64,
        rate: f64,
    ) -> Vec<f32> {
        let start = first - (DUCK_BEFORE * rate).round() as i64;
        let end = first + length as i64 + (DUCK_AFTER * rate).round() as i64;
        duck_gains(
            &slice_padded(track_l, start, end),
            &slice_padded(track_r, start, end),
            first,
            length,
            low,
            rate,
        )
    }

    #[test]
    fn sine_997hz_full_scale_one_channel_is_minus_3_01_lufs_at_48000hz() {
        let rate = 48000.0;
        let len = rate as usize * 2;
        let sine = make_sine(len, 997.0, 1.0, rate);
        let zero = vec![0.0_f32; len];

        let mut meter = Loudness::new(rate);
        meter.add(&sine, &zero);

        assert!((meter.value() - (-3.01)).abs() <= 0.1, "got {}", meter.value());
        assert!((meter.peak() - 1.0).abs() < 1e-4, "got {}", meter.peak());
    }

    #[test]
    fn sine_997hz_full_scale_one_channel_is_minus_3_01_lufs_at_44100hz() {
        let rate = 44100.0;
        let len = rate as usize * 2;
        let sine = make_sine(len, 997.0, 1.0, rate);
        let zero = vec![0.0_f32; len];

        let mut meter = Loudness::new(rate);
        meter.add(&zero, &sine);

        assert!((meter.value() - (-3.01)).abs() <= 0.1, "got {}", meter.value());
    }

    #[test]
    fn sine_997hz_full_scale_both_channels_is_0_lufs() {
        let rate = 48000.0;
        let len = rate as usize * 2;
        let sine = make_sine(len, 997.0, 1.0, rate);

        let mut meter = Loudness::new(rate);
        meter.add(&sine, &sine);

        assert!((meter.value() - 0.0).abs() <= 0.1, "got {}", meter.value());
    }

    #[test]
    fn loudness_gives_same_value_regardless_of_block_size() {
        let rate = 48000.0;
        let len = rate as usize * 2;
        let left = make_sine(len, 997.0, 0.7, rate);
        let right = make_sine(len, 440.0, 0.4, rate);

        let mut whole = Loudness::new(rate);
        whole.add(&left, &right);

        for size in [1usize, 137, 1000, 4800, 19199] {
            let mut chunked = Loudness::new(rate);
            let mut i = 0;
            while i < len {
                let end = len.min(i + size);
                chunked.add(&left[i..end], &right[i..end]);
                i = end;
            }
            assert_eq!(chunked.value(), whole.value(), "block size {size}");
            assert_eq!(chunked.peak(), whole.peak(), "peak block size {size}");
        }
    }

    #[test]
    fn silence_and_audio_below_absolute_gate_return_neg_infinity() {
        let rate = 48000.0;
        assert_eq!(Loudness::new(rate).value(), f64::NEG_INFINITY);

        let short_len = (rate * 0.2) as usize;
        let mut short_meter = Loudness::new(rate);
        short_meter.add(&vec![0.0; short_len], &vec![0.0; short_len]);
        assert_eq!(short_meter.value(), f64::NEG_INFINITY);

        let sil_len = rate as usize * 2;
        let mut silent_meter = Loudness::new(rate);
        silent_meter.add(&vec![0.0; sil_len], &vec![0.0; sil_len]);
        assert_eq!(silent_meter.value(), f64::NEG_INFINITY);
        assert_eq!(silent_meter.peak(), 0.0);

        let quiet = make_sine(sil_len, 997.0, 1e-4, rate);
        let mut quiet_meter = Loudness::new(rate);
        quiet_meter.add(&quiet, &vec![0.0; quiet.len()]);
        assert_eq!(quiet_meter.value(), f64::NEG_INFINITY);
    }

    #[test]
    fn relative_gate_drops_quiet_passages_that_pass_absolute_gate() {
        let rate = 48000.0;
        let loud = make_sine(rate as usize * 2, 997.0, 1.0, rate);
        let quiet = make_sine(rate as usize * 10, 997.0, 0.05, rate);
        let silence = vec![0.0_f32; rate as usize * 10];

        let mut quiet_only = Loudness::new(rate);
        quiet_only.add(&quiet, &vec![0.0; quiet.len()]);
        assert!(
            (quiet_only.value() - (-29.03)).abs() <= 0.1,
            "got {}",
            quiet_only.value()
        );

        let mut with_quiet = Loudness::new(rate);
        with_quiet.add(
            &concat(&loud, &quiet),
            &vec![0.0; loud.len() + quiet.len()],
        );

        let mut with_silence = Loudness::new(rate);
        with_silence.add(
            &concat(&loud, &silence),
            &vec![0.0; loud.len() + silence.len()],
        );

        assert!(
            (with_quiet.value() - with_silence.value()).abs() < 0.01,
            "with_quiet={} with_silence={}",
            with_quiet.value(),
            with_silence.value()
        );
    }

    #[test]
    fn even_gain_applies_target_peak_ceiling_clamp_bounds_and_silence_fallback() {
        assert_eq!(even_gain(f64::NEG_INFINITY, 0.0, -16.0), 1.0);
        assert_eq!(even_gain(f64::NEG_INFINITY, 0.5, -14.0), 1.0);

        assert_eq!(even_gain(-16.0, 0.5, -16.0), 1.0);
        let expected_6db = 10.0_f64.powf(6.0 / 20.0);
        assert!((even_gain(-22.0, 0.2, -16.0) - expected_6db).abs() < 1e-12);

        assert!((even_gain(-22.0, 0.9, -16.0) - 0.98 / 0.9).abs() < 1e-12);
        assert_eq!(even_gain(-40.0, 0.05, -16.0), 4.0);
        assert_eq!(even_gain(10.0, 0.5, -16.0), 0.1);
    }

    #[test]
    fn duck_gains_ducks_during_speech_stays_1_far_away_and_transitions_smoothly() {
        let rate = 48000.0;
        let rate_u = rate as usize;
        let total = rate_u * 6;
        let mut track_l = vec![0.0_f32; total];
        let mut track_r = vec![0.0_f32; total];
        let speech = make_sine(rate_u, 440.0, 0.3, rate);
        track_l[rate_u * 2..rate_u * 3].copy_from_slice(&speech);
        track_r[rate_u * 2..rate_u * 3].copy_from_slice(&speech);

        let low = 0.25;
        let gains = call_duck(&track_l, &track_r, 0, total, low, rate);
        assert_eq!(gains.len(), total);

        assert_eq!(gains[(rate * 0.5).round() as usize] as f64, 1.0);
        assert_eq!(gains[(rate * 4.5).round() as usize] as f64, 1.0);
        assert_eq!(gains[(rate * 1.5).round() as usize] as f64, 1.0);
        assert_eq!(gains[(rate * 3.6).round() as usize] as f64, 1.0);

        assert_eq!(gains[(rate * 1.97).round() as usize] as f64, low);
        assert_eq!(gains[(rate * 2.5).round() as usize] as f64, low);
        assert_eq!(gains[(rate * 3.2).round() as usize] as f64, low);

        for i in 0..gains.len() {
            let g = gains[i] as f64;
            assert!(g >= low && g <= 1.0, "out of range at {i}: {g}");
            if i > 0 {
                let jump = (g - gains[i - 1] as f64).abs();
                assert!(jump <= 0.02, "jump too big at {i}: {jump}");
            }
        }
    }

    #[test]
    fn duck_gains_long_block_matches_unaligned_smaller_blocks_to_1e_6() {
        for rate in [48000.0_f64, 44100.0, 22050.0] {
            let total = rate as usize * 5;
            let mut track_l = vec![0.0_f32; total];
            let mut track_r = vec![0.0_f32; total];
            let tone = make_sine((rate * 0.8).round() as usize, 330.0, 0.2, rate);
            let tone_off = (rate * 1.3).round() as usize;
            track_l[tone_off..tone_off + tone.len()].copy_from_slice(&tone);
            track_r[tone_off..tone_off + tone.len()].copy_from_slice(&tone);
            let burst = make_sine((rate * 0.25).round() as usize, 880.0, 0.15, rate);
            let burst_off = (rate * 3.1).round() as usize;
            track_l[burst_off..burst_off + burst.len()].copy_from_slice(&burst);

            let first = 333_i64;
            let length = total - 700;
            let low = 0.2;
            let full = call_duck(&track_l, &track_r, first, length, low, rate);

            let chunk_sizes = [1usize, 777, 12345, (rate * 0.02).round() as usize, 50000];
            let mut pos = 0usize;
            let mut ci = 0usize;
            while pos < length {
                let len = (length - pos).min(chunk_sizes[ci % chunk_sizes.len()]);
                ci += 1;
                let part = call_duck(&track_l, &track_r, first + pos as i64, len, low, rate);
                for i in 0..len {
                    assert!(
                        (part[i] as f64 - full[pos + i] as f64).abs() <= 1e-6,
                        "rate={rate} sample={}: {} vs {}",
                        first + pos as i64 + i as i64,
                        part[i],
                        full[pos + i]
                    );
                }
                pos += len;
            }
        }
    }
}
