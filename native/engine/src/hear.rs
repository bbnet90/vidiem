//! Finds the spoken words on this computer, without the internet. The work is done by a small program
//! of its own (listen/listen.cpp, with whisper.cpp), so that a graphics driver that fails cannot take
//! this one down. The speech models are big and are downloaded by the user when they are wanted.
use anyhow::{Context, Result, anyhow, bail};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;
use vidiem_core::captions::TranscriptWord;

pub struct Model { pub id: &'static str, pub file: &'static str, pub bytes: u64, pub sha256: &'static str }
/// The best one first
pub const MODELS: [Model; 2] = [
    Model { id: "turbo", file: "ggml-large-v3-turbo-q5_0.bin", bytes: 574_041_195, sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2" },
    Model { id: "small", file: "ggml-small-q5_1.bin", bytes: 190_085_487, sha256: "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb" },
];
/// Always the same version of the files, so that the checksums stay right
pub const PLACE: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/";
const PROGRAM: &str = "vidiem-listen";
const VOICES: &str = "ggml-silero-v6.2.0.bin";

/// The folder with the listening program and the file that finds voices. None: not installed.
pub fn kit() -> Option<PathBuf> { crate::people::folders().into_iter().find(|f| f.join(PROGRAM).is_file() && f.join(VOICES).is_file()) }

/// A faster-whisper that the user has already, with its model: nothing has to be downloaded then
#[derive(Clone, Debug, PartialEq)]
pub struct Own { pub python: PathBuf, pub model: PathBuf, pub name: String }
/// Looks where pip, pipx, uv and Hugging Face put their files. Reads names only and starts nothing.
pub fn own() -> Option<Own> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let set = |n: &str| std::env::var_os(n).map(PathBuf::from);
    let hub = set("HF_HUB_CACHE").or_else(|| set("HF_HOME").map(|h| h.join("hub"))).unwrap_or_else(|| home.join(".cache/huggingface/hub"));
    own_in(&home, &hub)
}
fn inside(d: &Path) -> Vec<PathBuf> { let mut v: Vec<PathBuf> = std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect(); v.sort(); v }
fn own_in(home: &Path, hub: &Path) -> Option<Own> {
    let share = home.join(".local/share");
    let python = [home.to_path_buf(), share.clone(), share.join("pipx/venvs"), share.join("uv/tools"), home.join(".virtualenvs"), home.join(".local")].iter().flat_map(|d| inside(d)).chain([home.join(".local")])
        .find(|v| inside(&v.join("lib")).iter().any(|l| l.join("site-packages/faster_whisper").is_dir()) && v.join("bin/python").exists()).map(|v| v.join("bin/python"))?;
    // The one that hears best. Those for English only and the smallest ones are not worth it.
    let good = ["large-v3-turbo", "large-v3", "large-v2", "large", "turbo", "medium", "small"];
    let (_, model, name) = inside(hub).into_iter().filter_map(|d| {
        let whole = d.file_name()?.to_str()?.strip_prefix("models--")?.to_lowercase();
        if !whole.contains("whisper") || whole.contains("distil") || whole.ends_with(".en") { return None; }
        let rank = good.iter().position(|g| whole.contains(g))?;
        let m = inside(&d.join("snapshots")).into_iter().find(|s| ["model.bin", "config.json", "tokenizer.json"].iter().all(|f| s.join(f).exists()))?;
        Some((rank, m, good[rank].to_string()))
    }).min()?;
    Some(Own { python, model, name })
}
const OWN: &str = include_str!("own.py");

/// All words, recognised by the user's own faster-whisper
pub fn words_own(kit: &Path, own: &Own, language: &str, sound: &[f32], stop: &AtomicBool, mut step: impl FnMut(f64)) -> Result<(Vec<TranscriptWord>, String)> {
    twice(stop, &mut step, |slow, step| {
        let mut c = Command::new(&own.python);
        c.args(["-I", "-c", OWN]).arg(kit.join(PROGRAM)).arg(kit.join(VOICES)).arg(&own.model).arg(if language.is_empty() { "auto" } else { language });
        if slow { c.arg("cpu"); }
        run(c, "faster-whisper", sound, stop, step)
    })
}
/// All words with their times in `sound` (mono, 16000 Hz), and the language. `step` hears how much is done, 0 to 1.
pub fn words(kit: &Path, model: &Path, language: &str, sound: &[f32], stop: &AtomicBool, mut step: impl FnMut(f64)) -> Result<(Vec<TranscriptWord>, String)> {
    twice(stop, &mut step, |slow, step| {
        let mut c = Command::new(kit.join(PROGRAM));
        c.arg(model).arg(kit.join(VOICES)).arg(if language.is_empty() { "auto" } else { language });
        if slow { c.arg("cpu"); }
        run(c, PROGRAM, sound, stop, step)
    })
}
type Heard = Result<(Vec<TranscriptWord>, String)>;
/// Without a graphics card that fits, or without enough memory on it, the processor does it: slower, the same words
fn twice(stop: &AtomicBool, step: &mut dyn FnMut(f64), go: impl Fn(bool, &mut dyn FnMut(f64)) -> Heard) -> Heard {
    match go(false, step) {
        Err(e) if !stop.load(Relaxed) => { step(0.0); go(true, step).map_err(|f| anyhow!("{f} ({e})")) }
        r => r,
    }
}
fn run(mut c: Command, name: &str, sound: &[f32], stop: &AtomicBool, step: &mut dyn FnMut(f64)) -> Heard {
    let mut child = c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().context(name.to_string())?;
    let (mut to, from, mut bad) = (child.stdin.take().unwrap(), child.stdout.take().unwrap(), child.stderr.take().unwrap());
    let r = std::thread::scope(|s| {
        // If it ends early, writing fails; what it said about that is read below
        s.spawn(move || { for part in sound.chunks(1 << 16) { let b: Vec<u8> = part.iter().flat_map(|x| x.to_le_bytes()).collect(); if to.write_all(&b).is_err() { break; } } });
        let why = s.spawn(move || { let mut b = vec![]; let _ = bad.read_to_end(&mut b); String::from_utf8_lossy(&b).trim().lines().last().unwrap_or("").to_string() });
        let (tx, rx) = crossbeam_channel::unbounded();
        s.spawn(move || for l in BufReader::new(from).split(b'\n') { let Ok(l) = l else { break }; if tx.send(String::from_utf8_lossy(&l).into_owned()).is_err() { break; } });
        let (mut out, mut spoken, mut whole, mut odd) = (vec![], String::new(), false, false);
        loop {
            if stop.load(Relaxed) { let _ = child.kill(); break; }
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(l) => match line(&l) {
                    Some(Line::Part { done, language, words }) => { out.extend(words); spoken = language; step(done.clamp(0.0, 1.0)); }
                    Some(Line::End) => whole = true,
                    None => odd = true, // a part that is lost must not go unnoticed
                },
                Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
                Err(_) => break,
            }
        }
        let end = child.wait();
        let why = why.join().unwrap_or_default();
        if stop.load(Relaxed) { bail!("stopped"); }
        let end = end?;
        if !whole || odd || !end.success() { bail!("{}", if why.is_empty() { format!("{name}: {end}") } else { why }); }
        Ok((out, spoken))
    });
    r
}
enum Line { Part { done: f64, language: String, words: Vec<TranscriptWord> }, End }
fn line(l: &str) -> Option<Line> {
    let v: serde_json::Value = serde_json::from_str(l).ok()?;
    if v["end"] == true { return Some(Line::End); }
    let words = v["words"].as_array()?.iter().filter_map(|w| Some(TranscriptWord { start: w[0].as_f64()?, end: w[1].as_f64()?, word: w[3].as_str()?.into() })).collect();
    Some(Line::Part { done: v["done"].as_f64()?, language: v["language"].as_str()?.into(), words })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    /// A stand-in for the program: what it does is written in shell
    fn fake(name: &str, script: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("vidiem-hear-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join(PROGRAM);
        std::fs::write(&p, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        d
    }
    const PART: &str = r#"echo '{"done":0.5,"language":"tr","words":[[1.0,1.5,0.9," Merhaba"],[1.5,2,0.9," dünya."]]}'"#;
    fn go(d: &Path, stop: &AtomicBool, seen: &mut Vec<f64>) -> Result<(Vec<TranscriptWord>, String)> { let r = words(d, Path::new("m"), "", &vec![0.1; 300_000], stop, |x| seen.push(x)); let _ = std::fs::remove_dir_all(d); r }
    #[test] fn finds_the_whisper_that_is_there() {
        let d = std::env::temp_dir().join(format!("vidiem-own-{}", std::process::id()));
        let (hub, venv) = (d.join("hub"), d.join(".local/share/speech"));
        let model = |n: &str, files: &[&str]| { let m = hub.join(format!("models--{n}/snapshots/1")); std::fs::create_dir_all(&m).unwrap(); for f in files { std::fs::write(m.join(f), "").unwrap(); } m };
        let all = ["model.bin", "config.json", "tokenizer.json"];
        model("x--faster-whisper-small", &all); model("x--faster-distil-whisper-large-v3", &all); model("x--faster-whisper-tiny", &all);
        model("x--faster-whisper-large-v3", &all[1..]); // a download that never ended
        let best = model("x--faster-whisper-large-v3-turbo", &all);
        assert_eq!(own_in(&d, &hub), None, "models alone are not enough");
        std::fs::create_dir_all(venv.join("lib/python3.14/site-packages/faster_whisper")).unwrap();
        std::fs::create_dir_all(venv.join("bin")).unwrap(); std::fs::write(venv.join("bin/python"), "").unwrap();
        assert_eq!(own_in(&d, &hub), Some(Own { python: venv.join("bin/python"), model: best, name: "large-v3-turbo".into() }));
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test] fn uses_the_whisper_that_is_there() {
        let d = fake("own", &format!("[ \"$1 $2\" = '-I -c' ] || exit 3\n[ \"$7\" = tr ] || exit 4\ncat >/dev/null\n{PART}\necho '{{\"end\":true}}'"));
        let o = Own { python: d.join(PROGRAM), model: d.join("m"), name: String::new() };
        let r = words_own(&d, &o, "tr", &[0.0; 100], &AtomicBool::new(false), |_| ());
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!(r.unwrap().0.len(), 2);
    }
    #[test] fn reads_the_words() {
        let d = fake("ok", &format!("[ $(wc -c) = 1200000 ] || exit 3\n[ \"$3\" = auto ] || exit 4\n{PART}\necho '{{\"end\":true}}'"));
        let mut seen = vec![];
        let (w, l) = go(&d, &AtomicBool::new(false), &mut seen).unwrap();
        assert_eq!((w.len(), w[1].word.as_str(), w[1].end, l.as_str()), (2, " dünya.", 2.0, "tr"));
        assert_eq!(seen, [0.5]);
    }
    #[test] fn the_processor_takes_over_and_nothing_comes_twice() {
        let d = fake("slow", &format!("cat >/dev/null\n{PART}\n[ \"$4\" = cpu ] || exit 1\necho '{{\"end\":true}}'"));
        let (w, _) = go(&d, &AtomicBool::new(false), &mut vec![]).unwrap();
        assert_eq!(w.len(), 2);
    }
    #[test] fn says_what_went_wrong() {
        // It does not even read the sound
        let d = fake("bad", "echo 'the speech model cannot be read' >&2; exit 1");
        assert!(go(&d, &AtomicBool::new(false), &mut vec![]).unwrap_err().to_string().contains("cannot be read"));
        // An end that is missing is an error too: half of the captions must not look like all of them
        let d = fake("odd", &format!("cat >/dev/null\n{PART}\necho '{{broken'\necho '{{\"end\":true}}'"));
        assert!(go(&d, &AtomicBool::new(false), &mut vec![]).is_err());
        let d = fake("half", &format!("cat >/dev/null\n{PART}"));
        assert!(go(&d, &AtomicBool::new(false), &mut vec![]).is_err());
    }
    #[test] fn can_be_stopped() {
        let d = fake("stop", "exec sleep 30");
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        std::thread::spawn(move || { std::thread::sleep(Duration::from_millis(300)); s.store(true, Relaxed); });
        let t = std::time::Instant::now();
        assert!(go(&d, &stop, &mut vec![]).is_err());
        assert!(t.elapsed().as_secs() < 5);
    }
}
