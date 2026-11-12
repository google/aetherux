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

//! The JS validity gate (`REFACTOR_PLAN.md` item 0.7): every script the
//! compiler ships -- the `script_module` inlined as `<script type="module">`
//! and every action's `script_payload`, wrapped as the runtime wraps it --
//! re-parses with `oxc_parser`, for every checked-in route golden and every
//! fixture. Hermetic: no `node`.
//!
//! A script that does not parse is not a degraded page, it is a dead one: the
//! module fails as a whole, and with it every handler on the route. The
//! defects fixtures that exist to show this (`@known-gap`) are excluded here
//! and pinned, inverted, by `tests/defects_test.rs`.

mod support;

use layout_rust_proto::UIScreen;
use protobuf::Parse;
use support::emitted_scripts;

#[test]
fn every_route_golden_script_parses() {
    let goldens = support::files_with_extension(&support::golden_dir(), "pb");
    assert!(goldens.len() >= 20, "route goldens collapsed: {} found", goldens.len());
    let mut failures = Vec::new();
    let mut scripts = 0usize;
    for path in &goldens {
        let bytes =
            std::fs::read(path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
        let screen = UIScreen::parse(&bytes)
            .unwrap_or_else(|e| panic!("{} does not parse as a UIScreen: {e}", path.display()));
        for script in emitted_scripts(&screen) {
            scripts += 1;
            if let Some(error) = script.parse_error() {
                failures.push(format!("{} {}: {error}", path.display(), script.label));
            }
        }
    }
    assert!(scripts > 0, "no golden carries any script; the gate is checking nothing");
    assert!(
        failures.is_empty(),
        "{} emitted script(s) do not parse:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn every_fixture_script_parses() {
    let mut failures = Vec::new();
    let mut checked = 0usize;
    for fixture in support::all_fixtures() {
        if fixture.directives.known_gap.is_some() {
            continue;
        }
        for profile in support::PROFILES {
            let compiled = support::compile_with(&fixture, &fixture.options_with_profile(profile));
            let Some(screen) = compiled.screen() else { continue };
            for script in emitted_scripts(&screen) {
                checked += 1;
                if let Some(error) = script.parse_error() {
                    failures.push(format!(
                        "{} [{profile}] {}: {error}\n{}",
                        fixture.label(),
                        script.label,
                        script.text
                    ));
                }
            }
        }
    }
    assert!(checked > 0, "no fixture emits any script; the gate is checking nothing");
    assert!(
        failures.is_empty(),
        "{} emitted script(s) do not parse:\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}
