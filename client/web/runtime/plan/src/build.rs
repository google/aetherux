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

//! Builds an app's web runtime from its [`Plan`]: the main runtime
//! (`aether.<hash>.js`), the lazy chunks its pages load
//! (`plugins/<name>.<hash>.js`), the sandbox runner when the app has untrusted
//! routes, and `runtime.json`, which says what was built.
//!
//! Production builds are minified with every `console.*` call and `debugger`
//! statement dropped and `IS_DEV` off, and each file gets a gzip copy
//! (`<file>.gz`, Zopfli-compressed). Development builds keep logging and turn `IS_DEV` on.

use crate::{manifest, Mode, Plan, PluginDetails};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The file `build` writes next to the runtime, describing it.
pub const RUNTIME_MANIFEST: &str = "runtime.json";

/// Where and how to build.
#[derive(Clone, Debug)]
pub struct BuildOptions {
    /// The esbuild executable.
    pub esbuild: PathBuf,
    /// The runtime's sources (`client/web/runtime/src`).
    pub runtime_src: PathBuf,
    /// Where the files go (an app's `dist/_aether/scripts`).
    pub out_dir: PathBuf,
    /// The URL `out_dir` is served at (`/_aether/scripts`).
    pub scripts_base: String,
    /// Build every lazy chunk, not just the plan's (Aether Studio, the specs).
    pub all_lazy_chunks: bool,
    /// Minify (always, except for profiling builds that want readable names).
    pub minify: bool,
}

/// One built file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuiltFile {
    /// Path relative to the output directory.
    pub file: String,
    pub hash: String,
    pub bytes: u64,
    /// Its `<file>.gz` size (production builds write one).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gz_bytes: Option<u64>,
}

/// What `build` wrote (`runtime.json`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuiltRuntime {
    pub mode: Mode,
    /// The URL the files are served at.
    pub scripts_base: String,
    pub runtime: BuiltFile,
    /// The lazy chunks, by plugin.
    pub chunks: BTreeMap<String, BuiltFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sandbox_runner: Option<BuiltFile>,
    pub bundled: Vec<String>,
    /// Whether it was built to run untrusted scripts only in a worker.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub require_isolated_sandbox: bool,
    /// How pages load each plugin, with each lazy chunk's hash.
    pub head: BTreeMap<String, PluginDetails>,
    pub auto_added: BTreeMap<String, String>,
    /// The runtime's source modules (relative to the runtime sources), for
    /// the leak checks and the size ratchet.
    pub modules: Vec<String>,
    /// Modules a lazy chunk carries a second copy of because the main runtime
    /// has them too, by chunk: bytes shipped twice, and a module with state
    /// would have two instances.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub duplicated_modules: BTreeMap<String, Vec<String>>,
}

impl BuiltRuntime {
    /// Parses a `runtime.json`.
    pub fn parse(json: &str) -> Result<Self, String> {
        serde_json::from_str(json).map_err(|e| format!("invalid {RUNTIME_MANIFEST}: {e}"))
    }

    /// Reads `runtime.json` from a directory `build` wrote.
    pub fn read(dir: &Path) -> Result<Self, String> {
        let path = dir.join(RUNTIME_MANIFEST);
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        serde_json::from_str(&text).map_err(|e| format!("{} is invalid: {e}", path.display()))
    }

    /// The runtime's URL.
    pub fn runtime_url(&self) -> String {
        format!("{}/{}", self.scripts_base.trim_end_matches('/'), self.runtime.file)
    }

    /// Every file it wrote (relative paths), without the gzip copies.
    pub fn files(&self) -> Vec<&str> {
        let mut v = vec![self.runtime.file.as_str()];
        v.extend(self.chunks.values().map(|c| c.file.as_str()));
        v.extend(self.sandbox_runner.iter().map(|c| c.file.as_str()));
        v
    }
}

fn mode_flags(mode: Mode) -> &'static [&'static str] {
    match mode {
        Mode::Production => &["--drop:console", "--drop:debugger", "--define:IS_DEV=false"],
        Mode::Development => &["--define:IS_DEV=true"],
    }
}

/// esbuild's metafile, the parts read here.
#[derive(Deserialize)]
struct Metafile {
    outputs: BTreeMap<String, MetaOutput>,
}

#[derive(Deserialize)]
struct MetaOutput {
    #[serde(default)]
    inputs: BTreeMap<String, MetaInput>,
}

#[derive(Deserialize)]
struct MetaInput {
    #[serde(rename = "bytesInOutput", default)]
    bytes_in_output: u64,
}

struct Esbuilt {
    code: Vec<u8>,
    /// Source modules that contributed code, relative to the runtime sources.
    modules: Vec<String>,
}

fn esbuild(
    opts: &BuildOptions,
    entry: &Path,
    args: &[String],
    scratch: &Path,
    label: &str,
) -> Result<Esbuilt, String> {
    let out = scratch.join(format!("{label}.js"));
    let meta = scratch.join(format!("{label}.meta.json"));
    let mut cmd = Command::new(&opts.esbuild);
    cmd.arg(entry)
        .args([
            "--bundle",
            "--preserve-symlinks",
            "--loader:.ts=ts",
            "--legal-comments=none",
            "--target=es2020",
            "--log-level=warning",
        ])
        .args(args)
        .arg(format!("--metafile={}", meta.display()))
        .arg(format!("--outfile={}", out.display()));
    if opts.minify {
        cmd.arg("--minify");
    }
    let result = cmd.output().map_err(|e| {
        format!(
            "cannot run esbuild ({}): {e}. Pass --esbuild <path> or set $ESBUILD_BIN.",
            opts.esbuild.display()
        )
    })?;
    if !result.status.success() {
        return Err(format!(
            "esbuild failed building {label}:\n{}",
            String::from_utf8_lossy(&result.stderr)
        ));
    }
    let code = std::fs::read(&out).map_err(|e| format!("esbuild wrote no {label}: {e}"))?;
    let meta: Metafile = serde_json::from_slice(
        &std::fs::read(&meta).map_err(|e| format!("esbuild wrote no metafile: {e}"))?,
    )
    .map_err(|e| format!("esbuild's metafile is invalid: {e}"))?;
    let src = std::path::absolute(&opts.runtime_src).unwrap_or_else(|_| opts.runtime_src.clone());
    let cwd = std::env::current_dir().unwrap_or_default();
    let mut modules = BTreeSet::new();
    for output in meta.outputs.values() {
        for (input, info) in &output.inputs {
            if info.bytes_in_output == 0 {
                continue;
            }
            // Modules outside the runtime's sources (the generated entry) are
            // not the runtime's code.
            if let Ok(rel) = cwd.join(input).strip_prefix(&src) {
                modules.insert(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    Ok(Esbuilt { code, modules: modules.into_iter().collect() })
}

/// gzip, compressed with Zopfli: any gzip decoder reads it, and it is a few
/// percent smaller than `gzip -9`. Production builds write it next to each file
/// for servers and CDNs to send as is.
fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    zopfli::compress(zopfli::Options::default(), zopfli::Format::Gzip, bytes, &mut out)
        .expect("in-memory gzip");
    out
}

/// The size of `bytes` gzipped as production builds ship it (min.gz: what the
/// size ratchet measures).
pub fn gzip_size(bytes: &[u8]) -> u64 {
    gzip(bytes).len() as u64
}

fn write_file(
    opts: &BuildOptions,
    mode: Mode,
    rel: &str,
    code: &[u8],
) -> Result<BuiltFile, String> {
    let path = opts.out_dir.join(rel);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    std::fs::write(&path, code).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    let gz_bytes = if mode == Mode::Production {
        let gz = gzip(code);
        let gz_path = opts.out_dir.join(format!("{rel}.gz"));
        std::fs::write(&gz_path, &gz)
            .map_err(|e| format!("cannot write {}: {e}", gz_path.display()))?;
        Some(gz.len() as u64)
    } else {
        None
    };
    Ok(BuiltFile { file: rel.to_string(), hash: String::new(), bytes: code.len() as u64, gz_bytes })
}

fn hashed(name: &str, code: &[u8]) -> (String, String) {
    let hash = aether_common::fnv1a_32_hex(code);
    (format!("{name}.{hash}.js"), hash)
}

/// Plugin modules in a main runtime that the plan doesn't bundle: a plugin
/// file reached through another plugin's import instead of the plan.
/// `helpers` (shared modules) and plugins that double as helpers (`common`,
/// whose exports many plugins import; its registration is a separate `init`)
/// are allowed.
pub fn leaked_plugins(plan: &Plan, modules: &[String]) -> Vec<String> {
    let m = manifest();
    modules
        .iter()
        .filter_map(|module| {
            let name = module.strip_prefix("plugins/")?.strip_suffix(".ts")?;
            let spec = m.get(name)?;
            let allowed = plan.bundled.iter().any(|b| b == name) || spec.init.is_some();
            (!allowed).then(|| name.to_string())
        })
        .collect()
}

/// Removes files an earlier build of this directory wrote that this build
/// didn't (old hashes), so a directory never serves a stale runtime.
fn remove_stale(opts: &BuildOptions, keep: &BTreeSet<String>) {
    let is_hashed = |name: &str, prefix: &str| {
        let Some(rest) = name.strip_prefix(prefix) else { return false };
        let rest = rest.strip_suffix(".gz").unwrap_or(rest);
        rest.strip_suffix(".js")
            .is_some_and(|h| h.len() == 8 && h.chars().all(|c| c.is_ascii_hexdigit()))
    };
    let sweep = |dir: &Path, rel_prefix: &str, prefixes: &[String]| {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let rel = format!("{rel_prefix}{name}");
            let base = rel.strip_suffix(".gz").unwrap_or(&rel).to_string();
            if prefixes.iter().any(|p| is_hashed(&name, p)) && !keep.contains(&base) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    };
    sweep(&opts.out_dir, "", &["aether.".to_string(), "sandbox_runner.".to_string()]);
    let chunk_prefixes: Vec<String> =
        manifest().lazy_chunks().map(|p| format!("{}.", p.name)).collect();
    sweep(&opts.out_dir.join("plugins"), "plugins/", &chunk_prefixes);
}

/// Builds `plan`'s runtime into `opts.out_dir` and writes `runtime.json`.
pub fn build(plan: &Plan, opts: &BuildOptions) -> Result<BuiltRuntime, String> {
    let m = manifest();
    std::fs::create_dir_all(&opts.out_dir)
        .map_err(|e| format!("cannot create {}: {e}", opts.out_dir.display()))?;
    let scratch = opts.out_dir.join(".aether_runtime_build");
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(&scratch).map_err(|e| e.to_string())?;
    let result = build_in(plan, opts, &scratch, m);
    let _ = std::fs::remove_dir_all(&scratch);
    let built = result?;
    // `runtime.json` first, then the old files go: a server reading the
    // directory meanwhile always finds the files the manifest names.
    let json = serde_json::to_string_pretty(&built).map_err(|e| e.to_string())?;
    let path = opts.out_dir.join(RUNTIME_MANIFEST);
    let tmp = opts.out_dir.join(format!(".{RUNTIME_MANIFEST}.tmp"));
    std::fs::write(&tmp, json + "\n")
        .map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    let keep: BTreeSet<String> = built.files().into_iter().map(str::to_string).collect();
    remove_stale(opts, &keep);
    Ok(built)
}

fn build_in(
    plan: &Plan,
    opts: &BuildOptions,
    scratch: &Path,
    m: &crate::Manifest,
) -> Result<BuiltRuntime, String> {
    let src = std::path::absolute(&opts.runtime_src).unwrap_or_else(|_| opts.runtime_src.clone());
    if !src.join("aether.ts").is_file() {
        return Err(format!(
            "{} has no aether.ts (pass the runtime's src directory)",
            src.display()
        ));
    }
    let base = opts.scripts_base.trim_end_matches('/').to_string();
    let mut flags: Vec<String> = mode_flags(plan.mode).iter().map(|s| s.to_string()).collect();
    let all_trusted = plan.mode == crate::Mode::Production
        && plan.all_routes_trusted
        && !opts.all_lazy_chunks
        && !plan.has("sandbox");
    flags.push(format!("--define:ALL_ROUTES_TRUSTED={all_trusted}"));
    let require_isolated = plan.require_isolated_sandbox;
    flags.push(format!("--define:REQUIRE_ISOLATED_SANDBOX={require_isolated}"));
    let has_blobs = plan.has("blobs");
    flags.push(format!("--define:HAS_BLOBS={has_blobs}"));

    // The sandbox runner, when the app can load the sandbox.
    let mut runner_define = Vec::new();
    let mut sandbox_runner = None;
    let wants_sandbox = plan.has("sandbox") || (opts.all_lazy_chunks && m.get("sandbox").is_some());
    if wants_sandbox {
        let mut args = vec!["--format=iife".to_string()];
        args.extend(flags.iter().cloned());
        let built =
            esbuild(opts, &src.join("sandbox_runner.ts"), &args, scratch, "sandbox_runner")?;
        let (file, hash) = hashed("sandbox_runner", &built.code);
        runner_define.push(format!("--define:SANDBOX_RUNNER_URL=\"{base}/{file}\""));
        let mut f = write_file(opts, plan.mode, &file, &built.code)?;
        f.hash = hash;
        sandbox_runner = Some(f);
    }

    // The main runtime.
    let entry = scratch.join("entry.ts");
    std::fs::write(&entry, crate::entry_source(plan, &src, scratch)).map_err(|e| e.to_string())?;
    let mut args = vec![
        "--loader:.tsx=tsx".to_string(),
        "--external:react".to_string(),
        "--external:react-dom".to_string(),
    ];
    args.extend(flags.iter().cloned());
    args.extend(runner_define.iter().cloned());
    let main = esbuild(opts, &entry, &args, scratch, "aether")?;
    let leaked = leaked_plugins(plan, &main.modules);
    if !leaked.is_empty() {
        return Err(format!(
            "the runtime contains plugins the plan doesn't bundle: {leaked:?}. A bundled \
             plugin imports their module; add them to its `requires` in plugins.json or move \
             the shared code into a helper module."
        ));
    }
    let (file, hash) = hashed("aether", &main.code);
    let mut runtime = write_file(opts, plan.mode, &file, &main.code)?;
    runtime.hash = hash;

    // The lazy chunks.
    let mut chunk_names: Vec<&str> = plan.lazy.iter().map(String::as_str).collect();
    if opts.all_lazy_chunks {
        chunk_names = m.lazy_chunks().filter(|p| !p.internal).map(|p| p.name.as_str()).collect();
    }
    let mut chunks = BTreeMap::new();
    let mut duplicated_modules = BTreeMap::new();
    for name in chunk_names {
        let spec = m.get(name).ok_or_else(|| format!("unknown lazy plugin {name:?}"))?;
        let mut args = vec![format!("--format={}", spec.chunk.format.as_deref().unwrap_or("iife"))];
        args.extend(spec.chunk.flags.iter().cloned());
        args.extend(flags.iter().cloned());
        if spec.chunk.sandbox_runner {
            args.extend(runner_define.iter().cloned());
        }
        let built =
            esbuild(opts, &src.join("plugins").join(format!("{name}.ts")), &args, scratch, name)?;
        let shared: Vec<String> =
            built.modules.iter().filter(|m| main.modules.contains(m)).cloned().collect();
        if !shared.is_empty() {
            duplicated_modules.insert(name.to_string(), shared);
        }
        let (file, hash) = hashed(name, &built.code);
        let mut f = write_file(opts, plan.mode, &format!("plugins/{file}"), &built.code)?;
        f.hash = hash;
        chunks.insert(name.to_string(), f);
    }

    let mut head = plan.head.clone();
    for (name, details) in head.iter_mut() {
        if let Some(chunk) = chunks.get(name) {
            details.hash = Some(chunk.hash.clone());
        }
    }
    Ok(BuiltRuntime {
        mode: plan.mode,
        scripts_base: base,
        runtime,
        chunks,
        sandbox_runner,
        require_isolated_sandbox: plan.require_isolated_sandbox,
        bundled: plan.bundled.clone(),
        head,
        auto_added: plan.auto_added.clone(),
        modules: main.modules,
        duplicated_modules,
    })
}
