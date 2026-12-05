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

//! Fenced code blocks a native view package draws (manifest `aot.markdown_fences`,
//! native_views/README.md §8.3): the package's ahead-of-time compiler lowers the block to a
//! cross-platform `NodeType::Svg` (`SvgElement` tree, zero `html_source`), or the block's
//! source is listed when it cannot. Nothing here names a package.

use aether_native_view_aot_registry::{AotRequest, AotSeverity, NativeViewAot};
use aether_native_view_registry::BuiltinPackage;
use layout_rust_proto::{NodeType, SemanticTag, UINodeMut};

use crate::doc_shell::{dp, init_node, pct};

/// Classes the fence's drawing and its source fallback carry.
const CLASS_SVG: &str = "ae-nv-svg";
const CLASS_SOURCE: &str = "ae-nv-source";

/// The package drawing fences of language `lang`, and its linked compiler. A package whose
/// compiler is not linked leaves its fences as ordinary code blocks.
pub(crate) fn fence_compiler(
    lang: &str,
) -> Option<(&'static BuiltinPackage, &'static dyn NativeViewAot)> {
    let package = aether_native_view_registry::by_markdown_fence(lang)?;
    let compiler = aether_native_view_aot_registry::lookup(package.name())?;
    Some((package, compiler))
}

/// True when a block opts into right-to-left mirroring with an
/// `aether: {mirrorInRtl: true}` directive (whitespace-insensitive), in whatever comment
/// syntax the block's language has.
pub(crate) fn wants_rtl_mirror(code: &str) -> bool {
    code.lines().any(|line| {
        let compact: String = line.chars().filter(|c| !c.is_whitespace()).collect();
        compact.contains("aether:{") && compact.contains("mirrorInRtl:true")
    })
}

fn init_source_fallback(node: &mut UINodeMut<'_>, node_id: &str, component: &str, code: &str) {
    init_node(node, node_id, NodeType::Text, &[CLASS_SOURCE]);
    node.set_semantic_tag(SemanticTag::Pre);
    node.set_text_value(code.trim());
    node.layout_style_mut().set_layout_direction(layout_rust_proto::LayoutDirection::Ltr);
    node.layout_style_mut().text_style_mut().set_font_family("monospace");
    node.layout_style_mut().set_max_width(pct(100.0));
    node.set_a11y_label(&format!("{component} source"));
}

/// Lowers fence `code` (language `lang`) in place into `node`: the drawing `compiler` makes
/// of it, or a listing of its source. `rtl` mirrors the drawing for a right-to-left document.
#[allow(clippy::too_many_arguments)]
pub(crate) fn compile_fence_into_node(
    node: &mut UINodeMut<'_>,
    node_id: &str,
    package: &BuiltinPackage,
    compiler: &dyn NativeViewAot,
    lang: &str,
    code: &str,
    rtl: bool,
    file_path: &str,
    sink: &mut aether_common::DiagnosticSink,
) {
    let component = package.component();
    let trimmed = code.trim();
    if trimmed.is_empty() {
        sink.push(
            aether_common::AetherDiagnostic::error(
                "AE3002",
                "Native View Source Error",
                &format!("The `{lang}` code block is empty."),
                file_path,
            )
            .with_explanation(&format!(
                "`{lang}` blocks are drawn by `{}` and must contain its source.",
                package.name()
            ))
            .with_suggested_fix(&format!("Add the source inside the ```{lang} block.")),
        );
        init_source_fallback(node, node_id, component, trimmed);
        return;
    }

    let mut props = serde_json::Map::new();
    props.insert("theme".into(), serde_json::Value::String("default".into()));
    if rtl {
        props.insert("rtl".into(), serde_json::Value::Bool(true));
    }
    let out = compiler.compile(&AotRequest { source: trimmed, props: &props, handlers: &[] });

    for d in out.diagnostics.iter().filter(|d| d.severity != AotSeverity::Info) {
        let explanation = format!(
            "`{}`'s ahead-of-time compiler reported `{}` while drawing a ```{lang} block; \
             the source is shown where it cannot be drawn.",
            package.name(),
            d.code
        );
        let mut diag = if d.unsupported {
            aether_common::AetherDiagnostic::warning(
                "AE3003",
                "Unsupported Native View Feature",
                &d.message,
                file_path,
            )
        } else if d.severity == AotSeverity::Error {
            aether_common::AetherDiagnostic::error(
                "AE3002",
                "Native View Source Error",
                &d.message,
                file_path,
            )
        } else {
            aether_common::AetherDiagnostic::warning(
                "AE3002",
                "Native View Source Error",
                &d.message,
                file_path,
            )
        }
        .with_explanation(&explanation);
        if let Some(fix) = d.suggested_fix.as_deref() {
            diag = diag.with_suggested_fix(fix);
        }
        sink.push(diag);
    }

    if out.failed || !out.drawn {
        init_source_fallback(node, node_id, component, trimmed);
        return;
    }
    init_node(node, node_id, NodeType::Svg, &[CLASS_SVG]);
    node.set_svg_element(out.svg);
    node.layout_style_mut().set_width(dp(out.width));
    if out.width > 0.0 && out.height > 0.0 {
        node.layout_style_mut().set_aspect_ratio(out.width / out.height);
    }
    node.layout_style_mut().set_max_width(pct(100.0));
    node.set_a11y_role("img");
    node.set_a11y_label(&out.label);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rtl_mirroring_is_an_opt_in_directive() {
        assert!(wants_rtl_mirror("%%{aether: {mirrorInRtl: true}}%%\nflowchart LR"));
        assert!(wants_rtl_mirror("// aether: { mirrorInRtl : true }"));
        assert!(wants_rtl_mirror("%%{aether: {theme: dark, mirrorInRtl: true}}%%"));
        assert!(!wants_rtl_mirror("flowchart LR\n  A --> B"));
        assert!(!wants_rtl_mirror("%%{aether: {mirrorInRtl: false}}%%"));
    }

    #[test]
    fn fences_resolve_through_the_registry() {
        assert!(fence_compiler("").is_none());
        assert!(fence_compiler("rust").is_none());
        for p in aether_native_view_registry::builtin_packages() {
            let fences = p
                .aot()
                .and_then(|a| a.get("markdown_fences"))
                .and_then(|f| f.as_array())
                .cloned()
                .unwrap_or_default();
            for fence in fences.iter().filter_map(|f| f.as_str()) {
                let (found, _) = fence_compiler(fence).expect("linked fence compiler");
                assert_eq!(found.name(), p.name());
            }
        }
    }
}
