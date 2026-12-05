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

//! Scoring candidates with a native renderer (`aether fit --render-cmd`).
//!
//! The search in [`crate::fit`] only needs a score per candidate source, and [`crate::params`]
//! finds and rewrites numeric literals without Aether's compilers. So a fit can be scored by
//! the real platform renderer: Playwright for React, SwiftUI `ImageRenderer`, Paparazzi or
//! Roborazzi for Compose, a `flutter test` golden for Flutter (reference adapters live in
//! `tools/fit/harnesses/`). A [`RenderCommand`] is a shell command template; for each candidate
//! it writes the source to a scratch file, runs the command, and reads back the PNG it wrote.
//!
//! Template placeholders (also exported as `AETHER_*` environment variables):
//!
//! | Placeholder       | Environment variable    | Value                                      |
//! | ----------------- | ----------------------- | ------------------------------------------ |
//! | `{source_file}`   | `AETHER_SOURCE_FILE`    | The candidate source, same file name        |
//! | `{original_file}` | `AETHER_ORIGINAL_FILE`  | The file being fitted                      |
//! | `{out_png}`       | `AETHER_OUT_PNG`        | Where the command must write the PNG       |
//! | `{width_px}`      | `AETHER_WIDTH_PX`       | Target width in pixels                     |
//! | `{height_px}`     | `AETHER_HEIGHT_PX`      | Target height in pixels                    |
//! | `{width_dp}`      | `AETHER_WIDTH_DP`       | Target width in dp / pt / CSS px           |
//! | `{height_dp}`     | `AETHER_HEIGHT_DP`      | Target height in dp / pt / CSS px          |
//! | `{density}`       | `AETHER_DENSITY`        | Pixels per dp                              |
//!
//! Substituted values are shell-quoted. The render is cropped or padded (over white) to the
//! target size before scoring, so an adapter that renders a slightly taller page still scores.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use image::{Rgba, RgbaImage};

/// A shell command that renders a source file to a PNG.
#[derive(Clone, Debug)]
pub struct RenderCommand {
    /// The command template (run with `sh -c`).
    pub template: String,
    /// The longest one render may take.
    pub timeout: Duration,
    /// The working directory (default: the fitted file's directory).
    pub cwd: Option<PathBuf>,
    /// Extra environment variables (a [`RendererPreset`]'s project, module and entry point).
    pub env: Vec<(String, String)>,
    /// Set to kill a running render (an MCP `notifications/cancelled`).
    pub cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
}

/// Where one native render should land.
#[derive(Clone, Copy, Debug)]
pub struct RenderTarget {
    pub width_px: u32,
    pub height_px: u32,
    pub density: f32,
}

impl RenderCommand {
    pub fn new(template: impl Into<String>) -> Self {
        Self {
            template: template.into(),
            timeout: Duration::from_secs(120),
            cwd: None,
            env: Vec::new(),
            cancel: None,
        }
    }

    /// Writes `source` to a scratch copy of `original` (same file name), runs the command, and
    /// returns the PNG it wrote, cropped or padded over white to `target`'s size.
    pub fn render(
        &self,
        source: &str,
        original: &Path,
        target: RenderTarget,
    ) -> Result<RgbaImage, String> {
        let scratch = scratch_dir()?;
        let file_name = original.file_name().map_or_else(
            || std::ffi::OsString::from("Component.tsx"),
            std::ffi::OsStr::to_os_string,
        );
        let source_file = scratch.join(file_name);
        let out_png = scratch.join("render.png");
        let result = (|| {
            std::fs::write(&source_file, source)
                .map_err(|e| format!("cannot write {}: {e}", source_file.display()))?;
            let width_dp = f64::from(target.width_px) / f64::from(target.density);
            let height_dp = f64::from(target.height_px) / f64::from(target.density);
            let vars: [(&str, &str, String); 8] = [
                ("source_file", "AETHER_SOURCE_FILE", source_file.display().to_string()),
                ("original_file", "AETHER_ORIGINAL_FILE", original.display().to_string()),
                ("out_png", "AETHER_OUT_PNG", out_png.display().to_string()),
                ("width_px", "AETHER_WIDTH_PX", target.width_px.to_string()),
                ("height_px", "AETHER_HEIGHT_PX", target.height_px.to_string()),
                ("width_dp", "AETHER_WIDTH_DP", trim_float(width_dp)),
                ("height_dp", "AETHER_HEIGHT_DP", trim_float(height_dp)),
                ("density", "AETHER_DENSITY", trim_float(f64::from(target.density))),
            ];
            let mut script = self.template.clone();
            for (name, _, value) in &vars {
                script = script.replace(&format!("{{{name}}}"), &shell_quote(value));
            }
            // Output goes to a file, not a pipe: a chatty build (Gradle, `flutter test`) would fill
            // a pipe nobody reads until the command exits, and hang until the timeout.
            let log_path = scratch.join("render.log");
            let log = std::fs::File::create(&log_path)
                .map_err(|e| format!("cannot create {}: {e}", log_path.display()))?;
            let log_err =
                log.try_clone().map_err(|e| format!("cannot open {}: {e}", log_path.display()))?;
            let mut cmd = Command::new("sh");
            cmd.arg("-c")
                .arg(&script)
                .stdin(Stdio::null())
                .stdout(Stdio::from(log))
                .stderr(Stdio::from(log_err));
            for (key, value) in &self.env {
                cmd.env(key, value);
            }
            for (_, env, value) in &vars {
                cmd.env(env, value);
            }
            let cwd = self.cwd.clone().or_else(|| {
                original.parent().filter(|p| !p.as_os_str().is_empty()).map(Path::to_path_buf)
            });
            if let Some(dir) = cwd.filter(|d| d.is_dir()) {
                cmd.current_dir(dir);
            }
            let status = run_with_timeout(cmd, self.timeout, self.cancel.as_deref())?;
            if !status.success() {
                let output = std::fs::read(&log_path).unwrap_or_default();
                let stderr = String::from_utf8_lossy(&output);
                let tail: String = stderr
                    .lines()
                    .rev()
                    .take(8)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect::<Vec<_>>()
                    .join("\n");
                return Err(format!("render command exited with {status}: {tail}"));
            }
            let img = image::open(&out_png)
                .map_err(|e| {
                    format!("render command wrote no readable PNG at {}: {e}", out_png.display())
                })?
                .to_rgba8();
            Ok(fit_canvas(&img, target.width_px, target.height_px))
        })();
        let _ = std::fs::remove_dir_all(&scratch);
        result
    }
}

/// `img` cropped or padded to `w` x `h`, composited over white (straight alpha).
pub fn fit_canvas(img: &RgbaImage, w: u32, h: u32) -> RgbaImage {
    let mut out = RgbaImage::from_pixel(w, h, Rgba([255, 255, 255, 255]));
    for y in 0..img.height().min(h) {
        for x in 0..img.width().min(w) {
            let p = img.get_pixel(x, y);
            let a = u16::from(p[3]);
            let blend = |c: u8| ((u16::from(c) * a + 255 * (255 - a)) / 255) as u8;
            out.put_pixel(x, y, Rgba([blend(p[0]), blend(p[1]), blend(p[2]), 255]));
        }
    }
    out
}

fn trim_float(v: f64) -> String {
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// `value` as one POSIX shell word.
pub(crate) fn shell_quote(value: &str) -> String {
    if !value.is_empty()
        && value.bytes().all(|b| b.is_ascii_alphanumeric() || b"/._-+:=@%,".contains(&b))
    {
        value.to_owned()
    } else {
        format!("'{}'", value.replace('\'', "'\\''"))
    }
}

fn scratch_dir() -> Result<PathBuf, String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "aether_fit_native_{}_{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    Ok(dir)
}

fn run_with_timeout(
    mut cmd: Command,
    timeout: Duration,
    cancel: Option<&std::sync::atomic::AtomicBool>,
) -> Result<std::process::ExitStatus, String> {
    let cancelled = || cancel.is_some_and(|c| c.load(std::sync::atomic::Ordering::Relaxed));
    if cancelled() {
        return Err("render cancelled".to_string());
    }
    // A cancellable render (MCP) runs in its own process group, so a cancel or timeout also
    // stops what the adapter started (Gradle, `flutter test`, Chromium), not just its shell. A
    // CLI render stays in the terminal's group, where Ctrl-C reaches it.
    let own_group = cancel.is_some();
    #[cfg(unix)]
    if own_group {
        std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    }
    let mut child = cmd.spawn().map_err(|e| format!("cannot run render command: {e}"))?;
    let began = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if cancelled() => {
                kill_tree(&mut child, own_group);
                return Err("render cancelled".to_string());
            }
            Ok(None) if began.elapsed() >= timeout => {
                kill_tree(&mut child, own_group);
                return Err(format!("render command timed out after {}s", timeout.as_secs()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(e) => return Err(format!("render command failed: {e}")),
        }
    }
    child.wait().map_err(|e| format!("render command failed: {e}"))
}

/// Kills `child` and, when it leads its own process group (Unix), the rest of the group.
fn kill_tree(child: &mut std::process::Child, own_group: bool) {
    #[cfg(not(unix))]
    let _ = own_group;
    #[cfg(unix)]
    if own_group {
        let _ = Command::new("kill")
            .args(["-KILL", "--", &format!("-{}", child.id())])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("aether_native_test_{name}_{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap_or_else(|e| panic!("{e}"));
        d
    }

    #[test]
    fn substitutes_placeholders_and_reads_the_png() {
        let dir = temp("subst");
        let png = dir.join("solid.png");
        RgbaImage::from_pixel(4, 3, Rgba([10, 20, 30, 255]))
            .save(&png)
            .unwrap_or_else(|e| panic!("{e}"));
        let original = dir.join("Card View.swift");
        // The command sees the candidate (not the original) and the target size.
        let template = format!(
            "grep -q 'size: 7' {{source_file}} && test {{width_px}} = 6 && test \"$AETHER_HEIGHT_DP\" = 2 && cp {} {{out_png}}",
            shell_quote(&png.display().to_string())
        );
        let cmd = RenderCommand::new(template);
        let target = RenderTarget { width_px: 6, height_px: 4, density: 2.0 };
        let img =
            cmd.render("Text(\"x\").font(.system(size: 7))", &original, target).expect("renders");
        assert_eq!(img.dimensions(), (6, 4));
        assert_eq!(*img.get_pixel(0, 0), Rgba([10, 20, 30, 255]));
        // Padding beyond the render is white.
        assert_eq!(*img.get_pixel(5, 3), Rgba([255, 255, 255, 255]));
        let miss = cmd.render("size: 8", &original, target);
        assert!(miss.is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reports_failures_and_timeouts() {
        let dir = temp("fail");
        let original = dir.join("A.tsx");
        let failing = RenderCommand::new("echo boom >&2; exit 3");
        let err = failing
            .render("x", &original, RenderTarget { width_px: 1, height_px: 1, density: 1.0 })
            .unwrap_err();
        assert!(err.contains("boom"), "{err}");
        let slow =
            RenderCommand { timeout: Duration::from_millis(200), ..RenderCommand::new("sleep 5") };
        let err = slow
            .render("x", &original, RenderTarget { width_px: 1, height_px: 1, density: 1.0 })
            .unwrap_err();
        assert!(err.contains("timed out"), "{err}");
        // A cancel kills a running render promptly.
        let flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let cancellable =
            RenderCommand { cancel: Some(flag.clone()), ..RenderCommand::new("sleep 30") };
        let setter = flag.clone();
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            setter.store(true, std::sync::atomic::Ordering::Relaxed);
        });
        let began = Instant::now();
        let err = cancellable
            .render("x", &original, RenderTarget { width_px: 1, height_px: 1, density: 1.0 })
            .unwrap_err();
        t.join().unwrap();
        assert!(err.contains("cancelled"), "{err}");
        assert!(began.elapsed() < Duration::from_secs(5), "took {:?}", began.elapsed());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_fit_scored_by_a_native_command_converges() {
        // A stand-in "native renderer": draws the mock only once the width literal is 100.
        let dir = temp("fit");
        let golden = RgbaImage::from_fn(20, 10, |x, _| {
            if x < 10 {
                Rgba([0, 0, 0, 255])
            } else {
                Rgba([255, 255, 255, 255])
            }
        });
        let good = dir.join("good.png");
        let bad = dir.join("bad.png");
        golden.save(&good).unwrap_or_else(|e| panic!("{e}"));
        RgbaImage::from_pixel(20, 10, Rgba([255, 255, 255, 255]))
            .save(&bad)
            .unwrap_or_else(|e| panic!("{e}"));
        let template = format!(
            "if grep -q 'width: 100' {{source_file}}; then cp {} {{out_png}}; else cp {} {{out_png}}; fi",
            shell_quote(&good.display().to_string()),
            shell_quote(&bad.display().to_string())
        );
        let cmd = RenderCommand::new(template);
        let original = dir.join("Box.tsx");
        let src = "export default function Box() {\n  return <div style={{ width: 96, height: 40 }} />;\n}\n";
        let target = RenderTarget { width_px: 20, height_px: 10, density: 1.0 };
        let mut scorer = |candidate: &str| {
            cmd.render(candidate, &original, target)
                .ok()
                .map(|img| crate::pixel::similarity_pct(&img, &golden))
        };
        let opts =
            crate::FitOptions { target: 100.0, margin: 0.0, max_renders: 60, ..Default::default() };
        let r = crate::fit(src, &mut scorer, &opts).expect("fits");
        assert!(r.source.contains("width: 100"), "{}", r.source);
        assert!(r.best > r.start);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
