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

//! Lowers Compose native view composables (the built-in `NativeChart`,
//! `NativeVideoPlayer`, `NativeMarkdown`, `NativeWebView`, `CameraView` and
//! `NativeView`, and every native view package's component) into canonical TSX
//! elements.

use crate::ast::{CallArg, Expr, LambdaExpr, Stmt};
use crate::expr::ExprLowerContext;
use crate::lower::actions::lower_action_handler;
use crate::lower::components::{format_opening_tag, lower_stmt_list_to_jsx};
use crate::lower::modifiers::{format_jsx_attr_val, lower_modifier_chain};
use crate::lower::state_hooks::ExtractedHooks;
use crate::lower::styles::find_arg;

/// Returns `true` if `fn_name` is a native viewport extension composable.
pub fn is_native_view_composable(fn_name: &str) -> bool {
    matches!(
        fn_name,
        "NativeChart"
            | "NativeVideoPlayer"
            | "NativeMarkdown"
            | "NativeWebView"
            | "CameraView"
            | "NativeView"
    ) || aether_native_view_registry::by_dialect_name("compose", fn_name).is_some()
}

/// Lowers a native view composable call into JSX lines.
pub fn lower_native_view_call(
    fn_name: &str,
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

    let mut has_explicit_fallback = false;
    let mut explicit_native_type: Option<&str> = None;

    for (idx, arg) in args.iter().enumerate() {
        let name = arg.name.as_deref().unwrap_or(if fn_name == "NativeView" && idx == 0 {
            "type"
        } else {
            ""
        });
        if name.is_empty() || name == "modifier" {
            continue;
        }
        if fn_name == "NativeView" && matches!(name, "viewType" | "type" | "component") {
            if let Expr::StringLit(s, _) = &arg.value {
                explicit_native_type = Some(s.as_str());
            }
            modi.attrs.push(("type".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            continue;
        }
        if name.starts_with("on") && name.chars().nth(2).is_some_and(|c| c.is_ascii_uppercase()) {
            let handler = lower_action_handler(&arg.value, name, ctx, hooks);
            modi.attrs.push((name.to_string(), format!("{{{handler}}}")));
            continue;
        }
        if name == "fallback" {
            if let Expr::Lambda(fl) = &arg.value {
                has_explicit_fallback = true;
                modi.attrs.push(("fallback".to_string(), fallback_attr(&fl.body, ctx, hooks)));
                continue;
            }
        }
        if let Expr::StringLit(s, _) = &arg.value {
            if s.contains(['\n', '\r', '"', '\\']) {
                if let Ok(js_lit) = serde_json::to_string(s) {
                    modi.attrs.push((name.to_string(), format!("{{{js_lit}}}")));
                    continue;
                }
            }
        }
        modi.attrs.push((name.to_string(), format_jsx_attr_val(&arg.value, ctx)));
    }

    // Check if trailing lambda contains `Fallback { ... }` vs normal children
    if let Some(tl) = trailing_lambda {
        let mut fallback_body: Option<&[Stmt]> = None;
        let mut other_stmts = Vec::new();
        for stmt in &tl.body {
            if let Stmt::Expr(Expr::Call { callee, trailing_lambda: Some(fb_tl), .. }) = stmt {
                if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Fallback") {
                    fallback_body = Some(&fb_tl.body);
                    continue;
                }
            }
            other_stmts.push(stmt.clone());
        }

        // The trailing lambda is the last parameter, `fallback`, except on the
        // built-in `CameraView` (its `content`), Contract 4 container native
        // views (`"children": true`), or when an explicit `fallback = { ... }`
        // parameter was already supplied.
        let target_component = explicit_native_type.unwrap_or_else(|| {
            aether_native_view_registry::by_dialect_name("compose", fn_name)
                .map_or(fn_name, |p| p.component())
        });
        let accepts_children = aether_native_view_registry::by_dialect_name("compose", fn_name)
            .is_some_and(|p| p.accepts_children())
            || aether_compiler::aether_web_ssr::native_views::native_view_schema(target_component)
                .is_some_and(|s| s.children);
        if fallback_body.is_none()
            && !has_explicit_fallback
            && fn_name != "CameraView"
            && !accepts_children
            && !other_stmts.is_empty()
        {
            let fb_stmts = std::mem::take(&mut other_stmts);
            modi.attrs.push(("fallback".to_string(), fallback_attr(&fb_stmts, ctx, hooks)));
        } else if let Some(fb_stmts) = fallback_body {
            if !has_explicit_fallback {
                modi.attrs.push(("fallback".to_string(), fallback_attr(fb_stmts, ctx, hooks)));
            }
        }

        if !other_stmts.is_empty() {
            let mut out = Vec::new();
            let open = format_opening_tag(fn_name, &modi, false);
            out.push(format!("{pad}{open}"));
            out.extend(lower_stmt_list_to_jsx(&other_stmts, ctx, hooks, indent + 2));
            out.push(format!("{pad}</{fn_name}>"));
            return out;
        }
    }

    let open = format_opening_tag(fn_name, &modi, true);
    vec![format!("{pad}{open}")]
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
    use crate::diag::ComposeDiagnosticSink;
    use crate::{compile_compose_str, ComposeCompileOptions};
    use layout_rust_proto::{NodeType, UIScreen};
    use protobuf::Parse;
    use std::path::Path;

    #[test]
    fn test_compose_mermaid_live_tier1_and_tier3_lowering() {
        let kt = r#"
            import androidx.compose.runtime.*
            import com.google.aetherux.*

            @Composable
            fun DiagramScreen() {
                var selected by remember { mutableStateOf("") }
                Column {
                    MermaidLive(
                        id = "tier1",
                        code = "flowchart LR\n  A[Client] --> B[Server]",
                        onNodeClick = { e -> selected = e.label },
                        onEdgeClick = { e -> selected = e.to }
                    )
                    MermaidLive(
                        id = "tier3",
                        code = "flowchart TD\n  X --> Y",
                        editable = true
                    )
                }
            }
        "#;
        let mut sink = ComposeDiagnosticSink::new();
        let pb = compile_compose_str(
            kt,
            Path::new("DiagramScreen.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        )
        .expect("Compose MermaidLive should compile");
        assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
        let screen = UIScreen::parse(&pb).unwrap();
        let tier1 = screen.root().children().get(0).unwrap();
        assert_eq!(tier1.r#type(), NodeType::Svg);
        assert!(tier1.svg_element().hit_regions().len() >= 3, "two nodes and the edge");
        assert!(tier1.svg_element().hit_regions().iter().any(|r| r.kind() == "edge"));
        assert_eq!(tier1.actions().len(), 1);
        assert_eq!(tier1.actions().get(0).unwrap().trigger(), "onTap");

        let tier3 = screen.root().children().get(1).unwrap();
        assert_eq!(tier3.r#type(), NodeType::NativeView);
        assert_eq!(tier3.custom_type(), "MermaidLive");
    }

    #[test]
    fn test_compose_d3_live_tier1_and_tier3_lowering() {
        let kt = r#"
            import androidx.compose.runtime.*
            import com.google.aetherux.*

            @Composable
            fun ChartScreen() {
                var picked by remember { mutableStateOf("") }
                Column {
                    D3Live(
                        id = "tier1_d3",
                        code = "svg.append('rect').attr('id', 'bar-A').attr('x', 10).attr('y', 10).attr('width', 50).attr('height', 80).attr('fill', '#2563eb');",
                        width = 320,
                        height = 180,
                        onMarkClick = { e -> picked = e.id }
                    )
                    D3Live(
                        id = "tier3_d3",
                        code = "svg.append('rect').attr('width', 40).attr('height', 40).on('click', () => emit('picked', 'ok'));",
                        onEmit = { e -> picked = e.name }
                    )
                }
            }
        "#;
        let mut sink = ComposeDiagnosticSink::new();
        let pb = compile_compose_str(
            kt,
            Path::new("ChartScreen.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        )
        .expect("Compose D3Live should compile");
        assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
        let screen = UIScreen::parse(&pb).unwrap();
        let tier1 = screen.root().children().get(0).unwrap();
        assert_eq!(tier1.r#type(), NodeType::Svg);
        assert_eq!(tier1.svg_element().hit_regions().len(), 1);
        assert_eq!(tier1.svg_element().hit_regions().get(0).unwrap().id(), "bar-A");
        assert_eq!(tier1.actions().get(0).unwrap().trigger(), "onTap");

        let tier3 = screen.root().children().get(1).unwrap();
        assert_eq!(tier3.r#type(), NodeType::NativeView);
        assert_eq!(tier3.custom_type(), "D3Live");
    }

    #[test]
    fn test_compose_contract_4_native_view_preserves_children_and_explicit_fallback() {
        aether_compiler::aether_web_ssr::native_views::register_native_view_schema(
            "ComposeC4PanelTest",
            &serde_json::json!({
                "name": "@test/compose-c4-panel",
                "version": "1.0.0",
                "contract": "^4",
                "component": "ComposeC4PanelTest",
                "children": true
            }),
        );
        let kt = r#"
            import androidx.compose.runtime.*
            import com.google.aetherux.*

            @Composable
            fun SpatialScreen() {
                Column {
                    NativeView(
                        type = "ComposeC4PanelTest",
                        fallback = { Text("FallbackText") }
                    ) {
                        Text("ChildBody")
                    }
                }
            }
        "#;
        let mut sink = ComposeDiagnosticSink::new();
        let pb = compile_compose_str(
            kt,
            Path::new("SpatialScreen.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        )
        .expect("Compose Contract 4 NativeView should compile");
        assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
        let screen = UIScreen::parse(&pb).unwrap();
        let panel = screen.root().children().get(0).unwrap();
        assert_eq!(panel.r#type(), NodeType::NativeView);
        assert_eq!(panel.custom_type(), "ComposeC4PanelTest");
        assert_eq!(panel.children().len(), 2, "one content child + one FALLBACK child");
        assert_eq!(panel.children().get(0).unwrap().r#type(), NodeType::Text);
        assert_eq!(panel.children().get(1).unwrap().r#type(), NodeType::Fallback);
    }
}
