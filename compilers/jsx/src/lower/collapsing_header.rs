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

//! `<CollapsingHeader>` (STATE_SEMANTICS.md §13): a box whose two children are the header (its
//! first child the title, the rest actions) and the vertical `<ScrollView>` it collapses with.
//! `variant` (`large` | `medium` | `small`), `behavior` (`exitUntilCollapsed` | `enterAlways` |
//! `pinned`) and `snap` fill `UINode.collapsing_header`; `useCollapsedFraction('id')` names its
//! `collapsed_fraction_key` (`scroll_link.rs`). A malformed one is `AE1108`.

use layout_rust_proto::{CollapseBehavior, CollapsingHeaderVariant};

use super::*;

const AE1108_EXPLANATION: &str = "A collapsing header is a box with exactly two children: the header (its first child is the title, the rest are actions) and the vertical ScrollView it collapses with (STATE_SEMANTICS.md §13). Each platform draws it with its own app bar. Without that shape it renders as a plain box.";

/// The `CollapsingHeaderVariant` an authored value names.
pub(crate) fn variant_of(value: &str) -> Option<CollapsingHeaderVariant> {
    Some(match value {
        "large" | "Large" => CollapsingHeaderVariant::Large,
        "medium" | "Medium" => CollapsingHeaderVariant::Medium,
        "small" | "Small" => CollapsingHeaderVariant::Small,
        _ => return None,
    })
}

/// The `CollapseBehavior` an authored value names.
pub(crate) fn behavior_of(value: &str) -> Option<CollapseBehavior> {
    Some(match value {
        "exitUntilCollapsed" | "exit-until-collapsed" => CollapseBehavior::ExitUntilCollapsed,
        "enterAlways" | "enter-always" => CollapseBehavior::EnterAlways,
        "pinned" => CollapseBehavior::Pinned,
        _ => return None,
    })
}

impl<'a> Lowerer<'a> {
    /// `variant` / `behavior` / `snap` / `leading` on a `<CollapsingHeader>`; `false` for any
    /// other attribute, which lowers as on a box.
    pub(super) fn lower_collapsing_header_attribute(
        &mut self,
        node: &mut UINodeMut<'_>,
        name: &str,
        attr: &'a JSXAttribute<'a>,
    ) -> bool {
        if !matches!(name, "variant" | "behavior" | "snap" | "leading") {
            return false;
        }
        let text: Option<String> = match &attr.value {
            Some(JSXAttributeValue::StringLiteral(s)) => Some(s.value.to_string()),
            Some(JSXAttributeValue::ExpressionContainer(c)) => match &c.expression {
                JSXExpression::StringLiteral(s) => Some(s.value.to_string()),
                JSXExpression::BooleanLiteral(b) => Some(b.value.to_string()),
                _ => None,
            },
            // `<CollapsingHeader snap>` or `<CollapsingHeader leading>`.
            None => Some("true".to_string()),
            _ => None,
        };
        match (name, text.as_deref()) {
            ("variant", Some(v)) if variant_of(v).is_some() => {
                if let Some(variant) = variant_of(v) {
                    node.collapsing_header_mut().set_variant(variant);
                }
            }
            ("behavior", Some(v)) if behavior_of(v).is_some() => {
                if let Some(behavior) = behavior_of(v) {
                    node.collapsing_header_mut().set_behavior(behavior);
                }
            }
            ("snap", Some("true")) => node.collapsing_header_mut().set_snap(true),
            ("snap", Some("false")) => node.collapsing_header_mut().set_snap(false),
            ("leading", Some("true")) => node.collapsing_header_mut().set_leading(true),
            ("leading", Some("false")) => node.collapsing_header_mut().set_leading(false),
            _ => {
                let expected = match name {
                    "variant" => "`\"large\"`, `\"medium\"` or `\"small\"`",
                    "behavior" => "`\"exitUntilCollapsed\"`, `\"enterAlways\"` or `\"pinned\"`",
                    _ => "`{true}` or `{false}`",
                };
                self.error_at(
                    DiagnosticCode::CollapsingHeaderMisused,
                    format!("`<CollapsingHeader {name}>` must be a literal: {expected}."),
                    attr.span,
                    AE1108_EXPLANATION,
                    &format!("Write `{name}=` as one of {expected}."),
                );
            }
        }
        true
    }

    /// `AE1108` for every collapsing header that is not a header followed by a vertical scroll
    /// view.
    pub(super) fn check_collapsing_headers(&mut self, root: UINodeView<'_>) {
        fn walk(n: UINodeView<'_>, out: &mut Vec<(String, String)>) {
            if n.has_collapsing_header() {
                let kids: Vec<UINodeView<'_>> = n.children().iter().collect();
                let header = kids.first();
                let scroll = kids.get(1);
                let problem = if kids.len() != 2 {
                    Some(format!("has {} children", kids.len()))
                } else if n.collapsing_header().leading()
                    && header.is_some_and(|h| h.children().len() < 2)
                {
                    Some(
                        "has `leading` set, which needs a leading child followed by the title"
                            .to_string(),
                    )
                } else if scroll.is_some_and(|s| s.r#type() != NodeType::ScrollView) {
                    Some("has a second child that is not a ScrollView".to_string())
                } else if scroll.is_some_and(|s| {
                    s.layout_style().direction() == layout_rust_proto::StackDirection::Horizontal
                }) {
                    Some("has a horizontal ScrollView".to_string())
                } else {
                    None
                };
                if let Some(p) = problem {
                    out.push((n.id().to_str().unwrap_or("").to_string(), p));
                }
            }
            for c in n.children() {
                walk(c, out);
            }
        }
        let mut findings = Vec::new();
        walk(root, &mut findings);
        let file = self.walk.file_path.display().to_string();
        for (node_id, problem) in findings {
            self.sink.push(
                AetherDiagnostic::error_code(
                    DiagnosticCode::CollapsingHeaderMisused,
                    &format!(
                        "This collapsing header {problem}: it needs exactly a header and then a vertical ScrollView."
                    ),
                    &*file,
                )
                .with_node_id(node_id)
                .with_explanation(AE1108_EXPLANATION)
                .with_suggested_fix(
                    "Write `<CollapsingHeader><AppBar><Text>Title</Text>…</AppBar><ScrollView>…</ScrollView></CollapsingHeader>`.",
                ),
            );
        }
    }
}
