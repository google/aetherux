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

//! Hierarchy and layout inference: containment tree, XY-cut stacks, padding/gap/alignment,
//! repeats, sizing, deterministic IDs, and ambiguity flags.

use std::collections::BTreeMap;

use crate::content::Content;
use crate::ir::*;
use crate::report::SurfaceRegion;
use crate::util::round_dp;

/// Tolerance (dp) for alignment/equality comparisons.
const EQ_TOL: f32 = 1.5;

#[derive(Debug, Clone, Copy, PartialEq)]
enum ElemKind {
    Surface,
    Divider,
    Text,
    Icon,
    Image,
}

#[derive(Debug, Clone)]
struct Elem {
    kind: ElemKind,
    idx: usize,
    b: [f32; 4],
}

fn right(b: [f32; 4]) -> f32 {
    b[0] + b[2]
}
fn bottom(b: [f32; 4]) -> f32 {
    b[1] + b[3]
}
fn area(b: [f32; 4]) -> f32 {
    b[2].max(0.0) * b[3].max(0.0)
}
fn contains(outer: [f32; 4], inner: [f32; 4], tol: f32) -> bool {
    inner[0] >= outer[0] - tol
        && inner[1] >= outer[1] - tol
        && right(inner) <= right(outer) + tol
        && bottom(inner) <= bottom(outer) + tol
}
fn union(bs: impl Iterator<Item = [f32; 4]>) -> [f32; 4] {
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for b in bs {
        x0 = x0.min(b[0]);
        y0 = y0.min(b[1]);
        x1 = x1.max(right(b));
        y1 = y1.max(bottom(b));
    }
    if x0 > x1 {
        return [0.0; 4];
    }
    [round_dp(x0), round_dp(y0), round_dp(x1 - x0), round_dp(y1 - y0)]
}

/// Snaps to the 4dp grid when within 1dp.
pub fn snap4(v: f32) -> f32 {
    let s = (v / 4.0).round() * 4.0;
    if (s - v).abs() <= 1.0 { s } else { round_dp(v) }
}

fn leaf_node(e: &Elem, surfaces: &[SurfaceRegion], content: &Content) -> Node {
    match e.kind {
        ElemKind::Surface | ElemKind::Divider => {
            let s = &surfaces[e.idx];
            let fill = Fill {
                kind: if s.gradient.is_some() { "linear-gradient" } else { "solid" }.to_string(),
                hex: s.fill_hex.clone(),
                token: None,
                gradient: s.gradient.clone(),
            };
            Node {
                kind: if e.kind == ElemKind::Divider { "divider" } else { "surface" }.to_string(),
                bounds_dp: s.bounds_dp,
                fill: Some(fill),
                radius_dp: (s.estimated_corner_radius_dp >= 1.0).then_some(s.estimated_corner_radius_dp),
                radii_dp: s.radii_dp,
                border: s.border.clone(),
                shadow: s.shadow.clone(),
                ..Default::default()
            }
        }
        ElemKind::Text => {
            let t = &content.text_lines[e.idx];
            Node {
                kind: "text".into(),
                bounds_dp: t.bounds_dp,
                text: Some(TextInfo {
                    style: String::new(),
                    font_size_dp: t.font_size_dp,
                    font_weight: t.font_weight,
                    color_hex: t.color_hex.clone(),
                    color_token: None,
                    line_height_dp: t.line_height_dp,
                    align: "start".into(),
                    block: t.block,
                    glyphs: t.glyph_count,
                    confidence: t.confidence,
                    weight_confidence: t.weight_confidence,
                }),
                ..Default::default()
            }
        }
        ElemKind::Icon => {
            let i = &content.icons[e.idx];
            Node {
                kind: "icon".into(),
                bounds_dp: i.bounds_dp,
                icon: Some(IconInfo { asset: i.asset.clone(), tint_hex: i.tint_hex.clone(), tint_token: None }),
                ..Default::default()
            }
        }
        ElemKind::Image => {
            let m = &content.images[e.idx];
            Node {
                kind: "image".into(),
                bounds_dp: m.bounds_dp,
                radius_dp: (m.radius_dp >= 1.0).then_some(m.radius_dp),
                image: Some(ImageInfo { asset: m.asset.clone(), fit: m.fit.clone() }),
                ..Default::default()
            }
        }
    }
}

enum Cut {
    Leaf(Node),
    Stack(bool, Vec<Cut>), // (vertical, items)
    Overlay(Vec<Node>),
}

fn cut_bounds(c: &Cut) -> [f32; 4] {
    match c {
        Cut::Leaf(n) => n.bounds_dp,
        Cut::Stack(_, items) => union(items.iter().map(cut_bounds)),
        Cut::Overlay(ns) => union(ns.iter().map(|n| n.bounds_dp)),
    }
}

fn split_axis(nodes: &[Node], vertical: bool) -> Vec<Vec<Node>> {
    let mut sorted: Vec<Node> = nodes.to_vec();
    let key = |b: [f32; 4]| if vertical { b[1] } else { b[0] };
    let end = |b: [f32; 4]| if vertical { bottom(b) } else { right(b) };
    sorted.sort_by(|a, b| key(a.bounds_dp).total_cmp(&key(b.bounds_dp)).then_with(|| {
        let k2 = |n: &Node| if vertical { n.bounds_dp[0] } else { n.bounds_dp[1] };
        k2(a).total_cmp(&k2(b))
    }));
    let mut groups: Vec<Vec<Node>> = Vec::new();
    let mut max_end = f32::MIN;
    for n in sorted {
        if groups.is_empty() || key(n.bounds_dp) >= max_end - 0.5 {
            max_end = end(n.bounds_dp);
            groups.push(vec![n]);
        } else {
            max_end = max_end.max(end(n.bounds_dp));
            groups.last_mut().unwrap().push(n);
        }
    }
    groups
}

fn xy_cut(nodes: Vec<Node>, depth: usize) -> Cut {
    if nodes.len() == 1 {
        return Cut::Leaf(nodes.into_iter().next().unwrap());
    }
    if depth > 24 {
        return Cut::Overlay(nodes);
    }
    for vertical in [true, false] {
        let groups = split_axis(&nodes, vertical);
        if groups.len() > 1 {
            return Cut::Stack(vertical, groups.into_iter().map(|g| xy_cut(g, depth + 1)).collect());
        }
    }
    Cut::Overlay(nodes)
}

fn gap_stats(gaps: &[f32]) -> (Option<f32>, Vec<f32>) {
    if gaps.is_empty() {
        return (None, Vec::new());
    }
    let mut s = gaps.to_vec();
    s.sort_by(f32::total_cmp);
    let median = s[(s.len() - 1) / 2];
    let spread = s[s.len() - 1] - s[0];
    let all = if spread > 2.0 { gaps.iter().map(|g| round_dp(*g)).collect() } else { Vec::new() };
    (Some(snap4(median)), all)
}

fn cross_align(items: &[[f32; 4]], content: [f32; 4], vertical: bool) -> String {
    let start = |b: [f32; 4]| -> (f32, f32) { if vertical { (b[0], b[2]) } else { (b[1], b[3]) } };
    let (c0, clen) = start(content);
    let all = |f: &dyn Fn(f32, f32) -> bool| items.iter().all(|b| { let (s, l) = start(*b); f(s, l) });
    if items.len() > 1 && all(&|_, l| (l - clen).abs() <= EQ_TOL) {
        "stretch".into()
    } else if all(&|s, _| (s - c0).abs() <= EQ_TOL) {
        "start".into()
    } else if all(&|s, l| ((c0 + clen) - (s + l)).abs() <= EQ_TOL) {
        "end".into()
    } else if all(&|s, l| ((s + l / 2.0) - (c0 + clen / 2.0)).abs() <= EQ_TOL) {
        "center".into()
    } else {
        "mixed".into()
    }
}

/// Converts a cut into child nodes and the layout of the enclosing container `region`.
fn materialize(cut: Cut, region: [f32; 4]) -> (Layout, Vec<Node>) {
    match cut {
        Cut::Leaf(n) => {
            let b = n.bounds_dp;
            let pad = [b[1] - region[1], right(region) - right(b), bottom(region) - bottom(b), b[0] - region[0]];
            // Glyph boxes are asymmetric inside their line box (caps vs. descenders), so text
            // gets a looser vertical-centering tolerance.
            let tol_y = if n.kind == "text" { 2.5 } else { EQ_TOL };
            let align_x = if (pad[3] - pad[1]).abs() <= EQ_TOL && pad[3] > EQ_TOL {
                "center"
            } else if pad[1] < pad[3] {
                "end"
            } else {
                "start"
            };
            let align_y = if (pad[0] - pad[2]).abs() <= tol_y && pad[0] > EQ_TOL {
                "center"
            } else if pad[2] < pad[0] {
                "end"
            } else {
                "start"
            };
            (
                Layout {
                    axis: "none".into(),
                    padding_dp: pad.map(snap4),
                    align: align_x.into(),
                    justify: align_y.into(),
                    confidence: 0.9,
                    ..Default::default()
                },
                vec![n],
            )
        }
        Cut::Overlay(nodes) => {
            let u = union(nodes.iter().map(|n| n.bounds_dp));
            let pad = [u[1] - region[1], right(region) - right(u), bottom(region) - bottom(u), u[0] - region[0]];
            (
                Layout {
                    axis: "overlay".into(),
                    padding_dp: pad.map(snap4),
                    align: "mixed".into(),
                    justify: "start".into(),
                    confidence: 0.4,
                    ..Default::default()
                },
                nodes,
            )
        }
        Cut::Stack(vertical, items) => {
            let bounds: Vec<[f32; 4]> = items.iter().map(cut_bounds).collect();
            let u = union(bounds.iter().copied());
            let pad = [u[1] - region[1], right(region) - right(u), bottom(region) - bottom(u), u[0] - region[0]];
            let gaps: Vec<f32> = bounds
                .windows(2)
                .map(|w| if vertical { w[1][1] - bottom(w[0]) } else { w[1][0] - right(w[0]) })
                .map(|g| g.max(0.0))
                .collect();
            let (gap, gaps_all) = gap_stats(&gaps);
            let align = cross_align(&bounds, u, vertical);
            // Large free-space gaps become flexible spacers (`space-between` for 2 items).
            let mut spacer_before = Vec::new();
            let mut justify = "start".to_string();
            if gaps.len() >= 1 {
                let max_i = (0..gaps.len()).max_by(|&a, &b| gaps[a].total_cmp(&gaps[b])).unwrap();
                let others: Vec<f32> = gaps.iter().enumerate().filter(|(i, _)| *i != max_i).map(|(_, g)| *g).collect();
                let other_med = if others.is_empty() { 0.0 } else {
                    let mut o = others.clone();
                    o.sort_by(f32::total_cmp);
                    o[o.len() / 2]
                };
                if !vertical && gaps[max_i] >= 16.0 && gaps[max_i] >= 2.0 * other_med + 4.0 {
                    if items.len() == 2 {
                        justify = "space-between".into();
                    } else {
                        spacer_before.push(max_i + 1);
                    }
                }
            }
            let (lead, trail) = if vertical { (pad[0], pad[2]) } else { (pad[3], pad[1]) };
            if justify == "start" && spacer_before.is_empty() && (lead - trail).abs() <= EQ_TOL && lead > 4.0 {
                justify = "center".into();
            }
            let mut children = Vec::new();
            for (item, b) in items.into_iter().zip(bounds.iter()) {
                match item {
                    Cut::Leaf(n) => children.push(n),
                    other => {
                        let (layout, kids) = materialize(other, *b);
                        children.push(Node {
                            kind: "stack".into(),
                            bounds_dp: *b,
                            layout: Some(layout),
                            is_virtual: true,
                            children: kids,
                            ..Default::default()
                        });
                    }
                }
            }
            (
                Layout {
                    axis: if vertical { "vertical" } else { "horizontal" }.into(),
                    padding_dp: pad.map(snap4),
                    gap_dp: gap,
                    gap_token: None,
                    gaps_dp: gaps_all,
                    align,
                    justify,
                    spacer_before,
                    confidence: if gaps.is_empty() { 0.6 } else { 0.85 },
                },
                children,
            )
        }
    }
}

/// Structural signature used for repeat detection (sizes rounded to 2dp).
fn signature(n: &Node) -> String {
    let r2 = |v: f32| ((v / 2.0).round() * 2.0) as i32;
    let mut s = format!("{}:{}x{}", n.kind, if n.kind == "text" { 0 } else { r2(n.bounds_dp[2]) }, r2(n.bounds_dp[3]));
    if let Some(f) = &n.fill {
        s.push_str(&format!(":{}", f.hex));
    }
    if let Some(t) = &n.text {
        s.push_str(&format!(":t{}/{}", t.font_size_dp, t.font_weight));
    }
    if let Some(a) = n.icon.as_ref().and_then(|i| i.asset.as_ref()).or(n.image.as_ref().and_then(|i| i.asset.as_ref())) {
        s.push_str(&format!(":a{a}"));
    }
    s.push('[');
    for c in &n.children {
        s.push_str(&format!(
            "{}@{},{};",
            signature(c),
            r2(c.bounds_dp[0] - n.bounds_dp[0]),
            r2(c.bounds_dp[1] - n.bounds_dp[1])
        ));
    }
    s.push(']');
    s
}

fn count_nodes(n: &Node) -> usize {
    1 + n.children.iter().map(count_nodes).sum::<usize>()
}

/// Collapses runs of structurally identical, evenly pitched siblings into `repeat` nodes.
fn collapse_repeats(n: &mut Node) {
    for c in &mut n.children {
        collapse_repeats(c);
    }
    let Some(layout) = &n.layout else { return };
    let vertical = match layout.axis.as_str() {
        "vertical" => true,
        "horizontal" => false,
        _ => return,
    };
    let kids = std::mem::take(&mut n.children);
    let sigs: Vec<String> = kids.iter().map(signature).collect();
    let mut out: Vec<Node> = Vec::new();
    let mut i = 0;
    let mut kids_iter: Vec<Option<Node>> = kids.into_iter().map(Some).collect();
    while i < kids_iter.len() {
        let mut j = i + 1;
        while j < kids_iter.len() && sigs[j] == sigs[i] {
            j += 1;
        }
        let run = j - i;
        let first = kids_iter[i].as_ref().unwrap();
        let min_count = if count_nodes(first) >= 3 { 2 } else { 3 };
        let pos = |k: usize| {
            let b = kids_iter[k].as_ref().unwrap().bounds_dp;
            if vertical { b[1] } else { b[0] }
        };
        let pitches: Vec<f32> = (i + 1..j).map(|k| pos(k) - pos(k - 1)).collect();
        let even = pitches.iter().all(|p| (p - pitches.first().copied().unwrap_or(0.0)).abs() <= 1.0);
        if run >= min_count && even && first.kind != "text" {
            let items: Vec<Node> = (i..j).map(|k| kids_iter[k].take().unwrap()).collect();
            let item_bounds: Vec<[f32; 4]> = items.iter().map(|it| it.bounds_dp).collect();
            let template = items.into_iter().next().unwrap();
            out.push(Node {
                kind: "repeat".into(),
                bounds_dp: union(item_bounds.iter().copied()),
                repeat: Some(RepeatInfo {
                    count: run,
                    pitch_dp: round_dp(pitches.first().copied().unwrap_or(0.0)),
                    axis: if vertical { "vertical" } else { "horizontal" }.into(),
                    item_bounds_dp: item_bounds,
                }),
                children: vec![template],
                ..Default::default()
            });
            i = j;
        } else {
            out.push(kids_iter[i].take().unwrap());
            i += 1;
        }
    }
    let collapsed = out.len() != sigs.len();
    n.children = out;
    if collapsed {
        // Gaps between a repeat and its siblings replace the (smaller) intra-repeat pitch gaps.
        let bounds: Vec<[f32; 4]> = n.children.iter().map(|c| c.bounds_dp).collect();
        let gaps: Vec<f32> = bounds
            .windows(2)
            .map(|w| if vertical { w[1][1] - bottom(w[0]) } else { w[1][0] - right(w[0]) })
            .map(|g| g.max(0.0))
            .collect();
        let (gap, gaps_all) = gap_stats(&gaps);
        if let Some(l) = n.layout.as_mut() {
            l.gap_dp = gap;
            l.gaps_dp = gaps_all;
            l.spacer_before.clear();
        }
    }
}

/// Marks children that span their container's content box as `fill`.
fn assign_sizing(n: &mut Node) {
    if let Some(layout) = n.layout.clone() {
        let p = layout.padding_dp;
        let content_w = n.bounds_dp[2] - p[1] - p[3];
        let content_h = n.bounds_dp[3] - p[0] - p[2];
        let parent_w = n.bounds_dp[2];
        for c in &mut n.children {
            let w_fill = !n.is_virtual
                && (c.bounds_dp[2] - content_w).abs() <= EQ_TOL
                && layout.axis != "horizontal"
                && c.bounds_dp[2] >= parent_w * 0.5
                && c.kind != "icon"
                && c.kind != "text";
            let h_fill = !n.is_virtual
                && (c.bounds_dp[3] - content_h).abs() <= EQ_TOL
                && layout.axis == "horizontal"
                && layout.children_hint_fill();
            c.sizing = Some(Sizing {
                width: if w_fill { "fill" } else { "fixed" }.into(),
                height: if h_fill { "fill" } else { "fixed" }.into(),
            });
            if let (Some(t), "none" | "vertical") = (c.text.as_mut(), layout.axis.as_str()) {
                t.align = match layout.align.as_str() {
                    "center" => "center",
                    "end" => "end",
                    _ => "start",
                }
                .into();
            }
        }
    }
    for c in &mut n.children {
        assign_sizing(c);
    }
}

trait LayoutHint {
    fn children_hint_fill(&self) -> bool;
}
impl LayoutHint for Layout {
    fn children_hint_fill(&self) -> bool {
        self.align == "stretch"
    }
}

/// Assigns deterministic reading-order IDs by kind prefix.
fn assign_ids(root: &mut Node) {
    let mut counters: BTreeMap<&'static str, usize> = BTreeMap::new();
    root.walk_mut(&mut |n| {
        let prefix: &'static str = match n.kind.as_str() {
            "frame" => "F",
            "surface" => "S",
            "stack" => "G",
            "text" => "T",
            "icon" => "I",
            "image" => "M",
            "divider" => "D",
            "repeat" => "R",
            _ => "N",
        };
        let c = counters.entry(prefix).or_insert(0);
        n.id = if prefix == "F" { "F0".to_string() } else {
            *c += 1;
            format!("{prefix}{c}")
        };
    });
}

/// Builds the layout tree for one frame.
pub fn build_tree(
    frame_bounds: [f32; 4],
    canvas_hex: &str,
    surfaces: &[SurfaceRegion],
    content: &Content,
) -> Node {
    let mut elems: Vec<Elem> = Vec::new();
    for (i, s) in surfaces.iter().enumerate() {
        let kind = if s.kind == "divider" { ElemKind::Divider } else { ElemKind::Surface };
        elems.push(Elem { kind, idx: i, b: s.bounds_dp });
    }
    for (i, t) in content.text_lines.iter().enumerate() {
        elems.push(Elem { kind: ElemKind::Text, idx: i, b: t.bounds_dp });
    }
    for (i, ic) in content.icons.iter().enumerate() {
        elems.push(Elem { kind: ElemKind::Icon, idx: i, b: ic.bounds_dp });
    }
    for (i, m) in content.images.iter().enumerate() {
        elems.push(Elem { kind: ElemKind::Image, idx: i, b: m.bounds_dp });
    }
    let is_container = |e: &Elem| matches!(e.kind, ElemKind::Surface | ElemKind::Image);
    // Parent = smallest strictly larger container that contains the element.
    let parents: Vec<Option<usize>> = (0..elems.len())
        .map(|i| {
            let e = &elems[i];
            (0..elems.len())
                .filter(|&j| j != i && is_container(&elems[j]))
                .filter(|&j| area(elems[j].b) > area(e.b) + 0.01 && contains(elems[j].b, e.b, 1.0))
                .min_by(|&a, &b| area(elems[a].b).total_cmp(&area(elems[b].b)).then_with(|| a.cmp(&b)))
        })
        .collect();

    fn build(
        parent: Option<usize>,
        region: [f32; 4],
        elems: &[Elem],
        parents: &[Option<usize>],
        surfaces: &[SurfaceRegion],
        content: &Content,
    ) -> (Option<Layout>, Vec<Node>) {
        let kids: Vec<Node> = (0..elems.len())
            .filter(|&i| parents[i] == parent)
            .map(|i| {
                let mut n = leaf_node(&elems[i], surfaces, content);
                if matches!(elems[i].kind, ElemKind::Surface | ElemKind::Image) {
                    let (layout, children) = build(Some(i), elems[i].b, elems, parents, surfaces, content);
                    n.layout = layout;
                    n.children = children;
                }
                n
            })
            .collect();
        if kids.is_empty() {
            return (None, Vec::new());
        }
        let (layout, children) = materialize(xy_cut(kids, 0), region);
        (Some(layout), children)
    }

    let (layout, children) = build(None, frame_bounds, &elems, &parents, surfaces, content);
    let mut root = Node {
        kind: "frame".into(),
        bounds_dp: frame_bounds,
        fill: Some(Fill { kind: "solid".into(), hex: canvas_hex.to_string(), ..Default::default() }),
        layout,
        children,
        ..Default::default()
    };
    collapse_repeats(&mut root);
    assign_sizing(&mut root);
    assign_ids(&mut root);
    root
}

/// Flags inferences the tool cannot settle on its own.
pub fn find_ambiguities(root: &Node) -> Vec<Ambiguity> {
    let mut out: Vec<(Vec<String>, String)> = Vec::new();
    root.walk(&mut |n, _| {
        if let Some(l) = &n.layout {
            if l.axis == "overlay" {
                out.push((
                    n.children.iter().map(|c| c.id.clone()).collect(),
                    format!("children of {} overlap; use a ZStack / absolute positioning or verify grouping", n.id),
                ));
            }
        }
        if n.kind == "surface" && n.children.len() == 1 && n.children[0].kind == "text" {
            let h = n.bounds_dp[3];
            let r = n.radius_dp.unwrap_or(0.0);
            let centered = n.layout.as_ref().is_some_and(|l| l.align == "center");
            if h <= 56.0 && (r >= h * 0.3 || centered) {
                out.push((vec![n.id.clone()], format!("{} looks like a button or chip (rounded surface with one text label)", n.id)));
            }
        }
        if let Some(t) = &n.text {
            if t.confidence < 0.5 {
                out.push((vec![n.id.clone()], format!("{} is a single glyph: verify it is text and not a small icon", n.id)));
            }
        }
    });
    out.into_iter()
        .enumerate()
        .map(|(i, (ids, note))| Ambiguity { id: format!("A{}", i + 1), ids, note })
        .collect()
}
