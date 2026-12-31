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

//! Pure safe Rust ECMAScript runtime using Boa (`boa_engine`).
//! Supersedes the previous wasm-based script engines with memory-safe,
//! sandbox-isolated JS evaluation.
//!
//! # Threading model
//!
//! All Boa work runs on one dedicated, Rust-owned script thread
//! (`ScriptWorker`). Every public entry point posts a job over an mpsc
//! channel and blocks for the reply. Callers are already off the UI thread,
//! so the block is cheap, and it buys three things:
//!
//!  * One `Context` for the whole process instead of one per calling thread, so the engine's
//!    footprint is bounded and `reset_context` really frees it.
//!  * Plugin callbacks resolve against the realm that registered them rather than against whichever
//!    thread happened to call `resolve_plugin_callback`.
//!  * A watchdog. Boa 0.21 has no opcode-level interrupt, so a runaway script cannot be stopped;
//!    what can be bounded is how long the *caller* waits. A job that overruns the ceiling by
//!    `SECURITY_SCRIPT_WATCHDOG_MULTIPLIER` poisons its namespace: the caller gets an error, and
//!    every later script for that namespace is refused up front.
//!
//! # Realms
//!
//! Trusted namespaces share one realm, because the compiled screen module
//! (`run_state_derivation`, namespace `system`) publishes helpers that the
//! handlers it compiled alongside (`evaluate_script`, namespace `route`) call.
//! Every untrusted namespace gets its own realm, created with fresh intrinsics
//! via `Context::create_realm`, so an untrusted script cannot see -- let alone
//! rewrite -- the globals of a trusted one or of another untrusted namespace.
//! The host bindings (`Aether`, `console`, `_aether_*`) are frozen after the
//! bootstrap in every realm.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use crate::layout_proto::{PluginCall, PluginResult};
use crate::{LayoutCache, StateStore};

#[cfg(feature = "boa_scripting")]
use std::cell::RefCell;

#[cfg(feature = "boa_scripting")]
use crate::constants::*;
#[cfg(feature = "boa_scripting")]
use crate::{LockRecover, RwLockRecover};

#[cfg(feature = "boa_scripting")]
use boa_engine::context::HostHooks;
#[cfg(feature = "boa_scripting")]
use boa_engine::gc::{empty_trace, Finalize, Trace};
#[cfg(feature = "boa_scripting")]
use boa_engine::native_function::NativeFunction;
#[cfg(feature = "boa_scripting")]
use boa_engine::object::builtins::{JsArray, JsProxy};
#[cfg(feature = "boa_scripting")]
use boa_engine::object::{JsData, ObjectInitializer};
#[cfg(feature = "boa_scripting")]
use boa_engine::property::{Attribute, PropertyDescriptor, PropertyKey};
#[cfg(feature = "boa_scripting")]
use boa_engine::realm::Realm;
#[cfg(feature = "boa_scripting")]
use boa_engine::{
    Context, JsNativeError, JsObject, JsResult, JsString, JsSymbol, JsValue, Script, Source,
};

/// Storage namespaces the engine itself writes. A script may never address
/// them, whatever its trust level: they hold layouts, routes and bundles
/// that the parser trusts as authored by the server.
pub const RESERVED_STORAGE_NAMESPACES: &[&str] = &[
    "layouts",
    "assets",
    "js_bundles_content",
    "js_bundles_hash",
    "js_bundles_fnv",
    "routes",
    "native_assets",
    "registry",
    "page_cache",
];

/// Whether `namespace` is one the engine reserves for its own persistence.
pub fn is_reserved_storage_namespace(namespace: &str) -> bool {
    RESERVED_STORAGE_NAMESPACES.iter().any(|r| *r == namespace)
}

#[cfg(feature = "boa_scripting")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InvocationMode {
    EventOrModule,
    CanvasDraw,
}

/// Per-invocation execution state.
///
/// Rebuilt by the worker for every job, which is what makes the resource
/// counters below safe: they never live on the long-lived `Context`, so they
/// cannot accumulate across invocations and eventually reject every script.
#[cfg(feature = "boa_scripting")]
struct ActiveState {
    state_store: Arc<StateStore>,
    layout_cache: Option<Arc<LayoutCache>>,
    /// The namespace this invocation is bound to. Storage calls use this and
    /// ignore whatever namespace the script hands them (see
    /// `resolve_storage_namespace`).
    namespace: String,
    is_trusted: bool,
    allowed_rpc: Vec<String>,
    plugin_calls: Vec<PluginCall>,
    /// Wall-clock cutoff for this invocation. Checked at every JS→Rust
    /// boundary crossing by `check_script_budget`.
    deadline: std::time::Instant,
    /// Ceiling in milliseconds that produced `deadline`, for diagnostics.
    ceiling_ms: u64,
    /// Cumulative cost of native work done on this invocation's behalf,
    /// against `SECURITY_SCRIPT_MAX_NATIVE_WORK_UNITS` (or
    /// `SECURITY_CANVAS_MAX_NATIVE_WORK_UNITS` in `CanvasDraw` mode).
    native_work_units: u64,
    /// Whether this invocation read or wrote any state, entity, or storage key.
    touched_state: bool,
    /// Execution mode (`EventOrModule` vs `CanvasDraw`).
    mode: InvocationMode,
    /// Set once the invocation runs past its deadline or native work budget.
    /// Sticky: every later host call throws it again, and the invocation
    /// fails with it even if the script caught every throw. See
    /// `check_script_budget` for why the throw itself is catchable.
    budget_exceeded: Option<String>,
    /// A pipelined canvas tick's script-thread CPU budget, with the thread's
    /// CPU clock and the wall clock when it started; `deadline` is then the
    /// wall-clock backstop. `None`: `deadline` alone applies.
    cpu_budget: Option<CpuBudget>,
}

/// See `ActiveState::cpu_budget`.
#[cfg(feature = "boa_scripting")]
#[derive(Clone, Copy)]
struct CpuBudget {
    budget: std::time::Duration,
    started: std::time::Instant,
    cpu_started_ns: u64,
}

/// The calling thread's CPU time in nanoseconds, where the OS reports it.
#[cfg(all(
    feature = "boa_scripting",
    any(target_os = "android", target_os = "linux", target_vendor = "apple")
))]
fn thread_cpu_time_ns() -> Option<u64> {
    #[repr(C)]
    struct Timespec {
        tv_sec: std::ffi::c_long,
        tv_nsec: std::ffi::c_long,
    }
    extern "C" {
        fn clock_gettime(clock_id: std::ffi::c_int, tp: *mut Timespec) -> std::ffi::c_int;
    }
    // `CLOCK_THREAD_CPUTIME_ID` (`<time.h>`).
    #[cfg(target_vendor = "apple")]
    const CLOCK_THREAD_CPUTIME_ID: std::ffi::c_int = 16;
    #[cfg(not(target_vendor = "apple"))]
    const CLOCK_THREAD_CPUTIME_ID: std::ffi::c_int = 3;
    let mut ts = Timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: `ts` is a valid, writable timespec for the duration of the call.
    if unsafe { clock_gettime(CLOCK_THREAD_CPUTIME_ID, &mut ts) } != 0 {
        return None;
    }
    Some((ts.tv_sec as u64).saturating_mul(1_000_000_000).saturating_add(ts.tv_nsec as u64))
}

#[cfg(all(
    feature = "boa_scripting",
    not(any(target_os = "android", target_os = "linux", target_vendor = "apple"))
))]
fn thread_cpu_time_ns() -> Option<u64> {
    None
}

/// Whether a pipelined tick has used up its CPU budget. The thread CPU clock
/// is a syscall, so it is only read once the wall clock says the budget
/// *could* be spent: CPU time never runs ahead of wall time.
#[cfg(feature = "boa_scripting")]
fn cpu_budget_spent(b: &CpuBudget, now: std::time::Instant) -> bool {
    if now.saturating_duration_since(b.started) < b.budget {
        return false;
    }
    match thread_cpu_time_ns() {
        Some(cpu) => cpu.saturating_sub(b.cpu_started_ns) >= b.budget.as_nanos() as u64,
        // No CPU clock: fall back to wall time.
        None => true,
    }
}

#[cfg(feature = "boa_scripting")]
thread_local! {
    /// The invocation the worker is currently running. Only ever populated on
    /// the script thread, which is the only thread that runs native callbacks.
    static CURRENT_STATE: RefCell<Option<ActiveState>> = const { RefCell::new(None) };
    /// Plugin calls handed back to callers of the string-returning `execute*`
    /// entry points, drained by `flush_plugin_queue`. Per calling thread, so
    /// two callers cannot see each other's calls; appended to, never cleared,
    /// so a call queued by a callback is not lost to the next `execute`.
    static PENDING_PLUGIN_CALLS: RefCell<Vec<PluginCall>> = const { RefCell::new(Vec::new()) };
    /// Reusable per-worker `Canvas2DEncoder` populated by `ctx.*` host calls
    /// during `InvocationMode::CanvasDraw`.
    static CANVAS_ENCODER: RefCell<crate::canvas2d::Canvas2DEncoder> =
        RefCell::new(crate::canvas2d::Canvas2DEncoder::new());
}

/// Host policy hooks for the embedded engine.
#[cfg(feature = "boa_scripting")]
#[derive(Debug, Clone, Copy)]
struct AetherHostHooks;

#[cfg(feature = "boa_scripting")]
impl HostHooks for AetherHostHooks {
    /// Caps a single `ArrayBuffer`/`TypedArray` allocation.
    ///
    /// Boa calls this before every buffer allocation; its default is 1.5 GiB,
    /// which is a browser number, not a phone number. Note the scope: this
    /// bounds buffers only. Strings, objects, and arrays are not covered --
    /// Boa 0.21 has no total-heap accounting to hook into.
    fn max_buffer_size(&self, _context: &mut Context) -> u64 {
        // No script running, or a native callback holding the state: the
        // tighter cap.
        let trusted = CURRENT_STATE.with(|cell| {
            cell.try_borrow().ok().and_then(|state| {
                state.as_ref().map(|s| has_trusted_limits(&s.namespace, s.is_trusted))
            })
        });
        if trusted.unwrap_or(false) {
            SECURITY_SCRIPT_MAX_BUFFER_BYTES as u64
        } else {
            SECURITY_SCRIPT_MAX_BUFFER_BYTES_UNTRUSTED as u64
        }
    }
}

/// Enforces the per-invocation deadline and native work budget.
///
/// Call this at the top of every native callback, charging `cost` for the work
/// about to be done (1 for the cheap host callbacks; size-proportional for
/// kernels that do real work).
///
/// This is a *boundary-checked* budget, not preemption. Boa 0.21 offers no
/// opcode-level interrupt: `RuntimeLimits` is purely count-based and `HostHooks`
/// has no interrupt method. So a script that spins in pure JS without ever
/// calling into the host is still bounded only by
/// `SECURITY_SCRIPT_MAX_LOOP_ITERATIONS`. What this does guarantee is that a
/// script cannot keep *the host* working past the ceiling.
///
/// Returns `Ok(())` when no state is active, so callbacks invoked outside
/// a worker job behave as before rather than hard-failing.
/// The script execution ceiling (`EventOrModule`). Unoptimized builds on
/// shared test machines (including iOS simulator and Android test runners that
/// link `aether_core` as a library, where `cfg!(test)` is false but
/// `cfg!(debug_assertions)` is true) can experience >50ms wall-clock
/// preemption mid-invocation, so non-release builds run with a wider budget.
#[cfg(feature = "boa_scripting")]
const fn script_ceiling_ms() -> u64 {
    if cfg!(any(test, debug_assertions)) {
        500
    } else {
        SECURITY_SCRIPT_EXECUTION_CEILING_MS
    }
}

/// The one-time module-load ceiling for screen `script_module`s and shared JS
/// bundles. Unoptimized test/debug builds parse JS several times slower than
/// release builds, so they get a proportionally wider ceiling.
#[cfg(feature = "boa_scripting")]
pub(crate) const fn script_module_load_ceiling_ms(is_trusted: bool) -> u64 {
    if cfg!(any(test, debug_assertions)) {
        if is_trusted {
            10_000
        } else {
            2_500
        }
    } else if is_trusted {
        SECURITY_SCRIPT_MODULE_LOAD_CEILING_MS
    } else {
        SECURITY_SCRIPT_MODULE_LOAD_CEILING_UNTRUSTED_MS
    }
}

/// The canvas draw ceiling. Unoptimized test builds on shared machines
/// cannot hold 4ms reliably, so tests run with a wider budget; nothing in the
/// suite depends on the ceiling itself tripping.
#[cfg(feature = "boa_scripting")]
const fn canvas_ceiling_ms() -> u64 {
    if cfg!(any(test, debug_assertions)) {
        250
    } else {
        SECURITY_CANVAS_EXECUTION_CEILING_MS
    }
}

/// A pipelined canvas tick's (CPU budget, wall-clock backstop). Tests keep
/// the same wide budget as `canvas_ceiling_ms`, with the backstop above it.
#[cfg(feature = "boa_scripting")]
const fn pipelined_canvas_budget() -> (std::time::Duration, std::time::Duration) {
    if cfg!(any(test, debug_assertions)) {
        (std::time::Duration::from_millis(250), std::time::Duration::from_millis(1_000))
    } else {
        (
            std::time::Duration::from_millis(SECURITY_CANVAS_PIPELINED_CPU_BUDGET_MS),
            std::time::Duration::from_millis(SECURITY_CANVAS_PIPELINED_WALL_CEILING_MS),
        )
    }
}

#[cfg(feature = "boa_scripting")]
fn check_script_budget(fn_name: &str, cost: u64) -> JsResult<()> {
    CURRENT_STATE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let Some(state) = guard.as_mut() else {
            return Ok(());
        };

        let (ceiling_ms, max_units) = match state.mode {
            InvocationMode::EventOrModule => {
                (state.ceiling_ms, SECURITY_SCRIPT_MAX_NATIVE_WORK_UNITS)
            }
            InvocationMode::CanvasDraw => {
                (canvas_ceiling_ms(), SECURITY_CANVAS_MAX_NATIVE_WORK_UNITS)
            }
        };

        if let Some(message) = &state.budget_exceeded {
            return Err(JsNativeError::error().with_message(message.clone()).into());
        }
        // saturating_add so a pathological cost can never wrap the counter back
        // under the ceiling.
        let next = state.native_work_units.saturating_add(cost);
        let now = std::time::Instant::now();
        let exceeded = if let Some(cpu) = state.cpu_budget.as_ref() {
            if now >= state.deadline {
                format!(
                    "{}: script exceeded the {}ms wall-clock execution ceiling",
                    fn_name,
                    pipelined_canvas_budget().1.as_millis()
                )
            } else if cpu_budget_spent(cpu, now) {
                format!(
                    "{}: script exceeded the {}ms execution ceiling (script-thread CPU time)",
                    fn_name,
                    cpu.budget.as_millis()
                )
            } else if next > max_units {
                format!(
                    "{}: script exceeded the native work budget of {} units",
                    fn_name, max_units
                )
            } else {
                state.native_work_units = next;
                return Ok(());
            }
        } else if now >= state.deadline {
            format!("{}: script exceeded the {}ms execution ceiling", fn_name, ceiling_ms)
        } else if next > max_units {
            format!("{}: script exceeded the native work budget of {} units", fn_name, max_units)
        } else {
            state.native_work_units = next;
            return Ok(());
        };
        // A catchable error, not `JsNativeError::runtime_limit()`: Boa 0.21
        // leaks stack slots whenever an error unwinds out to the host, and
        // the leak adds up across invocations. A catchable one can be caught
        // short of the host -- the canvas invoker does exactly that -- and an
        // uncatchable one can't (see `BOA_UNCATCHABLE_ABORT_RECYCLE`).
        // Catching it buys a script nothing: the flag is sticky, so every
        // later host call throws again and the invocation fails regardless.
        state.budget_exceeded = Some(exceeded.clone());
        Err(JsNativeError::error().with_message(exceeded).into())
    })
}

/// Rejects state/storage/plugin mutations during `InvocationMode::CanvasDraw`.
#[cfg(feature = "boa_scripting")]
fn ensure_mutable_invocation_mode(fn_name: &str) -> JsResult<()> {
    let is_canvas = CURRENT_STATE.with(|cell| {
        cell.borrow().as_ref().map_or(false, |s| s.mode == InvocationMode::CanvasDraw)
    });
    if is_canvas {
        return Err(JsNativeError::typ()
            .with_message(format!(
                "{}: state, storage, and plugin mutations are forbidden inside a Canvas draw function",
                fn_name
            ))
            .into());
    }
    Ok(())
}

/// The cost of a keyed write: at least one unit, plus one per byte moved.
#[cfg(feature = "boa_scripting")]
fn byte_cost(key: &str, value: &str) -> u64 {
    (key.len() as u64).saturating_add(value.len() as u64).max(1)
}

/// Rejects a value larger than `SECURITY_SCRIPT_MAX_VALUE_BYTES`.
#[cfg(feature = "boa_scripting")]
fn check_value_size(fn_name: &str, value: &str) -> JsResult<()> {
    if value.len() > SECURITY_SCRIPT_MAX_VALUE_BYTES {
        return Err(JsNativeError::range()
            .with_message(format!(
                "{}: value of {} bytes exceeds the {} byte limit",
                fn_name,
                value.len(),
                SECURITY_SCRIPT_MAX_VALUE_BYTES
            ))
            .into());
    }
    Ok(())
}

#[cfg(feature = "boa_scripting")]
fn arg_string(args: &[JsValue], idx: usize, context: &mut Context) -> JsResult<Option<String>> {
    match args.get(idx) {
        Some(v) => Ok(Some(v.to_string(context)?.to_std_string_escaped())),
        None => Ok(None),
    }
}

/// The state key an untrusted read is allowed to see, or `None` if denied.
///
/// Matches [`crate::gated_state_key_str`] / [`StateStore::expression_read_key`]:
/// `sys.*`, `_aether*`, `__aether*`, `mcp_apps*`, bare `storage`/`session` are hidden; `session.*`
/// is hidden outside MCP App guest embeds (redirected to `sandbox.session.*` inside them);
/// `storage.*` redirects once to `sandbox.storage.*`; all other route-local keys remain readable
/// under their own key.
#[cfg(feature = "boa_scripting")]
fn visible_state_key(key: &str, is_trusted: bool, is_mcp_guest: bool) -> Option<String> {
    if is_trusted {
        return Some(key.to_string());
    }
    if key.is_empty()
        || key == "sys"
        || key.starts_with("sys.")
        || key.starts_with("_aether")
        || key.starts_with("__aether")
        || key == "mcp_apps"
        || key.starts_with(crate::mcp_apps::MCP_APPS_STATE_PREFIX)
        || key == "storage"
        || key == "session"
    {
        return None;
    }
    if key.starts_with("session.") {
        return is_mcp_guest
            .then(|| format!("{}{}", aether_common::constants::SECURITY_SANDBOX_PREFIX, key));
    }
    if key.starts_with("storage.") {
        return Some(format!("{}{}", aether_common::constants::SECURITY_SANDBOX_PREFIX, key));
    }
    Some(key.to_string())
}

/// The state key an untrusted write lands under, matching [`crate::gated_state_key_str`].
#[cfg(feature = "boa_scripting")]
fn confine_state_key(key: String, is_trusted: bool) -> String {
    if is_trusted || key.starts_with(aether_common::constants::SECURITY_SANDBOX_PREFIX) {
        key
    } else if key.starts_with("storage.") || key.starts_with("session.") {
        format!("{}{}", aether_common::constants::SECURITY_SANDBOX_PREFIX, key)
    } else {
        key
    }
}

/// The storage namespace an invocation is bound to.
///
/// Storage persistence always uses the invocation's own host-bound namespace,
/// and refuses reserved engine namespaces (`layouts`, `routes`, etc.).
#[cfg(feature = "boa_scripting")]
fn resolve_storage_namespace(state: &ActiveState) -> Option<String> {
    if state.namespace.is_empty() || is_reserved_storage_namespace(&state.namespace) {
        None
    } else {
        Some(state.namespace.clone())
    }
}

/// Whether this invocation's `storage.*` reads and writes go to the invocation's own namespace
/// (`resolve_storage_namespace`) rather than the store's bound one.
///
/// A store bound with `StateStore::bind_persistent_storage` persists its trusted `storage.*`
/// keys itself, so a trusted script must neither write a second copy elsewhere nor read one back:
/// a stale copy there would resurrect a key deleted through the store. Untrusted routes never
/// persist to SQLite (`STATE_SEMANTICS.md` §5): their `storage.*` writes are ephemeral under
/// `sandbox.storage.*` and cleared on route leave.
#[cfg(feature = "boa_scripting")]
fn uses_invocation_storage(state: &ActiveState) -> bool {
    state.is_trusted && state.state_store.persistent_storage().is_none()
}

/// Builds the script engine context.
///
/// Returns `Result` rather than panicking: engine construction failing is an
/// ordinary error that belongs in the job's error channel, not something to
/// route through the unwind path.
#[cfg(feature = "boa_scripting")]
fn create_boa_context() -> Result<Context, String> {
    let mut context = Context::builder()
        .host_hooks(std::rc::Rc::new(AetherHostHooks))
        .build()
        .map_err(|e| format!("Failed to initialize the script engine: {}", e))?;

    // SRE guardrails & security limits.
    //
    // These are the only *engine-level* limits available. The wall-clock
    // ceiling and the native work budget are enforced separately, at the
    // JS→Rust boundary, by `check_script_budget`; Boa 0.21 has no opcode
    // interrupt to hang a preemptive deadline on.
    ScriptLimits::UNTRUSTED.apply(&mut context);

    Ok(context)
}

/// Whether a script gets the app's own limits. An MCP app never does, even
/// one the host trusts: its code comes from another server.
#[cfg(feature = "boa_scripting")]
fn has_trusted_limits(namespace: &str, is_trusted: bool) -> bool {
    is_trusted && !namespace.starts_with("mcp_app:")
}

/// The engine limits a script runs under.
#[cfg(feature = "boa_scripting")]
#[derive(Clone, Copy)]
pub(crate) struct ScriptLimits {
    loop_iterations: u64,
    recursion: usize,
    stack_slots: usize,
}

#[cfg(feature = "boa_scripting")]
impl ScriptLimits {
    const UNTRUSTED: Self = Self {
        loop_iterations: SECURITY_SCRIPT_MAX_LOOP_ITERATIONS,
        recursion: SECURITY_SCRIPT_MAX_RECURSION_DEPTH,
        stack_slots: SECURITY_SCRIPT_MAX_STACK_SLOTS,
    };
    const TRUSTED: Self =
        Self { loop_iterations: SECURITY_SCRIPT_MAX_LOOP_ITERATIONS_TRUSTED, ..Self::UNTRUSTED };
    pub(crate) const CANVAS: Self = Self {
        loop_iterations: SECURITY_CANVAS_MAX_LOOP_ITERATIONS,
        recursion: SECURITY_CANVAS_MAX_RECURSION_DEPTH,
        stack_slots: SECURITY_CANVAS_MAX_STACK_SLOTS,
    };

    pub(crate) fn for_script(namespace: &str, is_trusted: bool) -> Self {
        if has_trusted_limits(namespace, is_trusted) {
            Self::TRUSTED
        } else {
            Self::UNTRUSTED
        }
    }

    fn apply(self, context: &mut Context) {
        let limits = context.runtime_limits_mut();
        limits.set_recursion_limit(self.recursion);
        limits.set_loop_iteration_limit(self.loop_iterations);
        limits.set_stack_size_limit(self.stack_slots);
    }

    /// Runs `body` under these limits, then puts the untrusted ones back.
    /// The context is shared by every realm, so nothing else may inherit
    /// them. A panic skips the reset, but the worker then drops the context.
    pub(crate) fn run<T>(self, context: &mut Context, body: impl FnOnce(&mut Context) -> T) -> T {
        self.apply(context);
        let result = body(context);
        Self::UNTRUSTED.apply(context);
        result
    }
}

/// Installs the host bindings and the bootstrap into the context's *current*
/// realm, then freezes them.
#[cfg(feature = "boa_scripting")]
fn install_host_bindings(context: &mut Context) -> Result<(), String> {
    let natives: [(&str, usize, fn(&JsValue, &[JsValue], &mut Context) -> JsResult<JsValue>); 22] = [
        ("__aether_read_value__", 1, native_read_value),
        ("__aether_write_value__", 2, native_write_value),
        ("__aether_get_entity__", 2, native_get_entity),
        ("__aether_parse_json_view__", 1, native_parse_json_view),
        ("__aether_enqueue_plugin__", 4, native_enqueue_plugin),
        ("__aether_mcp_app_call__", 3, native_mcp_app_call),
        ("__aether_console_log__", 2, native_console_log),
        ("__aether_router_loc_context__", 0, native_router_loc_context),
        ("__aether_take_host_event__", 1, native_take_host_event),
        ("__aether_canonical_json__", 1, native_canonical_json),
        ("__aether_format_number__", 2, native_format_number),
        ("__aether_parse_number__", 2, native_parse_number),
        ("__aether_format_date_time__", 2, native_format_date_time),
        ("__aether_format_relative_time__", 3, native_format_relative_time),
        ("__aether_format_list__", 2, native_format_list),
        ("__aether_format_message__", 2, native_format_message),
        ("__aether_message_exists__", 1, native_message_exists),
        ("__aether_to_fixed__", 2, native_to_fixed),
        ("__aether_locale_direction__", 1, native_locale_direction),
        ("__aether_canonical_locale__", 1, native_canonical_locale),
        ("__aether_canvas_op__", 7, native_canvas_op),
        ("__aether_canvas_measure_text__", 1, native_canvas_measure_text),
    ];
    for (name, arity, body) in natives {
        context
            .register_global_builtin_callable(
                JsString::from(name),
                arity,
                NativeFunction::from_fn_ptr(body),
            )
            .map_err(|e| format!("Failed to register {}: {}", name, e))?;
    }

    context
        .eval(Source::from_bytes(BOOTSTRAP_JS.as_bytes()))
        .map_err(|e| format!("Script bootstrap failed: {}", e))?;
    context
        .eval(Source::from_bytes(FREEZE_JS.as_bytes()))
        .map_err(|e| format!("Script bootstrap freeze failed: {}", e))?;
    Ok(())
}

// The canvas bootstrap hardcodes `MAX_SAVE_DEPTH = 64` for its property
// mirror stack; it must match the encoder's cap.
#[cfg(feature = "boa_scripting")]
const _: () = assert!(SECURITY_CANVAS_MAX_SAVE_DEPTH == 64);

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

pub struct BoaRuntime;

static SCRIPTING_ENABLED: AtomicBool = AtomicBool::new(true);
static BOA_VM_RESIDENT: AtomicBool = AtomicBool::new(false);
static BOA_INVOCATIONS_TOTAL: AtomicU64 = AtomicU64::new(0);
/// See `TrackedContext`.
static BOA_CONTEXTS_LIVE: AtomicU64 = AtomicU64::new(0);
static BOA_CONTEXTS_CREATED: AtomicU64 = AtomicU64::new(0);

/// Goes up whenever a realm may have been lost, with whatever a script defined
/// in it: a new engine, or a sweep that kept only some realms.
static REALM_GENERATION: AtomicU64 = AtomicU64::new(0);

impl BoaRuntime {
    pub fn set_scripting_enabled(enabled: bool) {
        SCRIPTING_ENABLED.store(enabled, Ordering::Relaxed);
        if !enabled {
            Self::shutdown_vm_thread();
        }
    }

    pub fn is_scripting_enabled() -> bool {
        SCRIPTING_ENABLED.load(Ordering::Relaxed)
    }

    pub fn is_vm_resident() -> bool {
        BOA_VM_RESIDENT.load(Ordering::Relaxed)
    }

    pub fn invocations_total() -> u64 {
        BOA_INVOCATIONS_TOTAL.load(Ordering::Relaxed)
    }

    /// Number of script `Context`s alive right now (0 or 1 by construction).
    pub fn contexts_live() -> u64 {
        BOA_CONTEXTS_LIVE.load(Ordering::SeqCst)
    }

    /// See `REALM_GENERATION`.
    pub(crate) fn realm_generation() -> u64 {
        REALM_GENERATION.load(Ordering::SeqCst)
    }

    /// Number of script `Context`s ever built in this process.
    pub fn contexts_created() -> u64 {
        BOA_CONTEXTS_CREATED.load(Ordering::SeqCst)
    }

    /// Increments or decrements the active animating canvas counter.
    /// While `animating_canvas_count() > 0`, periodic `BOA_GC_SWEEP_INTERVAL`
    /// engine resets are deferred so 120Hz animations never drop their realm
    /// or `Float64Array` scratch buffers mid-flight.
    pub fn set_canvas_animating(active: bool) {
        if active {
            ACTIVE_ANIMATING_CANVASES.fetch_add(1, Ordering::Relaxed);
        } else {
            let _ =
                ACTIVE_ANIMATING_CANVASES.try_update(Ordering::Relaxed, Ordering::Relaxed, |cur| {
                    Some(cur.saturating_sub(1))
                });
        }
    }

    pub fn animating_canvas_count() -> usize {
        ACTIVE_ANIMATING_CANVASES.load(Ordering::Relaxed)
    }

    /// Sets how hard the OS is asked to favor the script thread: one of
    /// `SCRIPT_THREAD_BOOST_NONE`, `_PRIORITY` or `_HINT`. Applied before the
    /// worker's next job.
    pub fn set_script_thread_boost(level: u8) {
        let level = level.min(SCRIPT_THREAD_BOOST_HINT);
        let previous = SCRIPT_THREAD_BOOST.swap(level, Ordering::Relaxed);
        // Draw times measured under the old boost don't predict the new one.
        #[cfg(feature = "boa_scripting")]
        if previous != level {
            *CANVAS_RATES.lock_recover() = None;
        }
        #[cfg(not(feature = "boa_scripting"))]
        let _ = previous;
    }

    pub fn script_thread_boost() -> u8 {
        SCRIPT_THREAD_BOOST.load(Ordering::Relaxed)
    }

    /// Drains the script-thread durations (µs) of recent canvas ticks, oldest
    /// first. For benchmarks: with pipelining the UI thread no longer sees them.
    pub fn take_canvas_draw_durations_us() -> Vec<u32> {
        #[cfg(feature = "boa_scripting")]
        {
            CANVAS_DRAW_DURATIONS_US
                .lock_recover()
                .take()
                .map(|ring| ring.into_iter().collect())
                .unwrap_or_default()
        }
        #[cfg(not(feature = "boa_scripting"))]
        {
            Vec::new()
        }
    }

    #[allow(clippy::too_many_arguments)]
    #[cfg(feature = "boa_scripting")]
    pub fn execute_canvas_draw(
        canvas_id: &str,
        draw_fn: &str,
        state_store: Arc<StateStore>,
        layout_cache: Option<Arc<LayoutCache>>,
        namespace: String,
        is_trusted: bool,
        t: f64,
        dt: f64,
        width: f64,
        height: f64,
        dpr: f64,
        pointer_x: f64,
        pointer_y: f64,
        pointer_down: bool,
        pointer_vx: f64,
        pointer_vy: f64,
        pipelined: bool,
        target_fps: i32,
    ) -> Result<Vec<u8>, String> {
        if !Self::is_scripting_enabled() {
            return Err("Scripting disabled by runtime policy".to_string());
        }
        let trimmed = draw_fn.trim();
        if trimmed.is_empty() {
            let mut enc = crate::canvas2d::Canvas2DEncoder::new();
            return Ok(enc.finish().to_vec());
        }
        let (namespace, is_trusted) = match state_store.mcp_app_guest_realm() {
            Some((guest_ns, guest_trusted)) => (guest_ns, guest_trusted),
            None => (namespace, is_trusted),
        };
        if is_poisoned(&namespace) {
            return Err(format!("Script namespace {:?} is poisoned", namespace));
        }
        let cache_key = format!("{}:{}", namespace, canvas_id);
        // Pipelined (an animating canvas): return the newest finished frame
        // right away and run this tick for a later vsync, so the UI thread
        // never waits on the script thread. That costs one frame of latency,
        // as the web sandbox does. It runs synchronously until there is a
        // frame to show, and after a tick that lost its draw fn, because the
        // caller recovers from that error by loading the module.
        let pipelined_frame = if pipelined && !last_tick_lost_draw_fn(&cache_key) {
            cached_canvas_frame(&cache_key)
        } else {
            None
        };
        // A canvas whose draws can't keep up ticks at a steady lower rate
        // (`CanvasRate`); between its ticks, just show the last frame.
        if pipelined && !canvas_rate_due(&cache_key, target_fps) {
            if let Some(frame) = pipelined_frame {
                return Ok(frame);
            }
        }
        // One outstanding tick per canvas: while one is queued or running,
        // serve the last published frame rather than queueing another.
        let Some(in_flight) = CanvasInFlight::claim(&cache_key) else {
            if pipelined {
                // Nobody waits on a pipelined tick, so this is where a runaway
                // draw is noticed: past the same watchdog `wait_canvas` uses,
                // poison the namespace (Boa can't interrupt the script).
                let watchdog = pipelined_canvas_budget().1 * SECURITY_SCRIPT_WATCHDOG_MULTIPLIER;
                if CanvasInFlight::running_for(&cache_key).is_some_and(|d| d > watchdog) {
                    poison(&namespace);
                    aether_warn!(
                        "canvas draw in namespace {:?} exceeded the watchdog and the namespace is \
                         now poisoned; Boa 0.21 cannot interrupt the running script",
                        namespace
                    );
                }
            }
            return cached_canvas_frame(&cache_key)
                .ok_or_else(|| "A canvas tick is already in flight".to_string());
        };
        if pipelined {
            canvas_rate_note_posted(&cache_key);
        }
        let req = CanvasDrawRequest {
            canvas_id: canvas_id.to_string(),
            draw_fn: trimmed.to_string(),
            state_store,
            layout_cache,
            namespace: namespace.clone(),
            is_trusted,
            t,
            dt,
            width,
            height,
            dpr,
            pointer_x,
            pointer_y,
            pointer_down,
            pointer_vx,
            pointer_vy,
            in_flight: Some(in_flight),
            pipelined,
        };
        let rx = post(move |tx| Job::CanvasTick(req, tx))?;
        if let Some(frame) = pipelined_frame {
            // The worker publishes the frame itself; nobody waits for it.
            drop(rx);
            return Ok(frame);
        }
        wait_canvas(rx, &namespace, &cache_key, pipelined)
    }

    #[allow(clippy::too_many_arguments)]
    #[cfg(not(feature = "boa_scripting"))]
    pub fn execute_canvas_draw(
        _canvas_id: &str,
        _draw_fn: &str,
        _state_store: Arc<StateStore>,
        _layout_cache: Option<Arc<LayoutCache>>,
        _namespace: String,
        _is_trusted: bool,
        _t: f64,
        _dt: f64,
        _width: f64,
        _height: f64,
        _dpr: f64,
        _pointer_x: f64,
        _pointer_y: f64,
        _pointer_down: bool,
        _pointer_vx: f64,
        _pointer_vy: f64,
        _pipelined: bool,
        _target_fps: i32,
    ) -> Result<Vec<u8>, String> {
        Err("Scripting disabled in lean build".to_string())
    }

    /// The last frame published for `canvas_id` in `namespace`, if any. A
    /// draw that throws or runs past the ceiling keeps showing this frame, as
    /// a web `<canvas>` keeps its pixels when a draw fails.
    #[cfg(feature = "boa_scripting")]
    pub fn last_canvas_frame(namespace: &str, canvas_id: &str) -> Option<Vec<u8>> {
        cached_canvas_frame(&format!("{}:{}", namespace, canvas_id))
    }

    #[cfg(not(feature = "boa_scripting"))]
    pub fn last_canvas_frame(_namespace: &str, _canvas_id: &str) -> Option<Vec<u8>> {
        None
    }

    pub fn request_gc() {
        // Recycle the engine: the next script rebuilds the context and realms.
        Self::reset_context();
    }

    /// Stops the script thread, dropping the engine with it. The next script
    /// respawns the thread.
    pub fn shutdown_vm_thread() {
        #[cfg(feature = "boa_scripting")]
        {
            let sender = WORKER_SENDER.lock_recover().take();
            if let Some(sender) = sender {
                let _ = sender.send(Job::Shutdown);
            }
            *LAST_CANVAS_FRAMES.lock_recover() = None;
            *CANVAS_TICK_ERRORS.lock_recover() = None;
            *CANVAS_RATES.lock_recover() = None;
        }
        BOA_VM_RESIDENT.store(false, Ordering::Relaxed);
    }

    #[cfg(feature = "boa_scripting")]
    pub fn execute(
        script: &str,
        state_store: Arc<StateStore>,
        layout_cache: Option<Arc<LayoutCache>>,
        namespace: String,
    ) -> Result<String, String> {
        Self::execute_and_queue(script, state_store, layout_cache, namespace, true, true, &[])
    }

    #[cfg(not(feature = "boa_scripting"))]
    pub fn execute(
        _script: &str,
        _state_store: Arc<StateStore>,
        _layout_cache: Option<Arc<LayoutCache>>,
        _namespace: String,
    ) -> Result<String, String> {
        Err("Scripting disabled in lean build".to_string())
    }

    #[cfg(feature = "boa_scripting")]
    pub fn execute_raw(
        script: &str,
        state_store: Arc<StateStore>,
        layout_cache: Option<Arc<LayoutCache>>,
        namespace: String,
    ) -> Result<String, String> {
        Self::execute_and_queue(script, state_store, layout_cache, namespace, false, true, &[])
    }

    /// Evaluates `script` as a classic script (no function wrapper) in the
    /// realm for `(namespace, is_trusted)`, so its top-level `function`
    /// declarations become realm globals. Runs under the one-time module-load
    /// budget without disturbing a cached screen `script_module`. Used for
    /// shared JS bundles (`load_js_bundle`) and canvas draw-function fallbacks.
    #[cfg(feature = "boa_scripting")]
    pub fn execute_module(
        script: &str,
        state_store: Arc<StateStore>,
        layout_cache: Option<Arc<LayoutCache>>,
        namespace: String,
        is_trusted: bool,
    ) -> Result<String, String> {
        let (value, calls, _) = Self::execute_internal_with_kind(
            script,
            "",
            state_store,
            layout_cache,
            namespace,
            false,
            is_trusted,
            &[],
            ScriptExecutionKind::Bundle,
        )?;
        if !calls.is_empty() {
            PENDING_PLUGIN_CALLS.with(|queue| queue.borrow_mut().extend(calls));
        }
        Ok(value)
    }

    /// Ensures a screen's companion `script_module` is loaded once for
    /// `(state_store, module_epoch, script)` in the realm for
    /// `(namespace, is_trusted)`. Subsequent calls for the same screen session
    /// are a no-op so module closure state and `Aether.helpers` are preserved.
    #[cfg(feature = "boa_scripting")]
    pub fn ensure_screen_module(
        script: &str,
        state_store: Arc<StateStore>,
        layout_cache: Option<Arc<LayoutCache>>,
        namespace: String,
        is_trusted: bool,
    ) -> RunOutcome {
        Self::execute_internal_with_kind(
            script,
            "",
            state_store,
            layout_cache,
            namespace,
            false,
            is_trusted,
            &[],
            ScriptExecutionKind::EnsureScreenModule,
        )
    }

    /// Runs state derivation for a screen's `script_module`:
    /// - Cold miss for `(state_store, module_epoch, script)`: evaluates the
    ///   module once at top level under the module-load ceiling and caches
    ///   whether it published `Aether.helpers.__ae_derive`.
    /// - Warm hit with `Aether.helpers.__ae_derive`: invokes only
    ///   `__ae_derive()` directly under the normal handler ceiling without
    ///   re-parsing the module or resetting module closure state.
    /// - Warm hit without `__ae_derive`: skips helper-only modules and re-runs
    ///   legacy top-level state-reading scripts.
    #[cfg(feature = "boa_scripting")]
    pub fn derive_screen_module(
        script: &str,
        state_store: Arc<StateStore>,
        layout_cache: Option<Arc<LayoutCache>>,
        namespace: String,
        is_trusted: bool,
    ) -> RunOutcome {
        Self::execute_internal_with_kind(
            script,
            "",
            state_store,
            layout_cache,
            namespace,
            false,
            is_trusted,
            &[],
            ScriptExecutionKind::DeriveScreenModule,
        )
    }

    #[cfg(not(feature = "boa_scripting"))]
    pub fn execute_raw(
        _script: &str,
        _state_store: Arc<StateStore>,
        _layout_cache: Option<Arc<LayoutCache>>,
        _namespace: String,
    ) -> Result<String, String> {
        Err("Scripting disabled in lean build".to_string())
    }

    #[cfg(not(feature = "boa_scripting"))]
    pub fn execute_module(
        _script: &str,
        _state_store: Arc<StateStore>,
        _layout_cache: Option<Arc<LayoutCache>>,
        _namespace: String,
        _is_trusted: bool,
    ) -> Result<String, String> {
        Err("Scripting disabled in lean build".to_string())
    }

    #[cfg(not(feature = "boa_scripting"))]
    pub fn ensure_screen_module(
        _script: &str,
        _state_store: Arc<StateStore>,
        _layout_cache: Option<Arc<LayoutCache>>,
        _namespace: String,
        _is_trusted: bool,
    ) -> Result<(String, Vec<PluginCall>, bool), String> {
        Err("Scripting disabled in lean build".to_string())
    }

    #[cfg(not(feature = "boa_scripting"))]
    pub fn derive_screen_module(
        _script: &str,
        _state_store: Arc<StateStore>,
        _layout_cache: Option<Arc<LayoutCache>>,
        _namespace: String,
        _is_trusted: bool,
    ) -> Result<(String, Vec<PluginCall>, bool), String> {
        Err("Scripting disabled in lean build".to_string())
    }

    #[cfg(feature = "boa_scripting")]
    pub fn execute_sandboxed(
        script: &str,
        state_store: Arc<StateStore>,
        layout_cache: Option<Arc<LayoutCache>>,
        namespace: String,
        is_trusted: bool,
        allowed_rpc: &[String],
    ) -> Result<String, String> {
        Self::execute_and_queue(
            script,
            state_store,
            layout_cache,
            namespace,
            true,
            is_trusted,
            allowed_rpc,
        )
    }

    #[cfg(not(feature = "boa_scripting"))]
    pub fn execute_sandboxed(
        _script: &str,
        _state_store: Arc<StateStore>,
        _layout_cache: Option<Arc<LayoutCache>>,
        _namespace: String,
        _is_trusted: bool,
        _allowed_rpc: &[String],
    ) -> Result<String, String> {
        Err("Scripting disabled in lean build".to_string())
    }

    /// Like `execute_sandboxed`, but hands the plugin calls back directly
    /// instead of queueing them for `flush_plugin_queue`. This is the entry
    /// point for callers that own a response object to put them in.
    #[cfg(feature = "boa_scripting")]
    pub fn execute_sandboxed_collect(
        script: &str,
        state_store: Arc<StateStore>,
        layout_cache: Option<Arc<LayoutCache>>,
        namespace: String,
        is_trusted: bool,
        allowed_rpc: &[String],
    ) -> Result<(String, Vec<PluginCall>), String> {
        Self::execute_internal(
            script,
            "",
            state_store,
            layout_cache,
            namespace,
            true,
            is_trusted,
            allowed_rpc,
        )
        .map(|(value, calls, _)| (value, calls))
    }

    #[cfg(not(feature = "boa_scripting"))]
    pub fn execute_sandboxed_collect(
        _script: &str,
        _state_store: Arc<StateStore>,
        _layout_cache: Option<Arc<LayoutCache>>,
        _namespace: String,
        _is_trusted: bool,
        _allowed_rpc: &[String],
    ) -> Result<(String, Vec<PluginCall>), String> {
        Err("Scripting disabled in lean build".to_string())
    }

    /// Like `execute_sandboxed_collect`, with `prelude` (JavaScript
    /// declarations such as the dispatching action's row variables) run inside
    /// the wrapper before `script`.
    #[cfg(feature = "boa_scripting")]
    pub fn execute_sandboxed_collect_with_prelude(
        script: &str,
        prelude: &str,
        state_store: Arc<StateStore>,
        layout_cache: Option<Arc<LayoutCache>>,
        namespace: String,
        is_trusted: bool,
        allowed_rpc: &[String],
    ) -> Result<(String, Vec<PluginCall>), String> {
        Self::execute_internal(
            script,
            prelude,
            state_store,
            layout_cache,
            namespace,
            true,
            is_trusted,
            allowed_rpc,
        )
        .map(|(value, calls, _)| (value, calls))
    }

    #[cfg(not(feature = "boa_scripting"))]
    pub fn execute_sandboxed_collect_with_prelude(
        _script: &str,
        _prelude: &str,
        _state_store: Arc<StateStore>,
        _layout_cache: Option<Arc<LayoutCache>>,
        _namespace: String,
        _is_trusted: bool,
        _allowed_rpc: &[String],
    ) -> Result<(String, Vec<PluginCall>), String> {
        Err("Scripting disabled in lean build".to_string())
    }

    /// Like `execute_sandboxed_collect`, and also reports whether the script
    /// read or wrote any state, entity, or storage key during execution.
    #[cfg(feature = "boa_scripting")]
    pub fn execute_sandboxed_collect_with_state_access(
        script: &str,
        state_store: Arc<StateStore>,
        layout_cache: Option<Arc<LayoutCache>>,
        namespace: String,
        is_trusted: bool,
        allowed_rpc: &[String],
    ) -> Result<(String, Vec<PluginCall>, bool), String> {
        Self::execute_internal(
            script,
            "",
            state_store,
            layout_cache,
            namespace,
            true,
            is_trusted,
            allowed_rpc,
        )
    }

    #[cfg(not(feature = "boa_scripting"))]
    pub fn execute_sandboxed_collect_with_state_access(
        _script: &str,
        _state_store: Arc<StateStore>,
        _layout_cache: Option<Arc<LayoutCache>>,
        _namespace: String,
        _is_trusted: bool,
        _allowed_rpc: &[String],
    ) -> Result<(String, Vec<PluginCall>, bool), String> {
        Err("Scripting disabled in lean build".to_string())
    }

    /// Resolves a pending host callback in the realm that registered it and
    /// returns the plugin calls the callback queued.
    #[cfg(feature = "boa_scripting")]
    pub fn resolve_callback(
        result: PluginResult,
        state_store: Arc<StateStore>,
        layout_cache: Option<Arc<LayoutCache>>,
    ) -> Result<Vec<PluginCall>, String> {
        if !Self::is_scripting_enabled() {
            return Err("Scripting disabled by runtime policy".to_string());
        }
        if !SCRIPT_THREAD_ALIVE.load(Ordering::SeqCst) {
            // No engine means no realm registered the callback; nothing to do.
            return Ok(Vec::new());
        }
        let req = CallbackRequest { result, state_store, layout_cache };
        let rx = post(move |tx| Job::ResolveCallback(req, tx))?;
        wait(rx, WaitTarget::ActiveCallback).map(|(_, calls, _)| calls)
    }

    #[cfg(not(feature = "boa_scripting"))]
    pub fn resolve_callback(
        _result: PluginResult,
        _state_store: Arc<StateStore>,
        _layout_cache: Option<Arc<LayoutCache>>,
    ) -> Result<Vec<PluginCall>, String> {
        Err("Scripting disabled in lean build".to_string())
    }

    /// Drains the plugin calls queued on this thread by the string-returning
    /// `execute*` entry points.
    #[cfg(feature = "boa_scripting")]
    pub fn flush_plugin_queue() -> Vec<PluginCall> {
        PENDING_PLUGIN_CALLS.with(|queue| queue.borrow_mut().drain(..).collect())
    }

    #[cfg(not(feature = "boa_scripting"))]
    pub fn flush_plugin_queue() -> Vec<PluginCall> {
        Vec::new()
    }

    /// Retires the engine: every realm and the `Context` are dropped on the
    /// script thread, so the next script builds fresh ones. A no-op when no
    /// engine is resident.
    #[cfg(feature = "boa_scripting")]
    pub fn reset_context() {
        // Cached frames are keyed by canvases that may no longer exist; drop
        // them with the engine so the map stays bounded.
        *LAST_CANVAS_FRAMES.lock_recover() = None;
        *CANVAS_TICK_ERRORS.lock_recover() = None;
        *CANVAS_RATES.lock_recover() = None;
        if !SCRIPT_THREAD_ALIVE.load(Ordering::SeqCst) {
            BOA_VM_RESIDENT.store(false, Ordering::Relaxed);
            return;
        }
        if let Ok(rx) = post(Job::Reset) {
            let _ = wait(rx, WaitTarget::Maintenance);
        }
        BOA_VM_RESIDENT.store(false, Ordering::Relaxed);
    }

    #[cfg(not(feature = "boa_scripting"))]
    pub fn reset_context() {
        BOA_VM_RESIDENT.store(false, Ordering::Relaxed);
    }

    /// Drops the realm for `(namespace, is_trusted)` when an isolated embed
    /// unmounts, without disturbing the host realm or other active embeds.
    #[cfg(feature = "boa_scripting")]
    pub fn retire_realm(namespace: &str, is_trusted: bool) {
        if !SCRIPT_THREAD_ALIVE.load(Ordering::SeqCst) {
            return;
        }
        let key = realm_key(namespace, is_trusted);
        let ns = namespace.to_string();
        if let Ok(rx) = post(move |tx| Job::RetireRealm(key, ns, tx)) {
            let _ = wait(rx, WaitTarget::Maintenance);
        }
    }

    #[cfg(not(feature = "boa_scripting"))]
    pub fn retire_realm(_namespace: &str, _is_trusted: bool) {}

    /// Whether `namespace` has been poisoned by the watchdog.
    #[cfg(feature = "boa_scripting")]
    pub fn is_namespace_poisoned(namespace: &str) -> bool {
        is_poisoned(namespace)
    }

    #[cfg(not(feature = "boa_scripting"))]
    pub fn is_namespace_poisoned(_namespace: &str) -> bool {
        false
    }

    #[cfg(feature = "boa_scripting")]
    fn execute_and_queue(
        script: &str,
        state_store: Arc<StateStore>,
        layout_cache: Option<Arc<LayoutCache>>,
        namespace: String,
        wrap: bool,
        is_trusted: bool,
        allowed_rpc: &[String],
    ) -> Result<String, String> {
        let (value, calls, _) = Self::execute_internal(
            script,
            "",
            state_store,
            layout_cache,
            namespace,
            wrap,
            is_trusted,
            allowed_rpc,
        )?;
        if !calls.is_empty() {
            PENDING_PLUGIN_CALLS.with(|queue| queue.borrow_mut().extend(calls));
        }
        Ok(value)
    }

    #[cfg(feature = "boa_scripting")]
    #[allow(clippy::too_many_arguments)]
    fn execute_internal(
        script: &str,
        prelude: &str,
        state_store: Arc<StateStore>,
        layout_cache: Option<Arc<LayoutCache>>,
        namespace: String,
        wrap: bool,
        is_trusted: bool,
        allowed_rpc: &[String],
    ) -> RunOutcome {
        Self::execute_internal_with_kind(
            script,
            prelude,
            state_store,
            layout_cache,
            namespace,
            wrap,
            is_trusted,
            allowed_rpc,
            ScriptExecutionKind::Normal,
        )
    }

    #[cfg(feature = "boa_scripting")]
    #[allow(clippy::too_many_arguments)]
    fn execute_internal_with_kind(
        script: &str,
        prelude: &str,
        state_store: Arc<StateStore>,
        layout_cache: Option<Arc<LayoutCache>>,
        namespace: String,
        wrap: bool,
        is_trusted: bool,
        allowed_rpc: &[String],
        kind: ScriptExecutionKind,
    ) -> RunOutcome {
        if !Self::is_scripting_enabled() {
            return Err("Scripting disabled by runtime policy".to_string());
        }

        let trimmed = script.trim();
        if trimmed.is_empty() {
            return Ok((String::new(), Vec::new(), false));
        }

        if trimmed.len() > SECURITY_SCRIPT_MAX_SOURCE_BYTES {
            return Err("Script source exceeds maximum allowed size (1MB)".to_string());
        }

        if is_poisoned(&namespace) {
            return Err(format!(
                "Script namespace {:?} is poisoned after a watchdog overrun and will not run again \
                 in this process",
                namespace
            ));
        }

        let req = RunRequest {
            script: trimmed.to_string(),
            state_store,
            layout_cache,
            namespace: namespace.clone(),
            wrap,
            is_trusted,
            allowed_rpc: allowed_rpc.to_vec(),
            prelude: prelude.to_string(),
            kind,
        };
        let rx = post(move |tx| Job::Run(req, tx))?;
        wait(rx, WaitTarget::Namespace(&namespace))
    }
}

/// Serializes tests that share the process-wide script worker.
///
/// The worker owns one `Context` for the whole process and `reset_context`
/// retires every realm in it, while the test harness runs tests on parallel
/// threads. A test that expects a realm to persist between two invocations
/// (a helper published by a module, a callback registered by `setTimeout`,
/// a bundle loaded before a script) holds this guard for its duration, and
/// so does every test that resets the context.
#[cfg(test)]
pub(crate) fn script_worker_guard() -> std::sync::MutexGuard<'static, ()> {
    static WORKER: std::sync::Mutex<()> = std::sync::Mutex::new(());
    WORKER.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[path = "boa_bootstrap_js.rs"]
mod boa_bootstrap_js;
#[path = "boa_host_callbacks.rs"]
mod boa_host_callbacks;
#[path = "boa_native_view.rs"]
mod boa_native_view;
#[cfg(all(test, feature = "boa_scripting"))]
#[path = "boa_runtime_tests.rs"]
mod boa_runtime_tests;
#[path = "boa_worker.rs"]
mod boa_worker;

#[allow(unused_imports)]
pub use boa_bootstrap_js::*;
pub use boa_host_callbacks::*;
#[allow(unused_imports)]
pub use boa_native_view::*;
pub use boa_worker::*;
