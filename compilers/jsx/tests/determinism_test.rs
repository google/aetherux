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

//! Determinism (`REFACTOR_PLAN.md` invariant I1, item 0.2): the same source
//! under the same options gives the same bytes -- and the same findings when
//! it gives no bytes -- whatever the process, and whichever entry point.
//!
//! `tests/route_goldens_test.rs` pins the route corpus three ways (twice in
//! one process, in a fresh process, from a relocated copy). This test covers
//! what that one does not: every fixture under `testdata/fixtures/`, in every
//! profile, twice in-process and across a fresh process; and the CLI, whose
//! preloading resolver is a different code path from the library's disk
//! resolver, producing the library's bytes for every route.

mod support;

use std::path::{Path, PathBuf};
use std::process::Command;

use aether_compiler::aether_web_ssr::CompilerProfile;
use support::{first_byte_difference, Fixture, PROFILES};

/// Names the directory a child process writes one file per (fixture,
/// profile) into. Unset in the parent.
const CHILD_OUT_ENV: &str = "AETHER_DETERMINISM_CHILD_OUT";

/// What a compile of `fixture` under `profile` produced, as bytes that are
/// comparable across processes: the screen, or a marker followed by the
/// error and every finding.
fn outcome(fixture: &Fixture, profile: CompilerProfile) -> Vec<u8> {
    let compiled = support::compile_with(fixture, &fixture.options_with_profile(profile));
    match compiled.result {
        Ok(bytes) => bytes,
        Err(error) => format!("\0aborted: {error}\n{}", compiled.sink.to_text()).into_bytes(),
    }
}

/// The file a child writes for `(fixture, profile)`, under its output dir.
fn child_file(out: &Path, fixture: &Fixture, profile: CompilerProfile) -> PathBuf {
    out.join(format!("{}.{profile}", fixture.label().replace('/', "__")))
}

fn describe(a: &[u8], b: &[u8]) -> String {
    let at = first_byte_difference(a, b);
    format!("{} vs {} bytes, first difference at byte {at}", a.len(), b.len())
}

#[test]
fn every_fixture_compiles_identically_twice_in_process() {
    let mut failures = Vec::new();
    for fixture in support::all_fixtures() {
        for profile in PROFILES {
            let (first, second) = (outcome(&fixture, profile), outcome(&fixture, profile));
            if first != second {
                failures.push(format!(
                    "{} [{profile}]: {}",
                    fixture.label(),
                    describe(&first, &second)
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} non-deterministic compile(s):\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// The child half of the fresh-process test: writes every (fixture, profile)
/// outcome into `$AETHER_DETERMINISM_CHILD_OUT`. A no-op unless the parent
/// asked for output.
#[test]
fn child_writes_fixture_outcomes() {
    let Some(out) = std::env::var_os(CHILD_OUT_ENV).map(PathBuf::from) else { return };
    for fixture in support::all_fixtures() {
        for profile in PROFILES {
            std::fs::write(child_file(&out, &fixture, profile), outcome(&fixture, profile))
                .expect("child writes its outcome");
        }
    }
}

#[test]
fn every_fixture_compiles_identically_in_a_fresh_process() {
    let out = support::scratch_dir("determinism_child");
    let status = Command::new(std::env::current_exe().expect("test binary path"))
        .args(["--exact", "child_writes_fixture_outcomes", "--test-threads=1"])
        .env(CHILD_OUT_ENV, &out)
        .status()
        .expect("child test process starts");
    assert!(status.success(), "child process failed: {status}");
    let mut failures = Vec::new();
    for fixture in support::all_fixtures() {
        for profile in PROFILES {
            let here = outcome(&fixture, profile);
            let there = std::fs::read(child_file(&out, &fixture, profile)).unwrap_or_else(|e| {
                panic!("child produced no outcome for {} [{profile}]: {e}", fixture.label())
            });
            if here != there {
                failures.push(format!(
                    "{} [{profile}]: {}",
                    fixture.label(),
                    describe(&here, &there)
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} compile(s) differ across processes:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// The CLI preloads the input and its imports into an in-memory resolver and
/// compiles from there; the library test path reads from disk. Same source,
/// same options, same bytes.
#[test]
fn cli_produces_the_library_bytes_for_every_route() {
    let out = support::scratch_dir("determinism_cli");
    let mut failures = Vec::new();
    for route in support::routes() {
        let library =
            route.compile().unwrap_or_else(|e| panic!("{} failed to compile:\n{e}", route.label()));
        let output = out.join(format!("{}.pb", route.label().replace('/', "__")));
        let run = support::run_cli([
            "--input".as_ref(),
            route.path().as_os_str(),
            "--output".as_ref(),
            output.as_os_str(),
            "--resolve-dir".as_ref(),
            route.src_root.as_os_str(),
            "--profile".as_ref(),
            "parity".as_ref(),
            "--scripting".as_ref(),
            "enabled".as_ref(),
        ]);
        if !run.success() {
            failures.push(format!("{}: CLI failed: {}", route.label(), run.describe()));
            continue;
        }
        let cli = std::fs::read(&output)
            .unwrap_or_else(|e| panic!("{}: CLI wrote no output: {e}", route.label()));
        if cli != library {
            failures.push(format!(
                "{}: CLI bytes differ from the library's: {}",
                route.label(),
                describe(&cli, &library)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} route(s) differ between the CLI and the library:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
