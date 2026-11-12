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

//! Lowers Flutter `Table`, `TableRow`, and `TableCell` widgets into semantic
//! `<table>`, `<thead>`, `<tbody>`, `<tr>`, `<th>`, and `<td>` elements.

use crate::ast::WidgetNode;
use crate::lower::state_class::SetterContext;
use crate::lower::widgets::{format_element_attrs, lower_widget_node_to_tsx};
use crate::lower::wrapper_fold::FoldedWrapperProps;
use crate::workspace::DartWorkspace;

/// Lowers a `Table(children: [TableRow(...), ...])` widget into semantic HTML table markup.
pub fn lower_table_widget_tsx(
    node: &WidgetNode,
    folded: &FoldedWrapperProps,
    ws: &DartWorkspace,
    setter_ctx: &SetterContext,
    indent: usize,
) -> String {
    let pad = "  ".repeat(indent);
    let attrs = format_element_attrs(folded, ws, setter_ctx);
    let mut rows_tsx = Vec::new();
    for (r_idx, row) in node.children().into_iter().enumerate() {
        let cell_tag = if r_idx == 0 { "th" } else { "td" };
        let cells = row
            .children()
            .into_iter()
            .map(|c| {
                let inner = lower_widget_node_to_tsx(c, ws, setter_ctx, 0);
                format!("{pad}    <{cell_tag}>{}</{cell_tag}>", inner.trim())
            })
            .collect::<Vec<_>>()
            .join("\n");
        rows_tsx.push(format!("{pad}  <tr>\n{cells}\n{pad}  </tr>"));
    }
    format!(
        "{pad}<table{attrs}>\n{pad}  <tbody>\n{}\n{pad}  </tbody>\n{pad}</table>",
        rows_tsx.join("\n")
    )
}
