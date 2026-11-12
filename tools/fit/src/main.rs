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

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use aether_compiler::{
    compile_screen, preload_dependencies, CompileOptions, CompilerProfile, DiagnosticSink,
    MemoryFileResolver, Source, Trust,
};
use aether_dart_compiler::diag::{DartCompilerProfile, DartDiagnosticSink};
use aether_dart_compiler::{compile_dart_str, DartCompileOptions};
use aether_fit::{
    calibrated_font_sizes, compile_kotlin_with_profile, fit, is_dart_source, is_kotlin_source,
    is_swift_source, pixel, FitOptions, Stop,
};
use aether_render_lib::{RenderOptions, RenderSession};
use aether_swift_compiler::diag::{SwiftCompilerProfile, SwiftDiagnosticSink};
use aether_swift_compiler::{compile_swift_str, SwiftCompileOptions};
use image::{Rgba, RgbaImage};

const USAGE: &str = "\
Usage: aether_fit --input Component.kt|Component.swift|Component.tsx|Component.dart --golden mock.png [--golden state2.png ...]
                  [--density 1.5] [--assets-dir DIR] [--state JSON] [--profile parity|strict|permissive]
                  [--calibration inspect/CALIBRATION.md] [--target 92] [--margin 1.5]
                  [--max-renders 120] [--max-seconds 20] [--dry-run] [--watch]

Tunes literal font sizes, line heights, spacing, sizes and corner radii in the
component (never structure, text, colours or logic) so its render matches the
mocks. Each mock is rendered at its own pixel size / density; the worst mock's
similarity is the score. Writes the result back (original kept as <file>.bak)
unless --dry-run. --watch refits whenever the file changes.";

struct Args {
    input: PathBuf,
    goldens: Vec<PathBuf>,
    density: f32,
    assets_dir: Option<PathBuf>,
    state: Option<String>,
    profile: CompilerProfile,
    calibration: Option<PathBuf>,
    opts: FitOptions,
    dry_run: bool,
    watch: bool,
}

fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut a = Args {
        input: PathBuf::new(),
        goldens: Vec::new(),
        density: 1.5,
        assets_dir: None,
        state: None,
        profile: CompilerProfile::Parity,
        calibration: None,
        opts: FitOptions::default(),
        dry_run: false,
        watch: false,
    };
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
            "--density" => a.density = number(i)? as f32,
            "--assets-dir" => a.assets_dir = Some(PathBuf::from(value(i)?)),
            "--state" => a.state = Some(value(i)?.to_string()),
            "--profile" => {
                let p_str = value(i)?;
                a.profile = CompilerProfile::from_str_opt(p_str)
                    .ok_or_else(|| format!("Unknown --profile value: {p_str}\n\n{USAGE}"))?;
            }
            "--calibration" => a.calibration = Some(PathBuf::from(value(i)?)),
            "--target" => a.opts.target = number(i)?,
            "--margin" => a.opts.margin = number(i)?,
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
            other => return Err(format!("Unknown argument: {other}\n\n{USAGE}")),
        }
        i += 2;
    }
    if a.input.as_os_str().is_empty() || a.goldens.is_empty() {
        return Err(format!("--input and at least one --golden are required\n\n{USAGE}"));
    }
    if !(a.density.is_finite() && a.density > 0.0) {
        return Err("--density must be positive".to_string());
    }
    Ok(a)
}

/// Compiles and renders candidate sources against the mocks.
struct Scorer {
    input: PathBuf,
    vfs: std::collections::HashMap<PathBuf, String>,
    /// The app config's `compiler.component_libraries`.
    libraries: Vec<String>,
    goldens: Vec<RgbaImage>,
    density: f32,
    assets_dir: Option<PathBuf>,
    state: Option<String>,
    profile: CompilerProfile,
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
        let ext = a.input.extension().and_then(|e| e.to_str());
        let is_non_tsx = matches!(ext, Some("kt" | "swift" | "dart"));
        let libraries = aether_compiler::component_libraries_from_app_config(&a.input);
        let vfs = if is_non_tsx {
            std::collections::HashMap::new()
        } else {
            let mut files = aether_compiler::preload_component_libraries(
                &libraries,
                &a.input,
                a.input.parent(),
            );
            files.extend(preload_dependencies(&a.input, a.input.parent())?);
            files
        };
        Ok(Self {
            input: a.input.clone(),
            vfs,
            libraries,
            goldens,
            density: a.density,
            assets_dir: a.assets_dir.clone().or_else(|| a.input.parent().map(Path::to_path_buf)),
            state: a.state.clone(),
            profile: a.profile,
        })
    }

    fn compile(&self, src: &str) -> Result<Vec<u8>, String> {
        let ext = self.input.extension().and_then(|e| e.to_str());
        if ext == Some("kt") || is_kotlin_source(src) {
            let profile_str = match self.profile {
                CompilerProfile::Permissive => "permissive",
                CompilerProfile::Parity => "parity",
                CompilerProfile::Strict => "strict",
            };
            return compile_kotlin_with_profile(
                src,
                &self.input.display().to_string(),
                profile_str,
            );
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
                resolve_dir: self.input.parent().map(Path::to_path_buf),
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
                resolve_dir: self.input.parent().map(Path::to_path_buf),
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
            resolve_dir: self.input.parent(),
            initial_state: None,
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
            background_argb: Some(0xFFFF_FFFF),
            assets_dir: self.assets_dir.clone(),
            initial_state_json: Some(self.state.clone().unwrap_or_else(|| {
                format!(r#"{{"sys.screenWidth":{wi},"sys.screenHeight":{hi}}}"#)
            })),
        };
        let mut session = RenderSession::from_pb_bytes(pb, options)?;
        let script = session.viewport.get_script_module();
        if !script.is_empty() {
            let _ = session.engine.load_js_bundle(script);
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

    /// The worst mock's similarity, in percent.
    fn score(&self, src: &str) -> Result<f64, String> {
        let pb = self.compile(src)?;
        let mut worst = 100.0_f64;
        for golden in &self.goldens {
            worst = worst.min(pixel::similarity_pct(&self.render(&pb, golden)?, golden));
        }
        Ok(worst)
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
    let scorer = Scorer::new(a)?;
    let mut opts = a.opts.clone();
    if let Some(cal) = &a.calibration {
        let md = std::fs::read_to_string(cal)
            .map_err(|e| format!("cannot read {}: {e}", cal.display()))?;
        opts.snap_font_sizes = calibrated_font_sizes(&md);
    }
    opts.start_score = Some(scorer.score(&src)?);
    let mut score = |candidate: &str| scorer.score(candidate).ok();
    let r = fit(&src, &mut score, &opts).map_err(|e| e.to_string())?;
    let file = a.input.file_name().and_then(|n| n.to_str()).unwrap_or("component");
    println!(
        "aether fit: {:.2}% -> {:.2}% in {} renders ({:.1}s, {} numeric style values considered)",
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
    let ext = a.input.extension().and_then(|e| e.to_str()).unwrap_or("tsx");
    let backup = a.input.with_extension(format!("{ext}.bak"));
    std::fs::copy(&a.input, &backup).map_err(|e| format!("cannot back up: {e}"))?;
    std::fs::write(&a.input, &r.source).map_err(|e| format!("cannot write: {e}"))?;
    println!("Wrote {file} (original kept at {}).", backup.display());
    Ok(())
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn run(args: &[String]) -> Result<(), String> {
    let a = parse_args(args)?;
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
    let args: Vec<String> = std::env::args().collect();
    // As `aether_render`: without the bundled fonts text measures with one system face, so the
    // fit would tune numbers against the wrong text sizes.
    if !aether_render_lib::hermetic_fonts_available()
        && !args.iter().any(|a| a == "--allow-system-fonts")
    {
        eprintln!(
            "Bundled fonts not found: run aether_fit_cli from its build output (it reads fonts \
             from aether_fit_cli.runfiles), or pass --allow-system-fonts."
        );
        std::process::exit(2);
    }
    let args: Vec<String> = args.into_iter().filter(|a| a != "--allow-system-fonts").collect();
    if let Err(e) = run(&args) {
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
    }

    #[test]
    fn requires_input_and_golden() {
        assert!(parse_args(&args(&["--input", "A.tsx"])).is_err());
        assert!(parse_args(&args(&["--golden", "m.png"])).is_err());
        assert!(parse_args(&args(&["--input", "A.tsx", "--golden", "m.png", "--bogus"])).is_err());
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
