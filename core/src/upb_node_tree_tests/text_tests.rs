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

//! Packed text spans and typography, fast-text eligibility, styled runs and bidi isolates.

use super::*;

#[test]
fn packed_text_spans_v2_carry_run_ref_and_rich_text_flags() {
    use layout_proto::{Action, FontVariation, InlineAttachment, StyledRun, TextDecorationStyle};

    // "a\u{FFFC} link more": a plain run (skipped: it changes nothing), an attachment, and a
    // wavy, rounded, varied run with an action.
    let mut p = UINode::new();
    p.set_id("p");
    p.set_type(NodeType::Text);
    p.set_text_value("a\u{FFFC} link more");
    let mut plain = StyledRun::new();
    plain.set_start_index(0);
    plain.set_length(1);
    p.styled_runs_mut().push(plain);
    let mut att = StyledRun::new();
    att.set_start_index(1);
    att.set_length(1);
    let mut a = InlineAttachment::new();
    a.set_url("https://example.com/badge.png");
    att.set_attachment(a);
    p.styled_runs_mut().push(att);
    let mut rich = StyledRun::new();
    rich.set_start_index(3);
    rich.set_length(4);
    rich.set_strikethrough(true);
    rich.set_decoration_style(TextDecorationStyle::Wavy);
    rich.set_background_color(0xFF00FF00);
    rich.set_background_radius(4.0);
    let mut v = FontVariation::new();
    v.set_tag("wdth");
    v.set_value(80.0);
    rich.font_variations_mut().push(v);
    let mut act = Action::new();
    act.set_trigger("onLongPress");
    rich.actions_mut().push(act);
    p.styled_runs_mut().push(rich);

    let mut c = leaf("c", "x");
    c.set_semantic_tag(layout_proto::SemanticTag::Strong);
    let mut q = UINode::new();
    q.set_id("q");
    q.set_type(NodeType::Text);
    q.set_semantic_tag(layout_proto::SemanticTag::P);
    q.children_mut().push(c);

    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Stack);
    root.children_mut().push(p);
    root.children_mut().push(q);
    let mut screen = UIScreen::new();
    screen.set_screen_id("spans_v2");
    screen.set_root(root);
    let tree = UpbNodeTree::parse(&screen.serialize().expect("serialize")).expect("parse");

    let spans = tree.text_spans(tree.find_by_id("p"));
    assert_eq!(spans.len(), 2);
    assert_eq!(spans[0].run_ref, 1);
    assert_eq!(spans[0].style_flags, PACKED_TEXT_SPAN_FLAG_ATTACHMENT);
    assert_eq!((spans[0].start_utf16, spans[0].end_utf16), (1, 2));
    assert_eq!(spans[1].run_ref, 2);
    assert_eq!(spans[1].bg_argb, 0xFF00FF00);
    assert_eq!(
        spans[1].style_flags,
        PACKED_TEXT_SPAN_FLAG_STRIKETHROUGH
            | (5 << PACKED_TEXT_SPAN_DECORATION_STYLE_SHIFT)
            | PACKED_TEXT_SPAN_FLAG_HAS_ACTIONS
            | PACKED_TEXT_SPAN_FLAG_ROUNDED_BG
            | (16 << PACKED_TEXT_SPAN_RADIUS_SHIFT)
            | PACKED_TEXT_SPAN_FLAG_HAS_VARIATIONS
            | PACKED_TEXT_SPAN_FLAG_AXES_BEYOND_FACE
    );

    let coalesced = tree.text_spans(tree.find_by_id("q"));
    assert_eq!(coalesced.len(), 1);
    assert_eq!(coalesced[0].run_ref, PACKED_TEXT_SPAN_RUN_REF_NONE);
}

#[test]
fn named_font_family_is_not_statically_fast_text_eligible() {
    let text_flags = 2u64 << RENDER_FLAG_NODE_TYPE_SHIFT;
    let family = |code: u64| code << TYPO_HI_FONT_FAMILY_SHIFT;
    assert!(fast_text_statically_eligible(text_flags, family(1), 0));
    assert!(fast_text_statically_eligible(text_flags, family(3), 0));
    // The host's font resolver may draw it; FastText only has the generic faces.
    assert!(!fast_text_statically_eligible(
        text_flags,
        family(u64::from(TYPO_FONT_FAMILY_NAMED)),
        0
    ));
}

#[test]
fn run_letter_spacing_and_font_family_pack_flags_fast_text_declines() {
    use layout_proto::StyledRun;
    let mut p = UINode::new();
    p.set_id("p");
    p.set_type(NodeType::Text);
    p.set_text_value("abcdefgh");
    for (start, spacing, family) in
        [(0, Some(1.5f32), ""), (2, None, "Custom Sans"), (4, Some(0.0), ""), (6, None, "")]
    {
        let mut run = StyledRun::new();
        run.set_start_index(start);
        run.set_length(2);
        run.set_weight(700);
        if let Some(s) = spacing {
            run.set_letter_spacing(s);
        }
        if !family.is_empty() {
            run.set_font_family(family);
        }
        p.styled_runs_mut().push(run);
    }
    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Stack);
    root.children_mut().push(p);
    let mut screen = UIScreen::new();
    screen.set_screen_id("spacing_family");
    screen.set_root(root);
    let tree = UpbNodeTree::parse(&screen.serialize().expect("serialize")).expect("parse");

    let spans = tree.text_spans(tree.find_by_id("p"));
    assert_eq!(spans.len(), 4);
    let flags = |i: usize| spans[i].style_flags;
    assert_ne!(flags(0) & PACKED_TEXT_SPAN_FLAG_HAS_LETTER_SPACING, 0);
    assert_eq!(flags(0) & PACKED_TEXT_SPAN_FLAG_HAS_FONT_FAMILY, 0);
    assert_ne!(flags(1) & PACKED_TEXT_SPAN_FLAG_HAS_FONT_FAMILY, 0);
    // Zero tracking is the default: nothing to draw differently.
    assert_eq!(flags(2) & PACKED_TEXT_SPAN_FLAG_HAS_LETTER_SPACING, 0);
    assert_eq!(
        flags(3)
            & (PACKED_TEXT_SPAN_FLAG_HAS_LETTER_SPACING | PACKED_TEXT_SPAN_FLAG_HAS_FONT_FAMILY),
        0
    );
    // The flags stay clear of the radius bits.
    assert_eq!(
        (PACKED_TEXT_SPAN_FLAG_HAS_LETTER_SPACING | PACKED_TEXT_SPAN_FLAG_HAS_FONT_FAMILY)
            & (PACKED_TEXT_SPAN_RADIUS_MASK << PACKED_TEXT_SPAN_RADIUS_SHIFT),
        0
    );
    assert!(packed_span_needs_platform_text(flags(0)));
    assert!(packed_span_needs_platform_text(flags(1)));
    assert!(!packed_span_needs_platform_text(flags(2)));
}

#[test]
fn styled_runs_and_runtime_coalesced_text_spans() {
    use layout_proto::{SemanticTag, StyledRun};

    // 1. Compile-time `styled_runs` with multi-byte UTF-8 ("🚀 " is 2 + 1 = 3 UTF-16 code units;
    //    "code" is 4 UTF-16 code units).
    let mut p1 = UINode::new();
    p1.set_id("p1");
    p1.set_type(NodeType::Text);
    p1.set_semantic_tag(SemanticTag::P);
    p1.set_text_value("🚀 code!");
    let mut run = StyledRun::new();
    run.set_start_index(3); // after "🚀 " (3 UTF-16 code units)
    run.set_length(4); // "code"
    run.set_semantic_tag(SemanticTag::Code);
    p1.styled_runs_mut().push(run);

    // 2. Runtime-coalesced inline children under `<p>` (`text_value` is empty).
    let mut p2 = UINode::new();
    p2.set_id("p2");
    p2.set_type(NodeType::Text);
    p2.set_semantic_tag(SemanticTag::P);
    let c_prefix = leaf("c_prefix", "Count: ");
    let mut c_val = leaf("c_val", "42");
    c_val.set_semantic_tag(SemanticTag::Strong);
    p2.children_mut().push(c_prefix);
    p2.children_mut().push(c_val);

    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Stack);
    root.children_mut().push(p1);
    root.children_mut().push(p2);

    let mut screen = UIScreen::new();
    screen.set_screen_id("spans_screen");
    screen.set_root(root);
    let tree = UpbNodeTree::parse(&screen.serialize().expect("serialize")).expect("parse");

    let p1_h = tree.find_by_id("p1");
    assert_ne!(tree.render_flags(p1_h) & RENDER_FLAG_TEXT_HAS_EXTRAS, 0);
    assert_eq!(tree.render_flags(p1_h) & RENDER_FLAG_IS_PLAIN_STATIC_TEXT, 0);
    assert_eq!(tree.coalesced_text(p1_h), None);
    let p1_spans = tree.text_spans(p1_h);
    assert_eq!(p1_spans.len(), 1);
    assert_eq!(p1_spans[0].start_utf16, 3); // "🚀" (2 UTF-16 units) + " " (1 unit) = 3
    assert_eq!(p1_spans[0].end_utf16, 7);
    assert_eq!(
        p1_spans[0].style_flags,
        PACKED_TEXT_SPAN_FLAG_MONOSPACE | PACKED_TEXT_SPAN_FLAG_CODE_PILL
    );

    let p2_h = tree.find_by_id("p2");
    assert_ne!(tree.render_flags(p2_h) & RENDER_FLAG_TEXT_HAS_EXTRAS, 0);
    assert_eq!(tree.coalesced_text(p2_h), Some("Count: 42"));
    let p2_spans = tree.text_spans(p2_h);
    assert_eq!(p2_spans.len(), 1);
    assert_eq!(p2_spans[0].start_utf16, 7);
    assert_eq!(p2_spans[0].end_utf16, 9);
    assert_eq!(p2_spans[0].style_flags, PACKED_TEXT_SPAN_FLAG_BOLD);

    // Editing child `c_val` in place re-coalesces `p2` and reports `p2` in `changed_handles`.
    let c_val_h = tree.find_by_id("c_val");
    let mut updated_val = copy_node_shallow(tree.node(c_val_h).unwrap());
    updated_val.set_text_value("100");
    let (tree2, delta) =
        tree.with_edits(vec![TreeEdit::ReplaceNode { handle: c_val_h, node: updated_val }]);
    assert!(delta.changed_handles.contains(&p2_h));
    assert_eq!(tree2.coalesced_text(p2_h), Some("Count: 100"));
    let p2_spans2 = tree2.text_spans(p2_h);
    assert_eq!(p2_spans2[0].start_utf16, 7);
    assert_eq!(p2_spans2[0].end_utf16, 10);

    // The coalesced-text stamp: 0 without coalesced text, non-zero with it, and a new value
    // whenever the string is rebuilt, so a handle-keyed renderer cache can detect the change.
    assert_eq!(tree.coalesced_text_rev(p1_h), 0, "styled_runs alone has no coalesced text");
    let rev1 = tree.coalesced_text_rev(p2_h);
    assert_ne!(rev1, 0);
    let rev2 = tree2.coalesced_text_rev(p2_h);
    assert_ne!(rev2, 0);
    assert_ne!(rev1, rev2, "re-coalescing must mint a new stamp");
    assert_eq!(tree.coalesced_text_rev(p2_h), rev1, "the old tree keeps its stamp");
    // An edit elsewhere leaves p2's coalesced text (and its stamp) alone.
    let p1_edit = copy_node_shallow(tree2.node(p1_h).unwrap());
    let (tree3, _) = tree2.with_edits(vec![TreeEdit::ReplaceNode { handle: p1_h, node: p1_edit }]);
    assert_eq!(tree3.coalesced_text_rev(p2_h), rev2);
}

#[test]
fn bdi_and_bdo_unicode_isolates_and_overrides_in_coalesced_and_standalone_text() {
    let linked = crate::test_link::lock();
    use layout_proto::{LayoutDirection, SemanticTag};

    // 1. Coalesced paragraph with <bdi> (auto -> FSI..PDI), <bdi dir="rtl"> (RLI..PDI), and <bdo
    //    dir="rtl"> (RLO..PDF).
    let mut c_prefix = leaf("c_prefix", "User: ");
    c_prefix.set_semantic_tag(SemanticTag::Span);

    let mut c_bdi_auto = leaf("c_bdi_auto", "إيان");
    c_bdi_auto.set_semantic_tag(SemanticTag::Bdi);
    c_bdi_auto.layout_style_mut().set_layout_direction(LayoutDirection::Auto);

    let mut c_mid = leaf("c_mid", " / ");
    c_mid.set_semantic_tag(SemanticTag::Span);

    let mut c_bdo_rtl = leaf("c_bdo_rtl", "ABC");
    c_bdo_rtl.set_semantic_tag(SemanticTag::Bdo);
    c_bdo_rtl.layout_style_mut().set_layout_direction(LayoutDirection::Rtl);
    c_bdo_rtl.layout_style_mut().text_style_mut().set_font_weight(700);

    let mut p_bidi = UINode::new();
    p_bidi.set_id("p_bidi");
    p_bidi.set_type(NodeType::Text);
    p_bidi.set_semantic_tag(SemanticTag::P);
    for c in [c_prefix, c_bdi_auto, c_mid, c_bdo_rtl] {
        p_bidi.children_mut().push(c);
    }

    // 2. Standalone <bdo dir="rtl"> leaf node.
    let mut standalone_bdo = leaf("standalone_bdo", "123-XYZ");
    standalone_bdo.set_semantic_tag(SemanticTag::Bdo);
    standalone_bdo.layout_style_mut().set_layout_direction(LayoutDirection::Rtl);

    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Stack);
    root.children_mut().push(p_bidi);
    root.children_mut().push(standalone_bdo);

    let mut screen = UIScreen::new();
    screen.set_screen_id("bidi_screen");
    screen.set_root(root);
    let tree =
        UpbNodeTree::parse(&linked.bytes(&screen.serialize().expect("serialize"))).expect("parse");

    let p_h = tree.find_by_id("p_bidi");
    assert_eq!(tree.coalesced_text(p_h), Some("User: \u{2068}إيان\u{2069} / \u{202E}ABC\u{202C}"));
    let spans = tree.text_spans(p_h);
    assert_eq!(spans.len(), 1);
    assert_eq!(spans[0].style_flags, PACKED_TEXT_SPAN_FLAG_BOLD);
    // "User: " (6) + "\u{2068}إيان\u{2069}" (6) + " / " (3) = 15; "\u{202E}ABC\u{202C}" = 5 ->
    // 15..20
    assert_eq!(spans[0].start_utf16, 15);
    assert_eq!(spans[0].end_utf16, 20);

    let bdo_h = tree.find_by_id("standalone_bdo");
    assert_eq!(tree.coalesced_text(bdo_h), Some("\u{202E}123-XYZ\u{202C}"));
    assert_ne!(tree.render_flags(bdo_h) & RENDER_FLAG_TEXT_HAS_EXTRAS, 0);
    assert_eq!(tree.render_flags(bdo_h) & RENDER_FLAG_IS_PLAIN_STATIC_TEXT, 0);
}

#[test]
fn packed_text_typography_encodes_scalar_and_semantic_fields() {
    let linked = crate::test_link::lock();
    use layout_proto::{FontStyle, SemanticTag, TextDecoration, TextTransform};

    // 1. Semantic H2 heading with a11y_heading_level = 2 and no other a11y props.
    let mut h2 = leaf("h2", "Section Title");
    h2.set_semantic_tag(SemanticTag::H2);
    h2.set_a11y_heading_level(2);

    // 2. Explicit scalar TextStyle overriding semantic defaults.
    let mut custom = leaf("custom", "Styled Body");
    custom.set_semantic_tag(SemanticTag::Em);
    custom.class_selectors_mut().push("card-label");
    let mut ls = custom.layout_style_mut();
    let mut ts = ls.text_style_mut();
    ts.font_size_mut().set_dp(18.5);
    ts.color_mut().set_argb(0xFF336699u32);
    ts.set_font_weight(600);
    ts.line_height_mut().set_percentage(1.4);
    ts.set_font_style(FontStyle::Normal); // overrides SemanticTag::Em italic default
    ts.set_font_family("'Roboto Mono', monospace");
    ts.set_text_decoration(TextDecoration::Underline);
    ts.set_text_align(layout_rust_proto::CssTextAlign::Center);
    ts.set_text_transform(TextTransform::Uppercase);

    // 3. Node with a theme class name: class names never change packed typography.
    let mut tut = leaf("tut", "Tutorial");
    tut.class_selectors_mut().push("tutorial-body-primary");

    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Stack);
    root.children_mut().push(h2);
    root.children_mut().push(custom);
    root.children_mut().push(tut);

    let mut screen = UIScreen::new();
    screen.set_screen_id("typo_screen");
    screen.set_root(root);
    let tree =
        UpbNodeTree::parse(&linked.bytes(&screen.serialize().expect("serialize"))).expect("parse");

    // Verify H2 semantic defaults + TYPO_FLAG_A11Y_HEADING_ONLY.
    let h2_h = tree.find_by_id("h2");
    let (h2_lo, h2_hi) = tree.text_typography(h2_h);
    assert_eq!(f32::from_bits((h2_lo & 0xFFFF_FFFF) as u32), 1.5);
    assert_eq!(
        (h2_hi >> TYPO_HI_FONT_SIZE_KIND_SHIFT) & TYPO_HI_FONT_SIZE_KIND_MASK,
        2,
        "H2 uses em scale kind"
    );
    assert_eq!((h2_hi >> TYPO_HI_FONT_WEIGHT_SHIFT) & TYPO_HI_FONT_WEIGHT_MASK, 700);
    assert_ne!(h2_hi & TYPO_FLAG_A11Y_HEADING_ONLY, 0);
    assert_eq!(h2_hi & TYPO_FLAG_HAS_CLASS_EXPR, 0);

    // Verify custom scalar TextStyle fields.
    let custom_h = tree.find_by_id("custom");
    let (c_lo, c_hi) = tree.text_typography(custom_h);
    assert_eq!(f32::from_bits((c_lo & 0xFFFF_FFFF) as u32), 18.5);
    assert_eq!((c_lo >> 32) as u32, 0xFF336699);
    assert_eq!(f32::from_bits((c_hi & 0xFFFF_FFFF) as u32), 1.4);
    assert_eq!((c_hi >> TYPO_HI_FONT_WEIGHT_SHIFT) & TYPO_HI_FONT_WEIGHT_MASK, 600);
    assert_eq!((c_hi >> TYPO_HI_FONT_SIZE_KIND_SHIFT) & TYPO_HI_FONT_SIZE_KIND_MASK, 1);
    assert_eq!((c_hi >> TYPO_HI_LINE_HEIGHT_KIND_SHIFT) & TYPO_HI_LINE_HEIGHT_KIND_MASK, 2);
    assert_eq!((c_hi >> TYPO_HI_COLOR_KIND_SHIFT) & TYPO_HI_COLOR_KIND_MASK, 1);
    assert_eq!(
        (c_hi >> TYPO_HI_FONT_STYLE_SHIFT) & TYPO_HI_FONT_STYLE_MASK,
        1,
        "explicit FONT_STYLE_NORMAL cancels semantic italic"
    );
    assert_eq!(
        (c_hi >> TYPO_HI_FONT_FAMILY_SHIFT) & TYPO_HI_FONT_FAMILY_MASK,
        3,
        "monospace family code"
    );
    assert_eq!((c_hi >> TYPO_HI_TEXT_DECORATION_SHIFT) & TYPO_HI_TEXT_DECORATION_MASK, 1);
    assert_eq!((c_hi >> TYPO_HI_TEXT_ALIGN_SHIFT) & TYPO_HI_TEXT_ALIGN_MASK, 5);
    assert_eq!((c_hi >> TYPO_HI_TEXT_TRANSFORM_SHIFT) & TYPO_HI_TEXT_TRANSFORM_MASK, 1);
    assert_eq!(c_hi & TYPO_FLAG_HAS_CLASS_EXPR, 0);
    assert_eq!(c_hi & TYPO_FLAG_A11Y_HEADING_ONLY, 0);

    // A class name alone sets no typography flag.
    let tut_h = tree.find_by_id("tut");
    let (_, tut_hi) = tree.text_typography(tut_h);
    assert_eq!(tut_hi & TYPO_FLAG_HAS_CLASS_EXPR, 0);
}

#[test]
fn styled_runs_resolve_their_precompiled_style() {
    use protobuf::{Parse as _, Serialize as _};
    // Loads the process-global style table.
    let _guard =
        crate::token_resolver::NATIVE_ASSETS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut style = layout_rust_proto::LayoutStyle::new();
    style.background_color_mut().set_argb(0xFF112233);
    let mut ts = style.text_style_mut();
    ts.color_mut().set_argb(0xFF445566);
    ts.set_font_weight(700);
    ts.set_font_style(layout_rust_proto::FontStyle::Italic);
    let mut table = layout_rust_proto::StyleTable::new();
    table.set_styles_hash("styled_runs_test");
    table
        .layouts_mut()
        .push(layout_rust_proto::LayoutFacet::parse(&style.serialize().unwrap()).unwrap());
    let mut set = layout_rust_proto::StyleSet::new();
    let mut r = layout_rust_proto::StyleRef::new();
    r.set_layout(1);
    set.combos_mut().push(r);
    table.sets_mut().push(set);
    crate::token_resolver::GLOBAL_STYLE_TABLE.write().unwrap().load_table(table);

    let mut para = leaf("para", "Hello World");
    let mut run = layout_rust_proto::StyledRun::new();
    run.set_start_index(6);
    run.set_length(5);
    run.class_selectors_mut().push("accent-pill");
    run.set_style(1);
    para.styled_runs_mut().push(run);

    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Box);
    root.children_mut().push(para);

    let mut screen = UIScreen::new();
    screen.set_screen_id("styled_run_cls_screen");
    screen.set_root(root);
    let tree = UpbNodeTree::parse(&screen.serialize().expect("serialize")).expect("parse");
    let para_h = tree.find_by_id("para");
    let spans = tree.text_spans(para_h);
    assert_eq!(spans.len(), 1);
    assert_eq!(spans[0].start_utf16, 6);
    assert_eq!(spans[0].end_utf16, 11);
    assert_eq!(spans[0].fg_argb, 0xFF445566);
    assert_eq!(spans[0].bg_argb, 0xFF112233);
    assert_eq!(spans[0].font_weight, 700);
    assert_ne!(spans[0].style_flags & PACKED_TEXT_SPAN_FLAG_BOLD, 0);
    assert_ne!(spans[0].style_flags & PACKED_TEXT_SPAN_FLAG_ITALIC, 0);
}

#[test]
fn nested_coalesced_inline_text_edit_refreshes_outer_ancestors() {
    use layout_proto::SemanticTag;

    let mut inner = leaf("inner", "42");
    inner.set_semantic_tag(SemanticTag::Strong);

    let mut link = UINode::new();
    link.set_id("link");
    link.set_type(NodeType::Text);
    link.set_semantic_tag(SemanticTag::A);
    link.children_mut().push(inner);

    let mut outer = UINode::new();
    outer.set_id("outer");
    outer.set_type(NodeType::Text);
    outer.set_semantic_tag(SemanticTag::P);
    outer.children_mut().push(leaf("prefix", "Count: "));
    outer.children_mut().push(link);

    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Stack);
    root.children_mut().push(outer);

    let mut screen = UIScreen::new();
    screen.set_screen_id("nested_coalesced_text");
    screen.set_root(root);
    let tree = UpbNodeTree::parse(&screen.serialize().expect("serialize")).expect("parse");

    let outer_h = tree.find_by_id("outer");
    let link_h = tree.find_by_id("link");
    let inner_h = tree.find_by_id("inner");
    assert_eq!(tree.coalesced_text(outer_h), Some("Count: 42"));
    let rev1 = tree.coalesced_text_rev(outer_h);

    // 1. ReplaceNode on nested grandchild `inner` refreshes `outer` and reports it in delta.
    let mut updated_inner = copy_node_shallow(tree.node(inner_h).unwrap());
    updated_inner.set_text_value("100");
    let (tree2, delta2) =
        tree.with_edits(vec![TreeEdit::ReplaceNode { handle: inner_h, node: updated_inner }]);
    assert!(delta2.changed_handles.contains(&outer_h));
    assert_eq!(tree2.coalesced_text(outer_h), Some("Count: 100"));
    let rev2 = tree2.coalesced_text_rev(outer_h);
    assert_ne!(rev2, rev1);

    // 2. ReplaceChildren on intermediate `link` also refreshes `outer`.
    let mut replacement = leaf("inner2", "200");
    replacement.set_semantic_tag(SemanticTag::Strong);
    let (tree3, delta3) = tree2.with_edits(vec![TreeEdit::ReplaceChildren {
        handle: link_h,
        children: vec![replacement],
    }]);
    assert!(delta3.changed_handles.contains(&outer_h));
    assert_eq!(tree3.coalesced_text(outer_h), Some("Count: 200"));
    assert_ne!(tree3.coalesced_text_rev(outer_h), rev2);
}

/// A `hidden` or `display: none` span is left out of the string its parent draws, and joins it
/// again once it shows.
#[test]
fn hidden_inline_text_is_left_out_of_the_coalesced_text() {
    let hidden = |id: &str, by_style: bool| {
        let mut n = leaf(id, " desktop only");
        if by_style {
            n.layout_style_mut().set_display(layout_proto::CssDisplay::None);
        } else {
            n.set_hidden(true);
        }
        n
    };
    for by_style in [false, true] {
        let mut outer = UINode::new();
        outer.set_id("outer");
        outer.set_type(NodeType::Text);
        outer.set_semantic_tag(layout_proto::SemanticTag::P);
        outer.children_mut().push(leaf("prefix", "Hello"));
        outer.children_mut().push(hidden("span", by_style));
        let mut root = UINode::new();
        root.set_id("root");
        root.set_type(NodeType::Stack);
        root.children_mut().push(outer);

        let mut screen = UIScreen::new();
        screen.set_root(root);
        let tree = UpbNodeTree::from_screen(screen);
        let (outer_h, span_h) = (tree.find_by_id("outer"), tree.find_by_id("span"));
        assert_eq!(tree.coalesced_text(outer_h), Some("Hello"), "by_style={by_style}");

        let edit = |t: &UpbNodeTree, node| {
            t.with_edits(vec![TreeEdit::ReplaceNode { handle: span_h, node }]).0
        };
        let shown = edit(&tree, leaf("span", " desktop only"));
        assert_eq!(shown.coalesced_text(outer_h), Some("Hello desktop only"));
        let again = edit(&shown, hidden("span", by_style));
        assert_eq!(again.coalesced_text(outer_h), Some("Hello"));
    }
}
