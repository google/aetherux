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

//! The conformance corpus (6.4): `testdata/conformance/expression_corpus.json`,
//! generated from the cases in `src/expr/vocab.rs` and kept equal to them.
//!
//! For every case the table carries, this test writes the expression into a
//! screen -- one `useState` per state key, seeded with the key's JSON value,
//! and `<Text id="c">{source}</Text>` -- compiles it under `strict` with no
//! finding allowed, and takes the binding the text node carries. The corpus
//! records the case (`source`, `state`, `expected`, whether JavaScript agrees,
//! which platforms carry the row) together with that binding as proto JSON,
//! the shape core's `json_to_proto_ast` reads. The evaluators are tested
//! against the file, not the table, in core's `aether_core_test`
//! (`ast_evaluator.rs`, `mod conformance`): the Boa engine as the oracle for
//! `js_faithful` cases, core over a state store seeded the way the mobile
//! client seeds it, and the web emitter's JavaScript run in Boa over the state
//! as JSON. The known disagreements live beside the corpus in
//! `known_gaps.json`, each with its reason; a gap that heals fails that test
//! until its line is removed.
//!
//! Regenerate after changing a case:
//!
//! ```text
//! bazel test //compilers/jsx:aether_compiler_conformance_test \
//!     --test_env=AETHER_UPDATE_GOLDENS=1 --test_output=errors
//! ```
//!
//! then copy `expression_corpus.json` from the test's undeclared outputs into
//! `testdata/conformance/` (`testdata/update_goldens.sh` does the same for the
//! route goldens).
//!
//! `state` and `expected` are copied into the corpus as the table spells
//! them, never through a parsed number: this build's `serde_json` parses
//! floats inexactly (no `float_roundtrip`), and `0.19999999999999998` would
//! come out as `0.2`.

use aether_compiler::expr::vocab::{self, Case};
use aether_compiler::{
    compile, CompileOptions, CompilerProfile, DiagnosticSink, MemoryFileResolver, Source, Trust,
};
use layout_rust_proto::UIScreen;
use protobuf::Parse;
use serde_json::value::RawValue;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

mod support;

const CORPUS_FILE: &str = "testdata/conformance/expression_corpus.json";

fn update_mode() -> bool {
    std::env::var_os("AETHER_UPDATE_GOLDENS").is_some_and(|v| !v.is_empty() && v != "0")
}

/// Where update mode writes: the test's undeclared outputs under Bazel, the
/// source tree under cargo.
fn update_path() -> PathBuf {
    match std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
        Ok(out) => Path::new(&out).join("expression_corpus.json"),
        Err(_) => support::crate_dir().join(CORPUS_FILE),
    }
}

/// The screen a case compiles as: its state as `useState` seeds, in key
/// order, and the expression as the one bound text.
fn screen_for(case: &Case) -> String {
    let state: BTreeMap<String, &RawValue> =
        serde_json::from_str(case.state).expect("every_case_is_well_formed checked the state");
    let mut hooks = String::new();
    for (key, value) in &state {
        // JSON is JavaScript here: every value the table writes is a
        // literal `useState` folds, seeded with the table's own text.
        hooks.push_str(&format!("  const [{key}] = useState({});\n", value.get()));
    }
    format!(
        "export default function App() {{\n{hooks}  return (\n    <Box id=\"root\">\n      <Text id=\"c\">{{{}}}</Text>\n    </Box>\n  );\n}}\n",
        case.source
    )
}

/// The value column as the corpus writes it: the table's JSON text as is,
/// or a tagged special for the four values JSON cannot spell.
fn expected_text(expected: &str) -> String {
    match expected {
        "NaN" | "Infinity" | "-Infinity" | "undefined" => {
            serde_json::json!({ "$special": expected }).to_string()
        }
        other => {
            serde_json::from_str::<Value>(other)
                .expect("every_case_is_well_formed checked expected");
            other.to_owned()
        }
    }
}

/// One corpus entry, in field order, one line per field.
struct Entry {
    id: String,
    row: &'static str,
    case: &'static Case,
    platforms: Vec<&'static str>,
    ast: Value,
}

impl Entry {
    fn render(&self) -> String {
        serde_json::from_str::<Value>(self.case.state)
            .expect("every_case_is_well_formed checked the state");
        format!(
            "    {{\n      \"id\": {},\n      \"row\": {},\n      \"source\": {},\n      \"state\": {},\n      \"expected\": {},\n      \"js_faithful\": {},\n      \"platforms\": {},\n      \"ast\": {}\n    }}",
            Value::String(self.id.clone()),
            Value::String(self.row.to_owned()),
            Value::String(self.case.source.to_owned()),
            self.case.state,
            expected_text(self.case.expected),
            self.case.js_faithful,
            serde_json::to_string(&self.platforms).expect("strings"),
            self.ast
        )
    }
}

/// Compiles every case and returns the corpus text, panicking with every
/// case that does not compile clean.
fn generate() -> String {
    let opts = CompileOptions {
        profile: CompilerProfile::Strict,
        scripting: false,
        trust: Trust::Trusted,
        ..CompileOptions::default()
    };
    let nothing = MemoryFileResolver::new(HashMap::new());
    let mut entries = Vec::new();
    let mut failures = Vec::new();
    let mut per_row: HashMap<&str, usize> = HashMap::new();
    for (row, case) in vocab::all_cases() {
        let n = per_row.entry(row).or_default();
        *n += 1;
        let id = format!("{row}#{n}");
        let text = screen_for(case);
        let mut sink = DiagnosticSink::new();
        let path = format!("{}.tsx", id.replace(['#', '?', ':', '[', ']', '_'], "_"));
        let result = compile(
            Source::Text { text: &text, path: Path::new(&path) },
            &nothing,
            &opts,
            &mut sink,
        );
        let bytes = match result {
            Ok(bytes) if sink.is_empty() => bytes,
            Ok(_) => {
                failures.push(format!(
                    "{id}: `{}` compiles with findings:\n{}",
                    case.source,
                    sink.to_text()
                ));
                continue;
            }
            Err(e) => {
                failures.push(format!(
                    "{id}: `{}` does not compile: {}",
                    case.source,
                    e.describe(&sink)
                ));
                continue;
            }
        };
        let screen = UIScreen::parse(&bytes).expect("compiled bytes parse as a UIScreen");
        let Some(node) = support::find_node(&screen, "c") else {
            failures.push(format!("{id}: the screen has no node `c`"));
            continue;
        };
        let Some(binding) = node
            .state_bindings()
            .iter()
            .find(|b| aether_style_kv::effective_binding_key(*b) == "value")
        else {
            failures.push(format!(
                "{id}: `{}` left no `value` binding on `c` (folded to a constant, or not bound)",
                case.source
            ));
            continue;
        };
        let platforms = match vocab::spec(row) {
            Some(spec) => spec.platforms.names(),
            None => vec!["native", "web"],
        };
        entries.push(Entry { id, row, case, platforms, ast: support::expr_json(&binding.ast()) });
    }
    assert!(
        failures.is_empty(),
        "{} case(s) do not compile clean:\n{}",
        failures.len(),
        failures.join("\n")
    );
    let body: Vec<String> = entries.iter().map(Entry::render).collect();
    format!(
        "{{\n  \"generated_by\": \"compilers/jsx/tests/conformance_test.rs, from the cases in src/expr/vocab.rs; regenerate with AETHER_UPDATE_GOLDENS=1 (see the test's module comment)\",\n  \"count\": {},\n  \"cases\": [\n{}\n  ]\n}}\n",
        entries.len(),
        body.join(",\n")
    )
}

#[test]
fn the_corpus_is_generated_from_the_table() {
    let generated = generate();
    if update_mode() {
        let path = update_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("output directory is creatable");
        }
        std::fs::write(&path, &generated).expect("corpus is writable");
        panic!(
            "AETHER_UPDATE_GOLDENS is set: wrote the corpus to {}. Copy it to {CORPUS_FILE} and rerun without the variable.",
            path.display()
        );
    }
    let path = support::crate_dir().join(CORPUS_FILE);
    let checked_in = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!("no corpus at {} ({e}); generate it with AETHER_UPDATE_GOLDENS=1", path.display())
    });
    if checked_in != generated {
        let at = support::first_byte_difference(checked_in.as_bytes(), generated.as_bytes());
        let line = generated[..at.min(generated.len())].matches('\n').count() + 1;
        panic!(
            "{CORPUS_FILE} is out of date with src/expr/vocab.rs (first difference at byte {at}, line {line} of the generated text). Regenerate with AETHER_UPDATE_GOLDENS=1."
        );
    }
}

/// Every case's screen is one bound text over state reads and nothing else
/// -- the corpus tests the expression, not the rest of the compiler.
#[test]
fn every_case_compiles_to_one_binding() {
    let text = generate();
    let corpus: Value = serde_json::from_str(&text).expect("the corpus is JSON");
    let cases = corpus["cases"].as_array().expect("cases");
    assert!(cases.len() >= 250, "the table shrank to {} cases", cases.len());
    let ids: std::collections::BTreeSet<&str> =
        cases.iter().map(|c| c["id"].as_str().unwrap()).collect();
    assert_eq!(ids.len(), cases.len(), "case ids are unique");
    for case in cases {
        let ast = &case["ast"];
        assert!(
            ast.is_object() && !ast.as_object().unwrap().is_empty(),
            "{} has an empty ast",
            case["id"]
        );
        let platforms = case["platforms"].as_array().unwrap();
        assert!(!platforms.is_empty(), "{} runs nowhere", case["id"]);
    }
}
