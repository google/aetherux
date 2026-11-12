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

//! UPB node tree FastText measurement, auto-size, flex-solver callbacks, and hit testing.

use super::*;

#[derive(Default)]
pub(crate) struct NodeTextExt {
    pub(crate) truncation: u8,
    pub(crate) decoration_style: u8,
    pub(crate) indicator: Option<(Rc<str>, Vec<AetherPackedTextSpan>)>,
    pub(crate) auto_size: Option<Vec<f32>>,
    pub(crate) ext_hash: u64,
}

pub(crate) fn resolve_auto_size_dim_sp(dim: layout_rust_proto::DimensionValueView<'_>) -> f32 {
    if dim.has_dp() && dim.dp() > 0.0 && dim.dp().is_finite() {
        return dim.dp();
    }
    let key = dim.token_key().to_str().unwrap_or("");
    if !key.is_empty() {
        if let Some(v) = crate::token_resolver::resolve_dimension_token_or_builtin(key) {
            if v > 0.0 && v.is_finite() {
                return v;
            }
        }
    }
    0.0
}

pub(crate) fn resolve_auto_size_candidates(
    auto: layout_rust_proto::TextAutoSizeView<'_>,
) -> Option<Vec<f32>> {
    if !auto.candidates().is_empty() {
        let mut sizes: Vec<f32> =
            auto.candidates().iter().map(resolve_auto_size_dim_sp).filter(|&v| v > 0.0).collect();
        sizes.sort_by(|a, b| b.total_cmp(a));
        return (!sizes.is_empty()).then_some(sizes);
    }
    let min = resolve_auto_size_dim_sp(auto.min_font_size());
    let max = resolve_auto_size_dim_sp(auto.max_font_size());
    if min <= 0.0 || max <= 0.0 {
        return None;
    }
    let step = if auto.has_step() { resolve_auto_size_dim_sp(auto.step()) } else { 0.0 };
    let step = if step > 0.0 { step } else { 1.0 };
    let lo = min.min(max);
    let mut out = Vec::new();
    let mut s = min.max(max);
    while s >= lo - 1e-3 && out.len() < 256 {
        out.push((s * 1000.0).round() / 1000.0);
        s -= step;
    }
    if out.last().is_some_and(|&last| last > lo) && out.len() < 256 {
        out.push(lo);
    }
    (!out.is_empty()).then_some(out)
}

pub(crate) fn extract_node_text_ext(
    tree: &UpbNodeTree,
    handle: i64,
    node: layout_rust_proto::UINodeView<'_>,
    font_fallback: bool,
    clamped_max_w: i32,
    max_lines: i32,
    typo_hi: &mut i64,
) -> Result<NodeTextExt, ()> {
    if (tree.text_typography(handle).1 & TYPO_FLAG_HAS_MAX_LINES_OR_LETTER_SPACING) == 0
        && !node.has_truncation_indicator()
    {
        return Ok(NodeTextExt::default());
    }
    let mut ext = NodeTextExt::default();
    if let Some(ts) = tree.style(handle).filter(|ls| ls.has_text_style()).map(|ls| ls.text_style())
    {
        for v in ts.font_variations().iter() {
            let value = v.value();
            match v.tag().to_str().unwrap_or("") {
                "wght" if value.is_finite() && value > 0.0 => {
                    let fw = (value as i32).clamp(100, 900) as u64;
                    let u_hi = (*typo_hi as u64
                        & !(TYPO_HI_FONT_WEIGHT_MASK << TYPO_HI_FONT_WEIGHT_SHIFT))
                        | (fw << TYPO_HI_FONT_WEIGHT_SHIFT);
                    *typo_hi = u_hi as i64;
                }
                "ital" if value.is_finite() && value >= 1.0 => {
                    let u_hi = (*typo_hi as u64
                        & !(TYPO_HI_FONT_STYLE_MASK << TYPO_HI_FONT_STYLE_SHIFT))
                        | (2u64 << TYPO_HI_FONT_STYLE_SHIFT);
                    *typo_hi = u_hi as i64;
                }
                "slnt" if value.is_finite() && value != 0.0 => {
                    let u_hi = (*typo_hi as u64
                        & !(TYPO_HI_FONT_STYLE_MASK << TYPO_HI_FONT_STYLE_SHIFT))
                        | (2u64 << TYPO_HI_FONT_STYLE_SHIFT);
                    *typo_hi = u_hi as i64;
                }
                _ => return Err(()),
            }
        }
        if i32::from(ts.truncation()) == 5 || ts.has_fade_width() || ts.has_fade_offset() {
            return Err(());
        }
        ext.truncation = i32::from(ts.truncation()).clamp(0, 4) as u8;
        // `text-overflow: clip` with no `truncation`: a clamped text is cut at its last line
        // without an ellipsis (`TRUNCATION_CLIP`).
        if crate::upb_node_tree::text_overflow_clips(ts) {
            ext.truncation = TRUNCATION_CLIP;
        }
        ext.decoration_style = i32::from(ts.decoration_style()).clamp(0, 5) as u8;
        if ts.has_auto_size() {
            ext.auto_size = resolve_auto_size_candidates(ts.auto_size());
        }
    }
    if node.has_truncation_indicator() {
        let ind = node.truncation_indicator();
        let ind_text = ind.text().to_str().unwrap_or("");
        if !ind_text.is_empty() {
            if requires_platform_fallback(ind_text, font_fallback) {
                return Err(());
            }
            let total_utf16 = if ind_text.is_ascii() {
                ind_text.len() as i32
            } else {
                ind_text.encode_utf16().count() as i32
            };
            let mut ind_spans = Vec::with_capacity(ind.styled_runs().len());
            for (i, run) in ind.styled_runs().iter().enumerate() {
                if run.has_attachment()
                    || crate::upb_node_tree::variations_beyond_face(run.font_variations().iter())
                {
                    return Err(());
                }
                let start_utf16 = run.start_index().clamp(0, total_utf16);
                let len = if run.length() > 0 { run.length() } else { total_utf16 - start_utf16 };
                let end_utf16 = (start_utf16 + len).clamp(start_utf16, total_utf16);
                if start_utf16 >= end_utf16 {
                    continue;
                }
                if let Some(span) = crate::upb_node_tree::pack_styled_run_view(
                    run,
                    PACKED_TEXT_SPAN_RUN_REF_INDICATOR | (i as u32),
                    start_utf16,
                    end_utf16,
                ) {
                    if packed_span_needs_platform_text(span.style_flags)
                        || (span.style_flags
                            & (PACKED_TEXT_SPAN_FLAG_SUB | PACKED_TEXT_SPAN_FLAG_SUP))
                            != 0
                    {
                        return Err(());
                    }
                    ind_spans.push(span);
                }
            }
            ext.indicator = Some((Rc::from(ind_text), ind_spans));
        }
    }
    if ext.truncation > 1
        || ext.decoration_style > 1
        || ext.indicator.is_some()
        || ext.auto_size.is_some()
    {
        let mut h = RapidHasher::new();
        h.write_u64_mix(((ext.truncation as u64) << 8) | (ext.decoration_style as u64));
        if let Some((ref ind_text, ref ind_spans)) = ext.indicator {
            h.write(ind_text.as_bytes());
            h.write_u64_mix(hash_spans(ind_spans));
        }
        if let Some(ref cands) = ext.auto_size {
            h.write_u64_mix(((clamped_max_w as u32 as u64) << 32) | (max_lines as u32 as u64));
            for &c in cands {
                h.write_u64_mix(c.to_bits() as u64);
            }
        }
        ext.ext_hash = h.finish().max(1);
    }
    Ok(ext)
}

/// Each packed span's run `letter_spacing` in sp (NaN for spans without one), or empty when no
/// span has one. `None` when a flagged span's run cannot be found (the platform path draws it).
/// Spans with the flag come from the node's own `styled_runs` (`run_ref` is the index); the
/// truncation indicator's runs keep the platform path (`extract_node_text_ext`).
pub(crate) fn span_letter_spacings_sp(
    node: layout_rust_proto::UINodeView<'_>,
    spans: &[AetherPackedTextSpan],
) -> Option<Vec<f32>> {
    if !spans.iter().any(|s| s.style_flags & PACKED_TEXT_SPAN_FLAG_HAS_LETTER_SPACING != 0) {
        return Some(Vec::new());
    }
    let runs = node.styled_runs();
    spans
        .iter()
        .map(|s| {
            if s.style_flags & PACKED_TEXT_SPAN_FLAG_HAS_LETTER_SPACING == 0 {
                return Some(f32::NAN);
            }
            if s.run_ref & PACKED_TEXT_SPAN_RUN_REF_INDICATOR != 0 {
                return None;
            }
            let ls = runs.get(s.run_ref as usize)?.letter_spacing();
            ls.is_finite().then_some(ls)
        })
        .collect()
}

pub fn measure_tree_node_fast_text(
    viewport_key: i64,
    tree: &UpbNodeTree,
    handle: i64,
    typo_lo: i64,
    typo_hi: i64,
    max_lines: i32,
    letter_spacing_sp: f32,
    min_width_px: i32,
    max_width_px: i32,
    density: f32,
    font_scale: f32,
    is_rtl: bool,
) -> i64 {
    if handle == INVALID_NODE_HANDLE || max_lines <= 0 || !(density > 0.0 && font_scale > 0.0) {
        return ERR_FALLBACK;
    }
    let caller_base_fg_argb: i32 = resolve_base_fg_argb(typo_lo, typo_hi);
    let (typo_lo, mut typo_hi) = normalize_layout_typo(typo_lo, typo_hi);
    let u_hi = typo_hi as u64;
    let u_lo = typo_lo as u64;
    let text_align_code = ((u_hi >> TYPO_HI_TEXT_ALIGN_SHIFT) & TYPO_HI_TEXT_ALIGN_MASK) as u8;
    if text_align_code == 6 {
        // TextAlign.Justify delegates to platform StaticLayout.
        return ERR_FALLBACK;
    }

    let tree_gen = tree.generation();
    let tree_rev = tree.revision();
    let node_edit_stamp = tree.node_edit_stamp(handle);
    let coalesced_rev = tree.coalesced_text_rev(handle);
    let ls_bits =
        if letter_spacing_sp.is_finite() { letter_spacing_sp.to_bits() } else { u32::MAX };
    let density_bits = density.to_bits();
    let font_scale_bits = font_scale.to_bits();
    let want_min_intrinsic = min_width_px == -1;
    let clamped_min_w = min_width_px.max(0);
    let clamped_max_w = max_width_px.max(clamped_min_w);

    if !FONTS_INITIALIZED.load(Ordering::Relaxed) {
        let needs_init = font_manager().read().map(|m| m.fonts.is_empty()).unwrap_or(false);
        if needs_init {
            if let Ok(mut mgr) = font_manager().write() {
                mgr.ensure_headless_fonts();
            }
        }
        FONTS_INITIALIZED.store(true, Ordering::Release);
    }
    // After the fonts are initialized: that can install the (test) fallback resolver.
    let font_fallback = sync_font_epoch();

    // Tier 1: O(1) node handle cache hit (no string read or hashing).
    let node_cache_hit = TL_STATE.with(|cell| {
        let Ok(mut st) = cell.try_borrow_mut() else {
            return None;
        };
        let entry = st.node_entry_mut(&(viewport_key, handle))?;
        if entry.tree_generation != tree_gen
            || entry.node_edit_stamp != node_edit_stamp
            || entry.coalesced_rev != coalesced_rev
            || (font_fallback
                && !entry.shaped.transformed_text.is_ascii()
                && entry.tree_revision != tree_rev)
            || entry.typo_lo != typo_lo
            || entry.typo_hi != typo_hi
            || entry.max_lines != max_lines
            || entry.letter_spacing_bits != ls_bits
            || entry.density_bits != density_bits
            || entry.font_scale_bits != font_scale_bits
            || entry.is_rtl != is_rtl
            || (entry.has_auto_size
                && (want_min_intrinsic
                    || entry.min_width_px != clamped_min_w
                    || entry.max_width_px != clamped_max_w))
        {
            return None;
        }
        entry.tree_revision = tree_rev;
        entry.base_fg_argb = caller_base_fg_argb;
        if want_min_intrinsic {
            let min_w = entry.shaped.min_intrinsic_width();
            return Some(pack_measure_result(
                min_w,
                entry.layout.height_px,
                entry.layout.first_baseline_px,
                entry.layout.last_baseline_px,
            ));
        }
        if entry.has_auto_size {
            return Some(pack_measure_result(
                entry.width_px,
                entry.layout.height_px,
                entry.layout.first_baseline_px,
                entry.layout.last_baseline_px,
            ));
        }
        if let Some(new_w) =
            entry.layout.matches_constraints(clamped_min_w, clamped_max_w, max_lines, is_rtl)
        {
            entry.min_width_px = clamped_min_w;
            entry.max_width_px = clamped_max_w;
            entry.width_px = new_w;
            return Some(pack_measure_result(
                new_w,
                entry.layout.height_px,
                entry.layout.first_baseline_px,
                entry.layout.last_baseline_px,
            ));
        }
        let para_hash = entry.para_hash;
        let shaped = Rc::clone(&entry.shaped);
        // Check if the paragraph cache already has a layout for this constraint.
        if let Some(para_entry) = st.paragraph_cache_cur.get(&para_hash) {
            if let Some((matched_layout, new_w)) =
                para_entry.find_matching_layout(clamped_min_w, clamped_max_w, max_lines, is_rtl)
            {
                let h = matched_layout.height_px;
                let fb = matched_layout.first_baseline_px;
                let lb = matched_layout.last_baseline_px;
                let entry = st.node_entry_mut(&(viewport_key, handle))?;
                entry.base_fg_argb = caller_base_fg_argb;
                entry.min_width_px = clamped_min_w;
                entry.max_width_px = clamped_max_w;
                entry.width_px = new_w;
                entry.layout = matched_layout;
                return Some(pack_measure_result(new_w, h, fb, lb));
            }
        }
        let Ok(mgr) = font_manager().read() else {
            return None;
        };
        let new_layout = layout_shaped_paragraph(
            &mut st,
            &mgr,
            &shaped,
            clamped_min_w,
            clamped_max_w,
            max_lines,
            text_align_code,
            is_rtl,
        );
        let new_w = new_layout.width_px;
        let h = new_layout.height_px;
        let fb = new_layout.first_baseline_px;
        let lb = new_layout.last_baseline_px;
        if let Some(para_entry) = st.paragraph_cache_cur.get_mut(&para_hash) {
            para_entry.record_layout(Rc::clone(&new_layout));
        }
        let entry = st.node_entry_mut(&(viewport_key, handle))?;
        entry.base_fg_argb = caller_base_fg_argb;
        entry.min_width_px = clamped_min_w;
        entry.max_width_px = clamped_max_w;
        entry.width_px = new_w;
        entry.layout = new_layout;
        Some(pack_measure_result(new_w, h, fb, lb))
    });
    if let Some(packed) = node_cache_hit {
        return packed;
    }

    let Some(node) = tree.node(handle) else {
        return ERR_FALLBACK;
    };
    let caller_typo_hi = typo_hi;
    let ext_max_w = if want_min_intrinsic { -1 } else { clamped_max_w };
    let Ok(ext) = extract_node_text_ext(
        tree,
        handle,
        node,
        font_fallback,
        ext_max_w,
        max_lines,
        &mut typo_hi,
    ) else {
        return ERR_FALLBACK;
    };
    let u_hi = typo_hi as u64;
    let has_auto_size = ext.auto_size.is_some();
    let has_spans_or_coalesced = (u_hi & TYPO_FLAG_HAS_SPANS_OR_COALESCED_TEXT) != 0;
    let raw_text: &str = if has_spans_or_coalesced {
        tree.coalesced_text(handle).unwrap_or_else(|| node.text_value().to_str().unwrap_or(""))
    } else {
        node.text_value().to_str().unwrap_or("")
    };
    let packed_spans: &[AetherPackedTextSpan] =
        if has_spans_or_coalesced { tree.text_spans(handle) } else { &[] };
    // A run's `letter_spacing` is FastText's on this tree path, which can read the value from
    // the node's `styled_runs` by run ref (the packed span carries only the flag).
    if packed_spans.iter().any(|s| {
        packed_span_needs_platform_text(s.style_flags & !PACKED_TEXT_SPAN_FLAG_HAS_LETTER_SPACING)
    }) {
        return ERR_FALLBACK;
    }
    let Some(span_letter_spacing_sp) = span_letter_spacings_sp(node, packed_spans) else {
        return ERR_FALLBACK;
    };
    let spans_len = packed_spans.len();
    let mut spans_hash = hash_spans(packed_spans);
    if !span_letter_spacing_sp.is_empty() {
        let mut h = RapidHasher::new();
        h.write_u64_mix(spans_hash);
        for ls in &span_letter_spacing_sp {
            h.write_u64_mix(u64::from(ls.to_bits()));
        }
        spans_hash = h.finish();
    }
    let text_locale_id =
        if font_fallback && !raw_text.is_ascii() { node_locale_id(tree, handle) } else { 0 };
    // The paragraph cache key: the locale plus, with font fallback (bidi), the layout direction,
    // which sets the direction of paragraphs without a strong character.
    let locale_id = text_locale_id | if font_fallback && is_rtl { PARA_KEY_RTL } else { 0 };
    let para_hash = hash_paragraph_key(
        raw_text,
        spans_hash,
        spans_len,
        typo_lo,
        typo_hi,
        ls_bits,
        density_bits,
        font_scale_bits,
        locale_id,
        ext.ext_hash,
    );

    TL_STATE.with(|cell| {
        let Ok(mut st) = cell.try_borrow_mut() else {
            return ERR_FALLBACK;
        };

        // Tier 2: Content-addressed paragraph cache hit (zero heap allocation across mounts!).
        if let Some(para_entry) = st.get_paragraph(
            para_hash,
            raw_text,
            spans_hash,
            spans_len,
            typo_lo,
            typo_hi,
            ls_bits,
            density_bits,
            font_scale_bits,
            locale_id,
            ext.ext_hash,
        ) {
            if para_entry.requires_fallback {
                return ERR_FALLBACK;
            }
            if let Some(ref shaped_rc) = para_entry.shaped {
                let shaped = Rc::clone(shaped_rc);
                let matched = if has_auto_size {
                    para_entry
                        .primary_layout
                        .iter()
                        .chain(para_entry.secondary_layout.iter())
                        .find(|l| {
                            l.min_width_px == clamped_min_w
                                && l.max_width_px == clamped_max_w
                                && l.max_lines == max_lines
                                && l.is_rtl == is_rtl
                        })
                        .map(|l| (Rc::clone(l), l.width_px))
                } else {
                    para_entry.find_matching_layout(clamped_min_w, clamped_max_w, max_lines, is_rtl)
                };
                if let Some((matched_layout, resolved_w)) = matched {
                    let h = matched_layout.height_px;
                    let fb = matched_layout.first_baseline_px;
                    let lb = matched_layout.last_baseline_px;
                    let out_w =
                        if want_min_intrinsic { shaped.min_intrinsic_width() } else { resolved_w };
                    let packed = pack_measure_result(out_w, h, fb, lb);
                    if packed >= 0 && !(has_auto_size && want_min_intrinsic) {
                        st.insert_node(
                            (viewport_key, handle),
                            CachedNodeTextLayout {
                                tree_generation: tree_gen,
                                tree_revision: tree_rev,
                                node_edit_stamp,
                                coalesced_rev,
                                typo_lo,
                                typo_hi: caller_typo_hi,
                                base_fg_argb: caller_base_fg_argb,
                                max_lines,
                                letter_spacing_bits: ls_bits,
                                min_width_px: clamped_min_w,
                                max_width_px: clamped_max_w,
                                density_bits,
                                font_scale_bits,
                                is_rtl,
                                has_auto_size,
                                width_px: resolved_w,
                                para_hash,
                                shaped,
                                layout: matched_layout,
                            },
                        );
                    }
                    return packed;
                }
                // Paragraph was already shaped; only lay out at this new width constraint.
                let Ok(mgr) = font_manager().read() else {
                    return ERR_FALLBACK;
                };
                let new_layout = layout_shaped_paragraph(
                    &mut st,
                    &mgr,
                    &shaped,
                    clamped_min_w,
                    clamped_max_w,
                    max_lines,
                    text_align_code,
                    is_rtl,
                );
                let resolved_w = new_layout.width_px;
                let h = new_layout.height_px;
                let fb = new_layout.first_baseline_px;
                let lb = new_layout.last_baseline_px;
                let out_w =
                    if want_min_intrinsic { shaped.min_intrinsic_width() } else { resolved_w };
                if let Some(pe) = st.paragraph_cache_cur.get_mut(&para_hash) {
                    pe.record_layout(Rc::clone(&new_layout));
                }
                let packed = pack_measure_result(out_w, h, fb, lb);
                if packed >= 0 && !(has_auto_size && want_min_intrinsic) {
                    st.insert_node(
                        (viewport_key, handle),
                        CachedNodeTextLayout {
                            tree_generation: tree_gen,
                            tree_revision: tree_rev,
                            node_edit_stamp,
                            coalesced_rev,
                            typo_lo,
                            typo_hi: caller_typo_hi,
                            base_fg_argb: caller_base_fg_argb,
                            max_lines,
                            letter_spacing_bits: ls_bits,
                            min_width_px: clamped_min_w,
                            max_width_px: clamped_max_w,
                            density_bits,
                            font_scale_bits,
                            is_rtl,
                            has_auto_size,
                            width_px: resolved_w,
                            para_hash,
                            shaped,
                            layout: new_layout,
                        },
                    );
                }
                return packed;
            }
        }

        // Tier 3: Cold miss — shape paragraph and populate both paragraph_cache and node_cache.
        if requires_platform_fallback(raw_text, font_fallback) {
            st.insert_paragraph(
                para_hash,
                CachedParagraphEntry {
                    raw_text: Rc::from(raw_text),
                    spans_hash,
                    spans_len,
                    typo_lo,
                    typo_hi,
                    ls_bits,
                    density_bits,
                    font_scale_bits,
                    locale_id,
                    ext_hash: ext.ext_hash,
                    requires_fallback: true,
                    shaped: None,
                    primary_layout: None,
                    secondary_layout: None,
                },
            );
            return ERR_FALLBACK;
        }

        let text_transform_code =
            ((u_hi >> TYPO_HI_TEXT_TRANSFORM_SHIFT) & TYPO_HI_TEXT_TRANSFORM_MASK) as u8;
        let transformed_cow: std::borrow::Cow<'_, str> = match text_transform_code {
            1 => std::borrow::Cow::Owned(raw_text.to_uppercase()),
            2 => std::borrow::Cow::Owned(raw_text.to_lowercase()),
            3 => std::borrow::Cow::Owned(capitalize_words(raw_text)),
            _ => std::borrow::Cow::Borrowed(raw_text),
        };
        let text = transformed_cow.as_ref();

        let scale_sp = density * font_scale;
        let native_parity = (u_hi & TYPO_FLAG_ANDROID_NATIVE_TEXT_PARITY) != 0;
        let lh_kind =
            ((u_hi >> TYPO_HI_LINE_HEIGHT_KIND_SHIFT) & TYPO_HI_LINE_HEIGHT_KIND_MASK) as u8;
        let lh_val = f32::from_bits(u_hi as u32);
        let fs_kind = ((u_hi >> TYPO_HI_FONT_SIZE_KIND_SHIFT) & TYPO_HI_FONT_SIZE_KIND_MASK) as u8;
        let fs_val = f32::from_bits(u_lo as u32);
        let authored_sp = match fs_kind {
            1 if fs_val > 0.0 && fs_val.is_finite() => fs_val,
            2 if fs_val > 0.0 && fs_val.is_finite() => fs_val * 14.0,
            _ => 14.0,
        };

        // Store 0 as the paragraph's base foreground color so unspanned runs remain color-neutral
        // and inherit `CachedNodeTextLayout::base_fg_argb` at glyph fetch time.
        let base_fg_argb = 0i32;

        let fw_raw = ((u_hi >> TYPO_HI_FONT_WEIGHT_SHIFT) & TYPO_HI_FONT_WEIGHT_MASK) as u16;
        let base_weight = if fw_raw == 0 { 400 } else { fw_raw.clamp(100, 900) };
        let base_italic = ((u_hi >> TYPO_HI_FONT_STYLE_SHIFT) & TYPO_HI_FONT_STYLE_MASK) == 2;
        // A named family (`TYPO_FONT_FAMILY_NAMED`) reaches FastText only when the host does not
        // resolve it, so it draws the default face.
        let base_family =
            match ((u_hi >> TYPO_HI_FONT_FAMILY_SHIFT) & TYPO_HI_FONT_FAMILY_MASK) as u8 {
                code @ 0..=4 => code,
                _ => 1,
            };
        let td_code =
            ((u_hi >> TYPO_HI_TEXT_DECORATION_SHIFT) & TYPO_HI_TEXT_DECORATION_MASK) as u8;
        let mut base_decoration = match td_code {
            1 => DECORATION_UNDERLINE,
            2 => DECORATION_STRIKETHROUGH,
            3 => DECORATION_UNDERLINE | DECORATION_STRIKETHROUGH,
            _ => 0,
        };
        if base_decoration != 0 && ext.decoration_style > 1 {
            base_decoration |=
                ((ext.decoration_style as i32) & DECORATION_STYLE_MASK) << DECORATION_STYLE_SHIFT;
        }
        let base_letter_spacing_px =
            if letter_spacing_sp.is_finite() { letter_spacing_sp * scale_sp } else { 0.0 };
        let span_letter_spacing_px: Vec<f32> =
            span_letter_spacing_sp.iter().map(|&ls| ls * scale_sp).collect();

        let break_flags = compute_text_analysis(text);
        let ctx = ShapeCtx::new(font_fallback, text_locale_id);
        // Bidi only with font fallback: without it RTL text falls back, and LTR layout is
        // unchanged.
        let bidi = if font_fallback { resolve_bidi(text, is_rtl) } else { None };
        let main_rtl = bidi.as_ref().map_or(is_rtl, |b| (b.paragraph_level_at(0) & 1) == 1);
        let ind_analysis = ext.indicator.as_ref().map(|(ind_text, _)| {
            let bf = compute_text_analysis(ind_text);
            let bd = if font_fallback { resolve_indicator_bidi(ind_text, main_rtl) } else { None };
            (bf, bd)
        });

        let record_fallback = |st: &mut ThreadLocalFastTextState| -> i64 {
            st.insert_paragraph(
                para_hash,
                CachedParagraphEntry {
                    raw_text: Rc::from(raw_text),
                    spans_hash,
                    spans_len,
                    typo_lo,
                    typo_hi,
                    ls_bits,
                    density_bits,
                    font_scale_bits,
                    locale_id,
                    ext_hash: ext.ext_hash,
                    requires_fallback: true,
                    shaped: None,
                    primary_layout: None,
                    secondary_layout: None,
                },
            );
            ERR_FALLBACK
        };

        type ShapedCandidate = (i32, f32, f32, Vec<ShapedGlyph>, Option<Box<[ShapedGlyph]>>);
        let shape_at_sp = |st: &mut ThreadLocalFastTextState,
                           cand_sp: f32,
                           with_indicator: bool|
         -> Option<ShapedCandidate> {
            let ratio = if authored_sp > 0.0 { cand_sp / authored_sp } else { 1.0 };
            let cand_base_size_px = cand_sp * scale_sp;
            let cand_scale_sp = scale_sp * ratio;
            let cand_lh_sp = match lh_kind {
                1 if lh_val > 0.0 && lh_val.is_finite() => lh_val,
                2 if lh_val > 0.0 && lh_val.is_finite() => lh_val * cand_sp,
                _ if native_parity => 0.0,
                _ => 1.4 * cand_sp,
            };
            let cand_lh_px = if native_parity { 0.0 } else { cand_lh_sp.ceil() * scale_sp };
            let mut raw_glyphs = Vec::with_capacity(text.len());
            let mut ind_glyphs = Vec::new();
            let mut misses: Vec<(FallbackKey, String)> = Vec::new();
            let mut missing_primary: Vec<(u8, u16, bool)> = Vec::new();
            let mut resolved_primary = false;
            let mut attempts = 0;
            let base_font_id = loop {
                let mgr = font_manager().read().ok()?;
                let slices = build_style_slices(
                    &mgr,
                    text,
                    base_family,
                    base_weight,
                    base_italic,
                    cand_base_size_px,
                    base_letter_spacing_px,
                    base_fg_argb,
                    base_decoration,
                    packed_spans,
                    &span_letter_spacing_px,
                    cand_scale_sp,
                    density,
                    &mut missing_primary,
                )?;
                let ind_slices = if with_indicator {
                    if let Some((ref ind_text, ref ind_spans)) = ext.indicator {
                        let mut ind_missing = Vec::new();
                        let s = build_style_slices(
                            &mgr,
                            ind_text,
                            base_family,
                            base_weight,
                            base_italic,
                            cand_base_size_px,
                            base_letter_spacing_px,
                            base_fg_argb,
                            base_decoration,
                            ind_spans,
                            &[],
                            scale_sp,
                            density,
                            &mut ind_missing,
                        )?;
                        for item in ind_missing {
                            if !missing_primary.contains(&item) {
                                missing_primary.push(item);
                            }
                        }
                        Some(s)
                    } else {
                        None
                    }
                } else {
                    None
                };
                if !missing_primary.is_empty() && !resolved_primary {
                    drop(mgr);
                    resolved_primary = true;
                    if let Ok(mut wmgr) = font_manager().write() {
                        for &(fam, weight, italic) in &missing_primary {
                            wmgr.ensure_primary_font(fam, weight, italic);
                        }
                    }
                    continue;
                }
                raw_glyphs.clear();
                ind_glyphs.clear();
                misses.clear();
                for slice in &slices {
                    let outcome = shape_slice(
                        st,
                        &mgr,
                        text,
                        slice,
                        &break_flags,
                        bidi.as_ref(),
                        &ctx,
                        &mut raw_glyphs,
                        &mut misses,
                    );
                    if outcome == ShapeOutcome::Fallback {
                        return None;
                    }
                }
                if let (Some(ref ind_s), Some((ref ind_text, _)), Some((ref ind_bf, ref ind_bd))) =
                    (ind_slices, ext.indicator.as_ref(), ind_analysis.as_ref())
                {
                    for slice in ind_s {
                        let outcome = shape_slice(
                            st,
                            &mgr,
                            ind_text,
                            slice,
                            ind_bf,
                            ind_bd.as_ref(),
                            &ctx,
                            &mut ind_glyphs,
                            &mut misses,
                        );
                        if outcome == ShapeOutcome::Fallback {
                            return None;
                        }
                    }
                }
                if misses.is_empty() {
                    break slices.first().map_or(0, |s| s.font_id);
                }
                drop(mgr);
                attempts += 1;
                if attempts > 3 {
                    return None;
                }
                resolve_fallback_misses(&misses);
            };
            let ind_boxed = if with_indicator && ext.indicator.is_some() {
                for g in &mut ind_glyphs {
                    g.cluster |= CLUSTER_INDICATOR_BIT;
                }
                Some(ind_glyphs.into_boxed_slice())
            } else {
                None
            };
            Some((base_font_id, cand_base_size_px, cand_lh_px, raw_glyphs, ind_boxed))
        };

        let (base_font_id, base_size_px, target_line_height_px, raw_glyphs, indicator_glyphs) =
            if let Some(ref candidates) = ext.auto_size {
                let fits_at = |st: &mut ThreadLocalFastTextState,
                               glyphs: &[ShapedGlyph],
                               font_id: i32,
                               size_px: f32|
                 -> bool {
                    let Ok(mgr) = font_manager().read() else {
                        return false;
                    };
                    let (lines, _, _) = break_lines(
                        st,
                        &mgr,
                        text,
                        glyphs,
                        &break_flags,
                        clamped_max_w as f32,
                        usize::MAX,
                        font_id,
                        size_px,
                        base_fg_argb,
                        0,
                        None,
                    );
                    lines.len() <= (max_lines as usize)
                        && lines.iter().all(|l| l.width_px <= clamped_max_w as f32 + 0.01)
                };
                let mut hi = candidates.len() - 1;
                let Some(smallest) = shape_at_sp(&mut st, candidates[hi], true) else {
                    return record_fallback(&mut st);
                };
                if want_min_intrinsic
                    || hi == 0
                    || !fits_at(&mut st, &smallest.3, smallest.0, smallest.1)
                {
                    smallest
                } else {
                    let mut best = smallest;
                    let mut lo = 0usize;
                    while lo < hi {
                        let mid = (lo + hi) / 2;
                        let Some(cand) = shape_at_sp(&mut st, candidates[mid], true) else {
                            return record_fallback(&mut st);
                        };
                        if fits_at(&mut st, &cand.3, cand.0, cand.1) {
                            best = cand;
                            hi = mid;
                        } else {
                            lo = mid + 1;
                        }
                    }
                    best
                }
            } else {
                let Some(shaped_cand) = shape_at_sp(&mut st, authored_sp, true) else {
                    return record_fallback(&mut st);
                };
                shaped_cand
            };

        let Ok(mgr) = font_manager().read() else {
            return ERR_FALLBACK;
        };
        let indicator_bidi = ind_analysis.and_then(|(_, bd)| bd);
        let shaped = Rc::new(ShapedParagraph {
            transformed_text: text.into(),
            raw_glyphs: raw_glyphs.into_boxed_slice(),
            break_flags,
            min_intrinsic_width_px: Cell::new(-1),
            base_font_id,
            base_size_px,
            target_line_height_px,
            base_fg_argb,
            bidi,
            indicator_bidi,
            truncation: ext.truncation,
            indicator_glyphs,
        });

        let layout = layout_shaped_paragraph(
            &mut st,
            &mgr,
            &shaped,
            clamped_min_w,
            clamped_max_w,
            max_lines,
            text_align_code,
            is_rtl,
        );

        let width_px = layout.width_px;
        let height_px = layout.height_px;
        let first_baseline_px = layout.first_baseline_px;
        let last_baseline_px = layout.last_baseline_px;

        st.insert_paragraph(
            para_hash,
            CachedParagraphEntry {
                raw_text: Rc::from(raw_text),
                spans_hash,
                spans_len,
                typo_lo,
                typo_hi,
                ls_bits,
                density_bits,
                font_scale_bits,
                locale_id,
                ext_hash: ext.ext_hash,
                requires_fallback: false,
                shaped: Some(Rc::clone(&shaped)),
                primary_layout: Some(Rc::clone(&layout)),
                secondary_layout: None,
            },
        );

        let layout_packed =
            pack_measure_result(width_px, height_px, first_baseline_px, last_baseline_px);
        if layout_packed >= 0 && !(has_auto_size && want_min_intrinsic) {
            st.insert_node(
                (viewport_key, handle),
                CachedNodeTextLayout {
                    tree_generation: tree_gen,
                    tree_revision: tree_rev,
                    node_edit_stamp,
                    coalesced_rev,
                    typo_lo,
                    typo_hi: caller_typo_hi,
                    base_fg_argb: caller_base_fg_argb,
                    max_lines,
                    letter_spacing_bits: ls_bits,
                    min_width_px: clamped_min_w,
                    max_width_px: clamped_max_w,
                    density_bits,
                    font_scale_bits,
                    is_rtl,
                    has_auto_size,
                    width_px,
                    para_hash,
                    shaped: Rc::clone(&shaped),
                    layout,
                },
            );
        }
        if want_min_intrinsic {
            pack_measure_result(
                shaped.min_intrinsic_width(),
                height_px,
                first_baseline_px,
                last_baseline_px,
            )
        } else {
            layout_packed
        }
    })
}

// The render flags that keep a `TEXT` leaf off FastText are
// `upb_node_tree::SOLVER_FAST_TEXT_BLOCKER_FLAGS` (Compose path) and
// `FLAT_FAST_TEXT_BLOCKER_FLAGS` (flat builder), shared with the flat classifier.

/// Weight for an `a11y_heading_level` heading without an authored weight (700 for level 1, 600
/// for levels 2-3, else 400).
pub(crate) fn heading_fallback_weight(
    node: layout_rust_proto::UINodeView<'_>,
    render_flags: u64,
) -> u16 {
    if (render_flags & RENDER_FLAG_HAS_A11Y_PROPS) != 0 {
        let level = node.a11y_heading_level();
        if level > 0 {
            return match level {
                1 => 700,
                2 | 3 => 600,
                _ => 400,
            };
        }
    }
    400
}

pub(crate) fn semantic_heading_scale_em(node: layout_rust_proto::UINodeView<'_>) -> Option<f32> {
    let sem_tag = i32::from(node.semantic_tag());
    match sem_tag {
        18 => Some(2.0),
        19 => Some(1.5),
        20 => Some(1.17),
        21 => Some(1.0),
        22 => Some(0.83),
        23 => Some(0.67),
        34 => Some(0.83),
        44 | 45 => Some(0.75),
        0 => match node.a11y_heading_level() {
            1 => Some(2.0),
            2 => Some(1.5),
            3 => Some(1.17),
            4 => Some(1.0),
            5 => Some(0.83),
            6 => Some(0.67),
            _ => None,
        },
        _ => None,
    }
}

/// Resolves `(typo_lo, typo_hi, max_lines, letter_spacing_sp)` for a `NODE_TYPE_TEXT` leaf directly
/// from `tree` so the Rust flex solver can measure and baseline-align it without crossing JNI.
/// Returns `None` if the node is not a plain `TEXT` leaf. A typography token `tokens` cannot
/// resolve leaves its field unset, as Kotlin does.
pub fn resolve_node_fast_text_params(
    tree: &UpbNodeTree,
    handle: i64,
    tokens: &dyn crate::computed::DimensionTokens,
) -> Option<(i64, i64, i32, f32)> {
    resolve_node_fast_text_params_with(tree, handle, tokens, SOLVER_FAST_TEXT_BLOCKER_FLAGS)
}

/// [`resolve_node_fast_text_params`] with the render flags that disqualify the node passed in:
/// [`SOLVER_FAST_TEXT_BLOCKER_FLAGS`] for the Compose path, [`FLAT_FAST_TEXT_BLOCKER_FLAGS`]
/// for the flat builder.
pub fn resolve_node_fast_text_params_with(
    tree: &UpbNodeTree,
    handle: i64,
    tokens: &dyn crate::computed::DimensionTokens,
    blockers: u64,
) -> Option<(i64, i64, i32, f32)> {
    let flags = tree.render_flags(handle);
    let (u_lo, u_hi) = tree.text_typography(handle);
    if blockers != 0 {
        if !fast_text_statically_eligible(flags, u_hi, blockers) {
            return None;
        }
    } else {
        let node_type = (flags >> crate::upb_node_tree::RENDER_FLAG_NODE_TYPE_SHIFT)
            & crate::upb_node_tree::RENDER_FLAG_NODE_TYPE_MASK;
        if flags == 0 || node_type != 2 {
            return None;
        }
    }
    let fs_kind = (u_hi >> TYPO_HI_FONT_SIZE_KIND_SHIFT) & TYPO_HI_FONT_SIZE_KIND_MASK;
    let lh_kind = (u_hi >> TYPO_HI_LINE_HEIGHT_KIND_SHIFT) & TYPO_HI_LINE_HEIGHT_KIND_MASK;
    let fw_raw = (u_hi >> TYPO_HI_FONT_WEIGHT_SHIFT) & TYPO_HI_FONT_WEIGHT_MASK;
    let has_max_lines_or_ls = (u_hi & TYPO_FLAG_HAS_MAX_LINES_OR_LETTER_SPACING) != 0;
    let needs_a11y_heading_weight = fw_raw == 0
        && (flags & RENDER_FLAG_HAS_A11Y_PROPS) != 0
        && (flags & RENDER_FLAG_HAS_SEMANTIC_TYPOGRAPHY) != 0;

    if !has_max_lines_or_ls && fs_kind != 3 && lh_kind != 3 && !needs_a11y_heading_weight {
        return Some((u_lo as i64, u_hi as i64, i32::MAX, f32::NAN));
    }

    let node = tree.node(handle)?;
    let style = tree.style(handle);

    let mut max_lines = i32::MAX;
    let mut letter_spacing_sp = f32::NAN;
    // `0.05em` (stored as `percentage`): resolved against the font size below, once it is known.
    let mut letter_spacing_em = f32::NAN;
    if let Some(ts) =
        style.filter(|ls| has_max_lines_or_ls && ls.has_text_style()).map(|ls| ls.text_style())
    {
        let ml = ts.max_lines();
        if ml > 0 {
            max_lines = ml.min(i32::MAX as u32) as i32;
        }
        if ts.has_letter_spacing() {
            let ls = ts.letter_spacing();
            let k = ls.token_key().to_str().unwrap_or("");
            if !k.is_empty() {
                // Unresolved (Kotlin `letterSpacingSp` is `null`): unspecified.
                letter_spacing_sp = tokens.dimension(k).unwrap_or(f32::NAN);
            } else if ls.has_percentage() {
                letter_spacing_em = ls.percentage();
            } else {
                letter_spacing_sp = ls.dp();
            }
        }
    }

    let mut u_lo_mut = u_lo;
    let mut u_hi_mut = u_hi;

    // A token still unresolved here is unresolved on Kotlin too (the same
    // `resolveTokenKeyToDp` order, see `token_resolver::resolve_dimension_token_key`),
    // where the field is then unset (`fontSizeSp` / `lineHeightEm` are `null`). So it
    // is unset here as well, not a reason to decline FastText.
    let text_style = style.filter(|ls| ls.has_text_style()).map(|ls| ls.text_style());

    if fs_kind == 3 {
        let resolved_sp = text_style
            .filter(|ts| ts.has_font_size())
            .map(|ts| ts.font_size().token_key().to_str().unwrap_or(""))
            .filter(|k| !k.is_empty())
            .and_then(|k| tokens.dimension(k));
        if let Some(sp) = resolved_sp.filter(|v| *v > 0.0 && v.is_finite()) {
            u_lo_mut = (u_lo_mut & !0xFFFF_FFFF) | (sp.to_bits() as u64);
            u_hi_mut = (u_hi_mut & !(TYPO_HI_FONT_SIZE_KIND_MASK << TYPO_HI_FONT_SIZE_KIND_SHIFT))
                | (1u64 << TYPO_HI_FONT_SIZE_KIND_SHIFT);
        } else if (flags & RENDER_FLAG_HAS_SEMANTIC_TYPOGRAPHY) != 0 {
            if let Some(em) = semantic_heading_scale_em(node) {
                u_lo_mut = (u_lo_mut & !0xFFFF_FFFF) | (em.to_bits() as u64);
                u_hi_mut = (u_hi_mut
                    & !(TYPO_HI_FONT_SIZE_KIND_MASK << TYPO_HI_FONT_SIZE_KIND_SHIFT))
                    | (2u64 << TYPO_HI_FONT_SIZE_KIND_SHIFT);
            } else {
                u_lo_mut &= !0xFFFF_FFFF;
                u_hi_mut &= !(TYPO_HI_FONT_SIZE_KIND_MASK << TYPO_HI_FONT_SIZE_KIND_SHIFT);
            }
        } else {
            u_lo_mut &= !0xFFFF_FFFF;
            u_hi_mut &= !(TYPO_HI_FONT_SIZE_KIND_MASK << TYPO_HI_FONT_SIZE_KIND_SHIFT);
        }
    }

    if lh_kind == 3 {
        let resolved = text_style
            .filter(|ts| ts.has_line_height())
            .map(|ts| ts.line_height().token_key().to_str().unwrap_or(""))
            .filter(|k| !k.is_empty())
            .and_then(|k| Some((k, tokens.dimension(k)?)))
            .filter(|(_, v)| *v > 0.0 && v.is_finite());
        // Resolved: the em/sp rule the eager slot typography and Kotlin share. Unresolved:
        // unset (kind 0), so the default applies exactly as on Kotlin (`1.4em`, or the
        // font's own metrics under `TYPO_FLAG_ANDROID_NATIVE_TEXT_PARITY`).
        let (lh_bits, new_lh_kind) = match resolved {
            Some((k, v)) if crate::token_resolver::line_height_token_is_em(k, v) => {
                (v.to_bits() as u64, 2u64)
            }
            Some((_, v)) => (v.to_bits() as u64, 1u64),
            None => (0, 0),
        };
        u_hi_mut = (u_hi_mut
            & !0xFFFF_FFFF
            & !(TYPO_HI_LINE_HEIGHT_KIND_MASK << TYPO_HI_LINE_HEIGHT_KIND_SHIFT))
            | lh_bits
            | (new_lh_kind << TYPO_HI_LINE_HEIGHT_KIND_SHIFT);
    }

    if fw_raw == 0 && needs_a11y_heading_weight {
        let fw = heading_fallback_weight(node, flags) as u64;
        u_hi_mut = (u_hi_mut & !(TYPO_HI_FONT_WEIGHT_MASK << TYPO_HI_FONT_WEIGHT_SHIFT))
            | (fw << TYPO_HI_FONT_WEIGHT_SHIFT);
    }

    if letter_spacing_em.is_finite() {
        letter_spacing_sp = letter_spacing_em * fast_text_font_size_sp(u_lo_mut, u_hi_mut);
    }

    Some((u_lo_mut as i64, u_hi_mut as i64, max_lines, letter_spacing_sp))
}

/// The font size, in sp, FastText lays a node out at from its packed typography: an sp size, an em
/// size against the 14sp default, else the default. `em` letter-spacing resolves against it, as
/// CSS resolves it against the element's own font size. Mirrors `authored_sp` in
/// [`measure_tree_node_fast_text`] and `baseFontSize` in the Swift FastText caller.
pub(crate) fn fast_text_font_size_sp(typo_lo: u64, typo_hi: u64) -> f32 {
    let kind = (typo_hi >> TYPO_HI_FONT_SIZE_KIND_SHIFT) & TYPO_HI_FONT_SIZE_KIND_MASK;
    let v = f32::from_bits(typo_lo as u32);
    match kind {
        1 if v > 0.0 && v.is_finite() => v,
        2 if v > 0.0 && v.is_finite() => v * 14.0,
        _ => 14.0,
    }
}

#[inline]
pub(crate) fn to_px_rounded(dp: f32, density: f32) -> i32 {
    if dp.is_finite() {
        (dp * density).round().max(0.0) as i32
    } else {
        0
    }
}

/// Whether the text at `handle` never wraps: its resolved `white-space` (own or inherited, e.g. a
/// button label's) is `nowrap` or `pre`, and it is not truncated (`text-overflow: ellipsis` or
/// `truncation`). Its min-content width is then its max-content width, and it lays out on one line
/// however narrow its box, overflowing it as on the web.
pub(crate) fn text_is_nowrap(tree: &UpbNodeTree, handle: i64) -> bool {
    use crate::layout_proto::{CssTextOverflow, CssWhiteSpace};
    tree.style(handle).is_some_and(|ls| {
        if !ls.has_text_style() {
            return false;
        }
        let ts = ls.text_style();
        matches!(ts.white_space(), CssWhiteSpace::Nowrap | CssWhiteSpace::Pre)
            && ts.text_overflow() != CssTextOverflow::Ellipsis
            && i32::from(ts.truncation()) == 0
    })
}

/// Measures a `NODE_TYPE_TEXT` leaf directly inside the Rust flex solver using `FastText`,
/// bypassing a measure upcall into the host.
///
/// Mirrors `FastTextMeasurePolicy` (`FastText.kt`). Returns `None` if the node cannot be
/// measured by `FastText` (so the caller falls back to the host bridge).
pub fn measure_fast_text_in_solver(
    ctx: FastTextSolveContext,
    tree: &UpbNodeTree,
    tokens: &dyn crate::computed::DimensionTokens,
    handle: i64,
    input: &aether_layout_solver::LayoutInput,
    is_rtl: bool,
) -> Option<aether_layout_solver::Size<f32>> {
    measure_fast_text_in_solver_with(
        ctx,
        tree,
        tokens,
        handle,
        input,
        is_rtl,
        SOLVER_FAST_TEXT_BLOCKER_FLAGS,
    )
}

/// [`measure_fast_text_in_solver`] with the disqualifying render flags passed in (see
/// [`resolve_node_fast_text_params_with`]). `input` describes the text itself: the answer is the
/// text's size, without any padding or border of the node.
pub fn measure_fast_text_in_solver_with(
    ctx: FastTextSolveContext,
    tree: &UpbNodeTree,
    tokens: &dyn crate::computed::DimensionTokens,
    handle: i64,
    input: &aether_layout_solver::LayoutInput,
    is_rtl: bool,
    blockers: u64,
) -> Option<aether_layout_solver::Size<f32>> {
    sync_font_epoch();
    let (typo_lo, typo_hi, max_lines, letter_spacing_sp) =
        resolve_node_fast_text_params_with(tree, handle, tokens, blockers)?;
    let typo_hi = with_native_text_parity(typo_hi, ctx.native_text_parity);
    let density = f32::from_bits(ctx.density_bits);
    let font_scale = f32::from_bits(ctx.font_scale_bits);
    if !(density > 0.0 && font_scale > 0.0) {
        return None;
    }

    let known = input.known_dimensions;
    let avail = input.available_space;

    let measure_min_w = || -> Option<f32> {
        let packed = measure_tree_node_fast_text(
            ctx.viewport_key,
            tree,
            handle,
            typo_lo,
            typo_hi,
            max_lines,
            letter_spacing_sp,
            -1,
            0x7FFF,
            density,
            font_scale,
            is_rtl,
        );
        if packed < 0 {
            return None;
        }
        let w_px = ((packed >> 48) & 0x7FFF) as i32;
        Some((w_px as f32) / density)
    };

    let measure_max_w = || -> Option<f32> {
        let packed = measure_tree_node_fast_text(
            ctx.viewport_key,
            tree,
            handle,
            typo_lo,
            typo_hi,
            max_lines,
            letter_spacing_sp,
            0,
            0x7FFF,
            density,
            font_scale,
            is_rtl,
        );
        if packed < 0 {
            return None;
        }
        let w_px = ((packed >> 48) & 0x7FFF) as i32;
        Some((w_px as f32) / density)
    };

    let nowrap = text_is_nowrap(tree, handle);
    let width = if let Some(kw) = known.width {
        kw
    } else if nowrap {
        measure_max_w()?
    } else {
        match avail.width {
            aether_layout_solver::AvailableSpace::MinContent => measure_min_w()?,
            aether_layout_solver::AvailableSpace::MaxContent => measure_max_w()?,
            aether_layout_solver::AvailableSpace::Definite(avail_w) => {
                // Optimization: when max_content_w <= avail_w, min_content_w <= max_content_w is
                // guaranteed, so `max(minContent, min(availW, maxContent)) == maxContent` without
                // needing a second call for `min_intrinsic_width`.
                let max_content = measure_max_w()?;
                if max_content <= avail_w {
                    max_content
                } else {
                    let min_content = measure_min_w()?;
                    min_content.max(avail_w.min(max_content))
                }
            }
        }
    };

    let height = if let Some(kh) = known.height {
        kh
    } else {
        // A text that does not wrap stays on one line in a box narrower than it.
        let line_w =
            if nowrap && known.width.is_some() { width.max(measure_max_w()?) } else { width };
        let target_w_px = to_px_rounded(line_w, density).clamp(0, 0x7FFF);
        let packed = measure_tree_node_fast_text(
            ctx.viewport_key,
            tree,
            handle,
            typo_lo,
            typo_hi,
            max_lines,
            letter_spacing_sp,
            0,
            target_w_px,
            density,
            font_scale,
            is_rtl,
        );
        if packed < 0 {
            return None;
        }
        let h_px = ((packed >> 32) & 0xFFFF) as i32;
        (h_px as f32) / density
    };

    Some(aether_layout_solver::Size::new(width, height))
}

/// Computes the first baseline (in dp) of a `NODE_TYPE_TEXT` leaf directly inside the Rust flex
/// solver, bypassing a baseline upcall into the host and a second baseline solve.
pub fn baseline_fast_text_in_solver(
    ctx: FastTextSolveContext,
    tree: &UpbNodeTree,
    tokens: &dyn crate::computed::DimensionTokens,
    handle: i64,
    size: aether_layout_solver::Size<f32>,
    is_rtl: bool,
) -> Option<f32> {
    baseline_fast_text_in_solver_with(
        ctx,
        tree,
        tokens,
        handle,
        size,
        is_rtl,
        SOLVER_FAST_TEXT_BLOCKER_FLAGS,
    )
}

/// [`baseline_fast_text_in_solver`] with the disqualifying render flags passed in. `size` is the
/// text's own size and the answer is from the text's top.
pub fn baseline_fast_text_in_solver_with(
    ctx: FastTextSolveContext,
    tree: &UpbNodeTree,
    tokens: &dyn crate::computed::DimensionTokens,
    handle: i64,
    size: aether_layout_solver::Size<f32>,
    is_rtl: bool,
    blockers: u64,
) -> Option<f32> {
    sync_font_epoch();
    let (typo_lo, typo_hi, max_lines, letter_spacing_sp) =
        resolve_node_fast_text_params_with(tree, handle, tokens, blockers)?;
    let typo_hi = with_native_text_parity(typo_hi, ctx.native_text_parity);
    let density = f32::from_bits(ctx.density_bits);
    let font_scale = f32::from_bits(ctx.font_scale_bits);
    if !(density > 0.0 && font_scale > 0.0) {
        return None;
    }
    let target_w_px = to_px_rounded(size.width, density).clamp(0, 0x7FFF);
    let packed = measure_tree_node_fast_text(
        ctx.viewport_key,
        tree,
        handle,
        typo_lo,
        typo_hi,
        max_lines,
        letter_spacing_sp,
        target_w_px,
        target_w_px,
        density,
        font_scale,
        is_rtl,
    );
    if packed < 0 {
        return None;
    }
    let first_baseline_px = (((packed >> 16) & 0xFFFF) as i16) as i32;
    Some((first_baseline_px as f32) / density)
}

/// Invokes `f` with the cached positioned runs, base foreground color, glyph IDs, and `[x, y]`
/// positions for `(viewport_key, handle)` without cloning the glyph or position vectors.
pub fn with_cached_node_fast_text_glyphs<R>(
    viewport_key: i64,
    handle: i64,
    f: impl FnOnce(&[PositionedRun], i32, &[i32], &[f32]) -> R,
) -> Option<R> {
    TL_STATE.with(|cell| {
        let st = cell.try_borrow().ok()?;
        let cached = st.node_entry(&(viewport_key, handle))?;
        Some(f(
            &cached.layout.runs,
            cached.base_fg_argb,
            &cached.layout.glyphs,
            &cached.layout.positions,
        ))
    })
}

/// Returns `(line_count, did_truncate, natural_width_px)` for the cached FastText layout of
/// `(viewport_key, handle)`, if present. `natural_width_px` is the unconstrained single-line
/// advance width of the shaped glyphs before wrapping or truncation.
pub fn cached_node_fast_text_layout_meta(
    viewport_key: i64,
    handle: i64,
) -> Option<(u16, bool, i32)> {
    TL_STATE.with(|cell| {
        let st = cell.try_borrow().ok()?;
        let cached = st.node_entry(&(viewport_key, handle))?;
        let text: &str = &cached.shaped.transformed_text;
        let mut max_line_w = 0.0f32;
        let mut cur_line_w = 0.0f32;
        for g in cached.shaped.raw_glyphs.iter() {
            let ch = text.get(g.cluster as usize..).and_then(|s| s.chars().next()).unwrap_or('\0');
            if ch == '\n' || ch == '\r' {
                max_line_w = max_line_w.max(cur_line_w);
                cur_line_w = 0.0;
            } else {
                cur_line_w += g.x_advance_px;
            }
        }
        let untruncated_w_px = max_line_w.max(cur_line_w).ceil() as i32;
        Some((
            cached.layout.line_count,
            cached.layout.did_truncate,
            untruncated_w_px.max(cached.layout.natural_width_px),
        ))
    })
}

/// The styled run under `(x_px, y_px)` (relative to the text's top-left, in px) in the cached
/// FastText layout of `(viewport_key, handle)` that has `actions`: its `run_ref` (an index into
/// the node's `styled_runs`, or into `truncation_indicator.styled_runs` when
/// [`PACKED_TEXT_SPAN_RUN_REF_INDICATOR`] is set), or `-1` when the point hits no such run, the
/// default ellipsis, or there is no cached layout. Clients call it on tap and long-press, then
/// dispatch the run's action of that trigger (falling back to the node's own action on `-1`).
pub fn fast_text_hit_test(
    viewport_key: i64,
    tree: &UpbNodeTree,
    handle: i64,
    x_px: f32,
    y_px: f32,
) -> i64 {
    if !(x_px.is_finite() && y_px.is_finite()) {
        return -1;
    }
    let spans = tree.text_spans(handle);
    let has_span_actions =
        spans.iter().any(|s| s.style_flags & PACKED_TEXT_SPAN_FLAG_HAS_ACTIONS != 0);
    let has_ind_actions = tree.node(handle).is_some_and(|n| {
        n.has_truncation_indicator()
            && n.truncation_indicator().styled_runs().iter().any(|r| !r.actions().is_empty())
    });
    if !has_span_actions && !has_ind_actions {
        return -1;
    }
    let hit = TL_STATE.with(|cell| -> Option<(bool, i32)> {
        let st = cell.try_borrow().ok()?;
        let cached = st.node_entry(&(viewport_key, handle))?;
        let layout = &cached.layout;
        let text: &str = &cached.shaped.transformed_text;
        // Lines are runs sharing a baseline, top to bottom; a point belongs to the line whose
        // band (split halfway between baselines) contains it.
        let mut baselines: Vec<f32> = Vec::new();
        for r in layout.runs.iter() {
            let b = f32::from_bits(r.baseline_y_bits as u32);
            if !baselines.contains(&b) {
                baselines.push(b);
            }
        }
        baselines.sort_by(f32::total_cmp);
        let line_baseline = *baselines
            .iter()
            .enumerate()
            .find(|(i, b)| baselines.get(i + 1).map_or(true, |next| y_px < (**b + *next) / 2.0))?
            .1;
        let run = layout.runs.iter().find(|r| {
            f32::from_bits(r.baseline_y_bits as u32) == line_baseline
                && f32::from_bits(r.start_x_bits as u32) <= x_px
                && x_px < f32::from_bits(r.end_x_bits as u32)
        })?;
        let first = run.start_glyph.max(0) as usize;
        let end = (first + run.glyph_count.max(0) as usize).min(layout.clusters.len());
        // The last glyph starting at or before `x` (the first when `x` is in its bearing).
        let glyph = (first..end)
            .rev()
            .find(|&g| layout.positions.get(2 * g).is_some_and(|gx| *gx <= x_px))
            .unwrap_or(first);
        let raw_cluster = *layout.clusters.get(glyph)?;
        if (raw_cluster & CLUSTER_INDICATOR_BIT) != 0 {
            let ind_byte = (raw_cluster & !CLUSTER_INDICATOR_BIT) as usize;
            return Some((true, ind_byte as i32));
        }
        let cluster = raw_cluster as usize;
        let prefix = text.get(..cluster)?;
        if cluster >= text.len() {
            return None;
        }
        Some((false, prefix.encode_utf16().count() as i32))
    });
    let Some((is_indicator, offset_or_byte)) = hit else {
        return -1;
    };
    if is_indicator {
        let Some(node) = tree.node(handle).filter(|n| n.has_truncation_indicator()) else {
            return -1;
        };
        let ind = node.truncation_indicator();
        let ind_text = ind.text().to_str().unwrap_or("");
        let ind_byte = offset_or_byte.max(0) as usize;
        let Some(prefix) = ind_text.get(..ind_byte) else {
            return -1;
        };
        if ind_byte >= ind_text.len() {
            return -1;
        }
        let offset = prefix.encode_utf16().count() as i32;
        let total_utf16 = ind_text.encode_utf16().count() as i32;
        return ind
            .styled_runs()
            .iter()
            .enumerate()
            .rev()
            .find(|(_, run)| {
                if run.actions().is_empty() {
                    return false;
                }
                let start = run.start_index().clamp(0, total_utf16);
                let len = if run.length() > 0 { run.length() } else { total_utf16 - start };
                let end = (start + len).clamp(start, total_utf16);
                start <= offset && offset < end
            })
            .map_or(-1, |(i, _)| i64::from(PACKED_TEXT_SPAN_RUN_REF_INDICATOR | (i as u32)));
    }
    let offset = offset_or_byte;
    spans
        .iter()
        .rev()
        .find(|s| {
            s.style_flags & PACKED_TEXT_SPAN_FLAG_HAS_ACTIONS != 0
                && s.run_ref != PACKED_TEXT_SPAN_RUN_REF_NONE
                && s.start_utf16 <= offset
                && offset < s.end_utf16
        })
        .map_or(-1, |s| i64::from(s.run_ref))
}

/// Copies the positioned glyph runs, glyph IDs, and `[x, y]` positions for `(viewport_key, handle)`
/// from the thread-local layout cache into caller-supplied slices.
///
/// Returns `((run_count as i32) << 16) | (glyph_count as i32)` on success, `-2` if the caller's
/// buffers are too small, or `-1` if no cached layout exists for `(viewport_key, handle)`.
pub fn fetch_node_fast_text_glyphs(
    viewport_key: i64,
    handle: i64,
    out_runs: &mut [i32],
    out_glyphs: &mut [i32],
    out_positions: &mut [f32],
) -> i32 {
    TL_STATE.with(|cell| {
        let Ok(st) = cell.try_borrow() else {
            return -1;
        };
        let Some(cached) = st.node_entry(&(viewport_key, handle)) else {
            return -1;
        };
        let runs = &cached.layout.runs;
        let base_fg_argb = cached.base_fg_argb;
        let glyphs = &cached.layout.glyphs;
        let positions = &cached.layout.positions;
        let run_count = runs.len();
        let glyph_count = glyphs.len();
        if run_count > 0x7FFF || glyph_count > 0xFFFF {
            return -1;
        }
        if out_runs.len() < run_count * INTS_PER_POSITIONED_RUN
            || out_glyphs.len() < glyph_count
            || out_positions.len() < glyph_count * 2
        {
            return -2;
        }
        for (i, r) in runs.iter().enumerate() {
            let base = i * INTS_PER_POSITIONED_RUN;
            out_runs[base] = r.font_id;
            out_runs[base + 1] = r.size_px_bits;
            out_runs[base + 2] = if r.fg_argb != 0 { r.fg_argb } else { base_fg_argb };
            out_runs[base + 3] = r.bg_argb;
            out_runs[base + 4] = r.decoration_flags;
            out_runs[base + 5] = r.start_glyph;
            out_runs[base + 6] = r.glyph_count;
            out_runs[base + 7] = r.start_x_bits;
            out_runs[base + 8] = r.end_x_bits;
            out_runs[base + 9] = r.baseline_y_bits;
        }
        out_glyphs[..glyph_count].copy_from_slice(glyphs);
        out_positions[..glyph_count * 2].copy_from_slice(positions);
        ((run_count as i32) << 16) | (glyph_count as i32)
    })
}
