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

use aether_wire::Canonical;

pub fn compute_upb_screen_lfh(screen: &layout_rust_proto::UIScreenView<'_>) -> String {
    let bytes = screen.serialize_canonical().unwrap_or_default();
    aether_lfh::screen_lfh(&bytes)
}

pub fn compute_upb_node_lfh(node: &layout_rust_proto::UINodeView<'_>) -> String {
    aether_lfh::subtree_lfh(*node)
}
