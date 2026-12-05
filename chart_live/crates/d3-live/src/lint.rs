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

//! Visual, layout and accessibility lint for a compiled D3 chart: the shared
//! [`chart_live_scene::lint_scene`] checks (`DL401`-`DL406`, `DL601`-`DL603`) plus checks that
//! need the retained [`D3Scene`] and the request:
//!
//! * `DL404`: `NaN` / `Infinity` written into SVG attributes (dropped before drawing, so the
//!   scene alone cannot see them).
//! * `DL407`: non-empty `data` passed in but no element bound to data.

use chart_live_scene::{lint_scene, ChartScene, LintOptions, LintSeverity};
use serde_json::Value;

use crate::scene::{D3Scene, D3SceneNode, Diagnostic, Severity};

fn to_diag(code: &str, severity: LintSeverity, message: String, hint: String) -> Diagnostic {
    Diagnostic {
        code: code.to_string(),
        // `info` findings are advisory warnings in the `DL` diagnostic model.
        severity: if severity == LintSeverity::Error { Severity::Error } else { Severity::Warning },
        message,
        hint: Some(hint),
    }
}

fn find_non_finite(node: &D3SceneNode, out: &mut Vec<String>) {
    const GEOMETRY: &[&str] = &[
        "x", "y", "width", "height", "cx", "cy", "r", "rx", "ry", "x1", "y1", "x2", "y2", "d",
        "points", "transform",
    ];
    for (k, v) in &node.attrs {
        let s = match v {
            Value::String(s) => s.as_str(),
            // A NaN number reaches JSON as `null`.
            Value::Null if GEOMETRY.contains(&k.as_str()) => "NaN",
            _ => continue,
        };
        if s.contains("NaN") || s.contains("Infinity") {
            let who = if node.id.is_empty() { node.tag.clone() } else { format!("{}#{}", node.tag, node.id) };
            out.push(format!("{who} {k}=\"{}\"", s.chars().take(24).collect::<String>()));
        }
    }
    for c in &node.children {
        find_non_finite(c, out);
    }
}

fn has_data(data: &Value) -> bool {
    match data {
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
        _ => false,
    }
}

/// Lints a compiled chart. `theme` is the request's theme (`dark` lints against a dark page).
pub fn lint_chart(d3: &D3Scene, scene: &ChartScene, data: &Value, theme: &str) -> Vec<Diagnostic> {
    let opts = LintOptions { dark: theme.eq_ignore_ascii_case("dark"), ..LintOptions::default() };
    let mut out: Vec<Diagnostic> = lint_scene(scene, &opts)
        .into_iter()
        .map(|d| to_diag(d.code, d.severity, d.message, d.hint))
        .collect();

    let mut bad = Vec::new();
    find_non_finite(&d3.tree, &mut bad);
    if !bad.is_empty() && !out.iter().any(|d| d.code == "DL404") {
        let shown: Vec<&str> = bad.iter().take(3).map(String::as_str).collect();
        out.push(to_diag(
            "DL404",
            LintSeverity::Error,
            format!("{} attribute(s) are NaN or infinite ({}).", bad.len(), shown.join(", ")),
            "Guard against undefined datum fields, string numbers (`+d.value`), and zero-span scale domains.".into(),
        ));
    }

    if has_data(data) && d3.bound_nodes == 0 {
        out.push(to_diag(
            "DL407",
            LintSeverity::Warning,
            "`data` was passed in but no element is bound to it.".into(),
            "Draw marks with `svg.selectAll(...).data(data).join(...)` instead of hardcoded values.".into(),
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::{D3Engine, EngineOptions, RunRequest};
    use serde_json::json;

    fn codes(code: &str, data: serde_json::Value) -> Vec<String> {
        let req = RunRequest::new(code).with_data(data);
        let mut engine = D3Engine::new(EngineOptions::default()).expect("engine");
        engine.validate(&req).diagnostics.into_iter().map(|d| d.code).collect()
    }

    #[test]
    fn flags_nan_attributes_and_unused_data() {
        let c = codes(
            r##"svg.append("rect").attr("x", 10).attr("y", 10).attr("width", 20).attr("height", undefined * 2).attr("fill", "#333");
               svg.append("rect").attr("x", 40).attr("y", 10).attr("width", 20).attr("height", 30).attr("fill", "#333");
               svg.append("text").attr("x", 10).attr("y", 80).text("Hardcoded");"##,
            json!([{"v": 1}, {"v": 2}]),
        );
        assert!(c.contains(&"DL404".to_string()), "{c:?}");
        assert!(c.contains(&"DL407".to_string()), "{c:?}");
    }

    #[test]
    fn a_labeled_bound_bar_chart_is_clean() {
        let c = codes(
            r#"const x = d3.scaleBand().domain(data.map(d => d.k)).range([40, width - 20]).padding(0.2);
               const y = d3.scaleLinear().domain([0, 100]).range([height - 30, 20]);
               svg.append("g").attr("transform", `translate(0,${height - 30})`).call(d3.axisBottom(x));
               svg.append("g").attr("transform", "translate(40,0)").call(d3.axisLeft(y).ticks(5));
               svg.selectAll("rect").data(data).join("rect").attr("x", d => x(d.k)).attr("y", d => y(d.v))
                 .attr("width", x.bandwidth()).attr("height", d => y(0) - y(d.v)).attr("fill", theme.accent);"#,
            json!([{"k": "A", "v": 30}, {"k": "B", "v": 70}, {"k": "C", "v": 50}]),
        );
        assert_eq!(c, Vec::<String>::new());
    }
}
