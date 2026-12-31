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

//! Dedicated script worker thread, realm isolation, canvas frame pacing, and ADPF hints.

#![allow(dead_code)]
use super::*;

// ---------------------------------------------------------------------------
// Script worker
// ---------------------------------------------------------------------------

/// What a job produced: the script's string result, the plugin calls it
/// queued, and whether it read or wrote any state/entity/storage key.
#[cfg(feature = "boa_scripting")]
pub(crate) type RunOutcome = Result<(String, Vec<PluginCall>, bool), String>;

#[cfg(feature = "boa_scripting")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScriptExecutionKind {
    /// Standard event handler or inline script (normal handler ceiling).
    Normal,
    /// Shared JS bundle (`load_js_bundle`, canvas fallback `execute_module`):
    /// evaluates top-level with the module-load ceiling without modifying the
    /// realm's cached screen `script_module`.
    Bundle,
    /// Ensures a screen's companion `script_module` is evaluated once per
    /// `(store_id, module_epoch, fingerprint)` in the target realm.
    EnsureScreenModule,
    /// Evaluates a screen's `script_module` on first sight (module-load
    /// ceiling), then invokes only `Aether.helpers.__ae_derive()` (normal
    /// handler ceiling) on subsequent derivations.
    DeriveScreenModule,
}

/// Strong 128-bit content fingerprint (length + FNV-1a 64 + SipHash 64) used
/// to identify a screen's `script_module` without storing a copy of the source.
#[cfg(feature = "boa_scripting")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ScriptFingerprint {
    len: usize,
    fnv: u64,
    sip: u64,
}

#[cfg(feature = "boa_scripting")]
impl ScriptFingerprint {
    pub(crate) fn of(script: &str) -> Self {
        use std::hash::{Hash, Hasher};
        let bytes = script.as_bytes();
        let fnv = aether_common::fnv1a_64(bytes);
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        bytes.hash(&mut hasher);
        Self { len: bytes.len(), fnv, sip: hasher.finish() }
    }
}

/// Metadata for the screen `script_module` currently loaded in a [`RealmSlot`].
#[cfg(feature = "boa_scripting")]
pub(crate) struct LoadedScreenModule {
    pub(crate) store_id: u64,
    /// Snapshot of `StateStore::module_epoch` when the module loaded, so
    /// re-applying a layout or calling `reset_route_state` cleanly
    /// re-initializes module closure state.
    pub(crate) module_epoch: u64,
    /// Weak handle to the owning `StateStore` so sweeps only preserve this
    /// realm while the mounted screen's store is still alive.
    pub(crate) store: std::sync::Weak<StateStore>,
    pub(crate) fingerprint: ScriptFingerprint,
    pub(crate) has_derive_helper: bool,
    pub(crate) touched_state_on_load: bool,
}

#[cfg(feature = "boa_scripting")]
pub(crate) struct RunRequest {
    pub(crate) script: String,
    pub(crate) state_store: Arc<StateStore>,
    pub(crate) layout_cache: Option<Arc<LayoutCache>>,
    pub(crate) namespace: String,
    pub(crate) wrap: bool,
    pub(crate) is_trusted: bool,
    pub(crate) allowed_rpc: Vec<String>,
    /// JavaScript declarations run inside the wrapper before `script` (the dispatching action's
    /// row variables, `const track = {...};`). Empty for most runs.
    pub(crate) prelude: String,
    pub(crate) kind: ScriptExecutionKind,
}

#[cfg(feature = "boa_scripting")]
pub(crate) struct CanvasDrawRequest {
    pub(crate) canvas_id: String,
    pub(crate) draw_fn: String,
    pub(crate) state_store: Arc<StateStore>,
    pub(crate) layout_cache: Option<Arc<LayoutCache>>,
    pub(crate) namespace: String,
    pub(crate) is_trusted: bool,
    pub(crate) t: f64,
    pub(crate) dt: f64,
    pub(crate) width: f64,
    pub(crate) height: f64,
    pub(crate) dpr: f64,
    pub(crate) pointer_x: f64,
    pub(crate) pointer_y: f64,
    pub(crate) pointer_down: bool,
    pub(crate) pointer_vx: f64,
    pub(crate) pointer_vy: f64,
    /// This canvas's `CANVAS_IN_FLIGHT` claim; released after the frame is
    /// published, or when the job is dropped unrun.
    pub(crate) in_flight: Option<CanvasInFlight>,
    /// An animating canvas: the tick runs under `pipelined_canvas_budget`
    /// rather than `canvas_ceiling_ms`. Set for every tick of such a canvas,
    /// its synchronous first frame included, so a draw that fits doesn't
    /// fail only on the first frame.
    pub(crate) pipelined: bool,
}

#[cfg(feature = "boa_scripting")]
pub(crate) struct CallbackRequest {
    pub(crate) result: PluginResult,
    pub(crate) state_store: Arc<StateStore>,
    pub(crate) layout_cache: Option<Arc<LayoutCache>>,
}

#[cfg(feature = "boa_scripting")]
pub(crate) enum Reply {
    /// The worker has finished setting up and is about to evaluate the
    /// script. The watchdog clock starts here, so realm construction and
    /// queueing behind other jobs are not charged to this script.
    Started,
    /// Like `Started`, with an explicit execution ceiling in milliseconds
    /// (used for one-time screen module / JS bundle loads).
    StartedWithCeiling(u64),
    Done(RunOutcome),
    CanvasDone(Result<Vec<u8>, String>),
}

#[cfg(feature = "boa_scripting")]
pub(crate) enum Job {
    Run(RunRequest, std::sync::mpsc::Sender<Reply>),
    CanvasTick(CanvasDrawRequest, std::sync::mpsc::Sender<Reply>),
    ResolveCallback(CallbackRequest, std::sync::mpsc::Sender<Reply>),
    /// Drop one realm `(realm_key, namespace)` when an isolated embed unmounts.
    RetireRealm(String, String, std::sync::mpsc::Sender<Reply>),
    /// Drop every realm and the `Context`; the next job rebuilds them.
    Reset(std::sync::mpsc::Sender<Reply>),
    /// Drop everything and exit the thread; the next job respawns it.
    Shutdown,
}

/// Number of currently animating `<canvas animate={true}>` instances.
/// While non-zero, periodic `BOA_GC_SWEEP_INTERVAL` engine resets are deferred
/// so 120Hz animations never suffer a mid-animation realm teardown or scratch
/// buffer wipe.
pub(crate) static ACTIVE_ANIMATING_CANVASES: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

/// `canvas_clock_ms()` at which the last canvas tick ran. Sweep deferral is
/// a *lease*: a canvas whose host forgot to call
/// `set_canvas_animating(false)` (or crashed) stops blocking sweeps once it
/// has not ticked for `CANVAS_GC_DEFER_LEASE_MS`.
#[cfg(feature = "boa_scripting")]
pub(crate) static LAST_CANVAS_TICK_MS: AtomicU64 = AtomicU64::new(0);

/// Monotonic milliseconds since first use.
#[cfg(feature = "boa_scripting")]
pub(crate) fn canvas_clock_ms() -> u64 {
    static BASE: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    // +1 so "never ticked" (0) is distinguishable from a tick at the base.
    BASE.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64 + 1
}

/// Whether periodic engine sweeps should currently be deferred.
#[cfg(feature = "boa_scripting")]
pub(crate) fn canvas_defers_sweep() -> bool {
    if ACTIVE_ANIMATING_CANVASES.load(Ordering::Relaxed) == 0 {
        return false;
    }
    let last = LAST_CANVAS_TICK_MS.load(Ordering::Relaxed);
    last != 0 && canvas_clock_ms().saturating_sub(last) < CANVAS_GC_DEFER_LEASE_MS
}

#[cfg(feature = "boa_scripting")]
pub(crate) static LAST_CANVAS_FRAMES: std::sync::Mutex<
    Option<std::collections::HashMap<String, Vec<u8>>>,
> = std::sync::Mutex::new(None);

/// Canvas cache keys with a tick queued or running, with the time the worker
/// started running it (`None` while it is still queued). At most one tick per
/// canvas is ever outstanding; further requests are served from
/// `LAST_CANVAS_FRAMES` instead of queueing behind it.
#[cfg(feature = "boa_scripting")]
pub(crate) static CANVAS_IN_FLIGHT: std::sync::Mutex<
    Option<std::collections::HashMap<String, Option<std::time::Instant>>>,
> = std::sync::Mutex::new(None);

/// The error of the last tick of each canvas, if it failed. A pipelined tick
/// has no waiter to report it to, so the next request reads it here.
#[cfg(feature = "boa_scripting")]
pub(crate) static CANVAS_TICK_ERRORS: std::sync::Mutex<
    Option<std::collections::HashMap<String, String>>,
> = std::sync::Mutex::new(None);

/// Script-thread time of recent canvas ticks, in microseconds, for benchmarks
/// (`BoaRuntime::take_canvas_draw_durations_us`). Bounded.
#[cfg(feature = "boa_scripting")]
pub(crate) static CANVAS_DRAW_DURATIONS_US: std::sync::Mutex<
    Option<std::collections::VecDeque<u32>>,
> = std::sync::Mutex::new(None);

#[cfg(feature = "boa_scripting")]
pub(crate) const CANVAS_DRAW_DURATIONS_CAP: usize = 4096;

#[cfg(feature = "boa_scripting")]
pub(crate) fn record_canvas_draw_duration(elapsed: std::time::Duration) {
    let us = u32::try_from(elapsed.as_micros()).unwrap_or(u32::MAX);
    let mut guard = CANVAS_DRAW_DURATIONS_US.lock_recover();
    let ring = guard.get_or_insert_with(std::collections::VecDeque::new);
    if ring.len() >= CANVAS_DRAW_DURATIONS_CAP {
        ring.pop_front();
    }
    ring.push_back(us);
}

/// Whether the last tick for `cache_key` failed because its realm has no such
/// draw fn (an untrusted realm that never loaded the module, or a trusted one
/// rebuilt by an engine sweep). The caller recovers by loading the module, so
/// that request must run synchronously to see the error.
#[cfg(feature = "boa_scripting")]
pub(crate) fn last_tick_lost_draw_fn(cache_key: &str) -> bool {
    CANVAS_TICK_ERRORS
        .lock_recover()
        .as_ref()
        .and_then(|m| m.get(cache_key))
        .map_or(false, |e| e.contains("not found"))
}

/// Removes its key from `CANVAS_IN_FLIGHT` when dropped, i.e. when the tick
/// finishes *or* the queued job is discarded (thread shutdown).
#[cfg(feature = "boa_scripting")]
pub(crate) struct CanvasInFlight(pub(crate) String);

#[cfg(feature = "boa_scripting")]
impl CanvasInFlight {
    /// Claims `key`, or returns `None` if a tick for it is already outstanding.
    pub(crate) fn claim(key: &str) -> Option<Self> {
        let mut guard = CANVAS_IN_FLIGHT.lock_recover();
        let map = guard.get_or_insert_with(std::collections::HashMap::new);
        if map.contains_key(key) {
            return None;
        }
        map.insert(key.to_string(), None);
        Some(Self(key.to_string()))
    }

    /// Records that the worker has started running this tick.
    pub(crate) fn mark_started(&self) {
        if let Some(slot) =
            CANVAS_IN_FLIGHT.lock_recover().as_mut().and_then(|m| m.get_mut(&self.0))
        {
            *slot = Some(std::time::Instant::now());
        }
    }

    /// How long the outstanding tick for `key` has been running, if it has
    /// started (time spent queued behind other jobs doesn't count).
    pub(crate) fn running_for(key: &str) -> Option<std::time::Duration> {
        CANVAS_IN_FLIGHT
            .lock_recover()
            .as_ref()
            .and_then(|m| m.get(key).copied().flatten())
            .map(|started| started.elapsed())
    }
}

#[cfg(feature = "boa_scripting")]
impl Drop for CanvasInFlight {
    fn drop(&mut self) {
        if let Some(map) = CANVAS_IN_FLIGHT.lock_recover().as_mut() {
            map.remove(&self.0);
        }
    }
}

/// Adaptive tick rate of one pipelined (animating, mobile) canvas. A canvas
/// whose draws can't keep up with its `target_fps` steps down to a steady
/// half (then quarter) rate instead of presenting new frames unevenly
/// whenever the script thread happens to be free; it steps back up once its
/// draws are fast again. On a stepped-down canvas the in-between vsyncs
/// return the cached frame without posting a tick. `t` and `dt` still come
/// from the client, so animation speed doesn't change. The web has its own,
/// one-way degrade (`noteOverrun` in `canvas2d.ts`).
#[cfg(feature = "boa_scripting")]
#[derive(Debug)]
pub(crate) struct CanvasRate {
    /// Ticks run at `target_fps / divisor`: 1, 2 or 4.
    pub(crate) divisor: u32,
    /// `1 / target_fps`.
    pub(crate) base: std::time::Duration,
    /// Consecutive ticks slower than `CANVAS_RATE_STEP_DOWN_FRACTION` of the
    /// current interval.
    pub(crate) slow_streak: u32,
    /// Smoothed draw time, in seconds (EWMA, 1/8 weight).
    pub(crate) ewma_secs: Option<f64>,
    /// Since when the smoothed draw time has been fast enough to step up.
    pub(crate) fast_since: Option<std::time::Instant>,
    /// When the last tick was posted.
    pub(crate) last_post: Option<std::time::Instant>,
    /// When the rate last changed (`None`: never).
    pub(crate) changed_at: Option<std::time::Instant>,
    /// When the rate last stepped up, to tell a failed probe.
    pub(crate) stepped_up_at: Option<std::time::Instant>,
    /// How long after a rate change to probe the faster rate.
    pub(crate) probe_after: std::time::Duration,
}

#[cfg(feature = "boa_scripting")]
impl CanvasRate {
    pub(crate) fn new(base: std::time::Duration) -> Self {
        Self {
            divisor: 1,
            base,
            slow_streak: 0,
            ewma_secs: None,
            fast_since: None,
            last_post: None,
            changed_at: None,
            stepped_up_at: None,
            probe_after: std::time::Duration::from_millis(CANVAS_RATE_PROBE_MIN_MS),
        }
    }

    /// The frame interval for `target_fps` (0 or less: the default).
    pub(crate) fn base_for(target_fps: i32) -> std::time::Duration {
        let fps = if target_fps > 0 { target_fps } else { CANVAS_DEFAULT_TARGET_FPS };
        std::time::Duration::from_secs_f64(1.0 / f64::from(fps.clamp(1, 1_000)))
    }

    /// Whether a tick should be posted at `now`. At full rate every call
    /// posts (the client already calls at most `target_fps` times a second);
    /// stepped down, a call within half a frame of the next slot waits for it,
    /// so vsync jitter doesn't skip a whole slot.
    pub(crate) fn due(&self, now: std::time::Instant) -> bool {
        if self.divisor <= 1 {
            return true;
        }
        self.last_post.map_or(true, |last| {
            now.saturating_duration_since(last) + self.base / 2 >= self.base * self.divisor
        })
    }

    pub(crate) fn note_posted(&mut self, now: std::time::Instant) {
        self.last_post = Some(now);
    }

    /// Records a finished tick's draw time. Returns the new divisor if the
    /// rate changed.
    pub(crate) fn report(
        &mut self,
        elapsed: std::time::Duration,
        now: std::time::Instant,
    ) -> Option<u32> {
        let secs = elapsed.as_secs_f64();
        let ewma = match self.ewma_secs {
            Some(prev) => prev + (secs - prev) / 8.0,
            None => secs,
        };
        self.ewma_secs = Some(ewma);
        let interval = (self.base * self.divisor).as_secs_f64();
        let slow_fraction = if self.divisor == 1 {
            CANVAS_RATE_STEP_DOWN_FRACTION
        } else {
            CANVAS_RATE_STEP_DOWN_FRACTION_REDUCED
        };
        if secs > interval * slow_fraction {
            self.slow_streak += 1;
        } else {
            self.slow_streak = 0;
        }
        if self.slow_streak >= CANVAS_RATE_STEP_DOWN_TICKS && self.divisor < CANVAS_RATE_MAX_DIVISOR
        {
            // Stepping straight back down after a step up: the faster rate
            // still doesn't fit, so wait longer before the next probe.
            let probe_failed = self.stepped_up_at.is_some_and(|t| {
                now.saturating_duration_since(t)
                    < std::time::Duration::from_millis(CANVAS_RATE_PROBE_MIN_MS)
            });
            self.probe_after = if probe_failed {
                (self.probe_after * 2)
                    .min(std::time::Duration::from_millis(CANVAS_RATE_PROBE_MAX_MS))
            } else {
                std::time::Duration::from_millis(CANVAS_RATE_PROBE_MIN_MS)
            };
            self.divisor *= 2;
            self.slow_streak = 0;
            self.fast_since = None;
            self.changed_at = Some(now);
            return Some(self.divisor);
        }
        if self.divisor > 1 {
            let faster = (self.base * (self.divisor / 2)).as_secs_f64();
            let fast_enough = if ewma < faster * CANVAS_RATE_STEP_UP_FRACTION {
                let since = *self.fast_since.get_or_insert(now);
                now.saturating_duration_since(since)
                    >= std::time::Duration::from_millis(CANVAS_RATE_STEP_UP_MS)
            } else {
                self.fast_since = None;
                false
            };
            let probe_due = self
                .changed_at
                .is_some_and(|t| now.saturating_duration_since(t) >= self.probe_after);
            if fast_enough || probe_due {
                self.divisor /= 2;
                self.slow_streak = 0;
                self.fast_since = None;
                self.changed_at = Some(now);
                self.stepped_up_at = Some(now);
                return Some(self.divisor);
            }
        }
        None
    }
}

/// `CanvasRate` of each pipelined canvas, by cache key. Cleared with
/// `LAST_CANVAS_FRAMES`.
#[cfg(feature = "boa_scripting")]
pub(crate) static CANVAS_RATES: std::sync::Mutex<
    Option<std::collections::HashMap<String, CanvasRate>>,
> = std::sync::Mutex::new(None);

/// Whether a pipelined tick for `cache_key` is due now; creates the canvas's
/// rate state on first use and keeps its interval in sync with `target_fps`.
#[cfg(feature = "boa_scripting")]
pub(crate) fn canvas_rate_due(cache_key: &str, target_fps: i32) -> bool {
    let base = CanvasRate::base_for(target_fps);
    let mut guard = CANVAS_RATES.lock_recover();
    let map = guard.get_or_insert_with(std::collections::HashMap::new);
    let rate = map.entry(cache_key.to_string()).or_insert_with(|| CanvasRate::new(base));
    rate.base = base;
    rate.due(std::time::Instant::now())
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn canvas_rate_note_posted(cache_key: &str) {
    if let Some(rate) = CANVAS_RATES.lock_recover().as_mut().and_then(|m| m.get_mut(cache_key)) {
        rate.note_posted(std::time::Instant::now());
    }
}

/// Feeds a pipelined tick's script-thread time into its canvas's rate.
#[cfg(feature = "boa_scripting")]
pub(crate) fn canvas_rate_report(cache_key: &str, elapsed: std::time::Duration) {
    let changed =
        CANVAS_RATES.lock_recover().as_mut().and_then(|m| m.get_mut(cache_key)).and_then(|rate| {
            rate.report(elapsed, std::time::Instant::now()).map(|d| (d, rate.base))
        });
    if let Some((divisor, base)) = changed {
        log_info!(
            "canvas {:?} now ticks at {:.0} fps (draw took {:.1} ms)",
            cache_key,
            1.0 / (base * divisor).as_secs_f64(),
            elapsed.as_secs_f64() * 1e3
        );
    }
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn cached_canvas_frame(cache_key: &str) -> Option<Vec<u8>> {
    LAST_CANVAS_FRAMES.lock_recover().as_ref().and_then(|m| m.get(cache_key).cloned())
}

/// A `Context` whose lifetime is visible to tests: `BOA_CONTEXTS_LIVE` counts
/// how many exist right now, `BOA_CONTEXTS_CREATED` how many ever did.
#[cfg(feature = "boa_scripting")]
pub(crate) struct TrackedContext(pub(crate) Context);

#[cfg(feature = "boa_scripting")]
impl TrackedContext {
    pub(crate) fn new() -> Result<Self, String> {
        let context = create_boa_context()?;
        BOA_CONTEXTS_LIVE.fetch_add(1, Ordering::SeqCst);
        BOA_CONTEXTS_CREATED.fetch_add(1, Ordering::SeqCst);
        REALM_GENERATION.fetch_add(1, Ordering::SeqCst);
        BOA_VM_RESIDENT.store(true, Ordering::Relaxed);
        Ok(Self(context))
    }
}

#[cfg(feature = "boa_scripting")]
impl Drop for TrackedContext {
    fn drop(&mut self) {
        BOA_CONTEXTS_LIVE.fetch_sub(1, Ordering::SeqCst);
        BOA_VM_RESIDENT.store(false, Ordering::Relaxed);
    }
}

#[cfg(feature = "boa_scripting")]
pub(crate) struct RealmSlot {
    pub(crate) realm: Realm,
    pub(crate) namespace: String,
    pub(crate) is_trusted: bool,
    /// The allowlist the namespace last ran with, so a callback resolved
    /// later into this realm is mediated the same way the script that
    /// registered it was.
    pub(crate) allowed_rpc: Vec<String>,
    /// Cached companion screen `script_module` state for this realm.
    pub(crate) loaded_script_module: Option<LoadedScreenModule>,
}

/// How hard the OS is asked to favor the script thread (gap #21). Read by the
/// worker before each job, so it can be changed at runtime (benchmarks A/B it).
/// See `BoaRuntime::set_script_thread_boost`.
pub(crate) static SCRIPT_THREAD_BOOST: std::sync::atomic::AtomicU8 =
    std::sync::atomic::AtomicU8::new(SCRIPT_THREAD_BOOST_DEFAULT);

/// `SCRIPT_THREAD_BOOST` levels.
pub const SCRIPT_THREAD_BOOST_NONE: u8 = 0;
/// Raised scheduling priority: Android nice -4 (`THREAD_PRIORITY_DISPLAY`, the
/// UI thread's level); iOS QoS user-interactive.
pub const SCRIPT_THREAD_BOOST_PRIORITY: u8 = 1;
/// The priority boost plus, on Android 13+, an ADPF performance hint session
/// that is told each canvas tick's duration, so the system can pick cores and
/// clocks to meet `SCRIPT_THREAD_HINT_TARGET`.
pub const SCRIPT_THREAD_BOOST_HINT: u8 = 2;
/// On by default. Measured on a Pixel 8 (`AetherCanvasFrameBenchmark`), the
/// ADPF hint cuts a canvas tick's script-thread time 3-5x (a no-op draw 3.7 ms
/// -> 0.8 ms p50, `wave_canvas` from overrunning the 4 ms ceiling to 1.6 ms)
/// and stale frames from ~90% to ~6%; the priority boost alone changes
/// nothing measurable. Without a hint the script thread, idle between
/// ticks, stays on slow cores at low clocks.
pub(crate) const SCRIPT_THREAD_BOOST_DEFAULT: u8 = SCRIPT_THREAD_BOOST_HINT;

/// ADPF target for one canvas tick: half the draw ceiling, so the system keeps
/// a draw comfortably inside it rather than just inside a 120 Hz frame.
#[cfg(feature = "boa_scripting")]
pub(crate) const SCRIPT_THREAD_HINT_TARGET: std::time::Duration =
    std::time::Duration::from_micros(SECURITY_CANVAS_EXECUTION_CEILING_MS * 1000 / 2);

/// Applies `SCRIPT_THREAD_BOOST` to the calling (script) thread.
#[cfg(feature = "boa_scripting")]
#[derive(Default)]
pub(crate) struct ScriptThreadBoost {
    pub(crate) applied: u8,
    #[cfg(target_os = "android")]
    pub(crate) hint: Option<AdpfHintSession>,
}

#[cfg(feature = "boa_scripting")]
impl ScriptThreadBoost {
    /// Brings the thread in line with `SCRIPT_THREAD_BOOST`. Cheap when it
    /// already is. Failures (no permission, old OS) leave the thread as is.
    pub(crate) fn sync(&mut self) {
        let want = SCRIPT_THREAD_BOOST.load(Ordering::Relaxed);
        if want == self.applied {
            return;
        }
        set_current_thread_priority(want >= SCRIPT_THREAD_BOOST_PRIORITY);
        #[cfg(target_os = "android")]
        {
            if want >= SCRIPT_THREAD_BOOST_HINT {
                if self.hint.is_none() {
                    self.hint = AdpfHintSession::create(SCRIPT_THREAD_HINT_TARGET);
                }
            } else {
                self.hint = None;
            }
        }
        self.applied = want;
    }

    /// Reports how long a canvas tick took to the hint session, if any.
    pub(crate) fn report_canvas_tick(&self, _elapsed: std::time::Duration) {
        #[cfg(target_os = "android")]
        if let Some(hint) = &self.hint {
            hint.report(_elapsed);
        }
    }
}

#[cfg(all(feature = "boa_scripting", target_os = "android"))]
pub(crate) fn set_current_thread_priority(raised: bool) {
    extern "C" {
        fn setpriority(
            which: std::ffi::c_int,
            who: std::ffi::c_uint,
            prio: std::ffi::c_int,
        ) -> std::ffi::c_int;
        fn gettid() -> std::ffi::c_int;
    }
    const PRIO_PROCESS: std::ffi::c_int = 0;
    // `android.os.Process.THREAD_PRIORITY_DISPLAY`.
    const THREAD_PRIORITY_DISPLAY: std::ffi::c_int = -4;
    // SAFETY: plain syscalls on the calling thread's own id.
    unsafe {
        let _ = setpriority(
            PRIO_PROCESS,
            gettid() as std::ffi::c_uint,
            if raised { THREAD_PRIORITY_DISPLAY } else { 0 },
        );
    }
}

#[cfg(all(feature = "boa_scripting", target_vendor = "apple"))]
pub(crate) fn set_current_thread_priority(raised: bool) {
    extern "C" {
        fn pthread_set_qos_class_self_np(
            qos_class: std::ffi::c_uint,
            relative_priority: std::ffi::c_int,
        ) -> std::ffi::c_int;
    }
    // `<sys/qos.h>`.
    const QOS_CLASS_USER_INTERACTIVE: std::ffi::c_uint = 0x21;
    const QOS_CLASS_DEFAULT: std::ffi::c_uint = 0x15;
    // SAFETY: changes only the calling thread's QoS.
    unsafe {
        let _ = pthread_set_qos_class_self_np(
            if raised { QOS_CLASS_USER_INTERACTIVE } else { QOS_CLASS_DEFAULT },
            0,
        );
    }
}

#[cfg(all(feature = "boa_scripting", not(target_os = "android"), not(target_vendor = "apple")))]
pub(crate) fn set_current_thread_priority(_raised: bool) {}

/// An Android ADPF (`APerformanceHint`, NDK API 33) session for the calling
/// thread, resolved with `dlsym` so older devices simply don't get one.
#[cfg(all(feature = "boa_scripting", target_os = "android"))]
pub(crate) struct AdpfHintSession {
    pub(crate) session: *mut std::ffi::c_void,
    pub(crate) report: unsafe extern "C" fn(*mut std::ffi::c_void, i64) -> std::ffi::c_int,
    pub(crate) close: unsafe extern "C" fn(*mut std::ffi::c_void),
}

#[cfg(all(feature = "boa_scripting", target_os = "android"))]
impl AdpfHintSession {
    pub(crate) fn create(target: std::time::Duration) -> Option<Self> {
        use std::ffi::{c_char, c_int, c_void};
        extern "C" {
            fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
            fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
            fn gettid() -> c_int;
        }
        const RTLD_NOW: c_int = 2;
        type GetManagerFn = unsafe extern "C" fn() -> *mut c_void;
        type CreateSessionFn =
            unsafe extern "C" fn(*mut c_void, *const i32, usize, i64) -> *mut c_void;
        // SAFETY: the symbols are looked up by their NDK names and called with
        // the NDK signatures; null results are checked before use. The
        // `libandroid.so` handle is never closed (it is always loaded anyway).
        unsafe {
            let lib = dlopen(b"libandroid.so\0".as_ptr().cast(), RTLD_NOW);
            if lib.is_null() {
                return None;
            }
            let get_manager = dlsym(lib, b"APerformanceHint_getManager\0".as_ptr().cast());
            let create = dlsym(lib, b"APerformanceHint_createSession\0".as_ptr().cast());
            let report = dlsym(lib, b"APerformanceHint_reportActualWorkDuration\0".as_ptr().cast());
            let close = dlsym(lib, b"APerformanceHint_closeSession\0".as_ptr().cast());
            if get_manager.is_null() || create.is_null() || report.is_null() || close.is_null() {
                return None;
            }
            let manager = std::mem::transmute::<*mut c_void, GetManagerFn>(get_manager)();
            if manager.is_null() {
                return None;
            }
            let tid: i32 = gettid();
            let target_ns = i64::try_from(target.as_nanos()).unwrap_or(i64::MAX);
            let session = std::mem::transmute::<*mut c_void, CreateSessionFn>(create)(
                manager, &tid, 1, target_ns,
            );
            if session.is_null() {
                return None;
            }
            Some(Self {
                session,
                report: std::mem::transmute::<
                    *mut c_void,
                    unsafe extern "C" fn(*mut c_void, i64) -> c_int,
                >(report),
                close: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut c_void)>(close),
            })
        }
    }

    pub(crate) fn report(&self, elapsed: std::time::Duration) {
        let ns = i64::try_from(elapsed.as_nanos()).unwrap_or(i64::MAX).max(1);
        // SAFETY: `session` is live until `drop`.
        unsafe {
            let _ = (self.report)(self.session, ns);
        }
    }
}

#[cfg(all(feature = "boa_scripting", target_os = "android"))]
impl Drop for AdpfHintSession {
    fn drop(&mut self) {
        // SAFETY: closed exactly once.
        unsafe { (self.close)(self.session) }
    }
}

/// The one thread that owns Boa. See the module docs.
#[cfg(feature = "boa_scripting")]
pub(crate) struct ScriptWorker {
    pub(crate) context: Option<TrackedContext>,
    pub(crate) realms: std::collections::HashMap<String, RealmSlot>,
    pub(crate) invocations_since_sweep: u64,
    /// Invocations that ended in an uncatchable error since the engine was
    /// built; see `note_abort`.
    pub(crate) uncatchable_aborts: u32,
}

/// Realm key: trusted host namespaces share one realm, each untrusted namespace
/// has its own, and every MCP App embed (`mcp_app:*`) gets an isolated realm
/// even when trusted so its `Aether.helpers` and teardown handlers never
/// collide with the host screen or sibling embeds.
#[cfg(feature = "boa_scripting")]
pub(crate) fn realm_key(namespace: &str, is_trusted: bool) -> String {
    if namespace.starts_with("mcp_app:") {
        if is_trusted {
            format!("mcp_trusted:{}", namespace)
        } else {
            format!("untrusted:{}", namespace)
        }
    } else if is_trusted {
        "trusted".to_string()
    } else {
        format!("untrusted:{}", namespace)
    }
}

/// Disables Bionic's ARM64 Top-Byte-Ignore (TBI) heap pointer tagging (`0xb400...`) so Boa's
/// 64-bit NaN-boxed `JsValue` (`NanBoxedValue`) receives canonical 48-bit heap addresses on
/// Android 11+ (`targetSdkVersion >= 30`) devices.
///
/// Process-wide, so only Boa builds call it: once from `JNI_OnLoad`, before any
/// Boa allocation, and again (a no-op by then) when the script worker starts.
#[cfg(feature = "boa_scripting")]
pub fn disable_android_heap_pointer_tagging_for_nan_boxing() {
    #[cfg(all(target_os = "android", target_arch = "aarch64"))]
    {
        use std::sync::Once;
        static DISABLE_TAGGING: Once = Once::new();
        DISABLE_TAGGING.call_once(|| {
            // Bionic's `M_BIONIC_SET_HEAP_TAGGING_LEVEL = -204`, `HEAP_TAGGING_LEVEL_NONE = 0`.
            // Resolved via `dlsym(RTLD_DEFAULT, "mallopt")` because `mallopt` was added in
            // Android API 26 and is absent from older NDK sysroot link stubs.
            const M_BIONIC_SET_HEAP_TAGGING_LEVEL: std::ffi::c_int = -204;
            extern "C" {
                fn dlsym(
                    handle: *mut std::ffi::c_void,
                    symbol: *const std::ffi::c_char,
                ) -> *mut std::ffi::c_void;
            }
            type MalloptFn =
                unsafe extern "C" fn(std::ffi::c_int, std::ffi::c_int) -> std::ffi::c_int;
            // SAFETY: On 64-bit Bionic, `RTLD_DEFAULT` is `NULL`. `mallopt` is thread-safe in
            // Bionic and returns 0 if unsupported.
            unsafe {
                let sym = dlsym(std::ptr::null_mut(), b"mallopt\0".as_ptr().cast());
                if !sym.is_null() {
                    let mallopt: MalloptFn = std::mem::transmute(sym);
                    let _ = mallopt(M_BIONIC_SET_HEAP_TAGGING_LEVEL, 0);
                }
            }
        });
    }
}

#[cfg(feature = "boa_scripting")]
impl ScriptWorker {
    pub(crate) fn run(receiver: std::sync::mpsc::Receiver<Job>) {
        disable_android_heap_pointer_tagging_for_nan_boxing();
        let mut worker = ScriptWorker {
            context: None,
            realms: std::collections::HashMap::new(),
            invocations_since_sweep: 0,
            uncatchable_aborts: 0,
        };
        let mut boost = ScriptThreadBoost::default();
        while let Ok(job) = receiver.recv() {
            boost.sync();
            match job {
                Job::Run(req, reply) => {
                    let outcome = worker.run_script(req, &reply);
                    let _ = reply.send(Reply::Done(outcome));
                }
                Job::CanvasTick(mut req, reply) => {
                    LAST_CANVAS_TICK_MS.store(canvas_clock_ms(), Ordering::Relaxed);
                    // Held until the frame is published, so a new tick for
                    // this canvas can't be claimed in between.
                    let in_flight = req.in_flight.take();
                    if let Some(claim) = &in_flight {
                        claim.mark_started();
                    }
                    let pipelined = req.pipelined;
                    let started = std::time::Instant::now();
                    let outcome = worker.run_canvas_tick(req, &reply);
                    let elapsed = started.elapsed();
                    record_canvas_draw_duration(elapsed);
                    boost.report_canvas_tick(elapsed);
                    if let (true, Some(key)) = (pipelined, &in_flight) {
                        canvas_rate_report(&key.0, elapsed);
                    }
                    // Publish here rather than in the waiter: the waiter may
                    // have given up and returned the previous frame, and a
                    // pipelined tick has no waiter at all.
                    if let Some(key) = &in_flight {
                        let mut errors = CANVAS_TICK_ERRORS.lock_recover();
                        match &outcome {
                            Ok(bytes) => {
                                LAST_CANVAS_FRAMES
                                    .lock_recover()
                                    .get_or_insert_with(std::collections::HashMap::new)
                                    .insert(key.0.clone(), bytes.clone());
                                if let Some(map) = errors.as_mut() {
                                    map.remove(&key.0);
                                }
                            }
                            Err(e) => {
                                errors
                                    .get_or_insert_with(std::collections::HashMap::new)
                                    .insert(key.0.clone(), e.clone());
                            }
                        }
                    }
                    drop(in_flight);
                    let _ = reply.send(Reply::CanvasDone(outcome));
                }
                Job::ResolveCallback(req, reply) => {
                    let outcome = worker.resolve_callback(req, &reply);
                    let _ = reply.send(Reply::Done(outcome));
                }
                Job::RetireRealm(key, namespace, reply) => {
                    worker.realms.remove(&key);
                    let prefix = format!("{}:", namespace);
                    if let Some(map) = LAST_CANVAS_FRAMES.lock_recover().as_mut() {
                        map.retain(|k, _| !k.starts_with(&prefix));
                    }
                    if let Some(map) = CANVAS_TICK_ERRORS.lock_recover().as_mut() {
                        map.retain(|k, _| !k.starts_with(&prefix));
                    }
                    if let Some(map) = CANVAS_RATES.lock_recover().as_mut() {
                        map.retain(|k, _| !k.starts_with(&prefix));
                    }
                    let _ = reply.send(Reply::Done(Ok((String::new(), Vec::new(), false))));
                }
                Job::Reset(reply) => {
                    worker.drop_engine();
                    let _ = reply.send(Reply::Done(Ok((String::new(), Vec::new(), false))));
                }
                Job::Shutdown => break,
            }
        }
        // Dropped here, on the worker's own stack, before the thread's
        // thread-locals (including Boa's GC) are torn down. That ordering is
        // what the old `ManuallyDrop` was protecting against, and it is now
        // guaranteed structurally instead of by leaking.
        worker.drop_engine();
        SCRIPT_THREAD_ALIVE.store(false, Ordering::SeqCst);
    }

    /// Drops the realms, then the context. Realms first: they are GC handles
    /// that must not outlive the context's collector state.
    pub(crate) fn drop_engine(&mut self) {
        self.realms.clear();
        self.context = None;
        self.invocations_since_sweep = 0;
        self.uncatchable_aborts = 0;
    }

    /// Frees the memory scripts have left behind, by dropping the engine unless
    /// a realm holds a live mounted screen module or a script waits for the
    /// host: a subscription, a pending `fetch`, a timer. Their helpers, module
    /// closures, and callbacks live in those realms, so those realms stay and
    /// only the others go.
    ///
    /// Past `BOA_MAX_WAITING_REALMS` retained realms the engine is dropped
    /// after all so memory stays bounded.
    fn sweep(&mut self) {
        let mut waiting = std::collections::HashSet::new();
        if let Some(context) = self.context.as_mut().map(|c| &mut c.0) {
            for (key, slot) in &self.realms {
                let has_live_module = slot
                    .loaded_script_module
                    .as_ref()
                    .is_some_and(|m| m.store.strong_count() > 0);
                if has_live_module {
                    waiting.insert(key.clone());
                    continue;
                }
                let previous = context.enter_realm(slot.realm.clone());
                let has_callbacks = context
                    .global_object()
                    .get(JsString::from("_aether_callbacks"), context)
                    .ok()
                    .and_then(|callbacks| callbacks.as_object())
                    .and_then(|callbacks| callbacks.own_property_keys(context).ok())
                    .is_some_and(|keys| !keys.is_empty());
                context.enter_realm(previous);
                if has_callbacks {
                    waiting.insert(key.clone());
                }
            }
        }
        if waiting.is_empty() || waiting.len() > BOA_MAX_WAITING_REALMS {
            self.drop_engine();
            return;
        }
        let before = self.realms.len();
        self.realms.retain(|key, _| waiting.contains(key));
        if self.realms.len() < before {
            REALM_GENERATION.fetch_add(1, Ordering::SeqCst);
        }
        boa_engine::gc::force_collect();
        self.invocations_since_sweep = 0;
    }

    pub(crate) fn context(&mut self) -> Result<&mut Context, String> {
        if self.context.is_none() {
            self.context = Some(TrackedContext::new()?);
        }
        match self.context.as_mut() {
            Some(c) => Ok(&mut c.0),
            None => Err("Script context was unexpectedly uninitialized".to_string()),
        }
    }

    /// The realm for `(namespace, is_trusted)`, creating and bootstrapping it
    /// on first use.
    pub(crate) fn realm_for(
        &mut self,
        namespace: &str,
        is_trusted: bool,
        allowed_rpc: &[String],
    ) -> Result<Realm, String> {
        let key = if namespace == "web_boot" {
            "web_boot".to_string()
        } else {
            realm_key(namespace, is_trusted)
        };
        if let Some(slot) = self.realms.get_mut(&key) {
            slot.allowed_rpc = allowed_rpc.to_vec();
            return Ok(slot.realm.clone());
        }
        let context = self.context()?;
        let realm =
            context.create_realm().map_err(|e| format!("Failed to create script realm: {}", e))?;
        if namespace != "web_boot" {
            let previous = context.enter_realm(realm.clone());
            let installed = install_host_bindings(context);
            context.enter_realm(previous);
            installed?;
        }
        self.realms.insert(
            key,
            RealmSlot {
                realm: realm.clone(),
                namespace: namespace.to_string(),
                is_trusted,
                allowed_rpc: allowed_rpc.to_vec(),
                loaded_script_module: None,
            },
        );
        Ok(realm)
    }

    pub(crate) fn realm_lookup_key(namespace: &str, is_trusted: bool) -> String {
        if namespace == "web_boot" {
            "web_boot".to_string()
        } else {
            realm_key(namespace, is_trusted)
        }
    }

    fn cached_screen_module(
        &self,
        lookup_key: &str,
        store_id: u64,
        module_epoch: u64,
        fingerprint: ScriptFingerprint,
    ) -> Option<(bool, bool)> {
        self.realms.get(lookup_key).and_then(|slot| {
            slot.loaded_script_module.as_ref().and_then(|m| {
                if m.store_id == store_id
                    && m.module_epoch == module_epoch
                    && m.fingerprint == fingerprint
                {
                    Some((m.has_derive_helper, m.touched_state_on_load))
                } else {
                    None
                }
            })
        })
    }

    pub(crate) fn install_state(
        req: &RunRequest,
        deadline: std::time::Instant,
        ceiling_ms: u64,
        mode: InvocationMode,
    ) {
        CURRENT_STATE.with(|cell| {
            *cell.borrow_mut() = Some(ActiveState {
                state_store: req.state_store.clone(),
                layout_cache: req.layout_cache.clone(),
                namespace: req.namespace.clone(),
                is_trusted: req.is_trusted,
                allowed_rpc: req.allowed_rpc.clone(),
                plugin_calls: Vec::new(),
                deadline,
                ceiling_ms,
                native_work_units: 0,
                touched_state: false,
                mode,
                budget_exceeded: None,
                cpu_budget: None,
            });
        });
    }

    pub(crate) fn take_state_outcome() -> (Vec<PluginCall>, bool, Option<String>) {
        CURRENT_STATE.with(|cell| {
            cell.borrow_mut()
                .take()
                .map(|s| (s.plugin_calls, s.touched_state, s.budget_exceeded))
                .unwrap_or((Vec::new(), false, None))
        })
    }

    /// Counts an invocation that ended in an uncatchable error (Boa's own
    /// loop, recursion, or stack limits) and retires the engine once enough
    /// have piled up: Boa 0.21 leaves the entry frame's stack slots behind
    /// on each one, so without this a realm that keeps tripping a limit
    /// slowly starves every script of stack ("exceeded maximum call stack
    /// length"), including other canvases' draws.
    ///
    /// Any error a script or callback throws out to the host leaks the same
    /// way, so those all count. A canvas draw's own throws don't: the
    /// invoker catches them and returns normally, which releases the slots;
    /// only the limits it can't catch count.
    pub(crate) fn note_abort(&mut self, error: &str, only_runtime_limits: bool) {
        if only_runtime_limits && !error.contains("RuntimeLimit") {
            return;
        }
        self.uncatchable_aborts += 1;
        if self.uncatchable_aborts >= BOA_UNCATCHABLE_ABORT_RECYCLE {
            self.drop_engine();
        }
    }

    pub(crate) fn run_script(
        &mut self,
        req: RunRequest,
        reply: &std::sync::mpsc::Sender<Reply>,
    ) -> RunOutcome {
        let lookup_key = Self::realm_lookup_key(&req.namespace, req.is_trusted);
        let module_epoch = req.state_store.module_epoch.load(Ordering::Relaxed);
        let fp = matches!(
            req.kind,
            ScriptExecutionKind::EnsureScreenModule | ScriptExecutionKind::DeriveScreenModule
        )
        .then(|| ScriptFingerprint::of(&req.script));

        if let Some(fingerprint) = fp {
            let pre_cached = self.cached_screen_module(
                &lookup_key,
                req.state_store.store_id,
                module_epoch,
                fingerprint,
            );
            match (req.kind, pre_cached) {
                (ScriptExecutionKind::EnsureScreenModule, Some(_))
                | (ScriptExecutionKind::DeriveScreenModule, Some((false, false))) => {
                    return Ok((String::new(), Vec::new(), false));
                }
                _ => {}
            }
        }

        BOA_INVOCATIONS_TOTAL.fetch_add(1, Ordering::Relaxed);
        self.invocations_since_sweep += 1;
        if self.invocations_since_sweep >= BOA_GC_SWEEP_INTERVAL && !canvas_defers_sweep() {
            self.sweep();
        }

        enum Action {
            /// Normal event handler / bundle / legacy re-derivation.
            EvalNormal { wrap: bool, ceiling_ms: u64, send_ceiling: bool },
            /// Cold-load a screen `script_module` (`wrap = false`, module-load ceiling),
            /// clearing any stale `Aether.helpers.__ae_derive` first and caching the outcome.
            LoadScreenModule { fingerprint: ScriptFingerprint, ceiling_ms: u64 },
            /// Warm-invoke `Aether.helpers.__ae_derive()` directly (no JS parse, handler ceiling).
            InvokeDeriveHelper { ceiling_ms: u64 },
        }

        let cached = fp.and_then(|fingerprint| {
            self.cached_screen_module(
                &lookup_key,
                req.state_store.store_id,
                module_epoch,
                fingerprint,
            )
        });
        let action = match (req.kind, cached) {
            (ScriptExecutionKind::EnsureScreenModule, Some(_))
            | (ScriptExecutionKind::DeriveScreenModule, Some((false, false))) => {
                return Ok((String::new(), Vec::new(), false));
            }
            (ScriptExecutionKind::DeriveScreenModule, Some((true, _))) => {
                Action::InvokeDeriveHelper { ceiling_ms: script_ceiling_ms() }
            }
            (ScriptExecutionKind::DeriveScreenModule, Some((false, true))) => {
                // Legacy top-level state-reading script without `__ae_derive`:
                // re-run wrapped so top-level `const`/`let` bindings do not collide.
                Action::EvalNormal {
                    wrap: true,
                    ceiling_ms: script_ceiling_ms(),
                    send_ceiling: false,
                }
            }
            (
                ScriptExecutionKind::EnsureScreenModule | ScriptExecutionKind::DeriveScreenModule,
                None,
            ) => Action::LoadScreenModule {
                fingerprint: fp.expect("screen module kind always computes fingerprint"),
                ceiling_ms: script_module_load_ceiling_ms(req.is_trusted),
            },
            (ScriptExecutionKind::Bundle, _) => Action::EvalNormal {
                wrap: false,
                ceiling_ms: script_module_load_ceiling_ms(req.is_trusted),
                send_ceiling: true,
            },
            (ScriptExecutionKind::Normal, _) => Action::EvalNormal {
                wrap: req.wrap,
                ceiling_ms: script_ceiling_ms(),
                send_ceiling: false,
            },
        };

        let realm = self.realm_for(&req.namespace, req.is_trusted, &req.allowed_rpc)?;
        let (ceiling_ms, send_ceiling) = match action {
            Action::EvalNormal { ceiling_ms, send_ceiling, .. } => (ceiling_ms, send_ceiling),
            Action::LoadScreenModule { ceiling_ms, .. } => (ceiling_ms, true),
            Action::InvokeDeriveHelper { ceiling_ms } => (ceiling_ms, false),
        };
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(ceiling_ms);
        Self::install_state(&req, deadline, ceiling_ms, InvocationMode::EventOrModule);
        let _ = reply.send(if send_ceiling {
            Reply::StartedWithCeiling(ceiling_ms)
        } else {
            Reply::Started
        });

        let namespace = req.namespace.clone();
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let context = self.context()?;
            let previous = context.enter_realm(realm);
            let outcome: Result<(String, Option<bool>), String> =
                ScriptLimits::for_script(&namespace, req.is_trusted).run(context, |context| {
                    match action {
                        Action::EvalNormal { wrap, .. } => {
                            let outcome =
                                evaluate_in_current_realm(context, &req.script, wrap, &req.prelude);
                            let _ = context.run_jobs();
                            outcome.map(|v| (v, None))
                        }
                        Action::LoadScreenModule { .. } => {
                            clear_derive_helper(context);
                            let eval_res =
                                evaluate_in_current_realm(context, &req.script, false, "");
                            let _ = context.run_jobs();
                            let has_derive =
                                eval_res.is_ok() && get_derive_helper(context).is_some();
                            eval_res.map(|v| (v, Some(has_derive)))
                        }
                        Action::InvokeDeriveHelper { .. } => {
                            let outcome = invoke_derive_helper(context);
                            let _ = context.run_jobs();
                            outcome.map(|called| (String::new(), Some(called)))
                        }
                    }
                });
            context.enter_realm(previous);

            // Report, don't reject. `check_script_budget` stops a script
            // from *continuing* past the ceiling at the next boundary
            // crossing, but a script that never crosses one can only be
            // noticed after the fact -- Boa has no interrupt. Failing here
            // would break scripts that run long today and still succeed, so
            // start by making the overrun visible.
            let now = std::time::Instant::now();
            if now >= deadline {
                aether_warn!(
                    "script in namespace {:?} overran the {}ms ceiling by {}ms; it could not be \
                     interrupted (Boa 0.21 has no opcode interrupt)",
                    namespace,
                    ceiling_ms,
                    now.saturating_duration_since(deadline).as_millis(),
                );
            }
            outcome
        }));

        let (calls, touched_state, budget_exceeded) = Self::take_state_outcome();
        match res {
            Ok(Ok(_)) if budget_exceeded.is_some() => {
                if matches!(action, Action::LoadScreenModule { .. }) {
                    if let Some(slot) = self.realms.get_mut(&lookup_key) {
                        slot.loaded_script_module = None;
                    }
                }
                Err(format!("Boa Exception: {}", budget_exceeded.unwrap_or_default()))
            }
            Ok(Ok((value, helper_flag))) => match action {
                Action::LoadScreenModule { fingerprint, .. } => {
                    let has_derive_helper = helper_flag.unwrap_or(false);
                    if let Some(slot) = self.realms.get_mut(&lookup_key) {
                        slot.loaded_script_module = Some(LoadedScreenModule {
                            store_id: req.state_store.store_id,
                            module_epoch,
                            store: Arc::downgrade(&req.state_store),
                            fingerprint,
                            has_derive_helper,
                            touched_state_on_load: touched_state,
                        });
                    }
                    Ok((value, calls, touched_state || has_derive_helper))
                }
                Action::InvokeDeriveHelper { .. } => {
                    let called = helper_flag.unwrap_or(false);
                    if !called {
                        if let Some(slot) = self.realms.get_mut(&lookup_key) {
                            slot.loaded_script_module = None;
                        }
                    }
                    Ok((value, calls, touched_state || called))
                }
                Action::EvalNormal { .. } => Ok((value, calls, touched_state)),
            },
            Ok(Err(e)) => {
                if matches!(action, Action::LoadScreenModule { .. }) {
                    if let Some(slot) = self.realms.get_mut(&lookup_key) {
                        slot.loaded_script_module = None;
                    }
                }
                self.note_abort(&e, false);
                Err(e)
            }
            Err(payload) => {
                // A panic may have left the context in an arbitrary state;
                // retire it. The next job rebuilds a fresh one.
                self.drop_engine();
                Err(panic_message(payload))
            }
        }
    }

    /// Executes a single `<canvas>` frame draw callback under `InvocationMode::CanvasDraw`.
    ///
    /// Canvas ticks do not increment `invocations_since_sweep` and never trigger
    /// a periodic `drop_engine()`, preserving the compiled draw function and the
    /// per-canvas `Float64Array` scratch buffer across 120Hz frames.
    pub(crate) fn run_canvas_tick(
        &mut self,
        req: CanvasDrawRequest,
        reply: &std::sync::mpsc::Sender<Reply>,
    ) -> Result<Vec<u8>, String> {
        let realm = self.realm_for(&req.namespace, req.is_trusted, &[])?;
        let started = std::time::Instant::now();
        let (cpu_budget, deadline) = if req.pipelined {
            let (cpu, wall) = pipelined_canvas_budget();
            let budget = thread_cpu_time_ns().map(|cpu_started_ns| CpuBudget {
                budget: cpu,
                started,
                cpu_started_ns,
            });
            // Without a CPU clock the CPU budget is the wall budget.
            (budget, started + if budget.is_some() { wall } else { cpu })
        } else {
            (None, started + std::time::Duration::from_millis(canvas_ceiling_ms()))
        };
        let run_req = RunRequest {
            script: String::new(),
            state_store: req.state_store.clone(),
            layout_cache: req.layout_cache.clone(),
            namespace: req.namespace.clone(),
            wrap: false,
            is_trusted: req.is_trusted,
            allowed_rpc: Vec::new(),
            prelude: String::new(),
            kind: ScriptExecutionKind::Normal,
        };
        Self::install_state(&run_req, deadline, canvas_ceiling_ms(), InvocationMode::CanvasDraw);
        CURRENT_STATE.with(|cell| {
            if let Some(state) = cell.borrow_mut().as_mut() {
                state.cpu_budget = cpu_budget;
            }
        });
        CANVAS_ENCODER.with(|c| c.borrow_mut().clear_and_reset());
        let _ = reply.send(Reply::Started);

        let scratch_floats = (CANVAS_SCRATCH_BYTES / std::mem::size_of::<f64>()) as i32;
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let context = self.context()?;
            let previous = context.enter_realm(realm);

            let invoke_res = ScriptLimits::CANVAS.run(context, |context| {
                let drawn = context
                    .global_object()
                    .get(JsString::from("__aether_invoke_canvas_draw__"), context)
                    .and_then(|val| {
                        let fn_obj =
                            val.as_object().ok_or_else(|| {
                                boa_engine::JsError::from_native(JsNativeError::typ().with_message(
                                    "__aether_invoke_canvas_draw__ is not a function",
                                ))
                            })?;
                        fn_obj.call(
                            &JsValue::undefined(),
                            &[
                                JsValue::from(JsString::from(req.canvas_id.as_str())),
                                JsValue::from(JsString::from(req.draw_fn.as_str())),
                                JsValue::from(scratch_floats),
                                JsValue::from(req.t),
                                JsValue::from(req.dt),
                                JsValue::from(req.width),
                                JsValue::from(req.height),
                                JsValue::from(req.dpr),
                                JsValue::from(req.pointer_x),
                                JsValue::from(req.pointer_y),
                                JsValue::from(req.pointer_down),
                                JsValue::from(req.pointer_vx),
                                JsValue::from(req.pointer_vy),
                            ],
                            context,
                        )
                    });
                // A promise callback the draw left behind belongs to this
                // tick: the job queue is the engine's, so the next script to
                // drain it would run the callback with its own trust.
                let _ = context.run_jobs();
                drawn
            });
            context.enter_realm(previous);

            match invoke_res {
                // The draw threw; the invoker hands back its description.
                Ok(value) if value.is_string() => Err(format!(
                    "Boa Exception: {}",
                    value.as_string().map(|s| s.to_std_string_escaped()).unwrap_or_default()
                )),
                Ok(_) => {
                    let bytes = CANVAS_ENCODER.with(|c| c.borrow_mut().finish().to_vec());
                    Ok(bytes)
                }
                Err(e) => Err(format!("Boa Exception: {}", e)),
            }
        }));

        let (_, _, budget_exceeded) = Self::take_state_outcome();
        match res {
            Ok(Ok(_)) if budget_exceeded.is_some() => {
                Err(format!("Boa Exception: {}", budget_exceeded.unwrap_or_default()))
            }
            Ok(Ok(bytes)) => Ok(bytes),
            Ok(Err(e)) => {
                self.note_abort(&e, true);
                Err(e)
            }
            Err(payload) => {
                self.drop_engine();
                Err(panic_message(payload))
            }
        }
    }

    /// Resolves a host callback in whichever realm registered it.
    ///
    /// The trusted realm is tried first, then each untrusted realm; the
    /// bootstrap's `_aether_resolve_callback` returns whether the id was
    /// known, so the search stops at the owning realm and the callback runs
    /// under that realm's trust and allowlist.
    pub(crate) fn resolve_callback(
        &mut self,
        req: CallbackRequest,
        reply: &std::sync::mpsc::Sender<Reply>,
    ) -> RunOutcome {
        let _ = reply.send(Reply::Started);
        let callback_id = req.result.callback_id().to_str().unwrap_or("").to_string();
        if callback_id.is_empty() {
            return Ok((String::new(), Vec::new(), false));
        }
        let mut keys: Vec<String> = self.realms.keys().cloned().collect();
        keys.sort_by_key(|k| if k == "trusted" { 0 } else { 1 });

        let mut calls = Vec::new();
        let mut any_touched = false;
        for key in keys {
            let Some(slot) = self.realms.get(&key) else { continue };
            let (realm, namespace, is_trusted, allowed_rpc) = (
                slot.realm.clone(),
                slot.namespace.clone(),
                slot.is_trusted,
                slot.allowed_rpc.clone(),
            );
            let blame_ns = if is_trusted && !namespace.starts_with("mcp_app:") {
                "system".to_string()
            } else {
                namespace.clone()
            };
            if is_poisoned(&blame_ns) {
                continue;
            }
            let limits = ScriptLimits::for_script(&namespace, is_trusted);
            let run_req = RunRequest {
                script: String::new(),
                state_store: req.state_store.clone(),
                layout_cache: req.layout_cache.clone(),
                namespace,
                wrap: false,
                is_trusted,
                allowed_rpc,
                prelude: String::new(),
                kind: ScriptExecutionKind::Normal,
            };
            let cb_ceiling_ms = script_ceiling_ms();
            let deadline =
                std::time::Instant::now() + std::time::Duration::from_millis(cb_ceiling_ms);
            Self::install_state(&run_req, deadline, cb_ceiling_ms, InvocationMode::EventOrModule);
            *RUNNING_CALLBACK_NAMESPACE.lock_recover() = Some(blame_ns);
            let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let context = self.context()?;
                let previous = context.enter_realm(realm);
                let (success, js_payload) = plugin_result_to_js(&req.result, context);
                let outcome = limits.run(context, |context| {
                    let outcome = match context
                        .global_object()
                        .get(JsString::from("_aether_resolve_callback"), context)
                        .and_then(|val| {
                            let fn_obj = val.as_object().ok_or_else(|| {
                                boa_engine::JsError::from_native(
                                    JsNativeError::typ()
                                        .with_message("_aether_resolve_callback is not an object"),
                                )
                            })?;
                            fn_obj.call(
                                &JsValue::undefined(),
                                &[
                                    JsValue::from(JsString::from(callback_id.as_str())),
                                    JsValue::from(success),
                                    js_payload,
                                ],
                                context,
                            )
                        }) {
                        Ok(v) => Ok(v.to_boolean()),
                        Err(e) => Err(format!("Boa Exception: {}", e)),
                    };
                    let _ = context.run_jobs();
                    outcome
                });
                context.enter_realm(previous);
                outcome
            }));
            *RUNNING_CALLBACK_NAMESPACE.lock_recover() = None;
            let (step_calls, step_touched, budget_exceeded) = Self::take_state_outcome();
            calls.extend(step_calls);
            any_touched |= step_touched;
            match res {
                Ok(Ok(_)) if budget_exceeded.is_some() => {
                    return Err(format!("Boa Exception: {}", budget_exceeded.unwrap_or_default()));
                }
                Ok(Ok(true)) => return Ok((String::new(), calls, any_touched)),
                Ok(Ok(false)) => continue,
                Ok(Err(e)) => {
                    self.note_abort(&e, false);
                    return Err(e);
                }
                Err(payload) => {
                    self.drop_engine();
                    return Err(panic_message(payload));
                }
            }
        }
        Ok((String::new(), calls, any_touched))
    }
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn plugin_result_to_js(result: &PluginResult, context: &mut Context) -> (bool, JsValue) {
    use crate::layout_proto::plugin_result::PayloadOneof;
    let attr = Attribute::all();
    match result.payload() {
        PayloadOneof::Error(err) => {
            let msg = err.to_str().unwrap_or("Plugin error");
            let obj = ObjectInitializer::new(context)
                .property(JsString::from("status"), JsString::from("error"), attr)
                .property(JsString::from("error"), JsString::from(msg), attr)
                .build();
            (false, obj.into())
        }
        PayloadOneof::Ack(ack) => {
            let status = if ack.status()
                == crate::layout_proto::plugin_ack::Status::PluginAckStatusDowngraded
            {
                "downgraded"
            } else {
                "success"
            };
            let obj = ObjectInitializer::new(context)
                .property(JsString::from("status"), JsString::from(status), attr)
                .build();
            (true, obj.into())
        }
        PayloadOneof::Http(http) => {
            let raw = http.body().as_bytes();
            let cb_id = result.callback_id().to_str().unwrap_or("");
            // Only SSE stream envelopes (`sse_`, disallowed on non-`sse.subscribe` calls) are
            // exempt from the per-value cap. Router location pop envelopes (`rloc_`, disallowed
            // on non-`router.locationSubscribe` calls) may carry a JSON-escaped 256 KiB valid JSON
            // `stateJson` (<= 2x expansion) plus `pathname`/`search`/`hash`/`title` strings
            // (<= 6x expansion for `\u00xx` control chars and slashes). All other replies stay
            // capped at `SECURITY_SCRIPT_MAX_VALUE_BYTES`.
            let max_body_bytes = if cb_id.starts_with("rloc_") {
                2 * SECURITY_SCRIPT_MAX_VALUE_BYTES
                    + 6 * (SECURITY_MAX_LOCATION_SEARCH_BYTES
                        + SECURITY_MAX_LOCATION_HASH_BYTES
                        + SECURITY_MAX_LOCATION_TITLE_BYTES
                        + SECURITY_MAX_LOCATION_PATHNAME_BYTES)
                    + 4096
            } else {
                SECURITY_SCRIPT_MAX_VALUE_BYTES
            };
            if !cb_id.starts_with("sse_") && raw.len() > max_body_bytes {
                let msg =
                    format!("Response exceeds maxBytes ({SECURITY_SCRIPT_MAX_VALUE_BYTES} bytes)");
                let obj = ObjectInitializer::new(context)
                    .property(JsString::from("status"), JsString::from("error"), attr)
                    .property(JsString::from("error"), JsString::from(msg), attr)
                    .build();
                return (false, obj.into());
            }
            let body = http.body().to_str().unwrap_or("");
            let mut hdr_init = ObjectInitializer::new(context);
            let mut header_count: usize = 0;
            let mut header_bytes: usize = 0;
            for (k, v) in http.headers().iter() {
                header_count += 1;
                header_bytes = header_bytes
                    .saturating_add(k.as_bytes().len())
                    .saturating_add(v.as_bytes().len());
                if header_count > SECURITY_MAX_FETCH_RESPONSE_HEADERS
                    || header_bytes > SECURITY_MAX_FETCH_RESPONSE_HEADER_BYTES
                {
                    let msg = format!(
                        "Response headers exceed maximum limit \
                         ({SECURITY_MAX_FETCH_RESPONSE_HEADERS} headers / \
                         {SECURITY_MAX_FETCH_RESPONSE_HEADER_BYTES} bytes)"
                    );
                    let obj = ObjectInitializer::new(context)
                        .property(JsString::from("status"), JsString::from("error"), attr)
                        .property(JsString::from("error"), JsString::from(msg), attr)
                        .build();
                    return (false, obj.into());
                }
                if let (Ok(ks), Ok(vs)) = (k.to_str(), v.to_str()) {
                    let lower = ks.trim().to_ascii_lowercase();
                    if lower == "set-cookie" || lower == "set-cookie2" || lower.is_empty() {
                        continue;
                    }
                    hdr_init.property(JsString::from(lower), JsString::from(vs), attr);
                }
            }
            let headers_obj = hdr_init.build();
            let obj = ObjectInitializer::new(context)
                .property(JsString::from("status"), http.status(), attr)
                .property(JsString::from("body"), JsString::from(body), attr)
                .property(JsString::from("headers"), headers_obj, attr)
                .build();
            (true, obj.into())
        }
        PayloadOneof::ClipboardText(clip) => {
            let text = clip.text().to_str().unwrap_or("");
            let obj = ObjectInitializer::new(context)
                .property(JsString::from("text"), JsString::from(text), attr)
                .build();
            (true, obj.into())
        }
        PayloadOneof::Media(media) => {
            let uri = media.uri().to_str().unwrap_or("");
            let obj = ObjectInitializer::new(context)
                .property(JsString::from("uri"), JsString::from(uri), attr)
                .build();
            (true, obj.into())
        }
        PayloadOneof::Position(pos) => {
            let obj = ObjectInitializer::new(context)
                .property(JsString::from("latitude"), pos.latitude(), attr)
                .property(JsString::from("longitude"), pos.longitude(), attr)
                .property(JsString::from("accuracy"), pos.accuracy(), attr)
                .build();
            (true, obj.into())
        }
        PayloadOneof::Biometric(bio) => {
            let status = bio.status().to_str().unwrap_or("success");
            let method = bio.method().to_str().unwrap_or("");
            let obj = ObjectInitializer::new(context)
                .property(JsString::from("status"), JsString::from(status), attr)
                .property(JsString::from("method"), JsString::from(method), attr)
                .property(JsString::from("authenticated"), status == "success", attr)
                .build();
            (true, obj.into())
        }
        PayloadOneof::Files(picked) => {
            let mut items: Vec<JsValue> = Vec::new();
            let mut first_uri = "";
            let mut first_name = "";
            for (idx, f) in picked.files().iter().enumerate() {
                let uri = f.uri().to_str().unwrap_or("");
                let name = f.name().to_str().unwrap_or("");
                if idx == 0 {
                    first_uri = uri;
                    first_name = name;
                }
                let entry = ObjectInitializer::new(context)
                    .property(JsString::from("uri"), JsString::from(uri), attr)
                    .property(JsString::from("name"), JsString::from(name), attr)
                    .build();
                items.push(entry.into());
            }
            let status = if items.is_empty() { "cancelled" } else { "picked" };
            let arr = JsArray::from_iter(items, context);
            let obj = ObjectInitializer::new(context)
                .property(JsString::from("status"), JsString::from(status), attr)
                .property(JsString::from("uri"), JsString::from(first_uri), attr)
                .property(JsString::from("name"), JsString::from(first_name), attr)
                .property(JsString::from("files"), JsValue::from(arr), attr)
                .build();
            (true, obj.into())
        }
        PayloadOneof::HostInvoke(resp) => {
            if !resp.handled() {
                let obj = ObjectInitializer::new(context)
                    .property(JsString::from("handled"), false, attr)
                    .property(JsString::from("resultJson"), JsString::from(""), attr)
                    .build();
                return (true, obj.into());
            }
            let raw = resp.result_json().as_bytes();
            if raw.len() > SECURITY_SCRIPT_MAX_VALUE_BYTES {
                let msg = format!(
                    "Aether.host: result exceeds maximum size of \
                     {SECURITY_SCRIPT_MAX_VALUE_BYTES} bytes"
                );
                let obj = ObjectInitializer::new(context)
                    .property(JsString::from("status"), JsString::from("error"), attr)
                    .property(JsString::from("error"), JsString::from(msg), attr)
                    .build();
                return (false, obj.into());
            }
            match std::str::from_utf8(raw) {
                Ok(text) => {
                    let obj = ObjectInitializer::new(context)
                        .property(JsString::from("handled"), true, attr)
                        .property(JsString::from("resultJson"), JsString::from(text), attr)
                        .build();
                    (true, obj.into())
                }
                Err(_) => {
                    let obj = ObjectInitializer::new(context)
                        .property(JsString::from("status"), JsString::from("error"), attr)
                        .property(
                            JsString::from("error"),
                            JsString::from("Aether.host: result is not valid UTF-8"),
                            attr,
                        )
                        .build();
                    (false, obj.into())
                }
            }
        }
        PayloadOneof::TimerFired(_) | _ => {
            let obj = ObjectInitializer::new(context).build();
            (true, obj.into())
        }
    }
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    // Reaching here means *we* have a bug: a kernel, a host callback, or Boa
    // itself panicked instead of returning `JsResult::Err`. This is the
    // backstop, not the error channel -- every native callback is expected to
    // return errors normally, and anything landing here should be triaged and
    // converted into a returned error.
    //
    // Surface the payload. A caught panic that reports only "something
    // panicked" costs more to debug than it saves.
    let detail = if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "non-string panic payload".to_string()
    };
    format!(
        "Script execution panicked (recovered via catch_unwind): {}. This is an Aether bug, not a \
         script error; the script context has been retired and will be rebuilt.",
        detail
    )
}

/// Decides, by parsing and without executing, whether `src` is a single
/// expression.
///
/// The previous wrapper `eval`ed the source as an expression and, on *any*
/// throw, re-ran it as a statement list -- so a handler that threw halfway
/// through had its side effects applied twice. Parsing `(src)` once settles
/// the question before anything runs.
#[cfg(feature = "boa_scripting")]
pub(crate) fn parses_as_expression(context: &mut Context, src: &str) -> bool {
    let probe = format!("(\n{}\n)", src);
    Script::parse(Source::from_bytes(probe.as_bytes()), None, context).is_ok()
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn clear_derive_helper(context: &mut Context) {
    let Ok(aether_val) = context.global_object().get(JsString::from("Aether"), context) else {
        return;
    };
    let Some(aether_obj) = aether_val.as_object() else {
        return;
    };
    let Ok(helpers_val) = aether_obj.get(JsString::from("helpers"), context) else {
        return;
    };
    let Some(helpers_obj) = helpers_val.as_object() else {
        return;
    };
    let _ = helpers_obj
        .delete_property_or_throw(PropertyKey::from(JsString::from("__ae_derive")), context);
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn get_derive_helper(context: &mut Context) -> Option<JsObject> {
    let aether_val = context.global_object().get(JsString::from("Aether"), context).ok()?;
    let aether_obj = aether_val.as_object()?;
    let helpers_val = aether_obj.get(JsString::from("helpers"), context).ok()?;
    let helpers_obj = helpers_val.as_object()?;
    let derive_val = helpers_obj.get(JsString::from("__ae_derive"), context).ok()?;
    let derive_obj = derive_val.as_object()?;
    derive_obj.is_callable().then_some(derive_obj)
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn invoke_derive_helper(context: &mut Context) -> Result<bool, String> {
    let Some(derive_fn) = get_derive_helper(context) else {
        return Ok(false);
    };
    match derive_fn.call(&JsValue::undefined(), &[], context) {
        Ok(_) => Ok(true),
        Err(e) => Err(format!("Boa Exception: {}", e)),
    }
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn evaluate_in_current_realm(
    context: &mut Context,
    script: &str,
    wrap: bool,
    prelude: &str,
) -> Result<String, String> {
    const DEFAULT_EVENT_BINDING: &str = "var event = { type: 'click', value: '', target: { value: '' }, currentTarget: { value: '' }, preventDefault: function() {}, stopPropagation: function() {} };";
    let trimmed = script.trim();
    let code_to_run = if wrap {
        if parses_as_expression(context, trimmed) {
            format!(
                "(function(){{\n  {DEFAULT_EVENT_BINDING}\n{prelude}\n  const __ae_res = (\n{trimmed}\n);\n  if (typeof __ae_res === 'function') {{\n    return __ae_res(Aether);\n  }}\n  return __ae_res;\n}})()"
            )
        } else {
            if prelude.is_empty() {
                format!("(function(){{\n  {DEFAULT_EVENT_BINDING}\n{trimmed}\n}})()")
            } else {
                // The script runs in a function of its own under the row variables, so a script
                // that declares one of their names (`const thread = ...`) shadows it instead of
                // redeclaring it.
                format!(
                    "(function(){{\n  {DEFAULT_EVENT_BINDING}\n{prelude}\n  return (function(){{\n{trimmed}\n}}).call(this);\n}})()"
                )
            }
        }
    } else {
        trimmed.to_string()
    };

    match context.eval(Source::from_bytes(code_to_run.as_bytes())) {
        Ok(val) => {
            if val.is_undefined() || val.is_null() {
                Ok(String::new())
            } else if let Some(s) = val.as_string() {
                Ok(s.to_std_string_escaped())
            } else {
                match val.to_string(context) {
                    Ok(js_str) => Ok(js_str.to_std_string_escaped()),
                    Err(e) => Err(format!("Serialization error: {}", e)),
                }
            }
        }
        Err(e) => Err(format!("Boa Exception: {}", e)),
    }
}

// ---------------------------------------------------------------------------
// Worker handle and watchdog
// ---------------------------------------------------------------------------

#[cfg(feature = "boa_scripting")]
pub(crate) static SCRIPT_THREAD_ALIVE: AtomicBool = AtomicBool::new(false);

#[cfg(feature = "boa_scripting")]
pub(crate) static WORKER_SENDER: std::sync::Mutex<Option<std::sync::mpsc::Sender<Job>>> =
    std::sync::Mutex::new(None);

/// Namespaces whose scripts overran the watchdog. Once poisoned, a namespace
/// is refused for the rest of the process: the runaway script may still be
/// running on the worker and nothing can stop it, so the only safe response
/// is to never feed that namespace again.
#[cfg(feature = "boa_scripting")]
pub(crate) static POISONED_NAMESPACES: std::sync::Mutex<Option<std::collections::HashSet<String>>> =
    std::sync::Mutex::new(None);

/// The namespace the worker is currently executing, if any. A caller whose
/// wait times out consults this to tell "my script is the runaway" from "I am
/// queued behind someone else's runaway"; only the former poisons.
#[cfg(feature = "boa_scripting")]
pub(crate) static RUNNING_NAMESPACE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// The realm namespace currently executing inside `ScriptWorker::resolve_callback`, so a
/// watchdog overrun in an untrusted callback poisons that namespace rather than `"system"`.
#[cfg(feature = "boa_scripting")]
pub(crate) static RUNNING_CALLBACK_NAMESPACE: std::sync::Mutex<Option<String>> =
    std::sync::Mutex::new(None);

#[cfg(feature = "boa_scripting")]
pub(crate) enum WaitTarget<'a> {
    Namespace(&'a str),
    ActiveCallback,
    Maintenance,
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn is_poisoned(namespace: &str) -> bool {
    POISONED_NAMESPACES.lock_recover().as_ref().map_or(false, |set| set.contains(namespace))
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn poison(namespace: &str) {
    POISONED_NAMESPACES
        .lock_recover()
        .get_or_insert_with(std::collections::HashSet::new)
        .insert(namespace.to_string());
}

/// Posts `make_job(reply_sender)` to the worker, spawning it if needed.
#[cfg(feature = "boa_scripting")]
pub(crate) fn post(
    make_job: impl FnOnce(std::sync::mpsc::Sender<Reply>) -> Job,
) -> Result<std::sync::mpsc::Receiver<Reply>, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    let job = make_job(tx);
    let mut slot = WORKER_SENDER.lock_recover();
    let needs_spawn = slot.is_none() || !SCRIPT_THREAD_ALIVE.load(Ordering::SeqCst);
    if needs_spawn {
        let (job_tx, job_rx) = std::sync::mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name("aether-script".to_string())
            .stack_size(4 * 1024 * 1024)
            .spawn(move || ScriptWorker::run(job_rx))
            .map_err(|e| format!("Failed to start the script thread: {}", e))?;
        SCRIPT_THREAD_ALIVE.store(true, Ordering::SeqCst);
        *slot = Some(job_tx);
    }
    let Some(sender) = slot.as_ref() else {
        return Err("Script thread is unavailable".to_string());
    };
    sender.send(job).map_err(|_| "Script thread is unavailable".to_string())?;
    Ok(rx)
}

/// Waits for a job's reply, enforcing the watchdog.
///
/// Two timeouts apply: a generous one for the worker to *start* the job, which covers queueing
/// behind earlier jobs, and the watchdog proper from `Started` to `Done`. Overrunning the latter
/// poisons the target namespace (or the currently active callback's namespace for
/// `WaitTarget::ActiveCallback`).
#[cfg(feature = "boa_scripting")]
pub(crate) fn wait(rx: std::sync::mpsc::Receiver<Reply>, target: WaitTarget<'_>) -> RunOutcome {
    let ceiling_ms = script_ceiling_ms();
    let watchdog =
        std::time::Duration::from_millis(ceiling_ms) * SECURITY_SCRIPT_WATCHDOG_MULTIPLIER;
    wait_with_watchdog(rx, target, watchdog, ceiling_ms)
}

#[cfg(feature = "boa_scripting")]
pub(crate) fn wait_with_watchdog(
    rx: std::sync::mpsc::Receiver<Reply>,
    target: WaitTarget<'_>,
    mut watchdog: std::time::Duration,
    mut ceiling_ms: u64,
) -> RunOutcome {
    use std::sync::mpsc::RecvTimeoutError;
    let start_budget = script_start_budget();

    let started_at = std::time::Instant::now();
    loop {
        match rx.recv_timeout(start_budget) {
            Ok(Reply::Started) => break,
            Ok(Reply::StartedWithCeiling(job_ceiling_ms)) => {
                ceiling_ms = job_ceiling_ms;
                watchdog = std::time::Duration::from_millis(job_ceiling_ms)
                    * SECURITY_SCRIPT_WATCHDOG_MULTIPLIER;
                break;
            }
            Ok(Reply::Done(outcome)) => return outcome,
            Ok(Reply::CanvasDone(_)) => {
                return Err("Script thread replied with unexpected CanvasDone".to_string());
            }
            Err(RecvTimeoutError::Timeout) => {
                if started_at.elapsed() >= start_budget {
                    return Err("Script engine is busy; the script was not started".to_string());
                }
            }
            Err(RecvTimeoutError::Disconnected) => {
                return Err("Script thread exited before running the script".to_string());
            }
        }
    }

    if let WaitTarget::Namespace(ns) = target {
        *RUNNING_NAMESPACE.lock_recover() = Some(ns.to_string());
    }
    let outcome = match rx.recv_timeout(watchdog) {
        Ok(Reply::Done(outcome)) => outcome,
        Ok(Reply::Started | Reply::StartedWithCeiling(_) | Reply::CanvasDone(_)) => {
            Err("Script thread replied out of order".to_string())
        }
        Err(RecvTimeoutError::Timeout) => {
            let blamed = match target {
                WaitTarget::Namespace(ns) => Some(ns.to_string()),
                WaitTarget::ActiveCallback => RUNNING_CALLBACK_NAMESPACE.lock_recover().take(),
                WaitTarget::Maintenance => None,
            };
            if let Some(ns) = blamed.filter(|s| !s.is_empty()) {
                poison(&ns);
                aether_warn!(
                    "script namespace {:?} exceeded the watchdog ({}x the {}ms ceiling) and is \
                     now poisoned; Boa 0.21 cannot interrupt the running script",
                    ns,
                    SECURITY_SCRIPT_WATCHDOG_MULTIPLIER,
                    ceiling_ms
                );
                Err(format!(
                    "Script in namespace {:?} exceeded the watchdog and the namespace has been \
                     poisoned",
                    ns
                ))
            } else {
                Err("Script operation exceeded the watchdog".to_string())
            }
        }
        Err(RecvTimeoutError::Disconnected) => Err("Script thread exited mid-script".to_string()),
    };
    *RUNNING_NAMESPACE.lock_recover() = None;
    outcome
}

/// How long a caller with nothing to fall back on waits for the script thread
/// to *start* its job: every job ahead in the queue, each bounded by its own
/// watchdog, plus engine and realm construction, which happen before the
/// worker reports `Started`. A comfortable multiple of the script watchdog.
#[cfg(feature = "boa_scripting")]
pub(crate) fn script_start_budget() -> std::time::Duration {
    let normal =
        std::time::Duration::from_millis(script_ceiling_ms()) * SECURITY_SCRIPT_WATCHDOG_MULTIPLIER * 8;
    let module_load = std::time::Duration::from_millis(script_module_load_ceiling_ms(true))
        * SECURITY_SCRIPT_WATCHDOG_MULTIPLIER;
    normal.max(module_load)
}

/// Waits for a `Job::CanvasTick` reply with the tighter canvas budget.
///
/// The UI thread must not stall behind a busy worker: if the tick hasn't
/// started within the start budget, the last published frame is returned and
/// the job stays queued -- the worker publishes its frame into
/// `LAST_CANVAS_FRAMES` itself, and the in-flight claim stops further ticks
/// for this canvas from piling up behind it.
///
/// A canvas with no frame yet gets the full script start budget instead. The
/// worker builds the engine and the canvas realm *before* it reports
/// `Started`, and on a cold engine that construction alone outlasts a frame
/// budget; giving up there returned no frame at all, and a static canvas --
/// drawn once, never ticked again -- stayed blank for good. (It was also why
/// the iOS canvas test only passed after another test had warmed the engine.)
/// This is the same bound an event script's start already has, and it is paid
/// once per canvas: every later tick has a cached frame to fall back on.
#[cfg(feature = "boa_scripting")]
pub(crate) fn wait_canvas(
    rx: std::sync::mpsc::Receiver<Reply>,
    namespace: &str,
    cache_key: &str,
    pipelined: bool,
) -> Result<Vec<u8>, String> {
    use std::sync::mpsc::RecvTimeoutError;
    let ceiling = std::time::Duration::from_millis(canvas_ceiling_ms());
    // Past the tick's own wall-clock cap, with the usual margin.
    let watchdog = if pipelined {
        pipelined_canvas_budget().1 * SECURITY_SCRIPT_WATCHDOG_MULTIPLIER
    } else {
        ceiling * SECURITY_SCRIPT_WATCHDOG_MULTIPLIER * 4
    };
    let cached = cached_canvas_frame(cache_key);
    let start_budget = if cached.is_some() { ceiling * 2 } else { script_start_budget() };

    match rx.recv_timeout(start_budget) {
        Ok(Reply::Started | Reply::StartedWithCeiling(_)) => {}
        Ok(Reply::CanvasDone(outcome)) => return outcome,
        Ok(Reply::Done(_)) => return Err("Script thread replied out of order".to_string()),
        Err(RecvTimeoutError::Timeout) => {
            return cached.ok_or_else(|| "Script engine is busy; canvas tick skipped".to_string());
        }
        Err(RecvTimeoutError::Disconnected) => {
            return Err("Script thread exited before running canvas tick".to_string());
        }
    }

    *RUNNING_NAMESPACE.lock_recover() = Some(namespace.to_string());
    let outcome = match rx.recv_timeout(watchdog) {
        Ok(Reply::CanvasDone(outcome)) => outcome,
        Ok(Reply::Started | Reply::StartedWithCeiling(_) | Reply::Done(_)) => {
            Err("Script thread replied out of order".to_string())
        }
        Err(RecvTimeoutError::Timeout) => {
            poison(namespace);
            Err(format!(
                "Canvas draw in namespace {:?} exceeded the watchdog and the namespace has been poisoned",
                namespace
            ))
        }
        Err(RecvTimeoutError::Disconnected) => {
            Err("Script thread exited mid-canvas-tick".to_string())
        }
    };
    *RUNNING_NAMESPACE.lock_recover() = None;
    outcome
}
