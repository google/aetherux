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

//! AI commands on top of [`chart_live_ai`]: `d3-live select`, `d3-live edit`,
//! `d3-live from-image` and MCP `d3_select`, `d3_edit`, `d3_from_image`.
//!
//! Models are bring-your-own: `--provider gemini|openai|anthropic|ollama|mock` and `--model`
//! (or `CHART_LIVE_AI_PROVIDER` / `CHART_LIVE_AI_MODEL`), keys from `GEMINI_API_KEY`,
//! `OPENAI_API_KEY`, `ANTHROPIC_API_KEY` or `CHART_LIVE_AI_KEY`. `mock` replays canned replies
//! (tests and offline evals).

use chart_live_ai::edit::{Constraints, EditRequest, Validation};
use chart_live_ai::image::{ImageRequest, VisualCheck};
use chart_live_ai::{CurlTransport, MockTransport, Provider, Transport};
use d3_live::{D3Pick, RunRequest};
use serde_json::{json, Value};

use crate::mcp::{run_on_worker, validate_on_worker};

/// Default model when none is given.
pub const DEFAULT_MODEL: &str = "gemini-flash-latest";

/// A provider and the transport to reach it.
pub struct ModelConfig {
    pub provider: Provider,
    pub transport: Box<dyn Transport>,
}

/// Resolves `name` / `model` (falling back to the environment), with `mock_replies` for `mock`.
pub fn model_config(name: Option<&str>, model: Option<&str>, mock_replies: Vec<String>) -> Result<ModelConfig, String> {
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
    let name = name.map(str::to_string).or_else(|| env("CHART_LIVE_AI_PROVIDER")).unwrap_or_else(|| "gemini".into());
    let model = model.map(str::to_string).or_else(|| env("CHART_LIVE_AI_MODEL")).unwrap_or_else(|| DEFAULT_MODEL.into());
    if name == "mock" {
        let provider = Provider {
            kind: chart_live_ai::ApiKind::OpenAi,
            endpoint: "mock://".into(),
            model,
            api_key: None,
            temperature: None,
            max_tokens: 8192,
        };
        return Ok(ModelConfig { provider, transport: Box::new(MockTransport::new(mock_replies)) });
    }
    let provider = Provider::from_env(&name, &model)?;
    if provider.api_key.is_none() && !provider.endpoint.starts_with("http://") {
        return Err(format!("no API key for `{name}`: set GEMINI_API_KEY / OPENAI_API_KEY / ANTHROPIC_API_KEY or CHART_LIVE_AI_KEY"));
    }
    Ok(ModelConfig { provider, transport: Box::new(CurlTransport::default()) })
}

fn pick_json(p: &D3Pick) -> Value {
    json!({
        "id": p.id, "kind": p.kind, "label": p.label, "from": p.from, "to": p.to,
        "x": p.x, "y": p.y, "width": p.width, "height": p.height, "datum": p.datum,
    })
}

/// The chart's picks as selection input.
pub fn picks_of(req: &RunRequest) -> Result<Vec<Value>, String> {
    match run_on_worker(req.clone())? {
        Ok(out) => Ok(out.d3_scene.picks.iter().map(pick_json).collect()),
        Err(d) => Err(format!("{}: {}", d.code, d.message)),
    }
}

/// Talk-to-select: offline first, then the model when unsure (if `model` is given).
pub fn select(req: &RunRequest, query: &str, model: Option<&ModelConfig>) -> Result<Value, String> {
    let picks = picks_of(req)?;
    let mut sel = chart_live_ai::select(&picks, query);
    if sel.confidence < 0.7 {
        if let Some(m) = model {
            let msgs = chart_live_ai::edit::select_messages(&picks, query);
            if let Ok(reply) = chart_live_ai::provider::complete(&m.provider, &msgs, m.transport.as_ref()) {
                let llm = chart_live_ai::edit::parse_select_reply(&reply, &picks);
                if !llm.ids.is_empty() || llm.mode == chart_live_ai::SelectMode::Clear {
                    sel = llm;
                }
            }
        }
    }
    let mut out = sel.to_json();
    out["picks"] = Value::Array(picks.into_iter().filter(|p| sel.ids.iter().any(|id| p["id"] == *id)).collect());
    Ok(out)
}

/// Validates `code` with `req`'s inputs, for the AI loops.
pub fn validator(req: &RunRequest) -> impl FnMut(&str) -> Validation + '_ {
    move |code: &str| {
        let mut r = req.clone();
        r.code = code.to_string();
        match validate_on_worker(r) {
            Ok(rep) => Validation {
                ok: rep.ok,
                diagnostics: rep.diagnostics.iter().map(|d| d.to_json()).collect(),
                pick_ids: rep.pick_ids,
            },
            Err(e) => Validation { ok: false, diagnostics: vec![json!({"code": "DL100", "severity": "error", "message": e})], pick_ids: vec![] },
        }
    }
}

/// Edits `req.code` per `instruction` with the selected picks.
pub fn edit(
    req: &RunRequest,
    instruction: &str,
    selection: Vec<Value>,
    constraints: Constraints,
    max_repairs: usize,
    model: &ModelConfig,
) -> Value {
    let er = EditRequest {
        dialect: chart_live_ai::Dialect::D3,
        code: req.code.clone(),
        instruction: instruction.to_string(),
        data: req.data.clone(),
        state: req.state.clone(),
        selection,
        constraints,
        max_repairs,
    };
    let mut v = validator(req);
    chart_live_ai::edit::edit(&er, &model.provider, model.transport.as_ref(), &mut v).to_json()
}

/// Recreates the chart in `image` (path or data URI).
#[cfg(feature = "png")]
pub fn from_image(
    image: &str,
    data: Value,
    prompt: &str,
    (width, height): (u32, u32),
    visual_turns: usize,
    model: &ModelConfig,
) -> Result<Value, String> {
    let (mime, bytes) = crate::compare::load_reference(image)?;
    let req = ImageRequest {
        image: (mime, crate::encode_base64(&bytes)),
        data,
        prompt: prompt.to_string(),
        width,
        height,
        max_repairs: 2,
        visual_turns,
    };
    let base = RunRequest::new("").with_size(width, height);
    let mut validate = |code: &str, data: &Value| {
        let mut r = base.clone();
        r.data = data.clone();
        let v = validator(&r)(code);
        v
    };
    let mut check = |code: &str, data: &Value| -> Option<VisualCheck> {
        let mut r = base.clone();
        r.code = code.to_string();
        r.data = data.clone();
        let out = run_on_worker(r).ok()?.ok()?;
        let cmp = crate::compare::compare(out.svg(), image, width, height).ok()?;
        Some(VisualCheck {
            sheet_png_b64: crate::encode_base64(&cmp.sheet_png),
            metrics: cmp.metrics_json(),
            score: (cmp.foreground_iou + cmp.edge_iou) / 2.0,
        })
    };
    let res = chart_live_ai::image::from_image(&req, &model.provider, model.transport.as_ref(), &mut validate, &mut check);
    Ok(res.to_json())
}

/// The `selection` for an edit: explicit picks, or picks matched by `select_query`.
pub fn resolve_selection(req: &RunRequest, explicit: Option<&Value>, select_query: Option<&str>) -> Result<Vec<Value>, String> {
    if let Some(Value::Array(a)) = explicit {
        // Ids or pick objects; enrich ids with their pick data.
        let picks = picks_of(req)?;
        return Ok(a
            .iter()
            .filter_map(|x| match x {
                Value::String(id) => picks.iter().find(|p| p["id"] == *id).cloned(),
                Value::Object(_) => Some(x.clone()),
                _ => None,
            })
            .collect());
    }
    match select_query {
        Some(q) => Ok(select(req, q, None)?["picks"].as_array().cloned().unwrap_or_default()),
        None => Ok(vec![]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BARS: &str = r##"svg.selectAll("rect").data(data, d => d.k).join("rect")
        .attr("id", d => "bar-" + d.k).attr("x", (d, i) => 20 + i * 60).attr("y", d => 100 - d.v)
        .attr("width", 40).attr("height", d => d.v).attr("fill", theme.accent);
      svg.append("text").attr("x", 10).attr("y", 120).attr("fill", theme.text).text("Revenue");"##;

    fn req() -> RunRequest {
        RunRequest::new(BARS).with_data(json!([{"k": "Q1", "v": 40}, {"k": "Q2", "v": 90}, {"k": "Q3", "v": 65}]))
    }

    #[test]
    fn selects_offline_with_pick_data() {
        let s = select(&req(), "the highest bar", None).unwrap();
        assert_eq!(s["ids"], json!(["bar-Q2"]));
        assert_eq!(s["picks"][0]["datum"]["v"], 90);
    }

    #[test]
    fn edits_with_a_mock_model_and_selection() {
        let fixed = BARS.replace("theme.accent", "d => d.k === \"Q2\" ? theme.palette[1] : theme.accent");
        let m = model_config(Some("mock"), None, vec![format!("```js\n{fixed}\n```\nHighlighted Q2.")]).unwrap();
        let sel = resolve_selection(&req(), None, Some("Q2")).unwrap();
        assert_eq!(sel.len(), 1);
        let r = edit(&req(), "make this orange", sel, Constraints { preserve_picks: vec!["bar-Q2".into()], ..Constraints::default() }, 1, &m);
        assert_eq!(r["applied"], true, "{r}");
        assert_eq!(r["summary"], "Highlighted Q2.");
    }
}
