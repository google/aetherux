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

//! Benchmark reports: `results.json`, `report.md` and an `index.html` gallery of renders.

use crate::runner::{Arm, Cell, RunOptions, JUDGE_DIMENSIONS};
use crate::symbols;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::Path;

fn pct(n: usize, d: usize) -> String {
    if d == 0 {
        "-".into()
    } else {
        format!("{n} ({:.0}%)", n as f64 * 100.0 / d as f64)
    }
}

/// Which bucket a cell belongs to.
fn bucket(c: &Cell) -> &'static str {
    match c.kind.as_str() {
        "edit" => "edit",
        "image" => "image",
        _ if c.family == "interactive" => "interactive",
        _ => "static",
    }
}

fn arm_cells(cells: &[Cell], arm: Arm) -> Vec<&Cell> {
    cells.iter().filter(|c| c.arm == arm).collect()
}

fn judge_mean(cells: &[&Cell], key: &str) -> Option<f64> {
    let v: Vec<f64> = cells.iter().filter_map(|c| c.judge.as_ref()?.get(key)?.as_f64()).collect();
    (!v.is_empty()).then(|| (v.iter().sum::<f64>() / v.len() as f64 * 100.0).round() / 100.0)
}

/// The machine-readable summary.
pub fn summarize(cells: &[Cell], namespace: &BTreeSet<String>, opts: &RunOptions) -> Value {
    let mut arms = Vec::new();
    for &arm in &opts.arms {
        let cs = arm_cells(cells, arm);
        let n = cs.len();
        let first = cs.iter().filter(|c| c.first.passed).count();
        let fin = cs.iter().filter(|c| c.final_report().passed).count();
        let lint_clean = cs.iter().filter(|c| c.final_report().passed && c.final_report().lint.is_empty()).count();
        let mut buckets = json!({});
        for b in ["static", "interactive", "edit", "image"] {
            let bc: Vec<&&Cell> = cs.iter().filter(|c| bucket(c) == b).collect();
            if !bc.is_empty() {
                buckets[b] = json!({
                    "tasks": bc.len(),
                    "first": bc.iter().filter(|c| c.first.passed).count(),
                    "final": bc.iter().filter(|c| c.final_report().passed).count(),
                });
            }
        }
        let mut judge = json!({});
        for d in JUDGE_DIMENSIONS.iter().chain(["mean"].iter()) {
            if let Some(m) = judge_mean(&cs, d) {
                judge[*d] = json!(m);
            }
        }
        let codes: Vec<&str> =
            cs.iter().flat_map(|c| [c.first_code.as_str(), c.code.as_str()]).collect();
        let (used, missing) = symbols::coverage(codes, namespace);
        arms.push(json!({
            "arm": arm.name(),
            "tasks": n,
            "first_pass": first,
            "final_pass": fin,
            "lint_clean": lint_clean,
            "errors": cs.iter().filter(|c| c.error.is_some()).count(),
            "buckets": buckets,
            "judge": judge,
            "d3_members_used": used.len(),
            "missing_d3_members": missing.iter().map(|(n, c)| json!([n, c])).collect::<Vec<_>>(),
            "seconds": (cs.iter().map(|c| c.seconds).sum::<f64>() * 10.0).round() / 10.0,
        }));
    }
    json!({
        "provider": opts.provider,
        "model": opts.model,
        "judge_model": opts.judge_model.as_ref().or(opts.model.as_ref()),
        "repair": opts.repair,
        "judge": opts.judge,
        "engine_d3_members": namespace.len(),
        "arms": arms,
    })
}

fn markdown(cells: &[Cell], summary: &Value) -> String {
    let mut md = String::new();
    let _ = writeln!(md, "# D3-Live eval report\n");
    let _ = writeln!(
        md,
        "Provider `{}`, model `{}`, repair {}, judge {}. Engine `d3` members: {}.\n",
        summary["provider"].as_str().unwrap_or(""),
        summary["model"].as_str().unwrap_or("default"),
        summary["repair"],
        summary["judge"],
        summary["engine_d3_members"]
    );
    let _ = writeln!(md, "| Arm | Tasks | First-try pass | After repair | Lint-clean pass | Judge mean | Errors |");
    let _ = writeln!(md, "| --- | ---: | ---: | ---: | ---: | ---: | ---: |");
    let arms = summary["arms"].as_array().cloned().unwrap_or_default();
    for a in &arms {
        let n = a["tasks"].as_u64().unwrap_or(0) as usize;
        let u = |k: &str| a[k].as_u64().unwrap_or(0) as usize;
        let _ = writeln!(
            md,
            "| {} | {n} | {} | {} | {} | {} | {} |",
            a["arm"].as_str().unwrap_or(""),
            pct(u("first_pass"), n),
            pct(u("final_pass"), n),
            pct(u("lint_clean"), n),
            a["judge"]["mean"].as_f64().map_or("-".into(), |m| format!("{m:.2}")),
            u("errors")
        );
    }

    let _ = writeln!(md, "\n## By bucket (first try → after repair)\n");
    let _ = writeln!(md, "| Bucket | {} |", arms.iter().map(|a| a["arm"].as_str().unwrap_or("")).collect::<Vec<_>>().join(" | "));
    let _ = writeln!(md, "| --- |{}", " ---: |".repeat(arms.len()));
    for b in ["static", "interactive", "edit", "image"] {
        let row: Vec<String> = arms
            .iter()
            .map(|a| {
                let x = &a["buckets"][b];
                if x.is_null() {
                    "-".into()
                } else {
                    format!("{}/{} → {}/{}", x["first"], x["tasks"], x["final"], x["tasks"])
                }
            })
            .collect();
        let _ = writeln!(md, "| {b} | {} |", row.join(" | "));
    }

    if arms.iter().any(|a| a["judge"]["mean"].is_number()) {
        let _ = writeln!(md, "\n## VLM judge (1-5)\n");
        let _ = writeln!(md, "| Arm | {} |", JUDGE_DIMENSIONS.join(" | "));
        let _ = writeln!(md, "| --- |{}", " ---: |".repeat(JUDGE_DIMENSIONS.len()));
        for a in &arms {
            let row: Vec<String> = JUDGE_DIMENSIONS
                .iter()
                .map(|d| a["judge"][*d].as_f64().map_or("-".into(), |m| format!("{m:.2}")))
                .collect();
            let _ = writeln!(md, "| {} | {} |", a["arm"].as_str().unwrap_or(""), row.join(" | "));
        }
    }

    let _ = writeln!(md, "\n## Missing D3 members (calls the engine does not provide)\n");
    let mut any_missing = false;
    for a in &arms {
        let miss = a["missing_d3_members"].as_array().cloned().unwrap_or_default();
        if miss.is_empty() {
            continue;
        }
        any_missing = true;
        let list: Vec<String> = miss.iter().map(|m| format!("`d3.{}` ×{}", m[0].as_str().unwrap_or(""), m[1])).collect();
        let _ = writeln!(md, "- **{}**: {}", a["arm"].as_str().unwrap_or(""), list.join(", "));
    }
    if !any_missing {
        let _ = writeln!(md, "None.");
    }

    let _ = writeln!(md, "\n## Tasks\n");
    let _ = writeln!(md, "| Task | Bucket | Arm | First | Final | Lint | Judge | Notes |");
    let _ = writeln!(md, "| --- | --- | --- | :---: | :---: | ---: | ---: | --- |");
    for c in cells {
        let mark = |b: bool| if b { "✅" } else { "❌" };
        let fin = c.final_report();
        let note = c
            .error
            .clone()
            .or_else(|| fin.failures.first().cloned())
            .unwrap_or_default()
            .replace('|', "\\|")
            .chars()
            .take(140)
            .collect::<String>();
        let _ = writeln!(
            md,
            "| {} | {} | {} | {} | {} | {} | {} | {} |",
            c.task,
            bucket(c),
            c.arm.name(),
            mark(c.first.passed),
            if c.repaired.is_some() { mark(fin.passed) } else { "·" },
            fin.lint.len(),
            c.judge.as_ref().and_then(|j| j["mean"].as_f64()).map_or("-".into(), |m| format!("{m:.2}")),
            note
        );
    }
    md
}

fn html(cells: &[Cell], opts_arms: &[String]) -> String {
    let mut h = String::from(
        "<!doctype html><meta charset=utf-8><title>D3-Live evals</title>\
         <style>body{font:13px system-ui;margin:16px}table{border-collapse:collapse}\
         td,th{border:1px solid #ddd;padding:6px;vertical-align:top}img{width:280px}\
         .p{color:#15803d}.f{color:#b91c1c}</style><h1>D3-Live evals</h1><table><tr><th>Task</th>",
    );
    for a in opts_arms {
        let _ = write!(h, "<th>{a}</th>");
    }
    h.push_str("</tr>");
    let mut tasks: Vec<&str> = cells.iter().map(|c| c.task.as_str()).collect();
    tasks.dedup();
    for t in tasks {
        let _ = write!(h, "<tr><td>{t}</td>");
        for a in opts_arms {
            match cells.iter().find(|c| c.task == t && c.arm.name() == a) {
                Some(c) => {
                    let ok = c.final_report().passed;
                    let _ = write!(
                        h,
                        "<td><img src=\"{a}/{t}.png\" alt=\"\"><div class={}>{}</div></td>",
                        if ok { "p" } else { "f" },
                        if ok { "pass" } else { "fail" }
                    );
                }
                None => h.push_str("<td></td>"),
            }
        }
        h.push_str("</tr>");
    }
    h.push_str("</table>");
    h
}

/// Writes `results.json`, `report.md`, `index.html` and each cell's code under `out`; returns
/// the Markdown.
pub fn write(out: &Path, cells: &[Cell], summary: &Value) -> Result<String, String> {
    let io = |e: std::io::Error| e.to_string();
    std::fs::create_dir_all(out).map_err(io)?;
    for c in cells {
        let dir = out.join(c.arm.name());
        std::fs::create_dir_all(&dir).map_err(io)?;
        std::fs::write(dir.join(format!("{}.js", c.task)), &c.code).map_err(io)?;
        if c.repaired.is_some() {
            std::fs::write(dir.join(format!("{}.first.js", c.task)), &c.first_code).map_err(io)?;
        }
    }
    let results = json!({"summary": summary, "cells": cells});
    std::fs::write(out.join("results.json"), serde_json::to_string_pretty(&results).map_err(|e| e.to_string())?)
        .map_err(io)?;
    let md = markdown(cells, summary);
    std::fs::write(out.join("report.md"), &md).map_err(io)?;
    let arms: Vec<String> = summary["arms"]
        .as_array()
        .map(|a| a.iter().filter_map(|x| x["arm"].as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    std::fs::write(out.join("index.html"), html(cells, &arms)).map_err(io)?;
    Ok(md)
}
