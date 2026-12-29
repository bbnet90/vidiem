//! Titles and shapes, drawn by the processor into small pictures with exact outlines.
use crate::compositor::Raster;
use cosmic_text as ct;
use parking_lot::Mutex;
use std::sync::OnceLock;
use tiny_skia as sk;
use vidiem_core::model::*;

struct Tools { fonts: ct::FontSystem, cache: ct::SwashCache }
fn tools() -> &'static Mutex<Tools> {
    static T: OnceLock<Mutex<Tools>> = OnceLock::new();
    T.get_or_init(|| {
        let mut fonts = ct::FontSystem::new();
        for f in [&include_bytes!("../../fonts/Inter.ttf")[..], include_bytes!("../../fonts/BebasNeue-Regular.ttf"), include_bytes!("../../fonts/Pacifico-Regular.ttf"), include_bytes!("../../fonts/PlayfairDisplay.ttf"),
            include_bytes!("../../fonts/SpecialElite-Regular.ttf"), include_bytes!("../../fonts/Montserrat.ttf"), include_bytes!("../../fonts/Bangers-Regular.ttf"), include_bytes!("../../fonts/Caveat.ttf")] { fonts.db_mut().load_font_data(f.to_vec()); }
        Mutex::new(Tools { fonts, cache: ct::SwashCache::new() })
    })
}
/// Loads the fonts now, so that the first title does not wait for them
pub fn warm() { tools(); }
/// Names of all fonts on this computer, in order, with the bundled ones first
pub fn families() -> Vec<String> {
    let t = tools().lock();
    let mut v: Vec<String> = t.fonts.db().faces().filter_map(|f| f.families.first().map(|n| n.0.clone())).collect();
    v.sort_unstable();
    v.dedup();
    let own = ["Inter", "Montserrat", "Bebas Neue", "Bangers", "Playfair Display", "Special Elite", "Pacifico", "Caveat"];
    own.iter().map(|s| s.to_string()).chain(v.into_iter().filter(|n| !own.contains(&n.as_str()) && !n.starts_with('.') && !n.starts_with("Noto Sans "))).collect()
}

fn paint(c: [f32; 4]) -> sk::Paint<'static> {
    let mut p = sk::Paint { anti_alias: true, ..Default::default() };
    p.set_color(sk::Color::from_rgba(c[0], c[1], c[2], c[3]).unwrap_or(sk::Color::BLACK));
    p
}
fn round_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<sk::Path> {
    let r = r.clamp(0.0, w.min(h) / 2.0);
    let k = r * 0.5523;
    let mut p = sk::PathBuilder::new();
    p.move_to(x + r, y);
    p.line_to(x + w - r, y);
    p.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    p.line_to(x + w, y + h - r);
    p.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    p.line_to(x + r, y + h);
    p.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    p.line_to(x, y + r);
    p.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    p.close();
    p.finish()
}
/// Three box blurs are nearly a gaussian one.
fn soften(data: &mut [u8], w: usize, h: usize, sigma: f32) {
    if sigma < 0.3 { return; }
    let r = ((sigma * sigma * 4.0 + 1.0).sqrt() / 2.0 - 0.5).round().max(1.0) as usize;
    let mut line = vec![0u8; w.max(h)];
    let mut run = |data: &mut [u8], start: usize, step: usize, n: usize| {
        for i in 0..n { line[i] = data[start + i * step]; }
        let size = (2 * r + 1) as u32;
        let mut sum: u32 = (0..=r.min(n - 1)).map(|i| line[i] as u32).sum();
        for i in 0..n {
            data[start + i * step] = ((sum + size / 2) / size) as u8;
            if i + r + 1 < n { sum += line[i + r + 1] as u32; }
            if i >= r { sum -= line[i - r] as u32; }
        }
    };
    for _ in 0..3 {
        for y in 0..h { run(data, y * w, 1, w); }
        for x in 0..w { run(data, x, w, h); }
    }
}

/// What a title looks like at one moment
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Moment { /** Letters that are seen, for the typewriter */ pub letters: usize, /** Words that were said */ pub said: usize }

const LIMIT: f32 = 8192.0;

/// `w` and `h`: the whole picture in pixels; `sharp`: more pixels for titles that are enlarged. A title of the same style has the same size at every moment.
pub fn title(s: &TextStyle, words: &[Word], w: f32, h: f32, sharp: f32, now: Moment) -> Raster {
    let mut tools = tools().lock();
    let Tools { fonts, cache } = &mut *tools;
    let size = (s.size * h * sharp).clamp(2.0, 1500.0);
    let step = size * s.line_height.clamp(0.5, 4.0);
    let style = ct::Attrs::new().family(ct::Family::Name(&s.font)).weight(if s.bold { ct::Weight::BOLD } else { ct::Weight::NORMAL }).style(if s.italic { ct::Style::Italic } else { ct::Style::Normal })
        .letter_spacing(s.letter_spacing).cache_key_flags(ct::CacheKeyFlags::DISABLE_HINTING);
    let mut b = ct::Buffer::new(fonts, ct::Metrics::new(size, step));
    let align = match s.align { Align::Left => ct::Align::Left, Align::Center => ct::Align::Center, Align::Right => ct::Align::Right };
    let most = (s.max_width.clamp(0.05, 3.0) * w * sharp).min(LIMIT);
    b.set_wrap(ct::Wrap::WordOrGlyph);
    b.set_size(Some(most), None);
    b.set_text(&s.content, &style, ct::Shaping::Advanced, Some(align));
    b.shape_until_scroll(fonts, false);
    // A font without a bold cut would be replaced by another one: its normal cut is made thicker instead
    let own = |b: &ct::Buffer, fonts: &ct::FontSystem| b.layout_runs().flat_map(|r| r.glyphs).any(|g| fonts.db().face(g.font_id).is_some_and(|f| f.families.iter().any(|n| n.0 == s.font)));
    let mut thicker = 0.0;
    if !own(&b, fonts) {
        b.set_text(&s.content, &style.clone().weight(ct::Weight::NORMAL).style(ct::Style::Normal), ct::Shaping::Advanced, Some(align));
        b.shape_until_scroll(fonts, false);
        if s.bold { thicker = size * 0.03; }
    }
    let (mut left, mut right, mut lines) = (f32::MAX, f32::MIN, 0.0f32);
    for r in b.layout_runs() {
        for g in r.glyphs { left = left.min(g.x); right = right.max(g.x + g.w); }
        lines = lines.max(r.line_top + step);
    }
    if left > right { (left, right) = (0.0, size * 0.3); }
    if lines == 0.0 { lines = step; }
    let pad = s.back.as_ref().map_or(0.0, |x| x.padding.clamp(0.0, 3.0) * size);
    let line = s.outline.as_ref().map_or(0.0, |o| o.width.clamp(0.0, 1.0) * size);
    // Room for what sticks out, the same on both sides, so that the middle stays the middle
    let far = s.shadow.as_ref().map_or(0.0, |d| (d.blur.clamp(0.0, 2.0) * 1.6 + d.x.abs().max(d.y.abs()).min(2.0)) * size);
    let edge = (line + far + size * 0.35).max(pad).ceil() + 1.0;
    let (bw, bh) = ((right - left + edge * 2.0).ceil().clamp(2.0, LIMIT), (lines + edge * 2.0).ceil().clamp(2.0, LIMIT));
    let Some(mut out) = sk::Pixmap::new(bw as u32, bh as u32) else { return empty() };
    let (ox, oy) = (edge - left, edge);
    if let Some(x) = &s.back && now.letters > 0 && let Some(p) = round_rect(edge - pad, edge - pad, right - left + pad * 2.0, lines + pad * 2.0, x.radius.max(0.0) * size) {
        out.fill_path(&p, &paint(colour(&x.colour)), sk::FillRule::Winding, sk::Transform::identity(), None);
    }
    // Glyph outlines, as one path for the text and one for the word that is said
    let (mut all, mut said) = (sk::PathBuilder::new(), sk::PathBuilder::new());
    let mut pictures = vec![];
    // Which bytes of which line belong to the word that is said
    let spoken = (s.highlight.is_some() && !words.is_empty() && now.said > 0).then(|| s.content.split_whitespace().nth(now.said - 1).map(|w| w.as_ptr() as usize - s.content.as_ptr() as usize)).flatten();
    let starts: Vec<usize> = std::iter::once(0).chain(s.content.match_indices('\n').map(|(i, _)| i + 1)).collect();
    let mut seen = 0;
    for r in b.layout_runs() {
        for g in r.glyphs {
            seen += r.text.get(g.start..g.end).map_or(1, |t| t.chars().count().max(1));
            if seen > now.letters { break; }
            let p = g.physical((0.0, 0.0), 1.0);
            let (x, y) = (ox + g.x + g.font_size * g.x_offset, oy + r.line_y + g.y - g.font_size * g.y_offset);
            let here = starts.get(r.line_i).copied().unwrap_or(0) + g.start;
            let lit = spoken.is_some_and(|at| here >= at && !s.content.as_bytes()[at..here.min(s.content.len())].iter().any(u8::is_ascii_whitespace));
            if let Some(c) = cache.get_outline_commands(fonts, ct::CacheKey { x_bin: ct::SubpixelBin::Zero, y_bin: ct::SubpixelBin::Zero, ..p.cache_key }) && !c.is_empty() {
                let c = c.to_vec();
                add(&mut all, &c, x, y);
                if lit { add(&mut said, &c, x, y); }
            } else if let Some(i) = cache.get_image_uncached(fonts, p.cache_key) && i.content == ct::SwashContent::Color { pictures.push((x + i.placement.left as f32, y - i.placement.top as f32, i)); }
        }
    }
    let path = all.finish();
    let id = sk::Transform::identity();
    let stroke = sk::Stroke { width: line * 2.0, line_join: sk::LineJoin::Round, line_cap: sk::LineCap::Round, ..Default::default() };
    let (body, rim) = (colour(&s.colour), s.outline.as_ref().map(|o| colour(&o.colour)).filter(|_| line > 0.0));
    if let Some(p) = &path {
        if let Some(d) = &s.shadow && let Some(mut m) = sk::Mask::new(out.width(), out.height()) {
            let shift = sk::Transform::from_translate(d.x * size, d.y * size);
            m.fill_path(p, sk::FillRule::Winding, true, shift);
            if line > 0.0 && let Some(q) = p.stroke(&stroke, 1.0) { let mut n = sk::Mask::new(out.width(), out.height()).unwrap(); n.fill_path(&q, sk::FillRule::Winding, true, shift); for (a, b) in m.data_mut().iter_mut().zip(n.data()) { *a = (*a).max(*b); } }
            let (mw, mh) = (m.width() as usize, m.height() as usize);
            soften(m.data_mut(), mw, mh, d.blur.clamp(0.0, 2.0) * size * 0.5);
            if let Some(r) = sk::Rect::from_xywh(0.0, 0.0, bw, bh) { out.fill_rect(r, &paint(colour(&d.colour)), id, Some(&m)); }
        }
        if let Some(c) = rim { out.stroke_path(p, &paint(c), &stroke, id, None); }
        if body[3] > 0.0 {
            out.fill_path(p, &paint(body), sk::FillRule::Winding, id, None);
            if thicker > 0.0 && body[3] == 1.0 { out.stroke_path(p, &paint(body), &sk::Stroke { width: thicker, line_join: sk::LineJoin::Round, ..Default::default() }, id, None); }
        }
        else if rim.is_some() {
            // Only the outline: the inside is cut out again
            let clear = sk::Paint { blend_mode: sk::BlendMode::Clear, anti_alias: true, ..Default::default() };
            out.fill_path(p, &clear, sk::FillRule::Winding, id, None);
        }
    }
    if let (Some(p), Some(c)) = (said.finish(), &s.highlight) { out.fill_path(&p, &paint(colour(c)), sk::FillRule::Winding, id, None); }
    for (x, y, i) in pictures {
        let mut data = i.data;
        for q in data.as_chunks_mut::<4>().0 { for k in 0..3 { q[k] = (q[k] as u16 * q[3] as u16 / 255) as u8; } }
        if let Some(q) = sk::PixmapRef::from_bytes(&data, i.placement.width, i.placement.height) { out.draw_pixmap(x.round() as i32, y.round() as i32, q, &sk::PixmapPaint::default(), id, None); }
    }
    Raster { width: out.width(), height: out.height(), size: (bw / (h * sharp), bh / (h * sharp)), margin: (edge - pad) / (h * sharp), data: out.take() }
}
fn add(b: &mut sk::PathBuilder, c: &[ct::Command], x: f32, y: f32) {
    use ct::Command as C;
    for c in c {
        match c {
            C::MoveTo(p) => b.move_to(x + p.x, y - p.y),
            C::LineTo(p) => b.line_to(x + p.x, y - p.y),
            C::QuadTo(a, p) => b.quad_to(x + a.x, y - a.y, x + p.x, y - p.y),
            C::CurveTo(a, c, p) => b.cubic_to(x + a.x, y - a.y, x + c.x, y - c.y, x + p.x, y - p.y),
            C::Close => b.close(),
        }
    }
}
fn empty() -> Raster { Raster { width: 1, height: 1, size: (0.001, 0.001), margin: 0.0, data: vec![0; 4] } }

pub fn shape(s: &Shape, h: f32, sharp: f32) -> Raster {
    let k = h * sharp;
    let (w, t) = ((s.width.clamp(0.002, 4.0) * k).min(LIMIT - 64.0), (s.height.clamp(0.002, 4.0) * k).min(LIMIT - 64.0));
    let line = s.outline.as_ref().map_or(0.0, |o| o.width.clamp(0.0, 0.5) * k);
    let e = (line / 2.0).ceil() + 2.0;
    let (bw, bh) = ((w + e * 2.0).ceil(), (t + e * 2.0).ceil());
    let Some(mut out) = sk::Pixmap::new(bw as u32, bh as u32) else { return empty() };
    let mut p = sk::PathBuilder::new();
    let at = |x: f32, y: f32| (e + x * w, e + y * t);
    let path = match s.kind {
        ShapeKind::Rectangle => round_rect(e, e, w, t, s.radius * w.min(t)),
        ShapeKind::Ellipse => sk::Rect::from_xywh(e, e, w, t).and_then(sk::PathBuilder::from_oval),
        ShapeKind::Bubble => {
            let high = t * 0.8;
            let r = (s.radius.max(0.15) * w.min(high)).min(w.min(high) / 2.0);
            if let Some(q) = round_rect(e, e, w, high, r) { p.push_path(&q); }
            let (a, b, c) = (at(0.22, 0.78), at(0.18, 1.0), at(0.4, 0.78));
            p.move_to(a.0, a.1); p.line_to(c.0, c.1); p.line_to(b.0, b.1); p.close();
            p.finish()
        }
        ShapeKind::Heart => {
            let c = |p: &mut sk::PathBuilder, a: (f32, f32), b: (f32, f32), d: (f32, f32)| { let (a, b, d) = (at(a.0, a.1), at(b.0, b.1), at(d.0, d.1)); p.cubic_to(a.0, a.1, b.0, b.1, d.0, d.1) };
            let m = at(0.5, 0.25);
            p.move_to(m.0, m.1);
            c(&mut p, (0.5, 0.1), (0.38, 0.0), (0.25, 0.0));
            c(&mut p, (0.1, 0.0), (0.0, 0.13), (0.0, 0.3));
            c(&mut p, (0.0, 0.58), (0.25, 0.75), (0.5, 1.0));
            c(&mut p, (0.75, 0.75), (1.0, 0.58), (1.0, 0.3));
            c(&mut p, (1.0, 0.13), (0.9, 0.0), (0.75, 0.0));
            c(&mut p, (0.62, 0.0), (0.5, 0.1), (0.5, 0.25));
            p.close();
            p.finish()
        }
        ShapeKind::Line => { let (a, b) = (at(0.0, 0.5), at(1.0, 0.5)); round_rect(a.0, a.1 - t / 2.0, b.0 - a.0, t, s.radius * t) }
        _ => {
            let points: Vec<(f32, f32)> = match s.kind {
                ShapeKind::Triangle => vec![(0.5, 0.0), (1.0, 1.0), (0.0, 1.0)],
                ShapeKind::Arrow => vec![(0.0, 0.32), (0.6, 0.32), (0.6, 0.0), (1.0, 0.5), (0.6, 1.0), (0.6, 0.68), (0.0, 0.68)],
                _ => (0..10).map(|i| { let (s, c) = (i as f32 * std::f32::consts::PI / 5.0).sin_cos(); let r = if i % 2 == 0 { 0.5 } else { 0.2 }; (0.5 + s * r / 0.951, 0.5 - c * r + 0.024) }).collect(),
            };
            for (i, q) in points.iter().enumerate() { let q = at(q.0, q.1); if i == 0 { p.move_to(q.0, q.1) } else { p.line_to(q.0, q.1) } }
            p.close();
            p.finish()
        }
    };
    if let Some(p) = path {
        let c = colour(&s.fill);
        if c[3] > 0.0 { out.fill_path(&p, &paint(c), sk::FillRule::Winding, sk::Transform::identity(), None); }
        if let Some(o) = &s.outline && line > 0.0 { out.stroke_path(&p, &paint(colour(&o.colour)), &sk::Stroke { width: line, line_join: sk::LineJoin::Round, ..Default::default() }, sk::Transform::identity(), None); }
    }
    Raster { width: out.width(), height: out.height(), size: (bw / k, bh / k), margin: e / k, data: out.take() }
}
