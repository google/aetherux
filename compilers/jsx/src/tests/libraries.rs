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

//! Component libraries (`CompileOptions::component_libraries`): modules whose
//! exported components every file may use as tags without importing them.

use super::*;

const CARD_LIB: &str = "export function Card({ label }) {\n  return <Text>LIB_CARD {label}</Text>;\n}\nexport function Summary() {\n  return <Text>LIB_SUMMARY</Text>;\n}\n";

/// Compiles `app` as `/app/App.tsx` with `files` beside it and `libraries`
/// configured: whether it compiled, its bytes as text, and the findings.
fn compile_with(
    app: &str,
    files: &[(&str, &str)],
    libraries: &[&str],
) -> (bool, String, Vec<AetherDiagnostic>) {
    let files: HashMap<PathBuf, String> =
        files.iter().map(|(p, t)| (PathBuf::from(p), (*t).to_owned())).collect();
    let resolver = MemoryFileResolver::new(files);
    let libraries: Vec<String> = libraries.iter().map(|s| (*s).to_owned()).collect();
    let opts = CompileOptions {
        profile: CompilerProfile::Parity,
        scripting: true,
        trust: Trust::Trusted,
        resolve_dir: Some(Path::new("/app")),
        initial_state: None,
        component_libraries: &libraries,
    };
    let mut sink = DiagnosticSink::new();
    let res = compile(
        Source::Text { text: app, path: Path::new("/app/App.tsx") },
        &resolver,
        &opts,
        &mut sink,
    );
    let text = res.as_ref().map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default();
    (res.is_ok(), text, sink.diagnostics().to_vec())
}

const USES_CARD: &str = "export default function App() {\n  return (\n    <Box>\n      <Card label=\"x\" />\n    </Box>\n  );\n}\n";

#[test]
fn a_library_component_needs_no_import() {
    let (ok, text, diags) =
        compile_with(USES_CARD, &[("/app/components/ui.tsx", CARD_LIB)], &["./components/ui"]);
    assert!(ok, "{diags:?}");
    assert!(text.contains("LIB_CARD"), "the library's Card was not inlined");
    assert!(diags.iter().all(|d| d.code != "AE1047"), "{diags:?}");
}

#[test]
fn without_the_library_the_tag_is_unknown() {
    let (ok, _, diags) = compile_with(USES_CARD, &[("/app/components/ui.tsx", CARD_LIB)], &[]);
    assert!(!ok);
    assert!(diags.iter().any(|d| d.code == "AE1047"), "{diags:?}");
}

#[test]
fn library_specifiers_resolve_from_the_source_root_in_every_file() {
    let row = "export function Row() {\n  return <Card label=\"nested\" />;\n}\n";
    let app = "import { Row } from './screens/deep/Row';\nexport default function App() {\n  return <Row />;\n}\n";
    for spec in ["./components/ui", "/components/ui", "@/components/ui"] {
        let (ok, text, diags) = compile_with(
            app,
            &[("/app/components/ui.tsx", CARD_LIB), ("/app/screens/deep/Row.tsx", row)],
            &[spec],
        );
        assert!(ok, "{spec}: {diags:?}");
        assert!(text.contains("LIB_CARD"), "{spec}");
    }
}

#[test]
fn a_files_own_declaration_wins_over_the_library() {
    let app = "function Card() {\n  return <Text>LOCAL_CARD</Text>;\n}\nexport default function App() {\n  return <Card />;\n}\n";
    let (ok, text, diags) =
        compile_with(app, &[("/app/components/ui.tsx", CARD_LIB)], &["./components/ui"]);
    assert!(ok, "{diags:?}");
    assert!(text.contains("LOCAL_CARD") && !text.contains("LIB_CARD"));
}

#[test]
fn a_library_component_wins_over_a_built_in_of_the_same_name() {
    // As an import of it would: the app asked for the library.
    let app = "export default function App() {\n  return <Summary />;\n}\n";
    let (ok, text, diags) =
        compile_with(app, &[("/app/components/ui.tsx", CARD_LIB)], &["./components/ui"]);
    assert!(ok, "{diags:?}");
    assert!(text.contains("LIB_SUMMARY"));
}

#[test]
fn a_name_two_libraries_export_needs_an_import() {
    let other = "export function Card() {\n  return <Text>OTHER_CARD</Text>;\n}\n";
    let files = [("/app/components/ui.tsx", CARD_LIB), ("/app/components/other.tsx", other)];
    let libs = ["./components/ui", "./components/other"];
    let (ok, _, diags) = compile_with(USES_CARD, &files, &libs);
    assert!(!ok);
    assert!(
        diags
            .iter()
            .any(|d| d.code == "AE1047" && d.message.contains("more than one component library")),
        "{diags:?}"
    );
    let imported = format!("import {{ Card }} from './components/other';\n{USES_CARD}");
    let (ok, text, diags) = compile_with(&imported, &files, &libs);
    assert!(ok, "{diags:?}");
    assert!(text.contains("OTHER_CARD"));
}

#[test]
fn a_library_that_cannot_be_found_is_reported() {
    let (_, _, diags) = compile_with(USES_CARD, &[], &["./components/missing"]);
    assert!(diags.iter().any(|d| d.code == "AE1062" && d.message.contains("missing")), "{diags:?}");
}
