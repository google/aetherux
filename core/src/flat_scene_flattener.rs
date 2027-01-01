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

//! Post-order display-list flattener (`Flattener`) and FFI/JNI packed scene helpers.

use super::*;

/// Leaf types a `FLAT_HYBRID` item mounts natively over its scene.
pub(crate) fn is_hybrid(t: NodeType) -> bool {
    matches!(
        t,
        NodeType::Input
            | NodeType::Video
            | NodeType::Html
            | NodeType::NativeView
            | NodeType::Checkbox
            | NodeType::RadioButton
            | NodeType::Slider
            | NodeType::Switch
            | NodeType::Picker
            | NodeType::DatePicker
            | NodeType::CameraView
            | NodeType::Canvas
            | NodeType::Custom
            | NodeType::Audio
            | NodeType::SegmentedControl
            | NodeType::ScrollView
    )
}

/// Whether laid-out node `handle` (of type `t`) is mounted natively over its scene: a hybrid
/// type, or an `ICON` that keeps its hybrid leaf (`flat_icon::icon_stays_hybrid`, and every
/// icon of a headless render, which draws none). Other icons draw on the flat canvas.
pub(crate) fn is_hybrid_node(
    tree: &UpbNodeTree,
    handle: NodeHandle,
    t: NodeType,
    headless: bool,
) -> bool {
    if t == NodeType::Icon {
        return !headless
            && tree
                .node(handle)
                .is_none_or(|n| crate::flat_icon::icon_stays_hybrid(n, tree.style(handle)));
    }
    // A sized indeterminate PROGRESS mounts the native spinner (the classifier lets only sized
    // ones in); headless renders keep painting it.
    if t == NodeType::Progress {
        return !headless && tree.node(handle).is_some_and(|n| !n.has_progress_value());
    }
    is_hybrid(t)
}

/// Hybrid leaves whose solver display is a container (`Display::Flex`): a
/// sized vertical `SCROLL_VIEW`, which the classifier only lets into a flat
/// subtree as an opaque leaf (`flat_scroll_view_is_sized_leaf`). The flat
/// path lays it out as a fixed box and never descends into its items.
pub(crate) fn is_opaque_leaf(t: NodeType) -> bool {
    t == NodeType::ScrollView
}

/// The post-order flatten of one laid-out item.
pub(crate) struct Flattener<'r, 'a> {
    pub(crate) req: &'r FlatSceneRequest<'a>,
    pub(crate) paint_env: PaintEnv<'a>,
    pub(crate) writer: FlatOpWriter,
    pub(crate) scene: FlatSceneSnapshot,
    pub(crate) laid: &'r [LaidOut],
    /// Nodes drawn with their active style.
    pub(crate) pressed: Vec<NodeHandle>,
    /// Pressed nodes whose active style has a text color, nearest first.
    pub(crate) pressed_text: Vec<(NodeHandle, u32)>,
    /// End of the `laid` range whose accessibility nodes merge into an
    /// enclosing BUTTON's node.
    pub(crate) merge_end: usize,
    /// End of the `laid` range inside an `aria-hidden` / `inert` subtree: none of its nodes
    /// gets an accessibility node (the native trees hide the whole subtree).
    pub(crate) a11y_hidden_end: usize,
    pub(crate) nodes_meta: Vec<FlatNodePaintSlot>,
    pub(crate) has_buttons: bool,
    pub(crate) has_hybrids: bool,
    pub(crate) has_image_slots: bool,
    pub(crate) has_svg_or_image: bool,
    pub(crate) headless: bool,
    /// The item's previous scene, whose unedited subtrees are copied rather than emitted again
    /// ([`Flattener::try_adopt`]).
    pub(crate) reuse: Option<SceneReuse<'r>>,
}

#[cfg(test)]
thread_local! {
    /// Subtrees [`Flattener::try_adopt`] copied on this thread, for tests.
    pub(crate) static ADOPTED_SUBTREES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A previous scene of the item being flattened, indexed for [`Flattener::try_adopt`].
pub(crate) struct SceneReuse<'r> {
    pub(crate) prev: &'r FlatSceneSnapshot,
    pub(crate) nodes: &'r [FlatNodePaintSlot],
    /// Index in `nodes` of each handle.
    pub(crate) index: std::collections::HashMap<NodeHandle, u32>,
    /// Whether each node's accessibility merged into an enclosing BUTTON's node.
    pub(crate) merged: Vec<bool>,
    /// Whether any text recorded a run-actions hit region. When none did, an unedited text
    /// node (whose spans are then the ones that scene saw) has none either.
    pub(crate) has_run_actions: bool,
}

impl<'r> SceneReuse<'r> {
    /// `None` when `prev` has no per-node record to splice from, or has hybrid leaves (which
    /// record no paint slot, so its nodes and its layout would not line up).
    pub(crate) fn new(prev: &'r FlatSceneSnapshot) -> Option<Self> {
        let meta = prev.paint_meta.as_deref()?;
        if meta.has_hybrids || meta.nodes.is_empty() {
            return None;
        }
        let nodes = &meta.nodes[..];
        let mut index = std::collections::HashMap::with_capacity(nodes.len());
        let mut merged = vec![false; nodes.len()];
        let mut merge_end = 0usize;
        for (j, n) in nodes.iter().enumerate() {
            index.insert(n.handle, j as u32);
            merged[j] = j < merge_end;
            if n.node_type == NodeType::Button {
                merge_end = merge_end.max(n.end as usize);
            }
        }
        let has_run_actions = prev.hit_regions.iter().any(|r| r.flags & HIT_FLAG_RUN_ACTIONS != 0);
        Some(Self { prev, nodes, index, merged, has_run_actions })
    }
}

#[inline]
pub(crate) fn shift_rect(r: RectPx, dx: f32, dy: f32) -> RectPx {
    [r[0] + dx, r[1] + dy, r[2] + dx, r[3] + dy]
}

/// Whether every op of `ops` is one [`Flattener::copy_ops`] knows how to move: gradients
/// (whose geometry mixes points and lengths) and unknown opcodes are not.
pub(crate) fn ops_translatable(ops: &[i32]) -> bool {
    use crate::flat_ops::*;
    let mut at = 0usize;
    while at < ops.len() {
        let header = ops[at];
        let words = (header >> 16) as usize;
        if words == 0 || at + words > ops.len() {
            return false;
        }
        match (header & 0xFFFF) as u16 {
            OP_DRAW_RECT | OP_DRAW_RRECT | OP_DRAW_BORDER | OP_DRAW_BOX_SHADOW
            | OP_DRAW_GLYPH_RUN | OP_DRAW_SVG_PATH | OP_DRAW_IMAGE_SLOT | OP_PUSH_CLIP_RRECT
            | OP_POP_CLIP | OP_PUSH_ALPHA | OP_POP_ALPHA | OP_PUSH_TRANSLATE | OP_POP_TRANSLATE
            | OP_DRAW_ICON_SLOT | OP_PUSH_TEXT_SHADOW | OP_POP_TEXT_SHADOW => {}
            _ => return false,
        }
        at += words;
    }
    true
}

/// Whether display list `ops` contains an `opcode` op.
pub(crate) fn ops_contain(ops: &[i32], opcode: u16) -> bool {
    let mut at = 0usize;
    while at < ops.len() {
        let header = ops[at];
        if (header & 0xFFFF) as u16 == opcode {
            return true;
        }
        at += ((header >> 16) as usize).max(1);
    }
    false
}

/// Whether TEXT node `handle` has a styled run with actions, as
/// [`fast_text::fast_text_hit_test`] sees its spans or truncation indicator runs.
pub(crate) fn text_has_run_actions(tree: &UpbNodeTree, handle: NodeHandle) -> bool {
    if tree
        .text_spans(handle)
        .iter()
        .any(|s| s.style_flags & crate::upb_node_tree::PACKED_TEXT_SPAN_FLAG_HAS_ACTIONS != 0)
    {
        return true;
    }
    tree.node(handle).is_some_and(|n| {
        n.has_truncation_indicator()
            && n.truncation_indicator().styled_runs().iter().any(|r| !r.actions().is_empty())
    })
}

impl Flattener<'_, '_> {
    /// The pixel rect of a dp rect: each edge rounded, so adjacent boxes
    /// share edges. A positive width or height (`w > 0` / `h > 0`, e.g. a
    /// sub-1dp hairline divider) is kept at least 1px thick when both edges
    /// round to the same pixel.
    pub(crate) fn snap(&self, rect: [f32; 4]) -> RectPx {
        let d = self.req.density;
        let [x, y, w, h] = rect;
        let l = (x * d).round();
        let t = (y * d).round();
        let r = ((x + w) * d).round();
        let b = ((y + h) * d).round();
        [
            l,
            t,
            if w > 0.0 && r <= l { l + 1.0 } else { r },
            if h > 0.0 && b <= t { t + 1.0 } else { b },
        ]
    }

    pub(crate) fn emit_range(&mut self, mut i: usize, end: usize) -> Result<(), FlatSceneFallback> {
        while i < end {
            if !self.try_adopt(i) {
                self.emit_node(i)?;
            }
            i = self.laid[i].end;
        }
        Ok(())
    }

    /// The content box of `n`, as [`Self::emit_node`] computes it.
    pub(crate) fn content_box_of(&self, n: &LaidOut) -> RectPx {
        let [l, t, r, b] = n.insets;
        self.snap([
            n.rect[0] + l,
            n.rect[1] + t,
            (n.rect[2] - l - r).max(0.0),
            (n.rect[3] - t - b).max(0.0),
        ])
    }

    /// Copies the subtree at `laid[i]` from the previous scene when it is there unedited, in the
    /// same shape, moved by a whole number of pixels: its paint ops, glyph runs, hit regions and
    /// accessibility nodes are what emitting it again would produce, shifted. A reordered,
    /// inserted or removed sibling then costs nothing for the items that only moved. Returns
    /// whether it did.
    ///
    /// Declined (the subtree is emitted as usual) for anything whose output depends on more
    /// than the subtree itself: a pressed node, BUTTON accessibility merging, hybrid leaves,
    /// telemetry and text with run actions (which record extra entries), and gradients.
    pub(crate) fn try_adopt(&mut self, i: usize) -> bool {
        let adopted = self.try_adopt_inner(i);
        #[cfg(test)]
        if adopted {
            ADOPTED_SUBTREES.with(|c| c.set(c.get() + 1));
        }
        adopted
    }

    pub(crate) fn try_adopt_inner(&mut self, i: usize) -> bool {
        let Some(reuse) = self.reuse.as_ref() else { return false };
        let laid = self.laid;
        let n = &laid[i];
        let Some(&p) = reuse.index.get(&n.handle) else { return false };
        let p = p as usize;
        let size = n.end - i;
        let pn = &reuse.nodes[p];
        if pn.end as usize - p != size
            || reuse.merged[p]
            || i < self.merge_end
            || i < self.a11y_hidden_end
        {
            return false;
        }
        let tree = self.req.tree;
        let bb0 = self.snap(n.rect);
        let (dx, dy) = (bb0[0] - pn.border_box[0], bb0[1] - pn.border_box[1]);
        for k in 0..size {
            let (a, b) = (&laid[i + k], &reuse.nodes[p + k]);
            if a.handle != b.handle
                || a.node_type != b.node_type
                || a.rtl != b.rtl
                || a.end - i != b.end as usize - p
                || a.node_type == NodeType::Button
                || is_hybrid_node(tree, a.handle, a.node_type, self.headless)
                || tree.slot_raw_ptrs(a.handle) != b.slot_ptrs
                || tree.coalesced_text_rev(a.handle) != b.coalesced_text_rev
                || tree.render_flags(a.handle) != b.render_flags
                || b.render_flags & RENDER_FLAG_HAS_LOGGING != 0
                || (b.render_flags & RENDER_FLAG_HAS_ACTIONS != 0
                    && tree.node(a.handle).is_some_and(|n| visibility_mask(n) != 0))
                || self.pressed.contains(&a.handle)
                || self.snap(a.rect) != shift_rect(b.border_box, dx, dy)
                || self.content_box_of(a) != shift_rect(b.content_box, dx, dy)
            {
                return false;
            }
            if reuse.has_run_actions
                && a.node_type == NodeType::Text
                && !b.glyph_runs.is_empty()
                && text_has_run_actions(tree, a.handle)
            {
                return false;
            }
        }
        let ops = &reuse.prev.paint_ops[pn.before_ops.start as usize..pn.after_ops.end as usize];
        if !ops_translatable(ops) {
            return false;
        }
        let Some(reuse) = self.reuse.take() else { return false };
        self.adopt_node(&reuse, i, p, dx, dy);
        self.reuse = Some(reuse);
        true
    }

    /// [`Self::try_adopt`]'s copy of previous node `p` (laid out at `i`) and its subtree, in
    /// emission order, so strings are interned in the order emitting them would.
    pub(crate) fn adopt_node(
        &mut self,
        reuse: &SceneReuse<'_>,
        i: usize,
        p: usize,
        dx: f32,
        dy: f32,
    ) {
        let prev = reuse.prev;
        let b = &reuse.nodes[p];
        let laid = self.laid;
        let n = &laid[i];
        match n.node_type {
            NodeType::Image => {
                self.has_image_slots = true;
                self.has_svg_or_image = true;
            }
            // An icon's op names a string too (`is_sole_string_ref`).
            NodeType::Svg | NodeType::Icon => self.has_svg_or_image = true,
            _ => {}
        }
        // `collect`: the node's hit region and accessibility node.
        let hit_idx = b.hit_idx.map(|h| {
            let mut region = prev.hit_regions[h as usize];
            region.rect = shift_rect(region.rect, dx, dy);
            self.scene.hit_regions.push(region);
            (self.scene.hit_regions.len() - 1) as u32
        });
        let a11y_idx = b.a11y_idx.map(|a| {
            let mut node = prev.a11y_nodes[a as usize];
            node.rect = shift_rect(node.rect, dx, dy);
            let mut remap = |s: i32| -> i32 {
                if s < 0 {
                    s
                } else {
                    self.writer.intern(&prev.strings[s as usize])
                }
            };
            node.label = remap(node.label);
            node.description = remap(node.description);
            node.test_tag = remap(node.test_tag);
            self.scene.a11y_nodes.push(node);
            (self.scene.a11y_nodes.len() - 1) as u32
        });
        // Glyphs and runs of a text node, then its paint ops.
        let run_delta = self.scene.glyph_run_count() as i64 - i64::from(b.glyph_runs.start);
        let glyph_delta = self.scene.glyph_ids.len() as i64 - i64::from(b.glyphs.start);
        let (g0, g1) = (b.glyphs.start as usize, b.glyphs.end as usize);
        self.scene.glyph_ids.extend_from_slice(&prev.glyph_ids[g0..g1]);
        self.scene.glyph_positions.extend_from_slice(&prev.glyph_positions[g0 * 2..g1 * 2]);
        for r in b.glyph_runs.start as usize..b.glyph_runs.end as usize {
            let mut words: [i32; INTS_PER_POSITIONED_RUN] = prev.glyph_runs
                [r * INTS_PER_POSITIONED_RUN..(r + 1) * INTS_PER_POSITIONED_RUN]
                .try_into()
                .unwrap_or([0; INTS_PER_POSITIONED_RUN]);
            words[5] = (i64::from(words[5]) + glyph_delta) as i32;
            self.scene.glyph_runs.extend(words);
        }
        let before_start = self.writer.ops.len() as u32;
        self.copy_ops(prev, b.before_ops.clone(), dx, dy, run_delta);
        let before_end = self.writer.ops.len() as u32;
        self.copy_ops(prev, b.text_ops.clone(), dx, dy, run_delta);
        let text_end = self.writer.ops.len() as u32;
        let shift_range = |r: &std::ops::Range<u32>, d: i64| {
            ((i64::from(r.start) + d) as u32)..((i64::from(r.end) + d) as u32)
        };
        let meta_idx = self.nodes_meta.len();
        self.nodes_meta.push(FlatNodePaintSlot {
            end: n.end as u32,
            rect: n.rect,
            insets: n.insets,
            border_box: shift_rect(b.border_box, dx, dy),
            content_box: shift_rect(b.content_box, dx, dy),
            before_ops: before_start..before_end,
            text_ops: before_end..text_end,
            after_ops: 0..0,
            glyph_runs: shift_range(&b.glyph_runs, run_delta),
            glyphs: shift_range(&b.glyphs, glyph_delta),
            a11y_idx,
            hit_idx,
            ..b.clone()
        });
        let mut child = i + 1;
        while child < n.end {
            let child_p = p + (child - i);
            self.adopt_node(reuse, child, child_p, dx, dy);
            child = laid[child].end;
        }
        let after_start = self.writer.ops.len() as u32;
        self.copy_ops(prev, b.after_ops.clone(), dx, dy, run_delta);
        let after_end = self.writer.ops.len() as u32;
        self.nodes_meta[meta_idx].after_ops = after_start..after_end;
    }

    /// Appends `prev.paint_ops[range]` shifted by `(dx, dy)`, with glyph run indices moved by
    /// `run_delta` and string indices re-interned ([`ops_translatable`] vetted the opcodes).
    pub(crate) fn copy_ops(
        &mut self,
        prev: &FlatSceneSnapshot,
        range: std::ops::Range<u32>,
        dx: f32,
        dy: f32,
        run_delta: i64,
    ) {
        use crate::flat_ops::*;
        let src = &prev.paint_ops[range.start as usize..range.end as usize];
        let shift = |w: i32, d: f32| (f32::from_bits(w as u32) + d).to_bits() as i32;
        let mut at = 0usize;
        while at < src.len() {
            let header = src[at];
            let opcode = (header & 0xFFFF) as u16;
            let words = ((header >> 16) as usize).max(1);
            let start = self.writer.ops.len();
            self.writer.ops.extend_from_slice(&src[at..at + words]);
            let p = &mut self.writer.ops[start + 1..start + words];
            match opcode {
                OP_DRAW_RECT | OP_DRAW_RRECT | OP_DRAW_BORDER | OP_DRAW_BOX_SHADOW
                | OP_PUSH_CLIP_RRECT | OP_PUSH_ALPHA | OP_DRAW_IMAGE_SLOT | OP_DRAW_ICON_SLOT => {
                    p[0] = shift(p[0], dx);
                    p[1] = shift(p[1], dy);
                    p[2] = shift(p[2], dx);
                    p[3] = shift(p[3], dy);
                }
                OP_DRAW_GLYPH_RUN => {
                    p[0] = (i64::from(p[0]) + run_delta) as i32;
                    p[1] = shift(p[1], dx);
                    p[2] = shift(p[2], dy);
                }
                OP_DRAW_SVG_PATH => {
                    p[0] = shift(p[0], dx);
                    p[1] = shift(p[1], dy);
                }
                _ => {}
            }
            let string_word = match opcode {
                OP_DRAW_SVG_PATH | OP_DRAW_IMAGE_SLOT => Some(8),
                OP_DRAW_ICON_SLOT => Some(4),
                _ => None,
            };
            if let Some(w) = string_word {
                let old = self.writer.ops[start + 1 + w];
                if old >= 0 {
                    let new = self.writer.intern(&prev.strings[old as usize]);
                    self.writer.ops[start + 1 + w] = new;
                }
            }
            at += words;
        }
    }

    pub(crate) fn emit_node(&mut self, i: usize) -> Result<(), FlatSceneFallback> {
        let laid = self.laid;
        let n = &laid[i];
        let tree = self.req.tree;
        let border_box = self.snap(n.rect);
        if (!self.headless || n.node_type != NodeType::ScrollView)
            && is_hybrid_node(tree, n.handle, n.node_type, self.headless)
        {
            // A native view inside an `inert` subtree would still take input.
            if !self.headless && self.in_inert_subtree(n.handle) {
                return Err(FlatSceneFallback {
                    reasons: FLAT_REASON_GESTURE,
                    detail: "hybrid leaf in an inert subtree",
                });
            }
            self.has_hybrids = true;
            // Mounted natively over the scene; the platform view draws it.
            self.collect(i, border_box);
            if self.headless {
                let [l, t, r, b] = n.insets;
                let content_box = self.snap([
                    n.rect[0] + l,
                    n.rect[1] + t,
                    (n.rect[2] - l - r).max(0.0),
                    (n.rect[3] - t - b).max(0.0),
                ]);
                let cur_ops = self.writer.ops.len() as u32;
                let cur_runs = self.scene.glyph_run_count() as u32;
                let cur_glyphs = self.scene.glyph_ids.len() as u32;
                self.nodes_meta.push(FlatNodePaintSlot {
                    handle: n.handle,
                    node_type: n.node_type,
                    rtl: n.rtl,
                    end: n.end as u32,
                    rect: n.rect,
                    insets: n.insets,
                    border_box,
                    content_box,
                    slot_ptrs: tree.slot_raw_ptrs(n.handle),
                    coalesced_text_rev: tree.coalesced_text_rev(n.handle),
                    render_flags: tree.render_flags(n.handle),
                    scope: crate::flat_paint::PaintScope::default(),
                    before_ops: cur_ops..cur_ops,
                    text_ops: cur_ops..cur_ops,
                    after_ops: cur_ops..cur_ops,
                    glyph_runs: cur_runs..cur_runs,
                    glyphs: cur_glyphs..cur_glyphs,
                    typo_layout: (0, 0, 0, 0),
                    has_span_fg: false,
                    a11y_idx: None,
                    hit_idx: None,
                    text_line_count: 0,
                    text_truncated: false,
                    text_natural_width_px: 0,
                });
                self.emit_range(i + 1, n.end)?;
            }
            return Ok(());
        }
        if n.node_type == NodeType::Button {
            self.has_buttons = true;
        } else if n.node_type == NodeType::Image {
            self.has_image_slots = true;
            self.has_svg_or_image = true;
        } else if matches!(n.node_type, NodeType::Svg | NodeType::Icon) {
            // An icon's op names a string too (`is_sole_string_ref`).
            self.has_svg_or_image = true;
        }
        let direction = if n.rtl { PaintDirection::Rtl } else { PaintDirection::Ltr };
        let pressed = self.pressed.contains(&n.handle);
        let mut paint = if self.headless {
            resolve_node_paint_headless(tree, n.handle, &self.paint_env, Some(direction), pressed)
                .unwrap_or_else(|_| NodePaint::default())
        } else {
            resolve_node_paint_pressed(tree, n.handle, &self.paint_env, Some(direction), pressed)
                .map_err(|u| FlatSceneFallback { reasons: SCENE_FALLBACK_PAINT, detail: u.0 })?
        };
        if n.node_type == NodeType::Icon {
            // An icon takes a pressed ancestor's or its button's content color as text does.
            if let Some(argb) = self.interaction_text_color(n.handle) {
                paint.set_icon_tint(argb);
            }
        }
        let prev_hits = self.scene.hit_regions.len();
        let prev_a11y = self.scene.a11y_nodes.len();
        let prev_mounts = self.scene.hybrid_mounts.len();
        let prev_visibility = self.scene.visibility_nodes.len();
        self.collect(i, border_box);
        let hit_idx = (self.scene.hit_regions.len() > prev_hits).then_some(prev_hits as u32);
        let a11y_idx = (self.scene.a11y_nodes.len() > prev_a11y).then_some(prev_a11y as u32);

        let before_start = self.writer.ops.len() as u32;
        let scope = paint.emit_before_children(&mut self.writer, border_box);
        let [l, t, r, b] = n.insets;
        let content_box = self.snap([
            n.rect[0] + l,
            n.rect[1] + t,
            (n.rect[2] - l - r).max(0.0),
            (n.rect[3] - t - b).max(0.0),
        ]);
        paint.emit_content(&mut self.writer, tree, n.handle, content_box);
        let before_end = self.writer.ops.len() as u32;
        let runs_start = self.scene.glyph_run_count() as u32;
        let glyphs_start = self.scene.glyph_ids.len() as u32;
        let (typo_layout, has_span_fg) = if n.node_type == NodeType::Text {
            let shadows = paint.text_shadows().to_vec();
            if self.headless {
                self.emit_text(n, content_box, &shadows).unwrap_or(((0, 0, 0, 0), false))
            } else {
                self.emit_text(n, content_box, &shadows)?
            }
        } else {
            ((0, 0, 0, 0), false)
        };
        let (text_line_count, text_truncated, text_natural_width_px) =
            if n.node_type == NodeType::Text {
                fast_text::cached_node_fast_text_layout_meta(self.req.viewport_key, n.handle)
                    .unwrap_or((0, false, 0))
            } else {
                (0, false, 0)
            };
        let text_end = self.writer.ops.len() as u32;
        let runs_end = self.scene.glyph_run_count() as u32;
        let glyphs_end = self.scene.glyph_ids.len() as u32;
        if n.node_type == NodeType::Text
            && runs_end > runs_start
            && text_has_run_actions(tree, n.handle)
            && !self.in_inert_subtree(n.handle)
        {
            self.scene.hit_regions.push(FlatHitRegion {
                rect: content_box,
                node_handle: n.handle,
                flags: HIT_FLAG_RUN_ACTIONS,
            });
        }

        let meta_idx = self.nodes_meta.len();
        self.nodes_meta.push(FlatNodePaintSlot {
            handle: n.handle,
            node_type: n.node_type,
            rtl: n.rtl,
            end: n.end as u32,
            rect: n.rect,
            insets: n.insets,
            border_box,
            content_box,
            slot_ptrs: tree.slot_raw_ptrs(n.handle),
            coalesced_text_rev: tree.coalesced_text_rev(n.handle),
            render_flags: tree.render_flags(n.handle),
            scope,
            before_ops: before_start..before_end,
            text_ops: before_end..text_end,
            after_ops: 0..0,
            glyph_runs: runs_start..runs_end,
            glyphs: glyphs_start..glyphs_end,
            typo_layout,
            has_span_fg,
            a11y_idx,
            hit_idx,
            text_line_count,
            text_truncated,
            text_natural_width_px,
        });

        self.emit_range(i + 1, n.end)?;
        let after_start = self.writer.ops.len() as u32;
        paint.emit_after_children(&mut self.writer, border_box, scope);
        let after_end = self.writer.ops.len() as u32;
        self.nodes_meta[meta_idx].after_ops = after_start..after_end;
        if let Some(m) = paint.transform_matrix(border_box) {
            // Hit regions and native mounts are axis-aligned rects the hosts test untransformed:
            // an interactive transformed subtree stays on the platform path.
            if self.scene.hit_regions.len() > prev_hits
                || self.scene.hybrid_mounts.len() > prev_mounts
            {
                return Err(FlatSceneFallback {
                    reasons: FLAT_REASON_TRANSFORM,
                    detail: "interactive transformed subtree",
                });
            }
            // Accessibility and visibility rects take the transformed bounds, as the platform
            // layers report them.
            for a in &mut self.scene.a11y_nodes[prev_a11y..] {
                a.rect = crate::flat_paint::transform_rect_bounds(m, a.rect);
            }
            for v in &mut self.scene.visibility_nodes[prev_visibility..] {
                v.rect = crate::flat_paint::transform_rect_bounds(m, v.rect);
            }
        }
        Ok(())
    }

    /// Whether `handle` or an ancestor up to the item is `inert`.
    pub(crate) fn in_inert_subtree(&self, handle: NodeHandle) -> bool {
        let tree = self.req.tree;
        let mut h = handle;
        while h != INVALID_NODE_HANDLE {
            if tree.node(h).is_some_and(|n| n.inert()) {
                return true;
            }
            if h == self.req.item {
                break;
            }
            h = tree.parent(h);
        }
        false
    }

    /// The `LocalInteractionTextColor` a text node draws with, or `None` for
    /// its own color: the nearest pressed ancestor-or-self whose active style
    /// has a text color provides it. ComponentRegistry.kt:5845-5863 matches
    /// the provider by node id: a provider with the text's id overrides the
    /// text's own color, any other only applies when the text has none.
    pub(crate) fn interaction_text_color(&self, handle: NodeHandle) -> Option<u32> {
        let tree = self.req.tree;
        if self.pressed_text.is_empty() {
            return self.button_label_color(handle);
        }
        let id = |h: NodeHandle| tree.node(h).map(|n| n.id().to_str().unwrap_or("").to_owned());
        let mut h = handle;
        while h != INVALID_NODE_HANDLE {
            if let Some(&(owner, color)) = self.pressed_text.iter().find(|(p, _)| *p == h) {
                if id(owner) == id(handle) {
                    return Some(color);
                }
                return match own_text_color(tree, handle, &self.paint_env) {
                    Some(_) => None,
                    None => Some(color),
                };
            }
            if h == self.req.item {
                break;
            }
            h = tree.parent(h);
        }
        self.button_label_color(handle)
    }

    /// `RenderButtonNode` provides its content color (`LocalInteractionTextColor`) to its label:
    /// a label with no color of its own draws in it.
    fn button_label_color(&self, handle: NodeHandle) -> Option<u32> {
        let tree = self.req.tree;
        let parent = tree.parent(handle);
        if parent == INVALID_NODE_HANDLE || own_text_color(tree, handle, &self.paint_env).is_some()
        {
            return None;
        }
        crate::flat_paint::button_label_color(tree, parent, &self.paint_env)
    }

    /// Lays the text out at its final pixel width on this thread and copies
    /// its glyphs into the snapshot.
    pub(crate) fn emit_text(
        &mut self,
        n: &LaidOut,
        content_box: RectPx,
        text_shadows: &[crate::flat_paint::Shadow],
    ) -> Result<((i64, i64, i32, u32), bool), FlatSceneFallback> {
        let text_fallback = FlatSceneFallback { reasons: FLAT_REASON_CLIENT_TEXT, detail: "" };
        let req = self.req;
        let blockers = if self.headless { 0 } else { FLAT_FAST_TEXT_BLOCKER_FLAGS };
        let (typo_lo, typo_hi, max_lines, letter_spacing) =
            fast_text::resolve_node_fast_text_params_with(req.tree, n.handle, req.tokens, blockers)
                .ok_or(text_fallback)?;
        // As measured (`measure_fast_text_in_solver_with`), so the node cache entry is reused.
        let typo_hi = fast_text::with_native_text_parity(typo_hi, req.native_text_parity);
        let width_px = ((content_box[2] - content_box[0]) as i32).clamp(0, 0x7FFF);
        // A text that does not wrap is shaped on one line, overflowing a narrower box.
        let min_width_px = if fast_text::text_is_nowrap(req.tree, n.handle) { 0 } else { width_px };
        let max_width_px = if min_width_px == 0 { 0x7FFF } else { width_px };
        let packed = fast_text::measure_tree_node_fast_text(
            req.viewport_key,
            req.tree,
            n.handle,
            typo_lo,
            typo_hi,
            max_lines,
            letter_spacing,
            min_width_px,
            max_width_px,
            req.density,
            req.font_scale,
            n.rtl,
        );
        if packed < 0 {
            return Err(text_fallback);
        }
        let norm_typo = fast_text::normalize_layout_typo(typo_lo, typo_hi);
        let ls_bits = if letter_spacing.is_finite() { letter_spacing.to_bits() } else { u32::MAX };
        let typo_layout = (norm_typo.0, norm_typo.1, max_lines, ls_bits);
        let interaction = self.interaction_text_color(n.handle);
        let default_dark_fg = self.headless
            && self.paint_env.dark
            && (((typo_hi as u64) >> crate::upb_node_tree::TYPO_HI_COLOR_KIND_SHIFT)
                & crate::upb_node_tree::TYPO_HI_COLOR_KIND_MASK)
                == 0;
        let scene = &mut self.scene;
        let mut has_span_fg = false;
        let mut run_indices: Vec<i32> = Vec::new();
        fast_text::with_cached_node_fast_text_glyphs(
            req.viewport_key,
            n.handle,
            |runs, base_fg, glyphs, positions| {
                // Span colors are kept; only runs in the text's base color
                // take the interaction color. In headless dark mode, uncolored
                // text (`color_kind == 0`) substitutes the dark scheme's
                // `OnSurface` color, matching `FastText.kt` and `FastText.swift`.
                let base_fg = interaction
                    .map_or(if default_dark_fg { 0xFFF8_FAFCu32 as i32 } else { base_fg }, |c| {
                        c as i32
                    });
                let first_glyph = scene.glyph_ids.len() as i32;
                scene.glyph_ids.extend_from_slice(glyphs);
                scene.glyph_positions.extend_from_slice(positions);
                for r in runs {
                    if r.fg_argb != 0 {
                        has_span_fg = true;
                    }
                    let index = scene.glyph_run_count() as i32;
                    scene.glyph_runs.extend([
                        r.font_id,
                        r.size_px_bits,
                        if r.fg_argb != 0 { r.fg_argb } else { base_fg },
                        r.bg_argb,
                        r.decoration_flags,
                        r.start_glyph + first_glyph,
                        r.glyph_count,
                        r.start_x_bits,
                        r.end_x_bits,
                        r.baseline_y_bits,
                    ]);
                    run_indices.push(index);
                }
            },
        )
        .ok_or(text_fallback)?;
        // CSS paints the first shadow on top: the last one goes down first.
        for s in text_shadows.iter().rev() {
            self.writer.push_text_shadow(s.dx, s.dy, s.blur, s.argb);
            for &index in &run_indices {
                self.writer.draw_glyph_run(index, content_box[0], content_box[1]);
            }
            self.writer.pop_text_shadow();
        }
        for &index in &run_indices {
            self.writer.draw_glyph_run(index, content_box[0], content_box[1]);
        }
        Ok((typo_layout, has_span_fg))
    }

    /// Hit region, accessibility node and hybrid mount of `laid[i]`, if any.
    pub(crate) fn collect(&mut self, i: usize, border_box: RectPx) {
        let laid = self.laid;
        let n = &laid[i];
        if (!self.headless || n.node_type != NodeType::ScrollView)
            && is_hybrid_node(self.req.tree, n.handle, n.node_type, self.headless)
        {
            self.scene.hybrid_mounts.push(FlatHybridMount {
                node_handle: n.handle,
                x: border_box[0],
                y: border_box[1],
                w: border_box[2] - border_box[0],
                h: border_box[3] - border_box[1],
            });
            // The mounted platform view renders the hybrid leaf with its own
            // touch handling, semantics and impression tracking.
            return;
        }
        let tree = self.req.tree;
        let Some(node) = tree.node(n.handle) else { return };
        let mut flags = tree.render_flags(n.handle);
        if matches!(n.node_type, NodeType::Image | NodeType::Video)
            && flags & RENDER_FLAG_HAS_ACTIONS == 0
        {
            // A media node's `url` is its source, not a link; the classifier
            // counts it as navigation only to keep the node out of shared
            // templates.
            flags &= !RENDER_FLAG_HAS_TAP_OR_NAV;
        }
        let mut hit = 0;
        // Lifecycle / visibility triggers alone make nothing tappable.
        let tap_flags = tap_render_flags(node, flags);
        if tap_flags & RENDER_FLAG_HAS_TAP_OR_NAV != 0 {
            hit |= HIT_FLAG_TAP_OR_NAV;
        }
        if tap_flags & RENDER_FLAG_HAS_ACTIONS != 0 {
            hit |= HIT_FLAG_ACTIONS;
        }
        if node.actions().into_iter().any(|a| a.trigger().to_str().unwrap_or("") == "onLongPress") {
            hit |= HIT_FLAG_LONG_PRESS;
        }
        if node.actions().into_iter().any(|a| a.trigger().to_str().unwrap_or("") == "onDoubleTap") {
            hit |= HIT_FLAG_DOUBLE_TAP;
        }
        if flags & RENDER_FLAG_HAS_HOVER_OR_ACTIVE_STYLE != 0 {
            hit |= HIT_FLAG_HOVER_OR_ACTIVE;
        }
        // `pointer-events: none` skips hit regions on this node (children that override
        // `pointer-events: auto` keep their own); `inert` suppresses the whole subtree.
        let pointer_events_none = (flags & RENDER_FLAG_HAS_TAP_OR_NAV != 0)
            && tree.style(n.handle).is_some_and(|ls| i32::from(ls.pointer_events()) == 2);
        if hit != 0 && (pointer_events_none || self.in_inert_subtree(n.handle)) {
            hit = 0;
        }
        if hit != 0 {
            self.scene.hit_regions.push(FlatHitRegion {
                rect: border_box,
                node_handle: n.handle,
                flags: hit,
            });
        }

        if flags & RENDER_FLAG_HAS_LOGGING != 0 {
            let intern_raw = |w: &mut FlatOpWriter, s: &str| {
                if s.is_empty() {
                    -1
                } else {
                    w.intern(s)
                }
            };
            let id_str = node.id().to_str().unwrap_or("");
            let mut ve_str = node.tracking_id().to_str().unwrap_or("");
            if ve_str.is_empty() {
                if let Some(v) = node.component_props().get("ve") {
                    ve_str = v.string_value().to_str().unwrap_or("");
                }
            }
            let type_str = node.tracking_type().to_str().unwrap_or("");
            let desc_str = node.tracking_description().to_str().unwrap_or("");
            let id = intern_raw(&mut self.writer, id_str);
            let ve = intern_raw(&mut self.writer, ve_str);
            let tracking_type = intern_raw(&mut self.writer, type_str);
            let tracking_description = intern_raw(&mut self.writer, desc_str);
            self.scene.logged_nodes.push(FlatLoggedNode {
                node_handle: n.handle,
                id,
                ve,
                tracking_type,
                tracking_description,
            });
        }

        if flags & RENDER_FLAG_HAS_ACTIONS != 0 {
            let mask = visibility_mask(node);
            if mask != 0 {
                let id_str = node.id().to_str().unwrap_or("");
                let id = if id_str.is_empty() { -1 } else { self.writer.intern(id_str) };
                self.scene.visibility_nodes.push(FlatVisibilityNode {
                    node_handle: n.handle,
                    rect: border_box,
                    id,
                    mask,
                });
            }
        }

        let is_button = n.node_type == NodeType::Button;
        let merged = i < self.merge_end;
        if is_button {
            // Material's Button merges its content's semantics into its own
            // node (ComponentRegistry.kt:3503-3517 renders the children
            // inside it).
            self.merge_end = self.merge_end.max(n.end);
        }
        if i < self.a11y_hidden_end {
            return;
        }
        if node.a11y_hidden() || node.inert() {
            self.a11y_hidden_end = self.a11y_hidden_end.max(n.end);
            return;
        }
        let has_props = flags & RENDER_FLAG_HAS_A11Y_PROPS != 0;
        let clickable = hit & (HIT_FLAG_TAP_OR_NAV | HIT_FLAG_ACTIONS) != 0;
        if merged && !clickable {
            // Part of the enclosing BUTTON's node; a clickable descendant
            // keeps a node of its own.
            return;
        }
        fn text(v: &protobuf::ProtoStr) -> &str {
            v.to_str().unwrap_or("").trim()
        }
        let heading_level = node.a11y_heading_level();
        let is_semantic_heading = heading_level > 0
            || matches!(
                node.semantic_tag(),
                layout_rust_proto::SemanticTag::H1
                    | layout_rust_proto::SemanticTag::H2
                    | layout_rust_proto::SemanticTag::H3
                    | layout_rust_proto::SemanticTag::H4
                    | layout_rust_proto::SemanticTag::H5
                    | layout_rust_proto::SemanticTag::H6
            );
        let is_semantic_link = matches!(
            node.semantic_tag(),
            layout_rust_proto::SemanticTag::A | layout_rust_proto::SemanticTag::Area
        ) || (n.node_type == NodeType::Text && !node.url().is_empty());
        let mut role = match n.node_type {
            NodeType::Text if is_semantic_heading => A11Y_ROLE_HEADING,
            NodeType::Text if is_semantic_link => A11Y_ROLE_LINK,
            NodeType::Text => A11Y_ROLE_TEXT,
            NodeType::Button if is_semantic_link => A11Y_ROLE_LINK,
            NodeType::Button => A11Y_ROLE_BUTTON,
            NodeType::Image => A11Y_ROLE_IMAGE,
            NodeType::Progress => A11Y_ROLE_PROGRESS,
            NodeType::Checkbox => A11Y_ROLE_CHECKBOX,
            NodeType::Switch => A11Y_ROLE_SWITCH,
            NodeType::Slider => A11Y_ROLE_SLIDER,
            NodeType::RadioButton => A11Y_ROLE_RADIO,
            NodeType::Picker | NodeType::DatePicker => A11Y_ROLE_COMBOBOX,
            _ if is_semantic_link => A11Y_ROLE_LINK,
            _ if clickable => A11Y_ROLE_BUTTON,
            _ => A11Y_ROLE_NONE,
        };
        // AetherHost.kt:2513-2519.
        let role_str = text(node.a11y_role());
        if !role_str.is_empty() {
            if role_str.eq_ignore_ascii_case("button") {
                role = A11Y_ROLE_BUTTON;
            } else if role_str.eq_ignore_ascii_case("link") {
                role = A11Y_ROLE_LINK;
            } else if role_str.eq_ignore_ascii_case("img") || role_str.eq_ignore_ascii_case("image")
            {
                role = A11Y_ROLE_IMAGE;
            } else if role_str.eq_ignore_ascii_case("header")
                || role_str.eq_ignore_ascii_case("heading")
            {
                role = A11Y_ROLE_HEADING;
            } else if role_str.eq_ignore_ascii_case("progressbar") {
                role = A11Y_ROLE_PROGRESS;
            } else if role_str.eq_ignore_ascii_case("tab") {
                role = A11Y_ROLE_TAB;
            } else if role_str.eq_ignore_ascii_case("checkbox") {
                role = A11Y_ROLE_CHECKBOX;
            } else if role_str.eq_ignore_ascii_case("switch") {
                role = A11Y_ROLE_SWITCH;
            } else if role_str.eq_ignore_ascii_case("slider") {
                role = A11Y_ROLE_SLIDER;
            } else if role_str.eq_ignore_ascii_case("radio")
                || role_str.eq_ignore_ascii_case("radiobutton")
            {
                role = A11Y_ROLE_RADIO;
            } else if role_str.eq_ignore_ascii_case("combobox")
                || role_str.eq_ignore_ascii_case("dropdownlist")
            {
                role = A11Y_ROLE_COMBOBOX;
            }
        }
        if role == A11Y_ROLE_NONE && !has_props {
            return;
        }
        let a11y_label = text(node.a11y_label());
        let desc_prop: String;
        let button_shown: String;
        let (label, description) = match n.node_type {
            // ComponentRegistry.kt:1013-1018: `image_alt`, else
            // `a11y_label`, else the `description` prop.
            NodeType::Image => {
                let mut alt = text(node.image_alt());
                if alt.is_empty() {
                    alt = a11y_label;
                }
                if alt.is_empty() {
                    desc_prop = node
                        .component_props()
                        .get("description")
                        .map(|v| v.string_value().to_str().unwrap_or("").trim().to_string())
                        .unwrap_or_default();
                    alt = &desc_prop;
                }
                (alt, "")
            }
            // The shown text stays the node's text; `a11y_label` becomes its
            // contentDescription (AetherHost.kt:2495-2497).
            NodeType::Text | NodeType::Button => {
                let shown: &str = if is_button {
                    button_shown = self.button_text(i);
                    &button_shown
                } else {
                    tree.coalesced_text(n.handle)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| text(node.text_value()))
                };
                if shown.is_empty() {
                    (a11y_label, "")
                } else {
                    (shown, a11y_label)
                }
            }
            NodeType::Checkbox | NodeType::Switch | NodeType::RadioButton | NodeType::Slider => {
                let inline_label = text(node.label());
                let resolved = if !a11y_label.is_empty() { a11y_label } else { inline_label };
                (resolved, "")
            }
            _ => (a11y_label, ""),
        };
        // AetherHost.kt:2570-2573: the test tag is `test_id` only.
        let tag = text(node.test_id());
        let intern = |w: &mut FlatOpWriter, s: &str| if s.is_empty() { -1 } else { w.intern(s) };
        let label = intern(&mut self.writer, label);
        let description = intern(&mut self.writer, description);
        let test_tag = intern(&mut self.writer, tag);
        let mut a11y_flags = 0;
        if clickable {
            a11y_flags |= A11Y_FLAG_CLICKABLE;
        }
        if node.a11y_disabled() || node.disabled() {
            a11y_flags |= A11Y_FLAG_DISABLED;
        }
        if node.a11y_selected() {
            a11y_flags |= A11Y_FLAG_SELECTED;
        }
        if node.a11y_checked() || node.checked() {
            a11y_flags |= A11Y_FLAG_CHECKED;
        }
        if node.has_a11y_expanded() {
            if node.a11y_expanded() {
                a11y_flags |= A11Y_FLAG_EXPANDED;
            } else {
                a11y_flags |= A11Y_FLAG_COLLAPSED;
            }
        }
        match i32::from(node.a11y_live()) {
            1 => a11y_flags |= A11Y_FLAG_LIVE_POLITE,
            2 => a11y_flags |= A11Y_FLAG_LIVE_ASSERTIVE,
            _ => {}
        }
        self.scene.a11y_nodes.push(FlatA11yNode {
            rect: border_box,
            node_handle: n.handle,
            role,
            label,
            test_tag,
            heading_level,
            flags: a11y_flags,
            description,
        });
    }

    /// The text a BUTTON shows: its children's TEXT values, in order and
    /// joined with ", " as merged semantics are, skipping hidden subtrees
    /// and clickable descendants (they keep their own nodes); without
    /// children, its own `text_value` (ComponentRegistry.kt:3504-3517).
    pub(crate) fn button_text(&self, i: usize) -> String {
        let tree = self.req.tree;
        let laid = self.laid;
        let value = |h: NodeHandle| {
            tree.coalesced_text(h)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    tree.node(h)
                        .map(|n| n.text_value().to_str().unwrap_or("").trim().to_string())
                        .unwrap_or_default()
                })
        };
        let end = laid[i].end;
        if end == i + 1 {
            return value(laid[i].handle);
        }
        let mut parts = Vec::new();
        let mut j = i + 1;
        while j < end {
            let h = laid[j].handle;
            let hidden = tree.node(h).map_or(true, |n| n.a11y_hidden());
            let clickable = tree.node(h).is_some_and(|n| {
                let flags = tree.render_flags(h);
                let pointer_events_none = (flags & RENDER_FLAG_HAS_TAP_OR_NAV != 0)
                    && tree.style(h).is_some_and(|ls| i32::from(ls.pointer_events()) == 2);
                !pointer_events_none
                    && tap_render_flags(n, flags)
                        & (RENDER_FLAG_HAS_TAP_OR_NAV | RENDER_FLAG_HAS_ACTIONS)
                        != 0
            });
            if hidden || clickable {
                j = laid[j].end;
                continue;
            }
            if laid[j].node_type == NodeType::Text {
                let v = value(h);
                if !v.is_empty() {
                    parts.push(v);
                }
            }
            j += 1;
        }
        parts.join(", ")
    }
}

// ---------------------------------------------------------------------------
// Shared FFI helpers (JNI `jni_node_tree` and Apple C ABI `c_node_tree`)
// ---------------------------------------------------------------------------

/// Flat-scene array kinds shared by `FlatSceneBridge` (Android) and `FlatScene` (iOS).
pub const FLAT_ARRAY_PAINT_OPS: i32 = 0;
pub const FLAT_ARRAY_GLYPH_RUNS: i32 = 1;
pub const FLAT_ARRAY_GLYPH_IDS: i32 = 2;
/// Floats: interleaved glyph positions, read with `copy_floats`.
pub const FLAT_ARRAY_GLYPH_POSITIONS: i32 = 3;
pub const FLAT_ARRAY_HIT_REGIONS: i32 = 4;
pub const FLAT_ARRAY_A11Y_NODES: i32 = 5;
pub const FLAT_ARRAY_HYBRID_MOUNTS: i32 = 6;
/// The string table, read one entry at a time.
pub const FLAT_ARRAY_STRINGS: i32 = 7;
pub const FLAT_ARRAY_LOGGED_NODES: i32 = 8;
/// Every laid-out node's border box ([`FlatSceneSnapshot::packed_node_bounds`]). Derived from the
/// paint metadata on request, never diffed (so no `FLAT_DIFF_*` bit); read by the layout-bounds
/// conformance tests only.
pub const FLAT_ARRAY_NODE_BOUNDS: i32 = 9;
/// Nodes with lifecycle or visibility triggers ([`FlatSceneSnapshot::packed_visibility_nodes`]).
pub const FLAT_ARRAY_VISIBILITY_NODES: i32 = 10;

pub const FLAT_DIFF_PAINT_OPS: i32 = 1 << FLAT_ARRAY_PAINT_OPS;
pub const FLAT_DIFF_GLYPH_RUNS: i32 = 1 << FLAT_ARRAY_GLYPH_RUNS;
pub const FLAT_DIFF_GLYPH_IDS: i32 = 1 << FLAT_ARRAY_GLYPH_IDS;
pub const FLAT_DIFF_GLYPH_POSITIONS: i32 = 1 << FLAT_ARRAY_GLYPH_POSITIONS;
pub const FLAT_DIFF_HIT_REGIONS: i32 = 1 << FLAT_ARRAY_HIT_REGIONS;
pub const FLAT_DIFF_A11Y_NODES: i32 = 1 << FLAT_ARRAY_A11Y_NODES;
pub const FLAT_DIFF_HYBRID_MOUNTS: i32 = 1 << FLAT_ARRAY_HYBRID_MOUNTS;
pub const FLAT_DIFF_STRINGS: i32 = 1 << FLAT_ARRAY_STRINGS;
pub const FLAT_DIFF_LOGGED_NODES: i32 = 1 << FLAT_ARRAY_LOGGED_NODES;
pub const FLAT_DIFF_VISIBILITY_NODES: i32 = 1 << FLAT_ARRAY_VISIBILITY_NODES;
/// Every diffed array ([`FLAT_ARRAY_NODE_BOUNDS`] is never diffed).
pub const FLAT_DIFF_ALL: i32 = ((1 << 9) - 1) | FLAT_DIFF_VISIBILITY_NODES;

thread_local! {
    /// The fallback bits of this thread's last flat-scene build that returned 0,
    /// or 0 after one that built a scene.
    pub(crate) static LAST_FLAT_SCENE_FALLBACK: Cell<u32> = const { Cell::new(0) };
}

/// Records the fallback bits for the calling thread's last flat-scene build.
#[inline]
pub fn set_last_flat_scene_fallback(reasons: u32) {
    LAST_FLAT_SCENE_FALLBACK.with(|c| c.set(reasons));
}

/// Returns the fallback bits recorded for the calling thread's last flat-scene build.
#[inline]
pub fn last_flat_scene_fallback() -> u32 {
    LAST_FLAT_SCENE_FALLBACK.with(Cell::get)
}

/// Heap-allocated `Arc<FlatSceneSnapshot>` handed out as an opaque `i64` pointer across FFI.
pub type SceneArc = Arc<FlatSceneSnapshot>;

/// Dereferences an opaque FFI scene pointer created via `Box::into_raw(Box::new(scene))`.
///
/// # Safety
/// `ptr` must be 0 or a live pointer returned by `upb_build_flat_scene` / `c_upb_build_flat_scene`.
#[inline]
pub unsafe fn flat_scene_ref<'a>(ptr: i64) -> Option<&'a FlatSceneSnapshot> {
    if ptr == 0 {
        return None;
    }
    Some(unsafe { &**(ptr as *const SceneArc) })
}

/// Returns the `i32` slice (borrowed or packed on demand) for `kind` (`FLAT_ARRAY_*`), or `None`
/// for float/string/unknown array kinds.
pub fn flat_scene_ints(
    scene: &FlatSceneSnapshot,
    kind: i32,
) -> Option<std::borrow::Cow<'_, [i32]>> {
    use std::borrow::Cow;
    Some(match kind {
        FLAT_ARRAY_PAINT_OPS => Cow::Borrowed(&scene.paint_ops[..]),
        FLAT_ARRAY_GLYPH_RUNS => Cow::Borrowed(&scene.glyph_runs[..]),
        FLAT_ARRAY_GLYPH_IDS => Cow::Borrowed(&scene.glyph_ids[..]),
        FLAT_ARRAY_HIT_REGIONS => Cow::Owned(scene.packed_hit_regions()),
        FLAT_ARRAY_A11Y_NODES => Cow::Owned(scene.packed_a11y_nodes()),
        FLAT_ARRAY_HYBRID_MOUNTS => Cow::Owned(scene.packed_hybrid_mounts()),
        FLAT_ARRAY_LOGGED_NODES => Cow::Owned(scene.packed_logged_nodes()),
        FLAT_ARRAY_NODE_BOUNDS => Cow::Owned(scene.packed_node_bounds()),
        FLAT_ARRAY_VISIBILITY_NODES => Cow::Owned(scene.packed_visibility_nodes()),
        _ => return None,
    })
}

/// Builds, or returns the cached, scene of `item` against `viewport`'s published tree; the error
/// is the fallback bits.
#[allow(clippy::too_many_arguments)]
pub fn viewport_flat_scene(
    viewport: &crate::AetherHostState,
    viewport_key: i64,
    item: i64,
    width_px: i32,
    density: f32,
    font_scale: f32,
    is_rtl: bool,
    dark: bool,
    native_text_parity: bool,
    active_handle: i64,
) -> Result<Arc<FlatSceneSnapshot>, u32> {
    use crate::flat_paint::{CoreColorTokens, NoColorTokens};
    struct HeldTokens<'a> {
        resolver: &'a crate::token_resolver::CoreTokenResolver,
        theme: Option<&'a std::collections::HashMap<String, String>>,
    }
    impl crate::computed::DimensionTokens for HeldTokens<'_> {
        fn dimension(&self, key: &str) -> Option<f32> {
            crate::token_resolver::resolve_dimension_token_key(key, Some(self.resolver), self.theme)
        }
    }
    let tree_guard = viewport.render_tree.load();
    let Some(tree) = tree_guard.as_ref() else {
        return Err(SCENE_FALLBACK_STALE);
    };
    let item = if item == INVALID_NODE_HANDLE { tree.root() } else { item };
    let env = LayoutEnv::from_viewport(viewport);
    let resolver = match crate::token_resolver::GLOBAL_TOKEN_RESOLVER.read() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    let lock_theme = || match viewport.active_theme.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    let lookup_tokens = HeldTokens { resolver: &resolver, theme: None };
    let token_key = |theme_fp: u64| resolver.generation() ^ theme_fp;
    let lookup_theme = theme_fingerprint(Some(&*lock_theme()));
    let lookup = FlatSceneRequest {
        tree,
        item,
        width_px,
        density,
        font_scale,
        is_rtl,
        dark,
        native_text_parity,
        active_handle,
        viewport_key,
        env: &env,
        tokens: &lookup_tokens,
        token_generation: token_key(lookup_theme),
        colors: &NoColorTokens,
        theme: lookup_theme,
        cache: Some(&*viewport.flex_solve_cache),
        cache_scene: true,
        tree_is_current: true,
    };
    if let Some(hit) = lookup_flat_scene(&lookup) {
        return hit.map_err(|f| f.reasons);
    }
    let theme = lock_theme().clone();
    let theme_fp = theme_fingerprint(Some(&theme));
    let tokens = HeldTokens { resolver: &resolver, theme: Some(&theme) };
    let colors = CoreColorTokens::new(&resolver, Some(&theme));
    let tree_is_current =
        viewport.render_tree.load().as_ref().is_some_and(|t| std::ptr::eq(&**t, &**tree));
    let request = FlatSceneRequest {
        tokens: &tokens,
        token_generation: token_key(theme_fp),
        colors: &colors,
        theme: theme_fp,
        tree_is_current,
        ..lookup
    };
    build_flat_scene(&request).map_err(|f| f.reasons)
}

/// Measures the height in device pixels of each list item in `items` at `width_px` against
/// `viewport`'s published tree, writing the measured height (or `-1` if an item cannot be laid
/// out flat) into `out_heights`. Returns the number of items that succeeded (`height >= 0`).
#[allow(clippy::too_many_arguments)]
pub fn viewport_measure_eager_row_heights(
    viewport: &crate::AetherHostState,
    viewport_key: i64,
    items: &[NodeHandle],
    width_px: i32,
    density: f32,
    font_scale: f32,
    is_rtl: bool,
    dark: bool,
    native_text_parity: bool,
    out_heights: &mut [i32],
) -> usize {
    struct HeldTokens<'a> {
        resolver: &'a crate::token_resolver::CoreTokenResolver,
        theme: Option<&'a std::collections::HashMap<String, String>>,
    }
    impl DimensionTokens for HeldTokens<'_> {
        fn dimension(&self, key: &str) -> Option<f32> {
            crate::token_resolver::resolve_dimension_token_key(key, Some(self.resolver), self.theme)
        }
    }

    let count = items.len().min(out_heights.len());
    if count == 0 {
        return 0;
    }
    let tree_guard = viewport.render_tree.load();
    let Some(tree) = tree_guard.as_ref() else {
        out_heights[..count].fill(-1);
        return 0;
    };
    if width_px <= 0
        || !(density > 0.0 && density.is_finite())
        || !(font_scale > 0.0 && font_scale.is_finite())
    {
        out_heights[..count].fill(-1);
        return 0;
    }

    let mut env = LayoutEnv::from_viewport(viewport);
    env.fast_text_ctx = Some(FastTextSolveContext {
        viewport_key,
        density_bits: density.to_bits(),
        font_scale_bits: font_scale.to_bits(),
        native_text_parity,
    });
    env.root_direction = if is_rtl { TextDirection::Rtl } else { TextDirection::Ltr };

    let resolver = match crate::token_resolver::GLOBAL_TOKEN_RESOLVER.read() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    let theme = match viewport.active_theme.lock() {
        Ok(guard) => guard.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    };
    let theme_fp = theme_fingerprint(Some(&theme));
    let token_gen = resolver.generation() ^ theme_fp;
    let tokens = HeldTokens {
        resolver: &resolver,
        theme: if theme.is_empty() { None } else { Some(&theme) },
    };
    let tree_is_current =
        viewport.render_tree.load().as_ref().is_some_and(|t| std::ptr::eq(&**t, &**tree));
    let cache = Some(&*viewport.flex_solve_cache)
        .filter(|_| !solve_cache_disabled())
        .filter(|c| c.sync_reader(tree, &env, token_gen, tree_is_current));

    let width_dp = width_px as f32 / density;
    let item_input = flat_item_input(width_dp);
    let ctx = FlatLayoutCtx {
        tree,
        env: &env,
        tokens: &tokens,
        token_generation: token_gen,
        cache,
        fallback: Cell::new(0),
        headless: false,
        image_size_dp: None,
        layout_memo: Default::default(),
    };

    let resolve_fixed_dp = |d: layout_rust_proto::DimensionValueView<'_>| -> Option<f32> {
        if d.has_auto() && d.auto() {
            return None;
        }
        let key = d.token_key().to_str().unwrap_or("");
        if !key.is_empty() {
            return tokens.dimension(key).filter(|v| v.is_finite());
        }
        if d.has_percentage() {
            None
        } else if d.has_vw() {
            let v = d.vw() * env.viewport.width;
            v.is_finite().then_some(v)
        } else if d.has_vh() {
            let v = d.vh() * env.viewport.height;
            v.is_finite().then_some(v)
        } else if d.has_dp() {
            let v = d.dp();
            v.is_finite().then_some(v)
        } else {
            None
        }
    };

    let check_fixed_height_px = |ls: layout_rust_proto::LayoutStyleView<'_>| -> Option<i32> {
        if !matches!(
            ls.display(),
            layout_rust_proto::CssDisplay::Unspecified
                | layout_rust_proto::CssDisplay::Flex
                | layout_rust_proto::CssDisplay::InlineFlex
                | layout_rust_proto::CssDisplay::Block
                | layout_rust_proto::CssDisplay::FlowRoot
                | layout_rust_proto::CssDisplay::Grid
                | layout_rust_proto::CssDisplay::InlineGrid
        ) || matches!(
            ls.position(),
            layout_rust_proto::PositionType::Absolute | layout_rust_proto::PositionType::Fixed
        ) || ls.box_sizing() == layout_rust_proto::BoxSizing::ContentBox
            || (ls.aspect_ratio().is_finite() && ls.aspect_ratio() > 0.0)
            || ls.has_flex_basis()
            || (ls.has_margin() && (ls.margin().has_top() || ls.margin().has_bottom()))
            || ls.has_border()
            || ls.has_border_sides()
            || (ls.has_padding() && (ls.padding().has_top() || ls.padding().has_bottom()))
            || !ls.has_height()
        {
            return None;
        }
        let mut h_dp = resolve_fixed_dp(ls.height())?;
        if ls.has_min_height() {
            h_dp = h_dp.max(resolve_fixed_dp(ls.min_height())?);
        }
        if ls.has_max_height() {
            h_dp = h_dp.min(resolve_fixed_dp(ls.max_height())?);
        }
        Some(((h_dp.max(0.0) * density).round() as i32).max(0))
    };

    let style_table = crate::token_resolver::GLOBAL_STYLE_TABLE.read().ok();
    let mut cached_style_height: Option<(u32, Option<i32>)> = None;

    let mut measured = 0usize;
    for (idx, &raw_item) in items[..count].iter().enumerate() {
        let item = if raw_item == INVALID_NODE_HANDLE { tree.root() } else { raw_item };
        let Some(node) = tree.node(item) else {
            out_heights[idx] = -1;
            continue;
        };
        if tree.subtree_flat_mode(item) == FLAT_COMPOSE {
            out_heights[idx] = -1;
            continue;
        }

        // Fast Path A: explicit fixed height on the item root without vertical margin or
        // content-box vertical padding/border.
        let is_container_root = node.r#type() == NodeType::Stack
            || (node.r#type() == NodeType::Box
                && matches!(
                    node.semantic_tag(),
                    layout_rust_proto::SemanticTag::Unspecified
                        | layout_rust_proto::SemanticTag::Div
                ));
        if !tree.is_hidden(item) && is_container_root && tree.parent(item) != INVALID_NODE_HANDLE {
            let fixed_h_px = if !node.has_layout_style() && node.style() != 0 {
                let style_id = node.style();
                match cached_style_height {
                    Some((cached_id, cached_res)) if cached_id == style_id => cached_res,
                    _ => {
                        let res = style_table
                            .as_deref()
                            .and_then(|t| t.materialize(style_id, 0))
                            .and_then(|arc| check_fixed_height_px(arc.as_view()));
                        cached_style_height = Some((style_id, res));
                        res
                    }
                }
            } else {
                let resolved = crate::token_resolver::resolved_style(node);
                check_fixed_height_px(resolved.view())
            };
            if let Some(h_px) = fixed_h_px {
                out_heights[idx] = h_px;
                measured += 1;
                continue;
            }
        }

        // Fast Path B: already-cached FlatSceneSnapshot or recorded downgrade.
        if let Some(c) = cache {
            let key = FlatSceneKey {
                item,
                width_px,
                density_bits: density.to_bits(),
                font_scale_bits: font_scale.to_bits(),
                is_rtl,
                dark,
                native_text_parity,
                active_handle: INVALID_NODE_HANDLE,
                theme: theme_fp,
            };
            if let Some(scene) = c.flat_scene(tree, &env, token_gen, &key) {
                out_heights[idx] = scene.height_px;
                measured += 1;
                continue;
            }
            if c.flat_downgrade(tree, &env, token_gen, item) != 0 {
                out_heights[idx] = -1;
                continue;
            }
        }

        // Fast Path C: layout-only solve of the item wrapper without running Flattener.
        ctx.fallback.set(0);
        let root = if tree.parent(item) == INVALID_NODE_HANDLE {
            subtree_wrapper_handle(item)
        } else {
            item_wrapper_handle(item)
        };
        match ctx.solve(root, &item_input) {
            Some((_, solved)) if !ctx.failed() => {
                out_heights[idx] = ((solved.header.size.height * density).round() as i32).max(0);
                measured += 1;
            }
            _ => {
                out_heights[idx] = -1;
            }
        }
    }
    measured
}

/// Bitmask (`1 << FLAT_ARRAY_*`) of arrays that differ between `prev` and `next`.
pub fn flat_scene_diff_mask_refs(prev: &FlatSceneSnapshot, next: &FlatSceneSnapshot) -> i32 {
    if std::ptr::eq(prev, next) {
        return 0;
    }
    if next.patched_from_ptr != 0
        && next.patched_from_ptr == (prev as *const FlatSceneSnapshot as usize)
    {
        return next.patched_diff_mask as i32;
    }
    let mut mask: i32 = 0;
    if prev.paint_ops != next.paint_ops {
        mask |= FLAT_DIFF_PAINT_OPS;
    }
    if prev.glyph_runs != next.glyph_runs {
        mask |= FLAT_DIFF_GLYPH_RUNS;
    }
    if prev.glyph_ids != next.glyph_ids {
        mask |= FLAT_DIFF_GLYPH_IDS;
    }
    if prev.glyph_positions != next.glyph_positions {
        mask |= FLAT_DIFF_GLYPH_POSITIONS;
    }
    if prev.hit_regions != next.hit_regions {
        mask |= FLAT_DIFF_HIT_REGIONS;
    }
    if prev.a11y_nodes != next.a11y_nodes {
        mask |= FLAT_DIFF_A11Y_NODES;
    }
    if prev.hybrid_mounts != next.hybrid_mounts {
        mask |= FLAT_DIFF_HYBRID_MOUNTS;
    }
    if prev.strings != next.strings {
        mask |= FLAT_DIFF_STRINGS;
    }
    if prev.logged_nodes != next.logged_nodes {
        mask |= FLAT_DIFF_LOGGED_NODES;
    }
    if prev.visibility_nodes != next.visibility_nodes {
        mask |= FLAT_DIFF_VISIBILITY_NODES;
    }
    mask
}

/// Bitmask (`1 << i` for `i < 64`) of string-table entries in `next` that differ from `prev` at
/// the same index, or `-1` when `next` has more than 64 strings.
pub fn flat_scene_changed_strings_mask_refs(
    prev: &FlatSceneSnapshot,
    next: &FlatSceneSnapshot,
) -> i64 {
    if std::ptr::eq(prev, next) {
        return 0;
    }
    if next.patched_from_ptr != 0
        && next.patched_from_ptr == (prev as *const FlatSceneSnapshot as usize)
    {
        return next.patched_strings_mask;
    }
    if next.strings.len() > 64 {
        return -1;
    }
    let mut mask: u64 = 0;
    for (i, s) in next.strings.iter().enumerate() {
        if prev.strings.get(i) != Some(s) {
            mask |= 1u64 << i;
        }
    }
    mask as i64
}

/// Non-zero 64-bit FNV-1a content hash of entry `index` in `scene.strings`, or 0 if out of bounds.
pub fn flat_scene_string_hash(scene: &FlatSceneSnapshot, index: i32) -> i64 {
    let Some(s) = usize::try_from(index).ok().and_then(|i| scene.strings.get(i)) else {
        return 0;
    };
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ (s.len() as u64);
    for &b in s.as_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    if h == 0 {
        1
    } else {
        h as i64
    }
}

/// Element length of `kind` (`FLAT_ARRAY_*`) in `scene`, or `-1` for an unknown kind.
pub fn flat_scene_array_length(scene: &FlatSceneSnapshot, kind: i32) -> i32 {
    let len = match kind {
        FLAT_ARRAY_GLYPH_POSITIONS => scene.glyph_positions.len(),
        FLAT_ARRAY_STRINGS => scene.strings.len(),
        FLAT_ARRAY_HIT_REGIONS => scene.hit_regions.len() * INTS_PER_HIT_REGION,
        FLAT_ARRAY_A11Y_NODES => scene.a11y_nodes.len() * INTS_PER_A11Y_NODE,
        FLAT_ARRAY_HYBRID_MOUNTS => scene.hybrid_mounts.len() * INTS_PER_HYBRID_MOUNT,
        FLAT_ARRAY_LOGGED_NODES => scene.logged_nodes.len() * INTS_PER_LOGGED_NODE,
        FLAT_ARRAY_VISIBILITY_NODES => scene.visibility_nodes.len() * INTS_PER_VISIBILITY_NODE,
        FLAT_ARRAY_NODE_BOUNDS => {
            scene.paint_meta.as_deref().map_or(0, |m| m.nodes.len() * INTS_PER_NODE_BOUNDS)
        }
        FLAT_ARRAY_PAINT_OPS => scene.paint_ops.len(),
        FLAT_ARRAY_GLYPH_RUNS => scene.glyph_runs.len(),
        FLAT_ARRAY_GLYPH_IDS => scene.glyph_ids.len(),
        _ => return -1,
    };
    i32::try_from(len).unwrap_or(-1)
}

/// Packs the 4-word metadata array returned by `build_and_diff_flat_scene` and
/// `diff_and_swap_flat_scene`.
#[inline]
pub fn flat_scene_pack_meta(
    scene: &FlatSceneSnapshot,
    diff_mask: i32,
    strings_mask: i64,
) -> [i64; 4] {
    [
        ((scene.width_px as i64) << 32) | ((scene.height_px as u32) as i64),
        ((diff_mask as u32) as i64) | ((scene.strings.len() as i64) << 32),
        strings_mask,
        ((scene.a11y_nodes.len() * INTS_PER_A11Y_NODE) as i64)
            | (((scene.tree_revision as u32) as i64) << 32),
    ]
}
