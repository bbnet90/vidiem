use crate::model::{Colour, TransitionName};

const NEUTRAL: Colour = Colour {
    brightness: 0.0,
    contrast: 0.0,
    saturation: 0.0,
    temperature: 0.0,
    tint: 0.0,
    highlights: 0.0,
    shadows: 0.0,
    sharpen: 0.0,
    blur: 0.0,
    vignette: 0.0,
    grain: 0.0,
};

pub struct Look {
    pub id: &'static str,
    pub name: &'static str,
    pub turkish: &'static str,
    pub group: &'static str,
    pub colour: Colour,
    pub lift: [f32; 3],
    pub gamma: [f32; 3],
    pub gain: [f32; 3],
    pub mono: f32,
}

pub static LOOKS: &[Look] = &[
    // Basic
    Look {
        id: "vivid-day",
        name: "Vivid Day",
        turkish: "Canlı Gün",
        group: "Basic",
        colour: Colour { contrast: 0.14, saturation: 0.24, highlights: -0.06, shadows: 0.1, sharpen: 0.14, ..NEUTRAL },
        lift: [0.0, 0.0, 0.0],
        gamma: [1.0, 1.0, 1.0],
        gain: [1.03, 1.02, 1.01],
        mono: 0.0,
    },
    Look {
        id: "soft-lift",
        name: "Soft Lift",
        turkish: "Yumuşak Açık",
        group: "Basic",
        colour: Colour { brightness: 0.08, contrast: -0.1, shadows: 0.22, highlights: -0.14, saturation: -0.06, ..NEUTRAL },
        lift: [0.03, 0.03, 0.035],
        gamma: [1.0, 1.0, 1.0],
        gain: [1.0, 1.0, 1.0],
        mono: 0.0,
    },
    Look {
        id: "crisp-edge",
        name: "Crisp Edge",
        turkish: "Keskin Net",
        group: "Basic",
        colour: Colour { contrast: 0.22, saturation: 0.06, sharpen: 0.34, highlights: 0.05, shadows: -0.08, ..NEUTRAL },
        lift: [0.0, 0.0, 0.0],
        gamma: [1.0, 1.0, 1.0],
        gain: [1.0, 1.0, 1.0],
        mono: 0.0,
    },
    Look {
        id: "muted-matte",
        name: "Muted Matte",
        turkish: "Soluk Mat",
        group: "Basic",
        colour: Colour { contrast: -0.16, saturation: -0.22, shadows: 0.16, highlights: -0.12, ..NEUTRAL },
        lift: [0.045, 0.042, 0.048],
        gamma: [1.0, 1.0, 1.0],
        gain: [0.94, 0.94, 0.93],
        mono: 0.0,
    },
    // Film
    Look {
        id: "grain-reel",
        name: "Grain Reel",
        turkish: "Grenli Film",
        group: "Film",
        colour: Colour { contrast: 0.12, saturation: -0.08, temperature: 0.08, grain: 0.32, vignette: 0.22, ..NEUTRAL },
        lift: [0.02, 0.015, 0.01],
        gamma: [1.03, 1.01, 0.97],
        gain: [1.04, 1.01, 0.95],
        mono: 0.0,
    },
    Look {
        id: "faded-print",
        name: "Faded Print",
        turkish: "Soluk Baskı",
        group: "Film",
        colour: Colour { contrast: -0.14, saturation: -0.2, temperature: 0.12, grain: 0.22, shadows: 0.18, ..NEUTRAL },
        lift: [0.05, 0.04, 0.032],
        gamma: [1.0, 1.0, 1.0],
        gain: [0.96, 0.93, 0.87],
        mono: 0.0,
    },
    Look {
        id: "halide-warm",
        name: "Halide Warm",
        turkish: "Sıcak Film",
        group: "Film",
        colour: Colour { contrast: 0.18, saturation: 0.1, temperature: 0.18, tint: -0.04, grain: 0.2, vignette: 0.18, ..NEUTRAL },
        lift: [0.015, 0.01, 0.02],
        gamma: [1.05, 1.01, 0.94],
        gain: [1.06, 1.0, 0.92],
        mono: 0.0,
    },
    Look {
        id: "celluloid-cyan",
        name: "Celluloid Cyan",
        turkish: "Soğuk Selüloit",
        group: "Film",
        colour: Colour { contrast: 0.2, saturation: -0.1, temperature: -0.12, tint: -0.08, grain: 0.26, vignette: 0.24, ..NEUTRAL },
        lift: [0.0, 0.028, 0.038],
        gamma: [0.96, 1.01, 1.04],
        gain: [1.02, 0.99, 0.94],
        mono: 0.0,
    },
    // Warm
    Look {
        id: "amber-hour",
        name: "Amber Hour",
        turkish: "Kehribar Saat",
        group: "Warm",
        colour: Colour { temperature: 0.34, tint: 0.06, saturation: 0.14, highlights: 0.08, shadows: 0.08, vignette: 0.15, ..NEUTRAL },
        lift: [0.0, 0.0, 0.0],
        gamma: [1.06, 1.0, 0.9],
        gain: [1.08, 1.0, 0.86],
        mono: 0.0,
    },
    Look {
        id: "apricot-glow",
        name: "Apricot Glow",
        turkish: "Kayısı Işıltısı",
        group: "Warm",
        colour: Colour { brightness: 0.06, temperature: 0.24, tint: 0.12, contrast: -0.06, shadows: 0.15, ..NEUTRAL },
        lift: [0.03, 0.018, 0.01],
        gamma: [1.0, 1.0, 1.0],
        gain: [1.07, 0.98, 0.91],
        mono: 0.0,
    },
    Look {
        id: "copper-dust",
        name: "Copper Dust",
        turkish: "Bakır Tozu",
        group: "Warm",
        colour: Colour { temperature: 0.28, tint: 0.04, contrast: 0.16, saturation: -0.16, grain: 0.18, vignette: 0.28, ..NEUTRAL },
        lift: [0.025, 0.012, 0.005],
        gamma: [1.05, 0.98, 0.91],
        gain: [1.0, 1.0, 1.0],
        mono: 0.0,
    },
    Look {
        id: "honey-fade",
        name: "Honey Fade",
        turkish: "Bal Solgunluğu",
        group: "Warm",
        colour: Colour { brightness: 0.05, contrast: -0.12, temperature: 0.22, saturation: 0.04, highlights: -0.1, ..NEUTRAL },
        lift: [0.04, 0.032, 0.012],
        gamma: [1.0, 1.0, 1.0],
        gain: [1.05, 1.01, 0.88],
        mono: 0.0,
    },
    // Cold
    Look {
        id: "glacier-air",
        name: "Glacier Air",
        turkish: "Buzul Havası",
        group: "Cold",
        colour: Colour { temperature: -0.3, tint: -0.05, brightness: 0.06, contrast: 0.08, saturation: -0.1, sharpen: 0.12, ..NEUTRAL },
        lift: [0.0, 0.0, 0.0],
        gamma: [0.94, 1.0, 1.08],
        gain: [0.94, 1.01, 1.08],
        mono: 0.0,
    },
    Look {
        id: "slate-mist",
        name: "Slate Mist",
        turkish: "Kurşuni Sis",
        group: "Cold",
        colour: Colour { temperature: -0.2, contrast: -0.08, saturation: -0.34, shadows: 0.14, highlights: -0.12, ..NEUTRAL },
        lift: [0.02, 0.028, 0.042],
        gamma: [1.0, 1.0, 1.0],
        gain: [0.92, 0.95, 1.0],
        mono: 0.0,
    },
    Look {
        id: "fjord-blue",
        name: "Fjord Blue",
        turkish: "Fiyort Mavisi",
        group: "Cold",
        colour: Colour { temperature: -0.36, tint: 0.04, contrast: 0.2, saturation: 0.08, vignette: 0.2, ..NEUTRAL },
        lift: [0.0, 0.014, 0.036],
        gamma: [0.92, 0.98, 1.07],
        gain: [0.95, 1.0, 1.09],
        mono: 0.0,
    },
    Look {
        id: "winter-glass",
        name: "Winter Glass",
        turkish: "Kış Camı",
        group: "Cold",
        colour: Colour { temperature: -0.24, tint: -0.08, brightness: 0.08, contrast: 0.14, highlights: 0.1, sharpen: 0.18, ..NEUTRAL },
        lift: [0.0, 0.0, 0.0],
        gamma: [1.0, 1.0, 1.0],
        gain: [0.93, 1.0, 1.06],
        mono: 0.0,
    },
    // Mono
    Look {
        id: "silver-tone",
        name: "Silver Tone",
        turkish: "Gümüş Ton",
        group: "Mono",
        colour: Colour { contrast: 0.16, highlights: 0.06, shadows: -0.04, grain: 0.12, ..NEUTRAL },
        lift: [0.0, 0.0, 0.0],
        gamma: [1.0, 1.0, 1.0],
        gain: [1.0, 1.0, 1.0],
        mono: 1.0,
    },
    Look {
        id: "ink-noir",
        name: "Ink Noir",
        turkish: "Kara Noir",
        group: "Mono",
        colour: Colour { contrast: 0.42, brightness: -0.08, shadows: -0.24, highlights: 0.14, vignette: 0.36, grain: 0.24, ..NEUTRAL },
        lift: [-0.02, -0.02, -0.02],
        gamma: [1.0, 1.0, 1.0],
        gain: [1.0, 1.0, 1.0],
        mono: 1.0,
    },
    Look {
        id: "graphite-soft",
        name: "Graphite Soft",
        turkish: "Yumuşak Grafit",
        group: "Mono",
        colour: Colour { contrast: -0.14, shadows: 0.2, highlights: -0.16, grain: 0.18, ..NEUTRAL },
        lift: [0.04, 0.04, 0.045],
        gamma: [1.0, 1.0, 1.0],
        gain: [0.94, 0.94, 0.96],
        mono: 1.0,
    },
    Look {
        id: "platinum-warm",
        name: "Platinum Warm",
        turkish: "Sıcak Platin",
        group: "Mono",
        colour: Colour { contrast: 0.12, vignette: 0.18, grain: 0.16, ..NEUTRAL },
        lift: [0.02, 0.015, 0.008],
        gamma: [1.03, 1.0, 0.95],
        gain: [1.04, 1.0, 0.94],
        mono: 1.0,
    },
    // Mood
    Look {
        id: "velvet-dusk",
        name: "Velvet Dusk",
        turkish: "Kadife Akşam",
        group: "Mood",
        colour: Colour { contrast: 0.22, brightness: -0.06, temperature: -0.16, tint: 0.2, saturation: 0.12, vignette: 0.34, ..NEUTRAL },
        lift: [0.02, 0.004, 0.04],
        gamma: [1.02, 0.96, 1.05],
        gain: [1.04, 0.95, 1.06],
        mono: 0.0,
    },
    Look {
        id: "moss-shade",
        name: "Moss Shade",
        turkish: "Yosun Gölgesi",
        group: "Mood",
        colour: Colour { contrast: 0.14, saturation: -0.22, temperature: -0.06, tint: -0.22, shadows: -0.08, vignette: 0.3, ..NEUTRAL },
        lift: [0.005, 0.022, 0.012],
        gamma: [0.96, 1.02, 0.95],
        gain: [0.94, 0.98, 0.9],
        mono: 0.0,
    },
    Look {
        id: "neon-rain",
        name: "Neon Rain",
        turkish: "Neon Yağmur",
        group: "Mood",
        colour: Colour { contrast: 0.28, saturation: 0.28, temperature: -0.22, tint: 0.24, highlights: 0.12, vignette: 0.28, ..NEUTRAL },
        lift: [0.008, 0.02, 0.045],
        gamma: [1.0, 1.0, 1.0],
        gain: [1.06, 0.94, 1.12],
        mono: 0.0,
    },
    Look {
        id: "ember-night",
        name: "Ember Night",
        turkish: "Kor Gece",
        group: "Mood",
        colour: Colour { brightness: -0.12, contrast: 0.3, temperature: 0.26, tint: 0.08, shadows: -0.18, vignette: 0.42, grain: 0.2, ..NEUTRAL },
        lift: [0.025, 0.006, 0.0],
        gamma: [1.06, 0.96, 0.88],
        gain: [1.1, 0.95, 0.84],
        mono: 0.0,
    },
];

pub fn look(id: &str) -> Option<&'static Look> {
    LOOKS.iter().find(|l| l.id == id)
}

pub struct EffectKind {
    pub id: &'static str,
    pub name: &'static str,
    pub turkish: &'static str,
    pub group: &'static str,
    pub default: f32,
}

pub static EFFECTS: &[EffectKind] = &[
    EffectKind { id: "glow", name: "Glow", turkish: "Parıltı", group: "Light", default: 0.5 },
    EffectKind { id: "tilt-shift", name: "Tilt Shift", turkish: "Minyatür Odak", group: "Frame", default: 0.5 },
    EffectKind { id: "vhs", name: "VHS", turkish: "VHS", group: "Retro", default: 0.5 },
    EffectKind { id: "glitch", name: "Glitch", turkish: "Bozulma", group: "Retro", default: 0.5 },
    EffectKind { id: "rgb-split", name: "RGB Split", turkish: "Renk Ayrışması", group: "Retro", default: 0.45 },
    EffectKind { id: "pixelate", name: "Pixelate", turkish: "Pikselleştirme", group: "Art", default: 0.5 },
    EffectKind { id: "shake", name: "Shake", turkish: "Titreme", group: "Motion", default: 0.45 },
    EffectKind { id: "zoom-pulse", name: "Zoom Pulse", turkish: "Yakınlaşma Ritmi", group: "Motion", default: 0.5 },
    EffectKind { id: "flash", name: "Flash", turkish: "Flaş", group: "Light", default: 0.5 },
    EffectKind { id: "strobe", name: "Strobe", turkish: "Çakar", group: "Light", default: 0.45 },
    EffectKind { id: "old-film", name: "Old Film", turkish: "Eski Film", group: "Retro", default: 0.55 },
    EffectKind { id: "halftone", name: "Halftone", turkish: "Tram Baskı", group: "Art", default: 0.5 },
    EffectKind { id: "edges", name: "Edges", turkish: "Kenar Çizimi", group: "Art", default: 0.55 },
    EffectKind { id: "posterize", name: "Posterize", turkish: "Poster", group: "Art", default: 0.5 },
    EffectKind { id: "invert", name: "Invert", turkish: "Ters Renk", group: "Art", default: 0.5 },
    EffectKind { id: "duotone", name: "Duotone", turkish: "Çift Ton", group: "Art", default: 0.65 },
    EffectKind { id: "wave", name: "Wave", turkish: "Dalga", group: "Motion", default: 0.45 },
    EffectKind { id: "fisheye", name: "Fisheye", turkish: "Balıkgözü", group: "Frame", default: 0.5 },
    EffectKind { id: "light-leak", name: "Light Leak", turkish: "Işık Sızıntısı", group: "Light", default: 0.5 },
    EffectKind { id: "scanlines", name: "Scanlines", turkish: "Tarama Çizgileri", group: "Retro", default: 0.5 },
    EffectKind { id: "night-vision", name: "Night Vision", turkish: "Gece Görüşü", group: "Retro", default: 0.65 },
    EffectKind { id: "thermal", name: "Thermal", turkish: "Termal", group: "Art", default: 0.7 },
    EffectKind { id: "mirror", name: "Mirror", turkish: "Ayna", group: "Frame", default: 0.5 },
    EffectKind { id: "kaleidoscope", name: "Kaleidoscope", turkish: "Kaleydoskop", group: "Frame", default: 0.5 },
    EffectKind { id: "sketch", name: "Sketch", turkish: "Karakalem", group: "Art", default: 0.65 },
    EffectKind { id: "rain", name: "Rain", turkish: "Yağmur", group: "Weather", default: 0.5 },
    EffectKind { id: "snow", name: "Snow", turkish: "Kar", group: "Weather", default: 0.5 },
    EffectKind { id: "sparkles", name: "Sparkles", turkish: "Işıltılar", group: "Light", default: 0.5 },
    EffectKind { id: "spotlight", name: "Spotlight", turkish: "Spot Işık", group: "Light", default: 0.55 },
    EffectKind { id: "letterbox", name: "Letterbox", turkish: "Sinema Bandı", group: "Frame", default: 0.5 },
];

pub static TRANSITIONS: &[(TransitionName, &'static str, &'static str)] = &[
    (TransitionName::Dissolve, "Dissolve", "Erime"),
    (TransitionName::FadeBlack, "Fade Black", "Siyaha Geçiş"),
    (TransitionName::FadeWhite, "Fade White", "Beyaza Geçiş"),
    (TransitionName::SlideLeft, "Slide Left", "Sola Kaydır"),
    (TransitionName::SlideRight, "Slide Right", "Sağa Kaydır"),
    (TransitionName::SlideUp, "Slide Up", "Yukarı Kaydır"),
    (TransitionName::WipeLeft, "Wipe Left", "Sola Sil"),
    (TransitionName::WipeRight, "Wipe Right", "Sağa Sil"),
    (TransitionName::Zoom, "Zoom", "Yakınlaş"),
    (TransitionName::Blur, "Blur", "Bulanık"),
    (TransitionName::Circle, "Circle", "Daire"),
    (TransitionName::Glitch, "Glitch", "Bozulma"),
    (TransitionName::SlideDown, "Slide Down", "Aşağı Kaydır"),
    (TransitionName::WipeUp, "Wipe Up", "Yukarı Sil"),
    (TransitionName::WipeDown, "Wipe Down", "Aşağı Sil"),
    (TransitionName::Spin, "Spin", "Döndür"),
    (TransitionName::Pixels, "Pixels", "Pikseller"),
    (TransitionName::Blinds, "Blinds", "Panjur"),
    (TransitionName::Clock, "Clock", "Saat"),
    (TransitionName::Ripple, "Ripple", "Dalga"),
    (TransitionName::Burn, "Burn", "Yanık"),
    (TransitionName::Split, "Split", "Bölünme"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn unique_ids_and_counts() {
        let mut look_ids = HashSet::new();
        for l in LOOKS {
            assert!(look_ids.insert(l.id), "duplicate look id: {}", l.id);
        }

        let mut effect_ids = HashSet::new();
        for e in EFFECTS {
            assert!(effect_ids.insert(e.id), "duplicate effect id: {}", e.id);
        }
        assert_eq!(EFFECTS.len(), 30);

        assert_eq!(TRANSITIONS.len(), 22);
    }

    #[test]
    fn looks_found_by_id() {
        for l in LOOKS {
            let found = look(l.id).expect("look should be found");
            assert_eq!(found.id, l.id);
            assert_eq!(found.name, l.name);
        }
        assert!(look("does-not-exist").is_none());
    }
}
