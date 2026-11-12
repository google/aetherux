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

//! The web offline options of `aether_app_config.json`, read the same way by
//! the bundler and the server.
//!
//! `offline` (or `web.offline`) is either the app's default route mode as a
//! string (`"eager"` | `"lazy"` | `"none"`) or an object:
//!
//! ```json
//! "offline": { "mode": "eager", "service_worker": true, "pwa": true, "queue": ["/api/todos/*"] }
//! ```
//!
//! - `service_worker`: pages register `/_aether/sw.js?offline=1`, which serves cached pages and
//!   content-hashed assets when the browser starts with no network (a cold tab or a reload while
//!   offline). Without it, offline works within an open tab only (the offline plugin's in-page
//!   cache).
//! - `pwa`: pages link the web app manifest (`/site.webmanifest`) so the app can be installed;
//!   implies `service_worker`, since an installed app is expected to open offline.
//! - `queue`: server-action paths whose requests are kept and sent when the connection returns,
//!   instead of failing while offline (`"/api/todos"`, or `"/api/todos/*"` for every path under
//!   it). Their optimistic edits stay applied meanwhile. List only actions that are idempotent or
//!   whose server honors the `Idempotency-Key` header: a request whose reply never arrived is sent
//!   again (STATE_SEMANTICS.md §6a).

/// Most `queue` entries read; the rest are ignored.
pub const MAX_QUEUE_PATTERNS: usize = 64;

/// The web offline options (see the module docs).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OfflineWebConfig {
    /// Register the offline Service Worker (`/_aether/sw.js?offline=1`).
    pub service_worker: bool,
    /// Link the web app manifest; implies `service_worker`.
    pub pwa: bool,
    /// Server-action path patterns queued while offline (`/a/b`, or `/a/*`).
    pub queue: Vec<String>,
}

/// Whether `pattern` is a usable `queue` entry: an absolute path with at most one `*`, as its
/// last character, and only characters that need no escaping in a page's JSON tag (no query,
/// fragment, whitespace or quotes).
pub fn is_valid_queue_pattern(pattern: &str) -> bool {
    pattern.starts_with('/')
        && !pattern.starts_with("//")
        && pattern.len() <= 256
        && !pattern.trim_end_matches('*').contains('*')
        && pattern.matches('*').count() <= 1
        && pattern.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.' | '~' | '*' | ':' | '@')
        })
}

fn offline_section(config: &serde_json::Value) -> Option<&serde_json::Value> {
    config
        .get("offline")
        .filter(|v| v.is_object())
        .or_else(|| config.pointer("/web/offline").filter(|v| v.is_object()))
}

impl OfflineWebConfig {
    /// Reads the options from a parsed `aether_app_config.json`: the `offline` object, else
    /// `web.offline`. A string (the route mode) or anything else enables nothing. Invalid
    /// `queue` entries are skipped ([`Self::invalid_queue_patterns`] lists them).
    pub fn from_app_config(config: &serde_json::Value) -> Self {
        let Some(section) = offline_section(config) else {
            return Self::default();
        };
        let flag = |key: &str| section.get(key).and_then(|v| v.as_bool()).unwrap_or(false);
        let pwa = flag("pwa");
        let mut queue: Vec<String> = Vec::new();
        for pattern in section.get("queue").and_then(|v| v.as_array()).into_iter().flatten() {
            if queue.len() >= MAX_QUEUE_PATTERNS {
                break;
            }
            if let Some(p) = pattern.as_str().map(str::trim) {
                if is_valid_queue_pattern(p) && !queue.iter().any(|q| q == p) {
                    queue.push(p.to_string());
                }
            }
        }
        Self { service_worker: pwa || flag("service_worker"), pwa, queue }
    }

    /// The `queue` entries [`Self::from_app_config`] skips, for a build warning.
    pub fn invalid_queue_patterns(config: &serde_json::Value) -> Vec<String> {
        offline_section(config)
            .and_then(|s| s.get("queue"))
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
            .filter(|p| !p.as_str().map(str::trim).is_some_and(is_valid_queue_pattern))
            .map(|p| p.to_string())
            .collect()
    }

    /// The app's default offline route mode from an `offline` object (`mode`), when it names
    /// one.
    pub fn mode_from_app_config(config: &serde_json::Value) -> Option<String> {
        config
            .get("offline")
            .and_then(|v| v.get("mode"))
            .or_else(|| config.pointer("/web/offline/mode"))
            .and_then(|v| v.as_str())
            .map(str::to_string)
    }

    /// The JSON full pages carry as the `__AE_OFFLINE_CONFIG__` tag for the offline plugin and
    /// the action queue, or `None` when no option is on (no tag).
    pub fn page_json(&self) -> Option<String> {
        if !self.service_worker && self.queue.is_empty() {
            return None;
        }
        let mut json = format!(r#"{{"service_worker":{},"pwa":{}"#, self.service_worker, self.pwa);
        if !self.queue.is_empty() {
            // Valid patterns are ASCII without quotes or backslashes.
            let quoted: Vec<String> = self.queue.iter().map(|p| format!("\"{p}\"")).collect();
            json.push_str(&format!(r#","queue":[{}]"#, quoted.join(",")));
        }
        json.push('}');
        Some(json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_the_offline_object_or_web_offline() {
        assert_eq!(
            OfflineWebConfig::from_app_config(&json!({"offline": {"service_worker": true}})),
            OfflineWebConfig { service_worker: true, ..Default::default() }
        );
        assert_eq!(
            OfflineWebConfig::from_app_config(&json!({"web": {"offline": {"pwa": true}}})),
            OfflineWebConfig { service_worker: true, pwa: true, ..Default::default() },
            "pwa implies the worker"
        );
        assert_eq!(
            OfflineWebConfig::from_app_config(&json!({"offline": "eager"})),
            OfflineWebConfig::default(),
            "a route mode string enables nothing"
        );
        assert_eq!(OfflineWebConfig::from_app_config(&json!({})), OfflineWebConfig::default());
        assert_eq!(
            OfflineWebConfig::from_app_config(&json!({"offline": {"service_worker": "yes"}})),
            OfflineWebConfig::default(),
            "only booleans count"
        );
    }

    #[test]
    fn reads_only_valid_queue_patterns() {
        let cfg = json!({"offline": {"queue": [
            "/api/todos", "/api/notes/*", "/api/notes/*", "api/relative", "//evil.example/x",
            "/a/*/b", "/q?x=1", "/quote\"", 7, " /api/trimmed "
        ]}});
        let parsed = OfflineWebConfig::from_app_config(&cfg);
        assert_eq!(parsed.queue, vec!["/api/todos", "/api/notes/*", "/api/trimmed"]);
        assert!(!parsed.service_worker, "a queue alone does not register the worker");
        assert_eq!(OfflineWebConfig::invalid_queue_patterns(&cfg).len(), 6);
    }

    #[test]
    fn reads_the_mode_from_the_object() {
        assert_eq!(
            OfflineWebConfig::mode_from_app_config(&json!({"offline": {"mode": "eager"}})),
            Some("eager".to_string())
        );
        assert_eq!(
            OfflineWebConfig::mode_from_app_config(&json!({"web": {"offline": {"mode": "none"}}})),
            Some("none".to_string())
        );
        assert_eq!(OfflineWebConfig::mode_from_app_config(&json!({"offline": "lazy"})), None);
    }

    #[test]
    fn page_json_only_when_an_option_is_on() {
        assert_eq!(OfflineWebConfig::default().page_json(), None);
        assert_eq!(
            OfflineWebConfig { service_worker: true, ..Default::default() }.page_json().as_deref(),
            Some(r#"{"service_worker":true,"pwa":false}"#)
        );
        assert_eq!(
            OfflineWebConfig { service_worker: true, pwa: true, ..Default::default() }
                .page_json()
                .as_deref(),
            Some(r#"{"service_worker":true,"pwa":true}"#)
        );
        assert_eq!(
            OfflineWebConfig { queue: vec!["/api/todos/*".to_string()], ..Default::default() }
                .page_json()
                .as_deref(),
            Some(r#"{"service_worker":false,"pwa":false,"queue":["/api/todos/*"]}"#),
            "a queue alone still emits the tag"
        );
    }
}
