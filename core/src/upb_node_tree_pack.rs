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

//! Packed node flags, edge dimension kinds, and inline rich-text span coalescing.

use super::*;

// --- Packed character-range styled text span flags ---
pub const PACKED_TEXT_SPAN_FLAG_BOLD: u32 = 1 << 0;
pub const PACKED_TEXT_SPAN_FLAG_ITALIC: u32 = 1 << 1;
pub const PACKED_TEXT_SPAN_FLAG_UNDERLINE: u32 = 1 << 2;
pub const PACKED_TEXT_SPAN_FLAG_STRIKETHROUGH: u32 = 1 << 3;
pub const PACKED_TEXT_SPAN_FLAG_MONOSPACE: u32 = 1 << 4;
pub const PACKED_TEXT_SPAN_FLAG_SMALL: u32 = 1 << 5;
pub const PACKED_TEXT_SPAN_FLAG_SUB: u32 = 1 << 6;
pub const PACKED_TEXT_SPAN_FLAG_SUP: u32 = 1 << 7;
pub const PACKED_TEXT_SPAN_FLAG_CODE_PILL: u32 = 1 << 8;
pub const PACKED_TEXT_SPAN_FLAG_MARK_PILL: u32 = 1 << 9;
pub const PACKED_TEXT_SPAN_FLAG_LINK: u32 = 1 << 10;
/// Bits 11-13: the run's `TextDecorationStyle` (`0` = solid) for its underline / strikethrough.
pub const PACKED_TEXT_SPAN_DECORATION_STYLE_SHIFT: u32 = 11;
pub const PACKED_TEXT_SPAN_DECORATION_STYLE_MASK: u32 = 0x7;
/// The run is an `InlineAttachment` over one U+FFFC.
pub const PACKED_TEXT_SPAN_FLAG_ATTACHMENT: u32 = 1 << 14;
/// The run has `actions` (fetch them by `run_ref`).
pub const PACKED_TEXT_SPAN_FLAG_HAS_ACTIONS: u32 = 1 << 15;
/// The run has a `background_radius` (fetch it by `run_ref`).
pub const PACKED_TEXT_SPAN_FLAG_ROUNDED_BG: u32 = 1 << 16;
/// The run has `font_variations` (fetch them by `run_ref`).
pub const PACKED_TEXT_SPAN_FLAG_HAS_VARIATIONS: u32 = 1 << 17;
/// The run's `font_variations` include an axis other than `wght`, `ital` and `slnt`, which
/// FastText cannot map onto its face (weight / italic, folded into the span's
/// `font_weight` and [`PACKED_TEXT_SPAN_FLAG_ITALIC`] at packing time).
pub const PACKED_TEXT_SPAN_FLAG_AXES_BEYOND_FACE: u32 = 1 << 18;
/// The run has a `letter_spacing` (fetch it by `run_ref`). FastText does not track per span.
pub const PACKED_TEXT_SPAN_FLAG_HAS_LETTER_SPACING: u32 = 1 << 19;
/// The run has a `font_family` (fetch it by `run_ref`). FastText does not switch faces per span.
pub const PACKED_TEXT_SPAN_FLAG_HAS_FONT_FAMILY: u32 = 1 << 30;
/// Bits 20-29: the run's `background_radius` in quarter dp (clamped to 255.75 dp), set with
/// [`PACKED_TEXT_SPAN_FLAG_ROUNDED_BG`], so FastText draws the rounded background without the run.
pub const PACKED_TEXT_SPAN_RADIUS_SHIFT: u32 = 20;
pub const PACKED_TEXT_SPAN_RADIUS_MASK: u32 = 0x3FF;

/// `run_ref` of a span that is not a `styled_runs` entry (a coalesced inline child).
pub const PACKED_TEXT_SPAN_RUN_REF_NONE: u32 = 0xFFFF_FFFF;
/// `run_ref` bit marking an index into `truncation_indicator.styled_runs` rather than
/// `styled_runs`. Such refs come from FastText hit testing; node spans never carry it.
pub const PACKED_TEXT_SPAN_RUN_REF_INDICATOR: u32 = 0x8000_0000;

/// 32-bit words per [`AetherPackedTextSpan`]. Clients assert they agree
/// (`PACKED_TEXT_SPAN_INTS`).
pub const PACKED_TEXT_SPAN_WORDS: usize = 8;

/// Packed character-range styled text span (32 bytes = 8 × 32-bit words).
///
/// Crosses C-ABI as a contiguous `#[repr(C)]` slice and JNI as a flat `jintArray`
/// (`8 * span_count` ints) so mobile renderers can build `AnnotatedString` (Android)
/// or `AttributedString` / concatenated `Text` (iOS) in a single bulk read.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AetherPackedTextSpan {
    pub start_utf16: i32,
    pub end_utf16: i32,
    /// `0` when unset, otherwise `0xAARRGGBB`.
    pub fg_argb: u32,
    /// `0` when unset, otherwise `0xAARRGGBB`.
    pub bg_argb: u32,
    /// `0` when unset, otherwise `f32::to_bits(sp)` (where `1.0 rem` = `16.0 sp`).
    pub font_size_bits: u32,
    /// `0` when unset, otherwise CSS weight (`100..=900`).
    pub font_weight: i32,
    pub style_flags: u32,
    /// Index of the source run in the node's `styled_runs`, so clients read the run's other
    /// fields (attachment, actions, radius, variations) through the generated accessors;
    /// [`PACKED_TEXT_SPAN_RUN_REF_NONE`] for a coalesced child.
    pub run_ref: u32,
}

const _: () = assert!(
    std::mem::size_of::<AetherPackedTextSpan>() == PACKED_TEXT_SPAN_WORDS * 4,
    "AetherPackedTextSpan must stay PACKED_TEXT_SPAN_WORDS words"
);

#[derive(Clone, Debug, Default)]
pub(crate) struct SlotTextExtras {
    /// Non-empty when a `NODE_TYPE_TEXT` node has `styled_runs` or coalesced inline `TEXT`
    /// children.
    pub(crate) spans: Arc<[AetherPackedTextSpan]>,
    /// Populated when a `NODE_TYPE_TEXT` node had its `NODE_TYPE_TEXT` children coalesced into a
    /// single string at runtime (because `node.text_value()` in the UPB arena is empty).
    pub(crate) coalesced_text: Option<Arc<str>>,
    /// Process-unique stamp of `coalesced_text` (`0` when `None`), minted every time the string
    /// is rebuilt. Renderers that cache the string by node handle compare this in one
    /// `@CriticalNative` call instead of relying on the parent being reported as changed.
    pub(crate) coalesced_rev: u64,
}

/// Source of [`SlotTextExtras::coalesced_rev`]. Global (not per tree) so a stamp never repeats
/// across trees, generations, or copy-on-write edits.
pub(crate) static NEXT_COALESCED_TEXT_REV: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(1);

impl UpbNodeTree {
    /// Recomputes `SlotTextExtras` (`spans` and `coalesced_text`) for `slots[index]`.
    ///
    /// Populates `slot_text_extras[index]` in two cases on a `NODE_TYPE_TEXT` slot (or a
    /// `NODE_TYPE_BOX` with `SemanticTag::Li`):
    /// 1. `node.styled_runs()` is non-empty (compile-time folded inline runs);
    /// 2. `node.text_value()` is empty and `slot.child_count > 0` where all live children are
    ///    inline `NODE_TYPE_TEXT` nodes and the parent or at least one child carries
    ///    inline/paragraph semantics or styling (runtime coalescing of dynamic or markdown inline
    ///    runs).
    ///
    /// Returns `true` if `slot_text_extras[index]` was or is now `Some`.
    pub(crate) fn refresh_slot_text_extras(&mut self, index: usize) -> bool {
        let had_extras = self.slot_text_extras.get(index).and_then(|e| e.as_ref()).is_some();
        self.slots[index].typo_hi &= !TYPO_FLAG_HAS_SPANS_OR_COALESCED_TEXT;
        let slot = self.slots[index];
        if slot.raw.is_null() {
            if had_extras {
                if let Some(entry) = self.slot_text_extras.get_mut(index) {
                    *entry = None;
                }
            }
            return had_extras;
        }
        // SAFETY: `slot` is live and backed by an arena held by `self`.
        let node = unsafe { node_view(slot.raw) };
        let is_text = node.r#type() == layout_proto::NodeType::Text;
        let is_li_box = node.r#type() == layout_proto::NodeType::Box
            && node.semantic_tag() == layout_proto::SemanticTag::Li;
        if !is_text && !is_li_box {
            if had_extras {
                if let Some(entry) = self.slot_text_extras.get_mut(index) {
                    *entry = None;
                }
            }
            return had_extras;
        }
        let is_standalone_bdo = node.semantic_tag() == layout_proto::SemanticTag::Bdo
            && !node.text_value().is_empty()
            && self.children_len(index) == 0;
        if node.styled_runs().is_empty()
            && !is_standalone_bdo
            && (self.children_len(index) == 0 || !node.text_value().is_empty())
        {
            // Case 3: a plain text whose value the web renders differently: whitespace it
            // collapses (runs of spaces, tabs and newlines under `white-space: normal` /
            // `nowrap`; spaces and tabs only under `pre-line`), or `word-break: break-all` /
            // `keep-all`. The clients draw `coalesced_text` instead of the raw value.
            if is_text {
                if let Some(collapsed) = self.rendered_text_value(index, node) {
                    self.slots[index].render_flags = (self.slots[index].render_flags
                        | RENDER_FLAG_TEXT_HAS_EXTRAS)
                        & !RENDER_FLAG_IS_PLAIN_STATIC_TEXT;
                    self.slots[index].typo_hi |= TYPO_FLAG_HAS_SPANS_OR_COALESCED_TEXT;
                    self.slot_text_extras[index] = Some(SlotTextExtras {
                        spans: Vec::new().into(),
                        coalesced_text: Some(collapsed.into()),
                        coalesced_rev: NEXT_COALESCED_TEXT_REV
                            .fetch_add(1, std::sync::atomic::Ordering::Relaxed),
                    });
                    return true;
                }
            }
            if had_extras {
                self.slot_text_extras[index] = None;
            }
            return had_extras;
        }

        // Case 0: Standalone `<bdo dir="ltr|rtl">` leaf `NODE_TYPE_TEXT`: wrap in LRO/RLO..PDF
        // (`\u{202D}` / `\u{202E}` .. `\u{202C}`) so native mobile text engines apply character-
        // order override rather than paragraph embedding.
        if is_standalone_bdo && node.styled_runs().is_empty() {
            let text_str = node.text_value().to_str().unwrap_or("");
            let override_prefix = match self.style_at(index).unwrap_or_default().layout_direction()
            {
                layout_proto::LayoutDirection::Ltr => Some('\u{202D}'),
                layout_proto::LayoutDirection::Rtl => Some('\u{202E}'),
                _ => None,
            };
            if let Some(prefix) = override_prefix {
                let mut wrapped = String::with_capacity(text_str.len() + 6);
                wrapped.push(prefix);
                wrapped.push_str(text_str);
                wrapped.push('\u{202C}');
                self.slots[index].render_flags = (self.slots[index].render_flags
                    | RENDER_FLAG_TEXT_HAS_EXTRAS)
                    & !RENDER_FLAG_IS_PLAIN_STATIC_TEXT;
                self.slots[index].typo_hi |= TYPO_FLAG_HAS_SPANS_OR_COALESCED_TEXT;
                self.slot_text_extras[index] = Some(SlotTextExtras {
                    spans: Vec::new().into(),
                    coalesced_text: Some(wrapped.into()),
                    coalesced_rev: NEXT_COALESCED_TEXT_REV
                        .fetch_add(1, std::sync::atomic::Ordering::Relaxed),
                });
                return true;
            }
            if had_extras {
                self.slot_text_extras[index] = None;
            }
            return had_extras;
        }

        // Case 1: Compile-time `styled_runs` on `node` (UTF-16 code unit offsets).
        if !node.styled_runs().is_empty() {
            let text_str = node.text_value().to_str().unwrap_or("");
            let utf16_units: Option<Vec<u16>> =
                (!text_str.is_ascii()).then(|| text_str.encode_utf16().collect());
            let total_utf16 = match &utf16_units {
                Some(units) => units.len() as i32,
                None => text_str.len() as i32,
            };
            let mut spans = Vec::with_capacity(node.styled_runs().len());
            for (run_ref, run) in node.styled_runs().iter().enumerate() {
                let raw_start = run.start_index();
                let raw_end = if run.length() > 0 {
                    raw_start.saturating_add(run.length())
                } else {
                    total_utf16
                };
                let mut start_utf16 = raw_start.clamp(0, total_utf16);
                let mut end_utf16 = raw_end.clamp(start_utf16, total_utf16);
                if let Some(ref units) = utf16_units {
                    if start_utf16 > 0
                        && (start_utf16 as usize) < units.len()
                        && (0xDC00..=0xDFFF).contains(&units[start_utf16 as usize])
                    {
                        start_utf16 -= 1;
                    }
                    if end_utf16 > start_utf16
                        && (end_utf16 as usize) < units.len()
                        && (0xDC00..=0xDFFF).contains(&units[end_utf16 as usize])
                    {
                        end_utf16 += 1;
                    }
                }
                if start_utf16 >= end_utf16 {
                    continue;
                }
                if let Some(span) =
                    pack_styled_run_view(run, run_ref as u32, start_utf16, end_utf16)
                {
                    spans.push(span);
                }
            }
            if !spans.is_empty() {
                self.slots[index].render_flags = (self.slots[index].render_flags
                    | RENDER_FLAG_TEXT_HAS_EXTRAS)
                    & !RENDER_FLAG_IS_PLAIN_STATIC_TEXT;
                self.slots[index].typo_hi |= TYPO_FLAG_HAS_SPANS_OR_COALESCED_TEXT;
                self.slot_text_extras[index] = Some(SlotTextExtras {
                    spans: spans.into(),
                    coalesced_text: None,
                    coalesced_rev: 0,
                });
                return true;
            }
        }

        // Case 2: Runtime coalescing of inline `NODE_TYPE_TEXT` children (and nested inline
        // `NODE_TYPE_TEXT` descendants such as `<a><code>...</code></a>` or
        // `<sup><a>...</a></sup>`) under a `NODE_TYPE_TEXT` parent whose own `text_value`
        // is empty.
        if node.text_value().is_empty() && self.children_len(index) > 0 {
            let parent_has_sem = is_text && i32::from(node.semantic_tag()) != 0;
            let multi_inline_li = is_li_box && self.children_len(index) > 1;
            let mut any_child_styled = false;
            let mut child_reactive_flags: u64 = 0;
            let all_inline_text = self.can_coalesce_inline_text_subtree(
                index,
                &mut any_child_styled,
                &mut child_reactive_flags,
            );
            if all_inline_text && (parent_has_sem || multi_inline_li || any_child_styled) {
                let mut coalesced = String::new();
                let mut spans = Vec::new();
                let mut utf16_cursor: i32 = 0;
                self.collect_coalesced_inline_text(
                    index,
                    None,
                    &mut coalesced,
                    &mut spans,
                    &mut utf16_cursor,
                );
                self.slots[index].render_flags = (self.slots[index].render_flags
                    | RENDER_FLAG_TEXT_HAS_EXTRAS
                    | child_reactive_flags)
                    & !RENDER_FLAG_IS_PLAIN_STATIC_TEXT;
                self.slots[index].typo_hi |= TYPO_FLAG_HAS_SPANS_OR_COALESCED_TEXT;
                self.slot_text_extras[index] = Some(SlotTextExtras {
                    spans: spans.into(),
                    coalesced_text: Some(coalesced.into()),
                    coalesced_rev: NEXT_COALESCED_TEXT_REV
                        .fetch_add(1, std::sync::atomic::Ordering::Relaxed),
                });
                return true;
            }
        }

        self.slot_text_extras[index] = None;
        had_extras
    }

    /// Packed spans of `handle`'s `truncation_indicator.styled_runs` over the indicator text,
    /// each tagged `PACKED_TEXT_SPAN_RUN_REF_INDICATOR | i`: the same [`pack_styled_run_view`]
    /// FastText draws the indicator with, so the platform text paths (Compose / SwiftUI) fold a
    /// run's linked `style`, `semantic_tag` and `link_url` exactly as FastText does. Empty when
    /// the node has no indicator runs. Built on demand: only nodes that truncate and fall back to
    /// platform text ask for it.
    pub fn indicator_text_spans(&self, handle: NodeHandle) -> Vec<AetherPackedTextSpan> {
        let Some(node) = self.node(handle) else {
            return Vec::new();
        };
        if !node.has_truncation_indicator() {
            return Vec::new();
        }
        let ind = node.truncation_indicator();
        let text = ind.text().to_str().unwrap_or("");
        let total_utf16 =
            if text.is_ascii() { text.len() as i32 } else { text.encode_utf16().count() as i32 };
        let mut spans = Vec::with_capacity(ind.styled_runs().len());
        for (i, run) in ind.styled_runs().iter().enumerate() {
            let start_utf16 = run.start_index().clamp(0, total_utf16);
            let len = if run.length() > 0 { run.length() } else { total_utf16 - start_utf16 };
            let end_utf16 = start_utf16.saturating_add(len).clamp(start_utf16, total_utf16);
            if start_utf16 >= end_utf16 {
                continue;
            }
            if let Some(span) = pack_styled_run_view(
                run,
                PACKED_TEXT_SPAN_RUN_REF_INDICATOR | (i as u32),
                start_utf16,
                end_utf16,
            ) {
                spans.push(span);
            }
        }
        spans
    }

    /// `node`'s `text_value` as the web renders it (whitespace collapsed by
    /// [`Self::collapsed_text_value`], then [`word_break_text`]), or `None` when that changes
    /// nothing.
    pub(crate) fn rendered_text_value(&self, index: usize, node: UINodeView<'_>) -> Option<String> {
        let collapsed = self.collapsed_text_value(index, node);
        let word_break = self
            .style_at(index)
            .filter(|ls| ls.has_text_style())
            .map_or(layout_proto::CssWordBreak::Unspecified, |ls| ls.text_style().word_break());
        let base = match collapsed.as_deref() {
            Some(c) => c,
            None => node.text_value().to_str().ok()?,
        };
        word_break_text(base, word_break).or(collapsed)
    }

    /// `node`'s `text_value` with its whitespace collapsed as the web renders it, or `None` when
    /// that changes nothing. Its resolved `white-space` decides: `normal` / `nowrap` (or unset)
    /// collapse every run of spaces, tabs and newlines to one space; `pre-line` collapses spaces
    /// and tabs but keeps newlines; `pre`, `pre-wrap` and `break-spaces` keep everything, as does a
    /// text in (or itself) a `<pre>`, whose browser style is `white-space: pre`. A text that is
    /// not inside another text (an inline run) also loses leading and trailing collapsible
    /// whitespace, which a browser drops at the start and end of a line.
    pub(crate) fn collapsed_text_value(
        &self,
        index: usize,
        node: UINodeView<'_>,
    ) -> Option<String> {
        use layout_proto::CssWhiteSpace;
        let text = node.text_value().to_str().ok()?;
        let has_collapsible = text.contains(['\n', '\t', '\r'])
            || text.contains("  ")
            || text.starts_with(' ')
            || text.ends_with(' ');
        if !has_collapsible {
            return None;
        }
        let white_space = self
            .style_at(index)
            .filter(|ls| ls.has_text_style())
            .map_or(CssWhiteSpace::Unspecified, |ls| ls.text_style().white_space());
        let keep_newlines = match white_space {
            CssWhiteSpace::Unspecified | CssWhiteSpace::Normal | CssWhiteSpace::Nowrap => false,
            CssWhiteSpace::PreLine => true,
            _ => return None,
        };
        let mut at = index as i32;
        while at >= 0 {
            let slot = self.slots[at as usize];
            if !slot.raw.is_null() {
                // SAFETY: a live slot's node is backed by an arena this tree holds.
                if unsafe { node_view(slot.raw) }.semantic_tag() == layout_proto::SemanticTag::Pre {
                    return None;
                }
            }
            at = slot.parent;
        }
        let parent = self.slots[index].parent;
        let inline_run = parent >= 0 && {
            let p = self.slots[parent as usize];
            // SAFETY: as above.
            !p.raw.is_null() && unsafe { node_view(p.raw) }.r#type() == layout_proto::NodeType::Text
        };
        let mut out = String::with_capacity(text.len());
        let mut pending_space = false;
        for ch in text.chars() {
            if ch == '\n' && keep_newlines {
                // Spaces around a preserved newline collapse away.
                pending_space = false;
                out.push('\n');
                continue;
            }
            if matches!(ch, ' ' | '\t' | '\n' | '\r') {
                if !(keep_newlines && out.ends_with('\n')) {
                    pending_space = true;
                }
                continue;
            }
            if pending_space && (inline_run || !out.is_empty()) {
                out.push(' ');
            }
            pending_space = false;
            out.push(ch);
        }
        if pending_space && inline_run {
            out.push(' ');
        }
        (out != text).then_some(out)
    }

    pub(crate) fn can_coalesce_inline_text_subtree(
        &self,
        slot_idx: usize,
        any_styled: &mut bool,
        reactive_flags: &mut u64,
    ) -> bool {
        for child_idx in self.child_slots(slot_idx) {
            let child_slot = self.slots[child_idx];
            if child_slot.raw.is_null() {
                continue;
            }
            let child_node = unsafe { node_view(child_slot.raw) };
            if child_node.r#type() != layout_proto::NodeType::Text
                || child_node.semantic_tag() == layout_proto::SemanticTag::P
                || (child_slot.render_flags
                    & (RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT | RENDER_FLAG_HAS_SIZE_CONSTRAINTS))
                    != 0
            {
                return false;
            }
            if child_node.text_value().is_empty()
                && child_node.state_bindings().iter().any(|b| {
                    aether_style_kv::effective_binding_field(b)
                        == Some(layout_proto::BindingField::Value)
                })
            {
                return false;
            }
            if i32::from(child_node.semantic_tag()) != 0
                || self.style_at(child_idx).is_some()
                || !child_node.class_selectors().is_empty()
                || !child_node.url().is_empty()
                || !child_node.actions().is_empty()
            {
                *any_styled = true;
            }
            *reactive_flags |= child_slot.render_flags
                & (RENDER_FLAG_HAS_REACTIVE_BINDINGS
                    | RENDER_FLAG_MAY_READ_LOCAL_STORE
                    | RENDER_FLAG_NEEDS_DEPENDENCY_SCOPE
                    | RENDER_FLAG_MAY_BE_INVALIDATED);
            if self.children_len(child_idx) > 0
                && !self.can_coalesce_inline_text_subtree(child_idx, any_styled, reactive_flags)
            {
                return false;
            }
        }
        true
    }

    pub(crate) fn collect_coalesced_inline_text(
        &self,
        slot_idx: usize,
        inherited_span: Option<AetherPackedTextSpan>,
        coalesced: &mut String,
        spans: &mut Vec<AetherPackedTextSpan>,
        utf16_cursor: &mut i32,
    ) {
        for child_idx in self.child_slots(slot_idx) {
            let child_slot = self.slots[child_idx];
            if child_slot.raw.is_null() {
                continue;
            }
            let child_node = unsafe { node_view(child_slot.raw) };
            // The parent draws the merged string, so nothing asks a hidden child itself.
            if child_node.hidden()
                || self.style_at(child_idx).is_some_and(aether_render_flags::is_display_none)
            {
                continue;
            }
            if child_node.semantic_tag() == layout_proto::SemanticTag::Br
                && child_node.text_value().is_empty()
                && self.children_len(child_idx) == 0
            {
                coalesced.push('\n');
                *utf16_cursor += 1;
                continue;
            }
            let child_base_span =
                pack_inline_text_child_view(child_node, self.style_at(child_idx), child_idx, 0, 0);
            let combined_span = merge_inline_spans(inherited_span, child_base_span, 0, 0);
            let child_str = child_node.text_value().to_str().unwrap_or("");
            if !child_str.is_empty() {
                let bidi_wrap = match child_node.semantic_tag() {
                    layout_proto::SemanticTag::Bdi => {
                        let prefix =
                            match self.style_at(child_idx).unwrap_or_default().layout_direction() {
                                layout_proto::LayoutDirection::Ltr => '\u{2066}', // LRI
                                layout_proto::LayoutDirection::Rtl => '\u{2067}', // RLI
                                _ => '\u{2068}',                                  // FSI
                            };
                        Some((prefix, '\u{2069}')) // PDI
                    }
                    layout_proto::SemanticTag::Bdo => {
                        match self.style_at(child_idx).unwrap_or_default().layout_direction() {
                            layout_proto::LayoutDirection::Ltr => {
                                Some(('\u{202D}', '\u{202C}')) // LRO..PDF
                            }
                            layout_proto::LayoutDirection::Rtl => {
                                Some(('\u{202E}', '\u{202C}')) // RLO..PDF
                            }
                            _ => None,
                        }
                    }
                    _ => None,
                };
                let inner_utf16 = if child_str.is_ascii() {
                    child_str.len() as i32
                } else {
                    child_str.encode_utf16().count() as i32
                };
                let len_utf16 = inner_utf16 + if bidi_wrap.is_some() { 2 } else { 0 };
                let start_utf16 = *utf16_cursor;
                let end_utf16 = start_utf16 + len_utf16;
                *utf16_cursor = end_utf16;
                if let Some((prefix, suffix)) = bidi_wrap {
                    coalesced.push(prefix);
                    coalesced.push_str(child_str);
                    coalesced.push(suffix);
                } else {
                    coalesced.push_str(child_str);
                }
                if let Some(mut span) = combined_span {
                    span.start_utf16 = start_utf16;
                    span.end_utf16 = end_utf16;
                    spans.push(span);
                }
            }
            if self.children_len(child_idx) > 0 {
                self.collect_coalesced_inline_text(
                    child_idx,
                    combined_span,
                    coalesced,
                    spans,
                    utf16_cursor,
                );
            }
        }
    }
}

/// Computes `(render_flags, typo_lo, typo_hi)` for a `NodeSlot`, eagerly
/// resolving `TextStyle` `font_size`, `line_height`, and `color` `token_key`s
/// against `GLOBAL_TOKEN_RESOLVER` (and built-in spacing / scheme-role
/// fallbacks) so token-styled text slots carry `font_size_kind = 1` (`dp`),
/// `line_height_kind = 1` or `2` (`sp`/`em`), and `color_kind = 1` (`argb`).
pub(crate) fn compute_slot_flags_and_typography(
    node: UINodeView<'_>,
    style: Option<layout_proto::LayoutStyleView<'_>>,
) -> (u64, u64, u64) {
    let has_state_styles = crate::token_resolver::has_state_styles(node);
    compute_slot_flags_and_typography_with(node, style, has_state_styles, None)
}

/// [`compute_slot_flags_and_typography`] with `has_state_styles` and the style's contribution to
/// the flags (`aether_render_flags::style_render_flags`, or `None`) already known.
pub(crate) fn compute_slot_flags_and_typography_with(
    node: UINodeView<'_>,
    style: Option<layout_proto::LayoutStyleView<'_>>,
    has_state_styles: bool,
    style_flags: Option<u64>,
) -> (u64, u64, u64) {
    let (render_flags, mut typo_lo, mut typo_hi) =
        aether_render_flags::compute_node_flags_and_typography_with_style_flags(
            node,
            style,
            has_state_styles,
            style_flags,
        );
    let Some(ls) = style else {
        return (render_flags, typo_lo, typo_hi);
    };
    if !ls.has_text_style() {
        return (render_flags, typo_lo, typo_hi);
    }
    let ts = ls.text_style();
    let fs_kind = (typo_hi >> TYPO_HI_FONT_SIZE_KIND_SHIFT) & TYPO_HI_FONT_SIZE_KIND_MASK;
    if fs_kind == 3 && ts.has_font_size() {
        let key = ts.font_size().token_key().to_str().unwrap_or("");
        if let Some(dp) = crate::token_resolver::resolve_dimension_token_or_builtin(key) {
            if dp > 0.0 {
                typo_lo = (typo_lo & !0xFFFF_FFFFu64) | (dp.to_bits() as u64);
                typo_hi = (typo_hi
                    & !(TYPO_HI_FONT_SIZE_KIND_MASK << TYPO_HI_FONT_SIZE_KIND_SHIFT))
                    | (1u64 << TYPO_HI_FONT_SIZE_KIND_SHIFT);
            }
        }
    }
    let lh_kind = (typo_hi >> TYPO_HI_LINE_HEIGHT_KIND_SHIFT) & TYPO_HI_LINE_HEIGHT_KIND_MASK;
    if lh_kind == 3 && ts.has_line_height() {
        let key = ts.line_height().token_key().to_str().unwrap_or("");
        if let Some(val) = crate::token_resolver::resolve_dimension_token_or_builtin(key) {
            if val > 0.0 {
                let new_lh_kind = if crate::token_resolver::line_height_token_is_em(key, val) {
                    2u64
                } else {
                    1u64
                };
                typo_hi = (typo_hi
                    & !0xFFFF_FFFFu64
                    & !(TYPO_HI_LINE_HEIGHT_KIND_MASK << TYPO_HI_LINE_HEIGHT_KIND_SHIFT))
                    | (val.to_bits() as u64)
                    | (new_lh_kind << TYPO_HI_LINE_HEIGHT_KIND_SHIFT);
            }
        }
    }
    let color_kind = (typo_hi >> TYPO_HI_COLOR_KIND_SHIFT) & TYPO_HI_COLOR_KIND_MASK;
    if color_kind == 2 && ts.has_color() {
        if let Some(argb) = crate::token_resolver::resolve_color_value_or_fallback(ts.color()) {
            if argb != 0 {
                typo_lo = (typo_lo & 0xFFFF_FFFFu64) | ((argb as u64) << 32);
                typo_hi = (typo_hi & !(TYPO_HI_COLOR_KIND_MASK << TYPO_HI_COLOR_KIND_SHIFT))
                    | (1u64 << TYPO_HI_COLOR_KIND_SHIFT);
            }
        }
    }
    (render_flags, typo_lo, typo_hi)
}

pub(crate) fn resolve_color_value_argb(val: layout_proto::ColorValueView<'_>) -> u32 {
    if val.has_argb() && val.argb() != 0 {
        return val.argb();
    }
    crate::token_resolver::resolve_color_value_or_fallback(val).unwrap_or(0)
}

/// Bits per edge in [`UpbNodeTree::edge_kinds`].
pub const EDGE_KIND_BITS: u32 = 3;
/// Shift of the margin edges in [`UpbNodeTree::edge_kinds`] (after six padding edges).
pub const EDGE_KINDS_MARGIN_SHIFT: u32 = 6 * EDGE_KIND_BITS;
/// Shift of the six size dimensions (`width`, `height`, `min_width`, `max_width`, `min_height`,
/// `max_height`) in [`UpbNodeTree::edge_kinds`] (after six padding and six margin edges).
pub const EDGE_KINDS_SIZE_SHIFT: u32 = 12 * EDGE_KIND_BITS;
/// Edge unset, or set to an arm hosts ignore for padding/margin (`vw`, `vh`).
pub const EDGE_KIND_NONE: u64 = 0;
/// `DimensionValue.dp`.
pub const EDGE_KIND_DP: u64 = 1;
/// `DimensionValue.token_key`.
pub const EDGE_KIND_TOKEN: u64 = 2;
/// `DimensionValue.percentage`.
pub const EDGE_KIND_PERCENTAGE: u64 = 3;
/// `DimensionValue.auto`.
pub const EDGE_KIND_AUTO: u64 = 4;
/// `DimensionValue.vw` (used by size dimensions).
pub const EDGE_KIND_VW: u64 = 5;
/// `DimensionValue.vh` (used by size dimensions).
pub const EDGE_KIND_VH: u64 = 6;
/// `UINode.image_width` / `UINode.image_height` fallback when `LayoutStyle.width` / `height` has
/// no dimension arm set.
pub const EDGE_KIND_IMAGE_ATTR: u64 = 7;

pub(crate) fn dimension_value_kind(val: layout_proto::DimensionValueView<'_>) -> u64 {
    if val.has_auto() {
        EDGE_KIND_AUTO
    } else if val.has_dp() {
        EDGE_KIND_DP
    } else if val.has_token_key() {
        EDGE_KIND_TOKEN
    } else if val.has_percentage() {
        EDGE_KIND_PERCENTAGE
    } else {
        EDGE_KIND_NONE
    }
}

pub(crate) fn size_dimension_value_kind(
    val: Option<layout_proto::DimensionValueView<'_>>,
    image_attr_fallback: bool,
) -> u64 {
    if let Some(val) = val {
        if val.has_dp() {
            return EDGE_KIND_DP;
        }
        if val.has_token_key() {
            return EDGE_KIND_TOKEN;
        }
        if val.has_percentage() {
            return EDGE_KIND_PERCENTAGE;
        }
        if val.has_vw() {
            return EDGE_KIND_VW;
        }
        if val.has_vh() {
            return EDGE_KIND_VH;
        }
    }
    if image_attr_fallback {
        EDGE_KIND_IMAGE_ATTR
    } else {
        EDGE_KIND_NONE
    }
}

/// The six size constraint kinds (`width`, `height`, `min_width`, `max_width`, `min_height`,
/// `max_height`) in 3-bit slots (`0..18`).
pub(crate) fn size_dimensions_kinds(
    node: UINodeView<'_>,
    ls: Option<layout_proto::LayoutStyleView<'_>>,
) -> u64 {
    let w_kind = size_dimension_value_kind(
        ls.and_then(|s| s.has_width().then(|| s.width())),
        node.image_width() > 0,
    );
    let h_kind = size_dimension_value_kind(
        ls.and_then(|s| s.has_height().then(|| s.height())),
        node.image_height() > 0,
    );
    let mut kinds = w_kind | (h_kind << EDGE_KIND_BITS);
    if let Some(s) = ls {
        let min_w = size_dimension_value_kind(s.has_min_width().then(|| s.min_width()), false);
        let max_w = size_dimension_value_kind(s.has_max_width().then(|| s.max_width()), false);
        let min_h = size_dimension_value_kind(s.has_min_height().then(|| s.min_height()), false);
        let max_h = size_dimension_value_kind(s.has_max_height().then(|| s.max_height()), false);
        kinds |= (min_w << (2 * EDGE_KIND_BITS))
            | (max_w << (3 * EDGE_KIND_BITS))
            | (min_h << (4 * EDGE_KIND_BITS))
            | (max_h << (5 * EDGE_KIND_BITS));
    }
    kinds
}

/// The six edge kinds of one `EdgeInsets`, `left, top, right, bottom, start, end`.
pub(crate) fn edge_insets_kinds(insets: layout_proto::EdgeInsetsView<'_>) -> u64 {
    let edges = [
        insets.has_left().then(|| insets.left()),
        insets.has_top().then(|| insets.top()),
        insets.has_right().then(|| insets.right()),
        insets.has_bottom().then(|| insets.bottom()),
        insets.has_start().then(|| insets.start()),
        insets.has_end().then(|| insets.end()),
    ];
    let mut kinds = 0;
    for (i, edge) in edges.into_iter().enumerate() {
        if let Some(edge) = edge {
            kinds |= dimension_value_kind(edge) << (i as u32 * EDGE_KIND_BITS);
        }
    }
    kinds
}

pub(crate) fn resolve_dimension_value_bits(val: layout_proto::DimensionValueView<'_>) -> u32 {
    if val.has_dp() && val.dp() > 0.0 {
        return val.dp().to_bits();
    }
    if val.has_percentage() && val.percentage() > 0.0 {
        return (val.percentage() * 16.0).to_bits();
    }
    if val.has_token_key() {
        let key = val.token_key().to_str().unwrap_or("");
        if !key.is_empty() {
            if let Some(dp) = crate::token_resolver::resolve_dimension_token_or_builtin(key) {
                if dp > 0.0 {
                    return dp.to_bits();
                }
            }
        }
    }
    0
}

#[inline]
pub(crate) fn semantic_tag_span_flags(sem_tag: layout_proto::SemanticTag) -> u32 {
    use layout_proto::SemanticTag;
    match sem_tag {
        SemanticTag::Strong | SemanticTag::B => PACKED_TEXT_SPAN_FLAG_BOLD,
        SemanticTag::Em
        | SemanticTag::I
        | SemanticTag::Var
        | SemanticTag::Cite
        | SemanticTag::Dfn
        | SemanticTag::Address => PACKED_TEXT_SPAN_FLAG_ITALIC,
        SemanticTag::Code | SemanticTag::Kbd => {
            PACKED_TEXT_SPAN_FLAG_MONOSPACE | PACKED_TEXT_SPAN_FLAG_CODE_PILL
        }
        SemanticTag::Pre | SemanticTag::Samp => PACKED_TEXT_SPAN_FLAG_MONOSPACE,
        SemanticTag::Mark => PACKED_TEXT_SPAN_FLAG_MARK_PILL,
        SemanticTag::S | SemanticTag::Del => PACKED_TEXT_SPAN_FLAG_STRIKETHROUGH,
        SemanticTag::Small => PACKED_TEXT_SPAN_FLAG_SMALL,
        SemanticTag::U | SemanticTag::Ins => PACKED_TEXT_SPAN_FLAG_UNDERLINE,
        SemanticTag::Sub => PACKED_TEXT_SPAN_FLAG_SUB,
        SemanticTag::Sup => PACKED_TEXT_SPAN_FLAG_SUP,
        SemanticTag::A => PACKED_TEXT_SPAN_FLAG_LINK | PACKED_TEXT_SPAN_FLAG_UNDERLINE,
        _ => 0,
    }
}

pub(crate) fn apply_text_style_to_span(
    ts: layout_proto::TextStyleView<'_>,
    fg_argb: &mut u32,
    font_size_bits: &mut u32,
    font_weight: &mut i32,
    style_flags: &mut u32,
) {
    if ts.has_color() {
        let c = resolve_color_value_argb(ts.color());
        if c != 0 {
            *fg_argb = c;
        }
    }
    if ts.has_font_size() {
        let bits = resolve_dimension_value_bits(ts.font_size());
        if bits != 0 {
            *font_size_bits = bits;
        }
    }
    if ts.font_weight() > 0 {
        *font_weight = ts.font_weight() as i32;
        if ts.font_weight() >= 600 {
            *style_flags |= PACKED_TEXT_SPAN_FLAG_BOLD;
        }
    }
    // FontStyle: FONT_STYLE_ITALIC = 2
    if i32::from(ts.font_style()) == 2 {
        *style_flags |= PACKED_TEXT_SPAN_FLAG_ITALIC;
    }
    // TextDecoration: TEXT_DECORATION_UNDERLINE = 1, TEXT_DECORATION_LINE_THROUGH = 2
    match i32::from(ts.text_decoration()) {
        1 => *style_flags |= PACKED_TEXT_SPAN_FLAG_UNDERLINE,
        2 => *style_flags |= PACKED_TEXT_SPAN_FLAG_STRIKETHROUGH,
        _ => {}
    }
    set_span_decoration_style(style_flags, i32::from(ts.decoration_style()));
    if !ts.font_variations().is_empty() {
        *style_flags |= PACKED_TEXT_SPAN_FLAG_HAS_VARIATIONS;
        for v in ts.font_variations().iter() {
            let value = v.value();
            match v.tag().to_str().unwrap_or("") {
                "wght" if value.is_finite() && value > 0.0 => {
                    let w = (value as i32).clamp(1, 1000);
                    *font_weight = w;
                    if w >= 600 {
                        *style_flags |= PACKED_TEXT_SPAN_FLAG_BOLD;
                    } else {
                        *style_flags &= !PACKED_TEXT_SPAN_FLAG_BOLD;
                    }
                }
                "ital" if value.is_finite() && value >= 1.0 => {
                    *style_flags |= PACKED_TEXT_SPAN_FLAG_ITALIC;
                }
                "slnt" if value.is_finite() && value != 0.0 => {
                    *style_flags |= PACKED_TEXT_SPAN_FLAG_ITALIC;
                }
                _ => *style_flags |= PACKED_TEXT_SPAN_FLAG_AXES_BEYOND_FACE,
            }
        }
    }
    if !ts.font_family().is_empty() {
        let ff = ts.font_family().to_str().unwrap_or("").to_ascii_lowercase();
        if ff.contains("mono") || ff.contains("code") || ff.contains("courier") {
            *style_flags |= PACKED_TEXT_SPAN_FLAG_MONOSPACE;
        }
    }
}

/// Folds the run's precompiled style (`StyledRun.style`, its classes resolved by the linker) into
/// the packed span.
pub(crate) fn apply_run_style_to_span(
    style: u32,
    fg_argb: &mut u32,
    bg_argb: &mut u32,
    font_size_bits: &mut u32,
    font_weight: &mut i32,
    style_flags: &mut u32,
) {
    if style == 0 {
        return;
    }
    let Ok(table) = crate::token_resolver::GLOBAL_STYLE_TABLE.read() else {
        return;
    };
    let Some(ls) = table.materialize(style, 0) else {
        return;
    };
    let ls_view = ls.as_view();
    if ls_view.has_background_color() {
        let c = resolve_color_value_argb(ls_view.background_color());
        if c != 0 {
            *bg_argb = c;
        }
    }
    if ls_view.has_text_style() {
        apply_text_style_to_span(
            ls_view.text_style(),
            fg_argb,
            font_size_bits,
            font_weight,
            style_flags,
        );
    }
}

/// Stores a `TextDecorationStyle` value in the span's decoration-style bits (a later style wins;
/// `0` leaves the bits alone).
pub(crate) fn set_span_decoration_style(style_flags: &mut u32, decoration_style: i32) {
    if decoration_style <= 0 {
        return;
    }
    let bits = (decoration_style as u32) & PACKED_TEXT_SPAN_DECORATION_STYLE_MASK;
    *style_flags = (*style_flags
        & !(PACKED_TEXT_SPAN_DECORATION_STYLE_MASK << PACKED_TEXT_SPAN_DECORATION_STYLE_SHIFT))
        | (bits << PACKED_TEXT_SPAN_DECORATION_STYLE_SHIFT);
}

/// Packs `run` (the node's `styled_runs[run_ref]`) over `[start_utf16, end_utf16)`, or `None` when
/// it changes nothing.
pub(crate) fn pack_styled_run_view(
    run: layout_proto::StyledRunView<'_>,
    run_ref: u32,
    start_utf16: i32,
    end_utf16: i32,
) -> Option<AetherPackedTextSpan> {
    let mut fg_argb = 0u32;
    let mut bg_argb = 0u32;
    let mut font_size_bits = 0u32;
    let mut font_weight = 0i32;
    let mut style_flags = semantic_tag_span_flags(run.semantic_tag());
    apply_run_style_to_span(
        run.style(),
        &mut fg_argb,
        &mut bg_argb,
        &mut font_size_bits,
        &mut font_weight,
        &mut style_flags,
    );
    if run.has_font_color() && run.font_color() != -1 {
        fg_argb = (run.font_color() as u64 & 0xFFFF_FFFF) as u32;
    }
    if run.has_background_color() && run.background_color() != -1 {
        bg_argb = (run.background_color() as u64 & 0xFFFF_FFFF) as u32;
    }
    if run.has_font_size() && run.font_size() > 0.0 {
        font_size_bits = (run.font_size() as f32).to_bits();
    }
    if run.has_weight() && run.weight() > 0 {
        font_weight = run.weight();
    }
    // Variable axes FastText maps onto its face (as `font-variation-settings` overrides
    // `font-weight`): `wght` is the weight, `ital` >= 1 or a non-zero `slnt` is italic (as the
    // rich text paths read the axes).
    let mut axes_italic = false;
    for v in run.font_variations().iter() {
        let value = v.value();
        match v.tag().to_str().unwrap_or("") {
            "wght" if value.is_finite() && value > 0.0 => {
                // Truncated, as the rich text paths read `wght`.
                font_weight = (value as i32).clamp(1, 1000);
            }
            "ital" if value.is_finite() => axes_italic |= value >= 1.0,
            "slnt" if value.is_finite() => axes_italic |= value != 0.0,
            _ => style_flags |= PACKED_TEXT_SPAN_FLAG_AXES_BEYOND_FACE,
        }
    }
    if font_weight >= 600 {
        style_flags |= PACKED_TEXT_SPAN_FLAG_BOLD;
    } else if font_weight > 0 {
        style_flags &= !PACKED_TEXT_SPAN_FLAG_BOLD;
    } else if (style_flags & PACKED_TEXT_SPAN_FLAG_BOLD) != 0 {
        font_weight = 700;
    }
    if run.italic() || axes_italic {
        style_flags |= PACKED_TEXT_SPAN_FLAG_ITALIC;
    }
    if !run.underline().is_empty() {
        style_flags |= PACKED_TEXT_SPAN_FLAG_UNDERLINE;
    }
    if run.strikethrough() {
        style_flags |= PACKED_TEXT_SPAN_FLAG_STRIKETHROUGH;
    }
    if run.monospace() {
        style_flags |= PACKED_TEXT_SPAN_FLAG_MONOSPACE;
    }
    #[allow(deprecated)]
    let on_click_action = run.on_click_action();
    if !run.link_url().is_empty() || !on_click_action.is_empty() {
        style_flags |= PACKED_TEXT_SPAN_FLAG_LINK | PACKED_TEXT_SPAN_FLAG_UNDERLINE;
    }
    set_span_decoration_style(&mut style_flags, i32::from(run.decoration_style()));
    if run.has_attachment() {
        style_flags |= PACKED_TEXT_SPAN_FLAG_ATTACHMENT;
    }
    if !run.actions().is_empty() {
        style_flags |= PACKED_TEXT_SPAN_FLAG_HAS_ACTIONS;
    }
    if run.has_background_radius() && run.background_radius() > 0.0 {
        let quarter_dp = (f64::from(run.background_radius()) * 4.0)
            .round()
            .clamp(1.0, f64::from(PACKED_TEXT_SPAN_RADIUS_MASK)) as u32;
        style_flags |=
            PACKED_TEXT_SPAN_FLAG_ROUNDED_BG | (quarter_dp << PACKED_TEXT_SPAN_RADIUS_SHIFT);
    }
    if !run.font_variations().is_empty() {
        style_flags |= PACKED_TEXT_SPAN_FLAG_HAS_VARIATIONS;
    }
    if run_has_letter_spacing(run) {
        style_flags |= PACKED_TEXT_SPAN_FLAG_HAS_LETTER_SPACING;
    }
    if !run.font_family().is_empty() {
        style_flags |= PACKED_TEXT_SPAN_FLAG_HAS_FONT_FAMILY;
    }
    if (style_flags & PACKED_TEXT_SPAN_FLAG_MARK_PILL) != 0 && bg_argb == 0 {
        bg_argb = 0x4DFFE066;
    }
    if fg_argb == 0 && bg_argb == 0 && font_size_bits == 0 && font_weight == 0 && style_flags == 0 {
        None
    } else {
        Some(AetherPackedTextSpan {
            start_utf16,
            end_utf16,
            fg_argb,
            bg_argb,
            font_size_bits,
            font_weight,
            style_flags,
            run_ref,
        })
    }
}

pub(crate) fn pack_inline_text_child_view(
    child: UINodeView<'_>,
    child_style: Option<layout_proto::LayoutStyleView<'_>>,
    child_slot_idx: usize,
    start_utf16: i32,
    end_utf16: i32,
) -> Option<AetherPackedTextSpan> {
    let mut fg_argb = 0u32;
    let mut bg_argb = 0u32;
    let mut font_size_bits = 0u32;
    let mut font_weight = 0i32;
    let mut style_flags = semantic_tag_span_flags(child.semantic_tag());
    if !child.url().is_empty() {
        style_flags |= PACKED_TEXT_SPAN_FLAG_LINK | PACKED_TEXT_SPAN_FLAG_UNDERLINE;
    }
    let mut run_ref = PACKED_TEXT_SPAN_RUN_REF_NONE;
    if !child.actions().is_empty() {
        style_flags |= PACKED_TEXT_SPAN_FLAG_HAS_ACTIONS;
        run_ref = child_slot_idx as u32;
    }
    apply_run_style_to_span(
        child.style(),
        &mut fg_argb,
        &mut bg_argb,
        &mut font_size_bits,
        &mut font_weight,
        &mut style_flags,
    );
    if let Some(ls) = child_style {
        if ls.has_background_color() {
            let c = resolve_color_value_argb(ls.background_color());
            if c != 0 {
                bg_argb = c;
            }
        }
        if ls.has_text_style() {
            apply_text_style_to_span(
                ls.text_style(),
                &mut fg_argb,
                &mut font_size_bits,
                &mut font_weight,
                &mut style_flags,
            );
        }
    }
    if (style_flags & PACKED_TEXT_SPAN_FLAG_BOLD) != 0 && font_weight == 0 {
        font_weight = 700;
    }
    if (style_flags & PACKED_TEXT_SPAN_FLAG_MARK_PILL) != 0 && bg_argb == 0 {
        bg_argb = 0x4DFFE066;
    }
    if fg_argb == 0
        && bg_argb == 0
        && font_size_bits == 0
        && font_weight == 0
        && style_flags == 0
        && run_ref == PACKED_TEXT_SPAN_RUN_REF_NONE
    {
        None
    } else {
        Some(AetherPackedTextSpan {
            start_utf16,
            end_utf16,
            fg_argb,
            bg_argb,
            font_size_bits,
            font_weight,
            style_flags,
            run_ref,
        })
    }
}

pub(crate) fn merge_inline_spans(
    outer: Option<AetherPackedTextSpan>,
    inner: Option<AetherPackedTextSpan>,
    start_utf16: i32,
    end_utf16: i32,
) -> Option<AetherPackedTextSpan> {
    match (outer, inner) {
        (None, None) => None,
        (Some(mut o), None) => {
            o.start_utf16 = start_utf16;
            o.end_utf16 = end_utf16;
            Some(o)
        }
        (None, Some(mut i)) => {
            i.start_utf16 = start_utf16;
            i.end_utf16 = end_utf16;
            Some(i)
        }
        (Some(o), Some(i)) => {
            let style_flags = o.style_flags | i.style_flags;
            let mut font_weight = if i.font_weight != 0 { i.font_weight } else { o.font_weight };
            if (style_flags & PACKED_TEXT_SPAN_FLAG_BOLD) != 0 && font_weight == 0 {
                font_weight = 700;
            }
            Some(AetherPackedTextSpan {
                start_utf16,
                end_utf16,
                fg_argb: if i.fg_argb != 0 { i.fg_argb } else { o.fg_argb },
                bg_argb: if i.bg_argb != 0 { i.bg_argb } else { o.bg_argb },
                font_size_bits: if i.font_size_bits != 0 {
                    i.font_size_bits
                } else {
                    o.font_size_bits
                },
                font_weight,
                style_flags,
                run_ref: if i.run_ref != PACKED_TEXT_SPAN_RUN_REF_NONE {
                    i.run_ref
                } else {
                    o.run_ref
                },
            })
        }
    }
}

/// Letters `word-break: break-all` may break between: alphanumerics in the scripts that do not
/// join (Latin, Greek, Cyrillic, Armenian). Breaking inside a joining script (Arabic, Indic, ...)
/// would also break its shaping, so those keep their word boundaries.
fn breaks_between_letters(ch: char) -> bool {
    (ch as u32) < 0x0590 && ch.is_alphanumeric()
}

/// Ideographs, kana and Hangul syllables, which break between one another unless
/// `word-break: keep-all`. Matches the FastText line breaker's CJK class.
fn is_cjk_letter(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF
    )
}

/// `text` with the line-break opportunities `word_break` adds or removes made explicit, so every
/// line breaker (FastText, Android's and iOS's) and the solver's measurement agree, or `None`
/// when it changes nothing:
///
/// - `break-all`: a zero-width space (U+200B) between two letters ([`breaks_between_letters`]), so
///   a long word breaks anywhere rather than overflowing or waiting for a space.
/// - `keep-all`: a word joiner (U+2060) between two CJK characters, so CJK text breaks only at
///   spaces and punctuation, like Korean or Latin words.
///
/// `normal`, `break-word` and `anywhere` change nothing: the mobile line breakers already break a
/// word too long for its line.
pub(crate) fn word_break_text(
    text: &str,
    word_break: layout_proto::CssWordBreak,
) -> Option<String> {
    use layout_proto::CssWordBreak;
    let (joiner, between): (char, fn(char) -> bool) = match word_break {
        CssWordBreak::BreakAll => ('\u{200B}', breaks_between_letters),
        CssWordBreak::KeepAll => ('\u{2060}', is_cjk_letter),
        _ => return None,
    };
    let mut out: Option<String> = None;
    let mut prev: Option<char> = None;
    for (idx, ch) in text.char_indices() {
        if prev.is_some_and(between) && between(ch) {
            out.get_or_insert_with(|| {
                let mut o = String::with_capacity(text.len() * 2);
                o.push_str(&text[..idx]);
                o
            })
            .push(joiner);
        }
        if let Some(o) = out.as_mut() {
            o.push(ch);
        }
        prev = Some(ch);
    }
    out
}
