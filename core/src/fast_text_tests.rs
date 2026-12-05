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

//! Unit tests for FastText shaping, line breaking, and node layout.

use super::*;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::upb_node_tree::{FLAT_FAST_TEXT_BLOCKER_FLAGS, FLAT_REASON_CLIENT_TEXT};
    use layout_rust_proto::{NodeType, UINode, UIScreen};

    /// Pixel 8 (API 34) `Paint.getTextWidths` of Roboto-Regular glyphs (`hmtx` advance in units
    /// of 2048 per em) at the given sizes, which [`GlyphAdvanceMode::GridFit`] reproduces.
    #[test]
    fn grid_fit_advances_match_device_paint_widths() {
        const SIZES: [f32; 8] = [10.0, 12.3, 13.5, 28.49, 28.51, 36.75, 41.6, 55.125];
        const GLYPHS: [(char, u32, [f32; 8]); 6] = [
            ('a', 1114, [5.0, 7.0, 7.0, 15.0, 15.0, 20.0, 22.0, 30.0]),
            ('e', 1086, [5.0, 6.0, 7.0, 15.0, 15.0, 19.0, 22.0, 29.0]),
            ('m', 1796, [9.0, 11.0, 11.0, 25.0, 25.0, 32.0, 36.0, 48.0]),
            ('W', 1817, [9.0, 11.0, 12.0, 25.0, 25.0, 32.0, 36.0, 49.0]),
            ('i', 498, [2.0, 3.0, 3.0, 7.0, 7.0, 9.0, 10.0, 13.0]),
            ('0', 1151, [6.0, 7.0, 7.0, 16.0, 16.0, 20.0, 23.0, 31.0]),
        ];
        for (ch, units, widths) in GLYPHS {
            for (size, want) in SIZES.into_iter().zip(widths) {
                let got =
                    glyph_advance_px(GlyphAdvanceMode::GridFit, units, units as i32, 2048, size);
                assert_eq!(got, want, "'{ch}' at {size} px");
            }
        }
        // 'f' kerned by -24 units before 'g': the kerning is scaled at the integer ppem too.
        for (size, want) in [(10.0, 2.882_812_5), (36.75, 12.578_125), (41.6, 13.519_531)] {
            let got = glyph_advance_px(GlyphAdvanceMode::GridFit, 712, 688, 2048, size);
            assert!((got - want).abs() < 1e-4, "'f' at {size} px: {got} vs {want}");
        }
    }

    #[test]
    fn rounded_and_linear_advances() {
        // 1114 units at 36.75 px are 19.99 px.
        assert_eq!(glyph_advance_px(GlyphAdvanceMode::Rounded, 1114, 1114, 2048, 36.75), 20.0);
        let linear = glyph_advance_px(GlyphAdvanceMode::Linear, 1114, 1114, 2048, 36.75);
        assert!((linear - 1114.0 * 36.75 / 2048.0).abs() < 1e-4);
        // Kerning is added at the real size in both.
        let kerned = glyph_advance_px(GlyphAdvanceMode::Rounded, 712, 688, 2048, 36.75);
        assert!((kerned - (13.0 - 24.0 * 36.75 / 2048.0)).abs() < 1e-4);
    }

    fn make_text_tree(text: &str) -> (UpbNodeTree, i64) {
        let mut screen = UIScreen::new();
        let mut root = UINode::new();
        root.set_id("t1");
        root.set_type(NodeType::Text);
        root.set_text_value(text);
        screen.set_root(root);
        let tree = UpbNodeTree::from_screen(screen);
        let h = tree.root();
        (tree, h)
    }

    /// A TEXT whose `font_size`, `line_height` and `letter_spacing` are the given token keys.
    fn token_text_tree(fs: &str, lh: &str, ls: &str) -> (UpbNodeTree, i64) {
        let mut root = UINode::new();
        root.set_id("tok");
        root.set_type(NodeType::Text);
        root.set_text_value("Token text");
        let mut ls_mut = root.layout_style_mut();
        let mut ts = ls_mut.text_style_mut();
        ts.font_size_mut().set_token_key(fs);
        ts.line_height_mut().set_token_key(lh);
        ts.letter_spacing_mut().set_token_key(ls);
        let mut screen = UIScreen::new();
        screen.set_root(root);
        let tree = UpbNodeTree::from_screen(screen);
        let h = tree.root();
        (tree, h)
    }

    struct MapTokens(&'static [(&'static str, f32)]);
    impl crate::computed::DimensionTokens for MapTokens {
        fn dimension(&self, key: &str) -> Option<f32> {
            self.0.iter().find(|(k, _)| *k == key).map(|&(_, v)| v)
        }
    }

    fn fs_kind_of(hi: i64) -> u64 {
        ((hi as u64) >> TYPO_HI_FONT_SIZE_KIND_SHIFT) & TYPO_HI_FONT_SIZE_KIND_MASK
    }

    fn lh_kind_of(hi: i64) -> u64 {
        ((hi as u64) >> TYPO_HI_LINE_HEIGHT_KIND_SHIFT) & TYPO_HI_LINE_HEIGHT_KIND_MASK
    }

    #[test]
    fn unresolved_typography_tokens_are_unset_and_match_kotlin_defaults() {
        // Keys no test loads into the global resolver, so they stay unresolved at mount too.
        let (tree, h) = token_text_tree(
            "--unresolved-test-font-size",
            "--unresolved-test-leading",
            "--unresolved-test-tracking",
        );
        let (_, mount_hi) = tree.text_typography(h);
        assert_eq!((fs_kind_of(mount_hi as i64), lh_kind_of(mount_hi as i64)), (3, 3));

        let (lo, hi, max_lines, ls) = resolve_node_fast_text_params_with(
            &tree,
            h,
            &crate::computed::NoTokens,
            FLAT_FAST_TEXT_BLOCKER_FLAGS,
        )
        .expect("an unresolved token no longer declines FastText");
        // Kotlin `fontSizeSp` / `lineHeightEm` / `letterSpacingSp` are `null`: unset.
        assert_eq!((fs_kind_of(hi), lh_kind_of(hi)), (0, 0));
        assert_eq!(max_lines, i32::MAX);
        assert!(ls.is_nan(), "unspecified letter spacing, got {ls}");

        // Unset means the plain-text defaults, the same words an unstyled TEXT packs.
        let (plain_tree, plain) = make_text_tree("Token text");
        let (plain_lo, plain_hi) = plain_tree.text_typography(plain);
        assert_eq!(
            normalize_layout_typo(lo, hi),
            normalize_layout_typo(plain_lo as i64, plain_hi as i64)
        );
        // Those defaults are Kotlin's `DefaultPlainStaticTextStyle` (ComponentRegistry.kt):
        // font size unspecified, i.e. Compose's 14sp (`fs_kind` 0 measures at 14sp), and
        // `lineHeight = 1.4.em` ...
        let (n_lo, n_hi) = normalize_layout_typo(lo, hi);
        assert_eq!((fs_kind_of(n_hi), n_lo as u32), (0, 0));
        assert_eq!((lh_kind_of(n_hi), n_hi as u32), (2, 1.4f32.to_bits()));
        // ... or `TextUnit.Unspecified` under Android native text parity
        // (`DefaultAndroidNativePlainStaticTextStyle`).
        let (_, p_hi) = normalize_layout_typo(lo, hi | TYPO_FLAG_ANDROID_NATIVE_TEXT_PARITY as i64);
        assert_eq!((lh_kind_of(p_hi), p_hi as u32), (0, 0));
    }

    #[test]
    fn lazily_resolved_line_height_tokens_follow_the_shared_rule() {
        let tokens = MapTokens(&[
            ("--lazy-test-fs", 18.0),
            ("--lazy-test-leading", 1.5),
            ("--lazy-test-lh", 20.0),
            ("--lazy-test-ls", 0.5),
        ]);
        let (tree, h) = token_text_tree("--lazy-test-fs", "--lazy-test-leading", "--lazy-test-ls");
        let (lo, hi, _, ls) =
            resolve_node_fast_text_params_with(&tree, h, &tokens, FLAT_FAST_TEXT_BLOCKER_FLAGS)
                .unwrap();
        assert_eq!((fs_kind_of(hi), f32::from_bits(lo as u32)), (1, 18.0));
        assert_eq!((lh_kind_of(hi), f32::from_bits(hi as u32)), (2, 1.5), "leading <= 4: em");
        assert_eq!(ls, 0.5);

        let (tree, h) = token_text_tree("--lazy-test-fs", "--lazy-test-lh", "--lazy-test-ls");
        let (_, hi, _, _) =
            resolve_node_fast_text_params_with(&tree, h, &tokens, FLAT_FAST_TEXT_BLOCKER_FLAGS)
                .unwrap();
        assert_eq!((lh_kind_of(hi), f32::from_bits(hi as u32)), (1, 20.0), "not leading: sp");
    }

    /// A TEXT with `letter-spacing: <em>em` and, optionally, a font size in sp.
    fn em_tracking_text_tree(em: f32, font_size_sp: Option<f32>) -> (UpbNodeTree, i64) {
        let mut root = UINode::new();
        root.set_id("em");
        root.set_type(NodeType::Text);
        root.set_text_value("Tracked");
        let mut ls_mut = root.layout_style_mut();
        let mut ts = ls_mut.text_style_mut();
        if let Some(fs) = font_size_sp {
            ts.font_size_mut().set_dp(fs);
        }
        ts.letter_spacing_mut().set_percentage(em);
        let mut screen = UIScreen::new();
        screen.set_root(root);
        let tree = UpbNodeTree::from_screen(screen);
        let h = tree.root();
        (tree, h)
    }

    #[test]
    fn zero_width_space_breaks_and_word_joiner_does_not() {
        let allowed = |t: &str, at: usize| compute_text_analysis(t)[at] & BREAK_ALLOWED != 0;
        assert!(allowed("ab\u{200B}cd", "ab\u{200B}".len()), "a break after U+200B");
        assert!(!allowed("abcd", 2));
        // Two ideographs break between them, unless a word joiner sits there.
        assert!(allowed("\u{65E5}\u{672C}", "\u{65E5}".len()));
        let joined = "\u{65E5}\u{2060}\u{672C}";
        for at in 1..joined.len() {
            assert!(!allowed(joined, at), "no break at byte {at}");
        }
    }

    #[test]
    fn em_letter_spacing_resolves_against_the_font_size() {
        let ls_of = |tree: &UpbNodeTree, h: i64| {
            resolve_node_fast_text_params_with(
                tree,
                h,
                &crate::computed::NoTokens,
                FLAT_FAST_TEXT_BLOCKER_FLAGS,
            )
            .expect("FastText-eligible")
            .3
        };
        let (tree, h) = em_tracking_text_tree(0.1, Some(20.0));
        assert!((ls_of(&tree, h) - 2.0).abs() < 1e-5, "0.1em of 20sp");
        // No font size: the 14sp default FastText lays it out at.
        let (tree, h) = em_tracking_text_tree(0.1, None);
        assert!((ls_of(&tree, h) - 1.4).abs() < 1e-5, "0.1em of the 14sp default");
    }

    #[test]
    fn tests_shape_with_the_hermetic_fonts() {
        // Any measurement initializes the fonts.
        let (tree, h) = make_text_tree("Hermetic");
        let packed = measure_tree_node_fast_text(
            39,
            &tree,
            h,
            0,
            0,
            i32::MAX,
            f32::NAN,
            0,
            10_000,
            1.0,
            1.0,
            false,
        );
        assert!(packed >= 0, "{packed}");
        let mgr = font_manager().read().unwrap();
        assert!(mgr.fonts.iter().all(|f| f.face.is_some()), "synthetic faces in a test");
        // Other tests may have appended resolver faces.
        assert_eq!(
            mgr.fonts.iter().filter(|f| !f.from_resolver).count(),
            HERMETIC_PRIMARY_FONTS.len()
        );
        assert_eq!(mgr.hermetic_fallback_paths.len(), HERMETIC_FALLBACK_FONTS.len());
        assert!(FONT_FALLBACK_RESOLVER_INSTALLED.load(Ordering::Acquire));
    }

    #[test]
    fn css_weight_matching_prefers_the_css_order() {
        // 400..=500: up to 500 first, then lighter, then heavier.
        let mut avail = [300u16, 500, 700];
        avail.sort_by_key(|&a| css_weight_match_rank(400, a));
        assert_eq!(avail, [500, 300, 700]);
        // Above 500: heavier first.
        avail.sort_by_key(|&a| css_weight_match_rank(600, a));
        assert_eq!(avail, [700, 500, 300]);
        // Below 400: lighter first.
        let mut light = [200u16, 500, 100];
        light.sort_by_key(|&a| css_weight_match_rank(300, a));
        assert_eq!(light, [200, 100, 500]);
        assert_eq!(css_weight_match_rank(700, 700), 0);
    }

    #[test]
    fn app_faces_replace_a_generic_familys_system_faces() {
        // A private manager: the global one's face list is asserted by other tests.
        let mut mgr = FontManager::new();
        mgr.ensure_headless_fonts();
        let root = hermetic_runfiles_root().expect("hermetic fonts");
        let path = |f: &str| root.join(f).to_string_lossy().into_owned();
        let medium = mgr.register_app_font(&path("Roboto-Medium.ttf"), 1, 500, false);
        let bold = mgr.register_app_font(&path("Roboto-Bold.ttf"), 1, 700, false);
        assert!(medium >= 0 && bold >= 0, "{medium} {bold}");
        // Deduplicated.
        assert_eq!(mgr.register_app_font(&path("Roboto-Medium.ttf"), 1, 500, false), medium);
        let pick =
            |m: &FontManager, w: u16, italic: bool| m.select_font(1, w, italic).map(|f| f.font_id);
        // The system Regular face is not drawn while the family has app faces.
        assert_eq!(pick(&mgr, 400, false), Some(medium));
        assert_eq!(pick(&mgr, 600, false), Some(bold));
        assert_eq!(pick(&mgr, 300, false), Some(medium));
        assert_eq!(pick(&mgr, 400, true), Some(medium), "no italic app face: the nearest weight");
        assert!(mgr.has_primary_style_or_probed(1, 900, false), "no system face is loaded for it");
        // Other families keep their system faces.
        assert!(mgr.select_font(3, 400, false).is_some_and(|f| !f.is_app));
    }

    /// A TEXT "tap here now" whose run over "here" (UTF-16 4..8) is `run` (index 1, after a
    /// bold run over "tap"), with `edit` applied to the node.
    fn rich_text_tree(
        run: layout_rust_proto::StyledRun,
        edit: impl FnOnce(&mut UINode),
    ) -> (UpbNodeTree, i64) {
        let mut root = UINode::new();
        root.set_id("rich");
        root.set_type(NodeType::Text);
        root.set_text_value("tap here now");
        let mut bold = layout_rust_proto::StyledRun::new();
        bold.set_start_index(0);
        bold.set_length(3);
        bold.set_weight(700);
        root.styled_runs_mut().push(bold);
        root.styled_runs_mut().push(run);
        edit(&mut root);
        let mut screen = UIScreen::new();
        screen.set_root(root);
        let tree = UpbNodeTree::from_screen(screen);
        let h = tree.root();
        (tree, h)
    }

    fn measure_node(key: i64, tree: &UpbNodeTree, h: i64) -> i64 {
        let (lo, hi) = tree.text_typography(h);
        measure_tree_node_fast_text(
            key,
            tree,
            h,
            lo as i64,
            hi as i64,
            i32::MAX,
            f32::NAN,
            0,
            10_000,
            1.0,
            1.0,
            false,
        )
    }

    fn here_run() -> layout_rust_proto::StyledRun {
        let mut run = layout_rust_proto::StyledRun::new();
        run.set_start_index(4);
        run.set_length(4);
        run
    }

    #[test]
    fn rich_text_features_fast_text_cannot_draw_fall_back_to_the_platform() {
        use layout_rust_proto::{FontVariation, InlineAttachment};
        let mut attachment = here_run();
        attachment.set_attachment(InlineAttachment::new());
        let mut varied = here_run();
        let mut v = FontVariation::new();
        v.set_tag("wdth");
        v.set_value(75.0);
        varied.font_variations_mut().push(v);
        for (name, run) in [("attachment", attachment), ("axes", varied)] {
            let (tree, h) = rich_text_tree(run, |_| {});
            assert_eq!(measure_node(71, &tree, h), ERR_FALLBACK, "{name}");
            assert_ne!(tree.subtree_flat_reasons(h) & FLAT_REASON_CLIENT_TEXT, 0, "{name}");
        }
        // Node-level custom axis (`wdth`) and indicator run with attachment also fall back.
        let (tree, h) = rich_text_tree(here_run(), |n| {
            let mut v = FontVariation::new();
            v.set_tag("wdth");
            v.set_value(80.0);
            n.layout_style_mut().text_style_mut().font_variations_mut().push(v);
        });
        assert_eq!(measure_node(72, &tree, h), ERR_FALLBACK, "node_wdth");
        assert_ne!(tree.subtree_flat_reasons(h) & FLAT_REASON_CLIENT_TEXT, 0, "node_wdth");

        let (tree, h) = rich_text_tree(here_run(), |n| {
            let mut ind = n.truncation_indicator_mut();
            ind.set_text("…");
            let mut r = layout_rust_proto::StyledRun::new();
            r.set_start_index(0);
            r.set_length(1);
            r.set_attachment(InlineAttachment::new());
            ind.styled_runs_mut().push(r);
        });
        assert_eq!(measure_node(73, &tree, h), ERR_FALLBACK, "indicator_attachment");
        assert_ne!(
            tree.subtree_flat_reasons(h) & FLAT_REASON_CLIENT_TEXT,
            0,
            "indicator_attachment"
        );
    }

    /// The decoration word of the positioned run over "here" in the cached layout.
    fn here_decoration(key: i64, tree: &UpbNodeTree, h: i64) -> i32 {
        assert!(measure_node(key, tree, h) >= 0);
        with_cached_node_fast_text_glyphs(key, h, |runs, _, _, _| {
            // Runs: "tap" (bold), " ", "here", " now".
            runs.iter().map(|r| r.decoration_flags).find(|d| *d != 0).unwrap_or(0)
        })
        .expect("cached layout")
    }

    #[test]
    fn rounded_backgrounds_line_styles_and_face_axes_stay_on_fast_text() {
        use layout_rust_proto::{FontVariation, TextDecorationStyle};
        let mut rounded = here_run();
        rounded.set_background_color(0xFFFFFF00);
        rounded.set_background_radius(4.0);
        let (tree, h) = rich_text_tree(rounded, |_| {});
        assert_eq!(tree.subtree_flat_reasons(h) & FLAT_REASON_CLIENT_TEXT, 0);
        // 4dp at density 1.0 is 16 quarter px.
        assert_eq!(
            (here_decoration(81, &tree, h) >> DECORATION_RADIUS_SHIFT) & DECORATION_RADIUS_MASK,
            16
        );

        let mut dotted = here_run();
        dotted.set_underline("solid");
        dotted.set_decoration_style(TextDecorationStyle::Dotted);
        let (tree, h) = rich_text_tree(dotted, |_| {});
        assert_eq!(tree.subtree_flat_reasons(h) & FLAT_REASON_CLIENT_TEXT, 0);
        let dec = here_decoration(82, &tree, h);
        assert_ne!(dec & DECORATION_UNDERLINE, 0);
        assert_eq!((dec >> DECORATION_STYLE_SHIFT) & DECORATION_STYLE_MASK, 2);

        // `wght` / `ital` become the span's weight and italic: no platform text.
        let mut axes = here_run();
        for (tag, value) in [("wght", 650.0), ("ital", 1.0)] {
            let mut v = FontVariation::new();
            v.set_tag(tag);
            v.set_value(value);
            axes.font_variations_mut().push(v);
        }
        let (tree, h) = rich_text_tree(axes, |_| {});
        assert_eq!(tree.subtree_flat_reasons(h) & FLAT_REASON_CLIENT_TEXT, 0);
        let span = tree.text_spans(h)[1];
        assert_eq!(span.font_weight, 650);
        assert_ne!(span.style_flags & PACKED_TEXT_SPAN_FLAG_ITALIC, 0);
        assert!(measure_node(83, &tree, h) >= 0);

        // Node-level `decoration_style` and `font_variations` (`wght`, `slnt`) also stay on
        // FastText.
        let (tree, h) = rich_text_tree(here_run(), |n| {
            let mut ls = n.layout_style_mut();
            let mut ts = ls.text_style_mut();
            ts.set_text_decoration(layout_rust_proto::TextDecoration::Underline);
            ts.set_decoration_style(TextDecorationStyle::Wavy);
            for (tag, value) in [("wght", 700.0), ("slnt", -10.0)] {
                let mut v = FontVariation::new();
                v.set_tag(tag);
                v.set_value(value);
                ts.font_variations_mut().push(v);
            }
        });
        assert_eq!(tree.subtree_flat_reasons(h) & FLAT_REASON_CLIENT_TEXT, 0);
        let (_, hi) = tree.text_typography(h);
        assert_eq!((hi >> TYPO_HI_FONT_WEIGHT_SHIFT) & TYPO_HI_FONT_WEIGHT_MASK, 700);
        assert_eq!((hi >> TYPO_HI_FONT_STYLE_SHIFT) & TYPO_HI_FONT_STYLE_MASK, 2);
        let dec = here_decoration(84, &tree, h);
        assert_ne!(dec & DECORATION_UNDERLINE, 0);
        assert_eq!((dec >> DECORATION_STYLE_SHIFT) & DECORATION_STYLE_MASK, 5);
    }

    /// A 1,000-row table has ~3,000 text nodes. Measuring all of them in one pass (a full layout or
    /// re-flatten) keeps every one cached for the next pass rather than the cache evicting itself.
    #[test]
    fn a_three_thousand_node_pass_stays_in_the_node_layout_cache() {
        const N: usize = 3000;
        const KEY: i64 = 9_731;
        let mut root = UINode::new();
        root.set_id("rows");
        root.set_type(NodeType::Stack);
        for i in 0..N {
            let mut t = UINode::new();
            t.set_id(format!("t{i}"));
            t.set_type(NodeType::Text);
            t.set_text_value(format!("Row {i}"));
            t.layout_style_mut().text_style_mut().font_size_mut().set_dp(14.0);
            root.children_mut().push(t);
        }
        let mut screen = UIScreen::new();
        screen.set_root(root);
        let tree = UpbNodeTree::from_screen(screen);
        let handles: Vec<i64> = (0..N as u32).map(|n| tree.child(tree.root(), n)).collect();
        for &h in &handles {
            let (lo, hi) = tree.text_typography(h);
            let packed = measure_tree_node_fast_text(
                KEY,
                &tree,
                h,
                lo as i64,
                hi as i64,
                1,
                f32::NAN,
                0,
                2000,
                1.0,
                1.0,
                false,
            );
            assert!(packed >= 0, "{packed}");
        }
        TL_STATE.with(|cell| {
            let st = cell.borrow();
            let cached = handles.iter().filter(|&&h| st.node_entry(&(KEY, h)).is_some()).count();
            assert_eq!(cached, N);
        });
    }

    #[test]
    fn truncation_modes_and_custom_indicator_shape_and_hit_test_in_fast_text() {
        use layout_rust_proto::TextTruncation;
        let long_text = "Alpha Bravo Charlie Delta Echo Foxtrot";
        let build_trunc_node = |mode: TextTruncation, custom_indicator: bool| {
            let mut root = UINode::new();
            root.set_id("trunc");
            root.set_type(NodeType::Text);
            root.set_text_value(long_text);
            {
                let mut ls = root.layout_style_mut();
                let mut ts = ls.text_style_mut();
                ts.font_size_mut().set_dp(16.0);
                ts.set_max_lines(1);
                ts.set_truncation(mode);
            }
            if custom_indicator {
                let mut ind = root.truncation_indicator_mut();
                ind.set_text("…more");
                let mut run = layout_rust_proto::StyledRun::new();
                run.set_start_index(0);
                run.set_length(5);
                run.set_font_color(0xFF0000FF);
                let mut act = layout_rust_proto::Action::new();
                act.set_trigger("onTap");
                run.actions_mut().push(act);
                ind.styled_runs_mut().push(run);
            }
            let mut screen = UIScreen::new();
            screen.set_root(root);
            let tree = UpbNodeTree::from_screen(screen);
            let h = tree.root();
            assert_eq!(tree.subtree_flat_reasons(h) & FLAT_REASON_CLIENT_TEXT, 0);
            (tree, h)
        };

        let measure_constrained = |key: i64, tree: &UpbNodeTree, h: i64, max_w: i32| {
            let (lo, hi) = tree.text_typography(h);
            measure_tree_node_fast_text(
                key,
                tree,
                h,
                lo as i64,
                hi as i64,
                1,
                f32::NAN,
                0,
                max_w,
                1.0,
                1.0,
                false,
            )
        };

        for (idx, mode) in [
            TextTruncation::End,
            TextTruncation::Start,
            TextTruncation::Middle,
            TextTruncation::EndAtWord,
        ]
        .into_iter()
        .enumerate()
        {
            let (tree, h) = build_trunc_node(mode, false);
            let packed = measure_constrained(85 + idx as i64, &tree, h, 140);
            assert!(packed >= 0, "{mode:?}: {packed}");
            let w = ((packed >> 48) & 0x7FFF) as i32;
            assert!(w > 0 && w <= 140, "{mode:?}: w={w}");
        }

        // Custom indicator with a tappable styled run hit-tests to
        // `PACKED_TEXT_SPAN_RUN_REF_INDICATOR | 0`.
        let (tree, h) = build_trunc_node(TextTruncation::EndAtWord, true);
        let packed = measure_constrained(89, &tree, h, 160);
        assert!(packed >= 0, "{packed}");
        let w = ((packed >> 48) & 0x7FFF) as f32;
        let height = ((packed >> 32) & 0xFFFF) as f32;
        let y = height / 2.0;
        // The truncated line fills the offered width (CSS sizes a paragraph that does not fit to
        // its available width), so its glyphs may end short of the box's right edge: the last
        // thing drawn on the line, the first hit scanning in from the right, is the "…more"
        // indicator run.
        let hit_ind = (0..w as i32)
            .rev()
            .map(|x| fast_text_hit_test(89, &tree, h, x as f32 + 0.5, y))
            .find(|&hit| hit != -1);
        assert_eq!(hit_ind, Some(i64::from(PACKED_TEXT_SPAN_RUN_REF_INDICATOR)));
        // Tapping near the left edge hits the unlinked prefix text (-1).
        assert_eq!(fast_text_hit_test(89, &tree, h, 4.0, y), -1);

        // Multi-line string with `\n` under `max_lines = 1`: START keeps only clusters after `\n`
        // and MIDDLE stops at `\n` instead of concatenating lines across the newline.
        let mut nl_node = UINode::new();
        nl_node.set_id("nl_start");
        nl_node.set_type(NodeType::Text);
        nl_node.set_text_value("FirstLineAlpha\nSecondLineOmega");
        {
            let mut ls = nl_node.layout_style_mut();
            let mut ts = ls.text_style_mut();
            ts.font_size_mut().set_dp(14.0);
            ts.set_max_lines(1);
            ts.set_truncation(TextTruncation::Start);
            // Kept as a line break (`white-space: normal` collapses it to a space).
            ts.set_white_space(crate::layout_proto::CssWhiteSpace::PreWrap);
        }
        let mut nl_screen = UIScreen::new();
        nl_screen.set_root(nl_node);
        let nl_tree = UpbNodeTree::from_screen(nl_screen);
        let nl_h = nl_tree.root();
        let nl_packed = measure_constrained(90, &nl_tree, nl_h, 500);
        assert!(nl_packed >= 0);
        TL_STATE.with(|cell| {
            let st = cell.borrow();
            let entry = st.node_cache.get(&(90, nl_h)).expect("cached nl_start");
            let first_line_end = "FirstLineAlpha\n".len() as u32;
            for &cl in entry.layout.clusters.iter() {
                if cl < nl_tree.node(nl_h).unwrap().text_value().len() as u32 {
                    assert!(
                        cl >= first_line_end,
                        "START truncation across newline included first-line cluster {cl}"
                    );
                }
            }
        });

        // RTL paragraph with an LTR custom indicator ("…more"): indicator sits at the visual left
        // of the RTL line while keeping its LTR characters ('m','o','r','e') in left-to-right
        // order.
        {
            let _on = FontFallbackOn::new();
            let mut rtl_root = UINode::new();
            rtl_root.set_id("rtl_ind");
            rtl_root.set_type(NodeType::Text);
            rtl_root.set_text_value("שלום עולם יפה מאוד היום");
            {
                let mut ls = rtl_root.layout_style_mut();
                let mut ts = ls.text_style_mut();
                ts.font_size_mut().set_dp(16.0);
                ts.set_max_lines(1);
                ts.set_truncation(TextTruncation::End);
            }
            let mut ind = rtl_root.truncation_indicator_mut();
            ind.set_text("…more");
            let mut run = layout_rust_proto::StyledRun::new();
            run.set_start_index(0);
            run.set_length(5);
            let mut act = layout_rust_proto::Action::new();
            act.set_trigger("onTap");
            run.actions_mut().push(act);
            ind.styled_runs_mut().push(run);
            let mut rtl_screen = UIScreen::new();
            rtl_screen.set_root(rtl_root);
            let rtl_tree = UpbNodeTree::from_screen(rtl_screen);
            let rtl_h = rtl_tree.root();
            let (rtl_lo, rtl_hi) = rtl_tree.text_typography(rtl_h);
            // An RTL layout: the paragraph direction is the layout direction.
            let rtl_packed = measure_tree_node_fast_text(
                92,
                &rtl_tree,
                rtl_h,
                rtl_lo as i64,
                rtl_hi as i64,
                1,
                f32::NAN,
                0,
                130,
                1.0,
                1.0,
                true,
            );
            assert!(rtl_packed >= 0, "{rtl_packed}");
            let rtl_y = (((rtl_packed >> 32) & 0xFFFF) as f32) * 0.5;
            // In an RTL line, the end-truncation indicator is placed on the visual left.
            let hit_left = fast_text_hit_test(92, &rtl_tree, rtl_h, 6.0, rtl_y);
            assert_eq!(hit_left, i64::from(PACKED_TEXT_SPAN_RUN_REF_INDICATOR));
            TL_STATE.with(|cell| {
                let st = cell.borrow();
                let entry = st.node_cache.get(&(92, rtl_h)).expect("cached rtl_ind");
                let ind_positions: Vec<(u32, f32)> = entry
                    .layout
                    .clusters
                    .iter()
                    .enumerate()
                    .filter(|(_, &c)| (c & CLUSTER_INDICATOR_BIT) != 0)
                    .map(|(idx, &c)| (c & !CLUSTER_INDICATOR_BIT, entry.layout.positions[idx * 2]))
                    .collect();
                // Indicator bytes for 'm' (3), 'o' (4), 'r' (5), 'e' (6) must increase left-to-right.
                let x_for = |b: u32| ind_positions.iter().find(|&&(cb, _)| cb == b).unwrap().1;
                assert!(
                    x_for(3) < x_for(4) && x_for(4) < x_for(5) && x_for(5) < x_for(6),
                    "expected LTR indicator chars in left-to-right order inside RTL line: {ind_positions:?}"
                );
            });
        }
    }

    #[test]
    fn auto_size_shrinks_font_to_fit_max_lines_in_fast_text() {
        let mut root = UINode::new();
        root.set_id("autosize");
        root.set_type(NodeType::Text);
        root.set_text_value("Dynamic headline text that shrinks when narrow");
        {
            let mut ls = root.layout_style_mut();
            let mut ts = ls.text_style_mut();
            ts.font_size_mut().set_dp(24.0);
            ts.set_max_lines(1);
            let mut auto = ts.auto_size_mut();
            auto.min_font_size_mut().set_dp(10.0);
            auto.max_font_size_mut().set_dp(24.0);
            auto.step_mut().set_dp(2.0);
        }
        let mut screen = UIScreen::new();
        screen.set_root(root);
        let tree = UpbNodeTree::from_screen(screen);
        let h = tree.root();
        assert_eq!(tree.subtree_flat_reasons(h) & FLAT_REASON_CLIENT_TEXT, 0);

        let (lo, hi) = tree.text_typography(h);
        // Wide container: picks 24dp.
        let wide = measure_tree_node_fast_text(
            91,
            &tree,
            h,
            lo as i64,
            hi as i64,
            1,
            f32::NAN,
            0,
            2000,
            1.0,
            1.0,
            false,
        );
        assert!(wide >= 0);
        let h_wide = ((wide >> 32) & 0xFFFF) as i32;

        // Minimum intrinsic width (`min_width_px = -1`) after a wide measurement must evaluate at
        // `min_font_size` (10dp) rather than reusing the cached 24dp `node_cache` entry.
        let min_intr = measure_tree_node_fast_text(
            91,
            &tree,
            h,
            lo as i64,
            hi as i64,
            1,
            f32::NAN,
            -1,
            2000,
            1.0,
            1.0,
            false,
        );
        assert!(min_intr >= 0);
        let h_min_intr = ((min_intr >> 32) & 0xFFFF) as i32;
        assert!(
            h_min_intr < h_wide,
            "min_intrinsic_width with auto_size must use min_font_size: h_min={h_min_intr}, h_wide={h_wide}"
        );

        // Narrow container where 24dp overflows 1 line, but 10dp..14dp fits: shrinks font size
        // and line height.
        let narrow = measure_tree_node_fast_text(
            91,
            &tree,
            h,
            lo as i64,
            hi as i64,
            1,
            f32::NAN,
            0,
            260,
            1.0,
            1.0,
            false,
        );
        assert!(narrow >= 0);
        let h_narrow = ((narrow >> 32) & 0xFFFF) as i32;
        assert!(
            h_narrow < h_wide,
            "expected auto-size to shrink: h_narrow={h_narrow}, h_wide={h_wide}"
        );
    }

    #[test]
    fn hit_test_finds_the_run_with_actions_under_a_point() {
        let mut tappable = here_run();
        let mut action = layout_rust_proto::Action::new();
        action.set_trigger("onTap");
        tappable.actions_mut().push(action);
        let (tree, h) = rich_text_tree(tappable, |_| {});
        // The flat host hit-tests runs too, so run actions keep the text flat.
        assert_eq!(tree.subtree_flat_reasons(h) & FLAT_REASON_CLIENT_TEXT, 0);
        // No cached layout yet.
        assert_eq!(fast_text_hit_test(74, &tree, h, 1.0, 1.0), -1);
        let packed = measure_node(74, &tree, h);
        assert!(packed >= 0, "{packed}");
        let width = ((packed >> 48) & 0x7FFF) as f32;
        let height = ((packed >> 32) & 0xFFFF) as f32;
        let y = height / 2.0;
        // "tap here now": "here" is the middle third or so.
        assert_eq!(fast_text_hit_test(74, &tree, h, width * 0.5, y), 1);
        assert_eq!(fast_text_hit_test(74, &tree, h, 1.0, y), -1, "the bold run has no actions");
        assert_eq!(fast_text_hit_test(74, &tree, h, width - 1.0, y), -1);
        assert_eq!(fast_text_hit_test(74, &tree, h, width + 50.0, y), -1, "past the text");
        assert_eq!(fast_text_hit_test(74, &tree, h, f32::NAN, y), -1);
    }

    #[test]
    fn single_line_and_wrapped_measure() {
        let (tree, h) = make_text_tree("Hello FastText HarfBuzz shaper world");
        let packed_single = measure_tree_node_fast_text(
            1,
            &tree,
            h,
            0,
            0,
            i32::MAX,
            f32::NAN,
            0,
            10_000,
            1.0,
            1.0,
            false,
        );
        assert!(packed_single >= 0);
        let w_single = ((packed_single >> 48) & 0x7FFF) as i32;
        let h_single = ((packed_single >> 32) & 0xFFFF) as i32;
        assert!(w_single > 50);
        assert!(h_single >= 16);

        // Cache hit when measured at exact natural width.
        let packed_exact = measure_tree_node_fast_text(
            1,
            &tree,
            h,
            0,
            0,
            i32::MAX,
            f32::NAN,
            w_single,
            w_single,
            1.0,
            1.0,
            false,
        );
        assert_eq!(packed_exact, packed_single);

        // Wrapped measure at narrow width.
        let narrow_w = w_single / 2;
        let packed_wrapped = measure_tree_node_fast_text(
            1,
            &tree,
            h,
            0,
            0,
            i32::MAX,
            f32::NAN,
            0,
            narrow_w,
            1.0,
            1.0,
            false,
        );
        assert!(packed_wrapped >= 0);
        let w_wrapped = ((packed_wrapped >> 48) & 0x7FFF) as i32;
        let h_wrapped = ((packed_wrapped >> 32) & 0xFFFF) as i32;
        assert!(w_wrapped <= narrow_w);
        assert!(h_wrapped > h_single);

        // Max lines = 1 with narrow width truncates with ellipsis and stays single-line height.
        let packed_ell = measure_tree_node_fast_text(
            1,
            &tree,
            h,
            0,
            0,
            1,
            f32::NAN,
            0,
            narrow_w,
            1.0,
            1.0,
            false,
        );
        assert!(packed_ell >= 0);
        let h_ell = ((packed_ell >> 32) & 0xFFFF) as i32;
        assert_eq!(h_ell, h_single);

        let mut runs = vec![0i32; 64];
        let mut glyphs = vec![0i32; 128];
        let mut positions = vec![0.0f32; 256];
        let counts = fetch_node_fast_text_glyphs(1, h, &mut runs, &mut glyphs, &mut positions);
        assert!(counts > 0);
    }

    #[test]
    fn bidi_and_emoji_return_fallback() {
        // Without per-cluster font fallback, RTL text and emoji go to the platform.
        let _off = FontFallbackOff::new();
        let (rtl_tree, rtl_h) = make_text_tree("مرحبا بالعالم");
        assert_eq!(
            measure_tree_node_fast_text(
                2,
                &rtl_tree,
                rtl_h,
                0,
                0,
                i32::MAX,
                f32::NAN,
                0,
                1000,
                1.0,
                1.0,
                false
            ),
            ERR_FALLBACK
        );

        let (emoji_tree, emoji_h) = make_text_tree("Rocket 🚀 launch");
        assert_eq!(
            measure_tree_node_fast_text(
                3,
                &emoji_tree,
                emoji_h,
                0,
                0,
                i32::MAX,
                f32::NAN,
                0,
                1000,
                1.0,
                1.0,
                false
            ),
            ERR_FALLBACK
        );
    }

    /// ICU message arguments arrive wrapped in FSI ... PDI; LRI ... PDI is the same in LTR-only
    /// text. They measure as the bare text (zero-width, like Minikin's hidden default
    /// ignorables). RLI can reorder LTR runs, so it still falls back.
    #[test]
    fn ltr_bidi_isolates_measure_zero_width() {
        // The font-fallback-off path (with fallback on, RTL text is laid out by FastText).
        let _off = FontFallbackOff::new();
        let measure = |key: i64, text: &str| {
            let (tree, h) = make_text_tree(text);
            measure_tree_node_fast_text(
                key,
                &tree,
                h,
                0,
                0,
                i32::MAX,
                f32::NAN,
                0,
                10_000,
                2.0,
                1.0,
                false,
            )
        };
        let bare = measure(40, "You finished 1st");
        assert!(bare >= 0, "{bare}");
        assert_eq!(measure(41, "You finished \u{2068}1\u{2069}st"), bare);
        assert_eq!(measure(42, "You finished \u{2066}1\u{2069}st"), bare);
        assert_eq!(measure(43, "You finished \u{2067}1\u{2069}st"), ERR_FALLBACK);
        assert_eq!(measure(44, "\u{2068}مرحبا\u{2069}"), ERR_FALLBACK);
    }

    /// Turns per-cluster font fallback on for the calling test thread until dropped.
    struct FontFallbackOn;

    impl FontFallbackOn {
        fn new() -> Self {
            set_font_fallback_override_for_test(Some(true));
            Self
        }
    }

    impl Drop for FontFallbackOn {
        fn drop(&mut self) {
            set_font_fallback_override_for_test(None);
        }
    }

    /// Turns per-cluster font fallback off (it is on by default) for the calling test thread
    /// until dropped.
    struct FontFallbackOff;

    impl FontFallbackOff {
        fn new() -> Self {
            set_font_fallback_override_for_test(Some(false));
            Self
        }
    }

    impl Drop for FontFallbackOff {
        fn drop(&mut self) {
            set_font_fallback_override_for_test(None);
        }
    }

    /// Measures `text` (under `language_tag` when not empty): the packed result, and the
    /// `(font_id, glyph_count)` of each positioned run.
    fn measure_runs(key: i64, text: &str, language_tag: &str) -> (i64, Vec<(i32, i32)>) {
        let layout = measure_layout(key, text, language_tag, false, 0);
        (layout.packed, layout.runs)
    }

    struct MeasuredLayout {
        packed: i64,
        /// `(font_id, glyph_count)` of each positioned run.
        runs: Vec<(i32, i32)>,
        /// `(font_id, glyph_id, x)` of each positioned glyph, in drawing order.
        glyphs: Vec<(i32, i32, f32)>,
    }

    /// Measures `text` in a layout of direction `is_rtl`, `width_px` wide (0: its own width).
    fn measure_layout(
        key: i64,
        text: &str,
        language_tag: &str,
        is_rtl: bool,
        width_px: i32,
    ) -> MeasuredLayout {
        let mut root = UINode::new();
        root.set_id("fb");
        root.set_type(NodeType::Text);
        root.set_text_value(text);
        if !language_tag.is_empty() {
            root.set_language_tag(language_tag);
        }
        let mut screen = UIScreen::new();
        screen.set_root(root);
        let tree = UpbNodeTree::from_screen(screen);
        let h = tree.root();
        let packed = measure_tree_node_fast_text(
            key,
            &tree,
            h,
            0,
            0,
            i32::MAX,
            f32::NAN,
            width_px,
            if width_px > 0 { width_px } else { 10_000 },
            2.0,
            1.0,
            is_rtl,
        );
        if packed < 0 {
            return MeasuredLayout { packed, runs: Vec::new(), glyphs: Vec::new() };
        }
        let mut runs = vec![0i32; 64 * INTS_PER_POSITIONED_RUN];
        let mut glyphs = vec![0i32; 512];
        let mut positions = vec![0.0f32; 1024];
        let counts = fetch_node_fast_text_glyphs(key, h, &mut runs, &mut glyphs, &mut positions);
        assert!(counts >= 0, "{text:?}: {counts}");
        let run_count = (counts >> 16) as usize;
        let runs: Vec<(i32, i32)> = (0..run_count)
            .map(|i| (runs[i * INTS_PER_POSITIONED_RUN], runs[i * INTS_PER_POSITIONED_RUN + 6]))
            .collect();
        let mut out_glyphs = Vec::new();
        for &(font_id, count) in &runs {
            for _ in 0..count {
                let i = out_glyphs.len();
                out_glyphs.push((font_id, glyphs[i], positions[2 * i]));
            }
        }
        MeasuredLayout { packed, runs, glyphs: out_glyphs }
    }

    /// The path a resolver face was loaded from.
    fn resolver_face_path(id: i32) -> Option<String> {
        let mgr = font_manager().read().unwrap();
        mgr.resolver_faces.iter().find(|(_, &v)| v == id).map(|(k, _)| k.0.clone())
    }

    /// A color face, or the monochrome Noto Emoji that stands in for one in these tests.
    fn is_emoji_font(id: i32) -> bool {
        font_manager().read().unwrap().font_by_id(id).is_some_and(|f| f.is_color)
            || resolver_face_path(id).is_some_and(|p| p.contains("/NotoEmoji["))
    }

    #[test]
    fn requires_platform_fallback_narrows_to_rtl_and_complex_scripts_with_font_fallback() {
        for text in [
            "Rocket 🚀",
            "❤\u{FE0F}",
            "👨\u{200D}👩\u{200D}👧",
            "🇯🇵",
            "1\u{FE0F}\u{20E3}",
            "שלום",
            "مرحبا",
            "a\u{2067}b\u{2069}",
            "a\u{200F}",
            "a\u{202E}b",
            "\u{FEFB}",
        ] {
            assert!(requires_platform_fallback(text, false), "{text:?}");
            assert!(!requires_platform_fallback(text, true), "{text:?}");
        }
        for text in ["नमस्ते", "ܫܠܡܐ", "ދިވެހި", "ไทย"] {
            assert!(requires_platform_fallback(text, true), "{text:?}");
        }
        assert!(!requires_platform_fallback("日本語 ◀ −→", false));
    }

    #[test]
    fn font_fallback_off_keeps_emoji_on_the_platform() {
        set_font_fallback_override_for_test(Some(false));
        assert_eq!(measure_runs(60, "Rocket 🚀 launch", "").0, ERR_FALLBACK);
        assert_eq!(measure_runs(61, "⬅\u{FE0F} Back", "").0, ERR_FALLBACK);
        assert_eq!(measure_runs(62, "العربية", "").0, ERR_FALLBACK);
        set_font_fallback_override_for_test(None);
    }

    /// The non-ASCII strings of the golden routes (15-17): drawn by FastText with per-cluster
    /// fallback, emoji from the emoji face and Arabic from the Arabic face.
    #[test]
    fn font_fallback_shapes_the_golden_route_strings() {
        let _on = FontFallbackOn::new();
        let mut key = 70;
        for (text, emoji) in [
            ("🏠 Tutorial", true),
            ("◀ Previous", false),
            ("Next ▶", false),
            ("🟢 Online", true),
            ("🔴 Offline", true),
            ("⬅\u{FE0F} Back", true),
            ("Español", false),
            ("日本語", false),
            ("2 − 1 → 1", false),
            ("العربية", false),
        ] {
            key += 1;
            let (packed, runs) = measure_runs(key, text, "");
            assert!(packed >= 0, "{text:?} fell back");
            assert!(!runs.is_empty(), "{text:?}");
            assert_eq!(runs.iter().any(|&(id, _)| is_emoji_font(id)), emoji, "{text:?}: {runs:?}");
        }
        let (_, runs) = measure_runs(90, "العربية", "");
        let path = resolver_face_path(runs[0].0).unwrap_or_default();
        assert!(path.contains("/NotoNaskhArabic["), "{path}");
    }

    /// ZWJ sequences, flags, keycaps and modifiers stay whole in the color emoji face as a single
    /// glyph.
    #[test]
    fn font_fallback_keeps_emoji_sequences_whole() {
        let _on = FontFallbackOn::new();
        for (key, text, glyphs) in [
            (100, "👨\u{200D}👩\u{200D}👧", 1),
            (101, "🇯🇵", 1),
            (102, "1\u{FE0F}\u{20E3}", 1),
            (103, "👍\u{1F3FD}", 1),
            (104, "❤\u{FE0F}", 1),
        ] {
            let (packed, runs) = measure_runs(key, text, "");
            assert!(packed >= 0, "{text:?} fell back");
            assert_eq!(runs.len(), 1, "{text:?}: {runs:?}");
            let (font_id, glyph_count) = runs[0];
            assert!(is_emoji_font(font_id), "{text:?}: {runs:?}");
            assert_eq!(glyph_count, glyphs, "{text:?}: {runs:?}");
        }
    }

    /// VS15 asks for a text face, VS16 for the emoji face.
    #[test]
    fn font_fallback_follows_variation_selectors() {
        let _on = FontFallbackOn::new();
        let (packed, runs) = measure_runs(110, "\u{2600}\u{FE0E}", "");
        assert!(packed >= 0);
        assert!(runs.iter().all(|&(id, _)| !is_emoji_font(id)), "{runs:?}");
        let (packed, runs) = measure_runs(111, "\u{2600}\u{FE0F}", "");
        assert!(packed >= 0);
        assert!(runs.iter().all(|&(id, _)| is_emoji_font(id)), "{runs:?}");
    }

    /// Faces follow the text's locale (its nearest `language_tag`): Han in Japanese text from
    /// the JP face, in Chinese from the SC face.
    #[test]
    fn font_fallback_follows_the_text_locale() {
        let _on = FontFallbackOn::new();
        let (ja, ja_runs) = measure_runs(120, "直角", "ja-JP");
        let (zh, zh_runs) = measure_runs(121, "直角", "zh-CN");
        assert!(ja >= 0 && zh >= 0);
        assert_eq!((ja_runs.len(), zh_runs.len()), (1, 1), "{ja_runs:?} {zh_runs:?}");
        assert_ne!(ja_runs[0].0, zh_runs[0].0, "same face for ja and zh");
        let ja_path = resolver_face_path(ja_runs[0].0).unwrap();
        let zh_path = resolver_face_path(zh_runs[0].0).unwrap();
        assert!(ja_path.contains("/NotoSansJP["), "{ja_path}");
        assert!(zh_path.contains("/NotoSansSC["), "{zh_path}");
    }

    /// Text the primary face draws is unchanged by font fallback.
    #[test]
    fn font_fallback_leaves_covered_text_alone() {
        set_font_fallback_override_for_test(Some(false));
        let off = measure_runs(130, "Hello FastText, déjà vu", "");
        set_font_fallback_override_for_test(Some(true));
        let on = measure_runs(131, "Hello FastText, déjà vu", "");
        set_font_fallback_override_for_test(None);
        assert!(off.0 >= 0);
        assert_eq!(off, on);
    }

    /// `text` as one line in visual order ([`resolve_bidi`] + [`visual_order`]), a glyph per char.
    fn visual_string(text: &str, default_rtl: bool) -> String {
        let Some(bidi) = resolve_bidi(text, default_rtl) else {
            return text.to_string();
        };
        let glyphs: Vec<ShapedGlyph> = text
            .char_indices()
            .map(|(i, _)| ShapedGlyph {
                glyph_id: 1,
                cluster: i as u32,
                x_advance_px: 1.0,
                x_offset_px: 0.0,
                y_offset_px: 0.0,
                font_id: 0,
                size_px: 10.0,
                fg_argb: 0,
                bg_argb: 0,
                decoration_flags: 0,
                grapheme_continuation: false,
            })
            .collect();
        visual_order(&glyphs, Some(&bidi), None, bidi.paragraph_level_at(0))
            .iter()
            .filter_map(|g| text[g.cluster as usize..].chars().next())
            .collect()
    }

    fn reversed(s: &str) -> String {
        s.chars().rev().collect()
    }

    /// Line breaks never split an extended grapheme cluster (UAX #29), and are allowed around
    /// emoji like ideographs but not before closing punctuation.
    #[test]
    fn text_analysis_keeps_grapheme_clusters_whole() {
        let cont = |text: &str| -> Vec<usize> {
            let flags = compute_text_analysis(text);
            text.char_indices()
                .filter(|&(i, _)| flags[i] & BREAK_GRAPHEME_CONT != 0)
                .map(|(i, _)| i)
                .collect()
        };
        let allowed = |text: &str| -> Vec<usize> {
            let flags = compute_text_analysis(text);
            text.char_indices()
                .filter(|&(i, _)| flags[i] & BREAK_MASK == BREAK_ALLOWED)
                .map(|(i, _)| i)
                .collect()
        };
        // Family ZWJ sequence: everything after the first person continues the cluster.
        let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
        assert_eq!(cont(family).len(), 4);
        assert!(allowed(family).is_empty());
        // Two flags: each pair is one cluster; a break is allowed between the flags.
        let flags = "\u{1F1EF}\u{1F1F5}\u{1F1FA}\u{1F1F8}";
        assert_eq!(cont(flags), vec![4, 12]);
        assert_eq!(allowed(flags), vec![8]);
        // Skin-tone modifier, combining mark, Hangul jamo L+V.
        assert_eq!(cont("\u{1F44D}\u{1F3FD}"), vec![4]);
        assert_eq!(cont("e\u{301}"), vec![1]);
        assert_eq!(cont("\u{1100}\u{1161}"), vec![3]);
        // Emoji break like ideographs, but not before '!'; a VS16 doesn't hide the emoji.
        assert_eq!(allowed("a\u{1F600}\u{1F680}!"), vec![1, 5]);
        assert_eq!(allowed("\u{2764}\u{FE0F}\u{1F600}"), vec![6]);
    }

    /// An isolate inside all-LTR text still gets an even non-zero level (ICU reports 2 for
    /// 'b' in "a<RLI>b<PDI>c"); the levels must not collapse to zeros.
    #[test]
    fn bidi_levels_keep_isolate_levels_in_ltr_text() {
        assert_eq!(bidi_levels_utf16("a\u{2067}b\u{2069}c", false)[2], 2);
        assert_eq!(bidi_levels_utf16("abc", false), vec![0, 0, 0]);
    }

    /// UAX #9 visual order: the parity zoo's mixed row, first-strong paragraph direction,
    /// bracket pairs (BD16), isolates, and numbers.
    #[test]
    fn bidi_orders_lines_visually() {
        assert_eq!(
            visual_string("Order #42: שלום world (123) مرحبا!", false),
            format!("Order #42: {} world (123) {}!", reversed("שלום"), reversed("مرحبا"))
        );
        // The layout direction is the paragraph direction (CSS), whatever the first strong
        // character: Hebrew first in an LTR layout stays at the start of an LTR paragraph.
        assert_eq!(visual_string("שלום world", false), format!("{} world", reversed("שלום")));
        assert_eq!(visual_string("world שלום", true), format!("{} world", reversed("שלום")));
        assert_eq!(
            visual_string("abc (שלום) def", false),
            format!("abc ({}) def", reversed("שלום"))
        );
        // Numbers after RTL text: the neutral space takes the RTL direction.
        assert_eq!(visual_string("abc שלום 123", false), format!("abc 123 {}", reversed("שלום")));
        // LTR text in an RTL isolate keeps its order.
        assert_eq!(visual_string("a\u{2067}bc\u{2069}d", false), "a\u{2067}bc\u{2069}d");
        // Hebrew in an RTL isolate inside LTR text; the isolate controls stay in place.
        assert_eq!(
            visual_string("a \u{2067}אב\u{2069} c", false),
            format!("a \u{2067}{}\u{2069} c", reversed("אב"))
        );
        // So does a paragraph without strong characters.
        assert!(resolve_bidi("", false).is_none());
        assert!(resolve_bidi("", true).is_none());
        assert_eq!(visual_string("", true), "");
        assert_eq!(visual_string("123", true), "123");
        assert_eq!(resolve_bidi("123", true).map(|b| b.paragraph_level_at(0)), Some(1));
        assert_eq!(resolve_bidi("Hello, world", true).map(|b| b.paragraph_level_at(0)), Some(1));
        assert!(resolve_bidi("déjà vu", false).is_none());
        // Every paragraph takes the layout direction.
        let bidi = resolve_bidi("abc\nשלום", false).unwrap();
        assert_eq!((bidi.paragraph_level_at(0), bidi.paragraph_level_at(4)), (0, 0));
        let bidi = resolve_bidi("abc\nשלום", true).unwrap();
        assert_eq!((bidi.paragraph_level_at(0), bidi.paragraph_level_at(4)), (1, 1));
    }

    /// The glyph `font_id` maps `c` to.
    fn glyph_index(font_id: i32, c: char) -> i32 {
        let mgr = font_manager().read().unwrap();
        let face = mgr.font_by_id(font_id).and_then(|f| f.face.as_ref()).expect("face");
        face.as_ref().glyph_index(c).map_or(0, |g| i32::from(g.0))
    }

    /// RTL words are shaped right to left and drawn in visual order: a Hebrew word's first letter
    /// is its rightmost glyph, and Arabic letters join (no isolated forms).
    #[test]
    fn font_fallback_draws_rtl_text_right_to_left() {
        let _on = FontFallbackOn::new();
        let hebrew = measure_layout(140, "שלום", "", false, 0);
        assert!(hebrew.packed >= 0, "fell back");
        let font = hebrew.glyphs[0].0;
        assert!(resolver_face_path(font).unwrap_or_default().contains("/NotoSansHebrew["));
        let x_of = |layout: &MeasuredLayout, gid: i32| {
            layout.glyphs.iter().find(|g| g.1 == gid).map(|g| g.2).expect("glyph")
        };
        assert!(x_of(&hebrew, glyph_index(font, 'ש')) > x_of(&hebrew, glyph_index(font, 'ם')));

        let arabic = measure_layout(141, "ببب", "", false, 0);
        assert!(arabic.packed >= 0, "fell back");
        let isolated = glyph_index(arabic.glyphs[0].0, 'ب');
        // Noto Naskh draws each beh as a dotless base plus a dot mark: three different joined
        // bases (initial, medial, final), none the isolated form.
        let ids: std::collections::BTreeSet<i32> = arabic.glyphs.iter().map(|g| g.1).collect();
        assert!(ids.len() >= 3, "{:?}", arabic.glyphs);
        assert!(arabic.glyphs.iter().all(|g| g.1 != isolated), "{:?}", arabic.glyphs);

        // "abc 123 םולש": Latin, then the number, then the Hebrew word right to left.
        let mixed = measure_layout(142, "abc שלום 123", "", false, 0);
        assert!(mixed.packed >= 0, "fell back");
        let latin = mixed.glyphs[0].0;
        let hebrew_font = mixed.glyphs.iter().find(|g| g.0 != latin).expect("Hebrew run").0;
        let a = x_of(&mixed, glyph_index(latin, 'a'));
        let one = x_of(&mixed, glyph_index(latin, '1'));
        let shin = x_of(&mixed, glyph_index(hebrew_font, 'ש'));
        let final_mem = x_of(&mixed, glyph_index(hebrew_font, 'ם'));
        assert!(a < one && one < final_mem && final_mem < shin, "{a} {one} {final_mem} {shin}");

        let empty_rtl = measure_layout(143, "", "", true, 0);
        assert!(empty_rtl.packed >= 0 && empty_rtl.glyphs.is_empty());
    }

    /// Lines partly drawn in a fallback face keep the Compose line height: StaticLayout merges
    /// fallback extents before LineHeightStyleSpan forces ceil(lineHeight).
    #[test]
    fn font_fallback_keeps_the_line_height_on_fallback_lines() {
        let _on = FontFallbackOn::new();
        let height = |packed: i64| ((packed >> 32) & 0xFFFF) as i32;
        let latin = measure_layout(160, "abc\nab\nhello", "", false, 1000);
        let mixed = measure_layout(161, "abc אב\nא ab\nhello", "", false, 1000);
        assert!(latin.packed >= 0 && mixed.packed >= 0, "fell back");
        assert_eq!(height(mixed.packed), height(latin.packed));
    }

    /// A line aligns (`text-align: start`) by the layout direction, as in CSS: Hebrew text to the
    /// left of an LTR layout, Latin text to the right of an RTL one.
    #[test]
    fn font_fallback_aligns_by_the_layout_direction() {
        let _on = FontFallbackOn::new();
        let hebrew = measure_layout(150, "שלום", "", false, 1000);
        assert!(hebrew.packed >= 0, "fell back");
        assert!(hebrew.glyphs.iter().all(|g| g.2 < 500.0), "{:?}", hebrew.glyphs);
        let latin = measure_layout(151, "Hello", "", true, 1000);
        assert!(latin.packed >= 0, "fell back");
        assert!(latin.glyphs.iter().all(|g| g.2 > 500.0), "{:?}", latin.glyphs);
        // Neutral text follows the layout direction.
        let digits = measure_layout(152, "123", "", true, 1000);
        assert!(digits.glyphs.iter().all(|g| g.2 > 500.0), "{:?}", digits.glyphs);
    }

    #[test]
    fn solver_short_circuits_text_leaf_measure_and_baseline_without_bridge_upcalls() {
        use crate::computed::NoTokens;
        use crate::layout_ffi::{layout_solve, HostFailure, LayoutEnv, MeasureBridge};
        use aether_layout_solver::{
            record::{HEADER_LEN, RECORD_LEN},
            LayoutInput, Size, WireInput,
        };

        struct PanickingBridge {
            measures: usize,
            baselines: usize,
        }
        impl MeasureBridge for PanickingBridge {
            fn measure(
                &mut self,
                _child: usize,
                _input: &WireInput,
            ) -> Result<Size<f32>, HostFailure> {
                self.measures += 1;
                Err(HostFailure)
            }
            fn baseline(
                &mut self,
                _child: usize,
                _size: Size<f32>,
            ) -> Result<Option<f32>, HostFailure> {
                self.baselines += 1;
                Err(HostFailure)
            }
        }

        let mut screen = UIScreen::new();
        let mut row = UINode::new();
        row.set_id("row");
        row.set_type(NodeType::Stack);
        row.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Horizontal);
        row.layout_style_mut().set_align_items(layout_rust_proto::CssAlign::Baseline);

        let mut t1 = UINode::new();
        t1.set_id("t1");
        t1.set_type(NodeType::Text);
        t1.set_text_value("Headline");
        t1.layout_style_mut().text_style_mut().font_size_mut().set_dp(24.0);

        let mut t2 = UINode::new();
        t2.set_id("t2");
        t2.set_type(NodeType::Text);
        t2.set_text_value("Subtitle");
        t2.layout_style_mut().text_style_mut().font_size_mut().set_dp(12.0);

        row.children_mut().push(t1);
        row.children_mut().push(t2);
        screen.set_root(row);

        let tree = UpbNodeTree::from_screen(screen);
        let row_h = tree.root();
        let t1_h = tree.find_by_id("t1");
        let t2_h = tree.find_by_id("t2");

        let mut env = LayoutEnv::default();
        env.fast_text_ctx = Some(FastTextSolveContext {
            viewport_key: 42,
            density_bits: 2.0f32.to_bits(),
            font_scale_bits: 1.0f32.to_bits(),
            native_text_parity: false,
        });
        let input =
            LayoutInput::from_ffi(360.0, 360.0, 640.0, 640.0, 0, 360.0, 640.0).unwrap().to_wire();
        let mut bridge = PanickingBridge { measures: 0, baselines: 0 };
        let mut out = vec![0.0f32; HEADER_LEN + 2 * RECORD_LEN];
        let records = layout_solve(&tree, &env, &NoTokens, row_h, &input, &mut bridge, &mut out);
        assert_eq!(records, 2);
        assert_eq!(bridge.measures, 0, "solver must measure TEXT leaves directly in Rust");
        assert_eq!(bridge.baselines, 0, "solver must baseline-align TEXT leaves directly in Rust");

        let t1_y = out[HEADER_LEN + 1];
        let t2_y = out[HEADER_LEN + RECORD_LEN + 1];
        assert!(
            t2_y > t1_y,
            "smaller text in baseline-aligned row is pushed down: t1_y={t1_y}, t2_y={t2_y}"
        );

        // Verify that node_cache was populated during the solver pass and updates base_fg_argb
        // on a subsequent resolved-color hit without re-shaping.
        let (raw_lo, raw_hi) = tree.text_typography(t1_h);
        let themed_lo = (raw_lo & 0xFFFF_FFFF) | ((0xFF112233u64) << 32);
        let themed_hi = (raw_hi & !(TYPO_HI_COLOR_KIND_MASK << TYPO_HI_COLOR_KIND_SHIFT))
            | (1u64 << TYPO_HI_COLOR_KIND_SHIFT);
        let t1_w_px = (out[HEADER_LEN + 2] * 2.0).round() as i32;
        let packed = measure_tree_node_fast_text(
            42,
            &tree,
            t1_h,
            themed_lo as i64,
            themed_hi as i64,
            i32::MAX,
            f32::NAN,
            t1_w_px,
            t1_w_px,
            2.0,
            1.0,
            false,
        );
        assert!(packed >= 0);
        let mut runs = vec![0i32; 32];
        let mut glyphs = vec![0i32; 64];
        let mut positions = vec![0.0f32; 128];
        let counts = fetch_node_fast_text_glyphs(42, t1_h, &mut runs, &mut glyphs, &mut positions);
        assert!(counts > 0);
        assert_eq!(runs[2], 0xFF112233u32 as i32);
        let counts2 = fetch_node_fast_text_glyphs(42, t2_h, &mut runs, &mut glyphs, &mut positions);
        assert!(counts2 > 0);
    }

    /// The CBDT strike rule: the smallest strike at or above the size, else the largest; none
    /// for outline faces.
    #[test]
    fn bitmap_strike_selection_prefers_the_smallest_strike_above_the_size() {
        assert_eq!(select_bitmap_strike_ppem(&[0; MAX_BITMAP_STRIKES], 16.0), 0);
        assert_eq!(select_bitmap_strike_ppem(&[109, 0, 0], 16.0), 109);
        assert_eq!(select_bitmap_strike_ppem(&[109, 0, 0], 300.0), 109);
        assert_eq!(select_bitmap_strike_ppem(&[20, 40, 136, 0], 33.0), 40);
        assert_eq!(select_bitmap_strike_ppem(&[20, 40, 136, 0], 40.0), 40);
        assert_eq!(select_bitmap_strike_ppem(&[136, 20, 40, 0], 12.0), 20);
        assert_eq!(select_bitmap_strike_ppem(&[20, 40, 0], 41.0), 40);
    }

    /// Outline faces (including the monochrome emoji face) have no strikes, and resolver faces
    /// report the file the host builds its platform font from.
    #[test]
    fn resolver_faces_report_their_font_file() {
        let _on = FontFallbackOn::new();
        let (packed, runs) = measure_runs(300, "Go 🚀", "");
        assert!(packed >= 0);
        let emoji = runs.iter().find(|&&(id, _)| is_emoji_font(id)).expect("an emoji run").0;
        let (path, ttc_index, weight, italic) = font_file_info(emoji).expect("file info");
        assert!(path.contains("NotoColorEmoji") || path.contains("/NotoEmoji["), "{path}");
        assert_eq!((ttc_index, weight, italic), (0, 400, false));
        let mgr = font_manager().read().unwrap();
        assert!(mgr
            .fonts
            .iter()
            .filter(|f| !f.is_color)
            .all(|f| f.bitmap_strike_ppems == [0; MAX_BITMAP_STRIKES]));
        assert!(mgr.fonts.iter().filter(|f| f.is_color).all(|f| f.bitmap_strike_ppems[0] == 109));
        drop(mgr);
        assert_eq!(font_file_info(-1), None);
        assert_eq!(font_file_info(100_000), None);
        assert!(!install_platform_font_fallback_resolver(), "AFontMatcher is Android only");
    }

    #[test]
    fn lazy_primary_font_resolution_loads_styles_on_demand() {
        let root = hermetic_runfiles_root().expect("hermetic test fonts");
        let base_path = root.join(HERMETIC_PRIMARY_FONTS[0].0);
        let mut mgr = FontManager::new();
        let base_id = mgr.register_font(&base_path.to_string_lossy(), 0, 1, 400, false, false);
        assert_eq!(base_id, 0);
        assert_eq!(mgr.fonts.len(), 1);
        assert!(mgr.has_primary_style_or_probed(1, 400, false));
        assert!(!mgr.has_primary_style_or_probed(1, 700, false));
        assert!(!mgr.has_primary_style_or_probed(1, 500, false));
        assert!(!mgr.has_primary_style_or_probed(1, 400, true));

        let mut missing = Vec::new();
        let _ = build_style_slices(
            &mgr,
            "Bold label",
            1,
            700,
            false,
            16.0,
            0.0,
            -1,
            0,
            &[],
            &[],
            1.0,
            1.0,
            &mut missing,
        )
        .expect("slices");
        assert_eq!(missing, vec![(1, 700, false)]);

        let bold_id = mgr.ensure_primary_font(1, 700, false);
        assert_eq!(bold_id, 1);
        assert_eq!(mgr.fonts.len(), 2);
        assert!(mgr.has_primary_style_or_probed(1, 700, false));
        assert_eq!(mgr.select_font(1, 700, false).map(|f| f.font_id), Some(bold_id));

        let medium_id = mgr.ensure_primary_font(1, 500, false);
        assert_eq!(medium_id, 2);
        let italic_id = mgr.ensure_primary_font(1, 400, true);
        assert_eq!(italic_id, 3);
        assert_eq!(mgr.fonts.len(), 4);
        assert_eq!(mgr.select_font(1, 500, false).map(|f| f.font_id), Some(medium_id));
        assert_eq!(mgr.select_font(1, 400, true).map(|f| f.font_id), Some(italic_id));
    }

    #[test]
    fn static_fallback_font_emits_fake_bold_decoration_flag_for_bold_text() {
        let _on = FontFallbackOn::new();
        let root = hermetic_runfiles_root().expect("hermetic test fonts");
        let symbols2_path = root.join("NotoSansSymbols2-Regular.ttf");
        let symbols_var_path = root.join("NotoSansSymbols[wght].ttf");
        let mut mgr = FontManager::new();
        let static_loaded = mgr
            .load_font(&symbols2_path.to_string_lossy(), 0, 10, 0, 700, false, true, true)
            .expect("NotoSansSymbols2-Regular");
        assert_eq!(static_loaded.weight, 700);
        assert_eq!(static_loaded.effective_weight, 400);
        assert!(static_loaded.needs_synthetic_bold());

        let var_loaded = mgr
            .load_font(&symbols_var_path.to_string_lossy(), 0, 11, 0, 700, false, true, true)
            .expect("NotoSansSymbols[wght]");
        assert_eq!(var_loaded.effective_weight, 700);
        assert!(!var_loaded.needs_synthetic_bold());

        // U+2B60 (LEFTWARDS TRIANGLE-HEADED ARROW, `⭠`) is in static `NotoSansSymbols2-Regular.ttf`
        // and not in `Roboto-Bold.ttf` or variable `NotoSansSymbols[wght].ttf`.
        let mut screen = UIScreen::new();
        let mut col = UINode::new();
        col.set_id("root");
        col.set_type(NodeType::Stack);

        let mut bold_node = UINode::new();
        bold_node.set_id("bold_sym");
        bold_node.set_type(NodeType::Text);
        bold_node.set_text_value("Go ⭠");
        bold_node.layout_style_mut().text_style_mut().set_font_weight(700);
        bold_node.layout_style_mut().text_style_mut().font_size_mut().set_dp(14.0);

        let mut reg_node = UINode::new();
        reg_node.set_id("reg_sym");
        reg_node.set_type(NodeType::Text);
        reg_node.set_text_value("Go ⭠");
        reg_node.layout_style_mut().text_style_mut().set_font_weight(400);
        reg_node.layout_style_mut().text_style_mut().font_size_mut().set_dp(14.0);

        col.children_mut().push(bold_node);
        col.children_mut().push(reg_node);
        screen.set_root(col);

        let tree = UpbNodeTree::from_screen(screen);
        let bold_h = tree.find_by_id("bold_sym");
        let reg_h = tree.find_by_id("reg_sym");

        let (bold_lo, bold_hi) = tree.text_typography(bold_h);
        let packed_bold = measure_tree_node_fast_text(
            777,
            &tree,
            bold_h,
            bold_lo as i64,
            bold_hi as i64,
            i32::MAX,
            f32::NAN,
            0,
            1000,
            2.0,
            1.0,
            false,
        );
        assert!(packed_bold >= 0);
        let mut runs = vec![0i32; 40];
        let mut glyphs = vec![0i32; 64];
        let mut positions = vec![0.0f32; 128];
        let counts =
            fetch_node_fast_text_glyphs(777, bold_h, &mut runs, &mut glyphs, &mut positions);
        let run_count = ((counts as u32) >> 16) as usize;
        assert_eq!(run_count, 2, "expected Latin bold run + fallback symbol run");
        // Run 0 ("Go ") uses Roboto-Bold (native weight 700): no fake bold.
        assert_eq!(runs[4] & DECORATION_FAKE_BOLD, 0);
        // Run 1 ("⭠") uses static NotoSansSymbols2-Regular (native weight 400): fake bold set.
        assert_ne!(runs[10 + 4] & DECORATION_FAKE_BOLD, 0);

        let (reg_lo, reg_hi) = tree.text_typography(reg_h);
        let packed_reg = measure_tree_node_fast_text(
            777,
            &tree,
            reg_h,
            reg_lo as i64,
            reg_hi as i64,
            i32::MAX,
            f32::NAN,
            0,
            1000,
            2.0,
            1.0,
            false,
        );
        assert!(packed_reg >= 0);
        let reg_counts =
            fetch_node_fast_text_glyphs(777, reg_h, &mut runs, &mut glyphs, &mut positions);
        let reg_run_count = ((reg_counts as u32) >> 16) as usize;
        assert_eq!(reg_run_count, 2);
        assert_eq!(runs[4] & DECORATION_FAKE_BOLD, 0);
        assert_eq!(runs[10 + 4] & DECORATION_FAKE_BOLD, 0);
    }

    #[test]
    fn test_vertical_arrows_fallback_when_absent_from_preferred_cmap_subtable() {
        let _on = FontFallbackOn::new();
        ensure_headless_fonts();

        // U+2191 ('↑') and U+2193 ('↓') exist in Roboto's (PlatformId::Unicode, 3) cmap subtable
        // but are absent from Roboto's (PlatformId::Windows, 10) subtable that rustybuzz selects.
        // FastText must recognize that Roboto's active shaper subtable does not cover them and
        // fall back to NotoSansMath / NotoSansSymbols instead of failing with ERR_FALLBACK (-1).
        for (idx, label) in ["+12.4% ↑", "-5.2% ↓", "+0.01% ↑"].iter().enumerate() {
            let mut screen = UINode::new();
            screen.set_id("root");
            screen.set_type(NodeType::Text);
            screen.set_text_value(*label);
            screen.layout_style_mut().text_style_mut().font_size_mut().set_dp(12.0);
            let mut s = UIScreen::new();
            s.set_root(screen);
            let tree = UpbNodeTree::from_screen(s);
            let h = tree.find_by_id("root");
            let (lo, hi) = tree.text_typography(h);
            let packed = measure_tree_node_fast_text(
                800 + idx as i64,
                &tree,
                h,
                lo as i64,
                hi as i64,
                i32::MAX,
                f32::NAN,
                0,
                1000,
                1.0,
                1.0,
                false,
            );
            assert!(packed > 0, "expected positive size for '{label}', got {packed}");
            let w_px = ((packed as u64) >> 32) as i32;
            let h_px = (packed as u64 & 0xFFFF_FFFF) as i32;
            assert!(w_px > 20 && h_px > 8, "unexpected dimensions {w_px}x{h_px} for '{label}'");
        }
    }
    /// Every fallback face ships either with the primary faces or in exactly one font pack, so a
    /// release (`tools/package_distribution.py`) never drops a face the renderer looks for.
    #[test]
    fn font_packs_partition_the_fallback_faces() {
        for face in HERMETIC_FALLBACK_FONTS {
            let primary = HERMETIC_PRIMARY_FONTS.iter().any(|(p, ..)| p == face);
            let packs = FONT_PACKS.iter().filter(|(_, files)| files.contains(face)).count();
            assert!(
                (primary && packs == 0) || (!primary && packs == 1),
                "{face}: primary={primary}, in {packs} pack(s)"
            );
        }
        for (name, files) in FONT_PACKS {
            for f in *files {
                assert!(
                    HERMETIC_FALLBACK_FONTS.contains(f),
                    "pack {name}: {f} is not a fallback face"
                );
            }
        }
    }

    #[test]
    fn missing_clusters_name_the_font_pack_that_draws_them() {
        let _ = take_missing_font_packs();
        note_missing_cluster("a");
        assert!(take_missing_font_packs().is_empty());
        note_missing_cluster("\u{4F60}");
        note_missing_cluster("\u{1F600}");
        note_missing_cluster("\u{05D0}");
        note_missing_cluster("\u{AC00}");
        let packs = take_missing_font_packs();
        for want in ["cjk", "emoji", "rtl"] {
            assert!(packs.contains(&want), "{want} missing from {packs:?}");
        }
    }

    #[test]
    fn fonts_dir_env_points_at_an_installed_font_tree() {
        let dir = std::env::temp_dir().join(format!("aether_fonts_env_{}", std::process::id()));
        let probe = dir.join(HERMETIC_PRIMARY_FONTS[0].0);
        std::fs::create_dir_all(probe.parent().unwrap()).unwrap();
        std::fs::write(&probe, b"not a real font").unwrap();
        let found = fonts_dir_from_env(Some(dir.clone().into_os_string()));
        let empty = fonts_dir_from_env(Some(std::ffi::OsString::new()));
        let elsewhere = fonts_dir_from_env(Some(dir.join("nope").into_os_string()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(found.as_deref(), Some(dir.as_path()));
        assert_eq!(empty, None);
        assert_eq!(elsewhere, None);
    }
}
