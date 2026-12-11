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

//! Declarative transitions.

use super::*;

#[test]
fn css_timing_function_uses_css_keywords_and_reprints_bezier() {
    assert_eq!(css_timing_function("ease_in_out"), "ease-in-out");
    assert_eq!(css_timing_function("easeIn"), "ease-in");
    assert_eq!(css_timing_function("LINEAR"), "linear");
    assert_eq!(css_timing_function(""), "ease-in-out");
    assert_eq!(css_timing_function("spring"), "ease-in-out");
    assert_eq!(css_timing_function("cubic-bezier(0.4,0,0.2,1)"), "cubic-bezier(0.4, 0, 0.2, 1)");
    assert_eq!(css_timing_function("cubic-bezier(-1, 2, 3, -0.5)"), "cubic-bezier(0, 2, 1, -0.5)");
    // Malformed or injected values never reach the stylesheet.
    assert_eq!(css_timing_function("cubic-bezier(1, 2, 3)"), "ease-in-out");
    assert_eq!(css_timing_function("cubic-bezier(1,2,3,4)} body{color:red"), "ease-in-out");
}

/// Declarative transitions (STATE_SEMANTICS.md §17): a per-property CSS `transition`, the
/// mount start as an `@starting-style` rule, the `ae-tx` list and `ae-tx-complete`, and no
/// keyframe `animation` (which used to name a `@keyframes transition` that did not exist).
#[test]
fn declarative_transitions_emit_css_transition_and_starting_style() {
    use expr_rust_proto::expr::Ident;
    use expr_rust_proto::Expr;
    use layout_rust_proto::{
        Action, AnimatedPropertyType, AnimationConfig, AnimationTrack, Command, CommandType,
        NodeType, SetStateParams, UINode, UIScreen,
    };

    let mut screen = UIScreen::new();
    screen.set_screen_id("tx_test");
    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Box);

    let mut card = UINode::new();
    card.set_id("card");
    card.set_type(NodeType::Box);
    let mut anim = AnimationConfig::new();
    anim.set_name("transition");
    anim.set_animate_on_mount(true);
    let mut op = AnimationTrack::new();
    op.set_property(AnimatedPropertyType::AnimatedPropertyOpacity);
    op.set_duration_ms(300);
    op.set_curve("ease_in_out");
    op.set_transition_on_change(true);
    op.set_animate_on_mount(true);
    op.set_enter_from(0.0);
    anim.tracks_mut().push(op);
    for (prop, dur) in [
        (AnimatedPropertyType::AnimatedPropertyTranslationX, 500),
        (AnimatedPropertyType::AnimatedPropertyTranslationY, 500),
    ] {
        let mut tr = AnimationTrack::new();
        tr.set_property(prop);
        tr.set_duration_ms(dur);
        tr.set_delay_ms(20);
        tr.set_curve("cubic-bezier(0.4, 0, 0.2, 1)");
        tr.set_transition_on_change(true);
        tr.set_animate_on_mount(true);
        tr.set_enter_from(if prop == AnimatedPropertyType::AnimatedPropertyTranslationY {
            30.0
        } else {
            0.0
        });
        anim.tracks_mut().push(tr);
    }
    let mut bw = AnimationTrack::new();
    bw.set_property(AnimatedPropertyType::AnimatedPropertyBoundsWidth);
    bw.set_duration_ms(400);
    bw.set_curve("linear");
    bw.set_transition_on_change(true);
    bw.set_animate_on_mount(true);
    bw.set_enter_from(120.0);
    anim.tracks_mut().push(bw);
    let mut bx = AnimationTrack::new();
    bx.set_property(AnimatedPropertyType::AnimatedPropertyBoundsX);
    bx.set_duration_ms(400);
    bx.set_transition_on_change(true);
    bx.set_bounds_origin(layout_rust_proto::BoundsOrigin::Root);
    anim.tracks_mut().push(bx);
    card.set_animation(anim);

    let mut act = Action::new();
    act.set_trigger("onTransitionComplete");
    let mut cmd = Command::new();
    cmd.set_type(CommandType::SetState);
    let mut sp = SetStateParams::new();
    sp.set_key("phase");
    let mut e = Expr::new();
    let mut id = Ident::new();
    id.set_name("$event.phase");
    e.set_ident_expr(id);
    sp.set_value_expr(e);
    cmd.set_set_state_params(sp);
    act.commands_mut().push(cmd);
    card.actions_mut().push(act);

    root.children_mut().push(card);
    screen.set_root(root);

    let frozen =
        crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
    let art = transcode_upb_screen_direct(
        &screen,
        "/tx_test",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap();
    let html = &art.shell_root_html;
    let css = &art.inlined_css;
    assert!(html.contains("ae-tx=\""), "{html}");
    assert!(html.contains("ae-tx-complete=\""), "{html}");
    assert!(html.contains("&quot;mnt&quot;:1"), "{html}");
    assert!(html.contains("&quot;p&quot;:&quot;bw&quot;"), "{html}");
    // The root-origin `bx` track carries `"o":1`; the `bw` track does not.
    assert!(html.contains("&quot;p&quot;:&quot;bx&quot;"), "{html}");
    assert_eq!(html.matches("&quot;o&quot;:1").count(), 1, "{html}");
    assert!(html.contains("class=\"") && html.contains("ae-tx-"), "{html}");
    assert!(!html.contains(CLASS_SHIMMER), "{html}");
    assert!(css.contains("@starting-style{.ae-tx-"), "{css}");
    assert!(css.contains("opacity:0;transform:translate(0px, 30px) scale(1, 1)"), "{css}");
    assert!(css.contains("opacity 300ms ease-in-out 0ms"), "{css}");
    // Both transform axes share the CSS `transform` property.
    assert!(css.contains("transform 500ms cubic-bezier(0.4, 0, 0.2, 1) 20ms"), "{css}");
    assert!(!css.contains("bounds "), "{css}");
    // The `bw` mount is held at `enter_from` until the runtime takes it over.
    assert!(html.contains("ae-txb-"), "{html}");
    assert!(css.contains("@keyframes ae-txb-"), "{css}");
    assert!(css.contains("from,to{width:120px;overflow:hidden}"), "{css}");
    assert!(
        css.contains("@media (scripting:enabled) and (prefers-reduced-motion:no-preference)"),
        "{css}"
    );
    assert!(!css.contains("animation:transition"), "{css}");
    assert!(!css.contains("animation: transition"), "{css}");
}

/// Spring tracks (STATE_SEMANTICS.md §30.4): the CSS transition names a per-spring custom
/// property defined for both platform styles, and `ae-tx` carries both families' springs.
#[test]
fn spring_tracks_emit_per_platform_style_custom_properties() {
    use layout_rust_proto::{
        AnimatedPropertyType, AnimationConfig, AnimationTrack, NodeType, SpringPreset, UINode,
        UIScreen,
    };

    let mut screen = UIScreen::new();
    screen.set_screen_id("spring_test");
    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Box);
    let mut card = UINode::new();
    card.set_id("card");
    card.set_type(NodeType::Box);
    let mut anim = AnimationConfig::new();
    // The config's spring applies to tracks without their own timing.
    anim.spring_mut().set_preset(SpringPreset::Bouncy);
    let mut tx = AnimationTrack::new();
    tx.set_property(AnimatedPropertyType::AnimatedPropertyTranslationX);
    tx.set_delay_ms(30);
    tx.set_transition_on_change(true);
    anim.tracks_mut().push(tx);
    // Its own curve: no spring.
    let mut op = AnimationTrack::new();
    op.set_property(AnimatedPropertyType::AnimatedPropertyOpacity);
    op.set_duration_ms(200);
    op.set_curve("linear");
    op.set_transition_on_change(true);
    anim.tracks_mut().push(op);
    card.set_animation(anim);
    root.children_mut().push(card);
    screen.set_root(root);

    let frozen =
        crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
    let art = transcode_upb_screen_direct(
        &screen,
        "/spring_test",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap();
    let html = &art.shell_root_html;
    let css = &art.inlined_css;
    use aether_common::spring::{self, PlatformFamily};
    let material = spring::resolve(3, None, None, None, None, false, PlatformFamily::Material)
        .expect("bouncy is a spring");
    let apple = spring::resolve(3, None, None, None, None, false, PlatformFamily::Apple)
        .expect("bouncy is a spring");
    assert!(css.contains("opacity 200ms linear 0ms"), "{css}");
    assert!(css.contains("transform var(--ae-sp-"), "{css}");
    assert!(css.contains(") 30ms"), "{css}");
    let m = format!("{}ms {}", material.settle_ms(0.0), material.css_linear());
    let a = format!("{}ms {}", apple.settle_ms(0.0), apple.css_linear());
    assert!(css.contains(":root{--ae-sp-"), "{css}");
    assert!(css.contains(&m), "{css}");
    assert!(css.contains(":root[data-ae-platform-style=apple]{--ae-sp-"), "{css}");
    assert!(css.contains(&a), "{css}");
    assert!(html.contains("&quot;sp&quot;:{"), "{html}");
    assert!(html.contains("&quot;m&quot;:[") && html.contains("&quot;a&quot;:["), "{html}");
}

#[test]
fn text_color_track_is_a_css_color_change_transition() {
    use layout_rust_proto::{AnimatedPropertyType, AnimationConfig, AnimationTrack, UINode};
    let mut node = UINode::new();
    let mut anim = AnimationConfig::new();
    let mut tr = AnimationTrack::new();
    tr.set_property(AnimatedPropertyType::AnimatedPropertyTextColor);
    tr.set_duration_ms(200);
    tr.set_curve("ease-out");
    tr.set_transition_on_change(true);
    anim.tracks_mut().push(tr);
    node.set_animation(anim);
    let view = node.as_view();
    let tracks = crate::html::transitions::transition_tracks(&view, 0);
    assert_eq!(tracks.len(), 1);
    assert!(crate::html::transitions::tx_attr_json(&tracks).contains("\"p\":\"fg\""));
    assert_eq!(
        crate::html::transitions::transition_decl(&tracks, 0).as_deref(),
        Some("color 200ms ease-out 0ms")
    );
}

#[test]
fn fraction_endpoints_slide_by_a_percentage_of_the_node() {
    use layout_rust_proto::{AnimatedPropertyType, AnimationConfig, AnimationTrack, UINode};
    let mut node = UINode::new();
    let mut anim = AnimationConfig::new();
    let mut tr = AnimationTrack::new();
    tr.set_property(AnimatedPropertyType::AnimatedPropertyTranslationY);
    tr.set_duration_ms(300);
    tr.set_animate_on_mount(true);
    tr.set_enter_from(1.0);
    tr.set_enter_from_fraction(true);
    tr.set_animate_on_unmount(true);
    tr.set_exit_to(-0.5);
    tr.set_exit_to_fraction(true);
    anim.tracks_mut().push(tr);
    node.set_animation(anim);
    let view = node.as_view();
    let tracks = crate::html::transitions::transition_tracks(&view, 0);
    let style = layout_rust_proto::LayoutStyle::new();
    let start = crate::html::transitions::starting_style_body(&tracks, &style)
        .expect("a starting style");
    assert!(start.contains("translate(0px, calc(0px + 100%))"), "{start}");
    let json = crate::html::transitions::tx_attr_json(&tracks);
    assert!(json.contains("\"fromf\":1") && json.contains("\"tof\":1"), "{json}");
}
