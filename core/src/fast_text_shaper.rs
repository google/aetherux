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

//! BiDi level analysis, UAX #14 line breaking, HarfBuzz shaping, and glyph positioning.

use super::*;

#[inline]
pub(crate) fn quantize_q8(v: f32) -> u32 {
    if !v.is_finite() || v <= 0.0 {
        0
    } else {
        (v * 256.0 + 0.5) as u32
    }
}

#[inline]
pub(crate) fn quantize_signed_q8(v: f32) -> i32 {
    if !v.is_finite() {
        0
    } else {
        (v * 256.0).round() as i32
    }
}

/// Checks if `text` contains any BiDi/RTL codepoints, complex Indic/SE-Asian scripts, or color
/// emoji that should be delegated to Android's platform `StaticLayout`.
///
/// The LTR and first-strong isolates and their terminator ([`is_ltr_bidi_isolate`]) are not
/// delegated: any text with a strong RTL character already is, so an FSI resolves to LTR, and an
/// LTR isolate in such text keeps the logical order. They are invisible and zero-width.
///
/// With per-cluster `font_fallback` ([`font_fallback_active`]), emoji, variation selectors and
/// joiners are shaped here too, and so are Hebrew, Arabic and the bidi controls
/// ([`is_fast_text_bidi_char`]): such text is laid out with bidi levels ([`resolve_bidi`]).
pub(crate) fn requires_platform_fallback(text: &str, font_fallback: bool) -> bool {
    if text.is_ascii() {
        return false;
    }
    for ch in text.chars() {
        let u = ch as u32;
        if u < 0x80 || is_ltr_bidi_isolate(ch) {
            continue;
        }
        if font_fallback
            && (matches!(u, 0x200C | 0x200D | 0xFE00..=0xFE0F)
                || u >= 0x1F000
                || is_fast_text_bidi_char(u))
        {
            continue;
        }
        // BiDi controls, Hebrew, Arabic, Syriac, Thaana, NKo, Samaritan, Mandaic, Indic/SE Asian,
        // Tibetan, Myanmar, Khmer, Mongolian, RTL presentation forms, variation selectors, emoji.
        if (0x0590..=0x109F).contains(&u)
            || (0x1700..=0x18AF).contains(&u)
            || (0x1900..=0x1AAF).contains(&u)
            || (0x200C..=0x200F).contains(&u)
            || (0x202A..=0x202E).contains(&u)
            || (0x2066..=0x2069).contains(&u)
            || (0xFE00..=0xFE0F).contains(&u)
            || (0xFB1D..=0xFDFF).contains(&u)
            || (0xFE70..=0xFEFF).contains(&u)
            || u >= 0x1F000
        {
            return true;
        }
    }
    false
}

/// Right-to-left text FastText lays out itself when font fallback is active: Hebrew, Arabic
/// (with its supplement, extended blocks and presentation forms) and the bidi marks, embeddings,
/// overrides and isolates. Other RTL scripts (Syriac, Thaana, NKo, ...) still fall back.
#[inline]
pub(crate) fn is_fast_text_bidi_char(u: u32) -> bool {
    matches!(
        u,
        0x0590..=0x06FF
            | 0x0750..=0x077F
            | 0x0870..=0x08FF
            | 0x200E
            | 0x200F
            | 0x202A..=0x202E
            | 0x2066..=0x2069
            | 0xFB1D..=0xFDFF
            | 0xFE70..=0xFEFE
    )
}

/// Word cache tag bit for words shaped right-to-left.
pub(crate) const WORD_TAG_RTL: u32 = 1 << 31;

/// Paragraph cache key bit (with the locale id) for a right-to-left layout direction.
pub(crate) const PARA_KEY_RTL: u32 = 1 << 31;

/// A paragraph's resolved bidi embedding levels (UAX #9, `unicode_bidi`).
pub(crate) struct BidiLevels {
    /// Level of each byte of the text.
    pub(crate) levels: Box<[u8]>,
    /// `(start byte, level)` of each paragraph (the text split after `'\n'`), ascending.
    pub(crate) paragraphs: Box<[(u32, u8)]>,
}

impl BidiLevels {
    /// The level of the paragraph containing `byte`.
    pub(crate) fn paragraph_level_at(&self, byte: usize) -> u8 {
        let idx = self.paragraphs.partition_point(|&(start, _)| start as usize <= byte);
        self.paragraphs.get(idx.saturating_sub(1)).map_or(0, |&(_, level)| level)
    }
}

/// Bidi levels of `text`, or `None` in an LTR layout when it is all left-to-right (level 0
/// throughout), the common case. (In an RTL layout the levels are kept even then: they also give
/// each line's paragraph direction, for alignment.) As in CSS, every paragraph's base direction
/// is the layout direction (`default_rtl`, the element's `direction`), not its first strong
/// character: English in a `dir="rtl"` element is an RTL paragraph, so `text-align: start` puts
/// it on the right. `dir="auto"` is resolved to a concrete direction on the node before layout.
pub(crate) fn resolve_bidi(text: &str, default_rtl: bool) -> Option<BidiLevels> {
    if text.is_empty() || (text.is_ascii() && !default_rtl) {
        return None;
    }
    let mut levels: Vec<u8> = Vec::with_capacity(text.len());
    let mut paragraphs: Vec<(u32, u8)> = Vec::new();
    let mut any_rtl = false;
    for para in text.split_inclusive('\n') {
        let rtl = default_rtl;
        let base = if rtl { unicode_bidi::Level::rtl() } else { unicode_bidi::Level::ltr() };
        paragraphs.push((levels.len() as u32, base.number()));
        let info = unicode_bidi::BidiInfo::new(para, Some(base));
        // Any non-zero level matters: an isolate inside LTR text gets level 2.
        any_rtl |= rtl || info.levels.iter().any(|l| l.number() != 0);
        levels.extend(info.levels.iter().map(|l| l.number()));
    }
    if !any_rtl && !default_rtl {
        return None;
    }
    Some(BidiLevels {
        levels: levels.into_boxed_slice(),
        paragraphs: paragraphs.into_boxed_slice(),
    })
}

pub(crate) fn resolve_indicator_bidi(ind_text: &str, para_rtl: bool) -> Option<BidiLevels> {
    if ind_text.is_empty() || (ind_text.is_ascii() && !para_rtl) {
        return None;
    }
    let base = if para_rtl { unicode_bidi::Level::rtl() } else { unicode_bidi::Level::ltr() };
    let info = unicode_bidi::BidiInfo::new(ind_text, Some(base));
    let any_non_zero = para_rtl || info.levels.iter().any(|l| l.number() != 0);
    if !any_non_zero {
        return None;
    }
    let levels: Vec<u8> = info.levels.iter().map(|l| l.number()).collect();
    Some(BidiLevels {
        levels: levels.into_boxed_slice(),
        paragraphs: Box::new([(0, base.number())]),
    })
}

/// FastText's bidi level of each UTF-16 unit of `text` ([`resolve_bidi`]; rule L1 not applied),
/// for comparison with the platform's ICU bidi on device.
pub fn bidi_levels_utf16(text: &str, default_rtl: bool) -> Vec<u8> {
    let bidi = resolve_bidi(text, default_rtl);
    let mut out = Vec::with_capacity(text.len());
    for (i, ch) in text.char_indices() {
        let level = bidi.as_ref().map_or(0, |b| b.levels[i]);
        out.extend(std::iter::repeat_n(level, ch.len_utf16()));
    }
    out
}

/// `glyphs` (one line, logical order) in visual order: UAX #9 rule L2 over the glyphs' levels.
/// Glyphs past the text (the ellipsis) take the paragraph level. Trailing whitespace (rule L1)
/// has already been trimmed from the line.
pub(crate) fn visual_order(
    glyphs: &[ShapedGlyph],
    bidi: Option<&BidiLevels>,
    indicator_bidi: Option<&BidiLevels>,
    paragraph_level: u8,
) -> Vec<ShapedGlyph> {
    let level_of = |g: &ShapedGlyph| -> u8 {
        if (g.cluster & CLUSTER_INDICATOR_BIT) != 0 {
            let ind_byte = (g.cluster & !CLUSTER_INDICATOR_BIT) as usize;
            let l = indicator_bidi.and_then(|b| b.levels.get(ind_byte).copied()).unwrap_or(0);
            if (paragraph_level & 1) == 1 && l == 0 {
                2
            } else {
                l
            }
        } else {
            bidi.and_then(|b| b.levels.get(g.cluster as usize).copied()).unwrap_or(paragraph_level)
        }
    };
    let levels: Vec<u8> = glyphs.iter().map(level_of).collect();
    let mut out = glyphs.to_vec();
    let Some(&max_level) = levels.iter().max() else {
        return out;
    };
    let Some(lowest_odd) = levels.iter().map(|&l| l | 1).min() else {
        return out;
    };
    let mut order: Vec<usize> = (0..glyphs.len()).collect();
    let mut level = max_level;
    while level >= lowest_odd && level > 0 {
        let mut i = 0;
        while i < order.len() {
            if levels[order[i]] >= level {
                let start = i;
                while i < order.len() && levels[order[i]] >= level {
                    i += 1;
                }
                order[start..i].reverse();
            } else {
                i += 1;
            }
        }
        level -= 1;
    }
    for (slot, &idx) in out.iter_mut().zip(&order) {
        *slot = glyphs[idx];
    }
    out
}

/// LEFT-TO-RIGHT ISOLATE, FIRST STRONG ISOLATE or POP DIRECTIONAL ISOLATE, which ICU message
/// formatting wraps around arguments (`{count}` becomes `"\u{2068}1\u{2069}"`). Default ignorable:
/// shaped to a zero-advance glyph that draws nothing.
#[inline]
pub(crate) fn is_ltr_bidi_isolate(ch: char) -> bool {
    matches!(ch, '\u{2066}' | '\u{2068}' | '\u{2069}')
}

/// U+200B, a line-break opportunity that draws nothing (UAX #14 class ZW).
pub(crate) const ZERO_WIDTH_SPACE: char = '\u{200B}';
/// U+2060, which forbids a line break on either side and draws nothing (UAX #14 class WJ).
pub(crate) const WORD_JOINER: char = '\u{2060}';

#[inline]
pub(crate) fn is_breakable_whitespace(ch: char) -> bool {
    matches!(
        ch,
        ' ' | '\t'
            | '\u{1680}'
            | '\u{2000}'..='\u{2006}'
            | '\u{2008}'..='\u{200A}'
            | '\u{205F}'
            | '\u{3000}'
    )
}

/// Closing punctuation, exclamation/question marks and separators: UAX #14 CL / CP / EX / IS
/// (LB13), which never start a line after an ideograph or emoji.
#[inline]
pub(crate) fn is_no_break_before(ch: char) -> bool {
    matches!(
        ch,
        '!' | '?'
            | ','
            | '.'
            | ':'
            | ';'
            | ')'
            | ']'
            | '}'
            | '\u{3001}'
            | '\u{3002}'
            | '\u{FF0C}'
            | '\u{FF0E}'
            | '\u{FF01}'
            | '\u{FF1F}'
            | '\u{FF1A}'
            | '\u{FF1B}'
            | '\u{FF09}'
            | '\u{300D}'
            | '\u{300F}'
            | '\u{3011}'
            | '\u{3015}'
            | '\u{3009}'
            | '\u{300B}'
    )
}

/// Emoji and regional indicators in the supplementary pictograph blocks, which UAX #14 classes
/// as ID / EB / RI (line breaks allowed around them).
#[inline]
fn is_emoji_line_break_base(u: u32) -> bool {
    (0x1F000..=0x1FAFF).contains(&u) && !(0x1F3FB..=0x1F3FF).contains(&u)
}

#[inline]
fn is_cjk_ideograph(u: u32) -> bool {
    (0x3040..=0x30FF).contains(&u)
        || (0x3400..=0x4DBF).contains(&u)
        || (0x4E00..=0x9FFF).contains(&u)
        || (0xAC00..=0xD7AF).contains(&u)
        || (0xF900..=0xFAFF).contains(&u)
}

/// Computes UAX #14 break flags (`BREAK_NONE`, `BREAK_ALLOWED`, `BREAK_MANDATORY`) and packed
/// `BREAK_GRAPHEME_CONT` bit at each UTF-8 byte index for `text`.
pub(crate) fn compute_text_analysis(text: &str) -> Box<[u8]> {
    let len = text.len();
    let mut break_flags = vec![BREAK_NONE; len + 1];
    if text.is_ascii() {
        let bytes = text.as_bytes();
        for idx in 1..bytes.len() {
            let p = bytes[idx - 1];
            let c = bytes[idx];
            if p == b'\r' && c == b'\n' {
                break_flags[idx] = BREAK_GRAPHEME_CONT;
            } else if p == b'\n' || p == b'\r' {
                break_flags[idx] = BREAK_MANDATORY;
            } else if (p == b' ' || p == b'\t' || p == b'-' || p == b'/')
                && c != b' '
                && c != b'\t'
                && c != b'\n'
                && c != b'\r'
            {
                break_flags[idx] = BREAK_ALLOWED;
            }
        }
        if let Some(&last) = bytes.last() {
            if last == b'\n' || last == b'\r' {
                break_flags[len] = BREAK_MANDATORY;
            }
        }
        return break_flags.into_boxed_slice();
    }

    // Extended grapheme clusters (UAX #29: combining marks, ZWJ emoji sequences, regional
    // indicator pairs, emoji modifiers, Hangul jamo, CR LF, ...) are never split across lines.
    let mut grapheme_start = vec![false; len + 1];
    for (start, _) in text.grapheme_indices(true) {
        grapheme_start[start] = true;
    }
    let mut prev_ch: Option<char> = None;
    // Base (first) character of the previous grapheme cluster; the soft-break rules look at it
    // so a trailing mark or variation selector doesn't hide an ideograph or emoji.
    let mut prev_base: Option<char> = None;
    for (idx, ch) in text.char_indices() {
        let u = ch as u32;
        let mut is_cont = false;
        if idx > 0 && !grapheme_start[idx] {
            is_cont = true;
            break_flags[idx] |= BREAK_GRAPHEME_CONT;
        }
        if let (Some(last), Some(p)) = (prev_ch, prev_base) {
            if last == '\n' {
                break_flags[idx] |= BREAK_MANDATORY;
            } else if last == '\r' && ch != '\n' {
                break_flags[idx] |= BREAK_MANDATORY;
            } else if !is_cont {
                if p == WORD_JOINER || ch == WORD_JOINER {
                    // UAX #14 WJ: never a break on either side (`word-break: keep-all` joins
                    // CJK characters with it; see `UpbNodeTree::rendered_text_value`).
                } else if p == ZERO_WIDTH_SPACE
                    && !is_breakable_whitespace(ch)
                    && ch != '\n'
                    && ch != '\r'
                {
                    // UAX #14 ZW: a break after it (`word-break: break-all` puts one between
                    // letters).
                    break_flags[idx] |= BREAK_ALLOWED;
                } else if is_breakable_whitespace(p)
                    && !is_breakable_whitespace(ch)
                    && ch != '\n'
                    && ch != '\r'
                {
                    break_flags[idx] |= BREAK_ALLOWED;
                } else if (p == '-'
                    || p == '\u{2010}'
                    || p == '\u{2013}'
                    || p == '\u{2014}'
                    || p == '/')
                    && !is_breakable_whitespace(ch)
                    && ch != '\n'
                    && ch != '\r'
                {
                    break_flags[idx] |= BREAK_ALLOWED;
                } else if (is_cjk_ideograph(p as u32)
                    || is_cjk_ideograph(u)
                    || is_emoji_line_break_base(p as u32)
                    || is_emoji_line_break_base(u))
                    && !is_breakable_whitespace(ch)
                    && !is_no_break_before(ch)
                    && ch != '\n'
                    && ch != '\r'
                {
                    // UAX #14 ID / EB / RI: break around ideographs and emoji (RI pairs and
                    // emoji sequences stay whole as grapheme clusters).
                    break_flags[idx] |= BREAK_ALLOWED;
                }
            }
        }
        prev_ch = Some(ch);
        if !is_cont {
            prev_base = Some(ch);
        }
    }
    if let Some(p) = prev_ch {
        if p == '\n' || p == '\r' {
            break_flags[len] |= BREAK_MANDATORY;
        }
    }
    break_flags.into_boxed_slice()
}

#[inline]
pub(crate) fn base_glyph_h_advance(face: &Face<'_>, glyph: GlyphId) -> u32 {
    let ttf = face.as_ref();
    if ttf.is_variable()
        && ttf.has_non_default_variation_coordinates()
        && ttf.tables().hvar.is_none()
        && ttf.tables().vvar.is_none()
        && ttf.glyph_phantom_points(glyph).is_none()
    {
        return ttf
            .glyph_bounding_box(glyph)
            .map(|bbox| (bbox.x_max + bbox.x_min).max(0) as u32)
            .unwrap_or(0);
    }
    if ttf.tables().hmtx.is_some() {
        ttf.glyph_hor_advance(glyph).unwrap_or(0) as u32
    } else {
        ttf.units_per_em().max(1) as u32
    }
}

/// The advance in pixels of glyph `gid` of `face` at `size_px`, shaped with `pos_x_advance`
/// (font units, kerning included), in the platform's [`glyph_advance_mode`].
#[inline]
fn hinted_glyph_h_advance(
    face: &Face<'_>,
    gid: u32,
    pos_x_advance: i32,
    size_px: f32,
    letter_spacing_px: f32,
) -> f32 {
    let advance_units = base_glyph_h_advance(face, GlyphId(gid as u16));
    let upem = face.as_ref().units_per_em();
    glyph_advance_px(glyph_advance_mode(), advance_units, pos_x_advance, upem, size_px)
        + letter_spacing_px
}

#[inline]
fn synthetic_char_advance(ch: char, size_px: f32, family_code: u8, weight: u16) -> f32 {
    if ch == '\n' || ch == '\r' || is_ltr_bidi_isolate(ch) || is_default_ignorable(ch as u32) {
        return 0.0;
    }
    if family_code == 3 {
        return (size_px * 0.60 + 0.5).floor();
    }
    let ratio = match ch {
        ' ' => 0.25,
        'i' | 'l' | 'I' | '.' | ',' | ':' | ';' | '!' | '|' | '\'' => 0.28,
        'j' | 'f' | 't' | 'r' | '(' | ')' | '[' | ']' => 0.35,
        'm' | 'w' | 'M' | 'W' => 0.82,
        'A'..='Z' => 0.66,
        '0'..='9' => 0.56,
        _ => 0.52,
    };
    let weight_scale = if weight >= 600 { 1.04 } else { 1.0 };
    (size_px * ratio * weight_scale + 0.5).floor()
}

#[derive(Clone, Copy)]
pub(crate) struct ResolvedStyleSlice {
    pub(crate) start_byte: usize,
    pub(crate) end_byte: usize,
    pub(crate) font_id: i32,
    pub(crate) family_code: u8,
    pub(crate) weight: u16,
    pub(crate) italic: bool,
    pub(crate) size_px: f32,
    pub(crate) letter_spacing_px: f32,
    pub(crate) fg_argb: i32,
    pub(crate) bg_argb: i32,
    pub(crate) decoration_flags: i32,
}

/// Outcome of shaping a slice (or a whole paragraph).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ShapeOutcome {
    Done,
    /// A cluster no face draws: the paragraph falls back to the platform.
    Fallback,
    /// Clusters the resolver has to be asked about first ([`resolve_fallback_misses`]).
    Unresolved,
}

enum TokenShape {
    Glyphs(Vec<CachedWordGlyph>),
    Missing,
    Unresolved,
}

/// Shapes `token[start..end]` with `font`, the rest of `token` as context, appending to `out`.
/// `rtl` (an odd bidi level) shapes right-to-left (joining, mirroring); the glyphs are still
/// appended in logical order, as the RTL output is read backwards, and the line is reordered
/// visually when positioned ([`position_glyph_runs`]).
/// `false` (and nothing appended) if a character that needs a glyph has none.
#[allow(clippy::too_many_arguments)]
fn shape_run(
    state: &mut ThreadLocalFastTextState,
    font: &LoadedFont,
    size_px: f32,
    token: &str,
    start: usize,
    end: usize,
    rtl: bool,
    ctx: &ShapeCtx,
    out: &mut Vec<CachedWordGlyph>,
) -> bool {
    let Some(base_face) = font.face.as_ref() else {
        return false;
    };
    let mut face = base_face.clone();
    if !font.is_color {
        face.set_points_per_em(Some(size_px));
        let _ = face.set_variation(Tag::from_bytes(b"opsz"), size_px.clamp(17.0, 96.0));
    }
    let face = &face;
    let scale = size_px / (font.upem.max(1) as f32);
    let strike_ppem = select_bitmap_strike_ppem(&font.bitmap_strike_ppems, size_px);
    let run = &token[start..end];
    let mut ubuf = state.scratch_ubuf.take().unwrap_or_else(UnicodeBuffer::new);
    ubuf.push_str(run);
    if start > 0 {
        ubuf.set_pre_context(&token[..start]);
    }
    if end < token.len() {
        ubuf.set_post_context(&token[end..]);
    }
    if let Some(language) = &ctx.language {
        ubuf.set_language(language.clone());
    }
    ubuf.guess_segment_properties();
    ubuf.set_direction(if rtl {
        rustybuzz::Direction::RightToLeft
    } else {
        rustybuzz::Direction::LeftToRight
    });
    let gbuf = rustybuzz::shape(face, &[], ubuf);
    let base_len = out.len();
    let mut ok = true;
    let infos = gbuf.glyph_infos();
    let positions = gbuf.glyph_positions();
    for k in 0..infos.len() {
        let idx = if rtl { infos.len() - 1 - k } else { k };
        let (info, pos) = (&infos[idx], &positions[idx]);
        if info.glyph_id == 0xFFFF {
            continue;
        }
        let cl = info.cluster as usize;
        let ch_at = run[cl..].chars().next().unwrap_or(' ');
        let cluster_rel = (start + cl) as u32;
        if is_default_ignorable(ch_at as u32) {
            // Hidden (a zero-advance space glyph) or, without one, `.notdef`: zero-width
            // either way, and `.notdef` is not drawn. Covers the ICU message isolates.
            if info.glyph_id != 0 {
                out.push(CachedWordGlyph {
                    glyph_id: info.glyph_id,
                    font_id: font.font_id,
                    cluster_rel,
                    x_advance_px: 0.0,
                    x_offset_px: 0.0,
                    y_offset_px: 0.0,
                });
            }
            continue;
        }
        if info.glyph_id == 0 && !ch_at.is_whitespace() && !ch_at.is_control() {
            ok = false;
            break;
        }
        let x_advance_px = if strike_ppem != 0 {
            bitmap_strike_glyph_h_advance(face, info.glyph_id, strike_ppem, size_px)
        } else {
            #[cfg(target_vendor = "apple")]
            let apple_sbix_adv = if font.is_color && face.as_ref().tables().sbix.is_some() {
                super::apple_font_matcher::sbix_glyph_advance_px(
                    font,
                    size_px,
                    info.glyph_id as u16,
                )
            } else {
                None
            };
            #[cfg(not(target_vendor = "apple"))]
            let apple_sbix_adv: Option<f32> = None;

            apple_sbix_adv.unwrap_or_else(|| {
                hinted_glyph_h_advance(face, info.glyph_id, pos.x_advance, size_px, 0.0)
            })
        };
        out.push(CachedWordGlyph {
            glyph_id: info.glyph_id,
            font_id: font.font_id,
            cluster_rel,
            x_advance_px,
            x_offset_px: (pos.x_offset as f32) * scale,
            y_offset_px: (pos.y_offset as f32) * scale,
        });
    }
    state.scratch_ubuf = Some(gbuf.clear());
    if !ok {
        out.truncate(base_len);
    }
    ok
}

/// Shapes one word (or space run) of a slice whose face is `primary`: in that face when it draws
/// all of it, else itemized into grapheme clusters ([`choose_face`]) and shaped per run of
/// clusters sharing a face and a bidi direction, with the token as context. `levels` are the
/// token's bidi levels per byte (`None`: all left-to-right). Unanswered resolver questions are
/// pushed onto `misses`.
#[allow(clippy::too_many_arguments)]
fn shape_token(
    state: &mut ThreadLocalFastTextState,
    mgr: &FontManager,
    primary: &LoadedFont,
    slice: &ResolvedStyleSlice,
    token: &str,
    levels: Option<&[u8]>,
    ctx: &ShapeCtx,
    misses: &mut Vec<(FallbackKey, String)>,
) -> TokenShape {
    let rtl_at = |byte: usize| levels.is_some_and(|l| l.get(byte).is_some_and(|v| v & 1 == 1));
    let mut glyphs = Vec::with_capacity(token.len());
    if let Some(rtl) = uniform_direction(levels) {
        if !token_may_need_fallback(token)
            && shape_run(
                state,
                primary,
                slice.size_px,
                token,
                0,
                token.len(),
                rtl,
                ctx,
                &mut glyphs,
            )
        {
            return TokenShape::Glyphs(glyphs);
        }
    }
    let mut prev: Option<i32> = None;
    // (face, rtl, start byte) of the run being collected.
    let mut run: Option<(i32, bool, usize)> = None;
    let mut unresolved = false;
    for (start, cluster) in token.grapheme_indices(true) {
        let face_id = match choose_face(mgr, primary, slice, cluster, prev, ctx) {
            FaceChoice::Face(id) => id,
            FaceChoice::Unresolved(key) => {
                unresolved = true;
                misses.push((key, cluster.to_string()));
                prev = None;
                continue;
            }
            FaceChoice::Missing => return TokenShape::Missing,
        };
        prev = Some(face_id);
        if unresolved {
            continue;
        }
        let rtl = rtl_at(start);
        match run {
            Some((id, run_rtl, _)) if id == face_id && run_rtl == rtl => {}
            Some((id, run_rtl, run_start)) => {
                let Some(font) = mgr.font_by_id(id) else {
                    return TokenShape::Missing;
                };
                if !shape_run(
                    state,
                    font,
                    slice.size_px,
                    token,
                    run_start,
                    start,
                    run_rtl,
                    ctx,
                    &mut glyphs,
                ) {
                    return TokenShape::Missing;
                }
                run = Some((face_id, rtl, start));
            }
            None => run = Some((face_id, rtl, start)),
        }
    }
    if unresolved {
        return TokenShape::Unresolved;
    }
    if let Some((id, run_rtl, run_start)) = run {
        let Some(font) = mgr.font_by_id(id) else {
            return TokenShape::Missing;
        };
        if !shape_run(
            state,
            font,
            slice.size_px,
            token,
            run_start,
            token.len(),
            run_rtl,
            ctx,
            &mut glyphs,
        ) {
            return TokenShape::Missing;
        }
    }
    TokenShape::Glyphs(glyphs)
}

/// The direction of a token whose bidi `levels` all have the same parity (`Some(true)`: RTL),
/// `None` if they are mixed.
#[inline]
fn uniform_direction(levels: Option<&[u8]>) -> Option<bool> {
    let Some(levels) = levels else {
        return Some(false);
    };
    let Some(&first) = levels.first() else {
        return Some(false);
    };
    let rtl = first & 1 == 1;
    levels.iter().all(|v| (v & 1 == 1) == rtl).then_some(rtl)
}

/// Shapes one style slice of `full_text` into `out_all`. `bidi`: the paragraph's levels, `None`
/// when it is all left-to-right.
#[allow(clippy::too_many_arguments)]
pub(crate) fn shape_slice(
    state: &mut ThreadLocalFastTextState,
    mgr: &FontManager,
    full_text: &str,
    slice: &ResolvedStyleSlice,
    break_flags: &[u8],
    bidi: Option<&BidiLevels>,
    ctx: &ShapeCtx,
    out_all: &mut Vec<ShapedGlyph>,
    misses: &mut Vec<(FallbackKey, String)>,
) -> ShapeOutcome {
    let sub = &full_text[slice.start_byte..slice.end_byte];
    if sub.is_empty() {
        return ShapeOutcome::Done;
    }
    // The slice's levels, if any is right-to-left. The run cache key has no levels, so such a
    // slice is neither looked up nor stored there (its words still use the word cache).
    let slice_levels = bidi
        .map(|b| &b.levels[slice.start_byte..slice.end_byte])
        .filter(|l| l.iter().any(|v| v & 1 == 1));
    let ctx_tag = ctx.cache_tag() ^ (((slice.weight as u32) & 0x7FF) << 16);
    let style_key = StyleSliceKey {
        font_id: slice.font_id,
        ctx_tag,
        size_q8: quantize_q8(slice.size_px),
        letter_spacing_q8: quantize_signed_q8(slice.letter_spacing_px),
        fg_argb: slice.fg_argb,
        bg_argb: slice.bg_argb,
        decoration_flags: slice.decoration_flags,
    };
    let run_hash = hash_run_key(sub, &style_key);
    let cached_run =
        if slice_levels.is_none() { state.get_shaped_run(run_hash, sub, &style_key) } else { None };
    if let Some(cached_glyphs) = cached_run {
        let start_byte_u32 = slice.start_byte as u32;
        out_all.reserve(cached_glyphs.len());
        for &g in cached_glyphs.iter() {
            let abs_cluster = g.cluster + start_byte_u32;
            let is_cont = (abs_cluster as usize) < break_flags.len()
                && (break_flags[abs_cluster as usize] & BREAK_GRAPHEME_CONT) != 0;
            out_all.push(ShapedGlyph { cluster: abs_cluster, grapheme_continuation: is_cont, ..g });
        }
        return ShapeOutcome::Done;
    }

    let Some(font) = mgr.font_by_id(slice.font_id) else {
        return ShapeOutcome::Fallback;
    };
    let mut out = Vec::with_capacity(sub.len());
    let misses_before = misses.len();

    if font.face.is_some() {
        let size_q8 = style_key.size_q8;

        // Shape space/newline runs and words using the two-generation WordShapeCache.
        let mut cursor = 0usize;
        let bytes = sub.as_bytes();
        while cursor < bytes.len() {
            let b0 = bytes[cursor];
            let (ch, ch_len) = if b0 < 0x80 {
                (b0 as char, 1)
            } else {
                let c = sub[cursor..].chars().next().unwrap_or(' ');
                (c, c.len_utf8())
            };
            if ch == '\n' || ch == '\r' {
                out.push(ShapedGlyph {
                    glyph_id: 0,
                    cluster: cursor as u32,
                    x_advance_px: 0.0,
                    x_offset_px: 0.0,
                    y_offset_px: 0.0,
                    font_id: slice.font_id,
                    size_px: slice.size_px,
                    fg_argb: slice.fg_argb,
                    bg_argb: slice.bg_argb,
                    decoration_flags: slice.decoration_flags,
                    grapheme_continuation: false,
                });
                cursor += ch_len;
                continue;
            }
            let is_space = ch == ' ';
            let token_start = cursor;
            cursor += ch_len;
            while cursor < bytes.len() {
                let nb = bytes[cursor];
                let (next_ch, next_len) = if nb < 0x80 {
                    (nb as char, 1)
                } else {
                    let c = sub[cursor..].chars().next().unwrap_or(' ');
                    (c, c.len_utf8())
                };
                if next_ch == '\n' || next_ch == '\r' || (next_ch == ' ') != is_space {
                    break;
                }
                cursor += next_len;
            }
            let token_str = &sub[token_start..cursor];
            let token_levels = slice_levels.map(|l| &l[token_start..cursor]);
            // All-RTL words are cached under their own tag; mixed-direction words not at all.
            let word_tag = match uniform_direction(token_levels) {
                Some(false) => Some(ctx_tag),
                Some(true) => Some(ctx_tag ^ WORD_TAG_RTL),
                None => None,
            };
            let word_hash = hash_word_key(token_str, slice.font_id, size_q8, word_tag.unwrap_or(0));
            let cached_word = word_tag
                .and_then(|tag| state.get_word(word_hash, token_str, slice.font_id, size_q8, tag));
            let word_glyphs = if let Some(hit) = cached_word {
                hit
            } else {
                match shape_token(state, mgr, font, slice, token_str, token_levels, ctx, misses) {
                    TokenShape::Glyphs(shaped_word) => {
                        let rc_glyphs: Rc<[CachedWordGlyph]> = shaped_word.into();
                        if let Some(tag) = word_tag {
                            state.insert_word(
                                word_hash,
                                CachedWordEntry {
                                    word: Rc::from(token_str),
                                    font_id: slice.font_id,
                                    size_q8,
                                    ctx_tag: tag,
                                    glyphs: Rc::clone(&rc_glyphs),
                                },
                            );
                        }
                        rc_glyphs
                    }
                    TokenShape::Missing => return ShapeOutcome::Fallback,
                    TokenShape::Unresolved => continue,
                }
            };

            for wg in word_glyphs.iter() {
                let cl_in_slice = token_start as u32 + wg.cluster_rel;
                let ls = slice.letter_spacing_px;
                let needs_fake_bold = slice.weight >= 600
                    && mgr.font_by_id(wg.font_id).is_some_and(|gf| gf.needs_synthetic_bold());
                let dec_flags = if needs_fake_bold {
                    slice.decoration_flags | DECORATION_FAKE_BOLD
                } else {
                    slice.decoration_flags
                };
                out.push(ShapedGlyph {
                    glyph_id: wg.glyph_id,
                    cluster: cl_in_slice,
                    x_advance_px: (wg.x_advance_px + ls).max(0.0),
                    x_offset_px: wg.x_offset_px + 0.5 * ls,
                    y_offset_px: wg.y_offset_px,
                    font_id: wg.font_id,
                    size_px: slice.size_px,
                    fg_argb: slice.fg_argb,
                    bg_argb: slice.bg_argb,
                    decoration_flags: dec_flags,
                    grapheme_continuation: false,
                });
            }
        }
    } else {
        // Synthetic headless fallback for unit tests without system TTF files.
        for (rel_idx, ch) in sub.char_indices() {
            let adv = if ch == '\n' || ch == '\r' {
                0.0
            } else {
                (synthetic_char_advance(ch, slice.size_px, slice.family_code, slice.weight)
                    + slice.letter_spacing_px)
                    .max(0.0)
            };
            out.push(ShapedGlyph {
                glyph_id: if ch == '\n' || ch == '\r' { 0 } else { ch as u32 },
                cluster: rel_idx as u32,
                x_advance_px: adv,
                x_offset_px: 0.5 * slice.letter_spacing_px,
                y_offset_px: 0.0,
                font_id: slice.font_id,
                size_px: slice.size_px,
                fg_argb: slice.fg_argb,
                bg_argb: slice.bg_argb,
                decoration_flags: slice.decoration_flags,
                grapheme_continuation: false,
            });
        }
    }
    if misses.len() > misses_before {
        return ShapeOutcome::Unresolved;
    }

    let rc_run: Rc<[ShapedGlyph]> = out.into();
    if slice_levels.is_none() {
        state.insert_shaped_run(
            run_hash,
            CachedShapedRunEntry {
                text: Rc::from(sub),
                style: style_key,
                glyphs: Rc::clone(&rc_run),
            },
        );
    }
    let start_byte_u32 = slice.start_byte as u32;
    out_all.reserve(rc_run.len());
    for &g in rc_run.iter() {
        let abs_cluster = g.cluster + start_byte_u32;
        let is_cont = (abs_cluster as usize) < break_flags.len()
            && (break_flags[abs_cluster as usize] & BREAK_GRAPHEME_CONT) != 0;
        out_all.push(ShapedGlyph { cluster: abs_cluster, grapheme_continuation: is_cont, ..g });
    }
    ShapeOutcome::Done
}

fn shape_ellipsis(
    state: &mut ThreadLocalFastTextState,
    mgr: &FontManager,
    font_id: i32,
    size_px: f32,
) -> EllipsisShape {
    let key = ((font_id as u32 as u64) << 32) | (quantize_q8(size_px) as u64);
    if let Some(&hit) = state.ellipsis_cache.get(&key) {
        return hit;
    }
    let mut shape =
        EllipsisShape { glyph_id: 0x2026, advance_px: (size_px * 0.65 + 0.5).floor(), font_id };
    if let Some(font) = mgr.font_by_id(font_id) {
        if let Some(ref base_face) = font.face {
            let mut face = base_face.clone();
            if !font.is_color {
                face.set_points_per_em(Some(size_px));
                let _ = face.set_variation(Tag::from_bytes(b"opsz"), size_px.clamp(17.0, 96.0));
            }
            let face = &face;
            let mut ubuf = UnicodeBuffer::new();
            ubuf.push_str("\u{2026}");
            ubuf.guess_segment_properties();
            let gbuf = rustybuzz::shape(face, &[], ubuf);
            if !gbuf.glyph_infos().is_empty() && gbuf.glyph_infos()[0].glyph_id != 0 {
                let gid = gbuf.glyph_infos()[0].glyph_id;
                shape.glyph_id = gid;
                shape.advance_px = hinted_glyph_h_advance(
                    face,
                    gid,
                    gbuf.glyph_positions()[0].x_advance,
                    size_px,
                    0.0,
                );
            }
        }
    }
    state.ellipsis_cache.insert(key, shape);
    shape
}

#[derive(Clone, Copy)]
struct LineFontMetrics {
    top: i32,
    ascent: i32,
    descent: i32,
    bottom: i32,
}

fn font_metrics_int_for(font: &LoadedFont, size_px: f32) -> LineFontMetrics {
    LineFontMetrics {
        top: (-font.ymax_norm * size_px).floor() as i32,
        ascent: (-font.ascender_norm * size_px).round() as i32,
        descent: (-font.descender_norm * size_px).round() as i32,
        bottom: (-font.ymin_norm * size_px).ceil() as i32,
    }
}

fn apply_compose_line_height(fm: &mut LineFontMetrics, target_line_height_px: f32) {
    if !(target_line_height_px > 0.0 && target_line_height_px.is_finite()) {
        return;
    }
    let current_height = fm.descent - fm.ascent;
    if current_height <= 0 {
        return;
    }
    let ceil_lh = target_line_height_px.ceil() as i32;
    let diff = ceil_lh - current_height;
    let ascent_ratio = (fm.ascent.abs() as f32) / (current_height as f32);
    let descent_diff = if diff <= 0 {
        ((diff as f32) * ascent_ratio).ceil() as i32
    } else {
        ((diff as f32) * (1.0 - ascent_ratio)).ceil() as i32
    };
    fm.descent += descent_diff;
    fm.ascent = fm.descent - ceil_lh;
    fm.top = fm.ascent;
    fm.bottom = fm.descent;
}

pub(crate) struct ShapedLine {
    #[allow(dead_code)]
    pub(crate) start_byte: usize,
    #[allow(dead_code)]
    pub(crate) end_byte: usize,
    pub(crate) glyphs: Vec<ShapedGlyph>,
    pub(crate) width_px: f32,
    pub(crate) top_y: f32,
    pub(crate) baseline_y: f32,
    pub(crate) bottom_y: f32,
}

#[inline]
fn same_cluster(glyphs: &[ShapedGlyph], a: usize, b: usize) -> bool {
    glyphs[a].cluster == glyphs[b].cluster || glyphs[b].grapheme_continuation
}

#[inline]
fn cluster_end(glyphs: &[ShapedGlyph], start: usize, limit: usize) -> usize {
    let mut end = start + 1;
    while end < limit && same_cluster(glyphs, end - 1, end) {
        end += 1;
    }
    end
}

#[inline]
fn is_trailing_space_or_newline(text: &str, g: &ShapedGlyph) -> bool {
    let idx = g.cluster as usize;
    if idx >= text.len() {
        return false;
    }
    let ch = text[idx..].chars().next().unwrap_or('\0');
    ch == '\n' || ch == '\r' || is_breakable_whitespace(ch)
}

fn trim_line_trailing_whitespace(text: &str, line_glyphs: &mut Vec<ShapedGlyph>) -> f32 {
    while let Some(last) = line_glyphs.last() {
        if is_trailing_space_or_newline(text, last) {
            line_glyphs.pop();
        } else {
            break;
        }
    }
    line_glyphs.iter().map(|g| g.x_advance_px).sum()
}

#[allow(clippy::too_many_arguments)]
fn resolve_indicator_glyphs(
    state: &mut ThreadLocalFastTextState,
    mgr: &FontManager,
    indicator_glyphs: Option<&[ShapedGlyph]>,
    sample_glyph: Option<ShapedGlyph>,
    base_font_id: i32,
    base_size_px: f32,
    base_fg_argb: i32,
    text_len: usize,
) -> (Vec<ShapedGlyph>, f32) {
    if let Some(ind) = indicator_glyphs {
        let w: f32 = ind.iter().map(|g| g.x_advance_px).sum();
        return (ind.to_vec(), w);
    }
    let ell_font_id = sample_glyph.map_or(base_font_id, |g| g.font_id);
    let ell_size_px = sample_glyph.map_or(base_size_px, |g| g.size_px);
    let ell_fg = sample_glyph.map_or(base_fg_argb, |g| g.fg_argb);
    let ell_fake_bold = sample_glyph.map_or(0, |g| g.decoration_flags & DECORATION_FAKE_BOLD);
    let ell_shape = shape_ellipsis(state, mgr, ell_font_id, ell_size_px);
    let g = ShapedGlyph {
        glyph_id: ell_shape.glyph_id,
        cluster: text_len as u32,
        x_advance_px: ell_shape.advance_px,
        x_offset_px: 0.0,
        y_offset_px: 0.0,
        font_id: ell_shape.font_id,
        size_px: ell_size_px,
        fg_argb: ell_fg,
        bg_argb: 0,
        decoration_flags: ell_fake_bold,
        grapheme_continuation: false,
    };
    (vec![g], ell_shape.advance_px)
}

fn trim_line_leading_whitespace(text: &str, glyphs: &mut Vec<ShapedGlyph>) {
    let first_non_ws =
        glyphs.iter().position(|g| !is_trailing_space_or_newline(text, g)).unwrap_or(glyphs.len());
    if first_non_ws > 0 {
        glyphs.drain(..first_non_ws);
    }
}

#[allow(clippy::too_many_arguments)]
fn truncate_last_line(
    state: &mut ThreadLocalFastTextState,
    mgr: &FontManager,
    text: &str,
    raw_glyphs: &[ShapedGlyph],
    line_start_idx: usize,
    line_start_byte: usize,
    line_limit_idx: usize,
    is_single_line: bool,
    max_width_px: f32,
    base_font_id: i32,
    base_size_px: f32,
    base_fg_argb: i32,
    truncation: u8,
    indicator_glyphs: Option<&[ShapedGlyph]>,
) -> ShapedLine {
    let n = raw_glyphs.len();
    let mut content_limit_idx = line_limit_idx.min(n);
    while content_limit_idx > line_start_idx {
        let cb = raw_glyphs[content_limit_idx - 1].cluster as usize;
        let ch = text.get(cb..).and_then(|s| s.chars().next()).unwrap_or('\0');
        if ch == '\n' || ch == '\r' {
            content_limit_idx -= 1;
        } else {
            break;
        }
    }
    let sample_idx = if content_limit_idx < line_limit_idx {
        content_limit_idx.saturating_sub(1)
    } else {
        content_limit_idx
    };
    let sample_glyph = raw_glyphs.get(sample_idx).or_else(|| raw_glyphs.last()).copied();
    let (ind_glyphs, ind_w) = resolve_indicator_glyphs(
        state,
        mgr,
        indicator_glyphs,
        sample_glyph,
        base_font_id,
        base_size_px,
        base_fg_argb,
        text.len(),
    );
    let avail_for_text = (max_width_px - ind_w).max(0.0);
    // START (2) and MIDDLE (3) apply on a single line; on multi-line they cut at the end.
    let mode = match truncation {
        2 if is_single_line => 2,
        3 if is_single_line => 3,
        4 => 4,
        _ => 1,
    };

    if mode == 2 || mode == 3 {
        let mut clusters: Vec<(usize, usize, f32, bool)> = Vec::new();
        let mut k = 0usize;
        while k < n {
            let c_end = cluster_end(raw_glyphs, k, n);
            let cb = raw_glyphs[k].cluster as usize;
            let ch = text.get(cb..).and_then(|s| s.chars().next()).unwrap_or('\0');
            let is_nl = ch == '\n' || ch == '\r';
            let cw: f32 =
                if is_nl { 0.0 } else { raw_glyphs[k..c_end].iter().map(|g| g.x_advance_px).sum() };
            clusters.push((k, c_end, cw, is_nl));
            k = c_end;
        }
        if mode == 2 {
            // START: indicator + longest suffix of clusters (after any newline) that fits
            // avail_for_text.
            let mut accum_w = 0.0f32;
            let mut tail_start = clusters.len();
            while tail_start > 0 {
                let (_, _, cw, is_nl) = clusters[tail_start - 1];
                if is_nl || accum_w + cw > avail_for_text + 0.01 {
                    break;
                }
                accum_w += cw;
                tail_start -= 1;
            }
            let mut tail_glyphs = Vec::new();
            for &(cs, ce, _, is_nl) in &clusters[tail_start..] {
                if !is_nl {
                    tail_glyphs.extend_from_slice(&raw_glyphs[cs..ce]);
                }
            }
            trim_line_leading_whitespace(text, &mut tail_glyphs);
            let tail_w = trim_line_trailing_whitespace(text, &mut tail_glyphs);
            let mut line_glyphs = ind_glyphs;
            line_glyphs.extend(tail_glyphs);
            return ShapedLine {
                start_byte: 0,
                end_byte: text.len(),
                glyphs: line_glyphs,
                width_px: ind_w + tail_w,
                top_y: 0.0,
                baseline_y: 0.0,
                bottom_y: 0.0,
            };
        }
        // MIDDLE: alternate head and tail clusters (head = (m + 1) / 2, tail = m - head).
        let mut head_end = 0usize;
        let mut tail_start = clusters.len();
        let mut accum_w = 0.0f32;
        let mut take_head = true;
        while head_end < tail_start {
            let (_, _, cw, is_nl) =
                if take_head { clusters[head_end] } else { clusters[tail_start - 1] };
            if is_nl || accum_w + cw > avail_for_text + 0.01 {
                break;
            }
            accum_w += cw;
            if take_head {
                head_end += 1;
            } else {
                tail_start -= 1;
            }
            take_head = !take_head;
        }
        let mut head_glyphs = Vec::new();
        for &(cs, ce, _, is_nl) in &clusters[..head_end] {
            if !is_nl {
                head_glyphs.extend_from_slice(&raw_glyphs[cs..ce]);
            }
        }
        let head_w = trim_line_trailing_whitespace(text, &mut head_glyphs);
        let mut tail_glyphs = Vec::new();
        for &(cs, ce, _, is_nl) in &clusters[tail_start..] {
            if !is_nl {
                tail_glyphs.extend_from_slice(&raw_glyphs[cs..ce]);
            }
        }
        trim_line_leading_whitespace(text, &mut tail_glyphs);
        let tail_w = trim_line_trailing_whitespace(text, &mut tail_glyphs);
        let mut line_glyphs = head_glyphs;
        line_glyphs.extend(ind_glyphs);
        line_glyphs.extend(tail_glyphs);
        return ShapedLine {
            start_byte: 0,
            end_byte: text.len(),
            glyphs: line_glyphs,
            width_px: head_w + ind_w + tail_w,
            top_y: 0.0,
            baseline_y: 0.0,
            bottom_y: 0.0,
        };
    }

    // END (1) or END_AT_WORD (4).
    let mut line_glyphs: Vec<ShapedGlyph> = Vec::new();
    let mut accum_w = 0.0f32;
    let mut k = line_start_idx;
    let keep_at_least_one = indicator_glyphs.is_none() && mode == 1;
    while k < content_limit_idx {
        let c_end = cluster_end(raw_glyphs, k, content_limit_idx);
        let cw: f32 = raw_glyphs[k..c_end].iter().map(|g| g.x_advance_px).sum();
        if accum_w + cw > avail_for_text + 0.01 && (!keep_at_least_one || !line_glyphs.is_empty()) {
            break;
        }
        line_glyphs.extend_from_slice(&raw_glyphs[k..c_end]);
        accum_w += cw;
        k = c_end;
    }
    if mode == 4 && k < n {
        let next_is_ws = raw_glyphs.get(k).is_some_and(|g| is_trailing_space_or_newline(text, g));
        if !next_is_ws {
            if let Some(ws_idx) =
                line_glyphs.iter().rposition(|g| is_trailing_space_or_newline(text, g))
            {
                let mut cut = ws_idx;
                while cut > 0 && is_trailing_space_or_newline(text, &line_glyphs[cut - 1]) {
                    cut -= 1;
                }
                if cut > 0 {
                    line_glyphs.truncate(cut);
                }
            }
        }
    }
    let trimmed_w = trim_line_trailing_whitespace(text, &mut line_glyphs);
    line_glyphs.extend(ind_glyphs);
    ShapedLine {
        start_byte: line_start_byte,
        end_byte: text.len(),
        glyphs: line_glyphs,
        width_px: trimmed_w + ind_w,
        top_y: 0.0,
        baseline_y: 0.0,
        bottom_y: 0.0,
    }
}

/// `truncation` code for `text-overflow: clip` with `max_lines` and no `TextTruncation`: the last
/// allowed line is the line as wrapped, with no ellipsis or indicator (StaticLayout / Compose
/// `TextOverflow.Clip`); the text after it is not drawn. Not a `TextTruncation` value.
pub(crate) const TRUNCATION_CLIP: u8 = 6;

#[allow(clippy::too_many_arguments)]
pub(crate) fn break_lines(
    state: &mut ThreadLocalFastTextState,
    mgr: &FontManager,
    text: &str,
    raw_glyphs: &[ShapedGlyph],
    break_flags: &[u8],
    max_width_px: f32,
    max_lines: usize,
    base_font_id: i32,
    base_size_px: f32,
    base_fg_argb: i32,
    truncation: u8,
    indicator_glyphs: Option<&[ShapedGlyph]>,
) -> (Vec<ShapedLine>, bool, bool) {
    if raw_glyphs.is_empty() || text.is_empty() {
        return (
            vec![ShapedLine {
                start_byte: 0,
                end_byte: 0,
                glyphs: Vec::new(),
                width_px: 0.0,
                top_y: 0.0,
                baseline_y: 0.0,
                bottom_y: 0.0,
            }],
            false,
            false,
        );
    }

    let n = raw_glyphs.len();
    let mut lines: Vec<ShapedLine> = Vec::new();
    let mut did_wrap = false;
    let mut did_truncate = false;
    let mut i = 0usize;

    while i < n {
        let is_last_allowed_line = lines.len() + 1 >= max_lines;
        let line_start_idx = i;
        let line_start_byte = raw_glyphs[i].cluster as usize;
        let mut cur_w = 0.0f32;
        let mut last_break_idx: Option<usize> = None;
        let mut hit_mandatory = false;
        let mut overflowed = false;

        while i < n {
            let c_end = cluster_end(raw_glyphs, i, n);
            let cluster_byte = raw_glyphs[i].cluster as usize;
            let first_ch = text.get(cluster_byte..).and_then(|s| s.chars().next()).unwrap_or('\0');
            if first_ch == '\n' || first_ch == '\r' {
                i = c_end;
                hit_mandatory = true;
                break;
            }

            if i > line_start_idx && cluster_byte < break_flags.len() {
                let bf = break_flags[cluster_byte] & BREAK_MASK;
                if bf == BREAK_MANDATORY {
                    hit_mandatory = true;
                    break;
                }
                if bf == BREAK_ALLOWED {
                    last_break_idx = Some(i);
                }
            }

            let cluster_w: f32 = raw_glyphs[i..c_end].iter().map(|g| g.x_advance_px).sum();
            let is_ws = is_breakable_whitespace(first_ch);
            if !is_ws && cur_w + cluster_w > max_width_px + 0.01 && i > line_start_idx {
                overflowed = true;
                break;
            }
            cur_w += cluster_w;
            i = c_end;
        }

        if overflowed {
            did_wrap = true;
            if is_last_allowed_line && truncation != TRUNCATION_CLIP {
                did_truncate = true;
                lines.push(truncate_last_line(
                    state,
                    mgr,
                    text,
                    raw_glyphs,
                    line_start_idx,
                    line_start_byte,
                    i,
                    lines.is_empty(),
                    max_width_px,
                    base_font_id,
                    base_size_px,
                    base_fg_argb,
                    truncation,
                    indicator_glyphs,
                ));
                break;
            }

            let break_at = last_break_idx.unwrap_or(i);
            let mut line_glyphs = raw_glyphs[line_start_idx..break_at].to_vec();
            let line_w = trim_line_trailing_whitespace(text, &mut line_glyphs);
            let end_byte =
                if break_at < n { raw_glyphs[break_at].cluster as usize } else { text.len() };
            lines.push(ShapedLine {
                start_byte: line_start_byte,
                end_byte,
                glyphs: line_glyphs,
                width_px: line_w,
                top_y: 0.0,
                baseline_y: 0.0,
                bottom_y: 0.0,
            });
            if is_last_allowed_line {
                // TRUNCATION_CLIP: the wrapped line is the last one drawn.
                did_truncate = true;
                break;
            }
            i = break_at;
            // Skip leading spaces after a soft wrap, matching StaticLayout / CSS normal
            // white-space.
            while i < n {
                let cb = raw_glyphs[i].cluster as usize;
                let ch = text.get(cb..).and_then(|s| s.chars().next()).unwrap_or('\0');
                if is_breakable_whitespace(ch) {
                    i += 1;
                } else {
                    break;
                }
            }
            continue;
        }

        if hit_mandatory && is_last_allowed_line && i < n && truncation != TRUNCATION_CLIP {
            // Mandatory newline hit on max_lines boundary while more text remains: truncate.
            did_truncate = true;
            lines.push(truncate_last_line(
                state,
                mgr,
                text,
                raw_glyphs,
                line_start_idx,
                line_start_byte,
                i,
                lines.is_empty(),
                max_width_px,
                base_font_id,
                base_size_px,
                base_fg_argb,
                truncation,
                indicator_glyphs,
            ));
            break;
        }

        let mut line_glyphs = raw_glyphs[line_start_idx..i].to_vec();
        let line_w = trim_line_trailing_whitespace(text, &mut line_glyphs);
        let end_byte = if i < n { raw_glyphs[i].cluster as usize } else { text.len() };
        lines.push(ShapedLine {
            start_byte: line_start_byte,
            end_byte,
            glyphs: line_glyphs,
            width_px: line_w,
            top_y: 0.0,
            baseline_y: 0.0,
            bottom_y: 0.0,
        });
        if is_last_allowed_line && i < n {
            // TRUNCATION_CLIP at a newline on the last allowed line: nothing after it is drawn.
            did_truncate = true;
            break;
        }

        if hit_mandatory && i == n && text.ends_with('\n') && lines.len() < max_lines {
            lines.push(ShapedLine {
                start_byte: text.len(),
                end_byte: text.len(),
                glyphs: Vec::new(),
                width_px: 0.0,
                top_y: 0.0,
                baseline_y: 0.0,
                bottom_y: 0.0,
            });
        }
    }

    (lines, did_wrap, did_truncate)
}

fn compute_line_vertical_metrics(
    mgr: &FontManager,
    lines: &mut [ShapedLine],
    base_font_id: i32,
    base_size_px: f32,
    target_line_height_px: f32,
) -> (i32, i32, i32) {
    let Some(base_font) = mgr.font_by_id(base_font_id) else {
        return (0, 0, 0);
    };
    let raw_base_fm = if !base_font.is_fallback
        && (target_line_height_px == 0.0 || base_font.ascender_norm > (1920.0 / 2048.0))
    {
        LineFontMetrics {
            top: (-base_font.ymax_norm.min(2156.0 / 2048.0) * base_size_px).floor() as i32,
            ascent: (-base_font.ascender_norm.min(1900.0 / 2048.0) * base_size_px).round() as i32,
            descent: (-base_font.descender_norm.max(-500.0 / 2048.0) * base_size_px).round() as i32,
            bottom: (-base_font.ymin_norm.max(-555.0 / 2048.0) * base_size_px).ceil() as i32,
        }
    } else {
        font_metrics_int_for(base_font, base_size_px)
    };
    let mut base_fm = raw_base_fm;
    apply_compose_line_height(&mut base_fm, target_line_height_px);

    let mut y_cursor = 0.0f32;
    let mut first_baseline_px = 0i32;
    let mut last_baseline_px = 0i32;

    let lines_len = lines.len();
    for (idx, line) in lines.iter_mut().enumerate() {
        // StaticLayout with fallback line spacing: fallback faces at the base size widen the
        // line's ascent/descent (not top/bottom, which stay the base font's for
        // includeFontPadding), and Compose's LineHeightStyleSpan then forces that merged
        // height to ceil(lineHeight). So merge raw fallback extents first, then apply the
        // line height once.
        let mut raw = raw_base_fm;
        let mut has_fallback = false;
        for g in &line.glyphs {
            if g.font_id != base_font_id && (g.size_px - base_size_px).abs() <= 0.05 {
                if let Some(gf) = mgr.font_by_id(g.font_id) {
                    let g_fm = font_metrics_int_for(gf, g.size_px);
                    raw.ascent = raw.ascent.min(g_fm.ascent);
                    raw.descent = raw.descent.max(g_fm.descent);
                    has_fallback = true;
                }
            }
        }
        let mut fm = if has_fallback {
            raw.top = raw.top.min(raw.ascent);
            raw.bottom = raw.bottom.max(raw.descent);
            apply_compose_line_height(&mut raw, target_line_height_px);
            raw
        } else {
            base_fm
        };
        for g in &line.glyphs {
            if (g.size_px - base_size_px).abs() > 0.05 {
                if let Some(gf) = mgr.font_by_id(g.font_id) {
                    let mut g_fm = font_metrics_int_for(gf, g.size_px);
                    if target_line_height_px > 0.0 && base_size_px > 0.0 {
                        apply_compose_line_height(
                            &mut g_fm,
                            target_line_height_px * (g.size_px / base_size_px),
                        );
                    } else if target_line_height_px < 0.0 {
                        apply_compose_line_height(&mut g_fm, target_line_height_px);
                    }
                    fm.top = fm.top.min(g_fm.top);
                    fm.ascent = fm.ascent.min(g_fm.ascent);
                    fm.descent = fm.descent.max(g_fm.descent);
                    fm.bottom = fm.bottom.max(g_fm.bottom);
                }
            }
        }
        let above = (if idx == 0 { fm.top } else { fm.ascent }) as f32;
        let below = (if idx + 1 == lines_len { fm.bottom } else { fm.descent }) as f32;
        line.top_y = y_cursor;
        line.baseline_y = y_cursor - above;
        y_cursor += (below - above).max(1.0);
        line.bottom_y = y_cursor;

        let bl = line.baseline_y.round() as i32;
        if idx == 0 {
            first_baseline_px = bl;
        }
        last_baseline_px = bl;
    }

    (y_cursor.ceil() as i32, first_baseline_px, last_baseline_px)
}

/// Positions the lines' glyphs (in visual order when `bidi` is set) and merges them into runs.
/// Each line aligns by its paragraph's direction (`is_rtl` without `bidi`). Also returns
/// whether every line is left-aligned.
fn position_glyph_runs(
    lines: &[ShapedLine],
    layout_width_px: i32,
    text_align_code: u8,
    is_rtl: bool,
    bidi: Option<&BidiLevels>,
    indicator_bidi: Option<&BidiLevels>,
) -> (Vec<PositionedRun>, Vec<i32>, Vec<f32>, Vec<u32>, bool) {
    let total_glyphs: usize = lines.iter().map(|l| l.glyphs.len()).sum();
    let mut out_runs: Vec<PositionedRun> = Vec::new();
    let mut out_glyphs: Vec<i32> = Vec::with_capacity(total_glyphs);
    let mut out_clusters: Vec<u32> = Vec::with_capacity(total_glyphs);
    let mut out_positions: Vec<f32> = Vec::with_capacity(total_glyphs * 2);
    let align_center = text_align_code == 5;
    let mut all_left_aligned = true;

    for line in lines {
        let paragraph_level =
            bidi.map_or(u8::from(is_rtl), |b| b.paragraph_level_at(line.start_byte));
        let line_rtl = if bidi.is_some() { paragraph_level & 1 == 1 } else { is_rtl };
        let align_right = match text_align_code {
            2 => !line_rtl, // End
            3 => false,     // Left
            4 => true,      // Right
            _ => line_rtl,  // Start / Default
        };
        all_left_aligned &= !align_right && !align_center;
        let reordered;
        let glyphs: &[ShapedGlyph] = if bidi.is_some() || indicator_bidi.is_some() {
            reordered = visual_order(&line.glyphs, bidi, indicator_bidi, paragraph_level);
            &reordered
        } else {
            &line.glyphs
        };
        let line_w_int = line.width_px.ceil() as i32;
        let line_x_offset = if layout_width_px > line_w_int {
            if align_center {
                ((layout_width_px - (line_w_int & !1)) >> 1) as f32
            } else if align_right {
                (layout_width_px - line_w_int) as f32
            } else {
                0.0
            }
        } else {
            0.0
        };

        let mut x_cursor = 0.0f32;
        for (idx_in_line, g) in glyphs.iter().enumerate() {
            if g.glyph_id == 0 || g.glyph_id == 0xFFFF {
                x_cursor += g.x_advance_px;
                continue;
            }
            let glyph_idx = out_glyphs.len() as i32;
            let gx = line_x_offset + x_cursor + g.x_offset_px;
            let gy = line.baseline_y - g.y_offset_px;
            let start_x = line_x_offset + x_cursor;
            let end_x = start_x + g.x_advance_px;
            x_cursor += g.x_advance_px;

            out_glyphs.push(g.glyph_id as i32);
            out_clusters.push(g.cluster);
            out_positions.push(gx);
            out_positions.push(gy);

            let size_bits = g.size_px.to_bits() as i32;
            let bl_bits = line.baseline_y.to_bits() as i32;
            let can_merge = if idx_in_line == 0 {
                false
            } else if let Some(prev) = out_runs.last() {
                prev.font_id == g.font_id
                    && prev.size_px_bits == size_bits
                    && prev.fg_argb == g.fg_argb
                    && prev.bg_argb == g.bg_argb
                    && prev.decoration_flags == g.decoration_flags
                    && prev.baseline_y_bits == bl_bits
            } else {
                false
            };

            if can_merge {
                if let Some(prev) = out_runs.last_mut() {
                    prev.glyph_count += 1;
                    prev.end_x_bits = end_x.to_bits() as i32;
                }
            } else {
                out_runs.push(PositionedRun {
                    font_id: g.font_id,
                    size_px_bits: size_bits,
                    fg_argb: g.fg_argb,
                    bg_argb: g.bg_argb,
                    decoration_flags: g.decoration_flags,
                    start_glyph: glyph_idx,
                    glyph_count: 1,
                    start_x_bits: start_x.to_bits() as i32,
                    end_x_bits: end_x.to_bits() as i32,
                    baseline_y_bits: bl_bits,
                });
            }
        }
    }

    (out_runs, out_glyphs, out_positions, out_clusters, all_left_aligned)
}

pub(crate) fn capitalize_words(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = true;
    for ch in s.chars() {
        if ch.is_whitespace() {
            prev_space = true;
            out.push(ch);
        } else if prev_space {
            prev_space = false;
            for upper in ch.to_uppercase() {
                out.push(upper);
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// UTF-16 code unit offset -> UTF-8 byte offset table for `s`.
pub(crate) fn utf16_to_utf8_boundary_map(s: &str) -> Vec<usize> {
    let mut map = Vec::with_capacity(s.len() + 1);
    for (byte_idx, ch) in s.char_indices() {
        let u16_len = ch.len_utf16();
        for _ in 0..u16_len {
            map.push(byte_idx);
        }
    }
    map.push(s.len());
    map
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_style_slices(
    mgr: &FontManager,
    text: &str,
    base_family: u8,
    base_weight: u16,
    base_italic: bool,
    base_size_px: f32,
    base_letter_spacing_px: f32,
    base_fg_argb: i32,
    base_decoration: i32,
    spans: &[AetherPackedTextSpan],
    span_letter_spacing_px: &[f32],
    scale_sp: f32,
    density: f32,
    missing_primary: &mut Vec<(u8, u16, bool)>,
) -> Option<Vec<ResolvedStyleSlice>> {
    missing_primary.clear();
    if !mgr.has_primary_style_or_probed(base_family, base_weight, base_italic) {
        missing_primary.push((base_family, base_weight, base_italic));
    }
    let base_font_id = mgr.select_font(base_family, base_weight, base_italic)?.font_id;
    if spans.is_empty() {
        return Some(vec![ResolvedStyleSlice {
            start_byte: 0,
            end_byte: text.len(),
            font_id: base_font_id,
            family_code: base_family,
            weight: base_weight,
            italic: base_italic,
            size_px: base_size_px,
            letter_spacing_px: base_letter_spacing_px,
            fg_argb: base_fg_argb,
            bg_argb: 0,
            decoration_flags: base_decoration,
        }]);
    }

    // Bail out on subscript or superscript spans so platform StaticLayout handles baseline shifts.
    for span in spans {
        if (span.style_flags & (PACKED_TEXT_SPAN_FLAG_SUB | PACKED_TEXT_SPAN_FLAG_SUP)) != 0 {
            return None;
        }
    }

    let u16_map = utf16_to_utf8_boundary_map(text);
    let max_u16 = u16_map.len().saturating_sub(1);

    let mut boundaries = Vec::with_capacity(spans.len() * 2 + 2);
    boundaries.push(0usize);
    boundaries.push(text.len());
    for span in spans {
        let s_u16 = (span.start_utf16.max(0) as usize).min(max_u16);
        let e_u16 = (span.end_utf16.max(0) as usize).min(max_u16);
        if s_u16 < e_u16 {
            boundaries.push(u16_map[s_u16]);
            boundaries.push(u16_map[e_u16]);
        }
    }
    boundaries.sort_unstable();
    boundaries.dedup();

    let mut slices = Vec::with_capacity(boundaries.len().saturating_sub(1));
    for w in boundaries.windows(2) {
        let (sb, eb) = (w[0], w[1]);
        if sb >= eb {
            continue;
        }
        let mut fam = base_family;
        let mut weight = base_weight;
        let mut italic = base_italic;
        let mut size_px = base_size_px;
        let mut fg_argb = base_fg_argb;
        let mut bg_argb = 0i32;
        let mut dec = base_decoration;
        let mut letter_spacing_px = base_letter_spacing_px;

        for (k, span) in spans.iter().enumerate() {
            let s_u16 = (span.start_utf16.max(0) as usize).min(max_u16);
            let e_u16 = (span.end_utf16.max(0) as usize).min(max_u16);
            let span_sb = u16_map[s_u16];
            let span_eb = u16_map[e_u16];
            if span_sb <= sb && eb <= span_eb {
                let s_fg = span.fg_argb as i32;
                let s_bg = span.bg_argb as i32;
                let s_fs_bits = span.font_size_bits;
                let s_fw = span.font_weight;
                let s_flags = span.style_flags;
                if s_fg != 0 {
                    fg_argb = s_fg;
                }
                // A run's `letter_spacing` (`span_letter_spacing_px[k]`, NaN when unset) replaces
                // the node's for its glyphs, as Compose's `SpanStyle(letterSpacing)` does.
                if let Some(&ls) = span_letter_spacing_px.get(k) {
                    if ls.is_finite() {
                        letter_spacing_px = ls;
                    }
                }
                if s_bg != 0 {
                    bg_argb = s_bg;
                }
                if s_fs_bits != 0 {
                    let sp = f32::from_bits(s_fs_bits);
                    if sp > 0.0 && sp.is_finite() {
                        size_px = sp * scale_sp;
                    }
                }
                if s_fw > 0 {
                    weight = s_fw.clamp(100, 900) as u16;
                } else if (s_flags & PACKED_TEXT_SPAN_FLAG_BOLD) != 0 {
                    weight = 700;
                }
                if (s_flags & PACKED_TEXT_SPAN_FLAG_ITALIC) != 0 {
                    italic = true;
                }
                if (s_flags & PACKED_TEXT_SPAN_FLAG_MONOSPACE) != 0 {
                    fam = 3;
                }
                if (s_flags & PACKED_TEXT_SPAN_FLAG_SMALL) != 0 {
                    size_px *= 0.85;
                }
                if (s_flags & PACKED_TEXT_SPAN_FLAG_UNDERLINE) != 0
                    || (s_flags & PACKED_TEXT_SPAN_FLAG_LINK) != 0
                {
                    dec |= DECORATION_UNDERLINE;
                }
                if (s_flags & PACKED_TEXT_SPAN_FLAG_STRIKETHROUGH) != 0 {
                    dec |= DECORATION_STRIKETHROUGH;
                }
                if (s_flags & PACKED_TEXT_SPAN_FLAG_CODE_PILL) != 0 {
                    fam = 3;
                    size_px = base_size_px * 0.88;
                    dec |= DECORATION_CODE_PILL;
                }
                if (s_flags & PACKED_TEXT_SPAN_FLAG_MARK_PILL) != 0 {
                    dec |= DECORATION_MARK_PILL;
                }
                let line_style = (s_flags >> PACKED_TEXT_SPAN_DECORATION_STYLE_SHIFT)
                    & PACKED_TEXT_SPAN_DECORATION_STYLE_MASK;
                if line_style != 0 {
                    dec = (dec & !(DECORATION_STYLE_MASK << DECORATION_STYLE_SHIFT))
                        | ((line_style as i32 & DECORATION_STYLE_MASK) << DECORATION_STYLE_SHIFT);
                }
                if (s_flags & PACKED_TEXT_SPAN_FLAG_ROUNDED_BG) != 0 {
                    let quarter_dp =
                        (s_flags >> PACKED_TEXT_SPAN_RADIUS_SHIFT) & PACKED_TEXT_SPAN_RADIUS_MASK;
                    let quarter_px = ((quarter_dp as f32 * density).round() as i32)
                        .clamp(1, DECORATION_RADIUS_MASK);
                    dec = (dec & !(DECORATION_RADIUS_MASK << DECORATION_RADIUS_SHIFT))
                        | (quarter_px << DECORATION_RADIUS_SHIFT);
                }
            }
        }
        if !mgr.has_primary_style_or_probed(fam, weight, italic)
            && !missing_primary.contains(&(fam, weight, italic))
        {
            missing_primary.push((fam, weight, italic));
        }
        let font_id = mgr.select_font(fam, weight, italic)?.font_id;
        slices.push(ResolvedStyleSlice {
            start_byte: sb,
            end_byte: eb,
            font_id,
            family_code: fam,
            weight,
            italic,
            size_px,
            letter_spacing_px,
            fg_argb,
            bg_argb,
            decoration_flags: dec,
        });
    }

    Some(slices)
}

#[inline]
pub(crate) fn pack_measure_result(
    width_px: i32,
    height_px: i32,
    first_baseline_px: i32,
    last_baseline_px: i32,
) -> i64 {
    if width_px < 0 || height_px < 0 || width_px > 0x7FFF || height_px > 0x7FFF {
        return ERR_FALLBACK;
    }
    let w = (width_px as i64) & 0x7FFF;
    let h = (height_px as i64) & 0xFFFF;
    let fb = (first_baseline_px.clamp(i16::MIN as i32, i16::MAX as i32) as i16 as u16) as i64;
    let lb = (last_baseline_px.clamp(i16::MIN as i32, i16::MAX as i32) as i16 as u16) as i64;
    (w << 48) | (h << 32) | (fb << 16) | lb
}

pub(crate) fn compute_min_intrinsic_width_px(
    text: &str,
    raw_glyphs: &[ShapedGlyph],
    break_flags: &[u8],
) -> i32 {
    if raw_glyphs.is_empty() || text.is_empty() {
        return 0;
    }
    let n = raw_glyphs.len();
    let mut max_w = 0.0f32;
    let mut cur_non_ws_w = 0.0f32;
    let mut cur_total_w = 0.0f32;
    let mut i = 0usize;
    while i < n {
        let c_end = cluster_end(raw_glyphs, i, n);
        let cluster_byte = raw_glyphs[i].cluster as usize;
        let first_ch = text.get(cluster_byte..).and_then(|s| s.chars().next()).unwrap_or('\0');
        if first_ch == '\n' || first_ch == '\r' {
            if cur_non_ws_w > max_w {
                max_w = cur_non_ws_w;
            }
            cur_non_ws_w = 0.0;
            cur_total_w = 0.0;
            i = c_end;
            continue;
        }
        if i > 0
            && cluster_byte < break_flags.len()
            && (break_flags[cluster_byte] & BREAK_MASK) != BREAK_NONE
        {
            if cur_non_ws_w > max_w {
                max_w = cur_non_ws_w;
            }
            cur_non_ws_w = 0.0;
            cur_total_w = 0.0;
        }
        let cluster_w: f32 = raw_glyphs[i..c_end].iter().map(|g| g.x_advance_px).sum();
        if is_breakable_whitespace(first_ch) {
            if cur_total_w > 0.0 {
                cur_total_w += cluster_w;
            }
        } else {
            cur_total_w += cluster_w;
            cur_non_ws_w = cur_total_w;
        }
        i = c_end;
    }
    if cur_non_ws_w > max_w {
        max_w = cur_non_ws_w;
    }
    max_w.ceil() as i32
}

/// The width of a paragraph's box: its widest line, or the whole `clamped_max_w` when a line
/// wrapped (or was truncated) at it. CSS sizes text that does not fit to the width it is offered
/// (`min(max-content, available)`), as the platform text stacks do (Compose's
/// `min(maxIntrinsicWidth, maxWidth)`), not to the widest line the wrap happened to leave.
pub(crate) fn paragraph_box_width(
    natural_width_px: i32,
    did_wrap: bool,
    clamped_min_w: i32,
    clamped_max_w: i32,
) -> i32 {
    // A minimum above the maximum wins, as in CSS (and `i32::clamp` would panic on it).
    let max_w = clamped_max_w.max(clamped_min_w);
    if did_wrap {
        max_w
    } else {
        natural_width_px.clamp(clamped_min_w, max_w)
    }
}

#[cfg(test)]
mod paragraph_box_width_tests {
    use super::paragraph_box_width;

    #[test]
    fn unwrapped_text_is_its_widest_line_within_the_bounds() {
        assert_eq!(paragraph_box_width(120, false, 0, 300), 120);
        assert_eq!(paragraph_box_width(120, false, 150, 300), 150);
        assert_eq!(paragraph_box_width(320, false, 0, 300), 300);
    }

    #[test]
    fn wrapped_text_takes_the_whole_offered_width() {
        // Lines of 28 and 25 wrapped at 32: the box is 32 wide, as on web and in Compose.
        assert_eq!(paragraph_box_width(28, true, 0, 32), 32);
        assert_eq!(paragraph_box_width(28, true, 40, 32), 40);
    }

    #[test]
    fn a_minimum_above_the_maximum_wins() {
        assert_eq!(paragraph_box_width(10, false, 50, 30), 50);
        assert_eq!(paragraph_box_width(90, false, 50, 30), 50);
    }
}

/// Core measurement entry point operating directly on an [`UpbNodeTree`].
///
/// Returns a packed non-negative `i64`:
/// `((width_px as i64) << 48) | ((height_px as i64) << 32) | ((first_baseline_u16 as i64) << 16) |
/// (last_baseline_u16 as i64)` or [`ERR_FALLBACK`] (`-1`) if the node must fall back to platform
/// `StaticLayout`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn layout_shaped_paragraph(
    st: &mut ThreadLocalFastTextState,
    mgr: &FontManager,
    shaped: &ShapedParagraph,
    clamped_min_w: i32,
    clamped_max_w: i32,
    max_lines: i32,
    text_align_code: u8,
    is_rtl: bool,
) -> Rc<PositionedParagraphLayout> {
    let (mut lines, did_wrap, did_truncate) = break_lines(
        st,
        mgr,
        &shaped.transformed_text,
        &shaped.raw_glyphs,
        &shaped.break_flags,
        clamped_max_w as f32,
        max_lines as usize,
        shaped.base_font_id,
        shaped.base_size_px,
        shaped.base_fg_argb,
        shaped.truncation,
        shaped.indicator_glyphs.as_deref(),
    );
    let line_count = lines.len().min(u16::MAX as usize) as u16;
    let max_line_w = lines.iter().map(|l| l.width_px).fold(0.0f32, f32::max);
    let natural_width_px = max_line_w.ceil() as i32;
    let width_px = paragraph_box_width(natural_width_px, did_wrap, clamped_min_w, clamped_max_w);
    let (height_px, first_baseline_px, last_baseline_px) = compute_line_vertical_metrics(
        mgr,
        &mut lines,
        shaped.base_font_id,
        shaped.base_size_px,
        shaped.target_line_height_px,
    );
    let (runs, glyphs, positions, clusters, is_left_aligned) = position_glyph_runs(
        &lines,
        width_px,
        text_align_code,
        is_rtl,
        shaped.bidi.as_ref(),
        shaped.indicator_bidi.as_ref(),
    );
    Rc::new(PositionedParagraphLayout {
        min_width_px: clamped_min_w,
        max_width_px: clamped_max_w,
        max_lines,
        is_rtl,
        did_wrap,
        did_truncate,
        line_count,
        is_left_aligned,
        natural_width_px,
        width_px,
        height_px,
        first_baseline_px,
        last_baseline_px,
        runs: runs.into_boxed_slice(),
        glyphs: glyphs.into_boxed_slice(),
        positions: positions.into_boxed_slice(),
        clusters: clusters.into_boxed_slice(),
    })
}

pub fn resolve_base_fg_argb(typo_lo: i64, typo_hi: i64) -> i32 {
    let caller_color_kind =
        ((typo_hi as u64) >> TYPO_HI_COLOR_KIND_SHIFT) & TYPO_HI_COLOR_KIND_MASK;
    if caller_color_kind == 1 {
        ((typo_lo as u64) >> 32) as i32
    } else {
        0xFF00_0000u32 as i32
    }
}
