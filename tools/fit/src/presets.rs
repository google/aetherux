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

//! Named native renderers (`aether fit --renderer playwright`, MCP `renderer`): each expands to
//! one of the reference adapters in `tools/fit/harnesses/` (a release ships them in
//! `lib/harnesses/`), so neither a person nor an agent has to write a [`RenderCommand`]
//! template or know where the adapters live. [`preset_status`] reports whether a renderer's
//! toolchain is present (`aether doctor`, MCP `aether_doctor`).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::native::RenderCommand;

/// The environment variable naming the directory that holds the adapters.
pub const HARNESS_DIR_ENV: &str = "AETHER_HARNESS_DIR";

/// One named native renderer.
#[derive(Clone, Copy, Debug)]
pub struct RendererPreset {
    /// The `--renderer` name.
    pub name: &'static str,
    /// Other names it answers to.
    pub aliases: &'static [&'static str],
    /// The platform it renders, for messages.
    pub platform: &'static str,
    /// The source extensions it renders.
    pub extensions: &'static [&'static str],
    /// The adapter's file name in the harness directory.
    pub harness: &'static str,
    /// The program that runs the adapter.
    pub interpreter: &'static str,
    /// The variable naming the project (Gradle root, Flutter package) the adapter renders in.
    pub project_env: Option<&'static str>,
    /// The variable naming the Gradle module.
    pub module_env: Option<&'static str>,
    /// The variable naming the component to render (view, composable, widget).
    pub entry_env: Option<&'static str>,
    /// What the renderer needs, for messages.
    pub needs: &'static str,
}

/// The native renderers, one per platform.
pub const RENDERER_PRESETS: &[RendererPreset] = &[
    RendererPreset {
        name: "playwright",
        aliases: &["react", "web", "chromium"],
        platform: "React",
        extensions: &["tsx", "jsx"],
        harness: "web_playwright.mjs",
        interpreter: "node",
        project_env: None,
        module_env: None,
        entry_env: None,
        needs: "Node with `playwright` (and `npx playwright install chromium`), `esbuild`, `react` and `react-dom` resolvable from the project",
    },
    RendererPreset {
        name: "swiftui",
        aliases: &["swift", "imagerenderer"],
        platform: "SwiftUI",
        extensions: &["swift"],
        harness: "swiftui_render.sh",
        interpreter: "sh",
        project_env: None,
        module_env: None,
        entry_env: Some("AETHER_SWIFTUI_VIEW"),
        needs: "macOS 14+ with Xcode (`xcrun swiftc`)",
    },
    RendererPreset {
        name: "paparazzi",
        aliases: &["compose", "kotlin"],
        platform: "Jetpack Compose",
        extensions: &["kt"],
        harness: "compose_paparazzi.sh",
        interpreter: "sh",
        project_env: Some("AETHER_COMPOSE_PROJECT"),
        module_env: Some("AETHER_COMPOSE_MODULE"),
        entry_env: Some("AETHER_COMPOSE_FUNCTION"),
        needs: "a Gradle project (`nativeProject`, with ./gradlew) whose module (`nativeModule`, default `app`) applies the `app.cash.paparazzi` plugin, and a JDK",
    },
    RendererPreset {
        name: "flutter",
        aliases: &["dart", "flutter_test"],
        platform: "Flutter",
        extensions: &["dart"],
        harness: "flutter_golden.sh",
        interpreter: "sh",
        project_env: Some("AETHER_FLUTTER_PROJECT"),
        module_env: None,
        entry_env: Some("AETHER_FLUTTER_WIDGET"),
        needs: "the Flutter SDK and a Flutter package (`nativeProject`) with `flutter_test` in dev_dependencies",
    },
];

/// The preset called `name` (or one of its aliases), case-insensitively.
pub fn find_preset(name: &str) -> Option<&'static RendererPreset> {
    let name = name.trim().to_ascii_lowercase();
    RENDERER_PRESETS.iter().find(|p| p.name == name || p.aliases.contains(&name.as_str()))
}

/// The names `--renderer` accepts, for messages.
pub fn preset_names() -> String {
    RENDERER_PRESETS.iter().map(|p| p.name).collect::<Vec<_>>().join(", ")
}

/// Where the adapters are: `$AETHER_HARNESS_DIR`, then `lib/harnesses` next to the binary's
/// `bin/` (a release), then `tools/fit/harnesses` above the binary or the working directory (a
/// source checkout).
pub fn harness_dir() -> Option<PathBuf> {
    let has = |d: &Path| d.join(RENDERER_PRESETS[0].harness).is_file();
    if let Some(dir) = std::env::var_os(HARNESS_DIR_ENV).filter(|d| !d.is_empty()) {
        let dir = PathBuf::from(dir);
        if has(&dir) {
            return Some(dir);
        }
    }
    let mut starts = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        starts.extend(std::fs::canonicalize(&exe).ok());
        starts.push(exe);
    }
    for exe in &starts {
        if let Some(prefix) = exe.parent().and_then(Path::parent) {
            let dir = prefix.join("lib").join("harnesses");
            if has(&dir) {
                return Some(dir);
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        starts.push(cwd);
    }
    starts
        .iter()
        .flat_map(|s| s.ancestors())
        .map(|a| a.join("tools/fit/harnesses"))
        .find(|d| has(d))
}

/// What a preset renders in: the project, module and component, all optional.
#[derive(Clone, Debug, Default)]
pub struct PresetOptions {
    /// The Gradle root or Flutter package (`--native-project`, MCP `nativeProject`).
    pub project: Option<PathBuf>,
    /// The Gradle module (`--native-module`, MCP `nativeModule`).
    pub module: Option<String>,
    /// The component to render (`--native-entry`, MCP `nativeEntry`).
    pub entry: Option<String>,
}

/// The [`RenderCommand`] that runs `preset`'s adapter from `harness_dir` for a file with
/// extension `ext`. Fails, naming the fix, when the adapter is missing, the file is another
/// platform's, or a required project is not given.
pub fn preset_command(
    preset: &RendererPreset,
    harness_dir: Option<&Path>,
    ext: &str,
    opts: &PresetOptions,
) -> Result<RenderCommand, String> {
    let ext = ext.trim_start_matches('.').to_ascii_lowercase();
    if !preset.extensions.contains(&ext.as_str()) {
        let fits: Vec<&str> = RENDERER_PRESETS
            .iter()
            .filter(|p| p.extensions.contains(&ext.as_str()))
            .map(|p| p.name)
            .collect();
        return Err(format!(
            "renderer `{}` renders {} ({}), not .{ext} files{}",
            preset.name,
            preset.platform,
            preset.extensions.iter().map(|e| format!(".{e}")).collect::<Vec<_>>().join(", "),
            if fits.is_empty() {
                String::new()
            } else {
                format!("; use `{}`", fits.join("` or `"))
            }
        ));
    }
    let dir = harness_dir.ok_or_else(|| {
        format!(
            "the native render adapters were not found: set {HARNESS_DIR_ENV} to the directory \
             holding {} (a release has them in lib/harnesses)",
            preset.harness
        )
    })?;
    let script = dir.join(preset.harness);
    if !script.is_file() {
        return Err(format!("{} is missing; reinstall Aether", script.display()));
    }
    let mut env = Vec::new();
    if let Some(var) = preset.project_env {
        let project = opts.project.as_ref().ok_or_else(|| {
            format!(
                "renderer `{}` needs `nativeProject` (--native-project): {}",
                preset.name, preset.needs
            )
        })?;
        if !project.is_dir() {
            return Err(format!("nativeProject {} is not a directory", project.display()));
        }
        let project = std::fs::canonicalize(project).unwrap_or_else(|_| project.clone());
        env.push((var.to_string(), project.display().to_string()));
    }
    if let Some(var) = preset.module_env {
        // The adapter requires a module; `app` is the Android Studio default.
        env.push((var.to_string(), opts.module.clone().unwrap_or_else(|| "app".to_string())));
    }
    if let (Some(var), Some(entry)) = (preset.entry_env, opts.entry.as_ref()) {
        env.push((var.to_string(), entry.clone()));
    }
    let template = format!(
        "{} {} {{source_file}} {{out_png}} {{width_px}} {{height_px}} {{density}}",
        preset.interpreter,
        crate::native::shell_quote(&script.display().to_string())
    );
    Ok(RenderCommand { env, ..RenderCommand::new(template) })
}

/// The checks that certainly fail a fit with `preset` here (its interpreter is missing, or it
/// needs another OS), run before any rendering so the fit fails fast with the fix.
pub fn preflight(preset: &RendererPreset) -> Result<(), String> {
    if preset.name == "swiftui" && std::env::consts::OS != "macos" {
        return Err(format!("renderer `swiftui` needs macOS: {}", preset.needs));
    }
    if which(preset.interpreter).is_none() {
        return Err(format!(
            "renderer `{}` runs its adapter with `{}`, which is not on PATH: {}",
            preset.name, preset.interpreter, preset.needs
        ));
    }
    Ok(())
}

/// Whether a preset can run here.
#[derive(Clone, Debug)]
pub struct PresetStatus {
    pub name: &'static str,
    pub platform: &'static str,
    pub available: bool,
    /// What is missing, empty when available.
    pub problems: Vec<String>,
    pub needs: &'static str,
}

/// `program` on `PATH`.
pub fn which(program: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(program)).find(|p| is_executable(p))
}

fn is_executable(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        p.is_file() && p.metadata().is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        p.is_file()
    }
}

fn runs_ok(program: &str, args: &[&str], cwd: Option<&Path>) -> bool {
    let mut cmd = Command::new(program);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if let Some(dir) = cwd.filter(|d| d.is_dir()) {
        cmd.current_dir(dir);
    }
    cmd.status().is_ok_and(|s| s.success())
}

/// Checks `preset`'s toolchain without rendering: the adapter, its interpreter, and the
/// platform tools (Node packages resolvable from `opts.project` or the working directory,
/// `xcrun swiftc`, a Gradle wrapper and a JDK, the Flutter SDK).
pub fn preset_status(
    preset: &RendererPreset,
    harness_dir: Option<&Path>,
    opts: &PresetOptions,
) -> PresetStatus {
    let mut problems = Vec::new();
    match harness_dir.map(|d| d.join(preset.harness)) {
        Some(p) if p.is_file() => {}
        Some(p) => problems.push(format!("adapter {} missing", p.display())),
        None => problems.push(format!("adapter {} not found ({HARNESS_DIR_ENV})", preset.harness)),
    }
    if which(preset.interpreter).is_none() {
        problems.push(format!("`{}` not on PATH", preset.interpreter));
    }
    let project = opts.project.as_deref();
    match preset.name {
        "playwright" => {
            if which("node").is_some() {
                for pkg in ["playwright", "esbuild", "react", "react-dom"] {
                    let probe = format!("require.resolve('{pkg}')");
                    if !runs_ok("node", &["-e", &probe], project) {
                        problems.push(format!("Node package `{pkg}` not resolvable"));
                    }
                }
            }
        }
        "swiftui" => {
            if std::env::consts::OS != "macos" {
                problems.push("needs macOS".to_string());
            } else if !runs_ok("xcrun", &["--find", "swiftc"], None) {
                problems.push("`xcrun --find swiftc` failed (install Xcode)".to_string());
            }
        }
        "paparazzi" => {
            if which("java").is_none()
                && !std::env::var_os("JAVA_HOME")
                    .is_some_and(|h| Path::new(&h).join("bin/java").is_file())
            {
                problems.push("no JDK (`java` on PATH or JAVA_HOME)".to_string());
            }
            match project {
                Some(p) if !p.join("gradlew").is_file() => {
                    problems.push(format!("{} has no ./gradlew", p.display()))
                }
                Some(_) => {}
                None => problems.push("needs `nativeProject` (a Gradle root)".to_string()),
            }
        }
        "flutter" => {
            if which("flutter").is_none() {
                problems.push("`flutter` not on PATH".to_string());
            }
            match project {
                Some(p) if !p.join("pubspec.yaml").is_file() => {
                    problems.push(format!("{} has no pubspec.yaml", p.display()))
                }
                Some(_) => {}
                None => problems.push("needs `nativeProject` (a Flutter package)".to_string()),
            }
        }
        _ => {}
    }
    PresetStatus {
        name: preset.name,
        platform: preset.platform,
        available: problems.is_empty(),
        problems,
        needs: preset.needs,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("aether_presets_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn harnesses(name: &str) -> PathBuf {
        let d = temp(name);
        for p in RENDERER_PRESETS {
            std::fs::write(d.join(p.harness), "#!/bin/sh\n").unwrap();
        }
        d
    }

    #[test]
    fn finds_presets_by_name_and_alias() {
        assert_eq!(find_preset("Playwright").map(|p| p.name), Some("playwright"));
        assert_eq!(find_preset("react").map(|p| p.name), Some("playwright"));
        assert_eq!(find_preset("compose").map(|p| p.name), Some("paparazzi"));
        assert_eq!(find_preset(" swift ").map(|p| p.name), Some("swiftui"));
        assert!(find_preset("unity").is_none());
        assert_eq!(preset_names(), "playwright, swiftui, paparazzi, flutter");
    }

    #[test]
    fn builds_the_adapter_command_with_project_env() {
        let dir = harnesses("cmd");
        let project = temp("cmd_project");
        let opts = PresetOptions {
            project: Some(project.clone()),
            module: Some("ui".into()),
            entry: Some("Card".into()),
        };
        let cmd = preset_command(find_preset("compose").unwrap(), Some(&dir), "kt", &opts).unwrap();
        assert!(cmd.template.starts_with("sh "), "{}", cmd.template);
        assert!(cmd.template.contains("compose_paparazzi.sh"), "{}", cmd.template);
        assert!(cmd.template.ends_with("{source_file} {out_png} {width_px} {height_px} {density}"));
        let env: std::collections::HashMap<_, _> = cmd.env.into_iter().collect();
        assert_eq!(env.get("AETHER_COMPOSE_MODULE").map(String::as_str), Some("ui"));
        assert_eq!(env.get("AETHER_COMPOSE_FUNCTION").map(String::as_str), Some("Card"));
        assert!(env.contains_key("AETHER_COMPOSE_PROJECT"));
        let default_module = preset_command(
            find_preset("paparazzi").unwrap(),
            Some(&dir),
            "kt",
            &PresetOptions { project: Some(project.clone()), ..Default::default() },
        )
        .unwrap();
        assert!(default_module
            .env
            .contains(&("AETHER_COMPOSE_MODULE".to_string(), "app".to_string())));
        let web = preset_command(
            find_preset("web").unwrap(),
            Some(&dir),
            ".TSX",
            &PresetOptions::default(),
        )
        .unwrap();
        assert!(web.template.starts_with("node "), "{}", web.template);
        assert!(web.env.is_empty());
    }

    #[test]
    fn explains_what_is_wrong() {
        let dir = harnesses("errors");
        let none = PresetOptions::default();
        let wrong_ext =
            preset_command(find_preset("swiftui").unwrap(), Some(&dir), "kt", &none).unwrap_err();
        assert!(wrong_ext.contains("use `paparazzi`"), "{wrong_ext}");
        let no_project =
            preset_command(find_preset("flutter").unwrap(), Some(&dir), "dart", &none).unwrap_err();
        assert!(no_project.contains("nativeProject"), "{no_project}");
        let no_dir =
            preset_command(find_preset("playwright").unwrap(), None, "tsx", &none).unwrap_err();
        assert!(no_dir.contains(HARNESS_DIR_ENV), "{no_dir}");
        let status = preset_status(find_preset("paparazzi").unwrap(), Some(&dir), &none);
        assert!(!status.available);
        assert!(
            status.problems.iter().any(|p| p.contains("nativeProject")),
            "{:?}",
            status.problems
        );
    }

    #[test]
    fn a_harness_path_with_spaces_is_quoted() {
        let dir = temp("with space");
        std::fs::write(dir.join("swiftui_render.sh"), "").unwrap();
        let cmd = preset_command(
            find_preset("swiftui").unwrap(),
            Some(&dir),
            "swift",
            &PresetOptions::default(),
        )
        .unwrap();
        assert!(cmd.template.contains('\''), "{}", cmd.template);
    }
}
