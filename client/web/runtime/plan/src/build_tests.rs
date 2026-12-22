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

//! Builds pinned runtime configurations with esbuild and holds them to
//! `testdata/size_ledger.json`: their min.gz size (a ratchet: growth fails,
//! and so does a shrink until the ledger is lowered), their exact source
//! modules (nothing pulled in by accident), and production stripping.

use aether_runtime_plan::build::{build, gzip_size, BuildOptions, BuiltRuntime};
use aether_runtime_plan::{resolve, Mode};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const LEDGER: &str = include_str!(env!("AETHER_SIZE_LEDGER"));

#[derive(Deserialize, Serialize, Clone, Debug)]
struct Ledger {
    #[serde(rename = "_doc")]
    doc: Vec<String>,
    tolerance_bytes: u64,
    configs: Vec<Pinned>,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
struct Pinned {
    name: String,
    /// The `aether_app_config.json` to build, inline, or `config_file` (one of
    /// the tree's app configs, by the env var naming it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    config: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    config_file: Option<String>,
    min_gz_bytes: u64,
    modules: Vec<String>,
}

/// A data dependency: tests run from the workspace's runfiles root, where
/// `$(rootpath)` paths resolve.
fn runfile(rel: &str) -> PathBuf {
    std::path::absolute(rel).unwrap_or_else(|_| PathBuf::from(rel))
}

fn options(out: &Path) -> BuildOptions {
    let aether_ts = runfile(env!("AETHER_RUNTIME_ENTRY"));
    BuildOptions {
        esbuild: runfile(env!("AETHER_ESBUILD")),
        runtime_src: aether_ts.parent().unwrap().to_path_buf(),
        out_dir: out.to_path_buf(),
        scripts_base: "/_aether/scripts".to_string(),
        all_lazy_chunks: false,
        minify: true,
    }
}

fn tmp(name: &str) -> PathBuf {
    let dir =
        std::env::var("TEST_TMPDIR").map(PathBuf::from).unwrap_or_else(|_| std::env::temp_dir());
    let d = dir.join(name);
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn config_of(p: &Pinned) -> serde_json::Value {
    if let Some(c) = &p.config {
        return c.clone();
    }
    let text = match p.config_file.as_deref() {
        Some("AETHER_UX_APP_CONFIG") => include_str!(env!("AETHER_UX_APP_CONFIG")),
        Some("AETHER_BLANK_APP_CONFIG") => include_str!(env!("AETHER_BLANK_APP_CONFIG")),
        Some("AETHER_STUDIO_APP_CONFIG") => include_str!(env!("AETHER_STUDIO_APP_CONFIG")),
        other => panic!("{}: unknown config_file {other:?}", p.name),
    };
    serde_json::from_str(text).unwrap()
}

fn build_pinned(p: &Pinned, mode: Mode) -> (BuiltRuntime, Vec<u8>) {
    let plan = resolve(&config_of(p), mode, &p.name).unwrap_or_else(|e| panic!("{e}"));
    let out = tmp(&format!("{}_{}", p.name, mode.as_str()));
    let built = build(&plan, &options(&out)).unwrap_or_else(|e| panic!("{}: {e}", p.name));
    let code = std::fs::read(out.join(&built.runtime.file)).unwrap();
    (built, code)
}

#[test]
fn pinned_runtimes_hold_to_the_size_ledger() {
    let ledger: Ledger = serde_json::from_str(LEDGER).expect("size_ledger.json");
    let mut updated = ledger.clone();
    let mut failures = Vec::new();
    for (i, p) in ledger.configs.iter().enumerate() {
        let (built, code) = build_pinned(p, Mode::Production);
        let gz = gzip_size(&code);
        assert_eq!(built.runtime.gz_bytes, Some(gz), "{}: runtime.json gz size", p.name);
        updated.configs[i].min_gz_bytes = gz;
        updated.configs[i].modules = built.modules.clone();
        if gz > p.min_gz_bytes + ledger.tolerance_bytes {
            failures.push(format!(
                "{}: the runtime grew from {} to {gz} bytes min.gz",
                p.name, p.min_gz_bytes
            ));
        } else if gz + ledger.tolerance_bytes < p.min_gz_bytes {
            failures.push(format!(
                "{}: the runtime shrank from {} to {gz} bytes min.gz; lower the ledger to lock it in",
                p.name, p.min_gz_bytes
            ));
        }
        if built.modules != p.modules {
            let added: Vec<_> = built.modules.iter().filter(|m| !p.modules.contains(m)).collect();
            let removed: Vec<_> = p.modules.iter().filter(|m| !built.modules.contains(m)).collect();
            failures.push(format!(
                "{}: the runtime's modules changed: added {added:?}, removed {removed:?}",
                p.name
            ));
        }
    }
    if !failures.is_empty() {
        panic!(
            "{}\n\nIf the change is intended, replace \
             client/web/runtime/plan/testdata/size_ledger.json with:\n{}",
            failures.join("\n"),
            serde_json::to_string_pretty(&updated).unwrap()
        );
    }
}

#[test]
fn production_runtimes_are_stripped_and_precompressed() {
    let ledger: Ledger = serde_json::from_str(LEDGER).expect("size_ledger.json");
    for p in &ledger.configs {
        let plan = resolve(&config_of(p), Mode::Production, &p.name).unwrap();
        let out = tmp(&format!("{}_strip", p.name));
        let built = build(&plan, &options(&out)).unwrap();
        for file in built.files() {
            let code = String::from_utf8(std::fs::read(out.join(file)).unwrap()).unwrap();
            assert!(!code.contains("console."), "{}: {file} still logs", p.name);
            assert!(!code.contains("debugger"), "{}: {file} has a debugger statement", p.name);
            let gz = std::fs::read(out.join(format!("{file}.gz"))).unwrap();
            let mut plain = Vec::new();
            std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(&gz[..]), &mut plain)
                .unwrap();
            assert_eq!(plain, code.as_bytes(), "{}: {file}.gz", p.name);
        }
        let sse = plan.bundled.iter().any(|b| b == "sse");
        assert_eq!(built.modules.iter().any(|m| m == "plugins/sse.ts"), sse, "{}", p.name);
        let reread = BuiltRuntime::read(&out).unwrap();
        assert_eq!(reread, built);
    }
}

#[test]
fn development_runtimes_carry_the_studio_integration() {
    let core = Pinned {
        name: "core_dev".to_string(),
        config: Some(serde_json::json!({"sandbox": {"trusted_routes": ["*"]}})),
        config_file: None,
        min_gz_bytes: 0,
        modules: Vec::new(),
    };
    let (built, code) = build_pinned(&core, Mode::Development);
    assert!(built.modules.iter().any(|m| m == "plugins/sse.ts"), "{:?}", built.modules);
    assert!(built.runtime.gz_bytes.is_none());
    assert!(String::from_utf8(code).unwrap().contains("console."));
}

#[test]
fn lazy_chunks_and_the_sandbox_runner_are_built_and_hashed_into_the_head() {
    let cfg = serde_json::json!({"web": {"plugins": {"canvas2d": true, "spa": true}}});
    let plan = resolve(&cfg, Mode::Production, "t").unwrap();
    let out = tmp("chunks");
    let built = build(&plan, &options(&out)).unwrap();
    assert_eq!(built.chunks.keys().collect::<Vec<_>>(), ["canvas2d", "sandbox"]);
    let runner = built.sandbox_runner.as_ref().expect("untrusted routes need the runner");
    assert!(out.join(&runner.file).is_file());
    let sandbox = std::fs::read_to_string(out.join(&built.chunks["sandbox"].file)).unwrap();
    assert!(sandbox.contains(&format!("/_aether/scripts/{}", runner.file)), "runner URL");
    for (name, chunk) in &built.chunks {
        assert!(chunk.file.starts_with(&format!("plugins/{name}.")));
        assert_eq!(built.head[name].hash.as_deref(), Some(chunk.hash.as_str()));
    }
    // A rebuild with a different plan removes the files it no longer ships.
    let core =
        resolve(&serde_json::json!({"sandbox": {"trusted_routes": ["*"]}}), Mode::Production, "t")
            .unwrap();
    let rebuilt = build(&core, &options(&out)).unwrap();
    assert!(rebuilt.chunks.is_empty() && rebuilt.sandbox_runner.is_none());
    assert!(!out.join(&built.chunks["canvas2d"].file).exists());
    assert!(!out.join(&runner.file).exists());
    assert!(!out.join(&built.runtime.file).exists() || built.runtime.file == rebuilt.runtime.file);
    assert!(core.all_routes_trusted);
    assert!(!plan.all_routes_trusted);
    let rebuilt_code = std::fs::read_to_string(out.join(&rebuilt.runtime.file)).unwrap();
    assert!(!rebuilt_code.contains("ALL_ROUTES_TRUSTED"));
}
