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

//! Container walking and inline HTML lowering.

use super::*;

#[inline]
fn walk_mut<'a, R>(
    node: &mut UINodeMut<'a>,
    path: &[usize],
    f: impl FnOnce(&mut UINodeMut<'_>) -> R,
) -> R {
    if let Some((&first, rest)) = path.split_first() {
        let mut children = node.children_mut();
        let mut child = children.get_mut(first).expect("valid open_path index");
        walk_mut(&mut child, rest, f)
    } else {
        f(node)
    }
}

#[inline]
pub(super) fn with_target_container<R>(
    article_root: &mut UINodeMut<'_>,
    deferred: &mut Option<(UINode, usize)>,
    open_path: &[usize],
    f: impl FnOnce(&mut UINodeMut<'_>) -> R,
) -> R {
    if let Some((ref mut def_node, split_idx)) = deferred {
        let mut def_mut = def_node.as_mut();
        walk_mut(&mut def_mut, &open_path[*split_idx..], f)
    } else {
        walk_mut(article_root, open_path, f)
    }
}

#[inline]
pub(super) fn push_open_container(
    article_root: &mut UINodeMut<'_>,
    deferred: &mut Option<(UINode, usize)>,
    open_path: &mut Vec<usize>,
    init: impl FnOnce(&mut UINodeMut<'_>),
) {
    let idx = with_target_container(article_root, deferred, open_path, |parent| {
        let idx = parent.children().len();
        let mut children = parent.children_mut();
        let mut child = children.push_default();
        init(&mut child);
        idx
    });
    open_path.push(idx);
}

/// Extracts an HTML attribute value (`attr="val"`, `attr='val'`, or `attr=val`) case-insensitively.
fn extract_html_attr<'a>(attrs: &'a str, attr_name: &str) -> Option<&'a str> {
    let mut rest = attrs;
    while !rest.is_empty() {
        rest = rest.trim_start();
        if rest.is_empty() {
            break;
        }
        let name_end = rest
            .find(|c: char| c == '=' || c.is_whitespace() || c == '/' || c == '>')
            .unwrap_or(rest.len());
        let current_name = &rest[..name_end];
        rest = rest[name_end..].trim_start();
        if let Some(after_eq) = rest.strip_prefix('=') {
            rest = after_eq.trim_start();
            let (val, next_rest) = if let Some(q_rest) = rest.strip_prefix('"') {
                match q_rest.find('"') {
                    Some(end) => (&q_rest[..end], &q_rest[end + 1..]),
                    None => (q_rest, ""),
                }
            } else if let Some(q_rest) = rest.strip_prefix('\'') {
                match q_rest.find('\'') {
                    Some(end) => (&q_rest[..end], &q_rest[end + 1..]),
                    None => (q_rest, ""),
                }
            } else {
                let end = rest
                    .find(|c: char| c.is_whitespace() || c == '/' || c == '>')
                    .unwrap_or(rest.len());
                (&rest[..end], &rest[end..])
            };
            if current_name.eq_ignore_ascii_case(attr_name) {
                return Some(val);
            }
            rest = next_rest;
        } else if current_name.is_empty() {
            break;
        }
    }
    None
}

/// Appends an inline text fragment into the active container using `inline_formatting_stack`.
fn push_inline_html_text(
    text_slice: &str,
    article_root: &mut UINodeMut<'_>,
    deferred: &mut Option<(UINode, usize)>,
    open_path: &[usize],
    inline_formatting_stack: &[InlineStyle],
    node_id_seq: &mut NodeIdSeq<'_>,
) {
    if text_slice.is_empty() {
        return;
    }
    let has_open_container = !open_path.is_empty() || deferred.is_some();
    with_target_container(article_root, deferred, open_path, |parent| {
        if has_open_container {
            if inline_formatting_stack.is_empty() && parent.children().is_empty() {
                if parent.text_value().is_empty() {
                    parent.set_text_value(text_slice);
                } else {
                    let mut val = parent.text_value().to_string();
                    val.push_str(text_slice);
                    parent.set_text_value(&val);
                }
            } else {
                normalize_parent_for_inline_child_mut(parent);
                let mut children = parent.children_mut();
                let mut text_span = children.push_default();
                next_md_id(node_id_seq, |id| {
                    init_inline_text(&mut text_span, id, text_slice, inline_formatting_stack);
                });
            }
        } else {
            let mut children = parent.children_mut();
            let mut text_node = children.push_default();
            next_md_id(node_id_seq, |id| {
                init_inline_text(&mut text_node, id, text_slice, inline_formatting_stack);
            });
        }
    });
}

/// Lowers one line of raw inline or block HTML directly into the active container on the arena
/// (`P-1` / `C-4`).
#[allow(clippy::too_many_arguments)]
pub(super) fn lower_inline_html_line(
    trimmed: &str,
    base_mount: &str,
    article_root: &mut UINodeMut<'_>,
    deferred: &mut Option<(UINode, usize)>,
    open_path: &mut Vec<usize>,
    open_tags: &mut Vec<SemanticTag>,
    inline_formatting_stack: &mut Vec<InlineStyle>,
    node_id_seq: &mut NodeIdSeq<'_>,
) {
    // Fast path for a single standalone tag (`<kbd>`, `</kbd>`, `<strong>`, etc.)
    if !trimmed[1..trimmed.len().saturating_sub(1)].contains(['<', '>']) {
        if let Some(name) = trimmed.strip_prefix("</").and_then(|t| t.strip_suffix('>')) {
            let lower_name = name.trim().to_ascii_lowercase();
            if let Some(style) = InlineStyle::from_html_tag(&lower_name) {
                if let Some(pos) = inline_formatting_stack.iter().rposition(|&x| x == style) {
                    inline_formatting_stack.remove(pos);
                }
                return;
            }
        } else if let Some(name) = trimmed.strip_prefix('<').and_then(|t| t.strip_suffix('>')) {
            let lower_name = name.trim().to_ascii_lowercase();
            if let Some(style) = InlineStyle::from_html_tag(&lower_name) {
                inline_formatting_stack.push(style);
                return;
            }
        }
    }

    // Tokenize line into `<tag ...>` and text segments (`C-4`).
    let mut rest = trimmed;
    while !rest.is_empty() {
        if let Some(lt_pos) = rest.find('<') {
            let leading_text = &rest[..lt_pos];
            if !leading_text.is_empty() {
                push_inline_html_text(
                    leading_text,
                    article_root,
                    deferred,
                    open_path,
                    inline_formatting_stack,
                    node_id_seq,
                );
            }
            rest = &rest[lt_pos..];
            if rest.starts_with("<!--") {
                if let Some(end_comment) = rest.find("-->") {
                    rest = &rest[end_comment + 3..];
                    continue;
                } else {
                    break;
                }
            }
            let Some(gt_pos) = rest.find('>') else {
                push_inline_html_text(
                    rest,
                    article_root,
                    deferred,
                    open_path,
                    inline_formatting_stack,
                    node_id_seq,
                );
                break;
            };
            let tag_inner = rest[1..gt_pos].trim();
            rest = &rest[gt_pos + 1..];

            if let Some(closing_raw) = tag_inner.strip_prefix('/') {
                let name = closing_raw.trim().to_ascii_lowercase();
                if let Some(style) = InlineStyle::from_html_tag(&name) {
                    if let Some(pos) = inline_formatting_stack.iter().rposition(|&x| x == style) {
                        inline_formatting_stack.remove(pos);
                    }
                } else if name == "details" && open_tags.last() == Some(&SemanticTag::Details) {
                    open_tags.pop();
                    open_path.pop();
                } else if name == "summary" && open_tags.last() == Some(&SemanticTag::Summary) {
                    open_tags.pop();
                    open_path.pop();
                } else if name == "a" && open_tags.last() == Some(&SemanticTag::A) {
                    open_tags.pop();
                    open_path.pop();
                }
                continue;
            }

            let tag_no_slash = tag_inner.strip_suffix('/').unwrap_or(tag_inner).trim();
            let (raw_name, attrs) = match tag_no_slash.find(char::is_whitespace) {
                Some(idx) => (&tag_no_slash[..idx], tag_no_slash[idx..].trim()),
                None => (tag_no_slash, ""),
            };
            let name = raw_name.to_ascii_lowercase();

            if let Some(style) = InlineStyle::from_html_tag(&name) {
                inline_formatting_stack.push(style);
                continue;
            }

            let has_open_container = !open_path.is_empty() || deferred.is_some();
            match name.as_str() {
                "details" => {
                    let is_open = attrs
                        .split_whitespace()
                        .any(|tok| tok.eq_ignore_ascii_case("open") || tok.starts_with("open="));
                    push_open_container(article_root, deferred, open_path, |details_node| {
                        next_md_id(node_id_seq, |id| {
                            init_semantic_node(
                                details_node,
                                id,
                                NodeType::Stack,
                                SemanticTag::Details,
                                &["ae-doc-card", "ae-doc-card-secondary"],
                            );
                        });
                        {
                            let mut ls = details_node.layout_style_mut();
                            ls.set_direction(layout_rust_proto::StackDirection::Vertical);
                            ls.set_gap(dp(8.0));
                            set_card_surface_style(&mut ls);
                        }
                        if is_open {
                            details_node.set_details_open(true);
                        }
                    });
                    open_tags.push(SemanticTag::Details);
                }
                "summary" => {
                    push_open_container(article_root, deferred, open_path, |summary_node| {
                        next_md_id(node_id_seq, |id| {
                            init_semantic_node(
                                summary_node,
                                id,
                                NodeType::Text,
                                SemanticTag::Summary,
                                &["ae-form-label"],
                            );
                        });
                        summary_node.layout_style_mut().text_style_mut().set_font_weight(600);
                    });
                    open_tags.push(SemanticTag::Summary);
                }
                "br" => {
                    with_target_container(article_root, deferred, open_path, |parent| {
                        if has_open_container {
                            normalize_parent_for_inline_child_mut(parent);
                        }
                        let mut children = parent.children_mut();
                        let mut br_node = children.push_default();
                        next_md_id(node_id_seq, |id| {
                            init_semantic_node(
                                &mut br_node,
                                id,
                                NodeType::Text,
                                SemanticTag::Br,
                                &[],
                            );
                        });
                    });
                }
                "hr" => {
                    with_target_container(article_root, deferred, open_path, |parent| {
                        let mut children = parent.children_mut();
                        let mut hr_node = children.push_default();
                        next_md_id(node_id_seq, |id| {
                            init_semantic_node(
                                &mut hr_node,
                                id,
                                NodeType::Box,
                                SemanticTag::Hr,
                                &[CLASS_BOX],
                            );
                        });
                        set_rule(
                            &mut hr_node.layout_style_mut().border_sides_mut().bottom_mut(),
                            1.0,
                            TOKEN_OUTLINE,
                        );
                        hr_node.set_a11y_role("separator");
                    });
                }
                "img" => {
                    if let Some(src) = extract_html_attr(attrs, "src") {
                        let canonical_img = resolve_canonical_url(src.trim(), base_mount);
                        let alt = extract_html_attr(attrs, "alt").unwrap_or("").trim();
                        let title = extract_html_attr(attrs, "title").unwrap_or("").trim();
                        let width_attr = extract_html_attr(attrs, "width")
                            .and_then(|w| w.trim().trim_end_matches("px").parse::<i32>().ok());
                        let height_attr = extract_html_attr(attrs, "height")
                            .and_then(|h| h.trim().trim_end_matches("px").parse::<i32>().ok());

                        with_target_container(article_root, deferred, open_path, |parent| {
                            if has_open_container {
                                normalize_parent_for_inline_child_mut(parent);
                            }
                            let mut children = parent.children_mut();
                            let mut img_node = children.push_default();
                            next_md_id(node_id_seq, |id| {
                                init_semantic_node(
                                    &mut img_node,
                                    id,
                                    NodeType::Image,
                                    SemanticTag::Img,
                                    &["ae-image"],
                                );
                            });
                            img_node.set_url(&canonical_img);
                            img_node.set_loading_strategy(LoadingStrategy::Lazy);
                            let effective_alt = if !alt.is_empty() { alt } else { title };
                            if !effective_alt.is_empty() {
                                img_node.set_image_alt(effective_alt);
                                img_node.set_a11y_label(effective_alt);
                            }
                            if !title.is_empty() {
                                img_node.set_node_title(title);
                            }
                            if let Some(w) = width_attr {
                                if w > 0 {
                                    img_node.set_image_width(w);
                                }
                            }
                            if let Some(h) = height_attr {
                                if h > 0 {
                                    img_node.set_image_height(h);
                                }
                            }
                            if let (Some(w), Some(h)) = (width_attr, height_attr) {
                                if w > 0 && h > 0 {
                                    img_node
                                        .layout_style_mut()
                                        .set_aspect_ratio(w as f32 / h as f32);
                                }
                            } else if let Some(img_meta) =
                                aether_common::get_cached_image_metadata_exact(&canonical_img)
                            {
                                if img_node.image_width() == 0 && img_meta.width > 0 {
                                    img_node.set_image_width(img_meta.width as i32);
                                }
                                if img_node.image_height() == 0 && img_meta.height > 0 {
                                    img_node.set_image_height(img_meta.height as i32);
                                }
                                if img_meta.aspect_ratio > 0.0 {
                                    img_node
                                        .layout_style_mut()
                                        .set_aspect_ratio(img_meta.aspect_ratio);
                                }
                            }
                        });
                    }
                }
                "a" => {
                    let raw_dest = extract_html_attr(attrs, "href").unwrap_or("#").trim();
                    let title = extract_html_attr(attrs, "title").unwrap_or("").trim();
                    let idx = with_target_container(article_root, deferred, open_path, |parent| {
                        if has_open_container {
                            normalize_parent_for_inline_child_mut(parent);
                        }
                        let idx = parent.children().len();
                        let mut children = parent.children_mut();
                        let mut link_node = children.push_default();
                        next_md_id(node_id_seq, |id| {
                            init_semantic_node(
                                &mut link_node,
                                id,
                                NodeType::Text,
                                SemanticTag::A,
                                &[],
                            );
                        });
                        link_node.set_a11y_role("link");
                        if !title.is_empty() {
                            link_node.set_node_title(title);
                        }
                        if let Some(anchor) = raw_dest.strip_prefix('#') {
                            link_node.set_url(raw_dest);
                            push_tap_scroll_into_view(&mut link_node, anchor);
                        } else {
                            let canonical_url = resolve_canonical_url(raw_dest, base_mount);
                            link_node.set_url(&canonical_url);
                            let is_external = canonical_url.starts_with("http://")
                                || canonical_url.starts_with("https://");
                            if is_external {
                                link_node.set_target_context(TargetContext::New);
                                link_node.set_link_relations("noopener noreferrer");
                                link_node.set_a11y_hint("Opens in external browser");
                            } else {
                                push_tap_navigate(&mut link_node, &canonical_url);
                            }
                        }
                        idx
                    });
                    open_path.push(idx);
                    open_tags.push(SemanticTag::A);
                }
                _ => {}
            }
        } else {
            push_inline_html_text(
                rest,
                article_root,
                deferred,
                open_path,
                inline_formatting_stack,
                node_id_seq,
            );
            break;
        }
    }
}
