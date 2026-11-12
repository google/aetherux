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

//! Visibility, scroll and once actions.

use super::*;

/// Visibility actions travel as one `ae-visible` JSON list and `once` actions as `ae-once`
/// manifest ids (STATE_SEMANTICS.md §11, §12).
#[test]
fn visibility_and_once_actions_render_runtime_attributes() {
    let frozen = crate::css::FrozenAtomicRegistry::new(CompilationMode::Development);
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("vis");
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Box);
    let mut card = layout_rust_proto::UINode::new();
    card.set_id("card");
    card.set_type(layout_rust_proto::NodeType::Box);
    let mut set = layout_rust_proto::Command::new();
    set.set_type(layout_rust_proto::CommandType::SetState);
    set.set_state_params_mut().set_key("seen");
    set.set_state_params_mut().value_mut().set_string_value("yes");
    let mut visible = layout_rust_proto::Action::new();
    visible.set_trigger("onVisible");
    visible.set_intersection_ratio(0.5);
    visible.set_intersection_exit_ratio(0.25);
    visible.set_dwell_ms(1000);
    visible.set_once(true);
    visible.commands_mut().push(set.clone());
    card.actions_mut().push(visible);
    let mut hidden = layout_rust_proto::Action::new();
    hidden.set_trigger("onHidden");
    hidden.commands_mut().push(set);
    card.actions_mut().push(hidden);
    root.children_mut().push(card);
    screen.set_root(root);
    let art =
        transcode_upb_screen_direct(&screen, "/vis", "/s.css", "h", "{}", true, &frozen).unwrap();
    let html = &art.shell_root_html;
    assert!(html.contains(" ae-visible=\"[{"), "{html}");
    assert!(html.contains("&quot;t&quot;:&quot;onVisible&quot;"), "{html}");
    assert!(html.contains("&quot;r&quot;:0.5"), "{html}");
    assert!(html.contains("&quot;x&quot;:0.25"), "{html}");
    assert!(html.contains("&quot;w&quot;:1000"), "{html}");
    assert!(html.contains("&quot;t&quot;:&quot;onHidden&quot;"), "{html}");
    assert!(html.contains(" ae-once=\""), "{html}");
}

/// `onActive` carries its visibility group in the `ae-visible` spec (§15).
#[test]
fn visibility_group_actions_carry_their_group() {
    let frozen = crate::css::FrozenAtomicRegistry::new(CompilationMode::Development);
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("grp");
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Box);
    let mut set = layout_rust_proto::Command::new();
    set.set_type(layout_rust_proto::CommandType::SetState);
    set.set_state_params_mut().set_key("playing");
    set.set_state_params_mut().value_mut().set_string_value("v1");
    let mut active = layout_rust_proto::Action::new();
    active.set_trigger("onActive");
    active.set_visibility_group("autoplay");
    active.set_intersection_ratio(0.5);
    active.commands_mut().push(set);
    root.actions_mut().push(active);
    screen.set_root(root);
    let art =
        transcode_upb_screen_direct(&screen, "/grp", "/s.css", "h", "{}", true, &frozen).unwrap();
    let html = &art.shell_root_html;
    assert!(html.contains("&quot;t&quot;:&quot;onActive&quot;"), "{html}");
    assert!(html.contains("&quot;g&quot;:&quot;autoplay&quot;"), "{html}");
}

/// Scroll view primitives (§13): snap and fade attributes, the active-item
/// key and the scroll triggers.
#[test]
fn scroll_view_primitives_render_runtime_attributes() {
    let frozen = crate::css::FrozenAtomicRegistry::new(CompilationMode::Development);
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("carousel");
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Box);
    let mut sv = layout_rust_proto::UINode::new();
    sv.set_id("shelf");
    sv.set_type(layout_rust_proto::NodeType::ScrollView);
    sv.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Horizontal);
    sv.set_scroll_snap_mode(layout_rust_proto::ScrollSnapMode::Center);
    sv.set_scroll_snap_deceleration(layout_rust_proto::ScrollSnapDeceleration::Normal);
    sv.set_scroll_fade_start_dp(16.0);
    sv.set_scroll_fade_end_dp(24.0);
    sv.set_scroll_active_item_state_key("page");
    let mut set = layout_rust_proto::Command::new();
    set.set_type(layout_rust_proto::CommandType::SetState);
    set.set_state_params_mut().set_key("settled");
    set.set_state_params_mut().value_mut().set_string_value("yes");
    let mut end = layout_rust_proto::Action::new();
    end.set_trigger("onScrollEnd");
    end.commands_mut().push(set);
    sv.actions_mut().push(end);
    for i in 0..3 {
        let mut item = layout_rust_proto::UINode::new();
        item.set_id(format!("item{i}"));
        item.set_type(layout_rust_proto::NodeType::Box);
        sv.children_mut().push(item);
    }
    root.children_mut().push(sv);
    screen.set_root(root);
    let art = transcode_upb_screen_direct(&screen, "/carousel", "/s.css", "h", "{}", true, &frozen)
        .unwrap();
    let html = &art.shell_root_html;
    assert!(html.contains(" ae-snap=\"center\" ae-snap-free"), "{html}");
    assert!(html.contains(" ae-fade"), "{html}");
    assert!(html.contains("--ae-fade-s: 16px; --ae-fade-e: 24px"), "{html}");
    assert!(html.contains(" ae-active-key=\"page\""), "{html}");
    assert!(html.contains(" ae-scroll-end=\""), "{html}");
}

/// An index `SCROLL_NODE` lowers to `Aether.scrollToItem` with its
/// alignment and auto-advance options (§13).
#[test]
fn index_scroll_node_lowers_to_scroll_to_item() {
    let mut cmd = layout_rust_proto::Command::new();
    cmd.set_type(layout_rust_proto::CommandType::ScrollNode);
    let mut p = cmd.scroll_node_params_mut();
    p.set_target_node_id("shelf");
    p.set_item_index(2);
    p.set_align("center");
    p.set_animated(true);
    p.set_auto_advance_interval_ms(3000);
    p.set_auto_advance_loop(true);
    p.set_auto_advance_cancel_on_interaction(false);
    let js = extract_single_command_js(&cmd.as_view()).unwrap();
    assert_eq!(
        js,
        "window.Aether?.scrollToItem?.(\"shelf\", (2), { align: \"center\", animated: true, \
             interval: 3000, loop: true, cancel: false })"
    );
    // Offset scrolls are unchanged.
    let mut off = layout_rust_proto::Command::new();
    off.set_type(layout_rust_proto::CommandType::ScrollNode);
    off.scroll_node_params_mut().set_target_node_id("shelf");
    off.scroll_node_params_mut().set_y(10.0);
    let js = extract_single_command_js(&off.as_view()).unwrap();
    assert!(js.contains(".scrollTo({ left: 0, top: 10"), "{js}");
}

/// A keyed `once` claims its key session-wide inside its body, and is not
/// an `ae-once` (per element) action (§12).
#[test]
fn keyed_once_claims_its_key_in_the_body() {
    let frozen = crate::css::FrozenAtomicRegistry::new(CompilationMode::Development);
    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("once");
    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Box);
    let mut set = layout_rust_proto::Command::new();
    set.set_type(layout_rust_proto::CommandType::SetState);
    set.set_state_params_mut().set_key("seen");
    set.set_state_params_mut().value_mut().set_string_value("yes");
    let mut tap = layout_rust_proto::Action::new();
    tap.set_trigger("onClick");
    tap.set_once(true);
    let mut key = expr_rust_proto::Expr::new();
    key.const_expr_mut().set_string_value("video-7");
    tap.set_once_key(key);
    tap.commands_mut().push(set);
    root.actions_mut().push(tap);
    screen.set_root(root);
    let art =
        transcode_upb_screen_direct(&screen, "/once", "/s.css", "h", "{}", true, &frozen).unwrap();
    assert!(!art.shell_root_html.contains(" ae-once=\""), "{}", art.shell_root_html);
    let manifest = &art.route_scripts.page_js;
    assert!(manifest.contains("claimOnce"), "{manifest}");
    assert!(manifest.contains("video-7"), "{manifest}");
}
