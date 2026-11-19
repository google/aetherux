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

//! Color-scheme restyles, the state-style phase table and style overrides.

use super::*;

#[test]
fn color_scheme_restyle_reports_only_themed_nodes() {
    use crate::token_resolver::{set_color_scheme_dark, STYLE_STATE_HOVER};
    use layout_rust_proto::{PaintFacet, StyleRef, StyleSet, StyleTable};
    use protobuf::{Parse as _, Serialize as _};
    let _guard =
        crate::token_resolver::NATIVE_ASSETS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    crate::token_resolver::style_table_tests::load_color_tokens(
        "restyle_tokens",
        &[("rs.ink", "#101010"), ("rs.ink.dark", "#F0F0F0"), ("rs.flat", "#336699")],
    );
    // Paint 1 is the themed token, paint 2 the flat one. Set 1: themed; set 2: flat;
    // set 3: flat with a themed hover combo.
    let mut table = StyleTable::new();
    table.set_styles_hash("restyle_table");
    for (id, name) in [(1, "rs.ink"), (2, "rs.flat")] {
        table.tokens_mut().push(name);
        let mut s = layout_rust_proto::LayoutStyle::new();
        s.background_color_mut().set_token_id(id);
        table.paints_mut().push(PaintFacet::parse(&s.serialize().unwrap()).unwrap());
    }
    for (paints, states) in [(vec![1], 0), (vec![2], 0), (vec![2, 1], STYLE_STATE_HOVER)] {
        let mut set = StyleSet::new();
        for p in paints {
            let mut r = StyleRef::new();
            r.set_paint(p);
            set.combos_mut().push(r);
        }
        set.set_interaction_states(states);
        table.sets_mut().push(set);
    }
    crate::token_resolver::GLOBAL_STYLE_TABLE.write().unwrap().load_table(table);
    set_color_scheme_dark(false);

    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Box);
    for (id, set) in [("ink", 1), ("flat", 2), ("hov", 3)] {
        let mut n = UINode::new();
        n.set_id(id);
        n.set_type(NodeType::Box);
        n.set_style(set);
        root.children_mut().push(n);
    }
    // An override node owns its style and keeps the themed color a key; the tree bakes it.
    // Only the core writes an own style (ingest drops authored ones), so the screen is
    // indexed as the core leaves it rather than parsed.
    let mut own = UINode::new();
    own.set_id("own");
    own.set_type(NodeType::Box);
    own.layout_style_mut().background_color_mut().set_token_key("rs.ink");
    root.children_mut().push(own);
    let mut screen = UIScreen::new();
    screen.set_screen_id("restyle_screen");
    screen.set_root(root);
    let tree = UpbNodeTree::from_screen(screen);
    let bg = |t: &UpbNodeTree, h: NodeHandle| t.style(h).unwrap().background_color().argb();
    let (ink, flat, hov, own) = (
        tree.find_by_id("ink"),
        tree.find_by_id("flat"),
        tree.find_by_id("hov"),
        tree.find_by_id("own"),
    );
    assert_eq!(bg(&tree, ink), 0xFF101010);
    assert_eq!(bg(&tree, tree.hover_style(hov)), 0xFF101010);
    assert_eq!(bg(&tree, own), 0xFF101010, "renderers never see the own style's token_key");

    set_color_scheme_dark(true);
    let (dark, delta) = tree.with_restyled_slots();
    set_color_scheme_dark(false);
    let mut expected = vec![ink, hov, dark.hover_style(hov), own];
    expected.sort_unstable();
    assert_eq!(delta.changed_handles, expected, "only nodes using a themed color repaint");
    assert_eq!(delta.revision, tree.revision() + 1);
    assert_eq!(bg(&dark, ink), 0xFFF0F0F0);
    assert_eq!(bg(&dark, dark.hover_style(hov)), 0xFFF0F0F0);
    assert_eq!(bg(&dark, flat), 0xFF336699);
    assert_eq!(bg(&dark, hov), 0xFF336699);
    assert_eq!(bg(&dark, own), 0xFFF0F0F0);
    assert_eq!(bg(&tree, own), 0xFF101010);
    // The source tree is untouched; the light restyle of the dark tree flips back.
    assert_eq!(bg(&tree, ink), 0xFF101010);
    let (light, back) = dark.with_restyled_slots();
    assert_eq!(back.changed_handles, expected);
    assert_eq!(bg(&light, ink), 0xFF101010);
    assert_eq!(bg(&light, own), 0xFF101010);
    // Restyling for the theme a tree already has changes nothing: an equal re-bake of an own
    // style keeps its pointer.
    let (_, again) = light.with_restyled_slots();
    assert!(again.changed_handles.is_empty(), "{:?}", again.changed_handles);
}

/// Loads the C2 facet table: layouts 1/2 (flex-grow 1/2), text 1 (weight 700),
/// paints 1..=4 (four background colors). Sets: 1 = (L1, P1); 2 = (L1, P2), paint-only
/// apart from set 1; 3 = (L2, P1), layout-only apart; 4 = (L1, T1, P1), text apart;
/// 5 = hover|pressed with combos P1 / P2 / P3 / P4; 6 = focus|hover with combos
/// P1 / P4 / P2 / P3 (combo index = the active bits extracted in state-bit order).
pub(super) fn load_phase_table() {
    use crate::token_resolver::{STYLE_STATE_FOCUS, STYLE_STATE_HOVER, STYLE_STATE_PRESSED};
    use layout_rust_proto::{LayoutFacet, PaintFacet, StyleRef, StyleSet, StyleTable, TextFacet};
    use protobuf::{Parse as _, Serialize as _};
    let mut table = StyleTable::new();
    table.set_styles_hash("phase_table");
    for grow in [1.0, 2.0] {
        let mut s = layout_rust_proto::LayoutStyle::new();
        s.set_flex_grow(grow);
        table.layouts_mut().push(LayoutFacet::parse(&s.serialize().unwrap()).unwrap());
    }
    let mut s = layout_rust_proto::LayoutStyle::new();
    s.text_style_mut().set_font_weight(700);
    table.texts_mut().push(TextFacet::parse(&s.serialize().unwrap()).unwrap());
    for argb in [0xFF110000u32, 0xFF220000, 0xFF330000, 0xFF440000] {
        let mut s = layout_rust_proto::LayoutStyle::new();
        s.background_color_mut().set_argb(argb);
        table.paints_mut().push(PaintFacet::parse(&s.serialize().unwrap()).unwrap());
    }
    let sets: [(Vec<[u32; 3]>, u32); 6] = [
        (vec![[1, 0, 1]], 0),
        (vec![[1, 0, 2]], 0),
        (vec![[2, 0, 1]], 0),
        (vec![[1, 1, 1]], 0),
        (vec![[1, 0, 1], [1, 0, 2], [1, 0, 3], [1, 0, 4]], STYLE_STATE_HOVER | STYLE_STATE_PRESSED),
        (vec![[1, 0, 1], [1, 0, 4], [1, 0, 2], [1, 0, 3]], STYLE_STATE_FOCUS | STYLE_STATE_HOVER),
    ];
    for (combos, states) in sets {
        let mut set = StyleSet::new();
        for [l, t, p] in combos {
            let mut r = StyleRef::new();
            r.set_layout(l);
            r.set_text(t);
            r.set_paint(p);
            set.combos_mut().push(r);
        }
        set.set_interaction_states(states);
        table.sets_mut().push(set);
    }
    crate::token_resolver::GLOBAL_STYLE_TABLE.write().unwrap().load_table(table);
}

fn phase_tree(styles: &[(&str, u32)]) -> UpbNodeTree {
    use protobuf::Serialize as _;
    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Box);
    for (id, set) in styles {
        let mut n = UINode::new();
        n.set_id(*id);
        n.set_type(NodeType::Box);
        n.set_style(*set);
        root.children_mut().push(n);
    }
    let mut screen = UIScreen::new();
    screen.set_screen_id("phase_screen");
    screen.set_root(root);
    UpbNodeTree::parse(&screen.serialize().expect("serialize")).expect("parse")
}

#[test]
fn combo_index_and_mask_round_trip() {
    use crate::token_resolver::{
        combo_index_for_mask, STYLE_STATE_FOCUS, STYLE_STATE_FOCUS_VISIBLE, STYLE_STATE_HOVER,
        STYLE_STATE_PRESSED,
    };
    let states = STYLE_STATE_FOCUS | STYLE_STATE_HOVER | STYLE_STATE_PRESSED;
    for combo in 0..8u32 {
        let mask = mask_for_combo(states, combo);
        assert_eq!(mask & !states, 0, "combo {combo} maps inside the set's states");
        assert_eq!(combo_index_for_mask(states, mask), combo);
        // Bits the set does not style are ignored.
        assert_eq!(combo_index_for_mask(states, mask | STYLE_STATE_FOCUS_VISIBLE), combo);
    }
    assert_eq!(combo_index_for_mask(states, STYLE_STATE_HOVER | STYLE_STATE_PRESSED), 6);
    assert_eq!(combo_index_for_mask(STYLE_STATE_PRESSED, STYLE_STATE_PRESSED), 1);
}

#[test]
fn state_style_reads_cumulative_and_focus_combos() {
    use crate::token_resolver::{
        STYLE_STATE_FOCUS, STYLE_STATE_FOCUS_VISIBLE, STYLE_STATE_HOVER, STYLE_STATE_PRESSED,
    };
    let _guard =
        crate::token_resolver::NATIVE_ASSETS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    load_phase_table();
    let tree = phase_tree(&[("plain", 1), ("hp", 5), ("fh", 6)]);
    let bg = |h: NodeHandle| tree.style(h).unwrap().background_color().argb();
    let (plain, hp, fh) = (tree.find_by_id("plain"), tree.find_by_id("hp"), tree.find_by_id("fh"));
    let (hover, pressed, focus) = (STYLE_STATE_HOVER, STYLE_STATE_PRESSED, STYLE_STATE_FOCUS);

    assert_eq!(tree.interaction_states(plain), 0);
    assert_eq!(tree.interaction_states(hp), hover | pressed);
    assert_eq!(tree.interaction_states(fh), focus | hover);
    assert_eq!(tree.state_style(plain, hover | pressed), plain);

    assert_eq!(tree.state_style(hp, 0), hp);
    assert_eq!(bg(tree.state_style(hp, hover)), 0xFF220000);
    assert_eq!(tree.state_style(hp, hover), tree.hover_style(hp), "lone hover is the variant");
    assert_eq!(bg(tree.state_style(hp, pressed)), 0xFF330000);
    assert_eq!(tree.state_style(hp, pressed), tree.active_style(hp));
    assert_eq!(bg(tree.state_style(hp, hover | pressed)), 0xFF440000, "cumulative combo");
    assert_eq!(bg(tree.state_style(hp, hover | pressed | focus)), 0xFF440000);

    assert_eq!(bg(tree.state_style(fh, focus)), 0xFF440000);
    assert_eq!(bg(tree.state_style(fh, focus | STYLE_STATE_FOCUS_VISIBLE)), 0xFF440000);
    assert_eq!(bg(tree.state_style(fh, hover)), 0xFF220000);
    assert_eq!(bg(tree.state_style(fh, focus | hover)), 0xFF330000);
    assert_eq!(tree.state_style(fh, pressed), fh, "an unstyled state reads the base");

    assert_eq!(tree.style_ref(plain, 0), Some([1, 0, 1]));
    assert_eq!(tree.style_ref(hp, hover | pressed), Some([1, 0, 4]));
    assert_eq!(tree.style_ref(fh, focus), Some([1, 0, 4]));
    assert_eq!(tree.style_ref(INVALID_NODE_HANDLE, 0), None);
}

#[test]
fn phase_diff_names_the_facets_that_differ() {
    use crate::token_resolver::{
        STYLE_PHASE_ALL, STYLE_PHASE_LAYOUT, STYLE_PHASE_PAINT, STYLE_PHASE_TEXT,
    };
    let _guard =
        crate::token_resolver::NATIVE_ASSETS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    load_phase_table();
    let table = crate::token_resolver::GLOBAL_STYLE_TABLE.read().unwrap();
    assert_eq!(table.phase_diff(1, 1), 0);
    assert_eq!(table.phase_diff(1, 2), STYLE_PHASE_PAINT);
    assert_eq!(table.phase_diff(1, 3), STYLE_PHASE_LAYOUT);
    assert_eq!(table.phase_diff(1, 4), STYLE_PHASE_TEXT);
    assert_eq!(table.phase_diff(2, 3), STYLE_PHASE_LAYOUT | STYLE_PHASE_PAINT);
    // Every combo of the stateful set is compared: base equal, hover combos differ.
    assert_eq!(table.phase_diff(1, 5), STYLE_PHASE_PAINT);
    assert_eq!(table.phase_diff(1, 99), STYLE_PHASE_ALL, "a missing set is ALL");
    assert_eq!(table.phase_diff(0, 1), STYLE_PHASE_ALL);
}

#[test]
fn class_reselection_reports_its_phase() {
    use crate::token_resolver::{
        STYLE_PHASE_ALL, STYLE_PHASE_LAYOUT, STYLE_PHASE_PAINT, STYLE_PHASE_TEXT,
    };
    let _guard =
        crate::token_resolver::NATIVE_ASSETS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    load_phase_table();
    let tree = phase_tree(&[("a", 1), ("b", 1), ("c", 1)]);
    let (a, b, c) = (tree.find_by_id("a"), tree.find_by_id("b"), tree.find_by_id("c"));
    let reselect = |h: NodeHandle, set: u32, text: Option<&str>| {
        let mut copy = copy_node_shallow(tree.node(h).unwrap());
        copy.set_style(set);
        copy.class_selectors_mut().push("picked");
        // A bound text value costs what the linker stamped on its binding.
        let mut binding_phases = 0;
        if let Some(text) = text {
            copy.set_text_value(text);
            binding_phases = STYLE_PHASE_LAYOUT | STYLE_PHASE_TEXT;
        }
        TreeEdit::RebindNode { handle: h, node: copy, binding_phases }
    };
    let (next, delta) = tree.with_edits(vec![
        reselect(a, 2, None),
        reselect(b, 3, None),
        reselect(c, 2, Some("x")),
    ]);
    assert_eq!(delta.changed_handles, vec![a, b, c]);
    assert_eq!(
        delta.changed_phases,
        vec![STYLE_PHASE_PAINT, STYLE_PHASE_LAYOUT, STYLE_PHASE_ALL],
        "a text binding alongside a recoloring reselection adds its layout and text phases"
    );
    assert_eq!(next.style(a).unwrap().background_color().argb(), 0xFF220000);
    assert_eq!(next.style(b).unwrap().flex_grow(), 2.0);

    // Reselecting into a stateful set places its combo slots; the cumulative state reads
    // the new set's combo.
    let (stateful, delta) = next.with_edits(vec![TreeEdit::RebindNode {
        handle: a,
        node: {
            let mut copy = copy_node_shallow(next.node(a).unwrap());
            copy.set_style(5);
            copy
        },
        binding_phases: 0,
    }]);
    assert_eq!(delta.changed_phases, vec![STYLE_PHASE_PAINT]);
    let hp = stateful.state_style(
        a,
        crate::token_resolver::STYLE_STATE_HOVER | crate::token_resolver::STYLE_STATE_PRESSED,
    );
    assert_eq!(stateful.style(hp).unwrap().background_color().argb(), 0xFF440000);
    // And back: the combo slots are released, the base is read again.
    let (back, _) = stateful.with_edits(vec![TreeEdit::ReplaceNode {
        handle: a,
        node: {
            let mut copy = copy_node_shallow(stateful.node(a).unwrap());
            copy.set_style(1);
            copy
        },
    }]);
    assert_eq!(back.interaction_states(a), 0);
    assert_eq!(back.state_style(a, crate::token_resolver::STYLE_STATE_HOVER), a);

    // A paint-only binding (an aria or checked attribute) on an unchanged set is paint-only;
    // the same node as a plain replace (a server patch) is never narrowed.
    let same = || copy_node_shallow(back.node(b).unwrap());
    let (_, delta) = back.with_edits(vec![TreeEdit::RebindNode {
        handle: b,
        node: same(),
        binding_phases: STYLE_PHASE_PAINT,
    }]);
    assert_eq!(delta.changed_phases, vec![STYLE_PHASE_PAINT]);
    let (_, delta) = back.with_edits(vec![TreeEdit::ReplaceNode { handle: b, node: same() }]);
    assert_eq!(delta.changed_phases, vec![STYLE_PHASE_ALL]);
    // Stray bits outside the phase mask are dropped.
    let (_, delta) = back.with_edits(vec![TreeEdit::RebindNode {
        handle: b,
        node: same(),
        binding_phases: 0xF8,
    }]);
    assert_eq!(delta.changed_phases, vec![0]);
}

/// `node` selecting `set`, with a background `StyleOverride` evaluated to `background` laid
/// over the set's base style the way `AetherHostState::apply_style_overrides` lays it, or
/// without an own style for `None` (an unset override value).
fn with_background_override(node: UINodeView<'_>, set: u32, background: Option<&str>) -> UINode {
    let mut copy = copy_node_shallow(node);
    copy.set_style(set);
    copy.clear_layout_style();
    copy.applied_style_overrides_mut().clear();
    if let Some(value) = background {
        let field = layout_rust_proto::StyleField::Background;
        let mut style = crate::token_resolver::GLOBAL_STYLE_TABLE
            .read()
            .unwrap()
            .materialize_owned(set, 0)
            .expect("set");
        assert!(aether_style_kv::apply_style_override(&mut style, field, value));
        copy.set_layout_style(style);
        copy.applied_style_overrides_mut().push(field);
    }
    copy
}

#[test]
fn style_overrides_keep_the_set_and_report_their_facets() {
    use crate::token_resolver::{
        own_style_phases, STYLE_FACET_OWN, STYLE_PHASE_ALL, STYLE_PHASE_LAYOUT, STYLE_PHASE_PAINT,
        STYLE_STATE_HOVER, STYLE_STATE_PRESSED,
    };
    let _guard =
        crate::token_resolver::NATIVE_ASSETS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    load_phase_table();
    let base = phase_tree(&[("o", 1), ("h", 5)]);
    let (o, h) = (base.find_by_id("o"), base.find_by_id("h"));
    let green = Some("#00ff00");
    let (tree, delta) = base.with_edits(vec![
        TreeEdit::RebindNode {
            handle: o,
            node: with_background_override(base.node(o).unwrap(), 1, green),
            binding_phases: 0,
        },
        TreeEdit::RebindNode {
            handle: h,
            node: with_background_override(base.node(h).unwrap(), 5, green),
            binding_phases: 0,
        },
    ]);
    assert_eq!(delta.changed_phases, vec![STYLE_PHASE_PAINT, STYLE_PHASE_PAINT]);
    assert_eq!(own_style_phases(tree.node(o).unwrap()), STYLE_PHASE_PAINT);

    // The set's layout facet stays shared; the paint facet the override replaces is the
    // node's own.
    assert_eq!(tree.node(o).unwrap().style(), 1);
    assert_eq!(tree.style_ref(o, 0), Some([1, 0, STYLE_FACET_OWN]));
    assert_eq!(tree.style(o).unwrap().background_color().argb(), 0xFF00FF00);
    assert_eq!(tree.style(o).unwrap().flex_grow(), 1.0);

    // The override beats every interaction combo, as an inline style beats `:hover`.
    let hp = tree.state_style(h, STYLE_STATE_HOVER | STYLE_STATE_PRESSED);
    assert_eq!(tree.style(hp).unwrap().background_color().argb(), 0xFF00FF00);
    let hover = tree.state_style(h, STYLE_STATE_HOVER);
    assert_eq!(tree.style(hover).unwrap().background_color().argb(), 0xFF00FF00);

    // A new value repaints only; so does dropping the override, which restores the set.
    let replace = |t: &UpbNodeTree, set: u32, bg: Option<&str>| TreeEdit::RebindNode {
        handle: o,
        node: with_background_override(t.node(o).unwrap(), set, bg),
        binding_phases: 0,
    };
    let (blue, delta) = tree.with_edits(vec![replace(&tree, 1, Some("#0000ff"))]);
    assert_eq!(delta.changed_phases, vec![STYLE_PHASE_PAINT]);
    assert_eq!(blue.style(o).unwrap().background_color().argb(), 0xFF0000FF);
    let (unset, delta) = blue.with_edits(vec![replace(&blue, 1, None)]);
    assert_eq!(delta.changed_phases, vec![STYLE_PHASE_PAINT]);
    assert_eq!(unset.style_ref(o, 0), Some([1, 0, 1]));
    assert_eq!(unset.style(o).unwrap().background_color().argb(), 0xFF110000);

    // A reselection alongside the override adds the sets' facet diff.
    let (relaid, delta) = blue.with_edits(vec![replace(&blue, 3, Some("#0000ff"))]);
    assert_eq!(delta.changed_phases, vec![STYLE_PHASE_LAYOUT | STYLE_PHASE_PAINT]);
    assert_eq!(relaid.style(o).unwrap().flex_grow(), 2.0);

    // A direction the core writes (`dir="auto"`, a bound `dir`) is typed like an override:
    // it extends the list, and its facets (all of them: it mirrors the node) are reported.
    let mut dir = with_background_override(blue.node(o).unwrap(), 1, Some("#ff0000"));
    crate::token_resolver::set_core_layout_direction(
        &mut dir.as_mut(),
        layout_proto::LayoutDirection::Rtl,
    );
    assert_eq!(
        dir.applied_style_overrides().iter().collect::<Vec<_>>(),
        vec![layout_proto::StyleField::Background, layout_proto::StyleField::LayoutDirection]
    );
    assert_eq!(own_style_phases(dir.as_view()), STYLE_PHASE_ALL);
    let (dir_tree, delta) =
        blue.with_edits(vec![TreeEdit::RebindNode { handle: o, node: dir, binding_phases: 0 }]);
    assert_eq!(delta.changed_phases, vec![STYLE_PHASE_ALL]);
    assert_eq!(dir_tree.style_ref(o, 0), Some([STYLE_FACET_OWN; 3]));
    let style = dir_tree.style(o).unwrap();
    assert_eq!(style.layout_direction(), layout_proto::LayoutDirection::Rtl);
    assert_eq!(style.background_color().argb(), 0xFFFF0000);
    assert_eq!(style.flex_grow(), 1.0, "the set's other fields stay");
}
