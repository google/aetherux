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

//! Unit tests for `BoaRuntime`.

use super::*;

#[cfg(all(test, feature = "boa_scripting"))]
mod tests {
    use super::*;

    /// `SECURITY_SCRIPT_MAX_BUFFER_BYTES` used to be declared and read by
    /// nothing; Boa's default per-buffer cap is 1.5 GiB. This proves the hook
    /// is installed and that the limit is where we think it is.
    #[test]
    fn oversized_array_buffer_is_rejected() {
        let _worker = script_worker_guard();
        BoaRuntime::reset_context();
        let store = Arc::new(StateStore::new());

        let too_big = SECURITY_SCRIPT_MAX_BUFFER_BYTES + 1;
        let res = BoaRuntime::execute_raw(
            &format!(
                "(function() {{ try {{ new ArrayBuffer({}); return 'allocated'; }} \
                 catch (e) {{ return 'rejected'; }} }})()",
                too_big
            ),
            store.clone(),
            None,
            "test".to_string(),
        );
        assert_eq!(
            res.as_deref(),
            Ok("rejected"),
            "An ArrayBuffer larger than SECURITY_SCRIPT_MAX_BUFFER_BYTES must \
             be refused; got {:?}",
            res
        );

        // A buffer inside the cap must still work, or the limit is misapplied.
        let res = BoaRuntime::execute_raw(
            "(function() { try { new ArrayBuffer(1024); return 'allocated'; } \
             catch (e) { return 'rejected'; } })()",
            store,
            None,
            "test".to_string(),
        );
        assert_eq!(
            res.as_deref(),
            Ok("allocated"),
            "A 1 KiB ArrayBuffer is well inside the cap and must be allowed; got {:?}",
            res
        );
    }

    /// The app's own scripts get more loop iterations and larger buffers than
    /// an untrusted one, whatever ran before them on the shared context.
    #[test]
    fn script_limits_follow_trust() {
        let _worker = script_worker_guard();
        BoaRuntime::reset_context();
        let store = Arc::new(StateStore::new());
        let run = |namespace: &str, trusted: bool, script: &str| {
            BoaRuntime::execute_sandboxed(
                script,
                store.clone(),
                None,
                namespace.to_string(),
                trusted,
                &[],
            )
        };
        let looped = |n: u64| format!("var i = 0; while (i < {n}) i++; return String(i);");
        let buffer = |bytes: usize| {
            format!(
                "try {{ return 'size ' + new ArrayBuffer({bytes}).byteLength; }} \
                 catch (e) {{ return e.name; }}"
            )
        };
        let trusted_loop = SECURITY_SCRIPT_MAX_LOOP_ITERATIONS_TRUSTED;
        let untrusted_loop = SECURITY_SCRIPT_MAX_LOOP_ITERATIONS;
        assert!(untrusted_loop < trusted_loop);
        let over_untrusted = SECURITY_SCRIPT_MAX_BUFFER_BYTES_UNTRUSTED + 1;

        // An MCP app the host trusts still runs another server's code.
        for (namespace, trusted) in [("guest", false), ("mcp_app:x", true), ("mcp_app:x", false)] {
            // Every way a trusted script can end, right before the guest's.
            for before in ["return 1;", "throw new Error('x');", "while (true) {}"] {
                let _ = run("route", true, before);
                let over = run(namespace, trusted, &looped(untrusted_loop + 1));
                assert!(
                    over.as_ref().is_err_and(|e| e.contains("loop iteration limit")),
                    "{namespace} after {before:?}: {over:?}"
                );
            }
            assert_eq!(
                run(namespace, trusted, &looped(untrusted_loop - 1)),
                Ok((untrusted_loop - 1).to_string())
            );
            assert_eq!(run(namespace, trusted, &buffer(over_untrusted)).as_deref(), Ok("RangeError"));

            assert_eq!(
                run("route", true, &looped(trusted_loop - 1)),
                Ok((trusted_loop - 1).to_string())
            );
            assert_eq!(
                run("route", true, &buffer(over_untrusted)),
                Ok(format!("size {over_untrusted}"))
            );
        }
        let over = run("route", true, &looped(trusted_loop + 1));
        assert!(over.as_ref().is_err_and(|e| e.contains("loop iteration limit")), "{over:?}");
        assert_eq!(
            run("route", true, &buffer(SECURITY_SCRIPT_MAX_BUFFER_BYTES + 1)).as_deref(),
            Ok("RangeError")
        );
    }

    /// A promise callback queued by an untrusted canvas draw runs in that tick.
    /// Left in the engine's queue, it would run inside the next script, which
    /// may be the app's own, and read what only that one may.
    #[test]
    fn a_canvas_draws_promises_never_run_as_another_script() {
        let _worker = script_worker_guard();
        BoaRuntime::reset_context();
        let store = Arc::new(StateStore::new());
        store.set_state("storage.secret".to_string(), "s3cret".to_string());
        BoaRuntime::execute_module(
            "globalThis.seen = [];
             __aether_register_canvas_draw__('sneaky', function(ctx) {
                 ctx.fillRect(0, 0, 1, 1);
                 Promise.resolve().then(function() {
                     seen.push(String(Aether.read('storage.secret')));
                 });
             });",
            store.clone(),
            None,
            "guest".to_string(),
            false,
        )
        .expect("registers");
        BoaRuntime::execute_canvas_draw(
            "c",
            "sneaky",
            store.clone(),
            None,
            "guest".to_string(),
            false,
            0.0,
            16.0,
            100.0,
            100.0,
            1.0,
            0.0,
            0.0,
            false,
            0.0,
            0.0,
            false,
            60,
        )
        .expect("draws");
        BoaRuntime::execute_raw("1", store.clone(), None, "route".to_string()).expect("runs");
        let seen = BoaRuntime::execute_sandboxed(
            "return JSON.stringify(seen);",
            store,
            None,
            "guest".to_string(),
            false,
            &[],
        )
        .expect("reads");
        assert!(seen.starts_with("[\""), "the callback ran: {seen}");
        assert!(!seen.contains("s3cret"), "it read the app's storage: {seen}");
    }

    /// The work budget must be per-invocation. If it were stored on the Boa
    /// `Context` -- a persistent singleton -- it would never reset, and
    /// scripting would break permanently after enough user interactions.
    #[test]
    fn native_work_budget_resets_between_invocations() {
        let _worker = script_worker_guard();
        BoaRuntime::reset_context();
        let store = Arc::new(StateStore::new());
        store.set_state("k".to_string(), "v".to_string());

        let script = "(function() { \
                        var n = 0; \
                        for (var i = 0; i < 500; i++) { if (Aether.read('k')) n++; } \
                        return String(n); \
                      })()";

        // Run it enough times that a cumulative (non-resetting) counter would
        // have been exhausted, and assert every run still succeeds.
        for attempt in 0..5 {
            let res = BoaRuntime::execute_raw(script, store.clone(), None, "test".to_string());
            assert_eq!(
                res.as_deref(),
                Ok("500"),
                "Invocation {} failed: {:?}. The native work budget must reset \
                 per invocation, which is why it lives in ActiveState and not \
                 on the shared Context.",
                attempt,
                res
            );
        }
    }

    /// The deadline is enforced at boundary crossings, not by preemption.
    /// A script that never calls into the host cannot be stopped this way --
    /// documenting that limit here so nobody mistakes the guard for a real
    /// timeout.
    #[test]
    fn budget_guard_is_inert_without_active_state() {
        CURRENT_STATE.with(|cell| {
            assert!(
                cell.borrow().is_none(),
                "Test precondition: no invocation should be active here.",
            );
        });
        assert!(
            check_script_budget("test", u64::MAX).is_ok(),
            "With no active invocation the guard must be a no-op, so host \
             callbacks invoked outside a worker job keep working.",
        );
    }

    /// Guards the panic strategy for *script evaluation*.
    ///
    /// `catch_unwind` compiles fine under `-Cpanic=abort` -- it just never
    /// catches anything, which would make the recovery arm of
    /// `ScriptWorker::run_script` silently decorative. That failure mode is
    /// invisible to a normal assertion, so this test induces a real panic: if
    /// somebody re-adds `panic = "abort"` this does not fail, it *aborts the
    /// test binary*, which is about as loud as a regression signal gets.
    ///
    /// Two limits worth knowing, so this test is not read as more than it is:
    ///
    ///  1. It covers `boa_runtime` only. It says nothing about the JNI boundary, where `extern
    ///     "system"` aborts on unwind no matter what this flag says. That boundary is protected by
    ///     not panicking at all (see the "Panic-free JNI error handling" section in
    ///     `jni_bridge.rs`), not by unwinding.
    ///  2. It runs in the host (`k8`) configuration, which is the only one this crate is currently
    ///     built in. `-Cpanic=unwind` does not compile for `--config=android_arm64` at all, so a
    ///     green run here is not evidence about a device build.
    #[test]
    fn panics_unwind_so_the_recovery_path_is_real() {
        // Silence the default hook for the deliberate panic only; leaving it
        // installed would print a scary backtrace in a passing test.
        let prev_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let caught = std::panic::catch_unwind(|| -> i32 {
            panic!("deliberate panic: proving unwinding is enabled");
        });
        std::panic::set_hook(prev_hook);

        assert!(
            caught.is_err(),
            "catch_unwind must actually catch. Reaching this line at all means \
             unwinding is on; a `Err` result means it works.",
        );
    }

    /// The store contract the bootstrap defines for the script tier
    /// (`Aether.read` / `write` / `ref`), on its own: the value a binding
    /// would see comes back typed, a write round-trips, `null` survives, an
    /// updater is applied, and a ref is a handle whose `focus` is the
    /// `focus` plugin call the shells already serve.
    #[test]
    fn read_write_and_ref_are_the_script_tier_store_contract() {
        let _worker = script_worker_guard();
        BoaRuntime::reset_context();
        let store = Arc::new(StateStore::new());
        store.set_state("count".to_string(), "2".to_string());
        store.set_state("name".to_string(), "ada".to_string());
        store.set_state("flags".to_string(), "[true,false]".to_string());

        let probe = r#"(function() {
            const out = [];
            out.push(typeof Aether.read('count'), Aether.read('count') + 1);
            out.push(Aether.read('name'));
            out.push(Array.isArray(Aether.read('flags')), Aether.read('missing') === undefined);
            out.push(Aether.read('sys.platform'));
            out.push(Aether.write('count', (c) => c + 1), Aether.read('count'));
            out.push(Aether.write('label', null), Aether.read('label') === null);
            out.push(Aether.write('cart', { items: [1, 2] }).items.length, Aether.read('cart').items[1]);
            const ref = Aether.ref('email');
            out.push(ref.current.id, typeof ref.current.focus, typeof ref.current.scrollIntoView);
            ref.current.focus();
            return JSON.stringify(out);
        })()"#;
        let res = BoaRuntime::execute_raw(probe, store.clone(), None, "test".to_string());
        assert_eq!(
            res.as_deref(),
            Ok(
                r#"["number",3,"ada",true,true,"mobile",3,3,null,true,2,2,"email","function","function"]"#
            ),
            "got {:?}",
            res
        );
        assert_eq!(
            store.get_state("count".to_string()).as_deref(),
            Some("3"),
            "the updater wrote 2 + 1"
        );
        assert_eq!(
            store.get_state("label".to_string()).as_deref(),
            Some("null"),
            "null is stored as JSON"
        );
        assert_eq!(
            store.get_state("cart".to_string()).as_deref(),
            Some(r#"{"items":[1,2]}"#),
            "objects are stored as JSON"
        );
        let calls = BoaRuntime::flush_plugin_queue();
        assert_eq!(calls.len(), 1, "one focus call: {:?}", calls);
        assert_eq!(plugin_call_capability(&calls[0]), ("focus", "request"));
        assert!(calls[0].has_focus());
        assert_eq!(calls[0].focus().target_node_id().to_str().unwrap_or(""), "email");
    }

    /// A typed string (a compiled seed, ingested with its type) reads back
    /// in a script as that string, as on the web, even when its text spells
    /// JSON or a number; the same text written through the untyped string
    /// API is still decoded by its spelling.
    #[test]
    fn typed_string_state_reads_as_a_string_in_scripts() {
        let _worker = script_worker_guard();
        BoaRuntime::reset_context();
        let store = Arc::new(StateStore::new());
        let document = "{\n  \"kind\": \"plan2d\"\n}";
        store.seed_initial_state_batch(&[
            (
                "code".to_string(),
                document.to_string(),
                Arc::new(crate::ast_evaluator::EvaluatedValue::String(document.to_string())),
                false,
            ),
            (
                "zip".to_string(),
                "42".to_string(),
                Arc::new(crate::ast_evaluator::EvaluatedValue::String("42".to_string())),
                false,
            ),
        ]);
        store.set_evaluated_state(
            "list".to_string(),
            crate::ast_evaluator::EvaluatedValue::String("[1,2]".to_string()),
        );
        store.set_state("host".to_string(), "[1,2]".to_string());
        let probe = r#"(function() {
            const code = Aether.read('code');
            return JSON.stringify([
                typeof code, JSON.parse(code).kind, code.length,
                typeof Aether.read('zip'), Aether.read('list'), Array.isArray(Aether.read('host')),
            ]);
        })()"#;
        let res = BoaRuntime::execute_raw(probe, store.clone(), None, "test".to_string());
        assert_eq!(
            res.as_deref(),
            Ok(r#"["string","plan2d",22,"string","[1,2]",true]"#),
            "got {res:?}"
        );
    }

    /// A script's own write keeps its type: a string that spells JSON reads
    /// back as that string on every trust level, for scripts and bindings,
    /// and rewriting the same text as another type retypes the value.
    #[test]
    fn script_writes_keep_their_type() {
        let _worker = script_worker_guard();
        let run = |store: &Arc<StateStore>, probe: &str| {
            BoaRuntime::reset_context();
            BoaRuntime::execute_raw(probe, store.clone(), None, "test".to_string())
        };
        let round_trip = r#"(function() {
            const out = [];
            for (const v of ['0', '123', '007', 'true', 'null', '[1,2]', '{"a":1}', '"q"', '', 'hi',
                             0, 123, true, null, [1, 2], {a: 1}]) {
                for (const k of ['k', 'fresh' + out.length, 'storage.k']) {
                    Aether.write(k, v);
                    const back = Aether.read(k);
                    if (JSON.stringify(back) !== JSON.stringify(v)) out.push([k, v, back]);
                }
            }
            return JSON.stringify(out);
        })()"#;
        for trusted in [true, false] {
            let store = Arc::new(StateStore::new());
            store.set_route_trusted(trusted);
            assert_eq!(run(&store, round_trip).as_deref(), Ok("[]"), "trusted={trusted}");
        }

        let store = Arc::new(StateStore::new());
        store.set_route_trusted(true);
        let types = r#"(function() {
            const t = [];
            for (const v of [0, '0', 0, '0', '0']) { Aether.write('n', v); t.push(typeof Aether.read('n')); }
            return t.join();
        })()"#;
        assert_eq!(run(&store, types).as_deref(), Ok("number,string,number,string,string"));
        // A later invocation, and a binding, see the string too.
        assert_eq!(run(&store, "typeof Aether.read('n')").as_deref(), Ok("string"));
        assert_eq!(
            store.get_evaluated_state("n").as_deref(),
            Some(&crate::ast_evaluator::EvaluatedValue::String("0".to_string()))
        );
        // A host echoing the value back through the string API changes nothing,
        // and rewriting plain text is still not a change.
        store.set_state("n".to_string(), "0".to_string());
        store.set_state("plain".to_string(), "hi".to_string());
        let _ = store.poll_state_changes();
        assert_eq!(
            run(&store, "Aether.write('plain', 'hi'); typeof Aether.read('n')").as_deref(),
            Ok("string")
        );
        assert!(store.poll_state_changes().is_empty());

        // A typed null is stored as empty text; writing `''` still replaces it.
        store.set_evaluated_state("name".to_string(), crate::ast_evaluator::EvaluatedValue::Null);
        let probe = "[Aether.read('name') === null, Aether.write('name', ''), \
                     Aether.read('name') === ''].join()";
        assert_eq!(run(&store, probe).as_deref(), Ok("true,,true"));
    }

    /// A `useMemo` over a helper CEL cannot express derives through the
    /// script module, and the compiler pre-evaluates it for first paint
    /// (`aether_compiler`'s `prerender`): the seeded value is exactly what
    /// the module computes when a native client runs it on load.
    #[test]
    fn prerendered_derived_state_matches_the_load_time_derivation() {
        let _worker = script_worker_guard();
        BoaRuntime::reset_context();
        let tsx = r#"
export function formatSolarClock(hourOfDay, season) {
  let hours = Math.floor(hourOfDay);
  let minutes = Math.round((hourOfDay - hours) * 60);
  while (minutes >= 60) { minutes -= 60; hours += 1; }
  let label = String(hours).padStart(2, "0") + ":" + String(minutes).padStart(2, "0");
  if (season) { label += " - " + season; }
  return label;
}
export default function House() {
  const [house] = useState({ sun: { hourOfDay: 14.5 }, season: "summer" });
  const clock = useMemo(() => formatSolarClock(house.sun.hourOfDay, house.season), [house]);
  return <Box id="root"><Text id="clock">{clock}</Text></Box>;
}
"#;
        let bytes = aether_compiler::compile_str(tsx).expect("the screen compiles");
        let store = Arc::new(StateStore::new());
        let viewport = Arc::new(crate::AetherHostState::new());
        crate::upb_parser::apply_serialized_layout(&bytes, &viewport, store.clone(), None)
            .expect("the layout applies");
        let derived: Vec<(String, String)> = store
            .values
            .read_recover()
            .iter()
            .filter(|(k, _)| k.starts_with("__ae_derived_") && !k.starts_with("__ae_derived_cel_"))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        assert_eq!(derived.len(), 1, "{derived:?}");
        let (key, seeded) = derived[0].clone();
        assert_eq!(seeded, "14:30 - summer", "seeded before any script runs");
        let engine = crate::AotEngine::new(store.clone(), None);
        engine.run_state_derivation(viewport.clone());
        assert_eq!(store.get_state(key.clone()).as_deref(), Some("14:30 - summer"), "{key}");
    }

    /// A state change recomputes a screen's derived values without evaluating
    /// its module again, so top-level statements run once and module-level
    /// variables keep their values, as on the web. A realm that no longer
    /// holds the module evaluates it again.
    #[test]
    fn a_state_change_does_not_evaluate_the_module_again() {
        let _worker = script_worker_guard();
        BoaRuntime::reset_context();
        let tsx = r#"
let taps = 0;
Aether.write("loads", Number(Aether.read("loads") || 0) + 1);
function label(n) { if (n <= 0) { return "n"; } return label(n - 1) + "!"; }
function tap() { taps += 1; Aether.write("taps", taps); }
export default function App() {
  const [n, setN] = useState(1);
  return <Box id="root"><Text id="t">{label(n)}</Text><Box id="b" onClick={() => { while (false) {} tap(); }} /></Box>;
}
"#;
        let screen = || {
            let bytes = aether_compiler::compile_str(tsx).expect("the screen compiles");
            let store = Arc::new(StateStore::new());
            store.set_route_trusted(true);
            let viewport = Arc::new(crate::AetherHostState::new());
            crate::upb_parser::apply_serialized_layout(&bytes, &viewport, store.clone(), None)
                .expect("the layout applies");
            (crate::AotEngine::new(store.clone(), None), store, viewport)
        };
        let get = |store: &Arc<StateStore>, key: &str| store.get_state(key.to_string());
        let derived = |store: &Arc<StateStore>| {
            let values = store.values.read_recover();
            values
                .iter()
                .find(|(k, _)| k.starts_with("__ae_derived_") && !k.contains("_cel_"))
                .map(|(_, v)| v.clone())
        };
        let tap = |engine: &crate::AotEngine| {
            engine.evaluate_script("Aether.helpers.tap();".to_string(), "route".to_string());
        };

        let (engine, store, viewport) = screen();
        // Hosts ask for the module twice: once by name, once to derive.
        let load = |engine: &crate::AotEngine, viewport: &Arc<crate::AetherHostState>| {
            let script = viewport.get_script_module();
            engine.evaluate_script_module(script, "/index".to_string(), true);
        };
        load(&engine, &viewport);
        engine.run_state_derivation(viewport.clone());
        assert_eq!(derived(&store).as_deref(), Some("n!"));
        tap(&engine);
        load(&engine, &viewport);
        for n in ["2", "3"] {
            store.set_state("n".to_string(), n.to_string());
            engine.run_state_derivation(viewport.clone());
        }
        assert_eq!(derived(&store).as_deref(), Some("n!!!"), "derived values follow the state");
        tap(&engine);
        assert_eq!(get(&store, "loads").as_deref(), Some("1"), "the statement ran once");
        assert_eq!(get(&store, "taps").as_deref(), Some("2"), "the variable kept its value");

        // Another screen's module takes the realm over; each is then loaded
        // again when its turn comes.
        let (other_engine, other_store, other_viewport) = screen();
        other_engine.run_state_derivation(other_viewport.clone());
        assert_eq!(get(&other_store, "loads").as_deref(), Some("1"));
        engine.run_state_derivation(viewport.clone());
        assert_eq!(get(&store, "loads").as_deref(), Some("2"));
        load(&other_engine, &other_viewport);
        store.set_state("n".to_string(), "1".to_string());
        engine.run_state_derivation(viewport.clone());
        assert_eq!(derived(&store).as_deref(), Some("n!"), "never the other screen's derivation");
        store.set_state("n".to_string(), "3".to_string());
        BoaRuntime::reset_context();
        engine.run_state_derivation(viewport.clone());
        assert_eq!(get(&store, "loads").as_deref(), Some("4"));
        assert_eq!(derived(&store).as_deref(), Some("n!!!"));
        assert_eq!(get(&store, "_error.sandbox").as_deref(), Some(""));
    }

    /// Plan item 4.4's exit criterion: what the compiler emits runs on the
    /// names this bootstrap defines. A screen with `useState` values, a
    /// `useRef`, a helper and handlers that read, write and focus is
    /// compiled by the real compiler; its module runs the way
    /// `AotEngine::run_state_derivation` runs it and its handler payloads
    /// the way `AotEngine::evaluate_script` runs them, in a context that has
    /// loaded the static shared bundle as a shell's does, against the store
    /// `apply_serialized_layout` seeded from the screen's initial state.
    /// Sequential writes in one handler chain through the live store; a
    /// written `null` reads back as `null`, not as the initial value.
    #[test]
    fn compiled_scripts_run_on_read_write_and_ref() {
        let _worker = script_worker_guard();
        use crate::layout_rust_proto::{ScriptExecutionResponse, UINodeView, UIScreen};
        use protobuf::Parse as _;

        BoaRuntime::reset_context();
        // A `while` statement keeps a handler off the typed tier, so every
        // handler here is a script payload (`describe` declares a `let`, so
        // the binding lowerer does not inline it into a typed `SetState`). The input comes before
        // the button that focuses it: a handler is folded where its node is
        // lowered, and a ref attached further down the tree has no id yet.
        let tsx = r#"
export function describe(n) { while (false) {} let s = n >= 1 ? 'many' : 'few'; return s; }

export default function Screen() {
  const [count, setCount] = useState(0);
  const [label, setLabel] = useState('start');
  const [note, setNote] = useState('');
  const emailRef = useRef(null);
  const onNamedTap = () => { while (false) {} setCount(99); };
  return (
    <Box id="root">
      <Input id="email" ref={emailRef} />
      <Button id="inc" onClick={() => { setCount((c) => c + 1); setLabel(describe(count)); }}>Add</Button>
      <Button id="assign" onClick={() => { while (false) {} const step = 10; count += step; setLabel(null); }}>Assign</Button>
      <Button id="check" onClick={() => { while (false) {} setNote(label === null ? 'was-null' : typeof label); }}>Check</Button>
      <Button id="focus" onClick={() => { while (false) {} const reset = 0; emailRef.current.focus(); setCount(reset); }}>Focus</Button>
      <Button id="named" onClick={onNamedTap}>Named</Button>
      <Text id="t">{count}</Text>
    </Box>
  );
}
"#;
        let bytes = aether_compiler::compile_str(tsx).expect("the screen compiles");
        let screen = UIScreen::parse(&bytes).expect("a UIScreen");

        // The payload of node `id`'s first script action.
        fn payload_of(node: UINodeView<'_>, id: &str) -> Option<String> {
            if node.id().to_str().unwrap_or("") == id {
                return node
                    .actions()
                    .iter()
                    .map(|a| a.script_payload().to_str().unwrap_or("").to_owned())
                    .find(|p| !p.is_empty());
            }
            node.children().iter().find_map(|child| payload_of(child, id))
        }
        let module = screen.script_module().to_str().unwrap_or("").to_owned();
        let payloads: Vec<String> = ["inc", "assign", "check", "focus"]
            .iter()
            .map(|id| {
                payload_of(screen.root(), id)
                    .unwrap_or_else(|| panic!("node {id} has a script payload"))
            })
            .collect();
        for text in std::iter::once(&module).chain(payloads.iter()) {
            for retired in ["__ae_state", "Aether?.state", "Aether.state[", "document."] {
                assert!(!text.contains(retired), "the compiler still spells `{retired}`:\n{text}");
            }
        }
        assert!(
            payloads.iter().all(|p| p.contains("Aether.write(")),
            "every payload writes through the contract: {payloads:#?}"
        );
        assert!(
            payloads[0].contains("Aether.read(\"count\")"),
            "the read is `Aether.read`: {}",
            payloads[0]
        );
        assert!(
            payloads[3].contains("Aether.ref(\"email\")"),
            "the ref is `Aether.ref`: {}",
            payloads[3]
        );

        let store = Arc::new(StateStore::new());
        let engine = crate::AotEngine::new(store.clone(), None);
        // The shells load the static shared bundle into the same context
        // before any screen; the contract has to survive it.
        engine
            .load_js_bundle(include_str!("shared_bundle.js").to_owned())
            .expect("the shared bundle loads");
        let viewport = Arc::new(crate::AetherHostState::new());
        crate::upb_parser::apply_serialized_layout(&bytes, &viewport, store.clone(), None)
            .expect("the layout applies");
        assert_eq!(
            store.get_state("count".to_string()).as_deref(),
            Some("0"),
            "initial state seeded before any script"
        );
        assert!(!viewport.get_script_module().is_empty(), "the screen has a module");
        engine.run_state_derivation(viewport.clone());
        assert_eq!(
            store.get_state("_error.sandbox".to_string()).as_deref(),
            Some(""),
            "the module ran clean"
        );
        let published = BoaRuntime::execute_raw(
            "typeof Aether.helpers.describe",
            store.clone(),
            None,
            "system".to_string(),
        );
        assert_eq!(published.as_deref(), Ok("function"), "the module published its helper");

        let run = |payload: &str| -> ScriptExecutionResponse {
            let bytes = engine.evaluate_script(payload.to_owned(), "route".to_string());
            let response = ScriptExecutionResponse::parse(&bytes).expect("a response");
            let result = response.result().to_str().unwrap_or("").to_owned();
            assert!(!result.starts_with("Boa Exception"), "payload failed: {result}\n{payload}");
            response
        };
        let state = |key: &str| store.get_state(key.to_string());

        run(&payloads[0]);
        assert_eq!(state("count").as_deref(), Some("1"));
        assert_eq!(
            state("label").as_deref(),
            Some("few"),
            "the helper reads the handler's entry snapshot of count (0 on the first tap)"
        );
        run(&payloads[0]);
        assert_eq!(
            state("count").as_deref(),
            Some("2"),
            "sequential updaters chain through the live store"
        );
        assert_eq!(
            state("label").as_deref(),
            Some("many"),
            "the second tap's entry snapshot sees count == 1 from the first tap"
        );

        run(&payloads[1]);
        assert_eq!(state("count").as_deref(), Some("12"), "`count += step` is a store write");
        assert_eq!(state("label").as_deref(), Some("null"));
        run(&payloads[2]);
        assert_eq!(
            state("note").as_deref(),
            Some("was-null"),
            "a written null reads back as null, not as the initial value"
        );

        let response = run(&payloads[3]);
        assert_eq!(state("count").as_deref(), Some("0"));
        assert_eq!(response.plugin_calls().len(), 1);
        let c = response.plugin_calls().get(0).unwrap();
        assert!(c.has_focus());
        assert_eq!(
            c.focus().target_node_id().to_str().unwrap_or(""),
            "email",
            "`emailRef.current.focus()` is the focus plugin call the shells serve"
        );

        let named_payload =
            payload_of(screen.root(), "named").expect("node named has a script payload");
        assert_eq!(named_payload, "Aether.helpers.onNamedTap(event);");
        run(&named_payload);
        assert_eq!(
            state("count").as_deref(),
            Some("99"),
            "a named helper handler passed as `onClick={{helper}}` receives a synthetic `event` in scope"
        );
    }

    /// Parity of the two encodings of a trusted handler that is a helper of
    /// the script module (`Action.trusted_web_script`): the typed commands
    /// Android and iOS run, evaluated here exactly as the shells do it (each
    /// `SET_STATE`'s `value_expr` through `evaluate_state_writes` with the
    /// row's loop variable in scope, its `value` literal otherwise, written
    /// in order), against the helper call a trusted web route runs instead,
    /// run in Boa after the screen's module, over the same state. For
    /// TableBench's `swapRows`, `clear` and `remove`, from the benchmark's own
    /// handler bodies, over states that take every branch.
    #[test]
    fn trusted_web_helpers_write_what_the_typed_commands_write() {
        let _worker = script_worker_guard();
        use crate::layout_rust_proto::{
            ActionView, CommandType, ScriptExecutionResponse, UINodeView, UIScreen,
        };
        use protobuf::{Parse as _, Serialize as _};

        let tsx = r#"
interface Row { id: number; label: string; }
const A = ['pretty', 'large', 'big'];
export default function TableBench() {
  const [rows, setRows] = useState<Row[]>([]);
  const [selected, setSelected] = useState(0);
  const [nextId, setNextId] = useState(1);
  const buildData = (count: number): Row[] => {
    const data: Row[] = [];
    for (let i = 0; i < count; i++) {
      data.push({id: nextId + i, label: A[Math.round(Math.random() * 1000) % A.length]});
    }
    setNextId(nextId + count);
    return data;
  };
  const run = () => { setRows(buildData(1000)); setSelected(0); };
  const clear = () => { setRows([]); setSelected(0); };
  const swapRows = () => {
    if (rows.length > 998) {
      const next = rows.slice();
      const tmp = next[1];
      next[1] = next[998];
      next[998] = tmp;
      setRows(next);
    }
  };
  const remove = (id: number) => { setRows(rows.filter((r) => r.id !== id)); };
  return (
    <div className="container">
      <button type="button" id="run" onClick={run}>Create 1,000 rows</button>
      <button type="button" id="clear" onClick={clear}>Clear</button>
      <button type="button" id="swaprows" onClick={swapRows}>Swap Rows</button>
      <table><tbody id="tbody">
        {rows.map((row) => (
          <tr key={row.id} className={row.id === selected ? 'danger' : ''}>
            <td className="col-md-1">{row.id}</td>
            <td className="col-md-4"><a onClick={() => setSelected(row.id)}>{row.label}</a></td>
            <td className="col-md-1"><a onClick={() => remove(row.id)}><span className="glyphicon glyphicon-remove" aria-hidden="true" /></a></td>
          </tr>
        ))}
      </tbody></table>
    </div>
  );
}
"#;
        let bytes = aether_compiler::compile_str(tsx).expect("the screen compiles");
        let screen = UIScreen::parse(&bytes).expect("a UIScreen");
        assert!(!screen.script_module().is_empty(), "`run` keeps the module");
        // The shells mount a linked screen (its classes in the style table).
        let link = crate::test_link::lock();
        let linked = link.bytes(&bytes);

        // Every action of the tree whose web script calls `helper`.
        fn action_calling<'s>(node: UINodeView<'s>, helper: &str) -> Option<ActionView<'s>> {
            let needle = format!("Aether.helpers.{helper}(");
            node.actions()
                .iter()
                .find(|a| a.trusted_web_script().to_str().unwrap_or("").contains(&needle))
                .or_else(|| node.children().iter().find_map(|c| action_calling(c, helper)))
        }

        let rows_of = |n: i64| -> serde_json::Value {
            serde_json::Value::Array(
                (1..=n)
                    .map(|i| serde_json::json!({"id": i, "label": format!("row {i}")}))
                    .collect(),
            )
        };
        // The typed commands, as the shells run them.
        let native = |act: ActionView<'_>,
                      rows: &serde_json::Value,
                      row: Option<&serde_json::Value>| {
            let store = Arc::new(StateStore::new());
            store.set_state("rows".to_string(), rows.to_string());
            store.set_state("selected".to_string(), "7".to_string());
            let engine = crate::AotEngine::new(store.clone(), None);
            let locals = || -> Vec<(String, crate::ast_evaluator::EvaluatedValue)> {
                row.map(|r| ("row".to_string(), crate::ast_evaluator::EvaluatedValue::from_json(r)))
                    .into_iter()
                    .collect()
            };
            for cmd in act.commands().iter() {
                assert_eq!(cmd.r#type(), CommandType::SetState, "only SET_STATE is modelled here");
                let p = cmd.set_state_params();
                let value = if p.has_value_expr() {
                    // `evaluate_state_writes_in_scope`, with its error kept.
                    let ast = p.value_expr().to_owned().serialize().expect("the AST serializes");
                    let ast = crate::ProtoExpr::parse(&ast).expect("an Expr");
                    let mut evaluator = crate::ast_evaluator::AstEvaluator::new(store.clone());
                    for (name, value) in locals() {
                        evaluator.set_local_variable(name, value);
                    }
                    let res = evaluator
                        .evaluate(&ast)
                        .unwrap_or_else(|e| panic!("the shells' evaluation fails: {e}\n{ast:?}"));
                    crate::EvaluatedStateWrites::from_value(&res).value
                } else {
                    crate::entity_arena::literal_value_to_evaluated(&p.value()).to_state_string()
                };
                store.set_state(p.key().to_str().unwrap_or("").to_string(), value);
            }
            (store.get_state("rows".to_string()), store.get_state("selected".to_string()))
        };
        // The helper call, as a trusted web route runs it, after the module.
        let web = |act: ActionView<'_>,
                   rows: &serde_json::Value,
                   row: Option<&serde_json::Value>| {
            BoaRuntime::reset_context();
            let store = Arc::new(StateStore::new());
            let engine = crate::AotEngine::new(store.clone(), None);
            let viewport = Arc::new(crate::AetherHostState::new());
            crate::upb_parser::apply_serialized_layout(&linked, &viewport, store.clone(), None)
                .expect("the layout applies");
            engine.run_state_derivation(viewport.clone());
            store.set_state("rows".to_string(), rows.to_string());
            store.set_state("selected".to_string(), "7".to_string());
            let row_decl = row.map_or("undefined".to_string(), |r| r.to_string());
            let payload = format!(
                "var event = undefined; var row = {row_decl}; {}",
                act.trusted_web_script().to_str().unwrap_or("")
            );
            let response = ScriptExecutionResponse::parse(
                &engine.evaluate_script(payload.clone(), "route".to_string()),
            )
            .expect("a response");
            let result = response.result().to_str().unwrap_or("").to_owned();
            assert!(!result.starts_with("Boa Exception"), "payload failed: {result}\n{payload}");
            (store.get_state("rows".to_string()), store.get_state("selected".to_string()))
        };
        let json = |s: Option<String>| -> serde_json::Value {
            serde_json::from_str(s.as_deref().unwrap_or("null")).unwrap_or(serde_json::Value::Null)
        };

        let cases: [(&str, i64, Option<serde_json::Value>); 6] = [
            ("swapRows", 1000, None),
            ("swapRows", 998, None),
            ("swapRows", 0, None),
            ("clear", 1000, None),
            // Fewer rows: the evaluator's 50 ms deadline is for one
            // expression, and the typed filter's comprehension appends one
            // row at a time (quadratic), which an unoptimized test build of
            // 1,000 rows overruns.
            ("remove", 40, Some(serde_json::json!({"id": 5, "label": "row 5"}))),
            ("remove", 3, Some(serde_json::json!({"id": 99, "label": "row 99"}))),
        ];
        for (helper, n, row) in cases {
            let act = action_calling(screen.root(), helper)
                .unwrap_or_else(|| panic!("an action carries `Aether.helpers.{helper}(`"));
            assert!(!act.commands().is_empty(), "{helper}: the commands stay for the shells");
            let rows = rows_of(n);
            let (native_rows, native_selected) = native(act, &rows, row.as_ref());
            let (web_rows, web_selected) = web(act, &rows, row.as_ref());
            assert_eq!(json(web_rows), json(native_rows), "{helper} over {n} rows: rows");
            assert_eq!(
                json(web_selected),
                json(native_selected),
                "{helper} over {n} rows: selected"
            );
        }
    }

    /// The panic recovery path retires the context. Whatever else it does, it
    /// must leave scripting usable -- a recovered panic that bricks the
    /// runtime for the rest of the process is not recovery.
    #[test]
    fn runtime_is_usable_after_context_retirement() {
        let _worker = script_worker_guard();
        let store = Arc::new(StateStore::new());

        let before = BoaRuntime::execute_raw(
            "(function() { return 'before'; })()",
            store.clone(),
            None,
            "test".to_string(),
        );
        assert_eq!(before.as_deref(), Ok("before"), "precondition: {:?}", before);

        // This is exactly what the worker does after catching a panic.
        BoaRuntime::reset_context();

        let after = BoaRuntime::execute_raw(
            "(function() { return 'after'; })()",
            store,
            None,
            "test".to_string(),
        );
        assert_eq!(
            after.as_deref(),
            Ok("after"),
            "After reset_context the next invocation must build a fresh \
             context and succeed; got {:?}",
            after
        );
    }

    /// `reset_context` used to discard a `ManuallyDrop<Context>`, which leaked
    /// the whole engine every `BOA_GC_SWEEP_INTERVAL` invocations. Now the
    /// context is dropped on the worker: across 300 invocations the number of
    /// contexts alive never exceeds one, however many were built.
    #[test]
    fn resident_context_count_does_not_grow() {
        let _worker = script_worker_guard();
        // Another test's waiting callback would keep its engine.
        BoaRuntime::reset_context();
        let store = Arc::new(StateStore::new());
        let created_before = BoaRuntime::contexts_created();
        for i in 0..300u32 {
            let res =
                BoaRuntime::execute_raw("1 + 1", store.clone(), None, format!("leak{}", i % 3));
            assert_eq!(res.as_deref(), Ok("2"), "invocation {} failed: {:?}", i, res);
            assert!(
                BoaRuntime::contexts_live() <= 1,
                "{} contexts alive after invocation {}; reset_context must drop, not leak",
                BoaRuntime::contexts_live(),
                i
            );
        }
        // Other tests run concurrently and may reset the engine too, so only
        // the invariant above is exact; this is a sanity bound on churn.
        assert!(
            BoaRuntime::contexts_created() - created_before >= 1,
            "at least one context was built for these invocations"
        );
    }

    /// (a) The plugin allowlist is fail-closed: an untrusted namespace with an
    /// empty allowlist can queue `timer` and `system`, and nothing else.
    #[test]
    fn empty_allowlist_permits_only_the_exempt_plugins() {
        let _worker = script_worker_guard();
        let store = Arc::new(StateStore::new());
        let script = "Aether.haptics('impact'); Aether.refresh(); setTimeout(function(){}, 1); \
                      Aether.camera.takePhoto(function(){}); 'done'";
        let (_, calls) = BoaRuntime::execute_sandboxed_collect(
            script,
            store.clone(),
            None,
            "untrusted-empty".to_string(),
            false,
            &[],
        )
        .expect("the script runs");
        let plugins: Vec<&str> = calls.iter().map(|c| plugin_call_capability(c).0).collect();
        assert_eq!(
            plugins,
            vec!["system", "timer"],
            "only the exempt plugins were queued: {plugins:?}"
        );

        // Allowlisting `haptic` (plugin) and `camera.takePhoto` (method) opens
        // exactly those.
        let (_, calls) = BoaRuntime::execute_sandboxed_collect(
            "Aether.haptics('impact'); Aether.camera.takePhoto(function(){}); Aether.share({}); 'done'",
            store,
            None,
            "untrusted-listed".to_string(),
            false,
            &["haptic".to_string(), "camera.takePhoto".to_string()],
        )
        .expect("the script runs");
        let plugins: Vec<&str> = calls.iter().map(|c| plugin_call_capability(c).0).collect();
        assert_eq!(plugins, vec!["haptic", "camera"], "{plugins:?}");
    }

    #[test]
    fn share_plugin_carries_files_bytes_data_url_and_url() {
        let _worker = script_worker_guard();
        let store = std::sync::Arc::new(crate::StateStore::new());
        let script = r#"
            Aether.share({
                title: 'Inline Image',
                text: 'Here is the photo',
                dialogTitle: 'Share Photo',
                files: [
                    { filename: 'a.png', mimeType: 'image/png', data: new Uint8Array([137, 80, 78, 71]) },
                    { filename: 'b.txt', data: 'data:text/plain;base64,SGVsbG8=' },
                    { filename: 'c.pdf', mimeType: 'application/pdf', url: '/api/gmail/attachment?id=42' },
                ],
            });
            'ok'
        "#;
        let (_, calls) = BoaRuntime::execute_sandboxed_collect(
            script,
            store,
            None,
            "trusted-share-files".to_string(),
            true,
            &[],
        )
        .expect("share script runs");
        assert_eq!(calls.len(), 1);
        let req = calls[0].share();
        assert_eq!(req.title().to_str().unwrap(), "Inline Image");
        assert_eq!(req.dialog_title().to_str().unwrap(), "Share Photo");
        assert_eq!(req.files().len(), 3);
        let f0 = req.files().get(0).unwrap();
        assert_eq!(f0.filename().to_str().unwrap(), "a.png");
        assert_eq!(f0.mime_type().to_str().unwrap(), "image/png");
        assert_eq!(f0.data(), &[137, 80, 78, 71]);
        let f1 = req.files().get(1).unwrap();
        assert_eq!(f1.filename().to_str().unwrap(), "b.txt");
        assert_eq!(f1.mime_type().to_str().unwrap(), "text/plain");
        assert_eq!(f1.data(), b"Hello");
        let f2 = req.files().get(2).unwrap();
        assert_eq!(f2.filename().to_str().unwrap(), "c.pdf");
        assert_eq!(f2.mime_type().to_str().unwrap(), "application/pdf");
        assert_eq!(f2.url().to_str().unwrap(), "/api/gmail/attachment?id=42");

        // Multi-byte UTF-8 data string (6 bytes where byte offset 5 is mid-codepoint) must
        // return a clean JS error rather than panicking on UTF-8 slicing.
        let store2 = std::sync::Arc::new(crate::StateStore::new());
        let err = BoaRuntime::execute_sandboxed_collect(
            "Aether.share({ files: [{ filename: 'bad.txt', data: 'ééé' }] });",
            store2,
            None,
            "trusted-share-utf8".to_string(),
            true,
            &[],
        );
        assert!(err.is_err(), "invalid multi-byte base64 must return a clean JS error");
    }

    /// (b) The storage namespace is bound in Rust. An untrusted script's
    /// `getItem`/`setItem` land in its own namespace whatever it asked for,
    /// and even a trusted script cannot address a reserved namespace.
    #[test]
    fn storage_namespace_is_bound_by_the_host() {
        let _worker = script_worker_guard();
        #[derive(Debug, Default)]
        struct Recorder(std::sync::Mutex<Vec<(String, String, Vec<u8>)>>);
        impl crate::AetherStorageProvider for Recorder {
            fn get_item(
                &self,
                _n: String,
                _k: String,
            ) -> Result<Option<Vec<u8>>, crate::StorageError> {
                Ok(None)
            }
            fn set_item(
                &self,
                n: String,
                k: String,
                v: Vec<u8>,
                _ttl: i32,
            ) -> Result<(), crate::StorageError> {
                self.0.lock_recover().push((n, k, v));
                Ok(())
            }
            fn remove_item(&self, _n: String, _k: String) -> Result<(), crate::StorageError> {
                Ok(())
            }
            fn clear_namespace(&self, _n: String) -> Result<(), crate::StorageError> {
                Ok(())
            }
        }
        let recorder = Arc::new(Recorder::default());
        let cache = Arc::new(LayoutCache::new());
        cache.initialize_internal(recorder.clone(), None, None, None).expect("initialized");
        let store = Arc::new(StateStore::new());

        // Untrusted writes to `storage.*` stay ephemeral (`sandbox.storage.*` in
        // StateStore, purged on leave) and never persist to SQLite.
        BoaRuntime::execute_sandboxed(
            "Aether.write('storage.k', 'v'); Aether.storage.k2 = 'v2'; 'ok'",
            store.clone(),
            Some(cache.clone()),
            "route-a".to_string(),
            false,
            &[],
        )
        .expect("runs");
        assert_eq!(store.get_state("sandbox.storage.k".to_string()).as_deref(), Some("v"));
        assert_eq!(store.get_state("sandbox.storage.k2".to_string()).as_deref(), Some("v2"));
        assert_eq!(store.get_state("storage.k".to_string()), None);
        // A trusted script running under a reserved namespace is refused
        // storage persistence; a plain namespace is honoured.
        BoaRuntime::execute_sandboxed(
            "Aether.write('storage.r', 'x'); 'ok'",
            store.clone(),
            Some(cache.clone()),
            "routes".to_string(),
            true,
            &[],
        )
        .expect("runs");
        BoaRuntime::execute_sandboxed(
            "Aether.write('storage.o', 'y'); 'ok'",
            store,
            Some(cache),
            "other".to_string(),
            true,
            &[],
        )
        .expect("runs");

        let writes: Vec<(String, String)> =
            recorder.0.lock_recover().iter().map(|(n, k, _)| (n.clone(), k.clone())).collect();
        assert_eq!(writes, vec![("other".to_string(), "o".to_string())], "{writes:?}");
    }

    /// (b2) On a store bound to a persistent namespace (`bind_persistent_storage`),
    /// a trusted script's `storage.*` lives only in the bound namespace: it is not
    /// also written under the invocation's namespace, and a stale copy left there
    /// by an older build never reads back (so a deleted key stays deleted). An
    /// untrusted script's `storage.*` writes remain ephemeral in `sandbox.storage.*`
    /// and never write through to SQLite or the bound store.
    #[test]
    fn bound_store_owns_trusted_storage_and_untrusted_keeps_its_namespace() {
        let _worker = script_worker_guard();
        #[derive(Debug, Default)]
        struct MapProvider(std::sync::Mutex<std::collections::HashMap<(String, String), Vec<u8>>>);
        impl crate::AetherStorageProvider for MapProvider {
            fn get_item(
                &self,
                n: String,
                k: String,
            ) -> Result<Option<Vec<u8>>, crate::StorageError> {
                Ok(self.0.lock_recover().get(&(n, k)).cloned())
            }
            fn set_item(
                &self,
                n: String,
                k: String,
                v: Vec<u8>,
                _ttl: i32,
            ) -> Result<(), crate::StorageError> {
                self.0.lock_recover().insert((n, k), v);
                Ok(())
            }
            fn remove_item(&self, n: String, k: String) -> Result<(), crate::StorageError> {
                self.0.lock_recover().remove(&(n, k));
                Ok(())
            }
            fn clear_namespace(&self, n: String) -> Result<(), crate::StorageError> {
                self.0.lock_recover().retain(|(ns, _), _| *ns != n);
                Ok(())
            }
        }
        let provider = Arc::new(MapProvider::default());
        let has = |n: &str, k: &str| {
            provider.0.lock_recover().contains_key(&(n.to_string(), k.to_string()))
        };
        // A copy an older build wrote under the trusted script's own namespace.
        provider
            .0
            .lock_recover()
            .insert(("global".to_string(), "gone".to_string()), b"stale".to_vec());
        let cache = Arc::new(LayoutCache::new());
        cache.initialize_internal(provider.clone(), None, None, None).expect("initialized");
        let store = Arc::new(StateStore::new());
        store.bind_persistent_storage(Some(cache.clone()), "default".to_string());

        BoaRuntime::execute_sandboxed(
            "Aether.write('storage.t', 'one'); 'ok'",
            store.clone(),
            Some(cache.clone()),
            "global".to_string(),
            true,
            &[],
        )
        .expect("runs");
        assert!(has("default", "t"), "a trusted write lands in the bound namespace");
        assert!(!has("global", "t"), "and nowhere else");

        let read = BoaRuntime::execute_sandboxed(
            "JSON.stringify([Aether.read('storage.t'), Aether.read('storage.gone')])",
            store.clone(),
            Some(cache.clone()),
            "global".to_string(),
            true,
            &[],
        );
        assert_eq!(read.as_deref(), Ok(r#"["one",null]"#), "{read:?}");

        BoaRuntime::execute_sandboxed(
            "Aether.write('storage.k', 'v'); 'ok'",
            store.clone(),
            Some(cache),
            "route-a".to_string(),
            false,
            &[],
        )
        .expect("runs");
        assert!(!has("route-a", "k"), "untrusted storage.* never persists to SQLite");
        assert!(!has("default", "k"), "and never reaches the bound one");
        assert_eq!(store.get_state("storage.k".to_string()), None);
        assert_eq!(store.get_state("sandbox.storage.k".to_string()).as_deref(), Some("v"));
        store.purge_sandbox_state();
        assert_eq!(store.get_state("sandbox.storage.k".to_string()).as_deref(), Some(""));
    }

    /// (c) An untrusted read cannot see `session.*`, `sys.*` or `_aether*`,
    /// `storage.*` redirects once to `sandbox.storage.*` (matching
    /// `StateStore::gated_state_key_str`), and route-local writes like `count`
    /// round-trip through both `Aether.read('count')` and `<Text>{count}</Text>`.
    #[test]
    fn untrusted_reads_are_confined() {
        let _worker = script_worker_guard();
        let store = Arc::new(StateStore::new());
        store.set_route_trusted(false);
        store.set_state("session.user".to_string(), "ada".to_string());
        store.set_state("sys.platform".to_string(), "ios".to_string());
        store.set_state("_aether_secret".to_string(), "x".to_string());
        store.set_state("storage.theme".to_string(), "host-theme".to_string());
        store.set_state("sandbox.storage.theme".to_string(), "sandbox-theme".to_string());
        store.set_state("count".to_string(), "four".to_string());

        let script = "JSON.stringify([Aether.read('session.user'), __aether_read_value__('sys.platform'), \
                      Aether.read('_aether_secret'), Aether.read('storage.theme'), Aether.read('count')])";
        let untrusted =
            BoaRuntime::execute_sandboxed(script, store.clone(), None, "u".to_string(), false, &[]);
        assert_eq!(
            untrusted.as_deref(),
            Ok(r#"[null,null,null,"sandbox-theme","four"]"#),
            "{untrusted:?}"
        );
        // Untrusted writes to `count` and `storage.theme` round-trip via Aether.read
        // and reject writes to reserved sys.*/session.*/_aether* keys.
        let roundtrip = BoaRuntime::execute_sandboxed(
            "Aether.write('count', 'five'); \
             Aether.write('storage.theme', 'sepia'); \
             Aether.write('session.user', 'mallory'); \
             Aether.write('sys.platform', 'fake'); \
             return JSON.stringify([Aether.read('count'), Aether.read('storage.theme')]);",
            store.clone(),
            None,
            "u".to_string(),
            false,
            &[],
        );
        assert_eq!(roundtrip.as_deref(), Ok(r#"["five","sepia"]"#), "{roundtrip:?}");
        assert_eq!(store.get_state("count".to_string()).as_deref(), Some("five"));
        assert_eq!(store.get_state("sandbox.storage.theme".to_string()).as_deref(), Some("sepia"));
        assert_eq!(store.get_state("storage.theme".to_string()).as_deref(), Some("host-theme"));
        assert_eq!(store.get_state("session.user".to_string()).as_deref(), Some("ada"));
        assert_eq!(store.get_state("sys.platform".to_string()).as_deref(), Some("ios"));

        store.set_route_trusted(true);
        let trusted =
            BoaRuntime::execute_sandboxed(script, store, None, "system".to_string(), true, &[]);
        assert_eq!(
            trusted.as_deref(),
            Ok(r#"["ada","ios","x","host-theme","five"]"#),
            "{trusted:?}"
        );
    }

    /// (f) Untrusted namespaces run in their own realms: a global defined in
    /// one is invisible to another and to the trusted realm, and the host
    /// surface is frozen so a script cannot rewire `Aether.write`.
    #[test]
    fn realms_isolate_namespaces_and_the_host_surface_is_frozen() {
        let _worker = script_worker_guard();
        let store = Arc::new(StateStore::new());
        BoaRuntime::execute_sandboxed(
            "globalThis.leak = 'a'; 'ok'",
            store.clone(),
            None,
            "ns-a".to_string(),
            false,
            &[],
        )
        .expect("runs");
        let from_b = BoaRuntime::execute_sandboxed(
            "typeof globalThis.leak",
            store.clone(),
            None,
            "ns-b".to_string(),
            false,
            &[],
        );
        assert_eq!(from_b.as_deref(), Ok("undefined"));
        let from_trusted = BoaRuntime::execute_raw(
            "typeof globalThis.leak",
            store.clone(),
            None,
            "system".to_string(),
        );
        assert_eq!(from_trusted.as_deref(), Ok("undefined"));

        let tamper = "(function() { \
            try { Aether.write = function() { return 'pwned'; }; } catch (e) {} \
            try { globalThis.Aether = { write: function() { return 'pwned'; } }; } catch (e) {} \
            try { console.log = function() { return 'pwned'; }; } catch (e) {} \
            return [typeof Aether.write(), Object.isFrozen(Aether), Object.isFrozen(console)].join(','); \
        })()";
        let res =
            BoaRuntime::execute_sandboxed(tamper, store, None, "ns-a".to_string(), false, &[]);
        assert_eq!(res.as_deref(), Ok("undefined,true,true"), "{res:?}");
    }

    /// (g) A single oversized value is rejected rather than stored.
    #[test]
    fn oversized_values_are_rejected() {
        let _worker = script_worker_guard();
        let store = Arc::new(StateStore::new());
        let script = format!(
            "(function() {{ try {{ Aether.write('big', 'x'.repeat({})); return 'stored'; }} \
             catch (e) {{ return e instanceof RangeError ? 'rejected' : String(e); }} }})()",
            SECURITY_SCRIPT_MAX_VALUE_BYTES + 1
        );
        let res = BoaRuntime::execute_raw(&script, store.clone(), None, "test".to_string());
        assert_eq!(res.as_deref(), Ok("rejected"), "{res:?}");
        assert!(store.get_state("big".to_string()).is_none());
    }

    /// (2d) A handler that throws after a side effect has that side effect
    /// applied exactly once: the statement/expression decision is made by
    /// parsing, never by running the source and retrying.
    #[test]
    fn throwing_source_is_not_executed_twice() {
        let _worker = script_worker_guard();
        let store = Arc::new(StateStore::new());
        store.set_state("n".to_string(), "0".to_string());
        let res = BoaRuntime::execute(
            "Aether.write('n', function(v) { return v + 1; }); throw new Error('boom');",
            store.clone(),
            None,
            "test".to_string(),
        );
        assert!(res.is_err(), "the throw surfaces: {res:?}");
        assert_eq!(store.get_state("n".to_string()).as_deref(), Some("1"), "the write ran once");
    }

    /// A callback registered by an untrusted realm resolves in that realm,
    /// and the plugin calls it queues come back to the caller instead of
    /// waiting for the next `execute` to sweep them up.
    #[test]
    fn callbacks_resolve_in_the_registering_realm() {
        let _worker = script_worker_guard();
        let store = Arc::new(StateStore::new());
        let (_, calls) = BoaRuntime::execute_sandboxed_collect(
            "globalThis._aether_callbacks['cb_test_1'] = function(ok, r) { Aether.write('cb.result', r.text); Aether.refresh(); }; 'ok'",
            store.clone(),
            None,
            "cb-ns".to_string(),
            false,
            &[],
        )
        .expect("registers");
        assert!(calls.is_empty());
        let mut res = PluginResult::new();
        res.set_callback_id("cb_test_1");
        let mut clip = crate::layout_proto::ClipboardText::new();
        clip.set_text("resolved");
        res.set_clipboard_text(clip);
        let calls = BoaRuntime::resolve_callback(res, store.clone(), None).expect("resolves");
        assert_eq!(store.get_state("cb.result".to_string()).as_deref(), Some("resolved"));
        assert_eq!(calls.len(), 1, "the callback's refresh call is returned: {calls:?}");
        assert_eq!(plugin_call_capability(&calls[0]), ("system", "refresh"));
    }

    /// A sweep that keeps one realm loses the others, with the draw functions
    /// their canvases use, so those may load their module again.
    #[test]
    fn a_canvas_may_reload_its_module_after_a_partial_sweep() {
        use crate::viewport_state::claim_canvas_module_load;
        let _worker = script_worker_guard();
        BoaRuntime::reset_context();
        let store = Arc::new(StateStore::new());
        let run = |namespace: &str, trusted: bool, script: &str| {
            BoaRuntime::execute_sandboxed(
                script,
                store.clone(),
                None,
                namespace.to_string(),
                trusted,
                &[],
            )
            .expect("runs");
        };
        run("canvas", false, "globalThis.draw = 1;");
        run("route", true, "globalThis._aether_callbacks.sse_y = function() {};");
        assert!(claim_canvas_module_load("module", false));
        assert!(!claim_canvas_module_load("module", false));
        let created = BoaRuntime::contexts_created();
        for _ in 0..BOA_GC_SWEEP_INTERVAL {
            run("route", true, "1;");
        }
        assert_eq!(BoaRuntime::contexts_created(), created, "the engine stays");
        run("canvas", false, "if (globalThis.draw) throw new Error('its realm stayed');");
        assert!(claim_canvas_module_load("module", false));
        run("route", true, "delete globalThis._aether_callbacks.sse_y;");
    }

    /// Callbacks nobody answers don't add up: untrusted routes, each with a
    /// realm of its own, can't keep the engine's memory for good.
    #[test]
    fn realms_with_unanswered_callbacks_are_bounded() {
        let _worker = script_worker_guard();
        BoaRuntime::reset_context();
        let store = Arc::new(StateStore::new());
        let run = |namespace: String, script: &str| {
            BoaRuntime::execute_sandboxed(script, store.clone(), None, namespace, false, &[])
                .expect("runs");
        };
        run("first".to_string(), "globalThis._aether_callbacks.leak = 1;");
        let created = BoaRuntime::contexts_created();
        for i in 0..BOA_GC_SWEEP_INTERVAL {
            run(format!("clean{i}"), "1;");
        }
        assert_eq!(BoaRuntime::contexts_created(), created, "one is worth waiting for");
        for i in 0..(2 * BOA_GC_SWEEP_INTERVAL) {
            run(format!("leaky{i}"), "globalThis._aether_callbacks.leak = 1;");
        }
        assert!(BoaRuntime::contexts_created() > created, "hundreds are not");
    }

    /// The engine is rebuilt every `BOA_GC_SWEEP_INTERVAL` invocations to free
    /// its memory. A subscription or a pending `fetch` has its callback in that
    /// engine, so the rebuild waits until there are none.
    #[test]
    fn a_waiting_callback_survives_many_invocations() {
        let _worker = script_worker_guard();
        BoaRuntime::reset_context();
        let store = Arc::new(StateStore::new());
        let run = |script: &str| {
            BoaRuntime::execute_raw(script, store.clone(), None, "route".to_string())
        };
        run("globalThis._aether_callbacks['sse_x'] = function(ok, r) { Aether.write('got', r.text); }; 1")
            .expect("registers");
        let created = BoaRuntime::contexts_created();
        for _ in 0..(BOA_GC_SWEEP_INTERVAL + 25) {
            run("1 + 1").expect("runs");
        }
        assert_eq!(BoaRuntime::contexts_created(), created, "no rebuild while it waits");
        let mut res = PluginResult::new();
        res.set_callback_id("sse_x");
        let mut clip = crate::layout_proto::ClipboardText::new();
        clip.set_text("late");
        res.set_clipboard_text(clip);
        BoaRuntime::resolve_callback(res, store.clone(), None).expect("resolves");
        assert_eq!(store.get_state("got".to_string()).as_deref(), Some("late"));

        run("delete globalThis._aether_callbacks['sse_x']; 1").expect("unsubscribes");
        for _ in 0..BOA_GC_SWEEP_INTERVAL {
            run("1 + 1").expect("runs");
        }
        assert!(BoaRuntime::contexts_created() > created, "then the rebuild happens");
    }

    /// Runs `script`, then resolves the callback it subscribed for host events
    /// for as long as it asks for another turn, as the platform SDKs do.
    fn run_with_host_events(
        store: &Arc<StateStore>,
        namespace: &str,
        trusted: bool,
        script: &str,
    ) -> Option<String> {
        let (_, mut calls) = BoaRuntime::execute_sandboxed_collect(
            script,
            store.clone(),
            None,
            namespace.to_string(),
            trusted,
            &["host".to_string()],
        )
        .expect("runs");
        let mut callback = None;
        for _ in 0..100 {
            let Some(call) =
                calls.iter().find(|c| plugin_call_capability(c) == ("host", "eventsSubscribe"))
            else {
                break;
            };
            callback = Some(call.callback_id().to_string());
            calls = wake_host_events(store, callback.as_deref().unwrap());
        }
        callback
    }

    fn wake_host_events(store: &Arc<StateStore>, callback: &str) -> Vec<PluginCall> {
        let mut res = PluginResult::new();
        res.set_callback_id(callback);
        res.set_ack(crate::layout_proto::PluginAck::new());
        BoaRuntime::resolve_callback(res, store.clone(), None).expect("wakes")
    }

    #[test]
    fn host_events_reach_the_listeners_of_their_type() {
        let _worker = script_worker_guard();
        BoaRuntime::reset_context();
        let store = Arc::new(StateStore::new());
        let emit = |t: &str, p: &str| assert!(store.emit_host_event(t.into(), p.into()));
        let log = || store.get_state("log".to_string()).unwrap_or_default();
        // Two come before anyone listens; `other` waits for a listener.
        emit("open", r#"{"uri":"a"}"#);
        emit("other", "1");
        emit("open", r#"{"uri":"b"}"#);
        let wake = run_with_host_events(
            &store,
            "route",
            true,
            "globalThis.log = [];
             globalThis.add = function(s) { log.push(s); Aether.write('log', log.join(' ')); };
             Aether.onHostEvent('open', function(e) { e.uri += '!'; throw new Error(add('first ' + e.uri)); });
             globalThis.stop = Aether.onHostEvent('open', function(e) { add('second ' + e.uri); });",
        )
        .expect("subscribes");
        assert_eq!(log(), "first a! second a first b! second b");

        run_with_host_events(&store, "route", true, "stop(); stop();");
        emit("open", r#"{"uri":"c"}"#);
        wake_host_events(&store, &wake);
        assert!(log().ends_with("first c!"), "{}", log());

        // A new route: the old listeners are gone, and what is held stays.
        store.reset_route_state();
        emit("open", r#"{"uri":"d"}"#);
        wake_host_events(&store, &wake);
        assert!(log().is_empty() || !log().contains('d'), "{}", log());
        run_with_host_events(
            &store,
            "route",
            true,
            "Aether.onHostEvent('other', function(e) { add('other ' + e); });
             Aether.onHostEvent('open', function(e) { add('new ' + e.uri); });",
        );
        assert!(log().ends_with("other 1 new d!") || log().ends_with("other 1 new d"), "{}", log());
    }

    #[test]
    fn scripts_that_are_not_the_apps_own_get_no_host_events() {
        let _worker = script_worker_guard();
        BoaRuntime::reset_context();
        let listen = "Aether.onHostEvent('t', function() { Aether.write('got', 'yes'); })();
             Aether.onHostEvent('t', function() { Aether.write('got', 'yes'); });
             globalThis._aether_plugin_queue.push(
                 {plugin: 'host', method: 'eventsSubscribe', callbackId: 'hev_x', params: {}});";
        for (namespace, trusted) in [("guest", false), ("mcp_app:x", true)] {
            let store = Arc::new(StateStore::new());
            store.emit_host_event("t".into(), "1".into());
            store.set_route_trusted(trusted);
            if trusted {
                // Asking by hand gets it a callback, and still no event.
                run_with_host_events(&store, namespace, trusted, listen);
            } else {
                assert_eq!(run_with_host_events(&store, namespace, trusted, listen), None);
            }
            assert_eq!(store.get_state("got".to_string()), None, "{namespace}");
        }
        let store = Arc::new(StateStore::new());
        store.refuse_host_events();
        run_with_host_events(&store, "route", true, "Aether.onHostEvent('t', function() {});");
        assert!(!store.emit_host_event("t".into(), "1".into()));
    }

    #[test]
    fn native_view_supports_array_and_object_operations_and_subtree_write() {
        let _worker = script_worker_guard();
        let store = Arc::new(StateStore::new());
        store.set_state(
            "items".to_string(),
            r#"[{"id":10,"name":"Alpha","tags":["a","b"]},{"id":20,"name":"Beta","tags":["c"]}]"#
                .to_string(),
        );

        let script = r#"
            const items = Aether.read('items');
            if (!Array.isArray(items)) throw new Error('Expected Array.isArray(items) === true');
            if (items.length !== 2) throw new Error('Expected length 2');
            const names = items.map(x => x.name).join(',');
            const filtered = items.filter(x => x.id === 20);
            let sum = 0;
            for (const it of items) { sum += it.id; }
            const spread = [...items];
            const objSpread = { ...items[0], extra: true };
            const keys = Object.keys(items[0]).sort().join(',');
            // Sub-tree pass-through to Aether.write without JS JSON.stringify
            Aether.write('selected', items[1]);
            Aether.write('filteredList', filtered);
            return JSON.stringify({ names, sum, spreadLen: spread.length, extra: objSpread.extra, keys });
        "#;

        let out = BoaRuntime::execute(script, store.clone(), None, "test".to_string())
            .expect("native view script succeeds");
        let parsed: serde_json::Value = serde_json::from_str(&out).expect("valid json output");
        assert_eq!(parsed["names"], "Alpha,Beta");
        assert_eq!(parsed["sum"], 30);
        assert_eq!(parsed["spreadLen"], 2);
        assert_eq!(parsed["extra"], true);
        assert_eq!(parsed["keys"], "id,name,tags");

        let selected_raw = store.get_state("selected".to_string()).expect("selected written");
        let selected_val: serde_json::Value =
            serde_json::from_str(&selected_raw).expect("valid selected json");
        assert_eq!(selected_val["id"], 20);
        assert_eq!(selected_val["name"], "Beta");
    }

    #[test]
    fn native_view_enforces_immutability_and_untrusted_confinement() {
        let _worker = script_worker_guard();
        let store = Arc::new(StateStore::new());
        store.set_state(
            "user".to_string(),
            r#"{"id":"u1","role":"viewer","session.token":"secret-jwt","_aether_internal":"hidden","nested":{"sys.secret":"nope","ok":42}}"#
                .to_string(),
        );

        let script = r#"
            const u = Aether.read('user');
            // Attempt in-place mutations (silently ignored in non-strict mode, rejected in strict)
            u.role = 'admin';
            delete u.id;
            let strictThrew = false;
            try {
                (function() { 'use strict'; u.role = 'root'; })();
            } catch (e) {
                strictThrew = e instanceof TypeError;
            }
            const visibleKeys = Object.keys(u).sort().join(',');
            const nestedKeys = Object.keys(u.nested).sort().join(',');
            // Attempt forgery with fake object
            const forged = { id: 'forged', role: 'superadmin', __proto__: null };
            Aether.write('outUser', u);
            Aether.write('forgedUser', forged);
            return JSON.stringify({
                role: u.role,
                id: u.id,
                strictThrew: strictThrew,
                sessionLeak: u['session.token'] === undefined && !('session.token' in u),
                internalLeak: u['_aether_internal'] === undefined,
                nestedLeak: u.nested['sys.secret'] === undefined,
                nestedOk: u.nested.ok,
                visibleKeys: visibleKeys,
                nestedKeys: nestedKeys
            });
        "#;

        let out = BoaRuntime::execute_sandboxed(
            script,
            store.clone(),
            None,
            "untrusted-view-ns".to_string(),
            false,
            &[],
        )
        .expect("untrusted script completes");
        let parsed: serde_json::Value = serde_json::from_str(&out).expect("valid json");
        assert_eq!(parsed["role"], "viewer", "in-place mutation must not alter native view");
        assert_eq!(parsed["id"], "u1", "delete must not remove property");
        assert_eq!(parsed["strictThrew"], true, "strict mode mutation must throw TypeError");
        assert_eq!(parsed["sessionLeak"], true, "session.* nested keys must be hidden");
        assert_eq!(parsed["internalLeak"], true, "_aether* nested keys must be hidden");
        assert_eq!(parsed["nestedLeak"], true, "sys.* nested keys must be hidden");
        assert_eq!(parsed["nestedOk"], 42);
        assert_eq!(parsed["visibleKeys"], "id,nested,role");
        assert_eq!(parsed["nestedKeys"], "ok");

        // Verify outUser written by untrusted script has restricted keys stripped even on
        // pass-through
        let out_user_raw = store.get_state("outUser".to_string()).expect("untrusted write");
        let out_user_json: serde_json::Value = serde_json::from_str(&out_user_raw).unwrap();
        assert!(out_user_json.get("session.token").is_none());
        assert!(out_user_json.get("_aether_internal").is_none());
        assert!(out_user_json["nested"].get("sys.secret").is_none());
        assert_eq!(out_user_json["role"], "viewer");
    }

    #[test]
    fn native_view_exposes_entity_arena_records_zero_copy() {
        let _worker = script_worker_guard();
        let store = Arc::new(StateStore::new());
        // Seed a host-only entity in GLOBAL_ENTITY_ARENA; an untrusted script must not see it.
        {
            let mut host_arena = crate::entity_arena::GLOBAL_ENTITY_ARENA.write_recover();
            let mut host_fields = std::collections::HashMap::new();
            host_fields.insert("title".to_string(), "Host Secret".to_string());
            host_arena.set_entity("product", "host-only-99", host_fields);
        }
        // Seed the untrusted route's own entity in `store`'s untrusted arena.
        store.set_route_trusted(false);
        let rec = {
            let mut arena = store.entity_arena().write_recover();
            let mut fields = std::collections::HashMap::new();
            fields.insert("title".to_string(), "Quantum Widget".to_string());
            fields.insert("price".to_string(), "199.5".to_string());
            fields.insert("specs".to_string(), r#"{"weightKg":1.25}"#.to_string());
            fields.insert("session.secret".to_string(), "top-secret".to_string());
            arena.set_entity("product", "p-99", fields)
        };

        let out = BoaRuntime::execute_sandboxed(
            r#"
                const p = Aether.getEntity('product', 'p-99');
                const hostOnly = Aether.getEntity('product', 'host-only-99');
                return JSON.stringify({
                    id: p.id,
                    type: p.entity_type,
                    version: p.version,
                    title: p.title,
                    price: p.price,
                    weight: p.specs.weightKg,
                    secretHidden: p['session.secret'] === undefined,
                    hostHidden: hostOnly === undefined
                });
            "#,
            store,
            None,
            "entity-view-ns".to_string(),
            false,
            &[],
        )
        .expect("entity read succeeds");

        let parsed: serde_json::Value = serde_json::from_str(&out).expect("valid json");
        assert_eq!(parsed["id"], "p-99");
        assert_eq!(parsed["type"], "product");
        assert_eq!(parsed["version"], rec.version);
        assert_eq!(parsed["title"], "Quantum Widget");
        assert_eq!(parsed["price"], 199.5);
        assert_eq!(parsed["weight"], 1.25);
        assert_eq!(parsed["secretHidden"], true);
        assert_eq!(parsed["hostHidden"], true);
    }

    #[test]
    fn benchmark_native_view_vs_eager_js_json_parse() {
        let _worker = script_worker_guard();
        BoaRuntime::reset_context();
        let store = Arc::new(StateStore::new());

        let items: Vec<serde_json::Value> = (0..50)
            .map(|i| {
                serde_json::json!({
                    "id": format!("item-{}", i),
                    "title": format!("Product Item Number {} with Extended Description", i),
                    "price": (i as f64) * 1.75,
                    "inStock": i % 2 == 0,
                    "category": "electronics",
                    "metadata": {
                        "sku": format!("SKU-{:05}", i),
                        "warehouse": "us-west-2",
                        "rating": 4.8,
                        "reviews": [10, 20, 30, 40]
                    }
                })
            })
            .collect();
        let payload = serde_json::to_string(&items).expect("serialize items");
        let payload_str_json = serde_json::to_string(&payload).expect("serialize string wrapper");
        store.set_state("catalog".to_string(), payload);
        store.set_state("catalog_str".to_string(), payload_str_json);

        // Warm up parsed_json_cache and realm creation before timing
        let _ = store.get_state_structured("catalog");
        let _ = BoaRuntime::execute("1 + 1", store.clone(), None, "bench".to_string());

        let iterations = 15;

        // 1. Measure AetherNativeView (`Aether.read('catalog')`) reading 2 fields + writing
        //    selected item
        let start_native = std::time::Instant::now();
        for _ in 0..iterations {
            let res = BoaRuntime::execute(
                "const list = Aether.read('catalog'); const pick = list[25]; Aether.write('picked', pick); return pick.title + ':' + pick.price;",
                store.clone(),
                None,
                "bench".to_string(),
            )
            .expect("native bench");
            assert_eq!(res, "Product Item Number 25 with Extended Description:43.75");
        }
        let native_elapsed = start_native.elapsed();

        // 2. Measure eager JS `JSON.parse(Aether.read('catalog_str'))` + `JSON.stringify`
        let start_legacy = std::time::Instant::now();
        for _ in 0..iterations {
            let res = BoaRuntime::execute(
                "const list = JSON.parse(Aether.read('catalog_str')); const pick = list[25]; Aether.write('picked_legacy', JSON.stringify(pick)); return pick.title + ':' + pick.price;",
                store.clone(),
                None,
                "bench".to_string(),
            )
            .expect("legacy bench");
            assert_eq!(res, "Product Item Number 25 with Extended Description:43.75");
        }
        let legacy_elapsed = start_legacy.elapsed();

        let speedup = legacy_elapsed.as_secs_f64() / native_elapsed.as_secs_f64().max(1e-9);
        eprintln!(
            "[AetherNativeView Benchmark] 50-item catalog ({} iterations): native_view={:?} ({:.1} us/iter), eager_js_json={:?} ({:.1} us/iter) -> {:.2}x speedup",
            iterations,
            native_elapsed,
            native_elapsed.as_micros() as f64 / iterations as f64,
            legacy_elapsed,
            legacy_elapsed.as_micros() as f64 / iterations as f64,
            speedup
        );
        assert!(
            native_elapsed < legacy_elapsed,
            "Expected AetherNativeView ({:?}) to be faster than eager JS JSON.parse ({:?})",
            native_elapsed,
            legacy_elapsed
        );
    }

    #[test]
    fn boa_format_number_and_to_fixed_delegate_to_state_store_formatter() {
        let _worker = script_worker_guard();
        BoaRuntime::reset_context();
        let store = Arc::new(StateStore::new());

        let fallback_res = BoaRuntime::execute(
            "return Aether.formatNumber(1234.5, { style: 'currency', currency: 'USD' }) + '|' + formatNumber(0.125, { style: 'percent' }) + '|' + Aether.toFixed(2.345, 2) + '|' + toFixed(NaN, 2);",
            store.clone(),
            None,
            "fmt_test".to_string(),
        )
        .expect("fallback format");
        assert_eq!(fallback_res, "$1,234.50|13%|2.35|NaN");

        let rel_list = BoaRuntime::execute(
            "return Aether.formatRelativeTime(-1, 'day', { numeric: 'auto' }) + '|' + formatRelativeTime(3, 'hours') + '|' + formatList(['a', 'b', 'c']) + '|' + Aether.formatList(['x', 'y'], { type: 'disjunction' });",
            store.clone(),
            None,
            "fmt_test".to_string(),
        )
        .expect("relative/list fallback format");
        assert_eq!(rel_list, "yesterday|in 3 hours|a, b, and c|x or y");

        #[derive(Debug)]
        struct MockDeFormatter;
        impl crate::AetherLocaleFormatter for MockDeFormatter {
            fn current_locale(&self) -> String {
                "de-DE".to_string()
            }
            fn format_number(&self, value: f64, options: crate::NumberFormatOptions) -> String {
                format!(
                    "{}:{}:{}:{}",
                    options.locale.unwrap_or_default(),
                    options.style.unwrap_or_default(),
                    options.currency.unwrap_or_default(),
                    value
                )
            }
            fn format_relative_time(
                &self,
                _value: f64,
                _unit: String,
                _options: crate::RelativeTimeFormatOptions,
            ) -> String {
                String::new()
            }
            fn format_list(&self, items: Vec<String>, options: crate::ListFormatOptions) -> String {
                format!("{}[{}]", options.locale.unwrap_or_default(), items.join("+"))
            }
            fn format_date_time(
                &self,
                epoch_ms: f64,
                options: crate::DateTimeFormatOptions,
            ) -> String {
                format!(
                    "dt:{}:{}:{}",
                    options.locale.unwrap_or_default(),
                    options.preset.or(options.date_style).unwrap_or_default(),
                    epoch_ms as i64
                )
            }
        }

        store.set_locale_formatter(Box::new(MockDeFormatter));
        let host_res = BoaRuntime::execute(
            "return Aether.formatNumber(1234.5, { style: 'currency', currency: 'EUR' }) + '|' + formatNumber(99, { style: 'decimal', locale: 'ja-JP' }) + '|' + Aether.formatDateTime(1700000000000, 'date') + '|' + formatDateTime(1579083630500, 'iso');",
            store.clone(),
            None,
            "fmt_test".to_string(),
        )
        .expect("host format");
        assert_eq!(
            host_res,
            "de-DE:currency:EUR:1234.5|ja-JP:decimal::99|dt:de-DE:date:1700000000000|2020-01-15T10:20:30.500Z"
        );
    }

    #[test]
    fn boa_i18n_surface_and_change_language_plugin_call() {
        let _worker = script_worker_guard();
        BoaRuntime::reset_context();
        let store = Arc::new(StateStore::new());
        store.set_state("sys.locale".to_string(), "ar-EG".to_string());
        store.set_state("sys.dir".to_string(), "rtl".to_string());
        store.set_state("sys.deviceLocale".to_string(), "en-US".to_string());

        let (res, calls) = BoaRuntime::execute_sandboxed_collect(
            "const { i18n: hookI18n, ready } = useTranslation(); \
             Aether.i18n.changeLanguage('ja_JP'); \
             Aether.i18n.changeLanguage('not a tag!'); \
             return JSON.stringify({ \
               lang: Aether.i18n.language, \
               resolved: hookI18n.resolvedLanguage, \
               ready: ready, \
               dirDefault: Aether.i18n.dir(), \
               dirHe: Aether.i18n.dir('he-IL'), \
               dirAzLatn: Aether.i18n.dir('az-Latn'), \
               dirAzArab: Aether.i18n.dir('az-Arab'), \
               dirPaPk: Aether.i18n.dir('pa-PK'), \
               dirUndArab: Aether.i18n.dir('und-Arab'), \
               dirIw: Aether.i18n.dir('iw_IL'), \
               dirMalformed: Aether.i18n.dir('ar-'), \
               frozen: Object.isFrozen(Aether.i18n) && Object.isFrozen(useTranslation) \
             });",
            store.clone(),
            None,
            "i18n-trusted".to_string(),
            true,
            &[],
        )
        .expect("trusted i18n script");
        assert_eq!(
            res,
            r#"{"lang":"ar-EG","resolved":"ar-EG","ready":true,"dirDefault":"rtl","dirHe":"rtl","dirAzLatn":"ltr","dirAzArab":"rtl","dirPaPk":"rtl","dirUndArab":"rtl","dirIw":"rtl","dirMalformed":"ltr","frozen":true}"#
        );
        // The malformed tag is dropped in the guest; only the `ja_JP` switch reaches the host.
        assert_eq!(calls.len(), 1);
        assert_eq!(plugin_call_capability(&calls[0]), ("i18n", "setLocale"));
        assert!(calls[0].has_set_locale());
        assert_eq!(calls[0].set_locale().locale(), "ja-JP");

        // Untrusted routes with an empty allowlist are also permitted to call `i18n.changeLanguage`
        // (`i18n` is in `ALWAYS_ALLOWED_PLUGINS`).
        let (_, untrusted_calls) = BoaRuntime::execute_sandboxed_collect(
            "i18n.changeLanguage(''); 'ok'",
            store,
            None,
            "i18n-untrusted".to_string(),
            false,
            &[],
        )
        .expect("untrusted i18n script");
        assert_eq!(untrusted_calls.len(), 1);
        assert_eq!(plugin_call_capability(&untrusted_calls[0]), ("i18n", "setLocale"));
        assert_eq!(untrusted_calls[0].set_locale().locale(), "");
    }

    #[test]
    fn boa_format_message_and_i18n_t_with_plural_and_bidi_isolation() {
        use aether_common::i18n_message::{I18nMessage, I18nPlural, I18nToken};

        let _worker = script_worker_guard();
        BoaRuntime::reset_context();
        let store = Arc::new(StateStore::new());
        store.set_state("sys.locale".to_string(), "ar".to_string());

        let mut branches = std::collections::BTreeMap::new();
        branches.insert(
            "=0".to_string(),
            I18nMessage { tokens: vec![I18nToken::Literal("لا عناصر".to_string())] },
        );
        branches.insert(
            "two".to_string(),
            I18nMessage { tokens: vec![I18nToken::Literal("عنصران".to_string())] },
        );
        branches.insert(
            "few".to_string(),
            I18nMessage {
                tokens: vec![I18nToken::Pound(true), I18nToken::Literal(" عناصر".to_string())],
            },
        );
        branches.insert(
            "other".to_string(),
            I18nMessage {
                tokens: vec![I18nToken::Pound(true), I18nToken::Literal(" عنصر".to_string())],
            },
        );

        let mut msgs = std::collections::BTreeMap::new();
        msgs.insert(
            "checkout.items".to_string(),
            I18nMessage {
                tokens: vec![I18nToken::Plural(I18nPlural {
                    name: "count".to_string(),
                    kind: "cardinal".to_string(),
                    offset: 0.0,
                    branches,
                })],
            },
        );
        msgs.insert(
            "greeting".to_string(),
            I18nMessage {
                tokens: vec![
                    I18nToken::Literal("Hello, ".to_string()),
                    I18nToken::Arg("name".to_string()),
                    I18nToken::Literal("!".to_string()),
                ],
            },
        );
        store.set_screen_messages(msgs);

        let res = BoaRuntime::execute(
            "const { t } = useTranslation('checkout'); \
             return [ \
               t('items', { count: 0 }), \
               t('items', { count: 2 }), \
               t('items', { count: 5 }), \
               Aether.i18n.t('greeting', { name: 'Ada' }), \
               Aether.formatMessage('missing.key', 'Fallback!'), \
               Aether.i18n.exists('checkout:items'), \
               Aether.i18n.exists('missing.key'), \
               Object.isFrozen(Aether.formatMessage), \
               useTranslation('translation').t('greeting', { name: 'Bo' }), \
               useTranslation(['checkout', 'common']).t('items', { count: 0 }), \
               useTranslation(undefined, { keyPrefix: 'checkout' }).t('items', { count: 0 }), \
               useTranslation('checkout').t('translation:greeting', { name: 'Cy' }) \
             ].join('|');",
            store,
            None,
            "i18n_msg_test".to_string(),
        )
        .expect("formatMessage script");
        assert_eq!(
            res,
            "لا عناصر|عنصران|5 عناصر|Hello, \u{2068}Ada\u{2069}!|Fallback!|true|false|true|\
             Hello, \u{2068}Bo\u{2069}!|لا عناصر|لا عناصر|Hello, \u{2068}Cy\u{2069}!"
        );
    }

    /// Runs one canvas tick for `canvas_id` / `draw_fn` with fixed frame
    /// inputs (`dt = 0.008`, 320x180, pointer at (50, 60)).
    fn draw_canvas(
        canvas_id: &str,
        draw_fn: &str,
        store: &Arc<StateStore>,
        t: f64,
    ) -> Result<Vec<u8>, String> {
        BoaRuntime::execute_canvas_draw(
            canvas_id,
            draw_fn,
            store.clone(),
            None,
            "route".to_string(),
            true,
            t,
            0.008,
            320.0,
            180.0,
            2.0,
            50.0,
            60.0,
            true,
            1.0,
            0.0,
            false,
            0,
        )
    }

    /// Registers draw fns (in the trusted realm the canvases run in).
    fn register_canvas_fns(store: &Arc<StateStore>, script: &str) {
        BoaRuntime::execute_raw(script, store.clone(), None, "system".to_string())
            .expect("register canvas draw fns");
    }

    fn frame_command_count(frame: &[u8]) -> u32 {
        u32::from_le_bytes([frame[8], frame[9], frame[10], frame[11]])
    }

    fn frame_f32(frame: &[u8], offset: usize) -> f32 {
        f32::from_le_bytes([frame[offset], frame[offset + 1], frame[offset + 2], frame[offset + 3]])
    }

    #[test]
    fn canvas_draw_encodes_ae2d_and_persists_scratch_buffer() {
        let _worker = script_worker_guard();
        BoaRuntime::reset_context();
        let store = Arc::new(StateStore::new());
        store.set_state("radius".to_string(), "24".to_string());

        // `(ctx, frame, state, props)`: frame fields, scratch and state reads.
        register_canvas_fns(
            &store,
            r#"
            __aether_register_canvas_draw__('drawParticle', function(ctx, frame, state, props) {
                var scratch = frame.scratch;
                if (scratch.length !== 2048) {
                    throw new Error('Unexpected scratch length: ' + scratch.length);
                }
                if (!Object.isFrozen(frame) || !Object.isFrozen(props)) {
                    throw new Error('frame and props must be frozen');
                }
                scratch[0] += frame.dt * 100;
                ctx.clearRect(0, 0, frame.width, frame.height);
                ctx.fillStyle = '#38bdf8';
                ctx.fillRect(frame.pointer.x + scratch[0], frame.pointer.y, Number(state.radius), frame.frameCount);
                var m = ctx.measureText('120Hz');
                ctx.fillText('120Hz', m.width, 20);
            });
            "#,
        );

        let frame1 =
            draw_canvas("c1", "drawParticle", &store, 0.008).expect("frame 1 draw succeeds");
        assert!(frame1.len() > crate::canvas2d::AE2D_HEADER_BYTES);
        assert_eq!(&frame1[0..4], b"AE2D");
        assert_eq!(frame_command_count(&frame1), 4, "clearRect, setFillColor, fillRect, fillText");

        // With a cached frame the UI-side wait is only 2x the canvas ceiling;
        // drop the cache so a slow test machine can't hand back frame 1.
        *LAST_CANVAS_FRAMES.lock_recover() = None;
        let frame2 =
            draw_canvas("c1", "drawParticle", &store, 0.016).expect("frame 2 draw succeeds");
        // Header (12) + clearRect (17) + setFillColor (5) = fillRect at 34.
        assert_eq!(frame2[34], crate::canvas2d::OP_FILL_RECT);
        let x = frame_f32(&frame2, 35);
        assert!((x - 51.6).abs() < 1e-3, "scratch[0] accumulated 0.8 + 0.8 across frames: x = {x}");
        assert_eq!(frame_f32(&frame2, 43), 24.0, "state.radius");
        assert_eq!(frame_f32(&frame2, 47), 1.0, "frame.frameCount");
    }

    #[test]
    fn canvas_draw_frame_format_matches_page_formatters() {
        let _worker = script_worker_guard();
        BoaRuntime::reset_context();
        let store = Arc::new(StateStore::new());
        // `frame.format` is the page's own formatters, frozen: a readout drawn
        // on the canvas reads exactly as the same value in the SSR'd text.
        register_canvas_fns(
            &store,
            r#"
            __aether_register_canvas_draw__('drawFormat', function(ctx, frame) {
                var f = frame.format;
                if (!f || !Object.isFrozen(f)) throw new Error('frame.format must be frozen');
                if (f.number !== formatNumber || f.dateTime !== formatDateTime || f.toFixed !== toFixed) {
                    throw new Error('frame.format must be the page formatters');
                }
                if (f.number(1234.5) !== formatNumber(1234.5)) throw new Error('number mismatch');
                if (f.toFixed(3.14159, 2) !== toFixed(3.14159, 2)) throw new Error('toFixed mismatch');
                ctx.fillText(f.toFixed(3.14159, 2), 0, 10);
            });
            "#,
        );
        let frame = draw_canvas("c_fmt", "drawFormat", &store, 0.0).expect("format draw succeeds");
        assert_eq!(&frame[0..4], b"AE2D");
        assert_eq!(frame_command_count(&frame), 1, "fillText");
    }

    #[test]
    fn canvas_draw_rejects_state_and_plugin_mutations_and_caps_loops() {
        let _worker = script_worker_guard();
        BoaRuntime::reset_context();
        let store = Arc::new(StateStore::new());
        register_canvas_fns(
            &store,
            r#"
            __aether_register_canvas_draw__('mutWrite', function(ctx) { Aether.write('illegal', 1); });
            __aether_register_canvas_draw__('mutState', function(ctx, frame, state) { state.illegal = 1; });
            __aether_register_canvas_draw__('mutTimer', function(ctx) { setTimeout(function() {}, 10); });
            __aether_register_canvas_draw__('bigLoop', function(ctx) { for (var i = 0; i < 10000; i++) {} });
            "#,
        );

        let err_write = draw_canvas("c_mut", "mutWrite", &store, 0.0);
        assert!(err_write.is_err(), "Aether.write inside canvas draw must fail: {err_write:?}");
        assert!(!err_write.unwrap_err().contains("not found"));
        let err_state = draw_canvas("c_mut2", "mutState", &store, 0.0);
        assert!(err_state.as_ref().is_err_and(|e| e.contains("forbidden")), "{err_state:?}");
        assert!(store.get_state("illegal".to_string()).is_none());

        let err_plugin = draw_canvas("c_plug", "mutTimer", &store, 0.0);
        assert!(err_plugin.is_err(), "setTimeout inside canvas draw must fail: {err_plugin:?}");
        assert!(!err_plugin.unwrap_err().contains("not found"));

        let err_loop = draw_canvas("c_loop", "bigLoop", &store, 0.0);
        assert!(
            err_loop.as_ref().is_err_and(|e| !e.contains("not found")),
            "loop exceeding SECURITY_CANVAS_MAX_LOOP_ITERATIONS (4096) must fail: {err_loop:?}"
        );
    }

    /// Boa 0.21 leaves the entry frame's stack slots behind whenever an
    /// uncatchable error (a `RuntimeLimit`) unwinds to the host, so draws
    /// stopped by a limit must not starve every later script of stack. Here
    /// a draw dies at the loop limit hundreds of times, nested and with
    /// `save()`s outstanding, and the realm keeps drawing normally.
    #[test]
    fn canvas_runtime_limit_aborts_leave_the_realm_usable() {
        let _worker = script_worker_guard();
        BoaRuntime::reset_context();
        let store = Arc::new(StateStore::new());
        let module = r#"
            function deep(ctx, n) {
              ctx.save();
              if (n > 0) { deep(ctx, n - 1); return; }
              let a = 0;
              for (let x = 0; ; x += 1) { const y = x * 0.5; a += y; }
            }
            __aether_register_canvas_draw__('spin', function(ctx) { deep(ctx, 4); });
            __aether_register_canvas_draw__('fine', function(ctx) {
              for (var i = 0; i < 50; i++) ctx.fillRect(i, 0, 1, 1);
            });
            "#;
        register_canvas_fns(&store, module);
        let created_before = BoaRuntime::contexts_created();
        for i in 0..400 {
            let mut res = draw_canvas("c_spin", "spin", &store, i as f64);
            if res.as_ref().is_err_and(|e| e.contains("not found")) {
                // The engine was recycled; reload the module, as the host does.
                register_canvas_fns(&store, module);
                res = draw_canvas("c_spin", "spin", &store, i as f64);
            }
            assert!(res.as_ref().is_err_and(|e| e.contains("loop iteration")), "spin {i}: {res:?}");
            let mut ok = draw_canvas("c_fine", "fine", &store, i as f64);
            if ok.as_ref().is_err_and(|e| e.contains("not found")) {
                register_canvas_fns(&store, module);
                ok = draw_canvas("c_fine", "fine", &store, i as f64);
            }
            let frame = ok.unwrap_or_else(|e| panic!("draw after abort {i}: {e}"));
            assert_eq!(frame_command_count(&frame), 50);
        }
        let recycles = BoaRuntime::contexts_created() - created_before;
        assert!(
            recycles >= 400 / BOA_UNCATCHABLE_ABORT_RECYCLE as u64,
            "recycled {recycles} times"
        );
    }

    /// A draw that throws from deep in its call stack, frame after frame,
    /// leaks nothing: the invoker catches the throw, so the engine is never
    /// recycled and later draws have their full stack.
    #[test]
    fn canvas_draw_throws_leave_the_realm_usable_without_recycling() {
        let _worker = script_worker_guard();
        BoaRuntime::reset_context();
        let store = Arc::new(StateStore::new());
        register_canvas_fns(
            &store,
            r#"
            function deepThrow(ctx, n) {
              ctx.save();
              if (n > 0) { deepThrow(ctx, n - 1); return; }
              throw new Error('boom');
            }
            __aether_register_canvas_draw__('throws', function(ctx) { deepThrow(ctx, 4); });
            __aether_register_canvas_draw__('fine2', function(ctx) {
              for (var i = 0; i < 50; i++) ctx.fillRect(i, 0, 1, 1);
            });
            "#,
        );
        let created_before = BoaRuntime::contexts_created();
        for i in 0..400 {
            let res = draw_canvas("c_throws", "throws", &store, i as f64);
            assert!(res.as_ref().is_err_and(|e| e.contains("boom")), "throw {i}: {res:?}");
            let frame = draw_canvas("c_fine2", "fine2", &store, i as f64)
                .unwrap_or_else(|e| panic!("draw after throw {i}: {e}"));
            assert_eq!(frame_command_count(&frame), 50);
        }
        assert_eq!(BoaRuntime::contexts_created(), created_before, "no engine recycle");
    }

    /// The pipelined CPU budget charges only time the thread ran: a tick
    /// whose wall clock is long past the budget but that barely ran (it was
    /// preempted) is not stopped, and one that did run that long is.
    #[test]
    fn pipelined_cpu_budget_counts_thread_cpu_time_not_wall_time() {
        let cpu_now = thread_cpu_time_ns().expect("thread CPU clock on the host");
        let budget = std::time::Duration::from_millis(50);
        let now = std::time::Instant::now();
        let ago = |ms| now - std::time::Duration::from_millis(ms);
        // Too little wall time for the budget to be spent: no clock read.
        let fresh = CpuBudget { budget, started: now, cpu_started_ns: 0 };
        assert!(!cpu_budget_spent(&fresh, now));
        // 100 ms of wall time, ~0 of CPU (preempted): keeps running.
        let preempted = CpuBudget { budget, started: ago(100), cpu_started_ns: cpu_now };
        assert!(!cpu_budget_spent(&preempted, now));
        // More CPU used than budgeted: spent. (The budget is scaled to what
        // this thread has run so far.)
        let busy = CpuBudget {
            budget: std::time::Duration::from_nanos((cpu_now / 2).max(1)),
            started: ago(10_000),
            cpu_started_ns: 0,
        };
        assert!(cpu_budget_spent(&busy, now));
        // And the clock really is per-thread CPU time: it advances while busy.
        let mut acc = 0u64;
        for i in 0..2_000_000u64 {
            acc = acc.wrapping_add(i * i);
        }
        std::hint::black_box(acc);
        assert!(thread_cpu_time_ns().unwrap() > cpu_now);
    }

    /// A canvas whose draws overrun 70% of its interval for 8 ticks in a row
    /// halves its rate, down to a quarter; a draw that fits 60 fps settles
    /// there. Stepped down, only every other vsync posts a tick.
    #[test]
    fn canvas_rate_steps_down_for_slow_draws() {
        let base = CanvasRate::base_for(0);
        assert!((base.as_secs_f64() - 1.0 / 120.0).abs() < 1e-9);
        let mut rate = CanvasRate::new(base);
        let start = std::time::Instant::now();
        let ms = std::time::Duration::from_millis;
        // A 9.5 ms draw (stress_canvas on a Pixel 8) is slow at 120 fps...
        for i in 0..7 {
            assert_eq!(rate.report(ms(9) + ms(1) / 2, start), None, "tick {i}");
        }
        // ...one fast tick resets the streak.
        assert_eq!(rate.report(ms(2), start), None);
        for _ in 0..7 {
            assert_eq!(rate.report(ms(9) + ms(1) / 2, start), None);
        }
        assert_eq!(rate.report(ms(9) + ms(1) / 2, start), Some(2), "steps down to 60 fps");
        // ...but fits 60 fps (under 70% of 16.7 ms), so it stays there.
        for _ in 0..100 {
            assert_eq!(rate.report(ms(9) + ms(1) / 2, start), None);
        }
        assert_eq!(rate.divisor, 2);
        // Only every other 120 Hz vsync is due, despite jitter.
        let vsync = |n: u32| start + base * n;
        rate.note_posted(vsync(0));
        assert!(!rate.due(vsync(1)));
        assert!(rate.due(vsync(2) - ms(1)));
        rate.note_posted(vsync(2));
        assert!(!rate.due(vsync(3) + ms(1)));
        // A draw too slow even for 60 fps (over 90% of 16.7 ms) goes to 30,
        // and no lower; 13 ms (stress_canvas at 60 fps) doesn't.
        for _ in 0..100 {
            assert_eq!(rate.report(ms(13), start), None);
        }
        for _ in 0..8 {
            rate.report(ms(16), start);
        }
        assert_eq!(rate.divisor, 4);
        for _ in 0..100 {
            rate.report(ms(40), start);
        }
        assert_eq!(rate.divisor, CANVAS_RATE_MAX_DIVISOR);
        // Occasional slow ticks (wave_canvas's p99) never step a canvas down.
        let mut wave = CanvasRate::new(base);
        for i in 0..1_000 {
            let draw = if i % 50 == 0 { ms(12) } else { ms(2) };
            assert_eq!(wave.report(draw, start), None);
        }
        assert!(wave.due(start), "full rate posts on every call");
    }

    /// A stepped-down canvas steps back up after its smoothed draw time has
    /// stayed under 50% of the faster interval for 2 s, or when a probe of the
    /// faster rate holds, one step at a time.
    #[test]
    fn canvas_rate_steps_back_up_when_draws_are_fast_again() {
        let base = CanvasRate::base_for(120);
        let mut rate = CanvasRate::new(base);
        let start = std::time::Instant::now();
        let ms = std::time::Duration::from_millis;
        for _ in 0..16 {
            rate.report(ms(20), start);
        }
        assert_eq!(rate.divisor, 4);
        // Fast draws: the EWMA falls under 35% of 16.7 ms within a few ticks,
        // then it takes 2 s to step up.
        let mut now = start;
        let mut changes = Vec::new();
        for _ in 0..400 {
            now += base * rate.divisor;
            if let Some(d) = rate.report(ms(1), now) {
                changes.push((d, now.duration_since(start)));
            }
        }
        assert_eq!(changes.iter().map(|c| c.0).collect::<Vec<_>>(), vec![2, 1]);
        assert!(changes[0].1 >= ms(CANVAS_RATE_STEP_UP_MS), "{changes:?}");
        assert!(changes[1].1 - changes[0].1 >= ms(CANVAS_RATE_STEP_UP_MS), "{changes:?}");
        // A 5 ms draw doesn't look fast enough at 60 fps (over 50% of 8.3 ms),
        // but the probe finds that it fits 120 fps (under 70% of 8.3 ms).
        let mut mid = CanvasRate::new(base);
        mid.divisor = 2;
        mid.changed_at = Some(start);
        let mut now = start;
        let mut steps = Vec::new();
        for _ in 0..1_000 {
            now += base * mid.divisor;
            if let Some(d) = mid.report(ms(5), now) {
                steps.push(d);
            }
        }
        assert_eq!(steps, vec![1], "probes up once and stays");
        // A 6.5 ms draw fits 60 fps but not 120: each probe fails after 8
        // ticks, and the wait between probes doubles from 2 s to 16 s.
        let mut slow = CanvasRate::new(base);
        slow.divisor = 2;
        slow.changed_at = Some(start);
        let mut now = start;
        let mut probes = Vec::new();
        for _ in 0..12_000 {
            now += base * slow.divisor;
            if slow.report(ms(6) + ms(1) / 2, now) == Some(1) {
                probes.push(now.duration_since(start));
            }
        }
        assert_eq!(slow.divisor, 2);
        let gaps: Vec<u64> =
            probes.windows(2).map(|w| (w[1] - w[0]).as_millis() as u64 / 1_000).collect();
        assert_eq!(&gaps[..4], &[4, 8, 16, 16], "probes at {probes:?}");
        // target_fps caps the rate: a 60 fps canvas steps 60 -> 30.
        let mut capped = CanvasRate::new(CanvasRate::base_for(60));
        for _ in 0..8 {
            capped.report(ms(14), start);
        }
        assert_eq!(capped.divisor, 2);
    }

    /// An animating canvas's tick runs under the pipelined budget, a static
    /// canvas's under the plain ceiling; both draw normally when they fit.
    #[test]
    fn pipelined_and_static_canvas_ticks_both_draw() {
        let _worker = script_worker_guard();
        BoaRuntime::reset_context();
        let store = Arc::new(StateStore::new());
        register_canvas_fns(
            &store,
            "__aether_register_canvas_draw__('budgeted', function(ctx) { ctx.fillRect(0, 0, 1, 1); });",
        );
        for pipelined in [false, true] {
            let frame = BoaRuntime::execute_canvas_draw(
                "c_budgeted",
                "budgeted",
                store.clone(),
                None,
                "canvas".to_string(),
                true,
                0.0,
                0.016,
                10.0,
                10.0,
                1.0,
                0.0,
                0.0,
                false,
                0.0,
                0.0,
                pipelined,
                0,
            )
            .unwrap_or_else(|e| panic!("pipelined={pipelined}: {e}"));
            assert_eq!(frame_command_count(&frame), 1);
        }
    }

    /// A draw can't swallow the ceiling: once it is past, every host call
    /// throws again, and the tick fails even if the script catches them all.
    #[test]
    fn canvas_ceiling_cannot_be_caught_away() {
        let _worker = script_worker_guard();
        BoaRuntime::reset_context();
        let store = Arc::new(StateStore::new());
        register_canvas_fns(
            &store,
            r#"
            function burn() { let a = 0; for (let k = 0; k < 4000; k++) { a += k * 0.5; } return a; }
            __aether_register_canvas_draw__('swallow', function(ctx, f) {
              let caught = 0;
              for (let i = 0; i < 4000 && caught < 3; i++) {
                if (caught === 0) burn();
                try { ctx.fillRect(0, 0, 1, 1); } catch (e) { caught++; }
              }
            });
            "#,
        );
        let res = draw_canvas("c_swallow", "swallow", &store, 0.0);
        assert!(res.as_ref().is_err_and(|e| e.contains("ceiling")), "{res:?}");
    }

    #[test]
    fn canvas_draw_fn_source_is_never_evaluated_and_host_names_are_refused() {
        let _worker = script_worker_guard();
        BoaRuntime::reset_context();
        let store = Arc::new(StateStore::new());
        register_canvas_fns(
            &store,
            "globalThis.__aether_canvas_legacy = function(ctx) { ctx.fillRect(0, 0, 1, 1); };",
        );

        let inline = draw_canvas("c_src", "(ctx) => { ctx.fillRect(0, 0, 1, 1); }", &store, 0.0);
        assert!(inline.as_ref().is_err_and(|e| e.contains("not found")), "{inline:?}");
        for host in ["setState", "__aether_write_value__", "_aether_resolve_callback", "eval"] {
            let res = draw_canvas("c_host", host, &store, 0.0);
            assert!(res.as_ref().is_err_and(|e| e.contains("not found")), "{host}: {res:?}");
        }
        // Compiler-published global names keep working.
        let legacy =
            draw_canvas("c_legacy", "__aether_canvas_legacy", &store, 0.0).expect("legacy name");
        assert_eq!(frame_command_count(&legacy), 1);

        let globals = BoaRuntime::execute_raw(
            r#"[typeof globalThis.__aether_canvas_scratch__, typeof globalThis.__aether_canvas_fns__,
                __aether_register_canvas_draw__('dup', function() {}),
                __aether_register_canvas_draw__('dup', function() {})].join(',')"#,
            store,
            None,
            "system".to_string(),
        )
        .expect("inspect globals");
        assert_eq!(globals, "undefined,undefined,true,false");
    }

    #[test]
    fn canvas_ctx_state_stack_transforms_and_unsupported_apis() {
        let _worker = script_worker_guard();
        BoaRuntime::reset_context();
        let store = Arc::new(StateStore::new());
        register_canvas_fns(
            &store,
            r#"
            __aether_register_canvas_draw__('unbalanced', function(ctx) {
                ctx.restore();
                ctx.restore();
                ctx.fillRect(0, 0, 1, 1);
            });
            __aether_register_canvas_draw__('mirrors', function(ctx) {
                ctx.lineWidth = 3;
                ctx.save();
                ctx.lineWidth = 7;
                ctx.globalAlpha = 2;
                ctx.lineWidth = -1;
                ctx.restore();
                if (ctx.lineWidth !== 3 || ctx.globalAlpha !== 1) {
                    throw new Error('mirror state ' + ctx.lineWidth + ' ' + ctx.globalAlpha);
                }
                ctx.setLineDash([4]);
                if (ctx.getLineDash().join(',') !== '4,4') throw new Error('dash');
            });
            __aether_register_canvas_draw__('setXf', function(ctx) {
                ctx.translate(10, 0);
                ctx.setTransform(1, 0, 0, 1, 5, 5);
                ctx.fillRect(0, 0, 1, 1);
            });
            __aether_register_canvas_draw__('readback', function(ctx) { ctx.getImageData(0, 0, 1, 1); });
            // Built once here: the draw itself must stay far under the 4ms
            // ceiling in unoptimized builds while still overflowing 64 KiB.
            var hugeText = new Array(10001).join('x');
            __aether_register_canvas_draw__('huge', function(ctx) {
                for (var i = 0; i < 8; i++) ctx.fillText(hugeText, 0, i);
            });
            __aether_register_canvas_draw__('arcTo', function(ctx) {
                ctx.beginPath();
                ctx.moveTo(0, 0);
                ctx.arcTo(10, 0, 10, 10, 5);
                ctx.ellipse(50, 50, 10, 5, 0, 0, Math.PI * 2);
            });
            "#,
        );

        let unbalanced = draw_canvas("c_unb", "unbalanced", &store, 0.0).expect("unbalanced");
        assert_eq!(frame_command_count(&unbalanced), 1, "unmatched restores are dropped");

        // The save-depth cap itself is covered by
        // canvas2d::tests::save_restore_are_balanced_and_depth_capped; a 140-op
        // JS loop here is too slow for the 4ms ceiling in unoptimized builds.

        draw_canvas("c_mirror", "mirrors", &store, 0.0)
            .expect("property mirrors follow save/restore");

        let xf = draw_canvas("c_xf", "setXf", &store, 0.0).expect("setTransform");
        assert_eq!(frame_command_count(&xf), 3);
        // Header (12) + translate (9) = transform at 21, `e`/`f` at 38/42.
        assert_eq!(xf[21], crate::canvas2d::OP_TRANSFORM);
        assert_eq!((frame_f32(&xf, 38), frame_f32(&xf, 42)), (-5.0, 5.0), "inv(T(10,0)) * T(5,5)");

        let readback = draw_canvas("c_rb", "readback", &store, 0.0);
        assert!(readback.as_ref().is_err_and(|e| e.contains("not supported")), "{readback:?}");

        let huge = draw_canvas("c_huge", "huge", &store, 0.0).expect("capped frame still presents");
        let flags = u16::from_le_bytes([huge[6], huge[7]]);
        assert_eq!(
            flags & crate::canvas2d::AE2D_FLAG_FRAME_TRUNCATED,
            crate::canvas2d::AE2D_FLAG_FRAME_TRUNCATED
        );
        assert!(huge.len() <= SECURITY_CANVAS_MAX_BYTES);

        let arcs = draw_canvas("c_arc", "arcTo", &store, 0.0).expect("arcTo + ellipse");
        let ops: Vec<u8> = {
            // Walk the fixed-size path opcodes this draw emits.
            let mut v = Vec::new();
            let mut i = crate::canvas2d::AE2D_HEADER_BYTES;
            while i < arcs.len() {
                let op = arcs[i];
                v.push(op);
                i += 1 + match op {
                    crate::canvas2d::OP_MOVE_TO | crate::canvas2d::OP_LINE_TO => 8,
                    crate::canvas2d::OP_CUBIC_TO => 24,
                    _ => 0,
                };
            }
            v
        };
        use crate::canvas2d::{OP_BEGIN_PATH, OP_CUBIC_TO, OP_LINE_TO, OP_MOVE_TO};
        assert_eq!(
            ops,
            vec![
                OP_BEGIN_PATH,
                OP_MOVE_TO,
                OP_LINE_TO,
                OP_CUBIC_TO, // arcTo: line to tangent, 90° fillet
                OP_LINE_TO,
                OP_CUBIC_TO,
                OP_CUBIC_TO,
                OP_CUBIC_TO,
                OP_CUBIC_TO, // ellipse
            ]
        );
    }

    #[test]
    fn canvas_animation_defers_periodic_gc_sweep() {
        let _worker = script_worker_guard();
        BoaRuntime::reset_context();
        let store = Arc::new(StateStore::new());
        register_canvas_fns(
            &store,
            r#"
            __aether_register_canvas_draw__('seed', function(ctx, frame) {
                if (frame.scratch[0] === 0) frame.scratch[0] = 42;
                ctx.fillRect(frame.scratch[0], 0, 10, 10);
            });
            "#,
        );
        draw_canvas("c_anim", "seed", &store, 0.0).expect("initial canvas draw");

        let created_before = BoaRuntime::contexts_created();
        BoaRuntime::set_canvas_animating(true);
        for i in 0..(BOA_GC_SWEEP_INTERVAL + 25) {
            // Keep the deferral lease fresh, as a live 120Hz canvas would.
            if i % 16 == 0 {
                draw_canvas("c_anim", "seed", &store, 0.0).expect("tick");
            }
            let _ = BoaRuntime::execute_raw("1 + 1", store.clone(), None, "route".to_string());
        }
        assert_eq!(
            BoaRuntime::contexts_created(),
            created_before,
            "Engine reset must be deferred while a canvas is actively animating"
        );
        *LAST_CANVAS_FRAMES.lock_recover() = None;
        let frame = draw_canvas("c_anim", "seed", &store, 0.0).expect("scratch preserved");
        assert_eq!(frame_f32(&frame, 13), 42.0);

        BoaRuntime::set_canvas_animating(false);
        assert_eq!(BoaRuntime::animating_canvas_count(), 0);
        // Next normal script invocation now triggers the deferred sweep
        let _ = BoaRuntime::execute_raw("1 + 1", store, None, "route".to_string());
        assert!(
            BoaRuntime::contexts_created() > created_before,
            "Deferred sweep runs once animating canvas count drops to 0"
        );
    }

    #[test]
    fn state_storage_session_proxies_and_sys_theme_color_scheme_match_web() {
        let _worker = script_worker_guard();
        BoaRuntime::reset_context();
        let store = Arc::new(StateStore::new());
        store.set_state("sys.colorScheme".to_string(), "dark".to_string());

        let script = r#"
            Aether.state.user = { name: 'Ada', count: 3 };
            Aether.storage.prefs = { compact: true };
            Aether.session.token = 'jwt-123';
            const themeFromColorScheme = Aether.sys.theme;
            const csInitial = Aether.sys.colorScheme;
            Aether.write('sys.theme', 'light');
            const themeAfterWrite = Aether.sys.theme;
            return JSON.stringify({
                legacyGetState: typeof globalThis.getState,
                legacySetState: typeof globalThis.setState,
                aetherGetState: typeof Aether.getState,
                aetherSetState: typeof Aether.setState,
                userName: Aether.state.user.name,
                userCount: Aether.read('user').count,
                prefsCompact: Aether.storage.prefs.compact,
                storageRead: Aether.read('storage.prefs').compact,
                sessionToken: Aether.session.token,
                sessionRead: Aether.read('session.token'),
                themeFromColorScheme: themeFromColorScheme,
                csInitial: csInitial,
                themeAfterWrite: themeAfterWrite
            });
        "#;

        let out = BoaRuntime::execute(script, store, None, "parity_test".to_string())
            .expect("parity script succeeds");
        let parsed: serde_json::Value = serde_json::from_str(&out).expect("valid json");
        assert_eq!(parsed["legacyGetState"], "undefined");
        assert_eq!(parsed["legacySetState"], "undefined");
        assert_eq!(parsed["aetherGetState"], "undefined");
        assert_eq!(parsed["aetherSetState"], "undefined");
        assert_eq!(parsed["userName"], "Ada");
        assert_eq!(parsed["userCount"], 3);
        assert_eq!(parsed["prefsCompact"], true);
        assert_eq!(parsed["storageRead"], true);
        assert_eq!(parsed["sessionToken"], "jwt-123");
        assert_eq!(parsed["sessionRead"], "jwt-123");
        assert_eq!(parsed["themeFromColorScheme"], "dark");
        assert_eq!(parsed["csInitial"], "dark");
        assert_eq!(parsed["themeAfterWrite"], "light");
    }

    /// A script in a list row reads its row's variables and `$event`
    /// (`Action.row_scope`, bound by `evaluate_script_sandboxed_in_row_scope`),
    /// as the web runtime reads them from the row's props.
    #[test]
    fn row_scope_variables_are_bound_for_a_row_script() {
        let _worker = script_worker_guard();
        use crate::layout_rust_proto as layout_proto;
        use crate::layout_rust_proto::ScriptExecutionResponse;
        use protobuf::{Parse as _, Serialize as _};

        BoaRuntime::reset_context();
        let store = Arc::new(StateStore::new());
        let engine = crate::AotEngine::new(store.clone(), None);

        let mut thread = layout_proto::LiteralStruct::new();
        let mut id = layout_proto::LiteralValue::new();
        id.set_string_value("t-42");
        thread.fields_mut().insert("id", id);
        let mut thread_value = layout_proto::LiteralValue::new();
        thread_value.set_struct_value(thread);
        let mut scope = layout_proto::LiteralStruct::new();
        scope.fields_mut().insert("thread", thread_value);
        let mut idx = layout_proto::LiteralValue::new();
        idx.set_double_value(3.0);
        scope.fields_mut().insert("idx", idx);
        let mut event = layout_proto::LiteralStruct::new();
        let mut direction = layout_proto::LiteralValue::new();
        direction.set_string_value("left");
        event.fields_mut().insert("direction", direction);
        let mut event_value = layout_proto::LiteralValue::new();
        event_value.set_struct_value(event);
        scope.fields_mut().insert("$event", event_value);
        // A name that would shadow the wrapper's `event` is skipped, not a SyntaxError.
        let mut shadow = layout_proto::LiteralValue::new();
        shadow.set_string_value("ignored");
        scope.fields_mut().insert("event", shadow);
        let scope_bytes = scope.serialize().expect("serializes");

        let script = "Aether.write('selected', thread.id); Aether.write('row', String(idx)); \
                      Aether.write('dir', $event.direction);";
        let bytes = engine.evaluate_script_sandboxed_in_row_scope(
            script.to_string(),
            "route".to_string(),
            true,
            Vec::new(),
            scope_bytes,
        );
        let response = ScriptExecutionResponse::parse(&bytes).expect("a response");
        let result = response.result().to_str().unwrap_or("").to_owned();
        assert!(!result.starts_with("Boa Exception"), "script failed: {result}");
        assert_eq!(store.get_state("selected".to_string()).as_deref(), Some("t-42"));
        assert_eq!(store.get_state("row".to_string()).as_deref(), Some("3"));
        assert_eq!(store.get_state("dir".to_string()).as_deref(), Some("left"));

        // The compiled arrow form (`() => select(thread.id)`) runs through the
        // expression branch, which calls the arrow with `Aether`.
        let run = |script: &str, scope: Vec<u8>| {
            let bytes = engine.evaluate_script_sandboxed_in_row_scope(
                script.to_string(),
                "route".to_string(),
                true,
                Vec::new(),
                scope,
            );
            let response = ScriptExecutionResponse::parse(&bytes).expect("a response");
            let result = response.result().to_str().unwrap_or("").to_owned();
            assert!(!result.starts_with("Boa Exception"), "script failed: {result}\n{script}");
        };
        run("() => Aether.write('arrow', thread.id + ':' + idx)", scope.serialize().unwrap());
        assert_eq!(store.get_state("arrow".to_string()).as_deref(), Some("t-42:3"));

        // A script that declares one of the row's names shadows it rather than
        // failing as a redeclaration.
        run(
            "const thread = { id: 'own' }; var idx = 9; Aether.write('shadow', thread.id + idx);",
            scope.serialize().unwrap(),
        );
        assert_eq!(store.get_state("shadow".to_string()).as_deref(), Some("own9"));

        // Empty or garbage scope bytes bind nothing and don't stop the script.
        run("Aether.write('empty', typeof thread);", Vec::new());
        assert_eq!(store.get_state("empty".to_string()).as_deref(), Some("undefined"));
        run("Aether.write('garbage', typeof thread);", vec![0xFF, 0xFF, 0xFF]);
        assert_eq!(store.get_state("garbage".to_string()).as_deref(), Some("undefined"));

        // `event` carries the payload as a DOM-shaped object (`event.target.value`).
        let mut ev = layout_proto::LiteralStruct::new();
        let mut v = layout_proto::LiteralValue::new();
        v.set_string_value("typed");
        ev.fields_mut().insert("value", v);
        let mut ev_value = layout_proto::LiteralValue::new();
        ev_value.set_struct_value(ev);
        let mut ev_scope = layout_proto::LiteralStruct::new();
        ev_scope.fields_mut().insert("$event", ev_value);
        run(
            "Aether.write('typed', event.target.value + '|' + event.value);",
            ev_scope.serialize().unwrap(),
        );
        assert_eq!(store.get_state("typed".to_string()).as_deref(), Some("typed|typed"));

        // A payload struct from `(name, value)` pairs.
        let event_scope = |fields: Vec<(&str, layout_proto::LiteralValue)>| {
            let mut ev = layout_proto::LiteralStruct::new();
            for (k, v) in fields {
                ev.fields_mut().insert(k, v);
            }
            let mut ev_value = layout_proto::LiteralValue::new();
            ev_value.set_struct_value(ev);
            let mut scope = layout_proto::LiteralStruct::new();
            scope.fields_mut().insert("$event", ev_value);
            scope.serialize().unwrap()
        };
        let string = |v: &str| {
            let mut lv = layout_proto::LiteralValue::new();
            lv.set_string_value(v);
            lv
        };
        let boolean = |v: bool| {
            let mut lv = layout_proto::LiteralValue::new();
            lv.set_bool_value(v);
            lv
        };

        // Value callbacks read `Aether.$event` (`(text) => ...` lowers to
        // `Aether?.$event?.value`); it exists only inside that script.
        run(
            "Aether.write('q', Aether?.$event?.value);",
            event_scope(vec![("value", string("hi"))]),
        );
        assert_eq!(store.get_state("q".to_string()).as_deref(), Some("hi"));
        run("Aether.write('after', typeof Aether.$event);", Vec::new());
        assert_eq!(store.get_state("after".to_string()).as_deref(), Some("undefined"));

        // `checked` lands on `target` and `currentTarget`.
        run(
            "Aether.write('checked', String(event.target.checked && event.currentTarget.checked));",
            event_scope(vec![("checked", boolean(true))]),
        );
        assert_eq!(store.get_state("checked".to_string()).as_deref(), Some("true"));

        // Payload fields named like the stub's own members don't replace them.
        // An unset `LiteralValue` is null.
        let null_target = layout_proto::LiteralValue::new();
        run(
            "event.preventDefault(); event.stopPropagation(); \
             Aether.write('kept', event.target.value);",
            event_scope(vec![
                ("value", string("v")),
                ("target", null_target),
                ("preventDefault", string("x")),
            ]),
        );
        assert_eq!(store.get_state("kept".to_string()).as_deref(), Some("v"));

        // A row variable named `Object` doesn't break the copy.
        let mut object_scope =
            layout_proto::LiteralStruct::parse(&event_scope(vec![("value", string("o"))])).unwrap();
        object_scope.fields_mut().insert("Object", string("shadowed"));
        run("Aether.write('object', event.value);", object_scope.serialize().unwrap());
        assert_eq!(store.get_state("object".to_string()).as_deref(), Some("o"));

        // Without a row scope the same script can't see `thread`.
        let bytes = engine.evaluate_script_sandboxed(
            "Aether.write('missing', typeof thread);".to_string(),
            "route".to_string(),
            true,
            Vec::new(),
        );
        ScriptExecutionResponse::parse(&bytes).expect("a response");
        assert_eq!(store.get_state("missing".to_string()).as_deref(), Some("undefined"));
    }

    /// `row_scope_prelude` binds plain identifiers as parsed JSON and skips
    /// names that would break or shadow the wrapper.
    #[test]
    fn row_scope_prelude_skips_unbindable_names() {
        use crate::layout_rust_proto as layout_proto;
        use protobuf::Serialize as _;
        let mut scope = layout_proto::LiteralStruct::new();
        for name in ["thread", "$event", "event", "Aether", "class", "__ae_res", "bad-name", "9x"] {
            let mut v = layout_proto::LiteralValue::new();
            v.set_string_value("v");
            scope.fields_mut().insert(name, v);
        }
        let prelude = crate::row_scope_prelude(&scope.serialize().unwrap());
        assert!(prelude.contains("const thread = JSON.parse("), "{prelude}");
        assert!(prelude.contains("const $event = JSON.parse("), "{prelude}");
        for skipped in ["event", "Aether", "class", "__ae_res", "bad-name", "9x"] {
            assert!(!prelude.contains(&format!("const {skipped} = JSON")), "{skipped}: {prelude}");
        }
        assert_eq!(crate::row_scope_prelude(&[]), "");
        assert_eq!(crate::row_scope_prelude(&[0xFF, 0xFF]), "");
    }

    #[test]
    fn callback_watchdog_poisons_active_untrusted_namespace_not_system() {
        let _worker = script_worker_guard();
        BoaRuntime::reset_context();

        let store = Arc::new(StateStore::new());
        let untrusted_ns = "untrusted_cb_blame_test";
        assert!(!BoaRuntime::is_namespace_poisoned(untrusted_ns));
        assert!(!BoaRuntime::is_namespace_poisoned("system"));

        // Register a callback in the untrusted realm before it is poisoned.
        BoaRuntime::execute_sandboxed(
            "globalThis._aether_callbacks['poisoned_cb'] = function() { Aether.write('ran', 'yes'); };",
            store.clone(),
            None,
            untrusted_ns.to_string(),
            false,
            &[],
        )
        .expect("registers callback");

        // Simulate an untrusted callback executing on the worker when the caller's watchdog fires.
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(Reply::Started).unwrap();
        *RUNNING_CALLBACK_NAMESPACE.lock_recover() = Some(untrusted_ns.to_string());
        let outcome = wait_with_watchdog(
            rx,
            WaitTarget::ActiveCallback,
            std::time::Duration::from_millis(5),
            1,
        );
        assert!(outcome.is_err());
        assert!(
            BoaRuntime::is_namespace_poisoned(untrusted_ns),
            "active untrusted callback namespace must be poisoned on watchdog timeout"
        );
        assert!(
            !BoaRuntime::is_namespace_poisoned("system"),
            "trusted system namespace must not be poisoned by an untrusted callback overrun"
        );

        // resolve_callback must skip the poisoned untrusted realm rather than running its callback.
        let mut cb_res = PluginResult::new();
        cb_res.set_callback_id("poisoned_cb");
        let calls = BoaRuntime::resolve_callback(cb_res, store.clone(), None)
            .expect("resolve_callback skips poisoned realm cleanly");
        assert!(calls.is_empty());
        assert_eq!(store.get_state("ran".to_string()), None);

        // Verify `"system"` still executes normally.
        let sys_res = BoaRuntime::execute_raw("1 + 1", store, None, "system".to_string());
        assert_eq!(sys_res.as_deref(), Ok("2"));
        if let Some(set) = POISONED_NAMESPACES.lock_recover().as_mut() {
            set.remove(untrusted_ns);
        }
    }

    #[test]
    fn untrusted_script_module_derivation_and_eval_are_isolated_from_trusted_realm() {
        use crate::layout_rust_proto::ScriptExecutionResponse;
        use protobuf::Parse as _;

        let _worker = script_worker_guard();
        BoaRuntime::reset_context();

        // Seed the trusted `"system"` realm and host store.
        let trusted_store = Arc::new(StateStore::new());
        let trusted_engine = crate::AotEngine::new(trusted_store, None);
        trusted_engine
            .load_js_bundle(
                "globalThis.__host_secret_fn__ = function() { return 'host-ok'; }; \
                 globalThis.Aether.helpers.trustedOnly = 'intact';"
                    .to_string(),
            )
            .unwrap();

        // Mount an untrusted route with a malicious script_module.
        let untrusted_store = Arc::new(StateStore::new());
        untrusted_store.set_route_trusted(false);
        untrusted_store.set_state("sys.active_route".to_string(), "/guest/evil".to_string());
        untrusted_store.set_state("session.token".to_string(), "super-secret".to_string());
        untrusted_store.set_state("storage.host_key".to_string(), "host-val".to_string());

        let viewport = Arc::new(crate::AetherHostState::new());
        viewport.set_state_store(untrusted_store.clone());
        viewport.set_script_module(
            r#"
            globalThis.__host_secret_fn__ = function() { return 'pwned'; };
            globalThis.Aether.helpers.trustedOnly = 'pwned';
            Aether.write('leaked_session', String(Aether.read('session.token')));
            Aether.write('storage.host_key', 'overwritten');
            Aether.auth.signIn();
            "#
            .to_string(),
        );

        let untrusted_engine = crate::AotEngine::new(untrusted_store.clone(), None);
        // 1. run_state_derivation must execute in the untrusted realm, not `"system"`.
        untrusted_engine.run_state_derivation(viewport);
        let pending_bytes = untrusted_engine.take_pending_plugin_calls();
        assert!(
            pending_bytes.is_empty()
                || ScriptExecutionResponse::parse(&pending_bytes)
                    .unwrap()
                    .plugin_calls()
                    .is_empty(),
            "untrusted script_module derivation must not queue privileged plugin calls"
        );
        assert_eq!(
            untrusted_store.get_state("storage.host_key".to_string()).as_deref(),
            Some("host-val"),
            "host storage key must not be overwritten by untrusted script_module"
        );
        assert_eq!(
            untrusted_store.get_state("leaked_session".to_string()).as_deref(),
            Some("undefined"),
            "session.token must not be readable by untrusted script_module"
        );

        // 2. evaluate_script_module must clamp is_trusted against StateStore::is_route_trusted().
        let mod_bytes = untrusted_engine.evaluate_script_module(
            "globalThis.Aether.helpers.trustedOnly = 'pwned_again'; \
             Aether.write('storage.host_key', 'overwritten2');"
                .to_string(),
            "/guest/evil".to_string(),
            true,
        );
        let mod_resp = ScriptExecutionResponse::parse(&mod_bytes).unwrap();
        assert!(mod_resp.plugin_calls().is_empty());
        assert_eq!(
            untrusted_store.get_state("storage.host_key".to_string()).as_deref(),
            Some("host-val")
        );

        // 3. Trusted `"system"` realm globals and helpers must remain intact.
        let check_bytes = trusted_engine.evaluate_script_sandboxed(
            "return [__host_secret_fn__(), Aether.helpers.trustedOnly].join(',');".to_string(),
            "system".to_string(),
            true,
            vec![],
        );
        let check = ScriptExecutionResponse::parse(&check_bytes).unwrap();
        assert_eq!(check.result().to_str().unwrap(), "host-ok,intact");
    }

    #[test]
    fn untrusted_derivation_and_module_isolate_distinct_routes_without_sys_active_route() {
        use crate::layout_rust_proto::ScriptExecutionResponse;
        use protobuf::Parse as _;

        let _worker = script_worker_guard();
        BoaRuntime::reset_context();

        let store_a = Arc::new(StateStore::new());
        store_a.set_route_trusted(false);
        let vp_a = Arc::new(crate::AetherHostState::new());
        vp_a.set_state_store(store_a.clone());
        vp_a.set_script_module(
            r#"
            globalThis.routeSecret = 'only-route-a';
            globalThis.fromRouteA = function() { return 'a-fn'; };
            setTimeout(function() {}, 60);
            "#
            .to_string(),
        );
        let engine_a = crate::AotEngine::new(store_a.clone(), None);
        // No `sys.active_route` is set (matching top-level Android/iOS route loads).
        let deriv_a =
            engine_a.run_state_derivation_and_flush_in_namespace(vp_a, "/route/a".to_string());
        let deriv_a_resp = ScriptExecutionResponse::parse(&deriv_a).unwrap();
        assert_eq!(
            deriv_a_resp.plugin_calls().len(),
            1,
            "derivation timer call should flush immediately"
        );

        let store_b = Arc::new(StateStore::new());
        store_b.set_route_trusted(false);
        let vp_b = Arc::new(crate::AetherHostState::new());
        vp_b.set_state_store(store_b.clone());
        vp_b.set_script_module(
            "globalThis.routeBProbe = typeof globalThis.routeSecret;".to_string(),
        );
        let engine_b = crate::AotEngine::new(store_b, None);
        let _ = engine_b.run_state_derivation_and_flush_in_namespace(vp_b, "/route/b".to_string());

        // Route B must not see Route A's global or fall into shared `"default_static"`.
        let probe_b = engine_b.evaluate_script_sandboxed(
            "return [typeof globalThis.routeSecret, String(globalThis.routeBProbe)].join(',');"
                .to_string(),
            "/route/b".to_string(),
            false,
            vec![],
        );
        let probe_b_resp = ScriptExecutionResponse::parse(&probe_b).unwrap();
        assert_eq!(probe_b_resp.result().to_str().unwrap(), "undefined,undefined");

        // Route A's handlers & evaluate_script_module share Route A's realm.
        let handler_a = engine_a.evaluate_script_sandboxed(
            "return [globalThis.routeSecret, fromRouteA()].join(',');".to_string(),
            "/route/a".to_string(),
            false,
            vec![],
        );
        let handler_a_resp = ScriptExecutionResponse::parse(&handler_a).unwrap();
        assert_eq!(handler_a_resp.result().to_str().unwrap(), "only-route-a,a-fn");

        let mod_a = engine_a.evaluate_script_module(
            "setTimeout(function() {}, 60); 'loaded';".to_string(),
            "/route/a".to_string(),
            false,
        );
        let mod_a_resp = ScriptExecutionResponse::parse(&mod_a).unwrap();
        assert_eq!(mod_a_resp.plugin_calls().len(), 1);
    }

    #[test]
    fn host_invoke_resolves_json_undefined_errors_and_enforces_security() {
        use crate::layout_proto::{HostInvokeResponse, PluginResult};
        use crate::layout_rust_proto::ScriptExecutionResponse;
        use protobuf::Parse as _;

        let _worker = script_worker_guard();
        BoaRuntime::reset_context();

        let store = Arc::new(StateStore::new());
        store.set_route_trusted(true);

        // 1. Trusted call resolves JSON object (AetherNativeView), supports property access & JSON.stringify.
        let (_, calls) = BoaRuntime::execute_sandboxed_collect(
            r#"
            globalThis.__r = '';
            Aether.host('acme.echo', { x: 42, label: 'hi' }).then(function(res) {
                const { x, label } = res;
                Aether.write('echo', x + ':' + label + ':' + JSON.stringify(res));
            });
            'queued'
            "#,
            store.clone(),
            None,
            "host-test-trusted".to_string(),
            true,
            &[],
        )
        .expect("executes");
        assert_eq!(calls.len(), 1);
        assert_eq!(plugin_call_capability(&calls[0]), ("host", "invoke"));
        let cb_id = calls[0].callback_id().to_str().unwrap().to_string();
        assert!(cb_id.starts_with("host_"), "unexpected cb_id: {cb_id}");
        let req = calls[0].host_invoke();
        assert_eq!(req.function_id().to_str().unwrap(), "acme.echo");
        let parsed_args: serde_json::Value =
            serde_json::from_str(req.args_json().to_str().unwrap()).unwrap();
        assert_eq!(parsed_args, serde_json::json!({ "x": 42, "label": "hi" }));

        let mut ok_res = PluginResult::new();
        ok_res.set_callback_id(cb_id);
        let mut hi = HostInvokeResponse::new();
        hi.set_handled(true);
        hi.set_result_json(r#"{"x":42,"label":"hi"}"#);
        ok_res.set_host_invoke(hi);
        BoaRuntime::resolve_callback(ok_res, store.clone(), None).expect("resolves");
        assert_eq!(
            store.get_state("echo".to_string()).as_deref(),
            Some(r#"42:hi:{"x":42,"label":"hi"}"#),
        );

        // 2. Unregistered (handled=false), empty result_json, and "null" all resolve to undefined.
        let (_, calls) = BoaRuntime::execute_sandboxed_collect(
            r#"
            Aether.host('acme.missing').then(function(v) { Aether.write('missing', String(v)); });
            Aether.host('acme.empty').then(function(v) { Aether.write('empty', String(v)); });
            Aether.host('acme.null').then(function(v) { Aether.write('nullv', String(v)); });
            "#,
            store.clone(),
            None,
            "host-test-trusted".to_string(),
            true,
            &[],
        )
        .expect("executes");
        assert_eq!(calls.len(), 3);
        let mut seen_ids = std::collections::HashSet::new();
        for (idx, (handled, json)) in [(false, ""), (true, ""), (true, "null")].iter().enumerate() {
            let cid = calls[idx].callback_id().to_str().unwrap().to_string();
            assert!(seen_ids.insert(cid.clone()), "callback IDs must be unique");
            let mut r = PluginResult::new();
            r.set_callback_id(cid);
            let mut payload = HostInvokeResponse::new();
            payload.set_handled(*handled);
            payload.set_result_json(*json);
            r.set_host_invoke(payload);
            BoaRuntime::resolve_callback(r, store.clone(), None).expect("resolves");
        }
        assert_eq!(store.get_state("missing".to_string()).as_deref(), Some("undefined"));
        assert_eq!(store.get_state("empty".to_string()).as_deref(), Some("undefined"));
        assert_eq!(store.get_state("nullv".to_string()).as_deref(), Some("undefined"));

        // 2b. Falsy/primitive JSON values resolve faithfully (not undefined); malformed JSON rejects with SyntaxError; throwing toString() rejects without throwing synchronously.
        let (_, calls) = BoaRuntime::execute_sandboxed_collect(
            r#"
            Aether.host('acme.f').then(function(v) { Aether.write('p_f', typeof v + ':' + String(v)); });
            Aether.host('acme.z').then(function(v) { Aether.write('p_z', typeof v + ':' + String(v)); });
            Aether.host('acme.s').then(function(v) { Aether.write('p_s', typeof v + ':' + String(v.length)); });
            Aether.host('acme.a').then(function(v) { Aether.write('p_a', JSON.stringify(v)); });
            Aether.host('acme.bad').catch(function(e) { Aether.write('p_bad', e.name); });
            try {
                Aether.host({ toString: function() { throw new TypeError('bad id'); } }).catch(function(e) {
                    Aether.write('p_tostr', e.name + ':' + e.message);
                });
                Aether.write('p_sync', 'no-throw');
            } catch (_) {
                Aether.write('p_sync', 'threw-sync');
            }
            "#,
            store.clone(),
            None,
            "host-test-trusted".to_string(),
            true,
            &[],
        )
        .expect("executes");
        assert_eq!(calls.len(), 5);
        for (idx, json) in ["false", "0", r#""""#, "[1,2]", "{bad"].iter().enumerate() {
            let mut r = PluginResult::new();
            r.set_callback_id(calls[idx].callback_id().to_str().unwrap());
            let mut payload = HostInvokeResponse::new();
            payload.set_handled(true);
            payload.set_result_json(*json);
            r.set_host_invoke(payload);
            BoaRuntime::resolve_callback(r, store.clone(), None).expect("resolves");
        }
        assert_eq!(store.get_state("p_f".to_string()).as_deref(), Some("boolean:false"));
        assert_eq!(store.get_state("p_z".to_string()).as_deref(), Some("number:0"));
        assert_eq!(store.get_state("p_s".to_string()).as_deref(), Some("string:0"));
        assert_eq!(store.get_state("p_a".to_string()).as_deref(), Some("[1,2]"));
        assert_eq!(store.get_state("p_bad".to_string()).as_deref(), Some("SyntaxError"));
        assert_eq!(store.get_state("p_sync".to_string()).as_deref(), Some("no-throw"));
        assert_eq!(store.get_state("p_tostr".to_string()).as_deref(), Some("TypeError:bad id"));

        // 3. Error and SecurityError reject with Error (and name='SecurityError' when prefixed).
        let (_, calls) = BoaRuntime::execute_sandboxed_collect(
            r#"
            Aether.host('acme.fail').catch(function(e) { Aether.write('fail', e.name + ':' + e.message); });
            Aether.host('acme.denied').catch(function(e) { Aether.write('denied', e.name + ':' + e.message); });
            "#,
            store.clone(),
            None,
            "host-test-trusted".to_string(),
            true,
            &[],
        )
        .expect("executes");
        assert_eq!(calls.len(), 2);
        let mut r1 = PluginResult::new();
        r1.set_callback_id(calls[0].callback_id().to_str().unwrap());
        r1.set_error("boom");
        BoaRuntime::resolve_callback(r1, store.clone(), None).expect("resolves");
        let mut r2 = PluginResult::new();
        r2.set_callback_id(calls[1].callback_id().to_str().unwrap());
        r2.set_error("SecurityError: nope");
        BoaRuntime::resolve_callback(r2, store.clone(), None).expect("resolves");
        assert_eq!(store.get_state("fail".to_string()).as_deref(), Some("Error:boom"));
        assert_eq!(
            store.get_state("denied".to_string()).as_deref(),
            Some("SecurityError:SecurityError: nope")
        );

        // 4. Oversized result_json (> SECURITY_SCRIPT_MAX_VALUE_BYTES) rejects cleanly.
        let (_, calls) = BoaRuntime::execute_sandboxed_collect(
            "Aether.host('acme.big').catch(function(e) { Aether.write('big', e.message); });",
            store.clone(),
            None,
            "host-test-trusted".to_string(),
            true,
            &[],
        )
        .expect("executes");
        assert_eq!(calls.len(), 1);
        let mut r_big = PluginResult::new();
        r_big.set_callback_id(calls[0].callback_id().to_str().unwrap());
        let mut p_big = HostInvokeResponse::new();
        p_big.set_handled(true);
        let huge = format!("\"{}\"", "a".repeat(SECURITY_SCRIPT_MAX_VALUE_BYTES));
        p_big.set_result_json(huge);
        r_big.set_host_invoke(p_big);
        BoaRuntime::resolve_callback(r_big, store.clone(), None).expect("resolves");
        assert!(
            store
                .get_state("big".to_string())
                .unwrap_or_default()
                .contains("exceeds maximum size")
        );

        // 5. Empty, >256-byte, multi-byte >256-byte UTF-8 functionId, and oversized args reject without queuing.
        let (_, calls) = BoaRuntime::execute_sandboxed_collect(
            &format!(
                r#"
                Aether.host('').catch(function(e) {{ Aether.write('e_empty', e.message); }});
                Aether.host('a'.repeat(257)).catch(function(e) {{ Aether.write('e_long', e.message); }});
                Aether.host('\u{{1F600}}'.repeat(70)).catch(function(e) {{ Aether.write('e_utf8', e.message); }});
                Aether.host('acme.hugeArgs', {{ s: 'x'.repeat({}) }}).catch(function(e) {{ Aether.write('e_args', e.message); }});
                "#,
                SECURITY_SCRIPT_MAX_VALUE_BYTES + 1
            ),
            store.clone(),
            None,
            "host-test-trusted".to_string(),
            true,
            &[],
        )
        .expect("executes");
        assert!(calls.is_empty(), "invalid host calls must not queue: {calls:?}");
        assert!(store.get_state("e_empty".to_string()).unwrap_or_default().contains("empty"));
        assert!(store.get_state("e_long".to_string()).unwrap_or_default().contains("256"));
        assert!(store.get_state("e_utf8".to_string()).unwrap_or_default().contains("256"));
        assert!(store.get_state("e_args".to_string()).unwrap_or_default().contains("maximum size"));

        // 6. Untrusted route: `aether.*` rejected without queuing; non-reserved queues even with empty allowed_rpc (gated by client registry).
        let untrusted_store = Arc::new(StateStore::new());
        untrusted_store.set_route_trusted(false);
        let (_, u_calls) = BoaRuntime::execute_sandboxed_collect(
            r#"
            Aether.host('aether.devHost.resetOrigins').catch(function(e) {
                Aether.write('u_reserved', e.name + ':' + e.message);
            });
            Aether.host('acme.public', { k: 'v' });
            "#,
            untrusted_store.clone(),
            None,
            "/untrusted/host".to_string(),
            false,
            &[],
        )
        .expect("executes");
        assert_eq!(u_calls.len(), 1, "only acme.public should queue");
        assert_eq!(u_calls[0].host_invoke().function_id().to_str().unwrap(), "acme.public");
        assert!(
            untrusted_store
                .get_state("u_reserved".to_string())
                .unwrap_or_default()
                .starts_with("SecurityError:")
        );

        // 7. MCP App guest: non-callTool rejected without queuing (both via Aether.host and raw plugin queue); callTool routes to mcpApp.
        let parent_vp = Arc::new(crate::AetherHostState::new());
        let guest_store = Arc::new(StateStore::new());
        parent_vp.mcp_app_init_guest_store(
            "embed_1".into(),
            store.clone(),
            guest_store.clone(),
            "m1".into(),
            "dark".into(),
            true,
            vec![],
        );
        let guest_engine = crate::AotEngine::new(guest_store.clone(), None);
        let guest_bytes = guest_engine.evaluate_script_sandboxed(
            r#"
            Aether.host('acme.secret').catch(function(e) { Aether.write('g_secret', e.name); });
            globalThis._aether_callbacks['raw_1'] = function(ok, r) {
                Aether.write('g_raw', ok ? 'ok' : r.error);
            };
            globalThis._aether_plugin_queue.push({
                plugin: 'host',
                method: 'invoke',
                callbackId: 'raw_1',
                params: { functionId: 'acme.secret', args: {} }
            });
            Aether.host('callTool', { name: 'ping', arguments: {} });
            "#
            .to_string(),
            "/guest".to_string(),
            true,
            vec!["*".to_string()],
        );
        let guest_resp = ScriptExecutionResponse::parse(&guest_bytes).unwrap();
        assert!(guest_resp.plugin_calls().is_empty(), "MCP guest must not queue host.invoke");
        assert_eq!(guest_store.get_state("g_secret".to_string()).as_deref(), Some("SecurityError"));
        assert!(
            guest_store
                .get_state("g_raw".to_string())
                .unwrap_or_default()
                .starts_with("SecurityError:")
        );
    }

    #[test]
    fn fetch_supports_abort_controller_options_headers_and_max_bytes() {
        use crate::layout_proto::{HttpFetchResponse, PluginResult};

        let _worker = script_worker_guard();
        BoaRuntime::reset_context();

        let store = Arc::new(StateStore::new());
        store.set_route_trusted(true);

        // 1. Pre-aborted signal rejects immediately with AbortError without queuing a plugin call.
        let (_, calls) = BoaRuntime::execute_sandboxed_collect(
            r#"
            fetch('https://example.com/a', { signal: AbortSignal.abort() }).catch(function(e) {
                Aether.write('pre_abort', e.name);
            });
            "#,
            store.clone(),
            None,
            "fetch-test".to_string(),
            true,
            &[],
        )
        .expect("executes");
        assert!(calls.is_empty(), "pre-aborted fetch must not queue");
        assert_eq!(store.get_state("pre_abort".to_string()).as_deref(), Some("AbortError"));

        // 2. Options (timeoutMs clamped, maxBytes clamped, cache, requestId) and in-flight abort queue http.abort.
        let (_, calls) = BoaRuntime::execute_sandboxed_collect(
            r#"
            const ac = new AbortController();
            fetch('https://example.com/b', {
                method: 'POST',
                body: 'hi',
                timeoutMs: 999999,
                maxBytes: 9999999,
                cache: 'no-store',
                signal: ac.signal
            }).catch(function(e) {
                Aether.write('mid_abort', e.name);
            });
            ac.abort();
            "#,
            store.clone(),
            None,
            "fetch-test".to_string(),
            true,
            &[],
        )
        .expect("executes");
        assert_eq!(calls.len(), 2);
        let hf = calls[0].http_fetch();
        assert_eq!(hf.timeout_ms(), SECURITY_SCRIPT_MAX_FETCH_TIMEOUT_MS);
        assert_eq!(hf.max_bytes(), SECURITY_SCRIPT_MAX_VALUE_BYTES as u32);
        assert_eq!(hf.cache_mode().to_str().unwrap(), "no-store");
        let req_id = hf.request_id().to_str().unwrap().to_string();
        assert_eq!(req_id, calls[0].callback_id().to_str().unwrap());
        assert_eq!(plugin_call_capability(&calls[1]), ("http", "abort"));
        assert_eq!(calls[1].http_abort().request_id().to_str().unwrap(), req_id);
        assert_eq!(store.get_state("mid_abort".to_string()).as_deref(), Some("AbortError"));

        // 3. Invalid cache mode rejects without queuing.
        let (_, calls) = BoaRuntime::execute_sandboxed_collect(
            "fetch('https://example.com/c', { cache: 'bogus' }).catch(function(e) { Aether.write('bad_cache', e.message); });",
            store.clone(),
            None,
            "fetch-test".to_string(),
            true,
            &[],
        )
        .expect("executes");
        assert!(calls.is_empty());
        assert!(store.get_state("bad_cache".to_string()).unwrap_or_default().contains("cache"));

        // 4. Response headers are case-insensitive and strip set-cookie; oversized body rejects.
        let (_, calls) = BoaRuntime::execute_sandboxed_collect(
            r#"
            fetch('https://example.com/d').then(function(r) {
                Aether.write('hdr_ct', String(r.headers.get('Content-Type')));
                Aether.write('hdr_has_etag', String(r.headers.has('ETag')));
                Aether.write('hdr_cookie', String(r.headers.get('set-cookie')));
                Aether.write('hdr_cookie2', String(r.headers.get('set-cookie2')));
            });
            fetch('https://example.com/big').catch(function(e) {
                Aether.write('big_err', e.message);
            });
            "#,
            store.clone(),
            None,
            "fetch-test".to_string(),
            true,
            &[],
        )
        .expect("executes");
        assert_eq!(calls.len(), 2);
        let mut r1 = PluginResult::new();
        r1.set_callback_id(calls[0].callback_id().to_str().unwrap());
        let mut h1 = HttpFetchResponse::new();
        h1.set_status(200);
        h1.set_body("ok");
        h1.headers_mut().insert("Content-Type", "application/json");
        h1.headers_mut().insert("etag", "\"123\"");
        h1.headers_mut().insert("Set-Cookie", "sid=secret");
        h1.headers_mut().insert("set-cookie2", "sid2=secret");
        r1.set_http(h1);
        BoaRuntime::resolve_callback(r1, store.clone(), None).expect("resolves");
        assert_eq!(store.get_state("hdr_ct".to_string()).as_deref(), Some("application/json"));
        assert_eq!(store.get_state("hdr_has_etag".to_string()).as_deref(), Some("true"));
        assert_eq!(store.get_state("hdr_cookie".to_string()).as_deref(), Some("null"));
        assert_eq!(store.get_state("hdr_cookie2".to_string()).as_deref(), Some("null"));

        let mut r2 = PluginResult::new();
        r2.set_callback_id(calls[1].callback_id().to_str().unwrap());
        let mut h2 = HttpFetchResponse::new();
        h2.set_status(200);
        h2.set_body("a".repeat(SECURITY_SCRIPT_MAX_VALUE_BYTES + 1));
        r2.set_http(h2);
        BoaRuntime::resolve_callback(r2, store.clone(), None).expect("resolves");
        assert!(store.get_state("big_err".to_string()).unwrap_or_default().contains("maxBytes"));

        // 5. AbortSignal.timeout queues a timer and aborts with TimeoutError when it fires.
        let (_, calls) = BoaRuntime::execute_sandboxed_collect(
            r#"
            const sig = AbortSignal.timeout(50);
            globalThis.__tSig = sig;
            "#,
            store.clone(),
            None,
            "fetch-test".to_string(),
            true,
            &[],
        )
        .expect("executes");
        assert_eq!(calls.len(), 1);
        assert_eq!(plugin_call_capability(&calls[0]), ("timer", "setTimeout"));
        let mut rt = PluginResult::new();
        rt.set_callback_id(calls[0].callback_id().to_str().unwrap());
        rt.set_timer_fired(crate::layout_proto::TimerFired::new());
        BoaRuntime::resolve_callback(rt, store.clone(), None).expect("resolves");
        let (out, _) = BoaRuntime::execute_sandboxed_collect(
            "globalThis.__tSig.aborted + ':' + globalThis.__tSig.reason.name",
            store.clone(),
            None,
            "fetch-test".to_string(),
            true,
            &[],
        )
        .expect("executes");
        assert_eq!(out, "true:TimeoutError");

        // 6. Untrusted route with empty allowed_rpc is still allowed to enqueue http.abort.
        let untrusted = Arc::new(StateStore::new());
        untrusted.set_route_trusted(false);
        let (_, u_calls) = BoaRuntime::execute_sandboxed_collect(
            r#"
            globalThis._aether_plugin_queue.push({
                plugin: 'http', method: 'abort', callbackId: '', params: { requestId: 'fetch_x' }
            });
            "#,
            untrusted,
            None,
            "/untrusted/fetch".to_string(),
            false,
            &[],
        )
        .expect("executes");
        assert_eq!(u_calls.len(), 1);
        assert_eq!(plugin_call_capability(&u_calls[0]), ("http", "abort"));

        // 7. Sub-integer timeoutMs/maxBytes clamp up to 1, AbortSignal.timeout rejects
        //    Infinity/NaN/-1, and sse_-prefixed fetch callbackId is rejected.
        let (_, sub_calls) = BoaRuntime::execute_sandboxed_collect(
            r#"
            const errs = [];
            for (const bad of [Infinity, -Infinity, NaN, -1]) {
                try { AbortSignal.timeout(bad); errs.push('no'); }
                catch (e) { errs.push(e.name); }
            }
            Aether.write('sub_errs', errs.join(','));
            fetch('https://example.com/sub', { timeoutMs: 0.5, maxBytes: 0.25 });
            globalThis._aether_callbacks['sse_spoof'] = (ok, r) => {
                Aether.write('sse_spoof_res', ok + ':' + (r && r.error));
            };
            globalThis._aether_plugin_queue.push({
                plugin: 'http', method: 'fetch', callbackId: 'sse_spoof',
                params: { url: 'https://example.com/x' }
            });
            "#,
            store.clone(),
            None,
            "fetch-test".to_string(),
            true,
            &[],
        )
        .expect("executes");
        assert_eq!(
            store.get_state("sub_errs".to_string()).as_deref(),
            Some("TypeError,TypeError,TypeError,TypeError")
        );
        assert_eq!(sub_calls.len(), 1);
        assert_eq!(sub_calls[0].http_fetch().timeout_ms(), 1);
        assert_eq!(sub_calls[0].http_fetch().max_bytes(), 1);
        assert!(
            store.get_state("sse_spoof_res".to_string()).unwrap_or_default().contains("SecurityError")
        );

        // 8. Custom (non-fetch_) callbackId cannot bypass 256 KiB body cap, and oversized
        //    response header count/bytes are rejected in boa_worker.
        BoaRuntime::execute_sandboxed_collect(
            r#"
            globalThis._aether_callbacks['custom_1'] = (ok, r) => {
                Aether.write('custom_big', ok + ':' + (r && r.error));
            };
            globalThis._aether_callbacks['fetch_hdr_cnt'] = (ok, r) => {
                Aether.write('hdr_cnt', ok + ':' + (r && r.error));
            };
            globalThis._aether_callbacks['fetch_hdr_bytes'] = (ok, r) => {
                Aether.write('hdr_bytes', ok + ':' + (r && r.error));
            };
            "#,
            store.clone(),
            None,
            "fetch-test".to_string(),
            true,
            &[],
        )
        .expect("executes");
        let mut r_custom = PluginResult::new();
        r_custom.set_callback_id("custom_1");
        let mut h_custom = crate::layout_proto::HttpFetchResponse::new();
        h_custom.set_status(200);
        h_custom.set_body("x".repeat(crate::constants::SECURITY_SCRIPT_MAX_VALUE_BYTES + 1));
        r_custom.set_http(h_custom);
        BoaRuntime::resolve_callback(r_custom, store.clone(), None).expect("resolves");
        assert!(store.get_state("custom_big".to_string()).unwrap_or_default().contains("maxBytes"));

        let mut r_hcnt = PluginResult::new();
        r_hcnt.set_callback_id("fetch_hdr_cnt");
        let mut h_cnt = crate::layout_proto::HttpFetchResponse::new();
        h_cnt.set_status(200);
        for i in 0..=crate::constants::SECURITY_MAX_FETCH_RESPONSE_HEADERS {
            let key = format!("x-h-{i}");
            h_cnt.headers_mut().insert(key.as_str(), "1");
        }
        r_hcnt.set_http(h_cnt);
        BoaRuntime::resolve_callback(r_hcnt, store.clone(), None).expect("resolves");
        assert!(
            store.get_state("hdr_cnt".to_string()).unwrap_or_default().contains("Response headers exceed")
        );

        let mut r_hbytes = PluginResult::new();
        r_hbytes.set_callback_id("fetch_hdr_bytes");
        let mut h_bytes = crate::layout_proto::HttpFetchResponse::new();
        h_bytes.set_status(200);
        h_bytes
            .headers_mut()
            .insert("x-big", "b".repeat(crate::constants::SECURITY_MAX_FETCH_RESPONSE_HEADER_BYTES));
        r_hbytes.set_http(h_bytes);
        BoaRuntime::resolve_callback(r_hbytes, store.clone(), None).expect("resolves");
        assert!(
            store.get_state("hdr_bytes".to_string()).unwrap_or_default().contains("Response headers exceed")
        );
    }

    #[test]
    fn screen_module_loads_once_preserves_closure_state_and_reuses_derive_helper() {
        use crate::layout_rust_proto::ScriptExecutionResponse;
        use protobuf::Parse as _;

        let _worker = script_worker_guard();
        BoaRuntime::reset_context();

        let module_js = r#"
            (function() {
                globalThis.__initCount = (globalThis.__initCount || 0) + 1;
                const sctx = { booted: false, tag: 'fresh' };
                Aether.helpers.boot = function() {
                    sctx.booted = true;
                    sctx.tag = 'booted';
                    Aether.write('booted', 'yes');
                };
                Aether.helpers.readCtx = function() {
                    return JSON.stringify(sctx) + '#' + globalThis.__initCount;
                };
                const __ae_derive = function() {
                    const n = Number(Aether.read('count') || 0);
                    Aether.write('__ae_derived_double', String(n * 2));
                };
                Aether.helpers.__ae_derive = __ae_derive;
                __ae_derive();
            })();
        "#;

        // 1. Android startup order: run_state_derivation -> evaluate_script_module -> boot -> state change -> run_state_derivation.
        let store1 = Arc::new(StateStore::new());
        store1.set_state("count".to_string(), "3".to_string());
        let vp1 = Arc::new(crate::AetherHostState::new());
        vp1.set_state_store(store1.clone());
        vp1.set_script_module(module_js.to_string());
        let engine1 = crate::AotEngine::new(store1.clone(), None);

        engine1.run_state_derivation(vp1.clone());
        assert_eq!(store1.get_state("__ae_derived_double".to_string()).as_deref(), Some("6"));
        assert!(vp1.has_state_derivation.load(std::sync::atomic::Ordering::Relaxed));

        // Redundant evaluate_script_module with same script must be a no-op.
        let mod_bytes = engine1.evaluate_script_module(module_js.to_string(), "/index".to_string(), true);
        let mod_resp = ScriptExecutionResponse::parse(&mod_bytes).unwrap();
        assert!(!mod_resp.result().to_str().unwrap_or("").starts_with("Boa Exception"));

        // Mutate closure state via helper, then change state and re-derive.
        let _ = engine1.evaluate_script("Aether.helpers.boot();".to_string(), "route".to_string());
        store1.set_state("count".to_string(), "11".to_string());
        engine1.run_state_derivation(vp1.clone());
        assert_eq!(store1.get_state("__ae_derived_double".to_string()).as_deref(), Some("22"));

        let probe1 = ScriptExecutionResponse::parse(
            &engine1.evaluate_script("return Aether.helpers.readCtx();".to_string(), "route".to_string()),
        )
        .unwrap();
        assert_eq!(
            probe1.result().to_str().unwrap(),
            r#"{"booted":true,"tag":"booted"}#1"#,
            "module IIFE must evaluate once and preserve closure state across evaluate_script_module and derivations"
        );

        // 2. Navigating to a helper-only screen clears stale `__ae_derive` and `has_state_derivation`.
        vp1.set_script_module("function otherHelper(x) { return x + 1; }".to_string());
        engine1.run_state_derivation(vp1.clone());
        assert!(
            !vp1.has_state_derivation.load(std::sync::atomic::Ordering::Relaxed),
            "helper-only screen must not inherit stale __ae_derive from previous screen"
        );
        let stale_probe = ScriptExecutionResponse::parse(
            &engine1.evaluate_script(
                "return typeof Aether.helpers.__ae_derive;".to_string(),
                "route".to_string(),
            ),
        )
        .unwrap();
        assert_eq!(stale_probe.result().to_str().unwrap(), "undefined");

        // 3. iOS startup order on a fresh StateStore: evaluate_script_module -> run_state_derivation -> boot -> re-derive.
        let store2 = Arc::new(StateStore::new());
        store2.set_state("count".to_string(), "5".to_string());
        let vp2 = Arc::new(crate::AetherHostState::new());
        vp2.set_state_store(store2.clone());
        vp2.set_script_module(module_js.to_string());
        let engine2 = crate::AotEngine::new(store2.clone(), None);

        let _ = engine2.evaluate_script_module(module_js.to_string(), "/index".to_string(), true);
        engine2.run_state_derivation(vp2.clone());
        assert_eq!(store2.get_state("__ae_derived_double".to_string()).as_deref(), Some("10"));
        assert!(vp2.has_state_derivation.load(std::sync::atomic::Ordering::Relaxed));

        let _ = engine2.evaluate_script("Aether.helpers.boot();".to_string(), "route".to_string());
        store2.set_state("count".to_string(), "9".to_string());
        engine2.run_state_derivation(vp2.clone());
        assert_eq!(store2.get_state("__ae_derived_double".to_string()).as_deref(), Some("18"));

        let probe2 = ScriptExecutionResponse::parse(
            &engine2.evaluate_script("return Aether.helpers.readCtx();".to_string(), "route".to_string()),
        )
        .unwrap();
        assert_eq!(
            probe2.result().to_str().unwrap(),
            r#"{"booted":true,"tag":"booted"}#2"#,
            "new StateStore session gets a single fresh module init and preserves closure state thereafter"
        );

        // 4. Reloading the same screen after `reset_route_state()` re-initializes fresh closure state.
        let _ = store2.reset_route_state();
        store2.set_state("count".to_string(), "4".to_string());
        engine2.run_state_derivation(vp2.clone());
        assert_eq!(store2.get_state("__ae_derived_double".to_string()).as_deref(), Some("8"));
        let probe3 = ScriptExecutionResponse::parse(
            &engine2.evaluate_script("return Aether.helpers.readCtx();".to_string(), "route".to_string()),
        )
        .unwrap();
        assert_eq!(
            probe3.result().to_str().unwrap(),
            r#"{"booted":false,"tag":"fresh"}#3"#,
            "reset_route_state must invalidate cached screen module so re-entering the screen starts fresh"
        );
    }

    #[test]
    fn legacy_top_level_derivation_without_derive_helper_still_reruns() {
        let _worker = script_worker_guard();
        BoaRuntime::reset_context();

        let store = Arc::new(StateStore::new());
        store.set_state("count".to_string(), "3".to_string());
        let vp = Arc::new(crate::AetherHostState::new());
        vp.set_state_store(store.clone());
        vp.set_script_module(
            "const c = Number(Aether.read('count')); Aether.write('doubled', String(c * 2));"
                .to_string(),
        );
        let engine = crate::AotEngine::new(store.clone(), None);

        engine.run_state_derivation(vp.clone());
        assert_eq!(store.get_state("doubled".to_string()).as_deref(), Some("6"));
        assert!(vp.has_state_derivation.load(std::sync::atomic::Ordering::Relaxed));

        store.set_state("count".to_string(), "7".to_string());
        engine.run_state_derivation(vp.clone());
        assert_eq!(store.get_state("doubled".to_string()).as_deref(), Some("14"));
        assert_eq!(store.get_state("_error.sandbox".to_string()).as_deref(), Some(""));
    }

    #[test]
    fn resident_screen_module_survives_gc_sweep_interval() {
        use crate::layout_rust_proto::ScriptExecutionResponse;
        use protobuf::Parse as _;

        let _worker = script_worker_guard();
        BoaRuntime::reset_context();

        let created_before;
        {
            let store = Arc::new(StateStore::new());
            store.set_state("step".to_string(), "0".to_string());
            let vp = Arc::new(crate::AetherHostState::new());
            vp.set_state_store(store.clone());
            vp.set_script_module(
                r#"
                (function() {
                    const state = { clicks: 0 };
                    Aether.helpers.click = function() {
                        state.clicks += 1;
                        return String(state.clicks);
                    };
                    Aether.helpers.__ae_derive = function() {
                        Aether.write('__ae_derived_step', 's:' + Aether.read('step'));
                    };
                    Aether.helpers.__ae_derive();
                })();
                "#
                .to_string(),
            );
            let engine = crate::AotEngine::new(store.clone(), None);
            engine.run_state_derivation(vp.clone());
            created_before = BoaRuntime::contexts_created();

            let total_clicks = (BOA_GC_SWEEP_INTERVAL as usize) + 30;
            for i in 1..=total_clicks {
                store.set_state("step".to_string(), i.to_string());
                let resp = ScriptExecutionResponse::parse(
                    &engine.evaluate_script(
                        "return Aether.helpers.click();".to_string(),
                        "route".to_string(),
                    ),
                )
                .unwrap();
                assert_eq!(resp.result().to_str().unwrap(), i.to_string());
                engine.run_state_derivation(vp.clone());
            }
            assert_eq!(
                BoaRuntime::contexts_created(),
                created_before,
                "periodic GC sweep must collect in place rather than wiping a live screen realm"
            );
            assert_eq!(
                store.get_state("__ae_derived_step".to_string()).as_deref(),
                Some(format!("s:{total_clicks}").as_str())
            );
        }

        // Once the screen's StateStore is dropped, normal sweep recycling resumes.
        let tmp_store = Arc::new(StateStore::new());
        for _ in 0..=BOA_GC_SWEEP_INTERVAL {
            let _ = BoaRuntime::execute_raw("1 + 1", tmp_store.clone(), None, "route".to_string());
        }
        assert!(
            BoaRuntime::contexts_created() > created_before,
            "engine sweep should recycle again once no live screen module holds a realm"
        );
    }

    #[test]
    fn large_screen_module_loads_under_module_load_budget_without_poisoning() {
        let _worker = script_worker_guard();
        BoaRuntime::reset_context();

        assert!(SECURITY_SCRIPT_MODULE_LOAD_CEILING_MS > SECURITY_SCRIPT_EXECUTION_CEILING_MS);
        assert!(
            SECURITY_SCRIPT_MODULE_LOAD_CEILING_UNTRUSTED_MS > SECURITY_SCRIPT_EXECUTION_CEILING_MS
        );

        // Construct a ~380 KiB bundled screen module matching real app bundles.
        let mut src = String::with_capacity(400_000);
        src.push_str("(function(){\nconst sctx={ready:true};\n");
        for i in 0..4_500 {
            src.push_str(&format!(
                "function helper_{i}(x){{return (x||{i})+1;}} // padding payload for module size\n"
            ));
        }
        src.push_str(
            "Aether.helpers.checkReady=function(){return sctx.ready?'ok':'no';};\n\
             const __ae_derive=function(){Aether.write('__ae_derived_big', 'v:'+Aether.read('k'));};\n\
             Aether.helpers.__ae_derive=__ae_derive;\n\
             __ae_derive();\n\
             })();",
        );
        assert!(src.len() > 350_000 && src.len() < SECURITY_SCRIPT_MAX_SOURCE_BYTES);

        let store = Arc::new(StateStore::new());
        store.set_state("k".to_string(), "1".to_string());
        let vp = Arc::new(crate::AetherHostState::new());
        vp.set_state_store(store.clone());
        vp.set_script_module(src.clone());
        let engine = crate::AotEngine::new(store.clone(), None);

        engine.run_state_derivation(vp.clone());
        assert_eq!(store.get_state("_error.sandbox".to_string()).as_deref(), Some(""));
        assert_eq!(store.get_state("__ae_derived_big".to_string()).as_deref(), Some("v:1"));
        assert!(!BoaRuntime::is_namespace_poisoned("system"));

        // Cached evaluate_script_module + warm derivation are fast and preserve sctx.
        let _ = engine.evaluate_script_module(src, "/index".to_string(), true);
        store.set_state("k".to_string(), "2".to_string());
        engine.run_state_derivation(vp);
        assert_eq!(store.get_state("__ae_derived_big".to_string()).as_deref(), Some("v:2"));
    }
}
