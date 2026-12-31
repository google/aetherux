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

//! Copy-on-write tree mutations, restyling, and repeater child reconciliation.

use super::*;

/// One entry of a [`TreeEdit::ReconcileChildren`] child list.
pub enum ChildSpec {
    /// Keeps an existing child of the reconciled parent -- its slot, handle,
    /// and whole subtree -- at this position.
    Keep(NodeHandle),
    /// Mounts a new child at this position.
    Insert(UINode),
}

/// One edit applied by [`UpbNodeTree::with_edits`].
pub enum TreeEdit {
    /// Stands `node` in for the node at `handle`. The handle, the slot, and
    /// the child run all survive; only the node's own fields (and its style
    /// variants, which are sub-messages of it) change. `node` normally comes
    /// from [`copy_node_shallow`] of the current node plus the mutation.
    ReplaceNode { handle: NodeHandle, node: UINode },
    /// A [`Self::ReplaceNode`] whose `node` is the current node with its bindings re-evaluated:
    /// nothing changed but its style selection, its applied style overrides, and the attributes
    /// of bindings whose compile-time phases (`StateBinding.phases`) union to `binding_phases`.
    /// The tree then reports the node's dirty phases without diffing it: the style sets' facet
    /// diff, the overrides' facets and `binding_phases`.
    RebindNode { handle: NodeHandle, node: UINode, binding_phases: u8 },
    /// Replaces the entire child run of `handle` with `children`. Handles to
    /// the previous children (and everything below them) stop resolving; the
    /// parent's handle is unchanged.
    ReplaceChildren { handle: NodeHandle, children: Vec<UINode> },
    /// Sets the child list of `handle` to `children`. A [`ChildSpec::Keep`]
    /// child keeps its handle and subtree untouched; a [`ChildSpec::Insert`]
    /// child is mounted fresh; an existing child named by no `Keep` is
    /// tombstoned. `Keep` handles that are not current children of `handle`
    /// (or repeat one) are ignored. Appending a page to a list therefore
    /// costs O(page), leaves no tombstones, and preserves every existing
    /// item's handle -- which is what lets a host skip re-rendering them.
    ReconcileChildren { handle: NodeHandle, children: Vec<ChildSpec> },
}

/// What a derived tree changed, in the terms a host needs to invalidate its UI.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TreeDelta {
    /// Handles whose node fields or child run changed, deduplicated. Every
    /// handle is valid in the derived tree.
    pub changed_handles: Vec<NodeHandle>,
    /// Revision of the derived tree; see [`UpbNodeTree::revision`].
    pub revision: u64,
    /// The `STYLE_PHASE_*` bits of each entry of `changed_handles` (same length, same order):
    /// which renderer passes the change invalidates. A node whose only change is a reselected
    /// `StyleSet` reports the facets that differ between the two sets (`STYLE_PHASE_PAINT` alone
    /// for a class swap that recolors), plus, for a [`TreeEdit::RebindNode`], the compile-time
    /// phases of the bindings that changed; every other change reports `STYLE_PHASE_ALL`. Empty
    /// when `changed_handles` is (and in deltas built by hand, which hosts read as all-phase).
    pub changed_phases: Vec<u8>,
}

impl TreeDelta {
    /// The phases of `changed_handles[i]`; `STYLE_PHASE_ALL` when unknown.
    pub fn phases_at(&self, i: usize) -> u8 {
        self.changed_phases.get(i).copied().unwrap_or(crate::token_resolver::STYLE_PHASE_ALL)
    }
}

impl UpbNodeTree {
    /// Attaches a cached sub-layout underneath `placeholder`, keeping its arena
    /// alive for as long as this tree lives. Returns the handle of the spliced
    /// root.
    ///
    /// The sub-tree is not copied: its nodes are indexed in place and continue
    /// to live in their own arena. Because attaching changes the shape of the
    /// tree, the index is rebuilt and **all previously issued handles are
    /// invalidated**, including `placeholder`. This is intended for load-time
    /// sub-layout resolution, not per-frame mutation, and so is refused on a
    /// tree that already carries edits: compact first.
    pub fn attach_sub_layout(
        &mut self,
        placeholder: NodeHandle,
        bytes: &[u8],
    ) -> Result<NodeHandle, String> {
        if self.is_patched() {
            return Err("attach_sub_layout requires an unpatched tree; compact first".to_string());
        }
        let placeholder_index =
            self.index_of(placeholder).ok_or_else(|| "Stale placeholder handle".to_string())?;
        let placeholder_raw = self.slots[placeholder_index].raw as usize;

        let mut screen = Self::parse_screen(bytes)?;
        crate::token_resolver::overlay_screen_route_styles(&mut screen);
        crate::proto_schema::register_screen_schemas(&mut screen);
        let spliced_raw = screen.root().__unstable_as_raw_message();
        self.aux_screens.push(Arc::new(screen));
        self.sub_layouts.insert(placeholder_raw, self.aux_screens.len() - 1);
        // Accumulated, never replaced: re-attaching to the same placeholder
        // rebinds `sub_layouts` but leaves the previous screen in `aux_screens`,
        // so its arena is still resident and still ours to report. Set before
        // `reindex`, whose trailing re-account is what publishes the new size.
        self.aux_wire_bytes += bytes.len();

        self.reindex();

        self.slots
            .iter()
            .position(|slot| slot.raw == spliced_raw)
            .map(|index| self.handle_for(index as u32))
            .ok_or_else(|| "Spliced root was not indexed".to_string())
    }

    /// Derives a new tree that differs from this one by `edits`.
    ///
    /// Shares every arena with `self`; copies the 56-byte slot table; keeps the
    /// generation, so every handle that resolved before and was not edited
    /// away resolves to the same node after. Edits naming stale handles are
    /// skipped. The caller publishes the result (`ArcSwap::store`); readers
    /// still holding `self` see a consistent old snapshot.
    pub fn with_edits(&self, edits: Vec<TreeEdit>) -> (UpbNodeTree, TreeDelta) {
        let mut next = self.derived();

        use crate::token_resolver::STYLE_PHASE_ALL;
        let mut changed = Vec::with_capacity(edits.len());
        let mut flipped = Vec::new();
        // The slots whose text inheritance an edit can move (`upb_node_tree_inherit`), and
        // whether their subtrees need it re-applied too.
        let mut reinherit: Vec<(NodeHandle, bool)> = Vec::new();
        for edit in edits {
            let edit_binding_phases = match &edit {
                TreeEdit::RebindNode { binding_phases, .. } => Some(*binding_phases),
                _ => None,
            };
            match edit {
                TreeEdit::ReplaceNode { handle, node }
                | TreeEdit::RebindNode { handle, node, .. } => {
                    if let Some(index) = next.index_of(handle) {
                        let was_flattenable =
                            (next.slots[index].render_flags & RENDER_FLAG_FLATTENABLE) != 0;
                        // Before the replace: an earlier edit of this batch may have put the old
                        // node in an overlay the replace releases.
                        let phases = match edit_binding_phases {
                            Some(binding_phases) => {
                                next.rebind_phases(index, &node, binding_phases)
                            }
                            None => STYLE_PHASE_ALL,
                        };
                        // SAFETY: the slot is live; its own style is null or kept alive.
                        let had_inherited = unsafe {
                            node_or_style_sets_inherited(
                                node_view(next.slots[index].raw),
                                style_view(next.uninherited_style(index)),
                            )
                        };
                        next.replace_node(index, node);
                        // SAFETY: as above, for the replaced node.
                        let has_inherited = unsafe {
                            node_or_style_sets_inherited(
                                node_view(next.slots[index].raw),
                                style_view(next.uninherited_style(index)),
                            )
                        };
                        reinherit.push((handle, had_inherited || has_inherited));
                        next.refresh_slot_text_extras(index);
                        next.refresh_coalesced_text_ancestors(index, &mut flipped);
                        next.refresh_after_restyle(index, was_flattenable, &mut flipped);
                        changed.push((handle, phases));
                    }
                }
                TreeEdit::ReplaceChildren { handle, children } => {
                    if let Some(index) = next.index_of(handle) {
                        let was_flattenable =
                            (next.slots[index].render_flags & RENDER_FLAG_FLATTENABLE) != 0;
                        next.replace_children(index, children);
                        reinherit.push((handle, true));
                        next.refresh_slot_text_extras(index);
                        next.refresh_coalesced_text_ancestors(index, &mut flipped);
                        next.refresh_after_restyle(index, was_flattenable, &mut flipped);
                        changed.push((handle, STYLE_PHASE_ALL));
                    }
                }
                TreeEdit::ReconcileChildren { handle, children } => {
                    if let Some(index) = next.index_of(handle) {
                        let was_flattenable =
                            (next.slots[index].render_flags & RENDER_FLAG_FLATTENABLE) != 0;
                        next.reconcile_children(index, children);
                        reinherit.push((handle, true));
                        next.refresh_slot_text_extras(index);
                        next.refresh_coalesced_text_ancestors(index, &mut flipped);
                        next.refresh_after_restyle(index, was_flattenable, &mut flipped);
                        changed.push((handle, STYLE_PHASE_ALL));
                    }
                }
            }
        }
        let mut restyled = Vec::new();
        for (handle, descend) in reinherit {
            if let Some(index) = next.index_of(handle) {
                next.reinherit_text(index, descend, &mut restyled, &mut flipped);
            }
        }
        changed.extend(
            restyled.into_iter().map(|index| (next.handle_for(index as u32), STYLE_PHASE_ALL)),
        );
        next.finish_derived(changed, flipped)
    }

    /// Refreshes `slot_text_extras` on coalesced inline `TEXT` / `<li>` ancestors of `index`
    /// after an edit to `index` or its children, recording affected ancestors in `flipped`.
    pub(crate) fn refresh_coalesced_text_ancestors(
        &mut self,
        index: usize,
        flipped: &mut Vec<usize>,
    ) {
        let mut p = self.slots[index].parent;
        while p >= 0 {
            let p_idx = p as usize;
            let raw = self.slots[p_idx].raw;
            let is_inline_host = !raw.is_null() && {
                // SAFETY: `raw` is live and backed by an arena held by `self`.
                let node = unsafe { node_view(raw) };
                node.r#type() == layout_proto::NodeType::Text
                    || (node.r#type() == layout_proto::NodeType::Box
                        && node.semantic_tag() == layout_proto::SemanticTag::Li)
            };
            if self.refresh_slot_text_extras(p_idx) {
                flipped.push(p_idx);
            }
            if !is_inline_host {
                break;
            }
            p = self.slots[p_idx].parent;
        }
    }

    /// The `STYLE_PHASE_*` bits rebinding live slot `index`'s node to `new` invalidates
    /// ([`TreeEdit::RebindNode`]): the facets that differ between the two selected sets
    /// ([`crate::token_resolver::CoreStyleTable::phase_diff`]), plus the facets of either side's
    /// applied overrides ([`crate::token_resolver::own_style_phases`]), plus `binding_phases`, the
    /// compile-time phases of the bindings that changed. Nothing is diffed: the compiler stamped
    /// what each binding can touch, and the core names every field it writes into an own style
    /// (a resolved or bound direction included:
    /// [`crate::token_resolver::set_core_layout_direction`]).
    pub(crate) fn rebind_phases(&self, index: usize, new: &UINode, binding_phases: u8) -> u8 {
        use crate::token_resolver::{own_style_phases, STYLE_PHASE_ALL};
        // SAFETY: `index` resolved through `index_of`, so the slot is live.
        let old = unsafe { node_view(self.slots[index].raw) };
        let new = new.as_view();
        let (old_own, new_own) = (own_style_phases(old), own_style_phases(new));
        let set_phases = if old.style() == new.style() {
            0
        } else {
            crate::token_resolver::GLOBAL_STYLE_TABLE
                .read()
                .map_or(STYLE_PHASE_ALL, |t| t.phase_diff(old.style(), new.style()))
        };
        set_phases | old_own | new_own | (binding_phases & STYLE_PHASE_ALL)
    }

    /// Derives a new tree whose slots are re-resolved against the active token theme (color
    /// scheme x contrast, [`crate::token_resolver::active_token_theme`]) and token set: each
    /// slot's shared
    /// style is re-materialized (an own style re-baked, [`Self::base_style_raw`]), and its
    /// render flags, packed typography, flat classification and packed text spans recomputed.
    /// Shares every arena with `self` and keeps the generation, like [`Self::with_edits`].
    ///
    /// A shared style that uses no theme-varying color is the same `Arc` in every theme, and an
    /// own style without one is the node's own message, so only the nodes that use one are
    /// reported in `TreeDelta::changed_handles` (with the owner of any hover / pressed variant
    /// that changed).
    pub fn with_restyled_slots(&self) -> (UpbNodeTree, TreeDelta) {
        use crate::token_resolver::{STYLE_PHASE_PAINT, STYLE_STATE_HOVER, STYLE_STATE_PRESSED};
        let mut next = self.derived();
        let mut is_variant = vec![false; next.slots.len()];
        for slot in &next.slots {
            for at in [slot.hover, slot.active] {
                if at >= 0 {
                    is_variant[at as usize] = true;
                }
            }
        }
        for combos in next.combo_slots.values() {
            for at in combos.owned() {
                is_variant[at] = true;
            }
        }
        let mut changed = Vec::new();
        let mut flipped = Vec::new();
        for index in 0..next.slots.len() {
            let raw = next.slots[index].raw;
            if raw.is_null() || is_variant[index] {
                continue;
            }
            let was_flattenable = (next.slots[index].render_flags & RENDER_FLAG_FLATTENABLE) != 0;
            let style = next.unless_same_bake(index, next.base_style_raw(raw));
            let mut repaint = false;
            if let Some((base_slot, merged_slot)) = next.inherited_styles.get_mut(&(index as u32)) {
                if *merged_slot == next.slot_style[index] as usize {
                    *base_slot = style as usize;
                } else if next.restyle_slot(index, style) {
                    next.refresh_after_restyle(index, was_flattenable, &mut flipped);
                    repaint = true;
                }
            } else if next.restyle_slot(index, style) {
                next.refresh_after_restyle(index, was_flattenable, &mut flipped);
                repaint = true;
            }
            if next.slot_text_extras[index].is_some() {
                let before = next.slot_text_extras[index].as_ref().map(|e| Arc::clone(&e.spans));
                next.refresh_slot_text_extras(index);
                let after = next.slot_text_extras[index].as_ref().map(|e| Arc::clone(&e.spans));
                repaint |= before.as_deref() != after.as_deref();
            }
            let variants = [
                (STYLE_STATE_HOVER, next.slots[index].hover),
                (STYLE_STATE_PRESSED, next.slots[index].active),
            ];
            for (state, at) in variants {
                if at < 0 || next.slots[at as usize].raw.is_null() {
                    continue;
                }
                let Some((_, style, _)) = next.variant_spec(raw, state) else {
                    continue;
                };
                let style = next.unless_same_bake(at as usize, style);
                if next.restyle_slot(at as usize, style) {
                    changed.push((next.handle_for(at as u32), STYLE_PHASE_PAINT));
                    repaint = true;
                }
            }
            if let Some(combos) = next.combo_slots.get(&(index as u32)).cloned() {
                // SAFETY: the slot is live, so its pointer is backed by an arena this tree holds.
                let owner = unsafe { node_view(raw) };
                let set = owner.style();
                let table = crate::token_resolver::GLOBAL_STYLE_TABLE.read();
                for c in ComboSlots::owned_combos(combos.states) {
                    let at = combos.slots[c as usize];
                    if at < 0 || next.slots[at as usize].raw.is_null() {
                        continue;
                    }
                    let style = table.as_ref().ok().and_then(|t| t.materialize(set, c)).map_or(
                        std::ptr::null(),
                        |shared| {
                            next.keep_style(crate::token_resolver::with_applied_overrides(
                                owner, shared,
                            ))
                        },
                    );
                    if next.restyle_slot(at as usize, style) {
                        changed.push((next.handle_for(at as u32), STYLE_PHASE_PAINT));
                        repaint = true;
                    }
                }
            }
            if repaint {
                changed.push((next.handle_for(index as u32), STYLE_PHASE_PAINT));
            }
        }
        // The loop above re-resolved every `TEXT` slot to its own style; inheritance goes back
        // on top, from colors the new theme may have changed.
        if !next.slots.is_empty() {
            let mut restyled = Vec::new();
            next.reinherit_text(0, true, &mut restyled, &mut flipped);
            changed.extend(restyled.into_iter().map(|index| {
                (next.handle_for(index as u32), crate::token_resolver::STYLE_PHASE_ALL)
            }));
        }
        next.finish_derived(changed, flipped)
    }

    /// `style`, a fresh bake of live slot `index`'s own style ([`Self::base_style_raw`]), or the
    /// slot's current style when that is an equal bake: an own style that renders the same in
    /// the new theme (e.g. a contrast switch for a token without a `.hc` value) is no change.
    pub(crate) fn unless_same_bake(&self, index: usize, style: *const c_void) -> *const c_void {
        use protobuf::Serialize as _;
        let old = self.uninherited_style(index);
        // SAFETY: the slot is live, so its pointer is backed by an arena this tree holds.
        let node = unsafe { node_view(self.slots[index].raw) };
        if old == style || !node.has_layout_style() {
            return style;
        }
        // SAFETY: both are null or `LayoutStyle`s kept alive by an arena or `style_keep`.
        let (Some(a), Some(b)) = (unsafe { style_view(old) }, unsafe { style_view(style) }) else {
            return style;
        };
        match (a.to_owned().serialize(), b.to_owned().serialize()) {
            (Ok(a), Ok(b)) if a == b => old,
            _ => style,
        }
    }

    /// Points live slot `index` at `style` (re-resolved for the same node) and recomputes its
    /// node-local render flags, typography and flat classification, leaving its node, overlay
    /// charge and child run alone. Returns whether anything changed; the caller re-folds the
    /// derived ancestor state ([`Self::refresh_after_restyle`]) for a non-variant slot.
    pub(crate) fn restyle_slot(&mut self, index: usize, style: *const c_void) -> bool {
        let raw = self.slots[index].raw;
        // SAFETY: the slot is live, so `raw` is backed by an arena this tree holds, and `style`
        // is null or a `LayoutStyle` kept alive by that arena or `style_keep`.
        let (render_flags, typo_lo, typo_hi) =
            compute_slot_flags_and_typography(unsafe { node_view(raw) }, unsafe {
                style_view(style)
            });
        let slot = self.slots[index];
        // `typo_hi` also carries the spans bit `refresh_slot_text_extras` owns.
        let spans_bit = slot.typo_hi & TYPO_FLAG_HAS_SPANS_OR_COALESCED_TEXT;
        if style == self.slot_style[index]
            && typo_lo == slot.typo_lo
            && (typo_hi & !TYPO_FLAG_HAS_SPANS_OR_COALESCED_TEXT) == (slot.typo_hi & !spans_bit)
        {
            return false;
        }
        self.slot_style[index] = style;
        self.slots[index].render_flags = render_flags;
        self.slots[index].typo_lo = typo_lo;
        self.slots[index].typo_hi = typo_hi | spans_bit;
        let previous = self.slot_flat[index];
        // SAFETY: as above.
        let local = classify_flat_local(
            unsafe { node_view(raw) },
            unsafe { style_view(style) },
            render_flags,
            typo_hi,
            self.sub_layouts.contains_key(&(raw as usize)),
        );
        // The node-local half only; the caller re-folds the subtree half.
        self.slot_flat[index] = SlotFlatClass {
            subtree_reasons: previous.subtree_reasons,
            subtree: previous.subtree,
            hybrid_leaves: previous.hybrid_leaves,
            ..local
        };
        true
    }

    /// Re-derives the ancestor state a rewrite of slot `index` can move: the subtree overlay
    /// bit, the flat classification, the absolute-child bit and `RENDER_FLAG_FLATTENABLE`.
    /// Pushes every ancestor whose state a host reads changed onto `flipped`.
    pub(crate) fn refresh_after_restyle(
        &mut self,
        index: usize,
        was_flattenable: bool,
        flipped: &mut Vec<usize>,
    ) {
        self.refresh_ancestors(index, flipped);
        self.refresh_flat_ancestors(index, flipped);
        self.refresh_has_absolute_child(index, flipped);
        if self.refresh_flattenable(index, was_flattenable) {
            let mut anc = self.slots[index].parent;
            while anc >= 0 {
                let anc_idx = anc as usize;
                flipped.push(anc_idx);
                if (self.slots[anc_idx].render_flags & RENDER_FLAG_FLATTENABLE) == 0 {
                    break;
                }
                anc = self.slots[anc_idx].parent;
            }
        }
    }

    /// A copy-on-write clone of `self` for a derivation: shares every arena, copies the slot
    /// tables, keeps the generation and bumps the revision.
    pub(crate) fn derived(&self) -> UpbNodeTree {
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
            revision: self.revision + 1,
            wire_bytes: self.wire_bytes,
            aux_wire_bytes: self.aux_wire_bytes,
            aux_slots: self.aux_slots,
            archetype_id: self.archetype_id,
            accounted_bytes: 0,
            text_color_tracks: std::sync::OnceLock::new(),
        }
    }

    /// Reports `changed` slots (each with its `STYLE_PHASE_*` bits) plus the ancestors in
    /// `flipped` as the derivation's delta. A handle reported more than once gets the union of
    /// its phases.
    pub(crate) fn finish_derived(
        mut self,
        mut changed: Vec<(NodeHandle, u8)>,
        flipped: Vec<usize>,
    ) -> (UpbNodeTree, TreeDelta) {
        // Ancestors whose `RENDER_FLAG_SUBTREE_HAS_OVERLAY_OR_LIFECYCLE` or flat-canvas
        // classification flipped, or parent `BOX` nodes whose child `STACK` is (or was) flattened
        // into them, are reported as changed too: their own fields are untouched, but a host that
        // derived layout from the child or bit must re-read it.
        changed.extend(
            flipped.into_iter().map(|index| {
                (self.handle_for(index as u32), crate::token_resolver::STYLE_PHASE_ALL)
            }),
        );
        // A later edit may tombstone an earlier edit's target (a re-merged
        // repeater item whose run is then rebuilt), and a host must never be
        // handed a dead handle to invalidate.
        changed.retain(|&(handle, _)| self.index_of(handle).is_some());
        changed.sort_unstable_by_key(|&(handle, _)| handle);
        let mut handles: Vec<NodeHandle> = Vec::with_capacity(changed.len());
        let mut phases: Vec<u8> = Vec::with_capacity(changed.len());
        for (handle, phase) in changed {
            match (handles.last(), phases.last_mut()) {
                (Some(&last), Some(merged)) if last == handle => *merged |= phase,
                _ => {
                    handles.push(handle);
                    phases.push(phase);
                }
            }
        }

        self.reaccount_active_bytes();
        let delta =
            TreeDelta { changed_handles: handles, revision: self.revision, changed_phases: phases };
        (self, delta)
    }

    /// Takes ownership of `node` as a new overlay arena. Charged to nothing
    /// yet; `push_slot`/`point_slot` add the slots that live in it.
    pub(crate) fn install_overlay(&mut self, node: UINode) -> i32 {
        let stamp = NEXT_COALESCED_TEXT_REV.fetch_add(1, Ordering::Relaxed);
        let overlay = Overlay { node: Some(Arc::new(node)), live_slots: 0, stamp };
        self.live_overlays += 1;
        match self.free_overlays.pop() {
            Some(index) => {
                self.overlays[index as usize] = overlay;
                index as i32
            }
            None => {
                self.overlays.push(overlay);
                (self.overlays.len() - 1) as i32
            }
        }
    }

    /// Un-charges one slot from `overlay`, releasing the arena once nothing
    /// points into it any more.
    pub(crate) fn release_overlay_slot(&mut self, overlay: usize) {
        let entry = &mut self.overlays[overlay];
        entry.live_slots -= 1;
        if entry.live_slots == 0 && entry.node.take().is_some() {
            self.live_overlays -= 1;
            self.free_overlays.push(overlay as u32);
        }
    }

    /// Repoints a live slot at `raw`, which lives in `overlay`'s arena, moving
    /// the slot's charge from its previous arena.
    pub(crate) fn point_slot(&mut self, index: usize, raw: *const c_void, overlay: i32) {
        let style = self.base_style_raw(raw);
        self.point_slot_styled(index, raw, style, overlay);
    }

    /// [`Self::point_slot`] with the slot's resolved style already known.
    pub(crate) fn point_slot_styled(
        &mut self,
        index: usize,
        raw: *const c_void,
        style: *const c_void,
        overlay: i32,
    ) {
        let previous = self.slots[index].overlay;
        if previous >= 0 {
            self.release_overlay_slot(previous as usize);
        }
        self.slots[index].raw = raw;
        self.slots[index].overlay = overlay;
        // SAFETY: as in `push_slot_styled`.
        let (render_flags, typo_lo, typo_hi) = if raw.is_null() {
            (0, 0, 0)
        } else {
            compute_slot_flags_and_typography(unsafe { node_view(raw) }, unsafe {
                style_view(style)
            })
        };
        self.slot_style[index] = style;
        self.slots[index].render_flags = render_flags;
        self.slots[index].typo_lo = typo_lo;
        self.slots[index].typo_hi = typo_hi;
        // The node-local half only; the caller re-folds the subtree half
        // (`refresh_flat_ancestors`), since the child run is unchanged but the local mode moved.
        self.slot_flat[index] = if raw.is_null() {
            SlotFlatClass::default()
        } else {
            // SAFETY: `raw` is live in `overlay`'s arena, which `self.overlays` keeps alive.
            classify_flat_local(
                unsafe { node_view(raw) },
                unsafe { style_view(style) },
                render_flags,
                typo_hi,
                self.sub_layouts.contains_key(&(raw as usize)),
            )
        };
        if overlay >= 0 {
            self.overlays[overlay as usize].live_slots += 1;
        }
    }

    pub(crate) fn replace_node(&mut self, index: usize, node: UINode) {
        // SAFETY: `index` resolved through `index_of`, so the slot is live.
        let old_id_hash = fnv1a_64(unsafe { node_view(self.slots[index].raw) }.id().as_bytes());

        let view = node.as_view();
        let raw = view.__unstable_as_raw_message();
        let new_id_hash = fnv1a_64(view.id().as_bytes());

        let overlay = self.install_overlay(node);
        self.point_slot(index, raw, overlay);
        // Resolved after the install, from the installed node's set.
        let hover_raw = self.variant_spec(raw, crate::token_resolver::STYLE_STATE_HOVER);
        let active_raw = self.variant_spec(raw, crate::token_resolver::STYLE_STATE_PRESSED);

        let hover = self.slots[index].hover;
        self.slots[index].hover = self.place_style(index, hover, hover_raw, overlay);
        let active = self.slots[index].active;
        self.slots[index].active = self.place_style(index, active, active_raw, overlay);
        self.place_combos(index);

        if new_id_hash != old_id_hash {
            self.id_index.forget(old_id_hash, index as u32);
            self.id_index.add(new_id_hash, index as u32);
        }
    }

    /// Points `owner`'s style slot at `variant` (a style variant living in
    /// `overlay`'s arena), or clears it when the replacement has none.
    ///
    /// A style variant is nearly always a leaf -- a bag of style fields with
    /// no children of its own -- so when both the old and the new variant are
    /// leaves the existing slot is reused in place and the table does not
    /// grow at all. Otherwise the old subtree is tombstoned and the new one is
    /// appended as a block, exactly as a child run would be.
    pub(crate) fn place_style(
        &mut self,
        owner: usize,
        existing: i32,
        variant: Option<(*const c_void, *const c_void, bool)>,
        overlay: i32,
    ) -> i32 {
        let Some((raw, style, synthetic)) = variant else {
            if existing >= 0 {
                self.tombstone_subtree(existing as usize);
            }
            return NO_SLOT;
        };
        // SAFETY: `raw` is a sub-message of the overlay node installed by the
        // caller, whose arena `self.overlays` now keeps alive.
        let new_is_leaf = is_leaf(unsafe { node_view(raw) });
        let old_is_leaf = existing >= 0 && {
            let slot = self.slots[existing as usize];
            self.children_len(existing as usize) == 0 && slot.hover < 0 && slot.active < 0
        };
        let overlay = if synthetic { NO_OVERLAY } else { overlay };
        if new_is_leaf && old_is_leaf {
            self.point_slot_styled(existing as usize, raw, style, overlay);
            return existing;
        }
        if existing >= 0 {
            self.tombstone_subtree(existing as usize);
        }
        let start = self.slots.len();
        self.push_slot_styled(raw, style, owner as i32, overlay);
        // Style variants never enter the id index, and neither do their
        // descendants' style variants; children of a variant do.
        let (style_slots, _) = self.index_from(start);
        let mut nested = vec![start as u32];
        nested.extend(style_slots);
        nested.sort_unstable();
        let (base_len, mut added) = (self.slots.len(), std::mem::take(&mut self.id_index.added));
        bucket_ids(&self.slots, start..base_len, &nested, &mut added);
        self.id_index.added = added;
        start as i32
    }

    pub(crate) fn replace_children(&mut self, index: usize, children: Vec<UINode>) {
        for child in self.child_slots(index) {
            self.retire_subtree(child);
        }
        self.child_lists.remove(&(index as u32));
        let start = self.slots.len();
        let mut order: Vec<u32> = Vec::with_capacity(children.len());
        let mut recycled: Vec<u32> = Vec::new();
        for child in children {
            order.push(self.insert_child(index, child, &mut recycled));
        }
        self.set_child_order(index, order);
        self.index_appended(start);
        self.finish_recycled(recycled);
    }

    /// Mounts `node` as a new child subtree of `slots[parent]` and returns its root slot: in the
    /// slots of a retired subtree of the same shape when there is one (`recycled` collects
    /// them, for [`Self::finish_recycled`]), else appended after the table's end (for
    /// [`Self::index_appended`]).
    pub(crate) fn insert_child(
        &mut self,
        parent: usize,
        node: UINode,
        recycled: &mut Vec<u32>,
    ) -> u32 {
        let raw = node.as_view().__unstable_as_raw_message();
        let overlay = self.install_overlay(node);
        if let Some(root) = self.take_free_subtree(raw) {
            self.fill_free_subtree(root as usize, raw, parent as i32, overlay, recycled);
            return root;
        }
        self.push_slot(raw, parent as i32, overlay)
    }

    /// Stores `order` as `slots[index]`'s children: a run when contiguous, else an explicit list.
    pub(crate) fn set_child_order(&mut self, index: usize, order: Vec<u32>) {
        self.child_lists.remove(&(index as u32));
        let contiguous = order.windows(2).all(|pair| pair[1] == pair[0] + 1);
        if order.is_empty() {
            self.slots[index].child_start = NO_SLOT;
            self.slots[index].child_count = 0;
        } else if contiguous {
            self.slots[index].child_start = order[0] as i32;
            self.slots[index].child_count = order.len() as u32;
        } else {
            let position =
                order.iter().enumerate().map(|(pos, &child)| (child, pos as u32)).collect();
            self.slots[index].child_start = NO_SLOT;
            self.slots[index].child_count = order.len() as u32 | CHILD_LIST_EXPLICIT;
            self.child_lists.insert(index as u32, Arc::new(ChildList { order, position }));
        }
    }

    /// Indexes the slots appended from `start` on (their subtrees, flags and ids).
    pub(crate) fn index_appended(&mut self, start: usize) {
        if self.slots.len() > start {
            let (style_slots, _) = self.index_from(start);
            let (end, mut added) = (self.slots.len(), std::mem::take(&mut self.id_index.added));
            bucket_ids(&self.slots, start..end, &style_slots, &mut added);
            self.id_index.added = added;
        }
    }

    /// Tombstones the child subtree at `root` and, when its slots can host another subtree
    /// ([`Self::slot_shape`]), offers them for reuse.
    pub(crate) fn retire_subtree(&mut self, root: usize) {
        let shape = self.slot_shape(root);
        self.tombstone_subtree(root);
        if let Some(shape) = shape {
            self.free_subtrees.entry(shape).or_default().push_back(root as u32);
        }
    }

    /// Shape of the live subtree at `root` -- its preorder child counts -- when its slots can be
    /// reused for a new subtree: every child list a contiguous run, and no style-variant or
    /// combo slots and no spliced sub-layout anywhere in it. Matches [`Self::node_shape`].
    pub(crate) fn slot_shape(&self, root: usize) -> Option<u64> {
        let mut h = SHAPE_SEED;
        let mut pending = vec![root];
        while let Some(index) = pending.pop() {
            let slot = self.slots[index];
            if slot.raw.is_null()
                || slot.child_count & CHILD_LIST_EXPLICIT != 0
                || slot.hover >= 0
                || slot.active >= 0
                || self.combo_slots.contains_key(&(index as u32))
                || self.sub_layouts.contains_key(&(slot.raw as usize))
            {
                return None;
            }
            let n = self.children_len(index);
            h = shape_mix(h, u64::from(n) + 1);
            if n > 0 {
                let start = slot.child_start as usize;
                pending.extend((start..start + n as usize).rev());
            }
        }
        Some(h)
    }

    /// Shape of the subtree of the not-yet-indexed node at `raw`, as [`Self::slot_shape`] would
    /// compute it once indexed; `None` when indexing it would create style-variant or combo
    /// slots (its set defines interaction states) or splice a sub-layout.
    pub(crate) fn node_shape(&self, raw: *const c_void) -> Option<u64> {
        let table = crate::token_resolver::GLOBAL_STYLE_TABLE.read().ok()?;
        let mut h = SHAPE_SEED;
        let mut pending = vec![raw];
        while let Some(raw) = pending.pop() {
            if self.sub_layouts.contains_key(&(raw as usize)) {
                return None;
            }
            // SAFETY: `raw` is a live `upb_Message*` in an overlay arena `self` holds.
            let node = unsafe { node_view(raw) };
            if node.style() != 0 && table.interaction_states(node.style()) != 0 {
                return None;
            }
            let children: Vec<*const c_void> =
                node.children().into_iter().map(|c| c.__unstable_as_raw_message()).collect();
            h = shape_mix(h, children.len() as u64 + 1);
            pending.extend(children.into_iter().rev());
        }
        Some(h)
    }

    /// Takes a retired subtree with the shape of the node at `raw`, if any.
    pub(crate) fn take_free_subtree(&mut self, raw: *const c_void) -> Option<u32> {
        if self.free_subtrees.is_empty() {
            return None;
        }
        let shape = self.node_shape(raw)?;
        // Oldest first: a run replaced item for item reuses the old run's slots in order, so the
        // new run stays contiguous.
        let roots = self.free_subtrees.get_mut(&shape)?;
        let root = roots.pop_front();
        if roots.is_empty() {
            self.free_subtrees.remove(&shape);
        }
        root
    }

    /// Points the retired subtree at `root` (of the same shape, [`Self::take_free_subtree`]) at
    /// the node at `raw` and its descendants, as `push_slot` and `index_from` would have laid
    /// them out, charging every slot to `overlay` and bumping each slot's epoch. Each slot keeps
    /// its child run, so the subtree keeps the breadth-first layout it was indexed with.
    pub(crate) fn fill_free_subtree(
        &mut self,
        root: usize,
        raw: *const c_void,
        parent: i32,
        overlay: i32,
        recycled: &mut Vec<u32>,
    ) {
        let mut pending = vec![(root, raw, parent)];
        while let Some((index, raw, parent)) = pending.pop() {
            let style = self.base_style_raw(raw);
            // SAFETY: `raw` is live in `overlay`'s arena, which `self.overlays` keeps alive, and
            // `style` is null or kept alive by that arena or `style_keep`.
            let (node, style_v) = unsafe { (node_view(raw), style_view(style)) };
            let (render_flags, typo_lo, typo_hi) = compute_slot_flags_and_typography(node, style_v);
            let slot = &mut self.slots[index];
            debug_assert!(slot.raw.is_null(), "recycling a live slot");
            slot.raw = raw;
            slot.parent = parent;
            slot.hover = NO_SLOT;
            slot.active = NO_SLOT;
            slot.overlay = overlay;
            slot.render_flags = render_flags;
            slot.typo_lo = typo_lo;
            slot.typo_hi = typo_hi;
            let child_start = slot.child_start;
            self.slot_text_extras[index] = None;
            self.slot_flat[index] =
                classify_flat_local(node, style_v, render_flags, typo_hi, false);
            self.slot_style[index] = style;
            self.slot_epoch[index] = self.slot_epoch[index].wrapping_add(1);
            self.tombstones -= 1;
            if overlay >= 0 {
                self.overlays[overlay as usize].live_slots += 1;
            }
            recycled.push(index as u32);
            for (n, child) in node.children().into_iter().enumerate() {
                pending.push((
                    child_start as usize + n,
                    child.__unstable_as_raw_message(),
                    index as i32,
                ));
            }
        }
    }

    /// Folds flags and indexes ids for the slots [`Self::fill_free_subtree`] recycled, as
    /// [`Self::index_appended`] does for appended ones. Within a recycled subtree every child
    /// slot follows its parent, so one descending pass folds children before parents.
    pub(crate) fn finish_recycled(&mut self, mut recycled: Vec<u32>) {
        if recycled.is_empty() {
            return;
        }
        recycled.sort_unstable();
        for &index in recycled.iter().rev() {
            self.fold_subtree_bits(index as usize);
        }
        for &index in &recycled {
            self.mark_flattenable_or_text(index as usize);
            // SAFETY: just filled, so live.
            let id = unsafe { node_view(self.slots[index as usize].raw) }.id();
            if !id.is_empty() {
                self.id_index.add(fnv1a_64(id.as_bytes()), index);
            }
        }
    }

    /// Applies a [`TreeEdit::ReconcileChildren`] to `slots[index]`.
    ///
    /// Kept children stay in their slots, so their handles and subtrees are
    /// untouched. Inserted children are pushed as one contiguous block after
    /// the table's end and indexed with `index_from`, exactly as
    /// `replace_children` does. When the resulting list happens to be
    /// contiguous it is stored as an ordinary run; otherwise the parent is
    /// flagged [`CHILD_LIST_EXPLICIT`] and its order lives in `child_lists`.
    pub(crate) fn reconcile_children(&mut self, index: usize, specs: Vec<ChildSpec>) {
        let previous: Vec<usize> = self.child_slots(index).collect();
        let previous_set: HashSet<usize> = previous.iter().copied().collect();
        let kept: HashSet<usize> = specs
            .iter()
            .filter_map(|spec| match spec {
                ChildSpec::Keep(handle) => self.index_of(*handle),
                ChildSpec::Insert(_) => None,
            })
            .filter(|child| previous_set.contains(child))
            .collect();
        // Removed children are retired first, so the children this edit inserts can reuse their
        // slots.
        for &child in &previous {
            if !kept.contains(&child) {
                self.retire_subtree(child);
            }
        }
        let mut placed: HashSet<usize> = HashSet::with_capacity(kept.len());
        let mut order: Vec<u32> = Vec::with_capacity(specs.len());
        let mut recycled: Vec<u32> = Vec::new();
        let start = self.slots.len();
        for spec in specs {
            match spec {
                ChildSpec::Keep(handle) => {
                    if let Some(child) = self.index_of(handle) {
                        if kept.contains(&child) && placed.insert(child) {
                            order.push(child as u32);
                        }
                    }
                }
                ChildSpec::Insert(node) => {
                    order.push(self.insert_child(index, node, &mut recycled));
                }
            }
        }
        self.set_child_order(index, order);
        self.index_appended(start);
        self.finish_recycled(recycled);
    }

    /// Tombstones `root` and everything reachable below it -- children, style
    /// variants, spliced sub-layouts -- releasing each slot's arena charge.
    pub(crate) fn tombstone_subtree(&mut self, root: usize) {
        let mut pending = vec![root];
        while let Some(index) = pending.pop() {
            let slot = self.slots[index];
            if slot.raw.is_null() {
                continue;
            }
            // SAFETY: the slot is live, so its pointer is still backed by an
            // arena this tree holds.
            let id_hash = fnv1a_64(unsafe { node_view(slot.raw) }.id().as_bytes());
            self.id_index.forget(id_hash, index as u32);

            self.slots[index].raw = std::ptr::null();
            if let Some(extras) = self.slot_text_extras.get_mut(index) {
                *extras = None;
            }
            if let Some(flat) = self.slot_flat.get_mut(index) {
                *flat = SlotFlatClass::default();
            }
            if let Some(style) = self.slot_style.get_mut(index) {
                *style = std::ptr::null();
            }
            self.inherited_styles.remove(&(index as u32));
            self.tombstones += 1;
            if slot.overlay >= 0 {
                self.release_overlay_slot(slot.overlay as usize);
            }

            pending.extend(self.child_slots(index));
            if slot.child_count & CHILD_LIST_EXPLICIT != 0 {
                // The list dies with its parent; clear the flag too so nothing
                // can look it up again.
                self.child_lists.remove(&(index as u32));
                self.slots[index].child_start = NO_SLOT;
                self.slots[index].child_count = 0;
            }
            if slot.hover >= 0 {
                pending.push(slot.hover as usize);
            }
            if slot.active >= 0 {
                pending.push(slot.active as usize);
            }
            if let Some(combos) = self.combo_slots.remove(&(index as u32)) {
                pending.extend(combos.owned());
            }
        }
    }
}
