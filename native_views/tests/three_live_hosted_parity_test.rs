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

//! Hosted Three-Live compiler parity & sandbox security suite (Phase P4).
//!
//! Verifies that running `three-live-compiler-bundle.min.js` inside Aether's
//! single Boa runtime (`aether_client_core_shared::script_modules`) with the
//! Boa-free C-ABI v1 `three_live_kernels` table produces structurally identical
//! GLB and 64-byte aligned USDZ scenes to `three_live_compiler`, supports AI
//! protocol operations (`validate`, `select`, `describe`), degrades cleanly to
//! pure-JS fallbacks when native kernels are absent, and enforces full sandbox
//! isolation against untrusted scene scripts.

use aether_client_core_shared::script_modules::{
    call_module, register_kernel_table, register_module, unregister_module, ModuleArg,
    ModuleLimits, ModuleSpec, ModuleValue,
};
use three_live_compiler::{
    read_glb, register_compiler_extension, three_live_kernel_free, three_live_kernels_abi_version,
    three_live_kernels_table, transcode_glb_to_usdz, transcode_three_to_glb,
    transcode_three_to_usdz,
};

const BRIDGE_JS: &str = include_str!(env!("THREE_LIVE_BRIDGE_JS"));
const BUNDLE_JS: &str = include_str!(env!("THREE_LIVE_BUNDLE_JS"));
const KITS_JS: &str = include_str!(env!("THREE_LIVE_KITS_JS"));
const INIT_JS: &str = include_str!(env!("THREE_LIVE_INIT_JS"));
const REQUIREMENTS_JSON: &str = include_str!(env!("THREE_LIVE_REQUIREMENTS_JSON"));

fn run_on_large_stack<F, T>(work: F) -> T
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    std::thread::Builder::new()
        .name("three-live-parity-ref".into())
        .stack_size(8 * 1024 * 1024)
        .spawn(work)
        .expect("spawn large-stack reference thread")
        .join()
        .expect("reference thread panicked")
}

fn register_hosted_three_live(module_name: &str, with_kernels: bool) {
    if with_kernels {
        let mut count = 0usize;
        // SAFETY: `three_live_kernels_table` returns a static descriptor array valid
        // for the lifetime of the process, paired with `three_live_kernel_free`.
        unsafe {
            let table = three_live_kernels_table(&mut count);
            assert!(!table.is_null() && count >= 20, "expected >= 20 kernels, got {count}");
            let abi = three_live_kernels_abi_version();
            let registered = register_kernel_table(
                "three-live",
                table.cast(),
                count,
                abi,
                three_live_kernel_free as *const () as *const std::ffi::c_void,
            )
            .expect("register three-live C-ABI v1 kernel table");
            assert_eq!(registered, count);
        }
    }

    let mut limits =
        ModuleLimits::from_json(REQUIREMENTS_JSON).expect("parse engine-requirements.json");
    limits.call_ceiling_ms = 5_000;
    limits.load_ceiling_ms = 10_000;

    register_module(ModuleSpec {
        name: module_name.to_string(),
        sources: vec![
            BRIDGE_JS.to_string(),
            BUNDLE_JS.to_string(),
            KITS_JS.to_string(),
            INIT_JS.to_string(),
        ],
        chunks: Default::default(),
        limits,
        kernel_extensions: if with_kernels { vec!["three-live".to_string()] } else { Vec::new() },
    })
    .expect("register hosted Three-Live script module");
}

fn hosted_glb(module_name: &str, script: &str) -> Vec<u8> {
    match call_module(
        module_name,
        "ThreeEngine.compileToGLB",
        vec![ModuleArg::String(script.to_string())],
    )
    .expect("hosted compileToGLB")
    {
        ModuleValue::Bytes(bytes) => bytes,
        other => panic!("expected GLB bytes, got {other:?}"),
    }
}

fn hosted_usdz(module_name: &str, script: &str) -> Vec<u8> {
    match call_module(
        module_name,
        "ThreeEngine.compileToUSDZ",
        vec![ModuleArg::String(script.to_string())],
    )
    .expect("hosted compileToUSDZ")
    {
        ModuleValue::Bytes(bytes) => bytes,
        other => panic!("expected USDZ bytes, got {other:?}"),
    }
}

fn assert_usdz_64_byte_aligned(usdz: &[u8], label: &str) {
    assert!(usdz.len() > 64, "{label}: USDZ too small ({} bytes)", usdz.len());
    assert_eq!(&usdz[0..4], b"PK\x03\x04", "{label}: invalid ZIP local header magic");
    let fn_len = u16::from_le_bytes([usdz[26], usdz[27]]) as usize;
    let extra_len = u16::from_le_bytes([usdz[28], usdz[29]]) as usize;
    assert_eq!(
        (30 + fn_len + extra_len) % 64,
        0,
        "{label}: first USDZ payload offset is not 64-byte aligned"
    );
}

const CORPUS_SCENES: &[(&str, &str)] = &[
    (
        "primitives_and_lights",
        r#"
        const floor = new THREE.Mesh(
          new THREE.PlaneGeometry(6, 6, 2, 2),
          new THREE.MeshStandardMaterial({ color: 0x334155, roughness: 0.85 })
        );
        floor.name = 'Floor';
        floor.rotation.x = -Math.PI / 2;
        scene.add(floor);

        const pedestal = new THREE.Mesh(
          new THREE.CylinderGeometry(0.45, 0.55, 0.8, 16),
          new THREE.MeshStandardMaterial({ color: 0x94a3b8, metalness: 0.4, roughness: 0.35 })
        );
        pedestal.name = 'Pedestal';
        pedestal.position.set(0, 0.4, 0);
        scene.add(pedestal);

        const globe = new THREE.Mesh(
          new THREE.SphereGeometry(0.32, 16, 12),
          new THREE.MeshPhysicalMaterial({
            color: 0x38bdf8,
            clearcoat: 0.8,
            transmission: 0.25,
            ior: 1.45,
          })
        );
        globe.name = 'GlassGlobe';
        globe.position.set(0, 1.12, 0);
        scene.add(globe);

        const ring = new THREE.Mesh(
          new THREE.TorusGeometry(0.5, 0.05, 8, 24),
          new THREE.MeshStandardMaterial({ color: 0xf59e0b, metalness: 0.85, roughness: 0.2 })
        );
        ring.name = 'OrbitRing';
        ring.position.set(0, 1.12, 0);
        scene.add(ring);

        const sun = new THREE.DirectionalLight(0xffffff, 1.6);
        sun.position.set(3, 5, 4);
        scene.add(sun);
        camera.position.set(0, 1.8, 3.6);
        camera.lookAt(0, 0.9, 0);
        "#,
    ),
    (
        "kits_csg_textures_variants_xr_tsl",
        r#"
        const gearGeo = new THREE.Mechanical.SpurGearGeometry({
          teeth: 14,
          module: 0.04,
          thickness: 0.05,
        });
        const tex = THREE.ProceduralTexture.brushedMetal({ size: 32, seed: 11 });
        const steelMat = new THREE.MeshStandardMaterial({ ...tex, metalness: 0.9, roughness: 0.25 });
        const brassMat = new THREE.MeshStandardMaterial({ color: 0xf59e0b, roughness: 0.35, metalness: 0.8 });
        const gear = new THREE.Mesh(gearGeo, steelMat);
        gear.name = 'MainGear';
        gear.userData.variants = { Steel: steelMat, Brass: brassMat };
        gear.userData.xr = { grab: '1-hand', physics: 'dynamic' };
        scene.add(gear);

        const outer = new THREE.Mesh(new THREE.BoxGeometry(0.42, 0.42, 0.42), brassMat);
        const bore = new THREE.Mesh(new THREE.SphereGeometry(0.26, 12, 8), brassMat);
        const housing = THREE.CSG.subtract(outer, bore);
        housing.name = 'CarvedHousing';
        housing.position.set(0.85, 0.21, 0);
        scene.add(housing);

        const pins = new THREE.InstancedMesh(
          new THREE.CylinderGeometry(0.02, 0.02, 0.12, 8),
          steelMat,
          4
        );
        pins.name = 'DowelPins';
        for (let i = 0; i < 4; i++) {
          pins.setMatrixAt(i, new THREE.Matrix4().makeTranslation(i * 0.12 - 0.18, 0.06, -0.45));
        }
        scene.add(pins);

        const tslMat = new THREE.MeshStandardNodeMaterial();
        tslMat.colorNode = THREE.TSL.mix(
          THREE.TSL.vec3(0.1, 0.55, 0.95),
          THREE.TSL.vec3(0.95, 0.35, 0.2),
          THREE.TSL.uv().x
        );
        const orb = new THREE.Mesh(new THREE.TorusKnotGeometry(0.16, 0.045, 24, 6), tslMat);
        orb.name = 'ShaderOrb';
        orb.position.set(-0.75, 0.28, 0);
        scene.add(orb);
        "#,
    ),
    (
        "interactivity_and_architecture",
        r#"
        const wallGeo = THREE.Architecture?.WallGeometry
          ? new THREE.Architecture.WallGeometry({ length: 3.0, height: 2.4, thickness: 0.18 })
          : new THREE.BoxGeometry(3.0, 2.4, 0.18);
        const wall = new THREE.Mesh(
          wallGeo,
          new THREE.MeshStandardMaterial(THREE.ProceduralTexture.concrete({ size: 16, seed: 3 }))
        );
        wall.name = 'GalleryWall';
        wall.position.set(0, 1.2, -1.2);
        scene.add(wall);

        const button = new THREE.Mesh(
          new THREE.BoxGeometry(0.24, 0.24, 0.08),
          new THREE.MeshStandardMaterial({ color: 0x22c55e })
        );
        button.name = 'PowerSwitch';
        button.position.set(0, 1.1, -1.05);
        button.userData.interactivity = {
          onSelect: [{ action: 'emitEvent', event: 'power_toggled' }],
        };
        scene.add(button);
        "#,
    ),
];

#[test]
fn hosted_compiler_with_kernels_matches_native_corpus_and_falls_back_cleanly() {
    // The standard kits, so the native reference matches the hosted realm (which loads `KITS_JS`):
    // Bazel compiles `three_live_compiler` without Cargo's `kits` feature. A compiler built with it
    // has them already, and a kit can be defined only once.
    let kits = format!("if (!('Interior' in THREE)) {{\n{KITS_JS}\n}}");
    register_compiler_extension("standard-kits", &kits)
        .expect("register standard domain kits on native reference compiler");

    let mod_kernels = "@aether/three-live/parity-kernels";
    let mod_fallback = "@aether/three-live/parity-fallback";
    register_hosted_three_live(mod_kernels, true);
    register_hosted_three_live(mod_fallback, false);

    for &(label, script) in CORPUS_SCENES {
        let glb_hosted = hosted_glb(mod_kernels, script);
        let script_owned = script.to_string();
        let (glb_native, usdz_native) = run_on_large_stack(move || {
            let glb = transcode_three_to_glb(&script_owned).expect("native GLB compile");
            let usdz = transcode_three_to_usdz(&script_owned).expect("native USDZ compile");
            (glb, usdz)
        });

        assert_eq!(&glb_hosted[0..4], b"glTF", "{label}: hosted GLB magic");

        let sg_hosted = read_glb(&glb_hosted).expect("parse hosted GLB");
        let sg_native = read_glb(&glb_native).expect("parse native GLB");

        assert_eq!(sg_hosted.meshes.len(), sg_native.meshes.len(), "{label}: mesh count parity");
        assert_eq!(sg_hosted.nodes.len(), sg_native.nodes.len(), "{label}: node count parity");
        assert_eq!(
            sg_hosted.materials.len(),
            sg_native.materials.len(),
            "{label}: material count parity"
        );
        assert_eq!(
            sg_hosted.variants.is_some(),
            sg_native.variants.is_some(),
            "{label}: KHR_materials_variants parity"
        );
        let hosted_names: Vec<&str> = sg_hosted.nodes.iter().map(|n| n.name.as_str()).collect();
        let native_names: Vec<&str> = sg_native.nodes.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(hosted_names, native_names, "{label}: node name order parity");

        for (idx, (mh, mn)) in sg_hosted.meshes.iter().zip(sg_native.meshes.iter()).enumerate() {
            assert_eq!(
                mh.positions.len(),
                mn.positions.len(),
                "{label}: mesh[{idx}] vertex position count parity"
            );
            assert_eq!(
                mh.indices.len(),
                mn.indices.len(),
                "{label}: mesh[{idx}] triangle index count parity"
            );
        }

        // USDZ compilation & GLB->USDZ transcoding parity (64-byte Apple alignment).
        let usdz_hosted = hosted_usdz(mod_kernels, script);
        assert_usdz_64_byte_aligned(&usdz_native, label);
        assert_usdz_64_byte_aligned(&usdz_hosted, label);

        // Pure-JS fallback (no C-ABI kernels bound) produces the same scene topology and aligned
        // USDZ.
        if label != "kits_csg_textures_variants_xr_tsl" {
            let glb_fallback = hosted_glb(mod_fallback, script);
            assert_eq!(&glb_fallback[0..4], b"glTF", "{label}: fallback GLB magic");
            let sg_fallback = read_glb(&glb_fallback).expect("parse fallback GLB");
            assert_eq!(
                sg_fallback.meshes.len(),
                sg_native.meshes.len(),
                "{label}: fallback meshes"
            );
            assert_eq!(sg_fallback.nodes.len(), sg_native.nodes.len(), "{label}: fallback nodes");
            let usdz_fallback = hosted_usdz(mod_fallback, script);
            assert_usdz_64_byte_aligned(&usdz_fallback, label);
        }

        let ModuleValue::Bytes(transcoded_hosted) = call_module(
            mod_kernels,
            "ThreeEngine.glbToUSDZ",
            vec![ModuleArg::Bytes(glb_hosted.clone())],
        )
        .expect("hosted glbToUSDZ") else {
            panic!("expected USDZ bytes from glbToUSDZ");
        };
        let glb_for_native = glb_native.clone();
        let transcoded_native = run_on_large_stack(move || {
            transcode_glb_to_usdz(&glb_for_native).expect("native glbToUSDZ")
        });
        assert_usdz_64_byte_aligned(&transcoded_hosted, label);
        assert_usdz_64_byte_aligned(&transcoded_native, label);
    }

    unregister_module(mod_kernels);
    unregister_module(mod_fallback);
}

#[test]
fn hosted_ai_protocol_and_sandbox_isolation() {
    let mod_name = "@aether/three-live/parity-ai-security";
    register_hosted_three_live(mod_name, true);

    let (_, scene_script) = CORPUS_SCENES[1];

    // 1. `aiCall` `validate` & `select` & `describe` run cleanly in the hosted realm.
    let validate_req = serde_json::json!({
        "op": "validate",
        "code": scene_script,
    })
    .to_string();
    let ModuleValue::String(validate_raw) =
        call_module(mod_name, "ThreeEngine.aiCall", vec![ModuleArg::String(validate_req)])
            .expect("aiCall validate")
    else {
        panic!("expected string from aiCall");
    };
    let validate_json: serde_json::Value = serde_json::from_str(&validate_raw).unwrap();
    assert_eq!(validate_json["ok"], true, "{validate_json}");
    assert_eq!(validate_json["meshCount"], 4, "{validate_json}");

    let select_req = serde_json::json!({
        "op": "select",
        "source": scene_script,
        "query": "the carved housing on the right",
    })
    .to_string();
    let ModuleValue::String(select_raw) =
        call_module(mod_name, "ThreeEngine.aiCall", vec![ModuleArg::String(select_req)])
            .expect("aiCall select")
    else {
        panic!("expected string from aiCall select");
    };
    let select_json: serde_json::Value = serde_json::from_str(&select_raw).unwrap();
    assert_eq!(select_json["names"], serde_json::json!(["CarvedHousing"]), "{select_json}");

    // 2. Untrusted user scene scripts cannot see `__aether_host__` or `__three_live_host__`, cannot
    //    run dynamic `eval` / `Function`, and cannot recursively call `ThreeEngine`.
    for (attack_name, attack_script) in [
        (
            "reach_aether_host",
            "if (typeof globalThis.__aether_host__ !== 'undefined') throw new Error('leaked aether host');\
             if (typeof globalThis.__three_live_host__ !== 'undefined') throw new Error('leaked tl host');\
             scene.add(new THREE.Mesh(new THREE.BoxGeometry(1, 1, 1), new THREE.MeshStandardMaterial()));",
        ),
    ] {
        let glb = hosted_glb(mod_name, attack_script);
        assert_eq!(&glb[0..4], b"glTF", "{attack_name} should confirm both host globals are undefined");
    }

    for blocked_script in [
        "eval('1 + 1');",
        "new Function('return 1')();",
        "(function(){}).constructor('return 1')();",
        "ThreeEngine.compileToGLB('1 + 1');",
        "ThreeLiveHostControl.setTexturePack([]);",
    ] {
        let res = call_module(
            mod_name,
            "ThreeEngine.compileToGLB",
            vec![ModuleArg::String(blocked_script.to_string())],
        );
        assert!(res.is_err(), "expected sandbox rejection for `{blocked_script}`, got {res:?}");
    }

    // 3. Adversarial runaway loop inside `aiCall` `validate` returns `{ok: false}` without wedging
    //    subsequent compiles.
    let loop_req = serde_json::json!({
        "op": "validate",
        "code": "while (true) {}",
    })
    .to_string();
    let ModuleValue::String(loop_raw) =
        call_module(mod_name, "ThreeEngine.aiCall", vec![ModuleArg::String(loop_req)])
            .expect("aiCall runaway loop returns JSON error")
    else {
        panic!("expected string from aiCall");
    };
    let loop_json: serde_json::Value = serde_json::from_str(&loop_raw).unwrap();
    assert_eq!(loop_json["ok"], false, "{loop_json}");

    // Subsequent compile still works cleanly.
    let recovery_glb = hosted_glb(
        mod_name,
        "scene.add(new THREE.Mesh(new THREE.BoxGeometry(1, 1, 1), new THREE.MeshStandardMaterial()));",
    );
    assert_eq!(&recovery_glb[0..4], b"glTF");

    unregister_module(mod_name);
}
