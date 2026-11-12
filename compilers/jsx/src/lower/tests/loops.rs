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

//! Loops over a runtime list as `FOR_EACH` (STATE_SEMANTICS.md §18.1).
#![cfg(test)]

use super::commands::tiers_of;
use super::*;
use layout_rust_proto::{Command, CommandType};

fn compile_root(tsx: &str) -> UIScreen {
    let mut sink = aether_web_ssr::DiagnosticSink::new();
    let pb = compile_tsx_with_sink(tsx, Path::new("loops.tsx"), &mut sink)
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

/// `for...of` and `.forEach` over a state list whose body has a side effect
/// other than a setter lower to one `FOR_EACH`, the body reading the element
/// (and index) through the command's bindings.
#[test]
fn runtime_list_loops_lower_to_for_each() {
    let tsx = r#"
            export default function App() {
                const [items, setItems] = useState([]);
                const [last, setLast] = useState("");
                return (
                    <Box id="root">
                        <Button id="for_of" onTap={() => {
                            for (const it of items) {
                                Aether.focus(it.id);
                                setLast(it.id);
                            }
                        }}>a</Button>
                        <Button id="for_each" onTap={() => {
                            items.forEach((it, i) => {
                                Aether.focus(it.id);
                                setLast(i);
                            });
                        }}>b</Button>
                    </Box>
                );
            }
        "#;
    let screen = compile_root(tsx);
    let root = screen.root();

    let for_of = typed(&root, 0);
    assert_eq!(for_of.len(), 1, "{for_of:?}");
    assert_eq!(for_of[0].r#type(), CommandType::ForEach);
    let p = for_of[0].for_each_params();
    assert_eq!(p.item_binding().to_str().unwrap(), "_ae_local_it");
    assert_eq!(p.index_binding().to_str().unwrap(), "");
    assert_eq!(types(p.commands()), [CommandType::FocusNode, CommandType::SetState]);
    let body: Vec<Command> = p.commands().iter().map(|c| c.to_owned()).collect();
    assert!(crate::lower::snapshot::commands_mention(&body, "_ae_local_it"), "{body:?}");

    let for_each = typed(&root, 1);
    assert_eq!(for_each.len(), 1, "{for_each:?}");
    let p = for_each[0].for_each_params();
    assert_eq!(p.item_binding().to_str().unwrap(), "_ae_local_it");
    assert_eq!(p.index_binding().to_str().unwrap(), "_ae_local_i");
    let body: Vec<Command> = p.commands().iter().map(|c| c.to_owned()).collect();
    assert!(crate::lower::snapshot::commands_mention(&body, "_ae_local_i"), "{body:?}");
}

/// A body with a request, or one that leaves the loop early, keeps the
/// script tier.
#[test]
fn async_or_early_exit_loops_stay_script() {
    let tsx = r#"
            export default function App() {
                const [items, setItems] = useState([]);
                return (
                    <Box id="root">
                        <Button id="request" onTap={() => {
                            for (const it of items) {
                                Aether.dispatchAction("/api/save", {id: it.id});
                            }
                        }}>a</Button>
                        <Button id="early" onTap={() => {
                            for (const it of items) {
                                if (it.done) break;
                                Aether.focus(it.id);
                            }
                        }}>b</Button>
                    </Box>
                );
            }
        "#;
    let screen = compile_root(tsx);
    let root = screen.root();
    scripted(&root, 0);
    scripted(&root, 1);
}
