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

//! Read-only `sys.auth.*` state publication and atomic account-change reset
//! (`STATE_SEMANTICS.md` §22).
//!
//! Only display information (`status`, `account`, `accounts`) enters the
//! [`StateStore`]. Credentials and tokens never enter state, CEL, scripts,
//! logs, or `$event`. Direct writes to `sys.auth` or `sys.auth.*` through
//! `set_state`, `write_gated_state`, or script bindings are rejected; only
//! the credential-provider adapter may publish changes via
//! [`StateStore::publish_auth_state`] or [`StateStore::apply_auth_snapshot`].

use crate::ast_evaluator::EvaluatedValue;
use crate::layout_cache::LayoutCache;
use crate::state_store::StateStore;
use crate::{LockRecover, RwLockRecover};
use aether_common::constants::{KEY_SYS_AUTH_ACCOUNT, KEY_SYS_AUTH_ACCOUNTS, KEY_SYS_AUTH_STATUS};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// Authentication status exposed at `sys.auth.status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthStatus {
    /// No `CredentialProvider` is registered, or initial state is not yet resolved.
    Unknown = 0,
    /// A `CredentialProvider` is registered and no user is signed in.
    SignedOut = 1,
    /// A user is signed in.
    SignedIn = 2,
}

impl AuthStatus {
    /// Wire/state string representation (`"unknown"`, `"signed_out"`, `"signed_in"`).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::SignedOut => "signed_out",
            Self::SignedIn => "signed_in",
        }
    }

    /// Parses an integer representation into [`AuthStatus`].
    pub const fn from_code(code: i32) -> Self {
        match code {
            1 => Self::SignedOut,
            2 => Self::SignedIn,
            _ => Self::Unknown,
        }
    }

    /// Parses a string representation (`"signed_in"`, `"signed_out"`, `"unknown"`).
    pub fn parse(raw: &str) -> Self {
        match raw.trim() {
            "signed_in" => Self::SignedIn,
            "signed_out" => Self::SignedOut,
            _ => Self::Unknown,
        }
    }
}

/// Display-only account metadata exposed at `sys.auth.account` and `sys.auth.accounts`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AuthAccountInfo {
    pub id: String,
    pub display_name: String,
    pub email: Option<String>,
    pub avatar_url: Option<String>,
}

impl AuthAccountInfo {
    /// Converts this account record to the `{id, displayName, email, avatarUrl}`
    /// [`EvaluatedValue::Object`] shape mandated by `STATE_SEMANTICS.md` §22.
    pub fn to_evaluated_value(&self) -> EvaluatedValue {
        let mut map = HashMap::with_capacity(4);
        map.insert("id".to_string(), EvaluatedValue::String(self.id.clone()));
        map.insert("displayName".to_string(), EvaluatedValue::String(self.display_name.clone()));
        map.insert(
            "email".to_string(),
            match &self.email {
                Some(e) => EvaluatedValue::String(e.clone()),
                None => EvaluatedValue::Null,
            },
        );
        map.insert(
            "avatarUrl".to_string(),
            match &self.avatar_url {
                Some(u) => EvaluatedValue::String(u.clone()),
                None => EvaluatedValue::Null,
            },
        );
        EvaluatedValue::Object(map)
    }

    /// Reconstructs an [`AuthAccountInfo`] from an [`EvaluatedValue::Object`].
    pub fn from_evaluated_value(val: &EvaluatedValue) -> Option<Self> {
        let EvaluatedValue::Object(map) = val else {
            return None;
        };
        let id = match map.get("id") {
            Some(EvaluatedValue::String(s)) if !s.is_empty() => s.clone(),
            _ => return None,
        };
        let display_name = match map.get("displayName").or_else(|| map.get("display_name")) {
            Some(EvaluatedValue::String(s)) => s.clone(),
            _ => String::new(),
        };
        let email = match map.get("email") {
            Some(EvaluatedValue::String(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };
        let avatar_url = match map.get("avatarUrl").or_else(|| map.get("avatar_url")) {
            Some(EvaluatedValue::String(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };
        Some(Self { id, display_name, email, avatar_url })
    }

    /// Parses an [`AuthAccountInfo`] from a JSON object (`{id, displayName, email, avatarUrl}`).
    pub fn from_json_value(val: &serde_json::Value) -> Option<Self> {
        let obj = val.as_object()?;
        let id = obj.get("id")?.as_str()?.trim().to_string();
        if id.is_empty() {
            return None;
        }
        let display_name = obj
            .get("displayName")
            .or_else(|| obj.get("display_name"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let email =
            obj.get("email").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(str::to_string);
        let avatar_url = obj
            .get("avatarUrl")
            .or_else(|| obj.get("avatar_url"))
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        Some(Self { id, display_name, email, avatar_url })
    }
}

/// Snapshot of authentication state published by the client's `CredentialProvider`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthSnapshot {
    pub status: AuthStatus,
    pub account: Option<AuthAccountInfo>,
    pub accounts: Vec<AuthAccountInfo>,
}

impl Default for AuthSnapshot {
    fn default() -> Self {
        Self { status: AuthStatus::Unknown, account: None, accounts: Vec::new() }
    }
}

impl AuthSnapshot {
    /// Parses an [`AuthSnapshot`] from a JSON object (`{status, account, accounts}`).
    pub fn from_json_value(val: &serde_json::Value) -> Result<Self, String> {
        let obj =
            val.as_object().ok_or_else(|| "AuthSnapshot must be a JSON object".to_string())?;
        let status = obj
            .get("status")
            .and_then(|v| v.as_str())
            .map(AuthStatus::parse)
            .unwrap_or(AuthStatus::Unknown);
        let account = if status == AuthStatus::SignedIn {
            obj.get("account").and_then(AuthAccountInfo::from_json_value)
        } else {
            None
        };
        let accounts = obj
            .get("accounts")
            .and_then(|v| v.as_array())
            .map(|arr| arr.iter().filter_map(AuthAccountInfo::from_json_value).collect())
            .unwrap_or_default();
        Ok(Self { status, account, accounts })
    }

    /// Parses an [`AuthSnapshot`] from a JSON string.
    pub fn from_json_str(json: &str) -> Result<Self, String> {
        let val: serde_json::Value =
            serde_json::from_str(json).map_err(|e| format!("invalid AuthSnapshot JSON: {e}"))?;
        Self::from_json_value(&val)
    }
}

/// Returns `true` when `raw_key` (with or without a leading `"state."` prefix)
/// addresses the read-only `sys.auth` namespace (`"sys.auth"` or `"sys.auth.*"`).
pub fn is_read_only_auth_state_key(raw_key: &str) -> bool {
    let key = raw_key.strip_prefix("state.").unwrap_or(raw_key);
    key == "sys.auth" || key.starts_with("sys.auth.")
}

fn is_session_scoped_key(key: &str) -> bool {
    key == "session"
        || key.starts_with("session.")
        || key == "sandbox.session"
        || key.starts_with("sandbox.session.")
}

fn is_resource_scoped_key(key: &str) -> bool {
    key == "resource"
        || key.starts_with("resource.")
        || key == "sandbox.resource"
        || key.starts_with("sandbox.resource.")
}

fn is_storage_scoped_key(key: &str) -> bool {
    key == "storage" || key.starts_with("storage.")
}

impl StateStore {
    /// Seeds the initial read-only `sys.auth.*` keys (`status = "unknown"`,
    /// `account = null`, `accounts = []`) before any `CredentialProvider`
    /// publishes a snapshot.
    pub fn seed_default_auth_state(&self) {
        self.publish_auth_state(AuthSnapshot::default());
        // Initial seeding during StateStore construction leaves the change queue clean.
        let _ = self.poll_state_changes();
    }

    /// Returns the current [`AuthStatus`] stored at `sys.auth.status`.
    pub fn current_auth_status(&self) -> AuthStatus {
        self.get_state(KEY_SYS_AUTH_STATUS.to_string())
            .as_deref()
            .map(AuthStatus::parse)
            .unwrap_or(AuthStatus::Unknown)
    }

    /// Returns the currently signed-in `sys.auth.account.id`, or `None` when
    /// signed out or unknown.
    pub fn current_auth_account_id(&self) -> Option<String> {
        if self.current_auth_status() != AuthStatus::SignedIn {
            return None;
        }
        let acc = self.get_evaluated_state(KEY_SYS_AUTH_ACCOUNT)?;
        match acc.as_ref() {
            EvaluatedValue::Object(map) => match map.get("id") {
                Some(EvaluatedValue::String(id)) if !id.is_empty() => Some(id.clone()),
                _ => None,
            },
            _ => None,
        }
    }

    /// Returns the current `sys.auth.accounts` list.
    pub fn current_auth_accounts(&self) -> Vec<AuthAccountInfo> {
        let Some(arr_arc) = self.get_evaluated_state(KEY_SYS_AUTH_ACCOUNTS) else {
            return Vec::new();
        };
        match arr_arc.as_ref() {
            EvaluatedValue::Array(items) => {
                items.iter().filter_map(AuthAccountInfo::from_evaluated_value).collect()
            }
            _ => Vec::new(),
        }
    }

    /// Publishes an [`AuthSnapshot`] into `sys.auth.status`, `sys.auth.account`,
    /// and `sys.auth.accounts`, plus the composite `sys.auth` map so both
    /// flat-key lookups (`sys.auth.status`) and CEL member chains
    /// (`sys.auth.account.displayName`) resolve identically.
    pub fn publish_auth_state(&self, snapshot: AuthSnapshot) {
        let status_val = EvaluatedValue::String(snapshot.status.as_str().to_string());
        let account_val = match (&snapshot.status, &snapshot.account) {
            (AuthStatus::SignedIn, Some(acc)) => acc.to_evaluated_value(),
            _ => EvaluatedValue::Null,
        };
        let accounts_val = EvaluatedValue::Array(
            snapshot.accounts.iter().map(AuthAccountInfo::to_evaluated_value).collect(),
        );

        let mut auth_map = HashMap::with_capacity(3);
        auth_map.insert("status".to_string(), status_val.clone());
        auth_map.insert("account".to_string(), account_val.clone());
        auth_map.insert("accounts".to_string(), accounts_val.clone());
        let composite_val = EvaluatedValue::Object(auth_map);

        let was_batching = self.batching.load(Ordering::SeqCst);
        if !was_batching {
            self.begin_batch();
        }
        self.set_evaluated_state_internal("sys.auth".to_string(), composite_val);
        self.set_evaluated_state_internal(KEY_SYS_AUTH_STATUS.to_string(), status_val);
        self.set_evaluated_state_internal(KEY_SYS_AUTH_ACCOUNT.to_string(), account_val);
        self.set_evaluated_state_internal(KEY_SYS_AUTH_ACCOUNTS.to_string(), accounts_val);
        if !was_batching {
            self.commit_batch();
        }
    }

    /// Applies an [`AuthSnapshot`] according to `STATE_SEMANTICS.md` §22 rule 4:
    /// when the active signed-in account changes (sign-in, sign-out, or account
    /// switch), atomically clears `session.*`, the normalized entity store,
    /// `resource.*` and declared resource data keys, optimistic rollback stacks,
    /// and the route data cache (`page_cache` + pre-derived layouts), while
    /// keeping layouts, styles, and tokens, re-keying `storage.*` to
    /// `account:<id>` (when signed in) or `"default"` (when signed out), and
    /// publishing `sys.auth.*` in a single batch.
    ///
    /// Returns `true` when the active account changed (indicating the client
    /// must clear any platform route/resource cache and re-request the active
    /// route).
    pub fn apply_auth_snapshot(
        &self,
        snapshot: AuthSnapshot,
        layout_cache: Option<Arc<LayoutCache>>,
    ) -> bool {
        // `unknown` is a hold, not a sign-out: it publishes the status and
        // resets nothing; the next resolved snapshot is compared with the last
        // known account.
        if snapshot.status == AuthStatus::Unknown {
            self.publish_auth_state(snapshot);
            return false;
        }
        let prev_account_id = self.auth_last_known_account.read_recover().clone();
        let next_account_id = match (&snapshot.status, &snapshot.account) {
            (AuthStatus::SignedIn, Some(acc)) if !acc.id.is_empty() => Some(acc.id.clone()),
            _ => None,
        };
        let account_changed = prev_account_id != next_account_id;
        *self.auth_last_known_account.write_recover() = next_account_id.clone();

        let was_batching = self.batching.load(Ordering::SeqCst);
        if !was_batching {
            self.begin_batch();
        }

        if account_changed {
            self.reset_account_scoped_state(next_account_id.as_deref(), layout_cache);
        }
        self.publish_auth_state(snapshot);

        if !was_batching {
            self.commit_batch();
        }

        account_changed
    }

    /// Sets `sys.auth.status = "signed_out"` and `sys.auth.account = null`
    /// after an unrecoverable 401 refresh failure (`STATE_SEMANTICS.md` §22
    /// rule 3), preserving `sys.auth.accounts`.
    pub(crate) fn mark_auth_signed_out_internal(&self) {
        // The session is over: signing back in (even as the same account) is
        // an account change, so its session state does not carry over.
        *self.auth_last_known_account.write_recover() = None;
        let accounts = self.current_auth_accounts();
        self.publish_auth_state(AuthSnapshot {
            status: AuthStatus::SignedOut,
            account: None,
            accounts,
        });
    }

    fn reset_account_scoped_state(
        &self,
        next_account_id: Option<&str>,
        layout_cache: Option<Arc<LayoutCache>>,
    ) {
        // 1. Clear normalized entity arena + rollback stack and collect set IDs.
        let cleared_set_ids = crate::entity_arena::GLOBAL_ENTITY_ARENA.write_recover().clear_all();

        // 2. Collect `session.*`, `resource.*`, declared `ResourceSpec` keys, and entity set IDs.
        let mut keys_to_remove: HashSet<String> = {
            let values = self.values.read_recover();
            let evaluated = self.evaluated_values.read_recover();
            values
                .keys()
                .chain(evaluated.keys())
                .filter(|k| is_session_scoped_key(k) || is_resource_scoped_key(k))
                .cloned()
                .collect()
        };
        {
            let specs = self.resource_specs.lock_recover();
            for spec in specs.values() {
                if !spec.id.is_empty() {
                    keys_to_remove.insert(spec.id.clone());
                }
                if !spec.append_key.is_empty() {
                    keys_to_remove.insert(spec.append_key.clone());
                }
                if !spec.cursor_key.is_empty() {
                    keys_to_remove.insert(spec.cursor_key.clone());
                }
            }
        }
        for set_id in cleared_set_ids {
            if !set_id.is_empty() {
                keys_to_remove.insert(set_id);
            }
        }
        {
            let mut sandbox = self.sandbox_keys.lock_recover();
            sandbox.retain(|k| !is_session_scoped_key(k) && !is_resource_scoped_key(k));
        }
        let mut sorted_removals: Vec<String> = keys_to_remove
            .into_iter()
            .filter(|k| {
                !is_storage_scoped_key(k)
                    && !is_read_only_auth_state_key(k)
                    && !crate::notifications_state::is_read_only_notifications_state_key(k)
                    && k != "sys"
                    && !k.starts_with("sys.")
            })
            .collect();
        sorted_removals.sort();
        for key in sorted_removals {
            self.remove_state_internal(key, false);
        }

        // 3. Clear route data cache (`page_cache` + pre-derived layouts) and notification tap
        // deduplication history, preserving layouts, styles, and tokens.
        self.reset_notification_tap_history();
        crate::layout_cache::global_pre_derived_cache().clear();
        let eff_cache = layout_cache.or_else(|| self.persistent_storage().map(|(c, _)| c));
        if let Some(ref cache) = eff_cache {
            cache.clear_route_data_cache();
        }

        // 4. Re-key `storage.*` to `account:<id>` (when signed in) or `"default"` (when signed
        //    out).
        let target_ns = match next_account_id {
            Some(id) if !id.is_empty() => format!("account:{id}"),
            _ => "default".to_string(),
        };
        let prev_ns = self.active_storage_namespace.read_recover().clone();

        // Snapshot current in-memory `storage.*` entries under `prev_ns` and clear them
        // from `values` / `evaluated_values` without deleting them from `prev_ns` in SQLite.
        let mut prev_storage_keys: Vec<String> = {
            let values = self.values.read_recover();
            let evaluated = self.evaluated_values.read_recover();
            values
                .keys()
                .chain(evaluated.keys())
                .filter(|k| is_storage_scoped_key(k))
                .cloned()
                .collect()
        };
        prev_storage_keys.sort();
        prev_storage_keys.dedup();

        let mut saved_prev: HashMap<String, (String, Option<Arc<EvaluatedValue>>)> =
            HashMap::with_capacity(prev_storage_keys.len());
        {
            let mut values = self.values.write_recover();
            let mut evaluated = self.evaluated_values.write_recover();
            let mut deltas = self.pending_list_deltas.lock_recover();
            let mut json_cache = self.parsed_json_cache.write_recover();
            for key in &prev_storage_keys {
                let raw = values.remove(key).unwrap_or_default();
                let ev = evaluated.remove(key);
                deltas.remove(key);
                json_cache.remove(key);
                saved_prev.insert(key.clone(), (raw, ev));
            }
        }
        self.in_memory_namespace_storage.lock_recover().insert(prev_ns, saved_prev);

        // Bind to `target_ns`.
        *self.active_storage_namespace.write_recover() = target_ns.clone();
        if let Some(cache) = eff_cache {
            self.bind_persistent_storage(Some(cache), target_ns.clone());
        } else {
            self.persistent_misses.lock_recover().clear();
        }

        // Restore any saved in-memory entries for `target_ns` (or lazily load from `LayoutCache`).
        let saved_target = self.in_memory_namespace_storage.lock_recover().get(&target_ns).cloned();
        let mut affected_storage_keys: HashSet<String> = prev_storage_keys.into_iter().collect();
        if let Some(target_map) = saved_target {
            for (key, (raw, ev_opt)) in target_map {
                affected_storage_keys.insert(key.clone());
                if let Some(ev) = ev_opt {
                    if raw.starts_with(crate::EVAL_VERSION_TOKEN_PREFIX) || raw.is_empty() {
                        self.set_evaluated_state_internal(key, (*ev).clone());
                        continue;
                    }
                    self.values.write_recover().insert(key.clone(), raw.clone());
                    self.evaluated_values.write_recover().insert(key.clone(), ev);
                    self.publish_change(key, raw);
                } else {
                    self.values.write_recover().insert(key.clone(), raw.clone());
                    self.publish_change(key, raw);
                }
            }
        }

        let mut remaining: Vec<String> = affected_storage_keys.into_iter().collect();
        remaining.sort();
        for key in remaining {
            let has_in_mem = self.values.read_recover().contains_key(&key)
                || self.evaluated_values.read_recover().contains_key(&key);
            if !has_in_mem {
                if let Some(loaded) = self.get_state(key.clone()) {
                    self.publish_change(key, loaded);
                } else {
                    self.publish_change(key, String::new());
                }
            }
        }

        // Refresh entity and derived bindings after `storage.*` namespace swap completes so
        // projected/derived fields evaluate against the active account's `storage.*` values.
        self.refresh_entity_bindings();
        self.refresh_derived_bindings();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StateWriteSource;

    #[test]
    fn default_auth_state_is_seeded_on_new_store() {
        let store = StateStore::new();
        assert_eq!(store.get_state(KEY_SYS_AUTH_STATUS.to_string()).as_deref(), Some("unknown"));
        assert_eq!(
            store.get_evaluated_state(KEY_SYS_AUTH_ACCOUNT),
            Some(Arc::new(EvaluatedValue::Null))
        );
        assert_eq!(
            store.get_evaluated_state(KEY_SYS_AUTH_ACCOUNTS),
            Some(Arc::new(EvaluatedValue::Array(Vec::new())))
        );
    }

    #[test]
    fn publish_auth_state_populates_flat_and_composite_keys() {
        let store = StateStore::new();
        let account = AuthAccountInfo {
            id: "acct-1".to_string(),
            display_name: "Ada Lovelace".to_string(),
            email: Some("ada@example.com".to_string()),
            avatar_url: Some("https://example.com/ada.png".to_string()),
        };
        store.publish_auth_state(AuthSnapshot {
            status: AuthStatus::SignedIn,
            account: Some(account.clone()),
            accounts: vec![account],
        });

        assert_eq!(store.get_state(KEY_SYS_AUTH_STATUS.to_string()).as_deref(), Some("signed_in"));
        let acc = store
            .get_evaluated_state(KEY_SYS_AUTH_ACCOUNT)
            .expect("sys.auth.account should be present");
        if let EvaluatedValue::Object(m) = acc.as_ref() {
            assert_eq!(m.get("id"), Some(&EvaluatedValue::String("acct-1".to_string())));
            assert_eq!(
                m.get("displayName"),
                Some(&EvaluatedValue::String("Ada Lovelace".to_string()))
            );
            assert_eq!(
                m.get("email"),
                Some(&EvaluatedValue::String("ada@example.com".to_string()))
            );
            assert_eq!(
                m.get("avatarUrl"),
                Some(&EvaluatedValue::String("https://example.com/ada.png".to_string()))
            );
        } else {
            panic!("expected Object for sys.auth.account, got {:?}", acc);
        }
        assert_eq!(
            store.get_evaluated_state("sys.auth.account.displayName"),
            Some(Arc::new(EvaluatedValue::String("Ada Lovelace".to_string())))
        );
    }

    #[test]
    fn direct_writes_to_sys_auth_are_rejected_across_all_sources() {
        let store = StateStore::new();
        store.set_state(KEY_SYS_AUTH_STATUS.to_string(), "signed_in".to_string());
        assert_eq!(store.get_state(KEY_SYS_AUTH_STATUS.to_string()).as_deref(), Some("unknown"));

        for source in [
            StateWriteSource::LayoutCommand,
            StateWriteSource::ServerAction,
            StateWriteSource::ServerResponse,
        ] {
            for trusted in [false, true] {
                assert!(store
                    .write_gated_state(
                        KEY_SYS_AUTH_STATUS.to_string(),
                        "signed_in".to_string(),
                        source,
                        trusted,
                    )
                    .is_none());
                assert!(store
                    .write_gated_state(
                        "state.sys.auth.status".to_string(),
                        "signed_in".to_string(),
                        source,
                        trusted,
                    )
                    .is_none());
                assert!(store
                    .write_gated_state("sys.auth".to_string(), "{}".to_string(), source, trusted)
                    .is_none());
            }
        }
        assert_eq!(store.get_state(KEY_SYS_AUTH_STATUS.to_string()).as_deref(), Some("unknown"));
    }

    #[test]
    fn auth_account_reset_conformance_corpus() {
        let raw = include_str!(env!("AUTH_ACCOUNT_RESET_CORPUS_JSON"));
        let doc: serde_json::Value =
            serde_json::from_str(raw).expect("valid auth_account_reset_corpus.json");
        let steps = doc["steps"].as_array().expect("steps array");

        let store = StateStore::new();
        crate::entity_arena::GLOBAL_ENTITY_ARENA.write_recover().clear_all();

        for step in steps {
            let id = step["id"].as_str().unwrap_or("<unnamed>");

            // 1. Seed pre-step state writes (`seed_state`).
            if let Some(seed_state) = step.get("seed_state").and_then(|v| v.as_object()) {
                for (k, v) in seed_state {
                    let s = v.as_str().unwrap_or("");
                    store.set_state(k.clone(), s.to_string());
                }
            }

            // 2. Seed pre-step entities (`seed_entities`: `[{"type": "video", "id": "v1", "title":
            //    "..."}]`).
            if let Some(seed_entities) = step.get("seed_entities").and_then(|v| v.as_array()) {
                let mut arena = crate::entity_arena::GLOBAL_ENTITY_ARENA.write_recover();
                for ent in seed_entities {
                    let etype = ent["type"].as_str().unwrap();
                    let eid = ent["id"].as_str().unwrap();
                    let mut fields = HashMap::new();
                    if let Some(fobj) = ent.get("fields").and_then(|v| v.as_object()) {
                        for (fk, fv) in fobj {
                            fields.insert(fk.clone(), EvaluatedValue::from_json(fv));
                        }
                    }
                    arena.merge_entity_patch(etype, eid, fields, &[]);
                }
            }

            // 3. Seed pre-step rollback frame (`seed_rollback_id`).
            if let Some(rb_id) = step.get("seed_rollback_id").and_then(|v| v.as_str()) {
                let mut arena = crate::entity_arena::GLOBAL_ENTITY_ARENA.write_recover();
                arena.push_rollback_entries(
                    rb_id.to_string(),
                    vec![crate::entity_arena::RollbackEntry::EntityPrevious {
                        key: "video:v1".to_string(),
                        previous: None,
                    }],
                );
            }

            // 4. Execute either `apply_snapshot` or `mark_signed_out`.
            let account_changed =
                if step.get("mark_signed_out").and_then(|v| v.as_bool()) == Some(true) {
                    store.mark_auth_signed_out();
                    false
                } else {
                    let snap = AuthSnapshot::from_json_value(&step["snapshot"])
                        .unwrap_or_else(|e| panic!("step {id}: invalid snapshot: {e}"));
                    store.apply_auth_snapshot(snap, None)
                };

            // 5. Verify expectations (`expect`).
            let exp = &step["expect"];
            if let Some(exp_changed) = exp.get("account_changed").and_then(|v| v.as_bool()) {
                assert_eq!(account_changed, exp_changed, "step {id}: account_changed mismatch");
            }
            if let Some(exp_status) = exp.get("status").and_then(|v| v.as_str()) {
                assert_eq!(
                    store.get_state(KEY_SYS_AUTH_STATUS.to_string()).as_deref(),
                    Some(exp_status),
                    "step {id}: sys.auth.status mismatch"
                );
            }
            if let Some(exp_acc_id) = exp.get("account_id") {
                let expected = exp_acc_id.as_str().map(str::to_string);
                assert_eq!(
                    store.current_auth_account_id(),
                    expected,
                    "step {id}: sys.auth.account.id mismatch"
                );
                if expected.is_none() {
                    assert_eq!(
                        store.get_evaluated_state(KEY_SYS_AUTH_ACCOUNT),
                        Some(Arc::new(EvaluatedValue::Null)),
                        "step {id}: sys.auth.account should be Null"
                    );
                }
            }
            if let Some(exp_display_name) = exp.get("display_name").and_then(|v| v.as_str()) {
                assert_eq!(
                    store.get_evaluated_state("sys.auth.account.displayName"),
                    Some(Arc::new(EvaluatedValue::String(exp_display_name.to_string()))),
                    "step {id}: sys.auth.account.displayName mismatch"
                );
            }
            if let Some(exp_ns) = exp.get("storage_namespace").and_then(|v| v.as_str()) {
                assert_eq!(
                    store.active_storage_namespace(),
                    exp_ns,
                    "step {id}: active_storage_namespace mismatch"
                );
            }
            if let Some(exp_entity_count) = exp.get("entity_count").and_then(|v| v.as_u64()) {
                let actual = crate::entity_arena::GLOBAL_ENTITY_ARENA.read_recover().entity_count();
                assert_eq!(actual, exp_entity_count as usize, "step {id}: entity_count mismatch");
            }
            if let Some(exp_rb_count) = exp.get("rollback_count").and_then(|v| v.as_u64()) {
                let actual =
                    crate::entity_arena::GLOBAL_ENTITY_ARENA.read_recover().rollback_stack_len();
                assert_eq!(actual, exp_rb_count as usize, "step {id}: rollback_count mismatch");
            }
            if let Some(exp_state) = exp.get("state").and_then(|v| v.as_object()) {
                for (k, v) in exp_state {
                    let expected = v.as_str().map(str::to_string);
                    assert_eq!(
                        store.get_state(k.clone()),
                        expected,
                        "step {id}: state key '{k}' mismatch"
                    );
                }
            }
        }
    }

    #[test]
    fn auth_snapshot_and_state_store_never_retain_or_leak_tokens() {
        let store = StateStore::new();
        let secret_access = "test_oauth_SECRET_ACCESS_TOKEN_987654321";
        let secret_refresh = "1//0gSECRET_REFRESH_TOKEN_987654321";
        let secret_id_jwt = "eyJhbGciOiJSUzI1NiIsInR5cCI6IkpXVCJ9.SECRET_ID_TOKEN";
        let secret_cookie = "SID=SECRET_SESSION_COOKIE_VALUE";

        let raw_payload = serde_json::json!({
            "status": "signed_in",
            "access_token": secret_access,
            "refresh_token": secret_refresh,
            "id_token": secret_id_jwt,
            "Authorization": format!("Bearer {secret_access}"),
            "Cookie": secret_cookie,
            "account": {
                "id": "acct_leak_check",
                "displayName": "Ada Lovelace",
                "email": "ada@example.com",
                "avatarUrl": "https://example.com/ada.png",
                "access_token": secret_access,
                "refresh_token": secret_refresh,
                "id_token": secret_id_jwt,
                "headers": {
                    "Authorization": format!("Bearer {secret_access}"),
                    "Cookie": secret_cookie
                }
            },
            "accounts": [
                {
                    "id": "acct_leak_check",
                    "displayName": "Ada Lovelace",
                    "email": "ada@example.com",
                    "avatarUrl": "https://example.com/ada.png",
                    "access_token": secret_access,
                    "refresh_token": secret_refresh
                }
            ]
        });

        let snapshot = AuthSnapshot::from_json_value(&raw_payload)
            .expect("snapshot with extra fields should parse display fields only");
        store.apply_auth_snapshot(snapshot, None);

        // Dump all raw strings and evaluated values from StateStore and verify no secret appears.
        let mut dump = String::new();
        for (k, v) in store.values.read_recover().iter() {
            dump.push_str(k);
            dump.push('=');
            dump.push_str(v);
            dump.push('\n');
        }
        for (k, ev) in store.evaluated_values.read_recover().iter() {
            dump.push_str(k);
            dump.push(':');
            dump.push_str(&format!("{ev:?}\n"));
        }

        for secret in [
            secret_access,
            secret_refresh,
            secret_id_jwt,
            secret_cookie,
            "access_token",
            "refresh_token",
            "id_token",
        ] {
            assert!(!dump.contains(secret), "StateStore dump leaked secret '{secret}':\n{dump}");
        }
        assert_eq!(
            store.get_evaluated_state("sys.auth.account.displayName"),
            Some(Arc::new(EvaluatedValue::String("Ada Lovelace".to_string())))
        );
        assert_eq!(store.get_evaluated_state("sys.auth.account.access_token"), None);
    }
}
