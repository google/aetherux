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

//! What a screen draws, as data: the rendered primitives of a flat scene.
//!
//! Two screens that draw the same primitives look the same, however their trees are built, so
//! the cross-dialect parity tests (`compilers/tests/ui_parity.py`) compare these instead of the
//! raw `UIScreen`s: a SwiftUI `VStack(spacing: 8)` and a JSX `<div class="stack">` whose class
//! sets `gap: 8px` are the same column of text.
//!
//! Geometry is in dp, in the scene's coordinates (translations applied). Colors are ARGB.

use super::*;
use aether_client_core_shared::flat_ops::OP_DRAW_ICON_SLOT;
use serde_json::{json, Value};

/// Rounds to a tenth of a dp, so float noise does not reach the JSON.
fn r1(v: f32) -> f64 {
    ((v as f64) * 10.0).round() / 10.0
}

fn rect_json(r: [f32; 4], density: f32) -> Value {
    json!([r1(r[0] / density), r1(r[1] / density), r1(r[2] / density), r1(r[3] / density)])
}

fn radii_json(r: [f32; 4], density: f32) -> Value {
    json!([r1(r[0] / density), r1(r[1] / density), r1(r[2] / density), r1(r[3] / density)])
}

fn argb_hex(argb: u32) -> String {
    format!("#{argb:08X}")
}

/// The text a node shows: its own `text_value`, else its descendants' in order. The runs of a
/// text node (`Text("a") + Text("b")`, a paragraph with inline `<code>`) are one string; separate
/// blocks are joined by a space.
fn subtree_text(node: UINodeView<'_>, out: &mut String) {
    let own = node.text_value().to_str().unwrap_or("");
    if !own.trim().is_empty() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(own.trim());
        return;
    }
    if node.r#type() == NodeType::Text {
        fn raw_runs(n: UINodeView<'_>, out: &mut String) {
            let own = n.text_value().to_str().unwrap_or("");
            if !own.is_empty() {
                out.push_str(own);
                return;
            }
            for c in n.children() {
                raw_runs(c, out);
            }
        }
        let mut runs = String::new();
        for child in node.children() {
            raw_runs(child, &mut runs);
        }
        let runs = runs.trim();
        if !runs.is_empty() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(runs);
        }
        return;
    }
    for child in node.children() {
        subtree_text(child, out);
    }
}

fn node_text(tree: Option<&UpbNodeTree>, handle: NodeHandle) -> String {
    let mut s = String::new();
    if let Some(node) = tree.and_then(|t| t.node(handle)) {
        subtree_text(node, &mut s);
        if s.is_empty() {
            s = node.a11y_label().to_str().unwrap_or("").trim().to_string();
        }
    }
    s
}

fn node_id(tree: Option<&UpbNodeTree>, handle: NodeHandle) -> String {
    tree.and_then(|t| t.node(handle))
        .map(|n| n.id().to_str().unwrap_or("").to_string())
        .unwrap_or_default()
}

/// One text node's glyph runs, merged.
struct TextAcc {
    handle: NodeHandle,
    bounds: [f32; 4],
    baselines: Vec<i32>,
    size_px: f32,
    fg: u32,
    font: i32,
    decoration: i32,
}

impl RenderSession {
    /// The rendered primitives of the current viewport state (see the module docs).
    pub fn scene_primitives(&self) -> Result<Value, String> {
        let scene = self.render_scene()?;
        let tree = self.viewport.current_render_tree();
        Ok(scene_primitives_json(&scene, tree.as_deref(), self.options.density.max(0.1)))
    }
}

/// [`RenderSession::scene_primitives`] for a built scene and the tree it was built from.
pub fn scene_primitives_json(
    scene: &FlatSceneSnapshot,
    tree: Option<&UpbNodeTree>,
    density: f32,
) -> Value {
    let fl = |w: i32| f32::from_bits(w as u32);
    let rect4 = |p: &[i32]| [fl(p[0]), fl(p[1]), fl(p[2]), fl(p[3])];

    // Glyph run index -> the text node that owns it.
    let mut run_owner: HashMap<u32, NodeHandle> = HashMap::new();
    if let Some(meta) = scene.paint_meta.as_ref() {
        for slot in &meta.nodes {
            for run in slot.glyph_runs.clone() {
                run_owner.insert(run, slot.handle);
            }
        }
    }

    let mut boxes = Vec::new();
    let mut images = Vec::new();
    let mut icons = Vec::new();
    let mut svgs = Vec::new();
    let mut texts: Vec<TextAcc> = Vec::new();
    let mut translate = vec![(0.0f32, 0.0f32)];
    let mut alpha = vec![1.0f32];
    let off = |t: &[(f32, f32)], r: [f32; 4]| {
        let (tx, ty) = t.last().copied().unwrap_or((0.0, 0.0));
        [r[0] + tx, r[1] + ty, r[2] + tx, r[3] + ty]
    };

    let decoded = decode_ops(&scene.paint_ops).unwrap_or_default();
    for (op, p) in decoded {
        let a = alpha.last().copied().unwrap_or(1.0);
        match op {
            OP_DRAW_RECT if p.len() >= 5 => boxes.push(json!({
                "kind": "fill",
                "rect": rect_json(off(&translate, rect4(&p[..4])), density),
                "radii": [0.0, 0.0, 0.0, 0.0],
                "argb": argb_hex(p[4] as u32),
                "alpha": r1(a),
            })),
            OP_DRAW_RRECT if p.len() >= 9 => boxes.push(json!({
                "kind": "fill",
                "rect": rect_json(off(&translate, rect4(&p[..4])), density),
                "radii": radii_json(rect4(&p[4..8]), density),
                "argb": argb_hex(p[8] as u32),
                "alpha": r1(a),
            })),
            OP_DRAW_BORDER if p.len() >= 11 => boxes.push(json!({
                "kind": "border",
                "rect": rect_json(off(&translate, rect4(&p[..4])), density),
                "radii": radii_json(rect4(&p[4..8]), density),
                "stroke": r1(fl(p[8]) / density),
                "argb": argb_hex(p[9] as u32),
                "style": p[10],
                "alpha": r1(a),
            })),
            OP_DRAW_BOX_SHADOW if p.len() >= 13 => boxes.push(json!({
                "kind": "shadow",
                "rect": rect_json(off(&translate, rect4(&p[..4])), density),
                "radii": radii_json(rect4(&p[4..8]), density),
                "shadow": [r1(fl(p[8]) / density), r1(fl(p[9]) / density),
                           r1(fl(p[10]) / density), r1(fl(p[11]) / density)],
                "argb": argb_hex(p[12] as u32),
                "alpha": r1(a),
            })),
            OP_DRAW_GRADIENT if p.len() >= 14 => {
                let count = (p[13] as usize).min(p.len().saturating_sub(14) / 2);
                let stops: Vec<Value> = (0..count)
                    .map(|i| json!([r1(fl(p[14 + i * 2])), argb_hex(p[15 + i * 2] as u32)]))
                    .collect();
                boxes.push(json!({
                    "kind": "gradient",
                    "rect": rect_json(off(&translate, rect4(&p[..4])), density),
                    "radii": radii_json(rect4(&p[4..8]), density),
                    "gradient": p[8],
                    "stops": stops,
                    "alpha": r1(a),
                }));
            }
            OP_DRAW_IMAGE_SLOT if p.len() >= 11 => images.push(json!({
                "rect": rect_json(off(&translate, rect4(&p[..4])), density),
                "radii": radii_json(rect4(&p[4..8]), density),
                "url": scene.strings.get(p[8] as usize).map(|s| s.to_string()).unwrap_or_default(),
                "scale": p[9],
            })),
            OP_DRAW_ICON_SLOT if p.len() >= 9 => icons.push(json!({
                "rect": rect_json(off(&translate, rect4(&p[..4])), density),
                "name": scene.strings.get(p[4] as usize).map(|s| s.to_string()).unwrap_or_default(),
                "tint": argb_hex(p[5] as u32),
                "weight": p[7],
                "size": r1(fl(p[8]) / density),
            })),
            OP_DRAW_SVG_PATH if p.len() >= 12 => {
                let (tx, ty) = translate.last().copied().unwrap_or((0.0, 0.0));
                let (x, y) = (fl(p[0]) + tx, fl(p[1]) + ty);
                svgs.push(json!({
                    "rect": rect_json([x, y, x + fl(p[2]), y + fl(p[3])], density),
                    "fill": argb_hex(p[9] as u32),
                    "stroke": argb_hex(p[10] as u32),
                    "stroke_width": r1(fl(p[11])),
                }));
            }
            OP_DRAW_GLYPH_RUN if p.len() >= 3 => {
                let run_index = p[0] as usize;
                let base = run_index * INTS_PER_POSITIONED_RUN;
                let Some(run) = scene.glyph_runs.get(base..base + INTS_PER_POSITIONED_RUN) else {
                    continue;
                };
                let (tx, ty) = translate.last().copied().unwrap_or((0.0, 0.0));
                let (dx, dy) = (fl(p[1]) + tx, fl(p[2]) + ty);
                let size_px = fl(run[1]);
                let baseline = fl(run[9]) + dy;
                let x0 = fl(run[7]) + dx;
                let x1 = fl(run[8]) + dx;
                let (lo, hi) = (x0.min(x1), x0.max(x1));
                let handle =
                    run_owner.get(&(run_index as u32)).copied().unwrap_or(INVALID_NODE_HANDLE);
                let rect = [lo, baseline - size_px, hi, baseline];
                let key = (baseline / density).round() as i32;
                match texts.last_mut() {
                    Some(t) if t.handle == handle && handle != INVALID_NODE_HANDLE => {
                        t.bounds = [
                            t.bounds[0].min(rect[0]),
                            t.bounds[1].min(rect[1]),
                            t.bounds[2].max(rect[2]),
                            t.bounds[3].max(rect[3]),
                        ];
                        if !t.baselines.contains(&key) {
                            t.baselines.push(key);
                        }
                    }
                    _ => texts.push(TextAcc {
                        handle,
                        bounds: rect,
                        baselines: vec![key],
                        size_px,
                        fg: run[2] as u32,
                        font: run[0],
                        decoration: run[4],
                    }),
                }
            }
            OP_PUSH_TRANSLATE if p.len() >= 2 => {
                let (cx, cy) = translate.last().copied().unwrap_or((0.0, 0.0));
                translate.push((cx + fl(p[0]), cy + fl(p[1])));
            }
            OP_POP_TRANSLATE if translate.len() > 1 => {
                translate.pop();
            }
            OP_PUSH_ALPHA if p.len() >= 5 => alpha.push(a * fl(p[4]).clamp(0.0, 1.0)),
            OP_POP_ALPHA if alpha.len() > 1 => {
                alpha.pop();
            }
            _ => {}
        }
    }

    let texts: Vec<Value> = texts
        .into_iter()
        .map(|t| {
            json!({
                "text": node_text(tree, t.handle),
                "id": node_id(tree, t.handle),
                "rect": rect_json(t.bounds, density),
                "lines": t.baselines.len(),
                "size": r1(t.size_px / density),
                "fg": argb_hex(t.fg),
                "font": t.font,
                "decoration": t.decoration,
            })
        })
        .collect();

    let hits: Vec<Value> = scene
        .hit_regions
        .iter()
        .map(|h| {
            json!({
                "rect": rect_json(h.rect, density),
                "flags": h.flags,
                "id": node_id(tree, h.node_handle),
                "text": node_text(tree, h.node_handle),
            })
        })
        .collect();

    let label = |i: i32| -> String {
        if i < 0 {
            return String::new();
        }
        scene.strings.get(i as usize).map(|s| s.to_string()).unwrap_or_default()
    };
    let a11y: Vec<Value> = scene
        .a11y_nodes
        .iter()
        .map(|n| {
            json!({
                "rect": rect_json(n.rect, density),
                "role": n.role,
                "label": label(n.label),
                "heading": n.heading_level,
                "flags": n.flags,
            })
        })
        .collect();

    json!({
        "width": r1(scene.width_px as f32 / density),
        "height": r1(scene.height_px as f32 / density),
        "boxes": boxes,
        "texts": texts,
        "images": images,
        "icons": icons,
        "svgs": svgs,
        "hits": hits,
        "a11y": a11y,
    })
}
