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

//! Incremental repeater diffing (`RepeaterSnapshot`), in-place row updates, and item keying.

use super::*;

/// What a repeater last expanded, recorded so the next write to its items key
/// can be classified instead of always rebuilding every instance.
///
/// Written in the same `MountBatch` flush as the bindings of the instances it
/// describes, and dropped with the `Each` node by `forget_nodes`. A snapshot
/// that disagrees with the tree (e.g. a child count mismatch) is never
/// trusted: the update falls back to a full rebuild.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct RepeaterSnapshot {
    /// Canonical hash of each (filtered) item, in order.
    pub item_hashes: Vec<u64>,
    /// Each item's key when the repeater declares one and every key is
    /// present and unique; `None` otherwise (index-based instance ids).
    pub item_keys: Option<Vec<String>>,
    /// How many instances each item mounted. Not a fixed stride: an item
    /// mounts one instance per non-`Fallback` template child, and a child
    /// that fails to mount is skipped.
    pub instances_per_item: Vec<u32>,
    /// Number of `Fallback` instances rendered when the list was empty.
    pub fallback_instances: u32,
    /// How many items passed the filter, including any past the repeater's
    /// window (`RepeaterBinding::window`), which `item_hashes` leaves out.
    pub total_items: usize,
}

/// How a write to a repeater's watched keys is applied to its children.
pub(crate) enum RepeaterUpdate {
    /// The filtered item list is identical to what is rendered: no edit.
    Unchanged,
    /// Existing instances keep their handles; only new or changed items are
    /// mounted or updated in place. Carries the new child list and any
    /// in-place descendant node updates `(handle, node, binding_phases)`.
    Reconcile { children: Vec<ChildSpec>, item_edits: Vec<(NodeHandle, crate::ProtoUiNode, u8)> },
    /// Anything the fast paths do not cover: re-expand every instance.
    Rebuild,
}

pub(crate) struct RepeaterInPlaceUpdateCtx<'a, 'b> {
    pub(crate) binding: &'a crate::RepeaterBinding,
    pub(crate) compiled_tpl: &'a CompiledRepeaterTemplate,
    pub(crate) hoisted_outer_values: &'a [ast_evaluator::EvaluatedValue],
    pub(crate) tree: &'a UpbNodeTree,
    pub(crate) viewport_state: &'a AetherHostState,
    pub(crate) state_store: &'a Arc<StateStore>,
    pub(crate) evaluator: &'b mut ast_evaluator::AstEvaluator,
    pub(crate) class_changed_ids: &'a std::collections::HashSet<String>,
    pub(crate) last_eval_updates: &'b mut Vec<(String, HashMap<String, String>)>,
    pub(crate) template_style_updates: &'b mut Vec<(String, crate::NodeTemplateStyle)>,
    pub(crate) scope_updates:
        &'b mut Vec<(Vec<String>, String, Arc<HashMap<String, ast_evaluator::EvaluatedValue>>)>,
}

pub(crate) struct RepeaterRowUpdateState<'a> {
    pub(crate) prefix: String,
    pub(crate) is_keyed: bool,
    pub(crate) row_scope: LazyRowScope<'a>,
    pub(crate) evaluator_has_row_scope: bool,
    pub(crate) item_edits: Vec<(NodeHandle, crate::ProtoUiNode, u8)>,
    pub(crate) local_eval_updates: Vec<(String, HashMap<String, String>)>,
    pub(crate) local_template_styles: Vec<(String, crate::NodeTemplateStyle)>,
    pub(crate) local_scope_updates:
        Vec<(Vec<String>, String, Arc<HashMap<String, ast_evaluator::EvaluatedValue>>)>,
}

pub(crate) fn try_update_repeater_node_in_place(
    tpl_node: UINodeView<'_>,
    compiled: &CompiledTemplateNode,
    handle: NodeHandle,
    row: &mut RepeaterRowUpdateState<'_>,
    ctx: &mut RepeaterInPlaceUpdateCtx<'_, '_>,
) -> bool {
    if !compiled.can_update_in_place {
        return false;
    }
    let tree = ctx.tree;
    let Some(existing_view) = tree.node(handle) else {
        return false;
    };
    if tpl_node.r#type() != existing_view.r#type()
        || compiled.children.len() != tree.child_count(handle) as usize
    {
        return false;
    }

    let prefix = row.prefix.as_str();
    let is_keyed = row.is_keyed;
    let hoisted_outer_values = ctx.hoisted_outer_values;
    let viewport_state = ctx.viewport_state;
    let state_store = ctx.state_store;
    let needs_action_scope_restamp =
        compiled.any_action_wants_row_scope && !(is_keyed && compiled.actions_only_read_key_field);

    let resolved_id = if prefix.is_empty() || compiled.raw_id.is_empty() {
        compiled.raw_id.clone()
    } else {
        format!("{prefix}:{}", compiled.raw_id)
    };
    let class_changed = !resolved_id.is_empty() && ctx.class_changed_ids.contains(&resolved_id);
    let has_class_override = class_changed
        || (!resolved_id.is_empty() && state_store.has_class_overrides_for(&resolved_id));
    if compiled.single_local_text_binding && !has_class_override {
        let sb = &compiled.state_bindings[0];
        let Ok(val) = eval_compiled_binding_expr(
            &sb.expr,
            &mut row.row_scope,
            hoisted_outer_values,
            ctx.evaluator,
            &mut row.evaluator_has_row_scope,
            None,
        ) else {
            return false;
        };
        let val_str = match val {
            ast_evaluator::EvaluatedValue::Null => String::new(),
            ast_evaluator::EvaluatedValue::Array(_) | ast_evaluator::EvaluatedValue::Object(_) => {
                val.to_state_string()
            }
            other => other.coerce_to_string(),
        };
        let old_text = existing_view.text_value().to_str().unwrap_or_default();
        let text_changed = val_str != old_text;
        if text_changed || needs_action_scope_restamp {
            let mut node = crate::upb_node_tree::copy_node_shallow(existing_view);
            if text_changed {
                if !resolved_id.is_empty() {
                    let mut attrs = HashMap::with_capacity(1);
                    attrs.insert(sb.attr_name.clone(), val_str.clone());
                    row.local_eval_updates.push((resolved_id.clone(), attrs));
                }
                node.as_mut().set_text_value(val_str.as_str());
            }
            if needs_action_scope_restamp {
                stamp_action_row_scopes_compiled(&mut node.as_mut(), compiled, &mut row.row_scope);
            }
            let phases = if text_changed { sb.phases } else { 0 };
            row.item_edits.push((handle, node, phases));
        }
        for (child_idx, (tpl_child, compiled_child)) in
            tpl_node.children().iter().zip(compiled.children.iter()).enumerate()
        {
            if !try_update_repeater_node_in_place(
                tpl_child,
                compiled_child,
                tree.child(handle, child_idx as u32),
                row,
                ctx,
            ) {
                return false;
            }
        }
        return true;
    }

    let num_state_bindings = compiled.state_bindings.len();
    let num_style_overrides = compiled.style_overrides.len();
    let has_class_expr = compiled.class_expr.is_some();

    if num_state_bindings > 0 || num_style_overrides > 0 || has_class_expr || class_changed {
        if resolved_id.is_empty() {
            return false;
        }
        let mut new_attrs = HashMap::with_capacity(
            num_state_bindings + num_style_overrides + usize::from(has_class_expr),
        );
        let mut binding_phase_list: Vec<(&str, u8)> = Vec::with_capacity(num_state_bindings);
        let mut outer_deps: Vec<String> = Vec::new();
        let mut extra_deps: Vec<String> = Vec::new();
        let skip_scope_update = is_keyed && compiled.outer_bindings_only_read_key_field;

        for sb in &compiled.state_bindings {
            extra_deps.clear();
            let eval_res = eval_compiled_binding_expr(
                &sb.expr,
                &mut row.row_scope,
                hoisted_outer_values,
                ctx.evaluator,
                &mut row.evaluator_has_row_scope,
                if skip_scope_update { None } else { Some(&mut extra_deps) },
            );
            let Ok(val) = eval_res else {
                return false;
            };
            if !skip_scope_update {
                for dep in sb.expr.outer_deps.iter().chain(extra_deps.iter()) {
                    if !outer_deps.contains(dep) {
                        outer_deps.push(dep.clone());
                    }
                }
            }
            binding_phase_list.push((sb.attr_name.as_str(), sb.phases));
            // A null `open` closes rather than keeping the previous value.
            if val != ast_evaluator::EvaluatedValue::Null || sb.attr_name.as_str() == "open" {
                let val_str = match val {
                    ast_evaluator::EvaluatedValue::Null => "false".to_string(),
                    ast_evaluator::EvaluatedValue::Array(_)
                    | ast_evaluator::EvaluatedValue::Object(_) => val.to_state_string(),
                    other => other.coerce_to_string(),
                };
                new_attrs.insert(sb.attr_name.clone(), val_str);
            }
        }

        for so in &compiled.style_overrides {
            extra_deps.clear();
            let Ok(val) = eval_compiled_binding_expr(
                &so.expr,
                &mut row.row_scope,
                hoisted_outer_values,
                ctx.evaluator,
                &mut row.evaluator_has_row_scope,
                if skip_scope_update { None } else { Some(&mut extra_deps) },
            ) else {
                return false;
            };
            if !skip_scope_update {
                for dep in so.expr.outer_deps.iter().chain(extra_deps.iter()) {
                    if !outer_deps.contains(dep) {
                        outer_deps.push(dep.clone());
                    }
                }
            }
            if val != ast_evaluator::EvaluatedValue::Null {
                new_attrs.insert(so.attr_name.clone(), val.coerce_to_string());
            }
        }

        if let Some(ref ce) = compiled.class_expr {
            extra_deps.clear();
            let Ok(val) = eval_compiled_binding_expr(
                ce,
                &mut row.row_scope,
                hoisted_outer_values,
                ctx.evaluator,
                &mut row.evaluator_has_row_scope,
                if skip_scope_update { None } else { Some(&mut extra_deps) },
            ) else {
                return false;
            };
            if !skip_scope_update {
                for dep in ce.outer_deps.iter().chain(extra_deps.iter()) {
                    if !outer_deps.contains(dep) {
                        outer_deps.push(dep.clone());
                    }
                }
            }
            let val_str = match val {
                ast_evaluator::EvaluatedValue::Null => String::new(),
                other => other.coerce_to_string(),
            };
            new_attrs.insert(ATTR_CLASS_EXPR.to_string(), val_str);
        }

        if !outer_deps.is_empty() {
            row.local_scope_updates.push((
                outer_deps,
                resolved_id.clone(),
                Arc::clone(row.row_scope.get_arc()),
            ));
        }

        let (changed, dirty_phases) = {
            let guard = viewport_state.last_evaluated_values.lock_recover();
            let prev_opt = guard.get(&resolved_id);
            let same = match prev_opt {
                Some(prev) => *prev == new_attrs,
                None => new_attrs.is_empty(),
            };
            if same {
                (false, 0)
            } else {
                let mut phases = 0u8;
                for &(attr_key, p) in &binding_phase_list {
                    let cur_v = new_attrs.get(attr_key);
                    let prev_v = prev_opt.and_then(|m| m.get(attr_key));
                    if cur_v != prev_v {
                        phases |= p;
                    }
                }
                (true, phases)
            }
        };

        let changed = changed || class_changed;
        if changed {
            let mut node = crate::upb_node_tree::copy_node_shallow(tpl_node);
            if resolved_id != compiled.raw_id {
                node.as_mut().set_id(resolved_id.as_str());
            }
            if compiled.any_binding_reads_row_scope {
                let mut node_mut = node.as_mut();
                let mut bindings = node_mut.state_bindings_mut();
                for (i, reads_row) in compiled.binding_reads_row_scope.iter().enumerate() {
                    if let Some(mut b) = bindings.get_mut(i) {
                        if b.reads_row_scope() != *reads_row {
                            b.set_reads_row_scope(*reads_row);
                        }
                    }
                }
            }
            if compiled.had_unlinked_styles {
                if node.has_layout_style() {
                    node.clear_layout_style();
                }
                if node.has_hover_style() {
                    node.clear_hover_style();
                }
                if node.has_active_style() {
                    node.clear_active_style();
                }
                if !node.applied_style_overrides().is_empty() {
                    node.applied_style_overrides_mut().clear();
                }
            }
            if needs_action_scope_restamp {
                stamp_action_row_scopes_compiled(&mut node.as_mut(), compiled, &mut row.row_scope);
            } else if compiled.any_action_wants_row_scope
                || compiled.action_had_row_scope.iter().any(|&h| h)
            {
                node.as_mut().actions_mut().copy_from(existing_view.actions());
            }
            let has_class_channel = compiled.has_static_class_channel
                || class_changed
                || state_store.has_class_overrides_for(&resolved_id);
            let tpl = if has_class_channel
                || compiled.has_styled_run_classes
                || !template_archetypes_enabled()
            {
                let existing_tpl =
                    viewport_state.node_template_styles.lock_recover().get(&resolved_id).cloned();
                compiled.template_style.as_ref().cloned().or(existing_tpl).or_else(|| {
                    let built = crate::NodeTemplateStyle::from_node(tpl_node);
                    row.local_template_styles.push((resolved_id.clone(), built.clone()));
                    Some(built)
                })
            } else {
                None
            };
            viewport_state.remerge_node_classes_with_template(
                node.as_mut(),
                state_store,
                tpl.as_ref(),
                if new_attrs.is_empty() { None } else { Some(&new_attrs) },
                None,
                true,
            );
            crate::token_resolver::resolve_node_tokens_in_place(node.as_mut());
            if num_state_bindings > 0 || num_style_overrides > 0 || has_class_expr {
                row.local_eval_updates.push((resolved_id, new_attrs));
            }
            row.item_edits.push((handle, node, dirty_phases));
        } else if needs_action_scope_restamp {
            let mut node = crate::upb_node_tree::copy_node_shallow(existing_view);
            stamp_action_row_scopes_compiled(&mut node.as_mut(), compiled, &mut row.row_scope);
            row.item_edits.push((handle, node, 0));
        }
    } else if needs_action_scope_restamp {
        let mut node = crate::upb_node_tree::copy_node_shallow(existing_view);
        stamp_action_row_scopes_compiled(&mut node.as_mut(), compiled, &mut row.row_scope);
        row.item_edits.push((handle, node, 0));
    }

    for (child_idx, (tpl_child, compiled_child)) in
        tpl_node.children().iter().zip(compiled.children.iter()).enumerate()
    {
        if !try_update_repeater_node_in_place(
            tpl_child,
            compiled_child,
            tree.child(handle, child_idx as u32),
            row,
            ctx,
        ) {
            return false;
        }
    }
    true
}

pub(crate) fn try_update_repeater_item_in_place(
    ctx: &mut RepeaterInPlaceUpdateCtx<'_, '_>,
    item: &ast_evaluator::EvaluatedValue,
    index: usize,
    key: Option<&str>,
    handles: &[NodeHandle],
) -> Option<Vec<(NodeHandle, crate::ProtoUiNode, u8)>> {
    let binding = ctx.binding;
    let compiled_tpl = ctx.compiled_tpl;
    if !compiled_tpl.can_update_all_in_place
        || compiled_tpl.non_fallback_children.len() != handles.len()
    {
        return None;
    }
    let template = binding.template.as_view();
    let mut row = RepeaterRowUpdateState {
        prefix: repeater_instance_prefix(binding, index, key),
        is_keyed: key.is_some(),
        row_scope: LazyRowScope::new(binding, item, index),
        evaluator_has_row_scope: false,
        item_edits: Vec::new(),
        local_eval_updates: Vec::new(),
        local_template_styles: Vec::new(),
        local_scope_updates: Vec::new(),
    };
    for ((child_idx, compiled_child), &child_handle) in
        compiled_tpl.non_fallback_children.iter().zip(handles.iter())
    {
        let tpl_child = template.children().get(*child_idx)?;
        if !try_update_repeater_node_in_place(
            tpl_child,
            compiled_child,
            child_handle,
            &mut row,
            ctx,
        ) {
            return None;
        }
    }
    ctx.last_eval_updates.extend(row.local_eval_updates);
    ctx.template_style_updates.extend(row.local_template_styles);
    ctx.scope_updates.extend(row.local_scope_updates);
    Some(row.item_edits)
}

/// Classifies a repeater update against its snapshot and, for the fast
/// paths, mounts only what is new and records the new snapshot.
///
/// * **Unchanged** -- same hashes (and keys): nothing to do. This is also what makes re-pushing an
///   identical list (SSE, resource refresh) free.
/// * **Append** -- the old list is a prefix of the new one: mount the tail at indices `old_len..`,
///   keep every existing instance.
/// * **Keyed** -- both lists have unique keys: keep each item whose key and hash match (and, if the
///   template reads the index variable, whose index is unchanged), or update kept items in place
///   when only item properties changed; mount the rest; unmount items that disappeared.
/// * **Rebuild** -- everything else, including fallback transitions.
pub(crate) fn plan_repeater_update(
    binding: &crate::RepeaterBinding,
    viewport_state: &AetherHostState,
    state_store: &Arc<StateStore>,
    cache: Option<&crate::LayoutCache>,
    tree: &UpbNodeTree,
    handle: NodeHandle,
    list_delta: Option<&crate::ListDelta>,
    class_changed_ids: &std::collections::HashSet<String>,
    handled_node_ids: &mut std::collections::HashSet<String>,
) -> RepeaterUpdate {
    let Some(old) = viewport_state.repeater_snapshots.lock_recover().get(&binding.node_id).cloned()
    else {
        return RepeaterUpdate::Rebuild;
    };
    let current: Vec<NodeHandle> =
        (0..tree.child_count(handle)).map(|n| tree.child(handle, n)).collect();
    let expected: u64 = if old.item_hashes.is_empty() {
        u64::from(old.fallback_instances)
    } else {
        old.instances_per_item.iter().map(|&n| u64::from(n)).sum()
    };
    let per_item_consistent =
        old.item_hashes.is_empty() || old.instances_per_item.len() == old.item_hashes.len();
    if current.len() as u64 != expected || !per_item_consistent {
        return RepeaterUpdate::Rebuild;
    }

    let compiled_tpl = binding.compiled_template();
    let old_len = old.item_hashes.len();
    if let Some(&crate::ListDelta::Appended { start_index, count }) = list_delta {
        // A windowed repeater takes this path only while the whole list fits
        // its window; otherwise the full diff below mounts the window's prefix.
        let fits_window =
            old.total_items == old_len && count <= binding.window().saturating_sub(old_len);
        let appended = (old_len > 0
            && start_index == old_len
            && count > 0
            && binding.filter.is_none()
            && fits_window)
            .then(|| appended_repeater_items(binding, state_store, old_len, count))
            .flatten();
        if let Some(new_items) = appended {
            let mut evaluator = ast_evaluator::AstEvaluator::new(state_store.clone());
            if let Ok(item_keys) = repeater_append_item_keys(
                binding,
                &old.item_keys,
                old_len,
                &new_items,
                &mut evaluator,
            ) {
                let mut item_hashes = Vec::with_capacity(old_len + new_items.len());
                item_hashes.extend_from_slice(&old.item_hashes);
                item_hashes.extend(new_items.iter().map(hash_item));

                let hoisted_outer_values =
                    compiled_tpl.evaluate_hoisted_outer_values(state_store, &mut evaluator);
                let style_table = crate::token_resolver::GLOBAL_STYLE_TABLE.read().ok();
                let mut batch = MountBatch::default();
                let mut mount_env = NodeMountEnv {
                    viewport_state,
                    state_store,
                    cache,
                    batch: &mut batch,
                    evaluator: &mut evaluator,
                };
                let mount_ctx = CompiledRepeaterMountCtx {
                    binding,
                    compiled_tpl: &compiled_tpl,
                    hoisted_outer_values: &hoisted_outer_values,
                    style_table: style_table.as_deref(),
                };
                let mut specs: Vec<ChildSpec> =
                    current.iter().map(|&h| ChildSpec::Keep(h)).collect();
                let mut instances_per_item = old.instances_per_item.clone();
                for (offset, item) in new_items.into_iter().enumerate() {
                    let index = old_len + offset;
                    let key = item_keys.as_ref().map(|keys| keys[index].as_str());
                    let mounted = mount_repeater_item_with_compiled(
                        &mount_ctx,
                        item,
                        index,
                        key,
                        &mut mount_env,
                    );
                    instances_per_item.push(mounted.len() as u32);
                    specs.extend(mounted.into_iter().map(ChildSpec::Insert));
                }
                drop(style_table);
                batch.repeater_snapshots.push((
                    binding.node_id.clone(),
                    RepeaterSnapshot {
                        total_items: item_hashes.len(),
                        item_hashes,
                        item_keys,
                        instances_per_item,
                        fallback_instances: 0,
                    },
                ));
                batch.flush(viewport_state);
                return RepeaterUpdate::Reconcile { children: specs, item_edits: Vec::new() };
            }
        }
    }

    let mut items = repeater_items(binding, state_store);
    let mut evaluator = ast_evaluator::AstEvaluator::new(state_store.clone());
    let item_hashes: Vec<u64> = items.hashes();
    let item_keys = repeater_item_keys(binding, &items, &mut evaluator);

    if item_hashes == old.item_hashes && item_keys == old.item_keys {
        if items.total() == old.total_items {
            return RepeaterUpdate::Unchanged;
        }
        // Only items past the window changed: keep every instance, but record
        // the new total and report the repeater changed, so a host reading
        // `repeater_pending` sees it.
        let mut snapshot = old.clone();
        snapshot.total_items = items.total();
        viewport_state.repeater_snapshots.lock_recover().insert(binding.node_id.clone(), snapshot);
        return RepeaterUpdate::Reconcile {
            children: current.iter().map(|&h| ChildSpec::Keep(h)).collect(),
            item_edits: Vec::new(),
        };
    }
    if items.is_empty() || old.item_hashes.is_empty() {
        return RepeaterUpdate::Rebuild;
    }

    // Instance handles grouped by the old item that mounted them.
    let mut groups: Vec<&[NodeHandle]> = Vec::with_capacity(old.instances_per_item.len());
    let mut offset = 0usize;
    for &n in &old.instances_per_item {
        groups.push(&current[offset..offset + n as usize]);
        offset += n as usize;
    }

    let keys_compatible = match (&item_keys, &old.item_keys) {
        (None, None) => true,
        (Some(new_keys), Some(old_keys)) => {
            new_keys.len() >= old_len && new_keys[..old_len] == old_keys[..]
        }
        _ => false,
    };
    let mut batch = MountBatch::default();

    if items.len() > old_len && keys_compatible && item_hashes[..old_len] == old.item_hashes[..] {
        items.warm_indices(old_len..items.len());
        let hoisted_outer_values =
            compiled_tpl.evaluate_hoisted_outer_values(state_store, &mut evaluator);
        let style_table = crate::token_resolver::GLOBAL_STYLE_TABLE.read().ok();
        let mut mount_env = NodeMountEnv {
            viewport_state,
            state_store,
            cache,
            batch: &mut batch,
            evaluator: &mut evaluator,
        };
        let mount_ctx = CompiledRepeaterMountCtx {
            binding,
            compiled_tpl: &compiled_tpl,
            hoisted_outer_values: &hoisted_outer_values,
            style_table: style_table.as_deref(),
        };
        let mut specs: Vec<ChildSpec> = current.iter().map(|&h| ChildSpec::Keep(h)).collect();
        let mut instances_per_item = old.instances_per_item.clone();
        for index in old_len..items.len() {
            let key = item_keys.as_ref().map(|keys| keys[index].as_str());
            let item = items.take_or_clone(index);
            let mounted =
                mount_repeater_item_with_compiled(&mount_ctx, item, index, key, &mut mount_env);
            instances_per_item.push(mounted.len() as u32);
            specs.extend(mounted.into_iter().map(ChildSpec::Insert));
        }
        drop(style_table);
        batch.repeater_snapshots.push((
            binding.node_id.clone(),
            RepeaterSnapshot {
                item_hashes,
                item_keys,
                instances_per_item,
                fallback_instances: 0,
                total_items: items.total(),
            },
        ));
        batch.flush(viewport_state);
        return RepeaterUpdate::Reconcile { children: specs, item_edits: Vec::new() };
    }

    // A keyed list matches items by key. An unkeyed one matches them by position: item `i`'s
    // instance is updated in place to the new item `i` (what an unkeyed list means: identity
    // is position), so replacing its items rebinds the existing rows instead of re-mounting
    // them all.
    let positional = item_keys.is_none() && old.item_keys.is_none();
    if !positional && (item_keys.is_none() || old.item_keys.is_none()) {
        return RepeaterUpdate::Rebuild;
    }
    let uses_index = !binding.index_variable_name.is_empty();
    let old_pos: HashMap<&str, usize> =
        old.item_keys.iter().flatten().enumerate().map(|(pos, key)| (key.as_str(), pos)).collect();
    let key_at = |index: usize| item_keys.as_ref().map(|keys| keys[index].as_str());
    // Decide every item before mounting anything, so the unmatched old
    // instances are forgotten before their ids can be re-registered.
    enum ItemPlan {
        KeepUnchanged(usize),
        KeepUpdated(usize, Vec<(NodeHandle, crate::ProtoUiNode, u8)>),
        MountNew,
    }
    let hoisted_outer_values =
        compiled_tpl.evaluate_hoisted_outer_values(state_store, &mut evaluator);
    items.warm_indices((0..items.len()).filter(|&index| {
        let key = key_at(index);
        let pos = match key {
            None => (index < old_len).then_some(index),
            Some(key) => old_pos.get(key).copied().filter(|&pos| !uses_index || pos == index),
        };
        !pos.is_some_and(|p| old.item_hashes[p] == item_hashes[index])
    }));
    let mut item_plans: Vec<ItemPlan> = Vec::with_capacity(items.len());
    let mut matched = vec![false; old_len];
    let mut last_eval_updates: Vec<(String, HashMap<String, String>)> = Vec::new();
    let mut template_style_updates: Vec<(String, crate::NodeTemplateStyle)> = Vec::new();
    let mut scope_updates: Vec<(
        Vec<String>,
        String,
        Arc<HashMap<String, ast_evaluator::EvaluatedValue>>,
    )> = Vec::new();
    {
        let mut update_ctx = RepeaterInPlaceUpdateCtx {
            binding,
            compiled_tpl: &compiled_tpl,
            hoisted_outer_values: &hoisted_outer_values,
            tree,
            viewport_state,
            state_store,
            evaluator: &mut evaluator,
            class_changed_ids,
            last_eval_updates: &mut last_eval_updates,
            template_style_updates: &mut template_style_updates,
            scope_updates: &mut scope_updates,
        };
        for index in 0..items.len() {
            let key = key_at(index);
            let pos = match key {
                None => (index < old_len).then_some(index),
                Some(key) => old_pos.get(key).copied().filter(|&pos| !uses_index || pos == index),
            };
            if let Some(pos) = pos {
                if old.item_hashes[pos] == item_hashes[index] {
                    matched[pos] = true;
                    item_plans.push(ItemPlan::KeepUnchanged(pos));
                    continue;
                }
                if let Some(edits) = try_update_repeater_item_in_place(
                    &mut update_ctx,
                    items.get(index),
                    index,
                    key,
                    groups[pos],
                ) {
                    matched[pos] = true;
                    item_plans.push(ItemPlan::KeepUpdated(pos, edits));
                    continue;
                }
            }
            item_plans.push(ItemPlan::MountNew);
        }
    }
    if matched.iter().any(|&m| !m) {
        let mut dropped: Vec<String> = Vec::new();
        let mut pending: Vec<NodeHandle> = Vec::new();
        let mut saw_empty = false;
        for (pos, &m) in matched.iter().enumerate() {
            if !m {
                for &h in groups[pos] {
                    collect_subtree_ids_into(tree, h, &mut dropped, &mut pending, &mut saw_empty);
                }
            }
        }
        handled_node_ids.extend(dropped.iter().cloned());
        viewport_state.forget_nodes(&dropped);
    }
    if !last_eval_updates.is_empty() {
        let mut guard = viewport_state.last_evaluated_values.lock_recover();
        for (node_id, attrs) in last_eval_updates {
            guard.insert(node_id, attrs);
        }
    }
    if !template_style_updates.is_empty() {
        let mut guard = viewport_state.node_template_styles.lock_recover();
        for (node_id, tpl) in template_style_updates {
            guard.entry(node_id).or_insert(tpl);
        }
    }
    if !scope_updates.is_empty() {
        let mut by_dep: HashMap<
            String,
            HashMap<String, Arc<HashMap<String, ast_evaluator::EvaluatedValue>>>,
        > = HashMap::new();
        for (deps, node_id, new_scope) in scope_updates {
            for dep in deps {
                by_dep.entry(dep).or_default().insert(node_id.clone(), Arc::clone(&new_scope));
            }
        }
        let mut guard = viewport_state.reactive_ast_bindings.lock_recover();
        for (dep, updates_for_dep) in by_dep {
            if let Some(bindings) = guard.get_mut(&dep) {
                for b in bindings.iter_mut() {
                    if let Some(new_scope) = updates_for_dep.get(&b.node_id) {
                        b.local_variables = Some(Arc::clone(new_scope));
                    }
                }
            }
        }
    }

    let has_mount_new = item_plans.iter().any(|p| matches!(p, ItemPlan::MountNew));
    let style_table =
        has_mount_new.then(|| crate::token_resolver::GLOBAL_STYLE_TABLE.read().ok()).flatten();
    let mut specs = Vec::with_capacity(current.len());
    let mut item_edits = Vec::new();
    let mut instances_per_item = Vec::with_capacity(items.len());
    {
        let mut mount_env = NodeMountEnv {
            viewport_state,
            state_store,
            cache,
            batch: &mut batch,
            evaluator: &mut evaluator,
        };
        let mount_ctx = CompiledRepeaterMountCtx {
            binding,
            compiled_tpl: &compiled_tpl,
            hoisted_outer_values: &hoisted_outer_values,
            style_table: style_table.as_deref(),
        };
        for (index, plan) in item_plans.into_iter().enumerate() {
            match plan {
                ItemPlan::KeepUnchanged(pos) => {
                    specs.extend(groups[pos].iter().map(|&h| ChildSpec::Keep(h)));
                    instances_per_item.push(old.instances_per_item[pos]);
                }
                ItemPlan::KeepUpdated(pos, edits) => {
                    let mut updated_ids: Vec<String> = Vec::new();
                    let mut pending: Vec<NodeHandle> = Vec::new();
                    let mut saw_empty = false;
                    for &h in groups[pos] {
                        collect_subtree_ids_into(
                            tree,
                            h,
                            &mut updated_ids,
                            &mut pending,
                            &mut saw_empty,
                        );
                    }
                    handled_node_ids.extend(updated_ids);
                    specs.extend(groups[pos].iter().map(|&h| ChildSpec::Keep(h)));
                    instances_per_item.push(old.instances_per_item[pos]);
                    item_edits.extend(edits);
                }
                ItemPlan::MountNew => {
                    let key = item_keys.as_ref().map(|keys| keys[index].as_str());
                    let item = items.take_or_clone(index);
                    let mounted = mount_repeater_item_with_compiled(
                        &mount_ctx,
                        item,
                        index,
                        key,
                        &mut mount_env,
                    );
                    instances_per_item.push(mounted.len() as u32);
                    specs.extend(mounted.into_iter().map(ChildSpec::Insert));
                }
            }
        }
    }
    drop(style_table);
    batch.repeater_snapshots.push((
        binding.node_id.clone(),
        RepeaterSnapshot {
            item_hashes,
            item_keys,
            instances_per_item,
            fallback_instances: 0,
            total_items: items.total(),
        },
    ));
    batch.flush(viewport_state);
    RepeaterUpdate::Reconcile { children: specs, item_edits }
}

/// The field path a repeater's key expression reads off its item, when the
/// expression is nothing more than that: `item.id` (or `item.meta.id`) as a
/// dotted identifier on the item variable -- the spelling every compiler emits
/// for `key={item.id}`. `None` for anything else, which is evaluated as CEL.
///
/// Mirrors how the evaluator resolves such an identifier (a local named like
/// the whole path shadows it, and the namespace prefixes are stripped first),
/// so the fast path is only taken where both must agree.
pub(crate) fn item_field_key_path(
    binding: &crate::RepeaterBinding,
    key_expr: ProtoExprView<'_>,
) -> Option<Vec<String>> {
    let item_var = binding.item_variable_name.as_str();
    if item_var.is_empty() || matches!(item_var, "state" | "input" | "Aether" | "js") {
        return None;
    }
    let ExprKindOneof::IdentExpr(id) = key_expr.expr_kind() else {
        return None;
    };
    let name = id.name().to_str().ok()?;
    let rest = name.strip_prefix(item_var)?.strip_prefix('.')?;
    if rest.is_empty()
        || rest.split('.').any(str::is_empty)
        || binding.outer_scope.contains_key(name)
        || binding.index_variable_name == name
    {
        return None;
    }
    Some(rest.split('.').map(str::to_string).collect())
}

/// The value at `path` under `item`, when every step is an object field.
pub(crate) fn item_field<'v>(
    item: &'v ast_evaluator::EvaluatedValue,
    path: &[String],
) -> Option<&'v ast_evaluator::EvaluatedValue> {
    path.iter().try_fold(item, |cur, part| match cur {
        ast_evaluator::EvaluatedValue::Object(fields) => fields.get(part.as_str()),
        _ => None,
    })
}

/// The key of `item` at `index`: read straight off the item when the key
/// expression is a plain field path (see [`item_field_key_path`]), else
/// evaluated as CEL under the item's scope. `None` when it evaluates to null
/// or fails.
pub(crate) fn repeater_item_key(
    binding: &crate::RepeaterBinding,
    key_expr: ProtoExprView<'_>,
    field_path: Option<&[String]>,
    item: &ast_evaluator::EvaluatedValue,
    index: usize,
    evaluator: &mut ast_evaluator::AstEvaluator,
) -> Option<String> {
    if let Some(value) = field_path.and_then(|path| item_field(item, path)) {
        return match value {
            ast_evaluator::EvaluatedValue::Null => None,
            other => Some(other.coerce_to_string()),
        };
    }
    let mut scope = (*binding.outer_scope).clone();
    if !binding.item_variable_name.is_empty() {
        scope.insert(binding.item_variable_name.clone(), item.clone());
    }
    if !binding.index_variable_name.is_empty() {
        scope.insert(
            binding.index_variable_name.clone(),
            ast_evaluator::EvaluatedValue::Number(index as f64),
        );
    }
    evaluator.set_local_variables_from(&scope);
    match evaluator.evaluate_view(key_expr) {
        Ok(ast_evaluator::EvaluatedValue::Null) | Err(_) => None,
        Ok(value) => Some(value.coerce_to_string()),
    }
}

/// Evaluates `RepeaterInfo.key` ONLY for newly appended items `new_slice` starting at `old_len`.
/// Returns `Err(())` if keys are incompatible with incremental append (e.g. missing/duplicate key).
pub(crate) fn repeater_append_item_keys(
    binding: &crate::RepeaterBinding,
    old_item_keys: &Option<Vec<String>>,
    old_len: usize,
    new_slice: &[ast_evaluator::EvaluatedValue],
    evaluator: &mut ast_evaluator::AstEvaluator,
) -> Result<Option<Vec<String>>, ()> {
    let template = binding.template.as_view();
    if !template.has_repeater() || !template.repeater().has_key() {
        return if old_item_keys.is_none() { Ok(None) } else { Err(()) };
    }
    let Some(old_keys) = old_item_keys else {
        return Err(());
    };
    if old_keys.len() != old_len {
        return Err(());
    }
    let key_expr = template.repeater().key();
    let compiled_tpl = binding.compiled_template();
    let field_path = compiled_tpl.key_field_path.as_deref();
    let mut new_keys = Vec::with_capacity(new_slice.len());
    let old_set: std::collections::HashSet<&str> = old_keys.iter().map(String::as_str).collect();
    let mut new_set = std::collections::HashSet::with_capacity(new_slice.len());
    for (offset, item) in new_slice.iter().enumerate() {
        let key =
            repeater_item_key(binding, key_expr, field_path, item, old_len + offset, evaluator)
                .ok_or(())?;
        if key.is_empty() || old_set.contains(key.as_str()) || !new_set.insert(key.clone()) {
            return Err(());
        }
        new_keys.push(key);
    }
    let mut keys = Vec::with_capacity(old_len + new_keys.len());
    keys.extend_from_slice(old_keys);
    keys.extend(new_keys);
    Ok(Some(keys))
}

/// Stable 64-bit hash of an item: FNV-1a over a canonical encoding, so two
/// decodes of the same JSON always agree. An object's entries are hashed one
/// by one and combined with a commutative sum, which makes the result
/// independent of the map's iteration order without collecting and sorting
/// its keys for every object of every item.
pub(crate) fn hash_item(item: &ast_evaluator::EvaluatedValue) -> u64 {
    let mut hash = ITEM_HASH_OFFSET;
    item_hash_walk(&mut hash, item);
    hash
}

pub(crate) const ITEM_HASH_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;

pub(crate) fn item_hash_feed(hash: &mut u64, bytes: &[u8]) {
    for &b in bytes {
        *hash ^= u64::from(b);
        *hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
}

/// One object entry's contribution to [`hash_item`] (summed over the entries).
pub(crate) fn item_hash_entry(key: &str, value: &ast_evaluator::EvaluatedValue) -> u64 {
    let mut entry = ITEM_HASH_OFFSET;
    item_hash_feed(&mut entry, &(key.len() as u64).to_le_bytes());
    item_hash_feed(&mut entry, key.as_bytes());
    item_hash_walk(&mut entry, value);
    entry
}

pub(crate) fn item_hash_walk(hash: &mut u64, value: &ast_evaluator::EvaluatedValue) {
    use ast_evaluator::EvaluatedValue as V;
    let feed = item_hash_feed;
    match value {
        V::Null => feed(hash, b"n"),
        V::Boolean(b) => feed(hash, if *b { b"t" } else { b"f" }),
        V::Number(n) => {
            feed(hash, b"d");
            feed(hash, &n.to_bits().to_le_bytes());
        }
        V::String(s) => {
            feed(hash, b"s");
            feed(hash, &(s.len() as u64).to_le_bytes());
            feed(hash, s.as_bytes());
        }
        V::Array(items) => {
            feed(hash, b"[");
            feed(hash, &(items.len() as u64).to_le_bytes());
            for item in items {
                item_hash_walk(hash, item);
            }
        }
        V::Object(map) => {
            feed(hash, b"{");
            feed(hash, &(map.len() as u64).to_le_bytes());
            let entries =
                map.iter().fold(0u64, |sum, (k, v)| sum.wrapping_add(item_hash_entry(k, v)));
            feed(hash, &entries.to_le_bytes());
        }
    }
}

/// `hash_item(&entity_repeater_item(record))`, computed off the record's fields without
/// materializing them into an object (`EntityRecord::typed_field_map`); a wire-backed record's
/// message is decoded once and cached on the record.
pub(crate) fn hash_entity_item(record: &crate::entity_arena::EntityRecord) -> u64 {
    let mut len = 0u64;
    let mut entries = 0u64;
    let base = match record.lazy_props.as_ref() {
        Some(lazy) => Some(lazy.typed_map()),
        None => record.wire_map(),
    };
    if let Some(base) = base {
        for (k, v) in base {
            if !record.fields.contains_key(k) {
                len += 1;
                entries = entries.wrapping_add(item_hash_entry(k, v));
            }
        }
    }
    for (k, s) in &record.fields {
        len += 1;
        let entry = match record.typed_fields.get(k) {
            Some(v) => item_hash_entry(k, v),
            None => item_hash_entry(k, &ast_evaluator::decode_state_value(s.clone())),
        };
        entries = entries.wrapping_add(entry);
    }
    let mut hash = ITEM_HASH_OFFSET;
    item_hash_feed(&mut hash, b"{");
    item_hash_feed(&mut hash, &len.to_le_bytes());
    item_hash_feed(&mut hash, &entries.to_le_bytes());
    hash
}

/// Field `name` of `entity_repeater_item(record)`, without materializing the others.
pub(crate) fn entity_item_field(
    record: &crate::entity_arena::EntityRecord,
    name: &str,
) -> Option<ast_evaluator::EvaluatedValue> {
    if let Some(s) = record.fields.get(name) {
        return Some(
            record
                .typed_fields
                .get(name)
                .cloned()
                .unwrap_or_else(|| ast_evaluator::decode_state_value(s.clone())),
        );
    }
    match record.lazy_props.as_ref() {
        Some(lazy) => lazy.typed_map().get(name).cloned(),
        None => record.field_value(name),
    }
}

/// Each item's key when the repeater declares `RepeaterInfo.key` and it
/// yields a non-empty, unique string for every item; otherwise `None`, and the
/// repeater keeps index-based instance ids.
pub(crate) fn repeater_item_keys(
    binding: &crate::RepeaterBinding,
    items: &RepeaterItems,
    evaluator: &mut ast_evaluator::AstEvaluator,
) -> Option<Vec<String>> {
    let template = binding.template.as_view();
    if !template.has_repeater() || !template.repeater().has_key() || items.is_empty() {
        return None;
    }
    let key_expr = template.repeater().key();
    let compiled_tpl = binding.compiled_template();
    let field_path = compiled_tpl.key_field_path.as_deref();
    // An entity set's items keyed by one of their fields: read the field off each record
    // rather than materializing every item.
    let entity_fields: Option<Vec<Option<ast_evaluator::EvaluatedValue>>> =
        match (field_path, &items.backing) {
            (Some([field]), RepeaterItemsBacking::Entities(entities)) => {
                let arena = items.arena.lock().read_recover();
                Some(
                    items
                        .kept
                        .iter()
                        .map(|&i| {
                            arena
                                .get_entity(&entities[i].id)
                                .and_then(|record| entity_item_field(record, field))
                        })
                        .collect(),
                )
            }
            _ => None,
        };
    let mut keys = Vec::with_capacity(items.len());
    let mut seen = std::collections::HashSet::with_capacity(items.len());
    for index in 0..items.len() {
        let key = match entity_fields.as_ref().and_then(|fields| fields[index].as_ref()) {
            Some(ast_evaluator::EvaluatedValue::Null) => None,
            Some(value) => Some(value.coerce_to_string()),
            None => {
                repeater_item_key(binding, key_expr, field_path, items.get(index), index, evaluator)
            }
        }?;
        if key.is_empty() || !seen.insert(key.clone()) {
            aether_warn!(
                "[Repeater] '{}' has a missing or duplicate key at item {}; using index ids",
                binding.node_id,
                index
            );
            return None;
        }
        keys.push(key);
    }
    Some(keys)
}

/// The repeater item an `EntitySet` member renders as: its record fields as
/// typed values (`EntityRecord::typed_field_map`).
pub(crate) fn entity_repeater_item(
    record: &crate::entity_arena::EntityRecord,
) -> ast_evaluator::EvaluatedValue {
    ast_evaluator::EvaluatedValue::Object(record.typed_field_map())
}

/// The `count` items appended at `start` to the list a repeater iterates, when
/// its current length is exactly `start + count` (so the pending
/// `ListDelta::Appended` still describes it) and within the policy ceiling.
/// Reads the typed list under the items key, or the tail of the `EntitySet`
/// of that id (set ADDs always append at the tail); `None` when the delta no
/// longer matches or a tail entity is missing, so the caller falls back to a
/// full diff.
pub(crate) fn appended_repeater_items(
    binding: &crate::RepeaterBinding,
    state_store: &StateStore,
    start: usize,
    count: usize,
) -> Option<Vec<ast_evaluator::EvaluatedValue>> {
    let total = start + count;
    if total > crate::constants::SECURITY_MAX_REPEATER_ITEMS {
        return None;
    }
    let items_key = state_store.expression_read_key(&binding.items_state_key)?;
    let items_key: &str = &items_key;
    if let Some(eval_arc) = state_store.get_evaluated_state(items_key) {
        return match eval_arc.as_ref() {
            ast_evaluator::EvaluatedValue::Array(items) if items.len() == total => {
                Some(items[start..].to_vec())
            }
            _ => None,
        };
    }
    let arena = state_store.entity_arena().read_recover();
    let set_key = items_key.strip_prefix("entity_sets.").unwrap_or(items_key);
    let set = arena.get_set(set_key)?;
    if set.item_ids.len() != total {
        return None;
    }
    set.item_ids[start..].iter().map(|id| arena.get_entity(id).map(entity_repeater_item)).collect()
}

/// The items a repeater iterates right now, borrowed rather than cloned: the
/// list stored under its items key (shared with the store through its `Arc`)
/// or the members of the `EntitySet` of that id, plus the positions in it that
/// pass the filter. A write that changes one item of a long list is
/// classified against every item, so copying the whole list just to hash and
/// key it -- and then throwing almost all of it away -- was pure overhead.
pub(crate) struct RepeaterItems {
    pub(crate) backing: RepeaterItemsBacking,
    pub(crate) kept: Vec<usize>,
    /// How many items pass the filter, including the ones past the window.
    pub(crate) total: usize,
    /// The arena an `Entities` backing reads its items from: the store's
    /// (`StateStore::entity_arena`), held because items are read after the
    /// store's borrow ends.
    pub(crate) arena: crate::entity_arena::ArenaHandle,
}

pub(crate) enum RepeaterItemsBacking {
    Shared(Arc<ast_evaluator::EvaluatedValue>),
    Owned(Vec<ast_evaluator::EvaluatedValue>),
    /// The members of an `EntitySet`, hashed off their records and materialized
    /// (`entity_repeater_item`) only when an item is read: a list update classifies every item
    /// by hash and key but mounts or rebinds only the ones that changed.
    Entities(Vec<EntityItem>),
}

pub(crate) struct EntityItem {
    pub(crate) id: String,
    pub(crate) hash: u64,
    pub(crate) value: std::cell::OnceCell<ast_evaluator::EvaluatedValue>,
}

impl RepeaterItems {
    pub(crate) fn empty() -> Self {
        RepeaterItems {
            backing: RepeaterItemsBacking::Owned(Vec::new()),
            kept: Vec::new(),
            total: 0,
            arena: crate::entity_arena::ArenaHandle::Host,
        }
    }

    /// The backing list of a `Shared` or `Owned` backing (an `Entities` one is read per item).
    pub(crate) fn all(&self) -> &[ast_evaluator::EvaluatedValue] {
        match &self.backing {
            RepeaterItemsBacking::Shared(list) => match list.as_ref() {
                ast_evaluator::EvaluatedValue::Array(items) => items,
                _ => &[],
            },
            RepeaterItemsBacking::Owned(items) => items,
            RepeaterItemsBacking::Entities(_) => &[],
        }
    }

    /// Each item's [`hash_item`].
    pub(crate) fn hashes(&self) -> Vec<u64> {
        match &self.backing {
            RepeaterItemsBacking::Entities(entities) => {
                self.kept.iter().map(|&i| entities[i].hash).collect()
            }
            _ => self.iter().map(hash_item).collect(),
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.kept.len()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.kept.is_empty()
    }

    /// The number of items that pass the filter, mounted or not.
    pub(crate) fn total(&self) -> usize {
        self.total
    }

    /// Item `index` of the filtered list. Panics when out of range, like
    /// slice indexing.
    pub(crate) fn get(&self, index: usize) -> &ast_evaluator::EvaluatedValue {
        match &self.backing {
            RepeaterItemsBacking::Entities(entities) => {
                let entity = &entities[self.kept[index]];
                entity.value.get_or_init(|| {
                    self.arena
                        .lock()
                        .read_recover()
                        .get_entity(&entity.id)
                        .map(entity_repeater_item)
                        .unwrap_or(ast_evaluator::EvaluatedValue::Null)
                })
            }
            _ => &self.all()[self.kept[index]],
        }
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &ast_evaluator::EvaluatedValue> + '_ {
        (0..self.kept.len()).map(move |i| self.get(i))
    }

    /// Materializes all kept entity items under a single arena read lock.
    pub(crate) fn warm_all_entities(&self) {
        self.warm_indices(0..self.kept.len());
    }

    /// Materializes the specified kept entity indices under a single arena read
    /// lock.
    pub(crate) fn warm_indices(&self, indices: impl Iterator<Item = usize>) {
        if let RepeaterItemsBacking::Entities(entities) = &self.backing {
            let mut to_warm = Vec::new();
            for index in indices {
                if let Some(&raw_idx) = self.kept.get(index) {
                    if entities[raw_idx].value.get().is_none() {
                        to_warm.push(raw_idx);
                    }
                }
            }
            if to_warm.is_empty() {
                return;
            }
            let arena = self.arena.lock().read_recover();
            for raw_idx in to_warm {
                let entity = &entities[raw_idx];
                if entity.value.get().is_none() {
                    let val = arena
                        .get_entity(&entity.id)
                        .map(entity_repeater_item)
                        .unwrap_or(ast_evaluator::EvaluatedValue::Null);
                    let _ = entity.value.set(val);
                }
            }
        }
    }

    /// Moves item `index` out of an `Entities` or `Owned` backing without cloning, or clones it
    /// from a `Shared` backing.
    pub(crate) fn take_or_clone(&mut self, index: usize) -> ast_evaluator::EvaluatedValue {
        let raw_idx = self.kept[index];
        match &mut self.backing {
            RepeaterItemsBacking::Entities(entities) => {
                let entity = &mut entities[raw_idx];
                if let Some(val) = entity.value.take() {
                    val
                } else {
                    self.arena
                        .lock()
                        .read_recover()
                        .get_entity(&entity.id)
                        .map(entity_repeater_item)
                        .unwrap_or(ast_evaluator::EvaluatedValue::Null)
                }
            }
            RepeaterItemsBacking::Shared(list) => match list.as_ref() {
                ast_evaluator::EvaluatedValue::Array(items) => items[raw_idx].clone(),
                _ => ast_evaluator::EvaluatedValue::Null,
            },
            RepeaterItemsBacking::Owned(items) => {
                std::mem::replace(&mut items[raw_idx], ast_evaluator::EvaluatedValue::Null)
            }
        }
    }
}

/// The items a repeater iterates right now: the typed `EvaluatedValue::Array`
/// stored under its items key (or the `EntitySet` in the store's entity arena),
/// narrowed by its filter, capped by the filter's `max_results` and always by
/// the policy ceiling. A missing key or a value that is not a list yields no items.
pub(crate) fn repeater_items(
    binding: &crate::RepeaterBinding,
    state_store: &StateStore,
) -> RepeaterItems {
    repeater_items_within(binding, state_store, binding.window())
}

pub(crate) fn resolve_outer_scope_items<'v>(
    scope: &'v HashMap<String, ast_evaluator::EvaluatedValue>,
    key: &str,
) -> Option<&'v ast_evaluator::EvaluatedValue> {
    if scope.is_empty() {
        return None;
    }
    if let Some(v) = scope.get(key) {
        return Some(v);
    }
    let mut parts = key.split('.');
    let root = parts.next()?;
    let mut cur = scope.get(root)?;
    for part in parts {
        match cur {
            ast_evaluator::EvaluatedValue::Object(fields) => {
                cur = fields.get(part)?;
            }
            _ => return None,
        }
    }
    Some(cur)
}

/// [`repeater_items`] with the first `window` filtered items kept rather than
/// the binding's own window (`usize::MAX`: every one).
pub(crate) fn repeater_items_within(
    binding: &crate::RepeaterBinding,
    state_store: &StateStore,
    window: usize,
) -> RepeaterItems {
    // An untrusted route's `storage.` / `session.` list is its sandboxed copy.
    let Some(items_key) = state_store.expression_read_key(&binding.items_state_key) else {
        return RepeaterItems::empty();
    };
    let items_key: &str = &items_key;
    let backing = if let Some(val) =
        resolve_outer_scope_items(&binding.outer_scope, &binding.items_state_key)
    {
        match val {
            ast_evaluator::EvaluatedValue::Array(items) => {
                RepeaterItemsBacking::Owned(items.clone())
            }
            _ => return RepeaterItems::empty(),
        }
    } else if let Some(eval_arc) = state_store.get_evaluated_state(items_key) {
        match eval_arc.as_ref() {
            ast_evaluator::EvaluatedValue::Array(_) => RepeaterItemsBacking::Shared(eval_arc),
            ast_evaluator::EvaluatedValue::Null => return RepeaterItems::empty(),
            ast_evaluator::EvaluatedValue::String(s) if s.is_empty() => {
                return RepeaterItems::empty()
            }
            other => {
                aether_warn!(
                    "[Repeater] '{}' expects a list under '{}', found {}",
                    binding.node_id,
                    binding.items_state_key,
                    other.coerce_to_string()
                );
                return RepeaterItems::empty();
            }
        }
    } else if binding.filter.is_none() {
        let cap = crate::constants::SECURITY_MAX_REPEATER_ITEMS;
        let take_limit = window.min(cap);
        let (items, raw_total) = {
            let arena = state_store.entity_arena().read_recover();
            let set_key = items_key.strip_prefix("entity_sets.").unwrap_or(items_key);
            let Some(set) = arena.get_set(set_key) else {
                return RepeaterItems::empty();
            };
            let mut items = Vec::with_capacity(take_limit.min(set.item_ids.len()));
            let mut raw_total = 0usize;
            for id in &set.item_ids {
                if items.len() < take_limit {
                    if let Some(rec) = arena.get_entity(id) {
                        items.push(EntityItem {
                            id: id.clone(),
                            hash: hash_entity_item(rec),
                            value: std::cell::OnceCell::new(),
                        });
                        raw_total += 1;
                    }
                } else if arena.has_entity(id) {
                    raw_total += 1;
                }
            }
            (items, raw_total)
        };
        let total = if raw_total > cap {
            aether_warn!(
                "[Repeater] '{}' truncated from {} to {} items",
                binding.node_id,
                raw_total,
                cap
            );
            cap
        } else {
            raw_total
        };
        let kept = (0..items.len()).collect();
        return RepeaterItems {
            arena: state_store.entity_arena_handle(),
            backing: RepeaterItemsBacking::Entities(items),
            kept,
            total,
        };
    } else {
        let arena_items = {
            let arena = state_store.entity_arena().read_recover();
            let set_key = items_key.strip_prefix("entity_sets.").unwrap_or(items_key);
            arena.get_set(set_key).map(|set| {
                set.item_ids
                    .iter()
                    .filter_map(|id| arena.get_entity(id).map(entity_repeater_item))
                    .collect::<Vec<_>>()
            })
        };
        let Some(items) = arena_items else {
            return RepeaterItems::empty();
        };
        RepeaterItemsBacking::Owned(items)
    };
    let mut items = RepeaterItems {
        backing,
        kept: Vec::new(),
        total: 0,
        arena: state_store.entity_arena_handle(),
    };

    let query = binding
        .filter
        .as_ref()
        .filter(|f| !f.query_state_key.is_empty())
        .and_then(|f| state_store.expression_read_key(&f.query_state_key))
        .and_then(|key| state_store.get_state(key.into_owned()))
        .map(|q| q.trim().to_lowercase())
        .unwrap_or_default();
    let kept: Vec<usize> = items
        .all()
        .iter()
        .enumerate()
        .filter(|(_, item)| binding.filter.as_ref().is_none_or(|f| f.matches(item, &query)))
        .map(|(i, _)| i)
        .collect();
    items.kept = kept;

    let author_cap = binding.filter.as_ref().map_or(0, |f| f.max_results);
    if author_cap > 0 {
        items.kept.truncate(author_cap);
    }
    // The list is data from the wire; a hostile length must not turn into
    // an unbounded expansion.
    if items.kept.len() > crate::constants::SECURITY_MAX_REPEATER_ITEMS {
        aether_warn!(
            "[Repeater] '{}' truncated from {} to {} items",
            binding.node_id,
            items.kept.len(),
            crate::constants::SECURITY_MAX_REPEATER_ITEMS
        );
        items.kept.truncate(crate::constants::SECURITY_MAX_REPEATER_ITEMS);
    }
    items.total = items.kept.len();
    // Only the window's prefix is mounted (and hashed and keyed); the host
    // widens it as it scrolls (`AetherHostState::materialize_repeater`).
    items.kept.truncate(window);
    items
}

/// The position in `binding`'s filtered list, mounted or not, of the item
/// whose instances `rest` names. `rest` is what follows `<each-id>:` in the id
/// of any node of such an instance (see [`repeater_instance_prefix`]): the
/// item's `<index>` or, when the repeater is `keyed`, `k<key>`, then
/// optionally `:<template id>`. The keyed form evaluates the key of each item
/// in turn, which costs far less than mounting them. `None` when no item
/// matches.
pub(crate) fn repeater_item_position(
    binding: &crate::RepeaterBinding,
    state_store: &Arc<StateStore>,
    keyed: bool,
    rest: &str,
) -> Option<usize> {
    if !keyed {
        let digits = rest.split(':').next()?;
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        return digits.parse().ok();
    }
    let named = rest.strip_prefix('k')?;
    let template = binding.template.as_view();
    if !template.has_repeater() || !template.repeater().has_key() {
        return None;
    }
    let key_expr = template.repeater().key();
    let field_path = item_field_key_path(binding, key_expr);
    let items = repeater_items_within(binding, state_store, usize::MAX);
    let mut evaluator = ast_evaluator::AstEvaluator::new(state_store.clone());
    let position = items.iter().enumerate().position(|(index, item)| {
        repeater_item_key(binding, key_expr, field_path.as_deref(), item, index, &mut evaluator)
            .is_some_and(|key| {
                named
                    .strip_prefix(key.as_str())
                    .is_some_and(|tail| tail.is_empty() || tail.starts_with(':'))
            })
    });
    position
}
