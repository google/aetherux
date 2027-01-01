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

// client/web/ssr/src/native_views.rs
// Native View Template Registry and React Bridge integration for AetherUX

use std::collections::HashMap;
use std::path::PathBuf;

/// Fills a native view's `web.html` template in one pass over the template:
/// each `${key}` or `${key||default}` becomes the key's value, or its
/// default (else nothing) when the key is absent. Inserted values are never
/// scanned again, so a value that itself contains `${...}` (a prop bound to
/// user text) is emitted as written: it cannot pull in another prop's value
/// (the unescaped `fallback` markup included) or substitute itself forever.
pub fn substitute_native_view_template(template: &str, attrs: &HashMap<String, String>) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find('}') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let tag = &after[..end];
        let (key, default) = match tag.find("||") {
            Some(pipe) => (&tag[..pipe], &tag[pipe + 2..]),
            None => (tag, ""),
        };
        out.push_str(attrs.get(key).map_or(default, String::as_str));
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

#[derive(Clone, Debug)]
pub struct NativeViewTemplate {
    pub name: String,
    pub template_content: String,
    pub companion_style: Option<String>,
    pub companion_script: Option<String>,
}

static NATIVE_VIEW_TEMPLATES: std::sync::RwLock<Option<HashMap<String, NativeViewTemplate>>> =
    std::sync::RwLock::new(None);

static NEGATIVE_NATIVE_VIEW_CACHE: std::sync::RwLock<Option<std::collections::HashSet<String>>> =
    std::sync::RwLock::new(None);

/// A package's `web.html` without its leading comments (the license header): only the markup
/// is the view.
fn template_markup(content: &str) -> &str {
    let mut rest = content.trim_start();
    while let Some(after) = rest.strip_prefix("<!--") {
        match after.find("-->") {
            Some(end) => rest = after[end + 3..].trim_start(),
            None => break,
        }
    }
    rest
}

pub fn register_native_view_template(
    name: &str,
    content: &str,
    companion_style: Option<&str>,
    companion_script: Option<&str>,
) {
    if let Ok(mut neg) = NEGATIVE_NATIVE_VIEW_CACHE.write() {
        if let Some(ref mut set) = *neg {
            set.remove(name);
        }
    }
    if let Ok(mut lock) = NATIVE_VIEW_TEMPLATES.write() {
        if lock.is_none() {
            *lock = Some(HashMap::new());
        }
        if let Some(ref mut map) = *lock {
            map.insert(
                name.to_string(),
                NativeViewTemplate {
                    name: name.to_string(),
                    template_content: template_markup(content).to_string(),
                    companion_style: companion_style.map(|s| s.to_string()),
                    companion_script: companion_script.map(|s| s.to_string()),
                },
            );
        }
    }
}

pub fn clear_native_view_templates() {
    if let Ok(mut policy) = UNTRUSTED_POLICY_CACHE.write() {
        *policy = None;
    }
    if let Ok(mut cap_cache) = CAPABILITY_POLICY_CACHE.write() {
        *cap_cache = None;
    }
    if let Ok(mut neg) = NEGATIVE_NATIVE_VIEW_CACHE.write() {
        *neg = None;
    }
    if let Ok(mut lock) = NATIVE_VIEW_TEMPLATES.write() {
        *lock = Some(HashMap::new());
    }
}

pub fn set_native_view_templates(templates: HashMap<String, NativeViewTemplate>) {
    if let Ok(mut neg) = NEGATIVE_NATIVE_VIEW_CACHE.write() {
        *neg = None;
    }
    if let Ok(mut lock) = NATIVE_VIEW_TEMPLATES.write() {
        *lock = Some(templates);
    }
}

/// The manifest of the first-party native view package exporting `component`
/// (embedded from `native_views/<package>/aether_native_view.json`, native_views/README.md).
fn first_party_manifest(component: &str) -> Option<serde_json::Value> {
    aether_native_view_registry::by_component(component).map(|p| p.manifest().clone())
}

/// The web template of the first-party native view package exporting
/// `component`, for SSR without a staged `dist/native_views/`.
fn first_party_web_template(aether_root: &std::path::Path, component: &str) -> Option<PathBuf> {
    let package = aether_native_view_registry::by_component(component)?;
    let entry_rel = package.manifest().pointer("/web/entry").and_then(|e| e.as_str())?;
    if !entry_rel.ends_with(".html") {
        return None;
    }
    Some(aether_root.join("native_views").join(package.dir()).join(entry_rel))
}

/// A native view prop's declared type (manifest `props`, native_views/README.md §2),
/// as far as a compiler can check a static attribute against it.
#[derive(Clone, Debug, PartialEq)]
pub enum NativeViewPropType {
    String,
    Number,
    Integer,
    Boolean,
    Enum(Vec<String>),
    /// `image`, `list`, `object`, `any`: not checked from a static attribute.
    Other,
}

/// The typed surface of a native view package: what its manifest declares.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeViewSchema {
    /// The package name, e.g. `@aether/lottie`.
    pub package: String,
    pub props: HashMap<String, NativeViewPropType>,
    /// Event (action trigger) names, e.g. `onLoad`.
    pub events: Vec<String>,
    /// Whether the view is driven by the shared playback model (manifest
    /// `playback`, native_views/README.md §6.4): pages that render it load the
    /// runtime's `playback` plugin.
    pub playback: bool,
    /// Whether the view is a media element (manifest `media`, native_views/README.md
    /// §6.5): it takes media commands and joins media sessions like `<Video>`.
    pub media: bool,
    /// Whether the view is a container native view (manifest `children`, Contract 4,
    /// native_views/README.md §6.6): accepts authored JSX children alongside an
    /// optional `fallback` prop.
    pub children: bool,
    /// Whether the manifest declares a `web` implementation block.
    pub has_web: bool,
    /// Whether `web.csp.script-src` declares `'wasm-unsafe-eval'` (e.g. an
    /// embedded WebAssembly decoder). Only this exact token is honored; JS
    /// `'unsafe-eval'`, `'unsafe-inline'`, and `'strict-dynamic'` are ignored.
    pub wasm_unsafe_eval: bool,
}

impl NativeViewSchema {
    pub fn from_manifest(manifest: &serde_json::Value) -> Option<Self> {
        let package = manifest.get("name")?.as_str()?.to_string();
        let mut props = HashMap::new();
        if let Some(obj) = manifest.get("props").and_then(|p| p.as_object()) {
            for (name, spec) in obj {
                let ty = match spec.get("type").and_then(|t| t.as_str()).unwrap_or("") {
                    "string" => NativeViewPropType::String,
                    "number" => NativeViewPropType::Number,
                    "integer" => NativeViewPropType::Integer,
                    "boolean" => NativeViewPropType::Boolean,
                    "enum" => NativeViewPropType::Enum(
                        spec.get("values")
                            .and_then(|v| v.as_array())
                            .map(|a| {
                                a.iter().filter_map(|v| v.as_str().map(String::from)).collect()
                            })
                            .unwrap_or_default(),
                    ),
                    _ => NativeViewPropType::Other,
                };
                props.insert(name.clone(), ty);
            }
        }
        let mut events: Vec<String> = manifest
            .get("events")
            .and_then(|e| e.as_object())
            .map(|o| o.keys().cloned().collect())
            .unwrap_or_default();
        events.sort();
        let playback = manifest.get("playback").and_then(|p| p.as_bool()).unwrap_or(false);
        let media = manifest.get("media").and_then(|p| p.as_bool()).unwrap_or(false);
        let children = manifest.get("children").and_then(|p| p.as_bool()).unwrap_or(false);
        let has_web = manifest.get("web").is_some_and(|w| w.is_object());
        let wasm_unsafe_eval = manifest
            .get("web")
            .and_then(|w| w.get("csp"))
            .and_then(|c| c.get("script-src"))
            .and_then(|s| s.as_array())
            .is_some_and(|arr| arr.iter().any(|v| v.as_str() == Some("'wasm-unsafe-eval'")));
        Some(Self { package, props, events, playback, media, children, has_web, wasm_unsafe_eval })
    }
}

static SCHEMA_CACHE: std::sync::RwLock<
    Option<HashMap<String, Option<std::sync::Arc<NativeViewSchema>>>>,
> = std::sync::RwLock::new(None);

/// Pins `component`'s schema from a manifest (tests, and hosts that resolved
/// the app's packages themselves).
pub fn register_native_view_schema(component: &str, manifest: &serde_json::Value) {
    let schema = NativeViewSchema::from_manifest(manifest).map(std::sync::Arc::new);
    if let Ok(mut lock) = SCHEMA_CACHE.write() {
        lock.get_or_insert_with(HashMap::new).insert(component.to_string(), schema);
    }
}

/// The schema of the package exporting `component`: a first-party package,
/// or a local package folder with a manifest (`src/native_views/<component>/`).
/// `None` for a view without a manifest (an implicit package): nothing to
/// check it against.
pub fn native_view_schema(component: &str) -> Option<std::sync::Arc<NativeViewSchema>> {
    if let Ok(guard) = SCHEMA_CACHE.read() {
        if let Some(entry) = guard.as_ref().and_then(|m| m.get(component)) {
            return entry.clone();
        }
    }
    let aether_root = std::env::var("AETHER_ROOT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::path::PathBuf::from("."));
    let manifest = first_party_manifest(component).or_else(|| {
        ["src/native_views", "apps/aetherux/src/native_views"].iter().find_map(|dir| {
            let path = aether_root.join(dir).join(component).join("aether_native_view.json");
            let text = std::fs::read_to_string(path).ok()?;
            serde_json::from_str::<serde_json::Value>(&text).ok()
        })
    });
    let schema = manifest
        .as_ref()
        .and_then(NativeViewSchema::from_manifest)
        .or_else(|| schema_from_lockfile_or_stamp(&aether_root, component))
        .map(std::sync::Arc::new);
    if let Ok(mut lock) = SCHEMA_CACHE.write() {
        lock.get_or_insert_with(HashMap::new).insert(component.to_string(), schema.clone());
    }
    schema
}

/// Synthesizes minimal schema metadata (`children`, `has_web`) for third-party,
/// path/git/npm, or `dist/`-only Contract 4 packages recorded in `aether.lock.json`
/// or `dist/native_views/native_views.json`.
fn schema_from_lockfile_or_stamp(
    aether_root: &std::path::Path,
    component: &str,
) -> Option<NativeViewSchema> {
    let mut dirs: Vec<PathBuf> = vec![aether_root.to_path_buf()];
    dirs.extend(
        ["AETHER_PROJECT_ROOT", "AETHER_DIST_DIR"]
            .iter()
            .filter_map(|name| std::env::var(name).ok())
            .map(PathBuf::from),
    );
    for dir in &dirs {
        for sub in ["", "dist", "dist/native_views"] {
            let lock_path = dir.join(sub).join("aether.lock.json");
            if let Ok(text) = std::fs::read_to_string(&lock_path) {
                if let Ok(lock) = serde_json::from_str::<serde_json::Value>(&text) {
                    if let Some(pkgs) = lock.get("packages").and_then(|p| p.as_object()) {
                        for (pkg_name, entry) in pkgs {
                            if entry.get("component").and_then(|c| c.as_str()) == Some(component) {
                                let children = entry
                                    .get("children")
                                    .and_then(|v| v.as_bool())
                                    .unwrap_or(false);
                                let has_web = entry
                                    .get("platforms")
                                    .and_then(|v| v.as_array())
                                    .is_some_and(|arr| arr.iter().any(|p| p.as_str() == Some("web")));
                                return Some(NativeViewSchema {
                                    package: pkg_name.clone(),
                                    props: HashMap::new(),
                                    events: Vec::new(),
                                    playback: false,
                                    media: false,
                                    children,
                                    has_web,
                                    wasm_unsafe_eval: false,
                                });
                            }
                        }
                    }
                }
            }
            let stamp_path = dir.join(sub).join("native_views.json");
            if let Ok(text) = std::fs::read_to_string(&stamp_path) {
                if let Ok(stamp) = serde_json::from_str::<serde_json::Value>(&text) {
                    let is_container = stamp
                        .get("children_components")
                        .and_then(|v| v.as_array())
                        .is_some_and(|arr| arr.iter().any(|c| c.as_str() == Some(component)));
                    if is_container {
                        return Some(NativeViewSchema {
                            package: component.to_string(),
                            props: HashMap::new(),
                            events: Vec::new(),
                            playback: false,
                            media: false,
                            children: true,
                            has_web: true,
                            wasm_unsafe_eval: false,
                        });
                    }
                }
            }
        }
    }
    None
}

/// Capabilities whose untrusted grant beyond a package's default requires a
/// concrete origin allowlist (`"origins": ["https://...", ...]`).
pub const ORIGIN_REQUIRED_CAPABILITIES: &[&str] = &["camera", "microphone", "network"];

/// What a single capability gates in a native view package manifest.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NativeViewCapabilityDef {
    pub props: Vec<String>,
    pub events: Vec<String>,
    pub schemes: Vec<String>,
}

/// Resolved capability-based security policy for a native view component.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NativeViewCapabilityPolicy {
    pub package: String,
    pub component: String,
    pub capabilities: std::collections::BTreeMap<String, NativeViewCapabilityDef>,
    pub untrusted_allow: std::collections::BTreeSet<String>,
    pub untrusted_origins: Vec<String>,
    pub network_schemes: Vec<String>,
    pub untrusted_blocked: bool,
}

/// Canonicalizes a prop/attribute name (`geminiLiveUrl`, `gemini-live-url`,
/// `data-gemini-live-url`, `geminiliveurl`) to one comparison key.
pub fn normalize_native_view_prop_key(raw: &str) -> String {
    let trimmed = raw.trim();
    let without_data = if trimmed.len() >= 5 && trimmed[..5].eq_ignore_ascii_case("data-") {
        &trimmed[5..]
    } else {
        trimmed
    };
    without_data
        .chars()
        .filter(|c| *c != '-' && *c != '_')
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Canonicalizes an event trigger or attribute (`onTranscript`, `ae-on-transcript`)
/// to one comparison key.
pub fn normalize_native_view_event_key(raw: &str) -> String {
    let trimmed = raw.trim();
    let without_ae = if trimmed.len() >= 3 && trimmed[..3].eq_ignore_ascii_case("ae-") {
        &trimmed[3..]
    } else {
        trimmed
    };
    without_ae.chars().filter(|c| *c != '-' && *c != '_').map(|c| c.to_ascii_lowercase()).collect()
}

/// Attributes reserved for Aether's capability plumbing that user markup may
/// never set directly.
pub fn is_reserved_capability_attr(raw: &str) -> bool {
    matches!(
        normalize_native_view_prop_key(raw).as_str(),
        "capabilities" | "aecapabilities" | "allowclientscripts"
    )
}

/// Validates a concrete origin entry (`scheme://host[:port]`, no path or `*`).
pub fn normalize_concrete_origin(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.contains('*') {
        return Err(format!("origin {raw:?} cannot contain '*' wildcards"));
    }
    let Some((scheme_raw, rest)) = trimmed.split_once("://") else {
        return Err(format!("origin {raw:?} must include scheme://host"));
    };
    if rest.is_empty() || rest.contains(['/', '?', '#', '@']) {
        return Err(format!("origin {raw:?} must include only scheme and host[:port]"));
    }
    parse_scheme_and_authority(scheme_raw, rest)
        .ok_or_else(|| format!("origin {raw:?} is not a valid http(s)/ws(s) origin"))
}

/// Extracts `scheme://host[:port]` (with default ports stripped) from a full URL.
pub fn origin_of_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let (scheme_raw, rest) = trimmed.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    parse_scheme_and_authority(scheme_raw, authority)
}

fn parse_scheme_and_authority(scheme_raw: &str, authority: &str) -> Option<String> {
    let scheme = scheme_raw.to_ascii_lowercase();
    let default_port: u16 = match scheme.as_str() {
        "https" | "wss" => 443,
        "http" | "ws" => 80,
        _ => return None,
    };
    let (host_raw, port_opt) = if authority.starts_with('[') {
        let end = authority.find(']')?;
        let h = &authority[..=end];
        let tail = &authority[end + 1..];
        let port = if tail.is_empty() {
            None
        } else if let Some(p) = tail.strip_prefix(':') {
            Some(p.parse::<u16>().ok().filter(|v| *v > 0)?)
        } else {
            return None;
        };
        (h, port)
    } else if let Some((h, p)) = authority.rsplit_once(':') {
        (h, Some(p.parse::<u16>().ok().filter(|v| *v > 0)?))
    } else {
        (authority, None)
    };
    if host_raw.is_empty() {
        return None;
    }
    let host = host_raw.to_ascii_lowercase();
    match port_opt {
        Some(port) if port != default_port => Some(format!("{scheme}://{host}:{port}")),
        _ => Some(format!("{scheme}://{host}")),
    }
}

/// Whether `raw` is a non-local URL (anything with a network/unknown scheme or
/// protocol-relative `//`; local relative paths and `data:`/`blob:`/`asset:`/`file:` return false).
pub fn is_network_or_external_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.starts_with("//") {
        return true;
    }
    let before_slash = trimmed.split(['/', '?', '#']).next().unwrap_or("");
    let Some((scheme_raw, _)) = before_slash.split_once(':') else {
        return false;
    };
    if scheme_raw.is_empty()
        || !scheme_raw.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
    {
        return false;
    }
    let scheme = scheme_raw.to_ascii_lowercase();
    !matches!(scheme.as_str(), "data" | "blob" | "asset" | "file" | "content" | "android.resource")
}

impl NativeViewCapabilityPolicy {
    pub fn from_manifest(manifest: &serde_json::Value) -> Option<Self> {
        let package = manifest.get("name")?.as_str()?.to_string();
        let component = manifest.get("component")?.as_str()?.to_string();
        let mut capabilities = std::collections::BTreeMap::new();
        if let Some(caps_obj) = manifest.get("capabilities").and_then(|v| v.as_object()) {
            for (cap_name, spec) in caps_obj {
                let props = spec
                    .get("props")
                    .and_then(|v| v.as_array())
                    .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                    .unwrap_or_default();
                let events = spec
                    .get("events")
                    .and_then(|v| v.as_array())
                    .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                    .unwrap_or_default();
                let schemes = spec
                    .get("schemes")
                    .and_then(|v| v.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str().map(|s| s.to_ascii_lowercase()))
                            .collect()
                    })
                    .unwrap_or_default();
                capabilities
                    .insert(cap_name.clone(), NativeViewCapabilityDef { props, events, schemes });
            }
        }
        let network_schemes: Vec<String> = capabilities
            .get("network")
            .filter(|d| !d.schemes.is_empty())
            .map(|d| d.schemes.clone())
            .or_else(|| {
                manifest.pointer("/security/network").and_then(|v| v.as_array()).map(|a| {
                    a.iter().filter_map(|x| x.as_str().map(|s| s.to_ascii_lowercase())).collect()
                })
            })
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| vec!["https".to_string()]);

        let security = manifest.get("security");
        let (untrusted_allow, untrusted_blocked) = if let Some(allow_arr) =
            security.and_then(|s| s.pointer("/untrusted/allow")).and_then(|v| v.as_array())
        {
            let allow: std::collections::BTreeSet<String> =
                allow_arr.iter().filter_map(|x| x.as_str().map(String::from)).collect();
            let mut blocked =
                security.and_then(|s| s.get("untrusted_routes")).and_then(|v| v.as_str())
                    == Some("blocked");
            if !blocked
                && capabilities.len() == 1
                && capabilities.get("network").is_some_and(|n| n.props.is_empty())
                && !allow.contains("network")
            {
                blocked = true;
            }
            (allow, blocked)
        } else if security
            .and_then(|s| s.get("untrusted_routes"))
            .and_then(|v| v.as_str())
            .unwrap_or("blocked")
            == "allowed"
        {
            (capabilities.keys().cloned().collect(), false)
        } else {
            (std::collections::BTreeSet::new(), true)
        };

        Some(Self {
            package,
            component,
            capabilities,
            untrusted_allow,
            untrusted_origins: Vec::new(),
            network_schemes,
            untrusted_blocked,
        })
    }

    pub fn from_stamp_entry(
        component: &str,
        package: &str,
        entry: &serde_json::Value,
    ) -> Option<Self> {
        let obj = entry.as_object()?;
        let mut capabilities = std::collections::BTreeMap::new();
        if let Some(caps_obj) = obj.get("capabilities").and_then(|v| v.as_object()) {
            for (cap_name, spec) in caps_obj {
                let props = spec
                    .get("props")
                    .and_then(|v| v.as_array())
                    .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                    .unwrap_or_default();
                let events = spec
                    .get("events")
                    .and_then(|v| v.as_array())
                    .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                    .unwrap_or_default();
                let schemes = spec
                    .get("schemes")
                    .and_then(|v| v.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str().map(|s| s.to_ascii_lowercase()))
                            .collect()
                    })
                    .unwrap_or_default();
                capabilities
                    .insert(cap_name.clone(), NativeViewCapabilityDef { props, events, schemes });
            }
        }
        let untrusted_allow = obj
            .get("untrusted_allow")
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
            .unwrap_or_default();
        let untrusted_origins = obj
            .get("untrusted_origins")
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
            .unwrap_or_default();
        let network_schemes = obj
            .get("network_schemes")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(|s| s.to_ascii_lowercase()))
                    .collect::<Vec<_>>()
            })
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| vec!["https".to_string()]);
        let untrusted_blocked =
            obj.get("untrusted_blocked").and_then(|v| v.as_bool()).unwrap_or(false);
        Some(Self {
            package: package.to_string(),
            component: component.to_string(),
            capabilities,
            untrusted_allow,
            untrusted_origins,
            network_schemes,
            untrusted_blocked,
        })
    }

    /// Applies an app-level `untrusted` policy override from `aether_app_config.json`.
    pub fn with_app_untrusted_override(
        &self,
        untrusted_val: &serde_json::Value,
    ) -> Result<Self, String> {
        let mut next = self.clone();
        if let Some(s) = untrusted_val.as_str() {
            match s {
                "blocked" => {
                    next.untrusted_allow.clear();
                    next.untrusted_origins.clear();
                    next.untrusted_blocked = true;
                    return Ok(next);
                }
                "allowed" => {
                    for req in ORIGIN_REQUIRED_CAPABILITIES {
                        if self.capabilities.contains_key(*req)
                            && !self.untrusted_allow.contains(*req)
                        {
                            return Err(format!(
                                "widening `{req}` on `{}` requires an object with non-empty `origins`",
                                self.package
                            ));
                        }
                    }
                    next.untrusted_allow = self.capabilities.keys().cloned().collect();
                    next.untrusted_origins.clear();
                    next.untrusted_blocked = false;
                    return Ok(next);
                }
                other => {
                    return Err(format!(
                        "`untrusted` for `{}` must be an object or \"blocked\", not {other:?}",
                        self.package
                    ));
                }
            }
        }
        let Some(obj) = untrusted_val.as_object() else {
            return Err(format!("`untrusted` for `{}` must be an object", self.package));
        };
        for key in obj.keys() {
            if key != "allow" && key != "origins" {
                return Err(format!("unknown field `untrusted.{key}` for `{}`", self.package));
            }
        }
        let Some(allow_arr) = obj.get("allow").and_then(|v| v.as_array()) else {
            return Err(format!(
                "`untrusted.allow` for `{}` must be a list of capability names",
                self.package
            ));
        };
        let mut allow_set = std::collections::BTreeSet::new();
        for item in allow_arr {
            let Some(cap) = item.as_str() else {
                return Err(format!(
                    "`untrusted.allow` entries for `{}` must be strings",
                    self.package
                ));
            };
            if !self.capabilities.contains_key(cap) {
                return Err(format!(
                    "`untrusted.allow` lists undeclared capability `{cap}` for `{}`",
                    self.package
                ));
            }
            allow_set.insert(cap.to_string());
        }
        let mut origins = Vec::new();
        if let Some(origins_val) = obj.get("origins") {
            let Some(arr) = origins_val.as_array() else {
                return Err(format!("`untrusted.origins` for `{}` must be a list", self.package));
            };
            for item in arr {
                let Some(s) = item.as_str() else {
                    return Err(format!(
                        "`untrusted.origins` entries for `{}` must be strings",
                        self.package
                    ));
                };
                let norm = normalize_concrete_origin(s)?;
                if !origins.contains(&norm) {
                    origins.push(norm);
                }
            }
        }
        for req in ORIGIN_REQUIRED_CAPABILITIES {
            if allow_set.contains(*req)
                && !self.untrusted_allow.contains(*req)
                && origins.is_empty()
            {
                return Err(format!(
                    "widening `{req}` on untrusted routes for `{}` requires a non-empty `origins` list",
                    self.package
                ));
            }
        }
        next.untrusted_blocked = self.capabilities.len() == 1
            && self.capabilities.get("network").is_some_and(|n| n.props.is_empty())
            && !allow_set.contains("network");
        next.untrusted_allow = allow_set;
        next.untrusted_origins = origins;
        Ok(next)
    }

    pub fn required_capabilities_for_prop(&self, prop: &str) -> Vec<String> {
        let norm = normalize_native_view_prop_key(prop);
        if norm.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for (cap, def) in &self.capabilities {
            if def.props.iter().any(|p| normalize_native_view_prop_key(p) == norm) {
                out.push(cap.clone());
            }
        }
        out
    }

    pub fn missing_capabilities_for_prop(&self, prop: &str) -> Vec<String> {
        self.required_capabilities_for_prop(prop)
            .into_iter()
            .filter(|c| !self.untrusted_allow.contains(c))
            .collect()
    }

    pub fn required_capabilities_for_event(&self, trigger: &str) -> Vec<String> {
        let norm = normalize_native_view_event_key(trigger);
        if norm.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for (cap, def) in &self.capabilities {
            if def.events.iter().any(|e| normalize_native_view_event_key(e) == norm) {
                out.push(cap.clone());
            }
        }
        out
    }

    pub fn missing_capabilities_for_event(&self, trigger: &str) -> Vec<String> {
        self.required_capabilities_for_event(trigger)
            .into_iter()
            .filter(|c| !self.untrusted_allow.contains(c))
            .collect()
    }

    /// Checks whether `raw_url` is permitted as an outbound network URL on an untrusted route.
    pub fn is_untrusted_network_url_allowed(&self, raw_url: &str) -> bool {
        if !is_network_or_external_url(raw_url) {
            return true;
        }
        if !self.untrusted_allow.contains("network") {
            return false;
        }
        let Some(origin) = origin_of_url(raw_url) else {
            return false;
        };
        let Some((scheme, _)) = origin.split_once("://") else {
            return false;
        };
        if !self.network_schemes.iter().any(|s| s == scheme) {
            return false;
        }
        if !self.untrusted_origins.is_empty()
            && !self.untrusted_origins.iter().any(|o| o == &origin)
        {
            return false;
        }
        true
    }

    /// For props that accept either bundled local paths (`/...`, `data:...`) or
    /// remote URLs (`https://...`), returns the missing capability when `raw_val`
    /// is a remote URL not permitted on an untrusted route.
    pub fn missing_capability_for_prop_value(&self, prop: &str, raw_val: &str) -> Option<String> {
        if !is_network_or_external_url(raw_val) {
            return None;
        }
        let norm = normalize_native_view_prop_key(prop);
        if self.capabilities.contains_key("remote_content")
            && matches!(
                norm.as_str(),
                "src"
                    | "scenesrc"
                    | "iossrc"
                    | "scriptsrc"
                    | "environmentimage"
                    | "skyboximage"
                    | "poster"
            )
        {
            if !self.untrusted_allow.contains("remote_content") {
                return Some("remote_content".to_string());
            }
            if self.capabilities.contains_key("network")
                && !self.is_untrusted_network_url_allowed(raw_val)
            {
                return Some("network".to_string());
            }
            return None;
        }
        if self.capabilities.contains_key("network")
            && matches!(
                norm.as_str(),
                "url" | "src" | "drmlicenseurl" | "geminiliveurl" | "sharedroom"
            )
            && !self.is_untrusted_network_url_allowed(raw_val)
        {
            return Some("network".to_string());
        }
        None
    }

    /// Formats the capability policy in the cross-platform space-separated token
    /// syntax (`"all"`, `"none"`, or `"network:https,wss@https://... scripts"`).
    pub fn format_capability_tokens(&self, is_trusted: bool) -> String {
        if is_trusted {
            return "all".to_string();
        }
        if self.untrusted_blocked || self.untrusted_allow.is_empty() {
            return "none".to_string();
        }
        let mut tokens = Vec::with_capacity(self.untrusted_allow.len());
        for cap in &self.untrusted_allow {
            if cap == "network" {
                let schemes = if self.network_schemes.is_empty() {
                    "https".to_string()
                } else {
                    self.network_schemes.join(",")
                };
                if self.untrusted_origins.is_empty() {
                    tokens.push(format!("network:{schemes}"));
                } else {
                    tokens.push(format!("network:{schemes}@{}", self.untrusted_origins.join(",")));
                }
            } else {
                tokens.push(cap.clone());
            }
        }
        tokens.join(" ")
    }

    /// Deterministic fingerprint of the untrusted policy for LFH / ETag salting.
    pub fn untrusted_fingerprint(&self) -> String {
        format!(
            "{}:blocked={}:allow={}",
            self.component,
            self.untrusted_blocked,
            self.format_capability_tokens(false)
        )
    }
}

static UNTRUSTED_POLICY_CACHE: std::sync::RwLock<Option<HashMap<String, bool>>> =
    std::sync::RwLock::new(None);

/// Policies pinned by [`register_native_view_untrusted_policy`]; unlike the
/// cache, clearing the templates doesn't drop them.
static UNTRUSTED_POLICY_PINNED: std::sync::RwLock<Option<HashMap<String, bool>>> =
    std::sync::RwLock::new(None);

static CAPABILITY_POLICY_CACHE: std::sync::RwLock<
    Option<HashMap<String, Option<NativeViewCapabilityPolicy>>>,
> = std::sync::RwLock::new(None);

static CAPABILITY_POLICY_PINNED: std::sync::RwLock<
    Option<HashMap<String, NativeViewCapabilityPolicy>>,
> = std::sync::RwLock::new(None);

/// Pins `component`'s capability policy (tests, and servers applying app config overrides).
pub fn register_native_view_capability_policy(component: &str, policy: NativeViewCapabilityPolicy) {
    let blocked = policy.untrusted_blocked;
    if let Ok(mut lock) = CAPABILITY_POLICY_PINNED.write() {
        lock.get_or_insert_with(HashMap::new).insert(component.to_string(), policy);
    }
    if let Ok(mut lock) = UNTRUSTED_POLICY_PINNED.write() {
        lock.get_or_insert_with(HashMap::new).insert(component.to_string(), blocked);
    }
}

/// Clears any pinned capability policy override for `component`, falling back
/// to the staged `native_views.json` or package manifest default.
pub fn unregister_native_view_capability_policy(component: &str) {
    if let Ok(mut lock) = CAPABILITY_POLICY_PINNED.write() {
        if let Some(ref mut map) = *lock {
            map.remove(component);
        }
    }
    if let Ok(mut lock) = UNTRUSTED_POLICY_PINNED.write() {
        if let Some(ref mut map) = *lock {
            map.remove(component);
        }
    }
}

/// Pins whether `component` blocks untrusted routes (tests, and hosts that
/// already hold the build's `native_views.json`).
pub fn register_native_view_untrusted_policy(component: &str, blocked: bool) {
    if let Ok(mut lock) = UNTRUSTED_POLICY_PINNED.write() {
        lock.get_or_insert_with(HashMap::new).insert(component.to_string(), blocked);
    }
}

/// Resolves the capability policy of `component` from pinned policies, the
/// staged `dist/native_views/native_views.json`, or the package's manifest.
pub fn native_view_capability_policy(component: &str) -> Option<NativeViewCapabilityPolicy> {
    if let Ok(guard) = CAPABILITY_POLICY_PINNED.read() {
        if let Some(policy) = guard.as_ref().and_then(|m| m.get(component)) {
            return Some(policy.clone());
        }
    }
    default_native_view_capability_policy(component)
}

/// Resolves the package-default capability policy of `component` from the staged
/// `dist/native_views/native_views.json` or package manifest (ignoring pinned overrides).
pub fn default_native_view_capability_policy(
    component: &str,
) -> Option<NativeViewCapabilityPolicy> {
    if let Ok(guard) = CAPABILITY_POLICY_CACHE.read() {
        if let Some(cached) = guard.as_ref().and_then(|m| m.get(component)) {
            return cached.clone();
        }
    }
    let aether_root = std::env::var("AETHER_ROOT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::path::PathBuf::from("."));
    let stamp = [
        aether_root.join("dist/native_views/native_views.json"),
        std::path::PathBuf::from("dist/native_views/native_views.json"),
    ]
    .iter()
    .find_map(|p| std::fs::read_to_string(p).ok())
    .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok());

    let from_stamp = stamp.as_ref().and_then(|s| {
        let entry = s.pointer(&format!("/policies/{component}"))?;
        NativeViewCapabilityPolicy::from_stamp_entry(component, component, entry)
    });
    let policy = from_stamp.or_else(|| {
        let manifest = first_party_manifest(component).or_else(|| {
            ["src/native_views", "apps/aetherux/src/native_views"].iter().find_map(|dir| {
                let path = aether_root.join(dir).join(component).join("aether_native_view.json");
                let text = std::fs::read_to_string(path).ok()?;
                serde_json::from_str::<serde_json::Value>(&text).ok()
            })
        })?;
        let mut p = NativeViewCapabilityPolicy::from_manifest(&manifest)?;
        if let Some(ref s) = stamp {
            if let Some(blocked_arr) = s.get("untrusted_blocked").and_then(|v| v.as_array()) {
                p.untrusted_blocked = blocked_arr.iter().any(|c| c.as_str() == Some(component));
            }
        }
        Some(p)
    });
    if let Ok(mut lock) = CAPABILITY_POLICY_CACHE.write() {
        lock.get_or_insert_with(HashMap::new).insert(component.to_string(), policy.clone());
    }
    policy
}

/// Whether `component`'s package blocks untrusted routes wholesale (renders
/// fallback instead of the native view).
pub fn blocks_untrusted_routes(component: &str) -> bool {
    for map in [&UNTRUSTED_POLICY_PINNED, &UNTRUSTED_POLICY_CACHE] {
        if let Ok(guard) = map.read() {
            if let Some(blocked) = guard.as_ref().and_then(|m| m.get(component)) {
                return *blocked;
            }
        }
    }
    if let Some(policy) = native_view_capability_policy(component) {
        if let Ok(mut lock) = UNTRUSTED_POLICY_CACHE.write() {
            lock.get_or_insert_with(HashMap::new)
                .insert(component.to_string(), policy.untrusted_blocked);
        }
        return policy.untrusted_blocked;
    }
    let aether_root = std::env::var("AETHER_ROOT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::path::PathBuf::from("."));
    let stamp = [
        aether_root.join("dist/native_views/native_views.json"),
        std::path::PathBuf::from("dist/native_views/native_views.json"),
    ]
    .iter()
    .find_map(|p| std::fs::read_to_string(p).ok())
    .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok());
    let blocked = stamp.is_some_and(|s| {
        s.get("untrusted_blocked")
            .and_then(|v| v.as_array())
            .is_some_and(|a| a.iter().any(|c| c.as_str() == Some(component)))
    });
    if let Ok(mut lock) = UNTRUSTED_POLICY_CACHE.write() {
        lock.get_or_insert_with(HashMap::new).insert(component.to_string(), blocked);
    }
    blocked
}

/// Returns the native view component name exported by `package` when `package`
/// is a registered first-party or schema/lockfile-registered native view
/// package (`"@scope/charts"` -> `Some("Chart")`).
pub fn native_view_component_for_package(package: &str) -> Option<String> {
    if package.is_empty() || package.starts_with("local/") {
        return None;
    }
    if let Ok(guard) = SCHEMA_CACHE.read() {
        if let Some(ref map) = *guard {
            if let Some(comp) = map.iter().find_map(|(comp, entry)| {
                entry.as_ref().filter(|s| s.package == package).map(|_| comp.clone())
            }) {
                return Some(comp);
            }
        }
    }
    if let Some(builtin) = aether_native_view_registry::by_name(package) {
        return Some(builtin.component().to_string());
    }
    lockfile_entry(package, &[])
        .and_then(|(_, entry)| Some(entry.get("component")?.as_str()?.to_string()))
}

/// `package`'s entry in the app's `aether.lock.json`, with the directory of that
/// file. Looks in `app_dirs`, `$AETHER_ROOT`, `$AETHER_PROJECT_ROOT` and
/// `$AETHER_DIST_DIR`: an app that keeps no generated files next to its sources
/// has it in its distribution directory.
fn lockfile_entry(
    package: &str,
    app_dirs: &[&std::path::Path],
) -> Option<(PathBuf, serde_json::Value)> {
    let aether_root = std::env::var("AETHER_ROOT").unwrap_or_else(|_| ".".to_string());
    let mut dirs: Vec<PathBuf> = app_dirs.iter().map(|d| d.to_path_buf()).collect();
    dirs.push(PathBuf::from(aether_root));
    dirs.extend(
        ["AETHER_PROJECT_ROOT", "AETHER_DIST_DIR"]
            .iter()
            .filter_map(|name| std::env::var(name).ok())
            .map(PathBuf::from),
    );
    dirs.iter().flat_map(|dir| ["", "dist", "dist/native_views"].map(|sub| dir.join(sub))).find_map(
        |dir| {
            let text = std::fs::read_to_string(dir.join("aether.lock.json")).ok()?;
            let mut lock = serde_json::from_str::<serde_json::Value>(&text).ok()?;
            let entry = lock.get_mut("packages")?.get_mut(package)?.take();
            Some((dir, entry))
        },
    )
}

/// A package's `module` (native_views/README.md §8.5): TypeScript an app imports
/// from the package name next to the component.
#[derive(Clone, Debug)]
pub struct NativeViewModule {
    /// What diagnostics call the file: its path, or `<package>/<file>` for a
    /// first-party package, whose module is embedded in the compiler.
    pub path: PathBuf,
    pub source: String,
}

/// The module of `package`, or `None` when it has none. A package with a folder
/// of its own (path, git, npm) is found through the app's `aether.lock.json`,
/// whose `module` is relative to that file; `Err` says why it can't be read.
pub fn native_view_package_module(
    package: &str,
    app_dirs: &[&std::path::Path],
) -> Option<Result<NativeViewModule, String>> {
    if let Some((dir, entry)) = lockfile_entry(package, app_dirs) {
        if let Some(rel) = entry.get("module").and_then(|m| m.as_str()) {
            let path = dir.join(rel);
            return Some(match std::fs::read_to_string(&path) {
                Ok(source) => Ok(NativeViewModule { path, source }),
                Err(e) => Err(format!("{}: {e}", path.display())),
            });
        }
    }
    let (file, source) = aether_native_view_registry::by_name(package)?.module()?;
    Some(Ok(NativeViewModule {
        path: PathBuf::from(package).join(file),
        source: source.to_string(),
    }))
}

/// Whether `package` names a registered native view package (`@aether/*` or a
/// configured third-party native view package).
pub fn is_registered_native_view_package(package: &str) -> bool {
    native_view_component_for_package(package).is_some()
}

pub fn is_registered_native_view(name: &str) -> bool {
    if name.is_empty() || name.as_bytes()[0].is_ascii_lowercase() {
        return false;
    }
    if aether_native_view_registry::by_component(name).is_some() {
        return true;
    }
    if let Ok(guard) = NATIVE_VIEW_TEMPLATES.read() {
        if let Some(ref map) = *guard {
            if map.contains_key(name) {
                return true;
            }
        }
    }
    if let Ok(guard) = SCHEMA_CACHE.read() {
        if guard
            .as_ref()
            .and_then(|m| m.get(name))
            .and_then(|opt| opt.as_ref())
            .is_some_and(|s| s.has_web)
        {
            return true;
        }
    }
    if let Ok(neg) = NEGATIVE_NATIVE_VIEW_CACHE.read() {
        if let Some(ref set) = *neg {
            if set.contains(name) {
                return false;
            }
        }
    }
    let aether_root = std::env::var("AETHER_ROOT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::path::PathBuf::from("."));
    let paths = [
        aether_root.join("src/native_views").join(name),
        aether_root.join("apps/aetherux/src/native_views").join(name),
        aether_root.join("dist/native_views").join(name),
    ];
    for p in &paths {
        if p.exists() {
            return true;
        }
    }
    if first_party_web_template(&aether_root, name).is_some() {
        return true;
    }
    if let Ok(mut neg) = NEGATIVE_NATIVE_VIEW_CACHE.write() {
        neg.get_or_insert_with(std::collections::HashSet::new).insert(name.to_string());
    }
    false
}

/// A rendered template with its root-absolute `src`/`href` URLs under the
/// build's base path (`crate::url_base`), so a view's own scripts and links
/// load when the build is hosted under a sub-path.
fn rebase_template(rendered: String) -> String {
    match crate::url_base::rebase_markup_urls(&rendered) {
        std::borrow::Cow::Borrowed(_) => rendered,
        std::borrow::Cow::Owned(s) => s,
    }
}

/// Returns `true` when `node_type` has an HTML template (`web.html` or
/// in-memory `register_native_view_template`), caching disk templates on hit so
/// [`try_render_native_view`] avoids double-visiting children on template-less
/// JS/React native views.
pub fn has_native_view_template(node_type: &str) -> bool {
    if node_type.is_empty() || node_type.as_bytes()[0].is_ascii_lowercase() {
        return false;
    }
    if let Ok(guard) = NATIVE_VIEW_TEMPLATES.read() {
        if let Some(ref map) = *guard {
            if map.contains_key(node_type) {
                return true;
            }
        }
    }
    if let Ok(neg) = NEGATIVE_NATIVE_VIEW_CACHE.read() {
        if let Some(ref set) = *neg {
            if set.contains(node_type) {
                return false;
            }
        }
    }
    let aether_root = std::env::var("AETHER_ROOT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::path::PathBuf::from("."));
    let first_party = first_party_web_template(&aether_root, node_type);
    let candidates = [
        aether_root.join("src/native_views").join(node_type).join("web.html"),
        aether_root.join("src/native_views").join(format!("{}.html", node_type)),
        aether_root.join("apps/aetherux/src/native_views").join(node_type).join("web.html"),
        aether_root.join("apps/aetherux/src/native_views").join(format!("{}.html", node_type)),
        aether_root.join("dist/native_views").join(node_type).join("web.html"),
        aether_root.join("dist/native_views").join(format!("{}.html", node_type)),
        std::path::PathBuf::from("dist/native_views").join(format!("{}.html", node_type)),
    ];
    for candidate in candidates.iter().chain(first_party.iter()) {
        if candidate.exists() && candidate.is_file() {
            if let Ok(template) = std::fs::read_to_string(candidate) {
                let style = std::fs::read_to_string(candidate.with_extension("css")).ok();
                let script = std::fs::read_to_string(candidate.with_extension("js")).ok();
                register_native_view_template(
                    node_type,
                    &template,
                    style.as_deref(),
                    script.as_deref(),
                );
                return true;
            }
        }
    }
    false
}

pub fn try_render_native_view(node_type: &str, attrs: &HashMap<String, String>) -> Option<String> {
    if node_type.is_empty() || node_type.as_bytes()[0].is_ascii_lowercase() {
        return None;
    }

    // 1. Fast O(1) in-memory cache lookup
    if let Ok(guard) = NATIVE_VIEW_TEMPLATES.read() {
        if let Some(ref map) = *guard {
            if let Some(template) = map.get(node_type) {
                let mut rendered = rebase_template(substitute_native_view_template(
                    &template.template_content,
                    attrs,
                ));
                if let Some(ref style) = template.companion_style {
                    if !style.trim().is_empty() {
                        rendered = format!(
                            "<style>{}</style>\n{}",
                            crate::web::escape_inline_style(style),
                            rendered
                        );
                    }
                }
                if let Some(ref script) = template.companion_script {
                    if !script.trim().is_empty() {
                        rendered = format!("{}\n<script>{}</script>", rendered, script);
                    }
                }
                return Some(rendered);
            }
        }
    }

    if let Ok(neg) = NEGATIVE_NATIVE_VIEW_CACHE.read() {
        if let Some(ref set) = *neg {
            if set.contains(node_type) {
                return None;
            }
        }
    }

    // 2. Fallback to discover & cache from AETHER_ROOT if cache uninitialized
    let aether_root = std::env::var("AETHER_ROOT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::path::PathBuf::from("."));

    let first_party = first_party_web_template(&aether_root, node_type);
    let candidates = [
        aether_root.join("src/native_views").join(node_type).join("web.html"),
        aether_root.join("src/native_views").join(format!("{}.html", node_type)),
        aether_root.join("apps/aetherux/src/native_views").join(node_type).join("web.html"),
        aether_root.join("apps/aetherux/src/native_views").join(format!("{}.html", node_type)),
        aether_root.join("dist/native_views").join(node_type).join("web.html"),
        aether_root.join("dist/native_views").join(format!("{}.html", node_type)),
        std::path::PathBuf::from("dist/native_views").join(format!("{}.html", node_type)),
    ];

    for candidate in candidates.iter().chain(first_party.iter()) {
        if candidate.exists() && candidate.is_file() {
            if let Ok(template) = std::fs::read_to_string(candidate) {
                let style_candidate = candidate.with_extension("css");
                let script_candidate = candidate.with_extension("js");
                let style = std::fs::read_to_string(style_candidate).ok();
                let script = std::fs::read_to_string(script_candidate).ok();

                register_native_view_template(
                    node_type,
                    &template,
                    style.as_deref(),
                    script.as_deref(),
                );

                let mut rendered = rebase_template(substitute_native_view_template(
                    template_markup(&template),
                    attrs,
                ));
                if let Some(ref s) = style {
                    rendered = format!(
                        "<style>{}</style>\n{}",
                        crate::web::escape_inline_style(s),
                        rendered
                    );
                }
                if let Some(ref sc) = script {
                    rendered = format!("{}\n<script>{}</script>", rendered, sc);
                }
                return Some(rendered);
            }
        }
    }

    if let Ok(mut neg) = NEGATIVE_NATIVE_VIEW_CACHE.write() {
        neg.get_or_insert_with(std::collections::HashSet::new).insert(node_type.to_string());
    }
    None
}

/// Reads validated `web.host_functions` script URLs staged into
/// `<dist_dir>/native_views/native_views.json` (`host_functions_scripts`).
///
/// Only root-absolute `/native_views/...` paths resolving to a regular file
/// inside `<dist_dir>/native_views` (after canonicalization) are returned; any
/// traversal, foreign URL, missing file, or symlink escape is skipped.
pub fn native_view_host_function_scripts(dist_dir: &std::path::Path) -> Vec<String> {
    let nv_dir = dist_dir.join("native_views");
    let stamp_path = nv_dir.join("native_views.json");
    let Ok(stamp_str) = std::fs::read_to_string(&stamp_path) else {
        return Vec::new();
    };
    let Ok(stamp) = serde_json::from_str::<serde_json::Value>(&stamp_str) else {
        return Vec::new();
    };
    let Some(arr) = stamp.get("host_functions_scripts").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let Ok(real_nv_dir) = std::fs::canonicalize(&nv_dir) else {
        return Vec::new();
    };
    let mut allowed_roots = vec![real_nv_dir];
    if std::fs::symlink_metadata(&stamp_path).is_ok_and(|m| m.file_type().is_symlink()) {
        if let Ok(real_stamp) = std::fs::canonicalize(&stamp_path) {
            if let Some(parent) = real_stamp.parent() {
                allowed_roots.push(parent.to_path_buf());
            }
        }
    }
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for item in arr {
        let Some(url) = item.as_str() else { continue };
        let Some(rel) = url.strip_prefix("/native_views/") else { continue };
        if rel.is_empty()
            || rel.starts_with('/')
            || rel.contains('\\')
            || rel.contains('?')
            || rel.contains('#')
            || rel.contains("//")
            || rel.chars().any(|c| c.is_control())
            || rel.split('/').any(|seg| seg.is_empty() || seg == "." || seg == "..")
        {
            continue;
        }
        let candidate = nv_dir.join(rel);
        let Ok(real_candidate) = std::fs::canonicalize(&candidate) else { continue };
        let confined = allowed_roots
            .iter()
            .any(|root| real_candidate.starts_with(root) && real_candidate != *root);
        if !confined || !real_candidate.is_file() {
            continue;
        }
        if seen.insert(url.to_string()) {
            out.push(url.to_string());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_template_is_filled_in_one_pass() {
        let attrs: HashMap<String, String> = [
            ("cutaway", "${cutaway||}"),
            ("autoRotateDelay", "${fallback}"),
            ("fallback", "<b class=\"x\">hi</b>"),
            ("src", "a.glb"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
        let template = r#"<v src="${src}" c="${cutaway||}" d="${autoRotateDelay||}" t="${toneMapping||neutral}" x="${missing}">${fallback}</v>"#;
        assert_eq!(
            substitute_native_view_template(template, &attrs),
            r#"<v src="a.glb" c="${cutaway||}" d="${fallback}" t="neutral" x=""><b class="x">hi</b></v>"#
        );
        // A value that would have grown on every rescan is emitted once.
        let attrs: HashMap<String, String> =
            [("k".to_string(), "${k||x}${k||".to_string())].into_iter().collect();
        assert_eq!(substitute_native_view_template("[${k||}]", &attrs), "[${k||x}${k||]");
        assert_eq!(substitute_native_view_template("tail ${open", &attrs), "tail ${open");
    }

    #[test]
    fn a_templates_leading_comments_are_not_rendered() {
        assert_eq!(
            template_markup("<!--\n  license\n-->\n\n<!-- note -->\n<div>x</div>\n"),
            "<div>x</div>\n"
        );
        assert_eq!(template_markup("<div><!-- kept --></div>"), "<div><!-- kept --></div>");
        assert_eq!(template_markup("<!-- unterminated"), "<!-- unterminated");
    }

    #[test]
    fn native_view_host_function_scripts_validates_and_confines_paths() {
        let base = std::env::temp_dir().join(format!(
            "aether_ssr_nv_hf_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let nv = base.join("dist/native_views");
        std::fs::create_dir_all(nv.join("Demo/web")).unwrap();
        std::fs::write(nv.join("Demo/web/host.js"), "// ok").unwrap();
        let outside = base.join("outside.js");
        std::fs::write(&outside, "// evil").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, nv.join("Demo/web/escape.js")).unwrap();
        let stamp = serde_json::json!({
            "host_functions_scripts": [
                "/native_views/Demo/web/host.js",
                "/native_views/Demo/web/host.js",
                "/native_views/Demo/web/missing.js",
                "/native_views/Demo/web/escape.js",
                "/native_views/../outside.js",
                "/native_views//Demo/web/host.js",
                "/native_views/Demo\\web\\host.js",
                "/native_views/Demo/web/host.js?x=1",
                "https://evil.example/x.js",
                "/_aether/scripts/other.js"
            ]
        });
        std::fs::write(nv.join("native_views.json"), stamp.to_string()).unwrap();
        let found = native_view_host_function_scripts(&base.join("dist"));
        assert_eq!(found, vec!["/native_views/Demo/web/host.js".to_string()]);
        let _ = std::fs::remove_dir_all(&base);
    }
}
