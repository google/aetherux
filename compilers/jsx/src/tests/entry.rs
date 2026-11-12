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

//! The entry points end to end: the C ABI round trip, `compile_str` bytes through the web SSR, the three profiles, a lean app with scripting off, the untrusted trust level's action budget.
//!
//! Split out of `lib.rs`'s tests (Stage 2.2); a child of `crate::tests`, so
//! `use super::*` sees the crate root and the shared SSR helpers.
#![cfg(test)]

use super::*;

#[test]
fn test_modern_ffi_roundtrip() {
    let tsx = r#"
            import Aether from 'aether';
            export default function App() {
                return (
                    <Box id="b1">
                        <Text id="t1">Hello FFI</Text>
                    </Box>
                );
            }
        "#;
    let c_tsx = CString::new(tsx).unwrap();
    let mut size = 0usize;
    unsafe {
        let pb_ptr = aether_transcode_tsx_to_protobuf(c_tsx.as_ptr(), &mut size);
        assert!(!pb_ptr.is_null());
        assert!(size > 0);
        aether_transcode_free_buffer(pb_ptr, size);

        let route = CString::new("/test").unwrap();
        let style = CString::new("/_aether/styles/aether.css").unwrap();
        let mut html_size = 0usize;
        let html_ptr = aether_transcode_tsx_to_html(
            c_tsx.as_ptr(),
            route.as_ptr(),
            style.as_ptr(),
            &mut html_size,
        );
        assert!(!html_ptr.is_null());
        assert!(html_size > 0);
        let html_str = CStr::from_ptr(html_ptr).to_string_lossy();
        assert!(html_str.contains("Hello FFI"));
        aether_transcode_free_string(html_ptr);
    }
}

#[test]
fn compile_str_bytes_parse_as_a_screen_and_render_through_ssr() {
    let tsx = r#"
            import Aether, { useState } from 'aether';
            export default function App() {
                const [count, setCount] = useState(0);
                return (
                    <Box id="root_box" style={{ padding: "16px", backgroundColor: "bg_card" }}>
                        <Text id="label" style={{ fontSize: "18px", color: "primary_text" }}>Counter Screen</Text>
                        <Button id="btn" onTap={() => setCount(count + 1)}>Increment</Button>
                    </Box>
                );
            }
        "#;

    let pb_bytes = compile_str(tsx).expect("TSX UPB compile failed");
    assert!(!pb_bytes.is_empty());

    let screen = aether_web_ssr::parse_upb_screen_from_bytes(&pb_bytes)
        .expect("Failed to parse UIScreen from pure UPB wire bytes");

    assert_eq!(screen.root().id(), "root_box");
    assert_eq!(screen.root().layout_style().padding().top().dp(), 16.0);
    assert_eq!(screen.root().layout_style().background_color().token_key(), "bg_card");
    assert_eq!(screen.root().children().len(), 2);

    let child0 = screen.root().children().get(0).expect("Missing child 0");
    assert_eq!(child0.id(), "label");
    assert_eq!(child0.text_value(), "Counter Screen");
    assert_eq!(child0.layout_style().text_style().font_size().dp(), 18.0);
    assert_eq!(child0.layout_style().text_style().color().token_key(), "primary_text");

    let child1 = screen.root().children().get(1).expect("Missing child 1");
    assert_eq!(child1.id(), "btn");
    assert_eq!(child1.actions().len(), 1);
    assert_eq!(child1.actions().get(0).unwrap().trigger(), "onTap");

    // Verify direct SSR transcoding from protobuf bytes
    let artifacts = ssr_artifacts(&pb_bytes, "/counter");

    assert!(artifacts.shell_root_html.contains("Counter Screen"));
    assert!(artifacts.shell_root_html.contains("Increment"));
}

#[test]
fn test_jsx_compiler_profile_strict_parity_permissive() {
    use aether_web_ssr::CompilerProfile;

    let div_tsx = r#"
            export default function App() {
                return <div id="d1">Hello</div>;
            }
        "#;
    assert!(
        lower::compile_tsx_to_protobuf_with_profile(div_tsx, CompilerProfile::Permissive).is_ok()
    );
    assert!(lower::compile_tsx_to_protobuf_with_profile(div_tsx, CompilerProfile::Parity).is_ok());
    assert!(lower::compile_tsx_to_protobuf_with_profile(div_tsx, CompilerProfile::Strict).is_ok());

    let unknown_tag_tsx = r#"
            export default function App() {
                return <unknown_widget id="u1">Hello</unknown_widget>;
            }
        "#;
    assert!(lower::compile_tsx_to_protobuf_with_profile(
        unknown_tag_tsx,
        CompilerProfile::Permissive
    )
    .is_ok());
    let err = lower::compile_tsx_to_protobuf_with_profile(unknown_tag_tsx, CompilerProfile::Strict)
        .unwrap_err();
    assert!(
        err.contains("warning[AE1019]")
            && err.contains("<unknown_widget> is not an Aether component; it was lowered to <Box>"),
        "Unexpected err: {}",
        err
    );

    let web_attr_tsx = r#"
            export default function App() {
                return <Box id="b1" popover="auto">Hello</Box>;
            }
        "#;
    assert!(lower::compile_tsx_to_protobuf_with_profile(web_attr_tsx, CompilerProfile::Permissive)
        .is_ok());
    let err2 = lower::compile_tsx_to_protobuf_with_profile(web_attr_tsx, CompilerProfile::Strict)
        .unwrap_err();
    assert!(
        err2.contains("warning[AE1020]")
            && err2
                .contains("Web-only attribute 'popover' on '<Box>' is ignored on mobile targets"),
        "Unexpected err: {}",
        err2
    );

    let event_prop_tsx = r#"
            export default function App() {
                return <Box id="b1" onclick={() => {}}>Hello</Box>;
            }
        "#;
    assert!(lower::compile_tsx_to_protobuf_with_profile(
        event_prop_tsx,
        CompilerProfile::Permissive
    )
    .is_ok());
    let err3 = lower::compile_tsx_to_protobuf_with_profile(event_prop_tsx, CompilerProfile::Strict)
        .unwrap_err();
    assert!(
        err3.contains("warning[AE1036]")
            && err3.contains(
                "Lowercase HTML event attribute 'onclick' was auto-converted to camelCase JSX prop"
            ),
        "Unexpected err: {}",
        err3
    );
}

#[test]
fn test_lean_apps_scripting_disabled_action_pruning_and_diagnostics() {
    use aether_web_ssr::{CompilerProfile, DiagnosticSink};

    let tsx = r#"
            export function helperFunc() {
                console.log("unlowered custom script");
            }

            export default function App() {
                return (
                    <Box id="root">
                        <Button id="btn1" onClick={() => { console.log("custom script"); }}>
                            Click Me
                        </Button>
                        <Button id="btn2" onClick={() => Aether.navigate("/dashboard")}>
                            Navigate
                        </Button>
                    </Box>
                );
            }
        "#;

    // 1. Scripting Enabled (Default)
    let pb_enabled = lower::compile_tsx_to_protobuf_with_profile_and_scripting(
        tsx,
        CompilerProfile::Parity,
        true,
    )
    .expect("Compilation with scripting enabled should succeed");
    let screen_enabled = aether_web_ssr::parse_upb_screen_from_bytes(&pb_enabled).unwrap();
    assert!(
        !screen_enabled.script_module().is_empty(),
        "script_module should be present when scripting is enabled"
    );
    let btn1_enabled = screen_enabled.root().children().get(0).unwrap();
    assert_eq!(
        btn1_enabled.actions().len(),
        1,
        "Script action should be present when scripting is enabled"
    );
    assert!(!btn1_enabled.actions().get(0).unwrap().script_payload().is_empty());

    // 2. Scripting Disabled (Lean App) in Permissive Profile
    let mut sink = DiagnosticSink::new();
    let pb_disabled_res = lower::compile_tsx_with_sink_profile_and_scripting(
        tsx,
        Path::new("test_lean.tsx"),
        &mut sink,
        CompilerProfile::Permissive,
        false,
    );
    assert!(
        pb_disabled_res.is_ok(),
        "Compilation in Permissive profile should succeed with AE2101/AE2102 errors"
    );
    let pb_disabled = pb_disabled_res.unwrap();
    let screen_disabled = aether_web_ssr::parse_upb_screen_from_bytes(&pb_disabled).unwrap();
    assert!(
        screen_disabled.script_module().is_empty(),
        "script_module must be omitted when scripting is disabled"
    );

    // Action pruning verification: btn1 had non-lowered JS script -> action pruned
    let btn1_disabled = screen_disabled.root().children().get(0).unwrap();
    assert_eq!(
        btn1_disabled.actions().len(),
        0,
        "btn1 action should be completely omitted (zero overhead)"
    );

    // Declarative AST command lowering verification: btn2 had navigate() -> action preserved
    let btn2_disabled = screen_disabled.root().children().get(1).unwrap();
    assert_eq!(
        btn2_disabled.actions().len(),
        1,
        "btn2 action should be preserved with declarative commands"
    );
    assert_eq!(btn2_disabled.actions().get(0).unwrap().commands().len(), 1);

    // Verify diagnostics AE2101 and AE2102
    assert!(
        sink.diagnostics().iter().any(|d| d.code == "AE2101"),
        "Expected AE2101 diagnostic for omitted action"
    );
    let ae2102 = sink
        .diagnostics()
        .iter()
        .find(|d| d.code == "AE2102")
        .expect("Expected AE2102 diagnostic for omitted helper");
    assert!(ae2102.span.line > 0, "AE2102 line should be resolved to source line > 0");
    assert!(ae2102.span.snippet.contains("helperFunc"), "AE2102 snippet should contain helperFunc");

    // In Parity and Strict profiles, AE2101/AE2102 (Error) aborts compilation
    let mut parity_sink = DiagnosticSink::new();
    let parity_res = lower::compile_tsx_with_sink_profile_and_scripting(
        tsx,
        Path::new("test_lean.tsx"),
        &mut parity_sink,
        CompilerProfile::Parity,
        false,
    );
    assert!(parity_res.is_err(), "Parity profile should abort on AE2101/AE2102 errors");

    let mut strict_sink = DiagnosticSink::new();
    let strict_res = lower::compile_tsx_with_sink_profile_and_scripting(
        tsx,
        Path::new("test_lean.tsx"),
        &mut strict_sink,
        CompilerProfile::Strict,
        false,
    );
    assert!(strict_res.is_err(), "Strict profile should abort on AE2101/AE2102 errors");
}

#[test]
fn test_untrusted_action_batch_limits() {
    let tsx_batch_exceeded = r#"
            import Aether, { useState } from 'aether';
            export default function App() {
                const [s1, setS1] = useState(0);
                return (
                    <Box id="app">
                        <Button id="btn" onClick={() => {
                            setS1(1);
                            setS1(2);
                            setS1(3);
                            setS1(4);
                            setS1(5);
                            setS1(6);
                            setS1(7);
                            setS1(8);
                            setS1(9);
                        }}>Batch</Button>
                    </Box>
                );
            }
        "#;
    // In untrusted Parity mode, AE1040 is an Error, so compilation aborts.
    let mut sink = DiagnosticSink::new();
    let res_untrusted = lower::compile_tsx_with_sink_profile_scripting_and_trust(
        tsx_batch_exceeded,
        Path::new("untrusted.tsx"),
        &mut sink,
        CompilerProfile::Parity,
        true,
        false,
    );
    assert!(
        res_untrusted.is_err(),
        "Untrusted route exceeding batch limit must abort in Parity mode"
    );
    let ae1040_diag = sink
        .diagnostics
        .iter()
        .find(|d| d.code == "AE1040")
        .expect("Expected AE1040 for untrusted route exceeding batch limit");
    assert_eq!(
        ae1040_diag.severity,
        aether_web_ssr::DiagnosticSeverity::Error,
        "AE1040 must remain an Error"
    );
    assert_eq!(ae1040_diag.span.snippet, "setS1(9);");
    assert!(
        ae1040_diag.message.contains("runs 9 commands")
            && ae1040_diag.message.contains("the handler was omitted"),
        "message names the total and says the whole handler went: {}",
        ae1040_diag.message
    );

    // Test 12-item batch: verify commands 9 through 12 are targeted in error span
    let tsx_batch_12 = r#"
            import Aether, { useState } from 'aether';
            export default function App() {
                const [s1, setS1] = useState(0);
                return (
                    <Box id="app">
                        <Button id="btn" onClick={() => {
                            setS1(1);
                            setS1(2);
                            setS1(3);
                            setS1(4);
                            setS1(5);
                            setS1(6);
                            setS1(7);
                            setS1(8);
                            setS1(9);
                            setS1(10);
                            setS1(11);
                            setS1(12);
                        }}>Batch 12</Button>
                    </Box>
                );
            }
        "#;
    let mut sink_12 = DiagnosticSink::new();
    let _ = lower::compile_tsx_with_sink_profile_scripting_and_trust(
        tsx_batch_12,
        Path::new("untrusted_12.tsx"),
        &mut sink_12,
        CompilerProfile::Parity,
        true,
        false,
    );
    let diag_12 = sink_12
        .diagnostics
        .iter()
        .find(|d| d.code == "AE1040")
        .expect("Expected AE1040 for 12 commands");
    assert!(diag_12.message.contains("runs 12 commands"), "{}", diag_12.message);
    assert!(
        diag_12.span.snippet.contains("setS1(9);") && diag_12.span.snippet.contains("setS1(12);")
    );

    // In untrusted Permissive mode (forgiving), compilation does not abort, but the action is omitted from AST!
    let mut sink_forgiving = DiagnosticSink::new();
    let res_forgiving = lower::compile_tsx_with_sink_profile_scripting_and_trust(
        tsx_batch_exceeded,
        Path::new("untrusted_forgiving.tsx"),
        &mut sink_forgiving,
        CompilerProfile::Permissive,
        true,
        false,
    );
    let pb_forgiving = res_forgiving.expect("Permissive mode should not abort on errors");
    let screen_forgiving =
        aether_web_ssr::parse_upb_screen_from_bytes(&pb_forgiving).unwrap();
    let btn_forgiving =
        screen_forgiving.root().children().iter().find(|c| c.id() == "btn").expect("Missing btn");
    assert!(btn_forgiving.actions().is_empty(), "SRE / Security requirement: action must be omitted entirely from AST rather than truncated");

    // In trusted mode, all 9 commands are retained in the AST without AE1040.
    let mut sink_trusted = DiagnosticSink::new();
    let res_trusted = lower::compile_tsx_with_sink_profile_scripting_and_trust(
        tsx_batch_exceeded,
        Path::new("trusted.tsx"),
        &mut sink_trusted,
        CompilerProfile::Parity,
        true,
        true,
    );
    let pb_trusted = res_trusted.expect("Trusted route should compile successfully");
    let screen_trusted = aether_web_ssr::parse_upb_screen_from_bytes(&pb_trusted).unwrap();
    let has_ae1040_trusted = sink_trusted.diagnostics.iter().any(|d| d.code == "AE1040");
    assert!(!has_ae1040_trusted, "Trusted route should not emit AE1040 for 9 commands");
    let btn_trusted =
        screen_trusted.root().children().iter().find(|c| c.id() == "btn").expect("Missing btn");
    assert_eq!(btn_trusted.actions().len(), 1);
    assert_eq!(btn_trusted.actions().get(0).unwrap().commands().len(), 9);
}
