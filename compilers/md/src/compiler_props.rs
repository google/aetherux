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

//! Props blocks: parsing and the props card.

use super::*;

/// A single structured API property entry parsed from a ` ```props ` block.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PropEntry {
    pub name: String,
    pub prop_type: String,
    pub default_value: String,
    pub required: bool,
    pub deprecated: bool,
    pub description: String,
}

fn unquote_prop_scalar(raw: &str) -> String {
    let s = raw.trim();
    if s.len() >= 2 && s.starts_with('\'') && s.ends_with('\'') {
        let inner = &s[1..s.len() - 1];
        if !inner.contains('\'') || inner.contains("''") {
            return inner.replace("''", "'");
        }
    }
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        let inner = &s[1..s.len() - 1];
        let mut has_unescaped_quote = false;
        let mut prev_backslash = false;
        for ch in inner.chars() {
            if ch == '"' && !prev_backslash {
                has_unescaped_quote = true;
                break;
            }
            prev_backslash = ch == '\\' && !prev_backslash;
        }
        if !has_unescaped_quote {
            return inner.replace("\\\"", "\"").replace("\\\\", "\\");
        }
    }
    s.to_string()
}

/// Parses a ` ```props ` YAML-like list (or JSON array) into structured `PropEntry` records.
pub fn parse_props_block(code_str: &str) -> Vec<PropEntry> {
    let trimmed_all = code_str.trim();
    if trimmed_all.is_empty() {
        return Vec::new();
    }
    if trimmed_all.starts_with('[') {
        if let Ok(arr) = serde_json::from_str::<Vec<Value>>(trimmed_all) {
            let mut out = Vec::with_capacity(arr.len());
            for item in arr {
                let Some(obj) = item.as_object() else { continue };
                let name = obj
                    .get("name")
                    .or_else(|| obj.get("prop"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if name.is_empty() {
                    continue;
                }
                let prop_type =
                    obj.get("type").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
                let default_value = obj
                    .get("default")
                    .and_then(|v| v.as_str().map(str::to_string).or_else(|| Some(v.to_string())))
                    .unwrap_or_default();
                let required = obj.get("required").and_then(|v| v.as_bool()).unwrap_or(false);
                let deprecated = obj.get("deprecated").and_then(|v| v.as_bool()).unwrap_or(false);
                let description = obj
                    .get("description")
                    .or_else(|| obj.get("desc"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                out.push(PropEntry {
                    name,
                    prop_type,
                    default_value,
                    required,
                    deprecated,
                    description,
                });
            }
            return out;
        }
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum DescBlockMode {
        None,
        Folded,
        Literal,
    }

    let mut entries: Vec<PropEntry> = Vec::new();
    let mut current: Option<PropEntry> = None;
    let mut desc_mode = DescBlockMode::None;
    let mut item_indent: Option<usize> = None;
    let mut desc_indent: Option<usize> = None;

    let apply_kv = |entry: &mut PropEntry,
                    key: &str,
                    val: &str,
                    mode: &mut DescBlockMode,
                    d_indent: &mut Option<usize>|
     -> bool {
        let k = key.trim().to_ascii_lowercase();
        match k.as_str() {
            "name" | "prop" | "property" => {
                entry.name = unquote_prop_scalar(val);
                *mode = DescBlockMode::None;
                *d_indent = None;
                true
            }
            "type" | "signature" => {
                entry.prop_type = unquote_prop_scalar(val);
                *mode = DescBlockMode::None;
                *d_indent = None;
                true
            }
            "default" | "default_value" | "defaultvalue" => {
                entry.default_value = unquote_prop_scalar(val);
                *mode = DescBlockMode::None;
                *d_indent = None;
                true
            }
            "required" => {
                let v = unquote_prop_scalar(val).to_ascii_lowercase();
                entry.required = matches!(v.as_str(), "true" | "yes" | "1");
                *mode = DescBlockMode::None;
                *d_indent = None;
                true
            }
            "optional" => {
                let v = unquote_prop_scalar(val).to_ascii_lowercase();
                entry.required = !matches!(v.as_str(), "true" | "yes" | "1");
                *mode = DescBlockMode::None;
                *d_indent = None;
                true
            }
            "deprecated" => {
                let v = unquote_prop_scalar(val).to_ascii_lowercase();
                entry.deprecated = matches!(v.as_str(), "true" | "yes" | "1");
                *mode = DescBlockMode::None;
                *d_indent = None;
                true
            }
            "description" | "desc" | "summary" => {
                let raw_v = val.trim();
                *d_indent = None;
                if matches!(raw_v, "|" | "|-") {
                    entry.description.clear();
                    *mode = DescBlockMode::Literal;
                } else if matches!(raw_v, ">" | ">-" | "") {
                    entry.description.clear();
                    *mode = DescBlockMode::Folded;
                } else {
                    entry.description = unquote_prop_scalar(raw_v);
                    *mode = DescBlockMode::Folded;
                }
                true
            }
            _ => false,
        }
    };

    for line in code_str.lines() {
        let trimmed = line.trim();
        let line_indent = line.len().saturating_sub(line.trim_start().len());
        if trimmed.is_empty() {
            if let Some(ref mut entry) = current {
                if !entry.description.is_empty() {
                    match desc_mode {
                        DescBlockMode::Literal => entry.description.push('\n'),
                        DescBlockMode::Folded => {
                            if !entry.description.ends_with("\n\n") {
                                entry.description.push_str("\n\n");
                            }
                        }
                        DescBlockMode::None => {}
                    }
                }
            }
            continue;
        }
        if trimmed.starts_with('#')
            && (desc_mode == DescBlockMode::None || line_indent <= item_indent.unwrap_or(0) + 2)
        {
            continue;
        }
        let is_top_level_dash = item_indent.map_or(true, |base| line_indent <= base);
        if is_top_level_dash {
            if let Some(after_dash) =
                trimmed.strip_prefix("- ").or_else(|| (trimmed == "-").then_some(""))
            {
                item_indent = Some(line_indent);
                if let Some(mut prev) = current.take() {
                    prev.description = prev.description.trim().to_string();
                    if !prev.name.is_empty() {
                        entries.push(prev);
                    }
                }
                let mut next = PropEntry::default();
                desc_mode = DescBlockMode::None;
                desc_indent = None;
                if let Some((k, v)) = after_dash.split_once(':') {
                    let _ = apply_kv(&mut next, k, v, &mut desc_mode, &mut desc_indent);
                } else if !after_dash.trim().is_empty() {
                    next.name = unquote_prop_scalar(after_dash);
                }
                current = Some(next);
                continue;
            }
        }

        if let Some(ref mut entry) = current {
            let is_field_indent = item_indent.map_or(true, |base| line_indent <= base + 2);
            if is_field_indent {
                if let Some((k, v)) = trimmed.split_once(':') {
                    if !k.contains(char::is_whitespace)
                        && apply_kv(entry, k, v, &mut desc_mode, &mut desc_indent)
                    {
                        continue;
                    }
                }
            }
            if desc_mode != DescBlockMode::None {
                let base_desc_indent = *desc_indent.get_or_insert(line_indent);
                match desc_mode {
                    DescBlockMode::Literal => {
                        if !entry.description.is_empty() && !entry.description.ends_with('\n') {
                            entry.description.push('\n');
                        }
                        let stripped = if line.len() >= base_desc_indent
                            && line[..base_desc_indent].chars().all(|c| c == ' ')
                        {
                            &line[base_desc_indent..]
                        } else {
                            trimmed
                        };
                        entry.description.push_str(stripped.trim_end());
                    }
                    DescBlockMode::Folded => {
                        if !entry.description.is_empty() && !entry.description.ends_with('\n') {
                            entry.description.push(' ');
                        }
                        entry.description.push_str(trimmed);
                    }
                    DescBlockMode::None => {}
                }
            }
        }
    }

    if let Some(mut last) = current.take() {
        last.description = last.description.trim().to_string();
        if !last.name.is_empty() {
            entries.push(last);
        }
    }
    entries
}

fn reassign_node_ids_mut(
    node: &mut layout_rust_proto::UINodeMut<'_>,
    node_id_seq: &mut NodeIdSeq<'_>,
) {
    next_md_id(node_id_seq, |id| {
        node.set_id(id);
    });
    let len = node.children().len();
    for i in 0..len {
        if let Some(mut child) = node.children_mut().get_mut(i) {
            reassign_node_ids_mut(&mut child, node_id_seq);
        }
    }
}

pub(super) fn init_prop_rows(
    container: &mut UINodeMut<'_>,
    entries: &[PropEntry],
    base_mount: &str,
    node_id_seq: &mut NodeIdSeq<'_>,
) {
    let mut box_children = container.children_mut();
    let total = entries.len();
    for (idx, prop) in entries.iter().enumerate() {
        let mut row = box_children.push_default();
        next_md_id(node_id_seq, |id| {
            init_node(&mut row, id, NodeType::Stack, &["ae-doc-prop-row"]);
        });
        {
            let mut ls = row.layout_style_mut();
            ls.set_direction(layout_rust_proto::StackDirection::Vertical);
            ls.set_gap(dp(6.0));
            set_insets(&mut ls.padding_mut(), SPACE_MD, SPACE_LG, SPACE_MD, SPACE_LG);
            if idx + 1 < total {
                set_rule(&mut ls.border_sides_mut().bottom_mut(), 1.0, TOKEN_OUTLINE);
            }
        }

        let mut row_children = row.children_mut();
        {
            let mut header_row = row_children.push_default();
            next_md_id(node_id_seq, |id| {
                init_node(&mut header_row, id, NodeType::Stack, &["ae-doc-prop-header"]);
            });
            {
                let mut hdr_ls = header_row.layout_style_mut();
                hdr_ls.set_direction(layout_rust_proto::StackDirection::Horizontal);
                hdr_ls.set_layout_direction(LayoutDirection::Ltr);
                hdr_ls.set_justify_content(layout_rust_proto::CssJustifyContent::SpaceBetween);
                hdr_ls.set_align_items(layout_rust_proto::CssAlign::Center);
                hdr_ls.set_gap(dp(SPACE_SM));
            }

            let mut hdr_children = header_row.children_mut();
            {
                let mut left_cluster = hdr_children.push_default();
                next_md_id(node_id_seq, |id| {
                    init_node(&mut left_cluster, id, NodeType::Stack, &["ae-doc-prop-meta"]);
                });
                {
                    let mut left_ls = left_cluster.layout_style_mut();
                    left_ls.set_direction(layout_rust_proto::StackDirection::Horizontal);
                    left_ls.set_layout_direction(LayoutDirection::Ltr);
                    left_ls.set_align_items(layout_rust_proto::CssAlign::Center);
                    left_ls.set_gap(dp(SPACE_SM));
                }

                let mut left_children = left_cluster.children_mut();
                {
                    let mut name_node = left_children.push_default();
                    next_md_id(node_id_seq, |id| {
                        init_semantic_text_node(
                            &mut name_node,
                            id,
                            &prop.name,
                            SemanticTag::Code,
                            &["ae-doc-prop-name"],
                        );
                    });
                    let mut name_ls = name_node.layout_style_mut();
                    name_ls.set_layout_direction(LayoutDirection::Ltr);
                    name_ls.text_style_mut().set_font_family("monospace");
                    name_ls.text_style_mut().set_font_size(dp(12.5));
                    name_ls.text_style_mut().set_font_weight(600);
                    set_insets(&mut name_ls.padding_mut(), 2.0, 6.0, 2.0, 6.0);
                    set_radius_all(&mut name_ls.radius_mut(), SPACE_XS);
                    name_ls.background_color_mut().set_token_key(TOKEN_SURFACE_VARIANT);
                }

                if prop.required {
                    let mut req_badge = left_children.push_default();
                    next_md_id(node_id_seq, |id| {
                        init_text_node(
                            &mut req_badge,
                            id,
                            "required",
                            &[
                                "ae-badge",
                                "ae-badge-warning",
                                "ae-badge-sm",
                                "ae-doc-prop-required",
                            ],
                        );
                    });
                }

                if prop.deprecated {
                    let mut dep_badge = left_children.push_default();
                    next_md_id(node_id_seq, |id| {
                        init_text_node(
                            &mut dep_badge,
                            id,
                            "deprecated",
                            &[
                                "ae-badge",
                                "ae-badge-error",
                                "ae-badge-sm",
                                "ae-doc-prop-deprecated",
                            ],
                        );
                    });
                }

                if !prop.prop_type.is_empty() {
                    let mut type_node = left_children.push_default();
                    next_md_id(node_id_seq, |id| {
                        init_semantic_text_node(
                            &mut type_node,
                            id,
                            &prop.prop_type,
                            SemanticTag::Code,
                            &["ae-doc-prop-type", "ae-tok-type"],
                        );
                    });
                    populate_syntax_highlight_runs(&mut type_node, "tsx", &prop.prop_type);
                    let mut type_ls = type_node.layout_style_mut();
                    type_ls.set_layout_direction(LayoutDirection::Ltr);
                    type_ls.text_style_mut().set_font_family("monospace");
                    type_ls.text_style_mut().set_font_size(dp(12.5));
                    type_ls.text_style_mut().color_mut().set_token_key("color-info");
                }
            }

            if !prop.default_value.is_empty() {
                let mut def_node = hdr_children.push_default();
                let def_label = format!("default: {}", prop.default_value);
                next_md_id(node_id_seq, |id| {
                    init_semantic_text_node(
                        &mut def_node,
                        id,
                        &def_label,
                        SemanticTag::Code,
                        &["ae-doc-prop-default"],
                    );
                });
                let mut def_ls = def_node.layout_style_mut();
                def_ls.set_layout_direction(LayoutDirection::Ltr);
                def_ls.text_style_mut().set_font_family("monospace");
                def_ls.text_style_mut().set_font_size(dp(12.0));
                def_ls.text_style_mut().color_mut().set_token_key("color-text-muted");
            }
        }

        if !prop.description.is_empty() {
            let desc_nodes = convert_markdown_to_uinodes(&prop.description, base_mount);
            for mut d_node in desc_nodes {
                {
                    let mut d_mut = d_node.as_mut();
                    d_mut.class_selectors_mut().push("ae-doc-prop-desc");
                    let mut d_ls = d_mut.layout_style_mut();
                    d_ls.text_style_mut().set_font_size(dp(13.5));
                    d_ls.text_style_mut().set_line_height(dp(20.0));
                    d_ls.text_style_mut().color_mut().set_token_key("color-text-muted");
                    reassign_node_ids_mut(&mut d_mut, node_id_seq);
                }
                row_children.push(d_node);
            }
        }
    }
}

/// Lowers a ` ```props ` block into a structured 2-line-per-prop API reference card.
pub(super) fn init_props_card(
    props_box: &mut UINodeMut<'_>,
    fence: &FenceInfo,
    code_str: &str,
    base_mount: &str,
    node_id_seq: &mut NodeIdSeq<'_>,
) {
    let entries = parse_props_block(code_str);
    next_md_id(node_id_seq, |id| {
        init_semantic_node(
            props_box,
            id,
            NodeType::Stack,
            SemanticTag::Section,
            &["ae-doc-props-table"],
        );
    });
    props_box.set_tracking_type("PropTable");
    {
        let mut ls = props_box.layout_style_mut();
        ls.set_direction(layout_rust_proto::StackDirection::Vertical);
        set_code_card_surface_style(&mut ls);
    }

    if let Some(ref title) = fence.title {
        let mut box_children = props_box.children_mut();
        let mut header = box_children.push_default();
        next_md_id(node_id_seq, |id| {
            init_node(&mut header, id, NodeType::Stack, &["ae-doc-code-header"]);
        });
        {
            let mut hdr_ls = header.layout_style_mut();
            hdr_ls.set_direction(layout_rust_proto::StackDirection::Horizontal);
            hdr_ls.set_align_items(layout_rust_proto::CssAlign::Center);
            set_code_header_style(&mut hdr_ls);
        }
        let mut hdr_children = header.children_mut();
        let mut title_node = hdr_children.push_default();
        next_md_id(node_id_seq, |id| {
            init_semantic_text_node(
                &mut title_node,
                id,
                title,
                SemanticTag::Strong,
                &["ae-code-title", "ae-form-label"],
            );
        });
        title_node.layout_style_mut().text_style_mut().set_font_weight(600);
    }

    init_prop_rows(props_box, &entries, base_mount, node_id_seq);
}
