//! 3D colour lookup tables (.cube) and monotone cubic tone curves.

/// A 3D colour table stored with red fastest, then green, then blue.
#[derive(Clone, Debug, PartialEq)]
pub struct Lut {
    pub size: usize,
    pub data: Vec<[f32; 3]>,
}

impl Lut {
    /// Returns an identity table of the given size (clamped to at least 2).
    pub fn plain(size: usize) -> Lut {
        let size = size.clamp(2, 65);
        let max = (size - 1) as f32;
        let mut data = Vec::with_capacity(size * size * size);
        for b in 0..size {
            let bf = b as f32 / max;
            for g in 0..size {
                let gf = g as f32 / max;
                for r in 0..size {
                    data.push([r as f32 / max, gf, bf]);
                }
            }
        }
        Lut { size, data }
    }

    /// Looks up a colour using tetrahedral interpolation. Input is clamped to 0-1.
    pub fn at(&self, c: [f32; 3]) -> [f32; 3] {
        if self.size < 2 {
            return self.data.first().copied().unwrap_or([0.0; 3]);
        }

        let (r0, r1, fr) = split(c[0], self.size);
        let (g0, g1, fg) = split(c[1], self.size);
        let (b0, b1, fb) = split(c[2], self.size);

        let c000 = self.get(r0, g0, b0);
        let c111 = self.get(r1, g1, b1);

        if fr >= fg {
            if fg >= fb {
                mix4(
                    c000, 1.0 - fr,
                    self.get(r1, g0, b0), fr - fg,
                    self.get(r1, g1, b0), fg - fb,
                    c111, fb,
                )
            } else if fr >= fb {
                mix4(
                    c000, 1.0 - fr,
                    self.get(r1, g0, b0), fr - fb,
                    self.get(r1, g0, b1), fb - fg,
                    c111, fg,
                )
            } else {
                mix4(
                    c000, 1.0 - fb,
                    self.get(r0, g0, b1), fb - fr,
                    self.get(r1, g0, b1), fr - fg,
                    c111, fg,
                )
            }
        } else if fr >= fb {
            mix4(
                c000, 1.0 - fg,
                self.get(r0, g1, b0), fg - fr,
                self.get(r1, g1, b0), fr - fb,
                c111, fb,
            )
        } else if fg >= fb {
            mix4(
                c000, 1.0 - fg,
                self.get(r0, g1, b0), fg - fb,
                self.get(r0, g1, b1), fb - fr,
                c111, fr,
            )
        } else {
            mix4(
                c000, 1.0 - fb,
                self.get(r0, g0, b1), fb - fg,
                self.get(r0, g1, b1), fg - fr,
                c111, fr,
            )
        }
    }

    /// Resamples the table to another size (clamped to 2..=65).
    pub fn shrink(&self, size: usize) -> Lut {
        let size = size.clamp(2, 65);
        if self.size == size && self.data.len() == size * size * size {
            return self.clone();
        }
        let max = (size - 1) as f32;
        let mut data = Vec::with_capacity(size * size * size);
        for b in 0..size {
            let bf = b as f32 / max;
            for g in 0..size {
                let gf = g as f32 / max;
                for r in 0..size {
                    data.push(self.at([r as f32 / max, gf, bf]));
                }
            }
        }
        Lut { size, data }
    }

    fn get(&self, r: usize, g: usize, b: usize) -> [f32; 3] {
        let idx = b
            .checked_mul(self.size)
            .and_then(|v| v.checked_add(g))
            .and_then(|v| v.checked_mul(self.size))
            .and_then(|v| v.checked_add(r));
        idx.and_then(|i| self.data.get(i).copied()).unwrap_or([0.0; 3])
    }
}

/// Parses an Adobe/Resolve .cube file into a 3D table with domain 0-1.
pub fn read_cube(text: &str) -> Result<Lut, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);

    let mut size_3d: Option<usize> = None;
    let mut size_1d: Option<usize> = None;
    let mut domain_min = [0.0f32; 3];
    let mut domain_max = [1.0f32; 3];
    let mut rows: Vec<[f32; 3]> = Vec::new();

    for raw_line in text.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }

        // Handle TITLE before stripping inline comments so quotes with '#' are ignored.
        if rows.is_empty() {
            if let Some(first) = trimmed.split_whitespace().next() {
                if first.eq_ignore_ascii_case("TITLE") {
                    continue;
                }
            }
        }

        let line = trimmed.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }

        let parts: Vec<&str> = line.split_whitespace().collect();
        if rows.is_empty() {
            let key = parts[0].to_ascii_uppercase();
            match key.as_str() {
                "LUT_3D_SIZE" => {
                    if size_3d.is_some() || size_1d.is_some() {
                        return Err("LUT size is set more than once.".into());
                    }
                    size_3d = Some(parse_size(&parts, 2, 65, "LUT_3D_SIZE")?);
                    continue;
                }
                "LUT_1D_SIZE" => {
                    if size_3d.is_some() || size_1d.is_some() {
                        return Err("LUT size is set more than once.".into());
                    }
                    size_1d = Some(parse_size(&parts, 2, 65536, "LUT_1D_SIZE")?);
                    continue;
                }
                "DOMAIN_MIN" => {
                    domain_min = parse_triple(&parts[1..], "DOMAIN_MIN")?;
                    continue;
                }
                "DOMAIN_MAX" => {
                    domain_max = parse_triple(&parts[1..], "DOMAIN_MAX")?;
                    continue;
                }
                "LUT_3D_INPUT_RANGE" | "LUT_1D_INPUT_RANGE" => {
                    if parts.len() != 3 {
                        return Err(format!("{key} needs 2 numbers."));
                    }
                    let lo = parse_num(parts[1], &key)?;
                    let hi = parse_num(parts[2], &key)?;
                    domain_min = [lo; 3];
                    domain_max = [hi; 3];
                    continue;
                }
                _ => {
                    if !looks_like_number(parts[0]) {
                        continue;
                    }
                }
            }
        }

        rows.push(parse_triple(&parts, "LUT data")?);
    }

    for c in 0..3 {
        if domain_min[c] >= domain_max[c] {
            return Err("Domain min must be less than domain max.".into());
        }
    }

    match (size_3d, size_1d) {
        (Some(size), None) => {
            let expected = size
                .checked_mul(size)
                .and_then(|v| v.checked_mul(size))
                .ok_or_else(|| "LUT size is too large.".to_string())?;
            if rows.len() != expected {
                return Err(format!("Expected {expected} LUT rows, got {}.", rows.len()));
            }
            let raw = Lut { size, data: rows };
            if domain_min == [0.0; 3] && domain_max == [1.0; 3] {
                return Ok(raw);
            }
            // Resample to at least 33 so clamped domain plateaus are preserved.
            let out_size = size.max(33);
            let max = (out_size - 1) as f32;
            let mut data = Vec::with_capacity(out_size * out_size * out_size);
            for b in 0..out_size {
                let bt = map_domain(b as f32 / max, domain_min[2], domain_max[2]);
                for g in 0..out_size {
                    let gt = map_domain(g as f32 / max, domain_min[1], domain_max[1]);
                    for r in 0..out_size {
                        let rt = map_domain(r as f32 / max, domain_min[0], domain_max[0]);
                        data.push(raw.at([rt, gt, bt]));
                    }
                }
            }
            Ok(Lut {
                size: out_size,
                data,
            })
        }
        (None, Some(size)) => {
            if rows.len() != size {
                return Err(format!("Expected {size} LUT rows, got {}.", rows.len()));
            }
            Ok(resample_1d(&rows, domain_min, domain_max))
        }
        (None, None) => Err("Missing LUT size.".into()),
        (Some(_), Some(_)) => Err("File has both 1D and 3D LUT sizes.".into()),
    }
}

/// Builds a 256-entry tone curve using Fritsch-Carlson monotone cubic interpolation.
pub fn curve(points: &[[f32; 2]]) -> [f32; 256] {
    let mut clean: Vec<[f32; 2]> = points
        .iter()
        .copied()
        .filter(|p| p[0].is_finite() && p[1].is_finite())
        .map(|p| [unit(p[0]), unit(p[1])])
        .collect();

    clean.sort_by(|a, b| a[0].total_cmp(&b[0]));

    // Keep the last point when multiple share the same x.
    let mut pts: Vec<[f32; 2]> = Vec::with_capacity(clean.len() + 2);
    for p in clean {
        if let Some(last) = pts.last_mut() {
            if last[0] == p[0] {
                *last = p;
                continue;
            }
        }
        pts.push(p);
    }

    let mut out = [0.0f32; 256];
    if pts.is_empty() {
        for (i, slot) in out.iter_mut().enumerate() {
            *slot = i as f32 / 255.0;
        }
        return out;
    }

    if pts.len() == 1 {
        let p = pts[0];
        if p[0] > 0.0 {
            pts.insert(0, [0.0, 0.0]);
        }
        if p[0] < 1.0 {
            pts.push([1.0, 1.0]);
        }
    }

    let n = pts.len();
    let xs: Vec<f64> = pts.iter().map(|p| f64::from(p[0])).collect();
    let ys: Vec<f64> = pts.iter().map(|p| f64::from(p[1])).collect();

    let mut h = Vec::with_capacity(n - 1);
    let mut d = Vec::with_capacity(n - 1);
    for k in 0..n - 1 {
        let dx = xs[k + 1] - xs[k];
        h.push(dx);
        d.push((ys[k + 1] - ys[k]) / dx);
    }

    let mut m = vec![0.0f64; n];
    m[0] = d[0];
    m[n - 1] = d[n - 2];
    for i in 1..n - 1 {
        if d[i - 1] == 0.0 || d[i] == 0.0 || (d[i - 1] > 0.0) != (d[i] > 0.0) {
            m[i] = 0.0;
        } else {
            m[i] = 0.5 * (d[i - 1] + d[i]);
        }
    }

    // Clamp tangent lengths so no segment can overshoot.
    for k in 0..n - 1 {
        if d[k] == 0.0 {
            m[k] = 0.0;
            m[k + 1] = 0.0;
        } else {
            let a = m[k] / d[k];
            let b = m[k + 1] / d[k];
            let s = a.hypot(b);
            if !s.is_finite() {
                m[k] = 0.0;
                m[k + 1] = 0.0;
            } else if s > 3.0 {
                let t = 3.0 / s;
                m[k] = t * a * d[k];
                m[k + 1] = t * b * d[k];
            }
        }
    }

    let mut k = 0;
    for (i, slot) in out.iter_mut().enumerate() {
        let x = i as f64 / 255.0;
        let y = if x <= xs[0] {
            ys[0]
        } else if x >= xs[n - 1] {
            ys[n - 1]
        } else {
            while k + 1 < n - 1 && x > xs[k + 1] {
                k += 1;
            }
            let hk = h[k];
            let t = (x - xs[k]) / hk;
            let t2 = t * t;
            let t3 = t2 * t;
            let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
            let h10 = t3 - 2.0 * t2 + t;
            let h01 = -2.0 * t3 + 3.0 * t2;
            let h11 = t3 - t2;
            h00 * ys[k] + h10 * hk * m[k] + h01 * ys[k + 1] + h11 * hk * m[k + 1]
        };
        *slot = unit(y as f32);
    }

    out
}

fn unit(v: f32) -> f32 {
    if v.is_nan() || v <= 0.0 {
        0.0
    } else if v >= 1.0 {
        1.0
    } else {
        v
    }
}

fn split(v: f32, size: usize) -> (usize, usize, f32) {
    let max = (size - 1) as f32;
    let scaled = unit(v) * max;
    let lo = (scaled.floor() as usize).min(size - 2);
    let f = (scaled - lo as f32).clamp(0.0, 1.0);
    (lo, lo + 1, f)
}

#[allow(clippy::too_many_arguments)]
fn mix4(
    a: [f32; 3],
    wa: f32,
    b: [f32; 3],
    wb: f32,
    c: [f32; 3],
    wc: f32,
    d: [f32; 3],
    wd: f32,
) -> [f32; 3] {
    let mut out = [0.0f32; 3];
    for (p, w) in [(a, wa), (b, wb), (c, wc), (d, wd)] {
        // Skip zero weights so 0.0 * inf cannot produce NaN.
        if w > 0.0 {
            out[0] += p[0] * w;
            out[1] += p[1] * w;
            out[2] += p[2] * w;
        }
    }
    out
}

fn map_domain(x: f32, lo: f32, hi: f32) -> f32 {
    let x = f64::from(x);
    let lo = f64::from(lo);
    let hi = f64::from(hi);
    let clamped = x.clamp(lo, hi);
    let t = (clamped - lo) / (hi - lo);
    unit(t as f32)
}

fn resample_1d(rows: &[[f32; 3]], lo: [f32; 3], hi: [f32; 3]) -> Lut {
    let size = 33;
    let max = (size - 1) as f32;
    let mut ramps = [[0.0f32; 33]; 3];
    for c in 0..3 {
        for (i, slot) in ramps[c].iter_mut().enumerate() {
            let t = map_domain(i as f32 / max, lo[c], hi[c]);
            *slot = sample_1d(rows, c, t);
        }
    }
    let mut data = Vec::with_capacity(size * size * size);
    for b in 0..size {
        let bv = ramps[2][b];
        for g in 0..size {
            let gv = ramps[1][g];
            for r in 0..size {
                data.push([ramps[0][r], gv, bv]);
            }
        }
    }
    Lut { size, data }
}

fn sample_1d(rows: &[[f32; 3]], c: usize, t: f32) -> f32 {
    let last = rows.len() - 1;
    let pos = f64::from(unit(t)) * (last as f64);
    let lo = (pos.floor() as usize).min(last.saturating_sub(1));
    let hi = (lo + 1).min(last);
    let f = (pos - lo as f64).clamp(0.0, 1.0);
    let a = f64::from(rows[lo][c]);
    let b = f64::from(rows[hi][c]);
    (a + (b - a) * f) as f32
}

fn parse_size(parts: &[&str], min: usize, max: usize, label: &str) -> Result<usize, String> {
    if parts.len() != 2 {
        return Err(format!("{label} needs one number."));
    }
    let n: usize = parts[1]
        .parse()
        .map_err(|_| format!("{label} must be a whole number."))?;
    if !(min..=max).contains(&n) {
        return Err(format!("{label} must be between {min} and {max}."));
    }
    Ok(n)
}

fn parse_num(s: &str, ctx: &str) -> Result<f32, String> {
    let v: f32 = s.parse().map_err(|_| format!("Invalid number in {ctx}."))?;
    if !v.is_finite() {
        return Err(format!("Non-finite number in {ctx}."));
    }
    Ok(v)
}

fn parse_triple(parts: &[&str], ctx: &str) -> Result<[f32; 3], String> {
    if parts.len() != 3 {
        return Err(format!("Expected 3 numbers in {ctx}."));
    }
    Ok([
        parse_num(parts[0], ctx)?,
        parse_num(parts[1], ctx)?,
        parse_num(parts[2], ctx)?,
    ])
}

fn looks_like_number(s: &str) -> bool {
    matches!(
        s.as_bytes().first().copied(),
        Some(b'0'..=b'9' | b'-' | b'+' | b'.')
    ) || s.eq_ignore_ascii_case("nan")
        || s.eq_ignore_ascii_case("inf")
        || s.eq_ignore_ascii_case("infinity")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f32, b: f32, eps: f32) {
        assert!((a - b).abs() <= eps, "expected {b}, got {a} (eps {eps})");
    }

    fn approx3(a: [f32; 3], b: [f32; 3], eps: f32) {
        for i in 0..3 {
            assert!(
                (a[i] - b[i]).abs() <= eps,
                "channel {i}: expected {}, got {} (eps {eps})",
                b[i],
                a[i]
            );
        }
    }

    #[test]
    fn plain_is_identity() {
        for size in [2, 5, 17] {
            let lut = Lut::plain(size);
            assert_eq!(lut.size, size);
            assert_eq!(lut.data.len(), size * size * size);
            let max = (size - 1) as f32;
            for b in 0..size {
                for g in 0..size {
                    for r in 0..size {
                        let c = [r as f32 / max, g as f32 / max, b as f32 / max];
                        approx3(lut.at(c), c, 1e-6);
                    }
                }
            }
            for c in [
                [0.13, 0.47, 0.89],
                [0.91, 0.22, 0.55],
                [0.33, 0.66, 0.11],
                [0.5, 0.5, 0.5],
            ] {
                approx3(lut.at(c), c, 1e-5);
            }
        }
        assert_eq!(Lut::plain(0).size, 2);
        assert_eq!(Lut::plain(1).size, 2);
        approx3(Lut::plain(0).at([0.2, 0.4, 0.6]), [0.2, 0.4, 0.6], 1e-6);
    }

    #[test]
    fn at_clamps_and_never_panics() {
        let lut = Lut::plain(4);
        approx3(lut.at([-1.0, 2.0, f32::NAN]), [0.0, 1.0, 0.0], 1e-6);
        approx3(
            lut.at([f32::NEG_INFINITY, f32::INFINITY, -0.0]),
            [0.0, 1.0, 0.0],
            1e-6,
        );

        let empty = Lut {
            size: 0,
            data: vec![],
        };
        approx3(empty.at([0.5, 0.5, 0.5]), [0.0, 0.0, 0.0], 0.0);

        let single = Lut {
            size: 1,
            data: vec![[0.2, 0.3, 0.4]],
        };
        approx3(single.at([0.9, 0.1, f32::NAN]), [0.2, 0.3, 0.4], 0.0);

        let broken = Lut {
            size: usize::MAX,
            data: vec![],
        };
        approx3(broken.at([0.5, 0.5, 0.5]), [0.0, 0.0, 0.0], 0.0);

        // Zero weights skip inf corners so exact finite corners stay finite.
        let mut inf_lut = Lut::plain(2);
        inf_lut.data[7] = [f32::INFINITY; 3];
        approx3(inf_lut.at([0.0, 0.0, 0.0]), [0.0, 0.0, 0.0], 0.0);
        approx3(inf_lut.at([1.0, 0.0, 0.0]), [1.0, 0.0, 0.0], 0.0);
    }

    #[test]
    fn tetrahedral_corners_and_interior() {
        let data = vec![
            [0.0, 0.0, 0.0], // (0,0,0)
            [1.0, 0.1, 0.2], // (1,0,0)
            [0.1, 1.0, 0.3], // (0,1,0)
            [0.8, 0.9, 0.1], // (1,1,0)
            [0.2, 0.3, 1.0], // (0,0,1)
            [0.9, 0.2, 0.8], // (1,0,1)
            [0.3, 0.8, 0.9], // (0,1,1)
            [1.2, 1.1, 1.3], // (1,1,1)
        ];
        let lut = Lut { size: 2, data: data.clone() };

        for b in 0..2 {
            for g in 0..2 {
                for r in 0..2 {
                    let idx = (b * 2 + g) * 2 + r;
                    approx3(lut.at([r as f32, g as f32, b as f32]), data[idx], 1e-6);
                }
            }
        }

        // One point in each of the six tetrahedra.
        let cases = [
            ([0.9, 0.5, 0.2], 0, 1, 3, 7, [0.1, 0.4, 0.3, 0.2]),
            ([0.9, 0.2, 0.5], 0, 1, 5, 7, [0.1, 0.4, 0.3, 0.2]),
            ([0.5, 0.2, 0.9], 0, 4, 5, 7, [0.1, 0.4, 0.3, 0.2]),
            ([0.5, 0.9, 0.2], 0, 2, 3, 7, [0.1, 0.4, 0.3, 0.2]),
            ([0.2, 0.9, 0.5], 0, 2, 6, 7, [0.1, 0.4, 0.3, 0.2]),
            ([0.2, 0.5, 0.9], 0, 4, 6, 7, [0.1, 0.4, 0.3, 0.2]),
        ];
        for (c, i0, i1, i2, i3, w) in cases {
            let mut want = [0.0f32; 3];
            for ch in 0..3 {
                want[ch] = w[0] * data[i0][ch]
                    + w[1] * data[i1][ch]
                    + w[2] * data[i2][ch]
                    + w[3] * data[i3][ch];
            }
            approx3(lut.at(c), want, 1e-6);
        }
    }

    #[test]
    fn shrink_resamples_and_clamps_size() {
        let size = 17;
        let max = (size - 1) as f32;
        let mut data = Vec::with_capacity(size * size * size);
        for b in 0..size {
            let bf = b as f32 / max;
            for g in 0..size {
                let gf = g as f32 / max;
                for r in 0..size {
                    let rf = r as f32 / max;
                    data.push([rf * rf, gf, 1.0 - bf]);
                }
            }
        }
        let lut = Lut { size, data };
        let small = lut.shrink(9);
        assert_eq!(small.size, 9);
        for c in [[0.0, 0.0, 0.0], [0.25, 0.5, 0.75], [1.0, 1.0, 1.0]] {
            approx3(small.at(c), lut.at(c), 1e-5);
        }
        assert_eq!(small.shrink(9), small);
        assert_eq!(small.shrink(0).size, 2);
        assert_eq!(small.shrink(1).size, 2);
        assert_eq!(small.shrink(100).size, 65);
    }

    #[test]
    fn read_cube_3d_formatting_and_out_of_range() {
        let text = "\u{feff}# leading comment\r\n\
            TITLE \"Sample # Title\"\r\n\
            UNKNOWN_KEY foo bar\r\n\
            LUT_3D_SIZE\t2 # size comment\r\n\
            \r\n\
            -0.2\t0.0\t0.0\r\n\
            1.3 0.0 0.0 # inline\r\n\
            0.0 1.0 0.0\r\n\
            1.0 1.0 0.0\r\n\
            0.0 0.0 1.0\r\n\
            1.0 0.0 1.0\r\n\
            0.0 1.0 1.0\r\n\
            1.0 1.0 1.5";
        let lut = read_cube(text).expect("valid cube");
        assert_eq!(lut.size, 2);
        approx3(lut.at([0.0, 0.0, 0.0]), [-0.2, 0.0, 0.0], 1e-6);
        approx3(lut.at([1.0, 0.0, 0.0]), [1.3, 0.0, 0.0], 1e-6);
        approx3(lut.at([0.0, 1.0, 0.0]), [0.0, 1.0, 0.0], 1e-6);
        approx3(lut.at([0.0, 0.0, 1.0]), [0.0, 0.0, 1.0], 1e-6);
        approx3(lut.at([1.0, 1.0, 1.0]), [1.0, 1.0, 1.5], 1e-6);
    }

    #[test]
    fn read_cube_3d_domain_and_input_range() {
        let text = "\
            LUT_3D_SIZE 2
            DOMAIN_MIN -0.5 0.2 0.0
            DOMAIN_MAX 1.5 0.8 1.0
            -0.5 0.2 0.0
             1.5 0.2 0.0
            -0.5 0.8 0.0
             1.5 0.8 0.0
            -0.5 0.2 1.0
             1.5 0.2 1.0
            -0.5 0.8 1.0
             1.5 0.8 1.0";
        let lut = read_cube(text).expect("valid cube");
        assert_eq!(lut.size, 33);
        approx3(lut.at([0.25, 0.5, 0.75]), [0.25, 0.5, 0.75], 1e-5);
        approx3(lut.at([0.0, 0.1, 0.0]), [0.0, 0.2, 0.0], 1e-5);
        approx3(lut.at([1.0, 0.9, 1.0]), [1.0, 0.8, 1.0], 1e-5);

        let range_text = "\
            LUT_3D_SIZE 2
            LUT_3D_INPUT_RANGE -1.0 2.0
            -1.0 -1.0 -1.0
             2.0 -1.0 -1.0
            -1.0  2.0 -1.0
             2.0  2.0 -1.0
            -1.0 -1.0  2.0
             2.0 -1.0  2.0
            -1.0  2.0  2.0
             2.0  2.0  2.0";
        let lut = read_cube(range_text).expect("valid range cube");
        for c in [[0.0, 0.0, 0.0], [0.2, 0.5, 0.8], [1.0, 1.0, 1.0]] {
            approx3(lut.at(c), c, 1e-5);
        }
    }

    #[test]
    fn read_cube_1d_and_domain() {
        let text = "\
            LUT_1D_SIZE 3
            LUT_1D_INPUT_RANGE 0.2 0.8
            0.0 0.1 1.0
            0.5 0.5 0.5
            1.0 0.9 0.0";
        let lut = read_cube(text).expect("valid 1d cube");
        assert_eq!(lut.size, 33);
        approx3(lut.at([0.0, 0.1, 0.0]), [0.0, 0.1, 1.0], 1e-5);
        approx3(lut.at([0.5, 0.5, 0.5]), [0.5, 0.5, 0.5], 1e-5);
        approx3(lut.at([1.0, 0.9, 1.0]), [1.0, 0.9, 0.0], 1e-5);

        // Max allowed 1D LUT size (65536).
        let mut big = String::with_capacity(65536 * 24);
        big.push_str("LUT_1D_SIZE 65536\n");
        for i in 0..65536 {
            let v = i as f32 / 65535.0;
            big.push_str(&format!("{v} {v} {v}\n"));
        }
        let big_lut = read_cube(&big).expect("valid 65536 1d cube");
        assert_eq!(big_lut.size, 33);
        approx3(big_lut.at([0.25, 0.5, 0.75]), [0.25, 0.5, 0.75], 1e-5);
    }

    #[test]
    fn read_cube_errors() {
        let bad_cases = [
            "",
            "\u{feff}# only comment\n",
            "0.0 0.0 0.0\n",
            "LUT_3D_SIZE 1\n0 0 0\n",
            "LUT_3D_SIZE 66\n",
            "LUT_3D_SIZE abc\n",
            "LUT_3D_SIZE 2 3\n",
            "LUT_1D_SIZE 1\n0 0 0\n",
            "LUT_1D_SIZE 65537\n",
            "LUT_3D_SIZE 2\nLUT_1D_SIZE 2\n0 0 0\n1 1 1\n",
            "LUT_3D_SIZE 2\nLUT_3D_SIZE 2\n",
            "LUT_3D_SIZE 2\n0 0 0\n1 1 1\n",
            "LUT_3D_SIZE 2\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n",
            "LUT_3D_SIZE 2\n0 0 0\n0 bad 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n",
            "LUT_3D_SIZE 2\nbad 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n",
            "LUT_3D_SIZE 2\n0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n",
            "LUT_3D_SIZE 2\n0 0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n",
            "LUT_3D_SIZE 2\nNaN 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n",
            "LUT_3D_SIZE 2\ninf 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n",
            "LUT_3D_SIZE 2\nDOMAIN_MIN 0 0\n",
            "LUT_3D_SIZE 2\nDOMAIN_MIN 1 0 0\nDOMAIN_MAX 0 1 1\n",
            "LUT_3D_SIZE 2\nDOMAIN_MIN NaN 0 0\n",
            "LUT_3D_SIZE 2\nLUT_3D_INPUT_RANGE 1.0\n",
            "LUT_3D_SIZE 2\nLUT_3D_INPUT_RANGE 1.0 1.0\n",
        ];
        for case in bad_cases {
            let err = read_cube(case).expect_err(&format!("expected error for: {case:?}"));
            assert!(!err.is_empty());
        }
    }

    #[test]
    fn curve_identity_and_single_point() {
        let id = curve(&[]);
        for (i, &y) in id.iter().enumerate() {
            approx(y, i as f32 / 255.0, 1e-6);
        }

        let one = curve(&[[0.5, 0.8]]);
        approx(one[0], 0.0, 1e-6);
        approx(one[255], 1.0, 1e-6);
        assert!(one[127] > 0.78 && one[128] > 0.79);
        for w in one.windows(2) {
            assert!(w[0] <= w[1] + 1e-6);
        }

        let at_zero = curve(&[[0.0, 0.4]]);
        approx(at_zero[0], 0.4, 1e-6);
        approx(at_zero[255], 1.0, 1e-6);

        let at_one = curve(&[[1.0, 0.6]]);
        approx(at_one[0], 0.0, 1e-6);
        approx(at_one[255], 0.6, 1e-6);
    }

    #[test]
    fn curve_nodes_order_duplicates_and_flat_ends() {
        let ordered = curve(&[[0.2, 0.3], [0.6, 0.7], [0.8, 0.9]]);
        let shuffled = curve(&[[0.8, 0.9], [0.2, 0.1], [0.2, 0.3], [0.6, 0.7]]);
        for i in 0..256 {
            approx(ordered[i], shuffled[i], 1e-6);
        }

        // Flat before first point (0.2) and after last point (0.8).
        for i in 0..=51 {
            approx(ordered[i], 0.3, 1e-6);
        }
        for i in 204..=255 {
            approx(ordered[i], 0.9, 1e-6);
        }

        // Exact values at grid-aligned nodes.
        let pts = [
            [0.0, 0.1],
            [51.0 / 255.0, 0.4],
            [153.0 / 255.0, 0.75],
            [1.0, 0.9],
        ];
        let c = curve(&pts);
        approx(c[0], 0.1, 1e-6);
        approx(c[51], 0.4, 1e-5);
        approx(c[153], 0.75, 1e-5);
        approx(c[255], 0.9, 1e-6);

        // -0.0 and +0.0 count as duplicates; last one wins.
        let neg_zero = curve(&[[-0.0, 0.1], [0.0, 0.5], [1.0, 1.0]]);
        approx(neg_zero[0], 0.5, 1e-6);
    }

    #[test]
    fn curve_monotone_and_no_overshoot() {
        let step_up = curve(&[[0.0, 0.0], [0.4, 0.0], [0.5, 1.0], [1.0, 1.0]]);
        for (i, &y) in step_up.iter().enumerate() {
            assert!((0.0..=1.0).contains(&y));
            if i <= 102 {
                approx(y, 0.0, 1e-6);
            }
            if i >= 128 {
                approx(y, 1.0, 1e-6);
            }
        }
        for w in step_up.windows(2) {
            assert!(w[0] <= w[1], "not monotone increasing: {} > {}", w[0], w[1]);
        }

        let step_down = curve(&[[0.0, 1.0], [0.3, 0.9], [0.4, 0.1], [1.0, 0.0]]);
        for w in step_down.windows(2) {
            assert!(w[0] >= w[1], "not monotone decreasing: {} < {}", w[0], w[1]);
        }

        let bell = curve(&[[0.0, 0.1], [0.5, 0.8], [1.0, 0.2]]);
        for &y in &bell {
            assert!((0.1..=0.8).contains(&y), "overshoot: {y}");
        }
    }

    #[test]
    fn curve_ignores_nan_and_inf() {
        let id = curve(&[]);
        let only_bad = curve(&[
            [f32::NAN, 0.5],
            [0.5, f32::NAN],
            [f32::INFINITY, 0.0],
            [0.0, f32::NEG_INFINITY],
        ]);
        assert_eq!(only_bad, id);

        let clean = curve(&[[0.2, 0.3], [0.8, 0.7]]);
        let dirty = curve(&[
            [f32::NAN, f32::NAN],
            [0.2, 0.3],
            [0.2, f32::NAN],
            [f32::INFINITY, 0.5],
            [0.8, 0.7],
        ]);
        assert_eq!(dirty, clean);
    }
}
