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

//! `stateDiagram` and `stateDiagram-v2` parser and SVG compiler.

use std::collections::HashMap;

use crate::flowchart::{
    find_outside_quotes_and_brackets, is_entity_semicolon, split_node_spec_and_class,
    strip_statement_semicolon,
};
use crate::hit::HitKind;
use crate::layout::{render_layered_flowchart_svg, HitStyle, ParsedEdge};
use crate::palette::MermaidPalette;
use crate::svg_primitives::{decode_mermaid_entities, FlowchartNode, FlowchartShape, SvgSink};

fn split_top_level_semicolons(raw: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut in_quote: Option<char> = None;
    let mut depth = 0i32;
    for (idx, c) in raw.char_indices() {
        if let Some(q) = in_quote {
            if c == q {
                in_quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => in_quote = Some(c),
            '[' | '(' | '{' => depth += 1,
            ']' | ')' | '}' => depth = (depth - 1).max(0),
            ';' if depth == 0 && !is_entity_semicolon(raw, idx) => {
                let piece = raw[start..idx].trim();
                if !piece.is_empty() && !piece.starts_with("%%") {
                    out.push(piece);
                }
                start = idx + 1;
            }
            _ => {}
        }
    }
    let tail = raw[start..].trim();
    if !tail.is_empty() && !tail.starts_with("%%") {
        out.push(tail);
    }
    out
}

fn expand_state_statement(raw: &str, out: &mut Vec<String>) {
    let stmt = strip_statement_semicolon(raw);
    if stmt.is_empty() || stmt.starts_with("%%") {
        return;
    }
    if stmt.starts_with("state ") && stmt.ends_with('}') {
        if let Some(open_brace) = find_outside_quotes_and_brackets(stmt, "{") {
            if open_brace < stmt.len() - 1 {
                let header = stmt[..open_brace].trim_end();
                let body = &stmt[open_brace + 1..stmt.len() - 1];
                out.push(format!("{header} {{"));
                for inner_line in body.lines() {
                    for inner_stmt in split_top_level_semicolons(inner_line.trim()) {
                        expand_state_statement(inner_stmt, out);
                    }
                }
                out.push("}".to_string());
                return;
            }
        }
    }
    out.push(stmt.to_string());
}

fn find_state_transition_connector(haystack: &str) -> Option<(usize, usize, bool)> {
    let bytes = haystack.as_bytes();
    let mut in_quote: Option<u8> = None;
    let mut depth = 0i32;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_quote {
            if b == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if b == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        if depth == 0 {
            let tail = &bytes[i..];
            if tail.starts_with(b"-.") {
                let mut k = 2usize;
                while k < tail.len() && tail[k] == b'.' {
                    k += 1;
                }
                if k < tail.len() && tail[k] == b'-' {
                    while k < tail.len() && tail[k] == b'-' {
                        k += 1;
                    }
                    if k < tail.len() && tail[k] == b'>' {
                        return Some((i, k + 1, true));
                    }
                }
            }
            if tail.starts_with(b"--") {
                let mut k = 2usize;
                while k < tail.len() && tail[k] == b'-' {
                    k += 1;
                }
                if k < tail.len() && tail[k] == b'>' {
                    return Some((i, k + 1, false));
                }
            }
        }
        match b {
            b'"' | b'\'' => in_quote = Some(b),
            b'[' | b'(' | b'{' => depth += 1,
            b']' | b')' | b'}' => depth = (depth - 1).max(0),
            _ => {}
        }
        i += 1;
    }
    None
}

fn split_state_lines(raw: &str) -> Vec<String> {
    let normalized = raw
        .trim()
        .trim_matches('"')
        .replace("<br/>", "\n")
        .replace("<br />", "\n")
        .replace("<br>", "\n")
        .replace("\\n", "\n");
    normalized
        .split('\n')
        .map(|s| decode_mermaid_entities(s.trim()))
        .filter(|s| !s.is_empty())
        .collect()
}

/// Compiles a `stateDiagram` or `stateDiagram-v2` into `root_svg` using the topological layout
/// engine. Supports unique `[*]` start/end bullseye pseudostates, `StateA --> StateB : transition`,
/// `state "Description" as S1`, `S1 : description`, `<<choice>>`, and composite `state X { ... }`.
pub(crate) fn compile_state_diagram_into_svg<S: SvgSink>(
    root_svg: &mut S,
    prefix: &str,
    lines: &[&str],
    palette: &MermaidPalette,
) -> (f32, f32) {
    let diagram_header = lines.first().copied().unwrap_or("stateDiagram-v2");
    let mut dir_word = "TD".to_string();
    let mut nodes: Vec<FlowchartNode> = Vec::new();
    let mut node_map: HashMap<String, usize> = HashMap::new();
    let mut edges: Vec<ParsedEdge> = Vec::new();
    let mut subgraph_stack: Vec<String> = Vec::new();
    let mut subgraph_order: Vec<String> = Vec::new();
    let mut subgraph_parents: HashMap<String, Option<String>> = HashMap::new();
    let mut composite_aliases: Vec<(String, String)> = Vec::new();
    let mut fallback_items: Vec<String> = Vec::new();
    let mut start_count = 0usize;
    let mut end_count = 0usize;

    #[allow(clippy::too_many_arguments)]
    fn upsert_state_node(
        raw_id: &str,
        label_override: Option<&str>,
        shape_override: Option<FlowchartShape>,
        is_start_pseudo: bool,
        subgraph_stack: &[String],
        start_count: &mut usize,
        end_count: &mut usize,
        nodes: &mut Vec<FlowchartNode>,
        node_map: &mut HashMap<String, usize>,
    ) -> usize {
        let trimmed = raw_id.trim().trim_matches('"');
        if trimmed == "[*]" {
            let (key, pseudo_shape) = if is_start_pseudo {
                *start_count += 1;
                (format!("__state_start_{}", *start_count), FlowchartShape::StartCircle)
            } else {
                *end_count += 1;
                (format!("__state_end_{}", *end_count), FlowchartShape::EndBullseye)
            };
            let idx = nodes.len();
            nodes.push(FlowchartNode {
                id: key.clone(),
                lines: Vec::new(),
                shape: pseudo_shape,
                subgraph: subgraph_stack.last().cloned(),
                subgraph_ancestors: subgraph_stack.to_vec(),
                class_name: None,
                custom_fill: None,
                custom_stroke: None,
                custom_text_color: None,
            });
            node_map.insert(key, idx);
            return idx;
        }

        let (clean_id, inline_cls) = split_node_spec_and_class(trimmed);
        let id_str = decode_mermaid_entities(clean_id.trim().trim_matches('"'));
        if let Some(&idx) = node_map.get(&id_str) {
            if let Some(lbl) = label_override {
                let parsed = split_state_lines(lbl);
                if !parsed.is_empty() {
                    nodes[idx].lines = parsed;
                }
            }
            if let Some(sh) = shape_override {
                nodes[idx].shape = sh;
            }
            if let Some(cls) = inline_cls {
                nodes[idx].class_name = Some(cls.to_string());
            }
            if nodes[idx].subgraph.is_none() && !subgraph_stack.is_empty() {
                nodes[idx].subgraph = subgraph_stack.last().cloned();
                nodes[idx].subgraph_ancestors = subgraph_stack.to_vec();
            }
            idx
        } else {
            let idx = nodes.len();
            let parsed = split_state_lines(label_override.unwrap_or(&id_str));
            let lines_vec = if parsed.is_empty() { vec![id_str.clone()] } else { parsed };
            nodes.push(FlowchartNode {
                id: id_str.clone(),
                lines: lines_vec,
                shape: shape_override.unwrap_or(FlowchartShape::Rounded),
                subgraph: subgraph_stack.last().cloned(),
                subgraph_ancestors: subgraph_stack.to_vec(),
                class_name: inline_cls.map(|s| s.to_string()),
                custom_fill: None,
                custom_stroke: None,
                custom_text_color: None,
            });
            node_map.insert(id_str, idx);
            idx
        }
    }

    let mut expanded_lines: Vec<String> = Vec::with_capacity(lines.len());
    for &raw_line in lines.iter().skip(1) {
        expand_state_statement(raw_line, &mut expanded_lines);
    }

    for expanded in &expanded_lines {
        let line = strip_statement_semicolon(expanded);
        if line.is_empty()
            || line.starts_with("%%")
            || line.starts_with("note ")
            || line.starts_with("end note")
            || line.starts_with("hide ")
            || line.starts_with("classDef ")
            || line.starts_with("class ")
            || line.starts_with("style ")
        {
            continue;
        }
        if let Some(dir) = line.strip_prefix("direction ") {
            dir_word = dir.trim().to_ascii_uppercase();
            continue;
        }
        if line == "}" || line == "end" {
            subgraph_stack.pop();
            continue;
        }
        if line.starts_with("state ") && line.ends_with('{') {
            let inner = line[6..line.len() - 1].trim();
            let (title, alias_id) = if let Some((desc_part, id_part)) = inner.rsplit_once(" as ") {
                (
                    decode_mermaid_entities(desc_part.trim().trim_matches('"')),
                    decode_mermaid_entities(id_part.trim().trim_matches('"')),
                )
            } else {
                let clean = decode_mermaid_entities(inner.trim_matches('"'));
                let resolved_title = node_map
                    .get(&clean)
                    .and_then(|&idx| nodes[idx].lines.first())
                    .filter(|s| !s.is_empty())
                    .cloned()
                    .unwrap_or_else(|| clean.clone());
                (resolved_title, clean)
            };
            let parent = subgraph_stack.last().filter(|p| p.as_str() != title.as_str()).cloned();
            subgraph_parents.entry(title.clone()).or_insert(parent);
            composite_aliases.push((alias_id, title.clone()));
            if !subgraph_order.contains(&title) {
                subgraph_order.push(title.clone());
            }
            subgraph_stack.push(title);
            continue;
        }
        if let Some(rest) = line.strip_prefix("state ") {
            let rest_trimmed = rest.trim();
            let lower_rest = rest_trimmed.to_ascii_lowercase();
            if lower_rest.ends_with("<<choice>>")
                || lower_rest.ends_with("<<fork>>")
                || lower_rest.ends_with("<<join>>")
            {
                let id_part = rest_trimmed.split_whitespace().next().unwrap_or("state");
                let shape = if lower_rest.ends_with("<<choice>>") {
                    FlowchartShape::Diamond
                } else {
                    FlowchartShape::Rect
                };
                upsert_state_node(
                    id_part,
                    None,
                    Some(shape),
                    false,
                    &subgraph_stack,
                    &mut start_count,
                    &mut end_count,
                    &mut nodes,
                    &mut node_map,
                );
                continue;
            }
            if let Some((desc_part, id_part)) = rest_trimmed.rsplit_once(" as ") {
                upsert_state_node(
                    id_part,
                    Some(desc_part),
                    Some(FlowchartShape::Rounded),
                    false,
                    &subgraph_stack,
                    &mut start_count,
                    &mut end_count,
                    &mut nodes,
                    &mut node_map,
                );
                continue;
            }
        }

        let colon_pos = find_outside_quotes_and_brackets(line, ":");
        if let Some((pos, conn_len, dashed)) = find_state_transition_connector(line) {
            if !colon_pos.is_some_and(|c_pos| c_pos < pos) {
                let left_raw = line[..pos].trim();
                let after_conn = line[pos + conn_len..].trim();
                let (pipe_lbl, right_rest) = if let Some(after_pipe) = after_conn.strip_prefix('|')
                {
                    if let Some(end_pipe) = after_pipe.find('|') {
                        (
                            decode_mermaid_entities(
                                after_pipe[..end_pipe].trim().trim_matches('"'),
                            ),
                            after_pipe[end_pipe + 1..].trim(),
                        )
                    } else {
                        (String::new(), after_conn)
                    }
                } else {
                    (String::new(), after_conn)
                };
                let (right_raw, edge_label) = if let Some(r_colon) =
                    find_outside_quotes_and_brackets(right_rest, ":")
                {
                    (
                        right_rest[..r_colon].trim(),
                        decode_mermaid_entities(right_rest[r_colon + 1..].trim().trim_matches('"')),
                    )
                } else {
                    (right_rest.trim(), pipe_lbl)
                };

                if !left_raw.is_empty() && !right_raw.is_empty() {
                    let from_idx = upsert_state_node(
                        left_raw,
                        None,
                        None,
                        true,
                        &subgraph_stack,
                        &mut start_count,
                        &mut end_count,
                        &mut nodes,
                        &mut node_map,
                    );
                    let to_idx = upsert_state_node(
                        right_raw,
                        None,
                        None,
                        false,
                        &subgraph_stack,
                        &mut start_count,
                        &mut end_count,
                        &mut nodes,
                        &mut node_map,
                    );
                    edges.push(ParsedEdge {
                        from_idx,
                        to_idx,
                        edge_label,
                        dashed,
                        thick: false,
                        has_arrow_start: false,
                        has_arrow_end: true,
                        invisible: false,
                        custom_stroke: None,
                        custom_stroke_width: None,
                        id: None,
                    });
                    continue;
                }
            }
        }

        if let Some(c_pos) = colon_pos {
            let state_id = line[..c_pos].trim();
            let desc = &line[c_pos + 1..];
            let was_quoted =
                state_id.len() >= 2 && state_id.starts_with('"') && state_id.ends_with('"');
            let id_clean = state_id.trim_matches('"');
            let desc_lines = split_state_lines(desc);
            if !id_clean.is_empty() && (was_quoted || !id_clean.contains(char::is_whitespace)) {
                let idx = upsert_state_node(
                    id_clean,
                    None,
                    None,
                    false,
                    &subgraph_stack,
                    &mut start_count,
                    &mut end_count,
                    &mut nodes,
                    &mut node_map,
                );
                for dl in desc_lines {
                    if !nodes[idx].lines.iter().any(|l| l == &dl) {
                        nodes[idx].lines.push(dl);
                    }
                }
                continue;
            }
        }

        if !line.contains(char::is_whitespace) {
            upsert_state_node(
                line,
                None,
                None,
                false,
                &subgraph_stack,
                &mut start_count,
                &mut end_count,
                &mut nodes,
                &mut node_map,
            );
        } else {
            fallback_items.push(line.to_string());
        }
    }

    let mut remove_mask = vec![false; nodes.len()];
    for (alias_id, sg_title) in &composite_aliases {
        let children: Vec<usize> = nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.subgraph_ancestors.iter().any(|a| a == sg_title))
            .map(|(i, _)| i)
            .collect();
        if children.is_empty() {
            continue;
        }
        let first_child = children[0];
        let last_child = *children.last().unwrap();
        for (idx, n) in nodes.iter().enumerate() {
            if (n.id == *alias_id || n.id == *sg_title)
                && !n.subgraph_ancestors.iter().any(|a| a == sg_title)
            {
                remove_mask[idx] = true;
                for edge in &mut edges {
                    if edge.to_idx == idx {
                        edge.to_idx = first_child;
                    }
                    if edge.from_idx == idx {
                        edge.from_idx = last_child;
                    }
                }
            }
        }
    }
    if remove_mask.iter().any(|&r| r) {
        let mut new_indices = vec![0usize; nodes.len()];
        let mut compacted = Vec::with_capacity(nodes.len());
        for (old_idx, node) in nodes.into_iter().enumerate() {
            if !remove_mask[old_idx] {
                new_indices[old_idx] = compacted.len();
                compacted.push(node);
            }
        }
        for edge in &mut edges {
            edge.from_idx = new_indices[edge.from_idx];
            edge.to_idx = new_indices[edge.to_idx];
        }
        nodes = compacted;
    }

    render_layered_flowchart_svg(
        root_svg,
        prefix,
        diagram_header,
        &dir_word,
        &nodes,
        &edges,
        &subgraph_order,
        &subgraph_parents,
        &fallback_items,
        palette,
        &HitStyle {
            node_kind: HitKind::State,
            group_kind: HitKind::Subgraph,
            clicks: &HashMap::new(),
            group_ids: &composite_aliases,
        },
    )
}
