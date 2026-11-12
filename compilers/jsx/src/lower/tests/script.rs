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

//! The script tier: the module of helpers and constants, the prelude, closure state setters, the
//! store rewrite, `AE2101`/`AE2102`/`AE2106`.
//!
//! Split out of `lower/tests.rs` (Stage 2.2); a child of that module, so
//! `use super::*` sees the compiler's private items and the shared helpers.
#![cfg(test)]

use super::*;
use aether_web_ssr::js::quote as js_quote;

/// A module-level constant is treated the same whether or not the developer
/// happened to write `export`: the two spellings used to diverge (`export
/// const` was published, a plain `const` was not). Now both follow the one
/// rule for every name of the module: it is published on `Aether.helpers`
/// when something outside the module can name it, and stays a local of the
/// module otherwise -- here `onTap`, the handler the button calls, is
/// published, and `TAX_RATE`, which only `onTap` reads, is not.
#[test]
fn module_constants_are_published_with_or_without_export() {
    let mut modules = Vec::new();
    for (label, decl) in
        [("plain", "const TAX_RATE = 0.08;"), ("exported", "export const TAX_RATE = 0.08;")]
    {
        let tsx = format!(
            r#"
                {decl}
                export default function Screen() {{
                    const onTap = () => {{ Aether.state.total = 100 * TAX_RATE; }};
                    return <Button onClick={{onTap}}>Go</Button>;
                }}
                "#
        );

        let pb = compile_str(&tsx).unwrap_or_else(|_| panic!("{label} form failed to compile"));
        let screen = UIScreen::parse(&pb).expect("protobuf parse failed");
        let script = screen.script_module().to_str().unwrap().to_string();
        let published = published_helpers(&script);
        assert!(script.contains("const TAX_RATE=.08"), "{label}: {script}");
        assert_eq!(published, vec!["onTap".to_string()], "{label}: {script}");
        modules.push(script);
    }
    assert_eq!(modules[0], modules[1], "the plain and exported forms compile alike");
}

/// Publishing constants must not make them look like helper *functions*.
///
/// AE2102 ("Omitted Helper Function") is an error, and lean
/// apps are perfectly capable of carrying a constant -- there is nothing to
/// omit. Before the split between helper functions and module values,
/// `export const TAX_RATE = 0.08` reported "Helper function 'TAX_RATE' was
/// omitted from the bundle", which was both false and, in Parity, fatal.
#[test]
fn lean_builds_do_not_report_constants_as_omitted_helper_functions() {
    let tsx = r#"
            export const TAX_RATE = 0.08;
            const DISCOUNT = 0.1;
            export default function Screen() {
                return <Text>Hello</Text>;
            }
        "#;

    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let _ = compile_tsx_with_sink_profile_and_scripting(
        tsx,
        Path::new("lean_constants.tsx"),
        &mut sink,
        CompilerProfile::Permissive,
        false,
    );

    for name in ["TAX_RATE", "DISCOUNT"] {
        assert!(
            !sink.diagnostics().iter().any(|d| d.code == "AE2102" && d.message.contains(name)),
            "AE2102 must not describe the constant '{name}' as an omitted \
                 helper function. Diagnostics: {:?}",
            sink.diagnostics().iter().map(|d| (&d.code, &d.message)).collect::<Vec<_>>()
        );
    }
}

#[test]
fn test_author_may_declare_state_as_their_own_binding() {
    // The regression this test pins.
    //
    // `state` is one of the most ordinary nouns in an application, and it
    // used to be the first formal parameter of every lifted expression
    // closure. A developer who declared their own `state` got a
    // *successful* read of the framework's store instead of their value:
    // no shadowing warning, no ReferenceError, no console output. Just
    // the wrong answer, rendered.
    let owned = r#"
            const state = { title: 'Author owned' };
            export default function Owned() {
                return (
                    <Box id="root">
                        <Text text={state.title} />
                    </Box>
                );
            }
        "#;
    let pb = compile_str(owned).expect("Compilation failed");
    let blob = String::from_utf8_lossy(&pb);
    assert!(
        !blob.contains("state.title"),
        "The author declared `state`, so `state.title` must resolve to \
             their binding rather than being emitted as a framework state key."
    );
    assert!(
        blob.contains("Author owned"),
        "The author's value should have been substituted into the binding."
    );

    // The control. With no author binding in sight, `state.` still means
    // what it has always meant, so freeing the name costs nothing.
    let framework = r#"
            export default function Framework() {
                return (
                    <Box id="root">
                        <Text text={state.title} />
                    </Box>
                );
            }
        "#;
    let pb2 = compile_str(framework).expect("Compilation failed");
    assert!(
        String::from_utf8_lossy(&pb2).contains("state.title"),
        "With nothing shadowing it, `state.` must still address framework \
             screen state."
    );
}

#[test]
fn test_helper_functions_and_script_module_extraction() {
    let tsx = r#"
            export async function handleScanQrCode() {
                const url = await Aether.camera.scanQrCode();
                Aether.navigate(url);
            }

            export function handleLaunchUrl() {
                Aether.navigate('/target');
            }

            function recordRecentApp(url: string) {
                Aether.storage.recentApps = [url];
            }

            export default function HomeScreen() {
                return (
                    <Box onClick={handleScanQrCode}>
                        <Text>Scan QR Code</Text>
                    </Box>
                );
            }
        "#;

    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");

    let script_module = &readable_js(screen.script_module().to_str().unwrap());
    assert!(
        script_module.contains("handleScanQrCode"),
        "Missing handleScanQrCode in script_module"
    );
    assert!(script_module.contains("handleLaunchUrl"), "Missing handleLaunchUrl in script_module");
    assert!(script_module.contains("recordRecentApp"), "Missing recordRecentApp in script_module");
    assert!(
        published_helpers(script_module).iter().any(|n| n == "handleScanQrCode"),
        "Missing helpers registration in script_module"
    );
    // The route's top-level functions are published whether or not the
    // screen names them (`export_function_names`).
    let published = published_helpers(script_module);
    assert!(published.iter().any(|n| n == "handleLaunchUrl"), "{script_module}");

    let root = screen.root();
    assert_eq!(root.actions().len(), 1);
    let action = root.actions().get(0).unwrap();
    assert_eq!(action.trigger().to_str().unwrap(), TRIGGER_CLICK);
    // The handler's `await` lowers to a camera command whose `on_success`
    // navigates; a trusted web route may still run the helper instead.
    assert_eq!(action.commands().get(0).unwrap().r#type(), CommandType::Camera, "{action:?}");
    assert!(action.trusted_web_script().to_str().unwrap().contains("handleScanQrCode"));
}

#[test]
fn test_use_storage_and_session_lowering_and_prelude() {
    let tsx = r#"
            import { useStorage, useSession } from 'aether';

            export default function StorageApp() {
                const [recentApps, setRecentApps] = useStorage<string[]>('recentApps', []);
                const [sessionUser, setSessionUser] = useSession<string>('sessionUser', 'guest');

                const recordApp = (url: string) => {
                    while (false) {}
                    const current = Array.isArray(recentApps) ? recentApps : [];
                    setRecentApps([...current, url]);
                };

                return (
                    <Box onClick={() => recordApp('https://example.com')}>
                        <Text>{sessionUser}</Text>
                    </Box>
                );
            }
        "#;

    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");

    let script_module = &readable_js(screen.script_module().to_str().unwrap());
    // Neither spelling may appear.
    //
    // `const storage` was the original bug: it block-scoped a common noun
    // into the scope the user's helpers are spliced into, so their own
    // `const storage` became a SyntaxError with nothing to explain why.
    // `g.storage` was the interim fix -- it removed the collision but kept
    // the name reserved in effect, since an undeclared `storage` still
    // silently resolved to the framework's object. Both are gone;
    // `Aether.storage` is the only spelling, and it is the only one the
    // mobile evaluator can resolve.
    for retired in ["g.storage = g.Aether?.storage", "g.session = g.Aether?.session"] {
        assert!(
            !script_module.contains(retired),
            "Prelude still installs `{}`. The legacy bare globals were \
                 removed; AE1050 is an error precisely because nothing binds \
                 them at run time any more.",
            retired
        );
    }
    for reserved in ["  const storage =", "  const session =", "  const state ="] {
        assert!(
            !script_module.contains(reserved),
            "Prelude emits `{}`, which block-scopes a common noun into the \
                 user's helper scope and makes their own declaration of the \
                 same name a SyntaxError. Install it on `g` instead.",
            reserved.trim()
        );
    }
    // The alias reads and writes its own key through the store contract;
    // the runtime routes `storage.*` and `session.*` to their stores.
    assert!(script_module.contains("Aether.read(\"storage.recentApps\")"), "{script_module}");
    // The folded helpers call `Aether.write` directly, so the module binds
    // no setter `const` that nothing names.
    assert!(script_module.contains("Aether.write(\"storage.recentApps\""), "{script_module}");
    assert!(!script_module.contains("const setRecentApps"), "{script_module}");
    assert!(!script_module.contains("const setSessionUser"), "{script_module}");
    assert!(
        !script_module.contains("(storage?.recentApps"),
        "Must not emit undeclared (storage?.recentApps fallback"
    );
}

#[test]
fn test_a_component_rendered_twice_hoists_its_helpers_once() {
    // The body of `Stat` is walked once per tag. Its `const fmt` used to be
    // hoisted once per walk, and `const fmt` twice in the module's one block
    // is a `SyntaxError` -- no handler on the page ran. The `function`
    // declaration and the plain statement were duplicated the same way.
    let tsx = r##"
            function Stat() {
                const [n, setN] = useState(0);
                const fmt = (x) => x + "!";
                function twice(x) { return x * 2; }
                Aether.log?.("stat");
                return <Button onClick={() => setN(twice(fmt(n).length))}>Go</Button>;
            }
            export default function App() {
                return <Box id="root"><Stat /><Stat /></Box>;
            }
        "##;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    // `fmt` and `twice` read only their parameters and state: no capture of
    // the component's scope, so both are hoisted (round 3 §2).
    let (_, diagnostics) = compile_for_helpers(tsx, CompilerProfile::Parity);
    assert!(!diagnostics.iter().any(|d| d.code == "AE1073"), "{diagnostics:?}");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let script = &readable_js(screen.script_module().to_str().unwrap());
    assert_eq!(script.matches("const fmt =").count(), 1, "{script}");
    assert_eq!(script.matches("function twice(").count(), 1, "{script}");
    assert_eq!(script.matches("Aether.log?.(\"stat\")").count(), 1, "{script}");
    let published = published_helpers(script);
    let mut unique = published.clone();
    unique.dedup();
    assert_eq!(published, unique, "no name is published twice: {script}");
    assert_valid_js(script, "the script module of a twice-rendered component");
    // Both tags still render, each with its handler.
    let root = screen.root();
    assert_eq!(root.children().len(), 2);
    for i in 0..2 {
        let button = root.children().get(i).unwrap();
        assert_eq!(button.actions().len(), 1, "{button:?}");
    }
}

#[test]
fn test_component_helper_functions_and_closure_state_setters() {
    let tsx = r##"
            import Aether, { useState, Button, Box } from 'aetherux';

            export default function DemoScreen() {
                const [copiedCmd, setCopiedCmd] = useState(false);
                const [errorCount] = useState(3);
                const [currentErrorIndex, setCurrentErrorIndex] = useState(0);

                const handleCopyCmd = () => {
                    while (false) {}
                    Aether.clipboard?.writeText("test_cmd");
                    setCopiedCmd(true);
                    setTimeout(() => setCopiedCmd(false), 2000);
                };

                return (
                    <Box id="root">
                        <Button id="btn-copy" onClick={() => handleCopyCmd()}>Copy</Button>
                        <Button id="btn-next" onClick={() => setCurrentErrorIndex(Math.min(errorCount - 1, currentErrorIndex + 1))}>Next</Button>
                    </Box>
                );
            }
        "##;

    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let script = &readable_js(screen.script_module().to_str().unwrap());

    // 1. Setter calls fold into writes through the store contract; the module
    // binds no setter `const` that nothing names.
    assert!(script.contains("Aether.write(\"copiedCmd\", true)"), "{script}");
    assert!(!script.contains("const setCopiedCmd"), "{script}");
    assert!(!script.contains("const setCurrentErrorIndex"), "{script}");

    // 2. Script module includes component helper statement
    assert!(script.contains("handleCopyCmd"));

    // 3. Script module registers helper on g.Aether.helpers
    assert!(published_helpers(script).iter().any(|n| n == "handleCopyCmd"), "{script}");

    // 4. Button actions have correct scripts
    let root = screen.root();
    let btn_copy = root.children().get(0).unwrap();
    let copy_action = btn_copy.actions().get(0).unwrap();
    assert!(copy_action.script_payload().to_str().unwrap().contains("handleCopyCmd"));

    let btn_next = root.children().get(1).unwrap();
    let next_action = btn_next.actions().get(0).unwrap();
    // `setCurrentErrorIndex(Math.min(errorCount - 1, currentErrorIndex + 1))`
    // lowers whole: one SetState whose value reads both state keys, and
    // no script beside it.
    assert!(next_action.script_payload().is_empty(), "{:?}", next_action.script_payload());
    assert_eq!(next_action.commands().len(), 1);
    let set_state = next_action.commands().get(0).unwrap();
    assert_eq!(set_state.r#type(), CommandType::SetState);
    assert_eq!(set_state.set_state_params().key().to_str().unwrap(), "currentErrorIndex");
    let value = format!("{:?}", set_state.set_state_params().value_expr());
    assert!(value.contains("currentErrorIndex") && value.contains("errorCount"), "{value}");
}

#[test]
fn test_use_media_alias_resolves_inside_helper_functions() {
    // The script tier reads the same alias through a different path, and
    // it is the one that would fail quietly. The helper has to read the
    // derived `sys.media.*` key -- the value the runtime keeps current
    // from `matchMedia` -- not a boolean fixed at compile time, and not the
    // bare local `isWide`, which does not exist in the emitted module.
    //
    // The store is flat, so the key is one quoted string through
    // `Aether.read`; the runtime falls back to the `Aether.sys` object it
    // mirrors `sys.*` keys to. It used to read `sys?.media...`, and no shell
    // defines a bare `sys`.
    let tsx = r#"
            export default function Responsive() {
                const isWide = useMedia('(min-width: 768px)');
                function columns() {
                    return isWide ? 3 : 1;
                }
                return (
                    <Box id="root">
                        <Button id="go" onClick={() => columns()} />
                    </Box>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let script = &readable_js(screen.script_module().to_str().unwrap());
    let key = crate::expr::lower::media_query_state_key("(min-width: 768px)");
    assert!(key.starts_with("sys.media."), "media keys are sys.media.<hash>: {key}");
    let expected = format!("Aether.read({})", js_quote(&key));
    assert!(
        script.contains(&expected),
        "The helper must read the live media key {key} through the flat store: {script}"
    );
    assert!(
        !script.contains("(sys?."),
        "a bare `sys` is not defined where the module runs: {script}"
    );
    assert!(
        !script.contains("isWide ?"),
        "The local name must not leak into the emitted script unresolved: {}",
        script
    );
}

#[test]
fn test_use_window_dimensions_resolves_inside_helper_functions() {
    // A destructured `width` and a whole result's `dims.height` read the live
    // viewport keys through the flat store; a bare `dims` is the prelude's
    // hook, since nothing publishes the whole object under a key.
    let tsx = r#"
            export default function Responsive() {
                const { width } = useWindowDimensions();
                const dims = useWindowDimensions();
                function area(d) {
                    return d.width * d.height;
                }
                function describe() {
                    return width + 'x' + dims.height + ' ' + area(dims);
                }
                return (
                    <Box id="root">
                        <Button id="go" onClick={() => describe()} />
                    </Box>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let script = &readable_js(screen.script_module().to_str().unwrap());
    assert!(script.contains(r#"Aether.read("sys.viewportWidth")"#), "{script}");
    assert!(script.contains(r#"Aether.read("sys.viewportHeight")"#), "{script}");
    assert!(script.contains("area(useWindowDimensions())"), "{script}");
    assert!(script.contains("const useWindowDimensions"), "the prelude shim ships: {script}");
    assert!(!script.contains("sys.windowDimensions"), "the pseudo key never ships: {script}");
}

/// Trust does not decide whether a route ships script -- the clients run
/// an untrusted route's script sandboxed (Boa on mobile, a null-origin
/// iframe on the web) -- so an untrusted route in a scripting app gets
/// the same helper module and script handler a trusted one does, and no
/// AE2101/AE2102. Only the app's own scripting setting withholds script,
/// with the lean-app wording for trusted and untrusted alike.
#[test]
fn untrusted_route_ships_script_like_a_trusted_one() {
    let tsx = r#"
            export function helperFunc() {
                console.log("unlowered custom script");
            }
            export default function App() {
                return (
                    <Box id="root">
                        <Button id="scripted" onClick={() => { console.log("custom script"); }}>Click</Button>
                        <Button id="declarative" onClick={() => Aether.navigate("/dashboard")}>Go</Button>
                    </Box>
                );
            }
        "#;
    let compile = |scripting: bool, trusted: bool| {
        let mut sink = DiagnosticSink::new();
        let bytes = compile_tsx_with_sink_profile_scripting_and_trust(
            tsx,
            Path::new("trust.tsx"),
            &mut sink,
            CompilerProfile::Permissive,
            scripting,
            trusted,
        )
        .expect("permissive compiles through errors");
        (UIScreen::parse(&bytes).expect("parse UIScreen"), sink)
    };

    // Scripting on: trusted and untrusted compile to the same script.
    let (untrusted, untrusted_sink) = compile(true, false);
    let (trusted, trusted_sink) = compile(true, true);
    for (screen, sink, label) in
        [(&untrusted, &untrusted_sink, "untrusted"), (&trusted, &trusted_sink, "trusted")]
    {
        assert!(!screen.script_module().is_empty(), "{label}: the helper module ships");
        let scripted = screen.root().children().get(0).unwrap();
        assert_eq!(
            scripted.actions().len(),
            1,
            "{label}: a handler with no declarative form is a script action"
        );
        assert!(!scripted.actions().get(0).unwrap().script_payload().is_empty(), "{label}");
        let declarative = screen.root().children().get(1).unwrap();
        let action = declarative.actions().get(0).unwrap();
        assert_eq!(action.commands().len(), 1, "{label}");
        assert!(
            action.script_payload().is_empty(),
            "{label}: a handler that lowered ships its commands alone"
        );
        assert!(
            !sink.diagnostics().iter().any(|d| d.code == "AE2101" || d.code == "AE2102"),
            "{label}: {}",
            sink.to_text()
        );
    }
    assert_eq!(
        untrusted.script_module().to_str().unwrap(),
        trusted.script_module().to_str().unwrap()
    );
    assert_eq!(
        untrusted
            .root()
            .children()
            .get(0)
            .unwrap()
            .actions()
            .get(0)
            .unwrap()
            .script_payload()
            .to_str()
            .unwrap(),
        trusted
            .root()
            .children()
            .get(0)
            .unwrap()
            .actions()
            .get(0)
            .unwrap()
            .script_payload()
            .to_str()
            .unwrap()
    );

    // Scripting off in the app config: the lean-app wording, trusted or not.
    for trusted in [true, false] {
        let (screen, sink) = compile(false, trusted);
        assert!(screen.script_module().is_empty(), "trusted={trusted}");
        let scripted = screen.root().children().get(0).unwrap();
        assert!(
            scripted.actions().is_empty(),
            "trusted={trusted}: a handler with no declarative form is omitted"
        );
        let declarative = screen.root().children().get(1).unwrap();
        let action = declarative.actions().get(0).unwrap();
        assert_eq!(action.commands().len(), 1, "trusted={trusted}");
        assert!(
            action.script_payload().is_empty(),
            "trusted={trusted}: no script fallback in a lean app"
        );
        let ae2101 = sink.diagnostics().iter().find(|d| d.code == "AE2101").expect("AE2101");
        assert_eq!(
            ae2101.title,
            DiagnosticCode::LeanModeOmittedAction.default_title(),
            "trusted={trusted}"
        );
        assert!(
            ae2101.message.contains("'onClick'")
                && ae2101.message.contains("scripting is disabled for this app"),
            "trusted={trusted}: {}",
            ae2101.message
        );
        assert!(
            ae2101.span.line > 1 && ae2101.span.snippet.contains("id=\"scripted\""),
            "{:?}",
            ae2101.span
        );
        let ae2102 = sink.diagnostics().iter().find(|d| d.code == "AE2102").expect("AE2102");
        assert_eq!(
            ae2102.title,
            DiagnosticCode::LeanModeOmittedHelper.default_title(),
            "trusted={trusted}"
        );
        assert!(
            ae2102.message.contains("helperFunc")
                && ae2102.message.contains("scripting is disabled for this app"),
            "trusted={trusted}: {}",
            ae2102.message
        );
        assert!(ae2102.span.snippet.contains("helperFunc"), "{:?}", ae2102.span);
        assert_eq!(
            ae2102.doc_url.as_deref(),
            Some(DiagnosticCode::LeanModeOmittedHelper.default_doc_url().as_str())
        );
        for d in [ae2101, ae2102] {
            assert!(
                d.suggested_fix.as_deref().unwrap_or("").contains("Enable scripting"),
                "trusted={trusted}"
            );
            assert!(
                !d.message.contains("untrusted") && !d.explanation.contains("untrusted"),
                "trusted={trusted}: {d:?}"
            );
        }
    }
}

/// The script payloads of a screen, in document order.
fn compiled_payloads(tsx: &str) -> Vec<String> {
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("script.tsx"), &mut sink).unwrap_or_else(|_| {
        panic!("{:?}", sink.diagnostics().iter().map(|d| (&d.code, &d.message)).collect::<Vec<_>>())
    });
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let mut out = Vec::new();
    action_payloads(&screen.root(), &mut out);
    out
}

/// A handler payload, as the runtime would compile it: the body of a
/// function with the runtime's parameters.
fn assert_valid_handler(payload: &str) {
    assert_valid_js(
        &format!("function handler(state, $event, event, Aether) {{\n{payload}\n}}"),
        "handler payload",
    );
}

#[test]
fn test_handler_payload_spells_its_parameter_as_the_runtime_event() {
    let tsx = r#"
            export default function App() {
                const [name, setName] = useState("");
                return (
                    <VStack>
                        <Button id="evt" onTap={(evt) => { evt.preventDefault(); setName("y"); track(evt.type); }}>a</Button>
                        <Button id="destructured" onTap={({ target }) => { setName(target.value); track(target.id); }}>b</Button>
                        <Button id="none" onTap={() => { e.stopPropagation(); track(e.type); }}>c</Button>
                        <TextInput id="text" onChangeText={(text) => { track(text); }} />
                    </VStack>
                );
            }
        "#;
    let payloads = compiled_payloads(tsx);
    assert_eq!(payloads.len(), 4, "{payloads:?}");
    for payload in &payloads {
        assert_valid_handler(payload);
    }
    // The runtime calls the payload with the event as `event`: the
    // parameter is spelled so, and its `preventDefault()` is dropped.
    // `evt` used to be emitted as written, a ReferenceError at runtime.
    assert!(
        !payloads[0].contains("evt") && !payloads[0].contains("preventDefault"),
        "{}",
        payloads[0]
    );
    assert!(payloads[0].contains("track(event.type)"), "{}", payloads[0]);
    // A destructured parameter is declared from the event.
    assert!(payloads[1].starts_with("const { target } = event;\n"), "{}", payloads[1]);
    assert!(payloads[1].contains("track(target.id)"), "{}", payloads[1]);
    // Without a parameter there is no event named `e`: the calls stay
    // as written, a ReferenceError in the browser as in the source.
    assert!(
        payloads[2].contains("e.stopPropagation()") && payloads[2].contains("track(e.type)"),
        "{}",
        payloads[2]
    );
    // A value callback's parameter is the value.
    assert!(payloads[3].contains("track(Aether?.$event?.value)"), "{}", payloads[3]);
}

#[test]
fn test_a_bare_name_or_a_debounced_name_as_a_handler_is_called() {
    // Each handler names a function rather than writing one. The payload
    // used to be the name's expansion as a bare expression statement -- an
    // arrow nobody invoked, a handler that ran nothing -- and a helper was
    // called with no arguments, so a value callback lost its value.
    let tsx = r#"
            function logIt(x) { console.log(x); }
            export default function App() {
                const [query, setQuery] = useState("");
                const [users, { refetch }] = useQuery("users", "/api/users");
                const handleSearch = (text) => { logIt(text); setQuery(text); };
                return (
                    <VStack>
                        <TextInput id="debounced_setter" onChangeText={debounce(setQuery, 300)} />
                        <TextInput id="debounced_local" onChangeText={debounce(handleSearch, 300)} />
                        <Button id="refetch" onTap={refetch}>Retry</Button>
                        <Button id="helper" onTap={logIt}>Log</Button>
                    </VStack>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("script.tsx"), &mut sink).unwrap_or_else(|_| {
        panic!("{:?}", sink.diagnostics().iter().map(|d| (&d.code, &d.message)).collect::<Vec<_>>())
    });
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    let action_of = |i: usize| {
        let node = root.children().get(i).unwrap();
        let actions = node.actions();
        assert_eq!(actions.len(), 1, "{node:?}");
        let action = actions.get(0).unwrap();
        (action.script_payload().to_str().unwrap().to_string(), action.debounce_ms())
    };

    // `debounce(setQuery, 300)`: the setter is called with the value, and
    // the interval survives the unwrap.
    let (payload, debounce_ms) = action_of(0);
    assert_valid_handler(&payload);
    assert_eq!(debounce_ms, 300, "{payload}");
    assert!(payload.contains("Aether.write(\"query\", v)"), "{payload}");
    assert!(payload.contains(")(Aether?.$event?.value)"), "{payload}");

    // `debounce(handleSearch, 300)`: the body-local handler is a helper of
    // the module, called with the value.
    let (payload, debounce_ms) = action_of(1);
    assert_valid_handler(&payload);
    assert_eq!(debounce_ms, 300, "{payload}");
    assert!(payload.contains("Aether.helpers.handleSearch(Aether?.$event?.value)"), "{payload}");

    // `onTap={refetch}`: the query's refetch is called, not merely spelled.
    let (payload, _) = action_of(2);
    assert_valid_handler(&payload);
    assert!(payload.contains("fetchResource"), "{payload}");
    assert!(payload.contains(")(event)"), "{payload}");

    // `onTap={logIt}`: a module helper is called with the event, as React
    // would call it.
    let (payload, _) = action_of(3);
    assert_valid_handler(&payload);
    assert_eq!(payload.trim(), "Aether.helpers.logIt(event);", "{payload}");
}

#[test]
fn test_script_tier_spells_a_ref_as_the_handle_of_its_node() {
    // A `useRef` binding is `Aether.ref(id)`, the handle of the node it is
    // attached to, whose `current` every executor serves (`focus`,
    // `select`, ...). A handler is folded where its node is lowered, so a
    // ref whose `ref={..}` comes later in the tree has no id yet and is
    // spelled with the empty one it has -- the gap `Aether.focus("")` had
    // before, left visible rather than papered over with the ref's name,
    // which no node carries.
    let tsx = r#"
            export default function App() {
                const emailRef = useRef(null);
                const laterRef = useRef(null);
                return (
                    <VStack>
                        <TextInput id="email" ref={emailRef} />
                        <Button id="focus" onTap={() => { const n = 1; emailRef.current.focus(); track(n); }}>a</Button>
                        <Button id="early" onTap={() => { const n = 2; laterRef.current.select(); track(n); }}>b</Button>
                        <TextInput id="later" ref={laterRef} />
                    </VStack>
                );
            }
        "#;
    let payloads = compiled_payloads(tsx);
    assert_eq!(payloads.len(), 2, "{payloads:?}");
    for payload in &payloads {
        assert_valid_handler(payload);
        assert!(
            !payload.contains("emailRef")
                && !payload.contains("laterRef")
                && !payload.contains("document."),
            "{payload}"
        );
    }
    assert!(payloads[0].contains("Aether.ref(\"email\").current.focus();"), "{}", payloads[0]);
    assert!(payloads[1].contains("Aether.ref(\"\").current.select();"), "{}", payloads[1]);
}

#[test]
fn test_script_tier_reads_hook_state_through_flat_quoted_keys() {
    // Every client keeps the store flat: a query's rows are `state["<id>"]`,
    // an entity `state["entities.<id>"]`, an experiment
    // `state["sys.experiments.<flag>"]`, and every read is that one key,
    // quoted, through `Aether.read`. The emitter used to splice the dotted
    // key after `?.`, so `__ae_state?.entities.product` read `.product` off
    // `undefined`; an experiment key was pasted into the script unquoted.
    let tsx = r#"
            export default function App() {
                const [rows, { loading, refetch }] = useQuery("line-items", { fetchUrl: "/api/items" });
                const flag = useExperiment("x; fetch('//evil')//", false);
                const [product] = useEntity("product", "item_1");
                const isWide = useMedia("(min-width: 768px)");
                return (
                    <VStack>
                        <Button id="log" onTap={() => { console.log(rows, loading, flag, product, isWide); }}>log</Button>
                        <Button id="again" onTap={() => { track("again"); refetch(); }}>again</Button>
                    </VStack>
                );
            }
        "#;
    let payloads = compiled_payloads(tsx);
    assert_eq!(payloads.len(), 2, "{payloads:?}");
    let log = &payloads[0];
    assert_valid_handler(log);
    assert!(log.contains(r#"Aether.read("line-items")"#), "{log}");
    assert!(log.contains(r#"Aether.read("line-items_loading")"#), "{log}");
    assert!(log.contains(r#"Aether.read("sys.experiments.x; fetch('//evil')//")"#), "{log}");
    assert!(log.contains(r#"Aether.read("entities.product")"#), "{log}");
    let media_key = crate::expr::lower::media_query_state_key("(min-width: 768px)");
    assert!(log.contains(&format!("Aether.read({})", js_quote(&media_key))), "{log}");
    for broken in ["?.line-items", "?.entities.", "(sys?.", "?.experiments.x", "__ae_state"] {
        assert!(!log.contains(broken), "`{broken}` must not appear: {log}");
    }

    // `refetch` is a function value in React and stays one here: alone
    // the call lowers to a FetchResource command; beside something the
    // typed tier cannot lower (the `track` call) the handler is script,
    // and the script asks the runtime for a forced fetch. It used to be
    // a bare `refetch()` -- a ReferenceError on the web, which runs the
    // script.
    let again = &payloads[1];
    assert_valid_handler(again);
    assert!(
        again.contains(r#"(() => Aether?.fetchResource?.("line-items", undefined, true))()"#),
        "{again}"
    );
}

#[test]
fn test_setter_updater_keeps_its_parameter_as_its_own_binding() {
    // `setX(c => ...)` used to substitute the current value for every
    // *word* `c` in the emitted text: `{ c: 1 }`, `obj.c` and `"item c"`
    // all changed. The updater now travels as the function it is --
    // `Aether.write` applies it to the current value -- and its parameter
    // is the function's own binding, never the state value of the same
    // name.
    //
    // A setter call whose value lowers to CEL is a typed SetState with
    // no script, so each value here carries a `~`, which CEL has
    // no spelling for: the handlers reach the script tier as the single
    // setter calls they are.
    let tsx = r#"
            export default function App() {
                const [c, setC] = useState(1);
                const [obj, setObj] = useState({ c: 0 });
                const [label, setLabel] = useState("item c");
                return (
                    <VStack>
                        <Button id="key" onTap={() => setObj(c => ({ c: 1, n: c.c + 1, t: ~c }))}>key</Button>
                        <Button id="member" onTap={() => setC(c => obj.c + c + ~c)}>member</Button>
                        <Button id="string" onTap={() => setLabel(c => "item c" + c + ~c)}>string</Button>
                        <Button id="flat" onTap={() => setC(c => c + ~c)}>flat</Button>
                        <Button id="pattern" onTap={() => setObj(({ c }) => ({ c: c + 1 }))}>pattern</Button>
                    </VStack>
                );
            }
        "#;
    let payloads = compiled_payloads(tsx);
    assert_eq!(payloads.len(), 5, "{payloads:?}");
    for p in &payloads {
        assert_valid_handler(p);
    }
    let write = |key: &str, updater: &str| format!("Aether.write(\"{key}\", {updater});");
    assert_eq!(payloads[0], write("obj", "(c) => ({\n  c: 1,\n  n: c.c + 1,\n  t: ~c\n})"));
    // A state value of another name is still read in the updater's body.
    assert_eq!(payloads[1], write("c", "(c) => Aether.read(\"obj\").c + c + ~c"));
    assert_eq!(payloads[2], write("label", "(c) => \"item c\" + c + ~c"));
    assert_eq!(payloads[3], write("c", "(c) => c + ~c"));
    // A destructured parameter is the function's own binding as a plain
    // one is. (The typed tier refuses such an updater: it used to lower
    // the body with `c` unbound, which read the state value `c` instead
    // of the field.)
    assert_eq!(payloads[4], write("obj", "({ c }) => ({ c: c + 1 })"));
}

#[test]
fn test_script_locals_shadow_state_props_and_helpers() {
    let tsx = r#"
            export default function App() {
                const [count, setCount] = useState(3);
                const step = 2;
                function total() { return count * step; }
                return (
                    <VStack>
                        <Button id="shadow" onTap={() => {
                            const count = 10;
                            let step = 1;
                            step += count;
                            for (let i = 0; i < count; i++) { step += i; }
                            console.log(count, step);
                        }}>shadow</Button>
                        <Button id="hoist" onTap={() => {
                            setCount(total());
                            function total() { return count + step; }
                        }}>hoist</Button>
                        <Button id="catch" onTap={() => {
                            try { setCount(count + 1); JSON.parse("{"); } catch (count) { console.log(count); }
                        }}>catch</Button>
                    </VStack>
                );
            }
        "#;
    let payloads = compiled_payloads(tsx);
    assert_eq!(payloads.len(), 3, "{payloads:?}");
    for p in &payloads {
        assert_valid_handler(p);
    }
    // Names the handler binds itself are never rewritten, whatever the
    // component calls them.
    let shadow = &payloads[0];
    assert!(!shadow.contains("__ae_state") && !shadow.contains("Aether"), "{shadow}");
    assert_eq!(shadow, "const count = 10;\nlet step = 1;\nstep += count;\nfor (let i = 0; i < count; i++) {\n  step += i;\n}\nconsole.log(count, step);");
    // A function declaration is hoisted: the call above it is the local
    // function, not the component helper of the same name.
    let hoist = &payloads[1];
    assert!(hoist.starts_with("Aether.write(\"count\", total());"), "{hoist}");
    assert!(!hoist.contains("helpers"), "{hoist}");
    assert!(
        hoist.contains("function total() {\n  return Aether.read(\"count\") + 2;\n}"),
        "{hoist}"
    );
    // The catch parameter shadows only inside its clause.
    let caught = &payloads[2];
    assert!(caught.contains("Aether.write(\"count\", Aether.read(\"count\") + 1);"), "{caught}");
    assert!(caught.contains("catch (count) {\n  console.log(count);\n}"), "{caught}");
}

#[test]
fn test_the_script_tier_resolves_hook_names_where_they_are_declared() {
    // `Header` binds `title` / `setTitle` to the state key `title` and
    // `hits` / `setHits` to `hits`; the route binds `title` / `setTitle`
    // to `session.title` and declares no `hits`. The script tier used to
    // resolve a free name through one flat map per role, filled in hook
    // order with the last declaration winning, so with Header inlined
    // after the route's hooks ran: Header's handler read `session.title`
    // and wrote `title`, the route's handler -- lowered after `<Header />`
    // -- read `session.title` and wrote `title` too, and the route's
    // `setHits(n)` became a write of Header's key where React throws a
    // ReferenceError. The fold asks the symbol table through the
    // reference's own declaration now, as the binding tier has since 3.3.
    let tsx = r#"
            function Header() {
                const [title, setTitle] = useState('h');
                const [hits, setHits] = useState(0);
                return <HStack id="hdr"><Button id="hdr_set" onTap={() => { while (false) {} const t = title + '!'; setTitle(t); }}>set</Button></HStack>;
            }
            export default function App() {
                const [title, setTitle] = useSession('');
                return (
                    <VStack id="root">
                        <Header />
                        <Button id="set" onTap={() => { while (false) {} const t = title + '?'; setTitle(t); }}>set</Button>
                        <Button id="stray" onTap={() => { const n = 1; track(n, hits); setHits(n); }}>stray</Button>
                    </VStack>
                );
            }
        "#;
    let payloads = compiled_payloads(tsx);
    assert_eq!(payloads.len(), 3, "{payloads:?}");
    for p in &payloads {
        assert_valid_handler(p);
    }
    assert_eq!(
        payloads[0],
        "while (false) {}\nconst t = Aether.read(\"Header_0__title\") + \"!\";\nAether.write(\"Header_0__title\", t);"
    );
    assert_eq!(
        payloads[1],
        "while (false) {}\nconst t = Aether.read(\"session.title\") + \"?\";\nAether.write(\"session.title\", t);"
    );
    // A name the route neither declares nor is passed is kept as written.
    assert_eq!(payloads[2], "const n = 1;\ntrack(n, hits);\nsetHits(n);");
}

#[test]
fn test_component_constants_are_inlined_into_hoisted_helpers() {
    // A helper declared in the component body is hoisted into the script
    // module, where the body's constants do not exist. They are
    // substituted, as they are in an inline handler; the bare name used to
    // be a ReferenceError the first time the helper ran.
    let tsx = r#"
            export default function App() {
                const [items, setItems] = useState([]);
                const visible = items.filter((it) => !it.done);
                function clearVisible() {
                    setItems(items.filter((it) => it.done));
                    return visible.length;
                }
                return <Button id="b" onTap={() => clearVisible()}>x</Button>;
            }
        "#;
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let module = &readable_js(screen.script_module().to_str().unwrap());
    assert_valid_js(module, "script module");
    assert!(
        module.contains("return Aether.read(\"items\").filter((it) => !it.done).length;"),
        "{module}"
    );
    assert!(!module.contains("visible"), "{module}");
}

#[test]
fn test_verbatim_script_syntax_over_a_rewritten_name_is_an_ae2106_error() {
    use aether_web_ssr::DiagnosticSeverity;
    let tsx = r#"
            export default function App() {
                const [count, setCount] = useState(1);
                const [pair, setPair] = useState([1, 2]);
                return (
                    <VStack>
                        <Button id="destructure" onTap={() => { let b; [count, b] = pair; }}>destructure</Button>
                        <Button id="class" onTap={() => { class Counter { value() { return count; } } new Counter().value(); }}>class</Button>
                    </VStack>
                );
            }
        "#;

    // Parity: the errors abort the compile.
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    assert!(
        compile_tsx_with_sink_and_profile(
            tsx,
            Path::new("verbatim.tsx"),
            &mut sink,
            CompilerProfile::Parity
        )
        .is_err(),
        "a script that cannot run must fail a parity build"
    );
    let errors: Vec<_> = sink.diagnostics().iter().filter(|d| d.code == "AE2106").collect();
    assert_eq!(errors.len(), 1, "{:?}", sink.diagnostics());
    for d in &errors {
        assert_eq!(d.severity, DiagnosticSeverity::Error);
        assert!(!d.explanation.is_empty());
        assert!(d.span.line > 0, "{:?}", d.span);
    }
    // A state value read through the store has nothing to be assigned to
    // inside a destructuring pattern (a plain `count = ...` is a store
    // write, see `test_state_writes_in_the_script_tier_are_store_writes`).
    assert!(
        errors[0]
            .message
            .starts_with("`count` is a state value the script reads through the store and cannot be assigned in a handler script."),
        "{}",
        errors[0].message
    );

    // Permissive: the text ships, and the error is still reported --
    // never a silent ReferenceError.
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("verbatim.tsx"),
        &mut sink,
        CompilerProfile::Permissive,
    )
    .expect("permissive builds ship");
    assert_eq!(sink.diagnostics().iter().filter(|d| d.code == "AE2106").count(), 1);
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let mut payloads = Vec::new();
    action_payloads(&screen.root(), &mut payloads);
    assert!(payloads[0].contains("[count, b] = Aether.read(\"pair\");"), "{}", payloads[0]);
    // A class body is a scope like any other to the fold (Stage 4): the
    // state value its method reads resolves through the store. (The string
    // printer copied the class verbatim and refused it.)
    assert_eq!(
        payloads[1],
        "class Counter {\n  value() {\n    return Aether.read(\"count\");\n  }\n}\nnew Counter().value();"
    );
}

#[test]
fn test_dynamic_code_with_and_arguments_are_ae2106_errors() {
    use aether_web_ssr::DiagnosticSeverity;
    // Every handler below takes the script tier (a local declaration, or a
    // call the binding language cannot express). Lines are asserted, so
    // the source starts at column 0 of line 1.
    let tsx = r#"export default function App() {
  const [count, setCount] = useState(1);
  const obj = { count: 5 };
  function helper() {
    return arguments.length;
  }
  return (
    <VStack>
      <Button id="with" onTap={() => { with (obj) { setCount(count + 1); } }}>with</Button>
      <Button id="eval" onTap={() => { setCount(eval("count + 1")); }}>eval</Button>
      <Button id="fn" onTap={() => { setCount(new Function("return count")()); }}>fn</Button>
      <Button id="fn2" onTap={() => { setCount(Function("return 2")()); }}>fn2</Button>
      <Button id="args" onTap={function () { const n = arguments.length; setCount(n); }}>args</Button>
      <Button id="args2" onTap={() => { const n = arguments.length; setCount(n); }}>args2</Button>
      <Button id="own" onTap={() => { function inner() { return arguments.length; } setCount(inner(1, 2)); }}>own</Button>
      <Button id="method" onTap={() => { const o = { m() { return arguments.length; } }; setCount(o.m(1)); }}>method</Button>
      <Button id="helper" onTap={() => { const n = helper(1); setCount(n); }}>helper</Button>
    </VStack>
  );
}
"#;

    let mut sink = aether_web_ssr::DiagnosticSink::new();
    assert!(
        compile_tsx_with_sink_and_profile(
            tsx,
            Path::new("dynamic.tsx"),
            &mut sink,
            CompilerProfile::Parity
        )
        .is_err(),
        "a script that cannot run faithfully must fail a parity build"
    );
    let errors: Vec<_> = sink.diagnostics().iter().filter(|d| d.code == "AE2106").collect();
    let found: Vec<(usize, &str)> = errors
        .iter()
        .map(|d| {
            (
                d.span.line,
                d.message.split_once(' ').map(|(head, _)| head).unwrap_or(d.message.as_str()),
            )
        })
        .collect();
    // One finding per hazard, on the handler's line: `with`, `eval`,
    // `new Function`, `Function(..)`, `arguments` in a `function` handler
    // (the runtime's wrapper, not the developer's function: the payload is
    // its body) and in an arrow handler. `arguments` inside a function or
    // method of the script's own, and inside a module helper, is that
    // function's and is not reported.
    assert_eq!(
        found,
        vec![
            (9, "`with`"),
            (10, "`eval`"),
            (11, "`Function(...)`"),
            (12, "`Function(...)`"),
            (13, "`arguments`"),
            (14, "`arguments`")
        ],
        "{:?}",
        errors.iter().map(|d| (d.span.line, d.message.as_str())).collect::<Vec<_>>()
    );
    for d in &errors {
        assert_eq!(d.severity, DiagnosticSeverity::Error);
        assert!(!d.explanation.is_empty());
    }

    // Permissive: the text ships as written, and every error is reported.
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("dynamic.tsx"),
        &mut sink,
        CompilerProfile::Permissive,
    )
    .expect("permissive builds ship");
    assert_eq!(sink.diagnostics().iter().filter(|d| d.code == "AE2106").count(), 6);
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let mut payloads = Vec::new();
    action_payloads(&screen.root(), &mut payloads);
    assert_eq!(payloads.len(), 9, "{payloads:#?}");
    // (`obj` is a body constant, substituted; the printer spells `with(`.)
    assert!(payloads[0].starts_with("with({ count: 5 }) {"), "{}", payloads[0]);
    assert_eq!(payloads[1], "Aether.write(\"count\", eval(\"count + 1\"));");
    assert_eq!(payloads[2], "Aether.write(\"count\", new Function(\"return count\")());");
    assert_eq!(payloads[3], "Aether.write(\"count\", Function(\"return 2\")());");
    assert!(payloads[4].starts_with("const n = arguments.length;"), "{}", payloads[4]);
    assert!(
        payloads[6].starts_with("function inner() {\n  return arguments.length;\n}"),
        "{}",
        payloads[6]
    );
}

#[test]
fn test_state_writes_in_the_script_tier_are_store_writes() {
    // `count += 1` on a state value is the sugar the typed tier lowers to
    // `SetState`. The script tier spells it as the store write
    // `setCount(count + 1)` is spelled -- it used to be reported as a
    // write to a read-only value, and before that shipped as a bare
    // `count += 1`, a ReferenceError.
    let tsx = r#"
            export default function App() {
                const [count, setCount] = useState(0);
                const [flag, setFlag] = useState(false);
                const [label, setLabel] = useState("");
                const [theme, setTheme] = useStorage("light");
                return (
                    <VStack>
                        <Button id="sugar" onTap={() => { count += 1; flag = !flag; }}>sugar</Button>
                        <Button id="sugar_script" onTap={() => { track(); count += 1; flag = !flag; }}>sugar</Button>
                        <Button id="rem" onTap={() => { count %= 3; }}>rem</Button>
                        <Button id="update" onTap={() => { track(); count++; --count; }}>update</Button>
                        <Button id="logical" onTap={() => { label ||= "n/a"; }}>logical</Button>
                        <Button id="expr" onTap={() => { setLabel(String(count++)); }}>expr</Button>
                        <Button id="typed" onTap={() => { track(); (count as number) -= 2; }}>typed</Button>
                        <Button id="storage" onTap={() => { track(); theme = "dark"; }}>storage</Button>
                        <Button id="shadow" onTap={() => { track(); let count = 1; count += 2; }}>shadow</Button>
                    </VStack>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    let buttons = root.children();
    assert_eq!(buttons.len(), 9);
    let action_of = |i: usize| buttons.get(i).unwrap().actions().get(0).unwrap();
    let payload_of = |i: usize| action_of(i).script_payload().to_str().unwrap().to_string();
    for i in 0..9 {
        assert_valid_handler(&payload_of(i));
    }
    let count = "Aether.read(\"count\")";
    let write = |key: &str, value: &str| format!("Aether.write(\"{key}\", {value});");

    // The typed tier and the script tier agree on the sugar: alone it is
    // two state writes (and nothing else travels); beside a call the
    // typed tier cannot lower (`track()`) the whole handler is script,
    // spelled as the store writes `setCount(count + 1)` and
    // `setFlag(!flag)` are spelled.
    assert_eq!(action_of(0).commands().len(), 2);
    let written_key = |i: usize| {
        let cmd = action_of(0).commands().get(i).unwrap();
        match cmd.r#type() {
            CommandType::SetState => cmd.set_state_params().key().to_str().unwrap().to_string(),
            CommandType::ToggleState => {
                cmd.toggle_state_params().key().to_str().unwrap().to_string()
            }
            other => panic!("command {i}: {other:?}"),
        }
    };
    assert_eq!((written_key(0), written_key(1)), ("count".to_string(), "flag".to_string()));
    assert!(payload_of(0).is_empty(), "{}", payload_of(0));
    assert_eq!(action_of(1).commands().len(), 0);
    assert_eq!(
        payload_of(1),
        format!(
            "track();\n{}\n{}",
            write("count", &format!("{count} + 1")),
            write("flag", "!Aether.read(\"flag\")")
        )
    );
    // `%=` sets the remainder (it once shipped as `count = 3`, then as
    // script).
    assert_eq!(action_of(2).commands().len(), 1, "{:?}", action_of(2).commands());
    assert!(payload_of(2).is_empty(), "{}", payload_of(2));
    assert_eq!(
        payload_of(3),
        format!(
            "track();\n{}\n{}",
            write("count", &format!("{count} + 1")),
            write("count", &format!("{count} - 1"))
        )
    );
    // A logical assignment keeps its short circuit: the store is written
    // only when the operator would assign, a typed conditional write.
    let logical = action_of(4).commands();
    assert_eq!(logical.len(), 1);
    assert_eq!(logical.get(0).unwrap().r#type(), CommandType::Conditional);
    assert!(payload_of(4).is_empty(), "{}", payload_of(4));
    // As an expression a postfix update is the old value, as in JavaScript.
    assert_eq!(
        payload_of(5),
        write("label", &format!("String(((v) => (Aether.write(\"count\", v + 1), v))({count}))"))
    );
    // A TypeScript wrapper around the target changes nothing.
    assert_eq!(payload_of(6), format!("track();\n{}", write("count", &format!("{count} - 2"))));
    // A hook alias writes its own key; the runtime routes `storage.*` to
    // its store.
    assert_eq!(payload_of(7), "track();\nAether.write(\"storage.theme\", \"dark\");");
    // The handler's own local shadows the state value: no store write.
    assert_eq!(payload_of(8), "track();\nlet count = 1;\ncount += 2;");
}

#[test]
fn script_tier_round_trips_every_expression_and_statement_form() {
    let tsx = r#"
            export default function App() {
                const [n, setN] = useState(1);
                const [big, setBig] = useState(0);
                return (
                    <Button id="b" onTap={() => {
                        const neg = -(-n);
                        const pow = (-2) ** 2;
                        const huge = 1e21;
                        const key = "k";
                        const obj = { [key]: 1, 2: "two", "a-b": 3, get g() { return 1; }, m() { return 2; }, ...{ z: 1 } };
                        const fixed = (1).toFixed(2);
                        const arr = [1, , 3, ...[4]];
                        const most = Math.max(...arr);
                        const fn = function named(x = n) { return x; };
                        const chain = obj?.["a-b"] ?? obj.z;
                        const tpl = `${n}-${most}`;
                        const t = typeof n === "number" ? new Date().getTime() : void 0;
                        outer: for (const x of arr) { if (x === 3) continue outer; }
                        let i = 0;
                        do { i++; } while (i < 2);
                        switch (n) { case 1: setBig(huge); break; default: setN(neg + pow + fixed.length + t + tpl.length + fn(chain)); }
                    }}>go</Button>
                );
            }
        "#;
    let payloads = compiled_payloads(tsx);
    assert_eq!(payloads.len(), 1, "{payloads:?}");
    let js = &payloads[0];
    assert_valid_handler(js);
    // The store read is a call, which no position needs parenthesized.
    let n_read = "Aether.read(\"n\")";
    let expectations = [
        // `-(-x)` collapsed into `--x`.
        format!("const neg = - -{n_read};"),
        // `-2 ** 2` is a SyntaxError.
        "const pow = (-2) ** 2;".to_string(),
        // `1e21` saturated to `9223372036854775807`.
        "const huge = 1e21;".to_string(),
        // A computed key was dropped, an accessor became a plain property.
        "const obj = {\n  [key]: 1,\n  2: \"two\",\n  \"a-b\": 3,\n  get g() {\n    return 1;\n  },\n  m() {\n    return 2;\n  },\n  ...{ z: 1 }\n};".to_string(),
        // `1.toFixed(2)` is a SyntaxError; the printer separates the number
        // from the dot.
        "const fixed = 1 .toFixed(2);".to_string(),
        // A hole and a spread element.
        "const arr = [\n  1,\n  ,\n  3,\n  ...[4]\n];".to_string(),
        // A spread argument was dropped: `Math.max()`.
        "const most = Math.max(...arr);".to_string(),
        // A named function expression lost its name and its default.
        format!("const fn = function named(x = {n_read}) {{\n  return x;\n}};"),
        r#"const chain = obj?.["a-b"] ?? obj.z;"#.to_string(),
        format!("const tpl = `${{{n_read}}}-${{most}}`;"),
        format!("const t = typeof {n_read} === \"number\" ? new Date().getTime() : void 0;"),
        "outer: for (const x of arr) {\n  if (x === 3) continue outer;\n}".to_string(),
        "do {\n  i++;\n} while (i < 2);".to_string(),
        format!("switch ({n_read}) {{\n  case 1:\n    Aether.write(\"big\", huge);\n"),
    ];
    for expected in &expectations {
        assert!(js.contains(expected.as_str()), "missing `{expected}` in:\n{js}");
    }
    assert!(!js.contains("9223372036854775807"), "{js}");
}

#[test]
fn test_async_handler_body_is_wrapped_in_an_async_function() {
    // The runtime compiles the payload with `new Function(...)`, whose
    // body is not async: a bare `await` is a SyntaxError, so the handler
    // never ran.
    let tsx = r#"
            export default function App() {
                const [n, setN] = useState(1);
                return (
                    <VStack>
                        <Button id="a" onTap={async () => { const v = await Promise.resolve(2); setN(n + v); }}>a</Button>
                        <Button id="b" onTap={() => setN(n + ~n)}>b</Button>
                    </VStack>
                );
            }
        "#;
    let payloads = compiled_payloads(tsx);
    assert_eq!(payloads.len(), 2, "{payloads:?}");
    assert_valid_handler(&payloads[0]);
    assert_eq!(
        payloads[0],
        "(async () => {\n  const v = await Promise.resolve(2);\n  Aether.write(\"n\", Aether.read(\"n\") + v);\n})();"
    );
    // A synchronous handler is unchanged (`~` keeps this one on the
    // script tier; alone, `setN(n + 1)` is a typed SetState).
    assert_eq!(payloads[1], "Aether.write(\"n\", Aether.read(\"n\") + ~Aether.read(\"n\"));");
}

#[test]
fn test_type_only_declarations_are_dropped_from_the_script_module() {
    // `export interface` and `export type` were printed into the module,
    // where they are a SyntaxError that stops every helper from
    // registering. `enum` has run-time meaning TypeScript would compile
    // away; the script tier does not, so it is refused rather than shipped.
    let tsx = r#"
            export interface Item { id: string; done: boolean }
            export type Filter = "all" | "done";
            export function isDone(item: Item): boolean { return item.done; }
            export default function App() {
                return <Button id="b" onTap={() => isDone({ id: "x", done: true })}>x</Button>;
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("types.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let module = &readable_js(screen.script_module().to_str().unwrap());
    assert_valid_js(module, "script module");
    assert!(!module.contains("interface") && !module.contains("Filter"), "{module}");
    assert!(module.contains("function isDone(item) {\n      return item.done;\n    }"), "{module}");

    let with_enum = r#"
            export enum Color { Red, Blue }
            export default function App() {
                return <Button id="b" onTap={() => console.log(Color.Red)}>x</Button>;
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    assert!(compile_tsx_with_sink_and_profile(
        with_enum,
        Path::new("enum.tsx"),
        &mut sink,
        CompilerProfile::Parity
    )
    .is_err());
    let d = sink
        .diagnostics()
        .iter()
        .find(|d| d.code == "AE2106")
        .unwrap_or_else(|| panic!("{:?}", sink.diagnostics()));
    assert!(d.message.starts_with("`enum Color` is TypeScript syntax"), "{}", d.message);
}

#[test]
fn test_an_updater_with_a_preamble_takes_the_script_tier_whole() {
    // #13: the typed tier used to take the first `return` of an updater's
    // block and drop what came before it, so `m` below was read as a state
    // value that does not exist. A pure `const` preamble is now substituted
    // into the returned expression (`(n * 2) + 1`), while an updater whose
    // preamble cannot lower to typed commands (`while (false) {}`) or that
    // does not return on all paths (`o => { !o; }`) travels as the function
    // it is.
    let tsx = r#"
            export default function App() {
                const [n, setN] = useState(1);
                const [on, setOn] = useState(false);
                return (
                    <VStack>
                        <Button id="pre" onTap={() => setN(n => { const m = n * 2; while (false) {} return m + 1; })}>pre</Button>
                        <Button id="void" onTap={() => setOn(o => { !o; })}>void</Button>
                        <Button id="const_pre" onTap={() => setN(n => { const m = n * 2; return m + 1; })}>const_pre</Button>
                        <Button id="one" onTap={() => setN(n => { return n + 1; })}>one</Button>
                    </VStack>
                );
            }
        "#;
    let payloads = compiled_payloads(tsx);
    assert_eq!(payloads.len(), 4, "{payloads:?}");
    for p in &payloads[..2] {
        assert_valid_handler(p);
    }
    // Both a pure-`const` preamble and a single-`return` block lower to a
    // typed SetState with no script payload.
    assert_eq!(payloads[2], "", "{payloads:?}");
    assert_eq!(payloads[3], "", "{payloads:?}");
    assert!(payloads[0].starts_with("Aether.write(\"n\", (n) => {"), "{}", payloads[0]);
    assert!(payloads[0].contains("const m = n * 2;"), "{}", payloads[0]);
    assert!(payloads[0].contains("return m + 1;"), "{}", payloads[0]);
    assert!(payloads[1].starts_with("Aether.write(\"on\", (o) => {"), "{}", payloads[1]);
}

/// Compiles `tsx` under `profile`: the result, and every finding.
fn compile_for_helpers(
    tsx: &str,
    profile: CompilerProfile,
) -> (Result<Vec<u8>, ()>, Vec<AetherDiagnostic>) {
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let result =
        compile_tsx_with_sink_and_profile(tsx, Path::new("helpers.tsx"), &mut sink, profile);
    (result, sink.diagnostics().to_vec())
}

#[test]
fn test_a_body_helper_that_captures_a_prop_is_written_out_per_instance() {
    // Round 3 §2: `describe` used to be hoisted once into the module as
    // written, where `label` and `value` are free names -- a
    // `ReferenceError` on the first tap, and one copy for two instances.
    // It is now written out where it is called, with each instance's
    // values, as React's per-render closure would see them.
    let tsx = r##"
            function Stat({ label, value, onPick }) {
                const describe = () => `${label}: ${value}`;
                const pick = () => onPick(label);
                return (
                    <VStack>
                        <Button id={"say" + value} onTap={() => alert(describe())}>go</Button>
                        <Button id={"pick" + value} onTap={pick}>pick</Button>
                    </VStack>
                );
            }
            export default function App() {
                const [last, setLast] = useState("");
                return (
                    <Box id="root">
                        <Stat label="Views" value={12} onPick={(l) => setLast(l)} />
                        <Stat label="Likes" value={3} onPick={(l) => setLast(l)} />
                    </Box>
                );
            }
        "##;
    let (result, diagnostics) = compile_for_helpers(tsx, CompilerProfile::Parity);
    let pb = result.unwrap_or_else(|_| panic!("{diagnostics:?}"));
    assert!(!diagnostics.iter().any(|d| d.code == "AE1073"), "{diagnostics:?}");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let module = &readable_js(screen.script_module().to_str().unwrap());
    assert!(!module.contains("const describe") && !module.contains("const pick"), "{module}");
    assert_valid_js(module, "the script module without the per-instance helpers");
    let mut payloads = Vec::new();
    action_payloads(&screen.root(), &mut payloads);
    let script: Vec<&String> = payloads.iter().filter(|p| !p.is_empty()).collect();
    for p in &script {
        assert_valid_handler(p);
    }
    let views: Vec<&&String> = script.iter().filter(|p| p.contains("\"Views\"")).collect();
    let likes: Vec<&&String> = script.iter().filter(|p| p.contains("\"Likes\"")).collect();
    // `pick` calls the caller's arrow through the prop, which is inlined:
    // only the `alert` handlers are scripts.
    assert_eq!(views.len(), 1, "{script:?}");
    assert_eq!(likes.len(), 1, "{script:?}");
    assert!(views.iter().any(|p| p.contains("12") && p.contains("alert(")), "{views:?}");
    assert!(likes.iter().any(|p| p.contains('3') && p.contains("alert(")), "{likes:?}");
    assert!(!script.iter().any(|p| p.contains("Views") && p.contains("Likes")), "{script:?}");
}

#[test]
fn test_a_body_helper_that_captures_a_body_constant_is_written_out() {
    // `total` is a constant of the body, and `show` a helper that calls a
    // capturing one: both are written out where they are called, the
    // second carrying the first.
    let tsx = r#"
            function Cart({ price }) {
                const total = price * 2;
                const fmt = () => "$" + total;
                const show = () => alert(fmt());
                return <Button id="cart" onTap={show}>go</Button>;
            }
            export default function App() {
                return <Box id="root"><Cart price={3} /></Box>;
            }
        "#;
    let (result, diagnostics) = compile_for_helpers(tsx, CompilerProfile::Parity);
    let pb = result.unwrap_or_else(|_| panic!("{diagnostics:?}"));
    assert!(!diagnostics.iter().any(|d| d.code == "AE1073"), "{diagnostics:?}");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let module = &readable_js(screen.script_module().to_str().unwrap());
    assert!(!module.contains("const fmt") && !module.contains("const show"), "{module}");
    assert_valid_js(module, "the script module without the capturing helpers");
    let mut payloads = Vec::new();
    action_payloads(&screen.root(), &mut payloads);
    assert_eq!(payloads.len(), 1, "{payloads:?}");
    assert_valid_handler(&payloads[0]);
    assert!(payloads[0].contains("alert("), "{}", payloads[0]);
    assert!(!payloads[0].contains("total") && !payloads[0].contains("price"), "{}", payloads[0]);
}

#[test]
fn test_a_capturing_function_declaration_is_written_out() {
    // A `function` declaration is written out as the function expression
    // it is equivalent to.
    let tsx = r#"
            function Greeter({ name }) {
                function greet(prefix) { return prefix + name; }
                return <Button id="hi" onTap={() => alert(greet("hi "))}>hi</Button>;
            }
            export default function App() {
                return <Box id="root"><Greeter name="Ada" /></Box>;
            }
        "#;
    let (result, diagnostics) = compile_for_helpers(tsx, CompilerProfile::Parity);
    let pb = result.unwrap_or_else(|_| panic!("{diagnostics:?}"));
    assert!(!diagnostics.iter().any(|d| d.code == "AE1073"), "{diagnostics:?}");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let module = &readable_js(screen.script_module().to_str().unwrap());
    assert!(!module.contains("function greet"), "{module}");
    let mut payloads = Vec::new();
    action_payloads(&screen.root(), &mut payloads);
    assert_eq!(payloads.len(), 1, "{payloads:?}");
    assert_valid_handler(&payloads[0]);
    assert!(payloads[0].contains("function"), "{}", payloads[0]);
    assert!(payloads[0].contains("\"Ada\""), "{}", payloads[0]);
}

#[test]
fn test_a_recursive_capturing_helper_is_reported() {
    // Written out where it is called, `countdown` would have to be written
    // out inside itself without end.
    let tsx = r#"
            function Countdown({ from }) {
                const countdown = (n) => (n <= 0 ? "go" : n + " " + countdown(n - 1) + from);
                return <Button id="count" onTap={() => alert(countdown(from))}>go</Button>;
            }
            export default function App() {
                return <Box id="root"><Countdown from={3} /></Box>;
            }
        "#;
    let (result, diagnostics) = compile_for_helpers(tsx, CompilerProfile::Parity);
    assert!(result.is_err(), "{diagnostics:?}");
    let found: Vec<&AetherDiagnostic> = diagnostics.iter().filter(|d| d.code == "AE1073").collect();
    assert_eq!(found.len(), 1, "{diagnostics:?}");
    let d = found[0];
    assert_eq!(d.severity, DiagnosticSeverity::Error);
    assert_eq!(
        d.message,
        "`countdown` is recursive and captures `from` from <Countdown>, so it cannot be specialized per component instance."
    );
    assert_eq!(
        d.suggested_fix.as_deref(),
        Some("Move `countdown` to the top level of the file and pass `from` as parameters (`countdown(from)`).")
    );
    assert!(!d.explanation.is_empty());
    assert!(d.span.line > 0, "{:?}", d.span);
}

#[test]
fn test_a_helper_reading_an_unbound_local_is_reported() {
    // `data` is destructured from a hook the compiler does not know, so it
    // has no build-time value to write `show` out with.
    let tsx = r#"
            function Panel() {
                const [data] = useMystery();
                const show = () => console.log(data);
                return <Button id="p" onTap={show}>go</Button>;
            }
            export default function App() {
                return <Box id="root"><Panel /></Box>;
            }
        "#;
    let (_, diagnostics) = compile_for_helpers(tsx, CompilerProfile::Permissive);
    let found: Vec<&str> =
        diagnostics.iter().filter(|d| d.code == "AE1073").map(|d| d.message.as_str()).collect();
    assert_eq!(
        found,
        vec!["`show` captures `data` from <Panel>, which has no compile-time binding and cannot be inlined into call sites."],
        "{diagnostics:?}"
    );
}

#[test]
fn test_a_body_helper_that_reads_instance_state_is_written_out_per_instance() {
    // The state is this instance's (`Counter_0__n`): one hoisted copy would
    // read one instance's key for every instance, so the helper is a
    // capture and is written out where it is called, with the key.
    let tsx = r#"
            function Counter() {
                const [n, setN] = useState(0);
                const report = () => console.log(n);
                return <Button id="c" onTap={report}>go</Button>;
            }
            export default function App() {
                return <Box id="root"><Counter /></Box>;
            }
        "#;
    let (result, diagnostics) = compile_for_helpers(tsx, CompilerProfile::Parity);
    let pb = result.unwrap_or_else(|_| panic!("{diagnostics:?}"));
    assert!(!diagnostics.iter().any(|d| d.code == "AE1073"), "{diagnostics:?}");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let module = &readable_js(screen.script_module().to_str().unwrap());
    assert!(!module.contains("const report ="), "{module}");
    let mut payloads = Vec::new();
    action_payloads(&screen.root(), &mut payloads);
    assert!(
        payloads.iter().any(|p| p.contains("console.log(Aether.read(\"Counter_0__n\"))")),
        "{payloads:?}"
    );
}

#[test]
fn test_a_body_helper_that_reads_session_state_is_hoisted_and_reads_the_store() {
    // Session state is one key for every instance: read through the store
    // at module scope, not a capture.
    let tsx = r#"
            function Counter() {
                const [n, setN] = useSession(0);
                const report = () => console.log(n);
                return <Button id="c" onTap={report}>go</Button>;
            }
            export default function App() {
                return <Box id="root"><Counter /></Box>;
            }
        "#;
    let (result, diagnostics) = compile_for_helpers(tsx, CompilerProfile::Parity);
    let pb = result.unwrap_or_else(|_| panic!("{diagnostics:?}"));
    assert!(!diagnostics.iter().any(|d| d.code == "AE1073"), "{diagnostics:?}");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let module = &readable_js(screen.script_module().to_str().unwrap());
    assert_eq!(module.matches("const report =").count(), 1, "{module}");
    assert!(module.contains("console.log(Aether.read(\"session.n\"))"), "{module}");
    assert_valid_js(module, "the script module of a state-reading helper");
}

#[test]
fn test_a_body_helper_that_calls_a_session_setter_is_hoisted() {
    // A session setter is declared at the top of the module: not a capture.
    let tsx = r#"
            function Counter() {
                const [n, setN] = useSession(0);
                function bump() { while (false) {} setN((v) => v + 1); }
                return <Button id="c" onTap={bump}>go</Button>;
            }
            export default function App() {
                return <Box id="root"><Counter /></Box>;
            }
        "#;
    let (result, diagnostics) = compile_for_helpers(tsx, CompilerProfile::Parity);
    let pb = result.unwrap_or_else(|_| panic!("{diagnostics:?}"));
    assert!(!diagnostics.iter().any(|d| d.code == "AE1073"), "{diagnostics:?}");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let module = &readable_js(screen.script_module().to_str().unwrap());
    assert_eq!(module.matches("function bump(").count(), 1, "{module}");
    assert!(module.contains("Aether.write(\"session.n\""), "{module}");
    assert_valid_js(module, "the script module of a setter-calling helper");
}

#[test]
fn test_a_body_helper_that_calls_an_instance_setter_is_written_out() {
    // The setter writes this instance's key, so `bump` is a capture: no
    // module-wide `const setN` and no hoisted `bump`; the tap writes
    // `Counter_0__n` itself.
    let tsx = r#"
            function Counter() {
                const [n, setN] = useState(0);
                function bump() { setN((v) => v + 1); }
                return <Button id="c" onTap={bump}>go</Button>;
            }
            export default function App() {
                return <Box id="root"><Counter /></Box>;
            }
        "#;
    let (result, diagnostics) = compile_for_helpers(tsx, CompilerProfile::Parity);
    let pb = result.unwrap_or_else(|_| panic!("{diagnostics:?}"));
    assert!(!diagnostics.iter().any(|d| d.code == "AE1073"), "{diagnostics:?}");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let module = &readable_js(screen.script_module().to_str().unwrap());
    assert!(!module.contains("function bump("), "{module}");
    assert!(!module.contains("const setN"), "{module}");
    // Written out, the updater is a typed `SetState` of this instance's key.
    let button = screen.root().children().get(0).unwrap();
    let cmd = button.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd.r#type(), CommandType::SetState, "{cmd:?}");
    assert_eq!(cmd.set_state_params().key().to_str().unwrap(), "Counter_0__n");
}

#[test]
fn test_script_module_omitted_when_handlers_and_helpers_lower_to_cel_and_commands() {
    let tsx = r#"
            function formatLabel(n: number) {
                return `Count: ${n}`;
            }
            export default function CounterScreen() {
                const [count, setCount] = useState(0);
                const increment = () => {
                    setCount(count + 1);
                };
                return (
                    <Box id="root">
                        <Text id="lbl">{formatLabel(count)}</Text>
                        <Button id="inc" onClick={increment}>+</Button>
                        <Button id="dec" onClick={() => setCount(count - 1)}>-</Button>
                    </Box>
                );
            }
        "#;
    let (result, diagnostics) = compile_for_helpers(tsx, CompilerProfile::Parity);
    let pb = result.unwrap_or_else(|_| panic!("{diagnostics:?}"));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    assert!(
        screen.script_module().is_empty(),
        "expected empty script_module when all helpers and handlers lower to CEL and commands, got:\n{}",
        screen.script_module().to_str().unwrap()
    );
}

#[test]
fn test_same_named_body_helpers_of_two_components_are_renamed_apart() {
    // The helpers write session state, which every instance shares, so
    // they are hoisted; an instance's own state would make them captures
    // (`instances.rs`).
    // Both `fmt`s used to be hoisted into the script module's one block:
    // `const fmt` twice, a `SyntaxError` that took every handler on the page
    // down, with nothing said. Then the second was `AE1074` and left out, so
    // B's tap ran A's `fmt`. Now each declaration claims a name of its own:
    // A's, first, keeps `fmt`; B's is `fmt$1`, and B's handler calls it.
    let tsx = r#"
            function A() {
                const [n, setN] = useSession(0);
                const fmt = () => { while (false) {} setN(n + 1); };
                return <Button id="a" onTap={() => fmt()}>A</Button>;
            }
            function B() {
                const [m, setM] = useSession(0);
                const fmt = () => { while (false) {} setM(m + 2); };
                return <Button id="b" onTap={() => fmt()}>B</Button>;
            }
            export default function App() {
                return <Box id="root"><A /><B /></Box>;
            }
        "#;
    let (result, diagnostics) = compile_for_helpers(tsx, CompilerProfile::Parity);
    let pb = result.unwrap_or_else(|_| panic!("{diagnostics:?}"));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let module = &readable_js(screen.script_module().to_str().unwrap());
    assert_eq!(module.matches("const fmt =").count(), 1, "{module}");
    assert_eq!(module.matches("const fmt$1 =").count(), 1, "{module}");
    assert!(published_helpers(module).iter().any(|n| n == "fmt"), "{module}");
    assert!(published_helpers(module).iter().any(|n| n == "fmt$1"), "{module}");
    assert_valid_js(module, "the script module with two `fmt`s");
    let a = screen.root().children().get(0).unwrap();
    let b = screen.root().children().get(1).unwrap();
    let payload = |node: &layout_rust_proto::UINodeView<'_>| {
        node.actions().get(0).unwrap().script_payload().to_str().unwrap().to_string()
    };
    assert_eq!(payload(&a).trim(), "Aether.helpers.fmt();");
    assert_eq!(payload(&b).trim(), "Aether.helpers.fmt$1();");
}

#[test]
fn test_a_body_helper_named_like_a_route_helper_is_renamed() {
    // The helpers write session state, which every instance shares, so
    // they are hoisted; an instance's own state would make them captures
    // (`instances.rs`).
    // The route's top level claims its names first: its `fmt` keeps the
    // name, A's body `fmt` is `fmt$1`, and each call reaches its own. (The
    // route's `fmt` declares a `let` so it is not inlined into a typed
    // `SetState` the way a pure helper is, and stays a script call.)
    let tsx = r#"
            function fmt(x) { while (false) {} let y = x; return y + 1; }
            function A() {
                const [n, setN] = useSession(0);
                const fmt = () => { while (false) {} setN(n + 1); };
                return <Button id="a" onTap={() => fmt()}>A</Button>;
            }
            export default function App() {
                const [k, setK] = useState(0);
                return <Box id="root"><A /><Button id="r" onTap={() => setK(fmt(k))}>R</Button></Box>;
            }
        "#;
    let (result, diagnostics) = compile_for_helpers(tsx, CompilerProfile::Parity);
    let pb = result.unwrap_or_else(|_| panic!("{diagnostics:?}"));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let module = &readable_js(screen.script_module().to_str().unwrap());
    assert_eq!(module.matches("function fmt(x)").count(), 1, "{module}");
    assert_eq!(module.matches("const fmt$1 =").count(), 1, "{module}");
    assert_valid_js(module, "the script module with the route's and a body's `fmt`");
    let mut payloads = Vec::new();
    action_payloads(&screen.root(), &mut payloads);
    assert!(payloads.iter().any(|p| p.contains("Aether.helpers.fmt$1()")), "{payloads:?}");
    assert!(payloads.iter().any(|p| p.contains("Aether.helpers.fmt(")), "{payloads:?}");
}

#[test]
fn test_a_capturing_helper_does_not_collide_with_a_hoisted_one_of_its_name() {
    // The helpers write session state, which every instance shares, so
    // they are hoisted; an instance's own state would make them captures
    // (`instances.rs`).
    // `B`'s `label` helper captures its prop, so it is written out per
    // instance and never declared in the module: `A`'s `label`, hoisted
    // first, is the only one there, and nothing collides.
    let tsx = r#"
            function A() {
                const [n, setN] = useSession(0);
                const label = () => { while (false) {} setN(n + 1); };
                return <Button id="a" onTap={() => label()}>A</Button>;
            }
            function B({ text }) {
                const label = () => alert(text);
                return <Button id="b" onTap={() => label()}>B</Button>;
            }
            export default function App() {
                return <Box id="root"><A /><B text="hi" /></Box>;
            }
        "#;
    let (result, diagnostics) = compile_for_helpers(tsx, CompilerProfile::Parity);
    let pb = result.unwrap_or_else(|_| panic!("{diagnostics:?}"));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let module = &readable_js(screen.script_module().to_str().unwrap());
    assert_eq!(module.matches("const label =").count(), 1, "{module}");
    assert!(!module.contains("label$1"), "{module}");
    let mut payloads = Vec::new();
    action_payloads(&screen.root(), &mut payloads);
    assert!(payloads.iter().any(|p| p.contains("\"hi\"")), "{payloads:?}");
}

#[test]
fn test_every_helper_of_a_multi_declarator_statement_is_published() {
    // The helpers write session state, which every instance shares, so
    // they are hoisted; an instance's own state would make them captures
    // (`instances.rs`).
    // Only the first declarator's name used to be published, so the tap on
    // `h` ran a bare `h()` the page does not define.
    let tsx = r#"
            function Card() {
                const [n, setN] = useSession(0);
                const f = () => { while (false) {} setN(1); }, h = () => { while (false) {} setN(n + 1); };
                return (
                    <VStack>
                        <Button id="f" onTap={() => f()}>F</Button>
                        <Button id="h" onTap={() => h()}>H</Button>
                    </VStack>
                );
            }
            export default function App() {
                return <Box id="root"><Card /></Box>;
            }
        "#;
    let (result, diagnostics) = compile_for_helpers(tsx, CompilerProfile::Parity);
    let pb = result.unwrap_or_else(|_| panic!("{diagnostics:?}"));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let mut payloads = Vec::new();
    action_payloads(&screen.root(), &mut payloads);
    assert!(payloads.contains(&"Aether.helpers.f();".to_string()), "{payloads:?}");
    assert!(payloads.contains(&"Aether.helpers.h();".to_string()), "{payloads:?}");
    let module = &readable_js(screen.script_module().to_str().unwrap());
    assert!(published_helpers(module).iter().any(|n| n == "h"), "{module}");
}

#[test]
fn test_a_capturing_helper_takes_the_helpers_of_its_statement_with_it() {
    // `f` captures `label`, so its statement leaves the module -- and with
    // it `h`, which used to stay published with no declaration behind it.
    // Both are written out where they are called.
    let tsx = r#"
            function Card({ label }) {
                const [n, setN] = useState(0);
                const f = () => alert(label), h = () => setN(n + 1);
                return (
                    <VStack>
                        <Button id="f" onTap={() => f()}>F</Button>
                        <Button id="h" onTap={() => h()}>H</Button>
                    </VStack>
                );
            }
            export default function App() {
                return <Box id="root"><Card label="x" /></Box>;
            }
        "#;
    let (result, diagnostics) = compile_for_helpers(tsx, CompilerProfile::Parity);
    let pb = result.unwrap_or_else(|_| panic!("{diagnostics:?}"));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let module = &readable_js(screen.script_module().to_str().unwrap());
    assert!(!module.contains("const f =") && !module.contains("h = ()"), "{module}");
    let mut payloads = Vec::new();
    action_payloads(&screen.root(), &mut payloads);
    for p in payloads.iter().filter(|p| !p.is_empty()) {
        assert_valid_handler(p);
        assert!(p != "h();" && !p.contains("Aether.helpers.h"), "{p}");
    }
    assert!(payloads.iter().any(|p| p.contains("alert(\"x\")")), "{payloads:?}");
    assert!(payloads.iter().any(|p| p.contains("Aether.write(\"Card_0__n\"")), "{payloads:?}");
}

/// The script tier reads a state value the handler already wrote through a
/// setter from a snapshot taken when the handler started, as a React render
/// closure would; a value assigned directly (`n += 1`) is Aether's
/// imperative spelling and keeps reading the store. A handler that reads
/// only before it writes needs no snapshot.
#[test]
fn test_script_handlers_read_state_as_the_render_had_it() {
    let tsx = r#"
            export default function App() {
                const [n, setN] = useState(0);
                const [m, setM] = useState(0);
                return (
                    <Box id="root">
                        <Button id="setter" onTap={() => { setN(n + 1); console.log(String(n)); }}>a</Button>
                        <Button id="direct" onTap={() => { m += 1; console.log(String(m)); }}>b</Button>
                        <Button id="before" onTap={() => { console.log(String(n)); setN(n + 1); }}>c</Button>
                        <Button id="later" onTap={() => { setN(n + 1); setTimeout(() => console.log(n), 10); }}>d</Button>
                    </Box>
                );
            }
        "#;
    let payloads = compiled_payloads(tsx);
    assert_eq!(payloads.len(), 4, "{payloads:?}");
    for payload in &payloads {
        assert_valid_handler(payload);
    }
    assert!(payloads[0].starts_with("const __ae_snap_n = Aether.read(\"n\");"), "{}", payloads[0]);
    assert!(payloads[0].contains("Aether.write(\"n\", __ae_snap_n + 1)"), "{}", payloads[0]);
    assert!(payloads[0].contains("console.log(String(__ae_snap_n))"), "{}", payloads[0]);
    assert!(!payloads[1].contains("__ae_snap"), "{}", payloads[1]);
    assert!(payloads[1].contains("console.log(String(Aether.read(\"m\")))"), "{}", payloads[1]);
    assert!(!payloads[2].contains("__ae_snap"), "{}", payloads[2]);
    // A nested function may run after later writes (here, a timer): it
    // reads the store, as code written for Aether expects of a callback.
    assert!(!payloads[3].contains("__ae_snap"), "{}", payloads[3]);
    assert!(payloads[3].contains("console.log(Aether.read(\"n\"))"), "{}", payloads[3]);
}

#[test]
fn test_repeater_row_reads_are_not_derived_into_module_state() {
    // `fmt(item)` cannot be lowered to CEL, but `item` is the row's own:
    // the module-level `__ae_derive` cannot see it (ReferenceError there),
    // and every row would share one derived key. The eligibility check's
    // row-parameter arm never ran (`bound_in` never returns a callback
    // local), so this used to be hoisted.
    let tsx = r#"
        function fmt(item) { let s = ''; s += item.name; return s; }
        export default function App() {
            const [items] = useState([{ name: 'a' }, { name: 'b' }]);
            return (
                <VStack id="root">
                    {items.map((item) => <Text key={item.name}>{fmt(item)}</Text>)}
                </VStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_profile_scripting_and_trust(
        tsx,
        Path::new("rows.tsx"),
        &mut sink,
        CompilerProfile::Permissive,
        true,
        false,
    );
    let Ok(pb) = pb else {
        return;
    };
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let module = readable_js(screen.script_module().to_str().unwrap());
    assert!(
        !module.contains("Aether.write(\"__ae_derived") || !module.contains("fmt(item)"),
        "a row-local expression must not be derived at module level:\n{module}"
    );
    assert!(
        !screen.initial_state().keys().any(|k| k.starts_with("__ae_derived")),
        "{:?}",
        screen.initial_state()
    );
}

#[test]
fn test_block_body_stop_propagation_only_handler_is_preserved() {
    let tsx = r#"
        export default function App() {
            return (
                <Box id="root">
                    <Box id="concise" onClick={(e) => e.stopPropagation()} />
                    <Box id="block" onClick={(e) => { e.stopPropagation(); }} />
                    <Box id="fn" onClick={function(e) { e.preventDefault(); }} />
                </Box>
            );
        }
    "#;
    let payloads = compiled_payloads(tsx);
    assert_eq!(payloads.len(), 3, "{payloads:?}");
    assert_eq!(payloads[0], "event.stopPropagation();");
    assert_eq!(payloads[1], "event.stopPropagation();");
    assert_eq!(payloads[2], "event.preventDefault();");
}

#[test]
fn test_broadened_derive_eligibility_for_builtin_js_expressions() {
    let tsx = r#"
        export default function App() {
            const [items] = useState(["a", "b", "a"]);
            const [extra] = useState<Record<string, number>>({ x: 1 });
            return (
                <VStack id="root">
                    <Text id="set">{new Set(items).size}</Text>
                    <Text id="keys">{Object.keys(extra).length}</Text>
                    <Text id="typeof">{typeof extra === "function" ? "fn" : "obj"}</Text>
                </VStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("derive_builtins.tsx"),
        &mut sink,
        CompilerProfile::Parity,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(!sink.diagnostics().iter().any(|d| d.code == "AE1058"), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let module = readable_js(screen.script_module().to_str().unwrap());
    assert!(module.contains("new Set("), "{module}");
    assert!(module.contains("Object.keys("), "{module}");
    assert!(module.contains("typeof Aether.read(\"extra\") === \"function\""), "{module}");
}

#[test]
fn test_guarded_use_effect_timer_block_updater_switch_helper_and_to_string_radix() {
    let tsx = r##"
        function statusColor(code: number) {
            if (code < 0) return "#000000";
            switch (code) {
                case 0:
                    return "#10b981";
                case 1:
                    return "#f59e0b";
                default:
                    return "#ef4444";
            }
        }

        function Ring({ r, color }: { r: number; color: string }) {
            const dash = r * 2;
            return <circle cx="32" cy="32" r={r} stroke={color} strokeDasharray={`${dash} 100`} />;
        }

        export default function App() {
            const [isRunning, setIsRunning] = useState(false);
            const [step, setStep] = useState(0);
            const [hits, setHits] = useState(0);
            const timerRef = useRef<any>(null);
            const factor = 3;
            const getScaledStep = () => {
                switch (step) {
                    case 0:
                        return 0;
                    default:
                        return factor * (step + 1);
                }
            };

            useEffect(() => {
                if (!isRunning) {
                    if (timerRef.current) window.clearInterval(timerRef.current);
                    return;
                }
                timerRef.current = window.setInterval(() => {
                    setStep((prev) => {
                        const next = (prev + 1) % 8;
                        if (next === 0) {
                            setHits((h) => h + 1);
                        }
                        return next;
                    });
                }, 250);
                return () => {
                    if (timerRef.current) window.clearInterval(timerRef.current);
                };
            }, [isRunning]);

            return (
                <VStack id="root">
                    <Text id="hex">{(step * 16).toString(16)}</Text>
                    <Text id="dec">{hits.toString(10)}</Text>
                    <Text id="status" style={{ color: statusColor(step) }}>Status</Text>
                    <Text id="row">{getScaledStep()}</Text>
                    <svg width="64" height="64" viewBox="0 0 64 64">
                        <Ring r={20} color="#10b981" />
                    </svg>
                    <Button
                        id="clamp_inc"
                        onTap={() =>
                            setStep((prev) => {
                                if (prev >= 7) return prev;
                                return prev + 1;
                            })
                        }
                    >
                        Step
                    </Button>
                </VStack>
            );
        }
    "##;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_profile_scripting_and_trust(
        tsx,
        Path::new("sequencer.tsx"),
        &mut sink,
        CompilerProfile::Parity,
        false,
        false,
    )
    .unwrap_or_else(|_| {
        panic!("expected clean --no-script compilation, got: {:?}", sink.diagnostics())
    });
    assert!(
        !sink.diagnostics().iter().any(|d| d.severity == DiagnosticSeverity::Error),
        "unexpected error diagnostics: {:?}",
        sink.diagnostics()
    );
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    assert!(
        !screen.lifecycle_scopes().is_empty(),
        "expected lowered lifecycle_scopes timer commands"
    );
}

#[test]
fn test_display_grid_flex_wrap_and_shallow_array_element_mutation_lowering() {
    let tsx = r#"
        export default function GridBoard() {
            const [total] = useState(() => {
                const side = 3;
                return side * side;
            });
            const [cells, setCells] = useState([
                { id: 0, isRevealed: false },
                { id: 1, isRevealed: false },
            ]);
            const reveal = (idx: number) => {
                while (false) {}
                const next = [...cells];
                next[idx].isRevealed = true;
                setCells(next);
            };
            return (
                <div id="grid" style={{ width: 280, height: 280, display: 'grid', gap: 8 }}>
                    {cells.map((c, i) => (
                        <button key={i} id="cell" onClick={() => reveal(i)} style={{ width: 88, height: 88 }}>
                            {c.isRevealed ? String(total) : '?'}
                        </button>
                    ))}
                </div>
            );
        }
    "#;
    let (result, diagnostics) = compile_for_helpers(tsx, CompilerProfile::Parity);
    let pb = result.unwrap_or_else(|_| panic!("{diagnostics:?}"));
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(
        root.layout_style().display(),
        layout_rust_proto::CssDisplay::Flex,
        "display: 'grid' must lower to CssDisplay::Flex on native layout_style"
    );
    assert_eq!(
        root.layout_style().direction(),
        layout_rust_proto::StackDirection::Horizontal,
        "display: 'grid' must lower to StackDirection::Horizontal"
    );
    assert!(root.layout_style().flex_wrap(), "display: 'grid' must lower to flex_wrap = true");
    let module = &readable_js(screen.script_module().to_str().unwrap());
    assert!(
        module.contains("Object.assign({}, next[idx], { isRevealed: true })"),
        "expected shallow-copied array element property mutation to fold to Object.assign:\n{module}"
    );
}
