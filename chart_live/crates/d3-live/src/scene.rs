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

//! Retained `D3Scene`, `D3Patch`, request/response, and diagnostic types shared across standalone
//! CLI, mobile FFI, build-time Tier-1 compilers, and server JIT.

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};

/// Diagnostic severity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
        }
    }
}

/// Structured diagnostic (`DL1xx` syntax/runtime, `DL2xx` limits, `DL3xx` unsupported API).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub code: String,
    pub severity: Severity,
    pub message: String,
    pub hint: Option<String>,
}

impl Diagnostic {
    pub fn error(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self { code: code.into(), severity: Severity::Error, message: message.into(), hint: None }
    }

    /// Maps `DL3xx` unsupported-feature codes to `AE3003` and syntax/runtime/limit codes to
    /// `AE3002`, matching `chart_live` convention.
    pub fn aether_code(&self) -> &'static str {
        if self.code.starts_with("DL3") {
            "AE3003"
        } else {
            "AE3002"
        }
    }

    pub fn from_json(v: &Value) -> Self {
        let code = v.get("code").and_then(Value::as_str).unwrap_or("DL102").to_string();
        let sev = match v.get("severity").and_then(Value::as_str) {
            Some("warning") => Severity::Warning,
            _ => Severity::Error,
        };
        let message = v.get("message").and_then(Value::as_str).unwrap_or("D3 error").to_string();
        let hint = v.get("hint").and_then(Value::as_str).map(str::to_string);
        Self { code, severity: sev, message, hint }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("code".into(), Value::String(self.code.clone()));
        m.insert("severity".into(), Value::String(self.severity.as_str().into()));
        m.insert("message".into(), Value::String(self.message.clone()));
        if let Some(ref h) = self.hint {
            m.insert("hint".into(), Value::String(h.clone()));
        }
        Value::Object(m)
    }
}

/// Interactive mark in the scene's pick index.
#[derive(Debug, Clone, PartialEq)]
pub struct D3Pick {
    pub id: String,
    pub node_id: String,
    pub kind: String,
    pub label: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub polygon: Vec<f64>,
    pub stroke_slop: f64,
    pub tooltip: Option<String>,
    pub events: Vec<String>,
    pub datum: Option<Value>,
    /// An edge's source id (`kind == "edge"`).
    pub from: Option<String>,
    /// An edge's target id (`kind == "edge"`).
    pub to: Option<String>,
}

impl D3Pick {
    pub fn from_json(v: &Value) -> Self {
        let str_f = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let num_f = |k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(0.0);
        let polygon = v
            .get("polygon")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().filter_map(Value::as_f64).collect())
            .unwrap_or_default();
        let events = v
            .get("events")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_default();
        Self {
            id: str_f("id"),
            node_id: str_f("nodeId"),
            kind: {
                let k = str_f("kind");
                if k.is_empty() {
                    "mark".into()
                } else {
                    k
                }
            },
            label: str_f("label"),
            x: num_f("x"),
            y: num_f("y"),
            width: num_f("width"),
            height: num_f("height"),
            polygon,
            stroke_slop: num_f("strokeSlop"),
            tooltip: v.get("tooltip").and_then(Value::as_str).map(str::to_string),
            events,
            datum: v.get("datum").cloned(),
            from: v.get("from").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string),
            to: v.get("to").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string),
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "nodeId": self.node_id,
            "kind": self.kind,
            "label": self.label,
            "x": self.x,
            "y": self.y,
            "width": self.width,
            "height": self.height,
            "polygon": self.polygon,
            "strokeSlop": self.stroke_slop,
            "tooltip": self.tooltip,
            "events": self.events,
            "datum": self.datum,
            "from": self.from,
            "to": self.to,
        })
    }
}

/// Declarative attribute/style tween entry emitted by `selection.transition()`.
#[derive(Debug, Clone, PartialEq)]
pub struct D3Tween {
    pub target_id: String,
    pub kind: String,
    pub name: String,
    pub from: String,
    pub to: String,
    pub duration_ms: f64,
    pub delay_ms: f64,
    pub ease: String,
}

impl D3Tween {
    pub fn from_json(v: &Value) -> Self {
        let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let n = |k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(0.0);
        Self {
            target_id: s("targetId"),
            kind: s("kind"),
            name: s("name"),
            from: s("from"),
            to: s("to"),
            duration_ms: n("durationMs"),
            delay_ms: n("delayMs"),
            ease: s("ease"),
        }
    }
}

/// Clipped tooltip overlay state captured from `d3.select("body").append("div")`.
#[derive(Debug, Clone, PartialEq)]
pub struct D3Tooltip {
    pub visible: bool,
    pub text: String,
    pub x: f64,
    pub y: f64,
}

impl D3Tooltip {
    pub fn from_json(v: &Value) -> Option<Self> {
        let obj = v.as_object()?;
        Some(Self {
            visible: obj.get("visible").and_then(Value::as_bool).unwrap_or(false),
            text: obj.get("text").and_then(Value::as_str).unwrap_or("").to_string(),
            x: obj.get("x").and_then(Value::as_f64).unwrap_or(0.0),
            y: obj.get("y").and_then(Value::as_f64).unwrap_or(0.0),
        })
    }
}

/// One node in the retained virtual SVG tree.
#[derive(Debug, Clone, PartialEq)]
pub struct D3SceneNode {
    pub tag: String,
    pub id: String,
    pub view_box: Option<String>,
    pub attrs: BTreeMap<String, Value>,
    pub text: Option<String>,
    pub children: Vec<D3SceneNode>,
}

impl D3SceneNode {
    pub fn from_json(v: &Value) -> Self {
        let tag = v.get("tag").and_then(Value::as_str).unwrap_or("g").to_string();
        let id = v.get("id").and_then(Value::as_str).unwrap_or("").to_string();
        let view_box = v.get("viewBox").and_then(Value::as_str).map(str::to_string);
        let mut attrs = BTreeMap::new();
        if let Some(map) = v.get("attrs").and_then(Value::as_object) {
            for (k, val) in map {
                attrs.insert(k.clone(), val.clone());
            }
        }
        let text = v.get("text").and_then(Value::as_str).map(str::to_string);
        let children = v
            .get("children")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().map(Self::from_json).collect())
            .unwrap_or_default();
        Self { tag, id, view_box, attrs, text, children }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("tag".into(), Value::String(self.tag.clone()));
        m.insert("id".into(), Value::String(self.id.clone()));
        if let Some(ref vb) = self.view_box {
            m.insert("viewBox".into(), Value::String(vb.clone()));
        }
        let mut attr_map = Map::new();
        for (k, v) in &self.attrs {
            attr_map.insert(k.clone(), v.clone());
        }
        m.insert("attrs".into(), Value::Object(attr_map));
        if let Some(ref t) = self.text {
            m.insert("text".into(), Value::String(t.clone()));
        }
        m.insert(
            "children".into(),
            Value::Array(self.children.iter().map(Self::to_json).collect()),
        );
        Value::Object(m)
    }

    pub fn attr_str(&self, key: &str) -> Option<String> {
        match self.attrs.get(key)? {
            Value::String(s) => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            Value::Bool(b) => Some(b.to_string()),
            _ => None,
        }
    }

    pub fn attr_f64(&self, key: &str) -> Option<f64> {
        match self.attrs.get(key)? {
            Value::Number(n) => n.as_f64(),
            Value::String(s) => s.trim().trim_end_matches("px").parse::<f64>().ok(),
            _ => None,
        }
    }
}

/// Complete retained D3 scene returned by compilation or event dispatch.
#[derive(Debug, Clone, PartialEq)]
pub struct D3Scene {
    pub scene_id: String,
    pub width: f32,
    pub height: f32,
    pub view_box: String,
    pub tree: D3SceneNode,
    pub picks: Vec<D3Pick>,
    pub behaviors: Vec<Value>,
    pub tweens: Vec<D3Tween>,
    pub tooltip: Option<D3Tooltip>,
    pub has_timers: bool,
    pub measured_text: bool,
    /// Elements with bound data (lint `DL407`).
    pub bound_nodes: usize,
}

impl D3Scene {
    pub fn from_json(v: &Value) -> Self {
        let scene_id = v.get("sceneId").and_then(Value::as_str).unwrap_or("default").to_string();
        let width = v.get("width").and_then(Value::as_f64).unwrap_or(360.0) as f32;
        let height = v.get("height").and_then(Value::as_f64).unwrap_or(240.0) as f32;
        let view_box = v
            .get("viewBox")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| format!("0 0 {} {}", width as u32, height as u32));
        let tree = v.get("tree").map(D3SceneNode::from_json).unwrap_or_else(|| D3SceneNode {
            tag: "svg".into(),
            id: "d3-svg".into(),
            view_box: Some(view_box.clone()),
            attrs: BTreeMap::new(),
            text: None,
            children: Vec::new(),
        });
        let picks = v
            .get("picks")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().map(D3Pick::from_json).collect())
            .unwrap_or_default();
        let behaviors = v.get("behaviors").and_then(Value::as_array).cloned().unwrap_or_default();
        let tweens = v
            .get("tweens")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().map(D3Tween::from_json).collect())
            .unwrap_or_default();
        let tooltip = v.get("tooltip").and_then(D3Tooltip::from_json);
        let has_timers = v.get("hasTimers").and_then(Value::as_bool).unwrap_or(false);
        let measured_text = v.get("measuredText").and_then(Value::as_bool).unwrap_or(false);
        let bound_nodes = v.get("boundNodes").and_then(Value::as_u64).unwrap_or(0) as usize;
        Self {
            scene_id,
            width,
            height,
            view_box,
            tree,
            picks,
            behaviors,
            tweens,
            tooltip,
            has_timers,
            measured_text,
            bound_nodes,
        }
    }
}

/// Custom event emitted via `emit(name, payload)` inside a D3 script.
#[derive(Debug, Clone, PartialEq)]
pub struct EmittedEvent {
    pub name: String,
    pub payload: Value,
}

impl EmittedEvent {
    pub fn from_json(v: &Value) -> Self {
        Self {
            name: v.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
            payload: v.get("payload").cloned().unwrap_or(Value::Null),
        }
    }
}

/// Chart execution parameters.
#[derive(Debug, Clone)]
pub struct RunRequest {
    pub scene_id: String,
    pub code: String,
    pub data: Value,
    pub state: Value,
    pub width: u32,
    pub height: u32,
    pub theme: String,
    pub seed: Option<u32>,
    pub max_nodes: usize,
}

impl Default for RunRequest {
    fn default() -> Self {
        Self {
            scene_id: "default".into(),
            code: String::new(),
            data: Value::Array(Vec::new()),
            state: Value::Object(Map::new()),
            width: 360,
            height: 240,
            theme: "light".into(),
            seed: None,
            max_nodes: 10_000,
        }
    }
}

impl RunRequest {
    pub fn new(code: impl Into<String>) -> Self {
        Self { code: code.into(), ..Self::default() }
    }

    pub fn with_size(mut self, width: u32, height: u32) -> Self {
        self.width = width;
        self.height = height;
        self
    }

    pub fn with_data(mut self, data: Value) -> Self {
        self.data = data;
        self
    }

    pub fn with_scene_id(mut self, scene_id: impl Into<String>) -> Self {
        self.scene_id = scene_id.into();
        self
    }

    pub fn with_theme(mut self, theme: impl Into<String>) -> Self {
        self.theme = theme.into();
        self
    }

    pub fn with_state(mut self, state: Value) -> Self {
        self.state = state;
        self
    }
}

/// Input event dispatched to a mounted `D3Engine` session.
#[derive(Debug, Clone)]
pub struct InputEvent {
    pub event_type: String,
    pub x: f64,
    pub y: f64,
    pub dx: f64,
    pub dy: f64,
    pub k: Option<f64>,
    pub dk: Option<f64>,
    pub target_id: Option<String>,
    pub selection: Option<Value>,
}

impl InputEvent {
    pub fn from_json(v: &Value) -> Result<Self, String> {
        let obj = v.as_object().ok_or_else(|| "InputEvent must be a JSON object".to_string())?;
        let event_type = obj
            .get("type")
            .and_then(Value::as_str)
            .ok_or_else(|| "InputEvent missing string `type`".to_string())?
            .to_string();
        Ok(Self {
            event_type,
            x: obj.get("x").and_then(Value::as_f64).unwrap_or(0.0),
            y: obj.get("y").and_then(Value::as_f64).unwrap_or(0.0),
            dx: obj.get("dx").and_then(Value::as_f64).unwrap_or(0.0),
            dy: obj.get("dy").and_then(Value::as_f64).unwrap_or(0.0),
            k: obj.get("k").and_then(Value::as_f64),
            dk: obj.get("dk").and_then(Value::as_f64),
            target_id: obj.get("targetId").and_then(Value::as_str).map(str::to_string),
            selection: obj.get("selection").cloned(),
        })
    }
    pub fn click(x: f64, y: f64) -> Self {
        Self {
            event_type: "click".into(),
            x,
            y,
            dx: 0.0,
            dy: 0.0,
            k: None,
            dk: None,
            target_id: None,
            selection: None,
        }
    }

    pub fn zoom_wheel(x: f64, y: f64, dk: f64) -> Self {
        Self {
            event_type: "zoom".into(),
            x,
            y,
            dx: 0.0,
            dy: 0.0,
            k: None,
            dk: Some(dk),
            target_id: None,
            selection: None,
        }
    }

    pub fn brush(selection: Value) -> Self {
        Self {
            event_type: "brush".into(),
            x: 0.0,
            y: 0.0,
            dx: 0.0,
            dy: 0.0,
            k: None,
            dk: None,
            target_id: None,
            selection: Some(selection),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("type".into(), Value::String(self.event_type.clone()));
        m.insert("x".into(), json!(self.x));
        m.insert("y".into(), json!(self.y));
        if self.event_type == "zoom" {
            // The zoom behavior anchors on `cx`/`cy` (the pointer), not `x`/`y`.
            m.insert("cx".into(), json!(self.x));
            m.insert("cy".into(), json!(self.y));
        }
        if self.dx != 0.0 {
            m.insert("dx".into(), json!(self.dx));
        }
        if self.dy != 0.0 {
            m.insert("dy".into(), json!(self.dy));
        }
        if let Some(k) = self.k {
            m.insert("k".into(), json!(k));
        }
        if let Some(dk) = self.dk {
            m.insert("dk".into(), json!(dk));
        }
        if let Some(ref tid) = self.target_id {
            m.insert("targetId".into(), Value::String(tid.clone()));
        }
        if let Some(ref sel) = self.selection {
            m.insert("selection".into(), sel.clone());
        }
        Value::Object(m)
    }
}
