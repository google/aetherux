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

//! Client versions and native view packages (native_views/README.md §5).
//!
//! `client_versions.json` maps `(platform, client_version)` to the package
//! majors that client build linked, keyed by package name:
//!
//! ```json
//! {"android": {"default": "v1", "versions": {"v1": {"native_views": {"@aether/lottie": 1}}}}}
//! ```
//!
//! `aether.lock.json` (written by the build) maps package names to the
//! component each exports, so a `NATIVE_VIEW "Lottie"` node can be checked
//! against what the requesting client has.

use std::collections::HashMap;

/// Package majors per client version, plus each platform's default version.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClientVersions {
    /// `"platform/version"` -> `{package: major}`.
    pub versions: HashMap<String, HashMap<String, u32>>,
    /// `platform` -> its `default` version id.
    pub defaults: HashMap<String, String>,
}

/// Parses `client_versions.json`. Malformed entries are reported, never
/// half-loaded: the format has no legacy fallbacks.
pub fn parse_client_versions(root: &serde_json::Value) -> Result<ClientVersions, String> {
    let obj = root.as_object().ok_or("client_versions.json must be a JSON object")?;
    let mut out = ClientVersions::default();
    for (platform, pval) in obj {
        let versions = pval
            .get("versions")
            .and_then(|v| v.as_object())
            .ok_or_else(|| format!("{platform}.versions must be an object"))?;
        if let Some(default) = pval.get("default").and_then(|d| d.as_str()) {
            out.defaults.insert(platform.clone(), default.to_string());
        }
        for (vid, vval) in versions {
            if vval.get("extends").is_some() {
                return Err(format!(
                    "{platform}/{vid}: 'extends' is no longer supported; list every package"
                ));
            }
            let views = vval
                .get("native_views")
                .and_then(|n| n.as_object())
                .ok_or_else(|| format!("{platform}/{vid}.native_views must be an object"))?;
            let mut majors = HashMap::new();
            for (pkg, major) in views {
                if !(pkg.starts_with('@') || pkg.starts_with("local/")) || !pkg.contains('/') {
                    return Err(format!(
                        "{platform}/{vid}: '{pkg}' is not a package name (\"@scope/name\" or \"local/Name\")"
                    ));
                }
                let m = major.as_u64().and_then(|m| u32::try_from(m).ok()).ok_or_else(|| {
                    format!("{platform}/{vid}: '{pkg}' must map to an integer major")
                })?;
                majors.insert(pkg.clone(), m);
            }
            out.versions.insert(format!("{platform}/{vid}"), majors);
        }
    }
    Ok(out)
}

/// Parses `aether.lock.json` into `component -> (package, major)`.
pub fn parse_lock_components(root: &serde_json::Value) -> HashMap<String, (String, u32)> {
    let mut out = HashMap::new();
    if let Some(pkgs) = root.get("packages").and_then(|p| p.as_object()) {
        for (name, entry) in pkgs {
            let component = entry.get("component").and_then(|c| c.as_str());
            let major = entry
                .get("version")
                .and_then(|v| v.as_str())
                .and_then(|v| v.split('.').next())
                .and_then(|m| m.parse::<u32>().ok());
            if let (Some(component), Some(major)) = (component, major) {
                out.insert(component.to_string(), (name.clone(), major));
            }
        }
    }
    out
}

impl ClientVersions {
    /// The package majors of `platform`'s `client_version`, or of the
    /// platform's default version when the client sent none. An unknown
    /// version yields `None`: the server can't vouch for what that build has.
    /// When `platform == "macos"` and `client_versions.json` has no explicit
    /// `"macos"` entry, falls back to `"ios"` (matching the SwiftUI SDK /
    /// `native_view_packages.py` fallback).
    pub fn packages_for(
        &self,
        platform: &str,
        client_version: Option<&str>,
    ) -> Option<&HashMap<String, u32>> {
        let lookup = |plat: &str| -> Option<&HashMap<String, u32>> {
            let version = match client_version.map(str::trim).filter(|v| !v.is_empty()) {
                Some(v) => v.to_string(),
                None => self.defaults.get(plat)?.clone(),
            };
            self.versions.get(&format!("{plat}/{version}"))
        };
        lookup(platform).or_else(|| (platform == "macos").then(|| lookup("ios")).flatten())
    }

    /// The major of the package exporting `component` that the client linked,
    /// or `None` when the client doesn't have it (render the fallback).
    pub fn native_view_major(
        &self,
        lock_components: &HashMap<String, (String, u32)>,
        platform: &str,
        client_version: Option<&str>,
        component: &str,
    ) -> Option<u32> {
        let (package, _) = lock_components.get(component)?;
        self.packages_for(platform, client_version)?.get(package).copied()
    }

    /// Whether the client linked the package exporting `component`, or `None`
    /// when the server can't tell -- an unknown client version, or a
    /// component no package in `aether.lock.json` exports. Only `Some(false)`
    /// may be pruned.
    pub fn links_component(
        &self,
        lock_components: &HashMap<String, (String, u32)>,
        platform: &str,
        client_version: Option<&str>,
        component: &str,
    ) -> Option<bool> {
        let (package, _) = lock_components.get(component)?;
        Some(self.packages_for(platform, client_version)?.contains_key(package))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample() -> ClientVersions {
        parse_client_versions(&json!({
            "android": {"default": "v2", "versions": {
                "v1": {"native_views": {"local/CustomCard": 1}},
                "v2": {"native_views": {"@aether/lottie": 2, "local/CustomCard": 1}}
            }},
            "web": {"default": "v1", "versions": {"v1": {"native_views": {}}}}
        }))
        .unwrap()
    }

    fn lock() -> HashMap<String, (String, u32)> {
        parse_lock_components(&json!({"packages": {
            "@aether/lottie": {"version": "2.3.1", "component": "Lottie"},
            "local/CustomCard": {"version": "1.0.0", "component": "CustomCard"}
        }}))
    }

    #[test]
    fn resolves_majors_by_platform_and_version() {
        let cv = sample();
        let lock = lock();
        assert_eq!(cv.native_view_major(&lock, "android", Some("v2"), "Lottie"), Some(2));
        assert_eq!(cv.native_view_major(&lock, "android", Some("v1"), "Lottie"), None);
        assert_eq!(cv.native_view_major(&lock, "android", Some("v1"), "CustomCard"), Some(1));
        // No version sent: the platform default.
        assert_eq!(cv.native_view_major(&lock, "android", None, "Lottie"), Some(2));
        // Unknown version, platform or component: not supported.
        assert_eq!(cv.native_view_major(&lock, "android", Some("v9"), "CustomCard"), None);
        assert_eq!(cv.native_view_major(&lock, "ios", Some("v1"), "CustomCard"), None);
        assert_eq!(cv.native_view_major(&lock, "web", Some("v1"), "Lottie"), None);
        assert_eq!(cv.native_view_major(&lock, "android", Some("v2"), "Nope"), None);

        // macOS falls back to `ios` when no `macos` entry exists, and uses `macos` when present.
        let cv_ios = parse_client_versions(&json!({
            "ios": {"default": "v1", "versions": {
                "v1": {"native_views": {"@aether/lottie": 2, "local/CustomCard": 1}}
            }}
        }))
        .unwrap();
        assert_eq!(cv_ios.native_view_major(&lock, "macos", None, "Lottie"), Some(2));
        assert_eq!(cv_ios.native_view_major(&lock, "macos", Some("v1"), "CustomCard"), Some(1));
    }

    #[test]
    fn rejects_the_pre_package_format() {
        let err = parse_client_versions(&json!({"android": {"versions": {
            "v2": {"extends": "v1", "native_views": {"*": 1}}
        }}}))
        .unwrap_err();
        assert!(err.contains("extends"), "{err}");
        let err = parse_client_versions(&json!({"android": {"versions": {
            "v2": {"native_views": {"ThreeLive": 1}}
        }}}))
        .unwrap_err();
        assert!(err.contains("not a package name"), "{err}");
        let err = parse_client_versions(&json!({"android": {"versions": {
            "v2": {"native_views": {"@aether/lottie": true}}
        }}}))
        .unwrap_err();
        assert!(err.contains("integer major"), "{err}");
    }
}
