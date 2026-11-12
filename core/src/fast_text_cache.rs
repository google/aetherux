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

//! Multi-tier thread-local shaping, paragraph, and node layout caches for FastText.

use super::*;

#[derive(Clone, Copy, Default)]
pub(crate) struct RapidHasher(pub(crate) u64);

impl RapidHasher {
    #[inline]
    pub(crate) fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    #[inline]
    pub(crate) fn write_u64_mix(&mut self, v: u64) {
        self.0 = (self.0 ^ v).wrapping_mul(0x100_0000_01b3);
    }
}

impl Hasher for RapidHasher {
    #[inline]
    fn finish(&self) -> u64 {
        let mut h = self.0;
        h ^= h >> 33;
        h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
        h ^= h >> 33;
        h
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut i = 0;
        while i + 8 <= bytes.len() {
            let chunk = u64::from_le_bytes(bytes[i..i + 8].try_into().unwrap());
            self.write_u64_mix(chunk);
            i += 8;
        }
        if i < bytes.len() {
            let mut tail = 0u64;
            for (shift, &b) in bytes[i..].iter().enumerate() {
                tail |= (b as u64) << (shift * 8);
            }
            self.write_u64_mix(tail);
        }
        self.write_u64_mix(bytes.len() as u64);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct StyleSliceKey {
    pub(crate) font_id: i32,
    /// [`ShapeCtx::cache_tag`].
    pub(crate) ctx_tag: u32,
    pub(crate) size_q8: u32,
    pub(crate) letter_spacing_q8: i32,
    pub(crate) fg_argb: i32,
    pub(crate) bg_argb: i32,
    pub(crate) decoration_flags: i32,
}

#[inline]
pub(crate) fn hash_word_key(word: &str, font_id: i32, size_q8: u32, ctx_tag: u32) -> u64 {
    let mut h = RapidHasher::new();
    h.write(word.as_bytes());
    h.write_u64_mix(((font_id as u32 as u64) << 32) | (size_q8 as u64));
    if ctx_tag != 0 {
        h.write_u64_mix(ctx_tag as u64);
    }
    h.finish()
}

#[inline]
pub(crate) fn hash_run_key(text: &str, style: &StyleSliceKey) -> u64 {
    let mut h = RapidHasher::new();
    h.write(text.as_bytes());
    style.hash(&mut h);
    h.finish()
}

#[inline]
pub(crate) fn hash_spans(spans: &[AetherPackedTextSpan]) -> u64 {
    if spans.is_empty() {
        return 0;
    }
    let mut h = RapidHasher::new();
    for s in spans {
        h.write_u64_mix(((s.start_utf16 as u32 as u64) << 32) | (s.end_utf16 as u32 as u64));
        h.write_u64_mix(((s.fg_argb as u64) << 32) | (s.bg_argb as u64));
        h.write_u64_mix(((s.font_size_bits as u64) << 32) | (s.font_weight as u32 as u64));
        h.write_u64_mix(((s.run_ref as u64) << 32) | (s.style_flags as u64));
    }
    h.finish()
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub(crate) fn hash_paragraph_key(
    raw_text: &str,
    spans_hash: u64,
    spans_len: usize,
    typo_lo: i64,
    typo_hi: i64,
    ls_bits: u32,
    density_bits: u32,
    font_scale_bits: u32,
    locale_id: u32,
    ext_hash: u64,
) -> u64 {
    let mut h = RapidHasher::new();
    h.write(raw_text.as_bytes());
    if locale_id != 0 {
        h.write_u64_mix(locale_id as u64);
    }
    h.write_u64_mix(typo_lo as u64);
    h.write_u64_mix(typo_hi as u64);
    h.write_u64_mix(((ls_bits as u64) << 32) | (density_bits as u64));
    h.write_u64_mix(((font_scale_bits as u64) << 32) | (spans_len as u64));
    if spans_len > 0 {
        h.write_u64_mix(spans_hash);
    }
    if ext_hash != 0 {
        h.write_u64_mix(ext_hash);
    }
    h.finish()
}

#[derive(Clone, Copy)]
pub(crate) struct CachedWordGlyph {
    pub(crate) glyph_id: u32,
    pub(crate) font_id: i32,
    pub(crate) cluster_rel: u32,
    pub(crate) x_advance_px: f32,
    pub(crate) x_offset_px: f32,
    pub(crate) y_offset_px: f32,
}

#[derive(Clone)]
pub(crate) struct CachedWordEntry {
    pub(crate) word: Rc<str>,
    pub(crate) font_id: i32,
    pub(crate) size_q8: u32,
    pub(crate) ctx_tag: u32,
    pub(crate) glyphs: Rc<[CachedWordGlyph]>,
}

#[derive(Clone, Copy)]
pub(crate) struct ShapedGlyph {
    pub(crate) glyph_id: u32,
    pub(crate) cluster: u32,
    pub(crate) x_advance_px: f32,
    pub(crate) x_offset_px: f32,
    pub(crate) y_offset_px: f32,
    pub(crate) font_id: i32,
    pub(crate) size_px: f32,
    pub(crate) fg_argb: i32,
    pub(crate) bg_argb: i32,
    pub(crate) decoration_flags: i32,
    pub(crate) grapheme_continuation: bool,
}

#[derive(Clone)]
pub(crate) struct CachedShapedRunEntry {
    pub(crate) text: Rc<str>,
    pub(crate) style: StyleSliceKey,
    pub(crate) glyphs: Rc<[ShapedGlyph]>,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct EllipsisShape {
    pub(crate) glyph_id: u32,
    pub(crate) advance_px: f32,
    pub(crate) font_id: i32,
}

#[derive(Clone, Copy)]
pub struct PositionedRun {
    pub font_id: i32,
    pub size_px_bits: i32,
    pub fg_argb: i32,
    pub bg_argb: i32,
    pub decoration_flags: i32,
    pub start_glyph: i32,
    pub glyph_count: i32,
    pub start_x_bits: i32,
    pub end_x_bits: i32,
    pub baseline_y_bits: i32,
}

pub(crate) struct ShapedParagraph {
    pub(crate) transformed_text: Box<str>,
    pub(crate) raw_glyphs: Box<[ShapedGlyph]>,
    pub(crate) break_flags: Box<[u8]>,
    pub(crate) min_intrinsic_width_px: Cell<i32>,
    pub(crate) base_font_id: i32,
    pub(crate) base_size_px: f32,
    pub(crate) target_line_height_px: f32,
    pub(crate) base_fg_argb: i32,
    /// Bidi levels ([`resolve_bidi`]); `None` when the text is all left-to-right.
    pub(crate) bidi: Option<BidiLevels>,
    /// Bidi levels of `UINode.truncation_indicator` (`None` when LTR or no indicator).
    pub(crate) indicator_bidi: Option<BidiLevels>,
    /// `TextTruncation` mode (`0`/`1` = End, `2` = Start, `3` = Middle, `4` = EndAtWord).
    pub(crate) truncation: u8,
    /// Shaped glyphs of `UINode.truncation_indicator` (clusters tagged with
    /// [`CLUSTER_INDICATOR_BIT`]), or `None` for the default `"…"` ellipsis.
    pub(crate) indicator_glyphs: Option<Box<[ShapedGlyph]>>,
}

impl ShapedParagraph {
    #[inline]
    pub(crate) fn min_intrinsic_width(&self) -> i32 {
        let cached = self.min_intrinsic_width_px.get();
        if cached >= 0 {
            return cached;
        }
        let computed = compute_min_intrinsic_width_px(
            &self.transformed_text,
            &self.raw_glyphs,
            &self.break_flags,
        );
        self.min_intrinsic_width_px.set(computed);
        computed
    }
}

pub(crate) struct PositionedParagraphLayout {
    pub(crate) min_width_px: i32,
    pub(crate) max_width_px: i32,
    pub(crate) max_lines: i32,
    pub(crate) is_rtl: bool,
    pub(crate) did_wrap: bool,
    pub(crate) did_truncate: bool,
    pub(crate) line_count: u16,
    pub(crate) is_left_aligned: bool,
    pub(crate) natural_width_px: i32,
    pub(crate) width_px: i32,
    pub(crate) height_px: i32,
    pub(crate) first_baseline_px: i32,
    pub(crate) last_baseline_px: i32,
    pub(crate) runs: Box<[PositionedRun]>,
    pub(crate) glyphs: Box<[i32]>,
    pub(crate) positions: Box<[f32]>,
    /// Byte offset in the shaped (transformed) text of each glyph's cluster, parallel to
    /// `glyphs`; the ellipsis has the text's length, and indicator glyphs carry
    /// [`CLUSTER_INDICATOR_BIT`]. For [`fast_text_hit_test`].
    pub(crate) clusters: Box<[u32]>,
}

impl PositionedParagraphLayout {
    #[inline]
    pub(crate) fn matches_constraints(
        &self,
        clamped_min_w: i32,
        clamped_max_w: i32,
        max_lines: i32,
        is_rtl: bool,
    ) -> Option<i32> {
        if self.max_lines != max_lines || self.is_rtl != is_rtl {
            return None;
        }
        if self.min_width_px == clamped_min_w && self.max_width_px == clamped_max_w {
            return Some(self.width_px);
        }
        if !self.did_wrap && clamped_max_w >= self.natural_width_px {
            let new_w = self.natural_width_px.clamp(clamped_min_w, clamped_max_w);
            if new_w == self.width_px || self.is_left_aligned {
                return Some(new_w);
            }
        }
        if self.max_width_px == clamped_max_w && self.is_left_aligned {
            return Some(paragraph_box_width(
                self.natural_width_px,
                self.did_wrap,
                clamped_min_w,
                clamped_max_w,
            ));
        }
        None
    }
}

#[derive(Clone)]
pub(crate) struct CachedParagraphEntry {
    pub(crate) raw_text: Rc<str>,
    pub(crate) spans_hash: u64,
    pub(crate) spans_len: usize,
    pub(crate) typo_lo: i64,
    pub(crate) typo_hi: i64,
    pub(crate) ls_bits: u32,
    pub(crate) density_bits: u32,
    pub(crate) font_scale_bits: u32,
    /// The text's locale ([`node_locale_id`]; 0 unless font fallback is active).
    pub(crate) locale_id: u32,
    pub(crate) ext_hash: u64,
    pub(crate) requires_fallback: bool,
    pub(crate) shaped: Option<Rc<ShapedParagraph>>,
    pub(crate) primary_layout: Option<Rc<PositionedParagraphLayout>>,
    pub(crate) secondary_layout: Option<Rc<PositionedParagraphLayout>>,
}

impl CachedParagraphEntry {
    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn matches(
        &self,
        raw_text: &str,
        spans_hash: u64,
        spans_len: usize,
        typo_lo: i64,
        typo_hi: i64,
        ls_bits: u32,
        density_bits: u32,
        font_scale_bits: u32,
        locale_id: u32,
        ext_hash: u64,
    ) -> bool {
        self.typo_lo == typo_lo
            && self.locale_id == locale_id
            && self.ext_hash == ext_hash
            && self.typo_hi == typo_hi
            && self.ls_bits == ls_bits
            && self.density_bits == density_bits
            && self.font_scale_bits == font_scale_bits
            && self.spans_len == spans_len
            && self.spans_hash == spans_hash
            && self.raw_text.as_ref() == raw_text
    }

    #[inline]
    pub(crate) fn find_matching_layout(
        &self,
        clamped_min_w: i32,
        clamped_max_w: i32,
        max_lines: i32,
        is_rtl: bool,
    ) -> Option<(Rc<PositionedParagraphLayout>, i32)> {
        if let Some(ref primary) = self.primary_layout {
            if let Some(w) =
                primary.matches_constraints(clamped_min_w, clamped_max_w, max_lines, is_rtl)
            {
                return Some((Rc::clone(primary), w));
            }
        }
        if let Some(ref secondary) = self.secondary_layout {
            if let Some(w) =
                secondary.matches_constraints(clamped_min_w, clamped_max_w, max_lines, is_rtl)
            {
                return Some((Rc::clone(secondary), w));
            }
        }
        None
    }

    #[inline]
    pub(crate) fn record_layout(&mut self, layout: Rc<PositionedParagraphLayout>) {
        if self.primary_layout.is_none() {
            self.primary_layout = Some(layout);
        } else {
            self.secondary_layout = Some(layout);
        }
    }
}

/// Thread-local display metrics published by the Android host before running a layout solve
/// when `PerfFlags.fastText` is enabled and ambient text styling uses default values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FastTextSolveContext {
    pub viewport_key: i64,
    pub density_bits: u32,
    pub font_scale_bits: u32,
    /// `PerfFlags.androidNativeTextParity`: text measured with this context gets
    /// [`TYPO_FLAG_ANDROID_NATIVE_TEXT_PARITY`], as the Compose path's `FastTextMeasurePolicy`
    /// gives it (`FastText.kt`).
    pub native_text_parity: bool,
}

#[derive(Clone)]
pub(crate) struct CachedNodeTextLayout {
    pub(crate) tree_generation: u32,
    pub(crate) tree_revision: u64,
    pub(crate) node_edit_stamp: u64,
    pub(crate) coalesced_rev: u64,
    pub(crate) typo_lo: i64,
    pub(crate) typo_hi: i64,
    pub(crate) base_fg_argb: i32,
    pub(crate) max_lines: i32,
    pub(crate) letter_spacing_bits: u32,
    pub(crate) min_width_px: i32,
    pub(crate) max_width_px: i32,
    pub(crate) density_bits: u32,
    pub(crate) font_scale_bits: u32,
    pub(crate) is_rtl: bool,
    pub(crate) has_auto_size: bool,
    pub(crate) width_px: i32,
    pub(crate) para_hash: u64,
    pub(crate) shaped: Rc<ShapedParagraph>,
    pub(crate) layout: Rc<PositionedParagraphLayout>,
}

pub(crate) struct ThreadLocalFastTextState {
    pub(crate) run_cache_cur: HashMap<u64, CachedShapedRunEntry>,
    pub(crate) run_cache_prev: HashMap<u64, CachedShapedRunEntry>,
    pub(crate) word_cache_cur: HashMap<u64, CachedWordEntry>,
    pub(crate) word_cache_prev: HashMap<u64, CachedWordEntry>,
    pub(crate) paragraph_cache_cur: HashMap<u64, CachedParagraphEntry>,
    pub(crate) paragraph_cache_prev: HashMap<u64, CachedParagraphEntry>,
    pub(crate) ellipsis_cache: HashMap<u64, EllipsisShape>,
    pub(crate) node_cache: HashMap<(i64, i64), CachedNodeTextLayout>,
    pub(crate) node_cache_prev: HashMap<(i64, i64), CachedNodeTextLayout>,
    pub(crate) scratch_ubuf: Option<UnicodeBuffer>,
    pub(crate) solve_ctx: Option<FastTextSolveContext>,
}

impl ThreadLocalFastTextState {
    pub(crate) fn new() -> Self {
        Self {
            run_cache_cur: HashMap::with_capacity(SHAPED_RUN_CACHE_CAP),
            run_cache_prev: HashMap::new(),
            word_cache_cur: HashMap::with_capacity(WORD_SHAPE_CACHE_CAP),
            word_cache_prev: HashMap::new(),
            paragraph_cache_cur: HashMap::with_capacity(PARAGRAPH_CACHE_CAP),
            paragraph_cache_prev: HashMap::new(),
            ellipsis_cache: HashMap::new(),
            node_cache: HashMap::with_capacity(NODE_LAYOUT_CACHE_CAP),
            node_cache_prev: HashMap::new(),
            scratch_ubuf: Some(UnicodeBuffer::new()),
            solve_ctx: None,
        }
    }

    #[inline]
    pub(crate) fn get_shaped_run(
        &mut self,
        hash: u64,
        text: &str,
        style: &StyleSliceKey,
    ) -> Option<Rc<[ShapedGlyph]>> {
        if let Some(hit) = self.run_cache_cur.get(&hash) {
            if hit.style == *style && hit.text.as_ref() == text {
                return Some(Rc::clone(&hit.glyphs));
            }
        }
        if let Some(hit) = self.run_cache_prev.get(&hash) {
            if hit.style == *style && hit.text.as_ref() == text {
                let entry = hit.clone();
                let glyphs = Rc::clone(&entry.glyphs);
                self.insert_shaped_run(hash, entry);
                return Some(glyphs);
            }
        }
        None
    }

    #[inline]
    pub(crate) fn insert_shaped_run(&mut self, hash: u64, val: CachedShapedRunEntry) {
        if self.run_cache_cur.len() >= SHAPED_RUN_CACHE_CAP {
            self.run_cache_prev = std::mem::replace(
                &mut self.run_cache_cur,
                HashMap::with_capacity(SHAPED_RUN_CACHE_CAP),
            );
        }
        self.run_cache_cur.insert(hash, val);
    }

    #[inline]
    pub(crate) fn get_word(
        &mut self,
        hash: u64,
        word: &str,
        font_id: i32,
        size_q8: u32,
        ctx_tag: u32,
    ) -> Option<Rc<[CachedWordGlyph]>> {
        if let Some(hit) = self.word_cache_cur.get(&hash) {
            if hit.font_id == font_id
                && hit.size_q8 == size_q8
                && hit.ctx_tag == ctx_tag
                && hit.word.as_ref() == word
            {
                return Some(Rc::clone(&hit.glyphs));
            }
        }
        if let Some(hit) = self.word_cache_prev.get(&hash) {
            if hit.font_id == font_id
                && hit.size_q8 == size_q8
                && hit.ctx_tag == ctx_tag
                && hit.word.as_ref() == word
            {
                let entry = hit.clone();
                let glyphs = Rc::clone(&entry.glyphs);
                self.insert_word(hash, entry);
                return Some(glyphs);
            }
        }
        None
    }

    #[inline]
    pub(crate) fn insert_word(&mut self, hash: u64, val: CachedWordEntry) {
        if self.word_cache_cur.len() >= WORD_SHAPE_CACHE_CAP {
            self.word_cache_prev = std::mem::replace(
                &mut self.word_cache_cur,
                HashMap::with_capacity(WORD_SHAPE_CACHE_CAP),
            );
        }
        self.word_cache_cur.insert(hash, val);
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn get_paragraph(
        &mut self,
        hash: u64,
        raw_text: &str,
        spans_hash: u64,
        spans_len: usize,
        typo_lo: i64,
        typo_hi: i64,
        ls_bits: u32,
        density_bits: u32,
        font_scale_bits: u32,
        locale_id: u32,
        ext_hash: u64,
    ) -> Option<&mut CachedParagraphEntry> {
        if self.paragraph_cache_cur.get(&hash).is_some_and(|e| {
            e.matches(
                raw_text,
                spans_hash,
                spans_len,
                typo_lo,
                typo_hi,
                ls_bits,
                density_bits,
                font_scale_bits,
                locale_id,
                ext_hash,
            )
        }) {
            return self.paragraph_cache_cur.get_mut(&hash);
        }
        if let Some(prev_hit) = self
            .paragraph_cache_prev
            .get(&hash)
            .filter(|e| {
                e.matches(
                    raw_text,
                    spans_hash,
                    spans_len,
                    typo_lo,
                    typo_hi,
                    ls_bits,
                    density_bits,
                    font_scale_bits,
                    locale_id,
                    ext_hash,
                )
            })
            .cloned()
        {
            self.insert_paragraph(hash, prev_hit);
            return self.paragraph_cache_cur.get_mut(&hash);
        }
        None
    }

    #[inline]
    pub(crate) fn insert_paragraph(&mut self, hash: u64, val: CachedParagraphEntry) {
        if self.paragraph_cache_cur.len() >= PARAGRAPH_CACHE_CAP {
            self.paragraph_cache_prev = std::mem::replace(
                &mut self.paragraph_cache_cur,
                HashMap::with_capacity(PARAGRAPH_CACHE_CAP),
            );
        }
        self.paragraph_cache_cur.insert(hash, val);
    }

    /// The node layout cached for `key`, in either generation.
    #[inline]
    pub(crate) fn node_entry(&self, key: &(i64, i64)) -> Option<&CachedNodeTextLayout> {
        self.node_cache.get(key).or_else(|| self.node_cache_prev.get(key))
    }

    /// The node layout cached for `key`, moved into the current generation when it was in the
    /// previous one.
    #[inline]
    pub(crate) fn node_entry_mut(&mut self, key: &(i64, i64)) -> Option<&mut CachedNodeTextLayout> {
        if !self.node_cache.contains_key(key) {
            let entry = self.node_cache_prev.remove(key)?;
            self.insert_node(*key, entry);
        }
        self.node_cache.get_mut(key)
    }

    #[inline]
    pub(crate) fn insert_node(&mut self, key: (i64, i64), val: CachedNodeTextLayout) {
        if self.node_cache.len() >= NODE_LAYOUT_CACHE_CAP {
            self.node_cache_prev = std::mem::replace(
                &mut self.node_cache,
                HashMap::with_capacity(NODE_LAYOUT_CACHE_CAP),
            );
        }
        self.node_cache.insert(key, val);
    }
}

thread_local! {
    pub(crate) static TL_STATE: RefCell<ThreadLocalFastTextState> = RefCell::new(ThreadLocalFastTextState::new());
}

/// Sets or clears the thread-local [`FastTextSolveContext`] for `viewport_key`.
pub fn set_solve_context(viewport_key: i64, density: f32, font_scale: f32, enabled: bool) {
    TL_STATE.with(|cell| {
        if let Ok(mut st) = cell.try_borrow_mut() {
            if enabled && viewport_key != 0 && density > 0.0 && font_scale > 0.0 {
                st.solve_ctx = Some(FastTextSolveContext {
                    viewport_key,
                    density_bits: density.to_bits(),
                    font_scale_bits: font_scale.to_bits(),
                    native_text_parity: false,
                });
            } else {
                st.solve_ctx = None;
            }
        }
    });
}

/// Returns the active [`FastTextSolveContext`] if it matches `viewport_key`.
pub fn solve_context(viewport_key: i64) -> Option<FastTextSolveContext> {
    TL_STATE.with(|cell| {
        let st = cell.try_borrow().ok()?;
        st.solve_ctx.filter(|ctx| ctx.viewport_key == viewport_key)
    })
}

/// Bit 62 of `typo_hi`: when set, unstyled text uses Android's native font metrics
/// (`includeFontPadding = true`, no default `1.4em` line-height override) instead of Aether's
/// CSS-par `1.4em` line-height and `includeFontPadding = false`.
pub const TYPO_FLAG_ANDROID_NATIVE_TEXT_PARITY: u64 = 1 << 62;

/// `typo_hi` with [`TYPO_FLAG_ANDROID_NATIVE_TEXT_PARITY`] set when `on`, cleared otherwise, as
/// Kotlin's `FastText` packs it from `PerfFlags.androidNativeTextParity`. The tree's
/// typography never carries the flag: it is the host's, not the node's.
#[inline]
pub fn with_native_text_parity(typo_hi: i64, on: bool) -> i64 {
    let flag = TYPO_FLAG_ANDROID_NATIVE_TEXT_PARITY as i64;
    if on {
        typo_hi | flag
    } else {
        typo_hi & !flag
    }
}

/// Normalizes `(typo_lo, typo_hi)` into canonical layout-relevant words so that raw `UpbNodeTree`
/// typography (used by the Rust flex solver) and Kotlin's `packResolvedTypoLo`/`packResolvedTypoHi`
/// (used when `RenderTextNode` resolves theme colors or fallback styles) produce identical cache
/// keys. Color fields are stripped from the normalized key because they do not affect glyph shaping
/// or line breaking.
#[inline]
pub fn normalize_layout_typo(typo_lo: i64, typo_hi: i64) -> (i64, i64) {
    let u_lo = typo_lo as u64;
    let u_hi = typo_hi as u64;
    let native_parity = (u_hi & TYPO_FLAG_ANDROID_NATIVE_TEXT_PARITY) != 0;

    let fs_kind_raw = (u_hi >> TYPO_HI_FONT_SIZE_KIND_SHIFT) & TYPO_HI_FONT_SIZE_KIND_MASK;
    let fs_raw_bits = u_lo as u32;
    let fs_val = f32::from_bits(fs_raw_bits);
    let (fs_kind, fs_bits): (u64, u32) = match fs_kind_raw {
        1 | 2 if fs_val > 0.0 && fs_val.is_finite() => (fs_kind_raw, fs_raw_bits),
        _ => (0, 0),
    };

    let lh_kind_raw = (u_hi >> TYPO_HI_LINE_HEIGHT_KIND_SHIFT) & TYPO_HI_LINE_HEIGHT_KIND_MASK;
    let lh_raw_bits = u_hi as u32;
    let lh_val = f32::from_bits(lh_raw_bits);
    let (lh_kind, lh_bits): (u64, u32) = match lh_kind_raw {
        1 | 2 if lh_val > 0.0 && lh_val.is_finite() => (lh_kind_raw, lh_raw_bits),
        _ if native_parity => (0, 0),
        _ => (2, 1.4f32.to_bits()),
    };

    let fw_raw = ((u_hi >> TYPO_HI_FONT_WEIGHT_SHIFT) & TYPO_HI_FONT_WEIGHT_MASK) as u16;
    let fw = (if fw_raw == 0 { 400 } else { fw_raw.clamp(100, 900) }) as u64;

    let fs_raw = (u_hi >> TYPO_HI_FONT_STYLE_SHIFT) & TYPO_HI_FONT_STYLE_MASK;
    let fs = if fs_raw == 2 { 2u64 } else { 1u64 };

    let ff_raw = (u_hi >> TYPO_HI_FONT_FAMILY_SHIFT) & TYPO_HI_FONT_FAMILY_MASK;
    let ff = if (2..=4).contains(&ff_raw) { ff_raw } else { 1u64 };

    let td_raw = (u_hi >> TYPO_HI_TEXT_DECORATION_SHIFT) & TYPO_HI_TEXT_DECORATION_MASK;
    let td = if td_raw <= 3 { td_raw } else { 0u64 };

    let ta_raw = (u_hi >> TYPO_HI_TEXT_ALIGN_SHIFT) & TYPO_HI_TEXT_ALIGN_MASK;
    let ta = if (2..=6).contains(&ta_raw) { ta_raw } else { 1u64 };

    let tt_raw = (u_hi >> TYPO_HI_TEXT_TRANSFORM_SHIFT) & TYPO_HI_TEXT_TRANSFORM_MASK;
    let tt = if tt_raw <= 3 { tt_raw } else { 0u64 };

    let spans_flag = u_hi & TYPO_FLAG_HAS_SPANS_OR_COALESCED_TEXT;
    let parity_flag = u_hi & TYPO_FLAG_ANDROID_NATIVE_TEXT_PARITY;

    let norm_lo = (fs_bits as u64) as i64;
    let norm_hi = ((lh_bits as u64)
        | (fw << TYPO_HI_FONT_WEIGHT_SHIFT)
        | (fs_kind << TYPO_HI_FONT_SIZE_KIND_SHIFT)
        | (lh_kind << TYPO_HI_LINE_HEIGHT_KIND_SHIFT)
        | (fs << TYPO_HI_FONT_STYLE_SHIFT)
        | (ff << TYPO_HI_FONT_FAMILY_SHIFT)
        | (td << TYPO_HI_TEXT_DECORATION_SHIFT)
        | (ta << TYPO_HI_TEXT_ALIGN_SHIFT)
        | (tt << TYPO_HI_TEXT_TRANSFORM_SHIFT)
        | spans_flag
        | parity_flag) as i64;
    (norm_lo, norm_hi)
}
