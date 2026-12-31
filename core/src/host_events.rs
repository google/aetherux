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

//! Host events: the app handing something that happened (a file opened from
//! another app, a keyboard shortcut) to the script of the screen on display.
//!
//! The store only holds events. A script takes them one at a time
//! (`Aether.onHostEvent` in `boa_bootstrap_js.rs`), so one emitted before any
//! script listens for its type waits here, across a route change too. The
//! platform SDK wakes the script after each `emit_host_event`.

use std::collections::VecDeque;

use crate::constants::{
    SECURITY_MAX_HOST_EVENTS_HELD, SECURITY_MAX_HOST_EVENTS_HELD_BYTES,
    SECURITY_MAX_HOST_EVENT_DEPTH, SECURITY_MAX_HOST_FUNCTION_ID_BYTES,
    SECURITY_SCRIPT_MAX_VALUE_BYTES,
};
use crate::state_store::StateStore;
use crate::LockRecover;

struct HeldEvent {
    event_type: String,
    payload_json: String,
}

impl HeldEvent {
    fn bytes(&self) -> usize {
        self.event_type.len() + self.payload_json.len()
    }
}

/// Events no script has taken yet, oldest first.
#[derive(Default)]
pub(crate) struct HostEventQueue {
    held: VecDeque<HeldEvent>,
    bytes: usize,
    /// Set for a session of another origin, for good.
    refused: bool,
}

/// How deeply a JSON value nests: 0 for a scalar.
fn json_depth(value: &serde_json::Value) -> usize {
    match value {
        serde_json::Value::Array(items) => 1 + items.iter().map(json_depth).max().unwrap_or(0),
        serde_json::Value::Object(map) => 1 + map.values().map(json_depth).max().unwrap_or(0),
        _ => 0,
    }
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
impl StateStore {
    /// Holds an event for the first script that listens for `event_type`.
    ///
    /// Returns whether it was accepted. It is not in an MCP App or a session of
    /// another origin; nor when the type is empty or over 256 bytes, or the
    /// payload is not JSON of at most 256 KiB and 16 levels. An empty payload is
    /// `null`.
    ///
    /// On an untrusted route it is held for the next trusted one, which matters
    /// at a cold start: the store is untrusted until its first route has loaded.
    ///
    /// At most 64 events and 1 MiB are held; past that the oldest are dropped.
    pub fn emit_host_event(&self, event_type: String, payload_json: String) -> bool {
        if self.is_mcp_app_guest() {
            return false;
        }
        if event_type.is_empty() || event_type.len() > SECURITY_MAX_HOST_FUNCTION_ID_BYTES {
            aether_warn!("host event refused: its type must be 1 to 256 bytes");
            return false;
        }
        let payload_json = if payload_json.is_empty() { "null".to_string() } else { payload_json };
        let fits = payload_json.len() <= SECURITY_SCRIPT_MAX_VALUE_BYTES
            && serde_json::from_str::<serde_json::Value>(&payload_json)
                .is_ok_and(|v| json_depth(&v) <= SECURITY_MAX_HOST_EVENT_DEPTH);
        if !fits {
            aether_warn!(
                "host event {:?} refused: its payload must be JSON of at most 256 KiB and 16 levels",
                event_type
            );
            return false;
        }
        let event = HeldEvent { event_type, payload_json };
        let mut queue = self.host_events.lock_recover();
        if queue.refused {
            return false;
        }
        queue.bytes += event.bytes();
        queue.held.push_back(event);
        while queue.held.len() > SECURITY_MAX_HOST_EVENTS_HELD
            || queue.bytes > SECURITY_MAX_HOST_EVENTS_HELD_BYTES
        {
            let Some(dropped) = queue.held.pop_front() else { break };
            queue.bytes -= dropped.bytes();
            aether_warn!(
                "host event {:?} dropped: too many are waiting for a script to listen",
                dropped.event_type
            );
        }
        true
    }

    /// Refuses host events from now on and drops the ones held: this store
    /// belongs to a session of another origin.
    pub fn refuse_host_events(&self) {
        *self.host_events.lock_recover() =
            HostEventQueue { refused: true, ..HostEventQueue::default() };
    }
}

impl StateStore {
    /// Whether the screen's own script may listen for host events now.
    pub(crate) fn accepts_host_events(&self) -> bool {
        self.is_route_trusted()
            && !self.is_mcp_app_guest()
            && !self.host_events.lock_recover().refused
    }

    /// Takes the oldest held event of one of `types`, with whether another of
    /// them is still held.
    pub(crate) fn take_host_event(&self, types: &[String]) -> Option<(String, String, bool)> {
        let mut queue = self.host_events.lock_recover();
        let wanted = |e: &HeldEvent| types.iter().any(|t| *t == e.event_type);
        let at = queue.held.iter().position(wanted)?;
        let event = queue.held.remove(at)?;
        queue.bytes -= event.bytes();
        let more = queue.held.iter().any(wanted);
        Some((event.event_type, event.payload_json, more))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn emit(store: &StateStore, event_type: &str, payload: &str) -> bool {
        store.emit_host_event(event_type.to_string(), payload.to_string())
    }

    fn take(store: &StateStore, types: &[&str]) -> Option<(String, String, bool)> {
        store.take_host_event(&types.iter().map(|t| t.to_string()).collect::<Vec<_>>())
    }

    fn event(event_type: &str, payload: &str, more: bool) -> Option<(String, String, bool)> {
        Some((event_type.to_string(), payload.to_string(), more))
    }

    #[test]
    fn events_wait_in_order_for_their_type() {
        let store = StateStore::new();
        for (t, p) in [("a", "1"), ("b", "2"), ("a", ""), ("c", "{\"x\":[1]}")] {
            assert!(emit(&store, t, p));
        }
        assert_eq!(take(&store, &[]), None);
        assert_eq!(take(&store, &["a", "c"]), event("a", "1", true));
        assert_eq!(take(&store, &["a", "c"]), event("a", "null", true));
        // A new route doesn't lose what is held.
        store.reset_route_state();
        assert_eq!(take(&store, &["a", "c"]), event("c", "{\"x\":[1]}", false));
        assert_eq!(take(&store, &["a", "c"]), None);
        assert_eq!(take(&store, &["b"]), event("b", "2", false));
        assert_eq!(store.host_events.lock_recover().bytes, 0);
    }

    #[test]
    fn a_bad_event_is_refused() {
        let store = StateStore::new();
        assert!(!emit(&store, "", "1"));
        assert!(!emit(&store, &"t".repeat(257), "1"));
        assert!(!emit(&store, "t", "not json"));
        let text = |len: usize| format!("\"{}\"", "x".repeat(len - 2));
        assert!(emit(&store, "t", &text(SECURITY_SCRIPT_MAX_VALUE_BYTES)));
        assert!(!emit(&store, "t", &text(SECURITY_SCRIPT_MAX_VALUE_BYTES + 1)));
        let nested = |depth: usize| format!("{}{}", "[".repeat(depth), "]".repeat(depth));
        assert!(emit(&store, "t", &nested(16)));
        assert!(!emit(&store, "t", &nested(17)));
        assert!(!emit(&store, "t", &nested(100_000)));
    }

    #[test]
    fn the_oldest_go_when_too_many_wait() {
        let store = StateStore::new();
        for i in 0..70 {
            assert!(emit(&store, "t", &i.to_string()));
        }
        assert_eq!(take(&store, &["t"]), event("t", "6", true));

        let store = StateStore::new();
        for i in 0..6 {
            let big = format!("[{i},\"{}\"]", "x".repeat(200 * 1024));
            assert!(emit(&store, "t", &big));
        }
        let (_, first, _) = take(&store, &["t"]).unwrap();
        assert!(first.starts_with("[1,"), "{}", &first[..8]);
    }

    #[test]
    fn only_the_apps_own_trusted_routes_get_events() {
        let store = StateStore::new();
        store.set_route_trusted(false);
        assert!(emit(&store, "t", "1"));
        assert!(!store.accepts_host_events());
        store.set_route_trusted(true);
        assert!(store.accepts_host_events());
        store.refuse_host_events();
        assert!(!emit(&store, "t", "2"));
        assert!(!store.accepts_host_events());
        assert_eq!(take(&store, &["t"]), None);
    }
}
