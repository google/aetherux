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

//! Lowers SwiftUI native views (the built-in `CameraView`, `NativeChart`,
//! `NativeVideoPlayer`, `NativeMarkdown`, `NativeWebView` and `NativeView`, and
//! every native view package's component or alias) into canonical TSX elements.

use crate::ast::{CallArg, ClosureExpr, Expr, Stmt};
use crate::expr::ExprLowerContext;
use crate::lower::actions::lower_action_handler;
use crate::lower::components::{format_opening_tag, lower_stmt_list_to_jsx};
use crate::lower::modifiers::{format_jsx_attr_val, wrap_with_outer_layers, LoweredViewModifiers};
use crate::lower::state_hooks::ExtractedHooks;

/// The registry's name for this dialect (`dialects.swiftui`).
const DIALECT: &str = "swiftui";

/// Returns `true` if `fn_name` is a native viewport extension view.
pub fn is_native_view_name(fn_name: &str) -> bool {
    matches!(
        fn_name,
        "CameraView"
            | "NativeChart"
            | "NativeVideoPlayer"
            | "NativeMarkdown"
            | "NativeWebView"
            | "NativeView"
    ) || aether_native_view_registry::by_dialect_name(DIALECT, fn_name).is_some()
}

/// The canonical (TSX) event prop for a SwiftUI handler label: the package's
/// `dialects.swiftui.events` maps SwiftUI's word (`onMarkTap`) to the manifest
/// event (`onMarkClick`).
fn canonical_event_name<'a>(fn_name: &str, name: &'a str) -> &'a str {
    aether_native_view_registry::by_dialect_name(DIALECT, fn_name)
        .map_or(name, |p| p.canonical_event(DIALECT, name))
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
    // A package's SwiftUI alias (`dialects.swiftui.aliases`) lowers to its component.
    let tag_name = aether_native_view_registry::by_dialect_name(DIALECT, fn_name)
        .map_or(fn_name, |p| p.component());

    let mut has_explicit_fallback = false;
    let mut explicit_native_type: Option<&str> = None;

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
            if let Expr::StringLit(s, _) = &arg.value {
                explicit_native_type = Some(s.as_str());
            }
            view_mods.inner.attrs.push(("type".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            continue;
        }
        if name.starts_with("on") && name.chars().nth(2).is_some_and(|c| c.is_ascii_uppercase()) {
            let name = canonical_event_name(fn_name, name);
            let handler = lower_action_handler(&arg.value, name, ctx, hooks);
            view_mods.inner.attrs.push((name.to_string(), format!("{{{handler}}}")));
            continue;
        }
        if name == "fallback" {
            if let Expr::Closure(fl) = &arg.value {
                has_explicit_fallback = true;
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
        // built-in `CameraView` (its `content`), Contract 4 container native
        // views (`"children": true`), or when an explicit `fallback: { ... }`
        // parameter was already supplied.
        let target_component = explicit_native_type.unwrap_or(tag_name);
        let accepts_children = aether_native_view_registry::by_dialect_name(DIALECT, fn_name)
            .is_some_and(|p| p.accepts_children())
            || aether_compiler::aether_web_ssr::native_views::native_view_schema(target_component)
                .is_some_and(|s| s.children);
        if fallback_body.is_none()
            && !has_explicit_fallback
            && tag_name != "CameraView"
            && !accepts_children
            && !other_stmts.is_empty()
        {
            let fb_stmts = std::mem::take(&mut other_stmts);
            view_mods
                .inner
                .attrs
                .push(("fallback".to_string(), fallback_attr(&fb_stmts, ctx, hooks)));
        } else if let Some(fb_stmts) = fallback_body {
            if !has_explicit_fallback {
                view_mods
                    .inner
                    .attrs
                    .push(("fallback".to_string(), fallback_attr(fb_stmts, ctx, hooks)));
            }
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
                            code: "flowchart LR\n  A --> B",
                            onNodeTap: { e in picked = e.label },
                            onEdgeTap: { e in picked = e.from }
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
        // `onEdgeTap` adds the edge; both handlers share one `onTap` branching on the kind.
        let regions = tier1.svg_element().hit_regions();
        let edge = regions.iter().find(|r| r.kind() == "edge").expect("edge region");
        assert_eq!(edge.from_id(), "A");
        assert_eq!(edge.to_id(), "B");
        assert_eq!(tier1.actions().len(), 1);
        let tap = tier1.actions().get(0).unwrap();
        assert_eq!(tap.trigger(), "onTap");
        assert_eq!(
            tap.commands().get(0).unwrap().r#type(),
            layout_rust_proto::CommandType::Conditional
        );

        let tier3 = screen.root().children().get(1).unwrap();
        assert_eq!(tier3.r#type(), NodeType::NativeView);
        assert_eq!(tier3.custom_type(), "MermaidLive");
    }

    #[test]
    fn test_swiftui_d3_live_tier1_and_tier3_lowering() {
        let swift = r#"
            import SwiftUI

            struct ChartScreen: View {
                @State private var picked: String = ""

                var body: some View {
                    VStack {
                        D3Live(
                            id: "tier1",
                            code: "svg.append('circle').attr('id', 'pt-1').attr('cx', 40).attr('cy', 40).attr('r', 12).attr('fill', '#16a34a');",
                            width: 240,
                            height: 160,
                            onMarkTap: { e in picked = e.id }
                        )
                        D3Live(
                            id: "tier3",
                            code: "svg.append('circle').attr('r', 10).on('click', () => emit('tap', '1'));",
                            onEmit: { e in picked = e.name }
                        )
                    }
                }
            }
        "#;
        let mut sink = SwiftDiagnosticSink::new();
        let pb = compile_swift_str(
            swift,
            Path::new("ChartScreen.swift"),
            &SwiftCompileOptions::default(),
            &mut sink,
        )
        .expect("SwiftUI D3Live should compile");
        assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
        let screen = UIScreen::parse(&pb).unwrap();
        let tier1 = screen.root().children().get(0).unwrap();
        assert_eq!(tier1.r#type(), NodeType::Svg);
        assert_eq!(tier1.svg_element().hit_regions().len(), 1);
        assert_eq!(tier1.svg_element().hit_regions().get(0).unwrap().id(), "pt-1");
        assert_eq!(tier1.actions().get(0).unwrap().trigger(), "onTap");

        let tier3 = screen.root().children().get(1).unwrap();
        assert_eq!(tier3.r#type(), NodeType::NativeView);
        assert_eq!(tier3.custom_type(), "D3Live");
    }

    #[test]
    fn test_swiftui_contract_4_native_view_preserves_children_and_explicit_fallback() {
        aether_compiler::aether_web_ssr::native_views::register_native_view_schema(
            "SwiftC4PanelTest",
            &serde_json::json!({
                "name": "@test/swift-c4-panel",
                "version": "1.0.0",
                "contract": "^4",
                "component": "SwiftC4PanelTest",
                "children": true
            }),
        );
        let swift = r#"
            import SwiftUI

            struct SpatialScreen: View {
                var body: some View {
                    VStack {
                        NativeView(
                            type: "SwiftC4PanelTest",
                            fallback: { Text("FallbackText") }
                        ) {
                            Text("ChildBody")
                        }
                    }
                }
            }
        "#;
        let mut sink = SwiftDiagnosticSink::new();
        let pb = compile_swift_str(
            swift,
            Path::new("SpatialScreen.swift"),
            &SwiftCompileOptions::default(),
            &mut sink,
        )
        .expect("SwiftUI Contract 4 NativeView should compile");
        assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
        let screen = UIScreen::parse(&pb).unwrap();
        let panel = screen.root().children().get(0).unwrap();
        assert_eq!(panel.r#type(), NodeType::NativeView);
        assert_eq!(panel.custom_type(), "SwiftC4PanelTest");
        assert_eq!(panel.children().len(), 2, "one content child + one FALLBACK child");
        assert_eq!(panel.children().get(0).unwrap().r#type(), NodeType::Text);
        assert_eq!(panel.children().get(1).unwrap().r#type(), NodeType::Fallback);
    }
}
