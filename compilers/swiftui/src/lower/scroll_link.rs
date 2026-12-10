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

//! Scroll-linked state (STATE_SEMANTICS.md §13) authored in SwiftUI:
//! `.onScrollGeometryChange(for: CGFloat.self, of: { $0.contentOffset.y }) { _, y in offset = y }`
//! on a `ScrollView` names the state the scroll view writes once per frame: the offset key when
//! the transform reads `contentOffset`, the progress key when it divides it by the scrollable
//! extent. Bindings reading it must be paint-only (`AE1106`).

use crate::ast::{AssignOp, ClosureExpr, ClosureParam, Expr, Stmt};
use crate::lower::modifiers::{LoweredModifier, ModifierStep};
use crate::lower::styles::find_arg;

fn reads_member(e: &Expr, member: &str) -> bool {
    match e {
        Expr::Member { target, name, .. } => name == member || reads_member(target, member),
        Expr::Binary { left, right, .. } => {
            reads_member(left, member) || reads_member(right, member)
        }
        Expr::Unary { expr, .. } => reads_member(expr, member),
        Expr::Call { callee, args, .. } => {
            reads_member(callee, member) || args.iter().any(|a| reads_member(&a.value, member))
        }
        _ => false,
    }
}

fn is_division(e: &Expr) -> bool {
    match e {
        Expr::Binary { op, left, right, .. } => {
            matches!(op, crate::ast::BinOp::Div) || is_division(left) || is_division(right)
        }
        Expr::Call { args, .. } => args.iter().any(|a| is_division(&a.value)),
        _ => false,
    }
}

/// The expression a single-expression closure returns.
fn returned(c: &ClosureExpr) -> Option<&Expr> {
    match c.body.as_slice() {
        [Stmt::Expr(e)] => Some(e),
        [Stmt::Return { value: Some(e), .. }] => Some(e),
        _ => None,
    }
}

/// `.onScrollGeometryChange(...)` as `scrollOffsetKey` / `scrollProgressKey`. Returns whether the
/// step was one.
pub fn lower_scroll_geometry_change(step: &ModifierStep<'_>, out: &mut LoweredModifier) -> bool {
    if step.name != "onScrollGeometryChange" {
        return false;
    }
    let action = step
        .additional_trailing_closures
        .iter()
        .find(|(label, _)| label == "action")
        .map(|(_, c)| c)
        .or(step.trailing_closure)
        .or_else(|| match find_arg(step.args, "action", None) {
            Some(Expr::Closure(c)) => Some(c),
            _ => None,
        });
    let transform = match find_arg(step.args, "of", None) {
        Some(Expr::Closure(c)) => Some(c),
        _ if step.additional_trailing_closures.iter().any(|(l, _)| l == "action") => {
            step.trailing_closure
        }
        _ => None,
    };
    let (Some(action), Some(transform)) = (action, transform) else { return true };
    let Some(value) = returned(transform) else { return true };
    if !reads_member(value, "contentOffset") {
        return true;
    }
    let new_name = match action.params.get(1).or(action.params.first()) {
        Some(ClosureParam::Single { name, .. }) => name.clone(),
        _ => "$1".to_string(),
    };
    let target = action.body.iter().find_map(|s| match s {
        Stmt::Assign { target: Expr::Ident(state, _), op: AssignOp::Assign, value, .. }
            if matches!(value, Expr::Ident(n, _) if *n == new_name)
                || matches!(value, Expr::ClosureShorthand(1, _)) =>
        {
            Some(state.clone())
        }
        _ => None,
    });
    if let Some(state) = target {
        let attr = if is_division(value) { "scrollProgressKey" } else { "scrollOffsetKey" };
        out.attrs.push((attr.to_string(), format!("\"{state}\"")));
    }
    true
}

/// The `AE2002` warning for a scroll API with no declarative equivalent, else `None`.
pub fn unsupported_scroll_api(name: &str) -> Option<String> {
    (name == "scrollTransition").then(|| {
        "`.scrollTransition` is not lowered: it animates each item by its own visibility phase. \
         Read the scroll view's offset with `.onScrollGeometryChange(for:of:action:)` and drive \
         `.opacity` / `.scaleEffect` / `.offset` from it instead."
            .to_string()
    })
}

#[cfg(test)]
mod tests {
    use crate::{compile_swift_str, transpile_swift_str_to_tsx};
    use layout_rust_proto::{UINodeView, UIScreen};
    use protobuf::Parse;
    use std::path::Path;

    const SRC: &str = r#"
import SwiftUI

struct Feed: View {
    @State private var offset: Double = 0

    var body: some View {
        VStack {
            Text("Header")
                .opacity(1 - min(offset / 200, 1))
            ScrollView {
                VStack {
                    Text("Row")
                }
            }
            .onScrollGeometryChange(for: Double.self) { geo in
                geo.contentOffset.y
            } action: { _, newValue in
                offset = newValue
            }
        }
    }
}
"#;

    fn find(n: UINodeView<'_>) -> Option<UINodeView<'_>> {
        if !n.scroll_offset_key().is_empty() {
            return Some(n);
        }
        n.children().iter().find_map(find)
    }

    #[test]
    fn on_scroll_geometry_change_names_the_offset_key() {
        let opts = crate::SwiftCompileOptions::default();
        let mut sink = crate::SwiftDiagnosticSink::new();
        let tsx = transpile_swift_str_to_tsx(SRC, Path::new("Feed.swift"), &opts, &mut sink)
            .expect("transpiles")
            .tsx_source;
        assert!(tsx.contains("scrollOffsetKey=\"offset\""), "{tsx}");
        let pb =
            compile_swift_str(SRC, Path::new("Feed.swift"), &opts, &mut sink).expect("compiles");
        let screen = UIScreen::parse(&pb).expect("parses");
        assert_eq!(find(screen.root()).expect("scroll view").scroll_offset_key(), "offset");
        assert!(super::unsupported_scroll_api("scrollTransition").is_some());
    }

    /// Whether compiling `header` above a scroll view linked to `offset` reports AE1106.
    fn header_is_ae1106(header: &str) -> bool {
        let src = format!(
            r#"
import SwiftUI

struct Feed: View {{
    @State private var offset: Double = 0
    @State private var n: Int = 0

    var body: some View {{
        VStack {{
            {header}
            ScrollView {{
                VStack {{
                    Text("Row")
                }}
            }}
            .onScrollGeometryChange(for: Double.self) {{ geo in
                geo.contentOffset.y
            }} action: {{ _, newValue in
                offset = newValue
            }}
        }}
    }}
}}
"#
        );
        let mut sink = crate::SwiftDiagnosticSink::new();
        let _ = compile_swift_str(
            &src,
            Path::new("Feed.swift"),
            &crate::SwiftCompileOptions::default(),
            &mut sink,
        );
        sink.diagnostics().iter().any(|d| d.code == "AE1106")
    }

    #[test]
    fn layout_text_and_flags_that_read_scroll_state_are_ae1106() {
        for header in [
            r#"Text("Header").padding(offset > 100 ? 8 : 16)"#,
            r#"Text("Scrolled \(offset)")"#,
            r#"Button("Top") { n += 1 }.disabled(offset > 100)"#,
        ] {
            assert!(header_is_ae1106(header), "{header}");
        }
        for header in [
            r#"Text("Header").opacity(1 - offset / 200)"#,
            r#"Button("Top") { n += 1 }.disabled(n > 3)"#,
        ] {
            assert!(!header_is_ae1106(header), "{header}");
        }
    }
}
