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

//! Lowers Dart iterable pipelines (`.where(...)`, `.map(...)`, `.toList()`)
//! into canonical CEL / TSX comprehension chains (`.filter(...)`, `.map(...)`).

use crate::syntax::{named, positional, Kind, Node, SourceFile};

/// Lowers a Dart comprehension call node (`List.of`, `List.from`, `.toList()`,
/// `.toSet()`, `.firstWhere(...)`, `.where(...)`, `.indexWhere(...)`, `.any(...)`).
pub fn lower_comprehension_call_node(node: &Node, file: &SourceFile) -> Option<String> {
    let Kind::Call { callee, args } = &node.kind else {
        return None;
    };
    let callee_inner = callee.without_const();
    if matches!(callee_inner.qualified(), Some(("List", "of" | "from"))) && args.len() == 1 {
        let inner = crate::expr::lower_dart_node(&args[0], file);
        return Some(format!("[...{inner}]"));
    }
    let Kind::Member { target, name, null_safe } = &callee_inner.kind else {
        return None;
    };
    let recv_node = crate::expr::unwrap_assert(target);
    let dot = if *null_safe { "?." } else { "." };

    if !*null_safe && (name == "toList" || name == "toSet") && args.is_empty() {
        if let Kind::Member { target: map_target, name: map_prop, null_safe: false } =
            &recv_node.kind
        {
            if map_prop == "keys" || map_prop == "values" {
                let obj_fn = if map_prop == "keys" { "Object.keys" } else { "Object.values" };
                let recv =
                    crate::expr::lower_dart_node(crate::expr::unwrap_assert(map_target), file);
                return Some(format!("{obj_fn}({recv})"));
            }
        }
        return Some(crate::expr::lower_dart_node(recv_node, file));
    }

    if name == "firstWhere" && !args.is_empty() {
        let recv = crate::expr::lower_dart_node(recv_node, file);
        let pos = positional(args);
        if let (Some(pred_node), Some(or_else_node)) = (pos.first(), named(args, "orElse")) {
            let pred = crate::expr::lower_dart_node(pred_node, file);
            let fallback = match &or_else_node.kind {
                Kind::Closure { params, body }
                    if file.text(params).trim_matches(['(', ')', ' ', '\t']).is_empty()
                        && !matches!(body.kind, Kind::Block(_)) =>
                {
                    crate::expr::lower_dart_node(body, file)
                }
                _ => crate::expr::lower_dart_node(or_else_node, file),
            };
            return Some(format!("({recv}{dot}find({pred}) ?? {fallback})"));
        }
        let new_callee = format!("{recv}{dot}find");
        return Some(crate::expr::format_call_with_callee(&new_callee, callee, args, node, file));
    }

    let mapped = match name.as_str() {
        "where" => Some("filter"),
        "indexWhere" => Some("findIndex"),
        "any" => Some("some"),
        _ => None,
    }?;
    let recv = crate::expr::lower_dart_node(recv_node, file);
    let new_callee = format!("{recv}{dot}{mapped}");
    Some(crate::expr::format_call_with_callee(&new_callee, callee, args, node, file))
}

/// Translates Dart iterable comprehension methods into JS/TSX array methods
/// that `aether_compiler` lowers into `google.api.expr.v1alpha1.Expr.Comprehension`.
pub fn lower_dart_comprehensions(expr: &str) -> String {
    crate::expr::lower_dart_expr(expr)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_where_to_list_pipeline() {
        assert_eq!(
            lower_dart_comprehensions("todos.where((t) => !t.completed).toList()"),
            "todos.filter((t) => !t.completed)"
        );
    }
}
