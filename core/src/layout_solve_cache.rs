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

//! Persistent container solve and flat-scene cache (`SolveCache`).

use super::*;

// ---------------------------------------------------------------------------
// Persistent solve cache (Phase 6c, README.md §6.6)
// ---------------------------------------------------------------------------

/// Entries kept before the cache starts over: a bound on memory for long
/// sessions, far above one screen's distinct `(container, input)` pairs.
const SOLVE_CACHE_CAPACITY: usize = 16_384;

/// A cached solve's identity: the handle and the exact `WireInput` bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct SolveKey {
    handle: NodeHandle,
    input: [u32; 12],
}

impl SolveKey {
    pub(crate) fn new(handle: NodeHandle, w: &WireInput) -> Self {
        let f = f32::to_bits;
        let i = |v: i32| v as u32;
        Self {
            handle,
            input: [
                i(w.run_mode),
                f(w.known_w),
                f(w.known_h),
                i(w.avail_w_kind),
                f(w.avail_w),
                i(w.avail_h_kind),
                f(w.avail_h),
                f(w.parent_w),
                f(w.parent_h),
                f(w.min_w),
                f(w.min_h),
                i(w.sizing_mode),
            ],
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct CachedSolve {
    pub(super) header: OutputHeader,
    pub(super) frames: Vec<ChildFrame>,
}

/// Flat-canvas scenes kept before the side table starts over.
const FLAT_SCENE_CAPACITY: usize = 16_384;

/// A [`crate::flat_scene::FlatSceneSnapshot`]'s identity in
/// [`SolveCache`]: the list item it draws and everything besides the tree
/// that the scene depends on. The tree revision, `sys.*` environment and
/// token generation are the cache's own validity conditions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FlatSceneKey {
    pub item: NodeHandle,
    pub width_px: i32,
    pub density_bits: u32,
    pub font_scale_bits: u32,
    pub is_rtl: bool,
    pub dark: bool,
    /// [`crate::flat_scene::FlatSceneRequest::native_text_parity`].
    pub native_text_parity: bool,
    /// The node drawn with its active style, or `INVALID_NODE_HANDLE`.
    pub active_handle: NodeHandle,
    /// Fingerprint of the viewport's theme variables (`set_theme_variable`),
    /// which color and dimension tokens read; 0 when there are none.
    pub theme: u64,
}

/// What the entries were solved against.
#[derive(Debug, Default)]
pub(super) struct SolveCacheState {
    /// Address of the tree the entries describe. Two published trees can
    /// share a generation and revision (the pre-derived layout cache
    /// republishes trees parsed from byte-identical screens), so identity is
    /// checked too.
    tree: usize,
    generation: u32,
    revision: u64,
    env: LayoutEnv,
    tokens: u64,
    entries: std::collections::HashMap<SolveKey, CachedSolve, FxBuildHasher>,
    /// Each solved handle's styles and children, which do not depend on the
    /// input: reused by its solves for other inputs. Kept and dropped by the
    /// same rules as `entries`.
    pub(super) bases:
        std::collections::HashMap<NodeHandle, std::sync::Arc<SolveBase>, FxBuildHasher>,
    /// Flat-canvas scenes of list items (`flat_scene.rs`). Kept and dropped
    /// by the same rules as `entries`, keyed by the item root: an edit on or
    /// under the item, or above it, drops the item's scenes.
    scenes: std::collections::HashMap<
        FlatSceneKey,
        std::sync::Arc<crate::flat_scene::FlatSceneSnapshot>,
        FxBuildHasher,
    >,
    /// Recently invalidated scenes retained across copy-on-write edits so
    /// `build_scene` can patch `paint_ops` / `glyph_runs` / `a11y_nodes` in
    /// place without re-running `Flattener`. The `bool` records whether every
    /// edit affecting the scene passed [`node_layout_unchanged`].
    prev_scenes: std::collections::HashMap<
        FlatSceneKey,
        (std::sync::Arc<crate::flat_scene::FlatSceneSnapshot>, bool),
        FxBuildHasher,
    >,
    /// List items whose flat scene build failed after classification
    /// (`FLAT_REASON_CLIENT_TEXT`, `SCENE_FALLBACK_PAINT`,
    /// `SCENE_FALLBACK_LAYOUT`), with the fallback bits. The host renders
    /// them with Compose without asking again. Dropped by the same rules as
    /// `scenes`.
    /// Each value also holds the FastText font epoch it was recorded under;
    /// a font registration can make text buildable.
    downgraded: std::collections::HashMap<NodeHandle, (u32, u64), FxBuildHasher>,
}

impl SolveCacheState {
    /// Takes every entry, base, scene and downgrade, for the caller to drop.
    #[allow(clippy::type_complexity)]
    fn take_all(
        &mut self,
    ) -> (
        std::collections::HashMap<SolveKey, CachedSolve, FxBuildHasher>,
        std::collections::HashMap<NodeHandle, std::sync::Arc<SolveBase>, FxBuildHasher>,
        impl Send + 'static,
    ) {
        self.downgraded.clear();
        (
            std::mem::take(&mut self.entries),
            std::mem::take(&mut self.bases),
            (std::mem::take(&mut self.scenes), std::mem::take(&mut self.prev_scenes)),
        )
    }

    /// Drops every entry, base, scene and downgrade.
    fn clear(&mut self) {
        self.entries.clear();
        self.bases.clear();
        self.scenes.clear();
        self.prev_scenes.clear();
        self.downgraded.clear();
    }

    /// Drops container solves and bases when only `env.fast_text_ctx` or
    /// `env.root_direction` changed, keeping `scenes` (which key on density,
    /// font scale and direction in [`FlatSceneKey`]) and `downgraded`.
    fn clear_solves(&mut self) {
        self.entries.clear();
        self.bases.clear();
    }
}

/// The recorded downgrade of `item`, if recorded under the current font
/// epoch, else 0.
fn downgrade_reasons(state: &SolveCacheState, item: NodeHandle) -> u32 {
    match state.downgraded.get(&item) {
        Some(&(reasons, epoch)) if epoch == crate::fast_text::font_epoch() => reasons,
        _ => 0,
    }
}

/// What a solve of one handle reads from the tree, before any input: the
/// [`ContainerSolve`] and its children's styles as the solver takes them.
/// Building it (style resolution, inheritance, child lists) was most of a
/// cache-missing solve's native time.
#[derive(Debug)]
pub(crate) struct SolveBase {
    pub(crate) solve: ContainerSolve,
    pub(crate) styles: Vec<ComputedLayout>,
}

impl SolveBase {
    pub(crate) fn new(solve: ContainerSolve) -> Self {
        let styles = solve.styles();
        Self { solve, styles }
    }
}

/// rustc's FxHash. [`SolveKey`]s are a handle and fixed-width input bits
/// from the host, so SipHash's flooding resistance buys nothing here, and
/// its cost showed on every solve.
#[derive(Default, Clone, Copy)]
pub(super) struct FxHasher(u64);

impl FxHasher {
    fn add(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

impl std::hash::Hasher for FxHasher {
    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let mut word = [0u8; 8];
            word[..chunk.len()].copy_from_slice(chunk);
            self.add(u64::from_le_bytes(word));
        }
    }

    fn write_u32(&mut self, v: u32) {
        self.add(u64::from(v));
    }

    fn write_u64(&mut self, v: u64) {
        self.add(v);
    }

    fn write_i64(&mut self, v: i64) {
        self.add(v as u64);
    }

    fn write_usize(&mut self, v: usize) {
        self.add(v as u64);
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

pub(super) type FxBuildHasher = std::hash::BuildHasherDefault<FxHasher>;

impl SolveCacheState {
    /// Whether `scenes` and `downgraded` describe `tree` under `env`'s `sys.*`
    /// fields and `tokens`.
    fn matches_scene(&self, tree: &UpbNodeTree, env: &LayoutEnv, tokens: u64) -> bool {
        self.tree == tree_id(tree)
            && self.generation == tree.generation()
            && self.revision == tree.revision()
            && self.tokens == tokens
            && self.env.same_sys(env)
    }

    /// Whether the entries describe `tree` under `env` and `tokens`.
    fn matches(&self, tree: &UpbNodeTree, env: &LayoutEnv, tokens: u64) -> bool {
        self.matches_scene(tree, env, tokens) && self.env == *env
    }
}

/// Container solves that persist across calls and frames, so a host that
/// asks again -- Compose's intrinsic queries, the re-entrant side channel,
/// placement after measurement, and every unchanged subtree on an update --
/// gets the answer without the solver or a single host callback.
///
/// An entry is valid for the tree revision, `sys.*` environment and token
/// generation it was solved against. [`Self::invalidate_edits`] carries
/// entries across a copy-on-write edit batch: it drops each entry whose node
/// is on the path from an edited node to the root (its solve read the edited
/// node's size) or below an edited node (its styles may inherit from it), and
/// keeps the rest. Anything else -- a new generation, a different
/// environment or token generation, a revision the cache did not see --
/// starts the cache over. A solve that read an answer that can change without
/// a tree edit ([`BridgeHost`]) is not stored, and neither is any solve that
/// encloses it.
#[derive(Debug, Default)]
pub struct SolveCache {
    state: std::sync::Mutex<SolveCacheState>,
}

thread_local! {
    /// One flag per solve in progress on this thread (solves nest through
    /// the host's side channel): whether an inner solve was uncacheable.
    static SOLVE_TAINT: std::cell::RefCell<Vec<bool>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Marks every enclosing solve on this thread uncacheable.
pub(super) fn taint_enclosing_solves() {
    SOLVE_TAINT.with(|stack| stack.borrow_mut().iter_mut().for_each(|t| *t = true));
}

/// Whether `handle`'s box-layout style (`ComputedLayout`), child list, and
/// child-inherited layout context are identical between `base` and `next`, so
/// cached [`SolveBase`] entries on and above `handle` remain valid.
fn node_box_style_unchanged(
    base: &UpbNodeTree,
    next: &UpbNodeTree,
    handle: NodeHandle,
    env: &LayoutEnv,
) -> bool {
    if base.parent(handle) != next.parent(handle) {
        return false;
    }
    let child_count = base.child_count(handle);
    if child_count != next.child_count(handle) {
        return false;
    }
    for i in 0..child_count {
        if base.child(handle, i) != next.child(handle, i) {
            return false;
        }
    }
    let (Some(b_node), Some(n_node)) = (base.node(handle), next.node(handle)) else {
        return false;
    };
    let node_type = b_node.r#type();
    if !(node_type == NodeType::Box || node_type == NodeType::Text || is_stack_layout(node_type))
        || node_type != n_node.r#type()
        || (node_type == NodeType::Text && child_count != 0)
        || b_node.semantic_tag() != n_node.semantic_tag()
        || b_node.hidden() != n_node.hidden()
        || b_node.scroll_item_height() != n_node.scroll_item_height()
    {
        return false;
    }
    let a_env = env.adapter(&GlobalTokens, handle, None);
    let b_inh = inherited_for(base, handle, &a_env);
    let n_inh = inherited_for(next, handle, &a_env);
    if b_inh != n_inh {
        return false;
    }
    if child_count > 0
        && crate::computed::Inherited::for_children_of(b_node, b_inh)
            != crate::computed::Inherited::for_children_of(n_node, n_inh)
    {
        return false;
    }
    computed_layout(b_node, b_inh, &a_env) == computed_layout(n_node, n_inh, &a_env)
}

/// Whether `handle`'s measured layout geometry (including text measurement when
/// `handle` is a `Text` leaf) is identical between `base` and `next` (only paint
/// properties such as `background_color`, `text_color`, `opacity`, or
/// `border_radius` changed, or equal-metric ASCII digits in a `Text` leaf).
fn node_layout_unchanged(
    base: &UpbNodeTree,
    next: &UpbNodeTree,
    handle: NodeHandle,
    env: &LayoutEnv,
) -> bool {
    if !node_box_style_unchanged(base, next, handle, env) {
        return false;
    }
    let (Some(b_node), Some(n_node)) = (base.node(handle), next.node(handle)) else {
        return false;
    };
    match b_node.r#type() {
        t if t == NodeType::Box || is_stack_layout(t) => true,
        NodeType::Text => {
            let a_env = env.adapter(&GlobalTokens, handle, None);
            let b_inh = inherited_for(base, handle, &a_env);
            if b_inh.parent == Some(NodeType::Button) {
                return false;
            }
            if base.coalesced_text_rev(handle) != 0
                || next.coalesced_text_rev(handle) != 0
                || !base.text_spans(handle).is_empty()
                || !next.text_spans(handle).is_empty()
            {
                return false;
            }
            let (Some((b_lo, b_hi, b_ml, b_ls)), Some((n_lo, n_hi, n_ml, n_ls))) = (
                crate::fast_text::resolve_node_fast_text_params_with(
                    base,
                    handle,
                    &GlobalTokens,
                    crate::upb_node_tree::FLAT_FAST_TEXT_BLOCKER_FLAGS,
                ),
                crate::fast_text::resolve_node_fast_text_params_with(
                    next,
                    handle,
                    &GlobalTokens,
                    crate::upb_node_tree::FLAT_FAST_TEXT_BLOCKER_FLAGS,
                ),
            ) else {
                return false;
            };
            if crate::fast_text::normalize_layout_typo(b_lo, b_hi)
                != crate::fast_text::normalize_layout_typo(n_lo, n_hi)
                || b_ml != n_ml
                || b_ls.to_bits() != n_ls.to_bits()
            {
                return false;
            }
            let (Ok(b_text), Ok(n_text)) =
                (b_node.text_value().to_str(), n_node.text_value().to_str())
            else {
                return false;
            };
            if b_text == n_text {
                return true;
            }
            if b_text.len() != n_text.len() || b_text.is_empty() || b_text.len() > 32 {
                return false;
            }
            let digits_only = b_text
                .as_bytes()
                .iter()
                .zip(n_text.as_bytes().iter())
                .all(|(&a, &b)| a == b || (a.is_ascii_digit() && b.is_ascii_digit()));
            if !digits_only {
                return false;
            }
            let Some(ft) = env.fast_text_ctx else {
                return false;
            };
            let is_rtl = computed_layout(b_node, b_inh, &a_env).direction == TextDirection::Rtl;
            let q = LayoutInput {
                run_mode: RunMode::ComputeSize,
                known_dimensions: Size::NONE,
                available_space: Size::new(
                    aether_layout_solver::AvailableSpace::MaxContent,
                    aether_layout_solver::AvailableSpace::MaxContent,
                ),
                parent_size: Size::NONE,
                min_size: Size::ZERO,
                sizing_mode: aether_layout_solver::SizingMode::InherentSize,
            };
            let b_sz = crate::fast_text::measure_fast_text_in_solver_with(
                ft,
                base,
                &GlobalTokens,
                handle,
                &q,
                is_rtl,
                crate::upb_node_tree::FLAT_FAST_TEXT_BLOCKER_FLAGS,
            );
            let n_sz = crate::fast_text::measure_fast_text_in_solver_with(
                ft,
                next,
                &GlobalTokens,
                handle,
                &q,
                is_rtl,
                crate::upb_node_tree::FLAT_FAST_TEXT_BLOCKER_FLAGS,
            );
            matches!((b_sz, n_sz), (Some(bs), Some(ns)) if bs == ns)
        }
        _ => false,
    }
}

/// Whether `handle`'s child-inherited style (`Inherited::for_children_of`) and
/// visibility are unchanged between `base` and `next`, so strict descendants of
/// `handle` that were not themselves edited keep the same `Inherited` context.
fn node_inherited_for_children_unchanged(
    base: &UpbNodeTree,
    next: &UpbNodeTree,
    handle: NodeHandle,
    env: &LayoutEnv,
) -> bool {
    let (Some(b_node), Some(n_node)) = (base.node(handle), next.node(handle)) else {
        return false;
    };
    if b_node.r#type() != n_node.r#type() || b_node.hidden() != n_node.hidden() {
        return false;
    }
    let a_env = env.adapter(&GlobalTokens, handle, None);
    let b_inh = inherited_for(base, handle, &a_env);
    let n_inh = inherited_for(next, handle, &a_env);
    b_inh == n_inh
        && crate::computed::Inherited::for_children_of(b_node, b_inh)
            == crate::computed::Inherited::for_children_of(n_node, n_inh)
}

impl SolveCache {
    pub(super) fn lock(&self) -> std::sync::MutexGuard<'_, SolveCacheState> {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Number of stored solves.
    pub fn len(&self) -> usize {
        self.lock().entries.len()
    }

    /// Whether no solve is stored.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Drops every entry.
    pub fn clear(&self) {
        self.lock().clear();
    }

    /// Carries the entries from `base` to `next`, derived from it by the edit
    /// batch that changed `changed` (a `TreeDelta`'s handles). Called with
    /// `next` already in its `Arc` but not yet published, so a reader still
    /// solving `base` no longer matches and bypasses the cache.
    pub fn invalidate_edits(&self, base: &UpbNodeTree, next: &UpbNodeTree, changed: &[NodeHandle]) {
        let base_id = tree_id(base);
        let mut state = self.lock();
        let base_revision = next.revision().wrapping_sub(1);
        if state.tree != base_id
            || state.generation != next.generation()
            || state.revision != base_revision
            || changed.iter().any(|&h| next.node(h).is_none())
        {
            crate::deferred_drop::defer_drop(state.take_all());
        } else if !changed.is_empty() {
            let inherited_edited: std::collections::HashSet<NodeHandle> = changed
                .iter()
                .copied()
                .filter(|&h| !node_inherited_for_children_unchanged(base, next, h, &state.env))
                .collect();
            let mut scene_on_path = std::collections::HashSet::new();
            for &handle in changed {
                let mut h = handle;
                while h >= 0 && next.node(h).is_some() && scene_on_path.insert(h) {
                    h = next.parent(h);
                }
            }
            let keep_tree_item =
                |handle: NodeHandle,
                 ancestor_edited: &std::collections::HashSet<NodeHandle>,
                 on_path: &std::collections::HashSet<NodeHandle>| {
                    let Some(target) = cache_target(handle) else { return false };
                    if on_path.contains(&target) || next.node(target).is_none() {
                        return false;
                    }
                    // No edited node changed what it hands its descendants (the common case:
                    // a reorder, an insert, a paint edit): no ancestor walk can find one.
                    if ancestor_edited.is_empty() {
                        return true;
                    }
                    let mut h = next.parent(target);
                    while h >= 0 && next.node(h).is_some() {
                        if ancestor_edited.contains(&h) {
                            return false;
                        }
                        h = next.parent(h);
                    }
                    true
                };

            let box_style_changed: Vec<NodeHandle> = if state.env.fast_text_ctx.is_some() {
                changed
                    .iter()
                    .copied()
                    .filter(|&h| !node_box_style_unchanged(base, next, h, &state.env))
                    .collect()
            } else {
                Vec::new()
            };
            let layout_changed: Vec<NodeHandle> = changed
                .iter()
                .copied()
                .filter(|&h| {
                    box_style_changed.contains(&h)
                        || !node_layout_unchanged(base, next, h, &state.env)
                })
                .collect();
            let mut layout_on_path = std::collections::HashSet::new();
            for &handle in &layout_changed {
                let mut h = handle;
                while h >= 0 && next.node(h).is_some() && layout_on_path.insert(h) {
                    h = next.parent(h);
                }
            }

            state.prev_scenes.retain(|key, (_, layout_ok)| {
                let Some(target) = cache_target(key.item) else { return false };
                if next.node(target).is_none() {
                    return false;
                }
                *layout_ok &= keep_tree_item(key.item, &inherited_edited, &layout_on_path);
                true
            });
            let mut evicted_scenes = Vec::new();
            state.scenes.retain(|key, scene| {
                if keep_tree_item(key.item, &inherited_edited, &scene_on_path) {
                    true
                } else {
                    let layout_ok = keep_tree_item(key.item, &inherited_edited, &layout_on_path);
                    evicted_scenes.push((*key, scene.clone(), layout_ok));
                    false
                }
            });
            for (key, scene, layout_ok) in evicted_scenes {
                state.prev_scenes.insert(key, (scene, layout_ok));
            }
            state
                .downgraded
                .retain(|&item, _| keep_tree_item(item, &inherited_edited, &scene_on_path));

            // Invalidated solves are freed on the `AetherDrop` thread: removing a list frees one
            // per node of every item.
            let mut dead_entries = Vec::new();
            let mut dead_bases = Vec::new();
            if !layout_changed.is_empty() {
                dead_entries.extend(state.entries.extract_if(|key, _| {
                    !keep_tree_item(key.handle, &inherited_edited, &layout_on_path)
                }));
                if state.env.fast_text_ctx.is_none() {
                    dead_bases.extend(state.bases.extract_if(|&handle, _| {
                        !keep_tree_item(handle, &inherited_edited, &layout_on_path)
                    }));
                }
            }
            if !box_style_changed.is_empty() {
                let mut base_on_path = std::collections::HashSet::new();
                for &handle in &box_style_changed {
                    let mut h = handle;
                    while h >= 0 && next.node(h).is_some() && base_on_path.insert(h) {
                        h = next.parent(h);
                    }
                }
                dead_bases.extend(state.bases.extract_if(|&handle, _| {
                    !keep_tree_item(handle, &inherited_edited, &base_on_path)
                }));
            }
            crate::deferred_drop::defer_drop((dead_entries, dead_bases));
        }
        state.tree = tree_id(next);
        state.generation = next.generation();
        state.revision = next.revision();
    }

    /// Drops the solves that read `handle`'s content size: the solves of
    /// `handle` and of its ancestors in `tree` (and the wrappers around them).
    /// Hosts call it when a node's size may change without a tree edit, for
    /// the types they report ([`MeasureBridge::notifies_dirty`]), like Yoga's
    /// `markDirty`. Starts over when the cache describes another tree.
    pub fn mark_dirty(&self, tree: &UpbNodeTree, handle: NodeHandle) {
        let mut state = self.lock();
        if state.tree != tree_id(tree)
            || state.generation != tree.generation()
            || state.revision != tree.revision()
            || tree.node(handle).is_none()
        {
            state.clear();
            return;
        }
        let mut on_path = std::collections::HashSet::new();
        let mut h = handle;
        while h >= 0 && tree.node(h).is_some() && on_path.insert(h) {
            h = tree.parent(h);
        }
        state
            .entries
            .retain(|key, _| cache_target(key.handle).is_some_and(|t| !on_path.contains(&t)));
        state.scenes.retain(|key, _| !on_path.contains(&key.item));
        state.prev_scenes.retain(|key, _| !on_path.contains(&key.item));
        state.downgraded.retain(|item, _| !on_path.contains(item));
    }

    /// Writes the stored solve for `key` into `out` (the FFI return value),
    /// after starting over if the cache describes an older tree. `None` when
    /// nothing is stored or the caller's tree is not the cache's.
    pub(super) fn lookup(
        &self,
        tree: &UpbNodeTree,
        env: &LayoutEnv,
        tokens: u64,
        key: &SolveKey,
        out: &mut [f32],
    ) -> Option<i32> {
        let mut state = self.lock();
        if !state.matches(tree, env, tokens) {
            let newer = state.tree != tree_id(tree)
                || state.generation != tree.generation()
                || tree.revision() > state.revision;
            if !newer && state.env == *env && state.tokens == tokens {
                return None; // A reader still on a superseded tree.
            }
            if state.matches_scene(tree, env, tokens) {
                state.clear_solves();
            } else {
                state.clear();
            }
            state.tree = tree_id(tree);
            state.generation = tree.generation();
            state.revision = tree.revision();
            state.env = env.clone();
            state.tokens = tokens;
            return None;
        }
        let hit = state.entries.get(key)?;
        let header = OutputHeader { revision: tree.revision(), ..hit.header };
        Some(record::write_output(out, &header, &hit.frames).unwrap_or_else(|e| e.code()))
    }

    /// Makes the cache describe `tree` under `env` and `tokens`, starting over
    /// when the caller's tree is newer or the environment or token generation
    /// changed, as [`Self::lookup`] does. Returns whether the cache now
    /// matches; `false` for a reader still on a superseded tree, whose solves
    /// then bypass the cache.
    pub(crate) fn sync(&self, tree: &UpbNodeTree, env: &LayoutEnv, tokens: u64) -> bool {
        self.sync_reader(tree, env, tokens, true)
    }

    /// [`Self::sync`] for a reader that knows whether `tree` is still the
    /// published tree. A reader whose tree was replaced (`current` false)
    /// never starts the cache over: an edit batch gives the new tree a new
    /// address, which [`Self::sync`] alone cannot tell from a newer tree, so
    /// a prefetch build still running on the old tree would otherwise clear
    /// the entries the UI thread just made for the new one.
    pub(crate) fn sync_reader(
        &self,
        tree: &UpbNodeTree,
        env: &LayoutEnv,
        tokens: u64,
        current: bool,
    ) -> bool {
        let mut state = self.lock();
        if state.matches(tree, env, tokens) {
            return true;
        }
        if !current {
            return false;
        }
        let newer = state.tree != tree_id(tree)
            || state.generation != tree.generation()
            || tree.revision() > state.revision;
        if !newer && state.env == *env && state.tokens == tokens {
            return false;
        }
        if state.matches_scene(tree, env, tokens) {
            state.clear_solves();
        } else {
            state.clear();
        }
        state.tree = tree_id(tree);
        state.generation = tree.generation();
        state.revision = tree.revision();
        state.env = env.clone();
        state.tokens = tokens;
        true
    }

    /// Records that `item`'s flat scene cannot be built (`reasons`, the
    /// fallback bits), if the cache describes `tree` under `env` and
    /// `tokens`.
    pub(crate) fn record_flat_downgrade(
        &self,
        tree: &UpbNodeTree,
        env: &LayoutEnv,
        tokens: u64,
        item: NodeHandle,
        reasons: u32,
    ) {
        let mut state = self.lock();
        if !state.matches_scene(tree, env, tokens) {
            return;
        }
        if state.downgraded.len() >= FLAT_SCENE_CAPACITY {
            state.downgraded.clear();
        }
        state.downgraded.insert(item, (reasons, crate::fast_text::font_epoch()));
    }

    /// The recorded fallback bits of `item` (see
    /// [`Self::record_flat_downgrade`]) under the cache's own environment,
    /// or 0. Checks only that the cache describes `tree`, so a host can ask
    /// without the `sys.*` environment and token generation; any change of
    /// either starts the cache over and drops the record.
    pub fn flat_downgraded(&self, tree: &UpbNodeTree, item: NodeHandle) -> u32 {
        let state = self.lock();
        if state.tree != tree_id(tree)
            || state.generation != tree.generation()
            || state.revision != tree.revision()
        {
            return 0;
        }
        downgrade_reasons(&state, item)
    }

    /// [`Self::flat_downgraded`] under `env` and `tokens`.
    pub(crate) fn flat_downgrade(
        &self,
        tree: &UpbNodeTree,
        env: &LayoutEnv,
        tokens: u64,
        item: NodeHandle,
    ) -> u32 {
        let state = self.lock();
        if !state.matches_scene(tree, env, tokens) {
            return 0;
        }
        downgrade_reasons(&state, item)
    }

    /// The stored [`SolveBase`] of `handle`, else `build`'s, stored when the
    /// cache describes `tree` under `env` and `tokens`. The lock is not held
    /// while building.
    pub(crate) fn base(
        &self,
        tree: &UpbNodeTree,
        env: &LayoutEnv,
        tokens: u64,
        handle: NodeHandle,
        build: impl FnOnce() -> Result<ContainerSolve, i32>,
    ) -> Result<std::sync::Arc<SolveBase>, i32> {
        if let Some(base) = {
            let state = self.lock();
            if state.matches(tree, env, tokens) {
                state.bases.get(&handle).cloned()
            } else {
                None
            }
        } {
            return Ok(base);
        }
        let base = std::sync::Arc::new(SolveBase::new(build()?));
        let mut state = self.lock();
        if state.matches(tree, env, tokens) {
            if state.bases.len() >= SOLVE_CACHE_CAPACITY {
                state.bases.clear();
            }
            state.bases.insert(handle, base.clone());
        }
        Ok(base)
    }

    /// The border-box size of the stored solve for `key`, if the cache
    /// describes `tree` under `env` and `tokens`. Never starts the cache over.
    pub(super) fn cached_size(
        &self,
        tree: &UpbNodeTree,
        env: &LayoutEnv,
        tokens: u64,
        key: &SolveKey,
    ) -> Option<Size<f32>> {
        let state = self.lock();
        if !state.matches(tree, env, tokens) {
            return None;
        }
        state.entries.get(key).map(|e| e.header.size)
    }

    /// The stored solve for `key` (header and frames), if the cache describes
    /// `tree` under `env` and `tokens`. Never starts the cache over.
    pub(crate) fn cached_solve(
        &self,
        tree: &UpbNodeTree,
        env: &LayoutEnv,
        tokens: u64,
        key: &SolveKey,
    ) -> Option<(OutputHeader, Vec<ChildFrame>)> {
        let state = self.lock();
        if !state.matches(tree, env, tokens) {
            return None;
        }
        state.entries.get(key).map(|e| (e.header, e.frames.clone()))
    }

    /// Stores a solve the flat-canvas host ran (`flat_scene.rs`), under the
    /// same rules as [`layout_solve_cached`]'s: only when every answer it read
    /// was a function of the tree.
    pub(crate) fn store_solve(
        &self,
        tree: &UpbNodeTree,
        env: &LayoutEnv,
        tokens: u64,
        key: SolveKey,
        header: OutputHeader,
        frames: Vec<ChildFrame>,
    ) {
        self.store(tree, env, tokens, key, CachedSolve { header, frames });
    }

    pub(super) fn store(
        &self,
        tree: &UpbNodeTree,
        env: &LayoutEnv,
        tokens: u64,
        key: SolveKey,
        solved: CachedSolve,
    ) {
        let mut state = self.lock();
        if !state.matches(tree, env, tokens) {
            return;
        }
        if state.entries.len() >= SOLVE_CACHE_CAPACITY {
            state.clear_solves();
        }
        state.entries.insert(key, solved);
    }

    /// The stored flat-canvas scene for `key`, if the cache describes `tree`
    /// under `env` and `tokens`. Never starts the cache over.
    pub fn flat_scene(
        &self,
        tree: &UpbNodeTree,
        env: &LayoutEnv,
        tokens: u64,
        key: &FlatSceneKey,
    ) -> Option<std::sync::Arc<crate::flat_scene::FlatSceneSnapshot>> {
        let state = self.lock();
        if !state.matches_scene(tree, env, tokens) {
            return None;
        }
        state.scenes.get(key).cloned()
    }

    /// The recently invalidated flat-canvas scene for `key` and whether its
    /// layout is unchanged, if the cache describes `tree` under `env` and
    /// `tokens`.
    pub(crate) fn prev_flat_scene(
        &self,
        tree: &UpbNodeTree,
        env: &LayoutEnv,
        tokens: u64,
        key: &FlatSceneKey,
    ) -> Option<(std::sync::Arc<crate::flat_scene::FlatSceneSnapshot>, bool)> {
        let state = self.lock();
        if !state.matches_scene(tree, env, tokens) {
            return None;
        }
        state.prev_scenes.get(key).cloned()
    }

    /// Stores a flat-canvas scene built against `tree` under `env` and
    /// `tokens`; dropped when the cache describes anything else.
    pub fn store_flat_scene(
        &self,
        tree: &UpbNodeTree,
        env: &LayoutEnv,
        tokens: u64,
        key: FlatSceneKey,
        scene: std::sync::Arc<crate::flat_scene::FlatSceneSnapshot>,
    ) {
        let mut state = self.lock();
        if !state.matches_scene(tree, env, tokens) {
            return;
        }
        if state.scenes.len() >= FLAT_SCENE_CAPACITY {
            state.scenes.clear();
            state.prev_scenes.clear();
        }
        state.prev_scenes.remove(&key);
        state.scenes.insert(key, scene);
    }

    /// Number of stored flat-canvas scenes.
    pub fn flat_scene_count(&self) -> usize {
        self.lock().scenes.len()
    }

    /// Whether a solve of `handle` (any input) is stored. For tests.
    pub fn has_solve_for(&self, handle: NodeHandle) -> bool {
        self.lock().entries.keys().any(|k| k.handle == handle)
    }
}

/// `AETHER_DISABLE_SOLVE_CACHE=1` in the process environment turns the cache
/// off, for A/B runs and diagnosis. Read once.
pub(crate) fn solve_cache_disabled() -> bool {
    static DISABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *DISABLED.get_or_init(|| std::env::var("AETHER_DISABLE_SOLVE_CACHE").is_ok_and(|v| v == "1"))
}

/// A tree's identity for [`SolveCache`]: its address, stable while it is
/// published (behind an `Arc`).
pub(super) fn tree_id(tree: &UpbNodeTree) -> usize {
    std::ptr::from_ref(tree) as usize
}

/// The tree node a cached solve of `handle` depends on most narrowly: the
/// wrapped node for wrapper handles, `None` for the screen wrapper (it
/// depends on every node, so any edit drops it).
pub(super) fn cache_target(handle: NodeHandle) -> Option<NodeHandle> {
    if handle == SCREEN_WRAPPER_HANDLE {
        return None;
    }
    item_wrapper_target(handle)
        .or_else(|| subtree_wrapper_target(handle))
        .or_else(|| fixed_layer_target(handle))
        .or(Some(handle))
}

/// [`layout_solve`] through `cache`: a stored solve is written without
/// running the solver or calling the host; otherwise the solve runs and, if
/// it and every solve nested in it were cacheable, is stored.
/// `token_generation` is the token resolver's generation.
#[allow(clippy::too_many_arguments)]
pub fn layout_solve_cached(
    cache: &SolveCache,
    tree: &UpbNodeTree,
    env: &LayoutEnv,
    tokens: &dyn DimensionTokens,
    token_generation: u64,
    handle: NodeHandle,
    input: &WireInput,
    bridge: &mut dyn MeasureBridge,
    out: &mut [f32],
) -> i32 {
    if solve_cache_disabled() {
        return layout_solve(tree, env, tokens, handle, input, bridge, out);
    }
    let key = SolveKey::new(handle, input);
    if let Some(written) = cache.lookup(tree, env, token_generation, &key, out) {
        return written;
    }
    SOLVE_TAINT.with(|stack| stack.borrow_mut().push(false));
    /// Pops this solve's taint frame, also when the solve unwinds (the FFI
    /// entry points catch panics).
    struct PopTaint;
    impl Drop for PopTaint {
        fn drop(&mut self) {
            SOLVE_TAINT.with(|stack| {
                stack.borrow_mut().pop();
            });
        }
    }
    let frame = PopTaint;
    let ctx = CacheCtx { cache, token_generation };
    let result = solve_frames(tree, env, tokens, handle, input, bridge, out.len(), Some(ctx));
    let inner_tainted = SOLVE_TAINT.with(|stack| stack.borrow().last().copied()).unwrap_or(true);
    drop(frame);
    match result {
        Ok(solved) => {
            let written = record::write_output(out, &solved.header, &solved.frames)
                .unwrap_or_else(|e| e.code());
            if solved.cacheable && !inner_tainted && written >= 0 {
                let entry = CachedSolve { header: solved.header, frames: solved.frames };
                cache.store(tree, env, token_generation, key, entry);
            } else {
                taint_enclosing_solves();
            }
            written
        }
        Err(code) => {
            if code != ERR_BUFFER_TOO_SMALL {
                taint_enclosing_solves();
            }
            code
        }
    }
}
