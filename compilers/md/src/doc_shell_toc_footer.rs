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

//! The docs table of contents and footer navigation.

use super::*;

pub(super) fn with_hash_anchor<R>(id: &str, f: impl FnOnce(&str) -> R) -> R {
    let bytes = id.as_bytes();
    if bytes.len() < 127 {
        let mut buf = [0u8; 128];
        buf[0] = b'#';
        buf[1..1 + bytes.len()].copy_from_slice(bytes);
        let s = std::str::from_utf8(&buf[..1 + bytes.len()]).unwrap_or("");
        f(s)
    } else {
        let s = format!("#{id}");
        f(&s)
    }
}

pub(super) fn init_doc_mobile_toc(mobile_accordion: &mut UINodeMut<'_>, headings: &[HeadingInfo]) {
    init_semantic_node(
        mobile_accordion,
        "ae_doc_toc_accordion",
        NodeType::Box,
        SemanticTag::Details,
        &["ae-doc-toc-accordion"],
    );
    let summary_text = format!("📑 On this page ({} sections)", headings.len());
    let mut acc_children = mobile_accordion.children_mut();
    {
        let mut summary_node = acc_children.push_default();
        init_semantic_text_node(
            &mut summary_node,
            "ae_doc_toc_summary",
            &summary_text,
            SemanticTag::Summary,
            &["ae-doc-toc-summary"],
        );
    }

    let mut mobile_list = acc_children.push_default();
    init_node(&mut mobile_list, "ae_doc_toc_mobile_list", NodeType::Stack, &[]);
    mobile_list.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Vertical);
    mobile_list.layout_style_mut().set_gap(dp(4.0));

    let mut list_children = mobile_list.children_mut();
    for (idx, heading) in headings.iter().enumerate() {
        let mut link_mobile = list_children.push_default();
        with_prefixed_id("ae_toc_m_", idx, |id_str| {
            init_semantic_node(
                &mut link_mobile,
                id_str,
                NodeType::Text,
                SemanticTag::A,
                &["ae-doc-toc-link"],
            );
        });
        link_mobile.set_text_value(&heading.text);
        with_hash_anchor(&heading.id, |anchor| link_mobile.set_url(anchor));
        link_mobile.set_a11y_role("link");
        if heading.level >= 3 {
            link_mobile.layout_style_mut().padding_mut().set_start(dp(12.0));
        }
        push_state_ternary_style_override(
            &mut link_mobile,
            layout_rust_proto::StyleField::Color,
            ACTIVE_SECTION_STATE_KEY,
            &heading.id,
            idx == 0,
            "var(--color-primary)",
            "var(--color-text-muted)",
        );
        push_state_ternary_style_override(
            &mut link_mobile,
            layout_rust_proto::StyleField::FontWeight,
            ACTIVE_SECTION_STATE_KEY,
            &heading.id,
            idx == 0,
            "600",
            "400",
        );
        push_tap_scroll_into_view(&mut link_mobile, &heading.id);
    }
}

pub(super) fn init_doc_desktop_toc(desktop_toc: &mut UINodeMut<'_>, headings: &[HeadingInfo]) {
    init_semantic_node(
        desktop_toc,
        "ae_doc_toc",
        NodeType::Stack,
        SemanticTag::Aside,
        &["ae-doc-toc", "ae-hide-mobile"],
    );
    desktop_toc.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Vertical);
    desktop_toc.layout_style_mut().set_gap(dp(8.0));
    // Desktop-only; see `build_doc_sidebar`. Mobile gets the accordion above.
    desktop_toc.set_hidden(true);

    let mut toc_children = desktop_toc.children_mut();
    {
        let mut toc_title = toc_children.push_default();
        init_text_node(
            &mut toc_title,
            "ae_doc_toc_title",
            &chrome_label("aether.docs.on_this_page"),
            &["ae-doc-toc-title"],
        );
    }

    {
        let mut desktop_nav = toc_children.push_default();
        init_semantic_node(
            &mut desktop_nav,
            "ae_doc_toc_nav",
            NodeType::Stack,
            SemanticTag::Nav,
            &["ae-doc-toc-nav"],
        );
        desktop_nav.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Vertical);
        desktop_nav.layout_style_mut().set_gap(dp(4.0));

        let mut nav_children = desktop_nav.children_mut();
        for (idx, heading) in headings.iter().enumerate() {
            let mut link_desktop = nav_children.push_default();
            with_prefixed_id("ae_toc_d_", idx, |id_str| {
                init_semantic_node(
                    &mut link_desktop,
                    id_str,
                    NodeType::Text,
                    SemanticTag::A,
                    &["ae-doc-toc-link"],
                );
            });
            link_desktop.set_text_value(&heading.text);
            with_hash_anchor(&heading.id, |anchor| link_desktop.set_url(anchor));
            link_desktop.set_a11y_role("link");
            if heading.level >= 3 {
                link_desktop.layout_style_mut().padding_mut().set_start(dp(12.0));
            }
            push_state_ternary_style_override(
                &mut link_desktop,
                layout_rust_proto::StyleField::Color,
                ACTIVE_SECTION_STATE_KEY,
                &heading.id,
                idx == 0,
                "var(--color-primary)",
                "var(--color-text-muted)",
            );
            push_state_ternary_style_override(
                &mut link_desktop,
                layout_rust_proto::StyleField::FontWeight,
                ACTIVE_SECTION_STATE_KEY,
                &heading.id,
                idx == 0,
                "600",
                "400",
            );
            push_tap_scroll_into_view(&mut link_desktop, &heading.id);
        }
    }

    // Back to top link
    let mut back_top_link = toc_children.push_default();
    init_semantic_node(
        &mut back_top_link,
        "ae_doc_back_top",
        NodeType::Text,
        SemanticTag::A,
        &[CLASS_BUTTON, CLASS_BUTTON_GHOST, "ae-doc-back-top"],
    );
    back_top_link.set_text_value("⬆ Back to top");
    back_top_link.set_url("#");
    back_top_link.set_a11y_role("button");
    push_tap_scroll_to_top(&mut back_top_link, "ae_doc_main");
}

/// Builds the Table of Contents:
/// 1. Mobile Collapsible Accordion (<details> / Accordion node)
/// 2. Desktop Right Sticky Rail (<aside> / Stack node)
pub fn build_doc_toc(headings: &[HeadingInfo]) -> (Option<UINode>, Option<UINode>) {
    if headings.is_empty() {
        return (None, None);
    }
    let mut mobile_accordion = UINode::new();
    init_doc_mobile_toc(&mut mobile_accordion.as_mut(), headings);
    let mut desktop_toc = UINode::new();
    init_doc_desktop_toc(&mut desktop_toc.as_mut(), headings);
    (Some(mobile_accordion), Some(desktop_toc))
}

pub(super) fn init_doc_footer_nav(
    footer: &mut UINodeMut<'_>,
    prev_item: Option<&(String, String)>,
    next_item: Option<&(String, String)>,
    prev_category: &str,
    next_category: &str,
    is_rtl: bool,
) {
    init_semantic_node(
        footer,
        "ae_doc_footer_nav",
        NodeType::Stack,
        SemanticTag::Nav,
        &["ae-doc-footer-nav"],
    );
    footer.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Horizontal);
    footer
        .layout_style_mut()
        .set_justify_content(layout_rust_proto::CssJustifyContent::SpaceBetween);
    footer.layout_style_mut().set_gap(dp(16.0));

    let prev_word = chrome_label("aether.docs.previous");
    let next_word = chrome_label("aether.docs.next");
    let prev_label_text = if prev_category.is_empty() {
        if is_rtl {
            format!("▶ {prev_word}")
        } else {
            format!("◀ {prev_word}")
        }
    } else if is_rtl {
        format!("▶ {prev_word} · {prev_category}")
    } else {
        format!("◀ {prev_word} · {prev_category}")
    };
    let next_label_text = if next_category.is_empty() {
        if is_rtl {
            format!("{next_word} ◀")
        } else {
            format!("{next_word} ▶")
        }
    } else if is_rtl {
        format!("{next_category} · {next_word} ◀")
    } else {
        format!("{next_category} · {next_word} ▶")
    };

    let mut footer_children = footer.children_mut();
    if let Some((p_route, p_title)) = prev_item {
        let mut prev_card = footer_children.push_default();
        init_node(&mut prev_card, "ae_doc_prev_card", NodeType::Stack, &[CLASS_DOC_NAV_CARD]);
        prev_card.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Vertical);
        prev_card.layout_style_mut().set_gap(dp(4.0));
        prev_card.layout_style_mut().set_flex_grow(1.0);
        prev_card.set_url(p_route);
        prev_card.set_a11y_role("link");

        let mut prev_children = prev_card.children_mut();
        {
            let mut label = prev_children.push_default();
            init_text_node(
                &mut label,
                "ae_doc_prev_label",
                &prev_label_text,
                &["ae-doc-nav-card-label", "ae-doc-helper"],
            );
        }
        {
            let mut title = prev_children.push_default();
            init_text_node(
                &mut title,
                "ae_doc_prev_title",
                p_title,
                &["ae-doc-nav-card-title", CLASS_FORM_LABEL],
            );
        }

        push_tap_navigate(&mut prev_card, p_route);
    } else {
        let mut spacer = footer_children.push_default();
        init_node(&mut spacer, "ae_doc_prev_spacer", NodeType::Box, &[]);
        spacer.layout_style_mut().set_flex_grow(1.0);
    }

    if let Some((n_route, n_title)) = next_item {
        let mut next_card = footer_children.push_default();
        init_node(&mut next_card, "ae_doc_next_card", NodeType::Stack, &[CLASS_DOC_NAV_CARD]);
        next_card.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Vertical);
        next_card.layout_style_mut().set_align_items(layout_rust_proto::CssAlign::End);
        next_card.layout_style_mut().set_gap(dp(4.0));
        next_card.layout_style_mut().set_flex_grow(1.0);
        next_card.set_url(n_route);
        next_card.set_a11y_role("link");

        let mut next_children = next_card.children_mut();
        {
            let mut label = next_children.push_default();
            init_text_node(
                &mut label,
                "ae_doc_next_label",
                &next_label_text,
                &["ae-doc-nav-card-label", "ae-doc-helper"],
            );
        }
        {
            let mut title = next_children.push_default();
            init_text_node(
                &mut title,
                "ae_doc_next_title",
                n_title,
                &["ae-doc-nav-card-title", CLASS_FORM_LABEL],
            );
        }

        push_tap_navigate(&mut next_card, n_route);
    } else {
        let mut spacer = footer_children.push_default();
        init_node(&mut spacer, "ae_doc_next_spacer", NodeType::Box, &[]);
        spacer.layout_style_mut().set_flex_grow(1.0);
    }
}

/// Builds Footer Navigation Cards (Previous / Next page).
pub fn build_doc_footer_nav(
    prev_item: Option<&(String, String)>,
    next_item: Option<&(String, String)>,
) -> Option<UINode> {
    if prev_item.is_none() && next_item.is_none() {
        return None;
    }
    let mut footer = UINode::new();
    init_doc_footer_nav(&mut footer.as_mut(), prev_item, next_item, "", "", false);
    Some(footer)
}
