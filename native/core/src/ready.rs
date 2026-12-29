use crate::model::*;

pub struct ReadyTitle {
    pub id: &'static str,
    pub name: &'static str,
    pub turkish: &'static str,
    pub make: fn() -> (TextStyle, Option<Animation>, Option<Animation>, f64),
}

fn plain_title() -> (TextStyle, Option<Animation>, Option<Animation>, f64) {
    (
        TextStyle {
            content: "Başlık Buraya".into(),
            font: "Inter".into(),
            size: 0.085,
            colour: "#ffffff".into(),
            bold: true,
            shadow: Some(Shadow { colour: "#00000080".into(), blur: 0.015, x: 0.0, y: 0.004 }),
            ..TextStyle::default()
        },
        Some(Animation { name: AnimationName::Fade, duration: 0.45 }),
        Some(Animation { name: AnimationName::Fade, duration: 0.35 }),
        0.0,
    )
}

fn lower_third() -> (TextStyle, Option<Animation>, Option<Animation>, f64) {
    (
        TextStyle {
            content: "Deniz Yılmaz\nYönetmen".into(),
            font: "Montserrat".into(),
            size: 0.048,
            colour: "#ffffff".into(),
            bold: true,
            align: Align::Left,
            line_height: 1.25,
            back: Some(TextBox { colour: "#111827cc".into(), padding: 0.022, radius: 0.012 }),
            max_width: 0.65,
            ..TextStyle::default()
        },
        Some(Animation { name: AnimationName::SlideLeft, duration: 0.45 }),
        Some(Animation { name: AnimationName::SlideLeft, duration: 0.35 }),
        0.32,
    )
}

fn bold_pop() -> (TextStyle, Option<Animation>, Option<Animation>, f64) {
    (
        TextStyle {
            content: "HEMEN İZLE".into(),
            font: "Bebas Neue".into(),
            size: 0.14,
            colour: "#ffeb3b".into(),
            bold: true,
            letter_spacing: 0.04,
            outline: Some(Outline { colour: "#111111".into(), width: 0.009 }),
            shadow: Some(Shadow { colour: "#000000aa".into(), blur: 0.008, x: 0.006, y: 0.008 }),
            ..TextStyle::default()
        },
        Some(Animation { name: AnimationName::Pop, duration: 0.35 }),
        Some(Animation { name: AnimationName::ZoomOut, duration: 0.25 }),
        0.0,
    )
}

fn neon() -> (TextStyle, Option<Animation>, Option<Animation>, f64) {
    (
        TextStyle {
            content: "GECE IŞIĞI".into(),
            font: "Montserrat".into(),
            size: 0.095,
            colour: "#e0f7ff".into(),
            bold: true,
            letter_spacing: 0.08,
            outline: Some(Outline { colour: "#00e5ff".into(), width: 0.005 }),
            shadow: Some(Shadow { colour: "#00e5ffcc".into(), blur: 0.045, x: 0.0, y: 0.0 }),
            ..TextStyle::default()
        },
        Some(Animation { name: AnimationName::Blur, duration: 0.5 }),
        Some(Animation { name: AnimationName::Fade, duration: 0.4 }),
        0.0,
    )
}

fn outline_only() -> (TextStyle, Option<Animation>, Option<Animation>, f64) {
    (
        TextStyle {
            content: "ÇİZGİ".into(),
            font: "Bebas Neue".into(),
            size: 0.17,
            colour: "#ffffff00".into(),
            bold: true,
            letter_spacing: 0.06,
            outline: Some(Outline { colour: "#ffffff".into(), width: 0.007 }),
            ..TextStyle::default()
        },
        Some(Animation { name: AnimationName::ZoomIn, duration: 0.5 }),
        Some(Animation { name: AnimationName::Fade, duration: 0.35 }),
        0.0,
    )
}

fn caption_box() -> (TextStyle, Option<Animation>, Option<Animation>, f64) {
    (
        TextStyle {
            content: "Kısa ve net bir açıklama".into(),
            font: "Inter".into(),
            size: 0.046,
            colour: "#111111".into(),
            bold: true,
            back: Some(TextBox { colour: "#fffffff0".into(), padding: 0.018, radius: 0.014 }),
            max_width: 0.8,
            ..TextStyle::default()
        },
        Some(Animation { name: AnimationName::SlideUp, duration: 0.35 }),
        Some(Animation { name: AnimationName::Fade, duration: 0.25 }),
        0.34,
    )
}

fn handwriting() -> (TextStyle, Option<Animation>, Option<Animation>, f64) {
    (
        TextStyle {
            content: "Güzel Günler".into(),
            font: "Pacifico".into(),
            size: 0.098,
            colour: "#fff5e4".into(),
            bold: false,
            line_height: 1.3,
            shadow: Some(Shadow { colour: "#2b191099".into(), blur: 0.02, x: 0.003, y: 0.005 }),
            ..TextStyle::default()
        },
        Some(Animation { name: AnimationName::Fade, duration: 0.6 }),
        Some(Animation { name: AnimationName::Blur, duration: 0.45 }),
        -0.02,
    )
}

fn cinematic_wide() -> (TextStyle, Option<Animation>, Option<Animation>, f64) {
    (
        TextStyle {
            content: "YENİ BAŞLANGIÇ".into(),
            font: "Montserrat".into(),
            size: 0.056,
            colour: "#f8fafc".into(),
            bold: false,
            letter_spacing: 0.28,
            shadow: Some(Shadow { colour: "#00000090".into(), blur: 0.022, x: 0.0, y: 0.0 }),
            max_width: 0.94,
            ..TextStyle::default()
        },
        Some(Animation { name: AnimationName::Blur, duration: 0.75 }),
        Some(Animation { name: AnimationName::Fade, duration: 0.65 }),
        0.0,
    )
}

fn typewriter() -> (TextStyle, Option<Animation>, Option<Animation>, f64) {
    (
        TextStyle {
            content: "14 Ekim 2026, İstanbul".into(),
            font: "Special Elite".into(),
            size: 0.054,
            colour: "#f4ede1".into(),
            bold: false,
            letter_spacing: 0.02,
            shadow: Some(Shadow { colour: "#000000b0".into(), blur: 0.012, x: 0.002, y: 0.003 }),
            ..TextStyle::default()
        },
        Some(Animation { name: AnimationName::Typewriter, duration: 1.2 }),
        Some(Animation { name: AnimationName::Fade, duration: 0.35 }),
        0.26,
    )
}

fn sticker() -> (TextStyle, Option<Animation>, Option<Animation>, f64) {
    (
        TextStyle {
            content: "HARİKA!".into(),
            font: "Montserrat".into(),
            size: 0.088,
            colour: "#111827".into(),
            bold: true,
            letter_spacing: 0.02,
            outline: Some(Outline { colour: "#ffffff".into(), width: 0.012 }),
            back: Some(TextBox { colour: "#ffd166".into(), padding: 0.02, radius: 0.03 }),
            shadow: Some(Shadow { colour: "#00000066".into(), blur: 0.016, x: 0.0, y: 0.008 }),
            ..TextStyle::default()
        },
        Some(Animation { name: AnimationName::Pop, duration: 0.35 }),
        Some(Animation { name: AnimationName::ZoomOut, duration: 0.25 }),
        -0.18,
    )
}

fn news_bar() -> (TextStyle, Option<Animation>, Option<Animation>, f64) {
    (
        TextStyle {
            content: "SON DAKİKA: Yeni bölüm yayında".into(),
            font: "Inter".into(),
            size: 0.042,
            colour: "#ffffff".into(),
            bold: true,
            align: Align::Left,
            letter_spacing: 0.03,
            back: Some(TextBox { colour: "#d90429ee".into(), padding: 0.02, radius: 0.004 }),
            max_width: 0.92,
            ..TextStyle::default()
        },
        Some(Animation { name: AnimationName::SlideRight, duration: 0.4 }),
        Some(Animation { name: AnimationName::SlideLeft, duration: 0.35 }),
        0.4,
    )
}

fn quote() -> (TextStyle, Option<Animation>, Option<Animation>, f64) {
    (
        TextStyle {
            content: "“Az, çoğu zaman daha çoktur.”".into(),
            font: "Playfair Display".into(),
            size: 0.068,
            colour: "#faf7f2".into(),
            bold: false,
            italic: true,
            line_height: 1.35,
            shadow: Some(Shadow { colour: "#00000088".into(), blur: 0.018, x: 0.0, y: 0.004 }),
            max_width: 0.78,
            ..TextStyle::default()
        },
        Some(Animation { name: AnimationName::Fade, duration: 0.65 }),
        Some(Animation { name: AnimationName::Fade, duration: 0.5 }),
        0.0,
    )
}

fn sale() -> (TextStyle, Option<Animation>, Option<Animation>, f64) {
    (
        TextStyle {
            content: "%50 İNDİRİM".into(),
            font: "Bebas Neue".into(),
            size: 0.135,
            colour: "#ffffff".into(),
            bold: true,
            letter_spacing: 0.04,
            back: Some(TextBox { colour: "#e63946".into(), padding: 0.022, radius: 0.014 }),
            shadow: Some(Shadow { colour: "#00000088".into(), blur: 0.02, x: 0.0, y: 0.008 }),
            ..TextStyle::default()
        },
        Some(Animation { name: AnimationName::Pop, duration: 0.32 }),
        Some(Animation { name: AnimationName::SlideDown, duration: 0.3 }),
        0.0,
    )
}

fn soft_shadow() -> (TextStyle, Option<Animation>, Option<Animation>, f64) {
    (
        TextStyle {
            content: "Sessiz Anlar".into(),
            font: "Playfair Display".into(),
            size: 0.088,
            colour: "#ffffff".into(),
            bold: true,
            shadow: Some(Shadow { colour: "#000000aa".into(), blur: 0.036, x: 0.0, y: 0.012 }),
            ..TextStyle::default()
        },
        Some(Animation { name: AnimationName::SlideUp, duration: 0.55 }),
        Some(Animation { name: AnimationName::Fade, duration: 0.45 }),
        0.0,
    )
}

fn retro_80s() -> (TextStyle, Option<Animation>, Option<Animation>, f64) {
    (
        TextStyle {
            content: "RETRO 80".into(),
            font: "Montserrat".into(),
            size: 0.12,
            colour: "#ff6ec7".into(),
            bold: true,
            italic: true,
            letter_spacing: 0.09,
            outline: Some(Outline { colour: "#38f9ff".into(), width: 0.007 }),
            shadow: Some(Shadow { colour: "#5f0f99cc".into(), blur: 0.028, x: 0.007, y: 0.01 }),
            ..TextStyle::default()
        },
        Some(Animation { name: AnimationName::ZoomIn, duration: 0.45 }),
        Some(Animation { name: AnimationName::Blur, duration: 0.35 }),
        0.0,
    )
}

fn minimal_small() -> (TextStyle, Option<Animation>, Option<Animation>, f64) {
    (
        TextStyle {
            content: "kısa not".into(),
            font: "Inter".into(),
            size: 0.032,
            colour: "#f1f5f9".into(),
            bold: false,
            letter_spacing: 0.16,
            shadow: Some(Shadow { colour: "#00000080".into(), blur: 0.01, x: 0.0, y: 0.002 }),
            ..TextStyle::default()
        },
        Some(Animation { name: AnimationName::Fade, duration: 0.5 }),
        Some(Animation { name: AnimationName::Fade, duration: 0.4 }),
        0.38,
    )
}

fn big_number() -> (TextStyle, Option<Animation>, Option<Animation>, f64) {
    (
        TextStyle {
            content: "01".into(),
            font: "Bebas Neue".into(),
            size: 0.26,
            colour: "#ffffff".into(),
            bold: true,
            letter_spacing: 0.02,
            shadow: Some(Shadow { colour: "#00000099".into(), blur: 0.028, x: 0.0, y: 0.01 }),
            ..TextStyle::default()
        },
        Some(Animation { name: AnimationName::Pop, duration: 0.4 }),
        Some(Animation { name: AnimationName::Fade, duration: 0.3 }),
        0.0,
    )
}

fn subtitle_yellow() -> (TextStyle, Option<Animation>, Option<Animation>, f64) {
    (
        TextStyle {
            content: "Bu sahne her şeyi değiştiriyor.".into(),
            font: "Inter".into(),
            size: 0.046,
            colour: "#ffe600".into(),
            bold: true,
            outline: Some(Outline { colour: "#000000".into(), width: 0.005 }),
            shadow: Some(Shadow { colour: "#000000cc".into(), blur: 0.01, x: 0.0, y: 0.003 }),
            highlight: Some("#ffffff".into()),
            max_width: 0.84,
            ..TextStyle::default()
        },
        Some(Animation { name: AnimationName::Fade, duration: 0.2 }),
        Some(Animation { name: AnimationName::Fade, duration: 0.2 }),
        0.38,
    )
}

fn gradient_glow() -> (TextStyle, Option<Animation>, Option<Animation>, f64) {
    (
        TextStyle {
            content: "HAYAL ET".into(),
            font: "Montserrat".into(),
            size: 0.11,
            colour: "#ffd8f0".into(),
            bold: true,
            letter_spacing: 0.1,
            outline: Some(Outline { colour: "#ff7a59".into(), width: 0.004 }),
            shadow: Some(Shadow { colour: "#ff4db8cc".into(), blur: 0.05, x: 0.0, y: 0.0 }),
            ..TextStyle::default()
        },
        Some(Animation { name: AnimationName::Blur, duration: 0.55 }),
        Some(Animation { name: AnimationName::Fade, duration: 0.45 }),
        0.0,
    )
}

fn chapter() -> (TextStyle, Option<Animation>, Option<Animation>, f64) {
    (
        TextStyle {
            content: "BÖLÜM 1\nYolculuk Başlıyor".into(),
            font: "Playfair Display".into(),
            size: 0.068,
            colour: "#f8f4ec".into(),
            bold: true,
            align: Align::Left,
            line_height: 1.25,
            letter_spacing: 0.03,
            shadow: Some(Shadow { colour: "#00000099".into(), blur: 0.022, x: 0.0, y: 0.005 }),
            max_width: 0.72,
            ..TextStyle::default()
        },
        Some(Animation { name: AnimationName::SlideUp, duration: 0.6 }),
        Some(Animation { name: AnimationName::Fade, duration: 0.45 }),
        -0.06,
    )
}

pub static TITLES: &[ReadyTitle] = &[
    ReadyTitle { id: "plain-title", name: "Plain Title", turkish: "Sade Başlık", make: plain_title },
    ReadyTitle { id: "lower-third", name: "Lower Third", turkish: "Alt Bant", make: lower_third },
    ReadyTitle { id: "bold-pop", name: "Bold Pop", turkish: "Güçlü Vurgu", make: bold_pop },
    ReadyTitle { id: "neon", name: "Neon", turkish: "Neon", make: neon },
    ReadyTitle { id: "outline-only", name: "Outline Only", turkish: "Sadece Çerçeve", make: outline_only },
    ReadyTitle { id: "caption-box", name: "Caption Box", turkish: "Kutulu Yazı", make: caption_box },
    ReadyTitle { id: "handwriting", name: "Handwriting", turkish: "El Yazısı", make: handwriting },
    ReadyTitle { id: "cinematic-wide", name: "Cinematic Wide", turkish: "Sinematik Geniş", make: cinematic_wide },
    ReadyTitle { id: "typewriter", name: "Typewriter", turkish: "Daktilo", make: typewriter },
    ReadyTitle { id: "sticker", name: "Sticker", turkish: "Çıkartma", make: sticker },
    ReadyTitle { id: "news-bar", name: "News Bar", turkish: "Haber Bandı", make: news_bar },
    ReadyTitle { id: "quote", name: "Quote", turkish: "Alıntı", make: quote },
    ReadyTitle { id: "sale", name: "Sale", turkish: "İndirim", make: sale },
    ReadyTitle { id: "soft-shadow", name: "Soft Shadow", turkish: "Yumuşak Gölge", make: soft_shadow },
    ReadyTitle { id: "retro-80s", name: "Retro 80s", turkish: "80'ler Retro", make: retro_80s },
    ReadyTitle { id: "minimal-small", name: "Minimal Small", turkish: "Minimal Küçük", make: minimal_small },
    ReadyTitle { id: "big-number", name: "Big Number", turkish: "Büyük Sayı", make: big_number },
    ReadyTitle { id: "subtitle-yellow", name: "Subtitle Yellow", turkish: "Sarı Altyazı", make: subtitle_yellow },
    ReadyTitle { id: "gradient-glow", name: "Gradient Glow", turkish: "Renkli Işıltı", make: gradient_glow },
    ReadyTitle { id: "chapter", name: "Chapter", turkish: "Bölüm", make: chapter },
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn titles_valid_and_unique() {
        let allowed_fonts = [
            "Inter",
            "Bebas Neue",
            "Pacifico",
            "Playfair Display",
            "Special Elite",
            "Montserrat",
        ];
        let mut ids = HashSet::new();
        assert_eq!(TITLES.len(), 20);
        for title in TITLES {
            assert!(ids.insert(title.id), "duplicate title id: {}", title.id);
            let (style, _anim_in, _anim_out, y) = (title.make)();
            assert!(
                (0.02..=0.3).contains(&style.size),
                "size out of range for {}: {}",
                title.id,
                style.size
            );
            assert!((-0.5..=0.5).contains(&y), "y out of range for {}: {}", title.id, y);
            assert!(
                allowed_fonts.contains(&style.font.as_str()),
                "font not allowed for {}: {}",
                title.id,
                style.font
            );
            if title.id == "outline-only" {
                assert_eq!(style.colour, "#ffffff00");
                assert!(style.outline.is_some());
            }
        }
    }
}
