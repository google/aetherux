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

//! Pure UPB arena node tree for AetherUX.
//!
//! The parsed `UIScreen` owns a single UPB arena that backs every string, node,
//! action and expression in the layout. `UpbNodeTree` keeps that arena alive and
//! publishes a flat, breadth-first index of bare `upb_Message*` pointers into
//! it. Nothing is copied out: field reads rehydrate a zero-copy typed view over
//! the original arena memory, and tearing down a screen is a single arena free.
//!
//! # Copy-on-write updates
//!
//! A tree is an immutable value. A data update does not mutate it; it derives a
//! *new* tree with [`UpbNodeTree::with_edits`], which shares every arena with
//! its parent and differs only in the handful of nodes that changed:
//!
//! * A replaced node lives in its own small arena (an *overlay*) and the slot that used to point
//!   into the base arena is repointed at it. Its children are untouched, because the slot table --
//!   not the proto's `children` field -- is what navigation reads.
//! * A replaced child run is appended to the slot table as a fresh breadth-first block and the old
//!   run is tombstoned.
//!
//! Every handle issued by the parent tree therefore remains valid in the
//! derived tree, with the same generation; only handles to tombstoned slots
//! stop resolving. A reader holding the previous `Arc` keeps a consistent old
//! snapshot, and nothing it can reach is freed under it. The generation only
//! changes on a layout load, a sub-layout splice, or a [compaction]
//! (`UpbNodeTree::compacted`).
//!
//! There is deliberately no mirrored node struct, no attribute map, and no JSON
//! anywhere in this module.

use aether_style_kv::CssKeyword;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;

use crate::layout_rust_proto as layout_proto;
use layout_proto::{UINode, UINodeView, UIScreen};
use protobuf::{MessageViewInterop, Parse as _};

/// Field-by-field copiers generated from `layout.proto` by
/// `tools/gen_node_accessors.py`, so a field added to the schema cannot be
/// silently dropped by the copy-on-write path.
mod shallow_copy {
    use crate::layout_rust_proto as layout_proto;
    include!(env!("NODE_SHALLOW_COPY_RS"));
}
pub use shallow_copy::{copy_node_shallow, copy_screen_shallow};

/// Trailing development marker appended by the JIT pipeline: 32 bytes of build
/// id followed by a 4 byte magic sentinel. The sentinel itself is owned by the
/// generated `aether_build_version` crate so every producer and consumer
/// agrees on it.
const DEV_MAGIC_MARKER: [u8; 4] = ::aether_build_version::DEV_MAGIC_MARKER;
const DEV_BUILD_ID_LEN: usize = 32;
pub const DEV_MARKER_TOTAL_LEN: usize = DEV_BUILD_ID_LEN + DEV_MAGIC_MARKER.len();

/// Opaque, generation-tagged reference to a node inside a [`UpbNodeTree`].
///
/// The handle is a single primitive so it can cross JNI as a `jlong` through a
/// `@CriticalNative` method and cross the Swift boundary as an `Int64`, with no
/// boxing and no marshalling. Layout is `(generation << 32) | (epoch << 24) | index`.
///
/// A generation tag rather than a bare machine pointer is what makes retaining
/// a handle across an arena teardown safe: a stale handle fails the generation
/// check and resolves to `None` instead of dereferencing freed arena memory.
pub type NodeHandle = i64;

/// Sentinel returned whenever a node cannot be resolved.
pub const INVALID_NODE_HANDLE: NodeHandle = -1;

/// "No slot" marker for the index links inside [`NodeSlot`].
const NO_SLOT: i32 = -1;

/// "No overlay" marker: the slot's node lives in the root or a spliced arena.
const NO_OVERLAY: i32 = -1;

/// Top bit of [`NodeSlot::child_count`]. When set, the node's children are
/// the slots listed in `UpbNodeTree::child_lists` (in order) rather than the
/// contiguous run at `child_start`, and the low 31 bits still hold the count.
///
/// Set only by [`TreeEdit::ReconcileChildren`], which keeps existing children
/// in their slots -- slot indices *are* handles -- and so cannot keep a
/// parent's children contiguous once an item is appended, inserted, removed,
/// or moved. Every internal reader goes through `children_len`,
/// `nth_child_index`, or `child_slots`; hosts only ever see `child`,
/// `child_count`, and `index_in_parent`, so neither representation leaks.
const CHILD_LIST_EXPLICIT: u32 = 1 << 31;

/// A handle's low 32 bits are `epoch << SLOT_EPOCH_SHIFT | index`: the slot index in the low
/// 24 bits and the slot's reuse epoch (`UpbNodeTree::slot_epoch`) above it.
const SLOT_EPOCH_SHIFT: u32 = 24;
const SLOT_INDEX_MASK: u32 = (1 << SLOT_EPOCH_SHIFT) - 1;

/// One step of the FNV-1a-style mix [`UpbNodeTree::slot_shape`] and
/// [`UpbNodeTree::node_shape`] fold a subtree's preorder child counts with.
#[inline]
fn shape_mix(h: u64, v: u64) -> u64 {
    (h ^ v).wrapping_mul(0x0000_0100_0000_01B3)
}
const SHAPE_SEED: u64 = 0xCBF2_9CE4_8422_2325;

/// Monotonic source of node tree generations. Starts at 1 so that a zeroed handle is
/// never mistaken for a live node.
static NEXT_GENERATION: AtomicU32 = AtomicU32::new(1);

#[inline]
fn next_generation() -> u32 {
    let generation = NEXT_GENERATION.fetch_add(1, Ordering::Relaxed);
    if generation == 0 {
        // Wrapped after 2^32 screen loads; skip the reserved zero value.
        NEXT_GENERATION.fetch_add(1, Ordering::Relaxed)
    } else {
        generation
    }
}

/// Stable 64-bit FNV-1a over raw bytes, used to bucket node ids without
/// allocating an owned `String` key per node.
pub use aether_common::fnv1a_64;

/// Flat index record for one node.
///
/// Children are laid out contiguously because the tree is flattened
/// breadth-first, so a node only needs the offset of its first child and a
/// count. No per-node collection is allocated. 56 bytes, so deriving a tree
/// clones the whole table with one `memcpy`.
#[derive(Clone, Copy, Debug)]
struct NodeSlot {
    /// Bare `upb_Message*` for this `UINode`, owned by one of the tree's
    /// arenas. Null marks a *tombstone*: a slot whose node was replaced by an
    /// edit. `index_of` fails closed on it, so a handle to a tombstoned slot
    /// resolves to nothing rather than to whatever replaced the node.
    raw: *const c_void,
    /// Index of the parent slot, or -1 for the root.
    parent: i32,
    /// Index of the first child slot, or -1 when there are no children.
    child_start: i32,
    /// Number of contiguous child slots beginning at `child_start`, or, with
    /// [`CHILD_LIST_EXPLICIT`] set, the length of this slot's entry in
    /// `UpbNodeTree::child_lists`. Read it through `children_len`.
    child_count: u32,
    /// Slot index of `hover_style`, or -1 when the node has none.
    ///
    /// Style variants are `UINode`s in the same arena, so indexing them as
    /// ordinary slots makes every field accessor work on them unchanged. They
    /// are deliberately *not* children: they are excluded from `child_count`
    /// and appended after the child run, so the contiguous-sibling invariant
    /// that `child()` depends on still holds, and traversal never walks into
    /// a style variant by accident.
    hover: i32,
    /// Slot index of `active_style`, or -1 when the node has none.
    active: i32,
    /// Index into `UpbNodeTree::overlays` of the arena this node lives in, or
    /// -1 for the root arena and spliced sub-layout arenas. What keeps an
    /// overlay alive is the count of slots charged to it, so a node can be
    /// replaced again without freeing the arena its children still live in.
    overlay: i32,
    /// Precomputed 64-bit bitmask of non-default style submessages, scalar
    /// layout/paint properties, interaction/accessibility traits, and
    /// reactivity flags so mobile renderers can gate modifier segments and
    /// skip C-ABI / JNI field probes in a single read.
    render_flags: u64,
    /// Low 64-bit word of precomputed scalar typography (`font_size_bits` in bits `0..32`,
    /// `color_argb` in bits `32..64`).
    typo_lo: u64,
    /// High 64-bit word of precomputed scalar typography (`line_height_bits` in bits `0..32`,
    /// `font_weight`, dimension/color kind codes, `font_style`, `font_family`, `text_decoration`,
    /// `text_align`, `text_transform`, and `TYPO_FLAG_*` bits in `32..64`).
    typo_hi: u64,
}

// The render-flag bit layout and the node-local flag computation live in the shared
// `aether_render_flags` crate so the web SSR computes exactly the same bits.
pub use aether_render_flags::*;

/// One copy-on-write arena: an owned node whose arena backs `live_slots`
/// slots of the table.
#[derive(Clone)]
struct Overlay {
    /// `None` once every slot charged to this arena has been tombstoned or
    /// repointed; the entry is then recycled through `free_overlays`.
    node: Option<Arc<UINode>>,
    live_slots: u32,
    stamp: u64,
}

/// Two-level id index so deriving a tree does not clone the whole map.
///
/// `base` is built once per generation and shared by every tree derived from
/// it; `added` holds the ids of nodes appended by edits and is small. Buckets
/// may name tombstoned or repointed slots -- lookups verify the id stored in
/// the arena, so a stale bucket entry costs one comparison and never returns
/// the wrong node.
#[derive(Clone, Default)]
struct IdIndex {
    base: Arc<HashMap<u64, Vec<u32>>>,
    added: HashMap<u64, Vec<u32>>,
}

impl IdIndex {
    fn add(&mut self, hash: u64, index: u32) {
        self.added.entry(hash).or_default().push(index);
    }

    /// Drops an `added` entry. `base` is immutable and shared; its stale
    /// entries are filtered at lookup instead.
    fn forget(&mut self, hash: u64, index: u32) {
        if let Some(bucket) = self.added.get_mut(&hash) {
            bucket.retain(|&i| i != index);
            if bucket.is_empty() {
                self.added.remove(&hash);
            }
        }
    }

    fn capacity(&self) -> usize {
        self.base.capacity() + self.added.capacity()
    }
}

/// Ordered child list of a parent reconciled by
/// [`TreeEdit::ReconcileChildren`] whose children are no longer contiguous.
#[derive(Debug)]
struct ChildList {
    /// Child slot indices, in child order.
    order: Vec<u32>,
    /// Child slot index to its position in `order`, so `index_in_parent`
    /// stays O(1).
    position: HashMap<u32, u32>,
}

/// Owned iterator over a node's child slot indices. Holding an `Arc` (or a
/// range) rather than a borrow lets callers mutate the tree while walking.
enum ChildSlots {
    Run(Range<u32>),
    List(Arc<ChildList>, usize),
}

impl Iterator for ChildSlots {
    type Item = usize;

    #[inline]
    fn next(&mut self) -> Option<usize> {
        match self {
            ChildSlots::Run(range) => range.next().map(|i| i as usize),
            ChildSlots::List(list, cursor) => {
                let index = *list.order.get(*cursor)?;
                *cursor += 1;
                Some(index as usize)
            }
        }
    }
}

/// The interaction-state combo slots of one node whose set defines states beyond a lone hover or
/// pressed (`UpbNodeTree::combo_slots`): `slots[c]` is the slot of combo `c` of the node's set
/// (bit `i` of `c` is the set's `i`-th state), `slots[0]` the node itself, the lone-hover and
/// lone-pressed combos its `NodeSlot::hover` / `active` slots, and every other combo a synthetic
/// slot over the empty node, like those.
#[derive(Clone, Debug)]
struct ComboSlots {
    /// `StyleSet.interaction_states` of the set the slots were placed for.
    states: u32,
    slots: Box<[i32]>,
}

impl ComboSlots {
    /// The combo indices whose slot this table owns: every combo but the base (the node itself)
    /// and the lone-hover / lone-pressed ones (the node's `hover` / `active` slots).
    fn owned_combos(states: u32) -> impl Iterator<Item = u32> {
        use crate::token_resolver::{STYLE_STATE_HOVER, STYLE_STATE_PRESSED};
        (1..1u32 << states.count_ones()).filter(move |&c| {
            let mask = mask_for_combo(states, c);
            mask != STYLE_STATE_HOVER && mask != STYLE_STATE_PRESSED
        })
    }

    /// The slots this table owns (see [`Self::owned_combos`]).
    fn owned(&self) -> impl Iterator<Item = usize> + '_ {
        Self::owned_combos(self.states)
            .filter_map(|c| self.slots.get(c as usize).copied())
            .filter(|&s| s >= 0)
            .map(|s| s as usize)
    }
}

/// The active mask combo `combo` of a set whose states are `states` stands for: the inverse of
/// [`crate::token_resolver::combo_index_for_mask`] (bit `i` of `combo` is the set's `i`-th state).
fn mask_for_combo(states: u32, combo: u32) -> u32 {
    let mut mask = 0;
    let mut bit_index = 0;
    let mut rest = states;
    while rest != 0 {
        let bit = rest & rest.wrapping_neg();
        if combo & (1 << bit_index) != 0 {
            mask |= bit;
        }
        bit_index += 1;
        rest &= rest - 1;
    }
    mask
}

/// A parsed layout tree held entirely in UPB arena memory.
pub struct UpbNodeTree {
    /// Root screen. Owning this keeps the backing arena alive; `raw` pointers
    /// with no overlay point into it. Shared with every tree derived from
    /// this one, so a derivation never copies or frees the arena.
    screen: Arc<UIScreen>,
    /// Spliced sub-layout screens. Each owns its own arena; holding them here
    /// ties their lifetime to this tree so spliced nodes stay valid without
    /// copying them into the root arena.
    aux_screens: Vec<Arc<UIScreen>>,
    /// Placeholder node (`upb_Message*` as `usize`) to the index in
    /// `aux_screens` of the sub-layout attached to it. Consulted during
    /// indexing so a spliced root is emitted as a regular child of its
    /// placeholder, which is what keeps sibling slots contiguous.
    sub_layouts: HashMap<usize, usize>,
    /// Copy-on-write arenas, one per replaced node or appended child. Indexed
    /// by `NodeSlot::overlay`.
    overlays: Vec<Overlay>,
    /// Recycled `overlays` entries.
    free_overlays: Vec<u32>,
    /// Number of `overlays` entries currently holding an arena.
    live_overlays: usize,
    /// Breadth-first flattened node index.
    slots: Vec<NodeSlot>,
    /// Explicit child lists of parents flagged [`CHILD_LIST_EXPLICIT`], keyed
    /// by parent slot index. Empty unless `ReconcileChildren` produced a
    /// non-contiguous list; cleared by any reindex (load, splice, compaction).
    child_lists: HashMap<u32, Arc<ChildList>>,
    /// Parallel table of pre-packed character-range text spans and coalesced
    /// inline child strings for `NODE_TYPE_TEXT` slots (`None` for all other
    /// slots).
    slot_text_extras: Vec<Option<SlotTextExtras>>,
    /// Parallel table of flat-canvas classifications, one per entry of `slots` (tombstones
    /// included). Pushed, cloned, cleared, and re-aggregated in lockstep with `slots`.
    slot_flat: Vec<SlotFlatClass>,
    /// Parallel table of each slot's resolved style (`LayoutStyle` message pointer, or null):
    /// the node's own `layout_style` when it carries one (an override node, or an unlinked
    /// screen), else its `StyleSet`'s shared style from the core's `StyleTable`. Every renderer
    /// reads node style through [`UpbNodeTree::style`], so a linked node never carries a copy.
    slot_style: Vec<*const c_void>,
    /// Keeps the shared styles `slot_style` points at alive, keyed by message pointer. Shared by
    /// every tree derived from this one: a token reload replaces the table's cached styles, but
    /// a live tree keeps reading the ones it indexed until it is reindexed.
    style_keep: Arc<std::sync::Mutex<HashMap<usize, Arc<layout_proto::LayoutStyle>>>>,
    /// Slot index to `(own style, merged style)` pointers (`slot_style` entries) for the slots
    /// whose `slot_style` is their own style with inherited text properties merged in
    /// ([`upb_node_tree_inherit`]). A slot whose `slot_style` no longer equals the recorded
    /// merged pointer has been restyled since, and `slot_style` is its own style again.
    inherited_styles: HashMap<u32, (usize, usize)>,
    /// The text context the root inherits (a serialized `TextStyle` of inherited properties),
    /// for a tree mounted under a node of another tree: a lazy view's layout inherits from the
    /// node it is mounted under in the parent page, as on the web
    /// ([`Self::with_root_text_context`]). `None` for a page.
    root_text_context: Option<Arc<[u8]>>,
    /// The empty node a synthetic style-variant slot points at: a set's hover / pressed combo
    /// has no node of its own, only a style (in `slot_style`).
    empty_variant: Arc<UINode>,
    /// Owner slot index to its [`ComboSlots`], for the nodes whose set defines an interaction
    /// state combo besides the lone hover and lone pressed ones (`NodeSlot::hover` / `active`):
    /// hovered-and-pressed, focus, focus-visible and their mixes. Most nodes have none, so this
    /// is a side table rather than a `NodeSlot` field. Read through [`UpbNodeTree::state_style`].
    combo_slots: HashMap<u32, Arc<ComboSlots>>,
    /// Number of tombstoned entries in `slots`.
    tombstones: usize,
    /// Reuse epoch of each slot, parallel to `slots` and stamped into its handles
    /// ([`SLOT_EPOCH_SHIFT`]). Bumped when a tombstoned slot is recycled for a new node, so a
    /// handle to the node that used to live there fails closed, as a tombstone's does.
    slot_epoch: Vec<u8>,
    /// Tombstoned child subtrees whose slots can host a new subtree of the same shape, by shape
    /// ([`UpbNodeTree::slot_shape`]): a repeater replacing or removing items reuses the dead
    /// items' slots for the ones it mounts instead of growing the table.
    free_subtrees: HashMap<u64, std::collections::VecDeque<u32>>,
    /// Node id to slot index.
    id_index: IdIndex,
    /// Generation stamped into every handle this tree issues. Re-stamped on
    /// every reindex so handles from a previous shape fail closed; preserved
    /// across `with_edits`, which is the whole point of that path.
    generation: u32,
    /// Incremented by every `with_edits`. Lets a host tell two trees of the
    /// same generation apart without comparing pointers.
    revision: u64,
    /// Wire size of the input protobuf payload(s) backing this tree's UPB arena(s).
    wire_bytes: usize,
    /// Total wire size of the sub-layout payloads spliced in by
    /// [`UpbNodeTree::attach_sub_layout`].
    ///
    /// Tracked separately from `wire_bytes` because each spliced screen owns
    /// its *own* arena, held alive by `aux_screens`. Folding them into
    /// `wire_bytes` would be wrong for the root-arena estimate; omitting them
    /// entirely -- which is what the estimator did before this gauge existed --
    /// makes `estimated_bytes` report only the root payload for a tree whose
    /// real footprint includes every spliced one.
    ///
    /// This is a sum over *every* `attach_sub_layout` call, which is a strictly
    /// larger set than the screens the index can reach: re-attaching to the
    /// same placeholder rebinds `sub_layouts` but only appends to
    /// `aux_screens`, leaving the previous screen resident and unreachable. So
    /// the indexed nodes are never a substitute for this figure -- see
    /// `estimated_bytes`.
    aux_wire_bytes: usize,
    /// Number of entries in `slots` whose node lives in an `aux_screens` arena
    /// rather than the root one.
    ///
    /// Recorded by `reindex` so `estimated_bytes` can charge the root arena by
    /// node count without also charging the spliced arenas that way, since
    /// those are accounted from `aux_wire_bytes` instead.
    aux_slots: usize,
    /// Non-zero template archetype identifier when this tree originates from a cached
    /// `TemplateArchetype` (`upb_parser.rs`), allowing `flat_scene::build_flat_scene` to reuse a
    /// pre-built `FlatSceneSnapshot` across mounts by re-stamping the tree's `generation`.
    archetype_id: u64,
    /// Amount this tree currently contributes to [`ACTIVE_UPB_TREE_BYTES`].
    ///
    /// Recorded rather than recomputed at teardown so the decrement is
    /// guaranteed to cancel the increment exactly, even if `estimated_bytes()`
    /// changes its formula or the tree is reshaped by `attach_sub_layout`.
    accounted_bytes: u64,
    /// Whether any node has a `TEXT_COLOR` transition track (§17.3), computed on first use: gates
    /// [`Self::text_color_transition_source`] so texts pay nothing on screens without one.
    text_color_tracks: std::sync::OnceLock<bool>,
}

/// Global counter of rejected oversize layout payloads across FFI boundaries.
pub static LAYOUT_BUDGET_EXCEEDED_COUNT: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);

/// Bytes currently held by every live [`UpbNodeTree`] in the process.
///
/// Reported as `AetherMemoryStats::active_upb_tree_bytes`. There is no registry
/// of live trees to walk -- a tree is reachable only from whatever `Arc` happens
/// to hold it (a viewport's `render_tree`, the pre-derived cache, a caller's
/// local) -- so the number is maintained as a gauge: every tree adds its
/// estimate when it is indexed and removes exactly that amount when it is
/// dropped. Accounting at the type's own lifecycle rather than at each call
/// site is what makes it impossible for a new owner to forget to report.
///
/// Trees derived by `with_edits` share arenas with their parent but are each
/// charged in full, so the gauge over-reports by one arena while both the old
/// and the new tree are alive -- the length of one publish.
pub static ACTIVE_UPB_TREE_BYTES: AtomicU64 = AtomicU64::new(0);

/// Moves `counter` from `previous` to `current`.
///
/// Saturating, because a gauge that has drifted must not wrap to `u64::MAX` and
/// report an exabyte of resident layout memory on a dashboard.
fn apply_gauge_delta(counter: &AtomicU64, previous: u64, current: u64) {
    if current >= previous {
        counter.fetch_add(current - previous, Ordering::Relaxed);
    } else {
        let decrement = previous - current;
        let _ = counter.try_update(Ordering::Relaxed, Ordering::Relaxed, |live| {
            Some(live.saturating_sub(decrement))
        });
    }
}

// SAFETY: `UpbNodeTree` is immutable once published. The UPB arenas and the
// messages within them -- the root screen, the spliced screens and every
// overlay -- are never mutated after they are indexed, and concurrent readers
// of a upb arena are safe; only allocation requires exclusivity. `with_edits`
// mutates only the not-yet-published tree it is building. The raw pointers are
// owned by `screen`/`aux_screens`/`overlays`, which are moved together with the
// struct and outlive every pointer.
unsafe impl Send for UpbNodeTree {}
unsafe impl Sync for UpbNodeTree {}

/// Removes this tree's contribution to [`ACTIVE_UPB_TREE_BYTES`].
///
/// The gauge is only honest if teardown is accounted as reliably as
/// construction, and a tree's owner is an `Arc` whose last release can happen
/// anywhere -- a viewport swap, a cache eviction, a trim. `Drop` is the one
/// place all of those converge.
impl Drop for UpbNodeTree {
    fn drop(&mut self) {
        apply_gauge_delta(&ACTIVE_UPB_TREE_BYTES, self.accounted_bytes, 0);
    }
}

/// Whether an unlinked payload has been reported ([`strip_unlinked_styles`]).
static UNLINKED_STYLES_REPORTED: AtomicBool = AtomicBool::new(false);

/// Drops the authored inline styles of every node of `screen`: its `layout_style`,
/// `hover_style` and `active_style` (and any `applied_style_overrides`, which only the core
/// writes). Native clients style nodes only through the linked `StyleTable` (sets, switch cases,
/// typed `StyleOverride`s); the linker folds authored inline styles into sets and clears them, so
/// a linked payload carries none and this only reads. A node's own `layout_style` is the core's,
/// written after ingest. Returns how many nodes carried any; the first payload that does is
/// reported once per process.
pub fn strip_unlinked_styles(screen: &mut UIScreen) -> usize {
    if !screen.has_root() {
        return 0;
    }
    let stripped = strip_unlinked_node_styles(screen.root_mut());
    if stripped > 0
        && screen.style_table_hash().is_empty()
        && !UNLINKED_STYLES_REPORTED.swap(true, Ordering::Relaxed)
    {
        aether_warn!(
            "[Styles] screen '{}' was not style-linked: dropped the inline styles of {} node(s); \
             link it (aether_styles::link_tree, InlineLinker) before sending it to a client",
            screen.screen_id().to_str().unwrap_or_default(),
            stripped
        );
    }
    stripped
}

/// [`strip_unlinked_styles`] for a whole screen at ingest. A screen that carries inline styles
/// and names no style table was never linked; release builds strip and warn once (the screen
/// renders unstyled), debug builds reject it so the missing link fails loudly in tests and
/// harnesses. A linked screen (one that names its table) may still carry the inline styles the
/// web reads; those are stripped silently. Patches carry no table hash and only strip.
pub fn ingest_screen_styles(screen: &mut UIScreen) -> Result<usize, String> {
    let stripped = strip_unlinked_styles(screen);
    if cfg!(debug_assertions) && stripped > 0 && screen.style_table_hash().is_empty() {
        return Err(format!(
            "unlinked screen '{}': {} node(s) carry inline styles and the screen names no style \
             table; link it (aether_styles::InlineLinker, or TestLinker in tests) before \
             mounting",
            screen.screen_id().to_str().unwrap_or_default(),
            stripped
        ));
    }
    Ok(stripped)
}

/// [`strip_unlinked_styles`] for `node` and its subtree.
pub fn strip_unlinked_node_styles(mut node: layout_proto::UINodeMut<'_>) -> usize {
    let mut stripped = 0;
    if node.has_layout_style()
        || node.has_hover_style()
        || node.has_active_style()
        || !node.applied_style_overrides().is_empty()
    {
        node.clear_layout_style();
        node.clear_hover_style();
        node.clear_active_style();
        node.applied_style_overrides_mut().clear();
        stripped += 1;
    }
    let count = node.children().len();
    for i in 0..count {
        if let Some(child) = node.children_mut().get_mut(i) {
            stripped += strip_unlinked_node_styles(child);
        }
    }
    stripped
}

impl std::fmt::Debug for UpbNodeTree {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UpbNodeTree")
            .field("node_count", &self.node_count())
            .field("tombstones", &self.tombstones)
            .field("overlays", &self.live_overlays)
            .field("generation", &self.generation)
            .field("revision", &self.revision)
            .field("estimated_bytes", &self.estimated_bytes())
            .finish()
    }
}

impl UpbNodeTree {
    /// Parses a layout payload into a single arena-backed node tree.
    ///
    /// Accepts a `LayoutResponse` envelope, a `RepositoryBundle`, or a bare
    /// `UIScreen`, with or without the trailing JIT development marker.
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > crate::constants::SECURITY_MAX_LAYOUT_PROTO_BYTES {
            LAYOUT_BUDGET_EXCEEDED_COUNT.fetch_add(1, Ordering::Relaxed);
            return Err(format!(
                "Layout payload ({} bytes) exceeds safety ceiling ({} bytes)",
                bytes.len(),
                crate::constants::SECURITY_MAX_LAYOUT_PROTO_BYTES
            ));
        }
        let screen = Self::parse_screen(bytes)?;
        let mut tree = Self::from_screen(screen);
        // `from_screen` accounted for the tree with `wire_bytes` still zero, so
        // the arena estimate it published was the node-count fallback. Now that
        // the real payload size is known, republish.
        tree.wire_bytes = bytes.len();
        tree.reaccount_active_bytes();
        Ok(tree)
    }

    /// Builds the flat index for an already-parsed screen, appending its route table to the
    /// active style table first.
    pub fn from_screen(mut screen: UIScreen) -> Self {
        crate::token_resolver::overlay_screen_route_styles(&mut screen);
        crate::proto_schema::register_screen_schemas(&mut screen);
        Self::populate_screen_validation_messages(&mut screen);
        let mut tree = UpbNodeTree {
            screen: Arc::new(screen),
            aux_screens: Vec::new(),
            sub_layouts: HashMap::new(),
            overlays: Vec::new(),
            free_overlays: Vec::new(),
            live_overlays: 0,
            slots: Vec::new(),
            child_lists: HashMap::new(),
            slot_text_extras: Vec::new(),
            slot_flat: Vec::new(),
            slot_style: Vec::new(),
            style_keep: Arc::default(),
            inherited_styles: HashMap::new(),
            root_text_context: None,
            empty_variant: Arc::new(UINode::new()),
            combo_slots: HashMap::new(),
            tombstones: 0,
            slot_epoch: Vec::new(),
            free_subtrees: HashMap::new(),
            id_index: IdIndex::default(),
            generation: 0,
            revision: 0,
            wire_bytes: 0,
            aux_wire_bytes: 0,
            aux_slots: 0,
            archetype_id: 0,
            accounted_bytes: 0,
            text_color_tracks: std::sync::OnceLock::new(),
        };
        tree.reindex();
        tree
    }

    /// Creates an unaccounted template copy of `self` for storage in the template
    /// archetype cache (does not contribute to `ACTIVE_UPB_TREE_BYTES` while cached).
    pub fn clone_as_archetype(&self) -> Self {
        UpbNodeTree {
            screen: Arc::clone(&self.screen),
            aux_screens: self.aux_screens.clone(),
            sub_layouts: self.sub_layouts.clone(),
            overlays: self.overlays.clone(),
            free_overlays: self.free_overlays.clone(),
            live_overlays: self.live_overlays,
            slots: self.slots.clone(),
            child_lists: self.child_lists.clone(),
            slot_text_extras: self.slot_text_extras.clone(),
            slot_flat: self.slot_flat.clone(),
            slot_style: self.slot_style.clone(),
            style_keep: Arc::clone(&self.style_keep),
            inherited_styles: self.inherited_styles.clone(),
            root_text_context: self.root_text_context.clone(),
            empty_variant: Arc::clone(&self.empty_variant),
            combo_slots: self.combo_slots.clone(),
            tombstones: self.tombstones,
            slot_epoch: self.slot_epoch.clone(),
            free_subtrees: self.free_subtrees.clone(),
            id_index: self.id_index.clone(),
            generation: self.generation,
            revision: 0,
            wire_bytes: self.wire_bytes,
            aux_wire_bytes: self.aux_wire_bytes,
            aux_slots: self.aux_slots,
            archetype_id: self.archetype_id,
            accounted_bytes: 0,
            text_color_tracks: std::sync::OnceLock::new(),
        }
    }

    #[inline]
    pub fn archetype_id(&self) -> u64 {
        self.archetype_id
    }

    #[inline]
    pub fn set_archetype_id(&mut self, archetype_id: u64) {
        self.archetype_id = archetype_id;
    }

    /// Forks a cached archetype `UpbNodeTree` into a newly mounted viewport tree
    /// with a fresh `generation` and `revision = 0`, sharing the immutable
    /// `Arc<UIScreen>` arena and `IdIndex::base` map while reusing the precomputed
    /// `slots` and `slot_text_extras`.
    pub fn fork_generation(&self) -> Self {
        let mut next = self.clone_as_archetype();
        next.generation = next_generation();
        next.reaccount_active_bytes();
        next
    }

    fn populate_screen_validation_messages(screen: &mut UIScreen) {
        if screen.messages().is_empty() {
            return;
        }
        let messages_map = aether_literal_json::screen_messages_to_map(&screen.as_view());
        if !messages_map.keys().any(|k| k.starts_with("aether.validation.")) {
            return;
        }
        let raw_locale = screen.language_tag().to_str().unwrap_or("").trim();
        let locale = if raw_locale.is_empty() { "en".to_string() } else { raw_locale.to_string() };

        fn format_bound(n: f64) -> String {
            if n.is_finite() && n == (n as i64) as f64 {
                (n as i64).to_string()
            } else {
                n.to_string()
            }
        }

        fn resolve_validation_msg(
            rtype: &str,
            min_str: &str,
            max_str: &str,
            messages_map: &std::collections::BTreeMap<
                String,
                aether_common::i18n_message::I18nMessage,
            >,
            locale: &str,
        ) -> Option<String> {
            let candidates: &[&str] = match rtype {
                "required" => &["aether.validation.required"],
                "pattern" => &["aether.validation.pattern"],
                "regex" => &["aether.validation.regex", "aether.validation.pattern"],
                "minlength" => &["aether.validation.minlength"],
                "maxlength" => &["aether.validation.maxlength"],
                "min" => &["aether.validation.min"],
                "max" => &["aether.validation.max"],
                "cel" => &["aether.validation.cel"],
                "custom" => &["aether.validation.custom", "aether.validation.cel"],
                _ => &["aether.validation.invalid"],
            };
            let matched_key = candidates.iter().copied().find(|k| messages_map.contains_key(*k))?;
            let count_str = if matches!(rtype, "maxlength" | "max") { max_str } else { min_str };
            let mut params = std::collections::BTreeMap::new();
            params.insert("min".to_string(), min_str.to_string());
            params.insert("max".to_string(), max_str.to_string());
            params.insert("count".to_string(), count_str.to_string());
            params.insert("useIsolating".to_string(), "false".to_string());
            Some(aether_common::i18n_message::resolve_and_format_message(
                messages_map,
                matched_key,
                &params,
                locale,
                &aether_common::i18n_message::FallbackI18nValueFormatter,
            ))
        }

        fn walk_node(
            node: &mut layout_proto::UINodeMut<'_>,
            messages_map: &std::collections::BTreeMap<
                String,
                aether_common::i18n_message::I18nMessage,
            >,
            locale: &str,
        ) {
            let title = node.node_title().to_str().unwrap_or("").to_string();
            let min_len = node.min_length().max(0);
            let max_len = node.max_length().max(0);
            let min_bound = if node.min_value().has_number() {
                format_bound(node.min_value().number())
            } else if node.min_value().has_iso_8601() {
                node.min_value().iso_8601().to_str().unwrap_or("0").to_string()
            } else {
                "0".to_string()
            };
            let max_bound = if node.max_value().has_number() {
                format_bound(node.max_value().number())
            } else if node.max_value().has_iso_8601() {
                node.max_value().iso_8601().to_str().unwrap_or("0").to_string()
            } else {
                "0".to_string()
            };

            let mut saw_minlength = false;
            let rule_count = node.validation_rules().len();
            for i in 0..rule_count {
                let (rtype, existing_msg) = match node.validation_rules().get(i) {
                    Some(r) => (
                        r.rule_type().to_str().unwrap_or("").trim().to_ascii_lowercase(),
                        r.error_message().to_str().unwrap_or("").to_string(),
                    ),
                    None => continue,
                };
                if rtype == "minlength" {
                    saw_minlength = true;
                }
                if !existing_msg.is_empty() {
                    continue;
                }
                if !title.is_empty() && matches!(rtype.as_str(), "required" | "pattern" | "regex") {
                    continue;
                }
                let min_arg =
                    if rtype == "minlength" { min_len.to_string() } else { min_bound.clone() };
                let max_arg =
                    if rtype == "maxlength" { max_len.to_string() } else { max_bound.clone() };
                if let Some(formatted) =
                    resolve_validation_msg(&rtype, &min_arg, &max_arg, messages_map, locale)
                {
                    if let Some(mut rule_mut) = node.validation_rules_mut().get_mut(i) {
                        rule_mut.set_error_message(&formatted);
                    }
                }
            }

            if min_len > 0 && !saw_minlength {
                let min_arg = min_len.to_string();
                let max_arg = max_len.to_string();
                if let Some(formatted) =
                    resolve_validation_msg("minlength", &min_arg, &max_arg, messages_map, locale)
                {
                    let mut rule = layout_proto::ValidationRule::new();
                    rule.set_rule_type("minlength");
                    rule.set_error_message(&formatted);
                    node.validation_rules_mut().push(rule);
                }
            }

            let child_count = node.children().len();
            for i in 0..child_count {
                if let Some(mut child_mut) = node.children_mut().get_mut(i) {
                    walk_node(&mut child_mut, messages_map, locale);
                }
            }
        }

        let mut root_mut = screen.root_mut();
        walk_node(&mut root_mut, &messages_map, &locale);
    }

    /// Estimates the resident memory footprint (in bytes) of this tree's UPB
    /// arena(s) and flat index.
    ///
    /// Covers the root arena, every arena spliced in by
    /// [`UpbNodeTree::attach_sub_layout`], the overlay arenas, and the owned
    /// index vectors. A tree with attached sub-layouts keeps each sub-layout's
    /// arena alive for its own whole lifetime, so leaving them out would make
    /// [`ACTIVE_UPB_TREE_BYTES`] low by construction on exactly the largest
    /// trees.
    ///
    /// The invariant is that every live arena is charged exactly once, by
    /// whichever measure exists for it: a recorded wire size where there is one
    /// (`wire_bytes` for the root, `aux_wire_bytes` for the spliced screens),
    /// and a per-node approximation for arenas that were assembled in memory
    /// and so never had a payload -- a root built by `from_screen`, and every
    /// overlay. The two measures are not interchangeable -- a flat per-node
    /// charge is payload-independent, so it cannot stand in for the arena of a
    /// screen whose nodes carry strings -- and they do not cover the same set
    /// either, because `aux_wire_bytes` includes screens orphaned by a re-attach
    /// that `slots` no longer reaches at all. So the sub-layout term is applied
    /// on both branches and the per-node term is restricted to the slots that
    /// actually live in a payload-less arena.
    #[inline]
    pub fn estimated_bytes(&self) -> usize {
        // UPB arenas typically allocate ~1.5x the wire proto size for message
        // tables. Applied per arena, not to the summed wire size, because each
        // spliced screen is parsed into an arena of its own.
        let arena_est = |wire: usize| wire + (wire / 2);
        const BYTES_PER_IN_MEMORY_NODE: usize = 128;
        let overlay_slots: usize = self.overlays.iter().map(|o| o.live_slots as usize).sum();
        let root_arena = if self.wire_bytes > 0 {
            arena_est(self.wire_bytes)
        } else {
            // In-memory tree (`from_screen`): no payload was ever parsed for the
            // root, so its arena is approximated from the nodes it holds.
            // Spliced and overlay slots are subtracted because they point into
            // arenas charged separately below.
            self.slots.len().saturating_sub(self.aux_slots).saturating_sub(overlay_slots)
                * BYTES_PER_IN_MEMORY_NODE
        };
        root_arena
            + arena_est(self.aux_wire_bytes)
            + overlay_slots * BYTES_PER_IN_MEMORY_NODE
            + self.slots.capacity() * std::mem::size_of::<NodeSlot>()
            + self.slot_flat.capacity() * std::mem::size_of::<SlotFlatClass>()
            + self.slot_style.capacity() * std::mem::size_of::<*const c_void>()
            + self.overlays.capacity() * std::mem::size_of::<Overlay>()
            + self.id_index.capacity() * 32
            + self.child_lists.values().map(|list| list.order.len() * 12).sum::<usize>()
    }

    /// Republishes this tree's contribution to [`ACTIVE_UPB_TREE_BYTES`].
    ///
    /// Called from every place that changes the footprint -- `reindex`, which
    /// covers construction and `attach_sub_layout`, `with_edits`, and `parse`
    /// once the wire size is known. `Drop` then removes exactly what was last
    /// published.
    fn reaccount_active_bytes(&mut self) {
        let current = self.estimated_bytes() as u64;
        let previous = std::mem::replace(&mut self.accounted_bytes, current);
        apply_gauge_delta(&ACTIVE_UPB_TREE_BYTES, previous, current);
    }

    /// Whether any edit has been layered over the parsed screen.
    #[inline]
    pub fn is_patched(&self) -> bool {
        self.live_overlays > 0 || self.tombstones > 0 || !self.child_lists.is_empty()
    }

    /// Number of children of `slots[index]`, whichever representation it uses.
    #[inline]
    fn children_len(&self, index: usize) -> u32 {
        self.slots[index].child_count & !CHILD_LIST_EXPLICIT
    }

    /// Slot index of the `n`th child of `slots[index]`, or `None` when out of
    /// range.
    #[inline]
    fn nth_child_index(&self, index: usize, n: u32) -> Option<usize> {
        let slot = &self.slots[index];
        if slot.child_count & CHILD_LIST_EXPLICIT == 0 {
            (n < slot.child_count && slot.child_start >= 0)
                .then(|| (slot.child_start as u32 + n) as usize)
        } else {
            self.child_lists
                .get(&(index as u32))
                .and_then(|list| list.order.get(n as usize))
                .map(|&child| child as usize)
        }
    }

    /// Slot indices of every child of `slots[index]`, in order. The single
    /// way internal code walks a child list, so contiguous runs and explicit
    /// lists can never be confused.
    #[inline]
    fn child_slots(&self, index: usize) -> ChildSlots {
        let slot = &self.slots[index];
        if slot.child_count & CHILD_LIST_EXPLICIT == 0 {
            let start = slot.child_start.max(0) as u32;
            let count = if slot.child_start < 0 { 0 } else { slot.child_count };
            ChildSlots::Run(start..start + count)
        } else {
            match self.child_lists.get(&(index as u32)) {
                Some(list) => ChildSlots::List(Arc::clone(list), 0),
                None => ChildSlots::Run(0..0),
            }
        }
    }

    /// Deep-copies the tree as currently rendered into a fresh UPB arena.
    ///
    /// For an unpatched tree this is a clone of the parsed `UIScreen`; for a
    /// patched one it is the materialized result of every edit, with spliced
    /// sub-layouts folded in as ordinary children.
    pub fn clone_screen(&self) -> UIScreen {
        if self.is_patched() || !self.aux_screens.is_empty() {
            self.materialize_screen()
        } else {
            self.screen.as_view().to_owned()
        }
    }

    /// Serializes the tree as currently rendered to binary Protobuf bytes.
    pub fn serialize_screen(&self) -> Vec<u8> {
        if self.is_patched() || !self.aux_screens.is_empty() {
            ::protobuf::Serialize::serialize(&self.materialize_screen()).unwrap_or_default()
        } else {
            ::protobuf::Serialize::serialize(&*self.screen).unwrap_or_default()
        }
    }

    /// Rebuilds the rendered tree as one owned `UIScreen` by walking the slot
    /// table, so the result reflects every edit and every splice.
    ///
    /// The screen-level fields are copied without the stale `root`; copying
    /// it would deep-clone the pre-edit tree only to throw it away, leaving
    /// its bytes in the new arena for good.
    pub fn materialize_screen(&self) -> UIScreen {
        let mut screen = copy_screen_shallow(self.screen.as_view());
        if let Some(root) = self.slots.first() {
            if !root.raw.is_null() {
                screen.set_root(self.materialize_node(0));
            }
        }
        screen
    }

    fn materialize_node(&self, index: usize) -> UINode {
        let slot = self.slots[index];
        // SAFETY: a non-tombstoned slot points into an arena owned by `self`.
        // Style variants are sub-messages of the node, so the copy carries
        // them; the `hover`/`active` slots always point at exactly those
        // sub-messages (see `place_style`), so nothing else needs folding in.
        let mut node = copy_node_shallow(unsafe { node_view(slot.raw) });
        for child in self.child_slots(index) {
            if !self.slots[child].raw.is_null() {
                node.children_mut().push(self.materialize_node(child));
            }
        }
        node
    }

    /// Owned deep copy of the node at `handle` *as rendered*: children come
    /// from the slot table, so replaced runs and spliced sub-layouts are
    /// reflected. `node(handle).to_owned()` would instead copy the proto's own
    /// `children` field, which is stale for any run an edit has replaced.
    pub fn subtree(&self, handle: NodeHandle) -> Option<UINode> {
        let index = self.index_of(handle)?;
        if self.is_patched() || !self.aux_screens.is_empty() {
            Some(self.materialize_node(index))
        } else {
            // SAFETY: live slot, arena owned by `self`.
            Some(unsafe { node_view(self.slots[index].raw) }.to_owned())
        }
    }

    /// Rebuilds a patched tree into a single fresh arena under a **new
    /// generation**, releasing every overlay and tombstone.
    ///
    /// This is the one path by which edits cost a re-render of the whole
    /// screen, so hosts run it at idle or at navigation boundaries, gated on
    /// [`UpbNodeTree::needs_compaction`], never on the update path itself.
    pub fn compacted(&self) -> UpbNodeTree {
        let mut tree = UpbNodeTree::from_screen(self.materialize_screen());
        tree.revision = self.revision + 1;
        tree
    }

    /// Whether the dead weight left by edits has grown past the live tree.
    ///
    /// Tombstones cost a slot each and overlays an arena each, so the budget is
    /// stated relative to the live node count rather than absolutely: an edit
    /// pattern that never churns child runs never trips it, and one that does
    /// trips it about once per whole-tree's-worth of churn.
    pub fn needs_compaction(&self) -> bool {
        const SLACK: usize = 256;
        let live = self.node_count();
        self.tombstones > live + SLACK || self.live_overlays > live / 2 + SLACK
    }

    /// Strips the development marker and unwraps whichever envelope the payload
    /// happens to be carrying, then drops what only an unlinked payload carries
    /// ([`ingest_screen_styles`]).
    fn parse_screen(bytes: &[u8]) -> Result<UIScreen, String> {
        let mut screen = Self::parse_screen_envelope(bytes)?;
        ingest_screen_styles(&mut screen)?;
        Ok(screen)
    }

    /// The `UIScreen` a payload carries, as authored: unlike [`Self::parse`] it keeps the inline
    /// styles an unlinked payload carries, for tools that link or measure compiler output.
    pub fn parse_screen_envelope(bytes: &[u8]) -> Result<UIScreen, String> {
        let outer = strip_dev_marker(bytes);

        // 1. `LayoutResponse` envelope carrying a nested `UIScreen`.
        if let Ok(response) = layout_proto::LayoutResponse::parse(outer) {
            let visual_tree = response.visual_tree();
            if !visual_tree.is_empty() {
                let inner = strip_dev_marker(visual_tree);
                if let Ok(screen) = UIScreen::parse(inner) {
                    if screen.has_root() {
                        return Ok(screen);
                    }
                }
            }
        }

        // 2. Bare `UIScreen` with root node.
        let bare = UIScreen::parse(outer);
        if let Ok(ref screen) = bare {
            if screen.has_root() {
                return bare.map_err(|_| unreachable!());
            }
        }

        // 3. `RepositoryBundle` carrying one or more layout templates.
        if let Ok(bundle) = crate::repository_bundle_rust_proto::ProtoRepositoryBundle::parse(outer)
        {
            if let Some((_name, template)) = bundle.layouts().iter().next() {
                let visual_tree = template.visual_tree();
                if !visual_tree.is_empty() {
                    if let Ok(screen) = UIScreen::parse(strip_dev_marker(visual_tree)) {
                        return Ok(screen);
                    }
                }
            }
        }

        // 4. Fallback to bare `UIScreen` (even without root).
        bare.map_err(|e| format!("Failed to parse layout payload as UIScreen: {:?}", e))
    }

    /// Records `style` in `style_keep` and returns its message pointer.
    fn keep_style(&self, style: Arc<layout_proto::LayoutStyle>) -> *const c_void {
        let raw = style.as_view().__unstable_as_raw_message();
        if let Ok(mut keep) = self.style_keep.lock() {
            keep.entry(raw as usize).or_insert(style);
        }
        raw
    }

    /// The resolved base style of the node at `raw`, as a `slot_style` entry. An own style that
    /// keeps a theme-varying color `token_key` is baked for the active theme into a copy
    /// ([`crate::token_resolver::bake_own_style`]), so renderers only ever read literal colors.
    fn base_style_raw(&self, raw: *const c_void) -> *const c_void {
        self.base_style_raw_with_table(raw, None)
    }

    fn base_style_raw_with_table(
        &self,
        raw: *const c_void,
        style_table: Option<&crate::token_resolver::CoreStyleTable>,
    ) -> *const c_void {
        if raw.is_null() {
            return std::ptr::null();
        }
        // SAFETY: `raw` is a live `upb_Message*` in an arena owned by `self`.
        let node = unsafe { node_view(raw) };
        if node.has_layout_style() {
            let v = node.layout_style();
            return match crate::token_resolver::bake_own_style(v) {
                Some(baked) => self.keep_style(Arc::new(baked)),
                None => v.__unstable_as_raw_message(),
            };
        }
        let id = node.style();
        if id == 0 {
            return std::ptr::null();
        }
        let shared = match style_table {
            Some(t) => t.materialize(id, 0),
            None => crate::token_resolver::GLOBAL_STYLE_TABLE
                .read()
                .ok()
                .and_then(|t| t.materialize(id, 0)),
        };
        match shared {
            Some(arc) => self.keep_style(arc),
            None => std::ptr::null(),
        }
    }

    /// The `(node, style)` pointers of the `state` variant slot of the node at `owner_raw`
    /// (`STYLE_STATE_HOVER` / `STYLE_STATE_PRESSED`), and whether it is synthetic (lives in no
    /// overlay): the set's combo for `state` over the empty node. `None` when the node has no
    /// set. (Authored `hover_style` / `active_style` variants are stripped at ingest:
    /// [`strip_unlinked_styles`].)
    fn variant_spec(
        &self,
        owner_raw: *const c_void,
        state: u32,
    ) -> Option<(*const c_void, *const c_void, bool)> {
        self.variant_spec_with_table(owner_raw, state, None)
    }

    fn variant_spec_with_table(
        &self,
        owner_raw: *const c_void,
        state: u32,
        style_table: Option<&crate::token_resolver::CoreStyleTable>,
    ) -> Option<(*const c_void, *const c_void, bool)> {
        // SAFETY: `owner_raw` is a live `upb_Message*` in an arena owned by `self`.
        let owner = unsafe { node_view(owner_raw) };
        if owner.style() == 0 {
            return None;
        }
        let shared = match style_table {
            Some(t) => t.materialize_state(owner.style(), state)?,
            None => crate::token_resolver::GLOBAL_STYLE_TABLE
                .read()
                .ok()?
                .materialize_state(owner.style(), state)?,
        };
        let shared = crate::token_resolver::with_applied_overrides(owner, shared);
        let empty = self.empty_variant.as_view().__unstable_as_raw_message();
        Some((empty, self.keep_style(shared), true))
    }

    /// The combos the node at `owner_raw` needs [`ComboSlots`] for, with each one's shared style
    /// (kept alive by `style_keep`): its set's states and every owned combo
    /// ([`ComboSlots::owned_combos`]). `None` when it needs none: no set, or a set whose states
    /// are a lone hover and / or a lone pressed only.
    fn combo_specs(
        &self,
        owner_raw: *const c_void,
        style_table: Option<&crate::token_resolver::CoreStyleTable>,
    ) -> Option<(u32, Vec<(u32, *const c_void)>)> {
        // SAFETY: `owner_raw` is a live `upb_Message*` in an arena owned by `self`.
        let owner = unsafe { node_view(owner_raw) };
        if owner.style() == 0 {
            return None;
        }
        let guard;
        let table = match style_table {
            Some(t) => t,
            None => {
                guard = crate::token_resolver::GLOBAL_STYLE_TABLE.read().ok()?;
                &*guard
            }
        };
        let states = table.interaction_states(owner.style());
        let combos: Vec<u32> = ComboSlots::owned_combos(states).collect();
        if combos.is_empty() {
            return None;
        }
        let mut specs = Vec::with_capacity(combos.len());
        for c in combos {
            let style = table.materialize(owner.style(), c).map_or(std::ptr::null(), |shared| {
                self.keep_style(crate::token_resolver::with_applied_overrides(owner, shared))
            });
            specs.push((c, style));
        }
        Some((states, specs))
    }

    /// (Re)places the [`ComboSlots`] of live slot `owner` for its node's current set, after its
    /// hover / active slots were placed. An existing table over the same states is repointed in
    /// place (the slots keep their handles); otherwise its slots are tombstoned and new ones
    /// appended. Returns the slots it appended.
    fn place_combos(&mut self, owner: usize) -> Vec<u32> {
        self.place_combos_with_table(owner, None)
    }

    fn place_combos_with_table(
        &mut self,
        owner: usize,
        style_table: Option<&crate::token_resolver::CoreStyleTable>,
    ) -> Vec<u32> {
        let old = self.combo_slots.remove(&(owner as u32));
        let spec = self.combo_specs(self.slots[owner].raw, style_table);
        let empty = self.empty_variant.as_view().__unstable_as_raw_message();
        let mut appended = Vec::new();
        let Some((states, specs)) = spec else {
            if let Some(old) = old {
                for at in old.owned().collect::<Vec<_>>() {
                    self.tombstone_subtree(at);
                }
            }
            return appended;
        };
        let mut slots = vec![NO_SLOT; 1 << states.count_ones()];
        match old {
            Some(old) if old.states == states => {
                slots.copy_from_slice(&old.slots);
                for (c, style) in specs {
                    let at = old.slots[c as usize];
                    if at >= 0 && !self.slots[at as usize].raw.is_null() {
                        self.point_slot_styled(at as usize, empty, style, NO_OVERLAY);
                    }
                }
            }
            old => {
                if let Some(old) = old {
                    for at in old.owned().collect::<Vec<_>>() {
                        self.tombstone_subtree(at);
                    }
                }
                for (c, style) in specs {
                    let index = self.push_slot_styled(empty, style, owner as i32, NO_OVERLAY);
                    slots[c as usize] = index as i32;
                    appended.push(index);
                }
            }
        }
        slots[0] = owner as i32;
        for (c, slot) in slots.iter_mut().enumerate() {
            match mask_for_combo(states, c as u32) {
                crate::token_resolver::STYLE_STATE_HOVER => *slot = self.slots[owner].hover,
                crate::token_resolver::STYLE_STATE_PRESSED => *slot = self.slots[owner].active,
                _ => {}
            }
        }
        self.combo_slots
            .insert(owner as u32, Arc::new(ComboSlots { states, slots: slots.into_boxed_slice() }));
        appended
    }

    /// Appends one slot and charges it to `overlay`.
    fn push_slot(&mut self, raw: *const c_void, parent: i32, overlay: i32) -> u32 {
        let style = self.base_style_raw(raw);
        self.push_slot_styled(raw, style, parent, overlay)
    }

    /// [`Self::push_slot`] with the slot's resolved style already known.
    fn push_slot_styled(
        &mut self,
        raw: *const c_void,
        style: *const c_void,
        parent: i32,
        overlay: i32,
    ) -> u32 {
        // SAFETY: `raw` is a non-null `upb_Message*` from a live arena owned by `self`, and
        // `style` is null or a `LayoutStyle` kept alive by that arena or `style_keep`.
        let flags = if raw.is_null() {
            (0, 0, 0)
        } else {
            compute_slot_flags_and_typography(unsafe { node_view(raw) }, unsafe {
                style_view(style)
            })
        };
        self.push_slot_with_flags(raw, style, parent, overlay, flags)
    }

    /// [`Self::push_slot_styled`] with the slot's `(render_flags, typo_lo, typo_hi)` already
    /// computed.
    fn push_slot_with_flags(
        &mut self,
        raw: *const c_void,
        style: *const c_void,
        parent: i32,
        overlay: i32,
        (render_flags, typo_lo, typo_hi): (u64, u64, u64),
    ) -> u32 {
        let index = self.slots.len() as u32;
        self.slots.push(NodeSlot {
            raw,
            parent,
            child_start: NO_SLOT,
            child_count: 0,
            hover: NO_SLOT,
            active: NO_SLOT,
            overlay,
            render_flags,
            typo_lo,
            typo_hi,
        });
        self.slot_text_extras.push(None);
        // SAFETY: as above.
        let flat = if raw.is_null() {
            SlotFlatClass::default()
        } else {
            classify_flat_local(
                unsafe { node_view(raw) },
                unsafe { style_view(style) },
                render_flags,
                typo_hi,
                self.sub_layouts.contains_key(&(raw as usize)),
            )
        };
        self.slot_flat.push(flat);
        self.slot_style.push(style);
        self.slot_epoch.push(0);
        debug_assert!(self.slots.len() <= SLOT_INDEX_MASK as usize + 1, "slot index overflow");
        if overlay >= 0 {
            self.overlays[overlay as usize].live_slots += 1;
        }
        index
    }

    /// Flattens the tree breadth-first so that siblings occupy contiguous slots.
    ///
    /// Every call re-stamps the generation, so handles issued against a
    /// previous shape of the tree stop resolving rather than silently pointing
    /// at a different node.
    fn reindex(&mut self) {
        debug_assert!(!self.is_patched(), "reindex walks the base screen; materialize first");
        self.slots.clear();
        self.child_lists.clear();
        self.slot_text_extras.clear();
        self.slot_flat.clear();
        self.slot_style.clear();
        self.inherited_styles.clear();
        self.slot_epoch.clear();
        self.free_subtrees.clear();
        self.combo_slots.clear();
        // A reindex re-resolves every slot. The map is shared with every tree derived from this
        // one, which may still read the old styles, so it is only emptied when unshared.
        if Arc::strong_count(&self.style_keep) == 1 {
            if let Ok(mut keep) = self.style_keep.lock() {
                keep.clear();
            }
        }
        self.tombstones = 0;
        self.generation = next_generation();

        let root_view = self.screen.root();
        let root_raw = root_view.__unstable_as_raw_message();
        let root_own = self.base_style_raw(root_raw);
        let root_ctx = self.root_text_context();
        let root_style =
            self.text_style_under(root_view, root_own, &root_ctx, None, inherit_mask(root_view));
        if root_style != root_own {
            self.inherited_styles.insert(0, (root_own as usize, root_style as usize));
        }
        self.push_slot_styled(root_raw, root_style, NO_SLOT, NO_OVERLAY);
        let (style_slots, aux_slots) = self.index_from(0);

        // Recorded before the re-account below, which reads it. Only the slots
        // left over -- the root arena's -- are estimated by node count; the
        // spliced arenas have a known wire size.
        self.aux_slots = aux_slots;

        let mut base = HashMap::new();
        bucket_ids(&self.slots, 0..self.slots.len(), &style_slots, &mut base);
        self.id_index = IdIndex { base: Arc::new(base), added: HashMap::new() };

        // The index is what the footprint estimate is computed from, so the
        // gauge is republished here rather than at each caller.
        self.reaccount_active_bytes();
    }

    /// Breadth-first expansion of every slot from `start` to the end of the
    /// table, appending children, spliced sub-layouts and style variants.
    ///
    /// Shared by `reindex` (where `start` is the root) and the edit path
    /// (where `start` is the first root of a freshly appended block), so a
    /// block laid down by an edit has exactly the shape a full reindex would
    /// give it. `cursor` trails `slots.len()`, so every level is appended
    /// contiguously and a parent can describe its children with just an offset
    /// and a count.
    ///
    /// Returns the indices of the style-variant slots it created -- they carry
    /// their owner's id and must stay out of the id index -- and how many slots
    /// landed in a spliced arena.
    fn index_from(&mut self, start: usize) -> (Vec<u32>, usize) {
        let mut style_slots: Vec<u32> = Vec::new();
        // Runs parallel to `slots[start..]` and marks the ones whose node lives
        // in a spliced arena rather than the root one. Breadth-first order is
        // what makes it cheap to maintain: a slot is only ever pushed while its
        // parent is the cursor, so the parent's flag is already final and the
        // child simply inherits it. Roots are never spliced.
        let mut slot_is_aux: Vec<bool> = vec![false; self.slots.len() - start];
        // The text context below each slot of the walk (`upb_node_tree_inherit`), parallel to
        // `slots[start..]` like `slot_is_aux`: a child's is folded from its parent's when it is
        // pushed; a slot the walk did not push (a block root of an edit) computes its own from
        // its ancestors when it becomes the cursor.
        let mut slot_context: Vec<Option<TextContext>> = vec![None; self.slots.len() - start];
        let style_table = crate::token_resolver::GLOBAL_STYLE_TABLE.read().ok();
        let style_table_ref = style_table.as_deref();
        // The flags a style contributes depend only on the style and the node type, and most
        // nodes share their set's style, so each (style, type) pair is derived once per walk. The
        // keys are style pointers, which stay valid for the walk: every style is kept alive by
        // its node's arena or `style_keep`.
        let mut style_flags_memo: HashMap<(usize, i32), u64> = HashMap::new();
        let mut cursor = start;
        while cursor < self.slots.len() {
            let slot = self.slots[cursor];
            let cursor_is_aux = slot_is_aux[cursor - start];
            // SAFETY: `raw` came from a view into an arena owned by `self`.
            let node = unsafe { node_view(slot.raw) };
            let context_below = match slot_context[cursor - start].take() {
                Some(context) => context,
                None => self.text_context_below(cursor),
            };

            let child_start = self.slots.len() as i32;
            let mut child_count = 0u32;
            for child in node.children() {
                // A declared child is a submessage of its parent, so it is in
                // whichever arena the parent is in.
                let child_raw = child.__unstable_as_raw_message();
                let own_style = self.base_style_raw_with_table(child_raw, style_table_ref);
                // SAFETY: `own_style` is null or a style kept alive as above.
                let child_context =
                    fold_text_context(&context_below, child, unsafe { style_view(own_style) });
                // A child's resolved style carries what it inherits (`inherit_mask`).
                let child_style = self.text_style_under(
                    child,
                    own_style,
                    &context_below,
                    None,
                    inherit_mask(child),
                );
                if child_style != own_style {
                    self.inherited_styles.insert(
                        self.slots.len() as u32,
                        (own_style as usize, child_style as usize),
                    );
                }
                // SAFETY: `child_style` is null or a style kept alive as above.
                let child_ls = unsafe { style_view(child_style) };
                let style_flags = child_ls.and_then(|ls| {
                    let node_type = child.r#type();
                    let key = (child_style as usize, i32::from(node_type));
                    if let Some(&flags) = style_flags_memo.get(&key) {
                        return Some(flags);
                    }
                    let flags = aether_render_flags::style_render_flags(ls, node_type)?;
                    style_flags_memo.insert(key, flags);
                    Some(flags)
                });
                let style_id = child.style();
                let has_state_styles = style_id != 0
                    && style_table_ref.is_some_and(|t| {
                        t.interaction_states(style_id) & crate::token_resolver::STYLE_STATE_ALL != 0
                    });
                let flags = compute_slot_flags_and_typography_with(
                    child,
                    child_ls,
                    has_state_styles,
                    style_flags,
                );
                self.push_slot_with_flags(
                    child_raw,
                    child_style,
                    cursor as i32,
                    slot.overlay,
                    flags,
                );
                slot_is_aux.push(cursor_is_aux);
                slot_context.push(Some(child_context));
                child_count += 1;
            }

            // A sub-layout attached to this node joins the same contiguous run
            // as its declared children, so splicing costs nothing at read time.
            if let Some(aux) = self.sub_layouts.get(&(slot.raw as usize)).copied() {
                let spliced_node = self.aux_screens[aux].root();
                let spliced = spliced_node.__unstable_as_raw_message();
                let spliced_own = self.base_style_raw_with_table(spliced, style_table_ref);
                // SAFETY: `spliced_own` is null or a style kept alive as above.
                let spliced_context = fold_text_context(&context_below, spliced_node, unsafe {
                    style_view(spliced_own)
                });
                let spliced_style = self.text_style_under(
                    spliced_node,
                    spliced_own,
                    &context_below,
                    None,
                    inherit_mask(spliced_node),
                );
                if spliced_style != spliced_own {
                    self.inherited_styles.insert(
                        self.slots.len() as u32,
                        (spliced_own as usize, spliced_style as usize),
                    );
                }
                self.push_slot_styled(spliced, spliced_style, cursor as i32, NO_OVERLAY);
                // The one place a slot changes arena: everything below this
                // point in the walk belongs to `aux_screens[aux]`.
                slot_is_aux.push(true);
                slot_context.push(Some(spliced_context));
                child_count += 1;
            }

            if child_count > 0 {
                self.slots[cursor].child_start = child_start;
                self.slots[cursor].child_count = child_count;
            }

            // Style variants are appended *after* the child run and excluded
            // from `child_count`, which is what keeps `child_start + n` valid
            // for every n < child_count. They are still ordinary slots, so the
            // cursor reaches them and indexes their own subtrees, and every
            // generated field accessor reads them with no special casing.
            // A set's hover / pressed combo is a synthetic slot over the empty node.
            let style_id = node.style();
            let states = if style_id == 0 {
                0
            } else {
                style_table_ref.map_or(0, |t| t.interaction_states(style_id))
            };
            if states != 0 {
                for state in [
                    crate::token_resolver::STYLE_STATE_HOVER,
                    crate::token_resolver::STYLE_STATE_PRESSED,
                ] {
                    if states & state == 0 {
                        continue;
                    }
                    let Some((raw, style, synthetic)) =
                        self.variant_spec_with_table(slot.raw, state, style_table_ref)
                    else {
                        continue;
                    };
                    let overlay = if synthetic { NO_OVERLAY } else { slot.overlay };
                    let index = self.push_slot_styled(raw, style, cursor as i32, overlay);
                    slot_is_aux.push(cursor_is_aux);
                    slot_context.push(None);
                    if state == crate::token_resolver::STYLE_STATE_HOVER {
                        self.slots[cursor].hover = index as i32;
                    } else {
                        self.slots[cursor].active = index as i32;
                    }
                    style_slots.push(index);
                }
            }
            // Every other combo of the set (hovered-and-pressed, focus, ...) is a synthetic slot
            // too, recorded in `combo_slots`.
            if states != 0 || !self.combo_slots.is_empty() {
                for index in self.place_combos_with_table(cursor, style_table_ref) {
                    slot_is_aux.push(cursor_is_aux);
                    slot_context.push(None);
                    style_slots.push(index);
                }
            }

            cursor += 1;
        }

        let aux_slots = slot_is_aux.iter().filter(|&&is_aux| is_aux).count();
        drop(style_table);
        self.aggregate_range(start);
        (style_slots, aux_slots)
    }

    /// Generation stamped into this tree's handles.
    #[inline]
    pub fn generation(&self) -> u32 {
        self.generation
    }

    /// Number of edits layered over this generation's parsed screen. Zero for
    /// a freshly loaded tree; +1 per `with_edits`.
    #[inline]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Number of live (non-tombstoned) indexed nodes, style variants included.
    #[inline]
    pub fn node_count(&self) -> usize {
        self.slots.len() - self.tombstones
    }

    /// Handle of the root node.
    #[inline]
    pub fn root(&self) -> NodeHandle {
        match self.slots.first() {
            Some(root) if !root.raw.is_null() => self.handle_for(0),
            _ => INVALID_NODE_HANDLE,
        }
    }

    #[inline]
    fn handle_for(&self, index: u32) -> NodeHandle {
        let epoch = self.slot_epoch.get(index as usize).copied().unwrap_or(0);
        ((self.generation as i64) << 32) | ((epoch as i64) << SLOT_EPOCH_SHIFT) | (index as i64)
    }

    /// Validates a handle against this tree and returns its slot index.
    ///
    /// A handle minted by a previous tree fails the generation check here, which
    /// is what prevents a retained handle from dereferencing a freed arena; a
    /// handle to a slot tombstoned by an edit fails the null check.
    #[inline]
    fn index_of(&self, handle: NodeHandle) -> Option<usize> {
        if handle < 0 {
            return None;
        }
        if ((handle >> 32) as u32) != self.generation {
            return None;
        }
        let low = handle as u32;
        let index = (low & SLOT_INDEX_MASK) as usize;
        match self.slots.get(index) {
            Some(slot)
                if !slot.raw.is_null()
                    && self.slot_epoch.get(index).copied()
                        == Some((low >> SLOT_EPOCH_SHIFT) as u8) =>
            {
                Some(index)
            }
            _ => None,
        }
    }

    /// Rehydrates a zero-copy typed view over arena memory.
    #[inline]
    pub fn node(&self, handle: NodeHandle) -> Option<UINodeView<'_>> {
        let index = self.index_of(handle)?;
        // SAFETY: the slot pointer is arena memory owned by `self`, and the
        // returned view borrows `self`, so it cannot outlive the arena.
        Some(unsafe { node_view(self.slots[index].raw) })
    }

    /// Rehydrates a zero-copy typed view for raw slot `index` (used for coalesced child
    /// `run_ref`s).
    #[inline]
    pub fn node_at_slot(&self, index: usize) -> Option<UINodeView<'_>> {
        let slot = self.slots.get(index)?;
        if slot.raw.is_null() {
            return None;
        }
        Some(unsafe { node_view(slot.raw) })
    }

    /// The resolved style of live slot `index`; see [`Self::style`].
    #[inline]
    fn style_at(&self, index: usize) -> Option<layout_proto::LayoutStyleView<'_>> {
        // SAFETY: as in `style`.
        unsafe { style_view(self.slot_style[index]) }
    }

    /// The resolved style of the node at `handle`: its own `layout_style`, or its `StyleSet`'s
    /// shared style. For a style-variant handle ([`Self::hover_style`] /
    /// [`Self::active_style`]) this is the variant's style. `None` when the node has no style
    /// or the handle does not resolve.
    pub fn style(&self, handle: NodeHandle) -> Option<layout_proto::LayoutStyleView<'_>> {
        let index = self.index_of(handle)?;
        // SAFETY: the pointer is kept alive by an arena owned by `self` or by `style_keep`, and
        // the returned view borrows `self`.
        unsafe { style_view(self.slot_style[index]) }
    }

    /// Whether the node at `handle` is not rendered: `hidden`, or `display: none`. The `hidden`
    /// accessor the clients call answers the same.
    pub fn is_hidden(&self, handle: NodeHandle) -> bool {
        self.node(handle).is_some_and(|n| n.hidden())
            || self.style(handle).is_some_and(aether_render_flags::is_display_none)
    }

    /// Returns the precomputed 64-bit `RENDER_FLAG_*` / `STYLE_MASK_*` bitmask
    /// for `handle`, or `0` if the handle does not resolve in this tree.
    #[inline]
    pub fn render_flags(&self, handle: NodeHandle) -> u64 {
        match self.index_of(handle) {
            Some(index) => self.slots[index].render_flags,
            None => 0,
        }
    }

    /// Flat-canvas mode of `handle`'s whole subtree: `FLAT_PURE`, `FLAT_HYBRID`, or
    /// `FLAT_COMPOSE`. A handle that does not resolve reads as `FLAT_COMPOSE`, so a stale
    /// handle can never select the flat path. A subtree whose color comes from an ancestor's
    /// `TEXT_COLOR` transition ([`Self::inherits_color_transition`]) is `FLAT_COMPOSE` too: the
    /// flat canvas draws its text at one color, so the transition would snap.
    #[inline]
    pub fn subtree_flat_mode(&self, handle: NodeHandle) -> u8 {
        match self.index_of(handle) {
            Some(index) => {
                let mode = self.slot_flat[index].subtree & FLAT_MODE_MASK;
                if mode != FLAT_COMPOSE && self.inherits_color_transition(handle) {
                    FLAT_COMPOSE
                } else {
                    mode
                }
            }
            None => FLAT_COMPOSE,
        }
    }

    /// Whether the subtree at `handle` takes its text color from an ancestor's `TEXT_COLOR`
    /// transition (STATE_SEMANTICS.md §17.3): its own color unset and that ancestor animating
    /// it. Free on a screen without color transitions (the source walk's per-tree gate).
    fn inherits_color_transition(&self, handle: NodeHandle) -> bool {
        self.text_color_transition_source(handle).is_some_and(|source| source != handle)
    }

    /// `FLAT_REASON_*` bits of `handle`'s whole subtree (the OR over every live node in it),
    /// plus `FLAT_REASON_DOWNGRADED` when the hybrid rule forced `FLAT_COMPOSE`. `0` for a
    /// `FLAT_PURE` or `FLAT_HYBRID` subtree and for a handle that does not resolve.
    #[inline]
    pub fn subtree_flat_reasons(&self, handle: NodeHandle) -> u32 {
        match self.index_of(handle) {
            Some(index) => {
                let flat = self.slot_flat[index];
                let downgraded = if flat.subtree & FLAT_DOWNGRADED_BIT != 0 {
                    FLAT_REASON_DOWNGRADED
                } else {
                    0
                };
                let inherited = if self.inherits_color_transition(handle) {
                    FLAT_REASON_ANIMATION
                } else {
                    0
                };
                flat.subtree_reasons | downgraded | inherited
            }
            None => 0,
        }
    }

    /// Node-local flat render tier (`FLAT_PURE`, `FLAT_HYBRID`, or `FLAT_COMPOSE`) for `handle`
    /// alone (ignoring descendants), or `FLAT_COMPOSE` if the handle does not resolve.
    #[inline]
    pub fn node_local_flat_mode(&self, handle: NodeHandle) -> u8 {
        match self.index_of(handle) {
            Some(index) => self.slot_flat[index].local & FLAT_MODE_MASK,
            None => FLAT_COMPOSE,
        }
    }

    /// Node-local `FlatIneligibleReason` bitmask (`FLAT_REASON_*`) for `handle` alone (ignoring
    /// descendants), or `0` if the handle does not resolve.
    #[inline]
    pub fn node_local_flat_reasons(&self, handle: NodeHandle) -> u32 {
        match self.index_of(handle) {
            Some(index) => self.slot_flat[index].local_reasons,
            None => 0,
        }
    }

    /// Number of hybrid leaves (`VIDEO`, `NATIVE_VIEW`, `CAMERA_VIEW`, `HTML`, `CANVAS`, opaque
    /// `CUSTOM`) in `handle`'s subtree, saturating at 255; `0` for a handle that does not
    /// resolve.
    #[inline]
    pub fn subtree_hybrid_leaf_count(&self, handle: NodeHandle) -> u32 {
        match self.index_of(handle) {
            Some(index) => u32::from(self.slot_flat[index].hybrid_leaves),
            None => 0,
        }
    }

    /// Returns the precomputed 128-bit scalar typography word pair `(typo_lo, typo_hi)` for
    /// `handle`, or `(0, 0)` if the handle does not resolve in this tree.
    #[inline]
    pub fn text_typography(&self, handle: NodeHandle) -> (u64, u64) {
        match self.index_of(handle) {
            Some(index) => {
                let slot = self.slots[index];
                (slot.typo_lo, slot.typo_hi)
            }
            None => (0, 0),
        }
    }

    /// Which `DimensionValue` arm each edge of `handle`'s `LayoutStyle.padding`
    /// and `LayoutStyle.margin` and each size constraint (`width`, `height`,
    /// `min_width`, `max_width`, `min_height`, `max_height`) uses, packed as
    /// [`EDGE_KIND_BITS`] bits per slot (`EDGE_KIND_*`): padding in bits `0..18`,
    /// margin from [`EDGE_KINDS_MARGIN_SHIFT`] (`18..36`), and size constraints
    /// from [`EDGE_KINDS_SIZE_SHIFT`] (`36..54`). `0` when the handle does not
    /// resolve or none of those fields are set.
    ///
    /// Hosts read this once per node and then call only the one field accessor
    /// each set edge or size dimension needs, instead of probing every arm.
    pub fn edge_kinds(&self, handle: NodeHandle) -> u64 {
        let Some(node) = self.node(handle) else { return 0 };
        let mut kinds = 0;
        if let Some(ls) = self.style(handle) {
            if ls.has_padding() {
                kinds |= edge_insets_kinds(ls.padding());
            }
            if ls.has_margin() {
                kinds |= edge_insets_kinds(ls.margin()) << EDGE_KINDS_MARGIN_SHIFT;
            }
            kinds |= size_dimensions_kinds(node, Some(ls)) << EDGE_KINDS_SIZE_SHIFT;
        } else if node.image_width() > 0 || node.image_height() > 0 {
            kinds |= size_dimensions_kinds(node, None) << EDGE_KINDS_SIZE_SHIFT;
        }
        kinds
    }

    /// Pre-packed character-range styled text spans (`styled_runs` or coalesced inline `TEXT`
    /// children) for `handle`, or `&[]` when none exist.
    #[inline]
    pub fn text_spans(&self, handle: NodeHandle) -> &[AetherPackedTextSpan] {
        let Some(index) = self.index_of(handle) else {
            return &[];
        };
        match self.slot_text_extras.get(index).and_then(|e| e.as_ref()) {
            Some(extras) => &extras.spans,
            None => &[],
        }
    }

    /// Coalesced text string for a `NODE_TYPE_TEXT` slot whose inline `NODE_TYPE_TEXT` children
    /// were concatenated at runtime, or `None` when the node uses `node.text_value()` directly.
    #[inline]
    pub fn coalesced_text(&self, handle: NodeHandle) -> Option<&str> {
        let index = self.index_of(handle)?;
        self.slot_text_extras.get(index)?.as_ref()?.coalesced_text.as_deref()
    }

    /// Stamp of [`Self::coalesced_text`] for `handle`: changes whenever the coalesced string is
    /// rebuilt, `0` when the node has none.
    #[inline]
    pub fn coalesced_text_rev(&self, handle: NodeHandle) -> u64 {
        self.index_of(handle)
            .and_then(|index| self.slot_text_extras.get(index)?.as_ref())
            .map_or(0, |extras| extras.coalesced_rev)
    }

    /// Process-unique stamp of the copy-on-write overlay arena currently backing `handle`
    /// (`0` when `handle` still points into the unpatched root or sub-layout arena).
    #[inline]
    pub fn node_edit_stamp(&self, handle: NodeHandle) -> u64 {
        let Some(index) = self.index_of(handle) else {
            return 0;
        };
        let overlay = self.slots[index].overlay;
        if overlay < 0 {
            0
        } else {
            self.overlays.get(overlay as usize).map_or(0, |o| o.stamp)
        }
    }

    /// Raw `(node_ptr, style_ptr)` identity of `handle`'s slot, or `(0, 0)` if stale.
    #[inline]
    pub(crate) fn slot_raw_ptrs(&self, handle: NodeHandle) -> (usize, usize) {
        let Some(index) = self.index_of(handle) else {
            return (0, 0);
        };
        (
            self.slots[index].raw as usize,
            self.slot_style.get(index).copied().unwrap_or(std::ptr::null()) as usize,
        )
    }

    /// Handle of the node's `hover_style`, or [`INVALID_NODE_HANDLE`].
    ///
    /// The returned handle is an ordinary node handle: every field accessor
    /// works on it unchanged, because a style variant is a `UINode` living in
    /// the same arena. It is not reachable through `child()`, so a renderer
    /// walking the tree never descends into a style by accident.
    #[inline]
    pub fn hover_style(&self, handle: NodeHandle) -> NodeHandle {
        self.style_handle(handle, |slot| slot.hover)
    }

    /// Handle of the node's `active_style`, or [`INVALID_NODE_HANDLE`].
    #[inline]
    pub fn active_style(&self, handle: NodeHandle) -> NodeHandle {
        self.style_handle(handle, |slot| slot.active)
    }

    /// Handle whose style is the node's style with active mask `mask` (any OR of
    /// `STYLE_STATE_*`): `handle` itself for a mask the node styles no state of, else a style
    /// variant read like [`Self::hover_style`]'s. Cumulative: hovered-and-pressed reads the set's
    /// hover+pressed combo, focused-and-hovered its focus+hover combo, each the cascade's own
    /// result. A set with a lone hover and / or a lone pressed state (no combo slots) gives its
    /// pressed variant when `mask` has `PRESSED`, else its hover variant when `mask` has `HOVER`.
    /// [`INVALID_NODE_HANDLE`] when the handle does not resolve.
    pub fn state_style(&self, handle: NodeHandle, mask: u32) -> NodeHandle {
        use crate::token_resolver::{STYLE_STATE_HOVER, STYLE_STATE_PRESSED};
        let Some(index) = self.index_of(handle) else {
            return INVALID_NODE_HANDLE;
        };
        if mask == 0 {
            return handle;
        }
        let slot = self.slots[index];
        let at = match self.combo_slots.get(&(index as u32)) {
            Some(combos) => {
                let combo = crate::token_resolver::combo_index_for_mask(combos.states, mask);
                combos.slots.get(combo as usize).copied().unwrap_or(NO_SLOT)
            }
            None if mask & STYLE_STATE_PRESSED != 0 && slot.active >= 0 => slot.active,
            None if mask & STYLE_STATE_HOVER != 0 && slot.hover >= 0 => slot.hover,
            None => index as i32,
        };
        if at < 0 || self.slots[at as usize].raw.is_null() {
            return handle;
        }
        self.handle_for(at as u32)
    }

    /// The `STYLE_STATE_*` bits the node at `handle` styles: its set's `interaction_states` when
    /// it has combo slots, else `HOVER` / `PRESSED` for its hover / active variant. A host tracks
    /// exactly these states and passes the ones that are on to [`Self::state_style`]. 0 when the
    /// handle does not resolve.
    pub fn interaction_states(&self, handle: NodeHandle) -> u32 {
        use crate::token_resolver::{STYLE_STATE_HOVER, STYLE_STATE_PRESSED};
        let Some(index) = self.index_of(handle) else {
            return 0;
        };
        if let Some(combos) = self.combo_slots.get(&(index as u32)) {
            return combos.states;
        }
        let slot = self.slots[index];
        let mut states = 0;
        if slot.hover >= 0 {
            states |= STYLE_STATE_HOVER;
        }
        if slot.active >= 0 {
            states |= STYLE_STATE_PRESSED;
        }
        states
    }

    /// The facet ids `[layout, text, paint]` of the node at `handle` with active mask `mask`
    /// ([`crate::token_resolver::CoreStyleTable::style_ref`]); `[0, 0, 0]` for a node without a
    /// set. An override node (its own style is its set's with `applied_style_overrides`
    /// replaced) keeps its set's ids for the facets no override touches and reports
    /// [`crate::token_resolver::STYLE_FACET_OWN`] for the others. `None` when the handle does not
    /// resolve. Ids are stable while the style table is loaded; a table reload is a new layout
    /// generation for the host.
    pub fn style_ref(&self, handle: NodeHandle, mask: u32) -> Option<[u32; 3]> {
        use crate::token_resolver::{
            STYLE_FACET_OWN, STYLE_PHASE_LAYOUT, STYLE_PHASE_PAINT, STYLE_PHASE_TEXT,
        };
        let node = self.node(handle)?;
        let own = crate::token_resolver::own_style_phases(node);
        let mut ids = if node.style() == 0 {
            [0; 3]
        } else {
            crate::token_resolver::GLOBAL_STYLE_TABLE.read().ok()?.style_ref(node.style(), mask)?
        };
        for (i, phase) in
            [STYLE_PHASE_LAYOUT, STYLE_PHASE_TEXT, STYLE_PHASE_PAINT].iter().enumerate()
        {
            if own & phase != 0 {
                ids[i] = STYLE_FACET_OWN;
            }
        }
        Some(ids)
    }

    #[inline]
    fn style_handle(&self, handle: NodeHandle, pick: impl Fn(&NodeSlot) -> i32) -> NodeHandle {
        match self.index_of(handle) {
            Some(index) => {
                let slot = pick(&self.slots[index]);
                if slot < 0 {
                    INVALID_NODE_HANDLE
                } else {
                    self.handle_for(slot as u32)
                }
            }
            None => INVALID_NODE_HANDLE,
        }
    }

    /// Number of children of a node.
    #[inline]
    pub fn child_count(&self, handle: NodeHandle) -> u32 {
        self.index_of(handle).map(|i| self.children_len(i)).unwrap_or(0)
    }

    /// Handle of the `n`th child, or [`INVALID_NODE_HANDLE`].
    #[inline]
    pub fn child(&self, handle: NodeHandle, n: u32) -> NodeHandle {
        match self.index_of(handle) {
            Some(index) => {
                let slot = self.slots[index];
                if slot.child_count & CHILD_LIST_EXPLICIT == 0 {
                    // Fast path: contiguous run, one bounds check.
                    if n >= slot.child_count || slot.child_start < 0 {
                        INVALID_NODE_HANDLE
                    } else {
                        self.handle_for(slot.child_start as u32 + n)
                    }
                } else {
                    match self.nth_child_index(index, n) {
                        Some(child) => self.handle_for(child as u32),
                        None => INVALID_NODE_HANDLE,
                    }
                }
            }
            None => INVALID_NODE_HANDLE,
        }
    }

    /// Handle of the parent, or [`INVALID_NODE_HANDLE`] for the root.
    #[inline]
    pub fn parent(&self, handle: NodeHandle) -> NodeHandle {
        match self.index_of(handle) {
            Some(index) => {
                let parent = self.slots[index].parent;
                if parent < 0 {
                    INVALID_NODE_HANDLE
                } else {
                    self.handle_for(parent as u32)
                }
            }
            None => INVALID_NODE_HANDLE,
        }
    }

    /// Zero-based index of `handle` within its parent's child run, or `-1` if `handle`
    /// is the root, a style variant (`hover_style` / `active_style`), or invalid.
    ///
    /// $O(1)$: arithmetic from `parent.child_start` for a contiguous run, or one
    /// hash lookup in the parent's explicit list (see [`CHILD_LIST_EXPLICIT`]).
    #[inline]
    pub fn index_in_parent(&self, handle: NodeHandle) -> i32 {
        let Some(index) = self.index_of(handle) else {
            return -1;
        };
        let parent = self.slots[index].parent;
        if parent < 0 {
            return -1;
        }
        let parent_slot = self.slots[parent as usize];
        if parent_slot.raw.is_null() {
            return -1;
        }
        if parent_slot.child_count & CHILD_LIST_EXPLICIT != 0 {
            return self
                .child_lists
                .get(&(parent as u32))
                .and_then(|list| list.position.get(&(index as u32)))
                .map_or(-1, |&pos| pos as i32);
        }
        if parent_slot.child_start < 0 || parent_slot.child_count == 0 {
            return -1;
        }
        let offset = (index as i32) - parent_slot.child_start;
        if offset >= 0 && (offset as u32) < parent_slot.child_count {
            offset
        } else {
            -1
        }
    }

    /// Nearest ancestor of `handle` that carries [`RENDER_FLAG_HAS_LOGGING`], or
    /// [`INVALID_NODE_HANDLE`] if `handle` is at the top of the Visual Element
    /// hierarchy (or stale).
    #[inline]
    pub fn logged_parent(&self, handle: NodeHandle) -> NodeHandle {
        let Some(mut cur) = self.index_of(handle) else {
            return INVALID_NODE_HANDLE;
        };
        loop {
            let parent = self.slots[cur].parent;
            if parent < 0 {
                return INVALID_NODE_HANDLE;
            }
            let p_idx = parent as usize;
            let p_slot = &self.slots[p_idx];
            if p_slot.raw.is_null() {
                return INVALID_NODE_HANDLE;
            }
            if (p_slot.render_flags & RENDER_FLAG_HAS_LOGGING) != 0 {
                return self.handle_for(parent as u32);
            }
            cur = p_idx;
        }
    }

    /// Returns `(logged_parent_handle, logged_sibling_index)` for `handle`.
    ///
    /// `logged_parent_handle` is the nearest ancestor with
    /// [`RENDER_FLAG_HAS_LOGGING`] (or [`INVALID_NODE_HANDLE`] when none).
    /// `logged_sibling_index` is the 0-based ordinal of `handle` among direct
    /// logged descendants of `logged_parent_handle` in pre-order (looking
    /// through intermediate unlogged layout containers, and stopping recursion
    /// at logged nodes), or `-1` if `handle` is not logged or stale.
    pub fn logged_hierarchy_info(&self, handle: NodeHandle) -> (NodeHandle, i32) {
        let Some(target_idx) = self.index_of(handle) else {
            return (INVALID_NODE_HANDLE, -1);
        };
        if (self.slots[target_idx].render_flags & RENDER_FLAG_HAS_LOGGING) == 0 {
            return (self.logged_parent(handle), -1);
        }
        let logged_parent = self.logged_parent(handle);
        let scope_root = if logged_parent != INVALID_NODE_HANDLE {
            logged_parent
        } else {
            let r = self.root();
            if r == handle {
                return (INVALID_NODE_HANDLE, 0);
            }
            r
        };
        if scope_root == INVALID_NODE_HANDLE {
            return (INVALID_NODE_HANDLE, -1);
        }
        let mut sibling_index = 0i32;
        let mut stack: Vec<(NodeHandle, u32, u32)> = Vec::with_capacity(8);
        stack.push((scope_root, 0, self.child_count(scope_root)));
        while let Some((parent_h, next_i, count)) = stack.last_mut() {
            if *next_i >= *count {
                stack.pop();
                continue;
            }
            let child_h = self.child(*parent_h, *next_i);
            *next_i += 1;
            if child_h == INVALID_NODE_HANDLE {
                continue;
            }
            if child_h == handle {
                return (logged_parent, sibling_index);
            }
            if (self.render_flags(child_h) & RENDER_FLAG_HAS_LOGGING) != 0 {
                sibling_index += 1;
            } else {
                let c_count = self.child_count(child_h);
                if c_count > 0 {
                    stack.push((child_h, 0, c_count));
                }
            }
        }
        (logged_parent, -1)
    }

    /// Zero-based index of `handle` among direct logged children of its nearest
    /// logged ancestor (or among top-level logged nodes), or `-1`.
    #[inline]
    pub fn logged_sibling_index(&self, handle: NodeHandle) -> i32 {
        self.logged_hierarchy_info(handle).1
    }

    /// Looks up a node by its authored id.
    ///
    /// Buckets are keyed by hash but verified against the id stored in the
    /// arena, so a hash collision can never return the wrong node. Nodes added
    /// by edits are consulted before the parsed screen's, so a replaced child
    /// run shadows the ids it replaced even before the old slots are skipped
    /// as tombstones.
    pub fn find_by_id(&self, id: &str) -> NodeHandle {
        let hash = fnv1a_64(id.as_bytes());
        let buckets = [self.id_index.added.get(&hash), self.id_index.base.get(&hash)];
        for &index in buckets.into_iter().flatten().flatten() {
            let slot = &self.slots[index as usize];
            if slot.raw.is_null() {
                continue;
            }
            // SAFETY: arena-owned pointer, live because it is not a tombstone.
            let node = unsafe { node_view(slot.raw) };
            if node.id().as_bytes() == id.as_bytes() {
                return self.handle_for(index);
            }
        }
        INVALID_NODE_HANDLE
    }

    /// Zero-copy view of the parsed screen's top-level fields.
    ///
    /// The `root` reachable from this view is the screen *as loaded*; edits
    /// are visible only through handles (or via `materialize_screen`).
    #[inline]
    pub fn screen(&self) -> layout_proto::UIScreenView<'_> {
        self.screen.as_view()
    }
}

/// Whether a style variant has no subtree of its own.
#[inline]
fn is_leaf(node: UINodeView<'_>) -> bool {
    node.children().is_empty() && !node.has_hover_style() && !node.has_active_style()
}

/// Buckets the authored ids of `slots[range]` by hash, skipping `style_slots`
/// (sorted ascending) and tombstones.
///
/// A style variant typically carries the same authored id as the node it
/// styles, so indexing it would make `find_by_id` ambiguous and could resolve
/// a lookup to a hover state. Reaching a style variant is always an explicit
/// step from its owner.
fn bucket_ids(
    slots: &[NodeSlot],
    range: Range<usize>,
    style_slots: &[u32],
    into: &mut HashMap<u64, Vec<u32>>,
) {
    for index in range {
        if style_slots.binary_search(&(index as u32)).is_ok() || slots[index].raw.is_null() {
            continue;
        }
        // SAFETY: slot pointers are arena-owned and immutable.
        let node = unsafe { node_view(slots[index].raw) };
        let id = node.id();
        if !id.is_empty() {
            into.entry(fnv1a_64(id.as_bytes())).or_default().push(index as u32);
        }
    }
}

/// Rehydrates a `UINodeView` from a bare arena pointer.
///
/// # Safety
/// `raw` must be a live `upb_Message*` for a `UINode` in an arena that outlives
/// the returned view.
#[inline]
unsafe fn node_view<'a>(raw: *const c_void) -> UINodeView<'a> {
    UINodeView::__unstable_wrap_raw_message_unchecked_lifetime(raw)
}

/// [`node_view`] for a `slot_style` entry; `None` for null.
#[inline]
unsafe fn style_view<'a>(raw: *const c_void) -> Option<layout_proto::LayoutStyleView<'a>> {
    (!raw.is_null())
        .then(|| layout_proto::LayoutStyleView::__unstable_wrap_raw_message_unchecked_lifetime(raw))
}

/// Splits off the trailing 36-byte JIT development marker when present.
///
/// Returns the payload and, when a marker was found, the 32-byte build id it
/// carried (as raw bytes; callers decide how strictly to decode it).
#[inline]
pub fn split_dev_marker(bytes: &[u8]) -> (&[u8], Option<&[u8]>) {
    if bytes.len() >= DEV_MARKER_TOTAL_LEN
        && bytes[bytes.len() - DEV_MAGIC_MARKER.len()..] == DEV_MAGIC_MARKER
    {
        let payload_len = bytes.len() - DEV_MARKER_TOTAL_LEN;
        (&bytes[..payload_len], Some(&bytes[payload_len..payload_len + DEV_BUILD_ID_LEN]))
    } else {
        (bytes, None)
    }
}

/// Removes the trailing 36-byte JIT development marker when present.
#[inline]
pub fn strip_dev_marker(bytes: &[u8]) -> &[u8] {
    split_dev_marker(bytes).0
}

/// Visited-node cap for [`UpbNodeTree::item_topology`]: an item deeper than this
/// shares a bucket with others that agree on their first nodes, which only
/// costs reuse, never correctness.
pub const TOPOLOGY_NODE_CAP: usize = 512;

impl UpbNodeTree {
    /// The structural fingerprint and node count of the subtree at `handle`,
    /// for a lazy list's `contentType` (slot reuse) and prefetch weight.
    ///
    /// Two item subtrees with equal fingerprints render through the same
    /// renderer branches, so a host can recycle one's composition for the
    /// other without discarding nodes below the root. The fingerprint mixes,
    /// in preorder, each node's full render flags (its node type and every
    /// branch-selecting trait bit -- deliberately all of them, so a new flag a
    /// renderer branches on is covered without a mask to keep in step), its
    /// child count and, for a custom node, its component name. Data (text,
    /// colors, image URLs) never enters it. Returns `(0, 0)` for an invalid
    /// handle.
    pub fn item_topology(&self, handle: NodeHandle) -> (u64, u32) {
        const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
        const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
        fn mix(hash: &mut u64, word: u64) {
            for byte in word.to_le_bytes() {
                *hash ^= u64::from(byte);
                *hash = hash.wrapping_mul(FNV_PRIME);
            }
        }
        if self.node(handle).is_none() {
            return (0, 0);
        }
        let mut hash = FNV_OFFSET;
        let mut count = 0u32;
        let mut pending = vec![handle];
        while let Some(h) = pending.pop() {
            if count as usize >= TOPOLOGY_NODE_CAP {
                break;
            }
            let Some(node) = self.node(h) else { continue };
            count += 1;
            let kids = self.child_count(h);
            mix(&mut hash, self.render_flags(h));
            mix(&mut hash, u64::from(kids));
            if node.r#type() == layout_proto::NodeType::Custom {
                for byte in node.custom_type().as_bytes() {
                    mix(&mut hash, u64::from(*byte));
                }
            } else if packed_node_type(i32::from(node.r#type())) == PACKED_NODE_TYPE_CUSTOM {
                // Types >= 33 share CUSTOM's packed code; keep them apart, as CUSTOM nodes are
                // kept apart by component name.
                mix(&mut hash, i32::from(node.r#type()) as u64);
            }
            for n in (0..kids).rev() {
                pending.push(self.child(h, n));
            }
        }
        (hash, count)
    }

    /// Whether the subtree at `handle` always lays out to a non-empty box, so
    /// a host may add a lazy item's top gap as plain padding instead of a
    /// wrapper that measures the item first (an item that emits nothing must
    /// take no gap). Conservative: only static (`!MAY_BE_INVALIDATED`,
    /// no visibility / local scope) TEXT nodes -- a Text is at least one line
    /// tall even when empty -- and BOX / STACK containers that fill the width
    /// or hold such a child in normal flow without a height bound. EACH,
    /// CUSTOM (host components) and everything else are never guaranteed.
    pub fn item_guaranteed_nonempty(&self, handle: NodeHandle) -> bool {
        self.guaranteed_nonempty_at(handle, 0)
    }

    fn guaranteed_nonempty_at(&self, handle: NodeHandle, depth: u32) -> bool {
        const MAX_DEPTH: u32 = 16;
        const DYNAMIC: u64 = RENDER_FLAG_HAS_REACTIVE_BINDINGS
            | RENDER_FLAG_HAS_CLASS_SELECTORS
            | RENDER_FLAG_HAS_LOCAL_SCOPE_OR_VISIBILITY
            | RENDER_FLAG_MAY_READ_LOCAL_STORE
            | RENDER_FLAG_NEEDS_DEPENDENCY_SCOPE;
        const HEIGHT_BOUND: u64 = RENDER_FLAG_HAS_EXPLICIT_HEIGHT | RENDER_FLAG_HAS_MIN_MAX_HEIGHT;
        if depth > MAX_DEPTH {
            return false;
        }
        let Some(node) = self.node(handle) else { return false };
        let flags = self.render_flags(handle);
        let id_bytes = node.id().as_bytes();
        if flags & DYNAMIC != 0 || (!id_bytes.is_empty() && !is_compiler_auto_id(id_bytes)) {
            return false;
        }
        match node.r#type() {
            layout_proto::NodeType::Text => true,
            t if t == layout_proto::NodeType::Box || is_stack_layout(t) => {
                if flags & RENDER_FLAG_IS_FULL_WIDTH != 0 {
                    return true;
                }
                if flags & HEIGHT_BOUND != 0 {
                    return false;
                }
                (0..self.child_count(handle)).any(|n| {
                    let child = self.child(handle, n);
                    self.render_flags(child) & RENDER_FLAG_HAS_POSITION_OR_ALIGNMENT == 0
                        && self.guaranteed_nonempty_at(child, depth + 1)
                })
            }
            _ => false,
        }
    }
}

#[path = "upb_node_tree_edits.rs"]
mod upb_node_tree_edits;
#[path = "upb_node_tree_flat.rs"]
mod upb_node_tree_flat;
#[path = "upb_node_tree_inherit.rs"]
mod upb_node_tree_inherit;
#[path = "upb_node_tree_pack.rs"]
mod upb_node_tree_pack;
#[cfg(test)]
#[path = "upb_node_tree_tests.rs"]
mod upb_node_tree_tests;

pub use upb_node_tree_edits::*;
pub use upb_node_tree_flat::*;
pub(crate) use upb_node_tree_inherit::*;
pub use upb_node_tree_pack::*;
#[cfg(test)]
pub(crate) use upb_node_tree_tests::flat_coverage;
