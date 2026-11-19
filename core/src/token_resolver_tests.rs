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

//! Unit tests for `CoreTokenResolver`, `CoreStyleTable`, and native asset delivery.

use super::*;

#[cfg(test)]
pub(crate) mod style_table_tests {
    use super::*;
    use layout_rust_proto::{
        AnimationConfig, DesignToken, DesignTokens, LayoutStyle, StyleCase, StyleSet, StyleSwitch,
        StyleTable, UINode,
    };

    fn content_box(width: f32, pad: f32, border: f32) -> LayoutStyle {
        let mut ls = LayoutStyle::new();
        ls.set_box_sizing(proto::BoxSizing::ContentBox);
        ls.width_mut().set_dp(width);
        ls.max_height_mut().set_dp(width);
        ls.padding_mut().left_mut().set_dp(pad);
        ls.padding_mut().right_mut().set_dp(pad);
        ls.padding_mut().top_mut().set_dp(pad);
        ls.border_mut().set_width(border);
        ls.border_mut().set_style(proto::BorderStyle::Solid);
        ls
    }

    #[test]
    fn unknown_color_token_takes_its_var_fallback() {
        let mut ls = LayoutStyle::new();
        let fb = aether_style_kv::parse_color_value("var(--zz-no-such-token, #ff0000)").unwrap();
        ls.text_style_mut().set_color(fb.clone());
        // Without a loaded token bundle, `--primary` is also unknown and takes its fallback.
        ls.set_background_color(
            aether_style_kv::parse_color_value("var(--primary, #ff0000)").unwrap(),
        );
        // A chain: the first fallback is unknown too.
        ls.border_mut().set_color(
            aether_style_kv::parse_color_value("var(--zz-a, var(--zz-b, #00ff00))").unwrap(),
        );
        resolve_layout_style_tokens_in_place(ls.as_mut());
        assert_eq!(ls.text_style().color().argb(), 0xFFFF0000);
        assert!(!ls.text_style().color().has_fallback());
        assert_eq!(ls.background_color().argb(), 0xFFFF0000);
        assert!(!ls.background_color().has_fallback());
        assert_eq!(ls.border().color().argb(), 0xFF00FF00);

        assert_eq!(resolve_color_value_or_fallback(fb.as_view()), Some(0xFFFF0000));
        let none = aether_style_kv::parse_color_value("var(--zz-no-such-token)").unwrap();
        assert_eq!(resolve_color_value_or_fallback(none.as_view()), None);
    }

    #[test]
    fn content_box_folds_into_border_box_when_every_length_is_dp() {
        let mut ls = content_box(100.0, 8.0, 2.0);
        fold_content_box(&mut ls);
        assert_eq!(ls.box_sizing(), proto::BoxSizing::BorderBox);
        assert_eq!(ls.width().dp(), 100.0 + 16.0 + 4.0);
        // Vertical: top padding only, plus both borders.
        assert_eq!(ls.max_height().dp(), 100.0 + 8.0 + 4.0);
        assert!(!ls.has_height());
    }

    #[test]
    fn content_box_stays_for_lengths_only_layout_can_resolve() {
        let mut pct = content_box(100.0, 8.0, 0.0);
        pct.width_mut().set_percentage(0.5);
        let mut token = content_box(100.0, 8.0, 0.0);
        token.padding_mut().left_mut().set_token_key("space-4");
        let mut logical = content_box(100.0, 8.0, 0.0);
        logical.padding_mut().start_mut().set_dp(4.0);
        let mut ratio = content_box(100.0, 8.0, 0.0);
        ratio.set_aspect_ratio(1.5);
        for mut ls in [pct, token, logical, ratio] {
            let before = ls.clone();
            fold_content_box(&mut ls);
            assert_eq!(ls.box_sizing(), proto::BoxSizing::ContentBox);
            assert_eq!(ls.serialize().unwrap(), before.serialize().unwrap());
        }
    }

    #[test]
    fn list_style_type_drives_the_list_marker() {
        let mut ul = LayoutStyle::new();
        ul.set_list_style_type(proto::ListStyleType::Square);
        let t = table(vec![(vec![ul], 0)]);
        let mut node = UINode::new();
        node.set_style(1);
        node.list_marker_mut().set_style(proto::ListMarkerStyle::Disc);
        assert!(t.apply_style_to_node(node.as_mut()));
        assert_eq!(node.list_marker().style(), proto::ListMarkerStyle::Square);

        let t = table(vec![(vec![LayoutStyle::new()], 0)]);
        let mut node = UINode::new();
        node.set_style(1);
        node.list_marker_mut().set_style(proto::ListMarkerStyle::LowerRoman);
        assert!(t.apply_style_to_node(node.as_mut()));
        assert_eq!(
            node.list_marker().style(),
            proto::ListMarkerStyle::LowerRoman,
            "no list-style-type keeps the HTML attribute"
        );
    }

    /// A table whose sets are `(combos, interaction_states)`; each combo's whole style goes in its
    /// own layout facet (a facet is a `LayoutStyle` field subset, and the core only concatenates).
    fn table(sets: Vec<(Vec<LayoutStyle>, u32)>) -> CoreStyleTable {
        let mut t = StyleTable::new();
        t.set_styles_hash("h1");
        for (combos, states) in sets {
            let mut set = StyleSet::new();
            for c in combos {
                t.layouts_mut().push(proto::LayoutFacet::parse(&c.serialize().unwrap()).unwrap());
                let mut r = proto::StyleRef::new();
                r.set_layout(t.layouts().len() as u32);
                set.combos_mut().push(r);
            }
            set.set_interaction_states(states);
            t.sets_mut().push(set);
        }
        let mut core = CoreStyleTable::new();
        core.load_table(t);
        core
    }

    fn opacity(v: f32) -> LayoutStyle {
        let mut s = LayoutStyle::new();
        s.set_opacity(v);
        s
    }

    #[test]
    fn selection_drops_the_node_style_for_the_shared_one() {
        let core = table(vec![(vec![opacity(0.5)], 0)]);
        let mut node = UINode::new();
        node.set_style(1);
        node.layout_style_mut().set_opacity(0.9);
        node.applied_style_overrides_mut().push(proto::StyleField::Opacity);
        assert!(core.apply_style_to_node(node.as_mut()));
        assert_eq!(node.style(), 1);
        assert!(!node.has_layout_style(), "renderers read the set's shared style");
        assert!(node.applied_style_overrides().is_empty());
        assert_eq!(core.materialize(1, 0).unwrap().opacity(), 0.5);
    }

    #[test]
    fn set_zero_leaves_the_node_alone() {
        let core = table(vec![(vec![opacity(0.5)], 0)]);
        let mut node = UINode::new();
        node.layout_style_mut().set_opacity(0.9);
        assert!(!core.apply_style_to_node(node.as_mut()));
        assert_eq!(node.layout_style().opacity(), 0.9);
    }

    #[test]
    fn hover_and_pressed_combos_are_materialized_per_state() {
        // States hover|pressed: combo 1 = hover, 2 = pressed, 3 = both.
        let core = table(vec![(
            vec![opacity(0.1), opacity(0.2), opacity(0.3), opacity(0.4)],
            STYLE_STATE_HOVER | STYLE_STATE_PRESSED,
        )]);
        assert!(core.defines_state(1, STYLE_STATE_HOVER));
        assert_eq!(core.materialize(1, 0).unwrap().opacity(), 0.1);
        assert_eq!(core.materialize_state(1, STYLE_STATE_HOVER).unwrap().opacity(), 0.2);
        assert_eq!(core.materialize_state(1, STYLE_STATE_PRESSED).unwrap().opacity(), 0.3);

        let base_only = table(vec![(vec![opacity(0.1)], 0)]);
        assert!(!base_only.defines_state(1, STYLE_STATE_HOVER));
        assert!(base_only.materialize_state(1, STYLE_STATE_PRESSED).is_none());
    }

    #[test]
    fn combo_index_skips_states_the_set_does_not_define() {
        // focus|pressed: pressed alone is combo 2.
        assert_eq!(combo_index_of(1 | STYLE_STATE_PRESSED, STYLE_STATE_PRESSED), Some(2));
        assert_eq!(combo_index_of(STYLE_STATE_PRESSED, STYLE_STATE_PRESSED), Some(1));
        assert_eq!(combo_index_of(STYLE_STATE_PRESSED, STYLE_STATE_HOVER), None);
    }

    #[test]
    fn style_switch_selects_by_live_classes_and_flags() {
        let core =
            table(vec![(vec![opacity(0.1)], 0), (vec![opacity(0.2)], 0), (vec![opacity(0.3)], 0)]);
        let mut switch = StyleSwitch::new();
        for (key, id) in [("a|", 1), ("a b|", 2), ("a|disabled", 3)] {
            let mut c = StyleCase::new();
            c.set_key(key);
            c.set_style(id);
            switch.cases_mut().push(c);
        }
        let mut node = UINode::new();
        node.set_style(1);
        node.set_style_switch(switch);
        node.class_selectors_mut().push("b");
        node.class_selectors_mut().push(".a");
        assert!(core.apply_style_to_node(node.as_mut()));
        assert_eq!(node.style(), 2);

        node.class_selectors_mut().clear();
        node.class_selectors_mut().push("a");
        node.set_disabled(true);
        core.apply_style_to_node(node.as_mut());
        assert_eq!(node.style(), 3);

        // A class no case lists (one no rule names, which the linker did not enumerate)
        // does not hide the case of the others.
        node.class_selectors_mut().push("zzz");
        core.apply_style_to_node(node.as_mut());
        assert_eq!(node.style(), 3);

        // No case matches: the static set, though `style` names the previous case.
        node.class_selectors_mut().push("b");
        core.apply_style_to_node(node.as_mut());
        assert_eq!(node.style(), 1);
    }

    #[test]
    fn style_switch_includes_builtin_size_classes() {
        let core =
            table(vec![(vec![opacity(0.1)], 0), (vec![opacity(0.2)], 0), (vec![opacity(0.3)], 0)]);
        // A sized Button (`size: Sm`, `.ae-doc-hamburger`) whose StyleSwitch keys include the
        // linker-injected `ae-button-sm` built-in class alongside media-query class `__ae_m0`.
        let mut btn_switch = StyleSwitch::new();
        for (key, id) in
            [("ae-button-sm ae-doc-hamburger|", 1), ("__ae_m0 ae-button-sm ae-doc-hamburger|", 2)]
        {
            let mut c = StyleCase::new();
            c.set_key(key);
            c.set_style(id);
            btn_switch.cases_mut().push(c);
        }
        let mut btn = UINode::new();
        btn.set_type(proto::NodeType::Button);
        btn.set_size(proto::ComponentSize::Sm);
        btn.set_style(1);
        btn.set_style_switch(btn_switch);
        btn.class_selectors_mut().push("ae-doc-hamburger");
        btn.class_selectors_mut().push("__ae_m0");
        assert!(core.apply_style_to_node(btn.as_mut()));
        assert_eq!(btn.style(), 2);

        // A sized Picker (`size: Sm`, `.ae-doc-lang-picker`) whose StyleSwitch keys include its
        // size class `ae-select-sm` but not web's base `ae-select` (an unsized field is the
        // platform's own).
        let mut picker_switch = StyleSwitch::new();
        for (key, id) in [
            ("ae-doc-lang-picker ae-select-sm|", 2),
            ("__ae_m1 ae-doc-lang-picker ae-select-sm|", 3),
        ] {
            let mut c = StyleCase::new();
            c.set_key(key);
            c.set_style(id);
            picker_switch.cases_mut().push(c);
        }
        let mut picker = UINode::new();
        picker.set_type(proto::NodeType::Picker);
        picker.set_size(proto::ComponentSize::Sm);
        picker.set_style(1);
        picker.set_style_switch(picker_switch);
        picker.class_selectors_mut().push("ae-doc-lang-picker");
        assert!(core.apply_style_to_node(picker.as_mut()));
        assert_eq!(picker.style(), 2);
        picker.class_selectors_mut().push("__ae_m1");
        assert!(core.apply_style_to_node(picker.as_mut()));
        assert_eq!(picker.style(), 3);
    }

    #[test]
    fn switch_key_normalizes_and_orders_flags() {
        assert_eq!(style_switch_key(["b a", ".a"], false, false, false, false), "a b|");
        assert_eq!(style_switch_key(["x"], true, false, true, true), "x|disabled selected invalid");
    }

    #[test]
    fn set_animation_applies_unless_explicit() {
        let mut core = table(vec![(vec![opacity(1.0)], 0)]);
        let mut t = core.table.clone();
        let mut anim = AnimationConfig::new();
        anim.set_duration_ms(500);
        t.sets_mut().get_mut(0).unwrap().set_animation(anim);
        t.set_styles_hash("h2");
        core.load_table(t);

        let mut node = UINode::new();
        node.set_style(1);
        core.apply_style_to_node(node.as_mut());
        assert_eq!(node.animation().duration_ms(), 500);

        let mut explicit = UINode::new();
        explicit.set_style(1);
        explicit.animation_mut().set_duration_ms(1200);
        core.apply_style_to_node(explicit.as_mut());
        assert_eq!(explicit.animation().duration_ms(), 1200);
    }

    #[test]
    fn duplicate_load_keeps_the_materialized_cache() {
        let mut t = StyleTable::new();
        t.set_styles_hash("styles_h1");
        let mut set = StyleSet::new();
        set.combos_mut().push(proto::StyleRef::new());
        t.sets_mut().push(set);
        let bytes = t.serialize().unwrap().to_vec();
        let mut core = CoreStyleTable::new();
        core.load_bytes(&bytes).unwrap();
        assert!(core.is_hash_loaded("styles_h1"));
        assert!(core.materialize(1, 0).is_some());
        let generation = core.generation();
        assert_eq!(core.cache.read().unwrap().len(), 1);
        core.load_bytes(&bytes).unwrap();
        core.load_table(t);
        assert_eq!(core.cache.read().unwrap().len(), 1);
        assert_eq!(core.generation(), generation);
    }

    #[test]
    fn token_resolver_deduplicates_identical_bytes_and_hashes() {
        let mut bundle = DesignTokens::new();
        bundle.set_token_hash("tok_h1");
        let mut tok = DesignToken::new();
        tok.set_key("color-brand");
        tok.set_type("color");
        tok.set_string_val("#336699");
        bundle.tokens_mut().push(tok);
        let bytes: Vec<u8> = (&*bundle.serialize().unwrap()).to_vec();

        let mut resolver = CoreTokenResolver::new();
        assert_eq!(resolver.generation(), 0);
        resolver.load_bytes(&bytes).unwrap();
        assert_eq!(resolver.generation(), 1);
        assert!(resolver.is_hash_loaded("tok_h1"));
        assert!(resolver.is_bytes_loaded(&bytes));

        // Reloading identical bytes does not bump generation
        resolver.load_bytes(&bytes).unwrap();
        assert_eq!(resolver.generation(), 1);

        // Reloading a different payload with the same token_hash also skips re-ingestion
        let mut same_hash_bundle = DesignTokens::new();
        same_hash_bundle.set_token_hash("tok_h1");
        let same_hash_bytes: Vec<u8> = (&*same_hash_bundle.serialize().unwrap()).to_vec();
        resolver.load_bytes(&same_hash_bytes).unwrap();
        assert_eq!(resolver.generation(), 1);
        assert_eq!(resolver.resolve_color_by_key("color-brand"), Some(0xFF336699));
    }

    /// A route table over `table(vec![(vec![opacity(0.1)], 0)])` (app hash `h1`: one layout facet,
    /// one set): set 2 has a new facet of opacity `v`, set 3 reuses the app's facet.
    fn route_table(hash: &str, v: f32) -> StyleTable {
        let mut t = StyleTable::new();
        t.set_styles_hash(hash);
        t.set_app_table_hash("h1");
        t.set_layout_base(1);
        t.set_set_base(1);
        t.layouts_mut().push(proto::LayoutFacet::parse(&opacity(v).serialize().unwrap()).unwrap());
        for facet in [2, 1] {
            let mut r = proto::StyleRef::new();
            r.set_layout(facet);
            let mut set = StyleSet::new();
            set.combos_mut().push(r);
            t.sets_mut().push(set);
        }
        t
    }

    /// A screen whose root uses app set 1, whose child uses route set 2 (and a styled run, too) and
    /// switches to route set 3.
    fn route_screen(route: StyleTable) -> proto::UIScreen {
        let mut child = UINode::new();
        child.set_style(2);
        let mut case = StyleCase::new();
        case.set_key("x|");
        case.set_style(3);
        child.style_switch_mut().cases_mut().push(case);
        let mut run = proto::StyledRun::new();
        run.set_style(2);
        child.styled_runs_mut().push(run);
        let mut root = UINode::new();
        root.set_style(1);
        root.children_mut().push(child);
        let mut screen = proto::UIScreen::new();
        screen.set_root(root);
        screen.set_route_styles(route);
        screen
    }

    /// (root, child, switch case, run) style ids.
    fn screen_ids(s: &proto::UIScreen) -> [u32; 4] {
        let child = s.root().children().get(0).unwrap();
        [
            s.root().style(),
            child.style(),
            child.style_switch().cases().get(0).unwrap().style(),
            child.styled_runs().get(0).unwrap().style(),
        ]
    }

    #[test]
    fn route_tables_are_appended_once_and_screen_ids_rewritten() {
        let mut core = table(vec![(vec![opacity(0.1)], 0)]);
        let generation = core.generation();

        // The first route table lands right after the app table: ids keep their values.
        let mut a = route_screen(route_table("ra", 0.5));
        assert!(core.overlay_route_styles(&mut a));
        assert!(!a.has_route_styles());
        assert_eq!(screen_ids(&a), [1, 2, 3, 2]);
        // A second one lands after the first: its own ids move, app ids stay.
        let mut b = route_screen(route_table("rb", 0.7));
        assert!(core.overlay_route_styles(&mut b));
        assert_eq!(screen_ids(&b), [1, 4, 5, 4]);
        assert_eq!(core.materialize(2, 0).unwrap().opacity(), 0.5);
        assert_eq!(core.materialize(4, 0).unwrap().opacity(), 0.7);
        assert_eq!(core.materialize(5, 0).unwrap().opacity(), 0.1, "the app's facet");
        assert_eq!(core.generation(), generation, "existing ids keep their meaning");

        // Again (a cached screen re-parsed): the same slots, nothing appended.
        let mut b2 = route_screen(route_table("rb", 0.7));
        assert!(core.overlay_route_styles(&mut b2));
        assert_eq!(screen_ids(&b2), [1, 4, 5, 4]);
        assert_eq!(core.set_count(), 5);
        assert_eq!(core.route_table_count(), 2);
        // An already rewritten screen is left alone.
        assert!(!core.overlay_route_styles(&mut b2));
        assert_eq!(screen_ids(&b2), [1, 4, 5, 4]);

        // A new app table drops the route tables appended to the old one.
        let mut t = StyleTable::new();
        t.set_styles_hash("h2");
        core.load_table(t);
        assert_eq!(core.route_table_count(), 0);
        assert!(core.generation() != generation);
    }

    /// Loads color tokens into the global resolver; callers hold `NATIVE_ASSETS_TEST_LOCK`.
    pub(crate) fn load_color_tokens(hash: &str, colors: &[(&str, &str)]) {
        let mut bundle = DesignTokens::new();
        bundle.set_token_hash(hash);
        for &(key, hex) in colors {
            let mut t = DesignToken::new();
            t.set_key(key);
            t.set_type("color");
            t.set_string_val(hex);
            bundle.tokens_mut().push(t);
        }
        assert!(aether_load_tokens_bytes(bundle.serialize().unwrap().to_vec()));
    }

    /// A paint facet whose background is token id `id`.
    fn background_token(id: u32) -> proto::PaintFacet {
        let mut s = LayoutStyle::new();
        s.background_color_mut().set_token_id(id);
        proto::PaintFacet::parse(&s.serialize().unwrap()).unwrap()
    }

    /// Set `n` (1-based) paints its background with token id `n` of `tokens`.
    fn token_table(hash: &str, tokens: &[&str]) -> StyleTable {
        let mut t = StyleTable::new();
        t.set_styles_hash(hash);
        for (i, name) in tokens.iter().enumerate() {
            t.tokens_mut().push(*name);
            t.paints_mut().push(background_token(i as u32 + 1));
            let mut r = proto::StyleRef::new();
            r.set_paint(i as u32 + 1);
            let mut set = StyleSet::new();
            set.combos_mut().push(r);
            t.sets_mut().push(set);
        }
        t
    }

    #[test]
    fn shared_styles_resolve_token_ids_per_color_scheme() {
        let _guard = crate::token_resolver::NATIVE_ASSETS_TEST_LOCK.lock().unwrap();
        load_color_tokens(
            "c1_scheme",
            &[("c1-ink", "#111111"), ("c1-ink.dark", "#EEEEEE"), ("c1-flat", "#336699")],
        );
        let mut core = CoreStyleTable::new();
        core.load_table(token_table("c1_scheme_table", &["c1-ink", "c1-flat", "c1-unknown"]));

        let light = core.materialize_in(1, 0, TokenTheme::LIGHT).unwrap();
        let dark = core.materialize_in(1, 0, TokenTheme::DARK).unwrap();
        assert_eq!(light.background_color().argb(), 0xFF111111);
        assert_eq!(dark.background_color().argb(), 0xFFEEEEEE);
        assert!(core.is_themed(1, 0));
        // Cached per scheme: the same `Arc` on the next read of each.
        assert!(std::sync::Arc::ptr_eq(
            &light,
            &core.materialize_in(1, 0, TokenTheme::LIGHT).unwrap()
        ));
        assert!(std::sync::Arc::ptr_eq(
            &dark,
            &core.materialize_in(1, 0, TokenTheme::DARK).unwrap()
        ));

        // A token that does not vary is one `Arc` for both schemes: a theme switch skips it.
        let flat_dark = core.materialize_in(2, 0, TokenTheme::DARK).unwrap();
        assert_eq!(flat_dark.background_color().argb(), 0xFF336699);
        assert!(!core.is_themed(2, 0));
        assert!(std::sync::Arc::ptr_eq(
            &flat_dark,
            &core.materialize_in(2, 0, TokenTheme::LIGHT).unwrap()
        ));

        // An unknown token stays a key for the renderer.
        assert_eq!(
            core.materialize_in(3, 0, TokenTheme::LIGHT).unwrap().background_color().token_key(),
            "c1-unknown"
        );

        // A node's own copy keeps the themed color a key, and resolves the flat one.
        let owned = core.materialize_owned(1, 0).unwrap();
        assert_eq!(owned.background_color().token_key(), "c1-ink");
        let owned_flat = core.materialize_owned(2, 0).unwrap();
        assert_eq!(owned_flat.background_color().argb(), 0xFF336699);
        // Renderers get the own copy baked for the active theme; nothing to bake in the flat one.
        let was_dark = color_scheme_is_dark();
        set_color_scheme_dark(true);
        let baked = bake_own_style(owned.as_view()).expect("themed");
        assert_eq!(baked.background_color().argb(), 0xFFEEEEEE);
        set_color_scheme_dark(false);
        let baked = bake_own_style(owned.as_view()).expect("themed");
        assert_eq!(baked.background_color().argb(), 0xFF111111);
        set_color_scheme_dark(was_dark);
        assert!(bake_own_style(owned_flat.as_view()).is_none());
        assert!(!style_has_color_token_key(owned_flat.as_view()));
    }

    #[test]
    fn typography_token_expands_into_the_properties_it_names() {
        let _guard = crate::token_resolver::NATIVE_ASSETS_TEST_LOCK.lock().unwrap();
        let mut bundle = DesignTokens::new();
        bundle.set_token_hash("typography_tokens");
        for (key, ty, value) in [
            ("type.title.font-size", "dimension", "22"),
            ("type.title.line-height", "dimension", "28"),
            ("type.title.font-weight", "number", "600"),
            ("type.title.font-family", "string", "Google Sans"),
        ] {
            let mut t = DesignToken::new();
            t.set_key(key);
            t.set_type(ty);
            t.set_string_val(value);
            bundle.tokens_mut().push(t);
        }
        assert!(aether_load_tokens_bytes(bundle.serialize().unwrap().to_vec()));

        let mut ls = LayoutStyle::new();
        ls.text_style_mut().set_token_key("type.title");
        resolve_layout_style_tokens_in_place(ls.as_mut());
        let ts = ls.text_style();
        assert_eq!(ts.font_size().dp(), 22.0);
        assert_eq!(ts.line_height().dp(), 28.0);
        assert_eq!(ts.font_weight(), 600);
        assert_eq!(ts.font_family().to_str().unwrap(), "Google Sans");
        // No `letter-spacing` sub-token: the property stays unset, so it still inherits.
        assert!(!ts.has_letter_spacing());

        // Longhands the style sets itself win over the token's.
        let mut own = LayoutStyle::new();
        own.text_style_mut().set_token_key("type.title");
        own.text_style_mut().font_size_mut().set_dp(12.0);
        own.text_style_mut().set_font_weight(300);
        resolve_layout_style_tokens_in_place(own.as_mut());
        assert_eq!(own.text_style().font_size().dp(), 12.0);
        assert_eq!(own.text_style().font_weight(), 300);
        assert_eq!(own.text_style().line_height().dp(), 28.0);

        // An unknown typography token sets nothing.
        let mut unknown = LayoutStyle::new();
        unknown.text_style_mut().set_token_key("type.missing");
        resolve_layout_style_tokens_in_place(unknown.as_mut());
        assert!(!unknown.text_style().has_font_size());
        assert_eq!(unknown.text_style().font_weight(), 0);
    }

    /// A role token with no value (`var(--badge-primary-bg, var(--color-primary))`) takes its
    /// fallback token in every theme, as CSS does, rather than one theme's color baked for all.
    #[test]
    fn unknown_role_token_takes_its_themed_fallback_token_per_theme() {
        let _guard = crate::token_resolver::NATIVE_ASSETS_TEST_LOCK.lock().unwrap();
        let mut bundle = DesignTokens::new();
        bundle.set_token_hash("role_fallback_tokens");
        for (key, hex) in [("zz-brand", "#2563eb"), ("zz-brand.dark", "#93c5fd")] {
            let mut t = DesignToken::new();
            t.set_key(key);
            t.set_type("color");
            t.set_string_val(hex);
            bundle.tokens_mut().push(t);
        }
        assert!(aether_load_tokens_bytes(bundle.serialize().unwrap().to_vec()));
        let styled = || {
            let mut ls = LayoutStyle::new();
            ls.set_background_color(
                aether_style_kv::parse_color_value("var(--zz-role-bg, var(--zz-brand))").unwrap(),
            );
            ls
        };
        let mut light = styled();
        assert!(resolve_style_tokens(light.as_mut(), &[], ThemeBake::Theme(TokenTheme::LIGHT)));
        assert_eq!(light.background_color().argb(), 0xFF2563EB);
        let mut dark = styled();
        resolve_style_tokens(dark.as_mut(), &[], ThemeBake::Theme(TokenTheme::DARK));
        assert_eq!(dark.background_color().argb(), 0xFF93C5FD);
        // A node's own style keeps the fallback's themed token for the per-theme bake.
        let mut own = styled();
        resolve_style_tokens(own.as_mut(), &[], ThemeBake::KeepThemed);
        assert_eq!(own.background_color().token_key(), "zz-brand");
        assert!(!own.background_color().has_fallback());
    }

    #[test]
    fn shadow_tokens_expand_into_their_layers_per_theme() {
        let _guard = crate::token_resolver::NATIVE_ASSETS_TEST_LOCK.lock().unwrap();
        let mut bundle = DesignTokens::new();
        bundle.set_token_hash("shadow_tokens");
        for (key, value) in [
            ("sh-card", "0 1px 3px rgba(0, 0, 0, 0.06), 0 1px 2px rgba(0, 0, 0, 0.04)"),
            ("sh-card.dark", "0 1px 3px rgba(0, 0, 0, 0.4)"),
            ("sh-flat", "0 4px 6px -1px rgba(0, 0, 0, 0.08)"),
            ("sh-none", "none"),
        ] {
            let mut t = DesignToken::new();
            t.set_key(key);
            t.set_type("shadow");
            t.set_string_val(value);
            bundle.tokens_mut().push(t);
        }
        assert!(aether_load_tokens_bytes(bundle.serialize().unwrap().to_vec()));
        let styled = |value: &str| {
            let mut ls = LayoutStyle::new();
            aether_style_kv::apply_layout_style_kv_owned(
                &mut ls,
                "box-shadow",
                value,
                aether_style_kv::UntypedPolicy::Drop,
            );
            ls
        };

        // A shared style bakes the theme's layers: real offsets, blur and translucent colors,
        // never the bare token a renderer would draw as solid black.
        let mut light = styled("var(--sh-card)");
        assert!(resolve_style_tokens(light.as_mut(), &[], ThemeBake::Theme(TokenTheme::LIGHT)));
        let layers: Vec<_> = light.box_shadows().iter().collect();
        assert_eq!(layers.len(), 2);
        assert_eq!(layers[0].offset_y().dp(), 1.0);
        assert_eq!(layers[0].blur_radius().dp(), 3.0);
        assert_eq!(layers[0].color().argb() >> 24, 0x0F);
        let mut dark = styled("var(--sh-card)");
        resolve_style_tokens(dark.as_mut(), &[], ThemeBake::Theme(TokenTheme::DARK));
        assert_eq!(dark.box_shadows().len(), 1);
        assert_eq!(dark.box_shadows().get(0).unwrap().color().argb() >> 24, 0x66);

        // A node's own style keeps the themed token for the per-theme bake.
        let mut own = styled("var(--sh-card)");
        resolve_layout_style_tokens_in_place(own.as_mut());
        assert_eq!(own.box_shadows().get(0).unwrap().color().token_key(), "sh-card");
        let was_dark = color_scheme_is_dark();
        set_color_scheme_dark(false);
        let baked = bake_own_style(own.as_view()).expect("themed");
        assert_eq!(baked.box_shadows().len(), 2);
        set_color_scheme_dark(was_dark);

        // The same in every theme: expanded in place. `none` is no shadow.
        let mut flat = styled("var(--sh-flat)");
        resolve_layout_style_tokens_in_place(flat.as_mut());
        let only = flat.box_shadows().get(0).unwrap();
        assert_eq!((only.offset_y().dp(), only.spread_radius().dp()), (4.0, -1.0));
        let mut none = styled("var(--sh-none)");
        resolve_layout_style_tokens_in_place(none.as_mut());
        assert_eq!(none.box_shadows().len(), 0);

        // An unknown token is left for the renderer, which draws no shadow for it.
        let mut unknown = styled("var(--sh-unknown)");
        resolve_layout_style_tokens_in_place(unknown.as_mut());
        assert_eq!(unknown.box_shadows().get(0).unwrap().color().token_key(), "sh-unknown");
    }

    #[test]
    fn overrides_and_explicit_theme_lookups_bake_the_chain() {
        let _guard = crate::token_resolver::NATIVE_ASSETS_TEST_LOCK.lock().unwrap();
        load_color_tokens("bake_ovr", &[("bo-ink", "#101010"), ("bo-ink.dark", "#F0F0F0")]);
        // An override node whose override names a theme-varying token: laid over a set's hover
        // combo, the result is baked for the active theme like the set's own colors.
        let mut owner = UINode::new();
        owner.layout_style_mut().background_color_mut().set_token_key("bo-ink");
        owner.applied_style_overrides_mut().push(proto::StyleField::Background);
        let was_dark = color_scheme_is_dark();
        set_color_scheme_dark(true);
        let shared = std::sync::Arc::new(LayoutStyle::new());
        let hover = with_applied_overrides(owner.as_view(), shared);
        set_color_scheme_dark(was_dark);
        assert_eq!(hover.background_color().argb(), 0xFFF0F0F0);
        // The explicit-theme lookup renderers use for host colors runs the same chain.
        assert_eq!(aether_resolve_color_for_theme("bo-ink".into(), true, false), 0xFFF0F0F0);
        assert_eq!(aether_resolve_color_for_theme("bo-ink".into(), false, true), 0xFF101010);
        assert_eq!(aether_resolve_color_for_theme("bo-missing".into(), true, true), -1);
    }

    #[test]
    fn high_contrast_tokens_fall_back_per_axis() {
        let _guard = crate::token_resolver::NATIVE_ASSETS_TEST_LOCK.lock().unwrap();
        load_color_tokens(
            "hc_chain",
            &[
                // All four modes.
                ("hc-full", "#111111"),
                ("hc-full.dark", "#222222"),
                ("hc-full.hc", "#333333"),
                ("hc-full.hc.dark", "#444444"),
                // Scheme-invariant with a contrast value: `.hc` applies in dark too.
                ("hc-invariant", "#555555"),
                ("hc-invariant.hc", "#666666"),
                // Dark and contrast but no `.hc.dark`: dark wins in dark high contrast.
                ("hc-split", "#777777"),
                ("hc-split.dark", "#888888"),
                ("hc-split.hc", "#999999"),
                // Dark only: high contrast keeps the scheme's value.
                ("hc-dark_only", "#AAAAAA"),
                ("hc-dark_only.dark", "#BBBBBB"),
            ],
        );
        let themes = |key: &str| {
            GLOBAL_TOKEN_RESOLVER
                .read()
                .unwrap()
                .resolve_color_themes(key)
                .unwrap()
                .map(|c| c & 0xFFFFFF)
        };
        // [light, dark, light hc, dark hc].
        assert_eq!(themes("hc-full"), [0x111111, 0x222222, 0x333333, 0x444444]);
        assert_eq!(themes("hc-invariant"), [0x555555, 0x555555, 0x666666, 0x666666]);
        assert_eq!(themes("hc-split"), [0x777777, 0x888888, 0x999999, 0x888888]);
        assert_eq!(themes("hc-dark_only"), [0xAAAAAA, 0xBBBBBB, 0xAAAAAA, 0xBBBBBB]);
        assert_eq!(themes("--hc-invariant"), themes("hc-invariant"));

        let mut core = CoreStyleTable::new();
        core.load_table(token_table("hc_chain_table", &["hc-invariant", "hc-unrelated"]));
        let light = core.materialize_in(1, 0, TokenTheme::LIGHT).unwrap();
        let dark = core.materialize_in(1, 0, TokenTheme::DARK).unwrap();
        let hc = core.materialize_in(1, 0, TokenTheme::LIGHT_HC).unwrap();
        let dark_hc = core.materialize_in(1, 0, TokenTheme::DARK_HC).unwrap();
        // Only contrast varies: light and dark share one `Arc`, high contrast moves the pointer.
        assert!(core.is_themed(1, 0));
        assert_eq!(hc.background_color().argb() & 0xFFFFFF, 0x666666);
        assert_eq!(dark_hc.background_color().argb() & 0xFFFFFF, 0x666666);
        assert_eq!(light.background_color().argb(), dark.background_color().argb());
        assert!(!std::sync::Arc::ptr_eq(&light, &hc));
        // A node's own copy keeps a contrast-only token a key, which the render tree bakes.
        let owned = core.materialize_owned(1, 0).unwrap();
        assert_eq!(owned.background_color().token_key(), "hc-invariant");
        let was_hc = high_contrast_is_on();
        set_high_contrast(true);
        let baked = bake_own_style(owned.as_view()).expect("themed");
        set_high_contrast(was_hc);
        assert_eq!(baked.background_color().argb() & 0xFFFFFF, 0x666666);
    }

    #[test]
    fn route_token_ids_are_remapped_past_earlier_routes() {
        let _guard = crate::token_resolver::NATIVE_ASSETS_TEST_LOCK.lock().unwrap();
        load_color_tokens(
            "c1_routes",
            &[("c1-app", "#000001"), ("c1-ra", "#000002"), ("c1-rb", "#000003")],
        );
        let mut core = CoreStyleTable::new();
        core.load_table(token_table("c1_app", &["c1-app"]));

        // Each route table extends the app table: its own token is id 2, its set is set 2.
        let route = |hash: &str, name: &str| {
            let mut t = StyleTable::new();
            t.set_styles_hash(hash);
            t.set_app_table_hash("c1_app");
            t.set_paint_base(1);
            t.set_set_base(1);
            t.set_token_base(1);
            t.tokens_mut().push(name);
            t.paints_mut().push(background_token(2));
            let mut r = proto::StyleRef::new();
            r.set_paint(2);
            let mut set = StyleSet::new();
            set.combos_mut().push(r);
            t.sets_mut().push(set);
            let mut root = UINode::new();
            root.set_style(2);
            let mut screen = proto::UIScreen::new();
            screen.set_root(root);
            screen.set_route_styles(t);
            screen
        };
        let mut a = route("c1_ra", "c1-ra");
        assert!(core.overlay_route_styles(&mut a));
        let mut b = route("c1_rb", "c1-rb");
        assert!(core.overlay_route_styles(&mut b));
        assert_eq!(core.tokens, vec!["c1-app", "c1-ra", "c1-rb"]);
        assert_eq!(core.table.tokens().len(), 3);
        assert_eq!(a.root().style(), 2);
        assert_eq!(b.root().style(), 3);
        let bg = |id: u32| {
            core.materialize_in(id, 0, TokenTheme::LIGHT).unwrap().background_color().argb()
        };
        assert_eq!(bg(1), 0xFF000001);
        assert_eq!(bg(2), 0xFF000002);
        assert_eq!(bg(3), 0xFF000003, "the second route's token id 2 now names its own token");
    }
}

#[cfg(test)]
mod dimension_token_key_tests {
    use super::*;
    use layout_rust_proto::{DesignToken, DesignTokens};

    fn resolver_with(tokens: &[(&str, f32)]) -> CoreTokenResolver {
        let mut bundle = DesignTokens::new();
        for &(key, dp) in tokens {
            let mut t = DesignToken::new();
            t.set_key(key);
            t.set_type("dimension");
            t.set_float_val(dp);
            bundle.tokens_mut().push(t);
        }
        let mut r = CoreTokenResolver::new();
        r.load_bundle(bundle.tokens());
        r
    }

    fn theme(vars: &[(&str, &str)]) -> HashMap<String, String> {
        vars.iter().map(|&(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn theme_variable_wins_over_bundle_and_builtins() {
        let r = resolver_with(&[("text-sm", 14.0), ("space-4", 99.0)]);
        let t = theme(&[("--text-sm", "15px"), ("space-4", "3dp")]);
        // `key`, then `--clean`, then `clean`.
        assert_eq!(resolve_dimension_token_key("--text-sm", Some(&r), Some(&t)), Some(15.0));
        assert_eq!(resolve_dimension_token_key("text-sm", Some(&r), Some(&t)), Some(15.0));
        assert_eq!(resolve_dimension_token_key("--space-4", Some(&r), Some(&t)), Some(3.0));
        // An unparsable theme value is unresolved, as on Kotlin: no fall through.
        let bad = theme(&[("--text-sm", "large")]);
        assert_eq!(resolve_dimension_token_key("text-sm", Some(&r), Some(&bad)), None);
        assert_eq!(resolve_dimension_token_key("--text-sm", Some(&r), Some(&bad)), None);
    }

    #[test]
    fn theme_values_follow_resolve_theme_size() {
        let t = theme(&[
            ("--a", "var(--b)"),
            ("--b", "12px"),
            ("--c", "var(--space-3)"),
            ("--d", "var(--sys-spacing-large)"),
            ("--e", "1.5rem"),
            ("--f", "7"),
        ]);
        let dim = |k| resolve_dimension_token_key(k, None, Some(&t));
        assert_eq!(dim("--a"), Some(12.0));
        assert_eq!(dim("--c"), Some(12.0));
        assert_eq!(dim("--d"), Some(24.0));
        assert_eq!(dim("--e"), Some(24.0));
        assert_eq!(dim("--f"), Some(7.0));
    }

    #[test]
    fn bundle_then_builtins() {
        let r = resolver_with(&[("text-sm", 14.0), ("space-2", 10.0), ("gone", -1.0)]);
        assert_eq!(resolve_dimension_token_key("--text-sm", Some(&r), None), Some(14.0));
        // The bundle overrides the built-in scale.
        assert_eq!(resolve_dimension_token_key("space-2", Some(&r), None), Some(10.0));
        // Negative means absent.
        assert_eq!(resolve_dimension_token_key("gone", Some(&r), None), None);
        // Built-ins.
        assert_eq!(resolve_dimension_token_key("--space-5", Some(&r), None), Some(20.0));
        assert_eq!(resolve_dimension_token_key("sys-spacing-medium", None, None), Some(16.0));
        // An unknown `sys-spacing-*` size is 0 dp, as on Kotlin.
        assert_eq!(resolve_dimension_token_key("sys-spacing-huge", None, None), Some(0.0));
        assert_eq!(resolve_dimension_token_key("text-sm", None, None), None);
        assert_eq!(resolve_dimension_token_key("", Some(&r), None), None);
    }

    #[test]
    fn line_height_tokens_are_em_only_for_small_leading_values() {
        assert!(line_height_token_is_em("--leading-snug", 1.375));
        assert!(line_height_token_is_em("leading-loose", 4.0));
        assert!(!line_height_token_is_em("--leading-body", 20.0));
        assert!(!line_height_token_is_em("--line-height-body", 1.5));
    }
}

#[cfg(test)]
mod native_asset_tests {
    use super::*;
    use crate::repository_bundle_rust_proto::NativeAssetSeed;
    use crate::{AetherStorageProvider, StorageError};
    use aether_common::native_assets::{PLATFORM_HEADER, STYLES_HASH_HEADER, TOKENS_HASH_HEADER};
    use layout_rust_proto::{DesignToken, DesignTokens, StyleTable};
    use std::sync::{Arc, Mutex};

    #[derive(Debug, Default)]
    struct MemoryStorage {
        items: Mutex<HashMap<(String, String), Vec<u8>>>,
    }

    impl MemoryStorage {
        fn get(&self, key: &str) -> Option<Vec<u8>> {
            self.items
                .lock()
                .unwrap()
                .get(&(NATIVE_ASSET_NAMESPACE.to_string(), key.to_string()))
                .cloned()
        }

        fn put(&self, key: &str, value: &[u8]) {
            self.items
                .lock()
                .unwrap()
                .insert((NATIVE_ASSET_NAMESPACE.to_string(), key.to_string()), value.to_vec());
        }
    }

    impl AetherStorageProvider for MemoryStorage {
        fn get_item(
            &self,
            namespace: String,
            key: String,
        ) -> Result<Option<Vec<u8>>, StorageError> {
            Ok(self.items.lock().unwrap().get(&(namespace, key)).cloned())
        }

        fn set_item(
            &self,
            namespace: String,
            key: String,
            value: Vec<u8>,
            _ttl_secs: i32,
        ) -> Result<(), StorageError> {
            self.items.lock().unwrap().insert((namespace, key), value);
            Ok(())
        }

        fn remove_item(&self, namespace: String, key: String) -> Result<(), StorageError> {
            self.items.lock().unwrap().remove(&(namespace, key));
            Ok(())
        }

        fn clear_namespace(&self, namespace: String) -> Result<(), StorageError> {
            self.items.lock().unwrap().retain(|(ns, _), _| *ns != namespace);
            Ok(())
        }
    }

    /// A style table whose `styles_hash` is `css-<name>`.
    fn sheet_bytes(name: &str) -> Vec<u8> {
        let mut table = StyleTable::new();
        table.set_styles_hash(format!("css-{name}"));
        let mut set = layout_rust_proto::StyleSet::new();
        set.combos_mut().push(layout_rust_proto::StyleRef::new());
        table.sets_mut().push(set);
        table.serialize().unwrap()
    }

    /// Tokens whose `token_hash` is `tok-<color>`.
    fn tokens_bytes(color: &str) -> Vec<u8> {
        let mut tokens = DesignTokens::new();
        tokens.set_token_hash(format!("tok-{color}"));
        let mut token = DesignToken::new();
        token.set_key("color-primary");
        token.set_type("color");
        token.set_string_val(color);
        tokens.tokens_mut().push(token);
        tokens.serialize().unwrap()
    }

    fn seed_bytes(style_table: &[u8], tokens: &[u8]) -> Vec<u8> {
        let mut seed = NativeAssetSeed::new();
        seed.set_platform("android");
        seed.set_style_table(style_table);
        seed.set_tokens(tokens);
        seed.serialize().unwrap()
    }

    fn class_loaded(name: &str) -> bool {
        GLOBAL_STYLE_TABLE.read().unwrap().is_hash_loaded(&format!("css-{name}"))
    }

    #[test]
    fn persisted_assets_are_namespaced_by_protocol_epoch() {
        assert!(NATIVE_ASSET_NAMESPACE.ends_with(&format!(".e{}", aether_common::PROTOCOL_EPOCH)));
    }

    #[test]
    fn seeds_of_another_protocol_epoch_are_not_loaded() {
        let _guard = NATIVE_ASSETS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut seed = crate::repository_bundle_rust_proto::NativeAssetSeed::parse(&seed_bytes(
            &sheet_bytes("old-epoch-card"),
            &tokens_bytes("#222222"),
        ))
        .unwrap();
        seed.set_protocol_epoch(aether_common::PROTOCOL_EPOCH - 1);
        assert!(!load_native_seed(&seed.serialize().unwrap(), None));
        assert!(!class_loaded("old-epoch-card"));
        assert!(active_native_asset_hash(NativeAssetKind::StyleTable).is_empty());
        assert_eq!(native_platform(), "android");
    }

    /// A session's styles and tokens never reach the host's scope or storage,
    /// and ending it restores the host's exactly.
    #[test]
    fn sessions_get_their_own_unpersisted_scope() {
        let _guard = NATIVE_ASSETS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let storage = Arc::new(MemoryStorage::default());
        let provider: Arc<dyn AetherStorageProvider> = storage.clone();
        let host_sheet = sheet_bytes("host-card");
        assert!(load_native_seed(&seed_bytes(&host_sheet, &tokens_bytes("#123456")), None));
        attach_native_asset_provider(provider.clone());
        assert!(!aether_native_assets_end_session(), "no session is open");

        let generation = aether_native_assets_generation();
        let scope = aether_native_assets_begin_session();
        assert_ne!(scope, 0);
        assert!(aether_native_assets_generation() > generation);
        assert!(!class_loaded("host-card"));
        let headers = aether_native_asset_headers();
        assert_eq!(headers.get(STYLES_HASH_HEADER), None);
        assert_eq!(headers.get(TOKENS_HASH_HEADER), None);
        assert_eq!(headers.get(PLATFORM_HEADER).map(String::as_str), Some("android"));

        // The session's own assets are active for it, and never persisted.
        let session_sheet = sheet_bytes("session-card");
        assert!(ingest_native_asset(NativeAssetKind::StyleTable, &session_sheet));
        assert!(ingest_native_asset(NativeAssetKind::Tokens, &tokens_bytes("#ff0000")));
        assert!(class_loaded("session-card"));
        assert_eq!(aether_resolve_color_token_key("color-primary".into()), 0xffff0000);
        assert_eq!(storage.get("style_table"), None);
        assert_eq!(storage.get("tokens"), None);
        // Nor can it pick up the host's storage or seed.
        attach_native_asset_provider(provider.clone());
        assert!(!load_native_seed(&seed_bytes(&host_sheet, &tokens_bytes("#123456")), None));
        assert!(ingest_native_asset(NativeAssetKind::StyleTable, &sheet_bytes("session-2")));
        assert_eq!(storage.get("style_table"), None);

        // The session's viewports ingest under its id.
        assert!(ingest_native_asset_in_scope(scope, NativeAssetKind::StyleTable, &session_sheet));
        assert!(class_loaded("session-card"));

        // A second begin replaces the session's scope; the host's stays parked, and the replaced
        // session's id is refused.
        let second = aether_native_assets_begin_session();
        assert!(second > scope);
        assert!(!class_loaded("session-2") && !class_loaded("session-card"));
        assert!(!ingest_native_asset_in_scope(scope, NativeAssetKind::StyleTable, &session_sheet));
        assert!(!class_loaded("session-card"));

        assert!(aether_native_assets_end_session());
        // A response for the closed session still in flight never reaches the host's scope.
        assert!(!ingest_native_asset_in_scope(
            second,
            NativeAssetKind::StyleTable,
            &sheet_bytes("late-session-card")
        ));
        assert!(!aether_ingest_fetched_native_asset_in_scope(
            second,
            "style_table".into(),
            "css-late-session-card".into(),
            sheet_bytes("late-session-card"),
        ));
        assert!(!class_loaded("late-session-card"));
        assert!(class_loaded("host-card") && !class_loaded("session-card"));
        assert_eq!(aether_resolve_color_token_key("color-primary".into()), 0xff123456);
        assert_eq!(
            active_native_asset_hash(NativeAssetKind::StyleTable),
            "css-host-card".to_string()
        );
        // The host's provider came back with it: its OTA assets persist again.
        assert!(ingest_native_asset(NativeAssetKind::StyleTable, &sheet_bytes("host-ota")));
        assert!(storage.get("style_table").is_some());
        assert!(!aether_native_assets_end_session());
    }

    // The native asset state is process-global, so the lifecycle runs as a
    // single ordered scenario.
    #[test]
    fn native_asset_lifecycle() {
        let _guard = NATIVE_ASSETS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let storage = Arc::new(MemoryStorage::default());
        let provider: Arc<dyn AetherStorageProvider> = storage.clone();
        let seed_sheet = sheet_bytes("seed-card");
        let seed_tokens = tokens_bytes("#111111");
        let seed_v1 = seed_bytes(&seed_sheet, &seed_tokens);

        // Cold install: the seed is active before the first request, and the
        // headers report it.
        assert!(load_native_seed(&seed_v1, Some(provider.clone())));
        assert!(class_loaded("seed-card"));
        let headers = aether_native_asset_headers();
        assert_eq!(headers.get(STYLES_HASH_HEADER), Some(&"css-seed-card".to_string()));
        assert_eq!(headers.get(TOKENS_HASH_HEADER), Some(&"tok-#111111".to_string()));
        assert_eq!(headers.get(PLATFORM_HEADER).map(String::as_str), Some("android"));
        assert_eq!(
            headers.get(aether_common::native_assets::PROTOCOL_EPOCH_HEADER),
            Some(&aether_common::PROTOCOL_EPOCH.to_string())
        );

        // Re-delivering the active asset is a no-op.
        let generation = aether_native_assets_generation();
        assert!(ingest_native_asset(NativeAssetKind::StyleTable, &seed_sheet));
        assert_eq!(aether_native_assets_generation(), generation);

        // OTA: activated, persisted, and reported.
        let ota_sheet = sheet_bytes("ota-card");
        assert!(ingest_native_asset(NativeAssetKind::StyleTable, &ota_sheet));
        assert!(aether_native_assets_generation() > generation);
        assert!(class_loaded("ota-card") && !class_loaded("seed-card"));
        assert_eq!(storage.get("style_table"), Some(ota_sheet.clone()));
        assert_eq!(
            aether_native_asset_headers().get(STYLES_HASH_HEADER),
            Some(&"css-ota-card".to_string())
        );

        // Malformed bytes, or an asset that names no hash, never replace the
        // active asset.
        assert!(!ingest_native_asset(NativeAssetKind::Tokens, b"\xff\xff\xff"));
        assert!(!ingest_native_asset(
            NativeAssetKind::Tokens,
            &DesignTokens::new().serialize().unwrap()
        ));
        assert_eq!(active_native_asset_hash(NativeAssetKind::Tokens), "tok-#111111".to_string());

        // Warm launch with the same seed restores the OTA copy.
        assert!(load_native_seed(&seed_v1, Some(provider.clone())));
        assert!(class_loaded("ota-card"));
        assert_eq!(
            active_native_asset_hash(NativeAssetKind::StyleTable),
            "css-ota-card".to_string()
        );
        assert_eq!(active_native_asset_hash(NativeAssetKind::Tokens), "tok-#111111".to_string());

        // A torn record (payload not matching its hash) is rejected and
        // deleted; the seed is used instead.
        storage.put("style_table", &sheet_bytes("torn-card"));
        assert!(load_native_seed(&seed_v1, Some(provider.clone())));
        assert!(class_loaded("seed-card"));
        assert_eq!(storage.get("style_table"), None);
        assert_eq!(storage.get("style_table.meta"), None);

        // An OTA equal to the seed clears the persisted copy.
        assert!(ingest_native_asset(NativeAssetKind::StyleTable, &ota_sheet));
        assert!(storage.get("style_table.meta").is_some());
        assert!(ingest_native_asset(NativeAssetKind::StyleTable, &seed_sheet));
        assert_eq!(storage.get("style_table"), None);
        assert_eq!(storage.get("style_table.meta"), None);

        // An app update (new seed) discards OTA assets persisted over the old
        // one.
        assert!(ingest_native_asset(NativeAssetKind::StyleTable, &ota_sheet));
        let seed_v2_sheet = sheet_bytes("seed-v2-card");
        let seed_v2 = seed_bytes(&seed_v2_sheet, &seed_tokens);
        assert!(load_native_seed(&seed_v2, Some(provider.clone())));
        assert!(class_loaded("seed-v2-card") && !class_loaded("ota-card"));
        assert_eq!(storage.get("style_table"), None);
        assert_eq!(
            active_native_asset_hash(NativeAssetKind::StyleTable),
            "css-seed-v2-card".to_string()
        );

        // A malformed seed is rejected.
        assert!(!load_native_seed(b"\xff\xff\xff", Some(provider)));
    }

    fn static_response(styles_hash: &str, android_tokens: &str) -> proto::LayoutResponse {
        let mut response = proto::LayoutResponse::new();
        response.set_styles_hash(styles_hash);
        response.set_tokens_hash("tok-default");
        response.platform_tokens_hashes_mut().set_android(android_tokens);
        response.platform_tokens_hashes_mut().set_ios("tok-ios");
        response
    }

    // A static `<route>.pb` names versions without carrying them: the client
    // fetches the ones it lacks from the bundler's paths before mounting.
    #[test]
    fn static_layouts_name_the_assets_to_fetch() {
        let _guard = NATIVE_ASSETS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let seed_sheet = sheet_bytes("seed-card");
        let seed_tokens = tokens_bytes("#111111");
        assert!(load_native_seed(&seed_bytes(&seed_sheet, &seed_tokens), None));

        // Everything held: nothing to fetch.
        assert!(native_assets_to_fetch(&static_response("css-seed-card", "tok-#111111")).is_empty());

        // New versions on the host: the bundler's file for each, for this
        // platform (the seed's) and not the default or another platform.
        let fetches = native_assets_to_fetch(&static_response("css-new-card", "tok-#222222"));
        assert_eq!(
            fetches,
            vec![
                NativeAssetFetch {
                    kind: "style_table".to_string(),
                    hash: "css-new-card".to_string(),
                    path: "/_aether/styles/styles.css-new-card.pb".to_string(),
                },
                NativeAssetFetch {
                    kind: "tokens".to_string(),
                    hash: "tok-#222222".to_string(),
                    path: "/_aether/styles/tokens.android.tok-#222222.pb".to_string(),
                },
            ]
        );

        // Without a per-platform entry, `tokens_hash` names the tokens.
        let mut negotiated = proto::LayoutResponse::new();
        negotiated.set_tokens_hash("tok-default");
        assert_eq!(native_assets_to_fetch(&negotiated)[0].hash, "tok-default");

        // Assets the response carries are ingested with it, not fetched.
        let mut carrying = static_response("css-new-card", "tok-#111111");
        carrying.set_style_table(sheet_bytes("new-card"));
        assert!(native_assets_to_fetch(&carrying).is_empty());

        // On macOS, `native_assets_to_fetch` reads `platform_tokens_hashes.macos`
        // and falls back to `platform_tokens_hashes.ios` when `macos` is unset.
        let mut macos_seed = NativeAssetSeed::new();
        macos_seed.set_platform("macos");
        macos_seed.set_style_table(&seed_sheet);
        macos_seed.set_tokens(&seed_tokens);
        assert!(load_native_seed(&macos_seed.serialize().unwrap(), None));
        let mut macos_resp = static_response("css-seed-card", "tok-android");
        macos_resp.platform_tokens_hashes_mut().set_macos("tok-macos");
        assert_eq!(
            native_assets_to_fetch(&macos_resp),
            vec![NativeAssetFetch {
                kind: "tokens".to_string(),
                hash: "tok-macos".to_string(),
                path: "/_aether/styles/tokens.macos.tok-macos.pb".to_string(),
            }]
        );
        let macos_fallback_resp = static_response("css-seed-card", "tok-android");
        assert_eq!(
            native_assets_to_fetch(&macos_fallback_resp),
            vec![NativeAssetFetch {
                kind: "tokens".to_string(),
                hash: "tok-ios".to_string(),
                path: "/_aether/styles/tokens.macos.tok-ios.pb".to_string(),
            }]
        );
        assert!(load_native_seed(&seed_bytes(&seed_sheet, &seed_tokens), None));

        // A download must embed the hash it was fetched for.
        assert!(!aether_ingest_fetched_native_asset(
            "style_table".to_string(),
            "css-new-card".to_string(),
            sheet_bytes("other-card"),
        ));
        assert!(!aether_ingest_fetched_native_asset(
            "bogus".to_string(),
            "css-new-card".to_string(),
            sheet_bytes("new-card"),
        ));
        assert!(class_loaded("seed-card"));
        assert!(aether_ingest_fetched_native_asset(
            "style_table".to_string(),
            "css-new-card".to_string(),
            sheet_bytes("new-card"),
        ));
        assert!(class_loaded("new-card"));
        assert_eq!(active_native_asset_hash(NativeAssetKind::StyleTable), "css-new-card");
    }

    #[test]
    fn prepare_fetches_through_the_host_before_mounting() {
        let _guard = NATIVE_ASSETS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        assert!(load_native_seed(
            &seed_bytes(&sheet_bytes("seed-card"), &tokens_bytes("#111111")),
            None
        ));
        let mut screen = proto::UIScreen::new();
        screen.root_mut().set_id("root");
        let mut response = static_response("css-fetched-card", "tok-#333333");
        response.set_visual_tree(screen.serialize().unwrap());
        let layout = response.serialize().unwrap().to_vec();

        let requested = std::cell::RefCell::new(Vec::new());
        let complete = prepare_native_assets(&layout, &|path| {
            requested.borrow_mut().push(path.to_string());
            if path.ends_with("styles.css-fetched-card.pb") {
                Some(sheet_bytes("fetched-card"))
            } else {
                None
            }
        });
        // The tokens download failed: the caller mounts anyway, with the
        // styles that did arrive.
        assert!(!complete);
        assert_eq!(
            *requested.borrow(),
            vec![
                "/_aether/styles/styles.css-fetched-card.pb".to_string(),
                "/_aether/styles/tokens.android.tok-#333333.pb".to_string(),
            ]
        );
        assert!(class_loaded("fetched-card"));
        assert_eq!(active_native_asset_hash(NativeAssetKind::Tokens), "tok-#111111");

        // A bare UIScreen names no assets.
        assert!(prepare_native_assets(&screen.serialize().unwrap(), &|_| panic!("no fetch")));
    }

    #[test]
    fn meta_round_trips_and_rejects_garbage() {
        assert_eq!(
            decode_meta(&encode_meta("abc", "seed")),
            Some(("abc".to_string(), "seed".to_string()))
        );
        assert_eq!(decode_meta(&encode_meta("abc", "")), Some(("abc".to_string(), String::new())));
        assert_eq!(decode_meta(b"no-separator"), None);
        assert_eq!(decode_meta(b"\nseed"), None);
        assert_eq!(decode_meta(b"\xff\n\xff"), None);
    }

    #[test]
    fn resolves_surface_material_and_string_tokens() {
        let _guard = NATIVE_ASSETS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut resolver = CoreTokenResolver::new();
        let mut bundle = proto::DesignTokens::new();
        let mut t1 = proto::DesignToken::new();
        t1.set_key("surface-material-glass");
        t1.set_type("surfaceMaterial");
        t1.set_string_val("liquid-glass");
        bundle.tokens_mut().push(t1);
        let mut t2 = proto::DesignToken::new();
        t2.set_key("icon-more");
        t2.set_type("string");
        t2.set_string_val("ellipsis");
        bundle.tokens_mut().push(t2);
        resolver.load_bundle(bundle.tokens().iter());
        assert!(aether_load_tokens_bytes(bundle.serialize().unwrap()));

        assert_eq!(
            resolver.resolve_material_by_key("surface-material-glass"),
            Some(proto::SurfaceMaterial::LiquidGlass)
        );
        assert_eq!(
            resolver.resolve_material_by_key("--surface-material-glass"),
            Some(proto::SurfaceMaterial::LiquidGlass)
        );
        assert_eq!(resolver.resolve_string_by_key("icon-more"), Some("ellipsis"));
        assert_eq!(resolver.resolve_string_by_key("$icon-more"), Some("ellipsis"));
        assert_eq!(resolver.resolve_string_by_key("var(--icon-more)"), Some("ellipsis"));

        let mut style = proto::LayoutStyle::new();
        style.surface_material_mut().set_token_key("surface-material-glass");
        resolve_style_tokens(style.as_mut(), &[], ThemeBake::Theme(TokenTheme::LIGHT));
        assert_eq!(style.surface_material().material(), proto::SurfaceMaterial::LiquidGlass);
    }

    #[test]
    fn font_family_tokens_resolve_as_string_tokens() {
        // DTCG `$type: fontFamily` (`font.sans` / `font.mono`): hosts read the CSS family list.
        let mut resolver = CoreTokenResolver::new();
        let mut bundle = proto::DesignTokens::new();
        let mut t = proto::DesignToken::new();
        t.set_key("font.sans");
        t.set_type("fontFamily");
        t.set_string_val("'Brand Sans', sans-serif");
        bundle.tokens_mut().push(t);
        resolver.load_bundle(bundle.tokens().iter());
        assert_eq!(resolver.resolve_string_by_key("font-sans"), Some("'Brand Sans', sans-serif"));
        assert_eq!(
            resolver.resolve_string_by_key("var(--font-sans)"),
            Some("'Brand Sans', sans-serif")
        );
        assert_eq!(resolver.resolve_material_by_key("font-sans"), None);

        // Not even a family named like a material keyword.
        let mut bundle = proto::DesignTokens::new();
        let mut t = proto::DesignToken::new();
        t.set_key("font.display");
        t.set_type("fontFamily");
        t.set_string_val("thin");
        bundle.tokens_mut().push(t);
        resolver.load_bundle(bundle.tokens().iter());
        assert_eq!(resolver.resolve_string_by_key("font-display"), Some("thin"));
        assert_eq!(resolver.resolve_material_by_key("font-display"), None);
    }

    fn string_tokens(pairs: &[(&str, &str)]) -> CoreTokenResolver {
        let mut resolver = CoreTokenResolver::new();
        let mut bundle = proto::DesignTokens::new();
        for (k, v) in pairs {
            let mut t = proto::DesignToken::new();
            t.set_key(*k);
            t.set_type("string");
            t.set_string_val(*v);
            bundle.tokens_mut().push(t);
        }
        resolver.load_bundle(bundle.tokens().iter());
        resolver
    }

    #[test]
    fn icon_family_token_is_parsed_at_ingest() {
        assert_eq!(CoreTokenResolver::new().resolve_icon_family(), proto::IconFamily::Unspecified);
        assert_eq!(
            string_tokens(&[("icon-style.family", "Rounded")]).resolve_icon_family(),
            proto::IconFamily::Rounded
        );
        assert_eq!(
            string_tokens(&[("icon-style-family", "sharp")]).resolve_icon_family(),
            proto::IconFamily::Sharp
        );
        assert_eq!(
            string_tokens(&[("icon-style.family", "squiggly")]).resolve_icon_family(),
            proto::IconFamily::Unspecified
        );
        let mut r = string_tokens(&[("icon-style.family", "outlined")]);
        assert_eq!(r.resolve_icon_family(), proto::IconFamily::Outlined);
        r.clear();
        assert_eq!(r.resolve_icon_family(), proto::IconFamily::Unspecified);
    }

    #[test]
    fn icon_key_applies_sys_icon_overrides() {
        let r = string_tokens(&[("sys.icon.more", "more_vert"), ("sys.icon.back", "chevron.left")]);
        // A bare name picks up the platform's override; token spellings resolve through it.
        assert_eq!(r.icon_key("more"), "more_vert");
        for raw in ["$sys.icon.back", "var(--sys-icon-back)", "sys.icon.back", "--sys-icon-back"] {
            assert_eq!(r.icon_key(raw), "chevron.left", "{raw}");
        }
        // No override: the bare name, unwrapped.
        assert_eq!(r.icon_key("share"), "share");
        assert_eq!(r.icon_key("$sys.icon.share"), "share");
        // Raw glyph names are never overridden.
        assert_eq!(r.icon_key("material:more"), "material:more");
        // An alias picks up its semantic name's override.
        assert_eq!(r.icon_key("overflow"), "more_vert");
        assert_eq!(r.icon_key("arrow_back"), "chevron.left");
        assert_eq!(
            icons::table().flags(r.icon_key("favorite_border")),
            icons::FLAG_IMPLIES_OUTLINE
        );
        let table = icons::table();
        assert_eq!(table.resolve(r.icon_key("more"), icons::IconSet::SfSymbols), "ellipsis");
        assert_eq!(table.resolve(r.icon_key("more"), icons::IconSet::Material), "more_vert");
    }
}

/// A read of [`GLOBAL_TOKEN_RESOLVER`] made while this thread already holds one shares that
/// guard, so it does not queue behind a writer waiting on the first (a flat scene build styling
/// under its held resolver while another thread loads tokens).
#[test]
fn nested_token_read_does_not_wait_for_a_queued_writer() {
    let outer = GLOBAL_TOKEN_RESOLVER.read().unwrap_or_else(std::sync::PoisonError::into_inner);
    let (wrote_tx, wrote_rx) = std::sync::mpsc::channel();
    let writer = std::thread::spawn(move || {
        drop(GLOBAL_TOKEN_RESOLVER.write());
        let _ = wrote_tx.send(());
    });
    // Let the writer queue on the lock the outer guard holds.
    std::thread::sleep(std::time::Duration::from_millis(50));
    let generation = outer.generation();
    {
        let nested =
            GLOBAL_TOKEN_RESOLVER.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        assert_eq!(nested.generation(), generation);
        drop(outer);
        // The lock stays held while a guard sharing it is alive.
        assert!(wrote_rx.recv_timeout(std::time::Duration::from_millis(50)).is_err());
        assert_eq!(nested.generation(), generation);
    }
    wrote_rx.recv_timeout(std::time::Duration::from_secs(10)).expect("writer ran");
    writer.join().expect("writer thread");
}

/// The same for [`GLOBAL_STYLE_TABLE`]: a tree mount or scene build holds a table guard while
/// `resolved_style` reads the table again.
#[test]
fn nested_style_table_read_does_not_wait_for_a_queued_writer() {
    let outer = GLOBAL_STYLE_TABLE.read().unwrap_or_else(std::sync::PoisonError::into_inner);
    let (wrote_tx, wrote_rx) = std::sync::mpsc::channel();
    let writer = std::thread::spawn(move || {
        drop(GLOBAL_STYLE_TABLE.write());
        let _ = wrote_tx.send(());
    });
    std::thread::sleep(std::time::Duration::from_millis(50));
    let generation = outer.generation();
    let nested = GLOBAL_STYLE_TABLE.read().unwrap_or_else(std::sync::PoisonError::into_inner);
    assert_eq!(nested.generation(), generation);
    drop(outer);
    assert!(wrote_rx.recv_timeout(std::time::Duration::from_millis(50)).is_err());
    drop(nested);
    wrote_rx.recv_timeout(std::time::Duration::from_secs(10)).expect("writer ran");
    writer.join().expect("writer thread");
}

#[test]
fn icon_bundle_resolution_precedence_ota_and_session_scopes() {
    let _guard = NATIVE_ASSETS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    aether_clear_icon_bundle();
    let _ = load_native_seed(&[], None);

    let make_glyph = |name: &str,
                      fill: proto::IconFill,
                      weight: i32,
                      d: &str,
                      argb: u32,
                      vb: &str,
                      platforms: &[proto::Platform]| {
        let mut g = proto::IconGlyph::new();
        g.set_name(name);
        g.set_fill(fill);
        if weight > 0 {
            g.set_weight(weight);
        }
        if !vb.is_empty() {
            g.set_view_box(vb);
        }
        for p in platforms {
            g.platforms_mut().push(*p);
        }
        let mut ip = proto::IconPath::new();
        ip.set_d(d);
        if argb != 0 {
            ip.set_argb(argb);
        }
        g.paths_mut().push(ip);
        g
    };

    let mut bundle = proto::IconBundle::new();
    bundle.set_bundle_hash("icon1111");
    // 1. Non-iOS override for `search` (Android + Flutter only).
    bundle.glyphs_mut().push(make_glyph(
        "search",
        proto::IconFill::Unspecified,
        0,
        "M0 0L10 10",
        0,
        "",
        &[proto::Platform::Android, proto::Platform::Flutter],
    ));
    // 2. Explicit iOS override for `share`.
    bundle.glyphs_mut().push(make_glyph(
        "share",
        proto::IconFill::Unspecified,
        0,
        "M1 1L11 11",
        0,
        "",
        &[proto::Platform::Ios, proto::Platform::Android],
    ));
    // 3. Catalog `home` (outline + filled at default weight, plus 600 weight).
    bundle.glyphs_mut().push(make_glyph(
        "home",
        proto::IconFill::Outline,
        0,
        "M2 2L12 12",
        0,
        "",
        &[],
    ));
    bundle.glyphs_mut().push(make_glyph(
        "home",
        proto::IconFill::Filled,
        0,
        "M3 3L13 13",
        0,
        "",
        &[],
    ));
    bundle.glyphs_mut().push(make_glyph(
        "home",
        proto::IconFill::Filled,
        600,
        "M4 4L14 14",
        0,
        "",
        &[],
    ));
    // 4. Custom multi-color SVG `brand_mark`.
    bundle.glyphs_mut().push(make_glyph(
        "brand_mark",
        proto::IconFill::Unspecified,
        0,
        "M5 5L15 15",
        0xFF4285F4,
        "0 0 32 32",
        &[],
    ));
    // 5. `material:rocket_launch`.
    bundle.glyphs_mut().push(make_glyph(
        "material:rocket_launch",
        proto::IconFill::Filled,
        0,
        "M6 6L16 16",
        0,
        "",
        &[],
    ));
    let bundle_bytes = bundle.serialize().unwrap().to_vec();

    // Seed load populates active hash & `X-Aether-Icons-Hash` header.
    let mut seed = crate::repository_bundle_rust_proto::NativeAssetSeed::new();
    seed.set_platform("android");
    seed.set_protocol_epoch(aether_common::PROTOCOL_EPOCH);
    seed.set_icon_bundle(bundle_bytes.as_slice());
    assert!(load_native_seed(&seed.serialize().unwrap(), None));
    assert_eq!(active_native_asset_hash(NativeAssetKind::IconBundle), "icon1111");
    assert_eq!(
        aether_native_asset_headers()
            .get(aether_common::native_assets::ICONS_HASH_HEADER)
            .map(String::as_str),
        Some("icon1111")
    );

    let p_ios = i32::from(proto::Platform::Ios);
    let p_and = i32::from(proto::Platform::Android);
    let p_flt = i32::from(proto::Platform::Flutter);

    // Decision 4: `search` override excludes iOS (returns None so iOS draws SF Symbol),
    // while Android & Flutter receive the override!
    assert!(aether_resolve_icon_glyph("search".into(), 0, 0, p_ios).is_none());
    assert_eq!(
        aether_resolve_icon_glyph("search".into(), 0, 0, p_and).unwrap().paths[0].d,
        "M0 0L10 10"
    );
    assert_eq!(
        aether_resolve_icon_glyph("search".into(), 0, 0, p_flt).unwrap().paths[0].d,
        "M0 0L10 10"
    );
    // `share` explicitly lists `ios` -> iOS gets the override!
    assert_eq!(
        aether_resolve_icon_glyph("share".into(), 0, 0, p_ios).unwrap().paths[0].d,
        "M1 1L11 11"
    );

    // Decision 3: Catalog `home` returns None on iOS (SF Symbol `house`), styled glyph on
    // Android/Flutter, snapping weight 580 -> 600!
    assert!(aether_resolve_icon_glyph("home".into(), 0, 0, p_ios).is_none());
    assert_eq!(
        aether_resolve_icon_glyph("home".into(), 1, 0, p_and).unwrap().paths[0].d,
        "M2 2L12 12"
    );
    assert_eq!(
        aether_resolve_icon_glyph("home".into(), 0, 580, p_flt).unwrap().paths[0].d,
        "M4 4L14 14"
    );
    // Explicit `material:home` DOES draw on iOS!
    assert_eq!(
        aether_resolve_icon_glyph("material:home".into(), 0, 0, p_ios).unwrap().paths[0].d,
        "M3 3L13 13"
    );

    // Custom `brand_mark` and `app:brand_mark` draw on ALL platforms including iOS!
    for key in ["brand_mark", "app:brand_mark"] {
        let g = aether_resolve_icon_glyph(key.into(), 0, 0, p_ios).unwrap();
        assert_eq!(g.view_box, "0 0 32 32");
        assert_eq!(g.paths[0].argb, 0xFF4285F4);
        let raw_pb = aether_icon_glyph(key.into(), 0, 0, p_and);
        let parsed = proto::IconGlyph::parse(&raw_pb).unwrap();
        assert_eq!(parsed.paths().get(0).unwrap().argb(), 0xFF4285F4);
    }

    // `material:rocket_launch` draws on iOS, Android, and Flutter!
    for plat in [p_ios, p_and, p_flt] {
        assert_eq!(
            aether_resolve_icon_glyph("material:rocket_launch".into(), 0, 0, plat).unwrap().paths
                [0]
            .d,
            "M6 6L16 16"
        );
    }

    // `native_assets_to_fetch` requests `_aether/icons/icons.icon2222.pb` when stale and
    // unattached.
    let mut stale_resp = proto::LayoutResponse::new();
    stale_resp.set_icon_bundle_hash("icon2222");
    let fetches = native_assets_to_fetch(&stale_resp);
    assert_eq!(fetches.len(), 1);
    assert_eq!(fetches[0].kind, "icon_bundle");
    assert_eq!(fetches[0].path, "/_aether/icons/icons.icon2222.pb");

    // Session scopes isolate `GLOBAL_ICON_BUNDLE` and restore host bundle on `end_session`.
    let scope_id = aether_native_assets_begin_session();
    assert!(scope_id > 0);
    assert!(aether_resolve_icon_glyph("brand_mark".into(), 0, 0, p_ios).is_none());
    assert!(aether_native_assets_end_session());
    assert!(aether_resolve_icon_glyph("brand_mark".into(), 0, 0, p_ios).is_some());

    aether_clear_icon_bundle();
    let _ = load_native_seed(&[], None);
}
