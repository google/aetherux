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

//! `aether_runtime_builder`: resolves and builds an app's web runtime.
//!
//! ```text
//! aether_runtime_builder plan  --config <aether_app_config.json> [--mode M]
//! aether_runtime_builder entry --config <cfg> --src <runtime/src> --out <entry.ts> [--mode M]
//! aether_runtime_builder build --config <cfg> --src <runtime/src> --out <dir> [--mode M]
//!     [--esbuild <path>] [--scripts-base /_aether/scripts] [--all-lazy-chunks] [--no-minify]
//!     [--out-js <file>]
//! ```
//!
//! `plan` prints the resolved plan as JSON; `entry` writes the esbuild entry for
//! the plan's main runtime; `build` builds the runtime, its lazy chunks and the
//! sandbox runner into `--out` and writes `runtime.json` there (`--out-js` also
//! copies the main runtime to a file). `--mode` is `development` (the default)
//! or `production`. A misconfigured `web.plugins` exits 1 with every problem
//! listed.

use aether_runtime_plan::build::{build, BuildOptions};
use aether_runtime_plan::{entry_source, package_plugins, resolve_with_packages, Mode};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::ExitCode;

const SWITCHES: &[&str] = &["all-lazy-chunks", "no-minify", "quiet"];

struct Args {
    command: String,
    flags: BTreeMap<String, String>,
}

fn usage() -> String {
    "usage: aether_runtime_builder plan|entry|build --config <aether_app_config.json> \
     [--mode development|production] [--packages <native_views.json>] [--src <runtime/src>] [--out <file|dir>] \
     [--esbuild <path>] [--scripts-base <url>] [--all-lazy-chunks] [--no-minify] [--out-js <file>]"
        .to_string()
}

fn parse_args() -> Result<Args, String> {
    let mut it = std::env::args().skip(1);
    let command = it.next().ok_or_else(usage)?;
    let mut flags = BTreeMap::new();
    while let Some(a) = it.next() {
        let Some(name) = a.strip_prefix("--") else {
            return Err(format!("unexpected argument {a:?}\n{}", usage()));
        };
        let (k, v) = match name.split_once('=') {
            Some((k, v)) => (k.to_string(), v.to_string()),
            None if SWITCHES.contains(&name) => (name.to_string(), "true".to_string()),
            None => (name.to_string(), it.next().ok_or_else(|| format!("--{name} needs a value"))?),
        };
        flags.insert(k, v);
    }
    Ok(Args { command, flags })
}

fn esbuild_path(flag: Option<String>) -> PathBuf {
    flag.or_else(|| std::env::var("ESBUILD_BIN").ok())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("esbuild"))
}

fn run() -> Result<(), String> {
    let args = parse_args()?;
    let flag = |k: &str| args.flags.get(k).cloned();
    let need = |k: &str| flag(k).ok_or_else(|| format!("--{k} is required\n{}", usage()));
    let config_path = PathBuf::from(need("config")?);
    let mode = match flag("mode") {
        None => Mode::Development,
        Some(m) => Mode::parse(&m).ok_or_else(|| {
            format!("--mode: unknown mode {m:?} (expected development or production)")
        })?,
    };
    let text = std::fs::read_to_string(&config_path)
        .map_err(|e| format!("cannot read {}: {e}", config_path.display()))?;
    let config: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| format!("{} is not valid JSON: {e}", config_path.display()))?;
    let packages = match flag("packages") {
        None => Default::default(),
        Some(path) => {
            let text =
                std::fs::read_to_string(&path).map_err(|e| format!("cannot read {path}: {e}"))?;
            package_plugins(
                &serde_json::from_str(&text)
                    .map_err(|e| format!("{path} is not valid JSON: {e}"))?,
            )
        }
    };
    let plan = resolve_with_packages(&config, mode, &config_path.display().to_string(), &packages)
        .map_err(|e| e.to_string())?;
    for warning in &plan.warnings {
        eprintln!("⚠️  [Aether runtime] {warning}");
    }
    let abs = |p: PathBuf| std::path::absolute(&p).unwrap_or(p);
    match args.command.as_str() {
        "plan" => {
            println!("{}", serde_json::to_string_pretty(&plan).map_err(|e| e.to_string())?);
            Ok(())
        }
        "entry" => {
            let src = abs(PathBuf::from(need("src")?));
            let out = abs(PathBuf::from(need("out")?));
            let entry_dir = out.parent().map(PathBuf::from).unwrap_or_default();
            std::fs::create_dir_all(&entry_dir).map_err(|e| e.to_string())?;
            std::fs::write(&out, entry_source(&plan, &src, &entry_dir))
                .map_err(|e| format!("cannot write {}: {e}", out.display()))
        }
        "build" => {
            let opts = BuildOptions {
                esbuild: esbuild_path(flag("esbuild")),
                runtime_src: abs(PathBuf::from(need("src")?)),
                out_dir: abs(PathBuf::from(need("out")?)),
                scripts_base: flag("scripts-base")
                    .unwrap_or_else(|| "/_aether/scripts".to_string()),
                all_lazy_chunks: flag("all-lazy-chunks").is_some(),
                minify: flag("no-minify").is_none(),
            };
            let built = build(&plan, &opts)?;
            if let Some(out_js) = flag("out-js") {
                std::fs::copy(opts.out_dir.join(&built.runtime.file), &out_js)
                    .map_err(|e| format!("cannot write {out_js}: {e}"))?;
            }
            if flag("quiet").is_none() {
                let size = match built.runtime.gz_bytes {
                    Some(gz) => format!("{} bytes, {gz} gzipped", built.runtime.bytes),
                    None => format!("{} bytes", built.runtime.bytes),
                };
                eprintln!(
                    "✨ [Aether runtime] {} ({}): {size}; bundled [{}]; lazy [{}]",
                    built.runtime.file,
                    mode.as_str(),
                    built.bundled.join(", "),
                    built.chunks.keys().cloned().collect::<Vec<_>>().join(", ")
                );
                for (name, why) in &built.auto_added {
                    eprintln!("   + {name}: {why}");
                }
            }
            Ok(())
        }
        other => Err(format!("unknown command {other:?}\n{}", usage())),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("❌ {e}");
            ExitCode::FAILURE
        }
    }
}
