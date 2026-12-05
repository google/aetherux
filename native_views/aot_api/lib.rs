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

//! The contract between Aether's compilers and a native view package's
//! ahead-of-time (AOT) compiler.
//!
//! A package that can render its view at build time ships a crate in
//! `native_views/<pkg>/aot/` exporting a [`NativeViewAot`] and declares an `aot`
//! block in its manifest (native_views/README.md §8.3). The compilers find it
//! through `native_views:aether_native_view_aot_registry` and drive it the same way for every
//! package: they resolve the view's source and static props, call
//! [`NativeViewAot::compile`], and lower the result to a zero-JS `NodeType::Svg`
//! (Tier 1) or keep the native view with the SVG as its first paint (Tier 3).

use layout_rust_proto::{SvgElement, SvgHitRegion};
use serde_json::{Map, Value};

/// What a host asks an AOT compiler to draw.
#[derive(Debug, Clone, Copy)]
pub struct AotRequest<'a> {
    /// The view's source text: the manifest's `aot.source.prop` (`code`), or
    /// the contents of the checked-in file its `aot.source.file_prop` names.
    pub source: &'a str,
    /// The view's props that are known at build time, keyed by manifest prop
    /// name, as JSON (strings, numbers, booleans, or parsed JSON for `any` /
    /// `object` / `list` props). Props bound to state are absent.
    pub props: &'a Map<String, Value>,
    /// The events (`aot.hit_events`) the node has handlers for, so a compiler
    /// reports only the hit targets someone listens to.
    pub handlers: &'a [&'a str],
}

impl AotRequest<'_> {
    /// The static string prop `name`, or `default`.
    pub fn str_prop<'b>(&'b self, name: &str, default: &'b str) -> &'b str {
        self.props.get(name).and_then(Value::as_str).unwrap_or(default)
    }

    /// The static boolean prop `name` (`false` when absent or not a boolean).
    pub fn bool_prop(&self, name: &str) -> bool {
        self.props.get(name).and_then(Value::as_bool).unwrap_or(false)
    }

    /// The static number prop `name`, when present and finite.
    pub fn num_prop(&self, name: &str) -> Option<f64> {
        self.props.get(name).and_then(Value::as_f64).filter(|n| n.is_finite())
    }

    /// Whether the node has a handler for `event`.
    pub fn has_handler(&self, event: &str) -> bool {
        self.handlers.contains(&event)
    }
}

/// How serious an [`AotDiagnostic`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AotSeverity {
    Error,
    Warning,
    Info,
}

/// A problem an AOT compiler found in the view's source.
#[derive(Debug, Clone, PartialEq)]
pub struct AotDiagnostic {
    /// The package's own stable code (`ML201`, `DL102`).
    pub code: String,
    pub message: String,
    pub severity: AotSeverity,
    /// The source uses a feature the package cannot draw at all (`AE3003`)
    /// rather than invalid source (`AE3002`).
    pub unsupported: bool,
    /// 1-based position in [`AotRequest::source`], or 0 when unknown.
    pub line: u32,
    pub column: u32,
    pub suggested_fix: Option<String>,
}

impl AotDiagnostic {
    /// An error with no position.
    pub fn error(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            severity: AotSeverity::Error,
            unsupported: false,
            line: 0,
            column: 0,
            suggested_fix: None,
        }
    }
}

/// What an AOT compiler drew.
pub struct AotOutput {
    /// The root `<svg>` element.
    pub svg: SvgElement,
    /// Hit targets in the SVG's coordinates, for the handlers in
    /// [`AotRequest::handlers`].
    pub hits: Vec<SvgHitRegion>,
    /// The drawing's intrinsic size in dp.
    pub width: f32,
    pub height: f32,
    /// Whether `svg` holds a drawing (false when the source could not be
    /// drawn and only diagnostics are meaningful).
    pub drawn: bool,
    /// The compiler could not run the source at all (an engine error): the
    /// host shows the source instead, whatever else it decided.
    pub failed: bool,
    /// The accessible name of the drawing (`"flowchart diagram"`).
    pub label: String,
    /// Set when the drawing is not the whole view: the source needs the
    /// package's client runtime (animations, interaction), and the value says
    /// why. The host keeps the native view (Tier 3) with `svg` as its fallback.
    pub needs_client: Option<String>,
    pub diagnostics: Vec<AotDiagnostic>,
}

impl Default for AotOutput {
    fn default() -> Self {
        Self {
            svg: SvgElement::new(),
            hits: Vec::new(),
            width: 0.0,
            height: 0.0,
            drawn: false,
            failed: false,
            label: String::new(),
            needs_client: None,
            diagnostics: Vec::new(),
        }
    }
}

/// A native view package's ahead-of-time compiler.
pub trait NativeViewAot: Send + Sync {
    /// Draws `req`. Must be deterministic: the same request draws the same
    /// bytes in every process.
    fn compile(&self, req: &AotRequest<'_>) -> AotOutput;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_helpers_read_typed_props() {
        let mut props = Map::new();
        props.insert("theme".into(), Value::String("dark".into()));
        props.insert("rtl".into(), Value::Bool(true));
        props.insert("width".into(), serde_json::json!(320.5));
        props.insert("nan".into(), Value::String("x".into()));
        let handlers = ["onNodeClick"];
        let req = AotRequest { source: "graph TD", props: &props, handlers: &handlers };
        assert_eq!(req.str_prop("theme", "auto"), "dark");
        assert_eq!(req.str_prop("missing", "auto"), "auto");
        assert!(req.bool_prop("rtl"));
        assert!(!req.bool_prop("theme"));
        assert_eq!(req.num_prop("width"), Some(320.5));
        assert_eq!(req.num_prop("nan"), None);
        assert!(req.has_handler("onNodeClick"));
        assert!(!req.has_handler("onEdgeClick"));
    }
}
