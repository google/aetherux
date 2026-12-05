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

//! Lowers Flutter platform/host-backed views (`AndroidView`, `UiKitView`,
//! `PlatformViewLink`, `NativeView`, `CameraView`, and every native view
//! package's component) into canonical `<NativeView>` / `<Component>` TSX.

use crate::ast::WidgetNode;
use crate::lower::actions::lower_dart_callback_to_tsx;
use crate::lower::state_class::SetterContext;
use crate::lower::widgets::{format_element_attrs, is_callback_prop_name};
use crate::lower::wrapper_fold::FoldedWrapperProps;
use crate::workspace::DartWorkspace;

/// Lowers a Flutter platform/native view widget into canonical TSX.
pub fn lower_native_view_tsx(
    node: &WidgetNode,
    folded: &FoldedWrapperProps,
    ws: &DartWorkspace,
    setter_ctx: &SetterContext,
    indent: usize,
) -> String {
    let pad = "  ".repeat(indent);
    let attrs = format_element_attrs(folded, ws, setter_ctx);
    if matches!(
        node.widget_type.as_str(),
        "NativeView" | "AndroidView" | "UiKitView" | "PlatformViewLink"
    ) {
        let nv_type = node
            .named_args
            .get("viewType")
            .or_else(|| node.named_args.get("type"))
            .map(|s| s.as_str().trim().trim_matches('\'').trim_matches('"'))
            .unwrap_or("CustomView");
        let props = node
            .named_args
            .get("creationParams")
            .or_else(|| node.named_args.get("props"))
            .map(crate::expr::lower_dart_code)
            .unwrap_or_else(|| "{}".to_string());
        return format!("{pad}<NativeView type=\"{nv_type}\" props={{{props}}}{attrs} />");
    }
    let tag_name =
        if node.widget_type == "CameraPreview" { "CameraView" } else { node.widget_type.as_str() };
    let mut extra = String::new();
    for (k, v) in &node.named_args {
        if matches!(k.as_str(), "key" | "child" | "children" | "fallback") {
            continue;
        }
        let trimmed = v.as_str().trim();
        // A package's own handler names (`dialects.flutter.events`: `onMarkTap`)
        // map to the manifest's events (`onMarkClick`).
        let canonical = aether_native_view_registry::by_dialect_name("flutter", tag_name)
            .and_then(|p| p.dialect_event("flutter", k));
        if is_callback_prop_name(k) || canonical.is_some() {
            let cb_tsx = lower_dart_callback_to_tsx(trimmed, setter_ctx);
            let k = canonical.unwrap_or(k.as_str());
            extra.push_str(&format!(" {k}={{{cb_tsx}}}"));
            continue;
        }
        if (trimmed.starts_with('\'') && trimmed.ends_with('\''))
            || (trimmed.starts_with('"') && trimmed.ends_with('"'))
        {
            let inner = &trimmed[1..trimmed.len() - 1];
            if !inner.contains('"')
                && !inner.contains('$')
                && !inner.contains('\n')
                && !inner.contains('\\')
            {
                extra.push_str(&format!(" {k}=\"{inner}\""));
                continue;
            }
        }
        extra.push_str(&format!(" {k}={{{}}}", crate::expr::lower_dart_code(v)));
    }
    let has_child_content = node.child_ui.is_some() || !node.children_ui.is_empty();
    if let Some(fb_ui) = node.named_ui_args.get("fallback") {
        // A native view's fallback is its `fallback` prop (native views take
        // no children); only the built-in `CameraView` takes it as a child.
        if has_child_content || tag_name != "CameraView" {
            let fb_tsx = crate::lower::widgets::lower_ui_expr_to_tsx(
                fb_ui,
                ws,
                setter_ctx,
                indent + 1,
                false,
            );
            extra.push_str(&format!(" fallback={{\n{fb_tsx}\n{pad}}}"));
        } else {
            let fb_tsx = crate::lower::widgets::lower_ui_expr_to_tsx(
                fb_ui,
                ws,
                setter_ctx,
                indent + 1,
                false,
            );
            return format!("{pad}<{tag_name}{extra}{attrs}>\n{fb_tsx}\n{pad}</{tag_name}>");
        }
    }
    if let Some(child_ui) = &node.child_ui {
        let child_tsx = crate::lower::widgets::lower_ui_expr_to_tsx(
            child_ui,
            ws,
            setter_ctx,
            indent + 1,
            false,
        );
        return format!("{pad}<{tag_name}{extra}{attrs}>\n{child_tsx}\n{pad}</{tag_name}>");
    }
    if !node.children_ui.is_empty() {
        let children_tsx = node
            .children_ui
            .iter()
            .map(|c| {
                crate::lower::widgets::lower_ui_expr_to_tsx(c, ws, setter_ctx, indent + 1, true)
            })
            .collect::<Vec<_>>()
            .join("\n");
        return format!("{pad}<{tag_name}{extra}{attrs}>\n{children_tsx}\n{pad}</{tag_name}>");
    }
    format!("{pad}<{tag_name}{extra}{attrs} />")
}

#[cfg(test)]
mod tests {
    use crate::diag::DartDiagnosticSink;
    use crate::{compile_dart_str, DartCompileOptions};
    use layout_rust_proto::{NodeType, UIScreen};
    use protobuf::Parse;
    use std::path::Path;

    #[test]
    fn test_flutter_mermaid_live_tier1_and_tier3_lowering() {
        let dart = r#"
            import 'package:aether_flutter/mermaid_live.dart';
            import 'package:flutter/material.dart';

            class DiagramScreen extends StatefulWidget {
              const DiagramScreen({super.key});

              @override
              State<DiagramScreen> createState() => _DiagramScreenState();
            }

            class _DiagramScreenState extends State<DiagramScreen> {
              String picked = '';

              @override
              Widget build(BuildContext context) {
                return Column(
                  children: [
                    MermaidLive(
                      key: const ValueKey('tier1'),
                      code: 'flowchart LR\n  Client --> API',
                      onNodeTap: (e) => setState(() { picked = e.label; }),
                      onEdgeTap: (e) => setState(() { picked = e.from; }),
                    ),
                    const MermaidLive(
                      key: ValueKey('tier3'),
                      code: 'flowchart LR\n  Client --> API',
                      streaming: true,
                    ),
                  ],
                );
              }
            }
        "#;
        let mut sink = DartDiagnosticSink::new();
        let pb = compile_dart_str(
            dart,
            Path::new("diagram_screen.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("Flutter MermaidLive should compile");
        assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
        let screen = UIScreen::parse(&pb).unwrap();
        let tier1 = screen.root().children().get(0).unwrap();
        assert_eq!(tier1.r#type(), NodeType::Svg);
        let regions = tier1.svg_element().hit_regions();
        let edge = regions.iter().find(|r| r.kind() == "edge").expect("edge region");
        assert_eq!(edge.from_id(), "Client");
        assert_eq!(edge.to_id(), "API");
        assert!(regions.iter().any(|r| r.id() == "Client"));

        let tier3 = screen.root().children().get(1).unwrap();
        assert_eq!(tier3.r#type(), NodeType::NativeView);
        assert_eq!(tier3.custom_type(), "MermaidLive");
    }

    #[test]
    fn test_flutter_d3_live_tier1_and_tier3_lowering() {
        let dart = r##"
            import 'package:aether_flutter/d3_live.dart';
            import 'package:flutter/material.dart';

            class ChartScreen extends StatefulWidget {
              const ChartScreen({super.key});

              @override
              State<ChartScreen> createState() => _ChartScreenState();
            }

            class _ChartScreenState extends State<ChartScreen> {
              String picked = '';

              @override
              Widget build(BuildContext context) {
                return Column(
                  children: [
                    D3Live(
                      key: const ValueKey('tier1'),
                      code: 'svg.append("rect").attr("id", "bar-1").attr("x", 10).attr("y", 10).attr("width", 40).attr("height", 60).attr("fill", "#2563eb");',
                      onMarkTap: (e) => setState(() { picked = e.id; }),
                    ),
                    D3Live(
                      key: const ValueKey('tier3'),
                      code: 'svg.append("rect").attr("width", 30).attr("height", 30).on("click", () => emit("tap", "1"));',
                      onEmit: (e) => setState(() { picked = e.name; }),
                    ),
                  ],
                );
              }
            }
        "##;
        let mut sink = DartDiagnosticSink::new();
        let pb = compile_dart_str(
            dart,
            Path::new("chart_screen.dart"),
            &DartCompileOptions::default(),
            &mut sink,
        )
        .expect("Flutter D3Live should compile");
        assert!(sink.diagnostics().is_empty(), "{:?}", sink.diagnostics());
        let screen = UIScreen::parse(&pb).unwrap();
        let tier1 = screen.root().children().get(0).unwrap();
        assert_eq!(tier1.r#type(), NodeType::Svg);
        assert_eq!(tier1.svg_element().hit_regions().len(), 1);
        assert_eq!(tier1.svg_element().hit_regions().get(0).unwrap().id(), "bar-1");

        let tier3 = screen.root().children().get(1).unwrap();
        assert_eq!(tier3.r#type(), NodeType::NativeView);
        assert_eq!(tier3.custom_type(), "D3Live");
    }
}
