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

//! Large-title navigation as a collapsing header (STATE_SEMANTICS.md §13). In a
//! `NavigationStack { ScrollView { ... }.navigationTitle("Inbox") }` the title is the header
//! UIKit collapses as the scroll view scrolls: it lowers to
//! `<CollapsingHeader variant="large" behavior="exitUntilCollapsed">` with the title and the
//! `.toolbar` items as the header and the scroll view (without those modifiers) as its content.
//! `.navigationBarTitleDisplayMode(.inline)` is a single toolbar row that never collapses
//! (`variant="small" behavior="pinned"`).

use crate::ast::{Expr, Stmt};
use crate::expr::ExprLowerContext;
use crate::lower::components::{format_inline_text_expr, lower_stmt_list_to_jsx_with_parent};
use crate::lower::modifiers::{split_toolbar_items, split_view_and_modifiers};
use crate::lower::state_hooks::ExtractedHooks;
use crate::lower::styles::find_arg;

/// The modifiers the header consumes.
const HEADER_MODIFIERS: &[&str] = &["navigationTitle", "navigationBarTitleDisplayMode", "toolbar"];

/// `expr` without the `names` modifiers anywhere in its chain.
fn strip_modifiers(expr: &Expr, names: &[&str]) -> Expr {
    if let Expr::Call { callee, .. } = expr {
        if let Expr::Member { target, name, .. } = callee.as_ref() {
            if names.contains(&name.as_str()) {
                return strip_modifiers(target, names);
            }
            let mut out = expr.clone();
            if let Expr::Call { callee: c, .. } = &mut out {
                if let Expr::Member { target: t, .. } = c.as_mut() {
                    **t = strip_modifiers(target, names);
                }
            }
            return out;
        }
    }
    expr.clone()
}

/// A `NavigationStack` body that is one vertical `ScrollView` with a `.navigationTitle`, as a
/// collapsing header; `None` for anything else (it lowers as before).
pub fn lower_large_title(
    body: &[Stmt],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Option<Vec<String>> {
    let views: Vec<&Stmt> =
        body.iter().filter(|s| !matches!(s, Stmt::Prop(_) | Stmt::LocalFunc(_))).collect();
    let [Stmt::Expr(expr)] = views.as_slice() else { return None };
    let (base, steps) = split_view_and_modifiers(expr);
    let Expr::Call { callee, args, .. } = base else { return None };
    if !matches!(callee.as_ref(), Expr::Ident(n, _) if n == "ScrollView") {
        return None;
    }
    // `ScrollView(.horizontal)` has no title to collapse with it.
    let horizontal = find_arg(args, "axes", Some(0)).is_some_and(|a| {
        matches!(a, Expr::LeadingDot { name, .. } | Expr::Member { name, .. } if name == "horizontal")
    });
    if horizontal {
        return None;
    }
    let title = steps.iter().find(|s| s.name == "navigationTitle")?.args.first()?.value.clone();
    let inline = steps.iter().any(|s| {
        s.name == "navigationBarTitleDisplayMode"
            && s.args.first().is_some_and(|a| {
                matches!(&a.value, Expr::LeadingDot { name, .. } | Expr::Member { name, .. } if name == "inline")
            })
    });
    let (variant, behavior) =
        if inline { ("small", "pinned") } else { ("large", "exitUntilCollapsed") };
    let mut leading_items = Vec::new();
    let mut trailing_items = Vec::new();
    for step in steps.iter().filter(|s| s.name == "toolbar") {
        let content = step.trailing_closure.or_else(|| {
            find_arg(step.args, "content", Some(0)).and_then(|e| match e {
                Expr::Closure(c) => Some(c),
                _ => None,
            })
        });
        if let Some(c) = content {
            let (leading, trailing) = split_toolbar_items(&c.body);
            leading_items.extend(leading);
            trailing_items.extend(trailing);
        }
    }
    let has_leading = !leading_items.is_empty();
    let leading_attr = if has_leading { " leading" } else { "" };
    let pad = " ".repeat(indent);
    let title_txt = format_inline_text_expr(&title, ctx);
    let mut out = vec![
        format!("{pad}<CollapsingHeader variant=\"{variant}\" behavior=\"{behavior}\"{leading_attr} style={{{{ flexGrow: 1 }}}}>"),
        format!("{pad}  <AppBar>"),
    ];
    if has_leading {
        if leading_items.len() == 1 {
            out.extend(lower_stmt_list_to_jsx_with_parent(
                &leading_items,
                true,
                ctx,
                hooks,
                indent + 4,
            ));
        } else {
            out.push(format!("{pad}    <Row>"));
            out.extend(lower_stmt_list_to_jsx_with_parent(
                &leading_items,
                true,
                ctx,
                hooks,
                indent + 6,
            ));
            out.push(format!("{pad}    </Row>"));
        }
    }
    out.push(format!("{pad}    <Text>{title_txt}</Text>"));
    out.extend(lower_stmt_list_to_jsx_with_parent(&trailing_items, true, ctx, hooks, indent + 4));
    out.push(format!("{pad}  </AppBar>"));
    let scroll = Stmt::Expr(strip_modifiers(expr, HEADER_MODIFIERS));
    out.extend(lower_stmt_list_to_jsx_with_parent(
        std::slice::from_ref(&scroll),
        false,
        ctx,
        hooks,
        indent + 2,
    ));
    out.push(format!("{pad}</CollapsingHeader>"));
    Some(out)
}

#[cfg(test)]
mod tests {
    use crate::{compile_swift_str, SwiftCompileOptions, SwiftDiagnosticSink};
    use layout_rust_proto::{CollapseBehavior, CollapsingHeaderVariant, NodeType, UIScreen};
    use protobuf::Parse;
    use std::path::Path;

    fn compile(mode: &str) -> (UIScreen, Vec<String>) {
        let src = format!(
            r#"
import SwiftUI

struct Inbox: View {{
    let messages = ["a", "b", "c"]
    var body: some View {{
        NavigationStack {{
            ScrollView {{
                VStack {{
                    ForEach(messages, id: \.self) {{ m in Text(m) }}
                }}
            }}
            .navigationTitle("Inbox")
            {mode}
            .toolbar {{
                ToolbarItem(placement: .topBarTrailing) {{
                    Button("Search") {{ }}
                }}
            }}
        }}
    }}
}}
"#
        );
        let mut sink = SwiftDiagnosticSink::new();
        let pb = compile_swift_str(
            &src,
            Path::new("Inbox.swift"),
            &SwiftCompileOptions::default(),
            &mut sink,
        )
        .expect("compiles");
        let codes = sink.diagnostics().iter().map(|d| d.code.to_string()).collect();
        (UIScreen::parse(&pb).expect("parses"), codes)
    }

    fn find(n: layout_rust_proto::UINodeView<'_>) -> Option<layout_rust_proto::UINodeView<'_>> {
        if n.has_collapsing_header() {
            return Some(n);
        }
        n.children().iter().find_map(find)
    }

    #[test]
    fn a_large_title_over_a_scroll_view_is_a_collapsing_header() {
        let (screen, codes) = compile("");
        assert!(!codes.iter().any(|c| c == "AE1108"), "{codes:?}");
        let header = find(screen.root()).expect("a collapsing header");
        let cfg = header.collapsing_header();
        assert_eq!(cfg.variant(), CollapsingHeaderVariant::Large);
        assert_eq!(cfg.behavior(), CollapseBehavior::ExitUntilCollapsed);
        let kids: Vec<_> = header.children().iter().collect();
        assert_eq!(kids.len(), 2);
        assert_eq!(kids[1].r#type(), NodeType::ScrollView);
        let bar: Vec<_> = kids[0].children().iter().collect();
        assert_eq!(bar.len(), 2, "the title, then the toolbar button");
    }

    #[test]
    fn an_inline_title_is_a_small_pinned_header() {
        let (screen, _) = compile(".navigationBarTitleDisplayMode(.inline)");
        let cfg = find(screen.root()).expect("a collapsing header").collapsing_header();
        assert_eq!(cfg.variant(), CollapsingHeaderVariant::Small);
        assert_eq!(cfg.behavior(), CollapseBehavior::Pinned);
    }
}
