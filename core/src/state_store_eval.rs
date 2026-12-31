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

impl StateStore {
    /// Protobuf half of [`Self::apply_resource_response`]; returns whether the
    /// response is replayable from cache.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn apply_resource_delta(
        &self,
        delta: &ProtoStateDelta,
        resource_id: &str,
        append_key: &str,
        cursor_key: &str,
        is_trusted: bool,
    ) -> bool {
        let mut data_ev: Option<ast_evaluator::EvaluatedValue> = None;
        for op in delta.operations() {
            let is_value_op = matches!(
                op.op(),
                layout_rust_proto::PatchOpType::PatchOpAdd
                    | layout_rust_proto::PatchOpType::PatchOpReplace
            );
            let key = if is_value_op
                && op.entity_id().is_empty()
                && op.entity_type().is_empty()
                && op.set_id().is_empty()
                && op.session_path().is_empty()
                && op.storage_path().is_empty()
            {
                patch_op_state_key(&op)
            } else {
                String::new()
            };
            if !key.is_empty() {
                let is_add = op.op() == layout_rust_proto::PatchOpType::PatchOpAdd;
                let target = if !append_key.is_empty() && (key == append_key || key == resource_id)
                {
                    Some((append_key, true, true))
                } else if !cursor_key.is_empty() && key == cursor_key {
                    Some((cursor_key, false, false))
                } else if key == resource_id {
                    Some((resource_id, is_add, true))
                } else {
                    None
                };
                if let Some((target_key, append, is_data)) = target {
                    let ev = entity_arena::patch_op_value_to_evaluated(&op);
                    if is_data {
                        data_ev = Some(ev.clone());
                    }
                    let _ = self.write_gated_evaluated_state(
                        target_key.to_string(),
                        ev,
                        append,
                        StateWriteSource::LayoutCommand,
                        is_trusted,
                    );
                    continue;
                }
            }
            let _ =
                self.apply_single_patch_op(op, Some(StateWriteSource::ServerResponse), is_trusted);
        }
        let Some(data_ev) = data_ev else {
            return false;
        };
        self.set_evaluated_state(format!("resource.{resource_id}.data"), data_ev);
        append_key.is_empty()
    }

    /// JSON / text half of [`Self::apply_resource_response`], mirroring the web
    /// runtime's `applyResourceData`; returns whether the response is
    /// replayable from cache.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn apply_resource_json(
        &self,
        body: &[u8],
        resource_id: &str,
        append_key: &str,
        cursor_key: &str,
        entity_type: &str,
        is_trusted: bool,
    ) -> bool {
        let body_text = String::from_utf8_lossy(body).into_owned();
        let parsed =
            serde_json::from_str::<serde_json::Value>(&body_text).ok().map(std::sync::Arc::new);

        let mut normalized_entity_set = false;
        if !entity_type.is_empty() && is_trusted && append_key.is_empty() {
            let items_opt = parsed.as_deref().and_then(|json_val| match json_val {
                serde_json::Value::Array(arr) => Some(arr),
                serde_json::Value::Object(map) => ["items", "data", "results"]
                    .into_iter()
                    .filter_map(|k| map.get(k).and_then(|v| v.as_array()))
                    .next(),
                _ => None,
            });
            if let Some(items) = items_opt {
                let mut arena = self.entity_arena().write_recover();
                let mut set_keys = Vec::with_capacity(items.len());
                for item in items {
                    let Some(obj) = item.as_object() else { continue };
                    let id_str = obj
                        .get("id")
                        .and_then(|v| match v {
                            serde_json::Value::String(s) => Some(s.clone()),
                            serde_json::Value::Number(n) => Some(n.to_string()),
                            _ => None,
                        })
                        .unwrap_or_default();
                    if id_str.is_empty() || id_str.contains(':') {
                        continue;
                    }
                    let mut fields = HashMap::with_capacity(obj.len());
                    for (k, v) in obj {
                        fields.insert(k.clone(), ast_evaluator::EvaluatedValue::from_json(v));
                    }
                    arena.set_entity_typed(entity_type, &id_str, fields);
                    set_keys.push(entity_arena::EntityArena::format_key(entity_type, &id_str));
                }
                arena.patch_set_replace(resource_id, set_keys);
                drop(arena);
                self.pending_list_deltas.lock_recover().remove(resource_id);
                self.bump_structured_key(resource_id.to_string());
                normalized_entity_set = true;
            }
        }

        if !normalized_entity_set {
            if !append_key.is_empty() {
                let page = parsed.as_deref().and_then(|json_val| match json_val {
                    serde_json::Value::Array(_) => Some(json_val),
                    serde_json::Value::Object(map) => [append_key, "items", "data", "results"]
                        .into_iter()
                        .filter_map(|k| map.get(k))
                        .find(|v| json_truthy(v)),
                    _ => None,
                });
                if let Some(page) = page {
                    let _ = self.write_gated_evaluated_state(
                        append_key.to_string(),
                        ast_evaluator::EvaluatedValue::from_json(page),
                        true,
                        StateWriteSource::LayoutCommand,
                        is_trusted,
                    );
                }
            } else if let Some(effective) =
                gated_state_key_str(resource_id, is_trusted, StateWriteSource::LayoutCommand)
            {
                self.set_state_with_parsed(effective.clone(), body_text.clone(), parsed.clone());
                if !is_trusted
                    && effective.starts_with(aether_common::constants::SECURITY_SANDBOX_PREFIX)
                {
                    self.record_sandbox_key(effective);
                }
            } else {
                aether_warn!("StateWriteGate rejected resource key '{}'", resource_id);
            }
        }

        if !cursor_key.is_empty() {
            if let Some(serde_json::Value::Object(map)) = parsed.as_deref() {
                let next = map
                    .get("nextCursor")
                    .filter(|v| json_truthy(v))
                    .or_else(|| map.get("cursor").filter(|v| json_truthy(v)))
                    .or_else(|| map.get(cursor_key));
                if let Some(next) = next {
                    let _ = self.write_gated_evaluated_state(
                        cursor_key.to_string(),
                        ast_evaluator::EvaluatedValue::from_json(next),
                        false,
                        StateWriteSource::LayoutCommand,
                        is_trusted,
                    );
                }
            }
        }

        self.set_state(format!("resource.{resource_id}.data"), body_text);
        append_key.is_empty()
    }

    /// Stores a pre-decoded `EvaluatedValue` under `key`.
    ///
    /// Scalar values (`String`, `Number`, `Boolean`, `Null`) store their exact
    /// string form in `self.values`; structured values (`Array`, `Object`) store
    /// a lightweight version token in `self.values` and keep the `Arc<EvaluatedValue>`
    /// in `self.evaluated_values` so repeaters and AST evaluations read it directly
    /// with zero JSON serialization or parsing.
    pub fn set_evaluated_state(&self, key: String, value: ast_evaluator::EvaluatedValue) {
        if crate::auth_state::is_read_only_auth_state_key(&key)
            || crate::notifications_state::is_read_only_notifications_state_key(&key)
            || crate::mcp_apps::is_read_only_mcp_state_key(&key)
        {
            return;
        }
        self.set_evaluated_state_internal(key, value);
    }

    pub(crate) fn set_evaluated_state_internal(
        &self,
        key: String,
        value: ast_evaluator::EvaluatedValue,
    ) {
        match value {
            // A typed scalar is cached as itself, so a later read never
            // re-decodes its text (`"007"`, `"[1,2]"` stay strings, and null
            // stays null rather than reading back as the empty text it
            // displays as); the string API (`set_state`) keeps decoding JSON
            // text for host writes.
            ast_evaluator::EvaluatedValue::Null
            | ast_evaluator::EvaluatedValue::String(_)
            | ast_evaluator::EvaluatedValue::Number(_)
            | ast_evaluator::EvaluatedValue::Boolean(_) => {
                let str_val = value.to_state_string();
                {
                    let mut values = self.values.write_recover();
                    if values.get(&key).is_some_and(|prev| *prev == str_val)
                        && self
                            .evaluated_values
                            .read_recover()
                            .get(&key)
                            .is_some_and(|prev| **prev == value)
                    {
                        return;
                    }
                    values.insert(key.clone(), str_val.clone());
                    self.evaluated_values
                        .write_recover()
                        .insert(key.clone(), std::sync::Arc::new(value));
                    self.pending_list_deltas.lock_recover().remove(&key);
                    self.parsed_json_cache.write_recover().remove(&key);
                }
                self.sync_persistent_storage(&key, Some(&str_val));
                self.index_class_override(&key, Some(&str_val));
                self.publish_change(key, str_val);
                self.refresh_entity_bindings();
                self.refresh_derived_bindings();
                return;
            }
            ast_evaluator::EvaluatedValue::Array(_) | ast_evaluator::EvaluatedValue::Object(_) => {}
        }

        let persisted_json = self.persists_key(&key).then(|| value.to_state_string());
        let token = {
            let mut values = self.values.write_recover();
            let mut eval_map = self.evaluated_values.write_recover();
            if eval_map.get(&key).is_some_and(|prev| **prev == value) {
                return;
            }
            let seq = self.eval_version_seq.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let tok = format!("{EVAL_VERSION_TOKEN_PREFIX}{seq}");
            values.insert(key.clone(), tok.clone());
            eval_map.insert(key.clone(), std::sync::Arc::new(value));
            self.pending_list_deltas.lock_recover().remove(&key);
            self.parsed_json_cache.write_recover().remove(&key);
            tok
        };
        if let Some(ref json_str) = persisted_json {
            self.sync_persistent_storage(&key, Some(json_str));
        } else {
            self.maybe_warn_unbound_storage(&key);
        }
        self.index_class_override(&key, None);
        self.publish_change(key, token);
        self.refresh_entity_bindings();
        self.refresh_derived_bindings();
    }

    /// Appends `new_items` (an `EvaluatedValue::Array` page of items, or a single
    /// item) to the existing `EvaluatedValue::Array` under `key` and records a
    /// `ListDelta::Appended { start_index, count }` so `plan_repeater_update`
    /// mounts only the newly added slice in $O(\text{page})$ time.
    pub fn append_evaluated_state(&self, key: String, new_items: ast_evaluator::EvaluatedValue) {
        if crate::auth_state::is_read_only_auth_state_key(&key)
            || crate::notifications_state::is_read_only_notifications_state_key(&key)
        {
            return;
        }
        let items_to_add = match new_items {
            ast_evaluator::EvaluatedValue::Array(items) => items,
            ast_evaluator::EvaluatedValue::Null => return,
            single => vec![single],
        };
        if items_to_add.is_empty() {
            return;
        }
        let add_count = items_to_add.len();
        // Decode a list written through the string API once, up front, so the
        // extend below always works on the cached `EvaluatedValue`. The returned
        // `Arc` is dropped immediately so `Arc::make_mut` does not have to clone.
        let _ = self.get_evaluated_state(&key);

        let token = {
            let mut values = self.values.write_recover();
            let mut eval_map = self.evaluated_values.write_recover();
            let existing = eval_map.remove(&key);
            let existing_len = match existing.as_deref() {
                Some(ast_evaluator::EvaluatedValue::Array(items)) => Some(items.len()),
                _ => None,
            };
            // Extend in place: O(page) unless a reader still holds the previous
            // `Arc`, in which case `make_mut` pays one copy.
            let (combined, start_index) = match (existing, existing_len) {
                (Some(mut arc), Some(start)) => {
                    if let ast_evaluator::EvaluatedValue::Array(items) =
                        std::sync::Arc::make_mut(&mut arc)
                    {
                        items.extend(items_to_add);
                    }
                    (arc, start)
                }
                _ => (std::sync::Arc::new(ast_evaluator::EvaluatedValue::Array(items_to_add)), 0),
            };
            let persisted_json = self.persists_key(&key).then(|| combined.to_state_string());
            let seq = self.eval_version_seq.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let tok = format!("{EVAL_VERSION_TOKEN_PREFIX}{seq}");
            values.insert(key.clone(), tok.clone());
            eval_map.insert(key.clone(), combined);
            drop(eval_map);
            drop(values);
            if let Some(ref json_str) = persisted_json {
                self.sync_persistent_storage(&key, Some(json_str));
            } else {
                self.maybe_warn_unbound_storage(&key);
            }
            self.record_list_append(&key, start_index, add_count);
            self.parsed_json_cache.write_recover().remove(&key);
            tok
        };
        self.index_class_override(&key, None);
        self.publish_change(key, token);
        self.refresh_entity_bindings();
        self.refresh_derived_bindings();
    }

    /// Reads the `Arc<EvaluatedValue>` for `key`, decoding once on demand if `key`
    /// was populated via the legacy string `set_state` API.
    pub fn get_evaluated_state(
        &self,
        key: &str,
    ) -> Option<std::sync::Arc<ast_evaluator::EvaluatedValue>> {
        self.resolve_state_path(key).map(|(value, _)| value)
    }

    /// [`Self::get_evaluated_state`], also reporting whether the value was
    /// found by walking into a structured value under a shorter root key
    /// (`true`) rather than stored under `key` itself.
    pub(crate) fn resolve_state_path(
        &self,
        key: &str,
    ) -> Option<(std::sync::Arc<ast_evaluator::EvaluatedValue>, bool)> {
        let in_mem_eval = self.evaluated_values.read_recover().get(key).cloned();
        if let Some(cached) = in_mem_eval {
            return Some((cached, false));
        }
        let in_mem_raw = self.values.read_recover().get(key).cloned();
        if let Some(raw) = in_mem_raw.or_else(|| self.load_persistent_storage_if_missing(key)) {
            if raw.starts_with(EVAL_VERSION_TOKEN_PREFIX) {
                return self.evaluated_values.read_recover().get(key).cloned().map(|v| (v, false));
            }
            let decoded = std::sync::Arc::new(ast_evaluator::decode_state_value(raw.clone()));
            {
                let values = self.values.read_recover();
                if values.get(key) == Some(&raw) {
                    self.evaluated_values.write_recover().insert(key.to_string(), decoded.clone());
                }
            }
            return Some((decoded, false));
        }
        let (root, rest) = if let Some(after_prefix) = key
            .strip_prefix("storage.")
            .or_else(|| key.strip_prefix("session."))
            .or_else(|| key.strip_prefix("sys.auth."))
            .or_else(|| key.strip_prefix("sys.notifications."))
            .or_else(|| key.strip_prefix("sys.offline."))
            .or_else(|| key.strip_prefix("mcp."))
        {
            let (sub_root, sub_rest) = after_prefix.split_once('.')?;
            let prefix_len = key.len() - after_prefix.len();
            (&key[..prefix_len + sub_root.len()], sub_rest)
        } else {
            key.split_once('.')?
        };
        let root_arc = self.get_evaluated_state(root)?;
        // Object fields and list indices, borrowed; only the leaf is copied.
        let leaf = ast_evaluator::walk_value(root_arc.as_ref(), rest)?;
        Some((std::sync::Arc::new(leaf.clone()), true))
    }

    /// The value an expression reads for the dotted state `path` (after
    /// `expression_read_key`), resolved the way `AstEvaluator` resolves a
    /// state identifier: `path` itself (or a walk from its root key, see
    /// [`Self::resolve_state_path`]), else the longest prefix that is a key,
    /// walked; a walk that misses is null. `None` when no prefix is a key.
    pub(crate) fn resolve_dotted_path(
        &self,
        path: &str,
    ) -> Option<std::sync::Arc<ast_evaluator::EvaluatedValue>> {
        if let Some(value) = self.get_evaluated_state(path) {
            return Some(value);
        }
        for offset in ast_evaluator::path_separator_offsets(path).into_iter().rev() {
            if let Some(root) = self.get_evaluated_state(&path[..offset]) {
                let leaf = ast_evaluator::walk_value(root.as_ref(), &path[offset + 1..])
                    .cloned()
                    .unwrap_or(ast_evaluator::EvaluatedValue::Null);
                return Some(std::sync::Arc::new(leaf));
            }
        }
        None
    }

    /// Watches the dotted state `path` (see `watched_paths`), which an
    /// expression just read as `value`. An existing entry keeps the value it
    /// holds: only [`Self::publish_change`] advances it, so a read racing a
    /// write can never swallow that write's change. Returns whether the path
    /// is watched; `false` when the registry is full, and the reader must
    /// subscribe to the whole key instead.
    pub(crate) fn watch_path(&self, path: &str, value: &ast_evaluator::EvaluatedValue) -> bool {
        self.watch_path_with(path, Some(value), false)
    }

    /// Watches each dotted key in `keys` (authored keys, mapped through
    /// `expression_read_key`) at its current value, past the registry bound.
    /// For bindings replayed without being evaluated against this store (a
    /// cached template archetype): their dependencies may omit the key a path
    /// walks into, so the path must be watched whatever the bound.
    pub(crate) fn watch_replayed_paths<'k>(&self, keys: impl Iterator<Item = &'k String>) {
        for key in keys {
            let Some(mapped) = self.expression_read_key(key) else { continue };
            if ast_evaluator::first_path_segment(&mapped).len() == mapped.len() {
                continue;
            }
            match self.resolve_state_path(&mapped) {
                // A key of its own: its writes publish it directly.
                Some((_, false)) => {}
                _ => {
                    let current = self.resolve_dotted_path(&mapped);
                    self.watch_path_with(&mapped, current.as_deref(), true);
                }
            }
        }
    }

    fn watch_path_with(
        &self,
        path: &str,
        value: Option<&ast_evaluator::EvaluatedValue>,
        unbounded: bool,
    ) -> bool {
        let root = ast_evaluator::first_path_segment(path);
        if root.len() == path.len() {
            return false;
        }
        if self.watched_paths.read_recover().get(root).is_some_and(|m| m.contains_key(path)) {
            return true;
        }
        let mut watched = self.watched_paths.write_recover();
        let count = self.watched_path_count.load(std::sync::atomic::Ordering::Relaxed);
        if !unbounded && count >= crate::constants::MAX_WATCHED_STATE_PATHS {
            return false;
        }
        let entries = watched.entry(root.to_string()).or_default();
        if entries.contains_key(path) {
            return true;
        }
        entries.insert(path.to_string(), value.map(|v| std::sync::Arc::new(v.clone())));
        self.watched_path_count.store(count + 1, std::sync::atomic::Ordering::Relaxed);
        true
    }

    /// Republishes every watched path under `key` (a path that starts with
    /// `key.`) whose value changed since it was last published or read.
    fn publish_watched_path_changes(&self, key: &str) {
        let root = ast_evaluator::first_path_segment(key);
        let candidates: Vec<(String, Option<std::sync::Arc<ast_evaluator::EvaluatedValue>>)> = {
            let watched = self.watched_paths.read_recover();
            let Some(entries) = watched.get(root) else {
                return;
            };
            entries
                .iter()
                .filter(|(path, _)| {
                    path.len() > key.len()
                        && path.starts_with(key)
                        && path.as_bytes()[key.len()] == b'.'
                })
                .map(|(path, last)| (path.clone(), last.clone()))
                .collect()
        };
        if candidates.is_empty() {
            return;
        }
        let mut changed = Vec::new();
        // Every candidate lies under `key`. When `key` is the first segment, a
        // read of a path that is not a key of its own walks from it
        // (`resolve_state_path`): resolve it once and walk, copying a field's
        // value only when it changed. Any other path resolves as a read does.
        let root_value = if key == root { self.get_evaluated_state(key) } else { None };
        let stored_itself = |path: &str| -> bool {
            self.values.read_recover().contains_key(path)
                || self.evaluated_values.read_recover().contains_key(path)
        };
        for (path, last) in candidates {
            let rest = &path[key.len() + 1..];
            let fast_root = root_value.as_ref().filter(|_| !stored_itself(&path));
            let (same, current) = match fast_root {
                Some(root) => {
                    let null = ast_evaluator::EvaluatedValue::Null;
                    let walked = ast_evaluator::walk_value(root, rest).unwrap_or(&null);
                    let same = last.as_deref() == Some(walked);
                    (same, (!same).then(|| Some(std::sync::Arc::new(walked.clone()))))
                }
                None => {
                    let current = self.resolve_dotted_path(&path);
                    let same = match (&last, &current) {
                        (Some(a), Some(b)) => a == b,
                        (None, None) => true,
                        _ => false,
                    };
                    (same, Some(current))
                }
            };
            if !same {
                changed.push((path, current.flatten()));
            }
        }
        if changed.is_empty() {
            return;
        }
        {
            let mut watched = self.watched_paths.write_recover();
            if let Some(entries) = watched.get_mut(root) {
                for (path, current) in &changed {
                    if let Some(slot) = entries.get_mut(path) {
                        *slot = current.clone();
                    }
                }
            }
        }
        for (path, current) in changed {
            let value = current.map(|v| v.to_state_string()).unwrap_or_default();
            self.publish_change_only(path, value);
        }
    }

    /// Atomically drains all pending `ListDelta` records accumulated since the
    /// last repeater reconciliation pass.
    pub fn take_all_list_deltas(&self) -> HashMap<String, ListDelta> {
        std::mem::take(&mut *self.pending_list_deltas.lock_recover())
    }

    /// Consumes a pending `ListDelta` for a single `key`, if present.
    pub fn take_list_delta(&self, key: &str) -> Option<ListDelta> {
        self.pending_list_deltas.lock_recover().remove(key)
    }

    /// Enqueues a `TreePatches` batch (overlaying `route_styles` onto the active
    /// style table if present) and publishes a synthetic `_aether_tree_patches`
    /// change so attached viewports reconcile it in `reconcile_changed_keys`.
    pub(crate) fn enqueue_tree_patches(
        &self,
        mut patches: layout_rust_proto::TreePatches,
        route_styles: Option<layout_rust_proto::StyleTableView<'_>>,
    ) {
        if patches.patches().is_empty() {
            return;
        }
        if let Some(route) = route_styles {
            crate::token_resolver::overlay_tree_patches_route_styles(route, &mut patches);
        }
        self.pending_tree_patches.lock_recover().push(patches);
        self.publish_change("_aether_tree_patches".to_string(), String::new());
    }

    /// Atomically drains all pending `TreePatches` batches accumulated since the
    /// last viewport reconciliation pass.
    pub(crate) fn take_pending_tree_patches(&self) -> Vec<layout_rust_proto::TreePatches> {
        std::mem::take(&mut *self.pending_tree_patches.lock_recover())
    }

    pub(crate) fn clear_resource_specs(&self) {
        self.resource_specs.lock_recover().clear();
        self.resource_last_resolved_urls.lock_recover().clear();
    }

    pub(crate) fn register_resource_spec(&self, spec: ResourceSpec) {
        self.resource_specs.lock_recover().insert(spec.id.clone(), spec);
    }

    pub(crate) fn get_resource_spec(&self, id: &str) -> Option<ResourceSpec> {
        self.resource_specs.lock_recover().get(id).cloned()
    }

    pub(crate) fn clear_entity_bindings(&self) {
        self.entity_bindings.lock_recover().clear();
        let prev_fields = std::mem::take(&mut *self.projected_entity_fields.lock_recover());
        for (state_key, fields) in prev_fields {
            for field in fields {
                self.remove_state(format!("{state_key}.{field}"));
            }
            self.remove_state(state_key);
        }
    }

    pub(crate) fn register_entity_binding(&self, spec: EntityBindingSpec) {
        self.entity_bindings.lock_recover().push(spec);
    }

    pub(crate) fn refresh_entity_bindings(&self) {
        if self.refreshing_entity_bindings.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        let specs = self.entity_bindings.lock_recover().clone();
        if specs.is_empty() {
            self.refreshing_entity_bindings.store(false, std::sync::atomic::Ordering::SeqCst);
            return;
        }

        let eval_store = std::sync::Arc::new(self.fork_detached());
        if let Some((cache, ns)) = self.persistent_storage() {
            eval_store.bind_persistent_storage(Some(cache), ns);
        }
        let mut evaluator = ast_evaluator::AstEvaluator::new(eval_store);
        let is_trusted = self.is_route_trusted();

        for spec in specs {
            let Some(effective_key) =
                gated_state_key_str(&spec.state_key, is_trusted, StateWriteSource::LayoutCommand)
            else {
                continue;
            };
            let record_sandbox = !is_trusted
                && effective_key.starts_with(aether_common::constants::SECURITY_SANDBOX_PREFIX);
            let id_str = match evaluator.evaluate_view(spec.entity_id_expr.as_view()) {
                Ok(ast_evaluator::EvaluatedValue::Null) => String::new(),
                Ok(val) => val.coerce_to_string(),
                Err(_) => String::new(),
            };
            let record_opt = if id_str.is_empty() || id_str.contains(':') {
                None
            } else {
                let key = entity_arena::EntityArena::format_key(&spec.entity_type, &id_str);
                self.entity_arena().read_recover().get_entity(&key).cloned()
            };

            match record_opt {
                Some(rec) => {
                    let mut typed_map = rec.typed_field_map();
                    typed_map.insert(
                        "version".to_string(),
                        ast_evaluator::EvaluatedValue::Number(rec.version as f64),
                    );
                    let new_fields: std::collections::HashSet<String> =
                        typed_map.keys().cloned().collect();
                    let stale_fields: Vec<String> = {
                        let mut proj = self.projected_entity_fields.lock_recover();
                        let prev = proj.insert(effective_key.clone(), new_fields.clone());
                        prev.map(|old| old.difference(&new_fields).cloned().collect())
                            .unwrap_or_default()
                    };
                    for stale in stale_fields {
                        self.remove_state(format!("{effective_key}.{stale}"));
                    }
                    for (field_k, field_v) in &typed_map {
                        let fk = format!("{effective_key}.{field_k}");
                        self.set_evaluated_state(fk.clone(), field_v.clone());
                        if record_sandbox {
                            self.record_sandbox_key(fk);
                        }
                    }
                    self.set_evaluated_state(
                        effective_key.clone(),
                        ast_evaluator::EvaluatedValue::Object(typed_map),
                    );
                    if record_sandbox {
                        self.record_sandbox_key(effective_key);
                    }
                }
                None => {
                    let prev_fields = self
                        .projected_entity_fields
                        .lock_recover()
                        .remove(&effective_key)
                        .unwrap_or_default();
                    for field in prev_fields {
                        self.remove_state(format!("{effective_key}.{field}"));
                    }
                    self.remove_state(effective_key);
                }
            }
        }

        self.refreshing_entity_bindings.store(false, std::sync::atomic::Ordering::SeqCst);
    }

    pub(crate) fn clear_derived_bindings(&self) {
        self.dirty_derived_keys.lock_recover().clear();
        self.derived_bindings.lock_recover().clear();
        let prev_keys = std::mem::take(&mut *self.written_derived_keys.lock_recover());
        for key in prev_keys {
            self.remove_state_internal(key, false);
        }
    }

    pub(crate) fn take_dirty_derived_keys(&self) -> Vec<String> {
        std::mem::take(&mut *self.dirty_derived_keys.lock_recover())
    }

    pub(crate) fn register_derived_binding(&self, spec: DerivedBindingSpec) {
        self.derived_bindings.lock_recover().push(spec);
    }

    pub(crate) fn derived_binding_specs(&self) -> Vec<DerivedBindingSpec> {
        self.derived_bindings.lock_recover().clone()
    }

    pub(crate) fn refresh_derived_bindings(&self) {
        struct ResetFlag<'a>(&'a std::sync::atomic::AtomicBool);
        impl Drop for ResetFlag<'_> {
            fn drop(&mut self) {
                self.0.store(false, std::sync::atomic::Ordering::SeqCst);
            }
        }

        if self.refreshing_derived_bindings.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        let _reset = ResetFlag(&self.refreshing_derived_bindings);

        let specs = self.derived_bindings.lock_recover().clone();
        if specs.is_empty() {
            return;
        }

        let eval_store = std::sync::Arc::new(self.fork_detached());
        if let Some((cache, ns)) = self.persistent_storage() {
            eval_store.bind_persistent_storage(Some(cache), ns);
        }
        let mut evaluator = ast_evaluator::AstEvaluator::new(eval_store.clone());
        let is_trusted = self.is_route_trusted();

        for spec in specs {
            let Some(effective_key) =
                gated_state_key_str(&spec.key, is_trusted, StateWriteSource::LayoutCommand)
            else {
                aether_warn!("StateWriteGate rejected derived binding key '{}'", spec.key);
                continue;
            };
            if let Ok(val) = evaluator.evaluate_view(spec.expr.as_view()) {
                eval_store.set_evaluated_state_internal(effective_key.clone(), val.clone());
                self.set_evaluated_state_internal(effective_key.clone(), val);
                if !is_trusted
                    && effective_key.starts_with(aether_common::constants::SECURITY_SANDBOX_PREFIX)
                {
                    self.record_sandbox_key(effective_key.clone());
                }
                self.written_derived_keys.lock_recover().insert(effective_key);
            }
        }
    }

    /// Evaluates `key` against the route-trust write gate and writes or appends
    /// `value` as a structured `EvaluatedValue`.
    pub fn write_gated_evaluated_state(
        &self,
        key: String,
        value: ast_evaluator::EvaluatedValue,
        append: bool,
        source: StateWriteSource,
        is_trusted: bool,
    ) -> Option<String> {
        let Some(effective) = gated_state_key_str(&key, is_trusted, source) else {
            aether_warn!("StateWriteGate rejected key '{}' from {:?}", key, source);
            return None;
        };
        if append {
            self.append_evaluated_state(effective.clone(), value);
        } else {
            self.set_evaluated_state(effective.clone(), value);
        }
        if !is_trusted && effective.starts_with(aether_common::constants::SECURITY_SANDBOX_PREFIX) {
            self.record_sandbox_key(effective.clone());
        }
        Some(effective)
    }

    /// Applies one `StatePatchOperation`, routing `set_id` / `entity_id` ops to
    /// this store's arena (`StateStore::entity_arena`) and state ops to this store.
    ///
    /// With `gate_source`, state keys pass the route-trust write gate, and
    /// entity / set ops from a `ServerResponse` on an untrusted route are
    /// dropped (an untrusted route does not write entities). Returns whether
    /// the op was applied.
    pub(crate) fn apply_single_patch_op(
        &self,
        op: ::layout_rust_proto::StatePatchOperationView<'_>,
        gate_source: Option<StateWriteSource>,
        is_trusted: bool,
    ) -> bool {
        let untrusted_response =
            !is_trusted && gate_source == Some(StateWriteSource::ServerResponse);
        let is_add = op.op() == layout_rust_proto::PatchOpType::PatchOpAdd;

        if !op.set_id().is_empty() {
            if untrusted_response {
                aether_warn!("Dropped EntitySet op from an untrusted server response");
                return false;
            }
            let sid = op.set_id().to_str().unwrap_or_default().to_string();
            if sid.is_empty() {
                return false;
            }
            let (old_len, new_len) = {
                let mut arena = self.entity_arena().write_recover();
                let old_len = arena.get_set(&sid).map_or(0, |s| s.item_ids.len());
                let _ = arena.apply_patch_op(op);
                (old_len, arena.get_set(&sid).map_or(0, |s| s.item_ids.len()))
            };
            // `patch_set_add` always appends at the tail, so an ADD that grew the
            // set is exactly `ListDelta::Appended { start_index: old_len, .. }`.
            if is_add && new_len > old_len {
                self.record_list_append(&sid, old_len, new_len - old_len);
            } else {
                self.pending_list_deltas.lock_recover().remove(&sid);
            }
            self.bump_structured_key(sid);
            return true;
        }

        if !op.entity_id().is_empty() || !op.entity_type().is_empty() {
            if untrusted_response {
                aether_warn!("Dropped entity op from an untrusted server response");
                return false;
            }
            let containing_sets = {
                let mut arena = self.entity_arena().write_recover();
                let eid = match arena.apply_patch_op(op) {
                    Ok(()) => entity_arena::EntityArena::op_entity_key(&op).unwrap_or_default(),
                    Err(e) => {
                        aether_warn!("Rejected entity op: {}", e);
                        return false;
                    }
                };
                arena.sets_containing(&eid)
            };
            // An entity write changes the items of every set that lists it:
            // republish those sets so bound repeaters re-reconcile.
            for sid in containing_sets {
                self.pending_list_deltas.lock_recover().remove(&sid);
                self.bump_structured_key(sid);
            }
            self.refresh_entity_bindings();
            self.refresh_derived_bindings();
            return true;
        }

        if !op.session_path().is_empty() || !op.storage_path().is_empty() {
            return false;
        }

        let key = patch_op_state_key(&op);
        if key.is_empty() {
            return false;
        }

        let effective_key = if let Some(source) = gate_source {
            let Some(eff) = gated_state_key_str(&key, is_trusted, source) else {
                aether_warn!("StateWriteGate rejected key '{}' from {:?}", key, source);
                return false;
            };
            if !is_trusted && eff.starts_with(aether_common::constants::SECURITY_SANDBOX_PREFIX) {
                self.record_sandbox_key(eff.clone());
            }
            eff
        } else if crate::auth_state::is_read_only_auth_state_key(&key)
            || crate::notifications_state::is_read_only_notifications_state_key(&key)
            || crate::mcp_apps::is_read_only_mcp_state_key(&key)
        {
            aether_warn!("StateWriteGate rejected read-only system key '{}'", key);
            return false;
        } else {
            key
        };

        match op.op() {
            layout_rust_proto::PatchOpType::PatchOpRemove => {
                let value = entity_arena::patch_op_value_to_evaluated(&op);
                self.remove_state_value(effective_key, &value);
            }
            layout_rust_proto::PatchOpType::PatchOpAdd => {
                let ev = entity_arena::patch_op_value_to_evaluated(&op);
                self.append_evaluated_state(effective_key, ev);
            }
            layout_rust_proto::PatchOpType::PatchOpReplace => {
                let ev = entity_arena::patch_op_value_to_evaluated(&op);
                self.set_evaluated_state(effective_key, ev);
            }
            _ => {
                return false;
            }
        }
        true
    }

    /// `PATCH_OP_REMOVE` on a state key: with a value, removes every equal item
    /// from the list stored under `key` (the web runtime's semantics); without
    /// one, or when `key` does not hold a list, deletes `key`.
    pub(crate) fn remove_state_value(&self, key: String, value: &ast_evaluator::EvaluatedValue) {
        if !matches!(value, ast_evaluator::EvaluatedValue::Null) {
            if let Some(existing) = self.get_evaluated_state(&key) {
                if let ast_evaluator::EvaluatedValue::Array(items) = existing.as_ref() {
                    let kept: Vec<_> =
                        items.iter().filter(|item| *item != value).cloned().collect();
                    if kept.len() != items.len() {
                        self.set_evaluated_state(key, ast_evaluator::EvaluatedValue::Array(kept));
                    }
                    return;
                }
            }
        }
        self.remove_state_internal(key, false);
    }

    /// Removes `key` from `values` and `evaluated_values`, and when
    /// `clear_device_experiment` is `true`, also removes `key` from
    /// `device_experiments`.
    pub(crate) fn remove_state_internal(&self, key: String, clear_device_experiment: bool) {
        if crate::auth_state::is_read_only_auth_state_key(&key)
            || crate::notifications_state::is_read_only_notifications_state_key(&key)
            || crate::mcp_apps::is_read_only_mcp_guest_state_key(&key)
        {
            return;
        }
        if clear_device_experiment && key.starts_with(aether_literal_json::EXPERIMENT_FLAG_PREFIX) {
            self.device_experiments.write_recover().remove(&key);
        }
        let removed = {
            let mut values = self.values.write_recover();
            let had_value = values.remove(&key).is_some();
            // A structured value may live in `evaluated_values` alone.
            let had_evaluated = self.evaluated_values.write_recover().remove(&key).is_some();
            let was_present = had_value || had_evaluated;
            if was_present {
                self.pending_list_deltas.lock_recover().remove(&key);
                self.parsed_json_cache.write_recover().remove(&key);
            }
            was_present
        };
        self.sync_persistent_storage(&key, None);
        if removed {
            self.index_class_override(&key, None);
            self.publish_change(key, String::new());
            self.refresh_entity_bindings();
            self.refresh_derived_bindings();
        }
    }

    /// Whether `key` is a device-synced experiment flag (`sys.experiments.<flag>`)
    /// recorded via [`Self::set_state`].
    pub(crate) fn has_device_experiment(&self, key: &str) -> bool {
        self.device_experiments.read_recover().contains_key(key)
    }

    /// Merges an append of `count` items at `start_index` into the pending
    /// `ListDelta` for `key`.
    pub(crate) fn record_list_append(&self, key: &str, start_index: usize, count: usize) {
        let mut deltas = self.pending_list_deltas.lock_recover();
        match deltas.get_mut(key) {
            Some(ListDelta::Appended { count: prev_count, .. }) => {
                *prev_count += count;
            }
            None => {
                deltas.insert(key.to_string(), ListDelta::Appended { start_index, count });
            }
        }
    }

    /// Republishes `key` (an `EntitySet` id) under a fresh version token so
    /// listeners and repeaters observe a change whose data lives outside
    /// `self.values`.
    pub(crate) fn bump_structured_key(&self, key: String) {
        let seq = self.eval_version_seq.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tok = format!("{EVAL_VERSION_TOKEN_PREFIX}{seq}");
        self.values.write_recover().insert(key.clone(), tok.clone());
        self.evaluated_values.write_recover().remove(&key);
        self.parsed_json_cache.write_recover().remove(&key);
        self.publish_change(key, tok);
        self.refresh_derived_bindings();
    }

    pub(crate) fn apply_state_delta_proto_internal(
        &self,
        delta: &ProtoStateDelta,
        gate_source: Option<StateWriteSource>,
        is_trusted: bool,
    ) -> u32 {
        self.apply_state_delta_with_optional_arc(delta, None, gate_source, is_trusted)
    }

    pub(crate) fn apply_state_delta_arc_internal(
        &self,
        delta: &std::sync::Arc<ProtoStateDelta>,
        gate_source: Option<StateWriteSource>,
        is_trusted: bool,
    ) -> u32 {
        self.apply_state_delta_with_optional_arc(delta, Some(delta), gate_source, is_trusted)
    }

    pub(crate) fn apply_state_delta_with_optional_arc(
        &self,
        delta: &ProtoStateDelta,
        delta_arc: Option<&std::sync::Arc<ProtoStateDelta>>,
        gate_source: Option<StateWriteSource>,
        is_trusted: bool,
    ) -> u32 {
        enum PendingSetDeltaOp {
            Clear,
            Append { start_index: usize, count: usize },
            ClearThenAppend { start_index: usize, count: usize },
        }

        let was_batching = self.batching.load(std::sync::atomic::Ordering::SeqCst);
        if !was_batching {
            self.begin_batch();
        }
        let untrusted_response =
            !is_trusted && gate_source == Some(StateWriteSource::ServerResponse);
        if let Some(arc) = delta_arc {
            if !untrusted_response {
                if let Some((op_count, dirty_sets)) =
                    self.entity_arena().read_recover().can_skip_idempotent_delta(arc)
                {
                    if !dirty_sets.is_empty() {
                        let mut deltas = self.pending_list_deltas.lock_recover();
                        for sid in &dirty_sets {
                            deltas.remove(sid);
                        }
                        drop(deltas);
                        for sid in dirty_sets {
                            self.bump_structured_key(sid);
                        }
                    }
                    self.refresh_entity_bindings();
                    self.refresh_derived_bindings();
                    if !was_batching {
                        self.commit_batch();
                    }
                    return op_count;
                }
            }
        }
        let mut applied = 0u32;
        let mut arena_guard: Option<std::sync::RwLockWriteGuard<'_, entity_arena::EntityArena>> =
            None;
        let mut dirty_set_order: Vec<entity_arena::SetId> = Vec::new();
        let mut dirty_set_ops: Vec<Option<PendingSetDeltaOp>> = Vec::new();
        let op_count = delta.operations().len();
        let mut all_idempotent_arena_replace =
            delta_arc.is_some() && !untrusted_response && op_count > 0;

        for (op_idx, op) in delta.operations().iter().enumerate() {
            if op.has_command_key() {
                all_idempotent_arena_replace = false;
                if untrusted_response {
                    aether_warn!("Dropped command-table op from an untrusted server response");
                    continue;
                }
                if self.apply_command_key_op(op) {
                    applied = applied.saturating_add(1);
                }
                continue;
            }
            if !op.set_id().is_empty() {
                if untrusted_response {
                    aether_warn!("Dropped EntitySet op from an untrusted server response");
                    all_idempotent_arena_replace = false;
                    continue;
                }
                let sid_str = op.set_id().to_str().unwrap_or_default();
                if sid_str.is_empty() {
                    all_idempotent_arena_replace = false;
                    continue;
                }
                if op.op() != layout_rust_proto::PatchOpType::PatchOpReplace {
                    all_idempotent_arena_replace = false;
                }
                let is_add = op.op() == layout_rust_proto::PatchOpType::PatchOpAdd;
                let arena = arena_guard.get_or_insert_with(|| {
                    let mut g = self.entity_arena().write_recover();
                    if op_count > 64 {
                        g.reserve_entities(op_count);
                    }
                    g
                });
                let old_len = arena.get_set(sid_str).map_or(0, |s| s.item_ids.len());
                let _ = arena.apply_patch_op(op);
                let new_len = arena.get_set(sid_str).map_or(0, |s| s.item_ids.len());
                let sid = arena.intern_set_id(sid_str);
                let idx = sid.0 as usize;
                if idx >= dirty_set_ops.len() {
                    dirty_set_ops.resize_with(idx + 1, || None);
                }
                if dirty_set_ops[idx].is_none() {
                    dirty_set_order.push(sid);
                }
                if is_add && new_len > old_len {
                    let added = new_len - old_len;
                    match dirty_set_ops[idx].as_mut() {
                        Some(PendingSetDeltaOp::Append { count, .. })
                        | Some(PendingSetDeltaOp::ClearThenAppend { count, .. }) => {
                            *count += added;
                        }
                        Some(PendingSetDeltaOp::Clear) => {
                            dirty_set_ops[idx] = Some(PendingSetDeltaOp::ClearThenAppend {
                                start_index: old_len,
                                count: added,
                            });
                        }
                        None => {
                            dirty_set_ops[idx] = Some(PendingSetDeltaOp::Append {
                                start_index: old_len,
                                count: added,
                            });
                        }
                    }
                } else {
                    dirty_set_ops[idx] = Some(PendingSetDeltaOp::Clear);
                }
                applied = applied.saturating_add(1);
                continue;
            }

            if !op.entity_id().is_empty() || !op.entity_type().is_empty() {
                if untrusted_response {
                    aether_warn!("Dropped entity op from an untrusted server response");
                    all_idempotent_arena_replace = false;
                    continue;
                }
                let (entity_type, id, eid) =
                    match entity_arena::EntityArena::op_entity_key_parts(&op) {
                        Ok(parts) => parts,
                        Err(e) => {
                            aether_warn!("Rejected entity op: {}", e);
                            all_idempotent_arena_replace = false;
                            continue;
                        }
                    };
                if op.op() != layout_rust_proto::PatchOpType::PatchOpReplace
                    || op.entity_properties().is_empty()
                    || !op.entity_proto().is_empty()
                    || !op.entity_proto_type().is_empty()
                {
                    all_idempotent_arena_replace = false;
                }
                let arena = arena_guard.get_or_insert_with(|| {
                    let mut g = self.entity_arena().write_recover();
                    if op_count > 64 {
                        g.reserve_entities(op_count);
                    }
                    g
                });
                let key_parts = Some((entity_type, id, eid.as_str()));
                if let Some(arc) = delta_arc {
                    let _ = arena.apply_patch_op_from_arc_with_key(arc, op_idx, op, key_parts);
                } else {
                    let _ = arena.apply_patch_op_with_key(op, key_parts);
                }
                if let Some(sets) = arena.sets_containing_ids(&eid) {
                    sets.for_each(|sid| {
                        let idx = sid.0 as usize;
                        if idx >= dirty_set_ops.len() {
                            dirty_set_ops.resize_with(idx + 1, || None);
                        }
                        if dirty_set_ops[idx].is_none() {
                            dirty_set_order.push(sid);
                        }
                        dirty_set_ops[idx] = Some(PendingSetDeltaOp::Clear);
                    });
                }
                applied = applied.saturating_add(1);
                continue;
            }

            all_idempotent_arena_replace = false;
            if self.apply_single_patch_op(op, gate_source, is_trusted) {
                applied = applied.saturating_add(1);
            }
        }

        let mut resolved_dirty_sets: Vec<(String, PendingSetDeltaOp)> =
            Vec::with_capacity(dirty_set_order.len());
        if let Some(arena) = arena_guard.as_mut() {
            for &sid in &dirty_set_order {
                if let (Some(name), Some(op_kind)) = (
                    arena.set_name(sid),
                    dirty_set_ops.get_mut(sid.0 as usize).and_then(Option::take),
                ) {
                    resolved_dirty_sets.push((name.to_string(), op_kind));
                }
            }
            if all_idempotent_arena_replace {
                if let Some(arc) = delta_arc {
                    let dirty_names: Vec<String> =
                        resolved_dirty_sets.iter().map(|(n, _)| n.clone()).collect();
                    arena.record_idempotent_delta(arc, applied, &dirty_names);
                }
            }
        }

        drop(arena_guard);

        for (sid, op_kind) in resolved_dirty_sets {
            match op_kind {
                PendingSetDeltaOp::Clear => {
                    self.pending_list_deltas.lock_recover().remove(&sid);
                }
                PendingSetDeltaOp::Append { start_index, count } => {
                    self.record_list_append(&sid, start_index, count);
                }
                PendingSetDeltaOp::ClearThenAppend { start_index, count } => {
                    let mut deltas = self.pending_list_deltas.lock_recover();
                    deltas.insert(sid.clone(), ListDelta::Appended { start_index, count });
                }
            }
            self.bump_structured_key(sid);
        }

        self.refresh_entity_bindings();
        self.refresh_derived_bindings();
        if !was_batching {
            self.commit_batch();
        }
        applied
    }

    pub(crate) fn apply_json_response_internal(
        &self,
        body: &str,
        source: StateWriteSource,
        is_trusted: bool,
    ) -> Result<u32, String> {
        let root: serde_json::Value =
            serde_json::from_str(body).map_err(|e| format!("invalid JSON response: {e}"))?;
        let has_tree_envelope = match &root {
            serde_json::Value::Object(map) => entity_arena::has_tree_patches_envelope(map),
            _ => false,
        };
        let delta = match &root {
            serde_json::Value::Object(map) => map
                .get("state_delta")
                .or_else(|| map.get("stateDelta"))
                .or_else(|| (!has_tree_envelope).then_some(&root)),
            serde_json::Value::Array(_) => Some(&root),
            _ => return Err("JSON response is neither an object nor an array".to_string()),
        };

        let operations = match delta {
            Some(serde_json::Value::Array(ops)) => Some(ops),
            Some(serde_json::Value::Object(map)) => {
                map.get("operations").and_then(|o| o.as_array())
            }
            _ => None,
        };

        let mut applied = 0u32;
        if let Some(ops) = operations {
            for op in ops {
                let Some(op_obj) = op.as_object() else { continue };
                if op_obj.contains_key("set_id")
                    || op_obj.contains_key("entity_id")
                    || op_obj.contains_key("entity_type")
                {
                    let mut proto_op = layout_rust_proto::StatePatchOperation::new();
                    let verb = op_obj.get("op").and_then(|v| v.as_str()).unwrap_or("replace");
                    if verb.eq_ignore_ascii_case("add") || verb.eq_ignore_ascii_case("patch_op_add")
                    {
                        proto_op.set_op(layout_rust_proto::PatchOpType::PatchOpAdd);
                    } else if verb.eq_ignore_ascii_case("remove")
                        || verb.eq_ignore_ascii_case("patch_op_remove")
                    {
                        proto_op.set_op(layout_rust_proto::PatchOpType::PatchOpRemove);
                    } else if verb.eq_ignore_ascii_case("move")
                        || verb.eq_ignore_ascii_case("patch_op_move")
                    {
                        proto_op.set_op(layout_rust_proto::PatchOpType::PatchOpMove);
                    } else {
                        proto_op.set_op(layout_rust_proto::PatchOpType::PatchOpReplace);
                    }
                    if let Some(sid) = op_obj.get("set_id").and_then(|v| v.as_str()) {
                        proto_op.set_set_id(sid);
                    }
                    if let Some(etype) = op_obj.get("entity_type").and_then(|v| v.as_str()) {
                        proto_op.set_entity_type(etype);
                    }
                    if let Some(eid) = op_obj.get("entity_id").and_then(|v| v.as_str()) {
                        proto_op.set_entity_id(eid);
                    }
                    if let Some(p) = op_obj.get("path").and_then(|v| v.as_str()) {
                        proto_op.set_path(p);
                    }
                    if let Some(fp) = op_obj.get("from_path").and_then(|v| v.as_str()) {
                        proto_op.set_from_path(fp);
                    }
                    if let Some(eids) = op_obj.get("entity_ids").and_then(|v| v.as_array()) {
                        for item in eids {
                            if let Some(s) = item.as_str() {
                                proto_op.entity_ids_mut().push(s);
                            }
                        }
                    } else if op_obj.contains_key("set_id") {
                        if let Some(arr) = op_obj.get("value").and_then(|v| v.as_array()) {
                            for item in arr {
                                if let Some(s) = item.as_str() {
                                    proto_op.entity_ids_mut().push(s);
                                }
                            }
                        }
                    }
                    if let Some(props) = op_obj.get("entity_properties").and_then(|v| v.as_object())
                    {
                        for (k, v) in props {
                            let ev = ast_evaluator::EvaluatedValue::from_json(v);
                            proto_op
                                .entity_properties_mut()
                                .insert(k.as_str(), entity_arena::evaluated_to_literal_value(&ev));
                        }
                    } else if (op_obj.contains_key("entity_id")
                        || op_obj.contains_key("entity_type"))
                        && !op_obj.contains_key("path")
                    {
                        // A whole-entity write may carry its fields as an object
                        // `value`; a field write (`path`) keeps `value` as the
                        // field's value, which the arena reads from `value`.
                        if let Some(props) = op_obj.get("value").and_then(|v| v.as_object()) {
                            for (k, v) in props {
                                let ev = ast_evaluator::EvaluatedValue::from_json(v);
                                proto_op.entity_properties_mut().insert(
                                    k.as_str(),
                                    entity_arena::evaluated_to_literal_value(&ev),
                                );
                            }
                        }
                    }
                    if let Some(val) = op_obj.get("value") {
                        let ev = ast_evaluator::EvaluatedValue::from_json(val);
                        proto_op.set_value(entity_arena::evaluated_to_literal_value(&ev));
                    }
                    if self.apply_single_patch_op(proto_op.as_view(), Some(source), is_trusted) {
                        applied = applied.saturating_add(1);
                    }
                    continue;
                }
                if ["session_path", "storage_path"]
                    .iter()
                    .any(|target| op_obj.contains_key(*target))
                {
                    continue;
                }
                let verb = op_obj.get("op").and_then(|v| v.as_str()).unwrap_or("replace");
                let Some(path) = op_obj
                    .get("state_path")
                    .or_else(|| op_obj.get("path"))
                    .and_then(|p| p.as_str())
                else {
                    continue;
                };
                let key = path.trim_start_matches('/');
                let key = key.strip_prefix("state.").unwrap_or(key);
                if key.is_empty() {
                    continue;
                }
                if verb.eq_ignore_ascii_case("add") || verb.eq_ignore_ascii_case("patch_op_add") {
                    let val = op_obj.get("value").unwrap_or(&serde_json::Value::Null);
                    let ev = ast_evaluator::EvaluatedValue::from_json(val);
                    if self
                        .write_gated_evaluated_state(key.to_string(), ev, true, source, is_trusted)
                        .is_some()
                    {
                        applied = applied.saturating_add(1);
                    }
                } else if verb.eq_ignore_ascii_case("replace")
                    || verb.eq_ignore_ascii_case("patch_op_replace")
                {
                    let val = op_obj.get("value").unwrap_or(&serde_json::Value::Null);
                    let ev = ast_evaluator::EvaluatedValue::from_json(val);
                    if self
                        .write_gated_evaluated_state(key.to_string(), ev, false, source, is_trusted)
                        .is_some()
                    {
                        applied = applied.saturating_add(1);
                    }
                } else if verb.eq_ignore_ascii_case("remove")
                    || verb.eq_ignore_ascii_case("patch_op_remove")
                {
                    let Some(effective) = gated_state_key_str(key, is_trusted, source) else {
                        aether_warn!("StateWriteGate rejected key '{}' from {:?}", key, source);
                        continue;
                    };
                    let val = op_obj.get("value").unwrap_or(&serde_json::Value::Null);
                    self.remove_state_value(
                        effective,
                        &ast_evaluator::EvaluatedValue::from_json(val),
                    );
                    applied = applied.saturating_add(1);
                }
            }
        } else if let Some(serde_json::Value::Object(map)) = delta {
            for (raw_key, val) in map {
                let key = raw_key.trim_start_matches('/');
                if key.is_empty() {
                    continue;
                }
                let ev = ast_evaluator::EvaluatedValue::from_json(val);
                if self
                    .write_gated_evaluated_state(key.to_string(), ev, false, source, is_trusted)
                    .is_some()
                {
                    applied = applied.saturating_add(1);
                }
            }
        }
        if let serde_json::Value::Object(map) = &root {
            match entity_arena::decode_tree_patches_from_json_map(map) {
                Ok(Some((patches, route_styles))) => {
                    let patch_count = patches.patches().len() as u32;
                    self.enqueue_tree_patches(patches, route_styles.as_ref().map(|r| r.as_view()));
                    applied = applied.saturating_add(patch_count);
                }
                Ok(None) => {}
                Err(err) if applied == 0 => return Err(err),
                Err(err) => {
                    aether_warn!("Failed to decode tree_patches_proto in JSON response: {}", err);
                }
            }
        }
        Ok(applied)
    }

    /// Records a change on the queue (or the open batch) and notifies listeners.
    pub(crate) fn publish_change(&self, key: String, value: String) {
        let watched = !self.watched_paths.read_recover().is_empty();
        if watched {
            let key_for_paths = key.clone();
            self.publish_change_only(key, value);
            self.publish_watched_path_changes(&key_for_paths);
        } else {
            self.publish_change_only(key, value);
        }
    }

    /// Queues (or, outside a batch, delivers) one change, without republishing
    /// the watched paths under `key`.
    fn publish_change_only(&self, key: String, value: String) {
        if self.refreshing_derived_bindings.load(std::sync::atomic::Ordering::Acquire) {
            let mut dirty = self.dirty_derived_keys.lock_recover();
            if !dirty.contains(&key) {
                dirty.push(key.clone());
            }
        }
        if self.batching.load(std::sync::atomic::Ordering::SeqCst) {
            self.batched_changes.lock_recover().push(StateChange { key, value });
            return;
        }
        self.change_queue.push(StateChange { key: key.clone(), value: value.clone() });
        for listener in self.listener_snapshot().iter() {
            listener.on_state_changed(&key, &value);
        }
    }

    /// Copies the listener list so callbacks run with the mutex released.
    pub(crate) fn listener_snapshot(
        &self,
    ) -> Vec<std::sync::Arc<dyn StateChangeListener + Send + Sync>> {
        self.listeners.lock_recover().clone()
    }

    /// Mirrors a write (`Some(value)`) or removal (`None`) of `key` into the
    /// class-override index. Only `"true"`/`"false"` values are overrides;
    /// any other value, like a removal, clears the entry.
    pub(crate) fn index_class_override(&self, key: &str, value: Option<&str>) {
        let Some((node, class)) = class_override_key(key) else {
            return;
        };
        let mut index = self.class_overrides.write_recover();
        match value {
            Some("true") | Some("false") => {
                index
                    .entry(node.to_string())
                    .or_default()
                    .insert(class.to_string(), value == Some("true"));
            }
            _ => {
                if let Some(classes) = index.get_mut(node) {
                    classes.remove(class);
                    if classes.is_empty() {
                        index.remove(node);
                    }
                }
            }
        }
    }

    /// The `class.<node_id>.<class>` overrides currently set for `node_id`,
    /// in class-name order: `true` adds the class, `false` removes it.
    pub(crate) fn class_overrides_for(&self, node_id: &str) -> Vec<(String, bool)> {
        self.class_overrides
            .read_recover()
            .get(node_id)
            .map(|classes| classes.iter().map(|(class, on)| (class.clone(), *on)).collect())
            .unwrap_or_default()
    }

    pub(crate) fn has_class_overrides_for(&self, node_id: &str) -> bool {
        self.class_overrides.read_recover().contains_key(node_id)
    }
}

impl StateStore {
    pub fn register_listener(&self, listener: Box<dyn StateChangeListener + Send + Sync>) {
        let mut listeners = self.listeners.lock_recover();
        listeners.push(std::sync::Arc::from(listener));
    }

    pub fn unregister_listeners(&self) {
        let mut listeners = self.listeners.lock_recover();
        listeners.clear();
    }

    pub fn get_raw_pointer(&self) -> u64 {
        self as *const Self as u64
    }

    /// Returns a detached store seeded with a snapshot of the current values.
    ///
    /// Reads resolve exactly as they would against this store, so an offscreen
    /// evaluation still sees globals like the active theme or signed-in user.
    /// Writes land only in the fork, and no listener is carried over, so
    /// nothing the user is looking at changes and no recomposition is
    /// triggered.
    ///
    /// This is the mechanism that makes speculative work -- prefetching a
    /// route the user has not committed to -- safe to run against real state.
    /// It is deliberately not part of the uniffi surface: it is an internal
    /// evaluation tool, not a client API.
    pub fn fork_detached(&self) -> Self {
        Self {
            module_epoch: std::sync::atomic::AtomicU64::new(0),
            values: std::sync::RwLock::new(self.values.read_recover().clone()),
            evaluated_values: std::sync::RwLock::new(self.evaluated_values.read_recover().clone()),
            pending_list_deltas: Mutex::new(HashMap::new()),
            pending_tree_patches: Mutex::new(Vec::new()),
            eval_version_seq: std::sync::atomic::AtomicU64::new(
                self.eval_version_seq.load(std::sync::atomic::Ordering::Relaxed),
            ),
            resource_specs: Mutex::new(self.resource_specs.lock_recover().clone()),
            resource_last_resolved_urls: Mutex::new(
                self.resource_last_resolved_urls.lock_recover().clone(),
            ),
            parsed_json_cache: std::sync::RwLock::new(
                self.parsed_json_cache.read_recover().clone(),
            ),
            class_overrides: std::sync::RwLock::new(self.class_overrides.read_recover().clone()),
            sandbox_keys: Mutex::new(self.sandbox_keys.lock_recover().clone()),
            device_experiments: std::sync::RwLock::new(
                self.device_experiments.read_recover().clone(),
            ),
            change_queue: SegQueue::new(),
            listeners: Mutex::new(Vec::new()),
            locale_formatter: std::sync::RwLock::new(self.locale_formatter.read_recover().clone()),
            use_default_jni_locale_formatter: std::sync::atomic::AtomicBool::new(
                self.use_default_jni_locale_formatter.load(std::sync::atomic::Ordering::Acquire),
            ),
            locale_generation: std::sync::atomic::AtomicU64::new(
                self.locale_generation.load(std::sync::atomic::Ordering::Relaxed),
            ),
            screen_messages: std::sync::RwLock::new(self.screen_messages.read_recover().clone()),
            batching: std::sync::atomic::AtomicBool::new(false),
            batched_changes: Mutex::new(Vec::new()),
            entity_bindings: Mutex::new(Vec::new()),
            projected_entity_fields: Mutex::new(HashMap::new()),
            refreshing_entity_bindings: std::sync::atomic::AtomicBool::new(false),
            derived_bindings: Mutex::new(Vec::new()),
            written_derived_keys: Mutex::new(std::collections::HashSet::new()),
            refreshing_derived_bindings: std::sync::atomic::AtomicBool::new(false),
            dirty_derived_keys: Mutex::new(Vec::new()),
            command_table: std::sync::RwLock::new(self.command_table.read_recover().clone()),
            // Speculative reads see exactly what the route may read.
            route_untrusted: std::sync::atomic::AtomicBool::new(
                self.route_untrusted.load(std::sync::atomic::Ordering::Acquire),
            ),
            // The fork reads the arena the store reads.
            arena_isolated: self.arena_isolated.clone(),
            isolated_arena: self.isolated_arena.clone(),
            untrusted_arena: self.untrusted_arena.clone(),
            platform: std::sync::atomic::AtomicI32::new(
                self.platform.load(std::sync::atomic::Ordering::Acquire),
            ),
            persistent_storage: std::sync::RwLock::new(None),
            // Speculative forks intentionally omit persistent storage; suppress warnings on them.
            warned_unbound_storage: std::sync::atomic::AtomicBool::new(true),
            active_storage_namespace: std::sync::RwLock::new(
                self.active_storage_namespace.read_recover().clone(),
            ),
            auth_last_known_account: std::sync::RwLock::new(
                self.auth_last_known_account.read_recover().clone(),
            ),
            in_memory_namespace_storage: Mutex::new(HashMap::new()),
            persistent_misses: Mutex::new(std::collections::HashSet::new()),
            notification_tap_deduper: Mutex::new(
                aether_common::notifications::NotificationTapDeduper::new(),
            ),
            // Paths are watched per store: readers of the fork register their own.
            watched_paths: std::sync::RwLock::new(HashMap::new()),
            watched_path_count: std::sync::atomic::AtomicUsize::new(0),
            mcp_app_guest: Mutex::new(
                self.mcp_app_guest
                    .lock_recover()
                    .as_ref()
                    .map(crate::mcp_apps::McpAppGuestContext::fork_without_pending),
            ),
            store_id: crate::state_store::NEXT_STATE_STORE_ID
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            location_epoch: std::sync::atomic::AtomicU64::new(
                self.location_epoch.load(std::sync::atomic::Ordering::Relaxed),
            ),
            host_events: Mutex::default(),
        }
    }

    /// Returns the bound `(LayoutCache, namespace)` for `storage.*` persistence, if any.
    pub(crate) fn persistent_storage(&self) -> Option<(std::sync::Arc<LayoutCache>, String)> {
        self.persistent_storage.read_recover().clone()
    }

    /// Logs a one-time warning when a trusted route writes a top-level `storage.<subkey>`
    /// before persistent storage has been bound via [`StateStore::bind_persistent_storage`].
    fn maybe_warn_unbound_storage(&self, key: &str) {
        if key.strip_prefix("storage.").is_some_and(|subkey| !subkey.is_empty())
            && self.persistent_storage.read_recover().is_none()
            && self.is_route_trusted()
            && !self.warned_unbound_storage.swap(true, std::sync::atomic::Ordering::Relaxed)
        {
            aether_warn!(
                "[StateStore] Writing '{}' without bound persistent storage; value will not persist across restarts. Call bind_persistent_storage before applying routes.",
                key
            );
        }
    }

    /// Writes or removes `key` in the bound persistent storage when `key` is a
    /// top-level `storage.<subkey>` (never `sandbox.storage.*`).
    pub(crate) fn sync_persistent_storage(&self, key: &str, value: Option<&str>) {
        let Some(subkey) = key.strip_prefix("storage.") else {
            return;
        };
        if subkey.is_empty() {
            return;
        }
        let Some((cache, namespace)) = self.persistent_storage() else {
            if value.is_some() {
                self.maybe_warn_unbound_storage(key);
            }
            return;
        };
        let result = match value {
            Some(v) => {
                self.persistent_misses.lock_recover().remove(key);
                cache.db_set_item(namespace, subkey.to_string(), v.to_string(), None)
            }
            None => {
                self.persistent_misses.lock_recover().insert(key.to_string());
                cache.db_remove_item(namespace, subkey.to_string())
            }
        };
        // The in-memory value stands either way; a failed write (a full namespace quota, most
        // likely) only means it will not survive a restart, which the developer should hear of.
        if let Err(e) = result {
            aether_warn!("[StateStore] Could not persist '{}': {:?}", key, e);
        }
    }

    /// Whether writes to `key` are persisted: a top-level `storage.<subkey>` on a store bound
    /// with [`StateStore::bind_persistent_storage`]. Lets callers skip serializing a structured
    /// value that would be thrown away.
    pub(crate) fn persists_key(&self, key: &str) -> bool {
        key.strip_prefix("storage.").is_some_and(|subkey| !subkey.is_empty())
            && self.persistent_storage.read_recover().is_some()
    }

    /// Lazily loads a top-level `storage.<subkey>` from the bound persistent
    /// storage into `self.values` / `self.evaluated_values` if not already in
    /// memory. Returns the in-memory raw string value (or structured version
    /// token) if one was loaded from SQLite.
    ///
    /// A key found missing is remembered (`persistent_misses`), so a binding
    /// that reads an unset `storage.*` key on every evaluation does not query
    /// the platform database each time. Writes through this store keep that
    /// record current.
    pub(crate) fn load_persistent_storage_if_missing(&self, key: &str) -> Option<String> {
        let subkey = key.strip_prefix("storage.")?;
        if subkey.is_empty() {
            return None;
        }
        let (cache, namespace) = self.persistent_storage()?;
        if self.persistent_misses.lock_recover().contains(key) {
            return None;
        }
        let Some(raw) = cache.db_get_item(namespace, subkey.to_string()) else {
            self.persistent_misses.lock_recover().insert(key.to_string());
            return None;
        };
        let ev = std::sync::Arc::new(ast_evaluator::decode_state_value(raw.clone()));
        let is_structured = matches!(
            *ev,
            ast_evaluator::EvaluatedValue::Array(_) | ast_evaluator::EvaluatedValue::Object(_)
        );
        let mut values = self.values.write_recover();
        let mut eval_map = self.evaluated_values.write_recover();
        if values.contains_key(key) || eval_map.contains_key(key) {
            return values.get(key).cloned();
        }
        let stored_val = if is_structured {
            let seq = self.eval_version_seq.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            format!("{EVAL_VERSION_TOKEN_PREFIX}{seq}")
        } else {
            raw
        };
        values.insert(key.to_string(), stored_val.clone());
        eval_map.insert(key.to_string(), ev);
        Some(stored_val)
    }

    /// Returns the strongly-typed [`aether_style_kv::Platform`] enum stored on this store.
    pub fn get_platform(&self) -> aether_style_kv::Platform {
        aether_style_kv::Platform::try_from(
            self.platform.load(std::sync::atomic::Ordering::Acquire),
        )
        .unwrap_or(aether_style_kv::Platform::Unspecified)
    }

    /// Replaces the screen's command table (`UIScreen.command_table`), each
    /// value a serialized `CommandList`.
    pub(crate) fn set_command_table(&self, table: HashMap<String, Vec<u8>>) {
        *self.command_table.write_recover() = table;
    }

    /// The serialized `CommandList` stored under `key`, if any.
    pub fn command_list_bytes(&self, key: &str) -> Option<Vec<u8>> {
        self.command_table.read_recover().get(key).cloned()
    }

    /// Applies one `StatePatchOperation` that targets `command_key`: REMOVE
    /// deletes the entry; any other op stores `commands` under the key.
    pub(crate) fn apply_command_key_op(
        &self,
        op: layout_rust_proto::StatePatchOperationView<'_>,
    ) -> bool {
        let key = op.command_key().to_str().unwrap_or_default().to_string();
        if key.is_empty() {
            return false;
        }
        let mut table = self.command_table.write_recover();
        if op.op() == layout_rust_proto::PatchOpType::PatchOpRemove {
            table.remove(&key);
        } else {
            // STATE_SEMANTICS.md §8: a server-sent command carries fixed values
            // only; one with an expression anywhere is dropped whole, as on the
            // web.
            let mut kept = layout_rust_proto::CommandList::new();
            for cmd in op.commands().commands() {
                if crate::server_commands::is_fixed_value_command(cmd) {
                    kept.commands_mut().push(cmd.to_owned());
                } else {
                    aether_warn!(
                        "command_key '{}': dropped a server-sent command that carries an \
                         expression; server-sent commands take fixed values only",
                        key
                    );
                }
            }
            let bytes = ::protobuf::Serialize::serialize(&kept).unwrap_or_default();
            table.insert(key, bytes);
        }
        true
    }

    /// The commands an evaluated `Action.commands_ref` names, in the cursor
    /// layout of `cursor_codec::write_command_list`.
    ///
    /// `value` is a command-table key or a list whose elements are keys or
    /// (nested) lists; the referenced lists run in order. Null, empty and
    /// non-string values contribute nothing, and an unknown key is logged and
    /// skipped, so a missing entry never fails the action.
    pub(crate) fn command_list_cursor_for(&self, value: &ast_evaluator::EvaluatedValue) -> Vec<u8> {
        use protobuf::Parse;
        let mut keys = Vec::new();
        collect_command_keys(value, &mut keys);
        let mut commands: Vec<layout_rust_proto::Command> = Vec::new();
        {
            let table = self.command_table.read_recover();
            for key in keys {
                let Some(bytes) = table.get(&key) else {
                    aether_warn!("commands_ref: no command list under key '{}'", key);
                    continue;
                };
                if let Ok(list) = <layout_rust_proto::CommandList as Parse>::parse(bytes) {
                    commands.extend(list.commands().iter().map(|c| c.to_owned()));
                }
            }
        }
        let mut out = Vec::new();
        cursor_codec::write_i32(&mut out, commands.len() as i32);
        for c in &commands {
            cursor_codec::write_command(&mut out, c.as_view());
        }
        out
    }

    /// Replaces the active screen's localized message table (`UIScreen.messages`).
    pub fn set_screen_messages(
        &self,
        messages: std::collections::BTreeMap<String, aether_common::i18n_message::I18nMessage>,
    ) {
        *self.screen_messages.write_recover() = std::sync::Arc::new(messages);
    }

    pub(crate) fn set_screen_messages_arc(
        &self,
        messages: std::sync::Arc<
            std::collections::BTreeMap<String, aether_common::i18n_message::I18nMessage>,
        >,
    ) {
        *self.screen_messages.write_recover() = messages;
    }

    pub(crate) fn enable_default_jni_locale_formatter(&self) {
        self.use_default_jni_locale_formatter.store(true, std::sync::atomic::Ordering::Release);
    }

    pub(crate) fn set_locale_formatter_arc(
        &self,
        formatter: std::sync::Arc<dyn AetherLocaleFormatter>,
    ) {
        self.use_default_jni_locale_formatter.store(false, std::sync::atomic::Ordering::Release);
        *self.locale_formatter.write_recover() = Some(formatter);
        self.locale_generation.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    /// Batch-ingests pre-decoded initial state entries `(key, str_val, evaluated_val,
    /// is_structured)` into `self` under a single lock acquisition per map, preserving exact
    /// `set_evaluated_state` semantics (`values`, `evaluated_values`, `class_overrides`,
    /// `change_queue`, and `listeners`).
    pub(crate) fn seed_initial_state_batch(
        &self,
        entries: &[(String, String, std::sync::Arc<ast_evaluator::EvaluatedValue>, bool)],
    ) {
        if entries.is_empty() {
            return;
        }
        let is_trusted = self.is_route_trusted();
        let gated_entries: Vec<(
            String,
            &str,
            &std::sync::Arc<ast_evaluator::EvaluatedValue>,
            bool,
        )> = entries
            .iter()
            .filter_map(|(raw_key, str_val, ev, is_structured)| {
                let key = crate::gated_state_key_str(
                    raw_key,
                    is_trusted,
                    crate::StateWriteSource::LayoutCommand,
                )?;
                Some((key, str_val.as_str(), ev, *is_structured))
            })
            .collect();
        if gated_entries.is_empty() {
            return;
        }
        if self.persistent_storage().is_some() {
            for (key, _, _, _) in &gated_entries {
                if key.starts_with("storage.") {
                    let _ = self.load_persistent_storage_if_missing(key);
                }
            }
        }
        let active_sandbox_keys: std::collections::HashSet<String> = if is_trusted {
            std::collections::HashSet::new()
        } else {
            self.sandbox_keys.lock_recover().clone()
        };
        let mut published: Vec<(String, String)> = Vec::with_capacity(gated_entries.len());
        let mut sandbox_written: Vec<String> = Vec::new();
        {
            let device_exps = self.device_experiments.read_recover();
            let mut values = self.values.write_recover();
            let mut eval_map = self.evaluated_values.write_recover();
            let mut deltas = self.pending_list_deltas.lock_recover();
            let mut json_cache = self.parsed_json_cache.write_recover();
            values.reserve(gated_entries.len());
            eval_map.reserve(gated_entries.len());
            for (key, str_val, ev, is_structured) in gated_entries {
                let already_seeded_storage = if key.starts_with("session.")
                    || key.starts_with("storage.")
                {
                    values.contains_key(&key) || eval_map.contains_key(&key)
                } else if key.starts_with("sandbox.session.") || key.starts_with("sandbox.storage.")
                {
                    // `purge_sandbox_state()` clears sandbox keys to `""` tombstones and drains
                    // `sandbox_keys`; check active membership so a revisited untrusted route
                    // re-seeds its defaults instead of sticking at `""`.
                    active_sandbox_keys.contains(&key)
                } else {
                    false
                };
                if already_seeded_storage
                    || (key.starts_with(aether_literal_json::EXPERIMENT_FLAG_PREFIX)
                        && device_exps.contains_key(&key))
                {
                    continue;
                }
                if !is_trusted && key.starts_with(aether_common::constants::SECURITY_SANDBOX_PREFIX)
                {
                    sandbox_written.push(key.clone());
                }
                if is_structured {
                    if eval_map.get(&key).is_some_and(|prev| **prev == **ev) {
                        continue;
                    }
                    let seq =
                        self.eval_version_seq.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let tok = format!("{EVAL_VERSION_TOKEN_PREFIX}{seq}");
                    values.insert(key.clone(), tok.clone());
                    eval_map.insert(key.clone(), std::sync::Arc::clone(ev));
                    deltas.remove(&key);
                    json_cache.remove(&key);
                    published.push((key, tok));
                } else {
                    if values.get(&key).is_some_and(|prev| prev == str_val)
                        && eval_map.get(&key).is_some_and(|prev| **prev == **ev)
                    {
                        continue;
                    }
                    values.insert(key.clone(), str_val.to_string());
                    eval_map.insert(key.clone(), std::sync::Arc::clone(ev));
                    deltas.remove(&key);
                    json_cache.remove(&key);
                    published.push((key, str_val.to_string()));
                }
            }
        }
        for key in sandbox_written {
            self.record_sandbox_key(key);
        }
        for (key, val) in &published {
            if key.starts_with("class.") {
                let class_val = if val.starts_with(EVAL_VERSION_TOKEN_PREFIX) {
                    None
                } else {
                    Some(val.as_str())
                };
                self.index_class_override(key, class_val);
            }
        }
        if self.batching.load(std::sync::atomic::Ordering::SeqCst) {
            let mut batched = self.batched_changes.lock_recover();
            for (key, value) in published {
                batched.push(StateChange { key, value });
            }
        } else {
            let listeners = self.listener_snapshot();
            for (key, value) in published {
                self.change_queue.push(StateChange { key: key.clone(), value: value.clone() });
                for listener in listeners.iter() {
                    listener.on_state_changed(&key, &value);
                }
            }
        }
        self.refresh_entity_bindings();
        self.refresh_derived_bindings();
    }

    /// Computes an order-independent fingerprint of keys in `self.values` that are
    /// NOT overwritten by `overwritten_keys`, combined with locale formatter state.
    pub(crate) fn non_overwritten_fingerprint(
        &self,
        overwritten_keys: &std::collections::HashSet<String>,
    ) -> u64 {
        let mut acc: u64 = 0x9e37_79b9_7f4a_7c15;
        let has_fmt = u64::from(self.has_locale_formatter());
        acc ^= has_fmt.wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let is_trusted = u64::from(self.is_route_trusted());
        acc ^= is_trusted.wrapping_mul(0x94d0_49bb_1331_11eb);
        let values = self.values.read_recover();
        let eval_map = self.evaluated_values.read_recover();
        let mut count = 0u64;
        for (k, v) in values.iter() {
            if overwritten_keys.contains(k) {
                continue;
            }
            count = count.wrapping_add(1);
            let mut h: u64 = 0xcbf2_9ce4_8422_2325;
            for &b in k.as_bytes() {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0100_0000_01b3);
            }
            h ^= 0xff;
            h = h.wrapping_mul(0x0100_0000_01b3);
            if v.starts_with(EVAL_VERSION_TOKEN_PREFIX) {
                if let Some(ev) = eval_map.get(k) {
                    let s = ev.to_state_string();
                    for &b in s.as_bytes() {
                        h ^= u64::from(b);
                        h = h.wrapping_mul(0x0100_0000_01b3);
                    }
                }
            } else {
                for &b in v.as_bytes() {
                    h ^= u64::from(b);
                    h = h.wrapping_mul(0x0100_0000_01b3);
                }
            }
            // Mix `h` with SplitMix64 before XOR/adding into `acc` so key order does not matter.
            let mut z = h.wrapping_add(0x9e37_79b9_7f4a_7c15);
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^= z >> 31;
            acc = acc.wrapping_add(z);
        }
        acc ^ count.rotate_left(17)
    }

    /// Returns a snapshot of the active screen's localized message table.
    pub fn screen_messages(
        &self,
    ) -> std::collections::BTreeMap<String, aether_common::i18n_message::I18nMessage> {
        (**self.screen_messages.read_recover()).clone()
    }

    /// Returns whether `key` exists in the active screen's localized message table
    /// (normalizing `ns:key` to `ns.key`).
    pub fn has_screen_message(&self, key: &str) -> bool {
        let normalized = aether_common::i18n_message::normalize_message_key(key);
        let guard = self.screen_messages.read_recover();
        if guard.contains_key(key) || guard.contains_key(&normalized) {
            return true;
        }
        drop(guard);
        if let Some(raw_json) = self.get_state("__i18n_messages".to_string()) {
            if let Ok(parsed) = serde_json::from_str::<
                std::collections::BTreeMap<String, aether_common::i18n_message::I18nMessage>,
            >(&raw_json)
            {
                return parsed.contains_key(key) || parsed.contains_key(&normalized);
            }
        }
        false
    }

    /// Resolves the active message locale (`sys.locale`, falling back to
    /// `sys.deviceLocale`, the host formatter's `current_locale()`, and `"en-US"`).
    pub(crate) fn resolve_message_locale(&self) -> String {
        if let Some(sys_loc) = self
            .get_state(aether_common::constants::KEY_SYS_LOCALE.to_string())
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return sys_loc.to_string();
        }
        self.resolve_formatting_locale(None)
    }

    /// Formats a catalog message by `key` with `params` against the active screen's
    /// `UIScreen.messages` table and `sys.locale` (or an explicit `lng` / `locale`
    /// param, matching the web runtime and SSR).
    pub fn format_message(
        &self,
        key: &str,
        params: &std::collections::BTreeMap<String, String>,
    ) -> String {
        let explicit_locale = params
            .get("lng")
            .or_else(|| params.get("locale"))
            .map(|s| s.trim())
            .filter(|s| !s.is_empty());
        let locale = match explicit_locale {
            Some(loc) => loc.replace('_', "-"),
            None => self.resolve_message_locale(),
        };
        let mut messages = std::sync::Arc::clone(&self.screen_messages.read_recover());
        if messages.is_empty() {
            if let Some(raw_json) = self.get_state("__i18n_messages".to_string()) {
                if let Ok(parsed) = serde_json::from_str::<
                    std::collections::BTreeMap<String, aether_common::i18n_message::I18nMessage>,
                >(&raw_json)
                {
                    messages = std::sync::Arc::new(parsed);
                }
            }
        }
        aether_common::i18n_message::resolve_and_format_message(
            &messages, key, params, &locale, self,
        )
    }

    /// Returns the rich-text runs of `formatMessage(key, params)` as a JSON
    /// array (`[{"tag":"b","start":9,"length":5}]`, UTF-16 offsets into the
    /// formatted text). Renderers map each tag through the node's
    /// `rich_text_components` onto a `StyledRun`.
    pub fn format_message_runs(
        &self,
        key: &str,
        params: &std::collections::BTreeMap<String, String>,
    ) -> String {
        let explicit_locale = params
            .get("lng")
            .or_else(|| params.get("locale"))
            .map(|s| s.trim())
            .filter(|s| !s.is_empty());
        let locale = match explicit_locale {
            Some(loc) => loc.replace('_', "-"),
            None => self.resolve_message_locale(),
        };
        let mut messages = std::sync::Arc::clone(&self.screen_messages.read_recover());
        if messages.is_empty() {
            if let Some(raw_json) = self.get_state("__i18n_messages".to_string()) {
                if let Ok(parsed) = serde_json::from_str::<
                    std::collections::BTreeMap<String, aether_common::i18n_message::I18nMessage>,
                >(&raw_json)
                {
                    messages = std::sync::Arc::new(parsed);
                }
            }
        }
        let (_, runs) = aether_common::i18n_message::resolve_and_format_message_rich(
            &messages, key, params, &locale, self,
        );
        aether_common::i18n_message::rich_runs_to_json(&runs)
    }

    /// Resolves the effective BCP-47 locale for `formatNumber` / `formatDateTime`:
    /// an explicit non-empty `locale` option wins, followed by `sys.deviceLocale`,
    /// `sys.locale`, the registered host formatter's `current_locale()`, and finally
    /// `"en-US"`.
    pub(crate) fn resolve_formatting_locale(&self, explicit_locale: Option<&str>) -> String {
        if let Some(loc) = explicit_locale.map(str::trim).filter(|s| !s.is_empty()) {
            return loc.to_string();
        }
        if let Some(dev) = self
            .get_state(aether_common::constants::KEY_SYS_DEVICE_LOCALE.to_string())
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return dev.to_string();
        }
        if let Some(sys_loc) = self
            .get_state("sys.locale".to_string())
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return sys_loc.to_string();
        }
        let fmt_opt = self.locale_formatter_arc();
        if let Some(fmt) = fmt_opt {
            let cur = fmt.current_locale();
            let trimmed = cur.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
        "en-US".to_string()
    }

    /// Formats `value` using the registered host [`AetherLocaleFormatter`] (with
    /// `options.locale` populated from [`Self::resolve_formatting_locale`]), or
    /// falls back to the deterministic pure-Rust `en-US` implementation when no
    /// host formatter is installed.
    pub(crate) fn format_number(
        &self,
        value: f64,
        mut options: aether_common::number_format::NumberFormatOptions,
    ) -> String {
        options.normalize();
        let resolved_locale = self.resolve_formatting_locale(options.locale.as_deref());
        options.locale = Some(resolved_locale);
        let fmt_opt = self.locale_formatter_arc();
        if let Some(fmt) = fmt_opt {
            return fmt.format_number(value, options.into());
        }
        aether_common::number_format::format_number_fallback(value, &options)
    }

    /// Formats `epoch_ms` using the registered host [`AetherLocaleFormatter`] (with
    /// `options.locale` populated from [`Self::resolve_formatting_locale`]), or
    /// falls back to the deterministic pure-Rust `en-US` implementation when no
    /// host formatter is installed, when `options.preset` is `"iso"` (UTC ISO-8601),
    /// or when the host formatter returns an empty string.
    pub(crate) fn format_date_time(
        &self,
        epoch_ms: f64,
        mut options: aether_common::number_format::DateTimeFormatOptions,
    ) -> String {
        if options.preset.as_deref() == Some("iso") {
            return ast_evaluator::format_epoch_ms_with_options(epoch_ms as i64, &options);
        }
        let resolved_locale = self.resolve_formatting_locale(options.locale.as_deref());
        options.locale = Some(resolved_locale);
        let fmt_opt = self.locale_formatter_arc();
        if let Some(fmt) = fmt_opt {
            let formatted = fmt.format_date_time(epoch_ms, options.clone().into());
            if !formatted.is_empty() {
                return formatted;
            }
        }
        ast_evaluator::format_epoch_ms_with_options(epoch_ms as i64, &options)
    }

    /// Formats `value` `unit`s relative to now via the host formatter (with
    /// `options.locale` resolved like `formatNumber`), falling back to the `en-US`
    /// formatter when no host is registered, the host returns an empty string, or the
    /// input is one `Intl.RelativeTimeFormat` would reject (non-finite value, unknown
    /// unit), so hosts only ever see valid input.
    pub(crate) fn format_relative_time(
        &self,
        value: f64,
        unit: &str,
        mut options: aether_common::relative_list_format::RelativeTimeFormatOptions,
    ) -> String {
        let resolved_locale = self.resolve_formatting_locale(options.locale.as_deref());
        options.locale = Some(resolved_locale);
        let normalized = aether_common::relative_list_format::normalize_relative_time_unit(unit);
        if let (Some(unit), true) = (normalized, value.is_finite()) {
            if let Some(fmt) = self.locale_formatter_arc() {
                let formatted =
                    fmt.format_relative_time(value, unit.to_string(), options.clone().into());
                if !formatted.is_empty() {
                    return formatted;
                }
            }
        }
        aether_common::relative_list_format::format_relative_time_fallback(value, unit, &options)
    }

    /// Joins `items` into a locale list via the host formatter, falling back to the
    /// `en-US` formatter (see [`Self::format_relative_time`]).
    pub(crate) fn format_list(
        &self,
        items: Vec<String>,
        mut options: aether_common::relative_list_format::ListFormatOptions,
    ) -> String {
        if items.is_empty() {
            return String::new();
        }
        let resolved_locale = self.resolve_formatting_locale(options.locale.as_deref());
        options.locale = Some(resolved_locale);
        if let Some(fmt) = self.locale_formatter_arc() {
            let formatted = fmt.format_list(items.clone(), options.clone().into());
            if !formatted.is_empty() {
                return formatted;
            }
        }
        aether_common::relative_list_format::format_list_fallback(&items, &options)
    }

    /// Returns a cloned `Arc` to the registered host [`AetherLocaleFormatter`], if any.
    pub(crate) fn locale_formatter_arc(&self) -> Option<std::sync::Arc<dyn AetherLocaleFormatter>> {
        if let Some(fmt) = self.locale_formatter.read_recover().clone() {
            return Some(fmt);
        }
        #[cfg(jni)]
        if self.use_default_jni_locale_formatter.load(std::sync::atomic::Ordering::Acquire) {
            if let Some(fmt) = crate::jni_bridge::default_jni_locale_formatter() {
                let mut guard = self.locale_formatter.write_recover();
                if self.use_default_jni_locale_formatter.load(std::sync::atomic::Ordering::Acquire)
                    && guard.is_none()
                {
                    *guard = Some(std::sync::Arc::clone(&fmt));
                }
                return guard.clone();
            }
        }
        None
    }

    /// Reads `key` alongside its cached `serde_json::Value` tree, parsing in
    /// native Rust on first access and reusing the `Arc<serde_json::Value>` on
    /// every subsequent read until `key` is modified.
    pub(crate) fn get_state_structured(
        &self,
        key: &str,
    ) -> Option<(String, Option<std::sync::Arc<serde_json::Value>>)> {
        let in_mem = self.values.read_recover().get(key).cloned();
        let raw_token = in_mem.or_else(|| self.load_persistent_storage_if_missing(key))?;
        // A typed `null` write (a hook seeded null, `setX(null)`) leaves an empty raw
        // string beside its `Null` value; it reads back as null, not as `""`, so a
        // script's `x ?? init` and `x == null` see it as absent.
        if raw_token.is_empty()
            && self
                .evaluated_values
                .read_recover()
                .get(key)
                .is_some_and(|ev| matches!(**ev, ast_evaluator::EvaluatedValue::Null))
        {
            return Some(("null".to_string(), Some(std::sync::Arc::new(serde_json::Value::Null))));
        }
        // A typed string (a compiled seed, a typed write) reads back as that
        // string, never re-decoded from its text: `"{\"a\":1}"`, `"[1,2]"` and
        // `"42"` stay strings for scripts, as they do for bindings and on the
        // web. Text written through the string API carries no such entry
        // (or a decoded non-string one) and is still read by its spelling.
        if let Some(ev) = self.evaluated_values.read_recover().get(key) {
            if let ast_evaluator::EvaluatedValue::String(s) = &**ev {
                if *s == raw_token {
                    let parsed = std::sync::Arc::new(serde_json::Value::String(raw_token.clone()));
                    return Some((raw_token, Some(parsed)));
                }
            }
        }
        if let Some(cached) = self.parsed_json_cache.read_recover().get(key) {
            let resolved_raw = if raw_token.starts_with(EVAL_VERSION_TOKEN_PREFIX) {
                self.get_state(key.to_string()).unwrap_or_default()
            } else {
                raw_token
            };
            return Some((resolved_raw, cached.clone()));
        }
        if raw_token.starts_with(EVAL_VERSION_TOKEN_PREFIX) {
            if let Some(ev) = self.evaluated_values.read_recover().get(key).cloned() {
                let parsed = Some(std::sync::Arc::new(ev.to_json_value()));
                let resolved_raw = ev.to_state_string();
                let values = self.values.read_recover();
                if values.get(key) == Some(&raw_token) {
                    self.parsed_json_cache.write_recover().insert(key.to_string(), parsed.clone());
                }
                return Some((resolved_raw, parsed));
            }
        }
        let parsed =
            serde_json::from_str::<serde_json::Value>(&raw_token).ok().map(std::sync::Arc::new);
        {
            let values = self.values.read_recover();
            if values.get(key) == Some(&raw_token) {
                self.parsed_json_cache.write_recover().insert(key.to_string(), parsed.clone());
            }
        }
        Some((raw_token, parsed))
    }

    /// Appends `chunk` onto `key`'s stored string in place, returning `true` if the value changed.
    /// Rejects read-only keys and avoids storing values prefixed with `EVAL_VERSION_TOKEN_PREFIX`.
    pub(crate) fn append_state_string_changed(&self, key: String, chunk: String) -> bool {
        fn concat_starts_with(prefix: &str, suffix: &str, needle: &str) -> bool {
            let p = prefix.as_bytes();
            let s = suffix.as_bytes();
            let n = needle.as_bytes();
            if p.len().saturating_add(s.len()) < n.len() {
                return false;
            }
            let from_p = p.len().min(n.len());
            p[..from_p] == n[..from_p] && s[..n.len() - from_p] == n[from_p..]
        }
        if chunk.is_empty()
            || crate::auth_state::is_read_only_auth_state_key(&key)
            || crate::notifications_state::is_read_only_notifications_state_key(&key)
            || crate::mcp_apps::is_read_only_mcp_guest_state_key(&key)
        {
            return false;
        }
        if key == "sys.platform" {
            let before = self.get_state(key.clone());
            let mut combined = before.clone().unwrap_or_default();
            combined.push_str(&chunk);
            self.set_state(key.clone(), combined);
            return self.get_state(key) != before;
        }
        if key.starts_with("storage.") && !self.values.read_recover().contains_key(&key) {
            let _ = self.load_persistent_storage_if_missing(&key);
        }
        let new_value = {
            let mut values = self.values.write_recover();
            let snapshot = if let Some(entry) = values.get_mut(&key) {
                if entry.starts_with(EVAL_VERSION_TOKEN_PREFIX) {
                    let current = self
                        .evaluated_values
                        .read_recover()
                        .get(&key)
                        .map(|ev| ev.to_state_string())
                        .unwrap_or_default();
                    if concat_starts_with(&current, &chunk, EVAL_VERSION_TOKEN_PREFIX) {
                        return false;
                    }
                    *entry = current;
                } else if concat_starts_with(entry, &chunk, EVAL_VERSION_TOKEN_PREFIX) {
                    return false;
                }
                entry.push_str(&chunk);
                entry.clone()
            } else {
                if chunk.starts_with(EVAL_VERSION_TOKEN_PREFIX) {
                    return false;
                }
                values.insert(key.clone(), chunk.clone());
                chunk
            };
            self.evaluated_values.write_recover().insert(
                key.clone(),
                std::sync::Arc::new(ast_evaluator::EvaluatedValue::String(snapshot.clone())),
            );
            self.pending_list_deltas.lock_recover().remove(&key);
            self.parsed_json_cache.write_recover().remove(&key);
            snapshot
        };
        if key.starts_with(aether_literal_json::EXPERIMENT_FLAG_PREFIX)
            && key.len() > aether_literal_json::EXPERIMENT_FLAG_PREFIX.len()
        {
            self.device_experiments.write_recover().insert(key.clone(), new_value.clone());
        }
        self.sync_persistent_storage(&key, Some(&new_value));
        self.index_class_override(&key, Some(&new_value));
        self.publish_change(key, new_value);
        self.refresh_entity_bindings();
        self.refresh_derived_bindings();
        true
    }

    /// Has the next request evaluate this store's `script_module` anew: a
    /// layout was applied or route state was reset.
    pub(crate) fn forget_evaluated_module(&self) {
        self.module_epoch.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    /// Writes `value` under `key` while pre-seeding `parsed_json_cache` with an
    /// already-materialized `Arc<serde_json::Value>` (e.g. from an
    /// `AetherNativeView` pass-through write), avoiding a later parse.
    pub(crate) fn set_state_with_parsed(
        &self,
        key: String,
        value: String,
        parsed: Option<std::sync::Arc<serde_json::Value>>,
    ) {
        if value.starts_with(EVAL_VERSION_TOKEN_PREFIX)
            || crate::auth_state::is_read_only_auth_state_key(&key)
            || crate::notifications_state::is_read_only_notifications_state_key(&key)
        {
            return;
        }
        let value = if key == "sys.platform" {
            let p = aether_style_kv::parse_platform_enum(&value)
                .or_else(|| {
                    value
                        .trim()
                        .parse::<i32>()
                        .ok()
                        .and_then(|c| aether_style_kv::Platform::try_from(c).ok())
                })
                .unwrap_or(aether_style_kv::Platform::Unspecified);
            self.platform.store(i32::from(p), std::sync::atomic::Ordering::Release);
            if p != aether_style_kv::Platform::Unspecified {
                aether_style_kv::platform_enum_to_str(p).to_string()
            } else {
                value.trim().to_ascii_lowercase()
            }
        } else {
            value
        };
        {
            let mut values = self.values.write_recover();
            if values.get(&key).is_some_and(|prev| *prev == value) {
                // The same text is the same value unless one is a typed string
                // and the other is not: `0` then `"0"`, or the reverse.
                let evaluated = self.evaluated_values.read_recover().get(&key).cloned();
                let was_string = matches!(
                    evaluated.as_deref(),
                    Some(ast_evaluator::EvaluatedValue::String(s)) if *s == value
                );
                let is_string = matches!(
                    parsed.as_deref(),
                    Some(serde_json::Value::String(s)) if *s == value
                );
                // Text that spells nothing else reads as a string either way,
                // except the empty text of a typed null.
                let plain =
                    !matches!(evaluated.as_deref(), Some(ast_evaluator::EvaluatedValue::Null))
                        && value.parse::<f64>().is_err()
                        && serde_json::from_str::<serde::de::IgnoredAny>(&value).is_err();
                if was_string == is_string || plain {
                    return;
                }
            }
            values.insert(key.clone(), value.clone());
            if key == "sys.platform"
                && matches!(value.as_str(), "ios" | "android" | "macos" | "windows")
            {
                if !values.contains_key("sys.os") {
                    values.insert("sys.os".to_string(), value.clone());
                    self.evaluated_values.write_recover().remove("sys.os");
                }
            }
            if let Some(ref json_arc) = parsed {
                self.evaluated_values.write_recover().insert(
                    key.clone(),
                    std::sync::Arc::new(ast_evaluator::EvaluatedValue::from_json(json_arc)),
                );
            } else {
                self.evaluated_values.write_recover().remove(&key);
            }
            self.pending_list_deltas.lock_recover().remove(&key);
            self.parsed_json_cache.write_recover().insert(key.clone(), parsed);
        }
        self.sync_persistent_storage(&key, Some(&value));
        self.index_class_override(&key, Some(&value));
        self.publish_change(key, value);
        self.refresh_entity_bindings();
        self.refresh_derived_bindings();
    }
}

impl aether_common::i18n_message::I18nValueFormatter for StateStore {
    fn format_number(&self, value: f64, preset: &str, locale: &str) -> String {
        let mut opts = if preset.trim().is_empty() {
            aether_common::number_format::NumberFormatOptions::default()
        } else {
            aether_common::number_format::NumberFormatOptions::from_preset(preset.trim())
        };
        let loc = locale.trim();
        if !loc.is_empty() {
            opts.locale = Some(loc.to_string());
        }
        StateStore::format_number(self, value, opts)
    }

    fn format_date(&self, value: &str, preset: &str, locale: &str) -> String {
        let trimmed = value.trim();
        let epoch_ms = if let Ok(ms) = trimmed.parse::<i64>() {
            ms as f64
        } else if let Ok(f) = trimmed.parse::<f64>() {
            if f.is_finite() {
                f
            } else {
                return trimmed.to_string();
            }
        } else if let Some(ms) = ast_evaluator::parse_iso_date_to_epoch_ms(trimmed) {
            ms as f64
        } else {
            return trimmed.to_string();
        };
        let mut opts =
            aether_common::number_format::DateTimeFormatOptions::from_preset(preset.trim());
        let loc = locale.trim();
        if !loc.is_empty() {
            opts.locale = Some(loc.to_string());
        }
        StateStore::format_date_time(self, epoch_ms, opts)
    }

    fn format_relative_time(&self, value: f64, preset: &str, locale: &str) -> String {
        let (unit, opts) = aether_common::i18n_message::split_relative_time_preset(preset, locale);
        StateStore::format_relative_time(self, value, &unit, opts)
    }

    fn format_list(&self, items: &[String], preset: &str, locale: &str) -> String {
        let opts = aether_common::i18n_message::list_preset_options(preset, locale);
        StateStore::format_list(self, items.to_vec(), opts)
    }
}
