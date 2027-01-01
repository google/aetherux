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

//! `aether_fit`: tunes an Aether TSX component's numeric style values so its
//! render matches design mocks.
//!
//! Renders the component at each mock's size, scores it with the eval
//! harness's shift-tolerant pixel similarity (the worst mock counts), and
//! runs the `aether_fit` search over its literal font sizes, line heights,
//! spacing, sizes and radii. Writes the fitted file back (keeping a `.bak`)
//! unless `--dry-run`; with `--watch`, refits every time the file is saved.
//!
//! With `--audit`, the score also counts the layout violations the eval gates on
//! (AE6101-AE6104, AE6202) at the mock's size, or at `--viewport WxH` when there is
//! no mock: a Prompt-to-Code component is fit to lay out cleanly, and a design to
//! match its mocks without overflowing or overlapping.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use aether_compiler::{
    compile_screen, preload_dependencies, CompileOptions, CompilerProfile, DiagnosticSink,
    MemoryFileResolver, Source, Trust,
};
use aether_fit::{
    calibrated_font_sizes, compile_kotlin_with_profile, find_params, fit, fit_guided,
    infer_mock_density, is_dart_source, is_kotlin_source, is_swift_source, pixel, FitOptions, Stop,
};
use aether_flutter_compiler::diag::{DartCompilerProfile, DartDiagnosticSink};
use aether_flutter_compiler::{compile_dart_str, DartCompileOptions};
use aether_render_lib::{
    audit_layout_penalty as audit_penalty, audit_pb_bytes, audit_violation_dp as violation_dp,
    parse_icon_set_spec, AuditOptions, AuditViewportProfile, IconSet, RenderOptions,
    RenderPlatform, RenderSession, AUDIT_CLEAN_SCORE, AUDIT_GATED_LAYOUT_CODES as GATED_CODES,
};
use aether_swift_compiler::diag::{SwiftCompilerProfile, SwiftDiagnosticSink};
use aether_swift_compiler::{compile_swift_str, SwiftCompileOptions};
use image::{Rgba, RgbaImage};

const USAGE: &str = "\
Usage: aether_fit --input Component.kt|Component.swift|Component.tsx|Component.dart --golden mock.png [--golden state2.png ...]
                  [--density 1.5] [--assets-dir DIR] [--state JSON] [--profile parity|strict|permissive]
                  [--calibration inspect/CALIBRATION.md] [--target 92] [--margin 1.5]
                  [--max-renders 120] [--max-seconds 20] [--dry-run] [--watch]
                  [--audit [--viewport WxH]] [--platform auto|android|ios|web]
                  [--icon-set material|sfsymbols] [--standalone]
                  [--renderer playwright|swiftui|paparazzi|flutter
                     [--native-project DIR] [--native-module NAME] [--native-entry NAME]]
                  [--render-cmd 'CMD {source_file} {out_png} {width_px} {height_px}']
                  [--native-only] [--native-max-renders 25] [--render-timeout 120]

Tunes literal font sizes, line heights, spacing, sizes and corner radii in the
component (never structure, text, colours or logic) so its render matches the
mocks. Each mock is rendered at its own pixel size / density; the worst mock's
similarity is the score. Writes the result back (original kept as <file>.bak)
unless --dry-run. --watch refits whenever the file changes.

--audit also scores layout violations (overflow, clipping, overlap, collapsed
views, overlapping tap targets) at the mock's size; with no --golden it fits
only those, at --viewport WxH (dp).

--platform defaults to android (Material controls and icons); `auto` picks the
input's own platform (.swift -> ios with SF Symbols, .tsx/.jsx -> web).

--standalone fits stock Compose/SwiftUI/Flutter/React code that will run
without Aether: font sizes stay on whole points (or --calibration sizes), the
default --target is 90 (polishing up to 95.5% while budget remains), unbundled
native icons render as placeholders, and Aether-only constructs are reported
(AE2119) before fitting.

--renderer scores candidates with the platform's own renderer: playwright
(React in Chromium), swiftui (ImageRenderer, macOS + Xcode), paparazzi (Compose
on the JVM; --native-project is the Gradle root, --native-module the module
with the Paparazzi plugin, default app) or flutter (flutter test;
--native-project is the Flutter package). --native-entry names the view,
composable or widget when it is not the file's first. `aether doctor` lists
which renderers it finds. --render-cmd runs your own render command instead
(see the adapters in lib/harnesses or tools/fit/harnesses/). The command gets {source_file} (the candidate, same file name), {original_file},
{out_png} (write the PNG here), {width_px}, {height_px}, {width_dp},
{height_dp} and {density}, also as AETHER_* environment variables. When Aether
compiles the file, a coarse pass on Aether's renderer runs first and the
native pass polishes within --native-max-renders; --native-only skips the
coarse pass (and works on files Aether cannot compile).";

struct Args {
    input: PathBuf,
    goldens: Vec<PathBuf>,
    density: f32,
    density_explicit: bool,
    assets_dir: Option<PathBuf>,
    state: Option<String>,
    profile: CompilerProfile,
    platform: RenderPlatform,
    icon_set: IconSet,
    calibration: Option<PathBuf>,
    opts: FitOptions,
    dry_run: bool,
    watch: bool,
    /// `--audit`: score layout violations too.
    audit: bool,
    /// `--viewport WxH`, in dp: where `--audit` lays out a component without mocks.
    viewport: Option<(f32, f32)>,
    /// `--standalone`: the component is stock platform code (see USAGE).
    standalone: bool,
    /// `--render-cmd`: score candidates with a native renderer (also set by `--renderer`).
    render_cmd: Option<String>,
    /// Environment for the render command (`--renderer`'s project, module and entry).
    render_env: Vec<(String, String)>,
    /// `--renderer`: a named native renderer.
    renderer: Option<String>,
    /// `--native-project`, `--native-module`, `--native-entry`: what `--renderer` renders in.
    native: aether_fit::presets::PresetOptions,
    /// `--native-only`: skip the coarse Aether pass before `--render-cmd`.
    native_only: bool,
    /// `--native-max-renders`: the native pass's render budget.
    native_max_renders: usize,
    /// `--render-timeout`, in seconds, per native render.
    render_timeout: Duration,
}

fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut a = Args {
        input: PathBuf::new(),
        goldens: Vec::new(),
        density: 1.5,
        density_explicit: false,
        assets_dir: None,
        state: None,
        profile: CompilerProfile::Parity,
        platform: RenderPlatform::Android,
        icon_set: IconSet::Material,
        calibration: None,
        opts: FitOptions::default(),
        dry_run: false,
        watch: false,
        audit: false,
        viewport: None,
        standalone: false,
        render_cmd: None,
        render_env: Vec::new(),
        renderer: None,
        native: aether_fit::presets::PresetOptions::default(),
        native_only: false,
        native_max_renders: DEFAULT_NATIVE_MAX_RENDERS,
        render_timeout: Duration::from_secs(120),
    };
    let mut target_given = false;
    let mut margin_given = false;
    let mut platform_spec: Option<String> = None;
    let mut icon_set_override: Option<IconSet> = None;
    let mut i = 1;
    let value = |i: usize| -> Result<&str, String> {
        args.get(i + 1).map(String::as_str).ok_or_else(|| format!("{} needs a value", args[i]))
    };
    let number = |i: usize| -> Result<f64, String> {
        value(i)?.parse::<f64>().map_err(|_| format!("{} needs a number", args[i]))
    };
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => return Err(USAGE.to_string()),
            "--input" | "-i" => a.input = PathBuf::from(value(i)?),
            "--golden" => a.goldens.push(PathBuf::from(value(i)?)),
            "--density" => {
                a.density = number(i)? as f32;
                a.density_explicit = true;
            }
            "--assets-dir" => a.assets_dir = Some(PathBuf::from(value(i)?)),
            "--state" => a.state = Some(value(i)?.to_string()),
            "--profile" => {
                let p_str = value(i)?;
                a.profile = CompilerProfile::from_str_opt(p_str)
                    .ok_or_else(|| format!("Unknown --profile value: {p_str}\n\n{USAGE}"))?;
            }
            "--platform" => {
                platform_spec = Some(value(i)?.to_string());
            }
            "--icon-set" => {
                let raw = value(i)?;
                icon_set_override =
                    Some(parse_icon_set_spec(raw).map_err(|e| format!("{e}\n\n{USAGE}"))?);
            }
            "--calibration" => a.calibration = Some(PathBuf::from(value(i)?)),
            "--target" => {
                a.opts.target = number(i)?;
                target_given = true;
            }
            "--margin" => {
                a.opts.margin = number(i)?;
                margin_given = true;
            }
            "--max-renders" => a.opts.max_renders = number(i)? as usize,
            "--max-seconds" => a.opts.max_time = Duration::from_secs_f64(number(i)?),
            "--dry-run" => {
                a.dry_run = true;
                i += 1;
                continue;
            }
            "--watch" => {
                a.watch = true;
                i += 1;
                continue;
            }
            "--audit" => {
                a.audit = true;
                i += 1;
                continue;
            }
            "--standalone" => {
                a.standalone = true;
                i += 1;
                continue;
            }
            "--native-only" => {
                a.native_only = true;
                i += 1;
                continue;
            }
            "--render-cmd" => a.render_cmd = Some(value(i)?.to_string()),
            "--renderer" => a.renderer = Some(value(i)?.to_string()),
            "--native-project" => a.native.project = Some(PathBuf::from(value(i)?)),
            "--native-module" => a.native.module = Some(value(i)?.to_string()),
            "--native-entry" => a.native.entry = Some(value(i)?.to_string()),
            "--native-max-renders" => a.native_max_renders = number(i)?.max(1.0) as usize,
            "--render-timeout" => {
                a.render_timeout = Duration::from_secs_f64(number(i)?.max(0.1));
            }
            "--viewport" => {
                let v = value(i)?;
                let (w, h) = v
                    .split_once(['x', 'X'])
                    .and_then(|(w, h)| {
                        Some((w.trim().parse::<f32>().ok()?, h.trim().parse::<f32>().ok()?))
                    })
                    .filter(|(w, h)| *w > 0.0 && *h > 0.0)
                    .ok_or_else(|| format!("--viewport takes WxH in dp, not {v}"))?;
                a.viewport = Some((w, h));
            }
            other => return Err(format!("Unknown argument: {other}\n\n{USAGE}")),
        }
        i += 2;
    }
    if a.input.as_os_str().is_empty() {
        return Err(format!("--input is required\n\n{USAGE}"));
    }
    if let Some(ref spec) = platform_spec {
        let ext = a.input.extension().and_then(|e| e.to_str());
        let (plat, icons) =
            RenderPlatform::parse_spec(spec, ext).map_err(|e| format!("{e}\n\n{USAGE}"))?;
        a.platform = plat;
        a.icon_set = icons;
    }
    if let Some(icons) = icon_set_override {
        a.icon_set = icons;
    }
    if let Some(name) = a.renderer.clone() {
        if a.render_cmd.is_some() {
            return Err(format!("use --renderer or --render-cmd, not both\n\n{USAGE}"));
        }
        let preset = aether_fit::presets::find_preset(&name).ok_or_else(|| {
            format!(
                "unknown --renderer {name} (use {})\n\n{USAGE}",
                aether_fit::presets::preset_names()
            )
        })?;
        let ext = a.input.extension().and_then(|e| e.to_str()).unwrap_or("");
        let cmd = aether_fit::presets::preset_command(
            preset,
            aether_fit::presets::harness_dir().as_deref(),
            ext,
            &a.native,
        )?;
        a.render_cmd = Some(cmd.template);
        a.render_env = cmd.env;
    } else if a.native.project.is_some() || a.native.module.is_some() || a.native.entry.is_some() {
        return Err(format!(
            "--native-project, --native-module and --native-entry need --renderer\n\n{USAGE}"
        ));
    }
    if a.render_cmd.is_some() && a.goldens.is_empty() {
        return Err(format!(
            "--renderer / --render-cmd needs at least one --golden to compare with\n\n{USAGE}"
        ));
    }
    if a.native_only && a.render_cmd.is_none() {
        return Err(format!("--native-only needs --renderer or --render-cmd\n\n{USAGE}"));
    }
    if a.goldens.is_empty() && !(a.audit && a.viewport.is_some()) {
        return Err(format!(
            "at least one --golden, or --audit with --viewport, is required\n\n{USAGE}"
        ));
    }
    if a.goldens.is_empty() {
        // Nothing to match: the score is the layout alone, and clean is the goal.
        a.opts.target = AUDIT_CLEAN_SCORE;
        a.opts.margin = 0.0;
    } else if a.standalone && !target_given {
        a.opts.target = STANDALONE_TARGET;
        a.opts.margin = if margin_given { a.opts.margin } else { 5.5 };
    } else if !target_given && !margin_given {
        // Large solid backgrounds can clear 93.5% while titles and bars are still several sp/dp
        // off; keep polishing until 96.5% when budget remains.
        a.opts.margin = 4.5;
    }
    a.opts.integer_font_sizes = a.standalone;
    if !(a.density.is_finite() && a.density > 0.0) {
        return Err("--density must be positive".to_string());
    }
    Ok(a)
}

/// The native pass's default render budget: each native render costs 0.1–1 s.
const DEFAULT_NATIVE_MAX_RENDERS: usize = 25;

/// The coarse Aether pass stops this far below the target and leaves the rest to the native
/// renderer, whose text metrics are the real ones.
const COARSE_TARGET_SLACK: f64 = 2.0;

/// The default `--standalone` target against mocks: the last points depend on native text
/// metrics Aether's renderer only approximates.
const STANDALONE_TARGET: f64 = 90.0;

/// Compiles and renders candidate sources against the mocks.
struct Scorer {
    input: PathBuf,
    resolve_dir: Option<PathBuf>,
    vfs: std::collections::HashMap<PathBuf, String>,
    /// The app config's `compiler.component_libraries`.
    libraries: Vec<String>,
    goldens: Vec<RgbaImage>,
    density: f32,
    assets_dir: Option<PathBuf>,
    state: Option<String>,
    profile: CompilerProfile,
    platform: RenderPlatform,
    icon_set: IconSet,
    /// Where `--audit` lays the component out, or `None` without `--audit`.
    audit_viewport: Option<AuditViewportProfile>,
    standalone: bool,
    /// `--render-cmd`.
    render_cmd: Option<aether_fit::native::RenderCommand>,
}

impl Scorer {
    fn new(a: &Args) -> Result<Self, String> {
        let goldens = a
            .goldens
            .iter()
            .map(|p| {
                image::open(p)
                    .map(|img| img.to_rgba8())
                    .map_err(|e| format!("cannot read mock {}: {e}", p.display()))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let resolve_dir = a.input.parent().map(Path::to_path_buf).and_then(|parent| {
            if parent.join("styles/global.css").is_file() {
                return Some(parent);
            }
            if let Some(gp) = parent.parent() {
                if gp.join("styles/global.css").is_file() {
                    return Some(gp.to_path_buf());
                }
            }
            Some(parent)
        });
        let ext = a.input.extension().and_then(|e| e.to_str());
        let is_non_tsx = matches!(ext, Some("kt" | "swift" | "dart"));
        let libraries = aether_compiler::component_libraries_from_app_config(
            resolve_dir.as_deref().unwrap_or(&a.input),
        );
        let vfs = if is_non_tsx {
            std::collections::HashMap::new()
        } else {
            let mut files = aether_compiler::preload_component_libraries(
                &libraries,
                &a.input,
                resolve_dir.as_deref(),
            );
            match preload_dependencies(&a.input, resolve_dir.as_deref()) {
                Ok(deps) => files.extend(deps),
                // A native renderer can score a file whose imports Aether cannot resolve.
                Err(_) if a.render_cmd.is_some() => {}
                Err(e) => return Err(e),
            }
            files
        };
        let state = a.state.clone().or_else(|| {
            let mock_path = a.input.with_extension("mock.json");
            std::fs::read_to_string(&mock_path).ok().filter(|s| !s.trim().is_empty())
        });
        let audit_viewport = a.audit.then(|| {
            let (width_dp, height_dp) = a.viewport.unwrap_or_else(|| {
                goldens.first().map_or((390.0, 844.0), |g| {
                    (g.width() as f32 / a.density, g.height() as f32 / a.density)
                })
            });
            AuditViewportProfile {
                name: format!("{}x{}", width_dp.round(), height_dp.round()),
                width_dp,
                height_dp,
                density: a.density,
                font_scale: 1.0,
                is_rtl: false,
                dark: false,
            }
        });
        let assets_dir = a
            .assets_dir
            .clone()
            .or_else(|| {
                resolve_dir
                    .as_ref()
                    .filter(|rd| rd.join("images").is_dir() || rd.join("resources").is_dir())
                    .cloned()
            })
            .or_else(|| a.input.parent().map(Path::to_path_buf));
        Ok(Self {
            audit_viewport,
            input: a.input.clone(),
            resolve_dir,
            vfs,
            libraries,
            goldens,
            density: a.density,
            assets_dir,
            state,
            profile: a.profile,
            platform: a.platform,
            icon_set: a.icon_set,
            standalone: a.standalone,
            render_cmd: a.render_cmd.as_ref().map(|t| aether_fit::native::RenderCommand {
                timeout: a.render_timeout,
                env: a.render_env.clone(),
                ..aether_fit::native::RenderCommand::new(t.clone())
            }),
        })
    }

    fn compile(&self, src: &str) -> Result<Vec<u8>, String> {
        let initial_state: Option<serde_json::Value> = self
            .state
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .and_then(|s| serde_json::from_str(s).ok());
        let ext = self.input.extension().and_then(|e| e.to_str());
        if ext == Some("kt") || is_kotlin_source(src) {
            use aether_compose_compiler::diag::{ComposeCompilerProfile, ComposeDiagnosticSink};
            use aether_compose_compiler::{compile_compose_str, ComposeCompileOptions};
            let kt_profile = match self.profile {
                CompilerProfile::Permissive => ComposeCompilerProfile::Permissive,
                CompilerProfile::Parity => ComposeCompilerProfile::Parity,
                CompilerProfile::Strict => ComposeCompilerProfile::Strict,
            };
            let opts = ComposeCompileOptions {
                profile: kt_profile,
                scripting: true,
                resolve_dir: self.resolve_dir.clone(),
                initial_state,
                ..Default::default()
            };
            let mut sink = ComposeDiagnosticSink::new();
            return compile_compose_str(src, &self.input, &opts, &mut sink)
                .map_err(|e| format!("{e}\n{}", sink.to_text()));
        }
        if ext == Some("swift") || is_swift_source(src) {
            let swift_profile = match self.profile {
                CompilerProfile::Permissive => SwiftCompilerProfile::Permissive,
                CompilerProfile::Parity => SwiftCompilerProfile::Parity,
                CompilerProfile::Strict => SwiftCompilerProfile::Strict,
            };
            let opts = SwiftCompileOptions {
                profile: swift_profile,
                scripting: true,
                resolve_dir: self.resolve_dir.clone(),
                initial_state,
                ..Default::default()
            };
            let mut sink = SwiftDiagnosticSink::new();
            return compile_swift_str(src, &self.input, &opts, &mut sink)
                .map_err(|e| format!("{e}\n{}", sink.to_text()));
        }
        if ext == Some("dart") || is_dart_source(src) {
            let dart_profile = match self.profile {
                CompilerProfile::Permissive => DartCompilerProfile::Permissive,
                CompilerProfile::Parity => DartCompilerProfile::Parity,
                CompilerProfile::Strict => DartCompilerProfile::Strict,
            };
            let opts = DartCompileOptions {
                profile: dart_profile,
                scripting: true,
                resolve_dir: self.resolve_dir.clone(),
                initial_state,
                ..Default::default()
            };
            let mut sink = DartDiagnosticSink::new();
            return compile_dart_str(src, &self.input, &opts, &mut sink)
                .map_err(|e| format!("{e}\n{}", sink.to_text()));
        }
        let mut files = self.vfs.clone();
        if let Ok(canon) = self.input.canonicalize() {
            files.insert(canon, src.to_string());
        }
        files.insert(self.input.clone(), src.to_string());
        let resolver = MemoryFileResolver::new(files);
        let opts = CompileOptions {
            profile: self.profile,
            scripting: true,
            trust: Trust::Trusted,
            resolve_dir: self.resolve_dir.as_deref(),
            initial_state: initial_state.as_ref(),
            component_libraries: &self.libraries,
        };
        let mut sink = DiagnosticSink::new();
        compile_screen(Source::File { path: &self.input }, &resolver, &opts, &mut sink)
            .map(|c| c.bytes)
            .map_err(|e| format!("{e}\n{}", sink.to_text()))
    }

    fn render(&self, pb: &[u8], golden: &RgbaImage) -> Result<RgbaImage, String> {
        let (w_px, h_px) = golden.dimensions();
        let (w_dp, h_dp) = (w_px as f32 / self.density, h_px as f32 / self.density);
        let (wi, hi) = (w_dp.round() as i32, h_dp.round() as i32);
        let options = RenderOptions {
            width_dp: w_dp,
            height_dp: h_dp,
            density: self.density,
            font_scale: 1.0,
            is_rtl: false,
            dark: false,
            platform: self.platform,
            icon_set: self.icon_set,
            placeholder_unknown_icons: self.standalone,
            platform_style: None,
            background_argb: Some(0xFFFF_FFFF),
            assets_dir: self.assets_dir.clone(),
            initial_state_json: Some(self.state.clone().unwrap_or_else(|| {
                format!(r#"{{"sys.screenWidth":{wi},"sys.screenHeight":{hi}}}"#)
            })),
            ..RenderOptions::default()
        };
        let mut session = RenderSession::from_pb_bytes(pb, options)?;
        if !session.viewport.get_script_module().is_empty() {
            for (k, v) in [
                ("sys.viewportWidth", wi),
                ("sys.viewportHeight", hi),
                ("sys.screenWidth", wi),
                ("sys.screenHeight", hi),
            ] {
                session.store.set_state(k.to_string(), v.to_string());
            }
            session.resize(w_dp, h_dp);
            session.engine.run_state_derivation(session.viewport.clone());
        }
        let pixmap = session.render_pixmap()?;
        Ok(over_white(pixmap.width(), pixmap.height(), pixmap.data(), w_px, h_px))
    }

    /// The gated layout findings at the audit viewport, as `(code, message)`.
    fn audit(&self, pb: &[u8]) -> Result<Vec<(String, String)>, String> {
        let Some(vp) = &self.audit_viewport else { return Ok(Vec::new()) };
        let (wi, hi) = (vp.width_dp.round() as i32, vp.height_dp.round() as i32);
        let opts = AuditOptions {
            viewports: vec![vp.clone()],
            initial_state_json: Some(self.state.clone().unwrap_or_else(|| {
                format!(r#"{{"sys.screenWidth":{wi},"sys.screenHeight":{hi}}}"#)
            })),
            assets_dir: self.assets_dir.clone(),
            platform: self.platform,
            icon_set: self.icon_set,
            standalone: self.standalone,
            ..AuditOptions::standard_matrix()
        };
        let report = audit_pb_bytes(pb, &opts, None)?;
        Ok(report
            .diagnostics
            .into_iter()
            .filter(|d| GATED_CODES.contains(&d.code.as_str()))
            .map(|d| (d.code, d.message))
            .collect())
    }

    /// [`Self::score`] with the mocks compared against `--render-cmd` renders. The layout
    /// penalty (with `--audit`) still comes from Aether's audit when the candidate compiles.
    fn score_native(&self, src: &str) -> Result<f64, String> {
        let cmd = self.render_cmd.as_ref().ok_or("no --render-cmd")?;
        let mut worst = 100.0_f64;
        for golden in &self.goldens {
            let target = aether_fit::native::RenderTarget {
                width_px: golden.width(),
                height_px: golden.height(),
                density: self.density,
            };
            let img = cmd.render(src, &self.input, target)?;
            worst = worst.min(pixel::similarity_pct(&img, golden));
        }
        if self.audit_viewport.is_some() {
            if let Ok(pb) = self.compile(src) {
                worst -= audit_penalty(&self.audit(&pb)?, 3.0, 0.05);
            }
        }
        Ok(worst)
    }

    /// Groups goldens by `(width_px, height_px)` so each distinct viewport renders once per
    /// candidate. Same-size mocks (e.g. `initial.png` + interactive `step_1.png` without a step
    /// script) match against whichever state the static initial render represents (`max`), while
    /// distinct responsive viewports (`360x360` + `640x240`) combine via `0.5 * min + 0.5 * mean`.
    fn golden_buckets(&self) -> Vec<Vec<&RgbaImage>> {
        let mut buckets: Vec<Vec<&RgbaImage>> = Vec::new();
        for g in &self.goldens {
            let dims = g.dimensions();
            if let Some(b) = buckets.iter_mut().find(|b| b[0].dimensions() == dims) {
                b.push(g);
            } else {
                buckets.push(vec![g]);
            }
        }
        buckets
    }

    /// `(strict_score, guidance_score)` in percent, less the layout penalty with `--audit`.
    /// With no mocks both equal [`AUDIT_CLEAN_SCORE`] less the penalty.
    fn score_pair(&self, src: &str) -> Result<(f64, f64), String> {
        let pb = self.compile(src)?;
        let (mut strict, mut guidance) = if self.goldens.is_empty() {
            (AUDIT_CLEAN_SCORE, AUDIT_CLEAN_SCORE)
        } else {
            let buckets = self.golden_buckets();
            let mut strict_worst = 100.0_f64;
            let mut strict_sum = 0.0_f64;
            let mut guide_worst = 100.0_f64;
            let mut guide_sum = 0.0_f64;
            for bucket in &buckets {
                let rendered = self.render(&pb, bucket[0])?;
                let (bs, bg) = bucket
                    .iter()
                    .map(|g| pixel::similarity_and_guidance_pct(&rendered, g))
                    .fold((f64::NEG_INFINITY, f64::NEG_INFINITY), |(bs, bg), (s, g)| {
                        (bs.max(s), bg.max(g))
                    });
                strict_worst = strict_worst.min(bs);
                strict_sum += bs;
                guide_worst = guide_worst.min(bg);
                guide_sum += bg;
            }
            let n = buckets.len() as f64;
            let strict_mean = strict_sum / n;
            let guide_mean = guide_sum / n;
            (0.5 * strict_worst + 0.5 * strict_mean, 0.5 * guide_worst + 0.5 * guide_mean)
        };
        if self.audit_viewport.is_some() {
            let findings = self.audit(&pb)?;
            let penalty = if self.goldens.is_empty() {
                audit_penalty(&findings, 10.0, 0.25)
            } else {
                audit_penalty(&findings, 3.0, 0.05)
            };
            strict -= penalty;
            guidance -= penalty;
        }
        Ok((strict, guidance))
    }

    /// Strict similarity score (less the layout penalty with `--audit`).
    fn score(&self, src: &str) -> Result<f64, String> {
        self.score_pair(src).map(|(s, _)| s)
    }
}

/// A premultiplied RGBA pixmap composited over white, cropped or padded to
/// `w` x `h`.
fn over_white(pw: u32, ph: u32, data: &[u8], w: u32, h: u32) -> RgbaImage {
    let mut out = RgbaImage::from_pixel(w, h, Rgba([255, 255, 255, 255]));
    for y in 0..ph.min(h) {
        for x in 0..pw.min(w) {
            let idx = ((y * pw + x) * 4) as usize;
            let Some(px) = data.get(idx..idx + 4) else {
                continue;
            };
            let inv = 255 - px[3] as u16;
            out.put_pixel(
                x,
                y,
                Rgba([
                    (px[0] as u16 + inv).min(255) as u8,
                    (px[1] as u16 + inv).min(255) as u8,
                    (px[2] as u16 + inv).min(255) as u8,
                    255,
                ]),
            );
        }
    }
    out
}

fn fit_once(a: &Args) -> Result<(), String> {
    let src = std::fs::read_to_string(&a.input)
        .map_err(|e| format!("cannot read {}: {e}", a.input.display()))?;
    if a.standalone {
        let dialect = a
            .input
            .extension()
            .and_then(|e| e.to_str())
            .and_then(aether_fix::standalone::StandaloneDialect::from_hint);
        if let Some(d) = dialect {
            for v in aether_fix::standalone::standalone_violations(d, &src) {
                eprintln!(
                    "{}:{}:{} {} {} Fix: {}",
                    a.input.display(),
                    v.line,
                    v.column,
                    aether_fix::standalone::STANDALONE_CODE,
                    v.message,
                    v.suggestion
                );
            }
        }
    }
    let mut scorer = Scorer::new(a)?;
    let mut density_note = String::new();
    if !a.density_explicit && !a.goldens.is_empty() {
        let parsed_params = find_params(&src).unwrap_or_default();
        let g0 = &scorer.goldens[0];
        let (inferred, source) =
            infer_mock_density(&a.goldens[0], g0.width(), g0.height(), &parsed_params);
        scorer.density = inferred;
        if a.audit && a.viewport.is_none() {
            let (width_dp, height_dp) =
                (g0.width() as f32 / inferred, g0.height() as f32 / inferred);
            scorer.audit_viewport = Some(AuditViewportProfile {
                name: format!("{}x{}", width_dp.round(), height_dp.round()),
                width_dp,
                height_dp,
                density: inferred,
                font_scale: 1.0,
                is_rtl: false,
                dark: false,
            });
        }
        if source != "default" {
            density_note = format!(", density {inferred}x from {source}");
        }
    }
    let mut opts = a.opts.clone();
    if let Some(cal) = &a.calibration {
        let md = std::fs::read_to_string(cal)
            .map_err(|e| format!("cannot read {}: {e}", cal.display()))?;
        opts.snap_font_sizes = calibrated_font_sizes(&md);
    }
    let file = a.input.file_name().and_then(|n| n.to_str()).unwrap_or("component");
    let r = if a.render_cmd.is_some() {
        fit_with_native(a, &scorer, &src, &opts, file)?
    } else if scorer.goldens.is_empty() {
        opts.start_score = Some(scorer.score(&src)?);
        let mut score = |candidate: &str| scorer.score(candidate).ok();
        fit(&src, &mut score, &opts).map_err(|e| e.to_string())?
    } else {
        let mut eval = |candidate: &str| scorer.score_pair(candidate).ok();
        fit_guided(&src, &mut eval, &opts).map_err(|e| e.to_string())?
    };
    println!(
        "aether fit: {:.2}% -> {:.2}% in {} renders ({:.1}s, {} numeric style values considered{density_note})",
        r.start,
        r.best,
        r.renders,
        r.elapsed.as_secs_f64(),
        r.considered
    );
    for line in r.grouped_change_lines(file) {
        println!("  {line}");
    }
    if r.best < opts.target {
        println!(
            "Below {:.0}%{}: the remaining mismatch is not in the numbers (layout nesting, wrapping, missing or extra elements, text, colours or logic).",
            opts.target,
            if r.stop == Stop::Budget { " when the budget ran out" } else { "" }
        );
    }
    if r.changes.is_empty() {
        return Ok(());
    }
    if a.dry_run {
        println!("--dry-run: {file} left unchanged.");
        return Ok(());
    }
    let backup = PathBuf::from(format!("{}.bak", a.input.display()));
    std::fs::copy(&a.input, &backup).map_err(|e| format!("cannot back up: {e}"))?;
    std::fs::write(&a.input, &r.source).map_err(|e| format!("cannot write: {e}"))?;
    println!("Wrote {file} (original kept at {}).", backup.display());
    Ok(())
}

/// `--render-cmd`: a coarse pass on Aether's renderer when the file compiles (and not
/// `--native-only`), then a native pass within `--native-max-renders`.
fn fit_with_native(
    a: &Args,
    scorer: &Scorer,
    src: &str,
    opts: &FitOptions,
    file: &str,
) -> Result<aether_fit::FitResult, String> {
    let coarse_ok = !a.native_only && scorer.score(src).is_ok();
    let mut coarse_opts = opts.clone();
    coarse_opts.target = (opts.target - COARSE_TARGET_SLACK).max(0.0);
    coarse_opts.margin = 0.0;
    // The proxy's glyph widths are not the platform's: keep its typography moves whole.
    coarse_opts.integer_font_sizes = true;
    let mut fine_opts = opts.clone();
    fine_opts.max_renders = a.native_max_renders;
    fine_opts.integer_font_sizes = false;
    fine_opts.start_score = None;
    // Native renders take seconds each: say how far along the pass is.
    fine_opts.progress = Some(aether_fit::ProgressSink::new(|p: &aether_fit::FitProgress| {
        if p.best.is_finite() {
            eprintln!(
                "aether fit (native): {}/{} renders, best {:.1}%",
                p.renders, p.max_renders, p.best
            );
        }
    }));
    let mut coarse_score = |candidate: &str| scorer.score(candidate).ok();
    let mut native_failure: Option<String> = None;
    let mut fine_score = |candidate: &str| match scorer.score_native(candidate) {
        Ok(s) => Some(s),
        Err(e) => {
            native_failure.get_or_insert(e);
            None
        }
    };
    let coarse_arg: Option<(&mut dyn FnMut(&str) -> Option<f64>, &FitOptions)> =
        if coarse_ok { Some((&mut coarse_score, &coarse_opts)) } else { None };
    let r = aether_fit::fit_hybrid(src, coarse_arg, &mut fine_score, &fine_opts).map_err(|e| {
        match &native_failure {
            Some(why) => format!("{e}: {why}"),
            None => e.to_string(),
        }
    })?;
    if let Some(c) = &r.coarse {
        println!(
            "aether fit (coarse, Aether renderer): {:.2}% -> {:.2}% in {} renders ({:.1}s)",
            c.start,
            c.best,
            c.renders,
            c.elapsed.as_secs_f64()
        );
    } else if !a.native_only {
        println!(
            "aether fit: Aether cannot compile {file}; fitting with the native renderer only."
        );
    }
    println!(
        "aether fit (native, --render-cmd): {:.2}% -> {:.2}% in {} renders ({:.1}s); overall:",
        r.fine.start,
        r.fine.best,
        r.fine.renders,
        r.fine.elapsed.as_secs_f64()
    );
    Ok(r.combined)
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn run(args: &[String]) -> Result<(), String> {
    let a = parse_args(args)?;
    if let Some(preset) = a.renderer.as_deref().and_then(aether_fit::presets::find_preset) {
        aether_fit::presets::preflight(preset)?;
    }
    if !a.watch {
        return fit_once(&a);
    }
    println!("aether fit: watching {} (Ctrl-C to stop)", a.input.display());
    let mut seen = None;
    loop {
        let now = modified(&a.input);
        if now.is_some() && now != seen {
            if let Err(e) = fit_once(&a) {
                println!("aether fit: {e}");
            }
            // Our own write counts as seen.
            seen = modified(&a.input);
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

fn main() {
    main_with_args(std::env::args().collect());
}

/// The CLI with `args` (`args[0]` is the program name): also `aether_render fit ...`.
pub(crate) fn main_with_args(args: Vec<String>) {
    if args.iter().skip(1).any(|a| a == "--help" || a == "-h") {
        println!("{USAGE}");
        return;
    }
    // As `aether_render`: without the bundled fonts text measures with one system face, so the
    // fit would tune numbers against the wrong text sizes.
    if !aether_render_lib::hermetic_fonts_available()
        && !args.iter().any(|a| a == "--allow-system-fonts")
        && !aether_render_lib::system_fonts_allowed_by_env()
    {
        eprintln!("{}", aether_render_lib::fonts_missing_message("aether fit"));
        std::process::exit(2);
    }
    let args: Vec<String> = args.into_iter().filter(|a| a != "--allow-system-fonts").collect();
    let res = run(&args);
    if let Some(note) =
        aether_render_lib::missing_font_packs_note(&aether_render_lib::take_missing_font_packs())
    {
        eprintln!("{note}");
    }
    if let Err(e) = res {
        eprintln!("{e}");
        std::process::exit(2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        std::iter::once("aether_fit").chain(list.iter().copied()).map(String::from).collect()
    }

    #[test]
    fn standalone_caps_typography_and_target() {
        let a = parse_args(&args(&["--input", "A.swift", "--golden", "m.png", "--standalone"]))
            .expect("parses");
        assert!(a.standalone && a.opts.integer_font_sizes);
        assert_eq!((a.opts.target, a.opts.margin), (STANDALONE_TARGET, 5.5));
        let explicit = parse_args(&args(&[
            "--input",
            "A.swift",
            "--golden",
            "m.png",
            "--standalone",
            "--target",
            "95",
        ]))
        .expect("parses");
        assert_eq!(explicit.opts.target, 95.0);
        let plain =
            parse_args(&args(&["--input", "A.swift", "--golden", "m.png"])).expect("parses");
        assert!(!plain.standalone && !plain.opts.integer_font_sizes);
        assert_eq!(plain.opts.target, FitOptions::default().target);
    }

    #[test]
    fn parses_flags() {
        let a = parse_args(&args(&[
            "--input",
            "A.tsx",
            "--golden",
            "m1.png",
            "--golden",
            "m2.png",
            "--profile",
            "strict",
            "--target",
            "95",
            "--max-renders",
            "50",
            "--dry-run",
        ]))
        .expect("parses");
        assert_eq!(a.goldens.len(), 2);
        assert_eq!(a.profile, CompilerProfile::Strict);
        assert_eq!(a.opts.target, 95.0);
        assert_eq!(a.opts.max_renders, 50);
        assert!(a.dry_run && !a.watch);
        assert_eq!((a.platform, a.icon_set), (RenderPlatform::Android, IconSet::Material));
        let swift =
            parse_args(&args(&["--input", "A.swift", "--golden", "m.png", "--platform", "auto"]))
                .expect("parses");
        assert_eq!((swift.platform, swift.icon_set), (RenderPlatform::Ios, IconSet::SfSymbols));
        let web = parse_args(&args(&[
            "--input",
            "A.tsx",
            "--golden",
            "m.png",
            "--platform",
            "auto",
            "--icon-set",
            "sfsymbols",
        ]))
        .expect("parses");
        assert_eq!((web.platform, web.icon_set), (RenderPlatform::Web, IconSet::SfSymbols));
        assert!(parse_args(&args(&["--input", "A.tsx", "--golden", "m.png", "--platform", "tv"]))
            .is_err());
    }

    #[test]
    fn renderer_flags_expand_to_the_adapter() {
        let dir = std::env::temp_dir().join(format!("aether_fit_presets_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("mkdir");
        for p in aether_fit::presets::RENDERER_PRESETS {
            std::fs::write(dir.join(p.harness), "").expect("write");
        }
        std::env::set_var(aether_fit::presets::HARNESS_DIR_ENV, &dir);
        let a = parse_args(&args(&[
            "--input",
            "Card.dart",
            "--golden",
            "m.png",
            "--renderer",
            "flutter",
            "--native-project",
            dir.to_str().unwrap(),
            "--native-entry",
            "Card",
        ]))
        .expect("parses");
        assert!(a.render_cmd.as_deref().is_some_and(|c| c.contains("flutter_golden.sh")));
        assert!(a.render_env.iter().any(|(k, v)| k == "AETHER_FLUTTER_WIDGET" && v == "Card"));
        let both = parse_args(&args(&[
            "--input",
            "A.tsx",
            "--golden",
            "m.png",
            "--renderer",
            "web",
            "--render-cmd",
            "x",
        ]));
        assert!(both.is_err());
        let wrong =
            parse_args(&args(&["--input", "A.kt", "--golden", "m.png", "--renderer", "swiftui"]));
        assert!(wrong.is_err_and(|e| e.contains("paparazzi")));
        let unknown =
            parse_args(&args(&["--input", "A.kt", "--golden", "m.png", "--renderer", "x"]));
        assert!(unknown.is_err_and(|e| e.contains("unknown --renderer")));
        let stray =
            parse_args(&args(&["--input", "A.kt", "--golden", "m.png", "--native-entry", "A"]));
        assert!(stray.is_err());
    }

    #[test]
    fn render_cmd_flags_and_a_native_only_fit() {
        assert!(parse_args(&args(&["--input", "A.swift", "--render-cmd", "x"])).is_err());
        assert!(parse_args(&args(&["--input", "A.swift", "--golden", "m.png", "--native-only"]))
            .is_err());
        let a = parse_args(&args(&[
            "--input",
            "A.swift",
            "--golden",
            "m.png",
            "--render-cmd",
            "r {source_file} {out_png}",
            "--native-max-renders",
            "7",
            "--render-timeout",
            "3",
        ]))
        .expect("parses");
        assert_eq!(a.render_cmd.as_deref(), Some("r {source_file} {out_png}"));
        assert_eq!((a.native_max_renders, a.render_timeout), (7, Duration::from_secs(3)));

        // A stand-in native renderer that matches the mock once `width: 100`; the file need not
        // compile with Aether in --native-only mode.
        let dir =
            std::env::temp_dir().join(format!("aether_fit_native_cli_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("mkdir");
        let golden = RgbaImage::from_fn(20, 10, |x, _| {
            if x < 10 {
                Rgba([0, 0, 0, 255])
            } else {
                Rgba([255, 255, 255, 255])
            }
        });
        let mock = dir.join("mock.png");
        golden.save(&mock).expect("save");
        let blank = dir.join("blank.png");
        RgbaImage::from_pixel(20, 10, Rgba([255, 255, 255, 255])).save(&blank).expect("save");
        let input = dir.join("Box.tsx");
        std::fs::write(
            &input,
            "import { Missing } from './nowhere';\nexport default function Box() {\n  return <Missing style={{ width: 96 }} />;\n}\n",
        )
        .expect("write");
        let cmd = format!(
            "if grep -q 'width: 100' {{source_file}}; then cp '{}' {{out_png}}; else cp '{}' {{out_png}}; fi",
            mock.display(),
            blank.display()
        );
        let a = parse_args(&args(&[
            "--input",
            &input.display().to_string(),
            "--golden",
            &mock.display().to_string(),
            "--density",
            "1",
            "--render-cmd",
            &cmd,
            "--native-only",
            "--target",
            "100",
            "--margin",
            "0",
        ]))
        .expect("parses");
        fit_once(&a).expect("fits");
        let written = std::fs::read_to_string(&input).unwrap_or_default();
        assert!(written.contains("width: 100"), "{written}");
        assert!(dir.join("Box.tsx.bak").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn requires_input_and_golden() {
        main_with_args(args(&["--help"]));
        main_with_args(args(&["-h"]));
        assert!(parse_args(&args(&["--input", "A.tsx"])).is_err());
        assert!(parse_args(&args(&["--golden", "m.png"])).is_err());
        assert!(parse_args(&args(&["--input", "A.tsx", "--golden", "m.png", "--bogus"])).is_err());
        // `--audit` needs a mock or a viewport to lay the component out at.
        assert!(parse_args(&args(&["--input", "A.tsx", "--audit"])).is_err());
        assert!(parse_args(&args(&["--input", "A.tsx", "--audit", "--viewport", "40"])).is_err());
        let a = parse_args(&args(&["--input", "A.tsx", "--audit", "--viewport", "380x440"]))
            .expect("parses");
        assert!(a.audit && a.goldens.is_empty());
        assert_eq!(a.viewport, Some((380.0, 440.0)));
        assert_eq!((a.opts.target, a.opts.margin), (AUDIT_CLEAN_SCORE, 0.0));
    }

    #[test]
    fn layout_violations_score_by_count_and_distance() {
        assert_eq!(violation_dp("AE6102", "`Box` overflows the `380x440` viewport (380dp wide) by 129.0dp. Node rect: [1, 2] dp."), 129.0);
        assert_eq!(
            violation_dp(
                "AE6104",
                "`a` overlaps the sibling before it, `b`, by 420.0x6.0dp inside `Stack`"
            ),
            6.0
        );
        assert_eq!(violation_dp("AE6103", "is cut off horizontally by its container `c`, a `Stack` (column, 384x189dp), by 6.0dp x 0.0dp in viewport"), 6.0);
        assert_eq!(violation_dp("AE6101", "zero height"), 10.0);
        let findings = vec![
            ("AE6104".to_string(), "overlaps by 420.0x6.0dp inside".to_string()),
            ("AE6203".to_string(), "low contrast".to_string()),
        ];
        // AE6203 (contrast) is not gated: one finding, 6dp from clean.
        assert!((audit_penalty(&findings, 10.0, 0.25) - 11.5).abs() < 1e-9);
        assert_eq!(audit_penalty(&[], 10.0, 0.25), 0.0);
    }

    #[test]
    fn composites_over_white() {
        // A half-transparent premultiplied black pixel and a transparent one.
        let data = [0, 0, 0, 128, 0, 0, 0, 0];
        let img = over_white(2, 1, &data, 2, 1);
        assert_eq!(*img.get_pixel(0, 0), Rgba([127, 127, 127, 255]));
        assert_eq!(*img.get_pixel(1, 0), Rgba([255, 255, 255, 255]));
    }
}
