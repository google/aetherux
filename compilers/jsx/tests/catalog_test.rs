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

//! Diagnostic-catalog completeness (`REFACTOR_PLAN.md` item 0.5): every code
//! the compiler's production code can emit has a fixture under
//! `testdata/fixtures/diagnostics/` that produces it, and every code a
//! fixture names exists in the catalog. This is what makes a code deletable:
//! when a stage retires a lowering and the code it reported, the fixture
//! that produced it goes red and comes out with it (as `AE1065` did in 5.1).
//!
//! The scan is over production code only (each `src/*.rs` before its first
//! `#[cfg(test)]`), by the token `DiagnosticCode::<Variant>`; a code that only
//! appears in tests is not one the compiler emits.

mod support;

use std::collections::{BTreeMap, BTreeSet};

use aether_compiler::aether_web_ssr::DiagnosticCode;

/// Codes production code references that no source can be written to
/// produce, each with why. Kept short on purpose; an entry here is a code
/// the test cannot protect.
const NOT_REACHABLE_FROM_SOURCE: &[(&str, &str)] = &[
    ("AE1000", "the compile thread failed to start or panicked: an internal failure, not a property of any source"),
];

/// Variant name -> code, for the whole catalog.
fn catalog() -> BTreeMap<String, String> {
    DiagnosticCode::ALL.iter().map(|c| (format!("{c:?}"), c.as_str().to_owned())).collect()
}

/// Every code named as `DiagnosticCode::<Variant>` in production code.
fn emittable_codes() -> BTreeSet<String> {
    let catalog = catalog();
    let src = support::crate_dir().join("src");
    let mut out = BTreeSet::new();
    for path in support::files_with_extension(&src, "rs") {
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
        for line in support::production_lines(&text) {
            let mut rest = line;
            while let Some(at) = rest.find("DiagnosticCode::") {
                rest = &rest[at + "DiagnosticCode::".len()..];
                let end = rest
                    .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                    .unwrap_or(rest.len());
                if let Some(code) = catalog.get(&rest[..end]) {
                    out.insert(code.clone());
                }
                rest = &rest[end..];
            }
        }
    }
    assert!(
        out.len() >= 40,
        "the scan found only {} codes in production code; is `src/` in runfiles?",
        out.len()
    );
    out
}

#[test]
fn every_code_the_compiler_can_emit_has_a_fixture_that_expects_it() {
    let emittable = emittable_codes();
    let covered: BTreeSet<String> = support::fixtures("diagnostics")
        .iter()
        .flat_map(|f| f.directives.expect.iter().cloned())
        .collect();
    let allowlisted: BTreeSet<String> =
        NOT_REACHABLE_FROM_SOURCE.iter().map(|(c, _)| (*c).to_owned()).collect();

    let missing: Vec<&String> =
        emittable.iter().filter(|c| !covered.contains(*c) && !allowlisted.contains(*c)).collect();
    assert!(
        missing.is_empty(),
        "{} code(s) the compiler can emit have no fixture that expects them:\n  {}\n\
         Add testdata/fixtures/diagnostics/<CODE>_<what>.tsx with a `// @expect: <CODE>` header \
         (see tests/support/mod.rs for the format) that makes the compiler report it.",
        missing.len(),
        missing.iter().map(|c| c.as_str()).collect::<Vec<_>>().join("\n  ")
    );

    // The allowlist stays honest: each entry is a code production code still
    // names, and none of them has quietly become reachable.
    for (code, why) in NOT_REACHABLE_FROM_SOURCE {
        assert!(
            emittable.contains(*code),
            "{code} is allowlisted ({why}) but production code no longer names it; drop the entry"
        );
        assert!(
            !covered.contains(*code),
            "{code} is allowlisted ({why}) but a fixture expects it; drop the entry"
        );
    }
}

/// Each diagnostics fixture produces what it says.
#[test]
fn diagnostics_fixtures_behave_as_marked() {
    support::check_group("diagnostics");
}

/// A typo in a fixture header would otherwise test nothing.
#[test]
fn every_code_a_fixture_names_is_in_the_catalog() {
    let codes: BTreeSet<&str> = DiagnosticCode::ALL.iter().map(|c| c.as_str()).collect();
    let mut unknown = Vec::new();
    for fixture in support::all_fixtures() {
        for code in fixture.directives.expect.iter().chain(&fixture.directives.forbid) {
            if !codes.contains(code.as_str()) {
                unknown.push(format!("{}: {code}", fixture.label()));
            }
        }
    }
    assert!(
        unknown.is_empty(),
        "fixture headers name codes that are not in the catalog:\n  {}",
        unknown.join("\n  ")
    );
}
