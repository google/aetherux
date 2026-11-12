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

//! The binding language's vocabulary (`src/expr/vocab.rs`; `REFACTOR_PLAN.md`
//! 1.11) held against everything the compiler emits: every `Call.function`
//! name in every binding of every route golden and every fixture is in the
//! table, and every such binding prints through the web emitter
//! (`client/web/ssr/src/expr.rs`) as JavaScript a browser can evaluate -- it
//! parses, it contains no `(void 0)` placeholder, and it calls no free
//! function the page does not define. Hermetic: no `node`.
//!
//! What the native evaluator still lacks is `vocab::missing_on_native`,
//! pinned in the module's own tests and quoted in the README.
//!
//! The README's *Binding language* section is `vocab::render_markdown()`,
//! held equal here; `AETHER_UPDATE_GOLDENS=1` writes the README with the
//! section refreshed (to the test's undeclared outputs under Bazel).

mod support;

use aether_compiler::expr::vocab;
use expr_rust_proto::ExprView;
use layout_rust_proto::{UINodeView, UIScreen};
use oxc_span::GetSpan;
use protobuf::Parse;
use std::collections::BTreeMap;

const README: &str = "README.md";
const SECTION_BEGIN: &str = "<!-- vocab:begin -->\n";
const SECTION_END: &str = "<!-- vocab:end -->";

fn update_mode() -> bool {
    std::env::var_os("AETHER_UPDATE_GOLDENS").is_some_and(|v| !v.is_empty() && v != "0")
}

/// The README's *Binding language* section is the table, rendered.
#[test]
fn the_readme_binding_language_section_is_rendered_from_the_table() {
    let path = support::crate_dir().join(README);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!("cannot read {} ({e}); is it in the test's data?", path.display())
    });
    let start = text.find(SECTION_BEGIN).expect("README.md has `<!-- vocab:begin -->`")
        + SECTION_BEGIN.len();
    let end = start
        + text[start..]
            .find(SECTION_END)
            .expect("README.md has `<!-- vocab:end -->` after `begin`");
    let rendered = vocab::render_markdown();
    if update_mode() {
        let refreshed = format!("{}{rendered}{}", &text[..start], &text[end..]);
        let out = match std::env::var("TEST_UNDECLARED_OUTPUTS_DIR") {
            Ok(dir) => std::path::Path::new(&dir).join(README),
            Err(_) => path.clone(),
        };
        std::fs::write(&out, refreshed).expect("the refreshed README is writable");
        panic!(
            "AETHER_UPDATE_GOLDENS is set: wrote the README with its *Binding language* section refreshed to {}. Copy it over {README} and rerun without the variable.",
            out.display()
        );
    }
    let section = &text[start..end];
    if section != rendered {
        let at = support::first_byte_difference(section.as_bytes(), rendered.as_bytes());
        let line = rendered[..at.min(rendered.len())].matches('\n').count() + 1;
        panic!(
            "the README's *Binding language* section is out of date with src/expr/vocab.rs (first difference at byte {at}, line {line} of the section). Refresh it with AETHER_UPDATE_GOLDENS=1."
        );
    }
}

/// Every binding under the screen's root, as `(node id, key, expression)`.
fn bindings<'s>(screen: &'s UIScreen) -> Vec<(String, String, ExprView<'s>)> {
    fn walk<'s>(node: UINodeView<'s>, out: &mut Vec<(String, String, ExprView<'s>)>) {
        let id = node.id().to_str().unwrap_or("?").to_owned();
        for b in node.state_bindings().iter() {
            out.push((id.clone(), aether_style_kv::effective_binding_key(b).to_owned(), b.ast()));
        }
        for child in node.children().iter() {
            walk(child, out);
        }
    }
    let mut out = Vec::new();
    if screen.has_root() {
        walk(screen.root(), &mut out);
    }
    out
}

/// The function names of an expression tree that are not in the vocabulary.
fn unknown_names(expr: &ExprView<'_>) -> Vec<String> {
    let mut atoms = Vec::new();
    support::expr_atoms(expr, &mut atoms);
    atoms
        .iter()
        .filter_map(|a| a.strip_prefix("fn:"))
        .filter(|name| !vocab::is_known(name))
        .map(str::to_owned)
        .collect()
}

/// Names a manifest closure may reach without defining them: the JavaScript
/// globals the emitter prints, its three parameters, and the aliases
/// `generate_manifest_js_from_entries_with_vars` declares when a body names
/// them. The list is exactly what the emitter can print: the four free
/// functions of the vocabulary, the two namespaces, `Array` (for
/// `Array.isArray` around a comprehension) and the three constant names.
/// Every other free call prints through `Aether.helpers`, so a name added
/// here would have to be added to the emitter first.
const REACHABLE: &[&str] = &[
    "Math",
    "Date",
    "Array",
    "RegExp",
    "Number",
    "parseFloat",
    "parseInt",
    "String",
    "Boolean",
    "encodeURIComponent",
    "undefined",
    "NaN",
    "Infinity",
    "__ae_state",
    "__ae_props",
    "Aether",
    "sys",
    "navigateTo",
    "errors",
    "touched",
];

/// Why the web emitter's JavaScript for `expr` would not run in a manifest
/// closure, or `None` when it would.
fn web_problem(expr: &ExprView<'_>) -> Option<String> {
    let js = aether_web_ssr::expr::proto_ast_to_js_body(expr);
    if js.contains("(void 0)") {
        return Some(format!("prints `(void 0)` for part of it: {js}"));
    }
    // A binding's calls are all vocabulary, and the vocabulary prints as the
    // language's own operators, methods and namespaces. The helper registry
    // is where the emitter sends a free function it does not know, so its
    // name here means a vocabulary word fell through to it.
    if js.contains("Aether.helpers.") {
        return Some(format!("prints a vocabulary word as a helper call: {js}"));
    }
    let wrapped =
        format!("function __ae_binding(__ae_state, __ae_props, Aether) {{\n  return ({js});\n}}");
    let allocator = oxc_allocator::Allocator::default();
    let parsed = oxc_parser::Parser::new(&allocator, &wrapped, oxc_span::SourceType::cjs()).parse();
    if let Some(d) = parsed.diagnostics.first() {
        return Some(format!("does not parse ({d}): {js}"));
    }
    let built = oxc_semantic::SemanticBuilder::new()
        .with_check_syntax_error(true)
        .with_build_nodes(true)
        .build(&parsed.program);
    if let Some(d) = built.diagnostics.errors().next() {
        return Some(format!("is not valid JavaScript ({d}): {js}"));
    }
    let semantic = built.semantic;
    let scoping = semantic.scoping();
    let nodes = semantic.nodes();
    let mut called = Vec::new();
    for (name, references) in scoping.root_unresolved_references().iter() {
        if REACHABLE.contains(&name.as_str()) {
            continue;
        }
        for reference_id in references.iter() {
            let node_id = scoping.get_reference(*reference_id).node_id();
            if let oxc_ast::AstKind::CallExpression(call) = nodes.parent_kind(node_id) {
                if call.callee.span() == nodes.kind(node_id).span() {
                    called.push(name.to_string());
                }
            }
        }
    }
    if called.is_empty() {
        None
    } else {
        called.sort();
        called.dedup();
        Some(format!("calls `{}`, which nothing on the page defines: {js}", called.join("`, `")))
    }
}

#[test]
fn every_route_golden_binding_is_in_the_vocabulary_and_runs_on_the_web() {
    let goldens = support::files_with_extension(&support::golden_dir(), "pb");
    assert!(goldens.len() >= 20, "route goldens collapsed: {} found", goldens.len());
    let mut failures = Vec::new();
    let mut checked = 0usize;
    let mut census: BTreeMap<String, usize> = BTreeMap::new();
    for path in &goldens {
        let bytes =
            std::fs::read(path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
        let screen = UIScreen::parse(&bytes)
            .unwrap_or_else(|e| panic!("{} does not parse as a UIScreen: {e}", path.display()));
        for (id, key, expr) in bindings(&screen) {
            checked += 1;
            let mut atoms = Vec::new();
            support::expr_atoms(&expr, &mut atoms);
            for name in atoms.iter().filter_map(|a| a.strip_prefix("fn:")) {
                *census.entry(name.to_owned()).or_default() += 1;
            }
            let unknown = unknown_names(&expr);
            if !unknown.is_empty() {
                failures.push(format!(
                    "{} {id}.{key}: emits `{}`, not in the vocabulary",
                    path.display(),
                    unknown.join("`, `")
                ));
            }
            if let Some(problem) = web_problem(&expr) {
                failures.push(format!("{} {id}.{key}: {problem}", path.display()));
            }
        }
    }
    println!("route corpus function census: {census:?}");
    assert!(checked > 0, "no golden carries any binding; the gate is checking nothing");
    assert!(failures.is_empty(), "{} binding(s) fail:\n{}", failures.len(), failures.join("\n"));
}

#[test]
fn every_fixture_binding_is_in_the_vocabulary_and_runs_on_the_web() {
    let mut failures = Vec::new();
    let mut checked = 0usize;
    for fixture in support::all_fixtures() {
        if fixture.directives.known_gap.is_some() {
            continue;
        }
        for profile in support::PROFILES {
            let compiled = support::compile_with(&fixture, &fixture.options_with_profile(profile));
            let Some(screen) = compiled.screen() else { continue };
            for (id, key, expr) in bindings(&screen) {
                checked += 1;
                let unknown = unknown_names(&expr);
                if !unknown.is_empty() {
                    failures.push(format!(
                        "{} [{profile}] {id}.{key}: emits `{}`, not in the vocabulary",
                        fixture.label(),
                        unknown.join("`, `")
                    ));
                }
                if let Some(problem) = web_problem(&expr) {
                    failures.push(format!("{} [{profile}] {id}.{key}: {problem}", fixture.label()));
                }
            }
        }
    }
    assert!(checked > 0, "no fixture emits any binding; the gate is checking nothing");
    assert!(failures.is_empty(), "{} binding(s) fail:\n{}", failures.len(), failures.join("\n"));
}

/// `defects/vocabulary_web.tsx` writes one binding per name whose web form
/// was wrong before 1.11; each comes out as the JavaScript a browser has.
#[test]
fn the_web_forms_of_the_vocabulary() {
    let fixture = support::fixtures("defects")
        .into_iter()
        .find(|f| f.label() == "defects/vocabulary_web.tsx")
        .expect("defects/vocabulary_web.tsx exists");
    let compiled = support::compile(&fixture);
    let screen = compiled.screen().expect("compiles");
    let all = bindings(&screen);
    let js_of = |id: &str| -> String {
        let (_, _, expr) = all.iter().find(|(node, _, _)| node == id).unwrap_or_else(|| {
            panic!(
                "`{id}` has a binding; nodes with bindings: {:?}",
                all.iter().map(|(n, _, _)| n).collect::<Vec<_>>()
            )
        });
        aether_web_ssr::expr::proto_ast_to_js_body(expr)
    };
    let expectations: &[(&str, &str)] = &[
        ("rem", " % ("),
        ("neg", "-("),
        ("sqrt", "Math.sqrt("),
        ("pow", "Math.pow("),
        ("pow2", "Math.pow("),
        ("trunc", "Math.trunc("),
        ("spread_min", "Math.min(...[].concat("),
        ("now", "Date.now()"),
        ("parsed", "Date.parse("),
        ("year", ").getFullYear()"),
        ("formatted", "Aether.formatDateTime("),
        ("sliced", "?.slice("),
        ("has", "?.includes("),
        ("coalesced", " ?? "),
        ("indexed", "?.["),
        ("count", "?.length"),
        ("not", "!("),
    ];
    let mut failures = Vec::new();
    for (id, needle) in expectations {
        let js = js_of(id);
        if !js.contains(needle) {
            failures.push(format!("`{id}` should print with `{needle}`, prints {js}"));
        }
        if let Some(problem) =
            web_problem(all.iter().find(|(n, _, _)| n == id).map(|(_, _, e)| e).unwrap())
        {
            failures.push(format!("`{id}` {problem}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
