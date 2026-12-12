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

//! Agent tools (`useTool`, `UIScreen.agent_tools`) on the web: WebMCP.
//!
//! Two surfaces, kept in step by the runtime's `webmcp` plugin
//! (`client/web/runtime/src/plugins/webmcp.ts`):
//!
//! - **Declarative.** A form-linked tool with no `availability_guard` and no `exposed_to` is
//!   stamped onto its `<form>` (`toolname`, `tooldescription`, `toolautosubmit`) and its controls
//!   (`toolparamdescription`), so a WebMCP browser discovers it before any script runs, or with
//!   none.
//! - **Imperative.** Every tool is in one JSON table inside the root, like the lifecycle scopes and
//!   the MCP App embeds, so an SPA navigation carries it with the markup it belongs to:
//!
//! ```text
//! <script type="application/json" ae-tools>[{
//!   "name": author name, "wireName"?: agent-facing alias (AE1098),
//!   "title"?, "description",
//!   "params": [{"name", "wireName"?, "description"?, "type", "required"?,
//!               "enum"?, "pattern"?, "boundNodeId"?, "boundStateKey"?,
//!               "stamp"?, "properties"?}],
//!   "guard"?: manifest id of `availability_guard`,
//!   "result"?: manifest id of `result_expr`,
//!   "execute"?: manifest action id of `on_execute`,
//!   "readOnlyHint"?, "consequentialHint"?, "untrustedContentHint"?,
//!   "exposedTo"?: [origin], "form"?: `<form>` node id, "autoSubmit"?,
//!   "stamp"?: declarative `<form>` attributes stamped for browsers without a model context,
//!   "submits"?: `execute` is the form's own `onSubmit`
//! }]</script>
//! ```
//!
//! Optional keys are left out when empty or false. Every expression and action
//! is an ordinary manifest entry, so an untrusted route's script handlers stay
//! in its sandbox like any other handler, and no program text reaches the
//! table. When the page has a model context (`document.modelContext`, or
//! `navigator.modelContext`) the plugin takes the stamped forms over: it
//! removes their attributes and registers every tool itself, so a tool is
//! never registered twice.

use super::actions::manifest_action;
use std::collections::HashMap;

/// The attribute on the JSON table of a screen's agent tools.
pub(crate) const ATTR_TOOLS_TABLE: &str = "ae-tools";

/// WebMCP's declarative form attributes.
pub(crate) const ATTR_TOOL_NAME: &str = "toolname";
pub(crate) const ATTR_TOOL_DESCRIPTION: &str = "tooldescription";
pub(crate) const ATTR_TOOL_AUTO_SUBMIT: &str = "toolautosubmit";
pub(crate) const ATTR_TOOL_PARAM_DESCRIPTION: &str = "toolparamdescription";

/// Whether `name` is a valid WebMCP tool or parameter name: 1-128 characters
/// of `[A-Za-z0-9_.-]` (the compiler reports AE1100 otherwise; a tool that
/// still carries one is left out rather than handed to the browser).
pub(crate) fn is_valid_tool_name(name: &str) -> bool {
    (1..=128).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
}

/// The name agents see: the compiler's `wire_name` alias, else the name.
fn effective_name<'s>(name: &'s str, wire_name: &'s str) -> &'s str {
    if wire_name.is_empty() {
        name
    } else {
        wire_name
    }
}

fn str_of<'s>(s: &'s protobuf::ProtoStr) -> &'s str {
    s.to_str().unwrap_or("")
}

/// The declarative stamp of one `<form>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FormStamp {
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) auto_submit: bool,
}

/// The declarative WebMCP attributes of a screen, by node id: computed once
/// per render from `UIScreen.agent_tools` and the tree, then appended to each
/// element's attributes by the visitor.
#[derive(Debug, Default)]
pub(crate) struct AgentToolStamps {
    forms: HashMap<String, FormStamp>,
    params: HashMap<String, String>,
}

impl AgentToolStamps {
    /// The stamps of `screen`: one per form-linked tool without an
    /// `availability_guard` or `exposed_to` (a guarded tool is only ever
    /// registered by the runtime, which can withdraw it), and one per control
    /// that tool's
    /// parameters fill, unless the browser would already describe the
    /// parameter that way (from the control's `<label>`).
    pub(crate) fn from_screen(
        screen: &layout_rust_proto::UIScreenView<'_>,
        is_trusted: bool,
    ) -> Self {
        let mut stamps = Self::default();
        let tools = screen.agent_tools();
        if tools.is_empty() {
            return stamps;
        }
        let mut labels: HashMap<String, Vec<String>> = HashMap::new();
        collect_labels(&screen.root(), &mut labels);
        for tool in tools.iter() {
            let form = str_of(tool.source_form_node_id());
            let name = effective_name(str_of(tool.name()), str_of(tool.wire_name()));
            // A tool restricted to some origins (`exposed_to`) is registered by
            // the runtime only: a declarative form cannot carry the list.
            if form.is_empty()
                || tool.has_availability_guard()
                || !tool.exposed_to().is_empty()
                || !is_valid_tool_name(str_of(tool.name()))
                || !is_valid_tool_name(name)
                || stamps.forms.contains_key(form)
            {
                // A form declares one tool: the first tool linking it wins
                // the declarative surface; the runtime registers the rest.
                continue;
            }
            stamps.forms.insert(
                form.to_string(),
                FormStamp {
                    name: name.to_string(),
                    description: str_of(tool.description()).trim().to_string(),
                    auto_submit: tool.auto_submit() && (is_trusted || !tool.consequential_hint()),
                },
            );
            for param in tool.parameters().iter() {
                let control = str_of(param.bound_node_id());
                let description = str_of(param.description()).trim();
                if control.is_empty() || description.is_empty() {
                    continue;
                }
                let labelled =
                    labels.get(control).is_some_and(|texts| texts.iter().any(|t| t == description));
                if !labelled {
                    stamps
                        .params
                        .entry(control.to_string())
                        .or_insert_with(|| description.to_string());
                }
            }
        }
        stamps
    }

    /// Whether no element gets a stamp.
    pub(crate) fn is_empty(&self) -> bool {
        self.forms.is_empty() && self.params.is_empty()
    }

    /// Appends the WebMCP attributes of `node_id` (a stamped `<form>` or one
    /// of its controls) to `attrs`.
    pub(crate) fn append_attrs(&self, node_id: &str, is_form: bool, attrs: &mut String) {
        if node_id.is_empty() {
            return;
        }
        if is_form {
            if let Some(stamp) = self.forms.get(node_id) {
                attrs.push_str(&format!(
                    " {ATTR_TOOL_NAME}=\"{}\"",
                    crate::escape_html(&stamp.name)
                ));
                if !stamp.description.is_empty() {
                    attrs.push_str(&format!(
                        " {ATTR_TOOL_DESCRIPTION}=\"{}\"",
                        crate::escape_html(&stamp.description)
                    ));
                }
                if stamp.auto_submit {
                    attrs.push(' ');
                    attrs.push_str(ATTR_TOOL_AUTO_SUBMIT);
                }
            }
            return;
        }
        if let Some(description) = self.params.get(node_id) {
            attrs.push_str(&format!(
                " {ATTR_TOOL_PARAM_DESCRIPTION}=\"{}\"",
                crate::escape_html(description)
            ));
        }
    }
}

/// The trimmed text of `node`'s subtree (its `text_value`s, in order).
fn subtree_text(node: &layout_rust_proto::UINodeView<'_>, out: &mut String) {
    let text = str_of(node.text_value()).trim();
    if !text.is_empty() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(text);
    }
    for child in node.children().iter() {
        subtree_text(&child, out);
    }
}

/// The ids of the form controls in `node`'s subtree.
fn subtree_controls(node: &layout_rust_proto::UINodeView<'_>, out: &mut Vec<String>) {
    let id = str_of(node.id());
    if !id.is_empty() && !node.form_field_name().is_empty() {
        out.push(id.to_string());
    }
    for child in node.children().iter() {
        subtree_controls(&child, out);
    }
}

/// The texts the browser can take a control's parameter description from, by
/// control id: its own `label`, its `aria-label`, and the text of a `<label>`
/// that names it (`htmlFor`) or wraps it.
fn collect_labels(
    node: &layout_rust_proto::UINodeView<'_>,
    labels: &mut HashMap<String, Vec<String>>,
) {
    let id = str_of(node.id());
    if !id.is_empty() {
        for text in [str_of(node.label()), str_of(node.a11y_label())] {
            let text = text.trim();
            if !text.is_empty() {
                labels.entry(id.to_string()).or_default().push(text.to_string());
            }
        }
    }
    if node.semantic_tag() == layout_rust_proto::SemanticTag::Label {
        let mut text = String::new();
        subtree_text(node, &mut text);
        if !text.is_empty() {
            let target = str_of(node.labels_node_id());
            let mut targets = Vec::new();
            if target.is_empty() {
                subtree_controls(node, &mut targets);
                // The HTML label wraps its first labelable descendant only.
                targets.truncate(1);
            } else {
                targets.push(target.to_string());
            }
            for t in targets {
                labels.entry(t).or_default().push(text.clone());
            }
        }
    }
    for child in node.children().iter() {
        collect_labels(&child, labels);
    }
}

/// The node with `id` in `node`'s subtree.
fn find_node<'n>(
    node: &layout_rust_proto::UINodeView<'n>,
    id: &str,
) -> Option<layout_rust_proto::UINodeView<'n>> {
    if str_of(node.id()) == id {
        return Some(*node);
    }
    node.children().iter().find_map(|c| find_node(&c, id))
}

/// Whether `execute_id` is the manifest id of `form`'s own `onSubmit`: the
/// tool declares no `execute` and runs the form's handler, which the page
/// already runs when the user submits the form.
fn executes_form_submit(
    screen: &layout_rust_proto::UIScreenView<'_>,
    form: &str,
    execute_id: &str,
    is_trusted: bool,
) -> bool {
    let Some(node) = find_node(&screen.root(), form) else {
        return false;
    };
    node.actions()
        .iter()
        .find(|a| str_of(a.trigger()) == crate::constants::TRIGGER_SUBMIT)
        .and_then(|a| manifest_action(&a, is_trusted))
        .is_some_and(|m| m.id == execute_id)
}

/// The manifest id of an expression (added to `manifest_entries`), or `None`
/// when it is absent or does not lower.
fn expr_id(
    manifest_entries: &mut HashMap<String, String>,
    present: bool,
    ast: crate::ProtoExprView<'_>,
) -> Option<String> {
    if !present {
        return None;
    }
    let js = crate::expr::proto_ast_to_js_body(&ast);
    if js.is_empty() {
        return None;
    }
    let id = crate::expr::compute_expression_hash(&crate::expr::proto_ast_to_expr_string(&ast));
    manifest_entries.insert(id.clone(), js);
    Some(id)
}

fn param_type_name(ty: layout_rust_proto::AgentToolParamType) -> &'static str {
    use layout_rust_proto::AgentToolParamType as T;
    match ty {
        T::Number => "number",
        T::Integer => "integer",
        T::Boolean => "boolean",
        T::StringArray => "string_array",
        T::Object => "object",
        _ => "string",
    }
}

/// The table entry of one parameter, or `None` when its name is invalid.
fn param_spec(
    param: &layout_rust_proto::AgentToolParamView<'_>,
    depth: u32,
    stamped_params: Option<&HashMap<String, String>>,
) -> Option<serde_json::Value> {
    let name = str_of(param.name());
    let wire = str_of(param.wire_name());
    if !is_valid_tool_name(name) || (!wire.is_empty() && !is_valid_tool_name(wire)) {
        return None;
    }
    let mut spec = serde_json::Map::new();
    spec.insert("name".into(), name.into());
    if !wire.is_empty() {
        spec.insert("wireName".into(), wire.into());
    }
    let description = str_of(param.description()).trim();
    if !description.is_empty() {
        spec.insert("description".into(), description.into());
    }
    spec.insert("type".into(), param_type_name(param.r#type()).into());
    if param.required() {
        spec.insert("required".into(), true.into());
    }
    let enums: Vec<serde_json::Value> =
        param.enum_values().iter().map(|v| str_of(v).into()).collect();
    if !enums.is_empty() {
        spec.insert("enum".into(), enums.into());
    }
    let bound_node_id = str_of(param.bound_node_id());
    for (key, value) in [
        ("pattern", str_of(param.pattern())),
        ("boundNodeId", bound_node_id),
        ("boundStateKey", str_of(param.bound_state_key())),
    ] {
        if !value.is_empty() {
            spec.insert(key.into(), value.into());
        }
    }
    if depth == 0
        && !bound_node_id.is_empty()
        && !description.is_empty()
        && stamped_params.and_then(|m| m.get(bound_node_id)).is_some_and(|d| d == description)
    {
        spec.insert("stamp".into(), true.into());
    }
    // Nesting is bounded by the source; the cap only keeps a malformed layout
    // from recursing without end.
    if param.r#type() == layout_rust_proto::AgentToolParamType::Object && depth < 8 {
        let props: Vec<serde_json::Value> =
            param.properties().iter().filter_map(|p| param_spec(&p, depth + 1, None)).collect();
        if !props.is_empty() {
            spec.insert("properties".into(), props.into());
        }
    }
    Some(serde_json::Value::Object(spec))
}

/// The `<script>` holding the JSON table of the screen's agent tools (see the
/// module docs), with every expression and action added to
/// `manifest_entries`; `None` when the screen has no valid tool. Tools with an
/// invalid or duplicate agent-facing name are left out.
pub(crate) fn tool_table_html(
    screen: &layout_rust_proto::UIScreenView<'_>,
    stamps: &AgentToolStamps,
    manifest_entries: &mut HashMap<String, String>,
    is_trusted: bool,
) -> Option<String> {
    let mut specs = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for tool in screen.agent_tools().iter() {
        let name = str_of(tool.name());
        let wire = str_of(tool.wire_name());
        let effective = effective_name(name, wire);
        if !is_valid_tool_name(name)
            || (!wire.is_empty() && !is_valid_tool_name(wire))
            || !seen.insert(effective.to_string())
        {
            continue;
        }
        let form = str_of(tool.source_form_node_id());
        let is_stamped =
            !form.is_empty() && stamps.forms.get(form).is_some_and(|s| s.name == effective);
        let mut spec = serde_json::Map::new();
        spec.insert("name".into(), name.into());
        if !wire.is_empty() {
            spec.insert("wireName".into(), wire.into());
        }
        let title = str_of(tool.title()).trim();
        if !title.is_empty() {
            spec.insert("title".into(), title.into());
        }
        spec.insert("description".into(), str_of(tool.description()).trim().into());
        let params: Vec<serde_json::Value> = tool
            .parameters()
            .iter()
            .filter_map(|p| param_spec(&p, 0, is_stamped.then_some(&stamps.params)))
            .collect();
        spec.insert("params".into(), params.into());
        if let Some(id) =
            expr_id(manifest_entries, tool.has_availability_guard(), tool.availability_guard())
        {
            spec.insert("guard".into(), id.into());
        }
        if let Some(id) = expr_id(manifest_entries, tool.has_result_expr(), tool.result_expr()) {
            spec.insert("result".into(), id.into());
        }
        let mut execute_id = None;
        if tool.has_on_execute() {
            if let Some(m) = manifest_action(&tool.on_execute(), is_trusted) {
                manifest_entries.insert(m.id.clone(), m.body);
                spec.insert("execute".into(), m.id.clone().into());
                execute_id = Some(m.id);
            }
        }
        for (key, on) in [
            ("readOnlyHint", tool.read_only_hint()),
            ("consequentialHint", tool.consequential_hint()),
            ("untrustedContentHint", tool.untrusted_content_hint() || !is_trusted),
            ("untrusted", !is_trusted),
        ] {
            if on {
                spec.insert(key.into(), true.into());
            }
        }
        let exposed: Vec<serde_json::Value> = tool
            .exposed_to()
            .iter()
            .map(|o| str_of(o).trim().to_string())
            .filter(|o| !o.is_empty())
            .map(Into::into)
            .collect();
        if !exposed.is_empty() {
            spec.insert("exposedTo".into(), exposed.into());
        }
        if !form.is_empty() {
            spec.insert("form".into(), form.into());
            if tool.auto_submit() && (is_trusted || !tool.consequential_hint()) {
                spec.insert("autoSubmit".into(), true.into());
            }
            if is_stamped {
                spec.insert("stamp".into(), true.into());
            }
            if execute_id.is_some_and(|id| executes_form_submit(screen, form, &id, is_trusted)) {
                spec.insert("submits".into(), true.into());
            }
        }
        specs.push(serde_json::Value::Object(spec));
    }
    if specs.is_empty() {
        return None;
    }
    let json = serde_json::to_string(&specs).ok()?;
    Some(format!(
        "<script type=\"application/json\" {ATTR_TOOLS_TABLE}>{}</script>",
        crate::js::json_in_script(&json)
    ))
}
