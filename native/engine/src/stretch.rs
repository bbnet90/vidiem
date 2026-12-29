use std::cell::RefCell;

/// Seconds of output between fresh starts.
pub const ANCHOR: f64 = 2.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SourceRange {
    pub from: f64,
    pub to: f64,
}

#[derive(Debug, Clone, Copy)]
struct GridParams {
    hop: usize,
    grain: usize,
    search: usize,
    anchor_grains: usize,
}

#[inline]
fn js_round(x: f64) -> f64 {
    let f = x.floor();
    if x - f >= 0.5 { f + 1.0 } else { f }
}

#[inline]
fn clamp_speed(speed: f64) -> f64 {
    if !speed.is_finite() {
        if speed.is_infinite() {
            if speed.is_sign_positive() { 10.0 } else { 0.1 }
        } else {
            1.0
        }
    } else if speed < 0.1 {
        0.1
    } else if speed > 10.0 {
        10.0
    } else {
        speed
    }
}

fn grid_params(rate: f64) -> Option<GridParams> {
    if !rate.is_finite() || rate <= 0.0 {
        return None;
    }
    let max_dim = (i32::MAX / 4) as f64;
    let hop_f = js_round(rate * 0.02);
    if !hop_f.is_finite() || hop_f > max_dim {
        return None;
    }
    let hop = hop_f.max(1.0) as usize;
    let grain = hop.checked_mul(2)?;
    let search_f = js_round(rate * 0.012);
    if !search_f.is_finite() || search_f > max_dim {
        return None;
    }
    let search = search_f.max(1.0) as usize;
    let anchor_grains_f = js_round((ANCHOR * rate) / hop as f64);
    if !anchor_grains_f.is_finite() || anchor_grains_f > max_dim {
        return None;
    }
    let anchor_grains = anchor_grains_f.max(1.0) as usize;
    Some(GridParams {
        hop,
        grain,
        search,
        anchor_grains,
    })
}

fn find_best_offset(
    mono: &[f32],
    tpl_base: usize,
    nom_base: usize,
    corr_len: usize,
    search: usize,
    coarse_step: usize,
    coarse_stride: usize,
) -> isize {
    let Some(tpl) = mono.get(tpl_base..tpl_base.saturating_add(corr_len)) else {
        return 0;
    };
    if coarse_step == 0 || coarse_stride == 0 {
        return 0;
    }

    let mut e_tpl = 0.0_f64;
    let mut k = 0;
    while k < corr_len {
        let tv = tpl[k] as f64;
        e_tpl += tv * tv;
        k += coarse_stride;
    }
    if !(e_tpl > 1e-24) {
        return 0;
    }

    let min_coarse_energy = e_tpl * 1e-8;
    let steps = (search / coarse_step) as isize;
    let step_i = coarse_step as isize;
    let start_lag = -steps * step_i;
    let end_lag = steps * step_i;
    let mut best_coarse_lag = 0_isize;
    let mut best_coarse_score = f64::NEG_INFINITY;

    // sign(dot) * dot^2 / e_cand orders identically to dot / sqrt(e_cand) without sqrt.
    let mut lag = start_lag;
    while lag <= end_lag {
        if let Some(cand_base) = nom_base.checked_add_signed(lag) {
            if let Some(cand) = mono.get(cand_base..cand_base.saturating_add(corr_len)) {
                let mut dot = 0.0_f64;
                let mut e_cand = 0.0_f64;
                let mut k = 0;
                while k < corr_len {
                    let cv = cand[k] as f64;
                    dot += tpl[k] as f64 * cv;
                    e_cand += cv * cv;
                    k += coarse_stride;
                }
                if e_cand > min_coarse_energy {
                    let score = if dot >= 0.0 {
                        (dot * dot) / e_cand
                    } else {
                        -(dot * dot) / e_cand
                    };
                    if score > best_coarse_score {
                        best_coarse_score = score;
                        best_coarse_lag = lag;
                    }
                }
            }
        }
        lag += step_i;
    }

    if coarse_step == 1 || best_coarse_score == f64::NEG_INFINITY {
        return best_coarse_lag;
    }

    let mut e_tpl_fine = 0.0_f64;
    for &tv_f in tpl {
        let tv = tv_f as f64;
        e_tpl_fine += tv * tv;
    }
    if !(e_tpl_fine > 1e-24) {
        return 0;
    }

    let min_fine_energy = e_tpl_fine * 1e-8;
    let search_i = search as isize;
    let fine_start = (-search_i).max(best_coarse_lag - step_i);
    let fine_end = search_i.min(best_coarse_lag + step_i);
    let mut best_lag = best_coarse_lag;
    let mut best_score = f64::NEG_INFINITY;

    for lag in fine_start..=fine_end {
        if let Some(cand_base) = nom_base.checked_add_signed(lag) {
            if let Some(cand) = mono.get(cand_base..cand_base.saturating_add(corr_len)) {
                let mut dot = 0.0_f64;
                let mut e_cand = 0.0_f64;
                for (&tv_f, &cv_f) in tpl.iter().zip(cand) {
                    let cv = cv_f as f64;
                    dot += tv_f as f64 * cv;
                    e_cand += cv * cv;
                }
                if e_cand > min_fine_energy {
                    let score = if dot >= 0.0 {
                        (dot * dot) / e_cand
                    } else {
                        -(dot * dot) / e_cand
                    };
                    if score > best_score {
                        best_score = score;
                        best_lag = lag;
                    }
                }
            }
        }
    }

    best_lag
}

/// Reusable scratch buffers for overlap-add time stretching.
pub struct Stretcher {
    cached_hop: usize,
    window: Vec<f32>,
    mono: Vec<f32>,
}

impl Default for Stretcher {
    fn default() -> Self {
        Self::new()
    }
}

impl Stretcher {
    pub fn new() -> Self {
        Self {
            cached_hop: 0,
            window: Vec::new(),
            mono: Vec::new(),
        }
    }

    fn ensure_window(&mut self, hop: usize) -> bool {
        if self.cached_hop == hop {
            return true;
        }
        let Some(grain) = hop.checked_mul(2) else {
            return false;
        };
        self.window.clear();
        if self.window.try_reserve(grain).is_err() {
            self.cached_hop = 0;
            return false;
        }
        let scale = (2.0 * std::f64::consts::PI) / grain as f64;
        // Periodic Hann satisfies win[k] + win[k + hop] === 1.
        for k in 0..grain {
            self.window
                .push((0.5 * (1.0 - (scale * k as f64).cos())) as f32);
        }
        self.cached_hop = hop;
        true
    }

    fn ensure_mono(&mut self, size: usize) -> bool {
        if self.mono.len() < size {
            let extra = size - self.mono.len();
            if self.mono.try_reserve(extra).is_err() {
                return false;
            }
            self.mono.resize(size, 0.0);
        }
        true
    }

    pub fn stretch_block(
        &mut self,
        left: &[f32],
        right: &[f32],
        offset: f64,
        first: i64,
        length: usize,
        speed: f64,
        rate: f64,
    ) -> (Vec<f32>, Vec<f32>) {
        if length == 0 {
            return (Vec::new(), Vec::new());
        }
        let mut out_left = vec![0.0_f32; length];
        let mut out_right = vec![0.0_f32; length];
        let first_i = first as i128;
        let len_i = length as i128;
        if first_i + len_i <= 0 || !offset.is_finite() || !rate.is_finite() || rate <= 0.0 {
            return (out_left, out_right);
        }

        let base_f = js_round(offset * rate);
        if !base_f.is_finite() || base_f.abs() > 1e20 {
            return (out_left, out_right);
        }
        let base = base_f as i128;
        let s = clamp_speed(speed);
        let left_len = left.len() as i128;
        let right_len = right.len() as i128;

        if s == 1.0 {
            let out_start = if first_i < 0 { -first_i } else { 0 };
            let clip_start = first_i + out_start;
            let count = len_i - out_start;

            let l_start = (base - clip_start).clamp(0, count);
            let l_end = (base + left_len - clip_start).clamp(0, count);
            if l_start < l_end {
                let n = (l_end - l_start) as usize;
                let dst = (out_start + l_start) as usize;
                let src = (clip_start + l_start - base) as usize;
                out_left[dst..dst + n].copy_from_slice(&left[src..src + n]);
            }

            let r_start = (base - clip_start).clamp(0, count);
            let r_end = (base + right_len - clip_start).clamp(0, count);
            if r_start < r_end {
                let n = (r_end - r_start) as usize;
                let dst = (out_start + r_start) as usize;
                let src = (clip_start + r_start - base) as usize;
                out_right[dst..dst + n].copy_from_slice(&right[src..src + n]);
            }

            return (out_left, out_right);
        }

        let Some(params) = grid_params(rate) else {
            return (out_left, out_right);
        };
        if !self.ensure_window(params.hop) {
            return (out_left, out_right);
        }

        let hop = params.hop;
        let grain = params.grain;
        let search = params.search;
        let anchor_grains = params.anchor_grains;
        let hop_i = hop as i128;
        let grain_i = grain as i128;
        let search_i = search as i128;
        let anchor_grains_i = anchor_grains as i128;

        let start_sample = first_i.max(0);
        let end_sample = first_i + len_i - 1;
        let first_grain = (start_sample / hop_i - 1).max(0);
        let last_grain = end_sample / hop_i;
        let anchor_grain = (first_grain / anchor_grains_i) * anchor_grains_i;

        let min_src_f = js_round(anchor_grain as f64 * hop as f64 * s);
        let max_src_f = js_round(last_grain as f64 * hop as f64 * s);
        if !min_src_f.is_finite()
            || !max_src_f.is_finite()
            || min_src_f.abs() > 1e20
            || max_src_f.abs() > 1e20
        {
            return (out_left, out_right);
        }
        let min_src = min_src_f as i128 - search_i;
        let max_src = max_src_f as i128 + search_i + grain_i;
        if max_src <= min_src {
            return (out_left, out_right);
        }
        let mono_len_i = max_src - min_src;
        let Ok(mono_len) = usize::try_from(mono_len_i) else {
            return (out_left, out_right);
        };
        if !self.ensure_mono(mono_len) {
            return (out_left, out_right);
        }

        let mono = &mut self.mono[..mono_len];
        let win = &self.window[..grain];

        // Pre-sum mono into a zero-padded buffer so correlation loops need no bounds checks.
        let shift = min_src - base;
        let l_start = (-shift).clamp(0, mono_len_i);
        let l_end = (left_len - shift).clamp(0, mono_len_i);
        let r_start = (-shift).clamp(0, mono_len_i);
        let r_end = (right_len - shift).clamp(0, mono_len_i);

        if left.len() == right.len() {
            if l_start < l_end {
                let s = l_start as usize;
                let e = l_end as usize;
                let src_s = (l_start + shift) as usize;
                let n = e - s;
                if s > 0 {
                    mono[..s].fill(0.0);
                }
                for ((m, &lv), &rv) in mono[s..e]
                    .iter_mut()
                    .zip(&left[src_s..src_s + n])
                    .zip(&right[src_s..src_s + n])
                {
                    *m = lv + rv;
                }
                if e < mono_len {
                    mono[e..mono_len].fill(0.0);
                }
            } else {
                mono.fill(0.0);
            }
        } else {
            mono.fill(0.0);
            if l_start < l_end {
                let s = l_start as usize;
                let e = l_end as usize;
                let src_s = (l_start + shift) as usize;
                mono[s..e].copy_from_slice(&left[src_s..src_s + (e - s)]);
            }
            if r_start < r_end {
                let s = r_start as usize;
                let e = r_end as usize;
                let src_s = (r_start + shift) as usize;
                for (m, &rv) in mono[s..e].iter_mut().zip(&right[src_s..src_s + (e - s)]) {
                    *m += rv;
                }
            }
        }

        let coarse_step = js_round(rate / 12000.0).max(1.0).min(search as f64) as usize;
        let coarse_stride = (coarse_step / 2).max(1);

        let mut prev_pos = 0_i128;
        let mut g = anchor_grain;
        while g <= last_grain {
            let nom_pos_f = js_round(g as f64 * hop as f64 * s);
            if !nom_pos_f.is_finite() || nom_pos_f.abs() > 1e20 {
                break;
            }
            let nom_pos = nom_pos_f as i128;
            let pos = if g % anchor_grains_i == 0 {
                nom_pos
            } else {
                let tpl_base_i = prev_pos + hop_i - min_src;
                let nom_base_i = nom_pos - min_src;
                let delta = match (usize::try_from(tpl_base_i), usize::try_from(nom_base_i)) {
                    (Ok(tpl_base), Ok(nom_base)) => {
                        find_best_offset(mono, tpl_base, nom_base, hop, search, coarse_step, coarse_stride)
                    }
                    _ => 0,
                };
                nom_pos + delta as i128
            };
            prev_pos = pos;

            if g >= first_grain {
                let out_offset = g * hop_i - first_i;
                let k_start = (-out_offset).max(0);
                let k_end = (len_i - out_offset).min(grain_i);
                let src_base = pos - base;

                let lk_start = k_start.max(-src_base).min(k_end);
                let lk_end = k_end.min(left_len - src_base).max(lk_start);
                if lk_start < lk_end {
                    let k0 = lk_start as usize;
                    let k1 = lk_end as usize;
                    let o0 = (out_offset + lk_start) as usize;
                    let s0 = (src_base + lk_start) as usize;
                    let n = k1 - k0;
                    for ((o, &sv), &wv) in out_left[o0..o0 + n]
                        .iter_mut()
                        .zip(&left[s0..s0 + n])
                        .zip(&win[k0..k1])
                    {
                        *o += sv * wv;
                    }
                }

                let rk_start = k_start.max(-src_base).min(k_end);
                let rk_end = k_end.min(right_len - src_base).max(rk_start);
                if rk_start < rk_end {
                    let k0 = rk_start as usize;
                    let k1 = rk_end as usize;
                    let o0 = (out_offset + rk_start) as usize;
                    let s0 = (src_base + rk_start) as usize;
                    let n = k1 - k0;
                    for ((o, &sv), &wv) in out_right[o0..o0 + n]
                        .iter_mut()
                        .zip(&right[s0..s0 + n])
                        .zip(&win[k0..k1])
                    {
                        *o += sv * wv;
                    }
                }
            }

            g += 1;
        }

        (out_left, out_right)
    }
}

thread_local! {
    static STRETCHER: RefCell<Stretcher> = RefCell::new(Stretcher::new());
}

/// The stretch of the source, in seconds after the clip's first source moment, that
/// `stretch_block` needs for the output samples `first..first+length` (counted from
/// the start of the clip). `from` may be below 0.
pub fn source_needed(first: i64, length: usize, speed: f64, rate: f64) -> SourceRange {
    let first_i = first as i128;
    let len_i = length as i128;
    if length == 0 || first_i + len_i <= 0 {
        return SourceRange { from: 0.0, to: 0.0 };
    }
    let Some(params) = grid_params(rate) else {
        return SourceRange { from: 0.0, to: 0.0 };
    };
    let s = clamp_speed(speed);
    let start_sample = first_i.max(0);
    let end_sample = first_i + len_i - 1;
    let hop = params.hop as i128;
    let grain = params.grain as f64;
    let search = params.search as f64;
    let anchor_grains = params.anchor_grains as i128;

    let first_grain = (start_sample / hop - 1).max(0);
    let last_grain = end_sample / hop;
    let anchor_grain = (first_grain / anchor_grains) * anchor_grains;
    let min_src = js_round(anchor_grain as f64 * hop as f64 * s) - search;
    let max_src = js_round(last_grain as f64 * hop as f64 * s) + search + grain;
    // 1-sample pad absorbs rounding when callers convert seconds back to indices.
    SourceRange {
        from: (min_src - 1.0) / rate,
        to: (max_src + 1.0) / rate,
    }
}

/// `left`/`right`: source samples at `rate`; index 0 is the source moment `offset` seconds
/// (relative to the clip's first source moment). Samples outside the slices count as silence.
/// Returns `length` output samples per side starting at output sample `first` of the clip.
pub fn stretch_block(
    left: &[f32],
    right: &[f32],
    offset: f64,
    first: i64,
    length: usize,
    speed: f64,
    rate: f64,
) -> (Vec<f32>, Vec<f32>) {
    STRETCHER.with(|cell| {
        if let Ok(mut s) = cell.try_borrow_mut() {
            s.stretch_block(left, right, offset, first, length, speed, rate)
        } else {
            let mut s = Stretcher::new();
            s.stretch_block(left, right, offset, first, length, speed, rate)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::{PI, SQRT_2};
    use std::time::Instant;

    const RATE: f64 = 48000.0;

    fn make_rich_stereo(seconds: f64) -> (Vec<f32>, Vec<f32>) {
        let n = (seconds * RATE).round() as usize;
        let mut left = Vec::with_capacity(n);
        let mut right = Vec::with_capacity(n);
        for i in 0..n {
            let t = i as f64 / RATE;
            let env = 0.5 + 0.4 * (2.0 * PI * 1.7 * t).sin();
            left.push(
                (env * (0.45 * (2.0 * PI * 220.0 * t).sin()
                    + 0.25 * (2.0 * PI * 554.37 * t + 0.4).sin())) as f32,
            );
            right.push(
                (env * (0.4 * (2.0 * PI * 220.0 * t + 0.3).sin()
                    + 0.3 * (2.0 * PI * 440.0 * t + 1.1).sin())) as f32,
            );
        }
        (left, right)
    }

    fn make_sine_stereo(freq: f64, amp: f64, seconds: f64, right_scale: f64) -> (Vec<f32>, Vec<f32>) {
        let n = (seconds * RATE).round() as usize;
        let mut left = Vec::with_capacity(n);
        let mut right = Vec::with_capacity(n);
        let w = (2.0 * PI * freq) / RATE;
        for i in 0..n {
            let v = (amp * (w * i as f64).sin()) as f32;
            left.push(v);
            right.push((v as f64 * right_scale) as f32);
        }
        (left, right)
    }

    fn slice_for(
        left: &[f32],
        right: &[f32],
        first: i64,
        length: usize,
        speed: f64,
    ) -> (Vec<f32>, Vec<f32>, f64) {
        let SourceRange { from, to } = source_needed(first, length, speed, RATE);
        let start = (from * RATE).floor() as i64;
        let end = (to * RATE).ceil() as i64;
        let len = (end - start).max(0) as usize;
        let mut sl = vec![0.0_f32; len];
        let mut sr = vec![0.0_f32; len];
        let c_start = start.max(0);
        let l_end = (left.len() as i64).min(end);
        for i in c_start..l_end {
            sl[(i - start) as usize] = left[i as usize];
        }
        let r_end = (right.len() as i64).min(end);
        for i in c_start..r_end {
            sr[(i - start) as usize] = right[i as usize];
        }
        (sl, sr, start as f64 / RATE)
    }

    fn max_diff(a: &[f32], b: &[f32]) -> f64 {
        assert_eq!(a.len(), b.len());
        let mut m = 0.0_f64;
        for (&x, &y) in a.iter().zip(b) {
            let d = (x as f64 - y as f64).abs();
            if d > m {
                m = d;
            }
        }
        m
    }

    fn count_upward_zero_crossings(buf: &[f32], start: usize, end: usize) -> usize {
        let mut count = 0;
        for i in (start + 1)..end {
            if buf[i - 1] <= 0.0 && buf[i] > 0.0 {
                count += 1;
            }
        }
        count
    }

    fn rms(buf: &[f32], start: usize, end: usize) -> f64 {
        let mut sum = 0.0_f64;
        for &v_f in &buf[start..end] {
            let v = v_f as f64;
            sum += v * v;
        }
        (sum / (end - start) as f64).sqrt()
    }

    #[test]
    fn pieces_equal_the_whole_across_grain_and_anchor_boundaries() {
        let out_seconds = ANCHOR + 0.5;
        let total = (out_seconds * RATE).round() as usize;
        let (src_l, src_r) = make_rich_stereo(out_seconds * 2.0 + 0.5);

        for speed in [0.5, 1.5, 2.0] {
            let (whole_l, whole_r) = stretch_block(&src_l, &src_r, 0.0, 0, total, speed, RATE);
            let piece_sizes = [137usize, 1000, 960, 46903, 50000, 777, 12345];
            let mut joined_l = vec![0.0_f32; total];
            let mut joined_r = vec![0.0_f32; total];
            let mut pos = 0usize;
            let mut idx = 0usize;
            while pos < total {
                let len = if idx < piece_sizes.len() {
                    piece_sizes[idx].min(total - pos)
                } else {
                    total - pos
                };
                idx += 1;
                let (sl, sr, offset) = slice_for(&src_l, &src_r, pos as i64, len, speed);
                let (pl, pr) = stretch_block(&sl, &sr, offset, pos as i64, len, speed, RATE);
                joined_l[pos..pos + len].copy_from_slice(&pl);
                joined_r[pos..pos + len].copy_from_slice(&pr);
                pos += len;
            }
            assert!(
                max_diff(&whole_l, &joined_l) < 1e-6,
                "left mismatch at speed {speed}"
            );
            assert!(
                max_diff(&whole_r, &joined_r) < 1e-6,
                "right mismatch at speed {speed}"
            );
        }
    }

    #[test]
    fn speed_1_is_an_exact_identity() {
        let (src_l, src_r) = make_rich_stereo(1.0);
        let (out_l, out_r) = stretch_block(&src_l, &src_r, 0.0, 0, src_l.len(), 1.0, RATE);
        assert!(max_diff(&src_l, &out_l) < 1e-6);
        assert!(max_diff(&src_r, &out_r) < 1e-6);

        let start = 12345usize;
        let len = 20000usize;
        let offset = start as f64 / RATE;
        let (sub_l, sub_r) = stretch_block(
            &src_l[start..],
            &src_r[start..],
            offset,
            start as i64,
            len,
            1.0,
            RATE,
        );
        assert!(max_diff(&src_l[start..start + len], &sub_l) < 1e-6);
        assert!(max_diff(&src_r[start..start + len], &sub_r) < 1e-6);
    }

    #[test]
    fn sine_440hz_keeps_its_pitch_and_rms_at_speeds_0_5_1_5_and_2() {
        let amp = 0.8;
        let expected_rms = amp / SQRT_2;
        let (src_l, src_r) = make_sine_stereo(440.0, amp, 2.5, 1.0);
        let meas_start = (0.05 * RATE).round() as usize;
        let meas_end = (0.95 * RATE).round() as usize;
        let meas_seconds = (meas_end - meas_start) as f64 / RATE;

        for speed in [0.5, 1.5, 2.0] {
            let (out_l, out_r) =
                stretch_block(&src_l, &src_r, 0.0, 0, RATE as usize, speed, RATE);
            let crossings_l = count_upward_zero_crossings(&out_l, meas_start, meas_end);
            let crossings_r = count_upward_zero_crossings(&out_r, meas_start, meas_end);
            let freq_l = crossings_l as f64 / meas_seconds;
            let freq_r = crossings_r as f64 / meas_seconds;
            assert!(
                (freq_l - 440.0).abs() <= 2.0,
                "left freq {freq_l} at speed {speed}"
            );
            assert!(
                (freq_r - 440.0).abs() <= 2.0,
                "right freq {freq_r} at speed {speed}"
            );

            let rms_l = rms(&out_l, meas_start, meas_end);
            let rms_r = rms(&out_r, meas_start, meas_end);
            assert!(
                (rms_l - expected_rms).abs() / expected_rms < 0.05,
                "left RMS {rms_l} at speed {speed}"
            );
            assert!(
                (rms_r - expected_rms).abs() / expected_rms < 0.05,
                "right RMS {rms_r} at speed {speed}"
            );
        }
    }

    #[test]
    fn stereo_sides_stay_in_step() {
        let ratio = 0.5;
        let (src_l, src_r) = make_sine_stereo(440.0, 0.8, 2.5, ratio);
        for speed in [0.5, 1.5, 2.0] {
            let (out_l, out_r) =
                stretch_block(&src_l, &src_r, 0.0, 0, RATE as usize, speed, RATE);
            let mut worst = 0.0_f64;
            for (&l, &r) in out_l.iter().zip(&out_r) {
                let d = (r as f64 - ratio * l as f64).abs();
                if d > worst {
                    worst = d;
                }
            }
            assert!(worst < 1e-6, "stereo drift {worst} at speed {speed}");
        }
    }

    #[test]
    fn samples_outside_the_source_arrays_are_silence() {
        let offset = 0.5;
        let (src_l, src_r) = make_sine_stereo(440.0, 0.8, 0.5, 1.0);
        let out_len = (1.5 * RATE).round() as usize;

        let (id_l, id_r) = stretch_block(&src_l, &src_r, offset, 0, out_len, 1.0, RATE);
        for i in 0..(0.5 * RATE).round() as usize {
            assert_eq!(id_l[i], 0.0);
            assert_eq!(id_r[i], 0.0);
        }
        for i in (1.0 * RATE).round() as usize..out_len {
            assert_eq!(id_l[i], 0.0);
            assert_eq!(id_r[i], 0.0);
        }

        let (st_l, st_r) = stretch_block(&src_l, &src_r, offset, 0, out_len, 1.5, RATE);
        for i in 0..14400 {
            assert_eq!(st_l[i], 0.0);
            assert_eq!(st_r[i], 0.0);
        }
        for i in 33600..out_len {
            assert_eq!(st_l[i], 0.0);
            assert_eq!(st_r[i], 0.0);
        }
        let mut peak = 0.0_f32;
        for i in 18000..30000 {
            peak = peak.max(st_l[i].abs()).max(st_r[i].abs());
        }
        assert!(
            peak > 0.5,
            "expected audible output inside source span, got peak {peak}"
        );

        let (pre_l, pre_r) = stretch_block(&src_l, &src_r, 0.0, -200, 400, 1.5, RATE);
        for i in 0..200 {
            assert_eq!(pre_l[i], 0.0);
            assert_eq!(pre_r[i], 0.0);
        }
    }

    #[test]
    fn one_second_at_speed_1_5_takes_under_60_ms_after_warmup() {
        let (src_l, src_r) = make_rich_stereo(2.0);
        let len = RATE as usize;
        for _ in 0..3 {
            let _ = stretch_block(&src_l, &src_r, 0.0, 0, len, 1.5, RATE);
        }
        let t0 = Instant::now();
        let (out_l, _) = stretch_block(&src_l, &src_r, 0.0, 0, len, 1.5, RATE);
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(out_l.len(), len);
        assert!(
            elapsed_ms < 60.0,
            "took {elapsed_ms:.2} ms (limit 60 ms)"
        );
    }
}
