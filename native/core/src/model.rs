//! The project as it is saved, and the names every part of the app shares.
//! All times are seconds on the timeline or in the source file.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub type Id = String;
pub const MIN_CLIP: f64 = 1.0 / 60.0;
pub const PHOTO_SECONDS: f64 = 5.0;
pub const TEXT_SECONDS: f64 = 3.0;
pub const MAX_AREAS: usize = 8;
pub const EPS: f64 = 1e-6;

pub fn round(t: f64) -> f64 {
    (t * 1e6).round() / 1e6
}

pub fn new_id() -> Id {
    use std::hash::{BuildHasher, Hasher, RandomState};
    let mut h = RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
    let mut n = h.finish();
    (0..11).map(|_| { let c = b"0123456789abcdefghijklmnopqrstuvwxyz"[(n % 36) as usize] as char; n /= 36; c }).collect()
}

fn yes(b: &bool) -> bool { *b }
fn no(b: &bool) -> bool { !*b }
fn zero(v: &f32) -> bool { *v == 0.0 }
fn one() -> f64 { 1.0 }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TrackKind { Main, Overlay, Text, Audio }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClipKind { Video, Image, Audio, Text, Shape, /** Changes everything below it. */ Adjust }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceKind { Video, Image, Audio }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub id: Id,
    pub kind: SourceKind,
    pub name: String,
    pub path: String,
    /// 0 for a picture
    pub duration: f64,
    /// 0 for sound; already turned the right way up
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub has_audio: bool,
    #[serde(default)]
    pub size: u64,
}

/// x and y: middle of the clip, 0 is the middle of the picture, 1 is a whole picture width or height.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Transform {
    pub x: f64,
    pub y: f64,
    pub scale: f64,
    pub rotation: f64,
    #[serde(skip_serializing_if = "no")]
    pub flip_x: bool,
    #[serde(skip_serializing_if = "no")]
    pub flip_y: bool,
}
impl Default for Transform {
    fn default() -> Self { Self { x: 0.0, y: 0.0, scale: 1.0, rotation: 0.0, flip_x: false, flip_y: false } }
}

/// Parts of the source, 0 to 0.95
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Crop { pub left: f32, pub top: f32, pub right: f32, pub bottom: f32 }

/// All -1 to 1 with 0 as unchanged; sharpen, blur, vignette and grain 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Colour {
    #[serde(skip_serializing_if = "zero")] pub brightness: f32,
    #[serde(skip_serializing_if = "zero")] pub contrast: f32,
    #[serde(skip_serializing_if = "zero")] pub saturation: f32,
    #[serde(skip_serializing_if = "zero")] pub temperature: f32,
    #[serde(skip_serializing_if = "zero")] pub tint: f32,
    #[serde(skip_serializing_if = "zero")] pub highlights: f32,
    #[serde(skip_serializing_if = "zero")] pub shadows: f32,
    #[serde(skip_serializing_if = "zero")] pub sharpen: f32,
    #[serde(skip_serializing_if = "zero")] pub blur: f32,
    #[serde(skip_serializing_if = "zero")] pub vignette: f32,
    #[serde(skip_serializing_if = "zero")] pub grain: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChromaKey { pub colour: String, pub tolerance: f32, pub softness: f32 }
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Filter { pub id: String, pub strength: f32 }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AreaShape { Ellipse, Rectangle, Linear, Mirror, Heart, Star }

/// A part of the clip's visible picture with its own colours, or a mask. Places and sizes are 0-1 of that picture; x and y are the middle.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Area {
    pub id: Id,
    pub shape: AreaShape,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub rotation: f32,
    pub feather: f32,
    #[serde(default, skip_serializing_if = "no")]
    pub outside: bool,
    /// A mask: only the shape is seen.
    #[serde(default, skip_serializing_if = "no")]
    pub cut: bool,
    #[serde(default)]
    pub colour: Colour,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<Filter>,
    /// When it follows something: second of the source, x, y, enlargement
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<[f64; 4]>,
}
impl Area {
    /// As it is at a second of the source
    pub fn now(&self, second: f64) -> Area {
        let mut a = self.clone();
        let l = &self.path;
        if l.is_empty() { return a; }
        let n = l.partition_point(|q| q[0] <= second);
        let v = if n == 0 { l[0] } else if n == l.len() { l[n - 1] } else { let (p, q) = (l[n - 1], l[n]); let k = (second - p[0]) / (q[0] - p[0]).max(1e-9); std::array::from_fn(|i| p[i] + (q[i] - p[i]) * k) };
        (a.x, a.y) = (v[1] as f32, v[2] as f32);
        a.width *= v[3] as f32;
        a.height *= v[3] as f32;
        a
    }
    pub fn follow(&mut self, mut path: Vec<[f64; 4]>) {
        path.retain(|q| q.iter().all(|v| v.is_finite()) && q[3] > 0.0);
        path.sort_by(|a, b| a[0].total_cmp(&b[0]));
        self.path = path;
    }
    /// Changed by hand at a second of the source: the whole way is moved along
    pub fn put(&mut self, second: f64, to: Area) {
        let now = self.now(second);
        let (dx, dy) = ((to.x - now.x) as f64, (to.y - now.y) as f64);
        for q in &mut self.path { q[1] += dx; q[2] += dy; }
        let (w, h) = (self.width * to.width / now.width.max(1e-4), self.height * to.height / now.height.max(1e-4));
        *self = Area { width: w, height: h, path: std::mem::take(&mut self.path), ..to };
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Blend { #[default] Normal, Screen, Multiply, Overlay, Add, Darken, Lighten }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AnimationName { Fade, SlideLeft, SlideRight, SlideUp, SlideDown, ZoomIn, ZoomOut, Spin, Pop, Typewriter, Blur }
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Animation { pub name: AnimationName, pub duration: f64 }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TransitionName {
    Dissolve, FadeBlack, FadeWhite, SlideLeft, SlideRight, SlideUp, WipeLeft, WipeRight, Zoom, Blur, Circle, Glitch,
    SlideDown, WipeUp, WipeDown, Spin, Pixels, Blinds, Clock, Ripple, Burn, Split,
}
/// Belongs to the later clip of a cut. The pictures of both clips mix, centred on the cut.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transition { pub name: TransitionName, pub duration: f64 }

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeyProperty { X, Y, Scale, Rotation, Opacity, Volume }
impl KeyProperty {
    pub const ALL: [KeyProperty; 6] = [Self::X, Self::Y, Self::Scale, Self::Rotation, Self::Opacity, Self::Volume];
    pub fn limits(self) -> (f64, f64) {
        match self {
            Self::X | Self::Y => (-3.0, 3.0),
            Self::Scale => (0.01, 20.0),
            Self::Rotation => (-3600.0, 3600.0),
            Self::Opacity => (0.0, 1.0),
            Self::Volume => (0.0, 2.0),
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ease { #[default] Linear, Smooth, In, Out }
/// at: seconds from the start of the clip on the timeline. ease: the way TO this key.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Key { pub at: f64, pub value: f64, #[serde(default)] pub ease: Ease }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Align { Left, #[default] Center, Right }
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Outline { pub colour: String, pub width: f32 }
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shadow { pub colour: String, pub blur: f32, pub x: f32, pub y: f32 }
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextBox { pub colour: String, pub padding: f32, pub radius: f32 }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TextStyle {
    pub content: String,
    pub font: String,
    /// part of the picture height, 0.01 to 0.5
    pub size: f32,
    pub colour: String,
    pub bold: bool,
    pub italic: bool,
    pub align: Align,
    pub line_height: f32,
    pub letter_spacing: f32,
    pub outline: Option<Outline>,
    pub shadow: Option<Shadow>,
    #[serde(rename = "box")]
    pub back: Option<TextBox>,
    /// part of the picture width where lines break
    pub max_width: f32,
    /// colour of the word that is being said
    #[serde(skip_serializing_if = "Option::is_none")]
    pub highlight: Option<String>,
    /// How the words move while they are said
    #[serde(skip_serializing_if = "Option::is_none")]
    pub motion: Option<WordMotion>,
    /// colour of a box behind the word that is being said
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plate: Option<String>,
    /// How many words are seen at once; 0 for all
    #[serde(skip_serializing_if = "none_at_once")]
    pub at_once: u8,
}
fn none_at_once(n: &u8) -> bool { *n == 0 }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WordMotion { /** The spoken word is larger */ Grow, /** It jumps */ Jump, /** Words come when they are said */ Appear, /** They come with a bounce */ Pop, /** They come from below */ Rise, /** The colour runs through the word */ Fill }
impl WordMotion {
    /// Seconds one word moves; None for as long as it is said
    pub fn length(self) -> Option<f64> { match self { Self::Grow => Some(0.12), Self::Jump => Some(0.3), Self::Appear => Some(0.12), Self::Pop => Some(0.24), Self::Rise => Some(0.2), Self::Fill => None } }
    /// Words that were not said yet are not seen
    pub fn hides(self) -> bool { matches!(self, Self::Appear | Self::Pop | Self::Rise) }
}
impl Default for TextStyle {
    fn default() -> Self {
        Self {
            content: String::new(), font: "Inter".into(), size: 0.08, colour: "#ffffff".into(), bold: true, italic: false, align: Align::Center,
            line_height: 1.2, letter_spacing: 0.0, outline: None, shadow: None, back: None, max_width: 0.9, highlight: None, motion: None, plate: None, at_once: 0,
        }
    }
}
/// From the start of the clip
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Word { pub at: f64, pub end: f64, pub text: String }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShapeKind { Rectangle, Ellipse, Triangle, Star, Heart, Arrow, Line, Bubble }
/// Sizes are parts of the picture height
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shape { pub kind: ShapeKind, pub width: f32, pub height: f32, pub fill: String, pub outline: Option<Outline>, pub radius: f32 }

/// amount 0-1. Which ids exist is written in `looks::EFFECTS`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Effect { pub id: String, pub amount: f32 }

/// How fast the source runs at a second of the source. Between two points the speed changes evenly; outside them it stays.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpeedPoint { pub at: f64, pub speed: f64 }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Smooth { /** Two pictures are mixed */ Mix, /** What moves is moved along */ Flow }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Fit { #[default] Contain, Cover }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Clip {
    pub id: Id,
    pub kind: ClipKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Id>,
    pub name: String,
    pub start: f64,
    /// on the timeline, after speed
    pub duration: f64,
    /// The earliest second of the source that is used, also when the clip runs backwards
    #[serde(rename = "in", default)]
    pub input: f64,
    #[serde(default = "one")]
    pub speed: f64,
    /// Multiplied with `speed`
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub curve: Vec<SpeedPoint>,
    /// New pictures between those of the file when it runs slower
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smooth: Option<Smooth>,
    #[serde(default, skip_serializing_if = "no")]
    pub reverse: bool,
    #[serde(default = "one")]
    pub volume: f64,
    #[serde(default)]
    pub fade_in: f64,
    #[serde(default)]
    pub fade_out: f64,
    #[serde(default, skip_serializing_if = "no")]
    pub muted: bool,
    /// The pitch follows the speed, like a tape
    #[serde(default, skip_serializing_if = "no")]
    pub pitch: bool,
    /// 0-1: how loud it stays while other clips are heard
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duck: Option<f32>,
    /// 0-1: how much steady noise is taken away
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clean: Option<f32>,
    /// Low, middle and high sounds, -1 to 1
    #[serde(default, skip_serializing_if = "flat")]
    pub equal: [f32; 3],
    /// Another voice or a room
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<Effect>,
    #[serde(default = "one")]
    pub opacity: f64,
    #[serde(default)]
    pub transform: Transform,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop: Option<Crop>,
    #[serde(default)]
    pub fit: Fit,
    #[serde(default, skip_serializing_if = "no")]
    pub blur_back: bool,
    #[serde(default)]
    pub blend: Blend,
    #[serde(default)]
    pub colour: Colour,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<Filter>,
    /// Curves, single colours and a colour table
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<Box<crate::tone::Tone>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chroma: Option<ChromaKey>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub areas: Vec<Area>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<Effect>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anim_in: Option<Animation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anim_out: Option<Animation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition: Option<Transition>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub keys: BTreeMap<KeyProperty, Vec<Key>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<TextStyle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<Shape>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<Word>,
    /// Made by captions: styled together
    #[serde(default, skip_serializing_if = "no")]
    pub caption: bool,
    /// Background removed
    #[serde(default, skip_serializing_if = "no")]
    pub cutout: bool,
    /// 0-1: how much shaking is taken away
    #[serde(default, skip_serializing_if = "zero")]
    pub steady: f32,
    /// Clips with the same group are chosen and moved together
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<Id>,
    /// Switched off: neither seen nor heard
    #[serde(default, skip_serializing_if = "no")]
    pub off: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub id: Id,
    pub kind: TrackKind,
    pub clips: Vec<Clip>,
    #[serde(default, skip_serializing_if = "no")]
    pub muted: bool,
    #[serde(default, skip_serializing_if = "no")]
    pub hidden: bool,
    #[serde(default, skip_serializing_if = "no")]
    pub locked: bool,
    /// Only the tracks with this mark are heard
    #[serde(default, skip_serializing_if = "no")]
    pub solo: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Marker { pub at: f64, #[serde(default)] pub name: String }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub app: String,
    pub format: u32,
    pub id: Id,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub background: String,
    pub sources: Vec<Source>,
    /// Drawn in this order: "main" first, then overlay and text tracks. Audio tracks come last. Clips are sorted by start and never overlap in a track.
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub markers: Vec<Marker>,
    /// Milliseconds since 1970
    #[serde(default)]
    pub changed: f64,
    #[serde(default = "always", skip_serializing_if = "yes")]
    pub magnet: bool,
    /// Texts, layers and sounds stay with the moment of the main track that they belong to
    #[serde(default = "always", skip_serializing_if = "yes")]
    pub link: bool,
}
fn flat(v: &[f32; 3]) -> bool { *v == [0.0; 3] }
fn always() -> bool { true }

pub fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_millis() as f64)
}

impl Project {
    pub fn new(name: &str, width: u32, height: u32, fps: f64) -> Self {
        Self {
            app: "vidiem".into(), format: 1, id: new_id(), name: name.into(), width, height, fps, background: "#000000".into(), sources: vec![],
            tracks: vec![Track::new(TrackKind::Main)], markers: vec![], changed: now_ms(), magnet: true, link: true,
        }
    }
    pub fn duration(&self) -> f64 {
        self.tracks.iter().filter_map(|t| t.clips.last()).map(Clip::end).fold(0.0, f64::max)
    }
    /// The tracks that make a sound: not the muted ones, and only the "solo" ones when there are any
    pub fn heard(&self) -> impl Iterator<Item = &Track> { let solo = self.tracks.iter().any(|t| t.solo); self.tracks.iter().filter(move |t| !t.muted && (t.solo || !solo)) }
    pub fn source(&self, id: &str) -> Option<&Source> { self.sources.iter().find(|s| s.id == id) }
    pub fn source_of(&self, c: &Clip) -> Option<&Source> { c.source.as_deref().and_then(|id| self.source(id)) }
    /// Track number and clip number
    pub fn find(&self, id: &str) -> Option<(usize, usize)> {
        self.tracks.iter().enumerate().find_map(|(t, tr)| tr.clips.iter().position(|c| c.id == id).map(|c| (t, c)))
    }
    pub fn clip(&self, id: &str) -> Option<&Clip> { self.find(id).map(|(t, c)| &self.tracks[t].clips[c]) }
    pub fn clip_mut(&mut self, id: &str) -> Option<&mut Clip> { self.find(id).map(|(t, c)| &mut self.tracks[t].clips[c]) }
    pub fn clips(&self) -> impl Iterator<Item = &Clip> { self.tracks.iter().flat_map(|t| &t.clips) }

    /// Reads a saved project and repairs what cannot be right, so that nothing later has to check it again.
    pub fn read(text: &str) -> Result<Self, String> {
        let mut v: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        sane(&mut v);
        let mut p: Project = serde_json::from_value(v).map_err(|e| e.to_string())?;
        if p.app != "vidiem" { return Err("not a ViDiem project".into()); }
        if p.format > 1 { return Err("made by a newer ViDiem".into()); }
        p.repair();
        Ok(p)
    }
    pub fn write(&self) -> String { serde_json::to_string(self).unwrap_or_default() }

    pub fn repair(&mut self) {
        let fine = |v: f64, lo: f64, hi: f64, other: f64| if v.is_finite() { v.clamp(lo, hi) } else { other };
        self.width = self.width.clamp(16, 7680) & !1;
        self.height = self.height.clamp(16, 7680) & !1;
        self.fps = fine(self.fps, 1.0, 240.0, 30.0);
        for s in &mut self.sources { s.duration = fine(s.duration, 0.0, 1e6, 0.0); s.fps = fine(s.fps, 0.0, 1000.0, 0.0); }
        self.markers.retain(|m| m.at.is_finite() && m.at >= 0.0);
        self.markers.sort_by(|a, b| a.at.total_cmp(&b.at));
        let known: std::collections::HashSet<Id> = self.sources.iter().map(|s| s.id.clone()).collect();
        let mut seen = std::collections::HashSet::new();
        for t in &mut self.tracks {
            t.clips.retain(|c| c.start <= LONGEST && c.duration <= LONGEST && c.duration >= MIN_CLIP - EPS && c.start >= 0.0
                && c.source.as_ref().is_none_or(|s| known.contains(s))
                && (c.kind != ClipKind::Text || c.text.is_some()) && (c.kind != ClipKind::Shape || c.shape.is_some())
                && (!matches!(c.kind, ClipKind::Video | ClipKind::Image | ClipKind::Audio) || c.source.is_some()));
            for c in &mut t.clips {
                if !seen.insert(c.id.clone()) { c.id = new_id(); seen.insert(c.id.clone()); }
                c.input = fine(c.input, 0.0, 1e6, 0.0);
                c.speed = fine(c.speed, 0.1, 10.0, 1.0);
                c.volume = fine(c.volume, 0.0, 2.0, 1.0);
                c.opacity = fine(c.opacity, 0.0, 1.0, 1.0);
                c.transform.x = fine(c.transform.x, -3.0, 3.0, 0.0);
                c.transform.y = fine(c.transform.y, -3.0, 3.0, 0.0);
                c.transform.scale = fine(c.transform.scale, 0.01, 20.0, 1.0);
                c.transform.rotation = fine(c.transform.rotation, -3600.0, 3600.0, 0.0);
                c.areas.truncate(MAX_AREAS);
                c.curve.retain(|q| q.at.is_finite() && q.speed.is_finite());
                for v in &mut c.equal { *v = if v.is_finite() { v.clamp(-1.0, 1.0) } else { 0.0 }; }
                if let Some(x) = &mut c.tone { x.repair(); }
                c.words.retain(|w| w.at.is_finite() && w.end.is_finite());
                c.words.sort_by(|a, b| a.at.total_cmp(&b.at));
                for a in &mut c.areas { let l = std::mem::take(&mut a.path); a.follow(l); }
                for q in &mut c.curve { q.speed = q.speed.clamp(0.1, 10.0); }
                c.curve.sort_by(|a, b| a.at.total_cmp(&b.at));
                c.curve.dedup_by(|b, a| b.at - a.at < 1e-3);
                for (k, list) in &mut c.keys {
                    let (lo, hi) = k.limits();
                    list.retain(|q| q.at.is_finite() && q.value.is_finite());
                    for q in list.iter_mut() { q.value = q.value.clamp(lo, hi); }
                    list.sort_by(|a, b| a.at.total_cmp(&b.at));
                }
                c.keys.retain(|_, l| !l.is_empty());
                c.limit_fades();
            }
            t.clips.sort_by(|a, b| a.start.total_cmp(&b.start));
            let mut end = 0.0;
            for c in &mut t.clips { if c.start < end - EPS { c.start = end; } end = c.end(); }
        }
        if !self.tracks.iter().any(|t| t.kind == TrackKind::Main) { self.tracks.insert(0, Track::new(TrackKind::Main)); }
    }
}

/// Longer than eleven days is not a video but a damaged file
const LONGEST: f64 = 1e6;
/// Numbers that no part of a project can have, not even its date, would become endless later
fn sane(v: &mut serde_json::Value) {
    match v {
        serde_json::Value::Number(n) if n.as_f64().is_none_or(|x| x.abs() > 1e15) => *v = 0.into(),
        serde_json::Value::Array(l) => l.iter_mut().for_each(sane),
        serde_json::Value::Object(m) => m.values_mut().for_each(sane),
        _ => {}
    }
}

impl Track {
    pub fn new(kind: TrackKind) -> Self { Self { id: new_id(), kind, clips: vec![], muted: false, hidden: false, locked: false, solo: false } }
}

impl Clip {
    pub fn new(kind: ClipKind, source: Option<&Source>) -> Self {
        let duration = match kind {
            ClipKind::Video | ClipKind::Audio => source.map_or(PHOTO_SECONDS, |s| s.duration.max(MIN_CLIP)),
            ClipKind::Text | ClipKind::Shape => TEXT_SECONDS,
            _ => PHOTO_SECONDS,
        };
        Self {
            id: new_id(), kind, source: source.map(|s| s.id.clone()), name: source.map(|s| s.name.clone()).unwrap_or_default(), start: 0.0, duration: round(duration), input: 0.0, speed: 1.0,
            curve: vec![], reverse: false, volume: 1.0, fade_in: 0.0, fade_out: 0.0, muted: false, pitch: false, duck: None, clean: None, equal: [0.0; 3], voice: None, opacity: 1.0, transform: Transform::default(), crop: None,
            fit: Fit::Contain, blur_back: false, blend: Blend::Normal, colour: Colour::default(), filter: None, tone: None, chroma: None, areas: vec![], effects: vec![], anim_in: None, anim_out: None, transition: None,
            keys: BTreeMap::new(), text: None, shape: None, words: vec![], caption: false, cutout: false, smooth: None, steady: 0.0, group: None, off: false,
        }
    }
    pub fn end(&self) -> f64 { round(self.start + self.duration) }
    pub fn moves(&self) -> bool { matches!(self.kind, ClipKind::Video | ClipKind::Audio) }
    pub fn seen(&self) -> bool { self.kind != ClipKind::Audio }

    fn speed_at(&self, s: f64) -> f64 { speed_on(&self.curve, s) * self.speed }

    /// Where the source is after `dt` seconds of the timeline, counted from second `from` of the source.
    pub fn advance(&self, from: f64, dt: f64) -> f64 {
        if self.curve.is_empty() { return from + dt * self.speed; }
        let (mut s, mut left) = (from, dt.abs());
        let forward = dt >= 0.0;
        for _ in 0..self.curve.len() + 2 {
            let edge = if forward { self.curve.iter().map(|q| q.at).find(|&a| a > s + 1e-9) } else { self.curve.iter().rev().map(|q| q.at).find(|&a| a < s - 1e-9) };
            let v0 = self.speed_at(s);
            let Some(e) = edge else { return s + if forward { left * v0 } else { -left * v0 } };
            let need = segment(v0, self.speed_at(e), (e - s).abs());
            if left < need {
                // dv/ds is constant, so the speed grows with e^(b t)
                let b = (self.speed_at(e) - v0) / (e - s).abs();
                let gone = if b.abs() < 1e-9 { left * v0 } else { v0 * ((b * left).exp() - 1.0) / b };
                return s + if forward { gone } else { -gone };
            }
            left -= need;
            s = e;
        }
        s
    }
    /// How long this stretch of the source lasts on the timeline.
    pub fn lasts(&self, from: f64, to: f64) -> f64 {
        if to <= from { return 0.0; }
        if self.curve.is_empty() { return (to - from) / self.speed; }
        let (mut s, mut sum) = (from, 0.0);
        for e in self.curve.iter().map(|q| q.at).filter(|&a| a > from && a < to).chain([to]) {
            sum += segment(self.speed_at(s), self.speed_at(e), e - s);
            s = e;
        }
        sum
    }
    /// The last second of the source that is used
    pub fn output(&self) -> f64 { self.advance(self.input, self.duration) }
    /// The second of the source that is shown at this second of the timeline.
    pub fn source_time(&self, at: f64) -> f64 {
        let local = at - self.start;
        self.advance(self.input, if self.reverse { self.duration - local } else { local })
    }
    pub fn limit_fades(&mut self) {
        let d = self.duration;
        let ok = |v: f64| if v.is_finite() { round(v.clamp(0.0, d)) } else { 0.0 };
        self.fade_in = ok(self.fade_in);
        self.fade_out = ok(self.fade_out);
        for a in [&mut self.anim_in, &mut self.anim_out].into_iter().flatten() { a.duration = ok(a.duration).max(0.01); }
    }
    pub fn plain(&self, k: KeyProperty) -> f64 {
        match k {
            KeyProperty::X => self.transform.x,
            KeyProperty::Y => self.transform.y,
            KeyProperty::Scale => self.transform.scale,
            KeyProperty::Rotation => self.transform.rotation,
            KeyProperty::Opacity => self.opacity,
            KeyProperty::Volume => self.volume,
        }
    }
    pub fn set_plain(&mut self, k: KeyProperty, v: f64) {
        let (lo, hi) = k.limits();
        let v = round(v.clamp(lo, hi));
        match k {
            KeyProperty::X => self.transform.x = v,
            KeyProperty::Y => self.transform.y = v,
            KeyProperty::Scale => self.transform.scale = v,
            KeyProperty::Rotation => self.transform.rotation = v,
            KeyProperty::Opacity => self.opacity = v,
            KeyProperty::Volume => self.volume = v,
        }
    }
    /// The value of a property at a second of the timeline, with its keys.
    pub fn value(&self, k: KeyProperty, at: f64) -> f64 {
        let Some(list) = self.keys.get(&k).filter(|l| !l.is_empty()) else { return self.plain(k) };
        let local = at - self.start;
        let n = list.partition_point(|q| q.at <= local);
        if n == 0 { return list[0].value; }
        if n == list.len() { return list[n - 1].value; }
        let (a, b) = (&list[n - 1], &list[n]);
        let t = (local - a.at) / (b.at - a.at).max(1e-9);
        a.value + (b.value - a.value) * b.ease.apply(t)
    }
}

impl Ease {
    pub fn apply(self, t: f64) -> f64 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Self::Linear => t,
            Self::Smooth => t * t * (3.0 - 2.0 * t),
            Self::In => t * t * t,
            Self::Out => 1.0 - (1.0 - t).powi(3),
        }
    }
}

fn speed_on(curve: &[SpeedPoint], s: f64) -> f64 {
    let n = curve.partition_point(|q| q.at <= s);
    if curve.is_empty() { return 1.0; }
    if n == 0 { return curve[0].speed; }
    if n == curve.len() { return curve[n - 1].speed; }
    let (a, b) = (curve[n - 1], curve[n]);
    a.speed + (b.speed - a.speed) * (s - a.at) / (b.at - a.at)
}
/// Time to cross `length` while the speed goes evenly from v0 to v1
fn segment(v0: f64, v1: f64, length: f64) -> f64 {
    if (v1 - v0).abs() < 1e-9 * v0.max(1.0) { length / v0 } else { length * (v1 / v0).ln() / (v1 - v0) }
}

/// #rgb, #rrggbb or #rrggbbaa as numbers from 0 to 1
pub fn colour(hex: &str) -> [f32; 4] {
    let h = hex.trim().trim_start_matches('#');
    let digit = |i: usize| h.as_bytes().get(i).and_then(|b| (*b as char).to_digit(16)).unwrap_or(0) as f32;
    match h.len() {
        3 | 4 => [digit(0) / 15.0, digit(1) / 15.0, digit(2) / 15.0, if h.len() == 4 { digit(3) / 15.0 } else { 1.0 }],
        6 | 8 => { let two = |i| (digit(i) * 16.0 + digit(i + 1)) / 255.0; [two(0), two(2), two(4), if h.len() == 8 { two(6) } else { 1.0 }] }
        _ => [0.0, 0.0, 0.0, 1.0],
    }
}
