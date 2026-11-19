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

//! Incremental retained-scene lowering: builds a canonical `SvgElement` tree
//! from a JSON scene description, compiles it into chunked `AE2D` (`AE2S`)
//! through [`canvas2d_svg`], and applies patches or bulk attribute updates
//! while re-encoding **only the chunks a patch touches**.

use super::*;
use crate::layout_rust_proto::{SvgElement, SvgElementMut};
use crate::{ProtoConstant, ProtoExpr, ProtoLiteralValue};

/// Maximum nodes accepted in one retained scene tree.
pub const MAX_RETAINED_SCENE_NODES: usize = 100_000;

/// Summary of a [`RetainedSvgScene`] build or patch pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoweredSceneReport {
    /// Encoded `AE2D` (1 chunk) or `AE2S` (>1 chunks) display list bytes.
    pub bytes: Vec<u8>,
    /// Total chunks in the scene.
    pub chunks: usize,
    /// Number of chunks that were freshly encoded on this call.
    pub reencoded_chunks: usize,
    /// Total raster cost across all chunks.
    pub cost: u64,
    /// Whether the scene hit chunk or cost limits.
    pub truncated: bool,
}

#[derive(Debug, Clone)]
struct IndexedNode {
    /// Child-index path from `root` (`&[]` = `root` itself).
    path: Vec<usize>,
    /// Leaf window `[start_leaf, end_leaf)` covered by this node.
    leaf_range: (usize, usize),
    /// Root `<svg>` or `<defs>` entry: modifying it invalidates every chunk.
    global: bool,
}

/// Bulk attribute column values for [`RetainedSvgScene::apply_bulk_attrs`].
#[derive(Debug, Clone)]
pub enum BulkAttrColumn {
    ScalarNumber(f64),
    ScalarString(String),
    Numbers { values: Vec<f64>, digits: Option<u8> },
    Strings(Vec<String>),
}

/// A stateful retained SVG scene backed by `SvgElement` and cached `AE2D`
/// chunks.
pub struct RetainedSvgScene {
    root: SvgElement,
    state: Arc<StateStore>,
    width: f32,
    height: f32,
    current_color: u32,
    budget: SceneBudget,
    chunks: Vec<Vec<u8>>,
    chunk_ranges: Vec<(usize, usize)>,
    chunk_costs: Vec<u64>,
    truncated: bool,
    total_leaves: usize,
    index: HashMap<String, IndexedNode>,
}

impl RetainedSvgScene {
    /// Builds and compiles a retained scene from a JSON tree (`{"tag": "svg",
    /// "viewBox": "...", "children": [...]}`).
    pub fn from_json(
        tree: &serde_json::Value,
        width: f32,
        height: f32,
        current_color: u32,
        budget: SceneBudget,
    ) -> Result<(Self, LoweredSceneReport), String> {
        let mut node_budget = MAX_RETAINED_SCENE_NODES;
        let root = json_to_svg_element(tree, 0, &mut node_budget)?;
        let mut scene = Self {
            root,
            state: Arc::new(StateStore::new()),
            width: if width.is_finite() && width > 0.0 { width } else { 300.0 },
            height: if height.is_finite() && height > 0.0 { height } else { 150.0 },
            current_color,
            budget,
            chunks: Vec::new(),
            chunk_ranges: Vec::new(),
            chunk_costs: Vec::new(),
            truncated: false,
            total_leaves: 0,
            index: HashMap::new(),
        };
        scene.reindex();
        let reencoded = scene.recompile_from_chunk(0);
        let report = scene.report(reencoded);
        Ok((scene, report))
    }

    /// Updates target viewport dimensions or `currentColor`, recompiling all
    /// chunks only if any of them changed.
    pub fn set_viewport(
        &mut self,
        width: Option<f32>,
        height: Option<f32>,
        current_color: Option<u32>,
    ) -> usize {
        let mut changed = false;
        if let Some(w) = width.filter(|w| w.is_finite() && *w > 0.0) {
            if (w - self.width).abs() > 1e-4 {
                self.width = w;
                changed = true;
            }
        }
        if let Some(h) = height.filter(|h| h.is_finite() && *h > 0.0) {
            if (h - self.height).abs() > 1e-4 {
                self.height = h;
                changed = true;
            }
        }
        if let Some(c) = current_color {
            if c != self.current_color {
                self.current_color = c;
                changed = true;
            }
        }
        if changed {
            self.recompile_from_chunk(0)
        } else {
            0
        }
    }

    /// Applies a batch of patches and re-encodes **only** the affected chunks.
    ///
    /// Supported patch objects:
    /// - `{"id": "pt-4", "attrs": {"fill": "#f00", "r": 6}, "text"?: "..."}` (in-place attribute
    ///   patch)
    /// - `{"op": "replace", "id": "pt-4", "node": {...}}`
    /// - `{"op": "append", "parentId": "layer", "node": {...}}`
    /// - `{"op": "remove", "id": "pt-4"}`
    /// - `{"op": "children", "id": "layer", "children": [...]}`
    pub fn apply_patches(
        &mut self,
        patches: &[serde_json::Value],
    ) -> Result<LoweredSceneReport, String> {
        let mut structural_dirty_leaf: Option<usize> = None;
        let mut attr_dirty_ranges: Vec<(usize, usize)> = Vec::new();
        let mut global_dirty = false;

        for patch in patches {
            let op = patch.get("op").and_then(serde_json::Value::as_str).unwrap_or("attrs");
            match op {
                "attrs" | "set" => {
                    let id = patch
                        .get("id")
                        .and_then(serde_json::Value::as_str)
                        .ok_or("scene patch: missing 'id'")?;
                    let info = self
                        .index
                        .get(id)
                        .cloned()
                        .ok_or_else(|| format!("scene patch: unknown node id {id:?}"))?;
                    self.mutate_at_path(&info.path, |mut el| {
                        if let Some(attrs) =
                            patch.get("attrs").and_then(serde_json::Value::as_object)
                        {
                            for (k, v) in attrs {
                                apply_attr_to_mut(&mut el, k, v);
                            }
                        }
                        if let Some(t) = patch.get("text").and_then(serde_json::Value::as_str) {
                            el.set_text_content(str_expr(t));
                        }
                    })?;
                    if info.global {
                        global_dirty = true;
                    } else {
                        attr_dirty_ranges.push(info.leaf_range);
                    }
                }
                "append" => {
                    let parent_id = patch
                        .get("parentId")
                        .or_else(|| patch.get("id"))
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("");
                    let node_val = patch.get("node").ok_or("scene append patch: missing 'node'")?;
                    let mut budget = MAX_RETAINED_SCENE_NODES;
                    let new_child = json_to_svg_element(node_val, 0, &mut budget)?;
                    let dirty_leaf = if parent_id.is_empty()
                        || self.root.id().to_str().unwrap_or_default() == parent_id
                    {
                        let end = self.total_leaves;
                        self.root.children_mut().push(new_child);
                        end
                    } else {
                        let info = self.index.get(parent_id).cloned().ok_or_else(|| {
                            format!("scene append: unknown parentId {parent_id:?}")
                        })?;
                        if info.global {
                            global_dirty = true;
                        }
                        self.mutate_at_path(&info.path, |mut el| {
                            el.children_mut().push(new_child);
                        })?;
                        info.leaf_range.0
                    };
                    structural_dirty_leaf =
                        Some(structural_dirty_leaf.map_or(dirty_leaf, |d| d.min(dirty_leaf)));
                }
                "replace" | "remove" | "children" => {
                    let id = patch
                        .get("id")
                        .and_then(serde_json::Value::as_str)
                        .ok_or("scene structural patch: missing 'id'")?;
                    let dirty_leaf = self
                        .index
                        .get(id)
                        .map(|info| {
                            if info.global {
                                global_dirty = true;
                            }
                            info.leaf_range.0
                        })
                        .ok_or_else(|| format!("scene patch: unknown node id {id:?}"))?;
                    apply_structural_tree_patch(&mut self.root, op, id, patch)?;
                    structural_dirty_leaf =
                        Some(structural_dirty_leaf.map_or(dirty_leaf, |d| d.min(dirty_leaf)));
                }
                other => return Err(format!("scene patch: unsupported op {other:?}")),
            }
        }

        let reencoded =
            self.finish_dirty_reencode(global_dirty, structural_dirty_leaf, &attr_dirty_ranges);
        Ok(self.report(reencoded))
    }

    /// Applies bulk attribute columns across `count` nodes (`id_prefix` + `0..count`
    /// or explicit `ids`) in a single native pass, re-encoding only the touched
    /// chunks.
    pub fn apply_bulk_attrs(
        &mut self,
        count: usize,
        id_prefix: Option<&str>,
        ids: Option<&[String]>,
        columns: &[(String, BulkAttrColumn)],
    ) -> Result<LoweredSceneReport, String> {
        if count > MAX_RETAINED_SCENE_NODES {
            return Err(format!(
                "applyAttrs: count {count} exceeds limit {MAX_RETAINED_SCENE_NODES}"
            ));
        }
        let mut dirty_ranges: Vec<(usize, usize)> = Vec::new();
        let mut global_dirty = false;
        let mut scratch_id = String::new();

        for row in 0..count {
            let id: &str = if let Some(list) = ids {
                let Some(s) = list.get(row) else { break };
                s.as_str()
            } else {
                scratch_id.clear();
                use std::fmt::Write as _;
                let _ = write!(&mut scratch_id, "{}{row}", id_prefix.unwrap_or(""));
                scratch_id.as_str()
            };
            let Some(info) = self.index.get(id).cloned() else {
                continue;
            };
            if info.global {
                global_dirty = true;
            } else if dirty_ranges.last().is_some_and(|last| last.1 == info.leaf_range.0) {
                if let Some(last) = dirty_ranges.last_mut() {
                    last.1 = info.leaf_range.1;
                }
            } else {
                dirty_ranges.push(info.leaf_range);
            }
            self.mutate_at_path(&info.path, |mut el| {
                for (attr, col) in columns {
                    match col {
                        BulkAttrColumn::ScalarNumber(n) => apply_num_attr(&mut el, attr, *n),
                        BulkAttrColumn::ScalarString(s) => apply_str_attr(&mut el, attr, s),
                        BulkAttrColumn::Numbers { values, digits } => {
                            if let Some(&v) = values.get(row) {
                                let rounded = match digits {
                                    Some(d) => {
                                        let f = 10_f64.powi(i32::from((*d).min(9)));
                                        (v * f).round() / f
                                    }
                                    None => v,
                                };
                                apply_num_attr(&mut el, attr, rounded);
                            }
                        }
                        BulkAttrColumn::Strings(values) => {
                            if let Some(s) = values.get(row) {
                                apply_str_attr(&mut el, attr, s);
                            }
                        }
                    }
                }
            })?;
        }

        let reencoded = self.finish_dirty_reencode(global_dirty, None, &dirty_ranges);
        Ok(self.report(reencoded))
    }

    fn finish_dirty_reencode(
        &mut self,
        global_dirty: bool,
        structural_dirty_leaf: Option<usize>,
        attr_dirty_ranges: &[(usize, usize)],
    ) -> usize {
        if global_dirty {
            self.reindex();
            return self.recompile_from_chunk(0);
        }
        if let Some(dirty_leaf) = structural_dirty_leaf {
            self.reindex();
            let first_chunk = self
                .chunk_ranges
                .iter()
                .position(|&(_, end)| end >= dirty_leaf)
                .unwrap_or(self.chunks.len().saturating_sub(1));
            return self.recompile_from_chunk(first_chunk);
        }
        if attr_dirty_ranges.is_empty() {
            return 0;
        }

        // Collect unique chunk indices overlapping `attr_dirty_ranges`.
        let mut dirty_chunks: Vec<usize> = Vec::new();
        for &(s, e) in attr_dirty_ranges {
            for (ci, &(cs, ce)) in self.chunk_ranges.iter().enumerate() {
                if cs < e && ce > s && !dirty_chunks.contains(&ci) {
                    dirty_chunks.push(ci);
                }
            }
        }
        dirty_chunks.sort_unstable();
        if dirty_chunks.is_empty() {
            return 0;
        }

        // Re-encode each dirty chunk in-place over its existing `[cs, ce)` leaf
        // range; if any patched chunk now overflows 1 list or pushes total cost
        // past `budget.max_cost`, fall back to tail re-chunking from `ci`.
        let has_dropped_tail =
            self.chunk_ranges.last().is_some_and(|&(_, end)| end < self.total_leaves);
        let mut reencoded = 0usize;
        for &ci in &dirty_chunks {
            let (cs, ce) = self.chunk_ranges[ci];
            let keep_tail_trunc = (ci + 1 == self.chunks.len()) && has_dropped_tail;
            match self.compile_bounded_chunk(cs, ce, keep_tail_trunc) {
                Some((bytes, cost, _trunc)) => {
                    let other_cost: u64 = self
                        .chunk_costs
                        .iter()
                        .enumerate()
                        .filter(|&(idx, _)| idx != ci)
                        .map(|(_, &c)| c)
                        .sum();
                    if other_cost.saturating_add(cost) > self.budget.max_cost {
                        return reencoded + self.recompile_from_chunk(ci);
                    }
                    self.chunks[ci] = bytes;
                    self.chunk_costs[ci] = cost;
                    reencoded += 1;
                }
                None => {
                    return reencoded + self.recompile_from_chunk(ci);
                }
            }
        }
        self.truncated = has_dropped_tail
            || self.chunks.iter().any(|c| {
                c.len() >= AE2D_HEADER_BYTES
                    && (u16::from_le_bytes([c[6], c[7]]) & AE2D_FLAG_FRAME_TRUNCATED) != 0
            });
        reencoded
    }

    /// Re-encodes a single chunk covering `[start, end)`. Returns `None` if the
    /// patched leaves no longer fit in one chunk (unless it is a single oversized
    /// leaf, which stays truncated).
    fn compile_bounded_chunk(
        &self,
        start: usize,
        end: usize,
        keep_tail_truncation: bool,
    ) -> Option<(Vec<u8>, u64, bool)> {
        let root_view = self.root.as_view();
        let mut defs: HashMap<String, SvgDefEntry<'_>> = HashMap::new();
        collect_svg_defs(root_view, &mut defs, 0);
        let (vp_w, vp_h) = svg_viewport_size(root_view, self.width, self.height);
        let mut enc = Canvas2DEncoder::with_limits(CHUNK_LIST_LIMITS);
        let mut ctx = SvgCompileCtx {
            state: &self.state,
            frame: None,
            t_ms: 0.0,
            force_freeze: false,
            defs: &defs,
            anim_budget: SECURITY_SVG_MAX_ANIMATIONS,
            vp_w,
            vp_h,
            current_color: self.current_color,
            window: Some(LeafWindow::bounded(start, end)),
        };
        compile_svg_pass(&mut enc, root_view, &[], &mut ctx, self.width, self.height);
        let w = ctx.window?;
        if w.filled() && !w.truncated {
            // The patched leaves grew past one chunk's capacity; re-chunk tail.
            return None;
        }
        let trunc = w.truncated || keep_tail_truncation;
        if trunc {
            enc.capped = true;
        }
        let cost = enc.cost();
        Some((enc.into_bytes(), cost, trunc))
    }

    /// Keeps chunks `0..first_chunk` and recompiles from `first_chunk` onward.
    fn recompile_from_chunk(&mut self, first_chunk: usize) -> usize {
        let keep = first_chunk.min(self.chunks.len());
        let start_leaf = if keep == 0 { 0 } else { self.chunk_ranges[keep - 1].1 };
        self.chunks.truncate(keep);
        self.chunk_ranges.truncate(keep);
        self.chunk_costs.truncate(keep);
        let prior_cost: u64 = self.chunk_costs.iter().sum();
        let tail = compile_svg_scene_from_leaf(
            self.root.as_view(),
            &[],
            &self.state,
            None,
            self.width,
            self.height,
            None,
            self.current_color,
            self.budget,
            start_leaf,
            keep,
            prior_cost,
        );
        let added = tail.chunks.len();
        self.chunks.extend(tail.chunks);
        self.chunk_ranges.extend(tail.chunk_ranges);
        self.chunk_costs.extend(tail.chunk_costs);
        self.truncated = tail.truncated;
        added
    }

    fn reindex(&mut self) {
        self.index.clear();
        let mut next_leaf = 0usize;
        let mut path = Vec::new();
        index_walk(self.root.as_view(), &mut path, &mut next_leaf, true, false, &mut self.index);
        self.total_leaves = next_leaf;
    }

    fn mutate_at_path<F>(&mut self, path: &[usize], f: F) -> Result<(), String>
    where
        F: FnOnce(SvgElementMut<'_>),
    {
        fn descend<F: FnOnce(SvgElementMut<'_>)>(
            mut cur: SvgElementMut<'_>,
            path: &[usize],
            f: F,
        ) -> Result<(), String> {
            let Some((&idx, rest)) = path.split_first() else {
                f(cur);
                return Ok(());
            };
            let mut kids = cur.children_mut();
            let next =
                kids.get_mut(idx).ok_or_else(|| "scene patch: stale child path".to_string())?;
            descend(next, rest, f)
        }
        descend(self.root.as_mut(), path, f)
    }

    pub fn report(&self, reencoded_chunks: usize) -> LoweredSceneReport {
        let cost: u64 = self.chunk_costs.iter().sum();
        let bytes = match self.chunks.len() {
            0 => Canvas2DEncoder::new().into_bytes(),
            1 => self.chunks[0].clone(),
            _ => encode_ae2s(&self.chunks),
        };
        LoweredSceneReport {
            bytes,
            chunks: self.chunks.len(),
            reencoded_chunks,
            cost,
            truncated: self.truncated,
        }
    }
}

fn index_walk(
    el: SvgElementView<'_>,
    path: &mut Vec<usize>,
    next_leaf: &mut usize,
    is_root: bool,
    in_defs: bool,
    out: &mut HashMap<String, IndexedNode>,
) {
    let ty = el.r#type();
    let now_defs = in_defs || svg_type_is_non_rendering(ty);
    let start = *next_leaf;
    let is_container = is_root || matches!(ty, SvgElementType::G | SvgElementType::Svg);
    if now_defs {
        for (idx, child) in el.children().into_iter().enumerate() {
            path.push(idx);
            index_walk(child, path, next_leaf, false, true, out);
            path.pop();
        }
    } else if is_container {
        for (idx, child) in el.children().into_iter().enumerate() {
            path.push(idx);
            index_walk(child, path, next_leaf, false, false, out);
            path.pop();
        }
    } else {
        *next_leaf += 1;
    }
    let end = *next_leaf;
    let id = el.id().to_str().unwrap_or_default();
    if !id.is_empty() {
        out.insert(
            id.to_string(),
            IndexedNode {
                path: path.clone(),
                leaf_range: (start, end),
                global: is_root || now_defs,
            },
        );
    }
}

fn num_expr(v: f64) -> ProtoExpr {
    let mut c = ProtoConstant::new();
    c.set_double_value(if v.is_finite() { v } else { 0.0 });
    let mut e = ProtoExpr::new();
    e.set_const_expr(c);
    e
}

fn str_expr(s: &str) -> ProtoExpr {
    let mut c = ProtoConstant::new();
    c.set_string_value(s.to_string());
    let mut e = ProtoExpr::new();
    e.set_const_expr(c);
    e
}

fn parse_svg_tag(tag: &str) -> SvgElementType {
    match tag.trim() {
        "svg" | "SVG" => SvgElementType::Svg,
        "g" | "G" => SvgElementType::G,
        "rect" => SvgElementType::Rect,
        "circle" => SvgElementType::Circle,
        "ellipse" => SvgElementType::Ellipse,
        "line" => SvgElementType::Line,
        "polyline" => SvgElementType::Polyline,
        "polygon" => SvgElementType::Polygon,
        "path" => SvgElementType::Path,
        "text" => SvgElementType::Text,
        "tspan" => SvgElementType::Tspan,
        "defs" => SvgElementType::Defs,
        "linearGradient" | "linear-gradient" => SvgElementType::LinearGradient,
        "radialGradient" | "radial-gradient" => SvgElementType::RadialGradient,
        "stop" => SvgElementType::Stop,
        "clipPath" | "clip-path" => SvgElementType::ClipPath,
        "animate" => SvgElementType::Animate,
        "animateTransform" => SvgElementType::AnimateTransform,
        _ => SvgElementType::G,
    }
}

fn json_to_svg_element(
    val: &serde_json::Value,
    depth: usize,
    node_budget: &mut usize,
) -> Result<SvgElement, String> {
    if depth > SECURITY_SVG_MAX_DEPTH {
        return Err(format!("scene tree exceeds max depth {SECURITY_SVG_MAX_DEPTH}"));
    }
    if *node_budget == 0 {
        return Err(format!("scene tree exceeds max nodes {MAX_RETAINED_SCENE_NODES}"));
    }
    *node_budget -= 1;

    let obj = val.as_object().ok_or("scene node must be a JSON object")?;
    let tag = obj
        .get("tag")
        .or_else(|| obj.get("type"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or("svg");
    let mut el = SvgElement::new();
    el.set_type(parse_svg_tag(tag));

    {
        let mut m = el.as_mut();
        for (k, v) in obj {
            if matches!(k.as_str(), "tag" | "type" | "attrs" | "children") {
                continue;
            }
            if k == "text" {
                if let Some(s) = v.as_str() {
                    m.set_text_content(str_expr(s));
                }
                continue;
            }
            apply_attr_to_mut(&mut m, k, v);
        }
        if let Some(attrs) = obj.get("attrs").and_then(serde_json::Value::as_object) {
            for (k, v) in attrs {
                apply_attr_to_mut(&mut m, k, v);
            }
        }
    }

    if let Some(children) = obj.get("children").and_then(serde_json::Value::as_array) {
        for ch in children {
            let child_el = json_to_svg_element(ch, depth + 1, node_budget)?;
            el.children_mut().push(child_el);
        }
    }
    Ok(el)
}

fn apply_attr_to_mut(el: &mut SvgElementMut<'_>, key: &str, val: &serde_json::Value) {
    if let Some(n) = val.as_f64() {
        apply_num_attr(el, key, n);
        return;
    }
    let s = match val {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Bool(b) => b.to_string(),
        serde_json::Value::Null => String::new(),
        other => other.to_string(),
    };
    apply_str_attr(el, key, &s);
}

fn apply_num_attr(el: &mut SvgElementMut<'_>, key: &str, v: f64) {
    match key {
        "x" => el.set_x(num_expr(v)),
        "y" => el.set_y(num_expr(v)),
        "width" => el.set_width(num_expr(v)),
        "height" => el.set_height(num_expr(v)),
        "x1" => el.set_x1(num_expr(v)),
        "y1" => el.set_y1(num_expr(v)),
        "x2" => el.set_x2(num_expr(v)),
        "y2" => el.set_y2(num_expr(v)),
        "cx" => el.set_cx(num_expr(v)),
        "cy" => el.set_cy(num_expr(v)),
        "r" => el.set_r(num_expr(v)),
        "rx" => el.set_rx(num_expr(v)),
        "ry" => el.set_ry(num_expr(v)),
        "stroke-width" | "strokeWidth" => el.set_stroke_width(num_expr(v)),
        "stroke-dashoffset" | "strokeDashoffset" => el.set_stroke_dashoffset(num_expr(v)),
        "opacity" => el.set_opacity(num_expr(v)),
        "fill-opacity" | "fillOpacity" => el.set_fill_opacity(num_expr(v)),
        "stroke-opacity" | "strokeOpacity" => el.set_stroke_opacity(num_expr(v)),
        "font-size" | "fontSize" => el.set_font_size(num_expr(v)),
        "offset" => el.set_offset(num_expr(v)),
        "stop-opacity" | "stopOpacity" => el.set_stop_opacity(num_expr(v)),
        _ => apply_str_attr(el, key, &v.to_string()),
    }
}

fn apply_str_attr(el: &mut SvgElementMut<'_>, key: &str, s: &str) {
    if let Ok(n) = s.trim().trim_end_matches("px").parse::<f64>() {
        if matches!(
            key,
            "x" | "y"
                | "width"
                | "height"
                | "x1"
                | "y1"
                | "x2"
                | "y2"
                | "cx"
                | "cy"
                | "r"
                | "rx"
                | "ry"
                | "stroke-width"
                | "strokeWidth"
                | "stroke-dashoffset"
                | "strokeDashoffset"
                | "opacity"
                | "fill-opacity"
                | "fillOpacity"
                | "stroke-opacity"
                | "strokeOpacity"
                | "font-size"
                | "fontSize"
                | "stop-opacity"
                | "stopOpacity"
        ) {
            apply_num_attr(el, key, n);
            return;
        }
    }
    match key {
        "id" => el.set_id(s),
        "d" => el.set_d(str_expr(s)),
        "points" => el.set_points(str_expr(s)),
        "fill" => el.set_fill(str_expr(s)),
        "stroke" => el.set_stroke(str_expr(s)),
        "stroke-dasharray" | "strokeDasharray" => el.set_stroke_dasharray(str_expr(s)),
        "stroke-linecap" | "strokeLinecap" => {
            let cap = match s.trim() {
                "round" => SvgStrokeLinecap::Round,
                "square" => SvgStrokeLinecap::Square,
                _ => SvgStrokeLinecap::Butt,
            };
            el.set_stroke_linecap(cap);
        }
        "stroke-linejoin" | "strokeLinejoin" => {
            let join = match s.trim() {
                "round" => SvgStrokeLinejoin::Round,
                "bevel" => SvgStrokeLinejoin::Bevel,
                _ => SvgStrokeLinejoin::Miter,
            };
            el.set_stroke_linejoin(join);
        }
        "transform" => el.set_transform(str_expr(s)),
        "viewBox" | "view_box" => el.set_view_box(s),
        "preserveAspectRatio" | "preserve_aspect_ratio" => el.set_preserve_aspect_ratio(s),
        "text" | "textContent" | "text_content" => el.set_text_content(str_expr(s)),
        "text-anchor" | "textAnchor" => el.set_text_anchor(s),
        "fill-rule" | "fillRule" => el.set_fill_rule(s),
        "clip-path" | "clipPath" => el.set_clip_path_ref(s),
        "mask" => el.set_mask_ref(s),
        "font-family" | "fontFamily" => el.set_font_family(s),
        "font-weight" | "fontWeight" => el.set_font_weight(s),
        "dominant-baseline" | "dominantBaseline" => el.set_dominant_baseline(s),
        "offset" => {
            if let Some(pct) = s.trim().strip_suffix('%') {
                if let Ok(p) = pct.trim().parse::<f64>() {
                    el.set_offset(num_expr(p / 100.0));
                    return;
                }
            }
            if let Ok(n) = s.trim().parse::<f64>() {
                el.set_offset(num_expr(n));
            }
        }
        "stop-color" | "stopColor" => el.set_stop_color(str_expr(s)),
        "gradientUnits" | "gradient_units" => el.set_gradient_units(s),
        "gradientTransform" | "gradient_transform" => el.set_gradient_transform(s),
        // Percentage geometry (e.g. linearGradient x1="0%" x2="100%").
        "x" => el.set_x(str_expr(s)),
        "y" => el.set_y(str_expr(s)),
        "width" => el.set_width(str_expr(s)),
        "height" => el.set_height(str_expr(s)),
        "x1" => el.set_x1(str_expr(s)),
        "y1" => el.set_y1(str_expr(s)),
        "x2" => el.set_x2(str_expr(s)),
        "y2" => el.set_y2(str_expr(s)),
        "cx" => el.set_cx(str_expr(s)),
        "cy" => el.set_cy(str_expr(s)),
        "r" => el.set_r(str_expr(s)),
        other => {
            let mut lit = ProtoLiteralValue::new();
            lit.set_string_value(s);
            el.custom_attributes_mut().insert(other, lit);
        }
    }
}

fn clone_svg_element(view: SvgElementView<'_>) -> SvgElement {
    use protobuf::{Parse as _, Serialize as _};
    view.serialize().ok().and_then(|bytes| SvgElement::parse(&bytes).ok()).unwrap_or_default()
}

fn apply_structural_tree_patch(
    root: &mut SvgElement,
    op: &str,
    target_id: &str,
    patch: &serde_json::Value,
) -> Result<(), String> {
    if root.id().to_str().unwrap_or_default() == target_id {
        match op {
            "replace" => {
                let mut budget = MAX_RETAINED_SCENE_NODES;
                *root = json_to_svg_element(
                    patch.get("node").ok_or("replace patch: missing 'node'")?,
                    0,
                    &mut budget,
                )?;
                return Ok(());
            }
            "children" => {
                let arr = patch
                    .get("children")
                    .and_then(serde_json::Value::as_array)
                    .ok_or("children patch: missing 'children'")?;
                let mut budget = MAX_RETAINED_SCENE_NODES;
                root.children_mut().clear();
                for ch in arr {
                    root.children_mut().push(json_to_svg_element(ch, 1, &mut budget)?);
                }
                return Ok(());
            }
            _ => return Err("cannot remove root <svg>".to_string()),
        }
    }
    if rewrite_child_in_parent(root.as_mut(), op, target_id, patch, 1)? {
        Ok(())
    } else {
        Err(format!("scene patch: node {target_id:?} not found"))
    }
}

fn rewrite_child_in_parent(
    mut parent: SvgElementMut<'_>,
    op: &str,
    target_id: &str,
    patch: &serde_json::Value,
    depth: usize,
) -> Result<bool, String> {
    let len = parent.children().len();
    let hit_idx = (0..len).find(|&i| {
        parent.children().get(i).is_some_and(|c| c.id().to_str().unwrap_or_default() == target_id)
    });
    if let Some(idx) = hit_idx {
        match op {
            "children" => {
                let arr = patch
                    .get("children")
                    .and_then(serde_json::Value::as_array)
                    .ok_or("children patch: missing 'children'")?;
                let mut budget = MAX_RETAINED_SCENE_NODES;
                let mut kids = parent.children_mut();
                let mut child = kids.get_mut(idx).ok_or("missing child")?;
                child.children_mut().clear();
                for ch in arr {
                    child.children_mut().push(json_to_svg_element(ch, depth + 1, &mut budget)?);
                }
            }
            "remove" | "replace" => {
                let mut rebuilt: Vec<SvgElement> = Vec::with_capacity(len);
                for i in 0..len {
                    if i == idx {
                        if op == "replace" {
                            let mut budget = MAX_RETAINED_SCENE_NODES;
                            let rep = json_to_svg_element(
                                patch.get("node").ok_or("replace patch: missing 'node'")?,
                                depth,
                                &mut budget,
                            )?;
                            rebuilt.push(rep);
                        }
                    } else if let Some(c) = parent.children().get(i) {
                        rebuilt.push(clone_svg_element(c));
                    }
                }
                parent.children_mut().clear();
                for el in rebuilt {
                    parent.children_mut().push(el);
                }
            }
            _ => {}
        }
        return Ok(true);
    }
    for i in 0..len {
        if let Some(child) = parent.children_mut().get_mut(i) {
            if rewrite_child_in_parent(child, op, target_id, patch, depth + 1)? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}
