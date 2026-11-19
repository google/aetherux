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

//! Canvas and SVG: SSR attributes, SMIL, playback and child ids.

use super::*;

#[test]
fn canvas_and_animated_svg_render_ssr_attributes_and_t0_values() {
    use expr_rust_proto::expr::{Call, Ident};
    use expr_rust_proto::{Constant, Expr};
    use layout_rust_proto::{
        Canvas2DConfig, NodeType, SvgCalcMode, SvgElement, SvgElementType, SvgTransformType,
        UINode, UIScreen,
    };

    let mut screen = UIScreen::new();
    screen.set_screen_id("canvas_svg_test");
    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Box);

    // 1. Canvas node
    let mut canvas = UINode::new();
    canvas.set_id("c1");
    canvas.set_type(NodeType::Canvas);
    canvas.set_a11y_label("Particle Simulation");
    canvas.set_text_value("Canvas fallback");
    let mut cfg = Canvas2DConfig::new();
    let mut w_expr = Expr::new();
    let mut w_lit = Constant::new();
    w_lit.set_int64_value(360);
    w_expr.set_const_expr(w_lit);
    cfg.set_width(w_expr);
    let mut h_expr = Expr::new();
    let mut h_lit = Constant::new();
    h_lit.set_int64_value(240);
    h_expr.set_const_expr(h_lit);
    cfg.set_height(h_expr);
    cfg.set_animate(true);
    cfg.set_target_fps(120);
    cfg.set_draw_fn("drawParticles");
    cfg.watch_keys_mut().push("particleCount");
    cfg.watch_keys_mut().push("gravity");
    canvas.set_canvas_2d(cfg);
    root.children_mut().push(canvas);

    // 2. Animated SVG node with <animateTransform> and `100 + 20 * cos(t)`
    let mut svg_node = UINode::new();
    svg_node.set_id("s1");
    svg_node.set_type(NodeType::Svg);
    let mut svg_root = SvgElement::new();
    svg_root.set_type(SvgElementType::Svg);
    svg_root.set_view_box("0 0 200 200");
    svg_root.set_animate(true);
    svg_root.set_target_fps(120);

    let mut circle = SvgElement::new();
    circle.set_id("orb");
    circle.set_type(SvgElementType::Circle);
    circle.set_fill_rule("evenodd");
    // cx = 100 + 20 * cos(t) -> at t=0, cos(0)=1 -> 120
    let mut t_ident = Expr::new();
    let mut id_inner = Ident::new();
    id_inner.set_name("t");
    t_ident.set_ident_expr(id_inner);

    let mut cos_call = Expr::new();
    let mut cos_c = Call::new();
    cos_c.set_function("cos");
    cos_c.args_mut().push(t_ident);
    cos_call.set_call_expr(cos_c);

    let mut c20 = Expr::new();
    let mut lit20 = Constant::new();
    lit20.set_double_value(20.0);
    c20.set_const_expr(lit20);

    let mut mul_call = Expr::new();
    let mut mul_c = Call::new();
    mul_c.set_function("_*_");
    mul_c.args_mut().push(c20);
    mul_c.args_mut().push(cos_call);
    mul_call.set_call_expr(mul_c);

    let mut c100 = Expr::new();
    let mut lit100 = Constant::new();
    lit100.set_double_value(100.0);
    c100.set_const_expr(lit100);

    let mut add_call = Expr::new();
    let mut add_c = Call::new();
    add_c.set_function("_+_");
    add_c.args_mut().push(c100);
    add_c.args_mut().push(mul_call);
    add_call.set_call_expr(add_c);

    circle.set_cx(add_call);

    let mut anim = SvgElement::new();
    anim.set_type(SvgElementType::AnimateTransform);
    anim.set_attribute_name("transform");
    anim.set_transform_type(SvgTransformType::Rotate);
    anim.values_mut().push("0 100 100");
    anim.values_mut().push("360 100 100");
    anim.set_dur_ms(2000);
    anim.set_repeat_count(-1.0);
    anim.set_calc_mode(SvgCalcMode::Spline);
    anim.key_splines_mut().push("0.4 0 0.2 1");
    circle.children_mut().push(anim);

    svg_root.children_mut().push(circle);
    svg_node.set_svg_element(svg_root);
    root.children_mut().push(svg_node);

    screen.set_root(root);

    let frozen =
        crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
    let html = transcode_upb_screen_direct(
        &screen,
        "/canvas_svg_test",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap()
    .shell_root_html;

    assert!(
            html.contains(r#"width="360" height="240" ae-canvas="true" ae-animate="true" ae-fps="120" ae-draw-fn="drawParticles" ae-watch="particleCount,gravity" role="img">Canvas fallback</canvas>"#),
            "Unexpected canvas HTML: {html}"
        );
    assert!(
        html.contains(r#"ae-animate="true" ae-fps="120" viewBox="0 0 200 200""#),
        "Missing animated SVG attributes: {html}"
    );
    assert!(html.contains(r#"fill-rule="evenodd" cx="120""#), "Expected cx=\"120\" at t=0: {html}");
    assert!(
            html.contains(r#"<animateTransform attributeName="transform" type="rotate" values="0 100 100;360 100 100" keySplines="0.4 0 0.2 1" calcMode="spline" dur="2000ms" repeatCount="indefinite" />"#),
            "Missing <animateTransform> output: {html}"
        );
}

#[test]
fn smil_only_svg_is_marked_for_the_svg_motion_chunk_not_canvas2d() {
    use layout_rust_proto::{NodeType, SvgElement, SvgElementType, UINode, UIScreen};

    let svg_screen = |with_smil: bool, animate: bool| {
        let mut screen = UIScreen::new();
        screen.set_screen_id("smil_test");
        let mut root = UINode::new();
        root.set_id("root");
        root.set_type(NodeType::Box);
        let mut svg_node = UINode::new();
        svg_node.set_id("s1");
        svg_node.set_type(NodeType::Svg);
        let mut svg_root = SvgElement::new();
        svg_root.set_type(SvgElementType::Svg);
        svg_root.set_view_box("0 0 10 10");
        svg_root.set_animate(animate);
        let mut g = SvgElement::new();
        g.set_type(SvgElementType::G);
        let mut rect = SvgElement::new();
        rect.set_type(SvgElementType::Rect);
        if with_smil {
            let mut anim = SvgElement::new();
            anim.set_type(SvgElementType::Animate);
            anim.set_attribute_name("opacity");
            anim.values_mut().push("0");
            anim.values_mut().push("1");
            anim.set_dur_ms(1000);
            rect.children_mut().push(anim);
        }
        g.children_mut().push(rect);
        svg_root.children_mut().push(g);
        svg_node.set_svg_element(svg_root);
        root.children_mut().push(svg_node);
        screen.set_root(root);
        let frozen =
            crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
        transcode_upb_screen_direct(
            &screen,
            "/smil_test",
            "/_aether/styles/aether.css",
            "hash",
            "{}",
            true,
            &frozen,
        )
        .unwrap()
    };

    // SMIL nested two levels down, no frame bindings: ae-smil + svg_motion.
    let art = svg_screen(true, false);
    assert!(art.shell_root_html.contains(r#"ae-smil="true""#), "{}", art.shell_root_html);
    assert!(!art.shell_root_html.contains("ae-animate"), "{}", art.shell_root_html);
    assert!(art.has_feature("svg_motion"));
    assert!(!art.has_feature("canvas2d"));

    // Frame-animated: canvas2d owns it (it handles its SMIL too).
    let art = svg_screen(true, true);
    assert!(!art.shell_root_html.contains("ae-smil"), "{}", art.shell_root_html);
    assert!(art.has_feature("canvas2d"));
    assert!(!art.has_feature("svg_motion"));

    // Static: neither chunk.
    let art = svg_screen(false, false);
    assert!(!art.shell_root_html.contains("ae-smil"), "{}", art.shell_root_html);
    assert!(!art.has_feature("svg_motion"));
    assert!(!art.has_feature("canvas2d"));
}

#[test]
fn svg_playback_controls_and_on_animation_complete_emit_ssr_attributes() {
    use expr_rust_proto::expr::Ident;
    use expr_rust_proto::{Constant, Expr};
    use layout_rust_proto::{
        Action, Command, CommandType, NodeType, SetStateParams, SvgElement, SvgElementType, UINode,
        UIScreen,
    };

    let ident = |name: &str| {
        let mut e = Expr::new();
        let mut id = Ident::new();
        id.set_name(name);
        e.set_ident_expr(id);
        e
    };
    let num = |v: f64| {
        let mut e = Expr::new();
        let mut c = Constant::new();
        c.set_double_value(v);
        e.set_const_expr(c);
        e
    };

    let mut screen = UIScreen::new();
    screen.set_screen_id("svg_playback_test");
    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Box);

    let mut svg_node = UINode::new();
    svg_node.set_id("lottie_vec");
    svg_node.set_type(NodeType::Svg);

    let mut act = Action::new();
    act.set_trigger("onAnimationComplete");
    let mut cmd = Command::new();
    cmd.set_type(CommandType::SetState);
    let mut sp = SetStateParams::new();
    sp.set_key("done");
    sp.set_value_expr(ident("$event.progress"));
    cmd.set_set_state_params(sp);
    act.commands_mut().push(cmd);
    svg_node.actions_mut().push(act);

    let mut svg_root = SvgElement::new();
    svg_root.set_type(SvgElementType::Svg);
    svg_root.set_view_box("0 0 24 24");
    svg_root.set_progress(ident("scrub"));
    svg_root.set_playback_speed(num(-1.5));
    svg_root.set_progress_start(num(0.2));
    svg_root.set_progress_end(num(0.8));
    svg_root.set_playback_state(ident("playState"));

    let mut path = SvgElement::new();
    path.set_type(SvgElementType::Path);
    let mut anim = SvgElement::new();
    anim.set_type(SvgElementType::Animate);
    anim.set_attribute_name("d");
    anim.values_mut().push("M 0 0 L 10 0");
    anim.values_mut().push("M 0 0 L 10 20");
    anim.set_dur_ms(1000);
    path.children_mut().push(anim);
    svg_root.children_mut().push(path);
    svg_node.set_svg_element(svg_root);
    root.children_mut().push(svg_node);
    screen.set_root(root);

    let frozen =
        crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
    let art = transcode_upb_screen_direct(
        &screen,
        "/svg_playback_test",
        "/_aether/styles/aether.css",
        "hash",
        r#"{"scrub":0.5,"playState":"paused"}"#,
        true,
        &frozen,
    )
    .unwrap();

    assert!(art.has_feature("svg_motion"), "{}", art.shell_root_html);
    assert!(art.shell_root_html.contains(r#"ae-smil="true""#), "{}", art.shell_root_html);
    assert!(art.shell_root_html.contains(r#"ae-svg-progress="0.5""#), "{}", art.shell_root_html);
    assert!(art.shell_root_html.contains(r#"ae-svg-speed="-1.5""#), "{}", art.shell_root_html);
    assert!(art.shell_root_html.contains(r#"ae-svg-start="0.2""#), "{}", art.shell_root_html);
    assert!(art.shell_root_html.contains(r#"ae-svg-end="0.8""#), "{}", art.shell_root_html);
    assert!(art.shell_root_html.contains(r#"ae-svg-state="paused""#), "{}", art.shell_root_html);
    assert!(art.shell_root_html.contains("ae-anim-complete="), "{}", art.shell_root_html);
}

#[test]
fn svg_children_get_bindable_ids_token_paints_and_valid_smil() {
    use expr_rust_proto::expr::{Call, Ident};
    use expr_rust_proto::{Constant, Expr};
    use layout_rust_proto::{LiteralValue, NodeType, SvgElement, SvgElementType, UINode, UIScreen};

    let num = |v: f64| {
        let mut e = Expr::new();
        let mut c = Constant::new();
        c.set_double_value(v);
        e.set_const_expr(c);
        e
    };
    let text = |v: &str| {
        let mut e = Expr::new();
        let mut c = Constant::new();
        c.set_string_value(v);
        e.set_const_expr(c);
        e
    };
    let call = |f: &str, args: Vec<Expr>| {
        let mut e = Expr::new();
        let mut c = Call::new();
        c.set_function(f);
        for a in args {
            c.args_mut().push(a);
        }
        e.set_call_expr(c);
        e
    };
    let mut h = Expr::new();
    let mut h_id = Ident::new();
    h_id.set_name("h");
    h.set_ident_expr(h_id);

    let mut screen = UIScreen::new();
    screen.set_screen_id("svg_fix_test");
    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Box);
    let mut svg_node = UINode::new();
    svg_node.set_id("chart");
    svg_node.set_type(NodeType::Svg);
    let mut svg_root = SvgElement::new();
    svg_root.set_type(SvgElementType::Svg);
    svg_root.set_id("chart");
    svg_root.set_view_box("0 0 100 100");

    // y = 160 - Number(h): reactive, no id.
    let mut rect = SvgElement::new();
    rect.set_type(SvgElementType::Rect);
    rect.set_y(call("_-_", vec![num(160.0), call("Number", vec![h])]));
    svg_root.children_mut().push(rect);

    // A token fill and two half-specified SMIL animations.
    let mut circle = SvgElement::new();
    circle.set_type(SvgElementType::Circle);
    circle.set_cx(num(10.0));
    circle.set_fill(text("var(--accent)"));
    let mut to_only = SvgElement::new();
    to_only.set_type(SvgElementType::Animate);
    to_only.set_attribute_name("r");
    to_only.values_mut().push("");
    to_only.values_mut().push("20");
    to_only.set_dur_ms(500);
    circle.children_mut().push(to_only);
    let mut from_only = SvgElement::new();
    from_only.set_type(SvgElementType::Animate);
    from_only.set_attribute_name("cx");
    from_only.values_mut().push("5");
    from_only.values_mut().push("");
    from_only.set_dur_ms(500);
    circle.children_mut().push(from_only);
    let mut no_base = SvgElement::new();
    no_base.set_type(SvgElementType::Animate);
    no_base.set_attribute_name("opacity");
    no_base.values_mut().push("0.5");
    no_base.values_mut().push("");
    no_base.set_dur_ms(500);
    circle.children_mut().push(no_base);
    svg_root.children_mut().push(circle);

    // A React-spelled presentation attribute.
    let mut label = SvgElement::new();
    label.set_type(SvgElementType::Text);
    let mut size = LiteralValue::new();
    size.set_string_value("11");
    label.custom_attributes_mut().insert("fontSize", size);
    svg_root.children_mut().push(label);

    svg_node.set_svg_element(svg_root);
    root.children_mut().push(svg_node);
    screen.set_root(root);

    let frozen =
        crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
    let html = transcode_upb_screen_direct(
        &screen,
        "/svg_fix_test",
        "/_aether/styles/aether.css",
        "hash",
        r#"{"h":40}"#,
        true,
        &frozen,
    )
    .unwrap()
    .shell_root_html;

    assert!(html.contains(r#"<rect y="120" id="chart__s0" />"#), "rect: {html}");
    assert!(html.contains("<!--ae-attr:chart__s0:h:y:e_"), "rect binding: {html}");
    assert!(html.contains(r#"<circle cx="10" style="fill: var(--accent)">"#), "token fill: {html}");
    assert!(
        html.contains(r#"<animate attributeName="r" to="20" dur="500ms" />"#),
        "to-only: {html}"
    );
    assert!(
        html.contains(r#"<animate attributeName="cx" from="5" to="10" dur="500ms" />"#),
        "from-only: {html}"
    );
    assert!(!html.contains(r#"attributeName="opacity""#), "unresolvable from-only kept: {html}");
    assert!(!html.contains("values=\";"), "empty SMIL endpoint: {html}");
    assert!(html.contains(r#"<text font-size="11">"#), "font-size: {html}");
}

#[test]
fn test_svg_hit_regions_ssr_emits_accessible_rects_subgraph_first() {
    use layout_rust_proto::{
        Action, NodeType, SvgElement, SvgElementType, SvgHitRegion, UINode, UIScreen,
    };

    let mut screen = UIScreen::new();
    screen.set_screen_id("svg_hits");

    let mut svg_root = SvgElement::new();
    svg_root.set_type(SvgElementType::Svg);
    svg_root.set_view_box("0 0 200 100");

    let mut node_hit = SvgHitRegion::new();
    node_hit.set_id("A");
    node_hit.set_kind("node");
    node_hit.set_label("Start & Go");
    node_hit.set_x(20.0);
    node_hit.set_y(10.0);
    node_hit.set_width(60.0);
    node_hit.set_height(40.0);
    node_hit.set_callback("openStart");
    node_hit.set_tooltip("Click <Start>");
    svg_root.hit_regions_mut().push(node_hit);

    let mut sg_hit = SvgHitRegion::new();
    sg_hit.set_id("sg1");
    sg_hit.set_kind("subgraph");
    sg_hit.set_x(0.0);
    sg_hit.set_y(0.0);
    sg_hit.set_width(200.0);
    sg_hit.set_height(100.0);
    svg_root.hit_regions_mut().push(sg_hit);

    let mut zero_hit = SvgHitRegion::new();
    zero_hit.set_id("empty");
    zero_hit.set_kind("node");
    zero_hit.set_width(0.0);
    zero_hit.set_height(20.0);
    svg_root.hit_regions_mut().push(zero_hit);

    let mut tap = Action::new();
    tap.set_trigger("onTap");
    tap.set_script_payload("e_tap01");

    let mut svg_node = UINode::new();
    svg_node.set_id("diagram");
    svg_node.set_type(NodeType::Svg);
    svg_node.set_svg_element(svg_root);
    svg_node.actions_mut().push(tap);

    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Stack);
    root.children_mut().push(svg_node);
    screen.set_root(root);

    let frozen =
        crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
    let html = transcode_upb_screen_direct(
        &screen,
        "/svg_hits",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap()
    .shell_root_html;

    assert!(html.contains(r#"data-ae-svg-hits="true""#), "missing root marker: {html}");
    assert!(!html.contains(r#"data-ae-hit-id="empty""#), "zero-area region emitted: {html}");
    let sg_pos = html.find(r#"data-ae-hit-id="sg1""#).expect("subgraph rect emitted");
    let node_pos = html.find(r#"data-ae-hit-id="A""#).expect("node rect emitted");
    assert!(sg_pos < node_pos, "subgraph must precede node in DOM paint order: {html}");
    assert!(
        html.contains(r#"role="button" tabindex="0" aria-label="Start &amp; Go""#),
        "escaped aria-label: {html}"
    );
    assert!(
        html.contains(r#"role="button" tabindex="0" aria-label="sg1""#),
        "id fallback aria-label: {html}"
    );
    assert!(html.contains(r#"data-ae-hit-callback="openStart""#), "callback attr: {html}");
    assert!(html.contains("<title>Click &lt;Start&gt;</title>"), "escaped tooltip title: {html}");
}

#[test]
fn test_svg_hit_regions_ssr_emits_polygon_and_polyline_outlines() {
    use layout_rust_proto::{
        Action, NodeType, SvgElement, SvgElementType, SvgHitRegion, UINode, UIScreen,
    };

    let mut svg_root = SvgElement::new();
    svg_root.set_type(SvgElementType::Svg);
    svg_root.set_view_box("0 0 100 100");
    let region = |id: &str, x: f32, y: f32, w: f32, h: f32, outline: &[f32], slop: f32| {
        let mut r = SvgHitRegion::new();
        r.set_id(id);
        r.set_kind("node");
        r.set_x(x);
        r.set_y(y);
        r.set_width(w);
        r.set_height(h);
        for &v in outline {
            r.polygon_mut().push(v);
        }
        r.set_stroke_slop(slop);
        r
    };
    svg_root.hit_regions_mut().push(region(
        "diamond",
        0.0,
        0.0,
        10.0,
        10.0,
        &[5.0, 0.0, 10.0, 5.0, 5.0, 10.0, 0.0, 5.0],
        0.0,
    ));
    svg_root.hit_regions_mut().push(region(
        "edge",
        19.0,
        19.0,
        12.0,
        2.0,
        &[20.0, 20.0, 30.0, 20.0],
        1.0,
    ));
    svg_root.hit_regions_mut().push(region("odd", 40.0, 40.0, 5.0, 5.0, &[1.0, 2.0, 3.0], 0.0));

    let mut tap = Action::new();
    tap.set_trigger("onTap");
    tap.set_script_payload("e_tap01");
    let mut svg_node = UINode::new();
    svg_node.set_id("diagram");
    svg_node.set_type(NodeType::Svg);
    svg_node.set_svg_element(svg_root);
    svg_node.actions_mut().push(tap);
    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Stack);
    root.children_mut().push(svg_node);
    let mut screen = UIScreen::new();
    screen.set_screen_id("svg_outlines");
    screen.set_root(root);

    let frozen =
        crate::css::AtomicStyleRegistry::new(crate::css::CompilationMode::Development).freeze();
    let html = transcode_upb_screen_direct(
        &screen,
        "/svg_outlines",
        "/_aether/styles/aether.css",
        "hash",
        "{}",
        true,
        &frozen,
    )
    .unwrap()
    .shell_root_html;

    assert!(
        html.contains(r#"<polygon points="5,0 10,5 5,10 0,5" x="0" y="0" width="10" height="10" fill="transparent" pointer-events="all""#),
        "closed outline: {html}"
    );
    assert!(
        html.contains(r#"<polyline points="20,20 30,20" fill="none" stroke="transparent" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" pointer-events="stroke" data-ae-hit-slop="1" x="19""#),
        "open outline: {html}"
    );
    assert!(
        html.contains(r#"<rect x="40" y="40" width="5" height="5""#),
        "malformed outline: {html}"
    );
}
