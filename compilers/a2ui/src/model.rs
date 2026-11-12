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

//! Folding an A2UI v1.0 agent-to-renderer message stream into surfaces.
//!
//! The fold is the first half of the single pass: it walks the tape once,
//! keeping *borrowed* handles to every component (the flat adjacency list keyed
//! by id, last definition wins, exactly as `updateComponents` specifies) and
//! applying every `updateDataModel` to the flattened data model. Nothing is
//! lowered here and nothing is copied; [`crate::lower`] then walks each surface
//! from `root` and writes protobuf straight into the screen arena.

use std::collections::HashMap;

use aether_common::DiagnosticSink;

use crate::data::{DataModel, DataModelIssue};
use crate::diag::{self, Code};
use crate::json::{Doc, Value};

/// Default (latest) A2UI protocol version this compiler emits.
pub const PROTOCOL_VERSION: &str = "v1.0";

/// A2UI v0.9 protocol version string.
pub const PROTOCOL_VERSION_V0_9: &str = "v0.9";

/// A2UI v0.9.1 protocol version string.
pub const PROTOCOL_VERSION_V0_9_1: &str = "v0.9.1";

/// The v1.0 basic catalog URI this compiler implements.
pub const BASIC_CATALOG_ID: &str =
    "https://a2ui.org/specification/v1_0/catalogs/basic/catalog.json";

/// The v0.9 basic catalog URI this compiler implements.
pub const BASIC_CATALOG_ID_V0_9: &str =
    "https://a2ui.org/specification/v0_9/catalogs/basic/catalog.json";

/// Whether `version` is a protocol version this compiler accepts (`v1.0`, `v0.9`, `v0.9.1`).
pub fn is_supported_version(version: &str) -> bool {
    matches!(version, PROTOCOL_VERSION | PROTOCOL_VERSION_V0_9 | PROTOCOL_VERSION_V0_9_1)
}

/// Whether `version` is a v0.9-family protocol version (`v0.9` or `v0.9.1`).
pub fn is_v09_version(version: &str) -> bool {
    matches!(version, PROTOCOL_VERSION_V0_9 | PROTOCOL_VERSION_V0_9_1)
}

/// One surface, as the messages so far define it.
pub struct Surface<'d> {
    pub id: &'d str,
    pub version: &'d str,
    pub catalog_id: Option<&'d str>,
    pub send_data_model: bool,
    pub theme: Option<Value<'d>>,
    /// The flat adjacency list: component id -> component object.
    pub components: HashMap<&'d str, Value<'d>>,
    pub data: DataModel<'d>,
}

impl<'d> Surface<'d> {
    fn new(id: &'d str, version: &'d str) -> Self {
        Self {
            id,
            version,
            catalog_id: None,
            send_data_model: false,
            theme: None,
            components: HashMap::with_capacity(32),
            data: DataModel::new(),
        }
    }

    /// Whether this surface was created with A2UI `v0.9` (or `v0.9.1`).
    pub fn is_v09(&self) -> bool {
        is_v09_version(self.version)
    }

    /// The component named `id`.
    pub fn component(&self, id: &str) -> Option<Value<'d>> {
        self.components.get(id).copied()
    }
}

/// An agent-initiated renderer function call (`callRendererFunction` in v1.0,
/// `callFunction` in v0.9).
#[derive(Clone, Copy)]
pub struct RendererFunctionCall<'d> {
    pub version: &'d str,
    pub surface_id: Option<&'d str>,
    pub function_call_id: &'d str,
    pub call: Value<'d>,
}

/// Every live surface, in creation order, plus any agent-initiated renderer
/// function calls observed in the stream.
#[derive(Default)]
pub struct Surfaces<'d> {
    pub surfaces: Vec<Surface<'d>>,
    pub renderer_calls: Vec<RendererFunctionCall<'d>>,
}

impl<'d> Surfaces<'d> {
    pub fn get(&self, id: &str) -> Option<&Surface<'d>> {
        self.surfaces.iter().find(|s| s.id == id)
    }

    fn get_mut(&mut self, id: &str) -> Option<&mut Surface<'d>> {
        self.surfaces.iter_mut().find(|s| s.id == id)
    }
}

/// The messages of `doc`, whatever container they arrived in: a stream of
/// message objects (JSONL), a JSON array of messages, a single message, or an
/// object with a `messages` array (the catalog example format).
pub fn messages<'d>(doc: &'d Doc<'d>) -> Vec<Value<'d>> {
    let mut out = Vec::with_capacity(doc.root_count().max(4));
    for root in doc.roots() {
        if root.is_array() {
            out.extend(root.elements());
        } else if let Some(list) = root.get("messages").filter(|m| m.is_array()) {
            out.extend(list.elements());
        } else {
            out.push(root);
        }
    }
    out
}

/// Folds `msgs` into `surfaces`, reporting protocol problems to `sink`.
pub fn fold<'d>(
    msgs: &[Value<'d>],
    surfaces: &mut Surfaces<'d>,
    sink: &mut DiagnosticSink,
    file: &str,
) {
    for msg in msgs {
        fold_one(*msg, surfaces, sink, file);
    }
}

fn fold_one<'d>(
    msg: Value<'d>,
    surfaces: &mut Surfaces<'d>,
    sink: &mut DiagnosticSink,
    file: &str,
) {
    if !msg.is_object() {
        diag::error(sink, Code::NotAMessage, file, "every A2UI message must be a JSON object");
        return;
    }
    let msg_version = match msg.get("version").and_then(|v| v.as_str()) {
        Some(v) if is_supported_version(v) => v,
        Some(other) => {
            diag::error(
                sink,
                Code::UnsupportedVersion,
                file,
                &format!("message version '{other}' is not supported; this renderer speaks A2UI {PROTOCOL_VERSION} and {PROTOCOL_VERSION_V0_9}"),
            );
            return;
        }
        None => {
            diag::error(
                sink,
                Code::UnsupportedVersion,
                file,
                &format!("message has no \"version\"; A2UI requires \"version\": \"{PROTOCOL_VERSION}\" or \"{PROTOCOL_VERSION_V0_9}\""),
            );
            return;
        }
    };
    let mut handled = false;
    for (key, body) in msg.members() {
        match key {
            "version" => {}
            "createSurface" => {
                handled = true;
                create_surface(body, msg_version, surfaces, sink, file);
            }
            "updateComponents" => {
                handled = true;
                let Some(surface) = target(body, surfaces, sink, file, key) else { continue };
                match body.get("components").filter(|c| c.is_array()) {
                    Some(list) => upsert_components(surface, list, sink, file),
                    None => diag::error(
                        sink,
                        Code::MalformedMessage,
                        file,
                        "updateComponents requires a \"components\" array",
                    ),
                }
            }
            "updateDataModel" => {
                handled = true;
                let Some(surface) = target(body, surfaces, sink, file, key) else { continue };
                let path = body.get("path").and_then(|p| p.as_str()).unwrap_or("/");
                match body.get("value") {
                    Some(value) => apply_data(surface, path, value, sink, file),
                    None if is_v09_version(msg_version) || surface.is_v09() => {
                        surface.data.delete(path);
                    }
                    None => diag::error(
                        sink,
                        Code::MalformedMessage,
                        file,
                        "updateDataModel requires \"value\" in v1.0 (send null to delete)",
                    ),
                }
            }
            "deleteSurface" => {
                handled = true;
                if let Some(id) = body.get("surfaceId").and_then(|v| v.as_str()) {
                    surfaces.surfaces.retain(|s| s.id != id);
                }
            }
            "callRendererFunction" | "callFunction" => {
                handled = true;
                let call_id = body
                    .get("functionCallId")
                    .or_else(|| body.get("callId"))
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty());
                let call_fn = body.get("callFunction").filter(|c| c.is_object());
                let fn_name = call_fn
                    .and_then(|c| c.get("@call").or_else(|| c.get("call")))
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty());
                match (call_id, call_fn, fn_name) {
                    (Some(function_call_id), Some(call), Some(_)) => {
                        surfaces.renderer_calls.push(RendererFunctionCall {
                            version: msg_version,
                            surface_id: body.get("surfaceId").and_then(|v| v.as_str()),
                            function_call_id,
                            call,
                        });
                    }
                    _ => diag::error(
                        sink,
                        Code::MalformedMessage,
                        file,
                        &format!(
                            "{key} requires non-empty \"functionCallId\" and \"callFunction\" with \"@call\" (or \"call\")"
                        ),
                    ),
                }
            }
            "agentFunctionResponse" | "functionResponse" => {
                handled = true;
                let call_id = body
                    .get("functionCallId")
                    .or_else(|| body.get("callId"))
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty());
                let val = body.get("value");
                let err = body.get("error");
                match (call_id, val.is_some(), err.is_some()) {
                    (Some(function_call_id), true, false)
                    | (Some(function_call_id), false, true) => {
                        let target_id = body.get("surfaceId").and_then(|v| v.as_str());
                        if let Some(tid) = target_id {
                            if surfaces.get(tid).is_none() {
                                diag::error(
                                    sink,
                                    Code::UnknownSurface,
                                    file,
                                    &format!("{key} for surface '{tid}' before createSurface"),
                                );
                                continue;
                            }
                        }
                        for surface in surfaces.surfaces.iter_mut() {
                            if target_id.map_or(true, |tid| tid == surface.id) {
                                if let Some(v) = val {
                                    apply_data(
                                        surface,
                                        &format!("/__fn_results/{function_call_id}"),
                                        v,
                                        sink,
                                        file,
                                    );
                                }
                                if let Some(e) = err {
                                    apply_data(
                                        surface,
                                        &format!("/__fn_errors/{function_call_id}"),
                                        e,
                                        sink,
                                        file,
                                    );
                                }
                            }
                        }
                    }
                    _ => diag::error(
                        sink,
                        Code::MalformedMessage,
                        file,
                        &format!(
                            "{key} requires non-empty \"functionCallId\" and exactly one of \"value\" or \"error\""
                        ),
                    ),
                }
            }
            other => {
                diag::warning(
                    sink,
                    Code::UnknownField,
                    file,
                    &format!("unknown message field '{other}'"),
                );
            }
        }
    }
    if !handled {
        diag::error(sink, Code::MalformedMessage, file, "message carries no A2UI operation");
    }
}

fn create_surface<'d>(
    body: Value<'d>,
    version: &'d str,
    surfaces: &mut Surfaces<'d>,
    sink: &mut DiagnosticSink,
    file: &str,
) {
    let Some(id) = body.get("surfaceId").and_then(|v| v.as_str()) else {
        diag::error(sink, Code::MalformedMessage, file, "createSurface requires \"surfaceId\"");
        return;
    };
    if surfaces.get(id).is_some() {
        diag::error(
            sink,
            Code::DuplicateSurface,
            file,
            &format!("createSurface for existing surface '{id}' (delete it first; surface ids are unique)"),
        );
        return;
    }
    let mut surface = Surface::new(id, version);
    surface.catalog_id = body.get("catalogId").and_then(|v| v.as_str());
    surface.send_data_model = body.get("sendDataModel").and_then(|v| v.as_bool()).unwrap_or(false);
    if let Some(theme) = body.get("theme") {
        if !theme.is_object() {
            diag::error(
                sink,
                Code::InvalidProperty,
                file,
                "createSurface.theme must be a JSON object",
            );
        } else {
            if let Some(pc) = theme.get("primaryColor") {
                if pc.as_str().and_then(parse_hex_rgb).is_none() {
                    diag::error(
                        sink,
                        Code::InvalidProperty,
                        file,
                        "createSurface.theme.primaryColor must be a '#RRGGBB' hex color string",
                    );
                }
            }
            if let Some(icon_url) = theme.get("iconUrl") {
                if !icon_url.is_string() {
                    diag::error(
                        sink,
                        Code::InvalidProperty,
                        file,
                        "createSurface.theme.iconUrl must be a string",
                    );
                }
            }
            if let Some(display_name) = theme.get("agentDisplayName") {
                if !display_name.is_string() {
                    diag::error(
                        sink,
                        Code::InvalidProperty,
                        file,
                        "createSurface.theme.agentDisplayName must be a string",
                    );
                }
            }
            surface.theme = Some(theme);
        }
    }
    if let Some(list) = body.get("components").filter(|c| c.is_array()) {
        upsert_components(&mut surface, list, sink, file);
    }
    if let Some(model) = body.get("dataModel") {
        apply_data(&mut surface, "/", model, sink, file);
    }
    surfaces.surfaces.push(surface);
}

/// Parses a `#RRGGBB` hex color string into a 32-bit opaque ARGB value (`0xFFRRGGBB`).
pub(crate) fn parse_hex_rgb(s: &str) -> Option<u32> {
    let hex = s.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let rgb = u32::from_str_radix(hex, 16).ok()?;
    Some(0xFF00_0000 | rgb)
}

fn target<'s, 'd>(
    body: Value<'d>,
    surfaces: &'s mut Surfaces<'d>,
    sink: &mut DiagnosticSink,
    file: &str,
    op: &str,
) -> Option<&'s mut Surface<'d>> {
    let Some(id) = body.get("surfaceId").and_then(|v| v.as_str()) else {
        diag::error(sink, Code::MalformedMessage, file, &format!("{op} requires \"surfaceId\""));
        return None;
    };
    if surfaces.get(id).is_none() {
        diag::error(
            sink,
            Code::UnknownSurface,
            file,
            &format!("{op} for surface '{id}' before createSurface"),
        );
        return None;
    }
    surfaces.get_mut(id)
}

fn upsert_components<'d>(
    surface: &mut Surface<'d>,
    list: Value<'d>,
    sink: &mut DiagnosticSink,
    file: &str,
) {
    for comp in list.elements() {
        let Some(id) = comp.get("id").and_then(|v| v.as_str()) else {
            diag::error(sink, Code::MalformedComponent, file, "component without a string \"id\"");
            continue;
        };
        match comp.get("component").and_then(|v| v.as_str()) {
            Some("Surface") => {
                diag::error(
                    sink,
                    Code::MalformedComponent,
                    file,
                    "the 'Surface' component is reserved and cannot be updated",
                );
                continue;
            }
            Some(_) => {}
            None => {
                diag::error(
                    sink,
                    Code::MalformedComponent,
                    file,
                    &format!("component '{id}' has no \"component\" type"),
                );
                continue;
            }
        }
        surface.components.insert(id, comp);
    }
}

fn apply_data<'d>(
    surface: &mut Surface<'d>,
    path: &str,
    value: Value<'d>,
    sink: &mut DiagnosticSink,
    file: &str,
) {
    match surface.data.update(path, value) {
        Ok(()) => {}
        Err(DataModelIssue::RootNotObject) => diag::error(
            sink,
            Code::MalformedMessage,
            file,
            "updateDataModel of the root ('/') requires an object value",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fold_src(src: &str) -> (usize, DiagnosticSink) {
        let doc = Doc::parse(src).unwrap();
        let msgs = messages(&doc);
        let mut surfaces = Surfaces::default();
        let mut sink = DiagnosticSink::new();
        fold(&msgs, &mut surfaces, &mut sink, "t.a2ui.json");
        (surfaces.surfaces.len(), sink)
    }

    #[test]
    fn accepts_every_container_shape() {
        let msg = r#"{"version":"v1.0","createSurface":{"surfaceId":"s","components":[{"id":"root","component":"Text","text":"hi"}]}}"#;
        for src in [
            msg.to_string(),
            format!("[{msg}]"),
            format!("{{\"messages\":[{msg}]}}"),
            format!("{msg}\n"),
        ] {
            let (n, sink) = fold_src(&src);
            assert_eq!(n, 1, "{src}");
            assert_eq!(sink.total_errors, 0, "{src}");
        }
    }

    #[test]
    fn accepts_v1_0_and_v0_9_and_rejects_unsupported_versions() {
        for ok in ["v1.0", "v0.9", "v0.9.1"] {
            let src = format!(r#"{{"version":"{ok}","createSurface":{{"surfaceId":"s"}}}}"#);
            let (n, sink) = fold_src(&src);
            assert_eq!(n, 1, "{ok}");
            assert_eq!(sink.total_errors, 0, "{ok}");
        }
        let (n, sink) = fold_src(r#"{"version":"v0.8","createSurface":{"surfaceId":"s"}}"#);
        assert_eq!(n, 0);
        assert_eq!(sink.total_errors, 1);
        assert_eq!(sink.diagnostics[0].code, Code::UnsupportedVersion.as_str());
    }

    #[test]
    fn last_component_definition_wins_and_delete_removes_the_surface() {
        let src = r#"
{"version":"v1.0","createSurface":{"surfaceId":"s"}}
{"version":"v1.0","updateComponents":{"surfaceId":"s","components":[{"id":"root","component":"Text","text":"a"}]}}
{"version":"v1.0","updateComponents":{"surfaceId":"s","components":[{"id":"root","component":"Text","text":"b"}]}}
"#;
        let doc = Doc::parse(src).unwrap();
        let mut surfaces = Surfaces::default();
        let mut sink = DiagnosticSink::new();
        fold(&messages(&doc), &mut surfaces, &mut sink, "t");
        let root = surfaces.get("s").unwrap().component("root").unwrap();
        assert_eq!(root.get("text").unwrap().as_str(), Some("b"));
        let del = Doc::parse(r#"{"version":"v1.0","deleteSurface":{"surfaceId":"s"}}"#).unwrap();
        fold(&messages(&del), &mut surfaces, &mut sink, "t");
        assert!(surfaces.surfaces.is_empty());
    }

    #[test]
    fn updates_before_create_are_errors() {
        let (_, sink) =
            fold_src(r#"{"version":"v1.0","updateDataModel":{"surfaceId":"x","value":{}}}"#);
        assert_eq!(sink.diagnostics[0].code, Code::UnknownSurface.as_str());
    }
}
