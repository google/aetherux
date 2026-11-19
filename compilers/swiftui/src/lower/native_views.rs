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

//! Lowers SwiftUI / Aether native viewport extensions (`ThreeLive`, `Lottie`,
//! `NativeMapView`, `Map`, `CameraView`, `NativeChart`, `NativeVideoPlayer`,
//! `NativeMarkdown`, `NativeWebView`, `NativeView`) into canonical TSX elements.

use crate::ast::{CallArg, ClosureExpr, Expr, Stmt};
use crate::expr::ExprLowerContext;
use crate::lower::actions::lower_action_handler;
use crate::lower::components::{format_opening_tag, lower_stmt_list_to_jsx};
use crate::lower::modifiers::{format_jsx_attr_val, wrap_with_outer_layers, LoweredViewModifiers};
use crate::lower::state_hooks::ExtractedHooks;

/// Returns `true` if `fn_name` is a native viewport extension view.
pub fn is_native_view_name(fn_name: &str) -> bool {
    matches!(
        fn_name,
        "ThreeLive"
            | "Lottie"
            | "MermaidLive"
            | "NativeMapView"
            | "Map"
            | "CameraView"
            | "NativeChart"
            | "NativeVideoPlayer"
            | "NativeMarkdown"
            | "NativeWebView"
            | "NativeView"
    )
}

pub fn lower_native_view_call(
    fn_name: &str,
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let tag_name = if fn_name == "Map" { "NativeMapView" } else { fn_name };

    for (idx, arg) in args.iter().enumerate() {
        let name = arg.label.as_deref().unwrap_or(if fn_name == "NativeView" && idx == 0 {
            "type"
        } else {
            ""
        });
        if name.is_empty() {
            continue;
        }
        if fn_name == "NativeView" && matches!(name, "viewType" | "type" | "component") {
            view_mods.inner.attrs.push(("type".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            continue;
        }
        if name.starts_with("on") && name.chars().nth(2).is_some_and(|c| c.is_ascii_uppercase()) {
            let handler = lower_action_handler(&arg.value, name, ctx, hooks);
            view_mods.inner.attrs.push((name.to_string(), format!("{{{handler}}}")));
            continue;
        }
        if name == "fallback" {
            if let Expr::Closure(fl) = &arg.value {
                view_mods
                    .inner
                    .attrs
                    .push(("fallback".to_string(), fallback_attr(&fl.body, ctx, hooks)));
                continue;
            }
        }
        view_mods.inner.attrs.push((name.to_string(), format_jsx_attr_val(&arg.value, ctx)));
    }

    if let Some(tc) = trailing_closure {
        let mut fallback_body: Option<&[Stmt]> = None;
        let mut other_stmts = Vec::new();
        for stmt in &tc.body {
            if let Stmt::Expr(Expr::Call { callee, trailing_closure: Some(fb_tc), .. }) = stmt {
                if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Fallback") {
                    fallback_body = Some(&fb_tc.body);
                    continue;
                }
            }
            other_stmts.push(stmt.clone());
        }

        // The trailing closure is the last parameter, `fallback`, except on the
        // built-in `CameraView` (its `content`): a native view takes no children.
        if fallback_body.is_none() && tag_name != "CameraView" && !other_stmts.is_empty() {
            let fb_stmts = std::mem::take(&mut other_stmts);
            view_mods
                .inner
                .attrs
                .push(("fallback".to_string(), fallback_attr(&fb_stmts, ctx, hooks)));
        } else if let Some(fb_stmts) = fallback_body {
            view_mods
                .inner
                .attrs
                .push(("fallback".to_string(), fallback_attr(fb_stmts, ctx, hooks)));
        }

        if !other_stmts.is_empty() {
            let mut out = Vec::new();
            let open = format_opening_tag(tag_name, &view_mods.inner, false);
            out.push(format!("{pad}{open}"));
            out.extend(lower_stmt_list_to_jsx(&other_stmts, ctx, hooks, indent + 2));
            out.push(format!("{pad}</{tag_name}>"));
            return wrap_with_outer_layers(out, &view_mods.outer_wrappers, ctx, hooks, indent);
        }
    }

    let open = format_opening_tag(tag_name, &view_mods.inner, true);
    wrap_with_outer_layers(
        vec![format!("{pad}{open}")],
        &view_mods.outer_wrappers,
        ctx,
        hooks,
        indent,
    )
}

/// The `fallback={…}` attribute value for a fallback body: one element as is,
/// several in a fragment (a JSX attribute takes one expression).
fn fallback_attr(stmts: &[Stmt], ctx: &ExprLowerContext, hooks: &ExtractedHooks) -> String {
    let lines = lower_stmt_list_to_jsx(stmts, ctx, hooks, 0);
    let joined = lines.iter().map(|s| s.trim()).collect::<Vec<_>>().join("\n");
    if stmts.len() > 1 {
        format!("{{<>\n{joined}\n</>}}")
    } else {
        format!("{{{joined}}}")
    }
}

#[cfg(test)]
mod tests {
    use crate::diag::SwiftDiagnosticSink;
    use crate::{compile_swift_str, SwiftCompileOptions};
    use layout_rust_proto::{NodeType, UIScreen};
    use protobuf::Parse;
    use std::path::Path;

    #[test]
    fn test_swiftui_mermaid_live_tier1_and_tier3_lowering() {
        let swift = r#"
            import SwiftUI

            struct DiagramScreen: View {
                @State private var picked: String = ""

                var body: some View {
                    VStack {
                        MermaidLive(
                            id: "tier1",
                            code: "pie\n  \"Cache\" : 70\n  \"DB\" : 30",
                            onNodeClick: { e in picked = e.label }
                        )
                        MermaidLive(
                            id: "tier3",
                            code: "flowchart LR\n  A --> B",
                            panZoom: true
                        )
                    }
                }
            }
        "#;
        let mut sink = SwiftDiagnosticSink::new();
        let pb = compile_swift_str(
            swift,
            Path::new("DiagramScreen.swift"),
            &SwiftCompileOptions::default(),
            &mut sink,
        )
        .expect("SwiftUI MermaidLive should compile");
        assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
        let screen = UIScreen::parse(&pb).unwrap();
        let tier1 = screen.root().children().get(0).unwrap();
        assert_eq!(tier1.r#type(), NodeType::Svg);
        assert!(tier1.svg_element().hit_regions().len() >= 2);

        let tier3 = screen.root().children().get(1).unwrap();
        assert_eq!(tier3.r#type(), NodeType::NativeView);
        assert_eq!(tier3.custom_type(), "MermaidLive");
    }
}
