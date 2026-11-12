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

//! Read-only `sys.notifications.*` state publication, push payload validation,
//! and tap-routing semantics (`STATE_SEMANTICS.md` §25).
//!
//! Direct writes to `sys.notifications` or `sys.notifications.*` through
//! `set_state`, `write_gated_state`, patches, or script bindings are rejected;
//! only the platform notifications adapter may publish changes via
//! [`StateStore::publish_notifications_state`].

use crate::ast_evaluator::EvaluatedValue;
use crate::state_store::StateStore;
use crate::LockRecover;
use aether_common::constants::{
    KEY_SYS_NOTIFICATIONS_PERMISSION, KEY_SYS_NOTIFICATIONS_REGISTERED,
};
use aether_common::notifications::{
    resolve_notification_route, NotificationPayload, NotificationTapDecision,
};
use std::collections::HashMap;
use std::sync::atomic::Ordering;

/// OS notification permission status exposed at `sys.notifications.permission`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NotificationPermission {
    /// Permission has not been requested yet (`"default"`).
    #[default]
    Default = 0,
    /// User granted notification permission (`"granted"`).
    Granted = 1,
    /// User denied notification permission (`"denied"`).
    Denied = 2,
    /// Provisional / quiet notification authorization on iOS (`"provisional"`).
    Provisional = 3,
}

impl NotificationPermission {
    /// Wire/state string representation (`"default"`, `"granted"`, `"denied"`, `"provisional"`).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Granted => "granted",
            Self::Denied => "denied",
            Self::Provisional => "provisional",
        }
    }

    /// Parses a string representation (`"granted"`, `"denied"`, `"provisional"`, `"default"`).
    pub fn parse(raw: &str) -> Self {
        match raw.trim() {
            "granted" => Self::Granted,
            "denied" => Self::Denied,
            "provisional" => Self::Provisional,
            _ => Self::Default,
        }
    }

    /// Whether `REGISTER` is permitted under this permission (`STATE_SEMANTICS.md` §25 rule 2).
    pub const fn allows_registration(self) -> bool {
        matches!(self, Self::Granted | Self::Provisional)
    }
}

/// Snapshot of push notification state published by the platform notifications adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NotificationsSnapshot {
    pub permission: NotificationPermission,
    pub registered: bool,
}

/// FFI-friendly outcome of evaluating a push notification tap or foreground arrival.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    derive(uniffi::Record)
)]
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NotificationTapOutcome {
    /// `"cold_start"` | `"warm_navigate"` | `"ignored_duplicate"` | `"ignored_route"` |
    /// `"invalid_payload"` (or `"valid"` for stateless foreground parsing).
    pub decision: String,
    /// Notification identifier (`aether.id`), or empty if absent.
    pub id: String,
    /// Canonical route path (e.g. `"/watch"`), or empty when ignored/absent.
    pub route: String,
    /// Combined route + encoded query string (e.g. `"/watch?v=abc123"`), or empty when ignored.
    pub full_route: String,
    /// JSON-serialized map of query parameters (e.g. `"{\"v\":\"abc123\"}"`), or `"{}"`.
    pub params_json: String,
    /// Optional Android notification channel id (`aether.channel`).
    pub channel: String,
    /// Optional notification title.
    pub title: String,
    /// Optional notification body.
    pub body: String,
}

impl NotificationTapOutcome {
    fn invalid() -> Self {
        Self {
            decision: "invalid_payload".to_string(),
            params_json: "{}".to_string(),
            ..Self::default()
        }
    }

    /// Encodes the outcome as a fixed-length string slice for JNI transfer:
    /// `[decision, id, route, full_route, params_json, channel, title, body]`.
    pub fn into_fields(self) -> Vec<String> {
        vec![
            self.decision,
            self.id,
            self.route,
            self.full_route,
            self.params_json,
            self.channel,
            self.title,
            self.body,
        ]
    }
}

/// Parses a push payload JSON string and validates any `route` against `allowed_routes`
/// without mutating tap-deduplication state (used for foreground `onNotification` `$event`
/// construction and notification banner creation).
///
/// If `payload.route` is non-empty and matches `allowed_routes`, `decision` is `"valid"` and
/// `route` / `full_route` / `params_json` hold the canonical target. If `payload.route` is empty
/// or outside `allowed_routes`, `decision` is `"ignored_route"` and `route` / `full_route` are
/// cleared so foreign routes never reach app handlers.
#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
pub fn aetherux_parse_notification_payload_json(
    payload_json: String,
    allowed_routes: Vec<String>,
) -> NotificationTapOutcome {
    let Ok(payload) = NotificationPayload::from_json_str(&payload_json) else {
        return NotificationTapOutcome::invalid();
    };
    if let Some(resolved) = resolve_notification_route(&payload, &allowed_routes) {
        let params_json =
            serde_json::to_string(&resolved.params).unwrap_or_else(|_| "{}".to_string());
        NotificationTapOutcome {
            decision: "valid".to_string(),
            id: payload.id,
            route: resolved.route,
            full_route: resolved.full_route,
            params_json,
            channel: payload.channel,
            title: payload.title,
            body: payload.body,
        }
    } else {
        let params_json = if payload.route.trim().is_empty() {
            serde_json::to_string(&payload.params).unwrap_or_else(|_| "{}".to_string())
        } else {
            "{}".to_string()
        };
        NotificationTapOutcome {
            decision: "ignored_route".to_string(),
            id: payload.id,
            route: String::new(),
            full_route: String::new(),
            params_json,
            channel: payload.channel,
            title: payload.title,
            body: payload.body,
        }
    }
}

/// Returns `true` when `raw_key` (with or without a leading `"state."` prefix)
/// addresses the read-only `sys.notifications` namespace (`"sys.notifications"` or
/// `"sys.notifications.*"`).
pub fn is_read_only_notifications_state_key(raw_key: &str) -> bool {
    let key = raw_key.strip_prefix("state.").unwrap_or(raw_key);
    key == "sys.notifications" || key.starts_with("sys.notifications.")
}

impl StateStore {
    /// Seeds the initial read-only `sys.notifications.*` keys (`permission = "default"`,
    /// `registered = false`) during [`StateStore::new`].
    pub fn seed_default_notifications_state(&self) {
        self.publish_notifications_state(NotificationsSnapshot::default());
        let _ = self.poll_state_changes();
    }

    /// Returns the current [`NotificationPermission`] stored at `sys.notifications.permission`.
    pub fn current_notifications_permission(&self) -> NotificationPermission {
        self.get_state(KEY_SYS_NOTIFICATIONS_PERMISSION.to_string())
            .as_deref()
            .map(NotificationPermission::parse)
            .unwrap_or(NotificationPermission::Default)
    }

    /// Returns the current boolean stored at `sys.notifications.registered`.
    pub fn is_notifications_registered(&self) -> bool {
        match self.get_evaluated_state(KEY_SYS_NOTIFICATIONS_REGISTERED).as_deref() {
            Some(EvaluatedValue::Boolean(b)) => *b,
            _ => self
                .get_state(KEY_SYS_NOTIFICATIONS_REGISTERED.to_string())
                .as_deref()
                .is_some_and(|s| s == "true"),
        }
    }

    /// Publishes `snapshot` into `sys.notifications.permission`, `sys.notifications.registered`,
    /// and the composite `sys.notifications` object in a single batch.
    pub fn publish_notifications_state(&self, snapshot: NotificationsSnapshot) {
        let perm_val = EvaluatedValue::String(snapshot.permission.as_str().to_string());
        let reg_val = EvaluatedValue::Boolean(snapshot.registered);

        let mut notif_map = HashMap::with_capacity(2);
        notif_map.insert("permission".to_string(), perm_val.clone());
        notif_map.insert("registered".to_string(), reg_val.clone());
        let composite_val = EvaluatedValue::Object(notif_map);

        let was_batching = self.batching.load(Ordering::SeqCst);
        if !was_batching {
            self.begin_batch();
        }
        self.set_evaluated_state_internal("sys.notifications".to_string(), composite_val);
        self.set_evaluated_state_internal(KEY_SYS_NOTIFICATIONS_PERMISSION.to_string(), perm_val);
        self.set_evaluated_state_internal(KEY_SYS_NOTIFICATIONS_REGISTERED.to_string(), reg_val);
        if !was_batching {
            self.commit_batch();
        }
    }

    /// Evaluates a notification tap against `allowed_routes` and this store's bounded
    /// [`aether_common::notifications::NotificationTapDeduper`] (`STATE_SEMANTICS.md` §25 rule 3).
    pub fn evaluate_notification_tap_internal(
        &self,
        payload_json: &str,
        allowed_routes: &[String],
        cold_start: bool,
    ) -> NotificationTapOutcome {
        let Ok(payload) = NotificationPayload::from_json_str(payload_json) else {
            return NotificationTapOutcome::invalid();
        };
        let decision = self.notification_tap_deduper.lock_recover().evaluate_tap(
            &payload,
            allowed_routes,
            cold_start,
        );
        match decision {
            NotificationTapDecision::ColdStartInitialRoute(target) => NotificationTapOutcome {
                decision: "cold_start".to_string(),
                id: payload.id,
                route: target.route,
                full_route: target.full_route,
                params_json: serde_json::to_string(&target.params)
                    .unwrap_or_else(|_| "{}".to_string()),
                channel: payload.channel,
                title: payload.title,
                body: payload.body,
            },
            NotificationTapDecision::WarmNavigate(target) => NotificationTapOutcome {
                decision: "warm_navigate".to_string(),
                id: payload.id,
                route: target.route,
                full_route: target.full_route,
                params_json: serde_json::to_string(&target.params)
                    .unwrap_or_else(|_| "{}".to_string()),
                channel: payload.channel,
                title: payload.title,
                body: payload.body,
            },
            NotificationTapDecision::IgnoredDuplicate => NotificationTapOutcome {
                decision: "ignored_duplicate".to_string(),
                id: payload.id,
                route: String::new(),
                full_route: String::new(),
                params_json: "{}".to_string(),
                channel: payload.channel,
                title: payload.title,
                body: payload.body,
            },
            NotificationTapDecision::IgnoredRoute => NotificationTapOutcome {
                decision: "ignored_route".to_string(),
                id: payload.id,
                route: String::new(),
                full_route: String::new(),
                params_json: "{}".to_string(),
                channel: payload.channel,
                title: payload.title,
                body: payload.body,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StateWriteSource;
    use std::sync::Arc;

    #[test]
    fn default_notifications_state_is_seeded_on_new_store() {
        let store = StateStore::new();
        assert_eq!(
            store.get_state(KEY_SYS_NOTIFICATIONS_PERMISSION.to_string()).as_deref(),
            Some("default")
        );
        assert_eq!(
            store.get_evaluated_state(KEY_SYS_NOTIFICATIONS_REGISTERED),
            Some(Arc::new(EvaluatedValue::Boolean(false)))
        );
        assert!(!store.is_notifications_registered());
        assert_eq!(store.current_notifications_permission(), NotificationPermission::Default);
    }

    #[test]
    fn publish_notifications_state_populates_flat_and_composite_keys() {
        let store = StateStore::new();
        store.publish_notifications_state(NotificationsSnapshot {
            permission: NotificationPermission::Provisional,
            registered: true,
        });
        assert_eq!(
            store.get_state(KEY_SYS_NOTIFICATIONS_PERMISSION.to_string()).as_deref(),
            Some("provisional")
        );
        assert_eq!(
            store.get_state(KEY_SYS_NOTIFICATIONS_REGISTERED.to_string()).as_deref(),
            Some("true")
        );
        assert!(store.is_notifications_registered());
        assert!(store.current_notifications_permission().allows_registration());
        assert_eq!(
            store.get_evaluated_state("sys.notifications.permission"),
            Some(Arc::new(EvaluatedValue::String("provisional".to_string())))
        );
        assert_eq!(
            store.get_evaluated_state("sys.notifications.registered"),
            Some(Arc::new(EvaluatedValue::Boolean(true)))
        );
    }

    #[test]
    fn direct_writes_to_sys_notifications_are_rejected_across_all_sources() {
        let store = StateStore::new();
        store.set_state(KEY_SYS_NOTIFICATIONS_PERMISSION.to_string(), "granted".to_string());
        store.set_state(KEY_SYS_NOTIFICATIONS_REGISTERED.to_string(), "true".to_string());
        store.remove_state(KEY_SYS_NOTIFICATIONS_PERMISSION.to_string());
        assert_eq!(
            store.get_state(KEY_SYS_NOTIFICATIONS_PERMISSION.to_string()).as_deref(),
            Some("default")
        );
        assert!(!store.is_notifications_registered());

        for source in [
            StateWriteSource::LayoutCommand,
            StateWriteSource::ServerAction,
            StateWriteSource::ServerResponse,
        ] {
            for trusted in [false, true] {
                assert!(store
                    .write_gated_state(
                        KEY_SYS_NOTIFICATIONS_PERMISSION.to_string(),
                        "granted".to_string(),
                        source,
                        trusted,
                    )
                    .is_none());
                assert!(store
                    .write_gated_state(
                        "state.sys.notifications.registered".to_string(),
                        "true".to_string(),
                        source,
                        trusted,
                    )
                    .is_none());
                assert!(store
                    .write_gated_state(
                        "sys.notifications".to_string(),
                        "{}".to_string(),
                        source,
                        trusted,
                    )
                    .is_none());
            }
        }
    }

    #[test]
    fn notifications_tap_routing_conformance_corpus() {
        let raw = include_str!(env!("NOTIFICATIONS_TAP_ROUTING_CORPUS_JSON"));
        let doc: serde_json::Value =
            serde_json::from_str(raw).expect("valid notifications_tap_routing_corpus.json");
        let allowed_routes: Vec<String> = doc["allowed_routes"]
            .as_array()
            .expect("allowed_routes array")
            .iter()
            .map(|v| v.as_str().expect("route string").to_string())
            .collect();
        let cases = doc["cases"].as_array().expect("cases array");

        let store = StateStore::new();
        for case in cases {
            let id = case["id"].as_str().unwrap_or("<unnamed>");
            if case.get("reset_deduper").and_then(|v| v.as_bool()) == Some(true) {
                store.reset_notification_tap_history();
            }
            let cold_start = case.get("cold_start").and_then(|v| v.as_bool()).unwrap_or(false);
            let payload_json = match &case["payload"] {
                serde_json::Value::String(s) => s.clone(),
                other => serde_json::to_string(other).expect("serialize payload"),
            };
            let outcome = store.evaluate_notification_tap_internal(
                &payload_json,
                &allowed_routes,
                cold_start,
            );

            let exp = &case["expect"];
            assert_eq!(
                outcome.decision,
                exp["decision"].as_str().expect("expect.decision"),
                "case {id}: decision mismatch"
            );
            if let Some(exp_route) = exp.get("route").and_then(|v| v.as_str()) {
                assert_eq!(outcome.route, exp_route, "case {id}: route mismatch");
            }
            if let Some(exp_full) = exp.get("full_route").and_then(|v| v.as_str()) {
                assert_eq!(outcome.full_route, exp_full, "case {id}: full_route mismatch");
            }
            if let Some(exp_params) = exp.get("params") {
                let actual_params: serde_json::Value =
                    serde_json::from_str(&outcome.params_json).expect("valid params_json");
                assert_eq!(&actual_params, exp_params, "case {id}: params mismatch");
            }
            if let Some(exp_title) = exp.get("title").and_then(|v| v.as_str()) {
                assert_eq!(outcome.title, exp_title, "case {id}: title mismatch");
            }
            if let Some(exp_body) = exp.get("body").and_then(|v| v.as_str()) {
                assert_eq!(outcome.body, exp_body, "case {id}: body mismatch");
            }
            if let Some(exp_channel) = exp.get("channel").and_then(|v| v.as_str()) {
                assert_eq!(outcome.channel, exp_channel, "case {id}: channel mismatch");
            }
        }
    }
}
