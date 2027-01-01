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

//! The CLI, end to end (`REFACTOR_PLAN.md` item 0.3): `aether_compiler_cli`
//! run as a process on the fixtures under `testdata/fixtures/cli/`, checking
//! exit codes, the diagnostics on stderr, the output file, and the bytes
//! against a checked-in golden. Before this test the binary was never
//! executed by any test.

mod support;

use std::path::{Path, PathBuf};

use aether_compiler::aether_web_ssr::CompilerProfile;
use layout_rust_proto::UIScreen;
use protobuf::Parse;
use support::{run_cli, CliRun, PROFILES};

fn fixture_path(name: &str) -> PathBuf {
    let path = support::fixtures_dir("cli").join(name);
    assert!(path.is_file(), "no CLI fixture at {}", path.display());
    path
}

/// Runs the CLI on `input` with `profile` and any `extra` flags, writing to
/// a fresh file under `out`; returns the run and the output path.
fn compile(
    out: &Path,
    input: &Path,
    profile: CompilerProfile,
    extra: &[&str],
) -> (CliRun, PathBuf) {
    let output = out
        .join(format!("{}.{profile}.pb", input.file_stem().unwrap_or_default().to_string_lossy()));
    let _ = std::fs::remove_file(&output);
    let mut args: Vec<std::ffi::OsString> = vec![
        "--input".into(),
        input.into(),
        "--output".into(),
        output.clone().into(),
        "--profile".into(),
        profile.as_str().into(),
    ];
    args.extend(extra.iter().map(Into::into));
    (run_cli(args), output)
}

/// The library agrees with what the fixtures say about themselves.
#[test]
fn cli_fixtures_behave_as_marked() {
    support::check_group("cli");
}

#[test]
fn no_arguments_is_a_usage_error() {
    let run = run_cli::<[&str; 0], &str>([]);
    assert_eq!(run.code, Some(1), "{}", run.describe());
    assert!(run.stderr.contains("Usage:"), "{}", run.describe());
}

#[test]
fn unknown_argument_is_a_usage_error() {
    let run = run_cli(["--bogus"]);
    assert_eq!(run.code, Some(1), "{}", run.describe());
    assert!(
        run.stderr.contains("Unknown argument") && run.stderr.contains("Usage:"),
        "{}",
        run.describe()
    );
}

#[test]
fn flag_without_a_value_is_a_usage_error() {
    let run = run_cli(["--input"]);
    assert_eq!(run.code, Some(1), "{}", run.describe());
    assert!(run.stderr.contains("requires a value"), "{}", run.describe());
}

#[test]
fn unknown_profile_is_rejected() {
    let out = support::scratch_dir("cli_profile");
    let (run, output) = compile(
        &out,
        &fixture_path("clean.tsx"),
        CompilerProfile::Parity,
        &["--profile", "lenient"],
    );
    assert_eq!(run.code, Some(1), "{}", run.describe());
    assert!(
        run.stderr.contains("--profile") && run.stderr.contains("lenient"),
        "{}",
        run.describe()
    );
    assert!(!output.exists(), "a rejected run must not write output");
}

#[test]
fn unknown_scripting_value_is_rejected() {
    let out = support::scratch_dir("cli_scripting_value");
    let (run, _) = compile(
        &out,
        &fixture_path("clean.tsx"),
        CompilerProfile::Parity,
        &["--scripting", "sometimes"],
    );
    assert_eq!(run.code, Some(1), "{}", run.describe());
    assert!(
        run.stderr.contains("--scripting") && run.stderr.contains("sometimes"),
        "{}",
        run.describe()
    );
}

#[test]
fn missing_input_is_an_error() {
    let out = support::scratch_dir("cli_missing");
    let missing = out.join("does_not_exist.tsx");
    let (run, output) = compile(&out, &missing, CompilerProfile::Parity, &[]);
    assert_eq!(run.code, Some(1), "{}", run.describe());
    assert!(run.stderr.contains("does_not_exist.tsx"), "names the file: {}", run.describe());
    assert!(!output.exists(), "a failed run must not write output");
}

/// Which severity aborts under which profile, exactly as `CompilerProfile`
/// documents it: permissive on fatal, parity on errors, strict on warnings.
#[test]
fn profiles_gate_findings_as_documented() {
    let out = support::scratch_dir("cli_profiles");
    // (fixture, code it reports, profiles under which it still succeeds)
    let table: [(&str, Option<&str>, &[CompilerProfile]); 4] = [
        ("clean.tsx", None, &PROFILES),
        ("warning.tsx", Some("AE2104"), &[CompilerProfile::Permissive, CompilerProfile::Parity]),
        ("error.tsx", Some("AE1058"), &[CompilerProfile::Permissive]),
        ("fatal.tsx", Some("AE1001"), &[]),
    ];
    let mut failures = Vec::new();
    for (name, code, succeeds_under) in table {
        for profile in PROFILES {
            let (run, output) = compile(&out, &fixture_path(name), profile, &[]);
            let expected_ok = succeeds_under.contains(&profile);
            if run.success() != expected_ok {
                failures.push(format!(
                    "{name} [{profile}]: expected exit {}, got {}",
                    if expected_ok { 0 } else { 1 },
                    run.describe()
                ));
                continue;
            }
            if let Some(code) = code {
                if !run.stderr.contains(code) {
                    failures.push(format!(
                        "{name} [{profile}]: stderr does not report {code}: {}",
                        run.describe()
                    ));
                }
            } else if !run.stderr.trim().is_empty() {
                failures.push(format!(
                    "{name} [{profile}]: expected a silent stderr: {}",
                    run.describe()
                ));
            }
            if expected_ok {
                match std::fs::read(&output) {
                    Ok(bytes) => {
                        if UIScreen::parse(&bytes).is_err() {
                            failures.push(format!(
                                "{name} [{profile}]: output does not parse as a UIScreen"
                            ));
                        }
                    }
                    Err(e) => failures.push(format!("{name} [{profile}]: no output written: {e}")),
                }
            } else if output.exists() {
                failures.push(format!("{name} [{profile}]: a failed run wrote output"));
            }
        }
    }
    assert!(failures.is_empty(), "{} failure(s):\n{}", failures.len(), failures.join("\n\n"));
}

#[test]
fn scripting_disabled_omits_script_actions_with_ae2101() {
    let out = support::scratch_dir("cli_scripting");
    let input = fixture_path("script_action.tsx");
    let (on, on_output) =
        compile(&out, &input, CompilerProfile::Parity, &["--scripting", "enabled"]);
    assert!(on.success(), "{}", on.describe());
    assert!(
        !on.stderr.contains("AE2101"),
        "scripting on must not omit anything: {}",
        on.describe()
    );
    let on_screen =
        UIScreen::parse(&std::fs::read(on_output).expect("output")).expect("a UIScreen");
    assert!(
        !support::emitted_scripts(&on_screen).is_empty(),
        "the handler ships as script when scripting is on"
    );

    // AE2101 is an error: parity refuses the route, permissive ships it
    // without the handler.
    let (parity, parity_output) =
        compile(&out, &input, CompilerProfile::Parity, &["--scripting", "disabled"]);
    assert_eq!(parity.code, Some(1), "{}", parity.describe());
    assert!(parity.stderr.contains("error[AE2101]"), "{}", parity.describe());
    assert!(!parity_output.exists(), "a refused route writes no output");

    let (permissive, permissive_output) =
        compile(&out, &input, CompilerProfile::Permissive, &["--scripting", "disabled"]);
    assert!(permissive.success(), "{}", permissive.describe());
    assert!(permissive.stderr.contains("AE2101"), "{}", permissive.describe());
    let screen =
        UIScreen::parse(&std::fs::read(permissive_output).expect("output")).expect("a UIScreen");
    assert!(support::emitted_scripts(&screen).is_empty(), "no script ships when scripting is off");
}

#[test]
fn state_file_seeds_initial_state() {
    let out = support::scratch_dir("cli_state");
    let state = out.join("state.json");
    std::fs::write(&state, r#"{"greeting": "hi"}"#).expect("state file");
    let (run, output) = compile(
        &out,
        &fixture_path("state.tsx"),
        CompilerProfile::Parity,
        &["--state", state.to_str().expect("utf-8 path")],
    );
    assert!(run.success(), "{}", run.describe());
    let screen = UIScreen::parse(&std::fs::read(output).expect("output")).expect("a UIScreen");
    assert!(
        screen.initial_state().get("greeting").is_some(),
        "the seeded key is in initial_state: {screen:?}"
    );

    let (missing, _) = compile(
        &out,
        &fixture_path("state.tsx"),
        CompilerProfile::Parity,
        &["--state", out.join("missing.json").to_str().expect("utf-8 path")],
    );
    assert_eq!(
        missing.code,
        Some(1),
        "an unreadable --state file is an error, not a silent default: {}",
        missing.describe()
    );
    assert!(missing.stderr.contains("missing.json"), "{}", missing.describe());

    let bad = out.join("bad.json");
    std::fs::write(&bad, "{not json").expect("state file");
    let (invalid, _) = compile(
        &out,
        &fixture_path("state.tsx"),
        CompilerProfile::Parity,
        &["--state", bad.to_str().expect("utf-8 path")],
    );
    assert_eq!(
        invalid.code,
        Some(1),
        "an invalid --state file is an error, not a silent default: {}",
        invalid.describe()
    );
    assert!(invalid.stderr.contains("bad.json"), "{}", invalid.describe());
}

/// The bundler's options, spelled as flags, reproduce a checked-in golden
/// byte for byte.
#[test]
fn output_matches_the_checked_in_golden() {
    let out = support::scratch_dir("cli_golden");
    let route = support::routes()
        .into_iter()
        .find(|r| r.label() == "blank/index")
        .expect("the blank template's index route");
    let output = out.join("index.pb");
    let run = run_cli([
        "--input".as_ref(),
        route.path().as_os_str(),
        "--output".as_ref(),
        output.as_os_str(),
        "--resolve-dir".as_ref(),
        route.src_root.as_os_str(),
        "--profile".as_ref(),
        "parity".as_ref(),
    ]);
    assert!(run.success(), "{}", run.describe());
    let golden = std::fs::read(route.golden_path())
        .unwrap_or_else(|e| panic!("no golden at {}: {e}", route.golden_path().display()));
    let actual = std::fs::read(&output).expect("output");
    assert!(
        actual == golden,
        "CLI output differs from {} (first difference at byte {})",
        route.golden_path().display(),
        support::first_byte_difference(&actual, &golden)
    );
}

#[test]
fn render_png_flag_writes_png_with_or_without_pb_output() {
    let out = support::scratch_dir("cli_render_png");
    let png_path = out.join("clean.png");
    let run = run_cli([
        "--input".as_ref(),
        fixture_path("clean.tsx").as_os_str(),
        "--render-png".as_ref(),
        png_path.as_os_str(),
        "--viewport".as_ref(),
        "320x200".as_ref(),
    ]);
    assert!(run.success(), "{}", run.describe());
    let png_bytes = std::fs::read(&png_path).expect("rendered PNG exists");
    assert!(
        png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "expected valid PNG header, got {} bytes",
        png_bytes.len()
    );
}

/// `--emit-script` on `text`, written as `src/game.ts` in a fresh directory.
fn emit_script(name: &str, text: &str, global: &str) -> (CliRun, PathBuf) {
    let dir = support::scratch_dir(name);
    let src = dir.join("src");
    std::fs::create_dir_all(&src).expect("a source directory");
    std::fs::write(src.join("game.ts"), text).expect("the module");
    std::fs::write(src.join("speed.ts"), "export const SPEED: number = 4;\n").expect("a module");
    let output = dir.join("out.js");
    let _ = std::fs::remove_file(&output);
    let run = run_cli([
        "--input".as_ref(),
        src.join("game.ts").as_os_str(),
        "--emit-script".as_ref(),
        output.as_os_str(),
        "--global".as_ref(),
        global.as_ref(),
        "--resolve-dir".as_ref(),
        src.as_os_str(),
    ]);
    (run, output)
}

#[test]
fn a_module_is_emitted_as_a_script() {
    let (run, output) = emit_script(
        "cli_emit_script",
        "import { SPEED } from './speed';\nexport default { speed: SPEED as number };\n",
        "__rules__",
    );
    assert_eq!(run.code, Some(0), "{}", run.describe());
    let js = std::fs::read_to_string(output).expect("the script");
    assert!(js.contains("globalThis.__rules__ = "), "{js}");
    assert!(js.contains("SPEED = 4") && !js.contains("as number"), "{js}");
}

#[test]
fn a_script_that_fails_names_the_line_and_writes_nothing() {
    for (name, text, global, expected) in [
        ("cli_emit_default", "export const a = 1;\n", "__rules__", "no default export"),
        ("cli_emit_import", "\nimport a from './gone';\nexport default a;\n", "g", "game.ts:2:1"),
        ("cli_emit_global", "export default 1;\n", "a.b", "--global must be an identifier"),
        ("cli_emit_empty", "export default 1;\n", "", "--global must be an identifier"),
    ] {
        let (run, output) = emit_script(name, text, global);
        assert_eq!(run.code, Some(1), "{}", run.describe());
        assert!(run.stderr.contains(expected), "{}", run.describe());
        assert!(!output.exists(), "{name}: a failed run must not write output");
    }
}
