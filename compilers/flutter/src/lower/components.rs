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

//! Inlines user-defined `StatelessWidget` components (`TutorialHeader`,
//! `GreetingCard`, etc.) and binds named constructor arguments to JSX props.

use crate::ast::WidgetNode;
use crate::lower::actions::lower_dart_callback_to_tsx;
use crate::lower::state_class::SetterContext;
use crate::lower::wrapper_fold::FoldedWrapperProps;

/// Lowers a call to a user-defined `StatelessWidget` component (`GreetingCard`,
/// `TutorialHeader`) into a JSX component invocation.
pub fn lower_custom_component_tsx(
    node: &WidgetNode,
    _folded: &FoldedWrapperProps,
    setter_ctx: &SetterContext,
    indent: usize,
) -> Option<String> {
    let first_ch = node.widget_type.chars().next()?;
    if !first_ch.is_ascii_uppercase() || node.widget_type.contains('.') {
        return None;
    }
    if matches!(
        node.widget_type.as_str(),
        "Container" | "SizedBox" | "Padding" | "Center" | "Align" | "Divider"
    ) {
        return None;
    }
    let pad = "  ".repeat(indent);
    let mut prop_strs = Vec::new();
    for (k, v) in &node.named_args {
        if k == "key" {
            continue;
        }
        let trimmed = v.as_str().trim();
        let is_plain_string = ((trimmed.starts_with('\'') && trimmed.ends_with('\''))
            || (trimmed.starts_with('"') && trimmed.ends_with('"')))
            && !trimmed.contains('$');
        if is_plain_string {
            let clean = &trimmed[1..trimmed.len() - 1];
            prop_strs.push(format!("{k}=\"{clean}\""));
        } else if matches!(v.expr().kind, crate::syntax::Kind::Closure { .. }) {
            let lowered_cb = lower_dart_callback_to_tsx(trimmed, setter_ctx);
            prop_strs.push(format!("{k}={{{lowered_cb}}}"));
        } else {
            let lowered_expr = crate::expr::lower_dart_code(v);
            prop_strs.push(format!("{k}={{{lowered_expr}}}"));
        }
    }
    let props_joined =
        if prop_strs.is_empty() { String::new() } else { format!(" {}", prop_strs.join(" ")) };
    Some(format!("{pad}<{}{props_joined} />", node.widget_type))
}
