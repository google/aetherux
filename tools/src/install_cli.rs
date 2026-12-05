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

//! `aether_render doctor` and `aether_render fonts`: what an installed toolchain has (bundled
//! fonts, font packs, native renderers for `aether fit --renderer`) and installing the optional
//! font packs a release publishes next to its tarballs (listed in its `version.json`).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use aether_fit::presets::{self, PresetOptions};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

/// The environment variable naming the release's `version.json`.
pub const VERSION_JSON_ENV: &str = "AETHER_VERSION_JSON";

const DOCTOR_USAGE: &str = "\
Usage: aether doctor [--json] [--native-project DIR]

Reports the bundled fonts, the optional font packs, and which native renderers
`aether fit --renderer` can use here (with what each one is missing).
--native-project checks a Gradle root (paparazzi) or Flutter package (flutter).";

const FONTS_USAGE: &str = "\
Usage: aether fonts [list [--json] | install <pack>... [--from DIR] | path]

  list              The bundled fonts' directory, and the installed and available packs
  install <pack>    Download a font pack (cjk, emoji, or all) into the bundled fonts,
                    checking it against the release's version.json; --from DIR installs
                    from a directory holding the aether-fonts-*.tar.gz files instead
  path              Print the bundled fonts' directory";

/// The release's `version.json`: `$AETHER_VERSION_JSON`, then two levels above the bundled
/// fonts (`<prefix>/lib/fonts`), then next to the binary's `bin/`.
pub fn version_json_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os(VERSION_JSON_ENV).filter(|p| !p.is_empty()) {
        let p = PathBuf::from(p);
        if p.is_file() {
            return Some(p);
        }
    }
    let from_fonts = aether_render_lib::bundled_fonts_dir()
        .and_then(|d| d.parent()?.parent().map(|p| p.join("version.json")));
    let from_exe = std::env::current_exe()
        .ok()
        .and_then(|e| std::fs::canonicalize(e).ok())
        .and_then(|e| e.parent()?.parent().map(|p| p.join("version.json")));
    [from_fonts, from_exe].into_iter().flatten().find(|p| p.is_file())
}

fn read_version_json() -> Option<Value> {
    let text = std::fs::read_to_string(version_json_path()?).ok()?;
    serde_json::from_str(&text).ok()
}

/// The packs the release publishes (`version.json` `fonts.packs`): name -> entry.
fn published_packs(version: Option<&Value>) -> serde_json::Map<String, Value> {
    version
        .and_then(|v| v.pointer("/fonts/packs"))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

/// The doctor report as JSON (also the MCP `aether_doctor` result).
pub fn doctor_report(native: &PresetOptions) -> Value {
    let version = read_version_json();
    let fonts_dir = aether_render_lib::bundled_fonts_dir();
    let installed = aether_render_lib::installed_font_packs();
    let available: Vec<String> = published_packs(version.as_ref())
        .keys()
        .filter(|k| !installed.contains(&k.as_str()))
        .cloned()
        .collect();
    let harness_dir = presets::harness_dir();
    let renderers: Vec<Value> = presets::RENDERER_PRESETS
        .iter()
        .map(|p| {
            let st = presets::preset_status(p, harness_dir.as_deref(), native);
            json!({
                "name": st.name,
                "platform": st.platform,
                "available": st.available,
                "problems": st.problems,
                "needs": st.needs,
            })
        })
        .collect();
    json!({
        "version": version.as_ref().and_then(|v| v.get("version")).cloned().unwrap_or(Value::Null),
        "flavor": version.as_ref().and_then(|v| v.get("flavor")).cloned().unwrap_or(Value::Null),
        "fonts": {
            "dir": fonts_dir.map(|d| d.display().to_string()),
            "bundled": aether_render_lib::hermetic_fonts_available(),
            "installed_packs": installed,
            "available_packs": available,
        },
        "harness_dir": harness_dir.map(|d| d.display().to_string()),
        "renderers": renderers,
    })
}

/// The report as text.
pub fn doctor_text(report: &Value) -> String {
    let mut out = String::new();
    let fonts = &report["fonts"];
    if fonts["bundled"].as_bool() == Some(true) {
        out.push_str(&format!(
            "✓ Bundled fonts: {}\n",
            fonts["dir"].as_str().unwrap_or("(unknown)")
        ));
    } else {
        out.push_str(&format!(
            "✗ Bundled fonts not found: render, fit and validate will refuse to run. {}\n",
            "Reinstall, or set AETHER_FONTS_DIR."
        ));
    }
    let list = |v: &Value| {
        let names: Vec<&str> =
            v.as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        if names.is_empty() {
            "none".to_string()
        } else {
            names.join(", ")
        }
    };
    out.push_str(&format!("  Font packs installed: {}\n", list(&fonts["installed_packs"])));
    if fonts["available_packs"].as_array().is_some_and(|a| !a.is_empty()) {
        out.push_str(&format!(
            "  Available: {} (aether fonts install <pack>)\n",
            list(&fonts["available_packs"])
        ));
    }
    out.push_str("Native renderers for `aether fit --renderer` (optional):\n");
    for r in report["renderers"].as_array().into_iter().flatten() {
        let name = r["name"].as_str().unwrap_or("");
        let platform = r["platform"].as_str().unwrap_or("");
        if r["available"].as_bool() == Some(true) {
            out.push_str(&format!("  ✓ {name:<11} {platform}\n"));
        } else {
            out.push_str(&format!("  - {name:<11} {platform}: {}\n", list(&r["problems"])));
            out.push_str(&format!("    needs {}\n", r["needs"].as_str().unwrap_or("")));
        }
    }
    out
}

/// `aether_render doctor ...` (`args` after `doctor`). Exits 1 without the bundled fonts.
pub fn run_doctor(args: &[String]) -> Result<bool, String> {
    let mut json_out = false;
    let mut native = PresetOptions::default();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json_out = true,
            "--native-project" => {
                i += 1;
                native.project =
                    Some(PathBuf::from(args.get(i).ok_or("--native-project needs a directory")?));
            }
            "-h" | "--help" => {
                println!("{DOCTOR_USAGE}");
                return Ok(true);
            }
            other => return Err(format!("unknown argument {other}\n\n{DOCTOR_USAGE}")),
        }
        i += 1;
    }
    let report = doctor_report(&native);
    if json_out {
        println!("{}", serde_json::to_string_pretty(&report).unwrap_or_default());
    } else {
        print!("{}", doctor_text(&report));
    }
    Ok(report["fonts"]["bundled"].as_bool() == Some(true))
}

fn sha256_hex(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    Ok(Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect())
}

fn download(url: &str, dest: &Path) -> Result<(), String> {
    let attempts: [(&str, Vec<&str>); 2] = [
        ("curl", vec!["-fSL", "--retry", "2", "-o", dest.to_str().unwrap_or_default(), url]),
        ("wget", vec!["-O", dest.to_str().unwrap_or_default(), url]),
    ];
    for (program, args) in attempts {
        if presets::which(program).is_none() {
            continue;
        }
        let status = Command::new(program)
            .args(&args)
            .stdin(Stdio::null())
            .status()
            .map_err(|e| format!("cannot run {program}: {e}"))?;
        return if status.success() {
            Ok(())
        } else {
            Err(format!("{program} could not download {url} ({status})"))
        };
    }
    Err("neither curl nor wget is on PATH".to_string())
}

/// Installs the pack `name` (`entry`: version.json's file, url, sha256) into `fonts_dir`.
fn install_pack(
    name: &str,
    entry: &Value,
    fonts_dir: &Path,
    from: Option<&Path>,
) -> Result<(), String> {
    let file =
        entry["file"].as_str().ok_or_else(|| format!("pack {name}: no file in version.json"))?;
    let want = entry["sha256"].as_str().ok_or_else(|| format!("pack {name}: no sha256"))?;
    let scratch = std::env::temp_dir().join(format!("aether_fonts_{}_{name}", std::process::id()));
    std::fs::create_dir_all(&scratch)
        .map_err(|e| format!("cannot create {}: {e}", scratch.display()))?;
    let result = (|| {
        let archive = match from {
            Some(dir) => {
                let p = dir.join(file);
                if !p.is_file() {
                    return Err(format!("{} not found", p.display()));
                }
                p
            }
            None => {
                let url = entry["url"].as_str().ok_or_else(|| format!("pack {name}: no url"))?;
                let dest = scratch.join(file);
                eprintln!("Downloading {url} ...");
                download(url, &dest)?;
                dest
            }
        };
        let got = sha256_hex(&archive)?;
        if got != want {
            return Err(format!("{file}: checksum {got} does not match the release's {want}"));
        }
        let status = Command::new("tar")
            .arg("-xzf")
            .arg(&archive)
            .arg("-C")
            .arg(fonts_dir)
            .status()
            .map_err(|e| format!("cannot run tar: {e}"))?;
        if !status.success() {
            return Err(format!("tar could not extract {file} into {}", fonts_dir.display()));
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&scratch);
    result
}

/// Whether `dir` is an install's font directory that packs may be extracted into: a release's
/// `lib/fonts`, or `$AETHER_FONTS_DIR` (the npm package's). Never a Bazel runfiles tree, which
/// the renderer also reads fonts from.
fn is_install_fonts_dir(dir: &Path) -> bool {
    let from_env = std::env::var_os(aether_render_lib::FONTS_DIR_ENV)
        .filter(|v| !v.is_empty())
        .is_some_and(|v| Path::new(&v) == dir);
    from_env || dir.ends_with("lib/fonts")
}

/// `aether_render fonts ...` (`args` after `fonts`).
pub fn run_fonts(args: &[String]) -> Result<bool, String> {
    let sub = args.first().map(String::as_str).unwrap_or("list");
    let fonts_dir = aether_render_lib::bundled_fonts_dir();
    match sub {
        "-h" | "--help" | "help" => {
            println!("{FONTS_USAGE}");
            Ok(true)
        }
        "path" => match fonts_dir {
            Some(d) => {
                println!("{}", d.display());
                Ok(true)
            }
            None => Err("bundled fonts not found".to_string()),
        },
        "list" => {
            let report = doctor_report(&PresetOptions::default());
            if args.iter().any(|a| a == "--json") {
                println!("{}", serde_json::to_string_pretty(&report["fonts"]).unwrap_or_default());
            } else {
                let fonts = &report["fonts"];
                println!("Fonts: {}", fonts["dir"].as_str().unwrap_or("(not found)"));
                let installed = aether_render_lib::installed_font_packs();
                let published = published_packs(read_version_json().as_ref());
                for (name, files) in aether_render_lib::FONT_PACKS {
                    let state = if installed.contains(name) {
                        "installed".to_string()
                    } else if let Some(p) = published.get(*name) {
                        let mb = p["bytes"].as_f64().unwrap_or(0.0) / (1024.0 * 1024.0);
                        format!("available, {mb:.0} MB download (aether fonts install {name})")
                    } else {
                        "not installed".to_string()
                    };
                    println!("  {name:<6} {state}  ({} faces)", files.len());
                }
            }
            Ok(true)
        }
        "install" => {
            let mut packs: Vec<String> = Vec::new();
            let mut from: Option<PathBuf> = None;
            let mut i = 1;
            while i < args.len() {
                if args[i] == "--from" {
                    i += 1;
                    from = Some(PathBuf::from(args.get(i).ok_or("--from needs a directory")?));
                } else {
                    packs.push(args[i].to_ascii_lowercase());
                }
                i += 1;
            }
            if packs.is_empty() {
                return Err(format!("name a pack to install\n\n{FONTS_USAGE}"));
            }
            let dir = fonts_dir.ok_or("bundled fonts not found; reinstall Aether first")?;
            if !is_install_fonts_dir(&dir) {
                return Err(format!(
                    "the fonts load from {} (a build output or source tree); font packs install \
                     into a release's lib/fonts or {}",
                    dir.display(),
                    aether_render_lib::FONTS_DIR_ENV
                ));
            }
            let version = read_version_json()
                .ok_or("no version.json found (set AETHER_VERSION_JSON): cannot find the packs")?;
            let published = published_packs(Some(&version));
            if packs.iter().any(|p| p == "all") {
                packs = published.keys().cloned().collect();
            }
            let installed = aether_render_lib::installed_font_packs();
            for name in &packs {
                if installed.contains(&name.as_str()) {
                    println!("{name}: already installed");
                    continue;
                }
                let entry = published.get(name).ok_or_else(|| {
                    format!(
                        "unknown font pack {name} (this release has: {})",
                        published.keys().cloned().collect::<Vec<_>>().join(", ")
                    )
                })?;
                install_pack(name, entry, &dir, from.as_deref())?;
                if !aether_render_lib::installed_font_packs().contains(&name.as_str()) {
                    return Err(format!("{name}: the archive did not hold the pack's faces"));
                }
                println!("{name}: installed in {}", dir.display());
            }
            Ok(true)
        }
        other => Err(format!("unknown fonts command {other}\n\n{FONTS_USAGE}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doctor_reports_fonts_and_every_renderer() {
        let report = doctor_report(&PresetOptions::default());
        assert_eq!(report["fonts"]["bundled"], json!(true), "{report}");
        let names: Vec<&str> = report["renderers"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|r| r["name"].as_str())
            .collect();
        assert_eq!(names, vec!["playwright", "swiftui", "paparazzi", "flutter"]);
        let text = doctor_text(&report);
        assert!(text.contains("Bundled fonts"), "{text}");
        assert!(text.contains("paparazzi"), "{text}");
    }

    #[test]
    fn packs_install_only_into_an_install() {
        assert!(is_install_fonts_dir(Path::new("/home/u/.aether/lib/fonts")));
        assert!(!is_install_fonts_dir(Path::new("/src/project")));
        assert!(!is_install_fonts_dir(Path::new("/out/aether_render.runfiles/_main")));
    }

    #[test]
    fn installs_a_pack_from_a_directory_and_checks_its_checksum() {
        let tmp = std::env::temp_dir().join(format!("aether_fonts_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let src = tmp.join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("a.ttf"), b"font").unwrap();
        let packs = tmp.join("packs");
        std::fs::create_dir_all(&packs).unwrap();
        let archive = packs.join("aether-fonts-demo-v1.tar.gz");
        let ok = Command::new("tar")
            .arg("-czf")
            .arg(&archive)
            .arg("-C")
            .arg(tmp.join("src"))
            .arg("a.ttf")
            .status()
            .unwrap()
            .success();
        assert!(ok);
        let fonts = tmp.join("fonts");
        std::fs::create_dir_all(&fonts).unwrap();
        let good = json!({ "file": "aether-fonts-demo-v1.tar.gz", "sha256": sha256_hex(&archive).unwrap() });
        install_pack("demo", &good, &fonts, Some(&packs)).unwrap();
        assert!(fonts.join("a.ttf").is_file());
        let bad = json!({ "file": "aether-fonts-demo-v1.tar.gz", "sha256": "00" });
        let err = install_pack("demo", &bad, &fonts, Some(&packs)).unwrap_err();
        assert!(err.contains("checksum"), "{err}");
        let missing = install_pack(
            "demo",
            &json!({ "file": "nope.tar.gz", "sha256": "00" }),
            &fonts,
            Some(&packs),
        );
        assert!(missing.is_err());
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
