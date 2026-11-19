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

//! Interactive components: buttons and actions, form inputs with two-way
//! binding and validation, tabs and modals. Continues [`crate::lower`]'s
//! single in-place walk.

use layout_rust_proto::{
    BindingField, CommandType, ComponentVariant, InputMode, InputType, NodeType, StackDirection,
    UINodeMut,
};

use crate::diag::{self, Code};
use crate::expr::{self, classify, Dyn, PathTarget};
use crate::json::Value;
use crate::lower::{scope, set_card_surface, Emitter, SPACE_MD, SPACE_SM};

/// The trigger Aether's compilers use for a button press.
const TRIGGER_CLICK: &str = "onClick";

/// Server action params an action endpoint reads to rebuild a v1.0 `action`
/// message. Everything else in `params` is the event's resolved `context`.
pub const PARAM_ROUTE: &str = "__a2ui_route";
pub const PARAM_SURFACE: &str = "__a2ui_surface";
pub const PARAM_EVENT: &str = "__a2ui_event";
pub const PARAM_SOURCE: &str = "__a2ui_source";
pub const PARAM_USER_MESSAGE: &str = "__a2ui_user_message";
pub const PARAM_DATA_MODEL: &str = "__a2ui_data_model";
/// The surface's non-basic `createSurface.catalogId`, so the action message
/// advertises it in `clientCapabilities.supportedCatalogIds` (a comma-separated
/// string or JSON array of catalog ids).
pub const PARAM_CATALOG_IDS: &str = "__a2ui_catalog_ids";
/// The surface's A2UI protocol version when not the default `"v1.0"` (e.g.
/// `"v0.9"` or `"v0.9.1"`), so [`crate::action_message`] echoes the matching
/// envelope version.
pub const PARAM_VERSION: &str = "__a2ui_version";
/// When `action.functionCall` dispatches an agent-side function (`callAgentFunction`),
/// the function name is stamped here instead of `PARAM_EVENT`.
pub const PARAM_CALL_AGENT_FUNCTION: &str = "__a2ui_call_agent_function";
/// The unique `functionCallId` for a `callAgentFunction` invocation.
pub const PARAM_FUNCTION_CALL_ID: &str = "__a2ui_function_call_id";
/// Optional `catalogId` override on `callAgentFunction.callFunction`.
pub const PARAM_FUNCTION_CATALOG_ID: &str = "__a2ui_function_catalog_id";

/// How an input's value binding resolved.
enum InputBinding {
    /// Two-way: the input writes `key` and reads it back.
    Key(String),
    /// Read-only (a row field or a computed value).
    ReadOnly,
}

impl<'a, 'd> Emitter<'a, 'd> {
    /// A synthetic state key owned by component `id` (`<prefix>.__<kind>.<id>`).
    fn local_key(&self, kind: &str, id: &str) -> String {
        format!("{}.__{}.{}", self.prefix, kind, crate::data::key_segment(id))
    }

    fn seed(
        &mut self,
        key: &str,
        value: Option<Value<'d>>,
        default: impl FnOnce(&mut layout_rust_proto::LiteralValue),
    ) {
        let mut lit = layout_rust_proto::LiteralValue::new();
        match value {
            Some(v) => crate::data::write_literal(v, &mut lit.as_mut()),
            None => default(&mut lit),
        }
        self.extra_state.push((key.to_string(), lit));
    }

    /// Wires an input's `value` (two-way when it is a writable state path).
    fn input_value(
        &mut self,
        node: &mut UINodeMut<'_>,
        id: &'d str,
        value: Option<Value<'d>>,
        field: BindingField,
        kind: &str,
    ) -> InputBinding {
        let binding = match value.map(classify) {
            Some(Dyn::Path(p)) => match expr::path_target(&scope!(self, id), p) {
                PathTarget::State(key) => InputBinding::Key(key),
                PathTarget::Computed => {
                    diag::component_warning(
                        self.sink,
                        Code::ReadOnlyBinding,
                        self.opts.file,
                        id,
                        &format!("'{p}' cannot be written by an input (a list row field or index); the field is read-only"),
                    );
                    InputBinding::ReadOnly
                }
            },
            Some(Dyn::Call(_)) => InputBinding::ReadOnly,
            Some(Dyn::Literal(l)) => {
                let key = self.local_key(kind, id);
                self.seed(&key, Some(l), |_| {});
                InputBinding::Key(key)
            }
            None => {
                let key = self.local_key(kind, id);
                if field == BindingField::Checked {
                    self.seed(&key, None, |lit| lit.set_bool_value(false));
                } else {
                    self.seed(&key, None, |lit| lit.set_string_value(""));
                }
                InputBinding::Key(key)
            }
        };
        match (&binding, value) {
            (InputBinding::Key(key), _) => {
                node.set_input_state_key(key);
                let mut bindings = node.state_bindings_mut();
                let mut b = bindings.push_default();
                b.set_field(field);
                expr::ident(&mut b.ast_mut(), key);
            }
            (InputBinding::ReadOnly, Some(v)) => self.bind(node, id, field, v),
            (InputBinding::ReadOnly, None) => {}
        }
        binding
    }

    /// `checks` -> `ValidationRule`s evaluated by every client.
    pub(crate) fn validation(&mut self, node: &mut UINodeMut<'_>, id: &'d str, comp: Value<'d>) {
        let Some(checks) = comp.get("checks").filter(|c| c.is_array()) else { return };
        for check in checks.elements() {
            let Some(cond) = check.get("condition") else {
                diag::component_warning(
                    self.sink,
                    Code::InvalidProperty,
                    self.opts.file,
                    id,
                    "a CheckRule requires \"condition\"",
                );
                continue;
            };
            let mut rules = node.validation_rules_mut();
            let mut rule = rules.push_default();
            rule.set_rule_type(rule_type(cond));
            let sc = scope!(self, id);
            let msg = check
                .get("message")
                .and_then(|m| m.as_str())
                .filter(|s| !s.is_empty())
                .or_else(|| expr::validation_result_message(&sc, cond))
                .unwrap_or("Invalid value");
            rule.set_error_message(msg);
            expr::write_boolean(&sc, cond, &mut rule.cel_condition_mut(), self.sink);
            if expr::call_name(cond) == Some("regex") {
                if let Some(p) =
                    cond.get("args").and_then(|a| a.get("pattern")).and_then(|p| p.as_str())
                {
                    rule.set_pattern(p);
                }
            }
        }
        if checks
            .elements()
            .any(|c| c.get("condition").and_then(expr::call_name) == Some("required"))
        {
            node.set_a11y_required(true);
        }
    }

    /// A visible label: the control's own `label` field when static, else a
    /// bound caption above it.
    fn label(&mut self, node: &mut UINodeMut<'_>, id: &'d str, comp: Value<'d>) {
        if let Some(label) = comp.get("label") {
            match classify(label) {
                Dyn::Literal(l) => {
                    if let Some(s) = l.as_str() {
                        node.set_label(s);
                        node.set_a11y_label(s);
                    }
                }
                _ => self.bind(node, id, BindingField::A11YLabel, label),
            }
        }
    }

    /// Lowers a form control under a visible label: `node` becomes a column
    /// holding a caption `Text` and the control (`<id>__control`), so the
    /// label renders the same on every client. Without a `label` the control
    /// is `node` itself.
    fn labeled(
        &mut self,
        node: &mut UINodeMut<'_>,
        id: &'d str,
        comp: Value<'d>,
        control: fn(&mut Self, &mut UINodeMut<'_>, &'d str, Value<'d>),
    ) {
        let Some(label) = comp.get("label") else {
            control(self, node, id, comp);
            return;
        };
        let nid = self.node_id(id);
        let control_id = format!("{nid}__control");
        node.set_type(NodeType::Stack);
        {
            let mut ls = node.layout_style_mut();
            ls.set_direction(StackDirection::Vertical);
            ls.gap_mut().set_dp(4.0);
            ls.width_mut().set_percentage(1.0);
        }
        {
            let mut kids = node.children_mut();
            let mut caption = kids.push_default();
            caption.set_id(&format!("{nid}__label"));
            caption.set_type(NodeType::Text);
            caption.set_semantic_tag(layout_rust_proto::SemanticTag::Label);
            caption.set_labels_node_id(&control_id);
            {
                let mut ls = caption.layout_style_mut();
                let mut ts = ls.text_style_mut();
                ts.font_size_mut().set_dp(14.0);
                ts.set_font_weight(500);
            }
            self.string_prop(
                &mut caption,
                id,
                label,
                |n, s| n.set_text_value(s),
                BindingField::Value,
            );
        }
        let mut kids = node.children_mut();
        let mut ctl = kids.push_default();
        ctl.set_id(&control_id);
        control(self, &mut ctl, id, comp);
        if let Some(Dyn::Literal(l)) = Some(classify(label)) {
            if let Some(s) = l.as_str() {
                ctl.set_a11y_label(s);
            }
        }
    }

    /// Mirrors a control's change into `key` (`SET_STATE key = $event.<field>`),
    /// the wiring Aether's JSX compiler emits for checkboxes and date pickers.
    fn on_change_write(&mut self, node: &mut UINodeMut<'_>, key: &str, event_field: &str) {
        let mut acts = node.actions_mut();
        let mut act = acts.push_default();
        act.set_trigger("onChange");
        let mut cmds = act.commands_mut();
        let mut cmd = cmds.push_default();
        cmd.set_type(CommandType::SetState);
        let mut ssp = cmd.set_state_params_mut();
        ssp.set_key(key);
        expr::ident(&mut ssp.value_expr_mut(), event_field);
    }

    // -----------------------------------------------------------------------
    // Button and actions.
    // -----------------------------------------------------------------------

    pub(crate) fn button(&mut self, node: &mut UINodeMut<'_>, id: &'d str, comp: Value<'d>) {
        node.set_type(NodeType::Button);
        let variant = comp.get("variant").and_then(|v| v.as_str()).unwrap_or("default");
        node.set_variant(match variant {
            "primary" => ComponentVariant::Primary,
            "borderless" => ComponentVariant::Ghost,
            _ => ComponentVariant::Secondary,
        });
        if variant == "primary" {
            if let Some(argb) = self
                .surface
                .theme
                .and_then(|t| t.get("primaryColor"))
                .and_then(|v| v.as_str())
                .and_then(crate::model::parse_hex_rgb)
            {
                node.layout_style_mut().background_color_mut().set_argb(argb);
            }
        }
        match comp.get("child").and_then(|c| c.as_str()) {
            Some(child) => {
                self.emit_child(node, child);
                demote_button_text_tags(node);
            }
            None => diag::component_warning(
                self.sink,
                Code::InvalidProperty,
                self.opts.file,
                id,
                "Button requires \"child\"",
            ),
        }
        if let Some(checks) = comp.get("checks").filter(|c| c.is_array() && c.len() > 0) {
            // A button is enabled only while every check passes.
            let conds: Vec<Value<'d>> =
                checks.elements().filter_map(|c| c.get("condition")).collect();
            let mut bindings = node.state_bindings_mut();
            let mut b = bindings.push_default();
            b.set_field(BindingField::Disabled);
            let sc = scope!(self, id);
            let sink = &mut *self.sink;
            expr::call(&mut b.ast_mut(), "!_", 1, |_, a| expr::write_all(&sc, &conds, a, sink));
        }
        match comp.get("action") {
            Some(action) => self.action(node, id, action),
            None => diag::component_warning(
                self.sink,
                Code::InvalidProperty,
                self.opts.file,
                id,
                "Button requires \"action\"",
            ),
        }
    }

    /// An A2UI `Action` as the node's `onClick` commands.
    pub(crate) fn action(&mut self, node: &mut UINodeMut<'_>, id: &'d str, action: Value<'d>) {
        self.action_with_trigger(node, id, TRIGGER_CLICK, action);
    }

    /// An A2UI `Action` bound to a specific `trigger` name (`onClick`, `onLoad`, `onMarkerTap`,
    /// ...).
    pub(crate) fn action_with_trigger(
        &mut self,
        node: &mut UINodeMut<'_>,
        id: &'d str,
        trigger: &str,
        action: Value<'d>,
    ) {
        if let Some(event) = action.get("event") {
            self.event_action(node, id, trigger, event);
        } else if let Some(call) = action.get("functionCall") {
            self.function_action(node, id, trigger, call);
        } else {
            diag::component_warning(
                self.sink,
                Code::InvalidProperty,
                self.opts.file,
                id,
                "an Action requires \"event\" or \"functionCall\"",
            );
        }
    }

    /// `action.event` -> `SERVER_ACTION` to the app's action endpoint, carrying the
    /// event's resolved `context` (evaluated per row inside a repeater), then
    /// a replace-navigation to this route so the client fetches the surface
    /// the agent answered with.
    fn event_action(
        &mut self,
        node: &mut UINodeMut<'_>,
        id: &'d str,
        trigger: &str,
        event: Value<'d>,
    ) {
        let Some(name) = event.get("name").and_then(|n| n.as_str()) else {
            diag::component_warning(
                self.sink,
                Code::InvalidProperty,
                self.opts.file,
                id,
                "action.event requires \"name\"",
            );
            return;
        };
        let Some(action_url) = self.opts.action_url else {
            // A static surface: nothing receives the event.
            self.sink.push(
                aether_common::AetherDiagnostic::suggestion(
                    Code::UnwiredAction.as_str(),
                    "Action not wired",
                    &format!(
                        "action '{name}' has no receiver: list \"{}\" in sandbox.allowed_rpc and serve it to forward events to an agent",
                        crate::ACTION_URL
                    ),
                    self.opts.file,
                )
                .with_node_id(id),
            );
            return;
        };
        let mut actions = node.actions_mut();
        let mut act = actions.push_default();
        act.set_trigger(trigger);
        let mut cmds = act.commands_mut();
        let mut cmd = cmds.push_default();
        cmd.set_type(CommandType::ServerAction);
        let mut sap = cmd.server_action_params_mut();
        sap.set_url(action_url);
        sap.set_error_state_key(&format!("{}.__a2ui_error", self.prefix));
        if let Some(ep) = self.opts.endpoints {
            use aether_common::endpoints::{EndpointAuth, Transport};
            use layout_rust_proto::{ActionTransport, EndpointAuth as ProtoEndpointAuth};
            let resolved = ep.resolve(action_url);
            if resolved.mobile == Transport::Grpc {
                sap.set_mobile_transport(ActionTransport::Grpc);
            }
            if resolved.web == Transport::Grpc {
                sap.set_web_transport(ActionTransport::Grpc);
            }
            if resolved.uses_grpc() {
                sap.set_grpc_path(resolved.grpc_path.as_str());
            }
            if !resolved.endpoint_origin.is_empty() {
                sap.set_endpoint_origin(resolved.endpoint_origin.as_str());
            }
            if resolved.timeout_ms > 0 {
                sap.set_timeout_ms(resolved.timeout_ms);
            }
            match resolved.auth {
                EndpointAuth::None => {}
                EndpointAuth::Cookie => sap.set_auth(ProtoEndpointAuth::Cookie),
                EndpointAuth::Bearer => sap.set_auth(ProtoEndpointAuth::Bearer),
                EndpointAuth::Session => sap.set_auth(ProtoEndpointAuth::Session),
            }
        }
        {
            let sc = scope!(self, id);
            let sink = &mut *self.sink;
            let mut params = sap.params_expr_mut();
            let mut st = params.struct_expr_mut();
            let mut entries = st.entries_mut();
            for (k, v) in [
                (PARAM_ROUTE, self.opts.route),
                (PARAM_SURFACE, self.surface.id),
                (PARAM_EVENT, name),
                (PARAM_SOURCE, id),
            ] {
                let mut e = entries.push_default();
                e.set_field_key(k);
                expr::cstr(&mut e.value_mut(), v);
            }
            if self.surface.version != crate::model::PROTOCOL_VERSION {
                let mut e = entries.push_default();
                e.set_field_key(PARAM_VERSION);
                expr::cstr(&mut e.value_mut(), self.surface.version);
            }
            if let Some(msg) = event.get("userMessage") {
                let mut e = entries.push_default();
                e.set_field_key(PARAM_USER_MESSAGE);
                expr::write_value(&sc, msg, &mut e.value_mut(), sink);
            }
            if self.surface.send_data_model {
                let mut e = entries.push_default();
                e.set_field_key(PARAM_DATA_MODEL);
                expr::write_path(&sc, "/", &mut e.value_mut());
            }
            if let Some(cat) = self
                .surface
                .catalog_id
                .map(str::trim)
                .filter(|c| !c.is_empty() && !crate::catalog::is_basic_catalog_id(c))
            {
                let mut e = entries.push_default();
                e.set_field_key(PARAM_CATALOG_IDS);
                expr::cstr(&mut e.value_mut(), cat);
            }
            if let Some(ctx) = event.get("context").filter(|c| c.is_object()) {
                for (k, v) in ctx.members() {
                    let mut e = entries.push_default();
                    e.set_field_key(k);
                    expr::write_value(&sc, v, &mut e.value_mut(), sink);
                }
            }
        }
        if self.opts.reload_on_action {
            let mut ok = sap.on_success_mut();
            let mut nav = ok.push_default();
            nav.set_type(CommandType::Navigate);
            let mut np = nav.navigate_params_mut();
            np.set_screen_id(self.opts.route);
            np.set_replace(true);
        }
    }

    /// `action.functionCall`: `openUrl` navigates; agent-targeted functions
    /// dispatch a `callAgentFunction` server action when `action_url` is set.
    fn function_action(
        &mut self,
        node: &mut UINodeMut<'_>,
        id: &'d str,
        trigger: &str,
        call: Value<'d>,
    ) {
        let name = expr::call_name(call).unwrap_or("");
        if name.is_empty() {
            diag::component_warning(
                self.sink,
                Code::InvalidProperty,
                self.opts.file,
                id,
                "action.functionCall requires \"@call\" (or \"call\")",
            );
            return;
        }
        if name != "openUrl" {
            if let Some(fspec) = self.active_catalog.function_spec(name) {
                if !fspec.allowed_callers.allows_renderer() {
                    let msg = format!(
                        "functionCall '{name}' has allowedCallers '{}' and cannot be invoked by the renderer",
                        fspec.allowed_callers.as_str()
                    );
                    if self.opts.strict {
                        diag::component_error(
                            self.sink,
                            Code::UnsupportedExpression,
                            self.opts.file,
                            id,
                            &msg,
                        );
                    } else {
                        diag::component_warning(
                            self.sink,
                            Code::UnsupportedExpression,
                            self.opts.file,
                            id,
                            &msg,
                        );
                    }
                    return;
                }
            }
            if let Some(action_url) = self.opts.action_url {
                let mut actions = node.actions_mut();
                let mut act = actions.push_default();
                act.set_trigger(trigger);
                let mut cmds = act.commands_mut();
                let mut cmd = cmds.push_default();
                cmd.set_type(CommandType::ServerAction);
                let mut sap = cmd.server_action_params_mut();
                sap.set_url(action_url);
                sap.set_error_state_key(&format!("{}.__a2ui_error", self.prefix));
                if let Some(ep) = self.opts.endpoints {
                    use aether_common::endpoints::{EndpointAuth, Transport};
                    use layout_rust_proto::{ActionTransport, EndpointAuth as ProtoEndpointAuth};
                    let resolved = ep.resolve(action_url);
                    if resolved.mobile == Transport::Grpc {
                        sap.set_mobile_transport(ActionTransport::Grpc);
                    }
                    if resolved.web == Transport::Grpc {
                        sap.set_web_transport(ActionTransport::Grpc);
                    }
                    if resolved.uses_grpc() {
                        sap.set_grpc_path(resolved.grpc_path.as_str());
                    }
                    if !resolved.endpoint_origin.is_empty() {
                        sap.set_endpoint_origin(resolved.endpoint_origin.as_str());
                    }
                    if resolved.timeout_ms > 0 {
                        sap.set_timeout_ms(resolved.timeout_ms);
                    }
                    match resolved.auth {
                        EndpointAuth::None => {}
                        EndpointAuth::Cookie => sap.set_auth(ProtoEndpointAuth::Cookie),
                        EndpointAuth::Bearer => sap.set_auth(ProtoEndpointAuth::Bearer),
                        EndpointAuth::Session => sap.set_auth(ProtoEndpointAuth::Session),
                    }
                }
                let call_id = call
                    .get("functionCallId")
                    .or_else(|| call.get("callId"))
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("{}-{}-{name}", self.surface.id, id));
                {
                    let sc = scope!(self, id);
                    let sink = &mut *self.sink;
                    let mut params = sap.params_expr_mut();
                    let mut st = params.struct_expr_mut();
                    let mut entries = st.entries_mut();
                    for (k, v) in [
                        (PARAM_ROUTE, self.opts.route),
                        (PARAM_SURFACE, self.surface.id),
                        (PARAM_CALL_AGENT_FUNCTION, name),
                        (PARAM_SOURCE, id),
                        (PARAM_FUNCTION_CALL_ID, call_id.as_str()),
                    ] {
                        let mut e = entries.push_default();
                        e.set_field_key(k);
                        expr::cstr(&mut e.value_mut(), v);
                    }
                    if let Some(fn_cat) = call
                        .get("catalogId")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        let mut e = entries.push_default();
                        e.set_field_key(PARAM_FUNCTION_CATALOG_ID);
                        expr::cstr(&mut e.value_mut(), fn_cat);
                    }
                    if self.surface.version != crate::model::PROTOCOL_VERSION {
                        let mut e = entries.push_default();
                        e.set_field_key(PARAM_VERSION);
                        expr::cstr(&mut e.value_mut(), self.surface.version);
                    }
                    if let Some(cat) = self
                        .surface
                        .catalog_id
                        .map(str::trim)
                        .filter(|c| !c.is_empty() && !crate::catalog::is_basic_catalog_id(c))
                    {
                        let mut e = entries.push_default();
                        e.set_field_key(PARAM_CATALOG_IDS);
                        expr::cstr(&mut e.value_mut(), cat);
                    }
                    if let Some(args) = call.get("args").filter(|a| a.is_object()) {
                        for (k, v) in args.members() {
                            let mut e = entries.push_default();
                            e.set_field_key(k);
                            expr::write_value(&sc, v, &mut e.value_mut(), sink);
                        }
                    }
                }
                if self.opts.reload_on_action {
                    let mut ok = sap.on_success_mut();
                    let mut nav = ok.push_default();
                    nav.set_type(CommandType::Navigate);
                    let mut np = nav.navigate_params_mut();
                    np.set_screen_id(self.opts.route);
                    np.set_replace(true);
                }
                return;
            }
            diag::component_warning(
                self.sink,
                Code::UnsupportedExpression,
                self.opts.file,
                id,
                &format!("functionCall '{name}' has no side effect to run as an action"),
            );
            return;
        }
        let Some(url) = call.get("args").and_then(|a| a.get("url")) else {
            diag::component_warning(
                self.sink,
                Code::InvalidProperty,
                self.opts.file,
                id,
                "openUrl requires \"url\"",
            );
            return;
        };
        let mut actions = node.actions_mut();
        let mut act = actions.push_default();
        act.set_trigger(trigger);
        let mut cmds = act.commands_mut();
        let mut cmd = cmds.push_default();
        cmd.set_type(CommandType::Navigate);
        let mut np = cmd.navigate_params_mut();
        match classify(url) {
            Dyn::Literal(l) => np.set_screen_id(l.as_str().unwrap_or("")),
            _ => expr::write_value(&scope!(self, id), url, &mut np.screen_id_expr_mut(), self.sink),
        }
    }

    // -----------------------------------------------------------------------
    // Inputs.
    // -----------------------------------------------------------------------

    pub(crate) fn text_field(&mut self, node: &mut UINodeMut<'_>, id: &'d str, comp: Value<'d>) {
        self.labeled(node, id, comp, Self::text_field_control);
    }

    fn text_field_control(&mut self, node: &mut UINodeMut<'_>, id: &'d str, comp: Value<'d>) {
        node.set_type(NodeType::Input);
        match comp.get("variant").and_then(|v| v.as_str()).unwrap_or("shortText") {
            "longText" => {
                node.set_input_type(InputType::Text);
                node.set_input_multiline(true);
                node.set_visible_line_count(4);
            }
            "number" => {
                node.set_input_type(InputType::Number);
                node.set_input_mode(InputMode::Decimal);
            }
            "obscured" => node.set_input_type(InputType::Password),
            "shortText" => node.set_input_type(InputType::Text),
            other => {
                diag::component_warning(
                    self.sink,
                    Code::InvalidProperty,
                    self.opts.file,
                    id,
                    &format!("unknown TextField variant '{other}'"),
                );
                node.set_input_type(InputType::Text);
            }
        }
        if let Some(p) = comp.get("placeholder") {
            self.string_prop(
                node,
                id,
                p,
                |n, s| n.set_input_placeholder(s),
                BindingField::InputPlaceholder,
            );
        }
        node.layout_style_mut().width_mut().set_percentage(1.0);
        let binding = self.input_value(node, id, comp.get("value"), BindingField::Value, "input");
        if let Some(pattern) =
            comp.get("validationRegexp").and_then(|v| v.as_str()).filter(|s| !s.is_empty())
        {
            let mut rules = node.validation_rules_mut();
            let mut rule = rules.push_default();
            rule.set_rule_type("pattern");
            rule.set_pattern(pattern);
            rule.set_error_message("Invalid value");
            let sc = scope!(self, id);
            let sink = &mut *self.sink;
            expr::call(&mut rule.cel_condition_mut(), "matches", 2, |i, a| {
                if i == 0 {
                    expr::call(a, "String", 1, |_, s| match (&binding, comp.get("value")) {
                        (InputBinding::Key(key), _) => expr::ident(s, key),
                        (InputBinding::ReadOnly, Some(v)) => expr::write_value(&sc, v, s, sink),
                        (InputBinding::ReadOnly, None) => expr::cstr(s, ""),
                    });
                } else {
                    expr::cstr(a, pattern);
                }
            });
        }
        self.validation(node, id, comp);
    }

    pub(crate) fn check_box(&mut self, node: &mut UINodeMut<'_>, id: &'d str, comp: Value<'d>) {
        node.set_type(NodeType::Checkbox);
        self.label(node, id, comp);
        if let InputBinding::Key(key) =
            self.input_value(node, id, comp.get("value"), BindingField::Checked, "check")
        {
            self.on_change_write(node, &key, "$event.checked");
        }
        self.validation(node, id, comp);
    }

    pub(crate) fn slider(&mut self, node: &mut UINodeMut<'_>, id: &'d str, comp: Value<'d>) {
        self.labeled(node, id, comp, Self::slider_control);
    }

    fn slider_control(&mut self, node: &mut UINodeMut<'_>, id: &'d str, comp: Value<'d>) {
        node.set_type(NodeType::Slider);
        let min = comp.get("min").and_then(|m| m.as_f64()).unwrap_or(0.0);
        let max = comp.get("max").and_then(|m| m.as_f64());
        if max.is_none() {
            diag::component_warning(
                self.sink,
                Code::InvalidProperty,
                self.opts.file,
                id,
                "Slider requires \"max\"",
            );
        }
        let max = max.unwrap_or(100.0);
        node.min_value_mut().set_number(min);
        node.max_value_mut().set_number(max);
        if let Some(steps) = comp.get("steps").and_then(|s| s.as_f64()).filter(|s| *s >= 1.0) {
            node.set_value_step((max - min) / steps);
        }
        node.set_slider_show_value_label(true);
        node.layout_style_mut().width_mut().set_percentage(1.0);
        self.input_value(node, id, comp.get("value"), BindingField::Value, "slider");
        self.validation(node, id, comp);
    }

    pub(crate) fn date_time(&mut self, node: &mut UINodeMut<'_>, id: &'d str, comp: Value<'d>) {
        self.labeled(node, id, comp, Self::date_time_control);
    }

    fn date_time_control(&mut self, node: &mut UINodeMut<'_>, id: &'d str, comp: Value<'d>) {
        node.set_type(NodeType::DatePicker);
        let date = comp.get("enableDate").and_then(|v| v.as_bool()).unwrap_or(false);
        let time = comp.get("enableTime").and_then(|v| v.as_bool()).unwrap_or(false);
        node.set_input_type(match (date, time) {
            (true, true) => InputType::DateTime,
            (false, true) => InputType::Time,
            _ => InputType::Date,
        });
        for (key, is_min) in [("min", true), ("max", false)] {
            if let Some(bound) = comp.get(key) {
                match classify(bound) {
                    Dyn::Literal(l) => {
                        if let Some(s) = l.as_str() {
                            if is_min {
                                node.min_value_mut().set_iso_8601(s);
                            } else {
                                node.max_value_mut().set_iso_8601(s);
                            }
                        }
                    }
                    _ => {
                        let field =
                            if is_min { BindingField::MinValue } else { BindingField::MaxValue };
                        self.bind(node, id, field, bound);
                    }
                }
            }
        }
        if let Some(output_fmt) = comp.get("outputFormat") {
            match output_fmt.as_str() {
                Some(fmt) if !fmt.is_empty() => {
                    let mut lit = layout_rust_proto::LiteralValue::new();
                    lit.set_string_value(fmt);
                    node.component_props_mut().insert("outputFormat", lit);
                }
                _ => diag::component_warning(
                    self.sink,
                    Code::InvalidProperty,
                    self.opts.file,
                    id,
                    "DateTimeInput.outputFormat must be a non-empty string",
                ),
            }
        }
        node.layout_style_mut().width_mut().set_percentage(1.0);
        if let InputBinding::Key(key) =
            self.input_value(node, id, comp.get("value"), BindingField::Value, "datetime")
        {
            self.on_change_write(node, &key, "$event.value");
        }
        self.validation(node, id, comp);
    }

    /// `ChoicePicker`: a picker over `options`. v1.0 values are string
    /// lists; a single-choice picker writes the chosen string, and reads the
    /// first element when the agent seeded a list.
    pub(crate) fn choice_picker(&mut self, node: &mut UINodeMut<'_>, id: &'d str, comp: Value<'d>) {
        self.labeled(node, id, comp, Self::choice_picker_control);
    }

    fn choice_picker_control(&mut self, node: &mut UINodeMut<'_>, id: &'d str, comp: Value<'d>) {
        node.set_type(NodeType::Picker);
        let multiple = comp.get("variant").and_then(|v| v.as_str()) == Some("multipleSelection");
        node.set_allows_multiple_selection(multiple);
        if let Some(filterable) = comp.get("filterable") {
            match filterable.as_bool() {
                Some(b) => {
                    let mut lit = layout_rust_proto::LiteralValue::new();
                    lit.set_bool_value(b);
                    node.component_props_mut().insert("filterable", lit);
                }
                None => diag::component_warning(
                    self.sink,
                    Code::InvalidProperty,
                    self.opts.file,
                    id,
                    "ChoicePicker.filterable must be a boolean",
                ),
            }
        }
        if let Some(display_style) = comp.get("displayStyle") {
            match display_style.as_str() {
                Some(style @ ("checkbox" | "chips")) => {
                    let mut lit = layout_rust_proto::LiteralValue::new();
                    lit.set_string_value(style);
                    node.component_props_mut().insert("displayStyle", lit);
                }
                _ => diag::component_warning(
                    self.sink,
                    Code::InvalidProperty,
                    self.opts.file,
                    id,
                    "ChoicePicker.displayStyle must be 'checkbox' or 'chips'",
                ),
            }
        }
        if let Some(options) = comp.get("options").filter(|o| o.is_array()) {
            for opt in options.elements() {
                let value = opt.get("value").and_then(|v| v.as_str()).unwrap_or("");
                let label = match opt.get("label").map(classify) {
                    Some(Dyn::Literal(l)) => l.as_str().unwrap_or(value).to_string(),
                    Some(_) => {
                        diag::component_warning(
                            self.sink,
                            Code::UnsupportedExpression,
                            self.opts.file,
                            id,
                            "a bound ChoicePicker option label is shown as its value",
                        );
                        value.to_string()
                    }
                    None => value.to_string(),
                };
                let mut opts = node.select_options_mut();
                let mut o = opts.push_default();
                o.set_label(&label);
                o.set_value(value);
            }
        } else {
            diag::component_warning(
                self.sink,
                Code::InvalidProperty,
                self.opts.file,
                id,
                "ChoicePicker requires \"options\"",
            );
        }
        node.layout_style_mut().width_mut().set_percentage(1.0);
        let binding = self.input_value(node, id, comp.get("value"), BindingField::Value, "choice");
        if let (InputBinding::Key(key), false) = (&binding, multiple) {
            // Replace the plain read with `isArray(k) ? k[0] : k`.
            let key = key.clone();
            let mut bindings = node.state_bindings_mut();
            if let Some(mut b) = bindings.get_mut(bindings.len() - 1) {
                let mut ast = b.ast_mut();
                expr::call(&mut ast, "_?_:_", 3, |i, a| match i {
                    0 => expr::call(a, "isArray", 1, |_, x| expr::ident(x, &key)),
                    1 => expr::call(a, "_[_]", 2, |j, x| {
                        if j == 0 {
                            expr::ident(x, &key)
                        } else {
                            expr::cnum(x, 0.0)
                        }
                    }),
                    _ => expr::ident(a, &key),
                });
            }
        }
        self.validation(node, id, comp);
    }

    // -----------------------------------------------------------------------
    // Tabs and Modal.
    // -----------------------------------------------------------------------

    /// `Tabs`: a row of tab buttons writing the selected index to a local
    /// key, and one panel per tab rendered while its index is selected.
    pub(crate) fn tabs(&mut self, node: &mut UINodeMut<'_>, id: &'d str, comp: Value<'d>) {
        node.set_type(NodeType::Stack);
        node.layout_style_mut().set_direction(StackDirection::Vertical);
        node.layout_style_mut().gap_mut().set_dp(SPACE_MD);
        node.layout_style_mut().width_mut().set_percentage(1.0);
        let Some(tabs) = comp.get("tabs").filter(|t| t.is_array() && t.len() > 0) else {
            diag::component_warning(
                self.sink,
                Code::InvalidProperty,
                self.opts.file,
                id,
                "Tabs requires a non-empty \"tabs\" array",
            );
            return;
        };
        let key = self.local_key("tab", id);
        self.seed(&key, None, |lit| lit.set_int_value(0));
        let nid = self.node_id(id);
        let tab_list: Vec<Value<'d>> = tabs.elements().collect();
        {
            let mut kids = node.children_mut();
            let mut bar = kids.push_default();
            bar.set_id(&format!("{nid}__tabs"));
            bar.set_type(NodeType::Stack);
            bar.set_a11y_role("tablist");
            {
                let mut ls = bar.layout_style_mut();
                ls.set_direction(StackDirection::Horizontal);
                ls.gap_mut().set_dp(SPACE_SM);
            }
            for (i, tab) in tab_list.iter().enumerate() {
                let mut bk = bar.children_mut();
                let mut btn = bk.push_default();
                btn.set_id(&format!("{nid}__tab{i}"));
                btn.set_type(NodeType::Button);
                btn.set_a11y_role("tab");
                {
                    // variant: selected ? primary : ghost
                    let mut bindings = btn.state_bindings_mut();
                    let mut b = bindings.push_default();
                    b.set_field(BindingField::Variant);
                    expr::call(&mut b.ast_mut(), "_?_:_", 3, |j, a| match j {
                        0 => expr::call(a, "_==_", 2, |k, x| {
                            if k == 0 {
                                expr::ident(x, &key)
                            } else {
                                expr::cnum(x, i as f64)
                            }
                        }),
                        1 => expr::cstr(a, "primary"),
                        _ => expr::cstr(a, "ghost"),
                    });
                }
                {
                    let mut lk = btn.children_mut();
                    let mut label = lk.push_default();
                    label.set_id(&format!("{nid}__tab{i}_label"));
                    label.set_type(NodeType::Text);
                    if let Some(title) = tab.get("title") {
                        self.string_prop(
                            &mut label,
                            id,
                            title,
                            |n, s| n.set_text_value(s),
                            BindingField::Value,
                        );
                    }
                }
                let mut acts = btn.actions_mut();
                let mut act = acts.push_default();
                act.set_trigger(TRIGGER_CLICK);
                let mut cmds = act.commands_mut();
                let mut cmd = cmds.push_default();
                cmd.set_type(CommandType::SetState);
                let mut ssp = cmd.set_state_params_mut();
                ssp.set_key(&key);
                ssp.value_mut().set_int_value(i as i64);
            }
        }
        for (i, tab) in tab_list.iter().enumerate() {
            let mut kids = node.children_mut();
            let mut panel = kids.push_default();
            panel.set_id(&format!("{nid}__panel{i}"));
            panel.set_type(NodeType::Stack);
            panel.set_a11y_role("tabpanel");
            panel.layout_style_mut().set_direction(StackDirection::Vertical);
            panel.layout_style_mut().width_mut().set_percentage(1.0);
            {
                let mut bindings = panel.state_bindings_mut();
                let mut b = bindings.push_default();
                b.set_field(BindingField::ConditionalRender);
                expr::call(&mut b.ast_mut(), "_==_", 2, |k, x| {
                    if k == 0 {
                        expr::ident(x, &key)
                    } else {
                        expr::cnum(x, i as f64)
                    }
                });
            }
            match tab.get("child").and_then(|c| c.as_str()) {
                Some(child) => self.emit_child(&mut panel, child),
                None => diag::component_warning(
                    self.sink,
                    Code::InvalidProperty,
                    self.opts.file,
                    id,
                    "each tab requires \"child\"",
                ),
            }
        }
    }

    /// `Modal`: the trigger, wrapped so a tap opens the dialog, and the
    /// content in a `NODE_TYPE_DIALOG` shown while a local key is true.
    pub(crate) fn modal(&mut self, node: &mut UINodeMut<'_>, id: &'d str, comp: Value<'d>) {
        node.set_type(NodeType::Stack);
        node.layout_style_mut().set_direction(StackDirection::Vertical);
        let key = self.local_key("modal", id);
        self.seed(&key, None, |lit| lit.set_bool_value(false));
        let nid = self.node_id(id);
        {
            let mut kids = node.children_mut();
            let mut opener = kids.push_default();
            opener.set_id(&format!("{nid}__trigger"));
            opener.set_type(NodeType::Box);
            {
                let mut acts = opener.actions_mut();
                let mut act = acts.push_default();
                act.set_trigger(TRIGGER_CLICK);
                let mut cmds = act.commands_mut();
                let mut cmd = cmds.push_default();
                cmd.set_type(CommandType::SetState);
                let mut ssp = cmd.set_state_params_mut();
                ssp.set_key(&key);
                ssp.value_mut().set_bool_value(true);
            }
            match comp.get("trigger").and_then(|c| c.as_str()) {
                Some(t) => self.emit_child(&mut opener, t),
                None => diag::component_warning(
                    self.sink,
                    Code::InvalidProperty,
                    self.opts.file,
                    id,
                    "Modal requires \"trigger\"",
                ),
            }
        }
        let mut kids = node.children_mut();
        let mut dialog = kids.push_default();
        dialog.set_id(&format!("{nid}__dialog"));
        dialog.set_type(NodeType::Dialog);
        dialog.set_dialog_visible_key(&key);
        dialog.set_dialog_dismissible(true);
        dialog.set_dialog_modal(true);
        {
            let mut ls = dialog.layout_style_mut();
            ls.set_direction(StackDirection::Vertical);
            set_card_surface(&mut ls);
        }
        match comp.get("content").and_then(|c| c.as_str()) {
            Some(c) => self.emit_child(&mut dialog, c),
            None => diag::component_warning(
                self.sink,
                Code::InvalidProperty,
                self.opts.file,
                id,
                "Modal requires \"content\"",
            ),
        }
    }
}

/// The `ValidationRule.rule_type` for a check condition.
fn rule_type(cond: Value<'_>) -> &'static str {
    match expr::call_name(cond) {
        Some("required") => "required",
        Some("regex") | Some("email") => "pattern",
        _ => "custom",
    }
}

/// Replaces `SemanticTag::P` with `SemanticTag::Span` on `Text` descendants of a
/// `Button` so HTML SSR emits phrasing `<span>` elements inside `<button>` (inheriting
/// the button variant's `color: var(--color-on-primary)`) rather than block `<p>` tags.
fn demote_button_text_tags(node: &mut UINodeMut<'_>) {
    let mut children = node.children_mut();
    for i in 0..children.len() {
        if let Some(mut child) = children.get_mut(i) {
            if child.r#type() == NodeType::Text
                && child.semantic_tag() == layout_rust_proto::SemanticTag::P
            {
                child.set_semantic_tag(layout_rust_proto::SemanticTag::Span);
            }
            demote_button_text_tags(&mut child);
        }
    }
}
