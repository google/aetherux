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

use super::*;
use crate::flat_ops::describe_ops;
use lp::{NodeType, UINode, UIScreen};

struct MapTokens(Vec<(&'static str, u32)>);

impl ColorTokens for MapTokens {
    fn color(&self, key: &str) -> Option<u32> {
        self.0.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
    }
    fn resolver_color(&self, key: &str, dark: bool) -> Option<u32> {
        if dark {
            if let Some(v) = self.color(&format!("{key}.dark")) {
                return Some(v);
            }
        }
        self.color(key)
    }
}

const BB: RectPx = [10.0, 20.0, 110.0, 70.0];

fn node(id: &str, ty: NodeType) -> UINode {
    let mut n = UINode::new();
    n.set_id(id);
    n.set_type(ty);
    n
}

fn tree_of(root: UINode) -> UpbNodeTree {
    let mut screen = UIScreen::new();
    screen.set_screen_id("paint");
    screen.set_root(root);
    UpbNodeTree::from_screen(screen)
}

fn env(colors: &dyn ColorTokens, dark: bool) -> PaintEnv<'_> {
    PaintEnv { density: 2.0, dark, colors }
}

fn resolve(n: UINode, e: &PaintEnv<'_>) -> Result<NodePaint, Unsupported> {
    let tree = tree_of(n);
    let h = tree.find_by_id("n");
    resolve_node_paint(&tree, h, e)
}

fn render_in(tree: &UpbNodeTree, id: &str, e: &PaintEnv<'_>, bb: RectPx, cb: RectPx) -> String {
    let h = tree.find_by_id(id);
    let p = resolve_node_paint(tree, h, e).expect("supported");
    let mut w = FlatOpWriter::new();
    let scope = p.emit_before_children(&mut w, bb);
    p.emit_content(&mut w, tree, h, cb);
    p.emit_after_children(&mut w, bb, scope);
    assert!(w.is_balanced());
    describe_ops(&w.ops, &w.strings)
}

fn render(n: UINode, e: &PaintEnv<'_>) -> String {
    render_in(&tree_of(n), "n", e, BB, BB)
}

fn render_cb(n: UINode, e: &PaintEnv<'_>, cb: RectPx) -> String {
    render_in(&tree_of(n), "n", e, BB, cb)
}

fn light() -> PaintEnv<'static> {
    env(&NoColorTokens, false)
}

#[test]
fn plain_box_paints_nothing() {
    assert_eq!(render(node("n", NodeType::Box), &light()), "");
}

#[test]
fn solid_background() {
    let mut n = node("n", NodeType::Box);
    n.layout_style_mut().background_color_mut().set_argb(0xFF112233);
    assert_eq!(render(n, &light()), "rect [10,20,110,70] #FF112233\n");
}

#[test]
fn token_background_light_and_dark() {
    let tokens = MapTokens(vec![("brand", 0xFF0000AA), ("brand.dark", 0xFF0000BB)]);
    let mut n = node("n", NodeType::Box);
    n.layout_style_mut().background_color_mut().set_token_key("brand");
    // Style tokens resolve for the light theme even when dark
    // (UpbTree.kt:2359 passes no isDark).
    assert_eq!(render(n.clone(), &env(&tokens, false)), "rect [10,20,110,70] #FF0000AA\n");
    assert_eq!(render(n, &env(&tokens, true)), "rect [10,20,110,70] #FF0000AA\n");

    // Unresolved tokens are transparent when no tokens are loaded.
    let mut s = node("n", NodeType::Box);
    s.layout_style_mut().background_color_mut().set_token_key("--color-surface-container");
    assert_eq!(render(s.clone(), &light()), "");
    assert_eq!(render(s.clone(), &env(&NoColorTokens, true)), "");
    let over = MapTokens(vec![("--color-surface-container", 0xFF123456)]);
    assert_eq!(render(s, &env(&over, false)), "rect [10,20,110,70] #FF123456\n");

    let mut u = node("n", NodeType::Box);
    u.layout_style_mut().background_color_mut().set_token_key("--nope");
    assert_eq!(render(u, &light()), "");
}

#[test]
fn linear_and_radial_gradient() {
    let mut n = node("n", NodeType::Box);
    {
        let mut ls = n.layout_style_mut();
        let mut g = ls.background_gradient_mut();
        g.set_kind(lp::GradientKind::Linear);
        g.set_angle_deg(90.0);
        let mut a = lp::GradientStop::new();
        a.color_mut().set_argb(0xFF000000);
        a.set_offset(0.0);
        let mut b = lp::GradientStop::new();
        b.color_mut().set_argb(0xFFFFFFFF);
        b.set_offset(1.0);
        g.stops_mut().push(a);
        g.stops_mut().push(b);
    }
    assert_eq!(
        render(n.clone(), &light()),
        "gradient [10,20,110,70] r[0,0,0,0] kind0 g[10,45,110,45] #FF000000@0 #FFFFFFFF@1\n"
    );
    n.layout_style_mut().background_gradient_mut().set_kind(lp::GradientKind::Radial);
    assert_eq!(
        render(n, &light()),
        "gradient [10,20,110,70] r[0,0,0,0] kind1 g[60,45,55.9,0] #FF000000@0 #FFFFFFFF@1\n"
    );
}

#[test]
fn single_stop_gradient_is_dropped() {
    let mut n = node("n", NodeType::Box);
    let mut a = lp::GradientStop::new();
    a.color_mut().set_argb(0xFF000000);
    n.layout_style_mut().background_gradient_mut().stops_mut().push(a);
    assert_eq!(render(n, &light()), "");
}

#[test]
fn radii_resolve_and_clamp() {
    // 8dp uniform at density 2 = 16px.
    let mut n = node("n", NodeType::Box);
    n.layout_style_mut().background_color_mut().set_argb(0xFF112233);
    {
        let mut ls = n.layout_style_mut();
        let mut r = ls.radius_mut();
        r.top_left_mut().set_dp(8.0);
        r.top_right_mut().set_dp(8.0);
        r.bottom_left_mut().set_dp(8.0);
        r.bottom_right_mut().set_dp(8.0);
    }
    assert_eq!(render(n.clone(), &light()), "rrect [10,20,110,70] r[16,16,16,16] #FF112233\n");
    // 100dp corners on a 100x50 box: the vertical pairs scale to fit the
    // height (25 each).
    {
        let mut ls = n.layout_style_mut();
        let mut r = ls.radius_mut();
        r.top_left_mut().set_dp(100.0);
        r.top_right_mut().set_dp(100.0);
        r.bottom_left_mut().set_dp(100.0);
        r.bottom_right_mut().set_dp(100.0);
    }
    assert_eq!(render(n.clone(), &light()), "rrect [10,20,110,70] r[25,25,25,25] #FF112233\n");
    // Top corners only, 40dp = 80px each: Compose keeps 50 per pair
    // (tl + bl <= 50), then Skia scales tl + tr = 100 to fit the width.
    let mut t = node("n", NodeType::Box);
    t.layout_style_mut().background_color_mut().set_argb(0xFF112233);
    t.layout_style_mut().radius_mut().top_left_mut().set_dp(40.0);
    t.layout_style_mut().radius_mut().top_right_mut().set_dp(40.0);
    assert_eq!(render(t, &light()), "rrect [10,20,110,70] r[50,50,0,0] #FF112233\n");
    // Logical corners in LTR: top_start is top-left.
    let mut l = node("n", NodeType::Box);
    l.layout_style_mut().background_color_mut().set_argb(0xFF112233);
    l.layout_style_mut().radius_mut().top_start_mut().set_dp(4.0);
    l.layout_style_mut().radius_mut().bottom_end_mut().set_dp(2.0);
    assert_eq!(render(l.clone(), &light()), "rrect [10,20,110,70] r[8,0,4,0] #FF112233\n");
    // ... and top-right in RTL.
    l.layout_style_mut().set_layout_direction(lp::LayoutDirection::Rtl);
    assert_eq!(render(l.clone(), &light()), "rrect [10,20,110,70] r[0,8,0,4] #FF112233\n");
    l.layout_style_mut().set_layout_direction(lp::LayoutDirection::Auto);
    assert_eq!(resolve(l, &light()).unwrap_err().0, "direction-dependent style under dir=auto");
}

#[test]
fn percentage_radii_and_translates_resolve_against_the_box() {
    // `border-radius: 50%` is half the shorter side (Compose `CornerSize(50)`): a 25px pill on
    // the 100x50 box, a circle on a square.
    let mut n = node("n", NodeType::Box);
    n.layout_style_mut().background_color_mut().set_argb(0xFF112233);
    {
        let mut ls = n.layout_style_mut();
        let mut r = ls.radius_mut();
        r.top_left_mut().set_percentage(0.5);
        r.top_right_mut().set_percentage(0.5);
        r.bottom_left_mut().set_percentage(0.5);
        r.bottom_right_mut().set_percentage(0.5);
    }
    assert_eq!(render(n.clone(), &light()), "rrect [10,20,110,70] r[25,25,25,25] #FF112233\n");
    let square = [0.0, 0.0, 40.0, 40.0];
    assert_eq!(
        render_in(&tree_of(n), "n", &light(), square, square),
        "rrect [0,0,40,40] r[20,20,20,20] #FF112233\n"
    );
    // A percentage corner mixes with length corners and logical corners.
    let mut m = node("n", NodeType::Box);
    m.layout_style_mut().background_color_mut().set_argb(0xFF112233);
    m.layout_style_mut().radius_mut().top_start_mut().set_percentage(0.2);
    m.layout_style_mut().radius_mut().top_right_mut().set_dp(4.0);
    assert_eq!(render(m.clone(), &light()), "rrect [10,20,110,70] r[10,8,0,0] #FF112233\n");
    m.layout_style_mut().set_layout_direction(lp::LayoutDirection::Rtl);
    assert_eq!(render(m, &light()), "rrect [10,20,110,70] r[0,10,0,0] #FF112233\n");

    // `translate(-50%, -50%)` moves the node by half its own border box.
    let mut t = node("n", NodeType::Box);
    {
        let mut ls = t.layout_style_mut();
        let mut tr = ls.transform_mut();
        tr.translate_x_mut().set_percentage(-0.5);
        tr.translate_y_mut().set_percentage(-0.5);
    }
    let m2d = resolve(t.clone(), &light()).unwrap().transform_matrix(BB).expect("transform");
    assert_eq!(m2d, [1.0, 0.0, 0.0, 1.0, -50.0, -25.0]);
    let tree = tree_of(t);
    let h = tree.find_by_id("n");
    let p = resolve_node_paint_headless(&tree, h, &light(), None, false).unwrap();
    let mut w = FlatOpWriter::new();
    let scope = p.emit_before_children(&mut w, BB);
    p.emit_after_children(&mut w, BB, scope);
    assert!(w.is_balanced());
    assert_eq!(describe_ops(&w.ops, &w.strings), "translate [-50,-25]\npop_translate\n");
}

#[test]
fn border_styles() {
    let mut n = node("n", NodeType::Box);
    {
        let mut ls = n.layout_style_mut();
        let mut b = ls.border_mut();
        b.set_style(lp::BorderStyle::Solid);
        b.width_dim_mut().set_dp(1.5);
        b.color_mut().set_argb(0xFF00FF00);
    }
    assert_eq!(
        render(n.clone(), &light()),
        "border [10,20,110,70] r[0,0,0,0] w3 #FF00FF00 style0\n"
    );
    n.layout_style_mut().border_mut().set_style(lp::BorderStyle::Dashed);
    assert_eq!(
        render(n.clone(), &light()),
        "border [10,20,110,70] r[0,0,0,0] w3 #FF00FF00 style1\n"
    );
    n.layout_style_mut().border_mut().set_style(lp::BorderStyle::Dotted);
    assert_eq!(
        render(n.clone(), &light()),
        "border [10,20,110,70] r[0,0,0,0] w3 #FF00FF00 style2\n"
    );
    // Width 0 draws nothing (e.g. `borderWidth: isWin ? 3 : 0`).
    n.layout_style_mut().border_mut().width_dim_mut().set_dp(0.0);
    assert_eq!(render(n.clone(), &light()), "");
    // Style NONE draws nothing.
    n.layout_style_mut().border_mut().width_dim_mut().set_dp(1.5);
    n.layout_style_mut().border_mut().set_style(lp::BorderStyle::None);
    assert_eq!(render(n, &light()), "");
}

#[test]
fn border_sides_and_outline() {
    let mut n = node("n", NodeType::Box);
    {
        let mut ls = n.layout_style_mut();
        let mut s = ls.border_sides_mut();
        s.top_mut().set_style(lp::BorderStyle::Solid);
        s.top_mut().width_dim_mut().set_dp(1.0);
        s.top_mut().color_mut().set_argb(0xFF0000FF);
        s.start_mut().set_style(lp::BorderStyle::Dashed);
        s.start_mut().width_dim_mut().set_dp(5.0);
        s.start_mut().color_mut().set_argb(0xFFFF0000);
    }
    {
        let mut ls = n.layout_style_mut();
        let mut o = ls.outline_mut();
        o.width_mut().set_dp(1.0);
        o.offset_mut().set_dp(2.0);
        o.set_style(lp::BorderStyle::Solid);
        o.color_mut().set_argb(0xFF333333);
    }
    // Left side (start in LTR) is 10px wide, dashes of 30 every 60 over
    // the 50px height.
    assert_eq!(
        render(n.clone(), &light()),
        "rect [10,20,110,22] #FF0000FF\n\
         rect [10,20,20,50] #FFFF0000\n\
         border [4,14,116,76] r[0,0,0,0] w2 #FF333333 style0\n"
    );
    n.layout_style_mut().border_sides_mut().start_mut().set_style(lp::BorderStyle::Dotted);
    assert_eq!(resolve(n, &light()).unwrap_err().0, "dotted border side");
}

#[test]
fn rounded_outline_grows_radii() {
    let mut n = node("n", NodeType::Box);
    n.layout_style_mut().radius_mut().top_left_mut().set_dp(4.0);
    {
        let mut ls = n.layout_style_mut();
        let mut o = ls.outline_mut();
        o.width_mut().set_dp(1.0);
        o.set_style(lp::BorderStyle::Solid);
        o.color_mut().set_argb(0xFF333333);
    }
    // Center line 1px out with radius 8 + 1 = 9; the op's outer edge is
    // 2px out with radius 10.
    assert_eq!(render(n, &light()), "border [8,18,112,72] r[10,0,0,0] w2 #FF333333 style0\n");
}

#[test]
fn shadows() {
    let mut n = node("n", NodeType::Box);
    n.layout_style_mut().background_color_mut().set_argb(0xFFFFFFFF);
    n.layout_style_mut().radius_mut().top_left_mut().set_dp(4.0);
    n.layout_style_mut().radius_mut().top_right_mut().set_dp(4.0);
    n.layout_style_mut().radius_mut().bottom_left_mut().set_dp(4.0);
    n.layout_style_mut().radius_mut().bottom_right_mut().set_dp(4.0);
    let mut s = lp::BoxShadowInfo::new();
    s.offset_y_mut().set_dp(2.0);
    s.blur_radius_mut().set_dp(4.0);
    s.spread_radius_mut().set_dp(1.0);
    s.color_mut().set_argb(0x40000000);
    n.layout_style_mut().box_shadows_mut().push(s);
    let mut flat = lp::BoxShadowInfo::new();
    flat.offset_x_mut().set_dp(3.0);
    n.layout_style_mut().box_shadows_mut().push(flat);
    assert_eq!(
        render(n.clone(), &light()),
        // The op records the spread, so replayers can clip the box out; a shadow with no
        // blur is still a shadow, offset, not a fill under the box.
        "shadow [8,18,112,72] r[8,8,8,8] d[0,4] blur8 spread2 #40000000\n\
         shadow [10,20,110,70] r[8,8,8,8] d[6,0] blur0 spread0 #FF000000\n\
         rrect [10,20,110,70] r[8,8,8,8] #FFFFFFFF\n"
    );
    let mut inset = lp::BoxShadowInfo::new();
    inset.set_inset(true);
    n.layout_style_mut().box_shadows_mut().push(inset);
    assert_eq!(resolve(n, &light()).unwrap_err().0, "inset box shadow");
}

#[test]
fn opacity_layer_and_fold() {
    // A leaf with one op folds the alpha into its color.
    let mut n = node("n", NodeType::Box);
    n.layout_style_mut().background_color_mut().set_argb(0xFF112233);
    n.layout_style_mut().set_opacity(0.5);
    assert_eq!(render(n.clone(), &light()), "rect [10,20,110,70] #80112233\n");
    // Two ops need a layer, which includes the margin.
    n.layout_style_mut().margin_mut().left_mut().set_dp(4.0);
    n.layout_style_mut().margin_mut().top_mut().set_dp(1.0);
    {
        let mut ls = n.layout_style_mut();
        let mut b = ls.border_mut();
        b.set_style(lp::BorderStyle::Solid);
        b.width_dim_mut().set_dp(1.0);
        b.color_mut().set_argb(0xFF000000);
    }
    assert_eq!(
        render(n.clone(), &light()),
        "alpha [2,18,110,70] 0.5\n\
         rect [10,20,110,70] #FF112233\n\
         border [10,20,110,70] r[0,0,0,0] w2 #FF000000 style0\n\
         pop_alpha\n"
    );
    // A container always gets a layer.
    let mut parent = node("n", NodeType::Stack);
    parent.layout_style_mut().set_opacity(0.0);
    parent.children_mut().push(node("c", NodeType::Text));
    let p = resolve(parent.clone(), &light()).unwrap();
    assert!(p.is_invisible());
    assert_eq!(render(parent, &light()), "alpha [10,20,110,70] 0\npop_alpha\n");
    // Opacity 1 is no layer.
    let mut one = node("n", NodeType::Box);
    one.layout_style_mut().set_opacity(1.0);
    assert_eq!(resolve(one, &light()).unwrap().alpha(), 1.0);
}

#[test]
fn overflow_clip_order() {
    let mut n = node("n", NodeType::Box);
    n.layout_style_mut().set_overflow(lp::OverflowMode::Hidden);
    n.layout_style_mut().background_color_mut().set_argb(0xFF112233);
    let mut s = lp::BoxShadowInfo::new();
    s.blur_radius_mut().set_dp(1.0);
    s.color_mut().set_argb(0xFF000000);
    n.layout_style_mut().box_shadows_mut().push(s);
    {
        let mut ls = n.layout_style_mut();
        let mut b = ls.border_mut();
        b.set_style(lp::BorderStyle::Solid);
        b.width_dim_mut().set_dp(1.0);
        b.color_mut().set_argb(0xFF00FF00);
    }
    {
        let mut ls = n.layout_style_mut();
        let mut o = ls.outline_mut();
        o.width_mut().set_dp(1.0);
        o.set_style(lp::BorderStyle::Solid);
        o.color_mut().set_argb(0xFF333333);
    }
    assert_eq!(
        render(n, &light()),
        "shadow [10,20,110,70] r[0,0,0,0] d[0,0] blur2 spread0 #FF000000\n\
         clip [10,20,110,70] r[0,0,0,0]\n\
         rect [10,20,110,70] #FF112233\n\
         border [10,20,110,70] r[0,0,0,0] w2 #FF00FF00 style0\n\
         pop_clip\n\
         border [8,18,112,72] r[0,0,0,0] w2 #FF333333 style0\n"
    );
}

#[test]
fn image_slot_and_rounded_clip() {
    let mut n = node("n", NodeType::Image);
    n.set_url("https://example.com/a.png");
    n.set_image_aspect_scale("aspect-fill");
    n.layout_style_mut().radius_mut().top_left_mut().set_dp(6.0);
    n.layout_style_mut().radius_mut().top_right_mut().set_dp(6.0);
    n.layout_style_mut().radius_mut().bottom_left_mut().set_dp(6.0);
    n.layout_style_mut().radius_mut().bottom_right_mut().set_dp(6.0);
    assert_eq!(
        render_cb(n.clone(), &light(), [12.0, 22.0, 108.0, 68.0]),
        "clip [10,20,110,70] r[12,12,12,12]\n\
         image [12,22,108,68] r[0,0,0,0] \"https://example.com/a.png\" scale2 ph#FFCCCCCC\n\
         pop_clip\n"
    );
    let mut plain = node("n", NodeType::Image);
    plain.set_url("u");
    plain.set_media_object_fit("none");
    assert_eq!(
        render(plain, &light()),
        "image [10,20,110,70] r[0,0,0,0] \"u\" scale3 ph#FFCCCCCC\n"
    );
    let mut ph = node("n", NodeType::Image);
    ph.set_url("u");
    ph.set_image_placeholder("data:image/png;base64,AAAA");
    assert_eq!(resolve(ph, &light()).unwrap_err().0, "image data-uri placeholder");
    assert_eq!(resolve(node("n", NodeType::Image), &light()).unwrap_err().0, "image without url");
}

fn sexpr_num(v: f64) -> crate::expr_rust_proto::Expr {
    let mut e = crate::expr_rust_proto::Expr::new();
    e.const_expr_mut().set_double_value(v);
    e
}

fn sexpr_str(v: &str) -> crate::expr_rust_proto::Expr {
    let mut e = crate::expr_rust_proto::Expr::new();
    e.const_expr_mut().set_string_value(v);
    e
}

#[test]
fn svg_shapes() {
    let mut n = node("n", NodeType::Svg);
    {
        let mut root = n.svg_element_mut();
        root.set_type(lp::SvgElementType::Svg);
        let mut path = lp::SvgElement::new();
        path.set_type(lp::SvgElementType::Path);
        path.set_d(sexpr_str("M0 0L4 4"));
        path.set_fill(sexpr_str("#f00"));
        root.children_mut().push(path);
        let mut rect = lp::SvgElement::new();
        rect.set_type(lp::SvgElementType::Rect);
        rect.set_x(sexpr_num(1.0));
        rect.set_width(sexpr_num(10.0));
        rect.set_height(sexpr_num(6.0));
        rect.set_rx(sexpr_num(2.0));
        rect.set_fill(sexpr_str("none"));
        rect.set_stroke(sexpr_str("currentColor"));
        rect.set_stroke_width(sexpr_num(2.0));
        root.children_mut().push(rect);
        let mut circle = lp::SvgElement::new();
        circle.set_type(lp::SvgElementType::Circle);
        circle.set_cx(sexpr_num(5.0));
        circle.set_cy(sexpr_num(5.0));
        circle.set_r(sexpr_num(3.0));
        root.children_mut().push(circle);
        let mut line = lp::SvgElement::new();
        line.set_type(lp::SvgElementType::Line);
        line.set_x2(sexpr_num(8.0));
        line.set_stroke(sexpr_str("var(--color-primary)"));
        root.children_mut().push(line);
    }
    let tokens = MapTokens(vec![
        ("color-on-background", 0xFF0F172A),
        ("color-on-background.dark", 0xFFF8FAFC),
        ("--color-primary", 0xFF0F172A),
        ("--color-primary.dark", 0xFFF8FAFC),
    ]);
    assert_eq!(
        render_cb(n.clone(), &env(&tokens, false), [12.0, 22.0, 36.0, 46.0]),
        "svg [12,22,24,24] vb[0,0,24,24] \"M0 0L4 4\" fill#FFFF0000 stroke#00000000 w0\n\
         border [12,21,24,29] r[3,3,3,3] w2 #FF0F172A style0\n\
         rrect [14,24,20,30] r[3,3,3,3] #FF000000\n\
         svg [12,22,24,24] vb[0,0,24,24] \"M0 0L8 0\" fill#00000000 stroke#FF0F172A w1\n"
    );
    // Dark: currentColor and var() follow the loaded dark tokens.
    let dark = env(&tokens, true);
    let out = render_cb(n, &dark, [12.0, 22.0, 36.0, 46.0]);
    assert!(out.contains("border [12,21,24,29] r[3,3,3,3] w2 #FFF8FAFC style0"), "{out}");
    assert!(out.contains("stroke#FFF8FAFC w1"), "{out}");
}

#[test]
fn svg_unsupported() {
    let with_child = |el: lp::SvgElement| {
        let mut n = node("n", NodeType::Svg);
        n.svg_element_mut().set_type(lp::SvgElementType::Svg);
        n.svg_element_mut().children_mut().push(el);
        n
    };
    let mut g = lp::SvgElement::new();
    g.set_type(lp::SvgElementType::G);
    assert_eq!(resolve(with_child(g), &light()).unwrap_err().0, "svg element needs AE2D");
    let mut url = lp::SvgElement::new();
    url.set_type(lp::SvgElementType::Path);
    url.set_d(sexpr_str("M0 0"));
    url.set_fill(sexpr_str("url(#g)"));
    assert_eq!(resolve(with_child(url), &light()).unwrap_err().0, "svg paint server");
    let mut bound = lp::SvgElement::new();
    bound.set_type(lp::SvgElementType::Circle);
    let mut ident = crate::expr_rust_proto::Expr::new();
    ident.ident_expr_mut().set_name("radius");
    bound.set_r(ident);
    assert_eq!(resolve(with_child(bound), &light()).unwrap_err().0, "svg attribute bound to state");
    let mut ellipse = lp::SvgElement::new();
    ellipse.set_type(lp::SvgElementType::Ellipse);
    ellipse.set_rx(sexpr_num(2.0));
    ellipse.set_ry(sexpr_num(3.0));
    assert_eq!(resolve(with_child(ellipse), &light()).unwrap_err().0, "svg ellipse");
    let mut anim = node("n", NodeType::Svg);
    anim.svg_element_mut().set_animate(true);
    assert_eq!(resolve(anim, &light()).unwrap_err().0, "animated svg");
}

#[test]
fn progress_bar() {
    // 100x8 px canvas at density 2: stroke 8, no gap (the two round caps touch) and no stop
    // dot, as `LinearProgress` draws it; the SDK's default primary over its default
    // surface-container.
    let mut n = node("n", NodeType::Progress);
    n.set_progress_value(25.0);
    assert_eq!(
        render_cb(n.clone(), &light(), [0.0, 0.0, 100.0, 8.0]),
        "rrect [29,0,100,8] r[4,4,4,4] #FFF8FAFC\n\
         rrect [0,0,29,8] r[4,4,4,4] #FF0F172A\n"
    );
    // RTL mirrors the bar.
    n.layout_style_mut().set_layout_direction(lp::LayoutDirection::Rtl);
    assert_eq!(
        render_cb(n, &light(), [0.0, 0.0, 100.0, 8.0]),
        "rrect [0,0,71,8] r[4,4,4,4] #FFF8FAFC\n\
         rrect [71,0,100,8] r[4,4,4,4] #FF0F172A\n"
    );
    assert_eq!(
        resolve(node("n", NodeType::Progress), &light()).unwrap_err().0,
        "indeterminate progress"
    );
}

#[test]
fn progress_bar_uses_the_theme_scheme_and_its_own_color() {
    let tokens = MapTokens(vec![
        ("color-primary", 0xFF2563EB),
        ("color-primary.dark", 0xFF3B82F6),
        ("color-surface-container", 0xFFEEEEEE),
    ]);
    let cb = [0.0, 0.0, 100.0, 8.0];
    let mut n = node("n", NodeType::Progress);
    n.set_progress_value(25.0);
    assert_eq!(
        render_cb(n.clone(), &env(&tokens, false), cb),
        "rrect [29,0,100,8] r[4,4,4,4] #FFEEEEEE\n\
         rrect [0,0,29,8] r[4,4,4,4] #FF2563EB\n"
    );
    // Dark: the theme's dark primary; a token with no `.dark` value keeps its base value.
    assert_eq!(
        render_cb(n.clone(), &env(&tokens, true), cb),
        "rrect [29,0,100,8] r[4,4,4,4] #FFEEEEEE\n\
         rrect [0,0,29,8] r[4,4,4,4] #FF3B82F6\n"
    );
    // The node's own color wins over primary.
    n.layout_style_mut().text_style_mut().color_mut().set_argb(0xFF16A34A);
    assert_eq!(
        render_cb(n, &env(&tokens, false), cb),
        "rrect [29,0,100,8] r[4,4,4,4] #FFEEEEEE\n\
         rrect [0,0,29,8] r[4,4,4,4] #FF16A34A\n"
    );
}

#[test]
fn button_default_and_variants() {
    let mut n = node("n", NodeType::Button);
    n.children_mut().push(node("label", NodeType::Text));
    let cb = [10.0, 20.0, 110.0, 60.0];
    // No theme tokens: the SDK's default scheme (`Theme.colorScheme`), never M3 baseline.
    assert_eq!(
        render_cb(n.clone(), &light(), cb),
        "rrect [10,20,110,60] r[20,20,20,20] #FF0F172A\n"
    );
    n.set_variant(lp::ComponentVariant::Outline);
    assert_eq!(
        render_cb(n.clone(), &light(), cb),
        "border [10,20,110,60] r[20,20,20,20] w2 #FFE2E8F0 style0\n"
    );
    n.set_variant(lp::ComponentVariant::Secondary);
    n.set_disabled(true);
    assert_eq!(
        render_cb(n.clone(), &light(), cb),
        "rrect [10,20,110,60] r[20,20,20,20] #1F0F172A\n\
         border [10,20,110,60] r[20,20,20,20] w2 #FFE2E8F0 style0\n"
    );
    // A typed background and uniform radius are the container's only: like Compose, the
    // node's own box paints no second background.
    let mut t = node("n", NodeType::Button);
    t.layout_style_mut().background_color_mut().set_argb(0xFF00AA00);
    t.layout_style_mut().radius_mut().top_left_mut().set_dp(4.0);
    t.layout_style_mut().radius_mut().top_right_mut().set_dp(4.0);
    t.layout_style_mut().radius_mut().bottom_left_mut().set_dp(4.0);
    t.layout_style_mut().radius_mut().bottom_right_mut().set_dp(4.0);
    assert_eq!(render_cb(t, &light(), cb), "rrect [10,20,110,60] r[8,8,8,8] #FF00AA00\n");
}

#[test]
fn button_variants_use_the_theme_scheme_in_light_and_dark() {
    let tokens = MapTokens(vec![
        ("color-primary", 0xFF2563EB),
        ("color-primary.dark", 0xFF3B82F6),
        ("color-error", 0xFFB91C1C),
    ]);
    let cb = [10.0, 20.0, 110.0, 60.0];
    let button = |variant: lp::ComponentVariant| {
        let mut n = node("n", NodeType::Button);
        n.children_mut().push(node("label", NodeType::Text));
        n.set_variant(variant);
        n
    };
    let fill = |n: UINode, dark: bool| render_cb(n, &env(&tokens, dark), cb);
    assert_eq!(
        fill(button(lp::ComponentVariant::Primary), false),
        "rrect [10,20,110,60] r[20,20,20,20] #FF2563EB\n"
    );
    assert_eq!(
        fill(button(lp::ComponentVariant::Primary), true),
        "rrect [10,20,110,60] r[20,20,20,20] #FF3B82F6\n"
    );
    assert_eq!(
        fill(button(lp::ComponentVariant::Destructive), false),
        "rrect [10,20,110,60] r[20,20,20,20] #FFB91C1C\n"
    );
    // A slot the theme does not define takes the SDK's default for the active scheme:
    // secondary is `--color-surface-container` with a `--color-border` stroke.
    assert_eq!(
        fill(button(lp::ComponentVariant::Secondary), true),
        "rrect [10,20,110,60] r[20,20,20,20] #FF1E293B\n\
         border [10,20,110,60] r[20,20,20,20] w2 #FF1E293B style0\n"
    );
    // The label's content color: the variant's `on*` slot, else the theme default.
    let tree = tree_of(button(lp::ComponentVariant::Primary));
    let h = tree.find_by_id("n");
    assert_eq!(button_label_color(&tree, h, &env(&tokens, false)), Some(0xFFFFFFFF));
    // Ghost labels are `--color-text`, outline labels `--color-primary` (as web).
    let tree = tree_of(button(lp::ComponentVariant::Ghost));
    let h = tree.find_by_id("n");
    assert_eq!(button_label_color(&tree, h, &env(&tokens, false)), Some(0xFF0F172A));
    let tree = tree_of(button(lp::ComponentVariant::Outline));
    let h = tree.find_by_id("n");
    assert_eq!(button_label_color(&tree, h, &env(&tokens, false)), Some(0xFF2563EB));
    let tree = tree_of(button(lp::ComponentVariant::Unspecified));
    let h = tree.find_by_id("n");
    assert_eq!(button_label_color(&tree, h, &env(&tokens, false)), None);
}

/// A button variant's role tokens (`button.secondary.bg` in the app's `tokens.json`) restyle it
/// as they do on web (`var(--button-secondary-bg, var(--color-surface-container))`); a role the
/// app leaves out keeps its semantic default.
#[test]
fn button_role_tokens_override_the_variant_palette() {
    let mut resolver = CoreTokenResolver::new();
    let mut tokens = Vec::new();
    for (key, val) in [
        ("button.secondary.bg", "#AA0000"),
        ("button.secondary.fg", "#00AA00"),
        ("button.secondary.border", "#0000AA"),
        ("button.ghost.bg", "#112233"),
        ("button.danger.border", "#445566"),
    ] {
        let mut t = lp::DesignToken::new();
        t.set_key(key);
        t.set_type("color");
        t.set_string_val(val);
        tokens.push(t);
    }
    resolver.load_bundle(tokens.iter().map(|t| t.as_view()));
    let colors = CoreColorTokens::new(&resolver, None);
    let e = env(&colors, false);
    let cb = [10.0, 20.0, 110.0, 60.0];
    let button = |variant: lp::ComponentVariant| {
        let mut n = node("n", NodeType::Button);
        n.children_mut().push(node("label", NodeType::Text));
        n.set_variant(variant);
        n
    };
    assert_eq!(
        render_cb(button(lp::ComponentVariant::Secondary), &e, cb),
        "rrect [10,20,110,60] r[20,20,20,20] #FFAA0000\n\
         border [10,20,110,60] r[20,20,20,20] w2 #FF0000AA style0\n"
    );
    // A ghost button's container is transparent unless its role sets one.
    assert_eq!(
        render_cb(button(lp::ComponentVariant::Ghost), &e, cb),
        "rrect [10,20,110,60] r[20,20,20,20] #FF112233\n"
    );
    // A role stroke on a variant with none by default.
    assert!(render_cb(button(lp::ComponentVariant::Destructive), &e, cb)
        .contains("border [10,20,110,60] r[20,20,20,20] w2 #FF445566 style0"));
    let tree = tree_of(button(lp::ComponentVariant::Secondary));
    let h = tree.find_by_id("n");
    assert_eq!(button_label_color(&tree, h, &e), Some(0xFF00AA00));
    // No role tokens for primary: its semantic default.
    let tree = tree_of(button(lp::ComponentVariant::Primary));
    let h = tree.find_by_id("n");
    assert_eq!(button_label_color(&tree, h, &e), Some(0xFFFFFFFF));
}

#[test]
fn unsupported_node_types_and_transform() {
    assert_eq!(
        resolve(node("n", NodeType::Input), &light()).unwrap_err().0,
        "node type has no flat painter"
    );
    // A rotation draws on the canvas (`OP_PUSH_TRANSFORM_2D`); a skew or a custom origin does not.
    let mut t = node("n", NodeType::Box);
    t.layout_style_mut().transform_mut().set_rotate_deg(10.0);
    assert!(resolve(t, &light()).unwrap().transform.is_some());
    let mut skewed = node("n", NodeType::Box);
    skewed.layout_style_mut().transform_mut().set_skew_x_deg(10.0);
    assert_eq!(resolve(skewed, &light()).unwrap_err().0, "transform");
    let mut corner = node("n", NodeType::Box);
    corner.layout_style_mut().transform_mut().set_rotate_deg(10.0);
    corner.layout_style_mut().set_transform_origin("top left");
    assert_eq!(resolve(corner, &light()).unwrap_err().0, "transform");
    let mut identity = node("n", NodeType::Box);
    identity.layout_style_mut().transform_mut().set_scale_x(1.0);
    assert!(resolve(identity, &light()).is_ok());
    let mut m = node("n", NodeType::Box);
    m.set_mirror_in_rtl(true);
    m.layout_style_mut().set_layout_direction(lp::LayoutDirection::Rtl);
    assert_eq!(resolve(m, &light()).unwrap_err().0, "mirror_in_rtl in RTL");
}

#[test]
fn core_color_tokens_candidates() {
    let mut resolver = CoreTokenResolver::new();
    let mut tokens = Vec::new();
    for (key, ty, val) in [
        ("brand-primary", "color", "#0000AA"),
        ("brand-primary.dark", "color", "#0000BB"),
        ("gap-lg", "dimension", ""),
    ] {
        let mut t = lp::DesignToken::new();
        t.set_key(key);
        t.set_type(ty);
        if ty == "color" {
            t.set_string_val(val);
        } else {
            t.set_float_val(24.0);
        }
        tokens.push(t);
    }
    resolver.load_bundle(tokens.iter().map(|t| t.as_view()));
    let mut theme = HashMap::new();
    theme.insert("--accent".to_string(), "var(--brand-primary)".to_string());
    theme.insert("--raw".to_string(), "#123".to_string());
    theme.insert("--pad".to_string(), "12px".to_string());
    let c = CoreColorTokens::new(&resolver, Some(&theme));
    assert_eq!(c.resolver_color("--brand-primary", false), Some(0xFF0000AA));
    assert_eq!(c.resolver_color("--brand-primary", true), Some(0xFF0000BB));
    assert_eq!(c.color("accent"), Some(0xFF0000AA));
    assert_eq!(c.color("--raw"), Some(0xFF112233));
    assert_eq!(c.dimension("--gap-lg"), Some(24.0));
    assert_eq!(c.dimension("pad"), Some(12.0));
    assert_eq!(c.color("--missing"), None);
}

#[test]
fn dimension_token_fallbacks() {
    let tree = tree_of(node("n", NodeType::Box));
    let env = light();
    let r = Resolver::new(&env, &tree, INVALID_NODE_HANDLE, false);
    assert_eq!(r.token_dp("--space-3"), Some(12.0));
    assert_eq!(r.token_dp("sys-spacing-large"), Some(24.0));
    assert_eq!(r.token_dp("sys-spacing-huge"), Some(0.0));
    assert_eq!(r.token_dp("other"), None);
}

#[test]
fn svg_with_hit_regions_is_unsupported_for_flat_host() {
    let mut reg = lp::SvgHitRegion::new();
    reg.set_id("A");
    reg.set_kind("node");
    reg.set_width(40.0);
    reg.set_height(20.0);

    let mut svg = lp::SvgElement::new();
    svg.set_type(lp::SvgElementType::Svg);
    svg.set_view_box("0 0 100 50");
    svg.hit_regions_mut().push(reg);

    let mut n = node("n", NodeType::Svg);
    n.set_svg_element(svg);

    let err = resolve(n.clone(), &light()).expect_err("flat host must delegate hit_regions SVGs");
    assert_eq!(err.0, "svg has hit_regions");

    // Headless renderer still resolves and paints the SVG visually.
    let tree = tree_of(n);
    let h = tree.find_by_id("n");
    assert!(resolve_node_paint_headless(&tree, h, &light(), None, false).is_ok());
}
