//! Keeps what matters in sight when a wide picture has to fill a tall one, or the other way round.

/// The middle of a map of importance, 0-1, and the share it fills
pub fn middle(w: usize, h: usize, map: &[u8]) -> (f32, f32, f32) {
    let (mut sx, mut sy, mut n) = (0f64, 0f64, 0f64);
    for y in 0..h { for x in 0..w { let v = map[y * w + x]; if v > 100 { let v = v as f64 / 255.0; sx += v * (x as f64 + 0.5); sy += v * (y as f64 + 0.5); n += v; } } }
    if n < 1.0 { return (0.5, 0.5, 0.0); }
    ((sx / n / w as f64) as f32, (sy / n / h as f64) as f32, (n / (w * h) as f64) as f32)
}
/// Without people: where the picture has the most detail, pulled a little to the middle
pub fn detail(w: usize, h: usize, gray: &[u8]) -> (f32, f32) {
    let (mut sx, mut sy, mut n) = (0f64, 0f64, 1e-9f64);
    for y in 1..h { for x in 1..w {
        let v = gray[y * w + x] as f64;
        let e = ((v - gray[y * w + x - 1] as f64).abs() + (v - gray[(y - 1) * w + x] as f64).abs() - 12.0).max(0.0);
        sx += e * x as f64; sy += e * y as f64; n += e;
    } }
    if n < 1.0 { return (0.5, 0.5); }
    let k = |v: f64| (0.5 + (v - 0.5) * 0.8) as f32;
    (k(sx / n / w as f64), k(sy / n / h as f64))
}
/// One look at the picture: second, wished middle 0-1, and whether a new scene starts here
#[derive(Clone, Copy, Debug)]
pub struct Look { pub at: f64, pub middle: f32, pub cut: bool }

/// The way of the camera. `window`: the visible share of the picture (0-1). Gives (second, middle, jump).
/// Small movements are left alone, larger ones are followed softly, and at a cut the picture jumps.
pub fn path(looks: &[Look], window: f32) -> Vec<(f64, f32, bool)> {
    let window = window.clamp(0.05, 1.0);
    let (low, high) = (window / 2.0, 1.0 - window / 2.0);
    let mut out: Vec<(f64, f32, bool)> = vec![];
    let mut from = 0;
    while from < looks.len() {
        let to = (from + 1..looks.len()).find(|i| looks[*i].cut).unwrap_or(looks.len());
        let part = &looks[from..to];
        // Single wrong looks go away
        let clean: Vec<f32> = (0..part.len()).map(|i| { let mut v: Vec<f32> = part[i.saturating_sub(2)..(i + 3).min(part.len())].iter().map(|l| l.middle).collect(); v.sort_by(f32::total_cmp); v[v.len() / 2].clamp(low, high.max(low)) }).collect();
        // The camera rests until the subject leaves the middle part
        let dead = window * 0.14;
        let mut now = { let mut v = clean[..clean.len().min(6)].to_vec(); v.sort_by(f32::total_cmp); v[v.len() / 2] };
        let rest: Vec<f32> = clean.iter().map(|v| { if v - now > dead { now = v - dead; } else if now - v > dead { now = v + dead; } now }).collect();
        // Soft: a bell of about 0.6 seconds
        let soft: Vec<f32> = (0..part.len()).map(|i| { let (mut s, mut n) = (0f64, 0f64); for (l, v) in part.iter().zip(&rest) { let d = (l.at - part[i].at) / 0.6; if d.abs() < 3.0 { let k = (-0.5 * d * d).exp(); s += k * *v as f64; n += k; } } (s / n) as f32 }).collect();
        let pts: Vec<(f64, f32)> = part.iter().zip(&soft).map(|(l, v)| (l.at, *v)).collect();
        let mut keep = vec![false; pts.len()];
        keep[0] = true;
        *keep.last_mut().unwrap() = true;
        thin(&pts, 0, pts.len() - 1, window * 0.008, &mut keep);
        let still = soft.iter().all(|v| (v - soft[0]).abs() < window * 0.008);
        for (i, p) in pts.iter().enumerate() { if keep[i] && (i == 0 || !still) { out.push((p.0, p.1, i == 0 && from > 0)); } }
        from = to;
    }
    out
}
fn thin(p: &[(f64, f32)], a: usize, b: usize, near: f32, keep: &mut [bool]) {
    let mut open = vec![(a, b)];
    while let Some((a, b)) = open.pop() {
        if b <= a + 1 { continue; }
        let line = |i: usize| { let k = (p[i].0 - p[a].0) / (p[b].0 - p[a].0).max(1e-9); p[a].1 + (p[b].1 - p[a].1) * k as f32 };
        let (i, d) = (a + 1..b).map(|i| (i, (p[i].1 - line(i)).abs())).max_by(|x, y| x.1.total_cmp(&y.1)).unwrap();
        if d > near { keep[i] = true; open.push((a, i)); open.push((i, b)); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn looks(n: usize, f: impl Fn(f64) -> f32) -> Vec<Look> { (0..n).map(|i| { let at = i as f64 * 0.2; Look { at, middle: f(at), cut: false } }).collect() }
    fn value(p: &[(f64, f32, bool)], t: f64) -> f32 { let i = p.partition_point(|k| k.0 <= t); if i == 0 { return p[0].1; } if i == p.len() { return p[i - 1].1; } let (a, b) = (p[i - 1], p[i]); if b.2 { return a.1; } a.1 + (b.1 - a.1) * ((t - a.0) / (b.0 - a.0)) as f32 }
    #[test]
    fn a_calm_subject_needs_one_key() {
        let p = path(&looks(50, |t| 0.6 + 0.01 * (t * 5.0).sin() as f32), 0.316);
        assert_eq!(p.len(), 1);
        assert!((p[0].1 - 0.6).abs() < 0.02);
    }
    #[test]
    fn a_walking_subject_stays_in_sight() {
        let f = |t: f64| (0.2 + 0.06 * t) as f32;
        let p = path(&looks(51, f), 0.316);
        for i in 0..51 { let t = i as f64 * 0.2; let v = value(&p, t); assert!((v - f(t).clamp(0.158, 0.842)).abs() < 0.316 * 0.35, "{t} {v}"); assert!((0.157..=0.843).contains(&v)); }
        assert!(p.len() < 14, "{}", p.len());
    }
    #[test]
    fn one_wrong_look_does_not_move_the_picture() {
        let mut l = looks(40, |_| 0.4);
        l[20].middle = 0.95;
        assert_eq!(path(&l, 0.4).len(), 1);
    }
    #[test]
    fn a_new_scene_jumps() {
        let mut l = looks(40, |t| if t < 4.0 { 0.25 } else { 0.75 });
        l[20].cut = true;
        let p = path(&l, 0.316);
        assert_eq!(p.len(), 2);
        assert!(p[1].2 && (p[0].1 - 0.25).abs() < 0.01 && (p[1].1 - 0.75).abs() < 0.01);
    }
    #[test]
    fn empty_and_flat_pictures() {
        assert!(path(&[], 0.3).is_empty());
        assert_eq!(middle(4, 4, &[0; 16]), (0.5, 0.5, 0.0));
        assert_eq!(detail(8, 8, &[7; 64]), (0.5, 0.5));
        let mut m = vec![0; 100]; m[37] = 255;
        let (x, y, n) = middle(10, 10, &m);
        assert!((x - 0.75).abs() < 1e-5 && (y - 0.35).abs() < 1e-5 && n > 0.0);
    }
}
