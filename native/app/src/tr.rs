//! English is written in the code; Turkish comes from turkish.txt.
use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
static TURKISH: AtomicBool = AtomicBool::new(false);
pub fn turkish() -> bool { TURKISH.load(Relaxed) }
pub fn set_turkish(on: bool) { TURKISH.store(on, Relaxed); }
fn words() -> &'static HashMap<&'static str, &'static str> { static W: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new(); W.get_or_init(|| include_str!("turkish.txt").lines().filter_map(|l| l.split_once('\t')).collect()) }
pub fn t(s: &str) -> &str { if turkish() { words().get(s).copied().unwrap_or(s) } else { s } }
/// With {0} replaced
pub fn tf(s: &str, v: impl std::fmt::Display) -> String { t(s).replace("{0}", &v.to_string()) }
pub fn pick(en: &'static str, tr: &'static str) -> &'static str { if turkish() { tr } else { en } }
