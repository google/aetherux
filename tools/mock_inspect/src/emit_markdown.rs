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

//! Budgeted Markdown summary of a [`MockIr`], ordered by importance for LLM consumption.

use crate::ir::*;

/// Below this a text node's weight is reported as uncertain (`w400?`).
const WEIGHT_CONFIDENT: f32 = 0.5;

/// Heading written by [`to_markdown`].
pub const HEADING: &str = "## Measured Mock Calibration";

fn b4(b: [f32; 4]) -> String {
    format!("[{}, {}, {}, {}]", fmt_num(b[0]), fmt_num(b[1]), fmt_num(b[2]), fmt_num(b[3]))
}

/// Formats a number without a trailing `.0` (one decimal otherwise).
pub fn fmt_num(v: f32) -> String {
    let r = (v * 10.0).round() / 10.0;
    if (r - r.round()).abs() < 0.05 {
        format!("{}", r.round() as i64)
    } else {
        format!("{r:.1}")
    }
}

fn tok(t: &Option<String>) -> String {
    t.as_ref().map(|t| format!(" ({t})")).unwrap_or_default()
}

fn layout_str(l: &Layout, virtual_stack: bool) -> String {
    let p = l.padding_dp;
    let pad = if p.iter().all(|v| (v - p[0]).abs() < 0.05) {
        fmt_num(p[0])
    } else {
        p.iter().map(|v| fmt_num(*v)).collect::<Vec<_>>().join("/")
    };
    let mut s = match l.axis.as_str() {
        "vertical" => "VStack".to_string(),
        "horizontal" => "HStack".to_string(),
        "overlay" => "ZStack (overlap)".to_string(),
        _ => "single child".to_string(),
    };
    if !virtual_stack || p.iter().any(|v| *v > 0.05) {
        s.push_str(&format!(" pad {pad}"));
    }
    if !l.gaps_dp.is_empty() {
        s.push_str(&format!(" gaps {}", l.gaps_dp.iter().map(|g| fmt_num(*g)).collect::<Vec<_>>().join(",")));
    } else if let Some(g) = l.gap_dp {
        s.push_str(&format!(" gap {}", fmt_num(g)));
    }
    if l.axis == "none" {
        s.push_str(&format!(" align-x {} align-y {}", l.align, l.justify));
    } else {
        s.push_str(&format!(" align {}", l.align));
        if l.justify != "start" {
            s.push_str(&format!(" justify {}", l.justify));
        }
        if !l.spacer_before.is_empty() {
            s.push_str(&format!(" spacer-before {:?}", l.spacer_before));
        }
    }
    s
}

/// One-line description of a node for the tree outline.
pub fn node_line(n: &Node) -> String {
    let mut s = format!("{} {}", n.id, match n.kind.as_str() {
        "stack" => "group",
        k => k,
    });
    if let Some(r) = &n.repeat {
        s.push_str(&format!(" x{} {} pitch {}", r.count, r.axis, fmt_num(r.pitch_dp)));
    }
    s.push_str(&format!(" {}", b4(n.bounds_dp)));
    if let Some(f) = &n.fill {
        if n.kind != "frame" || f.kind != "solid" {
            match &f.gradient {
                Some(g) => s.push_str(&format!(
                    " gradient {}deg {}",
                    fmt_num(g.angle_deg),
                    g.stops.iter().map(|st| format!("{} {}%", st.hex, fmt_num(st.offset * 100.0))).collect::<Vec<_>>().join(", ")
                )),
                None => s.push_str(&format!(" fill {}{}", f.hex, tok(&f.token))),
            }
        }
    }
    if let Some(r) = n.radii_dp {
        s.push_str(&format!(" radii {}", r.iter().map(|v| fmt_num(*v)).collect::<Vec<_>>().join("/")));
    } else if let Some(r) = n.radius_dp {
        let min_side = n.bounds_dp[2].min(n.bounds_dp[3]);
        if r >= min_side / 2.0 - 1.0 {
            s.push_str(&format!(" radius {} (full){}", fmt_num(min_side / 2.0), tok(&n.radius_token)));
        } else {
            s.push_str(&format!(" radius {}{}", fmt_num(r), tok(&n.radius_token)));
        }
    }
    if let Some(b) = &n.border {
        s.push_str(&format!(" border {} {}", fmt_num(b.width_dp), b.hex));
    }
    if let Some(sh) = &n.shadow {
        s.push_str(&format!(" shadow y{} blur{} {}", fmt_num(sh.y_dp), fmt_num(sh.blur_dp), sh.color));
    }
    if let Some(t) = &n.text {
        // The `?` qualifies the weight only: sizes are measured from glyph heights.
        let w_mark = if t.weight_confidence < WEIGHT_CONFIDENT { "?" } else { "" };
        s.push_str(&format!(" {} {}sp w{}{} {}{}", t.style, fmt_num(t.font_size_dp), t.font_weight, w_mark, t.color_hex, tok(&t.color_token)));
        if let Some(lh) = t.line_height_dp {
            s.push_str(&format!(" line-height {}", fmt_num(lh)));
        }
        if t.align != "start" {
            s.push_str(&format!(" align {}", t.align));
        }
    }
    if let Some(i) = &n.icon {
        match &i.asset {
            Some(a) => s.push_str(&format!(" asset {a}")),
            None => s.push_str(" unmatched (see crops)"),
        }
        if let Some(t) = &i.tint_hex {
            s.push_str(&format!(" tint {t}{}", tok(&i.tint_token)));
        }
    }
    if let Some(m) = &n.image {
        match &m.asset {
            Some(a) => s.push_str(&format!(" asset {a}")),
            None => s.push_str(" unmatched image"),
        }
        if let Some(f) = &m.fit {
            s.push_str(&format!(" fit {f}"));
        }
    }
    if let Some(sz) = &n.sizing {
        if sz.width == "fill" {
            s.push_str(" width fill");
        }
        if sz.height == "fill" {
            s.push_str(" height fill");
        }
    }
    if let Some(l) = &n.layout {
        if !n.children.is_empty() {
            s.push_str(&format!(" | {}", layout_str(l, n.is_virtual)));
        }
    }
    s
}

fn tree_lines(root: &Node, max_depth: usize) -> (Vec<String>, usize) {
    let mut lines = Vec::new();
    let mut hidden = 0usize;
    root.walk(&mut |n, depth| {
        if depth > max_depth {
            hidden += 1;
        } else {
            lines.push(format!("{}{}", "  ".repeat(depth), node_line(n)));
        }
    });
    (lines, hidden)
}

fn max_depth(root: &Node) -> usize {
    let mut d = 0;
    root.walk(&mut |_, depth| d = d.max(depth));
    d
}

/// Renders the Markdown summary, fitting within approximately `budget_tokens`.
pub fn to_markdown(ir: &MockIr, budget_tokens: usize) -> String {
    let f = &ir.frame;
    let mut head = format!(
        "{HEADING} (`{}x{}dp` @ `{:.2}x` density, `{}x{}px`)\n\n",
        fmt_num(f.width_dp),
        fmt_num(f.height_dp),
        f.scale,
        f.width_px,
        f.height_px
    );
    head.push_str(&format!(
        "- **Frame**: `{}x{}dp`, scale `{}x` ({} confidence, {}), {} mode, canvas `{}`{}{}\n",
        fmt_num(f.width_dp),
        fmt_num(f.height_dp),
        fmt_num(f.scale),
        f.scale_confidence,
        f.scale_source.replace('_', " "),
        f.mode,
        f.canvas_hex,
        tok(&f.canvas_token),
        if f.transparent_canvas { ", transparent export" } else { "" }
    ));

    let mut tail = String::new();
    if !ir.type_styles.is_empty() {
        // Which text nodes use each style, and whether any of them has an
        // uncertain weight.
        let mut members: std::collections::BTreeMap<&str, (Vec<&str>, bool)> = Default::default();
        ir.root.walk(&mut |n, _| {
            if let Some(t) = &n.text {
                let e = members.entry(t.style.as_str()).or_default();
                e.0.push(n.id.as_str());
                e.1 |= t.weight_confidence < WEIGHT_CONFIDENT;
            }
        });
        tail.push_str(&format!(
            "- **Type Styles** (font sizes and line heights are measured from glyph heights, typically within 1sp: use them as written rather than re-estimating sizes from the image; font metrics assumed: {}):\n",
            f.font_family
        ));
        for t in &ir.type_styles {
            let lh = t.line_height_dp.map(|v| format!(", line-height `{}dp`", fmt_num(v))).unwrap_or_default();
            let (ids, uncertain) = members.get(t.id.as_str()).cloned().unwrap_or_default();
            let weight_note = if uncertain { " (weight uncertain: confirm against the spec)" } else { "" };
            let used_by = if ids.is_empty() {
                format!("{} line(s)", t.uses)
            } else {
                format!("used by {}", ids.join(", "))
            };
            tail.push_str(&format!(
                "  - `{}`: `fontSize: {}`{}, `fontWeight: {}`{}{} ({})\n",
                t.id,
                fmt_num(t.font_size_dp),
                lh,
                t.font_weight,
                weight_note,
                tok(&t.token),
                used_by
            ));
        }
    }
    if !ir.palette.is_empty() {
        tail.push_str("- **Palette** (role: color):\n");
        for c in &ir.palette {
            let token = match (&c.token, &c.token_match) {
                (Some(t), Some(m)) => format!(" → `{t}` ({m})"),
                (None, Some(m)) => format!(" ({m})"),
                _ => String::new(),
            };
            tail.push_str(&format!("  - `{}` {}: `{}`{}\n", c.id, c.role, c.hex, token));
        }
    }
    if !ir.assets.is_empty() {
        tail.push_str("- **Assets**:\n");
        for a in &ir.assets {
            if !a.located {
                tail.push_str(&format!("  - `{}` (native `{}x{}px`): not located in the frame(s); inspect the mock manually\n", a.name, a.native_px[0], a.native_px[1]));
                continue;
            }
            let where_ = a.placements.iter().map(|p| {
                let id = p.node_id.as_ref().map(|i| format!("{i} ")).unwrap_or_default();
                format!("{id}`{}`", b4(p.bounds_dp))
            }).collect::<Vec<_>>().join(", ");
            let state = a.located_in_state.as_ref().map(|s| format!(" (visible in state `{s}`)")).unwrap_or_default();
            tail.push_str(&format!("  - `{}` ({}): {}{}\n", a.name, a.role, where_, state));
        }
    }
    if !ir.states.is_empty() {
        tail.push_str("- **States** (element changes vs. the primary frame):\n");
        for s in &ir.states {
            let bbox = s.changed_bbox_dp.map(|b| format!(", changed region `{}`", b4(b))).unwrap_or_default();
            tail.push_str(&format!("  - `{}` → `{}` (`{}x{}dp`){}\n", s.name, s.file, fmt_num(s.viewport_dp[0]), fmt_num(s.viewport_dp[1]), bbox));
            for c in s.changes.iter().take(8) {
                let id = c.id.clone().unwrap_or_else(|| "new".into());
                let ft = match (&c.from, &c.to) {
                    (Some(a), Some(b)) => format!(" `{a}` → `{b}`"),
                    (None, Some(b)) => format!(" `{b}`"),
                    (Some(a), None) => format!(" `{a}`"),
                    _ => String::new(),
                };
                tail.push_str(&format!("    - {id} {} {}{} at `{}`\n", c.kind, c.change, ft, b4(c.bounds_dp)));
            }
        }
    }
    if !ir.responsive.is_empty() {
        tail.push_str("- **Responsive Frames**:\n");
        for r in &ir.responsive {
            tail.push_str(&format!("  - `{}` (`{}x{}dp`): top-level `{}`\n", r.name, fmt_num(r.width_dp), fmt_num(r.height_dp), r.root_axis));
            for n in &r.notes {
                tail.push_str(&format!("    - {n}\n"));
            }
            for e in &r.elements {
                tail.push_str(&format!("    - {} width `{}` ({})\n", e.id, e.width, e.widths_dp.iter().map(|w| fmt_num(*w)).collect::<Vec<_>>().join(" → ")));
            }
        }
    }
    if !ir.ambiguities.is_empty() {
        tail.push_str("- **Ambiguities** (decide explicitly):\n");
        for a in ir.ambiguities.iter().take(10) {
            tail.push_str(&format!("  - `{}`: {}\n", a.id, a.note));
        }
        if ir.ambiguities.len() > 10 {
            tail.push_str(&format!("  - … {} more in JSON\n", ir.ambiguities.len() - 10));
        }
    }
    if !ir.warnings.is_empty() {
        tail.push_str("- **Warnings**:\n");
        for w in &ir.warnings {
            tail.push_str(&format!("  - {w}\n"));
        }
    }

    // Fit the tree outline into whatever budget remains (≈ 4 chars per token).
    let budget_chars = budget_tokens.saturating_mul(4);
    let fixed = head.len() + tail.len() + 120;
    let mut depth = max_depth(&ir.root);
    let (mut lines, mut hidden) = tree_lines(&ir.root, depth);
    while depth > 1 && fixed + lines.iter().map(|l| l.len() + 1).sum::<usize>() > budget_chars {
        depth -= 1;
        (lines, hidden) = tree_lines(&ir.root, depth);
    }
    let mut out = head;
    out.push_str("- **Layout Tree** (dp; IDs match the annotated overlay):\n\n```text\n");
    for l in &lines {
        out.push_str(l);
        out.push('\n');
    }
    if hidden > 0 {
        out.push_str(&format!("… {hidden} deeper node(s) omitted; see `--emit json`\n"));
    }
    out.push_str("```\n\n");
    out.push_str(&tail);
    out
}
