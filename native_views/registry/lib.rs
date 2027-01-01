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

//! The first-party native view packages (`native_views/*/aether_native_view.json`),
//! embedded at build time.
//!
//! Compilers, SSR and the server learn which packages exist, and what each
//! declares, from here. None of them names a package: adding, renaming or
//! removing a package changes only its folder under `native_views/`.

use std::sync::OnceLock;

use serde_json::Value;

/// `[{"dir": "<package dir>", "manifest": {...}}, ...]`, sorted by `dir`
/// (`native_views:registry_manifests`).
const MANIFESTS_JSON: &str = include_str!(env!("AETHER_NATIVE_VIEW_MANIFESTS"));

/// The TypeScript files at the top of the package directories, each after a
/// [`FILE_MARKER`] line (`native_views:registry_modules`).
const MODULES_TEXT: &str = include_str!(env!("AETHER_NATIVE_VIEW_MODULES"));

const FILE_MARKER: &str = "// aether-package-file: ";

/// The text of `<dir>/<file>` in `bundle`.
fn bundled_file<'a>(bundle: &'a str, dir: &str, file: &str) -> Option<&'a str> {
    let header = format!("{FILE_MARKER}{dir}/{file}\n");
    let at = if bundle.starts_with(&header) { 0 } else { bundle.find(&format!("\n{header}"))? + 1 };
    let text = &bundle[at + header.len()..];
    let end = text.find(&format!("\n{FILE_MARKER}")).map_or(text.len(), |i| i + 1);
    Some(&text[..end])
}

/// One first-party package: its directory under `native_views/` and manifest.
#[derive(Debug)]
pub struct BuiltinPackage {
    dir: String,
    manifest: Value,
}

impl BuiltinPackage {
    /// The package directory under `native_views/` (`d3-live`).
    pub fn dir(&self) -> &str {
        &self.dir
    }

    /// The parsed `aether_native_view.json`.
    pub fn manifest(&self) -> &Value {
        &self.manifest
    }

    /// The package name (`@aether/d3-live`).
    pub fn name(&self) -> &str {
        self.str_field("name")
    }

    /// The component used in layouts (`D3Live`).
    pub fn component(&self) -> &str {
        self.str_field("component")
    }

    /// The manifest's `aot` block (native_views/README.md §8.3), when the
    /// package ships an ahead-of-time compiler.
    pub fn aot(&self) -> Option<&Value> {
        self.manifest.get("aot").filter(|v| v.is_object())
    }

    /// Whether the view is a media element (manifest `media`): it takes media
    /// commands and joins media sessions like `<Video>` and `<Audio>`.
    pub fn is_media(&self) -> bool {
        self.manifest.get("media").and_then(Value::as_bool).unwrap_or(false)
    }

    /// Whether the view is a container native view (manifest `children`,
    /// Contract 4): accepts authored child Aether nodes alongside `fallback`.
    pub fn accepts_children(&self) -> bool {
        self.manifest.get("children").and_then(Value::as_bool).unwrap_or(false)
    }

    /// The manifest's `module` (native_views/README.md §8.5) as `(file, source)`:
    /// the TypeScript file whose exports apps import from the package name.
    pub fn module(&self) -> Option<(&str, &'static str)> {
        let file = self.manifest.get("module")?.as_str()?;
        Some((file, bundled_file(MODULES_TEXT, &self.dir, file)?))
    }

    fn str_field(&self, key: &str) -> &str {
        self.manifest.get(key).and_then(Value::as_str).unwrap_or("")
    }

    /// The manifest's `dialects.<dialect>` block (native_views/README.md §8.4).
    pub fn dialect(&self, dialect: &str) -> Option<&serde_json::Map<String, Value>> {
        self.manifest.get("dialects")?.get(dialect)?.as_object()
    }

    /// The other names `dialect` authors write for the component
    /// (`dialects.<dialect>.aliases`).
    pub fn aliases(&self, dialect: &str) -> impl Iterator<Item = &str> {
        self.dialect(dialect)
            .and_then(|d| d.get("aliases"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
    }

    /// Whether `name` is the component or one of its `dialect` aliases.
    pub fn answers_to(&self, dialect: &str, name: &str) -> bool {
        !name.is_empty() && (self.component() == name || self.aliases(dialect).any(|a| a == name))
    }

    /// The manifest event a `dialect` handler name means (`onMarkTap` ->
    /// `onMarkClick`), or `name` itself.
    pub fn canonical_event<'a>(&'a self, dialect: &str, name: &'a str) -> &'a str {
        self.dialect_event(dialect, name).unwrap_or(name)
    }

    /// The manifest event a `dialect` handler name is an alias for, if it is one.
    pub fn dialect_event(&self, dialect: &str, name: &str) -> Option<&str> {
        self.dialect(dialect)?.get("events")?.get(name)?.as_str()
    }

    /// The stock idiom `aether fix --standalone` suggests instead of the view in
    /// `dialect`.
    pub fn standalone_hint(&self, dialect: &str) -> Option<&str> {
        self.dialect(dialect)?.get("standalone_hint")?.as_str()
    }
}

/// The first-party package whose component `dialect` authors write as `name`
/// (the component itself or a `dialects.<dialect>.aliases` entry).
pub fn by_dialect_name(dialect: &str, name: &str) -> Option<&'static BuiltinPackage> {
    builtin_packages().iter().find(|p| p.answers_to(dialect, name))
}

/// `aot.<key>`'s strings for `package`.
fn aot_strings<'a>(package: &'a BuiltinPackage, key: &str) -> impl Iterator<Item = &'a str> {
    package
        .aot()
        .and_then(|a| a.get(key))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

/// The first-party package that draws Markdown fences of language `lang`
/// (`aot.markdown_fences`).
pub fn by_markdown_fence(lang: &str) -> Option<&'static BuiltinPackage> {
    let lang = lang.trim();
    builtin_packages().iter().find(|p| {
        !lang.is_empty() && aot_strings(p, "markdown_fences").any(|f| f.eq_ignore_ascii_case(lang))
    })
}

/// Every `(extension, package)` for checked-in route files the server draws with a package's
/// compiler (`aot.route_extensions`: `.d3.js`), longest extension first.
pub fn route_extensions() -> &'static [(&'static str, &'static BuiltinPackage)] {
    static EXTENSIONS: OnceLock<Vec<(&'static str, &'static BuiltinPackage)>> = OnceLock::new();
    EXTENSIONS.get_or_init(|| {
        let mut out: Vec<(&'static str, &'static BuiltinPackage)> = builtin_packages()
            .iter()
            .flat_map(|p| {
                aot_strings(p, "route_extensions")
                    .filter(|e| e.starts_with('.'))
                    .map(move |e| (e, p))
            })
            .collect();
        out.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then(a.0.cmp(b.0)));
        out
    })
}

/// The package drawing route file `file_name` (`chart.d3.js`) and its extension.
pub fn route_extension_of(file_name: &str) -> Option<(&'static str, &'static BuiltinPackage)> {
    route_extensions()
        .iter()
        .copied()
        .find(|(ext, _)| file_name.len() > ext.len() && file_name.ends_with(ext))
}

/// Every first-party package, sorted by directory.
pub fn builtin_packages() -> &'static [BuiltinPackage] {
    static PACKAGES: OnceLock<Vec<BuiltinPackage>> = OnceLock::new();
    PACKAGES.get_or_init(|| {
        let entries: Vec<Value> = serde_json::from_str(MANIFESTS_JSON)
            .expect("native_views:registry_manifests is a JSON array");
        entries
            .into_iter()
            .filter_map(|mut entry| {
                let dir = entry.get("dir")?.as_str()?.to_string();
                let manifest = entry.get_mut("manifest")?.take();
                manifest.is_object().then_some(BuiltinPackage { dir, manifest })
            })
            .collect()
    })
}

/// The first-party package exporting `component`.
pub fn by_component(component: &str) -> Option<&'static BuiltinPackage> {
    builtin_packages().iter().find(|p| !component.is_empty() && p.component() == component)
}

/// The first-party package named `name` (`@aether/d3-live`).
pub fn by_name(name: &str) -> Option<&'static BuiltinPackage> {
    builtin_packages().iter().find(|p| !name.is_empty() && p.name() == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_embedded_manifest_has_a_unique_name_and_component() {
        let packages = builtin_packages();
        assert!(!packages.is_empty(), "no manifests embedded");
        let mut names = std::collections::BTreeSet::new();
        let mut components = std::collections::BTreeSet::new();
        for p in packages {
            assert!(p.name().starts_with('@'), "{}: name {:?}", p.dir(), p.name());
            assert!(!p.component().is_empty(), "{}: no component", p.dir());
            assert!(names.insert(p.name()), "duplicate name {}", p.name());
            assert!(components.insert(p.component()), "duplicate component {}", p.component());
        }
        let dirs: Vec<&str> = packages.iter().map(BuiltinPackage::dir).collect();
        let mut sorted = dirs.clone();
        sorted.sort();
        assert_eq!(dirs, sorted);
    }

    #[test]
    fn lookups_round_trip_and_reject_empty_keys() {
        for p in builtin_packages() {
            assert_eq!(by_component(p.component()).map(BuiltinPackage::dir), Some(p.dir()));
            assert_eq!(by_name(p.name()).map(BuiltinPackage::dir), Some(p.dir()));
        }
        assert!(by_component("").is_none());
        assert!(by_name("").is_none());
        assert!(by_name("@nobody/nothing").is_none());
    }

    #[test]
    fn every_declared_module_is_embedded() {
        for p in builtin_packages() {
            assert_eq!(
                p.manifest().get("module").is_some(),
                p.module().is_some(),
                "{}: `module` must name a .ts or .tsx file at the top of the package",
                p.dir()
            );
        }
    }

    #[test]
    fn bundled_files_are_found_by_directory_and_name() {
        let bundle =
            format!("{FILE_MARKER}a/m.ts\nexport const a = 1;\n\n{FILE_MARKER}b/m.ts\nb\n");
        assert_eq!(bundled_file(&bundle, "a", "m.ts"), Some("export const a = 1;\n\n"));
        assert_eq!(bundled_file(&bundle, "b", "m.ts"), Some("b\n"));
        assert_eq!(bundled_file(&bundle, "b", "n.ts"), None);
    }

    #[test]
    fn dialect_lookups_follow_the_manifest() {
        for p in builtin_packages() {
            for dialect in ["compose", "swiftui", "flutter"] {
                assert_eq!(
                    by_dialect_name(dialect, p.component()).map(BuiltinPackage::dir),
                    Some(p.dir())
                );
                for alias in p.aliases(dialect) {
                    assert_eq!(
                        by_dialect_name(dialect, alias).map(BuiltinPackage::dir),
                        Some(p.dir())
                    );
                }
                let events =
                    p.dialect(dialect).and_then(|d| d.get("events")).and_then(Value::as_object);
                for (from, to) in events.into_iter().flatten() {
                    assert_eq!(p.canonical_event(dialect, from), to.as_str().unwrap_or_default());
                    assert!(
                        p.manifest()
                            .get("events")
                            .and_then(|e| e.get(to.as_str().unwrap_or_default()))
                            .is_some(),
                        "{}: dialects.{dialect}.events maps {from} to an undeclared event",
                        p.dir()
                    );
                }
                assert_eq!(p.canonical_event(dialect, "onUnmapped"), "onUnmapped");
            }
        }
        assert!(by_dialect_name("swiftui", "").is_none());
    }

    #[test]
    fn fence_and_route_lookups_follow_the_manifest() {
        for p in builtin_packages() {
            for fence in aot_strings(p, "markdown_fences") {
                assert_eq!(by_markdown_fence(fence).map(BuiltinPackage::dir), Some(p.dir()));
            }
            for ext in aot_strings(p, "route_extensions") {
                let file = format!("chart{ext}");
                assert_eq!(route_extension_of(&file).map(|(_, p)| p.dir()), Some(p.dir()));
                assert!(route_extension_of(ext).is_none(), "a bare `{ext}` is not a route");
            }
        }
        assert!(by_markdown_fence("").is_none());
        assert!(by_markdown_fence("rust").is_none());
        assert!(route_extension_of("index.tsx").is_none());
    }
}
