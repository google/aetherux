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

//! Build-time pre-evaluation of script-derived state, for first paint.
//!
//! A binding CEL cannot express -- a `useMemo` that calls a helper with
//! statements of its own, imported from a local module -- is derived by the
//! script module's `__ae_derive` into an `__ae_derived_*` key, which the
//! compiler seeds null: the web SSR, which runs no script, painted nothing
//! there until the client ran the module. [`seed_derived_state`] runs the
//! finished module once, in a fresh Boa context, against the screen's
//! compiled initial state, and seeds each derived key whose value is certain
//! to be what every client computes on load:
//!
//! * Only a trusted route's module runs here (`lower/script.rs`): the compiler never executes an
//!   untrusted route's code.
//! * The module sees only the store contract every executor defines (`Aether.read` / `write` /
//!   `ref` / `helpers`) over a copy of the initial state; a read returns one copy per key by
//!   reference, as the web's store does. Host globals (`window`, `document`, `fetch`, timers,
//!   viewport and screen metrics, ...), `Date`, `Math.random`, `Intl` and the locale-dependent
//!   `toLocale*` / `localeCompare` throw; reading any other `Aether` member (`Aether.sys`: the
//!   device's platform, viewport, theme) makes the derivation uncertain.
//! * A derived value is kept only when every key it read (since the previous derived write) is
//!   compiled state with a non-null seed outside the keys a client or server fills in at run time
//!   (`sys`, `sys.`, `storage.`, `session.`, `_`-prefixed, ...), or an `__ae_derived_*` key kept
//!   itself; once one derivation is uncertain, every later one is too (it may reuse a value the
//!   first cached). A value that is `undefined`, a function, a non-finite number, `-0`, any
//!   non-plain object or larger than [`MAX_VALUE_BYTES`] is not kept.
//! * Any state or `Aether` member read, or any non-derived write (a state initializer), while the
//!   module loads abandons the whole run, as does any error -- the module runs strict, as the web
//!   runs it --, exceeding the deterministic work budget ([`SLICE_COST`] x [`MAX_SLICES`]) or the
//!   engine limits (loop iterations per frame, recursion depth, stack), or the wall-clock backstop.
//! * The SSR renders a seed only for the compiled state it was computed from
//!   (`CanonicalLayoutArtifacts::render_shell_root_with_state`).
//!
//! Anything that fails leaves the key null, which is what it was before:
//! the client computes it on load exactly as it always did.

use std::collections::BTreeMap;
use std::sync::mpsc;
use std::time::Duration;

use boa_engine::{Context, Script, Source};

/// The prefix of a script-derived key (`lower/script.rs`); CEL-derived keys
/// (`__ae_derived_cel_*`) are evaluated by the SSR itself.
const DERIVED_PREFIX: &str = "__ae_derived_";
const CEL_DERIVED_PREFIX: &str = "__ae_derived_cel_";

/// Keys whose run-time value is not the compiled seed: device and platform
/// state (`sys`, `sys.*`), persisted and session values, resources, the
/// sandbox, and the runtime's own underscore-prefixed keys.
const RUNTIME_PREFIXES: &[&str] =
    &["sys.", "storage.", "session.", "sandbox.", "mcp.", "resource.", "_"];
const RUNTIME_KEYS: &[&str] = &["sys"];

/// Script modules larger than this are not pre-evaluated.
const MAX_MODULE_BYTES: usize = 512 * 1024;
/// A seeded value's JSON text is at most this long.
pub(crate) const MAX_VALUE_BYTES: usize = 16 * 1024;
/// Engine limits: loop iterations per call frame, call depth, stack slots.
const MAX_LOOP_ITERATIONS: u64 = 100_000;
const MAX_RECURSION_DEPTH: usize = 128;
const MAX_STACK_SLOTS: usize = 64 * 1024;
/// The deterministic work budget: the module runs in slices of
/// [`SLICE_COST`] instruction-cost units, at most [`MAX_SLICES`] of them
/// (about five million units in all), whatever the machine's speed.
const SLICE_COST: u32 = 1_000;
const MAX_SLICES: u32 = 5_000;
/// A backstop for native work the budget does not count (one huge
/// `Array.prototype.fill`, a regex that backtracks): far above any run the
/// budget allows, so it never decides an ordinary result.
const WALL_CLOCK_CEILING: Duration = Duration::from_secs(5);
/// The evaluation thread's stack: the engine recurses natively (JSON,
/// nested calls) beyond what the default thread stack holds.
const THREAD_STACK_BYTES: usize = 64 * 1024 * 1024;

/// The sandbox the module runs in, evaluated first. `__AE_SEED__` is
/// replaced with the initial state as a JS string literal.
const HARNESS_JS: &str = r#"
(function () {
  var g = globalThis;
  var stringify = JSON.stringify;
  var parse = JSON.parse;
  var seed = parse(__AE_SEED__);
  var out = Object.create(null);
  var log = [];
  var n = 0;
  function note(entry) { log[n++] = entry; }
  var own = Object.prototype.hasOwnProperty;
  function deny(name) {
    return function () { throw new Error('not deterministic at build time: ' + name); };
  }
  ['window', 'self', 'document', 'navigator', 'location', 'history', 'localStorage',
   'sessionStorage', 'indexedDB', 'performance', 'fetch', 'XMLHttpRequest', 'WebSocket',
   'Worker', 'setTimeout', 'setInterval', 'clearTimeout', 'clearInterval',
   'requestAnimationFrame', 'requestIdleCallback', 'queueMicrotask', 'process', 'crypto',
   'Intl', 'Date', 'innerWidth', 'innerHeight', 'outerWidth', 'outerHeight',
   'devicePixelRatio', 'screen', 'visualViewport', 'matchMedia', 'getComputedStyle',
   'scrollX', 'scrollY', 'Atomics', 'SharedArrayBuffer', '__DEV__'
  ].forEach(function (name) {
    Object.defineProperty(g, name, { get: deny(name), configurable: false });
  });
  Math.random = deny('Math.random');
  [[Number.prototype, 'toLocaleString'], [Array.prototype, 'toLocaleString'],
   [Object.prototype, 'toLocaleString'], [String.prototype, 'localeCompare'],
   [String.prototype, 'toLocaleUpperCase'], [String.prototype, 'toLocaleLowerCase'],
   [BigInt.prototype, 'toLocaleString']
  ].forEach(function (pair) { pair[0][pair[1]] = deny(pair[1]); });
  var quiet = function () {};
  g.console = { log: quiet, info: quiet, warn: quiet, error: quiet, debug: quiet };
  function plain(v, depth) {
    if (depth > 64) return false;
    if (v === null) return true;
    var t = typeof v;
    if (t === 'string' || t === 'boolean') return true;
    if (t === 'number') return isFinite(v) && !(v === 0 && 1 / v < 0);
    if (t !== 'object') return false;
    var proto = Object.getPrototypeOf(v);
    if (Array.isArray(v)) {
      if (proto !== Array.prototype) return false;
      for (var i = 0; i < v.length; i++) {
        if (!(i in v) || !plain(v[i], depth + 1)) return false;
      }
      return true;
    }
    if (proto !== Object.prototype && proto !== null) return false;
    var keys = Object.keys(v);
    for (var j = 0; j < keys.length; j++) {
      // `__proto__` is an own key in this engine but sets the prototype in
      // the browsers' (Annex B).
      if (keys[j] === '__proto__' || !plain(v[keys[j]], depth + 1)) return false;
    }
    return true;
  }
  function copy(v) { return v === undefined ? undefined : parse(stringify(v)); }
  var store = {
    // One copy per key, returned by reference on every read, as the web's
    // store does: a derivation that mutates what it read is seen by the next.
    read: function (k) {
      k = String(k);
      note({ r: k });
      if (!own.call(out, k)) out[k] = copy(seed[k]);
      return out[k];
    },
    write: function (k, v) {
      k = String(k);
      if (typeof v === 'function') v = v(store.read(k));
      var ok = plain(v, 0);
      note({ w: k, v: ok ? stringify(v) : null });
      out[k] = ok ? copy(v) : undefined;
      return v;
    },
    ref: function () { return { current: null }; },
    // The prelude's `g.Aether.stylesheet || {...}` at load.
    stylesheet: undefined,
    helpers: new Proxy({}, {
      set: function (t, k, v) {
        if (k === '__ae_derive') note({ derive: true });
        t[k] = v;
        return true;
      }
    })
  };
  g.Aether = new Proxy(store, {
    get: function (t, k) {
      if (typeof k === 'symbol' || own.call(t, k)) return t[k];
      note({ r: '_aether.' + String(k) });
      return undefined;
    },
    set: function (t, k, v) { t[k] = v; return true; }
  });
  Object.defineProperty(g, '__ae_prerender_log', {
    value: function () { return stringify(log.slice(0, n)); },
    writable: false,
    configurable: false
  });
})();
"#;

/// Seeds every script-derived key of `initial` that is null and that
/// running `module` (the finished `UIScreen.script_module`) against the
/// rest of `initial` computes with certainty; see the module docs. A key it
/// cannot be certain of is left as it is.
pub(crate) fn seed_derived_state(module: &str, initial: &mut BTreeMap<String, serde_json::Value>) {
    let wanted = |k: &str, v: &serde_json::Value| {
        k.starts_with(DERIVED_PREFIX) && !k.starts_with(CEL_DERIVED_PREFIX) && v.is_null()
    };
    if module.is_empty()
        || module.len() > MAX_MODULE_BYTES
        || !initial.iter().any(|(k, v)| wanted(k, v))
    {
        return;
    }
    let seed: serde_json::Map<String, serde_json::Value> = initial
        .iter()
        .filter(|(k, _)| !k.starts_with(DERIVED_PREFIX))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let Ok(seed_text) = serde_json::to_string(&serde_json::Value::Object(seed)) else {
        return;
    };
    let Some(log) = run_module(module, &seed_text) else {
        return;
    };
    for (key, value) in kept_derivations(&log, initial) {
        if initial.get(&key).is_some_and(|v| wanted(&key, v)) {
            initial.insert(key, value);
        }
    }
}

/// Runs `module` in the sandbox on its own thread, returning the access log
/// (`[{r: key} | {w: key, v: json|null} | {derive: true}]`), or `None` on any
/// failure or past [`WALL_CLOCK_CEILING`].
fn run_module(module: &str, seed_text: &str) -> Option<Vec<serde_json::Value>> {
    let seed_literal = serde_json::to_string(seed_text).ok()?;
    let harness = HARNESS_JS.replace("__AE_SEED__", &seed_literal);
    let module = module.to_owned();
    let (tx, rx) = mpsc::channel();
    // The engine has no interrupt; a run past the ceiling is abandoned (its
    // thread finishes or hits an engine limit on its own) and seeds nothing.
    std::thread::Builder::new()
        .name("aether-prerender".to_owned())
        .stack_size(THREAD_STACK_BYTES)
        .spawn(move || {
            let _ = tx.send(evaluate(&harness, &module));
        })
        .ok()?;
    rx.recv_timeout(WALL_CLOCK_CEILING).ok().flatten()
}

fn evaluate(harness: &str, module: &str) -> Option<Vec<serde_json::Value>> {
    let mut context = Context::default();
    let limits = context.runtime_limits_mut();
    limits.set_loop_iteration_limit(MAX_LOOP_ITERATIONS);
    limits.set_recursion_limit(MAX_RECURSION_DEPTH);
    limits.set_stack_size_limit(MAX_STACK_SLOTS);
    context.eval(Source::from_bytes(harness.as_bytes())).ok()?;
    // Strict, as the web runs the module (`<script type="module">`): code
    // that only works sloppy (an undeclared assignment) would throw there and
    // never replace the seed.
    let strict = format!("\"use strict\";{module}");
    let script = Script::parse(Source::from_bytes(strict.as_bytes()), None, &mut context).ok()?;
    run_within_budget(&script, &mut context)?;
    let log = context.eval(Source::from_bytes(b"__ae_prerender_log()")).ok()?;
    let text = log.as_string()?.to_std_string().ok()?;
    match serde_json::from_str::<serde_json::Value>(&text).ok()? {
        serde_json::Value::Array(entries) => Some(entries),
        _ => None,
    }
}

/// Runs `script` to completion within the deterministic work budget
/// ([`SLICE_COST`] x [`MAX_SLICES`]); `None` when it throws or runs out.
fn run_within_budget(script: &Script, context: &mut Context) -> Option<()> {
    use std::future::Future as _;
    let mut run = std::pin::pin!(script.evaluate_async_with_budget(context, SLICE_COST));
    let mut poll_cx = std::task::Context::from_waker(std::task::Waker::noop());
    for _ in 0..MAX_SLICES {
        if let std::task::Poll::Ready(result) = run.as_mut().poll(&mut poll_cx) {
            return result.ok().map(|_| ());
        }
    }
    None
}

/// The derived values the log shows were computed only from certain inputs
/// (module docs), by key; empty when the module wrote any other key.
fn kept_derivations(
    log: &[serde_json::Value],
    initial: &BTreeMap<String, serde_json::Value>,
) -> BTreeMap<String, serde_json::Value> {
    let mut kept = BTreeMap::new();
    let mut rejected = std::collections::BTreeSet::new();
    let mut deriving = false;
    let mut tainted = false;
    let mut reads: Vec<&str> = Vec::new();
    for entry in log {
        if entry.get("derive").is_some() {
            // Reads while the module loaded (the prelude's own `Aether.*`
            // members) are not inputs of any derivation.
            deriving = true;
            reads.clear();
            continue;
        }
        if let Some(key) = entry.get("r").and_then(serde_json::Value::as_str) {
            if deriving {
                reads.push(key);
            } else {
                // State or a host member (`Aether.sys`, through the prelude's
                // `Platform` / `Dimensions`) read while the module loads: a
                // value captured then may feed any derivation unseen.
                return BTreeMap::new();
            }
            continue;
        }
        let Some(key) = entry.get("w").and_then(serde_json::Value::as_str) else {
            return BTreeMap::new();
        };
        if !deriving || !key.starts_with(DERIVED_PREFIX) || key.starts_with(CEL_DERIVED_PREFIX) {
            // A state initializer or a handler-like write: this run is not
            // the client's load, so nothing from it is seeded.
            return BTreeMap::new();
        }
        let certain = !tainted
            && reads.iter().all(|read| {
                if read.starts_with(DERIVED_PREFIX) {
                    return kept.contains_key(*read) && !rejected.contains(*read);
                }
                !RUNTIME_KEYS.contains(read)
                    && !RUNTIME_PREFIXES.iter().any(|p| read.starts_with(p))
                    && initial.get(*read).is_some_and(|v| !v.is_null())
            });
        // Once one derivation read something uncertain, a later one may reuse
        // what it computed (a cached helper value) without reading it again.
        tainted |= !certain;
        let value = entry
            .get("v")
            .and_then(serde_json::Value::as_str)
            .filter(|text| text.len() <= MAX_VALUE_BYTES)
            .and_then(|text| serde_json::from_str::<serde_json::Value>(text).ok());
        match value {
            Some(value) if certain && !rejected.contains(key) => {
                kept.insert(key.to_owned(), value);
            }
            _ => {
                kept.remove(key);
                rejected.insert(key.to_owned());
            }
        }
        reads.clear();
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    fn initial(pairs: &[(&str, serde_json::Value)]) -> BTreeMap<String, serde_json::Value> {
        pairs.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect()
    }

    fn module(body: &str) -> String {
        format!(
            "(function(){{const g=globalThis;const __ae_g=g;g.Aether=g.Aether||{{}};\
             g.Aether.helpers=g.Aether.helpers||{{}};const Aether=g.Aether;{{{body}}}}})();"
        )
    }

    fn derive(body: &str) -> String {
        module(&format!(
            "const __ae_derive=()=>{{{body}}};\
             try{{__ae_g.Aether.helpers[\"__ae_derive\"]=__ae_derive;}}catch(e){{}}__ae_derive();"
        ))
    }

    #[test]
    fn a_pure_helper_over_compiled_state_is_seeded() {
        let mut state = initial(&[
            ("house", serde_json::json!({"sun": {"hourOfDay": 14.5}, "season": "summer"})),
            ("__ae_derived_clock_1", serde_json::Value::Null),
        ]);
        let src = derive(
            "function pad(n){return String(n).padStart(2,'0');} \
             function fmt(h,s){const hh=Math.floor(h);const mm=Math.round((h-hh)*60);\
             let out=pad(hh)+':'+pad(mm);for(let i=0;i<1;i++){out+=' \u{2022} '+s;}return out;} \
             const house=Aether.read(\"house\");\
             Aether.write(\"__ae_derived_clock_1\",fmt(house.sun.hourOfDay,house.season));",
        );
        seed_derived_state(&src, &mut state);
        assert_eq!(state["__ae_derived_clock_1"], serde_json::json!("14:30 \u{2022} summer"));
    }

    #[test]
    fn nondeterministic_or_host_dependent_derivations_stay_null() {
        for body in [
            "Aether.write(\"__ae_derived_a_1\", String(Date.now()));",
            "Aether.write(\"__ae_derived_a_1\", Math.random());",
            "Aether.write(\"__ae_derived_a_1\", typeof window);",
            "Aether.write(\"__ae_derived_a_1\", (1234.5).toLocaleString());",
            "Aether.write(\"__ae_derived_a_1\", String(Aether.sys && Aether.sys.platform));",
            "Aether.write(\"__ae_derived_a_1\", Aether.read(\"sys.platform\"));",
            "Aether.write(\"__ae_derived_a_1\", Aether.read(\"storage.name\"));",
            "Aether.write(\"__ae_derived_a_1\", Aether.read(\"orders\"));",
            "Aether.write(\"__ae_derived_a_1\", undefined);",
            "Aether.write(\"__ae_derived_a_1\", 1/0);",
            "Aether.write(\"__ae_derived_a_1\", new Map());",
            "Aether.write(\"__ae_derived_a_1\", () => 1);",
            "for(;;){}",
            "function f(n){return f(n+1);} Aether.write(\"__ae_derived_a_1\", f(0));",
            "throw new Error('x');",
        ] {
            let mut state = initial(&[
                ("orders", serde_json::Value::Null),
                ("storage.name", serde_json::json!("ada")),
                ("__ae_derived_a_1", serde_json::Value::Null),
            ]);
            seed_derived_state(&derive(body), &mut state);
            assert_eq!(state["__ae_derived_a_1"], serde_json::Value::Null, "{body}");
        }
    }

    #[test]
    fn a_state_initializer_abandons_the_run() {
        let mut state = initial(&[
            ("n", serde_json::json!(2)),
            ("m", serde_json::Value::Null),
            ("__ae_derived_a_1", serde_json::Value::Null),
        ]);
        let src = module(
            "if (Aether.read(\"m\") == null) Aether.write(\"m\", 3);\
             const __ae_derive=()=>{Aether.write(\"__ae_derived_a_1\", Aether.read(\"n\") * 2);};\
             try{__ae_g.Aether.helpers[\"__ae_derive\"]=__ae_derive;}catch(e){}__ae_derive();",
        );
        seed_derived_state(&src, &mut state);
        assert_eq!(state["__ae_derived_a_1"], serde_json::Value::Null);
    }

    #[test]
    fn derived_inputs_chain_and_a_tainted_one_taints_its_readers() {
        let mut state = initial(&[
            ("n", serde_json::json!(2)),
            ("__ae_derived_a_1", serde_json::Value::Null),
            ("__ae_derived_b_2", serde_json::Value::Null),
            ("__ae_derived_c_3", serde_json::Value::Null),
            ("__ae_derived_d_4", serde_json::Value::Null),
        ]);
        let src = derive(
            "Aether.write(\"__ae_derived_a_1\", Aether.read(\"n\") * 2);\
             Aether.write(\"__ae_derived_b_2\", Aether.read(\"__ae_derived_a_1\") + 1);\
             Aether.write(\"__ae_derived_c_3\", Aether.read(\"sys.viewportWidth\") || 390);\
             Aether.write(\"__ae_derived_d_4\", Aether.read(\"__ae_derived_c_3\"));",
        );
        seed_derived_state(&src, &mut state);
        assert_eq!(state["__ae_derived_a_1"], serde_json::json!(4));
        assert_eq!(state["__ae_derived_b_2"], serde_json::json!(5));
        assert_eq!(state["__ae_derived_c_3"], serde_json::Value::Null);
        assert_eq!(state["__ae_derived_d_4"], serde_json::Value::Null);
    }

    #[test]
    fn host_values_captured_while_the_module_loads_abandon_the_run() {
        for top in [
            // The prelude's `Dimensions.get()` / `Platform.OS` read `Aether.sys`.
            "const width = (Aether.sys && Aether.sys.viewportWidth) || 390;",
            "const n0 = Aether.read(\"n\");",
        ] {
            let mut state = initial(&[
                ("n", serde_json::json!(2)),
                ("__ae_derived_a_1", serde_json::Value::Null),
            ]);
            let src = module(&format!(
                "{top} const __ae_derive=()=>{{Aether.write(\"__ae_derived_a_1\", Aether.read(\"n\") * 2);}};\
                 try{{__ae_g.Aether.helpers[\"__ae_derive\"]=__ae_derive;}}catch(e){{}}__ae_derive();"
            ));
            seed_derived_state(&src, &mut state);
            assert_eq!(state["__ae_derived_a_1"], serde_json::Value::Null, "{top}");
        }
    }

    #[test]
    fn host_globals_the_clients_define_are_never_read_as_absent() {
        for body in [
            "Aether.write(\"__ae_derived_a_1\", globalThis.innerWidth || 390);",
            "Aether.write(\"__ae_derived_a_1\", (12n).toLocaleString());",
            "Aether.write(\"__ae_derived_a_1\", Aether.read(\"sys\").theme);",
            "Aether.write(\"__ae_derived_a_1\", Aether.read(\"_active_studies\"));",
        ] {
            let mut state = initial(&[
                ("sys", serde_json::json!({"theme": "dark"})),
                ("_active_studies", serde_json::json!(["x"])),
                ("__ae_derived_a_1", serde_json::Value::Null),
            ]);
            seed_derived_state(&derive(body), &mut state);
            assert_eq!(state["__ae_derived_a_1"], serde_json::Value::Null, "{body}");
        }
    }

    #[test]
    fn the_module_runs_strict_and_within_a_deterministic_budget() {
        for body in [
            // An undeclared assignment throws on the web, which runs strict.
            "total = 1; Aether.write(\"__ae_derived_a_1\", total);",
            // Nested loops in separate frames: within the per-frame loop
            // limit, past the total budget.
            "function inner(){let s=0;for(let j=0;j<90000;j++){s+=j;}return s;} \
             let t=0;for(let i=0;i<90000;i++){t+=inner();} Aether.write(\"__ae_derived_a_1\", t);",
        ] {
            let mut state = initial(&[("__ae_derived_a_1", serde_json::Value::Null)]);
            seed_derived_state(&derive(body), &mut state);
            assert_eq!(state["__ae_derived_a_1"], serde_json::Value::Null, "{body}");
        }
    }

    #[test]
    fn reads_share_one_copy_and_an_uncertain_derivation_taints_the_rest() {
        let mut state = initial(&[
            ("rows", serde_json::json!([3, 1, 2])),
            ("__ae_derived_a_1", serde_json::Value::Null),
            ("__ae_derived_b_2", serde_json::Value::Null),
        ]);
        // The web's store returns the live value: a sort in one derivation is
        // seen by the next.
        let src = derive(
            "Aether.write(\"__ae_derived_a_1\", Aether.read(\"rows\").sort()[0]);\
             Aether.write(\"__ae_derived_b_2\", Aether.read(\"rows\").join(\",\"));",
        );
        seed_derived_state(&src, &mut state);
        assert_eq!(state["__ae_derived_a_1"], serde_json::json!(1));
        assert_eq!(state["__ae_derived_b_2"], serde_json::json!("1,2,3"));

        let mut state = initial(&[
            ("__ae_derived_a_1", serde_json::Value::Null),
            ("__ae_derived_b_2", serde_json::Value::Null),
        ]);
        let src = derive(
            "let cache; function cfg(){ if (!cache) cache = Aether.read(\"sys.viewportWidth\") || 390; return cache; }\
             Aether.write(\"__ae_derived_a_1\", cfg());\
             Aether.write(\"__ae_derived_b_2\", cfg() * 2);",
        );
        seed_derived_state(&src, &mut state);
        assert_eq!(state["__ae_derived_a_1"], serde_json::Value::Null);
        assert_eq!(state["__ae_derived_b_2"], serde_json::Value::Null);
    }

    #[test]
    fn a_proto_key_is_not_carried() {
        let mut state = initial(&[("__ae_derived_a_1", serde_json::Value::Null)]);
        let src = derive(
            "const o = JSON.parse('{\"__proto__\": {\"x\": 1}}'); Aether.write(\"__ae_derived_a_1\", o);",
        );
        seed_derived_state(&src, &mut state);
        assert_eq!(state["__ae_derived_a_1"], serde_json::Value::Null);
    }

    #[test]
    fn oversized_values_and_existing_seeds_are_left_alone() {
        let mut state = initial(&[
            ("__ae_derived_big_1", serde_json::Value::Null),
            ("__ae_derived_set_2", serde_json::json!("kept")),
        ]);
        let src = derive(
            "Aether.write(\"__ae_derived_big_1\", 'x'.repeat(20000));\
             Aether.write(\"__ae_derived_set_2\", 'other');",
        );
        seed_derived_state(&src, &mut state);
        assert_eq!(state["__ae_derived_big_1"], serde_json::Value::Null);
        assert_eq!(state["__ae_derived_set_2"], serde_json::json!("kept"));
    }
}
