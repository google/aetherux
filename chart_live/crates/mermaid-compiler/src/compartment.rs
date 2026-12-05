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

//! `classDiagram` and `erDiagram` multi-compartment parser and `beautiful-mermaid`-parity SVG
//! compiler.

use std::collections::HashMap;

use crate::flowchart::{
    find_outside_quotes_and_brackets, is_entity_semicolon, split_node_spec_and_class,
    strip_statement_semicolon,
};
use crate::hit::{HitKind, HitTarget};
use crate::layout::{
    compute_orthogonal_edge_routes, edge_label_anchor, estimate_text_display_width,
    layout_layered_nodes_with_gaps, measure_proportional_text_width, push_edge_label_pill,
    record_edge_targets, ParsedEdge,
};
use crate::numfmt::{F0, F1};
use crate::palette::MermaidPalette;
use crate::svg_primitives::{
    decode_mermaid_entities, push_svg_line, push_svg_orthogonal_edge_path, push_svg_rect,
    push_svg_styled_text, push_svg_text, ArrowDir, SvgSink, SvgTextStyle,
};

const MONO_FONT: &str = "'JetBrains Mono', ui-monospace, SFMono-Regular, Menlo, monospace";
const INTER_FONT: &str = "'Inter', system-ui, -apple-system, sans-serif";
const MONO_CHAR_W: f64 = 6.6;

#[derive(Debug, Clone)]
struct CompartmentNode {
    id: String,
    title: String,
    stereotype: Option<String>,
    members: Vec<String>,
}

#[derive(Debug, Clone)]
struct ParsedClassMember {
    visibility: Option<char>,
    name_and_params: String,
    member_type: Option<String>,
    is_method: bool,
    is_abstract: bool,
    is_static: bool,
}

#[derive(Debug, Clone)]
struct ParsedErAttribute {
    attr_type: String,
    name: String,
    keys: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UmlMarker {
    None,
    HollowTriangle,
    FilledDiamond,
    HollowDiamond,
    OpenArrow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ErCardinality {
    One,
    ZeroOne,
    Many,
    ZeroMany,
}

#[derive(Debug, Clone)]
enum CompartmentEdgeMeta {
    Uml {
        start_marker: UmlMarker,
        end_marker: UmlMarker,
        from_card: Option<String>,
        to_card: Option<String>,
    },
    Er {
        start_card: ErCardinality,
        end_card: ErCardinality,
    },
}

fn normalize_generic_tildes(s: &str) -> String {
    if !s.contains('~') {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    let mut remaining_tildes = chars.iter().filter(|&&c| c == '~').count();
    let mut open_depth = 0usize;
    let mut out = String::with_capacity(s.len());
    for i in 0..chars.len() {
        let c = chars[i];
        if c != '~' {
            out.push(c);
            continue;
        }
        remaining_tildes -= 1;
        let prev_ident = i > 0 && (chars[i - 1].is_alphanumeric() || chars[i - 1] == '_');
        let next_ident =
            i + 1 < chars.len() && (chars[i + 1].is_alphanumeric() || chars[i + 1] == '_');
        if open_depth == 0 {
            if remaining_tildes >= 1 {
                out.push('<');
                open_depth += 1;
            } else {
                out.push('~');
            }
        } else if prev_ident && next_ident && remaining_tildes >= open_depth + 1 {
            out.push('<');
            open_depth += 1;
        } else {
            out.push('>');
            open_depth -= 1;
        }
    }
    out
}

fn split_block_body_statements(body: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut in_quote: Option<char> = None;
    let mut paren_depth = 0i32;
    for (idx, c) in body.char_indices() {
        if let Some(q) = in_quote {
            if c == q {
                in_quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => in_quote = Some(c),
            '(' | '[' => paren_depth += 1,
            ')' | ']' => paren_depth = (paren_depth - 1).max(0),
            ';' if paren_depth == 0 && !is_entity_semicolon(body, idx) => {
                let part = body[start..idx].trim();
                if !part.is_empty() && !part.starts_with("%%") {
                    out.push(part);
                }
                start = idx + 1;
            }
            _ => {}
        }
    }
    let tail = body[start..].trim();
    if !tail.is_empty() && !tail.starts_with("%%") {
        out.push(tail);
    }
    out
}

fn push_compartment_body_statement(node: &mut CompartmentNode, raw_stmt: &str) {
    let clean = strip_statement_semicolon(raw_stmt);
    if clean.is_empty() || clean.starts_with("%%") {
        return;
    }
    if clean.starts_with("<<") && clean.ends_with(">>") {
        node.stereotype = Some(decode_mermaid_entities(clean));
    } else {
        node.members.push(decode_mermaid_entities(clean));
    }
}

fn find_outside_quotes(haystack: &str, needle: &str) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    let bytes = haystack.as_bytes();
    let n_bytes = needle.as_bytes();
    let mut in_quote: Option<u8> = None;
    let mut i = 0usize;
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
        if &bytes[i..i + n_bytes.len()] == n_bytes {
            return Some(i);
        }
        if matches!(b, b'"' | b'\'') {
            in_quote = Some(b);
        }
        i += 1;
    }
    None
}

fn is_er_card_pair(s: &str) -> bool {
    matches!(s, "||" | "|o" | "o|" | "}|" | "|{" | "}o" | "o{" | "o}" | "{o" | "{|")
}

fn parse_er_relationship_head(rel_part: &str) -> Option<(&str, &str, &str, &str, bool)> {
    let bytes = rel_part.as_bytes();
    let mut in_quote = false;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            in_quote = !in_quote;
            i += 1;
            continue;
        }
        if !in_quote {
            let (stem_len, dashed) = if bytes[i..].starts_with(b"--") {
                (2usize, false)
            } else if bytes[i..].starts_with(b"..") {
                (2usize, true)
            } else if bytes[i] == b'.' {
                (1usize, true)
            } else {
                i += 1;
                continue;
            };
            let l_mark_range = if i >= 2
                && rel_part.is_char_boundary(i - 2)
                && is_er_card_pair(&rel_part[i - 2..i])
            {
                Some(i - 2..i)
            } else if i >= 1 && matches!(bytes[i - 1], b'|' | b'{' | b'}') {
                Some(i - 1..i)
            } else {
                None
            };
            let r_start = i + stem_len;
            let r_mark_range = if r_start + 2 <= bytes.len()
                && rel_part.is_char_boundary(r_start + 2)
                && is_er_card_pair(&rel_part[r_start..r_start + 2])
            {
                Some(r_start..r_start + 2)
            } else if r_start + 1 <= bytes.len() && matches!(bytes[r_start], b'|' | b'{' | b'}') {
                Some(r_start..r_start + 1)
            } else {
                None
            };
            if let (Some(lr), Some(rr)) = (l_mark_range, r_mark_range) {
                let left_ent = rel_part[..lr.start].trim();
                let right_ent = rel_part[rr.end..].trim();
                if !left_ent.is_empty() && !right_ent.is_empty() {
                    return Some((left_ent, &rel_part[lr], &rel_part[rr], right_ent, dashed));
                }
            }
        }
        i += 1;
    }
    None
}

fn parse_class_member(raw: &str) -> ParsedClassMember {
    let mut s = raw.trim();
    let mut is_abstract = false;
    let mut is_static = false;
    loop {
        if let Some(stripped) = s.strip_suffix('*') {
            is_abstract = true;
            s = stripped.trim_end();
        } else if let Some(stripped) = s.strip_suffix('$') {
            is_static = true;
            s = stripped.trim_end();
        } else {
            break;
        }
    }

    let visibility =
        s.chars().next().filter(|c| matches!(c, '+' | '-' | '#' | '~')).and_then(|vis| {
            // Avoid treating `List~T~` prefix generic without visibility as `~` visibility.
            if vis == '~' && s[1..].contains('~') && !s[1..].starts_with(char::is_whitespace) {
                None
            } else {
                Some(vis)
            }
        });
    if let Some(vis) = visibility {
        s = s[vis.len_utf8()..].trim_start();
    }

    if let (Some(open_p), Some(close_p)) = (s.find('('), s.rfind(')')) {
        if close_p >= open_p {
            let before_paren = s[..open_p].trim();
            let params_str = normalize_generic_tildes(&s[open_p..=close_p]);
            let mut after_paren = s[close_p + 1..].trim();
            loop {
                if let Some(st) = after_paren.strip_prefix('*') {
                    is_abstract = true;
                    after_paren = st.trim_start();
                } else if let Some(st) = after_paren.strip_prefix('$') {
                    is_static = true;
                    after_paren = st.trim_start();
                } else {
                    break;
                }
            }

            let suffix_ret = if let Some(colon_rest) = after_paren.strip_prefix(':') {
                let r = colon_rest.trim();
                (!r.is_empty()).then(|| normalize_generic_tildes(r))
            } else if !after_paren.is_empty() {
                Some(normalize_generic_tildes(after_paren))
            } else {
                None
            };

            let (fn_name, prefix_ret) =
                if let Some(ws_pos) = before_paren.rfind(char::is_whitespace) {
                    let ty_part = before_paren[..ws_pos].trim();
                    let nm_part = before_paren[ws_pos..].trim();
                    if !ty_part.is_empty() && !nm_part.is_empty() {
                        (nm_part, Some(normalize_generic_tildes(ty_part)))
                    } else {
                        (before_paren, None)
                    }
                } else {
                    (before_paren, None)
                };

            return ParsedClassMember {
                visibility,
                name_and_params: format!("{fn_name}{params_str}"),
                member_type: suffix_ret.or(prefix_ret),
                is_method: true,
                is_abstract,
                is_static,
            };
        }
    }

    // Attribute: either `name : Type` or `Type name` or `name`
    let (attr_name, attr_type) = if let Some((lhs, rhs)) = s.split_once(':') {
        let nm = lhs.trim().to_string();
        let ty = rhs.trim();
        (nm, (!ty.is_empty()).then(|| normalize_generic_tildes(ty)))
    } else if let Some(ws_pos) = s.rfind(char::is_whitespace) {
        let lhs = s[..ws_pos].trim();
        let rhs = s[ws_pos..].trim();
        if !lhs.is_empty() && !rhs.is_empty() {
            (rhs.to_string(), Some(normalize_generic_tildes(lhs)))
        } else {
            (s.to_string(), None)
        }
    } else {
        (s.to_string(), None)
    };

    ParsedClassMember {
        visibility,
        name_and_params: attr_name,
        member_type: attr_type,
        is_method: false,
        is_abstract,
        is_static,
    }
}

fn measure_class_member_width(m: &ParsedClassMember) -> f64 {
    let vis_w = if m.visibility.is_some() { 11.0 } else { 0.0 };
    let name_w = (estimate_text_display_width(&m.name_and_params) as f64) * MONO_CHAR_W;
    let type_w = m
        .member_type
        .as_ref()
        .map_or(0.0, |ty| ((estimate_text_display_width(ty) + 2) as f64) * MONO_CHAR_W);
    20.0 + vis_w + name_w + type_w
}

fn parse_er_attribute(raw: &str) -> ParsedErAttribute {
    let without_comment = match raw.find('"') {
        Some(q) => raw[..q].trim(),
        None => raw.trim(),
    };
    let mut parts = without_comment.split_whitespace();
    let attr_type = normalize_generic_tildes(parts.next().unwrap_or("string"));
    let name = parts.next().unwrap_or("").to_string();
    let mut keys = Vec::new();
    for tok in parts {
        for sub in tok.split(',') {
            let up = sub.trim().to_ascii_uppercase();
            if matches!(up.as_str(), "PK" | "FK" | "UK") && !keys.contains(&up) {
                keys.push(up);
            }
        }
    }
    ParsedErAttribute { attr_type, name, keys }
}

fn measure_er_attribute_width(a: &ParsedErAttribute) -> f64 {
    let badge_w = if a.keys.is_empty() {
        0.0
    } else {
        let key_str = a.keys.join(",");
        (measure_proportional_text_width(&key_str, 9.0, 600) + 8.0).max(20.0) + 6.0
    };
    let type_w = (estimate_text_display_width(&a.attr_type) as f64) * MONO_CHAR_W;
    let name_w = (estimate_text_display_width(&a.name) as f64) * MONO_CHAR_W;
    16.0 + badge_w + type_w + 18.0 + name_w
}

fn upsert_compartment_node(
    raw: &str,
    title_override: Option<&str>,
    nodes: &mut Vec<CompartmentNode>,
    node_map: &mut HashMap<String, usize>,
) -> usize {
    let (spec_part, _) = split_node_spec_and_class(raw);
    let trimmed = spec_part.trim();
    let (id_part, parsed_title) = if let Some(open_br) = trimmed.find('[') {
        let id = trimmed[..open_br].trim().trim_matches('"');
        let inner = trimmed[open_br..]
            .trim_start_matches('[')
            .trim_end_matches(']')
            .trim()
            .trim_matches('"');
        (id.to_string(), if inner.is_empty() { id.to_string() } else { inner.to_string() })
    } else if let Some(first_tilde) = trimmed.find('~') {
        let base_id = trimmed[..first_tilde].trim().trim_matches('"').to_string();
        let norm_title = normalize_generic_tildes(trimmed.trim_matches('"'));
        (base_id, norm_title)
    } else {
        let clean = trimmed.trim_matches('"').trim_matches('\'').to_string();
        (clean.clone(), clean)
    };

    let id_key = if id_part.is_empty() { "Entity".to_string() } else { id_part };
    if let Some(&idx) = node_map.get(&id_key) {
        if let Some(t) = title_override {
            nodes[idx].title = decode_mermaid_entities(t.trim().trim_matches('"'));
        } else if parsed_title != id_key {
            nodes[idx].title = decode_mermaid_entities(&parsed_title);
        }
        idx
    } else {
        let idx = nodes.len();
        let display_title = title_override
            .map(|t| decode_mermaid_entities(t.trim().trim_matches('"')))
            .unwrap_or_else(|| {
                decode_mermaid_entities(if parsed_title.is_empty() {
                    &id_key
                } else {
                    &parsed_title
                })
            });
        nodes.push(CompartmentNode {
            id: id_key.clone(),
            title: display_title,
            stereotype: None,
            members: Vec::new(),
        });
        node_map.insert(id_key, idx);
        idx
    }
}

fn parse_er_cardinality(marker: &str) -> ErCardinality {
    if marker.contains('{') || marker.contains('}') {
        if marker.contains('o') {
            ErCardinality::ZeroMany
        } else {
            ErCardinality::Many
        }
    } else if marker.contains('o') {
        ErCardinality::ZeroOne
    } else {
        ErCardinality::One
    }
}

fn strip_cardinality_quote(raw: &str, from_end: bool) -> (&str, Option<String>) {
    let t = raw.trim();
    if from_end {
        if let Some(stripped) = t.strip_suffix('"') {
            if let Some(open_q) = stripped.rfind('"') {
                let entity = stripped[..open_q].trim();
                let card = stripped[open_q + 1..].trim().to_string();
                if !entity.is_empty() {
                    return (entity, (!card.is_empty()).then_some(card));
                }
            }
        }
    } else if let Some(stripped) = t.strip_prefix('"') {
        if let Some(close_q) = stripped.find('"') {
            let card = stripped[..close_q].trim().to_string();
            let entity = stripped[close_q + 1..].trim();
            if !entity.is_empty() {
                return (entity, (!card.is_empty()).then_some(card));
            }
        }
    }
    (t, None)
}

fn uml_marker_retract(marker: UmlMarker) -> f64 {
    match marker {
        UmlMarker::None => 0.0,
        UmlMarker::OpenArrow => 1.0,
        UmlMarker::HollowTriangle => 11.0,
        UmlMarker::FilledDiamond | UmlMarker::HollowDiamond => 12.0,
    }
}

fn port_outward_and_perp(dir: ArrowDir) -> ((f64, f64), (f64, f64)) {
    match dir {
        ArrowDir::Left => ((1.0, 0.0), (0.0, 1.0)),
        ArrowDir::Right => ((-1.0, 0.0), (0.0, 1.0)),
        ArrowDir::Up => ((0.0, 1.0), (1.0, 0.0)),
        ArrowDir::Down => ((0.0, -1.0), (1.0, 0.0)),
    }
}

#[allow(clippy::too_many_arguments)]
fn push_uml_marker<S: SvgSink>(
    root_svg: &mut S,
    id: &str,
    bx: f64,
    by: f64,
    dir: ArrowDir,
    marker: UmlMarker,
    palette: &MermaidPalette,
) {
    if marker == UmlMarker::None {
        return;
    }
    let ((ux, uy), (px, py)) = port_outward_and_perp(dir);
    match marker {
        UmlMarker::None => {}
        UmlMarker::HollowTriangle => {
            let len = 11.0_f64;
            let hw = 5.0_f64;
            let b1x = bx + ux * len + px * hw;
            let b1y = by + uy * len + py * hw;
            let b2x = bx + ux * len - px * hw;
            let b2y = by + uy * len - py * hw;
            let d = format!(
                "M {} {} L {} {} L {} {} Z",
                F1(bx),
                F1(by),
                F1(b1x),
                F1(b1y),
                F1(b2x),
                F1(b2y)
            );
            root_svg.push_path(
                id,
                &d,
                palette.card_bg,
                Some((palette.header_text, 1.5)),
                false,
                true,
            );
        }
        UmlMarker::FilledDiamond | UmlMarker::HollowDiamond => {
            let len = 12.0_f64;
            let hw = 4.5_f64;
            let mid_x = bx + ux * (len * 0.5);
            let mid_y = by + uy * (len * 0.5);
            let end_x = bx + ux * len;
            let end_y = by + uy * len;
            let d = format!(
                "M {} {} L {} {} L {} {} L {} {} Z",
                F1(bx),
                F1(by),
                F1(mid_x + px * hw),
                F1(mid_y + py * hw),
                F1(end_x),
                F1(end_y),
                F1(mid_x - px * hw),
                F1(mid_y - py * hw)
            );
            let fill = if marker == UmlMarker::FilledDiamond {
                palette.header_text
            } else {
                palette.card_bg
            };
            let sw = if marker == UmlMarker::FilledDiamond { 1.0 } else { 1.5 };
            root_svg.push_path(id, &d, fill, Some((palette.header_text, sw)), false, true);
        }
        UmlMarker::OpenArrow => {
            let len = 8.0_f64;
            let hw = 3.5_f64;
            let d = format!(
                "M {} {} L {} {} L {} {}",
                F1(bx + ux * len + px * hw),
                F1(by + uy * len + py * hw),
                F1(bx),
                F1(by),
                F1(bx + ux * len - px * hw),
                F1(by + uy * len - py * hw)
            );
            root_svg.push_path(id, &d, "none", Some((palette.header_text, 1.5)), true, true);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn push_er_crows_foot<S: SvgSink>(
    root_svg: &mut S,
    prefix_id: &str,
    bx: f64,
    by: f64,
    dir: ArrowDir,
    card: ErCardinality,
    palette: &MermaidPalette,
) {
    let ((ux, uy), (px, py)) = port_outward_and_perp(dir);
    let hw = 5.5_f64;
    match card {
        ErCardinality::One => {
            let c1 = (bx + ux * 4.5, by + uy * 4.5);
            let c2 = (bx + ux * 8.5, by + uy * 8.5);
            let d = format!(
                "M {} {} L {} {} M {} {} L {} {}",
                F1(c1.0 - px * hw),
                F1(c1.1 - py * hw),
                F1(c1.0 + px * hw),
                F1(c1.1 + py * hw),
                F1(c2.0 - px * hw),
                F1(c2.1 - py * hw),
                F1(c2.0 + px * hw),
                F1(c2.1 + py * hw)
            );
            root_svg.push_path(
                prefix_id,
                &d,
                "none",
                Some((palette.edge_stroke, 1.25)),
                true,
                false,
            );
        }
        ErCardinality::ZeroOne => {
            let c1 = (bx + ux * 4.5, by + uy * 4.5);
            let d = format!(
                "M {} {} L {} {}",
                F1(c1.0 - px * hw),
                F1(c1.1 - py * hw),
                F1(c1.0 + px * hw),
                F1(c1.1 + py * hw)
            );
            root_svg.push_path(
                prefix_id,
                &d,
                "none",
                Some((palette.edge_stroke, 1.25)),
                true,
                false,
            );
            root_svg.push_circle(
                &format!("{prefix_id}_o"),
                bx + ux * 12.5,
                by + uy * 12.5,
                4.0,
                palette.card_bg,
                Some((palette.edge_stroke, 1.25)),
            );
        }
        ErCardinality::Many => {
            let fork = (bx + ux * 12.0, by + uy * 12.0);
            let tick = (bx + ux * 14.5, by + uy * 14.5);
            let d = format!(
                "M {} {} L {} {} M {} {} L {} {} M {} {} L {} {}",
                F1(bx + px * 6.0),
                F1(by + py * 6.0),
                F1(fork.0),
                F1(fork.1),
                F1(bx - px * 6.0),
                F1(by - py * 6.0),
                F1(fork.0),
                F1(fork.1),
                F1(tick.0 - px * hw),
                F1(tick.1 - py * hw),
                F1(tick.0 + px * hw),
                F1(tick.1 + py * hw)
            );
            root_svg.push_path(
                prefix_id,
                &d,
                "none",
                Some((palette.edge_stroke, 1.25)),
                true,
                true,
            );
        }
        ErCardinality::ZeroMany => {
            let fork = (bx + ux * 12.0, by + uy * 12.0);
            let d = format!(
                "M {} {} L {} {} M {} {} L {} {}",
                F1(bx + px * 6.0),
                F1(by + py * 6.0),
                F1(fork.0),
                F1(fork.1),
                F1(bx - px * 6.0),
                F1(by - py * 6.0),
                F1(fork.0),
                F1(fork.1)
            );
            root_svg.push_path(
                prefix_id,
                &d,
                "none",
                Some((palette.edge_stroke, 1.25)),
                true,
                true,
            );
            root_svg.push_circle(
                &format!("{prefix_id}_o"),
                bx + ux * 17.0,
                by + uy * 17.0,
                4.0,
                palette.card_bg,
                Some((palette.edge_stroke, 1.25)),
            );
        }
    }
}

/// Compiles a `classDiagram` (`is_er == false`) or `erDiagram` (`is_er == true`) into `root_svg`
/// matching `beautiful-mermaid` layout, compartment geometry, syntax-colored monospace typography,
/// UML relationship markers, and ER crow's-foot notation.
pub(crate) fn compile_compartment_diagram_into_svg<S: SvgSink>(
    root_svg: &mut S,
    prefix: &str,
    lines: &[&str],
    palette: &MermaidPalette,
    is_er: bool,
) -> (f32, f32) {
    let mut dir_word = if is_er { "LR".to_string() } else { "TD".to_string() };
    let mut nodes: Vec<CompartmentNode> = Vec::new();
    let mut node_map: HashMap<String, usize> = HashMap::new();
    let mut edges: Vec<ParsedEdge> = Vec::new();
    let mut edge_metas: Vec<CompartmentEdgeMeta> = Vec::new();
    let mut current_block_node: Option<usize> = None;

    let class_connectors = [
        "<|..", "..|>", "<|--", "--|>", "<-->", "<..>", "*--", "--*", "o--", "--o", "-->", "<--",
        "..>", "<..", "--", "..",
    ];

    for &raw_line in lines.iter().skip(1) {
        let line = strip_statement_semicolon(raw_line);
        if line.is_empty() || line.starts_with("%%") {
            continue;
        }

        if let Some(block_idx) = current_block_node {
            if line == "}" {
                current_block_node = None;
                continue;
            }
            let (body_slice, closes_block) = match line.strip_suffix('}') {
                Some(before_close) => (before_close.trim(), true),
                None => (line, false),
            };
            for stmt in split_block_body_statements(body_slice) {
                push_compartment_body_statement(&mut nodes[block_idx], stmt);
            }
            if closes_block {
                current_block_node = None;
            }
            continue;
        }

        if let Some(dir) = line.strip_prefix("direction ") {
            dir_word = dir.trim().to_ascii_uppercase();
            continue;
        }
        if line.starts_with("note ")
            || line.starts_with("classDef ")
            || line.starts_with("cssClass ")
            || line.starts_with("style ")
            || line.starts_with("click ")
            || line.starts_with("link ")
            || line.starts_with("callback ")
            || line.starts_with("namespace ")
            || line == "}"
        {
            continue;
        }

        if let Some(rest) = line.strip_prefix("class ") {
            if let Some((before_brace, after_brace)) = rest.split_once('{') {
                let (cls_spec, stereo) = if let Some(st_pos) = before_brace.find("<<") {
                    (
                        before_brace[..st_pos].trim(),
                        Some(decode_mermaid_entities(before_brace[st_pos..].trim())),
                    )
                } else {
                    (before_brace.trim(), None)
                };
                let idx = upsert_compartment_node(cls_spec, None, &mut nodes, &mut node_map);
                if let Some(st) = stereo {
                    nodes[idx].stereotype = Some(st);
                }
                if let Some(inner_body) = after_brace.trim_end().strip_suffix('}') {
                    for stmt in split_block_body_statements(inner_body) {
                        push_compartment_body_statement(&mut nodes[idx], stmt);
                    }
                } else {
                    for stmt in split_block_body_statements(after_brace) {
                        push_compartment_body_statement(&mut nodes[idx], stmt);
                    }
                    current_block_node = Some(idx);
                }
                continue;
            }
            let spec = rest.trim();
            let (cls_spec, stereo) = if let Some(st_pos) = spec.find("<<") {
                (spec[..st_pos].trim(), Some(decode_mermaid_entities(spec[st_pos..].trim())))
            } else {
                (spec, None)
            };
            let idx = upsert_compartment_node(cls_spec, None, &mut nodes, &mut node_map);
            if let Some(st) = stereo {
                nodes[idx].stereotype = Some(st);
            }
            continue;
        }

        if is_er {
            let (rel_part, label_part) = match find_outside_quotes(line, ":") {
                Some(c_pos) => (
                    line[..c_pos].trim(),
                    decode_mermaid_entities(
                        line[c_pos + 1..].trim().trim_matches('"').trim_matches('\''),
                    ),
                ),
                None => (line, String::new()),
            };
            if let Some((left_ent, l_mark, r_mark, right_ent, dashed)) =
                parse_er_relationship_head(rel_part)
            {
                let from_idx = upsert_compartment_node(left_ent, None, &mut nodes, &mut node_map);
                let to_idx = upsert_compartment_node(right_ent, None, &mut nodes, &mut node_map);
                edges.push(ParsedEdge {
                    from_idx,
                    to_idx,
                    edge_label: label_part,
                    dashed,
                    thick: false,
                    has_arrow_start: false,
                    has_arrow_end: false,
                    invisible: false,
                    custom_stroke: None,
                    custom_stroke_width: None,
                    id: None,
                });
                edge_metas.push(CompartmentEdgeMeta::Er {
                    start_card: parse_er_cardinality(l_mark),
                    end_card: parse_er_cardinality(r_mark),
                });
                continue;
            }
        }

        if let Some(brace_pos) = find_outside_quotes(line, "{") {
            let before_brace = &line[..brace_pos];
            let after_brace = &line[brace_pos + 1..];
            let spec = before_brace.trim();
            if !spec.is_empty()
                && !spec.ends_with(['-', '.', '|'])
                && !spec.contains("--")
                && !spec.contains("..")
            {
                let idx = upsert_compartment_node(spec, None, &mut nodes, &mut node_map);
                if let Some(inner_body) = after_brace.trim_end().strip_suffix('}') {
                    for stmt in split_block_body_statements(inner_body) {
                        push_compartment_body_statement(&mut nodes[idx], stmt);
                    }
                } else {
                    for stmt in split_block_body_statements(after_brace) {
                        push_compartment_body_statement(&mut nodes[idx], stmt);
                    }
                    current_block_node = Some(idx);
                }
                continue;
            }
        }

        if !is_er {
            let colon_pos = find_outside_quotes_and_brackets(line, ":");
            let mut matched_rel: Option<(usize, &str)> = None;
            for &conn in &class_connectors {
                if let Some(pos) = find_outside_quotes_and_brackets(line, conn) {
                    if colon_pos.is_some_and(|c_pos| c_pos < pos) {
                        continue;
                    }
                    if matched_rel.is_none_or(|(best_pos, best_conn)| {
                        pos < best_pos || (pos == best_pos && conn.len() > best_conn.len())
                    }) {
                        matched_rel = Some((pos, conn));
                    }
                }
            }
            if let Some((pos, conn)) = matched_rel {
                let left_raw = line[..pos].trim();
                let after_conn = line[pos + conn.len()..].trim();
                let (right_raw, rel_label) = match after_conn.split_once(':') {
                    Some((r, l)) => (r.trim(), decode_mermaid_entities(l.trim().trim_matches('"'))),
                    None => (after_conn, String::new()),
                };
                let (left_cls, left_card) = strip_cardinality_quote(left_raw, true);
                let (right_cls, right_card) = strip_cardinality_quote(right_raw, false);
                if !left_cls.is_empty() && !right_cls.is_empty() {
                    let from_idx =
                        upsert_compartment_node(left_cls, None, &mut nodes, &mut node_map);
                    let to_idx =
                        upsert_compartment_node(right_cls, None, &mut nodes, &mut node_map);
                    let (start_marker, end_marker) = match conn {
                        "<|--" | "<|.." => (UmlMarker::HollowTriangle, UmlMarker::None),
                        "--|>" | "..|>" => (UmlMarker::None, UmlMarker::HollowTriangle),
                        "*--" => (UmlMarker::FilledDiamond, UmlMarker::None),
                        "--*" => (UmlMarker::None, UmlMarker::FilledDiamond),
                        "o--" => (UmlMarker::HollowDiamond, UmlMarker::None),
                        "--o" => (UmlMarker::None, UmlMarker::HollowDiamond),
                        "<-->" | "<..>" => (UmlMarker::OpenArrow, UmlMarker::OpenArrow),
                        "-->" | "..>" => (UmlMarker::None, UmlMarker::OpenArrow),
                        "<--" | "<.." => (UmlMarker::OpenArrow, UmlMarker::None),
                        _ => (UmlMarker::None, UmlMarker::None),
                    };
                    edges.push(ParsedEdge {
                        from_idx,
                        to_idx,
                        edge_label: rel_label,
                        dashed: conn.contains(".."),
                        thick: false,
                        has_arrow_start: start_marker != UmlMarker::None,
                        has_arrow_end: end_marker != UmlMarker::None,
                        invisible: false,
                        custom_stroke: None,
                        custom_stroke_width: None,
                        id: None,
                    });
                    edge_metas.push(CompartmentEdgeMeta::Uml {
                        start_marker,
                        end_marker,
                        from_card: left_card,
                        to_card: right_card,
                    });
                    continue;
                }
            }
        }

        if let Some((cls_part, mem_part)) = line.split_once(':') {
            let cls_id = cls_part.trim();
            let mem = decode_mermaid_entities(mem_part.trim());
            if !cls_id.is_empty() && !cls_id.contains(char::is_whitespace) {
                let idx = upsert_compartment_node(cls_id, None, &mut nodes, &mut node_map);
                if mem.starts_with("<<") && mem.ends_with(">>") {
                    nodes[idx].stereotype = Some(mem);
                } else if !mem.is_empty() {
                    nodes[idx].members.push(mem);
                }
                continue;
            }
        }

        if !line.contains(char::is_whitespace) {
            upsert_compartment_node(line, None, &mut nodes, &mut node_map);
        }
    }

    if nodes.is_empty() {
        upsert_compartment_node(
            if is_er { "ENTITY" } else { "Class" },
            None,
            &mut nodes,
            &mut node_map,
        );
    }

    let is_horizontal = matches!(dir_word.as_str(), "LR" | "RL");
    let is_reversed = matches!(dir_word.as_str(), "RL" | "BT");

    // Pre-parse members & measure compartment dimensions.
    let mut class_members_per_node: Vec<(Vec<ParsedClassMember>, Vec<ParsedClassMember>)> =
        Vec::new();
    let mut er_attrs_per_node: Vec<Vec<ParsedErAttribute>> = Vec::new();
    let mut node_dims: Vec<(f64, f64)> = Vec::with_capacity(nodes.len());

    if is_er {
        for node in &nodes {
            let er_attrs: Vec<ParsedErAttribute> =
                node.members.iter().map(|m| parse_er_attribute(m)).collect();
            let header_h = 34.0_f64;
            let body_h = (er_attrs.len().max(1) as f64) * 22.0 + 8.0;
            let title_w = measure_proportional_text_width(&node.title, 13.0, 700) + 32.0;
            let content_w = if er_attrs.is_empty() {
                measure_proportional_text_width("(no attributes)", 11.0, 400) + 28.0
            } else {
                er_attrs.iter().map(measure_er_attribute_width).fold(0.0_f64, f64::max)
            };
            let w = title_w.max(content_w).clamp(140.0, 460.0);
            node_dims.push((w, header_h + body_h));
            er_attrs_per_node.push(er_attrs);
        }
    } else {
        for node in &nodes {
            let mut attrs = Vec::new();
            let mut methods = Vec::new();
            for m in &node.members {
                let parsed = parse_class_member(m);
                if parsed.is_method {
                    methods.push(parsed);
                } else {
                    attrs.push(parsed);
                }
            }
            let header_h = if node.stereotype.is_some() { 46.0 } else { 32.0 };
            let attr_h = if attrs.is_empty() { 8.0 } else { (attrs.len() as f64) * 20.0 + 8.0 };
            let meth_h = if methods.is_empty() { 8.0 } else { (methods.len() as f64) * 20.0 + 8.0 };
            let title_w = measure_proportional_text_width(&node.title, 13.0, 700) + 32.0;
            let stereo_w = node
                .stereotype
                .as_deref()
                .map_or(0.0, |st| measure_proportional_text_width(st, 10.0, 500) + 28.0);
            let mem_w = attrs
                .iter()
                .chain(methods.iter())
                .map(measure_class_member_width)
                .fold(0.0_f64, f64::max);
            let w = title_w.max(stereo_w).max(mem_w).clamp(124.0, 460.0);
            node_dims.push((w, header_h + attr_h + meth_h));
            class_members_per_node.push((attrs, methods));
        }
    }

    let node_subgraphs: Vec<Option<&str>> = vec![None; nodes.len()];
    let (col_gap, row_gap) = if is_er {
        if is_horizontal {
            (92.0, 56.0)
        } else {
            (56.0, 80.0)
        }
    } else if is_horizontal {
        (72.0, 40.0)
    } else {
        (40.0, 64.0)
    };

    let (node_coords, view_width, y_cursor) = layout_layered_nodes_with_gaps(
        &node_dims,
        &node_subgraphs,
        &[],
        &edges,
        is_horizontal,
        is_reversed,
        false,
        col_gap,
        row_gap,
    );
    let view_height = y_cursor.max(128.0);

    root_svg.init_root_svg(
        &format!("{prefix}_svg"),
        &format!("0 0 {} {}", F0(view_width), F0(view_height)),
        "xMidYMid meet",
    );

    // 1. Borderless canvas surface (`beautiful-mermaid` parity)
    push_svg_rect(
        root_svg,
        &format!("{prefix}_bg"),
        0.0,
        0.0,
        view_width,
        view_height,
        0.0,
        palette.card_bg,
        "",
        0.0,
    );

    // 2. Orthogonal Relationships (UML / ER crow's-foot)
    let retract_pairs: Vec<(f64, f64)> = edge_metas
        .iter()
        .map(|meta| match meta {
            CompartmentEdgeMeta::Uml { start_marker, end_marker, .. } => {
                (uml_marker_retract(*start_marker), uml_marker_retract(*end_marker))
            }
            CompartmentEdgeMeta::Er { .. } => (0.0, 0.0),
        })
        .collect();

    let routes = compute_orthogonal_edge_routes(
        &node_coords,
        &node_dims,
        &node_subgraphs,
        &[],
        &[],
        &edges,
        Some(&retract_pairs),
        is_horizontal,
        is_reversed,
    );

    for (idx, edge) in edges.iter().enumerate() {
        let r = &routes[idx];
        let dash = if edge.dashed { Some(if is_er { "6 4" } else { "4 4" }) } else { None };
        push_svg_orthogonal_edge_path(
            root_svg,
            &format!("{prefix}_edge_line_{idx}"),
            r.x1,
            r.y1,
            r.x2,
            r.y2,
            r.jog,
            r.horizontal_first,
            palette.edge_stroke,
            1.0,
            dash,
        );

        match &edge_metas[idx] {
            CompartmentEdgeMeta::Uml { start_marker, end_marker, from_card, to_card } => {
                push_uml_marker(
                    root_svg,
                    &format!("{prefix}_uml_start_{idx}"),
                    r.start_arrow.0,
                    r.start_arrow.1,
                    r.start_arrow.2,
                    *start_marker,
                    palette,
                );
                push_uml_marker(
                    root_svg,
                    &format!("{prefix}_uml_end_{idx}"),
                    r.end_arrow.0,
                    r.end_arrow.1,
                    r.end_arrow.2,
                    *end_marker,
                    palette,
                );
                if let Some(fc) = from_card {
                    let ((ux, uy), (px, py)) = port_outward_and_perp(r.start_arrow.2);
                    push_svg_text(
                        root_svg,
                        &format!("{prefix}_uml_card_from_{idx}"),
                        r.start_arrow.0 + ux * 18.0 + px * 15.0,
                        r.start_arrow.1 + uy * 18.0 + py * 15.0,
                        fc,
                        "middle",
                        palette.edge_label_text,
                        "11",
                        "400",
                        INTER_FONT,
                    );
                }
                if let Some(tc) = to_card {
                    let ((ux, uy), (px, py)) = port_outward_and_perp(r.end_arrow.2);
                    push_svg_text(
                        root_svg,
                        &format!("{prefix}_uml_card_to_{idx}"),
                        r.end_arrow.0 + ux * 18.0 - px * 15.0,
                        r.end_arrow.1 + uy * 18.0 - py * 15.0,
                        tc,
                        "middle",
                        palette.edge_label_text,
                        "11",
                        "400",
                        INTER_FONT,
                    );
                }
            }
            CompartmentEdgeMeta::Er { start_card, end_card } => {
                push_er_crows_foot(
                    root_svg,
                    &format!("{prefix}_er_cf_start_{idx}"),
                    r.start_arrow.0,
                    r.start_arrow.1,
                    r.start_arrow.2,
                    *start_card,
                    palette,
                );
                push_er_crows_foot(
                    root_svg,
                    &format!("{prefix}_er_cf_end_{idx}"),
                    r.end_arrow.0,
                    r.end_arrow.1,
                    r.end_arrow.2,
                    *end_card,
                    palette,
                );
            }
        }

        if !edge.edge_label.is_empty() {
            let (lbl_x, lbl_y) = edge_label_anchor(edge, r);
            push_edge_label_pill(root_svg, prefix, idx, lbl_x, lbl_y, &edge.edge_label, palette);
        }
    }

    // 3. Compartment Nodes
    for (idx, node) in nodes.iter().enumerate() {
        let (nx, ny) = node_coords[idx];
        let (nw, nh) = node_dims[idx];
        root_svg.record_hit_target(&HitTarget::new(
            if is_er { HitKind::Entity } else { HitKind::Class },
            &node.id,
            &node.title,
            nx,
            ny,
            nw,
            nh,
        ));

        if is_er {
            let header_h = 34.0_f64;
            push_svg_rect(
                root_svg,
                &format!("{prefix}_node_shape_{idx}"),
                nx,
                ny,
                nw,
                nh,
                0.0,
                palette.node_bg,
                palette.node_border,
                1.0,
            );
            push_svg_rect(
                root_svg,
                &format!("{prefix}_node_hdr_{idx}"),
                nx,
                ny,
                nw,
                header_h,
                0.0,
                palette.subgraph_bg,
                palette.node_border,
                1.0,
            );
            push_svg_text(
                root_svg,
                &format!("{prefix}_node_txt_{idx}_0"),
                nx + nw / 2.0,
                ny + header_h / 2.0 + 0.5,
                &node.title,
                "middle",
                palette.node_text,
                "13",
                "700",
                INTER_FONT,
            );

            let er_attrs = &er_attrs_per_node[idx];
            if er_attrs.is_empty() {
                push_svg_styled_text(
                    root_svg,
                    &format!("{prefix}_node_empty_{idx}"),
                    nx + nw / 2.0,
                    ny + header_h + (nh - header_h) / 2.0 + 0.5,
                    "(no attributes)",
                    "middle",
                    palette.faint_text,
                    "11",
                    "400",
                    INTER_FONT,
                    SvgTextStyle { italic: true, underline: false, rotate_deg: None },
                );
            } else {
                for (a_i, attr) in er_attrs.iter().enumerate() {
                    let row_cy = ny + header_h + 4.0 + (a_i as f64 + 0.5) * 22.0;
                    let mut x_left = nx + 8.0;
                    if !attr.keys.is_empty() {
                        let key_str = attr.keys.join(",");
                        let bw =
                            (measure_proportional_text_width(&key_str, 9.0, 600) + 8.0).max(20.0);
                        push_svg_rect(
                            root_svg,
                            &format!("{prefix}_er_key_bg_{idx}_{a_i}"),
                            x_left,
                            row_cy - 7.0,
                            bw,
                            14.0,
                            2.0,
                            palette.key_badge_bg,
                            palette.inner_stroke,
                            0.5,
                        );
                        push_svg_text(
                            root_svg,
                            &format!("{prefix}_er_key_txt_{idx}_{a_i}"),
                            x_left + bw / 2.0,
                            row_cy + 0.5,
                            &key_str,
                            "middle",
                            palette.subgraph_text,
                            "9",
                            "600",
                            INTER_FONT,
                        );
                        x_left += bw + 6.0;
                    }
                    push_svg_text(
                        root_svg,
                        &format!("{prefix}_er_type_{idx}_{a_i}"),
                        x_left,
                        row_cy + 0.5,
                        &attr.attr_type,
                        "start",
                        palette.edge_label_text,
                        "11",
                        "400",
                        MONO_FONT,
                    );
                    if !attr.name.is_empty() {
                        push_svg_text(
                            root_svg,
                            &format!("{prefix}_node_mem_{idx}_{a_i}"),
                            nx + nw - 8.0,
                            row_cy + 0.5,
                            &attr.name,
                            "end",
                            palette.node_text,
                            "11",
                            "400",
                            MONO_FONT,
                        );
                    }
                }
            }
        } else {
            let header_h = if node.stereotype.is_some() { 46.0 } else { 32.0 };
            let (attrs, methods) = &class_members_per_node[idx];
            let attr_h = if attrs.is_empty() { 8.0 } else { (attrs.len() as f64) * 20.0 + 8.0 };

            push_svg_rect(
                root_svg,
                &format!("{prefix}_node_shape_{idx}"),
                nx,
                ny,
                nw,
                nh,
                0.0,
                palette.node_bg,
                palette.node_border,
                1.0,
            );
            push_svg_rect(
                root_svg,
                &format!("{prefix}_node_hdr_{idx}"),
                nx,
                ny,
                nw,
                header_h,
                0.0,
                palette.subgraph_bg,
                palette.node_border,
                1.0,
            );

            if let Some(ref stereo) = node.stereotype {
                push_svg_styled_text(
                    root_svg,
                    &format!("{prefix}_node_stereo_{idx}"),
                    nx + nw / 2.0,
                    ny + 14.0,
                    stereo,
                    "middle",
                    palette.subgraph_text,
                    "10",
                    "500",
                    INTER_FONT,
                    SvgTextStyle { italic: true, underline: false, rotate_deg: None },
                );
                push_svg_text(
                    root_svg,
                    &format!("{prefix}_node_txt_{idx}_0"),
                    nx + nw / 2.0,
                    ny + 32.0,
                    &node.title,
                    "middle",
                    palette.node_text,
                    "13",
                    "700",
                    INTER_FONT,
                );
            } else {
                push_svg_text(
                    root_svg,
                    &format!("{prefix}_node_txt_{idx}_0"),
                    nx + nw / 2.0,
                    ny + header_h / 2.0 + 0.5,
                    &node.title,
                    "middle",
                    palette.node_text,
                    "13",
                    "700",
                    INTER_FONT,
                );
            }

            let mut m_idx = 0usize;
            for (a_i, attr) in attrs.iter().enumerate() {
                let my = ny + header_h + 14.0 + (a_i as f64) * 20.0;
                push_syntax_colored_member(
                    root_svg,
                    prefix,
                    idx,
                    m_idx,
                    nx + 10.0,
                    my,
                    attr,
                    palette,
                );
                m_idx += 1;
            }

            let div_y = ny + header_h + attr_h;
            push_svg_line(
                root_svg,
                &format!("{prefix}_node_div_meth_{idx}"),
                nx,
                div_y,
                nx + nw,
                div_y,
                palette.node_border,
                0.75,
                None,
            );

            for (meth_i, meth) in methods.iter().enumerate() {
                let my = div_y + 14.0 + (meth_i as f64) * 20.0;
                push_syntax_colored_member(
                    root_svg,
                    prefix,
                    idx,
                    m_idx,
                    nx + 10.0,
                    my,
                    meth,
                    palette,
                );
                m_idx += 1;
            }
        }
    }

    // Relationships after classes / entities, so keyboard navigation reaches those first.
    let node_ids: Vec<&str> = nodes.iter().map(|n| n.id.as_str()).collect();
    record_edge_targets(root_svg, &edges, &routes, &node_ids);

    (view_width as f32, view_height as f32)
}

#[allow(clippy::too_many_arguments)]
fn push_syntax_colored_member<S: SvgSink>(
    root_svg: &mut S,
    prefix: &str,
    node_idx: usize,
    mem_idx: usize,
    start_x: f64,
    y: f64,
    member: &ParsedClassMember,
    palette: &MermaidPalette,
) {
    let mut cur_x = start_x;
    let style =
        SvgTextStyle { italic: member.is_abstract, underline: member.is_static, rotate_deg: None };

    if let Some(vis) = member.visibility {
        let mut buf = [0u8; 4];
        let vis_str = vis.encode_utf8(&mut buf);
        push_svg_text(
            root_svg,
            &format!("{prefix}_node_mem_vis_{node_idx}_{mem_idx}"),
            cur_x,
            y,
            vis_str,
            "start",
            palette.faint_text,
            "11",
            "400",
            MONO_FONT,
        );
        cur_x += 11.0;
    }

    push_svg_styled_text(
        root_svg,
        &format!("{prefix}_node_mem_{node_idx}_{mem_idx}"),
        cur_x,
        y,
        &member.name_and_params,
        "start",
        palette.node_text,
        "11",
        "400",
        MONO_FONT,
        style,
    );
    cur_x += (estimate_text_display_width(&member.name_and_params) as f64) * MONO_CHAR_W;

    if let Some(ref ty) = member.member_type {
        push_svg_styled_text(
            root_svg,
            &format!("{prefix}_node_mem_type_{node_idx}_{mem_idx}"),
            cur_x,
            y,
            &format!(": {ty}"),
            "start",
            palette.edge_label_text,
            "11",
            "400",
            MONO_FONT,
            style,
        );
    }
}
