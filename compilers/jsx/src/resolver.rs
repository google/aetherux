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

//! How the compiler reads files: the [`FileResolver`] abstraction, its disk
//! and in-memory implementations, the lexical path rules relative imports
//! follow, and the CLI's dependency preloader.

use oxc_allocator::Allocator;
use oxc_ast::ast::Statement;
use oxc_parser::Parser;
use oxc_span::SourceType;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Abstraction for reading file contents from disk or in-memory caches.
pub trait FileResolver: Send + Sync {
    fn read_to_string(&self, path: &Path) -> Result<String, std::io::Error>;

    /// Whether `uri` is exported by a route in the same app (`export const mcpApp = { uri }`).
    fn is_known_mcp_app_uri(&self, _uri: &str) -> bool {
        false
    }

    /// Optional app `icons` configuration (`aether_app_config.json`) provided by the host/bundler.
    fn icons_config(&self) -> Option<&aether_common::icons_config::IconsConfig> {
        None
    }

    /// Canonical filesystem path for `path` when backed by disk, used to guard
    /// against symlinks escaping the source root. Virtual resolvers return `None`.
    fn canonical_path(&self, _path: &Path) -> Option<PathBuf> {
        None
    }
}

/// Standard disk file resolver.
pub struct DiskFileResolver;

impl FileResolver for DiskFileResolver {
    fn read_to_string(&self, path: &Path) -> Result<String, std::io::Error> {
        std::fs::read_to_string(path)
    }

    fn canonical_path(&self, path: &Path) -> Option<PathBuf> {
        std::fs::canonicalize(path).ok()
    }
}

/// Wraps a [`FileResolver`] with the set of same-app `ui://` URIs exported via
/// `export const mcpApp = { uri: 'ui://...' }` and optional pre-parsed [`IconsConfig`].
pub struct KnownMcpAppsResolver<'a, R: FileResolver + ?Sized> {
    inner: &'a R,
    known_uris: &'a std::collections::BTreeSet<String>,
    icons_config: Option<&'a aether_common::icons_config::IconsConfig>,
}

impl<'a, R: FileResolver + ?Sized> KnownMcpAppsResolver<'a, R> {
    pub fn new(inner: &'a R, known_uris: &'a std::collections::BTreeSet<String>) -> Self {
        Self { inner, known_uris, icons_config: None }
    }

    pub fn with_icons_config(
        mut self,
        icons_config: Option<&'a aether_common::icons_config::IconsConfig>,
    ) -> Self {
        self.icons_config = icons_config;
        self
    }
}

impl<R: FileResolver + ?Sized> FileResolver for KnownMcpAppsResolver<'_, R> {
    fn read_to_string(&self, path: &Path) -> Result<String, std::io::Error> {
        self.inner.read_to_string(path)
    }

    fn is_known_mcp_app_uri(&self, uri: &str) -> bool {
        self.known_uris.contains(uri)
    }

    fn icons_config(&self) -> Option<&aether_common::icons_config::IconsConfig> {
        self.icons_config.or_else(|| self.inner.icons_config())
    }

    fn canonical_path(&self, path: &Path) -> Option<PathBuf> {
        self.inner.canonical_path(path)
    }
}

/// In-memory file resolver for fast virtual dependency resolution. Lookup is
/// by exact key: callers key files the way the compiler asks for them (see
/// [`preload_dependencies`]).
pub struct MemoryFileResolver {
    files: HashMap<PathBuf, String>,
    known_mcp_app_uris: std::collections::HashSet<String>,
    icons_config: Option<aether_common::icons_config::IconsConfig>,
}

impl MemoryFileResolver {
    pub fn new(files: HashMap<PathBuf, String>) -> Self {
        Self { files, known_mcp_app_uris: std::collections::HashSet::new(), icons_config: None }
    }

    pub fn with_known_mcp_app_uris<I, S>(mut self, uris: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.known_mcp_app_uris = uris.into_iter().map(Into::into).collect();
        self
    }

    pub fn with_icons_config(
        mut self,
        icons_config: aether_common::icons_config::IconsConfig,
    ) -> Self {
        self.icons_config = Some(icons_config);
        self
    }
}

impl FileResolver for MemoryFileResolver {
    fn read_to_string(&self, path: &Path) -> Result<String, std::io::Error> {
        self.files.get(path).cloned().ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("File not found in Memory VFS: {}", path.display()),
            )
        })
    }

    fn is_known_mcp_app_uri(&self, uri: &str) -> bool {
        self.known_mcp_app_uris.contains(uri)
    }

    fn icons_config(&self) -> Option<&aether_common::icons_config::IconsConfig> {
        self.icons_config.as_ref()
    }
}

/// Resolves the app's [`IconsConfig`] from `resolver.icons_config()` first, falling back to
/// reading `aether_app_config.json` from `resolve_dir` (or its immediate parent when `resolve_dir`
/// is an app's `src/` directory). Reads `aether_app_config.json` directly from disk rather than
/// through `resolver.read_to_string` so import-confinement trackers on `FileResolver` see only
/// module imports inside `resolve_dir`.
pub fn load_icons_config_from_resolve_dir(
    resolve_dir: Option<&Path>,
    resolver: Option<&dyn FileResolver>,
) -> aether_common::icons_config::IconsConfig {
    if let Some(res) = resolver {
        if let Some(cfg) = res.icons_config() {
            return cfg.clone();
        }
    }
    let Some(rdir) = resolve_dir else {
        return aether_common::icons_config::IconsConfig::default();
    };
    let base = if rdir.is_file() { rdir.parent() } else { Some(rdir) };
    let Some(dir) = base else {
        return aether_common::icons_config::IconsConfig::default();
    };
    let mut candidates = vec![dir.join("aether_app_config.json")];
    if dir.file_name().and_then(|n| n.to_str()) == Some("src") {
        if let Some(parent) = dir.parent() {
            candidates.push(parent.join("aether_app_config.json"));
        }
    }
    for cand in candidates {
        let Ok(text) = std::fs::read_to_string(&cand) else {
            continue;
        };
        let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        if let Ok(mut ic) = aether_common::icons_config::IconsConfig::from_app_config(&json) {
            if let Some(app_dir) = cand.parent() {
                if app_dir.is_dir() {
                    let _ = ic.discover_dir_entries(app_dir);
                }
            }
            return ic;
        }
    }
    aether_common::icons_config::IconsConfig::default()
}

/// `path` with `.` segments dropped and `..` segments folded onto the segment
/// before them, so that `/app/./Header.tsx` and `/app/routes/../Header.tsx`
/// both name `/app/Header.tsx` -- as the module cache key, in diagnostics,
/// and as the walk's `file_path` while a component of the module is inlined.
/// Lexical only, like TypeScript's own module resolution; a `..` with
/// nothing before it to fold onto is kept, so the result can still be seen
/// to climb out of a relative root.
pub(crate) fn normalize_lexically(path: &Path) -> PathBuf {
    use std::path::Component;
    // The result is never longer than the input: one allocation, not one per
    // component pushed.
    let mut out = PathBuf::with_capacity(path.as_os_str().len());
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    out.pop();
                } else {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// The directory a compile's relative imports are confined to: the caller's
/// `resolve_dir` (the project's source root) when it gives one, else the
/// entry file's own directory. Lexical, like the resolution itself: a
/// symlink under the root that points outside it is the root owner's doing,
/// and an in-memory resolver has no filesystem to canonicalize against.
pub(crate) fn import_root(resolve_dir: Option<&Path>, file_path: &Path) -> PathBuf {
    normalize_lexically(
        resolve_dir.unwrap_or_else(|| file_path.parent().unwrap_or_else(|| Path::new(""))),
    )
}

/// Whether `path` lies inside `root`, both already normalized: `root` is a
/// component-wise prefix and what follows it does not climb out. Written out
/// because `Path::starts_with("")` holds for every path -- `../x` and
/// `/etc/passwd` included -- and an empty root is what an in-memory source
/// gets.
pub(crate) fn is_within(path: &Path, root: &Path) -> bool {
    use std::path::Component;
    match path.strip_prefix(root) {
        Ok(rest) => !rest
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_))),
        Err(_) => false,
    }
}

/// The paths the compiler tries, in order, for a relative import that
/// resolved to `requested`: the path itself when it has an extension, else
/// the script extensions and the directory index files.
fn module_candidates(requested: &Path) -> Vec<PathBuf> {
    if requested.extension().is_some() {
        return vec![requested.to_path_buf()];
    }
    let mut out = Vec::with_capacity(6);
    // A path with no final component (the empty root of an in-memory
    // source, or a bare `..`) has nothing to put an extension on:
    // `with_extension` would hand back the path itself.
    if requested.file_name().is_some() {
        out.extend(["tsx", "ts", "jsx", "js"].iter().map(|ext| requested.with_extension(ext)));
    }
    out.push(requested.join("index.tsx"));
    out.push(requested.join("index.ts"));
    out
}

/// The files a relative import that resolved to `requested` may be read
/// from, in probing order: [`module_candidates`] with every candidate
/// normalized and checked against `root` *after* expansion. Checking the
/// specifier alone is not enough: `requested.with_extension("tsx")` for a
/// `requested` that is the root itself (`import X from "."` at the root,
/// `".."` from a page) names `<root>.tsx`, a sibling of the root, which the
/// specifier check had already passed. This is the only place candidates
/// are expanded, so the compiler and the CLI preloader cannot disagree.
pub(crate) fn find_first_confined_candidate<F>(
    requested: &Path,
    root: &Path,
    mut exists: F,
) -> Option<PathBuf>
where
    F: FnMut(&Path) -> bool,
{
    if requested.extension().is_some() {
        let norm = normalize_lexically(requested);
        if is_within(&norm, root) {
            return Some(norm);
        }
        return None;
    }
    let mut first = None;
    if requested.file_name().is_some() {
        for ext in ["tsx", "ts", "jsx", "js"] {
            let candidate = requested.with_extension(ext);
            let norm = normalize_lexically(&candidate);
            if is_within(&norm, root) {
                if exists(&norm) {
                    return Some(norm);
                }
                if first.is_none() {
                    first = Some(norm);
                }
            }
        }
    }
    for index in ["index.tsx", "index.ts"] {
        let candidate = requested.join(index);
        let norm = normalize_lexically(&candidate);
        if is_within(&norm, root) {
            if exists(&norm) {
                return Some(norm);
            }
            if first.is_none() {
                first = Some(norm);
            }
        }
    }
    first
}

pub(crate) fn confined_candidates(requested: &Path, root: &Path) -> Vec<PathBuf> {
    module_candidates(requested)
        .into_iter()
        .map(|candidate| normalize_lexically(&candidate))
        .filter(|candidate| is_within(candidate, root))
        .collect()
}

/// The path of the `module` a local package folder's manifest names, when it
/// stays inside the folder.
pub(crate) fn local_module_path(folder: &Path, manifest: &serde_json::Value) -> Option<PathBuf> {
    let folder = normalize_lexically(folder);
    let path = normalize_lexically(&folder.join(manifest.get("module")?.as_str()?));
    is_within(&path, &folder).then_some(path)
}

/// Confined on-disk marker files for a local native view package directory or
/// single-file HTML template (`src/native_views/<View>/...`), matching
/// `tools/native_view_packages.py` (`MANIFEST_NAME` and `infer_implicit_manifest`).
pub(crate) fn confined_native_view_candidates(requested: &Path, root: &Path) -> Vec<PathBuf> {
    if requested.extension().is_some() {
        return Vec::new();
    }
    let Some(view) = requested.file_name().and_then(|n| n.to_str()).filter(|s| !s.is_empty())
    else {
        return Vec::new();
    };
    let rels: [String; 22] = [
        "aether_native_view.json".to_owned(),
        "index.d.ts".to_owned(),
        "web.mjs".to_owned(),
        "web.js".to_owned(),
        "web.html".to_owned(),
        "web/web.html".to_owned(),
        "fallback.tsx".to_owned(),
        "android.kt".to_owned(),
        format!("{view}.kt"),
        format!("android/{view}.kt"),
        "android/android.kt".to_owned(),
        "ios.swift".to_owned(),
        format!("{view}.swift"),
        format!("ios/{view}.swift"),
        "ios/ios.swift".to_owned(),
        "macos.swift".to_owned(),
        format!("macos/{view}.swift"),
        "macos/macos.swift".to_owned(),
        "flutter.dart".to_owned(),
        format!("{view}.dart"),
        format!("flutter/{view}.dart"),
        "flutter/flutter.dart".to_owned(),
    ];
    let mut out = Vec::with_capacity(rels.len() + 1);
    for rel in rels {
        let candidate = normalize_lexically(&requested.join(rel));
        if is_within(&candidate, root) {
            out.push(candidate);
        }
    }
    let single_html = normalize_lexically(&requested.with_extension("html"));
    if is_within(&single_html, root) {
        out.push(single_html);
    }
    out
}

/// React Native libraries outside `react-native` itself whose components the
/// lowering maps onto native nodes (`SafeAreaView`, `Svg` in
/// `lower_host_element`). Any other `react-native-*` package is a
/// third-party npm dependency the client shell cannot provide (AE1004).
const ALLOWED_REACT_NATIVE_LIBRARIES: &[&str] =
    &["react-native-safe-area-context", "react-native-svg"];

/// Whether `src_path_str` is an Expo module: `expo`, `expo/...`, `expo-*`
/// or `@expo/*` -- not merely any name that begins with "expo"
/// (`exponential-backoff`, `expose-loader`).
pub(crate) fn is_expo_module(src_path_str: &str) -> bool {
    src_path_str == "expo"
        || src_path_str.starts_with("expo/")
        || src_path_str.starts_with("expo-")
        || src_path_str.starts_with("@expo/")
}

/// Whether `src_path_str` names a built-in framework/runtime module or a
/// registered native view package (`@aether/*` or configured package) that the
/// Aether client shell provides without local file resolution.
pub(crate) fn is_builtin_allowed_module(src_path_str: &str) -> bool {
    matches!(
        src_path_str,
        "aether"
            | "Aether"
            | "aetherux"
            | "aether/host"
            | "@aether/client"
            | "@aether/ui"
            | "@aetherux/client"
            | "@aetherux/react"
            | "@aetherux/react-bridge"
            | "react"
            | "react/jsx-runtime"
            | "react/jsx-dev-runtime"
            | "react-dom"
            | "react-dom/client"
            | "react-error-boundary"
            | "react-native"
            | "react-router"
            | "react-router-dom"
            | "clsx"
            | "clsx/lite"
            | "classnames"
            | "react-i18next"
            | "i18next"
            | "@stylexjs/stylex"
            | "stylex"
            | "lucide-react"
            | "lucide-react-native"
    ) || ALLOWED_REACT_NATIVE_LIBRARIES.contains(&src_path_str)
        || is_expo_module(src_path_str)
        || aether_web_ssr::native_views::is_registered_native_view_package(src_path_str)
}

/// Whether `import_decl` is purely a TypeScript type-only import
/// (`import type ...` or `import { type A, type B } from ...`).
pub(crate) fn is_type_only_import(import_decl: &oxc_ast::ast::ImportDeclaration<'_>) -> bool {
    if import_decl.import_kind.is_type() {
        return true;
    }
    if let Some(specs) = &import_decl.specifiers {
        if !specs.is_empty()
            && specs.iter().all(|s| {
                matches!(
                    s,
                    oxc_ast::ast::ImportDeclarationSpecifier::ImportSpecifier(named)
                        if named.import_kind.is_type()
                )
            })
        {
            return true;
        }
    }
    false
}

/// Whether `export_from` is purely a TypeScript type-only re-export
/// (`export type { ... } from ...` or `export { type A } from ...`).
pub(crate) fn is_type_only_reexport(export_from: &oxc_ast::ast::ExportFromDeclaration<'_>) -> bool {
    export_from.export_kind.is_type()
        || (!export_from.specifiers.is_empty()
            && export_from.specifiers.iter().all(|s| s.export_kind.is_type()))
}

/// Parsed `compilerOptions.baseUrl` and `compilerOptions.paths` mappings from a
/// project's `tsconfig.json`.
#[derive(Clone, Debug, Default)]
pub(crate) struct TsConfigPaths {
    pub(crate) base_url: Option<PathBuf>,
    pub(crate) paths: Vec<(String, Vec<String>)>,
}

impl TsConfigPaths {
    pub(crate) fn from_json_str(text: &str) -> Self {
        let cleaned = strip_jsonc(text);
        let Ok(root_val) = serde_json::from_str::<serde_json::Value>(&cleaned) else {
            return Self::default();
        };
        let compiler_options = root_val.get("compilerOptions").and_then(|v| v.as_object());
        let base_url = compiler_options
            .and_then(|co| co.get("baseUrl"))
            .and_then(|v| v.as_str())
            .map(PathBuf::from);
        let mut paths = Vec::new();
        if let Some(paths_obj) =
            compiler_options.and_then(|co| co.get("paths")).and_then(|v| v.as_object())
        {
            for (pattern, targets_val) in paths_obj {
                if let Some(arr) = targets_val.as_array() {
                    let targets: Vec<String> =
                        arr.iter().filter_map(|item| item.as_str().map(str::to_owned)).collect();
                    if !targets.is_empty() {
                        paths.push((pattern.clone(), targets));
                    }
                }
            }
        }
        Self { base_url, paths }
    }

    /// The targets `specifier` maps to, in order, under TypeScript's `paths`
    /// semantics: only the single best pattern applies -- an exact
    /// (wildcard-free) match wins, otherwise the matching `*` pattern with
    /// the longest prefix (the first declared on a tie). Empty when no
    /// pattern matches.
    pub(crate) fn match_paths(&self, import_root: &Path, specifier: &str) -> Vec<PathBuf> {
        let base_dir = match &self.base_url {
            Some(base) => normalize_lexically(&import_root.join(base)),
            None => import_root.to_path_buf(),
        };
        // (prefix length, targets, text the `*` matched); `None` prefix
        // length for an exact match.
        let mut best: Option<(Option<usize>, &Vec<String>, &str)> = None;
        for (pattern, targets) in &self.paths {
            if let Some((prefix, suffix)) = pattern.split_once('*') {
                if specifier.starts_with(prefix)
                    && specifier.ends_with(suffix)
                    && specifier.len() >= prefix.len() + suffix.len()
                {
                    let better = match best {
                        None => true,
                        Some((None, ..)) => false,
                        Some((Some(len), ..)) => prefix.len() > len,
                    };
                    if better {
                        let matched = &specifier[prefix.len()..specifier.len() - suffix.len()];
                        best = Some((Some(prefix.len()), targets, matched));
                    }
                }
            } else if pattern == specifier {
                best = Some((None, targets, ""));
                break;
            }
        }
        let Some((_, targets, matched)) = best else {
            return Vec::new();
        };
        targets
            .iter()
            .map(|target| normalize_lexically(&base_dir.join(target.replace('*', matched))))
            .collect()
    }
}

/// Whether a non-relative specifier is a bare package name (`lodash`,
/// `@scope/pkg`) rather than a project alias (`@/...`, `~/...`, `/...`).
/// A bare name that a `tsconfig.json` `paths` pattern maps to no existing
/// in-root file is not a project module: it falls through to `baseUrl` and
/// then to the bare-npm diagnostic (AE1004), in the compiler and the
/// preloader alike.
pub(crate) fn is_bare_package_specifier(specifier: &str) -> bool {
    !(specifier.starts_with('.')
        || specifier.starts_with("@/")
        || specifier.starts_with("~/")
        || specifier.starts_with('/'))
}

/// Strips `//` line comments, `/* ... */` block comments, and trailing commas
/// before `}` or `]` from JSONC (`tsconfig.json`) text.
fn strip_jsonc(input: &str) -> String {
    let mut no_comments = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    let mut in_string = false;
    let mut escaped = false;
    while let Some(ch) = chars.next() {
        if in_string {
            no_comments.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
        } else if ch == '"' {
            in_string = true;
            no_comments.push(ch);
        } else if ch == '/' && chars.peek() == Some(&'/') {
            let _ = chars.next();
            while let Some(&c) = chars.peek() {
                if c == '\n' {
                    break;
                }
                let _ = chars.next();
            }
        } else if ch == '/' && chars.peek() == Some(&'*') {
            let _ = chars.next();
            while let Some(c) = chars.next() {
                if c == '*' && chars.peek() == Some(&'/') {
                    let _ = chars.next();
                    break;
                }
            }
        } else {
            no_comments.push(ch);
        }
    }
    let mut out = String::with_capacity(no_comments.len());
    let bytes = no_comments.as_bytes();
    let mut in_str = false;
    let mut esc = false;
    for (idx, ch) in no_comments.char_indices() {
        if in_str {
            out.push(ch);
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == '"' {
                in_str = false;
            }
        } else if ch == '"' {
            in_str = true;
            out.push(ch);
        } else if ch == ',' {
            let rest = &bytes[idx + 1..];
            let next_non_ws = rest.iter().copied().find(|b| !b.is_ascii_whitespace());
            if matches!(next_non_ws, Some(b'}' | b']')) {
                continue;
            }
            out.push(ch);
        } else {
            out.push(ch);
        }
    }
    out
}

/// Reads `entry` and, transitively, every project module it imports or
/// re-exports into a map for a [`MemoryFileResolver`] -- the CLI's way of
/// paying its I/O before the compile it times.
///
/// The map is keyed the way the compiler will ask: `entry` under the path
/// given, everything else under its lexically normalized path. What is
/// loaded covers what the compiler reads, so a preloaded compile and a disk
/// compile see the same files: relative specifiers and project aliases
/// (`@/...`, `~/...`, `/...`, `tsconfig.json` `paths` and `baseUrl`) resolve
/// as the compiler resolves them, candidates are probed in the compiler's
/// order ([`confined_candidates`]), `.json` imports are loaded (the compiler
/// seeds state from them), `tsconfig.json` is loaded only once a
/// non-relative specifier needs it, type-only imports, built-in modules and
/// non-script files are skipped, local native view directories inside
/// `resolve_dir` record their first readable marker file, and nothing outside
/// `resolve_dir` -- or the entry file's directory without one -- is read,
/// because the compiler refuses such an import (AE1061) and loading it would
/// only widen what the process touches. A module that cannot be read is
/// left out rather than failing the preload: the compiler reports it with a
/// span (AE1062, AE1063). Only an unreadable entry file is an error.
pub fn preload_dependencies(
    entry: &Path,
    resolve_dir: Option<&Path>,
) -> Result<HashMap<PathBuf, String>, String> {
    let root = import_root(resolve_dir, entry);
    let content = std::fs::read_to_string(entry)
        .map_err(|e| format!("Preload error reading {}: {}", entry.display(), e))?;
    let mut files: HashMap<PathBuf, String> = HashMap::new();
    let mut tsconfig: Option<TsConfigPaths> = None;
    let mut pending = vec![(entry.to_path_buf(), content)];
    while let Some((path, content)) = pending.pop() {
        if files.contains_key(&path) {
            continue;
        }
        let imports = module_imports(&path, &content);
        files.insert(path.clone(), content);
        let dir = path.parent().unwrap_or_else(|| Path::new(""));
        for source in imports {
            if is_builtin_allowed_module(&source) {
                continue;
            }
            let base_requests: Vec<PathBuf> = if source.starts_with('.') {
                vec![normalize_lexically(&dir.join(&source))]
            } else {
                if tsconfig.is_none() && !root.as_os_str().is_empty() {
                    let tsconfig_path = normalize_lexically(&root.join("tsconfig.json"));
                    if let Ok(text) = std::fs::read_to_string(&tsconfig_path) {
                        let parsed = TsConfigPaths::from_json_str(&text);
                        files.insert(tsconfig_path, text);
                        tsconfig = Some(parsed);
                    } else {
                        tsconfig = Some(TsConfigPaths::default());
                    }
                }
                let mut candidates = Vec::new();
                if let Some(ts) = &tsconfig {
                    candidates.extend(ts.match_paths(&root, &source));
                }
                // As in the compiler: a mapped bare package name whose
                // mapping stays inside the root also tries the fallbacks
                // below when no mapped target exists (probing stops at the
                // first one that does).
                let fall_through = candidates.is_empty()
                    || (is_bare_package_specifier(&source)
                        && candidates.first().is_some_and(|first| is_within(first, &root)));
                if fall_through {
                    if source.starts_with("@/") || source.starts_with("~/") {
                        let rest = &source[2..];
                        if !rest.is_empty() {
                            candidates.push(normalize_lexically(&root.join(rest)));
                            if !root.as_os_str().is_empty()
                                && root.file_name() != Some(std::ffi::OsStr::new("src"))
                            {
                                candidates.push(normalize_lexically(&root.join("src").join(rest)));
                            }
                        }
                    } else if source.starts_with('/') && !source.starts_with("//") {
                        let rest = source.trim_start_matches('/');
                        if !rest.is_empty() {
                            let raw = normalize_lexically(Path::new(&source));
                            if !root.as_os_str().is_empty() && is_within(&raw, &root) {
                                candidates.push(raw);
                            } else {
                                candidates.push(normalize_lexically(&root.join(rest)));
                            }
                        }
                    } else if let Some(ts) = &tsconfig {
                        if let Some(base_url) = &ts.base_url {
                            let base_dir = normalize_lexically(&root.join(base_url));
                            candidates.push(normalize_lexically(&base_dir.join(&source)));
                        }
                    }
                }
                candidates
            };
            for requested in base_requests {
                if !is_within(&requested, &root) {
                    continue;
                }
                if source.ends_with(".json") {
                    if let Ok(json) = std::fs::read_to_string(&requested) {
                        files.insert(requested, json);
                        break;
                    }
                    continue;
                }
                let mut loaded = false;
                if requested.extension().is_none() {
                    let manifest_cand =
                        normalize_lexically(&requested.join("aether_native_view.json"));
                    if is_within(&manifest_cand, &root) {
                        if files.contains_key(&manifest_cand) {
                            loaded = true;
                        } else if let Ok(text) = std::fs::read_to_string(&manifest_cand) {
                            let module = serde_json::from_str::<serde_json::Value>(&text)
                                .ok()
                                .and_then(|m| local_module_path(&requested, &m));
                            if let Some(path) = module {
                                if let Ok(text) = std::fs::read_to_string(&path) {
                                    pending.push((path, text));
                                }
                            }
                            files.insert(manifest_cand, text);
                            loaded = true;
                        }
                    }
                }
                if !loaded {
                    for candidate in confined_candidates(&requested, &root) {
                        if files.contains_key(&candidate)
                            || SourceType::from_path(&candidate).is_err()
                        {
                            loaded = files.contains_key(&candidate);
                            break;
                        }
                        if let Ok(text) = std::fs::read_to_string(&candidate) {
                            pending.push((candidate, text));
                            loaded = true;
                            break;
                        }
                    }
                }
                if !loaded {
                    for nv_cand in confined_native_view_candidates(&requested, &root) {
                        if files.contains_key(&nv_cand) {
                            loaded = true;
                            break;
                        }
                        if let Ok(text) = std::fs::read_to_string(&nv_cand) {
                            files.insert(nv_cand, text);
                            loaded = true;
                            break;
                        }
                    }
                }
                if loaded {
                    break;
                }
            }
        }
    }
    Ok(files)
}

/// The runtime import and re-export sources of a module, or none when it
/// does not parse (the compiler reports the syntax error).
fn module_imports(path: &Path, content: &str) -> Vec<String> {
    let allocator = Allocator::default();
    let source_type = SourceType::from_path(path).unwrap_or(SourceType::tsx());
    let parsed = Parser::new(&allocator, content, source_type).parse();
    if !parsed.diagnostics.is_empty() {
        return Vec::new();
    }
    parsed
        .program
        .body
        .iter()
        .filter_map(|item| match item {
            Statement::ImportDeclaration(import_decl) if !is_type_only_import(import_decl) => {
                Some(import_decl.source.value.to_string())
            }
            Statement::ExportFromDeclaration(export_from)
                if !is_type_only_reexport(export_from) =>
            {
                Some(export_from.source.value.to_string())
            }
            Statement::ExportAllDeclaration(export_all) if !export_all.export_kind.is_type() => {
                Some(export_all.source.value.to_string())
            }
            _ => None,
        })
        .collect()
}

/// Extracts the `ui://` resource URI from an `export const mcpApp = { uri: 'ui://...' }`
/// declaration in `content`, when one is statically present.
pub fn scan_exported_mcp_app_uri(path: &Path, content: &str) -> Option<String> {
    if !content.contains("mcpApp") {
        return None;
    }
    let allocator = Allocator::default();
    let source_type = SourceType::from_path(path).unwrap_or(SourceType::tsx());
    let parsed = Parser::new(&allocator, content, source_type).parse();
    if !parsed.diagnostics.is_empty() {
        return None;
    }
    fn unwrap_expr<'a>(
        mut expr: &'a oxc_ast::ast::Expression<'a>,
    ) -> &'a oxc_ast::ast::Expression<'a> {
        use oxc_ast::ast::Expression;
        loop {
            match expr {
                Expression::ParenthesizedExpression(p) => expr = &p.expression,
                Expression::TSAsExpression(a) => expr = &a.expression,
                Expression::TSSatisfiesExpression(s) => expr = &s.expression,
                Expression::TSTypeAssertion(t) => expr = &t.expression,
                Expression::TSNonNullExpression(n) => expr = &n.expression,
                _ => return expr,
            }
        }
    }
    for stmt in &parsed.program.body {
        let Statement::ExportDeclaration(export_decl) = stmt else {
            continue;
        };
        let oxc_ast::ast::Declaration::VariableDeclaration(var_decl) = &export_decl.declaration
        else {
            continue;
        };
        for decl in &var_decl.declarations {
            let oxc_ast::ast::BindingPattern::BindingIdentifier(ident) = &decl.id else {
                continue;
            };
            if ident.name != "mcpApp" {
                continue;
            }
            let Some(init) = &decl.init else {
                continue;
            };
            let oxc_ast::ast::Expression::ObjectExpression(obj) = unwrap_expr(init) else {
                continue;
            };
            for prop in &obj.properties {
                let oxc_ast::ast::ObjectPropertyKind::ObjectProperty(p) = prop else {
                    continue;
                };
                if p.computed {
                    continue;
                }
                let key = match &p.key {
                    oxc_ast::ast::PropertyKey::StaticIdentifier(k) => Some(k.name.as_str()),
                    oxc_ast::ast::PropertyKey::StringLiteral(s) => Some(s.value.as_str()),
                    _ => None,
                };
                if key != Some("uri") {
                    continue;
                }
                let uri_opt = match unwrap_expr(&p.value) {
                    oxc_ast::ast::Expression::StringLiteral(s) => Some(s.value.as_str()),
                    oxc_ast::ast::Expression::TemplateLiteral(t) if t.expressions.is_empty() => {
                        t.quasis.first().and_then(|q| q.value.cooked.as_deref())
                    }
                    _ => None,
                };
                if let Some(uri) = uri_opt {
                    if uri.starts_with("ui://") && uri.len() > "ui://".len() {
                        return Some(uri.to_string());
                    }
                }
            }
        }
    }
    None
}

/// `compiler.component_libraries` (or `componentLibraries`) of the nearest
/// `aether_app_config.json` in `start` or a directory above it -- the
/// libraries a compile uses when the caller names none
/// ([`crate::CompileOptions::component_libraries`]). Empty when there is no
/// such file or it names none.
pub fn component_libraries_from_app_config(start: &Path) -> Vec<String> {
    let mut dir = if start.is_dir() { Some(start) } else { start.parent() };
    while let Some(d) = dir {
        if let Ok(text) = std::fs::read_to_string(d.join("aether_app_config.json")) {
            let parsed: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
            let compiler = parsed.get("compiler");
            let list = compiler
                .and_then(|c| c.get("component_libraries").or_else(|| c.get("componentLibraries")))
                .and_then(serde_json::Value::as_array);
            return list
                .map(|items| {
                    items
                        .iter()
                        .filter_map(serde_json::Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
        }
        dir = d.parent();
    }
    Vec::new()
}

/// [`preload_dependencies`] for configured component libraries: each one
/// written from the source root (`./components/ui`, `/components/ui`,
/// `@/components/ui`) is found under the import root of `entry` and read
/// with everything it imports. A library that cannot be found is left out;
/// the compile reports it (AE1062).
pub fn preload_component_libraries(
    libraries: &[String],
    entry: &Path,
    resolve_dir: Option<&Path>,
) -> HashMap<PathBuf, String> {
    let root = import_root(resolve_dir, entry);
    let mut files = HashMap::new();
    for spec in libraries {
        let rest = spec.trim();
        let rest = rest
            .strip_prefix("./")
            .or_else(|| rest.strip_prefix("@/"))
            .or_else(|| rest.strip_prefix("~/"))
            .unwrap_or(rest)
            .trim_start_matches('/');
        if rest.is_empty() {
            continue;
        }
        let base = normalize_lexically(&root.join(rest));
        if !is_within(&base, &root) {
            continue;
        }
        let found = confined_candidates(&base, &root).into_iter().find(|c| c.is_file());
        if let Some(found) = found {
            if let Ok(more) = preload_dependencies(&found, Some(&root)) {
                files.extend(more);
            }
        }
    }
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_paths_are_normalized_lexically() {
        for (input, expected) in [
            ("/app/./Header.tsx", "/app/Header.tsx"),
            ("/app/routes/../Header.tsx", "/app/Header.tsx"),
            ("src/jsx/./TutorialHeader", "src/jsx/TutorialHeader"),
            ("../../shared/Card", "../../shared/Card"),
            ("a/../../b", "../b"),
        ] {
            assert_eq!(normalize_lexically(Path::new(input)), PathBuf::from(expected), "{input}");
        }
    }

    #[test]
    fn containment_is_component_wise_and_never_climbs_out() {
        let inside = [
            ("/app", "/app/jsx/Header.tsx"),
            ("/app", "/app"),
            ("src", "src/jsx/a.tsx"),
            ("", "components/Card.tsx"),
        ];
        for (root, path) in inside {
            assert!(
                is_within(Path::new(path), Path::new(root)),
                "{path} should be inside {root:?}"
            );
        }
        let outside = [
            ("/app", "/application/x.tsx"),
            ("/app", "/etc/passwd"),
            ("/app", "/x"),
            ("src", "../etc/passwd.json"),
            ("src", "/etc/passwd"),
            ("", "../x"),
            ("", "/etc/passwd"),
        ];
        for (root, path) in outside {
            assert!(
                !is_within(Path::new(path), Path::new(root)),
                "{path} should be outside {root:?}"
            );
        }
    }

    #[test]
    fn candidates_are_confined_after_expansion_not_before() {
        // The root itself passes the specifier check; the extension probes
        // of the root name its sibling `<root>.tsx`, which must not be one.
        let root = Path::new("/app/src");
        let inside: Vec<PathBuf> = confined_candidates(root, root);
        assert_eq!(
            inside,
            vec![PathBuf::from("/app/src/index.tsx"), PathBuf::from("/app/src/index.ts")]
        );
        // An ordinary module keeps the full probing order.
        let card: Vec<PathBuf> = confined_candidates(Path::new("/app/src/Card"), root);
        assert_eq!(
            card,
            ["Card.tsx", "Card.ts", "Card.jsx", "Card.js", "Card/index.tsx", "Card/index.ts"]
                .iter()
                .map(|c| root.join(c))
                .collect::<Vec<_>>()
        );
        // A path with an extension is its own single candidate.
        assert_eq!(
            confined_candidates(Path::new("/app/src/data.json"), root),
            vec![PathBuf::from("/app/src/data.json")]
        );
        // Explicit `.mjs` imports resolve directly as their own candidate.
        assert_eq!(
            confined_candidates(Path::new("/app/src/lib/math.mjs"), root),
            vec![PathBuf::from("/app/src/lib/math.mjs")]
        );
        // The empty root of an in-memory source: `.` is the root, `index.tsx`
        // is inside it, nothing climbs out.
        assert_eq!(
            confined_candidates(Path::new(""), Path::new("")),
            vec![PathBuf::from("index.tsx"), PathBuf::from("index.ts")]
        );
    }

    #[test]
    fn import_root_is_the_resolve_dir_or_the_files_directory() {
        assert_eq!(
            import_root(Some(Path::new("/proj/src/")), Path::new("/proj/src/jsx/a.tsx")),
            PathBuf::from("/proj/src")
        );
        assert_eq!(
            import_root(None, Path::new("/proj/src/jsx/a.tsx")),
            PathBuf::from("/proj/src/jsx")
        );
        assert_eq!(import_root(None, Path::new("in_memory.tsx")), PathBuf::from(""));
    }

    #[test]
    fn tsconfig_paths_apply_only_the_best_pattern() {
        let ts = TsConfigPaths::from_json_str(
            r#"{"compilerOptions": {"paths": {
                "*": ["src/*"],
                "@ui/*": ["src/components/*", "src/legacy/*"],
                "@ui/Button": ["src/special/Button.tsx"],
                "@u*": ["src/u/*"]
            }}}"#,
        );
        let root = Path::new("/app");
        // The longest wildcard prefix wins over `*` and `@u*`, declared
        // before it or not; only its targets, in order.
        assert_eq!(
            ts.match_paths(root, "@ui/Card"),
            vec![PathBuf::from("/app/src/components/Card"), PathBuf::from("/app/src/legacy/Card")]
        );
        // An exact match wins over every wildcard.
        assert_eq!(
            ts.match_paths(root, "@ui/Button"),
            vec![PathBuf::from("/app/src/special/Button.tsx")]
        );
        assert_eq!(ts.match_paths(root, "@utils"), vec![PathBuf::from("/app/src/u/tils")]);
        assert_eq!(ts.match_paths(root, "lodash"), vec![PathBuf::from("/app/src/lodash")]);
        assert!(TsConfigPaths::default().match_paths(root, "lodash").is_empty());
    }

    #[test]
    fn bare_package_specifiers_exclude_project_aliases() {
        for bare in ["lodash", "@scope/pkg", "@ui/Button", "app-config"] {
            assert!(is_bare_package_specifier(bare), "{bare}");
        }
        for alias in ["@/x", "~/x", "/src/x", "./x", "../x"] {
            assert!(!is_bare_package_specifier(alias), "{alias}");
        }
    }

    #[test]
    fn builtin_modules_match_exactly() {
        for allowed in [
            "aether",
            "aetherux",
            "aether/host",
            "@aether/client",
            "@aether/ui",
            "@aether/lottie",
            "@aether/maps",
            "@aether/media-player",
            "@aether/three-live",
            "@aetherux/client",
            "@aetherux/react",
            "@aetherux/react-bridge",
            "expo",
            "expo-haptics",
            "expo/config",
            "@expo/vector-icons",
            "react-native",
            "react-native-safe-area-context",
            "react-native-svg",
        ] {
            assert!(is_builtin_allowed_module(allowed), "{allowed}");
        }
        for forbidden in [
            "@aether/nonexistent",
            "@aetherux/nonexistent",
            "exponential-backoff",
            "expose-loader",
            "expound",
            "export-to-csv",
            "react-native-reanimated",
            "react-native-maps",
        ] {
            assert!(!is_builtin_allowed_module(forbidden), "{forbidden}");
        }
    }

    #[test]
    fn preload_dependencies_loads_explicit_mjs_imports() {
        let dir = std::env::temp_dir().join(format!("aether_preload_mjs_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let src = dir.join("src");
        std::fs::create_dir_all(src.join("lib")).unwrap();
        let entry = src.join("index.tsx");
        let helper = src.join("lib").join("math.mjs");
        std::fs::write(
            &entry,
            "import { double } from './lib/math.mjs';\nexport default () => double(2);\n",
        )
        .unwrap();
        std::fs::write(&helper, "export function double(n) { return n * 2; }\n").unwrap();

        let files = preload_dependencies(&entry, Some(&src)).unwrap();
        assert!(files.contains_key(&helper), "expected {} in {:?}", helper.display(), files.keys());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
