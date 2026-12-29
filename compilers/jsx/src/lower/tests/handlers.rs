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

//! Handler continuations and the calls a typed handler resolves or drops
//! (`lower/continuations.rs`): prop callbacks inlined at the call, a
//! `confirm()` deciding the rest of the handler, `await C; rest` without a
//! `try`, a server action's `.then` result, and `console.*` calls.
//!
//! A child of `lower/tests.rs`, so `use super::*` sees the compiler's
//! private items and the shared helpers.
#![cfg(test)]

use super::commands::tiers_of;
use super::*;
use layout_rust_proto::{Command, CommandType};

fn compile_root(tsx: &str) -> (UIScreen, aether_web_ssr::DiagnosticSink) {
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("handlers.tsx"), &mut sink)
        .unwrap_or_else(|_| panic!("{}", sink.to_text()));
    (UIScreen::parse(&pb).expect("parse"), sink)
}

/// The typed commands of child `i`, which must have no script.
fn typed(root: &layout_rust_proto::UINodeView<'_>, i: usize) -> Vec<Command> {
    let (cmds, script) = tiers_of(root, i);
    assert!(script.is_empty() && !cmds.is_empty(), "child {i}: script {script:?}, cmds {cmds:?}");
    cmds
}

/// Child `i` runs as a script.
fn scripted(root: &layout_rust_proto::UINodeView<'_>, i: usize) -> String {
    let (cmds, script) = tiers_of(root, i);
    assert!(
        cmds.is_empty() && !script.is_empty(),
        "child {i}: expected the script tier, got {cmds:?}"
    );
    script
}

fn types<'v>(
    cmds: impl IntoIterator<Item = layout_rust_proto::CommandView<'v>>,
) -> Vec<CommandType> {
    cmds.into_iter().map(|c| c.r#type()).collect()
}

fn owned<'v>(cmds: impl IntoIterator<Item = layout_rust_proto::CommandView<'v>>) -> Vec<Command> {
    cmds.into_iter().map(|c| c.to_owned()).collect()
}

/// The key and the CEL atoms of the value a `SetState` writes.
fn write_of(cmd: layout_rust_proto::CommandView<'_>) -> (String, Vec<String>) {
    assert_eq!(cmd.r#type(), CommandType::SetState, "{cmd:?}");
    let sp = cmd.set_state_params();
    let mut atoms = Vec::new();
    if sp.has_value_expr() {
        cel_atoms(&sp.value_expr(), &mut atoms);
    } else if sp.value().has_string_value() {
        atoms.push(format!("str:{}", sp.value().string_value().to_str().unwrap()));
    } else {
        atoms.push(format!("lit:{:?}", sp.value()));
    }
    (sp.key().to_str().unwrap().to_string(), atoms)
}

/// A prop bound to a function at the call site is that function where the
/// component calls it: an arrow, a function expression or the caller's
/// helper by name, called plainly or with `?.`, with its body lowered where
/// it was written (the caller's `sel`, not the child's).
#[test]
fn prop_callbacks_inline_the_callers_function() {
    let tsx = r#"
        function Row({ onPick }) {
            const [sel, setOwn] = useState('child');
            return <Button onTap={() => onPick('a')}>r</Button>;
        }
        function OptRow({ onPick }) { return <Button onTap={() => onPick?.('b')}>o</Button>; }
        function EventRow({ onPick }) { return <Input onChange={(e) => onPick(e.target.value)} />; }
        export default function App() {
            const [sel, setSel] = useState('');
            const pickIt = (id) => setSel(id + '!');
            return (
                <VStack id="root">
                    <Row onPick={(id) => setSel(id + sel)} />
                    <Row onPick={pickIt} />
                    <OptRow onPick={function (id) { setSel(id); }} />
                    <EventRow onPick={(v) => setSel(v)} />
                </VStack>
            );
        }
    "#;
    let (screen, _) = compile_root(tsx);
    let root = screen.root();

    let arrow = typed(&root, 0);
    let (key, atoms) = write_of(arrow[0].as_view());
    assert_eq!(key, "sel");
    assert!(atoms.contains(&"id:sel".to_string()), "the caller's `sel`: {atoms:?}");
    assert!(atoms.contains(&"str:a".to_string()), "{atoms:?}");

    let helper = typed(&root, 1);
    assert_eq!(write_of(helper[0].as_view()).0, "sel");

    let optional = typed(&root, 2);
    assert_eq!(write_of(optional[0].as_view()).0, "sel");

    // The child's event reaches the caller's arrow as its argument.
    let event = typed(&root, 3);
    let (key, atoms) = write_of(event[0].as_view());
    assert_eq!(key, "sel");
    assert!(atoms.iter().any(|a| a.starts_with("id:$event")), "{atoms:?}");
}

/// A prop callback the commands cannot carry keeps the script tier: one
/// never passed (`undefined` in React, so the call throws), one whose body
/// has no typed form.
#[test]
fn prop_callback_refusals_keep_the_script_tier() {
    let tsx = r#"
        function Row({ onPick }) { return <Button onTap={() => onPick('a')}>r</Button>; }
        export default function App() {
            const [sel, setSel] = useState('');
            return (
                <VStack id="root">
                    <Row />
                    <Row onPick={(id) => setSel(id.localeCompare('x'))} />
                </VStack>
            );
        }
    "#;
    let (screen, _) = compile_root(tsx);
    let root = screen.root();
    scripted(&root, 0);
    scripted(&root, 1);
}

/// `confirm(message)` deciding the rest of the handler is a CONFIRM dialog:
/// the rest as if it answered `true` is `on_confirm`, as if `false`
/// `on_cancel` -- for an `if`/`else`, an early `return`, a `const` holding
/// the answer, and an awaited answer.
#[test]
fn confirm_guards_become_dialog_continuations() {
    let tsx = r#"
        export default function App() {
            const [sel, setSel] = useState('');
            return (
                <VStack id="root">
                    <Button onTap={() => { if (confirm('A?')) setSel('y'); else setSel('n'); setSel(sel + '.'); }}>a</Button>
                    <Button onTap={() => { if (!confirm('B?')) return; setSel('y'); Aether.navigate('/x'); }}>b</Button>
                    <Button onTap={() => { const ok = confirm('C?'); if (!ok) return; setSel(ok ? 'yes' : 'no'); }}>c</Button>
                    <Button onTap={async () => { if (await confirm('D?')) setSel('y'); }}>d</Button>
                    <Button onTap={() => { setSel('asked'); if (window.confirm('E?')) { setSel('y'); } }}>e</Button>
                </VStack>
            );
        }
    "#;
    let (screen, _) = compile_root(tsx);
    let root = screen.root();

    let if_else = typed(&root, 0);
    assert_eq!(types(if_else.iter().map(|c| c.as_view())), [CommandType::Dialog]);
    let dp = if_else[0].dialog_params();
    assert_eq!(dp.dialog_type(), DialogType::Confirm);
    assert_eq!(dp.message().to_str().unwrap(), "A?");
    // Each branch, then the statement after the `if`.
    assert_eq!(types(dp.on_confirm().iter()), [CommandType::SetState, CommandType::SetState]);
    assert_eq!(write_of(dp.on_confirm().get(0).unwrap()).1, ["str:y"]);
    assert_eq!(write_of(dp.on_cancel().get(0).unwrap()).1, ["str:n"]);
    assert_eq!(dp.on_cancel().len(), 2);

    let early = typed(&root, 1);
    let dp = early[0].dialog_params();
    assert_eq!(types(dp.on_confirm().iter()), [CommandType::SetState, CommandType::Navigate]);
    assert!(dp.on_cancel().is_empty(), "{dp:?}");

    let bound = typed(&root, 2);
    let dp = bound[0].dialog_params();
    assert_eq!(dp.on_confirm().len(), 1);
    let (key, atoms) = write_of(dp.on_confirm().get(0).unwrap());
    assert_eq!(key, "sel");
    assert!(!atoms.iter().any(|a| a.contains("ok")), "`ok` is the answer: {atoms:?}");
    assert!(dp.on_cancel().is_empty(), "{dp:?}");

    let awaited = typed(&root, 3);
    assert_eq!(awaited[0].dialog_params().on_confirm().len(), 1);

    // What runs before the question runs first; `window.confirm` is the same.
    let before = typed(&root, 4);
    assert_eq!(
        types(before.iter().map(|c| c.as_view())),
        [CommandType::SetState, CommandType::Dialog]
    );
    assert_eq!(before[1].dialog_params().on_confirm().len(), 1);
}

/// A handler local whose value reads state or the event is copied into a
/// scratch key before the dialog shows: the continuation runs after the
/// answer, when the event is gone.
#[test]
fn confirm_continuations_read_locals_as_they_were() {
    let tsx = r#"
        export default function App() {
            const [sel, setSel] = useState('');
            const [n, setN] = useState(0);
            return (
                <VStack id="root">
                    <Input onChange={(e) => { const v = e.target.value; const two = 2; if (!confirm('Use?')) return; setSel(v); setN(two); }} />
                </VStack>
            );
        }
    "#;
    let (screen, _) = compile_root(tsx);
    let root = screen.root();
    let cmds = typed(&root, 0);
    // The local reaches the continuation through a `LET` around the dialog
    // (STATE_SEMANTICS.md §18.1), not a state key.
    assert_eq!(types(cmds.iter().map(|c| c.as_view())), [CommandType::Let]);
    let lp = cmds[0].let_params();
    assert_eq!(lp.bindings().len(), 1, "{lp:?}");
    let binding = lp.bindings().get(0).unwrap();
    assert_eq!(binding.name().to_str().unwrap(), "_ae_local_v");
    let mut atoms = Vec::new();
    cel_atoms(&binding.value_expr(), &mut atoms);
    assert!(atoms.iter().any(|a| a.starts_with("id:$event")), "{atoms:?}");
    assert_eq!(types(lp.commands().iter()), [CommandType::Dialog]);
    let on_confirm = lp.commands().get(0).unwrap().dialog_params().on_confirm();
    assert_eq!(write_of(on_confirm.get(0).unwrap()).1, ["id:_ae_local_v"]);
    // A constant needs no copy.
    assert!(!write_of(on_confirm.get(1).unwrap()).1.iter().any(|a| a.contains("_ae_local")));
}

/// Shapes a dialog's continuations would reorder or cannot carry keep the
/// script tier: a computed message (AE2104), a statement after the block
/// holding the guard, a helper with a guard called before more work, a
/// guard in a loop, and a confirm with handlers of its own. A helper
/// called last lowers.
#[test]
fn confirm_guard_refusals_keep_the_script_tier() {
    let tsx = r#"
        export default function App() {
            const [sel, setSel] = useState('');
            const [items, setItems] = useState([1, 2]);
            const del = () => { if (!confirm('Delete?')) return; setSel(''); };
            return (
                <VStack id="root">
                    <Button onTap={() => { if (!confirm([sel] as any)) return; setSel(''); }}>a</Button>
                    <Button onTap={() => { if (sel) { if (!confirm('X?')) return; setSel('x'); } setSel('after'); }}>b</Button>
                    <Button onTap={() => { del(); setSel('after'); }}>c</Button>
                    <Button onTap={() => { for (const i of items) { if (!confirm('Go?')) return; setSel('i'); } }}>d</Button>
                    <Button onTap={() => { if (confirm('Opts?', {onConfirm: () => setSel('o')})) setSel('y'); }}>e</Button>
                    <Button onTap={() => del()}>f</Button>
                </VStack>
            );
        }
    "#;
    let (screen, sink) = compile_root(tsx);
    let root = screen.root();
    for i in 0..5 {
        scripted(&root, i);
    }
    assert!(sink.diagnostics().iter().any(|d| d.code == "AE2104"), "{}", sink.to_text());
    let helper = typed(&root, 5);
    assert_eq!(types(helper.iter().map(|c| c.as_view())), [CommandType::Dialog]);
    assert_eq!(helper[0].dialog_params().on_confirm().len(), 1);
}

/// `await C; rest` and `const x = await C; rest` without a `try`: `C` with
/// `rest` as its `on_success` and no `on_error` (a rejection ends the
/// handler). `x` reads the command's `target_binding` only when `rest`
/// reads it; a helper's argument read after the `await` is copied when the
/// handler runs.
#[test]
fn await_without_try_lowers_to_on_success() {
    let tsx = r#"
        export default function App() {
            const [sel, setSel] = useState('');
            const [n, setN] = useState(0);
            async function save(v) { await Aether.serverAction('/api/save', {}); setN(v); }
            return (
                <VStack id="root">
                    <Button onTap={async () => { setSel('saving'); await Aether.serverAction('/api/x', {}); setSel('done'); }}>a</Button>
                    <Button onTap={async () => { const r = await Aether.serverAction('/api/x', {}); setSel(r.name); }}>b</Button>
                    <Button onTap={async () => { const r = await Aether.serverAction('/api/x', {}); setSel('ok'); }}>c</Button>
                    <Button onTap={async () => { const url = await Aether.camera.scanQrCode(); await Aether.serverAction('/api/scan', {}); setSel(url); }}>d</Button>
                    <Button onTap={() => save(n + 1)}>e</Button>
                </VStack>
            );
        }
    "#;
    let (screen, _) = compile_root(tsx);
    let root = screen.root();

    let plain = typed(&root, 0);
    assert_eq!(
        types(plain.iter().map(|c| c.as_view())),
        [CommandType::SetState, CommandType::ServerAction]
    );
    let sap = plain[1].server_action_params();
    assert_eq!(types(sap.on_success().iter()), [CommandType::SetState]);
    assert!(sap.on_error().is_empty());
    assert!(sap.target_binding().is_empty());

    let bound = typed(&root, 1);
    let sap = bound[0].server_action_params();
    assert_eq!(sap.target_binding().to_str().unwrap(), "_ae_local_r");
    assert!(write_of(sap.on_success().get(0).unwrap()).1.contains(&"id:_ae_local_r".to_string()));

    let unread = typed(&root, 2);
    assert!(unread[0].server_action_params().target_binding().is_empty(), "{unread:?}");

    // Awaits chain: the second command is the first one's continuation.
    let chained = typed(&root, 3);
    assert_eq!(types(chained.iter().map(|c| c.as_view())), [CommandType::Camera]);
    let cp = chained[0].camera_params();
    assert_eq!(cp.target_binding().to_str().unwrap(), "_ae_local_url");
    assert_eq!(types(cp.on_success().iter()), [CommandType::ServerAction]);
    let inner = owned(cp.on_success().get(0).unwrap().server_action_params().on_success().iter());
    assert!(snapshot::commands_mention(&inner, "_ae_local_url"), "{inner:?}");

    let helper = typed(&root, 4);
    assert_eq!(types(helper.iter().map(|c| c.as_view())), [CommandType::Let]);
    let lp = helper[0].let_params();
    let binding = lp.bindings().get(0).unwrap();
    assert_eq!(binding.name().to_str().unwrap(), "_ae_local_v");
    let mut atoms = Vec::new();
    cel_atoms(&binding.value_expr(), &mut atoms);
    assert!(atoms.contains(&"id:n".to_string()), "{atoms:?}");
    assert_eq!(types(lp.commands().iter()), [CommandType::ServerAction]);
    let on_success = lp.commands().get(0).unwrap().server_action_params().on_success();
    assert_eq!(write_of(on_success.get(0).unwrap()).1, ["id:_ae_local_v"]);
}

/// An `await` whose continuation would run something out of order keeps
/// the script tier: one in a nested block (what follows the block also
/// waits), one in a loop, and one of a call that is not a command.
#[test]
fn await_refusals_keep_the_script_tier() {
    let tsx = r#"
        export default function App() {
            const [sel, setSel] = useState('');
            const [items, setItems] = useState([1]);
            return (
                <VStack id="root">
                    <Button onTap={async () => { if (sel) { await Aether.serverAction('/api/x', {}); } setSel('after'); }}>a</Button>
                    <Button onTap={async () => { for (const i of items) { await Aether.serverAction('/api/x', {}); } }}>b</Button>
                    <Button onTap={async () => { await new Promise((r) => setTimeout(r, 10)); setSel('later'); }}>c</Button>
                </VStack>
            );
        }
    "#;
    let (screen, _) = compile_root(tsx);
    let root = screen.root();
    for i in 0..3 {
        scripted(&root, i);
    }
}

/// A server action's first `.then` parameter reads the command's
/// `target_binding` when the callback reads it (it used to lower as a
/// state key of the parameter's name); an unread one leaves the action
/// unbound.
#[test]
fn server_action_then_binds_its_result_when_read() {
    let tsx = r#"
        export default function App() {
            const [sel, setSel] = useState('');
            return (
                <VStack id="root">
                    <Button onTap={() => Aether.serverAction('/api/x', {}).then((res) => setSel(res.name))}>a</Button>
                    <Button onTap={() => Aether.serverAction('/api/x', {}).then((res) => setSel('ok'))}>b</Button>
                </VStack>
            );
        }
    "#;
    let (screen, _) = compile_root(tsx);
    let root = screen.root();
    let read = typed(&root, 0);
    let sap = read[0].server_action_params();
    assert_eq!(sap.target_binding().to_str().unwrap(), "_ae_local_res");
    let atoms = write_of(sap.on_success().get(0).unwrap()).1;
    assert!(atoms.contains(&"id:_ae_local_res".to_string()), "{atoms:?}");
    assert!(!atoms.iter().any(|a| a == "id:res.name"), "{atoms:?}");

    let unread = typed(&root, 1);
    assert!(unread[0].server_action_params().target_binding().is_empty());
}

/// `console.*` reports with inert arguments are dropped from a typed
/// handler; one whose argument calls something keeps the script tier, as
/// does a handler that only logs (it has no typed command to run).
#[test]
fn console_reports_are_dropped_from_typed_handlers() {
    let tsx = r#"
        export default function App() {
            const [sel, setSel] = useState('');
            return (
                <VStack id="root">
                    <Button onTap={() => { console.log('picked', sel, `at ${sel.length}`); setSel('a'); console.warn({ sel }); }}>a</Button>
                    <Button onTap={() => { console.log(String(sel).trim()); setSel('b'); }}>b</Button>
                    <Button onTap={() => { console.log('only'); }}>c</Button>
                    <Button onTap={() => { console.log(sel++); setSel('d'); }}>d</Button>
                </VStack>
            );
        }
    "#;
    let (screen, _) = compile_root(tsx);
    let root = screen.root();
    let dropped = typed(&root, 0);
    assert_eq!(types(dropped.iter().map(|c| c.as_view())), [CommandType::SetState], "{dropped:?}");
    assert!(scripted(&root, 1).contains("console.log"));
    scripted(&root, 2);
    scripted(&root, 3);
}

#[test]
fn test_dynamic_command_expr_fields_lower_across_all_13_commands() {
    let tsx = r#"
        import { useState } from 'react';
        export default function App() {
            const [k, setK] = useState('draft');
            const [ms, setMs] = useState(250);
            const [url, setUrl] = useState('/api/items');
            const [tag, setTag] = useState('feed:*');
            const [nodeId, setNodeId] = useState('card_1');
            const [dx, setDx] = useState(10);
            const [dy, setDy] = useState(20);
            const [title, setTitle] = useState('Hello');
            const [msg, setMsg] = useState('World');
            const [cls, setCls] = useState('active');
            return (
                <Box id="root">
                    <Button id="c0" onClick={() => localStorage.setItem(k, msg)} />
                    <Button id="c1" onClick={() => setTimeout(() => setK('done'), ms)} />
                    <Button id="c2" onClick={() => Aether.fetchResource('items', url)} />
                    <Button id="c3" onClick={() => Aether.invalidateResources(tag)} />
                    <Button id="c4" onClick={() => Aether.focus(nodeId)} />
                    <Button id="c5" onClick={() => Aether.blur(nodeId)} />
                    <Button id="c6" onClick={() => Aether.scrollIntoView(nodeId, { behavior: 'smooth' })} />
                    <Button id="c7" onClick={() => Aether.scrollTo(nodeId, { left: dx, top: dy })} />
                    <Button id="c8" onClick={() => alert(title, msg)} />
                    <Button id="c9" onClick={() => document.getElementById(nodeId).classList.toggle(cls)} />
                    <Button id="c10" onClick={() => { document.title = `${title} - ${msg}`; }} />
                    <Button id="c11" onClick={() => navigator.clipboard.writeText(msg)} />
                    <Button id="c12" onClick={() => navigator.share({ title, text: msg, url, dialogTitle: k })} />
                </Box>
            );
        }
    "#;
    let mut sink = DiagnosticSink::new();
    let pb = compile_tsx_with_sink_and_profile(
        tsx,
        Path::new("all_expr.tsx"),
        &mut sink,
        CompilerProfile::Parity,
    )
    .unwrap_or_else(|_| {
        panic!("all 13 commands should lower cleanly in Parity profile: {:?}", sink.diagnostics())
    });
    assert!(
        sink.diagnostics().iter().all(|d| d.code != "AE2104" && d.code != "AE2101"),
        "Expected no command fallback warnings: {:?}",
        sink.diagnostics()
    );
    let screen = UIScreen::parse(&pb).expect("parse");
    assert!(screen.script_module().is_empty(), "Expected zero script fallback");
    let root = screen.root();

    let c0 = typed(&root, 0).into_iter().next().unwrap();
    assert_eq!(c0.r#type(), CommandType::SetState);
    assert!(c0.set_state_params().has_key_expr());
    assert!(c0.set_state_params().has_value_expr());

    let c1 = typed(&root, 1).into_iter().next().unwrap();
    assert_eq!(c1.r#type(), CommandType::Delayed);
    assert!(c1.delayed_command_params().has_delay_ms_expr());

    let c2 = typed(&root, 2).into_iter().next().unwrap();
    assert_eq!(c2.r#type(), CommandType::FetchResource);
    assert_eq!(c2.fetch_resource_params().resource_id().to_str().unwrap(), "items");
    assert!(c2.fetch_resource_params().has_url_expr());

    let c3 = typed(&root, 3).into_iter().next().unwrap();
    assert_eq!(c3.r#type(), CommandType::InvalidateResources);
    assert!(c3.invalidate_resources_params().has_tag_pattern_expr());

    let c4 = typed(&root, 4).into_iter().next().unwrap();
    assert_eq!(c4.r#type(), CommandType::FocusNode);
    assert!(c4.focus_node_params().has_target_node_id_expr());

    let c5 = typed(&root, 5).into_iter().next().unwrap();
    assert_eq!(c5.r#type(), CommandType::BlurNode);
    assert!(c5.blur_node_params().has_target_node_id_expr());

    let c6 = typed(&root, 6).into_iter().next().unwrap();
    assert_eq!(c6.r#type(), CommandType::ScrollIntoView);
    assert!(c6.scroll_into_view_params().has_target_node_id_expr());
    assert!(c6.scroll_into_view_params().animated());

    let c7 = typed(&root, 7).into_iter().next().unwrap();
    assert_eq!(c7.r#type(), CommandType::ScrollNode);
    assert!(c7.scroll_node_params().has_target_node_id_expr());
    assert!(c7.scroll_node_params().has_x_expr());
    assert!(c7.scroll_node_params().has_y_expr());

    let c8 = typed(&root, 8).into_iter().next().unwrap();
    assert_eq!(c8.r#type(), CommandType::Dialog);
    assert!(c8.dialog_params().has_title_expr());
    assert!(c8.dialog_params().has_message_expr());

    let c9 = typed(&root, 9).into_iter().next().unwrap();
    assert_eq!(c9.r#type(), CommandType::ToggleClass);
    assert!(c9.toggle_class_params().has_target_node_id_expr());
    assert!(c9.toggle_class_params().has_class_name_expr());

    let c10 = typed(&root, 10).into_iter().next().unwrap();
    assert_eq!(c10.r#type(), CommandType::SetMetadata);
    assert!(c10.set_metadata_params().has_title_expr());

    let c11 = typed(&root, 11).into_iter().next().unwrap();
    assert_eq!(c11.r#type(), CommandType::Clipboard);
    assert!(c11.clipboard_params().has_text_expr());

    let c12 = typed(&root, 12).into_iter().next().unwrap();
    assert_eq!(c12.r#type(), CommandType::Share);
    assert!(c12.share_params().has_title_expr());
    assert!(c12.share_params().has_text_expr());
    assert!(c12.share_params().has_url_expr());
    assert!(c12.share_params().has_dialog_title_expr());
}

#[test]
fn phase_3b_spellings_and_continuations_lower_to_typed_commands() {
    let tsx = r#"
        export default function App() {
            const router = useRouter();
            const [items, { refetch }] = useQuery("items", "/api/items");
            const [done, setDone] = useState(false);
            const [copied, setCopied] = useState("");
            const [err, setErr] = useState("");

            return (
                <Box id="root">
                    <Button id="reload1" onTap={() => reload()}>R1</Button>
                    <Button id="reload2" onTap={() => router.reload()}>R2</Button>
                    <Button id="reval1" onTap={() => revalidate()}>V1</Button>
                    <Button id="reval2" onTap={() => Aether.revalidate("posts*")}>V2</Button>
                    <Button id="await-refetch" onTap={async () => {
                        await refetch();
                        setDone(true);
                    }}>AR</Button>
                    <Button id="await-clip-read" onTap={async () => {
                        try {
                            const text = await navigator.clipboard.readText();
                            setCopied(text);
                        } catch (e) {
                            setErr(e.message);
                        }
                    }}>ACR</Button>
                    <Button id="await-clip-write" onTap={async () => {
                        await navigator.clipboard.writeText(copied);
                        setDone(true);
                    }}>ACW</Button>
                    <Button id="then-fetch" onTap={() => {
                        Aether.fetchResource("a", "/api/a")
                            .then((res) => setCopied(res))
                            .catch((e) => setErr(e.message));
                    }}>TF</Button>
                </Box>
            );
        }
    "#;
    let pb = compile_str(tsx).expect("compile");
    let screen = UIScreen::parse(&pb).expect("parse");
    assert!(screen.script_module().is_empty(), "Expected zero script fallback");
    let root = screen.root();

    let c0 = typed(&root, 0).into_iter().next().unwrap();
    assert_eq!(c0.r#type(), CommandType::Navigate);
    assert!(c0.navigate_params().replace());

    let c1 = typed(&root, 1).into_iter().next().unwrap();
    assert_eq!(c1.r#type(), CommandType::Navigate);
    assert!(c1.navigate_params().replace());

    let c2 = typed(&root, 2).into_iter().next().unwrap();
    assert_eq!(c2.r#type(), CommandType::InvalidateResources);
    assert_eq!(c2.invalidate_resources_params().tag_pattern().to_str().unwrap(), "*");

    let c3 = typed(&root, 3).into_iter().next().unwrap();
    assert_eq!(c3.r#type(), CommandType::InvalidateResources);
    assert_eq!(c3.invalidate_resources_params().tag_pattern().to_str().unwrap(), "posts*");

    let c4 = typed(&root, 4).into_iter().next().unwrap();
    assert_eq!(c4.r#type(), CommandType::FetchResource);
    assert_eq!(c4.fetch_resource_params().resource_id().to_str().unwrap(), "items");
    assert!(c4.fetch_resource_params().force_refetch());
    assert_eq!(c4.fetch_resource_params().on_success().len(), 1);

    let c5 = typed(&root, 5).into_iter().next().unwrap();
    assert_eq!(c5.r#type(), CommandType::Clipboard);
    assert_eq!(c5.clipboard_params().target_binding().to_str().unwrap(), "_ae_local_text");
    assert_eq!(c5.clipboard_params().error_state_key().to_str().unwrap(), "__ae_action_error");
    assert_eq!(c5.clipboard_params().on_success().len(), 1);
    assert_eq!(c5.clipboard_params().on_error().len(), 1);

    let c6 = typed(&root, 6).into_iter().next().unwrap();
    assert_eq!(c6.r#type(), CommandType::Clipboard);
    assert!(c6.clipboard_params().has_text_expr());
    assert_eq!(c6.clipboard_params().on_success().len(), 1);

    let c7 = typed(&root, 7).into_iter().next().unwrap();
    assert_eq!(c7.r#type(), CommandType::FetchResource);
    assert_eq!(c7.fetch_resource_params().target_binding().to_str().unwrap(), "_ae_local_res");
    assert_eq!(c7.fetch_resource_params().error_state_key().to_str().unwrap(), "__ae_action_error");
    assert_eq!(c7.fetch_resource_params().on_success().len(), 1);
    assert_eq!(c7.fetch_resource_params().on_error().len(), 1);
}

/// Android and iOS start a `PARALLEL`'s branches without joining the
/// asynchronous ones, so `await Promise.all([..requests]); rest` stays a script
/// rather than running `rest` before the requests finish.
#[test]
fn awaited_promise_all_over_requests_stays_a_script() {
    let tsx = r#"
        export default function App() {
            const [done, setDone] = useState(false);
            return (
                <Box id="root">
                    <Button id="await-parallel" onTap={async () => {
                        await Promise.all([
                            Aether.fetchResource("a", "/api/a"),
                            Aether.fetchResource("b", "/api/b"),
                        ]);
                        setDone(true);
                    }}>AP</Button>
                    <Button id="then-parallel" onTap={() => {
                        Promise.all([
                            Aether.serverAction("/api/a"),
                            Aether.serverAction("/api/b"),
                        ]).then(() => setDone(true));
                    }}>TP</Button>
                </Box>
            );
        }
    "#;
    let (screen, _) = compile_root(tsx);
    let root = screen.root();
    for i in 0..2 {
        let (_, script) = tiers_of(&root, i);
        assert!(!script.is_empty(), "child {i} should stay a script");
    }
}

/// An awaited call or promise-chain root the author bound (a prop, a body
/// constant) is theirs whatever it is called, as for a plain call: `await
/// refetch()` / `await parallel()` of the author's own function is no
/// `FETCH_RESOURCE` / `PARALLEL`.
#[test]
fn awaited_calls_of_the_authors_functions_are_not_commands() {
    let tsx = r#"
        export default function App({ refetch }) {
            const [done, setDone] = useState(false);
            const parallel = useCallback(async () => { await refetch(); }, []);
            return (
                <Box id="root">
                    <Button id="await-prop" onTap={async () => {
                        await refetch();
                        setDone(true);
                    }}>AR</Button>
                    <Button id="await-const" onTap={async () => {
                        await parallel();
                        setDone(true);
                    }}>AP</Button>
                </Box>
            );
        }
    "#;
    let (screen, _) = compile_root(tsx);
    let root = screen.root();
    for i in 0..2 {
        let (cmds, _) = tiers_of(&root, i);
        assert!(
            !cmds
                .iter()
                .any(|c| matches!(c.r#type(), CommandType::FetchResource | CommandType::Parallel)),
            "child {i}: {cmds:?}"
        );
    }
}

/// A `fetch` naming a header every client drops (`Authorization`, ...) stays
/// a script, which sends it; a computed `querySelector` selector is a node id
/// only when it visibly starts with `#`.
#[test]
fn fetch_with_forbidden_headers_and_non_id_selectors_stay_scripts() {
    let tsx = r#"
        export default function App() {
            const [token, setToken] = useState("t");
            const [row, setRow] = useState("1");
            return (
                <Box id="root">
                    <Button id="auth" onTap={() => {
                        fetch("/api/me", { headers: { Authorization: `Bearer ${token}` } });
                    }}>A</Button>
                    <Button id="by-class" onTap={() => {
                        document.querySelector(".row-" + row).focus();
                    }}>C</Button>
                    <Button id="by-id" onTap={() => {
                        document.querySelector(`#row-${row}`).focus();
                    }}>I</Button>
                </Box>
            );
        }
    "#;
    let (screen, _) = compile_root(tsx);
    let root = screen.root();
    for i in 0..2 {
        let (_, script) = tiers_of(&root, i);
        assert!(!script.is_empty(), "child {i} should stay a script");
    }
    let by_id = typed(&root, 2).into_iter().next().unwrap();
    assert_eq!(by_id.r#type(), CommandType::FocusNode);
    assert!(by_id.focus_node_params().has_target_node_id_expr());
}

#[test]
fn phase_3c_dynamic_server_action_and_fetch_lower_to_typed_commands() {
    let tsx = r#"
        import { useState, Box, Button, Aether } from '@aether/ui';

        export default function App() {
            const [itemId, setItemId] = useState('42');
            const [status, setStatus] = useState('');
            const [data, setData] = useState('');
            return (
                <Box id="root">
                    <Button id="sa_dyn" onClick={() => {
                        Aether.serverAction(`/api/items/${itemId}`, { id: itemId, mode: 'fast' });
                    }}>SA</Button>
                    <Button id="fetch_ff" onClick={() => {
                        fetch(`/api/ping/${itemId}`, {
                            method: 'POST',
                            headers: { 'X-Item': itemId },
                            body: JSON.stringify({ id: itemId }),
                        });
                    }}>FF</Button>
                    <Button id="fetch_await" onClick={async () => {
                        const res = await fetch(`/api/items/${itemId}`, { method: 'DELETE' });
                        if (res.ok) {
                            const body = await res.json();
                            setData(body.name);
                        } else {
                            setStatus(`err:${res.status}`);
                        }
                    }}>FA</Button>
                    <Button id="fetch_chain" onClick={() => {
                        fetch(`/api/items/${itemId}`, {
                            method: 'PUT',
                            body: `raw:${itemId}`,
                        })
                            .then(r => r.json())
                            .then(d => setData(d.title))
                            .catch(err => setStatus(err.message));
                    }}>FC</Button>
                </Box>
            );
        }
    "#;
    let pb = compile_str(tsx).expect("compile");
    let screen = UIScreen::parse(&pb).expect("parse");
    assert!(screen.script_module().is_empty(), "Expected zero script fallback");
    let root = screen.root();

    let c0 = typed(&root, 0).into_iter().next().unwrap();
    assert_eq!(c0.r#type(), CommandType::ServerAction);
    let sap0 = c0.server_action_params();
    assert!(sap0.has_url_expr());
    assert!(sap0.has_params_expr());
    assert_eq!(sap0.params().get("mode").unwrap().string_value().to_str().unwrap(), "fast");

    let c1 = typed(&root, 1).into_iter().next().unwrap();
    assert_eq!(c1.r#type(), CommandType::ServerAction);
    let sap1 = c1.server_action_params();
    assert!(sap1.has_url_expr());
    assert!(sap1.has_headers_expr());
    assert!(sap1.has_params_expr());
    assert_eq!(sap1.method(), layout_rust_proto::HttpMethod::Post);
    assert_eq!(sap1.response_mode(), layout_rust_proto::ActionResponseMode::Raw);
    assert!(sap1.http_errors_succeed());

    let c2 = typed(&root, 2).into_iter().next().unwrap();
    assert_eq!(c2.r#type(), CommandType::ServerAction);
    let sap2 = c2.server_action_params();
    assert!(sap2.has_url_expr());
    assert_eq!(sap2.method(), layout_rust_proto::HttpMethod::Delete);
    assert_eq!(sap2.response_mode(), layout_rust_proto::ActionResponseMode::Raw);
    assert_eq!(sap2.response_binding().to_str().unwrap(), "_ae_local_res");
    assert_eq!(sap2.target_binding().to_str().unwrap(), "_ae_local_body");
    assert!(sap2.http_errors_succeed());
    assert_eq!(sap2.on_success().len(), 2);

    let c3 = typed(&root, 3).into_iter().next().unwrap();
    assert_eq!(c3.r#type(), CommandType::ServerAction);
    let sap3 = c3.server_action_params();
    assert!(sap3.has_url_expr());
    assert!(sap3.has_body_expr());
    assert_eq!(sap3.method(), layout_rust_proto::HttpMethod::Put);
    assert_eq!(sap3.response_mode(), layout_rust_proto::ActionResponseMode::Raw);
    assert_eq!(sap3.target_binding().to_str().unwrap(), "_ae_local_d");
    assert_eq!(sap3.on_success().len(), 1);
    assert_eq!(sap3.on_error().len(), 1);
}

/// `res.text()` binds the body as text (`response_as_text`), `res.json()` as
/// JSON; `JSON.stringify` of anything but an object literal travels as the
/// text it makes (`jsonStringify` in `body_expr`); a GET with a body stays a
/// script, as `fetch` throws; a computed parameters value is `params_expr`.
#[test]
fn fetch_body_reads_bodies_and_computed_params_lower_faithfully() {
    let tsx = r#"
        export default function App() {
            const [items, setItems] = useState([1, 2]);
            const [raw, setRaw] = useState("");
            const [payload, setPayload] = useState({ a: 1 });
            return (
                <Box id="root">
                    <Button id="await-text" onTap={async () => {
                        const res = await fetch("/api/raw");
                        const t = await res.text();
                        setRaw(t);
                    }}>T</Button>
                    <Button id="chain-json" onTap={() => {
                        fetch("/api/items").then(r => r.json()).then(d => setItems(d));
                    }}>J</Button>
                    <Button id="stringify-list" onTap={() => {
                        fetch("/api/items", { method: "POST", body: JSON.stringify(items) });
                    }}>L</Button>
                    <Button id="get-with-body" onTap={() => {
                        fetch("/api/items", { body: JSON.stringify({ a: 1 }) });
                    }}>G</Button>
                    <Button id="var-params" onTap={() => {
                        Aether.serverAction("/api/save", payload);
                    }}>V</Button>
                </Box>
            );
        }
    "#;
    let (screen, _) = compile_root(tsx);
    let root = screen.root();

    let text = typed(&root, 0).into_iter().next().unwrap();
    assert!(text.server_action_params().response_as_text());

    let json = typed(&root, 1).into_iter().next().unwrap();
    assert!(!json.server_action_params().response_as_text());
    assert!(!json.server_action_params().target_binding().is_empty());

    let list = typed(&root, 2).into_iter().next().unwrap();
    let lp = list.server_action_params();
    assert!(lp.has_body_expr());
    assert!(!lp.has_params_expr());
    assert_eq!(lp.body_expr().call_expr().function().to_str().unwrap(), "jsonStringify");

    let (_, script) = tiers_of(&root, 3);
    assert!(!script.is_empty(), "a GET with a body stays a script");

    let var = typed(&root, 4).into_iter().next().unwrap();
    assert!(var.server_action_params().has_params_expr());
}

/// Swipe handlers that lower to plain commands merge into one `onDragEnd`
/// action silently; a debounced one cannot merge, lands as a second
/// `onDragEnd` action that clients never dispatch, and is reported as AE2114.
#[test]
fn unmergeable_swipe_handler_reports_ae2114() {
    let card = |right: &str| {
        format!(
            r#"
            import Aether, {{ useState, Box }} from 'aetherux';
            export default function App() {{
                const [step, setStep] = useState(0);
                return (
                    <Box id="root">
                        <Box id="card" onSwipeLeft={{() => setStep(step + 1)}} onSwipeRight={{{right}}} />
                    </Box>
                );
            }}
            "#
        )
    };
    let ae2114 = |sink: &aether_web_ssr::DiagnosticSink| -> Vec<String> {
        sink.diagnostics()
            .iter()
            .filter(|d| d.code == "AE2114")
            .map(|d| d.message.clone())
            .collect()
    };

    let (screen, sink) = compile_root(&card("() => setStep(step - 1)"));
    assert_eq!(screen.root().children().get(0).unwrap().actions().len(), 1, "{}", sink.to_text());
    assert!(ae2114(&sink).is_empty(), "{}", sink.to_text());

    let (screen, sink) = compile_root(&card("debounce(() => setStep(step - 1), 200)"));
    assert_eq!(screen.root().children().get(0).unwrap().actions().len(), 2, "{}", sink.to_text());
    let found = ae2114(&sink);
    assert_eq!(found.len(), 1, "{}", sink.to_text());
    assert!(found[0].contains("`onSwipeRight`"), "{}", found[0]);
}

#[test]
fn script_bearing_swipe_handlers_coalesce_into_one_drag_end_action() {
    let ae2114 = |sink: &aether_web_ssr::DiagnosticSink| -> Vec<String> {
        sink.diagnostics()
            .iter()
            .filter(|d| d.code == "AE2114")
            .map(|d| d.message.clone())
            .collect()
    };

    // Two plain Script swipe handlers merge into one action with both direction guards.
    let script_src = r#"
        import Aether, { useState, Box } from 'aetherux';
        export default function App() {
            const [items] = useState([{ id: '1' }]);
            const handleRow = (id, kind) => {
                try { Aether.write('last', id + ':' + kind); } catch (e) {}
            };
            return (
                <Box id="root">
                    {items.map((item) => (
                        <Box
                            key={item.id}
                            id="row"
                            onSwipeRight={() => handleRow(item.id, 'archive')}
                            onSwipeLeft={() => handleRow(item.id, 'trash')}
                        />
                    ))}
                </Box>
            );
        }
    "#;
    let (screen, sink) = compile_root(script_src);
    assert!(ae2114(&sink).is_empty(), "{}", sink.to_text());
    let repeater = screen.root().children().get(0).unwrap();
    let row = repeater.children().get(0).unwrap();
    assert_eq!(row.actions().len(), 1, "{}", sink.to_text());
    let act = row.actions().get(0).unwrap();
    assert_eq!(act.trigger().to_str().unwrap_or(""), "onDragEnd");
    let script = act.script_payload().to_str().unwrap_or("");
    let web_script = act.trusted_web_script().to_str().unwrap_or("");
    let combined = if !web_script.is_empty() { web_script } else { script };
    assert!(combined.contains("=== 'right'"), "{combined}");
    assert!(combined.contains("=== 'left'"), "{combined}");
    assert!(combined.contains("archive"), "{combined}");
    assert!(combined.contains("trash"), "{combined}");
    assert_eq!(
        combined.matches("(() => {").count(),
        2,
        "each merged handler must be isolated: {combined}"
    );

    // Two TypedWithWebScript swipe handlers on a route that keeps its script_module
    // merge both commands and trusted_web_script.
    let helper_src = r#"
        import Aether, { useState, Box } from 'aetherux';
        export default function App() {
            const [items] = useState([{ id: '1' }]);
            const [last, setLast] = useState('');
            const keepModule = () => { try { Aether.write('k', '1'); } catch (e) {} };
            const handleRow = (id, kind) => {
                setLast(id + ':' + kind);
            };
            return (
                <Box id="root">
                    {items.map((item) => (
                        <Box
                            key={item.id}
                            id="row"
                            onSwipeRight={() => handleRow(item.id, 'archive')}
                            onSwipeLeft={() => handleRow(item.id, 'trash')}
                        />
                    ))}
                    <Box id="keep" onClick={() => keepModule()} />
                </Box>
            );
        }
    "#;
    let (screen, sink) = compile_root(helper_src);
    assert!(ae2114(&sink).is_empty(), "{}", sink.to_text());
    let repeater = screen.root().children().get(0).unwrap();
    let row = repeater.children().get(0).unwrap();
    assert_eq!(row.actions().len(), 1, "{}", sink.to_text());
    let act = row.actions().get(0).unwrap();
    assert_eq!(act.commands().len(), 2, "{}", sink.to_text());
    let ws = act.trusted_web_script().to_str().unwrap_or("");
    assert!(
        ws.contains("=== 'right'") && ws.contains("=== 'left'"),
        "expected both merged web scripts: {ws}"
    );

    // Mixing Typed and TypedWithWebScript merges commands and clears trusted_web_script
    // so web does not drop the Typed branch.
    let mixed_typed_src = r#"
        import Aether, { useState, Box } from 'aetherux';
        export default function App() {
            const [items] = useState([{ id: '1' }]);
            const [last, setLast] = useState('');
            const keepModule = () => { try { Aether.write('k', '1'); } catch (e) {} };
            const handleRow = (id, kind) => {
                setLast(id + ':' + kind);
            };
            return (
                <Box id="root">
                    {items.map((item) => (
                        <Box
                            key={item.id}
                            id="row"
                            onSwipeRight={() => handleRow(item.id, 'archive')}
                            onSwipeLeft={() => setLast('left')}
                        />
                    ))}
                    <Box id="keep" onClick={() => keepModule()} />
                </Box>
            );
        }
    "#;
    let (screen, sink) = compile_root(mixed_typed_src);
    assert!(ae2114(&sink).is_empty(), "{}", sink.to_text());
    let row = screen.root().children().get(0).unwrap().children().get(0).unwrap();
    assert_eq!(row.actions().len(), 1, "{}", sink.to_text());
    let act = row.actions().get(0).unwrap();
    assert_eq!(act.commands().len(), 2, "{}", sink.to_text());
    assert!(act.trusted_web_script().is_empty(), "{}", sink.to_text());

    // Mixing Typed + Script + Script reports AE2114 for BOTH shadowed handlers.
    let mixed_script_src = r#"
        import Aether, { useState, Box } from 'aetherux';
        export default function App() {
            const [step, setStep] = useState(0);
            const run = (tag) => { try { Aether.write('last', tag); } catch (e) {} };
            return (
                <Box id="root">
                    <Box
                        id="card"
                        onSwipeUp={() => setStep(step + 1)}
                        onSwipeLeft={() => run('l')}
                        onSwipeRight={() => run('r')}
                    />
                </Box>
            );
        }
    "#;
    let (screen, sink) = compile_root(mixed_script_src);
    assert_eq!(screen.root().children().get(0).unwrap().actions().len(), 3, "{}", sink.to_text());
    assert_eq!(ae2114(&sink).len(), 2, "{}", sink.to_text());
}

/// An inlined helper's argument written in a list row (`togglePin(item.id)`)
/// is not captured by a callback in the helper that names its own
/// parameter `item` (`tracks.map((item) => item.id === id ? ..)`): the
/// comprehension variable is renamed, so the test compares the element's id
/// with the row's (`_ae_item_N.id == item.id`) rather than `item.id ==
/// item.id`, which pinned every row. Without the clash nothing is renamed.
#[test]
fn inlined_helper_argument_is_not_captured_by_a_callback_parameter() {
    let src = |param: &str| {
        format!(
            r##"
            export default function App() {{
                const [tracks, setTracks] = useState([{{ id: 1, pinned: false }}, {{ id: 2, pinned: false }}]);
                const togglePin = (id) => {{
                    setTracks(tracks.map(({param}) => {param}.id === id ? {{ ...{param}, pinned: !{param}.pinned }} : {param}));
                }};
                return (
                    <Box id="root">
                        {{tracks.map((item) => (
                            <Box key={{item.id}} onClick={{() => togglePin(item.id)}} />
                        ))}}
                    </Box>
                );
            }}
        "##
        )
    };
    let compile = |tsx: String| {
        let mut sink = aether_web_ssr::DiagnosticSink::new();
        compile_tsx_with_sink(&tsx, Path::new("capture.tsx"), &mut sink).expect("compile")
    };
    let contains = |pb: &[u8], needle: &[u8]| pb.windows(needle.len()).any(|w| w == needle);

    let clashing = compile(src("item"));
    assert!(contains(&clashing, b"_ae_item_"), "comprehension variable not renamed");
    assert!(contains(&clashing, b"item.id"));
    assert!(!contains(&clashing, b"__ae_cap__"), "sentinel leaked");

    let distinct = compile(src("t"));
    assert!(!contains(&distinct, b"_ae_"));
    assert!(contains(&distinct, b"t.id"));
}

#[test]
fn conditional_and_logical_handlers_lower_to_typed_commands() {
    let tsx = r#"
        export default function App() {
            const [alexLiked, setAlexLiked] = useState(false);
            const [enabled, setEnabled] = useState(true);
            const [count, setCount] = useState(0);
            const items = [{ id: 'alex' }, { id: 'sam' }];
            return (
                <Box id="root">
                    {items.map((item) => (
                        <Button
                            key={item.id}
                            id={`like_${item.id}`}
                            onClick={item.id === 'alex' ? () => setAlexLiked(!alexLiked) : undefined}
                        />
                    ))}
                    <Button
                        id="dyn_ternary"
                        onClick={enabled ? () => setCount(count + 1) : undefined}
                    />
                    <Button
                        id="dyn_both"
                        onClick={enabled ? () => setCount(count + 1) : () => setCount(0)}
                    />
                    <Button
                        id="body_logical"
                        onClick={() => enabled && setCount(count + 1)}
                    />
                    <Button
                        id="top_logical"
                        onClick={enabled && (() => setCount(count + 1))}
                    />
                </Box>
            );
        }
    "#;
    let (screen, sink) = compile_root(tsx);
    assert!(sink.diagnostics().is_empty(), "{}", sink.to_text());
    let root = screen.root();

    // Unrolled row 0 ('alex'): typed ToggleState on alexLiked.
    let alex_cmds = typed(&root, 0);
    assert_eq!(types(alex_cmds.iter().map(|c| c.as_view())), [CommandType::ToggleState]);
    assert_eq!(alex_cmds[0].toggle_state_params().key().to_str().unwrap(), "alexLiked");

    // Unrolled row 1 ('sam'): `undefined` branch is moot and emits no action.
    assert!(root.children().get(1).unwrap().actions().is_empty());

    // Dynamic ternary / logical handlers lower to predicated typed SetState commands.
    for idx in 2..=5 {
        let cmds = typed(&root, idx);
        assert_eq!(types(cmds.iter().map(|c| c.as_view())), [CommandType::SetState], "idx={idx}");
        assert_eq!(cmds[0].set_state_params().key().to_str().unwrap(), "count");
    }
}

#[test]
fn test_parse_int_helper_inlining_and_map_mutations_and_spreads() {
    let tsx = r#"
        function Seat({ id, label, status, onSelect }) {
            return <Button id={id} onClick={onSelect}><Text>{label}: {status}</Text></Button>;
        }
        function SliderRow({ value, onChange }) {
            return (
                <Input
                    type="range"
                    value={value}
                    onChange={(e) => onChange(parseInt(e.target.value, 10))}
                />
            );
        }
        export default function App() {
            const { width } = useWindowDimensions() || { width: 800, height: 600 };
            const [band, setBand] = useState(5);
            const [playing, setPlaying] = useState(true);
            const [showModal, setShowModal] = useState(false);
            const [items, setItems] = useState([{ id: 'a', label: '1A', status: 'free', duration: 10 }]);
            const seats = [{ id: 's0', label: 'Seat 0', status: 'open' }];

            useEffect(() => {
                let timer;
                if (playing) {
                    timer = setInterval(() => {
                        setBand((b) => b + 1);
                    }, 1000);
                } else {
                    clearInterval(timer);
                    setPlaying(false);
                }
                return () => clearInterval(timer);
            }, []);

            const modal = showModal ? <Box id="modal"><Text>Modal {width}</Text></Box> : null;

            const bumpDuration = () => {
                const clone = [...items];
                clone[0]['duration'] += 5;
                setItems(clone);
            };

            return (
                <Box id="root">
                    <SliderRow value={band} onChange={(val) => setBand(val)} />
                    <Seat {...seats[0]} onSelect={bumpDuration} />
                    {items.map((item) => (
                        <Seat key={item.id} {...item} onSelect={bumpDuration} />
                    ))}
                    {modal}
                </Box>
            );
        }
    "#;
    let (screen, sink) = compile_root(tsx);
    assert!(sink.diagnostics().is_empty(), "{}", sink.to_text());
    assert!(screen.has_root());
}
