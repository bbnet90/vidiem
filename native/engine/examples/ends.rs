//! Says for each file whether it stops before the end it claims, and how long the look took.
fn main() { for f in std::env::args().skip(1) { let b = std::time::Instant::now(); let r = vidiem_engine::media::stops_early(&f); println!("{:7.1} ms  {:?}  {}", b.elapsed().as_secs_f64() * 1000.0, r, f.rsplit('/').next().unwrap_or("")); } }
