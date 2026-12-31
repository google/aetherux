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

#[test]
fn custom_hook_js_functions_hoist_once_per_instance_and_avoid_duplication() {
    let tsx = r#"
        function useCompose(tag: string) {
            const [text, setText] = useState("");
            function validate(raw: string) {
                while (false) {}
                return `[${tag}:VALIDATE_SENTINEL] ${raw.trim()}`;
            }
            const send = async (extra: string) => {
                while (false) {}
                const a = validate(text);
                const b = validate(extra);
                setText(`SEND_SENTINEL:${a}|${b}`);
            };
            const countdown = (n: number): number => {
                while (false) {}
                return n <= 0 ? 0 : countdown(n - 1);
            };
            const reset = () => setText("");
            return {
                text,
                send,
                countdown,
                reset,
                inlineAction: async () => {
                    while (false) {}
                    setText(`INLINE_SENTINEL:${tag}`);
                },
            };
        }
        export default function App() {
            const primary = useCompose("PRIMARY");
            const secondary = useCompose("SECONDARY");
            const triggerBoth = async () => {
                while (false) {}
                await primary.send("one");
                await primary.send("two");
                primary.countdown(3);
            };
            return (
                <VStack id="root">
                    <Text id="p_txt">{primary.text}</Text>
                    <Text id="s_txt">{secondary.text}</Text>
                    <Button id="p_send_1" onClick={primary.send}>P1</Button>
                    <Button id="p_send_2" onClick={primary.send}>P2</Button>
                    <Button id="p_send_3" onClick={() => primary.send("three")}>P3</Button>
                    <Button id="p_inline_1" onClick={primary.inlineAction}>PI1</Button>
                    <Button id="p_inline_2" onClick={primary.inlineAction}>PI2</Button>
                    <Button id="s_send_1" onClick={secondary.send}>S1</Button>
                    <Button id="s_send_2" onClick={secondary.send}>S2</Button>
                    <Button id="both_btn" onClick={triggerBoth}>Both</Button>
                    <Button id="p_reset" onClick={primary.reset}>Reset</Button>
                </VStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("hoist_hooks.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{}", sink.to_text()));
    let errors: Vec<_> = sink
        .diagnostics()
        .iter()
        .filter(|d| d.severity >= aether_web_ssr::DiagnosticSeverity::Error)
        .collect();
    assert!(errors.is_empty(), "unexpected errors:\n{}", sink.to_text());

    use aether_web_ssr::ProtoParse as _;
    let screen = aether_web_ssr::UIScreen::parse(&pb).expect("parse pb");
    let module = screen.script_module().to_str().unwrap();

    // Each hook instance's JS helper is emitted once in script_module (2 total: primary + secondary).
    assert_eq!(module.matches("VALIDATE_SENTINEL").count(), 2, "validate duplicated:\n{module}");
    assert_eq!(module.matches("SEND_SENTINEL").count(), 2, "send duplicated:\n{module}");
    assert_eq!(module.matches("INLINE_SENTINEL").count(), 1, "inlineAction duplicated:\n{module}");
    assert!(module.contains("__ae_hook_useCompose_0__send"), "{module}");
    assert!(module.contains("__ae_hook_useCompose_0__validate"), "{module}");
    assert!(module.contains("__ae_hook_useCompose_0__countdown"), "{module}");
    assert!(module.contains("__ae_hook_useCompose_0__inlineAction"), "{module}");
    assert!(module.contains("__ae_hook_useCompose_1__send"), "{module}");
    assert!(module.contains("__ae_hook_useCompose_1__validate"), "{module}");
    // Pure typed handler `reset` was never hoisted into script_module.
    assert!(!module.contains("__ae_hook_useCompose_0__reset"), "{module}");

    // Action payloads call the hoisted helper instead of duplicating the body.
    let root = screen.root();
    for idx in [2usize, 3, 4] {
        let payload = root
            .children()
            .get(idx)
            .unwrap()
            .actions()
            .get(0)
            .unwrap()
            .script_payload()
            .to_str()
            .unwrap();
        assert!(
            payload.contains("Aether.helpers.__ae_hook_useCompose_0__send"),
            "btn {idx} payload={payload}"
        );
        assert!(!payload.contains("SEND_SENTINEL"), "btn {idx} duplicated body: {payload}");
        assert!(!payload.contains("VALIDATE_SENTINEL"), "btn {idx} duplicated helper: {payload}");
    }
    for idx in [5usize, 6] {
        let payload = root
            .children()
            .get(idx)
            .unwrap()
            .actions()
            .get(0)
            .unwrap()
            .script_payload()
            .to_str()
            .unwrap();
        assert!(
            payload.contains("Aether.helpers.__ae_hook_useCompose_0__inlineAction"),
            "btn {idx} payload={payload}"
        );
        assert!(!payload.contains("INLINE_SENTINEL"), "btn {idx} duplicated body: {payload}");
    }
    for idx in [7usize, 8] {
        let payload = root
            .children()
            .get(idx)
            .unwrap()
            .actions()
            .get(0)
            .unwrap()
            .script_payload()
            .to_str()
            .unwrap();
        assert!(
            payload.contains("Aether.helpers.__ae_hook_useCompose_1__send"),
            "btn {idx} payload={payload}"
        );
    }
    // `both_btn` calls hoisted `triggerBoth`, which calls hoisted `send` and `countdown`.
    let both_payload = root
        .children()
        .get(9)
        .unwrap()
        .actions()
        .get(0)
        .unwrap()
        .script_payload()
        .to_str()
        .unwrap();
    assert!(!both_payload.contains("SEND_SENTINEL"), "{both_payload}");
    assert!(both_payload.contains("Aether.helpers.triggerBoth"), "{both_payload}");
    assert!(module.contains("await __ae_hook_useCompose_0__send(`one`)"), "{module}");
    assert!(module.contains("await __ae_hook_useCompose_0__send(`two`)"), "{module}");
    assert!(module.contains("__ae_hook_useCompose_0__countdown(3)"), "{module}");

    // Pure typed handler `p_reset` stays a typed SetState command on `useCompose_0__text`.
    let reset_act = root.children().get(10).unwrap().actions().get(0).unwrap();
    assert!(reset_act.script_payload().is_empty());
    let reset_cmd = reset_act.commands().get(0).unwrap();
    assert_eq!(reset_cmd.set_state_params().key().to_str().unwrap(), "useCompose_0__text");
    // Whole-object member folding in `triggerBoth` must not materialize the whole hook object.
    assert!(!module.contains("Aether.read(`useCompose_0__text`),send:"), "{module}");
}

#[test]
fn destructured_and_use_callback_custom_hook_fns_hoist_without_duplication() {
    let tsx = r#"
        function useDraft(prefix: string) {
            const [body, setBody] = useState("");
            const save = useCallback(async (note: string) => {
                while (false) {}
                setBody(`SAVE_SENTINEL:${prefix}:${note}:${body}`);
            }, [prefix, body]);
            return {
                body,
                setBody,
                save,
                clear: async () => {
                    while (false) {}
                    setBody(`CLEAR_SENTINEL:${prefix}`);
                },
            };
        }
        export default function App() {
            const { body, save, clear } = useDraft("A");
            const obj = useDraft("B");
            const runBoth = async () => {
                while (false) {}
                await save("x");
                await clear();
                obj.setBody("direct");
            };
            return (
                <VStack id="root">
                    <Text id="t1">{body}</Text>
                    <Button id="b1" onClick={save}>Save1</Button>
                    <Button id="b2" onClick={() => save("y")}>Save2</Button>
                    <Button id="b3" onClick={clear}>Clear1</Button>
                    <Button id="b4" onClick={clear}>Clear2</Button>
                    <Button id="b5" onClick={runBoth}>Run</Button>
                </VStack>
            );
        }
    "#;
    let pb = compile_str(tsx).expect("compiles");
    use aether_web_ssr::ProtoParse as _;
    let screen = aether_web_ssr::UIScreen::parse(&pb).expect("parse pb");
    let module = screen.script_module().to_str().unwrap();
    assert_eq!(module.matches("SAVE_SENTINEL").count(), 1, "{module}");
    assert_eq!(module.matches("CLEAR_SENTINEL").count(), 1, "{module}");
    assert!(module.contains("__ae_hook_useDraft_0__save"), "{module}");
    assert!(module.contains("__ae_hook_useDraft_0__clear"), "{module}");
    // `obj.save` / `obj.clear` were never called, so instance 1's JS helpers are not emitted.
    assert!(!module.contains("__ae_hook_useDraft_1__save"), "{module}");
    assert!(!module.contains("__ae_hook_useDraft_1__clear"), "{module}");
    // `obj.setBody("direct")` folds cleanly to a direct Aether.write.
    assert!(module.contains("Aether.write(`useDraft_1__body`,`direct`)"), "{module}");
}

#[test]
fn imported_custom_hook_hoisted_only_from_component_helper_pulls_module_deps() {
    let hooks_src = r#"
        function formatBadge(v: string) {
            return `[MOD_DEP_SENTINEL:${v}]`;
        }
        export function useImportedCompose() {
            const [val, setVal] = useState("");
            const commit = async (x: string) => {
                while (false) {}
                setVal(formatBadge(x));
            };
            return { val, commit };
        }
    "#;
    let page_tsx = r#"
        import { useImportedCompose } from "./hooks";
        export default function App() {
            const compose = useImportedCompose();
            const run = async () => {
                while (false) {}
                await compose.commit("ok");
            };
            return (
                <VStack id="root">
                    <Text id="t">{compose.val}</Text>
                    <Button id="go" onClick={run}>Go</Button>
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
    use aether_web_ssr::ProtoParse as _;
    let screen = aether_web_ssr::UIScreen::parse(&pb).expect("parse pb");
    let module = screen.script_module().to_str().unwrap();
    assert!(module.contains("__ae_hook_useImportedCompose_0__commit"), "{module}");
    assert!(module.contains("MOD_DEP_SENTINEL"), "imported private helper missing:\n{module}");
    // Hoisted hook function is declared before `run` to avoid TDZ.
    let hook_pos = module.find("__ae_hook_useImportedCompose_0__commit=").unwrap();
    let run_pos = module.find("const run=").unwrap();
    assert!(hook_pos < run_pos, "expected hoisted hook before run:\n{module}");
}

#[test]
fn pure_typed_custom_hook_handlers_keep_script_module_empty() {
    let tsx = r#"
        function useToggle() {
            const [open, setOpen] = useState(false);
            const toggle = () => setOpen(!open);
            const close = () => setOpen(false);
            return { open, toggle, close };
        }
        export default function App() {
            const sheet = useToggle();
            return (
                <VStack id="root">
                    <Button id="b1" onClick={sheet.toggle}>Toggle</Button>
                    <Button id="b2" onClick={sheet.close}>Close</Button>
                </VStack>
            );
        }
    "#;
    let pb = compile_str(tsx).expect("compiles");
    use aether_web_ssr::ProtoParse as _;
    let screen = aether_web_ssr::UIScreen::parse(&pb).expect("parse pb");
    assert!(
        screen.script_module().is_empty(),
        "pure typed hook must not emit script_module:\n{}",
        screen.script_module().to_str().unwrap()
    );
}

/// Minimal strict-mode Boa runtime harness for executing compiled
/// `UIScreen.script_module` and handler `script_payload`s against an in-memory
/// Aether store, fake timer queue, and fake `fetch`.
pub(super) struct StrictScriptVm {
    ctx: boa_engine::Context,
}

impl StrictScriptVm {
    pub(super) fn from_screen(screen: &aether_web_ssr::UIScreen) -> Self {
        let mut init_map = serde_json::Map::new();
        for (k, v) in screen.initial_state().iter() {
            init_map.insert(
                k.to_str().unwrap().to_owned(),
                aether_literal_json::literal_value_to_json(&v),
            );
        }
        let seed_json = serde_json::to_string(&serde_json::Value::Object(init_map)).unwrap();
        let prelude = format!(
            r#"
            (function () {{
              const g = globalThis;
              const store = JSON.parse({seed});
              let nextTimerId = 1;
              const timers = [];
              g.__ae_cleared = [];
              g.__ae_fetches = 0;
              g.setTimeout = function (fn, _ms) {{
                const id = nextTimerId++;
                timers.push({{ id, fn, cancelled: false }});
                return id;
              }};
              g.clearTimeout = function (id) {{
                g.__ae_cleared.push(id);
                for (let i = 0; i < timers.length; i++) {{
                  if (timers[i].id === id) timers[i].cancelled = true;
                }}
              }};
              g.__ae_flush_next_timer = function () {{
                while (timers.length > 0) {{
                  const t = timers.shift();
                  if (!t.cancelled) {{
                    t.fn();
                    return true;
                  }}
                }}
                return false;
              }};
              g.__ae_pending_timers = function () {{
                return timers.filter(t => !t.cancelled).length;
              }};
              g.fetch = function (_url) {{
                g.__ae_fetches++;
                return Promise.resolve({{ ok: true, json: () => Promise.resolve({{}}) }});
              }};
              g.console = {{ log() {{}}, warn() {{}}, error() {{}} }};
              g.Aether = {{
                helpers: {{}},
                read(k) {{ return store[k]; }},
                write(k, v) {{
                  if (typeof v === 'function') v = v(store[k]);
                  store[k] = v;
                  return v;
                }},
                ref() {{ return {{ current: null }}; }},
              }};
            }})();
            "#,
            seed = serde_json::to_string(&seed_json).unwrap()
        );
        let mut ctx = boa_engine::Context::default();
        ctx.eval(boa_engine::Source::from_bytes(&prelude)).expect("vm prelude");
        let module = screen.script_module().to_str().unwrap();
        if !module.is_empty() {
            let strict_module = format!("\"use strict\";\n{module}");
            ctx.eval(boa_engine::Source::from_bytes(&strict_module))
                .unwrap_or_else(|e| panic!("script_module failed in strict mode: {e}\n{module}"));
        }
        ctx.run_jobs().expect("module jobs");
        Self { ctx }
    }

    pub(super) fn run_handler(&mut self, payload: &str) {
        let code = format!(
            "(function(){{ \"use strict\"; const fn = new Function('event', '\"use strict\";\\n' + {}); fn({{}}); }})();",
            serde_json::to_string(payload).unwrap()
        );
        self.ctx
            .eval(boa_engine::Source::from_bytes(&code))
            .unwrap_or_else(|e| panic!("handler failed in strict mode: {e}\npayload:\n{payload}"));
        self.ctx.run_jobs().expect("handler jobs");
    }

    pub(super) fn flush_next_timer(&mut self) -> bool {
        let ran = self
            .ctx
            .eval(boa_engine::Source::from_bytes("globalThis.__ae_flush_next_timer()"))
            .expect("flush timer")
            .to_boolean();
        self.ctx.run_jobs().expect("timer jobs");
        ran
    }

    pub(super) fn read_json(&mut self, expr: &str) -> serde_json::Value {
        let raw = self
            .ctx
            .eval(boa_engine::Source::from_bytes(&format!("JSON.stringify({expr})")))
            .expect("eval expr")
            .to_string(&mut self.ctx)
            .expect("to_string")
            .to_std_string_escaped();
        serde_json::from_str(&raw).expect("parse json")
    }
}

#[test]
fn plain_handler_mutating_file_level_let_variable_counts_in_strict_mode() {
    let tsx = r#"
        let taps = 0;
        let bonus = 10;
        function bumpFromModule() {
            taps = taps + 1;
        }
        export default function Page() {
            const [n, setN] = useState(0);
            const [b, setB] = useState(0);
            return (
                <VStack id="root">
                    <Text id="t">{n}</Text>
                    <Text id="b">{b}</Text>
                    <Button id="tap" onClick={() => { taps = taps + 1; setN(taps); }}>Tap</Button>
                    <Button id="inc" onClick={() => { taps++; setN(taps); }}>Inc</Button>
                    <Button id="mod" onClick={() => { bumpFromModule(); setN(taps); }}>Mod</Button>
                    <Button id="destr" onClick={() => { ({ bonus } = { bonus: bonus + 5 }); setB(bonus); }}>Destr</Button>
                </VStack>
            );
        }
    "#;
    let pb = compile_str(tsx).expect("compiles");
    use aether_web_ssr::ProtoParse as _;
    let screen = aether_web_ssr::UIScreen::parse(&pb).expect("parse pb");
    let root = screen.root();
    let payload_of = |idx: usize| {
        let child =
            root.children().get(idx).unwrap_or_else(|| panic!("missing child {idx} in {root:?}"));
        child
            .actions()
            .get(0)
            .unwrap_or_else(|| panic!("child {idx} ({:?}) has no action in {root:?}", child.id()))
            .script_payload()
            .to_str()
            .unwrap()
            .to_owned()
    };

    let mut vm = StrictScriptVm::from_screen(&screen);
    let tap = payload_of(2);
    let inc = payload_of(3);
    let mod_btn = payload_of(4);
    let destr = payload_of(5);

    vm.run_handler(&tap);
    assert_eq!(vm.read_json("Aether.read('n')"), serde_json::json!(1));
    vm.run_handler(&tap);
    assert_eq!(vm.read_json("Aether.read('n')"), serde_json::json!(2));
    vm.run_handler(&tap);
    assert_eq!(vm.read_json("Aether.read('n')"), serde_json::json!(3));
    // Postfix ++ and module-helper mutation share the same live `let taps` binding.
    vm.run_handler(&inc);
    assert_eq!(vm.read_json("Aether.read('n')"), serde_json::json!(4));
    vm.run_handler(&mod_btn);
    assert_eq!(vm.read_json("Aether.read('n')"), serde_json::json!(5));
    // Object destructuring assignment updates `let bonus` live too.
    vm.run_handler(&destr);
    assert_eq!(vm.read_json("Aether.read('b')"), serde_json::json!(15));
}

#[test]
fn custom_hook_file_level_timer_cancels_earlier_timer_same_file_and_imported() {
    // 1. Same-file custom hook with file-level `let hideTimer`.
    let same_file_tsx = r#"
        let hideTimer: ReturnType<typeof setTimeout> | null = null;
        function useHide(setMessage: (m: string) => void) {
            const show = (m: string) => {
                if (hideTimer) clearTimeout(hideTimer);
                setMessage(m);
                hideTimer = setTimeout(() => setMessage(""), 5000);
            };
            return { show };
        }
        export default function Page() {
            const [message, setMessage] = useState("");
            const { show } = useHide(setMessage);
            return (
                <VStack id="root">
                    <Text id="msg">{message}</Text>
                    <Button id="b1" onClick={() => show("first")}>1</Button>
                    <Button id="b2" onClick={() => show("second")}>2</Button>
                </VStack>
            );
        }
    "#;
    let pb = compile_str(same_file_tsx).expect("compiles same-file");
    use aether_web_ssr::ProtoParse as _;
    let screen = aether_web_ssr::UIScreen::parse(&pb).expect("parse pb");
    assert!(
        !screen.script_module().to_str().unwrap().contains("helpers[`useHide`]"),
        "stripped hook must not emit dead publish:\n{}",
        screen.script_module().to_str().unwrap()
    );
    let root = screen.root();
    let b1 = root
        .children()
        .get(1)
        .unwrap()
        .actions()
        .get(0)
        .unwrap()
        .script_payload()
        .to_str()
        .unwrap()
        .to_owned();
    let b2 = root
        .children()
        .get(2)
        .unwrap()
        .actions()
        .get(0)
        .unwrap()
        .script_payload()
        .to_str()
        .unwrap()
        .to_owned();
    let mut vm = StrictScriptVm::from_screen(&screen);
    vm.run_handler(&b1);
    assert_eq!(vm.read_json("Aether.read('message')"), serde_json::json!("first"));
    assert_eq!(vm.read_json("globalThis.__ae_cleared"), serde_json::json!([]));
    vm.run_handler(&b2);
    assert_eq!(vm.read_json("Aether.read('message')"), serde_json::json!("second"));
    assert_eq!(vm.read_json("globalThis.__ae_cleared"), serde_json::json!([1]));
    assert!(vm.flush_next_timer());
    assert_eq!(vm.read_json("Aether.read('message')"), serde_json::json!(""));

    // 2. Imported custom hook with file-level `let hideTimer` + write-only `let lastAudit`.
    let hooks_src = r#"
        let hideTimer: ReturnType<typeof setTimeout> | null = null;
        let lastAudit: string | null = null;
        export function useHide(setMessage: (m: string) => void) {
            const show = (m: string) => {
                if (hideTimer) clearTimeout(hideTimer);
                lastAudit = m;
                setMessage(m);
                hideTimer = setTimeout(() => setMessage(""), 5000);
            };
            return { show };
        }
    "#;
    let page_tsx = r#"
        import { useHide } from "./hooks";
        export default function Page() {
            const [message, setMessage] = useState("");
            const { show } = useHide(setMessage);
            return (
                <VStack id="root">
                    <Text id="msg">{message}</Text>
                    <Button id="b1" onClick={() => show("imp1")}>1</Button>
                    <Button id="b2" onClick={() => show("imp2")}>2</Button>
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
    let pb2 = compile(
        Source::Text { text: page_tsx, path: Path::new("/app/index.tsx") },
        &resolver,
        &opts,
        &mut sink,
    )
    .unwrap_or_else(|_| panic!("{}", sink.to_text()));
    let screen2 = aether_web_ssr::UIScreen::parse(&pb2).expect("parse pb2");
    let root2 = screen2.root();
    let imp1 = root2
        .children()
        .get(1)
        .unwrap()
        .actions()
        .get(0)
        .unwrap()
        .script_payload()
        .to_str()
        .unwrap()
        .to_owned();
    let imp2 = root2
        .children()
        .get(2)
        .unwrap()
        .actions()
        .get(0)
        .unwrap()
        .script_payload()
        .to_str()
        .unwrap()
        .to_owned();
    let mut vm2 = StrictScriptVm::from_screen(&screen2);
    vm2.run_handler(&imp1);
    assert_eq!(vm2.read_json("Aether.read('message')"), serde_json::json!("imp1"));
    vm2.run_handler(&imp2);
    assert_eq!(vm2.read_json("Aether.read('message')"), serde_json::json!("imp2"));
    assert_eq!(vm2.read_json("globalThis.__ae_cleared"), serde_json::json!([1]));
    assert!(vm2.flush_next_timer());
    assert_eq!(vm2.read_json("Aether.read('message')"), serde_json::json!(""));
}

#[test]
fn custom_hook_mutual_and_self_recursion_and_mount_effect_run_in_strict_mode() {
    let tsx = r#"
        function usePoll() {
            const [n, setN] = useState(0);
            const run = async () => {
                await fetch("/api/x");
                const next = n + 1;
                setN(next);
                if (next < 3) schedule();
            };
            const schedule = () => {
                setTimeout(() => {
                    run();
                }, 1000);
            };
            return { n, schedule };
        }
        function useAutoSave() {
            const [saves, setSaves] = useState(0);
            const scheduleDraftAutoSave = (remaining: number) => {
                while (false) {}
                setSaves(saves + 1);
                if (remaining > 1) {
                    setTimeout(() => scheduleDraftAutoSave(remaining - 1), 100);
                }
            };
            return { saves, scheduleDraftAutoSave };
        }
        function useCounter(label: string) {
            const [count, setCount] = useState(0);
            const bump = (delta: number) => {
                while (false) {}
                setCount(count + delta);
            };
            return { count, bump };
        }
        export default function Page() {
            const poll = usePoll();
            const draft = useAutoSave();
            const c1 = useCounter("one");
            const c2 = useCounter("two");
            const bumpFromHelper = () => {
                while (false) {}
                c1.bump(10);
            };
            useEffect(() => {
                c2.bump(7);
            }, []);
            return (
                <VStack id="root">
                    <Text id="n">{poll.n}</Text>
                    <Text id="saves">{draft.saves}</Text>
                    <Text id="c1">{c1.count}</Text>
                    <Text id="c2">{c2.count}</Text>
                    <Button id="start_poll" onClick={poll.schedule}>Poll</Button>
                    <Button id="save_btn" onClick={() => draft.scheduleDraftAutoSave(3)}>Save</Button>
                    <Button id="helper_btn" onClick={bumpFromHelper}>Helper</Button>
                    <Button id="c1_a" onClick={() => c1.bump(1)}>C1a</Button>
                    <Button id="c1_b" onClick={() => c1.bump(2)}>C1b</Button>
                    <Button id="c1_c" onClick={() => c1.bump(3)}>C1c</Button>
                </VStack>
            );
        }
    "#;
    let pb = compile_str(tsx).expect("compiles");
    use aether_web_ssr::ProtoParse as _;
    let screen = aether_web_ssr::UIScreen::parse(&pb).expect("parse pb");
    let module = screen.script_module().to_str().unwrap();
    // No dead publish for stripped custom hooks.
    assert!(!module.contains("helpers[`usePoll`]"), "{module}");
    assert!(!module.contains("helpers[`useAutoSave`]"), "{module}");
    assert!(!module.contains("helpers[`useCounter`]"), "{module}");
    // c1.bump called from 3 handlers + bumpFromHelper appears only once in script_module.
    assert_eq!(module.matches("const __ae_hook_useCounter_0__bump=").count(), 1, "{module}");

    let root = screen.root();
    let payload_of = |idx: usize| {
        let child =
            root.children().get(idx).unwrap_or_else(|| panic!("missing child {idx} in {root:?}"));
        child
            .actions()
            .get(0)
            .unwrap_or_else(|| panic!("child {idx} ({:?}) has no action in {root:?}", child.id()))
            .script_payload()
            .to_str()
            .unwrap()
            .to_owned()
    };

    let mut vm = StrictScriptVm::from_screen(&screen);

    // 1. Mount effect calls c2.bump(7) cleanly without touching c1.
    let mount_script = screen
        .lifecycle_scopes()
        .iter()
        .flat_map(|s| s.on_mount().iter())
        .map(|a| a.script_payload().to_str().unwrap().to_owned())
        .find(|s| !s.is_empty())
        .expect("mount effect script");
    vm.run_handler(&mount_script);
    assert_eq!(vm.read_json("Aether.read('useCounter_1__count')"), serde_json::json!(7));
    assert_eq!(vm.read_json("Aether.read('useCounter_0__count')"), serde_json::json!(0));

    // 2. Component helper + 3 direct handlers share c1.bump and stay isolated from c2.
    vm.run_handler(&payload_of(6));
    vm.run_handler(&payload_of(7));
    vm.run_handler(&payload_of(8));
    vm.run_handler(&payload_of(9));
    assert_eq!(vm.read_json("Aether.read('useCounter_0__count')"), serde_json::json!(16));
    assert_eq!(vm.read_json("Aether.read('useCounter_1__count')"), serde_json::json!(7));

    // 3. Mutual recursion (`usePoll`: schedule -> setTimeout -> run -> fetch -> schedule) reaches n === 3.
    vm.run_handler(&payload_of(4));
    let mut poll_ticks = 0;
    while vm.flush_next_timer() {
        poll_ticks += 1;
        assert!(poll_ticks <= 10, "usePoll looped unexpectedly");
    }
    assert_eq!(vm.read_json("Aether.read('usePoll_0__n')"), serde_json::json!(3));
    assert_eq!(vm.read_json("globalThis.__ae_fetches"), serde_json::json!(3));

    // 4. Self-recursive `scheduleDraftAutoSave(3)` reaches 3 saves via timers.
    vm.run_handler(&payload_of(5));
    let mut save_ticks = 0;
    while vm.flush_next_timer() {
        save_ticks += 1;
        assert!(save_ticks <= 10, "scheduleDraftAutoSave looped unexpectedly");
    }
    assert_eq!(vm.read_json("Aether.read('useAutoSave_0__saves')"), serde_json::json!(3));
}

#[test]
fn imported_jsx_custom_hook_disambiguates_colliding_helpers_and_let_vars_in_strict_mode() {
    let hooks_src = r#"
        function formatBadge(x: string) {
            return `HOOK:${x}`;
        }
        let timer = 0;
        export function useWidget() {
            const [label, setLabel] = useState("");
            const [mountOut, setMountOut] = useState("");
            useEffect(() => {
                timer = timer + 1;
                setMountOut(formatBadge(`mount:${timer}`));
            }, []);
            const bump = (tag: string) => {
                while (false) {}
                timer = timer + 1;
                setLabel(formatBadge(`${tag}:${timer}`));
            };
            const inlineBtn = (
                <Button id="hook_jsx_btn" onClick={() => { timer = timer + 1; setLabel(formatBadge(`jsx:${timer}`)); }}>
                    InlineJSX
                </Button>
            );
            return { label, mountOut, bump, inlineBtn };
        }
    "#;
    let page_tsx = r#"
        import { useWidget } from "./hooks";
        function formatBadge(x: string) {
            return `ROUTE:${x}`;
        }
        let timer = 100;
        export default function App() {
            const [routeOut, setRouteOut] = useState("");
            const { label, mountOut, bump, inlineBtn } = useWidget();
            return (
                <VStack id="root">
                    <Text id="w_lbl">{label}</Text>
                    <Text id="w_mnt">{mountOut}</Text>
                    <Text id="r_out">{routeOut}</Text>
                    <Button id="route_btn" onClick={() => { timer = timer + 1; setRouteOut(formatBadge(`route:${timer}`)); }}>Route</Button>
                    <Button id="hook_fn_btn" onClick={() => bump("fn")}>HookFn</Button>
                    {inlineBtn}
                </VStack>
            );
        }
    "#;
    let files: HashMap<PathBuf, String> =
        [(PathBuf::from("/app/hooks.tsx"), hooks_src.to_owned())].into_iter().collect();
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
    use aether_web_ssr::ProtoParse as _;
    let screen = aether_web_ssr::UIScreen::parse(&pb).expect("parse pb");
    let module = screen.script_module().to_str().unwrap();
    assert!(module.contains("formatBadge$1"), "missing colliding helper rename:\n{module}");
    assert!(module.contains("timer$1"), "missing colliding let rename:\n{module}");

    let root = screen.root();
    let payload_of = |idx: usize| {
        let child =
            root.children().get(idx).unwrap_or_else(|| panic!("missing child {idx} in {root:?}"));
        child
            .actions()
            .get(0)
            .unwrap_or_else(|| panic!("child {idx} ({:?}) has no action in {root:?}", child.id()))
            .script_payload()
            .to_str()
            .unwrap()
            .to_owned()
    };
    let mount_script = screen
        .lifecycle_scopes()
        .iter()
        .flat_map(|s| s.on_mount().iter())
        .map(|a| a.script_payload().to_str().unwrap().to_owned())
        .find(|s| !s.is_empty())
        .expect("mount effect script");

    let mut vm = StrictScriptVm::from_screen(&screen);
    // Mount effect in JSX-containing imported hook hits hooks.tsx timer$1 (0 -> 1) and HOOK:.
    vm.run_handler(&mount_script);
    assert_eq!(
        vm.read_json("Aether.read('useWidget_0__mountOut')"),
        serde_json::json!("HOOK:mount:1")
    );

    // Route button hits App's timer (100 -> 101) and ROUTE:.
    vm.run_handler(&payload_of(3));
    assert_eq!(vm.read_json("Aether.read('routeOut')"), serde_json::json!("ROUTE:route:101"));

    // Hook hoisted fn continues hooks.tsx timer$1 (1 -> 2) and HOOK:.
    vm.run_handler(&payload_of(4));
    assert_eq!(vm.read_json("Aether.read('useWidget_0__label')"), serde_json::json!("HOOK:fn:2"));

    // Inline JSX handler returned by hook continues hooks.tsx timer$1 (2 -> 3) and HOOK:.
    vm.run_handler(&payload_of(5));
    assert_eq!(vm.read_json("Aether.read('useWidget_0__label')"), serde_json::json!("HOOK:jsx:3"));

    // Route timer remains isolated (101 -> 102).
    vm.run_handler(&payload_of(3));
    assert_eq!(vm.read_json("Aether.read('routeOut')"), serde_json::json!("ROUTE:route:102"));
}
