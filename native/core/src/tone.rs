//! Curves, single colours and colour tables of a clip, all put into one table for the graphics card.
use crate::lut::{Lut, curve};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Table { pub path: String, pub strength: f32 }

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tone {
    /// All colours together, red, green, blue: points from 0 to 1. Empty means unchanged.
    #[serde(skip_serializing_if = "bare")] pub curves: [Vec<[f32; 2]>; 4],
    /// Hue, saturation and lightness, -1 to 1, for each of `BANDS`
    #[serde(skip_serializing_if = "still")] pub bands: [[f32; 3]; 8],
    /// A .cube file
    #[serde(skip_serializing_if = "Option::is_none")] pub table: Option<Table>,
}
fn bare(c: &[Vec<[f32; 2]>; 4]) -> bool { c.iter().all(Vec::is_empty) }
fn still(b: &[[f32; 3]; 8]) -> bool { b.iter().flatten().all(|v| *v == 0.0) }

/// Names and hues in degrees
pub const BANDS: [(&str, f32); 8] = [("Red", 0.0), ("Orange", 30.0), ("Yellow", 58.0), ("Green", 120.0), ("Turquoise", 178.0), ("Blue", 225.0), ("Purple", 272.0), ("Pink", 322.0)];
pub const SIZE: usize = 33;

impl Tone {
    pub fn changes(&self) -> bool { !bare(&self.curves) || !still(&self.bands) || self.table.as_ref().is_some_and(|t| t.strength > 0.0) }
    pub fn repair(&mut self) {
        for c in &mut self.curves { c.retain(|p| p[0].is_finite() && p[1].is_finite()); c.truncate(32); for p in c.iter_mut() { *p = p.map(|v| v.clamp(0.0, 1.0)); } }
        for v in self.bands.iter_mut().flatten() { *v = if v.is_finite() { v.clamp(-1.0, 1.0) } else { 0.0 }; }
        if let Some(t) = &mut self.table { t.strength = if t.strength.is_finite() { t.strength.clamp(0.0, 1.0) } else { 1.0 }; }
    }
    /// `file`: what the .cube file holds, when it could be read
    pub fn bake(&self, file: Option<&Lut>) -> Lut {
        let curves = self.curves.each_ref().map(|c| (!c.is_empty()).then(|| curve(c)));
        let through = |c: &Option<[f32; 256]>, v: f32| match c { None => v, Some(c) => { let x = v.clamp(0.0, 1.0) * 255.0; let n = (x as usize).min(254); c[n] + (c[n + 1] - c[n]) * (x - n as f32) } };
        let bands = !still(&self.bands);
        let mut l = Lut::plain(SIZE);
        for c in &mut l.data {
            if bands { *c = self.hues(*c); }
            for n in 0..3 { c[n] = through(&curves[0], through(&curves[n + 1], c[n])); }
            if let (Some(t), Some(f)) = (&self.table, file) { let to = f.at(*c); for n in 0..3 { c[n] += (to[n] - c[n]) * t.strength; } }
            *c = c.map(|v| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 });
        }
        l
    }
    fn hues(&self, c: [f32; 3]) -> [f32; 3] {
        let (hi, lo) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
        let d = hi - lo;
        if d < 1e-5 { return c; }
        let h = 60.0 * if hi == c[0] { ((c[1] - c[2]) / d).rem_euclid(6.0) } else if hi == c[1] { (c[2] - c[0]) / d + 2.0 } else { (c[0] - c[1]) / d + 4.0 };
        // Between two bands: a soft mix of both
        let n = (0..8).rev().find(|n| h >= BANDS[*n].1).unwrap_or(7);
        let m = (n + 1) % 8;
        let wide = (BANDS[m].1 - BANDS[n].1).rem_euclid(360.0);
        let k = ((h - BANDS[n].1) / wide).clamp(0.0, 1.0);
        let k = k * k * (3.0 - 2.0 * k);
        let v: [f32; 3] = std::array::from_fn(|i| self.bands[n][i] * (1.0 - k) + self.bands[m][i] * k);
        // Grey has no colour to change
        let s = d / hi.max(1e-5);
        let much = (s * 4.0).min(1.0);
        let h = (h + v[0] * 40.0 * much).rem_euclid(360.0) / 60.0;
        let light = 0.5 * (hi + lo) * (1.0 + v[2] * 0.6 * much);
        let d = (d * (1.0 + v[1])).max(0.0).min(2.0 * light.min(1.0 - light).max(0.0));
        let x = d * (1.0 - (h % 2.0 - 1.0).abs());
        let rgb = match h as u32 { 0 => [d, x, 0.0], 1 => [x, d, 0.0], 2 => [0.0, d, x], 3 => [0.0, x, d], 4 => [x, 0.0, d], _ => [d, 0.0, x] };
        rgb.map(|v| v + light - d / 2.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn near(a: [f32; 3], b: [f32; 3], e: f32) { assert!((0..3).all(|n| (a[n] - b[n]).abs() < e), "{a:?} is not {b:?}"); }
    #[test] fn nothing_changes_nothing() {
        let t = Tone::default();
        assert!(!t.changes());
        let l = t.bake(None);
        for c in [[0.2, 0.5, 0.9], [1.0, 0.0, 0.3], [0.5, 0.5, 0.5]] { near(l.at(c), c, 1e-4); }
        assert_eq!(serde_json::to_string(&t).unwrap(), "{}");
    }
    #[test] fn one_colour_only() {
        let mut t = Tone::default();
        t.bands[5] = [0.0, -1.0, 0.0];
        // Blue becomes grey, red and grey stay
        let c = t.hues([0.1, 0.3, 0.9]);
        assert!(c[2] - c[0] < 0.25, "{c:?}");
        near(t.hues([0.8, 0.1, 0.1]), [0.8, 0.1, 0.1], 1e-3);
        near(t.hues([0.4, 0.4, 0.4]), [0.4, 0.4, 0.4], 1e-6);
        // Nothing jumps between neighbouring hues
        t.bands = std::array::from_fn(|n| if n % 2 == 0 { [1.0, 1.0, 1.0] } else { [-1.0, -1.0, -1.0] });
        let mut last: Option<[f32; 3]> = None;
        for n in 0..=3600 {
            let h = n as f32 / 600.0; let x = 1.0 - (h % 2.0 - 1.0).abs();
            let c = match (h as u32).min(5) { 0 => [1.0, x, 0.0], 1 => [x, 1.0, 0.0], 2 => [0.0, 1.0, x], 3 => [0.0, x, 1.0], 4 => [x, 0.0, 1.0], _ => [1.0, 0.0, x] }.map(|v| 0.2 + 0.6 * v);
            let c = t.hues(c);
            if let Some(l) = last { near(l, c, 0.03); }
            last = Some(c);
        }
    }
    #[test] fn curves_and_table() {
        let mut t = Tone { curves: [vec![[0.0, 0.0], [0.5, 0.7], [1.0, 1.0]], vec![], vec![], vec![[0.0, 1.0], [1.0, 0.0]]], ..Tone::default() };
        let c = t.bake(None).at([0.5, 0.5, 1.0]);
        assert!((c[0] - 0.7).abs() < 0.01 && c[2] < 0.01, "{c:?}");
        let mut f = Lut::plain(2);
        for c in &mut f.data { *c = c.map(|v| 1.0 - v); }
        t = Tone { table: Some(Table { path: "x".into(), strength: 0.5 }), ..Tone::default() };
        near(t.bake(Some(&f)).at([0.0, 0.5, 1.0]), [0.5, 0.5, 0.5], 1e-3);
        t.bands[0][0] = f32::NAN; t.curves[1] = vec![[f32::NAN, 0.0], [2.0, -1.0]];
        t.repair();
        assert_eq!((t.bands[0][0], t.curves[1].clone()), (0.0, vec![[1.0, 0.0]]));
    }
}
