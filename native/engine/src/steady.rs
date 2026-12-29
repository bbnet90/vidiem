//! Video stabilisation: frame-to-frame similarity tracking, cut detection, and path smoothing.

/// Grayscale image buffer (typically ~320×180).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gray {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

impl Gray {
    #[inline]
    fn is_valid(&self) -> bool {
        self.width > 0
            && self.height > 0
            && self
                .width
                .checked_mul(self.height)
                .is_some_and(|n| self.data.len() >= n)
    }

    #[inline]
    fn pixel_len(&self) -> Option<usize> {
        if self.width == 0 || self.height == 0 {
            return None;
        }
        let n = self.width.checked_mul(self.height)?;
        if self.data.len() >= n {
            Some(n)
        } else {
            None
        }
    }
}

/// Similarity movement from picture A to picture B:
/// - `x`, `y`: shift in fractions of frame width / height (around frame center)
/// - `turn`: clockwise rotation in degrees (image coordinates: x right, y down)
/// - `grow`: natural log of scale factor
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Move {
    pub x: f32,
    pub y: f32,
    pub turn: f32,
    pub grow: f32,
}

#[derive(Clone, Copy)]
struct Match {
    ux: f32,
    uy: f32,
    vx: f32,
    vy: f32,
}

#[derive(Clone, Default)]
struct Level {
    width: usize,
    height: usize,
    data: Vec<f32>,
}

#[derive(Clone, Default)]
struct Pyramid {
    levels: Vec<Level>,
    count: usize,
}

impl Pyramid {
    fn new() -> Self {
        let mut levels = Vec::with_capacity(MAX_PYR_LEVELS);
        for _ in 0..MAX_PYR_LEVELS {
            levels.push(Level::default());
        }
        Self { levels, count: 0 }
    }

    fn build(&mut self, img: &Gray) {
        let Some(n) = img.pixel_len() else {
            self.count = 0;
            return;
        };
        if self.levels.len() < MAX_PYR_LEVELS {
            self.levels.resize_with(MAX_PYR_LEVELS, Level::default);
        }

        // Level 0: convert u8 -> f32 directly.
        let l0 = &mut self.levels[0];
        l0.width = img.width;
        l0.height = img.height;
        l0.data.clear();
        l0.data.reserve(n);
        for &v in &img.data[..n] {
            l0.data.push(v as f32);
        }
        let mut count = 1;

        while count < MAX_PYR_LEVELS {
            let prev_w = self.levels[count - 1].width;
            let prev_h = self.levels[count - 1].height;
            let dw = prev_w / 2;
            let dh = prev_h / 2;
            if dw < 16 || dh < 16 {
                break;
            }
            let (left, right) = self.levels.split_at_mut(count);
            let src = &left[count - 1];
            let dst = &mut right[0];
            downsample_121(src, dst, dw, dh);
            count += 1;
        }
        self.count = count;
    }
}

const MAX_PYR_LEVELS: usize = 4;
const GRID_COLS: usize = 20;
const GRID_ROWS: usize = 10;
const MAX_CORNERS: usize = GRID_COLS * GRID_ROWS;
const WIN_R_FINE: usize = 4; // 9×9 at level 0
const WIN_R_COARSE: usize = 3; // 7×7 at coarser levels
const MAX_PATCH_PIX: usize = (2 * WIN_R_FINE + 1) * (2 * WIN_R_FINE + 1);
const CORNER_MARGIN: usize = WIN_R_FINE + 2; // 6 px border so level-0 window + central diff fit
const FB_MAX_ERR_SQ: f32 = 0.6 * 0.6;
const RANSAC_ITERS: usize = 120;
const RANSAC_THRESH: f32 = 1.5;
const RANSAC_THRESH_SQ: f32 = RANSAC_THRESH * RANSAC_THRESH;
const MIN_INLIERS: usize = 6;
const ASPECT_16_9: f64 = 16.0 / 9.0;

/// Separable `[1, 2, 1] / 4` downsample centered at `(2x, 2y)` so coordinates scale by exact 0.5.
fn downsample_121(src: &Level, dst: &mut Level, dw: usize, dh: usize) {
    let sw = src.width;
    let sh = src.height;
    let sdata = &src.data;
    dst.width = dw;
    dst.height = dh;
    dst.data.clear();
    dst.data.resize(dw * dh, 0.0);

    for y in 0..dh {
        let sy = 2 * y;
        let ym = sy.saturating_sub(1);
        let yp = (sy + 1).min(sh - 1);
        let row_m = &sdata[ym * sw..(ym + 1) * sw];
        let row_c = &sdata[sy * sw..(sy + 1) * sw];
        let row_p = &sdata[yp * sw..(yp + 1) * sw];
        let out_row = &mut dst.data[y * dw..(y + 1) * dw];

        for (x, out) in out_row.iter_mut().enumerate() {
            let sx = 2 * x;
            let xm = sx.saturating_sub(1);
            let xp = (sx + 1).min(sw - 1);

            let hm = row_m[xm] + 2.0 * row_m[sx] + row_m[xp];
            let hc = row_c[xm] + 2.0 * row_c[sx] + row_c[xp];
            let hp = row_p[xm] + 2.0 * row_p[sx] + row_p[xp];
            *out = (hm + 2.0 * hc + hp) * (1.0 / 16.0);
        }
    }
}

#[inline]
fn sample_bilinear_clamped(level: &Level, x: f32, y: f32) -> f32 {
    let w = level.width;
    let h = level.height;
    let max_x = (w - 1) as f32;
    let max_y = (h - 1) as f32;
    let xc = x.clamp(0.0, max_x);
    let yc = y.clamp(0.0, max_y);
    let x0 = xc as usize;
    let y0 = yc as usize;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let fx = xc - x0 as f32;
    let fy = yc - y0 as f32;
    let row0 = y0 * w;
    let row1 = y1 * w;
    let d = &level.data;
    let v00 = d[row0 + x0];
    let v10 = d[row0 + x1];
    let v01 = d[row1 + x0];
    let v11 = d[row1 + x1];
    let top = v00 + (v10 - v00) * fx;
    let bot = v01 + (v11 - v01) * fx;
    top + (bot - top) * fy
}

#[inline]
fn sample_bilinear_in_bounds(level: &Level, x: f32, y: f32) -> f32 {
    let w = level.width;
    let x0 = x as usize;
    let y0 = y as usize;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(level.height - 1);
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;
    let row0 = y0 * w;
    let row1 = y1 * w;
    let d = &level.data;
    let v00 = d[row0 + x0];
    let v10 = d[row0 + x1];
    let v01 = d[row1 + x0];
    let v11 = d[row1 + x1];
    let top = v00 + (v10 - v00) * fx;
    let bot = v01 + (v11 - v01) * fx;
    top + (bot - top) * fy
}

/// Reusable frame-to-frame motion tracker using a 4-level pyramid, Shi-Tomasi grid corners,
/// inverse-compositional pyramidal Lucas-Kanade with forward-backward verification,
/// and deterministic MSAC + least-squares similarity fitting.
pub struct Tracker {
    has_prev: bool,
    prev_gray: Gray,
    prev_pyr: Pyramid,
    curr_pyr: Pyramid,
    ix2: Vec<f32>,
    iy2: Vec<f32>,
    ixy: Vec<f32>,
    cell_scores: [f32; MAX_CORNERS],
    cell_coords: [(f32, f32); MAX_CORNERS],
    corners: Vec<(f32, f32)>,
    matches: Vec<Match>,
    inliers: Vec<u8>,
    best_inliers: Vec<u8>,
    tight_inliers: Vec<u8>,
    errs: Vec<f32>,
    err_scratch: Vec<f32>,
}

impl Default for Tracker {
    fn default() -> Self {
        Self::new()
    }
}

impl Tracker {
    pub fn new() -> Self {
        Self {
            has_prev: false,
            prev_gray: Gray::default(),
            prev_pyr: Pyramid::new(),
            curr_pyr: Pyramid::new(),
            ix2: Vec::new(),
            iy2: Vec::new(),
            ixy: Vec::new(),
            cell_scores: [0.0; MAX_CORNERS],
            cell_coords: [(0.0, 0.0); MAX_CORNERS],
            corners: Vec::with_capacity(MAX_CORNERS),
            matches: Vec::with_capacity(MAX_CORNERS),
            inliers: Vec::with_capacity(MAX_CORNERS),
            best_inliers: Vec::with_capacity(MAX_CORNERS),
            tight_inliers: Vec::with_capacity(MAX_CORNERS),
            errs: Vec::with_capacity(MAX_CORNERS),
            err_scratch: Vec::with_capacity(MAX_CORNERS),
        }
    }

    /// Estimate movement from the previously passed frame to `next`.
    /// Returns `Move::default()` for the first frame, after a cut, or when unreliable.
    pub fn step(&mut self, next: Gray) -> Move {
        if !next.is_valid() {
            self.has_prev = false;
            self.prev_gray = Gray::default();
            self.prev_pyr.count = 0;
            return Move::default();
        }

        if next.width < 2 * CORNER_MARGIN + 4 || next.height < 2 * CORNER_MARGIN + 4 {
            self.prev_gray = next;
            self.prev_pyr.count = 0;
            self.has_prev = false;
            return Move::default();
        }

        if !self.has_prev
            || self.prev_gray.width != next.width
            || self.prev_gray.height != next.height
            || is_cut(&self.prev_gray, &next)
        {
            self.prev_pyr.build(&next);
            self.prev_gray = next;
            self.has_prev = self.prev_pyr.count > 0;
            return Move::default();
        }

        self.curr_pyr.build(&next);
        if self.curr_pyr.count == 0 || self.prev_pyr.count != self.curr_pyr.count {
            std::mem::swap(&mut self.prev_pyr, &mut self.curr_pyr);
            self.prev_gray = next;
            return Move::default();
        }

        let w = next.width;
        let h = next.height;
        self.detect_corners();

        let mv = if self.corners.len() >= MIN_INLIERS {
            self.track_matches(w, h);
            self.fit_similarity(w, h)
        } else {
            Move::default()
        };

        std::mem::swap(&mut self.prev_pyr, &mut self.curr_pyr);
        self.prev_gray = next;
        mv
    }

    fn detect_corners(&mut self) {
        self.corners.clear();
        let l0 = &self.prev_pyr.levels[0];
        let w = l0.width;
        let h = l0.height;
        let n = w * h;
        let d = &l0.data;

        self.ix2.clear();
        self.ix2.resize(n, 0.0);
        self.iy2.clear();
        self.iy2.resize(n, 0.0);
        self.ixy.clear();
        self.ixy.resize(n, 0.0);

        for y in 1..(h - 1) {
            let row_m = (y - 1) * w;
            let row_c = y * w;
            let row_p = (y + 1) * w;
            for x in 1..(w - 1) {
                let idx = row_c + x;
                let gx = 0.5 * (d[idx + 1] - d[idx - 1]);
                let gy = 0.5 * (d[row_p + x] - d[row_m + x]);
                self.ix2[idx] = gx * gx;
                self.iy2[idx] = gy * gy;
                self.ixy[idx] = gx * gy;
            }
        }

        self.cell_scores.fill(0.0);
        self.cell_coords.fill((0.0, 0.0));

        let x_start = CORNER_MARGIN;
        let x_end = w - CORNER_MARGIN;
        let y_start = CORNER_MARGIN;
        let y_end = h - CORNER_MARGIN;
        let span_x = (x_end - x_start).max(1);
        let span_y = (y_end - y_start).max(1);

        let mut max_score = 0.0f32;
        let mut y = y_start;
        while y < y_end {
            let cy = ((y - y_start) * GRID_ROWS / span_y).min(GRID_ROWS - 1);
            let r0 = (y - 1) * w;
            let r1 = y * w;
            let r2 = (y + 1) * w;

            let mut x = x_start;
            while x < x_end {
                let cx = ((x - x_start) * GRID_COLS / span_x).min(GRID_COLS - 1);
                let sxx = self.ix2[r0 + x - 1]
                    + self.ix2[r0 + x]
                    + self.ix2[r0 + x + 1]
                    + self.ix2[r1 + x - 1]
                    + self.ix2[r1 + x]
                    + self.ix2[r1 + x + 1]
                    + self.ix2[r2 + x - 1]
                    + self.ix2[r2 + x]
                    + self.ix2[r2 + x + 1];
                let syy = self.iy2[r0 + x - 1]
                    + self.iy2[r0 + x]
                    + self.iy2[r0 + x + 1]
                    + self.iy2[r1 + x - 1]
                    + self.iy2[r1 + x]
                    + self.iy2[r1 + x + 1]
                    + self.iy2[r2 + x - 1]
                    + self.iy2[r2 + x]
                    + self.iy2[r2 + x + 1];
                let sxy = self.ixy[r0 + x - 1]
                    + self.ixy[r0 + x]
                    + self.ixy[r0 + x + 1]
                    + self.ixy[r1 + x - 1]
                    + self.ixy[r1 + x]
                    + self.ixy[r1 + x + 1]
                    + self.ixy[r2 + x - 1]
                    + self.ixy[r2 + x]
                    + self.ixy[r2 + x + 1];

                let diff = sxx - syy;
                let disc = (diff * diff + 4.0 * sxy * sxy).sqrt();
                let score = 0.5 * (sxx + syy - disc);

                let cell = cy * GRID_COLS + cx;
                if score > self.cell_scores[cell] {
                    self.cell_scores[cell] = score;
                    self.cell_coords[cell] = (x as f32, y as f32);
                }
                if score > max_score {
                    max_score = score;
                }
                x += 2;
            }
            y += 2;
        }

        let min_eigen = (0.008 * max_score).max(8.0);
        if max_score < min_eigen {
            return;
        }

        for cell in 0..MAX_CORNERS {
            if self.cell_scores[cell] >= min_eigen {
                self.corners.push(self.cell_coords[cell]);
            }
        }
    }

    fn track_matches(&mut self, w: usize, h: usize) {
        self.matches.clear();
        let cx = w as f32 * 0.5;
        let cy = h as f32 * 0.5;
        let n_levels = self.prev_pyr.count;

        for &(px, py) in &self.corners {
            let Some((qx, qy)) = lk_pyr(&self.prev_pyr, &self.curr_pyr, n_levels, px, py) else {
                continue;
            };
            let Some((pbx, pby)) = lk_pyr(&self.curr_pyr, &self.prev_pyr, n_levels, qx, qy) else {
                continue;
            };
            let fbx = pbx - px;
            let fby = pby - py;
            if fbx * fbx + fby * fby <= FB_MAX_ERR_SQ {
                self.matches.push(Match {
                    ux: px - cx,
                    uy: py - cy,
                    vx: qx - cx,
                    vy: qy - cy,
                });
            }
        }
    }

    fn fit_similarity(&mut self, w: usize, h: usize) -> Move {
        let m = self.matches.len();
        if m < MIN_INLIERS {
            return Move::default();
        }

        self.inliers.clear();
        self.inliers.resize(m, 0);
        self.best_inliers.clear();
        self.best_inliers.resize(m, 0);
        self.tight_inliers.clear();
        self.tight_inliers.resize(m, 0);
        self.errs.clear();
        self.errs.resize(m, 0.0);

        let mut best_cost = f32::INFINITY;
        let mut best_count = 0usize;
        let mut rng: u64 = 0x9E37_79B9_7F4A_7C15;

        for _ in 0..RANSAC_ITERS {
            let i1 = (splitmix64(&mut rng) as usize) % m;
            let mut i2 = (splitmix64(&mut rng) as usize) % m;
            if i2 == i1 {
                i2 = (i1 + 1) % m;
            }
            let p1 = self.matches[i1];
            let p2 = self.matches[i2];
            let dux = p2.ux - p1.ux;
            let duy = p2.uy - p1.uy;
            let denom = dux * dux + duy * duy;
            if denom < 100.0 {
                continue;
            }
            let dvx = p2.vx - p1.vx;
            let dvy = p2.vy - p1.vy;
            let a = (dux * dvx + duy * dvy) / denom;
            let b = (dux * dvy - duy * dvx) / denom;
            let s2 = a * a + b * b;
            // Reject implausible single-frame scale jumps (>2x) or extreme rotations (>45°).
            if !(0.25..=4.0).contains(&s2) || a <= 0.0 || b.abs() > a {
                continue;
            }
            let tx = p1.vx - (a * p1.ux - b * p1.uy);
            let ty = p1.vy - (b * p1.ux + a * p1.uy);

            let mut cost = 0.0f32;
            let mut count = 0usize;
            for (k, pt) in self.matches.iter().enumerate() {
                let rx = a * pt.ux - b * pt.uy + tx - pt.vx;
                let ry = b * pt.ux + a * pt.uy + ty - pt.vy;
                let e2 = rx * rx + ry * ry;
                if e2 <= RANSAC_THRESH_SQ {
                    cost += e2;
                    count += 1;
                    self.inliers[k] = 1;
                } else {
                    cost += RANSAC_THRESH_SQ;
                    self.inliers[k] = 0;
                }
            }

            if count >= MIN_INLIERS && cost < best_cost {
                best_cost = cost;
                best_count = count;
                self.best_inliers.copy_from_slice(&self.inliers);
            }
        }

        if best_count < MIN_INLIERS {
            return Move::default();
        }

        let Some((mut a, mut b, mut tx, mut ty)) =
            fit_ls_similarity(&self.matches, &self.best_inliers)
        else {
            return Move::default();
        };

        // Second-stage refinement with an adaptive MAD-based tighter threshold
        // to exclude foreground boundary points that barely slipped under 1.5 px.
        self.err_scratch.clear();
        for (k, pt) in self.matches.iter().enumerate() {
            let rx = a * pt.ux - b * pt.uy + tx - pt.vx;
            let ry = b * pt.ux + a * pt.uy + ty - pt.vy;
            let e = (rx * rx + ry * ry).sqrt();
            self.errs[k] = e;
            if self.best_inliers[k] != 0 {
                self.err_scratch.push(e);
            }
        }
        if !self.err_scratch.is_empty() {
            self.err_scratch.sort_unstable_by(f32::total_cmp);
            let med = self.err_scratch[self.err_scratch.len() / 2];
            let tight_thresh = (3.0 * med).clamp(0.4, RANSAC_THRESH);
            let mut tight_count = 0usize;
            for k in 0..m {
                if self.errs[k] <= tight_thresh {
                    self.tight_inliers[k] = 1;
                    tight_count += 1;
                } else {
                    self.tight_inliers[k] = 0;
                }
            }
            let min_keep = MIN_INLIERS.max((best_count * 3) / 5);
            if tight_count >= min_keep
                && let Some(refined) = fit_ls_similarity(&self.matches, &self.tight_inliers)
            {
                a = refined.0;
                b = refined.1;
                tx = refined.2;
                ty = refined.3;
            }
        }

        let scale = (a * a + b * b).sqrt();
        if !scale.is_finite() || scale <= 0.0 || !a.is_finite() || !b.is_finite() {
            return Move::default();
        }
        let x = tx / w as f32;
        let y = ty / h as f32;
        let turn = b.atan2(a).to_degrees();
        let grow = scale.ln();
        if !x.is_finite() || !y.is_finite() || !turn.is_finite() || !grow.is_finite() {
            return Move::default();
        }
        Move { x, y, turn, grow }
    }
}

#[inline]
fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn fit_ls_similarity(matches: &[Match], mask: &[u8]) -> Option<(f32, f32, f32, f32)> {
    let mut count = 0.0f64;
    let mut sum_ux = 0.0f64;
    let mut sum_uy = 0.0f64;
    let mut sum_vx = 0.0f64;
    let mut sum_vy = 0.0f64;
    for (pt, &inlier) in matches.iter().zip(mask.iter()) {
        if inlier != 0 {
            sum_ux += pt.ux as f64;
            sum_uy += pt.uy as f64;
            sum_vx += pt.vx as f64;
            sum_vy += pt.vy as f64;
            count += 1.0;
        }
    }
    if count < MIN_INLIERS as f64 {
        return None;
    }
    let mu_ux = sum_ux / count;
    let mu_uy = sum_uy / count;
    let mu_vx = sum_vx / count;
    let mu_vy = sum_vy / count;

    let mut denom = 0.0f64;
    let mut num_a = 0.0f64;
    let mut num_b = 0.0f64;
    for (pt, &inlier) in matches.iter().zip(mask.iter()) {
        if inlier != 0 {
            let dux = pt.ux as f64 - mu_ux;
            let duy = pt.uy as f64 - mu_uy;
            let dvx = pt.vx as f64 - mu_vx;
            let dvy = pt.vy as f64 - mu_vy;
            denom += dux * dux + duy * duy;
            num_a += dux * dvx + duy * dvy;
            num_b += dux * dvy - duy * dvx;
        }
    }
    // Reject degenerate / tightly clustered inliers where rotation and scale are ill-conditioned.
    if denom / count < 100.0 || !denom.is_finite() {
        return None;
    }
    let a = num_a / denom;
    let b = num_b / denom;
    let tx = mu_vx - (a * mu_ux - b * mu_uy);
    let ty = mu_vy - (b * mu_ux + a * mu_uy);
    let s2 = a * a + b * b;
    if !(0.25..=4.0).contains(&s2) || !tx.is_finite() || !ty.is_finite() {
        return None;
    }
    Some((a as f32, b as f32, tx as f32, ty as f32))
}

/// Inverse-compositional pyramidal Lucas-Kanade tracker (zero heap allocations).
fn lk_pyr(src_pyr: &Pyramid, dst_pyr: &Pyramid, n_levels: usize, px0: f32, py0: f32) -> Option<(f32, f32)> {
    let mut dx = 0.0f32;
    let mut dy = 0.0f32;

    let mut tpl = [0.0f32; MAX_PATCH_PIX];
    let mut gx_buf = [0.0f32; MAX_PATCH_PIX];
    let mut gy_buf = [0.0f32; MAX_PATCH_PIX];
    let mut cur_buf = [0.0f32; MAX_PATCH_PIX];

    for lvl in (0..n_levels).rev() {
        let src = &src_pyr.levels[lvl];
        let dst = &dst_pyr.levels[lvl];
        let scale = 1.0f32 / (1u32 << lvl) as f32;
        let px = px0 * scale;
        let py = py0 * scale;
        let w = src.width;
        let h = src.height;
        let r = if lvl == 0 { WIN_R_FINE } else { WIN_R_COARSE };
        let rf = r as f32;
        let side = 2 * r + 1;
        let count = side * side;
        let inv_count = 1.0 / count as f32;

        let mut qx = px + dx;
        let mut qy = py + dy;

        let strict_src = lvl == 0
            && px >= rf + 1.0
            && py >= rf + 1.0
            && px <= (w - 1) as f32 - rf - 1.0
            && py <= (h - 1) as f32 - rf - 1.0;

        let mut sum_t = 0.0f32;
        let mut sum_gx = 0.0f32;
        let mut sum_gy = 0.0f32;
        let mut idx = 0usize;
        for oy in 0..side {
            let sy = py + (oy as f32 - rf);
            for ox in 0..side {
                let sx = px + (ox as f32 - rf);
                let (val, gx, gy) = if strict_src {
                    let v = sample_bilinear_in_bounds(src, sx, sy);
                    let g_x = 0.5
                        * (sample_bilinear_in_bounds(src, sx + 1.0, sy)
                            - sample_bilinear_in_bounds(src, sx - 1.0, sy));
                    let g_y = 0.5
                        * (sample_bilinear_in_bounds(src, sx, sy + 1.0)
                            - sample_bilinear_in_bounds(src, sx, sy - 1.0));
                    (v, g_x, g_y)
                } else {
                    let v = sample_bilinear_clamped(src, sx, sy);
                    let g_x = 0.5
                        * (sample_bilinear_clamped(src, sx + 1.0, sy)
                            - sample_bilinear_clamped(src, sx - 1.0, sy));
                    let g_y = 0.5
                        * (sample_bilinear_clamped(src, sx, sy + 1.0)
                            - sample_bilinear_clamped(src, sx, sy - 1.0));
                    (v, g_x, g_y)
                };
                tpl[idx] = val;
                gx_buf[idx] = gx;
                gy_buf[idx] = gy;
                sum_t += val;
                sum_gx += gx;
                sum_gy += gy;
                idx += 1;
            }
        }

        let mean_t = sum_t * inv_count;
        let mean_gx = sum_gx * inv_count;
        let mean_gy = sum_gy * inv_count;

        let mut gxx = 0.0f32;
        let mut gyy = 0.0f32;
        let mut gxy = 0.0f32;
        for k in 0..count {
            tpl[k] -= mean_t;
            let gx = gx_buf[k] - mean_gx;
            let gy = gy_buf[k] - mean_gy;
            gx_buf[k] = gx;
            gy_buf[k] = gy;
            gxx += gx * gx;
            gyy += gy * gy;
            gxy += gx * gy;
        }

        let det = gxx * gyy - gxy * gxy;
        let trace = gxx + gyy;
        let min_eig = 0.5 * (trace - ((gxx - gyy) * (gxx - gyy) + 4.0 * gxy * gxy).max(0.0).sqrt());
        if det <= 1e-4 || min_eig < 1.0 {
            if lvl == 0 {
                return None;
            }
            dx *= 2.0;
            dy *= 2.0;
            continue;
        }
        let inv_det = 1.0 / det;

        let max_iters = if lvl == 0 { 15 } else { 10 };
        let eps_sq = if lvl == 0 { 1e-4 } else { 1e-3 };
        let dw_max = (dst.width - 1) as f32;
        let dh_max = (dst.height - 1) as f32;

        for _ in 0..max_iters {
            if lvl == 0 {
                if qx < rf || qy < rf || qx > dw_max - rf || qy > dh_max - rf {
                    return None;
                }
            } else if qx < 0.0 || qy < 0.0 || qx > dw_max || qy > dh_max {
                return None;
            }

            let mut sum_i = 0.0f32;
            let mut k = 0usize;
            if lvl == 0 {
                for oy in 0..side {
                    let iy = qy + (oy as f32 - rf);
                    for ox in 0..side {
                        let ix = qx + (ox as f32 - rf);
                        let v = sample_bilinear_in_bounds(dst, ix, iy);
                        cur_buf[k] = v;
                        sum_i += v;
                        k += 1;
                    }
                }
            } else {
                for oy in 0..side {
                    let iy = qy + (oy as f32 - rf);
                    for ox in 0..side {
                        let ix = qx + (ox as f32 - rf);
                        let v = sample_bilinear_clamped(dst, ix, iy);
                        cur_buf[k] = v;
                        sum_i += v;
                        k += 1;
                    }
                }
            }
            let mean_i = sum_i * inv_count;

            let mut bx = 0.0f32;
            let mut by = 0.0f32;
            for j in 0..count {
                let err = tpl[j] - (cur_buf[j] - mean_i);
                bx += gx_buf[j] * err;
                by += gy_buf[j] * err;
            }

            let sx = (gyy * bx - gxy * by) * inv_det;
            let sy = (gxx * by - gxy * bx) * inv_det;
            let step_sq = sx * sx + sy * sy;
            if !step_sq.is_finite() || step_sq > 36.0 {
                return None;
            }
            qx += sx;
            qy += sy;
            if step_sq < eps_sq {
                break;
            }
        }

        if lvl == 0 {
            if qx < rf || qy < rf || qx > dw_max - rf || qy > dh_max - rf {
                return None;
            }
            return Some((qx, qy));
        }
        dx = (qx - px) * 2.0;
        dy = (qy - py) * 2.0;
    }

    None
}

/// Returns `true` if `a` and `b` appear to belong to different scenes.
pub fn is_cut(a: &Gray, b: &Gray) -> bool {
    let a_ok = a.is_valid();
    let b_ok = b.is_valid();
    if !a_ok && !b_ok {
        return false;
    }
    if a_ok != b_ok || a.width != b.width || a.height != b.height {
        return true;
    }

    let w = a.width;
    let h = a.height;
    let n = w * h;

    // 32-bin intensity histogram L1 distance in [0, 1].
    let mut ha = [0u32; 32];
    let mut hb = [0u32; 32];
    for (&va, &vb) in a.data[..n].iter().zip(b.data[..n].iter()) {
        ha[(va >> 3) as usize] += 1;
        hb[(vb >> 3) as usize] += 1;
    }
    let mut l1 = 0u64;
    for k in 0..32 {
        l1 += ha[k].abs_diff(hb[k]) as u64;
    }
    let hist_l1 = l1 as f64 / (2.0 * n as f64);

    // Downsample both frames into a small 32×18 stack grid.
    const GW: usize = 32;
    const GH: usize = 18;
    let gw = GW.min(w);
    let gh = GH.min(h);
    let mut ga = [0.0f32; GW * GH];
    let mut gb = [0.0f32; GW * GH];

    let mut mean_a = 0.0f64;
    let mut mean_b = 0.0f64;
    for gy in 0..gh {
        let y0 = gy * h / gh;
        let y1 = ((gy + 1) * h / gh).max(y0 + 1).min(h);
        for gx in 0..gw {
            let x0 = gx * w / gw;
            let x1 = ((gx + 1) * w / gw).max(x0 + 1).min(w);
            let mut sa = 0u64;
            let mut sb = 0u64;
            let mut cnt = 0u64;
            for y in y0..y1 {
                let row = y * w;
                for x in x0..x1 {
                    sa += a.data[row + x] as u64;
                    sb += b.data[row + x] as u64;
                    cnt += 1;
                }
            }
            let ma = sa as f64 / cnt as f64;
            let mb = sb as f64 / cnt as f64;
            ga[gy * gw + gx] = ma as f32;
            gb[gy * gw + gx] = mb as f32;
            mean_a += ma;
            mean_b += mb;
        }
    }
    let gcount = (gw * gh) as f64;
    mean_a /= gcount;
    mean_b /= gcount;

    let mut var_a = 0.0f64;
    let mut var_b = 0.0f64;
    for k in 0..(gw * gh) {
        let da = ga[k] as f64 - mean_a;
        let db = gb[k] as f64 - mean_b;
        var_a += da * da;
        var_b += db * db;
    }
    let std_a = (var_a / gcount).sqrt();
    let std_b = (var_b / gcount).sqrt();

    let flat_a = std_a < 3.0;
    let flat_b = std_b < 3.0;
    if flat_a && flat_b {
        return (mean_a - mean_b).abs() > 40.0;
    }
    if flat_a != flat_b {
        return hist_l1 > 0.5 || (std_a - std_b).abs() > 12.0;
    }

    // Shift-tolerant normalized cross-correlation (±2 cells covers ~±20 px at 320×180).
    let max_shift_x = if gw > 6 { 2isize } else { 0 };
    let max_shift_y = if gh > 6 { 2isize } else { 0 };
    let x_lo = max_shift_x as usize;
    let x_hi = gw - max_shift_x as usize;
    let y_lo = max_shift_y as usize;
    let y_hi = gh - max_shift_y as usize;

    let mut max_ncc = -1.0f64;
    for dy in -max_shift_y..=max_shift_y {
        for dx in -max_shift_x..=max_shift_x {
            let mut sum_a = 0.0f64;
            let mut sum_b = 0.0f64;
            let mut cnt = 0.0f64;
            for y in y_lo..y_hi {
                let by = (y as isize + dy) as usize;
                for x in x_lo..x_hi {
                    let bx = (x as isize + dx) as usize;
                    sum_a += ga[y * gw + x] as f64;
                    sum_b += gb[by * gw + bx] as f64;
                    cnt += 1.0;
                }
            }
            if cnt < 1.0 {
                continue;
            }
            let ma = sum_a / cnt;
            let mb = sum_b / cnt;
            let mut num = 0.0f64;
            let mut da2 = 0.0f64;
            let mut db2 = 0.0f64;
            for y in y_lo..y_hi {
                let by = (y as isize + dy) as usize;
                for x in x_lo..x_hi {
                    let bx = (x as isize + dx) as usize;
                    let va = ga[y * gw + x] as f64 - ma;
                    let vb = gb[by * gw + bx] as f64 - mb;
                    num += va * vb;
                    da2 += va * va;
                    db2 += vb * vb;
                }
            }
            let denom = (da2 * db2).sqrt();
            if denom > 1e-6 {
                let ncc = num / denom;
                if ncc > max_ncc {
                    max_ncc = ncc;
                }
            }
        }
    }

    max_ncc < 0.30 || (hist_l1 > 0.60 && max_ncc < 0.55)
}

#[inline]
fn sanitize_f32(v: f32) -> f64 {
    if v.is_finite() { v as f64 } else { 0.0 }
}

#[inline]
fn mirror_index(i: isize, n: usize) -> usize {
    if n <= 1 {
        return 0;
    }
    let period = 2 * (n as isize - 1);
    let mut m = i.rem_euclid(period);
    if m >= n as isize {
        m = period - m;
    }
    m as usize
}

fn gaussian_kernel(sigma: f64, max_radius: usize) -> Vec<f64> {
    let sigma = sigma.max(0.5);
    let radius = ((3.0 * sigma).ceil() as usize).max(1).min(max_radius.max(1));
    let mut k = Vec::with_capacity(radius + 1);
    let inv_2s2 = 0.5 / (sigma * sigma);
    let mut sum = 1.0;
    k.push(1.0);
    for d in 1..=radius {
        let w = (-(d as f64 * d as f64) * inv_2s2).exp();
        k.push(w);
        sum += 2.0 * w;
    }
    let inv_sum = 1.0 / sum;
    for w in &mut k {
        *w *= inv_sum;
    }
    k
}

fn convolve_mirror_f64(src: &[f64], kernel: &[f64], dst: &mut [f64]) {
    let n = src.len();
    let radius = kernel.len().saturating_sub(1);
    for (i, out) in dst.iter_mut().enumerate() {
        let mut acc = src[i] * kernel[0];
        let ii = i as isize;
        for (d, &w) in kernel.iter().enumerate().skip(1) {
            let di = d as isize;
            let l = mirror_index(ii - di, n);
            let r = mirror_index(ii + di, n);
            acc += (src[l] + src[r]) * w;
        }
        let _ = radius;
        *out = acc;
    }
}

/// Exact minimum zoom (>= 1.0) so that applying correction `c` (scale `exp(grow)`,
/// rotate `turn` deg CW, shift `(x*W, y*H)`) and then zooming by `z` leaves no border
/// visible on a 16:9 frame. Returns `f64::INFINITY` if no finite zoom can hide the border.
fn required_zoom_16_9(cx: f64, cy: f64, turn_deg: f64, grow: f64) -> f64 {
    let hw = ASPECT_16_9 * 0.5;
    let hh = 0.5;
    let tx = cx * ASPECT_16_9;
    let ty = cy;
    let theta = turn_deg.to_radians();
    let cs = theta.cos();
    let sn = theta.sin();
    let s = grow.exp();
    if !s.is_finite() || s <= 1e-9 {
        return f64::INFINITY;
    }

    // Check inverse image at z -> infinity (i.e. u = 1/z = 0).
    let bx = (-cs * tx - sn * ty) / s;
    let by = (sn * tx - cs * ty) / s;
    if bx.abs() > hw || by.abs() > hh {
        return f64::INFINITY;
    }

    // For each output corner q = (±hw, ±hh), px(u) = ax*u + bx and py(u) = ay*u + by
    // must remain inside [-hw, hw] × [-hh, hh] for u = 1/z in (0, 1].
    let mut u_max = 1.0f64;
    let corners = [(hw, hh), (-hw, hh), (hw, -hh), (-hw, -hh)];
    for &(qx, qy) in &corners {
        let ax = (cs * qx + sn * qy) / s;
        let ay = (-sn * qx + cs * qy) / s;
        if ax > 1e-12 {
            u_max = u_max.min((hw - bx) / ax);
        } else if ax < -1e-12 {
            u_max = u_max.min((-hw - bx) / ax);
        }
        if ay > 1e-12 {
            u_max = u_max.min((hh - by) / ay);
        } else if ay < -1e-12 {
            u_max = u_max.min((-hh - by) / ay);
        }
    }

    if !u_max.is_finite() || u_max <= 0.0 {
        f64::INFINITY
    } else {
        (1.0 / u_max).max(1.0)
    }
}

fn max_scale_for_zoom(cx: f64, cy: f64, turn_deg: f64, grow: f64, z_max: f64) -> f64 {
    if required_zoom_16_9(cx, cy, turn_deg, grow) <= z_max {
        return 1.0;
    }
    let mut lo = 0.0f64;
    let mut hi = 1.0f64;
    for _ in 0..24 {
        let mid = 0.5 * (lo + hi);
        if required_zoom_16_9(mid * cx, mid * cy, mid * turn_deg, mid * grow) <= z_max {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

#[inline]
fn ceil_to_f32(v: f64) -> f32 {
    let mut f = v as f32;
    if f.is_finite() && (f as f64) < v {
        f = f32::from_bits(f.to_bits() + 1);
    }
    f
}

/// `moves[i]` is the movement from picture `i - 1` to `i`.
/// Returns a per-picture correction and the smallest zoom (>= 1.0) that hides all borders
/// for a 16:9 frame while never exceeding `1.0 + 0.25 * strength`.
pub fn smooth(moves: &[Move], fps: f64, strength: f32) -> (Vec<Move>, f32) {
    let n = moves.len();
    if n == 0 {
        return (Vec::new(), 1.0);
    }
    if n == 1 {
        return (vec![Move::default()], 1.0);
    }

    let strength = if strength.is_finite() {
        strength.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if strength <= 0.0 {
        return (vec![Move::default(); n], 1.0);
    }
    let fps = if fps.is_finite() && fps > 0.0 {
        fps
    } else {
        30.0
    };

    // Cumulative camera path.
    let mut px = Vec::with_capacity(n);
    let mut py = Vec::with_capacity(n);
    let mut pt = Vec::with_capacity(n);
    let mut pg = Vec::with_capacity(n);
    let (mut ax, mut ay, mut at, mut ag) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    for m in moves {
        ax += sanitize_f32(m.x);
        ay += sanitize_f32(m.y);
        at += sanitize_f32(m.turn);
        ag += sanitize_f32(m.grow);
        px.push(ax);
        py.push(ay);
        pt.push(at);
        pg.push(ag);
    }

    // Gaussian smoothing with mirrored endpoints: sigma = 0.15..1.5 s.
    let sigma_sec = 0.15 + (1.5 - 0.15) * strength as f64;
    let kernel = gaussian_kernel(sigma_sec * fps, n * 4);
    let mut sx = vec![0.0f64; n];
    let mut sy = vec![0.0f64; n];
    let mut st = vec![0.0f64; n];
    let mut sg = vec![0.0f64; n];
    convolve_mirror_f64(&px, &kernel, &mut sx);
    convolve_mirror_f64(&py, &kernel, &mut sy);
    convolve_mirror_f64(&pt, &kernel, &mut st);
    convolve_mirror_f64(&pg, &kernel, &mut sg);

    // Raw correction = smoothed path - path.
    let mut cx = vec![0.0f64; n];
    let mut cy = vec![0.0f64; n];
    let mut ct = vec![0.0f64; n];
    let mut cg = vec![0.0f64; n];
    let z_cap_f32 = 1.0 + 0.25 * strength;
    let z_cap_target = (z_cap_f32 as f64 - 1e-6).max(1.0);
    let mut raw_alpha = vec![1.0f64; n];
    let mut need_limit = false;

    for i in 0..n {
        cx[i] = sx[i] - px[i];
        cy[i] = sy[i] - py[i];
        ct[i] = st[i] - pt[i];
        cg[i] = sg[i] - pg[i];
        let a = max_scale_for_zoom(cx[i], cy[i], ct[i], cg[i], z_cap_target);
        raw_alpha[i] = a;
        if a < 1.0 {
            need_limit = true;
        }
    }

    // Smoothly scale down corrections in time where zoom would exceed z_max.
    let mut alpha = raw_alpha.clone();
    if need_limit {
        let env_kernel = gaussian_kernel((0.25 * fps).max(1.0), n * 2);
        let mut tmp = vec![0.0f64; n];
        for _ in 0..2 {
            convolve_mirror_f64(&alpha, &env_kernel, &mut tmp);
            for i in 0..n {
                alpha[i] = tmp[i].min(raw_alpha[i]).clamp(0.0, 1.0);
            }
        }
    }

    let mut out = Vec::with_capacity(n);
    let mut zoom = 1.0f64;
    for i in 0..n {
        let a = alpha[i];
        let mv = Move {
            x: (cx[i] * a) as f32,
            y: (cy[i] * a) as f32,
            turn: (ct[i] * a) as f32,
            grow: (cg[i] * a) as f32,
        };
        let z = required_zoom_16_9(mv.x as f64, mv.y as f64, mv.turn as f64, mv.grow as f64);
        if z.is_finite() && z > zoom {
            zoom = z;
        }
        out.push(mv);
    }

    let zoom_f32 = ceil_to_f32(zoom).max(1.0).min(z_cap_f32);
    (out, zoom_f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hash2(ix: i32, iy: i32, seed: u32) -> f32 {
        let mut h = (ix as u32)
            .wrapping_mul(374_761_393)
            .wrapping_add((iy as u32).wrapping_mul(668_265_263))
            .wrapping_add(seed.wrapping_mul(1_442_695_041));
        h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
        h ^= h >> 16;
        (h as f32) / (u32::MAX as f32)
    }

    fn value_noise(x: f32, y: f32, period: f32, seed: u32) -> f32 {
        let fx = x / period;
        let fy = y / period;
        let ix = fx.floor() as i32;
        let iy = fy.floor() as i32;
        let tx = fx - ix as f32;
        let ty = fy - iy as f32;
        let sx = tx * tx * (3.0 - 2.0 * tx);
        let sy = ty * ty * (3.0 - 2.0 * ty);
        let v00 = hash2(ix, iy, seed);
        let v10 = hash2(ix + 1, iy, seed);
        let v01 = hash2(ix, iy + 1, seed);
        let v11 = hash2(ix + 1, iy + 1, seed);
        let a = v00 + (v10 - v00) * sx;
        let b = v01 + (v11 - v01) * sx;
        a + (b - a) * sy
    }

    fn scene_tex(x: f32, y: f32, seed: u32) -> f32 {
        let n1 = value_noise(x, y, 24.0, seed);
        let n2 = value_noise(x, y, 11.0, seed.wrapping_add(17));
        let n3 = value_noise(x, y, 5.5, seed.wrapping_add(53));
        (25.0 + 205.0 * (0.45 * n1 + 0.35 * n2 + 0.20 * n3)).clamp(0.0, 255.0)
    }

    /// Render a frame whose content has been transformed relative to the base texture by:
    /// shift `(dx, dy)` in px, rotation `turn_deg` clockwise, and scale `scale`.
    fn render_transformed(
        w: usize,
        h: usize,
        seed: u32,
        dx: f32,
        dy: f32,
        turn_deg: f32,
        scale: f32,
    ) -> Gray {
        let cx = w as f32 * 0.5;
        let cy = h as f32 * 0.5;
        let theta = turn_deg.to_radians();
        let cs = theta.cos();
        let sn = theta.sin();
        let inv_s = 1.0 / scale;
        let mut data = Vec::with_capacity(w * h);
        for y in 0..h {
            let vy = y as f32 - cy - dy;
            for x in 0..w {
                let vx = x as f32 - cx - dx;
                let ux = (cs * vx + sn * vy) * inv_s + cx;
                let uy = (-sn * vx + cs * vy) * inv_s + cy;
                data.push(scene_tex(ux, uy, seed).round() as u8);
            }
        }
        Gray {
            width: w,
            height: h,
            data,
        }
    }

    #[test]
    fn tracks_shifts_up_to_12px() {
        let w = 320;
        let h = 180;
        let shifts = [
            (0.0f32, 0.0f32),
            (0.4, -0.3),
            (4.25, 3.75),
            (-8.5, 6.2),
            (12.0, -7.5),
            (-11.8, 10.4),
        ];
        for &(dx, dy) in &shifts {
            let mut tr = Tracker::new();
            let a = render_transformed(w, h, 7, 0.0, 0.0, 0.0, 1.0);
            let b = render_transformed(w, h, 7, dx, dy, 0.0, 1.0);
            assert_eq!(tr.step(a), Move::default());
            let m = tr.step(b);
            let ex = (m.x * w as f32 - dx).abs();
            let ey = (m.y * h as f32 - dy).abs();
            assert!(
                ex < 0.1 && ey < 0.1,
                "shift ({dx}, {dy}): got ({}, {}), err=({ex:.4}, {ey:.4})",
                m.x * w as f32,
                m.y * h as f32
            );
            assert!(m.turn.abs() < 0.05, "turn err: {}", m.turn);
            assert!(m.grow.abs() < 0.002, "grow err: {}", m.grow);
        }
    }

    #[test]
    fn tracks_combined_shift_turn_and_scale() {
        let w = 320;
        let h = 180;
        let dx = 3.6f32;
        let dy = -2.4f32;
        let turn = 1.75f32;
        let scale = 1.03f32;
        let mut tr = Tracker::new();
        let a = render_transformed(w, h, 42, 0.0, 0.0, 0.0, 1.0);
        let b = render_transformed(w, h, 42, dx, dy, turn, scale);
        assert_eq!(tr.step(a), Move::default());
        let m = tr.step(b);
        let ex = (m.x * w as f32 - dx).abs();
        let ey = (m.y * h as f32 - dy).abs();
        let et = (m.turn - turn).abs();
        let eg = (m.grow - scale.ln()).abs();
        assert!(ex < 0.1 && ey < 0.1, "shift err: ({ex:.4}, {ey:.4})");
        assert!(et < 0.05, "turn err: {et:.4} (got {}, want {turn})", m.turn);
        assert!(eg < 0.002, "grow err: {eg:.5}");
    }

    #[test]
    fn ignores_25_percent_moving_foreground_block() {
        let w = 320;
        let h = 180;
        let bg_dx = 3.2f32;
        let bg_dy = -1.8f32;
        let bg_turn = 0.6f32;
        let mut a = render_transformed(w, h, 99, 0.0, 0.0, 0.0, 1.0);
        let mut b = render_transformed(w, h, 99, bg_dx, bg_dy, bg_turn, 1.0);

        // 160×90 block = 14400 px = exactly 25% of 320×180.
        let bw = 160usize;
        let bh = 90usize;
        let bx = 60usize;
        let by = 40usize;
        for y in 0..bh {
            for x in 0..bw {
                let va = scene_tex(x as f32, y as f32, 333).round() as u8;
                a.data[(by + y) * w + (bx + x)] = va;
                let vb = scene_tex(x as f32 - 9.0, y as f32 + 6.0, 333).round() as u8;
                let ty = (by as isize + y as isize) as usize;
                let tx = (bx as isize + x as isize) as usize;
                b.data[ty * w + tx] = vb;
            }
        }

        let mut tr = Tracker::new();
        assert_eq!(tr.step(a), Move::default());
        let m = tr.step(b);
        let ex = (m.x * w as f32 - bg_dx).abs();
        let ey = (m.y * h as f32 - bg_dy).abs();
        let et = (m.turn - bg_turn).abs();
        assert!(ex < 0.1 && ey < 0.1, "shift err: ({ex:.4}, {ey:.4})");
        assert!(et < 0.05, "turn err: {et:.4}");
    }

    #[test]
    fn flat_picture_gives_default() {
        let mut tr = Tracker::new();
        let f1 = Gray {
            width: 320,
            height: 180,
            data: vec![128; 320 * 180],
        };
        let f2 = f1.clone();
        assert_eq!(tr.step(f1), Move::default());
        assert_eq!(tr.step(f2), Move::default());
    }

    #[test]
    fn cut_detection_basic() {
        let a = render_transformed(320, 180, 1, 0.0, 0.0, 0.0, 1.0);
        let a_shift = render_transformed(320, 180, 1, 10.0, -6.0, 0.0, 1.0);
        let b = render_transformed(320, 180, 999, 0.0, 0.0, 0.0, 1.0);
        assert!(!is_cut(&a, &a_shift));
        assert!(is_cut(&a, &b));

        let black = Gray {
            width: 320,
            height: 180,
            data: vec![0; 320 * 180],
        };
        let white = Gray {
            width: 320,
            height: 180,
            data: vec![255; 320 * 180],
        };
        assert!(is_cut(&black, &white));
        assert!(!is_cut(&black, &black));
    }

    #[test]
    fn smooth_calms_jitter_and_respects_borders() {
        let n = 120usize;
        let fps = 30.0;
        let mut path_x = Vec::with_capacity(n);
        let mut rng = 0x1234_5678_9ABC_DEF0u64;
        for i in 0..n {
            // Smooth drift + high-frequency jitter.
            let drift = 0.002 * (i as f32 / 25.0).sin();
            let jitter = ((splitmix64(&mut rng) as f64 / u64::MAX as f64) as f32 - 0.5) * 0.02;
            path_x.push(drift + jitter);
        }
        let mut moves = vec![Move::default(); n];
        for i in 1..n {
            moves[i].x = path_x[i] - path_x[i - 1];
        }

        let strength = 0.8f32;
        let (corr, zoom) = smooth(&moves, fps, strength);
        assert_eq!(corr.len(), n);
        assert!(zoom >= 1.0);
        assert!(zoom <= 1.0 + 0.25 * strength + 1e-6);

        // Check jitter reduction (>= 5x calmer on frame-to-frame deltas).
        let mut raw_energy = 0.0f64;
        let mut stab_energy = 0.0f64;
        let mut stab_x = Vec::with_capacity(n);
        let mut acc = 0.0f32;
        for i in 0..n {
            acc += moves[i].x;
            stab_x.push(acc + corr[i].x);
        }
        for i in 1..n {
            let d_raw = (path_x[i] - path_x[i - 1]) as f64;
            let d_stab = (stab_x[i] - stab_x[i - 1]) as f64;
            raw_energy += d_raw * d_raw;
            stab_energy += d_stab * d_stab;
        }
        let ratio = (raw_energy / stab_energy.max(1e-12)).sqrt();
        assert!(ratio >= 5.0, "expected >= 5x calmer, got {ratio:.2}x");

        // Border rule on all 4 corners of a 16:9 frame.
        let hw = ASPECT_16_9 * 0.5;
        let hh = 0.5;
        let corners = [(hw, hh), (-hw, hh), (hw, -hh), (-hw, -hh)];
        let z = zoom as f64;
        for c in &corr {
            let tx = c.x as f64 * ASPECT_16_9;
            let ty = c.y as f64;
            let th = (c.turn as f64).to_radians();
            let (cs, sn) = (th.cos(), th.sin());
            let s = (c.grow as f64).exp();
            for &(qx, qy) in &corners {
                let dx = qx / z - tx;
                let dy = qy / z - ty;
                let ix = (cs * dx + sn * dy) / s;
                let iy = (-sn * dx + cs * dy) / s;
                assert!(
                    ix.abs() <= hw + 1e-5 && iy.abs() <= hh + 1e-5,
                    "border visible: ({ix}, {iy}) outside ({hw}, {hh}) at zoom {z}"
                );
            }
        }
    }

    #[test]
    fn smooth_caps_extreme_motion_and_handles_odd_inputs() {
        let (empty, z) = smooth(&[], 30.0, 0.5);
        assert!(empty.is_empty());
        assert_eq!(z, 1.0);

        let (one, z) = smooth(&[Move { x: 0.2, ..Default::default() }], 0.0, f32::NAN);
        assert_eq!(one.len(), 1);
        assert_eq!(z, 1.0);

        let mut moves = vec![Move::default(); 60];
        moves[20].x = 0.5;
        moves[20].turn = 25.0;
        let strength = 0.6f32;
        let (corr, zoom) = smooth(&moves, 30.0, strength);
        let z_max = 1.0 + 0.25 * strength;
        assert!(zoom <= z_max + 1e-6, "zoom {zoom} > cap {z_max}");
        for c in &corr {
            let req = required_zoom_16_9(c.x as f64, c.y as f64, c.turn as f64, c.grow as f64);
            assert!(req <= zoom as f64 + 1e-5, "req {req} > zoom {zoom}");
        }
    }
}
