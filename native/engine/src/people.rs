//! Finds people in a picture, on this computer. The models and their runtime are files beside the
//! program; without them everything else still works.
use crate::{compositor::Mask, media::Frame};
use anyhow::{Context, Result, anyhow};
use ort::{environment::Environment, session::{Session, builder::GraphOptimizationLevel}, value::Tensor};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub struct Kit { env: Environment, folder: PathBuf }
const RUNTIME: &str = "libonnxruntime.so";
pub fn folders() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::env::var_os("VIDIEM_AI").map(PathBuf::from).into_iter().collect();
    if let Ok(e) = std::env::current_exe().and_then(|e| e.canonicalize()) && let Some(d) = e.parent() { v.push(d.join("ai")); v.push(d.join("../lib/vidiem/ai")); }
    v
}
/// The runtime, loaded once. None: it is not installed or does not fit this computer.
pub fn kit() -> Option<&'static Kit> {
    static KIT: OnceLock<Option<Kit>> = OnceLock::new();
    KIT.get_or_init(|| folders().into_iter().find(|f| f.join(RUNTIME).is_file() && f.join("modnet.onnx").is_file()).and_then(|folder| {
        let env = ort::init_from(folder.join(RUNTIME)).ok()?.build().ok()?;
        Some(Kit { env, folder })
    })).as_ref()
}
fn open(k: &Kit, file: &str, threads: usize) -> Result<Session> {
    let bad = |e: &dyn std::fmt::Display| anyhow!("{file}: {e}");
    Session::builder(&k.env).map_err(|e| bad(&e))?.with_optimization_level(GraphOptimizationLevel::Level3).map_err(|e| bad(&e))?.with_intra_threads(threads).map_err(|e| bad(&e))?.commit_from_file(Path::new(&k.folder).join(file)).map_err(|e| bad(&e))
}

/// Cuts people out finely: also hair
pub struct Matter { session: Session, input: String }
/// Sizes the model likes: steps of 32, about as many pixels as 512 by 288
fn fine_size(w: u32, h: u32) -> (usize, usize) {
    let shape = w.max(1) as f64 / h.max(1) as f64;
    let step = |v: f64| ((v / 32.0).round() as usize * 32).clamp(128, 1024);
    let h = (512.0 * 288.0 / shape).sqrt();
    (step(h * shape), step(h))
}
/// Colours of the frame, planes one after the other, `f` applied to 0-1
fn planes(f: &Frame, w: usize, h: usize, put: impl Fn(f32) -> f32) -> Vec<f32> {
    let (fw, fh, d) = f.small(h as u32);
    let (fw, fh) = (fw as usize, fh as usize);
    let mut v = vec![0f32; 3 * w * h];
    for y in 0..h {
        let sy = (y * fh / h).min(fh - 1);
        for x in 0..w {
            let at = (sy * fw + (x * fw / w).min(fw - 1)) * 4;
            for c in 0..3 { v[c * w * h + y * w + x] = put(d[at + c] as f32 / 255.0); }
        }
    }
    v
}
fn run(s: &mut Session, input: &str, w: usize, h: usize, data: Vec<f32>) -> Result<Vec<u8>> {
    let t = Tensor::from_array(([1usize, 3, h, w], data)).map_err(|e| anyhow!("{e}"))?;
    let out = s.run(ort::inputs![input => t]).map_err(|e| anyhow!("{e}"))?;
    let (_, v) = out[0].try_extract_tensor::<f32>().map_err(|e| anyhow!("{e}"))?;
    if v.len() != w * h { return Err(anyhow!("the model gave {} values for {w} × {h}", v.len())); }
    Ok(v.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8).collect())
}
impl Matter {
    pub fn new(threads: usize) -> Result<Self> { let session = open(kit().context("not installed")?, "modnet.onnx", threads)?; let input = session.inputs()[0].name().to_string(); Ok(Self { session, input }) }
    pub fn matte(&mut self, f: &Frame, upright: (u32, u32)) -> Result<Mask> {
        let (w, h) = fine_size(upright.0, upright.1);
        let data = run(&mut self.session, &self.input, w, h, planes(f, w, h, |v| (v - 0.5) / 0.5))?;
        Ok(Mask { width: w as u32, height: h as u32, data })
    }
}
/// A mask that jumps for a single picture is a mistake of the model: where the pictures before and
/// after agree and this one does not, it is put between them.
pub fn calm(list: &mut [(f64, Mask)]) {
    for i in 1..list.len().saturating_sub(1) {
        let (a, rest) = list.split_at_mut(i);
        let (b, c) = rest.split_at_mut(1);
        let (a, b, c) = (&a[i - 1].1.data, &mut b[0].1.data, &c[0].1.data);
        if a.len() != b.len() || c.len() != b.len() { continue; }
        for ((a, b), c) in a.iter().zip(b.iter_mut()).zip(c) {
            if a.abs_diff(*c) <= 25 && b.abs_diff(*a) > 25 && b.abs_diff(*c) > 25 { *b = ((*a as u16 + *c as u16) / 2) as u8; }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sizes_fit_the_model() {
        assert_eq!(fine_size(1920, 1080), (512, 288));
        assert_eq!(fine_size(1080, 1920), (288, 512));
        for (w, h) in [(1, 1), (4000, 100), (100, 4000), (0, 0)] { let (a, b) = fine_size(w, h); assert!(a % 32 == 0 && b % 32 == 0 && a >= 128 && b >= 128 && a * b < 600_000, "{a} {b}"); }
    }
    #[test]
    fn a_single_jump_is_calmed() {
        let m = |v: u8| Mask { width: 1, height: 1, data: vec![v] };
        let mut l = vec![(0.0, m(200)), (0.1, m(20)), (0.2, m(204)), (0.3, m(90))];
        calm(&mut l);
        assert_eq!(l.iter().map(|m| m.1.data[0]).collect::<Vec<_>>(), [200, 202, 204, 90]);
    }
}
