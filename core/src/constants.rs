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

//! Centralized SRE Resilience and Security Guardrails for Core Scripting & Runtimes.

/// Wall-clock ceiling for a single script invocation (50 milliseconds).
///
/// Enforced at every JS→Rust boundary crossing (see
/// `boa_runtime::check_script_budget`) and re-checked once evaluation returns.
/// It is **not** preemptive: Boa 0.21 exposes no opcode-level interrupt, so a
/// pure-JS loop that never calls into the host is bounded by
/// [`SECURITY_SCRIPT_MAX_LOOP_ITERATIONS`] (or its `_TRUSTED` variant), not by
/// this.
pub const SECURITY_SCRIPT_EXECUTION_CEILING_MS: u64 = 50;

/// Wall-clock ceiling for one-time loading of a trusted screen `script_module`
/// or JS bundle (2 seconds). Parsing and initializing a bundled screen module
/// up to [`SECURITY_SCRIPT_MAX_SOURCE_BYTES`] (1 MiB) happens once per realm
/// and can take several hundred milliseconds in Boa on mobile CPUs, well above
/// the per-event handler ceiling ([`SECURITY_SCRIPT_EXECUTION_CEILING_MS`]).
pub const SECURITY_SCRIPT_MODULE_LOAD_CEILING_MS: u64 = 2_000;

/// Wall-clock ceiling for one-time loading of an untrusted screen
/// `script_module` (500 milliseconds).
pub const SECURITY_SCRIPT_MODULE_LOAD_CEILING_UNTRUSTED_MS: u64 = 500;

/// Maximum loop iterations per call frame, via Boa's `loop_iteration_limit`.
///
/// Boa counts on the frame, not on the loop: every loop in one function call
/// (sibling or nested) draws on the same budget, and calling a function
/// starts a fresh count.
///
/// Previously named `SECURITY_SCRIPT_INTERRUPT_CHECK_OPCODES` and documented as
/// an "opcode check interval before verifying execution deadline". No such
/// deadline check existed, and the value was always passed to
/// `RuntimeLimits::set_loop_iteration_limit`. The name now matches the effect.
pub const SECURITY_SCRIPT_MAX_LOOP_ITERATIONS: u64 = 10_000;

/// [`SECURITY_SCRIPT_MAX_LOOP_ITERATIONS`] for the app's own scripts.
///
/// A runaway loop should reach this before the 250 ms watchdog fires
/// ([`SECURITY_SCRIPT_WATCHDOG_MULTIPLIER`]): the limit ends the script with an
/// error, the watchdog shuts its namespace down for good. An optimized desktop
/// build takes 0.2 to 1.5 microseconds per iteration of ordinary code, so 38 ms
/// here, and a phone several times that. A loop with heavy calls in it
/// (`JSON.stringify` takes about 7 microseconds) can still lose the race.
pub const SECURITY_SCRIPT_MAX_LOOP_ITERATIONS_TRUSTED: u64 = 25_000;

/// Maximum recursion depth allowed in ECMAScript execution (64 frames).
pub const SECURITY_SCRIPT_MAX_RECURSION_DEPTH: usize = 64;

/// Maximum size of a single `ArrayBuffer`/`TypedArray` allocation (16 MiB).
///
/// Enforced through `HostHooks::max_buffer_size`, whose Boa default is 1.5 GiB
/// -- a browser-scale number that is meaningless on a phone.
///
/// This is a **per-buffer** cap, not a total-heap cap. Boa 0.21 has no
/// total-heap accounting, so strings, objects, and arrays are bounded only
/// indirectly, by the source-size, loop-iteration, recursion, and native
/// work-unit limits. Previously named `SECURITY_SCRIPT_MAX_HEAP_BYTES`, which
/// promised an enforcement the engine cannot provide -- and which nothing read.
pub const SECURITY_SCRIPT_MAX_BUFFER_BYTES: usize = 16 * 1024 * 1024;

/// [`SECURITY_SCRIPT_MAX_BUFFER_BYTES`] for an untrusted script (4 MiB).
pub const SECURITY_SCRIPT_MAX_BUFFER_BYTES_UNTRUSTED: usize = 4 * 1024 * 1024;

/// Maximum script payload length (1 MB).
pub const SECURITY_SCRIPT_MAX_SOURCE_BYTES: usize = 1024 * 1024;

/// Maximum number of plugin calls permitted in a single script evaluation batch.
pub const SECURITY_MAX_PLUGIN_CALLS_PER_BATCH: usize = 64;

/// Cumulative cost ceiling for native (Rust) work in a single script invocation.
///
/// Each JS→Rust crossing charges a cost: 1 for the cheap host callbacks,
/// size-proportional for future stdlib kernels that do real work on behalf of a
/// script. The counter lives in `boa_runtime::ActiveState`, which is rebuilt per
/// invocation, so the budget resets on every call.
///
/// Storing it on the Boa `Context` instead would be a bug: `BOA_CONTEXT` is a
/// persistent per-thread `thread_local!` reused across every script on that
/// thread, so a context-resident counter would permanently exhaust itself after
/// enough user interactions and then fail every subsequent script.
pub const SECURITY_SCRIPT_MAX_NATIVE_WORK_UNITS: u64 = 1_000_000;

/// Maximum incoming `UIScreen` protobuf wire payload size (4 MiB).
pub const SECURITY_MAX_LAYOUT_PROTO_BYTES: usize = 4 * 1024 * 1024;

/// Default byte budget for `PreDerivedLayoutCache` on mobile clients (2 MiB).
pub const DEFAULT_PRE_DERIVED_CACHE_MAX_BYTES: usize = 2 * 1024 * 1024;

/// Default byte budget for `GLOBAL_ENTITY_ARENA` (4 MiB).
pub const DEFAULT_ENTITY_ARENA_MAX_BYTES: usize = 4 * 1024 * 1024;

/// Maximum number of mutation rollback frames retained in `EntityArena`.
pub const MAX_ENTITY_ROLLBACK_FRAMES: usize = 16;

/// Maximum number of dotted state paths a `StateStore` watches for per-field
/// invalidation (`StateStore::watch_path`). Past it, an expression that reads
/// into a structured value subscribes to the whole key, as before.
pub const MAX_WATCHED_STATE_PATHS: usize = 8192;

/// Sliding expiration window for rollback frames in `EntityArena` (30 seconds).
pub const ENTITY_ROLLBACK_TTL_MS: u64 = 30_000;

/// Script invocations between sweeps of the engine's memory. A sweep drops the
/// engine and builds a new one, or, while a script waits for a callback or
/// holds a mounted screen module, keeps those realms and collects garbage.
pub const BOA_GC_SWEEP_INTERVAL: u64 = 100;

/// Most realms a sweep keeps because a script in them waits for a callback or
/// holds a mounted screen module. Trusted routes share one; each untrusted
/// route and MCP App has its own.
pub const BOA_MAX_WAITING_REALMS: usize = 8;

/// Invocations ending in an uncatchable error (Boa's loop, recursion, or
/// stack limits) after which the engine is rebuilt. Boa 0.21 leaks roughly
/// 40 stack slots per such error, so 16 keeps the leak well inside
/// `SECURITY_CANVAS_MAX_STACK_SLOTS`.
pub const BOA_UNCATCHABLE_ABORT_RECYCLE: u32 = 16;

/// Largest single value a script may write through `setState` or
/// `Aether.storage.setItem` (256 KiB). Larger writes are rejected, not
/// truncated, so a script cannot silently persist a corrupted prefix.
pub const SECURITY_SCRIPT_MAX_VALUE_BYTES: usize = 256 * 1024;

/// Most host events a store holds until a script listens for their type.
pub const SECURITY_MAX_HOST_EVENTS_HELD: usize = 64;

/// Most bytes those events may take together (1 MiB).
pub const SECURITY_MAX_HOST_EVENTS_HELD_BYTES: usize = 1024 * 1024;

/// How deeply a host event's payload may nest, as `Aether.host` arguments.
pub const SECURITY_MAX_HOST_EVENT_DEPTH: usize = 16;

/// Maximum UTF-8 byte length of a `host.invoke` `function_id`.
pub const SECURITY_MAX_HOST_FUNCTION_ID_BYTES: usize = 256;

/// Upper bound on per-request `http.fetch` `timeoutMs` (5 minutes).
pub const SECURITY_SCRIPT_MAX_FETCH_TIMEOUT_MS: u32 = 300_000;

/// Maximum UTF-8 byte length of an `http.fetch` / `http.abort` `request_id`.
pub const SECURITY_MAX_FETCH_REQUEST_ID_BYTES: usize = 128;

/// Maximum number of response headers accepted on a single `http.fetch` reply.
pub const SECURITY_MAX_FETCH_RESPONSE_HEADERS: usize = 128;

/// Maximum total UTF-8 bytes (sum of names and values) across `http.fetch` response headers.
pub const SECURITY_MAX_FETCH_RESPONSE_HEADER_BYTES: usize = 32 * 1024;
/// Maximum UTF-8 byte length of a same-route `Aether.router` location `pathname` string.
pub const SECURITY_MAX_LOCATION_PATHNAME_BYTES: usize = 16 * 1024;
/// Maximum UTF-8 byte length of a same-route `Aether.router` location `search` string.
pub const SECURITY_MAX_LOCATION_SEARCH_BYTES: usize = 64 * 1024;
/// Maximum UTF-8 byte length of a same-route `Aether.router` location `hash` string.
pub const SECURITY_MAX_LOCATION_HASH_BYTES: usize = 64 * 1024;
/// Maximum UTF-8 byte length of a same-route `Aether.router` location `title` string.
pub const SECURITY_MAX_LOCATION_TITLE_BYTES: usize = 4 * 1024;
/// Maximum UTF-8 byte length of a `router.locationSubscribe` subscription identifier.
pub const SECURITY_MAX_LOCATION_SUBSCRIPTION_ID_BYTES: usize = 128;
/// Maximum per-route in-memory same-route location stack depth.
pub const SECURITY_MAX_LOCATION_STACK_DEPTH: usize = 200;
/// Maximum byte length of an `Aether.secureStorage` key (`^[A-Za-z0-9._-]{1,64}$`).
pub const SECURITY_MAX_SECURE_STORAGE_KEY_BYTES: usize = 64;
/// Maximum UTF-8 byte length of an `Aether.secureStorage` secret value (16 KiB).
pub const SECURITY_MAX_SECURE_STORAGE_VALUE_BYTES: usize = 16 * 1024;
/// Maximum number of exact hostnames in `Aether.secureStorage.set(..., { allowedHosts })`.
pub const SECURITY_MAX_SECURE_STORAGE_ALLOWED_HOSTS: usize = 32;
/// Maximum byte length of a single hostname in `allowedHosts`.
pub const SECURITY_MAX_SECURE_STORAGE_HOST_BYTES: usize = 253;
/// Maximum number of `secretHeaders` entries on a single `http.fetch` call.
pub const SECURITY_MAX_FETCH_SECRET_HEADERS: usize = 16;
/// Maximum byte length of a `secretHeaders[].headerName` token.
pub const SECURITY_MAX_FETCH_SECRET_HEADER_NAME_BYTES: usize = 128;
/// Maximum UTF-8 byte length of a `secretHeaders[].prefix` string.
pub const SECURITY_MAX_FETCH_SECRET_HEADER_PREFIX_BYTES: usize = 128;
/// Default total per-store byte budget for session-scoped opaque `BlobHandle`s (128 MiB).
pub const SECURITY_MAX_BLOB_STORE_BYTES: usize = 128 * 1024 * 1024;
/// Maximum number of live blobs retained per `StateStore`.
pub const SECURITY_MAX_BLOB_COUNT: usize = 512;
/// Default per-request response byte cap for `http.fetch(..., { responseType: 'blob' })` (32 MiB).
pub const SECURITY_DEFAULT_BLOB_FETCH_MAX_BYTES: usize = 32 * 1024 * 1024;
/// Blobs strictly larger than this threshold spill to private cache/temp files (512 KiB).
pub const SECURITY_BLOB_TEMP_FILE_THRESHOLD_BYTES: usize = 512 * 1024;
/// Maximum byte length of a sanitized `BlobHandle.mimeType`.
pub const SECURITY_MAX_BLOB_MIME_BYTES: usize = 256;
/// Maximum byte length of a sanitized `BlobHandle.name`.
pub const SECURITY_MAX_BLOB_NAME_BYTES: usize = 255;
/// Maximum number of parts in `http.fetch(..., { bodyMultipart })`.
pub const SECURITY_MAX_FETCH_MULTIPART_PARTS: usize = 64;
/// Maximum byte length of a `bodyMultipart[].name` field.
pub const SECURITY_MAX_FETCH_MULTIPART_NAME_BYTES: usize = 256;
/// Maximum number of entries in `http.fetch(..., { bodyBlobSubstitutions })`.
pub const SECURITY_MAX_FETCH_BLOB_SUBSTITUTIONS: usize = 16;
/// Maximum byte length of a `bodyBlobSubstitutions` placeholder key.
pub const SECURITY_MAX_FETCH_BLOB_SUB_KEY_BYTES: usize = 128;
/// Maximum total placeholder occurrences across a single `bodyBlobSubstitutions` template.
pub const SECURITY_MAX_FETCH_BLOB_SUB_OCCURRENCES: usize = 64;
/// Maximum total expanded request body byte length after `bodyBlobSubstitutions` (128 MiB).
pub const SECURITY_MAX_FETCH_EXPANDED_BODY_BYTES: usize = 128 * 1024 * 1024;

/// Largest console message a script may emit (1 KiB). Longer messages are
/// truncated at a character boundary before they reach the log.
pub const SECURITY_SCRIPT_MAX_CONSOLE_BYTES: usize = 1024;

/// Maximum VM value-stack depth for the script engine, via Boa's
/// `set_stack_size_limit`. Boa's default is 1024 * 1024 slots, which is far
/// more than any handler needs and enough to make a pathological script
/// allocate tens of megabytes before the recursion limit trips.
pub const SECURITY_SCRIPT_MAX_STACK_SLOTS: usize = 64 * 1024;

/// How far past `SECURITY_SCRIPT_EXECUTION_CEILING_MS` a script may run
/// before the caller gives up waiting and poisons the namespace.
///
/// Boa 0.21 has no opcode-level interrupt, so a runaway script cannot be
/// stopped; the watchdog only bounds how long the *caller* blocks and makes
/// sure the namespace that produced the runaway never runs again in this
/// process. See `boa_runtime::ScriptWorker`.
pub const SECURITY_SCRIPT_WATCHDOG_MULTIPLIER: u32 = 5;

/// Maximum number of items a repeater will expand from `<key>.length`.
///
/// `length` is state-supplied, so without a clamp a single delta could ask
/// the client to build ten million nodes.
pub const SECURITY_MAX_REPEATER_ITEMS: usize = 10_000;

/// Maximum recursion depth for any walk over a server-supplied node tree
/// (parse, splice, mutate, dependency extraction, CEL evaluation).
pub const SECURITY_MAX_TREE_DEPTH: u32 = 64;

/// Wall-clock budget for evaluating a single CEL binding (50 ms, generous
/// for a binding but far below what a hostile expression would need) and the
/// step counter that backs it up when the clock is coarse.
pub const SECURITY_AST_EVAL_DEADLINE_MS: u64 = 50;
pub const SECURITY_AST_EVAL_MAX_STEPS: u64 = 200_000;

/// Limits on the CEL `matches` built-in. `regex_lite` is backtracking-free,
/// but a large pattern still costs compile time and NFA memory, and a huge
/// haystack costs linear scan time per binding evaluation.
pub const SECURITY_REGEX_MAX_PATTERN_CHARS: usize = 256;
pub const SECURITY_REGEX_MAX_HAYSTACK_BYTES: usize = 64 * 1024;
pub const SECURITY_REGEX_SIZE_LIMIT_BYTES: usize = 64 << 10;
pub const SECURITY_REGEX_NEST_LIMIT: u32 = 32;
pub const SECURITY_REGEX_CACHE_ENTRIES: usize = 64;

/// Largest single entity or state-delta payload the entity arena accepts
/// (1 MiB), and the ceiling on any TTL / max-age the client will honour
/// (one year, in seconds).
pub const SECURITY_MAX_ENTITY_PAYLOAD_BYTES: usize = 1024 * 1024;
pub const SECURITY_MAX_TTL_SECS: i64 = 365 * 24 * 60 * 60;

// -----------------------------------------------------------------------------
// 120Hz Canvas 2D & Vector Animation Guardrails
// -----------------------------------------------------------------------------

/// Size of the pre-allocated per-canvas `Float64Array` scratch buffer (`ctx.scratch`)
/// exposed to `draw_fn` for frame-to-frame simulation state (16 KiB = 2,048 `f64` slots).
/// Defined as a single named constant so it is easy to find and adjust later.
pub const CANVAS_SCRATCH_BYTES: usize = 16 * 1024;

/// Wall-clock ceiling for a single 120Hz canvas `draw_fn` tick (4 milliseconds).
/// Applies to draws the UI thread waits for: static canvases, and every canvas
/// on the web. Animating canvases on Android and iOS, whose ticks are
/// pipelined, get `SECURITY_CANVAS_PIPELINED_CPU_BUDGET_MS` instead.
pub const SECURITY_CANVAS_EXECUTION_CEILING_MS: u64 = 4;

/// Script-thread CPU time an animating (pipelined) mobile canvas tick may use:
/// one 60 Hz frame. Nobody waits on a pipelined tick, so a draw slower than a
/// 120 Hz frame isn't stopped: the canvas just presents new frames less often
/// (it drops frames), down to about 60 fps at this budget. Thread CPU time,
/// not wall time, so a draw preempted by the OS isn't charged for time it
/// didn't run. (8 ms was too tight: the synthetic `stress_canvas` scene takes
/// 8-9 ms on a Pixel 8 and never produced a frame.)
pub const SECURITY_CANVAS_PIPELINED_CPU_BUDGET_MS: u64 = 16;

/// Wall-clock backstop for a pipelined canvas tick, however little CPU it got.
pub const SECURITY_CANVAS_PIPELINED_WALL_CEILING_MS: u64 = 64;

/// Tick rate of a canvas whose `target_fps` is 0 (unset).
pub const CANVAS_DEFAULT_TARGET_FPS: i32 = 120;

/// A pipelined mobile canvas whose draws take more than this fraction of its
/// current frame interval for `CANVAS_RATE_STEP_DOWN_TICKS` ticks in a row
/// halves its tick rate (120 -> 60 -> 30 fps at the default `target_fps`).
pub const CANVAS_RATE_STEP_DOWN_FRACTION: f64 = 0.7;

/// Below full rate a canvas steps down again only if its draws take more than
/// this fraction of the (longer) interval: they still fit, and draw times
/// measured at a lower rate overstate the cost (see `CANVAS_RATE_PROBE_MIN_MS`).
/// At 0.7, `stress_canvas` on a Pixel 8 (9.5 ms at 120 fps, 13 ms at 60) fell
/// to 30 fps.
pub const CANVAS_RATE_STEP_DOWN_FRACTION_REDUCED: f64 = 0.9;

/// Consecutive slow ticks before a canvas steps its tick rate down.
pub const CANVAS_RATE_STEP_DOWN_TICKS: u32 = 8;

/// A stepped-down canvas steps back up once its smoothed draw time has stayed
/// under this fraction of the faster rate's interval for
/// `CANVAS_RATE_STEP_UP_MS`. (0.35 was too strict on a Pixel 8: one p99 spike
/// in the smoothed time reset the streak, so `wave_canvas` never got back to
/// 120 fps.)
pub const CANVAS_RATE_STEP_UP_FRACTION: f64 = 0.5;

/// How long draws must stay fast before a canvas steps its rate back up.
pub const CANVAS_RATE_STEP_UP_MS: u64 = 2_000;

/// A stepped-down canvas also tries the faster rate again this long after its
/// last rate change, even if its draws look too slow for it. Draw times
/// measured at the lower rate overstate the cost: the script thread idles
/// longer between ticks, so the CPU clocks it down (on a Pixel 8,
/// `stress_canvas` took 9.5 ms per draw at full rate and 15 ms once stepped
/// down; unboosted `wave_canvas`, 6 ms and 9.5 ms). A probe that fails
/// steps back down after `CANVAS_RATE_STEP_DOWN_TICKS` and doubles the wait,
/// up to `CANVAS_RATE_PROBE_MAX_MS`.
pub const CANVAS_RATE_PROBE_MIN_MS: u64 = 2_000;

/// The longest wait between probes of a canvas that can't sustain the faster
/// rate.
pub const CANVAS_RATE_PROBE_MAX_MS: u64 = 16_000;

/// The lowest rate a canvas steps down to, as a divisor of `target_fps`
/// (4: 30 fps at 120). There is no pause: the pipelined CPU budget already
/// bounds what a slow draw costs.
pub const CANVAS_RATE_MAX_DIVISOR: u32 = 4;

/// Maximum loop iterations permitted inside a single canvas `draw_fn` tick.
pub const SECURITY_CANVAS_MAX_LOOP_ITERATIONS: u64 = 4_096;

/// Maximum recursion depth permitted inside a single canvas `draw_fn` tick.
pub const SECURITY_CANVAS_MAX_RECURSION_DEPTH: usize = 16;

/// Maximum VM stack slots permitted inside a single canvas `draw_fn` tick.
pub const SECURITY_CANVAS_MAX_STACK_SLOTS: usize = 4_096;

/// Maximum native work units permitted inside a single canvas `draw_fn` tick.
pub const SECURITY_CANVAS_MAX_NATIVE_WORK_UNITS: u64 = 100_000;

/// Maximum number of `AE2D` opcodes permitted in a single frame's display list.
pub const SECURITY_CANVAS_MAX_COMMANDS: u32 = 4_096;

/// Maximum byte size of a single frame's `AE2D` display list (64 KiB).
pub const SECURITY_CANVAS_MAX_BYTES: usize = 64 * 1024;

/// Maximum raster cost of one `AE2D` display list: 1 per command, plus 3 per
/// arc, 1 per glyph and 1 per gradient stop (`canvas2d::ListLimits`). Cost
/// never exceeds bytes, so this equals the byte cap and only tightens it for
/// a client that encodes more compactly (the web's string table).
pub const SECURITY_CANVAS_MAX_COST: u64 = 64 * 1024;

/// Most `AE2D` lists one retained scene (an `<svg>`) splits into. Each list
/// keeps the per-list caps above; a scene that needs more is truncated, with
/// `AE2D_FLAG_FRAME_TRUNCATED` on its last list and a warning.
pub const SECURITY_SVG_MAX_SCENE_CHUNKS: usize = 64;

/// [`SECURITY_SVG_MAX_SCENE_CHUNKS`] on an untrusted route.
pub const SECURITY_SVG_MAX_SCENE_CHUNKS_UNTRUSTED: usize = 24;

/// Most raster cost one retained scene may total across its lists.
pub const SECURITY_SVG_MAX_SCENE_COST: u64 = 2_000_000;

/// Maximum entries in the per-process LRU cache for `ctx.measureText(text)`.
pub const CANVAS_TEXT_METRICS_CACHE_ENTRIES: usize = 4_096;

/// Maximum uncached platform font-measurement callouts permitted in a single
/// canvas frame before falling back to the approximate width table.
pub const CANVAS_TEXT_MEASURE_MAX_MISSES_PER_FRAME: u32 = 32;

/// Maximum `<animate>` / `<animateTransform>` elements evaluated in one `<svg>`
/// frame; further animations are ignored (their attributes keep base values).
pub const SECURITY_SVG_MAX_ANIMATIONS: usize = 256;

/// Maximum `<g>` / `<svg>` nesting depth compiled into an `AE2D` display list.
pub const SECURITY_SVG_MAX_DEPTH: usize = 32;

/// Maximum `ctx.createLinearGradient` / `ctx.createRadialGradient` objects per
/// canvas frame.
pub const SECURITY_CANVAS_MAX_GRADIENTS: usize = 256;

/// Maximum `ctx.setLineDash` entries kept (after an odd list is doubled, as
/// the canvas spec does). The web runtime mirrors this (constants.ts).
pub const CANVAS_MAX_DASH_ENTRIES: usize = 16;

/// Maximum color stops kept per canvas gradient; later stops are dropped. The
/// web runtime mirrors this (constants.ts).
pub const CANVAS_MAX_GRADIENT_STOPS: usize = 32;

/// Maximum nested `ctx.save()` depth per canvas frame. Deeper saves (and their
/// matching restores) are dropped rather than emitted, so decoders never see
/// an unbalanced `RESTORE`.
pub const SECURITY_CANVAS_MAX_SAVE_DEPTH: usize = 64;

/// How long after the most recent canvas tick an "animating" canvas keeps
/// deferring the periodic `BOA_GC_SWEEP_INTERVAL` engine reset. A renderer that
/// leaks its animating registration (never calls `set_canvas_animating(false)`)
/// therefore cannot suppress sweeps forever once its ticks stop.
pub const CANVAS_GC_DEFER_LEASE_MS: u64 = 2_000;

// ---------------------------------------------------------------------------
// Package script modules (`script_modules.rs`): JS that native view packages
// run in Aether's Boa, on their own worker thread and context.
// ---------------------------------------------------------------------------

/// Native stack of the package worker thread. three-live's
/// `engine-requirements.json` asks for 8 MiB (`threading.minNativeStackBytes`);
/// Darwin's 512 KiB default is too small for Boa's parser in debug builds.
pub const PACKAGE_WORKER_STACK_BYTES: usize = 8 * 1024 * 1024;

/// Most loop iterations per frame a module may declare (`limits.loopIterations`).
pub const SECURITY_PACKAGE_MAX_LOOP_ITERATIONS: u64 = 1_000_000;
/// Most recursion depth a module may declare.
pub const SECURITY_PACKAGE_MAX_RECURSION_DEPTH: usize = 512;
/// Most VM stack slots a module may declare.
pub const SECURITY_PACKAGE_MAX_STACK_SLOTS: usize = 1_048_576;
/// Longest wall-clock time one module call may declare. Calls are preempted
/// at instruction-budget yields (`Script::evaluate_async_with_budget`).
pub const SECURITY_PACKAGE_MAX_CALL_CEILING_MS: u64 = 5_000;
/// Longest wall-clock time loading a module's sources may declare. A
/// three-live compiler bundle loads in about 0.5 s on a workstation.
pub const SECURITY_PACKAGE_MAX_LOAD_CEILING_MS: u64 = 15_000;
/// Most source bytes per module (all of its sources together).
pub const SECURITY_PACKAGE_MAX_SOURCE_BYTES: usize = 4 * 1024 * 1024;
/// Most modules registered at once.
pub const SECURITY_PACKAGE_MAX_MODULES: usize = 32;
/// Most argument bytes per call (strings and byte arrays together).
pub const SECURITY_PACKAGE_MAX_ARG_BYTES: usize = 16 * 1024 * 1024;
/// Native work units one call may charge (`__aether_host__.charge`, kernels).
pub const SECURITY_PACKAGE_MAX_NATIVE_WORK_UNITS: u64 = 100_000_000;
/// VM instructions between deadline checks of a budgeted evaluation.
pub const PACKAGE_BUDGET_INTERRUPT_OPCODES: u32 = 10_000;

/// Limits for a module that declares none: generous next to an event script,
/// far below the caps.
pub const PACKAGE_DEFAULT_LOOP_ITERATIONS: u64 = 100_000;
pub const PACKAGE_DEFAULT_RECURSION_DEPTH: usize = 128;
pub const PACKAGE_DEFAULT_STACK_SLOTS: usize = 262_144;
pub const PACKAGE_DEFAULT_CALL_CEILING_MS: u64 = 250;
pub const PACKAGE_DEFAULT_LOAD_CEILING_MS: u64 = 5_000;
