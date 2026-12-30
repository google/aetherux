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

//! An app's policy for routes from origins it does not own: `app_kind` and
//! `sandbox.external_routes` in `aether_app_config.json`.
//!
//! ```json
//! "app_kind": "app",
//! "sandbox": {
//!   "trusted_routes": ["index.tsx"],
//!   "external_routes": { "allow": [], "trust": "untrusted" }
//! }
//! ```
//!
//! - `allow` lists the origins an app may open in-app: `"*"`, an origin
//!   (`"https://partner.example"`, `"http://192.168.1.20:8080"`), a host
//!   wildcard (`"https://*.partner.example"`), or `"local_network"`: any
//!   http(s) origin on this device or the local network (loopback, private
//!   IPv4 ranges including the `100.64.0.0/10` shared range that Tailscale-style
//!   VPNs use, link-local, IPv6 unique-local, and `.local` mDNS names), on any
//!   port. Empty, the default: every other origin opens in the system browser.
//! - `trust` is how much an allowed origin is believed. `"untrusted"`, the default: its routes run
//!   untrusted. `"per_origin"`: each origin's own server decides its routes' trust
//!   (`X-Aether-Trust`), and the host keeps each origin in its own session, apart from the host and
//!   from every other origin. Only a developer host (`"app_kind": "dev_host"`, an app like AetherUX
//!   that opens developers' apps the way Expo Go does) may use it, so an ordinary app cannot turn
//!   it on with one line.
//!
//! Everything defaults closed: a config that says nothing is an ordinary app
//! that opens no foreign origin in-app. A developer host also cannot enable
//! authenticated backends (`auth`) or `media` capabilities.
//!
//! A developer host opens apps *under development*, not deployed ones
//! ([`AppPolicy::requires_dev_server`]): an origin it admits through `"*"`,
//! `"local_network"` or a host wildcard must answer as an `aether dev` server
//! (with an `X-Aether-Token`), or its session is refused. Only loopback and
//! origins the config names one by one are exempt. That keeps a developer host
//! a companion for the developer's own servers rather than a way to distribute
//! production apps around an app store's review, which is what app store
//! policies (and Apple's in particular) require of an app like Expo Go.
//! A store build should also narrow `allow` to `["local_network"]` plus any
//! origins it names: `"store": { "allow": [...] }` inside `external_routes`
//! replaces `allow` when the bundler builds with `--distribution store`
//! ([`Distribution::Store`]), and a store build of a developer host may not
//! allow `"*"` at all.

use serde_json::Value;

/// What kind of app the config describes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AppKind {
    /// An ordinary app, built for its own users.
    #[default]
    App,
    /// A developer host: an app whose purpose is opening other apps' routes.
    DevHost,
}

/// How much an allowed foreign origin's routes are believed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExternalTrust {
    /// Foreign routes run untrusted, whatever their server says.
    #[default]
    Untrusted,
    /// Each origin's server decides its own routes' trust, inside a session
    /// of its own.
    PerOrigin,
}

/// How an app may open a URL from a foreign origin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExternalAccess {
    /// Not in-app: the system browser opens it.
    Refuse,
    /// In-app, untrusted.
    Untrusted,
    /// In-app, in its own session, trusted as its own server says.
    PerOrigin,
}

/// `app_kind` and `sandbox.external_routes`, validated.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppPolicy {
    pub app_kind: AppKind,
    /// `sandbox.external_routes.allow`, each entry validated.
    pub external_allow: Vec<String>,
    pub external_trust: ExternalTrust,
    /// `sandbox.allow_loopback_http`: allow plain `http://` script fetches to
    /// strict loopback hosts (`127.0.0.1`, `localhost`, `::1`) on trusted,
    /// non-MCP-guest routes. Default false.
    pub allow_loopback_http: bool,
}

impl AppPolicy {
    /// Reads and validates the policy from a parsed `aether_app_config.json`, for an ordinary
    /// (not app store) build. See [`AppPolicy::from_config_for`].
    pub fn from_config(config: &Value) -> Result<AppPolicy, String> {
        Self::from_config_for(config, Distribution::Default)
    }

    /// Reads and validates the policy from a parsed `aether_app_config.json` for `distribution`.
    /// Missing keys take their closed defaults; anything malformed, or
    /// `"per_origin"` outside a developer host, is an error naming the key.
    ///
    /// For [`Distribution::Store`], `sandbox.external_routes.store.allow` (when present) replaces
    /// `allow`, and a developer host may not allow `"*"`: a store build opens only the local
    /// network and origins the config names. `store` is validated for every distribution, so a
    /// mistake in it fails the everyday build rather than the release.
    pub fn from_config_for(
        config: &Value,
        distribution: Distribution,
    ) -> Result<AppPolicy, String> {
        let app_kind = match config.get("app_kind") {
            None | Some(Value::Null) => AppKind::App,
            Some(Value::String(s)) if s == "app" => AppKind::App,
            Some(Value::String(s)) if s == "dev_host" => AppKind::DevHost,
            Some(other) => {
                return Err(format!("`app_kind` must be \"app\" or \"dev_host\", not {other}"))
            }
        };
        let external = config.pointer("/sandbox/external_routes");
        let mut external_allow = match external.and_then(|e| e.get("allow")) {
            Some(allow) => parse_allow(allow, "sandbox.external_routes.allow")?,
            None => Vec::new(),
        };
        let store_allow = match external.and_then(|e| e.get("store")) {
            None | Some(Value::Null) => None,
            Some(Value::Object(store)) => {
                if let Some(key) = store.keys().find(|k| k.as_str() != "allow") {
                    return Err(format!(
                        "`sandbox.external_routes.store` may only set `allow`, not `{key}`"
                    ));
                }
                match store.get("allow") {
                    Some(allow) => Some(parse_allow(allow, "sandbox.external_routes.store.allow")?),
                    None => None,
                }
            }
            Some(other) => {
                return Err(format!(
                    "`sandbox.external_routes.store` must be an object such as \
                     {{ \"allow\": [\"local_network\"] }}, not {other}"
                ))
            }
        };
        if distribution == Distribution::Store {
            if let Some(store_allow) = store_allow {
                external_allow = store_allow;
            }
            if app_kind == AppKind::DevHost && external_allow.iter().any(|p| p == "*") {
                return Err(
                    "an app store build (`--distribution store`) of a developer host cannot allow \
                     \"*\": set `sandbox.external_routes.store.allow` to [\"local_network\"] plus \
                     the origins it names, so the store build opens only the developer's own \
                     servers and origins its author vetted"
                        .to_string(),
                );
            }
        }
        let external_trust = match external.and_then(|e| e.get("trust")) {
            None | Some(Value::Null) => ExternalTrust::Untrusted,
            Some(Value::String(s)) if s == "untrusted" => ExternalTrust::Untrusted,
            Some(Value::String(s)) if s == "per_origin" => ExternalTrust::PerOrigin,
            Some(other) => {
                return Err(format!(
                    "`sandbox.external_routes.trust` must be \"untrusted\" or \"per_origin\", not {other}"
                ))
            }
        };
        if external_trust == ExternalTrust::PerOrigin && app_kind != AppKind::DevHost {
            return Err(
                "`sandbox.external_routes.trust: \"per_origin\"` lets other origins' servers decide \
                 their own trust, which only a developer host may do: set `\"app_kind\": \
                 \"dev_host\"` if this app exists to open other developers' apps, or use \
                 \"untrusted\""
                    .to_string(),
            );
        }
        let top_level_auth = crate::auth::parse_app_auth(config)?.mode.is_enabled();
        let endpoints = crate::endpoints::EndpointsConfig::from_app_config(config)
            .map_err(|e| e.to_string())?;
        if app_kind == AppKind::DevHost && (top_level_auth || endpoints.uses_auth()) {
            return Err(
                "`\"app_kind\": \"dev_host\"` cannot use authenticated backends (`auth`): a \
                 developer host opens other origins' apps and must not carry host credentials"
                    .to_string(),
            );
        }
        let media = crate::media::MediaPolicy::from_app_config(config)?;
        if app_kind == AppKind::DevHost && media.is_enabled() {
            return Err("`\"app_kind\": \"dev_host\"` cannot enable `media` (background audio, \
                 picture-in-picture or remote playback): a developer host opens other origins' \
                 apps, which must not keep playing, float over other apps or cast through it"
                .to_string());
        }
        let notifications = crate::notifications::NotificationsPolicy::from_app_config(config)?;
        if app_kind == AppKind::DevHost && notifications.is_enabled() {
            return Err("`\"app_kind\": \"dev_host\"` cannot enable `notifications`: a developer \
                 host opens other origins' apps and must not register host push tokens for them"
                .to_string());
        }
        let allow_loopback_http = match config.pointer("/sandbox/allow_loopback_http") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(b)) => *b,
            Some(other) => {
                return Err(format!(
                    "`sandbox.allow_loopback_http` must be a boolean, not {other}"
                ))
            }
        };
        Ok(AppPolicy { app_kind, external_allow, external_trust, allow_loopback_http })
    }

    /// How this app may open `url`, a URL from an origin it does not own.
    /// Anything that is not an http(s) URL with a host is refused.
    pub fn external_access(&self, url: &str) -> ExternalAccess {
        let Some(origin) = Origin::parse(url) else { return ExternalAccess::Refuse };
        let allowed = self.external_allow.iter().any(|pattern| pattern_matches(pattern, &origin));
        match (allowed, self.external_trust) {
            (false, _) => ExternalAccess::Refuse,
            (true, ExternalTrust::Untrusted) => ExternalAccess::Untrusted,
            (true, ExternalTrust::PerOrigin) => ExternalAccess::PerOrigin,
        }
    }

    /// Whether a developer host may show `url`'s origin only once it answers as an `aether dev`
    /// server (`X-Aether-Token`). True for every origin a developer host opens except loopback
    /// (the developer's own device) and origins an `allow` entry names exactly, which the app's
    /// author vetted one by one. Always false for an ordinary app, which has no sessions.
    pub fn requires_dev_server(&self, url: &str) -> bool {
        if self.app_kind != AppKind::DevHost {
            return false;
        }
        let Some(origin) = Origin::parse(url) else { return true };
        if is_loopback_host(&origin.host) {
            return false;
        }
        !self.external_allow.iter().any(|pattern| {
            pattern != "*"
                && pattern != LOCAL_NETWORK
                && !pattern.contains("://*.")
                && Origin::parse(pattern).is_some_and(|p| p == origin)
        })
    }
}

/// The `allow` entry matching any origin on this device or the local network.
pub const LOCAL_NETWORK: &str = "local_network";

/// Where a build is distributed (`aether_bundler --distribution`), which can narrow the policy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Distribution {
    /// Development, sideloading, the web and every ordinary release: the config as written.
    #[default]
    Default,
    /// An app store build (App Store, TestFlight, Google Play): `external_routes.store` applies,
    /// and a developer host may open only the local network and origins it names.
    Store,
}

impl Distribution {
    /// `"default"` or `"store"`, case-insensitively.
    pub fn parse(value: &str) -> Result<Distribution, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "default" => Ok(Distribution::Default),
            "store" => Ok(Distribution::Store),
            other => Err(format!("distribution must be \"default\" or \"store\", not {other:?}")),
        }
    }
}

/// Parses an `allow` list at config path `key`: validated, trimmed and lowercased.
fn parse_allow(allow: &Value, key: &str) -> Result<Vec<String>, String> {
    let Some(items) = allow.as_array() else {
        return Err(format!("`{key}` must be a list of origins"));
    };
    let mut patterns = Vec::with_capacity(items.len());
    for item in items {
        let Some(pattern) = item.as_str() else {
            return Err(format!("`{key}` entries must be strings, not {item}"));
        };
        validate_origin_pattern(pattern, key)?;
        patterns.push(pattern.trim().to_ascii_lowercase());
    }
    Ok(patterns)
}

/// The host without the brackets an IPv6 literal carries in a URL.
fn bare_host(host: &str) -> &str {
    host.strip_prefix('[').and_then(|h| h.strip_suffix(']')).unwrap_or(host)
}

/// Whether `host` (an origin's host, lowercased) is this device: `localhost`, `127.0.0.0/8` or
/// `::1`.
pub fn is_loopback_host(host: &str) -> bool {
    let host = bare_host(host);
    if host == "localhost" || host.ends_with(".localhost") {
        return true;
    }
    host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// Whether `host` (an origin's host, lowercased) is this device or on the local network:
/// loopback, private IPv4 (`10/8`, `172.16/12`, `192.168/16`), the shared `100.64/10` range
/// (carrier-grade NAT, and the addresses Tailscale-style VPNs give a developer's machines),
/// IPv4 and IPv6 link-local, IPv6 unique-local (`fc00::/7`), or an mDNS `.local` name. Any
/// other DNS name is not, whatever it resolves to.
pub fn is_local_network_host(host: &str) -> bool {
    if is_loopback_host(host) {
        return true;
    }
    let host = bare_host(host);
    match host.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(ip)) => {
            let [a, b, ..] = ip.octets();
            ip.is_private() || ip.is_link_local() || (a == 100 && (64..=127).contains(&b))
        }
        Ok(std::net::IpAddr::V6(ip)) => {
            let first = ip.segments()[0];
            (first & 0xfe00) == 0xfc00 || (first & 0xffc0) == 0xfe80
        }
        Err(_) => host.ends_with(".local") && host.len() > ".local".len(),
    }
}

/// `scheme://host:port` of an http(s) URL, lowercased, with the default port
/// made explicit; `None` for anything else.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Origin {
    scheme: String,
    host: String,
    port: u16,
}

impl Origin {
    pub(crate) fn parse(url: &str) -> Option<Origin> {
        let url = url.trim();
        let (scheme, rest) = url.split_once("://")?;
        let scheme = scheme.to_ascii_lowercase();
        let default_port = match scheme.as_str() {
            "http" => 80,
            "https" => 443,
            _ => return None,
        };
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        if authority.is_empty() || authority.contains('@') {
            return None;
        }
        let (host, port) = match authority.rsplit_once(':') {
            // An IPv6 literal's colons are inside its brackets.
            Some((h, p)) if !p.contains(']') => (h, p.parse::<u16>().ok()?),
            _ => (authority, default_port),
        };
        if host.is_empty() {
            return None;
        }
        Some(Origin { scheme, host: host.to_ascii_lowercase(), port })
    }
}

/// Checks one `allow` entry (at config path `key`): `"*"`, `"local_network"`, or
/// `http(s)://host[:port]` whose host may start with `*.`, with no path, query or credentials.
fn validate_origin_pattern(pattern: &str, key: &str) -> Result<(), String> {
    let p = pattern.trim();
    if p == "*" || p.eq_ignore_ascii_case(LOCAL_NETWORK) {
        return Ok(());
    }
    let invalid = || {
        format!(
            "`{key}` entry {pattern:?} must be \"*\", \"local_network\" or \
             an origin such as \"https://partner.example\" or \"https://*.partner.example\" \
             (scheme and host, no path)"
        )
    };
    let Some((_, rest)) = p.split_once("://") else { return Err(invalid()) };
    if rest.contains(['/', '?', '#', '@']) {
        return Err(invalid());
    }
    let concrete = p.replacen("://*.", "://wildcard.", 1);
    if rest.matches('*').count() > usize::from(rest.starts_with("*.")) {
        return Err(invalid());
    }
    Origin::parse(&concrete).map(|_| ()).ok_or_else(invalid)
}

fn pattern_matches(pattern: &str, origin: &Origin) -> bool {
    if pattern == "*" {
        return true;
    }
    if pattern == LOCAL_NETWORK {
        return is_local_network_host(&origin.host);
    }
    let Some(wildcard) = pattern.split_once("://*.") else {
        return Origin::parse(pattern).is_some_and(|p| &p == origin);
    };
    // `scheme://*.suffix[:port]` matches hosts strictly below `suffix`.
    let Some(base) = Origin::parse(&format!("{}://{}", wildcard.0, wildcard.1)) else {
        return false;
    };
    base.scheme == origin.scheme
        && base.port == origin.port
        && origin.host.len() > base.host.len()
        && origin.host.ends_with(&format!(".{}", base.host))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn policy(config: Value) -> AppPolicy {
        AppPolicy::from_config(&config).unwrap()
    }

    #[test]
    fn a_config_that_says_nothing_opens_no_foreign_origin() {
        let p = policy(json!({ "sandbox": { "trusted_routes": ["index.tsx"] } }));
        assert_eq!(p, AppPolicy::default());
        assert_eq!(p.external_access("https://example.com/a"), ExternalAccess::Refuse);
    }

    #[test]
    fn per_origin_trust_needs_a_developer_host() {
        let err = AppPolicy::from_config(&json!({
            "sandbox": { "external_routes": { "allow": ["*"], "trust": "per_origin" } }
        }))
        .unwrap_err();
        assert!(err.contains("dev_host"), "{err}");

        let p = policy(json!({
            "app_kind": "dev_host",
            "sandbox": { "external_routes": { "allow": ["*"], "trust": "per_origin" } }
        }));
        assert_eq!(p.app_kind, AppKind::DevHost);
        assert_eq!(p.external_access("http://192.168.1.20:8080/x"), ExternalAccess::PerOrigin);
        assert_eq!(p.external_access("javascript:alert(1)"), ExternalAccess::Refuse);
        assert_eq!(p.external_access("http://user@evil.test/"), ExternalAccess::Refuse);
    }

    #[test]
    fn allowed_origins_open_untrusted_by_default() {
        let p = policy(json!({
            "sandbox": { "external_routes": {
                "allow": ["https://*.partner.example", "http://10.0.2.2:8080"]
            } }
        }));
        assert_eq!(p.external_access("https://a.partner.example/x"), ExternalAccess::Untrusted);
        assert_eq!(p.external_access("https://A.B.Partner.Example"), ExternalAccess::Untrusted);
        assert_eq!(p.external_access("https://partner.example/"), ExternalAccess::Refuse);
        assert_eq!(p.external_access("http://a.partner.example/"), ExternalAccess::Refuse);
        assert_eq!(p.external_access("https://evilpartner.example/"), ExternalAccess::Refuse);
        assert_eq!(p.external_access("http://10.0.2.2:8080/index"), ExternalAccess::Untrusted);
        assert_eq!(p.external_access("http://10.0.2.2:8081/index"), ExternalAccess::Refuse);
    }

    #[test]
    fn local_network_admits_this_device_and_the_lan_only() {
        let p = policy(json!({
            "app_kind": "dev_host",
            "sandbox": { "external_routes": { "allow": ["LOCAL_NETWORK"], "trust": "per_origin" } }
        }));
        assert_eq!(p.external_allow, vec![LOCAL_NETWORK.to_string()]);
        for url in [
            "http://localhost:8080/",
            "http://127.0.0.1:3000/app",
            "http://[::1]:3000/",
            "http://10.0.2.2:8080/index",
            "http://172.16.0.4:3000/",
            "http://172.31.255.1/",
            "http://192.168.1.20:3000/app",
            "https://100.64.0.1/",
            "http://100.127.255.254:8080/",
            "http://169.254.10.20/",
            "http://[fd12:3456::1]:8080/",
            "http://[fe80::1]/",
            "http://devbox.local:8080/",
        ] {
            assert_eq!(p.external_access(url), ExternalAccess::PerOrigin, "{url}");
        }
        for url in [
            "https://example.com/",
            "https://apps.example/app",
            "http://8.8.8.8/",
            "http://172.32.0.1/",
            "http://100.128.0.1/",
            "http://[2001:db8::1]/",
            "http://local/",
            "http://.local/",
            "http://192.168.1.20.nip.io/",
            "ftp://192.168.1.20/",
        ] {
            assert_eq!(p.external_access(url), ExternalAccess::Refuse, "{url}");
        }
    }

    #[test]
    fn a_developer_host_opens_only_dev_servers_except_loopback_and_named_origins() {
        let p = policy(json!({
            "app_kind": "dev_host",
            "sandbox": { "external_routes": {
                "allow": ["local_network", "https://aetherux.dev", "https://*.tunnel.example", "*"],
                "trust": "per_origin"
            } }
        }));
        // Admitted by `*`, `local_network` or a wildcard: must answer as a dev server.
        assert!(p.requires_dev_server("http://192.168.1.20:3000/app"));
        assert!(p.requires_dev_server("https://apps.example/app"));
        assert!(p.requires_dev_server("https://abc.tunnel.example/app"));
        assert!(p.requires_dev_server("https://aetherux.dev:8443/docs"), "a different port");
        assert!(p.requires_dev_server("not a url"), "fails closed");
        // Exempt: this device, and the origin the config names exactly.
        assert!(!p.requires_dev_server("http://127.0.0.1:4000/app"));
        assert!(!p.requires_dev_server("http://localhost:4000/app"));
        assert!(!p.requires_dev_server("https://AETHERUX.dev/docs"));
        assert!(!p.requires_dev_server("https://aetherux.dev:443/docs"));
        // An ordinary app has no sessions to gate.
        let app = policy(json!({ "sandbox": { "external_routes": { "allow": ["*"] } } }));
        assert!(!app.requires_dev_server("https://apps.example/app"));
    }

    #[test]
    fn a_store_build_uses_store_allow_and_never_allows_everything_in_a_developer_host() {
        let config = json!({
            "app_kind": "dev_host",
            "sandbox": { "external_routes": {
                "allow": ["*"],
                "trust": "per_origin",
                "store": { "allow": ["local_network", "https://AetherUX.dev", "https://google.github.io"] }
            } }
        });
        // Every other build: the config as written.
        let dev = AppPolicy::from_config(&config).unwrap();
        assert_eq!(dev.external_allow, vec!["*".to_string()]);
        assert_eq!(dev.external_access("https://apps.example/"), ExternalAccess::PerOrigin);

        // A store build: `store.allow` replaces `allow`.
        let store = AppPolicy::from_config_for(&config, Distribution::Store).unwrap();
        assert_eq!(
            store.external_allow,
            vec!["local_network", "https://aetherux.dev", "https://google.github.io"]
        );
        assert_eq!(store.external_trust, ExternalTrust::PerOrigin);
        assert_eq!(store.external_access("http://192.168.1.20:3000/"), ExternalAccess::PerOrigin);
        assert_eq!(
            store.external_access("https://google.github.io/three-live/"),
            ExternalAccess::PerOrigin
        );
        assert_eq!(store.external_access("https://someone.github.io/app/"), ExternalAccess::Refuse);
        assert_eq!(store.external_access("https://apps.example/"), ExternalAccess::Refuse);
        // Named origins may be static sites; the local network must be `aether dev`.
        assert!(!store.requires_dev_server("https://google.github.io/three-live/"));
        assert!(store.requires_dev_server("http://192.168.1.20:3000/"));

        // A developer host's store build may not allow everything, whether or not it says `store`.
        for config in [
            json!({ "app_kind": "dev_host", "sandbox": { "external_routes": { "allow": ["*"] } } }),
            json!({
                "app_kind": "dev_host",
                "sandbox": { "external_routes": { "allow": [], "store": { "allow": ["*"] } } }
            }),
        ] {
            let err = AppPolicy::from_config_for(&config, Distribution::Store).unwrap_err();
            assert!(err.contains("store") && err.contains("\"*\""), "{config}: {err}");
            AppPolicy::from_config(&config).unwrap();
        }

        // An ordinary app's store build keeps its own `allow`.
        let app = json!({ "sandbox": { "external_routes": { "allow": ["*"] } } });
        let app = AppPolicy::from_config_for(&app, Distribution::Store).unwrap();
        assert_eq!(app.external_allow, vec!["*".to_string()]);
    }

    #[test]
    fn store_is_validated_in_every_build() {
        for (config, key) in [
            (json!({ "sandbox": { "external_routes": { "store": ["x"] } } }), "store"),
            (json!({ "sandbox": { "external_routes": { "store": { "trust": "x" } } } }), "trust"),
            (
                json!({ "sandbox": { "external_routes": { "store": { "allow": ["example.com"] } } } }),
                "store.allow",
            ),
        ] {
            let err = AppPolicy::from_config(&config).unwrap_err();
            assert!(err.contains(key), "{config}: {err}");
        }
        assert_eq!(Distribution::parse("STORE"), Ok(Distribution::Store));
        assert_eq!(Distribution::parse("default"), Ok(Distribution::Default));
        assert!(Distribution::parse("play").is_err());
    }

    #[test]
    fn malformed_values_name_the_key() {
        for (config, key) in [
            (json!({ "app_kind": "server" }), "app_kind"),
            (json!({ "sandbox": { "external_routes": { "allow": "*" } } }), "allow"),
            (json!({ "sandbox": { "external_routes": { "allow": ["example.com"] } } }), "allow"),
            (json!({ "sandbox": { "external_routes": { "allow": ["https://x/a"] } } }), "allow"),
            (json!({ "sandbox": { "external_routes": { "allow": ["https://a.*.x"] } } }), "allow"),
            (json!({ "sandbox": { "external_routes": { "trust": "full" } } }), "trust"),
            (json!({ "auth": "oauth" }), "auth"),
            (json!({ "endpoints": { "default": { "auth": "oauth" } } }), "auth"),
            (json!({ "media": { "pip": "yes" } }), "media.pip"),
            (json!({ "sandbox": { "allow_loopback_http": "yes" } }), "allow_loopback_http"),
        ] {
            let err = AppPolicy::from_config(&config).unwrap_err();
            assert!(err.contains(key), "{config}: {err}");
        }
    }

    #[test]
    fn dev_host_refuses_authenticated_backends() {
        for config in [
            json!({ "app_kind": "dev_host", "auth": "cookie" }),
            json!({ "app_kind": "dev_host", "auth": "bearer" }),
            json!({ "app_kind": "dev_host", "auth": true }),
            json!({ "app_kind": "dev_host", "auth": { "mode": "session" } }),
            json!({
                "app_kind": "dev_host",
                "endpoints": { "default": { "auth": "cookie" } }
            }),
            json!({
                "app_kind": "dev_host",
                "endpoints": { "routes": { "/api/account": { "auth": "bearer" } } }
            }),
        ] {
            let err = AppPolicy::from_config(&config).unwrap_err();
            assert!(err.contains("dev_host") && err.contains("auth"), "{config}: {err}");
        }

        // `"auth": "none"` (or absent) is allowed on a dev host, and ordinary apps may use auth.
        policy(json!({
            "app_kind": "dev_host",
            "auth": "none",
            "endpoints": { "default": { "auth": "none" }, "routes": { "/api/*": { "auth": "none" } } }
        }));
        policy(json!({
            "app_kind": "app",
            "auth": "cookie",
            "endpoints": { "routes": { "/api/orders/*": { "auth": "bearer" } } }
        }));
    }

    #[test]
    fn dev_host_refuses_media_capabilities() {
        for media in [
            json!({ "background_audio": true }),
            json!({ "pip": true }),
            json!({ "remote_playback": ["airplay"] }),
        ] {
            let config = json!({ "app_kind": "dev_host", "media": media });
            let err = AppPolicy::from_config(&config).unwrap_err();
            assert!(err.contains("dev_host") && err.contains("media"), "{config}: {err}");
        }
        policy(json!({ "app_kind": "dev_host", "media": { "pip": false } }));
        policy(json!({ "media": { "background_audio": true, "pip": true } }));
    }

    #[test]
    fn allow_loopback_http_defaults_false_and_parses_bool() {
        assert!(!policy(json!({})).allow_loopback_http);
        assert!(!policy(json!({ "sandbox": {} })).allow_loopback_http);
        assert!(!policy(json!({ "sandbox": { "allow_loopback_http": null } })).allow_loopback_http);
        assert!(!policy(json!({ "sandbox": { "allow_loopback_http": false } })).allow_loopback_http);
        assert!(policy(json!({ "sandbox": { "allow_loopback_http": true } })).allow_loopback_http);
    }
}
