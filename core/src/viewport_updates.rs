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

use super::*;

fn collect_proto_node_ids(
    node: layout_rust_proto::UINodeView<'_>,
    out: &mut std::collections::HashSet<String>,
) {
    if let Ok(id) = node.id().to_str() {
        if !id.is_empty() {
            out.insert(id.to_string());
        }
    }
    for child in node.children() {
        collect_proto_node_ids(child, out);
    }
}

fn collect_inserted_proto_ids(
    specs: &[crate::upb_node_tree::ChildSpec],
    out: &mut std::collections::HashSet<String>,
) {
    for spec in specs {
        if let crate::upb_node_tree::ChildSpec::Insert(node) = spec {
            collect_proto_node_ids(node.as_view(), out);
        }
    }
}

impl AetherHostState {
    /// Applies a batch of state writes to the rendered tree.
    ///
    /// Writes `updates` into the state store, re-evaluates only the bindings
    /// that read a written key, rebuilds only the repeaters whose items were
    /// written, and publishes a tree derived copy-on-write from the current
    /// one: the affected nodes are shallow-copied and re-merged, rebuilt runs
    /// are appended, and every other node -- and every handle -- is untouched.
    /// The published tree keeps its generation; the returned delta names
    /// exactly the handles a renderer has to invalidate.
    pub fn apply_data_update_outcome(
        &self,
        updates: HashMap<String, String>,
    ) -> Result<DataUpdateOutcome, AetherError> {
        let state_store = self.require_state_store()?;
        let mut keys = Vec::with_capacity(updates.len());
        for (k, v) in updates {
            state_store.set_state(k.clone(), v);
            keys.push(k);
        }
        self.apply_changed_keys_outcome(keys)
    }

    /// Applies `updates` and returns only the changed node handles (`TreeDelta::changed_handles`),
    /// skipping `PropertyPatch` construction when no `LayoutChangeListener` is attached.
    pub fn apply_data_update_handles(
        &self,
        updates: HashMap<String, String>,
    ) -> Result<Vec<i64>, AetherError> {
        let state_store = self.require_state_store()?;
        let mut keys = Vec::with_capacity(updates.len());
        for (k, v) in updates {
            state_store.set_state(k.clone(), v);
            keys.push(k);
        }
        self.reconcile_changed_keys(keys, false).map(|outcome| outcome.delta.changed_handles)
    }

    /// Writes a `f64` state value directly as `EvaluatedValue::Number` and reconciles `key`,
    /// returning the changed node handles without allocating `PropertyPatch`es.
    pub fn apply_state_float_handles(
        &self,
        key: String,
        value: f64,
    ) -> Result<Vec<i64>, AetherError> {
        let state_store = self.require_state_store()?;
        state_store.set_evaluated_state(key.clone(), ast_evaluator::EvaluatedValue::Number(value));
        self.reconcile_changed_keys(vec![key], false).map(|outcome| outcome.delta.changed_handles)
    }

    /// Writes a `bool` state value directly as `EvaluatedValue::Boolean` and reconciles `key`,
    /// returning the changed node handles without allocating `PropertyPatch`es.
    pub fn apply_state_boolean_handles(
        &self,
        key: String,
        value: bool,
    ) -> Result<Vec<i64>, AetherError> {
        let state_store = self.require_state_store()?;
        state_store.set_evaluated_state(key.clone(), ast_evaluator::EvaluatedValue::Boolean(value));
        self.reconcile_changed_keys(vec![key], false).map(|outcome| outcome.delta.changed_handles)
    }

    /// Writes a `String` state value and reconciles `key`, returning the changed node handles
    /// without allocating `PropertyPatch`es.
    pub fn apply_state_string_handles(
        &self,
        key: String,
        value: String,
    ) -> Result<Vec<i64>, AetherError> {
        let state_store = self.require_state_store()?;
        state_store.set_state(key.clone(), value);
        self.reconcile_changed_keys(vec![key], false).map(|outcome| outcome.delta.changed_handles)
    }

    /// Appends `chunk` onto `key` in place and reconciles `key` when it changed, returning the
    /// changed node handles without transferring the full string across FFI.
    pub fn append_state_string_handles(
        &self,
        key: String,
        chunk: String,
    ) -> Result<Vec<i64>, AetherError> {
        if chunk.is_empty() {
            return Ok(Vec::new());
        }
        let state_store = self.require_state_store()?;
        if !state_store.append_state_string_changed(key.clone(), chunk) {
            return Ok(Vec::new());
        }
        self.reconcile_changed_keys(vec![key], false).map(|outcome| outcome.delta.changed_handles)
    }

    pub(crate) fn require_state_store(&self) -> Result<std::sync::Arc<StateStore>, AetherError> {
        let state_store_opt = {
            let slot = self.state_store.lock_recover();
            slot.clone()
        };
        state_store_opt.ok_or_else(|| AetherError::DatabaseError {
            details: "State store not initialized in ViewportState".to_string(),
        })
    }

    /// Reconciles the rendered tree with state keys that already changed in
    /// the store, without writing anything: re-evaluates only the bindings
    /// that read one of `keys`, rebuilds only the repeaters whose items or
    /// query key is one of them, and publishes the result exactly as
    /// [`Self::apply_data_update_outcome`] does. This is what a host calls with
    /// the keys it polled from the store (`poll_state_changes`), so a change's
    /// value never has to round-trip through the host.
    pub fn apply_changed_keys_outcome(
        &self,
        keys: Vec<String>,
    ) -> Result<DataUpdateOutcome, AetherError> {
        self.reconcile_changed_keys(keys, true)
    }

    /// Shared body of [`Self::apply_changed_keys_outcome`] and
    /// [`Self::apply_changed_key_fast`]. When `return_patches` is false the
    /// patches are moved into the change listener instead of cloned, and the
    /// returned outcome carries an empty patch list.
    pub(crate) fn reconcile_changed_keys(
        &self,
        mut keys: Vec<String>,
        return_patches: bool,
    ) -> Result<DataUpdateOutcome, AetherError> {
        self.ensure_archetype_maps_materialized();
        let state_store = self.require_state_store()?;
        let dirty_derived = state_store.take_dirty_derived_keys();
        if !dirty_derived.is_empty() {
            keys.extend(dirty_derived);
        }
        let has_listener = self.change_listener.lock_recover().is_some();
        let build_patches = return_patches || has_listener;
        let changed_keys: Vec<String> = if keys.len() <= 1 {
            keys
        } else {
            let mut seen_keys = std::collections::HashSet::with_capacity(keys.len());
            keys.into_iter().filter(|k| seen_keys.insert(k.clone())).collect()
        };
        // On an untrusted route a binding authored against `storage.x` reads
        // `sandbox.storage.x` (`StateStore::expression_read_key`) and is
        // registered under the authored key, so a change to the sandboxed key
        // wakes it under that name too -- the web's slot lookup strips
        // `sandbox.` the same way (`applyStateDelta` in `plugins/state.ts`).
        let changed_keys = {
            let mut keys = if state_store.is_route_trusted() {
                changed_keys
            } else {
                let mut keys = changed_keys;
                let aliases: Vec<String> = keys
                    .iter()
                    .filter_map(|k| {
                        let bare =
                            k.strip_prefix(aether_common::constants::SECURITY_SANDBOX_PREFIX)?;
                        (bare.starts_with("storage.") || bare.starts_with("session."))
                            .then(|| bare.to_string())
                    })
                    .filter(|bare| !keys.contains(bare))
                    .collect();
                keys.extend(aliases);
                keys
            };
            let entity_set_aliases: Vec<String> = {
                let arena = state_store.entity_arena().read_recover();
                keys.iter()
                    .filter_map(|k| {
                        if let Some(bare) = k.strip_prefix("entity_sets.") {
                            Some(bare.to_string())
                        } else if arena.get_set(k).is_some() {
                            Some(format!("entity_sets.{k}"))
                        } else {
                            None
                        }
                    })
                    .filter(|alias| !keys.contains(alias))
                    .collect()
            };
            keys.extend(entity_set_aliases);
            keys
        };

        let mut patches = Vec::new();
        // Each re-evaluated node with the union of the phases of the bindings that changed on it
        // (`ReactiveBinding::phases`); `0` for a node whose only change is its class list.
        let mut affected_node_ids: HashMap<String, u8> = HashMap::new();
        // The attributes whose evaluated value changed on each node, with their new values: what
        // `try_rebind_changed_attrs_in_place` writes instead of re-merging every attribute.
        let mut changed_attrs: HashMap<String, Vec<(String, String)>> = HashMap::new();

        let class_changed_ids: std::collections::HashSet<String> = changed_keys
            .iter()
            .filter_map(|key| key.strip_prefix("class."))
            .filter_map(|rest| {
                let dot_idx = rest.rfind('.')?;
                let node_id = &rest[..dot_idx];
                let cls_name = &rest[dot_idx + 1..];
                (!node_id.is_empty() && !cls_name.is_empty()).then(|| node_id.to_string())
            })
            .collect();

        // Collect repeaters whose items key or query key changed first so in-place row updates
        // run before `evaluate_bindings_and_classes` and see un-overwritten `last_evaluated_values`.
        let repeaters_to_rebuild: Vec<RepeaterBinding> = {
            let reactive_repeater_bindings = self.reactive_repeater_bindings.lock_recover();
            let mut list: Vec<RepeaterBinding> = Vec::new();
            let mut seen = std::collections::HashSet::new();
            for bindings in
                changed_keys.iter().filter_map(|path| reactive_repeater_bindings.get(path))
            {
                for b in bindings {
                    if seen.insert(b.node_id.as_str()) {
                        list.push(b.clone());
                    }
                }
            }
            list
        };
        let list_deltas = state_store.take_all_list_deltas();

        let evaluate_bindings_and_classes =
            |skip_node_ids: &std::collections::HashSet<String>,
             patches: &mut Vec<PropertyPatch>,
             affected_node_ids: &mut HashMap<String, u8>,
             changed_attrs: &mut HashMap<String, Vec<(String, String)>>| {
                let mut dynamic_resubscriptions: Vec<(ReactiveBinding, Vec<String>)> = Vec::new();
                {
                    let reactive_ast_bindings = self.reactive_ast_bindings.lock_recover();

                    let mut affected_bindings: Vec<&ReactiveBinding> = Vec::new();
                    if changed_keys.len() == 1 {
                        if let Some(path) = changed_keys.first() {
                            if let Some(bindings) = reactive_ast_bindings.get(path) {
                                for b in bindings {
                                    if !skip_node_ids.contains(&b.node_id) {
                                        affected_bindings.push(b);
                                    }
                                }
                            }
                        }
                    } else {
                        let mut seen = std::collections::HashSet::new();
                        for path in &changed_keys {
                            if let Some(bindings) = reactive_ast_bindings.get(path) {
                                for b in bindings {
                                    if !skip_node_ids.contains(&b.node_id)
                                        && seen
                                            .insert((b.node_id.as_str(), b.attribute_name.as_str()))
                                    {
                                        affected_bindings.push(b);
                                    }
                                }
                            }
                        }
                    }

                    if !affected_bindings.is_empty() {
                        let mut evaluator = ast_evaluator::AstEvaluator::new(state_store.clone());
                        let mut last_vals = self.last_evaluated_values.lock_recover();

                        for binding in affected_bindings {
                            evaluator.set_shared_local_variables(binding.local_variables.clone());
                            let eval_res = if let Some(ref ident) = binding.ident_name {
                                evaluator.resolve_identifier_name(ident)
                            } else {
                                let expr_view = binding.expression_ast.as_view();
                                let res = evaluator.evaluate_view(expr_view);
                                if upb_parser::expr_contains_state_value(expr_view) {
                                    let mut desired_keys = Vec::new();
                                    upb_parser::extract_dependencies(expr_view, &mut desired_keys);
                                    if let Some(ref locals) = binding.local_variables {
                                        desired_keys.retain(|dep| {
                                            let root = dep.split('.').next().unwrap_or(dep);
                                            !locals.contains_key(root)
                                        });
                                    }
                                    for read_key in evaluator.last_read_keys() {
                                        if !desired_keys.contains(read_key) {
                                            desired_keys.push(read_key.clone());
                                        }
                                    }
                                    dynamic_resubscriptions.push((binding.clone(), desired_keys));
                                }
                                res
                            };
                            let new_val_str = match eval_res {
                                Ok(ast_evaluator::EvaluatedValue::Null) => {
                                    if let Some(ref name) = binding.ident_name {
                                        state_store
                                            .expression_read_key(name)
                                            .and_then(|key| state_store.get_state(key.into_owned()))
                                            .unwrap_or_default()
                                    } else if let expr_rust_proto::expr::ExprKindOneof::IdentExpr(
                                        ref id,
                                    ) = binding.expression_ast.as_view().expr_kind()
                                    {
                                        let name = id.name().to_str().unwrap_or_default();
                                        state_store
                                            .expression_read_key(name)
                                            .and_then(|key| state_store.get_state(key.into_owned()))
                                            .unwrap_or_default()
                                    } else {
                                        "null".to_string()
                                    }
                                }
                                Ok(val) => match val {
                                    ast_evaluator::EvaluatedValue::Array(_)
                                    | ast_evaluator::EvaluatedValue::Object(_) => {
                                        val.to_state_string()
                                    }
                                    other => other.coerce_to_string(),
                                },
                                Err(e) => {
                                    aether_warn!(
                                        "[AetherHostState] AST evaluation error for node={} attr={}: {}",
                                        binding.node_id,
                                        binding.attribute_name,
                                        e
                                    );
                                    continue;
                                }
                            };

                            let val_changed = last_vals
                                .get(&binding.node_id)
                                .and_then(|attrs| attrs.get(&binding.attribute_name))
                                .map_or(true, |prev| *prev != new_val_str);

                            if val_changed {
                                changed_attrs
                                    .entry(binding.node_id.clone())
                                    .or_default()
                                    .push((binding.attribute_name.clone(), new_val_str.clone()));
                                if build_patches {
                                    last_vals
                                        .entry(binding.node_id.clone())
                                        .or_default()
                                        .insert(binding.attribute_name.clone(), new_val_str.clone());
                                    *affected_node_ids.entry(binding.node_id.clone()).or_default() |=
                                        binding.phases;
                                    // The internal channel is not a property any renderer
                                    // knows. What actually changed on the node is its class
                                    // list, which is how the `class.<id>.<cls>` override path
                                    // below announces the same thing.
                                    let property = if binding.attribute_name == ATTR_CLASS_EXPR
                                        || binding.attribute_name.starts_with(CLASS_BINDING_PREFIX)
                                    {
                                        "class".to_string()
                                    } else {
                                        binding.attribute_name.clone()
                                    };
                                    patches.push(PropertyPatch {
                                        node_id: binding.node_id.clone(),
                                        property,
                                        value: new_val_str,
                                    });
                                } else {
                                    last_vals
                                        .entry(binding.node_id.clone())
                                        .or_default()
                                        .insert(binding.attribute_name.clone(), new_val_str);
                                    *affected_node_ids.entry(binding.node_id.clone()).or_default() |=
                                        binding.phases;
                                }
                            }
                        }
                    }
                }

                if !dynamic_resubscriptions.is_empty() {
                    let mut reactive_ast_bindings = self.reactive_ast_bindings.lock_recover();
                    let mut node_reactive_keys = self.node_reactive_keys.lock_recover();
                    for (binding, desired_keys) in dynamic_resubscriptions {
                        let same_binding = |b: &ReactiveBinding| {
                            b.node_id == binding.node_id && b.attribute_name == binding.attribute_name
                        };
                        // The binding lock was released while evaluating. A node
                        // unmounted in between has no reverse-index entry any more;
                        // re-adding its binding would leak it and patch a dead node.
                        let Some(node_keys) = node_reactive_keys.get_mut(&binding.node_id) else {
                            continue;
                        };
                        node_keys.retain(|key| {
                            if desired_keys.contains(key) {
                                return true;
                            }
                            let Some(bucket) = reactive_ast_bindings.get_mut(key) else {
                                return false;
                            };
                            bucket.retain(|b| !same_binding(b));
                            let node_still_bound =
                                bucket.iter().any(|b| b.node_id == binding.node_id);
                            if bucket.is_empty() {
                                reactive_ast_bindings.remove(key);
                            }
                            node_still_bound
                        });
                        for key in desired_keys {
                            let bucket = reactive_ast_bindings.entry(key.clone()).or_default();
                            if !bucket.iter().any(|b| same_binding(b)) {
                                bucket.push(binding.clone());
                            }
                            if !node_keys.contains(&key) {
                                node_keys.push(key);
                            }
                        }
                    }
                }

                for key in &changed_keys {
                    if let Some(rest) = key.strip_prefix("class.") {
                        if let Some(dot_idx) = rest.rfind('.') {
                            let node_id = &rest[..dot_idx];
                            let cls_name = &rest[dot_idx + 1..];
                            if !node_id.is_empty()
                                && !cls_name.is_empty()
                                && !skip_node_ids.contains(node_id)
                            {
                                affected_node_ids.entry(node_id.to_string()).or_default();
                                // A class toggle reselects the node's style: the full re-merge path.
                                changed_attrs
                                    .entry(node_id.to_string())
                                    .or_default()
                                    .push(("class".to_string(), String::new()));
                                if build_patches
                                    && !patches.iter().any(|p: &PropertyPatch| {
                                        p.node_id == node_id
                                            && (p.property == "class" || p.property == "className")
                                    })
                                {
                                    patches.push(PropertyPatch {
                                        node_id: node_id.to_string(),
                                        property: "class".to_string(),
                                        value: "remerged".to_string(),
                                    });
                                }
                            }
                        }
                    }
                }
            };

        let mut delta = crate::upb_node_tree::TreeDelta::default();
        let build_node_edits =
            |tree: &crate::upb_node_tree::UpbNodeTree,
             patches: &mut Vec<PropertyPatch>,
             affected_node_ids: &mut HashMap<String, u8>,
             changed_attrs: &mut HashMap<String, Vec<(String, String)>>,
             run_eval: bool| {
                use crate::upb_node_tree::{copy_node_shallow, TreeEdit, INVALID_NODE_HANDLE};
                let mut edits =
                    Vec::with_capacity(repeaters_to_rebuild.len() + affected_node_ids.len());
                let mut pending_replacements: HashMap<i64, layout_rust_proto::UINode> =
                    HashMap::with_capacity(affected_node_ids.len());
                // The re-evaluated nodes' binding phases, by handle. An `auto`-direction ancestor
                // re-resolved below is not among them: it is a plain replace.
                let mut rebind_phases: HashMap<i64, u8> =
                    HashMap::with_capacity(affected_node_ids.len());
                let mut auto_ancestors_to_check: Vec<i64> = Vec::new();
                let mut handled_node_ids: std::collections::HashSet<String> =
                    std::collections::HashSet::new();
                let cache = if repeaters_to_rebuild.is_empty() {
                    None
                } else {
                    self.layout_cache.lock_recover().clone()
                };
                // Run repeater updates first so in-place item updates see un-overwritten
                // `last_evaluated_values` and updated `class.*` overrides, and skip those
                // nodes during the outer binding evaluation pass below.
                for binding in &repeaters_to_rebuild {
                    let handle = tree.find_by_id(&binding.node_id);
                    if handle == INVALID_NODE_HANDLE {
                        continue;
                    }
                    match crate::upb_parser::plan_repeater_update(
                        binding,
                        self,
                        &state_store,
                        cache.as_deref(),
                        tree,
                        handle,
                        list_deltas.get(&binding.items_state_key).or_else(|| {
                            binding
                                .items_state_key
                                .strip_prefix("entity_sets.")
                                .and_then(|k| list_deltas.get(k))
                        }),
                        &class_changed_ids,
                        &mut handled_node_ids,
                    ) {
                        crate::upb_parser::RepeaterUpdate::Unchanged => continue,
                        crate::upb_parser::RepeaterUpdate::Reconcile { children, item_edits } => {
                            collect_inserted_proto_ids(&children, &mut handled_node_ids);
                            let children_unchanged = children.len()
                                == tree.child_count(handle) as usize
                                && children.iter().enumerate().all(|(i, spec)| {
                                    matches!(
                                        spec,
                                        crate::upb_node_tree::ChildSpec::Keep(h)
                                            if *h == tree.child(handle, i as u32)
                                    )
                                });
                            if !children_unchanged || item_edits.is_empty() {
                                edits.push(TreeEdit::ReconcileChildren { handle, children });
                            }
                            for (item_handle, item_node, item_phases) in item_edits {
                                pending_replacements.insert(item_handle, item_node);
                                rebind_phases.insert(item_handle, item_phases);
                                let mut cur = tree.parent(item_handle);
                                while cur != INVALID_NODE_HANDLE {
                                    if let Some(anc_view) = tree.node(cur) {
                                        if is_node_auto_dir_view(anc_view)
                                            && !auto_ancestors_to_check.contains(&cur)
                                        {
                                            auto_ancestors_to_check.push(cur);
                                        }
                                    }
                                    cur = tree.parent(cur);
                                }
                            }
                            continue;
                        }
                        crate::upb_parser::RepeaterUpdate::Rebuild => {}
                    }
                    // The previous instances re-register under the same ids,
                    // so their registrations go first or they would pile up.
                    let previous: Vec<String> = (0..tree.child_count(handle))
                        .flat_map(|n| crate::upb_parser::subtree_ids(tree, tree.child(handle, n)))
                        .collect();
                    handled_node_ids.extend(previous.iter().cloned());
                    self.forget_nodes(&previous);
                    let children = crate::upb_parser::expand_repeater(
                        binding,
                        self,
                        &state_store,
                        cache.as_deref(),
                    );
                    for node in &children {
                        collect_proto_node_ids(node.as_view(), &mut handled_node_ids);
                    }
                    edits.push(TreeEdit::ReplaceChildren { handle, children });
                }

                if run_eval {
                    evaluate_bindings_and_classes(
                        &handled_node_ids,
                        patches,
                        affected_node_ids,
                        changed_attrs,
                    );
                }

                for (node_id, &phases) in affected_node_ids.iter() {
                    let handle = tree.find_by_id(node_id);
                    if let Some(view) = tree.node(handle) {
                        let mut node = copy_node_shallow(view);
                        let outcome = match changed_attrs.get(node_id) {
                            Some(attrs) => self.try_rebind_changed_attrs_in_place(
                                node.as_mut(),
                                node_id,
                                attrs,
                                &state_store,
                            ),
                            None => InPlaceRebind::Declined,
                        };
                        match outcome {
                            InPlaceRebind::Applied => {}
                            InPlaceRebind::Declined => {
                                self.remerge_node_classes(node.as_mut(), &state_store, None);
                            }
                            InPlaceRebind::DeclinedAfterWrite => {
                                node = copy_node_shallow(view);
                                self.remerge_node_classes(node.as_mut(), &state_store, None);
                            }
                        }
                        pending_replacements.insert(handle, node);
                        *rebind_phases.entry(handle).or_insert(0) |= phases;
                        let mut cur = tree.parent(handle);
                        while cur != INVALID_NODE_HANDLE {
                            if let Some(anc_view) = tree.node(cur) {
                                if is_node_auto_dir_view(anc_view)
                                    && !auto_ancestors_to_check.contains(&cur)
                                {
                                    auto_ancestors_to_check.push(cur);
                                }
                            }
                            cur = tree.parent(cur);
                        }
                    }
                }
                for anc_handle in auto_ancestors_to_check {
                    if !pending_replacements.contains_key(&anc_handle) {
                        if let Some(anc_view) = tree.node(anc_handle) {
                            let mut anc_node = copy_node_shallow(anc_view);
                            crate::token_resolver::set_core_layout_direction(
                                &mut anc_node.as_mut(),
                                layout_rust_proto::LayoutDirection::Auto,
                            );
                            pending_replacements.insert(anc_handle, anc_node);
                        }
                    }
                }
                let handles_to_resolve: Vec<i64> = pending_replacements
                    .iter()
                    .filter_map(|(&h, n)| {
                        crate::token_resolver::resolved_style(n.as_view())
                            .get()
                            .is_some_and(|ls| {
                                ls.layout_direction() == layout_rust_proto::LayoutDirection::Auto
                            })
                            .then_some(h)
                    })
                    .collect();
                for h in handles_to_resolve {
                    let resolved =
                        match first_strong_direction_in_tree_handle(tree, h, &pending_replacements)
                            .unwrap_or(aether_common::locale_direction::Direction::Ltr)
                        {
                            aether_common::locale_direction::Direction::Ltr => {
                                layout_rust_proto::LayoutDirection::Ltr
                            }
                            aether_common::locale_direction::Direction::Rtl => {
                                layout_rust_proto::LayoutDirection::Rtl
                            }
                        };
                    if let Some(node) = pending_replacements.get_mut(&h) {
                        crate::token_resolver::set_core_layout_direction(
                            &mut node.as_mut(),
                            resolved,
                        );
                        let mut lit = layout_rust_proto::LiteralValue::new();
                        lit.set_string_value("auto");
                        node.component_props_mut().insert("dir", lit);
                    }
                }
                for (handle, node) in pending_replacements {
                    edits.push(match rebind_phases.get(&handle) {
                        Some(&binding_phases) => {
                            TreeEdit::RebindNode { handle, node, binding_phases }
                        }
                        None => TreeEdit::ReplaceNode { handle, node },
                    });
                }
                edits
            };

        if repeaters_to_rebuild.is_empty() {
            let empty_skip = std::collections::HashSet::new();
            evaluate_bindings_and_classes(
                &empty_skip,
                &mut patches,
                &mut affected_node_ids,
                &mut changed_attrs,
            );
            if !affected_node_ids.is_empty() {
                delta = self.publish_edits(|tree| {
                    build_node_edits(
                        tree,
                        &mut patches,
                        &mut affected_node_ids,
                        &mut changed_attrs,
                        false,
                    )
                });
            }
        } else {
            delta = self.publish_edits(|tree| {
                build_node_edits(
                    tree,
                    &mut patches,
                    &mut affected_node_ids,
                    &mut changed_attrs,
                    true,
                )
            });
        }

        if !affected_node_ids.is_empty() || !repeaters_to_rebuild.is_empty() {
            if build_patches {
                if let Some(tree) = self.render_tree.load().as_ref() {
                    for &handle in &delta.changed_handles {
                        if let Some(view) = tree.node(handle) {
                            if let Ok(id) = view.id().to_str() {
                                if !id.is_empty() && !patches.iter().any(|p| p.node_id == id) {
                                    patches.push(PropertyPatch {
                                        node_id: id.to_string(),
                                        property: "children".to_string(),
                                        value: "rebuilt".to_string(),
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
        let mut notify_listener = build_patches && !patches.is_empty();

        let pending_tree_patches = state_store.take_pending_tree_patches();
        if !pending_tree_patches.is_empty() {
            let mut deltas = Vec::with_capacity(pending_tree_patches.len() + 1);
            if !delta.changed_handles.is_empty() {
                deltas.push(delta);
            }
            for patch_batch in &pending_tree_patches {
                match crate::upb_parser::apply_tree_patches_proto(patch_batch, self, &state_store) {
                    Ok(patch_delta) => {
                        if build_patches {
                            if let Some(tree) = self.render_tree.load().as_ref() {
                                for &handle in &patch_delta.changed_handles {
                                    if let Some(view) = tree.node(handle) {
                                        if let Ok(id) = view.id().to_str() {
                                            if !id.is_empty()
                                                && !patches.iter().any(|p| p.node_id == id)
                                            {
                                                patches.push(PropertyPatch {
                                                    node_id: id.to_string(),
                                                    property: "children".to_string(),
                                                    value: "rebuilt".to_string(),
                                                });
                                            }
                                        }
                                    }
                                }
                            }
                            notify_listener = true;
                        }
                        deltas.push(patch_delta);
                    }
                    Err(e) => {
                        aether_warn!("Failed to apply pending TreePatches: {}", e);
                    }
                }
            }
            delta = crate::upb_parser::merge_tree_deltas(deltas, self);
        }

        if notify_listener {
            let listener = self.change_listener.lock_recover().clone();
            if let Some(listener) = listener {
                if return_patches {
                    listener.on_layout_changed(patches.clone());
                } else {
                    listener.on_layout_changed(std::mem::take(&mut patches));
                }
            }
        }

        if !return_patches {
            patches.clear();
        }
        Ok(DataUpdateOutcome { patches, delta })
    }

    /// Reconciles the rendered tree with a single state key that already changed
    /// in the store and returns the changed node handles, exactly like
    /// [`Self::apply_changed_keys_handles`] (the iOS drain path's C ABI entry
    /// point). Pending list deltas are always drained. Returns `None` when no
    /// state store is attached, so the caller can tell "nothing changed" from
    /// "not handled".
    pub fn apply_changed_key_fast(&self, key: &str) -> Option<Vec<i64>> {
        self.apply_changed_keys_fast(vec![key.to_string()])
    }

    /// [`Self::apply_changed_key_fast`] for several keys reconciled in one pass (the C ABI's
    /// batched entry point). Same contract: `None` only when no state store is attached; a
    /// reconcile error reports no handles, so the host never re-runs the reconcile.
    pub fn apply_changed_keys_fast(&self, keys: Vec<String>) -> Option<Vec<i64>> {
        if self.state_store.lock_recover().is_none() {
            return None;
        }
        Some(
            self.reconcile_changed_keys(keys, false)
                .map(|outcome| outcome.delta.changed_handles)
                .unwrap_or_default(),
        )
    }

    /// Derives a tree from the published one with the edits `build` produces
    /// against it, publishes the result, and reports what changed.
    ///
    /// The derivation shares every arena with the current tree and keeps its
    /// generation, so readers -- including ones mid-frame on another thread
    /// holding the previous `Arc` -- see either the old or the new consistent
    /// snapshot and no handle they hold stops resolving unless it was edited
    /// away. Updaters are serialized by `tree_edit_lock`; readers never wait.
    pub fn publish_edits(
        &self,
        build: impl FnOnce(&crate::upb_node_tree::UpbNodeTree) -> Vec<crate::upb_node_tree::TreeEdit>,
    ) -> crate::upb_node_tree::TreeDelta {
        let _serialized = self.tree_edit_lock.lock_recover();
        let Some(tree) = self.render_tree.load_full() else {
            return crate::upb_node_tree::TreeDelta::default();
        };
        let edits = build(&tree);
        if edits.is_empty() {
            return crate::upb_node_tree::TreeDelta {
                revision: tree.revision(),
                ..Default::default()
            };
        }
        let (next, delta) = tree.with_edits(edits);
        let next = std::sync::Arc::new(next);
        // Before publishing, so a solve still on `tree` stops matching the cache.
        self.flex_solve_cache.invalidate_edits(&tree, &next, &delta.changed_handles);
        self.record_dirty_phases(&next, &delta);
        let previous = self.render_tree.swap(Some(next));
        // The last reference to the previous tree usually frees the arenas the edit released.
        deferred_drop::defer_drop((previous, tree));
        delta
    }

    /// Revision of the published tree (0 for a freshly loaded one, +1 per
    /// applied edit batch), or 0 when nothing is published.
    pub fn tree_revision(&self) -> u64 {
        self.render_tree.load().as_ref().map(|tree| tree.revision()).unwrap_or(0)
    }

    /// Whether the published tree has accumulated enough dead weight from
    /// edits that a host should schedule [`AetherHostState::compact_tree`].
    pub fn tree_needs_compaction(&self) -> bool {
        self.render_tree.load().as_ref().is_some_and(|tree| tree.needs_compaction())
    }

    /// Rebuilds the published tree into a single fresh arena under a **new
    /// generation**, releasing every overlay and tombstone. Every handle the
    /// host holds becomes stale, exactly as on a layout load, so hosts call
    /// this at idle or at a navigation boundary -- never from the update path.
    /// Returns whether a compaction was published.
    pub fn compact_tree(&self) -> bool {
        let _serialized = self.tree_edit_lock.lock_recover();
        let Some(tree) = self.render_tree.load_full() else { return false };
        if !tree.is_patched() {
            return false;
        }
        let compacted = self.with_inherited_root(tree.compacted());
        self.render_tree.store(Some(std::sync::Arc::new(compacted)));
        true
    }

    /// Replaces the published tree wholesale (a layout swap) or unpublishes it.
    /// Serialized with edit batches so a concurrent [`publish_edits`] cannot
    /// republish a derivation of the tree being swapped out.
    ///
    /// [`publish_edits`]: AetherHostState::publish_edits
    pub(crate) fn swap_tree(&self, tree: Option<crate::upb_node_tree::UpbNodeTree>) {
        let _serialized = self.tree_edit_lock.lock_recover();
        let tree = tree.map(|t| self.with_inherited_root(t));
        self.render_tree.store(tree.map(std::sync::Arc::new));
    }

    /// `tree` with this viewport's inherited root text context
    /// ([`AetherHostState::inherit_text_from`]) applied; `tree` itself when there is none.
    pub(crate) fn with_inherited_root(
        &self,
        tree: crate::upb_node_tree::UpbNodeTree,
    ) -> crate::upb_node_tree::UpbNodeTree {
        match self.root_text_context.lock_recover().clone() {
            Some(context) => tree.with_root_text_context(Some(context)).0,
            None => tree,
        }
    }

    /// Drops every per-node registration -- template styles, reactive and
    /// repeater bindings, last evaluated values -- for the nodes in `ids`.
    /// Called before a node is unmounted or remounted so a remount registers
    /// from a clean slate and an unmount leaves nothing dangling.
    pub(crate) fn forget_nodes(&self, ids: &[String]) {
        if ids.is_empty() {
            return;
        }
        self.ensure_archetype_maps_materialized();
        let id_set: std::collections::HashSet<&str> = ids.iter().map(String::as_str).collect();
        // Everything removed is moved here and freed on the `AetherDrop` thread: for a removed
        // list, freeing its items' registrations is most of the cost.
        let mut dead_styles = Vec::new();
        let mut dead_keys: Vec<(String, Vec<String>)> = Vec::new();
        let mut dead_bindings: Vec<ReactiveBinding> = Vec::new();
        let mut dead_repeaters: Vec<RepeaterBinding> = Vec::new();
        let mut dead_vals = Vec::new();
        let mut dead_snapshots = Vec::new();
        {
            let mut styles = self.node_template_styles.lock_recover();
            dead_styles.extend(id_set.iter().filter_map(|id| styles.remove_entry(*id)));
        }
        let mut affected_ast_keys = std::collections::HashSet::new();
        {
            let mut rev = self.node_reactive_keys.lock_recover();
            for id in &id_set {
                if let Some((id, keys)) = rev.remove_entry(*id) {
                    affected_ast_keys.extend(keys.iter().cloned());
                    dead_keys.push((id, keys));
                }
            }
        }
        if !affected_ast_keys.is_empty() {
            let mut bindings = self.reactive_ast_bindings.lock_recover();
            for key in &affected_ast_keys {
                let is_empty = if let Some(targets) = bindings.get_mut(key) {
                    dead_bindings
                        .extend(targets.extract_if(.., |t| id_set.contains(t.node_id.as_str())));
                    targets.is_empty()
                } else {
                    false
                };
                if is_empty {
                    bindings.remove(key);
                }
            }
        }
        let mut affected_rep_keys = std::collections::HashSet::new();
        {
            let mut rev = self.node_repeater_keys.lock_recover();
            for id in &id_set {
                if let Some((id, keys)) = rev.remove_entry(*id) {
                    affected_rep_keys.extend(keys.iter().cloned());
                    dead_keys.push((id, keys));
                }
            }
        }
        if !affected_rep_keys.is_empty() {
            let mut bindings = self.reactive_repeater_bindings.lock_recover();
            for key in &affected_rep_keys {
                let is_empty = if let Some(targets) = bindings.get_mut(key) {
                    dead_repeaters
                        .extend(targets.extract_if(.., |t| id_set.contains(t.node_id.as_str())));
                    targets.is_empty()
                } else {
                    false
                };
                if is_empty {
                    bindings.remove(key);
                }
            }
        }
        {
            let mut last_vals = self.last_evaluated_values.lock_recover();
            dead_vals.extend(id_set.iter().filter_map(|id| last_vals.remove_entry(*id)));
        }
        {
            let mut snapshots = self.repeater_snapshots.lock_recover();
            dead_snapshots.extend(id_set.iter().filter_map(|id| snapshots.remove_entry(*id)));
        }
        deferred_drop::defer_drop((
            dead_styles,
            dead_keys,
            dead_bindings,
            dead_repeaters,
            dead_vals,
            dead_snapshots,
        ));
    }

    /// Drops every per-node registration; the counterpart of a whole-tree
    /// mount.
    pub(crate) fn forget_all_nodes(&self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            *self.pending_archetype.lock_recover() = None;
        }
        self.node_template_styles.lock_recover().clear();
        self.reactive_ast_bindings.lock_recover().clear();
        self.reactive_repeater_bindings.lock_recover().clear();
        self.node_reactive_keys.lock_recover().clear();
        self.node_repeater_keys.lock_recover().clear();
        self.last_evaluated_values.lock_recover().clear();
        self.repeater_snapshots.lock_recover().clear();
    }
}

/// Result of [`AetherHostState::try_rebind_changed_attrs_in_place`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InPlaceRebind {
    /// The changed attributes were written; the node is complete.
    Applied,
    /// Declined before writing anything: re-merge the same copy.
    Declined,
    /// Declined after writing part of the copy: re-merge a fresh copy.
    DeclinedAfterWrite,
}

impl AetherHostState {
    /// Rebinds `node` -- a [`crate::upb_node_tree::copy_node_shallow`] of the current node, which
    /// already carries every attribute and override from the previous pass -- by writing only
    /// `changed` (the attributes whose evaluated value changed, with their new values), instead of
    /// [`Self::remerge_node_classes`] re-applying every attribute and override from scratch.
    ///
    /// Applies under the conditions of the re-merge's own in-place path, where writing a field
    /// over its previous value is what the re-merge would compute: no captured class template, no
    /// class channel or class override, no `StyleSwitch`, and every changed override a set value
    /// already owned by the node's own style that `try_apply_style_override_in_place` can write.
    /// Anything else declines to the full re-merge.
    pub(crate) fn try_rebind_changed_attrs_in_place(
        &self,
        mut node: layout_rust_proto::UINodeMut<'_>,
        node_id: &str,
        changed: &[(String, String)],
        state_store: &StateStore,
    ) -> InPlaceRebind {
        use protobuf::AsMut as _;
        let is_class_channel = |k: &str| {
            k == "class"
                || k == "className"
                || k == "classSelectors"
                || k == ATTR_CLASS_EXPR
                || k.starts_with(CLASS_BINDING_PREFIX)
        };
        if changed.is_empty()
            || changed.iter().any(|(k, _)| is_class_channel(k))
            || node.has_style_switch()
            || state_store.has_class_overrides_for(node_id)
        {
            return InPlaceRebind::Declined;
        }
        if self
            .node_template_styles
            .lock_recover()
            .get(node_id)
            .is_some_and(|t| t.captured_from_template)
        {
            return InPlaceRebind::Declined;
        }
        // The re-merge would capture a class template for a node with a class channel among its
        // other bindings.
        if self
            .last_evaluated_values
            .lock_recover()
            .get(node_id)
            .is_some_and(|attrs| attrs.keys().any(|k| is_class_channel(k)))
        {
            return InPlaceRebind::Declined;
        }

        let mut overrides: Vec<(layout_rust_proto::StyleField, &str)> = Vec::new();
        let mut plain: HashMap<String, String> = HashMap::new();
        for (attr, value) in changed {
            if attr.starts_with(ATTR_STYLE_OVERRIDE_PREFIX) {
                // An unset override restores the set's value, which only the re-merge knows.
                if aether_style_kv::is_unset_override_value(value) {
                    return InPlaceRebind::Declined;
                }
                let Some(field) = node
                    .style_overrides()
                    .iter()
                    .map(|o| o.field())
                    .find(|&f| style_override_attr_str(f) == attr.as_str())
                else {
                    return InPlaceRebind::Declined;
                };
                if let Some(slot) = overrides.iter_mut().find(|(f, _)| *f == field) {
                    slot.1 = value.as_str();
                } else {
                    overrides.push((field, value.as_str()));
                }
            } else {
                plain.insert(attr.clone(), value.clone());
            }
        }
        if !overrides.is_empty() {
            let covers_all_node_overrides = node.style() != 0
                && overrides.len() == node.style_overrides().len()
                && node
                    .applied_style_overrides()
                    .iter()
                    .all(|a| overrides.iter().any(|(f, _)| *f == a));
            if covers_all_node_overrides
                && Self::style_overrides_match_shared_set(node.style(), &overrides)
            {
                if node.has_layout_style() || !node.applied_style_overrides().is_empty() {
                    node.clear_layout_style();
                    node.applied_style_overrides_mut().clear();
                }
            } else if !node.has_layout_style() {
                if !covers_all_node_overrides || !node.applied_style_overrides().is_empty() {
                    return InPlaceRebind::Declined;
                }
                let Some(mut style) = crate::token_resolver::GLOBAL_STYLE_TABLE
                    .read()
                    .ok()
                    .and_then(|t| t.materialize_owned(node.style(), 0))
                else {
                    return InPlaceRebind::Declined;
                };
                for &(field, value) in &overrides {
                    if aether_style_kv::try_apply_style_override_in_place(
                        style.as_mut(),
                        field,
                        value,
                    ) != Some(true)
                    {
                        return InPlaceRebind::Declined;
                    }
                }
                node.set_layout_style(style);
                let fields: Vec<layout_rust_proto::StyleField> = node
                    .style_overrides()
                    .iter()
                    .map(|o| o.field())
                    .filter(|&field| overrides.iter().any(|(f, _)| *f == field))
                    .collect();
                for field in fields {
                    if !node.applied_style_overrides().iter().any(|f| f == field) {
                        node.applied_style_overrides_mut().push(field);
                    }
                }
            } else {
                if !covers_all_node_overrides
                    && Self::style_overrides_match_shared_set(node.style(), &overrides)
                {
                    return InPlaceRebind::Declined;
                }
                // The node's own style must already own each field: over a linked set, the field is
                // in `applied_style_overrides`; a node without a set owns its whole style, and the
                // re-merge's in-place path only trusts that for a single override.
                let owned = if node.style() == 0 {
                    node.style_overrides().len() == 1
                } else {
                    overrides
                        .iter()
                        .all(|(f, _)| node.applied_style_overrides().iter().any(|a| a == *f))
                };
                if !owned {
                    return InPlaceRebind::Declined;
                }
                let mut wrote = false;
                for &(field, value) in &overrides {
                    if aether_style_kv::try_apply_style_override_in_place(
                        node.layout_style_mut(),
                        field,
                        value,
                    ) != Some(true)
                    {
                        return if wrote {
                            InPlaceRebind::DeclinedAfterWrite
                        } else {
                            InPlaceRebind::Declined
                        };
                    }
                    wrote = true;
                }
            }
        }
        if !plain.is_empty() {
            // Attributes are applied as one map because some read each other (a
            // `conditional_render` honors a `hidden` in the same map): the node's whole evaluated
            // non-override set, as the re-merge applies it.
            let all_plain: HashMap<String, String> = self
                .last_evaluated_values
                .lock_recover()
                .get(node_id)
                .map(|attrs| {
                    attrs
                        .iter()
                        .filter(|(k, _)| !k.starts_with(ATTR_STYLE_OVERRIDE_PREFIX))
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect()
                })
                .unwrap_or_default();
            plain.extend(
                all_plain.into_iter().filter(|(k, _)| !plain.contains_key(k)).collect::<Vec<_>>(),
            );
            apply_attributes_to_proto_node(
                node.as_mut(),
                &plain,
                &HashMap::new(),
                &HashMap::new(),
                false,
            );
        }
        let all_literal = overrides.iter().all(|(_, v)| {
            let b = v.trim().as_bytes();
            b.first().is_some_and(|&c| c == b'#' || c.is_ascii_digit())
                || (b.len() >= 2 && b[0] == b'-' && b[1].is_ascii_digit())
        });
        if !plain.is_empty() || !all_literal {
            crate::token_resolver::resolve_node_tokens_in_place(node);
        }
        InPlaceRebind::Applied
    }
}

impl AetherHostState {
    pub fn remerge_node_classes(
        &self,
        node: layout_rust_proto::UINodeMut<'_>,
        state_store: &StateStore,
        extra_attrs: Option<&HashMap<String, String>>,
    ) {
        self.ensure_archetype_maps_materialized();
        use protobuf::AsView as _;
        let node_id_cow = String::from_utf8_lossy(node.id().as_bytes());
        let node_id: &str = node_id_cow.as_ref();
        let last_eval_guard = self.last_evaluated_values.lock_recover();
        let last_eval_opt = last_eval_guard.get(node_id);
        let mut tpl_guard = self.node_template_styles.lock_recover();

        if tpl_guard.get(node_id).is_none_or(|t| !t.captured_from_template) {
            let is_class_channel = |k: &str| {
                k == "class"
                    || k == "className"
                    || k == "classSelectors"
                    || k == ATTR_CLASS_EXPR
                    || k.starts_with(CLASS_BINDING_PREFIX)
            };
            let has_class_channel = extra_attrs
                .is_some_and(|m| m.keys().any(|k| is_class_channel(k)))
                || last_eval_opt.is_some_and(|m| m.keys().any(|k| is_class_channel(k)));
            if has_class_channel || state_store.has_class_overrides_for(node_id) {
                let tpl = NodeTemplateStyle::from_node(node.as_view());
                tpl_guard.insert(node_id.to_string(), tpl);
            }
        }
        let tpl_opt = tpl_guard.get(node_id).filter(|t| t.captured_from_template);

        self.remerge_node_classes_with_template(
            node,
            state_store,
            tpl_opt,
            last_eval_opt,
            extra_attrs,
            false,
        );
    }

    pub(crate) fn remerge_node_classes_with_template(
        &self,
        mut node: layout_rust_proto::UINodeMut<'_>,
        state_store: &StateStore,
        tpl_opt: Option<&NodeTemplateStyle>,
        evaluated_attrs: Option<&HashMap<String, String>>,
        extra_attrs: Option<&HashMap<String, String>>,
        is_fresh_template_copy: bool,
    ) {
        use protobuf::AsMut as _;

        // `class`, `className` and `classSelectors` are the node's class list,
        // `__ae_class_expr` is a delta over it and `class=NAME` turns NAME on
        // while truthy. All are merged below and none of them is an attribute
        // to set on the node.
        let is_class_channel = |k: &str| {
            k == "class"
                || k == "className"
                || k == "classSelectors"
                || k == ATTR_CLASS_EXPR
                || k.starts_with(CLASS_BINDING_PREFIX)
        };

        let empty_attrs: HashMap<String, String> = HashMap::new();
        let reactive_attrs: std::borrow::Cow<'_, HashMap<String, String>> =
            match (evaluated_attrs, extra_attrs) {
                (None, None) => std::borrow::Cow::Borrowed(&empty_attrs),
                (Some(attrs), None) | (None, Some(attrs))
                    if !attrs.keys().any(|k| is_class_channel(k)) =>
                {
                    std::borrow::Cow::Borrowed(attrs)
                }
                _ => {
                    let mut map = HashMap::new();
                    if let Some(attrs) = evaluated_attrs {
                        for (attr, val) in attrs {
                            if !is_class_channel(attr) {
                                map.insert(attr.clone(), val.clone());
                            }
                        }
                    }
                    if let Some(extra) = extra_attrs {
                        for (k, v) in extra {
                            if !is_class_channel(k) {
                                map.insert(k.clone(), v.clone());
                            }
                        }
                    }
                    std::borrow::Cow::Owned(map)
                }
            };

        if tpl_opt.is_none() && !is_fresh_template_copy && !node.has_style_switch() {
            let has_non_style_override_attrs =
                reactive_attrs.keys().any(|k| !k.starts_with(ATTR_STYLE_OVERRIDE_PREFIX));
            if node.style_overrides().is_empty() {
                if has_non_style_override_attrs {
                    apply_attributes_to_proto_node(
                        node.as_mut(),
                        &reactive_attrs,
                        &HashMap::new(),
                        &HashMap::new(),
                        false,
                    );
                    crate::token_resolver::resolve_node_tokens_in_place(node);
                }
                return;
            }
            if node.has_layout_style() {
                let mut values: Vec<(layout_rust_proto::StyleField, &str)> =
                    Vec::with_capacity(node.style_overrides().len());
                for o in node.style_overrides().iter() {
                    if let Some(val) = reactive_attrs.get(style_override_attr_str(o.field())) {
                        if !aether_style_kv::is_unset_override_value(val) {
                            if !values.iter().any(|(f, _)| *f == o.field()) {
                                values.push((o.field(), val.as_str()));
                            } else if let Some(slot) =
                                values.iter_mut().find(|(f, _)| *f == o.field())
                            {
                                slot.1 = val.as_str();
                            }
                        }
                    }
                }
                let same_applied = !values.is_empty()
                    && ((node.style() == 0 && values.len() == 1)
                        || (node.style() != 0
                            && node.applied_style_overrides().len() == values.len()
                            && values.iter().enumerate().all(|(i, (f, _))| {
                                node.applied_style_overrides().get(i) == Some(*f)
                            })
                            && !Self::style_overrides_match_shared_set(node.style(), &values)));
                if same_applied {
                    let mut all_in_place = true;
                    let mut all_literal = true;
                    for &(field, value) in &values {
                        if aether_style_kv::try_apply_style_override_in_place(
                            node.layout_style_mut(),
                            field,
                            value,
                        ) != Some(true)
                        {
                            all_in_place = false;
                            break;
                        }
                        let b = value.trim().as_bytes();
                        let is_lit = b.first().is_some_and(|&c| c == b'#' || c.is_ascii_digit())
                            || (b.len() >= 2 && b[0] == b'-' && b[1].is_ascii_digit());
                        if !is_lit {
                            all_literal = false;
                        }
                    }
                    if all_in_place {
                        if has_non_style_override_attrs {
                            apply_attributes_to_proto_node(
                                node.as_mut(),
                                &reactive_attrs,
                                &HashMap::new(),
                                &HashMap::new(),
                                false,
                            );
                        }
                        if !all_literal || has_non_style_override_attrs {
                            crate::token_resolver::resolve_node_tokens_in_place(node);
                        }
                        return;
                    }
                }
            }
        }

        if let Some(tpl) = tpl_opt {
            let node_id = node.id().to_str().unwrap_or_default().to_string();
            let bound_class_str = extra_attrs
                .and_then(|m| {
                    m.get("class")
                        .or_else(|| m.get("className"))
                        .or_else(|| m.get("classSelectors"))
                        .cloned()
                })
                .or_else(|| {
                    let attrs = evaluated_attrs?;
                    attrs
                        .get("class")
                        .or_else(|| attrs.get("className"))
                        .or_else(|| attrs.get("classSelectors"))
                        .cloned()
                });

            // The class expression is a *delta*: the compilers fold every
            // class they can into `class_selectors` and carry only what
            // genuinely depends on state here, so its names are added to the
            // base list rather than substituted for it. It lands before the
            // `class.<id>.<cls>` overrides because those are explicit
            // imperative commands -- a `TOGGLE_CLASS` has to be able to take
            // back a class the expression produced.
            let class_expr_str = extra_attrs
                .and_then(|m| m.get(ATTR_CLASS_EXPR).cloned())
                .or_else(|| evaluated_attrs?.get(ATTR_CLASS_EXPR).cloned());

            // `class=NAME` bindings, the latest value of each.
            let mut bound_names: std::collections::BTreeMap<String, bool> = Default::default();
            for attrs in [evaluated_attrs, extra_attrs].into_iter().flatten() {
                for (k, v) in attrs {
                    if let Some(name) = k.strip_prefix(CLASS_BINDING_PREFIX) {
                        let name = name.strip_prefix('.').unwrap_or(name);
                        if !name.is_empty() {
                            bound_names
                                .insert(name.to_string(), conditional_render_is_on(v.trim()));
                        }
                    }
                }
            }

            let has_overrides = state_store.has_class_overrides_for(&node_id);
            let has_non_empty_class_expr =
                class_expr_str.as_deref().is_some_and(|s| !s.trim().is_empty());

            if !is_fresh_template_copy
                || bound_class_str.is_some()
                || has_non_empty_class_expr
                || !bound_names.is_empty()
                || has_overrides
            {
                let mut effective_classes: Vec<String> = if let Some(cls_str) = bound_class_str {
                    cls_str
                        .split_whitespace()
                        .filter(|s| !s.is_empty())
                        .map(|s| s.to_string())
                        .collect()
                } else {
                    tpl.static_classes.clone()
                };

                if let Some(cls_str) = class_expr_str {
                    for cls in cls_str.split_whitespace() {
                        if !effective_classes.iter().any(|c| c == cls) {
                            effective_classes.push(cls.to_string());
                        }
                    }
                }

                // Before the TOGGLE_CLASS overrides, which are explicit commands.
                for (name, on) in &bound_names {
                    if *on {
                        if !effective_classes.iter().any(|c| c == name) {
                            effective_classes.push(name.clone());
                        }
                    } else {
                        effective_classes.retain(|c| c != name);
                    }
                }

                if has_overrides {
                    for (cls_name, enabled) in state_store.class_overrides_for(&node_id) {
                        if enabled {
                            if !effective_classes.iter().any(|c| *c == cls_name) {
                                effective_classes.push(cls_name);
                            }
                        } else {
                            effective_classes.retain(|c| *c != cls_name);
                        }
                    }
                }

                node.class_selectors_mut().clear();
                for cls in &effective_classes {
                    node.class_selectors_mut().push(cls.as_str());
                }
            }

            if !is_fresh_template_copy {
                node.set_language_tag(tpl.language_tag.as_str());
                // The node's own style is the core's (overrides, a written direction): rebuilt
                // below over the selected set.
                node.clear_layout_style();
                node.applied_style_overrides_mut().clear();
                // A linked node carries only its set id; its `dir` comes from the shared style.
                let base_is_auto =
                    crate::token_resolver::resolved_style(protobuf::AsView::as_view(&node))
                        .get()
                        .is_some_and(|ls| {
                            ls.layout_direction() == layout_rust_proto::LayoutDirection::Auto
                        });
                if base_is_auto {
                    let mut lit = layout_rust_proto::LiteralValue::new();
                    lit.set_string_value("auto");
                    node.component_props_mut().insert("dir", lit);
                } else {
                    let _ = node.component_props_mut().remove("dir");
                }
            }
        }
        Self::apply_style_and_attrs(node.as_mut(), &reactive_attrs);
        if !is_fresh_template_copy {
            crate::token_resolver::resolve_node_tokens_in_place(node);
        }
    }

    /// Selects the node's precompiled style (its `StyleSet`, or the `StyleSwitch` case its live
    /// classes and flags select), then applies the reactive attributes, which do not write its
    /// style (bar a bound `dir`, see [`apply_attributes_to_proto_node`]). A switch can key on
    /// semantic flags the attributes set (`disabled`, `aria-checked`, ...), so for a switch node
    /// the attributes are applied first as well, to select the case from the live flags. The
    /// node's `StyleOverride`s apply last ([`Self::apply_style_overrides`]).
    pub(crate) fn apply_style_and_attrs(
        mut node: layout_rust_proto::UINodeMut<'_>,
        reactive_attrs: &HashMap<String, String>,
    ) {
        use protobuf::AsMut as _;
        // A node's own style is only ever the core's (its overrides, a written direction), so it
        // is rebuilt from scratch over the selected set on every pass.
        node.clear_layout_style();
        node.applied_style_overrides_mut().clear();
        Self::apply_set_and_attrs(node.as_mut(), reactive_attrs);
        Self::apply_style_overrides(node, reactive_attrs);
    }

    /// Whether `style_id` names a `StyleSet` without interaction-state combos whose base style
    /// already holds every `(field, value)` in `values`, so materializing a per-node
    /// `layout_style` for those overrides would be a no-op.
    pub(crate) fn style_overrides_match_shared_set(
        style_id: u32,
        values: &[(layout_rust_proto::StyleField, &str)],
    ) -> bool {
        Self::style_overrides_match_shared_set_with_base(style_id, values, None, None)
    }

    pub(crate) fn style_overrides_match_shared_set_with_base(
        style_id: u32,
        values: &[(layout_rust_proto::StyleField, &str)],
        base_style: Option<layout_rust_proto::LayoutStyleView<'_>>,
        style_table: Option<&crate::token_resolver::CoreStyleTable>,
    ) -> bool {
        if style_id == 0 || values.is_empty() {
            return false;
        }
        let guard;
        let table = match style_table {
            Some(t) => t,
            None => {
                let Ok(g) = crate::token_resolver::GLOBAL_STYLE_TABLE.read() else {
                    return false;
                };
                guard = g;
                &*guard
            }
        };
        if table.interaction_states(style_id) != 0 {
            return false;
        }
        let shared;
        let view = match base_style {
            Some(v) => v,
            None => {
                let Some(s) = table.materialize(style_id, 0) else {
                    return false;
                };
                shared = s;
                protobuf::AsView::as_view(shared.as_ref())
            }
        };
        values
            .iter()
            .all(|&(field, value)| aether_style_kv::style_override_matches_view(view, field, value))
    }

    /// Writes the evaluated `StyleOverride`s of `node` (in `reactive_attrs`, under
    /// [`style_override_attr`]) over its style, typed by field
    /// (`aether_style_kv::apply_style_override`): over its set's base style, which it then owns
    /// with `applied_style_overrides` naming exactly what differs, or over the own style the core
    /// already wrote this pass (a direction: `set_core_layout_direction`), whose list it extends.
    /// Unset values (`""`) leave the set's value. An
    /// `enumerated` override of a node with a `StyleSwitch` is skipped: the linker folded its
    /// values into the switch's cases, so the selected case already carries it.
    pub(crate) fn apply_style_overrides(
        node: layout_rust_proto::UINodeMut<'_>,
        reactive_attrs: &HashMap<String, String>,
    ) {
        Self::apply_style_overrides_with_base(node, reactive_attrs, None, None);
    }

    pub(crate) fn apply_style_overrides_with_base(
        mut node: layout_rust_proto::UINodeMut<'_>,
        reactive_attrs: &HashMap<String, String>,
        base_style: Option<layout_rust_proto::LayoutStyleView<'_>>,
        style_table: Option<&crate::token_resolver::CoreStyleTable>,
    ) {
        if node.style_overrides().is_empty() {
            return;
        }
        let switched = node.has_style_switch();
        let values: Vec<(layout_rust_proto::StyleField, &str)> = node
            .style_overrides()
            .iter()
            .filter(|o| !(switched && o.enumerated()))
            .filter_map(|o| {
                let value = reactive_attrs.get(style_override_attr_str(o.field()))?;
                (!aether_style_kv::is_unset_override_value(value))
                    .then(|| (o.field(), value.as_str()))
            })
            .collect();
        if values.is_empty() {
            return;
        }
        if !node.has_layout_style()
            && Self::style_overrides_match_shared_set_with_base(
                node.style(),
                &values,
                base_style,
                style_table,
            )
        {
            return;
        }
        if node.has_layout_style() && values.len() == 1 {
            let (field, value) = values[0];
            if let Some(res) = aether_style_kv::try_apply_style_override_in_place(
                node.layout_style_mut(),
                field,
                value,
            ) {
                if res && !node.applied_style_overrides().iter().any(|f| f == field) {
                    node.applied_style_overrides_mut().push(field);
                }
                return;
            }
        }
        let mut style = if node.has_layout_style() {
            node.layout_style().to_owned()
        } else if node.style() != 0 {
            match style_table {
                Some(t) => t.materialize_owned(node.style(), 0).unwrap_or_default(),
                None => crate::token_resolver::GLOBAL_STYLE_TABLE
                    .read()
                    .ok()
                    .and_then(|t| t.materialize_owned(node.style(), 0))
                    .unwrap_or_default(),
            }
        } else {
            layout_rust_proto::LayoutStyle::new()
        };
        let mut applied: Vec<layout_rust_proto::StyleField> = Vec::new();
        for (field, value) in values {
            if aether_style_kv::apply_style_override(&mut style, field, value)
                && !applied.contains(&field)
            {
                applied.push(field);
            }
        }
        if applied.is_empty() {
            return;
        }
        node.set_layout_style(style);
        for field in applied {
            if !node.applied_style_overrides().iter().any(|f| f == field) {
                node.applied_style_overrides_mut().push(field);
            }
        }
    }

    /// [`Self::apply_style_and_attrs`] before the overrides.
    pub(crate) fn apply_set_and_attrs(
        mut node: layout_rust_proto::UINodeMut<'_>,
        reactive_attrs: &HashMap<String, String>,
    ) {
        use protobuf::AsMut as _;
        let has_non_style_override_attrs =
            reactive_attrs.keys().any(|k| !k.starts_with(ATTR_STYLE_OVERRIDE_PREFIX));
        let apply_attrs = |node: layout_rust_proto::UINodeMut<'_>| {
            if has_non_style_override_attrs {
                apply_attributes_to_proto_node(
                    node,
                    reactive_attrs,
                    &HashMap::new(),
                    &HashMap::new(),
                    false,
                );
            }
        };
        if node.style() == 0 && !node.has_style_switch() {
            apply_attrs(node);
            return;
        }
        if node.has_style_switch() {
            apply_attrs(node.as_mut());
        }
        let Ok(table) = crate::token_resolver::GLOBAL_STYLE_TABLE.read() else {
            apply_attrs(node);
            return;
        };
        if !table.apply_style_to_node(node.as_mut()) {
            drop(table);
            apply_attrs(node);
            return;
        };
        // The node's style now lives in the shared table. Attributes never write style keys (a
        // bound `dir` takes an own copy of the base first); `StyleOverride`s come after.
        drop(table);
        apply_attrs(node);
    }
    /// Owned deep copy of a node as rendered, by authored id, with its resolved
    /// style (`UpbNodeTree::style`) written into `layout_style`. Test and
    /// diagnostics aid; renderers read handles.
    pub fn get_node_proto(&self, node_id: &str) -> Option<layout_rust_proto::UINode> {
        let tree = self.render_tree.load();
        let t = tree.as_ref()?;
        let handle = t.find_by_id(node_id);
        let mut node = t.subtree(handle)?;
        if let Some(style) = t.style(handle) {
            node.set_layout_style(style.to_owned());
        }
        Some(node)
    }
}
