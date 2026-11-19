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

//! Determinism and golden coverage for the routes of the reference
//! application and the blank template.
//!
//! The corpus is what the bundler would compile: every `.tsx` under an
//! application's `src/`, outside the directories the bundler skips
//! (`components`, `images`, `styles`, ...). For the reference application that
//! is the shell (`index`, `debug`, `error`, `dev_menu`) and every `jsx/*`
//! tutorial route; for the blank template its three shell routes; for Aether
//! Studio (`server/studio`, whose sources are under `app/`) its page. Each
//! is compiled the way the bundler compiles it -- `DiskFileResolver`,
//! `resolve_dir` set to the application's `src` root, the `parity` profile,
//! scripting on -- and trusted: a route's trust only caps the commands one
//! trigger may run (AE1040), and no corpus route reaches the cap, so this is
//! also what the bundler produces for the routes it compiles untrusted.
//!
//! The compiler emits the canonical wire encoding (`aether_wire`: map entries
//! in key order, otherwise upb's default encoding), so results are compared
//! as bytes first. When bytes differ the parsed `UIScreen`s are compared with
//! `protobuf::message_eq` to tell a real change (reported field by field) from
//! an encoding change (same message, different bytes -- regenerate).
//!
//! The rendered page is covered the same way: each route is also put through
//! the web SSR here and in a fresh process, and the HTML must agree byte for
//! byte. That is what catches a proto map, a `HashMap` or a `HashSet` being
//! walked in hash order somewhere between the screen and the markup.
//!
//! Goldens live at `testdata/golden/<app>/<route>.pb`, where `<route>` is the
//! source path under `src/` without its extension
//! (`aetherux/jsx/09_todomvc.pb`, `blank/index.pb`).
//!
//! # Regenerating goldens
//!
//! ```text
//! bazel test //compilers/jsx:aether_compiler_route_test \
//!     --test_env=AETHER_UPDATE_GOLDENS=1 --test_output=errors
//! unzip -o bazel-testlogs/compilers/jsx/aether_compiler_route_test/test.outputs/outputs.zip \
//!     -d compilers/jsx/testdata
//! ```
//!
//! Update mode writes every screen to `$TEST_UNDECLARED_OUTPUTS_DIR/golden/` and
//! then fails on purpose, so a run with the variable left set can never pass.
//! Under plain `cargo test` (no undeclared-outputs directory) it writes straight
//! into `testdata/golden/`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use aether_compiler::aether_web_ssr::DiagnosticCode;
use aether_compiler::{
    CompileOptions, CompilerProfile, DiagnosticSink, DiskFileResolver, Source, Trust,
};
use layout_rust_proto::UIScreen;
use protobuf::{message_eq, Parse};

/// Environment variable naming a directory a child process should write one
/// `<app>/<route>.pb` and one `<app>/<route>.html` per route into. Set only by
/// the `..._in_a_fresh_process` tests.
const CHILD_OUT_ENV: &str = "AETHER_ROUTE_CHILD_OUT";

/// Directories under `src/` the bundler does not look for routes in
/// (`tools/src/bundler_output.rs`, `collect_layout_files_recursive`), plus any
/// directory whose name starts with a dot.
const SKIPPED_DIRS: [&str; 9] = [
    "components",
    "images",
    "native_views",
    "styles",
    "js",
    "assets",
    "vendor",
    "client_versions",
    "node_modules",
];

/// Locates a checked-in directory, under runfiles or a plain `cargo test`.
///
/// `env_var` names the directory relative to the workspace root; the BUILD
/// rule sets it. `marker` is a path inside the directory that must exist for a
/// candidate to count, so an empty runfiles stub is not mistaken for the tree.
fn locate(env_var: &str, cargo_relative: &str, marker: &str) -> Option<PathBuf> {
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
    // `cargo test` runs with the crate directory as cwd.
    candidates.push(PathBuf::from(cargo_relative));
    candidates.into_iter().find(|c| c.join(marker).exists())
}

/// An application whose routes are in the corpus: the directory holding its
/// `aether_app_config.json` and `src/`, and the name of its golden
/// subdirectory. `min_routes` is the floor below which the corpus is taken to
/// have collapsed (a moved directory, a missing data dep) rather than shrunk.
struct App {
    label: &'static str,
    root: PathBuf,
    /// The source directory under `root` (`src`; Aether Studio's is `app`).
    src: &'static str,
    min_routes: usize,
}

fn apps() -> Vec<App> {
    vec![
        App {
            label: "aetherux",
            root: locate("AETHER_APP_ROOT", "../../apps/aetherux", "aether_app_config.json")
                .expect("apps/aetherux is not in runfiles; is the `corpus_sources` data dep present?"),
            src: "src",
            // 4 shell routes, 19 under jsx/.
            min_routes: 20,
        },
        App {
            label: "blank",
            root: locate("AETHER_TEMPLATE_ROOT", "../../apps/templates/blank", "aether_app_config.json")
                .expect("apps/templates/blank is not in runfiles; is the `template_sources` data dep present?"),
            src: "src",
            // index, debug, error.
            min_routes: 3,
        },
        App {
            label: "studio",
            root: locate("AETHER_STUDIO_ROOT", "../../server/studio", "aether_app_config.json")
                .expect("server/studio is not in runfiles; is the `studio_app_sources` data dep present?"),
            src: "app",
            // index.
            min_routes: 1,
        },
    ]
}

/// The reference application, which also hosts the documentation pages the
/// diagnostic codes link to.
fn reference_app_root() -> PathBuf {
    apps().remove(0).root
}

/// The checked-in golden directory, if any golden exists yet.
fn golden_dir() -> Option<PathBuf> {
    let dir = locate("AETHER_GOLDEN_DIR", "testdata/golden", ".")?;
    Some(dir)
}

/// Where update mode writes: `$TEST_UNDECLARED_OUTPUTS_DIR/golden` under Bazel,
/// the source directory itself under cargo.
fn golden_update_dir() -> PathBuf {
    if let Ok(out) = std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
        return Path::new(&out).join("golden");
    }
    PathBuf::from("testdata/golden")
}

fn update_mode() -> bool {
    std::env::var_os("AETHER_UPDATE_GOLDENS").is_some_and(|v| !v.is_empty() && v != "0")
}

fn scratch_dir(label: &str) -> PathBuf {
    let base =
        std::env::var_os("TEST_TMPDIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("aether_routes_{label}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch directory is creatable");
    dir
}

/// One screen of the corpus.
struct Route {
    /// The application's golden subdirectory (`aetherux`, `blank`).
    app: &'static str,
    /// The application's `src` root: the file's `resolve_dir`.
    src_root: PathBuf,
    /// That root's directory name under the application (`src`, `app`).
    src: &'static str,
    /// The source file's path under `src_root` (`jsx/09_todomvc.tsx`).
    rel: PathBuf,
}

impl Route {
    /// The source file.
    fn path(&self) -> PathBuf {
        self.src_root.join(&self.rel)
    }

    /// The same route in a copy of the application rooted elsewhere.
    fn relocated(&self, app_root: &Path) -> Route {
        Route { app: self.app, src_root: app_root.join(self.src), src: self.src, rel: self.rel.clone() }
    }

    /// The route's name: its path under `src/` without the extension, with
    /// `/` separators whatever the host uses.
    fn name(&self) -> String {
        self.rel
            .with_extension("")
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/")
    }

    /// `<app>/<route>`: how a route is named in failure messages.
    fn label(&self) -> String {
        format!("{}/{}", self.app, self.name())
    }

    /// The golden's path under the golden directory (`aetherux/jsx/09_todomvc.pb`).
    fn golden_rel(&self) -> PathBuf {
        Path::new(self.app).join(format!("{}.pb", self.name()))
    }

    /// Where a child process leaves the route's rendered page.
    fn html_rel(&self) -> PathBuf {
        Path::new(self.app).join(format!("{}.html", self.name()))
    }
}

/// Every `.tsx` under `dir`, descending into the directories the bundler would.
fn collect_tsx(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("cannot list {}: {e}", dir.display()))
        .flatten()
    {
        let path = entry.path();
        if path.is_dir() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if !name.starts_with('.') && !SKIPPED_DIRS.contains(&name.as_ref()) {
                collect_tsx(&path, out);
            }
        } else if path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("tsx") {
            out.push(path);
        }
    }
}

/// The corpus: every route of every application, sorted by label so a
/// failure message reads the same on every machine (`read_dir` order is
/// filesystem-dependent).
fn corpus() -> Vec<Route> {
    let mut routes = Vec::new();
    for app in apps() {
        let src_root = app.root.join(app.src);
        let mut paths = Vec::new();
        collect_tsx(&src_root, &mut paths);
        assert!(
            paths.len() >= app.min_routes,
            "route corpus collapsed: only {} .tsx files under {} (expected at least {})",
            paths.len(),
            src_root.display(),
            app.min_routes
        );
        for path in paths {
            let rel = path.strip_prefix(&src_root).expect("collected under src_root").to_path_buf();
            routes.push(Route { app: app.label, src_root: src_root.clone(), src: app.src, rel });
        }
    }
    routes.sort_by_key(|r| r.label());
    routes
}

/// Compiles one route exactly as the bundler does (`compile_single_layout` in
/// `tools/src/bundler_compile.rs`): `resolve_dir` is the application's `src`
/// root, so a relative import may not leave it.
fn compile(route: &Route) -> Result<Vec<u8>, String> {
    let mut sink = DiagnosticSink::new();
    let path = route.path();
    let opts = CompileOptions {
        profile: CompilerProfile::Parity,
        scripting: true,
        trust: Trust::Trusted,
        resolve_dir: Some(route.src_root.as_path()),
        initial_state: None,
        component_libraries: &[],
    };
    aether_compiler::compile(
        Source::File { path: path.as_path() },
        &DiskFileResolver,
        &opts,
        &mut sink,
    )
    .map_err(|e| e.describe(&sink))
}

fn compile_or_panic(route: &Route) -> Vec<u8> {
    compile(route).unwrap_or_else(|e| {
        panic!("{} ({}) failed to compile:\n{e}", route.label(), route.path().display())
    })
}

/// Renders a compiled route the way the server does -- the single-pass
/// transcoder against an empty atomic-style registry, then the full page --
/// so the result carries the markup, the expression manifest and the state
/// JSON.
fn render_html(pb: &[u8], route: &Route) -> String {
    use aether_compiler::aether_web_ssr as ssr;
    let registry = ssr::AtomicStyleRegistry::new(ssr::CompilationMode::Production).freeze();
    let path = format!("/{}", route.name());
    let artifacts = ssr::transcode_protobuf_direct_single_pass(
        pb,
        &path,
        "/_aether/styles/aether.css",
        "h",
        "{}",
        false,
        &registry,
    )
    .unwrap_or_else(|e| panic!("{} failed to render: {e}", route.label()));
    ssr::web::build_aether_full_html_from_artifacts(&artifacts, &path, "", "h", "{}", None, None)
}

fn parse(bytes: &[u8], what: &str) -> UIScreen {
    UIScreen::parse(bytes).unwrap_or_else(|e| panic!("{what}: protobuf parse failed: {e}"))
}

fn write_creating_dirs(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .unwrap_or_else(|e| panic!("cannot create {}: {e}", parent.display()));
    }
    std::fs::write(path, bytes).unwrap_or_else(|e| panic!("cannot write {}: {e}", path.display()));
}

/// A readable account of the first place two screens differ, built from their
/// `Debug` renderings. Good enough to point at the field; not a full diff.
fn first_difference(expected: &UIScreen, actual: &UIScreen) -> String {
    let want = format!("{expected:#?}");
    let got = format!("{actual:#?}");
    let want_lines: Vec<&str> = want.lines().collect();
    let got_lines: Vec<&str> = got.lines().collect();
    let idx = want_lines
        .iter()
        .zip(got_lines.iter())
        .position(|(a, b)| a != b)
        .unwrap_or(want_lines.len().min(got_lines.len()));
    let context = |lines: &[&str]| -> String {
        let start = idx.saturating_sub(3);
        let end = (idx + 4).min(lines.len());
        lines[start..end]
            .iter()
            .enumerate()
            .map(|(i, l)| format!("{:>5} | {l}", start + i + 1))
            .collect::<Vec<_>>()
            .join("\n")
    };
    format!(
        "first difference at debug line {}\n--- expected (golden)\n{}\n--- actual\n{}",
        idx + 1,
        context(&want_lines),
        context(&got_lines)
    )
}

/// Compiles the same source twice in one process; every route must yield the
/// same message. This is the test that catches process-global counters and
/// caches leaking into the output.
#[test]
fn every_route_compiles_identically_twice_in_process() {
    let mut failures = Vec::new();
    for route in corpus() {
        let first = parse(&compile_or_panic(&route), &route.label());
        let second = parse(&compile_or_panic(&route), &route.label());
        if !message_eq(&first, &second) {
            failures.push(format!("{}\n{}", route.label(), first_difference(&first, &second)));
        }
    }
    assert!(
        failures.is_empty(),
        "routes that differ between two compiles:\n{}",
        failures.join("\n\n")
    );
}

/// The half of `every_route_compiles_identically_in_a_fresh_process` that runs
/// in the child. A no-op unless the parent asked for output.
#[test]
fn child_writes_route_screens() {
    let Some(out) = std::env::var_os(CHILD_OUT_ENV) else {
        return;
    };
    let out = PathBuf::from(out);
    for route in corpus() {
        let pb = compile_or_panic(&route);
        write_creating_dirs(&out.join(route.html_rel()), render_html(&pb, &route).as_bytes());
        write_creating_dirs(&out.join(route.golden_rel()), &pb);
    }
}

/// Compiles every route here and in a freshly started process; the bytes
/// must agree. Catches anything seeded per process -- hash randomisation that
/// reaches the output, address-ordered collections, lazily initialised
/// statics -- that two compiles in one process would agree on by accident.
#[test]
fn every_route_compiles_identically_in_a_fresh_process() {
    let out = spawn_child("child");

    let mut failures = Vec::new();
    for route in corpus() {
        let name = route.label();
        let here_bytes = compile_or_panic(&route);
        let child_bytes = std::fs::read(out.join(route.golden_rel()))
            .unwrap_or_else(|e| panic!("child produced no output for {name}: {e}"));
        if here_bytes == child_bytes {
            continue;
        }
        let here = parse(&here_bytes, &name);
        let there = parse(&child_bytes, &name);
        if !message_eq(&here, &there) {
            failures.push(format!("{name}\n{}", first_difference(&here, &there)));
        } else {
            failures.push(format!(
                "{name}: same message, different bytes across processes (first difference at byte {})",
                first_byte_difference(&here_bytes, &child_bytes)
            ));
        }
    }
    let _ = std::fs::remove_dir_all(&out);
    assert!(failures.is_empty(), "routes that differ across processes:\n{}", failures.join("\n\n"));
}

/// Runs the child half of the fresh-process tests and returns the directory it
/// wrote into.
fn spawn_child(label: &str) -> PathBuf {
    let out = scratch_dir(label);
    let status = Command::new(std::env::current_exe().expect("test binary path"))
        .args(["--exact", "child_writes_route_screens", "--test-threads=1"])
        .env(CHILD_OUT_ENV, &out)
        .env_remove("AETHER_UPDATE_GOLDENS")
        .status()
        .expect("child test process starts");
    assert!(status.success(), "child process failed: {status}");
    out
}

/// The first line on which two texts differ, with both versions of it.
fn first_line_difference(a: &str, b: &str) -> String {
    let (mut a_lines, mut b_lines) = (a.lines(), b.lines());
    let mut n = 1;
    loop {
        match (a_lines.next(), b_lines.next()) {
            (Some(x), Some(y)) if x == y => n += 1,
            (x, y) => {
                return format!(
                    "line {n}:\n  here : {}\n  child: {}",
                    x.unwrap_or("<end of document>"),
                    y.unwrap_or("<end of document>")
                )
            }
        }
    }
}

/// Renders every route here and in a freshly started process; the pages must
/// agree byte for byte. The compiled screen is already known to agree (the
/// test above), so a difference here is the renderer's: a map walked in hash
/// order, an address-keyed collection, a per-process seed.
#[test]
fn every_route_renders_identically_in_a_fresh_process() {
    let out = spawn_child("child_html");
    let mut failures = Vec::new();
    for route in corpus() {
        let name = route.label();
        let here = render_html(&compile_or_panic(&route), &route);
        let child = std::fs::read_to_string(out.join(route.html_rel()))
            .unwrap_or_else(|e| panic!("child produced no page for {name}: {e}"));
        if here != child {
            failures.push(format!("{name}: {}", first_line_difference(&here, &child)));
        }
    }
    let _ = std::fs::remove_dir_all(&out);
    assert!(
        failures.is_empty(),
        "routes whose page differs across processes:\n{}",
        failures.join("\n\n")
    );
}
fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("copy target is creatable");
    for entry in std::fs::read_dir(from).expect("copy source is listable").flatten() {
        let target = to.join(entry.file_name());
        let path = entry.path();
        if path.is_dir() {
            copy_tree(&path, &target);
        } else {
            std::fs::copy(&path, &target)
                .unwrap_or_else(|e| panic!("copy {} failed: {e}", path.display()));
        }
    }
}

/// The compiled screen must not depend on where the checkout lives. The
/// bundler, the dev server and this test all run from different absolute
/// paths, and the goldens below are only meaningful if none of that leaks in.
#[test]
fn every_route_compiles_identically_from_a_relocated_copy() {
    let elsewhere = scratch_dir("relocated").join("elsewhere");
    for app in apps() {
        copy_tree(&app.root, &elsewhere.join(app.label));
    }

    let mut failures = Vec::new();
    for route in corpus() {
        let name = route.label();
        let original = parse(&compile_or_panic(&route), &name);
        let moved = parse(&compile_or_panic(&route.relocated(&elsewhere.join(route.app))), &name);
        if !message_eq(&original, &moved) {
            failures.push(format!("{name}\n{}", first_difference(&original, &moved)));
        }
    }
    assert!(
        failures.is_empty(),
        "routes whose output depends on the checkout path:\n{}",
        failures.join("\n\n")
    );
}

/// Every `.pb` under `dir`, as paths relative to it.
fn golden_files(dir: &Path) -> Vec<PathBuf> {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("golden dir is listable").flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(base, &path, out);
            } else if path.extension().and_then(|e| e.to_str()) == Some("pb") {
                out.push(path.strip_prefix(base).expect("under the golden dir").to_path_buf());
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}

/// Offset of the first byte where `a` and `b` differ (or the shorter length).
fn first_byte_difference(a: &[u8], b: &[u8]) -> usize {
    a.iter().zip(b.iter()).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()))
}

/// Every route matches its checked-in golden byte for byte, and every golden
/// still has a route. A mismatch is explained as a message difference when
/// there is one, and as an encoding difference otherwise.
#[test]
fn every_route_matches_its_golden() {
    let routes = corpus();

    if update_mode() {
        let out = golden_update_dir();
        for route in &routes {
            write_creating_dirs(&out.join(route.golden_rel()), &compile_or_panic(route));
        }
        panic!(
            "AETHER_UPDATE_GOLDENS is set: wrote {} goldens to {}. Copy them into compilers/jsx/testdata/golden/ \
             and rerun without the variable.",
            routes.len(),
            out.display()
        );
    }

    let golden_dir = golden_dir().expect(
        "no goldens found; generate them with AETHER_UPDATE_GOLDENS=1 (see the module comment)",
    );
    let mut failures = Vec::new();
    let mut seen = BTreeSet::new();
    for route in &routes {
        let name = route.label();
        let golden_rel = route.golden_rel();
        let golden_path = golden_dir.join(&golden_rel);
        seen.insert(golden_rel);
        let Ok(golden_bytes) = std::fs::read(&golden_path) else {
            failures.push(format!("{name}: no golden at {}", golden_path.display()));
            continue;
        };
        let actual_bytes = compile_or_panic(route);
        if actual_bytes == golden_bytes {
            continue;
        }
        let expected = parse(&golden_bytes, &name);
        let actual = parse(&actual_bytes, &name);
        if !message_eq(&expected, &actual) {
            failures.push(format!("{name}\n{}", first_difference(&expected, &actual)));
        } else {
            failures.push(format!(
                "{name}: same message, different bytes (first difference at byte {} of {} / {}); \
                 the golden is not in the compiler's current canonical encoding",
                first_byte_difference(&golden_bytes, &actual_bytes),
                golden_bytes.len(),
                actual_bytes.len()
            ));
        }
    }
    for file in golden_files(&golden_dir) {
        if !seen.contains(&file) {
            failures
                .push(format!("{}: golden has no route in the corpus (delete it)", file.display()));
        }
    }
    assert!(
        failures.is_empty(),
        "{} golden mismatch(es). If the change is intended, regenerate with AETHER_UPDATE_GOLDENS=1 \
         and say why in the commit message.\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

/// Every checked-in golden keeps the properties every compiled screen must
/// have ([`aether_compiler::screen_invariant_violations`]), read from the
/// goldens themselves rather than a fresh compile, so a golden regenerated
/// past a violation cannot pass.
#[test]
fn every_golden_keeps_the_screen_invariants() {
    let golden_dir = golden_dir().expect(
        "no goldens found; generate them with AETHER_UPDATE_GOLDENS=1 (see the module comment)",
    );
    let files = golden_files(&golden_dir);
    assert!(!files.is_empty(), "no goldens under {}", golden_dir.display());
    let mut failures = Vec::new();
    for file in files {
        let bytes = std::fs::read(golden_dir.join(&file)).expect("golden is readable");
        let screen = parse(&bytes, &file.display().to_string());
        for violation in aether_compiler::screen_invariant_violations(&screen) {
            failures.push(format!("{}: {violation}", file.display()));
        }
    }
    assert!(failures.is_empty(), "goldens that break a screen invariant:\n{}", failures.join("\n"));
}

/// Byte-for-byte stability of the serialized screen across two compiles in
/// one process. The compiled bytes feed the client cache key and the bundle
/// id, so equal screens must be equal bytes, not merely equal messages.
#[test]
fn every_route_serializes_byte_identically() {
    let mut failures = Vec::new();
    for route in corpus() {
        let first = compile_or_panic(&route);
        let second = compile_or_panic(&route);
        if first != second {
            failures.push(format!(
                "{}: first difference at byte {} of {} / {}",
                route.label(),
                first_byte_difference(&first, &second),
                first.len(),
                second.len()
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "routes whose bytes differ between two compiles:\n{}",
        failures.join("\n")
    );
}

/// Every diagnostic code points at a documentation page that exists in the
/// reference application, so `default_doc_url()` can never be a dead link.
#[test]
fn every_diagnostic_code_points_at_an_existing_docs_page() {
    let docs = reference_app_root().join("src/docs");
    let missing: Vec<String> = DiagnosticCode::ALL
        .iter()
        .filter(|code| !docs.join(format!("{}.md", code.doc_page())).is_file())
        .map(|code| format!("{} -> {}.md", code.as_str(), code.doc_page()))
        .collect();
    assert!(
        missing.is_empty(),
        "diagnostic codes whose docs page does not exist:\n{}",
        missing.join("\n")
    );
}
