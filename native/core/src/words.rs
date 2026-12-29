//! Word times for captions, and ready looks in which the words move.
use crate::model::*;

/// Times for the words of a text. Known times stay when the number of words is the same; otherwise they are spread by length.
pub fn fit_words(text: &str, old: &[Word], duration: f64) -> Vec<Word> {
    let list: Vec<&str> = text.split_whitespace().collect();
    if list.is_empty() || !(duration > 0.0) { return vec![]; }
    if list.len() == old.len() { return list.iter().zip(old).map(|(t, w)| Word { text: t.to_string(), ..w.clone() }).collect(); }
    // A short word takes time too, and there is a pause after a sentence
    let weight = |w: &str| w.chars().count() as f64 + 2.0 + if w.ends_with(['.', '!', '?', ',', ';', ':', '…']) { 2.0 } else { 0.0 };
    let all: f64 = list.iter().map(|w| weight(w)).sum();
    let mut at = 0.0;
    list.iter().map(|w| { let a = at; at += weight(w) / all * duration; Word { at: round(a), end: round(at.min(duration)), text: w.to_string() } }).collect()
}

/// What is seen of a text at a moment (seconds from the start of the clip)
#[derive(Clone, Debug, PartialEq)]
pub struct Part { pub text: String, /** Words of this part that have begun */ pub said: usize, /** 0-1 through the movement of the newest word */ pub step: f64 }

/// The group of words that is on the screen now, with how far the spoken word is.
pub fn part(s: &TextStyle, words: &[Word], at: f64) -> Part {
    // Times that belong to another text would light up the wrong words
    let known = !words.is_empty() && s.content.split_whitespace().count() == words.len();
    if !known { return Part { text: s.content.clone(), said: 0, step: 1.0 }; }
    let said = words.partition_point(|w| w.at <= at + 1e-6);
    let step = said.checked_sub(1).map_or(1.0, |i| {
        let w = &words[i];
        let long = match s.motion { Some(WordMotion::Fill) => (w.end - w.at).max(0.05), Some(m) => m.length().unwrap_or(0.12), None => 0.12 };
        // Quickly spoken words are done before the next one comes
        let next = words.get(i + 1).map_or(f64::INFINITY, |n| n.at - w.at).max(0.05);
        ((at - w.at) / long.min(next)).clamp(0.0, 1.0)
    });
    let n = s.at_once as usize;
    if n == 0 || n >= words.len() { return Part { text: s.content.clone(), said, step }; }
    let first = said.saturating_sub(1) / n * n;
    let text = s.content.split_whitespace().skip(first).take(n).collect::<Vec<_>>().join(" ");
    Part { text, said: said - first, step }
}

pub struct CaptionLook { pub id: &'static str, pub name: &'static str, pub turkish: &'static str, /** Style and height on the picture */ pub make: fn() -> (TextStyle, f64) }

fn base(font: &str, size: f32) -> TextStyle { TextStyle { font: font.into(), size, max_width: 0.84, line_height: 1.15, ..Default::default() } }
fn rim(colour: &str, width: f32) -> Option<Outline> { Some(Outline { colour: colour.into(), width }) }
fn shade(blur: f32, y: f32) -> Option<Shadow> { Some(Shadow { colour: "#000000c0".into(), blur, x: 0.0, y }) }
fn plate(colour: &str, padding: f32, radius: f32) -> Option<TextBox> { Some(TextBox { colour: colour.into(), padding, radius }) }

pub static CAPTIONS: &[CaptionLook] = &[
    CaptionLook { id: "spotlight", name: "Spotlight", turkish: "Vurgu", make: || (TextStyle { outline: rim("#000000", 0.07), highlight: Some("#ffd23f".into()), motion: Some(WordMotion::Grow), ..base("Montserrat", 0.06) }, 0.32) },
    CaptionLook { id: "marker", name: "Marker", turkish: "Fosforlu", make: || (TextStyle { shadow: shade(0.1, 0.04), plate: Some("#7a4dff".into()), ..base("Montserrat", 0.058) }, 0.32) },
    CaptionLook { id: "one-word", name: "One Word", turkish: "Tek Kelime", make: || (TextStyle { outline: rim("#000000", 0.06), motion: Some(WordMotion::Pop), at_once: 1, ..base("Montserrat", 0.12) }, 0.0) },
    CaptionLook { id: "punch", name: "Punch", turkish: "Yumruk", make: || (TextStyle { bold: false, colour: "#ffffff".into(), outline: rim("#101114", 0.09), highlight: Some("#ff5a36".into()), motion: Some(WordMotion::Pop), at_once: 3, ..base("Bangers", 0.1) }, 0.2) },
    CaptionLook { id: "sing-along", name: "Sing Along", turkish: "Karaoke", make: || (TextStyle { outline: rim("#101114", 0.07), highlight: Some("#35d0ff".into()), motion: Some(WordMotion::Fill), ..base("Inter", 0.06) }, 0.34) },
    CaptionLook { id: "bounce", name: "Bounce", turkish: "Zıplayan", make: || (TextStyle { outline: rim("#000000", 0.06), highlight: Some("#7dff6a".into()), motion: Some(WordMotion::Jump), at_once: 4, ..base("Montserrat", 0.07) }, 0.28) },
    CaptionLook { id: "word-by-word", name: "Word by Word", turkish: "Kelime Kelime", make: || (TextStyle { shadow: shade(0.16, 0.04), motion: Some(WordMotion::Appear), ..base("Inter", 0.055) }, 0.34) },
    CaptionLook { id: "lift", name: "Lift", turkish: "Yükselen", make: || (TextStyle { shadow: shade(0.2, 0.05), motion: Some(WordMotion::Rise), at_once: 5, ..base("Playfair Display", 0.075) }, 0.26) },
    CaptionLook { id: "loud", name: "Loud", turkish: "Gür", make: || (TextStyle { bold: false, letter_spacing: 0.02, outline: rim("#000000", 0.05), plate: Some("#e5322d".into()), at_once: 3, ..base("Bebas Neue", 0.12) }, 0.2) },
    CaptionLook { id: "podcast", name: "Podcast", turkish: "Podcast", make: || (TextStyle { colour: "#c9ced6".into(), highlight: Some("#ffffff".into()), back: plate("#101114d9", 0.4, 0.3), ..base("Inter", 0.048) }, 0.36) },
    CaptionLook { id: "neon-word", name: "Neon Word", turkish: "Neon Kelime", make: || (TextStyle { shadow: Some(Shadow { colour: "#ff2bd6".into(), blur: 0.35, x: 0.0, y: 0.0 }), highlight: Some("#5ffbf1".into()), motion: Some(WordMotion::Grow), at_once: 4, ..base("Montserrat", 0.07) }, 0.26) },
    CaptionLook { id: "note", name: "Note", turkish: "Not", make: || (TextStyle { colour: "#1b1c20".into(), back: plate("#fff3b0", 0.35, 0.12), motion: Some(WordMotion::Appear), at_once: 6, ..base("Caveat", 0.08) }, 0.28) },
];

/// Words get times when the look needs them and there are none that fit
pub fn settle(c: &mut Clip) {
    if let Some(x) = &c.text && x.uses_words() && c.words.len() != x.content.split_whitespace().count() { c.words = fit_words(&x.content, &[], c.duration); }
}
/// Another text in the same clip. Known times stay as far as they fit.
pub fn retext(c: &mut Clip, text: &str) {
    let Some(x) = &mut c.text else { return };
    x.content = text.into();
    if !c.words.is_empty() || x.uses_words() { c.words = fit_words(text, &c.words, c.duration); }
}
/// Gives clips a caption look. Words get times when there are none yet.
pub fn dress(c: &mut Clip, style: &TextStyle, y: Option<f64>) {
    let Some(x) = &mut c.text else { return };
    *x = TextStyle { content: std::mem::take(&mut x.content), ..style.clone() };
    settle(c);
    if let Some(y) = y { c.transform = Transform { y, ..Default::default() }; }
}
impl TextStyle { pub fn uses_words(&self) -> bool { self.highlight.is_some() || self.motion.is_some() || self.plate.is_some() || self.at_once > 0 } }

#[cfg(test)]
mod tests {
    use super::*;
    fn words(t: &str, d: f64) -> Vec<Word> { fit_words(t, &[], d) }
    #[test] fn times_cover_the_clip_in_order() {
        let w = words("Merhaba, bu bir deneme.", 2.0);
        assert_eq!(w.len(), 4);
        assert_eq!((w[0].at, w[3].end), (0.0, 2.0));
        assert!(w.windows(2).all(|q| q[0].end == q[1].at && q[0].at < q[0].end));
        assert!(words("  ", 2.0).is_empty() && words("a", 0.0).is_empty() && words("a", f64::NAN).is_empty());
    }
    #[test] fn a_corrected_word_keeps_the_times() {
        let mut w = words("one two three", 3.0);
        w[1].at = 1.7;
        let n = fit_words("one too three", &w, 3.0);
        assert_eq!((n[1].at, n[1].text.as_str()), (1.7, "too"));
        assert_eq!(fit_words("one three", &w, 3.0)[1].end, 3.0);
    }
    #[test] fn groups_follow_the_voice() {
        let s = TextStyle { content: "a b c d e".into(), at_once: 2, motion: Some(WordMotion::Pop), ..Default::default() };
        let w = words(&s.content, 5.0);
        let p = |t| part(&s, &w, t);
        assert_eq!((p(0.5).text.as_str(), p(0.5).said), ("a b", 1));
        assert_eq!((p(1.5).text.as_str(), p(1.5).said), ("a b", 2));
        assert_eq!((p(2.0).text.as_str(), p(2.0).said, p(2.0).step), ("c d", 1, 0.0));
        assert_eq!((p(9.0).text.as_str(), p(9.0).said, p(9.0).step), ("e", 1, 1.0));
        // Before the first word the first group waits
        let late: Vec<Word> = w.iter().map(|x| Word { at: x.at + 1.0, end: x.end + 1.0, ..x.clone() }).collect();
        assert_eq!((part(&s, &late, 0.2).text.as_str(), part(&s, &late, 0.2).said), ("a b", 0));
        // Times of another text are not used
        assert_eq!(part(&s, &w[1..], 1.0).text, s.content);
    }
    #[test] fn looks_are_complete_and_saved() {
        let mut ids = std::collections::HashSet::new();
        for l in CAPTIONS {
            assert!(ids.insert(l.id));
            let (s, y) = (l.make)();
            assert!(s.uses_words(), "{} does not move", l.id);
            assert!((0.03..0.2).contains(&s.size) && (-0.5..0.5).contains(&y));
            for c in [Some(&s.colour), s.highlight.as_ref(), s.plate.as_ref()].into_iter().flatten() { assert!(c.starts_with('#') && matches!(c.len(), 7 | 9)); }
            assert_eq!(serde_json::from_str::<TextStyle>(&serde_json::to_string(&s).unwrap()).unwrap(), s);
        }
        assert!(!serde_json::to_string(&TextStyle::default()).unwrap().contains("atOnce"));
    }
    #[test] fn dressing_keeps_the_text_and_known_times() {
        let mut c = Clip::new(ClipKind::Text, None);
        c.duration = 2.0;
        c.text = Some(TextStyle { content: "Hello there".into(), ..Default::default() });
        let (s, y) = (CAPTIONS[0].make)();
        dress(&mut c, &s, Some(y));
        assert_eq!((c.text.as_ref().unwrap().content.as_str(), c.words.len(), c.transform.y), ("Hello there", 2, y));
        c.words[1].at = 1.9;
        retext(&mut c, "Hello here");
        assert_eq!((c.words[1].at, c.words[1].text.as_str()), (1.9, "here"));
        dress(&mut c, &(CAPTIONS[2].make)().0, None);
        assert_eq!((c.words[1].at, c.transform.y), (1.9, y));
    }
}
