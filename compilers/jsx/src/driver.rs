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

//! The entry points. [`compile`] takes a [`Source`], a resolver, the
//! [`CompileOptions`] and the [`DiagnosticSink`] every finding goes to, and
//! runs the whole compile on its own 64 MiB thread: the pre-parse text guard
//! ([`prescan`]), `oxc_parser`, the post-parse limits ([`limits`]), then
//! [`Lowerer`] for everything from name resolution to the canonical
//! bytes. [`compile_with_timings`] is the same path with a clock read at
//! each phase boundary ([`PhaseTimings`]); [`compile_str`] is the one
//! convenience wrapper. [`CompileError`] is why a compile produced no bytes.
//!
//! Moved verbatim from `lower.rs` (Stage 2.1); the only edits were the
//! `pub(crate)` the module boundary needs. Stage 3 adds the module graph
//! and symbol table to this pipeline.

use crate::limits;
use crate::lower::Lowerer;
use crate::prescan;
use crate::resolver::{FileResolver, MemoryFileResolver};
use aether_web_ssr::{
    AetherDiagnostic, CompilerProfile, DiagnosticCode, DiagnosticSink, LineIndex,
};
use oxc_allocator::Allocator;
use oxc_parser::Parser;
use oxc_span::SourceType;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Computes component and resource dependencies for layout prefetching.
pub fn get_layout_dependencies(screen: &layout_rust_proto::UIScreen) -> Vec<String> {
    let mut deps = Vec::new();
    for (k, _) in screen.component_dependencies().iter() {
        let k_str = k.to_str().unwrap_or("");
        if !k_str.is_empty() && !deps.iter().any(|d| d == k_str) {
            deps.push(k_str.to_string());
        }
    }
    fn collect_node_deps(node: &layout_rust_proto::UINodeView<'_>, deps: &mut Vec<String>) {
        if !node.custom_type().is_empty() {
            let custom = node.custom_type().to_str().unwrap_or("");
            if !custom.is_empty() && !deps.iter().any(|d| d == custom) {
                deps.push(custom.to_string());
            }
        }
        for child in node.children().iter() {
            collect_node_deps(&child, deps);
        }
    }
    if screen.has_root() {
        collect_node_deps(&screen.root(), &mut deps);
    }
    for res in screen.resources().iter() {
        let id = res.id().to_str().unwrap_or("");
        if !id.is_empty() && !deps.iter().any(|d| d == id) {
            deps.push(id.to_string());
        }
    }
    deps
}

/// Whether `action` runs a `Navigate` command, directly or inside a
/// `delayed`, `parallel` or `batch` combinator, a server action's
/// or camera callbacks, a dialog's button lists or either branch of a conditional.
pub(crate) fn action_navigates(action: layout_rust_proto::ActionView<'_>) -> bool {
    fn navigates(cmd: layout_rust_proto::CommandView<'_>) -> bool {
        cmd.r#type() == layout_rust_proto::CommandType::Navigate
            || (cmd.has_delayed_command_params()
                && navigates(cmd.delayed_command_params().command()))
            || cmd.parallel_command_params().commands().iter().any(navigates)
            || cmd.batch_params().commands().iter().any(navigates)
            || cmd.server_action_params().on_success().iter().any(navigates)
            || cmd.server_action_params().on_error().iter().any(navigates)
            || cmd.dialog_params().on_confirm().iter().any(navigates)
            || cmd.dialog_params().on_cancel().iter().any(navigates)
            || cmd.conditional_params().then_commands().iter().any(navigates)
            || cmd.conditional_params().else_commands().iter().any(navigates)
            || cmd.camera_params().on_success().iter().any(navigates)
            || cmd.camera_params().on_error().iter().any(navigates)
            || cmd.set_timer_params().commands().iter().any(navigates)
            || cmd.for_each_params().commands().iter().any(navigates)
            || cmd.let_params().commands().iter().any(navigates)
            || cmd.auth_params().on_success().iter().any(navigates)
            || cmd.auth_params().on_error().iter().any(navigates)
            || cmd.notifications_params().on_success().iter().any(navigates)
            || cmd.notifications_params().on_error().iter().any(navigates)
    }
    action.commands().iter().any(navigates)
}

/// The properties every compiled screen has, whatever produced it, checked
/// on the finished `UIScreen`; one line per node that breaks one, naming
/// the node. Empty for a well-formed screen.
///
/// * A node with `target_context = NEW` carries no `Navigate` command. The clients honour `NEW`
///   only on their typed link path, which a `Navigate` on the same node pre-empts or doubles (issue
///   #27; `AE1075` when an author's handler is the `Navigate`).
pub fn screen_invariant_violations(screen: &layout_rust_proto::UIScreen) -> Vec<String> {
    fn walk(node: &layout_rust_proto::UINodeView<'_>, out: &mut Vec<String>) {
        if node.target_context() == layout_rust_proto::TargetContext::New
            && node.actions().iter().any(action_navigates)
        {
            out.push(format!(
                "node `{}` has target_context NEW and a Navigate command",
                node.id().to_str().unwrap_or("?")
            ));
        }
        for child in node.children().iter() {
            walk(&child, out);
        }
    }
    let mut out = Vec::new();
    if screen.has_root() {
        walk(&screen.root(), &mut out);
    }
    out
}

/// What to compile. Both forms carry a path: it names the file in
/// diagnostics, picks the grammar by extension ([`source_type_for`]) and is
/// what the file's relative imports resolve against -- inside
/// [`CompileOptions::resolve_dir`], or the file's own directory without one.
#[derive(Clone, Copy, Debug)]
pub enum Source<'a> {
    /// `text` is the contents of `path`, which nothing need be able to read.
    Text { text: &'a str, path: &'a Path },
    /// `path`, read through the resolver.
    File { path: &'a Path },
}

impl Source<'_> {
    /// The path the source is compiled as.
    pub fn path(&self) -> &Path {
        match self {
            Source::Text { path, .. } | Source::File { path } => path,
        }
    }
}

/// Whose code the source is. Trusted code is the app's own. Untrusted code
/// compiles the same way -- it ships script when `scripting` is on, and the
/// clients run that script sandboxed (Boa on mobile, a null-origin iframe on
/// the web) rather than in the app's own context -- but runs at most
/// `SECURITY_MAX_ACTION_BATCH_UNTRUSTED` commands per trigger, counted
/// through nested `batch`/`parallel`/`delayed` combinators and server-action
/// callbacks (AE1040).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Trust {
    Trusted,
    #[default]
    Untrusted,
}

/// How to compile. `Default` is untrusted, the `parity` profile, scripting
/// off, no resolve directory and no initial state; a caller that wants more
/// says so.
#[derive(Clone, Copy, Debug, Default)]
pub struct CompileOptions<'a> {
    /// How much of the unsupported surface aborts the compile: `permissive`
    /// on fatal diagnostics only, `parity` on errors, `strict` on warnings.
    pub profile: CompilerProfile,
    /// Whether helper functions expressions reach may be emitted as a script
    /// module, and handlers without a declarative form as script actions.
    /// Off, reaching one is a diagnostic instead. An app-wide setting,
    /// applied whatever the source's [`Trust`].
    pub scripting: bool,
    pub trust: Trust,
    /// The project's source root. Relative imports resolve against the
    /// file's own directory but may not leave this root: one that does is
    /// AE1061 and is never read (lexically -- `..` folded, no symlink
    /// resolution -- so it holds for in-memory resolvers too). Without a
    /// root, the file's own directory is the root. It is also where the
    /// image-metadata manifest that gives `<Image>` its intrinsic size is
    /// looked for.
    pub resolve_dir: Option<&'a Path>,
    /// State seeded before the screen's own `useState` defaults -- the
    /// route's mock data, on the server.
    pub initial_state: Option<&'a serde_json::Value>,
    /// Component libraries whose exported components every file may use as
    /// tags without importing them, as if it had imported each one it uses
    /// (`compiler.component_libraries` in `aether_app_config.json`). Each is a
    /// module specifier from the source root: `./components/ui` (or
    /// `/components/ui`), `@/components/ui`, or a `tsconfig` alias. A
    /// file's own declarations and imports, and a prop or local of the same
    /// name, still win; a name two libraries export is used by neither
    /// unless imported. A library never sees its own exports this way.
    pub component_libraries: &'a [String],
}

/// Why [`compile`] produced no bytes.
#[derive(Debug)]
pub enum CompileError {
    /// The compile stopped on what it reported: the sink holds the findings,
    /// the aborting one included.
    Aborted,
    /// A [`Source::File`] the resolver could not read. Nothing was compiled
    /// and nothing was reported to the sink.
    Io { path: PathBuf, source: std::io::Error },
}

impl CompileError {
    /// The error as a message: the sink's findings when they are the story
    /// ([`Self::Aborted`]), the error itself otherwise.
    pub fn describe(&self, sink: &DiagnosticSink) -> String {
        match self {
            Self::Aborted if sink.is_empty() => "compilation failed".to_owned(),
            Self::Aborted => sink.to_text(),
            other => other.to_string(),
        }
    }
}

impl std::fmt::Display for CompileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Aborted => f.write_str("compilation aborted on the reported diagnostics"),
            Self::Io { path, source } => write!(f, "failed to read {}: {source}", path.display()),
        }
    }
}

impl std::error::Error for CompileError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Aborted => None,
        }
    }
}

/// Wall-clock time spent in each phase of one [`compile`], as
/// [`compile_with_timings`] reports it: for the benchmark's `--phases`
/// breakdown and for attributing a latency change to the phase that caused
/// it. A side channel only -- the timings never influence the bytes, and
/// [`compile`] itself takes none of them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PhaseTimings {
    /// `oxc_parser` over the route file.
    pub parse: Duration,
    /// [`limits::check_program`] over the parsed tree.
    pub limits: Duration,
    /// `oxc_semantic` name resolution, and the compiler's own setup before it.
    pub semantic: Duration,
    /// The statement pass: imports (component files read, parsed and
    /// registered), helpers and constants, stylesheets, metadata, the
    /// per-statement lint.
    pub modules: Duration,
    /// Lowering the screen function -- hooks, the `UINode` tree, bindings,
    /// typed actions -- and the identifier audit that follows it.
    pub lower: Duration,
    /// Script-tier emission: the script module's text, or the lean-mode
    /// diagnostics that stand in for it.
    pub script: Duration,
    /// Between script emission and serialization: initial state, component
    /// dependencies, media queries, the end-of-compile reports.
    pub finish: Duration,
    /// The canonical serialization of the finished screen (`aether_wire`).
    pub serialize: Duration,
    /// What is left of the call once the phases above are subtracted:
    /// starting and joining the compile thread, and reading the entry file
    /// through the resolver for a [`Source::File`].
    pub thread: Duration,
    /// The whole [`compile_with_timings`] call.
    pub total: Duration,
}

impl PhaseTimings {
    /// The time the compile thread accounts for: every phase but `thread`.
    pub fn in_thread(&self) -> Duration {
        self.parse
            + self.limits
            + self.semantic
            + self.modules
            + self.lower
            + self.script
            + self.finish
            + self.serialize
    }

    /// `(name, duration)` for every phase, in pipeline order, `thread` and
    /// `total` last -- the order a table wants them in.
    pub fn entries(&self) -> [(&'static str, Duration); 10] {
        [
            ("parse", self.parse),
            ("limits", self.limits),
            ("semantic", self.semantic),
            ("modules", self.modules),
            ("lower", self.lower),
            ("script", self.script),
            ("finish", self.finish),
            ("serialize", self.serialize),
            ("thread", self.thread),
            ("total", self.total),
        ]
    }
}

/// The phase a [`PhaseClock::mark`] closes; see the fields of [`PhaseTimings`].
#[derive(Clone, Copy, Debug)]
pub(crate) enum Phase {
    Parse,
    Limits,
    Semantic,
    Modules,
    Lower,
    Script,
    Finish,
    Serialize,
}

/// Accumulates [`PhaseTimings`] on the compile thread: `mark(phase)` charges
/// the time since the previous mark (or the start) to `phase`.
pub(crate) struct PhaseClock {
    last: Instant,
    timings: PhaseTimings,
}

impl PhaseClock {
    fn start() -> Self {
        Self { last: Instant::now(), timings: PhaseTimings::default() }
    }

    pub(crate) fn mark(&mut self, phase: Phase) {
        let now = Instant::now();
        let elapsed = now.duration_since(self.last);
        self.last = now;
        let slot = match phase {
            Phase::Parse => &mut self.timings.parse,
            Phase::Limits => &mut self.timings.limits,
            Phase::Semantic => &mut self.timings.semantic,
            Phase::Modules => &mut self.timings.modules,
            Phase::Lower => &mut self.timings.lower,
            Phase::Script => &mut self.timings.script,
            Phase::Finish => &mut self.timings.finish,
            Phase::Serialize => &mut self.timings.serialize,
        };
        *slot += elapsed;
    }
}

/// The output of compiling one screen: the in-memory `UIScreen` message,
/// its canonical wire bytes, the merged initial state, the SSR pre-pass
/// metadata collected during initial proto emission, and the compact
/// source-span side-table (`CompactSpanTable`).
pub struct CompiledScreen {
    pub screen: layout_rust_proto::UIScreen,
    pub bytes: Vec<u8>,
    pub initial_state: serde_json::Value,
    pub prepass: aether_web_ssr::ScreenPrepassMeta,
    pub span_table: crate::span_table::CompactSpanTable,
}

/// Compiles one screen to an in-memory [`CompiledScreen`] (including its
/// `UIScreen` message, canonical wire bytes, initial state, SSR pre-pass
/// metadata, and source-span side-table).
pub fn compile_screen(
    src: Source<'_>,
    resolver: &dyn FileResolver,
    opts: &CompileOptions<'_>,
    sink: &mut DiagnosticSink,
) -> Result<CompiledScreen, CompileError> {
    compile_screen_timed(src, resolver, opts, sink, None, true)
}

/// [`compile_screen`], reporting how long each phase took.
pub fn compile_screen_with_timings(
    src: Source<'_>,
    resolver: &dyn FileResolver,
    opts: &CompileOptions<'_>,
    sink: &mut DiagnosticSink,
) -> (Result<CompiledScreen, CompileError>, PhaseTimings) {
    let start = Instant::now();
    let mut timings = PhaseTimings::default();
    let result = compile_screen_timed(src, resolver, opts, sink, Some(&mut timings), true);
    timings.total = start.elapsed();
    timings.thread = timings.total.saturating_sub(timings.in_thread());
    (result, timings)
}

/// Compiles one screen to serialized `UIScreen` bytes.
///
/// Every finding goes to `sink`, however the compile ends; `Ok` means the
/// bytes are complete under `opts.profile`, which may have tolerated
/// findings that are now in the sink. `resolver` reads the file itself for
/// [`Source::File`] and the relative imports of either form. The compile
/// runs on its own thread ([`COMPILE_THREAD_STACK_SIZE`]).
pub fn compile(
    src: Source<'_>,
    resolver: &dyn FileResolver,
    opts: &CompileOptions<'_>,
    sink: &mut DiagnosticSink,
) -> Result<Vec<u8>, CompileError> {
    compile_screen_timed(src, resolver, opts, sink, None, false).map(|c| c.bytes)
}

/// [`compile`], reporting how long each phase took. Same code path, same
/// bytes, same findings; the only difference is a clock read at each phase
/// boundary. Meant for the benchmark and for profiling, not for callers
/// that want the screen.
pub fn compile_with_timings(
    src: Source<'_>,
    resolver: &dyn FileResolver,
    opts: &CompileOptions<'_>,
    sink: &mut DiagnosticSink,
) -> (Result<Vec<u8>, CompileError>, PhaseTimings) {
    let start = Instant::now();
    let mut timings = PhaseTimings::default();
    let res = compile_screen_timed(src, resolver, opts, sink, Some(&mut timings), false);
    timings.total = start.elapsed();
    timings.thread = timings.total.saturating_sub(timings.in_thread());
    (res.map(|c| c.bytes), timings)
}

/// The body shared by [`compile_screen`] and [`compile_screen_with_timings`].
fn compile_screen_timed(
    src: Source<'_>,
    resolver: &dyn FileResolver,
    opts: &CompileOptions<'_>,
    sink: &mut DiagnosticSink,
    timings: Option<&mut PhaseTimings>,
    keep_module_sources: bool,
) -> Result<CompiledScreen, CompileError> {
    let path = src.path();
    let path_str = path.to_string_lossy();
    let read;
    let text: &str = match src {
        Source::Text { text, .. } => text,
        Source::File { path } => {
            read = resolver
                .read_to_string(path)
                .map_err(|source| CompileError::Io { path: path.to_path_buf(), source })?;
            &read
        }
    };
    let result = match on_compile_thread(|| {
        compile_on_this_thread(
            text,
            path,
            &path_str,
            resolver,
            opts,
            sink,
            timings,
            keep_module_sources,
        )
    }) {
        Ok(result) => result,
        Err(error) => {
            sink.push(compile_thread_diagnostic(&error, &path_str));
            return Err(CompileError::Aborted);
        }
    };
    #[cfg(debug_assertions)]
    if let Ok(compiled) = &result {
        debug_check_screen_invariants(&compiled.screen, sink);
    }
    result
}

/// In debug builds, every screen [`compile`] returns keeps
/// [`screen_invariant_violations`] -- except where the compile said it
/// does not, with the finding for it in the sink (`AE1075`, an author's
/// navigating handler on a `target="_blank"` link).
#[cfg(debug_assertions)]
fn debug_check_screen_invariants(screen: &layout_rust_proto::UIScreen, sink: &DiagnosticSink) {
    let violations = screen_invariant_violations(screen);
    let reported = sink
        .diagnostics()
        .iter()
        .any(|d| d.code == DiagnosticCode::NavigateOnNewContextLink.as_str());
    debug_assert!(
        violations.is_empty() || reported,
        "compiled screen breaks an invariant without a finding: {violations:?}"
    );
}

/// [`compile`] for text the caller already holds, the way the conformance
/// corpus wants it: trusted, `parity`, scripting on, compiled as
/// `in_memory.tsx`. The `Err` is the sink as text. The text has no
/// directory, so nothing is read on its behalf: a `./` import resolves to
/// nothing (an in-memory resolver with no files; AE1062) and a `../` import
/// leaves the empty root (AE1061) -- never to whatever the process's working
/// directory happens to hold.
pub fn compile_str(text: &str) -> Result<Vec<u8>, String> {
    let mut sink = DiagnosticSink::new();
    let opts = CompileOptions {
        profile: CompilerProfile::Parity,
        scripting: true,
        trust: Trust::Trusted,
        ..CompileOptions::default()
    };
    let nothing = MemoryFileResolver::new(HashMap::new());
    compile(Source::Text { text, path: Path::new("in_memory.tsx") }, &nothing, &opts, &mut sink)
        .map_err(|e| e.describe(&sink))
}

/// Compiles the TypeScript module at `entry` and what it imports to one plain
/// script that sets `globalThis.<global>` to the module's default export.
/// Types are erased; nothing else of the page or engine is read or written.
/// Every finding goes to `sink`, and any of them is an `Err`. `global` must be
/// a name [`is_script_global`] accepts.
pub fn compile_script(
    entry: &Path,
    resolve_dir: Option<&Path>,
    global: &str,
    resolver: &dyn FileResolver,
    sink: &mut DiagnosticSink,
) -> Result<String, CompileError> {
    let bundled = on_compile_thread(|| {
        crate::lower::bundle_script(entry, resolve_dir, global, resolver, &mut *sink)
    });
    bundled.unwrap_or_else(|error| {
        sink.push(compile_thread_diagnostic(&error, &entry.to_string_lossy()));
        Err(CompileError::Aborted)
    })
}

/// Whether `name` can be the global [`compile_script`] sets: an ASCII
/// identifier, since it is written into the script as it is.
pub fn is_script_global(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_' || c == '$')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
}

/// Lowers `src` through [`Lowerer`] (including standalone component modules
/// without a default screen export) and returns the extracted i18n key usage
/// (`t(key, { defaultValue })`, `t(\`prefix.${x}\`)`, and framework `aether.*`
/// keys) collected during lowering (M5.8).
pub fn extract_i18n_usage(
    src: Source<'_>,
    resolver: &dyn FileResolver,
    opts: &CompileOptions<'_>,
) -> crate::lower::ExtractedI18nUsage {
    let path = src.path();
    let read;
    let text: &str = match src {
        Source::Text { text, .. } => text,
        Source::File { path } => match resolver.read_to_string(path) {
            Ok(s) => {
                read = s;
                &read
            }
            Err(_) => return crate::lower::ExtractedI18nUsage::default(),
        },
    };
    on_compile_thread(|| {
        let mut sink = DiagnosticSink::new();
        if prescan::check_source(text).is_err() {
            return crate::lower::ExtractedI18nUsage::default();
        }
        let allocator = Allocator::default();
        let parsed = Parser::new(&allocator, text, source_type_for(path)).parse();
        if !parsed.diagnostics.is_empty() || limits::check_program(&parsed.program).is_err() {
            return crate::lower::ExtractedI18nUsage::default();
        }
        let program = allocator.alloc(parsed.program);
        let mut lowerer = Lowerer::new(&allocator, resolver, path, text, opts, &mut sink);
        if lowerer.compile_program(program).is_err() {
            lowerer.extract_fallback_components(program);
        }
        lowerer.take_i18n_usage()
    })
    .unwrap_or_default()
}

/// Stack size of the thread every compile runs on.
///
/// `oxc_parser` is a recursive-descent parser with no recursion limit, so
/// its stack use grows with the nesting depth of the input; the passes after
/// it are bounded by the limits in [`limits`], which are checked before any
/// of them runs. The stacks of callers are neither large nor ours to size --
/// tokio and rayon workers get 2 MiB, the main thread 8 MiB -- so the
/// compile runs on its own thread with room for the parser to reach the
/// limits long before it reaches the guard page. The memory is reserved, not
/// committed: pages are only backed once touched, so an ordinary route costs
/// what it always did.
const COMPILE_THREAD_STACK_SIZE: usize = 64 << 20;

thread_local! {
    /// True when running on a thread with [`COMPILE_THREAD_STACK_SIZE`] of stack.
    /// Reentrant calls (e.g. tests or nested compiles) execute inline on the
    /// current thread.
    static IS_COMPILE_THREAD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A job packet dispatched to a persistent compile worker thread.
struct JobPacket {
    data: *mut (),
    execute: unsafe fn(*mut ()),
}

// Safety: JobPacket carries a raw pointer to a job on the caller's stack frame.
// The caller synchronously blocks waiting on `done_rx` before dropping the job.
unsafe impl Send for JobPacket {}

struct JobImpl<F, T> {
    func: Option<F>,
    result: Option<Result<T, Box<dyn std::any::Any + Send>>>,
}

impl<F: FnOnce() -> T + Send, T: Send> JobImpl<F, T> {
    fn execute(&mut self) {
        if let Some(func) = self.func.take() {
            let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(func));
            self.result = Some(res);
        }
    }
}

unsafe fn run_job<F: FnOnce() -> T + Send, T: Send>(ptr: *mut ()) {
    let job = unsafe { &mut *(ptr as *mut JobImpl<F, T>) };
    job.execute();
}

/// A persistent compile worker thread with [`COMPILE_THREAD_STACK_SIZE`] stack.
struct CompileWorker {
    sender: std::sync::mpsc::SyncSender<JobPacket>,
    done_rx: std::sync::mpsc::Receiver<()>,
}

impl CompileWorker {
    fn spawn() -> std::io::Result<Self> {
        let (tx, rx) = std::sync::mpsc::sync_channel::<JobPacket>(1);
        let (done_tx, done_rx) = std::sync::mpsc::sync_channel::<()>(1);
        std::thread::Builder::new()
            .name("aether-jsx-worker".to_owned())
            .stack_size(COMPILE_THREAD_STACK_SIZE)
            .spawn(move || {
                IS_COMPILE_THREAD.with(|c| c.set(true));
                while let Ok(packet) = rx.recv() {
                    // Safety: the caller is synchronously blocked on `done_rx`
                    // and will not drop or move the job until `done_tx.send(())` completes.
                    unsafe {
                        (packet.execute)(packet.data);
                    }
                    if done_tx.send(()).is_err() {
                        break;
                    }
                }
                IS_COMPILE_THREAD.with(|c| c.set(false));
            })?;
        Ok(Self { sender: tx, done_rx })
    }

    fn run<T: Send, F: FnOnce() -> T + Send>(
        &self,
        f_holder: &mut Option<F>,
    ) -> Result<Result<T, Box<dyn std::any::Any + Send>>, ()> {
        let mut job = JobImpl { func: f_holder.take(), result: None };
        let packet =
            JobPacket { data: (&mut job as *mut JobImpl<F, T>).cast(), execute: run_job::<F, T> };
        if self.sender.send(packet).is_err() {
            *f_holder = job.func;
            return Err(());
        }
        if self.done_rx.recv().is_err() {
            return Err(());
        }
        match job.result.take() {
            Some(res) => Ok(res),
            None => Err(()),
        }
    }
}

/// Global pool of idle persistent compile worker threads.
static COMPILE_WORKER_POOL: std::sync::Mutex<Vec<CompileWorker>> =
    std::sync::Mutex::new(Vec::new());

/// Maximum number of idle persistent worker threads kept warm.
const MAX_PERSISTENT_WORKERS: usize = 4;

/// Runs `f` on a fresh scoped thread when the persistent pool is exhausted or unavailable.
fn spawn_scoped_compile_thread<T: Send>(f: impl FnOnce() -> T + Send) -> std::io::Result<T> {
    std::thread::scope(|scope| {
        let handle = std::thread::Builder::new()
            .name("aether-jsx-compile".to_owned())
            .stack_size(COMPILE_THREAD_STACK_SIZE)
            .spawn_scoped(scope, || {
                IS_COMPILE_THREAD.with(|c| c.set(true));
                let res = f();
                IS_COMPILE_THREAD.with(|c| c.set(false));
                res
            })?;
        match handle.join() {
            Ok(value) => Ok(value),
            Err(payload) => std::panic::resume_unwind(payload),
        }
    })
}

/// Runs `f` on a thread with [`COMPILE_THREAD_STACK_SIZE`] of stack and
/// returns its result, propagating a panic unchanged.
///
/// Uses a persistent worker thread when available (avoiding per-call OS thread
/// spawn overhead, T4.3), executes inline if already on an adequately sized
/// compile thread, and falls back to a fresh scoped thread if the pool is exhausted.
fn on_compile_thread<T: Send>(f: impl FnOnce() -> T + Send) -> std::io::Result<T> {
    // Reentrancy: if already running on a 64 MiB compile thread, execute inline.
    if IS_COMPILE_THREAD.with(|c| c.get()) {
        return Ok(f());
    }

    let mut f_holder = Some(f);

    // Obtain an idle persistent worker, spawning outside the lock on a miss.
    let worker = COMPILE_WORKER_POOL
        .lock()
        .ok()
        .and_then(|mut pool| pool.pop())
        .or_else(|| CompileWorker::spawn().ok());

    if let Some(worker) = worker {
        match worker.run(&mut f_holder) {
            Ok(job_res) => {
                // Return worker to pool for reuse.
                if let Ok(mut pool) = COMPILE_WORKER_POOL.lock() {
                    if pool.len() < MAX_PERSISTENT_WORKERS {
                        pool.push(worker);
                    }
                }
                match job_res {
                    Ok(val) => return Ok(val),
                    Err(payload) => std::panic::resume_unwind(payload),
                }
            }
            Err(()) => {
                // Worker channel failed; fall through to scoped thread fallback with restored
                // f_holder.
            }
        }
    }

    // Fallback: spawn a fresh scoped thread.
    match f_holder {
        Some(f) => spawn_scoped_compile_thread(f),
        None => Err(std::io::Error::new(std::io::ErrorKind::Other, "compile worker disconnected")),
    }
}

/// The diagnostic for a compile whose thread could not be started.
fn compile_thread_diagnostic(error: &std::io::Error, file_path: &str) -> AetherDiagnostic {
    AetherDiagnostic::fatal_code(
        DiagnosticCode::CompilationFailure,
        format!("Could not start the compile thread: {error}"),
        file_path,
    )
}

/// The grammar `path` names -- TypeScript or JavaScript, with or without
/// JSX -- decided by its extension the way the TypeScript compiler decides
/// it: `<T>x` is a type assertion in a `.ts` file and opens an element in
/// a `.tsx` one. Both the file and the string entry points go through here,
/// so a source parses the same whichever way it arrives. A path without a
/// known extension is taken as TSX.
fn source_type_for(path: &Path) -> SourceType {
    SourceType::from_path(path).unwrap_or(SourceType::tsx())
}

/// Pushes one AE1001 per parser error, then returns whether any were pushed.
///
/// When every syntax error of the file is JSX text the parser cannot read
/// (`x < 5`, `a -> b`, TeX braces), the earliest finding carries the edit
/// that keeps those characters as text, and one more AE1001 follows for each
/// later such error the parser never reached ([`crate::fix::plan_parse_fixes`]).
fn push_parse_errors(
    errors: &[oxc_diagnostics::OxcDiagnostic],
    source: &str,
    source_type: SourceType,
    file_path: &str,
    sink: &mut DiagnosticSink,
) -> bool {
    if errors.is_empty() {
        return false;
    }
    let line_index = LineIndex::new(source);
    let fixes = crate::fix::plan_parse_fixes(source, source_type);
    let earliest = errors
        .iter()
        .enumerate()
        .min_by_key(|(_, err)| err.labels.first().map_or(0, |l| l.offset()))
        .map(|(i, _)| i);
    for (i, err) in errors.iter().enumerate() {
        if sink.is_full() {
            break;
        }
        let mut diag = parse_error_diagnostic(err, &line_index, file_path);
        if let (Some(fix), true) = (fixes.first(), Some(i) == earliest) {
            let (suggested, explanation) = crate::fix::parse_fix_wording(fix, source);
            let e = &fix.edit;
            diag = diag
                .with_explanation(explanation)
                .with_suggested_fix(suggested)
                .with_replacement(e.start_offset, e.end_offset, e.replacement_text.clone());
        }
        sink.push(diag);
    }
    for diag in crate::fix::later_parse_fix_diagnostics(&fixes, source, &line_index, file_path) {
        if sink.is_full() {
            break;
        }
        sink.push(diag);
    }
    true
}

/// The AE1001 for one parser error in `file_path`, whose text `line_index` indexes.
pub(crate) fn parse_error_diagnostic(
    err: &oxc_diagnostics::OxcDiagnostic,
    line_index: &LineIndex<'_>,
    file_path: &str,
) -> AetherDiagnostic {
    let (start, length) = match err.labels.first() {
        Some(first_label) => (first_label.offset() as usize, first_label.len() as usize),
        None => (0, 0),
    };
    AetherDiagnostic::fatal_code(DiagnosticCode::JsxSyntaxError, &err.to_string(), file_path)
        .with_span(line_index.resolve_span(start, length))
        .with_explanation("The TypeScript/JSX parser encountered invalid syntax.")
}

/// The AE1056 diagnostic for a program that nests deeper than [`limits`] allow.
pub(crate) fn nesting_limit_diagnostic(
    violation: &limits::LimitViolation,
    source: &str,
    file_path: &str,
) -> AetherDiagnostic {
    let span = LineIndex::new(source).resolve_span(
        violation.span.start as usize,
        violation.span.end.saturating_sub(violation.span.start) as usize,
    );
    AetherDiagnostic::fatal_code(
        DiagnosticCode::NestingLimitExceeded,
        violation.message(),
        file_path,
    )
    .with_span(span)
    .with_explanation(violation.explanation())
}

/// The AE1056 diagnostic for text that [`prescan`] refuses before parsing.
pub(crate) fn source_limit_diagnostic(
    violation: &prescan::SourceLimitViolation,
    source: &str,
    file_path: &str,
) -> AetherDiagnostic {
    let span = LineIndex::new(source).resolve_span(violation.offset, 1);
    AetherDiagnostic::fatal_code(
        DiagnosticCode::NestingLimitExceeded,
        violation.message(),
        file_path,
    )
    .with_span(span)
    .with_explanation(violation.explanation())
}

/// The body of [`compile`], which must only run on the compile thread.
/// `timings`, when given, receives the phase breakdown -- the phases that
/// ran, when the compile stops early.
fn compile_on_this_thread(
    text: &str,
    path: &Path,
    path_str: &str,
    resolver: &dyn FileResolver,
    opts: &CompileOptions<'_>,
    sink: &mut DiagnosticSink,
    timings: Option<&mut PhaseTimings>,
    keep_module_sources: bool,
) -> Result<CompiledScreen, CompileError> {
    let mut clock = timings.as_ref().map(|_| PhaseClock::start());
    let report = |clock: Option<PhaseClock>, timings: Option<&mut PhaseTimings>| {
        if let (Some(clock), Some(out)) = (clock, timings) {
            *out = clock.timings;
        }
    };

    // The parser has no depth limit of its own; the text is measured first.
    if let Err(violation) = prescan::check_source(text) {
        sink.push(source_limit_diagnostic(&violation, text, path_str));
        if let Some(clock) = &mut clock {
            clock.mark(Phase::Parse);
        }
        report(clock, timings);
        return Err(CompileError::Aborted);
    }
    let allocator = Allocator::default();
    let source_type = source_type_for(path);
    let parsed = Parser::new(&allocator, text, source_type).parse();
    if let Some(clock) = &mut clock {
        clock.mark(Phase::Parse);
    }
    if push_parse_errors(&parsed.diagnostics, text, source_type, path_str, sink) {
        report(clock, timings);
        return Err(CompileError::Aborted);
    }
    let bounded = limits::check_program(&parsed.program);
    if let Some(clock) = &mut clock {
        clock.mark(Phase::Limits);
    }
    if let Err(violation) = bounded {
        sink.push(nesting_limit_diagnostic(&violation, text, path_str));
        report(clock, timings);
        return Err(CompileError::Aborted);
    }
    for diag in crate::fix::math_markup_diagnostics(&parsed.program, text, source_type, path_str) {
        sink.push(diag);
    }

    let program = allocator.alloc(parsed.program);
    // Scoped so the lowerer's borrow of `sink` ends before the sink is read.
    let (compiled, clock) = {
        let mut lowerer = Lowerer::new(&allocator, resolver, path, text, opts, sink);
        lowerer.keep_module_sources = keep_module_sources;
        lowerer.phase_clock = clock.take();
        let compiled = lowerer.compile_program_screen(program);
        (compiled, lowerer.phase_clock.take())
    };
    report(clock, timings);
    match compiled {
        Ok(screen) if !sink.should_abort(opts.profile) => Ok(screen),
        Ok(_) => Err(CompileError::Aborted),
        Err(error) => {
            // Every abort reports what stopped it before unwinding; an empty
            // sink here is a compiler bug, and is reported as one rather than
            // failing without a word.
            if !sink.has_fatal() && sink.error_count() == 0 {
                sink.push(AetherDiagnostic::error_code(
                    DiagnosticCode::CompilationFailure,
                    "The compiler stopped without reporting why. This is a compiler bug; please file it with the source that triggered it.",
                    path_str,
                ));
            }
            Err(error)
        }
    }
}
