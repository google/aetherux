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

//! The report as JSON, written by hand to keep the crate dependency-free.
//!
//! ```json
//! {"kind":"flowchart","drawn":true,"width":620,"height":180,"nodeCount":3,"edgeCount":2,
//!  "diagnostics":[{"code":"ML103","severity":"warning","line":4,"column":1,
//!                  "message":"...","suggestedFix":null}],
//!  "hits":[{"kind":"node","id":"A","label":"Client","x":40,"y":60,"width":96,"height":36,
//!           "callback":null,"tooltip":null},
//!          {"kind":"slice","id":"Dogs","label":"Dogs","x":138,"y":28,"width":110,"height":110,
//!           "callback":null,"tooltip":null,"polygon":[138,138,138,28,166.47,31.75,...]}]}
//! ```
//!
//! A hit has `"polygon"` only when it has an outline, `"strokeSlop"` only when that outline
//! is an open polyline (see `chart_live_scene::hit`), and `"from"` / `"to"` only for edges
//! (`"kind":"edge"`, with `Options::edge_hits`), so other targets keep their exact JSON.

use std::fmt::Write as _;

use mermaid_live_compiler::numfmt::{push_trimmed_f2, push_u64};

use crate::{kind_name, CompileReport, Hit};

pub(crate) trait HitRecord {
    fn kind(&self) -> &str;
    fn id(&self) -> &str;
    fn label(&self) -> &str;
    fn x(&self) -> f64;
    fn y(&self) -> f64;
    fn width(&self) -> f64;
    fn height(&self) -> f64;
    fn callback(&self) -> Option<&str>;
    fn tooltip(&self) -> Option<&str>;
    fn polygon(&self) -> &[f64];
    fn stroke_slop(&self) -> f64;
    fn from(&self) -> Option<&str>;
    fn to(&self) -> Option<&str>;
}

impl HitRecord for Hit {
    fn kind(&self) -> &str {
        &self.kind
    }
    fn id(&self) -> &str {
        &self.id
    }
    fn label(&self) -> &str {
        &self.label
    }
    fn x(&self) -> f64 {
        self.x
    }
    fn y(&self) -> f64 {
        self.y
    }
    fn width(&self) -> f64 {
        self.width
    }
    fn height(&self) -> f64 {
        self.height
    }
    fn callback(&self) -> Option<&str> {
        self.callback.as_deref()
    }
    fn tooltip(&self) -> Option<&str> {
        self.tooltip.as_deref()
    }
    fn polygon(&self) -> &[f64] {
        &self.polygon
    }
    fn stroke_slop(&self) -> f64 {
        self.stroke_slop
    }
    fn from(&self) -> Option<&str> {
        self.from.as_deref()
    }
    fn to(&self) -> Option<&str> {
        self.to.as_deref()
    }
}

pub(crate) fn report<H: HitRecord>(report: &CompileReport, hits: &[H]) -> String {
    let mut out = String::with_capacity(256 + hits.len() * 128);
    out.push_str("{\"kind\":\"");
    out.push_str(kind_name(report.kind));
    out.push_str("\",\"drawn\":");
    out.push_str(if report.drawn { "true" } else { "false" });
    out.push_str(",\"width\":");
    push_trimmed_f2(&mut out, f64::from(report.width));
    out.push_str(",\"height\":");
    push_trimmed_f2(&mut out, f64::from(report.height));
    out.push_str(",\"nodeCount\":");
    push_u64(&mut out, report.node_count as u64);
    out.push_str(",\"edgeCount\":");
    push_u64(&mut out, report.edge_count as u64);
    out.push_str(",\"diagnostics\":[");
    for (i, d) in report.diagnostics.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"code\":\"");
        out.push_str(d.code);
        out.push_str("\",\"severity\":\"");
        out.push_str(d.severity.as_str());
        out.push_str("\",\"line\":");
        push_u64(&mut out, d.line as u64);
        out.push_str(",\"column\":");
        push_u64(&mut out, d.column as u64);
        out.push_str(",\"message\":");
        string(&mut out, &d.message);
        out.push_str(",\"suggestedFix\":");
        opt_string(&mut out, d.suggested_fix.as_deref());
        out.push('}');
    }
    out.push_str("],\"hits\":[");
    for (i, h) in hits.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"kind\":");
        string(&mut out, h.kind());
        out.push_str(",\"id\":");
        string(&mut out, h.id());
        out.push_str(",\"label\":");
        string(&mut out, h.label());
        out.push_str(",\"x\":");
        push_trimmed_f2(&mut out, h.x());
        out.push_str(",\"y\":");
        push_trimmed_f2(&mut out, h.y());
        out.push_str(",\"width\":");
        push_trimmed_f2(&mut out, h.width());
        out.push_str(",\"height\":");
        push_trimmed_f2(&mut out, h.height());
        out.push_str(",\"callback\":");
        opt_string(&mut out, h.callback());
        out.push_str(",\"tooltip\":");
        opt_string(&mut out, h.tooltip());
        let outline = h.polygon();
        let outline = &outline[..outline.len() & !1];
        if !outline.is_empty() {
            out.push_str(",\"polygon\":[");
            for (k, v) in outline.iter().enumerate() {
                if k > 0 {
                    out.push(',');
                }
                push_trimmed_f2(&mut out, *v);
            }
            out.push(']');
            if h.stroke_slop() > 0.0 && h.stroke_slop().is_finite() {
                out.push_str(",\"strokeSlop\":");
                push_trimmed_f2(&mut out, h.stroke_slop());
            }
        }
        if let (Some(from), Some(to)) = (h.from(), h.to()) {
            out.push_str(",\"from\":");
            string(&mut out, from);
            out.push_str(",\"to\":");
            string(&mut out, to);
        }
        out.push('}');
    }
    out.push_str("]}");
    out
}

/// A finite number with at most two decimals (`12`, `12.5`); 0 for non-finite.
#[cfg(test)]
fn num(v: f64) -> String {
    mermaid_live_compiler::numfmt::fmt_trimmed_f2(v)
}

fn opt_string(out: &mut String, s: Option<&str>) {
    match s {
        Some(s) => string(out, s),
        None => out.push_str("null"),
    }
}

fn string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\u{2028}' || c == '\u{2029}' => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{render, Options};

    #[test]
    fn numbers_and_strings_are_valid_json() {
        assert_eq!(num(12.0), "12");
        assert_eq!(num(12.345), "12.35");
        assert_eq!(num(-0.001), "0");
        assert_eq!(num(f64::NAN), "0");
        let mut s = String::new();
        string(&mut s, "a\"b\\c\nd\u{1}\u{2028}");
        assert_eq!(s, "\"a\\\"b\\\\c\\nd\\u0001\\u2028\"");
    }

    #[test]
    fn the_report_names_everything_a_host_reads() {
        let out = render("flowchart TD\n  A[Say hi] --> B\n  ??? what\n", &Options::default());
        let json = out.report_json();
        assert!(json.starts_with("{\"kind\":\"flowchart\",\"drawn\":true,"), "{json}");
        assert!(json.contains("\"nodeCount\":"), "{json}");
        assert!(json.contains("\"code\":\"ML103\",\"severity\":\"warning\",\"line\":3"), "{json}");
        assert!(json.contains("\"id\":\"A\",\"label\":\"Say hi\""), "{json}");
        assert!(json.ends_with("]}"));
        assert!(!json.contains("\"polygon\""), "rectangles have no outline: {json}");
    }

    #[test]
    fn outlined_hits_carry_their_polygon() {
        let out = render("flowchart TD\n  A{Ok?} --> B[Done]\n", &Options::default());
        let json = out.report_json();
        let a = json.find("\"id\":\"A\"").unwrap();
        let b = json.find("\"id\":\"B\"").unwrap();
        let (a_json, b_json) =
            if a < b { (&json[a..b], &json[b..]) } else { (&json[a..], &json[b..a]) };
        assert!(a_json.contains(",\"polygon\":["), "{json}");
        assert!(!a_json.contains("strokeSlop"), "{json}");
        assert!(!b_json.contains("polygon"), "{json}");
        let pie = render("pie\n  \"Dogs\" : 3\n  \"Cats\" : 1\n", &Options::default());
        assert_eq!(pie.report_json().matches("\"polygon\":[").count(), 2);
    }

    struct Fake(Vec<f64>, f64);
    impl HitRecord for Fake {
        fn kind(&self) -> &str {
            "message"
        }
        fn id(&self) -> &str {
            "m"
        }
        fn label(&self) -> &str {
            ""
        }
        fn x(&self) -> f64 {
            0.0
        }
        fn y(&self) -> f64 {
            0.0
        }
        fn width(&self) -> f64 {
            10.0
        }
        fn height(&self) -> f64 {
            4.0
        }
        fn callback(&self) -> Option<&str> {
            None
        }
        fn tooltip(&self) -> Option<&str> {
            None
        }
        fn polygon(&self) -> &[f64] {
            &self.0
        }
        fn stroke_slop(&self) -> f64 {
            self.1
        }
        fn from(&self) -> Option<&str> {
            None
        }
        fn to(&self) -> Option<&str> {
            None
        }
    }

    #[test]
    fn polylines_carry_their_slop_and_odd_outlines_drop_the_extra_float() {
        let report = crate::validate("flowchart TD\n  A\n", &Options::default());
        let json = super::report(&report, &[Fake(vec![0.0, 2.0, 10.0, 2.0, 99.0], 2.0)]);
        assert!(json.contains(",\"polygon\":[0,2,10,2],\"strokeSlop\":2}"), "{json}");
        let json = super::report(&report, &[Fake(vec![0.0], f64::NAN)]);
        assert!(!json.contains("polygon") && !json.contains("strokeSlop"), "{json}");
    }
}
