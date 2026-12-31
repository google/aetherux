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

//! The app's own web runtime: built from its `aether_app_config.json`
//! (`aether_runtime_plan`), or copied from a directory Bazel built
//! (`--runtime-dir`), into `dist/<sdk_dir>/` with its `runtime.json`.

use aether_runtime_plan::build::{build, BuildOptions, BuiltRuntime, RUNTIME_MANIFEST};
use aether_runtime_plan::Plan;
use std::fs;
use std::path::{Path, PathBuf};

/// Where the app's runtime comes from.
#[derive(Clone, Debug, Default)]
pub(super) struct RuntimeSource {
    /// `--runtime-dir`: a directory `aether_runtime_builder build` wrote.
    pub(super) prebuilt_dir: Option<PathBuf>,
    /// `--esbuild` (or `$ESBUILD_BIN`).
    pub(super) esbuild: Option<PathBuf>,
    /// `--runtime-src` (or `$AETHER_RUNTIME_SRC`): `client/web/runtime/src`.
    pub(super) runtime_src: Option<PathBuf>,
}

impl RuntimeSource {
    /// The runtime sources: the flag, `$AETHER_RUNTIME_SRC`, `$AETHER_ROOT`'s,
    /// or the nearest `client/web/runtime/src` above `start`.
    fn runtime_src(&self, start: &Path) -> Option<PathBuf> {
        if let Some(p) = &self.runtime_src {
            return Some(p.clone());
        }
        if let Ok(p) = std::env::var("AETHER_RUNTIME_SRC") {
            return Some(PathBuf::from(p));
        }
        let rel = Path::new("client/web/runtime/src");
        if let Ok(root) = std::env::var("AETHER_ROOT") {
            let p = Path::new(&root).join(rel);
            if p.join("aether.ts").is_file() {
                return Some(p);
            }
        }
        let start = std::path::absolute(start).unwrap_or_else(|_| start.to_path_buf());
        let cwd = std::env::current_dir().unwrap_or_default();
        for base in [start.as_path(), cwd.as_path()] {
            for dir in base.ancestors() {
                if dir.join(rel).join("aether.ts").is_file() {
                    return Some(dir.join(rel));
                }
            }
        }
        None
    }

    fn esbuild(&self) -> PathBuf {
        self.esbuild
            .clone()
            .or_else(|| std::env::var("ESBUILD_BIN").ok().map(PathBuf::from))
            .or_else(|| std::env::var("ESBUILD_PATH").ok().map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("esbuild"))
    }
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let path = entry.path();
        let target = to.join(entry.file_name());
        if path.is_dir() {
            copy_tree(&path, &target)?;
        } else {
            let _ = fs::remove_file(&target);
            fs::copy(&path, &target)?;
            // Bazel outputs are read-only; the dist copy must stay writable.
            let mut perms = fs::metadata(&target)?.permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            perms.set_readonly(false);
            fs::set_permissions(&target, perms)?;
        }
    }
    Ok(())
}

/// Puts the app's runtime in `dist/<sdk_dir_rel>/` and returns what it is.
pub(super) fn provide_app_runtime(
    plan: &Plan,
    src_root: &Path,
    dist_path: &Path,
    sdk_dir_rel: &str,
    source: &RuntimeSource,
) -> Result<BuiltRuntime, String> {
    let out_dir = dist_path.join(sdk_dir_rel);
    let scripts_base = format!("/{}", sdk_dir_rel.trim_matches('/'));
    if let Some(dir) = &source.prebuilt_dir {
        let built = BuiltRuntime::read(dir)?;
        // The prebuilt runtime must be this app's, for this build's mode.
        if built.mode != plan.mode || built.bundled != plan.bundled {
            return Err(format!(
                "--runtime-dir {} holds a {} runtime bundling {:?}, but this {} build of the app \
                 resolves to {:?}; rebuild it from the same aether_app_config.json",
                dir.display(),
                built.mode.as_str(),
                built.bundled,
                plan.mode.as_str(),
                plan.bundled
            ));
        }
        if built.require_isolated_sandbox != plan.require_isolated_sandbox {
            return Err(format!(
                "--runtime-dir {} was built with sandbox.require_isolated {}, but the app sets it \
                 to {}; rebuild it from the same aether_app_config.json",
                dir.display(),
                built.require_isolated_sandbox,
                plan.require_isolated_sandbox
            ));
        }
        if built.scripts_base != scripts_base {
            return Err(format!(
                "--runtime-dir {} was built for {}, but the app serves its scripts at {scripts_base}",
                dir.display(),
                built.scripts_base
            ));
        }
        copy_tree(dir, &out_dir)
            .map_err(|e| format!("cannot copy the runtime into {}: {e}", out_dir.display()))?;
        return Ok(built);
    }
    let runtime_src = source.runtime_src(src_root).ok_or_else(|| {
        "cannot find the web runtime's sources (client/web/runtime/src) to build the app's \
         runtime: pass --runtime-src <dir> or set $AETHER_RUNTIME_SRC"
            .to_string()
    })?;
    let opts = BuildOptions {
        esbuild: source.esbuild(),
        runtime_src,
        out_dir: out_dir.clone(),
        scripts_base,
        all_lazy_chunks: false,
        minify: true,
    };
    let built = build(plan, &opts)?;
    debug_assert!(out_dir.join(RUNTIME_MANIFEST).is_file());
    Ok(built)
}
