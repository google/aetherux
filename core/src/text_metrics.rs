// Copyright 2026 Google LLC
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! Platform-measured and LRU-cached text metrics for 120Hz `<canvas>` rendering,
//! with a fast deterministic approximate fallback table.
//!
//! When `ctx.measureText(text)` is invoked inside a canvas `draw_fn`:
//! 1. We normalize the active CSS font specification (`ctx.font`) into a canonical `(font_family,
//!    font_size_tenths_px, font_weight)` tuple.
//! 2. We look up `(font_key, text)` in a process-wide thread-safe cache bounded by
//!    [`CANVAS_TEXT_METRICS_CACHE_ENTRIES`]. Cache hits complete in O(1) inside Rust without
//!    crossing FFI/JNI.
//! 3. On a cache miss, if the host platform has registered a thread-safe text measurement callback
//!    (`CTFont` / `CTLine` on iOS, `Paint.measureText` on Android) and the current frame has not
//!    exceeded [`CANVAS_TEXT_MEASURE_MAX_MISSES_PER_FRAME`], we query the platform once and store
//!    the result in the cache.
//! 4. Otherwise (headless tests, SSR, or per-frame miss cap exceeded), we compute
//!    width/ascent/descent using a built-in proportional/monospace advance-width table and cache
//!    the result.

use crate::constants::{
    CANVAS_TEXT_MEASURE_MAX_MISSES_PER_FRAME, CANVAS_TEXT_METRICS_CACHE_ENTRIES,
};
use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, OnceLock};

/// Measured horizontal advance and vertical font metrics in logical CSS pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextMetrics {
    pub width: f32,
    pub ascent: f32,
    pub descent: f32,
}

/// Canonicalized CSS font descriptor used as part of the text-metrics cache key.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FontSpec {
    pub family: String,
    /// Font size in tenths of a logical pixel (e.g. `120` = `12.0px`).
    pub size_tenths_px: u32,
    /// Numeric CSS font weight (`100..=900`, default `400`).
    pub weight: u16,
    pub is_monospace: bool,
}

impl FontSpec {
    /// Parses a CSS font shorthand (e.g. `"bold 14px Inter, sans-serif"`,
    /// `"600 12.5px/16px monospace"`, `"16px system-ui"`) or returns the
    /// default `"10px sans-serif"` specification.
    pub fn parse(css_font: &str) -> Self {
        let trimmed = css_font.trim();
        if trimmed.is_empty() {
            return Self {
                family: "sans-serif".to_string(),
                size_tenths_px: 100,
                weight: 400,
                is_monospace: false,
            };
        }

        let mut weight: u16 = 400;
        let mut size_px: f32 = 10.0;
        let mut family_start_idx: Option<usize> = None;

        // Split tokens up to the `<size>px` token; everything after it is font-family.
        let mut byte_offset = 0;
        for raw_token in trimmed.split_whitespace() {
            // Locate token offset in `trimmed` so we can slice the rest for font-family.
            if let Some(rel) = trimmed[byte_offset..].find(raw_token) {
                byte_offset += rel;
            }
            let next_offset = byte_offset + raw_token.len();

            let token_lower = raw_token.to_ascii_lowercase();
            // Strip optional `/line-height` suffix (e.g. `14px/1.4`).
            let size_part = token_lower.split('/').next().unwrap_or(&token_lower);

            if let Some(px_str) = size_part.strip_suffix("px") {
                if let Ok(parsed) = px_str.parse::<f32>() {
                    if parsed.is_finite() && parsed > 0.0 {
                        size_px = parsed.clamp(1.0, 512.0);
                        family_start_idx = Some(next_offset);
                        break;
                    }
                }
            } else if let Some(pt_str) = size_part.strip_suffix("pt") {
                if let Ok(parsed) = pt_str.parse::<f32>() {
                    if parsed.is_finite() && parsed > 0.0 {
                        size_px = (parsed * (4.0 / 3.0)).clamp(1.0, 512.0);
                        family_start_idx = Some(next_offset);
                        break;
                    }
                }
            } else if let Some(rem_str) =
                size_part.strip_suffix("rem").or_else(|| size_part.strip_suffix("em"))
            {
                if let Ok(parsed) = rem_str.parse::<f32>() {
                    if parsed.is_finite() && parsed > 0.0 {
                        size_px = (parsed * 16.0).clamp(1.0, 512.0);
                        family_start_idx = Some(next_offset);
                        break;
                    }
                }
            } else {
                match token_lower.as_str() {
                    "bold" | "bolder" => weight = 700,
                    "lighter" => weight = 300,
                    "normal" | "italic" | "oblique" | "small-caps" => {}
                    _ => {
                        if let Ok(w) = token_lower.parse::<u16>() {
                            if (100..=900).contains(&w) {
                                weight = w;
                            }
                        }
                    }
                }
            }
            byte_offset = next_offset;
        }

        let raw_family = family_start_idx
            .and_then(|idx| trimmed.get(idx..))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("sans-serif");

        // Normalize primary family name (first comma-separated entry, unquoted).
        let primary_family = raw_family
            .split(',')
            .next()
            .unwrap_or("sans-serif")
            .trim()
            .trim_matches(|c| c == '\'' || c == '"')
            .to_ascii_lowercase();

        let family =
            if primary_family.is_empty() { "sans-serif".to_string() } else { primary_family };

        let is_monospace = family.contains("mono")
            || family.contains("courier")
            || family.contains("consolas")
            || family.contains("menlo")
            || raw_family.to_ascii_lowercase().contains("monospace");

        let size_tenths_px = (size_px * 10.0).round() as u32;
        Self { family, size_tenths_px: size_tenths_px.max(10), weight, is_monospace }
    }

    #[inline]
    pub fn size_px(&self) -> f32 {
        (self.size_tenths_px as f32) * 0.1
    }
}

/// Host callback signature for measuring `(text, font_family, font_size_px, font_weight)`.
pub type PlatformMeasureTextFn =
    dyn Fn(&str, &str, f32, u16) -> Option<TextMetrics> + Send + Sync + 'static;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct CacheKey {
    font: FontSpec,
    text: String,
}

struct LruMetricsCache {
    map: HashMap<CacheKey, TextMetrics>,
    order: VecDeque<CacheKey>,
    max_entries: usize,
}

impl LruMetricsCache {
    fn new(max_entries: usize) -> Self {
        Self {
            map: HashMap::with_capacity(256),
            order: VecDeque::with_capacity(256),
            max_entries: max_entries.max(16),
        }
    }

    fn get(&self, key: &CacheKey) -> Option<TextMetrics> {
        self.map.get(key).copied()
    }

    fn insert(&mut self, key: CacheKey, metrics: TextMetrics) {
        if self.map.contains_key(&key) {
            self.map.insert(key, metrics);
            return;
        }
        while self.map.len() >= self.max_entries {
            if let Some(oldest) = self.order.pop_front() {
                self.map.remove(&oldest);
            } else {
                break;
            }
        }
        self.order.push_back(key.clone());
        self.map.insert(key, metrics);
    }

    fn clear(&mut self) {
        self.map.clear();
        self.order.clear();
    }
}

static METRICS_CACHE: OnceLock<Mutex<LruMetricsCache>> = OnceLock::new();
static PLATFORM_CALLBACK: OnceLock<Mutex<Option<Box<PlatformMeasureTextFn>>>> = OnceLock::new();

fn cache() -> &'static Mutex<LruMetricsCache> {
    METRICS_CACHE
        .get_or_init(|| Mutex::new(LruMetricsCache::new(CANVAS_TEXT_METRICS_CACHE_ENTRIES)))
}

fn callback_slot() -> &'static Mutex<Option<Box<PlatformMeasureTextFn>>> {
    PLATFORM_CALLBACK.get_or_init(|| Mutex::new(None))
}

/// Registers (or replaces) the host platform's native text measurement callback.
pub fn register_platform_measure_text(callback: Option<Box<PlatformMeasureTextFn>>) {
    if let Ok(mut guard) = callback_slot().lock() {
        *guard = callback;
    }
}

/// Measures `text` under `css_font`, consulting the process-wide LRU cache first,
/// then the registered platform callback (up to
/// [`CANVAS_TEXT_MEASURE_MAX_MISSES_PER_FRAME`] misses per frame), and falling
/// back to [`approximate_text_metrics`].
pub fn measure_text_cached(text: &str, css_font: &str, frame_misses: &mut u32) -> TextMetrics {
    let font = FontSpec::parse(css_font);
    if text.is_empty() {
        let size = font.size_px();
        return TextMetrics { width: 0.0, ascent: size * 0.8, descent: size * 0.2 };
    }

    // Cap cached string length so hostile scripts cannot bloat the cache with huge strings.
    if text.len() > 512 {
        return approximate_text_metrics(text, &font);
    }

    let key = CacheKey { font: font.clone(), text: text.to_string() };

    if let Ok(guard) = cache().lock() {
        if let Some(hit) = guard.get(&key) {
            return hit;
        }
    }

    let mut measured = None;
    // Past the per-frame miss cap with a platform callback registered, the
    // approximation is only a stand-in for this frame: don't cache it, so the
    // text is measured for real on a later frame.
    let mut deferred = false;
    if let Ok(cb_guard) = callback_slot().lock() {
        if let Some(cb) = cb_guard.as_ref() {
            if *frame_misses < CANVAS_TEXT_MEASURE_MAX_MISSES_PER_FRAME {
                *frame_misses = frame_misses.saturating_add(1);
                measured =
                    cb(text, &font.family, font.size_px(), font.weight).and_then(sanitize_metrics);
            } else {
                deferred = true;
            }
        }
    }

    let result = measured.unwrap_or_else(|| approximate_text_metrics(text, &font));

    if !deferred {
        if let Ok(mut guard) = cache().lock() {
            guard.insert(key, result);
        }
    }

    result
}

/// Rejects host metrics that are non-finite or negative.
fn sanitize_metrics(m: TextMetrics) -> Option<TextMetrics> {
    let ok = |v: f32| v.is_finite() && v >= 0.0;
    (ok(m.width) && ok(m.ascent) && ok(m.descent)).then_some(m)
}

/// Drops every cached measurement. Hosts call this when the font scale,
/// locale or installed fonts change.
pub fn clear_text_metrics_cache() {
    if let Ok(mut guard) = cache().lock() {
        guard.clear();
    }
}

/// Computes fast, deterministic approximate text metrics using a proportional
/// (or monospace) per-character advance width table tuned to Inter / SF Pro /
/// Roboto metrics.
pub fn approximate_text_metrics(text: &str, font: &FontSpec) -> TextMetrics {
    let size = font.size_px();
    let weight_scale = if font.weight >= 600 {
        1.0 + ((font.weight.min(900) - 400) as f32) * 0.00012
    } else {
        1.0
    };

    let mut max_line_em: f32 = 0.0;
    let mut current_line_em: f32 = 0.0;

    for ch in text.chars() {
        if ch == '\n' {
            if current_line_em > max_line_em {
                max_line_em = current_line_em;
            }
            current_line_em = 0.0;
            continue;
        }
        if ch == '\r' {
            continue;
        }
        let advance_em = if font.is_monospace {
            if is_wide_glyph(ch) {
                1.0
            } else {
                0.60
            }
        } else {
            char_advance_em(ch)
        };
        current_line_em += advance_em;
    }

    if current_line_em > max_line_em {
        max_line_em = current_line_em;
    }

    TextMetrics {
        width: max_line_em * size * weight_scale,
        ascent: size * 0.80,
        descent: size * 0.20,
    }
}

#[inline]
fn is_wide_glyph(ch: char) -> bool {
    let u = ch as u32;
    // CJK Unified Ideographs, Hiragana, Katakana, Hangul, Fullwidth forms, Emoji.
    (0x1100..=0x11FF).contains(&u)
        || (0x2E80..=0x9FFF).contains(&u)
        || (0xAC00..=0xD7AF).contains(&u)
        || (0xF900..=0xFAFF).contains(&u)
        || (0xFE30..=0xFE4F).contains(&u)
        || (0xFF00..=0xFF60).contains(&u)
        || (0x1F300..=0x1FAFF).contains(&u)
}

#[inline]
fn char_advance_em(ch: char) -> f32 {
    match ch {
        ' ' | '\u{00A0}' => 0.28,
        '\t' => 1.12,
        'i' | 'l' | '!' | '|' | '\'' | '`' | '.' | ',' | ':' | ';' => 0.26,
        'I' | 'j' | 'f' | 't' | 'r' | '(' | ')' | '[' | ']' | '{' | '}' | '"' | '/' | '\\' => 0.34,
        's' | 'c' | 'z' | 'v' | 'x' | 'y' | 'k' | 'J' | '-' | '_' | '*' | '?' => 0.48,
        'a' | 'b' | 'd' | 'e' | 'g' | 'h' | 'n' | 'o' | 'p' | 'q' | 'u' => 0.55,
        '0'..='9' | '$' | '+' | '=' | '<' | '>' | '~' | '^' => 0.56,
        'm' | 'w' => 0.82,
        'A' | 'B' | 'C' | 'D' | 'E' | 'F' | 'G' | 'H' | 'K' | 'L' | 'N' | 'O' | 'P' | 'Q' | 'R'
        | 'S' | 'T' | 'U' | 'V' | 'X' | 'Y' | 'Z' => 0.66,
        'M' | 'W' | '@' | '%' | '&' => 0.88,
        _ if is_wide_glyph(ch) => 1.00,
        _ => 0.56,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_css_font_specs() {
        let spec = FontSpec::parse("bold 14px Inter, sans-serif");
        assert_eq!(spec.family, "inter");
        assert_eq!(spec.size_tenths_px, 140);
        assert_eq!(spec.weight, 700);
        assert!(!spec.is_monospace);

        let mono = FontSpec::parse("600 12.5px/18px 'JetBrains Mono', monospace");
        assert_eq!(mono.family, "jetbrains mono");
        assert_eq!(mono.size_tenths_px, 125);
        assert_eq!(mono.weight, 600);
        assert!(mono.is_monospace);
    }

    #[test]
    fn approximate_metrics_distinguish_narrow_and_wide_runs() {
        let font = FontSpec::parse("16px sans-serif");
        let narrow = approximate_text_metrics("iiii", &font);
        let wide = approximate_text_metrics("MMMM", &font);
        assert!(wide.width > narrow.width * 2.5);
        assert!((narrow.ascent - 12.8).abs() < 1e-3);
        assert!((narrow.descent - 3.2).abs() < 1e-3);
    }

    #[test]
    fn caches_and_caps_platform_callback_misses_per_frame() {
        if let Ok(mut g) = cache().lock() {
            g.clear();
        }
        let call_count = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
        let counter_clone = std::sync::Arc::clone(&call_count);
        register_platform_measure_text(Some(Box::new(move |text, _family, size, _weight| {
            counter_clone.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Some(TextMetrics {
                width: (text.len() as f32) * size * 0.5,
                ascent: size * 0.75,
                descent: size * 0.25,
            })
        })));

        let mut frame_misses = 0;
        let first = measure_text_cached("AAPL $182.50", "12px Inter", &mut frame_misses);
        let second = measure_text_cached("AAPL $182.50", "12px Inter", &mut frame_misses);
        assert_eq!(first, second);
        assert_eq!(frame_misses, 1);
        assert_eq!(call_count.load(std::sync::atomic::Ordering::SeqCst), 1);

        // When frame_misses is already at the cap, fallback is used without invoking callback.
        let mut capped_misses = CANVAS_TEXT_MEASURE_MAX_MISSES_PER_FRAME;
        let fallback = measure_text_cached("Uncached label", "12px Inter", &mut capped_misses);
        assert!(fallback.width > 0.0);
        assert_eq!(call_count.load(std::sync::atomic::Ordering::SeqCst), 1);
        // ...and the stand-in is not cached: the next frame measures it.
        let mut next_frame = 0;
        let measured = measure_text_cached("Uncached label", "12px Inter", &mut next_frame);
        assert_eq!(call_count.load(std::sync::atomic::Ordering::SeqCst), 2);
        assert_eq!(measured.width, 14.0 * 12.0 * 0.5);

        // Garbage host metrics fall back to the approximation.
        register_platform_measure_text(Some(Box::new(|_, _, _, _| {
            Some(TextMetrics { width: f32::NAN, ascent: -1.0, descent: 0.0 })
        })));
        let mut misses = 0;
        let sane = measure_text_cached("NaN host", "12px Inter", &mut misses);
        assert!(sane.width.is_finite() && sane.width > 0.0);

        clear_text_metrics_cache();
        register_platform_measure_text(None);
    }
}
