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

//! Scroll-linked state (STATE_SEMANTICS.md §13): `useScrollOffset('id')` /
//! `useScrollProgress('id')` and the `scrollOffsetKey` / `scrollProgressKey` attributes name the
//! state a scroll view writes once per frame. A binding that reads it must be paint-only
//! (opacity, transform, colors): one that could change layout or text would relayout the screen
//! on every scrolled frame, and a layout that moves the scroll content can feed back into the
//! offset. `AE1106` reports both a hook without a scroll view and such a binding.

use std::collections::HashSet;

use super::*;

/// `STYLE_PHASE_PAINT`: the only phase a scroll-linked binding may invalidate.
const PAINT_ONLY: u8 = 4;

/// The style fields whose change repaints without relayout.
fn paint_only_style_field(field: layout_rust_proto::StyleField) -> bool {
    use layout_rust_proto::StyleField as F;
    matches!(
        field,
        F::Background
            | F::Color
            | F::Opacity
            | F::BorderColor
            | F::BorderRadius
            | F::BoxShadow
            | F::Transform
            | F::ImageTint
            | F::BackdropBlur
            | F::TextShadow
            | F::Outline
    )
}

impl<'a> Lowerer<'a> {
    /// Sets the scroll keys a `useScrollOffset` / `useScrollProgress` hook links to the scroll
    /// view whose `id` is `id`.
    pub(super) fn link_scroll_view_id(&mut self, node: &mut UINodeMut<'_>, id: &str) {
        for (target, progress, key) in &self.state.scroll_links {
            if target != id {
                continue;
            }
            if *progress {
                node.set_scroll_progress_key(key.as_str());
            } else {
                node.set_scroll_offset_key(key.as_str());
            }
        }
    }

    /// `AE1106` for a scroll-link hook whose argument is not a scroll view id literal.
    pub(super) fn report_scroll_link_target(&mut self, hook: &str, span: Span) {
        let source =
            self.resolve_source_span(span.start as usize, (span.end - span.start) as usize);
        let file = self.walk.file_path.display().to_string();
        self.sink.push(
            AetherDiagnostic::error_code(
                DiagnosticCode::ScrollLinkedStateMisused,
                &format!("`{hook}` needs the id of a scroll view as a string literal."),
                &*file,
            )
            .with_span(source)
            .with_explanation(
                "The scroll view with that id writes the value once per frame while it scrolls (STATE_SEMANTICS.md §13). Without one, nothing writes it.",
            )
            .with_suggested_fix(format!(
                "Write `const y = {hook}('feed')` and give the scroll view `id=\"feed\"`."
            )),
        );
    }

    /// `AE1106` for every binding that reads scroll-linked state (directly or through a derived
    /// value) and is not paint-only, and for every hook whose scroll view id matched no node.
    pub(super) fn check_scroll_linked_bindings(&mut self, root: UINodeView<'_>) {
        let mut keys: HashSet<String> = HashSet::new();
        let mut ids: HashSet<String> = HashSet::new();
        fn collect(n: UINodeView<'_>, keys: &mut HashSet<String>, ids: &mut HashSet<String>) {
            for k in [n.scroll_offset_key(), n.scroll_progress_key()] {
                if !k.is_empty() {
                    keys.insert(k.to_str().unwrap_or("").to_string());
                }
            }
            if !n.id().is_empty() {
                ids.insert(n.id().to_str().unwrap_or("").to_string());
            }
            for c in n.children() {
                collect(c, keys, ids);
            }
        }
        collect(root, &mut keys, &mut ids);
        let file = self.walk.file_path.display().to_string();
        let unmatched: Vec<(String, bool)> = self
            .state
            .scroll_links
            .iter()
            .filter(|(target, _, _)| !ids.contains(target))
            .map(|(target, progress, _)| (target.clone(), *progress))
            .collect();
        for (target, progress) in unmatched {
            let hook = if progress { "useScrollProgress" } else { "useScrollOffset" };
            self.sink.push(
                AetherDiagnostic::error_code(
                    DiagnosticCode::ScrollLinkedStateMisused,
                    &format!("`{hook}('{target}')` names no element: no scroll view has id `{target}`."),
                    &*file,
                )
                .with_explanation(
                    "Scroll-linked state is written by the scroll view with the hook's id (STATE_SEMANTICS.md §13).",
                )
                .with_suggested_fix(format!("Give the scroll view `id=\"{target}\"`.")),
            );
        }
        if keys.is_empty() {
            return;
        }
        // Derived values computed from scroll-linked state are scroll-linked too.
        let mut tainted = keys.clone();
        loop {
            let before = tainted.len();
            for d in &self.state.derived_bindings {
                if d.state_deps.iter().chain(d.cel_deps.iter()).any(|k| tainted.contains(k)) {
                    tainted.insert(d.key.clone());
                }
            }
            if tainted.len() == before {
                break;
            }
        }
        let mut findings: Vec<(String, String, String)> = Vec::new();
        fn walk(
            n: UINodeView<'_>,
            tainted: &HashSet<String>,
            out: &mut Vec<(String, String, String)>,
        ) {
            for b in n.state_bindings() {
                let mut read: Option<String> = None;
                super::snapshot::collect_reads(&b.ast(), &mut Vec::new(), &mut |name| {
                    let clean = name.strip_prefix("state.").unwrap_or(name);
                    let head = clean.split('.').next().unwrap_or(clean);
                    if read.is_none() && tainted.contains(head) {
                        read = Some(head.to_string());
                    }
                });
                let Some(key) = read else { continue };
                let phases = aether_style_kv::binding_phases_for_binding(n.r#type(), b);
                if phases != Some(PAINT_ONLY) {
                    let field = if b.key().is_empty() {
                        format!("{:?}", b.field())
                    } else {
                        b.key().to_str().unwrap_or("").to_string()
                    };
                    out.push((n.id().to_str().unwrap_or("").to_string(), field, key));
                }
            }
            for o in n.style_overrides() {
                let mut read: Option<String> = None;
                super::snapshot::collect_reads(&o.value(), &mut Vec::new(), &mut |name| {
                    let clean = name.strip_prefix("state.").unwrap_or(name);
                    let head = clean.split('.').next().unwrap_or(clean);
                    if read.is_none() && tainted.contains(head) {
                        read = Some(head.to_string());
                    }
                });
                let Some(key) = read else { continue };
                if !paint_only_style_field(o.field()) {
                    out.push((
                        n.id().to_str().unwrap_or("").to_string(),
                        format!("{:?}", o.field()),
                        key,
                    ));
                }
            }
            for c in n.children() {
                walk(c, tainted, out);
            }
        }
        walk(root, &tainted, &mut findings);
        for (node_id, field, key) in findings {
            self.sink.push(
                AetherDiagnostic::error_code(
                    DiagnosticCode::ScrollLinkedStateMisused,
                    &format!(
                        "`{field}` reads scroll-linked state `{key}`, but only paint-only properties may: opacity, transform, and colors."
                    ),
                    &*file,
                )
                .with_node_id(node_id)
                .with_explanation(
                    "Scroll-linked state changes on every scrolled frame. A binding that can change layout or text would relayout the screen each frame, and one that moves the scroll content feeds back into the offset (STATE_SEMANTICS.md §13).",
                )
                .with_suggested_fix(
                    "Animate opacity, transform (translate, scale, rotate), or a color from the scroll value instead of a size, position, or text.",
                ),
            );
        }
    }
}
