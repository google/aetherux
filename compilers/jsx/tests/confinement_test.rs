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

//! What a compile may read on behalf of a relative import, at every entry
//! point: the library (`compile`), text with no directory (`compile_str`),
//! the C ABI, and the CLI's dependency preloader. The rule is one sentence:
//! a relative import resolves against the importing file's directory but
//! may not leave the source root (`CompileOptions::resolve_dir`, or the entry
//! file's directory without one), and one that does is reported (AE1061) and
//! never read -- whatever the resolver could have reached. The two other
//! failure paths, an unreadable module (AE1062) and an unreadable or invalid
//! JSON import (AE1063), are pinned here as well.

use std::collections::HashMap;
use std::ffi::CString;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use aether_compiler::aether_web_ssr::{DiagnosticCode, DiagnosticSeverity};
use aether_compiler::{
    compile, compile_str, preload_dependencies, AetherDiagnostic, CompileOptions, CompilerProfile,
    DiagnosticSink, DiskFileResolver, FileResolver, MemoryFileResolver, Source, Trust,
};
use layout_rust_proto::{NodeType, UIScreen};
use protobuf::Parse;

// ---------------------------------------------------------------------------
// Harness
// ---------------------------------------------------------------------------

/// Answers from an in-memory tree and remembers every path it was asked for,
/// so a test can state what a compile did *not* read.
struct Recording {
    inner: MemoryFileResolver,
    asked: Mutex<Vec<PathBuf>>,
}

impl Recording {
    fn new(files: &[(&str, &str)]) -> Self {
        let files = files
            .iter()
            .map(|(p, s)| (PathBuf::from(*p), (*s).to_owned()))
            .collect::<HashMap<_, _>>();
        Self { inner: MemoryFileResolver::new(files), asked: Mutex::new(Vec::new()) }
    }

    fn asked_under(&self, prefix: &str) -> Vec<PathBuf> {
        self.asked.lock().unwrap().iter().filter(|p| p.starts_with(prefix)).cloned().collect()
    }
}

impl FileResolver for Recording {
    fn read_to_string(&self, path: &Path) -> Result<String, std::io::Error> {
        self.asked.lock().unwrap().push(path.to_path_buf());
        self.inner.read_to_string(path)
    }
}

struct Outcome {
    bytes: Option<Vec<u8>>,
    diagnostics: Vec<AetherDiagnostic>,
}

impl Outcome {
    fn with(&self, code: DiagnosticCode) -> Vec<&AetherDiagnostic> {
        self.diagnostics.iter().filter(|d| d.code == code.as_str()).collect()
    }

    fn messages(&self, code: DiagnosticCode) -> Vec<&str> {
        self.with(code).into_iter().map(|d| d.message.as_str()).collect()
    }

    fn summary(&self) -> String {
        let mut lines =
            vec![if self.bytes.is_some() { "compiled".to_owned() } else { "failed".to_owned() }];
        for d in &self.diagnostics {
            lines.push(format!(
                "  {}[{}] {}:{} {}: {}",
                d.severity.as_str(),
                d.code,
                d.file_path,
                d.span.line,
                d.title,
                d.message
            ));
        }
        lines.join("\n")
    }

    fn screen(&self) -> UIScreen {
        let bytes = self
            .bytes
            .as_ref()
            .unwrap_or_else(|| panic!("expected a compiled screen\n{}", self.summary()));
        UIScreen::parse(bytes).expect("screen parses")
    }

    /// `{:?}` of the parsed screen: every string value is printed, which is
    /// what the leak checks look for.
    fn dump(&self) -> String {
        format!("{:?}", self.screen())
    }
}

fn compile_with(
    resolver: &dyn FileResolver,
    entry: &str,
    root: Option<&str>,
    profile: CompilerProfile,
) -> Outcome {
    let mut sink = DiagnosticSink::new();
    let opts = CompileOptions {
        profile,
        scripting: true,
        trust: Trust::Trusted,
        resolve_dir: root.map(Path::new),
        initial_state: None,
        component_libraries: &[],
    };
    let result = compile(Source::File { path: Path::new(entry) }, resolver, &opts, &mut sink);
    Outcome { bytes: result.ok(), diagnostics: sink.diagnostics }
}

fn compile_text(
    resolver: &dyn FileResolver,
    text: &str,
    path: &str,
    profile: CompilerProfile,
) -> Outcome {
    let mut sink = DiagnosticSink::new();
    let opts = CompileOptions {
        profile,
        scripting: true,
        trust: Trust::Trusted,
        ..CompileOptions::default()
    };
    let result = compile(Source::Text { text, path: Path::new(path) }, resolver, &opts, &mut sink);
    Outcome { bytes: result.ok(), diagnostics: sink.diagnostics }
}

fn child_ids(screen: &UIScreen) -> Vec<String> {
    screen.root().children().iter().map(|c| c.id().to_str().unwrap().to_owned()).collect()
}

fn child_types(screen: &UIScreen) -> Vec<(String, NodeType, String)> {
    screen
        .root()
        .children()
        .iter()
        .map(|c| {
            (
                c.id().to_str().unwrap().to_owned(),
                c.r#type(),
                c.custom_type().to_str().unwrap().to_owned(),
            )
        })
        .collect()
}

const CARD: &str = "export default function Card() { return <Text id=\"card\">card</Text>; }";
const LEAK: &str = "export default function Leak() { return <Text id=\"leak\">the outside file's content</Text>; }";

// ---------------------------------------------------------------------------
// The library entry point
// ---------------------------------------------------------------------------

#[test]
fn imports_that_leave_the_source_root_are_refused_and_never_read() {
    let route = r#"
        import Leak from "../../../outside/Leak";
        import secret from "../../../outside/secret.json";
        import Card from "../components/Card";
        export default function App() {
            return <VStack id="root"><Card /><Leak id="l1" /></VStack>;
        }
    "#;
    let files = [
        ("/proj/src/jsx/route.tsx", route),
        ("/proj/src/components/Card.tsx", CARD),
        ("/outside/Leak.tsx", LEAK),
        ("/outside/secret.json", r#"{"token": "SECRET-VALUE"}"#),
    ];

    // Permissive does not abort on errors, so the output can be inspected.
    let resolver = Recording::new(&files);
    let out = compile_with(
        &resolver,
        "/proj/src/jsx/route.tsx",
        Some("/proj/src"),
        CompilerProfile::Permissive,
    );
    assert_eq!(
        out.messages(DiagnosticCode::ImportOutsideSourceRoot),
        vec![
            "Import '../../../outside/Leak' resolves to '/outside/Leak', outside the source root '/proj/src'.",
            "Import '../../../outside/secret.json' resolves to '/outside/secret.json', outside the source root '/proj/src'.",
        ],
        "{}",
        out.summary()
    );
    for d in out.with(DiagnosticCode::ImportOutsideSourceRoot) {
        assert_eq!(d.severity, DiagnosticSeverity::Error);
        assert_eq!(d.title, "Import Outside Source Root");
        assert!(d.span.line == 2 || d.span.line == 3, "span should point at the import: {d:?}");
        assert!(d.suggested_fix.as_deref().unwrap_or("").contains("source root"), "{d:?}");
    }
    assert!(
        resolver.asked_under("/outside").is_empty(),
        "read outside the root: {:?}",
        resolver.asked_under("/outside")
    );
    let dump = out.dump();
    assert!(
        !dump.contains("leak") && !dump.contains("SECRET-VALUE"),
        "outside content reached the screen:\n{dump}"
    );
    let screen = out.screen();
    assert!(
        screen.initial_state().get("secret").is_none(),
        "the JSON outside the root seeded state"
    );
    // The in-root import still resolves; the refused one binds nothing, so
    // its tag takes the custom-component path like any unresolved import.
    assert_eq!(
        child_types(&screen),
        vec![
            ("card".to_owned(), NodeType::Text, String::new()),
            ("l1".to_owned(), NodeType::Custom, "Leak".to_owned())
        ]
    );

    // Parity aborts on the error, so nothing ships.
    let resolver = Recording::new(&files);
    let out = compile_with(
        &resolver,
        "/proj/src/jsx/route.tsx",
        Some("/proj/src"),
        CompilerProfile::Parity,
    );
    assert!(out.bytes.is_none(), "parity must abort on AE1061\n{}", out.summary());
    assert!(resolver.asked_under("/outside").is_empty());
}

/// `..` from a page (or `.` from the root file) resolves to the root itself,
/// which is inside the root; the extension probes of that path would name
/// `<root>.tsx`, a sibling of the root. Confinement holds per candidate, so
/// the sibling is never asked for, whether or not the root has an index.
#[test]
fn a_specifier_that_names_the_root_probes_nothing_beside_it() {
    let page = r#"
        import Up from "..";
        export default function App() { return <VStack id="root"><Up /></VStack>; }
    "#;
    let files = [
        ("/proj/src/pages/page.tsx", page),
        ("/proj/src.tsx", LEAK),
        (
            "/proj/src/index.tsx",
            "export default function Index() { return <Text id=\"index\">index</Text>; }",
        ),
    ];

    let resolver = Recording::new(&files);
    let out = compile_with(
        &resolver,
        "/proj/src/pages/page.tsx",
        Some("/proj/src"),
        CompilerProfile::Permissive,
    );
    for asked in resolver.asked.lock().unwrap().iter() {
        assert!(asked.starts_with("/proj/src/"), "read outside the root: {}", asked.display());
    }
    assert!(out.diagnostics.is_empty(), "{}", out.summary());
    assert_eq!(child_ids(&out.screen()), vec!["index"]);

    // Without the index the module is not found; the message names only the
    // files that were candidates, not the sibling that never was.
    let resolver = Recording::new(&files[..2]);
    let out = compile_with(
        &resolver,
        "/proj/src/pages/page.tsx",
        Some("/proj/src"),
        CompilerProfile::Permissive,
    );
    for asked in resolver.asked.lock().unwrap().iter() {
        assert!(asked.starts_with("/proj/src/"), "read outside the root: {}", asked.display());
    }
    assert_eq!(
        out.messages(DiagnosticCode::ModuleNotFound),
        vec!["Module '..' was not found: no src/index.tsx or src/index.ts in '/proj'."],
        "{}",
        out.summary()
    );
    assert!(out.with(DiagnosticCode::ImportOutsideSourceRoot).is_empty(), "{}", out.summary());
    let dump = out.dump();
    assert!(
        !dump.contains("the outside file's content"),
        "the sibling's content reached the screen:\n{dump}"
    );
}

#[test]
fn without_a_resolve_dir_the_files_own_directory_is_the_root() {
    let route = r#"
        import Local from "./Local";
        import Card from "../components/Card";
        export default function App() { return <VStack id="root"><Local /><Card id="c" /></VStack>; }
    "#;
    let files = [
        ("/proj/src/jsx/route.tsx", route),
        (
            "/proj/src/jsx/Local.tsx",
            "export default function Local() { return <Text id=\"local\">l</Text>; }",
        ),
        ("/proj/src/components/Card.tsx", CARD),
    ];
    let resolver = Recording::new(&files);
    let out = compile_with(&resolver, "/proj/src/jsx/route.tsx", None, CompilerProfile::Permissive);
    assert_eq!(
        out.messages(DiagnosticCode::ImportOutsideSourceRoot),
        vec!["Import '../components/Card' resolves to '/proj/src/components/Card', outside the source root '/proj/src/jsx'."],
        "{}",
        out.summary()
    );
    assert!(resolver.asked_under("/proj/src/components").is_empty());
    assert_eq!(child_ids(&out.screen()), vec!["local", "c"]);

    // The same tree with the source root given: both imports resolve.
    let resolver = Recording::new(&files);
    let out = compile_with(
        &resolver,
        "/proj/src/jsx/route.tsx",
        Some("/proj/src"),
        CompilerProfile::Strict,
    );
    assert!(out.diagnostics.is_empty(), "{}", out.summary());
    assert_eq!(child_ids(&out.screen()), vec!["local", "card"]);
}

#[test]
fn the_root_is_a_directory_not_a_string_prefix() {
    let route = r#"
        import Sibling from "../src-extra/Sibling";
        import Y from "./a/../Y";
        export default function App() { return <VStack id="root"><Sibling id="s" /><Y /></VStack>; }
    "#;
    let files = [
        ("/proj/src/route.tsx", route),
        ("/proj/src-extra/Sibling.tsx", LEAK),
        ("/proj/src/Y.tsx", "export default function Y() { return <Text id=\"y\">y</Text>; }"),
    ];
    let resolver = Recording::new(&files);
    let out = compile_with(
        &resolver,
        "/proj/src/route.tsx",
        Some("/proj/src"),
        CompilerProfile::Permissive,
    );
    assert_eq!(
        out.messages(DiagnosticCode::ImportOutsideSourceRoot),
        vec!["Import '../src-extra/Sibling' resolves to '/proj/src-extra/Sibling', outside the source root '/proj/src'."],
        "{}",
        out.summary()
    );
    assert!(resolver.asked_under("/proj/src-extra").is_empty());
    // `./a/../Y` folds to `/proj/src/Y`, inside the root.
    assert_eq!(child_ids(&out.screen()), vec!["s", "y"]);
    assert!(out.with(DiagnosticCode::ModuleNotFound).is_empty(), "{}", out.summary());
}

#[test]
fn local_native_view_and_stylesheet_imports_are_confined_and_resolved_on_disk() {
    // Local native views (`../native_views/*`) are confined to `resolve_dir`
    // and must resolve to an actual native view directory/file on disk;
    // packaged native views (`@aether/*`) are shell-resolved without disk reads;
    // stylesheets inside the root are non-script assets (`ModuleSource::Other`).
    let route = r#"
        import { CustomCard } from "../native_views/CustomCard";
        import { NativeMapView } from "@aether/maps";
        import "./theme.css";
        export default function App() {
            return <VStack id="root"><CustomCard id="card" /><NativeMapView id="map" /></VStack>;
        }
    "#;
    let files = [
        ("/proj/src/jsx/route.tsx", route),
        ("/proj/src/jsx/theme.css", ".root { color: red }"),
        ("/proj/src/native_views/CustomCard/web.html", "<div>card</div>"),
    ];
    let resolver = Recording::new(&files);
    let out = compile_with(
        &resolver,
        "/proj/src/jsx/route.tsx",
        Some("/proj/src"),
        CompilerProfile::Strict,
    );
    assert!(out.diagnostics.is_empty(), "{}", out.summary());
    assert_eq!(
        child_types(&out.screen()),
        vec![
            ("card".to_owned(), NodeType::NativeView, "CustomCard".to_owned()),
            ("map".to_owned(), NodeType::NativeView, "NativeMapView".to_owned()),
        ]
    );

    // Without `resolve_dir`, the route's own directory (`/proj/src/jsx`) is the
    // root, so `../native_views/CustomCard` leaves the root (AE1061).
    let out_unrooted = compile_with(
        &Recording::new(&files),
        "/proj/src/jsx/route.tsx",
        None,
        CompilerProfile::Parity,
    );
    assert!(out_unrooted.bytes.is_none(), "{}", out_unrooted.summary());
    assert_eq!(out_unrooted.with(DiagnosticCode::ImportOutsideSourceRoot).len(), 1);

    // If `src/native_views/CustomCard` does not exist on disk, resolution fails
    // with error AE1062.
    let without_nv =
        [("/proj/src/jsx/route.tsx", route), ("/proj/src/jsx/theme.css", ".root { color: red }")];
    let out_missing = compile_with(
        &Recording::new(&without_nv),
        "/proj/src/jsx/route.tsx",
        Some("/proj/src"),
        CompilerProfile::Parity,
    );
    assert!(out_missing.bytes.is_none(), "{}", out_missing.summary());
    let missing_diags = out_missing.with(DiagnosticCode::ModuleNotFound);
    assert_eq!(missing_diags.len(), 1);
    assert_eq!(missing_diags[0].severity, DiagnosticSeverity::Error);
}

// ---------------------------------------------------------------------------
// The silent failures that are not silent any more
// ---------------------------------------------------------------------------

#[test]
fn a_module_that_cannot_be_read_is_an_error_and_permissive_recovers_as_custom() {
    let main = r#"
        import Chart from "./widgets/Chart";
        import Foo from "./Foo.tsx";
        export default function App() { return <VStack id="root"><Chart id="c1" /><Foo id="f1" /></VStack>; }
    "#;
    let files = [("/app/main.tsx", main)];
    let resolver = Recording::new(&files);
    let out = compile_with(&resolver, "/app/main.tsx", Some("/app"), CompilerProfile::Permissive);
    let errors = out.with(DiagnosticCode::ModuleNotFound);
    assert_eq!(errors.len(), 2, "{}", out.summary());
    assert_eq!(
        errors[0].message,
        "Module './widgets/Chart' was not found: no Chart.tsx, Chart.ts, Chart.jsx, Chart.js, Chart/index.tsx or Chart/index.ts in '/app/widgets'."
    );
    assert!(
        errors[1].message.starts_with("Module './Foo.tsx' could not be read ('/app/Foo.tsx': "),
        "{}",
        errors[1].message
    );
    for e in &errors {
        assert_eq!(e.severity, DiagnosticSeverity::Error);
        assert_eq!(e.title, "Module Not Found");
        assert!(e.explanation.contains("exist on disk"), "{e:?}");
        assert!(e.suggested_fix.as_deref().unwrap_or("").contains("import path"), "{e:?}");
    }
    assert_eq!(errors[0].span.line, 2);
    assert_eq!(errors[1].span.line, 3);
    // Permissive recovers the tags as host-rendered custom components.
    assert_eq!(
        child_types(&out.screen()),
        vec![
            ("c1".to_owned(), NodeType::Custom, "Chart".to_owned()),
            ("f1".to_owned(), NodeType::Custom, "Foo".to_owned())
        ]
    );
    // Both Parity and Strict abort on failed module resolution.
    for profile in [CompilerProfile::Parity, CompilerProfile::Strict] {
        let out = compile_with(&Recording::new(&files), "/app/main.tsx", Some("/app"), profile);
        assert!(out.bytes.is_none(), "{profile:?}: {}", out.summary());
        assert_eq!(out.with(DiagnosticCode::ModuleNotFound).len(), 2);
    }
}

#[test]
fn json_imports_seed_state_and_fail_loudly() {
    let main = r#"
        import data from "./data.json";
        import broken from "./broken.json";
        import missing from "./missing.json";
        export default function App() { return <Text id="t">{data.title}</Text>; }
    "#;
    let files = [
        ("/app/main.tsx", main),
        ("/app/data.json", r#"{"title": "Hello", "n": 3}"#),
        ("/app/broken.json", r#"{"title": "#),
    ];
    let out = compile_with(
        &Recording::new(&files),
        "/app/main.tsx",
        Some("/app"),
        CompilerProfile::Permissive,
    );
    let errors = out.with(DiagnosticCode::InvalidJsonImport);
    assert_eq!(errors.len(), 2, "{}", out.summary());
    assert!(
        errors[0].message.starts_with("JSON import './broken.json' is not valid JSON: ")
            && errors[0].message.contains("line 1"),
        "{}",
        errors[0].message
    );
    assert!(
        errors[1]
            .message
            .starts_with("JSON import './missing.json' could not be read ('/app/missing.json': "),
        "{}",
        errors[1].message
    );
    for e in &errors {
        assert_eq!(e.severity, DiagnosticSeverity::Error);
        assert_eq!(e.title, "Invalid JSON Import");
    }
    assert_eq!(errors[0].span.line, 3);
    assert_eq!(errors[1].span.line, 4);
    let screen = out.screen();
    assert!(screen.initial_state().get("data").is_some(), "the good JSON must seed `data`");
    assert!(screen.initial_state().get("broken").is_none());
    assert!(screen.initial_state().get("missing").is_none());

    // Parity aborts on the errors; a tree with only the good import is clean
    // under strict.
    let out = compile_with(
        &Recording::new(&files),
        "/app/main.tsx",
        Some("/app"),
        CompilerProfile::Parity,
    );
    assert!(out.bytes.is_none(), "{}", out.summary());
    let good = [
        ("/app/main.tsx", "import data from \"./data.json\";\nexport default function App() { return <Text id=\"t\">{data.title}</Text>; }"),
        ("/app/data.json", r#"{"title": "Hello"}"#),
    ];
    let out = compile_with(
        &Recording::new(&good),
        "/app/main.tsx",
        Some("/app"),
        CompilerProfile::Strict,
    );
    assert!(out.diagnostics.is_empty(), "{}", out.summary());
    assert!(out.screen().initial_state().get("data").is_some());
}

// ---------------------------------------------------------------------------
// Text with no directory
// ---------------------------------------------------------------------------

#[test]
fn an_in_memory_source_has_an_empty_root_and_reads_nothing() {
    // `compile_str`: `../` leaves the empty root (AE1061, an error under its
    // parity profile) and `./` resolves to nothing (AE1062, also an error
    // under parity). Permissive recovers `./` as a custom component.
    let escaping = r#"
        import Up from "../Up";
        export default function App() { return <Box id="root"><Up /></Box>; }
    "#;
    let err = compile_str(escaping)
        .expect_err("../ from an in-memory source must not compile under parity");
    assert!(err.contains("AE1061"), "{err}");
    assert!(err.contains("Import '../Up' resolves to '../Up', outside the source root the importing file's own directory."), "{err}");

    let custom = r#"
        import CustomBadge from "./custom_types/CustomBadge";
        export default function App() { return <Box id="root"><CustomBadge id="b" /></Box>; }
    "#;
    let custom_err = compile_str(custom)
        .expect_err("./ missing module from an in-memory source must not compile under parity");
    assert!(custom_err.contains("AE1062"), "{custom_err}");

    // Under Permissive, `./` records AE1062 and recovers as `NodeType::Custom`.
    let resolver = Recording::new(&[]);
    let out = compile_text(&resolver, custom, "in_memory.tsx", CompilerProfile::Permissive);
    assert_eq!(
        out.messages(DiagnosticCode::ModuleNotFound),
        vec!["Module './custom_types/CustomBadge' was not found: no CustomBadge.tsx, CustomBadge.ts, CustomBadge.jsx, CustomBadge.js, CustomBadge/index.tsx or CustomBadge/index.ts in 'custom_types'."],
        "{}",
        out.summary()
    );
    assert_eq!(
        child_types(&out.screen()),
        vec![("b".to_owned(), NodeType::Custom, "CustomBadge".to_owned())]
    );
    let asked = resolver.asked.lock().unwrap().clone();
    assert!(
        asked.iter().all(|p| p.is_relative() && !p.starts_with("..")),
        "an in-memory source asked for {asked:?}"
    );
    let resolver = Recording::new(&[]);
    let out = compile_text(&resolver, escaping, "in_memory.tsx", CompilerProfile::Permissive);
    assert_eq!(out.with(DiagnosticCode::ImportOutsideSourceRoot).len(), 1, "{}", out.summary());
    assert!(
        resolver.asked.lock().unwrap().is_empty(),
        "nothing may be read for an escaping import"
    );
}

// ---------------------------------------------------------------------------
// Disk: the C ABI and the CLI preloader
// ---------------------------------------------------------------------------

/// A project on disk under a fresh temporary directory:
///
/// ```text
/// <tmp>/proj/src/jsx/route.tsx     imports ./Local, ../components/Card, ../data.json,
///                                  ../../outside/Leak, ../../outside/secret.json,
///                                  ./missing, ../native_views/Map, ./theme.css
/// <tmp>/proj/src/jsx/Local.tsx
/// <tmp>/proj/src/jsx/theme.css
/// <tmp>/proj/src/components/Card.tsx   imports ./Icon (and does not render it)
/// <tmp>/proj/src/components/Icon.tsx
/// <tmp>/proj/src/data.json
/// <tmp>/proj/outside/Leak.tsx
/// <tmp>/proj/outside/secret.json
/// ```
///
/// `Card.tsx` imports `Icon` without rendering it: the compiler does not
/// process a module's own imports (an `<Icon />` inside `Card` would be an
/// unknown component, see `resolve_component`), so `Icon.tsx` is a file the
/// compile never asks for and the preload, which follows imports
/// transitively, loads anyway.
struct DiskProject {
    tmp: PathBuf,
}

impl DiskProject {
    fn create(name: &str) -> Self {
        let base =
            std::env::var_os("TEST_TMPDIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        let tmp = base.join(format!("aether_confinement_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let write = |rel: &str, text: &str| {
            let path = tmp.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
        };
        write(
            "proj/src/jsx/route.tsx",
            r#"
            import Local from "./Local";
            import Card from "../components/Card";
            import data from "../data.json";
            import Leak from "../../outside/Leak";
            import secret from "../../outside/secret.json";
            import Missing from "./missing";
            import { Map } from "../native_views/Map";
            import "./theme.css";
            export default function App() {
                return <VStack id="root"><Local /><Card /><Leak id="l1" /><Missing id="m1" /><Text id="t">{data.title}</Text></VStack>;
            }
            "#,
        );
        write(
            "proj/src/jsx/Local.tsx",
            "export default function Local() { return <Text id=\"local\">l</Text>; }",
        );
        write("proj/src/jsx/theme.css", ".root { color: red }");
        write("proj/src/components/Card.tsx", &format!("import Icon from \"./Icon\";\n{CARD}"));
        write(
            "proj/src/components/Icon.tsx",
            "export default function Icon() { return <Text id=\"icon\">i</Text>; }",
        );
        write("proj/src/native_views/Map/web.html", "<div>map</div>");
        write("proj/src/data.json", r#"{"title": "Hello"}"#);
        write("proj/outside/Leak.tsx", LEAK);
        write("proj/outside/secret.json", r#"{"token": "SECRET-VALUE"}"#);
        Self { tmp }
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.tmp.join(rel)
    }

    fn route(&self) -> PathBuf {
        self.path("proj/src/jsx/route.tsx")
    }

    fn src(&self) -> PathBuf {
        self.path("proj/src")
    }
}

impl Drop for DiskProject {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.tmp);
    }
}

/// The findings the disk project must produce whatever reads the files:
/// two AE1061 for the outside imports, one AE1062 for `./missing`, nothing
/// else -- and a screen with the in-root components inlined, the JSON
/// seeded, and no trace of the outside files.
fn assert_disk_project_outcome(project: &DiskProject, out: &Outcome) {
    let src = project.src();
    let outside = project.path("proj/outside");
    assert_eq!(
        out.messages(DiagnosticCode::ImportOutsideSourceRoot),
        vec![
            format!(
                "Import '../../outside/Leak' resolves to '{}', outside the source root '{}'.",
                outside.join("Leak").display(),
                src.display()
            ),
            format!(
                "Import '../../outside/secret.json' resolves to '{}', outside the source root '{}'.",
                outside.join("secret.json").display(),
                src.display()
            ),
        ],
        "{}",
        out.summary()
    );
    assert_eq!(
        out.messages(DiagnosticCode::ModuleNotFound),
        vec![format!(
            "Module './missing' was not found: no missing.tsx, missing.ts, missing.jsx, missing.js, missing/index.tsx or missing/index.ts in '{}'.",
            src.join("jsx").display()
        )],
        "{}",
        out.summary()
    );
    assert_eq!(out.diagnostics.len(), 3, "{}", out.summary());
    let dump = out.dump();
    assert!(
        !dump.contains("leak") && !dump.contains("SECRET-VALUE"),
        "outside content reached the screen:\n{dump}"
    );
    let screen = out.screen();
    assert_eq!(child_ids(&screen), vec!["local", "card", "l1", "m1", "t"]);
    assert!(screen.initial_state().get("data").is_some());
    assert!(screen.initial_state().get("secret").is_none());
}

#[test]
fn disk_compiles_are_confined_to_the_source_root() {
    let project = DiskProject::create("disk");
    let route = project.route();
    let src = project.src();

    let out = compile_with(
        &DiskFileResolver,
        route.to_str().unwrap(),
        Some(src.to_str().unwrap()),
        CompilerProfile::Permissive,
    );
    assert_disk_project_outcome(&project, &out);

    // The C ABI compiles under parity, where AE1061 aborts: no bytes.
    let c_route = CString::new(route.to_str().unwrap()).unwrap();
    let c_src = CString::new(src.to_str().unwrap()).unwrap();
    let mut size = 0usize;
    let bytes = unsafe {
        aether_compiler::aether_transcode_tsx_file_to_protobuf(
            c_route.as_ptr(),
            c_src.as_ptr(),
            &mut size,
        )
    };
    assert!(bytes.is_null(), "the C ABI must refuse a route that imports outside the source root");
    // Without a root the route's own directory is the root: still refused.
    let bytes = unsafe {
        aether_compiler::aether_transcode_tsx_file_to_protobuf(
            c_route.as_ptr(),
            std::ptr::null(),
            &mut size,
        )
    };
    assert!(bytes.is_null());
    // Positive control: a route that stays inside compiles through the C ABI.
    let clean = project.path("proj/src/jsx/clean.tsx");
    std::fs::write(
        &clean,
        "import Card from \"../components/Card\";\nexport default function App() { return <VStack id=\"root\"><Card /></VStack>; }",
    )
    .unwrap();
    let c_clean = CString::new(clean.to_str().unwrap()).unwrap();
    let bytes = unsafe {
        aether_compiler::aether_transcode_tsx_file_to_protobuf(
            c_clean.as_ptr(),
            c_src.as_ptr(),
            &mut size,
        )
    };
    assert!(!bytes.is_null() && size > 0, "a route inside the root must compile through the C ABI");
    let screen = UIScreen::parse(unsafe { std::slice::from_raw_parts(bytes, size) }).unwrap();
    assert_eq!(child_ids(&screen), vec!["card"]);
    unsafe { aether_compiler::aether_transcode_free_buffer(bytes, size) };
}

#[test]
fn the_cli_preload_reads_what_the_compiler_reads_and_stays_inside_the_root() {
    let project = DiskProject::create("cli");
    let route = project.route();
    let src = project.src();

    let files = preload_dependencies(&route, Some(&src)).expect("preload succeeds");
    let mut keys: Vec<PathBuf> = files.keys().cloned().collect();
    keys.sort();
    // Everything the compile will ask for, keyed as it will ask, plus the
    // one file it will not: `Icon.tsx`, an import of a module rather than of
    // the route, which the preload follows so that it can never load less
    // than a compile reads. Nothing outside the root, nothing that is not a
    // script module or JSON.
    let mut expected = vec![
        route.clone(),
        src.join("jsx/Local.tsx"),
        src.join("components/Card.tsx"),
        src.join("components/Icon.tsx"),
        src.join("native_views/Map/web.html"),
        src.join("data.json"),
    ];
    expected.sort();
    assert_eq!(keys, expected);

    // The preloaded compile sees what the disk compile sees.
    let resolver = MemoryFileResolver::new(files);
    let out = compile_with(
        &resolver,
        route.to_str().unwrap(),
        Some(src.to_str().unwrap()),
        CompilerProfile::Permissive,
    );
    assert_disk_project_outcome(&project, &out);

    // Without a root, the entry's own directory bounds the preload as it
    // bounds the compile: `../components/Card` and `../data.json` are out.
    let files = preload_dependencies(&route, None).expect("preload succeeds");
    let mut keys: Vec<PathBuf> = files.keys().cloned().collect();
    keys.sort();
    assert_eq!(keys, vec![src.join("jsx/Local.tsx"), route.clone()]);

    // A missing module is left to the compiler; a missing entry is an error.
    let err = preload_dependencies(&project.path("proj/src/jsx/nope.tsx"), Some(&src))
        .expect_err("missing entry");
    assert!(err.starts_with("Preload error reading "), "{err}");
}

/// The CLI preloader expands candidates the same way the compiler does, so
/// it never loads `<root>.tsx` for an import that resolves to the root.
#[test]
fn the_preload_never_loads_a_sibling_of_the_root() {
    let base =
        std::env::var_os("TEST_TMPDIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let tmp = base.join(format!("aether_confinement_sibling_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let write = |rel: &str, text: &str| {
        let path = tmp.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
    };
    write(
        "proj/src/pages/page.tsx",
        "import Up from \"..\";\nexport default function App() { return <VStack id=\"root\"><Up /></VStack>; }",
    );
    write(
        "proj/src/index.tsx",
        "export default function Index() { return <Text id=\"index\">index</Text>; }",
    );
    write("proj/src.tsx", LEAK);
    let page = tmp.join("proj/src/pages/page.tsx");
    let src = tmp.join("proj/src");

    let files = preload_dependencies(&page, Some(&src)).expect("preload succeeds");
    let mut keys: Vec<PathBuf> = files.keys().cloned().collect();
    keys.sort();
    let mut expected = vec![page.clone(), src.join("index.tsx")];
    expected.sort();
    assert_eq!(keys, expected);

    let resolver = MemoryFileResolver::new(files);
    let out = compile_with(
        &resolver,
        page.to_str().unwrap(),
        Some(src.to_str().unwrap()),
        CompilerProfile::Permissive,
    );
    assert!(out.diagnostics.is_empty(), "{}", out.summary());
    assert_eq!(child_ids(&out.screen()), vec!["index"]);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn preload_resolves_project_aliases_and_tsconfig_paths_within_root() {
    let base =
        std::env::var_os("TEST_TMPDIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let tmp = base.join(format!("aether_confinement_aliases_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let write = |rel: &str, text: &str| {
        let path = tmp.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
    };
    write(
        "proj/tsconfig.json",
        r#"{
            // JSONC comment
            "compilerOptions": {
                "baseUrl": ".",
                "paths": {
                    "@ui/*": ["src/ui/*"],
                    "@outside/*": ["../outside/*"],
                }
            }
        }"#,
    );
    write(
        "proj/src/pages/page.tsx",
        r#"
            import type { ExternalSchema } from "zod";
            import { type UnusedType, fmt } from "@/utils/fmt";
            import Badge from "@ui/Badge";
            import Leak from "@outside/Leak";
            export type LocalRouteType = { label: string };
            export default function App() {
                const [name] = useState("Aether");
                return (
                    <VStack id="root">
                        <Badge />
                        <Text id="msg" onClick={() => console.log(fmt(name))}>{fmt(name)}</Text>
                    </VStack>
                );
            }
        "#,
    );
    write(
        "proj/src/utils/fmt.ts",
        r#"
            export type UnusedType = string;
            export const fmt = (s: string) => "Hello " + s;
        "#,
    );
    write(
        "proj/src/ui/Badge.tsx",
        "export default function Badge() { return <Text id=\"badge\">badge</Text>; }",
    );
    write("outside/Leak.tsx", LEAK);

    let page = tmp.join("proj/src/pages/page.tsx");
    let root = tmp.join("proj");

    let files = preload_dependencies(&page, Some(&root)).expect("preload succeeds");
    let mut keys: Vec<PathBuf> = files.keys().cloned().collect();
    keys.sort();
    let mut expected = vec![
        page.clone(),
        root.join("tsconfig.json"),
        root.join("src/utils/fmt.ts"),
        root.join("src/ui/Badge.tsx"),
    ];
    expected.sort();
    assert_eq!(keys, expected, "outside files and type-only imports must not be preloaded");

    let resolver = MemoryFileResolver::new(files);
    let out = compile_with(
        &resolver,
        page.to_str().unwrap(),
        Some(root.to_str().unwrap()),
        CompilerProfile::Permissive,
    );
    assert_eq!(out.with(DiagnosticCode::ImportOutsideSourceRoot).len(), 1, "{}", out.summary());
    assert_eq!(out.diagnostics.len(), 1, "{}", out.summary());
    let screen = out.screen();
    assert_eq!(child_ids(&screen), vec!["badge", "msg"]);
    let script = screen.script_module().to_str().unwrap();
    assert!(
        script.contains("const fmt=") && !script.contains("UnusedType"),
        "expected fmt helper in script_module with UnusedType erased, got:\n{script}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}
