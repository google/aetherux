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

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Record)
)]
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "jit_resolver", derive(serde::Serialize, serde::Deserialize))]
pub struct BindingTarget {
    pub node_id: String,
    pub attribute_name: String,
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Record)
)]
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "jit_resolver", derive(serde::Serialize, serde::Deserialize))]
pub struct PropertyPatch {
    pub node_id: String,
    pub property: String,
    pub value: String,
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export(callback_interface)
)]
pub trait LayoutChangeListener: Send + Sync {
    fn on_layout_changed(&self, patches: Vec<PropertyPatch>);
}

/// What one data update changed, in both vocabularies a host consumes.
///
/// `patches` is the id-keyed description delivered to `LayoutChangeListener`
/// (and returned over uniffi); `delta` is the handle-keyed description the
/// copy-on-write tree produced, which is what a renderer invalidates from:
/// every handle in it is live in the published tree and nothing outside it
/// changed.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct DataUpdateOutcome {
    pub patches: Vec<PropertyPatch>,
    pub delta: crate::upb_node_tree::TreeDelta,
}

pub(crate) fn empty_proto_expr_arc() -> std::sync::Arc<ProtoExpr> {
    static EMPTY: std::sync::OnceLock<std::sync::Arc<ProtoExpr>> = std::sync::OnceLock::new();
    std::sync::Arc::clone(EMPTY.get_or_init(|| std::sync::Arc::new(ProtoExpr::new())))
}

#[derive(Clone, Debug)]
pub struct ReactiveBinding {
    pub node_id: String,
    pub attribute_name: String,
    pub expression_ast: std::sync::Arc<ProtoExpr>,
    /// Fast-path identifier name when the binding's AST is a simple `IdentExpr`, avoiding a
    /// per-binding C `upb_Arena` allocation (`ast_view.to_owned()`) on mount.
    pub ident_name: Option<std::sync::Arc<str>>,
    /// The `STYLE_PHASE_*` passes a change to this binding's value invalidates beyond the style
    /// diff the tree computes (`StateBinding.phases`, stamped by the style linker);
    /// `STYLE_PHASE_ALL` when the binding was not stamped.
    pub phases: u8,
    /// Loop variables captured when the node was mounted inside a repeater row.
    pub local_variables: Option<std::sync::Arc<HashMap<String, ast_evaluator::EvaluatedValue>>>,
}

/// A repeater's `FilterInfo` as the runtime reads it.
#[derive(Clone, Debug)]
pub struct RepeaterFilter {
    /// State key holding the query, with a `state.` prefix stripped. Empty
    /// means the filter never narrows.
    pub query_state_key: String,
    /// Item fields compared against the query; an item passes when any one
    /// matches. Empty means every item passes.
    pub match_fields: Vec<String>,
    pub match_mode: layout_proto::MatchMode,
    /// Cap on kept items. Zero means no cap.
    pub max_results: usize,
}

impl RepeaterFilter {
    pub fn from_proto(filter: layout_proto::FilterInfoView<'_>) -> Self {
        let raw_query = filter.query_state_key().to_str().unwrap_or_default();
        Self {
            query_state_key: raw_query.strip_prefix("state.").unwrap_or(raw_query).to_string(),
            match_fields: filter
                .match_fields()
                .iter()
                .filter_map(|f| f.to_str().ok().map(str::to_string))
                .filter(|f| !f.is_empty())
                .collect(),
            match_mode: filter.match_mode(),
            max_results: usize::try_from(filter.max_results()).unwrap_or(0),
        }
    }

    /// Whether `item` passes `query`, which the caller has already trimmed
    /// and lowercased.
    ///
    /// This is the web renderer's `FilterSpec::matches`, so a list narrows
    /// the same way on every client: an empty query or an empty field list
    /// passes everything, only string fields are compared, and an item that
    /// has no such field does not match on it.
    pub fn matches(&self, item: &ast_evaluator::EvaluatedValue, query: &str) -> bool {
        if query.is_empty() || self.match_fields.is_empty() {
            return true;
        }
        let ast_evaluator::EvaluatedValue::Object(fields) = item else {
            return false;
        };
        self.match_fields.iter().any(|field| {
            let Some(ast_evaluator::EvaluatedValue::String(value)) = fields.get(field) else {
                return false;
            };
            let value = value.to_lowercase();
            match self.match_mode {
                layout_proto::MatchMode::Prefix => value.starts_with(query),
                layout_proto::MatchMode::Exact => value == query,
                _ => value.contains(query),
            }
        })
    }
}

/// One mounted `Each` node: everything re-expanding it needs.
///
/// Registered under its items key and, when it filters, under its query key,
/// so a write to either rebuilds exactly this repeater's children.
#[derive(Clone, Debug)]
pub struct RepeaterBinding {
    /// Resolved id of the `Each` node in the rendered tree.
    pub node_id: String,
    /// State key holding the JSON-encoded list of items.
    pub items_state_key: String,
    /// Loop variable names; an empty name binds nothing.
    pub item_variable_name: String,
    pub index_variable_name: String,
    pub filter: Option<RepeaterFilter>,
    /// The authored `Each` node. Its non-`Fallback` children are the per-item
    /// template; its `Fallback` children render when no item passes.
    pub template: std::sync::Arc<layout_rust_proto::UINode>,
    /// Instance-id prefix the `Each` node itself was mounted under (non-empty
    /// inside an enclosing repeater).
    pub instance_id_prefix: String,
    /// Loop variables of enclosing repeaters, so a nested `Each` re-expands
    /// in the scope it was mounted in.
    pub outer_scope: std::sync::Arc<HashMap<String, ast_evaluator::EvaluatedValue>>,
    /// How many (filtered) items are mounted: a prefix of the list, so a long
    /// list under a host-virtualized scroll mounts only what the host is about
    /// to show. `usize::MAX` mounts every item. Shared by every clone of the
    /// binding, so [`AetherHostState::materialize_repeater`] widens it for all
    /// of them. See [`AetherHostState::set_repeater_window`].
    pub window: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    /// Lazily compiled template metadata and expression plans for non-`Fallback`
    /// children, shared across clones of this binding.
    pub(crate) compiled_template: std::sync::Arc<
        std::sync::OnceLock<std::sync::Arc<crate::upb_parser::CompiledRepeaterTemplate>>,
    >,
}

impl RepeaterBinding {
    /// State keys whose write rebuilds this repeater: the items key and,
    /// when the repeater filters on one, the query key.
    pub fn watched_keys(&self) -> impl Iterator<Item = &str> {
        let query_key = self
            .filter
            .as_ref()
            .map(|f| f.query_state_key.as_str())
            .filter(|key| !key.is_empty() && *key != self.items_state_key);
        let bare_entity_set_key = self.items_state_key.strip_prefix("entity_sets.");
        let root_obj_key = bare_entity_set_key
            .is_none()
            .then(|| self.items_state_key.split_once('.').map(|(r, _)| r))
            .flatten()
            .filter(|r| !r.is_empty());
        std::iter::once(self.items_state_key.as_str())
            .chain(bare_entity_set_key)
            .chain(root_obj_key)
            .chain(query_key)
    }

    /// The number of items mounted at most (`usize::MAX` for all).
    pub fn window(&self) -> usize {
        self.window.load(std::sync::atomic::Ordering::Acquire)
    }

    /// A window that mounts every item.
    pub fn unbounded_window() -> std::sync::Arc<std::sync::atomic::AtomicUsize> {
        std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(usize::MAX))
    }

    pub(crate) fn empty_compiled_template() -> std::sync::Arc<
        std::sync::OnceLock<std::sync::Arc<crate::upb_parser::CompiledRepeaterTemplate>>,
    > {
        std::sync::Arc::new(std::sync::OnceLock::new())
    }

    pub(crate) fn compiled_template(
        &self,
    ) -> &std::sync::Arc<crate::upb_parser::CompiledRepeaterTemplate> {
        self.compiled_template.get_or_init(|| {
            std::sync::Arc::new(crate::upb_parser::CompiledRepeaterTemplate::compile(self))
        })
    }
}

// Windowed repeaters (`RepeaterBinding::window`). Not exported through uniffi:
// the Android host reaches them through JNI (`jni_bridge.rs`) and the iOS host
// through the C ABI (`c_node_tree.rs`).
impl AetherHostState {
    /// Sets how many items a repeater the host may virtualize mounts at
    /// first; 0 (the default) mounts every item of every repeater.
    ///
    /// Only an `Each` that is a child of a vertical `ScrollView`, or of a
    /// `STACK` that is the scroll's only child, is windowed: the children the
    /// Android and iOS hosts' lazy scrolls turn into lazy items. The host widens the
    /// window with [`Self::materialize_repeater`] as the list scrolls, and
    /// mounts everything whenever it renders the scroll eagerly instead.
    /// Takes effect for layouts mounted afterwards.
    pub fn set_repeater_window(&self, window: usize) {
        self.repeater_window.store(window, std::sync::atomic::Ordering::Release);
    }

    /// The binding of the `Each` node at `handle`, if it is a mounted repeater.
    pub(crate) fn repeater_binding_at(&self, handle: i64) -> Option<RepeaterBinding> {
        self.ensure_archetype_maps_materialized();
        let tree = self.render_tree.load_full()?;
        let id = tree.node(handle)?.id().to_str().ok()?.to_string();
        let keys = self.node_repeater_keys.lock_recover().get(&id).cloned()?;
        let bindings = self.reactive_repeater_bindings.lock_recover();
        keys.iter()
            .filter_map(|key| bindings.get(key))
            .flatten()
            .find(|binding| binding.node_id == id)
            .cloned()
    }

    /// How many items of the repeater at `handle` its window leaves unmounted;
    /// 0 for a node that is not a windowed repeater.
    pub fn repeater_pending(&self, handle: i64) -> usize {
        let Some(binding) = self.repeater_binding_at(handle) else {
            return 0;
        };
        self.repeater_snapshots
            .lock_recover()
            .get(&binding.node_id)
            .map_or(0, |snapshot| snapshot.total_items.saturating_sub(snapshot.item_hashes.len()))
    }

    /// Widens the window of the repeater at `handle` by `more` items past the
    /// ones mounted (`usize::MAX` for all) and mounts them, appended after
    /// the mounted ones. Returns the changed handles, like
    /// [`Self::apply_changed_key_fast`]; empty when nothing was pending.
    pub fn materialize_repeater(&self, handle: i64, more: usize) -> Vec<i64> {
        let Some(binding) = self.repeater_binding_at(handle) else {
            return Vec::new();
        };
        let mounted = match self.repeater_snapshots.lock_recover().get(&binding.node_id) {
            Some(snapshot) if snapshot.total_items > snapshot.item_hashes.len() => {
                snapshot.item_hashes.len()
            }
            _ => return Vec::new(),
        };
        let window = mounted.saturating_add(more);
        if binding.window.fetch_max(window, std::sync::atomic::Ordering::AcqRel) >= window {
            return Vec::new();
        }
        self.apply_changed_key_fast(&binding.items_state_key).unwrap_or_default()
    }

    /// Mounts the row of a windowed repeater that `target_id` names, when the
    /// window has left it unmounted, plus `lookahead` rows past it, so that a
    /// scroll to that id (`SCROLL_INTO_VIEW`, `#anchor` navigation) can reach
    /// it. Mounted rows keep their handles.
    ///
    /// Every node of a repeater instance is named after the instance --
    /// `<each-id>:<index>`, or `<each-id>:k<key>` for a keyed repeater, then
    /// `:<template id>` (`upb_parser::repeater_instance_prefix`) -- so the row
    /// is found from the id alone: directly for an index, by evaluating the
    /// keys of the pending items for a key. The window grows only as far as
    /// that row, so a jump does not pay for mounting the whole list.
    ///
    /// Returns the changed handles, like [`Self::materialize_repeater`]; empty
    /// when `target_id` is already mounted or names no pending row.
    pub fn reveal_id(&self, target_id: &str, lookahead: usize) -> Vec<i64> {
        self.ensure_archetype_maps_materialized();
        let Some(tree) = self.render_tree.load_full() else {
            return Vec::new();
        };
        if target_id.is_empty() || tree.find_by_id(target_id) >= 0 {
            return Vec::new();
        }
        let Some(store) = self.state_store.lock_recover().clone() else {
            return Vec::new();
        };
        let mut candidates: Vec<RepeaterBinding> = self
            .reactive_repeater_bindings
            .lock_recover()
            .values()
            .flatten()
            .filter(|binding| repeater_instance_suffix(target_id, &binding.node_id).is_some())
            .cloned()
            .collect();
        // Outermost first; a binding is registered under each key it watches.
        candidates.sort_by(|a, b| {
            a.node_id.len().cmp(&b.node_id.len()).then_with(|| a.node_id.cmp(&b.node_id))
        });
        candidates.dedup_by(|a, b| a.node_id == b.node_id);
        let mut changed = Vec::new();
        for binding in candidates {
            let Some(rest) = repeater_instance_suffix(target_id, &binding.node_id) else {
                continue;
            };
            let (mounted, total, keyed) =
                match self.repeater_snapshots.lock_recover().get(&binding.node_id) {
                    Some(snapshot) if snapshot.total_items > snapshot.item_hashes.len() => (
                        snapshot.item_hashes.len(),
                        snapshot.total_items,
                        snapshot.item_keys.is_some(),
                    ),
                    _ => continue,
                };
            let Some(position) = upb_parser::repeater_item_position(&binding, &store, keyed, rest)
            else {
                continue;
            };
            if position < mounted || position >= total {
                continue;
            }
            let window = position.saturating_add(1).saturating_add(lookahead);
            if binding.window.fetch_max(window, std::sync::atomic::Ordering::AcqRel) >= window {
                continue;
            }
            changed
                .extend(self.apply_changed_key_fast(&binding.items_state_key).unwrap_or_default());
        }
        changed.sort_unstable();
        changed.dedup();
        changed
    }
}

/// What follows `<each_id>:` in `target_id`, when `target_id` names a node of
/// one of that repeater's instances.
pub(crate) fn repeater_instance_suffix<'a>(target_id: &'a str, each_id: &str) -> Option<&'a str> {
    target_id.strip_prefix(each_id)?.strip_prefix(':').filter(|rest| !rest.is_empty())
}

#[derive(Clone, Debug, Default)]
pub struct NodeTemplateStyle {
    pub static_classes: Vec<String>,
    pub language_tag: String,
    pub captured_from_template: bool,
}

impl NodeTemplateStyle {
    pub fn from_node(node: layout_rust_proto::UINodeView<'_>) -> Self {
        let static_classes: Vec<String> = node
            .class_selectors()
            .iter()
            .filter_map(|s| s.to_str().ok().map(|s| s.to_string()))
            .collect();
        let language_tag = node.language_tag().to_str().unwrap_or_default().to_string();
        Self { static_classes, language_tag, captured_from_template: true }
    }
}

pub(crate) fn is_node_auto_dir_view(view: layout_rust_proto::UINodeView<'_>) -> bool {
    if crate::token_resolver::resolved_style(view)
        .get()
        .is_some_and(|ls| ls.layout_direction() == layout_rust_proto::LayoutDirection::Auto)
    {
        return true;
    }
    view.component_props()
        .get("dir")
        .and_then(|v| v.string_value().to_str().ok())
        .is_some_and(|s| s.eq_ignore_ascii_case("auto"))
}

pub(crate) fn first_strong_direction_in_node_view(
    view: layout_rust_proto::UINodeView<'_>,
) -> Option<aether_common::locale_direction::Direction> {
    if let Ok(text) = view.text_value().to_str() {
        if !text.is_empty() {
            if let Some(dir) = aether_common::locale_direction::first_strong_direction(text) {
                return Some(dir);
            }
        }
    }
    for child in view.children() {
        if let Some(child_ls) = crate::token_resolver::resolved_style(child).get() {
            let child_dir = child_ls.layout_direction();
            if matches!(
                child_dir,
                layout_rust_proto::LayoutDirection::Ltr | layout_rust_proto::LayoutDirection::Rtl
            ) && !is_node_auto_dir_view(child)
            {
                continue;
            }
        }
        if let Some(dir) = first_strong_direction_in_node_view(child) {
            return Some(dir);
        }
    }
    None
}

pub(crate) fn resolve_auto_layout_direction_on_node(mut node: layout_rust_proto::UINodeMut<'_>) {
    use protobuf::AsView as _;
    let is_auto = crate::token_resolver::resolved_style(node.as_view())
        .get()
        .is_some_and(|ls| ls.layout_direction() == layout_rust_proto::LayoutDirection::Auto);
    if !is_auto {
        return;
    }
    let resolved = match first_strong_direction_in_node_view(node.as_view())
        .unwrap_or(aether_common::locale_direction::Direction::Ltr)
    {
        aether_common::locale_direction::Direction::Ltr => layout_rust_proto::LayoutDirection::Ltr,
        aether_common::locale_direction::Direction::Rtl => layout_rust_proto::LayoutDirection::Rtl,
    };
    crate::token_resolver::set_core_layout_direction(&mut node, resolved);
    let mut lit = layout_rust_proto::LiteralValue::new();
    lit.set_string_value("auto");
    node.component_props_mut().insert("dir", lit);
}

pub(crate) enum PendingAutoDirChildren<'a> {
    Replace(&'a [layout_rust_proto::UINode]),
    Reconcile(&'a [crate::upb_node_tree::ChildSpec]),
}

fn should_skip_auto_dir_child(view: layout_rust_proto::UINodeView<'_>) -> bool {
    crate::token_resolver::resolved_style(view).get().is_some_and(|child_ls| {
        matches!(
            child_ls.layout_direction(),
            layout_rust_proto::LayoutDirection::Ltr | layout_rust_proto::LayoutDirection::Rtl
        ) && !is_node_auto_dir_view(view)
    })
}

pub(crate) fn first_strong_direction_in_tree_handle(
    tree: &crate::upb_node_tree::UpbNodeTree,
    handle: i64,
    pending_replacements: &HashMap<i64, layout_rust_proto::UINode>,
    pending_children_edits: &HashMap<i64, PendingAutoDirChildren<'_>>,
) -> Option<aether_common::locale_direction::Direction> {
    let view = if let Some(rep) = pending_replacements.get(&handle) {
        rep.as_view()
    } else {
        tree.node(handle)?
    };
    if let Ok(text) = view.text_value().to_str() {
        if !text.is_empty() {
            if let Some(dir) = aether_common::locale_direction::first_strong_direction(text) {
                return Some(dir);
            }
        }
    }
    if let Some(pending) = pending_children_edits.get(&handle) {
        match pending {
            PendingAutoDirChildren::Replace(children) => {
                for child in *children {
                    let child_view = child.as_view();
                    if should_skip_auto_dir_child(child_view) {
                        continue;
                    }
                    if let Some(dir) = first_strong_direction_in_node_view(child_view) {
                        return Some(dir);
                    }
                }
            }
            PendingAutoDirChildren::Reconcile(specs) => {
                for spec in *specs {
                    match spec {
                        crate::upb_node_tree::ChildSpec::Keep(child_handle) => {
                            let Some(child_view) = pending_replacements
                                .get(child_handle)
                                .map(|n| n.as_view())
                                .or_else(|| tree.node(*child_handle))
                            else {
                                continue;
                            };
                            if should_skip_auto_dir_child(child_view) {
                                continue;
                            }
                            if let Some(dir) = first_strong_direction_in_tree_handle(
                                tree,
                                *child_handle,
                                pending_replacements,
                                pending_children_edits,
                            ) {
                                return Some(dir);
                            }
                        }
                        crate::upb_node_tree::ChildSpec::Insert(child) => {
                            let child_view = child.as_view();
                            if should_skip_auto_dir_child(child_view) {
                                continue;
                            }
                            if let Some(dir) = first_strong_direction_in_node_view(child_view) {
                                return Some(dir);
                            }
                        }
                    }
                }
            }
        }
        return None;
    }
    let child_count = tree.child_count(handle);
    for idx in 0..child_count {
        let child_handle = tree.child(handle, idx);
        let Some(child_view) = pending_replacements
            .get(&child_handle)
            .map(|n| n.as_view())
            .or_else(|| tree.node(child_handle))
        else {
            continue;
        };
        if should_skip_auto_dir_child(child_view) {
            continue;
        }
        if let Some(dir) = first_strong_direction_in_tree_handle(
            tree,
            child_handle,
            pending_replacements,
            pending_children_edits,
        ) {
            return Some(dir);
        }
    }
    None
}

#[derive(Clone, Debug, Default)]
pub struct ResourceSpec {
    pub id: String,
    pub fetch_url: String,
    pub fetch_url_expr: Option<ProtoExpr>,
    pub stale_time_ms: u64,
    pub revalidate_on_focus: bool,
    pub loading_key: String,
    pub error_key: String,
    pub tags: Vec<String>,
    pub enabled_expr: Option<ProtoExpr>,
    pub append_key: String,
    pub cursor_key: String,
    pub max_retries: u32,
    pub retry_backoff_ms: u64,
    pub persist_mode: i32,
    pub entity_type: String,
}

impl ResourceSpec {
    pub fn from_proto(res: layout_rust_proto::ResourceView<'_>) -> Self {
        Self {
            id: res.id().to_str().unwrap_or_default().to_string(),
            fetch_url: res.fetch_url().to_str().unwrap_or_default().to_string(),
            fetch_url_expr: if res.has_fetch_url_expr() {
                Some(res.fetch_url_expr().to_owned())
            } else {
                None
            },
            stale_time_ms: res.stale_time_ms(),
            revalidate_on_focus: res.revalidate_on_focus(),
            loading_key: res.loading_key().to_str().unwrap_or_default().to_string(),
            error_key: res.error_key().to_str().unwrap_or_default().to_string(),
            tags: res
                .tags()
                .iter()
                .filter_map(|t| t.to_str().ok().map(|s| s.to_string()))
                .collect(),
            enabled_expr: if res.has_enabled_expr() {
                Some(res.enabled_expr().to_owned())
            } else {
                None
            },
            append_key: res.append_key().to_str().unwrap_or_default().to_string(),
            cursor_key: res.cursor_key().to_str().unwrap_or_default().to_string(),
            max_retries: res.max_retries(),
            retry_backoff_ms: res.retry_backoff_ms(),
            persist_mode: res.persist_mode().into(),
            entity_type: res.entity_type().to_str().unwrap_or_default().to_string(),
        }
    }

    /// Evaluates the effective request URL (`fetch_url_expr` if set, otherwise `fetch_url`).
    /// Returns `None` if the evaluated URL is empty or null (which treats the resource as
    /// disabled).
    pub fn resolve_fetch_url(&self, state_store: std::sync::Arc<StateStore>) -> Option<String> {
        if let Some(ref expr) = self.fetch_url_expr {
            let mut evaluator = ast_evaluator::AstEvaluator::new(state_store);
            let url = match evaluator.evaluate_view(expr.as_view()) {
                Ok(ast_evaluator::EvaluatedValue::Null) => String::new(),
                Ok(val) => val.coerce_to_string(),
                Err(_) => String::new(),
            };
            if url.is_empty() {
                None
            } else {
                Some(url)
            }
        } else if !self.fetch_url.is_empty() {
            Some(self.fetch_url.clone())
        } else {
            None
        }
    }

    /// Evaluates `enabled_expr` and `fetch_url_expr` via `AstEvaluator` against the provided
    /// `StateStore`. Returns `false` if `enabled_expr` evaluates falsy or if `fetch_url_expr`
    /// evaluates to an empty string.
    pub fn is_enabled(&self, state_store: std::sync::Arc<StateStore>) -> bool {
        if self.fetch_url_expr.is_some() && self.resolve_fetch_url(state_store.clone()).is_none() {
            return false;
        }
        let Some(ref expr) = self.enabled_expr else {
            return true;
        };
        let mut evaluator = ast_evaluator::AstEvaluator::new(state_store);
        match evaluator.evaluate_view(expr.as_view()) {
            Ok(val) => val.is_truthy(),
            Err(_) => false,
        }
    }
}

#[derive(Default, Debug)]
pub struct ResourceManager {
    specs: Mutex<HashMap<String, ResourceSpec>>,
    last_resolved_urls: Mutex<HashMap<String, Option<String>>>,
}

impl ResourceManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&self, spec: ResourceSpec) {
        self.specs.lock_recover().insert(spec.id.clone(), spec);
    }

    pub fn register_from_proto(&self, res: layout_rust_proto::ResourceView<'_>) {
        self.register(ResourceSpec::from_proto(res));
    }

    pub fn get_spec(&self, id: &str) -> Option<ResourceSpec> {
        self.specs.lock_recover().get(id).cloned()
    }

    pub fn clear(&self) {
        self.specs.lock_recover().clear();
        self.last_resolved_urls.lock_recover().clear();
    }

    pub fn take_specs(&self) -> HashMap<String, ResourceSpec> {
        std::mem::take(&mut *self.specs.lock_recover())
    }

    pub fn replace_specs(&self, specs: HashMap<String, ResourceSpec>) {
        *self.specs.lock_recover() = specs;
        self.last_resolved_urls.lock_recover().clear();
    }

    /// Checks whether resource `id` should be fetched by evaluating its `enabled_expr` and
    /// `fetch_url_expr` via `AstEvaluator`.
    pub fn is_resource_enabled(&self, id: &str, state_store: std::sync::Arc<StateStore>) -> bool {
        match self.get_spec(id) {
            Some(spec) => spec.is_enabled(state_store),
            None => true,
        }
    }

    /// Resolves the effective request URL for resource `id` against `state_store`.
    /// Returns `None` if the resource is unknown, disabled, or its `fetch_url_expr` evaluates to
    /// `""`.
    pub fn resolve_resource_url(
        &self,
        id: &str,
        state_store: std::sync::Arc<StateStore>,
    ) -> Option<String> {
        let spec = self.get_spec(id)?;
        if !spec.is_enabled(state_store.clone()) {
            return None;
        }
        spec.resolve_fetch_url(state_store)
    }

    /// Evaluates all registered resources that depend on any of `changed_keys` (via
    /// `fetch_url_expr` or `enabled_expr`) and returns the `(resource_id, resolved_url)` pairs
    /// whose effective enabled request URL changed to a non-empty URL.
    pub fn resources_to_refetch_for_changed_keys(
        &self,
        changed_keys: &[String],
        state_store: std::sync::Arc<StateStore>,
    ) -> Vec<(String, String)> {
        let specs: Vec<ResourceSpec> = self.specs.lock_recover().values().cloned().collect();
        let mut last_urls = self.last_resolved_urls.lock_recover();
        let mut out = Vec::new();
        for spec in specs {
            if spec.fetch_url_expr.is_none() && spec.enabled_expr.is_none() {
                continue;
            }
            let mut deps = Vec::new();
            if let Some(ref expr) = spec.fetch_url_expr {
                upb_parser::extract_dependencies(expr.as_view(), &mut deps);
            }
            if let Some(ref expr) = spec.enabled_expr {
                upb_parser::extract_dependencies(expr.as_view(), &mut deps);
            }
            if !changed_keys.iter().any(|k| deps.contains(k)) {
                continue;
            }
            let next_url = if spec.is_enabled(state_store.clone()) {
                spec.resolve_fetch_url(state_store.clone())
            } else {
                None
            };
            let prev_url = last_urls.insert(spec.id.clone(), next_url.clone()).flatten();
            if next_url != prev_url {
                if let Some(url) = next_url {
                    out.push((spec.id, url));
                }
            }
        }
        out
    }
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Object)
)]
#[derive(Default)]
pub struct AetherHostState {
    pub stream_id: Mutex<String>,
    pub root_node_id: Mutex<Option<String>>,
    pub reactive_ast_bindings: Mutex<HashMap<String, Vec<ReactiveBinding>>>,
    pub reactive_repeater_bindings: Mutex<HashMap<String, Vec<RepeaterBinding>>>,
    /// Reverse index `node_id -> [state_key]` for `reactive_ast_bindings` so
    /// `forget_nodes` only visits the state keys actually bound by the
    /// forgotten nodes rather than scanning every key bucket in the viewport.
    pub node_reactive_keys: Mutex<HashMap<String, Vec<String>>>,
    /// Reverse index `node_id -> [state_key]` for `reactive_repeater_bindings`.
    pub node_repeater_keys: Mutex<HashMap<String, Vec<String>>>,
    /// What each mounted repeater last expanded, keyed by the `Each` node's
    /// resolved id, so an items write can append or reconcile instead of
    /// rebuilding every instance. See `upb_parser::plan_repeater_update`.
    pub(crate) repeater_snapshots: Mutex<HashMap<String, upb_parser::RepeaterSnapshot>>,
    /// Initial window of a repeater the host may virtualize; 0 mounts every
    /// item. See [`Self::set_repeater_window`].
    pub repeater_window: std::sync::atomic::AtomicUsize,
    /// The last value each reactive binding produced, `node id -> attribute -> value`,
    /// so a re-evaluation can tell a real change from a repeat and a class re-merge can
    /// read one node's attributes without visiting every node.
    pub last_evaluated_values: Mutex<HashMap<String, HashMap<String, String>>>,
    pub node_template_styles: Mutex<HashMap<String, NodeTemplateStyle>>,
    pub resource_manager: ResourceManager,
    // `Arc` so the host callback runs with the slot's mutex released; see
    // `apply_data_update`.
    pub change_listener: Mutex<Option<std::sync::Arc<dyn LayoutChangeListener>>>,
    pub layout_cache: Mutex<Option<std::sync::Arc<LayoutCache>>>,
    /// Layout solver results kept across calls and frames (`layout_ffi::SolveCache`);
    /// `publish_edits` carries them across each edit batch.
    pub flex_solve_cache: std::sync::Arc<crate::layout_ffi::SolveCache>,
    pub active_theme: Mutex<HashMap<String, String>>,
    pub title: Mutex<String>,
    pub script_module: Mutex<String>,
    pub has_state_derivation: std::sync::atomic::AtomicBool,
    pub state_store: Mutex<Option<std::sync::Arc<StateStore>>>,
    /// Instance-expanded render tree, held entirely in UPB arena memory.
    ///
    /// This is the tree the clients actually render. It is *not* the template
    /// tree: repeaters and components are expanded into real arena nodes with
    /// their resolved instance ids and resolved attribute values, so a rendered
    /// node is always a genuine proto node that can be read zero-copy.
    ///
    /// `ArcSwapOption` because every node accessor crossing JNI loads this, and
    /// a mutex there would serialize rendering.
    pub render_tree: arc_swap::ArcSwapOption<crate::upb_node_tree::UpbNodeTree>,
    /// Serializes derive-and-publish sequences on `render_tree`. Readers never
    /// take it; two concurrent updaters must, or the second `store` would
    /// publish a tree derived from a base that no longer carries the first
    /// updater's edits.
    pub(crate) tree_edit_lock: Mutex<()>,
    /// The inherited text properties (a serialized `TextStyle`) this viewport's root inherits
    /// from the node it is mounted under in another viewport: a lazy view's
    /// ([`Self::inherit_text_from`]). Applied to every tree this viewport publishes.
    pub(crate) root_text_context: Mutex<Option<Vec<u8>>>,
    /// The `STYLE_PHASE_*` bits of every handle a publish reported changed and the host has not
    /// taken yet ([`Self::take_dirty_phases`]), unioned across publishes.
    pub(crate) dirty_phases: Mutex<DirtyPhases>,
    /// Lazily materialized archetype binding maps from `upb_parser::try_apply_cached_archetype`.
    /// When `Some`, the 7 per-node/per-key maps (`node_template_styles`, `reactive_ast_bindings`,
    /// `node_reactive_keys`, `last_evaluated_values`, `reactive_repeater_bindings`,
    /// `node_repeater_keys`, `repeater_snapshots`) are populated on the first reactive update
    /// rather than cloned eagerly during `mount()`.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) pending_archetype: Mutex<Option<std::sync::Arc<upb_parser::TemplateArchetype>>>,
    /// The lifecycle scopes of the screen this viewport shows and which are mounted
    /// (`crate::lifecycle`, STATE_SEMANTICS.md §11.1). Per viewport, so a sub-layout keeps its
    /// own.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) lifecycle: Mutex<crate::lifecycle::LifecycleState>,
    /// The MCP App embeds of the screen this viewport shows and their bridge sessions
    /// (`crate::mcp_apps`).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) mcp_apps: Mutex<crate::mcp_apps::McpAppState>,
    /// The agent tools of the screen this viewport shows (`crate::agent_tools`).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) agent_tools: Mutex<crate::agent_tools::AgentToolState>,
    /// Scopes this viewport's canvases in the script runtime's per-canvas
    /// state (published frames, in-flight ticks, `frame.scratch`), so two
    /// viewports -- or a trusted and an untrusted draw -- that use the same
    /// canvas id never share a frame. A render-tree snapshot keeps its
    /// source's scope so an outgoing screen's canvases carry on unchanged.
    pub(crate) canvas_scope: u64,
    /// The native asset scope this viewport's layouts ingest styles and tokens
    /// into (`token_resolver::ingest_native_asset_in_scope`): 0 for the host
    /// app, a developer host session's id for that session's viewports, so a
    /// response that arrives after its session closed never restyles the host.
    pub native_asset_scope: std::sync::atomic::AtomicU64,
    /// Per-`<svg>` playbacks (by node id) for root playback controls, so
    /// speed changes continue from the current frame (`canvas2d::SvgPlayback`).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) svg_playbacks: Mutex<HashMap<String, crate::canvas2d::SvgPlayback>>,
}

/// `AetherHostState::dirty_phases`: per changed handle, the union of the `STYLE_PHASE_*` bits of
/// every publish that reported it since the host last took it, for one tree generation.
#[derive(Default)]
pub(crate) struct DirtyPhases {
    pub(crate) generation: u32,
    pub(crate) phases: HashMap<i64, u8>,
}

/// Entries `DirtyPhases` holds before it forgets them all; a forgotten handle reads as
/// `STYLE_PHASE_ALL`, which is always safe.
pub(crate) const DIRTY_PHASES_CAP: usize = 1 << 16;

/// Source of `AetherHostState::canvas_scope`.
pub(crate) static NEXT_CANVAS_SCOPE: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(1);

impl std::fmt::Debug for AetherHostState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AetherHostState")
            .field("stream_id", &self.stream_id)
            .field("root_node_id", &self.root_node_id)
            .field("reactive_ast_bindings", &self.reactive_ast_bindings)
            .field("change_listener", &"<listener>")
            .field("active_theme", &self.active_theme)
            .finish()
    }
}

/// UI-thread cost checks; plain Rust (slice arguments, associated consts are not UniFFI types).
impl AetherHostState {
    /// Materializes the deferred `TemplateArchetype` binding/style maps into this viewport's
    /// mutable maps on the first reactive update or tree patch.
    #[inline]
    pub(crate) fn ensure_archetype_maps_materialized(&self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let pending = {
                let mut guard = self.pending_archetype.lock_recover();
                guard.take()
            };
            if let Some(arch) = pending {
                upb_parser::materialize_archetype_into_viewport(&arch, self);
            }
        }
    }

    /// Extracts pure-Rust arena and binding structures so a caller can drop them on a background
    /// thread while dropping `self` (and any JNI `GlobalRef` listeners it holds) on an attached
    /// JVM thread.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn take_heavy_resources_for_drop(&self) -> Box<dyn Send + 'static> {
        let tree = self.render_tree.swap(None);
        let pending = self.pending_archetype.lock_recover().take();
        let solve_cache = std::sync::Arc::clone(&self.flex_solve_cache);
        let ast = std::mem::take(&mut *self.reactive_ast_bindings.lock_recover());
        let rep = std::mem::take(&mut *self.reactive_repeater_bindings.lock_recover());
        let nrk = std::mem::take(&mut *self.node_reactive_keys.lock_recover());
        let nrepk = std::mem::take(&mut *self.node_repeater_keys.lock_recover());
        let snaps = std::mem::take(&mut *self.repeater_snapshots.lock_recover());
        let evals = std::mem::take(&mut *self.last_evaluated_values.lock_recover());
        let styles = std::mem::take(&mut *self.node_template_styles.lock_recover());
        Box::new((tree, pending, solve_cache, ast, rep, nrk, nrepk, snaps, evals, styles))
    }

    /// Upper bound on the work [`Self::can_apply_keys_inline`] lets a host run
    /// on its UI thread: attribute bindings re-evaluated plus nodes re-merged
    /// for `class.<id>.<cls>` writes.
    pub const INLINE_APPLY_MAX_WORK: usize = 32;

    /// Whether reconciling `keys` ([`Self::apply_changed_keys_outcome`]) is
    /// cheap enough for a host to run synchronously on its UI thread.
    ///
    /// `false` when any key feeds a repeater (a structural rebuild of
    /// unbounded size), when the keys touch more than
    /// [`Self::INLINE_APPLY_MAX_WORK`] bindings / class re-merges, or when a
    /// binding table is locked by another thread (the UI thread must never
    /// wait on a background reconcile). Only map lookups; never evaluates.
    pub fn can_apply_keys_inline(&self, keys: &[String]) -> bool {
        fn try_lock<T>(m: &Mutex<T>) -> Option<std::sync::MutexGuard<'_, T>> {
            match m.try_lock() {
                Ok(guard) => Some(guard),
                Err(std::sync::TryLockError::Poisoned(p)) => Some(p.into_inner()),
                Err(std::sync::TryLockError::WouldBlock) => None,
            }
        }
        if keys.len() > Self::INLINE_APPLY_MAX_WORK
            || keys.iter().any(|k| k == "_aether_tree_patches")
        {
            return false;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let Some(pending_guard) = try_lock(&self.pending_archetype) else {
                return false;
            };
            if let Some(ref arch) = *pending_guard {
                if keys.iter().any(|k| arch.reactive_repeater_bindings.contains_key(k)) {
                    return false;
                }
                let mut work = 0usize;
                for key in keys {
                    work += arch.reactive_ast_bindings.get(key).map_or(0, Vec::len);
                    if key.starts_with("class.") {
                        work += 1;
                    }
                    if work > Self::INLINE_APPLY_MAX_WORK {
                        return false;
                    }
                }
                return true;
            }
        }
        {
            let Some(repeaters) = try_lock(&self.reactive_repeater_bindings) else {
                return false;
            };
            if keys.iter().any(|k| repeaters.contains_key(k)) {
                return false;
            }
        }
        let Some(bindings) = try_lock(&self.reactive_ast_bindings) else {
            return false;
        };
        let mut work = 0usize;
        for key in keys {
            work += bindings.get(key).map_or(0, Vec::len);
            if key.starts_with("class.") {
                work += 1;
            }
            if work > Self::INLINE_APPLY_MAX_WORK {
                return false;
            }
        }
        true
    }

    /// Returns `(is_animated, target_fps)` for an `<svg>` node at `handle`.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn svg_animation_info(&self, handle: i64) -> (bool, i32) {
        let tree_guard = self.render_tree.load();
        let Some(tree) = tree_guard.as_ref() else {
            return (false, 0);
        };
        let Some(node) = tree.node(handle) else {
            return (false, 0);
        };
        if !node.has_svg_element() {
            return (false, 0);
        }
        let svg = node.svg_element();
        let mut is_anim = crate::canvas2d::svg_subtree_is_animated(svg);
        if !is_anim {
            for idx in 0..tree.child_count(handle) {
                let ch = tree.child(handle, idx);
                if let Some(ch_node) = tree.node(ch) {
                    if ch_node.has_svg_element()
                        && crate::canvas2d::svg_subtree_is_animated(ch_node.svg_element())
                    {
                        is_anim = true;
                        break;
                    }
                }
            }
        }
        if is_anim {
            let store = self
                .state_store
                .lock_recover()
                .clone()
                .unwrap_or_else(|| std::sync::Arc::new(StateStore::new()));
            is_anim = crate::canvas2d::svg_root_is_actively_playing(svg, &store);
        }
        (is_anim, svg.target_fps())
    }

    /// Compiles an `<svg>` node at `handle` into an `AE2D` (or `AE2S` chunked) binary display
    /// list for the given frame time and pointer state, under a trusted route budget.
    #[cfg(not(target_arch = "wasm32"))]
    #[allow(clippy::too_many_arguments)]
    pub fn eval_svg_display_list(
        &self,
        handle: i64,
        target_width: f32,
        target_height: f32,
        t_sec: f64,
        dt_sec: f64,
        pointer_x: f64,
        pointer_y: f64,
        pointer_down: bool,
    ) -> Vec<u8> {
        self.eval_svg_display_list_with_trust(
            handle,
            target_width,
            target_height,
            t_sec,
            dt_sec,
            pointer_x,
            pointer_y,
            pointer_down,
            true,
        )
    }

    /// As [`Self::eval_svg_display_list`], choosing [`crate::canvas2d::SceneBudget`] by
    /// `is_trusted`.
    #[cfg(not(target_arch = "wasm32"))]
    #[allow(clippy::too_many_arguments)]
    pub fn eval_svg_display_list_with_trust(
        &self,
        handle: i64,
        target_width: f32,
        target_height: f32,
        t_sec: f64,
        dt_sec: f64,
        pointer_x: f64,
        pointer_y: f64,
        pointer_down: bool,
        is_trusted: bool,
    ) -> Vec<u8> {
        let tree_guard = self.render_tree.load();
        let Some(tree) = tree_guard.as_ref() else {
            return Vec::new();
        };
        let Some(node) = tree.node(handle) else {
            return Vec::new();
        };
        if !node.has_svg_element() {
            return Vec::new();
        }
        let store = self
            .state_store
            .lock_recover()
            .clone()
            .unwrap_or_else(|| std::sync::Arc::new(StateStore::new()));
        let frame = crate::ast_evaluator::CelFrameContext {
            t: t_sec,
            dt: dt_sec,
            pointer_x,
            pointer_y,
            pointer_down,
            pointer_vx: 0.0,
            pointer_vy: 0.0,
        };
        let mut extra_children = Vec::new();
        for idx in 0..tree.child_count(handle) {
            let ch = tree.child(handle, idx);
            if let Some(ch_node) = tree.node(ch) {
                if ch_node.has_svg_element() {
                    extra_children.push(ch_node.svg_element());
                }
            }
        }
        let node_id = node.id().to_str().unwrap_or_default().to_string();
        let is_dark = store
            .get_state("sys.theme".to_string())
            .is_some_and(|s| s.trim().trim_matches('"').eq_ignore_ascii_case("dark"));
        let parent_h = tree.parent(handle);
        let parent_node = tree.node(parent_h);
        let is_doc_muted_icon = node_id.starts_with("ae_doc_")
            || node_id.starts_with("ae_sb_")
            || node_id.starts_with("ae_code_copy")
            || node.class_selectors().iter().any(|c| {
                matches!(
                    c.to_str().unwrap_or(""),
                    "ae-doc-search-btn" | "ae-doc-category-chevron" | "ae-code-copy"
                )
            })
            || parent_node.is_some_and(|p| {
                let pid = p.id().to_str().unwrap_or("");
                pid.starts_with("ae_doc_")
                    || pid.starts_with("ae_sb_")
                    || pid.starts_with("ae_code_copy")
                    || p.class_selectors().iter().any(|c| {
                        matches!(
                            c.to_str().unwrap_or(""),
                            "ae-doc-search-btn" | "ae-doc-category-chevron" | "ae-code-copy"
                        )
                    })
            });
        let current_color = if is_doc_muted_icon {
            if is_dark {
                0xFF94_A3B8
            } else {
                0xFF47_5569
            }
        } else if is_dark {
            0xFFE2_E8F0
        } else {
            0xFF00_0000
        };
        let mut playbacks = self.svg_playbacks.lock_recover();
        // Bounded: a long-lived viewport that churns through ids starts over.
        if playbacks.len() >= 1024 && !playbacks.contains_key(&node_id) {
            playbacks.clear();
        }
        let playback = playbacks.entry(node_id).or_default();
        crate::canvas2d::compile_svg_scene(
            node.svg_element(),
            &extra_children,
            &store,
            Some(&frame),
            target_width,
            target_height,
            Some(playback),
            current_color,
            crate::canvas2d::SceneBudget::for_route(is_trusted),
        )
        .into_bytes()
    }

    /// Returns `(width, height, animate, target_fps)` for a `<canvas>` node at `handle`.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn canvas_2d_info(&self, handle: i64) -> (f32, f32, bool, i32) {
        let tree_guard = self.render_tree.load();
        let Some(tree) = tree_guard.as_ref() else {
            return (300.0, 150.0, false, 0);
        };
        let Some(node) = tree.node(handle) else {
            return (300.0, 150.0, false, 0);
        };
        if !node.has_canvas_2d() {
            return (300.0, 150.0, false, 0);
        }
        let c2d = node.canvas_2d();
        let store = self
            .state_store
            .lock_recover()
            .clone()
            .unwrap_or_else(|| std::sync::Arc::new(StateStore::new()));
        let eval_dim = |present: bool, expr: crate::ProtoExprView<'_>, default: f32| -> f32 {
            if !present {
                return default;
            }
            match crate::ast_evaluator::eval_expr_with_frame(Some(expr), &store, None) {
                crate::ast_evaluator::EvaluatedValue::Number(d) if d.is_finite() && d > 0.0 => {
                    d as f32
                }
                crate::ast_evaluator::EvaluatedValue::String(s) => s
                    .trim()
                    .trim_end_matches("px")
                    .parse::<f32>()
                    .ok()
                    .filter(|&v| v > 0.0)
                    .unwrap_or(default),
                _ => default,
            }
        };
        let w = eval_dim(c2d.has_width(), c2d.width(), 300.0);
        let h = eval_dim(c2d.has_height(), c2d.height(), 150.0);
        (w, h, c2d.animate(), c2d.target_fps())
    }

    /// Executes the `<canvas>` node's draw callback (or `draw_expr`) and returns the
    /// `AE2D` binary display list for the frame.
    #[cfg(not(target_arch = "wasm32"))]
    #[allow(clippy::too_many_arguments)]
    pub fn eval_canvas_display_list(
        &self,
        handle: i64,
        width: f64,
        height: f64,
        dpr: f64,
        t_sec: f64,
        dt_sec: f64,
        pointer_x: f64,
        pointer_y: f64,
        pointer_down: bool,
        is_trusted: bool,
    ) -> Vec<u8> {
        let (canvas_id, draw_fn, animate, target_fps) = {
            let tree_guard = self.render_tree.load();
            let Some(tree) = tree_guard.as_ref() else {
                return Vec::new();
            };
            let Some(node) = tree.node(handle) else {
                return Vec::new();
            };
            if !node.has_canvas_2d() {
                return Vec::new();
            }
            let cid = node.id().to_str().unwrap_or_default();
            let cid_str =
                if cid.is_empty() { format!("canvas_{}", handle) } else { cid.to_string() };
            let c2d = node.canvas_2d();
            (
                self.canvas_runtime_key(&cid_str, is_trusted),
                c2d.draw_fn().to_str().unwrap_or_default().to_string(),
                c2d.animate(),
                c2d.target_fps(),
            )
        };
        if draw_fn.is_empty() {
            return Vec::new();
        }
        let store = self
            .state_store
            .lock_recover()
            .clone()
            .unwrap_or_else(|| std::sync::Arc::new(StateStore::new()));
        let cache = self.layout_cache.lock_recover().clone();
        // Every trusted namespace maps to the one trusted realm the screen's
        // script module runs in; an untrusted canvas gets its own realm. The
        // dedicated namespace means a runaway draw poisons only canvases.
        let namespace = "canvas";
        // An animating canvas is pipelined: this call returns the newest
        // finished frame and the tick runs for a later vsync, so the UI thread
        // never waits on the script thread. A static canvas, or an animated
        // one drawn still under reduced motion (the host then doesn't mark
        // any canvas animating), draws synchronously so the frame it asked
        // for is the one it gets.
        let pipelined = animate && BoaRuntime::animating_canvas_count() > 0;
        let run_draw = || {
            BoaRuntime::execute_canvas_draw(
                &canvas_id,
                &draw_fn,
                store.clone(),
                cache.clone(),
                namespace.to_string(),
                is_trusted,
                t_sec,
                dt_sec,
                width,
                height,
                dpr,
                pointer_x,
                pointer_y,
                pointer_down,
                0.0,
                0.0,
                pipelined,
                target_fps,
            )
        };
        // A failed draw keeps the canvas's previous frame, as on the web (a
        // `<canvas>` keeps its pixels when `onDraw` throws or overruns the
        // ceiling). Before the first frame there is nothing to keep.
        let previous_frame =
            || BoaRuntime::last_canvas_frame(namespace, &canvas_id).unwrap_or_default();
        match run_draw() {
            Ok(bytes) => bytes,
            Err(e) if e.contains("not found") => {
                // The realm doesn't have the module's draw fns: an untrusted
                // realm that never loaded it, or a trusted one rebuilt by an
                // engine sweep. Load the module into the canvas's own realm,
                // at most once per (module, trust, engine generation), so a
                // genuinely missing fn doesn't re-run the module every frame.
                let script = self.get_script_module();
                if !script.trim().is_empty() && claim_canvas_module_load(&script, is_trusted) {
                    let loaded = BoaRuntime::execute_module(
                        &script,
                        store.clone(),
                        cache.clone(),
                        namespace.to_string(),
                        is_trusted,
                    );
                    if let Err(load_err) = loaded {
                        aether_warn!("[Aether Canvas Error] loading script module: {}", load_err);
                    } else if let Ok(bytes) = run_draw() {
                        return bytes;
                    }
                }
                aether_warn!("[Aether Canvas Error] {}: {}", draw_fn, e);
                previous_frame()
            }
            Err(e) => {
                aether_warn!("[Aether Canvas Error] {}: {}", draw_fn, e);
                previous_frame()
            }
        }
    }

    /// The id the script runtime keys canvas `canvas_id`'s state by: scoped
    /// to this viewport and to the realm (trusted or not) that draws it.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn canvas_runtime_key(&self, canvas_id: &str, is_trusted: bool) -> String {
        format!("{}#{}{}", canvas_id, self.canvas_scope, if is_trusted { "" } else { "~u" })
    }
}

/// Records that the script module `script` is being loaded into the
/// `is_trusted` canvas realm for the current realm generation; returns
/// `false` if that already happened (the draw fn is then genuinely missing).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn claim_canvas_module_load(script: &str, is_trusted: bool) -> bool {
    use std::hash::{Hash, Hasher};
    static LOADS: Mutex<Vec<(u64, bool, u64)>> = Mutex::new(Vec::new());
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    script.hash(&mut hasher);
    let key = (hasher.finish(), is_trusted, BoaRuntime::realm_generation());
    let mut loads = LOADS.lock_recover();
    // Entries from earlier generations are stale.
    loads.retain(|&(_, _, generation)| generation == key.2);
    if loads.contains(&key) {
        return false;
    }
    loads.push(key);
    true
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
impl AetherHostState {
    #[cfg_attr(
        all(
            feature = "uniffi_bindings",
            any(
                target_os = "ios",
                target_os = "android",
                target_os = "macos",
                target_os = "linux"
            )
        ),
        uniffi::constructor
    )]
    pub fn new() -> Self {
        Self {
            stream_id: Mutex::new(String::new()),
            root_node_id: Mutex::new(None),
            reactive_ast_bindings: Mutex::new(HashMap::new()),
            reactive_repeater_bindings: Mutex::new(HashMap::new()),
            node_reactive_keys: Mutex::new(HashMap::new()),
            node_repeater_keys: Mutex::new(HashMap::new()),
            repeater_snapshots: Mutex::new(HashMap::new()),
            repeater_window: std::sync::atomic::AtomicUsize::new(0),
            last_evaluated_values: Mutex::new(HashMap::new()),
            node_template_styles: Mutex::new(HashMap::new()),
            resource_manager: ResourceManager::new(),
            change_listener: Mutex::new(None),
            layout_cache: Mutex::new(None),
            flex_solve_cache: Default::default(),
            active_theme: Mutex::new(HashMap::new()),
            title: Mutex::new(String::new()),
            script_module: Mutex::new(String::new()),
            has_state_derivation: std::sync::atomic::AtomicBool::new(false),
            state_store: Mutex::new(None),
            render_tree: arc_swap::ArcSwapOption::empty(),
            tree_edit_lock: Mutex::new(()),
            root_text_context: Mutex::new(None),
            dirty_phases: Mutex::default(),
            #[cfg(not(target_arch = "wasm32"))]
            pending_archetype: Mutex::new(None),
            #[cfg(not(target_arch = "wasm32"))]
            lifecycle: Mutex::default(),
            #[cfg(not(target_arch = "wasm32"))]
            mcp_apps: Mutex::default(),
            #[cfg(not(target_arch = "wasm32"))]
            agent_tools: Mutex::default(),
            canvas_scope: NEXT_CANVAS_SCOPE.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            native_asset_scope: std::sync::atomic::AtomicU64::new(0),
            #[cfg(not(target_arch = "wasm32"))]
            svg_playbacks: Mutex::new(HashMap::new()),
        }
    }

    /// Creates a lightweight read-only snapshot of this viewport's current `render_tree`
    /// (`Arc<UpbNodeTree>`), root node id, theme variables, title, and state store reference.
    ///
    /// Used by Android's `AnimatedContent` screen transitions so the outgoing screen's
    /// `UpbNodeTree` arena stays alive and readable under its own viewport handle while the
    /// incoming screen replaces the live viewport's `render_tree`.
    pub fn snapshot_render_tree(&self) -> Self {
        let out = Self {
            stream_id: Mutex::new(self.stream_id.lock_recover().clone()),
            root_node_id: Mutex::new(self.root_node_id.lock_recover().clone()),
            reactive_ast_bindings: Mutex::new(HashMap::new()),
            reactive_repeater_bindings: Mutex::new(HashMap::new()),
            node_reactive_keys: Mutex::new(HashMap::new()),
            node_repeater_keys: Mutex::new(HashMap::new()),
            repeater_snapshots: Mutex::new(HashMap::new()),
            repeater_window: std::sync::atomic::AtomicUsize::new(0),
            last_evaluated_values: Mutex::new(HashMap::new()),
            node_template_styles: Mutex::new(HashMap::new()),
            resource_manager: ResourceManager::new(),
            change_listener: Mutex::new(None),
            layout_cache: Mutex::new(None),
            flex_solve_cache: Default::default(),
            active_theme: Mutex::new(self.active_theme.lock_recover().clone()),
            title: Mutex::new(self.title.lock_recover().clone()),
            script_module: Mutex::new(String::new()),
            has_state_derivation: std::sync::atomic::AtomicBool::new(false),
            state_store: Mutex::new(self.state_store.lock_recover().clone()),
            render_tree: arc_swap::ArcSwapOption::from(self.render_tree.load_full()),
            tree_edit_lock: Mutex::new(()),
            root_text_context: Mutex::new(self.root_text_context.lock_recover().clone()),
            dirty_phases: Mutex::default(),
            #[cfg(not(target_arch = "wasm32"))]
            pending_archetype: Mutex::new(None),
            // A snapshot only renders the outgoing tree; it runs no scopes.
            #[cfg(not(target_arch = "wasm32"))]
            lifecycle: Mutex::default(),
            #[cfg(not(target_arch = "wasm32"))]
            mcp_apps: Mutex::default(),
            #[cfg(not(target_arch = "wasm32"))]
            agent_tools: Mutex::default(),
            canvas_scope: self.canvas_scope,
            native_asset_scope: std::sync::atomic::AtomicU64::new(
                self.native_asset_scope.load(std::sync::atomic::Ordering::Relaxed),
            ),
            // The outgoing screen's animations carry on where they were.
            #[cfg(not(target_arch = "wasm32"))]
            svg_playbacks: Mutex::new(self.svg_playbacks.lock_recover().clone()),
        };
        out
    }

    pub fn get_title(&self) -> String {
        self.title.lock_recover().clone()
    }

    /// Tags this viewport with a developer host session's native asset scope
    /// (`aether_native_assets_begin_session`), or 0 for the host app.
    pub fn set_native_asset_scope(&self, scope: u64) {
        self.native_asset_scope.store(scope, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn set_title(&self, title: String) {
        let mut slot = self.title.lock_recover();
        *slot = title;
    }

    pub fn get_script_module(&self) -> String {
        self.script_module.lock_recover().clone()
    }

    pub fn set_script_module(&self, script: String) {
        let has_script = !script.trim().is_empty();
        self.has_state_derivation.store(has_script, std::sync::atomic::Ordering::Relaxed);
        let mut slot = self.script_module.lock_recover();
        *slot = script;
    }

    pub fn get_theme_variable(&self, key: String) -> Option<String> {
        self.active_theme.lock_recover().get(&key).cloned()
    }

    pub fn set_theme_variable(&self, key: String, value: String) {
        self.active_theme.lock_recover().insert(key, value);
    }
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
impl AetherHostState {
    pub fn set_layout_cache(&self, cache: std::sync::Arc<LayoutCache>) {
        let mut slot = self.layout_cache.lock_recover();
        *slot = Some(cache);
    }

    pub fn set_state_store(&self, state_store: std::sync::Arc<StateStore>) {
        let mut slot = self.state_store.lock_recover();
        *slot = Some(state_store);
    }

    /// Registers a host [`AetherLocaleFormatter`] on this viewport's [`StateStore`].
    pub fn set_locale_formatter(&self, formatter: Box<dyn AetherLocaleFormatter>) {
        let store_opt = self.state_store.lock_recover().clone();
        if let Some(store) = store_opt {
            store.set_locale_formatter(formatter);
        }
    }

    /// Bumps the locale generation counter on this viewport's [`StateStore`], refreshes
    /// `sys.deviceLocale`, re-evaluates all locale-dependent bindings (`sys.deviceLocale`),
    /// and returns the changed node handles.
    pub fn bump_locale_generation(&self) -> Vec<i64> {
        self.ensure_archetype_maps_materialized();
        let store_opt = self.state_store.lock_recover().clone();
        let Some(store) = store_opt else {
            return Vec::new();
        };
        store.bump_locale_generation();
        // Clear cached last_evaluated_values for bindings subscribed to sys.deviceLocale
        // so even when sys.deviceLocale had the same string value or was refreshed in place,
        // the re-evaluation publishes any changed formatted text.
        {
            let bindings = self.reactive_ast_bindings.lock_recover();
            if let Some(locale_bindings) =
                bindings.get(aether_common::constants::KEY_SYS_DEVICE_LOCALE)
            {
                let mut last_vals = self.last_evaluated_values.lock_recover();
                for b in locale_bindings {
                    if let Some(node_map) = last_vals.get_mut(&b.node_id) {
                        node_map.remove(&b.attribute_name);
                    }
                }
            }
        }
        self.apply_changed_keys_handles(vec![
            aether_common::constants::KEY_SYS_DEVICE_LOCALE.to_string()
        ])
        .unwrap_or_default()
    }

    pub fn register_listener(&self, listener: Box<dyn LayoutChangeListener>) {
        let mut slot = self.change_listener.lock_recover();
        *slot = Some(std::sync::Arc::from(listener));
    }

    pub fn unregister_listener(&self) {
        let mut slot = self.change_listener.lock_recover();
        *slot = None;
    }

    pub fn get_raw_pointer(&self) -> u64 {
        self as *const Self as u64
    }

    /// Applies a typed batch of tree edits (a serialized `TreePatches`) and
    /// returns the handles whose node or child run changed; see
    /// [`upb_parser::apply_tree_patches`].
    pub fn apply_tree_patches(&self, patches: Vec<u8>) -> Result<Vec<i64>, AetherError> {
        upb_parser::apply_tree_patches(&patches, self)
            .map(|delta| delta.changed_handles)
            .map_err(|details| AetherError::ParseError { details })
    }

    /// Stringly adapter over [`AetherHostState::apply_tree_patches`] for
    /// hosts that build test fixtures from attribute maps: `operation` 0
    /// inserts (appends) a node lowered from `attributes`, 1 re-lowers
    /// `attributes` onto the existing node, 2 removes it.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_patch_instruction(
        &self,
        operation: i32,
        parent_id: String,
        node_id: String,
        node_type: i32,
        attributes: HashMap<String, String>,
        actions: HashMap<String, String>,
        state_bindings: HashMap<String, String>,
    ) {
        use protobuf::Serialize as _;
        let mut patch = ProtoTreePatch::new();
        match operation {
            0 => {
                let mut insert = patch.insert_mut();
                insert.set_parent_id(parent_id);
                insert.set_index(-1);
                insert.set_node(create_proto_node(
                    &node_id,
                    ClientNodeType::from_i32(node_type),
                    &attributes,
                    &actions,
                    &state_bindings,
                ));
            }
            1 => {
                let Some(mut node) = self.get_node_proto(&node_id) else {
                    aether_warn!(
                        "[AetherHostState] apply_patch_instruction: no node '{}'",
                        node_id
                    );
                    return;
                };
                node.children_mut().clear();
                apply_attributes_to_proto_node(
                    node.as_mut(),
                    &attributes,
                    &HashMap::new(),
                    &HashMap::new(),
                    false,
                );
                let mut update = patch.update_mut();
                update.set_node_id(node_id);
                update.set_node(node);
            }
            2 => patch.remove_mut().set_node_id(node_id),
            _ => return,
        }
        let mut patches = ProtoTreePatches::new();
        patches.patches_mut().push(patch);
        if let Err(e) = self.apply_tree_patches(patches.serialize().unwrap_or_default()) {
            aether_warn!("[AetherHostState] apply_patch_instruction failed: {:?}", e);
        }
    }

    pub fn get_root_node_id(&self) -> Option<String> {
        self.root_node_id.lock_recover().clone()
    }

    pub fn apply_data_update(
        &self,
        updates: HashMap<String, String>,
    ) -> Result<Vec<PropertyPatch>, AetherError> {
        self.apply_data_update_outcome(updates).map(|outcome| outcome.patches)
    }

    /// Reconciles the tree with keys that already changed in the state store
    /// (see [`Self::apply_changed_keys_outcome`]); nothing is written.
    pub fn apply_changed_keys(&self, keys: Vec<String>) -> Result<Vec<PropertyPatch>, AetherError> {
        self.apply_changed_keys_outcome(keys).map(|outcome| outcome.patches)
    }

    /// Reconciles the tree with keys that already changed in the state store
    /// and returns the handles of every node a renderer has to invalidate
    /// (`TreeDelta::changed_handles`: sorted, deduplicated, live in the
    /// published tree). This is the contract both mobile renderers invalidate
    /// from, synchronously and in the same frame as the write -- Android via
    /// JNI and iOS via the C ABI fast path, which falls back to this.
    pub fn apply_changed_keys_handles(&self, keys: Vec<String>) -> Result<Vec<i64>, AetherError> {
        self.reconcile_changed_keys(keys, false).map(|outcome| outcome.delta.changed_handles)
    }

    /// Makes `dark` the active color scheme and restyles the published tree for it
    /// ([`crate::upb_node_tree::UpbNodeTree::with_restyled_slots`]): every shared style is
    /// re-resolved for the scheme, and the handles of the nodes whose resolved paint changed
    /// (the ones that use a theme-varying color token) are returned for the renderer to
    /// invalidate. Nothing is re-fetched or re-merged, and layout is unaffected: the themed
    /// tokens are colors. Walks the whole tree, so a host calls it when its scheme changes (and
    /// once after mount), not on every environment update.
    pub fn apply_color_scheme(&self, dark: bool) -> Vec<i64> {
        crate::token_resolver::set_color_scheme_dark(dark);
        self.publish_restyle().changed_handles
    }

    /// Turns high contrast on or off and restyles the published tree for it, exactly like
    /// [`Self::apply_color_scheme`]: shared styles re-resolve their color tokens against the
    /// `<key>.hc` / `<key>.hc.dark` values (see `token_resolver::TokenTheme` for the fallback
    /// chain), and the handles of the nodes whose paint changed are returned. Paint-only.
    pub fn apply_contrast(&self, high: bool) -> Vec<i64> {
        crate::token_resolver::set_high_contrast(high);
        self.publish_restyle().changed_handles
    }

    /// Makes this viewport's root inherit the text properties in effect for the children of
    /// `node_handle` in `parent`'s tree, as a lazy view's content inherits from the lazy view
    /// on the web. Call it when mounting a lazy view's layout into this viewport (before or
    /// after the layout is applied). Returns the handles of the nodes whose style changed.
    pub fn inherit_text_from(
        &self,
        parent: std::sync::Arc<AetherHostState>,
        node_handle: i64,
    ) -> Vec<i64> {
        let context = parent
            .current_render_tree()
            .and_then(|tree| tree.text_context_bytes_below(node_handle));
        *self.root_text_context.lock_recover() = context.clone();
        let _serialized = self.tree_edit_lock.lock_recover();
        let Some(tree) = self.render_tree.load_full() else {
            return Vec::new();
        };
        if tree.root_text_context_bytes() == context.as_deref() {
            return Vec::new();
        }
        let (next, delta) = tree.with_root_text_context(context);
        let next = std::sync::Arc::new(next);
        self.flex_solve_cache.invalidate_edits(&tree, &next, &delta.changed_handles);
        if !delta.changed_handles.is_empty() {
            self.record_dirty_phases(&next, &delta);
        }
        let previous = self.render_tree.swap(Some(next));
        deferred_drop::defer_drop((previous, tree));
        delta.changed_handles
    }
}

impl AetherHostState {
    /// Returns the currently published [`crate::upb_node_tree::UpbNodeTree`], if any.
    pub fn current_render_tree(&self) -> Option<std::sync::Arc<crate::upb_node_tree::UpbNodeTree>> {
        self.render_tree.load_full()
    }

    /// Publishes [`crate::upb_node_tree::UpbNodeTree::with_restyled_slots`] of the current tree
    /// when it changes any node. Serialized with [`Self::publish_edits`].
    pub fn publish_restyle(&self) -> crate::upb_node_tree::TreeDelta {
        let _serialized = self.tree_edit_lock.lock_recover();
        let Some(tree) = self.render_tree.load_full() else {
            return crate::upb_node_tree::TreeDelta::default();
        };
        let (next, delta) = tree.with_restyled_slots();
        if delta.changed_handles.is_empty() {
            return crate::upb_node_tree::TreeDelta {
                revision: tree.revision(),
                ..Default::default()
            };
        }
        let next = std::sync::Arc::new(next);
        // Before publishing, so a solve still on `tree` stops matching the cache.
        self.flex_solve_cache.invalidate_edits(&tree, &next, &delta.changed_handles);
        self.record_dirty_phases(&next, &delta);
        let previous = self.render_tree.swap(Some(next));
        // The last reference to the previous tree usually frees the arenas the edit released.
        deferred_drop::defer_drop((previous, tree));
        delta
    }

    /// Unions `delta`'s phases into [`Self::dirty_phases`] for the host to take.
    pub(crate) fn record_dirty_phases(
        &self,
        tree: &crate::upb_node_tree::UpbNodeTree,
        delta: &crate::upb_node_tree::TreeDelta,
    ) {
        let mut dirty = self.dirty_phases.lock_recover();
        if dirty.generation != tree.generation() {
            dirty.phases.clear();
            dirty.generation = tree.generation();
        }
        if dirty.phases.len() + delta.changed_handles.len() > DIRTY_PHASES_CAP {
            dirty.phases.clear();
        }
        for (i, &handle) in delta.changed_handles.iter().enumerate() {
            *dirty.phases.entry(handle).or_insert(0) |= delta.phases_at(i);
        }
    }

    /// The `STYLE_PHASE_*` bits of each of `handles` (handles a data update, patch or restyle
    /// just reported changed), and forgets them: the union over every publish that reported the
    /// handle since it was last taken. A handle with nothing recorded (taken already, from
    /// another generation, or forgotten at the cap) reads as `STYLE_PHASE_ALL`. A host that
    /// sees no `LAYOUT` / `TEXT` bit for a node can keep its measured layout and repaint only.
    pub fn take_dirty_phases(&self, handles: &[i64]) -> Vec<u8> {
        let mut dirty = self.dirty_phases.lock_recover();
        handles
            .iter()
            .map(|h| dirty.phases.remove(h).unwrap_or(crate::token_resolver::STYLE_PHASE_ALL))
            .collect()
    }
}
