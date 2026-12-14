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

//! Typed native commands and handler encodings: the command forms, their option objects and
//! refusals (`AE2104`/`AE2105`), the batch budget, and the one-encoding rule of an `Action`.
//!
//! Split out of `lower/tests.rs` (Stage 2.2); a child of that module, so
//! `use super::*` sees the compiler's private items and the shared helpers.
#![cfg(test)]

use super::*;

/// A handler with nothing in it is a no-op in React; here it produces
/// no Action at all (an Action with neither commands nor a script is
/// malformed on every client) and no diagnostic, since there is nothing
/// for the author to fix. It used to ship an Action with an empty
/// `script_payload`.
#[test]
fn empty_handlers_produce_no_action() {
    let tsx = r#"
            export default function App() {
                const [n, setN] = useState(0);
                return (
                    <Box id="root">
                        <Button id="arrow" onTap={() => {}}>a</Button>
                        <Button id="function" onTap={function () {}}>b</Button>
                        <Box id="gesture" onLongPress={() => {}} onDoubleTap={() => { /* later */ }} />
                        <Button id="real" onTap={() => setN(n + 1)}>c</Button>
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("empty.tsx"), &mut sink).expect("compiles");
    assert!(sink.diagnostics().is_empty(), "{}", sink.to_text());
    let screen = UIScreen::parse(&pb).expect("parse");
    let root = screen.root();
    for i in 0..3 {
        let node = root.children().get(i).unwrap();
        assert!(node.actions().is_empty(), "{}: {:?}", node.id().to_str().unwrap(), node.actions());
    }
    let gesture = root.children().get(2).unwrap();
    assert!(
        gesture.gesture().on_long_press().is_empty()
            && gesture.gesture().on_double_tap().is_empty()
    );
    let real = root.children().get(3).unwrap();
    assert_eq!(real.actions().len(), 1);
    assert_eq!(real.actions().get(0).unwrap().commands().len(), 1);
}

#[test]
fn test_set_theme_transcoding() {
    let tsx = r#"
            import { useTheme } from 'react-native';

            export default function ThemeToggleDemo() {
                const { theme, setTheme } = useTheme();

                return (
                    <Box id="root">
                        <Button id="btnDark" onClick={() => setTheme('dark')}>Dark Mode</Button>
                        <Button id="btnLight" onClick={() => setTheme('light')}>Light Mode</Button>
                    </Box>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 2);

    // btnDark: check action
    let btn_dark = root.children().get(0).unwrap();
    assert_eq!(btn_dark.actions().len(), 1);
    let act0 = btn_dark.actions().get(0).unwrap();
    assert_eq!(act0.commands().len(), 1);
    let cmd0 = act0.commands().get(0).unwrap();
    assert_eq!(cmd0.r#type(), layout_rust_proto::CommandType::SetState);
    let p0 = cmd0.set_state_params();
    assert_eq!(p0.key().to_str().unwrap(), "sys.theme");
    assert_eq!(p0.value().string_value().to_str().unwrap(), "dark");

    // btnLight: check action
    let btn_light = root.children().get(1).unwrap();
    assert_eq!(btn_light.actions().len(), 1);
    let act1 = btn_light.actions().get(0).unwrap();
    assert_eq!(act1.commands().len(), 1);
    let cmd1 = act1.commands().get(0).unwrap();
    assert_eq!(cmd1.r#type(), layout_rust_proto::CommandType::SetState);
    let p1 = cmd1.set_state_params();
    assert_eq!(p1.key().to_str().unwrap(), "sys.theme");
    assert_eq!(p1.value().string_value().to_str().unwrap(), "light");
}

/// The untrusted cap is per trigger and counts what the trigger runs
/// through every combinator. A `parallel` of five stores plus a `delayed`
/// batch of four is nine, over the cap of eight, although no single list
/// is longer than five -- which is all a runtime's per-list truncation
/// would see. A server action counts itself and its callbacks. A `batch`
/// of exactly eight is fine: combinators are not counted and the cap is
/// inclusive. Trusted, nothing is limited.
#[test]
fn untrusted_cap_counts_commands_through_nested_combinators() {
    let tsx = r#"
            import Aether, { useState } from 'aether';
            export default function App() {
                const [s, setS] = useState(0);
                return (
                    <Box id="app">
                        <Button id="nested" onClick={() => {
                            Aether.parallel(
                                () => { setS(1); setS(2); setS(3); setS(4); setS(5); },
                                () => Aether.delayed(100, () => { setS(6); setS(7); setS(8); setS(9); })
                            );
                        }}>Nine</Button>
                        <Button id="server" onClick={() => Aether.serverAction('/api/save', {}, {
                            onSuccess: () => { setS(1); setS(2); setS(3); setS(4); setS(5); },
                            onError: () => { setS(6); setS(7); setS(8); },
                        })}>Nine via callbacks</Button>
                        <Button id="eight" onClick={() => Aether.batch(() => {
                            setS(1); setS(2); setS(3); setS(4); setS(5); setS(6); setS(7); setS(8);
                        })}>Eight</Button>
                    </Box>
                );
            }
        "#;
    let compile = |trusted: bool| {
        let mut sink = DiagnosticSink::new();
        let bytes = compile_tsx_with_sink_profile_scripting_and_trust(
            tsx,
            Path::new("nested_cap.tsx"),
            &mut sink,
            CompilerProfile::Permissive,
            false,
            trusted,
        )
        .expect("permissive compiles through errors");
        (UIScreen::parse(&bytes).expect("parse UIScreen"), sink)
    };

    let (screen, sink) = compile(false);
    let root = screen.root();
    assert!(
        root.children().get(0).unwrap().actions().is_empty(),
        "the nested over-cap handler is omitted whole"
    );
    assert!(
        root.children().get(1).unwrap().actions().is_empty(),
        "callbacks count towards the server action's trigger"
    );
    let eight = root.children().get(2).unwrap();
    assert_eq!(eight.actions().len(), 1);
    let cmds = eight.actions().get(0).unwrap().commands();
    assert_eq!(cmds.len(), 1);
    assert_eq!(cmds.get(0).unwrap().batch_params().commands().len(), 8);
    let ae1040: Vec<_> = sink.diagnostics().iter().filter(|d| d.code == "AE1040").collect();
    assert_eq!(ae1040.len(), 2, "{}", sink.to_text());
    for d in &ae1040 {
        assert_eq!(d.severity, aether_web_ssr::DiagnosticSeverity::Error);
        assert!(d.message.contains("'onClick' runs 9 commands"), "{}", d.message);
        assert!(d.suggested_fix.as_deref().unwrap_or("").contains("sandbox.trusted_routes"));
    }
    assert!(
        ae1040[0].span.snippet.contains("Aether.parallel("),
        "points at the whole handler when the excess is nested: {:?}",
        ae1040[0].span
    );
    assert!(ae1040[1].span.snippet.contains("Aether.serverAction("), "{:?}", ae1040[1].span);

    let (screen, sink) = compile(true);
    assert!(!sink.diagnostics().iter().any(|d| d.code == "AE1040"), "{}", sink.to_text());
    let nested = screen.root().children().get(0).unwrap();
    assert_eq!(nested.actions().len(), 1);
    let cmds = nested.actions().get(0).unwrap().commands();
    assert_eq!(cmds.len(), 1);
    assert_eq!(cmds.get(0).unwrap().r#type(), CommandType::Parallel);
    assert_eq!(screen.root().children().get(1).unwrap().actions().len(), 1);
}

#[test]
fn debounce_throttle_and_serialize_form_lower_to_native_commands() {
    let tsx = r#"
            import Aether, { useState, Button, Box } from 'aetherux';

            export default function SugarDemo() {
                const [count, setCount] = useState(0);
                const [flag, setFlag] = useState(false);

                return (
                    <Box id="root">
                        <Button id="btn-debounce" onClick={debounce(() => {
                            setCount(1);
                        }, 300)}>Debounced</Button>

                        <Button id="btn-throttle" onClick={throttle(() => {
                            batch(() => {
                                count += 1;
                                flag = !flag;
                            });
                        }, 150)}>Throttled Batch</Button>

                        <Button id="btn-form" onClick={() => {
                            serializeForm("my_form", "state.formData", "formData");
                        }}>Serialize</Button>
                    </Box>
                );
            }
        "#;

    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    assert_eq!(root.children().len(), 3);

    // 1. Debounced button with SetState command
    let btn_deb = root.children().get(0).unwrap();
    let deb_action = btn_deb.actions().get(0).unwrap();
    assert_eq!(deb_action.debounce_ms(), 300);
    assert_eq!(deb_action.commands().len(), 1);
    let cmd0 = deb_action.commands().get(0).unwrap();
    assert_eq!(cmd0.r#type(), CommandType::SetState);

    // 2. Throttled button with Batch command and compound assignment & toggle
    let btn_thr = root.children().get(1).unwrap();
    let thr_action = btn_thr.actions().get(0).unwrap();
    assert_eq!(thr_action.throttle_ms(), 150);
    assert_eq!(thr_action.commands().len(), 1);
    let batch_cmd = thr_action.commands().get(0).unwrap();
    assert_eq!(batch_cmd.r#type(), CommandType::Batch);
    let inner_cmds = batch_cmd.batch_params().commands();
    assert_eq!(inner_cmds.len(), 2);
    assert_eq!(inner_cmds.get(0).unwrap().r#type(), CommandType::SetState);
    assert_eq!(inner_cmds.get(1).unwrap().r#type(), CommandType::SetState);

    // 3. Form serialization button
    let btn_form = root.children().get(2).unwrap();
    let form_action = btn_form.actions().get(0).unwrap();
    let form_cmd = form_action.commands().get(0).unwrap();
    assert_eq!(form_cmd.r#type(), CommandType::SerializeForm);
    assert_eq!(form_cmd.serialize_form_params().form_node_id().to_str().unwrap(), "my_form");
    assert_eq!(
        form_cmd.serialize_form_params().target_binding().to_str().unwrap(),
        "state.formData"
    );
    assert_eq!(form_cmd.serialize_form_params().target_state_key().to_str().unwrap(), "formData");
}

#[test]
fn test_handler_event_is_its_own_parameter_not_a_name() {
    let tsx = r#"
            export default function App() {
                const [name, setName] = useState("");
                const [items, setItems] = useState([]);
                return (
                    <VStack>
                        <Button id="evt" onTap={(evt) => setName(evt.target.value)}>a</Button>
                        <Button id="none" onTap={() => setName(e.target.value)}>b</Button>
                        <Button id="shadow" onTap={(e) => setName(items.filter(e => e.done))}>c</Button>
                        <Button id="destructured" onTap={({ target }) => setName(target.value)}>d</Button>
                        <Button id="dollar" onTap={() => setName($event.value)}>e</Button>
                        <Button id="second" onTap={(e, extra) => setName(extra.value)}>f</Button>
                    </VStack>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb =
        compile_tsx_with_sink(tsx, Path::new("event.tsx"), &mut sink).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    // Whatever the parameter is called, it is the event...
    assert_eq!(set_state_value_atoms(&root, 0), vec!["id:$event.value"]);
    assert_eq!(set_state_value_atoms(&root, 3), vec!["id:$event.value"]);
    // ...and the runtime's own name works without one.
    assert_eq!(set_state_value_atoms(&root, 4), vec!["id:$event.value"]);
    // A handler without a parameter has no `e`: `e.target.value` used to
    // be taken for the event by name.
    assert_eq!(set_state_value_atoms(&root, 1), vec!["id:e.target.value"]);
    // A callback's own `e` shadows the handler's, so it is not the event
    // either; it used to lower to `$event.done`. (`filter` is the callback
    // form the vocabulary has -- 1.11 -- and lowers to a comprehension.)
    let shadow_node = root.children().get(2).unwrap();
    let shadow_cmd = shadow_node.actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(shadow_cmd.r#type(), CommandType::SetState, "{shadow_cmd:?}");
    let shadow_value = shadow_cmd.set_state_params().value_expr();
    assert!(shadow_value.has_comprehension_expr(), "{shadow_value:?}");
    let shadow_comp = shadow_value.comprehension_expr();
    assert_eq!(shadow_comp.iter_var().to_str().unwrap(), "e");
    let mut shadow = Vec::new();
    cel_atoms(&shadow_comp.loop_step(), &mut shadow);
    assert!(
        shadow.iter().any(|a| a == "id:e.done") && !shadow.iter().any(|a| a.contains("$event")),
        "{shadow:?}"
    );
    // Only the first parameter receives anything.
    assert_eq!(set_state_value_atoms(&root, 5), vec!["id:extra.value"]);
}

#[test]
fn test_setter_argument_the_lowerer_refuses_takes_the_script_tier() {
    let tsx = r#"
            export default function App() {
                const [count, setCount] = useState(2);
                return (
                    <VStack>
                        <Button id="shift" onTap={() => setCount(count << 1)}>shift</Button>
                        <Button id="add" onTap={() => setCount(count + 1)}>add</Button>
                        <Button id="upd" onTap={() => setCount(c => c | 1)}>or</Button>
                    </VStack>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb =
        compile_tsx_with_sink(tsx, Path::new("setter.tsx"), &mut sink).expect("Compilation failed");
    // A command has another tier; nothing to report.
    assert!(!sink.diagnostics().iter().any(|d| d.code == "AE1058"), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    let tap_action = |i: usize| {
        let node = root.children().get(i).unwrap();
        let actions = node.actions();
        assert_eq!(actions.len(), 1, "{node:?}");
        let action = actions.get(0).unwrap();
        (action.commands().len(), action.script_payload().to_str().unwrap().to_string())
    };
    // Before: a typed SetState whose CEL was `count == 1`, which won over
    // the script. Now the handler has no typed form and runs as script.
    let (shift_cmds, shift_script) = tap_action(0);
    assert_eq!(shift_cmds, 0, "an unlowerable argument must not produce a typed command");
    assert!(shift_script.contains("<<"), "{shift_script}");
    let (add_cmds, _) = tap_action(1);
    assert_eq!(add_cmds, 1, "the supported neighbour still lowers");
    let (upd_cmds, upd_script) = tap_action(2);
    assert_eq!(upd_cmds, 0);
    assert!(upd_script.contains("|"), "{upd_script}");
}

#[test]
fn test_server_action_fetch_invalidate_delayed_parallel_typed_commands() {
    let tsx = r#"
            export default function Demo() {
                const [toast, setToast] = useState("");
                const [n, setN] = useState(0);
                return (
                    <Box id="root">
                        <Button id="save" onClick={() => serverAction("/api/save", { id: 7, name: "x" }, { targetStateKey: "saved", rollbackOnError: true })}>Save</Button>
                        <Button id="refresh" onClick={() => fetchResource("posts", { force: true })}>Refresh</Button>
                        <Button id="inv" onClick={() => invalidateResources("posts*")}>Invalidate</Button>
                        <Button id="later" onClick={() => setTimeout(() => setToast(""), 2000)}>Later</Button>
                        <Button id="both" onClick={() => parallel(() => setN((v) => v + 1), () => Aether.navigate("/next"))}>Both</Button>
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    // Scripting disabled: every handler must lower to typed commands or be
    // dropped with AE2101, so a passing test proves the typed path.
    let pb = compile_tsx_with_sink_profile_and_scripting(
        tsx,
        Path::new("cmds.tsx"),
        &mut sink,
        CompilerProfile::Parity,
        false,
    )
    .unwrap_or_else(|_| {
        panic!(
            "Compilation failed: {:?}",
            sink.diagnostics()
                .iter()
                .map(|d| format!("{} {}", d.code, d.message))
                .collect::<Vec<_>>()
        )
    });
    assert!(
        !sink.diagnostics().iter().any(|d| d.code == "AE2101"),
        "no handler should fall back to script: {:?}",
        sink.diagnostics().iter().map(|d| d.message.clone()).collect::<Vec<_>>()
    );
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    let cmd_of = |i: usize| {
        let n = root.children().get(i).unwrap();
        let a = n.actions().get(0).expect("action present");
        assert_eq!(a.commands().len(), 1);
        a.commands().get(0).unwrap()
    };

    let sa = cmd_of(0);
    assert_eq!(sa.r#type(), CommandType::ServerAction);
    let p = sa.server_action_params();
    assert_eq!(p.url().to_str().unwrap(), "/api/save");
    assert_eq!(p.target_state_key().to_str().unwrap(), "saved");
    assert!(p.rollback_on_error());
    assert_eq!(p.params().get("id").unwrap().int_value(), 7);
    assert_eq!(p.params().get("name").unwrap().string_value().to_str().unwrap(), "x");

    let fr = cmd_of(1);
    assert_eq!(fr.r#type(), CommandType::FetchResource);
    assert_eq!(fr.fetch_resource_params().resource_id().to_str().unwrap(), "posts");
    assert!(fr.fetch_resource_params().force_refetch());

    let inv = cmd_of(2);
    assert_eq!(inv.r#type(), CommandType::InvalidateResources);
    assert_eq!(inv.invalidate_resources_params().tag_pattern().to_str().unwrap(), "posts*");

    let dl = cmd_of(3);
    assert_eq!(dl.r#type(), CommandType::Delayed);
    assert_eq!(dl.delayed_command_params().delay_ms(), 2000);
    assert_eq!(dl.delayed_command_params().command().r#type(), CommandType::SetState);
    assert_eq!(
        dl.delayed_command_params().command().set_state_params().key().to_str().unwrap(),
        "toast"
    );

    let par = cmd_of(4);
    assert_eq!(par.r#type(), CommandType::Parallel);
    let branches = par.parallel_command_params().commands();
    assert_eq!(branches.len(), 2);
    assert_eq!(branches.get(0).unwrap().r#type(), CommandType::SetState);
    assert_eq!(branches.get(1).unwrap().r#type(), CommandType::Navigate);

    // The shared serializer renders the new command kinds too: a
    // ScrollView's onEndReached carries them as action-array JSON.
    let tsx2 = r#"
            export default function More() {
                return (
                    <ScrollView id="list"
                        onEndReached={() => parallel(
                            () => serverAction("/api/more", { p: 1 }),
                            () => fetchResource("posts"),
                            () => delayed(500, () => invalidateResources("posts*"))
                        )}>
                        <Text text="row" />
                    </ScrollView>
                );
            }
        "#;
    let pb2 = compile_str(tsx2).expect("Compilation failed");
    let screen2 = UIScreen::parse(&pb2).expect("Protobuf parse failed");
    let list = screen2.root();
    assert!(
        list.scroll_on_end_reached().is_empty(),
        "deprecated scroll_on_end_reached string field must not be written"
    );
    let end_action = list
        .actions()
        .iter()
        .find(|a| a.trigger().to_str().unwrap() == "onEndReached")
        .expect("onEndReached action present");
    let top_cmd = end_action.commands().get(0).unwrap();
    assert_eq!(top_cmd.r#type(), CommandType::Parallel);
    let sub = top_cmd.parallel_command_params().commands();
    assert_eq!(sub.len(), 3);
    assert_eq!(sub.get(0).unwrap().r#type(), CommandType::ServerAction);
    assert_eq!(sub.get(0).unwrap().server_action_params().url().to_str().unwrap(), "/api/more");
    assert_eq!(sub.get(1).unwrap().r#type(), CommandType::FetchResource);
    assert_eq!(
        sub.get(1).unwrap().fetch_resource_params().resource_id().to_str().unwrap(),
        "posts"
    );
    assert_eq!(sub.get(2).unwrap().r#type(), CommandType::Delayed);
    assert_eq!(sub.get(2).unwrap().delayed_command_params().delay_ms(), 500);
    assert_eq!(
        sub.get(2).unwrap().delayed_command_params().command().r#type(),
        CommandType::InvalidateResources
    );
    assert_eq!(
        sub.get(2)
            .unwrap()
            .delayed_command_params()
            .command()
            .invalidate_resources_params()
            .tag_pattern()
            .to_str()
            .unwrap(),
        "posts*"
    );
}

/// An `Action` travels as exactly one encoding. A handler that lowers to
/// typed commands ships the commands and no script; one that does not
/// lower ships the script and no commands. Until this pin every lowered
/// handler was dual-encoded and each client warned on it; since Stage 5.1
/// the two are the arms of `ActionPayload`.
#[test]
fn actions_carry_exactly_one_encoding() {
    let tsx = r#"
            import { useState } from 'react';
            export default function Screen() {
                const [count, setCount] = useState(0);
                const [todos, setTodos] = useState([]);
                return (
                    <Box>
                        <Button id="lowered" onClick={() => setCount(count + 1)}>+</Button>
                        <Button id="scripted" onClick={() => { while (todos.length > 0) { setTodos([]); } }}>clear</Button>
                    </Box>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let pb =
        compile_tsx_with_sink(tsx, Path::new("one_encoding.tsx"), &mut sink).expect("compiles");
    let screen = UIScreen::parse(&pb).unwrap();
    let root = screen.root();

    let lowered = root.children().get(0).unwrap();
    let lowered_action = lowered.actions().get(0).expect("the lowered handler is an action");
    assert_eq!(lowered_action.commands().len(), 1, "{lowered_action:?}");
    assert_eq!(lowered_action.commands().get(0).unwrap().r#type(), CommandType::SetState);
    assert!(
        lowered_action.script_payload().is_empty(),
        "a handler that lowered completely must not also carry a script: {:?}",
        lowered_action.script_payload()
    );

    let scripted = root.children().get(1).unwrap();
    let scripted_action = scripted.actions().get(0).expect("the scripted handler is an action");
    assert!(scripted_action.commands().is_empty(), "{scripted_action:?}");
    assert!(
        scripted_action.script_payload().to_str().unwrap().contains("todos"),
        "{scripted_action:?}"
    );
    // (The one diagnostic is the AE1032 suggestion for the redundant import.)
    assert!(
        sink.diagnostics().iter().all(|d| d.severity != DiagnosticSeverity::Error),
        "{:?}",
        sink.diagnostics()
    );
}

/// The one emit site writes each payload as its one encoding, and the
/// string-typed handler fields only for the triggers that have them:
/// `onEndReached` carries the action-array JSON of a typed handler and the
/// text of a scripted one; `onClick` carries neither.
#[test]
fn emit_action_writes_one_encoding_and_the_string_field_for_its_trigger() {
    let mut node = UINode::new();
    node.set_id("list");

    let mut cmd = Command::new();
    cmd.set_type(CommandType::Haptic);
    let typed = LoweredAction {
        trigger: "onEndReached",
        debounce_ms: Some(50),
        throttle_ms: None,
        payload: ActionPayload::Typed(vec![cmd]),
    };
    Lowerer::emit_action(&mut node.as_mut(), "onEndReached", typed);
    let scripted = LoweredAction {
        trigger: "onClick",
        debounce_ms: None,
        throttle_ms: Some(200),
        payload: ActionPayload::Script("go();".into()),
    };
    Lowerer::emit_action(&mut node.as_mut(), "onClick", scripted);

    assert_eq!(node.actions().len(), 2, "{:?}", node.actions());
    let first = node.actions().get(0).unwrap();
    assert_eq!(first.trigger().to_str().unwrap(), "onEndReached");
    assert_eq!(first.debounce_ms(), 50);
    assert_eq!(first.commands().len(), 1);
    assert!(first.script_payload().is_empty(), "{first:?}");
    assert!(node.scroll_on_end_reached().is_empty(), "{node:?}");
    assert_eq!(first.commands().get(0).unwrap().r#type(), CommandType::Haptic);

    let second = node.actions().get(1).unwrap();
    assert_eq!(second.trigger().to_str().unwrap(), "onClick");
    assert_eq!(second.throttle_ms(), 200);
    assert!(second.commands().is_empty(), "{second:?}");
    assert_eq!(second.script_payload().to_str().unwrap(), "go();");
    assert!(!node.has_gesture(), "no string field for a click: {node:?}");

    let mut scrolled = UINode::new();
    let text = LoweredAction {
        trigger: "onEndReached",
        debounce_ms: None,
        throttle_ms: None,
        payload: ActionPayload::Script("more();".into()),
    };
    Lowerer::emit_action(&mut scrolled.as_mut(), "onEndReached", text);
    assert!(scrolled.scroll_on_end_reached().is_empty(), "{scrolled:?}");
    assert_eq!(scrolled.actions().get(0).unwrap().script_payload().to_str().unwrap(), "more();");
}

/// A dialog shown by target with no type of its own is a custom dialog,
/// and saying so is not a finding: `dialog.show(ref, { open })` is the
/// documented way to open a `<Dialog>`. (There is no `dialogType` option
/// to spell it; the type follows the call -- `alert`, `confirm`,
/// `dialog.show` -- and a retired code, AE1025, is not reused for this.)
#[test]
fn dialog_shown_by_target_is_custom_and_silent() {
    let tsx = r#"
            import { useRef } from 'react';
            export default function Screen() {
                const sheetRef = useRef(null);
                return (
                    <Box>
                        <Dialog id="sheet" ref={sheetRef} />
                        <Button id="open" onClick={() => Aether.dialog.show(sheetRef, { open: true, modal: true })}>open</Button>
                    </Box>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let pb =
        compile_tsx_with_sink(tsx, Path::new("dialog_target.tsx"), &mut sink).expect("compiles");
    let screen = UIScreen::parse(&pb).unwrap();
    let button = screen.root().children().get(1).unwrap();
    let action = button.actions().get(0).expect("the handler lowered to an action");
    assert_eq!(action.commands().len(), 1, "{action:?}");
    let cmd = action.commands().get(0).unwrap();
    assert_eq!(cmd.r#type(), CommandType::Dialog);
    let dp = cmd.dialog_params();
    assert_eq!(dp.dialog_type(), DialogType::Custom);
    assert_eq!(dp.target_node_id().to_str().unwrap(), "sheet");
    assert!(dp.open());
    assert!(dp.modal());
    assert!(action.script_payload().is_empty(), "{action:?}");
    let loud: Vec<_> = sink
        .diagnostics()
        .iter()
        .filter(|d| !matches!(d.severity, DiagnosticSeverity::Suggestion))
        .collect();
    assert!(loud.is_empty(), "no warning or error for a typed dialog target: {loud:?}");
    assert!(!sink.diagnostics().iter().any(|d| d.code == "AE1025"));
}

#[test]
fn native_command_params_carry_their_option_objects() {
    let tsx = r#"
            import { useState, useRef } from 'react';
            export default function Slice1A() {
                const [user, setUser] = useState({});
                const [items, setItems] = useState([]);
                const dlgRef = useRef(null);
                return (
                    <Box id="root">
                        <Dialog id="my-dlg" ref={dlgRef} />
                        <Button id="cam-cap" onClick={() => Aether.camera.capturePhoto({ facing: "front", quality: 0.5, targetStateKey: "photo", targetBinding: "state.photo" })} />
                        <Button id="cam-pick" onClick={() => Aether.camera.pickImage({ allowEditing: false, targetStateKey: "picked" })} />
                        <Button id="hap-opts" onClick={() => Aether.haptics("heavy", { durationMs: 250, intensity: 0.75 })} />
                        <Button id="dlg-conf" onClick={() => confirm("Delete item?", { targetStateKey: "confirmed", targetBinding: "state.confirmed", modal: true })} />
                        <Button id="dlg-show" onClick={() => Aether.dialog.show(dlgRef)} />
                        <Button id="clip-read" onClick={() => Aether.clipboard.readText({ targetStateKey: "clip", targetBinding: "state.clip" })} />
                        <Button id="hist-neg" onClick={() => history.go(-2)} />
                        <Button id="hist-pos" onClick={() => window.history.go(3)} />
                        <Button id="scr-by" onClick={() => scrollBy({ top: 120, left: -40, behavior: "smooth" })} />
                        <Button id="set-obj" onClick={() => setUser({ a: 1 })} />
                        <Button id="set-arr" onClick={() => setItems([1, 2])} />
                    </Box>
                );
            }
        "#;
    let pb = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    let cmd_of = |i: usize| {
        let n = root.children().get(i).unwrap();
        let a = n.actions().get(0).expect("action present");
        assert_eq!(a.commands().len(), 1);
        a.commands().get(0).unwrap()
    };

    // 1: camera.capturePhoto
    let c_cam_cap = cmd_of(1);
    assert_eq!(c_cam_cap.r#type(), CommandType::Camera);
    let cp = c_cam_cap.camera_params();
    assert_eq!(cp.action(), CameraAction::CapturePhoto);
    assert_eq!(cp.facing(), CameraFacing::Front);
    assert!((cp.quality() - 0.5).abs() < 1e-4);
    assert_eq!(cp.target_state_key().to_str().unwrap(), "photo");
    assert_eq!(cp.target_binding().to_str().unwrap(), "state.photo");

    // 2: camera.pickImage
    let c_cam_pick = cmd_of(2);
    assert_eq!(c_cam_pick.r#type(), CommandType::Camera);
    let cp2 = c_cam_pick.camera_params();
    assert_eq!(cp2.action(), CameraAction::PickImage);
    assert!(!cp2.allow_editing());
    assert_eq!(cp2.target_state_key().to_str().unwrap(), "picked");

    // 3: haptic with options
    let c_hap = cmd_of(3);
    assert_eq!(c_hap.r#type(), CommandType::Haptic);
    let hp = c_hap.haptic_params();
    assert_eq!(hp.pattern(), HapticPattern::ImpactHeavy);
    assert_eq!(hp.duration_ms(), 250);
    assert!((hp.intensity() - 0.75).abs() < 1e-4);

    // 4: confirm with options
    let c_conf = cmd_of(4);
    assert_eq!(c_conf.r#type(), CommandType::Dialog);
    let dp = c_conf.dialog_params();
    assert_eq!(dp.dialog_type(), DialogType::Confirm);
    assert_eq!(dp.message().to_str().unwrap(), "Delete item?");
    assert_eq!(dp.target_state_key().to_str().unwrap(), "confirmed");
    assert_eq!(dp.target_binding().to_str().unwrap(), "state.confirmed");
    assert!(dp.modal());

    // 5: dialog.show(dlgRef)
    let c_show = cmd_of(5);
    assert_eq!(c_show.r#type(), CommandType::Dialog);
    assert_eq!(c_show.dialog_params().target_node_id().to_str().unwrap(), "my-dlg");

    // 6: clipboard.readText with options
    let c_clip = cmd_of(6);
    assert_eq!(c_clip.r#type(), CommandType::Clipboard);
    assert_eq!(c_clip.clipboard_params().action(), ClipboardAction::Read);
    assert_eq!(c_clip.clipboard_params().target_state_key().to_str().unwrap(), "clip");
    assert_eq!(c_clip.clipboard_params().target_binding().to_str().unwrap(), "state.clip");

    // 7 & 8: history.go(-2) and window.history.go(3)
    let c_neg = cmd_of(7);
    assert_eq!(c_neg.r#type(), CommandType::Navigate);
    assert_eq!(c_neg.navigate_params().history_delta(), -2);

    let c_pos = cmd_of(8);
    assert_eq!(c_pos.r#type(), CommandType::Navigate);
    assert_eq!(c_pos.navigate_params().history_delta(), 3);

    // 9: scrollBy
    let c_scr = cmd_of(9);
    assert_eq!(c_scr.r#type(), CommandType::ScrollNode);
    let snp = c_scr.scroll_node_params();
    assert!(snp.relative());
    assert!((snp.delta_y() - 120.0).abs() < 1e-4);
    assert!((snp.delta_x() - (-40.0)).abs() < 1e-4);
    assert!(snp.animated());

    // 10 & 11: setUser({ a: 1 }) and setItems([1, 2]): literal leaves, so
    // static native values rather than CEL.
    let c_obj = cmd_of(10);
    assert_eq!(c_obj.r#type(), CommandType::SetState);
    assert!(c_obj.set_state_params().value().has_struct_value());
    assert!(!c_obj.set_state_params().has_value_expr());

    let c_arr = cmd_of(11);
    assert_eq!(c_arr.r#type(), CommandType::SetState);
    assert!(c_arr.set_state_params().value().has_list_value());
    assert!(!c_arr.set_state_params().has_value_expr());
}

/// The typed command of node `i` under the root, or `None` when the
/// handler took the script tier. Either way the action carries exactly
/// one encoding: commands alone when the handler lowered, a script alone
/// when it did not (scripting is enabled in these compiles).
fn typed_command_of<'v>(
    root: &layout_rust_proto::UINodeView<'v>,
    i: usize,
) -> Option<layout_rust_proto::CommandView<'v>> {
    let node = root.children().get(i).unwrap_or_else(|| panic!("child {i}"));
    let action = node.actions().get(0).unwrap_or_else(|| panic!("child {i} has an action"));
    let has_commands = !action.commands().is_empty();
    let has_script = !action.script_payload().to_str().unwrap().is_empty();
    assert_ne!(
        has_commands, has_script,
        "child {i}: an action carries commands or a script, never both or neither: {action:?}"
    );
    action.commands().get(0)
}

#[test]
fn test_dynamic_values_in_native_commands_take_the_script_tier_with_a_warning() {
    use aether_web_ssr::DiagnosticSeverity;
    let tsx = r#"
            import { useState } from 'react';
            const PROMO = 'SAVE10';
            export default function App() {
                const [label, setLabel] = useState('x');
                const suffix = '!';
                return (
                    <Box id="root">
                        <Button id="lit" onClick={() => Aether.clipboard.writeText(PROMO)} />
                        <Button id="tpl" onClick={() => Aether.clipboard.writeText(`${PROMO}${suffix}`)} />
                        <Button id="dyn" onClick={() => Aether.clipboard.writeText(label)} />
                        <Button id="share" onClick={() => Aether.share({ title: 'T', url: label })} />
                        <Button id="title" onClick={() => { document.title = label; }} />
                        <Button id="store" onClick={() => localStorage.setItem('n', label + suffix)} />
                        <Button id="params" onClick={() => Aether.serverAction('/api', { id: label })} />
                        <Button id="key" onClick={() => localStorage.removeItem(label)} />
                        <Button id="dyn_arr" onClick={() => Aether.clipboard.writeText([label] as any)} />
                        <Button id="share_obj" onClick={() => Aether.share({ title: 'T', url: { u: label } as any })} />
                        <Button id="title_arr" onClick={() => { document.title = ([label] as any); }} />
                        <Button id="key_arr" onClick={() => localStorage.removeItem([label] as any)} />
                        <Button id="params_fn" onClick={() => Aether.serverAction('/api', { id: new Error(label) as any })} />
                    </Box>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let pb = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("cmd.tsx"),
        &mut sink,
        CompilerProfile::Parity,
    )
    .unwrap_or_else(|_| {
        panic!(
            "warnings do not abort a parity compile: {:?}",
            sink.diagnostics().iter().map(|d| (&d.code, &d.message)).collect::<Vec<_>>()
        )
    });
    let screen = UIScreen::parse(&pb).expect("parse");
    let root = screen.root();

    let lit = typed_command_of(&root, 0).expect("a constant is a literal");
    assert_eq!(lit.r#type(), CommandType::Clipboard);
    assert_eq!(lit.clipboard_params().text().to_str().unwrap(), "SAVE10");
    let tpl = typed_command_of(&root, 1).expect("a template of constants is a literal");
    assert_eq!(tpl.clipboard_params().text().to_str().unwrap(), "SAVE10!");

    let dyn_clip =
        typed_command_of(&root, 2).expect("scalar runtime clipboard text lowers to text_expr");
    assert_eq!(dyn_clip.r#type(), CommandType::Clipboard);
    assert!(dyn_clip.clipboard_params().has_text_expr());
    assert!(dyn_clip.clipboard_params().text().is_empty());

    let dyn_share =
        typed_command_of(&root, 3).expect("scalar runtime share URL lowers to url_expr");
    assert_eq!(dyn_share.r#type(), CommandType::Share);
    assert_eq!(dyn_share.share_params().title().to_str().unwrap(), "T");
    assert!(dyn_share.share_params().has_url_expr());
    assert!(dyn_share.share_params().url().is_empty());

    let dyn_title =
        typed_command_of(&root, 4).expect("scalar runtime document.title lowers to title_expr");
    assert_eq!(dyn_title.r#type(), CommandType::SetMetadata);
    assert!(dyn_title.set_metadata_params().has_title_expr());
    assert!(dyn_title.set_metadata_params().title().is_empty());

    let dyn_params =
        typed_command_of(&root, 6).expect("dynamic server-action parameter lowers to params_expr");
    assert_eq!(dyn_params.r#type(), CommandType::ServerAction);
    assert!(dyn_params.server_action_params().has_params_expr());

    let dyn_key =
        typed_command_of(&root, 7).expect("scalar runtime storage key lowers to key_expr");
    assert_eq!(dyn_key.r#type(), CommandType::SetState);
    assert!(dyn_key.set_state_params().has_key_expr());
    assert!(dyn_key.set_state_params().key().is_empty());

    for (i, what, expected_prefix) in [
        (8, "clipboard text", "The clipboard text is an array"),
        (9, "share URL", "The share URL is an object"),
        (10, "document title", "The document title is an array"),
        (11, "storage key", "The storage key is an array"),
        (
            12,
            "server-action parameter `id`",
            "The server-action parameter `id` is computed at runtime",
        ),
    ] {
        assert!(
            typed_command_of(&root, i).is_none(),
            "child {i}: a non-scalar runtime value is not a typed command"
        );
        let diag = sink
            .diagnostics()
            .iter()
            .find(|d| d.code == "AE2104" && d.message.starts_with(expected_prefix))
            .unwrap_or_else(|| {
                panic!(
                    "child {i}: AE2104 about the {what}: {:?}",
                    sink.diagnostics().iter().map(|d| (&d.code, &d.message)).collect::<Vec<_>>()
                )
            });
        assert_eq!(diag.severity, DiagnosticSeverity::Warning);
    }

    // A stored value is state, so it may be any expression the lowerer
    // takes -- as a CEL `value_expr`, not as a string.
    let store = typed_command_of(&root, 5).expect("setItem with a computed value stays typed");
    assert_eq!(store.r#type(), CommandType::SetState);
    assert_eq!(store.set_state_params().key().to_str().unwrap(), "storage.n");
    assert!(store.set_state_params().has_value_expr());
    assert!(!store.set_state_params().has_value());

    let strict_sink = {
        let mut sink = DiagnosticSink::new();
        let res = compile_tsx_with_sink_and_profile(
            tsx,
            Path::new("cmd.tsx"),
            &mut sink,
            CompilerProfile::Strict,
        );
        assert!(res.is_err(), "strict fails on the warning");
        sink
    };
    assert_eq!(
        strict_sink.diagnostics().iter().filter(|d| d.code == "AE2104").count(),
        5,
        "one warning per unsupported value, none for scalar _expr commands"
    );
}

#[test]
fn test_unknown_haptic_patterns_are_errors_and_aliases_resolve() {
    use aether_web_ssr::DiagnosticSeverity;
    let tsx = r#"
            import * as Haptics from 'expo-haptics';
            export default function App({ dur }: { dur: number }) {
                return (
                    <Box id="root">
                        <Button id="impact" onClick={() => Aether.haptics('impact')} />
                        <Button id="soft" onClick={() => Haptics.impactAsync(Haptics.ImpactFeedbackStyle.Soft)} />
                        <Button id="obj" onClick={() => Aether.haptics({ type: 'custom', durationMs: 80 })} />
                        <Button id="num" onClick={() => Haptics.notificationAsync(3)} />
                        <Button id="typo" onClick={() => Aether.haptics('sucess')} />
                        <Button id="member" onClick={() => Haptics.impactAsync(Haptics.ImpactFeedbackStyle.Brutal)} />
                        <Button id="web" onClick={() => navigator.vibrate([10, 30, 20])} />
                        <Button id="web_dyn" onClick={() => navigator.vibrate([dur, 30, 20])} />
                    </Box>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let pb = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("hap.tsx"),
        &mut sink,
        CompilerProfile::Permissive,
    )
    .expect("permissive keeps going");
    let screen = UIScreen::parse(&pb).expect("parse");
    let root = screen.root();

    let pattern_of = |i: usize| typed_command_of(&root, i).map(|c| c.haptic_params().pattern());
    assert_eq!(
        pattern_of(0),
        Some(HapticPattern::ImpactMedium),
        "`impact` is the runtime's default spelling"
    );
    assert_eq!(pattern_of(1), Some(HapticPattern::ImpactLight), "Expo's Soft is the light impact");
    let obj = typed_command_of(&root, 2).unwrap();
    assert_eq!(obj.haptic_params().pattern(), HapticPattern::Custom);
    assert_eq!(obj.haptic_params().duration_ms(), 80);
    assert_eq!(pattern_of(3), Some(HapticPattern::NotificationError));

    // Unknown names no longer become a custom buzz.
    assert!(pattern_of(4).is_none());
    assert!(pattern_of(5).is_none());
    let errors: Vec<_> = sink.diagnostics().iter().filter(|d| d.code == "AE2105").collect();
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(errors.iter().all(|d| d.severity == DiagnosticSeverity::Error));
    assert!(
        errors[0].message.starts_with("`sucess` is not a haptic pattern; use selection, light"),
        "{}",
        errors[0].message
    );
    assert!(
        errors[1].message.starts_with("`Brutal` is not a haptic pattern"),
        "{}",
        errors[1].message
    );
    assert_eq!(
        &tsx[errors[0].span.offset..errors[0].span.offset + errors[0].span.length],
        "'sucess'"
    );

    // A static Web Vibration pattern array lowers to a Custom haptic whose
    // duration is the sum of the pulse/pause intervals.
    let web_static = typed_command_of(&root, 6).unwrap();
    assert_eq!(web_static.haptic_params().pattern(), HapticPattern::Custom);
    assert_eq!(web_static.haptic_params().duration_ms(), 60);

    // A dynamic Web Vibration pattern array still falls back with AE2104.
    assert!(pattern_of(7).is_none(), "a dynamic pattern array is not a typed haptic");
    let web = sink.diagnostics().iter().find(|d| d.code == "AE2104").unwrap_or_else(|| {
        panic!("{:?}", sink.diagnostics().iter().map(|d| (&d.code, &d.message)).collect::<Vec<_>>())
    });
    assert_eq!(web.severity, DiagnosticSeverity::Warning);
    assert!(
        web.message.starts_with("The haptic pattern is a vibration pattern array"),
        "{}",
        web.message
    );
    assert_eq!(&tsx[web.span.offset..web.span.offset + web.span.length], "[dur, 30, 20]");
    assert_eq!(sink.diagnostics().iter().filter(|d| d.code == "AE2104").count(), 1);

    let mut parity_sink = DiagnosticSink::new();
    assert!(
        compile_tsx_with_sink_and_profile(
            tsx,
            Path::new("hap.tsx"),
            &mut parity_sink,
            CompilerProfile::Parity
        )
        .is_err(),
        "an unknown pattern fails a parity build"
    );
}

#[test]
fn test_scroll_options_are_shared_by_both_spellings() {
    let tsx = r#"
            export default function App() {
                return (
                    <Box id="root">
                        <Button id="win" onClick={() => window.scrollBy({ left: -40, top: 120, behavior: 'smooth' })} />
                        <Button id="bare" onClick={() => scrollBy({ deltaX: -40, deltaY: 120, animated: true })} />
                        <Button id="pos" onClick={() => window.scrollTo(0, -8)} />
                        <Button id="instant" onClick={() => window.scrollTo({ top: 5, behavior: 'instant' })} />
                    </Box>
                );
            }
        "#;
    let pb = compile_str(tsx).expect("compile");
    let screen = UIScreen::parse(&pb).expect("parse");
    let root = screen.root();
    for i in [0, 1] {
        let snp = typed_command_of(&root, i).unwrap();
        assert_eq!(snp.r#type(), CommandType::ScrollNode);
        let snp = snp.scroll_node_params();
        assert!(snp.relative());
        assert_eq!(
            snp.delta_x(),
            -40.0,
            "child {i}: the member spelling used to drop a negative `left`"
        );
        assert_eq!(snp.delta_y(), 120.0);
        assert!(snp.animated());
    }
    let pos = typed_command_of(&root, 2).unwrap();
    assert!(!pos.scroll_node_params().relative());
    assert_eq!(pos.scroll_node_params().x(), 0.0);
    assert_eq!(pos.scroll_node_params().y(), -8.0);
    let instant = typed_command_of(&root, 3).unwrap();
    assert_eq!(instant.scroll_node_params().y(), 5.0);
    assert!(!instant.scroll_node_params().animated());
}

#[test]
fn test_dialog_and_media_arguments_must_be_static() {
    let tsx = r#"
            import { useState } from 'react';
            export default function App() {
                const [msg, setMsg] = useState('m');
                const [muted, setMuted] = useState(false);
                const player = useVideo('clip');
                const TITLE = 'Heads up';
                return (
                    <Box id="root">
                        <Button id="ok" onClick={() => alert(TITLE, 'Saved')} />
                        <Button id="conf" onClick={() => confirm('Sure?', { targetStateKey: 'yes', modal: 'true' })} />
                        <Button id="dyn" onClick={() => alert(msg)} />
                        <Button id="mute" onClick={() => player.setMuted(!muted)} />
                        <Button id="seek" onClick={() => player.seek(-1.5)} />
                        <Button id="dyn_arr" onClick={() => alert([msg] as any)} />
                    </Box>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("dlg.tsx"), &mut sink).expect("compile");
    let screen = UIScreen::parse(&pb).expect("parse");
    let root = screen.root();

    let ok = typed_command_of(&root, 0).unwrap();
    assert_eq!(ok.dialog_params().title().to_str().unwrap(), "Heads up");
    assert_eq!(ok.dialog_params().message().to_str().unwrap(), "Saved");
    let conf = typed_command_of(&root, 1).unwrap();
    assert_eq!(conf.dialog_params().message().to_str().unwrap(), "Sure?");
    assert_eq!(conf.dialog_params().target_state_key().to_str().unwrap(), "yes");
    assert!(conf.dialog_params().modal());

    let dyn_dlg =
        typed_command_of(&root, 2).expect("scalar runtime dialog message lowers to message_expr");
    assert!(dyn_dlg.dialog_params().has_message_expr());
    let dyn_mute =
        typed_command_of(&root, 3).expect("scalar runtime media argument lowers to muted_expr");
    assert!(dyn_mute.media_control_params().has_muted_expr());
    let seek = typed_command_of(&root, 4).unwrap();
    assert_eq!(seek.media_control_params().seek_time_seconds(), -1.5);
    assert!(
        typed_command_of(&root, 5).is_none(),
        "non-scalar dialog argument falls back to script"
    );

    let fields: Vec<_> = sink
        .diagnostics()
        .iter()
        .filter(|d| d.code == "AE2104")
        .map(|d| d.message.split(" is ").next().unwrap().to_string())
        .collect();
    assert_eq!(fields, ["The dialog text"]);
}
#[test]
fn test_string_carried_triggers_carry_device_commands_as_action_json_in_lean_apps() {
    // `onLongPress` reaches iOS only through `gesture.on_long_press`, a
    // string holding a script or the action-array JSON. A lean app has no
    // script, so every command type needs an array form for such a
    // trigger to do anything there; a haptic is the least obvious one.
    let mut sink = DiagnosticSink::new();
    let pb = compile_tsx_with_sink_profile_and_scripting(
        r#"
            import { useState } from 'react';
            export default function App() {
                const [n, setN] = useState(0);
                return (
                    <Box id="root">
                        <Box id="buzz" onLongPress={() => Aether.haptics('heavy')} />
                        <Box id="count" onDoubleTap={() => setN(1)} />
                    </Box>
                );
            }
            "#,
        Path::new("lean.tsx"),
        &mut sink,
        CompilerProfile::Parity,
        false,
    )
    .unwrap_or_else(|_| {
        panic!("{:?}", sink.diagnostics().iter().map(|d| (&d.code, &d.message)).collect::<Vec<_>>())
    });
    assert!(
        !sink.diagnostics().iter().any(|d| d.code == "AE2101"),
        "nothing fell back to a script"
    );
    let screen = UIScreen::parse(&pb).expect("parse");
    let root = screen.root();
    let buzz = root.children().get(0).unwrap();
    assert!(buzz.gesture().on_long_press().is_empty(), "{buzz:?}");
    let buzz_action = buzz.actions().get(0).unwrap();
    assert_eq!(buzz_action.trigger().to_str().unwrap(), "onLongPress");
    assert_eq!(buzz_action.commands().get(0).unwrap().r#type(), CommandType::Haptic);
    assert_eq!(
        buzz_action.commands().get(0).unwrap().haptic_params().pattern(),
        HapticPattern::ImpactHeavy
    );
    let count = root.children().get(1).unwrap();
    assert!(count.gesture().on_double_tap().is_empty(), "{count:?}");
    let count_action = count.actions().get(0).unwrap();
    assert_eq!(count_action.trigger().to_str().unwrap(), "onDoubleTap");
    assert_eq!(count_action.commands().get(0).unwrap().r#type(), CommandType::SetState);
}

#[test]
fn test_state_member_toggle_sugar_only_toggles_the_same_key() {
    // `state.x = !state.x` is the toggle sugar. `state.a = !b` used to
    // become a toggle of `a` too -- any negation on the right did -- and
    // `state.a %= 2` a plain `state.a = 2`.
    let tsx = r#"
            export default function App() {
                const [a, setA] = useState(false);
                const [b, setB] = useState(true);
                return (
                    <VStack>
                        <Button id="self" onTap={() => { state.a = !state.a; }}>self</Button>
                        <Button id="alias" onTap={() => { state.a = !a; }}>alias</Button>
                        <Button id="other" onTap={() => { state.a = !b; }}>other</Button>
                        <Button id="rem" onTap={() => { state.a %= 2; }}>rem</Button>
                    </VStack>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    let buttons = root.children();
    let commands_of = |i: usize| buttons.get(i).unwrap().actions().get(0).unwrap().commands();
    for i in 0..2 {
        let cmds = commands_of(i);
        assert_eq!(cmds.len(), 1, "button {i}");
        let cmd = cmds.get(0).unwrap();
        assert_eq!(cmd.r#type(), CommandType::ToggleState, "button {i}");
        assert_eq!(cmd.toggle_state_params().key().to_str().unwrap(), "a");
    }
    let other = commands_of(2);
    assert_eq!(other.len(), 1);
    let cmd = other.get(0).unwrap();
    assert_eq!(cmd.r#type(), CommandType::SetState);
    assert_eq!(cmd.set_state_params().key().to_str().unwrap(), "a");
    assert!(cmd.set_state_params().has_value_expr(), "`!b` is an expression, not a toggle");
    let rem = commands_of(3);
    assert_eq!(rem.len(), 1, "`%=` sets the remainder");
    assert_eq!(rem.get(0).unwrap().r#type(), CommandType::SetState);
}

#[test]
fn test_setter_toggle_sugar_only_toggles_the_same_key() {
    // The setter-call counterpart: `setA(!a)`, `setA(v => !v)` and
    // `setA(() => !a)` toggle `a`. `setA(!b)` used to toggle `a` too -- any
    // `!` in the argument did, whatever it negated -- so `setError(!isValid)`
    // flipped the error flag instead of setting it from the validity. It
    // is an updater like `setN(n + 1)`: `a` becomes `!b`. So is `!!b`, and
    // an updater whose negated operand is not its parameter.
    let tsx = r#"
            export default function App() {
                const [a, setA] = useState(false);
                const [b, setB] = useState(true);
                return (
                    <VStack>
                        <Button id="self" onTap={() => setA(!a)}>self</Button>
                        <Button id="param" onTap={() => setA(v => !v)}>param</Button>
                        <Button id="closure" onTap={() => setA(() => !a)}>closure</Button>
                        <Button id="other" onTap={() => setA(!b)}>other</Button>
                        <Button id="double" onTap={() => setA(!!b)}>double</Button>
                        <Button id="other_updater" onTap={() => setA(v => !b)}>other updater</Button>
                    </VStack>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    let buttons = root.children();
    let commands_of = |i: usize| buttons.get(i).unwrap().actions().get(0).unwrap().commands();
    for i in 0..3 {
        let cmds = commands_of(i);
        assert_eq!(cmds.len(), 1, "button {i}");
        let cmd = cmds.get(0).unwrap();
        assert_eq!(cmd.r#type(), CommandType::ToggleState, "button {i}");
        assert_eq!(cmd.toggle_state_params().key().to_str().unwrap(), "a", "button {i}");
    }
    for (i, expected) in [
        (3, vec!["fn:!_", "id:b"]),
        (4, vec!["fn:!_", "fn:!_", "id:b"]),
        (5, vec!["fn:!_", "id:b"]),
    ] {
        let cmds = commands_of(i);
        assert_eq!(cmds.len(), 1, "button {i}");
        let cmd = cmds.get(0).unwrap();
        assert_eq!(cmd.r#type(), CommandType::SetState, "button {i}");
        assert_eq!(cmd.set_state_params().key().to_str().unwrap(), "a", "button {i}");
        assert_eq!(set_state_value_atoms(&root, i), expected, "button {i}");
    }
}

/// A `useState` updater reads the props and constants in sight where they
/// were written, as any binding does: `setN(c => c + by * twice)` inside
/// `<Stepper by={3} />` with `const twice = 2` is `n + 3 * 2`. The
/// updater's parameter is innermost: `setCount(c => c + 1)` beside a
/// `const c = 100` reads the state, not the constant. (Before 5.4 the
/// updater's context had no frames, so `by` and `twice` lowered as state
/// reads of those names.)
#[test]
fn updater_reads_props_and_constants_where_written() {
    let tsx = r#"
            function Stepper({ by }) {
                const [n, setN] = useState(0);
                const twice = 2;
                return <Button onClick={() => setN(c => c + by * twice)}>+</Button>;
            }
            export default function App() {
                const [count, setCount] = useState(0);
                const c = 100;
                return (
                    <VStack>
                        <Stepper by={3} />
                        <Button onClick={() => setCount(c => c + 1)}>+</Button>
                    </VStack>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("updater.tsx"), &mut sink).expect("compiles");
    let screen = UIScreen::parse(&pb).unwrap();
    let root = screen.root();
    assert_eq!(set_state_value_atoms(&root, 0), vec!["fn:_+_", "id:Stepper_0__n", "int:6"]);
    assert_eq!(set_state_value_atoms(&root, 1), vec!["fn:_+_", "id:count", "int:1"]);
    assert!(sink.diagnostics().iter().all(|d| d.code != "AE1058"), "{:?}", sink.diagnostics());
}

/// The command table is one row per callee spelling in path order --
/// `lookup` is a binary search -- with no spelling twice, and it is
/// case-sensitive and whole-path: `Aether.Share` and `share.now` are not
/// commands.
#[test]
fn command_table_is_in_path_order_without_duplicates() {
    for pair in command_table::COMMANDS.windows(2) {
        assert!(pair[0].0 < pair[1].0, "`{:?}` must sort before `{:?}`", pair[0].0, pair[1].0);
    }
    assert!(command_table::lookup(&["Aether", "share"]).is_some());
    assert!(command_table::lookup(&["Aether", "Share"]).is_none());
    assert!(command_table::lookup(&["share", "now"]).is_none());
    assert!(command_table::lookup(&[]).is_none());
}

/// Every spelling the cascade the table replaced (Stage 5.2) handled has a
/// row that names the arm it took, and nothing else does. A new row is a new
/// spelling of a native command -- a line here and, for a new shape, a
/// `Cmd` -- and a lost row is a handler that silently took the script tier.
#[test]
fn table_covers_every_spelling_the_cascade_handled() {
    use command_table::Cmd::*;
    #[rustfmt::skip]
    let families: &[(command_table::Cmd, &[&[&str]])] = &[
        (Batch, &[&["batch"], &["batchedUpdates"], &["Aether", "batch"], &["Aether", "batchedUpdates"]]),
        (ServerAction { dispatch: true }, &[&["dispatchAction"], &["Aether", "dispatchAction"]]),
        (ServerAction { dispatch: false }, &[&["serverAction"], &["Aether", "serverAction"]]),
        (FetchResource, &[&["fetchResource"], &["refetch"], &["refetchResource"], &["Aether", "fetchResource"], &["Aether", "refetch"], &["Aether", "refetchResource"]]),
        (InvalidateResources, &[&["invalidateResources"], &["invalidate"], &["invalidateTags"], &["revalidate"], &["Aether", "invalidateResources"], &["Aether", "invalidate"], &["Aether", "invalidateTags"], &["Aether", "revalidate"]]),
        (Delayed, &[&["delayed"], &["Aether", "delayed"]]),
        (SetTimeout, &[&["setTimeout"], &["window", "setTimeout"]]),
        (SetInterval, &[&["setInterval"], &["window", "setInterval"]]),
        (Parallel, &[&["parallel"], &["Aether", "parallel"], &["Promise", "all"], &["Promise", "allSettled"]]),
        (SerializeForm, &[&["serializeForm"], &["serialize"], &["Aether", "serializeForm"], &["Aether", "serialize"]]),
        (HistoryGo, &[&["history", "go"], &["window", "go"], &["window", "history", "go"]]),
        (Back, &[&["Aether", "back"], &["router", "back"], &["navigation", "back"], &["history", "back"], &["window", "back"], &["window", "history", "back"]]),
        (Forward, &[&["history", "forward"], &["window", "forward"], &["window", "history", "forward"]]),
        (HistoryPush, &[&["history", "pushState"], &["window", "pushState"], &["window", "history", "pushState"]]),
        (HistoryReplace, &[&["history", "replaceState"], &["window", "replaceState"], &["window", "history", "replaceState"]]),
        (LocationReload, &[&["reload"], &["Aether", "reload"], &["router", "reload"], &["navigation", "reload"], &["location", "reload"], &["window", "reload"], &["window", "location", "reload"]]),
        (LocationAssign, &[&["location", "assign"], &["window", "assign"], &["window", "location", "assign"]]),
        (LocationReplace, &[&["location", "replace"], &["window", "replace"], &["window", "location", "replace"]]),
        (Navigate, &[&["Aether", "navigate"], &["Aether", "push"], &["Aether", "replace"], &["Aether", "goto"], &["router", "navigate"], &["router", "push"], &["router", "replace"], &["router", "goto"], &["navigation", "navigate"], &["navigation", "push"], &["navigation", "replace"], &["navigation", "goto"], &["navigate"], &["goto"]]),
        (SetLocale, &[&["Aether", "i18n", "changeLanguage"], &["Aether", "setLocale"], &["changeLanguage"], &["i18n", "changeLanguage"], &["i18next", "changeLanguage"], &["setLocale"]]),
        (Focus, &[&["focus"], &["Aether", "focus"]]),
        (Select, &[&["select"], &["Aether", "select"]]),
        (Blur, &[&["blur"], &["Aether", "blur"]]),
        (ScrollIntoView, &[&["scrollIntoView"], &["Aether", "scrollIntoView"]]),
        (ScrollTo, &[&["scrollTo"], &["Aether", "scrollTo"]]),
        (ScrollBy, &[&["scrollBy"], &["Aether", "scrollBy"]]),
        (HapticsImpact, &[&["Haptics", "impactAsync"], &["impactAsync"]]),
        (HapticsNotification, &[&["Haptics", "notificationAsync"], &["notificationAsync"]]),
        (HapticsSelection, &[&["Haptics", "selectionAsync"], &["selectionAsync"]]),
        (Haptic, &[&["Aether", "haptics"], &["Aether", "haptic"], &["haptic"], &["navigator", "vibrate"]]),
        (ClipboardWrite, &[&["clipboard", "writeText"], &["clipboard", "write"], &["Aether", "clipboard", "writeText"], &["Aether", "clipboard", "write"], &["navigator", "clipboard", "writeText"], &["navigator", "clipboard", "write"], &["Clipboard", "setStringAsync"], &["Clipboard", "setString"], &["Clipboard", "writeText"], &["Clipboard", "write"], &["setStringAsync"], &["setString"]]),
        (ClipboardRead, &[&["clipboard", "readText"], &["clipboard", "read"], &["Aether", "clipboard", "readText"], &["Aether", "clipboard", "read"], &["navigator", "clipboard", "readText"], &["navigator", "clipboard", "read"], &["Clipboard", "getStringAsync"], &["Clipboard", "getString"], &["Clipboard", "readText"], &["Clipboard", "read"], &["getStringAsync"], &["getString"]]),
        (Share, &[&["share"], &["Aether", "share"], &["navigator", "share"]]),
        (CameraScan, &[&["camera", "scanQrCode"], &["camera", "scan"], &["Aether", "camera", "scanQrCode"], &["Aether", "camera", "scan"]]),
        (CameraCapture, &[&["camera", "capturePhoto"], &["camera", "takePhoto"], &["camera", "capture"], &["Aether", "camera", "capturePhoto"], &["Aether", "camera", "takePhoto"], &["Aether", "camera", "capture"]]),
        (CameraPick, &[&["camera", "pickImage"], &["camera", "pickPhoto"], &["camera", "pick"], &["Aether", "camera", "pickImage"], &["Aether", "camera", "pickPhoto"], &["Aether", "camera", "pick"]]),
        (CameraPermission, &[&["camera", "requestPermission"], &["camera", "requestCameraPermissionsAsync"], &["Aether", "camera", "requestPermission"], &["Aether", "camera", "requestCameraPermissionsAsync"], &["Camera", "requestCameraPermissionsAsync"], &["CameraView", "requestCameraPermissionsAsync"], &["requestCameraPermissionsAsync"]]),
        (Alert, &[&["alert"], &["window", "alert"], &["dialog", "alert"], &["Aether", "dialog", "alert"], &["Alert", "alert"]]),
        (Confirm, &[&["confirm"], &["window", "confirm"], &["dialog", "confirm"], &["Aether", "dialog", "confirm"]]),
        (DialogShow, &[&["dialog", "show"], &["Aether", "dialog", "show"]]),
        (HostFunction, &[&["Aether", "host"]]),
        (AuthSignIn, &[&["Aether", "auth", "signIn"]]),
        (AuthSignOut, &[&["Aether", "auth", "signOut"]]),
        (AuthSwitchAccount, &[&["Aether", "auth", "switchAccount"]]),
        (AuthRefresh, &[&["Aether", "auth", "refresh"]]),
        (NotificationsRequestPermission, &[&["Aether", "notifications", "requestPermission"], &["notifications", "requestPermission"]]),
        (NotificationsRegister, &[&["Aether", "notifications", "register"], &["notifications", "register"]]),
        (NotificationsUnregister, &[&["Aether", "notifications", "unregister"], &["notifications", "unregister"]]),
    ];
    let mut spellings = 0;
    for (cmd, paths) in families {
        for path in *paths {
            assert_eq!(command_table::lookup(path), Some(*cmd), "{path:?}");
            spellings += 1;
        }
    }
    assert_eq!(
        spellings,
        command_table::COMMANDS.len(),
        "the table has rows no family here spells"
    );
}

/// A target that names no node the compiler knows is not a native command's
/// target (§5: `focus(someVar)` used to become a `FocusNode` aimed at a node
/// literally named `someVar`, and a member `scrollTo` on such a receiver
/// scrolled the window). A constant bound to an id is the id; a state value,
/// a handler parameter's member, or a ref before its `ref={..}` is not, and
/// the handler takes the script tier -- with `AE2104` where the call could
/// be nothing but a scroll of that target, silently where a bare `focus` or
/// `select` may be a helper by that name. A function the author wrote by a
/// command's name is theirs (5.2).
#[test]
fn a_target_that_names_no_node_is_not_a_native_command() {
    let tsx = r#"
            import { useRef, useState } from 'react';
            const FIELD = 'email';
            export default function App() {
                const laterRef = useRef(null);
                const [picked, setPicked] = useState('');
                const select = (id) => setPicked(id);
                return (
                    <Box id="root">
                        <Button id="const" onClick={() => focus(FIELD)} />
                        <Button id="helper" onClick={() => select('a')} />
                        <Button id="state" onClick={() => Aether.focus(picked)} />
                        <Button id="member" onClick={(e) => e.currentTarget.scrollTo({ top: 0 })} />
                        <Button id="window" onClick={() => window.scrollTo({ top: 0 })} />
                        <Button id="scroll" onClick={() => Aether.scrollTo(picked, { top: 0 })} />
                        <Button id="forward" onClick={() => laterRef.current.focus()} />
                        <Input id="later" ref={laterRef} />
                        <Button id="known" onClick={() => laterRef.current.focus()} />
                        <Button id="scroll_arr" onClick={() => Aether.scrollTo([picked] as any, { top: 0 })} />
                    </Box>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let pb = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("target.tsx"),
        &mut sink,
        CompilerProfile::Parity,
    )
    .unwrap_or_else(|_| {
        panic!(
            "warnings do not abort a parity compile: {:?}",
            sink.diagnostics().iter().map(|d| (&d.code, &d.message)).collect::<Vec<_>>()
        )
    });
    let screen = UIScreen::parse(&pb).expect("parse");
    let root = screen.root();

    let constant = typed_command_of(&root, 0).expect("a constant bound to an id is the id");
    assert_eq!(constant.r#type(), CommandType::FocusNode);
    assert_eq!(constant.focus_node_params().target_node_id().to_str().unwrap(), "email");
    let helper = typed_command_of(&root, 1).expect("`select` is inlined as the author's helper");
    assert_eq!(
        helper.r#type(),
        CommandType::SetState,
        "`select` is the author's function, not the native SelectNode"
    );
    assert_eq!(helper.set_state_params().key().to_str().unwrap(), "picked");
    let dyn_focus =
        typed_command_of(&root, 2).expect("a scalar state target lowers to target_node_id_expr");
    assert_eq!(dyn_focus.r#type(), CommandType::FocusNode);
    assert!(dyn_focus.focus_node_params().has_target_node_id_expr());
    assert!(
        typed_command_of(&root, 3).is_none(),
        "the event's target names no node the compiler knows"
    );
    let window = typed_command_of(&root, 4).expect("`window` is the window");
    assert_eq!(window.r#type(), CommandType::ScrollNode);
    assert_eq!(window.scroll_node_params().target_node_id().to_str().unwrap(), "");
    let dyn_scroll = typed_command_of(&root, 5)
        .expect("a scalar state scroll target lowers to target_node_id_expr");
    assert_eq!(dyn_scroll.r#type(), CommandType::ScrollNode);
    assert!(dyn_scroll.scroll_node_params().has_target_node_id_expr());
    assert!(
        typed_command_of(&root, 6).is_none(),
        "a ref is not attached until its `ref={{..}}` is lowered"
    );
    let known = typed_command_of(&root, 8).expect("the same ref, once attached");
    assert_eq!(known.r#type(), CommandType::FocusNode);
    assert_eq!(known.focus_node_params().target_node_id().to_str().unwrap(), "later");
    assert!(typed_command_of(&root, 9).is_none(), "a non-scalar scroll target is refused");

    let refusals: Vec<&String> =
        sink.diagnostics().iter().filter(|d| d.code == "AE2104").map(|d| &d.message).collect();
    assert_eq!(refusals.len(), 1, "{refusals:?}");
    assert!(refusals[0].starts_with("The scroll target is an array"), "{}", refusals[0]);
    assert!(sink.diagnostics().iter().all(|d| d.code != "AE2105"), "{:?}", sink.diagnostics());
}

/// A prop or a bare setter by a command's name is the author's, as a
/// helper is (5.2). `<Row select={..} />` calling `select('a')` inside
/// `Row` used to become the native select of the node `a`, and a setter
/// named `navigate` the navigation. A prop passed a *name* is what the
/// caller bound: `navigate={goTo}` with `const goTo = useNavigate()` is
/// the router still.
#[test]
fn a_prop_or_setter_by_a_commands_name_is_the_authors() {
    let tsx = r#"
            import { useState } from 'react';
            function Row({ select }) { return <Button onTap={() => select('a')}>row</Button>; }
            function Nav({ navigate }) { return <Button onTap={() => navigate('/x')}>nav</Button>; }
            export default function App() {
                const [picked, setPicked] = useState('');
                const [route, navigate] = useState('/');
                const goTo = useNavigate();
                return (
                    <VStack id="root">
                        <Row select={(id) => setPicked(id)} />
                        <Row select={setPicked} />
                        <Button id="setter" onTap={() => navigate('/y')}>setter</Button>
                        <Nav navigate={goTo} />
                        <Box id="a" />
                    </VStack>
                );
            }
        "#;
    let mut sink = DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("names.tsx"), &mut sink).unwrap_or_else(|_| {
        panic!("{:?}", sink.diagnostics().iter().map(|d| (&d.code, &d.message)).collect::<Vec<_>>())
    });
    let screen = UIScreen::parse(&pb).expect("parse");
    let root = screen.root();

    // A prop passed a callback is that callback, inlined.
    let callback = typed_command_of(&root, 0).expect("`select` is the caller's arrow");
    assert_eq!(
        callback.r#type(),
        CommandType::SetState,
        "`select` is the prop, not the native select"
    );
    assert_eq!(callback.set_state_params().key().to_str().unwrap(), "picked");
    // A prop passed a setter is the setter.
    let passed = typed_command_of(&root, 1).expect("`select` is the caller's setter");
    assert_eq!(passed.r#type(), CommandType::SetState);
    assert_eq!(passed.set_state_params().key().to_str().unwrap(), "picked");
    // A setter by a command's name is the setter.
    let setter = typed_command_of(&root, 2).expect("`navigate` is the setter of `route`");
    assert_eq!(setter.r#type(), CommandType::SetState);
    assert_eq!(setter.set_state_params().key().to_str().unwrap(), "route");
    // A prop passed the router is the router.
    let nav = typed_command_of(&root, 3).expect("`navigate` is the caller's router");
    assert_eq!(nav.r#type(), CommandType::Navigate, "{nav:?}");
}

#[test]
fn whole_number_literals_outside_i64_emit_double_without_saturating() {
    let tsx = r#"
        export default function App() {
            const [v, setV] = useState(0);
            return (
                <VStack id="root">
                    <Button id="big" onTap={() => setV(1e21)}>big</Button>
                    <Button id="neg" onTap={() => setV(-1e21)}>neg</Button>
                    <Button id="pow63" onTap={() => setV(9223372036854775808)}>pow63</Button>
                    <Button id="pow53" onTap={() => setV(9007199254740993)}>pow53</Button>
                    <Button id="negzero" onTap={() => setV(-0.0)}>negzero</Button>
                    <Text id="cel_pow63">{9223372036854775808 + v}</Text>
                    <Svg id="svg" width={100} height={100}>
                        <Circle cx={9223372036854775808} cy={1e21} r={10} />
                    </Svg>
                </VStack>
            );
        }
    "#;
    let pb = compile_str(tsx).expect("compiles");
    let screen = UIScreen::parse(&pb).expect("parse");
    let root = screen.root();

    let lv_of = |idx: usize| {
        let cmd = typed_command_of(&root, idx).expect("typed SetState command");
        assert_eq!(cmd.r#type(), CommandType::SetState);
        cmd.set_state_params().value()
    };

    // 1e21 -> double_value(1e21)
    let big = lv_of(0);
    assert!(!big.has_int_value(), "1e21 must not saturate to int_value");
    assert!(big.has_double_value());
    assert_eq!(big.double_value(), 1e21);

    // -1e21 -> double_value(-1e21)
    let neg = lv_of(1);
    assert!(!neg.has_int_value(), "-1e21 must not saturate to int_value");
    assert!(neg.has_double_value());
    assert_eq!(neg.double_value(), -1e21);

    // 2^63 (9223372036854775808) -> double_value(9223372036854775808.0)
    let pow63 = lv_of(2);
    assert!(!pow63.has_int_value(), "2^63 must not saturate to i64::MAX");
    assert!(pow63.has_double_value());
    assert_eq!(pow63.double_value(), 9223372036854775808.0);

    // 9007199254740993 (parses to 2^53 = 9007199254740992.0 as f64) -> int_value(9007199254740992)
    let pow53 = lv_of(3);
    assert!(pow53.has_int_value(), "2^53 fits in i64");
    assert_eq!(pow53.int_value(), 9007199254740992);

    // -0.0 -> int_value(0)
    let negzero = lv_of(4);
    assert!(negzero.has_int_value());
    assert_eq!(negzero.int_value(), 0);

    // CEL expression literal 9223372036854775808 -> double_value, not saturated int64_value
    let text_node = root.children().get(5).unwrap();
    let binding = text_node.state_bindings().get(0).unwrap();
    let lhs = binding.ast().call_expr().args().get(0).unwrap();
    assert!(!lhs.const_expr().has_int64_value(), "CEL 2^63 literal must not saturate to i64::MAX");
    assert_eq!(lhs.const_expr().double_value(), 9223372036854775808.0);

    // SVG attribute numeric literal 9223372036854775808 -> double_value
    let svg_node = root.children().get(6).unwrap();
    let circle = svg_node.svg_element().children().get(0).unwrap();
    let cx = circle.cx();
    assert!(
        !cx.const_expr().has_int64_value(),
        "SVG cx 2^63 literal must not saturate to i64::MAX"
    );
    assert_eq!(cx.const_expr().double_value(), 9223372036854775808.0);
}

/// React reads every state value of a handler as the render had it, so
/// `setA(b); setB(a)` swaps and `setN(n + 1); setN(n + 1)` adds one. The
/// typed commands run in order against the live store: a key read after a
/// setter wrote it is copied into a scratch key right before the write,
/// and the later read reads the copy. A lone `setN(n + 1)` needs no copy,
/// and an updater's parameter is the live value.
#[test]
fn typed_handlers_read_state_as_the_render_had_it() {
    let tsx = r#"
            export default function App() {
                const [a, setA] = useState(1);
                const [b, setB] = useState(2);
                const [n, setN] = useState(0);
                return (
                    <Box id="root">
                        <Button id="swap" onTap={() => { setA(b); setB(a); }}>swap</Button>
                        <Button id="twice" onTap={() => { setN(n + 1); setN(n + 1); }}>twice</Button>
                        <Button id="once" onTap={() => setN(n + 1)}>once</Button>
                        <Button id="updaters" onTap={() => { setN(c => c + 1); setN(c => c + 1); }}>up</Button>
                    </Box>
                );
            }
        "#;
    let pb = compile_str(tsx).expect("compiles");
    let screen = UIScreen::parse(&pb).expect("parse");
    let root = screen.root();
    let commands = |i: usize| -> Vec<(String, String)> {
        let node = root.children().get(i).unwrap();
        let action = node.actions().get(0).unwrap();
        assert!(action.script_payload().is_empty(), "{:?}", action.script_payload());
        action
            .commands()
            .iter()
            .map(|cmd| {
                assert_eq!(cmd.r#type(), layout_rust_proto::CommandType::SetState);
                let p = cmd.set_state_params();
                (p.key().to_str().unwrap().to_string(), format!("{:?}", p.value_expr()))
            })
            .collect()
    };

    let swap = commands(0);
    assert_eq!(swap.len(), 3, "{swap:?}");
    assert_eq!(swap[0].0, "_ae_snap_a");
    assert!(swap[0].1.contains("\"a\""), "{swap:?}");
    assert_eq!(swap[1].0, "a");
    assert!(swap[1].1.contains("\"b\""), "{swap:?}");
    assert_eq!(swap[2].0, "b");
    assert!(swap[2].1.contains("_ae_snap_a"), "{swap:?}");

    let twice = commands(1);
    assert_eq!(twice.len(), 3, "{twice:?}");
    assert_eq!(twice[0].0, "_ae_snap_n");
    assert!(!twice[1].1.contains("_ae_snap_n"), "{twice:?}");
    assert!(twice[2].1.contains("_ae_snap_n"), "{twice:?}");

    assert_eq!(commands(2).len(), 1);
    let updaters = commands(3);
    assert_eq!(updaters.len(), 2, "{updaters:?}");
    assert!(updaters.iter().all(|(key, expr)| key == "n" && !expr.contains("_ae_snap")));
}

/// The one `SetState` a button's tap lowers to.
fn only_set_state(
    root: &layout_rust_proto::UINodeView<'_>,
    index: usize,
) -> layout_rust_proto::Command {
    let node = root.children().get(index).unwrap();
    assert_eq!(node.actions().len(), 1, "{}: {:?}", node.id().to_str().unwrap(), node.actions());
    let action = node.actions().get(0).unwrap();
    assert_eq!(action.commands().len(), 1, "{:?}", action);
    let cmd = action.commands().get(0).unwrap();
    assert_eq!(cmd.r#type(), layout_rust_proto::CommandType::SetState);
    cmd.to_owned()
}

/// A setter given an array or object literal made of literals stores it as a
/// static native `list_value` / `struct_value` (it used to be CEL building
/// the list at run time, and a scalar field could not carry it at all); one
/// with anything computed inside keeps the CEL.
#[test]
fn set_state_with_a_static_array_or_object_is_a_static_native_value() {
    let tsx = r#"
            export default function App() {
                const [items, setItems] = useState([]);
                const [obj, setObj] = useState({});
                const [n, setN] = useState(0);
                return (
                    <Box id="root">
                        <Button id="list" onTap={() => setItems([{ id: "a", n: 1, x: 1.5, tags: ["t"] }, { id: "b", n: 2, x: -0.5, tags: [] }])}>a</Button>
                        <Button id="object" onTap={() => setObj({ a: 1, b: [2.5, "s", true, null], c: {} })}>b</Button>
                        <Button id="empty" onTap={() => setItems([])}>c</Button>
                        <Button id="dynamic" onTap={() => setItems([...items, { id: "c" }])}>d</Button>
                        <Button id="named" onTap={() => setItems([n])}>e</Button>
                        <Button id="member" onTap={() => { state.items = [1, 2]; }}>f</Button>
                        <Button id="text" onTap={() => setItems("[1]")}>g</Button>
                    </Box>
                );
            }
        "#;
    let pb = compile_str(tsx).expect("compiles");
    let screen = UIScreen::parse(&pb).expect("parse");
    let root = screen.root();
    let json = |cmd: &layout_rust_proto::Command| {
        let sp = cmd.set_state_params();
        assert!(sp.has_value() && !sp.has_value_expr(), "static value expected: {sp:?}");
        assert!(!sp.value().has_string_value(), "no JSON text: {sp:?}");
        aether_literal_json::literal_value_to_json(&sp.value())
    };

    let list = only_set_state(&root, 0);
    assert_eq!(list.set_state_params().key().to_str().unwrap(), "items");
    assert!(list.set_state_params().value().has_list_value());
    assert_eq!(
        json(&list),
        serde_json::json!([
            { "id": "a", "n": 1, "x": 1.5, "tags": ["t"] },
            { "id": "b", "n": 2, "x": -0.5, "tags": [] }
        ])
    );
    // Ints stay ints and doubles doubles inside the list.
    let first = list.set_state_params().value().list_value().items().get(0).unwrap();
    let fields = first.struct_value().fields();
    assert!(fields.get("n").unwrap().has_int_value());
    assert!(fields.get("x").unwrap().has_double_value());

    let object = only_set_state(&root, 1);
    assert!(object.set_state_params().value().has_struct_value());
    assert_eq!(json(&object), serde_json::json!({ "a": 1, "b": [2.5, "s", true, null], "c": {} }));

    let empty = only_set_state(&root, 2);
    assert!(empty.set_state_params().value().has_list_value());
    assert_eq!(json(&empty), serde_json::json!([]));

    for index in [3, 4] {
        // Computed leaves keep the runtime: the CEL that builds the value, or
        // the script tier -- never a static value.
        let node = root.children().get(index).unwrap();
        for action in node.actions().iter() {
            for cmd in action.commands().iter() {
                let sp = cmd.set_state_params();
                assert!(!sp.has_value(), "computed leaves are not static: {sp:?}");
            }
        }
    }

    let member = only_set_state(&root, 5);
    assert_eq!(json(&member), serde_json::json!([1, 2]));

    // A string that looks like JSON is a string.
    let text = only_set_state(&root, 6);
    let sp = text.set_state_params();
    assert!(sp.value().has_string_value(), "{sp:?}");
    assert_eq!(sp.value().string_value().to_str().unwrap(), "[1]");
}

/// `Aether.host(id, args?)` is `INVOKE_HOST_FUNCTION`: a literal id, and each argument as the
/// CEL that computes it. An id that is not a literal takes the script tier.
#[test]
fn host_function_calls_lower_to_invoke_host_function() {
    let tsx = r#"
        import { useState } from 'react';
        export default function App() {
            const [name, setName] = useState('opened');
            const id = Math.random() > 0.5 ? 'a.b' : 'c.d';
            return (
                <Box id="root">
                    <Button id="bare" onClick={() => Aether.host('aether.devHost.resetOrigins')} />
                    <Button id="args" onClick={() => Aether.host('acme.log', { name, count: 2 })} />
                    <Button id="dynamic" onClick={() => Aether.host(id)} />
                </Box>
            );
        }
    "#;
    let pb = compile_str(tsx).expect("compiles");
    let screen = UIScreen::parse(&pb).expect("parse");
    let root = screen.root();

    let bare = typed_command_of(&root, 0).expect("bare call");
    assert_eq!(bare.r#type(), CommandType::InvokeHostFunction);
    let p = bare.invoke_host_function_params();
    assert_eq!(p.function_id().to_str().unwrap(), "aether.devHost.resetOrigins");
    assert_eq!(p.args().len(), 0);

    let with_args = typed_command_of(&root, 1).expect("call with arguments");
    let p = with_args.invoke_host_function_params();
    assert_eq!(p.function_id().to_str().unwrap(), "acme.log");
    assert_eq!(p.args().len(), 2);
    assert!(p.args().get("name").is_some());
    assert!(p.args().get("count").is_some());

    assert!(typed_command_of(&root, 2).is_none(), "a computed id is not a native command");
}

#[test]
fn set_locale_and_use_translation_lowerings() {
    let tsx = r#"
        import { useState } from 'react';
        import { useTranslation } from 'react-i18next';
        export default function App() {
            const { i18n, ready } = useTranslation();
            const [nextLocale, setNextLocale] = useState('de-DE');
            return (
                <Box id="root">
                    <Button id="static" onClick={() => i18n.changeLanguage('ja')} />
                    <Button id="dynamic" onClick={() => i18n.changeLanguage(nextLocale)} />
                    <Button id="reset" onClick={() => i18n.changeLanguage('')} />
                    <Button id="aether" onClick={() => Aether.setLocale('ar_EG')} />
                    <Text id="lang">{i18n.language}</Text>
                    <Text id="resolved">{i18n.resolvedLanguage}</Text>
                    <Text id="dir">{i18n.dir()}</Text>
                    <Text id="dir-ar">{i18n.dir('ar-EG')}</Text>
                    <Text id="ready">{ready ? 'yes' : 'no'}</Text>
                    <Text id="device">{navigator.language}</Text>
                </Box>
            );
        }
    "#;
    let pb = compile_str(tsx).expect("compiles");
    let screen = UIScreen::parse(&pb).expect("parse");
    let root = screen.root();

    let static_cmd = typed_command_of(&root, 0).expect("static changeLanguage");
    assert_eq!(static_cmd.r#type(), CommandType::SetLocale);
    assert_eq!(static_cmd.set_locale_params().locale().to_str().unwrap(), "ja");
    assert!(!static_cmd.set_locale_params().has_locale_expr());

    let dynamic_cmd = typed_command_of(&root, 1).expect("dynamic changeLanguage");
    assert_eq!(dynamic_cmd.r#type(), CommandType::SetLocale);
    assert!(dynamic_cmd.set_locale_params().has_locale_expr());

    let reset_cmd = typed_command_of(&root, 2).expect("reset changeLanguage");
    assert_eq!(reset_cmd.r#type(), CommandType::SetLocale);
    assert_eq!(reset_cmd.set_locale_params().locale().to_str().unwrap(), "");
    assert!(!reset_cmd.set_locale_params().has_locale_expr());

    let aether_cmd = typed_command_of(&root, 3).expect("Aether.setLocale");
    assert_eq!(aether_cmd.r#type(), CommandType::SetLocale);
    assert_eq!(aether_cmd.set_locale_params().locale().to_str().unwrap(), "ar-EG");

    let lang_node = root.children().get(4).unwrap();
    let lang_bind = lang_node.state_bindings().get(0).unwrap();
    assert_eq!(lang_bind.ast().ident_expr().name().to_str().unwrap(), "sys.locale");

    let resolved_node = root.children().get(5).unwrap();
    let resolved_bind = resolved_node.state_bindings().get(0).unwrap();
    assert_eq!(resolved_bind.ast().ident_expr().name().to_str().unwrap(), "sys.locale");

    let dir_node = root.children().get(6).unwrap();
    let dir_bind = dir_node.state_bindings().get(0).unwrap();
    assert_eq!(dir_bind.ast().ident_expr().name().to_str().unwrap(), "sys.dir");

    let dir_ar_node = root.children().get(7).unwrap();
    let dir_ar_text = if !dir_ar_node.text_value().is_empty() {
        dir_ar_node.text_value().to_str().unwrap().to_string()
    } else {
        dir_ar_node
            .state_bindings()
            .get(0)
            .unwrap()
            .ast()
            .const_expr()
            .string_value()
            .to_str()
            .unwrap()
            .to_string()
    };
    assert_eq!(dir_ar_text, "rtl");

    // `ready` is `true` at build time, so the ternary folds to its branch.
    let ready_node = root.children().get(8).unwrap();
    assert_eq!(ready_node.text_value().to_str().unwrap(), "yes");

    let device_node = root.children().get(9).unwrap();
    let device_bind = device_node.state_bindings().get(0).unwrap();
    assert_eq!(device_bind.ast().ident_expr().name().to_str().unwrap(), "sys.deviceLocale");
}

#[test]
fn test_local_handler_const_and_if_else_set_state_lower_to_typed_commands() {
    let tsx = r#"
        export default function App() {
            const [count, setCount] = useState(0);
            const [mode, setMode] = useState('idle');
            const nextCount = useMemo(() => count + 1, [count]);
            const handleReset = useCallback(() => {
                setCount(0);
                setMode('idle');
            }, []);
            const handleStep = useCallback(() => {
                setCount(nextCount >= 10 ? 0 : nextCount);
                setMode(nextCount >= 10 ? 'wrapped' : 'counting');
            }, [nextCount]);
            return (
                <HStack id="root">
                    <Button id="reset" onTap={handleReset}>Reset</Button>
                    <Button id="step" onTap={handleStep}>Step</Button>
                </HStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink_profile_scripting_and_trust(
        tsx,
        Path::new("local_handlers.tsx"),
        &mut sink,
        CompilerProfile::Strict,
        false,
        true,
    )
    .unwrap_or_else(|_| panic!("{:?}", sink.diagnostics()));
    assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
    let screen = UIScreen::parse(&pb).expect("Protobuf parse failed");
    let root = screen.root();
    let reset_btn = root.children().get(0).unwrap();
    let step_btn = root.children().get(1).unwrap();
    assert_eq!(reset_btn.actions().get(0).unwrap().commands().len(), 2);
    // `nextCount` is the render's `count + 1`, and `setMode` reads it after
    // `setCount` wrote `count`: the count is copied first and read back.
    let step_cmds = step_btn.actions().get(0).unwrap().commands();
    assert_eq!(step_cmds.len(), 3);
    assert_eq!(
        step_cmds.get(0).unwrap().set_state_params().key().to_str().unwrap(),
        "_ae_snap_count"
    );
    assert!(format!("{:?}", step_cmds.get(2).unwrap().set_state_params().value_expr())
        .contains("_ae_snap_count"));
    for cmd in step_cmds.iter() {
        assert_eq!(cmd.r#type(), layout_rust_proto::CommandType::SetState);
        assert!(cmd.set_state_params().has_value_expr());
    }
}

/// The typed commands and the script of the first action of the root's
/// `i`th child.
pub(super) fn tiers_of(
    root: &layout_rust_proto::UINodeView<'_>,
    i: usize,
) -> (Vec<layout_rust_proto::Command>, String) {
    let node = root.children().get(i).unwrap();
    let action = node.actions().get(0).unwrap_or_else(|| panic!("child {i} has no action"));
    let cmds = action.commands().iter().map(|cmd| cmd.to_owned()).collect();
    (cmds, action.script_payload().to_str().unwrap().to_string())
}

/// Shapes whose typed form would not do what the handler does keep the
/// script tier: a `let` read by a deferred callback, a capability check whose branches
/// differ, promise chains the action's callback lists cannot express (a `.then` after the
/// `.catch`, a read of the error besides its message, a `fetch` without its ok-check), a `$`
/// replacement (JavaScript expands it; the evaluators do not), and `onKeyDown` handlers that are
/// not exactly an Enter guard or sit in a `<textarea>`.
#[test]
fn audit_unsound_handler_shapes_keep_the_script_tier() {
    let tsx = r#"
            export default function App() {
                const [n, setN] = useState(0);
                const [msg, setMsg] = useState("");
                const [s, setS] = useState("abc");
                return (
                    <Box id="root">
                        <Button id="let" onTap={() => { let x = n + 1; Aether.dispatchAction("/api/x", {}).then(() => setN(x)); }}>b</Button>
                        <Button id="detect" onTap={() => navigator.share ? navigator.share({ title: "a" }) : Aether.navigate("/x")}>d</Button>
                        <Button id="then_after_catch" onTap={() => Aether.dispatchAction("/api/x", {}).catch(() => setN(1)).then(() => setN(2))}>f</Button>
                        <Button id="error_code" onTap={() => Aether.dispatchAction("/api/x", {}).catch((err) => setMsg(err.code))}>g</Button>
                        <Button id="dollar" onTap={() => setS(s.replace(/a/g, "$&!"))}>h</Button>
                        <Input id="any_key" onKeyDown={(e) => setN(n + 1)} />
                        <textarea id="area" onKeyDown={(e) => { if (e.key === "Enter") setN(0); }} />
                        <Button id="fetch" onTap={() => fetch("/api/x").then(() => setN(1))}>i</Button>
                        <Button id="else_key" onKeyDown={(e) => { if (e.key === "Enter") setN(0); else setN(1); }}>j</Button>
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("unsound.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{}", sink.to_text()));
    let screen = UIScreen::parse(&pb).expect("parse");
    let root = screen.root();
    for i in 0..9 {
        let id = root.children().get(i).unwrap().id().to_str().unwrap().to_string();
        let (cmds, script) = tiers_of(&root, i);
        assert!(cmds.is_empty(), "{id}: expected the script tier, got {cmds:?}");
        assert!(!script.is_empty(), "{id}: expected a script");
    }
}

/// The sound neighbours of those shapes lower: an exact Enter guard (the
/// guard dropped), a `const` read after a write of its key (snapshotted),
/// a capability check whose branches are the same command, a caught
/// error's message (the action's error key), and a literal replacement.
#[test]
fn audit_sound_handler_shapes_lower_to_commands() {
    let tsx = r#"
            export default function App() {
                const [n, setN] = useState(0);
                const [m, setM] = useState(0);
                const [msg, setMsg] = useState("");
                const [s, setS] = useState("abc");
                return (
                    <Box id="root">
                        <Input id="enter" onKeyDown={(e) => { if (e.key === "Enter") { setN(n + 1); } }} />
                        <Button id="stale" onTap={() => { setN(5); const twice = n * 2; setM(twice); }}>a</Button>
                        <Button id="detect" onTap={() => navigator.share ? navigator.share({ title: "a" }) : Aether.share({ title: "a" })}>b</Button>
                        <Button id="message" onTap={() => Aether.dispatchAction("/api/x", {}).then(() => setN(1)).catch((err) => setMsg(err.message))}>c</Button>
                        <Button id="literal" onTap={() => setS(s.replace(/a/g, "b"))}>d</Button>
                        <Button id="let_ssa" onTap={() => { let x = n + 1; setN(x); }}>e</Button>
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("sound.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{}", sink.to_text()));
    let screen = UIScreen::parse(&pb).expect("parse");
    let root = screen.root();
    let typed = |i: usize| {
        let (cmds, script) = tiers_of(&root, i);
        assert!(script.is_empty() && !cmds.is_empty(), "child {i}: script {script:?}");
        cmds
    };

    let enter = typed(0);
    assert_eq!(enter.len(), 1, "{enter:?}");
    assert_eq!(enter[0].set_state_params().key().to_str().unwrap(), "n");

    let stale = typed(1);
    let keys: Vec<String> = stale
        .iter()
        .map(|cmd| cmd.set_state_params().key().to_str().unwrap().to_string())
        .collect();
    assert_eq!(keys, ["_ae_snap_n", "n", "m"], "{stale:?}");
    assert!(format!("{:?}", stale[2].set_state_params().value_expr()).contains("_ae_snap_n"));

    let detect = typed(2);
    assert_eq!(detect.len(), 1);
    assert_eq!(detect[0].r#type(), CommandType::Share);

    let message = typed(3);
    assert_eq!(message.len(), 1);
    let sap = message[0].server_action_params();
    assert_eq!(sap.error_state_key().to_str().unwrap(), "__ae_action_error");
    assert_eq!(sap.on_success().len(), 1);
    let on_error = sap.on_error().get(0).unwrap();
    assert!(format!("{:?}", on_error.set_state_params().value_expr()).contains("__ae_action_error"));

    assert_eq!(typed(4).len(), 1);
    assert_eq!(typed(5).len(), 1);
}

/// A `fetch` chain whose `.catch` reads `err.message` lowers: `on_error`
/// starts by writing the ok-check's thrown message to the error key, guarded
/// on an HTTP status so a network failure keeps the runtime's message, and
/// `res.status` reads the status key. A chain that never reads the message
/// accepts any throw. Thrown values with no typed form and other response
/// members keep the script tier.
#[test]
fn fetch_ok_check_thrown_message_lowers_to_the_error_key() {
    let tsx = r#"
            export default function App() {
                const [msg, setMsg] = useState("");
                const [n, setN] = useState(0);
                return (
                    <Box id="root">
                        <Button id="literal" onTap={() => fetch("/api/x").then((res) => { if (!res.ok) throw new Error("Save failed"); }).catch((err) => setMsg(err.message))}>a</Button>
                        <Button id="template" onTap={() => fetch("/api/x").then((r) => { if (!r.ok) throw new Error(`HTTP ${r.status} oops`); }).catch((e) => setMsg(`❌ ${e.message}`))}>b</Button>
                        <Button id="unread" onTap={() => fetch("/api/x").then((r) => { if (!r.ok) throw r; }).catch(() => setN(1))}>c</Button>
                        <Button id="status_text" onTap={() => fetch("/api/x").then((r) => { if (!r.ok) throw new Error(r.statusText); }).catch((e) => setMsg(e.message))}>d</Button>
                        <Button id="template_text" onTap={() => fetch("/api/x").then((r) => { if (!r.ok) throw new Error(`${r.statusText}`); }).catch((e) => setMsg(e.message))}>e</Button>
                        <Button id="not_error" onTap={() => fetch("/api/x").then((r) => { if (!r.ok) throw "bad"; }).catch((e) => setMsg(e.message))}>f</Button>
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("fetch_errors.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{}", sink.to_text()));
    let screen = UIScreen::parse(&pb).expect("parse");
    let root = screen.root();
    let action = |i: usize| {
        let (cmds, script) = tiers_of(&root, i);
        assert!(script.is_empty(), "child {i}: script {script:?}");
        assert_eq!(cmds.len(), 1, "child {i}: {cmds:?}");
        cmds.into_iter().next().unwrap()
    };

    for i in [0, 1] {
        let cmd = action(i);
        let sap = cmd.server_action_params();
        assert_eq!(sap.error_state_key().to_str().unwrap(), "__ae_action_error");
        assert_eq!(sap.on_error().len(), 2, "child {i}");
        let first = sap.on_error().get(0).unwrap();
        assert_eq!(first.set_state_params().key().to_str().unwrap(), "__ae_action_error");
        let value = format!("{:?}", first.set_state_params().value_expr());
        assert!(value.contains("__ae_action_error_status"), "child {i}: {value}");
        assert!(value.contains("_?_:_") && value.contains("_!=_"), "child {i}: {value}");
        assert!(!value.contains("$response"), "child {i}: {value}");
        let thrown = if i == 0 { "Save failed" } else { " oops" };
        assert!(value.contains(thrown), "child {i}: {value}");
    }

    let unread = action(2);
    assert_eq!(unread.server_action_params().on_error().len(), 1);
    assert!(unread.server_action_params().error_state_key().to_str().unwrap().is_empty());

    for i in 3..6 {
        let (cmds, script) = tiers_of(&root, i);
        assert!(cmds.is_empty(), "child {i}: expected the script tier, got {cmds:?}");
        assert!(!script.is_empty(), "child {i}: expected a script");
    }
}

/// `toSpliced` and the mutable reorder idiom lower to `slice` / `size` /
/// `max` with JavaScript's index rules -- no evaluator implements a
/// `toSpliced` function -- so a negative start counts from the end.
#[test]
fn audit_splices_lower_to_list_operations() {
    let tsx = r#"
            export default function App() {
                const [items, setItems] = useState(["a", "b", "c"]);
                const [from, setFrom] = useState(0);
                const [to, setTo] = useState(2);
                return (
                    <Box id="root">
                        <Button id="tail" onTap={() => setItems(items.toSpliced(-1, 1))}>a</Button>
                        <Button id="reorder" onTap={() => { const next = [...items]; const [moved] = next.splice(from, 1); next.splice(to, 0, moved); setItems(next); }}>b</Button>
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("splice.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{}", sink.to_text()));
    let screen = UIScreen::parse(&pb).expect("parse");
    let root = screen.root();
    for i in 0..2 {
        let (cmds, script) = tiers_of(&root, i);
        assert!(script.is_empty(), "child {i}: {script:?}");
        assert_eq!(cmds.len(), 1, "child {i}: {cmds:?}");
        let value = format!("{:?}", cmds[0].set_state_params().value_expr());
        assert!(!value.contains("toSpliced"), "child {i}: {value}");
        assert!(value.contains("\"slice\"") && value.contains("\"max\""), "child {i}: {value}");
    }
}

/// The Enter-guarded `onKeyDown` of the TodoMVC route: the guard reads the
/// event path `$event.key`, and the body helper's guarded writes read
/// `todoInput` after an earlier write of `todoList` only through the
/// render's values. A pair of updaters reads the live value both times.
#[test]
fn audit_enter_key_helper_and_updaters_lower_to_commands() {
    let tsx = r#"
            export default function App() {
                const [todoInput, setTodoInput] = useState('');
                const [todoList, setTodoList] = useState([{ id: "a", text: "b", completed: false }]);
                const [n, setN] = useState(0);
                const todos = todoList;
                const handleAddTodo = () => {
                    const text = todoInput.trim();
                    if (text.length > 0 && todos.length < 24) {
                        setTodoList([...todos, { id: `todo_${Date.now()}`, text, completed: false }]);
                        setTodoInput('');
                    }
                };
                return (
                    <Box id="root">
                        <Input id="enter" onKeyDown={(e) => { if (e.key === "Enter") { handleAddTodo(); } }} />
                        <Button id="updaters" onTap={() => { setN(c => c + 1); setN(c => c + 1); }}>up</Button>
                        <Input id="other" onKeyDown={(e) => { if (e.key === "Escape") { setN(0); } }} />
                    </Box>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("enter.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{}", sink.to_text()));
    let screen = UIScreen::parse(&pb).expect("parse");
    let root = screen.root();

    let (enter, script) = tiers_of(&root, 0);
    assert!(script.is_empty(), "{script:?}");
    let keys: Vec<String> = enter
        .iter()
        .map(|cmd| cmd.set_state_params().key().to_str().unwrap().to_string())
        .collect();
    assert_eq!(keys, ["_ae_snap_todoList", "todoList", "todoInput"], "{enter:?}");

    let (updaters, script) = tiers_of(&root, 1);
    assert!(script.is_empty(), "{script:?}");
    assert_eq!(updaters.len(), 2, "{updaters:?}");
    for cmd in &updaters {
        assert!(!format!("{:?}", cmd.set_state_params().value_expr()).contains("_ae_snap"));
    }

    let (other, script) = tiers_of(&root, 2);
    assert!(other.is_empty() && !script.is_empty(), "{other:?}");
}

#[test]
fn dialog_buttons_lower_to_labels_and_deferred_command_lists() {
    // React Native's button list: the first confirms, the second cancels.
    // Each button's handler is a nested list the client runs after the
    // dialog is answered -- a function reference, an inline arrow, or an
    // empty arrow that is no commands at all.
    let tsx = r#"
            export default function App() {
                const [result, setResult] = useState('none');
                const onSave = () => { setResult('saved'); Aether.haptics('success'); };
                return (
                    <VStack>
                        <Button id="two" onTap={() => Aether.dialog.show('Unsaved', 'Save?', [
                            {text: 'Save', action: onSave},
                            {text: 'Discard', action: () => {}},
                        ])}>two</Button>
                        <Button id="one" onTap={() => Alert.alert('Hi', 'There', [{text: 'Got it', onPress: () => setResult('ok')}])}>one</Button>
                        <Button id="opts" onTap={() => confirm('Sure?', {confirmLabel: 'Yes', cancelLabel: 'No', onConfirm: () => setResult('yes'), onDismiss: () => setResult('no')})}>opts</Button>
                    </VStack>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    let buttons = root.children();
    let dialog_of = |i: usize| {
        let action = buttons.get(i).unwrap().actions().get(0).unwrap();
        assert!(action.script_payload().is_empty(), "button {i} fell back to a script");
        let cmds = action.commands();
        assert_eq!(cmds.len(), 1, "button {i}");
        let cmd = cmds.get(0).unwrap();
        assert_eq!(cmd.r#type(), CommandType::Dialog, "button {i}");
        cmd.dialog_params().to_owned()
    };

    let two = dialog_of(0);
    assert_eq!(two.dialog_type(), DialogType::Confirm);
    assert_eq!(two.title().to_str().unwrap(), "Unsaved");
    assert_eq!(two.message().to_str().unwrap(), "Save?");
    assert_eq!(two.confirm_label().to_str().unwrap(), "Save");
    assert_eq!(two.cancel_label().to_str().unwrap(), "Discard");
    let confirm_types: Vec<_> = two.on_confirm().iter().map(|c| c.r#type()).collect();
    assert_eq!(confirm_types, vec![CommandType::SetState, CommandType::Haptic]);
    assert_eq!(
        two.on_confirm().get(0).unwrap().set_state_params().key().to_str().unwrap(),
        "result"
    );
    assert!(two.on_cancel().is_empty(), "`() => {{}}` is no commands");

    let one = dialog_of(1);
    assert_eq!(one.dialog_type(), DialogType::Alert);
    assert_eq!(one.confirm_label().to_str().unwrap(), "Got it");
    assert_eq!(one.on_confirm().len(), 1);
    assert!(one.on_cancel().is_empty());

    let opts = dialog_of(2);
    assert_eq!(opts.dialog_type(), DialogType::Confirm);
    assert_eq!(opts.confirm_label().to_str().unwrap(), "Yes");
    assert_eq!(opts.cancel_label().to_str().unwrap(), "No");
    assert_eq!(opts.on_confirm().len(), 1);
    assert_eq!(opts.on_cancel().len(), 1, "`onDismiss` is the cancel list");
}

#[test]
fn dialog_buttons_without_a_native_form_are_refused() {
    // Three buttons, a `style`, a computed list and buttons on a dialog
    // element shown by reference have no native form: each handler goes to
    // the script tier with AE2104 rather than a dialog that drops them.
    let tsx = r#"
            export default function App() {
                const [n, setN] = useState(0);
                const ref = useRef(null);
                const list = [{text: 'A'}];
                return (
                    <VStack>
                        <Button id="three" onTap={() => Aether.dialog.show('T', 'M', [{text: 'A'}, {text: 'B'}, {text: 'C'}])}>three</Button>
                        <Button id="style" onTap={() => Alert.alert('T', 'M', [{text: 'Cancel', style: 'cancel'}])}>style</Button>
                        <Button id="computed" onTap={() => Alert.alert('T', 'M', list)}>computed</Button>
                        <Button id="custom" onTap={() => Aether.dialog.show(ref, {onConfirm: () => setN(1)})}>custom</Button>
                        <dialog ref={ref}>body</dialog>
                    </VStack>
                );
            }
        "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb_bytes =
        compile_tsx_with_sink(tsx, Path::new("dialog.tsx"), &mut sink).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();
    let buttons = root.children();
    for i in 0..4 {
        let action = buttons.get(i).unwrap().actions().get(0).unwrap();
        assert!(
            action.commands().iter().all(|c| c.r#type() != CommandType::Dialog),
            "button {i} emitted a dialog that drops its buttons"
        );
    }
    let refusals = sink.diagnostics().iter().filter(|d| d.code == "AE2104").count();
    assert!(refusals >= 4, "expected an AE2104 per site, got {refusals}: {:?}", sink.diagnostics());
}

#[test]
fn use_entity_updater_and_remover_lower_coalesce_and_link_rollback_id() {
    use layout_rust_proto::entity_patch;

    let tsx = r#"
        export default function App() {
            const [selectedId, setSelectedId] = useState('item_1');
            const [product, updateProduct, removeProduct] = useEntity('product', selectedId);
            const [, updateFixed] = useEntity('product', 'item_1');
            return (
                <VStack>
                    <Button id="coalesce" onTap={() => {
                        updateProduct({ price: '$89.99', oldField: undefined });
                        updateFixed(prev => ({ title: prev.title + '!', status: null }));
                    }}>coalesce</Button>
                    <Button id="optimistic" onTap={() => {
                        updateProduct({ price: '$999.00' }, { rollbackId: 'rb_1' });
                        removeProduct({ rollbackId: 'rb_1' });
                        Aether.serverAction('/api/mutate', {}, { rollbackId: 'rb_1' });
                    }}>optimistic</Button>
                </VStack>
            );
        }
    "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    assert_eq!(screen.entity_bindings().len(), 1);
    assert_eq!(
        screen.entity_bindings().get(0).unwrap().state_key().to_str().unwrap(),
        "entities.product"
    );

    let buttons = screen.root().children();

    // Button 0: two adjacent updater calls coalesce into a single COMMAND_TYPE_PATCH_ENTITIES.
    let coalesce_action = buttons.get(0).unwrap().actions().get(0).unwrap();
    assert!(coalesce_action.script_payload().is_empty());
    assert_eq!(coalesce_action.commands().len(), 1);
    let patch_cmd = coalesce_action.commands().get(0).unwrap();
    assert_eq!(patch_cmd.r#type(), CommandType::PatchEntities);
    let patches = patch_cmd.patch_entities_params().patches();
    assert_eq!(patches.len(), 2);
    let p0 = patches.get(0).unwrap();
    assert_eq!(p0.kind(), entity_patch::Kind::Merge);
    assert_eq!(p0.entity_type().to_str().unwrap(), "product");
    assert!(p0.has_entity_id_expr());
    assert_eq!(p0.fields().len(), 1);
    assert_eq!(p0.fields().get(0).unwrap().name().to_str().unwrap(), "price");
    assert_eq!(p0.remove_fields().len(), 1);
    assert_eq!(p0.remove_fields().get(0).unwrap().to_str().unwrap(), "oldField");

    let p1 = patches.get(1).unwrap();
    assert_eq!(p1.kind(), entity_patch::Kind::Merge);
    assert_eq!(p1.entity_id().to_str().unwrap(), "item_1");
    assert_eq!(p1.fields().len(), 1);
    assert_eq!(p1.fields().get(0).unwrap().name().to_str().unwrap(), "title");
    assert_eq!(p1.remove_fields().len(), 1);
    assert_eq!(p1.remove_fields().get(0).unwrap().to_str().unwrap(), "status");

    // Button 1: updateProduct + removeProduct coalesce and inherit rollbackId "rb_1" from
    // dispatchAction.
    let opt_action = buttons.get(1).unwrap().actions().get(0).unwrap();
    assert!(opt_action.script_payload().is_empty());
    assert_eq!(opt_action.commands().len(), 2);
    let opt_patches = opt_action.commands().get(0).unwrap().patch_entities_params().patches();
    assert_eq!(opt_patches.len(), 2);
    assert_eq!(opt_patches.get(0).unwrap().rollback_id().to_str().unwrap(), "rb_1");
    assert_eq!(opt_patches.get(1).unwrap().kind(), entity_patch::Kind::Delete);
    assert_eq!(opt_patches.get(1).unwrap().rollback_id().to_str().unwrap(), "rb_1");
    assert_eq!(opt_action.commands().get(1).unwrap().r#type(), CommandType::ServerAction);
    assert_eq!(
        opt_action
            .commands()
            .get(1)
            .unwrap()
            .server_action_params()
            .rollback_id()
            .to_str()
            .unwrap(),
        "rb_1"
    );
}

#[test]
fn use_entity_refuses_direct_mutation_and_apply_state_delta() {
    let tsx = r#"
        export default function App() {
            const [product] = useEntity('product', 'item_1');
            return (
                <VStack>
                    <Button id="prop" onTap={() => { product.price = '$10'; }}>prop</Button>
                    <Button id="delta" onTap={() => Aether.applyStateDelta({ operations: [] })}>delta</Button>
                </VStack>
            );
        }
    "#;
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb_bytes = compile_tsx_with_sink(tsx, Path::new("entity_refusal.tsx"), &mut sink)
        .expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let buttons = screen.root().children();
    for i in 0..2 {
        let action = buttons.get(i).unwrap().actions().get(0).unwrap();
        assert!(action.commands().is_empty(), "button {i} should fall back to script");
    }
    let refusals = sink.diagnostics().iter().filter(|d| d.code == "AE2104").count();
    assert_eq!(refusals, 2, "expected 2 AE2104 diagnostics, got: {:?}", sink.diagnostics());
}

/// Visibility option props land on the node's visibility actions only, and
/// are never node attributes (STATE_SEMANTICS.md §11, §12, §15). `onScrollEnd`
/// is the scroll-settle trigger (§13), not an `onEndReached` alias.
#[test]
fn visibility_options_configure_visibility_actions() {
    let tsx = r#"
            import { useState, Box } from 'aetherux';

            export default function Feed() {
                const [seen, setSeen] = useState(false);
                const [settled, setSettled] = useState(false);
                return (
                    <Box id="root">
                        <Box id="card" onVisible={() => setSeen(true)} onClick={() => setSeen(false)}
                            visibleRatio={0.5} exitRatio={0.25} dwellMs={1000} once
                            visibilityGroup="autoplay" />
                        <Box id="shelf" onScrollEnd={() => setSettled(true)} />
                    </Box>
                );
            }
        "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let card = screen.root().children().get(0).unwrap();
    let visible = card.actions().iter().find(|a| a.trigger() == "onVisible").expect("onVisible");
    assert_eq!(visible.intersection_ratio(), 0.5);
    assert!(visible.has_intersection_exit_ratio());
    assert_eq!(visible.intersection_exit_ratio(), 0.25);
    assert_eq!(visible.dwell_ms(), 1000);
    assert!(visible.once());
    assert_eq!(visible.visibility_group(), "autoplay");
    let click = card.actions().iter().find(|a| a.trigger() == "onClick").expect("onClick");
    assert!(!click.once());
    assert_eq!(click.intersection_ratio(), 0.0);
    for key in ["visibleRatio", "exitRatio", "dwellMs", "once", "visibilityGroup"] {
        assert!(card.component_props().get(key).is_none(), "{key} leaked into props");
        assert!(card.html_passthrough().get(key).is_none(), "{key} leaked into passthrough");
    }
    let shelf = screen.root().children().get(1).unwrap();
    assert_eq!(shelf.actions().get(0).unwrap().trigger(), "onScrollEnd");
}

#[test]
fn early_return_with_preceding_commands_and_nested_returns_lower_to_commands() {
    let tsx = r#"
        export default function App() {
            const [display, setDisplay] = useState("0");
            const [hasError, setHasError] = useState(false);
            const [count, setCount] = useState(0);
            const handleDigit = (d: string) => {
                if (hasError) {
                    setDisplay(d);
                    setHasError(false);
                    return;
                }
                if (display.length >= 16) {
                    if (d === "0") {
                        setHasError(true);
                        return;
                    }
                }
                setDisplay(display === "0" ? d : display + d);
                setCount(count + 1);
            };
            return (
                <Box id="root">
                    <Button id="digit" onTap={() => handleDigit("5")}>5</Button>
                </Box>
            );
        }
    "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    assert!(screen.script_module().is_empty(), "Expected no script_module");
    let (cmds, script) = tiers_of(&screen.root(), 0);
    assert!(script.is_empty(), "Expected pure commands, got script: {script}");
    assert!(!cmds.is_empty(), "Expected predicated SetState commands");
}

#[test]
fn ssa_mutable_locals_and_body_helpers_lower_to_commands() {
    let tsx = r#"
        export default function App() {
            const [expr, setExpr] = useState("");
            const [display, setDisplay] = useState("2");
            const [waiting, setWaiting] = useState(false);
            const [justEvaluated, setJustEvaluated] = useState(false);
            const [isRad, setIsRad] = useState(true);

            const scaleByMode = (val: number) => {
                return isRad ? val * 2 : val * 10;
            };

            const handleOp = (nextOp: string) => {
                if (expr === "Error") return;
                let currentExpr = expr + ":" + display + ":" + nextOp;
                let currentVal = scaleByMode(Number(display));
                if (justEvaluated) {
                    currentExpr = display + " " + nextOp + " ";
                    setExpr(currentExpr);
                    setJustEvaluated(false);
                    return;
                }
                if (!waiting) {
                    currentExpr += "!";
                    currentVal += 5;
                }
                if (nextOp === "+") {
                    currentExpr += "+";
                    currentVal *= 3;
                }
                setExpr(currentExpr);
                setDisplay(String(currentVal));
                setWaiting(true);
            };

            return (
                <Box id="root">
                    <Button id="op" onTap={() => handleOp("+")}>+</Button>
                </Box>
            );
        }
    "#;
    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    assert!(
        screen.script_module().is_empty(),
        "Expected empty script_module, got {:?}",
        screen.script_module()
    );
    let (cmds, script) = tiers_of(&screen.root(), 0);
    assert!(script.is_empty(), "Expected pure commands, got script: {script}");
    assert!(!cmds.is_empty(), "Expected SetState commands");
    let debug_cmds = format!("{cmds:?}");
    assert!(
        debug_cmds.contains("_ssa_currentExpr_"),
        "Expected 1-element Comprehension SSA let-binding for non-trivial multi-branch local, got: {debug_cmds}"
    );
}

#[test]
fn swipe_props_lower_to_coalesced_on_drag_end_conditional_commands() {
    let tsx = r#"
        import Aether, { useState, Box } from 'aetherux';

        export default function SwipeDemo() {
            const [dir, setDir] = useState("");
            const [step, setStep] = useState(0);

            return (
                <Box id="root">
                    <Box
                        id="card"
                        onSwipeLeft={() => setStep(step + 1)}
                        onSwipeRight={() => setStep(step - 1)}
                        onSwipe={(e) => setDir(e.direction)}
                    />
                </Box>
            );
        }
    "#;

    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let card = screen.root().children().get(0).expect("card child");
    assert_eq!(
        card.actions().len(),
        1,
        "Multiple swipe props must coalesce into one onDragEnd action"
    );
    let action = card.actions().get(0).unwrap();
    assert_eq!(action.trigger().to_str().unwrap(), "onDragEnd");
    assert_eq!(action.commands().len(), 3);
    for i in 0..3 {
        let cmd = action.commands().get(i).unwrap();
        assert_eq!(cmd.r#type(), CommandType::Conditional, "Command {i} should be Conditional");
        let cond_debug = format!("{:?}", cmd.conditional_params().condition());
        assert!(
            cond_debug.contains("$event.direction"),
            "Expected $event.direction in condition {i}: {cond_debug}"
        );
    }
    let third_then = action.commands().get(2).unwrap().conditional_params().then_commands();
    let set_dir_debug = format!("{:?}", third_then.get(0).unwrap().set_state_params().value_expr());
    assert!(
        set_dir_debug.contains("$event.direction"),
        "Expected handler param e.direction to lower to $event.direction: {set_dir_debug}"
    );
}

#[test]
fn auth_commands_lower_to_command_type_auth_with_continuations() {
    use layout_rust_proto::auth_params::Op;

    let tsx = r#"
        import Aether, { useState, useAuth, Box, Button } from 'aetherux';

        export default function AuthActionsDemo() {
            const [msg, setMsg] = useState("");
            const [selectedId, setSelectedId] = useState("acct_2");
            const { signIn, signOut, switchAccount, refresh } = useAuth();

            return (
                <Box id="root">
                    <Button
                        id="btn_signin_promise"
                        onTap={() =>
                            signIn({ hint: "ada@example.com" })
                                .then(() => setMsg("signed_in_ok"))
                                .catch((err) => setMsg(err.error))
                        }
                    />
                    <Button
                        id="btn_signout_try"
                        onTap={async () => {
                            try {
                                await Aether.auth.signOut();
                                setMsg("signed_out_ok");
                            } catch (e) {
                                setMsg(e.error);
                            }
                        }}
                    />
                    <Button
                        id="btn_switch_static"
                        onTap={() => switchAccount("acct_static")}
                    />
                    <Button
                        id="btn_switch_dynamic"
                        onTap={() => Aether.auth.switchAccount(selectedId)}
                    />
                    <Button
                        id="btn_refresh"
                        onTap={() => refresh()}
                    />
                </Box>
            );
        }
    "#;

    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();

    // 0. signIn({ hint: "ada@example.com" }).then(...).catch(...)
    let cmd0 = root.children().get(0).unwrap().actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd0.r#type(), CommandType::Auth);
    let ap0 = cmd0.auth_params();
    assert_eq!(ap0.op(), Op::AuthOpSignIn);
    assert_eq!(ap0.login_hint().to_str().unwrap(), "ada@example.com");
    assert_eq!(ap0.on_success().len(), 1);
    assert_eq!(ap0.on_error().len(), 1);
    let err_expr0 = format!("{:?}", ap0.on_error().get(0).unwrap().set_state_params().value_expr());
    assert!(err_expr0.contains("$event") && err_expr0.contains("error"), "{err_expr0}");

    // 1. try { await Aether.auth.signOut(); ... } catch (e) { ... }
    let cmd1 = root.children().get(1).unwrap().actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd1.r#type(), CommandType::Auth);
    let ap1 = cmd1.auth_params();
    assert_eq!(ap1.op(), Op::AuthOpSignOut);
    assert_eq!(ap1.on_success().len(), 1);
    assert_eq!(ap1.on_error().len(), 1);
    let err_expr1 = format!("{:?}", ap1.on_error().get(0).unwrap().set_state_params().value_expr());
    assert!(err_expr1.contains("$event") && err_expr1.contains("error"), "{err_expr1}");

    // 2. switchAccount("acct_static")
    let cmd2 = root.children().get(2).unwrap().actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd2.r#type(), CommandType::Auth);
    let ap2 = cmd2.auth_params();
    assert_eq!(ap2.op(), Op::AuthOpSwitchAccount);
    assert_eq!(ap2.account_id().to_str().unwrap(), "acct_static");

    // 3. Aether.auth.switchAccount(selectedId)
    let cmd3 = root.children().get(3).unwrap().actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd3.r#type(), CommandType::Auth);
    let ap3 = cmd3.auth_params();
    assert_eq!(ap3.op(), Op::AuthOpSwitchAccount);
    assert!(ap3.has_account_id_expr());

    // 4. refresh()
    let cmd4 = root.children().get(4).unwrap().actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd4.r#type(), CommandType::Auth);
    assert_eq!(cmd4.auth_params().op(), Op::AuthOpRefresh);
}

#[test]
fn notifications_commands_and_on_notification_lower_to_protocol() {
    use layout_rust_proto::notifications_params::Op;

    let tsx = r#"
        export default function NotificationsScreen() {
            const { requestPermission, register } = useNotifications();
            const notif = useNotifications();
            const [lastMsg, setLastMsg] = useState("");
            return (
                <Box
                    id="root"
                    onNotification={({ title, route, params }) => {
                        setLastMsg(title);
                        Aether.navigate(route + "?v=" + params.v);
                    }}
                >
                    <Button
                        id="btn_perm"
                        onTap={() => requestPermission({
                            onSuccess: () => setLastMsg("granted"),
                            onError: (err) => setLastMsg(err.error)
                        })}
                    />
                    <Button
                        id="btn_reg"
                        onTap={async () => {
                            try {
                                await register();
                                setLastMsg("registered");
                            } catch (e) {
                                setLastMsg(e.message);
                            }
                        }}
                    />
                    <Button id="btn_unreg" onTap={() => notif.unregister()} />
                    <Button id="btn_global" onTap={() => Aether.notifications.register()} />
                </Box>
            );
        }
    "#;

    let pb_bytes = compile_str(tsx).expect("Compilation failed");
    let screen = UIScreen::parse(&pb_bytes).expect("Protobuf parse failed");
    let root = screen.root();

    let root_act = root.actions().get(0).unwrap();
    assert_eq!(root_act.trigger().to_str().unwrap(), "onNotification");
    assert_eq!(root_act.commands().len(), 2);
    let msg_expr =
        format!("{:?}", root_act.commands().get(0).unwrap().set_state_params().value_expr());
    assert!(msg_expr.contains("$event") && msg_expr.contains("title"), "{msg_expr}");
    let nav_expr =
        format!("{:?}", root_act.commands().get(1).unwrap().navigate_params().screen_id_expr());
    assert!(nav_expr.contains("$event") && nav_expr.contains("params"), "{nav_expr}");

    let cmd0 = root.children().get(0).unwrap().actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd0.r#type(), CommandType::Notifications);
    let np0 = cmd0.notifications_params();
    assert_eq!(np0.op(), Op::NotificationsOpRequestPermission);
    assert_eq!(np0.on_success().len(), 1);
    assert_eq!(np0.on_error().len(), 1);
    let err0 = format!("{:?}", np0.on_error().get(0).unwrap().set_state_params().value_expr());
    assert!(err0.contains("$event") && err0.contains("error"), "{err0}");

    let cmd1 = root.children().get(1).unwrap().actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd1.r#type(), CommandType::Notifications);
    assert_eq!(cmd1.notifications_params().op(), Op::NotificationsOpRegister);
    assert_eq!(cmd1.notifications_params().on_success().len(), 1);
    assert_eq!(cmd1.notifications_params().on_error().len(), 1);

    let cmd2 = root.children().get(2).unwrap().actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd2.r#type(), CommandType::Notifications);
    assert_eq!(cmd2.notifications_params().op(), Op::NotificationsOpUnregister);

    let cmd3 = root.children().get(3).unwrap().actions().get(0).unwrap().commands().get(0).unwrap();
    assert_eq!(cmd3.r#type(), CommandType::Notifications);
    assert_eq!(cmd3.notifications_params().op(), Op::NotificationsOpRegister);
}

#[test]
fn constant_condition_in_unrolled_row_keeps_only_its_branch() {
    let tsx = r#"
        const rows = [{ route: 'a', eager: true }, { route: 'b', eager: false }];
        export default function App() {
            const router = useRouter();
            return (
                <Box id="root">
                    {rows.map((r) => (
                        <Button key={r.route} onClick={() => {
                            if (r.eager) { router.push(r.route, { prefetch: 'eager' }); }
                            else { router.push(r.route); }
                        }} />
                    ))}
                </Box>
            );
        }
    "#;
    let pb = compile_str(tsx).expect("compiles");
    let screen = UIScreen::parse(&pb).expect("parse");
    let root = screen.root();
    for i in 0..2 {
        let cmd = typed_command_of(&root, i).expect("typed navigate");
        assert_eq!(cmd.r#type(), CommandType::Navigate, "row {i} keeps only its branch");
    }
}

#[test]
fn dialog_on_open_change_and_on_close_lower_as_actions() {
    let tsx = r#"
        export default function App() {
            const [selected, setSelected] = useState("a");
            const [closed, setClosed] = useState(false);
            const [drawerOpen, setDrawerOpen] = useState(true);
            return (
                <Box id="root">
                    <Dialog
                        id="dlg"
                        open={selected !== ""}
                        onOpenChange={(open) => { if (!open) setSelected(""); }}
                        onClose={() => setClosed(true)}
                    >
                        <Text>Hi</Text>
                    </Dialog>
                    <Drawer id="drw" open={drawerOpen} onOpenChange={setDrawerOpen}>
                        <Text>Nav</Text>
                    </Drawer>
                </Box>
            );
        }
    "#;
    let pb = compile_str(tsx).expect("compiles");
    let screen = UIScreen::parse(&pb).expect("parse");
    let root = screen.root();
    let dlg = root.children().get(0).unwrap();
    let on_open = dlg
        .actions()
        .iter()
        .find(|a| a.trigger().to_str() == Ok("onOpenChange"))
        .expect("onOpenChange action");
    assert_eq!(on_open.commands().len(), 1);
    assert_eq!(on_open.commands().get(0).unwrap().r#type(), CommandType::Conditional);
    let cond = on_open.commands().get(0).unwrap().conditional_params().condition();
    // `!open` binds `open` to `$event.value`.
    assert!(format!("{cond:?}").contains("$event.value"), "got {cond:?}");

    let on_close = dlg
        .actions()
        .iter()
        .find(|a| a.trigger().to_str() == Ok("onClose"))
        .expect("onClose action");
    assert_eq!(on_close.commands().len(), 1);
    assert_eq!(on_close.commands().get(0).unwrap().r#type(), CommandType::SetState);

    let drw = root.children().get(1).unwrap();
    let drw_open = drw
        .actions()
        .iter()
        .find(|a| a.trigger().to_str() == Ok("onOpenChange"))
        .expect("drawer onOpenChange action");
    let cmd = drw_open.commands().get(0).unwrap();
    assert_eq!(cmd.r#type(), CommandType::SetState);
    assert_eq!(cmd.set_state_params().key().to_str(), Ok("drawerOpen"));
}
