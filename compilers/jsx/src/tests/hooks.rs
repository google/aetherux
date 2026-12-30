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

//! Hooks end to end: `useRouter` and its aliases in components and helpers, `navigate`/`Link`,
//! `useRef` and focus.
//!
//! Split out of `lib.rs`'s tests (Stage 2.2); a child of `crate::tests`, so
//! `use super::*` sees the crate root and the shared SSR helpers.
#![cfg(test)]

use super::*;

#[test]
fn test_use_router_and_navigate_and_link() {
    let tsx = r#"
            import { useRouter, useNavigate, Link } from 'aetherux';
            export default function NavTest() {
                const router = useRouter();
                const navigate = useNavigate();
                return (
                    <main>
                        <Button id="btn_push" onClick={() => router.push('/details')}>Push</Button>
                        <Button id="btn_replace" onClick={() => router.replace('/home')}>Replace</Button>
                        <Button id="btn_back" onClick={() => router.back()}>Back</Button>
                        <Button id="btn_nav" onClick={() => Aether.navigate('/settings')}>Nav</Button>
                        <Button id="btn_nav_back" onClick={() => Aether.navigate(-1)}>Nav Back</Button>
                        <Link id="link_href" href="/checkout">Checkout</Link>
                        <Link id="link_to" to="/profile">Profile</Link>
                    </main>
                );
            }
        "#;

    let pb_bytes = compile_str(tsx).expect("Failed to compile TSX with useRouter/useNavigate/Link");
    let screen =
        aether_web_ssr::parse_upb_screen_from_bytes(&pb_bytes).expect("Failed to parse UIScreen");

    let root = screen.root();
    assert_eq!(root.children().len(), 7);

    // btn_push -> Navigate /details
    let btn_push = root.children().get(0).unwrap();
    assert_eq!(btn_push.actions().len(), 1);
    let cmd_push = btn_push.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd_push.navigate_params().screen_id().to_str().unwrap(), "/details");

    // btn_replace -> Navigate /home with replace: true
    let btn_replace = root.children().get(1).unwrap();
    let cmd_replace = btn_replace.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd_replace.navigate_params().screen_id().to_str().unwrap(), "/home");
    assert_eq!(cmd_replace.navigate_params().replace(), true);

    // btn_back -> Navigate router.back() -> history_delta: -1
    let btn_back = root.children().get(2).unwrap();
    let cmd_back = btn_back.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd_back.navigate_params().history_delta(), -1);
    assert_eq!(cmd_back.navigate_params().screen_id(), "");

    // btn_nav -> Navigate /settings
    let btn_nav = root.children().get(3).unwrap();
    let cmd_nav = btn_nav.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd_nav.navigate_params().screen_id().to_str().unwrap(), "/settings");

    // btn_nav_back -> Navigate navigate(-1) -> history_delta: -1
    let btn_nav_back = root.children().get(4).unwrap();
    let cmd_nav_back = btn_nav_back.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd_nav_back.navigate_params().history_delta(), -1);
    assert_eq!(cmd_nav_back.navigate_params().screen_id(), "");

    // link_href -> url: /checkout
    let link_href = root.children().get(5).unwrap();
    assert_eq!(link_href.url().to_str().unwrap(), "/checkout");

    // link_to -> url: /profile
    let link_to = root.children().get(6).unwrap();
    assert_eq!(link_to.url().to_str().unwrap(), "/profile");
}

#[test]
fn test_use_router_in_helper_function() {
    // Note what this fixture authors: `const router = useRouter();`, in the
    // user's own code. The prelude used to emit `const router = ...` into
    // the same scope, so the emitted module contained two `const router`
    // declarations -- a SyntaxError that this test previously asserted the
    // presence of. The prelude now installs the fallback on `g` instead,
    // and the user's declaration simply shadows it.
    let tsx = r#"
            import { useRouter } from 'aetherux';
            export default function HelperNav() {
                const router = useRouter();
                const handleLaunch = (url: string) => {
                    while (false) {}
                    router.push(url);
                };
                return (
                    <Button onClick={() => handleLaunch('/home')}>Go</Button>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Failed to compile TSX with router helper");
    let screen =
        aether_web_ssr::parse_upb_screen_from_bytes(&pb_bytes).expect("Failed to parse UIScreen");
    let script_mod = &readable_js(screen.script_module().to_str().unwrap());
    // `router` is an ordinary lexical binding again.
    //
    // This test has now asserted three different things, which is worth
    // recording because each step was a real bug fix. Originally the
    // prelude emitted an unconditional `const router`, so a fixture that
    // also wrote `const router = useRouter()` produced two declarations in
    // one scope -- a SyntaxError. Then the prelude installed `g.router`
    // instead, and the alias loop skipped the conventional spelling
    // because the global already held the right value. Now the global is
    // gone too, so the alias loop emits the binding explicitly. Exactly
    // one declaration, bound to the router object, with the author's own
    // declaration consumed during lowering.
    assert!(
        script_mod.contains("const router = __ae_router;"),
        "script_module must bind the `useRouter()` alias explicitly now \
             that no `g.router` global backs it:\n{}",
        script_mod
    );
    assert!(
        !script_mod.contains("g.router = __ae_router"),
        "The legacy `g.router` install is gone and must not come back; \
             `Aether.router` is the namespaced spelling.\n{}",
        script_mod
    );
    assert!(script_mod.contains("router.push(url)"), "script_module missing router.push in helper");
    assert_eq!(
        script_mod.matches("const router =").count(),
        1,
        "Exactly one `const router` -- the alias loop's. Two would mean \
             the author's own declaration survived lowering as well, which is \
             the duplicate-declaration SyntaxError this fixture exists to \
             catch.\n{}",
        script_mod
    );
}

#[test]
fn test_router_hook_aliases_bind_to_the_right_value() {
    // `useRouter()` returns the router object; `useNavigate()` returns a
    // function you call. The compiler used to record only the bound *name*,
    // not which hook produced it, so every alias was emitted as
    // `const X = __ae_router` -- and `goTo('/x')` threw "goTo is not a
    // function" at runtime.
    //
    // The bug hid behind the two conventional spellings: `const router =
    // useRouter()` and `const navigate = useNavigate()` are both skipped by
    // the prelude because `g.router` and `g.navigate` already hold the right
    // values. Only an unconventional alias exposed it, which is exactly what
    // this fixture uses.
    let tsx = r#"
            import { useRouter, useNavigate } from 'aetherux';
            export default function AliasNav() {
                const goTo = useNavigate();
                const nav = useRouter();
                const jump = (url: string) => {
                    while (false) {}
                    goTo(url);
                    nav.push(url);
                };
                return (
                    <Button onClick={() => jump('/home')}>Go</Button>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Failed to compile TSX with aliased router hooks");
    let screen =
        aether_web_ssr::parse_upb_screen_from_bytes(&pb_bytes).expect("Failed to parse UIScreen");
    let script_mod = &readable_js(screen.script_module().to_str().unwrap());

    assert!(
        script_mod.contains("const goTo = __ae_navigate;"),
        "A `useNavigate()` alias must bind to the navigate function, not \
             the router object -- otherwise calling it throws.\n{}",
        script_mod
    );
    assert!(
        script_mod.contains("const nav = __ae_router;"),
        "A `useRouter()` alias must bind to the router object.\n{}",
        script_mod
    );
    assert!(
        !script_mod.contains("const goTo = __ae_router;"),
        "Regression: the `useNavigate()` alias is bound to the router \
             object again.\n{}",
        script_mod
    );
}

#[test]
fn test_use_ref_and_focus_lowering() {
    let tsx = r#"
            import { useRef } from 'react';
            import { Button, Input, Box } from 'aetherux';

            export default function RefDemo() {
                const inputRef = useRef(null);
                return (
                    <Box>
                        <Input ref={inputRef} placeholder="Hello" />
                        <Button onClick={() => inputRef.current?.focus()}>Focus</Button>
                    </Box>
                );
            }
        "#;

    let pb_bytes = compile_str(tsx).expect("Failed to compile TSX with useRef");
    let screen =
        aether_web_ssr::parse_upb_screen_from_bytes(&pb_bytes).expect("Failed to parse UIScreen");

    let root = screen.root();
    assert_eq!(root.children().len(), 2);

    let input_node = root.children().get(0).unwrap();
    let button_node = root.children().get(1).unwrap();

    // The ref name resolves to the node id at compile time and must not
    // reach the wire.
    assert!(
        !input_node.html_passthrough().contains_key("ref")
            && !input_node.component_props().contains_key("ref")
    );

    // Verify node id is assigned
    let node_id = input_node.id().to_str().unwrap();
    assert!(!node_id.is_empty());

    // Verify button onClick lowered to focus command with node_id
    assert_eq!(button_node.actions().len(), 1);
    let cmd = button_node.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd.r#type(), layout_rust_proto::CommandType::FocusNode);
    assert_eq!(cmd.focus_node_params().target_node_id().to_str().unwrap(), node_id);

    // Verify HTML SSR rendering emits the resolved id
    let artifacts = ssr_artifacts(&pb_bytes, "/global");

    // The rendered markup carries only the id the focus command targets.
    // `ref` is not a DOM attribute and must not appear.
    let html = &artifacts.shell_root_html;
    assert!(html.contains(&format!("id=\"{}\"", node_id)), "HTML missing id: {}", html);
    assert!(!html.contains("ref=\"inputRef\""), "HTML leaked the ref name: {}", html);
}

/// Opacity and transform driven by one scroll-linked key also render as scroll-driven CSS
/// animations on the scroll view's named timeline (STATE_SEMANTICS.md §13), guarded by
/// `@supports (animation-timeline: scroll())`; a color stays the runtime's.
#[test]
fn scroll_linked_opacity_and_transform_render_scroll_driven_animations() {
    let tsx = r#"
        export default function Feed() {
            const y = useScrollOffset('feed');
            const p = useScrollProgress('feed');
            return (
                <VStack>
                    <Box style={{
                        opacity: Math.min(Math.max(1 - y / 200, 0), 1),
                        transform: `translateY(${-y / 2}px)`,
                    }}>
                        <Text>Header</Text>
                    </Box>
                    <Box style={{ backgroundColor: p > 0.5 ? 'red' : 'blue' }}><Text>Tint</Text></Box>
                    <ScrollView id="feed"><Text>Row</Text></ScrollView>
                </VStack>
            );
        }
    "#;
    let pb = compile_str(tsx).expect("compiles");
    let artifacts = ssr_artifacts(&pb, "/feed");
    let css = &artifacts.inlined_css;
    let html = &artifacts.shell_root_html;
    assert!(html.contains("scroll-timeline-name: --ae-sl-"), "{html}");
    assert!(html.contains("scroll-timeline-axis: block, block"), "{html}");
    assert!(css.contains("@supports (animation-timeline: scroll()){@keyframes ae-sl-"), "{css}");
    assert!(css.contains("{0%{opacity:1}100%{opacity:0}}"), "a clamped fade: {css}");
    assert!(css.contains("animation-range:0px 200px,0px 100000px"), "{css}");
    assert!(css.contains("translateY(-50000px)"), "an unbounded parallax: {css}");
    assert!(css.contains(":root{timeline-scope:--ae-sl-"), "{css}");
    assert!(!css.contains("background-color:red"), "a color stays the runtime's: {css}");
    assert!(html.contains("ae-slc-"), "the consumer takes the animation class: {html}");
}

#[test]
fn explicit_two_arg_use_storage_and_use_session_keys_lower_across_hooks_and_ssr() {
    let tsx = r#"
        const DENSITY_KEY = "gmail_density";
        function useDraft(draftKey: string) {
            const [text, setText] = useStorage(draftKey, "");
            const clear = () => setText("");
            return { text, setText, clear };
        }
        function useWizardStep() {
            return useSession("session.wizard_step", 1);
        }
        export default function App() {
            const [density, setDensity] = useStorage(DENSITY_KEY, "cozy");
            const [, setFlag] = useStorage("storage.feature_flag", false);
            const [legacy, setLegacy] = useStorage("alice");
            const [step, setStep] = useWizardStep();
            const compose = useDraft("compose_draft");
            const reply = useDraft("reply_draft");
            const logAll = () => {
                while (false) {}
                setDensity("compact");
                setStep(step + 1);
                compose.setText("hello");
                reply.setText("world");
            };
            return (
                <VStack id="root">
                    <Text id="density_txt">{density}</Text>
                    <Text id="legacy_txt">{legacy}</Text>
                    <Text id="step_txt">{step}</Text>
                    <Text id="compose_txt">{compose.text}</Text>
                    <Text id="reply_txt">{reply.text}</Text>
                    <Button id="density_btn" onClick={() => setDensity("compact")}>D</Button>
                    <Button id="flag_btn" onClick={() => setFlag(true)}>F</Button>
                    <Button id="legacy_btn" onClick={() => setLegacy("bob")}>L</Button>
                    <Button id="compose_clear" onClick={compose.clear}>CC</Button>
                    <Button id="reply_clear" onClick={reply.clear}>RC</Button>
                    <Button id="log_btn" onClick={logAll}>Log</Button>
                </VStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("storage_keys.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{}", sink.to_text()));
    let errors: Vec<_> = sink
        .diagnostics()
        .iter()
        .filter(|d| d.severity >= aether_web_ssr::DiagnosticSeverity::Error)
        .collect();
    assert!(errors.is_empty(), "unexpected errors:\n{}", sink.to_text());

    use aether_web_ssr::ProtoParse as _;
    let screen = aether_web_ssr::UIScreen::parse(&pb).expect("parse pb");
    let init = screen.initial_state();
    assert_eq!(
        init.get("storage.gmail_density").map(|v| v.string_value().to_str().unwrap()),
        Some("cozy")
    );
    assert!(init.get("storage.density").is_none(), "must use explicit key, not variable name");
    assert_eq!(init.get("storage.feature_flag").map(|v| v.bool_value()), Some(false));
    assert_eq!(
        init.get("storage.legacy").map(|v| v.string_value().to_str().unwrap()),
        Some("alice")
    );
    assert_eq!(init.get("session.wizard_step").map(|v| v.int_value()), Some(1));
    assert_eq!(
        init.get("storage.compose_draft").map(|v| v.string_value().to_str().unwrap()),
        Some("")
    );
    assert_eq!(
        init.get("storage.reply_draft").map(|v| v.string_value().to_str().unwrap()),
        Some("")
    );

    let root = screen.root();
    let set_key_of = |idx: usize| {
        root.children()
            .get(idx)
            .unwrap()
            .actions()
            .get(0)
            .unwrap()
            .commands()
            .get(0)
            .unwrap()
            .set_state_params()
            .key()
            .to_str()
            .unwrap()
            .to_string()
    };
    assert_eq!(set_key_of(5), "storage.gmail_density");
    assert_eq!(set_key_of(6), "storage.feature_flag");
    assert_eq!(set_key_of(7), "storage.legacy");
    // Two calls to `useDraft` must keep distinct per-instance explicit storage keys.
    assert_eq!(set_key_of(8), "storage.compose_draft");
    assert_eq!(set_key_of(9), "storage.reply_draft");

    let script = screen.script_module().to_str().unwrap();
    assert!(script.contains("storage.gmail_density"), "{script}");
    assert!(script.contains("session.wizard_step"), "{script}");
    assert!(script.contains("storage.compose_draft"), "{script}");
    assert!(script.contains("storage.reply_draft"), "{script}");

    let artifacts = ssr_artifacts(&pb, "/storage_keys");
    assert!(
        artifacts.shell_root_html.contains("cozy")
            && artifacts.route_scripts.page_js.contains("gmail_density"),
        "SSR output missing explicit storage key:\nhtml={}\njs={}",
        artifacts.shell_root_html,
        artifacts.route_scripts.page_js
    );
}

#[test]
fn invalid_explicit_use_storage_and_use_session_keys_emit_ae1111() {
    for (label, tsx) in [
        (
            "dotted",
            r#"export default function App() {
                const [v, setV] = useStorage("gmail.density", "cozy");
                return <Button onClick={() => setV("x")}>{v}</Button>;
            }"#,
        ),
        (
            "hyphen",
            r#"export default function App() {
                const [v, setV] = useSession("active-tab", "inbox");
                return <Button onClick={() => setV("x")}>{v}</Button>;
            }"#,
        ),
        (
            "empty",
            r#"export default function App() {
                const [v, setV] = useStorage("storage.", "cozy");
                return <Button onClick={() => setV("x")}>{v}</Button>;
            }"#,
        ),
        (
            "dynamic",
            r#"export default function App() {
                const [k] = useState("dyn");
                const [v, setV] = useStorage(k, "cozy");
                return <Button onClick={() => setV("x")}>{v}</Button>;
            }"#,
        ),
        (
            "non_string",
            r#"export default function App() {
                const [v, setV] = useStorage(123, "cozy");
                return <Button onClick={() => setV("x")}>{v}</Button>;
            }"#,
        ),
    ] {
        let mut sink = aether_web_ssr::DiagnosticSink::new();
        let _ = compile_tsx_with_sink(tsx, Path::new("bad_key.tsx"), &mut sink);
        assert!(
            sink.diagnostics().iter().any(|d| d.code == "AE1111"),
            "case `{label}` expected AE1111, got:\n{}",
            sink.to_text()
        );
    }
}

#[test]
fn unscoped_instance_state_key_warns_for_bare_aether_read_and_write() {
    let tsx = r#"
        function useCompose() {
            const [composeTo, setComposeTo] = useState("");
            return { composeTo, setComposeTo };
        }
        export default function App() {
            const { composeTo, setComposeTo } = useCompose();
            const [topLevel, setTopLevel] = useState("ok");
            const [saved, setSaved] = useStorage("saved_draft", "");
            const badScript = () => {
                while (false) {}
                const cur = Aether.read("composeTo");
                Aether.write("composeTo", cur || "a@b.com");
                // Valid reads/writes must not trigger AE1112:
                const top = Aether.read("topLevel");
                const persisted = Aether.read("storage.saved_draft");
                const sysTheme = Aether.read("sys.theme");
                const explicit = Aether.read("useCompose_0__composeTo");
                setTopLevel(top || persisted || sysTheme || explicit || "");
                setSaved("x");
            };
            return (
                <VStack id="root">
                    <Text id="t1">{composeTo}</Text>
                    <Text id="t2">{topLevel}</Text>
                    <Text id="t3">{saved}</Text>
                    <Button id="b1" onClick={badScript}>Inspect</Button>
                    <Button id="b2" onClick={() => setComposeTo("direct@example.com")}>Direct</Button>
                </VStack>
            );
        }
    "#;
    let mut sink = DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("unscoped_key.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{}", sink.to_text()));
    assert!(!pb.is_empty());
    let ae1112: Vec<_> = sink.diagnostics().iter().filter(|d| d.code == "AE1112").collect();
    assert_eq!(ae1112.len(), 2, "expected 2 AE1112 warnings, got:\n{}", sink.to_text());
    assert!(ae1112.iter().all(|d| d.severity == DiagnosticSeverity::Warning));
    assert!(ae1112.iter().all(|d| d.message.contains("useCompose_0__composeTo")));
}

#[test]
fn unscoped_instance_state_key_silent_when_top_level_key_or_normal_setters_used() {
    let tsx = r#"
        function usePanel() {
            const [open, setOpen] = useState(false);
            return { open, setOpen };
        }
        export default function App() {
            const [open, setTopOpen] = useState(false);
            const panel = usePanel();
            const inspect = () => {
                while (false) {}
                Aether.write("open", !Aether.read("open"));
            };
            return (
                <VStack id="root">
                    <Text id="t1">{open ? "1" : "0"}</Text>
                    <Text id="t2">{panel.open ? "1" : "0"}</Text>
                    <Button id="b1" onClick={inspect}>Toggle Top</Button>
                    <Button id="b2" onClick={() => { setTopOpen(true); panel.setOpen(true); }}>Both</Button>
                </VStack>
            );
        }
    "#;
    let mut sink = DiagnosticSink::new();
    let _ = compile_tsx_with_sink(tsx, Path::new("scoped_ok.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{}", sink.to_text()));
    assert!(
        !sink.diagnostics().iter().any(|d| d.code == "AE1112"),
        "unexpected AE1112:\n{}",
        sink.to_text()
    );
}

#[test]
fn unscoped_instance_state_key_warns_inside_imported_custom_hook() {
    let hooks_src = r#"
        export function useImportedCompose() {
            const [draftBody, setDraftBody] = useState("");
            const bad = () => {
                while (false) {}
                Aether.write("draftBody", "oops");
            };
            return { draftBody, setDraftBody, bad };
        }
    "#;
    let page_tsx = r#"
        import { useImportedCompose } from "./hooks";
        export default function App() {
            const { draftBody, bad } = useImportedCompose();
            return (
                <VStack id="root">
                    <Text id="t">{draftBody}</Text>
                    <Button id="b" onClick={bad}>Run</Button>
                </VStack>
            );
        }
    "#;
    let files: HashMap<PathBuf, String> =
        [(PathBuf::from("/app/hooks.ts"), hooks_src.to_owned())].into_iter().collect();
    let resolver = MemoryFileResolver::new(files);
    let opts = CompileOptions {
        profile: CompilerProfile::Parity,
        scripting: true,
        trust: Trust::Trusted,
        resolve_dir: Some(Path::new("/app")),
        initial_state: None,
        component_libraries: &[],
    };
    let mut sink = DiagnosticSink::new();
    let pb = compile(
        Source::Text { text: page_tsx, path: Path::new("/app/index.tsx") },
        &resolver,
        &opts,
        &mut sink,
    )
    .unwrap_or_else(|_| panic!("{}", sink.to_text()));
    assert!(!pb.is_empty());
    let ae1112: Vec<_> = sink.diagnostics().iter().filter(|d| d.code == "AE1112").collect();
    assert_eq!(ae1112.len(), 1, "expected 1 AE1112 warning, got:\n{}", sink.to_text());
    assert!(ae1112[0].message.contains("useImportedCompose_0__draftBody"), "{}", ae1112[0].message);
}
