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

pub fn substitute_native_view_template(template: &str, attrs: &HashMap<String, String>) -> String {
    let mut result = template.to_string();

    // Substitution is textual, so when one value contains another key's
    // `${...}` placeholder the outcome depends on which key is substituted
    // first. Key order makes that outcome the same in every process.
    let mut ordered: Vec<(&String, &String)> = attrs.iter().collect();
    ordered.sort_by(|(a, _), (b, _)| a.cmp(b));
    for (k, v) in ordered {
        result = result.replace(&format!("${{{}}}", k), v);
        let prefix = format!("${{{}||", k);
        while let Some(start_idx) = result.find(&prefix) {
            if let Some(end_rel) = result[start_idx..].find('}') {
                let full_tag = &result[start_idx..start_idx + end_rel + 1];
                result = result.replace(full_tag, v);
            } else {
                break;
            }
        }
    }

    let token = "${";
    while let Some(start_idx) = result.find(token) {
        if let Some(end_rel) = result[start_idx..].find('}') {
            let tag = &result[start_idx..start_idx + end_rel + 1];
            if let Some(pipe_idx) = tag.find("||") {
                let default_val = &tag[pipe_idx + 2..tag.len() - 1];
                result = result.replace(tag, default_val);
            } else {
                result = result.replace(tag, "");
            }
        } else {
            break;
        }
    }

    result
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
/// (`native_views/<package>/aether_native_view.json`, native_views/README.md).
fn first_party_manifest(
    aether_root: &std::path::Path,
    component: &str,
) -> Option<serde_json::Value> {
    first_party_package(aether_root, component).map(|(_, m)| m)
}

fn first_party_package(
    aether_root: &std::path::Path,
    component: &str,
) -> Option<(PathBuf, serde_json::Value)> {
    let dir = aether_root.join("native_views");
    for entry in std::fs::read_dir(&dir).ok()?.flatten() {
        let manifest_path = entry.path().join("aether_native_view.json");
        let Ok(text) = std::fs::read_to_string(&manifest_path) else { continue };
        let Ok(manifest) = serde_json::from_str::<serde_json::Value>(&text) else { continue };
        if manifest.get("component").and_then(|c| c.as_str()) == Some(component) {
            return Some((entry.path(), manifest));
        }
    }
    None
}

/// The web template of the first-party native view package exporting
/// `component`, for SSR without a staged `dist/native_views/`.
fn first_party_web_template(aether_root: &std::path::Path, component: &str) -> Option<PathBuf> {
    let (dir, manifest) = first_party_package(aether_root, component)?;
    let entry_rel = manifest.pointer("/web/entry").and_then(|e| e.as_str())?;
    if !entry_rel.ends_with(".html") {
        return None;
    }
    Some(dir.join(entry_rel))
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
        Some(Self { package, props, events, playback })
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
    let manifest = first_party_manifest(&aether_root, component).or_else(|| {
        ["src/native_views", "apps/aetherux/src/native_views"].iter().find_map(|dir| {
            let path = aether_root.join(dir).join(component).join("aether_native_view.json");
            let text = std::fs::read_to_string(path).ok()?;
            serde_json::from_str::<serde_json::Value>(&text).ok()
        })
    });
    let schema =
        manifest.as_ref().and_then(NativeViewSchema::from_manifest).map(std::sync::Arc::new);
    if let Ok(mut lock) = SCHEMA_CACHE.write() {
        lock.get_or_insert_with(HashMap::new).insert(component.to_string(), schema.clone());
    }
    schema
}

static UNTRUSTED_POLICY_CACHE: std::sync::RwLock<Option<HashMap<String, bool>>> =
    std::sync::RwLock::new(None);

/// Policies pinned by [`register_native_view_untrusted_policy`]; unlike the
/// cache, clearing the templates doesn't drop them.
static UNTRUSTED_POLICY_PINNED: std::sync::RwLock<Option<HashMap<String, bool>>> =
    std::sync::RwLock::new(None);

/// Pins whether `component` blocks untrusted routes (tests, and hosts that
/// already hold the build's `native_views.json`).
pub fn register_native_view_untrusted_policy(component: &str, blocked: bool) {
    if let Ok(mut lock) = UNTRUSTED_POLICY_PINNED.write() {
        lock.get_or_insert_with(HashMap::new).insert(component.to_string(), blocked);
    }
}

/// Whether `component`'s package blocks untrusted routes (manifest
/// `security.untrusted_routes`, default `blocked`; native_views/README.md).
/// On such a route SSR renders the node's children -- its fallback -- as
/// Android and iOS do. Read from the build's `dist/native_views/native_views.json`
/// (`untrusted_blocked`), else the first-party manifest. A view that is not a
/// package (a legacy local folder) is not blocked.
pub fn blocks_untrusted_routes(component: &str) -> bool {
    for map in [&UNTRUSTED_POLICY_PINNED, &UNTRUSTED_POLICY_CACHE] {
        if let Ok(guard) = map.read() {
            if let Some(blocked) = guard.as_ref().and_then(|m| m.get(component)) {
                return *blocked;
            }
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
    let blocked = match stamp {
        Some(stamp) => stamp
            .get("untrusted_blocked")
            .and_then(|v| v.as_array())
            .is_some_and(|a| a.iter().any(|c| c.as_str() == Some(component))),
        None => first_party_manifest(&aether_root, component).is_some_and(|m| {
            m.pointer("/security/untrusted_routes").and_then(|v| v.as_str()).unwrap_or("blocked")
                != "allowed"
        }),
    };
    if let Ok(mut lock) = UNTRUSTED_POLICY_CACHE.write() {
        lock.get_or_insert_with(HashMap::new).insert(component.to_string(), blocked);
    }
    blocked
}

pub fn is_registered_native_view(name: &str) -> bool {
    if name.is_empty() || name.as_bytes()[0].is_ascii_lowercase() {
        return false;
    }
    if matches!(name, "NativeMapView" | "ThreeLive" | "CustomCard") {
        return true;
    }
    if let Ok(guard) = NATIVE_VIEW_TEMPLATES.read() {
        if let Some(ref map) = *guard {
            if map.contains_key(name) {
                return true;
            }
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

pub fn try_render_native_view(node_type: &str, attrs: &HashMap<String, String>) -> Option<String> {
    if node_type.is_empty() || node_type.as_bytes()[0].is_ascii_lowercase() {
        return None;
    }

    // 1. Fast O(1) in-memory cache lookup
    if let Ok(guard) = NATIVE_VIEW_TEMPLATES.read() {
        if let Some(ref map) = *guard {
            if let Some(template) = map.get(node_type) {
                let mut rendered =
                    substitute_native_view_template(&template.template_content, attrs);
                if let Some(ref style) = template.companion_style {
                    if !style.trim().is_empty() {
                        rendered = format!("<style>{}</style>\n{}", style, rendered);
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

                let mut rendered =
                    substitute_native_view_template(template_markup(&template), attrs);
                if let Some(ref s) = style {
                    rendered = format!("<style>{}</style>\n{}", s, rendered);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_templates_leading_comments_are_not_rendered() {
        assert_eq!(
            template_markup("<!--\n  license\n-->\n\n<!-- note -->\n<div>x</div>\n"),
            "<div>x</div>\n"
        );
        assert_eq!(template_markup("<div><!-- kept --></div>"), "<div><!-- kept --></div>");
        assert_eq!(template_markup("<!-- unterminated"), "<!-- unterminated");
    }
}
