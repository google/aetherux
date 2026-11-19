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

//! Shared by the integration tests under `tests/`: where the checked-in data
//! is, the fixture file format, a resolver that records what a compile read,
//! and walkers over the emitted script.
//!
//! # Fixtures
//!
//! A fixture is a `.tsx` file under `testdata/fixtures/<group>/`, compiled on
//! its own (`resolve_dir` = its directory), or a directory
//! `testdata/fixtures/<group>/<name>/` whose entry is `src/index.tsx` and
//! whose `resolve_dir` is `src/` -- the shape for fixtures that import. The
//! leading `// @key: value` comment lines say how it is compiled and what
//! must come out:
//!
//! | Directive | Meaning | Default |
//! |---|---|---|
//! | `@expect: AE1061 [AE1062 …]` | every listed code is in the sink | none |
//! | `@forbid: AE1058 […]` | none of the listed codes is in the sink | none |
//! | `@outcome: ok` / `aborted` | `compile` returned `Ok` / `Err` | not checked |
//! | `@profile: permissive` / `parity` / `strict` | `CompileOptions::profile` | `permissive` |
//! | `@scripting: on` / `off` | `CompileOptions::scripting` | `on` |
//! | `@trust: trusted` / `untrusted` | `CompileOptions::trust` | `trusted` |
//! | `@valid-js` | every emitted script parses | not checked |
//! | `@known-gap: <why, and which stage fixes it>` | the expectations above are **violated** today; the test fails when they start holding, so the marker is removed with the fix | none |
//!
//! Whatever the directives, no fixture may cause a read outside its root:
//! `check` enforces that for every fixture, `@known-gap` ones excepted.

#![allow(dead_code)]

use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

use aether_compiler::aether_web_ssr::{CompilerProfile, DiagnosticSink};
use aether_compiler::{CompileError, CompileOptions, FileResolver, Source, Trust};
use expr_rust_proto::ExprView;
use layout_rust_proto::{UINodeView, UIScreen};
use protobuf::Parse;
use serde_json::Value;

/// The crate directory relative to the workspace root; the BUILD rules set
/// `AETHER_JSX_CRATE_DIR` to it.
const CRATE_DIR_ENV: &str = "AETHER_JSX_CRATE_DIR";

/// Locates a checked-in directory under runfiles, or relative to the crate
/// under plain `cargo test`. One of `markers` must exist inside a candidate
/// for it to count, so an empty runfiles stub is not mistaken for the tree.
pub fn locate(env_var: &str, cargo_relative: &str, markers: &[&str]) -> Option<PathBuf> {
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
    candidates.push(PathBuf::from(cargo_relative));
    candidates.into_iter().find(|c| markers.iter().any(|m| c.join(m).exists()))
}

/// The crate directory (`compilers/jsx`), which holds `src/`, `tests/` and
/// `testdata/`. Which of those a test can see depends on its `data`.
pub fn crate_dir() -> PathBuf {
    locate(CRATE_DIR_ENV, ".", &["testdata", "src"])
        .expect("the crate directory is not in runfiles; is `AETHER_JSX_CRATE_DIR` set and the data dep present?")
}

/// `testdata/fixtures/<group>`.
pub fn fixtures_dir(group: &str) -> PathBuf {
    let dir = crate_dir().join("testdata/fixtures").join(group);
    assert!(dir.is_dir(), "no fixture group at {}", dir.display());
    dir
}

/// `testdata/golden`.
pub fn golden_dir() -> PathBuf {
    let dir = crate_dir().join("testdata/golden");
    assert!(dir.is_dir(), "no golden directory at {}", dir.display());
    dir
}

/// Every file under `dir` with the extension, sorted, so failure messages
/// read the same on every machine.
pub fn files_with_extension(dir: &Path, ext: &str) -> Vec<PathBuf> {
    fn walk(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir)
            .unwrap_or_else(|e| panic!("cannot list {}: {e}", dir.display()))
            .flatten()
        {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, ext, out);
            } else if path.extension().and_then(|e| e.to_str()) == Some(ext) {
                out.push(path);
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, ext, &mut out);
    out.sort();
    out
}

/// The production part of a crate source file, for the tests that scan
/// `src/`: everything before the first `#[cfg(test)]` line, which in this
/// crate always opens a test-only module that runs to the end of the file;
/// nothing at all in a file that opens with `#![cfg(test)]`, which is a
/// test module kept in its own file.
pub fn production_lines(text: &str) -> Vec<&str> {
    let first_code = text.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with("//"));
    if first_code == Some("#![cfg(test)]") {
        return Vec::new();
    }
    text.lines().take_while(|l| l.trim() != "#[cfg(test)]").collect()
}

/// What `compile` returned, as a directive asks for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Ok,
    Aborted,
}

/// The `// @key: value` header of a fixture.
#[derive(Clone, Debug)]
pub struct Directives {
    pub expect: Vec<String>,
    pub forbid: Vec<String>,
    pub outcome: Option<Outcome>,
    pub profile: CompilerProfile,
    pub scripting: bool,
    pub trust: Trust,
    pub valid_js: bool,
    pub known_gap: Option<String>,
}

impl Default for Directives {
    fn default() -> Self {
        Self {
            expect: Vec::new(),
            forbid: Vec::new(),
            outcome: None,
            profile: CompilerProfile::Permissive,
            scripting: true,
            trust: Trust::Trusted,
            valid_js: false,
            known_gap: None,
        }
    }
}

impl Directives {
    /// Parses the leading comment lines of `text`. Stops at the first line
    /// that is neither blank nor a `//` comment; an unknown `@key` or a bad
    /// value is a panic naming the file, because a typo here would silently
    /// test nothing.
    pub fn parse(text: &str, what: &Path) -> Self {
        fn bad<T>(what: &Path, key: &str, value: &str) -> T {
            panic!("{}: bad value {value:?} for @{key}", what.display())
        }
        let mut d = Self::default();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let Some(comment) = line.strip_prefix("//") else { break };
            let Some(rest) = comment.trim_start().strip_prefix('@') else { continue };
            let (key, value) = rest.split_once(':').unwrap_or((rest, ""));
            let (key, value) = (key.trim(), value.trim());
            match key {
                "expect" => d.expect.extend(value.split_whitespace().map(str::to_owned)),
                "forbid" => d.forbid.extend(value.split_whitespace().map(str::to_owned)),
                "outcome" => {
                    d.outcome = Some(match value {
                        "ok" => Outcome::Ok,
                        "aborted" => Outcome::Aborted,
                        v => bad(what, key, v),
                    })
                }
                "profile" => {
                    d.profile = CompilerProfile::from_str_opt(value)
                        .unwrap_or_else(|| bad(what, key, value))
                }
                "scripting" => {
                    d.scripting = match value {
                        "on" => true,
                        "off" => false,
                        v => bad(what, key, v),
                    }
                }
                "trust" => {
                    d.trust = match value {
                        "trusted" => Trust::Trusted,
                        "untrusted" => Trust::Untrusted,
                        v => bad(what, key, v),
                    }
                }
                "valid-js" => d.valid_js = true,
                "known-gap" => {
                    assert!(!value.is_empty(), "{}: @known-gap needs a reason", what.display());
                    d.known_gap = Some(value.to_owned())
                }
                other => panic!("{}: unknown fixture directive @{other}", what.display()),
            }
        }
        d
    }
}

/// One fixture: its entry file, the root its imports are confined to, and
/// its directives.
#[derive(Clone, Debug)]
pub struct Fixture {
    /// `<group>/<name>`: how the fixture is named in failure messages.
    pub label: String,
    pub path: PathBuf,
    pub root: PathBuf,
    pub text: String,
    pub directives: Directives,
}

impl Fixture {
    /// The fixture's name in failure messages.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// The options the directives ask for; `resolve_dir` is the fixture's root.
    pub fn options(&self) -> CompileOptions<'_> {
        CompileOptions {
            profile: self.directives.profile,
            scripting: self.directives.scripting,
            trust: self.directives.trust,
            resolve_dir: Some(self.root.as_path()),
            initial_state: None,
            component_libraries: &[],
        }
    }

    /// [`Self::options`] with another profile, for the tests that sweep them.
    pub fn options_with_profile(&self, profile: CompilerProfile) -> CompileOptions<'_> {
        CompileOptions { profile, ..self.options() }
    }
}

/// Every fixture of `group`: the `.tsx` files directly in the group, and the
/// `<name>/src/index.tsx` of each directory fixture. Sorted by path.
pub fn fixtures(group: &str) -> Vec<Fixture> {
    let dir = fixtures_dir(group);
    let mut out = Vec::new();
    for entry in std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("cannot list {}: {e}", dir.display()))
        .flatten()
    {
        let path = entry.path();
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let (entry_file, root) = if path.is_dir() {
            let entry_file = path.join("src/index.tsx");
            assert!(
                entry_file.is_file(),
                "directory fixture {} has no src/index.tsx",
                path.display()
            );
            (entry_file, path.join("src"))
        } else if path.extension().and_then(|e| e.to_str()) == Some("tsx") {
            (path.clone(), dir.clone())
        } else {
            continue;
        };
        let text = std::fs::read_to_string(&entry_file)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", entry_file.display()));
        let directives = Directives::parse(&text, &entry_file);
        out.push(Fixture {
            label: format!("{group}/{name}"),
            path: entry_file,
            root,
            text,
            directives,
        });
    }
    assert!(!out.is_empty(), "no fixtures under {}", dir.display());
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

/// A disk resolver that remembers every path it was asked for.
#[derive(Default)]
pub struct RecordingResolver {
    reads: Mutex<Vec<PathBuf>>,
}

impl RecordingResolver {
    pub fn reads(&self) -> Vec<PathBuf> {
        self.reads.lock().expect("reads lock").clone()
    }
}

impl FileResolver for RecordingResolver {
    fn read_to_string(&self, path: &Path) -> Result<String, std::io::Error> {
        self.reads.lock().expect("reads lock").push(path.to_path_buf());
        std::fs::read_to_string(path)
    }
}

/// `path` with `.` dropped and `..` folded, lexically -- the compiler's own
/// notion of a path, so a read is judged the way the compiler judged it.
pub fn normalize_lexically(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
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

/// Whether `path` is under `root`, both normalized: `root` is a prefix and
/// nothing after it climbs out.
pub fn is_within(path: &Path, root: &Path) -> bool {
    match normalize_lexically(path).strip_prefix(normalize_lexically(root)) {
        Ok(rest) => !rest
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_))),
        Err(_) => false,
    }
}

/// The result of compiling a fixture: the bytes or the error, every finding,
/// and every path the compile asked the resolver for.
pub struct Compiled {
    pub result: Result<Vec<u8>, CompileError>,
    pub sink: DiagnosticSink,
    pub reads: Vec<PathBuf>,
}

impl Compiled {
    pub fn codes(&self) -> BTreeSet<String> {
        self.sink.diagnostics().iter().map(|d| d.code.to_string()).collect()
    }

    pub fn outcome(&self) -> Outcome {
        if self.result.is_ok() {
            Outcome::Ok
        } else {
            Outcome::Aborted
        }
    }

    /// The findings, one per line, for a failure message.
    pub fn findings(&self) -> String {
        if self.sink.is_empty() {
            return "(no diagnostics)".to_owned();
        }
        self.sink.to_text()
    }

    /// Whether some diagnostic's message mentions `text`.
    pub fn mentions(&self, text: &str) -> bool {
        self.sink.diagnostics().iter().any(|d| d.message.contains(text))
    }

    /// The compiled screen, when there is one.
    pub fn screen(&self) -> Option<UIScreen> {
        self.result
            .as_ref()
            .ok()
            .map(|bytes| UIScreen::parse(bytes).expect("compiled bytes parse as a UIScreen"))
    }
}

/// Compiles `fixture` under `opts` through a [`RecordingResolver`].
pub fn compile_with(fixture: &Fixture, opts: &CompileOptions<'_>) -> Compiled {
    let resolver = RecordingResolver::default();
    let mut sink = DiagnosticSink::new();
    let result =
        aether_compiler::compile(Source::File { path: &fixture.path }, &resolver, opts, &mut sink);
    Compiled { result, sink, reads: resolver.reads() }
}

/// Compiles `fixture` the way its directives ask.
pub fn compile(fixture: &Fixture) -> Compiled {
    compile_with(fixture, &fixture.options())
}

/// One script a compiled screen ships, as the client will parse it.
pub struct EmittedScript {
    /// `script_module`, or `<node id>.<trigger>` for an action payload.
    pub label: String,
    pub text: String,
    /// The `script_module` is inlined as `<script type="module">`; an action
    /// payload is the body of `new Function('state', '$event', 'event',
    /// 'Aether', body)` (client/web/runtime/src/aether.ts), a sloppy-mode
    /// script.
    pub module: bool,
}

impl EmittedScript {
    /// Why the script does not parse, or `None` when it does.
    pub fn parse_error(&self) -> Option<String> {
        let source_type =
            if self.module { oxc_span::SourceType::mjs() } else { oxc_span::SourceType::cjs() };
        js_parse_error(&self.text, source_type)
    }
}

/// Every script the screen carries: the `script_module`, then each action's
/// `script_payload` in document order, wrapped as the runtime wraps it.
pub fn emitted_scripts(screen: &UIScreen) -> Vec<EmittedScript> {
    let mut out = Vec::new();
    if !screen.script_module().is_empty() {
        out.push(EmittedScript {
            label: "script_module".to_owned(),
            text: screen.script_module().to_str().unwrap_or("").to_owned(),
            module: true,
        });
    }
    fn walk(node: &UINodeView<'_>, out: &mut Vec<EmittedScript>) {
        for action in node.actions().iter() {
            let payload = action.script_payload();
            if !payload.is_empty() {
                out.push(EmittedScript {
                    label: format!(
                        "{}.{}",
                        node.id().to_str().unwrap_or("?"),
                        action.trigger().to_str().unwrap_or("?")
                    ),
                    text: format!(
                        "function handler(state, $event, event, Aether) {{\n{}\n}}",
                        payload.to_str().unwrap_or("")
                    ),
                    module: false,
                });
            }
        }
        for child in node.children().iter() {
            walk(&child, out);
        }
    }
    if screen.has_root() {
        walk(&screen.root(), &mut out);
    }
    out
}

/// The violations of a fixture's directives against `compiled`, one line each;
/// empty when every expectation holds. Also checks that nothing was read
/// outside the fixture's root.
pub fn violations(fixture: &Fixture, compiled: &Compiled) -> Vec<String> {
    let d = &fixture.directives;
    let mut out = Vec::new();
    let codes = compiled.codes();
    for code in &d.expect {
        if !codes.contains(code) {
            out.push(format!("expected {code}, got {:?}", codes));
        }
    }
    for code in &d.forbid {
        if codes.contains(code) {
            out.push(format!("forbidden {code} was reported"));
        }
    }
    if let Some(outcome) = d.outcome {
        if compiled.outcome() != outcome {
            out.push(format!("expected outcome {outcome:?}, got {:?}", compiled.outcome()));
        }
    }
    for read in &compiled.reads {
        if !is_within(read, &fixture.root) {
            out.push(format!("read outside the fixture root: {}", read.display()));
        }
    }
    if d.valid_js {
        if let Some(screen) = compiled.screen() {
            for script in emitted_scripts(&screen) {
                if let Some(error) = script.parse_error() {
                    out.push(format!("{} does not parse: {error}", script.label));
                }
            }
        }
    }
    out
}

/// Why `js` is not valid as `source_type`, or `None` when it is: the first
/// parse error, else the first early error the binder finds -- a
/// redeclaration (`Identifier has already been declared`), which the
/// parser alone does not see and which is as fatal to a script as a
/// missing brace.
pub fn js_parse_error(js: &str, source_type: oxc_span::SourceType) -> Option<String> {
    let allocator = oxc_allocator::Allocator::default();
    let parsed = oxc_parser::Parser::new(&allocator, js, source_type).parse();
    if let Some(d) = parsed.diagnostics.first() {
        return Some(d.to_string());
    }
    let built =
        oxc_semantic::SemanticBuilder::new().with_check_syntax_error(true).build(&parsed.program);
    let first = built.diagnostics.errors().next().map(|d| d.to_string());
    first
}

/// The three profiles, for the tests that sweep them.
pub const PROFILES: [CompilerProfile; 3] =
    [CompilerProfile::Permissive, CompilerProfile::Parity, CompilerProfile::Strict];

/// Every fixture group: the subdirectories of `testdata/fixtures`, sorted.
pub fn fixture_groups() -> Vec<String> {
    let dir = crate_dir().join("testdata/fixtures");
    let mut out: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("cannot list {}: {e}", dir.display()))
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    out.sort();
    assert!(!out.is_empty(), "no fixture groups under {}", dir.display());
    out
}

/// Every fixture of every group.
pub fn all_fixtures() -> Vec<Fixture> {
    fixture_groups().iter().flat_map(|g| fixtures(g)).collect()
}

/// A fresh, empty directory under the test's temp dir.
pub fn scratch_dir(label: &str) -> PathBuf {
    let base =
        std::env::var_os("TEST_TMPDIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("aether_{label}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch directory is creatable");
    dir
}

/// The first byte at which `a` and `b` differ, or their common length.
pub fn first_byte_difference(a: &[u8], b: &[u8]) -> usize {
    a.iter().zip(b).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()))
}

// ---------------------------------------------------------------------------
// The route corpus: every screen of the reference application and the blank
// template, compiled as `tools/src/bundler.rs` compiles them. The same corpus
// `tests/route_goldens_test.rs` pins against its goldens.
// ---------------------------------------------------------------------------

/// Directories the bundler does not descend into.
const SKIPPED_DIRS: &[&str] = &["components", "native_views", "styles", "images", "icons"];

/// One screen of the route corpus.
#[derive(Clone, Debug)]
pub struct Route {
    /// The application's golden subdirectory (`aetherux`, `blank`).
    pub app: &'static str,
    /// The application's `src` root: the route's `resolve_dir`.
    pub src_root: PathBuf,
    /// The source file's path under `src_root` (`jsx/09_todomvc.tsx`).
    pub rel: PathBuf,
}

impl Route {
    pub fn path(&self) -> PathBuf {
        self.src_root.join(&self.rel)
    }

    /// `jsx/09_todomvc`: the path under `src/` without the extension.
    pub fn name(&self) -> String {
        self.rel
            .with_extension("")
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/")
    }

    /// `<app>/<route>`: how a route is named in failure messages.
    pub fn label(&self) -> String {
        format!("{}/{}", self.app, self.name())
    }

    /// The checked-in golden for the route.
    pub fn golden_path(&self) -> PathBuf {
        golden_dir().join(self.app).join(format!("{}.pb", self.name()))
    }

    /// How the bundler compiles a route: trusted, `parity`, scripting on,
    /// confined to the application's `src`.
    pub fn options(&self) -> CompileOptions<'_> {
        CompileOptions {
            profile: CompilerProfile::Parity,
            scripting: true,
            trust: Trust::Trusted,
            resolve_dir: Some(self.src_root.as_path()),
            initial_state: None,
            component_libraries: &[],
        }
    }

    /// The route compiled through the library.
    pub fn compile(&self) -> Result<Vec<u8>, String> {
        let compiled = self.compile_recording();
        compiled.result.map_err(|e| e.describe(&compiled.sink))
    }

    /// The route compiled through a [`RecordingResolver`], with its findings.
    pub fn compile_recording(&self) -> Compiled {
        let resolver = RecordingResolver::default();
        let mut sink = DiagnosticSink::new();
        let path = self.path();
        let result = aether_compiler::compile(
            Source::File { path: &path },
            &resolver,
            &self.options(),
            &mut sink,
        );
        Compiled { result, sink, reads: resolver.reads() }
    }
}

/// The corpus, sorted by label. Panics when an application is missing from
/// runfiles or has collapsed to fewer routes than it is known to have.
pub fn routes() -> Vec<Route> {
    let apps: [(&str, &str, &str, usize); 2] = [
        ("aetherux", "AETHER_APP_ROOT", "../../apps/aetherux", 20),
        ("blank", "AETHER_TEMPLATE_ROOT", "../../apps/templates/blank", 3),
    ];
    let mut out = Vec::new();
    for (app, env, cargo_relative, min_routes) in apps {
        let root = locate(env, cargo_relative, &["aether_app_config.json"]).unwrap_or_else(|| {
            panic!("{app} is not in runfiles; is `{env}` set and its data dep present?")
        });
        let src_root = root.join("src");
        fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
            for entry in std::fs::read_dir(dir)
                .unwrap_or_else(|e| panic!("cannot list {}: {e}", dir.display()))
                .flatten()
            {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().into_owned();
                if path.is_dir() {
                    if !name.starts_with('.') && !SKIPPED_DIRS.contains(&name.as_str()) {
                        collect(&path, out);
                    }
                } else if path.extension().and_then(|e| e.to_str()) == Some("tsx") {
                    out.push(path);
                }
            }
        }
        let mut paths = Vec::new();
        collect(&src_root, &mut paths);
        assert!(
            paths.len() >= min_routes,
            "route corpus collapsed: {} .tsx files under {} (expected at least {min_routes})",
            paths.len(),
            src_root.display()
        );
        for path in paths {
            let rel = path.strip_prefix(&src_root).expect("collected under src_root").to_path_buf();
            out.push(Route { app, src_root: src_root.clone(), rel });
        }
    }
    out.sort_by_key(|r| r.label());
    out
}

// ---------------------------------------------------------------------------
// The CLI.
// ---------------------------------------------------------------------------

/// The `aether_compiler_cli` binary: next to the crate's sources under
/// runfiles (a `data` dep), or where cargo put it.
pub fn cli_path() -> PathBuf {
    let in_runfiles = crate_dir().join("aether_compiler_cli");
    if in_runfiles.is_file() {
        return in_runfiles;
    }
    if let Some(cargo) = option_env!("CARGO_BIN_EXE_aether_compiler_cli") {
        return PathBuf::from(cargo);
    }
    panic!("aether_compiler_cli is not in runfiles (is the `:aether_compiler_cli` data dep present?) and this is not a cargo build");
}

/// What one CLI run did.
pub struct CliRun {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl CliRun {
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }

    /// The run, for a failure message.
    pub fn describe(&self) -> String {
        format!("exit {:?}\n--- stdout\n{}\n--- stderr\n{}", self.code, self.stdout, self.stderr)
    }
}

/// Runs the CLI with `args` and waits for it.
pub fn run_cli<I, S>(args: I) -> CliRun
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    let output =
        std::process::Command::new(cli_path()).args(args).output().expect("the CLI starts");
    CliRun {
        code: output.status.code(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

/// The node with `id`, anywhere under the screen's root.
pub fn find_node<'s>(screen: &'s UIScreen, id: &str) -> Option<UINodeView<'s>> {
    fn walk<'s>(node: UINodeView<'s>, id: &str) -> Option<UINodeView<'s>> {
        if node.id().to_str().ok() == Some(id) {
            return Some(node);
        }
        node.children().iter().find_map(|c| walk(c, id))
    }
    if screen.has_root() {
        walk(screen.root(), id)
    } else {
        None
    }
}

/// Every function name, identifier, string and integer constant in an
/// expression tree, in evaluation order: `fn:_+_`, `id:count`, `str:x`,
/// `int:1` -- enough to check *how* a binding lowered without spelling out
/// the whole tree.
pub fn expr_atoms(e: &ExprView<'_>, out: &mut Vec<String>) {
    if e.has_call_expr() {
        let call = e.call_expr();
        out.push(format!("fn:{}", call.function().to_str().unwrap_or("?")));
        if call.has_target() {
            expr_atoms(&call.target(), out);
        }
        for arg in call.args().iter() {
            expr_atoms(&arg, out);
        }
    } else if e.has_ident_expr() {
        out.push(format!("id:{}", e.ident_expr().name().to_str().unwrap_or("?")));
    } else if e.has_const_expr() {
        let c = e.const_expr();
        if c.has_string_value() {
            out.push(format!("str:{}", c.string_value().to_str().unwrap_or("?")));
        } else if c.has_int64_value() {
            out.push(format!("int:{}", c.int64_value()));
        } else if c.has_double_value() {
            out.push(format!("num:{}", c.double_value()));
        } else if c.has_bool_value() {
            out.push(format!("bool:{}", c.bool_value()));
        }
    } else if e.has_list_expr() {
        for el in e.list_expr().elements().iter() {
            expr_atoms(&el, out);
        }
    } else if e.has_struct_expr() {
        out.push("struct".to_owned());
    }
}

/// `(key, atoms)` of every state binding on the node with `id`, in order.
pub fn bindings_of(screen: &UIScreen, id: &str) -> Vec<(String, Vec<String>)> {
    let Some(node) = find_node(screen, id) else { return Vec::new() };
    node.state_bindings()
        .iter()
        .map(|b| {
            let mut atoms = Vec::new();
            expr_atoms(&b.ast(), &mut atoms);
            (aether_style_kv::effective_binding_key(b).to_owned(), atoms)
        })
        .collect()
}

/// Checks every fixture of `group` against its directives and panics with
/// every violation at once. A `@known-gap` fixture must have at least one
/// violation; one that has none is reported as fixed.
pub fn check_group(group: &str) {
    check_group_with(group, |_, _| Vec::new())
}

/// [`check_group`] with `extra` checks the directives cannot express: it is
/// called per fixture and returns further violations (usually by matching on
/// `fixture.label()`). Known-gap fixtures print their violations, so what a
/// gap looks like today is in the test log.
pub fn check_group_with(group: &str, extra: impl Fn(&Fixture, &Compiled) -> Vec<String>) {
    let mut failures = Vec::new();
    for fixture in fixtures(group) {
        let compiled = compile(&fixture);
        let mut violations = violations(&fixture, &compiled);
        violations.extend(extra(&fixture, &compiled));
        match (&fixture.directives.known_gap, violations.is_empty()) {
            (None, true) => {}
            (None, false) => failures.push(format!(
                "{}:\n  {}\n  findings:\n{}",
                fixture.label(),
                violations.join("\n  "),
                indent(&compiled.findings())
            )),
            (Some(gap), false) => {
                println!("known gap {} ({gap}):\n  {}", fixture.label(), violations.join("\n  "));
            }
            (Some(gap), true) => failures.push(format!(
                "{}: every expectation holds now, so this is no longer a known gap ({gap}); remove its @known-gap line",
                fixture.label()
            )),
        }
    }
    assert!(
        failures.is_empty(),
        "{} fixture(s) failed:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

fn indent(text: &str) -> String {
    text.lines().map(|l| format!("    {l}")).collect::<Vec<_>>().join("\n")
}

/// A CEL `Expr` as proto JSON (lowerCamelCase field names, `int64Value` as
/// a number), the shape `core::ast_evaluator::json_to_proto_ast` reads. The
/// conformance and differential corpora carry every binding in it.
pub fn expr_json(e: &ExprView<'_>) -> Value {
    let text = |s: &protobuf::ProtoStr| Value::String(s.to_str().unwrap_or("?").to_owned());
    if e.has_const_expr() {
        let c = e.const_expr();
        let constant = if c.has_string_value() {
            serde_json::json!({ "stringValue": text(c.string_value()) })
        } else if c.has_int64_value() {
            serde_json::json!({ "int64Value": c.int64_value() })
        } else if c.has_double_value() {
            serde_json::json!({ "doubleValue": c.double_value() })
        } else if c.has_bool_value() {
            serde_json::json!({ "boolValue": c.bool_value() })
        } else {
            serde_json::json!({ "nullValue": "NULL_VALUE" })
        };
        return serde_json::json!({ "constExpr": constant });
    }
    if e.has_ident_expr() {
        return serde_json::json!({ "identExpr": { "name": text(e.ident_expr().name()) } });
    }
    if e.has_select_expr() {
        let sel = e.select_expr();
        return serde_json::json!({
            "selectExpr": { "operand": expr_json(&sel.operand()), "field": text(sel.field()) }
        });
    }
    if e.has_call_expr() {
        let call = e.call_expr();
        let mut out = serde_json::Map::new();
        out.insert("function".to_owned(), text(call.function()));
        if call.has_target() {
            out.insert("target".to_owned(), expr_json(&call.target()));
        }
        out.insert(
            "args".to_owned(),
            Value::Array(call.args().iter().map(|a| expr_json(&a)).collect()),
        );
        return serde_json::json!({ "callExpr": Value::Object(out) });
    }
    if e.has_list_expr() {
        let elements: Vec<Value> = e.list_expr().elements().iter().map(|x| expr_json(&x)).collect();
        return serde_json::json!({ "listExpr": { "elements": elements } });
    }
    if e.has_struct_expr() {
        let entries: Vec<Value> = e
            .struct_expr()
            .entries()
            .iter()
            .map(|entry| {
                let mut out = serde_json::Map::new();
                if entry.has_map_key() {
                    out.insert("mapKey".to_owned(), expr_json(&entry.map_key()));
                } else {
                    out.insert("fieldKey".to_owned(), text(entry.field_key()));
                }
                out.insert("value".to_owned(), expr_json(&entry.value()));
                Value::Object(out)
            })
            .collect();
        return serde_json::json!({ "structExpr": { "entries": entries } });
    }
    if e.has_comprehension_expr() {
        let comp = e.comprehension_expr();
        return serde_json::json!({
            "comprehensionExpr": {
                "iterVar": text(comp.iter_var()),
                "iterRange": expr_json(&comp.iter_range()),
                "accuVar": text(comp.accu_var()),
                "accuInit": expr_json(&comp.accu_init()),
                "loopCondition": expr_json(&comp.loop_condition()),
                "loopStep": expr_json(&comp.loop_step()),
                "result": expr_json(&comp.result()),
            }
        });
    }
    serde_json::json!({})
}
