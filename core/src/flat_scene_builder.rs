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

//! Flat-canvas scene builder, archetype scene caching, and surgical in-place patching.

use super::*;

// ---------------------------------------------------------------------------
// Scene build
// ---------------------------------------------------------------------------

/// What [`build_flat_scene`] builds and against what.
pub struct FlatSceneRequest<'a> {
    pub tree: &'a UpbNodeTree,
    /// The list item's root node.
    pub item: NodeHandle,
    /// The list's width in device pixels; the item is laid out at
    /// `width_px / density` dp with an open height.
    pub width_px: i32,
    pub density: f32,
    pub font_scale: f32,
    pub is_rtl: bool,
    pub dark: bool,
    /// `PerfFlags.androidNativeTextParity`: unstyled text takes Android's native metrics
    /// (font padding, no `1.4em` default line height), as on the Compose path; see
    /// [`fast_text::TYPO_FLAG_ANDROID_NATIVE_TEXT_PARITY`]. Laid out and drawn alike.
    pub native_text_parity: bool,
    /// The touched node when the item is drawn pressed, or
    /// `INVALID_NODE_HANDLE`. Every node with an active style on the path
    /// from it up to `item` is drawn with that style (each one observes the
    /// press on Android); see [`pressed_root`] for the cache key.
    pub active_handle: NodeHandle,
    /// The FastText node-cache key (the viewport handle on Android).
    pub viewport_key: i64,
    /// The `sys.*` environment. Its `fast_text_ctx` and `root_direction` are
    /// replaced from the fields above.
    pub env: &'a LayoutEnv,
    pub tokens: &'a dyn DimensionTokens,
    pub token_generation: u64,
    pub colors: &'a dyn ColorTokens,
    /// [`theme_fingerprint`] of the theme variables `colors` reads.
    pub theme: u64,
    pub cache: Option<&'a SolveCache>,
    /// Whether to look the scene up in, and store it into, `cache`'s scene
    /// table. Solves are cached either way.
    pub cache_scene: bool,
    /// Whether `tree` is still the published tree. A build on a replaced
    /// tree uses the cache only if it still describes that tree, and never
    /// starts it over.
    pub tree_is_current: bool,
}

/// Fallback bits that mark an item as downgraded: the classifier let it
/// through, but the scene builder cannot draw it. Deterministic for a tree
/// revision, environment and font set, so they are remembered.
/// (`FLAT_REASON_GESTURE`: a hybrid leaf in an `inert` subtree; `FLAT_REASON_TRANSFORM`: an
/// interactive transformed subtree.)
pub(crate) const DOWNGRADE_REASONS: u32 = FLAT_REASON_CLIENT_TEXT
    | SCENE_FALLBACK_PAINT
    | SCENE_FALLBACK_LAYOUT
    | FLAT_REASON_GESTURE
    | FLAT_REASON_TRANSFORM;

/// An order-independent fingerprint of a viewport's theme variables, for
/// [`FlatSceneRequest::theme`]: 0 when there are none.
pub fn theme_fingerprint(theme: Option<&std::collections::HashMap<String, String>>) -> u64 {
    use std::hash::{Hash, Hasher};
    let Some(theme) = theme else { return 0 };
    theme.iter().fold(0u64, |acc, (k, v)| {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        k.hash(&mut h);
        v.hash(&mut h);
        acc.wrapping_add(h.finish())
    })
}

/// The node whose press a scene draws, for the cache key: the deepest node
/// with an active style at or above `handle` within `item`, or
/// `INVALID_NODE_HANDLE` when there is none (the press changes nothing) or
/// `handle` is not in `item`.
pub fn pressed_root(tree: &UpbNodeTree, item: NodeHandle, handle: NodeHandle) -> NodeHandle {
    let mut found = INVALID_NODE_HANDLE;
    let mut h = handle;
    while h != INVALID_NODE_HANDLE && tree.node(h).is_some() {
        if found == INVALID_NODE_HANDLE && active_style_of(tree, h) != INVALID_NODE_HANDLE {
            found = h;
        }
        if h == item {
            return found;
        }
        h = tree.parent(h);
    }
    INVALID_NODE_HANDLE
}

/// What [`build_flat_scene`] and [`lookup_flat_scene`] derive from a request
/// before building.
pub(crate) struct Prepared<'r> {
    pub(crate) env: std::borrow::Cow<'r, LayoutEnv>,
    /// The cache, when enabled and describing the request's tree.
    pub(crate) cache: Option<&'r SolveCache>,
    pub(crate) key: FlatSceneKey,
}

pub(crate) fn prepare<'r>(
    req: &'r FlatSceneRequest<'_>,
) -> Result<Prepared<'r>, FlatSceneFallback> {
    let fallback = |reasons: u32| FlatSceneFallback { reasons, detail: "" };
    let tree = req.tree;
    if tree.node(req.item).is_none() {
        return Err(fallback(SCENE_FALLBACK_STALE));
    }
    if tree.subtree_flat_mode(req.item) == FLAT_COMPOSE {
        return Err(fallback(SCENE_FALLBACK_NOT_FLAT | tree.subtree_flat_reasons(req.item)));
    }
    if req.width_px <= 0
        || !(req.density > 0.0 && req.density.is_finite())
        || !(req.font_scale > 0.0 && req.font_scale.is_finite())
    {
        return Err(fallback(SCENE_FALLBACK_LAYOUT));
    }
    // A pending SUSPENSE keeps its content mounted (hidden) while its
    // suspension sources load (README.md §7 rule 4d); only the host's node
    // renderers do that, so its subtree is left to them until it settles.
    if !req.env.pending_suspense.is_empty()
        && subtree_has_pending_suspense(tree, req.item, &req.env.pending_suspense)
    {
        return Err(fallback(SCENE_FALLBACK_LAYOUT));
    }

    let ft = FastTextSolveContext {
        viewport_key: req.viewport_key,
        density_bits: req.density.to_bits(),
        font_scale_bits: req.font_scale.to_bits(),
        native_text_parity: req.native_text_parity,
    };
    let direction = if req.is_rtl { TextDirection::Rtl } else { TextDirection::Ltr };
    let env = if req.env.fast_text_ctx == Some(ft) && req.env.root_direction == direction {
        std::borrow::Cow::Borrowed(req.env)
    } else {
        std::borrow::Cow::Owned(LayoutEnv {
            fast_text_ctx: Some(ft),
            root_direction: direction,
            ..req.env.clone()
        })
    };
    let cache = req
        .cache
        .filter(|_| !solve_cache_disabled())
        .filter(|c| c.sync_reader(tree, &env, req.token_generation, req.tree_is_current));
    let key = FlatSceneKey {
        item: req.item,
        width_px: req.width_px,
        density_bits: req.density.to_bits(),
        font_scale_bits: req.font_scale.to_bits(),
        is_rtl: req.is_rtl,
        dark: req.dark,
        native_text_parity: req.native_text_parity,
        active_handle: pressed_root(tree, req.item, req.active_handle),
        theme: req.theme,
    };
    Ok(Prepared { env, cache, key })
}

/// Whether `item` or a node under it is a `SUSPENSE` listed in `pending`.
fn subtree_has_pending_suspense(tree: &UpbNodeTree, item: NodeHandle, pending: &[String]) -> bool {
    let mut stack = vec![item];
    while let Some(h) = stack.pop() {
        let Some(n) = tree.node(h) else { continue };
        if n.r#type() == NodeType::Suspense {
            let id = n.id().to_str().unwrap_or("");
            if !id.is_empty() && pending.iter().any(|p| p == id) {
                return true;
            }
        }
        stack.extend((0..tree.child_count(h)).map(|i| tree.child(h, i)));
    }
    false
}

/// The stored scene of `p`, or the item's recorded downgrade.
pub(crate) fn lookup_prepared(
    req: &FlatSceneRequest<'_>,
    p: &Prepared<'_>,
) -> Option<Result<Arc<FlatSceneSnapshot>, FlatSceneFallback>> {
    if !req.cache_scene {
        return None;
    }
    let c = p.cache?;
    if let Some(scene) = c.flat_scene(req.tree, &p.env, req.token_generation, &p.key) {
        return Some(Ok(scene));
    }
    let reasons = c.flat_downgrade(req.tree, &p.env, req.token_generation, req.item);
    if reasons != 0 {
        return Some(Err(FlatSceneFallback { reasons, detail: "" }));
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct ArchetypeFlatSceneKey {
    pub(crate) archetype_id: u64,
    pub(crate) token_generation: u64,
    pub(crate) font_epoch: u64,
    pub(crate) viewport_w_bits: u32,
    pub(crate) viewport_h_bits: u32,
    pub(crate) key: FlatSceneKey,
}

pub(crate) const ARCHETYPE_FLAT_SCENE_CAPACITY: usize = 64;

pub(crate) static ARCHETYPE_FLAT_SCENE_CACHE: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<ArchetypeFlatSceneKey, Arc<FlatSceneSnapshot>>>,
> = std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));

/// Clears the cross-viewport archetype [`FlatSceneSnapshot`] cache.
pub(crate) fn clear_archetype_flat_scene_cache() {
    if let Ok(mut guard) = ARCHETYPE_FLAT_SCENE_CACHE.lock() {
        guard.clear();
    }
}

/// The cached outcome of `req` without building: `Some(Ok)` for a stored
/// scene, `Some(Err)` for an item that cannot be drawn flat (invalid
/// request, not classified flat, or downgraded), `None` when it must be
/// built. `req.colors` and `req.tokens` are not read, so a host can call it
/// before copying the theme.
pub fn lookup_flat_scene(
    req: &FlatSceneRequest<'_>,
) -> Option<Result<Arc<FlatSceneSnapshot>, FlatSceneFallback>> {
    match prepare(req) {
        Ok(p) => lookup_prepared(req, &p),
        Err(f) => Some(Err(f)),
    }
}

/// Builds (or returns the cached) scene of a `FLAT_PURE` or `FLAT_HYBRID`
/// list item. Must run entirely on one thread; see the module comment.
pub fn build_flat_scene(
    req: &FlatSceneRequest<'_>,
) -> Result<Arc<FlatSceneSnapshot>, FlatSceneFallback> {
    let p = prepare(req)?;
    if let Some(hit) = lookup_prepared(req, &p) {
        return hit;
    }
    let tree = req.tree;
    let active = p.key.active_handle;
    let arch_id = tree.archetype_id();
    let arch_key = if req.cache_scene
        && arch_id != 0
        && tree.revision() == 0
        && req.item == tree.root()
        && active == INVALID_NODE_HANDLE
        && p.env.active_route.is_none()
        && p.env.errored_boundaries.is_empty()
        && p.env.pending_suspense.is_empty()
        && !solve_cache_disabled()
    {
        Some(ArchetypeFlatSceneKey {
            archetype_id: arch_id,
            token_generation: req.token_generation,
            font_epoch: crate::fast_text::font_epoch(),
            viewport_w_bits: p.env.viewport.width.to_bits(),
            viewport_h_bits: p.env.viewport.height.to_bits(),
            key: FlatSceneKey { item: rebind_handle(p.key.item, 0), ..p.key },
        })
    } else {
        None
    };
    if let Some(ref ak) = arch_key {
        if let Some(cached) =
            ARCHETYPE_FLAT_SCENE_CACHE.lock().ok().and_then(|g| g.get(ak).cloned())
        {
            let scene = Arc::new(cached.rebind_generation(tree.generation()));
            if let Some(c) = p.cache {
                c.store_flat_scene(tree, &p.env, req.token_generation, p.key, scene.clone());
            }
            return Ok(scene);
        }
    }
    match build_scene(req, &p.env, p.cache, active, &p.key) {
        Ok(scene) => {
            if req.cache_scene {
                if let Some(c) = p.cache {
                    c.store_flat_scene(tree, &p.env, req.token_generation, p.key, scene.clone());
                }
                if let Some(ak) = arch_key {
                    if let Ok(mut guard) = ARCHETYPE_FLAT_SCENE_CACHE.lock() {
                        if guard.len() >= ARCHETYPE_FLAT_SCENE_CAPACITY {
                            guard.clear();
                        }
                        guard.insert(ak, scene.clone());
                    }
                }
            }
            Ok(scene)
        }
        Err(f) => {
            // An active-style build that fails leaves the normal scene in
            // place, so only normal builds mark the item.
            if req.cache_scene
                && active == INVALID_NODE_HANDLE
                && f.reasons & DOWNGRADE_REASONS != 0
            {
                if let Some(c) = p.cache {
                    c.record_flat_downgrade(
                        tree,
                        &p.env,
                        req.token_generation,
                        req.item,
                        f.reasons,
                    );
                }
            }
            Err(f)
        }
    }
}

pub(crate) fn is_sole_string_ref(
    scene: &FlatSceneSnapshot,
    a11y_idx: usize,
    str_idx: i32,
    has_svg_or_image: bool,
) -> bool {
    for (idx, a) in scene.a11y_nodes.iter().enumerate() {
        if (idx != a11y_idx && a.label == str_idx)
            || a.description == str_idx
            || a.test_tag == str_idx
        {
            return false;
        }
    }
    if scene.visibility_nodes.iter().any(|v| v.id == str_idx) {
        return false;
    }
    for l in &scene.logged_nodes {
        if l.id == str_idx
            || l.ve == str_idx
            || l.tracking_type == str_idx
            || l.tracking_description == str_idx
        {
            return false;
        }
    }
    if has_svg_or_image {
        let ops = &scene.paint_ops;
        let mut pos = 0usize;
        while pos < ops.len() {
            let header = ops[pos] as u32;
            let opcode = (header & 0xFFFF) as u16;
            let words = (header >> 16) as usize;
            if words == 0 || pos + words > ops.len() {
                break;
            }
            if (opcode == crate::flat_ops::OP_DRAW_SVG_PATH
                || opcode == crate::flat_ops::OP_DRAW_IMAGE_SLOT)
                && words > 9
                && ops[pos + 9] == str_idx
            {
                return false;
            }
            // An icon's name is interned like any other string (a label "share" and an icon
            // "share" share one entry).
            if opcode == crate::flat_ops::OP_DRAW_ICON_SLOT && words > 5 && ops[pos + 5] == str_idx
            {
                return false;
            }
            pos += words;
        }
    }
    true
}

/// Attempts to patch `prev` in place for `req.tree` when only a subset of
/// nodes changed paint, text, or layout bounds.
pub(crate) fn try_patch_flat_scene_in_place(
    req: &FlatSceneRequest<'_>,
    prev: &Arc<FlatSceneSnapshot>,
    laid_opt: Option<(&[LaidOut], Size<f32>)>,
    active: NodeHandle,
) -> Option<FlatSceneSnapshot> {
    if active != INVALID_NODE_HANDLE {
        return None;
    }
    let meta = prev.paint_meta.as_ref()?;
    if meta.has_hybrids || meta.nodes.is_empty() {
        return None;
    }
    let tree = req.tree;
    if prev.tree_generation != tree.generation() || prev.width_px != req.width_px {
        return None;
    }
    // A transform's matrix depends on its node's box and maps its descendants' accessibility and
    // visibility rects, which the patch moves untransformed: rebuild.
    if ops_contain(&prev.paint_ops, crate::flat_ops::OP_PUSH_TRANSFORM_2D) {
        return None;
    }
    if let Some((laid, solved_size)) = laid_opt {
        if laid.len() != meta.nodes.len() {
            return None;
        }
        let height_px = (solved_size.height * req.density).round() as i32;
        if height_px != prev.height_px {
            return None;
        }
    }

    // A BUTTON merges its content's semantics into its own a11y node (`Flattener::button_text`),
    // which this patch does not recompute: an edit inside a button's subtree rebuilds. Edits
    // elsewhere in a scene with buttons patch as usual.
    let mut in_button = vec![false; meta.nodes.len()];
    if meta.has_buttons {
        let mut button_end = 0usize;
        for (i, n) in meta.nodes.iter().enumerate() {
            if n.node_type == NodeType::Button {
                button_end = button_end.max(n.end as usize);
            }
            if i < button_end {
                in_button[i] = true;
            }
        }
    }
    // Cloned on the first node that actually needs a write, so a patch that declines (or finds
    // nothing to change) does not copy the whole scene first.
    let mut scene_slot: Option<FlatSceneSnapshot> = None;
    let mut new_nodes = meta.nodes.clone();
    let mut diff_mask: i32 = 0;
    let mut strings_mask: i64 = 0;
    let paint_env = PaintEnv { density: req.density, dark: req.dark, colors: req.colors };
    let snap = |rect: [f32; 4]| -> RectPx {
        let d = req.density;
        let [x, y, w, h] = rect;
        [(x * d).round(), (y * d).round(), ((x + w) * d).round(), ((y + h) * d).round()]
    };
    let mut tmp = FlatOpWriter::new();

    for i in 0..new_nodes.len() {
        let (new_rect, new_insets, new_border_box, new_content_box) =
            if let Some((laid, _)) = laid_opt {
                let n = &laid[i];
                if n.handle != new_nodes[i].handle
                    || n.node_type != new_nodes[i].node_type
                    || n.rtl != new_nodes[i].rtl
                    || n.end != new_nodes[i].end as usize
                {
                    return None;
                }
                if n.rect == new_nodes[i].rect && n.insets == new_nodes[i].insets {
                    (
                        new_nodes[i].rect,
                        new_nodes[i].insets,
                        new_nodes[i].border_box,
                        new_nodes[i].content_box,
                    )
                } else {
                    let bb = snap(n.rect);
                    let [l, t, r, b] = n.insets;
                    let cb = snap([
                        n.rect[0] + l,
                        n.rect[1] + t,
                        (n.rect[2] - l - r).max(0.0),
                        (n.rect[3] - t - b).max(0.0),
                    ]);
                    (n.rect, n.insets, bb, cb)
                }
            } else {
                (
                    new_nodes[i].rect,
                    new_nodes[i].insets,
                    new_nodes[i].border_box,
                    new_nodes[i].content_box,
                )
            };

        let handle = new_nodes[i].handle;
        let cur_ptrs = tree.slot_raw_ptrs(handle);
        if cur_ptrs == (0, 0) {
            return None;
        }
        let cur_coal_rev = tree.coalesced_text_rev(handle);
        let node_edited =
            cur_ptrs != new_nodes[i].slot_ptrs || cur_coal_rev != new_nodes[i].coalesced_text_rev;
        if node_edited && in_button[i] {
            return None;
        }
        let rect_changed = new_border_box != new_nodes[i].border_box
            || new_content_box != new_nodes[i].content_box;
        if !node_edited && !rect_changed {
            new_nodes[i].rect = new_rect;
            new_nodes[i].insets = new_insets;
            continue;
        }

        let node_type = new_nodes[i].node_type;
        if !matches!(
            node_type,
            NodeType::Box | NodeType::Stack | NodeType::Text | NodeType::Progress
        ) {
            return None;
        }
        let node = tree.node(handle)?;
        // A sized indeterminate PROGRESS is a hybrid mount, not painted ops.
        if node_type == NodeType::Progress && !node.has_progress_value() {
            return None;
        }
        // The patch moves at most the node's own hit region; a text with run actions also has a
        // `HIT_FLAG_RUN_ACTIONS` region (and an edit may add or drop it): rebuild.
        if node_type == NodeType::Text
            && (text_has_run_actions(tree, handle)
                || scene_slot
                    .as_ref()
                    .unwrap_or(&**prev)
                    .hit_regions
                    .iter()
                    .any(|r| r.node_handle == handle && r.flags & HIT_FLAG_RUN_ACTIONS != 0))
        {
            return None;
        }
        // A text shadow repeats the text's glyph runs (`OP_PUSH_TEXT_SHADOW`), which the patch
        // does not rewrite: rebuild when the text has one now or the scene drew one.
        if node_type == NodeType::Text
            && (tree.style(handle).is_some_and(|ls| {
                ls.has_text_style() && !ls.text_style().text_shadows().is_empty()
            }) || ops_contain(
                &scene_slot.as_ref().unwrap_or(&**prev).paint_ops,
                crate::flat_ops::OP_PUSH_TEXT_SHADOW,
            ))
        {
            return None;
        }
        let cur_flags = tree.render_flags(handle);
        if node_edited {
            // Classes select the node's style case (`select_set`), so gaining or losing them is a
            // style change like the others here: the paint below is resolved afresh from the
            // tree, layout is checked separately, and every other trait stays compared. (The
            // linker compiles a conditional style override into a generated variant class.)
            const MUTABLE_PAINT_FLAGS: u64 = aether_render_flags::STYLE_MASK_RADIUS
                | aether_render_flags::STYLE_MASK_BORDER
                | aether_render_flags::STYLE_MASK_TEXT_STYLE
                | aether_render_flags::RENDER_FLAG_HAS_BACKGROUND_COLOR
                | aether_render_flags::RENDER_FLAG_HAS_OPACITY
                | aether_render_flags::RENDER_FLAG_HAS_CLASS_SELECTORS
                | aether_render_flags::RENDER_FLAG_IS_PLAIN_STATIC_TEXT
                | aether_render_flags::RENDER_FLAG_HAS_LAYOUT_STYLE
                | aether_render_flags::RENDER_FLAG_TEXT_HAS_FONT_SIZE
                | aether_render_flags::RENDER_FLAG_TEXT_HAS_COLOR
                | aether_render_flags::RENDER_FLAG_TEXT_HAS_FONT_WEIGHT
                | aether_render_flags::RENDER_FLAG_TEXT_HAS_LINE_HEIGHT_OR_ALIGN;
            if (cur_flags & !MUTABLE_PAINT_FLAGS)
                != (new_nodes[i].render_flags & !MUTABLE_PAINT_FLAGS)
            {
                return None;
            }
            if cur_flags & (RENDER_FLAG_HAS_LOGGING | RENDER_FLAG_HAS_A11Y_PROPS) != 0 {
                return None;
            }
            if node.a11y_hidden() || node.disabled() {
                return None;
            }
            // A node with actions keeps its hit region and a11y node as long as what they record
            // is unchanged: the action flags are (render flags above), and the long-press bit and
            // the selected / checked a11y flags are checked here. The actions themselves are read
            // from the tree on tap, by handle.
            if cur_flags & RENDER_FLAG_HAS_ACTIONS != 0 {
                // A visibility node records the node's rect and trigger set; rebuild rather
                // than patch it.
                if crate::flat_scene::visibility_mask(node) != 0 {
                    return None;
                }
                let base = scene_slot.as_ref().unwrap_or(&**prev);
                let long_press = node
                    .actions()
                    .into_iter()
                    .any(|a| a.trigger().to_str().unwrap_or("") == "onLongPress");
                let hit_long_press = new_nodes[i]
                    .hit_idx
                    .and_then(|h| base.hit_regions.get(h as usize))
                    .map(|r| r.flags & HIT_FLAG_LONG_PRESS != 0);
                if hit_long_press != Some(long_press) {
                    return None;
                }
                if let Some(a11y_idx) = new_nodes[i].a11y_idx {
                    let flags = base.a11y_nodes.get(a11y_idx as usize)?.flags;
                    if (flags & A11Y_FLAG_SELECTED != 0) != node.a11y_selected()
                        || (flags & A11Y_FLAG_CHECKED != 0) != node.a11y_checked()
                    {
                        return None;
                    }
                }
            }
        }
        let scene = scene_slot.get_or_insert_with(|| (**prev).clone());
        if rect_changed {
            if let Some(hit_idx) = new_nodes[i].hit_idx {
                scene.hit_regions.get_mut(hit_idx as usize)?.rect = new_border_box;
                diff_mask |= DIFF_HIT_REGIONS;
            }
            if let Some(a11y_idx) = new_nodes[i].a11y_idx {
                scene.a11y_nodes.get_mut(a11y_idx as usize)?.rect = new_border_box;
                diff_mask |= DIFF_A11Y;
            }
        }

        let direction = if new_nodes[i].rtl { PaintDirection::Rtl } else { PaintDirection::Ltr };
        let paint =
            resolve_node_paint_pressed(tree, handle, &paint_env, Some(direction), false).ok()?;
        tmp.ops.clear();
        tmp.strings.clear();
        let scope = paint.emit_before_children(&mut tmp, new_border_box);
        paint.emit_content(&mut tmp, tree, handle, new_content_box);
        let before_range =
            new_nodes[i].before_ops.start as usize..new_nodes[i].before_ops.end as usize;
        if scope != new_nodes[i].scope || !tmp.strings.is_empty() {
            return None;
        }
        if tmp.ops.len() == before_range.len() {
            if scene.paint_ops[before_range.clone()] != tmp.ops[..] {
                scene.paint_ops[before_range].copy_from_slice(&tmp.ops);
                diff_mask |= DIFF_PAINT_OPS;
            }
        } else {
            let delta = tmp.ops.len() as isize - before_range.len() as isize;
            scene.paint_ops.splice(before_range, tmp.ops.iter().copied());
            diff_mask |= DIFF_PAINT_OPS;
            let shift_range = |r: &mut std::ops::Range<u32>| {
                r.start = (r.start as isize + delta) as u32;
                r.end = (r.end as isize + delta) as u32;
            };
            new_nodes[i].before_ops.end = (new_nodes[i].before_ops.end as isize + delta) as u32;
            shift_range(&mut new_nodes[i].text_ops);
            shift_range(&mut new_nodes[i].after_ops);
            for a in 0..i {
                if (new_nodes[a].end as usize) > i {
                    shift_range(&mut new_nodes[a].after_ops);
                }
            }
            for s in &mut new_nodes[i + 1..] {
                shift_range(&mut s.before_ops);
                shift_range(&mut s.text_ops);
                shift_range(&mut s.after_ops);
            }
        }

        tmp.ops.clear();
        paint.emit_after_children(&mut tmp, new_border_box, scope);
        let after_range =
            new_nodes[i].after_ops.start as usize..new_nodes[i].after_ops.end as usize;
        if !tmp.strings.is_empty() {
            return None;
        }
        if tmp.ops.len() == after_range.len() {
            if scene.paint_ops[after_range.clone()] != tmp.ops[..] {
                scene.paint_ops[after_range].copy_from_slice(&tmp.ops);
                diff_mask |= DIFF_PAINT_OPS;
            }
        } else {
            let delta = tmp.ops.len() as isize - after_range.len() as isize;
            scene.paint_ops.splice(after_range, tmp.ops.iter().copied());
            diff_mask |= DIFF_PAINT_OPS;
            let shift_range = |r: &mut std::ops::Range<u32>| {
                r.start = (r.start as isize + delta) as u32;
                r.end = (r.end as isize + delta) as u32;
            };
            new_nodes[i].after_ops.end = (new_nodes[i].after_ops.end as isize + delta) as u32;
            for a in 0..i {
                if (new_nodes[a].end as usize) > i {
                    shift_range(&mut new_nodes[a].after_ops);
                }
            }
            let subtree_end = new_nodes[i].end as usize;
            for s in &mut new_nodes[subtree_end..] {
                shift_range(&mut s.before_ops);
                shift_range(&mut s.text_ops);
                shift_range(&mut s.after_ops);
            }
        }

        if node_type == NodeType::Text {
            let a11y_idx = new_nodes[i].a11y_idx? as usize;
            let old_label_idx = scene.a11y_nodes.get(a11y_idx)?.label;
            if old_label_idx < 0 {
                return None;
            }
            let old_label_idx_usize = old_label_idx as usize;
            let raw_text = tree
                .coalesced_text(handle)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(node.text_value().to_str().ok()?);
            let shown = raw_text.trim();
            if shown.is_empty() || !node.a11y_label().to_str().unwrap_or("").trim().is_empty() {
                return None;
            }
            let label_changed = scene.strings.get(old_label_idx_usize)?.as_ref() != shown;
            if label_changed {
                let sole_ref =
                    is_sole_string_ref(scene, a11y_idx, old_label_idx, meta.has_svg_or_image);
                let existing_idx = scene
                    .strings
                    .iter()
                    .enumerate()
                    .find(|&(idx, s)| idx != old_label_idx_usize && &**s == shown)
                    .map(|(idx, _)| idx);
                if sole_ref && existing_idx.is_none() {
                    scene.strings[old_label_idx_usize] = Arc::from(shown);
                    diff_mask |= DIFF_STRINGS;
                    if old_label_idx_usize < 64 && strings_mask != -1 {
                        strings_mask |= (1u64 << old_label_idx_usize) as i64;
                    } else {
                        strings_mask = -1;
                    }
                } else if let Some(reuse_idx) = existing_idx {
                    scene.a11y_nodes[a11y_idx].label = reuse_idx as i32;
                    diff_mask |= DIFF_A11Y;
                } else {
                    let new_idx = scene.strings.len();
                    scene.strings.push(Arc::from(shown));
                    scene.a11y_nodes[a11y_idx].label = new_idx as i32;
                    diff_mask |= DIFF_A11Y | DIFF_STRINGS;
                    strings_mask = -1;
                }
            }

            let (typo_lo, typo_hi, max_lines, letter_spacing) =
                fast_text::resolve_node_fast_text_params_with(
                    tree,
                    handle,
                    req.tokens,
                    FLAT_FAST_TEXT_BLOCKER_FLAGS,
                )?;
            let typo_hi = fast_text::with_native_text_parity(typo_hi, req.native_text_parity);
            let width_px = ((new_content_box[2] - new_content_box[0]) as i32).clamp(0, 0x7FFF);
            let old_width_px = ((new_nodes[i].content_box[2] - new_nodes[i].content_box[0]) as i32)
                .clamp(0, 0x7FFF);
            let norm_typo = fast_text::normalize_layout_typo(typo_lo, typo_hi);
            let ls_bits =
                if letter_spacing.is_finite() { letter_spacing.to_bits() } else { u32::MAX };
            let cur_typo_layout = (norm_typo.0, norm_typo.1, max_lines, ls_bits);

            let default_dark_fg = req.viewport_key == 0
                && req.dark
                && (((typo_hi as u64) >> crate::upb_node_tree::TYPO_HI_COLOR_KIND_SHIFT)
                    & crate::upb_node_tree::TYPO_HI_COLOR_KIND_MASK)
                    == 0;

            if !label_changed
                && raw_text == shown
                && cur_coal_rev == 0
                && tree.text_spans(handle).is_empty()
                && !node.has_truncation_indicator()
                && !new_nodes[i].has_span_fg
                && cur_typo_layout == new_nodes[i].typo_layout
                && width_px == old_width_px
            {
                let new_fg = if default_dark_fg {
                    0xFFF8_FAFCu32 as i32
                } else {
                    fast_text::resolve_base_fg_argb(typo_lo, typo_hi)
                };
                for r_idx in
                    new_nodes[i].glyph_runs.start as usize..new_nodes[i].glyph_runs.end as usize
                {
                    let fg_slot = &mut scene.glyph_runs[r_idx * INTS_PER_POSITIONED_RUN + 2];
                    if *fg_slot != new_fg {
                        *fg_slot = new_fg;
                        diff_mask |= DIFF_GLYPH_RUNS;
                    }
                }
            } else {
                let packed = fast_text::measure_tree_node_fast_text(
                    req.viewport_key,
                    tree,
                    handle,
                    typo_lo,
                    typo_hi,
                    max_lines,
                    letter_spacing,
                    width_px,
                    width_px,
                    req.density,
                    req.font_scale,
                    new_nodes[i].rtl,
                );
                if packed < 0 {
                    return None;
                }
                let r_start = new_nodes[i].glyph_runs.start as usize;
                let r_end = new_nodes[i].glyph_runs.end as usize;
                let g_start = new_nodes[i].glyphs.start as usize;
                let g_end = new_nodes[i].glyphs.end as usize;
                let mut ok = false;
                let mut has_span_fg = false;
                let mut new_glyph_len = 0usize;
                fast_text::with_cached_node_fast_text_glyphs(
                    req.viewport_key,
                    handle,
                    |runs, base_fg, glyphs, positions| {
                        let base_fg = if default_dark_fg { 0xFFF8_FAFCu32 as i32 } else { base_fg };
                        if runs.len() != r_end - r_start {
                            return;
                        }
                        new_glyph_len = glyphs.len();
                        let old_glyph_len = g_end - g_start;
                        if new_glyph_len == old_glyph_len {
                            if scene.glyph_ids[g_start..g_end] != *glyphs {
                                scene.glyph_ids[g_start..g_end].copy_from_slice(glyphs);
                                diff_mask |= DIFF_GLYPH_IDS;
                            }
                            if scene.glyph_positions[g_start * 2..g_end * 2] != *positions {
                                scene.glyph_positions[g_start * 2..g_end * 2]
                                    .copy_from_slice(positions);
                                diff_mask |= DIFF_GLYPH_POSITIONS;
                            }
                        } else {
                            scene.glyph_ids.splice(g_start..g_end, glyphs.iter().copied());
                            scene
                                .glyph_positions
                                .splice(g_start * 2..g_end * 2, positions.iter().copied());
                            diff_mask |= DIFF_GLYPH_IDS | DIFF_GLYPH_POSITIONS | DIFF_GLYPH_RUNS;
                            let delta = new_glyph_len as isize - old_glyph_len as isize;
                            let total_runs = scene.glyph_run_count();
                            for r_idx in r_end..total_runs {
                                scene.glyph_runs[r_idx * INTS_PER_POSITIONED_RUN + 5] +=
                                    delta as i32;
                            }
                        }
                        let first_glyph = g_start as i32;
                        for (k, r) in runs.iter().enumerate() {
                            if r.fg_argb != 0 {
                                has_span_fg = true;
                            }
                            let words = [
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
                            ];
                            let dst = &mut scene.glyph_runs[(r_start + k) * INTS_PER_POSITIONED_RUN
                                ..(r_start + k + 1) * INTS_PER_POSITIONED_RUN];
                            if dst != words {
                                dst.copy_from_slice(&words);
                                diff_mask |= DIFF_GLYPH_RUNS;
                            }
                        }
                        ok = true;
                    },
                )?;
                if !ok {
                    return None;
                }
                let old_glyph_len = g_end - g_start;
                if new_glyph_len != old_glyph_len {
                    let delta = new_glyph_len as isize - old_glyph_len as isize;
                    new_nodes[i].glyphs.end = (g_start + new_glyph_len) as u32;
                    for s in &mut new_nodes[i + 1..] {
                        if s.glyphs.end > 0 || s.node_type == NodeType::Text {
                            s.glyphs.start = (s.glyphs.start as isize + delta) as u32;
                            s.glyphs.end = (s.glyphs.end as isize + delta) as u32;
                        }
                    }
                }
                let (line_count, did_truncate, natural_w_px) =
                    fast_text::cached_node_fast_text_layout_meta(req.viewport_key, handle)
                        .unwrap_or((0, false, 0));
                new_nodes[i].typo_layout = cur_typo_layout;
                new_nodes[i].has_span_fg = has_span_fg;
                new_nodes[i].text_line_count = line_count;
                new_nodes[i].text_truncated = did_truncate;
                new_nodes[i].text_natural_width_px = natural_w_px;
            }

            if new_content_box[0].to_bits() != new_nodes[i].content_box[0].to_bits()
                || new_content_box[1].to_bits() != new_nodes[i].content_box[1].to_bits()
            {
                let text_range =
                    new_nodes[i].text_ops.start as usize..new_nodes[i].text_ops.end as usize;
                let dx_bits = new_content_box[0].to_bits() as i32;
                let dy_bits = new_content_box[1].to_bits() as i32;
                for op_chunk in scene.paint_ops[text_range].chunks_exact_mut(4) {
                    op_chunk[2] = dx_bits;
                    op_chunk[3] = dy_bits;
                }
                diff_mask |= DIFF_PAINT_OPS;
            }
        }

        new_nodes[i].rect = new_rect;
        new_nodes[i].insets = new_insets;
        new_nodes[i].border_box = new_border_box;
        new_nodes[i].content_box = new_content_box;
        new_nodes[i].slot_ptrs = cur_ptrs;
        new_nodes[i].coalesced_text_rev = cur_coal_rev;
        new_nodes[i].render_flags = cur_flags;
    }

    let mut scene = scene_slot.unwrap_or_else(|| (**prev).clone());
    scene.tree_revision = tree.revision();
    scene.paint_meta = Some(Arc::new(FlatScenePaintMeta { nodes: new_nodes, ..**meta }));
    scene.patched_from_ptr = Arc::as_ptr(prev) as usize;
    scene.patched_diff_mask = diff_mask;
    scene.patched_strings_mask = if scene.strings.len() > 64 { -1 } else { strings_mask };
    Some(scene)
}

/// Builds a full-screen [`FlatSceneSnapshot`] for headless rendering without
/// platform host callbacks or list-item classification checks.
///
/// When `height_px > 0`, lays out the screen wrapper (`SCREEN_WRAPPER_HANDLE`)
/// at the exact `width_px × height_px` viewport (positioning root flex boxes
/// and `position: fixed` overlays against the viewport). When `height_px <= 0`,
/// lays out `req.item` with open height and sets `scene.height_px` to the
/// solved content height.
pub fn build_headless_flat_scene(
    req: &FlatSceneRequest<'_>,
    height_px: i32,
    image_size_dp: Option<&dyn Fn(&str) -> Option<Size<f32>>>,
) -> Result<Arc<FlatSceneSnapshot>, FlatSceneFallback> {
    let fallback = |reasons: u32| FlatSceneFallback { reasons, detail: "" };
    let tree = req.tree;
    if tree.node(req.item).is_none() {
        return Err(fallback(SCENE_FALLBACK_STALE));
    }
    if req.width_px < 0
        || !(req.density > 0.0 && req.density.is_finite())
        || !(req.font_scale > 0.0 && req.font_scale.is_finite())
    {
        return Err(fallback(SCENE_FALLBACK_LAYOUT));
    }
    fast_text::ensure_headless_fonts();
    let ft = FastTextSolveContext {
        viewport_key: req.viewport_key,
        density_bits: req.density.to_bits(),
        font_scale_bits: req.font_scale.to_bits(),
        native_text_parity: req.native_text_parity,
    };
    let direction = if req.is_rtl { TextDirection::Rtl } else { TextDirection::Ltr };
    let env = LayoutEnv { fast_text_ctx: Some(ft), root_direction: direction, ..req.env.clone() };
    let ctx = FlatLayoutCtx {
        tree,
        env: &env,
        tokens: req.tokens,
        token_generation: req.token_generation,
        cache: None,
        fallback: Cell::new(0),
        headless: true,
        image_size_dp,
        layout_memo: Default::default(),
    };
    let width_dp = req.width_px as f32 / req.density;
    let mut laid = Vec::new();
    let item_input = if req.width_px == 0 {
        LayoutInput {
            run_mode: RunMode::PerformLayout,
            known_dimensions: Size::NONE,
            available_space: Size::new(AvailableSpace::MaxContent, AvailableSpace::MaxContent),
            parent_size: Size::NONE,
            min_size: Size::ZERO,
            sizing_mode: SizingMode::InherentSize,
        }
    } else {
        flat_item_input(width_dp)
    };
    let (root, input) = if height_px > 0 && req.width_px > 0 && req.item == tree.root() {
        let height_dp = height_px as f32 / req.density;
        (
            SCREEN_WRAPPER_HANDLE,
            exact(Size::new(width_dp, height_dp), Size::new(Some(width_dp), Some(height_dp))),
        )
    } else if tree.parent(req.item) == INVALID_NODE_HANDLE {
        (subtree_wrapper_handle(req.item), item_input)
    } else {
        (item_wrapper_handle(req.item), item_input)
    };
    let solved = ctx
        .place(root, &input, (0.0, 0.0), &mut laid)
        .ok_or_else(|| fallback(ctx.fallback_or_layout()))?;

    let paint_env = PaintEnv { density: req.density, dark: req.dark, colors: req.colors };
    let active = pressed_root(tree, req.item, req.active_handle);
    let mut pressed = Vec::new();
    let mut pressed_text = Vec::new();
    let mut h = active;
    while h != INVALID_NODE_HANDLE {
        if active_style_of(tree, h) != INVALID_NODE_HANDLE {
            pressed.push(h);
            if let Some(c) = active_text_color(tree, h, &paint_env) {
                pressed_text.push((h, c));
            }
        }
        if h == req.item {
            break;
        }
        h = tree.parent(h);
    }
    let mut flat = Flattener {
        req,
        paint_env,
        writer: FlatOpWriter::new(),
        scene: FlatSceneSnapshot::default(),
        laid: &laid,
        pressed,
        pressed_text,
        merge_end: 0,
        a11y_hidden_end: 0,
        nodes_meta: Vec::with_capacity(laid.len()),
        has_buttons: false,
        has_hybrids: false,
        has_image_slots: false,
        has_svg_or_image: false,
        headless: true,
        reuse: None,
    };
    flat.emit_range(0, laid.len())?;
    let mut scene = flat.scene;
    let writer = flat.writer;
    debug_assert!(writer.is_balanced());
    scene.width_px = if height_px > 0 && req.width_px > 0 {
        req.width_px
    } else if req.width_px == 0 {
        ((solved.header.size.width * req.density).round() as i32).max(1)
    } else if let Some(root_laid) = laid.first() {
        if root_laid.handle == req.item && root_laid.rect[2] > 0.0 {
            (((root_laid.rect[0] + root_laid.rect[2]) * req.density).round() as i32)
                .clamp(1, req.width_px)
        } else {
            req.width_px
        }
    } else {
        req.width_px
    };
    scene.height_px = if height_px > 0 {
        height_px
    } else {
        ((solved.header.size.height * req.density).round() as i32).max(1)
    };
    scene.tree_generation = tree.generation();
    scene.tree_revision = tree.revision();
    scene.paint_ops = writer.ops;
    scene.strings = writer.strings;
    scene.paint_meta = Some(Arc::new(FlatScenePaintMeta {
        nodes: flat.nodes_meta,
        has_buttons: flat.has_buttons,
        has_hybrids: flat.has_hybrids,
        has_image_slots: flat.has_image_slots,
        has_svg_or_image: flat.has_svg_or_image,
    }));
    Ok(Arc::new(scene))
}

/// Builds a full-screen [`FlatSceneSnapshot`] directly from a [`crate::AetherHostState`].
#[allow(clippy::too_many_arguments)]
pub fn build_viewport_headless_flat_scene(
    viewport: &crate::AetherHostState,
    width_px: i32,
    height_px: i32,
    density: f32,
    font_scale: f32,
    is_rtl: bool,
    dark: bool,
    active_handle: NodeHandle,
    image_size_dp: Option<&dyn Fn(&str) -> Option<Size<f32>>>,
) -> Result<Arc<FlatSceneSnapshot>, FlatSceneFallback> {
    struct HeldTokens<'a> {
        resolver: &'a crate::token_resolver::CoreTokenResolver,
        theme: Option<&'a std::collections::HashMap<String, String>>,
    }
    impl DimensionTokens for HeldTokens<'_> {
        fn dimension(&self, key: &str) -> Option<f32> {
            crate::token_resolver::resolve_dimension_token_key(key, Some(self.resolver), self.theme)
        }
    }
    let tree_guard = viewport.render_tree.load();
    let Some(tree) = tree_guard.as_ref() else {
        return Err(FlatSceneFallback { reasons: SCENE_FALLBACK_STALE, detail: "no render tree" });
    };
    let item = tree.root();
    let mut env = LayoutEnv::from_viewport(viewport);
    if width_px > 0 && density > 0.0 {
        let w_dp = width_px as f32 / density;
        let h_dp =
            if height_px > 0 { height_px as f32 / density } else { env.viewport.height.max(800.0) };
        env.viewport = Size::new(w_dp, h_dp);
    }
    let resolver = match crate::token_resolver::GLOBAL_TOKEN_RESOLVER.read() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    let theme = match viewport.active_theme.lock() {
        Ok(guard) => guard.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    };
    let theme_fp = theme_fingerprint(Some(&theme));
    let tokens = HeldTokens { resolver: &resolver, theme: Some(&theme) };
    let colors = crate::flat_paint::CoreColorTokens::new(&resolver, Some(&theme));
    let req = FlatSceneRequest {
        tree,
        item,
        width_px,
        density,
        font_scale,
        is_rtl,
        dark,
        native_text_parity: false,
        active_handle,
        viewport_key: viewport.get_raw_pointer() as i64,
        env: &env,
        tokens: &tokens,
        token_generation: resolver.generation() ^ theme_fp,
        colors: &colors,
        theme: theme_fp,
        cache: None,
        cache_scene: false,
        tree_is_current: true,
    };
    build_headless_flat_scene(&req, height_px, image_size_dp)
}

/// Lays out and flattens `req.item`. The scene may always be cached: the
/// flat host answers an image or hybrid leaf without a known size with a
/// fixed placeholder, never with a loaded natural size, so the scene depends
/// only on the tree, the environment, the tokens and the scene key. (Such a
/// leaf keeps the *solves* out of the shared cache, which the platform path
/// also reads.)
pub(crate) fn build_scene(
    req: &FlatSceneRequest<'_>,
    env: &LayoutEnv,
    cache: Option<&SolveCache>,
    active: NodeHandle,
    key: &FlatSceneKey,
) -> Result<Arc<FlatSceneSnapshot>, FlatSceneFallback> {
    let tree = req.tree;
    let prev_entry = if req.cache_scene {
        cache.and_then(|c| c.prev_flat_scene(tree, env, req.token_generation, key))
    } else {
        None
    };
    if let Some((ref prev_scene, true)) = prev_entry {
        if let Some(patched) = try_patch_flat_scene_in_place(req, prev_scene, None, active) {
            return Ok(Arc::new(patched));
        }
    }

    let ctx = FlatLayoutCtx {
        tree,
        env,
        tokens: req.tokens,
        token_generation: req.token_generation,
        cache,
        fallback: Cell::new(0),
        headless: false,
        image_size_dp: None,
        layout_memo: Default::default(),
    };
    let width_dp = req.width_px as f32 / req.density;
    let mut laid = Vec::new();
    // A list item is laid out in its container reduced to the item; the tree
    // root (a whole screen drawn flat) has no container, so it is laid out in
    // its auto-sized subtree wrapper and keeps its own size.
    let root = if tree.parent(req.item) == INVALID_NODE_HANDLE {
        subtree_wrapper_handle(req.item)
    } else {
        item_wrapper_handle(req.item)
    };
    let solved = ctx.place(root, &flat_item_input(width_dp), (0.0, 0.0), &mut laid);
    let solved = match solved {
        Some(s) if !ctx.failed() => s,
        _ => return Err(FlatSceneFallback { reasons: ctx.fallback_or_layout(), detail: "" }),
    };

    if let Some((ref prev_scene, _)) = prev_entry {
        if let Some(patched) = try_patch_flat_scene_in_place(
            req,
            prev_scene,
            Some((&laid, solved.header.size)),
            active,
        ) {
            return Ok(Arc::new(patched));
        }
    }

    let paint_env = PaintEnv { density: req.density, dark: req.dark, colors: req.colors };
    // A rebuild that could not patch in place (the item's structure changed) still copies the
    // subtrees it shares with the previous scene.
    let reuse = match &prev_entry {
        Some((prev_scene, _)) if active == INVALID_NODE_HANDLE => SceneReuse::new(prev_scene),
        _ => None,
    };
    // The pressed nodes: every node with an active style from the touched
    // node up to the item, and the text colors they provide.
    let mut pressed = Vec::new();
    let mut pressed_text = Vec::new();
    let mut h = active;
    while h != INVALID_NODE_HANDLE {
        if active_style_of(tree, h) != INVALID_NODE_HANDLE {
            pressed.push(h);
            if let Some(c) = active_text_color(tree, h, &paint_env) {
                pressed_text.push((h, c));
            }
        }
        if h == req.item {
            break;
        }
        h = tree.parent(h);
    }
    let mut flat = Flattener {
        req,
        paint_env,
        writer: FlatOpWriter::new(),
        scene: FlatSceneSnapshot::default(),
        laid: &laid,
        pressed,
        pressed_text,
        merge_end: 0,
        a11y_hidden_end: 0,
        nodes_meta: Vec::with_capacity(laid.len()),
        has_buttons: false,
        has_hybrids: false,
        has_image_slots: false,
        has_svg_or_image: false,
        headless: false,
        reuse,
    };
    flat.emit_range(0, laid.len())?;
    let mut scene = flat.scene;
    let writer = flat.writer;
    debug_assert!(writer.is_balanced());
    scene.width_px = req.width_px;
    scene.height_px = (solved.header.size.height * req.density).round() as i32;
    scene.tree_generation = tree.generation();
    scene.tree_revision = tree.revision();
    scene.paint_ops = writer.ops;
    scene.strings = writer.strings;
    scene.paint_meta = Some(Arc::new(FlatScenePaintMeta {
        nodes: flat.nodes_meta,
        has_buttons: flat.has_buttons,
        has_hybrids: flat.has_hybrids,
        has_image_slots: flat.has_image_slots,
        has_svg_or_image: flat.has_svg_or_image,
    }));
    Ok(Arc::new(scene))
}
