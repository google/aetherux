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

// Pure Rust layout applicator and dependency tracking engine.
// Replaces the legacy C-based UPB parser, providing 100% type-safe, FFI-free execution.

use crate::layout_proto::tree_patch::OpOneof;
use crate::upb_node_tree::{
    copy_node_shallow, ChildSpec, NodeHandle, TreeDelta, TreeEdit, UpbNodeTree, INVALID_NODE_HANDLE,
};
use crate::ATTR_CLASS_EXPR;
use crate::{
    aether_build_version, ast_evaluator, layout_proto, AetherHostState, ExprKindOneof,
    LayoutResponse as ProtoLayoutResponse, LockRecover, ProtoExprView, ProtoRepositoryBundle,
    ReactiveBinding, RwLockRecover, StateStore, UINodeView, UIScreen as ProtoUiScreen,
};
use protobuf::AsMut as _;
use protobuf::AsView as _;
use protobuf::Parse as _;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

pub(crate) static TEMPLATE_ARCHETYPES_ENABLED: AtomicBool = AtomicBool::new(true);

pub fn set_template_archetypes_enabled(enabled: bool) {
    TEMPLATE_ARCHETYPES_ENABLED.store(enabled, Ordering::Release);
}

#[inline]
pub fn template_archetypes_enabled() -> bool {
    TEMPLATE_ARCHETYPES_ENABLED.load(Ordering::Acquire)
}

pub(crate) const MAX_TEMPLATE_ARCHETYPES: usize = 64;

pub(crate) type InitialStateEntry = (String, String, Arc<ast_evaluator::EvaluatedValue>, bool);

pub(crate) struct TemplateArchetype {
    pub(crate) title: String,
    pub(crate) script_module: String,
    pub(crate) root_node_id: String,
    pub(crate) initial_state: Vec<InitialStateEntry>,
    pub(crate) initial_entities_delta: Option<Arc<crate::ProtoStateDelta>>,
    pub(crate) external_arena_sets: Vec<(String, u64)>,
    pub(crate) deferred_state_delta: Option<Arc<crate::ProtoStateDelta>>,
    /// `LayoutResponse.streamed_suspense_ids` of the frame 0 this archetype came from
    /// (`crate::layout_stream`), marked pending on every apply.
    pub(crate) streamed_suspense_ids: Vec<String>,
    pub(crate) effective_locale: Option<String>,
    pub(crate) effective_dir: Option<&'static str>,
    /// `LayoutResponse.base_path` / `url_style` (`sys.base_path`, `sys.url_style`).
    pub(crate) url_base: Option<(String, String)>,
    pub(crate) screen_messages: Arc<BTreeMap<String, aether_common::i18n_message::I18nMessage>>,
    pub(crate) media_queries: Vec<(String, crate::expr_proto::Expr)>,
    pub(crate) resources: Vec<crate::ResourceSpec>,
    pub(crate) entity_bindings: Vec<crate::EntityBindingSpec>,
    pub(crate) derived_bindings: Vec<crate::DerivedBindingSpec>,
    /// `UIScreen.command_table`, each value a serialized `CommandList`.
    pub(crate) command_table: HashMap<String, Vec<u8>>,
    /// `UIScreen.lifecycle_scopes`, installed (none mounted) on every apply from the archetype.
    pub(crate) lifecycle_scopes: Arc<Vec<crate::lifecycle::LifecycleScopeSpec>>,
    /// `UIScreen.mcp_app_embeds`, installed on every apply from the archetype (the render tree
    /// carries none).
    pub(crate) mcp_app_embeds: Arc<Vec<crate::mcp_apps::McpAppEmbedSpec>>,
    /// `UIScreen.agent_tools`, installed on every apply from the archetype (the render tree
    /// carries none).
    pub(crate) agent_tools: Arc<Vec<crate::agent_tools::AgentToolSpec>>,
    pub(crate) node_template_styles: HashMap<String, crate::NodeTemplateStyle>,
    pub(crate) reactive_ast_bindings: HashMap<String, Vec<ReactiveBinding>>,
    pub(crate) node_reactive_keys: HashMap<String, Vec<String>>,
    pub(crate) last_evaluated_values: HashMap<String, HashMap<String, String>>,
    pub(crate) reactive_repeater_bindings: HashMap<String, Vec<crate::RepeaterBinding>>,
    pub(crate) node_repeater_keys: HashMap<String, Vec<String>>,
    pub(crate) repeater_snapshots: HashMap<String, RepeaterSnapshot>,
    pub(crate) tree: UpbNodeTree,
    pub(crate) overwritten_keys: HashSet<String>,
    pub(crate) env_fingerprint: u64,
}

/// Seeds `UIScreen.initial_state` when template archetypes are disabled, enforcing
/// `StateWriteGate` (`LayoutCommand`).
pub(crate) fn seed_screen_initial_state_ungrouped(
    screen: layout_proto::UIScreenView<'_>,
    state_store: &StateStore,
    trusted: bool,
) {
    for (key_str, lit_val) in screen.initial_state() {
        let raw_key = key_str.to_str().unwrap_or_default();
        let Some(key) =
            crate::gated_state_key_str(raw_key, trusted, crate::StateWriteSource::LayoutCommand)
        else {
            continue;
        };
        let already_seeded_storage = if key.starts_with("session.") || key.starts_with("storage.") {
            state_store.get_state(key.clone()).is_some()
        } else if key.starts_with("sandbox.session.") || key.starts_with("sandbox.storage.") {
            state_store.is_active_sandbox_key(&key)
        } else {
            false
        };
        if already_seeded_storage
            || (key.starts_with(aether_literal_json::EXPERIMENT_FLAG_PREFIX)
                && state_store.has_device_experiment(&key))
        {
            continue;
        }
        // `LiteralValue` carries scalars, `list_value`, and `struct_value`.
        // Ingest directly into `StateStore` as a pre-decoded `EvaluatedValue`.
        let ev = crate::entity_arena::literal_value_to_evaluated(&lit_val);
        aether_debug!("[UPB Initial State] {} -> {:?}", key, ev);
        if !trusted && key.starts_with(aether_common::constants::SECURITY_SANDBOX_PREFIX) {
            state_store.record_sandbox_key(key.clone());
        }
        state_store.set_evaluated_state(key, ev);
    }
}

/// Copies a layout's `base_path` / `url_style` into `sys.base_path` /
/// `sys.url_style` (`None`: the layout carried neither, and the store keeps
/// what it has).
fn apply_url_base_state(state_store: &crate::StateStore, url_base: Option<&(String, String)>) {
    if let Some((base_path, url_style)) = url_base {
        state_store
            .set_state(aether_common::constants::KEY_SYS_BASE_PATH.to_string(), base_path.clone());
        state_store
            .set_state(aether_common::constants::KEY_SYS_URL_STYLE.to_string(), url_style.clone());
    }
}

pub(crate) static NEXT_ARCHETYPE_ID: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(1);

pub(crate) struct TemplateArchetypeCacheEntry {
    pub(crate) key: (u64, usize),
    pub(crate) archetype: Arc<TemplateArchetype>,
}

pub(crate) static TEMPLATE_ARCHETYPE_CACHE: OnceLock<Mutex<Vec<TemplateArchetypeCacheEntry>>> =
    OnceLock::new();

pub(crate) fn archetype_cache() -> &'static Mutex<Vec<TemplateArchetypeCacheEntry>> {
    TEMPLATE_ARCHETYPE_CACHE.get_or_init(|| Mutex::new(Vec::with_capacity(MAX_TEMPLATE_ARCHETYPES)))
}

/// Drops the cached template archetypes and the flat scenes built from them, so the next mount of a
/// template instantiates and lays it out from scratch.
///
/// FastText's shaping and paragraph caches are kept: they are a process-wide text cache keyed by
/// string, font and size (the counterpart of Minikin's layout cache, which Android `TextView` and
/// Compose keep across mounts), not state derived from a template. Call
/// [`crate::fast_text::clear_all_threads_caches`] to drop them too.
pub fn clear_template_archetype_cache() {
    archetype_cache().lock_recover().clear();
    crate::flat_scene::clear_archetype_flat_scene_cache();
}

#[inline]
pub(crate) fn hash_payload_bytes(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut chunks = bytes.chunks_exact(8);
    for chunk in &mut chunks {
        let mut arr = [0u8; 8];
        arr.copy_from_slice(chunk);
        let word = u64::from_le_bytes(arr);
        h ^= word;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    for &b in chunks.remainder() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

pub(crate) fn compute_archetype_env_fingerprint(
    state_store: &StateStore,
    viewport_state: &AetherHostState,
    overwritten_keys: &HashSet<String>,
) -> u64 {
    let mut fp = state_store.non_overwritten_fingerprint(overwritten_keys);
    let style_gen =
        crate::token_resolver::GLOBAL_STYLE_TABLE.read().map(|r| r.generation()).unwrap_or(0);
    let token_gen =
        crate::token_resolver::GLOBAL_TOKEN_RESOLVER.read().map(|r| r.generation()).unwrap_or(0);
    let rep_win = viewport_state.repeater_window.load(Ordering::Acquire) as u64;
    fp ^= style_gen.rotate_left(11);
    fp ^= token_gen.rotate_left(29);
    fp ^= rep_win.rotate_left(43);
    fp
}

pub(crate) fn read_varint(bytes: &[u8], mut pos: usize) -> Option<(u64, usize)> {
    let mut result = 0u64;
    let mut shift = 0u32;
    while pos < bytes.len() && shift < 64 {
        let b = bytes[pos];
        pos += 1;
        result |= u64::from(b & 0x7f) << shift;
        if b & 0x80 == 0 {
            return Some((result, pos));
        }
        shift += 7;
    }
    None
}

/// Fast O(top-level fields) wire inspection that detects bare `UIScreen` payloads so we can
/// skip the wasted `ProtoLayoutResponse::parse` attempt.
///
/// In `LayoutResponse`, field 2 (`visual_tree`, tag `0x12`) is a serialized `UIScreen` whose
/// `root` field (field 3, wire tag `0x1a`) must be present for `s.has_root()` to succeed.
/// In a bare `UIScreen`, field 2 (`title`, tag `0x12`) is either absent or a short UTF-8 title
/// string with no `0x1a` byte, while top-level field 3 (`root`, tag `0x1a`) is a binary `UINode`
/// message (not JSON `LayoutResponse.dynamic_state` starting with `'{'`).
pub(crate) fn looks_like_bare_ui_screen(bytes: &[u8]) -> bool {
    if bytes.is_empty() {
        return false;
    }
    let mut pos = 0usize;
    let mut has_root_field_3 = false;
    let mut field_2_could_be_visual_tree = false;
    while pos < bytes.len() {
        let Some((tag, next_pos)) = read_varint(bytes, pos) else {
            return false;
        };
        pos = next_pos;
        let field_num = tag >> 3;
        let wire_type = tag & 0x07;
        match wire_type {
            0 => {
                let Some((_, next_pos)) = read_varint(bytes, pos) else {
                    return false;
                };
                pos = next_pos;
            }
            1 => {
                if pos + 8 > bytes.len() {
                    return false;
                }
                pos += 8;
            }
            2 => {
                let Some((len_u64, next_pos)) = read_varint(bytes, pos) else {
                    return false;
                };
                let len = len_u64 as usize;
                if next_pos.checked_add(len).is_none_or(|end| end > bytes.len()) {
                    return false;
                }
                let payload = &bytes[next_pos..next_pos + len];
                if field_num == 2 {
                    // `UIScreen.title` is human-readable UTF-8 text without control byte 0x1a;
                    // `LayoutResponse.visual_tree` is a serialized UIScreen containing 0x1a (root).
                    if payload.contains(&0x1a) || std::str::from_utf8(payload).is_err() {
                        field_2_could_be_visual_tree = true;
                    }
                } else if field_num == 3 {
                    // `UIScreen.root` is a non-empty UINode proto, whereas
                    // `LayoutResponse.dynamic_state` is JSON text starting with
                    // `{`.
                    if !payload.is_empty() && payload[0] != b'{' {
                        has_root_field_3 = true;
                    }
                }
                pos = next_pos + len;
            }
            5 => {
                if pos + 4 > bytes.len() {
                    return false;
                }
                pos += 4;
            }
            _ => return false,
        }
    }
    has_root_field_3 && !field_2_could_be_visual_tree
}

/// The `LayoutResponse` envelope in `bytes`, if they are one. A bare
/// `UIScreen` also wire-parses as a `LayoutResponse`, so, as in
/// [`apply_serialized_layout`], the envelope is accepted only when its
/// `visual_tree` is a `UIScreen` with a root and the bytes themselves are not.
pub fn parse_layout_envelope(bytes: &[u8]) -> Option<ProtoLayoutResponse> {
    let (stripped, _) = crate::upb_node_tree::split_dev_marker(bytes);
    let response = ProtoLayoutResponse::parse(stripped).ok()?;
    let (screen, _) = crate::upb_node_tree::split_dev_marker(response.visual_tree());
    if screen.is_empty() || !ProtoUiScreen::parse(screen).is_ok_and(|s| s.has_root()) {
        return None;
    }
    if ProtoUiScreen::parse(stripped).is_ok_and(|s| s.has_root()) {
        return None;
    }
    Some(response)
}

pub(crate) fn clone_repeater_bindings_with_fresh_windows(
    source: &HashMap<String, Vec<crate::RepeaterBinding>>,
) -> HashMap<String, Vec<crate::RepeaterBinding>> {
    let mut cloned_rep = HashMap::with_capacity(source.len());
    let mut windows_by_node: HashMap<String, Arc<std::sync::atomic::AtomicUsize>> = HashMap::new();
    for (k, list) in source {
        let mut new_list = Vec::with_capacity(list.len());
        for b in list {
            let win = windows_by_node
                .entry(b.node_id.clone())
                .or_insert_with(|| Arc::new(std::sync::atomic::AtomicUsize::new(b.window())))
                .clone();
            let mut b_clone = b.clone();
            b_clone.window = win;
            new_list.push(b_clone);
        }
        cloned_rep.insert(k.clone(), new_list);
    }
    cloned_rep
}

/// The `STYLE_PHASE_*` bits the style linker stamped on `binding` (`StateBinding.phases`), or
/// `STYLE_PHASE_ALL` for an unstamped binding (an unlinked screen, an unknown attribute).
fn binding_phases(binding: layout_proto::StateBindingView<'_>) -> u8 {
    use crate::token_resolver::STYLE_PHASE_ALL;
    if !binding.has_phases() {
        return STYLE_PHASE_ALL;
    }
    u8::try_from(binding.phases()).map_or(STYLE_PHASE_ALL, |phases| phases & STYLE_PHASE_ALL)
}

fn try_apply_cached_archetype(
    key: (u64, usize),
    viewport_state: &AetherHostState,
    state_store: &Arc<StateStore>,
) -> Option<(String, Vec<String>)> {
    // An archetype records the host arena's sets it was mounted against. A store with an arena
    // of its own (`StateStore::entity_arena`) mounts from the layout instead.
    if !state_store.uses_host_entity_arena() {
        return None;
    }
    let archetype = {
        let mut cache = archetype_cache().lock_recover();
        let idx = cache.iter().position(|entry| {
            entry.key == key
                && entry.archetype.env_fingerprint
                    == compute_archetype_env_fingerprint(
                        state_store,
                        viewport_state,
                        &entry.archetype.overwritten_keys,
                    )
                && (entry.archetype.external_arena_sets.is_empty()
                    || state_store
                        .entity_arena()
                        .read()
                        .map(|arena| {
                            entry
                                .archetype
                                .external_arena_sets
                                .iter()
                                .all(|(set_id, fp)| arena.set_fingerprint(set_id) == *fp)
                        })
                        .unwrap_or(false))
        })?;
        let entry = cache.remove(idx);
        let arc = Arc::clone(&entry.archetype);
        cache.push(entry);
        arc
    };

    {
        let mut title_lock = viewport_state.title.lock_recover();
        *title_lock = archetype.title.clone();
    }
    viewport_state.set_script_module(archetype.script_module.clone());
    state_store.forget_evaluated_module();

    let (gate_source, is_trusted) = if state_store.is_route_trusted() {
        (None, true)
    } else {
        (Some(crate::StateWriteSource::LayoutCommand), false)
    };
    if let Some(ref init_ent) = archetype.initial_entities_delta {
        state_store.apply_state_delta_arc_internal(init_ent, gate_source, is_trusted);
    }
    state_store.seed_initial_state_batch(&archetype.initial_state);
    state_store.set_command_table(archetype.command_table.clone());
    if let Some(ref delta) = archetype.deferred_state_delta {
        state_store.apply_state_delta_arc_internal(delta, gate_source, is_trusted);
    }
    if let Some(ref locale) = archetype.effective_locale {
        state_store.set_state(aether_common::constants::KEY_SYS_LOCALE.to_string(), locale.clone());
    }
    if let Some(dir_str) = archetype.effective_dir {
        state_store
            .set_state(aether_common::constants::KEY_SYS_DIR.to_string(), dir_str.to_string());
    }
    apply_url_base_state(state_store, archetype.url_base.as_ref());
    state_store.set_screen_messages_arc(Arc::clone(&archetype.screen_messages));

    crate::set_mounted_media_queries(archetype.media_queries.clone());
    if !archetype.media_queries.is_empty() {
        crate::publish_media_query_state(state_store);
    }

    viewport_state.resource_manager.clear();
    state_store.clear_resource_specs();
    for spec in &archetype.resources {
        state_store.register_resource_spec(spec.clone());
        viewport_state.resource_manager.register(spec.clone());
    }
    state_store.clear_entity_bindings();
    for eb in &archetype.entity_bindings {
        state_store.register_entity_binding(eb.clone());
    }
    if !archetype.entity_bindings.is_empty() {
        state_store.refresh_entity_bindings();
    }
    // The screen's lifecycle scopes, none mounted: the client mounts them once derivation ran.
    viewport_state.install_lifecycle_scopes(Arc::clone(&archetype.lifecycle_scopes));
    viewport_state.install_mcp_app_embeds(Arc::clone(&archetype.mcp_app_embeds));
    crate::mcp_apps::seed_slot_state(&state_store, &archetype.mcp_app_embeds);
    state_store.clear_derived_bindings();
    for db in &archetype.derived_bindings {
        state_store.register_derived_binding(db.clone());
    }
    if !archetype.derived_bindings.is_empty() {
        state_store.refresh_derived_bindings();
    }
    // The cached bindings were registered against the store of the mount that
    // built the archetype: a dotted dependency that relied on that store
    // watching its path is watched here too, at the value just seeded.
    state_store.watch_replayed_paths(archetype.reactive_ast_bindings.keys());
    viewport_state.install_agent_tools(Arc::clone(&archetype.agent_tools));

    {
        let mut active_theme = viewport_state.active_theme.lock_recover();
        active_theme.clear();
    }

    viewport_state.forget_all_nodes();
    viewport_state.set_state_store(state_store.clone());

    {
        let mut root_node_id = viewport_state.root_node_id.lock_recover();
        *root_node_id = Some(archetype.root_node_id.clone());
    }

    *viewport_state.pending_archetype.lock_recover() = Some(Arc::clone(&archetype));

    viewport_state.swap_tree(Some(archetype.tree.fork_generation()));
    let _ = state_store.take_all_list_deltas();
    let _ = state_store.take_pending_tree_patches();
    let _ = state_store.take_dirty_derived_keys();

    Some((archetype.title.clone(), archetype.streamed_suspense_ids.clone()))
}

pub(crate) fn materialize_archetype_into_viewport(
    archetype: &TemplateArchetype,
    viewport_state: &AetherHostState,
) {
    if !archetype.node_template_styles.is_empty() {
        *viewport_state.node_template_styles.lock_recover() =
            archetype.node_template_styles.clone();
    }
    if !archetype.reactive_ast_bindings.is_empty() {
        *viewport_state.reactive_ast_bindings.lock_recover() =
            archetype.reactive_ast_bindings.clone();
        *viewport_state.node_reactive_keys.lock_recover() = archetype.node_reactive_keys.clone();
    }
    if !archetype.last_evaluated_values.is_empty() {
        *viewport_state.last_evaluated_values.lock_recover() =
            archetype.last_evaluated_values.clone();
    }
    if !archetype.reactive_repeater_bindings.is_empty() {
        *viewport_state.reactive_repeater_bindings.lock_recover() =
            clone_repeater_bindings_with_fresh_windows(&archetype.reactive_repeater_bindings);
        *viewport_state.node_repeater_keys.lock_recover() = archetype.node_repeater_keys.clone();
    }
    if !archetype.repeater_snapshots.is_empty() {
        *viewport_state.repeater_snapshots.lock_recover() = archetype.repeater_snapshots.clone();
    }
}

/// State-store key the host writes before applying a layout: the whitespace-separated kinds of
/// suspension source it loads (`lazy_view`, `mcp_app`). [`seed_suspense_sources`] seeds only
/// those, so a source a host cannot load never holds a `SUSPENSE` back.
pub const SUSPENSE_LOADERS_KEY: &str = "sys.suspense_loaders";
/// `<suspenseId>|<sourceId>` tokens of the registered suspension sources (STATE_SEMANTICS.md §27).
pub const SUSPENSE_SOURCES_KEY: &str = "sys.suspense_sources";
/// The ids of the pending `SUSPENSE`s, derived from [`SUSPENSE_SOURCES_KEY`].
pub const SUSPENSE_PENDING_KEY: &str = "sys.suspense_pending";
/// The source id of a seed token (`<suspenseId>|seed`, or `<suspenseId>|seed:<owner>`).
pub const SUSPENSE_SEED_SOURCE: &str = "seed";
/// State-store key the host writes, with [`SUSPENSE_LOADERS_KEY`], right before applying a
/// layout to one of its viewports: an id of that viewport. Seeds are tagged with it
/// (`seed:<owner>`), so a viewport drops only its own unclaimed seeds and never those of another
/// viewport sharing the store (a lazy view's sub-viewport). Hosts write it and apply under one
/// lock, so concurrent applies cannot mix owners.
pub const SUSPENSE_SEED_OWNER_KEY: &str = "sys.suspense_seed_owner";

/// The seed source id for `owner`: `seed:<owner>`, or `seed` when the owner is empty or not a
/// valid token.
pub fn suspense_seed_source(owner: &str) -> String {
    let owner = owner.trim();
    if owner.is_empty() || owner.contains('|') || owner.chars().any(char::is_whitespace) {
        SUSPENSE_SEED_SOURCE.to_string()
    } else {
        format!("{SUSPENSE_SEED_SOURCE}:{owner}")
    }
}

/// The kinds of suspension source a host loads, from its [`SUSPENSE_LOADERS_KEY`] value.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SuspenseLoaders {
    pub lazy_views: bool,
    pub mcp_apps: bool,
}

impl SuspenseLoaders {
    pub fn parse(raw: &str) -> Self {
        let mut out = Self::default();
        for kind in raw.split_whitespace() {
            match kind {
                "lazy_view" => out.lazy_views = true,
                "mcp_app" => out.mcp_apps = true,
                _ => {}
            }
        }
        out
    }

    fn any(self) -> bool {
        self.lazy_views || self.mcp_apps
    }
}

/// The `SUSPENSE` a suspension source at `node` suspends: the nearest `SUSPENSE` ancestor with a
/// `FALLBACK` child, skipping one whose `FALLBACK` holds the node. The clients'
/// `nearestSuspenseId`.
fn nearest_suspense_id(tree: &UpbNodeTree, node: NodeHandle) -> Option<String> {
    let mut prev = node;
    let mut parent = tree.parent(node);
    let mut depth = 0;
    while parent != INVALID_NODE_HANDLE && depth < 256 {
        depth += 1;
        let Some(p) = tree.node(parent) else { break };
        if p.r#type() == layout_proto::NodeType::Suspense {
            let via_fallback =
                tree.node(prev).is_some_and(|n| n.r#type() == layout_proto::NodeType::Fallback);
            let has_fallback = (0..tree.child_count(parent)).any(|i| {
                tree.node(tree.child(parent, i))
                    .is_some_and(|c| c.r#type() == layout_proto::NodeType::Fallback)
            });
            if !via_fallback && has_fallback {
                let id = p.id().to_str().unwrap_or("");
                return (!id.is_empty()).then(|| id.to_string());
            }
        }
        prev = parent;
        parent = tree.parent(parent);
    }
    None
}

/// Whether `node` is a suspension source of a kind in `loaders`: a `LAZY_VIEW` with a url, or an
/// `<McpApp>`'s HTML / Aether `.pb` slot.
fn is_seedable_source(node: UINodeView<'_>, loaders: SuspenseLoaders) -> bool {
    match node.r#type() {
        layout_proto::NodeType::LazyView => {
            if node.has_mcp_app_slot() {
                loaders.mcp_apps
                    && matches!(
                        node.mcp_app_slot().role(),
                        layout_proto::McpAppSlotRole::Sole
                            | layout_proto::McpAppSlotRole::AetherContent
                    )
            } else {
                loaders.lazy_views && !node.url().to_str().unwrap_or("").trim().is_empty()
            }
        }
        layout_proto::NodeType::Html => {
            loaders.mcp_apps
                && node.has_mcp_app_slot()
                && matches!(
                    node.mcp_app_slot().role(),
                    layout_proto::McpAppSlotRole::Sole | layout_proto::McpAppSlotRole::HtmlContent
                )
        }
        _ => false,
    }
}

/// The ids of the `SUSPENSE`s in `tree` whose content holds a suspension source of a kind in
/// `loaders`, in tree order, once each: the suspenses that are pending from the start.
pub fn suspense_seed_ids(tree: &UpbNodeTree, loaders: SuspenseLoaders) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if !loaders.any() {
        return out;
    }
    let root = tree.root();
    if root == INVALID_NODE_HANDLE {
        return out;
    }
    let mut stack = vec![root];
    while let Some(h) = stack.pop() {
        let Some(n) = tree.node(h) else { continue };
        if is_seedable_source(n, loaders) && !tree.is_hidden(h) {
            if let Some(id) = nearest_suspense_id(tree, h) {
                if !out.contains(&id) {
                    out.push(id);
                }
            }
        }
        let count = tree.child_count(h);
        for i in (0..count).rev() {
            stack.push(tree.child(h, i));
        }
    }
    out
}

/// The source tokens and pending ids after adding a `<id>|<source>` token for each of `seeds` to
/// the `current` [`SUSPENSE_SOURCES_KEY`] value. Pure, for tests.
pub fn seeded_suspense_sources(current: &str, seeds: &[String], source: &str) -> (String, String) {
    let mut tokens: Vec<String> = current.split_whitespace().map(str::to_string).collect();
    for id in seeds {
        if id.is_empty() || id.contains('|') || id.chars().any(char::is_whitespace) {
            continue;
        }
        let token = format!("{id}|{source}");
        if !tokens.contains(&token) {
            tokens.push(token);
        }
    }
    let mut pending: Vec<&str> = Vec::new();
    for t in &tokens {
        let id = t.split('|').next().unwrap_or("");
        if !id.is_empty() && !pending.contains(&id) {
            pending.push(id);
        }
    }
    (tokens.join(" "), pending.join(" "))
}

/// W-1b: marks pending, before the layout's first frame, every `SUSPENSE` whose content holds a
/// suspension source the host loads ([`SUSPENSE_LOADERS_KEY`]), with a `<id>|seed:<owner>` token
/// ([`SUSPENSE_SEED_OWNER_KEY`]). A
/// client's first registration for a suspense replaces its seed; the seeds no source claims are
/// dropped by the client after its first frames (STATE_SEMANTICS.md §27 rule 5). Without this a
/// `SUSPENSE` showed its content for the frame before its sources mounted and registered.
pub fn seed_suspense_sources(viewport_state: &AetherHostState, state_store: &StateStore) {
    let loaders = SuspenseLoaders::parse(
        &state_store.get_state(SUSPENSE_LOADERS_KEY.to_string()).unwrap_or_default(),
    );
    if !loaders.any() {
        return;
    }
    let Some(tree) = viewport_state.render_tree.load_full() else { return };
    let seeds = suspense_seed_ids(&tree, loaders);
    if seeds.is_empty() {
        return;
    }
    let source = suspense_seed_source(
        &state_store.get_state(SUSPENSE_SEED_OWNER_KEY.to_string()).unwrap_or_default(),
    );
    let current = state_store.get_state(SUSPENSE_SOURCES_KEY.to_string()).unwrap_or_default();
    let (sources, pending) = seeded_suspense_sources(&current, &seeds, &source);
    if sources != current {
        state_store.set_state(SUSPENSE_SOURCES_KEY.to_string(), sources);
    }
    let current_pending =
        state_store.get_state(SUSPENSE_PENDING_KEY.to_string()).unwrap_or_default();
    if pending != current_pending {
        state_store.set_state(SUSPENSE_PENDING_KEY.to_string(), pending);
    }
}

/// Applies a serialized layout to `viewport_state`, then seeds its pending suspenses
/// ([`seed_suspense_sources`]) and marks pending the ones a streamed layout's frame 0 held back
/// ([`crate::layout_stream::mark_streamed_suspenses`]).
pub fn apply_serialized_layout(
    bytes: &[u8],
    viewport_state: &AetherHostState,
    state_store: Arc<StateStore>,
    cache: Option<&crate::LayoutCache>,
) -> Result<String, String> {
    // A streamed shell applied again (from a back stack) without its stream: the whole layout
    // the stream delivered, once it all arrived.
    let assembled = crate::layout_stream::assembled_layout(bytes);
    let (title, streamed) = apply_serialized_layout_unseeded(
        assembled.as_deref().unwrap_or(bytes),
        viewport_state,
        state_store.clone(),
        cache,
    )?;
    seed_suspense_sources(viewport_state, &state_store);
    crate::layout_stream::mark_streamed_suspenses(&state_store, &streamed);
    crate::layout_stream::begin_assembly(viewport_state, bytes, &streamed);
    Ok(title)
}

/// Applies the layout and returns its title and its `LayoutResponse.streamed_suspense_ids`.
fn apply_serialized_layout_unseeded(
    bytes: &[u8],
    viewport_state: &AetherHostState,
    state_store: Arc<StateStore>,
    _cache: Option<&crate::LayoutCache>,
) -> Result<(String, Vec<String>), String> {
    // A viewport tagged with a session's native asset scope renders another origin's app: its
    // store's entities are that origin's, kept out of the host's arena from the first layout on.
    if viewport_state.native_asset_scope.load(std::sync::atomic::Ordering::Relaxed) != 0 {
        state_store.set_entity_arena_isolated();
    }
    let (bytes_stripped, outer_dev_id) = crate::upb_node_tree::split_dev_marker(bytes);
    let mut is_dev_payload = outer_dev_id.is_some();
    let archetypes_enabled = template_archetypes_enabled();
    let payload_key = if archetypes_enabled && _cache.is_none() {
        let h = hash_payload_bytes(bytes_stripped);
        let key = (h, bytes_stripped.len());
        if let Some(applied) = try_apply_cached_archetype(key, viewport_state, &state_store) {
            return Ok(applied);
        }
        Some(key)
    } else {
        None
    };

    // 1. Try to parse as LayoutResponse Protobuf envelope first (unless fast wire inspection
    // proves this is a bare UIScreen with a root node).
    // Because UIScreen and LayoutResponse share wire-type 2 (length-delimited) for fields 1..6,
    // a bare UIScreen payload also wire-parses as a LayoutResponse (with UIScreen.title in field 2
    // `visual_tree` and UIScreen.initial_state map entries in field 4 `styles`). Validate that
    // `visual_tree` actually parses as a UIScreen with `has_root()` before ingesting any envelope
    // fields (`styles`, `tokens`, `initial_entities`, `state_delta`, `locale`, `layout_direction`).
    let mut parsed_screen: Option<ProtoUiScreen> = None;
    let mut bare_screen_without_root: Option<ProtoUiScreen> = None;
    let mut bare_screen_err = None;
    let mut bare_screen_checked = false;
    let mut initial_entities_delta: Option<Arc<crate::ProtoStateDelta>> = None;
    let mut initial_entities_parse_ok = true;
    let mut deferred_state_delta: Option<Arc<crate::ProtoStateDelta>> = None;
    let mut deferred_locale: Option<String> = None;
    // `LayoutResponse.base_path` / `url_style` (`sys.base_path`,
    // `sys.url_style`), copied into the store like `locale`.
    let mut deferred_url_base: Option<(String, String)> = None;
    let mut deferred_layout_direction: Option<layout_proto::LayoutDirection> = None;
    let mut streamed_suspense_ids: Vec<String> = Vec::new();
    let mut parse_errs = Vec::new();

    let skip_envelope_probe = archetypes_enabled && looks_like_bare_ui_screen(bytes_stripped);
    if !skip_envelope_probe {
        if let Ok(layout_resp) = ProtoLayoutResponse::parse(bytes_stripped) {
            let mut is_valid_envelope = false;
            let screen_bytes = layout_resp.visual_tree();
            if !screen_bytes.is_empty() {
                // Strip JIT metadata and, when it is present, compare build ids.
                let (screen_bytes_stripped, build_id) =
                    crate::upb_node_tree::split_dev_marker(screen_bytes);
                match ProtoUiScreen::parse(screen_bytes_stripped) {
                    Ok(s) => {
                        let accept_inner = if s.has_root() {
                            true
                        } else {
                            bare_screen_checked = true;
                            match ProtoUiScreen::parse(bytes_stripped) {
                                Ok(b) if b.has_root() => {
                                    parsed_screen = Some(b);
                                    false
                                }
                                Ok(b) => {
                                    bare_screen_without_root = Some(b);
                                    true
                                }
                                Err(e) => {
                                    bare_screen_err = Some(e);
                                    true
                                }
                            }
                        };
                        if accept_inner {
                            if let Some(build_id) = build_id {
                                is_dev_payload = true;
                                let server_build_id = std::str::from_utf8(build_id).unwrap_or("");
                                let client_build_id = aether_build_version::WORKSPACE_BUILD_ID;

                                if server_build_id != client_build_id {
                                    let msg = format!(
                                        "[Aether Workspace Build Mismatch]\n\
                                         Server Layout Build ID: {}\n\
                                         Client JNI Library Build ID: {}\n\
                                         If schema or rendering errors occur, run 'bin/aether run' to rebuild client shared library.",
                                        server_build_id, client_build_id
                                    );
                                    aether_warn!("{}", msg);
                                    #[cfg(target_os = "android")]
                                    {
                                        if let Ok(c_tag) = std::ffi::CString::new("Aether") {
                                            if let Ok(c_msg) = std::ffi::CString::new(msg) {
                                                unsafe {
                                                    extern "C" {
                                                        fn __android_log_write(
                                                            prio: std::os::raw::c_int,
                                                            tag: *const std::os::raw::c_char,
                                                            text: *const std::os::raw::c_char,
                                                        ) -> std::os::raw::c_int;
                                                    }
                                                    __android_log_write(
                                                        5,
                                                        c_tag.as_ptr(),
                                                        c_msg.as_ptr(),
                                                    );
                                                    // WARN = 5
                                                }
                                            }
                                        }
                                    }
                                } else {
                                    let msg = format!(
                                        "[Aether Build Check] Server and Client build IDs match ({})",
                                        client_build_id
                                    );
                                    aether_debug!("{}", msg);
                                    #[cfg(target_os = "android")]
                                    {
                                        if let Ok(c_tag) = std::ffi::CString::new("Aether") {
                                            if let Ok(c_msg) = std::ffi::CString::new(msg) {
                                                unsafe {
                                                    extern "C" {
                                                        fn __android_log_write(
                                                            prio: std::os::raw::c_int,
                                                            tag: *const std::os::raw::c_char,
                                                            text: *const std::os::raw::c_char,
                                                        ) -> std::os::raw::c_int;
                                                    }
                                                    __android_log_write(
                                                        3,
                                                        c_tag.as_ptr(),
                                                        c_msg.as_ptr(),
                                                    );
                                                    // DEBUG = 3
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            is_valid_envelope = true;
                            parsed_screen = Some(s);
                        }
                    }
                    Err(e) => {
                        parse_errs.push(format!(
                            "Failed to parse visual_tree from LayoutResponse: {:?}",
                            e
                        ));
                    }
                }
            } else {
                // `visual_tree` is empty: distinguish an envelope-only `LayoutResponse` (e.g. LFH
                // cache hit carrying tokens/styles/state_delta) from a bare `UIScreen` whose
                // `title` (field 2) happens to be empty.
                bare_screen_checked = true;
                match ProtoUiScreen::parse(bytes_stripped) {
                    Ok(b) if b.has_root() => {
                        parsed_screen = Some(b);
                    }
                    Ok(b) => {
                        bare_screen_without_root = Some(b);
                        is_valid_envelope = true;
                    }
                    Err(e) => {
                        bare_screen_err = Some(e);
                        is_valid_envelope = true;
                    }
                }
                parse_errs.push("LayoutResponse visual_tree is empty".to_string());
            }

            if is_valid_envelope {
                // A response of another wire protocol epoch would be misread
                // (wire v2 reuses UINode tags 4 and 5), so it is refused before
                // anything in it is ingested. 0 is unstamped.
                let epoch = layout_resp.protocol_epoch();
                if epoch != 0 && epoch != aether_common::PROTOCOL_EPOCH {
                    return Err(format!(
                        "LayoutResponse is protocol epoch {epoch}; this client speaks {}",
                        aether_common::PROTOCOL_EPOCH
                    ));
                }
                // The server attaches the `StyleTable` and the platform
                // `DesignTokens` only when the hashes this client reported are
                // stale; each replaces the active asset and is persisted.
                // A session's viewport ingests only into its own, still-open scope.
                let scope =
                    viewport_state.native_asset_scope.load(std::sync::atomic::Ordering::Relaxed);
                if layout_resp.has_style_table() && !layout_resp.style_table().is_empty() {
                    crate::token_resolver::ingest_native_asset_in_scope(
                        scope,
                        crate::token_resolver::NativeAssetKind::StyleTable,
                        layout_resp.style_table(),
                    );
                }
                if layout_resp.has_tokens() && !layout_resp.tokens().is_empty() {
                    crate::token_resolver::ingest_native_asset_in_scope(
                        scope,
                        crate::token_resolver::NativeAssetKind::Tokens,
                        layout_resp.tokens(),
                    );
                }
                if layout_resp.has_icon_bundle() && !layout_resp.icon_bundle().is_empty() {
                    crate::token_resolver::ingest_native_asset_in_scope(
                        scope,
                        crate::token_resolver::NativeAssetKind::IconBundle,
                        layout_resp.icon_bundle(),
                    );
                }
                // Ingest LayoutResponse.initial_entities if present. On an untrusted route
                // `state_store.entity_arena()` routes entity/set ops into the store's
                // untrusted-route arena (cleared on route reset) and non-entity state ops
                // pass the untrusted LayoutCommand gate.
                if layout_resp.has_initial_entities() && !layout_resp.initial_entities().is_empty()
                {
                    let init_bytes = layout_resp.initial_entities();
                    if let Ok(delta) = crate::ProtoStateDelta::parse(init_bytes) {
                        let delta_arc = Arc::new(delta);
                        let (gate_source, is_trusted) = if state_store.is_route_trusted() {
                            (None, true)
                        } else {
                            (Some(crate::StateWriteSource::LayoutCommand), false)
                        };
                        state_store.apply_state_delta_arc_internal(
                            &delta_arc,
                            gate_source,
                            is_trusted,
                        );
                        initial_entities_delta = Some(delta_arc);
                    } else {
                        initial_entities_parse_ok = false;
                    }
                }
                // `LayoutResponse.state_delta` is route state layered on the compiled
                // defaults (mock data, experiment flags); it is applied after the
                // screen's `initial_state` below so it wins over those defaults.
                if layout_resp.has_state_delta() {
                    deferred_state_delta = Some(Arc::new(layout_resp.state_delta().to_owned()));
                }
                let resp_locale = layout_resp.locale().to_str().unwrap_or_default().trim();
                if !resp_locale.is_empty() {
                    deferred_locale = Some(resp_locale.to_string());
                }
                let resp_base = aether_common::route::normalize_base_path(
                    layout_resp.base_path().to_str().unwrap_or_default(),
                );
                let resp_style = aether_common::route_url::UrlStyle::parse(
                    layout_resp.url_style().to_str().unwrap_or_default(),
                );
                if !resp_base.is_empty() || resp_style != aether_common::route_url::UrlStyle::Clean
                {
                    deferred_url_base = Some((resp_base, resp_style.as_str().to_string()));
                }
                let resp_dir = layout_resp.layout_direction();
                if matches!(
                    resp_dir,
                    layout_proto::LayoutDirection::Ltr | layout_proto::LayoutDirection::Rtl
                ) {
                    deferred_layout_direction = Some(resp_dir);
                }
                // Frame 0 of a streamed layout: the suspenses whose content follows.
                streamed_suspense_ids = layout_resp
                    .streamed_suspense_ids()
                    .iter()
                    .filter_map(|id| id.to_str().ok().map(str::to_string))
                    .collect();
            }
        } else {
            parse_errs.push("Failed to parse as LayoutResponse envelope".to_string());
        }
    }

    // Try bare UIScreen before RepositoryBundle when `has_root()` is true (avoids an extra
    // full-buffer parse on every bare UIScreen payload).
    if parsed_screen.is_none() && !bare_screen_checked {
        match ProtoUiScreen::parse(bytes_stripped) {
            Ok(s) if s.has_root() => {
                parsed_screen = Some(s);
            }
            Ok(s) => {
                bare_screen_without_root = Some(s);
            }
            Err(e) => {
                bare_screen_err = Some(e);
            }
        }
    }

    // Try to parse as ProtoRepositoryBundle if neither LayoutResponse nor rooted UIScreen matched
    if parsed_screen.is_none() {
        match ProtoRepositoryBundle::parse(bytes_stripped) {
            Ok(bundle) => {
                if let Some((_name, template)) = bundle.layouts().iter().next() {
                    if template.has_state_delta() {
                        deferred_state_delta = Some(Arc::new(template.state_delta().to_owned()));
                    }
                    let screen_bytes = template.visual_tree();
                    if !screen_bytes.is_empty() {
                        match ProtoUiScreen::parse(screen_bytes) {
                            Ok(s) => {
                                parsed_screen = Some(s);
                            }
                            Err(e) => {
                                parse_errs.push(format!("Failed to parse visual_tree from RepositoryBundle layout template: {:?}", e));
                            }
                        }
                    } else {
                        parse_errs.push(
                            "RepositoryBundle layout template visual_tree is empty".to_string(),
                        );
                    }
                } else {
                    parse_errs.push("RepositoryBundle has empty layouts map".to_string());
                }
            }
            Err(e) => {
                parse_errs.push(format!("Failed to parse as ProtoRepositoryBundle: {:?}", e));
            }
        }
    }

    let mut screen = match parsed_screen.or(bare_screen_without_root) {
        Some(s) => s,
        None => {
            let sample: Vec<u8> = bytes_stripped.iter().take(20).copied().collect();
            let err_msg = format!(
                "Failed to parse layout. Tried LayoutResponse and raw UIScreen. \
                     Envelope parse status: {:?}. Raw UIScreen parse error: {:?}. Sample: {:?}",
                parse_errs, bare_screen_err, sample
            );
            aether_warn!("[UPB Parser] {}", err_msg);
            return Err(err_msg);
        }
    };
    // Native clients style nodes only through the linked table: an unlinked payload's inline
    // styles are dropped before anything reads them (debug builds reject the payload).
    crate::upb_node_tree::ingest_screen_styles(&mut screen)?;
    // The screen's route table joins the app table before any of its style ids are read (the
    // app table, if the envelope carried one, was ingested above).
    crate::token_resolver::overlay_screen_route_styles(&mut screen);
    crate::proto_schema::register_screen_schemas(&mut screen);

    let root = screen.root();
    let title_str = screen.title().to_str().unwrap_or_default().to_string();
    let script_module_str = screen.script_module().to_str().unwrap_or_default().to_string();
    let root_id_str = root.id().to_str().unwrap_or_default().to_string();
    aether_debug!(
        "[RootNode-UPB] id={}, type={:?}, custom_type={}",
        root_id_str,
        root.r#type(),
        root.custom_type().to_str().unwrap_or_default()
    );

    // 2. Extract and populate metadata
    {
        let mut title_lock = viewport_state.title.lock_recover();
        *title_lock = title_str.clone();
    }
    viewport_state.set_script_module(script_module_str.clone());
    state_store.forget_evaluated_module();

    // 3. Extract and populate initial state variables from UIScreen
    let trusted = state_store.is_route_trusted();
    let mut initial_state_entries: Vec<InitialStateEntry> = Vec::new();
    if archetypes_enabled {
        initial_state_entries.reserve(screen.initial_state().len());
        for (key_str, lit_val) in screen.initial_state() {
            let key = key_str.to_str().unwrap_or_default().to_string();
            let ev = crate::entity_arena::literal_value_to_evaluated(&lit_val);
            let is_structured = matches!(
                ev,
                ast_evaluator::EvaluatedValue::Array(_) | ast_evaluator::EvaluatedValue::Object(_)
            );
            let str_val = if is_structured || matches!(ev, ast_evaluator::EvaluatedValue::Null) {
                String::new()
            } else {
                ev.to_state_string()
            };
            initial_state_entries.push((key, str_val, Arc::new(ev), is_structured));
        }
        state_store.seed_initial_state_batch(&initial_state_entries);
    } else {
        seed_screen_initial_state_ungrouped(screen.as_view(), &state_store, trusted);
    }
    // The screen's command table (`Action.commands_ref` targets), set before
    // the route state delta below so its `command_key` ops amend this table
    // rather than being overwritten by it.
    let command_table: HashMap<String, Vec<u8>> = screen
        .command_table()
        .iter()
        .map(|(k, v)| {
            (
                k.to_str().unwrap_or_default().to_string(),
                ::protobuf::Serialize::serialize(&v.to_owned()).unwrap_or_default(),
            )
        })
        .collect();
    state_store.set_command_table(command_table.clone());

    // 3a. Route state from the server (`LayoutResponse.state_delta`) overrides
    // the compiled defaults above. On untrusted routes, run through the same
    // `LayoutCommand` gate as `initial_entities` above so reserved keys drop
    // and `storage.*` / `session.*` isolate under `sandbox.*`.
    if let Some(ref delta) = deferred_state_delta {
        let (gate_source, is_trusted) = if trusted {
            (None, true)
        } else {
            (Some(crate::StateWriteSource::LayoutCommand), false)
        };
        state_store.apply_state_delta_arc_internal(delta, gate_source, is_trusted);
    }

    // 3aa. Server-negotiated locale and root layout direction (`LayoutResponse.locale`
    // and `LayoutResponse.layout_direction`). If `LayoutResponse` omitted
    // `locale` or `layout_direction` (e.g., a raw `UIScreen` payload), honor a
    // pinned `UIScreen.language_tag` / `UIScreen.layout_direction` when set.
    let effective_locale = deferred_locale.or_else(|| {
        let screen_lang = screen.language_tag().to_str().unwrap_or_default().trim();
        if !screen_lang.is_empty() {
            Some(screen_lang.to_string())
        } else {
            None
        }
    });
    if let Some(ref locale) = effective_locale {
        state_store.set_state(aether_common::constants::KEY_SYS_LOCALE.to_string(), locale.clone());
    }
    apply_url_base_state(&state_store, deferred_url_base.as_ref());
    let effective_dir = deferred_layout_direction.or_else(|| {
        let screen_dir = screen.layout_direction();
        if matches!(
            screen_dir,
            layout_proto::LayoutDirection::Ltr | layout_proto::LayoutDirection::Rtl
        ) {
            Some(screen_dir)
        } else {
            None
        }
    });
    let effective_dir_str: Option<&'static str> = effective_dir.map(|dir| match dir {
        layout_proto::LayoutDirection::Rtl => "rtl",
        _ => "ltr",
    });
    if let Some(dir_str) = effective_dir_str {
        state_store
            .set_state(aether_common::constants::KEY_SYS_DIR.to_string(), dir_str.to_string());
    }
    let screen_messages_arc =
        Arc::new(aether_literal_json::screen_messages_to_map(&screen.as_view()));
    state_store.set_screen_messages_arc(Arc::clone(&screen_messages_arc));

    // 3b. Stash and answer this screen's media queries.
    //
    // `useMedia` compiles to a state key rather than an inlined comparison, so
    // that the web can answer it with `matchMedia`. Mobile has no `matchMedia`,
    // so it answers the lowered comparison the compiler shipped alongside the
    // query text. This runs after initial state and before the tree mounts, so
    // the first paint reads the same value a rotation would later produce
    // rather than briefly rendering every query as unmatched.
    let mut media_queries = Vec::new();
    for mq in screen.media_queries() {
        let key = mq.key().to_str().unwrap_or_default().to_string();
        if key.is_empty() || !mq.has_fallback() {
            continue;
        }
        media_queries.push((key, mq.fallback().to_owned()));
    }
    crate::set_mounted_media_queries(media_queries.clone());
    if !media_queries.is_empty() || !archetypes_enabled {
        crate::publish_media_query_state(&state_store);
    }

    // 4. Register declarative resources (with enabled_expr, append_key, cursor_key) from UIScreen
    viewport_state.resource_manager.clear();
    state_store.clear_resource_specs();
    let mut resources_vec = Vec::new();
    for res in screen.resources() {
        let spec = crate::ResourceSpec::from_proto(res);
        state_store.register_resource_spec(spec.clone());
        viewport_state.resource_manager.register(spec.clone());
        if payload_key.is_some() {
            resources_vec.push(spec);
        }
    }

    state_store.clear_entity_bindings();
    let mut entity_bindings_vec = Vec::new();
    for eb in screen.entity_bindings() {
        if let Some(spec) = crate::EntityBindingSpec::from_proto(eb) {
            state_store.register_entity_binding(spec.clone());
            if payload_key.is_some() {
                entity_bindings_vec.push(spec);
            }
        }
    }
    if !screen.entity_bindings().is_empty() {
        state_store.refresh_entity_bindings();
    }

    // 4a. The screen's lifecycle scopes (STATE_SEMANTICS.md §11.1), none mounted: the client
    // runs the first pass once the screen's state is applied and derivation ran
    // (`crate::lifecycle`).
    let lifecycle_scopes = crate::lifecycle::specs_from_scopes(screen.lifecycle_scopes().iter());
    viewport_state.install_lifecycle_scopes(Arc::clone(&lifecycle_scopes));
    // 4b. The screen's MCP App embeds (`crate::mcp_apps`), copied out before the screen-level
    // tables are cleared from the published tree below.
    let mcp_app_embeds = crate::mcp_apps::specs_from_embeds(screen.mcp_app_embeds().iter());
    viewport_state.install_mcp_app_embeds(Arc::clone(&mcp_app_embeds));
    crate::mcp_apps::seed_slot_state(&state_store, &mcp_app_embeds);
    state_store.clear_derived_bindings();
    let mut derived_bindings_vec = Vec::new();
    for db in screen.derived_bindings() {
        if let Some(spec) = crate::DerivedBindingSpec::from_proto(db) {
            state_store.register_derived_binding(spec.clone());
            if payload_key.is_some() {
                derived_bindings_vec.push(spec);
            }
        }
    }
    if !screen.derived_bindings().is_empty() {
        state_store.refresh_derived_bindings();
    }
    // 4c. The screen's agent tools (`crate::agent_tools`), copied out likewise.
    let agent_tools = crate::agent_tools::specs_from_tools(
        screen.agent_tools().iter(),
        screen.has_root().then(|| screen.root()),
    );
    viewport_state.install_agent_tools(Arc::clone(&agent_tools));

    {
        let mut active_theme = viewport_state.active_theme.lock_recover();
        active_theme.clear();
    }

    // Drop every registration of the previous tree before mounting the new one,
    // and bind the viewport to the store the new registrations are made
    // against: data updates evaluate them through this slot.
    viewport_state.forget_all_nodes();
    viewport_state.set_state_store(state_store.clone());

    // Set root node ID first so recursive child mounting can traverse from the root!
    {
        let mut root_node_id = viewport_state.root_node_id.lock_recover();
        *root_node_id = Some(root_id_str.clone());
    }

    // 5. Recursively mount the new layout tree starting from the root node
    let local_vars = Arc::new(HashMap::new());
    let mut batch = MountBatch::default();
    let mut evaluator = ast_evaluator::AstEvaluator::new(state_store.clone());
    let mut mount_env = NodeMountEnv {
        viewport_state,
        state_store: &state_store,
        cache: _cache,
        batch: &mut batch,
        evaluator: &mut evaluator,
    };
    let screen_lang = screen.language_tag().to_str().unwrap_or_default().trim().to_string();
    let is_root_ref = screen.root().r#type() == crate::layout_proto::NodeType::SubLayoutRef;
    if is_root_ref {
        let mut resolved_root = apply_rust_node_recursive(
            screen.root(),
            "",   // parent_id
            "",   // instance_id_prefix
            true, // is_root
            &local_vars,
            &mut mount_env,
        )?;
        if !screen_lang.is_empty() && resolved_root.language_tag().is_empty() {
            resolved_root.set_language_tag(screen_lang.as_str());
        }
        screen.set_root(resolved_root);
    } else {
        let style_table = crate::token_resolver::GLOBAL_STYLE_TABLE.read().ok();
        mount_node_in_place(
            screen.root_mut(),
            "",   // instance_id_prefix
            true, // is_root
            &local_vars,
            style_table.as_deref(),
            &mut mount_env,
        )?;
        drop(style_table);
        if !screen_lang.is_empty() && screen.root().language_tag().is_empty() {
            screen.root_mut().set_language_tag(screen_lang.as_str());
        }
    }

    // 6. Publish the instance-expanded tree as arena memory. Repeaters and
    // components have already been expanded into real nodes above, so this is
    // the tree the clients render, and every rendered node is a genuine proto
    // node that can be read zero-copy.
    let mut base_tree = {
        screen.set_screen_id("");
        screen.initial_state_mut().clear();
        screen.set_style_table_hash("");
        screen.clear_route_styles();
        screen.resources_mut().clear();
        screen.entity_bindings_mut().clear();
        screen.derived_bindings_mut().clear();
        screen.media_queries_mut().clear();
        screen.messages_mut().clear();
        screen.command_table_mut().clear();
        screen.lifecycle_scopes_mut().clear();
        screen.mcp_app_embeds_mut().clear();
        screen.agent_tools_mut().clear();
        let tree = crate::upb_node_tree::UpbNodeTree::from_screen(screen);
        if is_dev_payload {
            for diag in tree.native_layout_diagnostics() {
                aether_warn!(
                    "[Aether Native Layout] node '{}' ({}): {}",
                    diag.node_id,
                    diag.code,
                    diag.message
                );
            }
        }
        tree
    };

    if let Some(key) = payload_key.filter(|_| initial_entities_parse_ok) {
        let mut overwritten_keys = HashSet::with_capacity(initial_state_entries.len() + 8);
        for (k, _, _, _) in &initial_state_entries {
            if k.starts_with("session.")
                || k.starts_with("storage.")
                || k.starts_with("sandbox.session.")
                || k.starts_with("sandbox.storage.")
            {
                continue;
            }
            if let Some(gated) =
                crate::gated_state_key_str(k, trusted, crate::StateWriteSource::LayoutCommand)
            {
                if !gated.starts_with("session.")
                    && !gated.starts_with("storage.")
                    && !gated.starts_with("sandbox.session.")
                    && !gated.starts_with("sandbox.storage.")
                    && !gated.starts_with(aether_literal_json::EXPERIMENT_FLAG_PREFIX)
                {
                    overwritten_keys.insert(gated);
                }
            }
        }
        if let Some(ref delta) = deferred_state_delta {
            for op in delta.operations() {
                let k = crate::patch_op_state_key(&op);
                if !k.is_empty() {
                    if let Some(gated) = crate::gated_state_key_str(
                        &k,
                        trusted,
                        crate::StateWriteSource::LayoutCommand,
                    ) {
                        overwritten_keys.insert(gated);
                    }
                }
            }
        }
        if effective_locale.is_some() {
            overwritten_keys.insert(aether_common::constants::KEY_SYS_LOCALE.to_string());
        }
        if effective_dir_str.is_some() {
            overwritten_keys.insert(aether_common::constants::KEY_SYS_DIR.to_string());
        }
        if deferred_url_base.is_some() {
            overwritten_keys.insert(aether_common::constants::KEY_SYS_BASE_PATH.to_string());
            overwritten_keys.insert(aether_common::constants::KEY_SYS_URL_STYLE.to_string());
        }
        for (mq_key, _) in &media_queries {
            overwritten_keys.insert(mq_key.clone());
        }
        for eb in &entity_bindings_vec {
            overwritten_keys.insert(eb.state_key.clone());
        }
        for db in &derived_bindings_vec {
            overwritten_keys.insert(db.key.clone());
        }
        let mut initial_entity_sets = HashSet::new();
        if let Some(ref init_ent) = initial_entities_delta {
            for op in init_ent.operations() {
                if !op.set_id().is_empty() {
                    if let Ok(sid) = op.set_id().to_str() {
                        if !sid.is_empty() {
                            overwritten_keys.insert(sid.to_string());
                            if op.op() == layout_proto::PatchOpType::PatchOpReplace {
                                initial_entity_sets.insert(sid.to_string());
                            }
                        }
                    }
                } else if op.entity_id().is_empty() && op.entity_type().is_empty() {
                    let k = crate::patch_op_state_key(&op);
                    if !k.is_empty() {
                        if let Some(gated) = crate::gated_state_key_str(
                            &k,
                            trusted,
                            crate::StateWriteSource::LayoutCommand,
                        ) {
                            overwritten_keys.insert(gated);
                        }
                    }
                }
            }
        }
        let (
            node_template_styles,
            reactive_ast_bindings,
            node_reactive_keys,
            last_evaluated_values,
            rep_bindings,
            node_repeater_keys,
            repeater_snapshots,
        ) = batch.into_archetype_maps();
        let mut external_arena_sets = Vec::new();
        if !rep_bindings.is_empty() {
            if let Ok(arena) = state_store.entity_arena().read() {
                let mut seen_sets = HashSet::new();
                for list in rep_bindings.values() {
                    for b in list {
                        let set_key = &b.items_state_key;
                        let arena_set_id = set_key.strip_prefix("entity_sets.").unwrap_or(set_key);
                        if !set_key.is_empty()
                            && !overwritten_keys.contains(set_key)
                            && !initial_entity_sets.contains(arena_set_id)
                            && arena.get_set(arena_set_id).is_some()
                            && seen_sets.insert(set_key.clone())
                        {
                            overwritten_keys.insert(set_key.clone());
                            overwritten_keys.insert(arena_set_id.to_string());
                            external_arena_sets.push((
                                arena_set_id.to_string(),
                                arena.set_fingerprint(arena_set_id),
                            ));
                        }
                    }
                }
            }
        }
        let env_fingerprint =
            compute_archetype_env_fingerprint(&state_store, viewport_state, &overwritten_keys);
        let arch_id = NEXT_ARCHETYPE_ID.fetch_add(1, Ordering::Relaxed);
        base_tree.set_archetype_id(arch_id);
        let archetype = Arc::new(TemplateArchetype {
            title: title_str.clone(),
            script_module: script_module_str,
            root_node_id: root_id_str,
            initial_state: initial_state_entries,
            initial_entities_delta,
            external_arena_sets,
            deferred_state_delta,
            streamed_suspense_ids: streamed_suspense_ids.clone(),
            effective_locale,
            effective_dir: effective_dir_str,
            url_base: deferred_url_base,
            screen_messages: screen_messages_arc,
            media_queries,
            resources: resources_vec,
            entity_bindings: entity_bindings_vec,
            derived_bindings: derived_bindings_vec,
            command_table,
            lifecycle_scopes,
            mcp_app_embeds,
            agent_tools,
            node_template_styles,
            reactive_ast_bindings,
            node_reactive_keys,
            last_evaluated_values,
            reactive_repeater_bindings: rep_bindings,
            node_repeater_keys,
            repeater_snapshots,
            tree: base_tree.clone_as_archetype(),
            overwritten_keys,
            env_fingerprint,
        });
        *viewport_state.pending_archetype.lock_recover() = Some(Arc::clone(&archetype));
        // Shared across stores, so only what the host's arena backs goes in
        // (`try_apply_cached_archetype`).
        if state_store.uses_host_entity_arena() {
            let mut cache = archetype_cache().lock_recover();
            if let Some(pos) = cache.iter().position(|e| e.key == key) {
                cache.remove(pos);
            } else if cache.len() >= MAX_TEMPLATE_ARCHETYPES {
                cache.remove(0);
            }
            cache.push(TemplateArchetypeCacheEntry { key, archetype });
        }
    } else {
        batch.flush(viewport_state);
    }

    viewport_state.swap_tree(Some(base_tree));

    // Every repeater was just mounted from current state, so append deltas
    // recorded while applying this layout's state are already reflected; drop
    // them so they cannot merge into a later append's delta.
    let _ = state_store.take_all_list_deltas();
    let _ = state_store.take_pending_tree_patches();
    let _ = state_store.take_dirty_derived_keys();

    Ok((title_str, streamed_suspense_ids))
}

/// Accumulates per-node registrations across a tree mount or repeater expansion
/// so each `AetherHostState` mutex is locked once at the end of the pass rather
/// than up to 4 times per visited node.
#[derive(Default)]
struct MountBatch {
    node_template_styles: Vec<(String, crate::NodeTemplateStyle)>,
    reactive_ast_bindings: HashMap<String, Vec<ReactiveBinding>>,
    last_evaluated_values: Vec<(String, HashMap<String, String>)>,
    reactive_repeater_bindings: HashMap<String, Vec<crate::RepeaterBinding>>,
    /// What each repeater expanded in this pass, keyed by the `Each` node's
    /// resolved id. See [`RepeaterSnapshot`].
    repeater_snapshots: Vec<(String, RepeaterSnapshot)>,
    /// Where the next node mounted sits relative to a vertical `ScrollView`.
    /// Set by a parent right before it mounts each child and taken by the
    /// child on entry, so it never leaks to any other node.
    next_scroll_ctx: ScrollCtx,
}

/// Where a node sits relative to a vertical `ScrollView`, for windowed
/// repeaters (`RepeaterBinding::window`): a repeater mounted as one of the
/// scroll's children, or as a child of a `STACK` that is the scroll's only
/// child, is one the Android host's lazy scroll turns into lazy items.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum ScrollCtx {
    #[default]
    None,
    /// A child of a vertical scroll with other children.
    ScrollChild,
    /// The only child of a vertical scroll.
    ScrollSoleChild,
    /// A child of the sole `STACK` child of a vertical scroll.
    WrapperChild,
}

impl ScrollCtx {
    /// The context `node`'s children mount in, given `node`'s own.
    fn for_children_of(node: UINodeView<'_>, own: ScrollCtx) -> ScrollCtx {
        match node.r#type() {
            layout_proto::NodeType::ScrollView
                if !crate::token_resolver::resolved_style(node).get().is_some_and(|ls| {
                    ls.direction() == layout_proto::StackDirection::Horizontal
                }) =>
            {
                if node.children().len() == 1 {
                    ScrollCtx::ScrollSoleChild
                } else {
                    ScrollCtx::ScrollChild
                }
            }
            // A plain STACK only, like the lazy-scroll planner: APP_BAR / DIALOG_ACTIONS render
            // through their own builders, so their children are never lazy items.
            layout_proto::NodeType::Stack if own == ScrollCtx::ScrollSoleChild => {
                ScrollCtx::WrapperChild
            }
            _ => ScrollCtx::None,
        }
    }

    /// Whether a repeater mounted here is windowed.
    fn windows_repeaters(self) -> bool {
        self != ScrollCtx::None
    }
}

type ArchetypeMaps = (
    HashMap<String, crate::NodeTemplateStyle>,
    HashMap<String, Vec<ReactiveBinding>>,
    HashMap<String, Vec<String>>,
    HashMap<String, HashMap<String, String>>,
    HashMap<String, Vec<crate::RepeaterBinding>>,
    HashMap<String, Vec<String>>,
    HashMap<String, RepeaterSnapshot>,
);

impl MountBatch {
    fn into_archetype_maps(self) -> ArchetypeMaps {
        let mut styles = HashMap::with_capacity(self.node_template_styles.len());
        styles.extend(self.node_template_styles);
        let mut node_reactive_keys: HashMap<String, Vec<String>> = HashMap::new();
        for (k, v) in &self.reactive_ast_bindings {
            for b in v {
                let keys = node_reactive_keys.entry(b.node_id.clone()).or_default();
                if !keys.iter().any(|existing| existing == k) {
                    keys.push(k.clone());
                }
            }
        }
        let mut evals: HashMap<String, HashMap<String, String>> =
            HashMap::with_capacity(self.last_evaluated_values.len());
        for (node_id, attrs) in self.last_evaluated_values {
            evals.entry(node_id).or_default().extend(attrs);
        }
        let mut node_repeater_keys: HashMap<String, Vec<String>> = HashMap::new();
        for (k, v) in &self.reactive_repeater_bindings {
            for b in v {
                let keys = node_repeater_keys.entry(b.node_id.clone()).or_default();
                if !keys.iter().any(|existing| existing == k) {
                    keys.push(k.clone());
                }
            }
        }
        let mut snaps = HashMap::with_capacity(self.repeater_snapshots.len());
        snaps.extend(self.repeater_snapshots);
        (
            styles,
            self.reactive_ast_bindings,
            node_reactive_keys,
            evals,
            self.reactive_repeater_bindings,
            node_repeater_keys,
            snaps,
        )
    }

    fn flush(self, viewport_state: &AetherHostState) {
        if !self.node_template_styles.is_empty() {
            let mut map = viewport_state.node_template_styles.lock_recover();
            map.extend(self.node_template_styles);
        }
        if !self.reactive_ast_bindings.is_empty() {
            let mut map = viewport_state.reactive_ast_bindings.lock_recover();
            let mut rev = viewport_state.node_reactive_keys.lock_recover();
            for (k, v) in self.reactive_ast_bindings {
                for b in &v {
                    let keys = rev.entry(b.node_id.clone()).or_default();
                    if !keys.iter().any(|existing| existing == &k) {
                        keys.push(k.clone());
                    }
                }
                map.entry(k).or_default().extend(v);
            }
        }
        if !self.last_evaluated_values.is_empty() {
            let mut map = viewport_state.last_evaluated_values.lock_recover();
            for (node_id, attrs) in self.last_evaluated_values {
                map.entry(node_id).or_default().extend(attrs);
            }
        }
        if !self.reactive_repeater_bindings.is_empty() {
            let mut map = viewport_state.reactive_repeater_bindings.lock_recover();
            let mut rev = viewport_state.node_repeater_keys.lock_recover();
            for (k, v) in self.reactive_repeater_bindings {
                for b in &v {
                    let keys = rev.entry(b.node_id.clone()).or_default();
                    if !keys.iter().any(|existing| existing == &k) {
                        keys.push(k.clone());
                    }
                }
                map.entry(k).or_default().extend(v);
            }
        }
        if !self.repeater_snapshots.is_empty() {
            let mut map = viewport_state.repeater_snapshots.lock_recover();
            map.extend(self.repeater_snapshots);
        }
    }
}

thread_local! {
    /// Current nesting depth of `apply_rust_node_recursive` on this thread.
    static NODE_RECURSION_DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// RAII bound on layout recursion. A layout is server data: a deeply nested
/// tree, or a `SubLayoutRef` that (transitively) splices itself back in, must
/// produce an error rather than a stack overflow.
struct RecursionDepthGuard;

impl RecursionDepthGuard {
    fn enter() -> Result<Self, String> {
        NODE_RECURSION_DEPTH.with(|d| {
            let depth = d.get();
            if depth >= crate::constants::SECURITY_MAX_TREE_DEPTH {
                return Err(format!(
                    "Layout nesting exceeds the maximum depth of {}",
                    crate::constants::SECURITY_MAX_TREE_DEPTH
                ));
            }
            d.set(depth + 1);
            Ok(RecursionDepthGuard)
        })
    }
}

impl Drop for RecursionDepthGuard {
    fn drop(&mut self) {
        NODE_RECURSION_DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
    }
}

/// Shared environment threaded through recursive node mounting (`apply_rust_node_recursive`,
/// `splice_sub_layout_ref`, `mount_node_in_place`, and `mount_repeater_child`).
pub(crate) struct NodeMountEnv<'a, 'b> {
    pub(crate) viewport_state: &'a AetherHostState,
    pub(crate) state_store: &'a Arc<StateStore>,
    pub(crate) cache: Option<&'a crate::LayoutCache>,
    pub(crate) batch: &'b mut MountBatch,
    pub(crate) evaluator: &'b mut ast_evaluator::AstEvaluator,
}

/// Resolves one template node into a concrete render-tree node.
///
/// Returns the instance-materialised node: the template with its id replaced by
/// the resolved instance id, binding-driven values applied, and its resolved
/// children attached. Repeaters expand here, so one template node can produce
/// many distinct returned nodes across calls.
///
/// The template subtree is deep-copied once, into one arena, and then
/// resolved in place by [`mount_node_in_place`]. Copying node by node instead
/// (`copy_node_shallow` plus `set_children`) costs an arena allocation and a
/// fuse for every string and submessage field of every node -- the upb setters
/// build each value in an arena of its own -- which made the copy, and later
/// freeing the fused arenas, the bulk of a mount.
fn apply_rust_node_recursive(
    node: UINodeView<'_>,
    parent_id: &str,
    instance_id_prefix: &str,
    is_root: bool,
    local_variables: &Arc<HashMap<String, ast_evaluator::EvaluatedValue>>,
    env: &mut NodeMountEnv<'_, '_>,
) -> Result<crate::ProtoUiNode, String> {
    if let Some(spliced) =
        splice_sub_layout_ref(node, parent_id, instance_id_prefix, is_root, local_variables, env)
    {
        return spliced;
    }
    let _tc0 = std::time::Instant::now();
    let mut owned = node.to_owned();
    let _tc1 = std::time::Instant::now();
    let style_table = crate::token_resolver::GLOBAL_STYLE_TABLE.read().ok();
    mount_node_in_place(
        owned.as_mut(),
        instance_id_prefix,
        is_root,
        local_variables,
        style_table.as_deref(),
        env,
    )?;
    drop(style_table);
    let _tc2 = std::time::Instant::now();
    #[cfg(test)]
    if is_root && node.id().to_str().unwrap_or_default() == "snake_root" {
        eprintln!("  [MOUNT] to_owned={:?} mount_in_place={:?}", _tc1 - _tc0, _tc2 - _tc1);
    }
    Ok(owned)
}

/// The resolved sub-tree a `SubLayoutRef` node stands for, when its layout
/// hash is in the local cache; `None` when `node` is not such a reference or
/// the cache cannot supply it, in which case the node mounts as itself.
fn splice_sub_layout_ref(
    node: UINodeView<'_>,
    parent_id: &str,
    instance_id_prefix: &str,
    is_root: bool,
    local_variables: &Arc<HashMap<String, ast_evaluator::EvaluatedValue>>,
    env: &mut NodeMountEnv<'_, '_>,
) -> Option<Result<crate::ProtoUiNode, String>> {
    let is_ref = node.r#type() == crate::layout_proto::NodeType::SubLayoutRef;
    if !is_ref {
        return None;
    }
    let lfh_val = node.lfh().to_str().unwrap_or_default();
    if lfh_val.is_empty() {
        return None;
    }
    let cache_ptr = env.cache?;
    let Some(sub_bytes) = cache_ptr.load_layout_by_hash(lfh_val.to_string()) else {
        aether_debug!("[UPB SubLayoutRef Cache Miss] No cached sub-tree for LFH '{}'", lfh_val);
        return None;
    };
    // A splice is a level of nesting of its own: a sub-layout that
    // (transitively) references itself must hit the depth bound.
    let _depth = match RecursionDepthGuard::enter() {
        Ok(guard) => guard,
        Err(e) => return Some(Err(e)),
    };
    aether_debug!(
        "[UPB SubLayoutRef Splice] Reconstituted sub-tree LFH '{}' from the local cache",
        lfh_val
    );
    let sub_vt: Vec<u8> = match parse_layout_envelope(&sub_bytes) {
        Some(env) if !env.visual_tree().is_empty() => env.visual_tree().to_vec(),
        _ => sub_bytes,
    };
    if let Ok(sub_screen) = ProtoUiScreen::parse(&sub_vt) {
        Some(apply_rust_node_recursive(
            sub_screen.root(),
            parent_id,
            instance_id_prefix,
            is_root,
            local_variables,
            env,
        ))
    } else if let Ok(sub_node) = crate::ProtoUiNode::parse(&sub_vt) {
        Some(apply_rust_node_recursive(
            sub_node.as_view(),
            parent_id,
            instance_id_prefix,
            is_root,
            local_variables,
            env,
        ))
    } else {
        None
    }
}

/// Whether `cmds` (or a list nested in one of them) holds an
/// `INVOKE_HOST_FUNCTION` command, whose args are evaluated at dispatch.
fn commands_invoke_host_function(
    cmds: ::protobuf::RepeatedView<'_, layout_proto::Command>,
) -> bool {
    cmds.iter().any(|cmd| command_invokes_host_function(cmd))
}

fn command_invokes_host_function(cmd: layout_proto::CommandView<'_>) -> bool {
    cmd.has_invoke_host_function_params()
        || (cmd.has_set_state_params()
            && (cmd.set_state_params().has_value_expr() || cmd.set_state_params().has_key_expr()))
        || (cmd.has_conditional_params() && cmd.conditional_params().has_condition())
        || (cmd.has_navigate_params() && cmd.navigate_params().has_screen_id_expr())
        || (cmd.has_delayed_command_params() && cmd.delayed_command_params().has_delay_ms_expr())
        || (cmd.has_fetch_resource_params() && cmd.fetch_resource_params().has_url_expr())
        || (cmd.has_invalidate_resources_params()
            && cmd.invalidate_resources_params().has_tag_pattern_expr())
        || (cmd.has_focus_node_params() && cmd.focus_node_params().has_target_node_id_expr())
        || (cmd.has_blur_node_params() && cmd.blur_node_params().has_target_node_id_expr())
        || (cmd.has_scroll_into_view_params()
            && cmd.scroll_into_view_params().has_target_node_id_expr())
        || (cmd.has_scroll_node_params()
            && (cmd.scroll_node_params().has_item_index_expr()
                || cmd.scroll_node_params().has_target_node_id_expr()
                || cmd.scroll_node_params().has_x_expr()
                || cmd.scroll_node_params().has_y_expr()))
        || (cmd.has_media_control_params()
            && (cmd.media_control_params().has_target_node_id_expr()
                || cmd.media_control_params().has_seek_time_seconds_expr()
                || cmd.media_control_params().has_muted_expr()
                || cmd.media_control_params().has_volume_expr()
                || cmd.media_control_params().has_playback_rate_expr()))
        || (cmd.has_dialog_params()
            && (cmd.dialog_params().has_message_expr() || cmd.dialog_params().has_title_expr()))
        || (cmd.has_toggle_class_params()
            && (cmd.toggle_class_params().has_target_node_id_expr()
                || cmd.toggle_class_params().has_class_name_expr()))
        || (cmd.has_set_metadata_params() && cmd.set_metadata_params().has_title_expr())
        || (cmd.has_clipboard_params() && cmd.clipboard_params().has_text_expr())
        || (cmd.has_share_params()
            && (cmd.share_params().has_title_expr()
                || cmd.share_params().has_text_expr()
                || cmd.share_params().has_url_expr()
                || cmd.share_params().has_dialog_title_expr()
                || cmd.share_params().files().iter().any(|f| {
                    f.has_filename_expr()
                        || f.has_mime_type_expr()
                        || f.has_data_expr()
                        || f.has_url_expr()
                })))
        || (cmd.has_set_locale_params() && cmd.set_locale_params().has_locale_expr())
        || (cmd.has_server_action_params()
            && (cmd.server_action_params().has_optimistic_state()
                || cmd.server_action_params().has_url_expr()
                || cmd.server_action_params().has_params_expr()
                || cmd.server_action_params().has_headers_expr()
                || cmd.server_action_params().has_body_expr()))
        || cmd.has_patch_entities_params()
        || cmd.has_once_key()
        || commands_invoke_host_function(cmd.batch_params().commands())
        || commands_invoke_host_function(cmd.parallel_command_params().commands())
        || (cmd.has_delayed_command_params()
            && command_invokes_host_function(cmd.delayed_command_params().command()))
        || commands_invoke_host_function(cmd.dialog_params().on_confirm())
        || commands_invoke_host_function(cmd.dialog_params().on_cancel())
        || commands_invoke_host_function(cmd.server_action_params().on_success())
        || commands_invoke_host_function(cmd.server_action_params().on_error())
        || commands_invoke_host_function(cmd.conditional_params().then_commands())
        || commands_invoke_host_function(cmd.conditional_params().else_commands())
        || commands_invoke_host_function(cmd.camera_params().on_success())
        || commands_invoke_host_function(cmd.camera_params().on_error())
        || commands_invoke_host_function(cmd.parallel_command_params().on_success())
        || commands_invoke_host_function(cmd.parallel_command_params().on_error())
        || commands_invoke_host_function(cmd.fetch_resource_params().on_success())
        || commands_invoke_host_function(cmd.fetch_resource_params().on_error())
        || (cmd.has_set_timer_params()
            && (cmd.set_timer_params().has_timer_id_expr()
                || cmd.set_timer_params().has_interval_ms_expr()))
        || commands_invoke_host_function(cmd.set_timer_params().commands())
        || (cmd.has_cancel_timer_params() && cmd.cancel_timer_params().has_timer_id_expr())
        || commands_invoke_host_function(cmd.clipboard_params().on_success())
        || commands_invoke_host_function(cmd.clipboard_params().on_error())
        || (cmd.has_auth_params() && cmd.auth_params().has_account_id_expr())
        || commands_invoke_host_function(cmd.auth_params().on_success())
        || commands_invoke_host_function(cmd.auth_params().on_error())
        || commands_invoke_host_function(cmd.notifications_params().on_success())
        || commands_invoke_host_function(cmd.notifications_params().on_error())
        // `FOR_EACH` / `LET` evaluate their exprs at dispatch and bind names
        // that their nested commands read.
        || cmd.has_for_each_params()
        || cmd.has_let_params()
}

/// Sets `StateBinding.reads_row_scope` on each of the node's bindings whose
/// expression reads one of the repeater row's `local_variables`, and clears it
/// on the rest. Only the core can evaluate such a binding, so a renderer shows
/// the value the core applied instead of evaluating it without the row.
fn mark_row_scoped_bindings(
    owned_node: &mut layout_proto::UINodeMut<'_>,
    local_variables: &HashMap<String, ast_evaluator::EvaluatedValue>,
) {
    let flags: Vec<bool> = owned_node
        .state_bindings()
        .iter()
        .map(|b| {
            if !b.has_ast() {
                return false;
            }
            let mut deps = Vec::new();
            extract_dependencies(b.ast(), &mut deps);
            deps.iter().any(|dep| {
                local_variables.contains_key(dep.split('.').next().unwrap_or(dep.as_str()))
            })
        })
        .collect();
    let mut bindings = owned_node.state_bindings_mut();
    for (i, reads_row) in flags.into_iter().enumerate() {
        if let Some(mut binding) = bindings.get_mut(i) {
            if binding.reads_row_scope() != reads_row {
                binding.set_reads_row_scope(reads_row);
            }
        }
    }
}

/// Writes `Action.row_scope` on each of the node's actions that evaluates
/// expressions at dispatch (`commands_ref`, `INVOKE_HOST_FUNCTION` args) and
/// was mounted inside a repeater instance, so a native client can evaluate
/// them with the row's loop variables bound. Any other action loses a
/// `row_scope` the layout carried: only the core writes it.
///
/// A mounted instance's loop variables never change: a changed item
/// re-mounts its instances, and a kept instance has the same item (and, when
/// the template reads the index, the same index). So the scope is written
/// once, here.
fn stamp_action_row_scopes(
    owned_node: &mut layout_proto::UINodeMut<'_>,
    local_variables: &HashMap<String, ast_evaluator::EvaluatedValue>,
) {
    let len = owned_node.actions().len();
    if len == 0 {
        return;
    }
    for i in 0..len {
        let (wants_scope, has_row_scope) = {
            let Some(action) = owned_node.actions().get(i) else {
                continue;
            };
            let wants = !local_variables.is_empty()
                && (action.has_commands_ref()
                    || action.has_once_key()
                    || !action.script_payload().is_empty()
                    || commands_invoke_host_function(action.commands()));
            (wants, action.has_row_scope())
        };
        if !wants_scope && !has_row_scope {
            continue;
        }
        let mut actions = owned_node.actions_mut();
        let Some(mut target) = actions.get_mut(i) else {
            continue;
        };
        if wants_scope {
            let mut scope = layout_proto::LiteralStruct::new();
            for (name, value) in local_variables {
                scope
                    .fields_mut()
                    .insert(name.as_str(), crate::entity_arena::evaluated_to_literal_value(value));
            }
            target.set_row_scope(scope);
        } else {
            target.clear_row_scope();
        }
    }
}

/// Resolves `owned_node` in place: sets the instance id, applies bindings and
/// the class cascade, registers reactivity in `batch`, and recurses into the
/// children -- or, for a repeater, replaces them with the expanded instances.
fn mount_node_in_place(
    mut owned_node: layout_proto::UINodeMut<'_>,
    instance_id_prefix: &str,
    is_root: bool,
    local_variables: &Arc<HashMap<String, ast_evaluator::EvaluatedValue>>,
    style_table: Option<&crate::token_resolver::CoreStyleTable>,
    env: &mut NodeMountEnv<'_, '_>,
) -> Result<(), String> {
    let _depth = RecursionDepthGuard::enter()?;
    let scroll_ctx = std::mem::take(&mut env.batch.next_scroll_ctx);

    let node_type_val = owned_node.r#type();
    // Capture the unmodified template of a repeater node before any in-place mutations.
    let repeater_template = (node_type_val == layout_proto::NodeType::Each
        && owned_node.has_repeater())
    .then(|| std::sync::Arc::new(owned_node.as_view().to_owned()));

    let raw_id = owned_node.id().to_str().unwrap_or_default().to_string();
    let resolved_id = if instance_id_prefix.is_empty() || (raw_id.is_empty() && !is_root) {
        raw_id.clone()
    } else if is_root {
        instance_id_prefix.to_string()
    } else {
        format!("{}:{}", instance_id_prefix, raw_id)
    };

    if resolved_id != raw_id {
        owned_node.set_id(resolved_id.as_str());
    }
    stamp_action_row_scopes(&mut owned_node, local_variables);
    // A patch or spliced sub-layout node arrives here unstripped; its own style is the core's,
    // rebuilt below (`strip_unlinked_styles`).
    if owned_node.has_layout_style() {
        owned_node.clear_layout_style();
    }
    if owned_node.has_hover_style() {
        owned_node.clear_hover_style();
    }
    if owned_node.has_active_style() {
        owned_node.clear_active_style();
    }
    if !owned_node.applied_style_overrides().is_empty() {
        owned_node.applied_style_overrides_mut().clear();
    }

    // Process State Bindings & Reactive AST Bindings for dependency tracking.
    let mut initial_attrs = HashMap::new();
    let mut has_class_binding = false;
    let has_state_bindings = !owned_node.state_bindings().is_empty();
    let has_style_overrides = !owned_node.style_overrides().is_empty();
    let has_class_expr = owned_node.has_class_expr();

    let viewport_state = env.viewport_state;
    let state_store = env.state_store;
    if has_state_bindings || has_style_overrides || has_class_expr {
        env.evaluator.set_shared_local_variables(
            (!local_variables.is_empty()).then(|| Arc::clone(local_variables)),
        );
    }

    let row_locals = || (!local_variables.is_empty()).then(|| Arc::clone(local_variables));
    let mut has_outer_deps = false;
    // Outside a row this clears a flag a payload or an earlier mount left set.
    if has_state_bindings
        && (!local_variables.is_empty()
            || owned_node.state_bindings().iter().any(|b| b.reads_row_scope()))
    {
        mark_row_scoped_bindings(&mut owned_node, local_variables);
    }
    if has_state_bindings || has_style_overrides {
        let node_view = owned_node.as_view();
        let iter = node_view
            .state_bindings()
            .iter()
            .filter(|b| b.has_ast())
            .map(|b| {
                (aether_style_kv::effective_binding_key(b).to_string(), b.ast(), binding_phases(b))
            })
            .chain(
                node_view
                    .style_overrides()
                    .iter()
                    .filter(|o| o.has_value())
                    .map(|o| (crate::style_override_attr(o.field()), o.value(), 0)),
            );
        for (attr_name, ast_view, phases) in iter {
            if attr_name == "class" || attr_name == "className" || attr_name == "classSelectors" {
                has_class_binding = true;
            }

            let ident_opt = match ast_view.expr_kind() {
                ExprKindOneof::IdentExpr(ref id) => Some(id.name().to_str().unwrap_or_default()),
                _ => None,
            };
            let (deps, eval_res, ident_arc) = if let Some(name) = ident_opt {
                let clean = if matches!(name, "Platform.OS" | "Aether.Platform.OS") {
                    "sys.platform"
                } else {
                    name.strip_prefix("state.").unwrap_or(name)
                };
                let root = crate::ast_evaluator::first_path_segment(clean);
                let is_local = local_variables.contains_key(root);
                let tracks_state =
                    !is_local && !clean.is_empty() && clean != "storage" && clean != "session";
                let eval_res = if local_variables.is_empty()
                    && !clean.contains('.')
                    && clean != "storage"
                    && clean != "session"
                {
                    match state_store.get_evaluated_state(clean) {
                        Some(v) => Ok((*v).clone()),
                        None => env.evaluator.resolve_identifier_fresh(name),
                    }
                } else {
                    env.evaluator.resolve_identifier_fresh(name)
                };
                // A dotted read also depends on the key it walked into, unless
                // the store watches the path itself (`StateStore::watch_path`);
                // the evaluator recorded whichever it needs.
                let deps = if tracks_state {
                    let mut d = vec![clean.to_string()];
                    if clean.contains('.') {
                        for read_key in env.evaluator.last_read_keys() {
                            let read_root = crate::ast_evaluator::first_path_segment(read_key);
                            if !local_variables.contains_key(read_root) && !d.contains(read_key) {
                                d.push(read_key.clone());
                            }
                        }
                    }
                    d
                } else {
                    Vec::new()
                };
                (deps, eval_res, Some(Arc::<str>::from(name)))
            } else {
                let mut deps = Vec::new();
                extract_dependencies(ast_view, &mut deps);
                // A loop variable is not a state key: a binding that reads one is
                // re-evaluated when its repeater re-expands, never by a write.
                deps.retain(|dep| {
                    let root = dep.split('.').next().unwrap_or(dep);
                    !local_variables.contains_key(root)
                });
                let eval_res = env.evaluator.evaluate_view(ast_view);
                for read_key in env.evaluator.last_read_keys() {
                    let root = read_key.split('.').next().unwrap_or(read_key);
                    if !local_variables.contains_key(root) && !deps.contains(read_key) {
                        deps.push(read_key.clone());
                    }
                }
                (deps, eval_res, None)
            };

            if !deps.is_empty() {
                has_outer_deps = true;
                let ast = if ident_arc.is_some() {
                    crate::empty_proto_expr_arc()
                } else {
                    Arc::new(ast_view.to_owned())
                };
                for dep_key in deps {
                    env.batch.reactive_ast_bindings.entry(dep_key).or_default().push(
                        ReactiveBinding {
                            node_id: resolved_id.clone(),
                            attribute_name: attr_name.clone(),
                            expression_ast: Arc::clone(&ast),
                            ident_name: ident_arc.clone(),
                            phases,
                            local_variables: row_locals(),
                        },
                    );
                }
            }

            if let Ok(val) = eval_res {
                // A render condition always lands: skipping a null or empty one
                // would leave its node rendered, where web hides it.
                let is_condition = attr_name == crate::ATTR_CONDITIONAL_RENDER;
                let should_apply = is_condition
                    || match &val {
                        ast_evaluator::EvaluatedValue::Null => false,
                        ast_evaluator::EvaluatedValue::String(s)
                            if s.is_empty() && local_variables.is_empty() =>
                        {
                            if let Some(name) = ident_opt {
                                let clean = name.strip_prefix("state.").unwrap_or(name);
                                state_store.expression_read_key(clean).is_some_and(|key| {
                                    state_store.get_state(key.into_owned()).is_some()
                                })
                            } else {
                                true
                            }
                        }
                        _ => true,
                    };
                if should_apply {
                    let val_str = match val {
                        ast_evaluator::EvaluatedValue::Null if is_condition => String::new(),
                        ast_evaluator::EvaluatedValue::Array(_)
                        | ast_evaluator::EvaluatedValue::Object(_) => val.to_state_string(),
                        other => other.coerce_to_string(),
                    };
                    initial_attrs.insert(attr_name, val_str);
                }
            }
        }
    }

    if !local_variables.is_empty() && raw_id.is_empty() && !has_outer_deps && has_state_bindings {
        owned_node.state_bindings_mut().clear();
    }

    // The condition is folded into the typed `hidden` on every reconcile, from
    // the node's evaluated attributes. An authored `hidden` is parked among them
    // so the condition turning on does not clear it.
    if owned_node.hidden() && initial_attrs.contains_key(crate::ATTR_CONDITIONAL_RENDER) {
        initial_attrs.entry("hidden".to_string()).or_insert_with(|| "true".to_string());
    }

    // A `class_expr` is the class list the compilers could not fold: one CEL
    // expression evaluating to a whitespace-separated set of names. It is
    // registered on the same reactive channel as a state binding -- so a write
    // to anything it reads re-evaluates it and re-merges the node -- but under
    // a name of its own. It cannot borrow `className`: that key *replaces* the
    // node's class list in `remerge_node_classes`, and a class expression is a
    // delta over `class_selectors`, never a substitute for it.
    if has_class_expr {
        let ast_view = owned_node.as_view().class_expr();
        let mut deps = Vec::new();
        extract_dependencies(ast_view, &mut deps);
        deps.retain(|dep| {
            let root = dep.split('.').next().unwrap_or(dep);
            !local_variables.contains_key(root)
        });
        let eval_res = env.evaluator.evaluate_view(ast_view);
        for read_key in env.evaluator.last_read_keys() {
            let root = read_key.split('.').next().unwrap_or(read_key);
            if !local_variables.contains_key(root) && !deps.contains(read_key) {
                deps.push(read_key.clone());
            }
        }
        if !deps.is_empty() {
            let ast = Arc::new(ast_view.to_owned());
            for dep_key in deps {
                env.batch.reactive_ast_bindings.entry(dep_key).or_default().push(ReactiveBinding {
                    node_id: resolved_id.clone(),
                    attribute_name: ATTR_CLASS_EXPR.to_string(),
                    expression_ast: Arc::clone(&ast),
                    ident_name: None,
                    // A class list's only effect is the style set, which the tree diffs.
                    phases: 0,
                    local_variables: row_locals(),
                });
            }
        }
        if let Ok(val) = eval_res {
            let val_str = match val {
                ast_evaluator::EvaluatedValue::Null => String::new(),
                other => other.coerce_to_string(),
            };
            initial_attrs.insert(ATTR_CLASS_EXPR.to_string(), val_str);
        }
    }

    if owned_node.has_canvas_2d() {
        let c2d = owned_node.as_view().canvas_2d();
        let mut deps = Vec::new();
        for wk in c2d.watch_keys() {
            if let Ok(key) = wk.to_str() {
                let clean = key.strip_prefix("state.").unwrap_or(key).to_string();
                if !clean.is_empty() && !deps.contains(&clean) {
                    deps.push(clean);
                }
            }
        }
        if c2d.has_draw_expr() {
            extract_dependencies(c2d.draw_expr(), &mut deps);
        }
        deps.retain(|dep| {
            let root = dep.split('.').next().unwrap_or(dep);
            !local_variables.contains_key(root)
        });
        for dep_key in deps {
            env.batch.reactive_ast_bindings.entry(dep_key.clone()).or_default().push(
                ReactiveBinding {
                    node_id: resolved_id.clone(),
                    attribute_name: format!("__ae_canvas_watch_{dep_key}"),
                    expression_ast: crate::empty_proto_expr_arc(),
                    ident_name: Some(Arc::from(dep_key.as_str())),
                    // A redraw of a canvas whose box its style fixes.
                    phases: crate::token_resolver::STYLE_PHASE_PAINT,
                    local_variables: None,
                },
            );
        }
    }

    if owned_node.has_svg_element() {
        let mut deps = Vec::new();
        extract_svg_dependencies(owned_node.as_view().svg_element(), &mut deps);
        deps.retain(|dep| {
            let root = dep.split('.').next().unwrap_or(dep);
            !local_variables.contains_key(root)
        });
        for dep_key in deps {
            env.batch.reactive_ast_bindings.entry(dep_key.clone()).or_default().push(
                ReactiveBinding {
                    node_id: resolved_id.clone(),
                    attribute_name: format!("__ae_svg_watch_{dep_key}"),
                    expression_ast: crate::empty_proto_expr_arc(),
                    ident_name: Some(Arc::from(dep_key.as_str())),
                    phases: crate::token_resolver::STYLE_PHASE_ALL,
                    local_variables: None,
                },
            );
        }
    }

    let node_view = owned_node.as_view();
    let has_styled_run_classes =
        node_view.styled_runs().iter().any(|r| !r.class_selectors().is_empty());
    // A precompiled style (`style` / `style_switch`) is written at mount like a class list was.
    let has_class_channel = !node_view.class_selectors().is_empty()
        || node_view.has_style_switch()
        || has_class_expr
        || has_class_binding
        || state_store.has_class_overrides_for(&resolved_id);
    let needs_class_or_attr_merge =
        has_class_channel || node_view.style() != 0 || !initial_attrs.is_empty();

    let pre_base_style = if !has_class_channel && node_view.style() != 0 {
        match style_table {
            Some(t) => t.materialize(node_view.style(), 0),
            None => crate::token_resolver::GLOBAL_STYLE_TABLE
                .read()
                .ok()
                .and_then(|t| t.materialize(node_view.style(), 0)),
        }
    } else {
        None
    };
    let is_auto_dir = if let Some(ref ls) = pre_base_style {
        ls.layout_direction() == layout_proto::LayoutDirection::Auto
    } else {
        crate::token_resolver::resolved_style(node_view)
            .get()
            .is_some_and(|ls| ls.layout_direction() == layout_proto::LayoutDirection::Auto)
    };
    // Bound attributes never write the node's style (bound style properties are typed
    // `StyleOverride`s), so a node needs the template merge only for its class channel, its
    // overrides, `dir="auto"` resolution, or a bound `dir`, which writes an own style
    // (`apply_attributes_to_proto_node`).
    let only_non_style_bindings = template_archetypes_enabled()
        && !has_class_channel
        && !has_styled_run_classes
        && !is_auto_dir
        && (!has_state_bindings
            || node_view.state_bindings().iter().all(|b| {
                if matches!(
                    aether_style_kv::effective_binding_field(b),
                    Some(
                        layout_proto::BindingField::ClassSelectors
                            | layout_proto::BindingField::Dir
                    )
                ) {
                    return false;
                }
                let key = aether_style_kv::effective_binding_key(b);
                !key.starts_with(crate::CLASS_BINDING_PREFIX)
            }));
    if only_non_style_bindings {
        let mut applied_base = pre_base_style;
        if owned_node.style() != 0 {
            let id = owned_node.style();
            let apply_with_table =
                |table: &crate::token_resolver::CoreStyleTable,
                 node: layout_proto::UINodeMut<'_>,
                 existing_base: Option<Arc<layout_proto::LayoutStyle>>| {
                    if let Some(ref base) = existing_base {
                        if base.list_style_type() == layout_proto::ListStyleType::Unspecified
                            && !table.set_has_animation(id)
                        {
                            return existing_base;
                        }
                    }
                    let (_, b) = table.apply_style_to_node_with_base(node);
                    b
                };
            if let Some(table) = style_table {
                applied_base = apply_with_table(table, owned_node.as_mut(), applied_base);
            } else if let Ok(table) = crate::token_resolver::GLOBAL_STYLE_TABLE.read() {
                applied_base = apply_with_table(&table, owned_node.as_mut(), applied_base);
            }
        }
        if !initial_attrs.is_empty() {
            if initial_attrs.keys().any(|k| !k.starts_with(crate::ATTR_STYLE_OVERRIDE_PREFIX)) {
                crate::apply_attributes_to_proto_node(
                    owned_node.as_mut(),
                    &initial_attrs,
                    &HashMap::new(),
                    &HashMap::new(),
                    false,
                );
            }
            if has_style_overrides {
                AetherHostState::apply_style_overrides_with_base(
                    owned_node.as_mut(),
                    &initial_attrs,
                    applied_base.as_deref().map(protobuf::AsView::as_view),
                    style_table,
                );
            }
        }
    } else if needs_class_or_attr_merge
        || has_styled_run_classes
        || has_state_bindings
        || has_style_overrides
        || is_auto_dir
    {
        let tpl = (has_class_channel
            || has_styled_run_classes
            || is_auto_dir
            || !template_archetypes_enabled())
        .then(|| crate::NodeTemplateStyle::from_node(owned_node.as_view()));
        if needs_class_or_attr_merge {
            viewport_state.remerge_node_classes_with_template(
                owned_node.as_mut(),
                state_store,
                tpl.as_ref(),
                None,
                if initial_attrs.is_empty() { None } else { Some(&initial_attrs) },
                true,
            );
        }
        if let Some(tpl) = tpl {
            if !resolved_id.is_empty() || !template_archetypes_enabled() {
                env.batch.node_template_styles.push((resolved_id.clone(), tpl));
            }
        }
    }

    if !initial_attrs.is_empty() && (!resolved_id.is_empty() || !template_archetypes_enabled()) {
        env.batch.last_evaluated_values.push((resolved_id.clone(), initial_attrs));
    }

    // 7. Mount the children: a repeater's expanded instances replace the
    // template children the deep copy carried; any other node's children are
    // resolved in place, index for index with the template's.
    if let Some(tpl_arc) = repeater_template {
        let repeater = tpl_arc.as_view().repeater();
        let raw_items_key = repeater.items_state_key().to_str().unwrap_or_default();
        let binding = crate::RepeaterBinding {
            node_id: resolved_id.clone(),
            items_state_key: raw_items_key
                .strip_prefix("state.")
                .unwrap_or(raw_items_key)
                .to_string(),
            item_variable_name: repeater
                .item_variable_name()
                .to_str()
                .unwrap_or_default()
                .to_string(),
            index_variable_name: repeater
                .index_variable_name()
                .to_str()
                .unwrap_or_default()
                .to_string(),
            filter: repeater
                .has_filter()
                .then(|| crate::RepeaterFilter::from_proto(repeater.filter())),
            template: tpl_arc,
            instance_id_prefix: instance_id_prefix.to_string(),
            outer_scope: Arc::clone(local_variables),
            window: {
                let window =
                    viewport_state.repeater_window.load(std::sync::atomic::Ordering::Acquire);
                let window =
                    if window > 0 && scroll_ctx.windows_repeaters() { window } else { usize::MAX };
                std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(window))
            },
            compiled_template: crate::RepeaterBinding::empty_compiled_template(),
        };
        let _ = binding.compiled_template();
        for key in binding.watched_keys() {
            env.batch
                .reactive_repeater_bindings
                .entry(key.to_string())
                .or_default()
                .push(binding.clone());
        }
        let instances = expand_repeater_into(&binding, env);
        owned_node.set_children(instances.into_iter());
    } else {
        let child_len = owned_node.children().len();
        if child_len > 0 {
            let child_ctx = ScrollCtx::for_children_of(owned_node.as_view(), scroll_ctx);
            for index in 0..child_len {
                env.batch.next_scroll_ctx = child_ctx;
                let spliced_opt = {
                    let Some(child) = owned_node.as_view().children().get(index) else {
                        continue;
                    };
                    splice_sub_layout_ref(
                        child,
                        &resolved_id,
                        instance_id_prefix,
                        false,
                        local_variables,
                        env,
                    )
                };
                if let Some(spliced) = spliced_opt {
                    owned_node.children_mut().set(index, spliced?);
                    continue;
                }
                let mut children = owned_node.children_mut();
                let child_dst = children.get_mut(index).ok_or_else(|| {
                    format!("Node '{resolved_id}' lost child {index} while mounting")
                })?;
                mount_node_in_place(
                    child_dst,
                    instance_id_prefix,
                    false,
                    local_variables,
                    style_table,
                    env,
                )?;
            }
        }
    }

    crate::token_resolver::resolve_node_tokens_in_place(owned_node.as_mut());
    if is_auto_dir
        || (owned_node.has_layout_style()
            && owned_node.layout_style().layout_direction() == layout_proto::LayoutDirection::Auto)
        || owned_node
            .component_props()
            .get("dir")
            .and_then(|v| v.string_value().to_str().ok())
            .is_some_and(|s| s.eq_ignore_ascii_case("auto"))
    {
        crate::resolve_auto_layout_direction_on_node(owned_node.as_mut());
    }
    Ok(())
}

#[cfg(test)]
#[path = "upb_parser_tests.rs"]
mod upb_parser_tests;
#[path = "upb_repeater_compiled.rs"]
mod upb_repeater_compiled;
#[path = "upb_repeater_diff.rs"]
mod upb_repeater_diff;
#[path = "upb_tree_patches.rs"]
mod upb_tree_patches;

pub(crate) use upb_repeater_compiled::*;
pub(crate) use upb_repeater_diff::*;
pub use upb_tree_patches::*;
