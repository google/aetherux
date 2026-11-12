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

//! Lowers Flutter `ListView.builder` and `GridView.builder` widgets into
//! canonical Aether repeater `.map((item, index) => ...)` blocks.

use crate::ast::WidgetNode;
use crate::lower::wrapper_fold::FoldedWrapperProps;

/// Lowers a `ListView.builder(itemCount: list.length, itemBuilder: ...)` node into TSX.
pub fn lower_listview_builder_tsx(
    node: &WidgetNode,
    _folded: &FoldedWrapperProps,
    indent: usize,
) -> String {
    let pad = "  ".repeat(indent);
    let item_count = node.named_args.get("itemCount").map(|s| s.as_str()).unwrap_or("items.length");
    let collection = item_count.strip_suffix(".length").unwrap_or("items").trim();
    format!("{pad}{{{collection}.map((item, index) => (<div key={{item.id ?? index}}>{{item.title ?? item}}</div>))}}")
}
