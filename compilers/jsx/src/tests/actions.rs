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

//! Handlers end to end: setters and navigation as native actions, comprehensions, the Aether and
//! web-standard device APIs lowering to the same commands, browser globals and DOM APIs
//! (`AE1001`-`AE1004`).
//!
//! Split out of `lib.rs`'s tests (Stage 2.2); a child of `crate::tests`, so
//! `use super::*` sees the crate root and the shared SSR helpers.
#![cfg(test)]

use super::*;

#[test]
fn setter_and_navigate_handlers_lower_to_native_actions() {
    let tsx = r#"
            import Aether, { useState, useStorage, navigate } from 'aether';
            export default function App() {
                const [count, setCount] = useState(10);
                const [user, setUser] = useStorage("alice");
                return (
                    <Box id="root">
                        <Button id="btn1" onTap={() => setCount(count + 1)}>Add</Button>
                        <Button id="btn2" onTap={() => setUser("bob")}>Set User</Button>
                        <Button id="btn3" onTap={() => Aether.navigate("/details")}>Go</Button>
                    </Box>
                );
            }
        "#;

    let pb_bytes = compile_str(tsx).expect("TSX UPB compile failed");
    assert!(!pb_bytes.is_empty());

    let screen = aether_web_ssr::parse_upb_screen_from_bytes(&pb_bytes)
        .expect("Failed to parse UIScreen from pure UPB wire bytes");

    assert_eq!(screen.root().children().len(), 3);
    let btn1 = screen.root().children().get(0).unwrap();
    assert_eq!(btn1.actions().len(), 1);
    let btn2 = screen.root().children().get(1).unwrap();
    assert_eq!(btn2.actions().len(), 1);
    let btn3 = screen.root().children().get(2).unwrap();
    assert_eq!(btn3.actions().len(), 1);
}

#[test]
fn test_diagnostic_detection_ae1001_to_ae1004() {
    use aether_web_ssr::DiagnosticSink;

    // 1. AE1001 - Syntax Error
    let tsx_syntax_err = r#"
            export default function Broken() {
                return <Box><Text>Unclosed
            }
        "#;
    let mut sink1 = DiagnosticSink::new();
    let res1 = compile_tsx_with_sink(tsx_syntax_err, Path::new("broken.tsx"), &mut sink1);
    assert!(res1.is_err());
    assert!(sink1.has_fatal);
    assert!(sink1.diagnostics.iter().any(|d| d.code == "AE1001"));

    // 2. AE1002 - Unsupported JSX API Hook
    let tsx_hook_err = r#"
            import { useLayoutEffect } from 'aether';
            export default function BadHook() {
                useLayoutEffect(() => {});
                return <Box><Text>Hello</Text></Box>;
            }
        "#;
    let mut sink2 = DiagnosticSink::new();
    let res2 = compile_tsx_with_sink(tsx_hook_err, Path::new("bad_hook.tsx"), &mut sink2);
    assert!(res2.is_err());
    assert!(sink2.diagnostics.iter().any(|d| d.code == "AE1002"));

    // 3. AE1003 - Forbidden Globals (indexedDB, WebSocket, Worker)
    let tsx_global_err = r#"
            export default function BadGlobal() {
                const db = indexedDB.open("mydb");
                const ws = new WebSocket("wss://example.com");
                const worker = new Worker("worker.js");
                return <Box><Text>Test</Text></Box>;
            }
        "#;
    let mut sink3 = DiagnosticSink::new();
    let res3 = compile_tsx_with_sink(tsx_global_err, Path::new("bad_global.tsx"), &mut sink3);
    assert!(res3.is_err());
    let codes: Vec<&str> = sink3.diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert!(codes.contains(&"AE1003"));

    // 4. AE1004 - Invalid / Forbidden Module Import
    let tsx_import_err = r#"
            import axios from 'axios';
            import lodash from 'lodash';
            export default function BadImport() {
                return <Box><Text>Hello</Text></Box>;
            }
        "#;
    let mut sink4 = DiagnosticSink::new();
    let res4 = compile_tsx_with_sink(tsx_import_err, Path::new("bad_import.tsx"), &mut sink4);
    assert!(res4.is_err());
    assert!(sink4.diagnostics.iter().any(|d| d.code == "AE1004"));
}

#[test]
fn test_direct_dom_api_detection_and_accumulation() {
    use aether_web_ssr::DiagnosticSink;

    let tsx_dom_errors = r#"
            export default function DomHeavyScreen() {
                const db = indexedDB.open("mydb");
                const ws = new WebSocket("wss://example.com");
                const worker = new Worker("worker.js");
                const obs = new MutationObserver(() => {});
                const res = new ResizeObserver(() => {});
                const sw = new ServiceWorker();
                const req = new XMLHttpRequest();
                const es = new EventSource("/events");
                return <Box><Text>Test</Text></Box>;
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let res = compile_tsx_with_sink(tsx_dom_errors, Path::new("dom_heavy.tsx"), &mut sink);
    assert!(res.is_err());
    assert!(sink.has_errors());

    // Verify accumulation: we should have 8 errors collected in a single pass
    assert_eq!(sink.diagnostics.len(), 8);
    for diag in &sink.diagnostics {
        assert_eq!(diag.code, "AE1003");
        assert_eq!(diag.title, "Forbidden Global Reference");
        assert!(diag.span.line > 0);
        assert!(diag.suggested_fix.is_some());
    }

    // Verify specific detected globals
    let messages: Vec<String> = sink.diagnostics.iter().map(|d| d.message.clone()).collect();
    assert!(messages.iter().any(|m| m.contains("'indexedDB'")));
    assert!(messages.iter().any(|m| m.contains("'WebSocket'")));
    assert!(messages.iter().any(|m| m.contains("'Worker'")));
    assert!(messages.iter().any(|m| m.contains("'MutationObserver'")));
    assert!(messages.iter().any(|m| m.contains("'ResizeObserver'")));
    assert!(messages.iter().any(|m| m.contains("'ServiceWorker'")));
    assert!(messages.iter().any(|m| m.contains("'XMLHttpRequest'")));
    assert!(messages.iter().any(|m| m.contains("'EventSource'")));
}

#[test]
fn aether_and_web_standard_device_apis_lower_to_the_same_commands() {
    let tsx = r#"
            export default function DeviceActionsScreen() {
                return (
                    <Box id="main">
                        <Button id="btn_qr" onTap={() => Aether.camera.scanQrCode()}>Scan QR</Button>
                        <Button id="btn_photo" onTap={() => Aether.camera.capturePhoto()}>Capture Photo</Button>
                        <Button id="btn_pick" onTap={() => Aether.camera.pickImage()}>Pick Image</Button>
                        <Button id="btn_haptic" onTap={() => Aether.haptics("success")}>Haptic</Button>
                        <Button id="btn_vibrate" onTap={() => navigator.vibrate(50)}>Vibrate</Button>
                        <Button id="btn_clip" onTap={() => Aether.clipboard.writeText("sample_token")}>Copy</Button>
                        <Button id="btn_nav_clip" onTap={() => navigator.clipboard.writeText("web_token")}>Nav Copy</Button>
                        <Button id="btn_share" onTap={() => Aether.share({ title: "Check this out", url: "https://example.com" })}>Share</Button>
                        <Button id="btn_dialog" onTap={() => Aether.dialog.show("Alert", "Operation succeeded")}>Show Dialog</Button>
                        <Button id="btn_nav" onTap={() => Aether.navigate("/dashboard")}>Go Dashboard</Button>
                        <Button id="btn_back" onTap={() => Aether.navigate(-1)}>Go Back</Button>
                        <form id="my_form" onSubmit={(e) => { e.preventDefault(); Aether.navigate("/checkout"); }}>
                            <Button id="btn_submit" type="submit">Submit Form</Button>
                        </form>
                    </Box>
                );
            }
        "#;

    let pb_bytes = compile_str(tsx).expect("Failed to compile Phase 1 TSX");
    assert!(!pb_bytes.is_empty());

    let screen = aether_web_ssr::parse_upb_screen_from_bytes(&pb_bytes)
        .expect("Failed to parse UIScreen from wire bytes");

    let root = screen.root();
    assert_eq!(root.children().len(), 12);

    // btn_qr -> camera.scanQrCode() -> CommandType::Camera
    let btn_qr = root.children().get(0).unwrap();
    assert_eq!(btn_qr.actions().len(), 1);
    let action_qr = btn_qr.actions().get(0).unwrap();
    assert_eq!(action_qr.commands().len(), 1);
    let cmd_qr = action_qr.commands().get(0).unwrap();
    assert_eq!(cmd_qr.r#type(), layout_rust_proto::CommandType::Camera);
    assert_eq!(cmd_qr.camera_params().action(), layout_rust_proto::camera_params::Action::ScanQr);

    // btn_photo -> camera.capturePhoto() -> CameraAction::CapturePhoto
    let btn_photo = root.children().get(1).unwrap();
    let cmd_photo = btn_photo.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd_photo.r#type(), layout_rust_proto::CommandType::Camera);
    assert_eq!(
        cmd_photo.camera_params().action(),
        layout_rust_proto::camera_params::Action::CapturePhoto
    );

    // btn_pick -> camera.pickImage() -> CameraAction::PickImage
    let btn_pick = root.children().get(2).unwrap();
    let cmd_pick = btn_pick.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd_pick.r#type(), layout_rust_proto::CommandType::Camera);
    assert_eq!(
        cmd_pick.camera_params().action(),
        layout_rust_proto::camera_params::Action::PickImage
    );

    // btn_haptic -> haptic("success") -> CommandType::Haptic
    let btn_haptic = root.children().get(3).unwrap();
    let cmd_haptic = btn_haptic.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd_haptic.r#type(), layout_rust_proto::CommandType::Haptic);
    assert_eq!(
        cmd_haptic.haptic_params().pattern(),
        layout_rust_proto::HapticPattern::NotificationSuccess
    );

    // btn_vibrate -> navigator.vibrate(50) -> CommandType::Haptic (duration_ms=50)
    let btn_vibrate = root.children().get(4).unwrap();
    let cmd_vibrate = btn_vibrate.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd_vibrate.r#type(), layout_rust_proto::CommandType::Haptic);
    assert_eq!(cmd_vibrate.haptic_params().duration_ms(), 50);

    // btn_clip -> clipboard.writeText("sample_token") -> CommandType::Clipboard
    let btn_clip = root.children().get(5).unwrap();
    let cmd_clip = btn_clip.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd_clip.r#type(), layout_rust_proto::CommandType::Clipboard);
    assert_eq!(
        cmd_clip.clipboard_params().action(),
        layout_rust_proto::clipboard_params::Action::Write
    );
    assert_eq!(cmd_clip.clipboard_params().text(), "sample_token");

    // btn_nav_clip -> navigator.clipboard.writeText("web_token")
    let btn_nav_clip = root.children().get(6).unwrap();
    let cmd_nav_clip = btn_nav_clip.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd_nav_clip.r#type(), layout_rust_proto::CommandType::Clipboard);
    assert_eq!(
        cmd_nav_clip.clipboard_params().action(),
        layout_rust_proto::clipboard_params::Action::Write
    );
    assert_eq!(cmd_nav_clip.clipboard_params().text(), "web_token");

    // btn_share -> share({ title: "...", url: "..." }) -> CommandType::Share
    let btn_share = root.children().get(7).unwrap();
    let cmd_share = btn_share.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd_share.r#type(), layout_rust_proto::CommandType::Share);
    assert_eq!(cmd_share.share_params().title(), "Check this out");
    assert_eq!(cmd_share.share_params().url(), "https://example.com");

    // btn_dialog -> dialog.show("Alert", "Operation succeeded") -> CommandType::Dialog
    let btn_dialog = root.children().get(8).unwrap();
    let cmd_dialog = btn_dialog.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd_dialog.r#type(), layout_rust_proto::CommandType::Dialog);
    assert_eq!(cmd_dialog.dialog_params().message().to_str().unwrap(), "Operation succeeded");

    // btn_nav -> navigate("/dashboard") -> CommandType::Navigate
    let btn_nav = root.children().get(9).unwrap();
    let cmd_nav = btn_nav.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd_nav.r#type(), layout_rust_proto::CommandType::Navigate);
    assert_eq!(cmd_nav.navigate_params().screen_id(), "/dashboard");

    // btn_back -> navigate(-1) -> CommandType::Navigate (history_delta=-1)
    let btn_back = root.children().get(10).unwrap();
    let cmd_back = btn_back.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd_back.r#type(), layout_rust_proto::CommandType::Navigate);
    assert_eq!(cmd_back.navigate_params().history_delta(), -1);
    assert_eq!(cmd_back.navigate_params().screen_id(), "");

    // my_form -> onSubmit with e.preventDefault() and navigate("/checkout")
    let my_form = root.children().get(11).unwrap();
    assert_eq!(my_form.actions().len(), 1);
    let form_action = my_form.actions().get(0).unwrap();
    assert_eq!(form_action.trigger(), "onSubmit");
    assert_eq!(form_action.commands().len(), 1);
    let form_cmd = form_action.commands().get(0).unwrap();
    assert_eq!(form_cmd.r#type(), layout_rust_proto::CommandType::Navigate);
    assert_eq!(form_cmd.navigate_params().screen_id(), "/checkout");
}

#[test]
fn test_browser_globals_and_dom_transcoding_canonical_suite() {
    let tsx = r#"
        import React, { useRef } from 'react';

        export default function App() {
            const inputRef = useRef();
            const videoRef = useRef();

            return (
                <Box id="root">
                    <Input ref={inputRef} id="main_input" />
                    <Video ref={videoRef} id="hero_video" />
                    <Button id="btn_focus" onClick={() => focus('main_input')}>Focus Direct</Button>
                    <Button id="btn_blur" onClick={() => blur('main_input')}>Blur Direct</Button>
                    <Button id="btn_select" onClick={() => select('main_input')}>Select Direct</Button>
                    <Button id="btn_ref_focus" onClick={() => inputRef.current?.focus()}>Focus Ref</Button>
                    <Button id="btn_scroll_into" onClick={() => scrollIntoView('hero_video')}>Scroll Into View</Button>
                    <Button id="btn_scroll_to" onClick={() => scrollTo('root', { x: 0, y: 300, smooth: true })}>Scroll To</Button>
                    <Button id="btn_play" onClick={() => media.play('hero_video')}>Play Video</Button>
                    <Button id="btn_pause" onClick={() => media.pause('hero_video')}>Pause Video</Button>
                    <Button id="btn_seek" onClick={() => media.seek('hero_video', 45)}>Seek Video</Button>
                    <Button id="btn_alert" onClick={() => alert('Warning!')}>Show Alert</Button>
                    <Button id="btn_confirm" onClick={() => confirm('Are you sure?')}>Show Confirm</Button>
                    <Button id="btn_class_toggle" onClick={() => classList.toggle('root', 'dark-mode')}>Toggle Class</Button>
                    <Button id="btn_title" onClick={() => { document.title = 'Updated Title'; }}>Set Title</Button>
                </Box>
            );
        }
        "#;

    let pb_bytes = compile_str(tsx).expect("Failed to compile TSX");
    let screen = aether_web_ssr::parse_upb_screen_from_bytes(&pb_bytes)
        .expect("Failed to parse UIScreen from wire bytes");
    let root = screen.root();
    let children = root.children();

    // btn_focus -> FocusNode
    let btn_focus = children.get(2).unwrap();
    let cmd_focus = btn_focus.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd_focus.r#type(), layout_rust_proto::CommandType::FocusNode);
    assert_eq!(cmd_focus.focus_node_params().target_node_id(), "main_input");
    assert_eq!(cmd_focus.focus_node_params().select_all(), false);

    // btn_blur -> BlurNode
    let btn_blur = children.get(3).unwrap();
    let cmd_blur = btn_blur.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd_blur.r#type(), layout_rust_proto::CommandType::BlurNode);
    assert_eq!(cmd_blur.blur_node_params().target_node_id(), "main_input");

    // btn_select -> FocusNode with select_all: true
    let btn_select = children.get(4).unwrap();
    let cmd_select = btn_select.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd_select.r#type(), layout_rust_proto::CommandType::FocusNode);
    assert_eq!(cmd_select.focus_node_params().target_node_id(), "main_input");
    assert_eq!(cmd_select.focus_node_params().select_all(), true);

    // btn_ref_focus -> FocusNode on inputRef ("main_input")
    let btn_ref_focus = children.get(5).unwrap();
    let cmd_ref_focus = btn_ref_focus.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd_ref_focus.r#type(), layout_rust_proto::CommandType::FocusNode);
    assert_eq!(cmd_ref_focus.focus_node_params().target_node_id(), "main_input");

    // btn_scroll_into -> ScrollIntoView
    let btn_scroll_into = children.get(6).unwrap();
    let cmd_scroll_into = btn_scroll_into.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd_scroll_into.r#type(), layout_rust_proto::CommandType::ScrollIntoView);
    assert_eq!(cmd_scroll_into.scroll_into_view_params().target_node_id(), "hero_video");

    // btn_scroll_to -> ScrollNode
    let btn_scroll_to = children.get(7).unwrap();
    let cmd_scroll_to = btn_scroll_to.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd_scroll_to.r#type(), layout_rust_proto::CommandType::ScrollNode);
    assert_eq!(cmd_scroll_to.scroll_node_params().target_node_id(), "root");
    assert_eq!(cmd_scroll_to.scroll_node_params().y(), 300.0);
    assert_eq!(cmd_scroll_to.scroll_node_params().animated(), true);

    // btn_play -> MediaControl (Play)
    let btn_play = children.get(8).unwrap();
    let cmd_play = btn_play.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd_play.r#type(), layout_rust_proto::CommandType::MediaControl);
    assert_eq!(cmd_play.media_control_params().target_node_id(), "hero_video");
    assert_eq!(cmd_play.media_control_params().command(), layout_rust_proto::MediaCommand::Play);

    // btn_pause -> MediaControl (Pause)
    let btn_pause = children.get(9).unwrap();
    let cmd_pause = btn_pause.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd_pause.r#type(), layout_rust_proto::CommandType::MediaControl);
    assert_eq!(cmd_pause.media_control_params().target_node_id(), "hero_video");
    assert_eq!(cmd_pause.media_control_params().command(), layout_rust_proto::MediaCommand::Pause);

    // btn_seek -> MediaControl (Seek)
    let btn_seek = children.get(10).unwrap();
    let cmd_seek = btn_seek.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd_seek.r#type(), layout_rust_proto::CommandType::MediaControl);
    assert_eq!(cmd_seek.media_control_params().target_node_id(), "hero_video");
    assert_eq!(cmd_seek.media_control_params().command(), layout_rust_proto::MediaCommand::Seek);
    assert_eq!(cmd_seek.media_control_params().seek_time_seconds(), 45.0);

    // btn_alert -> Dialog (Alert)
    let btn_alert = children.get(11).unwrap();
    let cmd_alert = btn_alert.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd_alert.r#type(), layout_rust_proto::CommandType::Dialog);
    assert_eq!(
        cmd_alert.dialog_params().dialog_type(),
        layout_rust_proto::dialog_params::DialogType::Alert
    );
    assert_eq!(cmd_alert.dialog_params().message().to_str().unwrap(), "Warning!");

    // btn_confirm -> Dialog (Confirm)
    let btn_confirm = children.get(12).unwrap();
    let cmd_confirm = btn_confirm.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd_confirm.r#type(), layout_rust_proto::CommandType::Dialog);
    assert_eq!(
        cmd_confirm.dialog_params().dialog_type(),
        layout_rust_proto::dialog_params::DialogType::Confirm
    );
    assert_eq!(cmd_confirm.dialog_params().message().to_str().unwrap(), "Are you sure?");

    // btn_class_toggle -> ToggleClass
    let btn_class_toggle = children.get(13).unwrap();
    let cmd_class_toggle = btn_class_toggle.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd_class_toggle.r#type(), layout_rust_proto::CommandType::ToggleClass);
    assert_eq!(cmd_class_toggle.toggle_class_params().target_node_id(), "root");
    assert_eq!(cmd_class_toggle.toggle_class_params().class_name(), "dark-mode");
    assert!(!cmd_class_toggle.toggle_class_params().has_toggle());

    // btn_title -> SetMetadata
    let btn_title = children.get(14).unwrap();
    let cmd_title = btn_title.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd_title.r#type(), layout_rust_proto::CommandType::SetMetadata);
    assert_eq!(cmd_title.set_metadata_params().title(), "Updated Title");
}

#[test]
fn test_jsx_native_actions_and_comprehensions() {
    use aether_web_ssr::CompilerProfile;

    let tsx = r#"
            export default function TodoApp() {
                const [todos, setTodos] = useState([]);
                const [targetId, setTargetId] = useState(1);
                const [enabled, setEnabled] = useState(true);

                return (
                    <Box id="app">
                        <Button id="btn_if_append" onClick={() => {
                            if (enabled) {
                                setTodos(prev => [...prev, { id: 2, text: "Buy milk" }]);
                            }
                        }}>
                            Add
                        </Button>
                        <Button id="btn_filter" onClick={() => {
                            setTodos(prev => prev.filter(t => t.id !== targetId));
                        }}>
                            Delete
                        </Button>
                        <Button id="btn_clear" onClick={() => {
                            setTodos([]);
                        }}>
                            Clear
                        </Button>
                    </Box>
                );
            }
        "#;
    let pb_bytes = lower::compile_tsx_to_protobuf_with_profile(tsx, CompilerProfile::Permissive)
        .expect("Compilation failed");
    let screen =
        aether_web_ssr::parse_upb_screen_from_bytes(&pb_bytes).expect("Failed to parse UIScreen");

    let root = screen.root();
    assert_eq!(root.id(), "app");

    // Each action carries exactly one encoding. All three handlers lower
    // whole to a SetState of `todos` with no script beside them.
    let btn_if =
        root.children().iter().find(|c| c.id() == "btn_if_append").expect("Missing btn_if_append");
    assert_eq!(btn_if.actions().len(), 1);
    let action_if = btn_if.actions().get(0).unwrap();
    assert!(action_if.script_payload().is_empty(), "{:?}", action_if.script_payload());
    assert_eq!(action_if.commands().len(), 1);
    let if_cmd = action_if.commands().get(0).unwrap();
    assert_eq!(if_cmd.r#type(), layout_rust_proto::CommandType::SetState);
    assert_eq!(if_cmd.set_state_params().key(), "todos");
    let if_expr = format!("{:?}", if_cmd.set_state_params().value_expr());
    assert!(if_expr.contains("enabled") && if_expr.contains("Buy milk"), "{if_expr}");

    let btn_filter =
        root.children().iter().find(|c| c.id() == "btn_filter").expect("Missing btn_filter");
    assert_eq!(btn_filter.actions().len(), 1);
    let action_filter = btn_filter.actions().get(0).unwrap();
    assert!(action_filter.script_payload().is_empty(), "{:?}", action_filter.script_payload());
    assert_eq!(action_filter.commands().len(), 1);
    let filter_cmd = action_filter.commands().get(0).unwrap();
    assert_eq!(filter_cmd.r#type(), layout_rust_proto::CommandType::SetState);
    assert_eq!(filter_cmd.set_state_params().key(), "todos");
    assert!(filter_cmd.set_state_params().has_value_expr(), "{filter_cmd:?}");
    let filter_expr = format!("{:?}", filter_cmd.set_state_params().value_expr());
    assert!(filter_expr.contains("targetId"), "{filter_expr}");

    let btn_clear =
        root.children().iter().find(|c| c.id() == "btn_clear").expect("Missing btn_clear");
    assert_eq!(btn_clear.actions().len(), 1);
    let action_clear = btn_clear.actions().get(0).unwrap();
    assert!(action_clear.script_payload().is_empty(), "{:?}", action_clear.script_payload());
    assert_eq!(action_clear.commands().len(), 1);
    let clear_cmd = action_clear.commands().get(0).unwrap();
    assert_eq!(clear_cmd.r#type(), layout_rust_proto::CommandType::SetState);
    assert_eq!(clear_cmd.set_state_params().key(), "todos");
}

#[test]
fn share_files_lower_static_and_dynamic_fields() {
    let tsx = r#"
        export default function App() {
            const [imgUrl, setImgUrl] = useState('/api/gmail/attachment?id=7');
            const [fileName, setFileName] = useState('photo.png');
            const [b64, setB64] = useState('data:image/png;base64,iVBORw==');
            return (
                <Box id="root">
                    <Button id="static_data" onTap={() => Aether.share({
                        title: 'Chart',
                        files: [
                            { filename: 'chart.png', data: 'data:image/png;base64,iVBORw==' },
                            { filename: 'note.txt', mimeType: 'text/plain', data: 'SGVsbG8=' },
                            { filename: 'empty_mime.png', mimeType: '', data: 'data:image/png;base64,iVBORw==' },
                        ],
                    })} />
                    <Button id="dyn_url" onTap={() => Aether.share({
                        title: 'Inline Image',
                        files: [{ filename: fileName, mimeType: 'image/png', url: imgUrl }],
                    })} />
                    <Button id="dyn_data" onTap={() => Aether.share({
                        files: [{ filename: 'snap.png', mimeType: 'image/png', data: b64 }],
                    })} />
                    <Button id="uint8_script" onTap={() => Aether.share({
                        files: [{ filename: 'a.bin', mimeType: 'application/octet-stream', data: new Uint8Array([1, 2, 3]) }],
                    })} />
                    <Text onTap={() => { setImgUrl(''); setFileName(''); setB64(''); }}>{imgUrl}</Text>
                </Box>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_and_profile(
        tsx,
        std::path::Path::new("share_files.tsx"),
        &mut sink,
        CompilerProfile::Parity,
    )
    .expect("compiles in parity profile");
    let screen = aether_web_ssr::parse_upb_screen_from_bytes(&pb).expect("parse");
    let root = screen.root();
    let cmd_of = |idx: usize| {
        let child = root.children().get(idx).unwrap();
        let action = child.actions().get(0)?;
        if !action.script_payload().is_empty() {
            return None;
        }
        action.commands().get(0)
    };

    let c0 = cmd_of(0).expect("static data files lower");
    assert_eq!(c0.r#type(), layout_rust_proto::CommandType::Share);
    let sp0 = c0.share_params();
    assert_eq!(sp0.files().len(), 3);
    let f0 = sp0.files().get(0).unwrap();
    assert_eq!(f0.filename().to_str().unwrap(), "chart.png");
    assert_eq!(f0.mime_type().to_str().unwrap(), "image/png");
    assert_eq!(f0.data(), &[0x89, 0x50, 0x4e, 0x47]);
    let f1 = sp0.files().get(1).unwrap();
    assert_eq!(f1.filename().to_str().unwrap(), "note.txt");
    assert_eq!(f1.mime_type().to_str().unwrap(), "text/plain");
    assert_eq!(f1.data(), b"Hello");
    let f2 = sp0.files().get(2).unwrap();
    assert_eq!(f2.filename().to_str().unwrap(), "empty_mime.png");
    assert_eq!(f2.mime_type().to_str().unwrap(), "image/png");
    assert_eq!(f2.data(), &[0x89, 0x50, 0x4e, 0x47]);

    let c1 = cmd_of(1).expect("dynamic url/filename lower");
    let sp1 = c1.share_params();
    assert_eq!(sp1.files().len(), 1);
    let f_dyn = sp1.files().get(0).unwrap();
    assert!(f_dyn.has_filename_expr());
    assert_eq!(f_dyn.mime_type().to_str().unwrap(), "image/png");
    assert!(f_dyn.has_url_expr());

    let c2 = cmd_of(2).expect("dynamic data string lowers to data_expr");
    let f_data = c2.share_params().files().get(0).unwrap();
    assert!(f_data.has_data_expr());

    // Non-scalar Uint8Array data emits AE2104 and falls back to the script tier.
    assert!(cmd_of(3).is_none());
    assert!(
        sink.diagnostics().iter().any(|d| d.code == "AE2104"),
        "expected AE2104 for Uint8Array fallback: {:?}",
        sink.diagnostics()
    );

    // Unknown field on a ShareFile emits AE2105 (compile error).
    let bad_tsx = r#"
        export default function App() {
            return (
                <Button id="bad_field" onTap={() => Aether.share({
                    files: [{ filename: 'a.png', mimeType: 'image/png', path: '/etc/passwd' } as any],
                })} />
            );
        }
    "#;
    let mut bad_sink = aether_web_ssr::DiagnosticSink::new();
    let res = compile_tsx_with_sink_and_profile(
        bad_tsx,
        std::path::Path::new("share_bad.tsx"),
        &mut bad_sink,
        CompilerProfile::Parity,
    );
    assert!(res.is_err(), "unknown ShareFile field must be an AE2105 error");
    assert!(
        bad_sink.diagnostics().iter().any(|d| {
            d.code == "AE2105" && d.message.contains("`path` is not a field of a share file")
        }),
        "expected AE2105 for unknown share file field: {:?}",
        bad_sink.diagnostics()
    );

    // Multi-byte UTF-8 invalid data string must emit AE2105 without panicking on slicing.
    let utf8_tsx = r#"
        export default function App() {
            return (
                <Button id="utf8_bad" onTap={() => Aether.share({
                    files: [{ filename: 'a.txt', data: 'ééé' }],
                })} />
            );
        }
    "#;
    let mut utf8_sink = aether_web_ssr::DiagnosticSink::new();
    let utf8_res = compile_tsx_with_sink_and_profile(
        utf8_tsx,
        std::path::Path::new("share_utf8.tsx"),
        &mut utf8_sink,
        CompilerProfile::Parity,
    );
    assert!(utf8_res.is_err(), "invalid multi-byte base64 must emit AE2105");
    assert!(
        utf8_sink.diagnostics().iter().any(|d| d.code == "AE2105"),
        "expected AE2105 for invalid multi-byte share data: {:?}",
        utf8_sink.diagnostics()
    );

    // Derived state referenced only inside share file expressions must be retained and
    // pre-mutation snapshotting must protect share file reads after state setters.
    let mut chain = String::from("            const d0 = count + 1;\n");
    for i in 1..=14 {
        chain.push_str(&format!(
            "            const d{i} = Math.max(0, d{prev} * 2 + 1);\n",
            prev = i - 1
        ));
    }
    let walker_tsx = format!(
        "export default function App() {{\n\
         \x20   const [count, setCount] = useState(1);\n\
         \x20   const [base, setBase] = useState('report');\n\
         {chain}\
         \x20   return (\n\
         \x20       <Box id=\"root\">\n\
         \x20           <Button id=\"share_derived_and_snap\" onTap={{() => {{\n\
         \x20               setCount(count + 1);\n\
         \x20               setBase('next');\n\
         \x20               Aether.share({{\n\
         \x20                   files: [{{ filename: `r_${{d14}}.pdf`, mimeType: 'application/pdf', url: `/api/${{base}}` }}],\n\
         \x20               }});\n\
         \x20           }}}} />\n\
         \x20       </Box>\n\
         \x20   );\n\
         }}\n"
    );
    let mut walker_sink = aether_web_ssr::DiagnosticSink::new();
    let walker_pb = compile_tsx_with_sink_and_profile(
        &walker_tsx,
        std::path::Path::new("share_walkers.tsx"),
        &mut walker_sink,
        CompilerProfile::Parity,
    )
    .expect("compiles derived + snapshot share files");
    let walker_screen = aether_web_ssr::parse_upb_screen_from_bytes(&walker_pb).expect("parse");
    assert!(
        !walker_screen.derived_bindings().is_empty(),
        "derived binding referenced only in share file expression must be retained"
    );
    let btn = walker_screen.root().children().get(0).unwrap();
    let action = btn.actions().get(0).unwrap();
    assert!(action.script_payload().is_empty(), "should stay on typed command tier");
    // Snapshot pass prepends `_ae_snap_*` SetState commands before mutations so `Share` sees the
    // pre-mutation values of `base` and `d14`.
    let snap_keys: Vec<String> = action
        .commands()
        .iter()
        .filter(|c| c.r#type() == layout_rust_proto::CommandType::SetState)
        .map(|c| c.set_state_params().key().to_str().unwrap_or("").to_owned())
        .collect();
    assert!(
        snap_keys.iter().any(|k| k.starts_with("_ae_snap_base")),
        "expected `_ae_snap_base*` before mutation in share files handler: {snap_keys:?}"
    );
    assert!(
        snap_keys.iter().any(|k| k.starts_with("_ae_snap___ae_derived_cel_")),
        "expected `_ae_snap___ae_derived_cel_*` before mutation in share files handler: {snap_keys:?}"
    );
    let has_share = action.commands().iter().any(|c| {
        c.r#type() == layout_rust_proto::CommandType::Share
            && c.share_params().files().len() == 1
            && c.share_params().files().get(0).unwrap().has_filename_expr()
            && c.share_params().files().get(0).unwrap().has_url_expr()
    });
    assert!(has_share, "expected Share command with filename_expr and url_expr");
}
