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

//! An app's web runtime plan: which plugins its runtime bundles and which its
//! pages load as lazy chunks, resolved from its `aether_app_config.json`
//! (`web.plugins`) against the plugin manifest (`client/web/runtime/plugins.json`).
//!
//! The manifest is the one description of the runtime's plugins. This crate is
//! the one reading of it: the runtime builder ([`build`]), the SSR (preload
//! order, head plugins), the server and `aether_bundler` all resolve through
//! [`resolve`], so a bundle and the pages that load it cannot disagree.
//!
//! Resolution starts from nothing: an app with no `web.plugins` ships only the
//! core (`src/aether.ts`). Everything else is there because the config enables
//! it, because something enabled requires it, because the app's routes or
//! settings need it (`sandbox` for untrusted routes, `grpc`, `notifications`),
//! or because the build is a development build (`sse`). Each addition is
//! recorded with its reason ([`Plan::auto_added`]).

pub mod build;

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::OnceLock;

const MANIFEST_JSON: &str = include_str!(env!("AETHER_PLUGIN_MANIFEST_PATH"));

/// How a plugin ships: in the main runtime, or as a separate chunk pages
/// preload when they use it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Load {
    Bundle,
    Lazy,
}

impl Load {
    pub fn as_str(self) -> &'static str {
        match self {
            Load::Bundle => "bundle",
            Load::Lazy => "lazy",
        }
    }
}

/// How a lazy chunk is built.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct ChunkSpec {
    /// esbuild `--format` (`esm` unless set).
    #[serde(default)]
    pub format: Option<String>,
    /// Extra esbuild flags.
    #[serde(default)]
    pub flags: Vec<String>,
    /// The chunk loads the sandbox runner (`SANDBOX_RUNNER_URL`).
    #[serde(default)]
    pub sandbox_runner: bool,
}

/// One plugin in the manifest.
#[derive(Clone, Debug, Deserialize)]
pub struct PluginSpec {
    pub name: String,
    /// The ways it can ship; the first is what `true` means.
    pub load: Vec<Load>,
    #[serde(default)]
    pub requires: Vec<String>,
    #[serde(default)]
    pub optional: Vec<String>,
    /// Always present in development builds.
    #[serde(default)]
    pub dev: bool,
    /// Not settable from `web.plugins`.
    #[serde(default)]
    pub internal: bool,
    /// An export of the plugin module the entry calls after importing it.
    #[serde(default)]
    pub init: Option<String>,
    #[serde(default)]
    pub chunk: ChunkSpec,
}

impl PluginSpec {
    pub fn default_load(&self) -> Load {
        self.load[0]
    }
    pub fn can(&self, load: Load) -> bool {
        self.load.contains(&load)
    }
}

/// The plugin manifest (`client/web/runtime/plugins.json`).
#[derive(Clone, Debug, Deserialize)]
pub struct Manifest {
    pub plugins: Vec<PluginSpec>,
    /// Modules under `src/plugins/` that plugins import but that are not plugins.
    #[serde(default)]
    pub helpers: Vec<String>,
}

impl Manifest {
    pub fn parse(json: &str) -> Result<Self, String> {
        let m: Manifest =
            serde_json::from_str(json).map_err(|e| format!("invalid plugin manifest: {e}"))?;
        m.validate()?;
        Ok(m)
    }

    fn validate(&self) -> Result<(), String> {
        let mut seen = BTreeSet::new();
        for (i, p) in self.plugins.iter().enumerate() {
            if !seen.insert(p.name.as_str()) {
                return Err(format!("plugin manifest lists {:?} twice", p.name));
            }
            if p.load.is_empty() {
                return Err(format!("plugin manifest: {:?} has no `load`", p.name));
            }
            for r in &p.requires {
                let Some(rank) = self.rank(r) else {
                    return Err(format!("plugin manifest: {:?} requires unknown {r:?}", p.name));
                };
                if rank > i && self.plugins[rank].can(Load::Bundle) && p.can(Load::Bundle) {
                    return Err(format!(
                        "plugin manifest: {:?} requires {r:?}, which evaluates after it",
                        p.name
                    ));
                }
            }
            for o in &p.optional {
                if self.rank(o).is_none() {
                    return Err(format!(
                        "plugin manifest: {:?} lists unknown optional {o:?}",
                        p.name
                    ));
                }
            }
            if p.dev && !p.can(Load::Bundle) {
                return Err(format!("plugin manifest: dev plugin {:?} must be bundleable", p.name));
            }
        }
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<&PluginSpec> {
        self.plugins.iter().find(|p| p.name == name)
    }

    pub fn rank(&self, name: &str) -> Option<usize> {
        self.plugins.iter().position(|p| p.name == name)
    }

    /// Plugins that have a lazy chunk, in evaluation order.
    pub fn lazy_chunks(&self) -> impl Iterator<Item = &PluginSpec> {
        self.plugins.iter().filter(|p| p.can(Load::Lazy))
    }
}

/// The runtime's plugin manifest.
pub fn manifest() -> &'static Manifest {
    static M: OnceLock<Manifest> = OnceLock::new();
    M.get_or_init(|| Manifest::parse(MANIFEST_JSON).unwrap_or_else(|e| panic!("{e}")))
}

/// A plugin's position in the runtime's evaluation order; anything not in the
/// manifest (an app's own plugin) sorts after every built-in plugin.
pub fn plugin_rank(name: &str) -> usize {
    manifest().rank(name).unwrap_or(usize::MAX)
}

/// Whether `name` is one of the runtime's built-in plugins.
pub fn is_builtin_plugin(name: &str) -> bool {
    manifest().rank(name).is_some()
}

/// Whether the build is a development build (Aether Studio integration, console
/// logging, `IS_DEV`) or a production build (stripped, minified, precompressed).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Development,
    Production,
}

impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Development => "development",
            Mode::Production => "production",
        }
    }

    /// Parses `development` / `dev` / `debug` and `production` / `prod` /
    /// `release` / `opt` (any case).
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "development" | "dev" | "debug" | "fastbuild" | "dbg" => Some(Mode::Development),
            "production" | "prod" | "release" | "opt" => Some(Mode::Production),
            _ => None,
        }
    }
}

fn default_load_mode() -> String {
    "bundle".to_string()
}

fn default_preload_mode() -> String {
    "auto".to_string()
}

/// How pages load one plugin: the head's import map and preloads read it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginDetails {
    #[serde(default = "default_load_mode")]
    pub load: String, // "bundle" | "lazy"
    #[serde(default = "default_preload_mode")]
    pub preload: String, // "auto" | "eager" | "never"
    #[serde(default)]
    pub imports: BTreeMap<String, String>,
    /// The lazy chunk's content hash (`plugins/<name>.<hash>.js`).
    #[serde(default)]
    pub hash: Option<String>,
}

impl Default for PluginDetails {
    fn default() -> Self {
        Self {
            load: default_load_mode(),
            preload: default_preload_mode(),
            imports: BTreeMap::new(),
            hash: None,
        }
    }
}

impl PluginDetails {
    fn with(load: Load, preload: &str) -> Self {
        Self { load: load.as_str().to_string(), preload: preload.to_string(), ..Default::default() }
    }
}

/// An app's resolved runtime plan.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub mode: Mode,
    /// Plugins in the main runtime, in evaluation order.
    pub bundled: Vec<String>,
    /// Plugins shipped as lazy chunks, in evaluation order.
    pub lazy: Vec<String>,
    /// How pages load each plugin, built-in and the app's own
    /// (`web.custom_plugins`, `web.head.plugins`): the head's `plugins`.
    pub head: BTreeMap<String, PluginDetails>,
    /// Plugins present without being enabled in `web.plugins`, with why.
    pub auto_added: BTreeMap<String, String>,
    /// What won't work because the app turned a plugin off. Not an error.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    /// Whether every route of the app is trusted (`sandbox.trusted_routes` has `"*"`).
    #[serde(default)]
    pub all_routes_trusted: bool,
    /// Whether an untrusted script may only run in a worker
    /// (`sandbox.require_isolated`).
    #[serde(default)]
    pub require_isolated_sandbox: bool,
}

impl Plan {
    /// Whether pages can use `name`: bundled, a lazy chunk, or an app plugin.
    pub fn has(&self, name: &str) -> bool {
        self.head.contains_key(name)
    }

    /// Every plugin pages can use (`has`).
    pub fn enabled(&self) -> BTreeSet<String> {
        self.head.keys().cloned().collect()
    }
}

/// Everything wrong with an app's `web.plugins`, all at once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanError {
    pub config: String,
    pub problems: Vec<String>,
}

impl fmt::Display for PlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let n = self.problems.len();
        write!(
            f,
            "{}: {n} web runtime plugin problem{}:",
            self.config,
            if n == 1 { "" } else { "s" }
        )?;
        for p in &self.problems {
            write!(f, "\n  - {p}")?;
        }
        Ok(())
    }
}

impl std::error::Error for PlanError {}

/// A `web.plugins` value, read.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Setting {
    Off,
    On { load: Option<Load>, preload: Option<String>, imports: BTreeMap<String, String> },
}

fn parse_mode_word(word: &str) -> Option<Result<(Option<Load>, Option<&'static str>), ()>> {
    Some(Ok(match word.trim().to_ascii_lowercase().as_str() {
        "off" | "false" | "disabled" | "none" => return None,
        "bundle" => (Some(Load::Bundle), None),
        "lazy" | "auto" => (Some(Load::Lazy), Some("auto")),
        "eager" => (Some(Load::Lazy), Some("eager")),
        "idle" | "never" => (Some(Load::Lazy), Some("never")),
        _ => return Some(Err(())),
    }))
}

const VALUE_HELP: &str =
    "expected true, false, \"bundle\", \"lazy\", \"eager\", \"idle\" or {\"load\": ..., \"preload\": ..., \"imports\": {...}}";

fn parse_setting(key: &str, value: &serde_json::Value) -> Result<Setting, String> {
    use serde_json::Value;
    match value {
        Value::Bool(false) | Value::Null => Ok(Setting::Off),
        Value::Bool(true) => {
            Ok(Setting::On { load: None, preload: None, imports: BTreeMap::new() })
        }
        Value::String(s) => match parse_mode_word(s) {
            None => Ok(Setting::Off),
            Some(Ok((load, preload))) => Ok(Setting::On {
                load,
                preload: preload.map(str::to_string),
                imports: BTreeMap::new(),
            }),
            Some(Err(())) => Err(format!("{key}: {VALUE_HELP}; got {value}")),
        },
        Value::Object(obj) => {
            if obj.get("enabled").and_then(Value::as_bool) == Some(false) {
                return Ok(Setting::Off);
            }
            for k in obj.keys() {
                if !matches!(k.as_str(), "enabled" | "load" | "preload" | "imports") {
                    return Err(format!(
                        "{key}.{k}: unknown key (allowed: \"load\", \"preload\", \"imports\", \"enabled\")"
                    ));
                }
            }
            let (mut load, mut preload) = (None, None);
            match obj.get("load") {
                None => {}
                Some(Value::Bool(false)) => return Ok(Setting::Off),
                Some(Value::Bool(true)) => {}
                Some(Value::String(s)) => match parse_mode_word(s) {
                    None => return Ok(Setting::Off),
                    Some(Ok((l, p))) => {
                        load = l;
                        preload = p.map(str::to_string);
                    }
                    Some(Err(())) => {
                        return Err(format!(
                            "{key}.load: expected \"bundle\", \"lazy\", \"eager\" or \"idle\"; got {s:?}"
                        ))
                    }
                },
                Some(other) => {
                    return Err(format!(
                        "{key}.load: expected \"bundle\", \"lazy\", \"eager\" or \"idle\"; got {other}"
                    ))
                }
            }
            match obj.get("preload") {
                None => {}
                Some(Value::String(s))
                    if matches!(s.as_str(), "auto" | "eager" | "always" | "never") =>
                {
                    preload = Some(s.clone());
                    if load.is_none() {
                        load = Some(Load::Lazy);
                    }
                }
                Some(other) => {
                    return Err(format!(
                        "{key}.preload: expected \"auto\", \"eager\" or \"never\"; got {other}"
                    ))
                }
            }
            let mut imports = BTreeMap::new();
            match obj.get("imports") {
                None => {}
                Some(Value::Object(m)) => {
                    for (spec, url) in m {
                        let Some(url) = url.as_str() else {
                            return Err(format!("{key}.imports.{spec}: expected a URL string"));
                        };
                        imports.insert(spec.clone(), url.to_string());
                    }
                }
                Some(other) => {
                    return Err(format!("{key}.imports: expected an object of URLs; got {other}"))
                }
            }
            Ok(Setting::On { load, preload, imports })
        }
        other => Err(format!("{key}: {VALUE_HELP}; got {other}")),
    }
}

/// The closest built-in plugin name to `name`, if it is plausibly a typo.
fn suggest(name: &str) -> Option<&'static str> {
    fn distance(a: &str, b: &str) -> usize {
        let b: Vec<char> = b.chars().collect();
        let mut prev: Vec<usize> = (0..=b.len()).collect();
        for (i, ca) in a.chars().enumerate() {
            let mut cur = vec![i + 1];
            for (j, cb) in b.iter().enumerate() {
                cur.push((prev[j] + usize::from(ca != *cb)).min(prev[j + 1] + 1).min(cur[j] + 1));
            }
            prev = cur;
        }
        prev[b.len()]
    }
    manifest()
        .plugins
        .iter()
        .filter(|p| !p.internal)
        .map(|p| (distance(name, &p.name), p.name.as_str()))
        .filter(|(d, n)| *d <= 2.max(n.len() / 4))
        .min()
        .map(|(_, n)| n)
}

/// The app's own plugins (`web.custom_plugins` file stems).
fn custom_plugin_names(config: &serde_json::Value) -> Vec<String> {
    config
        .pointer("/web/custom_plugins")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str())
        .filter_map(|entry| {
            let stem = std::path::Path::new(entry.trim()).file_stem()?.to_str()?.trim();
            (!stem.is_empty() && !is_builtin_plugin(stem)).then(|| stem.to_string())
        })
        .collect()
}

/// Whether every route of the app is trusted (`sandbox.trusted_routes` has `"*"`).
pub fn all_routes_trusted(config: &serde_json::Value) -> bool {
    config
        .pointer("/sandbox/trusted_routes")
        .and_then(|r| r.as_array())
        .is_some_and(|r| r.iter().any(|v| v.as_str() == Some("*")))
}

/// Whether an untrusted script may only run in a worker, never in the sandbox
/// frame's own window (`sandbox.require_isolated`, off by default).
fn require_isolated_sandbox(config: &serde_json::Value, problems: &mut Vec<String>) -> bool {
    match config.pointer("/sandbox/require_isolated") {
        None | Some(serde_json::Value::Null) => false,
        Some(serde_json::Value::Bool(on)) => *on,
        Some(other) => {
            problems.push(format!("sandbox.require_isolated: expected true or false; got {other}"));
            false
        }
    }
}

/// The plugins an app's native view packages need, each with the packages that
/// need it: what the packages' manifests list in `web.plugins`.
pub type PackagePlugins = BTreeMap<String, Vec<String>>;

/// Reads [`PackagePlugins`] from `native_views.json`, which the app's build
/// stages from its packages (`tools/native_view_packages.py`, `stamp_data`).
pub fn package_plugins(stamp: &serde_json::Value) -> PackagePlugins {
    stamp
        .get("web_plugins")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default()
}

/// Resolves an app's runtime plan from its parsed `aether_app_config.json`.
/// `config_name` names the file in error messages.
pub fn resolve(
    config: &serde_json::Value,
    mode: Mode,
    config_name: &str,
) -> Result<Plan, PlanError> {
    resolve_with_packages(config, mode, config_name, &PackagePlugins::new())
}

/// [`resolve`], with the plugins that the app's native view packages need. The
/// app decides: a plugin that it turned off stays off, with a warning.
pub fn resolve_with_packages(
    config: &serde_json::Value,
    mode: Mode,
    config_name: &str,
    packages: &PackagePlugins,
) -> Result<Plan, PlanError> {
    let m = manifest();
    let mut problems: Vec<String> = Vec::new();
    // name -> (load, preload, imports); `None` load means the plugin's default.
    let mut on: BTreeMap<String, (Load, Option<String>, BTreeMap<String, String>)> =
        BTreeMap::new();
    let mut off: BTreeSet<String> = BTreeSet::new();
    let mut auto_added: BTreeMap<String, String> = BTreeMap::new();
    let custom = custom_plugin_names(config);
    let require_isolated_sandbox = require_isolated_sandbox(config, &mut problems);
    let mut head: BTreeMap<String, PluginDetails> = BTreeMap::new();

    if config.get("plugins").is_some() {
        problems.push(
            "top-level `plugins` is not read; list the runtime's plugins in `web.plugins`"
                .to_string(),
        );
    }

    let entries = match config.pointer("/web/plugins") {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::Object(obj)) => Some(obj),
        Some(other) => {
            problems
                .push(format!("web.plugins: expected an object of plugin settings; got {other}"));
            None
        }
    };

    for (name, value) in entries.into_iter().flatten() {
        let key = format!("web.plugins.{name}");
        let setting = match parse_setting(&key, value) {
            Ok(s) => s,
            Err(e) => {
                problems.push(e);
                continue;
            }
        };
        let Some(spec) = m.get(name) else {
            if custom.iter().any(|c| c == name) {
                if let Setting::On { preload, imports, .. } = setting {
                    let mut d = PluginDetails::with(Load::Lazy, "eager");
                    if let Some(p) = preload {
                        d.preload = p;
                    }
                    d.imports = imports;
                    head.insert(name.clone(), d);
                } else {
                    off.insert(name.clone());
                }
                continue;
            }
            let hint = match suggest(name) {
                Some(s) => format!(" Did you mean {s:?}?"),
                None => String::new(),
            };
            problems.push(format!(
                "{key}: unknown plugin.{hint} An app's own plugin is listed in `web.custom_plugins`."
            ));
            continue;
        };
        if spec.internal {
            problems.push(format!(
                "{key}: {name:?} is internal to the runtime and can't be configured"
            ));
            continue;
        }
        match setting {
            Setting::Off => {
                off.insert(name.clone());
            }
            Setting::On { load, preload, imports } => {
                let load = load.unwrap_or_else(|| spec.default_load());
                if !spec.can(load) {
                    let available = match spec.default_load() {
                        Load::Bundle => "it is only built into the main runtime. Use true.",
                        Load::Lazy => "it only loads as a lazy chunk. Use true or \"lazy\".",
                    };
                    problems.push(format!(
                        "{key}: {:?} is not available for {name}; {available}",
                        load.as_str()
                    ));
                    continue;
                }
                on.insert(name.clone(), (load, preload, imports));
            }
        }
    }

    // Development builds always carry the Aether Studio integration.
    if mode == Mode::Development {
        for spec in m.plugins.iter().filter(|p| p.dev) {
            if !on.contains_key(&spec.name) {
                on.insert(spec.name.clone(), (Load::Bundle, None, BTreeMap::new()));
                auto_added.insert(spec.name.clone(), "development build".to_string());
            }
        }
    }

    // What the app's settings need.
    let mut needed: Vec<(&str, String)> = Vec::new();
    let trusted_only = all_routes_trusted(config);
    if !trusted_only {
        needed.push((
            "sandbox",
            "the app has untrusted routes (not every route is in `sandbox.trusted_routes`)"
                .to_string(),
        ));
    }
    if aether_common::endpoints::EndpointsConfig::from_app_config(config)
        .is_ok_and(|c| c.uses_web_grpc())
    {
        needed.push(("grpc", "an endpoint uses `\"web\": \"grpc\"`".to_string()));
    }
    if aether_common::notifications::NotificationsPolicy::from_app_config(config)
        .is_ok_and(|n| n.is_enabled())
    {
        needed.push(("notifications", "`notifications` is enabled".to_string()));
    }
    for (name, why) in needed {
        if on.contains_key(name) {
            continue;
        }
        if off.contains(name) {
            let fix = if name == "sandbox" {
                "The sandbox can only be left out when every route is trusted (`\"trusted_routes\": [\"*\"]`)."
                    .to_string()
            } else {
                "Enable it, or remove what needs it.".to_string()
            };
            problems.push(format!("web.plugins.{name} is false, but {why}. {fix}"));
            continue;
        }
        let spec = m.get(name).expect("manifest lists the feature plugins");
        on.insert(name.to_string(), (spec.default_load(), None, BTreeMap::new()));
        auto_added.insert(name.to_string(), why);
    }

    // What the app's native view packages need.
    let mut warnings: Vec<String> = Vec::new();
    for (name, needed_by) in packages {
        let who = needed_by.join(", ");
        let Some(spec) = m.get(name).filter(|spec| !spec.internal) else {
            let hint = match suggest(name) {
                Some(s) => format!(" Did it mean {s:?}?"),
                None => String::new(),
            };
            problems.push(format!(
                "{who}: its manifest's `web.plugins` lists {name:?}, which this version of \
                 Aether doesn't have.{hint}"
            ));
            continue;
        };
        if off.contains(name) {
            warnings.push(format!(
                "web.plugins.{name} is false, but {who} needs it, so parts of it won't work."
            ));
        } else if !on.contains_key(name) {
            on.insert(name.clone(), (spec.default_load(), None, BTreeMap::new()));
            auto_added.insert(name.clone(), format!("needed by {who}"));
        }
    }

    // Requirements, transitively.
    let mut queue: Vec<String> = on.keys().cloned().collect();
    while let Some(name) = queue.pop() {
        let Some(spec) = m.get(&name) else { continue };
        for r in &spec.requires {
            if on.contains_key(r) {
                continue;
            }
            if off.contains(r) {
                let fix = match auto_added.get(&name) {
                    Some(why) => format!("({name} is there because: {why}.) Enable {r}."),
                    None => format!("Enable {r}, or disable {name}."),
                };
                problems.push(format!("web.plugins.{r} is false, but {name:?} requires it. {fix}"));
                continue;
            }
            let rspec = m.get(r).expect("validated manifest");
            on.insert(r.clone(), (rspec.default_load(), None, BTreeMap::new()));
            auto_added.insert(r.clone(), format!("required by {name}"));
            queue.push(r.clone());
        }
    }

    // App chunks named in `web.custom_plugins` but not in `web.plugins` load eagerly.
    for name in &custom {
        if !off.contains(name) && !head.contains_key(name) {
            head.insert(name.clone(), PluginDetails::with(Load::Lazy, "eager"));
        }
    }
    // `web.head.plugins`: raw head entries for the app's own chunks.
    if let Some(raw) = config.pointer("/web/head/plugins").and_then(|v| v.as_object()) {
        for (name, value) in raw {
            if is_builtin_plugin(name) {
                problems.push(format!(
                    "web.head.plugins.{name}: built-in plugins are configured in `web.plugins.{name}`"
                ));
                continue;
            }
            match serde_json::from_value::<PluginDetails>(value.clone()) {
                Ok(d) => {
                    head.insert(name.clone(), d);
                }
                Err(e) => problems.push(format!("web.head.plugins.{name}: {e}")),
            }
        }
    }

    if !problems.is_empty() {
        return Err(PlanError { config: config_name.to_string(), problems });
    }

    let mut bundled = Vec::new();
    let mut lazy = Vec::new();
    for spec in &m.plugins {
        let Some((load, preload, imports)) = on.remove(&spec.name) else {
            continue;
        };
        let mut d = match load {
            Load::Bundle => PluginDetails::with(Load::Bundle, "never"),
            Load::Lazy => PluginDetails::with(Load::Lazy, preload.as_deref().unwrap_or("auto")),
        };
        d.imports = imports;
        head.insert(spec.name.clone(), d);
        match load {
            Load::Bundle => bundled.push(spec.name.clone()),
            Load::Lazy => lazy.push(spec.name.clone()),
        }
    }
    Ok(Plan {
        mode,
        bundled,
        lazy,
        head,
        auto_added,
        warnings,
        all_routes_trusted: trusted_only,
        require_isolated_sandbox,
    })
}

/// What a page uses but the plan leaves out: one message per missing plugin.
/// `uses` pairs a plugin with the feature that needs it.
pub fn missing_for_route<'a>(
    plan: &Plan,
    route: &str,
    uses: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Vec<String> {
    let mut out = Vec::new();
    for (plugin, feature) in uses {
        if !plan.has(plugin) {
            let how = match manifest().get(plugin).map(PluginSpec::default_load) {
                Some(Load::Lazy) => format!("\"{plugin}\": \"lazy\""),
                _ => format!("\"{plugin}\": true"),
            };
            out.push(format!(
                "route '{route}' uses {feature}, which needs plugin '{plugin}'. Add {how} to `web.plugins`."
            ));
        }
    }
    out
}

/// The esbuild entry for a plan's main runtime: the core, then each bundled
/// plugin in evaluation order. Imports are relative to `entry_dir`.
pub fn entry_source(plan: &Plan, src_dir: &std::path::Path, entry_dir: &std::path::Path) -> String {
    let rel = |target: std::path::PathBuf| -> String {
        let r = pathdiff(&target, entry_dir);
        if r.starts_with('.') {
            r
        } else {
            format!("./{r}")
        }
    };
    let mut out = format!("import \"{}\";\n", rel(src_dir.join("aether.ts")));
    for name in &plan.bundled {
        let path = rel(src_dir.join("plugins").join(format!("{name}.ts")));
        match manifest().get(name).and_then(|s| s.init.as_deref()) {
            Some(init) => {
                out.push_str(&format!("import {{ {init} }} from \"{path}\";\n{init}();\n"))
            }
            None => out.push_str(&format!("import \"{path}\";\n")),
        }
    }
    out
}

/// `target` relative to `base` (both absolute or both relative), with `/`.
fn pathdiff(target: &std::path::Path, base: &std::path::Path) -> String {
    use std::path::Component;
    let t: Vec<Component> = target.components().collect();
    let b: Vec<Component> = base.components().collect();
    let common = t.iter().zip(b.iter()).take_while(|(x, y)| x == y).count();
    let mut parts: Vec<String> = Vec::new();
    for _ in common..b.len() {
        parts.push("..".to_string());
    }
    for c in &t[common..] {
        parts.push(c.as_os_str().to_string_lossy().into_owned());
    }
    parts.join("/")
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
