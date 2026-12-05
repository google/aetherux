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

//! Converts a retained [`D3Scene`] into a flat [`chart_live_scene::ChartScene`] (supporting
//! `CL2D` for standalone Compose/SwiftUI canvases and `AE2D` for Aether native views).

use std::collections::HashMap;

use chart_live_scene::{parse_path, ChartScene, Hit, Item, Segment, Stroke};

use crate::scene::{D3Scene, D3SceneNode};

#[derive(Clone, Copy)]
struct Mat2D([f64; 6]);

impl Mat2D {
    const IDENTITY: Self = Self([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    fn is_identity(self) -> bool {
        let [a, b, c, d, tx, ty] = self.0;
        (a - 1.0).abs() < 1e-6
            && b.abs() < 1e-6
            && c.abs() < 1e-6
            && (d - 1.0).abs() < 1e-6
            && tx.abs() < 1e-6
            && ty.abs() < 1e-6
    }

    fn is_axis_aligned_positive(self) -> bool {
        let [a, b, c, d, _, _] = self.0;
        b.abs() < 1e-6 && c.abs() < 1e-6 && a > 0.0 && d > 0.0
    }

    fn mul(self, rhs: Self) -> Self {
        let [a1, b1, c1, d1, x1, y1] = self.0;
        let [a2, b2, c2, d2, x2, y2] = rhs.0;
        Self([
            a1 * a2 + c1 * b2,
            b1 * a2 + d1 * b2,
            a1 * c2 + c1 * d2,
            b1 * c2 + d1 * d2,
            a1 * x2 + c1 * y2 + x1,
            b1 * x2 + d1 * y2 + y1,
        ])
    }

    fn apply(self, x: f64, y: f64) -> (f64, f64) {
        let [a, b, c, d, tx, ty] = self.0;
        (a * x + c * y + tx, b * x + d * y + ty)
    }

    fn scale_factor(self) -> f64 {
        self.0[0].hypot(self.0[1]).max(1e-6)
    }

    fn rotation_deg(self) -> Option<f64> {
        let deg = self.0[1].atan2(self.0[0]).to_degrees();
        if deg.abs() > 0.1 {
            Some(deg)
        } else {
            None
        }
    }
}

fn parse_svg_transform(raw: &str) -> Mat2D {
    let mut mat = Mat2D::IDENTITY;
    let mut rest = raw.trim();
    while let Some(open) = rest.find('(') {
        let op = rest[..open].trim();
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find(')') else { break };
        let args: Vec<f64> = after_open[..close]
            .split(|ch: char| ch.is_ascii_whitespace() || ch == ',')
            .filter(|s| !s.is_empty())
            .filter_map(|s| s.parse::<f64>().ok())
            .collect();
        rest = after_open[close + 1..].trim();
        let op_name =
            op.rsplit(|ch: char| ch.is_ascii_whitespace() || ch == ',').next().unwrap_or(op);
        match op_name {
            "translate" => {
                let tx = args.first().copied().unwrap_or(0.0);
                let ty = args.get(1).copied().unwrap_or(0.0);
                mat = mat.mul(Mat2D([1.0, 0.0, 0.0, 1.0, tx, ty]));
            }
            "scale" => {
                let sx = args.first().copied().unwrap_or(1.0);
                let sy = args.get(1).copied().unwrap_or(sx);
                mat = mat.mul(Mat2D([sx, 0.0, 0.0, sy, 0.0, 0.0]));
            }
            "rotate" => {
                let rad = args.first().copied().unwrap_or(0.0).to_radians();
                let (s, c) = rad.sin_cos();
                let cx = args.get(1).copied().unwrap_or(0.0);
                let cy = args.get(2).copied().unwrap_or(0.0);
                if cx != 0.0 || cy != 0.0 {
                    mat = mat
                        .mul(Mat2D([1.0, 0.0, 0.0, 1.0, cx, cy]))
                        .mul(Mat2D([c, s, -s, c, 0.0, 0.0]))
                        .mul(Mat2D([1.0, 0.0, 0.0, 1.0, -cx, -cy]));
                } else {
                    mat = mat.mul(Mat2D([c, s, -s, c, 0.0, 0.0]));
                }
            }
            "matrix" if args.len() >= 6 => {
                mat = mat.mul(Mat2D([args[0], args[1], args[2], args[3], args[4], args[5]]));
            }
            _ => {}
        }
    }
    mat
}

#[derive(Clone)]
struct StyleState {
    fill: String,
    stroke: String,
    stroke_width: f64,
    anchor: String,
    font_size: f64,
    font_weight: String,
    font_family: String,
    default_ink: String,
}

impl StyleState {
    fn root(ink: &str) -> Self {
        Self {
            fill: ink.to_string(),
            stroke: String::new(),
            stroke_width: 1.0,
            anchor: "start".to_string(),
            font_size: 12.0,
            font_weight: "400".to_string(),
            font_family: "sans-serif".to_string(),
            default_ink: ink.to_string(),
        }
    }

    fn resolve_paint(&self, raw: &str, gradients: &HashMap<String, String>) -> String {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
            return String::new();
        }
        if trimmed.eq_ignore_ascii_case("currentcolor") {
            return self.default_ink.clone();
        }
        if let Some(rest) = trimmed.strip_prefix("url(#") {
            if let Some(id) = rest.strip_suffix(')') {
                if let Some(color) = gradients.get(id) {
                    return color.clone();
                }
            }
            return self.default_ink.clone();
        }
        trimmed.to_string()
    }
}

fn collect_gradients(node: &D3SceneNode, out: &mut HashMap<String, String>) {
    let tag = node.tag.as_str();
    if (tag == "linearGradient" || tag == "radialGradient") && !node.id.is_empty() {
        let stops: Vec<String> = node
            .children
            .iter()
            .filter(|c| c.tag == "stop")
            .filter_map(|c| c.attr_str("stop-color"))
            .collect();
        if !stops.is_empty() {
            out.insert(node.id.clone(), stops[stops.len() / 2].clone());
        }
    }
    for ch in &node.children {
        collect_gradients(ch, out);
    }
}

fn fmt_path_coord(v: f64) -> String {
    let r = (v * 1000.0).round() / 1000.0;
    if r == 0.0 {
        "0".to_string()
    } else if r.fract() == 0.0 {
        format!("{}", r as i64)
    } else {
        let s = format!("{r:.3}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn transform_svg_path(d: &str, mat: Mat2D) -> String {
    if mat.is_identity() {
        return d.to_string();
    }
    let segs = parse_path(d);
    let mut out = String::with_capacity(d.len() + 16);
    for seg in segs {
        match seg {
            Segment::MoveTo(x, y) => {
                let (tx, ty) = mat.apply(x, y);
                out.push('M');
                out.push_str(&fmt_path_coord(tx));
                out.push(',');
                out.push_str(&fmt_path_coord(ty));
            }
            Segment::LineTo(x, y) => {
                let (tx, ty) = mat.apply(x, y);
                out.push('L');
                out.push_str(&fmt_path_coord(tx));
                out.push(',');
                out.push_str(&fmt_path_coord(ty));
            }
            Segment::QuadTo(cx, cy, x, y) => {
                let (tcx, tcy) = mat.apply(cx, cy);
                let (tx, ty) = mat.apply(x, y);
                out.push('Q');
                out.push_str(&fmt_path_coord(tcx));
                out.push(',');
                out.push_str(&fmt_path_coord(tcy));
                out.push(',');
                out.push_str(&fmt_path_coord(tx));
                out.push(',');
                out.push_str(&fmt_path_coord(ty));
            }
            Segment::CubicTo(c1x, c1y, c2x, c2y, x, y) => {
                let (tc1x, tc1y) = mat.apply(c1x, c1y);
                let (tc2x, tc2y) = mat.apply(c2x, c2y);
                let (tx, ty) = mat.apply(x, y);
                out.push('C');
                out.push_str(&fmt_path_coord(tc1x));
                out.push(',');
                out.push_str(&fmt_path_coord(tc1y));
                out.push(',');
                out.push_str(&fmt_path_coord(tc2x));
                out.push(',');
                out.push_str(&fmt_path_coord(tc2y));
                out.push(',');
                out.push_str(&fmt_path_coord(tx));
                out.push(',');
                out.push_str(&fmt_path_coord(ty));
            }
            Segment::Close => out.push('Z'),
        }
    }
    out
}

fn points_attr_to_path(points: &str, close: bool) -> String {
    let nums: Vec<f64> = points
        .split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<f64>().ok())
        .collect();
    if nums.len() < 4 {
        return String::new();
    }
    let mut d = format!("M{},{}", fmt_path_coord(nums[0]), fmt_path_coord(nums[1]));
    for pair in nums[2..].chunks_exact(2) {
        d.push('L');
        d.push_str(&fmt_path_coord(pair[0]));
        d.push(',');
        d.push_str(&fmt_path_coord(pair[1]));
    }
    if close {
        d.push('Z');
    }
    d
}

fn emit_node(
    node: &D3SceneNode,
    parent_mat: Mat2D,
    inherited: &StyleState,
    gradients: &HashMap<String, String>,
    items: &mut Vec<Item>,
) {
    let tag = node.tag.as_str();
    if matches!(tag, "defs" | "clipPath" | "linearGradient" | "radialGradient" | "stop" | "title") {
        return;
    }

    let local_mat =
        node.attr_str("transform").map(|s| parse_svg_transform(&s)).unwrap_or(Mat2D::IDENTITY);
    let world_mat = parent_mat.mul(local_mat);

    let mut style = inherited.clone();
    // CSS `color` sets what `currentColor` means for this subtree (`axis.attr("color", ...)`).
    if let Some(c) = node.attr_str("color") {
        let resolved = style.resolve_paint(&c, gradients);
        if !resolved.is_empty() {
            if style.fill == style.default_ink {
                style.fill = resolved.clone();
            }
            style.default_ink = resolved;
        }
    }
    if let Some(f) = node.attr_str("fill") {
        style.fill = style.resolve_paint(&f, gradients);
    }
    if let Some(s) = node.attr_str("stroke") {
        style.stroke = style.resolve_paint(&s, gradients);
    }
    if let Some(sw) = node.attr_f64("stroke-width") {
        style.stroke_width = sw;
    }
    if let Some(ta) = node.attr_str("text-anchor") {
        style.anchor = ta;
    }
    if let Some(fs) = node.attr_f64("font-size") {
        if fs > 0.0 {
            style.font_size = fs;
        }
    }
    if let Some(fw) = node.attr_str("font-weight") {
        style.font_weight = fw;
    }
    if let Some(ff) = node.attr_str("font-family") {
        style.font_family = ff;
    }

    let scale = world_mat.scale_factor();
    let stroke_opt = if !style.stroke.is_empty() && style.stroke_width > 0.0 {
        Some(Stroke { color: style.stroke.clone(), width: style.stroke_width * scale })
    } else {
        None
    };
    let dash = node.attr_str("stroke-dasharray");
    let round_cap = node.attr_str("stroke-linecap").as_deref() == Some("round");
    let round_join = node.attr_str("stroke-linejoin").as_deref() == Some("round");

    match tag {
        "rect" => {
            let x = node.attr_f64("x").unwrap_or(0.0);
            let y = node.attr_f64("y").unwrap_or(0.0);
            let w = node.attr_f64("width").unwrap_or(0.0);
            let h = node.attr_f64("height").unwrap_or(0.0);
            let rx = node.attr_f64("rx").or_else(|| node.attr_f64("ry")).unwrap_or(0.0);
            if w > 0.0 && h > 0.0 {
                if world_mat.is_axis_aligned_positive() {
                    let (wx, wy) = world_mat.apply(x, y);
                    items.push(Item::Rect {
                        id: node.id.clone(),
                        x: wx,
                        y: wy,
                        width: w * world_mat.0[0],
                        height: h * world_mat.0[3],
                        rx: rx * scale,
                        fill: style.fill.clone(),
                        stroke: style.stroke.clone(),
                        stroke_width: if style.stroke.is_empty() {
                            0.0
                        } else {
                            style.stroke_width * scale
                        },
                    });
                } else {
                    let local_d = format!(
                        "M{},{}L{},{}L{},{}L{},{}Z",
                        fmt_path_coord(x),
                        fmt_path_coord(y),
                        fmt_path_coord(x + w),
                        fmt_path_coord(y),
                        fmt_path_coord(x + w),
                        fmt_path_coord(y + h),
                        fmt_path_coord(x),
                        fmt_path_coord(y + h)
                    );
                    items.push(Item::Path {
                        id: node.id.clone(),
                        d: transform_svg_path(&local_d, world_mat),
                        fill: style.fill.clone(),
                        stroke: stroke_opt,
                        dash,
                        round_linecap: round_cap,
                        round_linejoin: round_join,
                    });
                }
            }
        }
        "circle" => {
            let cx = node.attr_f64("cx").unwrap_or(0.0);
            let cy = node.attr_f64("cy").unwrap_or(0.0);
            let r = node.attr_f64("r").unwrap_or(0.0);
            if r > 0.0 {
                let (wcx, wcy) = world_mat.apply(cx, cy);
                items.push(Item::Circle {
                    id: node.id.clone(),
                    cx: wcx,
                    cy: wcy,
                    r: r * scale,
                    fill: style.fill.clone(),
                    stroke: stroke_opt,
                });
            }
        }
        "ellipse" => {
            let cx = node.attr_f64("cx").unwrap_or(0.0);
            let cy = node.attr_f64("cy").unwrap_or(0.0);
            let rx = node.attr_f64("rx").unwrap_or(0.0);
            let ry = node.attr_f64("ry").unwrap_or(0.0);
            if rx > 0.0 && ry > 0.0 {
                let d = format!(
                    "M{},{}A{},{},0,1,0,{},{}A{},{},0,1,0,{},{}Z",
                    fmt_path_coord(cx - rx),
                    fmt_path_coord(cy),
                    fmt_path_coord(rx),
                    fmt_path_coord(ry),
                    fmt_path_coord(cx + rx),
                    fmt_path_coord(cy),
                    fmt_path_coord(rx),
                    fmt_path_coord(ry),
                    fmt_path_coord(cx - rx),
                    fmt_path_coord(cy),
                );
                items.push(Item::Path {
                    id: node.id.clone(),
                    d: transform_svg_path(&d, world_mat),
                    fill: style.fill.clone(),
                    stroke: stroke_opt,
                    dash,
                    round_linecap: round_cap,
                    round_linejoin: round_join,
                });
            }
        }
        "line" => {
            if let Some(stroke) = stroke_opt {
                let (x1, y1) = world_mat
                    .apply(node.attr_f64("x1").unwrap_or(0.0), node.attr_f64("y1").unwrap_or(0.0));
                let (x2, y2) = world_mat
                    .apply(node.attr_f64("x2").unwrap_or(0.0), node.attr_f64("y2").unwrap_or(0.0));
                items.push(Item::Line { id: node.id.clone(), x1, y1, x2, y2, stroke, dash });
            }
        }
        "polygon" | "polyline" => {
            if let Some(pts) = node.attr_str("points") {
                let d = points_attr_to_path(&pts, tag == "polygon");
                if !d.is_empty() {
                    items.push(Item::Path {
                        id: node.id.clone(),
                        d: transform_svg_path(&d, world_mat),
                        fill: if tag == "polyline" && node.attr_str("fill").is_none() {
                            "none".to_string()
                        } else if style.fill.is_empty() {
                            "none".to_string()
                        } else {
                            style.fill.clone()
                        },
                        stroke: stroke_opt,
                        dash,
                        round_linecap: round_cap,
                        round_linejoin: round_join,
                    });
                }
            }
        }
        "path" => {
            if let Some(d) = node.attr_str("d") {
                if !d.is_empty() {
                    items.push(Item::Path {
                        id: node.id.clone(),
                        d: transform_svg_path(&d, world_mat),
                        fill: if style.fill.is_empty() {
                            "none".into()
                        } else {
                            style.fill.clone()
                        },
                        stroke: stroke_opt,
                        dash,
                        round_linecap: round_cap,
                        round_linejoin: round_join,
                    });
                }
            }
        }
        "text" | "tspan" => {
            let mut content = node.text.clone().unwrap_or_default();
            if content.is_empty() && tag == "text" {
                for ch in &node.children {
                    if ch.tag == "tspan" {
                        if let Some(ref t) = ch.text {
                            if !content.is_empty() {
                                content.push(' ');
                            }
                            content.push_str(t);
                        }
                    }
                }
            }
            if !content.is_empty() {
                let lx = node.attr_f64("x").unwrap_or(0.0);
                let ly = node.attr_f64("y").unwrap_or(0.0);
                let (wx, wy) = world_mat.apply(lx, ly);
                let fs_px = style.font_size * scale;
                let dom_base = node.attr_str("dominant-baseline").unwrap_or_default();
                let y_middle = if matches!(dom_base.as_str(), "middle" | "central") {
                    wy
                } else {
                    wy - 0.32 * fs_px
                };
                items.push(Item::Text {
                    id: node.id.clone(),
                    x: wx,
                    y: y_middle,
                    text: content,
                    anchor: style.anchor.clone(),
                    fill: if style.fill.is_empty() {
                        style.default_ink.clone()
                    } else {
                        style.fill.clone()
                    },
                    font_size: fmt_path_coord(fs_px),
                    font_weight: style.font_weight.clone(),
                    font_family: style.font_family.clone(),
                    italic: node.attr_str("font-style").as_deref() == Some("italic"),
                    underline: false,
                    rotate_deg: world_mat.rotation_deg(),
                });
            }
            // Skip recursing into `<tspan>` children already merged above.
            return;
        }
        _ => {}
    }

    for ch in &node.children {
        emit_node(ch, world_mat, &style, gradients, items);
    }
}

/// Converts a [`D3Scene`] into a renderer-independent [`ChartScene`].
/// `currentColor` and default text under the light theme.
const LIGHT_INK: &str = "#0f172a";
/// `currentColor` and default text under the dark theme.
const DARK_INK: &str = "#e2e8f0";
/// `currentColor` under `auto` / `css-vars`: the `--chart-text` token, so native canvases can
/// re-theme it without re-running the script.
const TOKEN_INK: &str = "var(--chart-text, #0f172a)";

/// Like [`d3_scene_to_chart_scene`] for a request's `theme` string: `dark`, `light`, or
/// `auto` / `css-vars` (default ink kept as the `--chart-text` token).
pub fn d3_scene_to_chart_scene_for_theme(scene: &D3Scene, theme: &str) -> ChartScene {
    let t = theme.trim();
    if t.eq_ignore_ascii_case("auto") || t.eq_ignore_ascii_case("css-vars") {
        convert_with_ink(scene, TOKEN_INK)
    } else {
        d3_scene_to_chart_scene(scene, t.eq_ignore_ascii_case("dark"))
    }
}

pub fn d3_scene_to_chart_scene(scene: &D3Scene, dark_theme: bool) -> ChartScene {
    convert_with_ink(scene, if dark_theme { DARK_INK } else { LIGHT_INK })
}

fn convert_with_ink(scene: &D3Scene, ink: &str) -> ChartScene {
    let mut gradients = HashMap::new();
    collect_gradients(&scene.tree, &mut gradients);

    let mut items = Vec::new();
    let root_style = StyleState::root(ink);
    emit_node(&scene.tree, Mat2D::IDENTITY, &root_style, &gradients, &mut items);

    let hits = scene
        .picks
        .iter()
        .map(|p| Hit {
            kind: p.kind.clone(),
            id: p.id.clone(),
            label: p.label.clone(),
            x: p.x,
            y: p.y,
            width: p.width,
            height: p.height,
            callback: None,
            tooltip: p.tooltip.clone(),
            polygon: p.polygon.clone(),
            stroke_slop: p.stroke_slop,
            from: p.from.clone(),
            to: p.to.clone(),
        })
        .collect();

    ChartScene {
        id: scene.scene_id.clone(),
        view_box: scene.view_box.clone(),
        preserve_aspect_ratio: "xMidYMid meet".to_string(),
        width: scene.width,
        height: scene.height,
        items,
        hits,
    }
}
