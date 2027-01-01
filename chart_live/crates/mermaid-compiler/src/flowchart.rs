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

//! Flowchart (`graph` / `flowchart`) parser, inline edge normalizer, and SVG compiler.

use std::collections::HashMap;

use crate::hit::{parse_click_directive, ClickDirective, CompileNote, HitKind};
use crate::layout::{render_layered_flowchart_svg, HitStyle, ParsedEdge};
use crate::palette::MermaidPalette;
use crate::svg_primitives::{decode_mermaid_entities, FlowchartNode, FlowchartShape, SvgSink};

/// Splits an inline `:::className` suffix off a node token if present.
pub(crate) fn split_node_spec_and_class(raw: &str) -> (&str, Option<&str>) {
    let trimmed = raw.trim();
    if let Some((spec_part, class_part)) = trimmed.rsplit_once(":::") {
        let cls = class_part.trim();
        if !cls.is_empty() && cls.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-') {
            return (spec_part.trim(), Some(cls));
        }
    }
    (trimmed, None)
}

/// Returns true if `spec_str` has an explicit shape delimiter (`[...]`, `(...)`, `{...}`, or
/// `id>...]`).
pub(crate) fn has_explicit_node_shape(spec_str: &str) -> bool {
    let trimmed = spec_str.trim();
    if trimmed.contains(['[', '(', '{']) {
        return true;
    }
    if let Some(gt_idx) = trimmed.find('>') {
        if gt_idx > 0
            && trimmed.ends_with(']')
            && trimmed[..gt_idx].chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-')
        {
            return true;
        }
    }
    false
}

/// Parses a Mermaid `linkStyle` property string like `stroke:#ff3,stroke-width:2px`
/// into `(stroke, stroke_width)`.
fn parse_mermaid_link_style_props(style_str: &str) -> (Option<String>, Option<f64>) {
    let mut stroke = None;
    let mut stroke_width = None;
    for part in style_str.split([',', ';']) {
        let token = part.trim();
        if let Some(val) = token.strip_prefix("stroke:") {
            let v = val.trim();
            if !v.is_empty() && !v.eq_ignore_ascii_case("none") {
                stroke = Some(v.to_string());
            }
        } else if let Some(val) = token.strip_prefix("stroke-width:") {
            let v = val.trim().trim_end_matches("px").trim();
            if let Some(w) = crate::numfmt::parse_f64(v) {
                if w > 0.0 {
                    stroke_width = Some(w);
                }
            }
        }
    }
    (stroke, stroke_width)
}

/// Parses a Mermaid `style` / `classDef` property string like `fill:#f9f,stroke:#333,color:#000`
/// into `(fill, stroke, color)`.
pub(crate) fn parse_mermaid_style_props(
    style_str: &str,
) -> (Option<String>, Option<String>, Option<String>) {
    let mut fill = None;
    let mut stroke = None;
    let mut color = None;
    for part in style_str.split([',', ';']) {
        let token = part.trim();
        if let Some(val) = token.strip_prefix("fill:") {
            let v = val.trim();
            if !v.is_empty() {
                fill = Some(v.to_string());
            }
        } else if let Some(val) = token.strip_prefix("stroke:") {
            let v = val.trim();
            if !v.is_empty() {
                stroke = Some(v.to_string());
            }
        } else if let Some(val) = token.strip_prefix("color:") {
            let v = val.trim();
            if !v.is_empty() {
                color = Some(v.to_string());
            }
        }
    }
    (fill, stroke, color)
}

/// Parses a Mermaid node token across all 12 flowchart node shapes:
/// `A[Rect]`, `B(Rounded)`, `C([Stadium])`, `D[(Cylinder)]`, `E((Circle))`, `F(((DoubleCircle)))`,
/// `G[[Subroutine]]`, `H{{Hexagon}}`, `I>Asymmetric]`, `J[/Trapezoid\]`, `K[\TrapezoidAlt/]`,
/// and `L{Diamond}` into `(node_id, Vec<label_lines>, FlowchartShape)`.
pub(crate) fn parse_mermaid_node_spec_with_shape(
    raw: &str,
) -> (String, Vec<String>, FlowchartShape) {
    let (trimmed, _) = split_node_spec_and_class(raw);
    if trimmed.is_empty() {
        return ("node".to_string(), vec!["Node".to_string()], FlowchartShape::Rect);
    }

    let open_idx = trimmed.find(['[', '(', '{']);
    let asym_idx = trimmed.find('>').filter(|&gt_idx| {
        gt_idx > 0
            && trimmed.ends_with(']')
            && open_idx.map_or(true, |o| gt_idx < o)
            && trimmed[..gt_idx].chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-')
    });

    let (id_part, label_part, shape) = if let Some(gt_idx) = asym_idx {
        let id_str = trimmed[..gt_idx].trim();
        let inner =
            trimmed[gt_idx + 1..trimmed.len() - 1].trim().trim_matches('"').trim_matches('\'');
        (
            if id_str.is_empty() { inner } else { id_str },
            if inner.is_empty() { id_str } else { inner },
            FlowchartShape::Asymmetric,
        )
    } else if let Some(idx) = open_idx {
        let id_str = trimmed[..idx].trim();
        let rest = trimmed[idx..].trim();
        let (shape, raw_inner) =
            if rest.starts_with("(((") && rest.ends_with(")))") && rest.len() >= 6 {
                (FlowchartShape::DoubleCircle, &rest[3..rest.len() - 3])
            } else if rest.starts_with("([") && rest.ends_with("])") && rest.len() >= 4 {
                (FlowchartShape::Stadium, &rest[2..rest.len() - 2])
            } else if rest.starts_with("[(") && rest.ends_with(")]") && rest.len() >= 4 {
                (FlowchartShape::Cylinder, &rest[2..rest.len() - 2])
            } else if rest.starts_with("[[") && rest.ends_with("]]") && rest.len() >= 4 {
                (FlowchartShape::Subroutine, &rest[2..rest.len() - 2])
            } else if rest.starts_with("((") && rest.ends_with("))") && rest.len() >= 4 {
                (FlowchartShape::Circle, &rest[2..rest.len() - 2])
            } else if rest.starts_with("{{") && rest.ends_with("}}") && rest.len() >= 4 {
                (FlowchartShape::Hexagon, &rest[2..rest.len() - 2])
            } else if rest.starts_with("[/") && rest.ends_with("\\]") && rest.len() >= 4 {
                (FlowchartShape::Trapezoid, &rest[2..rest.len() - 2])
            } else if rest.starts_with("[\\") && rest.ends_with("/]") && rest.len() >= 4 {
                (FlowchartShape::TrapezoidAlt, &rest[2..rest.len() - 2])
            } else if rest.starts_with('{') && rest.ends_with('}') && rest.len() >= 2 {
                (FlowchartShape::Diamond, &rest[1..rest.len() - 1])
            } else if rest.starts_with('(') && rest.ends_with(')') && rest.len() >= 2 {
                (FlowchartShape::Rounded, &rest[1..rest.len() - 1])
            } else if rest.starts_with('[') && rest.ends_with(']') && rest.len() >= 2 {
                (FlowchartShape::Rect, &rest[1..rest.len() - 1])
            } else {
                (
                    FlowchartShape::Rect,
                    rest.trim_start_matches(['[', '(', '{']).trim_end_matches([']', ')', '}']),
                )
            };
        let inner = raw_inner.trim().trim_matches('"').trim_matches('\'');
        (
            if id_str.is_empty() { inner } else { id_str },
            if inner.is_empty() { id_str } else { inner },
            shape,
        )
    } else {
        let clean = trimmed.trim_matches('"').trim_matches('\'');
        (clean, clean, FlowchartShape::Rect)
    };

    let normalized_breaks = label_part
        .replace("<br/>", "\n")
        .replace("<br />", "\n")
        .replace("<br>", "\n")
        .replace("\\n", "\n");
    let lines: Vec<String> = normalized_breaks
        .split('\n')
        .map(|s| decode_mermaid_entities(s.trim()))
        .filter(|s| !s.is_empty())
        .collect();

    let final_lines = if lines.is_empty() { vec![decode_mermaid_entities(id_part)] } else { lines };
    (id_part.to_string(), final_lines, shape)
}

/// Parses a `subgraph` header (`subgraph ID["Title"]`, `subgraph "Title"`, or
/// `subgraph Unquoted Title (with parens)`) into `(alias_id, display_title)`.
fn parse_subgraph_header(raw: &str) -> (String, String) {
    let trimmed = raw.trim();
    if let Some(open_br) = trimmed.find('[') {
        let prefix = trimmed[..open_br].trim();
        if !prefix.is_empty()
            && !prefix.contains(char::is_whitespace)
            && !prefix.starts_with('"')
            && trimmed.ends_with(']')
        {
            let inner =
                trimmed[open_br + 1..trimmed.len() - 1].trim().trim_matches('"').trim_matches('\'');
            let title = decode_mermaid_entities(if inner.is_empty() { prefix } else { inner });
            return (prefix.to_string(), title);
        }
    }
    let clean = decode_mermaid_entities(trimmed.trim_matches('"').trim_matches('\'').trim());
    (clean.clone(), clean)
}

/// Finds the first byte index of `needle` in `haystack` that lies outside quotes (`"..."` /
/// `'...'`) and outside node bracket/parenthesis/brace delimiters (`[...]`, `(...)`, `{...}`).
pub(crate) fn find_outside_quotes_and_brackets(haystack: &str, needle: &str) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    let bytes = haystack.as_bytes();
    let n_bytes = needle.as_bytes();
    let mut in_quote: Option<u8> = None;
    let mut depth = 0i32;
    let mut i = 0;
    while i + n_bytes.len() <= bytes.len() {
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
        if depth == 0 && &bytes[i..i + n_bytes.len()] == n_bytes {
            return Some(i);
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

/// Scans `haystack` left-to-right outside quotes and node shape brackets for the earliest Mermaid
/// flowchart edge connector (including extended-stem arrows such as `--->`, `---->`, `===>`,
/// `-..->`, `<--->`, `<===>`), returning `(byte_pos, matched_byte_len, canonical_connector)`.
pub(crate) fn find_earliest_flowchart_connector(
    haystack: &str,
) -> Option<(usize, usize, &'static str)> {
    let bytes = haystack.as_bytes();
    let mut in_quote: Option<u8> = None;
    let mut depth = 0i32;
    let mut i = 0;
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
            // 1. Dotted connectors: `<-.->`, `<-..->`, `-.->`, `-..->`, `-.-`, `-..-`
            if tail.starts_with(b"<-.") || tail.starts_with(b"-.") {
                let has_start = tail.starts_with(b"<-.");
                let mut k = if has_start { 3 } else { 2 };
                while k < tail.len() && tail[k] == b'.' {
                    k += 1;
                }
                if k < tail.len() && tail[k] == b'-' {
                    while k < tail.len() && tail[k] == b'-' {
                        k += 1;
                    }
                    if k < tail.len() && tail[k] == b'>' {
                        if tail.get(k + 1) == Some(&b'>') {
                            while k < tail.len() && tail[k] == b'>' {
                                k += 1;
                            }
                            i += k;
                            continue;
                        }
                        let canon = if has_start { "<-.->" } else { "-.->" };
                        return Some((i, k + 1, canon));
                    } else if !has_start {
                        return Some((i, k, "-.-"));
                    }
                }
            }
            // 2. Solid/bidirectional dash connectors: `<-->`, `<--->`, `-->`, `--->`, `---`, `----`
            if tail.starts_with(b"<--") || tail.starts_with(b"--") {
                let has_start = tail.starts_with(b"<--");
                let mut k = if has_start { 3 } else { 2 };
                while k < tail.len() && tail[k] == b'-' {
                    k += 1;
                }
                let dash_count = if has_start { k - 1 } else { k };
                if k < tail.len() && tail[k] == b'>' {
                    if tail.get(k + 1) == Some(&b'>') {
                        while k < tail.len() && tail[k] == b'>' {
                            k += 1;
                        }
                        i += k;
                        continue;
                    }
                    let canon = if has_start { "<-->" } else { "-->" };
                    return Some((i, k + 1, canon));
                } else if !has_start && dash_count >= 3 {
                    return Some((i, k, "---"));
                }
            }
            // 3. Thick connectors: `<==>`, `<===>`, `==>`, `===>`, `===`, `====`
            if tail.starts_with(b"<==") || tail.starts_with(b"==") {
                let has_start = tail.starts_with(b"<==");
                let mut k = if has_start { 3 } else { 2 };
                while k < tail.len() && tail[k] == b'=' {
                    k += 1;
                }
                let eq_count = if has_start { k - 1 } else { k };
                if k < tail.len() && tail[k] == b'>' {
                    if tail.get(k + 1) == Some(&b'>') {
                        while k < tail.len() && tail[k] == b'>' {
                            k += 1;
                        }
                        i += k;
                        continue;
                    }
                    let canon = if has_start { "<==>" } else { "==>" };
                    return Some((i, k + 1, canon));
                } else if !has_start && eq_count >= 3 {
                    return Some((i, k, "==="));
                }
            }
            // 4. Invisible layout connectors: `~~~`, `~~~~`
            if tail.starts_with(b"~~~") {
                let mut k = 3;
                while k < tail.len() && tail[k] == b'~' {
                    k += 1;
                }
                return Some((i, k, "~~~"));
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

/// Returns `true` if the `;` at `semi_byte_idx` in `s` terminates an HTML/XML or Mermaid
/// character entity (such as `&amp;`, `&#39;`, `#quot;`, or `#59;`) rather than a statement.
pub(crate) fn is_entity_semicolon(s: &str, semi_byte_idx: usize) -> bool {
    let before = &s.as_bytes()[..semi_byte_idx];
    let mut k = before.len();
    while k > 0 && before[k - 1].is_ascii_alphanumeric() {
        k -= 1;
    }
    if k == before.len() || before.len() - k > 10 {
        return false;
    }
    if k > 0 && before[k - 1] == b'#' {
        return true;
    }
    k > 0 && before[k - 1] == b'&'
}

/// Strips trailing statement-separator `;` characters without stripping the closing `;` of a
/// trailing character entity.
pub(crate) fn strip_statement_semicolon(s: &str) -> &str {
    let mut cur = s.trim();
    while cur.ends_with(';') && !is_entity_semicolon(cur, cur.len() - 1) {
        cur = cur[..cur.len() - 1].trim_end();
    }
    cur
}

/// Returns `true` if the `&` at `amp_byte_idx` in `s` starts an HTML/XML character entity
/// (such as `&amp;` or `&#39;`) rather than a Mermaid multi-node `&` operator.
fn is_entity_ampersand(s: &str, amp_byte_idx: usize) -> bool {
    let after = &s.as_bytes()[amp_byte_idx + 1..];
    let rest = if after.first() == Some(&b'#') { &after[1..] } else { after };
    let mut k = 0;
    while k < rest.len() && k <= 10 && rest[k].is_ascii_alphanumeric() {
        k += 1;
    }
    k > 0 && k < rest.len() && rest[k] == b';'
}

/// Splits raw Mermaid source into logical statements by newline and top-level `;` (ignoring `;`
/// inside quotes, brackets/braces, or character entities).
pub(crate) fn split_mermaid_statements(code: &str) -> Vec<&str> {
    let mut out = Vec::new();
    for raw_line in code.lines() {
        let trimmed_line = raw_line.trim();
        if trimmed_line.is_empty() || trimmed_line.starts_with("%%") {
            continue;
        }
        let mut start = 0;
        let mut in_quote: Option<char> = None;
        let mut depth = 0i32;
        for (idx, c) in trimmed_line.char_indices() {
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
                ';' if depth == 0 && !is_entity_semicolon(trimmed_line, idx) => {
                    let stmt = trimmed_line[start..idx].trim();
                    if !stmt.is_empty() && !stmt.starts_with("%%") {
                        out.push(stmt);
                    }
                    start = idx + 1;
                }
                _ => {}
            }
        }
        let tail = trimmed_line[start..].trim();
        if !tail.is_empty() && !tail.starts_with("%%") {
            out.push(tail);
        }
    }
    out
}

/// Splits a node list expression like `A & B[Label]` on top-level `&` outside brackets/quotes.
pub(crate) fn split_ampersand_nodes(raw: &str) -> Vec<&str> {
    if !raw.contains('&') {
        return vec![raw.trim()];
    }
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut in_quote: Option<char> = None;
    let mut start = 0;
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
            '&' if depth == 0 && !is_entity_ampersand(raw, idx) => {
                let slice = raw[start..idx].trim();
                if !slice.is_empty() {
                    parts.push(slice);
                }
                start = idx + 1;
            }
            _ => {}
        }
    }
    let tail = raw[start..].trim();
    if !tail.is_empty() {
        parts.push(tail);
    }
    if parts.is_empty() {
        vec![raw.trim()]
    } else {
        parts
    }
}

fn upsert_flowchart_node(
    raw: &str,
    subgraph_stack: &[String],
    nodes: &mut Vec<FlowchartNode>,
    node_map: &mut HashMap<String, usize>,
) -> usize {
    let (spec_str, inline_class) = split_node_spec_and_class(raw);
    let has_explicit_spec = has_explicit_node_shape(spec_str);
    let (id, parsed_lines, shape) = parse_mermaid_node_spec_with_shape(spec_str);
    if let Some(&idx) = node_map.get(&id) {
        if has_explicit_spec {
            nodes[idx].lines = parsed_lines;
            nodes[idx].shape = shape;
        }
        if nodes[idx].subgraph.is_none() && !subgraph_stack.is_empty() {
            nodes[idx].subgraph = subgraph_stack.last().cloned();
            nodes[idx].subgraph_ancestors = subgraph_stack.to_vec();
        }
        if let Some(cls) = inline_class {
            nodes[idx].class_name = Some(cls.to_string());
        }
        idx
    } else {
        let idx = nodes.len();
        nodes.push(FlowchartNode {
            id: id.clone(),
            lines: parsed_lines,
            shape,
            subgraph: subgraph_stack.last().cloned(),
            subgraph_ancestors: subgraph_stack.to_vec(),
            class_name: inline_class.map(|s| s.to_string()),
            custom_fill: None,
            custom_stroke: None,
            custom_text_color: None,
        });
        node_map.insert(id, idx);
        idx
    }
}

/// Splits the text before a connector (`A e1@`) into the node part (`A`) and the edge id
/// Mermaid 11 lets authors give the edge (`e1` in `A e1@--> B`).
fn split_edge_id(left: &str) -> (&str, Option<&str>) {
    let Some(body) = left.trim_end().strip_suffix('@') else {
        return (left, None);
    };
    let start = body.rfind(char::is_whitespace).map_or(0, |i| i + 1);
    let (node, id) = (body[..start].trim_end(), &body[start..]);
    if node.is_empty()
        || id.is_empty()
        || !id.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-')
    {
        return (left, None);
    }
    (node, Some(id))
}

/// Whether `line` is Mermaid 11 edge metadata (`e1@{ animate: true }`) for an edge in `edges`.
fn is_edge_metadata(line: &str, edges: &[ParsedEdge]) -> bool {
    line.split_once("@{").is_some_and(|(id, _)| {
        let id = id.trim();
        !id.is_empty() && edges.iter().any(|e| e.id.as_deref() == Some(id))
    })
}

/// Splits a Mermaid statement line on edge operators (`-->`, `-.->`, `==>`, `---`, `-.-`, `===`,
/// `~~~`, `<-->`, `<-.->`, `<==>`, and inline-label forms), supporting chained edges
/// (`A --> B --> C`) and `&` multi-node fan-out/fan-in (`A & B --> C`).
fn parse_flowchart_edges_in_line(
    line: &str,
    subgraph_stack: &[String],
    nodes: &mut Vec<FlowchartNode>,
    node_map: &mut HashMap<String, usize>,
    edges: &mut Vec<ParsedEdge>,
) -> bool {
    let trimmed = strip_statement_semicolon(line);
    if trimmed.is_empty()
        || trimmed.starts_with("%%")
        || trimmed.starts_with("style ")
        || trimmed.starts_with("classDef ")
        || trimmed.starts_with("class ")
        || trimmed.starts_with("click ")
        || trimmed.starts_with("linkStyle ")
        || trimmed.starts_with("direction ")
    {
        return true;
    }

    let normalized = normalize_inline_edge_labels(trimmed);

    let mut segments: Vec<(String, Option<(&str, String)>)> = Vec::new();
    let mut rest = normalized.as_str();

    loop {
        if let Some((pos, conn_len, conn)) = find_earliest_flowchart_connector(rest) {
            let left = rest[..pos].trim().to_string();
            let after_conn = rest[pos + conn_len..].trim_start();
            let (edge_lbl, remaining) = if let Some(after_pipe) = after_conn.strip_prefix('|') {
                if let Some(end_pipe) = after_pipe.find('|') {
                    (
                        decode_mermaid_entities(after_pipe[..end_pipe].trim().trim_matches('"')),
                        after_pipe[end_pipe + 1..].trim_start(),
                    )
                } else {
                    (String::new(), after_conn)
                }
            } else {
                (String::new(), after_conn)
            };
            segments.push((left, Some((conn, edge_lbl))));
            rest = remaining;
        } else {
            segments.push((rest.trim().to_string(), None));
            break;
        }
    }

    if segments.len() < 2 {
        // Edge styling and animation are drawn as plain edges.
        if is_edge_metadata(trimmed, edges) {
            return true;
        }
        if has_explicit_node_shape(trimmed)
            || trimmed.contains(":::")
            || (!trimmed.contains(char::is_whitespace)
                && trimmed.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-'))
        {
            upsert_flowchart_node(trimmed, subgraph_stack, nodes, node_map);
            return true;
        }
        return false;
    }

    // Reject dangling/incomplete edges such as `A -->` or `--> B` so they
    // emit `ML103` instead of synthesizing a placeholder `"Node"`.
    if segments.iter().any(|(s, _)| s.trim().is_empty()) {
        return false;
    }

    for i in 0..(segments.len() - 1) {
        let (ref left_raw, ref conn_info) = segments[i];
        let (ref right_raw, _) = segments[i + 1];
        let (conn, edge_label) =
            conn_info.as_ref().map(|(c, l)| (*c, l.clone())).unwrap_or(("-->", String::new()));

        let invisible = conn == "~~~";
        let dashed = conn.contains('.');
        let thick = conn.contains('=');
        let has_arrow_start = !invisible && conn.starts_with('<');
        let has_arrow_end = !invisible && conn.ends_with('>');

        let (left_raw, edge_id) = split_edge_id(left_raw);
        let left_specs = split_ampersand_nodes(left_raw);
        // `B e2@` in `A --> B e2@--> C`: the id belongs to the next edge.
        let (right_raw, _) = split_edge_id(right_raw);
        let right_specs = split_ampersand_nodes(right_raw);

        let mut from_indices = Vec::with_capacity(left_specs.len());
        for spec in left_specs {
            from_indices.push(upsert_flowchart_node(spec, subgraph_stack, nodes, node_map));
        }
        let mut to_indices = Vec::with_capacity(right_specs.len());
        for spec in right_specs {
            to_indices.push(upsert_flowchart_node(spec, subgraph_stack, nodes, node_map));
        }

        let mut edge_id = edge_id;
        for &from_idx in &from_indices {
            for &to_idx in &to_indices {
                edges.push(ParsedEdge {
                    from_idx,
                    to_idx,
                    edge_label: edge_label.clone(),
                    dashed,
                    thick,
                    has_arrow_start,
                    has_arrow_end,
                    invisible,
                    custom_stroke: None,
                    custom_stroke_width: None,
                    // An id names one edge: with `A & B e1@--> C`, the first.
                    id: edge_id.take().map(str::to_string),
                });
            }
        }
    }

    true
}

fn find_inline_edge_close(
    after_open: &str,
    stem_kind: u8,
    bidir: bool,
) -> Option<(usize, usize, &'static str)> {
    let bytes = after_open.as_bytes();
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
        if depth == 0 && b == b' ' {
            let tail = &bytes[i + 1..];
            match stem_kind {
                b'-' => {
                    if tail.starts_with(b"--") {
                        let mut k = 2usize;
                        while k < tail.len() && tail[k] == b'-' {
                            k += 1;
                        }
                        if k < tail.len() && tail[k] == b'>' {
                            let canon = if bidir { "<-->" } else { "-->" };
                            return Some((i, 1 + k + 1, canon));
                        } else if !bidir && k >= 3 {
                            return Some((i, 1 + k, "---"));
                        }
                    }
                }
                b'.' => {
                    let prefix_len = if tail.starts_with(b"-.") {
                        2usize
                    } else if tail.starts_with(b".") {
                        1usize
                    } else {
                        0usize
                    };
                    if prefix_len > 0 {
                        let mut k = prefix_len;
                        while k < tail.len() && tail[k] == b'.' {
                            k += 1;
                        }
                        if k < tail.len() && tail[k] == b'-' {
                            while k < tail.len() && tail[k] == b'-' {
                                k += 1;
                            }
                            if k < tail.len() && tail[k] == b'>' {
                                let canon = if bidir { "<-.->" } else { "-.->" };
                                return Some((i, 1 + k + 1, canon));
                            } else if !bidir && prefix_len == 2 {
                                return Some((i, 1 + k, "-.-"));
                            }
                        }
                    }
                }
                b'=' => {
                    if tail.starts_with(b"==") {
                        let mut k = 2usize;
                        while k < tail.len() && tail[k] == b'=' {
                            k += 1;
                        }
                        if k < tail.len() && tail[k] == b'>' {
                            let canon = if bidir { "<==>" } else { "==>" };
                            return Some((i, 1 + k + 1, canon));
                        } else if !bidir && k >= 3 {
                            return Some((i, 1 + k, "==="));
                        }
                    }
                }
                _ => {}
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

fn normalize_inline_edge_labels(line: &str) -> String {
    const OPEN_PATTERNS: &[(&str, u8, bool)] = &[
        ("<-- ", b'-', true),
        ("-- ", b'-', false),
        ("<-. ", b'.', true),
        ("-. ", b'.', false),
        ("<== ", b'=', true),
        ("== ", b'=', false),
    ];

    let mut current = line.to_string();
    loop {
        let mut replaced = false;
        for &(open_pat, stem_kind, bidir) in OPEN_PATTERNS {
            if let Some(start_idx) = find_outside_quotes_and_brackets(&current, open_pat) {
                let after_open = start_idx + open_pat.len();
                if let Some((end_rel, close_len, canonical_op)) =
                    find_inline_edge_close(&current[after_open..], stem_kind, bidir)
                {
                    let label =
                        current[after_open..after_open + end_rel].trim().replace('|', "&#124;");
                    let before = &current[..start_idx];
                    let after = &current[after_open + end_rel + close_len..];
                    current = format!("{before}{canonical_op}|{label}|{after}");
                    replaced = true;
                    break;
                }
            }
        }
        if !replaced {
            break;
        }
    }
    current
}

/// Compiles a `graph` / `flowchart` diagram into `root_svg`.
pub(crate) fn compile_flowchart_into_svg<S: SvgSink>(
    root_svg: &mut S,
    prefix: &str,
    diagram_header: &str,
    initial_dir_word: &str,
    lines: &[&str],
    palette: &MermaidPalette,
) -> (f32, f32) {
    let mut dir_word = initial_dir_word.to_string();
    let mut nodes: Vec<FlowchartNode> = Vec::new();
    let mut node_map: HashMap<String, usize> = HashMap::new();
    let mut edges: Vec<ParsedEdge> = Vec::new();
    let mut subgraph_stack: Vec<String> = Vec::new();
    let mut subgraph_order: Vec<String> = Vec::new();
    let mut subgraph_aliases: Vec<(String, String)> = Vec::new();
    let mut fallback_items: Vec<String> = Vec::new();
    let mut class_defs: HashMap<String, (Option<String>, Option<String>, Option<String>)> =
        HashMap::new();
    let mut node_styles: HashMap<String, (Option<String>, Option<String>, Option<String>)> =
        HashMap::new();
    let mut node_classes: HashMap<String, String> = HashMap::new();
    let mut default_link_style: (Option<String>, Option<f64>) = (None, None);
    let mut indexed_link_styles: Vec<(usize, (Option<String>, Option<f64>))> = Vec::new();
    let mut subgraph_parents: HashMap<String, Option<String>> = HashMap::new();
    let mut clicks: HashMap<String, ClickDirective> = HashMap::new();

    for &raw_line in lines.iter().skip(1) {
        let line = strip_statement_semicolon(raw_line);
        if let Some(rest) = line.strip_prefix("click ") {
            if let Some(click) = parse_click_directive(rest) {
                if click.has_link {
                    root_svg.record_note(CompileNote::DroppedLink { id: &click.id });
                }
                clicks.insert(click.id.clone(), click);
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("subgraph ") {
            let (alias_id, title) = parse_subgraph_header(rest);
            let parent = subgraph_stack.last().filter(|p| p.as_str() != title.as_str()).cloned();
            subgraph_parents.entry(title.clone()).or_insert(parent);
            subgraph_aliases.push((alias_id, title.clone()));
            if !subgraph_order.contains(&title) {
                subgraph_order.push(title.clone());
            }
            subgraph_stack.push(title);
            continue;
        }
        if line == "end" {
            subgraph_stack.pop();
            continue;
        }
        if let Some(dir) = line.strip_prefix("direction ") {
            if subgraph_stack.is_empty() {
                dir_word = dir.trim().to_ascii_uppercase();
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("linkStyle ") {
            if let Some((targets, props_str)) = rest.trim().split_once(char::is_whitespace) {
                let props = parse_mermaid_link_style_props(props_str);
                for target in targets.split(',') {
                    let t = target.trim();
                    if t.eq_ignore_ascii_case("default") {
                        if props.0.is_some() {
                            default_link_style.0.clone_from(&props.0);
                        }
                        if props.1.is_some() {
                            default_link_style.1 = props.1;
                        }
                    } else if let Ok(edge_idx) = t.parse::<usize>() {
                        indexed_link_styles.push((edge_idx, props.clone()));
                    }
                }
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("classDef ") {
            if let Some((names, props_str)) = rest.trim().split_once(char::is_whitespace) {
                let props = parse_mermaid_style_props(props_str);
                for name in names.split(',') {
                    let clean_name = name.trim();
                    if !clean_name.is_empty() {
                        class_defs.insert(clean_name.to_string(), props.clone());
                    }
                }
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("style ") {
            if let Some((ids, props_str)) = rest.trim().split_once(char::is_whitespace) {
                let props = parse_mermaid_style_props(props_str);
                for id in ids.split(',') {
                    let clean_id = id.trim();
                    if !clean_id.is_empty() {
                        node_styles.insert(clean_id.to_string(), props.clone());
                    }
                }
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("class ") {
            if let Some((ids, cls_name)) = rest.trim().split_once(char::is_whitespace) {
                let clean_cls = cls_name.trim();
                if !clean_cls.is_empty() {
                    for id in ids.split(',') {
                        let clean_id = id.trim();
                        if !clean_id.is_empty() {
                            node_classes.insert(clean_id.to_string(), clean_cls.to_string());
                        }
                    }
                }
            }
            continue;
        }
        if !parse_flowchart_edges_in_line(
            raw_line,
            &subgraph_stack,
            &mut nodes,
            &mut node_map,
            &mut edges,
        ) {
            fallback_items.push(raw_line.to_string());
        }
    }

    for edge in &mut edges {
        if default_link_style.0.is_some() {
            edge.custom_stroke.clone_from(&default_link_style.0);
        }
        if default_link_style.1.is_some() {
            edge.custom_stroke_width = default_link_style.1;
        }
    }
    for (edge_idx, (stroke, width)) in indexed_link_styles {
        if let Some(edge) = edges.get_mut(edge_idx) {
            if stroke.is_some() {
                edge.custom_stroke = stroke;
            }
            if width.is_some() {
                edge.custom_stroke_width = width;
            }
        }
    }

    let mut remove_mask = vec![false; nodes.len()];
    for (alias_id, sg_title) in &subgraph_aliases {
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

    for node in &mut nodes {
        let cls_name =
            node.class_name.as_deref().or_else(|| node_classes.get(&node.id).map(|s| s.as_str()));
        if let Some(cls) = cls_name {
            if let Some((fill, stroke, color)) = class_defs.get(cls) {
                if fill.is_some() {
                    node.custom_fill.clone_from(fill);
                }
                if stroke.is_some() {
                    node.custom_stroke.clone_from(stroke);
                }
                if color.is_some() {
                    node.custom_text_color.clone_from(color);
                }
            }
        }
        if let Some((fill, stroke, color)) = node_styles.get(&node.id) {
            if fill.is_some() {
                node.custom_fill.clone_from(fill);
            }
            if stroke.is_some() {
                node.custom_stroke.clone_from(stroke);
            }
            if color.is_some() {
                node.custom_text_color.clone_from(color);
            }
        }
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
            node_kind: HitKind::Node,
            group_kind: HitKind::Subgraph,
            clicks: &clicks,
            group_ids: &subgraph_aliases,
        },
    )
}
