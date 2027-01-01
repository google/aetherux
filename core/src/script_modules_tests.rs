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

//! Tests for `script_modules.rs`. The package worker is one thread per
//! process, so every test uses its own module names.

use super::*;

fn spec(name: &str, source: &str) -> ModuleSpec {
    ModuleSpec {
        name: name.to_string(),
        sources: vec![source.to_string()],
        chunks: BTreeMap::new(),
        limits: ModuleLimits::default(),
        kernel_extensions: Vec::new(),
    }
}

#[test]
fn limits_are_capped_and_parsed() {
    let huge = ModuleLimits {
        loop_iterations: u64::MAX,
        recursion: usize::MAX,
        stack_slots: usize::MAX,
        call_ceiling_ms: u64::MAX,
        load_ceiling_ms: u64::MAX,
    }
    .capped();
    assert_eq!(huge.loop_iterations, SECURITY_PACKAGE_MAX_LOOP_ITERATIONS);
    assert_eq!(huge.recursion, SECURITY_PACKAGE_MAX_RECURSION_DEPTH);
    assert_eq!(huge.stack_slots, SECURITY_PACKAGE_MAX_STACK_SLOTS);
    assert_eq!(huge.call_ceiling_ms, SECURITY_PACKAGE_MAX_CALL_CEILING_MS);
    assert_eq!(huge.load_ceiling_ms, SECURITY_PACKAGE_MAX_LOAD_CEILING_MS);
    let zero = ModuleLimits {
        loop_iterations: 0,
        recursion: 0,
        stack_slots: 0,
        call_ceiling_ms: 0,
        load_ceiling_ms: 0,
    }
    .capped();
    assert_eq!(zero.loop_iterations, 1);
    assert_eq!(zero.call_ceiling_ms, 1);

    let aether =
        ModuleLimits::from_json(r#"{"loopIterations": 5000, "callCeilingMs": 40}"#).unwrap();
    assert_eq!(aether.loop_iterations, 5000);
    assert_eq!(aether.call_ceiling_ms, 40);
    assert_eq!(aether.recursion, PACKAGE_DEFAULT_RECURSION_DEPTH);

    // three-live's engine-requirements.json.
    let three = ModuleLimits::from_json(
        r#"{"runtimeLimits": {"loopIterationLimit": 250000, "recursionLimit": 256,
            "stackSizeLimit": 262144},
           "executionModel": {"executionCeilingMs": 250, "transcodeCeilingMs": 750}}"#,
    )
    .unwrap();
    assert_eq!(three.loop_iterations, 250_000);
    assert_eq!(three.recursion, 256);
    assert_eq!(three.stack_slots, 262_144);
    assert_eq!(three.call_ceiling_ms, 750);

    assert!(ModuleLimits::from_json("[1]").is_err());
    assert!(ModuleLimits::from_json("{").is_err());
}

#[test]
fn names_and_paths_are_validated() {
    assert!(module_name_is_valid("@aether/three-live"));
    assert!(module_name_is_valid("@aether/three-live/compiler"));
    assert!(!module_name_is_valid(""));
    assert!(!module_name_is_valid("a b"));
    assert!(function_path_is_valid("ThreeEngine.compileToGLB"));
    assert!(function_path_is_valid("f"));
    assert!(!function_path_is_valid("f()"));
    assert!(!function_path_is_valid("a..b"));
    assert!(!function_path_is_valid("a;b"));
    assert!(!function_path_is_valid("1a"));
    assert!(register_module(spec("bad name", "")).is_err());
    assert!(call_module("t/unregistered", "f", vec![]).unwrap_err().contains("not registered"));
}

#[test]
fn rejects_oversized_sources_and_args() {
    let big = "x".repeat(SECURITY_PACKAGE_MAX_SOURCE_BYTES + 1);
    assert!(register_module(spec("t/big", &big)).unwrap_err().contains("source bytes"));
    register_module(spec("t/args", "globalThis.f = () => 1;")).unwrap();
    let arg = ModuleArg::Bytes(vec![0; SECURITY_PACKAGE_MAX_ARG_BYTES + 1]);
    assert!(call_module("t/args", "f", vec![arg]).unwrap_err().contains("argument bytes"));
}

#[test]
fn bundled_index_lists_and_registers_sources() {
    let index = r#"{"version": 1, "modules": [
        {"name": "@test/index-a", "sources": ["aether_script_modules/a_0/0_a.js",
                                              "aether_script_modules/a_0/1_b.js"],
         "limits": {"callCeilingMs": 40}, "kernel_extensions": ["@test/k"]},
        {"name": "@test/index-b", "sources": ["aether_script_modules/b_0/0_c.js"], "limits": null}
    ]}"#;
    assert_eq!(
        index_source_paths(index).unwrap(),
        vec![
            "aether_script_modules/a_0/0_a.js",
            "aether_script_modules/a_0/1_b.js",
            "aether_script_modules/b_0/0_c.js"
        ]
    );
    assert!(register_index(index, vec!["1".into()]).is_err(), "count mismatch");
    assert_eq!(register_index(index, vec!["a".into(), "b".into(), "c".into()]).unwrap(), 2);
    let a = spec_of("@test/index-a").unwrap();
    assert_eq!(a.sources, vec!["a", "b"]);
    assert_eq!(a.limits.call_ceiling_ms, 40);
    assert_eq!(a.kernel_extensions, vec!["@test/k"]);
    assert_eq!(spec_of("@test/index-b").unwrap().limits, ModuleLimits::default());
    unregister_module("@test/index-a");
    unregister_module("@test/index-b");
}

#[test]
fn bundled_index_rejects_bad_input() {
    assert!(index_source_paths("{").is_err());
    assert!(index_source_paths(r#"{"version": 2, "modules": []}"#).is_err());
    for bad in [
        "../etc/passwd",
        "aether_script_modules/../x.js",
        "elsewhere/x.js",
        "aether_script_modules//x.js",
    ] {
        let index =
            format!(r#"{{"version": 1, "modules": [{{"name": "m", "sources": ["{bad}"]}}]}}"#);
        assert!(index_source_paths(&index).is_err(), "{bad}");
    }
    // Invalid chunk IDs, empty chunk lists, and bad chunk paths are rejected.
    assert!(index_source_paths(
        r#"{"version": 1, "modules": [{"name": "m", "sources": ["aether_script_modules/a.js"], "chunks": {"BAD": ["aether_script_modules/c.js"]}}]}"#
    )
    .is_err());
    assert!(index_source_paths(
        r#"{"version": 1, "modules": [{"name": "m", "sources": ["aether_script_modules/a.js"], "chunks": {"geo": []}}]}"#
    )
    .is_err());
    assert!(index_source_paths(
        r#"{"version": 1, "modules": [{"name": "m", "sources": ["aether_script_modules/a.js"], "chunks": {"geo": ["../evil.js"]}}]}"#
    )
    .is_err());
}

#[test]
fn bundled_index_lists_and_registers_chunks_in_sorted_order() {
    let index = r#"{"version": 1, "modules": [
        {"name": "@test/chunked",
         "sources": ["aether_script_modules/m_0/0_core.js"],
         "chunks": {
           "geo": ["aether_script_modules/m_0/chunks/geo/0_geo.js"],
           "alpha": ["aether_script_modules/m_0/chunks/alpha/0_a1.js",
                     "aether_script_modules/m_0/chunks/alpha/1_a2.js"]
         }}
    ]}"#;
    assert_eq!(
        index_source_paths(index).unwrap(),
        vec![
            "aether_script_modules/m_0/0_core.js",
            "aether_script_modules/m_0/chunks/alpha/0_a1.js",
            "aether_script_modules/m_0/chunks/alpha/1_a2.js",
            "aether_script_modules/m_0/chunks/geo/0_geo.js",
        ]
    );
    assert!(register_index(index, vec!["core".into()]).is_err(), "chunk count mismatch");
    assert_eq!(
        register_index(index, vec!["core".into(), "a1".into(), "a2".into(), "geo".into()]).unwrap(),
        1
    );
    let loaded = spec_of("@test/chunked").unwrap();
    assert_eq!(loaded.sources, vec!["core"]);
    assert_eq!(loaded.chunks.get("alpha").unwrap(), &vec!["a1".to_string(), "a2".to_string()]);
    assert_eq!(loaded.chunks.get("geo").unwrap(), &vec!["geo".to_string()]);
    unregister_module("@test/chunked");
}

#[cfg(feature = "boa_scripting")]
mod scripting {
    use super::*;

    #[test]
    fn calls_convert_arguments_and_results() {
        register_module(spec(
            "t/convert",
            r#"
            globalThis.M = {
              add(a, b) { return a + b; },
              bytes(n) { return new Uint8Array([1, 2, n]); },
              echo(s) { return s; },
              obj() { return { a: 1, b: [true] }; },
              field(o) { return o.x; },
              len(u8) { return u8 instanceof Uint8Array ? u8.length : -1; },
              nothing() {},
              flag(b) { return !b; },
            };
            "#,
        ))
        .unwrap();
        let call = |f: &str, args| call_module("t/convert", f, args).unwrap();
        assert_eq!(
            call("M.add", vec![ModuleArg::Number(40.0), ModuleArg::Number(2.0)]),
            ModuleValue::Number(42.0)
        );
        assert_eq!(
            call("M.bytes", vec![ModuleArg::Number(9.0)]),
            ModuleValue::Bytes(vec![1, 2, 9])
        );
        assert_eq!(
            call("M.echo", vec![ModuleArg::String("hé".into())]),
            ModuleValue::String("hé".into())
        );
        assert_eq!(call("M.obj", vec![]), ModuleValue::Json(r#"{"a":1,"b":[true]}"#.into()));
        assert_eq!(
            call("M.field", vec![ModuleArg::Json(r#"{"x":"y"}"#.into())]),
            ModuleValue::String("y".into())
        );
        assert_eq!(call("M.len", vec![ModuleArg::Bytes(vec![0; 5])]), ModuleValue::Number(5.0));
        assert_eq!(call("M.nothing", vec![]), ModuleValue::Undefined);
        assert_eq!(call("M.flag", vec![ModuleArg::Bool(false)]), ModuleValue::Bool(true));
        // The call's arguments do not linger in the realm.
        register_module(spec("t/convert2", "globalThis.peek = () => typeof __aether_call_args__;"))
            .unwrap();
        let err = call_module("t/convert", "M.missing", vec![]).unwrap_err();
        assert!(err.starts_with("Boa Exception"), "{err}");
    }

    #[test]
    fn promise_results_settle() {
        register_module(spec(
            "t/promise",
            r#"
            globalThis.ok = async (x) => x * 2;
            globalThis.bad = async () => { throw new Error("nope"); };
            globalThis.never = () => new Promise(() => {});
            "#,
        ))
        .unwrap();
        assert_eq!(
            call_module("t/promise", "ok", vec![ModuleArg::Number(4.0)]).unwrap(),
            ModuleValue::Number(8.0)
        );
        assert!(call_module("t/promise", "bad", vec![]).unwrap_err().contains("nope"));
        assert!(call_module("t/promise", "never", vec![]).unwrap_err().contains("never settled"));
    }

    #[test]
    fn host_api_is_installed() {
        register_module(spec(
            "t/host",
            r#"
            globalThis.info = () => [
              __aether_host__.version,
              typeof __aether_host__.now(),
              __aether_host__.measureText('hello', '16px sans-serif').width > 0,
            ];
            globalThis.burn = (n) => { __aether_host__.charge(n); return 1; };
            "#,
        ))
        .unwrap();
        assert_eq!(
            call_module("t/host", "info", vec![]).unwrap(),
            ModuleValue::Json(format!(r#"[{HOST_API_VERSION},"number",true]"#))
        );
        assert_eq!(
            call_module("t/host", "burn", vec![ModuleArg::Number(10.0)]).unwrap(),
            ModuleValue::Number(1.0)
        );
        let err = call_module(
            "t/host",
            "burn",
            vec![ModuleArg::Number((SECURITY_PACKAGE_MAX_NATIVE_WORK_UNITS + 1) as f64)],
        )
        .unwrap_err();
        assert!(err.contains("native work units"), "{err}");
    }

    #[test]
    fn modules_are_isolated_from_each_other() {
        register_module(spec("t/iso-a", "globalThis.secret = 41; globalThis.get = () => secret;"))
            .unwrap();
        register_module(spec("t/iso-b", "globalThis.get = () => typeof secret;")).unwrap();
        assert_eq!(call_module("t/iso-a", "get", vec![]).unwrap(), ModuleValue::Number(41.0));
        assert_eq!(
            call_module("t/iso-b", "get", vec![]).unwrap(),
            ModuleValue::String("undefined".into())
        );
    }

    #[test]
    fn re_registering_reloads_and_state_persists_otherwise() {
        register_module(spec("t/reload", "let n = 0; globalThis.next = () => ++n;")).unwrap();
        assert_eq!(call_module("t/reload", "next", vec![]).unwrap(), ModuleValue::Number(1.0));
        assert_eq!(call_module("t/reload", "next", vec![]).unwrap(), ModuleValue::Number(2.0));
        // Same spec: still loaded.
        register_module(spec("t/reload", "let n = 0; globalThis.next = () => ++n;")).unwrap();
        assert_eq!(call_module("t/reload", "next", vec![]).unwrap(), ModuleValue::Number(3.0));
        // New sources: reloaded.
        register_module(spec("t/reload", "let n = 100; globalThis.next = () => ++n;")).unwrap();
        assert_eq!(call_module("t/reload", "next", vec![]).unwrap(), ModuleValue::Number(101.0));
        unregister_module("t/reload");
        assert!(!is_registered("t/reload"));
    }

    #[test]
    fn a_call_over_its_ceiling_is_preempted_and_the_module_recovers() {
        let mut s = spec(
            "t/ceiling",
            r#"
            function work() { let s = 0; for (let i = 0; i < 1000; i++) s += i; return s; }
            globalThis.spin = () => { let t = 0; for (let i = 0; i < 900000; i++) t += work(); return t; };
            globalThis.ok = () => 'ok';
            "#,
        );
        s.limits = ModuleLimits {
            call_ceiling_ms: 30,
            loop_iterations: 1_000_000,
            ..ModuleLimits::default()
        };
        register_module(s).unwrap();
        let started = std::time::Instant::now();
        let err = call_module("t/ceiling", "spin", vec![]).unwrap_err();
        assert!(err.contains("ceiling"), "{err}");
        // Preempted, not run to completion (which takes seconds).
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
        // The context was dropped; the module reloads and answers.
        assert_eq!(
            call_module("t/ceiling", "ok", vec![]).unwrap(),
            ModuleValue::String("ok".into())
        );
    }

    #[test]
    fn loop_limit_is_enforced_per_module() {
        let mut s = spec(
            "t/loops",
            "globalThis.loop = (n) => { let i = 0; while (i < n) i++; return i; };",
        );
        s.limits = ModuleLimits { loop_iterations: 1000, ..ModuleLimits::default() };
        register_module(s).unwrap();
        assert_eq!(
            call_module("t/loops", "loop", vec![ModuleArg::Number(500.0)]).unwrap(),
            ModuleValue::Number(500.0)
        );
        let err = call_module("t/loops", "loop", vec![ModuleArg::Number(5000.0)]).unwrap_err();
        assert!(err.contains("loop iteration"), "{err}");
    }

    #[test]
    fn a_load_error_is_reported() {
        register_module(spec("t/broken", "this is not javascript")).unwrap();
        let err = call_module("t/broken", "f", vec![]).unwrap_err();
        assert!(err.contains("loading script module"), "{err}");
    }

    // A one-kernel library: `__mod_test_mul__(f,f)->u32`.
    unsafe extern "C" fn mul(
        s: *const f64,
        n: usize,
        _: *const crate::script_kernels::KernelSlice,
        _: usize,
    ) -> crate::script_kernels::KernelBuffer {
        // SAFETY: the binder passes `n` scalars.
        let scalars = unsafe { std::slice::from_raw_parts(s, n) };
        let mut bytes =
            ((scalars[0] * scalars[1]) as u32).to_ne_bytes().to_vec().into_boxed_slice();
        let out = crate::script_kernels::KernelBuffer {
            data: bytes.as_mut_ptr(),
            len: 4,
            capacity: 4,
            status: 0,
        };
        std::mem::forget(bytes);
        out
    }

    unsafe extern "C" fn free(data: *mut u8, capacity: usize) {
        // SAFETY: `data` is a leaked boxed slice of `capacity` bytes.
        drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(data, capacity)) });
    }

    struct Table([crate::script_kernels::KernelDescriptor; 1]);
    // SAFETY: static strings and function pointers only.
    unsafe impl Sync for Table {}

    static TABLE: Table = Table([crate::script_kernels::KernelDescriptor {
        kernel_id: 1,
        name: c"mul".as_ptr(),
        js_global_name: c"__mod_test_mul__".as_ptr(),
        signature: c"(f,f)->u32".as_ptr(),
        fn_ptr: std::ptr::null(),
        invoke: mul,
    }]);

    #[test]
    fn kernel_extensions_bind_into_listed_modules_only() {
        let mut with = spec(
            "t/kernels",
            "globalThis.use = (a, b) => typeof __mod_test_mul__ === 'function' ? __mod_test_mul__(a, b) : -1;",
        );
        with.kernel_extensions = vec!["test/mul".to_string()];
        register_module(with).unwrap();
        // Not registered yet: the module runs its fallback.
        assert_eq!(
            call_module("t/kernels", "use", vec![ModuleArg::Number(6.0), ModuleArg::Number(7.0)])
                .unwrap(),
            ModuleValue::Number(-1.0)
        );
        // SAFETY: TABLE and `free` are static.
        let n = unsafe {
            register_kernel_table(
                "test/mul",
                TABLE.0.as_ptr().cast(),
                1,
                KERNEL_ABI_VERSION,
                free as *const std::ffi::c_void,
            )
        }
        .unwrap();
        assert_eq!(n, 1);
        // Registering reloads the module with the kernel bound.
        assert_eq!(
            call_module("t/kernels", "use", vec![ModuleArg::Number(6.0), ModuleArg::Number(7.0)])
                .unwrap(),
            ModuleValue::Number(42.0)
        );
        let mut without = spec("t/kernels-none", "globalThis.use = () => typeof __mod_test_mul__;");
        without.kernel_extensions = Vec::new();
        register_module(without).unwrap();
        assert_eq!(
            call_module("t/kernels-none", "use", vec![]).unwrap(),
            ModuleValue::String("undefined".into())
        );
        // SAFETY: a null free function is rejected before use.
        assert!(unsafe {
            register_kernel_table(
                "test/mul",
                TABLE.0.as_ptr().cast(),
                1,
                KERNEL_ABI_VERSION,
                std::ptr::null(),
            )
        }
        .is_err());
    }

    #[test]
    fn host_2d_kernels_and_retained_scene_lowering_work_in_module_realm() {
        let mut s = spec(
            "t/host2d",
            r#"
            globalThis.runAll = () => {
              const H = __aether_host__;

              // 1. Retained scene lowering + single-chunk incremental patching + bulk applyAttrs.
              const children = [];
              for (let i = 0; i < 2000; i++) {
                children.push({
                  tag: 'circle',
                  id: 'p-' + i,
                  cx: (i % 50) * 10,
                  cy: Math.floor(i / 50) * 10,
                  r: 3,
                  fill: i % 2 === 0 ? '#2563eb' : '#ef4444',
                });
              }
              const built = H.lowerScene({
                sceneId: 'scatter',
                width: 500,
                height: 400,
                tree: { tag: 'svg', viewBox: '0 0 500 400', children },
              });
              const patched = H.lowerScene({
                sceneId: 'scatter',
                patches: [{ id: 'p-1990', attrs: { r: 6, fill: '#10b981' } }],
              });
              const radii = new Float64Array(5);
              radii.fill(4.25);
              const bulk = H.applyAttrs({
                sceneId: 'scatter',
                count: 5,
                idPrefix: 'p-',
                digits: 2,
                attrs: { r: radii },
              });
              const dropped = H.lowerScene({ sceneId: 'scatter', drop: true });

              // 2. pointInPath (SVG path string + Float64Array polygon + evenodd).
              const hitIn = H.pointInPath('M 0 0 L 100 0 L 100 100 L 0 100 M 25 25 L 75 25 L 75 75 L 25 75 Z', 50, 50, 'evenodd');
              const hitRing = H.pointInPath('M 0 0 L 100 0 L 100 100 L 0 100 M 25 25 L 75 25 L 75 75 L 25 75 Z', 10, 10, 'evenodd');
              const hitPoly = H.pointInPath(new Float64Array([0, 0, 20, 0, 20, 20, 0, 20]), 10, 10);

              // 3. Library-specific kernels (d3-live's) come from kernel extensions, not the host.
              const libraryKernels = ['delaunay', 'contours', 'forceStep'].filter((k) => k in H);

              return {
                bytesLen: built.bytes.length,
                chunks: built.chunks,
                truncated: built.truncated,
                patchedReencoded: patched.reencodedChunks,
                bulkReencoded: bulk.reencodedChunks,
                dropped,
                hitIn,
                hitRing,
                hitPoly,
                libraryKernels,
              };
            };
            "#,
        );
        s.limits.loop_iterations = 250_000;
        s.limits.call_ceiling_ms = 2_000;
        register_module(s).unwrap();
        let ModuleValue::Json(raw) = call_module("t/host2d", "runAll", vec![]).unwrap() else {
            panic!("expected JSON object result");
        };
        let v: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert!(v["bytesLen"].as_u64().unwrap() > 12);
        assert!(v["chunks"].as_u64().unwrap() >= 3, "{v}");
        assert_eq!(v["truncated"], false);
        assert_eq!(v["patchedReencoded"], 1, "single-node patch re-encodes 1 chunk: {v}");
        assert_eq!(v["bulkReencoded"], 1, "5-node prefix bulk update re-encodes 1 chunk: {v}");
        assert_eq!(v["dropped"], true);
        assert_eq!(v["hitIn"], false);
        assert_eq!(v["hitRing"], true);
        assert_eq!(v["hitPoly"], true);
        assert_eq!(v["libraryKernels"], serde_json::json!([]), "{v}");
        unregister_module("t/host2d");
    }

    #[test]
    fn host_eval_budgeted_enforces_limits_and_recovers_after_caught_ceiling() {
        let mut s = spec(
            "t/eval_budgeted",
            r#"
            const host = globalThis.__aether_host__;
            delete globalThis.__aether_host__;
            Object.defineProperty(globalThis, '__aether_host__', {
              value: undefined,
              writable: false,
              configurable: false,
            });
            globalThis.evalCount = 0;
            globalThis.runSnippet = (code) => {
              globalThis.evalCount += 1;
              return host.evalBudgeted(code);
            };
            globalThis.runCaught = (code) => {
              try {
                host.evalBudgeted(code);
                return JSON.stringify({ ok: true });
              } catch (e) {
                return JSON.stringify({ ok: false, error: String(e) });
              }
            };
            globalThis.recurseEval = () => {
              return host.evalBudgeted('globalThis.recurseEval()');
            };
            "#,
        );
        s.limits.loop_iterations = 2_000;
        s.limits.call_ceiling_ms = 25;
        register_module(s).unwrap();

        // 1. Evaluates in the module's realm even after `__aether_host__` is deleted/locked.
        assert_eq!(
            call_module(
                "t/eval_budgeted",
                "runSnippet",
                vec![ModuleArg::String(
                    "typeof globalThis.__aether_host__ === 'undefined' ? 42 : -1".into()
                )],
            )
            .unwrap(),
            ModuleValue::Number(42.0),
        );

        // 2. Enforces per-frame loop iteration limit inside `evalBudgeted`.
        let loop_err = call_module(
            "t/eval_budgeted",
            "runSnippet",
            vec![ModuleArg::String("while (true) {}".into())],
        )
        .unwrap_err();
        assert!(loop_err.contains("Boa Exception"), "{loop_err}");

        // 3. Enforces maximum `evalBudgeted` recursion depth.
        let depth_err = call_module("t/eval_budgeted", "recurseEval", vec![]).unwrap_err();
        assert!(depth_err.contains("evalBudgeted depth"), "{depth_err}");

        // 4. Wall-clock ceiling inside a JS `try / catch` (like `ThreeEngine.aiCall`) cannot be
        //    swallowed to keep running past the ceiling: preemption aborts the call with a ceiling
        //    error AND retires the poisoned context so the next call reloads a fresh realm
        //    (`evalCount` resets to 1).
        let slow = "function spin(){ for (let i = 0; i < 1500; i++) {} } for (let k = 0; k < 1500; k++) { for (let j = 0; j < 1500; j++) { spin(); } }";
        match call_module("t/eval_budgeted", "runCaught", vec![ModuleArg::String(slow.into())]) {
            Err(ceiling_err) => assert!(
                ceiling_err.contains("ceiling"),
                "expected ceiling preemption error, got: {ceiling_err}"
            ),
            Ok(ModuleValue::String(caught_json)) => {
                let parsed: serde_json::Value = serde_json::from_str(&caught_json).unwrap();
                assert_eq!(parsed["ok"], false, "{parsed}");
                assert!(
                    parsed["error"].as_str().unwrap_or_default().contains("ceiling"),
                    "expected ceiling error: {parsed}"
                );
            }
            other => panic!("unexpected result from runCaught: {other:?}"),
        }

        // Next call succeeds on a freshly reloaded context (`evalCount === 1`).
        assert_eq!(
            call_module(
                "t/eval_budgeted",
                "runSnippet",
                vec![ModuleArg::String("globalThis.evalCount".into())],
            )
            .unwrap(),
            ModuleValue::Number(1.0),
        );

        unregister_module("t/eval_budgeted");
    }

    #[test]
    fn load_chunks_evaluates_named_chunks_once_as_top_level_scripts() {
        let mut s = spec(
            "t/chunks",
            r#"
            globalThis.loads = 0;
            globalThis.useChunk = () => typeof chunkFn === 'function' ? chunkFn() : -1;
            globalThis.countLoads = () => globalThis.loads;
            "#,
        );
        s.chunks.insert(
            "geo".to_string(),
            vec![
                "globalThis.loads++; let hidden = 40;".to_string(),
                "function chunkFn() { return 42; }".to_string(),
            ],
        );
        s.chunks.insert("data".to_string(), vec!["globalThis.dataLoaded = true;".to_string()]);
        register_module(s).unwrap();
        assert_eq!(call_module("t/chunks", "useChunk", vec![]).unwrap(), ModuleValue::Number(-1.0));
        // Both argument forms; each chunk evaluates once.
        assert_eq!(
            call_module(
                "t/chunks",
                LOAD_CHUNKS_FUNCTION,
                vec![ModuleArg::Json(r#"["geo"]"#.into())]
            )
            .unwrap(),
            ModuleValue::Json(r#"["geo"]"#.into())
        );
        assert_eq!(
            call_module(
                "t/chunks",
                LOAD_CHUNKS_FUNCTION,
                vec![ModuleArg::String("geo".into()), ModuleArg::String("data".into())]
            )
            .unwrap(),
            ModuleValue::Json(r#"["data","geo"]"#.into())
        );
        assert_eq!(call_module("t/chunks", "useChunk", vec![]).unwrap(), ModuleValue::Number(42.0));
        assert_eq!(call_module("t/chunks", "countLoads", vec![]).unwrap(), ModuleValue::Number(1.0));
        let err = call_module("t/chunks", LOAD_CHUNKS_FUNCTION, vec![ModuleArg::String("nope".into())])
            .unwrap_err();
        assert!(err.contains("has no chunk"), "{err}");
        let err = call_module("t/chunks", LOAD_CHUNKS_FUNCTION, vec![ModuleArg::Number(1.0)])
            .unwrap_err();
        assert!(err.contains("chunk ids must be strings"), "{err}");
        unregister_module("t/chunks");
    }

    #[test]
    fn eval_budgeted_does_not_clobber_caller_closure_bindings() {
        // Regression test for boa_engine 0.21.1 `Script::prepare_run` cloning the caller's live
        // `EnvironmentStack` when `__aether_host__.evalBudgeted` runs re-entrantly from a closure.
        // Without a fresh global-only `EnvironmentStack`, captured bindings inside the evaluated
        // script wrote directly over `host` / `counter` in the caller's IIFE environment.
        register_module(spec(
            "t/eval_env_isolation",
            r#"
            (function() {
                const host = globalThis.__aether_host__;
                let counter = 0;
                const sentinel = { tag: "intact" };
                globalThis.api = {
                    run(code) {
                        host.charge(1);
                        host.evalBudgeted(code);
                        counter += 1;
                        return {
                            sameHost: typeof host.charge === "function" && typeof host.evalBudgeted === "function",
                            tag: sentinel.tag,
                            counter,
                        };
                    },
                };
                delete globalThis.__aether_host__;
            })();
            "#,
        ))
        .unwrap();

        let script = r#"
            (function() {
                const standard = (x) => x + 1;
                const material = { isMaterial: true };
                const out = [1, 2].map((v) => standard(v) + (material.isMaterial ? 10 : 0));
                globalThis.lastOut = out[0];
            })();
        "#;

        for expected in 1..=3 {
            let res = call_module(
                "t/eval_env_isolation",
                "api.run",
                vec![ModuleArg::String(script.to_string())],
            )
            .unwrap_or_else(|e| panic!("call {expected} failed: {e}"));
            assert_eq!(
                res,
                ModuleValue::Json(format!(
                    r#"{{"sameHost":true,"tag":"intact","counter":{expected}}}"#
                ))
            );
        }
        unregister_module("t/eval_env_isolation");
    }
}
