#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Box2 {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Found {
    pub place: Box2,
    pub sure: f32,
}

impl Box2 {
    #[inline]
    fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.w.is_finite() && self.h.is_finite()
    }
}

const MAX_TMPL: usize = 48;
const MIN_TMPL: usize = 4;
const MIX_RATE: f32 = 0.08;
const RENEW_SURE: f32 = 0.8;
const LOST_SURE: f32 = 0.4;
const FOUND_AGAIN_SURE: f32 = 0.7;
const FILL_SURE: f32 = 0.35;
const SCALE_BONUS: f32 = 0.005;
const SCALES: [f32; 3] = [0.95, 1.0, 1.05];
const VEL_DAMP: f32 = 0.8;
const VEL_MIX: f32 = 0.5;
const MIN_STD_SQ: f64 = 1e-4;

#[derive(Clone)]
struct NormTmpl {
    w: usize,
    h: usize,
    data: Vec<f32>,
    valid: bool,
}

impl NormTmpl {
    fn from_raw(w: usize, h: usize, raw: &[f32]) -> Self {
        let mut data = raw.to_vec();
        let valid = normalize_raw(&mut data);
        Self { w, h, data, valid }
    }

    fn mix_raw(&mut self, raw: &[f32], alpha: f32) {
        if raw.len() != self.data.len() {
            return;
        }
        let mut fresh = raw.to_vec();
        if !normalize_raw(&mut fresh) {
            return;
        }
        if !self.valid {
            self.data = fresh;
            self.valid = true;
            return;
        }
        let keep = 1.0 - alpha;
        for (d, n) in self.data.iter_mut().zip(fresh.iter()) {
            *d = *d * keep + *n * alpha;
        }
        self.valid = normalize_unit(&mut self.data);
    }
}

fn normalize_raw(data: &mut [f32]) -> bool {
    let n = data.len();
    if n == 0 {
        return false;
    }
    let mut sum = 0.0f64;
    for &v in data.iter() {
        if !v.is_finite() {
            return false;
        }
        sum += v as f64;
    }
    let mean = sum / n as f64;
    let mut var = 0.0f64;
    for &v in data.iter() {
        let d = v as f64 - mean;
        var += d * d;
    }
    if !var.is_finite() || var <= MIN_STD_SQ * n as f64 {
        data.fill(0.0);
        return false;
    }
    let inv = 1.0 / var.sqrt();
    for v in data.iter_mut() {
        *v = ((*v as f64 - mean) * inv) as f32;
    }
    true
}

fn normalize_unit(data: &mut [f32]) -> bool {
    let n = data.len();
    if n == 0 {
        return false;
    }
    let mean = data.iter().map(|&v| v as f64).sum::<f64>() / n as f64;
    let mut var = 0.0f64;
    for &v in data.iter() {
        let d = v as f64 - mean;
        var += d * d;
    }
    if !var.is_finite() || var <= 1e-8 {
        data.fill(0.0);
        return false;
    }
    let inv = 1.0 / var.sqrt();
    for v in data.iter_mut() {
        *v = ((*v as f64 - mean) * inv) as f32;
    }
    true
}

#[derive(Clone)]
struct PyramidTmpl {
    l0: NormTmpl,
    l1: NormTmpl,
    l2: NormTmpl,
}

impl PyramidTmpl {
    fn level(&self, lvl: usize) -> &NormTmpl {
        match lvl {
            0 => &self.l0,
            1 => &self.l1,
            _ => &self.l2,
        }
    }

    fn level_mut(&mut self, lvl: usize) -> &mut NormTmpl {
        match lvl {
            0 => &mut self.l0,
            1 => &mut self.l1,
            _ => &mut self.l2,
        }
    }
}

struct SamplePlan {
    tw: usize,
    th: usize,
    x_off: [(isize, f32); MAX_TMPL],
    y_off: [(isize, f32); MAX_TMPL],
    x_min: isize,
    x_max: isize,
    y_min: isize,
    y_max: isize,
}

impl SamplePlan {
    fn new(tw: usize, th: usize, cand_w: f32, cand_h: f32) -> Self {
        let tw = tw.clamp(1, MAX_TMPL);
        let th = th.clamp(1, MAX_TMPL);
        let cw = if cand_w.is_finite() && cand_w > 0.5 { cand_w } else { 1.0 };
        let ch = if cand_h.is_finite() && cand_h > 0.5 { cand_h } else { 1.0 };
        let sx = cw / tw as f32;
        let sy = ch / th as f32;
        let hx = (tw as f32 - 1.0) * 0.5;
        let hy = (th as f32 - 1.0) * 0.5;
        let mut x_off = [(0isize, 0.0f32); MAX_TMPL];
        let mut y_off = [(0isize, 0.0f32); MAX_TMPL];
        for (i, slot) in x_off.iter_mut().take(tw).enumerate() {
            let off = (i as f32 - hx) * sx;
            let fl = off.floor();
            *slot = (fl as isize, off - fl);
        }
        for (j, slot) in y_off.iter_mut().take(th).enumerate() {
            let off = (j as f32 - hy) * sy;
            let fl = off.floor();
            *slot = (fl as isize, off - fl);
        }
        Self {
            tw,
            th,
            x_min: x_off[0].0,
            x_max: x_off[tw - 1].0,
            y_min: y_off[0].0,
            y_max: y_off[th - 1].0,
            x_off,
            y_off,
        }
    }
}

#[derive(Clone, Copy)]
struct Peak {
    x: isize,
    y: isize,
    score: f32,
}

#[derive(Clone, Copy)]
struct Candidate {
    x: isize,
    y: isize,
    bw: f32,
    bh: f32,
    scale: f32,
    score: f32,
    adj: f32,
    is_first: bool,
}

pub struct Follower {
    width: usize,
    height: usize,
    place: Box2,
    vx: f32,
    vy: f32,
    lost: bool,
    lost_steps: usize,
    first: PyramidTmpl,
    curr: PyramidTmpl,
    pyr0: Vec<f32>,
    pyr1: Vec<f32>,
    pyr2: Vec<f32>,
    w1: usize,
    h1: usize,
    w2: usize,
    h2: usize,
    scratch: Vec<f32>,
}

impl Follower {
    pub fn new(width: usize, height: usize, gray: &[u8], start: Box2) -> Option<Self> {
        if width == 0 || height == 0 {
            return None;
        }
        let len = width.checked_mul(height)?;
        if gray.len() != len {
            return None;
        }
        if !start.is_finite() || start.w <= 0.0 || start.h <= 0.0 {
            return None;
        }
        let wf = width as f32;
        let hf = height as f32;
        let bw = start.w * wf;
        let bh = start.h * hf;
        let cx = start.x * wf;
        let cy = start.y * hf;
        if !bw.is_finite() || !bh.is_finite() || !cx.is_finite() || !cy.is_finite() {
            return None;
        }
        if bw < 4.0 || bh < 4.0 {
            return None;
        }
        let eps = 1e-3f32;
        if start.x < -eps || start.x > 1.0 + eps || start.y < -eps || start.y > 1.0 + eps {
            return None;
        }
        if cx - bw * 0.5 < -eps
            || cy - bh * 0.5 < -eps
            || cx + bw * 0.5 > wf + eps
            || cy + bh * 0.5 > hf + eps
        {
            return None;
        }

        let mut pyr0 = Vec::with_capacity(len);
        pyr0.extend(gray.iter().map(|&v| v as f32));
        let mut pyr1 = Vec::new();
        let mut pyr2 = Vec::new();
        let (w1, h1) = downsample2(&pyr0, width, height, &mut pyr1);
        let (w2, h2) = downsample2(&pyr1, w1, h1, &mut pyr2);

        let t0w = (bw.round() as usize).clamp(MIN_TMPL, MAX_TMPL);
        let t0h = (bh.round() as usize).clamp(MIN_TMPL, MAX_TMPL);
        let t1w = (t0w / 2).clamp(MIN_TMPL, 24);
        let t1h = (t0h / 2).clamp(MIN_TMPL, 24);
        let t2w = (t1w / 2).clamp(MIN_TMPL, 12);
        let t2h = (t1h / 2).clamp(MIN_TMPL, 12);

        let mut scratch = Vec::with_capacity(t0w * t0h);
        sample_patch_into(&pyr0, width, height, cx, cy, bw, bh, t0w, t0h, &mut scratch);
        let l0 = NormTmpl::from_raw(t0w, t0h, &scratch);

        let (c1x, c1y) = to_coarse(cx, cy);
        sample_patch_into(&pyr1, w1, h1, c1x, c1y, bw * 0.5, bh * 0.5, t1w, t1h, &mut scratch);
        let l1 = NormTmpl::from_raw(t1w, t1h, &scratch);

        let (c2x, c2y) = to_coarse(c1x, c1y);
        sample_patch_into(&pyr2, w2, h2, c2x, c2y, bw * 0.25, bh * 0.25, t2w, t2h, &mut scratch);
        let l2 = NormTmpl::from_raw(t2w, t2h, &scratch);

        let first = PyramidTmpl { l0, l1, l2 };
        let curr = first.clone();

        let place = Box2 {
            x: start.x.clamp(0.0, 1.0),
            y: start.y.clamp(0.0, 1.0),
            w: (bw / wf).clamp(4.0 / wf, 1.0),
            h: (bh / hf).clamp(4.0 / hf, 1.0),
        };

        Some(Self {
            width,
            height,
            place,
            vx: 0.0,
            vy: 0.0,
            lost: false,
            lost_steps: 0,
            first,
            curr,
            pyr0,
            pyr1,
            pyr2,
            w1,
            h1,
            w2,
            h2,
            scratch,
        })
    }

    pub fn step(&mut self, gray: &[u8]) -> Found {
        let expected = match self.width.checked_mul(self.height) {
            Some(n) => n,
            None => return Found { place: self.place, sure: 0.0 },
        };
        if gray.len() != expected || !self.first.l0.valid {
            return Found { place: self.place, sure: 0.0 };
        }

        self.pyr0.clear();
        self.pyr0.extend(gray.iter().map(|&v| v as f32));
        let (w1, h1) = downsample2(&self.pyr0, self.width, self.height, &mut self.pyr1);
        let (w2, h2) = downsample2(&self.pyr1, w1, h1, &mut self.pyr2);
        self.w1 = w1;
        self.h1 = h1;
        self.w2 = w2;
        self.h2 = h2;

        let wf = self.width as f32;
        let hf = self.height as f32;
        let old_cx = (self.place.x * wf).clamp(0.0, (self.width - 1) as f32);
        let old_cy = (self.place.y * hf).clamp(0.0, (self.height - 1) as f32);
        let bw = (self.place.w * wf).clamp(4.0, wf);
        let bh = (self.place.h * hf).clamp(4.0, hf);

        let base_r = (bw.max(bh) * 0.75).max(24.0);
        let (pred_x, pred_y, rx, ry, use_curr) = if self.lost {
            self.lost_steps = self.lost_steps.saturating_add(1);
            let gx = self.lost_steps as f32 * (wf * 0.25);
            let gy = self.lost_steps as f32 * (hf * 0.25);
            (old_cx, old_cy, (base_r + gx).min(wf), (base_r + gy).min(hf), false)
        } else {
            let px = (old_cx + self.vx * VEL_DAMP).clamp(0.0, (self.width - 1) as f32);
            let py = (old_cy + self.vy * VEL_DAMP).clamp(0.0, (self.height - 1) as f32);
            (px, py, base_r, base_r, true)
        };

        let x0_lo = (pred_x - rx).floor().max(0.0) as isize;
        let x0_hi = (pred_x + rx).ceil().min((self.width - 1) as f32) as isize;
        let y0_lo = (pred_y - ry).floor().max(0.0) as isize;
        let y0_hi = (pred_y + ry).ceil().min((self.height - 1) as f32) as isize;

        let coarse = if bw >= 24.0 && bh >= 24.0 && self.w2 >= 4 && self.h2 >= 4 {
            2
        } else if bw >= 12.0 && bh >= 12.0 && self.w1 >= 4 && self.h1 >= 4 {
            1
        } else {
            0
        };

        let (best_first, best_curr) = self.search_pyramid(coarse, x0_lo, x0_hi, y0_lo, y0_hi, bw, bh, use_curr);

        let mut win: Option<Candidate> = None;
        if let Some(p) = best_first {
            win = self.pick_scale(p.x, p.y, bw, bh, true, win);
        }
        if use_curr {
            if let Some(p) = best_curr {
                win = self.pick_scale(p.x, p.y, bw, bh, false, win);
            }
        }

        let Some(best) = win else {
            self.lost = true;
            self.vx = 0.0;
            self.vy = 0.0;
            return Found { place: self.place, sure: 0.0 };
        };

        let (dx, dy) = self.subpixel(best);
        let final_cx = (best.x as f32 + dx).clamp(0.0, (self.width - 1) as f32);
        let final_cy = (best.y as f32 + dy).clamp(0.0, (self.height - 1) as f32);
        let sure = if best.score.is_finite() { best.score.clamp(0.0, 1.0) } else { 0.0 };

        if self.lost {
            if sure > FOUND_AGAIN_SURE {
                self.lost = false;
                self.lost_steps = 0;
                self.vx = 0.0;
                self.vy = 0.0;
                self.place = Box2 {
                    x: (final_cx / wf).clamp(0.0, 1.0),
                    y: (final_cy / hf).clamp(0.0, 1.0),
                    w: (best.bw / wf).clamp(4.0 / wf, 1.0),
                    h: (best.bh / hf).clamp(4.0 / hf, 1.0),
                };
                if sure > RENEW_SURE {
                    self.renew(final_cx, final_cy, best.bw, best.bh);
                }
            } else {
                self.vx = 0.0;
                self.vy = 0.0;
            }
        } else if sure < LOST_SURE {
            self.lost = true;
            self.lost_steps = 0;
            self.vx = 0.0;
            self.vy = 0.0;
        } else {
            let max_v = wf.max(hf) * 0.5;
            let dvx = final_cx - old_cx;
            let dvy = final_cy - old_cy;
            let nvx = self.vx * (1.0 - VEL_MIX) + dvx * VEL_MIX;
            let nvy = self.vy * (1.0 - VEL_MIX) + dvy * VEL_MIX;
            self.vx = if nvx.is_finite() { nvx.clamp(-max_v, max_v) } else { 0.0 };
            self.vy = if nvy.is_finite() { nvy.clamp(-max_v, max_v) } else { 0.0 };
            self.place = Box2 {
                x: (final_cx / wf).clamp(0.0, 1.0),
                y: (final_cy / hf).clamp(0.0, 1.0),
                w: (best.bw / wf).clamp(4.0 / wf, 1.0),
                h: (best.bh / hf).clamp(4.0 / hf, 1.0),
            };
            if sure > RENEW_SURE {
                self.renew(final_cx, final_cy, best.bw, best.bh);
            }
        }

        Found { place: self.place, sure }
    }

    fn level_data(&self, lvl: usize) -> (&[f32], usize, usize, f32) {
        match lvl {
            0 => (&self.pyr0, self.width, self.height, 1.0),
            1 => (&self.pyr1, self.w1, self.h1, 0.5),
            _ => (&self.pyr2, self.w2, self.h2, 0.25),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn search_pyramid(
        &self,
        coarse: usize,
        x0_lo: isize,
        x0_hi: isize,
        y0_lo: isize,
        y0_hi: isize,
        bw: f32,
        bh: f32,
        use_curr: bool,
    ) -> (Option<Peak>, Option<Peak>) {
        let mut peaks_f = Vec::with_capacity(4);
        let mut peaks_c = Vec::with_capacity(4);

        let (lo_x, hi_x, lo_y, hi_y) = match coarse {
            2 => (
                ((x0_lo as f32 - 1.5) * 0.25).floor().max(0.0) as isize,
                ((x0_hi as f32 - 1.5) * 0.25).ceil().min((self.w2 - 1) as f32) as isize,
                ((y0_lo as f32 - 1.5) * 0.25).floor().max(0.0) as isize,
                ((y0_hi as f32 - 1.5) * 0.25).ceil().min((self.h2 - 1) as f32) as isize,
            ),
            1 => (
                ((x0_lo as f32 - 0.5) * 0.5).floor().max(0.0) as isize,
                ((x0_hi as f32 - 0.5) * 0.5).ceil().min((self.w1 - 1) as f32) as isize,
                ((y0_lo as f32 - 0.5) * 0.5).floor().max(0.0) as isize,
                ((y0_hi as f32 - 0.5) * 0.5).ceil().min((self.h1 - 1) as f32) as isize,
            ),
            _ => (x0_lo, x0_hi, y0_lo, y0_hi),
        };

        let (img, iw, ih, scale) = self.level_data(coarse);
        let tf = self.first.level(coarse);
        let tc = if use_curr { Some(self.curr.level(coarse)) } else { None };
        let plan = SamplePlan::new(tf.w, tf.h, bw * scale, bh * scale);
        let count = (hi_x - lo_x + 1).max(0) as usize * (hi_y - lo_y + 1).max(0) as usize;
        let stride = if count * tf.w * tf.h > 300_000 { 2 } else { 1 };
        let min_dist = stride * 2;

        let mut y = lo_y;
        while y <= hi_y {
            let mut x = lo_x;
            while x <= hi_x {
                let (sf, sc) = score_pair(img, iw, ih, &plan, x, y, Some(tf), tc);
                push_peak(&mut peaks_f, x, y, sf, 4, min_dist);
                if tc.is_some() {
                    push_peak(&mut peaks_c, x, y, sc, 4, min_dist);
                }
                x += stride;
            }
            y += stride;
        }

        let refine_r = if stride > 1 { 3 } else { 2 };
        let mut lvl = coarse;
        while lvl > 0 {
            let next = lvl - 1;
            let (nimg, niw, nih, nscale) = self.level_data(next);
            let ntf = self.first.level(next);
            let ntc = if use_curr { Some(self.curr.level(next)) } else { None };
            let nplan = SamplePlan::new(ntf.w, ntf.h, bw * nscale, bh * nscale);
            let cap = if next == 0 { 1 } else { 2 };

            peaks_f = refine_list(nimg, niw, nih, &nplan, &peaks_f, refine_r, ntf, cap);
            if let Some(ntc_ref) = ntc {
                peaks_c = refine_list(nimg, niw, nih, &nplan, &peaks_c, refine_r, ntc_ref, cap);
            }
            lvl = next;
        }

        (peaks_f.into_iter().next(), peaks_c.into_iter().next())
    }

    fn pick_scale(
        &self,
        cx: isize,
        cy: isize,
        bw: f32,
        bh: f32,
        is_first: bool,
        mut best: Option<Candidate>,
    ) -> Option<Candidate> {
        let tmpl = if is_first { &self.first.l0 } else { &self.curr.l0 };
        if !tmpl.valid {
            return best;
        }
        let wf = self.width as f32;
        let hf = self.height as f32;
        let ix_max = self.width as isize - 1;
        let iy_max = self.height as isize - 1;

        for &s in &SCALES {
            let sbw = (bw * s).clamp(4.0, wf);
            let sbh = (bh * s).clamp(4.0, hf);
            let is_one = (s - 1.0).abs() < 1e-4;
            let plan = SamplePlan::new(tmpl.w, tmpl.h, sbw, sbh);
            for dy in -1isize..=1 {
                let y = cy + dy;
                if y < 0 || y > iy_max {
                    continue;
                }
                for dx in -1isize..=1 {
                    let x = cx + dx;
                    if x < 0 || x > ix_max {
                        continue;
                    }
                    let (score, _) = score_pair(&self.pyr0, self.width, self.height, &plan, x, y, Some(tmpl), None);
                    let adj = if is_one { score + SCALE_BONUS } else { score };
                    let better = match best {
                        None => true,
                        Some(b) => adj > b.adj + 1e-6 || (is_first && !b.is_first && (adj - b.adj).abs() <= 1e-6),
                    };
                    if better {
                        best = Some(Candidate {
                            x,
                            y,
                            bw: sbw,
                            bh: sbh,
                            scale: s,
                            score,
                            adj,
                            is_first,
                        });
                    }
                }
            }
        }
        best
    }

    fn subpixel(&self, best: Candidate) -> (f32, f32) {
        let tmpl = if best.is_first { &self.first.l0 } else { &self.curr.l0 };
        let plan = SamplePlan::new(tmpl.w, tmpl.h, best.bw, best.bh);
        let c = best.score;
        let dx = if best.x > 0 && best.x + 1 < self.width as isize {
            let (l, _) = score_pair(&self.pyr0, self.width, self.height, &plan, best.x - 1, best.y, Some(tmpl), None);
            let (r, _) = score_pair(&self.pyr0, self.width, self.height, &plan, best.x + 1, best.y, Some(tmpl), None);
            parabola(l, c, r)
        } else {
            0.0
        };
        let dy = if best.y > 0 && best.y + 1 < self.height as isize {
            let (u, _) = score_pair(&self.pyr0, self.width, self.height, &plan, best.x, best.y - 1, Some(tmpl), None);
            let (d, _) = score_pair(&self.pyr0, self.width, self.height, &plan, best.x, best.y + 1, Some(tmpl), None);
            parabola(u, c, d)
        } else {
            0.0
        };
        let _ = best.scale;
        (dx, dy)
    }

    fn renew(&mut self, cx: f32, cy: f32, bw: f32, bh: f32) {
        let t0w = self.curr.l0.w;
        let t0h = self.curr.l0.h;
        sample_patch_into(&self.pyr0, self.width, self.height, cx, cy, bw, bh, t0w, t0h, &mut self.scratch);
        self.curr.level_mut(0).mix_raw(&self.scratch, MIX_RATE);

        let (c1x, c1y) = to_coarse(cx, cy);
        let t1w = self.curr.l1.w;
        let t1h = self.curr.l1.h;
        sample_patch_into(&self.pyr1, self.w1, self.h1, c1x, c1y, bw * 0.5, bh * 0.5, t1w, t1h, &mut self.scratch);
        self.curr.level_mut(1).mix_raw(&self.scratch, MIX_RATE);

        let (c2x, c2y) = to_coarse(c1x, c1y);
        let t2w = self.curr.l2.w;
        let t2h = self.curr.l2.h;
        sample_patch_into(&self.pyr2, self.w2, self.h2, c2x, c2y, bw * 0.25, bh * 0.25, t2w, t2h, &mut self.scratch);
        self.curr.level_mut(2).mix_raw(&self.scratch, MIX_RATE);
    }
}

#[inline]
fn to_coarse(x: f32, y: f32) -> (f32, f32) {
    ((x - 0.5) * 0.5, (y - 0.5) * 0.5)
}

#[inline]
fn parabola(l: f32, c: f32, r: f32) -> f32 {
    if !l.is_finite() || !c.is_finite() || !r.is_finite() || c < l || c < r {
        return 0.0;
    }
    let denom = l - 2.0 * c + r;
    if denom.abs() < 1e-6 {
        return 0.0;
    }
    let d = (l - r) / (2.0 * denom);
    if d.is_finite() { d.clamp(-0.5, 0.5) } else { 0.0 }
}

fn push_peak(peaks: &mut Vec<Peak>, x: isize, y: isize, score: f32, cap: usize, min_dist: isize) {
    if !score.is_finite() {
        return;
    }
    if let Some(p) = peaks
        .iter_mut()
        .find(|p| (p.x - x).abs() <= min_dist && (p.y - y).abs() <= min_dist)
    {
        if score > p.score {
            *p = Peak { x, y, score };
        }
        return;
    }
    if peaks.len() < cap {
        peaks.push(Peak { x, y, score });
        return;
    }
    if let Some(worst) = peaks.iter_mut().min_by(|a, b| a.score.total_cmp(&b.score)) {
        if score > worst.score {
            *worst = Peak { x, y, score };
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn refine_list(
    img: &[f32],
    iw: usize,
    ih: usize,
    plan: &SamplePlan,
    seeds: &[Peak],
    radius: isize,
    tmpl: &NormTmpl,
    cap: usize,
) -> Vec<Peak> {
    let mut out = Vec::with_capacity(cap);
    let ix_max = iw as isize - 1;
    let iy_max = ih as isize - 1;
    for s in seeds {
        let cx = (s.x as f32 * 2.0 + 0.5).round() as isize;
        let cy = (s.y as f32 * 2.0 + 0.5).round() as isize;
        let x_lo = (cx - radius).max(0);
        let x_hi = (cx + radius).min(ix_max);
        let y_lo = (cy - radius).max(0);
        let y_hi = (cy + radius).min(iy_max);
        for y in y_lo..=y_hi {
            for x in x_lo..=x_hi {
                let (score, _) = score_pair(img, iw, ih, plan, x, y, Some(tmpl), None);
                push_peak(&mut out, x, y, score, cap, 2);
            }
        }
    }
    out.sort_by(|a, b| b.score.total_cmp(&a.score));
    out
}

#[allow(clippy::too_many_arguments)]
fn score_pair(
    img: &[f32],
    iw: usize,
    ih: usize,
    plan: &SamplePlan,
    cx: isize,
    cy: isize,
    t1: Option<&NormTmpl>,
    t2: Option<&NormTmpl>,
) -> (f32, f32) {
    let v1 = t1.is_some_and(|t| t.valid && t.data.len() == plan.tw * plan.th);
    let v2 = t2.is_some_and(|t| t.valid && t.data.len() == plan.tw * plan.th);
    if !v1 && !v2 {
        return (0.0, 0.0);
    }
    let d1 = t1.filter(|_| v1).map(|t| t.data.as_slice());
    let d2 = t2.filter(|_| v2).map(|t| t.data.as_slice());

    let interior = cx + plan.x_min >= 0
        && cx + plan.x_max + 1 < iw as isize
        && cy + plan.y_min >= 0
        && cy + plan.y_max + 1 < ih as isize;

    let mut sum = 0.0f64;
    let mut sum_sq = 0.0f64;
    let mut dot1 = 0.0f64;
    let mut dot2 = 0.0f64;
    let mut idx = 0usize;

    if interior {
        for &(dy, fy) in &plan.y_off[..plan.th] {
            let row0 = (cy + dy) as usize * iw;
            let row1 = row0 + iw;
            for &(dx, fx) in &plan.x_off[..plan.tw] {
                let col = (cx + dx) as usize;
                let p00 = img[row0 + col];
                let p10 = img[row0 + col + 1];
                let p01 = img[row1 + col];
                let p11 = img[row1 + col + 1];
                let top = p00 + (p10 - p00) * fx;
                let bot = p01 + (p11 - p01) * fx;
                let val = (top + (bot - top) * fy) as f64;
                sum += val;
                sum_sq += val * val;
                if let Some(s) = d1 {
                    dot1 += val * s[idx] as f64;
                }
                if let Some(s) = d2 {
                    dot2 += val * s[idx] as f64;
                }
                idx += 1;
            }
        }
    } else {
        let max_x = iw as isize - 1;
        let max_y = ih as isize - 1;
        for &(dy, fy) in &plan.y_off[..plan.th] {
            let yc = cy + dy;
            let row0 = yc.clamp(0, max_y) as usize * iw;
            let row1 = (yc + 1).clamp(0, max_y) as usize * iw;
            for &(dx, fx) in &plan.x_off[..plan.tw] {
                let xc = cx + dx;
                let c0 = xc.clamp(0, max_x) as usize;
                let c1 = (xc + 1).clamp(0, max_x) as usize;
                let p00 = img[row0 + c0];
                let p10 = img[row0 + c1];
                let p01 = img[row1 + c0];
                let p11 = img[row1 + c1];
                let top = p00 + (p10 - p00) * fx;
                let bot = p01 + (p11 - p01) * fx;
                let val = (top + (bot - top) * fy) as f64;
                sum += val;
                sum_sq += val * val;
                if let Some(s) = d1 {
                    dot1 += val * s[idx] as f64;
                }
                if let Some(s) = d2 {
                    dot2 += val * s[idx] as f64;
                }
                idx += 1;
            }
        }
    }

    let n = (plan.tw * plan.th) as f64;
    let var = sum_sq - (sum * sum) / n;
    if !var.is_finite() || var <= MIN_STD_SQ * n {
        return (0.0, 0.0);
    }
    let inv = 1.0 / var.sqrt();
    let s1 = if v1 {
        let r = (dot1 * inv) as f32;
        if r.is_finite() { r.clamp(-1.0, 1.0) } else { 0.0 }
    } else {
        0.0
    };
    let s2 = if v2 {
        let r = (dot2 * inv) as f32;
        if r.is_finite() { r.clamp(-1.0, 1.0) } else { 0.0 }
    } else {
        0.0
    };
    (s1, s2)
}

fn downsample2(src: &[f32], sw: usize, sh: usize, dst: &mut Vec<f32>) -> (usize, usize) {
    let dw = sw.div_ceil(2);
    let dh = sh.div_ceil(2);
    dst.clear();
    dst.reserve(dw * dh);
    for y in 0..dh {
        let y0 = y * 2;
        let y1 = (y0 + 1).min(sh - 1);
        let r0 = y0 * sw;
        let r1 = y1 * sw;
        for x in 0..dw {
            let x0 = x * 2;
            let x1 = (x0 + 1).min(sw - 1);
            let avg = (src[r0 + x0] + src[r0 + x1] + src[r1 + x0] + src[r1 + x1]) * 0.25;
            dst.push(avg);
        }
    }
    (dw, dh)
}

#[allow(clippy::too_many_arguments)]
fn sample_patch_into(
    img: &[f32],
    iw: usize,
    ih: usize,
    cx: f32,
    cy: f32,
    bw: f32,
    bh: f32,
    tw: usize,
    th: usize,
    out: &mut Vec<f32>,
) {
    out.clear();
    out.reserve(tw * th);
    let sx = bw / tw.max(1) as f32;
    let sy = bh / th.max(1) as f32;
    let hx = (tw as f32 - 1.0) * 0.5;
    let hy = (th as f32 - 1.0) * 0.5;
    for ty in 0..th {
        let py = cy + (ty as f32 - hy) * sy;
        for tx in 0..tw {
            let px = cx + (tx as f32 - hx) * sx;
            out.push(sample_bilinear(img, iw, ih, px, py));
        }
    }
}

#[inline]
fn sample_bilinear(img: &[f32], iw: usize, ih: usize, x: f32, y: f32) -> f32 {
    if iw == 0 || ih == 0 || img.len() < iw * ih {
        return 0.0;
    }
    let xf = if x.is_finite() { x.clamp(0.0, (iw - 1) as f32) } else { 0.0 };
    let yf = if y.is_finite() { y.clamp(0.0, (ih - 1) as f32) } else { 0.0 };
    let x0 = xf.floor() as usize;
    let y0 = yf.floor() as usize;
    let x1 = (x0 + 1).min(iw - 1);
    let y1 = (y0 + 1).min(ih - 1);
    let fx = xf - x0 as f32;
    let fy = yf - y0 as f32;
    let r0 = y0 * iw;
    let r1 = y1 * iw;
    let top = img[r0 + x0] + (img[r0 + x1] - img[r0 + x0]) * fx;
    let bot = img[r1 + x0] + (img[r1 + x1] - img[r1 + x0]) * fx;
    top + (bot - top) * fy
}

/// Softens the way (zero-phase, about `seconds` wide), fills the places with sure < 0.35 by going straight between the sure ones, and keeps only the points that are needed (Douglas-Peucker, tolerance `near`)
pub fn tidy(list: &[(f64, Found)], seconds: f64, near: f32) -> Vec<(f64, Box2)> {
    let mut items: Vec<(f64, Box2, f32)> = list
        .iter()
        .filter(|(t, _)| t.is_finite())
        .map(|&(t, f)| {
            let ok = f.place.is_finite() && f.sure.is_finite();
            let sure = if ok { f.sure.clamp(0.0, 1.0) } else { 0.0 };
            let place = if f.place.is_finite() {
                f.place
            } else {
                Box2 { x: 0.0, y: 0.0, w: 0.0, h: 0.0 }
            };
            (t, place, sure)
        })
        .collect();

    if items.is_empty() {
        return Vec::new();
    }

    items.sort_by(|a, b| a.0.total_cmp(&b.0));

    let sure_idx: Vec<usize> = items
        .iter()
        .enumerate()
        .filter(|(_, (_, _, s))| *s >= FILL_SURE)
        .map(|(i, _)| i)
        .collect();

    if let (Some(&first), Some(&last)) = (sure_idx.first(), sure_idx.last()) {
        let head = items[first].1;
        for item in &mut items[..first] {
            item.1 = head;
        }
        let tail = items[last].1;
        for item in &mut items[(last + 1)..] {
            item.1 = tail;
        }
        for pair in sure_idx.windows(2) {
            let i0 = pair[0];
            let i1 = pair[1];
            if i1 <= i0 + 1 {
                continue;
            }
            let t0 = items[i0].0;
            let t1 = items[i1].0;
            let b0 = items[i0].1;
            let b1 = items[i1].1;
            let dt = t1 - t0;
            for k in (i0 + 1)..i1 {
                let u = if dt > 0.0 && dt.is_finite() {
                    ((items[k].0 - t0) / dt).clamp(0.0, 1.0) as f32
                } else {
                    ((k - i0) as f32 / (i1 - i0) as f32).clamp(0.0, 1.0)
                };
                items[k].1 = lerp_box(b0, b1, u);
            }
        }
    }

    let n = items.len();
    let mut pts: Vec<(f64, Box2)> = if n > 2 && seconds.is_finite() && seconds > 0.0 {
        let span = (items[n - 1].0 - items[0].0).max(0.0);
        let width = seconds.min(span * 2.0).max(seconds.min(1.0));
        let half = width * 0.5;
        let sigma = (width * 0.25).max(1e-12);
        let mut out = Vec::with_capacity(n);
        let mut lo = 0usize;
        let mut hi = 0usize;
        for i in 0..n {
            let t0 = items[i].0;
            while lo < i && t0 - items[lo].0 > half {
                lo += 1;
            }
            while hi + 1 < n && items[hi + 1].0 - t0 <= half {
                hi += 1;
            }
            let mut sw = 0.0f64;
            let mut st = 0.0f64;
            let mut stt = 0.0f64;
            let mut sx = 0.0f64;
            let mut stx = 0.0f64;
            let mut sy = 0.0f64;
            let mut sty = 0.0f64;
            let mut sbw = 0.0f64;
            let mut stbw = 0.0f64;
            let mut sbh = 0.0f64;
            let mut stbh = 0.0f64;
            for item in &items[lo..=hi] {
                let dt = item.0 - t0;
                let z = dt / sigma;
                let w = (-0.5 * z * z).exp();
                let bx = item.1.x as f64;
                let by = item.1.y as f64;
                let bw = item.1.w as f64;
                let bh = item.1.h as f64;
                sw += w;
                st += w * dt;
                stt += w * dt * dt;
                sx += w * bx;
                stx += w * dt * bx;
                sy += w * by;
                sty += w * dt * by;
                sbw += w * bw;
                stbw += w * dt * bw;
                sbh += w * bh;
                stbh += w * dt * bh;
            }
            let denom = sw * stt - st * st;
            let use_lin = sw > 0.0 && stt > 0.0 && denom.is_finite() && denom > 1e-12 * sw * stt;
            let fit = |s0: f64, s1: f64, fallback: f32| -> f32 {
                let v = if use_lin {
                    (stt * s0 - st * s1) / denom
                } else if sw > 0.0 {
                    s0 / sw
                } else {
                    fallback as f64
                };
                if v.is_finite() { v as f32 } else { fallback }
            };
            let fb = items[i].1;
            out.push((
                t0,
                Box2 {
                    x: fit(sx, stx, fb.x),
                    y: fit(sy, sty, fb.y),
                    w: fit(sbw, stbw, fb.w).max(0.0),
                    h: fit(sbh, stbh, fb.h).max(0.0),
                },
            ));
        }
        out
    } else {
        items.into_iter().map(|(t, b, _)| (t, b)).collect()
    };

    if pts.len() <= 2 {
        return pts;
    }

    if near.is_infinite() && near.is_sign_positive() {
        return vec![pts[0], pts[pts.len() - 1]];
    }
    let tol = if near.is_finite() { near.max(0.0) } else { 0.0 };
    if tol == 0.0 {
        return pts;
    }

    let len = pts.len();
    let mut keep = vec![false; len];
    keep[0] = true;
    keep[len - 1] = true;
    let mut stack = vec![(0usize, len - 1)];

    while let Some((a, b)) = stack.pop() {
        if b <= a + 1 {
            continue;
        }
        let (ta, ba) = pts[a];
        let (tb, bb) = pts[b];
        let dt = tb - ta;
        let mut best_d = -1.0f32;
        let mut best_i = a;
        for (i, &(ti, bi)) in pts.iter().enumerate().take(b).skip(a + 1) {
            let u = if dt > 0.0 && dt.is_finite() {
                ((ti - ta) / dt).clamp(0.0, 1.0) as f32
            } else {
                0.0
            };
            let d = box_dist(bi, lerp_box(ba, bb, u));
            if d > best_d {
                best_d = d;
                best_i = i;
            }
        }
        if best_d > tol {
            keep[best_i] = true;
            stack.push((a, best_i));
            stack.push((best_i, b));
        }
    }

    let mut result = Vec::new();
    for (p, k) in pts.drain(..).zip(keep) {
        if k {
            result.push(p);
        }
    }
    result
}

#[inline]
fn lerp_box(a: Box2, b: Box2, u: f32) -> Box2 {
    Box2 {
        x: a.x + (b.x - a.x) * u,
        y: a.y + (b.y - a.y) * u,
        w: a.w + (b.w - a.w) * u,
        h: a.h + (b.h - a.h) * u,
    }
}

#[inline]
fn box_dist(a: Box2, b: Box2) -> f32 {
    let pos = (a.x - b.x).hypot(a.y - b.y);
    let size = (a.w - b.w).abs().max((a.h - b.h).abs());
    let d = pos.max(size);
    if d.is_finite() { d } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 320;
    const H: usize = 180;

    fn hash2(x: i32, y: i32, seed: u32) -> f32 {
        let mut h = (x as u32).wrapping_mul(374_761_393)
            ^ (y as u32).wrapping_mul(668_265_263)
            ^ seed.wrapping_mul(2_246_822_519);
        h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
        h ^= h >> 16;
        h as f32 / u32::MAX as f32
    }

    fn value_noise(x: f32, y: f32, cell: f32, seed: u32) -> f32 {
        let sx = x / cell;
        let sy = y / cell;
        let x0 = sx.floor() as i32;
        let y0 = sy.floor() as i32;
        let fx = sx - x0 as f32;
        let fy = sy - y0 as f32;
        let ux = fx * fx * (3.0 - 2.0 * fx);
        let uy = fy * fy * (3.0 - 2.0 * fy);
        let a = hash2(x0, y0, seed);
        let b = hash2(x0 + 1, y0, seed);
        let c = hash2(x0, y0 + 1, seed);
        let d = hash2(x0 + 1, y0 + 1, seed);
        let top = a + (b - a) * ux;
        let bot = c + (d - c) * ux;
        top + (bot - top) * uy
    }

    fn bg_tex(x: usize, y: usize) -> f32 {
        let n1 = value_noise(x as f32, y as f32, 11.0, 1);
        let n2 = value_noise(x as f32, y as f32, 4.5, 7);
        45.0 + (n1 * 0.65 + n2 * 0.35) * 140.0
    }

    fn patch_tex(u: f32, v: f32) -> f32 {
        let px = (u + 0.5) * 32.0;
        let py = (v + 0.5) * 32.0;
        let n1 = value_noise(px, py, 5.0, 99);
        let n2 = value_noise(px, py, 2.5, 131);
        let ring = ((u * u + v * v).sqrt() * 14.0).sin() * 0.5 + 0.5;
        35.0 + (n1 * 0.45 + n2 * 0.35 + ring * 0.2) * 150.0
    }

    fn render(cx: f32, cy: f32, bw: f32, bh: f32, brightness: f32, show_patch: bool) -> Vec<u8> {
        let mut img = vec![0u8; W * H];
        let x0 = (cx - bw * 0.5).floor() as isize;
        let x1 = (cx + bw * 0.5).ceil() as isize;
        let y0 = (cy - bh * 0.5).floor() as isize;
        let y1 = (cy + bh * 0.5).ceil() as isize;
        for y in 0..H {
            for x in 0..W {
                let mut val = bg_tex(x, y);
                if show_patch
                    && (x as isize) >= x0
                    && (x as isize) <= x1
                    && (y as isize) >= y0
                    && (y as isize) <= y1
                {
                    let u = (x as f32 - cx) / bw;
                    let v = (y as f32 - cy) / bh;
                    if u.abs() <= 0.5 && v.abs() <= 0.5 {
                        val = patch_tex(u, v);
                    }
                }
                img[y * W + x] = (val * brightness).round().clamp(0.0, 255.0) as u8;
            }
        }
        img
    }

    fn make_box(cx: f32, cy: f32, bw: f32, bh: f32) -> Box2 {
        Box2 { x: cx / W as f32, y: cy / H as f32, w: bw / W as f32, h: bh / H as f32 }
    }

    #[test]
    fn new_rejects_bad_inputs() {
        let img = vec![128u8; W * H];
        assert!(Follower::new(0, H, &[], make_box(0.0, 0.0, 10.0, 10.0)).is_none());
        assert!(Follower::new(W, H, &img[..100], make_box(160.0, 90.0, 24.0, 24.0)).is_none());
        assert!(Follower::new(W, H, &img, make_box(160.0, 90.0, 3.0, 24.0)).is_none());
        assert!(Follower::new(W, H, &img, make_box(160.0, 90.0, 24.0, 3.5)).is_none());
        assert!(Follower::new(W, H, &img, make_box(-10.0, 90.0, 24.0, 24.0)).is_none());
        assert!(Follower::new(W, H, &img, make_box(318.0, 90.0, 24.0, 24.0)).is_none());
        assert!(
            Follower::new(W, H, &img, Box2 { x: f32::NAN, y: 0.5, w: 0.1, h: 0.1 }).is_none()
        );
        assert!(
            Follower::new(W, H, &img, Box2 { x: 0.5, y: f32::INFINITY, w: 0.1, h: 0.1 }).is_none()
        );
    }

    #[test]
    fn tracks_straight_way() {
        let bw = 32.0;
        let bh = 32.0;
        let first = render(60.0, 90.0, bw, bh, 1.0, true);
        let mut f = Follower::new(W, H, &first, make_box(60.0, 90.0, bw, bh)).unwrap();
        let mut max_err = 0.0f32;
        for i in 1..40 {
            let cx = 60.0 + i as f32 * 4.5;
            let cy = 90.0 + i as f32 * 1.1;
            let frame = render(cx, cy, bw, bh, 1.0, true);
            let found = f.step(&frame);
            assert!(found.sure > 0.85, "frame {i} sure={}", found.sure);
            let err = (found.place.x * W as f32 - cx).hypot(found.place.y * H as f32 - cy);
            max_err = max_err.max(err);
        }
        assert!(max_err < 1.5, "straight max_err={max_err}");
    }

    #[test]
    fn tracks_curved_way() {
        let bw = 32.0;
        let bh = 32.0;
        let pos = |i: usize| {
            let t = i as f32 * 0.14;
            (160.0 + t.cos() * 70.0, 90.0 + t.sin() * 45.0)
        };
        let (x0, y0) = pos(0);
        let first = render(x0, y0, bw, bh, 1.0, true);
        let mut f = Follower::new(W, H, &first, make_box(x0, y0, bw, bh)).unwrap();
        let mut max_err = 0.0f32;
        for i in 1..50 {
            let (cx, cy) = pos(i);
            let frame = render(cx, cy, bw, bh, 1.0, true);
            let found = f.step(&frame);
            assert!(found.sure > 0.8, "frame {i} sure={}", found.sure);
            let err = (found.place.x * W as f32 - cx).hypot(found.place.y * H as f32 - cy);
            max_err = max_err.max(err);
        }
        assert!(max_err < 1.5, "curved max_err={max_err}");
    }

    #[test]
    fn tracks_slow_growth() {
        let bw0 = 32.0;
        let bh0 = 32.0;
        let first = render(100.0, 90.0, bw0, bh0, 1.0, true);
        let mut f = Follower::new(W, H, &first, make_box(100.0, 90.0, bw0, bh0)).unwrap();
        let mut max_size_err = 0.0f32;
        let mut last_size_err = 0.0f32;
        for i in 1..=60 {
            let scale = 1.0 + 0.4 * (i as f32 / 60.0);
            let cx = 100.0 + i as f32 * 1.5;
            let cy = 90.0;
            let bw = bw0 * scale;
            let bh = bh0 * scale;
            let frame = render(cx, cy, bw, bh, 1.0, true);
            let found = f.step(&frame);
            let ew = (found.place.w * W as f32 - bw).abs() / bw;
            let eh = (found.place.h * H as f32 - bh).abs() / bh;
            let err = ew.max(eh);
            max_size_err = max_size_err.max(err);
            last_size_err = err;
            let pos_err = (found.place.x * W as f32 - cx).hypot(found.place.y * H as f32 - cy);
            assert!(pos_err < 2.0, "frame {i} pos_err={pos_err}");
        }
        assert!(
            max_size_err < 0.15 && last_size_err < 0.15,
            "max_size_err={max_size_err} last_size_err={last_size_err}"
        );
    }

    #[test]
    fn handles_brightness_change() {
        let bw = 32.0;
        let bh = 32.0;
        let first = render(80.0, 90.0, bw, bh, 1.0, true);
        let mut f = Follower::new(W, H, &first, make_box(80.0, 90.0, bw, bh)).unwrap();
        let mut max_err = 0.0f32;
        for i in 1..40 {
            let cx = 80.0 + i as f32 * 3.0;
            let cy = 90.0;
            let bright = if i < 20 {
                1.0 + 0.3 * (i as f32 / 20.0)
            } else {
                1.3 - 0.6 * ((i - 20) as f32 / 20.0)
            };
            let frame = render(cx, cy, bw, bh, bright, true);
            let found = f.step(&frame);
            assert!(found.sure > 0.85, "frame {i} bright={bright} sure={}", found.sure);
            let err = (found.place.x * W as f32 - cx).hypot(found.place.y * H as f32 - cy);
            max_err = max_err.max(err);
        }
        assert!(max_err < 1.5, "brightness max_err={max_err}");
    }

    #[test]
    fn recovers_after_hidden() {
        let bw = 32.0;
        let bh = 32.0;
        let first = render(60.0, 90.0, bw, bh, 1.0, true);
        let mut f = Follower::new(W, H, &first, make_box(60.0, 90.0, bw, bh)).unwrap();
        let mut held = make_box(60.0, 90.0, bw, bh);
        for i in 1..10 {
            let frame = render(60.0 + i as f32 * 3.0, 90.0, bw, bh, 1.0, true);
            held = f.step(&frame).place;
        }
        for i in 10..20 {
            let frame = render(60.0 + i as f32 * 3.0, 90.0, bw, bh, 1.0, false);
            let found = f.step(&frame);
            assert!(found.sure < 0.7, "hidden frame {i} sure={}", found.sure);
            assert_eq!(found.place, held, "hidden frame {i} moved");
        }
        for i in 20..30 {
            let cx = 60.0 + i as f32 * 3.0;
            let frame = render(cx, 90.0, bw, bh, 1.0, true);
            let found = f.step(&frame);
            assert!(found.sure > 0.85, "return frame {i} sure={}", found.sure);
            let err = (found.place.x * W as f32 - cx).hypot(found.place.y * H as f32 - 90.0);
            assert!(err < 1.5, "return frame {i} err={err}");
        }
    }

    #[test]
    fn leaving_edge_does_not_panic() {
        let bw = 32.0;
        let bh = 32.0;
        let first = render(260.0, 90.0, bw, bh, 1.0, true);
        let mut f = Follower::new(W, H, &first, make_box(260.0, 90.0, bw, bh)).unwrap();
        for i in 1..30 {
            let cx = 260.0 + i as f32 * 6.0;
            let frame = render(cx, 90.0, bw, bh, 1.0, true);
            let found = f.step(&frame);
            assert!(found.place.is_finite());
            assert!(found.sure.is_finite());
            assert!((0.0..=1.0).contains(&found.sure));
        }
        let wrong = vec![0u8; 5];
        let safe = f.step(&wrong);
        assert_eq!(safe.sure, 0.0);
    }

    #[test]
    fn flat_pictures_do_not_panic() {
        let flat = vec![120u8; W * H];
        let mut f = Follower::new(W, H, &flat, make_box(160.0, 90.0, 32.0, 32.0)).unwrap();
        for _ in 0..5 {
            let found = f.step(&flat);
            assert_eq!(found.sure, 0.0);
            assert!(found.place.is_finite());
        }

        let tex = render(160.0, 90.0, 32.0, 32.0, 1.0, true);
        let mut f2 = Follower::new(W, H, &tex, make_box(160.0, 90.0, 32.0, 32.0)).unwrap();
        let found = f2.step(&flat);
        assert_eq!(found.sure, 0.0);
        assert!(found.place.is_finite());
    }

    #[test]
    fn tidy_empty_and_bad_numbers() {
        assert!(tidy(&[], 0.3, 0.01).is_empty());
        let bad = vec![
            (f64::NAN, Found { place: Box2 { x: 0.5, y: 0.5, w: 0.1, h: 0.1 }, sure: 1.0 }),
            (0.0, Found { place: Box2 { x: f32::INFINITY, y: 0.5, w: 0.1, h: 0.1 }, sure: 1.0 }),
            (1.0, Found { place: Box2 { x: 0.2, y: 0.3, w: 0.1, h: 0.1 }, sure: 0.9 }),
        ];
        let out = tidy(&bad, f64::NAN, f32::NAN);
        assert!(!out.is_empty());
        assert!(out.iter().all(|(t, b)| t.is_finite() && b.is_finite()));
    }

    #[test]
    fn tidy_straight_way_needs_two_points() {
        let list: Vec<(f64, Found)> = (0..60)
            .map(|i| {
                let t = i as f64 / 30.0;
                let u = i as f32 / 59.0;
                (
                    t,
                    Found {
                        place: Box2 { x: 0.1 + 0.8 * u, y: 0.2 + 0.5 * u, w: 0.1, h: 0.1 },
                        sure: 1.0,
                    },
                )
            })
            .collect();
        let out = tidy(&list, 0.4, 0.001);
        assert_eq!(out.len(), 2);
        assert!((out[0].1.x - 0.1).abs() < 1e-4);
        assert!((out[1].1.x - 0.9).abs() < 1e-4);
    }

    #[test]
    fn tidy_reduces_noise() {
        let list: Vec<(f64, Found)> = (0..80)
            .map(|i| {
                let t = i as f64 / 30.0;
                let n = if i % 2 == 0 { 0.02 } else { -0.02 };
                (
                    t,
                    Found {
                        place: Box2 { x: 0.5 + n, y: 0.5 - n, w: 0.1, h: 0.1 },
                        sure: 1.0,
                    },
                )
            })
            .collect();
        let out = tidy(&list, 0.4, 0.0);
        let raw_energy: f32 = list.iter().map(|(_, f)| (f.place.x - 0.5).powi(2)).sum();
        let smooth_energy: f32 = out.iter().map(|(_, b)| (b.x - 0.5).powi(2)).sum();
        assert!(smooth_energy < raw_energy * 0.2, "raw={raw_energy} smooth={smooth_energy}");
    }

    #[test]
    fn tidy_fills_holes() {
        let mut list: Vec<(f64, Found)> = (0..21)
            .map(|i| {
                let t = i as f64 / 10.0;
                let u = i as f32 / 20.0;
                (
                    t,
                    Found {
                        place: Box2 { x: 0.1 + 0.8 * u, y: 0.5, w: 0.1, h: 0.1 },
                        sure: 1.0,
                    },
                )
            })
            .collect();
        for item in &mut list[6..15] {
            item.1.place.x = 0.99;
            item.1.place.y = 0.01;
            item.1.sure = 0.1;
        }
        let filled = tidy(&list, 0.0, 0.0);
        assert_eq!(filled.len(), list.len());
        for (i, &(_, b)) in filled.iter().enumerate() {
            let expected = 0.1 + 0.8 * (i as f32 / 20.0);
            assert!((b.x - expected).abs() < 1e-4, "i={i} x={} exp={expected}", b.x);
            assert!((b.y - 0.5).abs() < 1e-4, "i={i} y={}", b.y);
        }
        let simple = tidy(&list, 0.3, 0.001);
        assert_eq!(simple.len(), 2);
    }
}
