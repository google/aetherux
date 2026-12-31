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

/// Whether `key` belongs to the client rather than to the route on screen, so
/// installing a route ([`StateStore::reset_route_state`]) keeps it: persisted
/// `storage.*` / `session.*`, the device environment `sys.*` (route-delivered
/// `sys.experiments.*` keys are reset unless synced on-device via
/// [`StateStore::set_state`]), `sandbox.*` (purged separately when leaving an
/// untrusted route) and the renderer's own `_aether*` bookkeeping.
pub fn is_client_owned_state_key(key: &str) -> bool {
    key.starts_with("storage.")
        || key.starts_with("session.")
        || key.starts_with(aether_common::constants::SECURITY_SANDBOX_PREFIX)
        || key.starts_with("_aether")
        || ((key == "sys" || key.starts_with("sys."))
            && !key.starts_with(aether_literal_json::EXPERIMENT_FLAG_PREFIX))
}

pub(crate) static NEXT_STATE_STORE_ID: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(1);

/// The reactive key/value store behind bindings, derivations and handlers.
///
/// Writes are O(1): a write takes the map's write lock, updates one entry
/// and releases it before any listener runs. Reads take the read lock for
/// the duration of one lookup. Listeners are invoked with no lock held, so a
/// listener may re-enter the store.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Object)
)]
pub struct StateStore {
    /// Monotonic epoch bumped whenever a new layout is applied or route state
    /// resets (`forget_evaluated_module`), so cached screen `script_module`s
    /// in a realm re-initialize cleanly on reload or re-entry.
    pub(crate) module_epoch: std::sync::atomic::AtomicU64,
    pub(crate) values: std::sync::RwLock<HashMap<String, String>>,
    /// Pre-decoded structured `EvaluatedValue` entries populated directly from
    /// UPB `LiteralValueView` (`list_value`, `struct_value`, scalars) or lazily
    /// decoded once from string writes, eliminating repeated `serde_json::from_str`
    /// passes across `repeater_items` and `AstEvaluator::state_value`.
    pub(crate) evaluated_values:
        std::sync::RwLock<HashMap<String, std::sync::Arc<ast_evaluator::EvaluatedValue>>>,
    /// Pending list-append deltas keyed by state key (`ListDelta::Appended`),
    /// consumed by `AetherHostState::apply_data_update_outcome` during repeater
    /// reconciliation.
    pub(crate) pending_list_deltas: Mutex<HashMap<String, ListDelta>>,
    /// Pending `TreePatches` batches delivered via `ActionResponse` or
    /// `FETCH_RESOURCE` `LayoutResponse`, consumed by
    /// `AetherHostState::reconcile_changed_keys`.
    pub(crate) pending_tree_patches: Mutex<Vec<layout_rust_proto::TreePatches>>,
    /// Monotonic counter for `EVAL_VERSION_TOKEN_PREFIX` tokens.
    pub(crate) eval_version_seq: std::sync::atomic::AtomicU64,
    /// Declarative `ResourceSpec` metadata mirrored from the mounted `UIScreen`
    /// so `apply_resource_response` can honor `append_key`, `cursor_key`,
    /// `loading_key`, and `error_key`.
    pub(crate) resource_specs: Mutex<HashMap<String, ResourceSpec>>,
    /// Last evaluated effective request URL (`Some(url)` when enabled and non-empty,
    /// `None` when disabled/empty) per registered `ResourceSpec`, used by
    /// [`Self::resources_to_refetch_for_changed_keys`].
    pub(crate) resource_last_resolved_urls: Mutex<HashMap<String, Option<String>>>,
    /// Read-through cache of parsed JSON trees (`Some(Arc<Value>)` when the
    /// raw string is valid JSON, `None` when it is a bare unquoted string).
    /// Invalidated on every mutation of `key` so Boa native views (`JsData`)
    /// can traverse structured state in O(1) without re-parsing.
    pub(crate) parsed_json_cache:
        std::sync::RwLock<HashMap<String, Option<std::sync::Arc<serde_json::Value>>>>,
    /// `class.<node>.<class>` overrides indexed by node id, so re-merging one
    /// node's classes reads that node's overrides instead of scanning every
    /// key. Maintained by every write and removal.
    pub(crate) class_overrides:
        std::sync::RwLock<HashMap<String, std::collections::BTreeMap<String, bool>>>,
    /// Keys written on behalf of untrusted routes (`sandbox.*`), scoped to this
    /// store instance so `purge_sandbox_state` clears only this viewport's keys.
    pub(crate) sandbox_keys: Mutex<std::collections::HashSet<String>>,
    /// On-device synced experiment flags (`sys.experiments.<flag>`) written by the
    /// host client (`ExperimentUtils.syncExperiments` / `set_state`). Preserved
    /// across [`Self::reset_route_state`] and prioritized over compiled
    /// `UIScreen.initial_state` defaults while still allowing per-route server
    /// `LayoutResponse.state_delta` overrides.
    pub(crate) device_experiments: std::sync::RwLock<HashMap<String, String>>,
    pub(crate) change_queue: SegQueue<StateChange>,
    // `Arc` so notification can snapshot the list and call out with the lock
    // released: listeners are host callbacks (JNI, uniffi) that may re-enter
    // the store, and a `std::sync::Mutex` is not reentrant.
    pub(crate) listeners: Mutex<Vec<std::sync::Arc<dyn StateChangeListener + Send + Sync>>>,
    pub(crate) locale_formatter:
        std::sync::RwLock<Option<std::sync::Arc<dyn AetherLocaleFormatter>>>,
    pub(crate) use_default_jni_locale_formatter: std::sync::atomic::AtomicBool,
    pub(crate) locale_generation: std::sync::atomic::AtomicU64,
    // Shared behind an `Arc` so `format_message` takes a cheap snapshot instead of
    // deep-cloning the table per call, without holding the lock across the host
    // formatter callbacks (which may re-enter the store).
    pub(crate) screen_messages: std::sync::RwLock<
        std::sync::Arc<
            std::collections::BTreeMap<String, aether_common::i18n_message::I18nMessage>,
        >,
    >,
    pub(crate) batching: std::sync::atomic::AtomicBool,
    pub(crate) batched_changes: Mutex<Vec<StateChange>>,
    pub(crate) entity_bindings: Mutex<Vec<EntityBindingSpec>>,
    pub(crate) projected_entity_fields: Mutex<HashMap<String, std::collections::HashSet<String>>>,
    pub(crate) refreshing_entity_bindings: std::sync::atomic::AtomicBool,
    pub(crate) derived_bindings: Mutex<Vec<DerivedBindingSpec>>,
    pub(crate) written_derived_keys: Mutex<std::collections::HashSet<String>>,
    pub(crate) refreshing_derived_bindings: std::sync::atomic::AtomicBool,
    pub(crate) dirty_derived_keys: Mutex<Vec<String>>,
    /// `UIScreen.command_table`, as amended by `StatePatchOperation.command_key`
    /// ops: key to serialized `CommandList`. `Action.commands_ref` resolves
    /// against it (see `resolve_commands_ref`).
    pub(crate) command_table: std::sync::RwLock<HashMap<String, Vec<u8>>>,
    /// Set while the route rendering from this store is untrusted (see
    /// [`StateStore::set_route_trusted`]): expression reads of `storage.*` /
    /// `session.*` then resolve inside `sandbox.`, as the web state proxy
    /// reads them, so an untrusted layout never sees the host's values.
    pub(crate) route_untrusted: std::sync::atomic::AtomicBool,
    /// Set for a store that does not belong to the host app: an origin
    /// session's or an MCP App guest's ([`StateStore::set_entity_arena_isolated`]).
    /// Its entities live in [`Self::isolated_arena`], never the host's arena.
    pub(crate) arena_isolated: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// An isolated store's arena, made on first use; see [`StateStore::entity_arena`].
    pub(crate) isolated_arena: std::sync::Arc<
        std::sync::OnceLock<std::sync::Arc<std::sync::RwLock<entity_arena::EntityArena>>>,
    >,
    /// Per-store arena used while [`StateStore::is_route_trusted`] is false so an untrusted
    /// route never reads or overwrites the host's (or an origin session's trusted) arena.
    /// Cleared on [`StateStore::reset_route_state`] and [`StateStore::purge_sandbox_state`].
    pub(crate) untrusted_arena: std::sync::Arc<
        std::sync::OnceLock<std::sync::Arc<std::sync::RwLock<entity_arena::EntityArena>>>,
    >,
    /// Strongly-typed target platform (`aether_style_kv::Platform` enum tag).
    pub(crate) platform: std::sync::atomic::AtomicI32,
    /// Optional SQLite-backed `(LayoutCache, namespace)` bound to this store so
    /// trusted `storage.<key>` writes persist across sessions (`"default"` for
    /// the host app, `"origin:<origin>"` for a per-origin session, or
    /// `"account:<id>"` when signed in) and reads lazily restore persisted
    /// `storage.<key>` entries.
    pub(crate) persistent_storage: std::sync::RwLock<Option<(std::sync::Arc<LayoutCache>, String)>>,
    /// Ensures the warning for trusted `storage.<key>` writes on an unbound
    /// `StateStore` is emitted at most once per store instance.
    pub(crate) warned_unbound_storage: std::sync::atomic::AtomicBool,
    /// Active `storage.*` namespace (`"default"` when signed out, `"account:<id>"`
    /// when signed in; `STATE_SEMANTICS.md` §22 rule 4).
    pub(crate) active_storage_namespace: std::sync::RwLock<String>,
    /// The last signed-in account a non-`unknown` snapshot named (`None` after
    /// a sign-out or a 401 sign-out). Rule 4 compares against it, so an
    /// `unknown` snapshot never resets anything (`STATE_SEMANTICS.md` §22).
    pub(crate) auth_last_known_account: std::sync::RwLock<Option<String>>,
    /// In-memory per-namespace `storage.*` snapshots so account switches preserve
    /// each namespace's `storage.*` values even when no SQLite `LayoutCache` is bound.
    pub(crate) in_memory_namespace_storage: Mutex<
        HashMap<
            String,
            HashMap<String, (String, Option<std::sync::Arc<ast_evaluator::EvaluatedValue>>)>,
        >,
    >,
    /// `storage.<key>` keys the bound namespace was found not to hold, so a
    /// repeated read of an unset key does not go back to the database (see
    /// `load_persistent_storage_if_missing`). Cleared on every rebind.
    pub(crate) persistent_misses: Mutex<std::collections::HashSet<String>>,
    /// Bounded FIFO tracker suppressing duplicate taps on the same push notification `id`
    /// (`STATE_SEMANTICS.md` §25 rule 3).
    pub(crate) notification_tap_deduper:
        Mutex<aether_common::notifications::NotificationTapDeduper>,
    /// Dotted paths an expression read by walking into a stored structured
    /// value (`form.email` resolved through `form`), keyed by first segment,
    /// each with the value it last resolved to. A change to a key that is a
    /// proper prefix of a watched path republishes the path only when its
    /// value changed ([`Self::publish_change`]), so a binding that read one
    /// field wakes only when that field changes. Bounded by
    /// `MAX_WATCHED_PATHS`; past it, readers subscribe to the whole key.
    pub(crate) watched_paths: std::sync::RwLock<
        HashMap<String, HashMap<String, Option<std::sync::Arc<ast_evaluator::EvaluatedValue>>>>,
    >,
    pub(crate) watched_path_count: std::sync::atomic::AtomicUsize,
    /// Per-embed guest context installed on isolated child `StateStore` instances
    /// hosting native `.pb` `<McpApp>` embeds (`core/src/mcp_apps.rs`).
    pub(crate) mcp_app_guest: Mutex<Option<crate::mcp_apps::McpAppGuestContext>>,
    /// Monotonic, never-recycled identifier for this `StateStore` instance (isolates per-window
    /// same-route router location state inside the shared `"trusted"` Boa realm).
    pub(crate) store_id: u64,
    /// Monotonic generation bumped on `reset_route_state()` so Boa drops stale location
    /// subscriptions and re-seeds on route swaps or same-path reloads.
    pub(crate) location_epoch: std::sync::atomic::AtomicU64,
    /// Events from the app that no script has taken yet (`host_events.rs`).
    pub(crate) host_events: Mutex<crate::host_events::HostEventQueue>,
}

#[derive(Clone, Debug)]
pub struct EntityBindingSpec {
    pub state_key: String,
    pub entity_type: String,
    pub entity_id_expr: ProtoExpr,
}

impl EntityBindingSpec {
    pub fn from_proto(eb: layout_rust_proto::EntityBindingView<'_>) -> Option<Self> {
        let state_key = eb.state_key().to_str().ok()?.to_string();
        let entity_type = eb.entity_type().to_str().ok()?.to_string();
        if state_key.is_empty() || entity_type.is_empty() || !eb.has_entity_id_expr() {
            return None;
        }
        Some(Self { state_key, entity_type, entity_id_expr: eb.entity_id_expr().to_owned() })
    }
}

#[derive(Clone, Debug)]
pub struct DerivedBindingSpec {
    pub key: String,
    pub expr: ProtoExpr,
}

impl DerivedBindingSpec {
    pub fn from_proto(db: layout_rust_proto::DerivedBindingView<'_>) -> Option<Self> {
        let key = db.key().to_str().ok()?.to_string();
        if key.is_empty() || !db.has_expr() {
            return None;
        }
        Some(Self { key, expr: db.expr().to_owned() })
    }
}

impl Default for StateStore {
    fn default() -> Self {
        Self::new()
    }
}

impl StateStore {
    /// Extracts pure-Rust state maps so a caller can drop them on a background thread while
    /// dropping `self` (and any JNI `GlobalRef` listeners or locale formatters it holds) on an
    /// attached JVM thread.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn take_heavy_resources_for_drop(&self) -> Box<dyn Send + 'static> {
        let vals = std::mem::take(&mut *self.values.write_recover());
        let evals = std::mem::take(&mut *self.evaluated_values.write_recover());
        let deltas = std::mem::take(&mut *self.pending_list_deltas.lock_recover());
        let tree_patches = std::mem::take(&mut *self.pending_tree_patches.lock_recover());
        let specs = std::mem::take(&mut *self.resource_specs.lock_recover());
        let spec_urls = std::mem::take(&mut *self.resource_last_resolved_urls.lock_recover());
        let json = std::mem::take(&mut *self.parsed_json_cache.write_recover());
        let classes = std::mem::take(&mut *self.class_overrides.write_recover());
        let sandbox = std::mem::take(&mut *self.sandbox_keys.lock_recover());
        let cmds = std::mem::take(&mut *self.command_table.write_recover());
        let entities = std::mem::take(&mut *self.entity_bindings.lock_recover());
        let projected = std::mem::take(&mut *self.projected_entity_fields.lock_recover());
        let derived = std::mem::take(&mut *self.derived_bindings.lock_recover());
        let written_derived = std::mem::take(&mut *self.written_derived_keys.lock_recover());
        let dirty_derived = std::mem::take(&mut *self.dirty_derived_keys.lock_recover());
        let ns_storage = std::mem::take(&mut *self.in_memory_namespace_storage.lock_recover());
        let mcp_guest = self.mcp_app_guest.lock_recover().take();
        Box::new((
            vals,
            evals,
            deltas,
            tree_patches,
            specs,
            spec_urls,
            json,
            classes,
            sandbox,
            cmds,
            entities,
            projected,
            derived,
            written_derived,
            dirty_derived,
            ns_storage,
            mcp_guest,
        ))
    }

    /// Calls `f` with the raw stored values under one read lock, without
    /// copying them. A structured value reads as its version token
    /// (`EVAL_VERSION_TOKEN_PREFIX`); use [`Self::get_state`] for those.
    pub(crate) fn with_raw_values<R>(&self, f: impl FnOnce(&HashMap<String, String>) -> R) -> R {
        f(&self.values.read_recover())
    }

    /// The key an expression read of `key` resolves to under the route's
    /// trust (see [`StateStore::set_route_trusted`]): on an untrusted route a
    /// `storage.` / `session.` key moves under `sandbox.` and the bare
    /// `storage` / `session` roots name nothing (`None`). Every other key,
    /// and every key on a trusted route, reads as itself.
    pub fn expression_read_key<'k>(&self, key: &'k str) -> Option<std::borrow::Cow<'k, str>> {
        if self.is_route_trusted() {
            return Some(std::borrow::Cow::Borrowed(key));
        }
        if key == "storage" || key == "session" {
            return None;
        }
        if key.starts_with("storage.") || key.starts_with("session.") {
            return Some(std::borrow::Cow::Owned(format!(
                "{}{}",
                aether_common::constants::SECURITY_SANDBOX_PREFIX,
                key
            )));
        }
        Some(std::borrow::Cow::Borrowed(key))
    }
}

/// Splits a `class.<node>.<class>` key into `(node, class)`.
///
/// The class is the last segment; the node id may itself contain dots. Keys
/// with an empty node or class are not overrides.
pub(crate) fn class_override_key(key: &str) -> Option<(&str, &str)> {
    let rest = key.strip_prefix("class.")?;
    let (node, class) = rest.rsplit_once('.')?;
    if node.is_empty() || class.is_empty() {
        return None;
    }
    Some((node, class))
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
impl StateStore {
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
        let store = Self {
            module_epoch: std::sync::atomic::AtomicU64::new(0),
            values: std::sync::RwLock::new(HashMap::new()),
            evaluated_values: std::sync::RwLock::new(HashMap::new()),
            pending_list_deltas: Mutex::new(HashMap::new()),
            pending_tree_patches: Mutex::new(Vec::new()),
            eval_version_seq: std::sync::atomic::AtomicU64::new(1),
            resource_specs: Mutex::new(HashMap::new()),
            resource_last_resolved_urls: Mutex::new(HashMap::new()),
            parsed_json_cache: std::sync::RwLock::new(HashMap::new()),
            class_overrides: std::sync::RwLock::new(HashMap::new()),
            sandbox_keys: Mutex::new(std::collections::HashSet::new()),
            device_experiments: std::sync::RwLock::new(HashMap::new()),
            change_queue: SegQueue::new(),
            listeners: Mutex::new(Vec::new()),
            locale_formatter: std::sync::RwLock::new(None),
            use_default_jni_locale_formatter: std::sync::atomic::AtomicBool::new(false),
            locale_generation: std::sync::atomic::AtomicU64::new(0),
            screen_messages: std::sync::RwLock::new(std::sync::Arc::default()),
            batching: std::sync::atomic::AtomicBool::new(false),
            batched_changes: Mutex::new(Vec::new()),
            entity_bindings: Mutex::new(Vec::new()),
            projected_entity_fields: Mutex::new(HashMap::new()),
            refreshing_entity_bindings: std::sync::atomic::AtomicBool::new(false),
            derived_bindings: Mutex::new(Vec::new()),
            written_derived_keys: Mutex::new(std::collections::HashSet::new()),
            refreshing_derived_bindings: std::sync::atomic::AtomicBool::new(false),
            dirty_derived_keys: Mutex::new(Vec::new()),
            command_table: std::sync::RwLock::new(HashMap::new()),
            route_untrusted: std::sync::atomic::AtomicBool::new(false),
            arena_isolated: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            isolated_arena: std::sync::Arc::new(std::sync::OnceLock::new()),
            untrusted_arena: std::sync::Arc::new(std::sync::OnceLock::new()),
            platform: std::sync::atomic::AtomicI32::new(0),
            persistent_storage: std::sync::RwLock::new(None),
            warned_unbound_storage: std::sync::atomic::AtomicBool::new(false),
            active_storage_namespace: std::sync::RwLock::new("default".to_string()),
            auth_last_known_account: std::sync::RwLock::new(None),
            in_memory_namespace_storage: Mutex::new(HashMap::new()),
            persistent_misses: Mutex::new(std::collections::HashSet::new()),
            notification_tap_deduper: Mutex::new(
                aether_common::notifications::NotificationTapDeduper::new(),
            ),
            watched_paths: std::sync::RwLock::new(HashMap::new()),
            watched_path_count: std::sync::atomic::AtomicUsize::new(0),
            mcp_app_guest: Mutex::new(None),
            store_id: NEXT_STATE_STORE_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            location_epoch: std::sync::atomic::AtomicU64::new(0),
            host_events: Mutex::default(),
        };
        store.seed_default_auth_state();
        store.seed_default_notifications_state();
        store
    }

    /// Binds this store's `storage.*` namespace to `layout_cache` under
    /// `namespace_id` (e.g. `"default"` for the host app, `"origin:<origin>"`
    /// for a per-origin session, or `"account:<id>"` when signed in), or clears
    /// the binding when `layout_cache` is `None` or `namespace_id` is empty /
    /// reserved.
    pub fn bind_persistent_storage(
        &self,
        layout_cache: Option<std::sync::Arc<LayoutCache>>,
        namespace_id: String,
    ) {
        let ns = namespace_id.trim();
        if !ns.is_empty() && !crate::boa_runtime::is_reserved_storage_namespace(ns) {
            *self.active_storage_namespace.write_recover() = ns.to_string();
        }
        let target = match layout_cache {
            Some(cache)
                if !ns.is_empty() && !crate::boa_runtime::is_reserved_storage_namespace(ns) =>
            {
                Some((cache, ns.to_string()))
            }
            _ => None,
        };
        *self.persistent_storage.write_recover() = target;
        // What was missing from the old namespace says nothing about the new one.
        self.persistent_misses.lock_recover().clear();
    }

    /// Returns the active `storage.*` namespace (`"default"` when signed out,
    /// `"account:<id>"` when signed in; `STATE_SEMANTICS.md` §22 rule 4).
    pub fn active_storage_namespace(&self) -> String {
        self.active_storage_namespace.read_recover().clone()
    }

    /// Applies a JSON-encoded [`crate::auth_state::AuthSnapshot`] (`{status,
    /// account, accounts}`) to this store (`STATE_SEMANTICS.md` §22 rule 4),
    /// performing an atomic account-change reset when the active signed-in
    /// account changes. Returns `true` when the active account changed (so the
    /// client should clear its route/resource caches and re-request the active
    /// route).
    pub fn apply_auth_snapshot_json(
        &self,
        snapshot_json: String,
        layout_cache: Option<std::sync::Arc<LayoutCache>>,
    ) -> bool {
        let Ok(snapshot) = crate::auth_state::AuthSnapshot::from_json_str(&snapshot_json) else {
            aether_warn!("apply_auth_snapshot_json: invalid snapshot JSON");
            return false;
        };
        self.apply_auth_snapshot(snapshot, layout_cache)
    }

    /// Sets `sys.auth.status = "signed_out"` and `sys.auth.account = null`
    /// after an unrecoverable 401 refresh failure (`STATE_SEMANTICS.md` §22
    /// rule 3), preserving `sys.auth.accounts`.
    pub fn mark_auth_signed_out(&self) {
        self.mark_auth_signed_out_internal();
    }

    /// Publishes `sys.notifications.permission` (`"default"`, `"granted"`,
    /// `"denied"`, or `"provisional"`) and `sys.notifications.registered`
    /// (`STATE_SEMANTICS.md` §25).
    pub fn publish_notifications_state_values(&self, permission: String, registered: bool) {
        self.publish_notifications_state(crate::notifications_state::NotificationsSnapshot {
            permission: crate::notifications_state::NotificationPermission::parse(&permission),
            registered,
        });
    }

    /// Evaluates a push notification tap against `allowed_routes` and this store's
    /// duplicate-tap deduper (`STATE_SEMANTICS.md` §25 rule 3).
    pub fn evaluate_notification_tap(
        &self,
        payload_json: String,
        allowed_routes: Vec<String>,
        cold_start: bool,
    ) -> crate::notifications_state::NotificationTapOutcome {
        self.evaluate_notification_tap_internal(&payload_json, &allowed_routes, cold_start)
    }

    /// Clears the duplicate notification-tap history on this store.
    pub fn reset_notification_tap_history(&self) {
        self.notification_tap_deduper.lock_recover().clear();
    }

    /// Records whether the route rendering from this store is trusted. While
    /// it is not, every expression read of a `storage.` / `session.` key
    /// resolves to the same key under `sandbox.` -- where the route's own
    /// writes to those keys already go (`gated_state_key_str`) -- and the bare
    /// `storage` / `session` roots read as null. This is the read half of the
    /// web runtime's sandbox (`createStateProxy` in `plugins/state.ts`).
    /// Hosts call it whenever the route's trust is decided (a viewport pushes
    /// its own, untrusted by default, when the store is attached); a new store
    /// is trusted until then.
    pub fn set_route_trusted(&self, trusted: bool) {
        self.route_untrusted.store(!trusted, std::sync::atomic::Ordering::Release);
    }

    /// Whether the route rendering from this store is trusted; see
    /// [`StateStore::set_route_trusted`].
    pub fn is_route_trusted(&self) -> bool {
        !self.route_untrusted.load(std::sync::atomic::Ordering::Acquire)
    }

    /// Whether a cache invalidation `pattern` (`InvalidateResourcesParams.tag_pattern`)
    /// covers the resource `resource_id`: the pattern matches the id or one of the tags
    /// the resource declares (`Resource.tags`). The pattern is a glob anchored at both
    /// ends in which `*` is the only wildcard ([`invalidation_glob_matches`]), for
    /// trusted and untrusted routes alike. An empty pattern matches nothing. Android
    /// and iOS both ask this; web applies the same rule
    /// (`ResourceTagRegistry.getMatchedResourceIds` in `rpc.ts`).
    pub fn invalidation_matches_resource(&self, pattern: String, resource_id: String) -> bool {
        if pattern.is_empty() {
            return false;
        }
        if invalidation_glob_matches(&pattern, &resource_id) {
            return true;
        }
        self.resource_specs.lock_recover().get(&resource_id).is_some_and(|spec| {
            spec.tags.iter().any(|tag| invalidation_glob_matches(&pattern, tag))
        })
    }

    /// Registered `Resource` IDs on the mounted screen covered by `pattern`
    /// ([`StateStore::invalidation_matches_resource`]), in sorted order. Paired
    /// with the host's cache IDs so `INVALIDATE_RESOURCES` refetches matching
    /// declared resources even if their initial fetch failed or was never
    /// cached, matching web (`ResourceTagRegistry.getMatchedResourceIds`).
    pub fn matched_registered_resource_ids(&self, pattern: String) -> Vec<String> {
        if pattern.is_empty() {
            return Vec::new();
        }
        let specs = self.resource_specs.lock_recover();
        let mut ids: Vec<String> = specs
            .values()
            .filter(|spec| {
                invalidation_glob_matches(&pattern, &spec.id)
                    || spec.tags.iter().any(|tag| invalidation_glob_matches(&pattern, tag))
            })
            .map(|spec| spec.id.clone())
            .collect();
        ids.sort();
        ids
    }

    fn fork_detached_with_storage(&self) -> Self {
        let forked = self.fork_detached();
        if let Some((cache, ns)) = self.persistent_storage() {
            forked.bind_persistent_storage(Some(cache), ns);
        }
        forked
    }

    /// Resolves the effective request URL (`fetch_url_expr` if set, otherwise
    /// `fetch_url`) of a registered `Resource`, or `None` when the resource is
    /// unknown, disabled (`enabled_expr` is falsy), or resolves to an empty URL.
    pub fn resolve_registered_resource_url(&self, resource_id: String) -> Option<String> {
        let spec = self.resource_specs.lock_recover().get(&resource_id).cloned()?;
        let eval_store = std::sync::Arc::new(self.fork_detached_with_storage());
        if !spec.is_enabled(eval_store.clone()) {
            return None;
        }
        spec.resolve_fetch_url(eval_store)
    }

    /// Registered `Resource` IDs on the mounted screen that are currently enabled
    /// and resolve to a non-empty fetch URL, in sorted order, while seeding
    /// `resource_last_resolved_urls` so subsequent [`Self::resources_to_refetch_for_changed_keys`]
    /// calls only fire when a reactive URL or `enabled_expr` transitions.
    pub fn registered_resource_ids_to_fetch_on_mount(&self) -> Vec<String> {
        let specs: Vec<ResourceSpec> =
            self.resource_specs.lock_recover().values().cloned().collect();
        if specs.is_empty() {
            return Vec::new();
        }
        let eval_store = std::sync::Arc::new(self.fork_detached_with_storage());
        let mut last_urls = self.resource_last_resolved_urls.lock_recover();
        let mut ids = Vec::new();
        for spec in specs {
            let resolved = if spec.is_enabled(eval_store.clone()) {
                spec.resolve_fetch_url(eval_store.clone())
            } else {
                None
            };
            last_urls.insert(spec.id.clone(), resolved.clone());
            if resolved.is_some() {
                ids.push(spec.id);
            }
        }
        ids.sort();
        ids
    }

    /// Evaluates registered resources that depend on any of `changed_keys` (via
    /// `fetch_url_expr` or `enabled_expr`) and returns the sorted `resource_id`s
    /// whose effective enabled request URL changed to a non-empty URL.
    ///
    /// Runs on every state drain, so the store is only forked for evaluation
    /// when some resource actually depends on a changed key. A change to a key
    /// the resource itself writes (its id, `append_key`, `cursor_key`,
    /// `loading_key`, `error_key`, `resource.<id>.*`) never refetches it: a URL
    /// built from its own cursor would otherwise page through the whole
    /// collection on its own, one response triggering the next request.
    pub fn resources_to_refetch_for_changed_keys(&self, changed_keys: Vec<String>) -> Vec<String> {
        if changed_keys.is_empty() {
            return Vec::new();
        }
        let candidates: Vec<ResourceSpec> = self
            .resource_specs
            .lock_recover()
            .values()
            .filter(|spec| spec.fetch_url_expr.is_some() || spec.enabled_expr.is_some())
            .filter(|spec| {
                let mut deps = Vec::new();
                if let Some(ref expr) = spec.fetch_url_expr {
                    upb_parser::extract_dependencies(expr.as_view(), &mut deps);
                }
                if let Some(ref expr) = spec.enabled_expr {
                    upb_parser::extract_dependencies(expr.as_view(), &mut deps);
                }
                let own_prefix = format!("resource.{}.", spec.id);
                let is_own_output = |key: &str| {
                    key == spec.id
                        || key.starts_with(&own_prefix)
                        || (!spec.append_key.is_empty() && key == spec.append_key)
                        || (!spec.cursor_key.is_empty() && key == spec.cursor_key)
                        || (!spec.loading_key.is_empty() && key == spec.loading_key)
                        || (!spec.error_key.is_empty() && key == spec.error_key)
                };
                changed_keys.iter().filter(|k| !is_own_output(k)).any(|k| {
                    deps.iter().any(|d| {
                        k == d
                            || k.strip_prefix(d.as_str()).is_some_and(|rest| rest.starts_with('.'))
                            || d.strip_prefix(k.as_str()).is_some_and(|rest| rest.starts_with('.'))
                    })
                })
            })
            .cloned()
            .collect();
        if candidates.is_empty() {
            return Vec::new();
        }
        let eval_store = std::sync::Arc::new(self.fork_detached_with_storage());
        let mut last_urls = self.resource_last_resolved_urls.lock_recover();
        let mut ids = Vec::new();
        for spec in candidates {
            let next_url = if spec.is_enabled(eval_store.clone()) {
                spec.resolve_fetch_url(eval_store.clone())
            } else {
                None
            };
            let prev_url = last_urls.insert(spec.id.clone(), next_url.clone()).flatten();
            if next_url != prev_url && next_url.is_some() {
                ids.push(spec.id);
            }
        }
        ids.sort();
        ids
    }

    /// Marks a registered resource as in flight (`is_loading`: `resource.<id>.status`
    /// becomes `"loading"` and `resource.<id>.error` is cleared) or no longer in
    /// flight (`!is_loading`: the status is left to the caller, which knows whether
    /// the resource loaded or failed). Either way, `ResourceSpec.loading_key` is
    /// synchronized when the mounted screen declares one, in a single batch.
    pub fn set_resource_loading(&self, resource_id: String, is_loading: bool) {
        if resource_id.is_empty() {
            return;
        }
        let loading_key =
            self.get_resource_spec(&resource_id).map(|s| s.loading_key).unwrap_or_default();
        let is_trusted = self.is_route_trusted();
        let was_batching = self.batching.load(std::sync::atomic::Ordering::SeqCst);
        if !was_batching {
            self.begin_batch();
        }
        if is_loading {
            self.set_state(format!("resource.{resource_id}.status"), "loading".to_string());
            self.set_state(format!("resource.{resource_id}.error"), String::new());
        }
        if !loading_key.is_empty() {
            let _ = self.write_gated_evaluated_state(
                loading_key,
                ast_evaluator::EvaluatedValue::Boolean(is_loading),
                false,
                StateWriteSource::LayoutCommand,
                is_trusted,
            );
        }
        if !was_batching {
            self.commit_batch();
        }
    }

    /// Marks `resource.<id>.status` as `"error"`, records `error_message` under
    /// `resource.<id>.error`, and synchronizes `ResourceSpec.loading_key` (`false`)
    /// and `ResourceSpec.error_key` (`error_message`) when declared on the mounted
    /// screen.
    pub fn set_resource_error(&self, resource_id: String, error_message: String) {
        if resource_id.is_empty() {
            return;
        }
        let spec = self.get_resource_spec(&resource_id);
        let loading_key = spec.as_ref().map(|s| s.loading_key.as_str()).unwrap_or("");
        let error_key = spec.as_ref().map(|s| s.error_key.as_str()).unwrap_or("");
        let is_trusted = self.is_route_trusted();
        let was_batching = self.batching.load(std::sync::atomic::Ordering::SeqCst);
        if !was_batching {
            self.begin_batch();
        }
        self.set_state(format!("resource.{resource_id}.error"), error_message.clone());
        self.set_state(format!("resource.{resource_id}.status"), "error".to_string());
        if !loading_key.is_empty() {
            let _ = self.write_gated_evaluated_state(
                loading_key.to_string(),
                ast_evaluator::EvaluatedValue::Boolean(false),
                false,
                StateWriteSource::LayoutCommand,
                is_trusted,
            );
        }
        if !error_key.is_empty() {
            let _ = self.write_gated_state(
                error_key.to_string(),
                error_message,
                StateWriteSource::LayoutCommand,
                is_trusted,
            );
        }
        if !was_batching {
            self.commit_batch();
        }
    }

    /// `ResourceSpec.stale_time_ms` of the registered resource `resource_id`
    /// (0 when unknown or not set: always revalidate).
    pub fn resource_stale_time_ms(&self, resource_id: String) -> u64 {
        self.get_resource_spec(&resource_id).map(|s| s.stale_time_ms).unwrap_or(0)
    }

    /// Paints a registered entity-set resource (`ResourceSpec.entity_type` set,
    /// not paginated) from this store's entity arena when the arena already holds
    /// the set, as the web runtime does on mount (`rpc.ts`): the set was
    /// hydrated on another screen or edited since (an optimistic `useEntity`
    /// save), and those edits are newer than any cached response body, whose
    /// replay would revert them. Re-publishes the set to its readers, marks the
    /// resource loaded and clears `loading_key` / `error_key`. Returns whether
    /// the set was in the arena; `false` leaves everything untouched so the
    /// caller fetches (or replays its cache) as before.
    pub fn hydrate_entity_set_from_arena(&self, resource_id: String) -> bool {
        let Some(spec) = self.get_resource_spec(&resource_id) else {
            return false;
        };
        if spec.entity_type.is_empty() || !spec.append_key.is_empty() {
            return false;
        }
        // An untrusted route never paints from the arena, as on the web (`rpc.ts`): it fetches.
        if !self.is_route_trusted() {
            return false;
        }
        if self.entity_arena().read_recover().get_set(&resource_id).is_none() {
            return false;
        }
        let is_trusted = self.is_route_trusted();
        let was_batching = self.batching.load(std::sync::atomic::Ordering::SeqCst);
        if !was_batching {
            self.begin_batch();
        }
        self.pending_list_deltas.lock_recover().remove(&resource_id);
        self.bump_structured_key(resource_id.clone());
        self.set_state(format!("resource.{resource_id}.status"), "loaded".to_string());
        self.set_state(format!("resource.{resource_id}.error"), String::new());
        if !spec.loading_key.is_empty() {
            let _ = self.write_gated_evaluated_state(
                spec.loading_key.clone(),
                ast_evaluator::EvaluatedValue::Boolean(false),
                false,
                StateWriteSource::LayoutCommand,
                is_trusted,
            );
        }
        if !spec.error_key.is_empty() {
            let _ = self.write_gated_state(
                spec.error_key.clone(),
                String::new(),
                StateWriteSource::LayoutCommand,
                is_trusted,
            );
        }
        if !was_batching {
            self.commit_batch();
        }
        true
    }

    /// Registers the host's CLDR formatter (`FoundationLocaleFormatter` on Apple platforms,
    /// `IcuLocaleFormatter` on Android).
    pub fn set_locale_formatter(&self, formatter: Box<dyn AetherLocaleFormatter>) {
        self.use_default_jni_locale_formatter.store(false, std::sync::atomic::Ordering::Release);
        let arc_fmt: std::sync::Arc<dyn AetherLocaleFormatter> = std::sync::Arc::from(formatter);
        *self.locale_formatter.write_recover() = Some(arc_fmt);
        self.locale_generation.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    /// Returns `true` when a host [`AetherLocaleFormatter`] is currently registered on this store.
    pub fn has_locale_formatter(&self) -> bool {
        self.locale_formatter.read_recover().is_some()
            || self.use_default_jni_locale_formatter.load(std::sync::atomic::Ordering::Acquire)
    }

    /// Removes any registered host [`AetherLocaleFormatter`], reverting to the pure-Rust
    /// `en-US` fallback.
    pub fn clear_locale_formatter(&self) {
        self.use_default_jni_locale_formatter.store(false, std::sync::atomic::Ordering::Release);
        *self.locale_formatter.write_recover() = None;
        self.locale_generation.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    /// Increments the locale generation counter when the OS locale changes and refreshes
    /// `sys.deviceLocale` from the registered host formatter (publishing a change notification
    /// so bindings that depend on `sys.deviceLocale` re-evaluate).
    pub fn bump_locale_generation(&self) -> u64 {
        let next = self.locale_generation.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        let fmt_opt = self.locale_formatter_arc();
        let current_opt = fmt_opt.map(|f| f.current_locale());
        if let Some(loc) = current_opt {
            let trimmed = loc.trim();
            if !trimmed.is_empty() {
                let prev =
                    self.get_state(aether_common::constants::KEY_SYS_DEVICE_LOCALE.to_string());
                if prev.as_deref() == Some(trimmed) {
                    self.publish_change(
                        aether_common::constants::KEY_SYS_DEVICE_LOCALE.to_string(),
                        trimmed.to_string(),
                    );
                } else {
                    self.set_state(
                        aether_common::constants::KEY_SYS_DEVICE_LOCALE.to_string(),
                        trimmed.to_string(),
                    );
                }
                return next;
            }
        }
        let existing = self
            .get_state(aether_common::constants::KEY_SYS_DEVICE_LOCALE.to_string())
            .unwrap_or_else(|| "en-US".to_string());
        self.publish_change(aether_common::constants::KEY_SYS_DEVICE_LOCALE.to_string(), existing);
        next
    }

    /// Returns the current locale generation counter.
    pub fn get_locale_generation(&self) -> u64 {
        self.locale_generation.load(std::sync::atomic::Ordering::SeqCst)
    }

    pub fn get_state(&self, key: String) -> Option<String> {
        let in_mem = self.values.read_recover().get(&key).cloned();
        let raw_opt = in_mem.or_else(|| self.load_persistent_storage_if_missing(&key));
        match raw_opt {
            Some(s) if s.starts_with(EVAL_VERSION_TOKEN_PREFIX) => self
                .evaluated_values
                .read_recover()
                .get(&key)
                .map(|ev| ev.to_state_string())
                .or(Some(String::new())),
            other => other,
        }
    }

    pub fn begin_batch(&self) {
        self.batching.store(true, std::sync::atomic::Ordering::SeqCst);
    }

    pub fn commit_batch(&self) {
        self.batching.store(false, std::sync::atomic::Ordering::SeqCst);
        let mut batched = self.batched_changes.lock_recover();
        if !batched.is_empty() {
            let changes: Vec<StateChange> = batched.drain(..).collect();
            drop(batched);
            for change in &changes {
                self.change_queue.push(change.clone());
            }
            let listeners = self.listener_snapshot();
            for change in &changes {
                for listener in listeners.iter() {
                    listener.on_state_changed(&change.key, &change.value);
                }
            }
        }
    }

    /// Writes `value` under `key`. A write of the value already stored is a
    /// no-op: nothing is queued and no listener runs.
    ///
    /// A structured-value version token (`EVAL_VERSION_TOKEN_PREFIX`) is never
    /// stored: hosts echo polled change values back through
    /// `apply_data_update`, and a stale token must not clobber a newer value.
    pub fn set_state(&self, key: String, value: String) {
        if value.starts_with(EVAL_VERSION_TOKEN_PREFIX)
            || crate::auth_state::is_read_only_auth_state_key(&key)
            || crate::notifications_state::is_read_only_notifications_state_key(&key)
            || crate::mcp_apps::is_read_only_mcp_guest_state_key(&key)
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
        if key.starts_with(aether_literal_json::EXPERIMENT_FLAG_PREFIX)
            && key.len() > aether_literal_json::EXPERIMENT_FLAG_PREFIX.len()
        {
            self.device_experiments.write_recover().insert(key.clone(), value.clone());
        }
        {
            let mut values = self.values.write_recover();
            if values.get(&key).is_some_and(|prev| *prev == value) {
                return;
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
            self.evaluated_values.write_recover().remove(&key);
            self.pending_list_deltas.lock_recover().remove(&key);
            self.parsed_json_cache.write_recover().remove(&key);
        }
        // Internal same-route location bookkeeping written by native hosts: never fire
        // `StateChangeDrain` listeners, persistence, or derived-binding refreshes.
        if key == "_aether_loc_route" || key == "_aether_loc_epoch" {
            return;
        }
        self.sync_persistent_storage(&key, Some(&value));
        self.index_class_override(&key, Some(&value));
        self.publish_change(key, value);
        self.refresh_entity_bindings();
        self.refresh_derived_bindings();
    }

    /// Appends `chunk` onto `key`'s stored string in place (amortized O(1) growth) and caches the
    /// result as a typed plain string in `evaluated_values`, skipping JSON parsing for streamed
    /// text. Empty chunks and writes to read-only keys are no-ops.
    pub fn append_state_string(&self, key: String, chunk: String) {
        let _ = self.append_state_string_changed(key, chunk);
    }

    // Pops and returns all accumulated state changes since the last poll (lock-free!)
    pub fn poll_state_changes(&self) -> Vec<StateChange> {
        let mut changes = Vec::new();
        while let Some(change) = self.change_queue.pop() {
            changes.push(change);
        }
        changes
    }

    /// Non-allocating check for whether `poll_state_changes` would return any items.
    pub fn has_pending_state_changes(&self) -> bool {
        !self.change_queue.is_empty()
    }

    /// Registers a host sink that is invoked for every committed change, and
    /// returns the token that `unregister_change_sink` takes. The sink is
    /// called on the writing thread; see `StateChangeSink`.
    pub fn register_change_sink(&self, sink: Box<dyn StateChangeSink>) -> u64 {
        let token = NEXT_SINK_TOKEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut listeners = self.listeners.lock_recover();
        listeners.push(std::sync::Arc::new(SinkListener { sink, token }));
        token
    }

    /// Removes the sink registered under `token`; a no-op for an unknown token.
    pub fn unregister_change_sink(&self, token: u64) {
        if token == 0 {
            return;
        }
        let mut listeners = self.listeners.lock_recover();
        listeners.retain(|listener| listener.sink_token() != token);
    }

    /// Deletes `key` outright. Listeners and the change queue observe an
    /// empty value for the key, which is what a subsequent `get_state`
    /// resolves to as well (`None`). A no-op when the key is absent.
    pub fn remove_state(&self, key: String) {
        self.remove_state_internal(key, true);
    }

    /// Records a `sandbox.*` key written on behalf of an untrusted route so
    /// [`Self::purge_sandbox_state`] clears it when leaving the route.
    pub fn record_sandbox_key(&self, key: String) {
        if !key.is_empty() {
            self.sandbox_keys.lock_recover().insert(key);
        }
    }

    pub(crate) fn is_active_sandbox_key(&self, key: &str) -> bool {
        self.sandbox_keys.lock_recover().contains(key)
    }

    /// Returns the `sandbox.*` keys currently recorded on this store.
    pub fn get_sandbox_keys(&self) -> Vec<String> {
        self.sandbox_keys.lock_recover().iter().cloned().collect()
    }

    /// Clears all `sandbox.*` keys recorded on this store by setting them to `""`,
    /// and drops any entities written into this store's untrusted-route arena.
    pub fn purge_sandbox_state(&self) {
        self.clear_untrusted_arena();
        let keys: Vec<String> = self.sandbox_keys.lock_recover().drain().collect();
        for key in keys {
            self.set_state(key, String::new());
        }
    }

    /// Removes every route-scoped key before a route's layout is installed, so
    /// the route's state is exactly its layout's `initial_state` plus the state
    /// that arrives with it: a key from an earlier route or an earlier visit
    /// never survives. Client-owned keys and on-device synced `sys.experiments.*`
    /// flags stay (see [`is_client_owned_state_key`]), and any device-synced
    /// experiment flag that was temporarily overridden by the previous route's
    /// server `state_delta` is restored.
    /// Returns the removed keys, so a host mirroring values can clear them.
    pub fn reset_route_state(&self) -> Vec<String> {
        self.location_epoch.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.forget_evaluated_module();
        self.clear_untrusted_arena();
        self.entity_bindings.lock_recover().clear();
        self.projected_entity_fields.lock_recover().clear();
        self.derived_bindings.lock_recover().clear();
        self.written_derived_keys.lock_recover().clear();
        self.dirty_derived_keys.lock_recover().clear();
        let device_exps = self.device_experiments.read_recover().clone();
        let mut keys: Vec<String> = {
            let values = self.values.read_recover();
            let evaluated = self.evaluated_values.read_recover();
            values
                .keys()
                .chain(evaluated.keys())
                .filter(|k| !is_client_owned_state_key(k) && !device_exps.contains_key(*k))
                .cloned()
                .collect()
        };
        keys.sort();
        keys.dedup();
        let overridden_exps: Vec<(String, String)> = {
            let values = self.values.read_recover();
            let evaluated = self.evaluated_values.read_recover();
            device_exps
                .into_iter()
                .filter(|(k, v)| {
                    values.get(k) != Some(v)
                        || evaluated
                            .get(k)
                            .is_some_and(|ev| **ev != ast_evaluator::decode_state_value(v.clone()))
                })
                .collect()
        };
        if keys.is_empty() && overridden_exps.is_empty() {
            return keys;
        }
        let was_batching = self.batching.load(std::sync::atomic::Ordering::SeqCst);
        if !was_batching {
            self.begin_batch();
        }
        for key in &keys {
            self.remove_state_internal(key.clone(), false);
        }
        for (exp_key, exp_val) in overridden_exps {
            self.values.write_recover().remove(&exp_key);
            self.evaluated_values.write_recover().remove(&exp_key);
            self.set_state(exp_key, exp_val);
        }
        if !was_batching {
            self.commit_batch();
        }
        // The route's bindings go with its state: stop watching paths into the
        // keys it held (their removal was published above), so watches do not
        // accumulate across navigations up to `MAX_WATCHED_STATE_PATHS`.
        self.unwatch_paths_under(&keys);
        keys
    }

    /// Drops every watched path that starts with one of `keys` (the key
    /// itself or `key.`).
    pub(crate) fn unwatch_paths_under(&self, keys: &[String]) {
        let mut watched = self.watched_paths.write_recover();
        if watched.is_empty() {
            return;
        }
        let mut removed = 0usize;
        for key in keys {
            let root = ast_evaluator::first_path_segment(key);
            let Some(entries) = watched.get_mut(root) else { continue };
            let before = entries.len();
            entries.retain(|path, _| {
                !(path.starts_with(key.as_str())
                    && (path.len() == key.len() || path.as_bytes()[key.len()] == b'.'))
            });
            removed += before - entries.len();
            if entries.is_empty() {
                watched.remove(root);
            }
        }
        if removed > 0 {
            // Counted under the `watched_paths` write lock, like every update.
            let count = self.watched_path_count.load(std::sync::atomic::Ordering::Relaxed);
            self.watched_path_count
                .store(count.saturating_sub(removed), std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// Evaluates `key` against the route-trust write gate (`source` + `is_trusted`),
    /// writes `value` under the effective key if allowed, records the key in
    /// `sandbox_keys` when `!is_trusted`, and returns the effective key (`None` if
    /// rejected).
    pub fn write_gated_state(
        &self,
        key: String,
        value: String,
        source: StateWriteSource,
        is_trusted: bool,
    ) -> Option<String> {
        let Some(effective) = gated_state_key_str(&key, is_trusted, source) else {
            aether_warn!("StateWriteGate rejected key '{}' from {:?}", key, source);
            return None;
        };
        self.set_state(effective.clone(), value);
        if !is_trusted && effective.starts_with(aether_common::constants::SECURITY_SANDBOX_PREFIX) {
            self.record_sandbox_key(effective.clone());
        }
        Some(effective)
    }

    /// [`Self::write_gated_state`] for a value whose type is known, instead of
    /// read from its spelling: with `as_json`, `value` is JSON text and is
    /// stored as the value it encodes (a top-level JSON string as that string,
    /// unquoted), falling back to the text itself when it is not JSON; without,
    /// `value` is stored as a string even when it spells a number, a boolean or
    /// JSON (`await res.text()` of a raw `fetch`).
    pub fn write_gated_typed_state(
        &self,
        key: String,
        value: String,
        as_json: bool,
        source: StateWriteSource,
        is_trusted: bool,
    ) -> Option<String> {
        let Some(effective) = gated_state_key_str(&key, is_trusted, source) else {
            aether_warn!("StateWriteGate rejected key '{}' from {:?}", key, source);
            return None;
        };
        let typed = match as_json.then(|| serde_json::from_str::<serde_json::Value>(&value)) {
            Some(Ok(json)) => ast_evaluator::EvaluatedValue::from_json(&json),
            _ => ast_evaluator::EvaluatedValue::String(value),
        };
        self.set_evaluated_state(effective.clone(), typed);
        if !is_trusted && effective.starts_with(aether_common::constants::SECURITY_SANDBOX_PREFIX) {
            self.record_sandbox_key(effective.clone());
        }
        Some(effective)
    }

    /// Applies a batch of `(key, value)` pairs through [`Self::write_gated_state`]
    /// in a single transaction and returns the number of accepted writes.
    pub fn apply_gated_state_changes(
        &self,
        changes: Vec<StateChange>,
        source: StateWriteSource,
        is_trusted: bool,
    ) -> u32 {
        if changes.is_empty() {
            return 0;
        }
        let was_batching = self.batching.load(std::sync::atomic::Ordering::SeqCst);
        if !was_batching {
            self.begin_batch();
        }
        let mut applied = 0u32;
        for change in changes {
            if self.write_gated_state(change.key, change.value, source, is_trusted).is_some() {
                applied = applied.saturating_add(1);
            }
        }
        if !was_batching {
            self.commit_batch();
        }
        applied
    }

    /// Appends `chunk` onto `key` through the route-trust write gate, recording `sandbox_keys` when
    /// `!is_trusted`, and returns the effective key (`None` if rejected or `chunk` is empty).
    pub fn write_gated_append_state(
        &self,
        key: String,
        chunk: String,
        source: StateWriteSource,
        is_trusted: bool,
    ) -> Option<String> {
        if chunk.is_empty() {
            return None;
        }
        let Some(effective) = gated_state_key_str(&key, is_trusted, source) else {
            aether_warn!("StateWriteGate rejected append key '{}' from {:?}", key, source);
            return None;
        };
        if !self.append_state_string_changed(effective.clone(), chunk) {
            return None;
        }
        if !is_trusted && effective.starts_with(aether_common::constants::SECURITY_SANDBOX_PREFIX) {
            self.record_sandbox_key(effective.clone());
        }
        Some(effective)
    }

    /// Decodes a `/_aether/api/v1/subscribe` SSE JSON push payload and applies
    /// its state updates (through the `ServerResponse` route-trust gate) and
    /// any `tree_patches_proto` (with optional `route_styles_proto`) in a
    /// single batch. Returns the number of applied state writes and tree patches.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn apply_push_message_json(
        &self,
        body: String,
        is_trusted: bool,
    ) -> Result<u32, AetherError> {
        self.apply_push_messages_json(vec![body], is_trusted)
    }

    /// Decodes a batch of `/_aether/api/v1/subscribe` SSE JSON push payloads in FIFO order,
    /// coalescing consecutive `replace` / `append_text` operations for the same key (flushing
    /// buffered state writes before any `tree_patches_proto`), and applies them through the
    /// `ServerResponse` route-trust gate inside a single batch transaction.
    ///
    /// When `bodies` has a single malformed frame, returns `Err(AetherError::ParseError)`. When a
    /// multi-frame batch contains an occasional malformed frame, logs and skips it so valid frames
    /// in the same batch still apply (returning `Err` only if every frame failed to parse).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn apply_push_messages_json(
        &self,
        bodies: Vec<String>,
        is_trusted: bool,
    ) -> Result<u32, AetherError> {
        if bodies.is_empty() {
            return Ok(0);
        }
        let single_frame = bodies.len() == 1;
        let mut parsed_frames = Vec::with_capacity(bodies.len());
        let mut first_err: Option<String> = None;
        for body in bodies {
            match entity_arena::push_message_state_ops(&body) {
                Ok(ops) => {
                    let tree_patches_res = entity_arena::decode_tree_patches_from_json_str(&body);
                    if ops.is_empty() {
                        if let Err(details) = tree_patches_res {
                            if single_frame {
                                return Err(AetherError::ParseError { details });
                            }
                            aether_warn!("Skipping malformed push frame tree patches: {}", details);
                            if first_err.is_none() {
                                first_err = Some(details);
                            }
                            continue;
                        }
                    }
                    parsed_frames.push((ops, tree_patches_res));
                }
                Err(details) => {
                    if single_frame {
                        return Err(AetherError::ParseError { details });
                    }
                    aether_warn!("Skipping malformed push frame: {}", details);
                    if first_err.is_none() {
                        first_err = Some(details);
                    }
                }
            }
        }
        if parsed_frames.is_empty() {
            if let Some(details) = first_err {
                return Err(AetherError::ParseError { details });
            }
            return Ok(0);
        }
        let has_work =
            parsed_frames.iter().any(|(ops, tp)| !ops.is_empty() || matches!(tp, Ok(Some(_))));
        if !has_work {
            return Ok(0);
        }
        let was_batching = self.batching.load(std::sync::atomic::Ordering::SeqCst);
        if !was_batching {
            self.begin_batch();
        }
        let mut applied = 0u32;
        let mut pending_ops: Vec<entity_arena::PushStateOp> = Vec::new();
        let flush_ops = |pending: &mut Vec<entity_arena::PushStateOp>, applied: &mut u32| {
            if pending.is_empty() {
                return;
            }
            for op in entity_arena::coalesce_push_state_ops(std::mem::take(pending)) {
                let accepted = match op {
                    entity_arena::PushStateOp::Replace(key, value) => self
                        .write_gated_state(key, value, StateWriteSource::ServerResponse, is_trusted)
                        .is_some(),
                    entity_arena::PushStateOp::ReplaceText(key, value) => {
                        !value.starts_with(EVAL_VERSION_TOKEN_PREFIX)
                            && self
                                .write_gated_typed_state(
                                    key,
                                    value,
                                    false,
                                    StateWriteSource::ServerResponse,
                                    is_trusted,
                                )
                                .is_some()
                    }
                    entity_arena::PushStateOp::AppendText(key, chunk) => self
                        .write_gated_append_state(
                            key,
                            chunk,
                            StateWriteSource::ServerResponse,
                            is_trusted,
                        )
                        .is_some(),
                };
                if accepted {
                    *applied = applied.saturating_add(1);
                }
            }
        };
        for (ops, tree_patches_res) in parsed_frames {
            pending_ops.extend(ops);
            match tree_patches_res {
                Ok(Some((patches, route_styles))) => {
                    flush_ops(&mut pending_ops, &mut applied);
                    let patch_count = patches.patches().len() as u32;
                    self.enqueue_tree_patches(patches, route_styles.as_ref().map(|r| r.as_view()));
                    applied = applied.saturating_add(patch_count);
                }
                Ok(None) => {}
                Err(err) => {
                    aether_warn!("Failed to decode tree_patches_proto in push message: {}", err);
                }
            }
        }
        flush_ops(&mut pending_ops, &mut applied);
        if !was_batching {
            self.commit_batch();
        }
        Ok(applied)
    }

    /// Decodes a 2xx HTTP+JSON server-action response body and applies all
    /// resulting state writes to this store through the route-trust gate in a
    /// single batch (`conformance/STATE_SEMANTICS.md` §20): a state envelope
    /// (`state_delta` / `stateDelta`) always applies as a server-authored
    /// patch; `target_key` / `target_binding`, when set, receive the
    /// envelope's `result` (else the whole body); with neither set, a body
    /// that is not an envelope is merged as state. `body_text` in the outcome
    /// is the raw body.
    ///
    /// A protobuf or gRPC `Content-Type` is refused: binary responses are
    /// gRPC's (`apply_grpc_action_response`), and only for endpoints configured
    /// as `"grpc"` under `endpoints` in `aether_app_config.json`. The body must
    /// be valid UTF-8, so both mobile clients surface a decode error rather
    /// than storing binary garbage.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn apply_server_action_response(
        &self,
        content_type: Option<String>,
        body: Vec<u8>,
        target_key: Option<String>,
        target_binding: Option<String>,
        is_trusted: bool,
    ) -> Result<ServerActionResponseOutcome, AetherError> {
        let ct = content_type.as_deref();
        if entity_arena::is_protobuf_content_type(ct) || entity_arena::is_grpc_content_type(ct) {
            return Err(AetherError::ParseError {
                details: format!(
                    "server action answered `{}`; HTTP endpoints answer JSON, and binary \
                     responses come only from endpoints configured as \"grpc\" under \
                     `endpoints` in aether_app_config.json",
                    ct.unwrap_or_default()
                ),
            });
        }
        if std::str::from_utf8(&body).is_err() {
            return Err(AetherError::ParseError {
                details: "server action response body is not valid UTF-8".to_string(),
            });
        }
        let body_text = String::from_utf8_lossy(&body).into_owned();
        let tk = target_key.unwrap_or_default();
        let tb = target_binding.unwrap_or_default();
        let has_targets = !tk.is_empty() || !tb.is_empty();

        let was_batching = self.batching.load(std::sync::atomic::Ordering::SeqCst);
        if !was_batching {
            self.begin_batch();
        }

        let mut applied_keys = 0u32;
        let mut effective_target_binding: Option<String> = None;
        // A state envelope applies its own patch even when the action binds
        // its value, as gRPC's `ActionResponse.state_delta` does, and the
        // target then receives the envelope's `result`. Any other body is the
        // target's value as a whole, or, with no target, merged as state.
        let envelope_value =
            if has_targets { entity_arena::json_response_envelope_value(&body_text) } else { None };
        if (!has_targets || envelope_value.is_some()) && !body.is_empty() {
            match self.apply_json_response_internal(
                &body_text,
                StateWriteSource::ServerResponse,
                is_trusted,
            ) {
                Ok(count) => {
                    applied_keys = applied_keys.saturating_add(count);
                }
                Err(err) => {
                    aether_warn!("Server action response did not decode to state updates: {}", err);
                }
            }
        }
        let target_value = envelope_value.as_deref().unwrap_or(&body_text);
        if !tk.is_empty() {
            if self
                .write_gated_state(
                    tk,
                    target_value.to_string(),
                    StateWriteSource::ServerAction,
                    is_trusted,
                )
                .is_some()
            {
                applied_keys = applied_keys.saturating_add(1);
            }
        }
        if !tb.is_empty() {
            if let Some(effective) = self.write_gated_state(
                tb,
                target_value.to_string(),
                StateWriteSource::ServerAction,
                is_trusted,
            ) {
                effective_target_binding = Some(effective);
                applied_keys = applied_keys.saturating_add(1);
            }
        }

        if !was_batching {
            self.commit_batch();
        }

        Ok(ServerActionResponseOutcome { applied_keys, body_text, effective_target_binding })
    }

    /// Decodes and applies a gRPC server-action response: the body of an
    /// `AetherActionService.SubmitAction` call (or a configured method with the
    /// same `FormData` -> `ActionResponse` shape), in gRPC length-prefixed
    /// frames.
    ///
    /// The status is `grpc_status` / `grpc_message` when the client read them
    /// from HTTP headers or HTTP/2 trailers, else the gRPC-Web trailer frame in
    /// the body; a response with neither is `UNKNOWN`. A non-OK status applies
    /// nothing and is returned for the client's error path. An OK status with
    /// no message is `INTERNAL`, as a unary call must answer one.
    ///
    /// Errors (a `ParseError`) only for a body that is not gRPC at all: a
    /// non-gRPC `Content-Type`, a malformed or compressed frame, or a message
    /// that is not an `ActionResponse`.
    #[cfg(not(target_arch = "wasm32"))]
    #[allow(clippy::too_many_arguments)]
    pub fn apply_grpc_action_response(
        &self,
        content_type: Option<String>,
        body: Vec<u8>,
        grpc_status: Option<String>,
        grpc_message: Option<String>,
        target_key: Option<String>,
        target_binding: Option<String>,
        is_trusted: bool,
    ) -> Result<ActionResponseOutcome, AetherError> {
        if !entity_arena::is_grpc_content_type(content_type.as_deref()) {
            return Err(AetherError::ParseError {
                details: format!(
                    "gRPC server action answered `{}`, not `application/grpc`",
                    content_type.unwrap_or_default()
                ),
            });
        }
        let decoded = entity_arena::decode_grpc_response_body(&body)
            .map_err(|details| AetherError::ParseError { details })?;
        let header_status = match grpc_status.as_deref().map(str::trim) {
            Some(raw) if !raw.is_empty() => Some(raw.parse::<i32>().map_err(|_| {
                AetherError::ParseError { details: format!("invalid grpc-status `{raw}`") }
            })?),
            _ => None,
        };
        let (status, message) = match header_status {
            Some(code) => (
                code,
                grpc_message
                    .as_deref()
                    .map(entity_arena::percent_decode_grpc_message)
                    .unwrap_or_default(),
            ),
            None => match decoded.status {
                Some(code) => (code, decoded.status_message.clone()),
                None => (
                    entity_arena::GRPC_STATUS_UNKNOWN,
                    "gRPC response carried no grpc-status".to_string(),
                ),
            },
        };
        let failed = |grpc_status: i32, grpc_message: String| ActionResponseOutcome {
            grpc_status,
            grpc_message,
            applied_keys: 0,
            result_text: String::new(),
            effective_target_binding: None,
        };
        if status != entity_arena::GRPC_STATUS_OK {
            let message = if message.is_empty() { format!("gRPC error {status}") } else { message };
            return Ok(failed(status, message));
        }
        let Some(response) = decoded.message else {
            return Ok(failed(
                entity_arena::GRPC_STATUS_INTERNAL,
                "gRPC response carried no ActionResponse message".to_string(),
            ));
        };
        self.apply_action_response(response, target_key, target_binding, is_trusted)
    }

    /// Applies one serialized `ActionResponse` (unframed, from a successful
    /// call; a host-provided gRPC channel hands over exactly this) in a single
    /// batch through the route-trust gate. The gRPC counterpart of a JSON
    /// response body (`conformance/STATE_SEMANTICS.md`):
    ///
    /// * `state_delta` and `entities` are applied as server-authored patches.
    /// * `result` is written to `target_key` / `target_binding` (the gRPC form of a JSON body that
    ///   has a target), stringified the way the store holds values.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn apply_action_response(
        &self,
        message: Vec<u8>,
        target_key: Option<String>,
        target_binding: Option<String>,
        is_trusted: bool,
    ) -> Result<ActionResponseOutcome, AetherError> {
        let response = layout_proto::ActionResponse::parse(&message).map_err(|e| {
            AetherError::ParseError { details: format!("invalid ActionResponse: {e:?}") }
        })?;
        let was_batching = self.batching.load(std::sync::atomic::Ordering::SeqCst);
        if !was_batching {
            self.begin_batch();
        }
        let mut applied_keys = 0u32;
        for delta in [
            response.has_state_delta().then(|| response.state_delta()),
            response.has_entities().then(|| response.entities()),
        ]
        .into_iter()
        .flatten()
        {
            let delta_arc = std::sync::Arc::new(delta.to_owned());
            applied_keys = applied_keys.saturating_add(self.apply_state_delta_arc_internal(
                &delta_arc,
                Some(StateWriteSource::ServerResponse),
                is_trusted,
            ));
        }
        let mut result_text = String::new();
        let mut effective_target_binding = None;
        if response.has_result() {
            result_text = entity_arena::literal_value_to_string(&response.result());
            for (key, is_binding) in [
                (target_key.unwrap_or_default(), false),
                (target_binding.unwrap_or_default(), true),
            ] {
                if key.is_empty() {
                    continue;
                }
                if let Some(effective) = self.write_gated_state(
                    key,
                    result_text.clone(),
                    StateWriteSource::ServerAction,
                    is_trusted,
                ) {
                    applied_keys = applied_keys.saturating_add(1);
                    if is_binding {
                        effective_target_binding = Some(effective);
                    }
                }
            }
        }
        if response.has_tree_patches() && !response.tree_patches().patches().is_empty() {
            let patch_count = response.tree_patches().patches().len() as u32;
            self.enqueue_tree_patches(
                response.tree_patches().to_owned(),
                response.has_route_styles().then(|| response.route_styles()),
            );
            applied_keys = applied_keys.saturating_add(patch_count);
        }
        if !was_batching {
            self.commit_batch();
        }
        Ok(ActionResponseOutcome {
            grpc_status: entity_arena::GRPC_STATUS_OK,
            grpc_message: String::new(),
            applied_keys,
            result_text,
            effective_target_binding,
        })
    }

    /// Decodes a 2xx `FETCH_RESOURCE` HTTP response body and applies it, then
    /// marks `resource.<id>.status` loaded and clears `resource.<id>.error`.
    ///
    /// Keys the layout's `ResourceSpec` names (`resource_id`, `append_key`,
    /// `cursor_key`) are written as layout-authored keys (`LayoutCommand` gate).
    /// Every other key the response carries is server-authored and goes through
    /// the `ServerResponse` gate, so a resource fetched on an untrusted route can
    /// write only inside `sandbox.`.
    ///
    /// * Protobuf (`LayoutResponse.state_delta` or a bare `StateDelta`): a value op on
    ///   `append_key`, or on `resource_id` when `append_key` is set, appends its list to
    ///   `append_key`; a value op on `cursor_key` sets the cursor; a value op on `resource_id`
    ///   without `append_key` replaces it (appends for `PATCH_OP_ADD`). Every other op applies as
    ///   an ordinary state patch. `resource.<id>.data` is the value of the `resource_id` / append
    ///   op.
    /// * JSON: mirrors the web runtime's `applyResourceData`. With `append_key` the page is the
    ///   body when it is an array, else the first truthy of `body[append_key]`, `body.items`,
    ///   `body.data`, `body.results`, and the bare `resource_id` is not written. Without
    ///   `append_key` the body is written under `resource_id`. The cursor is the first truthy of
    ///   `body.nextCursor`, `body.cursor`, else `body[cursor_key]`, and is written only when
    ///   present. `resource.<id>.data` is the body text.
    ///
    /// Returns whether the response may be replayed from the client's resource
    /// cache. Clients cache the raw `(content_type, body)` they received and
    /// replay a hit through this same function, so a cached protobuf response
    /// is never re-encoded as JSON. `false` for append (paginated) resources,
    /// whose replay would duplicate a page, and for protobuf responses that
    /// carry no `resource_id` value.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn apply_resource_response(
        &self,
        resource_id: String,
        content_type: Option<String>,
        body: Vec<u8>,
        is_trusted: bool,
    ) -> Result<bool, AetherError> {
        let is_proto = entity_arena::is_protobuf_content_type(content_type.as_deref());
        if !is_proto && std::str::from_utf8(&body).is_err() {
            return Err(AetherError::ParseError {
                details: "resource response body is not valid UTF-8".to_string(),
            });
        }
        let (delta, tree_patches) = if is_proto {
            let parsed_layout = ProtoLayoutResponse::parse(&body).ok();
            let delta_opt = parsed_layout
                .as_ref()
                .filter(|r| r.has_state_delta() && !r.state_delta().operations().is_empty())
                .map(|r| r.state_delta().to_owned())
                .or_else(|| {
                    ProtoStateDelta::parse(&body).ok().filter(|d| !d.operations().is_empty())
                });
            let patches_opt = parsed_layout
                .as_ref()
                .filter(|r| r.has_tree_patches() && !r.tree_patches().patches().is_empty())
                .map(|r| {
                    (
                        r.tree_patches().to_owned(),
                        r.has_route_styles().then(|| r.route_styles().to_owned()),
                    )
                });
            if delta_opt.is_none() && patches_opt.is_none() {
                return Err(AetherError::ParseError {
                    details: "protobuf resource response contains no StateDelta".to_string(),
                });
            }
            (delta_opt, patches_opt)
        } else {
            let json_patches =
                entity_arena::decode_tree_patches_from_json_str(&String::from_utf8_lossy(&body))
                    .ok()
                    .flatten();
            (None, json_patches)
        };

        let spec = self.get_resource_spec(&resource_id);
        let append_key = spec.as_ref().map(|s| s.append_key.as_str()).unwrap_or("");
        let cursor_key = spec.as_ref().map(|s| s.cursor_key.as_str()).unwrap_or("");
        let entity_type = spec.as_ref().map(|s| s.entity_type.as_str()).unwrap_or("");
        let loading_key = spec.as_ref().map(|s| s.loading_key.as_str()).unwrap_or("");
        let error_key = spec.as_ref().map(|s| s.error_key.as_str()).unwrap_or("");

        let was_batching = self.batching.load(std::sync::atomic::Ordering::SeqCst);
        if !was_batching {
            self.begin_batch();
        }

        let mut cacheable = if let Some(delta) = delta {
            self.apply_resource_delta(&delta, &resource_id, append_key, cursor_key, is_trusted)
        } else if is_proto && tree_patches.is_some() {
            false
        } else {
            self.apply_resource_json(
                &body,
                &resource_id,
                append_key,
                cursor_key,
                entity_type,
                is_trusted,
            )
        };

        if let Some((patches, route_styles)) = tree_patches {
            self.enqueue_tree_patches(patches, route_styles.as_ref().map(|r| r.as_view()));
            cacheable = false;
        }

        self.set_state(format!("resource.{resource_id}.error"), String::new());
        self.set_state(format!("resource.{resource_id}.status"), "loaded".to_string());
        if !loading_key.is_empty() {
            let _ = self.write_gated_evaluated_state(
                loading_key.to_string(),
                ast_evaluator::EvaluatedValue::Boolean(false),
                false,
                StateWriteSource::LayoutCommand,
                is_trusted,
            );
        }
        if !error_key.is_empty() {
            let _ = self.write_gated_state(
                error_key.to_string(),
                String::new(),
                StateWriteSource::LayoutCommand,
                is_trusted,
            );
        }
        self.refresh_entity_bindings();
        self.refresh_derived_bindings();

        if !was_batching {
            self.commit_batch();
        }

        Ok(cacheable)
    }

    /// Applies a serialized `StateDelta` to this store with the same
    /// semantics as the ingest path in `upb_parser::apply_serialized_layout`:
    /// each operation's `state_path` (or `path`) is the key, the literal or raw
    /// JSON value is the value, `PATCH_OP_ADD` appends to list state, and remove
    /// operations delete the key. All writes land in one batch so listeners see
    /// a single burst of changes. Returns the number of operations applied.
    pub fn apply_state_delta(&self, bytes: Vec<u8>) -> u32 {
        let Ok(delta) = ProtoStateDelta::parse(&bytes) else {
            return 0;
        };
        let delta_arc = std::sync::Arc::new(delta);
        self.apply_state_delta_arc_internal(&delta_arc, None, true)
    }

    /// Evaluates and applies a serialized `PatchEntitiesParams` batch
    /// (`COMMAND_TYPE_PATCH_ENTITIES`).
    ///
    /// Security & Atomicity:
    /// * Refused (`0`) when `!is_trusted`: an untrusted route does not write entities.
    /// * Bounded to `MAX_ACTION_BATCH_TRUSTED` (64) patches per command.
    /// * Every `entity_id` / `entity_id_expr` and `field.value_expr` is evaluated against a
    ///   pre-mutation detached snapshot (`self.fork_detached()`) before any arena write occurs.
    /// * If any patch fails validation or expression evaluation, the entire command aborts with
    ///   zero mutations and returns `0`.
    pub fn apply_entity_patches(&self, params_bytes: Vec<u8>, is_trusted: bool) -> u32 {
        if !is_trusted {
            aether_warn!("Dropped PatchEntities command on untrusted route");
            return 0;
        }
        let Ok(params) = layout_rust_proto::PatchEntitiesParams::parse(&params_bytes) else {
            aether_warn!("PatchEntities: failed to parse PatchEntitiesParams");
            return 0;
        };
        let patches = params.patches();
        if patches.is_empty() {
            return 0;
        }
        if patches.len() > crate::constants::SECURITY_MAX_PLUGIN_CALLS_PER_BATCH {
            aether_warn!(
                "PatchEntities: batch size {} exceeds MAX_ACTION_BATCH_TRUSTED ({})",
                patches.len(),
                crate::constants::SECURITY_MAX_PLUGIN_CALLS_PER_BATCH
            );
            return 0;
        }

        enum ResolvedOp {
            Merge {
                entity_type: String,
                id: String,
                key: String,
                fields: HashMap<String, ast_evaluator::EvaluatedValue>,
                remove_fields: Vec<String>,
                rollback_id: String,
            },
            Delete {
                key: String,
                rollback_id: String,
            },
        }

        let eval_store = std::sync::Arc::new(self.fork_detached());
        let mut evaluator = ast_evaluator::AstEvaluator::new(eval_store);
        let mut resolved_ops = Vec::with_capacity(patches.len());

        for patch in patches {
            let Ok(entity_type_str) = patch.entity_type().to_str() else {
                return 0;
            };
            if entity_type_str.is_empty() || entity_type_str.contains(':') {
                aether_warn!("PatchEntities: invalid entity_type '{}'", entity_type_str);
                return 0;
            }
            let id_str = if patch.has_entity_id_expr() {
                match evaluator.evaluate_view(patch.entity_id_expr()) {
                    Ok(v) => v.to_state_string(),
                    Err(_) => return 0,
                }
            } else {
                patch.entity_id().to_str().unwrap_or_default().to_string()
            };
            let Ok(key) = entity_arena::EntityArena::typed_key(entity_type_str, &id_str) else {
                aether_warn!("PatchEntities: invalid entity key '{}:{}'", entity_type_str, id_str);
                return 0;
            };
            let rollback_id = patch.rollback_id().to_str().unwrap_or_default().to_string();

            match patch.kind() {
                layout_rust_proto::entity_patch::Kind::Merge => {
                    let mut remove_set = std::collections::HashSet::new();
                    let mut remove_fields = Vec::new();
                    for rf in patch.remove_fields() {
                        let Ok(rf_str) = rf.to_str() else {
                            return 0;
                        };
                        if rf_str.is_empty() {
                            return 0;
                        }
                        if remove_set.insert(rf_str.to_string()) {
                            remove_fields.push(rf_str.to_string());
                        }
                    }
                    let mut fields = HashMap::with_capacity(patch.fields().len());
                    for field in patch.fields() {
                        let Ok(fname) = field.name().to_str() else {
                            return 0;
                        };
                        if fname.is_empty() || !field.has_value_expr() || remove_set.contains(fname)
                        {
                            return 0;
                        }
                        let Ok(val) = evaluator.evaluate_view(field.value_expr()) else {
                            return 0;
                        };
                        fields.insert(fname.to_string(), val);
                    }
                    resolved_ops.push(ResolvedOp::Merge {
                        entity_type: entity_type_str.to_string(),
                        id: id_str,
                        key,
                        fields,
                        remove_fields,
                        rollback_id,
                    });
                }
                layout_rust_proto::entity_patch::Kind::Delete => {
                    if !patch.fields().is_empty() || !patch.remove_fields().is_empty() {
                        return 0;
                    }
                    resolved_ops.push(ResolvedOp::Delete { key, rollback_id });
                }
                _ => return 0,
            }
        }

        let was_batching = self.batching.load(std::sync::atomic::Ordering::SeqCst);
        if !was_batching {
            self.begin_batch();
        }

        let mut dirty_sets = std::collections::HashSet::new();
        let mut applied_count = 0u32;
        {
            let mut arena = self.entity_arena().write_recover();

            // Capture pre-mutation snapshots per non-empty rollback_id (preserving original order).
            let mut rollback_groups: Vec<(String, Vec<entity_arena::RollbackEntry>)> = Vec::new();
            let mut seen_in_group: HashMap<String, std::collections::HashSet<String>> =
                HashMap::new();
            for op in &resolved_ops {
                let (key, r_id) = match op {
                    ResolvedOp::Merge { key, rollback_id, .. } => (key, rollback_id),
                    ResolvedOp::Delete { key, rollback_id } => (key, rollback_id),
                };
                if r_id.is_empty() {
                    continue;
                }
                let seen = seen_in_group.entry(r_id.clone()).or_default();
                if seen.insert(key.clone()) {
                    let prev = arena.get_entity(key).cloned();
                    let entry = entity_arena::RollbackEntry::EntityPrevious {
                        key: key.clone(),
                        previous: prev,
                    };
                    if let Some((_, entries)) =
                        rollback_groups.iter_mut().find(|(id, _)| id == r_id)
                    {
                        entries.push(entry);
                    } else {
                        rollback_groups.push((r_id.clone(), vec![entry]));
                    }
                }
            }
            for (r_id, entries) in rollback_groups {
                arena.push_rollback_entries(r_id, entries);
            }

            for op in resolved_ops {
                match op {
                    ResolvedOp::Merge { entity_type, id, key, fields, remove_fields, .. } => {
                        if arena.merge_entity_patch(&entity_type, &id, fields, &remove_fields) {
                            arena.extend_sets_containing(&key, &mut dirty_sets);
                        }
                        applied_count += 1;
                    }
                    ResolvedOp::Delete { key, .. } => {
                        arena.extend_sets_containing(&key, &mut dirty_sets);
                        if arena.delete_entity(&key).is_some() {
                            arena.extend_sets_containing(&key, &mut dirty_sets);
                        }
                        applied_count += 1;
                    }
                }
            }
        }

        for sid in dirty_sets {
            self.pending_list_deltas.lock_recover().remove(&sid);
            self.bump_structured_key(sid);
        }
        self.refresh_entity_bindings();
        self.refresh_derived_bindings();

        if !was_batching {
            self.commit_batch();
        }
        applied_count
    }

    /// Rolls back an optimistic entity mutation frame by `rollback_id` and refreshes all
    /// affected `EntitySet`s and `EntityBinding` projections in a single batch.
    pub fn rollback_entity_mutation(&self, rollback_id: String) -> bool {
        if rollback_id.is_empty() {
            return false;
        }
        let dirty_sets = {
            let mut arena = self.entity_arena().write_recover();
            arena.rollback_mutation_with_dirty_sets(&rollback_id)
        };
        let Some(dirty_sets) = dirty_sets else {
            return false;
        };
        let was_batching = self.batching.load(std::sync::atomic::Ordering::SeqCst);
        if !was_batching {
            self.begin_batch();
        }
        for sid in dirty_sets {
            self.pending_list_deltas.lock_recover().remove(&sid);
            self.bump_structured_key(sid);
        }
        self.refresh_entity_bindings();
        self.refresh_derived_bindings();
        if !was_batching {
            self.commit_batch();
        }
        true
    }

    /// Commits (discards) the optimistic entity rollback frame for `rollback_id`.
    pub fn commit_entity_mutation(&self, rollback_id: String) -> bool {
        if rollback_id.is_empty() {
            return false;
        }
        let mut arena = self.entity_arena().write_recover();
        arena.commit_mutation(&rollback_id)
    }

    /// Moves the pending optimistic entity frame `from` to `to` and keeps it until it is
    /// committed or rolled back (`RollbackStack::rename_frame`). The offline action queue gives
    /// each queued action a frame of its own this way (STATE_SEMANTICS.md §6a). Returns `false`
    /// when `from` has no frame or `to` already names one.
    pub fn rename_entity_mutation(&self, from: String, to: String) -> bool {
        if from.is_empty() || to.is_empty() {
            return false;
        }
        let mut arena = self.entity_arena().write_recover();
        arena.rollback_stack.rename_frame(&from, &to)
    }
}

/// Entity arena partitioning. Not part of the exported interface: clients never choose an
/// arena, the core derives it.
impl StateStore {
    /// Marks this store as not the host app's: an origin session's (its
    /// viewport carries a session's native asset scope) or an MCP App
    /// guest's. From then on its entities live in an arena of its own
    /// ([`StateStore::entity_arena`]). Never cleared: a store does not change
    /// owner.
    pub fn set_entity_arena_isolated(&self) {
        self.arena_isolated.store(true, std::sync::atomic::Ordering::Release);
    }

    /// Whether this store uses the host app's arena; see [`StateStore::entity_arena`].
    pub(crate) fn uses_host_entity_arena(&self) -> bool {
        self.is_route_trusted() && !self.arena_isolated.load(std::sync::atomic::Ordering::Acquire)
    }

    /// The entity arena this store reads and writes, partitioned by route trust
    /// and origin:
    ///
    /// * an untrusted route (`!is_route_trusted()`): a route-scoped arena only
    ///   this store holds (`untrusted_arena`), cleared on route reset / sandbox
    ///   purge, so an untrusted route never reads or overwrites the host's (or
    ///   an origin session's trusted) entities;
    /// * a trusted route in an origin session or MCP App guest
    ///   ([`StateStore::set_entity_arena_isolated`]): an arena only this store
    ///   has, so one origin never reads or overwrites another's entities, nor
    ///   the host's;
    /// * a trusted route of the host app: the host's arena
    ///   ([`entity_arena::GLOBAL_ENTITY_ARENA`]), shared by its screens.
    ///
    /// Every entity read or write made for a store goes through here.
    pub(crate) fn entity_arena(&self) -> &std::sync::RwLock<entity_arena::EntityArena> {
        if !self.is_route_trusted() {
            self.untrusted_arena.get_or_init(entity_arena::new_private_arena)
        } else if self.arena_isolated.load(std::sync::atomic::Ordering::Acquire) {
            self.isolated_arena.get_or_init(entity_arena::new_private_arena)
        } else {
            &entity_arena::GLOBAL_ENTITY_ARENA
        }
    }

    /// [`StateStore::entity_arena`] as an owned handle, for readers that
    /// outlive the borrow of the store (a repeater's lazily read items).
    pub(crate) fn entity_arena_handle(&self) -> entity_arena::ArenaHandle {
        self.entity_arena_handle_for_trust(self.is_route_trusted())
    }

    /// [`StateStore::entity_arena_handle`] clamped to `caller_trusted`: a
    /// background worker (such as a Boa script) that captured `is_trusted = false`
    /// never reads the host or isolated trusted arena even if the UI thread
    /// navigates the store to a trusted route before the script runs.
    pub(crate) fn entity_arena_handle_for_trust(
        &self,
        caller_trusted: bool,
    ) -> entity_arena::ArenaHandle {
        if !caller_trusted || !self.is_route_trusted() {
            entity_arena::ArenaHandle::Private(
                self.untrusted_arena.get_or_init(entity_arena::new_private_arena).clone(),
            )
        } else if self.arena_isolated.load(std::sync::atomic::Ordering::Acquire) {
            entity_arena::ArenaHandle::Private(
                self.isolated_arena.get_or_init(entity_arena::new_private_arena).clone(),
            )
        } else {
            entity_arena::ArenaHandle::Host
        }
    }

    /// Clears this store's untrusted-route arena if it has been allocated.
    pub(crate) fn clear_untrusted_arena(&self) {
        if let Some(arena) = self.untrusted_arena.get() {
            arena.write_recover().clear_all();
        }
    }

    /// Clears both this store's trusted arena (host or isolated) and its
    /// untrusted-route arena, returning the union of cleared set IDs. Used on
    /// account changes so signing out while an untrusted route is mounted still
    /// wipes the signed-out account's trusted entities.
    pub(crate) fn clear_all_entity_arenas(&self) -> Vec<String> {
        let mut cleared = if self.arena_isolated.load(std::sync::atomic::Ordering::Acquire) {
            self.isolated_arena.get().map(|a| a.write_recover().clear_all()).unwrap_or_default()
        } else {
            entity_arena::GLOBAL_ENTITY_ARENA.write_recover().clear_all()
        };
        if let Some(untrusted) = self.untrusted_arena.get() {
            for sid in untrusted.write_recover().clear_all() {
                if !cleared.contains(&sid) {
                    cleared.push(sid);
                }
            }
        }
        cleared
    }
}

#[cfg(test)]
mod resource_lifecycle_tests {
    use super::*;

    #[test]
    fn test_declarative_resource_mount_and_loading_error_keys() {
        let store = StateStore::new();
        {
            let mut specs = store.resource_specs.lock_recover();
            specs.insert(
                "inventory_items".to_string(),
                ResourceSpec {
                    id: "inventory_items".to_string(),
                    fetch_url: "/resources/inventory.json".to_string(),
                    loading_key: "inv_loading".to_string(),
                    error_key: "inv_error".to_string(),
                    tags: vec!["inventory".to_string()],
                    ..Default::default()
                },
            );
        }

        let mount_ids = store.registered_resource_ids_to_fetch_on_mount();
        assert_eq!(mount_ids, vec!["inventory_items".to_string()]);

        store.set_resource_loading("inventory_items".to_string(), true);
        assert_eq!(store.get_state("inv_loading".to_string()).as_deref(), Some("true"));
        assert_eq!(
            store.get_state("resource.inventory_items.status".to_string()).as_deref(),
            Some("loading")
        );

        store.set_resource_error("inventory_items".to_string(), "HTTP 500".to_string());
        assert_eq!(store.get_state("inv_loading".to_string()).as_deref(), Some("false"));
        assert_eq!(store.get_state("inv_error".to_string()).as_deref(), Some("HTTP 500"));
        assert_eq!(
            store.get_state("resource.inventory_items.status".to_string()).as_deref(),
            Some("error")
        );

        let body = br#"[{"id":"sku-1","name":"Keyboard"}]"#.to_vec();
        let cacheable = store
            .apply_resource_response(
                "inventory_items".to_string(),
                Some("application/json".to_string()),
                body,
                true,
            )
            .expect("json resource should decode");
        assert!(cacheable);
        assert_eq!(store.get_state("inv_loading".to_string()).as_deref(), Some("false"));
        assert_eq!(store.get_state("inv_error".to_string()).as_deref(), Some(""));
        assert_eq!(
            store.get_state("resource.inventory_items.status".to_string()).as_deref(),
            Some("loaded")
        );
    }

    /// An edit made to a shared entity on another screen (Lesson 16's optimistic
    /// save) survives this screen's mount: the set paints from the arena, and the
    /// cached response body is never replayed over it.
    #[test]
    fn test_hydrate_entity_set_from_arena_keeps_edits() {
        const SET_ID: &str = "hydrate_test_inventory_items";
        const ENTITY_TYPE: &str = "hydrate_test_product";
        let store = StateStore::new();
        store.register_resource_spec(ResourceSpec {
            id: SET_ID.to_string(),
            fetch_url: "/resources/initial_feed.json".to_string(),
            entity_type: ENTITY_TYPE.to_string(),
            loading_key: "hydrate_loading".to_string(),
            error_key: "hydrate_error".to_string(),
            stale_time_ms: 300_000,
            ..Default::default()
        });
        assert_eq!(store.resource_stale_time_ms(SET_ID.to_string()), 300_000);
        assert_eq!(store.resource_stale_time_ms("unknown".to_string()), 0);

        // Not in the arena yet: the caller must fetch.
        assert!(!store.hydrate_entity_set_from_arena(SET_ID.to_string()));

        store
            .apply_resource_response(
                SET_ID.to_string(),
                Some("application/json".to_string()),
                br#"[{"id":"item_1","price":"$79.99"}]"#.to_vec(),
                true,
            )
            .expect("json resource should decode");

        // Another screen edits the entity.
        let key = entity_arena::EntityArena::format_key(ENTITY_TYPE, "item_1");
        {
            let mut fields = HashMap::new();
            fields.insert("id".to_string(), ast_evaluator::EvaluatedValue::String("item_1".into()));
            fields.insert(
                "price".to_string(),
                ast_evaluator::EvaluatedValue::String("$89.99".into()),
            );
            entity_arena::GLOBAL_ENTITY_ARENA.write_recover().set_entity_typed(
                ENTITY_TYPE,
                "item_1",
                fields,
            );
        }

        store.set_state("hydrate_loading".to_string(), "true".to_string());
        store.set_state("hydrate_error".to_string(), "stale".to_string());
        assert!(store.hydrate_entity_set_from_arena(SET_ID.to_string()));
        let price = entity_arena::GLOBAL_ENTITY_ARENA
            .read_recover()
            .get_entity(&key)
            .map(|rec| rec.typed_field_map().get("price").map(|v| v.coerce_to_string()))
            .flatten();
        assert_eq!(price.as_deref(), Some("$89.99"));
        assert_eq!(store.get_state(format!("resource.{SET_ID}.status")).as_deref(), Some("loaded"));
        assert_eq!(store.get_state("hydrate_loading".to_string()).as_deref(), Some("false"));
        assert_eq!(store.get_state("hydrate_error".to_string()).as_deref(), Some(""));

        // A resource without `entity_type` is never painted from the arena.
        store.register_resource_spec(ResourceSpec {
            id: "hydrate_test_plain".to_string(),
            fetch_url: "/resources/plain.json".to_string(),
            ..Default::default()
        });
        assert!(!store.hydrate_entity_set_from_arena("hydrate_test_plain".to_string()));
    }

    #[test]
    fn test_resource_url_and_enabled_expr_read_unloaded_sqlite_storage() {
        let provider = std::sync::Arc::new(crate::tests::InMemoryStorageProvider::default());
        let cache = std::sync::Arc::new(crate::layout_cache::LayoutCache::new());
        cache.initialize_internal(provider, None, None, None).unwrap();
        cache
            .db_set_item(
                "account:alice".to_string(),
                "feed_enabled".to_string(),
                "true".to_string(),
                None,
            )
            .unwrap();
        cache
            .db_set_item(
                "account:alice".to_string(),
                "feed_filter".to_string(),
                "starred".to_string(),
                None,
            )
            .unwrap();

        let store = StateStore::new();
        store.set_route_trusted(true);
        let _ = store.apply_auth_snapshot_json(
            r#"{"status":"signed_in","account":{"id":"alice","email":"a@example.com"}}"#
                .to_string(),
            Some(cache),
        );

        let mut enabled_expr = expr_rust_proto::Expr::new();
        enabled_expr.ident_expr_mut().set_name("storage.feed_enabled");

        let mut url_prefix = expr_rust_proto::Expr::new();
        url_prefix.const_expr_mut().set_string_value("/api/feed?filter=");
        let mut ident_filter = expr_rust_proto::Expr::new();
        ident_filter.ident_expr_mut().set_name("storage.feed_filter");
        let mut url_expr = expr_rust_proto::Expr::new();
        let mut url_call = url_expr.call_expr_mut();
        url_call.set_function("_+_");
        url_call.args_mut().push(url_prefix);
        url_call.args_mut().push(ident_filter);

        store.register_resource_spec(ResourceSpec {
            id: "sqlite_feed".to_string(),
            enabled_expr: Some(enabled_expr),
            fetch_url_expr: Some(url_expr),
            ..Default::default()
        });

        assert_eq!(
            store.registered_resource_ids_to_fetch_on_mount(),
            vec!["sqlite_feed".to_string()]
        );
        assert_eq!(
            store.resolve_registered_resource_url("sqlite_feed".to_string()).as_deref(),
            Some("/api/feed?filter=starred")
        );

        // Changing a persisted dependency triggers refetch with the persisted URL resolved.
        store.set_state("storage.feed_filter".to_string(), "unread".to_string());
        assert_eq!(
            store.resources_to_refetch_for_changed_keys(vec!["storage.feed_filter".to_string()]),
            vec!["sqlite_feed".to_string()]
        );
        assert_eq!(
            store.resolve_registered_resource_url("sqlite_feed".to_string()).as_deref(),
            Some("/api/feed?filter=unread")
        );
    }

    /// A store that renders another origin's app (an origin session, an MCP App guest) keeps its
    /// entities in an arena of its own: it does not paint a set from the host's arena, expressions
    /// do not read the host's sets, and what it writes under the same ids never reaches the host
    /// or another such store.
    #[test]
    fn test_isolated_store_entities_stay_out_of_the_host_arena() {
        const SET_ID: &str = "partition_test_items";
        const ENTITY_TYPE: &str = "partition_test_product";
        let spec = || ResourceSpec {
            id: SET_ID.to_string(),
            fetch_url: "/resources/items.json".to_string(),
            entity_type: ENTITY_TYPE.to_string(),
            ..Default::default()
        };
        let load = |store: &StateStore, price: &str| {
            store
                .apply_resource_response(
                    SET_ID.to_string(),
                    Some("application/json".to_string()),
                    format!(r#"[{{"id":"item_1","price":"{price}"}}]"#).into_bytes(),
                    true,
                )
                .expect("json resource should decode");
        };
        let key = entity_arena::EntityArena::format_key(ENTITY_TYPE, "item_1");
        let price =
            |store: &StateStore| {
                store.entity_arena().read_recover().get_entity(&key).and_then(|rec| {
                    rec.typed_field_map().get("price").map(|v| v.coerce_to_string())
                })
            };
        let reads_set = |store: &std::sync::Arc<StateStore>| {
            ast_evaluator::AstEvaluator::new(std::sync::Arc::clone(store))
                .state_value(SET_ID)
                .is_some()
        };

        let host = std::sync::Arc::new(StateStore::new());
        host.register_resource_spec(spec());
        load(&host, "$1");
        assert!(host.uses_host_entity_arena());
        assert!(reads_set(&host));
        assert_eq!(price(&host).as_deref(), Some("$1"));

        // Another origin's store declares the same resource: nothing of the host's is there.
        let session = std::sync::Arc::new(StateStore::new());
        session.set_entity_arena_isolated();
        session.register_resource_spec(spec());
        assert!(!session.uses_host_entity_arena());
        assert!(!session.hydrate_entity_set_from_arena(SET_ID.to_string()));
        assert!(!reads_set(&session));
        assert_eq!(price(&session), None);

        // Its own entities, under the same ids, are its own.
        load(&session, "$2");
        assert!(reads_set(&session));
        assert!(session.hydrate_entity_set_from_arena(SET_ID.to_string()));
        assert_eq!(price(&session).as_deref(), Some("$2"));
        assert_eq!(price(&host).as_deref(), Some("$1"));
        // A speculative fork reads the arena its store reads.
        assert_eq!(price(&session.fork_detached()).as_deref(), Some("$2"));

        // A second such store sees neither.
        let other = std::sync::Arc::new(StateStore::new());
        other.set_entity_arena_isolated();
        other.register_resource_spec(spec());
        assert!(!other.hydrate_entity_set_from_arena(SET_ID.to_string()));
        assert!(!reads_set(&other));

        // The host's screens still share the host's arena.
        let host_screen = std::sync::Arc::new(StateStore::new());
        host_screen.register_resource_spec(spec());
        assert!(host_screen.hydrate_entity_set_from_arena(SET_ID.to_string()));
        assert_eq!(price(&host_screen).as_deref(), Some("$1"));

        // An untrusted route of the host app does not paint from it: it fetches.
        host_screen.set_route_trusted(false);
        assert!(!host_screen.hydrate_entity_set_from_arena(SET_ID.to_string()));
        host_screen.set_route_trusted(true);
        assert!(host_screen.hydrate_entity_set_from_arena(SET_ID.to_string()));
    }

    /// The two ways a store becomes another origin's: it is an MCP App guest's, or a layout is
    /// applied to it through a viewport that carries an origin session's native asset scope.
    #[test]
    fn test_guest_and_session_stores_are_isolated_when_they_are_set_up() {
        let parent = std::sync::Arc::new(StateStore::new());
        let guest = std::sync::Arc::new(StateStore::new());
        let embedding = crate::AetherHostState::new();
        embedding.mcp_app_init_guest_store(
            "embed".to_string(),
            parent.clone(),
            guest.clone(),
            String::new(),
            "light".to_string(),
            true,
            Vec::new(),
        );
        let host_arena: &std::sync::RwLock<entity_arena::EntityArena> =
            &entity_arena::GLOBAL_ENTITY_ARENA;
        assert!(!std::ptr::eq(guest.entity_arena(), host_arena));
        assert!(std::ptr::eq(parent.entity_arena(), host_arena));

        let mut screen = layout_rust_proto::UIScreen::new();
        screen.set_screen_id("partition_screen");
        let mut root = layout_rust_proto::UINode::new();
        root.set_id("partition_root");
        screen.set_root(root);
        let bytes = protobuf::Serialize::serialize(&screen).unwrap();

        let host_store = std::sync::Arc::new(StateStore::new());
        let host_viewport = crate::AetherHostState::new();
        crate::upb_parser::apply_serialized_layout(
            &bytes,
            &host_viewport,
            host_store.clone(),
            None,
        )
        .unwrap();
        assert!(std::ptr::eq(host_store.entity_arena(), host_arena));

        let session_store = std::sync::Arc::new(StateStore::new());
        let session_viewport = crate::AetherHostState::new();
        session_viewport.set_native_asset_scope(7);
        crate::upb_parser::apply_serialized_layout(
            &bytes,
            &session_viewport,
            session_store.clone(),
            None,
        )
        .unwrap();
        assert!(!std::ptr::eq(session_store.entity_arena(), host_arena));
        assert!(!std::ptr::eq(session_store.entity_arena(), guest.entity_arena()));
    }

    /// An untrusted route cannot read or overwrite the host app's (or an origin session's
    /// trusted) entity arena via expressions, repeaters, hydration, or `LayoutResponse.initial_entities`,
    /// and its untrusted-route arena is wiped on `reset_route_state` / `purge_sandbox_state`.
    #[test]
    fn test_untrusted_route_entities_are_isolated_from_trusted_arenas() {
        use protobuf::Serialize;

        const SET_ID: &str = "untrusted_iso_catalog";
        const ENTITY_TYPE: &str = "untrusted_iso_product";
        let key = entity_arena::EntityArena::format_key(ENTITY_TYPE, "sku_1");

        let make_layout_with_initial_entities = |price: &str, smuggle_state_ops: bool| -> Vec<u8> {
            let mut delta = layout_rust_proto::StateDelta::new();
            let mut ent_op = layout_rust_proto::StatePatchOperation::new();
            ent_op.set_op(layout_rust_proto::PatchOpType::PatchOpReplace);
            ent_op.set_entity_type(ENTITY_TYPE);
            ent_op.set_entity_id("sku_1");
            let mut price_val = layout_rust_proto::LiteralValue::new();
            price_val.set_string_value(price);
            ent_op.entity_properties_mut().insert("price", price_val);
            delta.operations_mut().push(ent_op);

            let mut set_op = layout_rust_proto::StatePatchOperation::new();
            set_op.set_op(layout_rust_proto::PatchOpType::PatchOpReplace);
            set_op.set_set_id(SET_ID);
            set_op.entity_ids_mut().push(key.as_str());
            delta.operations_mut().push(set_op);

            if smuggle_state_ops {
                // Attempt to smuggle restricted state writes inside initial_entities.
                let mut sys_op = layout_rust_proto::StatePatchOperation::new();
                sys_op.set_op(layout_rust_proto::PatchOpType::PatchOpReplace);
                sys_op.set_state_path("sys.theme");
                sys_op.value_mut().set_string_value("spoofed");
                delta.operations_mut().push(sys_op);

                let mut storage_op = layout_rust_proto::StatePatchOperation::new();
                storage_op.set_op(layout_rust_proto::PatchOpType::PatchOpReplace);
                storage_op.set_state_path("storage.token");
                storage_op.value_mut().set_string_value("stolen");
                delta.operations_mut().push(storage_op);
            }

            let mut screen = layout_rust_proto::UIScreen::new();
            screen.set_screen_id("untrusted_ent_screen");
            let mut root = layout_rust_proto::UINode::new();
            root.set_id("untrusted_ent_root");
            let mut repeater = layout_rust_proto::UINode::new();
            repeater.set_id("rep");
            repeater.set_type(layout_rust_proto::NodeType::Each);
            let mut rep_info = layout_rust_proto::RepeaterInfo::new();
            rep_info.set_items_state_key(SET_ID);
            rep_info.set_item_variable_name("item");
            repeater.set_repeater(rep_info);
            let mut tmpl = layout_rust_proto::UINode::new();
            tmpl.set_id("row");
            tmpl.set_type(layout_rust_proto::NodeType::Text);
            repeater.children_mut().push(tmpl);
            root.children_mut().push(repeater);
            screen.set_root(root);

            let mut resp = layout_rust_proto::LayoutResponse::new();
            resp.set_visual_tree(screen.serialize().unwrap());
            resp.set_initial_entities(delta.serialize().unwrap());
            resp.serialize().unwrap()
        };

        let price_in =
            |store: &StateStore| {
                store.entity_arena().read_recover().get_entity(&key).and_then(|rec| {
                    rec.typed_field_map().get("price").map(|v| v.coerce_to_string())
                })
            };

        // 1. Seed the host arena on a trusted store.
        let host = std::sync::Arc::new(StateStore::new());
        host.set_state("sys.theme".to_string(), "light".to_string());
        host.set_state("storage.token".to_string(), "host-secret".to_string());
        let host_vp = crate::AetherHostState::new();
        crate::upb_parser::apply_serialized_layout(
            &make_layout_with_initial_entities("$10", false),
            &host_vp,
            host.clone(),
            None,
        )
        .unwrap();
        assert_eq!(price_in(&host).as_deref(), Some("$10"));

        // 2. Switch to an untrusted route: host entities are invisible to expressions and repeaters.
        host.set_route_trusted(false);
        assert!(!host.uses_host_entity_arena());
        assert!(
            ast_evaluator::AstEvaluator::new(host.clone()).state_value(SET_ID).is_none(),
            "untrusted route expression must not read host entity sets"
        );
        assert_eq!(price_in(&host), None);
        assert_eq!(price_in(&host.fork_detached()), None);

        // Mount an untrusted layout with NO initial_entities that binds a repeater to the host set:
        // the repeater must see 0 items, not the host arena's set.
        let mut bare_screen = layout_rust_proto::UIScreen::new();
        bare_screen.set_screen_id("bare_rep_screen");
        let mut bare_root = layout_rust_proto::UINode::new();
        bare_root.set_id("bare_rep_root");
        let mut bare_rep = layout_rust_proto::UINode::new();
        bare_rep.set_id("bare_rep");
        bare_rep.set_type(layout_rust_proto::NodeType::Each);
        let mut bare_rep_info = layout_rust_proto::RepeaterInfo::new();
        bare_rep_info.set_items_state_key(SET_ID);
        bare_rep_info.set_item_variable_name("item");
        bare_rep.set_repeater(bare_rep_info);
        let mut bare_tmpl = layout_rust_proto::UINode::new();
        bare_tmpl.set_id("bare_row");
        bare_tmpl.set_type(layout_rust_proto::NodeType::Text);
        bare_rep.children_mut().push(bare_tmpl);
        bare_root.children_mut().push(bare_rep);
        bare_screen.set_root(bare_root);
        let untrusted_vp = crate::AetherHostState::new();
        crate::upb_parser::apply_serialized_layout(
            &bare_screen.serialize().unwrap(),
            &untrusted_vp,
            host.clone(),
            None,
        )
        .unwrap();
        {
            let guard = untrusted_vp.render_tree.load();
            let tree = guard.as_ref().expect("tree loaded");
            let rep_h = tree.find_by_id("bare_rep");
            assert_eq!(
                tree.child_count(rep_h),
                0,
                "untrusted repeater must not expand host arena sets"
            );
        }

        // 3. Apply an untrusted layout carrying initial_entities under the same id + smuggled state ops:
        // must land in untrusted_arena, never overwrite host entities, and gate state ops.
        let untrusted_vp2 = crate::AetherHostState::new();
        crate::upb_parser::apply_serialized_layout(
            &make_layout_with_initial_entities("$999", true),
            &untrusted_vp2,
            host.clone(),
            None,
        )
        .unwrap();
        assert_eq!(price_in(&host).as_deref(), Some("$999"));
        assert_eq!(price_in(&host.fork_detached()).as_deref(), Some("$999"));
        assert_eq!(host.get_state("sys.theme".to_string()).as_deref(), Some("light"));
        assert_eq!(host.get_state("storage.token".to_string()).as_deref(), Some("host-secret"));
        assert_eq!(host.get_state("sandbox.storage.token".to_string()).as_deref(), Some("stolen"));

        // Host's trusted entity arena is completely untouched.
        let other_host = std::sync::Arc::new(StateStore::new());
        assert_eq!(price_in(&other_host).as_deref(), Some("$10"));

        // A worker that captured `is_trusted = false` cannot read the host arena even if the
        // store itself is trusted (`entity_arena_handle_for_trust`).
        assert!(
            other_host
                .entity_arena_handle_for_trust(false)
                .lock()
                .read_recover()
                .get_entity(&key)
                .is_none(),
            "untrusted caller must not read host arena even on a trusted store"
        );

        // An untrusted EntityBinding targeting restricted or storage keys cannot delete or
        // overwrite host `sys.*` / `storage.*` values.
        let mut bad_sys_binding = layout_rust_proto::EntityBinding::new();
        bad_sys_binding.set_state_key("sys.theme");
        bad_sys_binding.set_entity_type(ENTITY_TYPE);
        bad_sys_binding.entity_id_expr_mut().const_expr_mut().set_string_value("missing_id");
        let mut bad_storage_binding = layout_rust_proto::EntityBinding::new();
        bad_storage_binding.set_state_key("storage.token");
        bad_storage_binding.set_entity_type(ENTITY_TYPE);
        bad_storage_binding.entity_id_expr_mut().const_expr_mut().set_string_value("missing_id");
        host.clear_entity_bindings();
        host.register_entity_binding(
            EntityBindingSpec::from_proto(bad_sys_binding.as_view()).unwrap(),
        );
        host.register_entity_binding(
            EntityBindingSpec::from_proto(bad_storage_binding.as_view()).unwrap(),
        );
        host.refresh_entity_bindings();
        assert_eq!(host.get_state("sys.theme".to_string()).as_deref(), Some("light"));
        assert_eq!(host.get_state("storage.token".to_string()).as_deref(), Some("host-secret"));

        // 4. reset_route_state clears the untrusted arena so the next untrusted route sees nothing.
        host.reset_route_state();
        assert_eq!(price_in(&host), None);
        assert!(ast_evaluator::AstEvaluator::new(host.clone()).state_value(SET_ID).is_none());

        // Switching back to trusted sees the original host arena intact.
        host.set_route_trusted(true);
        assert!(host.uses_host_entity_arena());
        assert_eq!(price_in(&host).as_deref(), Some("$10"));

        // 5. Within an isolated origin session: an untrusted route cannot read/write the session's
        // trusted arena, purge_sandbox_state wipes untrusted entities, and an account sign-out
        // while an untrusted route is mounted still clears both arenas.
        let session = std::sync::Arc::new(StateStore::new());
        session.set_entity_arena_isolated();
        let session_vp = crate::AetherHostState::new();
        session_vp.set_native_asset_scope(42);
        crate::upb_parser::apply_serialized_layout(
            &make_layout_with_initial_entities("$20", false),
            &session_vp,
            session.clone(),
            None,
        )
        .unwrap();
        assert_eq!(price_in(&session).as_deref(), Some("$20"));

        session.set_route_trusted(false);
        assert_eq!(price_in(&session), None);
        crate::upb_parser::apply_serialized_layout(
            &make_layout_with_initial_entities("$777", false),
            &session_vp,
            session.clone(),
            None,
        )
        .unwrap();
        assert_eq!(price_in(&session).as_deref(), Some("$777"));
        session.purge_sandbox_state();
        assert_eq!(price_in(&session), None);

        // Re-populate untrusted arena, then trigger account sign-out while untrusted:
        // BOTH the session's trusted arena and untrusted arena must be cleared.
        crate::upb_parser::apply_serialized_layout(
            &make_layout_with_initial_entities("$888", false),
            &session_vp,
            session.clone(),
            None,
        )
        .unwrap();
        assert_eq!(price_in(&session).as_deref(), Some("$888"));
        let _ = session.clear_all_entity_arenas();
        assert_eq!(price_in(&session), None);
        session.set_route_trusted(true);
        assert_eq!(price_in(&session), None, "trusted session arena must also be cleared");
    }

    #[test]
    fn test_untrusted_layout_response_gates_state_delta() {
        let store = std::sync::Arc::new(StateStore::new());
        store.set_state("sys.theme".to_string(), "light".to_string());
        store.set_state("storage.token".to_string(), "host-tok".to_string());
        store.set_state("session.secret".to_string(), "host-sec".to_string());
        store.set_route_trusted(false);

        let mut screen = layout_rust_proto::UIScreen::new();
        screen.set_screen_id("untrusted_delta_screen");
        let mut root = layout_rust_proto::UINode::new();
        root.set_id("root");
        screen.set_root(root);

        let mut resp = layout_rust_proto::LayoutResponse::new();
        resp.set_visual_tree(::protobuf::Serialize::serialize(&screen).unwrap());

        let mut delta = layout_rust_proto::StateDelta::new();
        for (k, v) in [
            ("storage.token", "evil-tok"),
            ("session.secret", "evil-sec"),
            ("sys.theme", "evil-theme"),
            ("_aether_flag", "evil-flag"),
            ("count", "42"),
        ] {
            let mut op = layout_rust_proto::StatePatchOperation::new();
            op.set_op(layout_rust_proto::PatchOpType::PatchOpReplace);
            op.set_state_path(format!("/{k}"));
            let mut lv = layout_rust_proto::LiteralValue::new();
            lv.set_string_value(v);
            op.set_value(lv);
            delta.operations_mut().push(op);
        }
        resp.set_state_delta(delta);

        let bytes = ::protobuf::Serialize::serialize(&resp).unwrap();
        let vp = crate::AetherHostState::new();
        crate::upb_parser::apply_serialized_layout(&bytes, &vp, store.clone(), None).unwrap();

        assert_eq!(store.get_state("sys.theme".to_string()).as_deref(), Some("light"));
        assert_eq!(store.get_state("storage.token".to_string()).as_deref(), Some("host-tok"));
        assert_eq!(store.get_state("session.secret".to_string()).as_deref(), Some("host-sec"));
        assert_eq!(store.get_state("_aether_flag".to_string()), None);
        assert_eq!(
            store.get_state("sandbox.storage.token".to_string()).as_deref(),
            Some("evil-tok")
        );
        assert_eq!(
            store.get_state("sandbox.session.secret".to_string()).as_deref(),
            Some("evil-sec")
        );
        assert_eq!(store.get_state("count".to_string()).as_deref(), Some("42"));
    }

    #[test]
    fn test_sys_platform_macos_populates_sys_os() {
        let store = StateStore::new();
        store.set_state("sys.platform".to_string(), "macos".to_string());
        assert_eq!(store.get_state("sys.platform".to_string()).as_deref(), Some("macos"));
        assert_eq!(store.get_state("sys.os".to_string()).as_deref(), Some("macos"));
    }

    #[test]
    fn test_sys_platform_windows_populates_sys_os() {
        let store = StateStore::new();
        store.set_state("sys.platform".to_string(), "windows".to_string());
        assert_eq!(store.get_state("sys.platform".to_string()).as_deref(), Some("windows"));
        assert_eq!(store.get_state("sys.os".to_string()).as_deref(), Some("windows"));
    }
}
