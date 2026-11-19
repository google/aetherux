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

//! Web definition bundles, pre-derived layouts, changed-key fast paths and dynamic lang/dir.

use super::*;

/// Web boot contract, D1/D3/D5 (`docs/web.md`, "Boot sequence"):
/// `__AE_RUNTIME__` and `__AE_MODULE__` are definition bundles that may
/// evaluate in either order, nothing may run a hook or touch state while
/// they evaluate, and only `Aether.boot()` observes both.
///
/// The fixture exercises every read the module prologue used to take at
/// evaluation time -- `Platform.OS`, `useWindowDimensions()`,
/// `useColorScheme()`, a `useRouter()` alias, a state read -- plus a mount
/// effect with a cleanup. It is compiled once and evaluated in two fresh
/// Boa contexts against a stub of what the web runtime installs at
/// evaluation (`aether.ts` definition phase + `hooks.ts` import time):
/// runtime-first, the emitted order, and module-first. Both orders must
/// boot, and the program must then behave identically -- the same host
/// description, the same navigation, the same state, the mount effect run
/// exactly once and only after boot, the cleanup run on disappear.
///
/// The Boa bootstrap models a mobile host and pre-installs `Aether`; each
/// context is first reset to the blank global a browser has before any
/// bundle runs, so the two orders differ in nothing but order.
///
/// Red until the compiler lowers `useEffect(fn, [])` to the screen
/// component's lifecycle scope and makes the module prologue lazy (plan
/// §4, the compiler side of the same CL). Every violation is
/// collected and reported together so one run shows all remaining work.
/// It stays red on purpose: no `#[ignore]`.
#[test]
#[cfg(all(feature = "boa_scripting", feature = "jit_resolver"))]
fn test_web_definition_bundles_commute_under_boot() {
    let _worker = crate::boa_runtime::script_worker_guard();
    const FIXTURE_TSX: &str = r#"
export default function BootFixture() {
  const [status, setStatus] = useState('idle');
  const [count, setCount] = useState(0);
  const router = useRouter();

  useEffect(() => {
    setStatus('mounted');
    return () => {
      setStatus('unmounted');
    };
  }, []);

  const describeHost = () => {
    const dims = useWindowDimensions();
    return Platform.OS + '/' + dims.width + '/' + useColorScheme();
  };
  const goHome = () => {
    router.push('/home');
  };
  const bump = () => {
    setCount(count + 1);
  };

  return (
    <main>
      <h1>{status}</h1>
      <p>{count}</p>
      <button onClick={bump}>Bump</button>
      <button onClick={goHome}>Home</button>
      <button onClick={describeHost}>Describe</button>
    </main>
  );
}
"#;

    // The global a browser has before `__AE_RUNTIME__` or `__AE_MODULE__`
    // evaluates: no `Aether` at all. (The Boa bootstrap installs a mobile
    // `Aether` with `sys` getters and a state proxy; a web page has none of
    // it, and leaving it in place would satisfy the module's eval-time
    // reads by accident and hide exactly what this test is for.)
    const BLANK_PAGE: &str = r#"
delete globalThis.Aether;
delete globalThis.aether;
globalThis.window = globalThis;
"#;

    // What the web runtime bundle installs while it evaluates, and nothing
    // it does at boot. Models, line for line:
    //   * `aether.ts`, definition phase: the public API is installed at evaluation with `ready:
    //     false`; `state` is the live state object (a Proxy in the runtime, a plain object here);
    //     `sys` is read from the static `__AE_SYSTEM__` tag; the script tier's store contract
    //     `read` / `write` / `ref` (flat keys, `sys.*` mirrored onto `Aether.sys`, updater
    //     functions accepted -- the `session.*` / `storage.*` stores need the storage plugin and
    //     are not modelled; `ref` has no document to resolve against and is always unmounted);
    //     `boot()` is the only place `ready` flips, and it does first what `init()` does first:
    //     seed the store from the page's `__AE_STATE__` tag. A write made at evaluation time is
    //     therefore lost at boot, as it is in the browser.
    //   * `hooks.ts`, import time: `Aether.router` (unconditional), `useRouter` / `useNavigate`,
    //     first-wins `Platform`, and the `useEffect` shim. The shim counts calls made before boot:
    //     that count is the runtime's "a hook reached me at evaluation" signal.
    const RUNTIME_STUB: &str = r#"
(function () {
  const win = globalThis;
  const trace = { navigations: [], effectsBeforeBoot: 0 };
  win.__ae_test_trace = trace;
  const liveState = {};
  const navigate = (to, _opts) => { trace.navigations.push(String(to)); };
  const routerInstance = {
    push: (to, opts) => navigate(to, opts),
    replace: (to, opts) => navigate(to, Object.assign({}, opts, { replace: true })),
    back: () => navigate(-1),
    forward: () => navigate(1),
  };
  const readKey = (rawKey) => {
    const key = String(rawKey);
    const value = liveState[key];
    if (value === undefined && key.startsWith('sys.')) return win.Aether.sys?.[key.slice('sys.'.length)];
    return value;
  };
  const writeKey = (rawKey, value) => {
    const key = String(rawKey);
    const next = typeof value === 'function' ? value(readKey(key)) : value;
    win.Aether.state[key] = next;
    if (key.startsWith('sys.') && win.Aether.sys) win.Aether.sys[key.slice('sys.'.length)] = next;
    return next;
  };
  let booted = false;
  win.Aether = Object.assign(win.Aether ?? {}, {
    ready: false,
    state: liveState,
    sys: { platform: 'web', viewportWidth: 1280, viewportHeight: 720, theme: 'dark', fontScale: 1 },
    navigate: navigate,
    router: routerInstance,
    read: readKey,
    write: writeKey,
    ref: (_id) => ({ get current() { return null; } }),
    boot: () => {
      if (booted) throw new Error('[Aether Engine] Aether.boot() was called twice');
      booted = true;
      Object.assign(liveState, JSON.parse(win.__ae_test_state_tag ?? '{}'));
      win.Aether.ready = true;
    },
  });
  win.Aether.helpers = win.Aether.helpers || {};
  win.Aether.router = routerInstance;
  win.useRouter = () => routerInstance;
  win.useNavigate = () => (to, opts) => win.Aether.navigate(to, opts);
  win.Platform = win.Platform || {
    OS: 'web',
    select: (obj) => obj?.web ?? obj?.aether ?? obj?.default,
  };
  win.useEffect = (fn, deps) => {
    if (!deps || !deps.length) {
      if (!win.Aether.ready) trace.effectsBeforeBoot += 1;
      try { fn(); } catch (_) {}
    }
  };
  win.useLayoutEffect = win.useEffect;
})();
"#;

    // Drives the program through its public surface after boot and
    // returns what a user would observe. Order-independence means this
    // string is identical for both orders; correctness means it equals
    // `EXPECTED`.
    const PROBE: &str = r#"
(function () {
  const A = globalThis.Aether;
  const h = A.helpers || {};
  const trace = globalThis.__ae_test_trace;
  const out = {};
  out.booted = A.ready === true;
  out.effects_before_boot = trace.effectsBeforeBoot;
  out.status_after_boot = A.state.status ?? null;
  out.describe = typeof h.describeHost === 'function' ? h.describeHost() : null;
  if (typeof h.goHome === 'function') h.goHome();
  out.navigations = trace.navigations.slice();
  A.state.count = 41;
  if (typeof h.bump === 'function') h.bump();
  out.count = A.state.count ?? null;
  return JSON.stringify(out);
})()
"#;
    const EXPECTED: &str = r#"{"booted":true,"effects_before_boot":0,"status_after_boot":"mounted","describe":"web/1280/dark","navigations":["/home"],"count":42}"#;
    const TEARDOWN_PROBE: &str = "globalThis.Aether.state.status ?? null";

    let mut failures: Vec<String> = Vec::new();

    // 1. The compiled artifact: the mount effect must have become lifecycle actions on the owning
    //    node, and no hook call may survive into the module, where it could only ever run at
    //    evaluation time.
    let pb_bytes = aether_compiler::compile_str(FIXTURE_TSX)
        .unwrap_or_else(|e| panic!("fixture failed to compile: {:?}", e));
    let screen = layout_proto::UIScreen::parse(&pb_bytes).expect("UIScreen decodes");
    let module_js = screen.script_module().to_str().unwrap_or("").to_string();
    assert!(!module_js.is_empty(), "fixture must produce a script module");

    // The screen component's lifecycle scope (STATE_SEMANTICS.md §11.1):
    // its mount scripts run at boot, its unmount scripts at teardown.
    let scope = screen.lifecycle_scopes().iter().find(|s| s.id().to_str() == Ok("screen"));
    let scripts = |actions: Vec<layout_proto::ActionView<'_>>| -> Vec<String> {
        actions
            .iter()
            .map(|a| a.script_payload().to_str().unwrap_or("").to_string())
            .filter(|payload| !payload.trim().is_empty())
            .collect()
    };
    let on_appear = scope.map(|s| scripts(s.on_mount().iter().collect())).unwrap_or_default();
    let on_disappear = scope.map(|s| scripts(s.on_unmount().iter().collect())).unwrap_or_default();
    if on_appear.is_empty() {
        failures.push(
                "the screen's lifecycle scope has no mount script: `useEffect(fn, [])` was not lowered to the component's lifecycle (plan §4.1)".to_string(),
            );
    }
    if on_disappear.is_empty() {
        failures.push(
                "the screen's lifecycle scope has no unmount script: the effect's cleanup was not lowered (plan §4.1)".to_string(),
            );
    }
    if module_js.contains("useEffect(") {
        failures.push(
                "a `useEffect(` call survived into the script module; it can only run at evaluation time, before boot (AE2107, plan §4.2)".to_string(),
            );
    }

    // 2. Both orders, each in a fresh context from the blank page. The page carries one piece of
    //    data before either bundle evaluates: the `__AE_STATE__` tag, the screen's initial state as
    //    the server serialises it, which `boot()` seeds the store from.
    let state_tag = format!(
        "globalThis.__ae_test_state_tag = {};",
        serde_json::to_string(&aether_web_ssr::extract_upb_screen_initial_state_json(&screen))
            .expect("initial state quotes as a JS string literal")
    );
    let run = |store: &std::sync::Arc<StateStore>, js: &str| -> Result<String, String> {
        BoaRuntime::execute_raw(js, store.clone(), None, "web_boot".to_string())
    };
    let mut observe = |label: &str, bundles: [(&str, &str); 2]| -> Option<(String, String)> {
        BoaRuntime::reset_context();
        let store = std::sync::Arc::new(StateStore::new());
        run(&store, BLANK_PAGE).unwrap_or_else(|e| panic!("{label}: blank page: {e}"));
        run(&store, &state_tag).unwrap_or_else(|e| panic!("{label}: state tag: {e}"));
        for (i, (which, bundle)) in bundles.iter().enumerate() {
            if let Err(e) = run(&store, bundle) {
                failures.push(format!(
                    "{label}: the {which} bundle threw while evaluating as bundle #{}: {e}",
                    i + 1
                ));
                return None;
            }
        }
        if let Err(e) = run(&store, "globalThis.Aether.boot();") {
            failures.push(format!("{label}: Aether.boot() threw: {e}"));
            return None;
        }
        for payload in &on_appear {
            if let Err(e) = run(&store, payload) {
                failures.push(format!("{label}: mount payload {payload:?} threw: {e}"));
                return None;
            }
        }
        let observed = match run(&store, PROBE) {
            Ok(v) => v,
            Err(e) => {
                failures.push(format!("{label}: probe threw: {e}"));
                return None;
            }
        };
        for payload in &on_disappear {
            if let Err(e) = run(&store, payload) {
                failures.push(format!("{label}: unmount payload {payload:?} threw: {e}"));
                return None;
            }
        }
        let after_teardown =
            run(&store, TEARDOWN_PROBE).unwrap_or_else(|e| format!("<threw: {e}>"));
        Some((observed, after_teardown))
    };

    let runtime_first =
        observe("runtime-first", [("runtime", RUNTIME_STUB), ("module", module_js.as_str())]);
    let module_first =
        observe("module-first", [("module", module_js.as_str()), ("runtime", RUNTIME_STUB)]);

    // 3. Same program, same behaviour -- and the right behaviour.
    if let (Some((a, a_teardown)), Some((b, b_teardown))) = (&runtime_first, &module_first) {
        if a != b {
            failures.push(format!(
                    "the two orders observed different programs (D1 violated):\n  runtime-first: {a}\n  module-first:  {b}"
                ));
        }
        if a_teardown != b_teardown {
            failures.push(format!(
                    "the two orders tore down differently:\n  runtime-first: {a_teardown}\n  module-first:  {b_teardown}"
                ));
        }
    }
    for (label, result) in [("runtime-first", &runtime_first), ("module-first", &module_first)] {
        if let Some((observed, after_teardown)) = result {
            if observed != EXPECTED {
                failures.push(format!(
                        "{label}: observed program differs from expected:\n  observed: {observed}\n  expected: {EXPECTED}"
                    ));
            }
            if after_teardown != "unmounted" {
                failures.push(format!(
                        "{label}: after the unmount actions, status is {after_teardown:?}, expected \"unmounted\" (the cleanup did not run)"
                    ));
            }
        }
    }

    assert!(
        failures.is_empty(),
        "web definition bundles do not commute under boot ({} finding{}):\n- {}",
        failures.len(),
        if failures.len() == 1 { "" } else { "s" },
        failures.join("\n- ")
    );
}

#[test]
fn test_pre_derived_layout_retains_reactive_bindings_and_metadata() {
    use protobuf::Serialize as _;

    let provider = Box::new(InMemoryStorageProvider {
        map: std::sync::Mutex::new(std::collections::HashMap::new()),
    });
    let layout_cache = std::sync::Arc::new(LayoutCache::new());
    layout_cache
        .initialize(provider, None, None, None)
        .expect("LayoutCache initialize should succeed");

    let mut label = ProtoUiNode::new();
    label.set_id("greeting_label");
    label.set_type(layout_proto::NodeType::Text);
    label.set_text_value("Fallback");
    let mut binding = layout_proto::StateBinding::new();
    binding.set_key("text");
    let mut expr = ProtoExpr::new();
    let mut ident = ProtoIdent::new();
    ident.set_name("state.greeting");
    expr.set_ident_expr(ident);
    binding.set_ast(expr);
    label.state_bindings_mut().push(binding);

    let mut root = ProtoUiNode::new();
    root.set_id("root_box");
    root.set_type(layout_proto::NodeType::Box);
    root.children_mut().push(label);

    let mut res = layout_proto::Resource::new();
    res.set_id("res_1");
    res.set_fetch_url("/api/welcome");

    let mut screen = ProtoUiScreen::new();
    screen.set_screen_id("welcome_screen");
    screen.set_title("PreDerived Screen");
    screen.set_script_module("welcome_mod.js");
    screen.set_root(root);
    screen.resources_mut().push(res);

    let screen_bytes = screen.serialize().expect("screen serialize");
    let hash = aether_common::lfh(&screen_bytes);
    aetherux_client_cache_ad_hoc_layout(
        "/welcome".to_string(),
        screen_bytes,
        hash,
        layout_cache.clone(),
    )
    .expect("cache ad-hoc layout");

    let state_store = std::sync::Arc::new(StateStore::new());
    state_store.set_state("greeting".to_string(), "Hello Initial".to_string());

    pre_derive_layout(
        "/welcome".to_string(),
        "/welcome".to_string(),
        Vec::new(),
        state_store.clone(),
        layout_cache.clone(),
    )
    .expect("pre_derive_layout should succeed");

    let viewport = std::sync::Arc::new(AetherHostState::new());
    let hit = load_pre_derived_layout(viewport.clone(), "/welcome".to_string())
        .expect("load_pre_derived_layout should succeed");
    assert!(hit, "expected pre-derived layout cache hit");
    assert_eq!(viewport.get_title(), "PreDerived Screen");
    assert_eq!(viewport.get_script_module(), "welcome_mod.js");
    assert!(viewport.resource_manager.get_spec("res_1").is_some());

    let initial_node = viewport.get_node_proto("greeting_label").expect("greeting_label node");
    assert_eq!(initial_node.text_value().to_str().unwrap_or_default(), "Hello Initial");

    state_store.set_state("greeting".to_string(), "Hello Reactive".to_string());
    let outcome = viewport
        .apply_data_update_outcome(HashMap::from([(
            "greeting".to_string(),
            "Hello Reactive".to_string(),
        )]))
        .expect("apply_data_update_outcome should succeed");
    assert_eq!(outcome.patches.len(), 1);
    assert_eq!(outcome.patches[0].node_id, "greeting_label");
    assert_eq!(outcome.patches[0].property, "text");
    assert_eq!(outcome.patches[0].value, "Hello Reactive");

    let tree_guard = viewport.render_tree.load();
    let tree = tree_guard.as_ref().expect("render_tree present");
    let label_handle = tree.find_by_id("greeting_label");
    assert!(
        outcome.delta.changed_handles.contains(&label_handle),
        "expected changed_handles to contain greeting_label handle"
    );
    let updated_view = tree.node(label_handle).expect("greeting_label view");
    assert_eq!(updated_view.text_value().to_str().unwrap_or_default(), "Hello Reactive");

    // Verify `apply_changed_key_fast` updates the render tree in place without UniFFI patch
    // allocation, and reports the changed handle with no listener registered.
    state_store.set_state("greeting".to_string(), "Hello Fast".to_string());
    let fast_handles =
        viewport.apply_changed_key_fast("greeting").expect("state store is attached");
    assert!(fast_handles.contains(&label_handle), "fast path must report greeting_label");
    assert!(fast_handles.windows(2).all(|w| w[0] < w[1]), "handles are sorted and unique");
    let fast_guard = viewport.render_tree.load();
    let fast_tree = fast_guard.as_ref().expect("render_tree present after fast update");
    let fast_view = fast_tree.node(label_handle).expect("greeting_label view after fast update");
    assert_eq!(fast_view.text_value().to_str().unwrap_or_default(), "Hello Fast");

    // An unchanged value re-evaluates to the same string: nothing to invalidate.
    let unchanged = viewport.apply_changed_key_fast("greeting").expect("state store is attached");
    assert!(unchanged.is_empty(), "unchanged value must report no handles: {unchanged:?}");
    assert_eq!(
        viewport.apply_changed_keys_handles(vec!["greeting".to_string()]).unwrap(),
        Vec::<i64>::new()
    );
    state_store.set_state("greeting".to_string(), "Hello Handles".to_string());
    assert!(viewport
        .apply_changed_keys_handles(vec!["greeting".to_string()])
        .unwrap()
        .contains(&label_handle));
}

#[test]
#[cfg(not(jni))] // Uses the C ABI modules, which `--cfg=jni` leaves out.
fn apply_changed_key_fast_reports_handles_and_drains_list_deltas() {
    let viewport = std::sync::Arc::new(AetherHostState::new());
    let state_store = std::sync::Arc::new(StateStore::new());
    viewport.set_state_store(state_store.clone());
    viewport.apply_patch_instruction(
        0,
        "".to_string(),
        "root_stack".to_string(),
        1,
        HashMap::new(),
        HashMap::new(),
        HashMap::new(),
    );
    viewport.apply_patch_instruction(
        0,
        "root_stack".to_string(),
        "txt_0".to_string(),
        2,
        HashMap::from([("value".to_string(), "Initial".to_string())]),
        HashMap::new(),
        HashMap::from([("value".to_string(), "title".to_string())]),
    );
    let called = std::sync::Arc::new(std::sync::Mutex::new(None));
    viewport.register_listener(Box::new(MockListener { called: called.clone() }));

    // A list append on a key no repeater watches leaves a pending delta
    // behind; the next reconcile must drain it (as the slow path does) so
    // it cannot be misapplied to a repeater mounted later.
    state_store.append_evaluated_state(
        "unwatched_list".to_string(),
        ast_evaluator::EvaluatedValue::Array(vec![ast_evaluator::EvaluatedValue::Null]),
    );
    state_store.set_state("title".to_string(), "Fast Title".to_string());
    let handles = viewport.apply_changed_key_fast("title").expect("state store is attached");
    let txt_handle = viewport.render_tree.load().as_ref().unwrap().find_by_id("txt_0");
    assert!(handles.contains(&txt_handle), "fast path must report txt_0: {handles:?}");

    assert!(
        state_store.take_all_list_deltas().is_empty(),
        "fast path must drain pending list deltas"
    );
    let received = called.lock().unwrap().clone().expect("listener must be notified");
    assert_eq!(received.len(), 1);
    assert_eq!(received[0].node_id, "txt_0");
    assert_eq!(received[0].property, "value");
    assert_eq!(received[0].value, "Fast Title");
    let text_node = viewport.get_node_proto("txt_0").unwrap();
    assert_eq!(text_node.text_value().to_str().unwrap(), "Fast Title");

    // The C ABI entry point reports the same handles; a buffer too small
    // for them leaves the full list in the per-thread stash.
    let vp_ptr = std::sync::Arc::as_ptr(&viewport) as i64;
    let key = "title";
    state_store.set_state(key.to_string(), "C Title".to_string());
    let total = unsafe {
        crate::c_node_tree::c_upb_viewport_apply_changed_key(
            vp_ptr,
            key.as_ptr(),
            key.len(),
            std::ptr::null_mut(),
            0,
        )
    };
    assert!(total >= 1, "C ABI must report the changed handles, got {total}");
    let mut buf = vec![0_i64; total as usize];
    let copied = unsafe {
        crate::c_node_tree::c_upb_viewport_take_changed_handles(buf.as_mut_ptr(), buf.len())
    };
    assert_eq!(copied, total as usize);
    assert!(buf.contains(&txt_handle));
    assert_eq!(
        unsafe {
            crate::c_node_tree::c_upb_viewport_take_changed_handles(buf.as_mut_ptr(), buf.len())
        },
        0,
        "the stash is cleared once taken"
    );
    assert_eq!(
        unsafe {
            crate::c_node_tree::c_upb_viewport_apply_changed_key(
                0,
                key.as_ptr(),
                key.len(),
                buf.as_mut_ptr(),
                buf.len(),
            )
        },
        -1,
        "a null viewport is reported as not handled"
    );
}

#[test]
fn has_state_derivation_tracks_top_level_state_access() {
    let state_store = std::sync::Arc::new(StateStore::new());
    let layout_cache = std::sync::Arc::new(LayoutCache::new());
    let engine = AotEngine::new(state_store.clone(), Some(layout_cache));
    let viewport = std::sync::Arc::new(AetherHostState::new());
    viewport.set_state_store(state_store.clone());

    assert!(!viewport.has_state_derivation.load(std::sync::atomic::Ordering::Relaxed));

    // A helper-only script module starts conservatively true, then clears
    // `has_state_derivation` after its initial top-level run touches no state and emits
    // no plugin calls.
    viewport.set_script_module("function fmt(x) { return String(x); }".to_string());
    assert!(viewport.has_state_derivation.load(std::sync::atomic::Ordering::Relaxed));
    engine.run_state_derivation(viewport.clone());
    assert!(
        !viewport.has_state_derivation.load(std::sync::atomic::Ordering::Relaxed),
        "helper-only script module should clear has_state_derivation after initial evaluation"
    );

    // A script module that reads/writes state at top level keeps `has_state_derivation ==
    // true`.
    state_store.set_state("count".to_string(), "3".to_string());
    viewport.set_script_module(
        "var c = Aether.read('count'); Aether.write('doubled', String(Number(c) * 2));".to_string(),
    );
    assert!(viewport.has_state_derivation.load(std::sync::atomic::Ordering::Relaxed));
    engine.run_state_derivation(viewport.clone());
    assert!(
        viewport.has_state_derivation.load(std::sync::atomic::Ordering::Relaxed),
        "state-reading/writing script module must keep has_state_derivation true"
    );
    assert_eq!(state_store.get_state("doubled".to_string()).as_deref(), Some("6"));
}

#[test]
fn dynamic_lang_and_dir_bindings_set_typed_fields_and_semantics_extras_flag() {
    use protobuf::Serialize as _;

    fn make_ident_binding(attr: &str, state_key: &str) -> layout_rust_proto::StateBinding {
        let mut b = layout_rust_proto::StateBinding::new();
        b.set_key(attr);
        let mut expr = expr_rust_proto::Expr::new();
        let mut ident = expr_rust_proto::expr::Ident::new();
        ident.set_name(format!("state.{state_key}"));
        expr.set_ident_expr(ident);
        b.set_ast(expr);
        b
    }

    let mut child = layout_rust_proto::UINode::new();
    child.set_id("child_txt");
    child.set_type(layout_rust_proto::NodeType::Text);
    child.set_text_value("123 مرحبا Hello");

    let mut box_node = layout_rust_proto::UINode::new();
    box_node.set_id("dyn_box");
    box_node.set_type(layout_rust_proto::NodeType::Box);
    box_node.state_bindings_mut().push(make_ident_binding("lang", "cur_lang"));
    box_node.state_bindings_mut().push(make_ident_binding("dir", "cur_dir"));
    box_node.children_mut().push(child);

    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Stack);
    root.children_mut().push(box_node);

    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("m2_4_dyn_lang_dir");
    screen.set_root(root);
    let screen_bytes = screen.serialize().expect("serialize screen");

    // Even before state keys are set (when lang and dir are empty/Unspecified),
    // UpbNodeTree::parse sets RENDER_FLAG_HAS_SEMANTICS_EXTRAS on a node with lang/dir
    // bindings.
    let raw_tree = crate::upb_node_tree::UpbNodeTree::parse(&screen_bytes).expect("parse raw tree");
    let raw_handle = raw_tree.find_by_id("dyn_box");
    assert_ne!(
        raw_tree.render_flags(raw_handle) & crate::upb_node_tree::RENDER_FLAG_HAS_SEMANTICS_EXTRAS,
        0,
        "dynamic lang/dir binding must set RENDER_FLAG_HAS_SEMANTICS_EXTRAS"
    );

    let store = std::sync::Arc::new(StateStore::new());
    store.set_state("cur_lang".to_string(), "ar-EG".to_string());
    store.set_state("cur_dir".to_string(), "rtl".to_string());

    let viewport = std::sync::Arc::new(AetherHostState::new());
    apply_serialized_layout(screen_bytes, viewport.clone(), store.clone())
        .expect("apply_serialized_layout");

    let mounted = viewport.get_node_proto("dyn_box").expect("dyn_box");
    assert_eq!(mounted.language_tag().to_str().unwrap_or_default(), "ar-EG");
    assert_eq!(mounted.layout_style().layout_direction(), layout_rust_proto::LayoutDirection::Rtl);
    assert!(mounted.component_props().get("dir").is_none());

    // Update to LTR + English.
    viewport
        .apply_data_update_outcome(HashMap::from([
            ("cur_lang".to_string(), "en-US".to_string()),
            ("cur_dir".to_string(), "ltr".to_string()),
        ]))
        .expect("update to en-US / ltr");
    let after_ltr = viewport.get_node_proto("dyn_box").expect("dyn_box after ltr");
    assert_eq!(after_ltr.language_tag().to_str().unwrap_or_default(), "en-US");
    assert_eq!(
        after_ltr.layout_style().layout_direction(),
        layout_rust_proto::LayoutDirection::Ltr
    );

    // Update dir to "auto": should resolve from child_txt ("123 مرحبا Hello") -> Rtl
    // and preserve component_props["dir"] == "auto".
    viewport
        .apply_data_update_outcome(HashMap::from([("cur_dir".to_string(), "auto".to_string())]))
        .expect("update dir to auto");
    let after_auto = viewport.get_node_proto("dyn_box").expect("dyn_box after auto");
    assert_eq!(
        after_auto.layout_style().layout_direction(),
        layout_rust_proto::LayoutDirection::Rtl
    );
    assert_eq!(
        after_auto.component_props().get("dir").and_then(|v| v.string_value().to_str().ok()),
        Some("auto")
    );
}

#[test]
fn layout_direction_auto_resolves_first_strong_and_skips_explicit_dir_children() {
    use protobuf::Serialize as _;

    // 1. Auto container with explicit-RTL first child ("مرحبا") and second child ("Hello"): HTML5
    //    dir="auto" skips the explicit-dir child and resolves from "Hello" -> Ltr.
    let mut explicit_rtl_child = layout_rust_proto::UINode::new();
    explicit_rtl_child.set_id("explicit_rtl_child");
    explicit_rtl_child.set_type(layout_rust_proto::NodeType::Text);
    explicit_rtl_child.set_text_value("مرحبا");
    explicit_rtl_child
        .layout_style_mut()
        .set_layout_direction(layout_rust_proto::LayoutDirection::Rtl);

    let mut ltr_child = layout_rust_proto::UINode::new();
    ltr_child.set_id("ltr_child");
    ltr_child.set_type(layout_rust_proto::NodeType::Text);
    ltr_child.set_text_value("  123 Hello");

    let mut auto_skip_box = layout_rust_proto::UINode::new();
    auto_skip_box.set_id("auto_skip_box");
    auto_skip_box.set_type(layout_rust_proto::NodeType::Box);
    auto_skip_box.layout_style_mut().set_layout_direction(layout_rust_proto::LayoutDirection::Auto);
    auto_skip_box.children_mut().push(explicit_rtl_child);
    auto_skip_box.children_mut().push(ltr_child);

    // 2. Auto container whose child text is driven by state.msg: Initially "Hello" -> Ltr; when
    //    state.msg changes to "שלום" -> re-resolves to Rtl.
    let mut reactive_txt = layout_rust_proto::UINode::new();
    reactive_txt.set_id("reactive_txt");
    reactive_txt.set_type(layout_rust_proto::NodeType::Text);
    let mut text_binding = layout_rust_proto::StateBinding::new();
    text_binding.set_key("text");
    let mut expr = expr_rust_proto::Expr::new();
    let mut ident = expr_rust_proto::expr::Ident::new();
    ident.set_name("state.msg");
    expr.set_ident_expr(ident);
    text_binding.set_ast(expr);
    reactive_txt.state_bindings_mut().push(text_binding);

    let mut auto_reactive_box = layout_rust_proto::UINode::new();
    auto_reactive_box.set_id("auto_reactive_box");
    auto_reactive_box.set_type(layout_rust_proto::NodeType::Box);
    auto_reactive_box
        .layout_style_mut()
        .set_layout_direction(layout_rust_proto::LayoutDirection::Auto);
    auto_reactive_box.children_mut().push(reactive_txt);

    let mut root = layout_rust_proto::UINode::new();
    root.set_id("root");
    root.set_type(layout_rust_proto::NodeType::Stack);
    root.children_mut().push(auto_skip_box);
    root.children_mut().push(auto_reactive_box);

    let mut screen = layout_rust_proto::UIScreen::new();
    screen.set_screen_id("m2_4_auto_dir");
    screen.set_root(root);
    let screen_bytes = screen.serialize().expect("serialize screen");

    let store = std::sync::Arc::new(StateStore::new());
    store.set_state("msg".to_string(), "Hello".to_string());

    let linked = crate::test_link::lock();
    let viewport = std::sync::Arc::new(AetherHostState::new());
    apply_serialized_layout(linked.bytes(&screen_bytes), viewport.clone(), store.clone())
        .expect("apply_serialized_layout");

    let skip_node = viewport.get_node_proto("auto_skip_box").expect("auto_skip_box");
    assert_eq!(
        skip_node.layout_style().layout_direction(),
        layout_rust_proto::LayoutDirection::Ltr,
        "explicit dir=rtl child must be skipped when resolving parent dir=auto"
    );
    assert_eq!(
        skip_node.component_props().get("dir").and_then(|v| v.string_value().to_str().ok()),
        Some("auto")
    );

    let reactive_box = viewport.get_node_proto("auto_reactive_box").expect("auto_reactive_box");
    assert_eq!(
        reactive_box.layout_style().layout_direction(),
        layout_rust_proto::LayoutDirection::Ltr
    );

    // Now update state.msg to Hebrew ("! 42 שלום") -> parent auto_reactive_box must flip to
    // Rtl.
    viewport
        .apply_data_update_outcome(HashMap::from([("msg".to_string(), "! 42 שלום".to_string())]))
        .expect("update msg to Hebrew");

    let reactive_box_after =
        viewport.get_node_proto("auto_reactive_box").expect("auto_reactive_box after");
    assert_eq!(
        reactive_box_after.layout_style().layout_direction(),
        layout_rust_proto::LayoutDirection::Rtl
    );
    assert_eq!(
        reactive_box_after
            .component_props()
            .get("dir")
            .and_then(|v| v.string_value().to_str().ok()),
        Some("auto")
    );
}
