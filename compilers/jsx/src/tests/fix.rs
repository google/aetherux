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

//! `aether fix` (`crate::fix`): the machine-applicable edits findings carry,
//! the proof behind each, and the loop that applies them.

use super::*;
use crate::fix::{first_parse_error, jsx_child_strings, plan_parse_fixes};
use aether_common::CodeReplacement;
use oxc_span::SourceType;

const APP: &str = "/app/App.tsx";

fn screen(body: &str) -> String {
    format!("export default function App() {{\n  return (\n    <Box id=\"root\">\n{body}\n    </Box>\n  );\n}}\n")
}

fn fix_with(source: &str, files: &[(&str, &str)]) -> FixOutcome {
    let files: HashMap<PathBuf, String> =
        files.iter().map(|(p, t)| (PathBuf::from(p), (*t).to_owned())).collect();
    let resolver = MemoryFileResolver::new(files);
    let opts = CompileOptions {
        profile: CompilerProfile::Parity,
        scripting: true,
        trust: Trust::Trusted,
        resolve_dir: Some(Path::new("/app")),
        initial_state: None,
        component_libraries: &[],
    };
    fix_source(Path::new(APP), source, &resolver, &opts, &FixOptions::default())
}

fn fix(source: &str) -> FixOutcome {
    fix_with(source, &[])
}

#[track_caller]
fn assert_fixed(before_body: &str, after_body: &str, code: &str) {
    let out = fix(&screen(before_body));
    assert_eq!(out.source, screen(after_body), "applied: {:?}", out.applied);
    assert!(out.compiled, "still fails: {:?}", out.diagnostics);
    assert!(out.applied.iter().all(|a| a.code == code), "{:?}", out.applied);
    assert!(!out.applied.is_empty());
    // Idempotent: the fixed source has nothing left to fix.
    let again = fix(&out.source);
    assert!(again.applied.is_empty(), "{:?}", again.applied);
}

#[test]
fn a_less_than_sign_in_text_is_kept_as_text() {
    assert_fixed(
        r#"      <Text id="t">x < 5 and y <= 3</Text>"#,
        r#"      <Text id="t">x {"<"} 5 and y {"<"}= 3</Text>"#,
        "AE1001",
    );
}

#[test]
fn an_arrow_and_a_stray_brace_in_text_are_kept_as_text() {
    assert_fixed(
        r#"      <Text id="t">meet -> meat } done</Text>"#,
        r#"      <Text id="t">meet -{">"} meat {"}"} done</Text>"#,
        "AE1001",
    );
}

#[test]
fn tex_math_that_does_not_parse_becomes_one_string() {
    assert_fixed(
        r#"      <Text id="t">So $\frac{S'P}{SP} = e$ holds.</Text>"#,
        r#"      <Text id="t">So {"$\\frac{S'P}{SP} = e$"} holds.</Text>"#,
        "AE1001",
    );
}

#[test]
fn every_tex_hazard_in_the_file_is_fixed_in_one_round() {
    let out = fix(&screen(
        r#"      <Text id="a">grip $f_{s,\max}$ rises</Text>
      <Text id="b">and $\mu_s mg\cos\theta$ with $d_{\min}$ too</Text>"#,
    ));
    assert!(out.compiled, "{:?}", out.diagnostics);
    assert_eq!(out.rounds, 1, "{:?}", out.applied);
    assert_eq!(
        out.source,
        screen(
            r#"      <Text id="a">grip {"$f_{s,\\max}$"} rises</Text>
      <Text id="b">and $\mu_s mg\cos\theta$ with {"$d_{\\min}$"} too</Text>"#
        )
    );
}

#[test]
fn the_first_ae1001_carries_the_edit_and_later_hazards_get_their_own() {
    let src = screen(
        r#"      <Text id="a">x < 5</Text>
      <Text id="b">a -> b</Text>"#,
    );
    let mut sink = DiagnosticSink::new();
    let nothing = MemoryFileResolver::new(HashMap::new());
    let opts = CompileOptions { profile: CompilerProfile::Parity, ..CompileOptions::default() };
    assert!(compile(Source::Text { text: &src, path: Path::new(APP) }, &nothing, &opts, &mut sink)
        .is_err());
    let ae1001: Vec<_> = sink
        .diagnostics()
        .iter()
        .filter(|d| d.code == "AE1001" && d.replacement.is_some())
        .collect();
    assert_eq!(ae1001.len(), 2, "{:?}", sink.diagnostics());
    assert!(ae1001.iter().all(|d| d.suggested_fix.is_some()));
    let edits: Vec<CodeReplacement> = ae1001.iter().filter_map(|d| d.replacement.clone()).collect();
    let (fixed, taken) = CodeReplacement::apply_all(&src, &edits);
    assert_eq!(taken.len(), 2);
    assert!(fixed.contains(r#"x {"<"} 5"#) && fixed.contains(r#"a -{">"} b"#), "{fixed}");
}

#[test]
fn tex_math_that_parses_but_renders_wrong_is_ae1101() {
    let before = r#"      <Text id="t">We have $x^{2}$ here</Text>"#;
    let out = fix(&screen(before));
    assert!(out.compiled_before);
    assert_eq!(out.applied.len(), 1, "{:?}", out.applied);
    assert_eq!(out.applied[0].code, "AE1101");
    assert_eq!(out.source, screen(r#"      <Text id="t">We have {"$x^{2}$"} here</Text>"#));
}

#[test]
fn a_tex_command_outside_dollars_is_ae1101_too() {
    // `a` and `b` are not bound: the source does not compile until fixed.
    assert_fixed(
        r#"      <Text id="t">ratio \frac{a}{b} here</Text>"#,
        r#"      <Text id="t">ratio {"\\frac{a}{b}"} here</Text>"#,
        "AE1101",
    );
}

#[test]
fn a_price_before_an_interpolation_is_not_math() {
    let src = "export default function App() {\n  const total = 5;\n  const n = 2;\n  return <Text id=\"t\">Total: ${total} for x_{n} items</Text>;\n}\n";
    let out = fix(src);
    assert!(out.applied.is_empty(), "{:?}", out.applied);
    assert!(out.diagnostics.iter().all(|d| d.code != "AE1101"), "{:?}", out.diagnostics);
}

#[test]
fn a_component_used_but_not_imported_gets_its_import() {
    let lib = "export function Card({ label }) {\n  return <Text>{label}</Text>;\n}\nexport function Other() {\n  return <Text>other</Text>;\n}\n";
    let app = "import { Other } from './lib';\n\nexport default function App() {\n  return (\n    <Box>\n      <Other />\n      <Card label=\"x\" />\n      <Card label=\"y\" />\n    </Box>\n  );\n}\n";
    let out = fix_with(app, &[("/app/lib.tsx", lib)]);
    assert!(!out.compiled_before);
    assert!(out.compiled, "{:?}", out.diagnostics);
    assert!(out.source.starts_with("import { Other, Card } from './lib';\n"), "{}", out.source);
    assert_eq!(out.applied.len(), 1, "{:?}", out.applied);
    assert_eq!(out.applied[0].code, "AE1047");
}

#[test]
fn a_name_two_imported_modules_export_is_not_guessed() {
    let card = "export function Card() {\n  return <Text>a</Text>;\n}\nexport function A() {\n  return <Text>a</Text>;\n}\n";
    let other = "export function Card() {\n  return <Text>b</Text>;\n}\nexport function B() {\n  return <Text>b</Text>;\n}\n";
    let app = "import { A } from './a';\nimport { B } from './b';\n\nexport default function App() {\n  return (\n    <Box>\n      <A />\n      <B />\n      <Card />\n    </Box>\n  );\n}\n";
    let out = fix_with(app, &[("/app/a.tsx", card), ("/app/b.tsx", other)]);
    assert!(out.applied.is_empty(), "{:?}", out.applied);
    assert!(out.diagnostics.iter().any(|d| d.code == "AE1047" && d.replacement.is_none()));
}

#[test]
fn a_built_in_imported_from_a_module_that_lacks_it_is_unimported() {
    let lib = "export function MiroCard({ children }) {\n  return <Box>{children}</Box>;\n}\n";
    // `Chip` is a built-in; the module does not export it.
    let app = "import { MiroCard, Chip } from './lib';\n\nexport default function App() {\n  return (\n    <MiroCard>\n      <Chip>tag</Chip>\n    </MiroCard>\n  );\n}\n";
    let out = fix_with(app, &[("/app/lib.tsx", lib)]);
    assert!(!out.compiled_before);
    assert!(out.compiled, "{:?}", out.diagnostics);
    assert!(out.source.starts_with("import { MiroCard } from './lib';\n"), "{}", out.source);
    assert_eq!(out.applied.len(), 1, "{:?}", out.applied);
    assert_eq!(out.applied[0].code, "AE1047");

    // Its only specifier: the whole import goes.
    let only = "import { Chip } from './lib';\nimport { MiroCard } from './lib';\n\nexport default function App() {\n  return <MiroCard><Chip>tag</Chip></MiroCard>;\n}\n";
    let out = fix_with(only, &[("/app/lib.tsx", lib)]);
    assert!(out.compiled, "{:?}", out.diagnostics);
    assert!(out.source.starts_with("import { MiroCard } from './lib';\n"), "{}", out.source);
}

#[test]
fn a_component_a_module_lacks_that_is_not_a_built_in_is_not_unimported() {
    let lib = "export function MiroCard() {\n  return <Box />;\n}\n";
    let app = "import { MiroCard, Tile } from './lib';\n\nexport default function App() {\n  return (\n    <Box>\n      <MiroCard />\n      <Tile />\n    </Box>\n  );\n}\n";
    let out = fix_with(app, &[("/app/lib.tsx", lib)]);
    assert!(out.applied.is_empty(), "{:?}", out.applied);
    assert!(!out.compiled);
}

#[test]
fn an_attribute_set_to_default_is_left_out() {
    assert_fixed(
        r#"      <Button id="b" size="default" variant='default'>Go</Button>"#,
        r#"      <Button id="b">Go</Button>"#,
        "AE1066",
    );
}

#[test]
fn a_syntax_error_that_is_not_a_text_hazard_is_left_alone() {
    let src = screen(r#"      <Text id="t">mismatched</Box>"#);
    let out = fix(&src);
    assert!(out.applied.is_empty());
    assert!(!out.compiled);
    assert_eq!(out.source, src);
}

#[test]
fn a_text_hazard_beside_an_unfixable_error_is_not_planned() {
    // The plan must reach a clean parse to prove anything.
    let src = screen("      <Text id=\"a\">x < 5</Text>\n      <Text id=\"b\">ok</Box>");
    assert!(plan_parse_fixes(&src, SourceType::tsx()).is_empty());
}

/// A tiny deterministic generator, so the property cases are reproducible.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn text(&mut self, alphabet: &[char], max_len: u64) -> String {
        let len = 1 + self.next() % max_len;
        (0..len).map(|_| alphabet[(self.next() % alphabet.len() as u64) as usize]).collect()
    }
}

/// Applies `plan`'s edits to `src`, checks they parse and that each edit's
/// string child holds exactly the characters it replaced, and returns the
/// fixed text.
#[track_caller]
fn check_plan(src: &str) -> Option<String> {
    let plan = plan_parse_fixes(src, SourceType::tsx());
    if plan.is_empty() {
        return None;
    }
    let edits: Vec<CodeReplacement> = plan.iter().map(|p| p.edit.clone()).collect();
    let (fixed, taken) = CodeReplacement::apply_all(src, &edits);
    assert_eq!(taken.len(), edits.len(), "edits overlap for {src:?}");
    assert!(first_parse_error(&fixed, SourceType::tsx()).is_none(), "{src:?} -> {fixed:?}");
    let strings = jsx_child_strings(&fixed, SourceType::tsx()).unwrap_or_default();
    let mut shift: isize = 0;
    for e in &edits {
        let at = (e.start_offset as isize + shift) as usize;
        assert_eq!(
            strings.get(&at).map(String::as_str),
            Some(&src[e.start_offset..e.end_offset]),
            "{src:?} -> {fixed:?}"
        );
        shift += e.replacement_text.len() as isize - (e.end_offset - e.start_offset) as isize;
    }
    Some(fixed)
}

#[test]
fn every_planned_edit_keeps_exactly_the_characters_it_replaces() {
    let alphabet = ['a', 'b', ' ', '<', '>', '{', '}', '$', '\\', '^', '_', '\'', '"', '=', '1', ',', 'f'];
    let mut rng = Lcg(0x5eed);
    let mut planned = 0;
    for _ in 0..600 {
        let texts: Vec<String> = (0..1 + rng.next() % 3).map(|_| rng.text(&alphabet, 20)).collect();
        let body: String =
            texts.iter().map(|t| format!("      <Text>{t}</Text>\n")).collect();
        if check_plan(&screen(&body)).is_some() {
            planned += 1;
        }
    }
    assert!(planned > 20, "only {planned} cases were planned");
}

#[test]
fn text_without_braces_renders_exactly_what_was_written_once_fixed() {
    // No braces: every hazard is `<` or `>`, and a planned fix must render
    // the whole text verbatim.
    let alphabet = ['a', ' ', '<', '>', '=', '1', '-', '$'];
    let mut rng = Lcg(0xfeed);
    let mut planned = 0;
    for _ in 0..600 {
        let text = rng.text(&alphabet, 16);
        let Some(fixed) = check_plan(&screen(&format!("      <Text>{text}</Text>"))) else {
            continue;
        };
        planned += 1;
        let start = fixed.find("<Text>").map_or(0, |i| i + "<Text>".len());
        let end = fixed.rfind("</Text>").unwrap_or(fixed.len());
        let rendered = fixed[start..end].replace("{\"<\"}", "<").replace("{\">\"}", ">");
        assert_eq!(rendered, text, "{fixed}");
    }
    assert!(planned > 20, "only {planned} cases were planned");
}
