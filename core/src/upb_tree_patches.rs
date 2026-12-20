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

//! Expression state dependency extraction and incremental `TreePatch` application.

use super::*;

pub(crate) fn extract_select_path(
    node: ProtoExprView<'_>,
    fields: &mut Vec<String>,
) -> Option<String> {
    match node.expr_kind() {
        ExprKindOneof::IdentExpr(id) => Some(id.name().to_str().unwrap_or_default().to_string()),
        ExprKindOneof::SelectExpr(select) => {
            fields.push(select.field().to_str().unwrap_or_default().to_string());
            extract_select_path(select.operand(), fields)
        }
        _ => None,
    }
}

pub(crate) fn extract_dependencies(node: ProtoExprView<'_>, deps: &mut Vec<String>) {
    match node.expr_kind() {
        ExprKindOneof::ConstExpr(_) => {}
        ExprKindOneof::IdentExpr(id) => {
            let name = id.name().to_str().unwrap_or_default();
            let raw_var = name.to_string();
            if !deps.contains(&raw_var) {
                deps.push(raw_var);
            }
            let clean_var = if matches!(name, "Platform.OS" | "Aether.Platform.OS") {
                "sys.platform".to_string()
            } else {
                name.strip_prefix("state.").unwrap_or(name).to_string()
            };
            if !deps.contains(&clean_var) {
                deps.push(clean_var);
            }
        }
        ExprKindOneof::CallExpr(call) => {
            let func = call.function().to_str().unwrap_or_default();
            if matches!(
                func,
                "formatNumber"
                    | "format_number"
                    | "formatDateTime"
                    | "format_datetime"
                    | "formatRelativeTime"
                    | "format_relative_time"
                    | "formatList"
                    | "format_list"
            ) {
                let sys_locale_key = aether_common::constants::KEY_SYS_LOCALE.to_string();
                if !deps.contains(&sys_locale_key) {
                    deps.push(sys_locale_key);
                }
                let locale_key = aether_common::constants::KEY_SYS_DEVICE_LOCALE.to_string();
                if !deps.contains(&locale_key) {
                    deps.push(locale_key);
                }
            }
            if matches!(
                func,
                "formatMessage" | "format_message" | "formatMessageRuns" | "format_message_runs"
            ) {
                let sys_locale_key = aether_common::constants::KEY_SYS_LOCALE.to_string();
                if !deps.contains(&sys_locale_key) {
                    deps.push(sys_locale_key);
                }
                let dev_locale_key = aether_common::constants::KEY_SYS_DEVICE_LOCALE.to_string();
                if !deps.contains(&dev_locale_key) {
                    deps.push(dev_locale_key);
                }
            }
            if func == "stateValue" {
                // A constant key reads that key. A computed key's target is
                // recorded dynamically by `AstEvaluator::last_read_keys()` at
                // mount and on each re-evaluation.
                if let Some(arg) = call.args().get(0) {
                    if let ExprKindOneof::ConstExpr(c) = arg.expr_kind() {
                        if let crate::ConstantKindOneof::StringValue(s) = c.constant_kind() {
                            let key = s.to_str().unwrap_or_default().to_string();
                            if !key.is_empty() && !deps.contains(&key) {
                                deps.push(key);
                            }
                        }
                    }
                }
            }
            if call.has_target() {
                extract_dependencies(call.target(), deps);
            }
            for arg in call.args() {
                extract_dependencies(arg, deps);
            }
        }
        ExprKindOneof::ListExpr(list) => {
            for elem in list.elements() {
                extract_dependencies(elem, deps);
            }
        }
        ExprKindOneof::StructExpr(object) => {
            for entry in object.entries() {
                if entry.has_map_key() {
                    extract_dependencies(entry.map_key(), deps);
                }
                if entry.has_value() {
                    extract_dependencies(entry.value(), deps);
                }
            }
        }
        ExprKindOneof::SelectExpr(sel) => {
            let mut fields = Vec::new();
            if let Some(root_name) = extract_select_path(node, &mut fields) {
                fields.reverse();
                let full_path = if fields.is_empty() {
                    root_name
                } else {
                    format!("{}.{}", root_name, fields.join("."))
                };
                let raw_var = full_path.clone();
                if !deps.contains(&raw_var) {
                    deps.push(raw_var);
                }
                let clean_var = full_path.strip_prefix("state.").unwrap_or(&full_path).to_string();
                if !deps.contains(&clean_var) {
                    deps.push(clean_var);
                }
            } else {
                extract_dependencies(sel.operand(), deps);
            }
        }
        ExprKindOneof::ComprehensionExpr(comp) => {
            extract_dependencies(comp.iter_range(), deps);
            extract_dependencies(comp.accu_init(), deps);
            // The loop variable and accumulator are evaluator locals inside the
            // loop body and result (`eval_comprehension`), not state keys.
            let iter_var = comp.iter_var().to_str().unwrap_or_default();
            let accu_var = comp.accu_var().to_str().unwrap_or_default();
            let mut scoped = Vec::new();
            extract_dependencies(comp.loop_condition(), &mut scoped);
            extract_dependencies(comp.loop_step(), &mut scoped);
            extract_dependencies(comp.result(), &mut scoped);
            for dep in scoped {
                let root = dep.split('.').next().unwrap_or(&dep);
                if (iter_var.is_empty() || root != iter_var)
                    && (accu_var.is_empty() || root != accu_var)
                    && !deps.contains(&dep)
                {
                    deps.push(dep);
                }
            }
        }
        _ => {}
    }
}

pub(crate) fn expr_contains_state_value(node: ProtoExprView<'_>) -> bool {
    match node.expr_kind() {
        ExprKindOneof::CallExpr(call) => {
            if call.function().to_str().unwrap_or_default() == "stateValue" {
                return true;
            }
            (call.has_target() && expr_contains_state_value(call.target()))
                || call.args().iter().any(expr_contains_state_value)
        }
        ExprKindOneof::ListExpr(list) => list.elements().iter().any(expr_contains_state_value),
        ExprKindOneof::StructExpr(object) => object.entries().iter().any(|entry| {
            (entry.has_map_key() && expr_contains_state_value(entry.map_key()))
                || (entry.has_value() && expr_contains_state_value(entry.value()))
        }),
        ExprKindOneof::SelectExpr(sel) => expr_contains_state_value(sel.operand()),
        ExprKindOneof::ComprehensionExpr(comp) => {
            expr_contains_state_value(comp.iter_range())
                || expr_contains_state_value(comp.accu_init())
                || expr_contains_state_value(comp.loop_condition())
                || expr_contains_state_value(comp.loop_step())
                || expr_contains_state_value(comp.result())
        }
        _ => false,
    }
}

pub(crate) fn extract_svg_dependencies(
    svg: layout_proto::SvgElementView<'_>,
    deps: &mut Vec<String>,
) {
    let exprs = [
        (svg.has_x(), svg.x()),
        (svg.has_y(), svg.y()),
        (svg.has_width(), svg.width()),
        (svg.has_height(), svg.height()),
        (svg.has_rx(), svg.rx()),
        (svg.has_ry(), svg.ry()),
        (svg.has_cx(), svg.cx()),
        (svg.has_cy(), svg.cy()),
        (svg.has_r(), svg.r()),
        (svg.has_x1(), svg.x1()),
        (svg.has_y1(), svg.y1()),
        (svg.has_x2(), svg.x2()),
        (svg.has_y2(), svg.y2()),
        (svg.has_d(), svg.d()),
        (svg.has_fill(), svg.fill()),
        (svg.has_stroke(), svg.stroke()),
        (svg.has_stroke_width(), svg.stroke_width()),
        (svg.has_points(), svg.points()),
        (svg.has_opacity(), svg.opacity()),
        (svg.has_fill_opacity(), svg.fill_opacity()),
        (svg.has_stroke_opacity(), svg.stroke_opacity()),
        (svg.has_transform(), svg.transform()),
        (svg.has_text_content(), svg.text_content()),
        (svg.has_font_size(), svg.font_size()),
        (svg.has_stroke_dashoffset(), svg.stroke_dashoffset()),
        (svg.has_stroke_dasharray(), svg.stroke_dasharray()),
        (svg.has_offset(), svg.offset()),
        (svg.has_stop_color(), svg.stop_color()),
        (svg.has_stop_opacity(), svg.stop_opacity()),
        (svg.has_progress(), svg.progress()),
        (svg.has_playback_speed(), svg.playback_speed()),
        (svg.has_progress_start(), svg.progress_start()),
        (svg.has_progress_end(), svg.progress_end()),
        (svg.has_playback_state(), svg.playback_state()),
    ];
    for (present, expr) in exprs {
        if present {
            extract_dependencies(expr, deps);
        }
    }
    for child in svg.children() {
        extract_svg_dependencies(child, deps);
    }
}

/// Applies a typed batch of tree edits (either a bare `TreePatches` message or
/// a `LayoutResponse` envelope carrying `tree_patches`, optional `route_styles`,
/// `style_table`, `tokens`, `state_delta`, and `initial_entities`) to the
/// rendered tree.
///
/// Ops are applied in order on the copy-on-write path: each one shallow-copies
/// only the nodes it touches, the published tree keeps its generation, and the
/// returned delta names exactly the live handles whose node or child run
/// changed. Inserting or removing the root is the exception -- it swaps the
/// whole tree (a new generation, or no tree at all), which hosts detect by
/// comparing the generation rather than through the delta.
///
/// Every mounted node is registered exactly as a layout load registers it:
/// template styles, reactive bindings with their initial values, and repeater
/// expansion. Without a state store the bindings are registered but evaluate
/// against nothing.
pub fn apply_tree_patches(
    bytes: &[u8],
    viewport_state: &AetherHostState,
) -> Result<TreeDelta, String> {
    viewport_state.ensure_archetype_maps_materialized();
    let state_store = viewport_state
        .state_store
        .lock_recover()
        .clone()
        .unwrap_or_else(|| Arc::new(StateStore::new()));
    // As for a layout (`apply_serialized_layout`): a session's viewport, a session's entities.
    if viewport_state.native_asset_scope.load(std::sync::atomic::Ordering::Relaxed) != 0 {
        state_store.set_entity_arena_isolated();
    }

    let mut deltas: Vec<TreeDelta> = Vec::new();
    // A streamed layout's later frame: the suspenses whose content these patches deliver.
    let mut settled_suspense_ids: Vec<String> = Vec::new();
    let patches = match layout_proto::LayoutResponse::parse(bytes) {
        Ok(response) if response.has_tree_patches() => {
            let epoch = response.protocol_epoch();
            if epoch != 0 && epoch != aether_common::PROTOCOL_EPOCH {
                return Err(format!(
                    "LayoutResponse is wire protocol epoch {epoch}; this core speaks {}",
                    aether_common::PROTOCOL_EPOCH
                ));
            }
            settled_suspense_ids = response
                .settled_suspense_ids()
                .iter()
                .filter_map(|id| id.to_str().ok().map(str::to_string))
                .collect();
            let scope =
                viewport_state.native_asset_scope.load(std::sync::atomic::Ordering::Relaxed);
            if response.has_style_table() && !response.style_table().is_empty() {
                crate::token_resolver::ingest_native_asset_in_scope(
                    scope,
                    crate::token_resolver::NativeAssetKind::StyleTable,
                    response.style_table(),
                );
            }
            if response.has_tokens() && !response.tokens().is_empty() {
                crate::token_resolver::ingest_native_asset_in_scope(
                    scope,
                    crate::token_resolver::NativeAssetKind::Tokens,
                    response.tokens(),
                );
            }
            if response.has_icon_bundle() && !response.icon_bundle().is_empty() {
                crate::token_resolver::ingest_native_asset_in_scope(
                    scope,
                    crate::token_resolver::NativeAssetKind::IconBundle,
                    response.icon_bundle(),
                );
            }
            let has_entities =
                response.has_initial_entities() && !response.initial_entities().is_empty();
            let has_state_delta =
                response.has_state_delta() && !response.state_delta().operations().is_empty();
            if has_entities || has_state_delta {
                let is_trusted = state_store.is_route_trusted();
                let was_batching = state_store.batching.load(std::sync::atomic::Ordering::SeqCst);
                if !was_batching {
                    state_store.begin_batch();
                }
                let start_idx = state_store.batched_changes.lock_recover().len();
                if has_entities {
                    if let Ok(ent_delta) =
                        layout_proto::StateDelta::parse(response.initial_entities())
                    {
                        let arc = Arc::new(ent_delta);
                        state_store.apply_state_delta_arc_internal(
                            &arc,
                            Some(crate::StateWriteSource::ServerResponse),
                            is_trusted,
                        );
                    }
                }
                if has_state_delta {
                    let arc = Arc::new(response.state_delta().to_owned());
                    state_store.apply_state_delta_arc_internal(
                        &arc,
                        Some(crate::StateWriteSource::ServerResponse),
                        is_trusted,
                    );
                }
                let dirty_keys: Vec<String> = state_store
                    .batched_changes
                    .lock_recover()
                    .get(start_idx..)
                    .unwrap_or(&[])
                    .iter()
                    .map(|c| c.key.clone())
                    .collect();
                if !was_batching {
                    state_store.commit_batch();
                }
                if !dirty_keys.is_empty() {
                    if let Ok(outcome) = viewport_state.reconcile_changed_keys(dirty_keys, false) {
                        deltas.push(outcome.delta);
                    }
                }
            }
            let mut patches = response.tree_patches().to_owned();
            if response.has_route_styles() {
                crate::token_resolver::overlay_tree_patches_route_styles(
                    response.route_styles(),
                    &mut patches,
                );
            }
            patches
        }
        _ => layout_proto::TreePatches::parse(bytes)
            .map_err(|e| format!("Failed to parse TreePatches Protobuf: {:?}", e))?,
    };

    let patch_delta = apply_tree_patches_proto(&patches, viewport_state, &state_store)?;
    deltas.push(patch_delta);
    crate::layout_stream::extend_assembly(viewport_state, bytes, &settled_suspense_ids);
    crate::layout_stream::settle_streamed_suspenses(
        viewport_state,
        &state_store,
        &settled_suspense_ids,
    );
    Ok(merge_tree_deltas(deltas, viewport_state))
}

pub(crate) fn apply_tree_patches_proto(
    patches: &layout_proto::TreePatches,
    viewport_state: &AetherHostState,
    state_store: &Arc<StateStore>,
) -> Result<TreeDelta, String> {
    let cache = viewport_state.layout_cache.lock_recover().clone();
    let mount = MountContext { viewport_state, state_store, cache: cache.as_deref() };

    let mut deltas: Vec<TreeDelta> = Vec::new();
    for patch in patches.patches() {
        let delta = match patch.op() {
            OpOneof::Insert(insert) => insert_node(insert, &mount)?,
            OpOneof::Update(update) => update_node(update, &mount)?,
            OpOneof::Remove(remove) => remove_node(remove, &mount)?,
            _ => continue,
        };
        deltas.push(delta);
    }
    Ok(merge_tree_deltas(deltas, viewport_state))
}

pub(crate) fn merge_tree_deltas(
    deltas: impl IntoIterator<Item = TreeDelta>,
    viewport_state: &AetherHostState,
) -> TreeDelta {
    let mut changed: Vec<(NodeHandle, u8)> = Vec::new();
    for delta in deltas {
        changed.extend(
            delta.changed_handles.iter().enumerate().map(|(i, &h)| (h, delta.phases_at(i))),
        );
    }
    // A later op may have edited away a handle an earlier op reported.
    let tree = viewport_state.render_tree.load();
    let revision = tree.as_ref().map_or(0, |tree| tree.revision());
    changed.retain(|&(handle, _)| tree.as_ref().is_some_and(|tree| tree.node(handle).is_some()));
    changed.sort_unstable_by_key(|&(handle, _)| handle);
    let mut changed_handles: Vec<NodeHandle> = Vec::with_capacity(changed.len());
    let mut changed_phases: Vec<u8> = Vec::with_capacity(changed.len());
    for (handle, phase) in changed {
        match (changed_handles.last(), changed_phases.last_mut()) {
            (Some(&last), Some(merged)) if last == handle => *merged |= phase,
            _ => {
                changed_handles.push(handle);
                changed_phases.push(phase);
            }
        }
    }
    TreeDelta { changed_handles, revision, changed_phases }
}

/// What mounting a patched-in node needs from the viewport.
pub(crate) struct MountContext<'a> {
    pub(crate) viewport_state: &'a AetherHostState,
    pub(crate) state_store: &'a Arc<StateStore>,
    pub(crate) cache: Option<&'a crate::LayoutCache>,
}

impl MountContext<'_> {
    /// Mounts `node` as a fresh subtree, registering it like a layout load does.
    pub(crate) fn mount(
        &self,
        node: UINodeView<'_>,
        parent_id: &str,
        is_root: bool,
    ) -> Result<crate::ProtoUiNode, String> {
        let mut batch = MountBatch::default();
        let mut evaluator = ast_evaluator::AstEvaluator::new(self.state_store.clone());
        let mut env = NodeMountEnv {
            viewport_state: self.viewport_state,
            state_store: self.state_store,
            cache: self.cache,
            batch: &mut batch,
            evaluator: &mut evaluator,
        };
        let mounted = apply_rust_node_recursive(
            node,
            parent_id,
            "",
            is_root,
            &Arc::new(HashMap::new()),
            &mut env,
        )?;
        batch.flush(self.viewport_state);
        Ok(mounted)
    }

    /// The published tree, or an error naming `op` when no layout is loaded.
    pub(crate) fn loaded_tree(&self, op: &str) -> Result<Arc<UpbNodeTree>, String> {
        self.viewport_state
            .render_tree
            .load_full()
            .ok_or_else(|| format!("{op}: no layout is loaded"))
    }

    /// Runs `build` against the published tree under the edit lock and
    /// publishes its edits, surfacing an error the closure recorded.
    pub(crate) fn publish(
        &self,
        build: impl FnOnce(&UpbNodeTree) -> Result<Vec<TreeEdit>, String>,
    ) -> Result<TreeDelta, String> {
        let mut failure = None;
        let delta = self.viewport_state.publish_edits(|tree| match build(tree) {
            Ok(edits) => edits,
            Err(e) => {
                failure = Some(e);
                Vec::new()
            }
        });
        match failure {
            Some(e) => Err(e),
            None => Ok(delta),
        }
    }
}

pub(crate) fn insert_node(
    insert: layout_proto::InsertNodeView<'_>,
    mount: &MountContext<'_>,
) -> Result<TreeDelta, String> {
    if !insert.has_node() {
        return Err("InsertNode: no node to insert".to_string());
    }
    let parent_id = insert.parent_id().to_str().unwrap_or_default();
    if parent_id.is_empty() {
        return mount_root(insert.node(), mount);
    }
    mount.loaded_tree("InsertNode")?;
    mount.publish(|tree| {
        let parent = tree.find_by_id(parent_id);
        if parent == INVALID_NODE_HANDLE {
            return Err(format!("InsertNode: no node with id '{parent_id}'"));
        }
        let new_id = insert.node().id().to_str().unwrap_or_default();
        let existing =
            if new_id.is_empty() { INVALID_NODE_HANDLE } else { tree.find_by_id(new_id) };
        if existing != INVALID_NODE_HANDLE {
            mount.viewport_state.forget_nodes(&subtree_ids(tree, existing));
        }
        let mounted = mount.mount(insert.node(), parent_id, false)?;
        let existing_children: Vec<NodeHandle> = (0..tree.child_count(parent))
            .map(|i| tree.child(parent, i))
            .filter(|&c| c != existing)
            .collect();
        let count = existing_children.len() as u32;
        let at = u32::try_from(insert.index()).map_or(count, |i| i.min(count)) as usize;
        let mut children = Vec::with_capacity(existing_children.len() + 1);
        for &child in &existing_children[..at] {
            children.push(ChildSpec::Keep(child));
        }
        children.push(ChildSpec::Insert(mounted));
        for &child in &existing_children[at..] {
            children.push(ChildSpec::Keep(child));
        }
        Ok(vec![TreeEdit::ReconcileChildren { handle: parent, children }])
    })
}

/// Mounts `node` as the new screen root.
///
/// This is a layout swap: every registration from the previous tree is
/// dropped and the tree is republished under a new generation. A root that
/// fails to mount leaves the viewport empty rather than half-registered.
pub(crate) fn mount_root(
    node: UINodeView<'_>,
    mount: &MountContext<'_>,
) -> Result<TreeDelta, String> {
    let viewport_state = mount.viewport_state;
    viewport_state.forget_all_nodes();
    let root_id = node.id().to_str().unwrap_or_default().to_string();
    *viewport_state.root_node_id.lock_recover() = Some(root_id);
    let mounted = match mount.mount(node, "", true) {
        Ok(mounted) => mounted,
        Err(e) => {
            *viewport_state.root_node_id.lock_recover() = None;
            viewport_state.swap_tree(None);
            return Err(e);
        }
    };
    let mut screen = match viewport_state.render_tree.load().as_ref() {
        Some(tree) => crate::upb_node_tree::copy_screen_shallow(tree.screen()),
        None => ProtoUiScreen::new(),
    };
    screen.set_root(mounted);
    viewport_state.swap_tree(Some(UpbNodeTree::from_screen(screen)));
    Ok(TreeDelta::default())
}

pub(crate) fn update_node(
    update: layout_proto::UpdateNodeView<'_>,
    mount: &MountContext<'_>,
) -> Result<TreeDelta, String> {
    if !update.has_node() {
        return Err("UpdateNode: no replacement node".to_string());
    }
    let node_id = update.node_id().to_str().unwrap_or_default();
    let raw_node = update.node();
    let mut patched_node_with_id: Option<crate::ProtoUiNode> = None;
    if raw_node.id().is_empty() && !node_id.is_empty() {
        let mut owned = raw_node.to_owned();
        owned.set_id(node_id);
        patched_node_with_id = Some(owned);
    }
    let node = patched_node_with_id.as_ref().map_or(raw_node, |n| n.as_view());
    let effective_id = node.id().to_str().unwrap_or_default();
    // A repeater's children derive from its template, so it always re-expands.
    let replace_children = update.replace_children()
        || (node.r#type() == layout_proto::NodeType::Each && node.has_repeater());
    mount.loaded_tree("UpdateNode")?;
    mount.publish(|tree| {
        let handle = tree.find_by_id(node_id);
        if handle == INVALID_NODE_HANDLE {
            return Err(format!("UpdateNode: no node with id '{node_id}'"));
        }
        let is_root = handle == tree.root();
        let parent_id = tree
            .node(tree.parent(handle))
            .map(|parent| parent.id().to_str().unwrap_or_default().to_string())
            .unwrap_or_default();
        if replace_children {
            mount.viewport_state.forget_nodes(&subtree_ids(tree, handle));
            let mounted = mount.mount(node, &parent_id, is_root)?;
            if is_root {
                *mount.viewport_state.root_node_id.lock_recover() = Some(effective_id.to_string());
            }
            let children = mounted.children().iter().map(|child| child.to_owned()).collect();
            // Children first: `ReplaceNode` copies from the pre-edit view, so
            // it must not observe the run it is about to shadow.
            Ok(vec![
                TreeEdit::ReplaceChildren { handle, children },
                TreeEdit::ReplaceNode { handle, node: copy_node_shallow(mounted.as_view()) },
            ])
        } else {
            if !effective_id.is_empty() && effective_id != node_id {
                mount.viewport_state.forget_nodes(&[node_id.to_string(), effective_id.to_string()]);
            } else {
                mount.viewport_state.forget_nodes(&[node_id.to_string()]);
            }
            let shallow = copy_node_shallow(node);
            let mounted = mount.mount(shallow.as_view(), &parent_id, is_root)?;
            if is_root {
                *mount.viewport_state.root_node_id.lock_recover() = Some(effective_id.to_string());
            }
            Ok(vec![TreeEdit::ReplaceNode { handle, node: mounted }])
        }
    })
}

pub(crate) fn remove_node(
    remove: layout_proto::RemoveNodeView<'_>,
    mount: &MountContext<'_>,
) -> Result<TreeDelta, String> {
    let node_id = remove.node_id().to_str().unwrap_or_default();
    let viewport_state = mount.viewport_state;
    let tree = mount.loaded_tree("RemoveNode")?;
    let handle = tree.find_by_id(node_id);
    if handle == INVALID_NODE_HANDLE {
        return Err(format!("RemoveNode: no node with id '{node_id}'"));
    }
    if handle == tree.root() {
        viewport_state.forget_all_nodes();
        *viewport_state.root_node_id.lock_recover() = None;
        viewport_state.swap_tree(None);
        return Ok(TreeDelta::default());
    }
    drop(tree);
    mount.publish(|tree| {
        let handle = tree.find_by_id(node_id);
        let parent = tree.parent(handle);
        if handle == INVALID_NODE_HANDLE || parent == INVALID_NODE_HANDLE {
            return Err(format!("RemoveNode: no node with id '{node_id}'"));
        }
        viewport_state.forget_nodes(&subtree_ids(tree, handle));
        let children = (0..tree.child_count(parent))
            .map(|n| tree.child(parent, n))
            .filter(|&child| child != handle)
            .map(ChildSpec::Keep)
            .collect();
        Ok(vec![TreeEdit::ReconcileChildren { handle: parent, children }])
    })
}

pub(crate) fn collect_subtree_ids_into(
    tree: &UpbNodeTree,
    root: NodeHandle,
    ids: &mut Vec<String>,
    pending: &mut Vec<NodeHandle>,
    saw_empty: &mut bool,
) {
    pending.clear();
    pending.push(root);
    while let Some(handle) = pending.pop() {
        if let Some(node) = tree.node(handle) {
            let id = node.id().to_str().unwrap_or_default();
            if id.is_empty() {
                if !*saw_empty {
                    *saw_empty = true;
                    ids.push(String::new());
                }
            } else {
                ids.push(id.to_string());
            }
        }
        pending.extend((0..tree.child_count(handle)).map(|n| tree.child(handle, n)));
    }
}

/// Authored ids of `handle` and every node below it.
pub(crate) fn subtree_ids(tree: &UpbNodeTree, handle: NodeHandle) -> Vec<String> {
    let mut ids = Vec::new();
    let mut pending = Vec::new();
    let mut saw_empty = false;
    collect_subtree_ids_into(tree, handle, &mut ids, &mut pending, &mut saw_empty);
    ids
}
