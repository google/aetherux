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

//! FastText HarfBuzz (`rustybuzz`) shaper, UAX #14 line breaker, and glyph positioner.
//!
//! Bypasses Android's `Paragraph` / `MultiParagraphIntrinsics` / `BoringLayout` / `StaticLayout`
//! allocation pipeline on the hot path by shaping and laying out text directly in Rust from
//! `UpbNodeTree` arena memory and returning positioned glyph runs for `Canvas.drawGlyphs`.
//!
//! Complex scripts requiring full ICU BiDi reordering, color emoji tables, subscript/superscript
//! baseline shifts, or inter-word justification return `ERR_FALLBACK` (`-1`) so the caller can
//! seamlessly fall back to platform `StaticLayout`.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, OnceLock, RwLock};

use rustybuzz::ttf_parser::{GlyphId, Tag};
use rustybuzz::{Face, Language, UnicodeBuffer, Variation};
use unicode_properties::{EmojiStatus, GeneralCategoryGroup, UnicodeEmoji, UnicodeGeneralCategory};
use unicode_segmentation::UnicodeSegmentation;

#[cfg(doc)]
use crate::upb_node_tree::FLAT_FAST_TEXT_BLOCKER_FLAGS;
use crate::upb_node_tree::{
    fast_text_statically_eligible, packed_span_needs_platform_text, AetherPackedTextSpan,
    UpbNodeTree, INVALID_NODE_HANDLE, PACKED_TEXT_SPAN_DECORATION_STYLE_MASK,
    PACKED_TEXT_SPAN_DECORATION_STYLE_SHIFT, PACKED_TEXT_SPAN_FLAG_BOLD,
    PACKED_TEXT_SPAN_FLAG_CODE_PILL, PACKED_TEXT_SPAN_FLAG_HAS_ACTIONS,
    PACKED_TEXT_SPAN_FLAG_HAS_LETTER_SPACING, PACKED_TEXT_SPAN_FLAG_ITALIC,
    PACKED_TEXT_SPAN_FLAG_LINK, PACKED_TEXT_SPAN_FLAG_MARK_PILL, PACKED_TEXT_SPAN_FLAG_MONOSPACE,
    PACKED_TEXT_SPAN_FLAG_ROUNDED_BG, PACKED_TEXT_SPAN_FLAG_SMALL,
    PACKED_TEXT_SPAN_FLAG_STRIKETHROUGH, PACKED_TEXT_SPAN_FLAG_SUB, PACKED_TEXT_SPAN_FLAG_SUP,
    PACKED_TEXT_SPAN_FLAG_UNDERLINE, PACKED_TEXT_SPAN_RADIUS_MASK, PACKED_TEXT_SPAN_RADIUS_SHIFT,
    PACKED_TEXT_SPAN_RUN_REF_INDICATOR, PACKED_TEXT_SPAN_RUN_REF_NONE, RENDER_FLAG_HAS_A11Y_PROPS,
    RENDER_FLAG_HAS_SEMANTIC_TYPOGRAPHY, SOLVER_FAST_TEXT_BLOCKER_FLAGS,
    TYPO_FLAG_HAS_MAX_LINES_OR_LETTER_SPACING, TYPO_FLAG_HAS_SPANS_OR_COALESCED_TEXT,
    TYPO_HI_COLOR_KIND_MASK, TYPO_HI_COLOR_KIND_SHIFT, TYPO_HI_FONT_FAMILY_MASK,
    TYPO_HI_FONT_FAMILY_SHIFT, TYPO_HI_FONT_SIZE_KIND_MASK, TYPO_HI_FONT_SIZE_KIND_SHIFT,
    TYPO_HI_FONT_STYLE_MASK, TYPO_HI_FONT_STYLE_SHIFT, TYPO_HI_FONT_WEIGHT_MASK,
    TYPO_HI_FONT_WEIGHT_SHIFT, TYPO_HI_LINE_HEIGHT_KIND_MASK, TYPO_HI_LINE_HEIGHT_KIND_SHIFT,
    TYPO_HI_TEXT_ALIGN_MASK, TYPO_HI_TEXT_ALIGN_SHIFT, TYPO_HI_TEXT_DECORATION_MASK,
    TYPO_HI_TEXT_DECORATION_SHIFT, TYPO_HI_TEXT_TRANSFORM_MASK, TYPO_HI_TEXT_TRANSFORM_SHIFT,
};

/// Returned by [`measure_tree_node_fast_text`] when a node requires platform `StaticLayout`
/// fallback.
pub const ERR_FALLBACK: i64 = -1;

/// Number of `i32` scalars written per [`PositionedRun`] in [`fetch_node_fast_text_glyphs`].
pub const INTS_PER_POSITIONED_RUN: usize = 10;

/// High bit on [`ShapedGlyph::cluster`] and [`PositionedParagraphLayout::clusters`] marking a
/// glyph that came from `UINode.truncation_indicator` rather than the node's own text; the low 31
/// bits are the UTF-8 byte offset in the indicator's `text`.
pub(crate) const CLUSTER_INDICATOR_BIT: u32 = 0x8000_0000;

/// Decoration flags encoded in [`PositionedRun::decoration_flags`].
pub const DECORATION_UNDERLINE: i32 = 1 << 0;
pub const DECORATION_STRIKETHROUGH: i32 = 1 << 1;
pub const DECORATION_CODE_PILL: i32 = 1 << 2;
pub const DECORATION_MARK_PILL: i32 = 1 << 3;
/// Bits 4-6 of [`PositionedRun::decoration_flags`]: the `TextDecorationStyle` of the run's
/// underline / strikethrough (`0` / `1` solid, `2` dotted, `3` dashed, `4` double, `5` wavy).
pub const DECORATION_STYLE_SHIFT: i32 = 4;
pub const DECORATION_STYLE_MASK: i32 = 0x7;
/// Synthetic bold flag in [`PositionedRun::decoration_flags`]: set when a bold run (`weight >=
/// 600`) is shaped with a static non-bold face (`effective_weight < 600`) so the host renderer
/// synthesizes bold strokes (`Paint.isFakeBoldText` on Android, `.fillStroke` on CoreText) matching
/// Web/Blink and platform text layout.
pub const DECORATION_FAKE_BOLD: i32 = 1 << 7;
/// Bits 16-30 of [`PositionedRun::decoration_flags`]: the corner radius of the run's background
/// in quarter px (`0`: the default shape). Set from a styled run's `background_radius`.
pub const DECORATION_RADIUS_SHIFT: i32 = 16;
pub const DECORATION_RADIUS_MASK: i32 = 0x7FFF;

pub(crate) const BREAK_NONE: u8 = 0;
pub(crate) const BREAK_ALLOWED: u8 = 1;
pub(crate) const BREAK_MANDATORY: u8 = 2;
pub(crate) const BREAK_MASK: u8 = 0x03;
pub(crate) const BREAK_GRAPHEME_CONT: u8 = 0x80;

pub(crate) const SHAPED_RUN_CACHE_CAP: usize = 512;
pub(crate) const WORD_SHAPE_CACHE_CAP: usize = 1024;
// Per generation: each of these caches keeps its current and previous generation, so a working
// set up to the cap survives a full pass (a screen re-laid out or re-flattened in one go) instead
// of evicting itself. Sized for a ~1,000-row screen (about 3,000 text nodes, 2,000 distinct
// paragraphs); smaller screens only ever hold what they measured.
pub(crate) const PARAGRAPH_CACHE_CAP: usize = 2048;
pub(crate) const NODE_LAYOUT_CACHE_CAP: usize = 4096;

pub(crate) static FONTS_INITIALIZED: AtomicBool = AtomicBool::new(false);

#[derive(Clone)]
pub struct LoadedFont {
    pub font_id: i32,
    pub family_code: u8,
    pub weight: u16,
    /// The actual weight rendered by this face: the clamped `wght` variation coordinate for
    /// variable faces, or the OS/2 `usWeightClass` for static faces.
    pub effective_weight: u16,
    pub italic: bool,
    pub is_fallback: bool,
    pub upem: u16,
    pub ascender_norm: f32,
    pub descender_norm: f32,
    pub ymax_norm: f32,
    pub ymin_norm: f32,
    pub face: Option<Face<'static>>,
    /// Has a color glyph table (`CBDT`, `sbix`, `COLR` or `SVG `): an emoji face.
    pub is_color: bool,
    /// Registered from a [`FontFallbackResolver`] answer, not by the host: chosen only through
    /// [`FontManager::fallback_cache`], never by the legacy registered-face chain.
    pub from_resolver: bool,
    /// The font file and face index the face was loaded from (`None` for synthetic faces): what
    /// the host builds the identical platform font from ([`font_file_info`]).
    pub path: Option<Arc<str>>,
    pub ttc_index: u32,
    /// Strike sizes (ppem) of a bitmap-only face (`CBLC` strikes, no outlines); zero padded, all
    /// zero for outline faces. See [`select_bitmap_strike_ppem`].
    pub bitmap_strike_ppems: [u8; MAX_BITMAP_STRIKES],
    /// A face the app bundles ([`register_app_font`]): while a generic family has one, its system
    /// faces are not drawn.
    pub is_app: bool,
}

/// Strikes of a bitmap-only face that FastText keeps (Noto Color Emoji has one).
pub const MAX_BITMAP_STRIKES: usize = 8;

impl LoadedFont {
    pub(crate) fn synthetic(font_id: i32, family_code: u8, weight: u16, italic: bool) -> Self {
        // Standard Roboto vertical metrics: upem=2048, ascender=1900, descender=-500,
        // ymax=2156, ymin=-555.
        Self {
            font_id,
            family_code,
            weight,
            effective_weight: weight,
            italic,
            is_fallback: false,
            upem: 2048,
            ascender_norm: 1900.0 / 2048.0,
            descender_norm: -500.0 / 2048.0,
            ymax_norm: 2156.0 / 2048.0,
            ymin_norm: -555.0 / 2048.0,
            face: None,
            is_color: false,
            from_resolver: false,
            path: None,
            ttc_index: 0,
            bitmap_strike_ppems: [0; MAX_BITMAP_STRIKES],
            is_app: false,
        }
    }

    /// Whether this face is an outline (non-color, non-bitmap) face whose actual rendered weight
    /// is below medium (`< 500`), requiring synthetic bold when shaping a `weight >= 600` run
    /// (matching Android Minikin's `weight >= 600 && weight - actual_weight >= 200` rule).
    #[inline]
    pub fn needs_synthetic_bold(&self) -> bool {
        self.effective_weight < 500 && !self.is_color && self.bitmap_strike_ppems[0] == 0
    }
}

pub(crate) struct FontManager {
    pub(crate) bytes_by_path: HashMap<String, &'static [u8]>,
    pub(crate) fonts: Vec<LoadedFont>,
    pub(crate) headless_probed: bool,
    /// Primary `(family_code, weight, italic)` styles already registered or probed for lazy
    /// resolution.
    pub(crate) probed_primary_styles: Vec<(u8, u16, bool)>,
    /// Resolver answers per [`FallbackKey`]: the face id, or `None` when the resolver had no
    /// face (or none that loads). Filled under the write lock between shaping attempts.
    pub(crate) fallback_cache: HashMap<FallbackKey, Option<i32>>,
    /// `(path, ttc_index, weight, italic)` of each resolver face, to its font id.
    pub(crate) resolver_faces: HashMap<(String, u32, u16, bool), i32>,
    /// The hermetic fallback chain ([`HERMETIC_FALLBACK_FONTS`]).
    pub(crate) hermetic_fallback_paths: Vec<String>,
}

// -------------------------------------------------------------------------------------------
// Glyph advances.
// -------------------------------------------------------------------------------------------

/// How the platform text stack advances glyphs, which FastText reproduces so its line widths
/// match: see [`set_glyph_advance_mode`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum GlyphAdvanceMode {
    /// Each advance is the font-unit advance at the text size, rounded to a whole pixel, plus
    /// the shaper's kerning. The default, which the headless goldens are laid out with.
    Rounded = 0,
    /// FreeType hinted metrics, as Skia measures with the default `Paint` (normal hinting, no
    /// linear metrics) on Android devices: the glyph is scaled to the integer ppem
    /// `floor(size)` and its advance grid-fitted to a whole pixel (FreeType's
    /// `ft_glyphslot_grid_fit_metrics`), plus the shaper's kerning scaled at that ppem too. This
    /// is what Minikin lays text out with on a device, e.g. a Pixel 8.
    GridFit = 1,
    /// Linear (fractional, unhinted) advances, as the platform measures when it uses linear
    /// metrics (the x86 emulators).
    Linear = 2,
}

pub(crate) static GLYPH_ADVANCE_MODE: AtomicU8 = AtomicU8::new(GlyphAdvanceMode::Rounded as u8);

/// Sets how glyphs are advanced, to match the platform's text measurement (the host probes it,
/// e.g. Android's `FastText`). Every cached layout is invalidated when the mode changes.
pub fn set_glyph_advance_mode(mode: GlyphAdvanceMode) {
    if GLYPH_ADVANCE_MODE.swap(mode as u8, Ordering::AcqRel) != mode as u8 {
        FONT_EPOCH.fetch_add(1, Ordering::AcqRel);
        clear_caches();
    }
}

/// The current [`set_glyph_advance_mode`] mode.
pub fn glyph_advance_mode() -> GlyphAdvanceMode {
    match GLYPH_ADVANCE_MODE.load(Ordering::Acquire) {
        1 => GlyphAdvanceMode::GridFit,
        2 => GlyphAdvanceMode::Linear,
        _ => GlyphAdvanceMode::Rounded,
    }
}

/// FreeType's hinted advance, in whole pixels, of a glyph whose advance is `advance_units` in a
/// face of `upem` units per em at `size_px`: the 16.16 scale of the integer ppem `floor(size_px)`
/// (`FT_DivFix`), the 26.6 advance (`FT_MulFix`), rounded to a whole pixel (`FT_PIX_ROUND`).
pub(crate) fn grid_fit_advance_px(advance_units: u32, upem: u16, size_px: f32) -> f32 {
    let upem = i64::from(upem.max(1));
    let ppem = grid_fit_ppem(size_px) as i64;
    let scale = ((ppem << 6) * 0x1_0000 + upem / 2) / upem;
    let advance_26_6 = (i64::from(advance_units) * scale + 0x8000) >> 16;
    ((advance_26_6 + 32) & !63) as f32 / 64.0
}

/// The integer ppem the platform hints `size_px` text at: the size truncated (a Pixel 8 measures
/// 28.51 px text exactly as 28.49 px text, and 36.75 px text as 36 px text).
pub(crate) fn grid_fit_ppem(size_px: f32) -> f32 {
    size_px.max(0.0).floor().max(1.0)
}

/// The advance in pixels of a glyph with font-unit advance `advance_units`, shaped with
/// `shaped_advance_units` (the advance plus kerning) in `mode` at `size_px`.
pub(crate) fn glyph_advance_px(
    mode: GlyphAdvanceMode,
    advance_units: u32,
    shaped_advance_units: i32,
    upem: u16,
    size_px: f32,
) -> f32 {
    let upem_f = f32::from(upem.max(1));
    let scale = size_px / upem_f;
    let linear = advance_units as f32 * scale;
    match mode {
        GlyphAdvanceMode::Rounded => {
            let kerning = shaped_advance_units as f32 * scale - linear;
            (linear + 0.5).floor() + kerning
        }
        GlyphAdvanceMode::GridFit => {
            // The kerning is scaled at the hinting ppem as well.
            let kerning_units = shaped_advance_units as f32 - advance_units as f32;
            grid_fit_advance_px(advance_units, upem, size_px)
                + kerning_units * grid_fit_ppem(size_px) / upem_f
        }
        GlyphAdvanceMode::Linear => shaped_advance_units as f32 * scale,
    }
}

// -------------------------------------------------------------------------------------------
// Per-cluster font fallback.
// -------------------------------------------------------------------------------------------

/// What [`FontFallbackResolver::resolve`] is asked: the face the platform would draw `text` (one
/// grapheme cluster) with, for a run of the given style and locale.
pub struct FallbackRequest<'a> {
    pub text: &'a str,
    pub family_code: u8,
    pub weight: u16,
    pub italic: bool,
    /// BCP 47 tag(s), comma separated in priority order; empty for the platform default.
    pub locale: &'a str,
    /// Emoji presentation (VS16, keycap, modifier, flag or an `Emoji_Presentation` base).
    pub prefer_emoji: bool,
    /// Text presentation requested with VS15.
    pub text_presentation: bool,
}

/// A font file face, as answered by a [`FontFallbackResolver`].
pub struct ResolvedFace {
    pub path: String,
    pub ttc_index: u32,
}

/// The platform's font fallback (Android `AFontMatcher`, a hermetic chain in tests). Without one
/// installed, text the registered faces cannot draw falls back to the platform text stack, as
/// before (iOS today).
pub trait FontFallbackResolver: Send + Sync {
    fn resolve(&self, request: &FallbackRequest<'_>) -> Option<ResolvedFace>;
}

pub(crate) static FONT_FALLBACK_RESOLVER: RwLock<Option<Box<dyn FontFallbackResolver>>> =
    RwLock::new(None);
pub(crate) static FONT_FALLBACK_RESOLVER_INSTALLED: AtomicBool = AtomicBool::new(false);
/// Mirror of `PerfFlags.fastTextFontFallback` (default on, like the Kotlin flag).
pub(crate) static FONT_FALLBACK_ENABLED: AtomicBool = AtomicBool::new(true);

#[cfg(test)]
thread_local! {
    /// Per-test-thread override of [`FONT_FALLBACK_ENABLED`].
    pub(crate) static TEST_FONT_FALLBACK_OVERRIDE: Cell<Option<bool>> = const { Cell::new(None) };
}

/// Sets the `PerfFlags.fastTextFontFallback` mirror. Each thread's caches are cleared on
/// its next measurement when the effective state changes.
pub fn set_font_fallback_enabled(enabled: bool) {
    FONT_FALLBACK_ENABLED.store(enabled, Ordering::Release);
}

/// Installs (or removes) the platform fallback resolver. Forgets every resolver answer.
pub fn set_font_fallback_resolver(resolver: Option<Box<dyn FontFallbackResolver>>) {
    let installed = resolver.is_some();
    if let Ok(mut slot) = FONT_FALLBACK_RESOLVER.write() {
        *slot = resolver;
    }
    REGISTERED_FALLBACK_RESOLVER_ACTIVE.store(false, Ordering::Release);
    FONT_FALLBACK_RESOLVER_INSTALLED.store(installed, Ordering::Release);
    if let Ok(mut mgr) = font_manager().write() {
        mgr.fallback_cache.clear();
        FONT_EPOCH.fetch_add(1, Ordering::AcqRel);
    }
    clear_caches();
}

/// Overrides [`set_font_fallback_enabled`] on the calling test thread (`None` restores it).
#[cfg(test)]
pub(crate) fn set_font_fallback_override_for_test(enabled: Option<bool>) {
    TEST_FONT_FALLBACK_OVERRIDE.with(|c| c.set(enabled));
}

/// Per-cluster fallback through the resolver is on: the flag is set and a resolver installed.
pub(crate) fn font_fallback_active() -> bool {
    let installed = FONT_FALLBACK_RESOLVER_INSTALLED.load(Ordering::Acquire);
    #[cfg(test)]
    if let Some(enabled) = TEST_FONT_FALLBACK_OVERRIDE.with(Cell::get) {
        return enabled && installed;
    }
    installed && FONT_FALLBACK_ENABLED.load(Ordering::Relaxed)
}

/// Interned BCP 47 tags; locale id `i + 1` is `LOCALE_TAGS[i]`, id 0 the default locale.
pub(crate) static LOCALE_TAGS: RwLock<Vec<Box<str>>> = RwLock::new(Vec::new());
pub(crate) static DEFAULT_LOCALE: RwLock<String> = RwLock::new(String::new());

pub(crate) fn normalize_locale_tag(tag: &str) -> String {
    tag.trim().replace('_', "-")
}

pub(crate) fn intern_locale(tag: &str) -> u32 {
    let tag = normalize_locale_tag(tag);
    if tag.is_empty() {
        return 0;
    }
    if let Ok(tags) = LOCALE_TAGS.read() {
        if let Some(i) = tags.iter().position(|t| **t == *tag) {
            return i as u32 + 1;
        }
    }
    let Ok(mut tags) = LOCALE_TAGS.write() else {
        return 0;
    };
    if let Some(i) = tags.iter().position(|t| **t == *tag) {
        return i as u32 + 1;
    }
    tags.push(tag.into_boxed_str());
    tags.len() as u32
}

/// The tag(s) of `locale_id` (the default locale for 0).
pub(crate) fn locale_tags_of(locale_id: u32) -> String {
    if locale_id == 0 {
        return DEFAULT_LOCALE.read().map(|d| d.clone()).unwrap_or_default();
    }
    LOCALE_TAGS
        .read()
        .ok()
        .and_then(|tags| tags.get(locale_id as usize - 1).map(|t| t.to_string()))
        .unwrap_or_default()
}

/// Sets the platform default locale list (comma separated BCP 47 tags, highest priority first)
/// that text without a `language_tag` falls back with.
pub fn set_default_locale(tags: &str) {
    let tags = normalize_locale_tag(tags);
    {
        let Ok(mut current) = DEFAULT_LOCALE.write() else {
            return;
        };
        if *current == tags {
            return;
        }
        *current = tags;
    }
    if let Ok(mut mgr) = font_manager().write() {
        mgr.fallback_cache.retain(|key, _| key.locale_id != 0);
        FONT_EPOCH.fetch_add(1, Ordering::AcqRel);
    }
    clear_caches();
}

/// The locale of `handle`'s text, as Compose resolves it: the nearest ancestor-or-self
/// `language_tag` (the root carries `UIScreen.language_tag`), else the default (0).
pub(crate) fn node_locale_id(tree: &UpbNodeTree, handle: i64) -> u32 {
    let mut h = handle;
    for _ in 0..256 {
        let Some(node) = tree.node(h) else {
            break;
        };
        let tag = node.language_tag().to_str().unwrap_or("");
        if !tag.trim().is_empty() {
            return intern_locale(tag);
        }
        h = tree.parent(h);
        if h == INVALID_NODE_HANDLE {
            break;
        }
    }
    0
}

/// How a grapheme cluster asks to be presented (UTS #51).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Presentation {
    Default,
    Text,
    Emoji,
}

/// A resolver question: one base character in one style and locale.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) struct FallbackKey {
    pub(crate) family_code: u8,
    pub(crate) weight: u16,
    pub(crate) italic: bool,
    pub(crate) locale_id: u32,
    pub(crate) base: char,
    pub(crate) presentation: Presentation,
}

/// The per-paragraph shaping context.
pub(crate) struct ShapeCtx {
    /// [`font_fallback_active`].
    pub(crate) fallback: bool,
    pub(crate) locale_id: u32,
    pub(crate) language: Option<Language>,
}

impl ShapeCtx {
    pub(crate) fn new(fallback: bool, locale_id: u32) -> Self {
        let language = if fallback {
            let tags = locale_tags_of(locale_id);
            tags.split(',').next().and_then(|t| t.trim().parse::<Language>().ok())
        } else {
            None
        };
        Self { fallback, locale_id, language }
    }

    /// Distinguishes word and run cache entries shaped under different contexts.
    #[inline]
    pub(crate) fn cache_tag(&self) -> u32 {
        if self.fallback {
            (self.locale_id << 1) | 1
        } else {
            0
        }
    }
}

/// Unicode `Default_Ignorable_Code_Point`: hidden, zero-width, and never a reason to change face.
#[inline]
pub(crate) fn is_default_ignorable(u: u32) -> bool {
    matches!(
        u,
        0x00AD
            | 0x034F
            | 0x061C
            | 0x115F..=0x1160
            | 0x17B4..=0x17B5
            | 0x180B..=0x180F
            | 0x200B..=0x200F
            | 0x202A..=0x202E
            | 0x2060..=0x206F
            | 0x3164
            | 0xFE00..=0xFE0F
            | 0xFEFF
            | 0xFFA0
            | 0x1BCA0..=0x1BCA3
            | 0x1D173..=0x1D17A
            | 0xE0000..=0xE0FFF
    )
}

#[inline]
pub(crate) fn is_emoji_presentation_char(c: char) -> bool {
    matches!(
        c.emoji_status(),
        EmojiStatus::EmojiPresentation
            | EmojiStatus::EmojiPresentationAndModifierBase
            | EmojiStatus::EmojiPresentationAndEmojiComponent
            | EmojiStatus::EmojiPresentationAndModifierAndEmojiComponent
    )
}

/// UTS #51 presentation of a grapheme cluster: VS15 asks for text; VS16, a keycap, a skin tone
/// modifier, tag characters, regional indicators or an `Emoji_Presentation` base for emoji.
pub(crate) fn cluster_presentation(cluster: &str) -> Presentation {
    let mut emoji = false;
    for (i, c) in cluster.chars().enumerate() {
        match c as u32 {
            0xFE0E => return Presentation::Text,
            0xFE0F | 0x20E3 | 0x1F3FB..=0x1F3FF | 0x1F1E6..=0x1F1FF | 0xE0020..=0xE007F => {
                emoji = true
            }
            _ if i == 0 && is_emoji_presentation_char(c) => emoji = true,
            _ => {}
        }
    }
    if emoji {
        Presentation::Emoji
    } else {
        Presentation::Default
    }
}

/// The character a resolver is asked about: the cluster's first non-ignorable one.
#[inline]
pub(crate) fn cluster_base(cluster: &str) -> char {
    cluster
        .chars()
        .find(|&c| !is_default_ignorable(c as u32))
        .or_else(|| cluster.chars().next())
        .unwrap_or(' ')
}

/// Selects the `cmap` subtable that `rustybuzz` shapes with (`find_best_cmap_subtable`), so
/// coverage checks in [`face_covers`] and [`HermeticResolver`] never report coverage for a
/// codepoint that only exists in a non-selected `cmap` subtable (such as `U+2191` / `U+2193` in
/// Roboto's `(PlatformId::Unicode, 3)` subtable while `rustybuzz` shapes with `(Windows, 10)`).
pub(crate) fn shaper_cmap_subtable<'a>(
    face: &rustybuzz::ttf_parser::Face<'a>,
) -> Option<rustybuzz::ttf_parser::cmap::Subtable<'a>> {
    use rustybuzz::ttf_parser::PlatformId;
    let subtables = face.tables().cmap?.subtables;
    const PRIORITY: &[(PlatformId, u16)] = &[
        (PlatformId::Windows, 0),
        (PlatformId::Windows, 10),
        (PlatformId::Unicode, 6),
        (PlatformId::Unicode, 4),
        (PlatformId::Windows, 1),
        (PlatformId::Unicode, 3),
        (PlatformId::Unicode, 2),
        (PlatformId::Unicode, 1),
        (PlatformId::Unicode, 0),
        (PlatformId::Macintosh, 0),
    ];
    for &(platform_id, encoding_id) in PRIORITY {
        for subtable in subtables {
            if subtable.platform_id == platform_id && subtable.encoding_id == encoding_id {
                return Some(subtable);
            }
        }
    }
    None
}

/// Whether `subtable` maps `c` to a non-`.notdef` glyph under `rustybuzz`'s `get_nominal_glyph`
/// rules.
#[inline]
pub(crate) fn shaper_subtable_covers_char(
    subtable: Option<&rustybuzz::ttf_parser::cmap::Subtable<'_>>,
    c: char,
) -> bool {
    use rustybuzz::ttf_parser::PlatformId;
    let Some(subtable) = subtable else {
        return false;
    };
    let u = c as u32;
    if subtable.glyph_index(u).is_some_and(|gid| gid.0 != 0) {
        return true;
    }
    if subtable.platform_id == PlatformId::Windows && subtable.encoding_id == 0 && u <= 0x00FF {
        return subtable.glyph_index(0xF000 + u).is_some_and(|gid| gid.0 != 0);
    }
    false
}

/// Whether `face`'s `rustybuzz`-selected `cmap` subtable covers every non-ignorable, non-control
/// character in `text`.
pub(crate) fn shaper_face_covers_text(face: &rustybuzz::ttf_parser::Face<'_>, text: &str) -> bool {
    let subtable = shaper_cmap_subtable(face);
    text.chars().all(|c| {
        is_default_ignorable(c as u32)
            || c.is_control()
            || shaper_subtable_covers_char(subtable.as_ref(), c)
    })
}

/// Whether `font` has a glyph for every character of `cluster` that needs one.
pub(crate) fn face_covers(font: &LoadedFont, cluster: &str) -> bool {
    let Some(face) = font.face.as_ref() else {
        return true;
    };
    shaper_face_covers_text(face.as_ref(), cluster)
}

/// Minikin's sticky characters (its sticky allowlist): kept in the previous cluster's face when
/// it has them, so punctuation does not switch fonts mid-word.
#[inline]
pub(crate) fn is_sticky_char(c: char) -> bool {
    matches!(
        c,
        '!' | ','
            | '-'
            | '.'
            | ':'
            | ';'
            | '?'
            | '\u{00A0}'
            | '\u{2010}'
            | '\u{2011}'
            | '\u{202F}'
            | '\u{2640}'
            | '\u{2642}'
            | '\u{2695}'
    ) || c.general_category_group() == GeneralCategoryGroup::Mark
}

/// A token may need a face other than its slice's: it has emoji or emoji components (beyond
/// ASCII), presentation selectors or joiners.
#[inline]
pub(crate) fn token_may_need_fallback(token: &str) -> bool {
    !token.is_ascii()
        && token.chars().any(|c| {
            let u = c as u32;
            u >= 0xA9
                && (matches!(u, 0x200C | 0x200D | 0xFE0E | 0xFE0F | 0x20E3)
                    || (0xE0020..=0xE007F).contains(&u)
                    || c.is_emoji_char_or_emoji_component())
        })
}

pub(crate) enum FaceChoice {
    Face(i32),
    /// The resolver has not been asked about this key yet.
    Unresolved(FallbackKey),
    /// No face draws the cluster: the paragraph falls back to the platform.
    Missing,
}

/// Minikin-style face for one grapheme cluster of a slice whose own face is `primary`.
pub(crate) fn choose_face(
    mgr: &FontManager,
    primary: &LoadedFont,
    slice: &ResolvedStyleSlice,
    cluster: &str,
    prev: Option<i32>,
    ctx: &ShapeCtx,
) -> FaceChoice {
    let first = cluster.chars().next().unwrap_or(' ');
    if let Some(p) = prev {
        if is_sticky_char(first) && mgr.font_by_id(p).is_some_and(|f| face_covers(f, cluster)) {
            return FaceChoice::Face(p);
        }
    }
    if cluster.chars().all(|c| is_default_ignorable(c as u32) || c.is_control()) {
        return FaceChoice::Face(prev.unwrap_or(primary.font_id));
    }
    let presentation = cluster_presentation(cluster);
    let want_color = presentation == Presentation::Emoji;
    if face_covers(primary, cluster) && (!want_color || primary.is_color) {
        return FaceChoice::Face(primary.font_id);
    }
    if ctx.fallback {
        let key = FallbackKey {
            family_code: slice.family_code,
            weight: slice.weight,
            italic: slice.italic,
            locale_id: ctx.locale_id,
            base: cluster_base(cluster),
            presentation,
        };
        match mgr.fallback_cache.get(&key) {
            None => return FaceChoice::Unresolved(key),
            Some(Some(id)) => {
                if mgr.font_by_id(*id).is_some_and(|f| face_covers(f, cluster)) {
                    return FaceChoice::Face(*id);
                }
            }
            Some(None) => {}
        }
    }
    // The registered faces, in order: the presentation's kind of face first.
    let mut relaxed = None;
    for f in &mgr.fonts {
        if f.from_resolver || f.font_id == primary.font_id || !face_covers(f, cluster) {
            continue;
        }
        if f.is_color == want_color {
            return FaceChoice::Face(f.font_id);
        }
        relaxed.get_or_insert(f.font_id);
    }
    if let Some(id) = relaxed {
        return FaceChoice::Face(id);
    }
    if face_covers(primary, cluster) {
        return FaceChoice::Face(primary.font_id);
    }
    if cluster.chars().all(char::is_whitespace) {
        return FaceChoice::Face(prev.unwrap_or(primary.font_id));
    }
    note_missing_cluster(cluster);
    FaceChoice::Missing
}

/// Asks the resolver about each of `misses` (`(key, cluster)`) not answered yet, registering the
/// faces it names. Append-only: font ids and earlier answers stay valid, so no cache is cleared.
pub(crate) fn resolve_fallback_misses(misses: &[(FallbackKey, String)]) {
    let Ok(mut mgr) = font_manager().write() else {
        return;
    };
    let Ok(resolver) = FONT_FALLBACK_RESOLVER.read() else {
        return;
    };
    for (key, cluster) in misses {
        if mgr.fallback_cache.contains_key(key) {
            continue;
        }
        let locale = locale_tags_of(key.locale_id);
        let request = FallbackRequest {
            text: cluster,
            family_code: key.family_code,
            weight: key.weight,
            italic: key.italic,
            locale: &locale,
            prefer_emoji: key.presentation == Presentation::Emoji,
            text_presentation: key.presentation == Presentation::Text,
        };
        let id = resolver
            .as_ref()
            .and_then(|r| r.resolve(&request))
            .map(|face| {
                mgr.register_fallback_face(&face.path, face.ttc_index, key.weight, key.italic)
            })
            .filter(|&id| id >= 0);
        mgr.fallback_cache.insert(*key, id);
    }
}

/// Faces the headless runtime and core tests register up front, by file name in the fonts
/// directory (`fonts/` in the repository, `:hermetic_test_fonts` in `core/BUILD`): `(path, family_code, weight, italic, is_fallback)`.
/// As on Android (`FastTextFontRegistry.initApi31`): the primary families, then the symbol faces
/// of the registry's symbol probe as registered fallbacks. The Noto faces are variable: registered
/// at `weight`, they match the static faces.
pub(crate) const HERMETIC_PRIMARY_FONTS: &[(&str, u8, u16, bool, bool)] = &[
    ("Roboto-Regular.ttf", 1, 400, false, false),
    ("Roboto-Medium.ttf", 1, 500, false, false),
    ("Roboto-Bold.ttf", 1, 700, false, false),
    ("Roboto-Italic.ttf", 1, 400, true, false),
    ("NotoSerif[wdth,wght].ttf", 2, 400, false, false),
    ("NotoSansMono[wdth,wght].ttf", 3, 400, false, false),
    ("NotoSansMath-Regular.ttf", 1, 400, false, true),
    ("NotoSansSymbols[wght].ttf", 1, 400, false, true),
    ("NotoSansSymbols2-Regular.ttf", 1, 400, false, true),
];

/// The fallback chain of the headless runtime and core tests, by file name, in Android `fonts.xml`
/// order: per-locale CJK faces, and Noto Color Emoji (with monochrome Noto Emoji as fallback).
pub(crate) const HERMETIC_FALLBACK_FONTS: &[&str] = &[
    "NotoNaskhArabic[wght].ttf",
    "NotoSansHebrew[wdth,wght].ttf",
    "NotoSansJP[wght].ttf",
    "NotoSansKR[wght].ttf",
    "NotoSansSC[wght].ttf",
    "NotoSansTC[wght].ttf",
    "NotoSansMath-Regular.ttf",
    "NotoSansSymbols[wght].ttf",
    "NotoSansSymbols2-Regular.ttf",
    "NotoColorEmoji.ttf",
    "NotoEmoji[wght].ttf",
];

/// The environment variable naming a directory that holds the bundled fonts
/// (`<dir>/Roboto-Regular.ttf`, ...).
pub const FONTS_DIR_ENV: &str = "AETHER_FONTS_DIR";

/// The optional font packs of an installed toolchain (`aether fonts install <pack>`), each with
/// the [`HERMETIC_FALLBACK_FONTS`] it adds. The primary faces always ship.
pub const FONT_PACKS: &[(&str, &[&str])] = &[
    (
        "cjk",
        &[
            "NotoSansJP[wght].ttf",
            "NotoSansKR[wght].ttf",
            "NotoSansSC[wght].ttf",
            "NotoSansTC[wght].ttf",
        ],
    ),
    ("emoji", &["NotoColorEmoji.ttf", "NotoEmoji[wght].ttf"]),
    ("rtl", &["NotoNaskhArabic[wght].ttf", "NotoSansHebrew[wdth,wght].ttf"]),
];

/// Bit per [`FONT_PACKS`] entry: a cluster of that pack's scripts that no loaded face draws.
static MISSING_FONT_PACKS: AtomicU8 = AtomicU8::new(0);

/// The [`FONT_PACKS`] index whose faces draw `cluster`'s script, for clusters no face drew.
fn font_pack_for_cluster(cluster: &str) -> Option<usize> {
    let pack = |name: &str| FONT_PACKS.iter().position(|(n, _)| *n == name);
    cluster.chars().find_map(|c| match c as u32 {
        0x1100..=0x11FF
        | 0x2E80..=0x2FDF
        | 0x3000..=0x303F
        | 0x3040..=0x30FF
        | 0x3100..=0x31FF
        | 0x3200..=0x9FFF
        | 0xA960..=0xA97F
        | 0xAC00..=0xD7FF
        | 0xF900..=0xFAFF
        | 0xFE30..=0xFE4F
        | 0xFF00..=0xFFEF
        | 0x20000..=0x3FFFF => pack("cjk"),
        0x0590..=0x06FF | 0x0750..=0x077F | 0x0870..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF => {
            pack("rtl")
        }
        0x1F000..=0x1FAFF | 0x2600..=0x27BF => pack("emoji"),
        _ => None,
    })
}

/// Records that no loaded face draws `cluster` (see [`take_missing_font_packs`]).
fn note_missing_cluster(cluster: &str) {
    if let Some(i) = font_pack_for_cluster(cluster) {
        MISSING_FONT_PACKS.fetch_or(1 << i, Ordering::Relaxed);
    }
}

/// The [`FONT_PACKS`] whose scripts appeared in text no loaded face could draw since the last
/// call (the text drew as missing glyphs), and clears the record. Tools report these so a slim
/// install says `aether fonts install cjk` instead of silently measuring tofu.
pub fn take_missing_font_packs() -> Vec<&'static str> {
    let bits = MISSING_FONT_PACKS.swap(0, Ordering::Relaxed);
    FONT_PACKS
        .iter()
        .enumerate()
        .filter(|(i, _)| bits & (1 << i) != 0)
        .map(|(_, (name, _))| *name)
        .collect()
}

/// The [`FONT_PACKS`] whose faces are all present beside the primary faces.
pub fn installed_font_packs() -> Vec<&'static str> {
    let Some(root) = hermetic_runfiles_root() else {
        return Vec::new();
    };
    FONT_PACKS
        .iter()
        .filter(|(_, files)| files.iter().all(|f| root.join(f).exists()))
        .map(|(name, _)| *name)
        .collect()
}

/// The directory the bundled fonts load from, if found.
pub fn bundled_fonts_dir() -> Option<std::path::PathBuf> {
    hermetic_runfiles_root()
}

/// Whether the bundled font set (`:hermetic_test_fonts`: Roboto, Noto symbols, CJK, emoji) can
/// be found. Without it, headless text falls back to a single system face (or synthetic widths),
/// so text measures and draws differently from every client; tools should refuse to audit then.
pub fn hermetic_fonts_available() -> bool {
    hermetic_runfiles_root().is_some_and(|root| {
        HERMETIC_PRIMARY_FONTS.iter().all(|(path, ..)| root.join(path).exists())
    })
}

/// The [`FONTS_DIR_ENV`] value as a font root, when it holds the primary faces.
pub(crate) fn fonts_dir_from_env(value: Option<std::ffi::OsString>) -> Option<std::path::PathBuf> {
    let dir = std::path::PathBuf::from(value.filter(|d| !d.is_empty())?);
    dir.join(HERMETIC_PRIMARY_FONTS[0].0).exists().then_some(dir)
}

/// Locates the root directory containing [`HERMETIC_PRIMARY_FONTS`] in runfiles or ancestor
/// directories.
pub(crate) fn hermetic_runfiles_root() -> Option<std::path::PathBuf> {
    let probe = HERMETIC_PRIMARY_FONTS[0].0;
    // An installed toolchain: `$AETHER_FONTS_DIR` (the npm shim sets it), then `lib/fonts` next
    // to the binary's `bin/` (the release tarball). Both hold the font files.
    if let Some(dir) = fonts_dir_from_env(std::env::var_os(FONTS_DIR_ENV)) {
        return Some(dir);
    }
    // A Bazel runfiles tree: `fonts/` under the repository's directory, wherever the runfiles
    // manifest puts it.
    let check_dir = |dir: &std::path::Path| -> Option<std::path::PathBuf> {
        for fonts in [dir.to_path_buf(), dir.join("fonts")] {
            if fonts.join(probe).exists() {
                return Some(fonts);
            }
        }
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let sub = entry.path().join("fonts");
                if sub.join(probe).exists() {
                    return Some(sub);
                }
            }
        }
        runfiles_manifest_dir(dir, &format!("fonts/{probe}"))
    };

    if let Ok(srcdir) = std::env::var("TEST_SRCDIR") {
        let srcdir = std::path::Path::new(&srcdir);
        if let Ok(ws) = std::env::var("TEST_WORKSPACE") {
            if let Some(found) = check_dir(&srcdir.join(&ws)) {
                return Some(found);
            }
            // The project's directory in the workspace (this file's path from the workspace
            // root, less its path in the project), for a project that isn't the workspace root
            // and a runfiles tree without a manifest.
            if let Some(project) = file!().strip_suffix("core/src/fast_text.rs") {
                if !project.is_empty() {
                    if let Some(found) = check_dir(&srcdir.join(&ws).join(project)) {
                        return Some(found);
                    }
                }
            }
        }
        if let Some(found) = check_dir(srcdir) {
            return Some(found);
        }
    }
    if let Ok(runfiles) = std::env::var("RUNFILES_DIR") {
        if let Some(found) = check_dir(std::path::Path::new(&runfiles)) {
            return Some(found);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        let mut runfiles_os = exe.as_os_str().to_os_string();
        runfiles_os.push(".runfiles");
        let exe_runfiles = std::path::PathBuf::from(runfiles_os);
        if let Some(found) = check_dir(&exe_runfiles) {
            return Some(found);
        }
        // `<prefix>/bin/aether_render` -> `<prefix>/lib/fonts`, also through a symlink on PATH
        // (`/usr/local/bin/aether_render -> /opt/aether/bin/aether_render`).
        for bin in [Some(exe.clone()), std::fs::canonicalize(&exe).ok()].into_iter().flatten() {
            if let Some(prefix) = bin.parent().and_then(std::path::Path::parent) {
                let fonts = prefix.join("lib").join("fonts");
                if fonts.join(probe).exists() {
                    return Some(fonts);
                }
            }
        }
        for anc in exe.ancestors() {
            for fonts in [anc.to_path_buf(), anc.join("fonts")] {
                if fonts.join(probe).exists() {
                    return Some(fonts);
                }
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        for anc in cwd.ancestors() {
            for fonts in [anc.to_path_buf(), anc.join("fonts")] {
                if fonts.join(probe).exists() {
                    return Some(fonts);
                }
            }
        }
    }
    None
}

/// The directory of the runfile ending in `suffix`, from the runfiles manifest in `runfiles`.
fn runfiles_manifest_dir(runfiles: &std::path::Path, suffix: &str) -> Option<std::path::PathBuf> {
    let manifest = std::fs::read_to_string(runfiles.join("MANIFEST")).ok()?;
    let slashed = format!("/{suffix}");
    manifest.lines().find_map(|line| {
        let (key, target) = line.split_once(' ').unwrap_or((line, ""));
        if key != suffix && !key.ends_with(&slashed) {
            return None;
        }
        let in_tree = runfiles.join(key);
        let file = if in_tree.exists() { in_tree } else { std::path::PathBuf::from(target) };
        file.parent().map(std::path::Path::to_path_buf)
    })
}

/// The hermetic stand-in for the platform resolver: the first face of
/// [`HERMETIC_FALLBACK_FONTS`] with the cluster, emoji faces first for emoji presentation and
/// others first otherwise. Of the per-locale CJK faces, only the locale's (like the `lang`
/// attributes of Android's `fonts.xml` CJK families).
pub(crate) struct HermeticResolver {
    pub(crate) faces: Vec<(String, &'static [u8])>,
}

impl HermeticResolver {
    const CJK_DIRS: [&'static str; 4] =
        ["/NotoSansJP[", "/NotoSansKR[", "/NotoSansSC[", "/NotoSansTC["];

    /// The CJK face (a file name prefix) for `locale`: JP, KR, TC (Hant, TW, HK, MO), else SC.
    pub(crate) fn cjk_dir_for(locale: &str) -> &'static str {
        let first = locale.split(',').next().unwrap_or("").trim().to_ascii_lowercase();
        if first.starts_with("ja") {
            "/NotoSansJP["
        } else if first.starts_with("ko") {
            "/NotoSansKR["
        } else if ["zh-hant", "zh-tw", "zh-hk", "zh-mo"].iter().any(|p| first.starts_with(p)) {
            "/NotoSansTC["
        } else {
            "/NotoSansSC["
        }
    }

    /// A color face, or the monochrome Noto Emoji standing in for one.
    pub(crate) fn is_emoji_face(path: &str, face: &rustybuzz::ttf_parser::Face<'_>) -> bool {
        let t = face.tables();
        path.contains("/NotoEmoji[")
            || t.cbdt.is_some()
            || t.sbix.is_some()
            || t.colr.is_some()
            || t.svg.is_some()
    }
}

impl FontFallbackResolver for HermeticResolver {
    fn resolve(&self, request: &FallbackRequest<'_>) -> Option<ResolvedFace> {
        let cjk_dir = Self::cjk_dir_for(request.locale);
        let candidates: Vec<(&str, bool)> = self
            .faces
            .iter()
            .filter(|(path, _)| {
                !Self::CJK_DIRS.iter().any(|d| path.contains(d)) || path.contains(cjk_dir)
            })
            .filter_map(|(path, data)| {
                let face = rustybuzz::ttf_parser::Face::parse(data, 0).ok()?;
                let covers = shaper_face_covers_text(&face, request.text);
                covers.then(|| (path.as_str(), Self::is_emoji_face(path, &face)))
            })
            .collect();
        candidates
            .iter()
            .find(|&&(_, emoji)| emoji == request.prefer_emoji)
            .or_else(|| candidates.first())
            .map(|&(path, _)| ResolvedFace { path: path.to_string(), ttc_index: 0 })
    }
}

impl FontManager {
    pub(crate) fn new() -> Self {
        Self {
            bytes_by_path: HashMap::new(),
            fonts: Vec::new(),
            headless_probed: false,
            probed_primary_styles: Vec::new(),
            fallback_cache: HashMap::new(),
            resolver_faces: HashMap::new(),
            hermetic_fallback_paths: Vec::new(),
        }
    }

    pub(crate) fn ensure_headless_fonts(&mut self) {
        if !self.fonts.is_empty() || self.headless_probed {
            return;
        }
        self.headless_probed = true;
        if self.register_hermetic_test_fonts() {
            return;
        }
        let candidates: &[(&str, u8, u16, bool)] = &[
            (
                "/usr/share/fonts/truetype/roboto/unhinted/RobotoTTF/Roboto-Regular.ttf",
                1,
                400,
                false,
            ),
            ("/usr/share/fonts/truetype/roboto/Roboto-Regular.ttf", 1, 400, false),
            ("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", 1, 400, false),
            ("/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf", 1, 400, false),
            ("C:/Windows/Fonts/segoeui.ttf", 1, 400, false),
            ("C:/Windows/Fonts/SegUIVar.ttf", 1, 400, false),
        ];
        // Only register the default sans-serif 400 upright face on cold start; other weights,
        // italics, and families are resolved lazily on first use by `ensure_primary_font`.
        for &(path, fam, weight, italic) in candidates {
            if std::path::Path::new(path).exists()
                && self.register_font(path, 0, fam, weight, italic, false) >= 0
            {
                break;
            }
        }
        if self.fonts.is_empty() {
            self.fonts.push(LoadedFont::synthetic(0, 1, 400, false));
            self.fonts.push(LoadedFont::synthetic(1, 1, 500, false));
            self.fonts.push(LoadedFont::synthetic(2, 1, 600, false));
            self.fonts.push(LoadedFont::synthetic(3, 1, 700, false));
            self.fonts.push(LoadedFont::synthetic(4, 3, 400, false));
        }
    }

    /// Registers [`HERMETIC_PRIMARY_FONTS`] from runfiles and installs a
    /// [`HermeticResolver`] over the [`HERMETIC_FALLBACK_FONTS`] that exist. `false` (nothing
    /// registered) when hermetic fonts are not present.
    pub(crate) fn register_hermetic_test_fonts(&mut self) -> bool {
        let Some(root) = hermetic_runfiles_root() else {
            return false;
        };
        for &(rel, fam, weight, italic, is_fallback) in HERMETIC_PRIMARY_FONTS {
            let path = root.join(rel);
            let _ =
                self.register_font(&path.to_string_lossy(), 0, fam, weight, italic, is_fallback);
        }
        if self.fonts.is_empty() {
            return false;
        }
        self.hermetic_fallback_paths = HERMETIC_FALLBACK_FONTS
            .iter()
            .map(|rel| root.join(rel))
            .filter(|p| p.exists())
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        let faces: Vec<(String, &'static [u8])> = self
            .hermetic_fallback_paths
            .clone()
            .into_iter()
            .filter_map(|path| {
                let data = self.font_bytes(&path)?;
                Some((path, data))
            })
            .collect();
        // Installed in place (the font manager lock is held): the flag still gates it.
        if let Ok(mut slot) = FONT_FALLBACK_RESOLVER.write() {
            *slot = Some(Box::new(HermeticResolver { faces }));
            FONT_FALLBACK_RESOLVER_INSTALLED.store(true, Ordering::Release);
        }
        REGISTERED_FALLBACK_RESOLVER_ACTIVE.store(false, Ordering::Release);
        true
    }

    /// The bytes of the font file at `path`, mapped once and kept for the process.
    pub(crate) fn font_bytes(&mut self, path: &str) -> Option<&'static [u8]> {
        if let Some(&cached) = self.bytes_by_path.get(path) {
            return Some(cached);
        }
        let bytes = map_font_file_cached(path)?;
        self.bytes_by_path.insert(path.to_string(), bytes);
        Some(bytes)
    }

    /// Parses face `ttc_index` of `path` at `weight` / `italic` into a [`LoadedFont`] with id
    /// `font_id`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn load_font(
        &mut self,
        path: &str,
        ttc_index: u32,
        font_id: i32,
        family_code: u8,
        weight: u16,
        italic: bool,
        is_fallback: bool,
        from_resolver: bool,
    ) -> Option<LoadedFont> {
        let slice = self.font_bytes(path)?;
        let mut face = Face::from_slice(slice, ttc_index)?;
        let opsz_tag = Tag::from_bytes(b"opsz");
        let is_apple_sf = {
            let file_name =
                std::path::Path::new(path).file_stem().and_then(|s| s.to_str()).unwrap_or("");
            (path.contains("/System/Library/Fonts/") || path.contains("/CoreUI/"))
                && (file_name.eq_ignore_ascii_case("sfui")
                    || file_name.eq_ignore_ascii_case("sfuiitalic")
                    || file_name.eq_ignore_ascii_case("sfns")
                    || file_name.eq_ignore_ascii_case("sfnsitalic"))
        };
        let wght_val = if is_apple_sf {
            match weight {
                500 => 510.0,
                600 => 590.0,
                _ => weight as f32,
            }
        } else {
            weight as f32
        };
        let variations = [
            Variation { tag: Tag::from_bytes(b"wght"), value: wght_val },
            Variation { tag: Tag::from_bytes(b"ital"), value: if italic { 1.0 } else { 0.0 } },
            Variation { tag: opsz_tag, value: 17.0 },
        ];
        face.set_variations(&variations);

        let upem = face.as_ref().units_per_em().max(1);
        let upem_f = upem as f32;
        let ascender_norm = (face.as_ref().ascender() as f32) / upem_f;
        let descender_norm = (face.as_ref().descender() as f32) / upem_f;
        let bbox = face.as_ref().global_bounding_box();
        // Cap `head` table global bounding box extremes (`yMax` / `yMin`) to Roboto's
        // `includeFontPadding` ratios (`1.135 * ascender`, `1.11 * descender`): multi-script
        // system collections such as Apple's `SFUI.ttc` include tall symbol/ornament glyphs in
        // `head` (`yMax ~1.29em`, `yMin ~-0.48em`) that would otherwise inflate single-line and
        // outer-line `top`/`bottom` metrics by 30-45%.
        let max_ymax_norm = (ascender_norm * 1.135).max(2156.0 / 2048.0);
        let min_ymin_norm = (descender_norm * 1.11).min(-555.0 / 2048.0);
        let ymax_norm = if bbox.y_max > 0 {
            ((bbox.y_max as f32) / upem_f).min(max_ymax_norm)
        } else {
            ascender_norm * 1.135
        };
        let ymin_norm = if bbox.y_min < 0 {
            ((bbox.y_min as f32) / upem_f).max(min_ymin_norm)
        } else {
            descender_norm * 1.11
        };
        let tables = face.as_ref().tables();
        let is_color = tables.cbdt.is_some()
            || tables.sbix.is_some()
            || tables.colr.is_some()
            || tables.svg.is_some();
        let effective_weight = face
            .as_ref()
            .variation_axes()
            .into_iter()
            .find(|axis| axis.tag == Tag::from_bytes(b"wght"))
            .map_or_else(
                || face.as_ref().weight().to_number(),
                |axis| (weight as f32).clamp(axis.min_value, axis.max_value).round() as u16,
            );
        let bitmap_strike_ppems = bitmap_strike_ppems(face.as_ref());
        Some(LoadedFont {
            font_id,
            family_code,
            weight,
            effective_weight,
            italic,
            is_fallback,
            upem,
            ascender_norm,
            descender_norm,
            ymax_norm,
            ymin_norm,
            face: Some(face),
            is_color,
            from_resolver,
            path: Some(Arc::from(path)),
            ttc_index,
            bitmap_strike_ppems,
            is_app: false,
        })
    }

    pub(crate) fn register_font(
        &mut self,
        path: &str,
        ttc_index: u32,
        family_code: u8,
        weight: u16,
        italic: bool,
        is_fallback: bool,
    ) -> i32 {
        let target_fam = if family_code == 0 { 1 } else { family_code };
        for existing in &self.fonts {
            if existing.family_code == target_fam
                && existing.weight == weight
                && existing.italic == italic
                && existing.is_fallback == is_fallback
                && existing.face.is_some()
                && !is_fallback
            {
                return existing.font_id;
            }
        }
        // Replace synthetic placeholders if real fonts are being registered.
        let replaces_synthetic = self.fonts.first().is_some_and(|f| f.face.is_none());
        let font_id = if replaces_synthetic { 0 } else { self.fonts.len() as i32 };
        let Some(font) = self.load_font(
            path,
            ttc_index,
            font_id,
            target_fam,
            weight,
            italic,
            is_fallback,
            false,
        ) else {
            return -1;
        };
        if replaces_synthetic {
            self.fonts.clear();
            self.probed_primary_styles.clear();
            self.fallback_cache.clear();
            self.resolver_faces.clear();
        }
        if !is_fallback && !self.probed_primary_styles.contains(&(target_fam, weight, italic)) {
            self.probed_primary_styles.push((target_fam, weight, italic));
        }
        self.fonts.push(font);
        font_id
    }

    /// Registers face `path` the app bundles as a `family_code` face ([`register_app_font`]),
    /// deduplicated; its id, or `-1` if it does not load or only synthetic faces exist.
    pub(crate) fn register_app_font(
        &mut self,
        path: &str,
        family_code: u8,
        weight: u16,
        italic: bool,
    ) -> i32 {
        if let Some(existing) = self.fonts.iter().find(|f| {
            f.is_app
                && f.family_code == family_code
                && f.weight == weight
                && f.italic == italic
                && f.path.as_deref() == Some(path)
        }) {
            return existing.font_id;
        }
        if self.fonts.first().is_none_or(|f| f.face.is_none()) {
            return -1;
        }
        let font_id = self.fonts.len() as i32;
        let Some(mut font) =
            self.load_font(path, 0, font_id, family_code, weight, italic, false, false)
        else {
            return -1;
        };
        font.is_app = true;
        self.fonts.push(font);
        font_id
    }

    /// Whether `family_code` has a face the app bundles.
    pub(crate) fn has_app_faces(&self, family_code: u8) -> bool {
        self.fonts.iter().any(|f| f.is_app && f.family_code == family_code)
    }

    /// Whether the primary style `(family_code, weight, italic)` is already registered or has
    /// already been probed for lazy loading.
    pub(crate) fn has_primary_style_or_probed(
        &self,
        family_code: u8,
        weight: u16,
        italic: bool,
    ) -> bool {
        if self.fonts.first().is_none_or(|f| f.face.is_none()) {
            return true;
        }
        if !self.hermetic_fallback_paths.is_empty() {
            return true;
        }
        let target_fam = if family_code == 0 { 1 } else { family_code };
        // The app's faces replace the family's system faces: none is loaded for it.
        if self.has_app_faces(target_fam) {
            return true;
        }
        self.probed_primary_styles.contains(&(target_fam, weight, italic))
            || self.fonts.iter().any(|f| {
                !f.is_fallback
                    && f.family_code == target_fam
                    && f.weight == weight
                    && f.italic == italic
            })
    }

    /// Resolves the font file and collection index for a primary `(target_fam, weight, italic)`
    /// style not yet registered: via `AFontMatcher` on Android, a variable face already loaded for
    /// the same family and slant, or a sibling font file in the base font directory.
    pub(crate) fn resolve_primary_face_path(
        &self,
        target_fam: u8,
        weight: u16,
        italic: bool,
    ) -> Option<(String, u32)> {
        #[cfg(target_os = "android")]
        if let Some(resolved) = (fast_text_platform_fonts::android_font_matcher::AndroidFontMatcher)
            .resolve(&FallbackRequest {
                text: "Aa",
                family_code: target_fam,
                weight,
                italic,
                locale: "",
                prefer_emoji: false,
                text_presentation: false,
            })
        {
            return Some((resolved.path, resolved.ttc_index));
        }

        #[cfg(target_vendor = "apple")]
        if let Some(resolved) = (fast_text_platform_fonts::apple_font_matcher::AppleFontMatcher)
            .resolve(&FallbackRequest {
                text: "Aa",
                family_code: target_fam,
                weight,
                italic,
                locale: "",
                prefer_emoji: false,
                text_presentation: false,
            })
        {
            return Some((resolved.path, resolved.ttc_index));
        }

        if let Some(existing) = self.fonts.iter().find(|f| {
            !f.is_fallback
                && f.family_code == target_fam
                && f.italic == italic
                && f.face.as_ref().is_some_and(|face| face.as_ref().is_variable())
        }) {
            if let Some(path) = existing.path.as_deref() {
                return Some((path.to_string(), existing.ttc_index));
            }
        }

        let base = self.fonts.iter().find(|f| !f.is_fallback)?;
        let base_path = std::path::Path::new(base.path.as_deref()?);
        let base_dir = base_path.parent()?;
        let candidates: &[&str] = match (target_fam, italic) {
            (1, true) if weight >= 600 => &[
                "Roboto-BoldItalic.ttf",
                "RobotoStatic-BoldItalic.ttf",
                "Roboto-Italic.ttf",
                "RobotoStatic-Italic.ttf",
                "segoeuiz.ttf",
                "segoeuii.ttf",
                "DejaVuSans-BoldOblique.ttf",
                "DejaVuSans-Oblique.ttf",
                "LiberationSans-BoldItalic.ttf",
                "LiberationSans-Italic.ttf",
            ],
            (1, true) => &[
                "Roboto-Italic.ttf",
                "RobotoStatic-Italic.ttf",
                "segoeuii.ttf",
                "DejaVuSans-Oblique.ttf",
                "LiberationSans-Italic.ttf",
            ],
            (1, false) if weight < 350 => &[
                "Roboto-Light.ttf",
                "RobotoStatic-Light.ttf",
                "segoeuil.ttf",
                "segoeuisl.ttf",
                "SegUIVar.ttf",
            ],
            (1, false) if weight >= 650 => &[
                "Roboto-Bold.ttf",
                "RobotoStatic-Bold.ttf",
                "segoeuib.ttf",
                "SegUIVar.ttf",
                "DejaVuSans-Bold.ttf",
                "LiberationSans-Bold.ttf",
            ],
            (1, false) if (450..650).contains(&weight) => &[
                "Roboto-Medium.ttf",
                "RobotoStatic-Medium.ttf",
                "seguisb.ttf",
                "segoeui.ttf",
                "SegUIVar.ttf",
            ],
            (1, false) => &[
                "Roboto-Regular.ttf",
                "RobotoStatic-Regular.ttf",
                "segoeui.ttf",
                "SegUIVar.ttf",
                "DejaVuSans.ttf",
                "LiberationSans-Regular.ttf",
            ],
            (2, true) if weight >= 600 => &[
                "NotoSerif-BoldItalic.ttf",
                "NotoSerif-Italic.ttf",
                "NotoSerif[wdth,wght].ttf",
                "NotoSerif-Regular.ttf",
                "timesbi.ttf",
                "timesi.ttf",
            ],
            (2, true) => &[
                "NotoSerif-Italic.ttf",
                "NotoSerif[wdth,wght].ttf",
                "NotoSerif-Regular.ttf",
                "timesi.ttf",
            ],
            (2, false) if weight >= 600 => &[
                "NotoSerif-Bold.ttf",
                "NotoSerif[wdth,wght].ttf",
                "NotoSerif-Regular.ttf",
                "SitkaVF.ttf",
                "timesbd.ttf",
            ],
            (2, false) => &[
                "NotoSerif-Regular.ttf",
                "NotoSerif[wdth,wght].ttf",
                "SitkaVF.ttf",
                "times.ttf",
                "georgia.ttf",
            ],
            (3, _) => &[
                "DroidSansMono.ttf",
                "NotoSansMono[wdth,wght].ttf",
                "NotoSansMono-Regular.ttf",
                "CascadiaMono.ttf",
                "consola.ttf",
                "DejaVuSansMono.ttf",
                "LiberationMono-Regular.ttf",
            ],
            (4, _) => &["DancingScript-Regular.ttf", "segoesc.ttf"],
            _ => &[],
        };
        for &name in candidates {
            let candidate = base_dir.join(name);
            if candidate.exists() {
                return Some((candidate.to_string_lossy().into_owned(), 0));
            }
        }
        None
    }

    /// Lazily resolves and registers the primary face for `(family_code, weight, italic)` on first
    /// use without renumbering existing font ids or invalidating shaped caches.
    pub(crate) fn ensure_primary_font(
        &mut self,
        family_code: u8,
        weight: u16,
        italic: bool,
    ) -> i32 {
        let target_fam = if family_code == 0 { 1 } else { family_code };
        if self.has_primary_style_or_probed(target_fam, weight, italic) {
            return self.select_font(target_fam, weight, italic).map_or(-1, |f| f.font_id);
        }
        self.probed_primary_styles.push((target_fam, weight, italic));
        let Some((path, ttc_index)) = self.resolve_primary_face_path(target_fam, weight, italic)
        else {
            return self.select_font(target_fam, weight, italic).map_or(-1, |f| f.font_id);
        };
        let font_id = self.fonts.len() as i32;
        let Some(font) =
            self.load_font(&path, ttc_index, font_id, target_fam, weight, italic, false, false)
        else {
            return self.select_font(target_fam, weight, italic).map_or(-1, |f| f.font_id);
        };
        self.fonts.push(font);
        font_id
    }

    /// Registers a face a [`FontFallbackResolver`] named (deduplicated), appended without
    /// renumbering any font: `-1` if it does not load, or only synthetic faces exist.
    pub(crate) fn register_fallback_face(
        &mut self,
        path: &str,
        ttc_index: u32,
        weight: u16,
        italic: bool,
    ) -> i32 {
        if self.fonts.first().is_none_or(|f| f.face.is_none()) {
            return -1;
        }
        let key = (path.to_string(), ttc_index, weight, italic);
        if let Some(&id) = self.resolver_faces.get(&key) {
            return id;
        }
        let font_id = self.fonts.len() as i32;
        let Some(font) = self.load_font(path, ttc_index, font_id, 0, weight, italic, true, true)
        else {
            return -1;
        };
        self.fonts.push(font);
        self.resolver_faces.insert(key, font_id);
        font_id
    }

    pub(crate) fn select_font(
        &self,
        family_code: u8,
        weight: u16,
        italic: bool,
    ) -> Option<&LoadedFont> {
        let target_fam = if family_code == 0 { 1 } else { family_code };
        if self.has_app_faces(target_fam) {
            return self
                .fonts
                .iter()
                .filter(|f| f.is_app && f.family_code == target_fam)
                .min_by_key(|f| {
                    (i32::from(f.italic != italic), css_weight_match_rank(weight, f.weight))
                });
        }
        let mut best: Option<&LoadedFont> = None;
        let mut best_score = i32::MAX;
        for f in &self.fonts {
            if f.is_fallback {
                continue;
            }
            let fam_penalty = if f.family_code == target_fam { 0 } else { 10_000 };
            let italic_penalty = if f.italic == italic { 0 } else { 2_000 };
            let weight_penalty = (f.weight as i32 - weight as i32).abs();
            let score = fam_penalty + italic_penalty + weight_penalty;
            if score < best_score {
                best_score = score;
                best = Some(f);
            }
        }
        best.or_else(|| self.fonts.first())
    }

    pub(crate) fn font_by_id(&self, id: i32) -> Option<&LoadedFont> {
        self.fonts.get(id as usize)
    }
}

/// The order CSS font matching (`font-weight`) tries an available weight in for `desired`
/// (lower first): from 400 to 500, the weights up to 500 ascending, then below descending, then
/// above 500; below 400, lighter descending then heavier; above 500, heavier ascending then
/// lighter.
pub(crate) fn css_weight_match_rank(desired: u16, available: u16) -> i32 {
    let (d, a) = (i32::from(desired), i32::from(available));
    if a == d {
        return 0;
    }
    if (400..=500).contains(&d) {
        if a > d && a <= 500 {
            return a - d;
        }
        if a < d {
            return 1_000 + (d - a);
        }
        return 2_000 + (a - d);
    }
    if d < 400 {
        if a < d {
            return d - a;
        }
        return 1_000 + (a - d);
    }
    if a > d {
        return a - d;
    }
    1_000 + (d - a)
}

pub(crate) fn font_manager() -> &'static RwLock<FontManager> {
    static INSTANCE: OnceLock<RwLock<FontManager>> = OnceLock::new();
    INSTANCE.get_or_init(|| RwLock::new(FontManager::new()))
}

/// The bytes of the font file at `path` for the rest of the process: a private read-only mapping
/// (system fallback faces such as the CJK ones are tens of MB, mostly never touched), or the file
/// read into memory where mapping fails.
pub(crate) fn map_font_file(path: &str) -> Option<&'static [u8]> {
    #[cfg(unix)]
    {
        use std::os::unix::io::AsRawFd;
        let file = std::fs::File::open(path).ok()?;
        let len = usize::try_from(file.metadata().ok()?.len()).ok()?;
        if len == 0 {
            return None;
        }
        // SAFETY: a fresh private read-only mapping of `len` bytes of an open file; the fd may be
        // closed afterwards. It is never unmapped, so the slice is valid for the process. Font
        // files (system fonts, packaged assets) are not truncated while in use.
        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ,
                libc::MAP_PRIVATE,
                file.as_raw_fd(),
                0,
            )
        };
        if ptr != libc::MAP_FAILED {
            // SAFETY: `ptr` maps `len` readable bytes that are never unmapped or written.
            return Some(unsafe { std::slice::from_raw_parts(ptr as *const u8, len) });
        }
    }
    let bytes = std::fs::read(path).ok()?;
    Some(Box::leak(bytes.into_boxed_slice()))
}

/// The strike sizes of a bitmap-only face: the `CBLC` `BitmapSize` ppems, when the face has no
/// outlines (`glyf`, `CFF `, `CFF2`). All zero otherwise.
pub(crate) fn bitmap_strike_ppems(
    face: &rustybuzz::ttf_parser::Face<'_>,
) -> [u8; MAX_BITMAP_STRIKES] {
    let mut out = [0u8; MAX_BITMAP_STRIKES];
    let tables = face.tables();
    if tables.glyf.is_some() || tables.cff.is_some() || tables.cff2.is_some() {
        return out;
    }
    let Some(cblc) = face.raw_face().table(Tag::from_bytes(b"CBLC")) else {
        return out;
    };
    // `CBLC` header: version (4 bytes), numSizes (u32); then 48-byte `BitmapSize` records with
    // ppemX at byte 44.
    let Some(num_sizes) = cblc.get(4..8).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    else {
        return out;
    };
    let mut n = 0;
    for i in 0..num_sizes as usize {
        let Some(&ppem) = cblc.get(8 + i * 48 + 44) else {
            break;
        };
        if ppem == 0 || out[..n].contains(&ppem) {
            continue;
        }
        if n == MAX_BITMAP_STRIKES {
            break;
        }
        out[n] = ppem;
        n += 1;
    }
    out
}

/// The strike a bitmap-only face draws `size_px` text from: the smallest at or above `size_px`,
/// else the largest. 0 for an outline face (no strikes).
pub fn select_bitmap_strike_ppem(strikes: &[u8], size_px: f32) -> u8 {
    let mut smallest_above = 0u8;
    let mut largest = 0u8;
    for &ppem in strikes.iter().filter(|&&p| p != 0) {
        largest = largest.max(ppem);
        if f32::from(ppem) >= size_px && (smallest_above == 0 || ppem < smallest_above) {
            smallest_above = ppem;
        }
    }
    if smallest_above != 0 {
        smallest_above
    } else {
        largest
    }
}

/// The advance of a glyph of a bitmap-only face at `size_px`: the strike's integer advance (the
/// `hmtx` advance at the strike ppem, rounded) scaled to the size, unhinted. This is what the
/// platform lays bitmap emoji out with.
pub(crate) fn bitmap_strike_glyph_h_advance(
    face: &Face<'_>,
    gid: u32,
    strike_ppem: u8,
    size_px: f32,
) -> f32 {
    let upem = f32::from(face.as_ref().units_per_em().max(1));
    let strike = f32::from(strike_ppem);
    let advance = base_glyph_h_advance(face, GlyphId(gid as u16)) as f32;
    (advance * strike / upem).round() * size_px / strike
}

/// The font file, face index, weight and italic of face `font_id` (`None` for an unknown or
/// synthetic id): what the host needs to build the identical platform font for a face it did not
/// register itself (a [`FontFallbackResolver`] face). The weight and italic are the face's `wght`
/// and `ital` variation coordinates, for variable faces.
pub fn font_file_info(font_id: i32) -> Option<(String, u32, u16, bool)> {
    let mgr = font_manager().read().ok()?;
    let font = mgr.font_by_id(font_id)?;
    let path = font.path.as_ref()?;
    Some((path.to_string(), font.ttc_index, font.weight, font.italic))
}

/// Calls `f` with the [`LoadedFont`] for `font_id` under the font manager read lock.
pub fn with_loaded_font<R>(font_id: i32, f: impl FnOnce(&LoadedFont) -> R) -> Option<R> {
    let mgr = font_manager().read().ok()?;
    let font = mgr.font_by_id(font_id)?;
    Some(f(font))
}

/// Ensures the headless / hermetic font faces are registered when no host fonts are loaded yet.
pub fn ensure_headless_fonts() {
    if !FONTS_INITIALIZED.load(Ordering::Acquire) {
        if let Ok(mut mgr) = font_manager().write() {
            mgr.ensure_headless_fonts();
            if !mgr.fonts.is_empty() {
                FONTS_INITIALIZED.store(true, Ordering::Release);
            }
        }
    }
}

/// Process-wide cache of mapped font files so `resolve_ttc_index` and `FontFallbackResolver`
/// implementations can inspect font collection faces without acquiring the `FontManager` lock.
pub(crate) fn map_font_file_cached(path: &str) -> Option<&'static [u8]> {
    static MAPPED: OnceLock<RwLock<HashMap<String, &'static [u8]>>> = OnceLock::new();
    let cache = MAPPED.get_or_init(|| RwLock::new(HashMap::new()));
    if let Ok(guard) = cache.read() {
        if let Some(&bytes) = guard.get(path) {
            return Some(bytes);
        }
    }
    let bytes = map_font_file(path)?;
    if let Ok(mut guard) = cache.write() {
        let entry = *guard.entry(path.to_string()).or_insert(bytes);
        return Some(entry);
    }
    Some(bytes)
}

/// Extracts the PostScript name (`name_id == 6`) from a parsed `ttf_parser::Face`.
pub(crate) fn face_postscript_name(face: &rustybuzz::ttf_parser::Face<'_>) -> Option<String> {
    for name in face.names() {
        if name.name_id == rustybuzz::ttf_parser::name_id::POST_SCRIPT_NAME {
            if let Some(s) = name.to_string() {
                if !s.is_empty() {
                    return Some(s);
                }
            }
            if let Ok(s) = std::str::from_utf8(name.name) {
                if !s.is_empty() && s.is_ascii() {
                    return Some(s.to_string());
                }
            }
        }
    }
    None
}

/// Resolves the 0-based collection index (`ttc_index`) in `path` whose PostScript name matches
/// `postscript_name`, falling back to the first face in the collection that covers `text` (or `0`
/// for single-face files).
pub fn resolve_ttc_index_with_text(path: &str, postscript_name: &str, text: &str) -> u32 {
    let Some(slice) = map_font_file_cached(path) else {
        return 0;
    };
    let count = rustybuzz::ttf_parser::fonts_in_collection(slice).unwrap_or(1);
    if count <= 1 {
        return 0;
    }
    if !postscript_name.is_empty() {
        for idx in 0..count {
            if let Ok(face) = rustybuzz::ttf_parser::Face::parse(slice, idx) {
                if face_postscript_name(&face).as_deref() == Some(postscript_name) {
                    return idx;
                }
            }
        }
    }
    if !text.is_empty() {
        for idx in 0..count {
            if let Ok(face) = rustybuzz::ttf_parser::Face::parse(slice, idx) {
                if shaper_face_covers_text(&face, text) {
                    return idx;
                }
            }
        }
    }
    0
}

/// Resolves the 0-based collection index (`ttc_index`) in `path` whose PostScript name matches
/// `postscript_name` (or `0` for single-face files or if unmatched).
pub fn resolve_ttc_index(path: &str, postscript_name: &str) -> u32 {
    resolve_ttc_index_with_text(path, postscript_name, "")
}

/// Registers a `.ttf` or `.ttc` font file at `path` (face `ttc_index`) and returns its `font_id`,
/// or `-1` if the file could not be loaded or parsed.
pub fn register_font(
    path: &str,
    ttc_index: u32,
    family_code: u8,
    weight: u16,
    italic: bool,
    is_fallback: bool,
) -> i32 {
    let Ok(mut mgr) = font_manager().write() else {
        return -1;
    };
    let id = mgr.register_font(path, ttc_index, family_code, weight, italic, is_fallback);
    if id >= 0 {
        if is_fallback && REGISTERED_FALLBACK_RESOLVER_ACTIVE.load(Ordering::Acquire) {
            // Keep an opted-in registered-faces resolver current.
            install_registered_fallback_resolver_locked(&mut mgr);
        }
        FONTS_INITIALIZED.store(true, Ordering::Release);
        // Registering can renumber fonts (synthetic placeholders are
        // replaced), so every thread's caches are stale: bumped while the
        // write lock is held, and checked by each thread on entry.
        FONT_EPOCH.fetch_add(1, Ordering::AcqRel);
        clear_caches();
    }
    id
}

/// Set once a host opts into [`install_registered_fallback_resolver`]: later fallback
/// registrations then refresh that resolver's faces.
static REGISTERED_FALLBACK_RESOLVER_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Installs a [`HermeticResolver`] over the faces registered with [`register_font`] as fallbacks,
/// for hosts with no platform matcher.
/// Explicit opt-in: Android (`AFontMatcher`) and Apple (CoreText) install their platform
/// resolver, which this never replaces, and the hermetic test fonts install their own. Returns
/// whether a resolver over registered faces is now installed.
pub fn install_registered_fallback_resolver() -> bool {
    let Ok(mut mgr) = font_manager().write() else {
        return false;
    };
    if FONT_FALLBACK_RESOLVER_INSTALLED.load(Ordering::Acquire)
        && !REGISTERED_FALLBACK_RESOLVER_ACTIVE.load(Ordering::Acquire)
    {
        return false;
    }
    let installed = install_registered_fallback_resolver_locked(&mut mgr);
    if installed {
        REGISTERED_FALLBACK_RESOLVER_ACTIVE.store(true, Ordering::Release);
        FONT_EPOCH.fetch_add(1, Ordering::AcqRel);
        drop(mgr);
        clear_caches();
    }
    installed
}

fn install_registered_fallback_resolver_locked(mgr: &mut FontManager) -> bool {
    let mut faces: Vec<(String, &'static [u8])> = Vec::new();
    for f in &mgr.fonts {
        if !f.is_fallback {
            continue;
        }
        if let Some(p) = f.path.as_deref() {
            if let Some(&bytes) = mgr.bytes_by_path.get(p) {
                if !faces.iter().any(|(ep, _)| ep == p) {
                    faces.push((p.to_string(), bytes));
                }
            }
        }
    }
    if faces.is_empty() {
        return false;
    }
    if let Ok(mut slot) = FONT_FALLBACK_RESOLVER.write() {
        *slot = Some(Box::new(HermeticResolver { faces }));
        FONT_FALLBACK_RESOLVER_INSTALLED.store(true, Ordering::Release);
    }
    mgr.fallback_cache.clear();
    true
}

/// Registers face `path` the app bundles (see `app_fonts`) as a `family_code` face at `weight` /
/// `italic`: while the family has app faces, FastText draws it only with them (CSS weight
/// matching among them, synthetic bold above their weights). Returns its `font_id`, or `-1`.
pub fn register_app_font(path: &str, family_code: u8, weight: u16, italic: bool) -> i32 {
    if !FONTS_INITIALIZED.load(Ordering::Acquire) {
        ensure_headless_fonts();
    }
    let Ok(mut mgr) = font_manager().write() else {
        return -1;
    };
    let known = mgr.fonts.len();
    let id = mgr.register_app_font(path, family_code, weight, italic);
    if id >= 0 && mgr.fonts.len() != known {
        FONT_EPOCH.fetch_add(1, Ordering::AcqRel);
        clear_caches();
    }
    id
}

/// Retires every face [`register_app_font`] registered (the app's fonts changed): they are never
/// selected again, and the generic families draw with their system faces until the host
/// registers the new ones. Font ids stay stable.
pub fn retire_app_fonts() {
    let Ok(mut mgr) = font_manager().write() else {
        return;
    };
    let mut retired = false;
    for f in mgr.fonts.iter_mut().filter(|f| f.is_app) {
        f.is_app = false;
        f.family_code = RETIRED_FAMILY_CODE;
        retired = true;
    }
    if retired {
        FONT_EPOCH.fetch_add(1, Ordering::AcqRel);
        clear_caches();
    }
}

/// The family code of a retired app face: no text asks for it.
const RETIRED_FAMILY_CODE: u8 = u8::MAX;

/// Bumped by every successful [`register_font`].
pub(crate) static FONT_EPOCH: AtomicU64 = AtomicU64::new(0);

thread_local! {
    /// The [`FONT_EPOCH`] this thread's caches were filled under.
    pub(crate) static TL_FONT_EPOCH: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// The [`font_fallback_active`] state this thread's caches were filled under.
    pub(crate) static TL_FONT_FALLBACK_ACTIVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The number of fonts registered so far; changes whenever font ids may.
pub fn font_epoch() -> u64 {
    FONT_EPOCH.load(Ordering::Acquire)
}

/// Clears this thread's caches if a font was registered (on any thread) since they were filled,
/// or per-cluster font fallback was turned on or off. Returns [`font_fallback_active`].
pub(crate) fn sync_font_epoch() -> bool {
    let epoch = font_epoch();
    let active = font_fallback_active();
    TL_FONT_EPOCH.with(|seen| {
        TL_FONT_FALLBACK_ACTIVE.with(|seen_active| {
            if (seen.get() != epoch || seen_active.get() != active) && try_clear_caches() {
                seen.set(epoch);
                seen_active.set(active);
            }
        })
    });
    active
}

/// Clears thread-local FastText shaping and layout caches on the calling thread.
pub fn clear_caches() {
    try_clear_caches();
}

/// Invalidates thread-local FastText shaping and layout caches across all threads by bumping
/// [`FONT_EPOCH`], and immediately clears the calling thread's caches.
pub fn clear_all_threads_caches() {
    FONT_EPOCH.fetch_add(1, Ordering::AcqRel);
    try_clear_caches();
}

/// [`clear_caches`]; `false` when the caches are in use on this thread.
pub(crate) fn try_clear_caches() -> bool {
    TL_STATE.with(|cell| {
        if let Ok(mut st) = cell.try_borrow_mut() {
            st.run_cache_cur.clear();
            st.run_cache_prev.clear();
            st.word_cache_cur.clear();
            st.word_cache_prev.clear();
            st.paragraph_cache_cur.clear();
            st.paragraph_cache_prev.clear();
            st.ellipsis_cache.clear();
            st.node_cache.clear();
            st.node_cache_prev.clear();
            true
        } else {
            false
        }
    })
}

#[path = "fast_text_cache.rs"]
mod fast_text_cache;
#[path = "fast_text_node.rs"]
mod fast_text_node;
#[path = "fast_text_platform_fonts.rs"]
mod fast_text_platform_fonts;
#[path = "fast_text_shaper.rs"]
mod fast_text_shaper;
#[cfg(test)]
#[path = "fast_text_tests.rs"]
mod fast_text_tests;

pub use fast_text_cache::*;
pub use fast_text_node::*;
pub use fast_text_platform_fonts::*;
pub use fast_text_shaper::*;
