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

//! An MCP App resource's `_meta.ui` (SEP-1865), sanitized, and the
//! `Content-Security-Policy` the proxy serves the resource under.
//!
//! The resource is third-party content, so nothing it declares reaches a
//! header verbatim: every CSP domain is re-checked against a strict host-source
//! grammar, and tokens that fail (keywords such as `'unsafe-eval'`, bare `*`,
//! `data:`, anything with `;`, `,`, quotes, spaces or control characters) are
//! dropped rather than repaired.

use serde_json::{json, Value};

/// Most domains kept per CSP list.
const MAX_DOMAINS_PER_LIST: usize = 32;
/// Longest domain token kept.
const MAX_DOMAIN_LEN: usize = 255;

/// The `_meta.ui.permissions` an MCP App may request.
pub const KNOWN_PERMISSIONS: &[&str] = &["camera", "microphone", "geolocation", "clipboardWrite"];

/// `_meta.ui`, sanitized.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UiMeta {
    pub connect_domains: Vec<String>,
    pub resource_domains: Vec<String>,
    pub frame_domains: Vec<String>,
    pub base_uri_domains: Vec<String>,
    /// Requested permissions, filtered to [`KNOWN_PERMISSIONS`]. The host only
    /// grants them to trusted embeds.
    pub permissions: Vec<String>,
    pub prefers_border: Option<bool>,
    /// `_meta.ui.domain`, when it is a plain host-source.
    pub domain: Option<String>,
}

impl UiMeta {
    /// Reads `_meta.ui` (the object under `ui`). Anything not understood is
    /// dropped.
    pub fn from_ui_value(ui: Option<&Value>) -> UiMeta {
        let Some(ui) = ui.and_then(Value::as_object) else {
            return UiMeta::default();
        };
        let csp = ui.get("csp");
        let list = |key: &str| sanitize_domains(csp.and_then(|c| c.get(key)));
        let mut permissions: Vec<String> = Vec::new();
        let mut push_permission = |name: &str| {
            if KNOWN_PERMISSIONS.contains(&name) && !permissions.iter().any(|p| p == name) {
                permissions.push(name.to_string());
            }
        };
        match ui.get("permissions") {
            // `["camera", ...]` (the layout schema) ...
            Some(Value::Array(items)) => {
                items.iter().filter_map(Value::as_str).for_each(&mut push_permission)
            }
            // ... or `{ "camera": {}, ... }` (SEP-1865).
            Some(Value::Object(map)) => map.keys().for_each(|k| push_permission(k)),
            _ => {}
        }
        UiMeta {
            connect_domains: list("connectDomains"),
            resource_domains: list("resourceDomains"),
            frame_domains: list("frameDomains"),
            base_uri_domains: list("baseUriDomains"),
            permissions,
            prefers_border: ui.get("prefersBorder").and_then(Value::as_bool),
            domain: ui
                .get("domain")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|d| is_safe_domain_token(d))
                .map(str::to_string),
        }
    }

    /// Reads a compiled screen's `McpAppMeta` (`UIScreen.mcp_app_meta`) with
    /// the same host-source and permission sanitizers as [`Self::from_ui_value`].
    pub fn from_proto_meta(meta: layout_rust_proto::McpAppMetaView<'_>) -> UiMeta {
        let list = |items: protobuf::RepeatedView<'_, protobuf::ProtoString>| {
            let mut out: Vec<String> = Vec::new();
            for item in items {
                let Ok(s) = item.to_str() else { continue };
                let token = s.trim();
                if is_safe_domain_token(token) && !out.iter().any(|d| d == token) {
                    out.push(token.to_string());
                    if out.len() == MAX_DOMAINS_PER_LIST {
                        break;
                    }
                }
            }
            out
        };
        let mut permissions: Vec<String> = Vec::new();
        for item in meta.permissions() {
            let Ok(s) = item.to_str() else { continue };
            let name = s.trim();
            if KNOWN_PERMISSIONS.contains(&name) && !permissions.iter().any(|p| p == name) {
                permissions.push(name.to_string());
            }
        }
        UiMeta {
            connect_domains: list(meta.csp_connect_domains()),
            resource_domains: list(meta.csp_resource_domains()),
            frame_domains: list(meta.csp_frame_domains()),
            base_uri_domains: list(meta.csp_base_uri_domains()),
            permissions,
            prefers_border: meta.has_prefers_border().then(|| meta.prefers_border()),
            domain: meta
                .domain()
                .to_str()
                .ok()
                .map(str::trim)
                .filter(|d| !d.is_empty() && is_safe_domain_token(d))
                .map(str::to_string),
        }
    }

    /// The `meta` object of the resolve response (contract C2).
    pub fn to_json(&self) -> Value {
        json!({
            "csp": {
                "connectDomains": self.connect_domains,
                "resourceDomains": self.resource_domains,
                "frameDomains": self.frame_domains,
                "baseUriDomains": self.base_uri_domains,
            },
            "permissions": self.permissions,
            "prefersBorder": self.prefers_border,
            "domain": self.domain,
        })
    }

    /// The document `Content-Security-Policy` for the resource. Baseline
    /// `default-src 'none'` (`worker-src 'self' blob:` for isolated sandbox
    /// workers); empty lists become `'none'`. `sandbox allow-scripts` keeps the
    /// document in an opaque origin even when it is opened directly rather than
    /// in the host's sandboxed frame, so third-party HTML never runs with the
    /// app origin's privileges.
    pub fn content_security_policy(&self) -> String {
        fn sources(prefix: &[&str], domains: &[String]) -> String {
            let mut parts: Vec<&str> = prefix.to_vec();
            parts.extend(domains.iter().map(String::as_str));
            if parts.is_empty() {
                "'none'".to_string()
            } else {
                parts.join(" ")
            }
        }
        let res = &self.resource_domains;
        [
            "default-src 'none'".to_string(),
            format!("script-src {}", sources(&["'unsafe-inline'"], res)),
            format!("style-src {}", sources(&["'unsafe-inline'"], res)),
            format!("img-src {}", sources(&["data:"], res)),
            format!("font-src {}", sources(&[], res)),
            format!("media-src {}", sources(&[], res)),
            format!("connect-src {}", sources(&[], &self.connect_domains)),
            format!("frame-src {}", sources(&[], &self.frame_domains)),
            "worker-src 'self' blob:".to_string(),
            format!("base-uri {}", sources(&[], &self.base_uri_domains)),
            "frame-ancestors 'self'".to_string(),
            "sandbox allow-scripts".to_string(),
        ]
        .join("; ")
    }
}

/// Reads a CSP domain list, keeping only safe, distinct tokens.
fn sanitize_domains(value: Option<&Value>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let Some(items) = value.and_then(Value::as_array) else {
        return out;
    };
    for item in items {
        let Some(token) = item.as_str().map(str::trim) else {
            continue;
        };
        if is_safe_domain_token(token) && !out.iter().any(|d| d == token) {
            out.push(token.to_string());
            if out.len() == MAX_DOMAINS_PER_LIST {
                break;
            }
        }
    }
    out
}

/// Whether `token` is a CSP host-source safe to place in a header:
/// `[scheme://]host[:port][/path]` with scheme `http`, `https`, `ws` or `wss`,
/// a host of DNS labels (optionally starting with `*.`) or a bracketed IPv6
/// literal, a numeric (or `*`) port, and a path of unreserved characters. No
/// keyword, scheme-only source, bare `*`, separator, quote or whitespace.
pub fn is_safe_domain_token(token: &str) -> bool {
    if token.is_empty() || token.len() > MAX_DOMAIN_LEN || !token.is_ascii() {
        return false;
    }
    let rest = match token.split_once("://") {
        Some((scheme, rest)) => {
            if !matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https" | "ws" | "wss") {
                return false;
            }
            rest
        }
        None => token,
    };
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    if !path.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._~/%".contains(&b)) {
        return false;
    }
    let (host, port) = if let Some(v6) = authority.strip_prefix('[') {
        let Some((addr, after)) = v6.split_once(']') else {
            return false;
        };
        if addr.is_empty() || !addr.bytes().all(|b| b.is_ascii_hexdigit() || b == b':' || b == b'.')
        {
            return false;
        }
        match after {
            "" => ("[v6]", None),
            p => match p.strip_prefix(':') {
                Some(port) => ("[v6]", Some(port)),
                None => return false,
            },
        }
    } else {
        match authority.split_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (authority, None),
        }
    };
    if let Some(port) = port {
        if !(port == "*"
            || (!port.is_empty() && port.len() <= 5 && port.bytes().all(|b| b.is_ascii_digit())))
        {
            return false;
        }
    }
    if host == "[v6]" {
        return true;
    }
    let labels = host.strip_prefix("*.").unwrap_or(host);
    !labels.is_empty()
        && labels.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                && !label.starts_with('-')
                && !label.ends_with('-')
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn domain_tokens() {
        for ok in [
            "https://cdn.example.com",
            "https://*.example.com",
            "cdn.example.com",
            "*.example.com",
            "wss://live.example.com:8443",
            "http://localhost:3000",
            "https://example.com/assets/v1/",
            "https://example.com:*",
            "https://[::1]:8080",
            "https://EXAMPLE.com",
        ] {
            assert!(is_safe_domain_token(ok), "{ok}");
        }
        for bad in [
            "",
            "*",
            "'self'",
            "'unsafe-eval'",
            "'none'",
            "data:",
            "https:",
            "blob:",
            "javascript://x",
            "https://a.com; script-src *",
            "https://a.com,https://b.com",
            "https://a.com https://b.com",
            "https://a.com\r\nSet-Cookie: x=1",
            "https://a.com\n",
            "https://a\".com",
            "https://*",
            "https://a.*.com",
            "https://-a.com",
            "https://a..com",
            "https://a.com:99999x",
            "https://a.com:",
            "https://a.com/'x",
            "https://[::1",
            "https://ex\u{e4}mple.com",
            "ftp://a.com",
        ] {
            assert!(!is_safe_domain_token(bad), "{bad:?}");
        }
    }

    #[test]
    fn meta_is_sanitized_and_deduplicated() {
        let ui = json!({
            "csp": {
                "connectDomains": ["https://api.example.com", "https://api.example.com", "'unsafe-eval'"],
                "resourceDomains": ["https://cdn.example.com", 7, "https://x.com; report-uri /x"],
                "frameDomains": "https://not-a-list.example",
                "baseUriDomains": ["https://base.example.com"]
            },
            "permissions": ["camera", "camera", "usb", "clipboardWrite"],
            "prefersBorder": false,
            "domain": "a.example.com; x"
        });
        let meta = UiMeta::from_ui_value(Some(&ui));
        assert_eq!(meta.connect_domains, vec!["https://api.example.com"]);
        assert_eq!(meta.resource_domains, vec!["https://cdn.example.com"]);
        assert!(meta.frame_domains.is_empty());
        assert_eq!(meta.base_uri_domains, vec!["https://base.example.com"]);
        assert_eq!(meta.permissions, vec!["camera", "clipboardWrite"]);
        assert_eq!(meta.prefers_border, Some(false));
        assert_eq!(meta.domain, None);

        let object_permissions =
            UiMeta::from_ui_value(Some(&json!({ "permissions": { "geolocation": {}, "x": {} } })));
        assert_eq!(object_permissions.permissions, vec!["geolocation"]);
        assert_eq!(UiMeta::from_ui_value(None), UiMeta::default());
        assert_eq!(UiMeta::from_ui_value(Some(&json!("x"))), UiMeta::default());
    }

    #[test]
    fn domain_lists_are_capped() {
        let many: Vec<String> = (0..100).map(|i| format!("https://d{i}.example.com")).collect();
        let meta = UiMeta::from_ui_value(Some(&json!({ "csp": { "connectDomains": many } })));
        assert_eq!(meta.connect_domains.len(), MAX_DOMAINS_PER_LIST);
    }

    #[test]
    fn json_shape_matches_the_contract() {
        assert_eq!(
            UiMeta::default().to_json(),
            json!({
                "csp": { "connectDomains": [], "resourceDomains": [], "frameDomains": [], "baseUriDomains": [] },
                "permissions": [],
                "prefersBorder": null,
                "domain": null
            })
        );
    }

    #[test]
    fn empty_meta_policy_denies_everything_but_inline_code() {
        assert_eq!(
            UiMeta::default().content_security_policy(),
            "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; \
             img-src data:; font-src 'none'; media-src 'none'; connect-src 'none'; \
             frame-src 'none'; worker-src 'self' blob:; base-uri 'none'; frame-ancestors 'self'; \
             sandbox allow-scripts"
        );
    }

    #[test]
    fn policy_lists_declared_domains() {
        let meta = UiMeta {
            connect_domains: vec!["https://api.example.com".into()],
            resource_domains: vec!["https://cdn.example.com".into()],
            frame_domains: vec!["https://maps.example.com".into()],
            base_uri_domains: vec!["https://base.example.com".into()],
            ..UiMeta::default()
        };
        let csp = meta.content_security_policy();
        for directive in [
            "script-src 'unsafe-inline' https://cdn.example.com",
            "style-src 'unsafe-inline' https://cdn.example.com",
            "img-src data: https://cdn.example.com",
            "font-src https://cdn.example.com",
            "media-src https://cdn.example.com",
            "connect-src https://api.example.com",
            "frame-src https://maps.example.com",
            "base-uri https://base.example.com",
        ] {
            assert!(csp.contains(directive), "{directive} in {csp}");
        }
        assert!(axum::http::HeaderValue::from_str(&csp).is_ok());
    }
}
