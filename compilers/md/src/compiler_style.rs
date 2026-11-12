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

//! Style helpers and tokens, and inline text styling.

use super::*;

#[inline]
pub(super) fn set_insets_all(edges: &mut EdgeInsetsMut<'_>, value: f32) {
    set_insets(edges, value, value, value, value);
}

#[inline]
pub(super) fn set_insets(
    edges: &mut EdgeInsetsMut<'_>,
    top: f32,
    right: f32,
    bottom: f32,
    left: f32,
) {
    edges.top_mut().set_dp(top);
    edges.right_mut().set_dp(right);
    edges.bottom_mut().set_dp(bottom);
    edges.left_mut().set_dp(left);
}

#[inline]
pub(super) fn set_radius_all(radius: &mut BorderRadiusInfoMut<'_>, value: f32) {
    radius.top_left_mut().set_dp(value);
    radius.top_right_mut().set_dp(value);
    radius.bottom_left_mut().set_dp(value);
    radius.bottom_right_mut().set_dp(value);
}

#[inline]
pub(super) fn set_rule(side: &mut BorderSideMut<'_>, width: f32, token: &str) {
    side.set_width(width);
    side.width_dim_mut().set_dp(width);
    side.set_style(BorderStyle::Solid);
    side.color_mut().set_token_key(token);
}

#[inline]
pub(super) fn set_card_surface_style(ls: &mut layout_rust_proto::LayoutStyleMut<'_>) {
    set_insets_all(&mut ls.padding_mut(), SPACE_MD);
    set_radius_all(&mut ls.radius_mut(), SPACE_SM);
    ls.background_color_mut().set_token_key(TOKEN_SURFACE);
    let mut borders = ls.border_sides_mut();
    set_rule(&mut borders.top_mut(), 1.0, TOKEN_OUTLINE);
    set_rule(&mut borders.right_mut(), 1.0, TOKEN_OUTLINE);
    set_rule(&mut borders.bottom_mut(), 1.0, TOKEN_OUTLINE);
    set_rule(&mut borders.left_mut(), 1.0, TOKEN_OUTLINE);
}

#[inline]
pub(super) fn set_code_card_surface_style(ls: &mut layout_rust_proto::LayoutStyleMut<'_>) {
    set_radius_all(&mut ls.radius_mut(), SPACE_SM);
    ls.background_color_mut().set_token_key(TOKEN_SURFACE);
    let mut borders = ls.border_sides_mut();
    set_rule(&mut borders.top_mut(), 1.0, TOKEN_OUTLINE);
    set_rule(&mut borders.right_mut(), 1.0, TOKEN_OUTLINE);
    set_rule(&mut borders.bottom_mut(), 1.0, TOKEN_OUTLINE);
    set_rule(&mut borders.left_mut(), 1.0, TOKEN_OUTLINE);
}

#[inline]
pub(super) fn set_code_header_style(ls: &mut layout_rust_proto::LayoutStyleMut<'_>) {
    set_insets(&mut ls.padding_mut(), 6.0, SPACE_MD, 6.0, SPACE_MD);
    set_rule(&mut ls.border_sides_mut().bottom_mut(), 1.0, TOKEN_OUTLINE);
}

/// The hairline separating table cells and other structural dividers.
pub(super) const TOKEN_OUTLINE: &str = "color-border";
/// Elevated card surface token.
pub(super) const TOKEN_SURFACE: &str = "color-surface";
/// The surface a callout or code listing sits on.
pub(super) const TOKEN_SURFACE_VARIANT: &str = "color-surface-container";

/// Spacing scale, in dp.
pub(super) const SPACE_XS: f32 = 4.0;
pub(super) const SPACE_SM: f32 = 8.0;
pub(super) const SPACE_MD: f32 = 12.0;
pub(super) const SPACE_LG: f32 = 16.0;

/// An inline run's semantics, as a closed set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InlineStyle {
    Strong,
    Emphasis,
    Strikethrough,
    Underline,
    Code,
    Kbd,
    Mark,
    Subscript,
    Superscript,
    Small,
}

impl InlineStyle {
    pub(super) fn from_html_tag(name: &str) -> Option<InlineStyle> {
        match name {
            "b" | "strong" => Some(InlineStyle::Strong),
            "i" | "em" => Some(InlineStyle::Emphasis),
            "s" | "del" => Some(InlineStyle::Strikethrough),
            "u" | "ins" => Some(InlineStyle::Underline),
            "code" => Some(InlineStyle::Code),
            "kbd" => Some(InlineStyle::Kbd),
            "mark" => Some(InlineStyle::Mark),
            "sub" => Some(InlineStyle::Subscript),
            "sup" => Some(InlineStyle::Superscript),
            "small" => Some(InlineStyle::Small),
            _ => None,
        }
    }
}

/// Computes the `(SemanticTag, font_weight, FontStyle)` signature that `init_inline_text`
/// assigns for `styles`, in O(N) stack operations with zero heap/arena allocations (`P-3`).
#[inline]
pub(super) fn inline_style_signature(styles: &[InlineStyle]) -> (SemanticTag, u32, FontStyle) {
    let mut chosen_tag = SemanticTag::Span;
    let mut font_weight = 0u32;
    let mut font_style = FontStyle::Unspecified;
    for style in styles {
        match style {
            InlineStyle::Strong => {
                chosen_tag = SemanticTag::Strong;
                font_weight = 700;
            }
            InlineStyle::Emphasis => {
                if chosen_tag == SemanticTag::Span {
                    chosen_tag = SemanticTag::Em;
                }
                font_style = FontStyle::Italic;
            }
            InlineStyle::Strikethrough => {
                if chosen_tag == SemanticTag::Span {
                    chosen_tag = SemanticTag::S;
                }
            }
            InlineStyle::Underline => {
                if chosen_tag == SemanticTag::Span {
                    chosen_tag = SemanticTag::U;
                }
            }
            InlineStyle::Code => {
                chosen_tag = SemanticTag::Code;
            }
            InlineStyle::Kbd => {
                chosen_tag = SemanticTag::Kbd;
            }
            InlineStyle::Mark => {
                if chosen_tag == SemanticTag::Span {
                    chosen_tag = SemanticTag::Mark;
                }
            }
            InlineStyle::Subscript => {
                if chosen_tag == SemanticTag::Span {
                    chosen_tag = SemanticTag::Sub;
                }
            }
            InlineStyle::Superscript => {
                if chosen_tag == SemanticTag::Span {
                    chosen_tag = SemanticTag::Sup;
                }
            }
            InlineStyle::Small => {
                if chosen_tag == SemanticTag::Span {
                    chosen_tag = SemanticTag::Small;
                }
            }
        }
    }
    let expected_node_tag =
        if chosen_tag == SemanticTag::Span { SemanticTag::Unspecified } else { chosen_tag };
    (expected_node_tag, font_weight, font_style)
}

/// Initializes an inline text `UINodeMut` in-place on the parent's arena.
pub(super) fn init_inline_text(
    node: &mut UINodeMut<'_>,
    id: &str,
    text: &str,
    styles: &[InlineStyle],
) {
    init_node(node, id, NodeType::Text, &[]);
    let mut chosen_tag = SemanticTag::Span;
    for style in styles {
        match style {
            InlineStyle::Strong => {
                chosen_tag = SemanticTag::Strong;
                node.layout_style_mut().text_style_mut().set_font_weight(700);
            }
            InlineStyle::Emphasis => {
                if chosen_tag == SemanticTag::Span {
                    chosen_tag = SemanticTag::Em;
                }
                node.layout_style_mut().text_style_mut().set_font_style(FontStyle::Italic);
            }
            InlineStyle::Strikethrough => {
                if chosen_tag == SemanticTag::Span {
                    chosen_tag = SemanticTag::S;
                }
                node.layout_style_mut()
                    .text_style_mut()
                    .set_text_decoration(TextDecoration::LineThrough);
            }
            InlineStyle::Underline => {
                if chosen_tag == SemanticTag::Span {
                    chosen_tag = SemanticTag::U;
                }
                node.layout_style_mut()
                    .text_style_mut()
                    .set_text_decoration(TextDecoration::Underline);
            }
            InlineStyle::Code => {
                chosen_tag = SemanticTag::Code;
                let mut ls = node.layout_style_mut();
                ls.text_style_mut().set_font_family("monospace");
                set_insets(&mut ls.padding_mut(), 1.0, SPACE_XS, 1.0, SPACE_XS);
                set_radius_all(&mut ls.radius_mut(), SPACE_XS);
                ls.background_color_mut().set_token_key(TOKEN_SURFACE_VARIANT);
            }
            InlineStyle::Kbd => {
                chosen_tag = SemanticTag::Kbd;
                let mut ls = node.layout_style_mut();
                ls.text_style_mut().set_font_family("monospace");
                set_insets(&mut ls.padding_mut(), 1.0, SPACE_XS, 1.0, SPACE_XS);
                set_radius_all(&mut ls.radius_mut(), SPACE_XS);
                ls.background_color_mut().set_token_key(TOKEN_SURFACE_VARIANT);
                let mut borders = ls.border_sides_mut();
                set_rule(&mut borders.top_mut(), 1.0, TOKEN_OUTLINE);
                set_rule(&mut borders.bottom_mut(), 1.0, TOKEN_OUTLINE);
                set_rule(&mut borders.left_mut(), 1.0, TOKEN_OUTLINE);
                set_rule(&mut borders.right_mut(), 1.0, TOKEN_OUTLINE);
            }
            InlineStyle::Mark => {
                if chosen_tag == SemanticTag::Span {
                    chosen_tag = SemanticTag::Mark;
                }
                node.layout_style_mut().background_color_mut().set_token_key(TOKEN_SURFACE_VARIANT);
            }
            InlineStyle::Subscript => {
                if chosen_tag == SemanticTag::Span {
                    chosen_tag = SemanticTag::Sub;
                }
            }
            InlineStyle::Superscript => {
                if chosen_tag == SemanticTag::Span {
                    chosen_tag = SemanticTag::Sup;
                }
            }
            InlineStyle::Small => {
                if chosen_tag == SemanticTag::Span {
                    chosen_tag = SemanticTag::Small;
                }
            }
        }
    }
    if chosen_tag != SemanticTag::Span {
        node.set_semantic_tag(chosen_tag);
    }
    node.set_text_value(text);
}

/// Promotes any plain `parent.text_value` into a leading `NodeType::Text` child in-place on
/// `parent`'s arena before pushing a new child span/link/image/break.
pub(super) fn normalize_parent_for_inline_child_mut(parent: &mut UINodeMut<'_>) {
    if parent.children().is_empty() && !parent.text_value().is_empty() {
        let existing_text = parent.text_value().to_string();
        parent.set_text_value("");
        let mut children = parent.children_mut();
        let mut span = children.push_default();
        init_node(&mut span, "", NodeType::Text, &[]);
        span.set_text_value(&existing_text);
    }
}
