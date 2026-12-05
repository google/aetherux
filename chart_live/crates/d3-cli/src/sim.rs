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

//! `d3-live sim` / MCP `d3_sim`: drives a compiled chart through a scripted sequence of user
//! interactions (click, hover, zoom, brush, drag, time steps) on one engine session and reports
//! what happened after each step, plus optional snapshots as a filmstrip.
//!
//! ```json
//! [{"type": "click", "targetId": "bar-Q3"},
//!  {"type": "hover", "x": 120, "y": 80},
//!  {"type": "zoom", "cx": 320, "cy": 200, "dk": 1.5},
//!  {"type": "brush", "selection": [50, 220]},
//!  {"type": "drag", "from": [100, 100], "to": [180, 120], "steps": 4},
//!  {"type": "step", "ms": 300},
//!  {"type": "screenshot", "label": "after"}]
//! ```

use d3_live::{D3Engine, D3Patch, D3Pick, D3Scene, Diagnostic, RunRequest};
use serde_json::{json, Value};

/// Most actions one simulation runs.
pub const MAX_ACTIONS: usize = 64;
/// Longest single time step.
const MAX_STEP_MS: f64 = 10_000.0;

/// The result of [`simulate`].
#[derive(Debug, Clone)]
pub struct SimResult {
    /// `{ok, steps: [...], final: {...}}`.
    pub trace: Value,
    /// `(label, svg)` for each `screenshot` action (and the final state when none was taken).
    pub snapshots: Vec<(String, String)>,
}

fn pick_json(p: &D3Pick) -> Value {
    json!({
        "id": p.id, "kind": p.kind, "label": p.label, "tooltip": p.tooltip,
        "from": p.from, "to": p.to, "datum": p.datum,
    })
}

fn behavior_state(scene: &D3Scene, kind: &str, field: &str) -> Value {
    scene
        .behaviors
        .iter()
        .find(|b| b.get("kind").and_then(Value::as_str) == Some(kind))
        .and_then(|b| b.get(field).cloned())
        .unwrap_or(Value::Null)
}

fn num(v: &Value, k: &str) -> Option<f64> {
    v.get(k).and_then(Value::as_f64)
}

fn point(v: &Value, k: &str) -> Option<(f64, f64)> {
    let a = v.get(k)?.as_array()?;
    Some((a.first()?.as_f64()?, a.get(1)?.as_f64()?))
}

/// Resolves an action's `targetId` (a pick id) to the engine node id the event should hit.
fn resolve_target(scene: &D3Scene, action: &Value) -> Result<Option<String>, String> {
    let Some(id) = action.get("targetId").and_then(Value::as_str) else { return Ok(None) };
    scene
        .picks
        .iter()
        .find(|p| p.id == id || p.node_id == id)
        .map(|p| Some(p.node_id.clone()))
        .ok_or_else(|| {
            let known: Vec<&str> = scene.picks.iter().take(12).map(|p| p.id.as_str()).collect();
            format!("no hit target `{id}` (known: {})", known.join(", "))
        })
}

fn event(kind: &str, action: &Value, target: Option<&str>) -> Value {
    let mut ev = json!({"type": kind});
    for k in ["x", "y", "dx", "dy", "cx", "cy", "k", "dk"] {
        if let Some(v) = num(action, k) {
            ev[k] = json!(v);
        }
    }
    if let Some(t) = target {
        ev["targetId"] = json!(t);
    }
    ev
}

/// Runs `req`, then `actions`, on `engine`. Errors in the chart itself come back as `Err`;
/// a bad action stops the run and is reported in the trace.
pub fn simulate(
    engine: &mut D3Engine,
    req: &RunRequest,
    actions: &[Value],
) -> Result<SimResult, Diagnostic> {
    let mut req = req.clone();
    req.scene_id = format!("__sim_{}", req.scene_id);
    let out = engine.run(&req)?;
    let mut scene = out.d3_scene.clone();
    let mut svg = out.svg_markup.clone();
    let mut steps = Vec::new();
    let mut snapshots = Vec::new();
    let mut error: Option<String> = None;
    let mut seen_diags = out.diagnostics.len();

    for (i, action) in actions.iter().take(MAX_ACTIONS).enumerate() {
        let kind = action.get("type").and_then(Value::as_str).unwrap_or("");
        let target = match resolve_target(&scene, action) {
            Ok(t) => t,
            Err(e) => {
                error = Some(format!("step {i}: {e}"));
                break;
            }
        };
        let mut patches: Vec<D3Patch> = Vec::new();
        let result: Result<(), Diagnostic> = (|| {
            match kind {
                "click" | "pointerdown" | "pointerup" => {
                    patches.push(engine.dispatch_json(&req.scene_id, &event(kind, action, target.as_deref()))?);
                }
                "hover" | "pointermove" => {
                    patches.push(engine.dispatch_json(&req.scene_id, &event("pointermove", action, target.as_deref()))?);
                }
                "leave" | "pointerleave" => {
                    patches.push(engine.dispatch_json(&req.scene_id, &event("pointerleave", action, target.as_deref()))?);
                }
                "zoom" => {
                    patches.push(engine.dispatch_json(&req.scene_id, &event("zoom", action, None))?);
                }
                "brush" => {
                    let ev = json!({"type": "brush", "selection": action.get("selection").cloned().unwrap_or(Value::Null)});
                    patches.push(engine.dispatch_json(&req.scene_id, &ev)?);
                }
                "drag" => {
                    let (x0, y0) = point(action, "from").ok_or_else(|| Diagnostic::error("DL100", "drag needs `from: [x, y]`"))?;
                    let (x1, y1) = point(action, "to").ok_or_else(|| Diagnostic::error("DL100", "drag needs `to: [x, y]`"))?;
                    let n = action.get("steps").and_then(Value::as_u64).unwrap_or(4).clamp(1, 32) as usize;
                    let tgt = match target.clone() {
                        Some(t) => Some(t),
                        None => engine
                            .dispatch_json(&req.scene_id, &json!({"type": "pointermove", "x": x0, "y": y0}))?
                            .hit
                            .map(|h| h.node_id),
                    };
                    let with_target = |mut ev: Value| {
                        if let Some(t) = &tgt {
                            ev["targetId"] = json!(t);
                        }
                        ev
                    };
                    patches.push(engine.dispatch_json(&req.scene_id, &with_target(json!({"type": "dragstart", "x": x0, "y": y0})))?);
                    let (mut px, mut py) = (x0, y0);
                    for s in 1..=n {
                        let t = s as f64 / n as f64;
                        let (x, y) = (x0 + (x1 - x0) * t, y0 + (y1 - y0) * t);
                        patches.push(engine.dispatch_json(&req.scene_id, &with_target(json!({"type": "drag", "x": x, "y": y, "dx": x - px, "dy": y - py})))?);
                        (px, py) = (x, y);
                    }
                    patches.push(engine.dispatch_json(&req.scene_id, &with_target(json!({"type": "dragend", "x": x1, "y": y1})))?);
                }
                "step" | "wait" => {
                    let ms = num(action, "ms").or_else(|| num(action, "dtMs")).unwrap_or(16.67).clamp(0.0, MAX_STEP_MS);
                    // Advance in frames so transitions and timers see realistic deltas.
                    let mut left = ms;
                    while left > 0.0 {
                        let dt = left.min(50.0);
                        patches.push(engine.step(&req.scene_id, dt)?);
                        left -= dt;
                    }
                }
                "screenshot" => {}
                other => return Err(Diagnostic::error("DL100", format!("unknown action `{other}`"))),
            }
            Ok(())
        })();
        if let Err(d) = result {
            error = Some(format!("step {i} ({kind}): {}: {}", d.code, d.message));
            break;
        }

        let hit = patches.iter().find_map(|p| p.hit.as_ref()).map(pick_json);
        let mutated = patches.iter().any(|p| p.mutated);
        let emitted: Vec<Value> = patches
            .iter()
            .flat_map(|p| p.emitted.iter())
            .map(|e| json!({"name": e.name, "payload": e.payload}))
            .collect();
        if let Some(last) = patches.last() {
            scene = last.d3_scene.clone();
            svg = last.svg_markup.clone();
        }
        let all_diags: Vec<&Diagnostic> = patches.iter().flat_map(|p| p.diagnostics.iter()).collect();
        let new_diags: Vec<Value> = all_diags.iter().skip(seen_diags.min(all_diags.len())).map(|d| d.to_json()).collect();
        seen_diags = seen_diags.max(all_diags.len());
        if kind == "screenshot" {
            let label = action.get("label").and_then(Value::as_str).map_or_else(|| format!("step {i}"), str::to_string);
            snapshots.push((label, svg.clone()));
        }
        steps.push(json!({
            "index": i,
            "type": kind,
            "hit": hit,
            "mutated": mutated,
            "emitted": emitted,
            "tooltip": scene.tooltip.as_ref().filter(|t| t.visible).map(|t| t.text.clone()),
            "zoomTransform": behavior_state(&scene, "zoom", "zoomTransform"),
            "brushSelection": behavior_state(&scene, "brush", "selection"),
            "activeTweens": scene.tweens.len(),
            "hasTimers": scene.has_timers,
            "diagnostics": new_diags,
        }));
    }
    if actions.len() > MAX_ACTIONS && error.is_none() {
        error = Some(format!("only the first {MAX_ACTIONS} actions ran"));
    }
    if snapshots.is_empty() {
        snapshots.push(("final".to_string(), svg));
    }
    engine.drop_scene(&req.scene_id);
    let trace = json!({
        "ok": error.is_none(),
        "error": error,
        "steps": steps,
        "final": {
            "pickCount": scene.picks.len(),
            "activeTweens": scene.tweens.len(),
            "hasTimers": scene.has_timers,
            "tooltip": scene.tooltip.as_ref().filter(|t| t.visible).map(|t| t.text.clone()),
        },
        "snapshots": snapshots.iter().map(|(l, _)| l.clone()).collect::<Vec<_>>(),
    });
    Ok(SimResult { trace, snapshots })
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Lays `snapshots` (standalone `<svg>` documents of size `w`×`h`) side by side under labels.
pub fn filmstrip_svg(snapshots: &[(String, String)], w: u32, h: u32) -> String {
    const GAP: u32 = 16;
    const LABEL: u32 = 22;
    let n = snapshots.len().max(1) as u32;
    let total_w = n * w + (n + 1) * GAP;
    let total_h = h + LABEL + 2 * GAP;
    let mut out = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{total_w}" height="{total_h}" viewBox="0 0 {total_w} {total_h}"><rect width="{total_w}" height="{total_h}" fill="#f4f4f5"/>"##
    );
    for (i, (label, svg)) in snapshots.iter().enumerate() {
        let x = GAP + i as u32 * (w + GAP);
        out.push_str(&format!(
            r##"<text x="{x}" y="{}" font-family="sans-serif" font-size="13" fill="#18181b">{}</text><rect x="{x}" y="{}" width="{w}" height="{h}" fill="#ffffff" stroke="#d4d4d8"/>"##,
            GAP + 13,
            escape(label),
            GAP + LABEL
        ));
        let body = svg.trim_start().strip_prefix("<svg").unwrap_or(svg);
        out.push_str(&format!(
            r#"<svg x="{x}" y="{}" width="{w}" height="{h}"{}"#,
            GAP + LABEL,
            strip_size_attrs(body)
        ));
    }
    out.push_str("</svg>");
    out
}

/// Drops the root `width`/`height` attributes of an `<svg` tag body so the caller's win.
fn strip_size_attrs(body: &str) -> String {
    let end = body.find('>').unwrap_or(body.len());
    let (head, rest) = body.split_at(end);
    let mut cleaned = String::with_capacity(head.len());
    let mut it = head.split_inclusive('"').peekable();
    // Rebuild the attribute list, skipping width="..." and height="..." pairs.
    let mut skip_value = false;
    while let Some(chunk) = it.next() {
        if skip_value {
            skip_value = false;
            continue;
        }
        let trimmed = chunk.trim_end_matches('"');
        if trimmed.ends_with(" width=") || trimmed.ends_with(" height=") {
            let keep = trimmed.rsplit_once(' ').map_or("", |(a, _)| a);
            cleaned.push_str(keep);
            skip_value = true;
        } else {
            cleaned.push_str(chunk);
        }
    }
    format!("{cleaned}{rest}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use d3_live::EngineOptions;

    const CHART: &str = r##"
        const bars = svg.selectAll("rect").data(data).join("rect")
          .attr("id", d => d.k).attr("x", (d, i) => 20 + i * 60).attr("y", 20)
          .attr("width", 40).attr("height", d => d.v).attr("fill", "#2563eb")
          .on("click", (e, d) => { emit("pick", d.k); d3.select(e.currentTarget).attr("fill", "#f97316"); });
        svg.append("circle").attr("id", "pulse").attr("cx", 300).attr("cy", 60).attr("r", 4)
          .transition().duration(200).attr("r", 20);
    "##;

    #[test]
    fn clicks_targets_steps_time_and_takes_snapshots() {
        let mut engine = D3Engine::new(EngineOptions::default()).unwrap();
        let req = RunRequest::new(CHART).with_data(json!([{"k": "Q1", "v": 50}, {"k": "Q2", "v": 80}]));
        let actions = vec![
            json!({"type": "click", "targetId": "Q2"}),
            json!({"type": "screenshot", "label": "clicked"}),
            json!({"type": "step", "ms": 300}),
            json!({"type": "screenshot", "label": "settled"}),
        ];
        let res = simulate(&mut engine, &req, &actions).unwrap();
        let t = &res.trace;
        assert_eq!(t["ok"], true, "{t}");
        assert_eq!(t["steps"][0]["hit"]["id"], "Q2");
        assert_eq!(t["steps"][0]["emitted"][0]["payload"], "Q2");
        assert_eq!(t["steps"][0]["mutated"], true);
        assert_eq!(t["steps"][2]["activeTweens"], 0);
        assert_eq!(res.snapshots.len(), 2);
        assert!(res.snapshots[0].1.contains("#f97316"));
        let strip = filmstrip_svg(&res.snapshots, 360, 240);
        assert!(strip.contains(">clicked<") && strip.matches("<svg").count() == 3, "{strip}");
    }

    #[test]
    fn unknown_targets_stop_with_a_helpful_error() {
        let mut engine = D3Engine::new(EngineOptions::default()).unwrap();
        let req = RunRequest::new(CHART).with_data(json!([{"k": "Q1", "v": 50}]));
        let res = simulate(&mut engine, &req, &[json!({"type": "click", "targetId": "Q9"})]).unwrap();
        assert_eq!(res.trace["ok"], false);
        assert!(res.trace["error"].as_str().unwrap().contains("known: Q1"));
    }

    #[test]
    fn strips_root_size_attributes() {
        let body = r#" xmlns="http://www.w3.org/2000/svg" width="360" height="240" viewBox="0 0 360 240"><rect width="5"/></svg>"#;
        let s = strip_size_attrs(body);
        assert!(s.starts_with(r#" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 360 240">"#), "{s}");
        assert!(s.contains(r#"<rect width="5"/>"#));
    }
}
