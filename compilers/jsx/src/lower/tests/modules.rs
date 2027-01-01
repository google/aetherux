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

//! Imports: component files, export lists and default identifiers, private module functions, syntax
//! errors in imported modules, non-script imports; the module graph (3.1): transitive imports,
//! module-scoped resolution, cycles, diagnostics positioned in the module's own source.
//!
//! Split out of `lower/tests.rs` (Stage 2.2); a child of that module, so
//! `use super::*` sees the compiler's private items and the shared helpers.
#![cfg(test)]

use super::*;

/// Compiles `/app/main.tsx` out of `files` under `profile`.
pub(super) fn compile_app(
    files: &[(&str, &str)],
    profile: CompilerProfile,
) -> (Result<Vec<u8>, ()>, Vec<AetherDiagnostic>) {
    let files: HashMap<PathBuf, String> =
        files.iter().map(|(path, source)| (PathBuf::from(*path), (*source).to_string())).collect();
    let resolver = crate::resolver::MemoryFileResolver::new(files);
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let result = compile_tsx_file_with_sink_and_profile(
        "/app/main.tsx",
        Some("/app"),
        None,
        &resolver,
        profile,
        &mut sink,
    );
    (result, sink.diagnostics().to_vec())
}

fn child_id(screen: &UIScreen, index: usize) -> String {
    screen.root().children().get(index).unwrap().id().to_str().unwrap().to_string()
}

#[test]
fn test_private_module_functions_resolve_only_inside_their_module() {
    // `Logo` is a private helper of Header.tsx. Header may use it; the
    // route may not -- but it used to inline from the route as well,
    // because every function of every imported file was registered
    // globally under its declared name.
    let header = r#"
            function Logo() { return <Text id="logo">A</Text>; }
            export default function Header() {
                return <HStack id="hdr"><Logo /></HStack>;
            }
        "#;
    let main = r#"
            import Header from './Header';
            export default function App() {
                return <VStack id="root"><Header /><Logo /></VStack>;
            }
        "#;
    let files = [("/app/main.tsx", main), ("/app/Header.tsx", header)];
    let (pb, diagnostics) = compile_app(&files, CompilerProfile::Permissive);
    let pb = pb.unwrap_or_else(|_| panic!("{diagnostics:?}"));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    assert_eq!(screen.root().children().len(), 2);
    assert_eq!(child_id(&screen, 0), "hdr");
    let hdr = screen.root().children().get(0).unwrap();
    assert_eq!(hdr.children().get(0).unwrap().id().to_str().unwrap(), "logo");
    let errors: Vec<&AetherDiagnostic> =
        diagnostics.iter().filter(|d| d.code == "AE1047").collect();
    assert_eq!(errors.len(), 1, "{diagnostics:?}");
    assert_eq!(
        errors[0].message,
        "<Logo> does not resolve to a component. `Logo` is declared in './Header' but not exported, so only components in that file can use it."
    );
    assert_eq!(
        errors[0].suggested_fix.as_deref(),
        Some("Export it (`export function Logo`) and add `import { Logo } from './Header'`.")
    );
    assert_eq!(errors[0].file_path, "/app/main.tsx");
    assert!(compile_app(&files, CompilerProfile::Parity).0.is_err());
}

#[test]
fn test_imports_that_bind_no_component_are_errors_when_used_as_tags() {
    // Each of these used to become a `Custom` node without a word: the
    // import specifier bound nothing, and an unresolved uppercase tag
    // imported from a relative path is the custom-type escape hatch.
    let lib = r#"
            function Hidden() { return <Text id="hidden">h</Text>; }
            export const Card = { id: "card" };
            export function Shown() { return <Text id="shown">s</Text>; }
        "#;
    let main = r#"
            import { Hidden, Card, Missing, Shown } from './lib';
            import Theme from './lib';
            export default function App() {
                return <VStack id="root"><Hidden /><Card /><Missing /><Shown /><Theme /></VStack>;
            }
        "#;
    let files = [("/app/main.tsx", main), ("/app/lib.tsx", lib)];
    let (pb, diagnostics) = compile_app(&files, CompilerProfile::Permissive);
    let pb = pb.unwrap_or_else(|_| panic!("{diagnostics:?}"));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    assert_eq!(child_id(&screen, 3), "shown");
    let errors: Vec<&AetherDiagnostic> =
        diagnostics.iter().filter(|d| d.code == "AE1047").collect();
    let messages: Vec<&str> = errors.iter().map(|d| d.message.as_str()).collect();
    assert_eq!(
        messages,
        vec![
            "<Hidden> does not resolve to a component. './lib' declares `Hidden` but does not export it, so the import binds nothing.",
            "<Card> does not resolve to a component. './lib' exports `Card`, but not as a function declaration, and only a function declaration can be inlined as a component.",
            "<Missing> does not resolve to a component. './lib' has no export named `Missing`.",
            "<Theme> does not resolve to a component. './lib' has no default export.",
        ]
    );
    assert!(errors.iter().all(|d| d.title == "Unresolved Imported Component"), "{errors:?}");
    assert_eq!(
        errors[0].suggested_fix.as_deref(),
        Some("Add `export` to `function Hidden` in './lib'.")
    );
}

#[test]
fn test_export_lists_and_default_identifiers_bind_components() {
    // `export { A, B as Bee }` and `export default A` name functions
    // declared elsewhere in the module. Both used to be ignored; such an
    // import only worked because the private declaration leaked out
    // under its own name.
    let m = r#"
            export default A;
            export { A, B as Bee };
            function A() { return <Text id="a">a</Text>; }
            function B() { return <Text id="b">b</Text>; }
        "#;
    let n = r#"
            export default function N0() { return <Text id="n0">0</Text>; }
            export function N1() { return <Text id="n1">1</Text>; }
            export function N2() { return <Text id="n2">2</Text>; }
        "#;
    let main = r#"
            import Def, { Bee } from './m';
            import { N1 } from './n';
            export default function App() {
                return <VStack id="root"><Def /><Bee /><N1 /><B /><A /><N0 /><N2 /></VStack>;
            }
        "#;
    let files = [("/app/main.tsx", main), ("/app/m.tsx", m), ("/app/n.tsx", n)];
    let (pb, diagnostics) = compile_app(&files, CompilerProfile::Permissive);
    let pb = pb.unwrap_or_else(|_| panic!("{diagnostics:?}"));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    assert_eq!(child_id(&screen, 0), "a");
    assert_eq!(child_id(&screen, 1), "b");
    assert_eq!(child_id(&screen, 2), "n1");
    let errors: Vec<&AetherDiagnostic> =
        diagnostics.iter().filter(|d| d.code == "AE1047").collect();
    let messages: Vec<(&str, Option<&str>)> =
        errors.iter().map(|d| (d.message.as_str(), d.suggested_fix.as_deref())).collect();
    assert_eq!(
        messages,
        vec![
            (
                "<B> does not resolve to a component. `B` is a function of './m' that this file imports as `Bee`.",
                Some("Write <Bee>."),
            ),
            (
                "<A> does not resolve to a component. `A` is a function of './m' that this file imports as `Def`.",
                Some("Write <Def>."),
            ),
            (
                "<N0> does not resolve to a component. `N0` is the default export of './n', which this file does not import.",
                Some("Add `import N0 from './n'`."),
            ),
            (
                "<N2> does not resolve to a component. './n' exports `N2`, but this file does not import it.",
                Some("Add `import { N2 } from './n'`."),
            ),
        ]
    );
    assert!(errors.iter().all(|d| d.title == "Unknown Component or Native View"), "{errors:?}");
}

#[test]
fn test_syntax_errors_in_imported_modules_are_reported() {
    // A module that failed to parse was skipped in silence, and every
    // tag it should have provided became an unknown component.
    let header = "export default function Header() { return <Box id=\"hdr\" ; }";
    let main = r#"
            import Header from './Header';
            export default function App() { return <VStack id="root"><Header /></VStack>; }
        "#;
    let files = [("/app/main.tsx", main), ("/app/Header.tsx", header)];
    let (pb, diagnostics) = compile_app(&files, CompilerProfile::Permissive);
    assert!(pb.is_err());
    let syntax: Vec<&AetherDiagnostic> =
        diagnostics.iter().filter(|d| d.code == "AE1001").collect();
    assert!(!syntax.is_empty(), "{diagnostics:?}");
    assert!(syntax.iter().all(|d| d.file_path == "/app/Header.tsx"), "{diagnostics:?}");
    assert_eq!(syntax[0].span.line, 1);
    assert!(diagnostics.iter().all(|d| d.code != "AE1047"), "{diagnostics:?}");
}

#[test]
fn test_non_script_imports_are_not_parsed() {
    // A `.css` import used to be parsed as TSX, fail, and be ignored;
    // now that a parse failure is an error, it must not be parsed at all.
    let files = [
        (
            "/app/main.tsx",
            r#"
                import './theme.css';
                import Header from './Header';
                export default function App() { return <VStack id="root"><Header /></VStack>; }
                "#,
        ),
        ("/app/theme.css", ".root { color: red; }"),
        ("/app/Header.tsx", "export default function Header() { return <Box id=\"hdr\" />; }"),
    ];
    let (pb, diagnostics) = compile_app(&files, CompilerProfile::Parity);
    let pb = pb.unwrap_or_else(|_| panic!("{diagnostics:?}"));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    assert_eq!(child_id(&screen, 0), "hdr");
    assert!(diagnostics.iter().all(|d| d.code != "AE1001"), "{diagnostics:?}");
}

#[test]
fn test_transitive_imports_resolve_in_the_importing_module() {
    // Route -> Header -> Logo. Header's own import binds <Logo /> inside
    // Header; the route, which never imports Logo, cannot use the tag.
    // Before 3.1 only the route's imports were walked, so Header's <Logo />
    // was unknown unless the route happened to import it as well.
    let logo = r#"export default function Logo() { return <Text id="logo">A</Text>; }"#;
    let header = r#"
            import Logo from './Logo';
            export default function Header() { return <HStack id="hdr"><Logo /></HStack>; }
        "#;
    let main = r#"
            import Header from './Header';
            export default function App() { return <VStack id="root"><Header /><Logo /></VStack>; }
        "#;
    let files = [("/app/main.tsx", main), ("/app/Header.tsx", header), ("/app/Logo.tsx", logo)];
    let (pb, diagnostics) = compile_app(&files, CompilerProfile::Permissive);
    let pb = pb.unwrap_or_else(|_| panic!("{diagnostics:?}"));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    assert_eq!(child_id(&screen, 0), "hdr");
    let hdr = screen.root().children().get(0).unwrap();
    assert_eq!(hdr.children().get(0).unwrap().id().to_str().unwrap(), "logo");
    let errors: Vec<&AetherDiagnostic> =
        diagnostics.iter().filter(|d| d.code == "AE1047").collect();
    assert_eq!(errors.len(), 1, "{diagnostics:?}");
    assert_eq!(errors[0].file_path, "/app/main.tsx");
    assert!(errors[0].message.starts_with("Unknown component <Logo>."), "{}", errors[0].message);
}

#[test]
fn test_a_module_sees_only_its_own_imports() {
    // The route imports Header and Logo; Header renders <Logo /> without
    // importing it. Header used to find Logo through the imports of
    // whichever route was compiling it, so the same component compiled or
    // failed depending on the route. A module's tags resolve against its
    // own imports and declarations, nothing else -- and the diagnostic is
    // positioned in Header's own source: its path, its line, its text,
    // not the route's line index applied to Header's offsets.
    let logo = r#"export default function Logo() { return <Text id="logo">A</Text>; }"#;
    let header = "export default function Header() {\n    return (\n        <HStack id=\"hdr\">\n            <Logo />\n        </HStack>\n    );\n}\n";
    let main = r#"import Header from './Header';
import Logo from './Logo';
export default function App() { return <VStack id="root"><Header /><Logo /></VStack>; }"#;
    let files = [("/app/main.tsx", main), ("/app/Header.tsx", header), ("/app/Logo.tsx", logo)];
    let (pb, diagnostics) = compile_app(&files, CompilerProfile::Permissive);
    let pb = pb.unwrap_or_else(|_| panic!("{diagnostics:?}"));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    assert_eq!(child_id(&screen, 0), "hdr");
    assert_eq!(child_id(&screen, 1), "logo");
    let errors: Vec<&AetherDiagnostic> =
        diagnostics.iter().filter(|d| d.code == "AE1047").collect();
    assert_eq!(errors.len(), 1, "{diagnostics:?}");
    let error = errors[0];
    assert!(error.message.starts_with("Unknown component <Logo>."), "{}", error.message);
    assert_eq!(error.file_path, "/app/Header.tsx");
    assert_eq!((error.span.line, error.span.column), (4, 13));
    assert_eq!(error.span.snippet, "            <Logo />");
    assert!(compile_app(&files, CompilerProfile::Parity).0.is_err());
}

#[test]
fn test_import_cycles_are_linked() {
    // A imports B and B imports A: a legal module graph, which the compiler
    // links rather than rejects. Each file is parsed once; the cycle closes
    // on the module already in the graph. Nothing renders itself here, so
    // nothing is wrong.
    let a = r#"
            import B from './B';
            export default function A() { return <HStack id="a"><B /></HStack>; }
        "#;
    let b = r#"
            import A from './A';
            export default function B() { return <Text id="b">b</Text>; }
        "#;
    let main = r#"
            import A from './A';
            export default function App() { return <VStack id="root"><A /></VStack>; }
        "#;
    let files = [("/app/main.tsx", main), ("/app/A.tsx", a), ("/app/B.tsx", b)];
    let (pb, diagnostics) = compile_app(&files, CompilerProfile::Parity);
    let pb = pb.unwrap_or_else(|_| panic!("{diagnostics:?}"));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    assert_eq!(child_id(&screen, 0), "a");
    let a_node = screen.root().children().get(0).unwrap();
    assert_eq!(a_node.children().get(0).unwrap().id().to_str().unwrap(), "b");
    assert!(
        diagnostics.iter().all(|d| d.code != "AE1047" && d.code != "AE1057"),
        "{diagnostics:?}"
    );
}

#[test]
fn test_render_recursion_through_an_import_cycle_is_an_error() {
    // A renders B and B renders A. The graph links; the expansion has no
    // end, and AE1057 says so where the cycle closes: in B.tsx, at B's
    // line.
    let a = r#"import B from './B';
export default function A() { return <HStack id="a"><B /></HStack>; }"#;
    let b = r#"import A from './A';
export default function B() { return <VStack id="b"><A /></VStack>; }"#;
    let main = r#"import A from './A';
export default function App() { return <VStack id="root"><A /></VStack>; }"#;
    let files = [("/app/main.tsx", main), ("/app/A.tsx", a), ("/app/B.tsx", b)];
    let (pb, diagnostics) = compile_app(&files, CompilerProfile::Permissive);
    assert!(pb.is_err());
    let errors: Vec<&AetherDiagnostic> =
        diagnostics.iter().filter(|d| d.code == "AE1057").collect();
    assert_eq!(errors.len(), 1, "{diagnostics:?}");
    assert_eq!(errors[0].file_path, "/app/B.tsx");
    assert_eq!(errors[0].span.line, 2);
    assert!(
        errors[0].message.starts_with("Component <A> renders itself (A \u{2192} B \u{2192} A)."),
        "{}",
        errors[0].message
    );
}

#[test]
fn test_a_module_imported_twice_is_parsed_once() {
    // main imports A and B; both import C. C enters the graph when A's
    // imports are walked and is linked, not parsed again, from B: its own
    // import diagnostics -- here AE1062 for a module that does not exist
    // -- are reported once, against C.tsx.
    let c = r#"
            import Gone from './Gone';
            export default function C() { return <Text id="c">c</Text>; }
        "#;
    let a = r#"
            import C from './C';
            export default function A() { return <HStack id="a"><C /></HStack>; }
        "#;
    let b = r#"
            import C from './C';
            export default function B() { return <HStack id="b"><C /></HStack>; }
        "#;
    let main = r#"
            import A from './A';
            import B from './B';
            export default function App() { return <VStack id="root"><A /><B /></VStack>; }
        "#;
    let files = [("/app/main.tsx", main), ("/app/A.tsx", a), ("/app/B.tsx", b), ("/app/C.tsx", c)];
    let (pb, diagnostics) = compile_app(&files, CompilerProfile::Permissive);
    let pb = pb.unwrap_or_else(|_| panic!("{diagnostics:?}"));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    for index in 0..2 {
        let parent = screen.root().children().get(index).unwrap();
        assert_eq!(parent.children().get(0).unwrap().id().to_str().unwrap(), "c");
    }
    let not_found: Vec<&AetherDiagnostic> =
        diagnostics.iter().filter(|d| d.code == "AE1062").collect();
    assert_eq!(not_found.len(), 1, "{diagnostics:?}");
    assert_eq!(not_found[0].file_path, "/app/C.tsx");
    assert_eq!(not_found[0].span.line, 2);
    assert!(diagnostics.iter().all(|d| d.code != "AE1047"), "{diagnostics:?}");
}

#[test]
fn test_syntax_errors_in_transitive_modules_are_reported() {
    // Route -> A -> B, with B unparsable. B is parsed when A's imports are
    // walked, so its syntax error is the build error, against B's path;
    // before 3.1 the compiler never opened B, and A's <B /> was an unknown
    // component instead.
    let b = "export default function B() { return <Box id=\"b\" ; }";
    let a = r#"
            import B from './B';
            export default function A() { return <HStack id="a"><B /></HStack>; }
        "#;
    let main = r#"
            import A from './A';
            export default function App() { return <VStack id="root"><A /></VStack>; }
        "#;
    let files = [("/app/main.tsx", main), ("/app/A.tsx", a), ("/app/B.tsx", b)];
    let (pb, diagnostics) = compile_app(&files, CompilerProfile::Permissive);
    assert!(pb.is_err());
    let syntax: Vec<&AetherDiagnostic> =
        diagnostics.iter().filter(|d| d.code == "AE1001").collect();
    assert!(!syntax.is_empty(), "{diagnostics:?}");
    assert!(syntax.iter().all(|d| d.file_path == "/app/B.tsx"), "{diagnostics:?}");
    assert!(diagnostics.iter().all(|d| d.code != "AE1047"), "{diagnostics:?}");
}

#[test]
fn test_an_imported_components_body_local_is_reported() {
    // The AE1051 audit used to read the route alone, so a local in an
    // imported component's JSX -- the same bug it catches in the route --
    // rendered nothing without a word. It reads each inlined component now,
    // in its own file: the finding names `Card.tsx` and a line in it.
    // `Unused` is never rendered, so its local is not reported; `LABEL` is a
    // plain constant the compiler inlines, so it is reachable.
    let card = r#"const LABEL = 'Items';
export function Card() {
    let total;
    return <Box id="card"><Text id="label">{LABEL}</Text><Text id="total">{total}</Text></Box>;
}
export function Unused() {
    let never;
    return <Text id="unused">{never}</Text>;
}
"#;
    let main = r#"
            import { Card } from './Card';
            export default function App() {
                return <VStack id="root"><Card /></VStack>;
            }
        "#;
    let files = [("/app/main.tsx", main), ("/app/Card.tsx", card)];
    let (result, diagnostics) = compile_app(&files, CompilerProfile::Parity);
    let findings: Vec<&AetherDiagnostic> =
        diagnostics.iter().filter(|d| d.code == "AE1051").collect();
    assert_eq!(findings.len(), 1, "{diagnostics:#?}");
    assert_eq!(
        findings[0].message,
        "'total' is declared inside the component and is not available inside a JSX expression."
    );
    assert_eq!(findings[0].file_path, "/app/Card.tsx");
    assert_eq!(findings[0].span.line, 4, "{:?}", findings[0].span);
    assert!(result.is_err(), "AE1051 is an error; parity refuses it");
}

#[test]
fn test_an_imported_module_is_audited_once_for_two_instances() {
    // Two `<Card />`s inline the same component twice; the audit reads it
    // once. The function-valued `const` at the top of the file is a helper
    // of the module, hoisted into the route's script with it (round 3 10b),
    // so a JSX expression calling it is not reported.
    let card = r#"
const fmt = (n) => `#${n}`;
export function Card({ n }) {
    let label;
    return <Box id="card"><Text>{label}</Text><Text>{fmt(n)}</Text></Box>;
}
"#;
    let main = r#"
            import { Card } from './Card';
            export default function App() {
                return <VStack id="root"><Card n={1} /><Card n={2} /></VStack>;
            }
        "#;
    let files = [("/app/main.tsx", main), ("/app/Card.tsx", card)];
    let (_, diagnostics) = compile_app(&files, CompilerProfile::Permissive);
    let messages: Vec<&str> =
        diagnostics.iter().filter(|d| d.code == "AE1051").map(|d| d.message.as_str()).collect();
    assert_eq!(
        messages,
        vec![
            "'label' is declared inside the component and is not available inside a JSX expression.",
        ],
        "{diagnostics:#?}"
    );
}

#[test]
fn test_an_imported_helper_called_from_a_handler_is_hoisted() {
    // Round 3 10b/10c: `fmt` (a function) and `shout` (a function-valued
    // `const`) of Card.tsx used to stay out of the route's script, so the
    // handler's `fmt(n)` was copied as written and `fmt` was undefined when
    // it ran. Now both are hoisted with the module's first inlining --
    // once for two instances -- and published.
    let card = r#"
function fmt(n) { return `#${n}`; }
const shout = (s) => s.toUpperCase();
export function Card({ n }) {
    return <Button id="card" onTap={() => shout(fmt(n))}>go</Button>;
}
"#;
    let main = r#"
            import { Card } from './Card';
            export default function App() {
                return <VStack id="root"><Card n={1} /><Card n={2} /></VStack>;
            }
        "#;
    let files = [("/app/main.tsx", main), ("/app/Card.tsx", card)];
    let (pb, diagnostics) = compile_app(&files, CompilerProfile::Parity);
    let pb = pb.unwrap_or_else(|_| panic!("{diagnostics:#?}"));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let module = &readable_js(screen.script_module().to_str().unwrap());
    assert_eq!(module.matches("function fmt(n)").count(), 1, "{module}");
    assert_eq!(module.matches("const shout =").count(), 1, "{module}");
    assert!(published_helpers(&*module).iter().any(|n| n == "fmt"), "{module}");
    assert!(published_helpers(&*module).iter().any(|n| n == "shout"), "{module}");
    assert_valid_js(module, "the script module with an imported module's helpers");
    let button = screen.root().children().get(0).unwrap();
    let payload = button.actions().get(0).unwrap().script_payload().to_str().unwrap().to_string();
    assert!(payload.contains("Aether.helpers.shout(Aether.helpers.fmt("), "{payload}");
}

/// The script module of a compile of `files` that must succeed under the
/// parity profile, checked to be valid JavaScript, with its screen.
fn parity_module(files: &[(&str, &str)]) -> (Vec<u8>, String) {
    let (pb, diagnostics) = compile_app(files, CompilerProfile::Parity);
    let pb = pb.unwrap_or_else(|_| panic!("{diagnostics:#?}"));
    let module = {
        let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
        readable_js(screen.script_module().to_str().unwrap())
    };
    assert_valid_js(&module, "the script module");
    (pb, module)
}

/// Every action payload of the screen `pb`, in document order.
fn payloads_of(pb: &[u8]) -> Vec<String> {
    let screen = UIScreen::parse(pb).expect("Protobuf parse failed");
    let mut out = Vec::new();
    action_payloads(&screen.root(), &mut out);
    out
}

#[test]
fn test_two_modules_declaring_the_same_helper_name_are_renamed_apart() {
    // One namespace, two `fmt`s and two `label`s. The second of each was
    // `AE1074` and left out, so Badge's tap ran Card's `fmt`. Now the
    // route's `label` keeps its name (the route claims first), Card's is
    // `label$1`; Card's `fmt`, reached first, keeps `fmt` and Badge's is
    // `fmt$1` -- and every call reaches the declaration it means.
    let card = r#"
function fmt(n) { return `#${n}`; }
const label = (s) => s;
export function Card({ n }) {
    return <Button id="card" onTap={() => label(fmt(n))}>go</Button>;
}
"#;
    let badge = r#"
function fmt(n) { return `(${n})`; }
export function Badge({ n }) {
    return <Button id="badge" onTap={() => fmt(n)}>go</Button>;
}
"#;
    let main = r#"
            import { Card } from './Card';
            import { Badge } from './Badge';
            function label(s) { return s + "!"; }
            export default function App() {
                return <VStack id="root" onTap={() => label("x")}><Card n={1} /><Badge n={2} /></VStack>;
            }
        "#;
    let files = [("/app/main.tsx", main), ("/app/Card.tsx", card), ("/app/Badge.tsx", badge)];
    let (pb, module) = parity_module(&files);
    assert!(module.contains("function label(s)"), "{module}");
    assert!(module.contains("const label$1 = (s) => s"), "{module}");
    assert!(module.contains("function fmt(n) {\n"), "{module}");
    assert!(module.contains("function fmt$1(n)"), "{module}");
    assert!(published_helpers(&*module).iter().any(|n| n == "fmt$1"), "{module}");
    let payloads = payloads_of(&pb);
    assert!(
        payloads.iter().any(|p| p.contains("Aether.helpers.label$1(Aether.helpers.fmt(1))")),
        "{payloads:?}"
    );
    assert!(payloads.iter().any(|p| p.contains("Aether.helpers.fmt$1(2)")), "{payloads:?}");
    assert!(payloads.iter().any(|p| p.contains("Aether.helpers.label(\"x\")")), "{payloads:?}");
}

#[test]
fn test_a_utility_modules_helper_called_from_a_route_handler_is_hoisted() {
    // utils.tsx has no component: nothing of it used to reach the script
    // module, so the route's handler called a `fmt` nobody declared. What
    // the route reads is hoisted now, and only that: `unused` stays out.
    let utils = r#"
export function fmt(n) { return `#${n}`; }
export function unused() { return 0; }
"#;
    let main = r#"
            import { fmt } from './utils';
            export default function App() {
                return <Button id="root" onTap={() => fmt(1)}>go</Button>;
            }
        "#;
    let files = [("/app/main.tsx", main), ("/app/utils.tsx", utils)];
    let (pb, module) = parity_module(&files);
    assert_eq!(module.matches("function fmt(n)").count(), 1, "{module}");
    assert!(!module.contains("unused"), "{module}");
    assert!(published_helpers(&*module).iter().any(|n| n == "fmt"), "{module}");
    let payloads = payloads_of(&pb);
    assert!(payloads.iter().any(|p| p.contains("Aether.helpers.fmt(1)")), "{payloads:?}");
}

#[test]
fn test_a_helper_chain_across_two_modules_is_hoisted_transitively() {
    // Card's `label` calls `fmt` of format.tsx, which reads that file's
    // `PREFIX`: all three go in, format.tsx's first -- it is imported by
    // Card.tsx, so it evaluates before it -- and `label`'s call to `fmt` is
    // to the declaration it imports.
    let format = r##"
const PREFIX = "#";
export function fmt(n) { return PREFIX + n; }
export function other() { return 1; }
"##;
    let card = r#"
import { fmt } from './format';
function label(n) { return "[" + fmt(n) + "]"; }
export function Card({ n }) {
    return <Button id="card" onTap={() => label(n)}>go</Button>;
}
"#;
    let main = r#"
            import { Card } from './Card';
            export default function App() {
                return <VStack id="root"><Card n={1} /></VStack>;
            }
        "#;
    let files = [("/app/main.tsx", main), ("/app/Card.tsx", card), ("/app/format.tsx", format)];
    let (_, module) = parity_module(&files);
    let prefix = module.find("const PREFIX = \"#\"").unwrap_or_else(|| panic!("{module}"));
    let fmt = module.find("function fmt(n)").unwrap_or_else(|| panic!("{module}"));
    let label = module.find("function label(n)").unwrap_or_else(|| panic!("{module}"));
    assert!(prefix < fmt && fmt < label, "{module}");
    assert!(!module.contains("other"), "{module}");
}

#[test]
fn test_alias_imports_of_two_same_named_helpers_reach_their_declarations() {
    // `fmtA` and `fmtB` are the `fmt` of two files. The script module
    // declares each once, under the name it claimed, and the handler's
    // calls go to the declaration each alias binds.
    let a = r#"export function fmt(n) { return "a" + n; }"#;
    let b = r#"export function fmt(n) { return "b" + n; }"#;
    let main = r#"
            import { fmt as fmtA } from './a';
            import { fmt as fmtB } from './b';
            function both(n) { return fmtA(n) + fmtB(n); }
            export default function App() {
                return <VStack id="root">
                    <Button id="x" onTap={() => fmtA(1) + fmtB(2)}>x</Button>
                    <Button id="y" onTap={() => both(3)}>y</Button>
                </VStack>;
            }
        "#;
    let files = [("/app/main.tsx", main), ("/app/a.tsx", a), ("/app/b.tsx", b)];
    let (pb, module) = parity_module(&files);
    assert!(module.contains("return \"a\" + n"), "{module}");
    assert!(module.contains("function fmt$1(n)"), "{module}");
    assert!(module.contains("return fmt(n) + fmt$1(n)"), "{module}");
    assert!(!module.contains("fmtA") && !module.contains("fmtB"), "{module}");
    let payloads = payloads_of(&pb);
    assert!(
        payloads.iter().any(|p| p.contains("Aether.helpers.fmt(1) + Aether.helpers.fmt$1(2)")),
        "{payloads:?}"
    );
}

#[test]
fn test_body_helpers_of_components_of_two_modules_are_renamed_apart() {
    // The helpers write session state, which every instance shares, so
    // they are hoisted; an instance's own state would make them captures
    // (`instances.rs`).
    // Each file's component validates in a body helper named `validate`;
    // both are hoisted, the second as `validate$1`, each called by its own
    // component's handler.
    let form = r#"
export function Form() {
    const [name, setName] = useSession("");
    const validate = () => { while (false) {} setName(name.trim()); };
    return <Button id="form" onTap={() => validate()}>ok</Button>;
}
"#;
    let signup = r#"
export function Signup() {
    const [email, setEmail] = useSession("");
    const validate = () => { while (false) {} setEmail(email.toLowerCase()); };
    return <Button id="signup" onTap={() => validate()}>ok</Button>;
}
"#;
    let main = r#"
            import { Form } from './Form';
            import { Signup } from './Signup';
            export default function App() {
                return <VStack id="root"><Form /><Signup /></VStack>;
            }
        "#;
    let files = [("/app/main.tsx", main), ("/app/Form.tsx", form), ("/app/Signup.tsx", signup)];
    let (pb, module) = parity_module(&files);
    assert_eq!(module.matches("const validate =").count(), 1, "{module}");
    assert_eq!(module.matches("const validate$1 =").count(), 1, "{module}");
    let payloads = payloads_of(&pb);
    assert!(payloads.iter().any(|p| p.trim() == "Aether.helpers.validate();"), "{payloads:?}");
    assert!(payloads.iter().any(|p| p.trim() == "Aether.helpers.validate$1();"), "{payloads:?}");
}

#[test]
fn test_an_imported_helper_of_a_module_that_is_never_inlined_is_not_hoisted() {
    // Only `Card` is rendered: the helpers of `unused.tsx`, whose
    // component is imported but never used as a tag, stay out.
    let card = r#"
function fmt(n) { return `#${n}`; }
export function Card({ n }) {
    return <Button id="card" onTap={() => fmt(n)}>go</Button>;
}
"#;
    let unused = r#"
function pad(n) { return ` ${n} `; }
export function Unused() {
    return <Button id="unused" onTap={() => pad(1)}>go</Button>;
}
"#;
    let main = r#"
            import { Card } from './Card';
            import { Unused } from './unused';
            export default function App() {
                return <VStack id="root"><Card n={1} /></VStack>;
            }
        "#;
    let files = [("/app/main.tsx", main), ("/app/Card.tsx", card), ("/app/unused.tsx", unused)];
    let (pb, diagnostics) = compile_app(&files, CompilerProfile::Parity);
    let pb = pb.unwrap_or_else(|_| panic!("{diagnostics:#?}"));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let module = &readable_js(screen.script_module().to_str().unwrap());
    assert!(module.contains("function fmt(n)"), "{module}");
    assert!(!module.contains("pad"), "{module}");
}

#[test]
fn test_a_body_helper_named_like_its_modules_helper_is_renamed() {
    // The helpers write session state, which every instance shares, so
    // they are hoisted; an instance's own state would make them captures
    // (`instances.rs`).
    // The same file's top-level `fmt` (hoisted: `show` reads it) and a
    // component body's `fmt` are two declarations. The top-level one is
    // claimed when the component's reads are, before its body is walked;
    // the body's is `fmt$1`, and the tap calls it rather than the other.
    let card = r#"
function fmt(n) { return `#${n}`; }
function show(n) { return fmt(n); }
export function Card({ n }) {
    const [c, setC] = useSession(0);
    const fmt = () => { while (false) {} setC(c + 1); };
    return <Box id="card">
        <Button id="bump" onTap={fmt}>go</Button>
        <Button id="show" onTap={() => alert(show(n))}>show</Button>
    </Box>;
}
"#;
    let main = r#"
            import { Card } from './Card';
            export default function App() {
                return <VStack id="root"><Card n={1} /></VStack>;
            }
        "#;
    let files = [("/app/main.tsx", main), ("/app/Card.tsx", card)];
    let (pb, module) = parity_module(&files);
    assert_eq!(module.matches("function fmt(n)").count(), 1, "{module}");
    assert_eq!(module.matches("const fmt$1 =").count(), 1, "{module}");
    assert!(module.contains("return fmt(n)"), "{module}");
    let payloads = payloads_of(&pb);
    assert!(payloads.iter().any(|p| p.contains("Aether.helpers.fmt$1(")), "{payloads:?}");
    assert!(payloads.iter().any(|p| p.contains("Aether.helpers.show(1)")), "{payloads:?}");
}

#[test]
fn test_an_imported_helper_carries_the_module_constants_it_reads() {
    // `fmt` reads `PREFIX`, which reads `BASE`: both constants go into the
    // script module with it, in file order -- a component of the module has
    // them substituted at build time, but a helper runs later. `UNUSED` is
    // read by no helper and stays out.
    let card = r#"
const BASE = "no";
const UNUSED = 42;
const PREFIX = BASE + ". ";
function fmt(n) { return PREFIX + n; }
export function Card({ n }) {
    return <Button id="card" onTap={() => fmt(n)}>go</Button>;
}
"#;
    let main = r#"
            import { Card } from './Card';
            export default function App() {
                return <VStack id="root"><Card n={1} /></VStack>;
            }
        "#;
    let files = [("/app/main.tsx", main), ("/app/Card.tsx", card)];
    let (pb, diagnostics) = compile_app(&files, CompilerProfile::Parity);
    let pb = pb.unwrap_or_else(|_| panic!("{diagnostics:#?}"));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let module = &readable_js(screen.script_module().to_str().unwrap());
    let base = module.find("const BASE = \"no\";").unwrap_or_else(|| panic!("{module}"));
    let prefix = module.find("const PREFIX =").unwrap_or_else(|| panic!("{module}"));
    let fmt = module.find("function fmt(n)").unwrap_or_else(|| panic!("{module}"));
    assert!(base < prefix && prefix < fmt, "{module}");
    assert!(!module.contains("UNUSED"), "{module}");
    // Only `fmt` reads `PREFIX`: it stays a local of the module.
    assert!(!published_helpers(&*module).iter().any(|n| n == "PREFIX"), "{module}");
    assert_valid_js(module, "the script module with a module's constants");
}

#[test]
fn test_two_byte_identical_component_files_nest_without_a_false_recursion() {
    // Round 3 #11: the module cache shares one parse between byte-identical
    // files, so `WrapA` and `WrapB` were one function pointer, and nesting
    // one in the other was reported as a component rendering itself.
    let wrap = r#"
            export default function Wrap({ children }) {
                return <VStack>{children}</VStack>;
            }
        "#;
    let main = r#"
            import WrapA from './WrapA';
            import WrapB from './WrapB';
            export default function App() {
                return <Box id="root"><WrapA><WrapB><Text id="t">hi</Text></WrapB></WrapA></Box>;
            }
        "#;
    let files = [("/app/main.tsx", main), ("/app/WrapA.tsx", wrap), ("/app/WrapB.tsx", wrap)];
    let (pb, diagnostics) = compile_app(&files, CompilerProfile::Parity);
    let pb = pb.unwrap_or_else(|_| panic!("{diagnostics:?}"));
    assert!(!diagnostics.iter().any(|d| d.code == "AE1057"), "{diagnostics:?}");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let outer = screen.root().children().get(0).unwrap();
    let inner = outer.children().get(0).unwrap();
    assert_eq!(inner.children().get(0).unwrap().id().to_str().unwrap(), "t");
}

#[test]
fn test_stylesheets_of_the_same_name_in_two_modules_stay_apart() {
    // Round 3 #14: the stylesheet table was keyed `(block, entry)` across
    // every module, so two files' `styles.box` overwrote each other (and the
    // route's), and a namespace import copied blocks in hash order.
    let card = |padding: u32, id: &str| {
        format!(
            r#"
            const styles = StyleSheet.create({{ box: {{ padding: {padding} }} }});
            export default function Card() {{
                return <Box id="{id}" style={{styles.box}} />;
            }}
        "#
        )
    };
    let (a, b) = (card(4, "a"), card(12, "b"));
    let main = r#"
            import CardA from './CardA';
            import CardB from './CardB';
            const styles = StyleSheet.create({ box: { padding: 20 } });
            export default function App() {
                return <VStack id="root" style={styles.box}><CardA /><CardB /></VStack>;
            }
        "#;
    for _ in 0..5 {
        let files = [
            ("/app/main.tsx", main),
            ("/app/CardA.tsx", a.as_str()),
            ("/app/CardB.tsx", b.as_str()),
        ];
        let (pb, diagnostics) = compile_app(&files, CompilerProfile::Parity);
        let pb = pb.unwrap_or_else(|_| panic!("{diagnostics:?}"));
        let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
        let root = screen.root();
        assert_eq!(root.layout_style().padding().top().dp(), 20.0);
        let padding =
            |i: usize| root.children().get(i).unwrap().layout_style().padding().top().dp();
        assert_eq!((padding(0), padding(1)), (4.0, 12.0));
    }
}

#[test]
fn test_a_prop_named_like_a_top_level_component_shadows_it() {
    // Round 3 #15: a tag resolved by name found the file's `Glyph` even
    // inside `Row`, whose prop `Glyph` shadows it -- React renders the prop.
    // The prop holds a string, not a component, so there is nothing to
    // inline (M4 inlines a prop that holds one); the compiler says so
    // instead of inlining the wrong component.
    let main = r#"
            function Glyph() { return <Text id="top-glyph">top</Text>; }
            function Row({ Glyph }) { return <HStack id="row"><Glyph /></HStack>; }
            export default function App() {
                return <VStack id="root"><Glyph /><Row Glyph="x" /></VStack>;
            }
        "#;
    let files = [("/app/main.tsx", main)];
    let (pb, diagnostics) = compile_app(&files, CompilerProfile::Permissive);
    let pb = pb.unwrap_or_else(|_| panic!("{diagnostics:?}"));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    // The route's own `<Glyph />` is the component.
    assert_eq!(child_id(&screen, 0), "top-glyph");
    let row = screen.root().children().get(1).unwrap();
    assert!(!format!("{row:?}").contains("top-glyph"), "{row:?}");
    let found: Vec<&AetherDiagnostic> = diagnostics.iter().filter(|d| d.code == "AE1047").collect();
    assert_eq!(found.len(), 1, "{diagnostics:?}");
    assert_eq!(found[0].title, "Component Tag Names a Prop or Local");
    assert_eq!(
        found[0].message,
        "<Glyph> does not resolve to a component. `Glyph` here is a prop of the enclosing component, and the value it holds here is not a component: only a top-level component (passed in, defaulted, or chosen by a condition) renders at the tag."
    );
}

#[test]
fn test_lowercase_const_arrow_and_function_expression_exports_are_bound_and_hoisted() {
    let utils = r#"
export const fmt = (n: number) => `#${n}`;
const pad = function(s: string) { return `[${s}]`; };
export { pad as bracket };
"#;
    let main = r#"
            import { fmt, bracket } from './utils';
            export default function App() {
                const [n, setN] = useState(5);
                return (
                    <VStack id="root">
                        <Text id="cel">{fmt(n)}</Text>
                        <Button id="btn" onTap={() => bracket(fmt(n))}>go</Button>
                    </VStack>
                );
            }
        "#;
    let files = [("/app/main.tsx", main), ("/app/utils.ts", utils)];
    let (pb, module) = parity_module(&files);
    assert!(module.contains("const fmt = (n) => `#${n}`"), "{module}");
    assert!(module.contains("const pad = function(s)"), "{module}");
    assert!(published_helpers(&*module).iter().any(|n| n == "fmt"), "{module}");
    assert!(published_helpers(&*module).iter().any(|n| n == "pad"), "{module}");
    let payloads = payloads_of(&pb);
    assert!(
        payloads.iter().any(|p| p.contains("Aether.helpers.pad(Aether.helpers.fmt(")),
        "{payloads:?}"
    );
}

#[test]
fn test_anonymous_and_identifier_default_exports_work_for_components_helpers_and_values() {
    let anon_comp = r#"
export default ({ label }: { label: string }) => <Text id="anon-comp">{label}</Text>;
"#;
    let anon_fn_helper = r#"
export default function(n: number) { return n * 2; }
"#;
    let anon_arrow_helper = r#"
export default (s: string) => s.trim();
"#;
    let ident_helper = r#"
const triple = (n: number) => n * 3;
export default triple;
"#;
    let anon_value = r#"
export default "v2.0";
"#;
    let main = r#"
            import AnonComp from './AnonComp';
            import doubleIt from './doubleIt';
            import trimIt from './trimIt';
            import tripleIt from './tripleIt';
            import version from './version';
            export default function App() {
                return (
                    <VStack id="root">
                        <AnonComp label="hi" />
                        <Button id="b" onTap={() => trimIt(version) + doubleIt(2) + tripleIt(3)}>
                            go
                        </Button>
                    </VStack>
                );
            }
        "#;
    let files = [
        ("/app/main.tsx", main),
        ("/app/AnonComp.tsx", anon_comp),
        ("/app/doubleIt.ts", anon_fn_helper),
        ("/app/trimIt.ts", anon_arrow_helper),
        ("/app/tripleIt.ts", ident_helper),
        ("/app/version.ts", anon_value),
    ];
    let (pb, module) = parity_module(&files);
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    assert_eq!(child_id(&screen, 0), "anon-comp");
    assert!(module.contains("function default_export$2(n)"), "{module}");
    assert!(module.contains("const default_export = (s) => s.trim()"), "{module}");
    assert!(module.contains("const triple = (n) => n * 3"), "{module}");
    assert!(module.contains("const default_export$1 = \"v2.0\""), "{module}");
    let payloads = payloads_of(&pb);
    assert!(
        payloads.iter().any(|p| p.contains(
            "Aether.helpers.default_export(Aether.helpers.default_export$1) + Aether.helpers.default_export$2(2) + Aether.helpers.triple(3)"
        )),
        "{payloads:?}"
    );
}

#[test]
fn test_barrel_reexports_named_default_star_and_stylesheets() {
    let badge = r#"
export default ({ text }: { text: string }) => <Text id="badge">{text}</Text>;
"#;
    let math = r#"
export const addOne = (n: number) => n + 1;
export function double(n: number) { return n * 2; }
"#;
    let styles = r#"
export const cardStyles = StyleSheet.create({ box: { padding: 14 } });
"#;
    let sub_barrel = r#"
export * from './math';
export { default as Badge } from './Badge';
"#;
    let barrel = r#"
export * from './sub_barrel';
export { addOne as increment } from './math';
export { cardStyles as themeStyles } from './styles';
export * as mathNs from './math';
"#;
    let main = r#"
            import { Badge, double, increment, themeStyles, mathNs } from './barrel';
            export default function App() {
                return (
                    <VStack id="root" style={themeStyles.box}>
                        <Badge text="ok" />
                        <Button id="btn" onTap={() => double(increment(1))}>go</Button>
                    </VStack>
                );
            }
        "#;
    let files = [
        ("/app/main.tsx", main),
        ("/app/barrel.ts", barrel),
        ("/app/sub_barrel.ts", sub_barrel),
        ("/app/Badge.tsx", badge),
        ("/app/math.ts", math),
        ("/app/styles.ts", styles),
    ];
    let (pb, module) = parity_module(&files);
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    assert_eq!(screen.root().layout_style().padding().top().dp(), 14.0);
    assert_eq!(child_id(&screen, 0), "badge");
    assert!(module.contains("const addOne = (n) => n + 1"), "{module}");
    assert!(module.contains("function double(n)"), "{module}");
    let payloads = payloads_of(&pb);
    assert!(
        payloads.iter().any(|p| p.contains("Aether.helpers.double(Aether.helpers.addOne(1))")),
        "{payloads:?}"
    );
}

#[test]
fn test_phase2_imported_constants_nested_objects_namespaces_styles_classes_and_spreads() {
    let base_tokens = r##"
export const BASE_COLORS = { primary: "#2563eb", secondary: "#64748b" };
export const BASE_PADDING = 18;
export const BASE_CLASS = "rounded-lg";
export default { elevation: 4 };
"##;
    let theme = r##"
import defaultTokens, { BASE_COLORS, BASE_PADDING, BASE_CLASS } from './base_tokens';
export const THEME = {
    colors: { ...BASE_COLORS, accent: "#10b981" },
    cardStyle: { padding: BASE_PADDING },
    boxProps: { id: "spread-box" },
    elevation: defaultTokens.elevation,
};
export const DERIVED_CLASS = `${BASE_CLASS} shadow-md`;
export const PALETTE = ["red", "green", "blue"];
export const sheet = StyleSheet.create({
    container: { gap: 12 },
});
export * as tokensNs from './base_tokens';
"##;
    let main = r##"
import * as themeNs from './theme';
import { THEME, DERIVED_CLASS, PALETTE } from './theme';

export default function App() {
    const [idx, setIdx] = useState(1);
    const { primary } = THEME.colors;
    const { BASE_PADDING } = themeNs.tokensNs;
    return (
        <VStack id="root" style={[themeNs.sheet.container, THEME.cardStyle]} className={DERIVED_CLASS}>
            <Box {...THEME.boxProps} className={themeNs.tokensNs.BASE_CLASS}>
                <Text id="color">{primary}</Text>
                <Text id="accent">{themeNs.THEME.colors.accent}</Text>
                <Text id="pad">{BASE_PADDING + THEME.elevation}</Text>
                <Text id="pal">{PALETTE[1]}</Text>
                <Text id="keys">{Object.keys(THEME.colors).join(",")}</Text>
            </Box>
        </VStack>
    );
}
"##;
    let files =
        [("/app/main.tsx", main), ("/app/theme.ts", theme), ("/app/base_tokens.ts", base_tokens)];
    let (pb, _) = parity_module(&files);
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    assert_eq!(screen.root().layout_style().gap().dp(), 12.0);
    assert_eq!(binding_atoms(&screen.root(), "padding"), vec!["int:18"]);
    let root_classes: Vec<&str> =
        screen.root().class_selectors().iter().map(|s| s.to_str().unwrap()).collect();
    assert!(root_classes.contains(&"rounded-lg"), "{root_classes:?}");
    assert!(root_classes.contains(&"shadow-md"), "{root_classes:?}");
    let box_node = screen.root().children().get(0).unwrap();
    assert_eq!(box_node.id().to_str().unwrap(), "spread-box");
    let color_node = box_node.children().get(0).unwrap();
    assert_eq!(binding_atoms(&color_node, "value"), vec!["str:#2563eb"]);
    let accent_node = box_node.children().get(1).unwrap();
    assert_eq!(binding_atoms(&accent_node, "value"), vec!["str:#10b981"]);
    let pad_node = box_node.children().get(2).unwrap();
    assert_eq!(binding_atoms(&pad_node, "value"), vec!["str:22"]);
    let pal_node = box_node.children().get(3).unwrap();
    assert_eq!(binding_atoms(&pal_node, "value"), vec!["str:green"]);
    let keys_node = box_node.children().get(4).unwrap();
    assert_eq!(
        binding_atoms(&keys_node, "value"),
        vec!["fn:join", "str:primary", "str:secondary", "str:accent", "str:,"]
    );
}

#[test]
fn test_phase2_transitive_pure_helpers_namespace_helpers_and_object_methods_inline_to_cel() {
    let rates = r#"
export const TAX_RATE = 0.1;
export const clamp = (v: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, v));
"#;
    let pricing = r#"
import { TAX_RATE, clamp } from './rates';
const BASE_FEE = 5;
export function withTax(amount: number) {
    const clamped = clamp(amount, 0, 1000);
    return clamped + clamped * TAX_RATE + BASE_FEE;
}
export const UTILS = {
    withTax,
    double: (x: number) => withTax(x) * 2,
};
export default (x: number) => withTax(x) + 1;
"#;
    let main = r#"
import defaultCalc, { withTax, UTILS } from './pricing';
import * as pricingNs from './pricing';

export default function App() {
    const [price, setPrice] = useState(100);
    return (
        <VStack id="root">
            <Text id="direct">{withTax(price)}</Text>
            <Text id="ns">{pricingNs.withTax(price)}</Text>
            <Text id="obj-shorthand">{UTILS.withTax(price)}</Text>
            <Text id="obj-method">{ pricingNs.UTILS.double(price) }</Text>
            <Text id="default-fn">{defaultCalc(price)}</Text>
        </VStack>
    );
}
"#;
    let files = [("/app/main.tsx", main), ("/app/pricing.ts", pricing), ("/app/rates.ts", rates)];
    let (pb, module) = parity_module(&files);
    assert!(
        !module.contains("__ae_derive") && !module.contains("__ae_derived_"),
        "transitive, namespace and object-method helpers must inline to CEL, not fall back to script derivation:\n{module}"
    );
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    assert_eq!(screen.root().children().len(), 5);
    for i in 0..5 {
        let child = screen.root().children().get(i).unwrap();
        assert_eq!(
            child.state_bindings().len(),
            1,
            "child {i} should have a compiled CEL state binding: {child:?}"
        );
        let atoms = binding_atoms(&child, "value");
        assert!(
            atoms.iter().any(|a| a == "id:price")
                && atoms.iter().any(|a| a == "fn:max")
                && atoms.iter().any(|a| a == "fn:min")
                && !atoms.iter().any(|a| a.contains("__ae_derived_")),
            "child {i} should inline clamp(...) over `price` into CEL: {atoms:?}"
        );
    }
}

#[test]
fn test_phase2_jsx_namespace_member_components_and_imported_command_helpers() {
    let ui = r#"
export interface BadgeProps { label: string }
export function Badge({ label }: BadgeProps) {
    return <Text id="ns-badge">{label}</Text>;
}
"#;
    let actions = r#"
const BASE_ROUTE = "/items/";
export function goToItem(id: string) {
    Aether.navigate(BASE_ROUTE + id);
}
export const nav = {
    goHome: () => Aether.navigate("/home"),
};
"#;
    let barrel = r#"
export * as ui from './ui';
export * as actions from './actions';
"#;
    let main = r#"
import * as uiNs from './ui';
import * as pkg from './barrel';
import { goToItem, nav } from './actions';

type Props = uiNs.BadgeProps;

export default function App() {
    const [itemId, setItemId] = useState("42");
    return (
        <VStack id="root">
            <uiNs.Badge label="direct-ns" />
            <pkg.ui.Badge label="nested-ns" />
            <Button id="b1" onTap={() => goToItem(itemId)}>Item</Button>
            <Button id="b2" onTap={() => pkg.actions.goToItem(itemId)}>NsItem</Button>
            <Button id="b3" onTap={nav.goHome}>Home</Button>
        </VStack>
    );
}
"#;
    let files = [
        ("/app/main.tsx", main),
        ("/app/ui.tsx", ui),
        ("/app/actions.ts", actions),
        ("/app/barrel.ts", barrel),
    ];
    let (pb, module) = parity_module(&files);
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    assert_eq!(child_id(&screen, 0), "ns-badge");
    assert_eq!(child_id(&screen, 1), "ns-badge");
    assert!(
        !module.contains("__ae_ns_"),
        "member tags (`<uiNs.Badge/>`) and type references (`uiNs.BadgeProps`) do not use the namespace as an object:\n{module}"
    );
    assert!(
        payloads_of(&pb).iter().all(String::is_empty),
        "all imported action helpers should lower to typed commands with zero script_payload: {:?}",
        payloads_of(&pb)
    );
    for idx in 2..5 {
        let btn = screen.root().children().get(idx).unwrap();
        let act = btn.actions().get(0).unwrap();
        assert_eq!(act.commands().len(), 1, "button {idx} should have 1 typed command: {act:?}");
        assert_eq!(act.commands().get(0).unwrap().r#type(), CommandType::Navigate);
    }
}

#[test]
fn test_phase3_namespace_member_hoisting_and_whole_namespace_objects_in_script_tier() {
    let utils = r#"
export const PREFIX: string = "val:";
export function complexFmt(n: number): string {
    let acc = 0;
    for (let i = 0; i < n; i++) {
        acc += i;
    }
    return PREFIX + acc;
}
export function unusedHelper(): number {
    return 999;
}
"#;
    let extra = r#"
export const TAG = "extra";
export function describe(k: string): string {
    return TAG + ":" + k;
}
"#;
    let barrel = r#"
export * as utils from './utils';
export * as extra from './extra';
"#;
    let main = r#"
import * as utils from './utils';
import * as pkg from './barrel';

export default function App() {
    const [out, setOut] = useState("");
    return (
        <VStack id="root">
            <Button id="b1" onTap={() => {
                const a = utils.complexFmt(5);
                const b = pkg.utils.complexFmt(3);
                const keys = Object.keys(pkg.extra).join(",");
                setOut(a + "|" + b + "|" + keys);
            }}>Run</Button>
        </VStack>
    );
}
"#;
    let files = [
        ("/app/main.tsx", main),
        ("/app/utils.ts", utils),
        ("/app/extra.ts", extra),
        ("/app/barrel.ts", barrel),
    ];
    let (pb, module) = parity_module(&files);
    assert!(
        module.contains("function complexFmt(n)"),
        "complexFmt should be hoisted and TS-stripped in script_module:\n{module}"
    );
    assert!(
        module.contains("const PREFIX = \"val:\""),
        "PREFIX read by complexFmt should be hoisted in script_module:\n{module}"
    );
    assert!(
        !module.contains("unusedHelper"),
        "unusedHelper should be tree-shaken when only utils.complexFmt is accessed:\n{module}"
    );
    assert!(
        module.contains("const __ae_ns_3 = {")
            && module.contains("get TAG() {")
            && module.contains("return TAG;")
            && module.contains("get describe() {"),
        "pkg.extra used as a whole namespace object should synthesize a getter-based __ae_ns_ in script_module:\n{module}"
    );
    let payloads = payloads_of(&pb);
    assert_eq!(payloads.len(), 1);
    assert!(
        payloads[0].contains("Aether.helpers.complexFmt(5)")
            && payloads[0].contains("Aether.helpers.complexFmt(3)")
            && payloads[0].contains("Object.keys(Aether.helpers.__ae_ns_"),
        "handler payload should rewrite namespace member calls and whole-namespace refs:\n{}",
        payloads[0]
    );
}

#[test]
fn test_phase3_exported_classes_and_default_expressions_hoisted_and_stripped() {
    let classes = r##"
export default class DefaultCounter {
    private step: number = 2;
    next(v: number): number {
        return v + this.step;
    }
}
export class Formatter<T> {
    readonly prefix: string;
    constructor(prefix: string) {
        this.prefix = prefix;
    }
    format(item: T): string {
        return `${this.prefix}${String(item)}`;
    }
}
export const MathUtils = {
    clamp(val: number, lo: number, hi: number): number {
        let r = val;
        if (r < lo) r = lo;
        if (r > hi) r = hi;
        return r;
    }
};
"##;
    let main = r##"
import CounterCls, { Formatter, MathUtils } from './classes';

class LocalScaler {
    scale(x: number): number {
        return x * 10;
    }
}

export default function App() {
    const [label, setLabel] = useState("");
    return (
        <VStack id="root">
            <Button id="b1" onTap={() => {
                const c = new CounterCls();
                const f = new Formatter<number>("#");
                const s = new LocalScaler();
                const v = MathUtils.clamp(c.next(s.scale(3)), 0, 100);
                setLabel(f.format(v));
            }}>Compute</Button>
        </VStack>
    );
}
"##;
    let files = [("/app/main.tsx", main), ("/app/classes.ts", classes)];
    let (pb, module) = parity_module(&files);
    assert!(
        module.contains("class DefaultCounter")
            && module.contains("class Formatter")
            && module.contains("class LocalScaler")
            && module.contains("const MathUtils ="),
        "exported and local classes and object utilities should be hoisted into script_module:\n{module}"
    );
    assert!(
        !module.contains("<T>") && !module.contains("private ") && !module.contains("readonly "),
        "TypeScript class modifiers and generics must be stripped in script_module:\n{module}"
    );
    let payloads = payloads_of(&pb);
    assert_eq!(payloads.len(), 1);
    assert!(
        payloads[0].contains("new Aether.helpers.DefaultCounter()")
            && payloads[0].contains("new Aether.helpers.Formatter(\"#\")")
            && payloads[0].contains("new Aether.helpers.LocalScaler()")
            && payloads[0].contains("Aether.helpers.MathUtils.clamp("),
        "handler payload should reference hoisted classes and objects via Aether.helpers:\n{}",
        payloads[0]
    );
}

#[test]
fn test_phase4_automatic_script_module_state_derivation_for_complex_helpers_classes_and_use_memo() {
    let helpers = r##"
export function computeSummary(items: number[], rate: number) {
    while (false) {}
    let total = 0;
    for (const x of items) {
        total += x * rate;
    }
    return { total, count: items.length };
}

export class PriceFormatter {
    prefix: string;
    constructor(prefix: string) {
        this.prefix = prefix;
    }
    format(amount: number): string {
        return this.prefix + String(amount);
    }
}
"##;
    let main = r##"
import { useMemo, useState } from 'react';
import { computeSummary, PriceFormatter } from './helpers';

export default function App() {
    const [items] = useState([10, 20, 30]);
    const [rate] = useState(2);
    const [currency] = useState("$");
    const summary = computeSummary(items, rate);
    const { total, count } = summary;
    const fmt = new PriceFormatter(currency);
    const formatted = fmt.format(total);
    const memoBonus = useMemo(() => {
        let acc = 0;
        for (const n of items) {
            if (n > 15) acc += n;
        }
        return acc * rate;
    }, [items, rate]);

    return (
        <VStack id="root">
            <Text id="t1">{summary.total}</Text>
            <Text id="t2">{count}</Text>
            <Text id="t3">{formatted}</Text>
            <Text id="t4">{memoBonus}</Text>
            <Text id="t5">{new PriceFormatter(currency).format(summary.count)}</Text>
        </VStack>
    );
}
"##;
    let files = [("/app/main.tsx", main), ("/app/helpers.ts", helpers)];
    let (pb, module) = parity_module(&files);
    assert!(
        module.contains("function computeSummary(")
            && module.contains("class PriceFormatter")
            && module.contains("const __ae_derive = () =>")
            && published_helpers(&*module).iter().any(|n| n == "__ae_derive")
            && module.contains("__ae_derive();"),
        "expected hoisted helpers, class, and __ae_derive in script_module:\n{module}"
    );
    assert!(
        module.contains("Aether.write(\"__ae_derived_summary_1\", computeSummary(Aether.read(\"items\"), Aether.read(\"rate\")))")
            && module.contains("Aether.write(\"__ae_derived_formatted_2\", new PriceFormatter(Aether.read(\"currency\")).format(Aether.read(\"__ae_derived_summary_1\").total))")
            && module.contains("Aether.write(\"__ae_derived_memoBonus_3\", (() => {")
            && module.contains("Aether.write(\"__ae_derived_4\", new PriceFormatter(Aether.read(\"currency\")).format(Aether.read(\"__ae_derived_summary_1\").count))"),
        "expected derived state writes in __ae_derive:\n{module}"
    );
    let screen = UIScreen::parse(&pb).unwrap();
    let initial = screen.initial_state();
    assert!(
        initial.contains_key("__ae_derived_summary_1")
            && initial.contains_key("__ae_derived_formatted_2")
            && initial.contains_key("__ae_derived_memoBonus_3")
            && initial.contains_key("__ae_derived_4"),
        "expected derived keys in initial_state"
    );
}

#[test]
fn test_phase4_inlined_component_multiple_instances_derive_distinct_state_keys() {
    let stats = r##"
export function sumLoop(values: number[]): number {
    while (false) {}
    let s = 0;
    for (const v of values) {
        s += v;
    }
    return s;
}
"##;
    let card = r##"
import { sumLoop } from './stats';

export function StatCard({ id, values }: { id: string; values: number[] }) {
    const total = sumLoop(values);
    return <Text id={id}>{total}</Text>;
}
"##;
    let main = r##"
import { useState } from 'react';
import { StatCard } from './StatCard';

export default function App() {
    const [left] = useState([1, 2, 3]);
    const [right] = useState([10, 20]);
    return (
        <VStack id="root">
            <StatCard id="left-card" values={left} />
            <StatCard id="right-card" values={right} />
        </VStack>
    );
}
"##;
    let files = [("/app/main.tsx", main), ("/app/StatCard.tsx", card), ("/app/stats.ts", stats)];
    let (pb, module) = parity_module(&files);
    assert!(
        module.contains("Aether.write(\"__ae_derived_StatCard_0__total_1\", sumLoop(Aether.read(\"left\")))")
            && module.contains("Aether.write(\"__ae_derived_StatCard_1__total_2\", sumLoop(Aether.read(\"right\")))"),
        "each inlined component instance should derive its own state key with its own prop bindings:\n{module}"
    );
    let screen = UIScreen::parse(&pb).unwrap();
    let initial = screen.initial_state();
    assert!(
        initial.contains_key("__ae_derived_StatCard_0__total_1")
            && initial.contains_key("__ae_derived_StatCard_1__total_2"),
        "expected both instance derived keys in initial_state"
    );
}

#[test]
fn test_phase5_import_type_and_project_path_aliases_and_tsconfig_paths() {
    let tsconfig = r##"
{
    // JSONC comment in tsconfig.json
    "compilerOptions": {
        "baseUrl": ".",
        /* multi-line comment */
        "paths": {
            "@ui/*": ["src/ui/*"],
            "@helpers/*": ["src/missing/*", "src/helpers/*"],
            "app-config": ["src/config/settings.ts"],
        },
    },
}
"##;
    let user_lib = r##"
export interface User {
    name: string;
    role: string;
}
export type { ExternalSchema } from 'zod';
export { type ExternalValidator } from 'yup';

export function formatUser(name: string, role: string): string {
    return `${name} (${role})`;
}
"##;
    let badge_ui = r##"
export function RoleBadge({ label }: { label: string }) {
    return <Text id="badge">{label}</Text>;
}
"##;
    let math_helper = r##"
export const BONUS = 42;
export function doubleBonus(x: number): number {
    return x + BONUS;
}
"##;
    let barrel = r##"
export { BONUS, doubleBonus } from '@helpers/math';
"##;
    let settings = r##"
export const APP_TITLE = "Aether Console";
"##;
    let theme_file = r##"
export const ACCENT = "indigo";
"##;
    let main = r##"
import type { ZodType } from 'zod';
import type DefaultExternal from 'some-unbundled-npm-pkg';
import type * as ExternalNS from 'another-unbundled-npm-pkg';
import { type InlineTypeA, type InlineTypeB } from 'yet-another-npm-pkg';
import { type User, formatUser } from '@/lib/user';
import { RoleBadge } from '@ui/Badge';
import { doubleBonus } from '~/barrel';
import { APP_TITLE } from 'app-config';
import { ACCENT } from '/src/theme';

export default function App() {
    const [score] = useState(10);
    return (
        <VStack id="root">
            <Text id="title">{APP_TITLE}</Text>
            <Text id="user">{formatUser("Ada", ACCENT)}</Text>
            <RoleBadge label={String(doubleBonus(score))} />
        </VStack>
    );
}
"##;
    let files = [
        ("/app/main.tsx", main),
        ("/app/tsconfig.json", tsconfig),
        ("/app/src/lib/user.ts", user_lib),
        ("/app/src/ui/Badge.tsx", badge_ui),
        ("/app/src/helpers/math.ts", math_helper),
        ("/app/src/barrel.ts", barrel),
        ("/app/src/config/settings.ts", settings),
        ("/app/src/theme.ts", theme_file),
    ];
    let (pb, diagnostics) = compile_app(&files, CompilerProfile::Strict);
    assert!(
        diagnostics.is_empty(),
        "expected zero diagnostics for type-only imports and resolved project/tsconfig aliases: {diagnostics:?}"
    );
    let pb = pb.expect("Strict compilation should succeed");
    let screen = UIScreen::parse(&pb).unwrap();
    assert_eq!(child_id(&screen, 0), "title");
    assert_eq!(child_id(&screen, 1), "user");
    assert_eq!(child_id(&screen, 2), "badge");
}

#[test]
fn test_phase5_tsconfig_paths_confinement_and_bare_npm_error() {
    let tsconfig = r##"
{
    "compilerOptions": {
        "baseUrl": ".",
        "paths": {
            "@escape/*": ["../outside/*"]
        }
    }
}
"##;
    let main = r##"
import Leak from '@escape/Leak';
import OtherLeak from '@/../outside/Leak';
import _ from 'lodash';

export default function App() {
    return <VStack id="root"><Text id="t">test</Text></VStack>;
}
"##;
    let files = [
        ("/app/main.tsx", main),
        ("/app/tsconfig.json", tsconfig),
        ("/outside/Leak.tsx", "export default function Leak() { return <Text>leak</Text>; }"),
    ];
    let (_pb, diagnostics) = compile_app(&files, CompilerProfile::Permissive);
    let outside_errors: Vec<&AetherDiagnostic> =
        diagnostics.iter().filter(|d| d.code == "AE1061").collect();
    assert_eq!(
        outside_errors.len(),
        2,
        "both escaping tsconfig path and escaping @/ alias must emit AE1061: {diagnostics:?}"
    );
    let npm_errors: Vec<&AetherDiagnostic> =
        diagnostics.iter().filter(|d| d.code == "AE1004").collect();
    assert_eq!(
        npm_errors.len(),
        1,
        "bare unbundled npm import 'lodash' must emit AE1004: {diagnostics:?}"
    );
    assert!(
        npm_errors[0].suggested_fix.as_deref().unwrap_or("").contains("tsconfig.json `paths`"),
        "expected actionable suggested_fix on AE1004: {:?}",
        npm_errors[0]
    );
}

#[test]
fn test_star_reexports_follow_es_shadowing_and_ambiguity() {
    // `export *` contributes only what the module does not export itself --
    // across every table at once, so a local constant `fmt` hides the star
    // source's `fmt` function, and a local style block `styles` hides the
    // star source's block of that name. A name two star sources export as
    // the same binding (a diamond through `shared`) still resolves.
    let star_src = r#"
export function fmt(x: number) { return x * 100; }
export const OTHER = "o";
export const styles = StyleSheet.create({ box: { padding: 20 } });
"#;
    let shared = r#"
export const SHARED = 7;
"#;
    let left = r#"
export * from './shared';
export const LEFT = 1;
"#;
    let right = r#"
export * from './shared';
export const RIGHT = 2;
"#;
    let local = r#"
export const fmt = 5;
export const styles = StyleSheet.create({ box: { padding: 4 } });
export * from './star_src';
export * from './left';
export * from './right';
"#;
    let main = r#"
import { fmt, OTHER, styles, SHARED } from './local';

export default function App() {
    return (
        <VStack id="root" style={styles.box}>
            <Text id="fmt">{fmt + 1}</Text>
            <Text id="other">{OTHER + "!"}</Text>
            <Text id="shared">{SHARED + 1}</Text>
        </VStack>
    );
}
"#;
    let files = [
        ("/app/main.tsx", main),
        ("/app/local.ts", local),
        ("/app/star_src.ts", star_src),
        ("/app/shared.ts", shared),
        ("/app/left.ts", left),
        ("/app/right.ts", right),
    ];
    let (pb, module) = parity_module(&files);
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    assert_eq!(
        screen.root().layout_style().padding().top().dp(),
        4.0,
        "the local `styles` block must win over the star source's"
    );
    let fmt_node = screen.root().children().get(0).unwrap();
    assert_eq!(binding_atoms(&fmt_node, "value"), vec!["str:6"]);
    let other_node = screen.root().children().get(1).unwrap();
    assert_eq!(binding_atoms(&other_node, "value"), vec!["str:o!"]);
    let shared_node = screen.root().children().get(2).unwrap();
    assert_eq!(binding_atoms(&shared_node, "value"), vec!["str:8"]);
    assert!(
        !module.contains("function fmt"),
        "the shadowed star `fmt` is never hoisted:\n{module}"
    );
}

#[test]
fn test_star_reexports_of_two_different_bindings_are_ambiguous() {
    // ES: a name that two `export *` sources export as different bindings
    // is ambiguous and not exported at all -- never silently the first.
    let c = r#"export const DUP = "c";"#;
    let d = r#"export const DUP = "d";"#;
    let barrel = r#"
export * from './c';
export * from './d';
"#;
    let main = r#"
import { DUP } from './barrel';
export default function App() {
    return <VStack id="root"><Text id="dup">{DUP + "!"}</Text></VStack>;
}
"#;
    let files =
        [("/app/main.tsx", main), ("/app/barrel.ts", barrel), ("/app/c.ts", c), ("/app/d.ts", d)];
    let (pb, diagnostics) = compile_app(&files, CompilerProfile::Permissive);
    if let Ok(pb) = pb {
        let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
        let node = screen.root().children().get(0).unwrap();
        let has_value = node
            .state_bindings()
            .iter()
            .any(|b| aether_style_kv::effective_binding_key(b) == "value");
        let atoms = if has_value { binding_atoms(&node, "value") } else { Vec::new() };
        assert!(
            !atoms.iter().any(|a| a == "str:c" || a == "str:d"),
            "an ambiguous star name must not resolve to either source: {atoms:?} {diagnostics:?}"
        );
    }
}

#[test]
fn test_star_reexport_cycles_terminate_with_sane_bindings() {
    // Barrels that `export *` (and `export * as`) each other: the compile
    // terminates, and the module loaded first sees both modules' names.
    let a = r#"
export const A_VAL = "a";
export * from './b';
"#;
    let b = r#"
export const B_VAL = "b";
export * from './a';
"#;
    let c = r#"
export const C_VAL = "c";
export * as dNs from './d';
"#;
    let d = r#"
export const D_VAL = "d";
export * as cNs from './c';
"#;
    let main = r#"
import { A_VAL, B_VAL } from './a';
import * as cNs from './c';
export default function App() {
    return (
        <VStack id="root">
            <Text id="a">{A_VAL + "!"}</Text>
            <Text id="b">{B_VAL + "!"}</Text>
            <Text id="c">{cNs.C_VAL + "!"}</Text>
            <Text id="d">{cNs.dNs.D_VAL + "!"}</Text>
        </VStack>
    );
}
"#;
    let files = [
        ("/app/main.tsx", main),
        ("/app/a.ts", a),
        ("/app/b.ts", b),
        ("/app/c.ts", c),
        ("/app/d.ts", d),
    ];
    let (pb, _) = parity_module(&files);
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    for (index, expected) in ["str:a!", "str:b!", "str:c!", "str:d!"].into_iter().enumerate() {
        let node = screen.root().children().get(index).unwrap();
        assert_eq!(binding_atoms(&node, "value"), vec![expected], "child {index}");
    }
}

#[test]
fn test_a_module_importing_back_from_the_route_binds_its_exports() {
    // The route's export tables are finalized like every other module's:
    // a module that imports a component back from the route (a cycle)
    // binds it, and the route's own `export ... from` is loaded.
    let wrapper = r#"
import { Card, LABEL } from './main';
export default function Wrapper() {
    return <Box id="wrapper"><Card /><Text id="label">{LABEL + "!"}</Text></Box>;
}
"#;
    let consts = r#"export const LABEL = "l";"#;
    // As in any cycle, a module sees what the route exports above the
    // import that loads it: the re-export comes first.
    let main = r#"
export { LABEL } from './consts';
import Wrapper from './Wrapper';
export function Card() {
    return <Text id="card">card</Text>;
}
export default function App() {
    return <VStack id="root"><Wrapper /></VStack>;
}
"#;
    let files =
        [("/app/main.tsx", main), ("/app/Wrapper.tsx", wrapper), ("/app/consts.ts", consts)];
    let (pb, _) = parity_module(&files);
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let wrapper_node = screen.root().children().get(0).unwrap();
    assert_eq!(wrapper_node.id().to_str().unwrap(), "wrapper");
    assert_eq!(wrapper_node.children().get(0).unwrap().id().to_str().unwrap(), "card");
    let label = wrapper_node.children().get(1).unwrap();
    assert_eq!(binding_atoms(&label, "value"), vec!["str:l!"]);
}

#[test]
fn test_tsconfig_paths_use_the_best_pattern_only() {
    // TypeScript applies only the best `paths` pattern: the longest-prefix
    // wildcard (`@ui/*`) beats the catch-all (`*`), even when the catch-all
    // is declared first and its target exists too.
    let tsconfig = r##"
{
    "compilerOptions": {
        "baseUrl": ".",
        "paths": {
            "*": ["src/*"],
            "@ui/*": ["src/components/*"]
        }
    }
}
"##;
    let main = r##"
import Button from '@ui/Button';
export default function App() {
    return <VStack id="root"><Button /></VStack>;
}
"##;
    let files = [
        ("/app/main.tsx", main),
        ("/app/tsconfig.json", tsconfig),
        (
            "/app/src/@ui/Button.tsx",
            "export default function B() { return <Text id=\"wrong\">w</Text>; }",
        ),
        (
            "/app/src/components/Button.tsx",
            "export default function B() { return <Text id=\"right\">r</Text>; }",
        ),
    ];
    let (pb, diagnostics) = compile_app(&files, CompilerProfile::Strict);
    let pb = pb.unwrap_or_else(|_| panic!("{diagnostics:?}"));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    assert_eq!(child_id(&screen, 0), "right");
}

#[test]
fn test_bare_npm_imports_under_a_catch_all_paths_mapping_are_forbidden_not_missing() {
    // `"*": ["src/*"]` maps every bare name; one with no file behind it is
    // still a bare npm package (AE1004), not a missing project module
    // (AE1062). Aliases mapped to nothing stay project modules (AE1062).
    let tsconfig = r##"
{
    "compilerOptions": {
        "paths": { "*": ["src/*"], "@/*": ["src/*"] }
    }
}
"##;
    let main = r##"
import _ from 'lodash';
import axios from 'axios';
import Gone from '@/Gone';
import Here from 'Here';
export default function App() {
    return <VStack id="root"><Here /></VStack>;
}
"##;
    let files = [
        ("/app/main.tsx", main),
        ("/app/tsconfig.json", tsconfig),
        ("/app/src/Here.tsx", "export default function H() { return <Text id=\"here\">h</Text>; }"),
    ];
    let (_, diagnostics) = compile_app(&files, CompilerProfile::Permissive);
    let codes = |code: &str| diagnostics.iter().filter(|d| d.code == code).count();
    assert_eq!(codes("AE1004"), 2, "lodash and axios are bare npm imports: {diagnostics:?}");
    assert_eq!(codes("AE1062"), 1, "only '@/Gone' is a missing project module: {diagnostics:?}");
}

#[test]
fn test_builtin_package_matching_is_exact() {
    // `expo`, `expo-*`, `expo/...`, `@expo/*` are built in; packages that
    // merely begin with "expo" are not. Of the `react-native-*` libraries
    // only those the lowering maps are. Local `native_views` resolve on disk
    // like any other project path, and registered `@aether/*` packages are
    // checked by exact package name.
    let main = r##"
import backoff from 'exponential-backoff';
import Animated from 'react-native-reanimated';
import BogusAether from '@aether/nonexistent';
import * as Haptics from 'expo-haptics';
import Constants from 'expo/config';
import { Ionicons } from '@expo/vector-icons';
import { SafeAreaView } from 'react-native-safe-area-context';
import { NativeMapView } from '@aether/maps';
import { MapView } from '@/native_views/MapView';
export default function App() {
    return <VStack id="root"><Text id="t">x</Text></VStack>;
}
"##;
    let files =
        [("/app/main.tsx", main), ("/app/src/native_views/MapView/web.html", "<div>map</div>")];
    let (_, diagnostics) = compile_app(&files, CompilerProfile::Permissive);
    let forbidden: Vec<&str> =
        diagnostics.iter().filter(|d| d.code == "AE1004").map(|d| d.message.as_str()).collect();
    assert_eq!(forbidden.len(), 3, "{diagnostics:?}");
    assert!(forbidden.iter().any(|m| m.contains("'exponential-backoff'")), "{forbidden:?}");
    assert!(forbidden.iter().any(|m| m.contains("'react-native-reanimated'")), "{forbidden:?}");
    assert!(forbidden.iter().any(|m| m.contains("'@aether/nonexistent'")), "{forbidden:?}");
    assert!(
        diagnostics.iter().all(|d| d.code != "AE1062"),
        "existing local native_views/MapView and @aether/maps should resolve cleanly: {diagnostics:?}"
    );
}

// Asset re-exports, and the one loader imports and re-exports share.

#[test]
fn test_images_reexported_through_barrels_bind_as_images_of_the_importer() {
    // `Logo` is re-exported from an asset directly, `Icon` through a
    // module that imports the image itself and through `export *`. Each
    // binds the image's source-root path, wherever the barrels live.
    let files = [
        (
            "/app/main.tsx",
            r#"
                import { Logo, Icon } from './assets';
                export default function App() {
                    return <VStack id="root"><Image id="logo" src={Logo} /><Image id="icon" src={Icon} /></VStack>;
                }
            "#,
        ),
        (
            "/app/assets/index.ts",
            "export { default as Logo } from './logo.png';\nexport * from './icons';\n",
        ),
        ("/app/assets/icons.ts", "import icon from './icon.svg';\nexport { icon as Icon };\n"),
    ];
    let (pb, diagnostics) = compile_app(&files, CompilerProfile::Parity);
    let pb = pb.unwrap_or_else(|_| panic!("{diagnostics:?}"));
    let dump = format!("{:?}", UIScreen::parse(&pb).expect("Protobuf parse failed"));
    assert!(dump.contains("\"/assets/logo.png\""), "{dump}");
    assert!(dump.contains("\"/assets/icon.svg\""), "{dump}");
    assert!(diagnostics.iter().all(|d| d.code != "AE1087"), "{diagnostics:?}");
}

#[test]
fn test_json_reexports_seed_state_like_direct_imports() {
    // A re-exported JSON default seeds the state key of the importer's
    // local name, as `import cfg from './settings.json'` would. A JSON file
    // the barrel imported itself already seeded its own key, which the
    // importer reads.
    let files = [
        (
            "/app/main.tsx",
            r#"
                import { settings as cfg, theme as t } from './data';
                export default function App() {
                    return <VStack id="root"><Text id="a">{cfg.title}</Text><Text id="b">{t.mode}</Text></VStack>;
                }
            "#,
        ),
        (
            "/app/data/index.ts",
            "export { default as settings } from './settings.json';\nimport theme from './theme.json';\nexport { theme };\n",
        ),
        ("/app/data/settings.json", r#"{"title": "Hello"}"#),
        ("/app/data/theme.json", r#"{"mode": "dark"}"#),
    ];
    let (pb, diagnostics) = compile_app(&files, CompilerProfile::Parity);
    let pb = pb.unwrap_or_else(|_| panic!("{diagnostics:?}"));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    assert!(screen.initial_state().get("cfg").is_some(), "{screen:?}");
    assert!(screen.initial_state().get("theme").is_some(), "{screen:?}");
    let root = screen.root();
    for (i, key) in [(0, "id:cfg"), (1, "id:theme")] {
        let atoms = binding_atoms(&root.children().get(i).unwrap(), "value");
        assert!(atoms.iter().any(|a| a.starts_with(key)), "{key} not read: {atoms:?}");
    }
}

#[test]
fn test_an_invalid_reexported_json_is_reported_at_the_import() {
    let files = [
        (
            "/app/main.tsx",
            r#"
                import { settings } from './data';
                export default function App() { return <Text id="root">{settings.title}</Text>; }
            "#,
        ),
        ("/app/data.ts", "export { default as settings } from './settings.json';\n"),
        ("/app/settings.json", r#"{"title": "Hello",}"#),
    ];
    let (_, diagnostics) = compile_app(&files, CompilerProfile::Permissive);
    let invalid: Vec<_> = diagnostics.iter().filter(|d| d.code == "AE1063").collect();
    assert_eq!(invalid.len(), 1, "{diagnostics:?}");
    assert!(invalid[0].file_path.ends_with("main.tsx"), "{:?}", invalid[0]);
}

#[test]
fn test_reexports_an_asset_cannot_satisfy_are_reported() {
    let files = [
        (
            "/app/main.tsx",
            r#"
                import { Logo } from './barrel';
                export default function App() { return <Image id="root" src={Logo} />; }
            "#,
        ),
        (
            "/app/barrel.ts",
            "export { default as Logo, size } from './logo.png';\nexport * from './logo.png';\nexport * as data from './data.json';\nexport { default as Theme } from './theme.css';\n",
        ),
        ("/app/data.json", r#"{"a": 1}"#),
        ("/app/theme.css", ".x { color: red; }"),
    ];
    let (pb, diagnostics) = compile_app(&files, CompilerProfile::Permissive);
    let unsupported: Vec<&str> =
        diagnostics.iter().filter(|d| d.code == "AE1087").map(|d| d.message.as_str()).collect();
    assert_eq!(unsupported.len(), 4, "{diagnostics:?}");
    assert!(unsupported.iter().any(|m| m.contains("no export named 'size'")), "{unsupported:?}");
    // The supported default still binds.
    let dump = format!("{:?}", UIScreen::parse(&pb.expect("compiles")).expect("parses"));
    assert!(dump.contains("\"/logo.png\""), "{dump}");
}

#[test]
fn test_imports_and_reexports_report_the_same_findings() {
    // One loader: a missing module, a path outside the root and a bare
    // package are reported identically whether imported or re-exported.
    let codes_for = |line: &str| {
        let main =
            format!("{line}\nexport default function App() {{ return <Box id=\"root\" />; }}\n");
        let files = [("/app/main.tsx", main.as_str())];
        let (_, diagnostics) = compile_app(&files, CompilerProfile::Permissive);
        let mut codes: Vec<String> = diagnostics
            .iter()
            .map(|d| d.code.clone())
            .filter(|c| matches!(c.as_str(), "AE1004" | "AE1061" | "AE1062"))
            .collect();
        codes.sort();
        codes
    };
    for spec in ["./missing", "../../outside/thing", "lodash"] {
        let imported = codes_for(&format!("import X from '{spec}';"));
        let reexported = codes_for(&format!("export {{ default as X }} from '{spec}';"));
        assert_eq!(imported.len(), 1, "{spec}: {imported:?}");
        assert_eq!(imported, reexported, "{spec}");
    }
}

#[test]
fn test_image_imports_bind_their_source_root_path_from_any_module() {
    // A component below the top of `src` imports its image relatively, and
    // the route imports one through the `@/` alias. Both bind the image's
    // path from the source root -- where the build copies it, and what
    // every client resolves the same way -- not the specifier as written.
    let files = [
        (
            "/app/main.tsx",
            r#"
                import Card from './components/Card';
                import logo from '@/assets/logo.png';
                export default function App() {
                    return <VStack id="root"><Image id="logo" src={logo} /><Card /></VStack>;
                }
            "#,
        ),
        (
            "/app/components/Card.tsx",
            r#"
                import art from './card.png';
                export default function Card() { return <Image id="card" src={art} />; }
            "#,
        ),
    ];
    let (pb, diagnostics) = compile_app(&files, CompilerProfile::Parity);
    let pb = pb.unwrap_or_else(|_| panic!("{diagnostics:?}"));
    let dump = format!("{:?}", UIScreen::parse(&pb).expect("Protobuf parse failed"));
    assert!(dump.contains("\"/assets/logo.png\""), "{dump}");
    assert!(dump.contains("\"/components/card.png\""), "{dump}");
    assert!(!dump.contains("@/assets") && !dump.contains("./card.png"), "{dump}");
}

#[test]
fn test_an_image_import_outside_the_source_root_is_reported() {
    let files = [(
        "/app/main.tsx",
        r#"
            import secret from '../../outside/secret.png';
            export default function App() { return <Image id="root" src={secret} />; }
        "#,
    )];
    let (_, diagnostics) = compile_app(&files, CompilerProfile::Permissive);
    let outside: Vec<_> = diagnostics.iter().filter(|d| d.code == "AE1061").collect();
    assert_eq!(outside.len(), 1, "{diagnostics:?}");
}

#[test]
fn test_explicit_mjs_import_works_in_script_module() {
    let files = [
        (
            "/app/main.tsx",
            r#"
                import { formatScore } from './lib/math.mjs';
                export default function App() {
                    const [label, setLabel] = useState('idle');
                    const onRun = () => {
                        setLabel(formatScore(21));
                    };
                    return (
                        <VStack id="root">
                            <Text id="out">{label}</Text>
                            <Button id="go" onClick={onRun}>Go</Button>
                        </VStack>
                    );
                }
            "#,
        ),
        (
            "/app/lib/math.mjs",
            r#"
                const factor = 2;
                export function formatScore(n) {
                    return 'score:' + String(n * factor);
                }
            "#,
        ),
    ];
    let (pb, diagnostics) = compile_app(&files, CompilerProfile::Parity);
    let pb = pb.unwrap_or_else(|_| panic!("{diagnostics:?}"));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let script = screen.script_module().to_str().unwrap_or("");
    let dump = format!("{:?}", screen);
    assert!(
        script.contains("formatScore") || dump.contains("score:"),
        "expected math.mjs helper in script_module or lowered output:\nscript={script}\ndump={dump}"
    );
}

/// An app whose lockfile lists a package with a `module`
/// (native_views/README.md §8.5), for [`compile_with_package`].
struct PackageApp {
    dir: PathBuf,
    package: String,
}

impl PackageApp {
    fn new(component: &str, module: &str) -> Self {
        let package = format!("@acme/{}", component.to_lowercase());
        aether_web_ssr::native_views::register_native_view_schema(
            component,
            &serde_json::json!({"name": package}),
        );
        let dir =
            std::env::temp_dir().join(format!("aether_pkg_{component}_{}", std::process::id()));
        std::fs::create_dir_all(dir.join("pkg")).expect("a folder");
        std::fs::write(dir.join("pkg/kit.tsx"), module).expect("the module");
        let lock = serde_json::json!({
            "packages": {(package.as_str()): {"component": component, "module": "pkg/kit.tsx"}}
        });
        std::fs::write(dir.join("aether.lock.json"), lock.to_string()).expect("the lockfile");
        Self { dir, package }
    }

    /// Compiles `main` (with `PKG` replaced by the package name) and the other
    /// files of the app's `src/`.
    fn compile(
        &self,
        main: &str,
        others: &[(&str, &str)],
    ) -> (Option<UIScreen>, Vec<AetherDiagnostic>) {
        let src = self.dir.join("src");
        let main_path = src.join("main.tsx");
        let mut files: HashMap<PathBuf, String> =
            others.iter().map(|(p, s)| (src.join(p), s.replace("PKG", &self.package))).collect();
        files.insert(main_path.clone(), main.replace("PKG", &self.package));
        let mut sink = aether_web_ssr::DiagnosticSink::new();
        let result = compile_tsx_file_with_sink_and_profile(
            &main_path.to_string_lossy(),
            Some(&src.to_string_lossy()),
            None,
            &crate::resolver::MemoryFileResolver::new(files),
            CompilerProfile::Parity,
            &mut sink,
        );
        let screen = result.ok().map(|pb| UIScreen::parse(&pb).expect("Protobuf parse failed"));
        (screen, sink.diagnostics().to_vec())
    }
}

impl Drop for PackageApp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const PACKAGE_HOOK: &str = r#"
export function useRound(start: number) {
    const [score, setScore] = useState(start);
    return { score, add: (by: number) => setScore(score + by) };
}
export const MAX_SCORE = 9;
export function Badge({ text }: { text: string }) {
    return <Text id="badge">{text}</Text>;
}
"#;

#[test]
fn a_packages_module_compiles_as_a_local_file_does() {
    let app = PackageApp::new("HookKit", PACKAGE_HOOK);
    let screen = |view: &str, from: &str| {
        format!(
            r#"{view}
            import {{ useRound, MAX_SCORE, Badge }} from '{from}';
            export default function App() {{
                const round = useRound(2);
                return (
                    <VStack>
                        <HookKit id="view" />
                        <Text id="score">{{round.score}} of {{MAX_SCORE}}</Text>
                        <Button id="add" onClick={{() => round.add(1)}}>Add</Button>
                        <Badge text="hi" />
                    </VStack>
                );
            }}
            "#
        )
    };
    let (packaged, diagnostics) =
        app.compile(&screen("import { HookKit } from 'PKG';", "PKG"), &[]);
    let packaged = packaged.unwrap_or_else(|| panic!("{diagnostics:?}"));
    let (local, diagnostics) = app
        .compile(&screen("import { HookKit } from 'PKG';", "./kit"), &[("kit.tsx", PACKAGE_HOOK)]);
    let local = local.unwrap_or_else(|| panic!("{diagnostics:?}"));
    assert_eq!(format!("{packaged:?}"), format!("{local:?}"));
    assert_eq!(packaged.script_module().to_str().unwrap(), "", "the hook is pure state");
    let view = packaged.root().children().get(0).unwrap();
    assert_eq!(view.custom_type().to_str().unwrap(), "HookKit");
}

#[test]
fn a_packages_module_can_be_re_exported_and_imported_as_a_namespace() {
    let app = PackageApp::new("BarrelKit", PACKAGE_HOOK);
    let main = r#"
        import { BarrelKit, useRound } from './barrel';
        import * as kit from 'PKG';
        export default function App() {
            const round = useRound(kit.MAX_SCORE);
            return <VStack><BarrelKit id="view" /><Text id="score">{round.score}</Text></VStack>;
        }
    "#;
    for barrel in ["export * from 'PKG';", "export { BarrelKit, useRound } from 'PKG';"] {
        let (screen, diagnostics) = app.compile(main, &[("barrel.ts", barrel)]);
        let screen = screen.unwrap_or_else(|| panic!("{barrel}: {diagnostics:?}"));
        let view = screen.root().children().get(0).unwrap();
        assert_eq!(view.custom_type().to_str().unwrap(), "BarrelKit", "{barrel}");
    }
}

#[test]
fn a_name_a_package_does_not_export_is_reported_with_what_it_does() {
    let app = PackageApp::new("TypoKit", PACKAGE_HOOK);
    let (screen, diagnostics) = app.compile(
        r#"
        import { TypoKit, useRuond, TypoKitProps } from 'PKG';
        export default function App() {
            const props: TypoKitProps = {};
            const round = useRuond(2);
            return <VStack><TypoKit /><Text>{round.score}</Text></VStack>;
        }
        "#,
        &[],
    );
    assert!(screen.is_none());
    let found: Vec<&AetherDiagnostic> = diagnostics.iter().filter(|d| d.code == "AE1047").collect();
    assert_eq!(found.len(), 1, "{diagnostics:?}");
    assert_eq!(
        found[0].message,
        "'@acme/typokit' has no export named `useRuond`; it exports `Badge`, `MAX_SCORE`, `TypoKit` and `useRound`."
    );
    assert_eq!((found[0].span.line, found[0].span.column), (2, 27));

    let (_, diagnostics) = app.compile(
        "import { Bagde } from 'PKG';\nexport default function App() { return <Bagde />; }",
        &[],
    );
    let found: Vec<&AetherDiagnostic> = diagnostics.iter().filter(|d| d.code == "AE1047").collect();
    assert_eq!(found.len(), 1, "{diagnostics:?}");
    assert!(found[0].message.contains("it exports `Badge`, `MAX_SCORE`"), "{}", found[0].message);
}

#[test]
fn a_package_module_that_cannot_be_read_is_reported() {
    let app = PackageApp::new("LostKit", PACKAGE_HOOK);
    std::fs::remove_file(app.dir.join("pkg/kit.tsx")).expect("removed");
    let (_, diagnostics) = app.compile(
        "import { LostKit, useRound } from 'PKG';\nexport default function App() { const r = useRound(1); return <LostKit />; }",
        &[],
    );
    assert!(
        diagnostics.iter().any(|d| d.code == "AE1062" && d.message.contains("kit.tsx")),
        "{diagnostics:?}"
    );
    // Importing just the component does not read the module.
    let (screen, diagnostics) = app.compile(
        "import { LostKit } from 'PKG';\nexport default function App() { return <LostKit />; }",
        &[],
    );
    assert!(screen.is_some(), "{diagnostics:?}");
}

#[test]
fn a_local_package_folder_exports_its_module() {
    let main = r#"
        import { FolderKit, useRound } from './native_views/FolderKit';
        export default function App() {
            const round = useRound(2);
            return <VStack><FolderKit id="view" /><Text>{round.score}</Text></VStack>;
        }
    "#;
    let manifest = r#"{"component": "FolderKit", "module": "kit.tsx"}"#;
    let (pb, diagnostics) = compile_app(
        &[
            ("/app/main.tsx", main),
            ("/app/native_views/FolderKit/aether_native_view.json", manifest),
            ("/app/native_views/FolderKit/kit.tsx", PACKAGE_HOOK),
        ],
        CompilerProfile::Parity,
    );
    let pb = pb.unwrap_or_else(|_| panic!("{diagnostics:?}"));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let view = screen.root().children().get(0).unwrap();
    assert_eq!(view.custom_type().to_str().unwrap(), "FolderKit");
}
