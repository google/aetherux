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

//! "Tap & Speak" voice sessions: the setup messages for Gemini Live (`BidiGenerateContent`) and
//! OpenAI-compatible Realtime WebSockets, the chart tools a voice model may call, the context a
//! session starts with (selected marks, brushed range), and the mapping from a tool call to a
//! host action. Audio and sockets belong to the host; this module is pure.

use serde_json::{json, Value};

/// The tools a voice model may call.
pub fn tool_declarations() -> Value {
    json!([
        {
            "name": "select_marks",
            "description": "Select chart marks or edges by description, e.g. 'Q3 and Q4', 'the top 3 bars', 'edges from API', 'clear'.",
            "parameters": {"type": "object", "properties": {"query": {"type": "string"}}, "required": ["query"]}
        },
        {
            "name": "edit_chart",
            "description": "Change the chart: style, chart type, labels, annotations, sorting, filters. Refers to the current selection when the user says this/these/it.",
            "parameters": {"type": "object", "properties": {"instruction": {"type": "string"}}, "required": ["instruction"]}
        },
        {
            "name": "describe_selection",
            "description": "Get the selected marks with their data values, to answer questions about them.",
            "parameters": {"type": "object", "properties": {}}
        },
        {
            "name": "undo_edit",
            "description": "Undo the last chart edit.",
            "parameters": {"type": "object", "properties": {}}
        }
    ])
}

/// The system instruction for a session over a chart with `context` (see [`context_text`]).
pub fn instructions(context: &str) -> String {
    format!(
        "You are a voice assistant for an interactive chart. Answer questions about the data \
         briefly and concretely, using describe_selection for the selected marks. Use select_marks \
         to highlight what the user names, edit_chart to change the chart, undo_edit to revert. \
         Speak numbers naturally.\n\n{context}"
    )
}

/// What the session knows at start: the chart, the selection (with data) and any brushed range.
pub fn context_text(title: &str, selection: &[Value], brush: &Value) -> String {
    let mut out = format!("Chart: {}\n", if title.is_empty() { "untitled" } else { title });
    if selection.is_empty() {
        out.push_str("Nothing is selected.\n");
    } else {
        out.push_str("Selected:\n");
        for p in selection.iter().take(24) {
            let s = |k: &str| p.get(k).and_then(Value::as_str).unwrap_or("");
            out.push_str(&format!("- {} {}", s("id"), s("label")));
            if !s("from").is_empty() {
                out.push_str(&format!(" ({} → {})", s("from"), s("to")));
            }
            if let Some(d) = p.get("datum").filter(|d| !d.is_null()) {
                out.push_str(&format!(" {d}"));
            }
            out.push('\n');
        }
    }
    if !brush.is_null() {
        out.push_str(&format!("Brushed range: {brush}\n"));
    }
    out
}

/// The Gemini Live `setup` message.
pub fn gemini_live_setup(model: &str, context: &str, voice: Option<&str>) -> Value {
    let mut gen = json!({"responseModalities": ["AUDIO"]});
    if let Some(v) = voice {
        gen["speechConfig"] = json!({"voiceConfig": {"prebuiltVoiceConfig": {"voiceName": v}}});
    }
    json!({
        "setup": {
            "model": if model.starts_with("models/") { model.to_string() } else { format!("models/{model}") },
            "generationConfig": gen,
            "systemInstruction": {"parts": [{"text": instructions(context)}]},
            "tools": [{"functionDeclarations": tool_declarations()}],
            "inputAudioTranscription": {},
            "outputAudioTranscription": {}
        }
    })
}

/// The OpenAI-compatible Realtime `session.update` message.
pub fn realtime_session_update(model: &str, context: &str, voice: Option<&str>) -> Value {
    let tools: Vec<Value> = tool_declarations()
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|t| json!({"type": "function", "name": t["name"], "description": t["description"], "parameters": t["parameters"]}))
        .collect();
    json!({
        "type": "session.update",
        "session": {
            "model": model,
            "instructions": instructions(context),
            "voice": voice.unwrap_or("alloy"),
            "modalities": ["audio", "text"],
            "input_audio_transcription": {"model": "whisper-1"},
            "turn_detection": {"type": "server_vad"},
            "tools": tools,
            "tool_choice": "auto"
        }
    })
}

/// A host action for a tool call (`{name, args}` from either protocol), or an error.
pub fn tool_action(name: &str, args: &Value) -> Result<Value, String> {
    let s = |k: &str| args.get(k).and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty());
    match name {
        "select_marks" => Ok(json!({"action": "select", "query": s("query").ok_or("select_marks needs `query`")?})),
        "edit_chart" => Ok(json!({"action": "edit", "instruction": s("instruction").ok_or("edit_chart needs `instruction`")?})),
        "describe_selection" => Ok(json!({"action": "describe"})),
        "undo_edit" => Ok(json!({"action": "undo"})),
        other => Err(format!("unknown tool `{other}`")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setups_carry_tools_and_context() {
        let ctx = context_text("Revenue", &[json!({"id": "bar-Q3", "label": "Q3", "datum": {"v": 91}})], &json!([10, 20]));
        assert!(ctx.contains("- bar-Q3 Q3 {\"v\":91}") && ctx.contains("Brushed range: [10,20]"));
        let g = gemini_live_setup("gemini-live-2.5-flash", &ctx, Some("Puck"));
        assert_eq!(g["setup"]["model"], "models/gemini-live-2.5-flash");
        assert_eq!(g["setup"]["tools"][0]["functionDeclarations"].as_array().unwrap().len(), 4);
        assert!(g["setup"]["systemInstruction"]["parts"][0]["text"].as_str().unwrap().contains("bar-Q3"));
        let o = realtime_session_update("gpt-realtime", &ctx, None);
        assert_eq!(o["session"]["tools"][0]["type"], "function");
    }

    #[test]
    fn maps_tool_calls_to_actions() {
        assert_eq!(tool_action("select_marks", &json!({"query": "Q3"})).unwrap(), json!({"action": "select", "query": "Q3"}));
        assert_eq!(tool_action("undo_edit", &json!({})).unwrap()["action"], "undo");
        assert!(tool_action("edit_chart", &json!({})).is_err());
        assert!(tool_action("rm", &json!({})).is_err());
    }
}
