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

//! Package script modules: JavaScript that native view packages run in
//! Aether's Boa, so a package never ships its own JS engine.
//!
//! A package registers a module (its sources, the limits it needs, and the
//! native kernel extensions it may bind) and then calls functions in it. Each
//! module gets its own realm, isolated from route state and from other
//! modules, on a dedicated package worker thread with its own context and an
//! 8 MiB stack, so a long compile never delays event scripts or canvas draws
//! on the script worker.
//!
//! Calls are preempted: they run through Boa's instruction-budgeted
//! evaluator, and the worker checks the module's wall-clock ceiling at every
//! yield. A call that overruns poisons the context (an abandoned evaluation
//! leaves frames behind), so the worker drops it and every module reloads on
//! its next call.
//!
//! Each realm gets the host API as `globalThis.__aether_host__`
//! ([`HOST_API_VERSION`]): `version`, `now()`, `log(level, message)`,
//! `charge(units)`, `measureText(text, font)`, and `evalBudgeted(source)`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::constants::*;
use crate::LockRecover;

/// Version of `globalThis.__aether_host__`. Modules check it; a breaking
/// change increments it.
pub const HOST_API_VERSION: u32 = 1;

/// Engine limits a module runs under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModuleLimits {
    pub loop_iterations: u64,
    pub recursion: usize,
    pub stack_slots: usize,
    pub call_ceiling_ms: u64,
    pub load_ceiling_ms: u64,
}

impl Default for ModuleLimits {
    fn default() -> Self {
        Self {
            loop_iterations: PACKAGE_DEFAULT_LOOP_ITERATIONS,
            recursion: PACKAGE_DEFAULT_RECURSION_DEPTH,
            stack_slots: PACKAGE_DEFAULT_STACK_SLOTS,
            call_ceiling_ms: PACKAGE_DEFAULT_CALL_CEILING_MS,
            load_ceiling_ms: PACKAGE_DEFAULT_LOAD_CEILING_MS,
        }
    }
}

impl ModuleLimits {
    /// The limits clamped to the core's caps (and to at least 1).
    pub fn capped(self) -> Self {
        Self {
            loop_iterations: self.loop_iterations.clamp(1, SECURITY_PACKAGE_MAX_LOOP_ITERATIONS),
            recursion: self.recursion.clamp(1, SECURITY_PACKAGE_MAX_RECURSION_DEPTH),
            stack_slots: self.stack_slots.clamp(1, SECURITY_PACKAGE_MAX_STACK_SLOTS),
            call_ceiling_ms: self.call_ceiling_ms.clamp(1, SECURITY_PACKAGE_MAX_CALL_CEILING_MS),
            load_ceiling_ms: self.load_ceiling_ms.clamp(1, SECURITY_PACKAGE_MAX_LOAD_CEILING_MS),
        }
    }

    /// Parses limits from JSON, then caps them. Accepts Aether's form
    /// (`{"loopIterations", "recursion", "stackSlots", "callCeilingMs",
    /// "loadCeilingMs"}`) or an engine requirements file as three-live
    /// publishes it (`runtimeLimits.{loopIterationLimit, recursionLimit,
    /// stackSizeLimit}`, `executionModel.{executionCeilingMs,
    /// transcodeCeilingMs}`). Missing fields keep their defaults.
    pub fn from_json(json: &str) -> Result<Self, String> {
        let v: serde_json::Value =
            serde_json::from_str(json).map_err(|e| format!("module limits: {e}"))?;
        if !v.is_object() {
            return Err("module limits: expected a JSON object".to_string());
        }
        let num = |paths: &[&[&str]]| -> Option<u64> {
            paths.iter().find_map(|path| {
                let mut cur = &v;
                for key in *path {
                    cur = cur.get(key)?;
                }
                cur.as_u64()
            })
        };
        let d = Self::default();
        Ok(Self {
            loop_iterations: num(&[&["loopIterations"], &["runtimeLimits", "loopIterationLimit"]])
                .unwrap_or(d.loop_iterations),
            recursion: num(&[&["recursion"], &["runtimeLimits", "recursionLimit"]])
                .map_or(d.recursion, |n| n as usize),
            stack_slots: num(&[&["stackSlots"], &["runtimeLimits", "stackSizeLimit"]])
                .map_or(d.stack_slots, |n| n as usize),
            call_ceiling_ms: num(&[
                &["callCeilingMs"],
                &["executionModel", "transcodeCeilingMs"],
                &["executionModel", "executionCeilingMs"],
            ])
            .unwrap_or(d.call_ceiling_ms),
            load_ceiling_ms: num(&[&["loadCeilingMs"]]).unwrap_or(d.load_ceiling_ms),
        }
        .capped())
    }
}

/// A module as a package registers it.
#[derive(Clone, Debug, PartialEq)]
pub struct ModuleSpec {
    /// Unique module name (`@scope/package` or `@scope/package/part`).
    pub name: String,
    /// Sources evaluated in order into the module's realm on first use.
    pub sources: Vec<String>,
    pub limits: ModuleLimits,
    /// Kernel extensions bound into the realm before the sources run
    /// (`script_kernels::register_table`). An unregistered one binds nothing.
    pub kernel_extensions: Vec<String>,
}

/// An argument to a module call.
#[derive(Clone, Debug, PartialEq)]
pub enum ModuleArg {
    Undefined,
    Bool(bool),
    Number(f64),
    String(String),
    /// Becomes a `Uint8Array`.
    Bytes(Vec<u8>),
    /// Parsed with `JSON.parse` in the module's realm.
    Json(String),
}

/// What a module call returned.
#[derive(Clone, Debug, PartialEq)]
pub enum ModuleValue {
    /// `undefined` or `null`.
    Undefined,
    Bool(bool),
    Number(f64),
    String(String),
    /// A `Uint8Array`, another typed array's bytes, or an `ArrayBuffer`.
    Bytes(Vec<u8>),
    /// Any other value, as `JSON.stringify` writes it.
    Json(String),
}

fn module_name_is_valid(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "@/._-:".contains(c))
}

/// A dotted path of identifiers (`ThreeEngine.compileToGLB`), so a call is
/// always `path(...args)` and never arbitrary source.
fn function_path_is_valid(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 256
        && path.split('.').all(|part| {
            let mut chars = part.chars();
            matches!(chars.next(), Some(c) if c == '_' || c == '$' || c.is_ascii_alphabetic())
                && chars.all(|c| c == '_' || c == '$' || c.is_ascii_alphanumeric())
        })
}

/// Registered modules, by name.
/// Shared with the worker by `Arc`, so a call never copies a (possibly
/// megabyte) source list and the worker spots an unchanged spec by pointer.
static REGISTRY: Mutex<Option<HashMap<String, Arc<ModuleSpec>>>> = Mutex::new(None);

/// Registers `spec`, replacing a module of the same name (which reloads on
/// its next call). Limits are capped to the core's caps.
pub fn register_module(mut spec: ModuleSpec) -> Result<(), String> {
    if !module_name_is_valid(&spec.name) {
        return Err(format!("invalid module name {:?}", spec.name));
    }
    let bytes: usize = spec.sources.iter().map(String::len).sum();
    if bytes > SECURITY_PACKAGE_MAX_SOURCE_BYTES {
        return Err(format!(
            "module {:?} has {bytes} source bytes; the limit is {SECURITY_PACKAGE_MAX_SOURCE_BYTES}",
            spec.name
        ));
    }
    if spec.kernel_extensions.iter().any(|e| !module_name_is_valid(e)) {
        return Err(format!("module {:?}: invalid kernel extension name", spec.name));
    }
    spec.limits = spec.limits.capped();
    let mut guard = REGISTRY.lock_recover();
    let registry = guard.get_or_insert_with(HashMap::new);
    if !registry.contains_key(&spec.name) && registry.len() >= SECURITY_PACKAGE_MAX_MODULES {
        return Err(format!("too many script modules (limit {SECURITY_PACKAGE_MAX_MODULES})"));
    }
    let changed = registry.get(&spec.name).map(|s| &**s) != Some(&spec);
    if !changed {
        return Ok(());
    }
    let name = spec.name.clone();
    registry.insert(name.clone(), Arc::new(spec));
    drop(guard);
    if changed {
        worker::forget(&name);
    }
    Ok(())
}

/// Removes a module; its realm is dropped.
pub fn unregister_module(name: &str) {
    let removed = REGISTRY.lock_recover().as_mut().and_then(|r| r.remove(name)).is_some();
    if removed {
        worker::forget(name);
    }
}

/// Whether `name` is registered.
pub fn is_registered(name: &str) -> bool {
    REGISTRY.lock_recover().as_ref().is_some_and(|r| r.contains_key(name))
}

fn spec_of(name: &str) -> Option<Arc<ModuleSpec>> {
    REGISTRY.lock_recover().as_ref().and_then(|r| r.get(name).cloned())
}

/// Calls `function_path(...args)` in module `name`, loading the module first
/// if needed. Blocks the calling thread until the call finishes; call it off
/// the UI thread. Errors are returned as messages (`"Boa Exception: ..."` for
/// a script error, a ceiling or budget message for a limit).
pub fn call_module(
    name: &str,
    function_path: &str,
    args: Vec<ModuleArg>,
) -> Result<ModuleValue, String> {
    if !function_path_is_valid(function_path) {
        return Err(format!("invalid function path {function_path:?}"));
    }
    let arg_bytes: usize = args
        .iter()
        .map(|a| match a {
            ModuleArg::String(s) | ModuleArg::Json(s) => s.len(),
            ModuleArg::Bytes(b) => b.len(),
            _ => 8,
        })
        .sum();
    if arg_bytes > SECURITY_PACKAGE_MAX_ARG_BYTES {
        return Err(format!(
            "{arg_bytes} argument bytes; the limit is {SECURITY_PACKAGE_MAX_ARG_BYTES}"
        ));
    }
    let spec = spec_of(name).ok_or_else(|| format!("script module {name:?} is not registered"))?;
    worker::call(spec, function_path.to_string(), args)
}

/// Registers a native kernel table (ABI [`KERNEL_ABI_VERSION`]) under
/// `extension`, for modules that list it. Modules already loaded with the
/// extension reload on their next call, so they bind the new table.
///
/// # Safety
///
/// `table` must point to `count` kernel descriptors (`script_kernels.rs`) and
/// `free` to the library's buffer free function; both, and everything the
/// descriptors point to, must stay valid for the life of the process.
pub unsafe fn register_kernel_table(
    extension: &str,
    table: *const std::ffi::c_void,
    count: usize,
    abi_version: u32,
    free: *const std::ffi::c_void,
) -> Result<usize, String> {
    if !module_name_is_valid(extension) {
        return Err(format!("invalid kernel extension name {extension:?}"));
    }
    if free.is_null() {
        return Err(format!("kernel extension {extension:?}: no free function"));
    }
    #[cfg(feature = "boa_scripting")]
    {
        // SAFETY: the caller guarantees `free` is the library's
        // `void (*)(uint8_t*, size_t)` free function.
        let free: crate::script_kernels::KernelFreeFn = unsafe { std::mem::transmute(free) };
        // SAFETY: forwarded from the caller.
        let n = unsafe {
            crate::script_kernels::register_table(extension, table.cast(), count, abi_version, free)
        }?;
        let users: Vec<String> = REGISTRY
            .lock_recover()
            .as_ref()
            .map(|r| {
                r.values()
                    .filter(|s| s.kernel_extensions.iter().any(|e| e == extension))
                    .map(|s| s.name.clone())
                    .collect()
            })
            .unwrap_or_default();
        for name in users {
            worker::forget(&name);
        }
        Ok(n)
    }
    #[cfg(not(feature = "boa_scripting"))]
    {
        let _ = (table, count, abi_version);
        Err("kernel extensions need the scripting build of the Aether core".to_string())
    }
}

/// The kernel ABI version [`register_kernel_table`] accepts.
pub const KERNEL_ABI_VERSION: u32 = 1;

/// [`register_module`] from bridge inputs: `sources` and `kernel_extensions`
/// are `script_module_wire` string lists and `limits_json` is either limits
/// form [`ModuleLimits::from_json`] accepts, or empty for the defaults.
pub fn register_module_from_wire(
    name: &str,
    sources: &[u8],
    limits_json: &str,
    kernel_extensions: &[u8],
) -> Result<(), String> {
    let sources = crate::script_module_wire::decode_strings(sources)?;
    let kernel_extensions = crate::script_module_wire::decode_strings(kernel_extensions)?;
    let limits = if limits_json.trim().is_empty() {
        ModuleLimits::default()
    } else {
        ModuleLimits::from_json(limits_json)?
    };
    register_module(ModuleSpec { name: name.to_string(), sources, limits, kernel_extensions })
}

/// [`call_module`] from bridge inputs: `args` is a `script_module_wire`
/// argument list and the return value is an encoded result (never fails; a
/// malformed argument list is an error result).
pub fn call_module_from_wire(name: &str, function_path: &str, args: &[u8]) -> Vec<u8> {
    let result = crate::script_module_wire::decode_args(args)
        .and_then(|args| call_module(name, function_path, args));
    crate::script_module_wire::encode_result(result)
}

/// Where the native-view resolver stages module sources, relative to the
/// app's assets (Android) or resources (Apple). See
/// `tools/native_view_packages.py` `stage_script_modules`.
pub const BUNDLED_INDEX_FILE: &str = "aether_script_modules.json";
const BUNDLED_DIR_PREFIX: &str = "aether_script_modules/";

struct IndexModule {
    name: String,
    sources: Vec<String>,
    limits: ModuleLimits,
    kernel_extensions: Vec<String>,
}

fn parse_index(index_json: &str) -> Result<Vec<IndexModule>, String> {
    let v: serde_json::Value =
        serde_json::from_str(index_json).map_err(|e| format!("script module index: {e}"))?;
    if v.get("version").and_then(serde_json::Value::as_u64) != Some(1) {
        return Err("script module index: unsupported version".to_string());
    }
    let modules = v
        .get("modules")
        .and_then(serde_json::Value::as_array)
        .ok_or("script module index: no modules")?;
    let strings = |m: &serde_json::Value, key: &str| -> Result<Vec<String>, String> {
        match m.get(key) {
            None | Some(serde_json::Value::Null) => Ok(Vec::new()),
            Some(serde_json::Value::Array(items)) => items
                .iter()
                .map(|s| {
                    s.as_str().map(str::to_owned).ok_or(format!("script module index: bad {key}"))
                })
                .collect(),
            Some(_) => Err(format!("script module index: bad {key}")),
        }
    };
    modules
        .iter()
        .map(|m| {
            let name = m
                .get("name")
                .and_then(serde_json::Value::as_str)
                .ok_or("script module index: module without a name")?
                .to_string();
            let sources = strings(m, "sources")?;
            if let Some(bad) = sources.iter().find(|s| {
                !s.starts_with(BUNDLED_DIR_PREFIX)
                    || s.split('/').any(|part| part == ".." || part.is_empty())
            }) {
                return Err(format!("script module index: {name}: bad source path {bad:?}"));
            }
            let limits = match m.get("limits") {
                None | Some(serde_json::Value::Null) => ModuleLimits::default(),
                Some(obj) => ModuleLimits::from_json(&obj.to_string())?,
            };
            Ok(IndexModule {
                name,
                sources,
                limits,
                kernel_extensions: strings(m, "kernel_extensions")?,
            })
        })
        .collect()
}

/// The source files a bundled index names, in order, so the platform can read
/// them (from the APK's assets, say) and pass them to [`register_index`].
pub fn index_source_paths(index_json: &str) -> Result<Vec<String>, String> {
    Ok(parse_index(index_json)?.into_iter().flat_map(|m| m.sources).collect())
}

/// Registers every module in a bundled index. `contents` holds the files
/// [`index_source_paths`] listed, in the same order. Returns the number of
/// modules registered; stops at the first module that fails to register.
pub fn register_index(index_json: &str, contents: Vec<String>) -> Result<usize, String> {
    let modules = parse_index(index_json)?;
    let wanted: usize = modules.iter().map(|m| m.sources.len()).sum();
    if contents.len() != wanted {
        return Err(format!("script module index names {wanted} sources; got {}", contents.len()));
    }
    let mut contents = contents.into_iter();
    let count = modules.len();
    for m in modules {
        let sources: Vec<String> = contents.by_ref().take(m.sources.len()).collect();
        register_module(ModuleSpec {
            name: m.name,
            sources,
            limits: m.limits,
            kernel_extensions: m.kernel_extensions,
        })?;
    }
    Ok(count)
}

#[cfg(feature = "boa_scripting")]
mod worker {
    use std::collections::HashMap;
    use std::sync::mpsc;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    use boa_engine::builtins::promise::PromiseState;
    use boa_engine::context::HostHooks;
    use boa_engine::object::builtins::{
        AlignedVec, JsArrayBuffer, JsPromise, JsTypedArray, JsUint8Array,
    };
    use boa_engine::object::ObjectInitializer;
    use boa_engine::property::Attribute;
    use boa_engine::realm::Realm;
    use boa_engine::{
        js_string, Context, JsError, JsNativeError, JsResult, JsString, JsValue, NativeFunction,
        Script, Source,
    };

    use std::sync::Arc;

    use super::{ModuleArg, ModuleSpec, ModuleValue, HOST_API_VERSION};
    use crate::constants::*;
    use crate::LockRecover;

    enum Job {
        Call {
            spec: Arc<ModuleSpec>,
            function_path: String,
            args: Vec<ModuleArg>,
            reply: mpsc::Sender<Result<ModuleValue, String>>,
        },
        Forget(String),
    }

    static SENDER: Mutex<Option<mpsc::Sender<Job>>> = Mutex::new(None);

    /// Posts `job`, starting the worker if it is not running.
    fn post(job: Job) -> Result<(), String> {
        let mut guard = SENDER.lock_recover();
        if let Some(sender) = guard.as_ref() {
            match sender.send(job) {
                Ok(()) => return Ok(()),
                // The worker exited (it never does on its own; a panic outside
                // the per-job catch would). Start a new one with this job.
                Err(mpsc::SendError(returned)) => return start(&mut guard, returned),
            }
        }
        start(&mut guard, job)
    }

    fn start(slot: &mut Option<mpsc::Sender<Job>>, job: Job) -> Result<(), String> {
        let (tx, rx) = mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name("aether-packages".to_string())
            .stack_size(PACKAGE_WORKER_STACK_BYTES)
            .spawn(move || Worker::default().run(rx))
            .map_err(|e| format!("could not start the package worker: {e}"))?;
        tx.send(job).map_err(|_| "the package worker exited".to_string())?;
        *slot = Some(tx);
        Ok(())
    }

    pub(super) fn call(
        spec: Arc<ModuleSpec>,
        function_path: String,
        args: Vec<ModuleArg>,
    ) -> Result<ModuleValue, String> {
        let (reply, result) = mpsc::channel();
        post(Job::Call { spec, function_path, args, reply })?;
        result.recv().map_err(|_| "the package worker stopped during the call".to_string())?
    }

    pub(super) fn forget(name: &str) {
        // Nothing to drop if the worker never started.
        if SENDER.lock_recover().is_some() {
            let _ = post(Job::Forget(name.to_string()));
        }
    }

    /// Caps a single `ArrayBuffer` like the script worker does.
    #[derive(Debug, Clone, Copy)]
    struct PackageHostHooks;

    impl HostHooks for PackageHostHooks {
        fn max_buffer_size(&self, _context: &mut Context) -> u64 {
            SECURITY_SCRIPT_MAX_BUFFER_BYTES as u64
        }
    }

    struct Loaded {
        realm: Realm,
        spec: Arc<ModuleSpec>,
    }

    #[derive(Default)]
    struct Worker {
        context: Option<Context>,
        modules: HashMap<String, Loaded>,
    }

    const MAX_EVAL_BUDGETED_DEPTH: u32 = 4;

    /// The call in progress on this (worker) thread.
    struct ActiveCall {
        module: String,
        work_units: u64,
        started: Instant,
        ceiling: Duration,
        poisoned: bool,
        eval_depth: u32,
    }

    thread_local! {
        static ACTIVE: std::cell::RefCell<Option<ActiveCall>> =
            const { std::cell::RefCell::new(None) };
        static EPOCH: Instant = Instant::now();
    }

    pub(super) fn active_module() -> String {
        ACTIVE.with(|a| a.borrow().as_ref().map(|c| c.module.clone())).unwrap_or_default()
    }

    /// Charges `units` of native work to the call in progress.
    pub(crate) fn charge(units: u64) -> JsResult<()> {
        ACTIVE.with(|a| {
            let mut a = a.borrow_mut();
            let Some(call) = a.as_mut() else { return Ok(()) };
            call.work_units = call.work_units.saturating_add(units);
            if call.work_units > SECURITY_PACKAGE_MAX_NATIVE_WORK_UNITS {
                Err(JsNativeError::range()
                    .with_message(format!(
                        "module {:?} exceeded {SECURITY_PACKAGE_MAX_NATIVE_WORK_UNITS} native work units",
                        call.module
                    ))
                    .into())
            } else {
                Ok(())
            }
        })
    }

    fn host_now(_: &JsValue, _: &[JsValue], _: &mut Context) -> JsResult<JsValue> {
        Ok(JsValue::new(EPOCH.with(|e| e.elapsed().as_secs_f64() * 1000.0)))
    }

    fn host_log(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
        charge(1)?;
        let level = args.first().map(|v| v.to_string(context)).transpose()?;
        let level = level.map(|s| s.to_std_string_escaped()).unwrap_or_default();
        let message = args.get(1).map(|v| v.to_string(context)).transpose()?;
        let mut message = message.map(|s| s.to_std_string_escaped()).unwrap_or_default();
        message.truncate(SECURITY_SCRIPT_MAX_CONSOLE_BYTES);
        let module =
            ACTIVE.with(|a| a.borrow().as_ref().map(|c| c.module.clone())).unwrap_or_default();
        match level.as_str() {
            "error" | "warn" => aether_warn!("[module {module}] {message}"),
            _ => aether_debug!("[module {module}] {message}"),
        }
        Ok(JsValue::undefined())
    }

    fn host_charge(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
        let units = args.first().map(|v| v.to_number(context)).transpose()?.unwrap_or(1.0);
        let units =
            if units.is_finite() && units > 0.0 { units.min(u64::MAX as f64) as u64 } else { 0 };
        charge(units)?;
        Ok(JsValue::undefined())
    }

    fn host_measure_text(
        _: &JsValue,
        args: &[JsValue],
        context: &mut Context,
    ) -> JsResult<JsValue> {
        charge(1)?;
        let text = args.first().map(|v| v.to_string(context)).transpose()?;
        let text = text.map(|s| s.to_std_string_escaped()).unwrap_or_default();
        let font = args.get(1).map(|v| v.to_string(context)).transpose()?;
        let font =
            font.map(|s| s.to_std_string_escaped()).unwrap_or_else(|| "10px sans-serif".into());
        let mut misses = 0u32;
        let m = crate::text_metrics::measure_text_cached(&text, &font, &mut misses);
        let object = ObjectInitializer::new(context)
            .property(js_string!("width"), JsValue::new(f64::from(m.width)), Attribute::all())
            .property(js_string!("ascent"), JsValue::new(f64::from(m.ascent)), Attribute::all())
            .property(js_string!("descent"), JsValue::new(f64::from(m.descent)), Attribute::all())
            .build();
        Ok(object.into())
    }

    struct EvalDepthGuard;

    impl Drop for EvalDepthGuard {
        fn drop(&mut self) {
            ACTIVE.with(|a| {
                if let Some(call) = a.borrow_mut().as_mut() {
                    call.eval_depth = call.eval_depth.saturating_sub(1);
                }
            });
        }
    }

    fn host_eval_budgeted(
        _: &JsValue,
        args: &[JsValue],
        context: &mut Context,
    ) -> JsResult<JsValue> {
        charge(1)?;
        let source = args.first().map(|v| v.to_string(context)).transpose()?;
        let source = source.map(|s| s.to_std_string_escaped()).unwrap_or_default();
        let (started, ceiling) = ACTIVE.with(|a| -> JsResult<(Instant, Duration)> {
            let mut guard = a.borrow_mut();
            let Some(call) = guard.as_mut() else {
                return Ok((Instant::now(), Duration::from_millis(PACKAGE_DEFAULT_CALL_CEILING_MS)));
            };
            if call.eval_depth >= MAX_EVAL_BUDGETED_DEPTH {
                return Err(JsNativeError::range()
                    .with_message(format!(
                        "module {:?} exceeded maximum evalBudgeted depth ({MAX_EVAL_BUDGETED_DEPTH})",
                        call.module
                    ))
                    .into());
            }
            call.eval_depth += 1;
            Ok((call.started, call.ceiling))
        })?;
        let _depth_guard = EvalDepthGuard;
        match eval_budgeted(context, &source, started, ceiling) {
            Ok(value) => Ok(value),
            Err((message, poisoned)) => {
                if poisoned {
                    ACTIVE.with(|a| {
                        if let Some(call) = a.borrow_mut().as_mut() {
                            call.poisoned = true;
                        }
                    });
                }
                Err(JsNativeError::eval().with_message(message).into())
            }
        }
    }

    use super::script_host_2d;

    /// Installs `globalThis.__aether_host__` in the current realm.
    fn install_host_api(context: &mut Context) -> Result<(), String> {
        let host = ObjectInitializer::new(context)
            .property(js_string!("version"), JsValue::new(HOST_API_VERSION), Attribute::READONLY)
            .function(NativeFunction::from_fn_ptr(host_now), js_string!("now"), 0)
            .function(NativeFunction::from_fn_ptr(host_log), js_string!("log"), 2)
            .function(NativeFunction::from_fn_ptr(host_charge), js_string!("charge"), 1)
            .function(NativeFunction::from_fn_ptr(host_measure_text), js_string!("measureText"), 2)
            .function(
                NativeFunction::from_fn_ptr(host_eval_budgeted),
                js_string!("evalBudgeted"),
                1,
            )
            .function(
                NativeFunction::from_fn_ptr(script_host_2d::host_lower_scene),
                js_string!("lowerScene"),
                2,
            )
            .function(
                NativeFunction::from_fn_ptr(script_host_2d::host_point_in_path),
                js_string!("pointInPath"),
                4,
            )
            .function(
                NativeFunction::from_fn_ptr(script_host_2d::host_delaunay),
                js_string!("delaunay"),
                1,
            )
            .function(
                NativeFunction::from_fn_ptr(script_host_2d::host_contours),
                js_string!("contours"),
                4,
            )
            .function(
                NativeFunction::from_fn_ptr(script_host_2d::host_force_step),
                js_string!("forceStep"),
                3,
            )
            .function(
                NativeFunction::from_fn_ptr(script_host_2d::host_apply_attrs),
                js_string!("applyAttrs"),
                1,
            )
            .build();
        context
            .register_global_property(js_string!("__aether_host__"), host, Attribute::CONFIGURABLE)
            .map_err(|e| format!("host API: {e}"))
    }

    /// Evaluates `source` in the current realm, preempted at `ceiling`.
    /// Returns `Err((message, poisoned))`; a poisoned context must be dropped.
    fn eval_budgeted(
        context: &mut Context,
        source: &str,
        started: Instant,
        ceiling: Duration,
    ) -> Result<JsValue, (String, bool)> {
        let script = Script::parse(Source::from_bytes(source.as_bytes()), None, context)
            .map_err(|e| (format!("Boa Exception: {e}"), false))?;
        let mut future = std::pin::pin!(
            script.evaluate_async_with_budget(context, PACKAGE_BUDGET_INTERRUPT_OPCODES)
        );
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        loop {
            match std::future::Future::poll(future.as_mut(), &mut cx) {
                std::task::Poll::Ready(Ok(v)) => return Ok(v),
                std::task::Poll::Ready(Err(e)) => {
                    return Err((format!("Boa Exception: {e}"), false))
                }
                std::task::Poll::Pending => {
                    let elapsed = started.elapsed();
                    if elapsed > ceiling {
                        // Dropping the future abandons the evaluation's frames.
                        return Err((
                            format!(
                                "script module call took {} ms, over its {} ms ceiling",
                                elapsed.as_millis(),
                                ceiling.as_millis()
                            ),
                            true,
                        ));
                    }
                }
            }
        }
    }

    fn apply_limits(context: &mut Context, spec: &ModuleSpec) {
        let l = context.runtime_limits_mut();
        l.set_loop_iteration_limit(spec.limits.loop_iterations);
        l.set_recursion_limit(spec.limits.recursion);
        l.set_stack_size_limit(spec.limits.stack_slots);
    }

    fn to_js(arg: ModuleArg, context: &mut Context) -> JsResult<JsValue> {
        Ok(match arg {
            ModuleArg::Undefined => JsValue::undefined(),
            ModuleArg::Bool(b) => JsValue::new(b),
            ModuleArg::Number(n) => JsValue::new(n),
            ModuleArg::String(s) => JsString::from(s.as_str()).into(),
            ModuleArg::Bytes(bytes) => {
                let mut aligned = AlignedVec::with_capacity(64, bytes.len());
                aligned.extend_from_slice(&bytes);
                let buffer = JsArrayBuffer::from_byte_block(aligned, context)?;
                JsUint8Array::from_array_buffer(buffer, context)?.into()
            }
            ModuleArg::Json(json) => {
                let parse = context
                    .global_object()
                    .get(js_string!("JSON"), context)?
                    .as_object()
                    .ok_or_else(|| JsNativeError::typ().with_message("JSON is missing"))?
                    .get(js_string!("parse"), context)?;
                let parse = parse
                    .as_callable()
                    .ok_or_else(|| JsNativeError::typ().with_message("JSON.parse is missing"))?;
                parse.call(
                    &JsValue::undefined(),
                    &[JsString::from(json.as_str()).into()],
                    context,
                )?
            }
        })
    }

    /// A promise's settled value (the jobs have run), its rejection as an
    /// error, or an error if it is still pending; any other value as is.
    fn settle(value: JsValue, _context: &mut Context) -> JsResult<JsValue> {
        let Some(promise) = value.as_object().and_then(|o| JsPromise::from_object(o.clone()).ok())
        else {
            return Ok(value);
        };
        match promise.state() {
            PromiseState::Fulfilled(v) => Ok(v),
            PromiseState::Rejected(e) => Err(JsError::from_opaque(e)),
            PromiseState::Pending => Err(JsNativeError::typ()
                .with_message("script module call returned a promise that never settled")
                .into()),
        }
    }

    fn from_js(value: &JsValue, context: &mut Context) -> JsResult<ModuleValue> {
        if value.is_null_or_undefined() {
            return Ok(ModuleValue::Undefined);
        }
        if let Some(b) = value.as_boolean() {
            return Ok(ModuleValue::Bool(b));
        }
        if let Some(n) = value.as_number() {
            return Ok(ModuleValue::Number(n));
        }
        if let Some(s) = value.as_string() {
            return Ok(ModuleValue::String(s.to_std_string_escaped()));
        }
        if let Some(object) = value.as_object() {
            if let Ok(array) = JsTypedArray::from_object(object.clone()) {
                let buffer = array.buffer(context)?;
                let offset = array.byte_offset(context)?;
                let len = array.byte_length(context)?;
                if let Some(buffer) =
                    buffer.as_object().and_then(|o| JsArrayBuffer::from_object(o).ok())
                {
                    let data = buffer.data().map(|d| d.to_vec()).unwrap_or_default();
                    let end = offset.saturating_add(len).min(data.len());
                    return Ok(ModuleValue::Bytes(data[offset.min(end)..end].to_vec()));
                }
            }
            if let Ok(buffer) = JsArrayBuffer::from_object(object.clone()) {
                return Ok(ModuleValue::Bytes(
                    buffer.data().map(|d| d.to_vec()).unwrap_or_default(),
                ));
            }
        }
        let json = value.to_json(context)?;
        Ok(ModuleValue::Json(json.map(|j| j.to_string()).unwrap_or_else(|| "null".to_string())))
    }

    impl Worker {
        fn run(mut self, jobs: mpsc::Receiver<Job>) {
            crate::boa_runtime::disable_android_heap_pointer_tagging_for_nan_boxing();
            while let Ok(job) = jobs.recv() {
                match job {
                    Job::Forget(name) => {
                        self.modules.remove(&name);
                        script_host_2d::clear_module_scenes(&name);
                    }
                    Job::Call { spec, function_path, args, reply } => {
                        let outcome =
                            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                self.call(&spec, &function_path, args)
                            }));
                        ACTIVE.with(|a| *a.borrow_mut() = None);
                        let result = outcome.unwrap_or_else(|payload| {
                            // The context may be in any state: retire it.
                            self.drop_engine();
                            Err(crate::boa_runtime::panic_message(payload))
                        });
                        let _ = reply.send(result);
                    }
                }
            }
            self.drop_engine();
        }

        /// Drops the modules' realms, then the context.
        fn drop_engine(&mut self) {
            script_host_2d::clear_all_scenes();
            self.modules.clear();
            self.context = None;
        }

        fn context(&mut self) -> Result<&mut Context, String> {
            if self.context.is_none() {
                let context = Context::builder()
                    .host_hooks(std::rc::Rc::new(PackageHostHooks))
                    .build()
                    .map_err(|e| format!("could not create the package script context: {e}"))?;
                self.context = Some(context);
            }
            self.context.as_mut().ok_or_else(|| "package context missing".to_string())
        }

        /// The module's realm, loading it (host API, kernels, sources) first
        /// if it is not loaded or its spec changed.
        fn realm_for(&mut self, spec: &Arc<ModuleSpec>) -> Result<Realm, String> {
            if let Some(loaded) = self.modules.get(&spec.name) {
                if Arc::ptr_eq(&loaded.spec, spec) || *loaded.spec == **spec {
                    return Ok(loaded.realm.clone());
                }
            }
            self.modules.remove(&spec.name);
            script_host_2d::clear_module_scenes(&spec.name);
            let context = self.context()?;
            let realm = context.create_realm().map_err(|e| format!("module realm: {e}"))?;
            let previous = context.enter_realm(realm.clone());
            let loaded = Self::load(context, spec);
            context.enter_realm(previous);
            match loaded {
                Ok(()) => {
                    self.modules.insert(
                        spec.name.clone(),
                        Loaded { realm: realm.clone(), spec: Arc::clone(spec) },
                    );
                    Ok(realm)
                }
                Err((message, poisoned)) => {
                    if poisoned {
                        self.drop_engine();
                    }
                    Err(format!("loading script module {:?}: {message}", spec.name))
                }
            }
        }

        /// Loads `spec` into the current realm.
        fn load(context: &mut Context, spec: &ModuleSpec) -> Result<(), (String, bool)> {
            install_host_api(context).map_err(|e| (e, false))?;
            for extension in &spec.kernel_extensions {
                crate::script_kernels::bind(extension, context, charge).map_err(|e| (e, false))?;
            }
            apply_limits(context, spec);
            let started = Instant::now();
            let ceiling = Duration::from_millis(spec.limits.load_ceiling_ms);
            ACTIVE.with(|a| {
                *a.borrow_mut() = Some(ActiveCall {
                    module: spec.name.clone(),
                    work_units: 0,
                    started,
                    ceiling,
                    poisoned: false,
                    eval_depth: 0,
                });
            });
            for source in &spec.sources {
                eval_budgeted(context, source, started, ceiling).map_err(|(m, p)| {
                    let any_poisoned =
                        p || ACTIVE.with(|a| a.borrow().as_ref().is_some_and(|c| c.poisoned));
                    (m, any_poisoned)
                })?;
                let _ = context.run_jobs();
                if ACTIVE.with(|a| a.borrow().as_ref().is_some_and(|c| c.poisoned)) {
                    return Err((
                        format!("module {:?} exceeded its load ceiling", spec.name),
                        true,
                    ));
                }
            }
            Ok(())
        }

        fn call(
            &mut self,
            spec: &Arc<ModuleSpec>,
            function_path: &str,
            args: Vec<ModuleArg>,
        ) -> Result<ModuleValue, String> {
            let realm = self.realm_for(spec)?;
            // The ceiling covers the call itself, not any one-time module load before it.
            let started = Instant::now();
            let ceiling = Duration::from_millis(spec.limits.call_ceiling_ms);
            ACTIVE.with(|a| {
                *a.borrow_mut() = Some(ActiveCall {
                    module: spec.name.clone(),
                    work_units: 0,
                    started,
                    ceiling,
                    poisoned: false,
                    eval_depth: 0,
                })
            });
            let context = self.context()?;
            let previous = context.enter_realm(realm);
            apply_limits(context, spec);
            let outcome = Self::invoke(context, started, ceiling, function_path, args);
            context.enter_realm(previous);
            let active_poisoned = ACTIVE.with(|a| a.borrow().as_ref().is_some_and(|c| c.poisoned));
            match outcome {
                Ok(value) => {
                    if active_poisoned {
                        self.drop_engine();
                    }
                    Ok(value)
                }
                Err((message, poisoned)) => {
                    if poisoned || active_poisoned {
                        self.drop_engine();
                    }
                    Err(message)
                }
            }
        }

        fn invoke(
            context: &mut Context,
            started: Instant,
            ceiling: Duration,
            function_path: &str,
            args: Vec<ModuleArg>,
        ) -> Result<ModuleValue, (String, bool)> {
            let mut values = Vec::with_capacity(args.len());
            for arg in args {
                values
                    .push(to_js(arg, context).map_err(|e| (format!("Boa Exception: {e}"), false))?);
            }
            let array = boa_engine::object::builtins::JsArray::from_iter(values, context);
            // A fresh, non-enumerable global per call, removed afterwards.
            context
                .register_global_property(
                    js_string!("__aether_call_args__"),
                    array,
                    Attribute::CONFIGURABLE,
                )
                .map_err(|e| (format!("Boa Exception: {e}"), false))?;
            let source = format!("{function_path}(...globalThis.__aether_call_args__)");
            let result = eval_budgeted(context, &source, started, ceiling);
            let value = match result {
                Ok(v) => {
                    let _ = context.run_jobs();
                    settle(v, context)
                        .and_then(|v| from_js(&v, context))
                        .map_err(|e| (format!("Boa Exception: {e}"), false))
                }
                Err(e) => Err(e),
            };
            let active_poisoned = ACTIVE.with(|a| a.borrow().as_ref().is_some_and(|c| c.poisoned));
            if !matches!(&value, Err((_, true))) && !active_poisoned {
                let _ = context
                    .global_object()
                    .delete_property_or_throw(js_string!("__aether_call_args__"), context);
            }
            value
        }
    }
}

#[cfg(not(feature = "boa_scripting"))]
mod worker {
    use super::{ModuleArg, ModuleSpec, ModuleValue};

    pub(super) fn call(
        _spec: std::sync::Arc<ModuleSpec>,
        _function_path: String,
        _args: Vec<ModuleArg>,
    ) -> Result<ModuleValue, String> {
        Err("script modules need the scripting build of the Aether core".to_string())
    }

    pub(super) fn forget(_name: &str) {}
}

#[cfg(feature = "boa_scripting")]
#[path = "script_host_2d.rs"]
mod script_host_2d;

#[cfg(test)]
#[path = "script_modules_tests.rs"]
mod tests;
