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

//! Camera continuations (STATE_SEMANTICS.md §19): `.then` / `.catch` chains on camera calls
//! and `try { const x = await C; ... } catch (e) { ... }` lower to a `Camera` (or
//! `ServerAction`) command with `on_success` / `on_error` lists.
#![cfg(test)]

use super::commands::tiers_of;
use super::*;
use layout_rust_proto::{Command, CommandType};

fn compile_root(tsx: &str) -> UIScreen {
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("camera.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{}", sink.to_text()));
    UIScreen::parse(&pb).expect("parse")
}

fn typed(root: &layout_rust_proto::UINodeView<'_>, i: usize) -> Vec<Command> {
    let (cmds, script) = tiers_of(root, i);
    assert!(script.is_empty() && !cmds.is_empty(), "child {i}: script {script:?}, cmds {cmds:?}");
    cmds
}

fn scripted(root: &layout_rust_proto::UINodeView<'_>, i: usize) {
    let (cmds, script) = tiers_of(root, i);
    assert!(
        cmds.is_empty() && !script.is_empty(),
        "child {i}: expected the script tier, got {cmds:?}"
    );
}

fn types(cmds: protobuf::RepeatedView<'_, Command>) -> Vec<CommandType> {
    cmds.iter().map(|c| c.r#type()).collect()
}

/// A camera chain binds its first `.then` parameter to the command's `target_binding` and
/// its `.catch` error's message to the action's error key.
#[test]
fn camera_promise_chain_lowers_to_continuations() {
    let tsx = r#"
            export default function App() {
                const [code, setCode] = useState("");
                const [err, setErr] = useState("");
                return (
                    <Box id="root">
                        <Button id="chain" onTap={() => Aether.camera.scanQrCode().then((url) => setCode(url.trim())).catch((e) => setErr(e.message))}>a</Button>
                        <Button id="catch_only" onTap={() => Aether.camera.capturePhoto().catch(() => setErr("no camera"))}>b</Button>
                    </Box>
                );
            }
        "#;
    let screen = compile_root(tsx);
    let root = screen.root();

    let chain = typed(&root, 0);
    assert_eq!(chain.len(), 1, "{chain:?}");
    assert_eq!(chain[0].r#type(), CommandType::Camera);
    let cp = chain[0].camera_params();
    assert_eq!(cp.target_binding().to_str().unwrap(), "_ae_local_url");
    assert_eq!(cp.error_state_key().to_str().unwrap(), "__ae_action_error");
    assert_eq!(types(cp.on_success()), [CommandType::SetState]);
    let success = format!("{:?}", cp.on_success().get(0).unwrap().set_state_params().value_expr());
    assert!(success.contains("_ae_local_url"), "the result is read through the binding: {success}");
    assert_eq!(types(cp.on_error()), [CommandType::SetState]);
    let error = format!("{:?}", cp.on_error().get(0).unwrap().set_state_params().value_expr());
    assert!(error.contains("__ae_action_error"), "{error}");

    let catch_only = typed(&root, 1);
    let cp = catch_only[0].camera_params();
    assert!(cp.on_success().is_empty());
    assert_eq!(types(cp.on_error()), [CommandType::SetState]);
    assert!(cp.error_state_key().is_empty(), "the message is not read");
}

/// `try { const x = await C; ...rest } catch (e) { ... }` as the last statement of an async
/// handler: `rest` is `on_success`, the `catch` body `on_error`; a `const` before the `try`
/// that a continuation reads is copied when the handler runs.
#[test]
fn try_await_lowers_to_continuations() {
    let tsx = r#"
            export default function App() {
                const [code, setCode] = useState("");
                const [fallback, setFallback] = useState(false);
                const [n, setN] = useState(0);
                return (
                    <Box id="root">
                        <Button id="scan" onTap={async () => {
                            try {
                                const url = await Aether.camera.scanQrCode();
                                setCode(url.trim());
                                Aether.navigate("/open");
                            } catch (e) {
                                if (e?.message !== "Cancelled") setFallback(true);
                            }
                        }}>a</Button>
                        <Button id="before" onTap={async () => {
                            const before = n + 1;
                            try {
                                await Aether.dispatchAction("/api/save", {});
                                setN(before);
                            } catch {
                                setFallback(true);
                            }
                        }}>b</Button>
                    </Box>
                );
            }
        "#;
    let screen = compile_root(tsx);
    let root = screen.root();

    let scan = typed(&root, 0);
    assert_eq!(scan.len(), 1, "{scan:?}");
    let cp = scan[0].camera_params();
    assert_eq!(cp.target_binding().to_str().unwrap(), "_ae_local_url");
    assert_eq!(cp.error_state_key().to_str().unwrap(), "__ae_action_error");
    assert_eq!(types(cp.on_success()), [CommandType::SetState, CommandType::Navigate]);
    assert!(!cp.on_error().is_empty(), "{cp:?}");
    let on_error: Vec<Command> = cp.on_error().iter().map(|c| c.to_owned()).collect();
    assert!(crate::lower::snapshot::commands_mention(&on_error, "Cancelled"), "{on_error:?}");

    let before = typed(&root, 1);
    let top: Vec<CommandType> = before.iter().map(|c| c.r#type()).collect();
    assert_eq!(top, [CommandType::SetState, CommandType::ServerAction], "{before:?}");
    assert_eq!(before[0].set_state_params().key().to_str().unwrap(), "_ae_local_before");
    let sap = before[1].server_action_params();
    assert_eq!(types(sap.on_success()), [CommandType::SetState]);
    let on_success: Vec<Command> = sap.on_success().iter().map(|c| c.to_owned()).collect();
    assert!(crate::lower::snapshot::commands_mention(&on_success, "_ae_local_before"));
    assert_eq!(types(sap.on_error()), [CommandType::SetState]);
}

/// `try` / `catch` / `finally` (`lower/try_catch.rs`): the `finally` and the statements after
/// the `try` are copied into both continuations (into `on_error` only when there is a
/// `catch`), statements before the `await` run first, and a block without an `await` runs
/// inline with its `catch` dropped.
#[test]
fn try_catch_finally_lowers_onto_continuations() {
    let tsx = r#"
            export default function App() {
                const [code, setCode] = useState("");
                const [busy, setBusy] = useState(false);
                return (
                    <Box id="root">
                        <Button id="finally" onTap={async () => {
                            try {
                                setBusy(true);
                                const u = await Aether.camera.scanQrCode();
                                setCode(u);
                            } catch (e) {
                                setCode("");
                            } finally {
                                setBusy(false);
                            }
                            Aether.navigate("/done");
                        }}>a</Button>
                        <Button id="no_catch" onTap={async () => {
                            try { await Aether.dispatchAction("/api/save", {}); } finally { setBusy(false); }
                            setCode("saved");
                        }}>b</Button>
                        <Button id="sync" onTap={() => {
                            try { setCode("x"); } catch (e) { setCode("never"); } finally { setBusy(false); }
                            setCode("y");
                        }}>c</Button>
                    </Box>
                );
            }
        "#;
    let screen = compile_root(tsx);
    let root = screen.root();

    let a = typed(&root, 0);
    assert_eq!(
        a.iter().map(|c| c.r#type()).collect::<Vec<_>>(),
        [CommandType::SetState, CommandType::Camera],
        "{a:?}"
    );
    let cp = a[1].camera_params();
    assert_eq!(
        types(cp.on_success()),
        [CommandType::SetState, CommandType::SetState, CommandType::Navigate],
        "the block's rest, the finally, then what follows the try"
    );
    assert_eq!(
        types(cp.on_error()),
        [CommandType::SetState, CommandType::SetState, CommandType::Navigate],
        "the catch, the finally, then what follows the try"
    );

    let b = typed(&root, 1);
    assert_eq!(b.len(), 1, "{b:?}");
    let sap = b[0].server_action_params();
    assert_eq!(types(sap.on_success()), [CommandType::SetState, CommandType::SetState]);
    // No catch: a rejection runs the finally, then ends the handler.
    assert_eq!(types(sap.on_error()), [CommandType::SetState]);

    let c = typed(&root, 2);
    let keys: Vec<String> =
        c.iter().map(|cmd| cmd.set_state_params().key().to_str().unwrap().to_owned()).collect();
    assert_eq!(keys, ["code", "busy", "code"], "{c:?}");
}

/// Shapes the continuations cannot express keep the script tier: a `try` nested in a block
/// (what follows the block would run before its continuation), an unlowerable statement in
/// the continuation, two `await`s sharing one `catch`, and a `return` in the block.
#[test]
fn try_await_refusals_keep_the_script_tier() {
    let tsx = r#"
            export default function App() {
                const [code, setCode] = useState("");
                return (
                    <Box id="root">
                        <Button id="nested" onTap={async () => {
                            if (code === "") {
                                try { const u = await Aether.camera.scanQrCode(); setCode(u); } catch (e) { setCode(""); }
                            }
                        }}>c</Button>
                        <Button id="unlowerable" onTap={async () => {
                            try { const u = await Aether.camera.scanQrCode(); setCode(u.localeCompare("a")); } catch (e) { setCode(""); }
                        }}>d</Button>
                        <Button id="two_awaits" onTap={async () => {
                            try {
                                await Aether.dispatchAction("/api/a", {});
                                await Aether.dispatchAction("/api/b", {});
                            } catch (e) { setCode(""); }
                        }}>e</Button>
                        <Button id="returns" onTap={async () => {
                            try { const u = await Aether.camera.scanQrCode(); if (!u) return; setCode(u); } finally { setCode("done"); }
                        }}>f</Button>
                    </Box>
                );
            }
        "#;
    let screen = compile_root(tsx);
    let root = screen.root();
    for i in 0..4 {
        scripted(&root, i);
    }
}
