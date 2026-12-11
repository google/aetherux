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

//! The platform-neutral half of the layout solver's FFI
//! (`core/layout_solver/README.md` §6).
//!
//! Platform entry points only marshal arguments and wrap the platform's
//! measure callback in a [`MeasureBridge`]. Everything else -- choosing the
//! solve, running the adapter and the solver, and writing the output buffer --
//! happens here, so it is unit-tested once and the platforms cannot drift.
//! The Compose and SwiftUI host bindings of the retired `rustFlexLayout` path
//! were removed; the planned flat canvas list path (`flatCanvasLists`) is to
//! build on this module.
//!
//! A host lays out one container per call:
//!
//! 1. [`layout_children`] lists the container's children in **record order** with the flags their
//!    records will carry. The host composes (Compose) or declares (SwiftUI) one child per entry, in
//!    that order, so record `i`, measure callback `child = i` and the host's `i`-th child are the
//!    same node.
//! 2. [`layout_solve`] solves the container. The solver asks the host for the content size of
//!    opaque children through the [`MeasureBridge`]; a child that is itself a container answers by
//!    calling [`layout_solve`] for its own handle with the callback's input (re-entrant).
//! 3. The host places child `i` at record `i` and lays out each container child with its frame as
//!    known size and the header's content box as `parent_w`/`parent_h`.

use aether_layout_solver::record::{
    self, OutputHeader, ERR_BUFFER_TOO_SMALL, ERR_HOST_FAILURE, ERR_INVALID_INPUT,
    ERR_STALE_HANDLE, FLAG_EXCLUDED, FLAG_OUT_OF_FLOW,
};
use aether_layout_solver::style::{
    ComputedLayout, Display, LengthPercentage, Position, TextDirection,
};
use aether_layout_solver::{
    solve_container, ChildFrame, LayoutHost, LayoutInput, RunMode, Size, WireInput,
};

use crate::computed::{
    computed_layout, container_solve, fixed_layer_solve, inherited_for, item_solve,
    resolve_item_percent_heights, screen_solve, subtree_solve, AdapterEnv, ContainerSolve,
    DimensionTokens,
};
use crate::upb_node_tree::{is_stack_layout, NodeHandle, UpbNodeTree};
use layout_rust_proto::NodeType;

/// The `node_handle` that selects the `.ae-screen` wrapper around the tree
/// root (`computed::screen_solve`): its records are the root, then every
/// hoisted `position: fixed` descendant. Real handles are never negative.
pub const SCREEN_WRAPPER_HANDLE: NodeHandle = -2;

/// The first `node_handle` that selects a subtree wrapper
/// (`computed::subtree_solve`); see [`subtree_wrapper_handle`].
pub(super) const SUBTREE_WRAPPER_BASE: NodeHandle = -3;

/// The first `node_handle` that selects a fixed layer
/// (`computed::fixed_layer_solve`); see [`fixed_layer_handle`]. Real handles
/// (`generation << 32 | index`) stay below `2^61 - 2`, so the subtree range
/// `(FIXED_LAYER_BASE, -3]` and the fixed-layer range
/// `[ITEM_WRAPPER_LIMIT, FIXED_LAYER_BASE]` cannot meet.
pub(super) const FIXED_LAYER_BASE: NodeHandle = SUBTREE_WRAPPER_BASE - (1 << 61);

/// The `node_handle` that selects the wrapper around the subtree at
/// `handle`, for a host rendering that subtree outside the root's screen
/// wrapper: its records are `handle`, then every hoisted `position: fixed`
/// descendant. Encoded as `-3 - handle`.
pub const fn subtree_wrapper_handle(handle: NodeHandle) -> NodeHandle {
    SUBTREE_WRAPPER_BASE - handle
}

/// The `node_handle` that selects the fixed layer of the subtree at
/// `handle`: a viewport-sized wrapper whose records are the subtree's hoisted
/// `position: fixed` descendants, for a host that composes them over its
/// screen rather than in the [`subtree_wrapper_handle`]'s wrapper. Encoded as
/// `-3 - 2^61 - handle`.
pub const fn fixed_layer_handle(handle: NodeHandle) -> NodeHandle {
    FIXED_LAYER_BASE - handle
}

/// Wrapper handles below this are [`item_wrapper_handle`]s.
pub(super) const ITEM_WRAPPER_LIMIT: NodeHandle = -(1 << 62);

/// The node a [`subtree_wrapper_handle`] wraps, if `handle` is one.
pub(super) fn subtree_wrapper_target(handle: NodeHandle) -> Option<NodeHandle> {
    (FIXED_LAYER_BASE + 1..=SUBTREE_WRAPPER_BASE)
        .contains(&handle)
        .then(|| SUBTREE_WRAPPER_BASE - handle)
}

/// The subtree a [`fixed_layer_handle`] selects, if `handle` is one.
pub(super) fn fixed_layer_target(handle: NodeHandle) -> Option<NodeHandle> {
    (ITEM_WRAPPER_LIMIT..=FIXED_LAYER_BASE).contains(&handle).then(|| FIXED_LAYER_BASE - handle)
}

/// The `node_handle` that selects the one-record solve of lazy-list item
/// `handle` (`computed::item_solve`): the item's container reduced to the
/// item, without its padding, for a host that virtualizes the container's
/// children. Encoded as `i64::MIN + handle`.
pub const fn item_wrapper_handle(handle: NodeHandle) -> NodeHandle {
    NodeHandle::MIN + handle
}

/// The item an [`item_wrapper_handle`] selects, if `handle` is one.
pub(crate) fn item_wrapper_target(handle: NodeHandle) -> Option<NodeHandle> {
    (handle < ITEM_WRAPPER_LIMIT).then(|| handle - NodeHandle::MIN)
}

/// `i64` slots per [`layout_children`] entry: `[handle, flags]`.
pub const CHILD_ENTRY_LEN: usize = 2;

/// A [`layout_children`] entry flag, never set in an output record: the child
/// is a hoisted `position: fixed` descendant laid out by this Screen or
/// wrapper while its tree parent's record for it is `FLAG_EXCLUDED`. A host
/// whose tree parent composes such a node itself skips it here.
pub const CHILD_FLAG_HOISTED: u32 = 1 << 8;

/// The host's measure callback failed. The solve is abandoned and the entry
/// point returns [`ERR_HOST_FAILURE`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostFailure;

/// The platform's answers to the solver's content-size questions, indexed by
/// record (README.md §4).
pub trait MeasureBridge {
    /// Border-box size of child `child` for `input` (`run_mode` is always
    /// `RUN_COMPUTE_SIZE`, `min_*` always 0). A child that is itself a
    /// container answers with `layout_solve(child_handle, input)`.
    fn measure(&mut self, child: usize, input: &WireInput) -> Result<Size<f32>, HostFailure>;

    /// First baseline of child `child` at border-box `size`: `Some(b)`;
    /// `None` or `Some(±inf)` when the child has none (the solver synthesizes
    /// it); `Some(NaN)` when the host can't tell yet (not measured at `size`),
    /// which keeps the solve out of the cache.
    fn baseline(&mut self, child: usize, size: Size<f32>) -> Result<Option<f32>, HostFailure>;

    /// Whether the host resolves each container's own first baseline from the
    /// record flagged `FLAG_BASELINE_SOURCE` after measuring its children
    /// ([`LayoutHost::defers_first_baseline`]). Then [`Self::baseline`] is
    /// asked only for `baseline`-aligned children, and the header's
    /// `first_baseline` is `NaN` unless that child's baseline was asked.
    fn defers_first_baseline(&self) -> bool {
        false
    }

    /// Whether the host calls [`SolveCache::mark_dirty`] whenever the content
    /// size of a node of type `t` may change without a tree edit (an input's
    /// text, an image load). Such children's answers then keep a solve
    /// cacheable; other host-sized types (see [`tree_sized`]) never do.
    fn notifies_dirty(&self, t: NodeType) -> bool {
        let _ = t;
        false
    }
}

/// Host platform family for unstyled native control layout metrics (`sys.platform`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum LayoutPlatform {
    /// Unpublished `sys.platform` on host-neutral builds (`48.0` dp fallback for unstyled inputs).
    #[default]
    Unspecified,
    /// Material 3 metrics (`"android"`, `"flutter"`): unstyled single-line `Input` is `56.0` dp.
    Android,
    /// Apple system control metrics (`"ios"`, `"macos"`): unstyled rounded-border `Input` is
    /// `34.0` pt.
    Ios,
    /// Browser / web metrics (`"web"`): unstyled `Input` is `48.0` px.
    Web,
}

impl LayoutPlatform {
    /// Default platform when `sys.platform` is unpublished in the viewport's `StateStore`.
    pub const fn host_default() -> Self {
        if cfg!(target_os = "ios") {
            Self::Ios
        } else if cfg!(target_os = "android") {
            Self::Android
        } else {
            Self::Unspecified
        }
    }

    /// Parses `sys.platform` case-insensitively, falling back to [`Self::host_default`].
    pub fn from_sys(raw: Option<&str>) -> Self {
        let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
            return Self::host_default();
        };
        if s.eq_ignore_ascii_case("android") || s.eq_ignore_ascii_case("flutter") {
            Self::Android
        } else if s.eq_ignore_ascii_case("ios")
            || s.eq_ignore_ascii_case("macos")
            || s.eq_ignore_ascii_case("darwin")
        {
            Self::Ios
        } else if s.eq_ignore_ascii_case("web")
            || s.eq_ignore_ascii_case("mweb")
            || s.eq_ignore_ascii_case("dweb")
        {
            Self::Web
        } else {
            Self::host_default()
        }
    }

    /// Intrinsic height of an unstyled single-line `NODE_TYPE_INPUT` on this platform.
    pub const fn unstyled_input_height_dp(self) -> f32 {
        match self {
            Self::Android => 56.0,
            Self::Ios => 34.0,
            Self::Web | Self::Unspecified => 48.0,
        }
    }
}

/// The viewport environment a solve reads, snapshotted before the solve so no
/// lock is held across a measure callback.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LayoutEnv {
    /// `sys.viewportWidth` / `sys.viewportHeight`, in dp; 0 when unpublished.
    pub viewport: Size<f32>,
    /// `sys.active_route` (README.md §7 rule 12).
    pub active_route: Option<String>,
    /// `sys.dir`, the document direction; LTR unless it is `rtl`.
    pub root_direction: TextDirection,
    /// `sys.error_boundaries`: the whitespace-separated ids of the
    /// `ERROR_BOUNDARY`s in their error state (README.md §7 rule 4e).
    pub errored_boundaries: Vec<String>,
    /// `sys.suspense_pending`: the whitespace-separated ids of the `SUSPENSE`s
    /// whose content is pending (README.md §7 rule 4d).
    pub pending_suspense: Vec<String>,
    /// `sys.fontScale` as published. The adapter does not read it; it keys
    /// [`SolveCache`], because the hosts' text measurements scale with it.
    pub font_scale: Option<String>,
    /// `sys.platform` family for unstyled native control metrics.
    pub platform: LayoutPlatform,
    /// Thread-local display metrics for measuring `NODE_TYPE_TEXT` leaves directly in Rust
    /// via `FastText` without crossing JNI (`None` when disabled or non-default ambient style).
    pub fast_text_ctx: Option<crate::fast_text::FastTextSolveContext>,
}

impl LayoutEnv {
    /// The `sys.*` keys [`Self::from_viewport`] reads.
    const KEYS: [&'static str; 8] = [
        "sys.viewportWidth",
        "sys.viewportHeight",
        "sys.active_route",
        "sys.dir",
        "sys.error_boundaries",
        "sys.suspense_pending",
        "sys.fontScale",
        "sys.platform",
    ];

    /// Reads the keys both hosts already publish into the viewport's state
    /// store. Runs on every solve, so it reads them under one lock without
    /// copying the ones it only parses.
    pub fn from_viewport(viewport: &crate::AetherHostState) -> Self {
        let store = match viewport.state_store.lock() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        };
        let Some(store) = store else {
            return Self { platform: LayoutPlatform::host_default(), ..Self::default() };
        };
        let raw = store.with_raw_values(|values| {
            let get = |key: &str| values.get(key).map(String::as_str);
            let token = crate::EVAL_VERSION_TOKEN_PREFIX;
            let structured = |key: &&str| get(key).is_some_and(|v| v.starts_with(token));
            (!Self::KEYS.iter().any(structured)).then(|| Self::from_lookup(get))
        });
        raw.unwrap_or_else(|| {
            let values: Vec<Option<String>> =
                Self::KEYS.iter().map(|k| store.get_state((*k).to_string())).collect();
            Self::from_lookup(|key| {
                let i = Self::KEYS.iter().position(|k| *k == key)?;
                values[i].as_deref()
            })
        })
    }

    /// The environment from `get`, which answers each of [`Self::KEYS`].
    pub(super) fn from_lookup<'v>(get: impl Fn(&str) -> Option<&'v str>) -> Self {
        let dim = |key: &str| {
            get(key)
                .and_then(|v| v.trim().parse::<f32>().ok())
                .filter(|v| v.is_finite() && *v > 0.0)
                .unwrap_or(0.0)
        };
        Self {
            viewport: Size::new(dim("sys.viewportWidth"), dim("sys.viewportHeight")),
            active_route: get("sys.active_route")
                .filter(|r| !r.trim().is_empty())
                .map(str::to_string),
            root_direction: match get("sys.dir") {
                Some(d) if d.trim().eq_ignore_ascii_case("rtl") => TextDirection::Rtl,
                _ => TextDirection::Ltr,
            },
            errored_boundaries: get("sys.error_boundaries")
                .map(|ids| ids.split_whitespace().map(str::to_string).collect())
                .unwrap_or_default(),
            pending_suspense: get("sys.suspense_pending")
                .map(|ids| ids.split_whitespace().map(str::to_string).collect())
                .unwrap_or_default(),
            font_scale: get("sys.fontScale").map(str::to_string),
            platform: LayoutPlatform::from_sys(get("sys.platform")),
            fast_text_ctx: None,
        }
    }

    /// Whether the `sys.*` fields match (everything except `fast_text_ctx` and
    /// `root_direction`, which [`crate::flat_scene::FlatSceneRequest`] overrides
    /// per request and includes in [`FlatSceneKey`]).
    pub(super) fn same_sys(&self, other: &Self) -> bool {
        self.viewport == other.viewport
            && self.active_route == other.active_route
            && self.errored_boundaries == other.errored_boundaries
            && self.pending_suspense == other.pending_suspense
            && self.font_scale == other.font_scale
            && self.platform == other.platform
    }

    /// The adapter environment for one solve of `handle`. An unpublished
    /// viewport axis falls back, for the screen wrapper only, to the size the
    /// host is laying it out at (known, else definite available).
    pub(crate) fn adapter<'a>(
        &'a self,
        tokens: &'a dyn DimensionTokens,
        handle: NodeHandle,
        input: Option<&LayoutInput>,
    ) -> AdapterEnv<'a> {
        let mut viewport = self.viewport;
        if let (SCREEN_WRAPPER_HANDLE, Some(input)) = (handle, input) {
            let fallback = |known: Option<f32>, avail: aether_layout_solver::AvailableSpace| {
                known.or(avail.definite()).unwrap_or(0.0)
            };
            if viewport.width <= 0.0 {
                viewport.width =
                    fallback(input.known_dimensions.width, input.available_space.width);
            }
            if viewport.height <= 0.0 {
                viewport.height =
                    fallback(input.known_dimensions.height, input.available_space.height);
            }
        }
        AdapterEnv {
            viewport,
            tokens,
            active_route: self.active_route.as_deref(),
            root_direction: self.root_direction,
            errored_boundaries: &self.errored_boundaries,
            pending_suspense: &self.pending_suspense,
            memo: None,
            headless_disclosure: false,
            apple_metrics: self.platform == LayoutPlatform::Ios,
        }
    }
}

/// Dimension tokens from the process-wide resolver the hosts load themes
/// into, then the built-in spacing scale
/// ([`crate::token_resolver::resolve_dimension_token_key`] without theme
/// variables). Takes the read lock per lookup; the adapter only resolves
/// tokens while building a solve, never during a measure callback.
pub struct GlobalTokens;

impl DimensionTokens for GlobalTokens {
    fn dimension(&self, key: &str) -> Option<f32> {
        crate::token_resolver::resolve_dimension_token_or_builtin(key)
    }
}

/// The process-wide token resolver's generation, for [`layout_solve_cached`]:
/// a theme load changes token-sized lengths without a tree edit.
pub fn token_generation() -> u64 {
    crate::token_resolver::GLOBAL_TOKEN_RESOLVER.read().map(|r| r.generation()).unwrap_or(u64::MAX)
}

/// The solve behind `handle`, or the FFI error code.
pub(crate) fn solve_of(
    tree: &UpbNodeTree,
    handle: NodeHandle,
    env: &AdapterEnv<'_>,
) -> Result<ContainerSolve, i32> {
    if handle == SCREEN_WRAPPER_HANDLE {
        return screen_solve(tree, env).ok_or(ERR_STALE_HANDLE);
    }
    if let Some(target) = item_wrapper_target(handle) {
        if tree.node(target).is_none() {
            return Err(ERR_STALE_HANDLE);
        }
        return item_solve(tree, target, env).ok_or(ERR_INVALID_INPUT);
    }
    if let Some(target) = subtree_wrapper_target(handle) {
        if tree.node(target).is_none() {
            return Err(ERR_STALE_HANDLE);
        }
        return subtree_solve(tree, target, env).ok_or(ERR_INVALID_INPUT);
    }
    if let Some(target) = fixed_layer_target(handle) {
        if tree.node(target).is_none() {
            return Err(ERR_STALE_HANDLE);
        }
        return fixed_layer_solve(tree, target, env).ok_or(ERR_INVALID_INPUT);
    }
    if tree.node(handle).is_none() {
        return Err(ERR_STALE_HANDLE);
    }
    container_solve(tree, handle, env).ok_or(ERR_INVALID_INPUT)
}

/// The flags child `style`'s record will carry. Known before solving, so the
/// host can skip composing excluded children.
pub fn record_flags(style: &ComputedLayout) -> u32 {
    if style.display == Display::None {
        FLAG_EXCLUDED
    } else if matches!(style.position, Position::Absolute | Position::Fixed) {
        FLAG_OUT_OF_FLOW
    } else {
        0
    }
}

/// Lists `handle`'s solver children in record order as `[handle, flags]`
/// pairs (README.md §6.3). Returns the child count, writing the pairs only
/// when `out` holds `CHILD_ENTRY_LEN * count` slots (grow and retry
/// otherwise), or a negative `ERR_*`: stale handle, or `ERR_INVALID_INPUT`
/// for a node that is not a container (a leaf; a `display: contents` or
/// `display: none` node).
pub fn layout_children(
    tree: &UpbNodeTree,
    env: &LayoutEnv,
    tokens: &dyn DimensionTokens,
    handle: NodeHandle,
    out: &mut [i64],
) -> i32 {
    let entries = match layout_child_entries(tree, env, tokens, handle) {
        Ok(entries) => entries,
        Err(code) => return code,
    };
    let Ok(count) = i32::try_from(entries.len() / CHILD_ENTRY_LEN) else {
        return ERR_INVALID_INPUT;
    };
    if let Some(slots) = out.get_mut(..entries.len()) {
        slots.copy_from_slice(&entries);
    }
    count
}

/// [`layout_children`]'s `[handle, flags]` pairs for every solver child, in
/// record order, or the negative `ERR_*`. Builds the solve once, so a caller
/// that sizes its buffer from the result does not build it twice.
pub fn layout_child_entries(
    tree: &UpbNodeTree,
    env: &LayoutEnv,
    tokens: &dyn DimensionTokens,
    handle: NodeHandle,
) -> Result<Vec<i64>, i32> {
    let solve = solve_of(tree, handle, &env.adapter(tokens, handle, None))?;
    if i32::try_from(solve.children.len()).is_err() {
        return Err(ERR_INVALID_INPUT);
    }
    let mut entries = Vec::with_capacity(CHILD_ENTRY_LEN * solve.children.len());
    for child in &solve.children {
        let hoisted = if child.hoisted { CHILD_FLAG_HOISTED } else { 0 };
        entries.push(child.handle);
        entries.push(i64::from(record_flags(&child.style) | hoisted));
    }
    Ok(entries)
}

/// Solves container `handle` for `input` and writes the output buffer
/// (README.md §6.2). Returns the number of records written (0 in
/// `RUN_COMPUTE_SIZE`, which writes the header only) or a negative `ERR_*`.
pub fn layout_solve(
    tree: &UpbNodeTree,
    env: &LayoutEnv,
    tokens: &dyn DimensionTokens,
    handle: NodeHandle,
    input: &WireInput,
    bridge: &mut dyn MeasureBridge,
    out: &mut [f32],
) -> i32 {
    match solve_frames(tree, env, tokens, handle, input, bridge, out.len(), None) {
        Ok(solved) => {
            record::write_output(out, &solved.header, &solved.frames).unwrap_or_else(|e| e.code())
        }
        Err(code) => code,
    }
}

/// One container's solve before it is written to a buffer.
pub(super) struct Solved {
    pub(super) header: OutputHeader,
    pub(super) frames: Vec<ChildFrame>,
    /// Whether every host answer the solve used is a pure function of the
    /// tree, so [`SolveCache`] may reuse the result (see [`BridgeHost`]).
    pub(super) cacheable: bool,
}

/// The solve cache a [`layout_solve_cached`] solve reads, with the token
/// generation its entries are keyed by.
#[derive(Clone, Copy)]
pub(super) struct CacheCtx<'a> {
    pub(super) cache: &'a SolveCache,
    pub(super) token_generation: u64,
}

/// [`layout_solve`] without the buffer write. `out_len` is the caller's
/// buffer length, checked before any callback runs. With `cache`, a
/// container child whose size query the cache already answers is not asked
/// of the host.
#[allow(clippy::too_many_arguments)]
pub(super) fn solve_frames(
    tree: &UpbNodeTree,
    env: &LayoutEnv,
    tokens: &dyn DimensionTokens,
    handle: NodeHandle,
    input: &WireInput,
    bridge: &mut dyn MeasureBridge,
    out_len: usize,
    cache: Option<CacheCtx<'_>>,
) -> Result<Solved, i32> {
    let input = LayoutInput::from_wire(input).map_err(|e| e.code())?;
    let build = || solve_of(tree, handle, &env.adapter(tokens, handle, Some(&input)));
    // The screen wrapper's adapter reads the input when the viewport is
    // unpublished, so its solve is not a function of the tree alone.
    let base = match cache {
        Some(ctx) if handle != SCREEN_WRAPPER_HANDLE => {
            ctx.cache.base(tree, env, ctx.token_generation, handle, build)?
        }
        _ => std::sync::Arc::new(SolveBase::new(build()?)),
    };
    let resolved;
    let (solve, styles) = match (item_wrapper_target(handle), input.parent_size.height) {
        (Some(_), Some(basis)) => {
            // The host passes the scroll's content-box height as the item
            // wrapper's `parent_h` (README.md §6.3).
            let mut solve = base.solve.clone();
            resolve_item_percent_heights(&mut solve, basis);
            resolved = SolveBase::new(solve);
            (&resolved.solve, &resolved.styles)
        }
        _ => (&base.solve, &base.styles),
    };
    let layout = input.run_mode == RunMode::PerformLayout;
    let records = if layout { solve.children.len() } else { 0 };
    if out_len < record::required_len(records) {
        return Err(ERR_BUFFER_TOO_SMALL);
    }
    let replaced: Vec<bool> = solve
        .children
        .iter()
        .map(|c| {
            !tree.node(c.handle).is_some_and(|n| {
                let t = n.r#type();
                tree_sized(t) || bridge.notifies_dirty(t)
            })
        })
        .collect();
    let mut frames = vec![ChildFrame::default(); records];
    let mut host = BridgeHost {
        bridge,
        failed: false,
        host_sized: &replaced,
        cacheable: true,
        fast_text_ctx: env.fast_text_ctx,
        tree,
        tokens,
        children: &solve.children,
        cache: cache.map(|c| (c, env)),
    };
    let result = solve_container(&solve.style, styles, &input, &mut host, &mut frames);
    if host.failed {
        return Err(ERR_HOST_FAILURE);
    }
    let output = result.map_err(|e| e.code())?;
    let header = OutputHeader {
        size: output.size,
        revision: tree.revision(),
        content_size: content_box(&solve.style, output.size, input.parent_size.width),
        first_baseline: output.first_baseline,
    };
    Ok(Solved { header, frames, cacheable: host.cacheable })
}

/// Adapts a [`MeasureBridge`] to the solver's infallible [`LayoutHost`]: the
/// first failure stops further callbacks (a pending JVM exception forbids
/// them) and fails the solve.
///
/// It also notes answers that may change while the tree does not, which make
/// the solve uncacheable: a child whose content size the host decides (an
/// image's natural size, a loaded `LAZY_VIEW`, a platform view; anything not
/// [`tree_sized`]) measured with an unknown axis, unless the host reports its
/// changes ([`MeasureBridge::notifies_dirty`]), and a baseline the host could
/// not answer yet (Android answers once the child is measured).
struct BridgeHost<'a> {
    bridge: &'a mut dyn MeasureBridge,
    failed: bool,
    /// Per child: whether its content size is the host's (not [`tree_sized`])
    /// and changes to it are not reported.
    host_sized: &'a [bool],
    cacheable: bool,
    fast_text_ctx: Option<crate::fast_text::FastTextSolveContext>,
    tree: &'a UpbNodeTree,
    tokens: &'a dyn DimensionTokens,
    children: &'a [crate::computed::SolveChild],
    /// The cache and environment of a cached solve, for [`Self::cached_size`].
    cache: Option<(CacheCtx<'a>, &'a LayoutEnv)>,
}

impl BridgeHost<'_> {
    /// The size of container child `child` for `input` when [`SolveCache`]
    /// holds its `RUN_COMPUTE_SIZE` solve for that input.
    ///
    /// The hosts answer a container child's size query with exactly that
    /// solve (a flattened group solves it in place; a composed container
    /// through its side channel), with `min_w`/`min_h` 0. A stored entry is
    /// cacheable, so answering from it keeps this solve cacheable and saves
    /// the host round trip and its nested native call. Host-sized children
    /// (such as a `LAZY_VIEW`, which solves as an empty container before it
    /// loads and is measured as a host leaf once loaded) are always asked of
    /// the host.
    fn cached_size(&self, child: usize, input: &LayoutInput) -> Option<Size<f32>> {
        if self.host_sized.get(child).copied().unwrap_or(true) {
            return None;
        }
        let (ctx, env) = self.cache?;
        let c = self.children.get(child)?;
        if !matches!(c.style.display, Display::Flex | Display::Overlay) {
            return None;
        }
        let mut wire = input.to_wire();
        wire.run_mode = aether_layout_solver::host::RUN_COMPUTE_SIZE;
        wire.min_w = 0.0;
        wire.min_h = 0.0;
        let key = SolveKey::new(c.handle, &wire);
        ctx.cache.cached_size(self.tree, env, ctx.token_generation, &key)
    }
}

/// Node types whose measured size is not a function of the tree, the
/// environment and the font scale, but the host's: media and vectors whose
/// natural size arrives when they load, platform and custom views, lazily
/// loaded content, and inputs whose content the user edits without a tree
/// edit. Text, containers (whose own solves decide their cacheability) and
/// the fixed-size native controls (buttons, checkboxes, switches, ...) are
/// tree-sized.
pub(crate) fn tree_sized(t: NodeType) -> bool {
    !matches!(
        t,
        NodeType::Image
            | NodeType::Video
            | NodeType::Svg
            | NodeType::Html
            | NodeType::Custom
            | NodeType::Audio
            | NodeType::Icon
            | NodeType::SegmentedControl
            | NodeType::LazyView
            | NodeType::SubLayoutRef
            | NodeType::Input
            | NodeType::Picker
            | NodeType::DatePicker
    )
}

impl LayoutHost for BridgeHost<'_> {
    fn measure(&mut self, child: usize, input: &LayoutInput) -> Size<f32> {
        let known = input.known_dimensions;
        let echo = |size: Size<f32>| {
            // The solver asserts sane answers in debug builds; a host bug must
            // not become a panic across the FFI boundary.
            let sane = |v: f32| if v.is_finite() && v >= 0.0 { v } else { 0.0 };
            Size::new(
                known.width.unwrap_or(sane(size.width)),
                known.height.unwrap_or(sane(size.height)),
            )
        };
        if self.failed {
            return echo(Size::ZERO);
        }
        if self.host_sized.get(child).copied().unwrap_or(true)
            && (known.width.is_none() || known.height.is_none())
        {
            self.cacheable = false;
        }
        if let Some(size) = self.cached_size(child, input) {
            return echo(size);
        }
        if let (Some(ctx), Some(c)) = (self.fast_text_ctx, self.children.get(child)) {
            let is_rtl = c.style.direction == TextDirection::Rtl;
            if let Some(size) = crate::fast_text::measure_fast_text_in_solver(
                ctx,
                self.tree,
                self.tokens,
                c.handle,
                input,
                is_rtl,
            ) {
                return echo(size);
            }
        }
        match self.bridge.measure(child, &input.to_wire()) {
            Ok(size) => {
                // NaN on an unknown axis: the host could not answer (e.g. a child
                // container's own solve failed). It reads as 0 and is not cached.
                let unknown = |k: Option<f32>, v: f32| k.is_none() && v.is_nan();
                if unknown(known.width, size.width) || unknown(known.height, size.height) {
                    self.cacheable = false;
                }
                echo(size)
            }
            Err(HostFailure) => {
                self.failed = true;
                echo(Size::ZERO)
            }
        }
    }

    fn baseline(&mut self, child: usize, size: Size<f32>) -> Option<f32> {
        if self.failed {
            return None;
        }
        if let (Some(ctx), Some(c)) = (self.fast_text_ctx, self.children.get(child)) {
            let is_rtl = c.style.direction == TextDirection::Rtl;
            if let Some(b) = crate::fast_text::baseline_fast_text_in_solver(
                ctx,
                self.tree,
                self.tokens,
                c.handle,
                size,
                is_rtl,
            ) {
                return Some(b).filter(|v| v.is_finite());
            }
        }
        match self.bridge.baseline(child, size) {
            Ok(b) => {
                if b.is_some_and(f32::is_nan) {
                    self.cacheable = false;
                }
                b.filter(|b| b.is_finite())
            }
            Err(HostFailure) => {
                self.failed = true;
                None
            }
        }
    }

    fn defers_first_baseline(&self) -> bool {
        self.bridge.defers_first_baseline()
    }
}

/// `slots` per [`layout_insets`] answer: `[left, top, right, bottom]`.
pub const INSETS_LEN: usize = 4;

/// Writes the padding plus border of container `handle` (any handle
/// [`layout_children`] accepts) into `out` as physical `[left, top, right,
/// bottom]` dp, the edges a host insets the container's content by.
/// Percentage padding resolves against `cb_width`, the containing block's
/// width (0 when `None`). Returns [`INSETS_LEN`] or a negative `ERR_*`.
pub fn layout_insets(
    tree: &UpbNodeTree,
    env: &LayoutEnv,
    tokens: &dyn DimensionTokens,
    handle: NodeHandle,
    cb_width: Option<f32>,
    out: &mut [f32],
) -> i32 {
    let solve = match solve_of(tree, handle, &env.adapter(tokens, handle, None)) {
        Ok(solve) => solve,
        Err(code) => return code,
    };
    let Some(out) = out.get_mut(..INSETS_LEN) else { return ERR_BUFFER_TOO_SMALL };
    let lp = |v: LengthPercentage| match v {
        LengthPercentage::Length(v) => v,
        LengthPercentage::Percent(p) => cb_width.map_or(0.0, |w| w * p),
    };
    let (p, b) = (solve.style.padding, solve.style.border);
    out.copy_from_slice(&[
        lp(p.left) + b.left,
        lp(p.top) + b.top,
        lp(p.right) + b.right,
        lp(p.bottom) + b.bottom,
    ]);
    INSETS_LEN as i32
}

/// Content box of a container laid out at border-box `size`. Percentage
/// padding resolves against the containing block's width (`cb_width`, the
/// container's own `parent_w`), and against 0 when that is indefinite.
pub fn content_box(style: &ComputedLayout, size: Size<f32>, cb_width: Option<f32>) -> Size<f32> {
    let lp = |v: LengthPercentage| match v {
        LengthPercentage::Length(v) => v,
        LengthPercentage::Percent(p) => cb_width.map_or(0.0, |w| w * p),
    };
    let (p, b) = (style.padding, style.border);
    Size::new(
        (size.width - lp(p.left) - lp(p.right) - b.left - b.right).max(0.0),
        (size.height - lp(p.top) - lp(p.bottom) - b.top - b.bottom).max(0.0),
    )
}

#[path = "layout_solve_cache.rs"]
mod layout_solve_cache;
#[cfg(test)]
#[path = "layout_ffi_tests.rs"]
mod tests;

pub use layout_solve_cache::*;
