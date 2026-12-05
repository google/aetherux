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

//! Chart from image: a screenshot, slide, sketch or PDF crop becomes an editable, data-bound
//! D3-Live chart. A multimodal model writes the code (and extracts the data when none is
//! given); validation and repair follow; then optional visual turns send a
//! `REFERENCE | RENDER | OVERLAY | DIFF` sheet back to the model and keep the best-scoring
//! candidate.

use serde_json::{json, Value};

use crate::edit::{extract_code, extract_json_block, repair_message, Dialect, Validation, D3_SYSTEM_PROMPT};
use crate::provider::{complete, Message, Part, Provider, Transport};

/// What to recreate.
#[derive(Debug, Clone)]
pub struct ImageRequest {
    /// `(mime, base64)`.
    pub image: (String, String),
    /// Data to bind; `Null` asks the model to extract it from the image.
    pub data: Value,
    /// Extra direction ("dark theme, horizontal bars, add hover tooltips").
    pub prompt: String,
    pub width: u32,
    pub height: u32,
    pub max_repairs: usize,
    /// Visual refinement turns (0-5).
    pub visual_turns: usize,
}

/// A rendered candidate compared with the reference.
#[derive(Debug, Clone)]
pub struct VisualCheck {
    /// The comparison sheet as base64 PNG.
    pub sheet_png_b64: String,
    pub metrics: Value,
    /// Higher is closer (for example the mean of foreground and edge IoU).
    pub score: f64,
}

/// The outcome of [`from_image`].
#[derive(Debug, Clone)]
pub struct ImageResult {
    pub ok: bool,
    pub code: String,
    pub data: Value,
    pub attempts: usize,
    pub diagnostics: Vec<Value>,
    pub metrics: Value,
    /// Score after each visual turn (the first is before any).
    pub scores: Vec<f64>,
    pub error: Option<String>,
}

impl ImageResult {
    pub fn to_json(&self) -> Value {
        json!({
            "ok": self.ok, "code": self.code, "data": self.data, "attempts": self.attempts,
            "diagnostics": self.diagnostics, "metrics": self.metrics, "scores": self.scores, "error": self.error,
        })
    }
}

/// The opening turns of [`from_image`]: the system prompt, then the instructions and the image.
pub fn first_messages(req: &ImageRequest) -> Vec<Message> {
    let has_data = !req.data.is_null() && req.data.as_array().is_none_or(|a| !a.is_empty());
    let mut text = format!(
        "Recreate the chart in this image as D3-Live code for a {}×{} chart.\n",
        req.width, req.height
    );
    if has_data {
        text.push_str(&format!("Bind this data (it is passed as `data`):\n{}\n", crate::edit::describe_data(&req.data)));
    } else {
        text.push_str(
            "Read the values from the image. First reply with the extracted data as a JSON array \
             of row objects in a ```json block (it will be passed as `data`), then the code in a \
             ```js block that reads `data`.\n",
        );
    }
    text.push_str("Match the chart type, orientation, ordering, scales, labels, legend and colors (map colors onto theme.palette when close).\n");
    if !req.prompt.trim().is_empty() {
        text.push_str(&format!("Also: {}\n", req.prompt.trim()));
    }
    vec![
        Message::text("system", D3_SYSTEM_PROMPT),
        Message { role: "user".into(), parts: vec![Part::Text(text), Part::Image(req.image.0.clone(), req.image.1.clone())] },
    ]
}

/// Recreates the chart. `validate(code, data)` checks a candidate; `check(code, data)` renders
/// and compares it with the reference (return `None` to skip visual turns).
pub fn from_image(
    req: &ImageRequest,
    provider: &Provider,
    transport: &dyn Transport,
    validate: &mut dyn FnMut(&str, &Value) -> Validation,
    check: &mut dyn FnMut(&str, &Value) -> Option<VisualCheck>,
) -> ImageResult {
    let mut messages = first_messages(req);
    let mut out = ImageResult {
        ok: false,
        code: String::new(),
        data: req.data.clone(),
        attempts: 0,
        diagnostics: vec![],
        metrics: Value::Null,
        scores: vec![],
        error: None,
    };
    let extract_data = req.data.is_null() || req.data.as_array().is_some_and(Vec::is_empty);

    // Text phase: get a chart that validates.
    for _ in 0..=req.max_repairs {
        out.attempts += 1;
        let reply = match complete(provider, &messages, transport) {
            Ok(r) => r,
            Err(e) => {
                out.error = Some(e);
                return out;
            }
        };
        let code = extract_code(&reply, Dialect::D3);
        if extract_data {
            if let Some(d) = extract_json_block(&reply) {
                out.data = d;
            }
        }
        let v = validate(&code, &out.data);
        out.code = code;
        out.diagnostics = v.diagnostics.clone();
        messages.push(Message::text("assistant", reply));
        if v.ok {
            out.ok = true;
            break;
        }
        let errors: Vec<Value> = v.diagnostics.iter().filter(|d| d["severity"] == "error").cloned().collect();
        messages.push(repair_message(Dialect::D3, &errors, &[]));
    }
    if !out.ok {
        return out;
    }

    // Visual phase: compare and refine, keeping the best.
    let Some(first) = check(&out.code, &out.data) else { return out };
    out.metrics = first.metrics.clone();
    out.scores.push(first.score);
    let mut best = (first.score, out.code.clone(), out.data.clone(), first.metrics.clone(), out.diagnostics.clone());
    let mut last = first;
    for _ in 0..req.visual_turns.min(5) {
        out.attempts += 1;
        messages.push(Message {
            role: "user".into(),
            parts: vec![
                Part::Text(format!(
                    "Here is REFERENCE (target) | RENDER (your chart) / OVERLAY | DIFF (red = different). \
                     Similarity: {}. List the visual discrepancies (type, positions, scales, labels, \
                     colors, missing marks) to yourself, then reply with the corrected complete code in \
                     one ```js block{}.",
                    last.metrics,
                    if extract_data { " (and a ```json block if the data needs fixing)" } else { "" }
                )),
                Part::Image("image/png".into(), last.sheet_png_b64.clone()),
            ],
        });
        let reply = match complete(provider, &messages, transport) {
            Ok(r) => r,
            Err(e) => {
                out.error = Some(e);
                break;
            }
        };
        let code = extract_code(&reply, Dialect::D3);
        let mut data = best.2.clone();
        if extract_data {
            if let Some(d) = extract_json_block(&reply) {
                data = d;
            }
        }
        messages.push(Message::text("assistant", reply));
        let v = validate(&code, &data);
        if !v.ok {
            continue;
        }
        let Some(c) = check(&code, &data) else { break };
        out.scores.push(c.score);
        if c.score > best.0 {
            best = (c.score, code, data, c.metrics.clone(), v.diagnostics.clone());
        }
        last = c;
    }
    (_, out.code, out.data, out.metrics, out.diagnostics) = best;
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::{ApiKind, MockTransport};

    #[test]
    fn extracts_data_repairs_and_keeps_the_best_visual_turn() {
        let t = MockTransport::new([
            "```json\n[{\"k\":\"A\",\"v\":3}]\n```\n```js\nbad(\n```".to_string(),
            "```js\nv1();\n```".to_string(),
            "```js\nv2();\n```".to_string(),
            "```js\nv3();\n```".to_string(),
        ]);
        let p = Provider { kind: ApiKind::OpenAi, endpoint: "http://m".into(), model: "m".into(), api_key: None, temperature: None, max_tokens: 10 };
        let req = ImageRequest {
            image: ("image/png".into(), "AAAA".into()),
            data: Value::Null,
            prompt: String::new(),
            width: 320,
            height: 200,
            max_repairs: 2,
            visual_turns: 2,
        };
        let mut validate = |c: &str, _d: &Value| Validation { ok: !c.contains("bad"), diagnostics: vec![], pick_ids: vec![] };
        let mut check = |c: &str, _d: &Value| {
            let score = if c.contains("v2") { 0.9 } else if c.contains("v3") { 0.7 } else { 0.5 };
            Some(VisualCheck { sheet_png_b64: "PNG".into(), metrics: json!({"score": score}), score })
        };
        let r = from_image(&req, &p, &t, &mut validate, &mut check);
        assert!(r.ok, "{r:?}");
        assert_eq!(r.code, "v2();\n");
        assert_eq!(r.data, json!([{"k": "A", "v": 3}]));
        assert_eq!(r.scores, vec![0.5, 0.9, 0.7]);
        assert_eq!(r.attempts, 4);
        let seen = t.seen.lock().unwrap();
        assert!(seen[0].contains("image_url"), "first turn sends the image");
        assert!(seen[2].contains("REFERENCE"), "visual turn sends the sheet");
    }
}
