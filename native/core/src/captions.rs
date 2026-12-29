use std::borrow::Cow;
use std::fmt::{self, Write as _};

use serde_json::{Map, Value, json};

use crate::model::Word;

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const SILENCE_RMS: f64 = 0.002;
const BOUND_WINDOW_SEC: f64 = 0.01;
const QUIET_WINDOW_SEC: f64 = 0.2;
const SEARCH_RATIO: f64 = 0.2;

#[derive(Debug, Clone, PartialEq)]
pub struct Cue {
    pub start: f64,
    pub end: f64,
    pub text: String,
    pub words: Option<Vec<Word>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TranscriptSegment {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TranscriptWord {
    pub word: String,
    pub start: f64,
    pub end: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TranscriptResult {
    pub text: String,
    pub segments: Option<Vec<TranscriptSegment>>,
    pub words: Option<Vec<TranscriptWord>>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CueOptions {
    pub max_chars: usize,
    pub max_seconds: f64,
    pub duration: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AudioChunk {
    pub from: f64,
    pub to: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadAnswerErrorReason {
    Key,
    Credit,
    Limit,
    Format,
    Server,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadAnswerError {
    Key(String),
    Credit(String),
    Limit(String),
    Format(String),
    Server(String),
}

impl ReadAnswerError {
    pub fn reason(&self) -> ReadAnswerErrorReason {
        match self {
            Self::Key(_) => ReadAnswerErrorReason::Key,
            Self::Credit(_) => ReadAnswerErrorReason::Credit,
            Self::Limit(_) => ReadAnswerErrorReason::Limit,
            Self::Format(_) => ReadAnswerErrorReason::Format,
            Self::Server(_) => ReadAnswerErrorReason::Server,
        }
    }

    pub fn message(&self) -> &str {
        match self {
            Self::Key(m)
            | Self::Credit(m)
            | Self::Limit(m)
            | Self::Format(m)
            | Self::Server(m) => m,
        }
    }
}

impl fmt::Display for ReadAnswerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for ReadAnswerError {}

#[derive(Debug, Clone, PartialEq)]
pub struct ReadAnswerOk {
    pub result: TranscriptResult,
    pub cost: Option<f64>,
}

#[inline]
fn js_round(x: f64) -> f64 {
    if !x.is_finite() {
        return x;
    }
    if x == 0.0 {
        return 0.0;
    }
    let f = x.floor();
    let r = if x - f >= 0.5 { f + 1.0 } else { f };
    if r == 0.0 { 0.0 } else { r }
}

#[inline]
fn round(t: f64) -> f64 {
    if !t.is_finite() {
        return t;
    }
    let r = js_round(t * 1e6) / 1e6;
    if r == 0.0 { 0.0 } else { r }
}

#[inline]
fn utf16_len(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

pub fn format_time(seconds: f64, separator: &str) -> String {
    let safe = if seconds.is_finite() && seconds > 0.0 {
        seconds
    } else {
        0.0
    };
    let total_ms_f = js_round(safe * 1000.0);
    if !total_ms_f.is_finite() || total_ms_f <= 0.0 {
        return format!("00:00:00{separator}000");
    }
    let total_ms = total_ms_f.min(u64::MAX as f64) as u64;
    let hours = total_ms / 3_600_000;
    let minutes = (total_ms % 3_600_000) / 60_000;
    let secs = (total_ms % 60_000) / 1_000;
    let ms = total_ms % 1_000;
    format!("{hours:02}:{minutes:02}:{secs:02}{separator}{ms:03}")
}

fn split_time_parts(raw: &str) -> Option<(Option<&str>, &str, &str, Option<&str>)> {
    let s = raw.trim();
    let (main_part, frac_part) = if let Some((m, f)) = s.split_once(['.', ',']) {
        if f.is_empty() || !f.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        (m, Some(f))
    } else {
        (s, None)
    };

    let mut parts = main_part.split(':');
    let p0 = parts.next()?;
    let p1 = parts.next()?;
    let (hours, minutes, seconds) = match (parts.next(), parts.next()) {
        (None, None) => (None, p0, p1),
        (Some(p2), None) => (Some(p0), p1, p2),
        _ => return None,
    };

    if let Some(h) = hours {
        if h.is_empty() || !h.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
    }
    if !(1..=2).contains(&minutes.len()) || !minutes.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if seconds.len() != 2 || !seconds.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }

    Some((hours, minutes, seconds, frac_part))
}

fn parse_frac_digits(digits: &str) -> Option<f64> {
    let mut buf = [0u8; 64];
    buf[0] = b'0';
    buf[1] = b'.';
    let count = digits.len().min(buf.len() - 2);
    buf[2..2 + count].copy_from_slice(&digits.as_bytes()[..count]);
    std::str::from_utf8(&buf[..2 + count])
        .ok()?
        .parse::<f64>()
        .ok()
}

fn parse_time(raw: &str) -> Option<f64> {
    let (hours_s, minutes_s, seconds_s, frac_s) = split_time_parts(raw)?;
    let hours = match hours_s {
        Some(h) => h.parse::<f64>().ok()?,
        None => 0.0,
    };
    let minutes = minutes_s.parse::<u32>().ok()?;
    let seconds = seconds_s.parse::<u32>().ok()?;
    if minutes >= 60 || seconds >= 60 {
        return None;
    }
    let frac = match frac_s {
        Some(f) => parse_frac_digits(f)?,
        None => 0.0,
    };
    let total = hours * 3600.0 + minutes as f64 * 60.0 + seconds as f64 + frac;
    total.is_finite().then(|| round(total))
}

fn parse_timing_line(line: &str) -> Option<(&str, &str)> {
    let s = line.trim();
    let arrow = s.find("-->")?;
    let left = s[..arrow].trim_end();
    let after_arrow = s[arrow + 3..].trim_start();
    let right = after_arrow.split(char::is_whitespace).next().unwrap_or("");
    if split_time_parts(left).is_none() || split_time_parts(right).is_none() {
        return None;
    }
    Some((left, right))
}

fn is_header_block(first: &str) -> bool {
    for prefix in ["WEBVTT", "NOTE", "STYLE", "REGION"] {
        if let Some(rest) = first.strip_prefix(prefix) {
            return match rest.chars().next() {
                None => true,
                Some(c) => c.is_whitespace() || c == '-',
            };
        }
    }
    false
}

fn is_vtt_timestamp(s: &str) -> bool {
    let Some((main_part, frac_part)) = s.split_once(['.', ',']) else {
        return false;
    };
    if frac_part.is_empty() || !frac_part.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let mut parts = main_part.split(':');
    let Some(p0) = parts.next() else {
        return false;
    };
    let Some(p1) = parts.next() else {
        return false;
    };
    match (parts.next(), parts.next()) {
        (None, None) => {
            !p0.is_empty()
                && p0.bytes().all(|b| b.is_ascii_digit())
                && p1.len() == 2
                && p1.bytes().all(|b| b.is_ascii_digit())
        }
        (Some(p2), None) => {
            !p0.is_empty()
                && p0.bytes().all(|b| b.is_ascii_digit())
                && p1.len() == 2
                && p1.bytes().all(|b| b.is_ascii_digit())
                && p2.len() == 2
                && p2.bytes().all(|b| b.is_ascii_digit())
        }
        _ => false,
    }
}

fn strip_ass_tags(input: &str, out: &mut String) {
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < input.len() {
        if bytes[i] == b'{' && i + 1 < input.len() && bytes[i + 1] == b'\\' {
            if let Some(rel_close) = input[i + 2..].find('}') {
                i += 2 + rel_close + 1;
                continue;
            }
        }
        if let Some(ch) = input[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
}

fn strip_vtt_time_tags(input: &str, out: &mut String) {
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < input.len() {
        if bytes[i] == b'<' {
            if let Some(rel_close) = input[i + 1..].find('>') {
                if is_vtt_timestamp(&input[i + 1..i + 1 + rel_close]) {
                    i += rel_close + 2;
                    continue;
                }
            }
        }
        if let Some(ch) = input[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
}

fn strip_markup_tags(input: &str, out: &mut String) {
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < input.len() {
        if bytes[i] == b'<' {
            let name_start = if i + 1 < input.len() && bytes[i + 1] == b'/' {
                i + 2
            } else {
                i + 1
            };
            if name_start < input.len() && bytes[name_start].is_ascii_alphabetic() {
                if let Some(rel_close) = input[name_start + 1..].find('>') {
                    i = name_start + 1 + rel_close + 1;
                    continue;
                }
            }
        }
        if let Some(ch) = input[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
}

fn named_entity(body: &str) -> Option<&'static str> {
    if body.eq_ignore_ascii_case("amp") {
        Some("&")
    } else if body.eq_ignore_ascii_case("lt") {
        Some("<")
    } else if body.eq_ignore_ascii_case("gt") {
        Some(">")
    } else if body.eq_ignore_ascii_case("quot") {
        Some("\"")
    } else if body.eq_ignore_ascii_case("apos") {
        Some("'")
    } else if body.eq_ignore_ascii_case("nbsp") {
        Some(" ")
    } else if body.eq_ignore_ascii_case("lrm") || body.eq_ignore_ascii_case("rlm") {
        Some("")
    } else {
        None
    }
}

fn decode_entities(input: &str, out: &mut String) {
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < input.len() {
        if bytes[i] == b'&' {
            if let Some(rel_semi) = input[i + 1..].find(';') {
                let end = i + 1 + rel_semi;
                let body = &input[i + 1..end];
                if let Some(hex) = body.strip_prefix("#x") {
                    if !hex.is_empty() && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                        if let Some(ch) = u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
                        {
                            out.push(ch);
                        } else {
                            out.push_str(&input[i..=end]);
                        }
                        i = end + 1;
                        continue;
                    }
                } else if let Some(dec) = body.strip_prefix('#') {
                    if !dec.is_empty() && dec.bytes().all(|b| b.is_ascii_digit()) {
                        if let Some(ch) = dec.parse::<u32>().ok().and_then(char::from_u32) {
                            out.push(ch);
                        } else {
                            out.push_str(&input[i..=end]);
                        }
                        i = end + 1;
                        continue;
                    }
                } else if !body.is_empty() && body.bytes().all(|b| b.is_ascii_alphabetic()) {
                    if let Some(rep) = named_entity(body) {
                        out.push_str(rep);
                    } else {
                        out.push_str(&input[i..=end]);
                    }
                    i = end + 1;
                    continue;
                }
            }
        }
        if let Some(ch) = input[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
}

fn clean_cue_text(lines: &[&str]) -> String {
    let mut out = String::new();
    let mut buf_a = String::new();
    let mut buf_b = String::new();
    let mut decoded = String::new();
    for &line in lines {
        buf_a.clear();
        strip_ass_tags(line, &mut buf_a);
        buf_b.clear();
        strip_vtt_time_tags(&buf_a, &mut buf_b);
        buf_a.clear();
        strip_markup_tags(&buf_b, &mut buf_a);
        // Decode after stripping tags so escaped markup stays literal text.
        decoded.clear();
        decode_entities(&buf_a, &mut decoded);
        let trimmed = decoded.trim();
        if !trimmed.is_empty() {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(trimmed);
        }
    }
    out
}

fn parse_block(block: &str) -> Option<Cue> {
    let lines: Vec<&str> = block.split('\n').collect();
    let start_idx = lines.iter().position(|line| !line.trim().is_empty())?;
    let lines = &lines[start_idx..];

    let first = lines[0].trim();
    let timing_idx = lines.iter().position(|line| parse_timing_line(line).is_some());
    if is_header_block(first) && (!first.starts_with("WEBVTT") || timing_idx.is_none()) {
        return None;
    }
    let timing_idx = timing_idx?;

    let (start_raw, end_raw) = parse_timing_line(lines[timing_idx])?;
    let start = parse_time(start_raw)?;
    let end = parse_time(end_raw)?;
    if end <= start {
        return None;
    }

    let text = clean_cue_text(&lines[timing_idx + 1..]);
    if text.is_empty() {
        return None;
    }
    Some(Cue {
        start,
        end,
        text,
        words: None,
    })
}

fn normalize_newlines(text: &str) -> Cow<'_, str> {
    let stripped = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    if !stripped.contains('\r') {
        return Cow::Borrowed(stripped);
    }
    let mut out = String::with_capacity(stripped.len());
    let bytes = stripped.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\r' {
            out.push('\n');
            i += 1;
            if i < bytes.len() && bytes[i] == b'\n' {
                i += 1;
            }
        } else if let Some(ch) = stripped[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    Cow::Owned(out)
}

pub fn parse_subtitles(text: &str) -> Vec<Cue> {
    let normalized = normalize_newlines(text);
    let bytes = normalized.as_bytes();
    let mut cues = Vec::new();
    let mut block_start = 0;
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'\n' {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j] == b'\n' {
                j += 1;
            }
            if j - i >= 2 {
                if let Some(cue) = parse_block(&normalized[block_start..i]) {
                    cues.push(cue);
                }
                block_start = j;
                i = j;
                continue;
            }
            i = j;
        } else {
            i += 1;
        }
    }
    if block_start < normalized.len() {
        if let Some(cue) = parse_block(&normalized[block_start..]) {
            cues.push(cue);
        }
    }

    cues.sort_by(|a, b| {
        a.start
            .total_cmp(&b.start)
            .then_with(|| a.end.total_cmp(&b.end))
    });
    cues
}

fn is_valid_cue_for_export(cue: &Cue) -> bool {
    cue.start.is_finite()
        && cue.end.is_finite()
        && cue.end > cue.start
        && !cue.text.trim().is_empty()
}

pub fn to_srt(cues: &[Cue]) -> String {
    let mut out = String::new();
    let mut index = 0usize;
    for cue in cues {
        if !is_valid_cue_for_export(cue) {
            continue;
        }
        if index > 0 {
            out.push('\n');
        }
        index += 1;
        let _ = writeln!(
            out,
            "{index}\n{} --> {}\n{}",
            format_time(cue.start, ","),
            format_time(cue.end, ","),
            cue.text
        );
    }
    out
}

pub fn to_vtt(cues: &[Cue]) -> String {
    let mut out = String::from("WEBVTT\n");
    for cue in cues {
        if !is_valid_cue_for_export(cue) {
            continue;
        }
        let _ = writeln!(
            out,
            "\n{} --> {}\n{}",
            format_time(cue.start, "."),
            format_time(cue.end, "."),
            cue.text
        );
    }
    out
}

fn is_sentence_end(text: &str) -> bool {
    let trimmed =
        text.trim_end_matches(|c| matches!(c, '"' | '\'' | '\u{201D}' | '\u{2019}' | ')' | ']'));
    trimmed
        .chars()
        .next_back()
        .is_some_and(|c| matches!(c, '.' | '!' | '?' | '\u{2026}'))
}

fn is_leading_punct(text: &str) -> bool {
    text.chars().next().is_some_and(|c| {
        matches!(
            c,
            ',' | '.' | ';' | ':' | '!' | '?' | '\u{2026}' | ')' | ']'
        )
    })
}

fn join_words(words: &[&TranscriptWord]) -> String {
    let mut out = String::new();
    for word in words {
        let trimmed = word.word.trim();
        if trimmed.is_empty() {
            continue;
        }
        if out.is_empty() {
            out.push_str(trimmed);
        } else if !word.word.chars().next().is_some_and(char::is_whitespace)
            && is_leading_punct(trimmed)
        {
            out.push_str(trimmed);
        } else {
            out.push(' ');
            out.push_str(trimmed);
        }
    }
    out
}

fn build_word_cue(group: &[&TranscriptWord], offset: f64) -> Option<Cue> {
    let text = join_words(group);
    if text.is_empty() {
        return None;
    }
    let raw_start = group[0].start;
    let raw_end = raw_start.max(group[group.len() - 1].end);
    let start = round(offset + raw_start);
    let end = round(offset + if raw_end > raw_start {
        raw_end
    } else {
        raw_start + 0.01
    });
    let mut words = Vec::with_capacity(group.len());
    for w in group {
        let trimmed = w.word.trim();
        if !trimmed.is_empty() {
            let at = round((w.start - raw_start).max(0.0));
            let w_end = round((w.end - raw_start).max(at));
            words.push(Word {
                at,
                end: w_end,
                text: trimmed.to_string(),
            });
        }
    }
    Some(Cue {
        start,
        end,
        text,
        words: Some(words),
    })
}

fn cues_from_words(
    raw_words: &[TranscriptWord],
    offset: f64,
    max_chars: usize,
    max_seconds: f64,
) -> Vec<Cue> {
    let mut usable: Vec<&TranscriptWord> = raw_words
        .iter()
        .filter(|w| w.start.is_finite() && w.end.is_finite() && !w.word.trim().is_empty())
        .collect();
    if usable.is_empty() {
        return Vec::new();
    }
    usable.sort_by(|a, b| {
        a.start
            .total_cmp(&b.start)
            .then_with(|| a.end.total_cmp(&b.end))
    });

    let mut cues = Vec::new();
    let mut group: Vec<&TranscriptWord> = Vec::new();
    let mut group_len = 0usize;

    for word in usable {
        let trimmed = word.word.trim();
        let word_len = utf16_len(trimmed);
        let attach = !word.word.chars().next().is_some_and(char::is_whitespace)
            && is_leading_punct(trimmed);

        if let Some(prev) = group.last() {
            let prev_text = prev.word.trim();
            let pause = word.start - prev.end;
            let added_len = if attach { word_len } else { 1 + word_len };
            let candidate_len = group_len.saturating_add(added_len);
            let candidate_dur = word.end - group[0].start;
            if is_sentence_end(prev_text)
                || pause > 0.6 + 1e-6
                || candidate_len > max_chars
                || candidate_dur > max_seconds
            {
                if let Some(cue) = build_word_cue(&group, offset) {
                    cues.push(cue);
                }
                group.clear();
                group_len = 0;
            }
        }

        if group.is_empty() {
            group_len = word_len;
        } else {
            group_len = group_len.saturating_add(if attach { word_len } else { 1 + word_len });
        }
        group.push(word);
    }
    if !group.is_empty() {
        if let Some(cue) = build_word_cue(&group, offset) {
            cues.push(cue);
        }
    }
    cues
}

fn split_text_into_chunks(text: &str, max_chars: usize, min_parts: usize) -> Vec<String> {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    if tokens.is_empty() {
        return Vec::new();
    }

    let mut chunks = Vec::new();
    let mut current = String::new();
    let mut current_len = 0usize;
    for &token in &tokens {
        let tok_len = utf16_len(token);
        if !current.is_empty() && current_len.saturating_add(1).saturating_add(tok_len) > max_chars {
            chunks.push(current);
            current = token.to_string();
            current_len = tok_len;
        } else if current.is_empty() {
            current.push_str(token);
            current_len = tok_len;
        } else {
            current.push(' ');
            current.push_str(token);
            current_len += 1 + tok_len;
        }
    }
    if !current.is_empty() {
        chunks.push(current);
    }

    if chunks.len() >= min_parts || tokens.len() <= chunks.len() {
        return chunks;
    }

    let target_parts = min_parts.min(tokens.len());
    let total_chars: usize =
        tokens.iter().map(|t| utf16_len(t)).sum::<usize>() + tokens.len().saturating_sub(1);
    let target_len = total_chars as f64 / target_parts as f64;
    let mut balanced = Vec::with_capacity(target_parts);
    let mut idx = 0usize;
    for part in 0..target_parts {
        let remaining_parts = target_parts - part;
        let mut part_text = tokens[idx].to_string();
        let mut part_len = utf16_len(tokens[idx]);
        idx += 1;
        while tokens.len().saturating_sub(idx) >= remaining_parts
            && (part_len as f64) < target_len
        {
            let next_tok = tokens[idx];
            let cand_len = part_len + 1 + utf16_len(next_tok);
            let overshoot = (cand_len as f64 - target_len).abs();
            let undershoot = (part_len as f64 - target_len).abs();
            if overshoot > undershoot {
                break;
            }
            part_text.push(' ');
            part_text.push_str(next_tok);
            part_len = cand_len;
            idx += 1;
        }
        balanced.push(part_text);
    }
    if let Some(last) = balanced.last_mut() {
        while idx < tokens.len() {
            last.push(' ');
            last.push_str(tokens[idx]);
            idx += 1;
        }
    }
    balanced
}

fn cues_from_span(
    text: &str,
    span_start: f64,
    span_end: f64,
    offset: f64,
    max_chars: usize,
    max_seconds: f64,
) -> Vec<Cue> {
    let trimmed = text.trim();
    let duration = span_end - span_start;
    if trimmed.is_empty() || !duration.is_finite() || duration <= 0.0 {
        return Vec::new();
    }

    let min_parts = if max_seconds.is_finite() && max_seconds > 0.0 {
        let ratio = (duration / max_seconds).ceil();
        if ratio.is_finite() && ratio >= 1.0 {
            ratio.min(usize::MAX as f64) as usize
        } else {
            1
        }
    } else {
        1
    };

    let chunks = split_text_into_chunks(trimmed, max_chars, min_parts);
    if chunks.is_empty() {
        return Vec::new();
    }

    let total_len: usize = chunks.iter().map(|c| utf16_len(c)).sum();
    if total_len == 0 {
        return Vec::new();
    }

    let mut cues = Vec::with_capacity(chunks.len());
    let mut cursor = span_start;
    let last_idx = chunks.len() - 1;
    for (i, chunk) in chunks.into_iter().enumerate() {
        let is_last = i == last_idx;
        let part_dur = if is_last {
            span_end - cursor
        } else {
            duration * (utf16_len(&chunk) as f64 / total_len as f64)
        };
        let next_cursor = if is_last { span_end } else { cursor + part_dur };
        let start = round(offset + cursor);
        let end = round(offset + next_cursor);
        if end > start {
            cues.push(Cue {
                start,
                end,
                text: chunk,
                words: None,
            });
        }
        cursor = next_cursor;
    }
    cues
}

fn cues_from_segments(
    segments: &[TranscriptSegment],
    offset: f64,
    max_chars: usize,
    max_seconds: f64,
) -> Vec<Cue> {
    let mut usable: Vec<&TranscriptSegment> = segments
        .iter()
        .filter(|s| {
            s.start.is_finite() && s.end.is_finite() && s.end > s.start && !s.text.trim().is_empty()
        })
        .collect();
    if usable.is_empty() {
        return Vec::new();
    }
    usable.sort_by(|a, b| {
        a.start
            .total_cmp(&b.start)
            .then_with(|| a.end.total_cmp(&b.end))
    });
    let mut cues = Vec::new();
    for seg in usable {
        cues.extend(cues_from_span(
            &seg.text,
            seg.start,
            seg.end,
            offset,
            max_chars,
            max_seconds,
        ));
    }
    cues
}

fn clamp_cue_words(cue: &mut Cue) {
    if let Some(words) = cue.words.as_mut() {
        let dur = round(cue.end - cue.start);
        for word in words {
            if word.at > dur {
                word.at = dur;
            }
            if word.end > dur {
                word.end = dur;
            }
            if word.end < word.at {
                word.end = word.at;
            }
        }
    }
}

fn resolve_overlaps(mut cues: Vec<Cue>) -> Vec<Cue> {
    cues.sort_by(|a, b| {
        a.start
            .total_cmp(&b.start)
            .then_with(|| a.end.total_cmp(&b.end))
    });
    let mut result: Vec<Cue> = Vec::with_capacity(cues.len());
    for mut cue in cues {
        if cue.end <= cue.start {
            continue;
        }
        if let Some(prev) = result.last_mut() {
            if cue.start < prev.end {
                if cue.start > prev.start {
                    prev.end = round(cue.start);
                    clamp_cue_words(prev);
                } else {
                    let shift = cue.start - prev.end;
                    cue.start = prev.end;
                    if let Some(words) = cue.words.as_mut() {
                        for word in words {
                            word.at = round((word.at + shift).max(0.0));
                            word.end = round((word.end + shift).max(word.at));
                        }
                    }
                }
            }
        }
        if cue.end > cue.start {
            clamp_cue_words(&mut cue);
            result.push(cue);
        }
    }
    result
}

/// Nobody can read a caption that is gone at once, and one without any length would be lost.
/// It stays a little longer, or if the next one comes too soon, both become one.
fn long_enough(cues: Vec<Cue>, last: f64) -> Vec<Cue> {
    const LEAST: f64 = 0.25;
    let mut out: Vec<Cue> = Vec::with_capacity(cues.len());
    let mut rest = cues.into_iter().peekable();
    while let Some(mut c) = rest.next() {
        if c.end - c.start < LEAST {
            match rest.peek_mut() {
                Some(next) if next.start - c.start < LEAST => {
                    let shift = (next.start - c.start).max(0.0);
                    let mut words = c.words.take().unwrap_or_default();
                    for w in &mut words { w.end = round(w.end.min(shift).max(w.at)); }
                    words.extend(next.words.take().unwrap_or_default().into_iter().map(|w| Word { at: round(w.at + shift), end: round(w.end + shift), ..w }));
                    *next = Cue { start: c.start, end: next.end.max(c.end), text: format!("{} {}", c.text, next.text), words: Some(words) };
                    continue;
                }
                next => c.end = c.end.max(round((c.start + 0.7).min(next.map_or(last, |n| n.start)))),
            }
        }
        out.push(c);
    }
    out
}

pub fn make_cues(result: &TranscriptResult, offset: f64, options: &CueOptions) -> Vec<Cue> {
    let max_chars = if options.max_chars > 0 {
        options.max_chars
    } else {
        usize::MAX
    };
    let max_seconds = if options.max_seconds.is_finite() && options.max_seconds > 0.0 {
        options.max_seconds
    } else {
        f64::INFINITY
    };
    let safe_offset = if offset.is_finite() { offset } else { 0.0 };

    let mut raw = Vec::new();
    if let Some(words) = result.words.as_deref() {
        if !words.is_empty() {
            let last = if options.duration > 0.0 { safe_offset + options.duration } else { f64::INFINITY };
            raw = long_enough(cues_from_words(words, safe_offset, max_chars, max_seconds), last);
        }
    }
    if raw.is_empty() {
        if let Some(segments) = result.segments.as_deref() {
            if !segments.is_empty() {
                raw = cues_from_segments(segments, safe_offset, max_chars, max_seconds);
            }
        }
    }
    if raw.is_empty()
        && !result.text.trim().is_empty()
        && options.duration.is_finite()
        && options.duration > 0.0
    {
        raw = cues_from_span(
            &result.text,
            0.0,
            options.duration,
            safe_offset,
            max_chars,
            max_seconds,
        );
    }
    resolve_overlaps(raw)
}

pub fn wav_file(samples: &[f32], rate: f64) -> Vec<u8> {
    let sample_rate = if rate.is_finite() {
        js_round(rate).clamp(1.0, u32::MAX as f64) as u32
    } else {
        16_000
    };
    let data_bytes = (samples.len().saturating_mul(2)).min(u32::MAX as usize) as u32;
    let riff_size = 36u32.saturating_add(data_bytes);
    let byte_rate = sample_rate.saturating_mul(2);

    let mut bytes = Vec::with_capacity(44 + samples.len().saturating_mul(2));
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&riff_size.to_le_bytes());
    bytes.extend_from_slice(b"WAVE");
    bytes.extend_from_slice(b"fmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&sample_rate.to_le_bytes());
    bytes.extend_from_slice(&byte_rate.to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_bytes.to_le_bytes());

    for &sample in samples {
        let s = if sample.is_finite() {
            (sample as f64).clamp(-1.0, 1.0)
        } else {
            0.0
        };
        let pcm = if s < 0.0 {
            js_round(s * 0x8000 as f64)
        } else {
            js_round(s * 0x7fff as f64)
        };
        let clamped = pcm.clamp(-32768.0, 32767.0) as i16;
        bytes.extend_from_slice(&clamped.to_le_bytes());
    }
    bytes
}

pub fn to_base64(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    let out_len = bytes.len().div_ceil(3).saturating_mul(4);
    let mut out = Vec::with_capacity(out_len);
    let mut chunks = bytes.chunks_exact(3);
    for chunk in &mut chunks {
        let n = ((chunk[0] as u32) << 16) | ((chunk[1] as u32) << 8) | (chunk[2] as u32);
        out.push(B64[((n >> 18) & 63) as usize]);
        out.push(B64[((n >> 12) & 63) as usize]);
        out.push(B64[((n >> 6) & 63) as usize]);
        out.push(B64[(n & 63) as usize]);
    }
    match chunks.remainder() {
        [b0] => {
            let n = (*b0 as u32) << 16;
            out.push(B64[((n >> 18) & 63) as usize]);
            out.push(B64[((n >> 12) & 63) as usize]);
            out.push(b'=');
            out.push(b'=');
        }
        [b0, b1] => {
            let n = ((*b0 as u32) << 16) | ((*b1 as u32) << 8);
            out.push(B64[((n >> 18) & 63) as usize]);
            out.push(B64[((n >> 12) & 63) as usize]);
            out.push(B64[((n >> 6) & 63) as usize]);
            out.push(b'=');
        }
        _ => {}
    }
    String::from_utf8(out).unwrap_or_default()
}

fn range_energy(samples: &[f32], from: usize, to: usize) -> f64 {
    let mut sum = 0.0_f64;
    for &sample in &samples[from..to] {
        let v = sample as f64;
        sum += v * v;
    }
    sum
}

fn find_speech_bounds(samples: &[f32], rate: f64) -> Option<(usize, usize)> {
    let step_f = js_round(rate * BOUND_WINDOW_SEC);
    let step = if step_f.is_finite() {
        step_f.clamp(1.0, samples.len() as f64) as usize
    } else {
        1
    };
    let threshold_sq = SILENCE_RMS * SILENCE_RMS;

    let mut start = None;
    let mut i = 0;
    while i < samples.len() {
        let end = samples.len().min(i.saturating_add(step));
        if range_energy(samples, i, end) / (end - i) as f64 > threshold_sq {
            start = Some(i);
            break;
        }
        i = end;
    }
    let start = start?;

    let mut end = samples.len();
    let mut j = samples.len();
    while j > start {
        let from = start.max(j.saturating_sub(step));
        if range_energy(samples, from, j) / (j - from) as f64 > threshold_sq {
            end = j;
            break;
        }
        j = from;
    }
    Some((start, end))
}

fn find_quietest_cut(samples: &[f32], search_from: usize, limit: usize, rate: f64) -> usize {
    let search_len = limit - search_from;
    let win_f = js_round(rate * QUIET_WINDOW_SEC);
    let win_samples = if win_f.is_finite() {
        win_f.clamp(1.0, search_len as f64) as usize
    } else {
        1
    }
    .min(search_len);
    let hop_f = js_round(rate * BOUND_WINDOW_SEC);
    let hop = if hop_f.is_finite() {
        hop_f.clamp(1.0, search_len as f64) as usize
    } else {
        1
    };

    if win_samples <= hop || search_len <= win_samples {
        return js_round((search_from + limit) as f64 / 2.0) as usize;
    }

    let block_count = search_len.div_ceil(hop);
    let mut block_energy = Vec::with_capacity(block_count);
    let mut block_size = Vec::with_capacity(block_count);
    for b in 0..block_count {
        let from = search_from + b * hop;
        let to = limit.min(from.saturating_add(hop));
        block_energy.push(range_energy(samples, from, to));
        block_size.push(to - from);
    }

    let win_blocks_f = js_round(win_samples as f64 / hop as f64);
    let win_blocks = if win_blocks_f.is_finite() {
        win_blocks_f.clamp(1.0, block_count as f64) as usize
    } else {
        1
    }
    .min(block_count);

    let mut best_mean = f64::INFINITY;
    let mut best_start = search_from;
    let mut best_end = limit.min(search_from + win_samples);
    let mut energy = 0.0_f64;
    let mut count = 0usize;

    for b in 0..block_count {
        energy += block_energy[b];
        count += block_size[b];
        if b >= win_blocks {
            energy -= block_energy[b - win_blocks];
            count -= block_size[b - win_blocks];
        }
        if b >= win_blocks - 1 && count > 0 {
            let mean = energy / count as f64;
            if mean <= best_mean {
                best_mean = mean;
                let first_block = b + 1 - win_blocks;
                best_start = search_from + first_block * hop;
                best_end = limit.min(search_from + (b + 1) * hop);
            }
        }
    }
    js_round((best_start + best_end) as f64 / 2.0) as usize
}

pub fn chunk_plan(samples: &[f32], rate: f64, max_seconds: f64) -> Vec<AudioChunk> {
    if samples.is_empty()
        || !rate.is_finite()
        || rate <= 0.0
        || !max_seconds.is_finite()
        || max_seconds <= 0.0
    {
        return Vec::new();
    }
    let max_samples_f = (max_seconds * rate).floor();
    if !max_samples_f.is_finite() || max_samples_f < 1.0 {
        return Vec::new();
    }
    let max_samples = max_samples_f.min(samples.len() as f64) as usize;

    let Some((start, end)) = find_speech_bounds(samples, rate) else {
        return Vec::new();
    };

    let mut chunks = Vec::with_capacity(((end - start) / max_samples) + 1);
    let mut pos = start;
    while pos < end {
        if end - pos <= max_samples {
            chunks.push(AudioChunk {
                from: round(pos as f64 / rate),
                to: round(end as f64 / rate),
            });
            break;
        }
        let limit = pos + max_samples;
        let search_back = (max_samples as f64 * SEARCH_RATIO).floor() as usize;
        let search_from = (pos + 1).max(limit.saturating_sub(search_back));
        let raw_cut = if search_from < limit {
            find_quietest_cut(samples, search_from, limit, rate)
        } else {
            limit
        };
        let cut = limit.min((pos + 1).max(raw_cut));
        chunks.push(AudioChunk {
            from: round(pos as f64 / rate),
            to: round(cut as f64 / rate),
        });
        pos = cut;
    }
    chunks
}

pub fn request_body(base64: &str, model: &str, language: Option<&str>) -> Value {
    let mut map = Map::new();
    map.insert("model".to_string(), Value::String(model.to_string()));
    map.insert(
        "input_audio".to_string(),
        json!({
            "data": base64,
            "format": "wav"
        }),
    );
    if let Some(lang) = language.map(str::trim).filter(|l| !l.is_empty()) {
        map.insert("language".to_string(), Value::String(lang.to_string()));
    }
    map.insert(
        "response_format".to_string(),
        Value::String("verbose_json".to_string()),
    );
    map.insert(
        "timestamp_granularities".to_string(),
        json!(["word", "segment"]),
    );
    Value::Object(map)
}

#[inline]
fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

#[inline]
fn is_secret_token_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-')
}

#[inline]
fn is_sk_token_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')
}

fn starts_with_ignore_ascii_case(s: &str, prefix: &str) -> bool {
    s.len() >= prefix.len() && s.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
}

fn redact_bearer(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        let at_boundary = i == 0 || !is_word_byte(bytes[i - 1]);
        if at_boundary && starts_with_ignore_ascii_case(&input[i..], "bearer") {
            let mut j = i + 6;
            let ws_start = j;
            while j < input.len() {
                if let Some(ch) = input[j..].chars().next() {
                    if ch.is_whitespace() {
                        j += ch.len_utf8();
                        continue;
                    }
                }
                break;
            }
            if j > ws_start {
                let tok_start = j;
                while j < input.len() && is_secret_token_byte(bytes[j]) {
                    j += 1;
                }
                if j > tok_start {
                    out.push_str("Bearer [redacted]");
                    i = j;
                    continue;
                }
            }
        }
        if let Some(ch) = input[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

fn redact_sk(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        let at_boundary = i == 0 || !is_word_byte(bytes[i - 1]);
        if at_boundary && starts_with_ignore_ascii_case(&input[i..], "sk-") {
            let mut j = i + 3;
            while j < input.len() && is_sk_token_byte(bytes[j]) {
                j += 1;
            }
            if j > i + 3 {
                out.push_str("[redacted]");
                i = j;
                continue;
            }
        }
        if let Some(ch) = input[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

fn match_secret_key_prefix(s: &str) -> Option<usize> {
    for key in ["api_key", "api-key", "apikey", "authorization", "token"] {
        if starts_with_ignore_ascii_case(s, key) {
            return Some(key.len());
        }
    }
    None
}

fn redact_kv(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        let at_boundary = i == 0 || !is_word_byte(bytes[i - 1]);
        if at_boundary {
            if let Some(key_len) = match_secret_key_prefix(&input[i..]) {
                let mut j = i + key_len;
                while j < input.len() {
                    if let Some(ch) = input[j..].chars().next() {
                        if ch.is_whitespace() {
                            j += ch.len_utf8();
                            continue;
                        }
                    }
                    break;
                }
                if j < input.len() && matches!(bytes[j], b':' | b'=') {
                    j += 1;
                    while j < input.len() {
                        if let Some(ch) = input[j..].chars().next() {
                            if ch.is_whitespace() {
                                j += ch.len_utf8();
                                continue;
                            }
                        }
                        break;
                    }
                    if j < input.len() && matches!(bytes[j], b'"' | b'\'') {
                        j += 1;
                    }
                    let val_start = j;
                    while j < input.len() && is_secret_token_byte(bytes[j]) {
                        j += 1;
                    }
                    if j - val_start >= 8 {
                        if j < input.len() && matches!(bytes[j], b'"' | b'\'') {
                            j += 1;
                        }
                        out.push_str(&input[i..i + key_len]);
                        out.push_str(": [redacted]");
                        i = j;
                        continue;
                    }
                }
            }
        }
        if let Some(ch) = input[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

fn redact_secrets(message: &str) -> String {
    let step1 = redact_bearer(message);
    let step2 = redact_sk(&step1);
    redact_kv(&step2)
}

fn extract_raw_error(body: &Value) -> &str {
    match body {
        Value::Object(map) => {
            if let Some(err) = map.get("error") {
                if let Some(msg) = err
                    .as_object()
                    .and_then(|o| o.get("message"))
                    .and_then(Value::as_str)
                {
                    return msg;
                }
                if let Some(s) = err.as_str() {
                    return s;
                }
            }
            if let Some(msg) = map.get("message").and_then(Value::as_str) {
                return msg;
            }
            ""
        }
        Value::String(s) => s.as_str(),
        _ => "",
    }
}

fn safe_message(raw: &str, fallback: &str) -> String {
    let cleaned = redact_secrets(raw);
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return fallback.to_string();
    }
    if trimmed.chars().count() > 300 {
        let mut out = String::with_capacity(300 + 3);
        for ch in trimmed.chars().take(297) {
            out.push(ch);
        }
        out.push_str("...");
        out
    } else {
        trimmed.to_string()
    }
}

fn extract_segments(value: Option<&Value>) -> Option<Vec<TranscriptSegment>> {
    let arr = value?.as_array()?;
    let mut segments = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let (Some(start), Some(end), Some(text)) = (
            obj.get("start").and_then(Value::as_f64),
            obj.get("end").and_then(Value::as_f64),
            obj.get("text").and_then(Value::as_str),
        ) else {
            continue;
        };
        if start.is_finite() && end.is_finite() {
            segments.push(TranscriptSegment {
                start,
                end,
                text: text.to_string(),
            });
        }
    }
    (!segments.is_empty()).then_some(segments)
}

fn extract_words(value: Option<&Value>) -> Option<Vec<TranscriptWord>> {
    let arr = value?.as_array()?;
    let mut words = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let (Some(word), Some(start), Some(end)) = (
            obj.get("word").and_then(Value::as_str),
            obj.get("start").and_then(Value::as_f64),
            obj.get("end").and_then(Value::as_f64),
        ) else {
            continue;
        };
        if start.is_finite() && end.is_finite() {
            words.push(TranscriptWord {
                word: word.to_string(),
                start,
                end,
            });
        }
    }
    (!words.is_empty()).then_some(words)
}

fn extract_cost(body: &Map<String, Value>) -> Option<f64> {
    if let Some(cost) = body.get("cost").and_then(Value::as_f64) {
        if cost.is_finite() {
            return Some(cost);
        }
    }
    if let Some(cost) = body
        .get("usage")
        .and_then(Value::as_object)
        .and_then(|u| u.get("cost"))
        .and_then(Value::as_f64)
    {
        if cost.is_finite() {
            return Some(cost);
        }
    }
    None
}

pub fn read_answer(status: u16, body: &Value) -> Result<ReadAnswerOk, ReadAnswerError> {
    let raw_error = extract_raw_error(body);
    match status {
        401 | 403 => {
            return Err(ReadAnswerError::Key(safe_message(
                raw_error,
                "API key was rejected.",
            )));
        }
        402 => {
            return Err(ReadAnswerError::Credit(safe_message(
                raw_error,
                "Insufficient credits.",
            )));
        }
        429 => {
            return Err(ReadAnswerError::Limit(safe_message(
                raw_error,
                "Rate limit reached.",
            )));
        }
        400 => {
            let lower = raw_error.to_lowercase();
            if lower.contains("response_format") || lower.contains("timestamp") {
                return Err(ReadAnswerError::Format(safe_message(
                    raw_error,
                    "Requested format or timestamps are not supported.",
                )));
            }
            return Err(ReadAnswerError::Server(safe_message(
                raw_error,
                "Transcription request failed.",
            )));
        }
        s if !(200..300).contains(&s) => {
            return Err(ReadAnswerError::Server(safe_message(
                raw_error,
                &format!("Transcription failed ({status})."),
            )));
        }
        _ => {}
    }

    let Some(obj) = body.as_object() else {
        return Err(ReadAnswerError::Server(safe_message(
            raw_error,
            "Unexpected response from transcription service.",
        )));
    };
    let Some(text) = obj.get("text").and_then(Value::as_str) else {
        return Err(ReadAnswerError::Server(safe_message(
            raw_error,
            "Unexpected response from transcription service.",
        )));
    };

    let result = TranscriptResult {
        text: text.to_string(),
        segments: extract_segments(obj.get("segments")),
        words: extract_words(obj.get("words")),
    };
    let cost = extract_cost(obj);
    Ok(ReadAnswerOk { result, cost })
}

pub fn cue_words(cue: &Cue) -> Vec<Word> {
    let Some(words) = cue.words.as_ref() else {
        return Vec::new();
    };
    let dur = if cue.start.is_finite() && cue.end.is_finite() && cue.end > cue.start {
        Some(round(cue.end - cue.start))
    } else {
        None
    };
    let mut out = Vec::with_capacity(words.len());
    for w in words {
        let mut at = if w.at.is_finite() {
            round(w.at.max(0.0))
        } else {
            0.0
        };
        let mut end = if w.end.is_finite() {
            round(w.end.max(at))
        } else {
            at
        };
        if let Some(d) = dur {
            if at > d {
                at = d;
            }
            if end > d {
                end = d;
            }
            if end < at {
                end = at;
            }
        }
        out.push(Word {
            at,
            end,
            text: w.text.clone(),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cue(start: f64, end: f64, text: &str) -> Cue {
        Cue {
            start,
            end,
            text: text.to_string(),
            words: None,
        }
    }

    fn read_u16_le(bytes: &[u8], offset: usize) -> u16 {
        u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
    }

    fn read_i16_le(bytes: &[u8], offset: usize) -> i16 {
        i16::from_le_bytes([bytes[offset], bytes[offset + 1]])
    }

    fn read_u32_le(bytes: &[u8], offset: usize) -> u32 {
        u32::from_le_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ])
    }

    #[test]
    fn no_word_is_lost_because_it_is_short() {
        let w = |a: f64, b: f64, t: &str| TranscriptWord { start: a, end: b, word: t.into() };
        let said = vec![w(1.0, 1.5, " Bitti."), w(5.0, 5.01, " Avrupa."), w(5.02, 5.6, " Nispeden"), w(5.6, 6.2, " küçük."), w(8.0, 8.0, " Evet."), w(9.9, 9.93, " Son.")];
        let r = TranscriptResult { text: String::new(), segments: None, words: Some(said) };
        let c = make_cues(&r, 0.0, &CueOptions { max_chars: 42, max_seconds: 5.0, duration: 10.4 });
        let seen: Vec<_> = c.iter().map(|c| (c.start, c.end, c.text.as_str())).collect();
        assert_eq!(seen, [(1.0, 1.5, "Bitti."), (5.0, 6.2, "Avrupa. Nispeden küçük."), (8.0, 8.7, "Evet."), (9.9, 10.4, "Son.")]);
        let t = c[1].words.as_ref().unwrap();
        assert_eq!(t.iter().map(|w| (w.at, w.text.as_str())).collect::<Vec<_>>(), [(0.0, "Avrupa."), (0.02, "Nispeden"), (0.6, "küçük.")]);
    }
    #[test]
    fn format_time_formats_hms_and_ms_with_comma_or_dot() {
        assert_eq!(format_time(3723.456, ","), "01:02:03,456");
        assert_eq!(format_time(3723.456, "."), "01:02:03.456");
        assert_eq!(format_time(0.0, ","), "00:00:00,000");
    }

    #[test]
    fn format_time_carries_rounding_overflow() {
        assert_eq!(format_time(59.9999, ","), "00:01:00,000");
        assert_eq!(format_time(3599.9996, "."), "01:00:00.000");
    }

    #[test]
    fn format_time_clamps_negative_and_non_finite() {
        assert_eq!(format_time(-5.0, ","), "00:00:00,000");
        assert_eq!(format_time(f64::NAN, "."), "00:00:00.000");
        assert_eq!(format_time(f64::INFINITY, ","), "00:00:00,000");
    }

    #[test]
    fn parse_subtitles_srt_with_bom_crlf_and_multiline() {
        let srt = "\u{FEFF}1\r\n00:00:01,250 --> 00:00:03,500\r\nHello\r\nworld\r\n\r\n2\r\n00:00:04,000 --> 00:00:05,005\r\nBye\r\n";
        assert_eq!(
            parse_subtitles(srt),
            vec![cue(1.25, 3.5, "Hello\nworld"), cue(4.0, 5.005, "Bye")]
        );
    }

    #[test]
    fn parse_subtitles_webvtt_with_metadata_note_and_style() {
        let vtt = [
            "WEBVTT - Example",
            "Kind: captions",
            "",
            "STYLE",
            "::cue { color: yellow; }",
            "",
            "NOTE Ignored comment",
            "",
            "cue-1",
            "00:01.200 --> 00:03.400 align:start position:10%",
            "First line",
            "Second line",
            "",
            "01:02:03.050 --> 01:02:05.000",
            "With hours",
        ]
        .join("\n");
        assert_eq!(
            parse_subtitles(&vtt),
            vec![
                cue(1.2, 3.4, "First line\nSecond line"),
                cue(3723.05, 3725.0, "With hours"),
            ]
        );
    }

    #[test]
    fn parse_subtitles_strips_tags_and_keeps_plain_comparisons() {
        let srt = [
            "1",
            "00:00:00,000 --> 00:00:02,000",
            "{\\an8}<i>Hello</i> <font color=\"red\"><00:00:00.500>world</font>",
            "",
            "2",
            "00:00:02,000 --> 00:00:04,000",
            "a < b & c > d {keep}",
        ]
        .join("\n");
        assert_eq!(
            parse_subtitles(&srt),
            vec![
                cue(0.0, 2.0, "Hello world"),
                cue(2.0, 4.0, "a < b & c > d {keep}"),
            ]
        );
    }

    #[test]
    fn parse_subtitles_decodes_entities_without_double_decoding() {
        let srt = "1\n00:00:01,000 --> 00:00:03,000\n&amp;lt;i&amp;gt; &lt;b&gt; &quot;hi&quot; &#39;ok&#39; &#x41;&nbsp;B &unknown;\n";
        assert_eq!(
            parse_subtitles(srt),
            vec![cue(1.0, 3.0, "&lt;i&gt; <b> \"hi\" 'ok' A B &unknown;")]
        );
    }

    #[test]
    fn parse_subtitles_skips_damaged_blocks_and_sorts() {
        let srt = [
            "bad block without timing",
            "",
            "1",
            "00:00:05,000 --> 00:00:07,000",
            "Later",
            "",
            "2",
            "00:75:00,000 --> 00:76:00,000",
            "Invalid minutes",
            "",
            "3",
            "00:00:04,000 --> 00:00:04,000",
            "Zero duration",
            "",
            "4",
            "00:00:04,000 --> 00:00:02,000",
            "Reversed",
            "",
            "5",
            "00:00:01,000 --> 00:00:02,000",
            "<i></i>{\\an8}   ",
            "",
            "6",
            "00:00:01,000 --> 00:00:03,000",
            "Earlier long",
            "",
            "7",
            "00:00:01,000 --> 00:00:02,000",
            "Earlier short",
        ]
        .join("\n");
        assert_eq!(
            parse_subtitles(&srt),
            vec![
                cue(1.0, 2.0, "Earlier short"),
                cue(1.0, 3.0, "Earlier long"),
                cue(5.0, 7.0, "Later"),
            ]
        );
    }

    #[test]
    fn parse_subtitles_preserves_turkish_and_handles_empty_and_bare_cr() {
        assert_eq!(parse_subtitles("   \n\n  "), Vec::new());
        let cr = "1\r00:00:00,500 --> 00:00:02,500\rİstanbul'da şğüöç İI\r";
        assert_eq!(
            parse_subtitles(cr),
            vec![cue(0.5, 2.5, "İstanbul'da şğüöç İI")]
        );
    }

    #[test]
    fn to_srt_and_to_vtt_empty() {
        assert_eq!(to_srt(&[]), "");
        assert_eq!(to_vtt(&[]), "WEBVTT\n");
    }

    #[test]
    fn to_srt_and_to_vtt_round_trip() {
        let cues = vec![
            cue(0.5, 2.25, "First\nline"),
            cue(3.0, 5.125, "İkinci satır"),
        ];
        let srt = to_srt(&cues);
        let vtt = to_vtt(&cues);
        assert!(srt.starts_with("1\n00:00:00,500 --> 00:00:02,250\n"));
        assert!(vtt.starts_with("WEBVTT\n\n00:00:00.500 --> 00:00:02.250\n"));
        assert_eq!(parse_subtitles(&srt), cues);
        assert_eq!(parse_subtitles(&vtt), cues);
    }

    #[test]
    fn make_cues_prefers_words_over_segments_with_relative_times_and_offset() {
        let cues = make_cues(
            &TranscriptResult {
                text: "wrong fallback".to_string(),
                segments: Some(vec![TranscriptSegment {
                    start: 0.0,
                    end: 10.0,
                    text: "segment fallback".to_string(),
                }]),
                words: Some(vec![
                    TranscriptWord {
                        word: " Hello".to_string(),
                        start: 1.0,
                        end: 1.4,
                    },
                    TranscriptWord {
                        word: " world.".to_string(),
                        start: 1.45,
                        end: 2.0,
                    },
                    TranscriptWord {
                        word: " Next".to_string(),
                        start: 2.1,
                        end: 2.6,
                    },
                ]),
            },
            10.0,
            &CueOptions {
                max_chars: 40,
                max_seconds: 5.0,
                duration: 10.0,
            },
        );
        assert_eq!(
            cues,
            vec![
                Cue {
                    start: 11.0,
                    end: 12.0,
                    text: "Hello world.".to_string(),
                    words: Some(vec![
                        Word {
                            at: 0.0,
                            end: 0.4,
                            text: "Hello".to_string(),
                        },
                        Word {
                            at: 0.45,
                            end: 1.0,
                            text: "world.".to_string(),
                        },
                    ]),
                },
                Cue {
                    start: 12.1,
                    end: 12.6,
                    text: "Next".to_string(),
                    words: Some(vec![Word {
                        at: 0.0,
                        end: 0.5,
                        text: "Next".to_string(),
                    }]),
                },
            ]
        );
    }

    #[test]
    fn make_cues_breaks_on_sentence_endings() {
        let cues = make_cues(
            &TranscriptResult {
                text: String::new(),
                segments: None,
                words: Some(vec![
                    TranscriptWord {
                        word: "One?".to_string(),
                        start: 0.0,
                        end: 0.3,
                    },
                    TranscriptWord {
                        word: "Two!\"".to_string(),
                        start: 0.3,
                        end: 0.6,
                    },
                    TranscriptWord {
                        word: "Three…".to_string(),
                        start: 0.6,
                        end: 0.9,
                    },
                    TranscriptWord {
                        word: "Four".to_string(),
                        start: 0.9,
                        end: 1.2,
                    },
                ]),
            },
            0.0,
            &CueOptions {
                max_chars: 100,
                max_seconds: 10.0,
                duration: 2.0,
            },
        );
        let texts: Vec<&str> = cues.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(texts, vec!["One?", "Two!\"", "Three…", "Four"]);
    }

    #[test]
    fn make_cues_breaks_only_when_pause_strictly_exceeds_0_6() {
        let cues = make_cues(
            &TranscriptResult {
                text: String::new(),
                segments: None,
                words: Some(vec![
                    TranscriptWord {
                        word: "a".to_string(),
                        start: 0.0,
                        end: 0.2,
                    },
                    TranscriptWord {
                        word: "b".to_string(),
                        start: 0.8,
                        end: 1.0,
                    },
                    TranscriptWord {
                        word: "c".to_string(),
                        start: 1.61,
                        end: 1.9,
                    },
                ]),
            },
            0.0,
            &CueOptions {
                max_chars: 100,
                max_seconds: 10.0,
                duration: 3.0,
            },
        );
        let texts: Vec<&str> = cues.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(texts, vec!["a b", "c"]);
    }

    #[test]
    fn make_cues_breaks_on_max_chars_and_max_seconds_keeping_long_words() {
        let cues = make_cues(
            &TranscriptResult {
                text: String::new(),
                segments: None,
                words: Some(vec![
                    TranscriptWord {
                        word: "supercalifragilistic".to_string(),
                        start: 0.0,
                        end: 0.5,
                    },
                    TranscriptWord {
                        word: "hi".to_string(),
                        start: 0.5,
                        end: 1.0,
                    },
                    TranscriptWord {
                        word: "there".to_string(),
                        start: 1.0,
                        end: 3.2,
                    },
                    TranscriptWord {
                        word: "friend".to_string(),
                        start: 3.2,
                        end: 3.6,
                    },
                ]),
            },
            0.0,
            &CueOptions {
                max_chars: 8,
                max_seconds: 2.0,
                duration: 4.0,
            },
        );
        let texts: Vec<&str> = cues.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(texts, vec!["supercalifragilistic", "hi", "there", "friend"]);
    }

    #[test]
    fn make_cues_preserves_turkish_casing_and_attaches_punctuation() {
        let cues = make_cues(
            &TranscriptResult {
                text: String::new(),
                segments: None,
                words: Some(vec![
                    TranscriptWord {
                        word: "İSTANBUL".to_string(),
                        start: 0.0,
                        end: 0.5,
                    },
                    TranscriptWord {
                        word: ",".to_string(),
                        start: 0.5,
                        end: 0.6,
                    },
                    TranscriptWord {
                        word: " ışıklı".to_string(),
                        start: 0.6,
                        end: 1.0,
                    },
                    TranscriptWord {
                        word: " Şehir".to_string(),
                        start: 1.0,
                        end: 1.5,
                    },
                ]),
            },
            0.0,
            &CueOptions {
                max_chars: 40,
                max_seconds: 5.0,
                duration: 2.0,
            },
        );
        assert_eq!(cues[0].text, "İSTANBUL, ışıklı Şehir");
    }

    #[test]
    fn make_cues_falls_back_to_segments_proportionally() {
        let cues = make_cues(
            &TranscriptResult {
                text: String::new(),
                segments: Some(vec![TranscriptSegment {
                    start: 0.0,
                    end: 12.0,
                    text: "aaaa bbbbbbbb".to_string(),
                }]),
                words: None,
            },
            2.0,
            &CueOptions {
                max_chars: 8,
                max_seconds: 10.0,
                duration: 12.0,
            },
        );
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0].text, "aaaa");
        assert_eq!(cues[1].text, "bbbbbbbb");
        assert_eq!(cues[0].start, 2.0);
        assert_eq!(cues[0].end, 6.0);
        assert_eq!(cues[1].start, 6.0);
        assert_eq!(cues[1].end, 14.0);
    }

    #[test]
    fn make_cues_splits_segment_exceeding_max_seconds() {
        let cues = make_cues(
            &TranscriptResult {
                text: String::new(),
                segments: Some(vec![TranscriptSegment {
                    start: 0.0,
                    end: 12.0,
                    text: "bir iki üç dört".to_string(),
                }]),
                words: None,
            },
            0.0,
            &CueOptions {
                max_chars: 100,
                max_seconds: 5.0,
                duration: 12.0,
            },
        );
        assert!(cues.len() >= 3);
        assert_eq!(cues[0].start, 0.0);
        assert_eq!(cues[cues.len() - 1].end, 12.0);
        let joined = cues
            .iter()
            .map(|c| c.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(joined, "bir iki üç dört");
    }

    #[test]
    fn make_cues_falls_back_to_whole_text_and_handles_blank_or_zero_duration() {
        let cues = make_cues(
            &TranscriptResult {
                text: "hello world again".to_string(),
                segments: None,
                words: None,
            },
            5.0,
            &CueOptions {
                max_chars: 12,
                max_seconds: 10.0,
                duration: 6.0,
            },
        );
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0].start, 5.0);
        assert_eq!(cues[1].end, 11.0);
        assert_eq!(
            make_cues(
                &TranscriptResult {
                    text: "   ".to_string(),
                    segments: None,
                    words: None,
                },
                0.0,
                &CueOptions {
                    max_chars: 20,
                    max_seconds: 5.0,
                    duration: 5.0,
                },
            ),
            Vec::new()
        );
        assert_eq!(
            make_cues(
                &TranscriptResult {
                    text: "hi".to_string(),
                    segments: None,
                    words: None,
                },
                0.0,
                &CueOptions {
                    max_chars: 20,
                    max_seconds: 5.0,
                    duration: 0.0,
                },
            ),
            Vec::new()
        );
    }

    #[test]
    fn make_cues_prevents_overlapping_cues() {
        let cues = make_cues(
            &TranscriptResult {
                text: String::new(),
                segments: None,
                words: Some(vec![
                    TranscriptWord {
                        word: "One.".to_string(),
                        start: 0.0,
                        end: 1.5,
                    },
                    TranscriptWord {
                        word: "Two.".to_string(),
                        start: 1.0,
                        end: 2.0,
                    },
                    TranscriptWord {
                        word: "Three.".to_string(),
                        start: 1.0,
                        end: 2.5,
                    },
                ]),
            },
            0.0,
            &CueOptions {
                max_chars: 40,
                max_seconds: 5.0,
                duration: 3.0,
            },
        );
        for i in 1..cues.len() {
            assert!(cues[i].start >= cues[i - 1].end);
            assert!(cues[i].end > cues[i].start);
        }
        assert!(cues[0].words.as_ref().unwrap()[0].end <= cues[0].end - cues[0].start);
    }

    #[test]
    fn wav_file_writes_valid_header() {
        let samples = [0.0_f32, 0.5, -0.5];
        let wav = wav_file(&samples, 16_000.0);
        assert_eq!(wav.len(), 44 + 6);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(read_u32_le(&wav, 4), 36 + 6);
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[12..16], b"fmt ");
        assert_eq!(read_u32_le(&wav, 16), 16);
        assert_eq!(read_u16_le(&wav, 20), 1);
        assert_eq!(read_u16_le(&wav, 22), 1);
        assert_eq!(read_u32_le(&wav, 24), 16_000);
        assert_eq!(read_u32_le(&wav, 28), 32_000);
        assert_eq!(read_u16_le(&wav, 32), 2);
        assert_eq!(read_u16_le(&wav, 34), 16);
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(read_u32_le(&wav, 40), 6);
    }

    #[test]
    fn wav_file_clamps_and_sanitizes_samples() {
        let wav = wav_file(
            &[-2.0, -1.0, 0.0, 1.0, 2.0, f32::NAN, f32::INFINITY],
            8_000.0,
        );
        assert_eq!(read_i16_le(&wav, 44), -32768);
        assert_eq!(read_i16_le(&wav, 46), -32768);
        assert_eq!(read_i16_le(&wav, 48), 0);
        assert_eq!(read_i16_le(&wav, 50), 32767);
        assert_eq!(read_i16_le(&wav, 52), 32767);
        assert_eq!(read_i16_le(&wav, 54), 0);
        assert_eq!(read_i16_le(&wav, 56), 0);
    }

    #[test]
    fn wav_file_handles_empty_samples() {
        let wav = wav_file(&[], 44_100.0);
        assert_eq!(wav.len(), 44);
        assert_eq!(read_u32_le(&wav, 40), 0);
    }

    #[test]
    fn to_base64_matches_standard_for_all_remainders() {
        let cases: &[(&[u8], &str)] = &[
            (&[], ""),
            (&[0], "AA=="),
            (&[0, 0], "AAA="),
            (&[77], "TQ=="),
            (&[77, 97], "TWE="),
            (&[77, 97, 110], "TWFu"),
            (&[255, 254, 253, 1, 2], "//79AQI="),
        ];
        for (input, expected) in cases {
            assert_eq!(to_base64(input), *expected);
        }
    }

    #[test]
    fn to_base64_encodes_30_mb_without_stack_overflow() {
        let size = 30 * 1024 * 1024;
        let mut big = vec![0u8; size];
        big[0] = 77;
        big[1] = 97;
        big[2] = 110;
        big[size - 3] = 65;
        big[size - 2] = 66;
        big[size - 1] = 67;
        let encoded = to_base64(&big);
        assert_eq!(encoded.len(), size.div_ceil(3) * 4);
        assert_eq!(&encoded[..4], "TWFu");
        assert_eq!(&encoded[encoded.len() - 4..], "QUJD");
    }

    #[test]
    fn chunk_plan_returns_empty_for_empty_invalid_or_silent() {
        assert_eq!(chunk_plan(&[], 1000.0, 10.0), Vec::new());
        assert_eq!(chunk_plan(&vec![0.0_f32; 1000], 1000.0, 10.0), Vec::new());
        assert_eq!(chunk_plan(&vec![0.5_f32; 1000], 0.0, 10.0), Vec::new());
        assert_eq!(chunk_plan(&vec![0.5_f32; 1000], 1000.0, 0.0), Vec::new());
    }

    #[test]
    fn chunk_plan_trims_outer_silence_only() {
        let rate = 1000usize;
        let mut samples = vec![0.0_f32; 8 * rate];
        samples[rate..3 * rate].fill(0.5);
        samples[5 * rate..6 * rate].fill(0.5);
        assert_eq!(
            chunk_plan(&samples, rate as f64, 10.0),
            vec![AudioChunk { from: 1.0, to: 6.0 }]
        );
    }

    #[test]
    fn chunk_plan_cuts_in_quietest_window_of_last_20_percent() {
        let rate = 1000usize;
        let mut samples = vec![0.5_f32; 15 * rate];
        samples[8600..8800].fill(0.0);
        let plan = chunk_plan(&samples, rate as f64, 10.0);
        assert_eq!(plan.len(), 2);
        assert_eq!(plan[0].from, 0.0);
        assert!(plan[0].to >= 8.6 && plan[0].to <= 8.8);
        assert_eq!(plan[1].from, plan[0].to);
        assert_eq!(plan[1].to, 15.0);
        for chunk in plan {
            assert!(chunk.to - chunk.from <= 10.0);
        }
    }

    #[test]
    fn chunk_plan_handles_max_seconds_shorter_than_200_ms() {
        let samples = vec![0.3_f32; 500];
        let plan = chunk_plan(&samples, 1000.0, 0.1);
        assert!(plan.len() >= 5);
        assert_eq!(plan[0].from, 0.0);
        assert_eq!(plan[plan.len() - 1].to, 0.5);
        for i in 1..plan.len() {
            assert_eq!(plan[i].from, plan[i - 1].to);
            assert!(plan[i].to - plan[i].from <= 0.1);
        }
    }

    #[test]
    fn request_body_builds_payload_with_and_without_language() {
        assert_eq!(
            request_body("AAAA", "openai/whisper", Some("tr")),
            json!({
                "model": "openai/whisper",
                "input_audio": { "data": "AAAA", "format": "wav" },
                "language": "tr",
                "response_format": "verbose_json",
                "timestamp_granularities": ["word", "segment"]
            })
        );
        let no_lang = request_body("BBBB", "openai/whisper", None);
        assert!(no_lang.get("language").is_none());
        let blank_lang = request_body("BBBB", "openai/whisper", Some("   "));
        assert!(blank_lang.get("language").is_none());
    }

    #[test]
    fn read_answer_parses_valid_response_with_segments_words_and_cost() {
        let ans = read_answer(
            200,
            &json!({
                "text": "Merhaba",
                "segments": [{ "start": 0, "end": 1, "text": "Merhaba" }, { "bad": true }],
                "words": [{ "word": "Merhaba", "start": 0, "end": 1 }, { "word": "missing" }],
                "usage": { "cost": 0.0042 }
            }),
        )
        .unwrap();
        assert_eq!(
            ans,
            ReadAnswerOk {
                result: TranscriptResult {
                    text: "Merhaba".to_string(),
                    segments: Some(vec![TranscriptSegment {
                        start: 0.0,
                        end: 1.0,
                        text: "Merhaba".to_string(),
                    }]),
                    words: Some(vec![TranscriptWord {
                        word: "Merhaba".to_string(),
                        start: 0.0,
                        end: 1.0,
                    }]),
                },
                cost: Some(0.0042),
            }
        );

        assert_eq!(
            read_answer(200, &json!({ "text": "", "cost": 0.001 })).unwrap(),
            ReadAnswerOk {
                result: TranscriptResult {
                    text: String::new(),
                    segments: None,
                    words: None,
                },
                cost: Some(0.001),
            }
        );
    }

    #[test]
    fn read_answer_maps_http_error_statuses() {
        assert_eq!(
            read_answer(401, &json!({ "error": { "message": "bad key" } }))
                .unwrap_err()
                .reason(),
            ReadAnswerErrorReason::Key
        );
        assert_eq!(
            read_answer(403, &json!({ "error": { "message": "forbidden" } }))
                .unwrap_err()
                .reason(),
            ReadAnswerErrorReason::Key
        );
        assert_eq!(
            read_answer(402, &json!({ "error": { "message": "no balance" } }))
                .unwrap_err()
                .reason(),
            ReadAnswerErrorReason::Credit
        );
        assert_eq!(
            read_answer(429, &json!({ "error": { "message": "slow down" } }))
                .unwrap_err()
                .reason(),
            ReadAnswerErrorReason::Limit
        );
        assert_eq!(
            read_answer(
                400,
                &json!({ "error": { "message": "response_format unsupported" } })
            )
            .unwrap_err()
            .reason(),
            ReadAnswerErrorReason::Format
        );
        assert_eq!(
            read_answer(
                400,
                &json!({ "error": { "message": "timestamp_granularities invalid" } })
            )
            .unwrap_err()
            .reason(),
            ReadAnswerErrorReason::Format
        );
        assert_eq!(
            read_answer(400, &json!({ "error": { "message": "bad audio" } }))
                .unwrap_err()
                .reason(),
            ReadAnswerErrorReason::Server
        );
        assert_eq!(
            read_answer(500, &json!("internal error"))
                .unwrap_err()
                .reason(),
            ReadAnswerErrorReason::Server
        );
    }

    #[test]
    fn read_answer_redacts_secrets_and_rejects_malformed_200() {
        let secret = "sk-or-v1-1234567890abcdef";
        let err401 = read_answer(
            401,
            &json!({ "error": { "message": format!("Invalid key {secret} with Bearer tok_987654321") } }),
        )
        .unwrap_err();
        assert!(!err401.message().contains(secret));
        assert!(!err401.message().contains("tok_987654321"));

        let err500 = read_answer(
            500,
            &json!({ "error": { "message": format!("Upstream error for {secret}") } }),
        )
        .unwrap_err();
        assert!(!err500.message().contains(secret));

        let bad200 = read_answer(200, &json!({ "hello": "world" })).unwrap_err();
        assert_eq!(bad200.reason(), ReadAnswerErrorReason::Server);
    }

    #[test]
    fn cue_words_clones_and_clamps_words_from_cue_start() {
        let cue = Cue {
            start: 1.0,
            end: 2.5,
            text: "Hi".to_string(),
            words: Some(vec![Word {
                at: 0.0,
                end: 0.5,
                text: "Hi".to_string(),
            }]),
        };
        let mut words = cue_words(&cue);
        assert_eq!(
            words,
            vec![Word {
                at: 0.0,
                end: 0.5,
                text: "Hi".to_string(),
            }]
        );
        words[0].text = "Changed".to_string();
        assert_eq!(cue.words.as_ref().unwrap()[0].text, "Hi");
        assert_eq!(cue_words(&super::tests::cue(0.0, 1.0, "None")), Vec::new());
    }
}
