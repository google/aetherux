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

//! Agent tools (`useTool`, `UIScreen.agent_tools`): what every native client shares.
//!
//! Android exposes them as AppFunctions, iOS as App Intents, and Flutter and Windows through
//! their in-process agent APIs; the web has its own runtime (`client/web/runtime/src/plugins/
//! webmcp.ts`) with the same semantics. Like the MCP App embeds, the screen's tools are copied
//! out before `upb_parser::apply_serialized_layout` clears the screen-level fields
//! ([`specs_from_tools`]) and installed on the viewport.
//!
//! The core owns everything that does not need the platform: the catalog with each tool's
//! current availability (`availability_guard`), finding a tool by its author or wire name,
//! mapping the agent's argument names (`wire_name`, AE1098) back to the author's (nested object
//! properties too), writing `bound_state_key`s through the route-trust write gate, binding
//! `$event = {type: "execute", args, agentInvoked}` to `on_execute`, and evaluating
//! `result_expr` within the ~1.5K-character output budget. The platforms keep what needs them:
//! registering with the OS agent surface, focusing / filling platform controls, running the
//! action through their dispatcher, and waiting for the user to submit a form-linked tool that
//! has no `auto_submit` (as Chrome's declarative WebMCP forms do).
//!
//! Wire format of [`AetherHostState::agent_tool_prepare_invocation`] (cursor encoding of
//! `cursor_codec.rs`), read by every native client:
//!
//! ```text
//! bool ok, str error,
//! str tool_name (author name), str event_json,
//! i32 n, n x { str bound_node_id, str value_json },
//! bool await_user_submit, str form_node_id,
//! i32 m (0 / 1), m x write_action (on_execute with $event bound)
//! ```

use crate::ast_evaluator::{AstEvaluator, EvaluatedValue};
use crate::cursor_codec::{write_action, write_bool, write_i32, write_str};
use crate::{layout_proto, AetherHostState, LockRecover, ProtoExpr, StateStore, StateWriteSource};
use std::sync::Arc;

/// The advisory output budget of a tool's result, in characters (Chrome's ~1.5K).
pub const AGENT_TOOL_RESULT_MAX_CHARS: usize = 1500;

/// The largest argument payload (JSON) the core accepts from an agent.
pub const AGENT_TOOL_MAX_ARGS_BYTES: usize = 256 * 1024;

/// How deep object parameters nest before the rest is ignored.
const MAX_PARAM_DEPTH: u32 = 8;

/// Whether `name` is a valid WebMCP tool or parameter name: 1-128 characters of
/// `[A-Za-z0-9_.-]` (AE1100 otherwise).
pub fn is_valid_tool_name(name: &str) -> bool {
    (1..=128).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
}

/// One `AgentToolParam`, copied out of a parsed screen.
#[derive(Clone, Debug, PartialEq)]
pub struct AgentToolParamSpec {
    pub name: String,
    /// The agent-facing alias; empty when `name` is used as is.
    pub wire_name: String,
    pub description: String,
    /// `"string"`, `"number"`, `"integer"`, `"boolean"`, `"string_array"` or `"object"`.
    pub ty: &'static str,
    pub required: bool,
    pub enum_values: Vec<String>,
    pub pattern: String,
    pub bound_node_id: String,
    pub bound_state_key: String,
    /// When `bound_node_id` names an unbound form control (`bound_state_key` empty), the
    /// implicit key its platform control and `collectFormData` read (`input_state_key` or
    /// `form_field_name`).
    pub implicit_state_key: String,
    pub properties: Vec<AgentToolParamSpec>,
}

impl AgentToolParamSpec {
    fn from_proto(p: layout_proto::AgentToolParamView<'_>, depth: u32) -> Option<Self> {
        let name = p.name().to_str().unwrap_or_default();
        let wire_name = p.wire_name().to_str().unwrap_or_default();
        if !is_valid_tool_name(name) || (!wire_name.is_empty() && !is_valid_tool_name(wire_name)) {
            return None;
        }
        let ty = match p.r#type() {
            layout_proto::AgentToolParamType::Number => "number",
            layout_proto::AgentToolParamType::Integer => "integer",
            layout_proto::AgentToolParamType::Boolean => "boolean",
            layout_proto::AgentToolParamType::StringArray => "string_array",
            layout_proto::AgentToolParamType::Object => "object",
            _ => "string",
        };
        let properties = if ty == "object" && depth < MAX_PARAM_DEPTH {
            p.properties().iter().filter_map(|q| Self::from_proto(q, depth + 1)).collect()
        } else {
            Vec::new()
        };
        Some(Self {
            name: name.to_string(),
            wire_name: wire_name.to_string(),
            description: p.description().to_str().unwrap_or_default().trim().to_string(),
            ty,
            required: p.required(),
            enum_values: p
                .enum_values()
                .iter()
                .map(|v| v.to_str().unwrap_or_default().to_string())
                .collect(),
            pattern: p.pattern().to_str().unwrap_or_default().to_string(),
            bound_node_id: p.bound_node_id().to_str().unwrap_or_default().to_string(),
            bound_state_key: p.bound_state_key().to_str().unwrap_or_default().to_string(),
            implicit_state_key: String::new(),
            properties,
        })
    }

    /// The name agents see.
    pub fn effective_name(&self) -> &str {
        if self.wire_name.is_empty() {
            &self.name
        } else {
            &self.wire_name
        }
    }

    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "name": self.name,
            "wireName": self.effective_name(),
            "description": self.description,
            "type": self.ty,
            "required": self.required,
            "enumValues": self.enum_values,
            "pattern": self.pattern,
            "boundNodeId": self.bound_node_id,
            "boundStateKey": self.bound_state_key,
            "properties": self.properties.iter().map(Self::to_json).collect::<Vec<_>>(),
        })
    }
}

/// One `AgentToolDeclaration`, copied out of a parsed screen.
#[derive(Clone, Debug)]
pub struct AgentToolSpec {
    pub name: String,
    /// The agent-facing alias; empty when `name` is used as is.
    pub wire_name: String,
    pub title: String,
    pub description: String,
    pub params: Vec<AgentToolParamSpec>,
    pub on_execute: Option<layout_proto::Action>,
    pub result_expr: Option<ProtoExpr>,
    pub availability_guard: Option<ProtoExpr>,
    pub read_only_hint: bool,
    pub consequential_hint: bool,
    pub untrusted_content_hint: bool,
    pub exposed_to: Vec<String>,
    pub source_form_node_id: String,
    pub auto_submit: bool,
    /// `"foreground"` or `"background"`.
    pub execution_scope: &'static str,
    /// Whether `on_execute` is the linked form's own `onSubmit` (the tool declares no `execute`
    /// of its own): the form's submission already runs it.
    pub submits: bool,
}

impl AgentToolSpec {
    /// Copies one tool out of a parsed screen; `None` for an invalid name.
    pub fn from_proto(t: layout_proto::AgentToolDeclarationView<'_>) -> Option<Self> {
        let name = t.name().to_str().unwrap_or_default();
        let wire_name = t.wire_name().to_str().unwrap_or_default();
        if !is_valid_tool_name(name) || (!wire_name.is_empty() && !is_valid_tool_name(wire_name)) {
            return None;
        }
        Some(Self {
            name: name.to_string(),
            wire_name: wire_name.to_string(),
            title: t.title().to_str().unwrap_or_default().trim().to_string(),
            description: t.description().to_str().unwrap_or_default().trim().to_string(),
            params: t
                .parameters()
                .iter()
                .filter_map(|p| AgentToolParamSpec::from_proto(p, 0))
                .collect(),
            on_execute: t.has_on_execute().then(|| t.on_execute().to_owned()),
            result_expr: t.has_result_expr().then(|| t.result_expr().to_owned()),
            availability_guard: t
                .has_availability_guard()
                .then(|| t.availability_guard().to_owned()),
            read_only_hint: t.read_only_hint(),
            consequential_hint: t.consequential_hint(),
            untrusted_content_hint: t.untrusted_content_hint(),
            exposed_to: t
                .exposed_to()
                .iter()
                .map(|o| o.to_str().unwrap_or_default().trim().to_string())
                .filter(|o| !o.is_empty())
                .collect(),
            source_form_node_id: t.source_form_node_id().to_str().unwrap_or_default().to_string(),
            auto_submit: t.auto_submit(),
            execution_scope: match t.execution_scope() {
                layout_proto::AgentToolExecutionScope::BackgroundCapable => "background",
                _ => "foreground",
            },
            submits: false,
        })
    }

    /// The name agents see.
    pub fn effective_name(&self) -> &str {
        if self.wire_name.is_empty() {
            &self.name
        } else {
            &self.wire_name
        }
    }

    /// Whether the user must submit the form the tool fills (form-linked, no `auto_submit`).
    pub fn awaits_user_submit(&self) -> bool {
        !self.source_form_node_id.is_empty() && !self.auto_submit
    }

    /// Whether the tool's `availability_guard` holds (absent: always). A guard that fails to
    /// evaluate counts as false.
    pub fn is_available(&self, store: &Arc<StateStore>) -> bool {
        let Some(guard) = &self.availability_guard else { return true };
        let mut evaluator = AstEvaluator::new(Arc::clone(store));
        match evaluator.evaluate(guard) {
            Ok(v) => truthy(&v.to_json_value()),
            Err(err) => {
                aether_warn!("[Aether AgentTools] guard of '{}' failed: {}", self.name, err);
                false
            }
        }
    }
}

fn truthy(v: &serde_json::Value) -> bool {
    match v {
        serde_json::Value::Null => false,
        serde_json::Value::Bool(b) => *b,
        serde_json::Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        serde_json::Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// The node with `id` in `node`'s subtree.
fn find_node<'n>(
    node: layout_proto::UINodeView<'n>,
    id: &str,
) -> Option<layout_proto::UINodeView<'n>> {
    if node.id().to_str().unwrap_or_default() == id {
        return Some(node);
    }
    node.children().iter().find_map(|c| find_node(c, id))
}

/// Whether `on_execute` is `form`'s `onSubmit`, copied by the compiler with its trigger renamed.
fn is_form_submit(on_execute: &layout_proto::Action, form: layout_proto::UINodeView<'_>) -> bool {
    use protobuf::Serialize as _;
    let Some(submit) = form.actions().iter().find(|a| {
        a.trigger().to_str().unwrap_or_default() == aether_common::constants::TRIGGER_SUBMIT
    }) else {
        return false;
    };
    let mut copy = submit.to_owned();
    copy.set_trigger(on_execute.trigger().to_str().unwrap_or_default());
    match (copy.serialize(), on_execute.serialize()) {
        (Ok(a), Ok(b)) => *a == *b,
        _ => false,
    }
}

/// The implicit state key of a form control node (`input_state_key`, a direct state binding on
/// `value` / `checked` / `selected`, or `form_field_name`).
fn resolve_implicit_state_key(node: layout_proto::UINodeView<'_>) -> String {
    let input_key = node.input_state_key().to_str().unwrap_or_default().trim();
    if !input_key.is_empty() {
        return input_key.to_string();
    }
    for binding in node.state_bindings().iter() {
        let attr = aether_style_kv::effective_binding_key(binding);
        if matches!(attr, "value" | "stateKey" | "checked" | "selected")
            && binding.has_ast()
            && binding.ast().has_ident_expr()
        {
            let ident = binding.ast().ident_expr().name().to_str().unwrap_or_default().trim();
            if !ident.is_empty() {
                return ident.to_string();
            }
        }
    }
    node.form_field_name().to_str().unwrap_or_default().trim().to_string()
}

fn fill_implicit_state_keys(params: &mut [AgentToolParamSpec], root: layout_proto::UINodeView<'_>) {
    for p in params {
        if !p.bound_node_id.is_empty() && p.bound_state_key.is_empty() {
            if let Some(node) = find_node(root, &p.bound_node_id) {
                p.implicit_state_key = resolve_implicit_state_key(node);
            }
        }
        if !p.properties.is_empty() {
            fill_implicit_state_keys(&mut p.properties, root);
        }
    }
}

/// Copies a screen's tools (invalid tools and repeated agent-facing names dropped); `root` is the
/// screen's tree, to tell which form-linked tools run their form's own `onSubmit` and resolve
/// implicit state keys of unbound form controls.
pub fn specs_from_tools<'a>(
    tools: impl IntoIterator<Item = layout_proto::AgentToolDeclarationView<'a>>,
    root: Option<layout_proto::UINodeView<'_>>,
) -> Arc<Vec<AgentToolSpec>> {
    let mut out: Vec<AgentToolSpec> = Vec::new();
    for mut spec in tools.into_iter().filter_map(AgentToolSpec::from_proto) {
        if out.iter().any(|s| s.effective_name() == spec.effective_name()) {
            continue;
        }
        if let Some(root) = root {
            fill_implicit_state_keys(&mut spec.params, root);
            if let Some(action) = &spec.on_execute {
                if !spec.source_form_node_id.is_empty() {
                    spec.submits = find_node(root, &spec.source_form_node_id)
                        .is_some_and(|form| is_form_submit(action, form));
                }
            }
        }
        out.push(spec);
    }
    Arc::new(out)
}

/// The tools of the screen a viewport shows.
#[derive(Default)]
pub struct AgentToolState {
    specs: Arc<Vec<AgentToolSpec>>,
}

impl AgentToolState {
    /// The tool agents call `name` (its wire name), or whose author name is `name`.
    fn find(&self, name: &str) -> Option<&AgentToolSpec> {
        self.specs
            .iter()
            .find(|s| s.effective_name() == name)
            .or_else(|| self.specs.iter().find(|s| s.name == name))
    }
}

/// The agent's arguments keyed by the author's parameter names (nested object properties
/// included), accepting either `wire_name` or the author's `name` (with `wire_name` taking
/// precedence). Keys the tool does not declare are dropped.
pub fn to_author_args(
    params: &[AgentToolParamSpec],
    wire_args: &serde_json::Value,
) -> serde_json::Map<String, serde_json::Value> {
    let mut out = serde_json::Map::new();
    let Some(obj) = wire_args.as_object() else { return out };
    for p in params {
        let Some(v) = obj.get(p.effective_name()).or_else(|| obj.get(&p.name)) else { continue };
        let v = if p.ty == "object" && !p.properties.is_empty() && v.is_object() {
            serde_json::Value::Object(to_author_args(&p.properties, v))
        } else {
            v.clone()
        };
        out.insert(p.name.clone(), v);
    }
    out
}

/// `value` as the string agents receive, within [`AGENT_TOOL_RESULT_MAX_CHARS`] (cut at a
/// character boundary, with `…`).
pub fn format_result(value: &serde_json::Value) -> String {
    let s = match value {
        serde_json::Value::Null => String::new(),
        serde_json::Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    if s.chars().count() <= AGENT_TOOL_RESULT_MAX_CHARS {
        return s;
    }
    let mut cut: String = s.chars().take(AGENT_TOOL_RESULT_MAX_CHARS - 1).collect();
    cut.push('…');
    cut
}

/// Coerces a stringified `__form_<id>` value back to the declared parameter type when needed.
fn coerce_submitted_value(ty: &str, value: &serde_json::Value) -> serde_json::Value {
    let serde_json::Value::String(s) = value else {
        return value.clone();
    };
    match ty {
        "integer" => {
            s.trim().parse::<i64>().map(serde_json::Value::from).unwrap_or_else(|_| value.clone())
        }
        "number" => s
            .trim()
            .parse::<f64>()
            .ok()
            .and_then(serde_json::Number::from_f64)
            .map(serde_json::Value::Number)
            .unwrap_or_else(|| value.clone()),
        "boolean" => match s.trim() {
            "true" | "1" | "on" => serde_json::Value::Bool(true),
            "false" | "0" | "" | "off" => serde_json::Value::Bool(false),
            _ => value.clone(),
        },
        "string_array" => serde_json::from_str::<serde_json::Value>(s.trim())
            .ok()
            .filter(serde_json::Value::is_array)
            .unwrap_or_else(|| value.clone()),
        "object" => serde_json::from_str::<serde_json::Value>(s.trim())
            .ok()
            .filter(serde_json::Value::is_object)
            .unwrap_or_else(|| value.clone()),
        _ => value.clone(),
    }
}

/// The `$event` an invocation binds.
fn execute_event(
    args: serde_json::Map<String, serde_json::Value>,
    agent_invoked: bool,
) -> serde_json::Value {
    serde_json::json!({"type": "execute", "args": args, "agentInvoked": agent_invoked})
}

fn evaluate_with_event(
    store: &Arc<StateStore>,
    expr: &ProtoExpr,
    event: &serde_json::Value,
) -> Option<serde_json::Value> {
    let mut evaluator = AstEvaluator::new(Arc::clone(store));
    evaluator.set_local_variable("$event".to_string(), EvaluatedValue::from_json(event));
    match evaluator.evaluate(expr) {
        Ok(v) => Some(v.to_json_value()),
        Err(err) => {
            aether_warn!("[Aether AgentTools] result expression failed: {}", err);
            None
        }
    }
}

/// A refused invocation in the cursor format of the module docs.
fn refused(error: &str) -> Vec<u8> {
    let mut buf = Vec::new();
    write_bool(&mut buf, false);
    write_str(&mut buf, error.as_bytes());
    buf
}

impl AetherHostState {
    /// Takes a new screen's tools.
    pub(crate) fn install_agent_tools(&self, specs: Arc<Vec<AgentToolSpec>>) {
        self.agent_tools.lock_recover().specs = specs;
    }

    /// The tool agents call `name`, if the screen declares it.
    pub fn agent_tool(&self, name: &str) -> Option<AgentToolSpec> {
        self.agent_tools.lock_recover().find(name).cloned()
    }
}

#[cfg_attr(
    all(
        feature = "uniffi_bindings",
        any(target_os = "ios", target_os = "android", target_os = "macos", target_os = "linux")
    ),
    uniffi::export
)]
impl AetherHostState {
    /// Whether the viewport's screen declares agent tools.
    pub fn agent_tools_has_tools(&self) -> bool {
        !self.agent_tools.lock_recover().specs.is_empty()
    }

    /// The screen's tools as a JSON array, each with its current `available` (its
    /// `availability_guard` evaluated against `store`) and the fields the platforms register.
    pub fn agent_tools_catalog(&self, store: Arc<StateStore>) -> String {
        let specs = Arc::clone(&self.agent_tools.lock_recover().specs);
        let tools: Vec<serde_json::Value> = specs
            .iter()
            .map(|s| {
                serde_json::json!({
                    "name": s.name,
                    "wireName": s.effective_name(),
                    "title": s.title,
                    "description": s.description,
                    "available": s.is_available(&store),
                    "executionScope": s.execution_scope,
                    "readOnlyHint": s.read_only_hint,
                    "consequentialHint": s.consequential_hint,
                    "untrustedContentHint": s.untrusted_content_hint,
                    "exposedTo": s.exposed_to,
                    "sourceFormNodeId": s.source_form_node_id,
                    "autoSubmit": s.auto_submit,
                    "parameters": s.params.iter().map(AgentToolParamSpec::to_json).collect::<Vec<_>>(),
                })
            })
            .collect();
        serde_json::Value::Array(tools).to_string()
    }

    /// [`Self::agent_tools_catalog`] in cursor form, for clients that parse no JSON:
    /// `i32 n, n x { str name, str wire_name, str title, str description, bool available,
    /// str execution_scope, bool read_only, bool consequential, bool untrusted_content,
    /// i32 m, m x str exposed_to, str parameters_json }`.
    pub fn agent_tools_catalog_encoded(&self, store: Arc<StateStore>) -> Vec<u8> {
        let specs = Arc::clone(&self.agent_tools.lock_recover().specs);
        let mut buf = Vec::new();
        write_i32(&mut buf, specs.len() as i32);
        for s in specs.iter() {
            write_str(&mut buf, s.name.as_bytes());
            write_str(&mut buf, s.effective_name().as_bytes());
            write_str(&mut buf, s.title.as_bytes());
            write_str(&mut buf, s.description.as_bytes());
            write_bool(&mut buf, s.is_available(&store));
            write_str(&mut buf, s.execution_scope.as_bytes());
            write_bool(&mut buf, s.read_only_hint);
            write_bool(&mut buf, s.consequential_hint);
            write_bool(&mut buf, s.untrusted_content_hint);
            write_i32(&mut buf, s.exposed_to.len() as i32);
            for o in &s.exposed_to {
                write_str(&mut buf, o.as_bytes());
            }
            let params: Vec<serde_json::Value> =
                s.params.iter().map(AgentToolParamSpec::to_json).collect();
            write_str(&mut buf, serde_json::Value::Array(params).to_string().as_bytes());
        }
        buf
    }

    /// Prepares an agent's call of `name` (wire or author name) with `wire_args_json`: checks
    /// the guard, maps the arguments to the author's names, writes the bound state keys
    /// (through the route-trust write gate), and returns the controls to fill and the
    /// `on_execute` action with `$event` bound (see the module docs for the format).
    pub fn agent_tool_prepare_invocation(
        &self,
        name: String,
        wire_args_json: String,
        store: Arc<StateStore>,
    ) -> Vec<u8> {
        let Some(spec) = self.agent_tool(&name) else {
            return refused(&format!("Unknown tool: {name}"));
        };
        if !spec.is_available(&store) {
            return refused(&format!("Tool {} is not available right now.", spec.effective_name()));
        }
        if wire_args_json.len() > AGENT_TOOL_MAX_ARGS_BYTES {
            return refused("The arguments are too large.");
        }
        let wire_args: serde_json::Value = if wire_args_json.trim().is_empty() {
            serde_json::json!({})
        } else {
            match serde_json::from_str(&wire_args_json) {
                Ok(v @ serde_json::Value::Object(_)) => v,
                Ok(_) => return refused("The arguments must be a JSON object."),
                Err(_) => return refused("The arguments are not valid JSON."),
            }
        };
        let args = to_author_args(&spec.params, &wire_args);
        for p in &spec.params {
            if p.required && !args.contains_key(&p.name) {
                return refused(&format!("Missing required argument: {}", p.effective_name()));
            }
        }
        let trusted = store.is_route_trusted();
        if !trusted && spec.consequential_hint && spec.source_form_node_id.is_empty() {
            return refused("This tool needs a trusted screen.");
        }
        let mut fields: Vec<(String, String)> = Vec::new();
        for p in &spec.params {
            let Some(v) = args.get(&p.name) else { continue };
            let state_key = if !p.bound_state_key.is_empty() {
                p.bound_state_key.as_str()
            } else {
                p.implicit_state_key.as_str()
            };
            if !state_key.is_empty() {
                store.write_gated_evaluated_state(
                    state_key.to_string(),
                    EvaluatedValue::from_json(v),
                    false,
                    StateWriteSource::LayoutCommand,
                    trusted,
                );
            }
            if !p.bound_node_id.is_empty() {
                fields.push((p.bound_node_id.clone(), v.to_string()));
            }
        }
        // On an untrusted route, a consequential form-linked tool never auto-submits: the agent
        // fills the form and waits for the user's own submission.
        let awaits = spec.awaits_user_submit() || (!trusted && spec.consequential_hint);
        let event = execute_event(args, true);
        let action = if awaits {
            None
        } else {
            spec.on_execute.as_ref().map(|a| crate::mcp_apps::action_with_event(a, &event))
        };
        let mut buf = Vec::new();
        write_bool(&mut buf, true);
        write_str(&mut buf, b"");
        write_str(&mut buf, spec.name.as_bytes());
        write_str(&mut buf, event.to_string().as_bytes());
        write_i32(&mut buf, fields.len() as i32);
        for (node, value) in &fields {
            write_str(&mut buf, node.as_bytes());
            write_str(&mut buf, value.as_bytes());
        }
        write_bool(&mut buf, awaits);
        write_str(&mut buf, spec.source_form_node_id.as_bytes());
        write_i32(&mut buf, i32::from(action.is_some()));
        if let Some(a) = &action {
            write_action(&mut buf, a.as_view());
        }
        buf
    }

    /// The result of `name`'s call once its action ran: `result_expr` evaluated with `$event`
    /// (`event_json`, as [`Self::agent_tool_prepare_invocation`] returned it), formatted within
    /// the output budget; empty when the tool has no result expression.
    pub fn agent_tool_evaluate_result(
        &self,
        name: String,
        event_json: String,
        store: Arc<StateStore>,
    ) -> String {
        let Some(spec) = self.agent_tool(&name) else { return String::new() };
        let Some(expr) = &spec.result_expr else { return String::new() };
        let event: serde_json::Value =
            serde_json::from_str(&event_json).unwrap_or_else(|_| serde_json::json!({}));
        evaluate_with_event(&store, expr, &event).map(|v| format_result(&v)).unwrap_or_default()
    }

    /// For a form-linked tool without `auto_submit`, once the user submitted its form: the
    /// arguments as submitted (each parameter's bound state key, else what the agent sent in
    /// `agent_event_json`), the tool's own `on_execute` to run with them (none when it is the
    /// form's `onSubmit`, which the submission already ran), and the result: `result_expr` with
    /// `$event.agentInvoked` false, else a description of the submission. Returns
    /// `str event_json, str result, i32 m, m x write_action` (cursor). Evaluate the result
    /// again ([`Self::agent_tool_evaluate_result`]) after running a returned action.
    pub fn agent_tool_submission(
        &self,
        name: String,
        agent_event_json: String,
        store: Arc<StateStore>,
    ) -> Vec<u8> {
        let mut buf = Vec::new();
        let Some(spec) = self.agent_tool(&name) else {
            write_str(&mut buf, b"{}");
            write_str(&mut buf, b"");
            write_i32(&mut buf, 0);
            return buf;
        };
        let agent_event: serde_json::Value =
            serde_json::from_str(&agent_event_json).unwrap_or_else(|_| serde_json::json!({}));
        let agent_args = agent_event.get("args").cloned().unwrap_or_else(|| serde_json::json!({}));
        let mut args_sorted: std::collections::BTreeMap<String, serde_json::Value> =
            std::collections::BTreeMap::new();
        let trusted = store.is_route_trusted();
        let read = |key: &str| {
            store.get_evaluated_state(key).map(|v| v.to_json_value()).filter(|v| !v.is_null())
        };
        let submitted_form = (!spec.source_form_node_id.is_empty())
            .then(|| {
                let form_key = format!("__form_{}", spec.source_form_node_id);
                crate::gated_state_key_str(&form_key, trusted, StateWriteSource::LayoutCommand)
                    .and_then(|k| read(&k))
                    .and_then(|v| match v {
                        serde_json::Value::Object(m) => Some(m),
                        serde_json::Value::String(s) => {
                            serde_json::from_str::<serde_json::Value>(&s)
                                .ok()
                                .and_then(|p| p.as_object().cloned())
                        }
                        _ => None,
                    })
            })
            .flatten();
        for p in &spec.params {
            // Where the invocation (and the route's controls) wrote the key: through the route's
            // write gate, never falling back past the sandbox gate on untrusted routes.
            let from_state = if !p.bound_state_key.is_empty() {
                crate::gated_state_key_str(
                    &p.bound_state_key,
                    trusted,
                    StateWriteSource::LayoutCommand,
                )
                .and_then(|k| read(&k))
            } else if !p.implicit_state_key.is_empty() {
                submitted_form
                    .as_ref()
                    .and_then(|m| m.get(&p.implicit_state_key).or_else(|| m.get(&p.name)))
                    .cloned()
                    .or_else(|| {
                        crate::gated_state_key_str(
                            &p.implicit_state_key,
                            trusted,
                            StateWriteSource::LayoutCommand,
                        )
                        .and_then(|k| read(&k))
                    })
            } else {
                submitted_form.as_ref().and_then(|m| m.get(&p.name)).cloned()
            };
            if let Some(v) = from_state
                .map(|v| coerce_submitted_value(p.ty, &v))
                .or_else(|| agent_args.get(&p.name).cloned())
            {
                args_sorted.insert(p.name.clone(), v);
            }
        }
        let args: serde_json::Map<String, serde_json::Value> = args_sorted.into_iter().collect();
        let event = execute_event(args.clone(), false);
        let result = match &spec.result_expr {
            Some(expr) => evaluate_with_event(&store, expr, &event)
                .map(|v| format_result(&v))
                .unwrap_or_default(),
            None => format_result(&serde_json::Value::String(format!(
                "The user submitted the form with {}.",
                serde_json::Value::Object(args)
            ))),
        };
        let action = if spec.submits {
            None
        } else {
            spec.on_execute.as_ref().map(|a| crate::mcp_apps::action_with_event(a, &event))
        };
        write_str(&mut buf, event.to_string().as_bytes());
        write_str(&mut buf, result.as_bytes());
        write_i32(&mut buf, i32::from(action.is_some()));
        if let Some(a) = &action {
            write_action(&mut buf, a.as_view());
        }
        buf
    }
}

#[cfg(test)]
#[path = "agent_tools_tests.rs"]
mod tests;
