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

//! CSS text inheritance (`upb_node_tree_inherit`): a `TEXT` node's resolved style carries the
//! inherited text properties of its ancestors that it does not set itself.

use super::*;

const RED: u32 = 0xFFFF_0000;
const BLUE: u32 = 0xFF00_00FF;

fn node(id: &str, ty: NodeType) -> UINode {
    let mut n = UINode::new();
    n.set_id(id);
    n.set_type(ty);
    n
}

/// A box whose own style sets `color`, `font-size` and `font-weight`.
fn styled_box(id: &str, color: u32, size_dp: f32, weight: u32) -> UINode {
    let mut b = node(id, NodeType::Box);
    let mut ls = b.layout_style_mut();
    let mut ts = ls.text_style_mut();
    ts.color_mut().set_argb(color);
    ts.font_size_mut().set_dp(size_dp);
    ts.set_font_weight(weight);
    b
}

/// Own styles are what the core writes (ingest drops authored ones), so the screen is indexed
/// as the core leaves it rather than parsed.
fn tree_of(root: UINode) -> UpbNodeTree {
    let mut screen = UIScreen::new();
    screen.set_screen_id("inherit_screen");
    screen.set_root(root);
    UpbNodeTree::from_screen(screen)
}

fn text_color(t: &UpbNodeTree, id: &str) -> Option<u32> {
    let ls = t.style(t.find_by_id(id))?;
    (ls.has_text_style() && ls.text_style().has_color()).then(|| ls.text_style().color().argb())
}

fn font_size_dp(t: &UpbNodeTree, id: &str) -> Option<f32> {
    let ls = t.style(t.find_by_id(id))?;
    let ts = ls.text_style();
    (ts.has_font_size() && ts.font_size().has_dp()).then(|| ts.font_size().dp())
}

fn font_weight(t: &UpbNodeTree, id: &str) -> u32 {
    t.style(t.find_by_id(id)).map_or(0, |ls| ls.text_style().font_weight())
}

/// Lesson 05's chip: a box sets the color, its text child sets nothing.
#[test]
fn a_text_inherits_its_boxs_text_properties() {
    let mut chip = styled_box("chip", RED, 12.0, 700);
    chip.children_mut().push(leaf("label", "Lazy loaded"));
    let mut root = node("root", NodeType::Stack);
    root.children_mut().push(chip);
    let tree = tree_of(root);

    assert_eq!(text_color(&tree, "label"), Some(RED));
    assert_eq!(font_size_dp(&tree, "label"), Some(12.0));
    assert_eq!(font_weight(&tree, "label"), 700);
    // The packed typography the renderers draw from carries it too: an ARGB color.
    let (typo_lo, typo_hi) = tree.text_typography(tree.find_by_id("label"));
    assert_eq!((typo_hi >> TYPO_HI_COLOR_KIND_SHIFT) & TYPO_HI_COLOR_KIND_MASK, 1);
    assert_eq!((typo_lo >> 32) as u32, RED);
}

#[test]
fn inheritance_passes_through_unstyled_containers_and_own_values_win() {
    let mut outer = styled_box("outer", RED, 20.0, 400);
    let mut stack = node("stack", NodeType::Stack);
    let mut inner = node("inner", NodeType::Box);
    inner.layout_style_mut().text_style_mut().set_font_weight(700);
    inner.children_mut().push(leaf("deep", "Deep"));
    let mut own = leaf("own", "Own color");
    own.layout_style_mut().text_style_mut().color_mut().set_argb(BLUE);
    inner.children_mut().push(own);
    stack.children_mut().push(inner);
    outer.children_mut().push(stack);
    let tree = tree_of(outer);

    // Color and size from `outer`, through `stack`; weight from the nearer `inner`.
    assert_eq!(text_color(&tree, "deep"), Some(RED));
    assert_eq!(font_size_dp(&tree, "deep"), Some(20.0));
    assert_eq!(font_weight(&tree, "deep"), 700);
    // An explicit value is never overwritten; the rest is still inherited.
    assert_eq!(text_color(&tree, "own"), Some(BLUE));
    assert_eq!(font_size_dp(&tree, "own"), Some(20.0));
}

#[test]
fn containers_keep_their_own_styles() {
    let mut b = styled_box("b", RED, 16.0, 400);
    let mut inner = node("inner", NodeType::Box);
    inner.layout_style_mut().set_opacity(0.5);
    inner.children_mut().push(leaf("t", "T"));
    b.children_mut().push(inner);
    let tree = tree_of(b);
    // The inner box's style is its own message, not a merged copy carrying a text style.
    let inner_style = tree.style(tree.find_by_id("inner")).unwrap();
    assert!(!inner_style.has_text_style());
    assert_eq!(text_color(&tree, "t"), Some(RED));
}

/// `font-size: 0.75em` computes against the parent's font size, as in CSS.
#[test]
fn a_relative_font_size_computes_against_the_inherited_one() {
    let mut b = styled_box("b", RED, 20.0, 400);
    let mut small = leaf("small", "Small");
    small.layout_style_mut().text_style_mut().font_size_mut().set_percentage(0.75);
    b.children_mut().push(small);
    let mut mid = node("mid", NodeType::Box);
    mid.layout_style_mut().text_style_mut().font_size_mut().set_percentage(0.5);
    mid.children_mut().push(leaf("nested", "Nested"));
    b.children_mut().push(mid);
    let tree = tree_of(b);
    assert_eq!(font_size_dp(&tree, "small"), Some(15.0));
    // The intermediate box's relative size computes first; its child inherits 10dp.
    assert_eq!(font_size_dp(&tree, "nested"), Some(10.0));
}

#[test]
fn a_text_without_a_styled_ancestor_keeps_its_own_style() {
    let mut root = node("root", NodeType::Stack);
    let mut t = leaf("t", "T");
    t.layout_style_mut().text_style_mut().color_mut().set_argb(BLUE);
    root.children_mut().push(t);
    root.children_mut().push(leaf("plain", "Plain"));
    let tree = tree_of(root);
    assert_eq!(text_color(&tree, "t"), Some(BLUE));
    assert!(tree.style(tree.find_by_id("plain")).is_none());
}

/// A parent restyled at runtime (a bound color) recolors its text, and the text is reported.
#[test]
fn restyling_a_parent_reinherits_and_reports_its_texts() {
    let mut b = styled_box("b", RED, 16.0, 400);
    b.children_mut().push(leaf("t", "T"));
    let tree = tree_of(b);
    assert_eq!(text_color(&tree, "t"), Some(RED));

    let mut recolored = styled_box("b", BLUE, 16.0, 400);
    recolored.children_mut().push(leaf("t", "T"));
    let b_handle = tree.find_by_id("b");
    let (next, delta) =
        tree.with_edits(vec![TreeEdit::ReplaceNode { handle: b_handle, node: recolored }]);
    assert_eq!(text_color(&next, "t"), Some(BLUE));
    assert!(delta.changed_handles.contains(&next.find_by_id("t")), "{delta:?}");
}

/// Removing the parent's color takes the inherited one away again.
#[test]
fn unstyling_a_parent_removes_what_its_texts_inherited() {
    let mut b = styled_box("b", RED, 16.0, 400);
    b.children_mut().push(leaf("t", "T"));
    let tree = tree_of(b);
    let (next, _) = tree.with_edits(vec![TreeEdit::ReplaceNode {
        handle: tree.find_by_id("b"),
        node: node("b", NodeType::Box),
    }]);
    assert_eq!(text_color(&next, "t"), None);
}

/// New children (a list page, a re-rendered branch) inherit as they are mounted.
#[test]
fn new_children_inherit_on_mount() {
    let b = styled_box("b", RED, 16.0, 400);
    let tree = tree_of(b);
    let (next, _) = tree.with_edits(vec![TreeEdit::ReplaceChildren {
        handle: tree.find_by_id("b"),
        children: vec![leaf("fresh", "Fresh")],
    }]);
    assert_eq!(text_color(&next, "fresh"), Some(RED));
}

/// Rebinding a text without changing anything it inherits keeps the merged style it had.
#[test]
fn rebinding_a_text_reuses_its_merged_style() {
    let mut b = styled_box("b", RED, 16.0, 400);
    b.children_mut().push(leaf("t", "Before"));
    let tree = tree_of(b);
    let before = tree.style(tree.find_by_id("t")).unwrap().__unstable_as_raw_message();
    let (next, _) = tree.with_edits(vec![TreeEdit::ReplaceNode {
        handle: tree.find_by_id("t"),
        node: leaf("t", "After"),
    }]);
    let after = next.style(next.find_by_id("t")).unwrap().__unstable_as_raw_message();
    assert_eq!(before, after);
    assert_eq!(text_color(&next, "t"), Some(RED));
}

/// A lazy view's layout is its own tree; its root inherits from the lazy view it is mounted
/// under in the parent page.
#[test]
fn a_mounted_trees_root_inherits_from_its_mount_node() {
    let mut page = styled_box("page", RED, 18.0, 600);
    page.children_mut().push(node("lazy", NodeType::LazyView));
    let page = tree_of(page);
    let context = page.text_context_bytes_below(page.find_by_id("lazy"));
    assert!(context.is_some());

    let mut card = node("card", NodeType::Stack);
    card.children_mut().push(leaf("t", "Lazy loaded"));
    let mut own = leaf("own", "Own");
    own.layout_style_mut().text_style_mut().color_mut().set_argb(BLUE);
    card.children_mut().push(own);
    let lazy = tree_of(card);
    assert_eq!(text_color(&lazy, "t"), None);

    let (mounted, delta) = lazy.with_root_text_context(context);
    assert_eq!(text_color(&mounted, "t"), Some(RED));
    assert_eq!(font_size_dp(&mounted, "t"), Some(18.0));
    assert_eq!(font_weight(&mounted, "t"), 600);
    assert_eq!(text_color(&mounted, "own"), Some(BLUE));
    assert!(delta.changed_handles.contains(&mounted.find_by_id("t")), "{delta:?}");
    // Later edits keep inheriting from the mount node.
    let (next, _) = mounted.with_edits(vec![TreeEdit::ReplaceChildren {
        handle: mounted.find_by_id("card"),
        children: vec![leaf("fresh", "Fresh")],
    }]);
    assert_eq!(text_color(&next, "fresh"), Some(RED));
    // And so does a node the page sets nothing above.
    assert_eq!(page.text_context_bytes_below(page.find_by_id("missing")), None);
}

/// A hovered / pressed ancestor's color reaches a text whose color comes from that ancestor,
/// never one with its own color or a nearer ancestor's.
#[test]
fn a_text_takes_its_color_from_the_nearest_ancestor_that_sets_one() {
    let mut card = styled_box("card", RED, 16.0, 400);
    card.children_mut().push(leaf("direct", "Direct"));
    let mut inner = node("inner", NodeType::Box);
    inner.layout_style_mut().text_style_mut().color_mut().set_argb(BLUE);
    inner.children_mut().push(leaf("nested", "Nested"));
    card.children_mut().push(inner);
    let mut own = leaf("own", "Own");
    own.layout_style_mut().text_style_mut().color_mut().set_argb(BLUE);
    card.children_mut().push(own);
    let mut plain = node("plain", NodeType::Stack);
    plain.children_mut().push(leaf("uncolored", "Uncolored"));
    card.children_mut().push(plain);
    let tree = tree_of(card);
    let takes = |text: &str, from: &str| {
        tree.takes_text_color_from(tree.find_by_id(text), tree.find_by_id(from))
    };
    assert!(takes("direct", "card"));
    assert!(takes("uncolored", "card"));
    assert!(takes("uncolored", "plain"));
    assert!(!takes("nested", "card"), "the nearer inner box sets the color");
    assert!(takes("nested", "inner"));
    assert!(!takes("own", "card"), "an own color is never replaced");
    assert!(!takes("direct", "inner"), "not an ancestor");
}

/// A `color` transition track on the node a text inherits its color from animates the text's
/// color too (§17.3), never one with its own color or a nearer ancestor's.
#[test]
fn a_text_takes_its_color_transition_from_the_ancestor_it_inherits_its_color_from() {
    let color_track = || {
        let mut anim = layout_proto::AnimationConfig::new();
        let mut t = layout_proto::AnimationTrack::new();
        t.set_property(layout_proto::AnimatedPropertyType::AnimatedPropertyTextColor);
        t.set_transition_on_change(true);
        t.set_duration_ms(200);
        anim.tracks_mut().push(t);
        anim
    };
    let mut card = styled_box("card", RED, 16.0, 400);
    card.set_animation(color_track());
    card.children_mut().push(leaf("direct", "Direct"));
    let mut inner = node("inner", NodeType::Box);
    inner.layout_style_mut().text_style_mut().color_mut().set_argb(BLUE);
    inner.children_mut().push(leaf("nested", "Nested"));
    card.children_mut().push(inner);
    let mut own = leaf("own", "Own");
    own.layout_style_mut().text_style_mut().color_mut().set_argb(BLUE);
    card.children_mut().push(own);
    let mut own_track = leaf("own_track", "Own track");
    own_track.layout_style_mut().text_style_mut().color_mut().set_argb(BLUE);
    own_track.set_animation(color_track());
    card.children_mut().push(own_track);
    let mut plain = node("plain", NodeType::Stack);
    plain.children_mut().push(leaf("uncolored", "Uncolored"));
    card.children_mut().push(plain);
    // A track between the text and the color setter animates the color it passes on (CSS).
    let mut mid = node("mid", NodeType::Box);
    mid.set_animation(color_track());
    mid.children_mut().push(leaf("via_mid", "Via mid"));
    card.children_mut().push(mid);
    // A mount-only track is no change transition (colors are change-only).
    let mut mounts = node("mounts", NodeType::Box);
    mounts.layout_style_mut().text_style_mut().color_mut().set_argb(BLUE);
    let mut mount_only = color_track();
    mount_only.tracks_mut().get_mut(0).unwrap().set_transition_on_change(false);
    mount_only.tracks_mut().get_mut(0).unwrap().set_animate_on_mount(true);
    mounts.set_animation(mount_only);
    mounts.children_mut().push(leaf("mounted", "Mounted"));
    card.children_mut().push(mounts);
    // A variant button resets the color its label inherits.
    let mut button = node("button", NodeType::Button);
    button.set_variant(layout_proto::ComponentVariant::Primary);
    button.children_mut().push(leaf("label", "Label"));
    card.children_mut().push(button);
    let tree = tree_of(card);
    let source = |id: &str| tree.text_color_transition_source(tree.find_by_id(id));
    assert_eq!(source("via_mid"), Some(tree.find_by_id("mid")));
    assert_eq!(source("mounted"), None);
    assert_eq!(source("label"), None, "a variant button resets the inherited color");
    assert!(!tree.takes_text_color_from(tree.find_by_id("label"), tree.find_by_id("card")));
    let card_handle = tree.find_by_id("card");
    assert_eq!(source("direct"), Some(card_handle));
    assert_eq!(source("uncolored"), Some(card_handle));
    assert_eq!(source("card"), Some(card_handle), "the track's own node");
    assert_eq!(source("nested"), None, "the nearer inner box sets the color, without a track");
    assert_eq!(source("own"), None, "an own color is never animated by an ancestor");
    assert_eq!(source("own_track"), Some(tree.find_by_id("own_track")));
    assert_eq!(tree.text_color_transition_source(-1), None);

    // A screen without any color track pays nothing and finds none.
    let mut bare = styled_box("bare", RED, 16.0, 400);
    bare.children_mut().push(leaf("t", "T"));
    let bare = tree_of(bare);
    assert_eq!(bare.text_color_transition_source(bare.find_by_id("t")), None);
}

/// An input inherits what the web's reset gives it (`font-family`, `font-size`, `line-height`,
/// `color`), not `font-weight`; a sized one keeps its built-in font size.
#[test]
fn inputs_inherit_font_and_color_as_the_web_reset_gives_them() {
    let mut form = styled_box("form", RED, 20.0, 700);
    form.layout_style_mut().text_style_mut().set_font_family("Serif Display");
    form.children_mut().push(node("plain_input", NodeType::Input));
    let mut sized = node("sized_input", NodeType::Input);
    sized.set_size(layout_proto::ComponentSize::Sm);
    form.children_mut().push(sized);
    let tree = tree_of(form);

    assert_eq!(text_color(&tree, "plain_input"), Some(RED));
    assert_eq!(font_size_dp(&tree, "plain_input"), Some(20.0));
    assert_eq!(font_weight(&tree, "plain_input"), 0, "inputs do not inherit font-weight");
    let family = |id: &str| {
        tree.style(tree.find_by_id(id)).map(|ls| ls.text_style().font_family().to_string())
    };
    assert_eq!(family("plain_input").as_deref(), Some("Serif Display"));
    assert_eq!(text_color(&tree, "sized_input"), Some(RED));
    assert_eq!(font_size_dp(&tree, "sized_input"), None, "its size class sets the font size");
}

/// An icon or SVG takes its parent's color (`currentColor`) and nothing else.
#[test]
fn icons_and_svgs_inherit_color_only() {
    let mut row = styled_box("row", RED, 20.0, 700);
    row.children_mut().push(node("icon", NodeType::Icon));
    row.children_mut().push(node("svg", NodeType::Svg));
    let tree = tree_of(row);
    for id in ["icon", "svg"] {
        assert_eq!(text_color(&tree, id), Some(RED), "{id}");
        assert_eq!(font_size_dp(&tree, id), None, "{id}");
        assert_eq!(font_weight(&tree, id), 0, "{id}");
    }
}

/// A variant button's label takes the variant's color (the native builder's, `.ae-button-*`
/// on the web), not its container's; a sized button's label its size class's font size. An
/// unstyled button's label inherits both, as the web's `button { color: inherit }` does.
#[test]
fn button_variants_and_sizes_stop_their_labels_inheriting() {
    let mut card = styled_box("card", RED, 20.0, 400);
    let mut ghost = node("ghost", NodeType::Button);
    ghost.set_variant(layout_proto::ComponentVariant::Ghost);
    ghost.children_mut().push(leaf("ghost_label", "Ghost"));
    card.children_mut().push(ghost);
    let mut small = node("small", NodeType::Button);
    small.set_size(layout_proto::ComponentSize::Sm);
    small.children_mut().push(leaf("small_label", "Small"));
    card.children_mut().push(small);
    let mut plain = node("plain", NodeType::Button);
    plain.children_mut().push(leaf("plain_label", "Plain"));
    card.children_mut().push(plain);
    let mut own = node("own", NodeType::Button);
    own.set_variant(layout_proto::ComponentVariant::Primary);
    own.layout_style_mut().text_style_mut().color_mut().set_argb(BLUE);
    own.children_mut().push(leaf("own_label", "Own"));
    card.children_mut().push(own);
    let tree = tree_of(card);

    assert_eq!(text_color(&tree, "ghost_label"), None);
    assert_eq!(font_size_dp(&tree, "ghost_label"), Some(20.0));
    assert_eq!(text_color(&tree, "small_label"), Some(RED));
    assert_eq!(font_size_dp(&tree, "small_label"), None);
    assert_eq!(text_color(&tree, "plain_label"), Some(RED));
    assert_eq!(font_size_dp(&tree, "plain_label"), Some(20.0));
    // A button's own color still reaches its label.
    assert_eq!(text_color(&tree, "own_label"), Some(BLUE));
}

/// A button's label does not wrap (the web's `button { white-space: nowrap }`), unless the
/// button's own style sets `white-space`; a text outside a button is unaffected.
#[test]
fn button_labels_inherit_nowrap() {
    use layout_proto::CssWhiteSpace;
    let mut row = node("row", NodeType::Stack);
    let mut button = node("button", NodeType::Button);
    let mut inner = node("inner", NodeType::Box);
    inner.children_mut().push(leaf("deep_label", "Deep"));
    button.children_mut().push(leaf("label", "+ Yellow"));
    button.children_mut().push(inner);
    row.children_mut().push(button);
    let mut wrapping = node("wrapping", NodeType::Button);
    wrapping.layout_style_mut().text_style_mut().set_white_space(CssWhiteSpace::Normal);
    wrapping.children_mut().push(leaf("wrapping_label", "Wraps"));
    row.children_mut().push(wrapping);
    row.children_mut().push(leaf("outside", "Outside"));
    let tree = tree_of(row);
    let white_space = |id: &str| {
        tree.style(tree.find_by_id(id))
            .map_or(CssWhiteSpace::Unspecified, |ls| ls.text_style().white_space())
    };
    assert_eq!(white_space("label"), CssWhiteSpace::Nowrap);
    assert_eq!(white_space("deep_label"), CssWhiteSpace::Nowrap);
    assert_eq!(white_space("wrapping_label"), CssWhiteSpace::Normal);
    assert_eq!(white_space("outside"), CssWhiteSpace::Unspecified);
}

#[test]
fn text_decoration_and_decoration_style_inherit_from_ancestors_and_semantic_tags() {
    use layout_proto::{SemanticTag, TextDecoration, TextDecorationStyle};
    let mut card = node("card", NodeType::Box);
    card.layout_style_mut().text_style_mut().set_text_decoration(TextDecoration::Underline);
    card.layout_style_mut().text_style_mut().set_decoration_style(TextDecorationStyle::Wavy);
    card.children_mut().push(leaf("underlined", "Underlined"));

    let mut del_box = node("del_box", NodeType::Box);
    del_box.set_semantic_tag(SemanticTag::Del);
    del_box.children_mut().push(leaf("struck", "Struck"));
    card.children_mut().push(del_box);

    let mut paragraph = leaf("para", "Hello ");
    let mut u_span = leaf("u_span", "world");
    u_span.set_semantic_tag(SemanticTag::U);
    paragraph.children_mut().push(u_span);
    card.children_mut().push(paragraph);

    let tree = tree_of(card);

    let underlined_ls = tree.style(tree.find_by_id("underlined")).unwrap();
    assert_eq!(underlined_ls.text_style().text_decoration(), TextDecoration::Underline);
    assert_eq!(underlined_ls.text_style().decoration_style(), TextDecorationStyle::Wavy);

    let struck_ls = tree.style(tree.find_by_id("struck")).unwrap();
    assert_eq!(struck_ls.text_style().text_decoration(), TextDecoration::LineThrough);
    assert_eq!(struck_ls.text_style().decoration_style(), TextDecorationStyle::Wavy);

    // Rebinding the container to remove underline updates both descendants and coalesced spans.
    let card_plain = node("card", NodeType::Box);
    let card_handle = tree.find_by_id("card");
    let (next, delta) = tree.with_edits(vec![TreeEdit::RebindNode {
        handle: card_handle,
        node: card_plain,
        binding_phases: crate::token_resolver::STYLE_PHASE_ALL,
    }]);
    assert!(delta.changed_handles.contains(&next.find_by_id("underlined")));
    assert_eq!(
        next.style(next.find_by_id("underlined")).map(|ls| ls.text_style().text_decoration()),
        None
    );
    assert_eq!(
        next.style(next.find_by_id("struck")).unwrap().text_style().text_decoration(),
        TextDecoration::LineThrough
    );
}

#[test]
fn accent_color_inherits_onto_controls_and_progress() {
    let mut form = node("form", NodeType::Box);
    form.layout_style_mut().accent_color_mut().set_argb(RED);
    for (id, ty) in [
        ("cb", NodeType::Checkbox),
        ("radio", NodeType::RadioButton),
        ("slider", NodeType::Slider),
        ("sw", NodeType::Switch),
        ("prog", NodeType::Progress),
    ] {
        form.children_mut().push(node(id, ty));
    }
    let mut own_cb = node("own_cb", NodeType::Checkbox);
    own_cb.layout_style_mut().accent_color_mut().set_argb(BLUE);
    form.children_mut().push(own_cb);
    form.children_mut().push(node("plain_box", NodeType::Box));
    let tree = tree_of(form);

    let accent = |t: &UpbNodeTree, id: &str| {
        let ls = t.style(t.find_by_id(id))?;
        ls.has_accent_color().then(|| ls.accent_color().argb())
    };
    for id in ["cb", "radio", "slider", "sw", "prog"] {
        assert_eq!(accent(&tree, id), Some(RED), "{id}");
    }
    assert_eq!(accent(&tree, "own_cb"), Some(BLUE));
    assert_eq!(accent(&tree, "plain_box"), None);
}

#[test]
fn list_style_type_inherits_onto_list_and_items_from_css_or_marker() {
    use layout_proto::{ListMarkerStyle, ListStyleType, SemanticTag};
    let mut section = node("section", NodeType::Box);
    section.layout_style_mut().set_list_style_type(ListStyleType::Square);

    let mut ul = node("ul", NodeType::Box);
    ul.set_semantic_tag(SemanticTag::Ul);
    let mut li1 = node("li1", NodeType::Box);
    li1.set_semantic_tag(SemanticTag::Li);
    ul.children_mut().push(li1);
    let mut li_own = node("li_own", NodeType::Box);
    li_own.set_semantic_tag(SemanticTag::Li);
    li_own.layout_style_mut().set_list_style_type(ListStyleType::Circle);
    ul.children_mut().push(li_own);
    section.children_mut().push(ul);

    let mut ol = node("ol", NodeType::Box);
    ol.set_semantic_tag(SemanticTag::Ol);
    ol.list_marker_mut().set_style(ListMarkerStyle::UpperRoman);
    let mut ol_li = node("ol_li", NodeType::Box);
    ol_li.set_semantic_tag(SemanticTag::Li);
    ol.children_mut().push(ol_li);
    section.children_mut().push(ol);

    let tree = tree_of(section);
    let list_type = |id: &str| tree.style(tree.find_by_id(id)).map(|ls| ls.list_style_type());
    assert_eq!(list_type("ul"), Some(ListStyleType::Square));
    assert_eq!(list_type("li1"), Some(ListStyleType::Square));
    assert_eq!(list_type("li_own"), Some(ListStyleType::Circle));
    assert_eq!(list_type("ol"), Some(ListStyleType::UpperRoman));
    assert_eq!(list_type("ol_li"), Some(ListStyleType::UpperRoman));
}

#[test]
fn pointer_events_inherits_and_allows_auto_override() {
    use layout_proto::CssPointerEvents;
    let mut hud = node("hud", NodeType::Box);
    hud.layout_style_mut().set_pointer_events(CssPointerEvents::None);

    let label = leaf("label", "Pass through");
    let mut btn = node("btn", NodeType::Button);
    btn.layout_style_mut().set_pointer_events(CssPointerEvents::Auto);
    btn.children_mut().push(leaf("btn_label", "Click me"));

    hud.children_mut().push(label);
    hud.children_mut().push(btn);

    let tree = tree_of(hud);
    let pe = |id: &str| tree.style(tree.find_by_id(id)).map(|ls| ls.pointer_events());
    assert_eq!(pe("hud"), Some(CssPointerEvents::None));
    assert_eq!(pe("label"), Some(CssPointerEvents::None));
    assert_eq!(pe("btn"), Some(CssPointerEvents::Auto));
    assert_eq!(pe("btn_label"), Some(CssPointerEvents::Auto));
    assert_ne!(
        tree.render_flags(tree.find_by_id("label")) & aether_render_flags::RENDER_FLAG_HAS_TAP_OR_NAV,
        0
    );
}

#[test]
fn lazy_view_root_text_context_updates_after_mount_when_parent_style_changes() {
    let mut parent_box = styled_box("card", RED, 18.0, 600);
    parent_box.layout_style_mut().accent_color_mut().set_argb(RED);
    parent_box.children_mut().push(node("lazy", NodeType::LazyView));
    let parent_tree = tree_of(parent_box);
    let lazy_handle = parent_tree.find_by_id("lazy");

    // Mount lazy subtree with a root `TEXT` node and a child `Checkbox`.
    let mut sub_root = node("sub_root", NodeType::Box);
    sub_root.children_mut().push(leaf("sub_text", "Inside lazy"));
    sub_root.children_mut().push(node("sub_cb", NodeType::Checkbox));
    let sub_tree = tree_of(sub_root);
    let ctx1 = parent_tree.text_context_bytes_below(lazy_handle);
    let (sub_tree, delta1) = sub_tree.with_root_text_context(ctx1);
    assert!(!delta1.changed_handles.is_empty());
    assert_eq!(text_color(&sub_tree, "sub_text"), Some(RED));
    assert_eq!(sub_tree.style(sub_tree.find_by_id("sub_cb")).unwrap().accent_color().argb(), RED);

    // Later change to parent's style invalidates the `LazyView` slot and updates the mounted tree.
    let mut updated_card = styled_box("card", BLUE, 22.0, 700);
    updated_card.layout_style_mut().accent_color_mut().set_argb(BLUE);
    let card_handle = parent_tree.find_by_id("card");
    let (parent_tree2, parent_delta) = parent_tree.with_edits(vec![TreeEdit::RebindNode {
        handle: card_handle,
        node: updated_card,
        binding_phases: crate::token_resolver::STYLE_PHASE_ALL,
    }]);
    let lazy_handle2 = parent_tree2.find_by_id("lazy");
    assert!(
        parent_delta.changed_handles.contains(&lazy_handle2),
        "ancestor style change must invalidate LAZY_VIEW slot so native clients re-sync"
    );

    let ctx2 = parent_tree2.text_context_bytes_below(lazy_handle2);
    assert_ne!(sub_tree.root_text_context_bytes(), ctx2.as_deref());
    let (sub_tree2, delta2) = sub_tree.with_root_text_context(ctx2.clone());
    assert!(delta2.changed_handles.contains(&sub_tree2.find_by_id("sub_text")));
    assert!(delta2.changed_handles.contains(&sub_tree2.find_by_id("sub_cb")));
    assert_eq!(text_color(&sub_tree2, "sub_text"), Some(BLUE));
    assert_eq!(font_size_dp(&sub_tree2, "sub_text"), Some(22.0));
    assert_eq!(
        sub_tree2.style(sub_tree2.find_by_id("sub_cb")).unwrap().accent_color().argb(),
        BLUE
    );
    assert_eq!(sub_tree2.root_text_context_bytes(), ctx2.as_deref());

    // Restyling for a theme change when no inherited or own colors are theme-varying reports
    // no spurious changes for slots with inherited styles.
    let (_, restyle_delta) = parent_tree2.with_restyled_slots();
    assert!(restyle_delta.changed_handles.is_empty(), "{:?}", restyle_delta.changed_handles);
    let (_, sub_restyle_delta) = sub_tree2.with_restyled_slots();
    assert!(
        sub_restyle_delta.changed_handles.is_empty(),
        "{:?}",
        sub_restyle_delta.changed_handles
    );
}

/// The browser's button stylesheet resets `letter-spacing`, `text-transform`, `font-style` and
/// `text-shadow` on a `<button>`, and a text decoration does not reach into it, so a button's
/// label does not take them from the button's ancestors; its own style still sets them.
#[test]
fn buttons_stop_their_labels_inheriting_what_the_browser_resets() {
    use layout_proto::{FontStyle, TextDecoration, TextTransform};
    let mut card = node("card", NodeType::Box);
    {
        let mut ls = card.layout_style_mut();
        let mut ts = ls.text_style_mut();
        ts.letter_spacing_mut().set_dp(2.0);
        ts.set_text_transform(TextTransform::Uppercase);
        ts.set_font_style(FontStyle::Italic);
        ts.set_text_decoration(TextDecoration::Underline);
        ts.line_height_mut().set_dp(30.0);
    }
    let mut button = node("button", NodeType::Button);
    button.children_mut().push(leaf("label", "Go"));
    card.children_mut().push(button);
    let mut shouty = node("shouty", NodeType::Button);
    shouty.layout_style_mut().text_style_mut().set_text_transform(TextTransform::Uppercase);
    shouty.children_mut().push(leaf("shouty_label", "Go"));
    card.children_mut().push(shouty);
    card.children_mut().push(leaf("outside", "Text"));
    let tree = tree_of(card);
    let ts = |id: &str| tree.style(tree.find_by_id(id)).unwrap().text_style().to_owned();

    let label = ts("label");
    assert!(!label.has_letter_spacing());
    assert_eq!(label.text_transform(), TextTransform::None);
    assert_eq!(label.font_style(), FontStyle::Unspecified);
    assert_eq!(label.text_decoration(), TextDecoration::None);
    assert_eq!(label.line_height().dp(), 30.0, "line-height still inherits");
    assert_eq!(ts("shouty_label").text_transform(), TextTransform::Uppercase);
    assert_eq!(ts("outside").text_transform(), TextTransform::Uppercase);
    // The button's own style takes the line-height for its direct label.
    assert_eq!(ts("button").line_height().dp(), 30.0);
}

/// A checkbox's or switch's inline label inherits what the web's `label` / `.ae-form-label`
/// rules leave to inheritance, not the family, size, weight or color they fix.
#[test]
fn control_labels_inherit_what_the_label_rules_leave() {
    use layout_proto::TextTransform;
    let mut card = styled_box("card", RED, 20.0, 700);
    card.layout_style_mut().text_style_mut().set_text_transform(TextTransform::Uppercase);
    card.layout_style_mut().text_style_mut().letter_spacing_mut().set_dp(1.5);
    card.children_mut().push(node("check", NodeType::Checkbox));
    card.children_mut().push(node("toggle", NodeType::Switch));
    let tree = tree_of(card);
    for id in ["check", "toggle"] {
        let ts = tree.style(tree.find_by_id(id)).unwrap().text_style().to_owned();
        assert_eq!(ts.text_transform(), TextTransform::Uppercase, "{id}");
        assert_eq!(ts.letter_spacing().dp(), 1.5, "{id}");
        assert_eq!(text_color(&tree, id), None, "{id}");
        assert_eq!(font_size_dp(&tree, id), None, "{id}");
        assert_eq!(font_weight(&tree, id), 0, "{id}");
    }
}

/// A list item's marker and coalesced runs draw in its inherited typography: it receives every
/// text property, and its packed typography carries them.
#[test]
fn list_items_inherit_text_properties_for_their_markers() {
    let mut list = styled_box("list", RED, 18.0, 600);
    list.set_semantic_tag(layout_proto::SemanticTag::Ul);
    let mut item = node("item", NodeType::Box);
    item.set_semantic_tag(layout_proto::SemanticTag::Li);
    item.children_mut().push(leaf("item_text", "One"));
    list.children_mut().push(item);
    let tree = tree_of(list);
    assert_eq!(text_color(&tree, "item"), Some(RED));
    assert_eq!(font_size_dp(&tree, "item"), Some(18.0));
    assert_eq!(font_weight(&tree, "item"), 600);
    let (typo_lo, typo_hi) = tree.text_typography(tree.find_by_id("item"));
    assert_eq!((typo_lo >> 32) as u32, RED);
    assert_eq!((typo_hi >> TYPO_HI_COLOR_KIND_SHIFT) & TYPO_HI_COLOR_KIND_MASK, 1);
}

/// Whitespace in a text's value collapses as the web renders it: every run of spaces, tabs and
/// newlines under `normal` / `nowrap`, spaces only under `pre-line`, nothing under `pre` or in a
/// `<pre>`; a text that is an inline run of another keeps one space at its ends.
#[test]
fn text_whitespace_collapses_like_the_web() {
    use layout_proto::{CssWhiteSpace, SemanticTag};
    let mut root = node("root", NodeType::Stack);
    root.children_mut().push(leaf("normal", "  Hello \n\t  world  "));
    root.children_mut().push(leaf("clean", "Hello world"));
    let mut pre_line = leaf("pre_line", "a  b \n  c");
    pre_line.layout_style_mut().text_style_mut().set_white_space(CssWhiteSpace::PreLine);
    root.children_mut().push(pre_line);
    let mut pre = leaf("pre", "a  b\n  c");
    pre.layout_style_mut().text_style_mut().set_white_space(CssWhiteSpace::Pre);
    root.children_mut().push(pre);
    let mut block = node("block", NodeType::Box);
    block.set_semantic_tag(SemanticTag::Pre);
    block.children_mut().push(leaf("in_pre", "fn  main()\n"));
    root.children_mut().push(block);
    let mut para = node("para", NodeType::Text);
    para.children_mut().push(leaf("run", " spaced  run "));
    root.children_mut().push(para);
    let tree = tree_of(root);
    let coalesced = |id: &str| tree.coalesced_text(tree.find_by_id(id)).map(str::to_owned);

    assert_eq!(coalesced("normal").as_deref(), Some("Hello world"));
    assert_eq!(coalesced("clean"), None);
    assert_eq!(coalesced("pre_line").as_deref(), Some("a b\nc"));
    assert_eq!(coalesced("pre"), None);
    assert_eq!(coalesced("in_pre"), None);
    assert_eq!(coalesced("run").as_deref(), Some(" spaced run "));
}

#[test]
fn word_break_makes_its_break_opportunities_explicit() {
    use layout_proto::CssWordBreak;
    let mut root = node("root", NodeType::Stack);
    // Inherited from the container, as `word-break` is.
    let mut wrap = node("wrap", NodeType::Box);
    wrap.layout_style_mut().text_style_mut().set_word_break(CssWordBreak::BreakAll);
    wrap.children_mut().push(leaf("url", "ab-c  d"));
    wrap.children_mut().push(leaf("arabic", "\u{0645}\u{0631}"));
    root.children_mut().push(wrap);
    let mut keep = leaf("keep", "\u{65E5}\u{672C}\u{8A9E} \u{D55C}\u{AD6D}");
    keep.layout_style_mut().text_style_mut().set_word_break(CssWordBreak::KeepAll);
    root.children_mut().push(keep);
    let mut word = leaf("word", "abc");
    word.layout_style_mut().text_style_mut().set_word_break(CssWordBreak::BreakWord);
    root.children_mut().push(word);
    let tree = tree_of(root);
    let coalesced = |id: &str| tree.coalesced_text(tree.find_by_id(id)).map(str::to_owned);

    // Between letters only, after the whitespace collapses.
    assert_eq!(coalesced("url").as_deref(), Some("a\u{200B}b-c d"));
    // A joining script keeps its words whole.
    assert_eq!(coalesced("arabic"), None);
    assert_eq!(
        coalesced("keep").as_deref(),
        Some("\u{65E5}\u{2060}\u{672C}\u{2060}\u{8A9E} \u{D55C}\u{2060}\u{AD6D}")
    );
    assert_eq!(coalesced("word"), None);
}

#[test]
fn button_state_bound_variant_and_size_apply_on_mount_and_reconcile() {
    use protobuf::Serialize as _;
    let mut root = node("root", NodeType::Stack);

    let make_bound_btn = |id: &str, target_filter: &str| {
        let mut btn = node(id, NodeType::Button);
        let mut vb = layout_proto::StateBinding::new();
        vb.set_key("variant");
        let mut lhs = expr_rust_proto::Expr::new();
        lhs.ident_expr_mut().set_name("filter");
        let mut rhs = expr_rust_proto::Expr::new();
        rhs.const_expr_mut().set_string_value(target_filter);
        let mut eq = expr_rust_proto::expr::Call::new();
        eq.set_function("_==_");
        eq.args_mut().push(lhs);
        eq.args_mut().push(rhs);
        let mut cond = expr_rust_proto::Expr::new();
        cond.set_call_expr(eq);
        let mut p = expr_rust_proto::Expr::new();
        p.const_expr_mut().set_string_value("primary");
        let mut g = expr_rust_proto::Expr::new();
        g.const_expr_mut().set_string_value("ghost");
        let mut tern = expr_rust_proto::expr::Call::new();
        tern.set_function("_?_:_");
        tern.args_mut().push(cond);
        tern.args_mut().push(p);
        tern.args_mut().push(g);
        let mut ast = expr_rust_proto::Expr::new();
        ast.set_call_expr(tern);
        vb.set_ast(ast);
        btn.state_bindings_mut().push(vb);

        let mut sb = layout_proto::StateBinding::new();
        sb.set_key("size");
        let mut sast = expr_rust_proto::Expr::new();
        sast.const_expr_mut().set_string_value("sm");
        sb.set_ast(sast);
        btn.state_bindings_mut().push(sb);

        btn.children_mut().push(leaf(&format!("{id}_label"), id));
        btn
    };

    root.children_mut().push(make_bound_btn("btn_all", "all"));
    root.children_mut().push(make_bound_btn("btn_active", "active"));

    // Also verify `context_resets` stops color and font-size inheritance on buttons with bound
    // `variant` and `size` even when `variant`/`size` fields start as `Unspecified`.
    let mut styled_card = styled_box("styled_card", RED, 20.0, 400);
    styled_card.children_mut().push(make_bound_btn("bound_in_card", "all"));
    let card_tree = tree_of(styled_card);
    assert_eq!(text_color(&card_tree, "bound_in_card_label"), None);
    assert_eq!(font_size_dp(&card_tree, "bound_in_card_label"), None);

    let mut screen = layout_proto::UIScreen::new();
    screen.set_root(root);
    let mut filter_val = layout_proto::LiteralValue::new();
    filter_val.set_string_value("all");
    screen.initial_state_mut().insert("filter", filter_val);
    let bytes = screen.serialize().unwrap();

    let store = std::sync::Arc::new(crate::StateStore::new());
    let vp = crate::AetherHostState::new();
    vp.set_state_store(store.clone());
    crate::upb_parser::apply_serialized_layout(&bytes, &vp, store.clone(), None).unwrap();

    {
        let tree_guard = vp.render_tree.load();
        let tree = tree_guard.as_ref().unwrap();
        let all_h = tree.find_by_id("btn_all");
        let active_h = tree.find_by_id("btn_active");
        assert_eq!(tree.node(all_h).unwrap().variant(), layout_proto::ComponentVariant::Primary);
        assert_eq!(tree.node(all_h).unwrap().size(), layout_proto::ComponentSize::Sm);
        assert_eq!(tree.node(active_h).unwrap().variant(), layout_proto::ComponentVariant::Ghost);
        assert_eq!(tree.node(active_h).unwrap().size(), layout_proto::ComponentSize::Sm);
    }

    store.set_state("filter".to_string(), "active".to_string());
    let changed: Vec<String> = store.poll_state_changes().into_iter().map(|c| c.key).collect();
    vp.reconcile_changed_keys(changed, false).unwrap();

    {
        let tree_guard = vp.render_tree.load();
        let tree = tree_guard.as_ref().unwrap();
        let all_h = tree.find_by_id("btn_all");
        let active_h = tree.find_by_id("btn_active");
        assert_eq!(tree.node(all_h).unwrap().variant(), layout_proto::ComponentVariant::Ghost);
        assert_eq!(tree.node(active_h).unwrap().variant(), layout_proto::ComponentVariant::Primary);
    }
}

#[test]
fn trusted_route_remount_after_reset_route_state_reads_storage_without_archetype_collision() {
    use protobuf::Serialize as _;
    let mut root = node("root", NodeType::Stack);
    let mut lbl = leaf("lbl", "");
    let mut tb = layout_proto::StateBinding::new();
    tb.set_key("text");
    let mut ast = expr_rust_proto::Expr::new();
    ast.ident_expr_mut().set_name("storage.saved");
    tb.set_ast(ast);
    lbl.state_bindings_mut().push(tb);
    root.children_mut().push(lbl);

    let mut screen = layout_proto::UIScreen::new();
    screen.set_root(root);
    let mut init_val = layout_proto::LiteralValue::new();
    init_val.set_string_value("persisted-todo");
    screen.initial_state_mut().insert("storage.saved", init_val);
    let bytes = screen.serialize().unwrap();

    let store = std::sync::Arc::new(crate::StateStore::new());
    store.set_state("storage.saved".to_string(), "host-todo".to_string());
    let vp = crate::AetherHostState::new();
    vp.set_state_store(store.clone());

    // First mount while untrusted populates the untrusted archetype in the archetype cache and
    // isolates `storage.saved` under `sandbox.storage.saved` without overwriting host storage.
    store.set_route_trusted(false);
    crate::upb_parser::apply_serialized_layout(&bytes, &vp, store.clone(), None).unwrap();
    {
        let tree_guard = vp.render_tree.load();
        let tree = tree_guard.as_ref().unwrap();
        let h = tree.find_by_id("lbl");
        assert_eq!(tree.node(h).unwrap().text_value().to_str().unwrap(), "persisted-todo");
    }
    assert_eq!(store.get_state("storage.saved".to_string()).as_deref(), Some("host-todo"));
    assert_eq!(
        store.get_state("sandbox.storage.saved".to_string()).as_deref(),
        Some("persisted-todo")
    );

    // Remounting after `reset_route_state()` with `set_route_trusted(true)` must not collide
    // with the untrusted archetype and must read host `storage.saved`.
    store.reset_route_state();
    store.set_route_trusted(true);
    crate::upb_parser::apply_serialized_layout(&bytes, &vp, store.clone(), None).unwrap();
    {
        let tree_guard = vp.render_tree.load();
        let tree = tree_guard.as_ref().unwrap();
        let h = tree.find_by_id("lbl");
        assert_eq!(tree.node(h).unwrap().text_value().to_str().unwrap(), "host-todo");
    }
}

#[test]
fn input_and_icon_state_bound_size_updates_inheritance_and_dimensions() {
    use protobuf::Serialize as _;
    // 1. Input/Picker with state-bound `size` stops inheriting `font-size` from ancestors while
    // still inheriting `color`.
    let mut styled_card = styled_box("card", RED, 22.0, 400);
    let mut bound_input = node("bound_input", NodeType::Input);
    let mut sb = layout_proto::StateBinding::new();
    sb.set_key("size");
    let mut sast = expr_rust_proto::Expr::new();
    sast.ident_expr_mut().set_name("ctrl_size");
    sb.set_ast(sast);
    bound_input.state_bindings_mut().push(sb);
    styled_card.children_mut().push(bound_input);
    let card_tree = tree_of(styled_card);
    assert_eq!(text_color(&card_tree, "bound_input"), Some(RED));
    assert_eq!(font_size_dp(&card_tree, "bound_input"), None);

    // 2. Icon with state-bound `size` updates UINode.size and StyleOverrides (width, height,
    // fontSize) without writing component_props["size"], and clears UINode.size when
    // transitioning from a named size ("lg") to a non-named numeric dp ("28") or "unspecified".
    let mut root = node("root", NodeType::Stack);
    let mut icon = node("dyn_icon", NodeType::Icon);
    let mut ib = layout_proto::StateBinding::new();
    ib.set_key("size");
    let mut iast = expr_rust_proto::Expr::new();
    iast.ident_expr_mut().set_name("icon_sz");
    ib.set_ast(iast.clone());
    icon.state_bindings_mut().push(ib);
    for field in [
        layout_proto::StyleField::Width,
        layout_proto::StyleField::Height,
        layout_proto::StyleField::FontSize,
    ] {
        let mut overrides = icon.style_overrides_mut();
        let mut o = overrides.push_default();
        o.set_field(field);
        o.set_value(iast.clone());
    }
    root.children_mut().push(icon);

    let mut screen = layout_proto::UIScreen::new();
    screen.set_root(root);
    let mut sz_val = layout_proto::LiteralValue::new();
    sz_val.set_string_value("lg");
    screen.initial_state_mut().insert("icon_sz", sz_val);
    let bytes = screen.serialize().unwrap();

    let store = std::sync::Arc::new(crate::StateStore::new());
    let vp = crate::AetherHostState::new();
    vp.set_state_store(store.clone());
    crate::upb_parser::apply_serialized_layout(&bytes, &vp, store.clone(), None).unwrap();

    {
        let tree_guard = vp.render_tree.load();
        let tree = tree_guard.as_ref().unwrap();
        let h = tree.find_by_id("dyn_icon");
        let n = tree.node(h).unwrap();
        assert!(!n.has_layout_style());
        assert_eq!(n.size(), layout_proto::ComponentSize::Lg);
        assert!(n.component_props().get("size").is_none());
    }

    store.set_state("icon_sz".to_string(), "28".to_string());
    let changed: Vec<String> = store.poll_state_changes().into_iter().map(|c| c.key).collect();
    vp.reconcile_changed_keys(changed, false).unwrap();

    {
        let tree_guard = vp.render_tree.load();
        let tree = tree_guard.as_ref().unwrap();
        let h = tree.find_by_id("dyn_icon");
        let n = tree.node(h).unwrap();
        assert_eq!(n.size(), layout_proto::ComponentSize::Unspecified);
        assert_eq!(n.layout_style().width().dp(), 28.0);
        assert_eq!(n.layout_style().height().dp(), 28.0);
        assert_eq!(n.layout_style().text_style().font_size().dp(), 28.0);
        assert!(n.component_props().get("size").is_none());
    }

    store.set_state("icon_sz".to_string(), "unspecified".to_string());
    let changed: Vec<String> = store.poll_state_changes().into_iter().map(|c| c.key).collect();
    vp.reconcile_changed_keys(changed, false).unwrap();

    {
        let tree_guard = vp.render_tree.load();
        let tree = tree_guard.as_ref().unwrap();
        let h = tree.find_by_id("dyn_icon");
        let n = tree.node(h).unwrap();
        assert!(!n.has_layout_style());
        assert_eq!(n.size(), layout_proto::ComponentSize::Unspecified);
        assert!(n.component_props().get("size").is_none());
    }
}
