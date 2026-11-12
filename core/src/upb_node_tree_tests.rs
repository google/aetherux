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

//! Unit tests for `UpbNodeTree`.

use super::*;

use layout_proto::{NodeType, UINode};
use protobuf::Serialize as _;

fn leaf(id: &str, text: &str) -> UINode {
    let mut node = UINode::new();
    node.set_id(id);
    node.set_type(NodeType::Text);
    node.set_text_value(text);
    node
}

fn sample_screen_bytes() -> Vec<u8> {
    let mut root = UINode::new();
    root.set_id("root");
    root.set_type(NodeType::Box);

    let mut stack = UINode::new();
    stack.set_id("stack");
    stack.set_type(NodeType::Stack);
    stack.children_mut().push(leaf("hello", "Hello"));
    stack.children_mut().push(leaf("world", "World"));

    root.children_mut().push(stack);
    root.children_mut().push(leaf("footer", "Footer"));

    let mut screen = UIScreen::new();
    screen.set_screen_id("test_screen");
    screen.set_title("Test Screen");
    screen.set_root(root);
    screen.serialize().expect("serialize UIScreen")
}

#[path = "upb_node_tree_tests/arena_tests.rs"]
mod arena_tests;
#[path = "upb_node_tree_tests/edit_tests.rs"]
mod edit_tests;
/// `TreeEdit::ReconcileChildren` and the explicit child lists it produces.
#[cfg(test)]
#[path = "upb_node_tree_tests/reconcile_tests.rs"]
mod reconcile_tests;
#[path = "upb_node_tree_tests/render_flag_tests.rs"]
mod render_flag_tests;
#[path = "upb_node_tree_tests/style_phase_tests.rs"]
mod style_phase_tests;
#[path = "upb_node_tree_tests/text_tests.rs"]
mod text_tests;

#[cfg(test)]
#[path = "upb_node_tree_tests/topology_tests.rs"]
mod topology_tests;

#[cfg(test)]
#[path = "upb_node_tree_tests/flat_mode_tests.rs"]
mod flat_mode_tests;

#[cfg(test)]
#[path = "upb_node_tree_tests/inherit_tests.rs"]
mod inherit_tests;

/// Phase 1 coverage report: the share of `FLAT_PURE`, `FLAT_HYBRID` and `FLAT_COMPOSE` items in
/// the virtualized vertical lists of the benchmark layouts that exist in Aether form, printed with
/// `eprintln!` (run with `--test_output=all` to read it).
///
/// The video card has no Aether layout in the repository, so it is not covered.
#[cfg(test)]
#[path = "upb_node_tree_tests/flat_coverage.rs"]
pub(crate) mod flat_coverage;

use arena_tests::*;
use style_phase_tests::*;
