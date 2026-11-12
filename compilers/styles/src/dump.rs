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

//! A human-readable listing of a linked screen: the review surface for style changes.

use std::fmt::Write as _;

use crate::cascade::LinkedNode;

/// One block per styled node: its inputs, the rules that matched in cascade order, the resolved
/// base and every interaction combo. Nodes with no style input at all are omitted.
pub fn dump(nodes: &[LinkedNode]) -> String {
    let mut out = String::new();
    for node in nodes {
        let intent = &node.intent;
        let r = &node.resolved;
        if intent.static_classes.is_empty()
            && intent.inline.is_none()
            && r.matched.is_empty()
            && r.states.is_empty()
        {
            continue;
        }
        let indent = "  ".repeat(node.depth.min(12));
        let _ = write!(out, "{indent}#{} {:?}", intent.node_id, intent.node_type);
        if let Some(tag) = intent.tag_name() {
            let _ = write!(out, " <{tag}>");
        }
        if !intent.static_classes.is_empty() {
            let _ = write!(out, " class=\"{}\"", intent.static_classes.join(" "));
        }
        out.push('\n');
        for m in &r.matched {
            let _ = writeln!(
                out,
                "{indent}  rule {} [{:?}, spec {},{}, #{}, {}]",
                m.selector, m.layer, m.specificity.classes, m.specificity.tags, m.order, m.source
            );
        }
        if !r.unmatched_classes.is_empty() {
            let _ = writeln!(
                out,
                "{indent}  unmatched: {}",
                r.unmatched_classes.join(" ")
            );
        }
        for note in &r.notes {
            let _ = writeln!(out, "{indent}  note: {note}");
        }
        let _ = writeln!(out, "{indent}  base: {}", describe(&r.base));
        for (mask, combo) in r.combos.iter().enumerate().skip(1) {
            let names: Vec<&str> = r
                .states
                .iter()
                .enumerate()
                .filter(|(i, _)| mask & (1 << i) != 0)
                .map(|(_, s)| s.name())
                .collect();
            let _ = writeln!(out, "{indent}  :{}: {}", names.join(":"), describe(combo));
        }
    }
    out
}

/// `LayoutStyle` field names by number (`layout.proto`).
const LAYOUT_STYLE_FIELDS: [&str; 46] = [
    "",
    "width",
    "height",
    "min_width",
    "min_height",
    "max_width",
    "max_height",
    "aspect_ratio",
    "direction",
    "layout_direction",
    "justify_content",
    "align_items",
    "align_self",
    "gap",
    "flex_wrap",
    "flex_grow",
    "flex_shrink",
    "padding",
    "margin",
    "background_color",
    "border",
    "radius",
    "outline",
    "box_shadows",
    "opacity",
    "cursor",
    "text_style",
    "css_passthrough",
    "overflow",
    "overflow_x",
    "overflow_y",
    "position",
    "inset",
    "transform",
    "transition_duration_ms",
    "border_sides",
    "background_gradient",
    "z_index",
    "accent_color",
    "transform_origin",
    "background_size",
    "display",
    "justify_items",
    "justify_self",
    "flex_wrap_reverse",
    "flex_reverse",
];

/// One line per style. The proto runtime's `Debug` prints field numbers; top-level fields are
/// named here, nested ones keep their numbers.
pub fn describe(style: &layout_rust_proto::LayoutStyle) -> String {
    let raw = format!("{style:?}");
    let mut out = String::new();
    for line in raw.lines() {
        let named = if line.starts_with(|c: char| c.is_ascii_digit()) {
            let digits: String = line.chars().take_while(char::is_ascii_digit).collect();
            match digits
                .parse::<usize>()
                .ok()
                .and_then(|n| LAYOUT_STYLE_FIELDS.get(n))
            {
                Some(name) if !name.is_empty() => format!("{name}{}", &line[digits.len()..]),
                _ => line.to_string(),
            }
        } else {
            line.trim().to_string()
        };
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&named);
    }
    if out.is_empty() {
        "{}".to_string()
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describe_names_top_level_fields() {
        let mut s = layout_rust_proto::LayoutStyle::new();
        s.height_mut().set_dp(40.0);
        s.set_opacity(0.5);
        let d = describe(&s);
        assert!(d.starts_with("height {"), "{d}");
        assert!(d.contains("opacity: 0.5"), "{d}");
        assert_eq!(describe(&layout_rust_proto::LayoutStyle::new()), "{}");
    }
}
