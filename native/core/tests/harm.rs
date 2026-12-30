//! Text files from other people: whatever is in them, they are read or refused, never more.
use vidiem_core::{captions::parse_subtitles, lut::read_cube, model::Project};
fn next(x: &mut u64) -> usize { *x ^= *x << 13; *x ^= *x >> 7; *x ^= *x << 17; (*x >> 8) as usize }
#[test]
fn damaged_text_files_stop_nothing() {
    let srt = "1\r\n00:00:01,000 --> 00:00:02,500\r\n<i>Merhaba</i> {\\an8}dünya &amp; &#x41;\r\n\r\n2\n00:00:03.000 --> 00:00:04.000 align:start\nİkinci satır\n\nWEBVTT\n\nNOTE x\n\n01:02.000 --> 01:03.000\n<v Ayşe>selam 👋\n";
    let cube = "TITLE \"x\"\nLUT_3D_SIZE 2\nDOMAIN_MIN 0 0 0\nDOMAIN_MAX 1 1 1\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";
    let project = Project::new("x", 1920, 1080, 30.0).write();
    let parts = ["-", ">", "99999999999999999999", ":", "\n", "&#x110000;", "&", "<", "{", "é", "👋", "\0", "-1", "1e999", "nan", "inf", "LUT_1D_SIZE 65536", "LUT_3D_SIZE 0", "\"", "[", "}", "null", " "];
    let mut x = 88172645463325252u64;
    for _ in 0..20_000 {
        for text in [srt, cube, &project] {
            let mut c: Vec<char> = text.chars().collect();
            for _ in 0..1 + next(&mut x) % 6 {
                let at = next(&mut x) % c.len();
                match next(&mut x) % 3 { 0 => { c.remove(at); } 1 => { c.splice(at..at, parts[next(&mut x) % parts.len()].chars()); } _ => { let to = (at + next(&mut x) % 20).min(c.len()); c.drain(at..to); } }
                if c.is_empty() { c.push('1'); }
            }
            let t: String = c.into_iter().collect();
            for q in parse_subtitles(&t) { assert!(q.start.is_finite() && q.end.is_finite() && q.end >= q.start, "{t:?}"); }
            let _ = read_cube(&t);
            if let Ok(p) = Project::read(&t) { assert!(p.duration().is_finite()); }
        }
    }
}
#[test]
fn numbers_without_sense_are_taken_away() {
    let t = Project::new("x", 1920, 1080, 30.0).write().replace("\"fps\":30.0", "\"fps\":1e300");
    assert!(t.contains("1e300"));
    let p = Project::read(&t).unwrap();
    assert!(p.fps >= 1.0 && p.fps <= 240.0);
}
