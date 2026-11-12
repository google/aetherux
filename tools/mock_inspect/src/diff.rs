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

//! Element-level diffs between the primary frame and interaction-state or responsive frames.

use crate::ir::*;
use crate::util::{max_channel_delta_rgb, parse_hex_rgb, round_dp};

/// A flattened visible element (repeats expanded to every item).
#[derive(Debug, Clone)]
pub struct FlatElem {
    pub id: String,
    pub kind: String,
    pub bounds: [f32; 4],
    /// Fill hex (surfaces/dividers), text color, icon asset/tint, or image asset.
    pub prop: Option<String>,
    /// Font size of text elements.
    pub font_size_dp: Option<f32>,
}

fn node_prop(n: &Node) -> Option<String> {
    match n.kind.as_str() {
        "surface" | "divider" => n.fill.as_ref().map(|f| f.hex.clone()),
        "text" => n.text.as_ref().map(|t| t.color_hex.clone()),
        "icon" => n.icon.as_ref().and_then(|i| i.asset.clone().or_else(|| i.tint_hex.clone())),
        "image" => n.image.as_ref().and_then(|i| i.asset.clone()),
        _ => None,
    }
}

/// Flattens visible elements, expanding `repeat` templates to every item.
pub fn flatten(root: &Node) -> Vec<FlatElem> {
    fn go(n: &Node, dx: f32, dy: f32, suffix: &str, out: &mut Vec<FlatElem>) {
        if n.kind == "repeat" {
            if let (Some(r), Some(t)) = (&n.repeat, n.children.first()) {
                for (k, ib) in r.item_bounds_dp.iter().enumerate() {
                    let (ox, oy) = (ib[0] - t.bounds_dp[0], ib[1] - t.bounds_dp[1]);
                    let sfx = if k == 0 { suffix.to_string() } else { format!("{suffix}@{}", k + 1) };
                    go(t, dx + ox, dy + oy, &sfx, out);
                }
            }
            return;
        }
        if matches!(n.kind.as_str(), "surface" | "divider" | "text" | "icon" | "image") {
            let b = n.bounds_dp;
            out.push(FlatElem {
                id: format!("{}{suffix}", n.id),
                kind: n.kind.clone(),
                bounds: [round_dp(b[0] + dx), round_dp(b[1] + dy), b[2], b[3]],
                prop: node_prop(n),
                font_size_dp: n.text.as_ref().map(|t| t.font_size_dp),
            });
        }
        for c in &n.children {
            go(c, dx, dy, suffix, out);
        }
    }
    let mut out = Vec::new();
    go(root, 0.0, 0.0, "", &mut out);
    out
}

fn iou(a: [f32; 4], b: [f32; 4]) -> f32 {
    let ix = (a[0] + a[2]).min(b[0] + b[2]) - a[0].max(b[0]);
    let iy = (a[1] + a[3]).min(b[1] + b[3]) - a[1].max(b[1]);
    if ix <= 0.0 || iy <= 0.0 {
        return 0.0;
    }
    let inter = ix * iy;
    inter / (a[2] * a[3] + b[2] * b[3] - inter).max(1e-3)
}

fn props_differ(a: &Option<String>, b: &Option<String>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => match (parse_hex_rgb(x), parse_hex_rgb(y)) {
            (Some(p), Some(q)) => max_channel_delta_rgb(p, q) > 16,
            _ => x != y,
        },
        (None, None) => false,
        _ => true,
    }
}

/// Matched `(primary id, other-frame bounds)` pairs plus element-level changes.
pub fn element_changes(primary: &[FlatElem], other: &[FlatElem]) -> (Vec<(String, [f32; 4])>, Vec<ElementChange>) {
    let mut used = vec![false; other.len()];
    let mut matched = Vec::new();
    let mut changes = Vec::new();
    for p in primary {
        let best = other
            .iter()
            .enumerate()
            .filter(|(j, o)| !used[*j] && o.kind == p.kind)
            .map(|(j, o)| (j, iou(p.bounds, o.bounds)))
            .max_by(|a, b| a.1.total_cmp(&b.1).then_with(|| b.0.cmp(&a.0)));
        let near = |o: &FlatElem| {
            let (pc, oc) = ((p.bounds[0] + p.bounds[2] / 2.0, p.bounds[1] + p.bounds[3] / 2.0), (o.bounds[0] + o.bounds[2] / 2.0, o.bounds[1] + o.bounds[3] / 2.0));
            ((pc.0 - oc.0).powi(2) + (pc.1 - oc.1).powi(2)).sqrt() <= 4.0
        };
        // Text whose copy changed (e.g. a counter) keeps its row: match on strong vertical
        // overlap plus any horizontal overlap.
        let same_row = |o: &FlatElem| {
            let oy = (p.bounds[1] + p.bounds[3]).min(o.bounds[1] + o.bounds[3]) - p.bounds[1].max(o.bounds[1]);
            let ox = (p.bounds[0] + p.bounds[2]).min(o.bounds[0] + o.bounds[2]) - p.bounds[0].max(o.bounds[0]);
            p.kind == "text" && oy >= 0.7 * p.bounds[3].min(o.bounds[3]) && ox > 0.0
        };
        let j = match best {
            Some((j, v)) if v >= 0.5 || near(&other[j]) || same_row(&other[j]) => Some(j),
            _ => None,
        };
        let Some(j) = j else {
            changes.push(ElementChange { id: Some(p.id.clone()), kind: p.kind.clone(), change: "disappeared".into(), from: p.prop.clone(), to: None, bounds_dp: p.bounds });
            continue;
        };
        used[j] = true;
        let o = &other[j];
        matched.push((p.id.clone(), o.bounds));
        if props_differ(&p.prop, &o.prop) {
            let change = match p.kind.as_str() {
                "text" => "color",
                "icon" | "image" => "asset",
                _ => "fill",
            };
            changes.push(ElementChange { id: Some(p.id.clone()), kind: p.kind.clone(), change: change.into(), from: p.prop.clone(), to: o.prop.clone(), bounds_dp: o.bounds });
        }
        let (dx, dy) = (o.bounds[0] - p.bounds[0], o.bounds[1] - p.bounds[1]);
        let (dw, dh) = (o.bounds[2] - p.bounds[2], o.bounds[3] - p.bounds[3]);
        if dw.abs() >= 2.0 || dh.abs() >= 2.0 {
            changes.push(ElementChange {
                id: Some(p.id.clone()),
                kind: p.kind.clone(),
                change: "resized".into(),
                from: Some(format!("{}x{}", p.bounds[2], p.bounds[3])),
                to: Some(format!("{}x{}", o.bounds[2], o.bounds[3])),
                bounds_dp: o.bounds,
            });
        } else if dx.abs() >= 2.0 || dy.abs() >= 2.0 {
            changes.push(ElementChange {
                id: Some(p.id.clone()),
                kind: p.kind.clone(),
                change: "moved".into(),
                from: Some(format!("{},{}", p.bounds[0], p.bounds[1])),
                to: Some(format!("{},{}", o.bounds[0], o.bounds[1])),
                bounds_dp: o.bounds,
            });
        }
    }
    for (j, o) in other.iter().enumerate() {
        if !used[j] {
            changes.push(ElementChange { id: None, kind: o.kind.clone(), change: "appeared".into(), from: None, to: o.prop.clone(), bounds_dp: o.bounds });
        }
    }
    changes.sort_by(|a, b| a.bounds_dp[1].total_cmp(&b.bounds_dp[1]).then_with(|| a.bounds_dp[0].total_cmp(&b.bounds_dp[0])));
    changes.truncate(24);
    (matched, changes)
}

/// Top-level content of a frame: the root's children, looking through one virtual stack.
fn top_level(root: &Node) -> Vec<&Node> {
    if root.children.len() == 1 && root.children[0].is_virtual {
        return root.children[0].children.iter().collect();
    }
    root.children.iter().collect()
}

/// Compares a responsive variant frame with the primary frame.
pub fn responsive_report(name: &str, file: &str, primary: &Node, other: &Node) -> ResponsiveFrame {
    let axis = |n: &Node| n.layout.as_ref().map(|l| l.axis.clone()).unwrap_or_else(|| "none".into());
    let (pw, ow) = (primary.bounds_dp[2].max(1.0), other.bounds_dp[2].max(1.0));
    let mut notes = Vec::new();
    let (pa, oa) = (axis(primary), axis(other));
    let p_top = top_level(primary);
    let o_top = top_level(other);
    let eff_axis = |root: &Node, top: &[&Node]| {
        if root.children.len() == 1 && root.children[0].is_virtual {
            axis(&root.children[0])
        } else if top.is_empty() {
            "none".to_string()
        } else {
            axis(root)
        }
    };
    let (pe, oe) = (eff_axis(primary, &p_top), eff_axis(other, &o_top));
    if pe != oe {
        notes.push(format!("top-level stack is `{pe}` at {pw}dp but `{oe}` at {ow}dp (breakpoint between them)"));
    } else if pa != oa {
        notes.push(format!("root layout is `{pa}` at {pw}dp but `{oa}` at {ow}dp"));
    }
    if p_top.len() != o_top.len() {
        notes.push(format!("{} top-level elements at {pw}dp vs {} at {ow}dp", p_top.len(), o_top.len()));
    }
    let mut elements = Vec::new();
    for (p, o) in p_top.iter().zip(o_top.iter()) {
        if p.kind != o.kind {
            continue;
        }
        let (w1, w2) = (p.bounds_dp[2], o.bounds_dp[2]);
        let width = if (w1 - w2).abs() <= 1.5 {
            "fixed"
        } else if (w1 / pw - w2 / ow).abs() <= 0.03 {
            "fill"
        } else {
            "changed"
        };
        elements.push(ResponsiveElement { id: p.id.clone(), width: width.into(), widths_dp: vec![w1, w2] });
    }
    ResponsiveFrame {
        name: name.to_string(),
        file: file.to_string(),
        width_dp: other.bounds_dp[2],
        height_dp: other.bounds_dp[3],
        root_axis: oe,
        notes,
        elements,
    }
}
