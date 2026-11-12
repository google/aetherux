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

//! If-conversion of branches holding commands other than state writes into one
//! `COMMAND_TYPE_CONDITIONAL` (STATE_SEMANTICS.md §18): `if` / `else`, early `return` guards,
//! `switch`, guarded loop iterations, nesting, and the render-snapshot rules around them.
#![cfg(test)]

use super::commands::tiers_of;
use super::*;
use layout_rust_proto::{Command, CommandType};

fn compile_root(tsx: &str) -> UIScreen {
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("conditional.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{}", sink.to_text()));
    UIScreen::parse(&pb).expect("parse")
}

/// The typed commands of the root's `i`th child, which must have no script.
fn typed(root: &layout_rust_proto::UINodeView<'_>, i: usize) -> Vec<Command> {
    let (cmds, script) = tiers_of(root, i);
    assert!(script.is_empty() && !cmds.is_empty(), "child {i}: script {script:?}, cmds {cmds:?}");
    cmds
}

fn types(cmds: protobuf::RepeatedView<'_, Command>) -> Vec<CommandType> {
    cmds.iter().map(|c| c.r#type()).collect()
}

fn keys_written(cmds: protobuf::RepeatedView<'_, Command>) -> Vec<String> {
    cmds.iter()
        .filter(|c| c.r#type() == CommandType::SetState)
        .map(|c| c.set_state_params().key().to_str().unwrap().to_string())
        .collect()
}

/// Pure state branches keep the ternary merge; a branch with any other command makes the
/// whole `if` one conditional, both lists in program order, an absent `else` an empty list.
#[test]
fn effectful_branches_lower_to_one_conditional() {
    let tsx = r#"
            export default function App() {
                const [n, setN] = useState(0);
                const [msg, setMsg] = useState("");
                return (
                    <Box id="root">
                        <Button id="if_else" onTap={() => { if (n > 0) { setMsg(""); Aether.navigate("/next"); } else { setMsg("empty"); } }}>a</Button>
                        <Button id="pure" onTap={() => { if (n > 0) { setMsg("a"); } else { setMsg("b"); } }}>b</Button>
                        <Button id="one_arm" onTap={() => { if (n > 3) Aether.navigate("/far"); }}>c</Button>
                        <Button id="else_only" onTap={() => { if (n > 3) {} else { Aether.navigate("/near"); } }}>d</Button>
                    </Box>
                );
            }
        "#;
    let screen = compile_root(tsx);
    let root = screen.root();

    let if_else = typed(&root, 0);
    assert_eq!(if_else.len(), 1, "{if_else:?}");
    assert_eq!(if_else[0].r#type(), CommandType::Conditional);
    let cp = if_else[0].conditional_params();
    assert!(cp.has_condition());
    assert_eq!(types(cp.then_commands()), [CommandType::SetState, CommandType::Navigate]);
    assert_eq!(types(cp.else_commands()), [CommandType::SetState]);
    assert_eq!(keys_written(cp.else_commands()), ["msg"]);

    let pure = typed(&root, 1);
    assert_eq!(pure.len(), 1, "{pure:?}");
    assert_eq!(pure[0].r#type(), CommandType::SetState, "pure state keeps the ternary merge");

    let one_arm = typed(&root, 2);
    assert_eq!(one_arm.len(), 1, "{one_arm:?}");
    let cp = one_arm[0].conditional_params();
    assert_eq!(types(cp.then_commands()), [CommandType::Navigate]);
    assert!(cp.else_commands().is_empty());

    let else_only = typed(&root, 3);
    assert_eq!(else_only.len(), 1, "{else_only:?}");
    assert_eq!(else_only[0].r#type(), CommandType::Conditional);
    let cp = else_only[0].conditional_params();
    assert_eq!(
        types(cp.then_commands()).len() + types(cp.else_commands()).len(),
        1,
        "one navigate in exactly one branch: {cp:?}"
    );
}

/// The other places an `if` is converted: an early `return` guards what follows it, a
/// `switch` case, a loop iteration after a `break`, an `if` inside a `.then` callback, and an
/// `if` nested in a branch.
#[test]
fn guards_switches_loops_callbacks_and_nesting_lower_to_conditionals() {
    let tsx = r#"
            export default function App() {
                const [n, setN] = useState(0);
                const [msg, setMsg] = useState("");
                return (
                    <Box id="root">
                        <Button id="guarded" onTap={() => { if (!n) return; Aether.navigate("/next"); }}>a</Button>
                        <Button id="switch" onTap={() => { switch (msg) { case "a": Aether.navigate("/a"); break; default: setN(0); } }}>b</Button>
                        <Button id="loop" onTap={() => { for (const x of ["a", "b"]) { if (x === msg) { Aether.navigate("/" + x); break; } } }}>c</Button>
                        <Button id="then_if" onTap={() => Aether.dispatchAction("/api/x", {}).then(() => { if (n > 1) Aether.navigate("/y"); })}>d</Button>
                        <Button id="nested" onTap={() => { if (n > 0) { if (msg === "") { Aether.navigate("/empty"); } setN(0); } }}>e</Button>
                    </Box>
                );
            }
        "#;
    let screen = compile_root(tsx);
    let root = screen.root();

    let guarded = typed(&root, 0);
    assert_eq!(guarded.len(), 1, "{guarded:?}");
    let cp = guarded[0].conditional_params();
    assert_eq!(types(cp.then_commands()), [CommandType::Navigate]);
    assert!(cp.else_commands().is_empty());

    let switch = typed(&root, 1);
    let has_conditional =
        |cmds: &[Command]| cmds.iter().any(|c| c.r#type() == CommandType::Conditional);
    assert!(has_conditional(&switch), "{switch:?}");

    let looped = typed(&root, 2);
    assert_eq!(
        looped.iter().filter(|c| c.r#type() == CommandType::Conditional).count(),
        2,
        "one conditional per iteration: {looped:?}"
    );

    let then_if = typed(&root, 3);
    assert_eq!(then_if.len(), 1, "{then_if:?}");
    let on_success = then_if[0].server_action_params().on_success();
    assert_eq!(types(on_success), [CommandType::Conditional]);

    let nested = typed(&root, 4);
    assert_eq!(nested.len(), 1, "{nested:?}");
    let outer = nested[0].conditional_params();
    assert_eq!(types(outer.then_commands()), [CommandType::Conditional, CommandType::SetState]);
    let inner = outer.then_commands().get(0).unwrap();
    assert_eq!(types(inner.conditional_params().then_commands()), [CommandType::Navigate]);
}

/// The condition is read once, before either branch; a branch writing the key the condition
/// reads is no hazard. A read after the conditional of a key either branch wrote sees the
/// render's value through a snapshot, as after any setter call.
#[test]
fn conditional_reads_follow_the_render_snapshot_rules() {
    let tsx = r#"
            export default function App() {
                const [n, setN] = useState(0);
                const [msg, setMsg] = useState("");
                return (
                    <Box id="root">
                        <Button id="guard_write" onTap={() => { if (n > 0) { setN(0); Aether.navigate("/reset"); } }}>a</Button>
                        <Button id="read_after" onTap={() => { if (n > 0) { setN(5); Aether.navigate("/x"); } setMsg("n=" + n); }}>b</Button>
                    </Box>
                );
            }
        "#;
    let screen = compile_root(tsx);
    let root = screen.root();

    let guard_write = typed(&root, 0);
    assert_eq!(guard_write.len(), 1, "no snapshot needed: {guard_write:?}");
    assert_eq!(guard_write[0].r#type(), CommandType::Conditional);

    let read_after = typed(&root, 1);
    let top: Vec<CommandType> = read_after.iter().map(|c| c.r#type()).collect();
    assert_eq!(
        top,
        [CommandType::SetState, CommandType::Conditional, CommandType::SetState],
        "{read_after:?}"
    );
    assert_eq!(read_after[0].set_state_params().key().to_str().unwrap(), "_ae_snap_n");
    assert!(
        format!("{:?}", read_after[2].set_state_params().value_expr()).contains("_ae_snap_n"),
        "the read after the conditional names the snapshot: {read_after:?}"
    );
}
