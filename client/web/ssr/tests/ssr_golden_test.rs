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

//! Goldens for what the web SSR emits: the full page and route scripts for
//! every compiled route of the reference application and the blank template,
//! plus the head/body chunking under each `framework_scripts.inline`
//! strategy.
//!
//! The inputs are the compiler's own route goldens
//! (`compilers/jsx/testdata/golden/<app>/<route>.pb`), so this test pins the
//! SSR alone: a compiler change shows up there first, and only a change to
//! this crate moves the files here.
//!
//! What is pinned, per route, under `testdata/golden/<app>/`:
//!
//! - `<route>.page.html` -- the `format=page` document exactly as the server assembles it
//!   (`build_aether_html_chunks_from_artifacts_full`, chunks joined as
//!   `build_aether_full_html_from_artifacts_full` joins them), rendered in production mode for a
//!   cold client under the reference application's head configuration. The runtime bundle, the
//!   application CSS and the framework style sheets are replaced by fixed placeholders (see
//!   `Fixtures`), so a change to the TypeScript runtime or to a style sheet does not move these
//!   files; only the SSR's own emission does.
//! - `<route>.route.js` and (for untrusted routes) `<route>.sandbox.js`.
//!
//! `testdata/golden/ledger.txt` records, per route, the trust decision the
//! server would make for it (`sandbox.trusted_routes` of the application's
//! `aether_app_config.json`, through `route::is_route_trusted`) at the
//! route's own path and at a foreign path (`/elsewhere/...`, which the
//! configured patterns must never cover), the plugins the page requires, and
//! the byte size of each emitted part, so a size regression is visible
//! without reading the markup.
//!
//! `testdata/golden/strategies/` holds the blank template's index page under
//! every `ScriptInlineStrategy` for a cold and a warm client.
//!
//! # Regenerating
//!
//! ```text
//! bazel test //client/web/ssr:aether_web_ssr_golden_test \
//!     --test_env=AETHER_UPDATE_GOLDENS=1 --test_output=errors
//! unzip -o "$(bazel info bazel-testlogs)/client/web/ssr/aether_web_ssr_golden_test/test.outputs/outputs.zip" \
//!     -d client/web/ssr/testdata
//! ```
//!
//! Update mode writes every file to `$TEST_UNDECLARED_OUTPUTS_DIR/golden/`
//! and then fails on purpose, so a run with the variable left set can never
//! pass. Without an undeclared-outputs directory (a run outside the test
//! sandbox) it writes straight into `testdata/golden/`. Review the diff: the
//! whole point is that an SSR output change is visible to a reviewer, part by
//! part.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use aether_web_ssr::css::{
    AtomicStyleRegistry, CompilationMode, FrameworkScriptsConfig, FrameworkStylesConfig,
    ScriptInlineStrategy,
};
use aether_web_ssr::transcode_protobuf_direct_single_pass_with_options;
use aether_web_ssr::transcode_protobuf_direct_single_pass_with_trust;
use aether_web_ssr::route::is_route_trusted;
use aether_web_ssr::web::{
    build_aether_html_chunks_from_artifacts_full, CanonicalLayoutArtifacts, WebHeadConfig,
};

/// Where the compiler's route goldens are, relative to the workspace root;
/// the BUILD rule sets it.
const ROUTE_GOLDEN_DIR_ENV: &str = "AETHER_ROUTE_GOLDEN_DIR";
/// Where this crate's goldens are, relative to the workspace root; the BUILD
/// rule sets it.
const SSR_GOLDEN_DIR_ENV: &str = "AETHER_SSR_GOLDEN_DIR";
/// Where the applications are (`<apps>/aetherux/aether_app_config.json`,
/// `<apps>/templates/blank/aether_app_config.json`), relative to the
/// workspace root; the BUILD rule sets it.
const APPS_DIR_ENV: &str = "AETHER_APPS_DIR";

/// Below this many routes the corpus is taken to have collapsed (a moved
/// directory, a missing data dep) rather than shrunk.
const MIN_ROUTES: usize = 20;

/// Locates a checked-in directory, under runfiles or from the crate directory.
///
/// `env_var` names the directory relative to the workspace root. `marker` is
/// a path inside the directory that must exist for a candidate to count, so
/// an empty runfiles stub is not mistaken for the tree.
fn locate(env_var: &str, crate_relative: &str, marker: &str) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(rel) = std::env::var(env_var) {
        if let Ok(srcdir) = std::env::var("TEST_SRCDIR") {
            let base = Path::new(&srcdir);
            if let Ok(workspace) = std::env::var("TEST_WORKSPACE") {
                candidates.push(base.join(&workspace).join(&rel));
            }
            candidates.push(base.join(&rel));
        }
        candidates.push(PathBuf::from(&rel));
    }
    // A run outside the test sandbox has the crate directory as cwd.
    candidates.push(PathBuf::from(crate_relative));
    candidates.into_iter().find(|c| c.join(marker).exists())
}

fn route_golden_dir() -> PathBuf {
    locate(ROUTE_GOLDEN_DIR_ENV, "../../../compilers/jsx/testdata/golden", "aetherux/index.pb")
        .expect("the compiler's route goldens are not in runfiles; is the `route_goldens` data dep present?")
}

/// The checked-in golden directory, if it exists yet.
fn ssr_golden_dir() -> Option<PathBuf> {
    locate(SSR_GOLDEN_DIR_ENV, "testdata/golden", "ledger.txt")
}

/// The applications directory (`apps/`).
fn apps_dir() -> PathBuf {
    locate(APPS_DIR_ENV, "../../../apps", "aetherux/aether_app_config.json")
        .expect("the application configs are not in runfiles; are the `aether_app_config.json` data deps present?")
}

/// `sandbox.trusted_routes` of one application's `aether_app_config.json`,
/// exactly the list the server hands to `route::is_route_trusted`.
fn trusted_routes(app: &str) -> Vec<String> {
    // Aether Studio's page is a framework route the server always trusts
    // (`route::is_studio_framework_route`), whatever any config says.
    if app == "studio" {
        return vec!["index".to_string()];
    }
    let rel = match app {
        "aetherux" => "aetherux/aether_app_config.json",
        "blank" => "templates/blank/aether_app_config.json",
        other => panic!("no application config known for corpus app {other:?}"),
    };
    let path = apps_dir().join(rel);
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
    let config: serde_json::Value = serde_json::from_str(&text)
        .unwrap_or_else(|e| panic!("{} is not JSON: {e}", path.display()));
    let mut routes: Vec<String> = config["sandbox"]["trusted_routes"]
        .as_array()
        .unwrap_or_else(|| panic!("{} has no sandbox.trusted_routes", path.display()))
        .iter()
        .map(|v| v.as_str().expect("trusted_routes entries are strings").to_string())
        .collect();
    let base_path = config["base_path"].as_str().unwrap_or("");
    if let Some(mounts) = config["markdown_mounts"].as_array() {
        aether_web_ssr::route::extend_trusted_routes_with_markdown_mounts(
            &mut routes,
            mounts,
            base_path,
        );
    }
    assert!(
        !routes.is_empty(),
        "{}: sandbox.trusted_routes is empty; the corpus needs at least one trusted route",
        path.display()
    );
    routes
}

/// Where update mode writes: `$TEST_UNDECLARED_OUTPUTS_DIR/golden` under the
/// test runner, the source directory itself otherwise.
fn golden_update_dir() -> PathBuf {
    if let Ok(out) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
        return Path::new(&out).join("golden");
    }
    PathBuf::from("testdata/golden")
}

fn update_mode() -> bool {
    std::env::var_os("AETHER_UPDATE_GOLDENS").is_some_and(|v| !v.is_empty() && v != "0")
}

// ----- the corpus ------------------------------------------------------------

/// One compiled route of the corpus.
struct Route {
    /// `aetherux` or `blank`.
    app: String,
    /// The route's name under the application's `src/`, without extension
    /// (`jsx/09_todomvc`, `index`).
    name: String,
    pb: Vec<u8>,
    /// The application's `sandbox.trusted_routes`.
    trusted_routes: Vec<String>,
}

impl Route {
    /// `<app>/<route>`: how a route is named in the ledger and in messages.
    fn label(&self) -> String {
        format!("{}/{}", self.app, self.name)
    }

    /// The path the server would serve the route at.
    fn path(&self) -> String {
        format!("/{}", self.name)
    }

    /// The trust decision the server would make for this application at
    /// `path` (`AppConfig::is_route_trusted`).
    fn trusted_at(&self, path: &str) -> bool {
        is_route_trusted(path, &self.trusted_routes)
    }

    /// The golden file for one of the route's parts.
    fn golden_rel(&self, part: &str) -> PathBuf {
        Path::new(&self.app).join(format!("{}.{part}", self.name))
    }
}

fn collect_pb(dir: &Path, base: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("cannot list {}: {e}", dir.display()))
        .flatten()
    {
        let path = entry.path();
        if path.is_dir() {
            collect_pb(&path, base, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("pb") {
            out.push(path.strip_prefix(base).expect("collected under base").to_path_buf());
        }
    }
}

/// Every route golden, sorted by label so the ledger and every failure
/// message read the same on every machine.
fn corpus() -> Vec<Route> {
    let dir = route_golden_dir();
    let mut rels = Vec::new();
    collect_pb(&dir, &dir, &mut rels);
    let mut configs: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut routes: Vec<Route> = rels
        .into_iter()
        .map(|rel| {
            let stem = rel.with_extension("");
            let mut components =
                stem.components().map(|c| c.as_os_str().to_string_lossy().into_owned());
            let app = components.next().expect("a route golden lives under an app directory");
            let name = components.collect::<Vec<_>>().join("/");
            assert!(
                !name.is_empty(),
                "{}: a route golden needs a name under its app directory",
                rel.display()
            );
            let pb = std::fs::read(dir.join(&rel))
                .unwrap_or_else(|e| panic!("cannot read {}: {e}", rel.display()));
            let trusted_routes =
                configs.entry(app.clone()).or_insert_with(|| trusted_routes(&app)).clone();
            Route { app, name, pb, trusted_routes }
        })
        .collect();
    assert!(
        routes.len() >= MIN_ROUTES,
        "route corpus collapsed: only {} .pb files under {} (expected at least {MIN_ROUTES})",
        routes.len(),
        dir.display()
    );
    routes.sort_by_key(Route::label);
    routes
}

// ----- rendering -------------------------------------------------------------

/// The fixed inputs that stand in for everything the page embeds but this
/// crate does not produce. Each is a short, recognisable text so the golden
/// shows *where* the real content goes without carrying it.
struct Fixtures {
    runtime_js: &'static str,
    runtime_hash: &'static str,
    app_css: &'static str,
    app_css_hash: &'static str,
    site_url: &'static str,
}

const FIXTURES: Fixtures = Fixtures {
    runtime_js: "/* aether runtime bundle */",
    runtime_hash: "0badf00d",
    app_css: "/* application css */",
    app_css_hash: "app0c55",
    site_url: "https://aether.example",
};

/// The reference application's head configuration
/// (`apps/aetherux/aether_app_config.json`, `web.head` + `web.plugins`), as
/// the server assembles it: lazy plugins carry a content hash, which is
/// fixed here.
fn reference_head_config() -> &'static WebHeadConfig {
    static CONFIG: std::sync::OnceLock<WebHeadConfig> = std::sync::OnceLock::new();
    CONFIG.get_or_init(|| {
        let lazy = |name: &str| {
            serde_json::json!({
                "load": "lazy",
                "preload": "auto",
                "hash": format!("{name}0000"),
            })
        };
        serde_json::from_value(serde_json::json!({
            "open_graph": true,
            "twitter": true,
            "canonical": true,
            "favicons": true,
            "plugins": {
                "sandbox": lazy("sandbox"),
                "gestures": lazy("gestures"),
                "offline": lazy("offline"),
                "media": lazy("media"),
                "iframe": lazy("iframe"),
                "canvas2d": lazy("canvas2d"),
                "svg_motion": lazy("svg_motion"),
                "text_fit": lazy("text_fit"),
                "transitions": lazy("transitions"),
                "rich_text": lazy("rich_text"),
                "playback": lazy("playback"),
                "system": lazy("system"),
                "rate_limit": lazy("rate_limit"),
                "style_switch": lazy("style_switch"),
                "react_bridge": {
                    "load": "lazy",
                    "preload": "auto",
                    "hash": "react_bridge0000",
                    "imports": {
                        "react": "https://esm.sh/react@19",
                        "react-dom/client": "https://esm.sh/react-dom@19/client"
                    }
                }
            }
        }))
        .expect("the reference head configuration deserialises")
    })
}

/// Registers every application's local native-view packages
/// (`src/native_views/<Name>/web.html`, with its `web.css` / `web.js`), as the
/// server does when it serves from the application's root.
///
/// The template registry is process-global and keyed by package name, and the
/// routes render on parallel threads, so this runs once for all apps. Two apps
/// may ship a package of the same name only with identical files; otherwise a
/// route could render with the other app's template.
fn register_app_native_views() {
    static REGISTERED: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    REGISTERED.get_or_init(|| {
        let mut seen: BTreeMap<String, (String, [Option<String>; 3])> = BTreeMap::new();
        for (app, src) in [
            ("blank", "templates/blank/src/native_views"),
            ("aetherux", "aetherux/src/native_views"),
        ] {
            let Ok(entries) = std::fs::read_dir(apps_dir().join(src)) else {
                continue;
            };
            for entry in entries.flatten() {
                let dir = entry.path();
                let read = |f: &str| std::fs::read_to_string(dir.join(f)).ok();
                let files = [read("web.html"), read("web.css"), read("web.js")];
                let Some(template) = files[0].clone() else {
                    continue;
                };
                let name = entry.file_name().to_string_lossy().into_owned();
                if let Some((other, prev)) = seen.get(&name) {
                    assert!(
                        *prev == files,
                        "native view {name:?} differs between apps {other} and {app}; the SSR \
                         template registry is global, so the goldens cannot render both"
                    );
                    continue;
                }
                aether_web_ssr::native_views::register_native_view_template(
                    &name,
                    &template,
                    files[1].as_deref(),
                    files[2].as_deref(),
                );
                seen.insert(name, (app.to_string(), files));
            }
        }
    });
}

/// Renders a route's artifacts the way the server does: the single-pass
/// transcoder in production mode against an empty atomic-style registry,
/// with the trust decision the application's configuration makes for
/// `path`.
fn artifacts(route: &Route, path: &str) -> CanonicalLayoutArtifacts {
    register_app_native_views();
    let registry = AtomicStyleRegistry::new(CompilationMode::Production).freeze();
    let mut artifacts = transcode_protobuf_direct_single_pass_with_trust(
        &route.pb,
        path,
        "/_aether/styles/aether.css",
        FIXTURES.app_css_hash,
        "{}",
        false,
        &registry,
        route.trusted_at(path),
    )
    .unwrap_or_else(|e| panic!("{} failed to render at {path}: {e}", route.label()));
    // The server fills this from the application's `prefetch` setting when
    // the layout does not carry one (`server/src/jit/web.rs`).
    if artifacts.prefetch.is_none() {
        artifacts.prefetch = Some("hover".to_string());
    }
    artifacts
}

/// The whole `format=page` document for one client and one inline strategy,
/// assembled exactly as `build_aether_full_html_from_artifacts_full` joins
/// the chunks.
fn page(
    artifacts: &CanonicalLayoutArtifacts,
    client_version: Option<&str>,
    strategy: ScriptInlineStrategy,
) -> String {
    normalise(raw_page(artifacts, client_version, strategy))
}

/// The page exactly as served, before golden normalisation (whose
/// placeholders would change inline script hashes).
fn raw_page(
    artifacts: &CanonicalLayoutArtifacts,
    client_version: Option<&str>,
    strategy: ScriptInlineStrategy,
) -> String {
    let state_json = &artifacts.default_state_strings().0;
    let styles = FrameworkStylesConfig::default();
    let scripts = FrameworkScriptsConfig { inline: strategy };
    let head = reference_head_config();
    let (chunk1, chunk2_engine, deferred, chunk2_tail) =
        build_aether_html_chunks_from_artifacts_full(
            artifacts,
            FIXTURES.app_css,
            FIXTURES.app_css_hash,
            state_json,
            client_version,
            !artifacts.embedded,
            None,
            None,
            None,
            Some(FIXTURES.runtime_js),
            Some(FIXTURES.runtime_hash),
            false,
            Some(FIXTURES.site_url),
            None,
            Some(&styles),
            Some(&scripts),
            Some(head),
            true,
        );
    let mut full = chunk1;
    full.push_str(&chunk2_engine);
    if !deferred.is_empty() {
        full.push('\n');
        full.push_str(&deferred.join("\n"));
    }
    full.push_str(&chunk2_tail);
    full
}

/// Replaces the framework's own style sheets and head scripts -- constants
/// this crate embeds but does not author -- with a placeholder naming them
/// and their size, so the golden pins where they are emitted without
/// carrying them.
fn normalise(mut html: String) -> String {
    let embedded: [(&str, &str); 12] = [
        ("reset.css", aether_web_ssr::get_core_reset_css()),
        ("aether-base.css", aether_web_ssr::get_aether_base_css()),
        ("aether-components.css", aether_web_ssr::get_aether_components_css()),
        ("aether-docs.css", aether_web_ssr::get_aether_docs_css()),
        ("aether-docs-theme.css", aether_web_ssr::get_aether_docs_theme_css()),
        ("aether-base.web.css", aether_web_ssr::get_aether_base_web_css()),
        ("aether-components.web.css", aether_web_ssr::get_aether_components_web_css()),
        ("aether-docs.web.css", aether_web_ssr::get_aether_docs_web_css()),
        ("aether-docs-theme.web.css", aether_web_ssr::get_aether_docs_theme_web_css()),
        ("aether-camera.css", aether_web_ssr::get_core_camera_css()),
        ("aether-lightbox.css", aether_web_ssr::get_core_lightbox_css()),
        ("color_scheme.js", aether_web_ssr::get_aether_color_scheme_js()),
    ];
    let media_query = aether_web_ssr::get_aether_media_query_js().trim();
    // An inline script that carries an embedded asset has a hash that
    // changes with the asset; its policy source is normalised with it.
    let mut hash_placeholders = Vec::new();
    for script in aether_web_ssr::csp::inline_scripts(&html) {
        let carries = embedded
            .iter()
            .map(|(name, text)| (*name, text.trim()))
            .chain(std::iter::once(("media_query.js", media_query)))
            .find(|(_, text)| !text.is_empty() && script.body.contains(text));
        if let Some((name, _)) = carries {
            hash_placeholders.push((
                aether_web_ssr::csp::script_hash_source(script.body).to_string(),
                format!("'sha256-(script with {name})'"),
            ));
        }
    }
    for (source, placeholder) in hash_placeholders {
        html = html.replace(&source, &placeholder);
    }
    for (name, text) in embedded {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            continue;
        }
        let placeholder = format!("/* {name}: {} bytes */", trimmed.len());
        html = html.replace(trimmed, &placeholder);
    }
    // The media-query head script is inlined only on pages that need it;
    // it is a compiled bundle, so it is normalised like the runtime.
    if !media_query.is_empty() {
        html = html
            .replace(media_query, &format!("/* media_query.js: {} bytes */", media_query.len()));
    }
    html
}

fn fnv1a_hex(text: &str) -> String {
    format!("{:016x}", aether_web_ssr::fnv1a_hash_bytes(text.as_bytes()))
}

/// The route's authored script module, as the layout carries it.
fn route_module(route: &Route) -> String {
    let screen = aether_web_ssr::parse_upb_screen_from_bytes(&route.pb)
        .unwrap_or_else(|e| panic!("{} does not parse: {e}", route.label()));
    screen.script_module().to_str().unwrap_or("").to_string()
}

/// One route's line in the ledger.
fn ledger_line(
    route: &Route,
    artifacts: &CanonicalLayoutArtifacts,
    trusted_elsewhere: bool,
    page: &str,
) -> String {
    let mut plugins: Vec<&String> = artifacts.required_plugins.iter().collect();
    plugins.sort();
    let plugins = if plugins.is_empty() {
        "-".to_string()
    } else {
        plugins.iter().map(|p| p.as_str()).collect::<Vec<_>>().join(",")
    };
    format!(
        "{label}  trusted={trusted}  trusted_elsewhere={trusted_elsewhere}  plugins={plugins}  shell={shell}  route_js={route_js}  sandbox_js={sandbox_js}  css={css}  fragments={fragments}  page={page_len}  page_hash={hash}",
        label = route.label(),
        trusted = artifacts.is_trusted,
        shell = artifacts.shell_root_html.len(),
        route_js = artifacts.route_scripts.page_js.len(),
        sandbox_js = artifacts.route_scripts.sandbox_js.as_ref().map_or(0, |s| s.len()),
        css = artifacts.inlined_css.len(),
        fragments = artifacts.deferred_fragments.len(),
        page_len = page.len(),
        hash = fnv1a_hex(page),
    )
}

// ----- comparing -------------------------------------------------------------

fn first_line_difference(expected: &str, actual: &str) -> String {
    let want: Vec<&str> = expected.lines().collect();
    let got: Vec<&str> = actual.lines().collect();
    let n = want.len().min(got.len());
    let at = (0..n).find(|&i| want[i] != got[i]).unwrap_or(n);
    let clip = |s: &str| -> String {
        if s.chars().count() > 160 {
            format!("{}...", s.chars().take(160).collect::<String>())
        } else {
            s.to_string()
        }
    };
    format!(
        "line {}: expected {:?}, got {:?} ({} expected lines, {} actual lines)",
        at + 1,
        want.get(at).map(|s| clip(s)).unwrap_or_default(),
        got.get(at).map(|s| clip(s)).unwrap_or_default(),
        want.len(),
        got.len()
    )
}

fn write_creating_dirs(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .unwrap_or_else(|e| panic!("cannot create {}: {e}", parent.display()));
    }
    std::fs::write(path, text).unwrap_or_else(|e| panic!("cannot write {}: {e}", path.display()));
}

/// Compares (or, in update mode, writes) a set of golden files, keyed by
/// their path under the golden directory.
fn check(what: &str, outputs: &BTreeMap<PathBuf, String>) {
    if update_mode() {
        let dir = golden_update_dir();
        for (rel, text) in outputs {
            write_creating_dirs(&dir.join(rel), text);
        }
        panic!(
            "AETHER_UPDATE_GOLDENS is set: wrote {} {what} goldens to {}. Copy them into \
             client/web/ssr/testdata/golden/, unset the variable, and rerun.",
            outputs.len(),
            dir.display()
        );
    }
    let dir = ssr_golden_dir().unwrap_or_else(|| {
        panic!("no SSR goldens found; generate them with AETHER_UPDATE_GOLDENS=1 (see the module comment)")
    });
    let mut problems = Vec::new();
    for (rel, actual) in outputs {
        let path = dir.join(rel);
        match std::fs::read_to_string(&path) {
            Ok(expected) if expected == *actual => {}
            Ok(expected) => problems.push(format!(
                "{}: {}",
                rel.display(),
                first_line_difference(&expected, actual)
            )),
            Err(e) => problems.push(format!("{}: missing golden ({e})", rel.display())),
        }
    }
    assert!(
        problems.is_empty(),
        "{} {what} golden mismatch(es). If the change is intended, regenerate with \
         AETHER_UPDATE_GOLDENS=1 (see the module comment) and include the diff in the CL:\n  {}",
        problems.len(),
        problems.join("\n  ")
    );
}

// ----- the tests -------------------------------------------------------------

const APACHE_HEADER: &str = "\
// Copyright 2026 Google LLC
//
// Licensed under the Apache License, Version 2.0 (the \"License\");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an \"AS IS\" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

";

/// The artifacts' `Debug` text with `required_plugins` (a `HashSet`, whose
/// iteration order differs between two renders) listed sorted, and
/// `repeater_slots` cleared (since `row_templates: false` skips recording them).
fn canonical_debug(mut art: CanonicalLayoutArtifacts) -> String {
    art.repeater_slots.clear();
    let mut plugins: Vec<String> = art.required_plugins.drain().collect();
    plugins.sort();
    format!("{art:?} required_plugins={plugins:?}")
}

/// Rendering a list's rows from recorded row templates (`RowTemplate`) is an
/// optimization only: every route, with every row rendered (windowing off),
/// in production and development mode, renders exactly the same artifacts as
/// visiting the row node for every item.
#[test]
fn row_templates_render_exactly_what_the_visitor_renders() {
    let registry = AtomicStyleRegistry::new(CompilationMode::Production).freeze();
    let render = |route: &Route, is_development: bool, row_templates: bool| {
        let options = aether_web_ssr::SsrRenderOptions {
            row_templates,
            ..aether_web_ssr::SsrRenderOptions::eager()
        };
        let art = transcode_protobuf_direct_single_pass_with_options(
            &route.pb,
            &route.path(),
            "/_aether/styles/aether.css",
            FIXTURES.app_css_hash,
            "{}",
            is_development,
            &registry,
            route.trusted_at(&route.path()),
            &options,
        )
        .unwrap_or_else(|e| panic!("{} failed to render: {e}", route.label()));
        canonical_debug(art)
    };
    let mut rendered = 0;
    for route in corpus() {
        for is_development in [false, true] {
            let templated = render(&route, is_development, true);
            let visited = render(&route, is_development, false);
            if templated != visited {
                let at = templated
                    .bytes()
                    .zip(visited.bytes())
                    .position(|(a, b)| a != b)
                    .unwrap_or(templated.len().min(visited.len()));
                let from = at.saturating_sub(200);
                panic!(
                    "{} (development: {is_development}): row templates changed the output at byte {at}:\n  templated: {}\n  visited:   {}",
                    route.label(),
                    String::from_utf8_lossy(&templated.as_bytes()[from..(at + 200).min(templated.len())]),
                    String::from_utf8_lossy(&visited.as_bytes()[from..(at + 200).min(visited.len())]),
                );
            }
            rendered += 1;
        }
    }
    assert!(rendered > 0, "the corpus is empty");
}

/// Every route's page, route scripts and ledger line.
#[test]
fn every_route_matches_its_goldens() {
    let mut outputs = BTreeMap::new();
    let mut ledger = String::from(
        "# One line per route: trust as the application's sandbox.trusted_routes decides it at the route's\n\
         # own path and at a foreign path (/elsewhere/...), the plugins the page requires, and the byte size\n\
         # of each emitted part. Regenerate with AETHER_UPDATE_GOLDENS=1 (see tests/ssr_golden_test.rs).\n",
    );
    for route in corpus() {
        let art = artifacts(&route, &route.path());
        let page_html = page(&art, None, ScriptInlineStrategy::Cold);
        // Trust at a path the route does not live at. Trust is a property
        // of the path the server serves, decided from the configuration
        // alone, so nothing in the layout can carry it to a foreign path;
        // the reference configurations must not cover one either.
        let trusted_elsewhere = route.trusted_at(&format!("/elsewhere{}", route.path()));
        assert!(
            !trusted_elsewhere,
            "{}: the application's trusted_routes cover /elsewhere/...",
            route.label()
        );
        ledger.push_str(&ledger_line(&route, &art, trusted_elsewhere, &page_html));
        ledger.push('\n');
        outputs.insert(route.golden_rel("page.html"), page_html);
        let scripts = &art.route_scripts;
        if !scripts.page_js.is_empty() {
            outputs.insert(
                route.golden_rel("route.js"),
                format!("{APACHE_HEADER}{}\n", scripts.page_js),
            );
        }
        if let Some(sandbox_js) = &scripts.sandbox_js {
            assert!(!art.is_trusted, "{}: a trusted route shipped a sandbox script", route.label());
            outputs
                .insert(route.golden_rel("sandbox.js"), format!("{APACHE_HEADER}{sandbox_js}\n"));
        }
        if !art.is_trusted {
            // The page never holds an untrusted route's script, not even as
            // a string: every `s_` handler is a marker, and the module is
            // only in the sandbox script. (A production manifest writes the
            // marker without spaces.)
            for line in scripts.page_js.lines().filter(|l| l.trim_start().starts_with("\"s_")) {
                assert!(
                    line.replace(' ', "").contains(":{sandbox:\"s_"),
                    "{}: untrusted script handler reached the page script: {line}",
                    route.label()
                );
            }
            let module = route_module(&route);
            if !module.trim().is_empty() {
                assert!(
                    !scripts.page_js.contains(module.trim()),
                    "{}: untrusted module reached the page script",
                    route.label()
                );
                assert!(
                    scripts.sandbox_js.as_deref().is_some_and(|s| s.contains(module.trim())),
                    "{}: untrusted module missing from the sandbox script",
                    route.label()
                );
            }
        }
    }
    outputs.insert(PathBuf::from("ledger.txt"), ledger);
    check("route", &outputs);
}

/// The blank template's index under every script inline strategy, for a
/// cold and a warm client: where the runtime tag goes and what it carries.
#[test]
fn script_inline_strategies_match_their_goldens() {
    let route = corpus()
        .into_iter()
        .find(|r| r.label() == "blank/index")
        .expect("the blank template's index is in the corpus");
    let art = artifacts(&route, &route.path());
    let mut outputs = BTreeMap::new();
    for (strategy, name) in [
        (ScriptInlineStrategy::Cold, "cold"),
        (ScriptInlineStrategy::Always, "always"),
        (ScriptInlineStrategy::Never, "never"),
    ] {
        for (client, client_name) in [(None, "cold_client"), (Some("warm"), "warm_client")] {
            outputs.insert(
                Path::new("strategies").join(format!("blank_index.{name}.{client_name}.page.html")),
                page(&art, client, strategy),
            );
        }
    }
    check("strategy", &outputs);
}

/// Content Security Policy readiness. Aether pages ship a hash-based policy
/// (`aether_web_ssr::csp`): each inline script is allowed by its hash and
/// every other script must be a same-origin file. Markup no hash can allow --
/// inline event handlers, `javascript:` URLs -- must never be emitted, script
/// URLs must be same-origin, and inline scripts must not evaluate text.
fn assert_csp_clean(label: &str, html: &str, required_components: &[String]) {
    let violations = aether_web_ssr::csp::inline_code_violations(html);
    assert!(violations.is_empty(), "{label}: markup a hash-based CSP cannot allow: {violations:?}");
    for script in aether_web_ssr::csp::inline_scripts(html) {
        for banned in ["eval(", "new Function(", "Function(\"", "setTimeout(\"", "setInterval(\""] {
            assert!(
                !script.body.contains(banned),
                "{label}: inline script evaluates text ({banned})"
            );
        }
    }
    // Script URLs are same-origin, or on an origin the page's import map
    // (application configuration) declares and the policy therefore allows.
    let allowed = aether_web_ssr::csp::import_map_origins(html);
    let lower = html.to_ascii_lowercase();
    for attr in ["<script src=\"", "rel=\"modulepreload\" href=\""] {
        let mut rest = lower.as_str();
        while let Some(i) = rest.find(attr) {
            rest = &rest[i + attr.len()..];
            let url = &rest[..rest.find('"').unwrap_or(rest.len())];
            let same_origin = url.starts_with('/') && !url.starts_with("//");
            let declared =
                aether_web_ssr::csp::url_origin(url).is_some_and(|o| allowed.contains(&o));
            assert!(
                same_origin || declared,
                "{label}: script URL not allowed by script-src: {url}"
            );
        }
    }
    // The page declares its policy in <head>, before any script, and that
    // policy allows exactly the inline scripts the page carries.
    let policy = aether_web_ssr::csp::policy_from_meta(html).unwrap_or_else(|| {
        panic!("{label}: no <meta http-equiv=Content-Security-Policy> in <head>")
    });
    let meta_at = lower.find("http-equiv=\"content-security-policy\"").unwrap_or(usize::MAX);
    let first_script = lower.find("<script").unwrap_or(usize::MAX);
    assert!(meta_at < first_script, "{label}: the CSP meta tag must precede every script");
    let script_src = policy.split(';').next().unwrap_or("");
    for script in aether_web_ssr::csp::inline_scripts(html) {
        let source = aether_web_ssr::csp::script_hash_source(script.body);
        assert!(
            script_src.split_whitespace().any(|t| t == source),
            "{label}: inline script not allowed by the declared policy: {}",
            &script.body[..script.body.len().min(80)]
        );
    }
    for origin in &allowed {
        let script_src = policy.split(';').next().unwrap_or("");
        assert!(
            script_src.split_whitespace().any(|t| t == origin),
            "{label}: {origin} missing from {policy}"
        );
    }
    let csp_tokens: std::collections::HashSet<&str> = policy
        .split(|c: char| c.is_whitespace() || c == ';')
        .filter(|t| !t.is_empty())
        .collect();
    for banned in ["'unsafe-inline'", "'unsafe-eval'", "'strict-dynamic'"] {
        assert!(!csp_tokens.contains(banned), "{label}: {policy}");
    }
    let allows_wasm = required_components.iter().any(|c| {
        aether_web_ssr::native_views::native_view_schema(c).is_some_and(|s| s.wasm_unsafe_eval)
    });
    assert!(
        allows_wasm || !csp_tokens.contains("'wasm-unsafe-eval'"),
        "{label}: unexpected 'wasm-unsafe-eval' in {policy}"
    );
}

#[test]
fn every_golden_page_is_csp_clean() {
    for route in corpus() {
        let art = artifacts(&route, &route.path());
        for (strategy, client) in [
            (ScriptInlineStrategy::Cold, None),
            (ScriptInlineStrategy::Always, Some("warm")),
            (ScriptInlineStrategy::Never, Some("warm")),
        ] {
            assert_csp_clean(
                &route.label(),
                &raw_page(&art, client, strategy),
                &art.required_components,
            );
        }
    }
}

#[test]
fn precompiled_template_and_state_slots_match_corpus_goldens() {
    for route in corpus() {
        let path = route.path();
        let art = artifacts(&route, &path);

        // 1. Verify HtmlSlot invariants and default-state identity on every route.
        let mut prev_end = 0usize;
        for slot in &art.state_slots {
            assert!(
                slot.start >= prev_end
                    && slot.start <= slot.end
                    && slot.end <= art.shell_root_html.len(),
                "{}: invalid or overlapping HtmlSlot {:?} (prev_end={}, len={})",
                route.label(),
                slot,
                prev_end,
                art.shell_root_html.len()
            );
            prev_end = slot.end;
        }
        let mut prev_rep_end = 0usize;
        for slot in &art.repeater_slots {
            assert!(
                slot.rows_start >= prev_rep_end
                    && slot.rows_start <= slot.rows_end
                    && slot.rows_end <= art.shell_root_html.len()
                    && slot
                        .total_attr_span
                        .is_none_or(|(ts, te)| ts <= te && te <= slot.rows_start),
                "{}: invalid or overlapping RepeaterSlot {:?} (prev_end={}, len={})",
                route.label(),
                slot,
                prev_rep_end,
                art.shell_root_html.len()
            );
            prev_rep_end = slot.rows_end;
        }
        assert_eq!(
            art.render_shell_root_with_state(&art.dynamic_state).as_ref(),
            art.shell_root_html,
            "{}: render_shell_root_with_state with default state must match shell_root_html",
            route.label()
        );

        // 2. Verify ProtoWebLayoutTemplate round-trip preserves page HTML, route scripts, and
        //    slots.
        let tmpl = art.to_proto_web_template();
        let mut roundtripped =
            CanonicalLayoutArtifacts::from_proto_web_template(&tmpl, Some(&path));
        roundtripped.inlined_css = art.inlined_css.clone();
        let mut rt_prev_end = 0usize;
        for slot in &roundtripped.state_slots {
            assert!(
                slot.start >= rt_prev_end
                    && slot.start <= slot.end
                    && slot.end <= roundtripped.shell_root_html.len(),
                "{}: invalid or overlapping round-tripped HtmlSlot {:?}",
                route.label(),
                slot
            );
            rt_prev_end = slot.end;
        }
        let mut expected_repeater_slots = art.repeater_slots.clone();
        if roundtripped.shell_root_html.len() > art.shell_root_html.len() {
            let delta = (roundtripped.shell_root_html.len() - art.shell_root_html.len()) as isize;
            aether_web_ssr::web::shift_repeater_slots_after(&mut expected_repeater_slots, 0, delta);
        }
        assert_eq!(
            roundtripped.repeater_slots,
            expected_repeater_slots,
            "{}: repeater_slots changed across ProtoWebLayoutTemplate round-trip",
            route.label()
        );
        assert_eq!(
            roundtripped.render_shell_root_with_state(&roundtripped.dynamic_state).as_ref(),
            roundtripped.shell_root_html,
            "{}: round-tripped render_shell_root_with_state with default state must match shell_root_html",
            route.label()
        );
        assert_eq!(
            roundtripped.route_scripts,
            art.route_scripts,
            "{}: route_scripts changed across ProtoWebLayoutTemplate round-trip",
            route.label()
        );
        assert_eq!(
            page(&roundtripped, None, ScriptInlineStrategy::Cold),
            page(&art, None, ScriptInlineStrategy::Cold),
            "{}: full page HTML changed across ProtoWebLayoutTemplate round-trip",
            route.label()
        );
    }
}

#[test]
fn rtl_layout_parity_emits_logical_and_physical_css_dir_auto_and_mirror_in_rtl() {
    let route = corpus()
        .into_iter()
        .find(|r| r.label() == "aetherux/jsx/rtl_layout_parity")
        .expect("aetherux/jsx/rtl_layout_parity must be in the corpus");
    let art = artifacts(&route, &route.path());
    let html = raw_page(&art, None, ScriptInlineStrategy::Cold);
    assert_csp_clean(&route.label(), &html, &art.required_components);
    assert!(
        html.contains("<html lang=\"ar\" dir=\"rtl\""),
        "rtl_layout_parity must emit <html lang=\"ar\" dir=\"rtl\": {html}"
    );
    // Static styles are atomic rules in the page CSS, one longhand per rule.
    for expected in [
        "padding-inline-start: 32px;",
        "padding-inline-end: 4px;",
        "padding: 4px 4px 4px 32px;",
        "margin-inline-start: 32px;",
        "margin-inline-end: 4px;",
        "margin-left: 32px;",
        "inset-inline-start: 28px;",
        "left: 28px;",
        "border-inline-start: 16px solid #0369a1;",
        "border-inline-end: 2px solid #94a3b8;",
        "border-left: 16px solid #be185d;",
        "border-right: 2px solid #94a3b8;",
        "border-start-start-radius: 20px;",
        "border-end-end-radius: 20px;",
        "border-top-left-radius: 20px;",
        "border-bottom-right-radius: 20px;",
        "text-align: start",
        "text-align: end",
        "text-align: left",
        "text-align: right",
        "id=\"rtl-dir-auto-ar\"",
        "id=\"rtl-dir-auto-en\"",
        "id=\"rtl-dir-auto-neutral\"",
        "dir=\"auto\"",
        ".ae-mirror-rtl:dir(rtl) { transform: scaleX(-1); }",
        "id=\"rtl-mirrored-img\" class=\"",
        " ae-mirror-rtl rtl:-scale-x-100\"",
        " ae-mirror-rtl ae-svg\"",
    ] {
        assert!(html.contains(expected), "rtl_layout_parity HTML missing {expected:?}");
    }
}

#[test]
fn every_golden_route_renders_cleanly_under_ar_xb_pseudo_locale() {
    let styles = FrameworkStylesConfig::default();
    let scripts = FrameworkScriptsConfig { inline: ScriptInlineStrategy::Cold };
    let head = reference_head_config();
    for route in corpus() {
        let art = artifacts(&route, &route.path());
        let mut state_val = if art.dynamic_state.is_object() {
            art.dynamic_state.clone()
        } else {
            serde_json::json!({})
        };
        if let Some(obj) = state_val.as_object_mut() {
            obj.insert(
                "sys".to_string(),
                serde_json::json!({
                    "locale": "ar-XB",
                    "dir": "rtl"
                }),
            );
        }
        let state_json = serde_json::to_string(&state_val).expect("serialize ar-XB state");
        let (chunk1, chunk2_engine, deferred, chunk2_tail) =
            build_aether_html_chunks_from_artifacts_full(
                &art,
                FIXTURES.app_css,
                FIXTURES.app_css_hash,
                &state_json,
                None,
                !art.embedded,
                None,
                None,
                None,
                Some(FIXTURES.runtime_js),
                Some(FIXTURES.runtime_hash),
                false,
                Some(FIXTURES.site_url),
                None,
                Some(&styles),
                Some(&scripts),
                Some(head),
                true,
            );
        let mut full = chunk1;
        full.push_str(&chunk2_engine);
        if !deferred.is_empty() {
            full.push('\n');
            full.push_str(&deferred.join("\n"));
        }
        full.push_str(&chunk2_tail);
        if !art.embedded {
            assert_csp_clean(&format!("{} (ar-XB)", route.label()), &full, &art.required_components);
            let expected_lang = art.language_tag.as_deref().unwrap_or("ar-XB");
            let expected_dir = art.layout_direction.as_deref().unwrap_or("rtl");
            assert!(
                full.contains(&format!("<html lang=\"{expected_lang}\" dir=\"{expected_dir}\"")),
                "{}: expected <html lang=\"{expected_lang}\" dir=\"{expected_dir}\"> under ar-XB",
                route.label()
            );
            assert!(
                full.contains("\"locale\":\"ar-XB\""),
                "{}: __AE_SYSTEM__ must record negotiated locale ar-XB",
                route.label()
            );
        }
    }
}

/// The i18n showcase (`aetherux/jsx/17_i18n`) once per locale, localized the
/// way the server does it (`handlers/layout_request.rs::localize_screen_messages`):
/// the screen's default messages are resolved against the application's
/// catalogs for the locale, then rendered with that locale's `sys.locale` and
/// `sys.dir`. A catalog edit, a plural-rule change or a direction regression
/// shows up as a diff in `17_i18n.<locale>.page.html`.
#[test]
fn i18n_showcase_matches_its_locale_goldens() {
    use aether_web_ssr::ProtoSerialize;
    use protobuf::prelude::*;

    let route = corpus()
        .into_iter()
        .find(|r| r.label() == "aetherux/jsx/17_i18n")
        .expect("aetherux/jsx/17_i18n must be in the corpus");
    let locales_dir = apps_dir().join("aetherux").join("locales");
    let supported: Vec<String> = ["en", "es", "ar", "ja"].iter().map(|s| s.to_string()).collect();
    let catalog = aether_i18n_catalog::CatalogBundle::load_from_dir(&locales_dir, "en", &supported)
        .unwrap_or_else(|e| panic!("cannot load {}: {e}", locales_dir.display()));
    let registry = AtomicStyleRegistry::new(CompilationMode::Production).freeze();
    let path = route.path();
    let mut outputs = BTreeMap::new();
    for (locale, dir) in [("en", "ltr"), ("ar", "rtl"), ("ja", "ltr")] {
        let mut screen = aether_web_ssr::parse_upb_screen_from_bytes(&route.pb)
            .unwrap_or_else(|e| panic!("{} does not parse: {e}", route.label()));
        let defaults = aether_literal_json::screen_messages_to_map(&screen.as_view());
        assert!(!defaults.is_empty(), "{}: the showcase embeds no messages", route.label());
        let resolved = catalog.resolve_screen_messages(locale, &defaults);
        aether_literal_json::set_screen_messages(&mut screen, &resolved);
        let pb = screen.serialize().expect("serialize localized screen").to_vec();
        let state_json =
            serde_json::json!({ "sys": { "locale": locale, "dir": dir, "deviceLocale": "en-US" } })
                .to_string();
        let mut art = transcode_protobuf_direct_single_pass_with_trust(
            &pb,
            &path,
            "/_aether/styles/aether.css",
            FIXTURES.app_css_hash,
            &state_json,
            false,
            &registry,
            route.trusted_at(&path),
        )
        .unwrap_or_else(|e| panic!("{} failed to render in {locale}: {e}", route.label()));
        if art.prefetch.is_none() {
            art.prefetch = Some("hover".to_string());
        }
        let raw = raw_page(&art, None, ScriptInlineStrategy::Cold);
        assert_csp_clean(&format!("{} ({locale})", route.label()), &raw, &art.required_components);
        assert!(
            raw.contains(&format!("<html lang=\"{locale}\" dir=\"{dir}\"")),
            "{}: expected <html lang=\"{locale}\" dir=\"{dir}\">",
            route.label()
        );
        outputs.insert(route.golden_rel(&format!("{locale}.page.html")), normalise(raw));
    }
    check("i18n locale", &outputs);
}
