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

//! Agent-facing declarations: `useTool(name, options)` (tools exposed through
//! WebMCP, Android AppFunctions and iOS App Intents, `UIScreen.agent_tools`),
//! `<McpApp>` (an embedded SEP-1865 MCP App, `UIScreen.mcp_app_embeds` plus
//! the node's `mcp_app_slot`), and `export const mcpApp` (producer metadata,
//! `UIScreen.mcp_app_meta`).
//!
//! Names and descriptions are budgeted here, once, so every platform exposes
//! the same strings: over Chrome's recommended WebMCP budgets they get a
//! deterministic fallback and `AE1098`; a declaration that cannot be made
//! valid is `AE1100`; a consequential tool on an untrusted route without a
//! user form-submit step (`autoSubmit` or no `form`) is `AE1099`.

use super::*;
use layout_rust_proto::{
    AgentToolDeclaration, AgentToolExecutionScope, AgentToolParam, AgentToolParamType,
    McpAppDisplayMode, McpAppEmbed, McpAppFormat, McpAppSlotRole,
};

/// Recommended budget for a tool or parameter name (WebMCP, Chrome).
pub(super) const TOOL_NAME_BUDGET: usize = 30;
/// Recommended budget for a tool description.
pub(super) const TOOL_DESCRIPTION_BUDGET: usize = 500;
/// Recommended budget for a parameter description.
pub(super) const PARAM_DESCRIPTION_BUDGET: usize = 150;
/// WebMCP's hard limit on a tool name.
pub(super) const NAME_HARD_LIMIT: usize = 128;
/// Characters kept of a name before the hash in its wire name.
const WIRE_NAME_PREFIX: usize = 25;

/// The trigger `useTool`'s `execute` handler travels as.
pub(super) const TRIGGER_EXECUTE: &str = "onExecute";

/// `<McpApp>` props that are handlers, as written and as their `Action.trigger`.
const MCP_APP_HANDLERS: &[&str] =
    &["onToolCall", "onMessage", "onContextUpdate", "onOpenLink", "onLoad", "onError"];

/// `<McpApp>` attributes the element manages itself: the iframe it renders is
/// configured by the embed, never by hand.
const MCP_APP_MANAGED_ATTRS: &[&str] = &["src", "srcdoc", "srcDoc", "params", "sandbox", "url"];

const AE1100_EXPLANATION: &str = "Agent tools and MCP App embeds are compiled into typed declarations that every platform exposes the same way (WebMCP on the web, AppFunctions on Android, App Intents on iOS, the SEP-1865 bridge for embeds). A declaration the compiler cannot make valid would be rejected or misread by agents, so it is refused instead of shipped.";

const AE1098_EXPLANATION: &str = "WebMCP has no hard limit on these strings, but Chrome recommends tool and parameter names of at most 30 characters, tool descriptions of at most 500 and parameter descriptions of at most 150, and longer ones cost agents context and accuracy. The compiler applies a deterministic fallback -- a hashed wire name (the first 25 characters, `_`, a 4-character hash; arguments are mapped back to the name you wrote), a word-boundary truncation, or a description derived from the name -- shared by every platform.";

/// A form-linked tool whose parameters are harvested once the tree exists.
pub(super) struct PendingFormTool {
    /// Index into `UIScreen.agent_tools`.
    index: usize,
    form_id: String,
    tool_name: String,
    span: Span,
    /// Whether the author wrote `execute`; otherwise the form's `onSubmit`
    /// action is copied.
    has_execute: bool,
}

/// An `<McpApp>` element being lowered.
pub(super) struct EmbedBuilder {
    embed: McpAppEmbed,
    has_uri: bool,
    span: Span,
}

/// The agent declarations of the screen being compiled.
#[derive(Default)]
pub(super) struct AgentState {
    tool_names: HashSet<String>,
    wire_names: HashSet<String>,
    pending_forms: Vec<PendingFormTool>,
    embed: Option<EmbedBuilder>,
    embed_ids: HashSet<String>,
}

/// A name agents may see: 1-128 characters of `[A-Za-z0-9_.-]`.
pub(super) fn is_valid_tool_identifier(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= NAME_HARD_LIMIT
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
}

/// An embed id that is one state-key segment: `[A-Za-z0-9_-]+`.
pub(super) fn is_valid_embed_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

/// The name agents see for `name`: itself within the budget, otherwise its
/// first 25 characters, `_`, and a 4-character base62 FNV-1a hash of the
/// whole name. `name` is ASCII ([`is_valid_tool_identifier`]).
pub(super) fn wire_name(name: &str) -> Option<String> {
    if name.len() <= TOOL_NAME_BUDGET {
        return None;
    }
    const ALPHABET: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    let mut hash: u32 = 0x811c_9dc5;
    for b in name.bytes() {
        hash ^= u32::from(b);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    let mut suffix = [0u8; 4];
    for slot in suffix.iter_mut() {
        *slot = ALPHABET[(hash % 62) as usize];
        hash /= 62;
    }
    let suffix = std::str::from_utf8(&suffix).unwrap_or("0000");
    Some(format!("{}_{}", &name[..WIRE_NAME_PREFIX], suffix))
}

/// `text` cut to at most `max` characters at a word boundary, ending in `…`;
/// `None` when it already fits.
pub(super) fn truncate_words(text: &str, max: usize) -> Option<String> {
    if text.chars().count() <= max || max == 0 {
        return None;
    }
    let keep: String = text.chars().take(max - 1).collect();
    let cut = match keep.rfind(char::is_whitespace) {
        Some(at) if at > 0 => &keep[..at],
        _ => keep.as_str(),
    };
    Some(format!("{}\u{2026}", cut.trim_end()))
}

/// A readable description derived from an identifier: `search_flights` and
/// `searchFlights` both become "Search flights".
pub(super) fn humanize(identifier: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut prev_lower = false;
    for c in identifier.chars() {
        if matches!(c, '_' | '-' | '.' | ' ') {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            prev_lower = false;
            continue;
        }
        if c.is_uppercase() && prev_lower && !current.is_empty() {
            words.push(std::mem::take(&mut current));
        }
        prev_lower = c.is_lowercase() || c.is_ascii_digit();
        current.extend(c.to_lowercase());
    }
    if !current.is_empty() {
        words.push(current);
    }
    let mut out = words.join(" ");
    if let Some(first) = out.chars().next() {
        let upper: String = first.to_uppercase().collect();
        out.replace_range(..first.len_utf8(), &upper);
    }
    out
}

fn property_key<'k>(key: &'k PropertyKey<'_>) -> Option<&'k str> {
    match key {
        PropertyKey::StaticIdentifier(ident) => Some(ident.name.as_str()),
        PropertyKey::StringLiteral(s) => Some(s.value.as_str()),
        _ => None,
    }
}

fn static_bool(expr: &Expression<'_>) -> Option<bool> {
    match expr.without_parentheses() {
        Expression::BooleanLiteral(b) => Some(b.value),
        _ => None,
    }
}

fn param_type_of(word: &str) -> Option<AgentToolParamType> {
    Some(match word {
        "string" => AgentToolParamType::String,
        "number" => AgentToolParamType::Number,
        "integer" => AgentToolParamType::Integer,
        "boolean" => AgentToolParamType::Boolean,
        "string[]" => AgentToolParamType::StringArray,
        "object" => AgentToolParamType::Object,
        _ => return None,
    })
}

impl<'a> Lowerer<'a> {
    fn mcp_error(&mut self, message: String, span: Span, fix: &str) {
        self.error_at(
            DiagnosticCode::InvalidMcpDeclaration,
            message,
            span,
            AE1100_EXPLANATION,
            fix,
        );
    }

    fn budget_warning(&mut self, message: String, span: Span, fix: &str) {
        self.warning_at(
            DiagnosticCode::AgentToolBudgetExceeded,
            message,
            span,
            AE1098_EXPLANATION,
            fix,
        );
    }

    /// A string option that must be known at compile time.
    fn static_string_option(&self, expr: &'a Expression<'a>) -> Option<String> {
        self.extract_static_expr_value(expr).map(|v| v.into_owned())
    }

    /// A description within `budget`, or the fallback, with `AE1098`.
    fn budgeted_description(
        &mut self,
        what: &str,
        owner: &str,
        written: Option<String>,
        budget: usize,
        span: Span,
    ) -> String {
        match written {
            Some(text) if !text.trim().is_empty() => {
                let text = text.trim().to_string();
                match truncate_words(&text, budget) {
                    Some(cut) => {
                        self.budget_warning(
                            format!(
                                "The description of {what} `{owner}` is {} characters; agents see it truncated to {budget}.",
                                text.chars().count()
                            ),
                            span,
                            "Shorten the description to the action and its key constraints.",
                        );
                        cut
                    }
                    None => text,
                }
            }
            _ => {
                let derived = humanize(owner);
                self.budget_warning(
                    format!("{what} `{owner}` has no description; agents see \"{derived}\"."),
                    span,
                    "Add a `description` that says what the tool does and when to use it.",
                );
                derived
            }
        }
    }

    // --- useTool ------------------------------------------------------------

    /// `useTool(name, options)` called as a statement: one
    /// `AgentToolDeclaration` on the screen, or `AE1100` and nothing.
    pub(super) fn record_agent_tool(&mut self, call: &'a CallExpression<'a>) {
        let name_expr = call.arguments.first().and_then(|a| a.as_expression());
        let Some(name) = name_expr.and_then(|e| self.static_string_option(e)) else {
            self.mcp_error(
                "useTool(name, options) needs a string literal `name`.".to_string(),
                call.span,
                "useTool('search_flights', { description: '...', execute: (args) => { ... } })",
            );
            return;
        };
        if !is_valid_tool_identifier(&name) {
            self.mcp_error(
                format!("Tool name `{name}` must be 1-{NAME_HARD_LIMIT} characters of letters, digits, `_`, `.` and `-`."),
                call.span,
                "Use a snake_case action name such as `search_flights`.",
            );
            return;
        }
        if !self.agents.tool_names.insert(name.clone()) {
            self.mcp_error(
                format!("Tool `{name}` is declared more than once on this screen."),
                call.span,
                "Give each `useTool` a distinct name.",
            );
            return;
        }
        let Some(Expression::ObjectExpression(options)) = call
            .arguments
            .get(1)
            .and_then(|a| a.as_expression())
            .map(Expression::without_parentheses)
        else {
            self.mcp_error(
                format!("useTool('{name}', options) needs an object literal of options."),
                call.span,
                "useTool('name', { description: '...', execute: (args) => { ... } })",
            );
            return;
        };

        let mut decl = AgentToolDeclaration::new();
        decl.set_name(&name);
        if let Some(wire) = wire_name(&name) {
            if !self.agents.wire_names.insert(wire.clone()) {
                self.mcp_error(
                    format!("Tool `{name}` shortens to the wire name `{wire}`, which another tool on this screen already uses."),
                    call.span,
                    "Rename one of the tools so they differ within their first 25 characters, or keep names within 30 characters.",
                );
                return;
            }
            self.budget_warning(
                format!("Tool name `{name}` is {} characters; agents see `{wire}`.", name.len()),
                call.span,
                "Keep tool names within 30 characters.",
            );
            decl.set_wire_name(&wire);
        } else if !self.agents.wire_names.insert(name.clone()) {
            self.mcp_error(
                format!(
                    "Tool `{name}` is the wire name a longer tool on this screen is shortened to."
                ),
                call.span,
                "Rename one of the tools.",
            );
            return;
        }

        let mut description: Option<String> = None;
        let mut form: Option<(String, Span)> = None;
        let mut auto_submit = false;
        let mut execute: Option<(&'a Expression<'a>, Span)> = None;
        let mut result_opt: Option<&'a Expression<'a>> = None;
        let mut parameters: Option<&'a ObjectExpression<'a>> = None;
        for prop in &options.properties {
            let ObjectPropertyKind::ObjectProperty(p) = prop else {
                self.mcp_error(
                    format!("useTool('{name}') options cannot be spread; write each option out."),
                    call.span,
                    "Replace `...rest` with the options themselves.",
                );
                continue;
            };
            let value = &p.value;
            match property_key(&p.key) {
                Some("description") => description = self.static_string_option(value),
                Some("title") => {
                    if let Some(t) = self.static_string_option(value) {
                        decl.set_title(t.trim());
                    }
                }
                Some("parameters") => match value.without_parentheses() {
                    Expression::ObjectExpression(obj) => parameters = Some(obj),
                    _ => self.mcp_error(
                        format!("useTool('{name}') `parameters` must be an object literal."),
                        p.span,
                        "parameters: { code: { type: 'string', description: '...', required: true } }",
                    ),
                },
                Some("form") => match self.static_string_option(value) {
                    Some(id) if !id.is_empty() => form = Some((id, p.span)),
                    _ => self.mcp_error(
                        format!("useTool('{name}') `form` must be the string id of a `<form>`."),
                        p.span,
                        "form: 'checkoutForm'",
                    ),
                },
                Some("autoSubmit") => auto_submit = self.static_bool_option(&name, "autoSubmit", value, p.span),
                Some("readOnly") => {
                    let b = self.static_bool_option(&name, "readOnly", value, p.span);
                    decl.set_read_only_hint(b);
                }
                Some("consequential") => {
                    let b = self.static_bool_option(&name, "consequential", value, p.span);
                    decl.set_consequential_hint(b);
                }
                Some("untrustedContent") => {
                    let b = self.static_bool_option(&name, "untrustedContent", value, p.span);
                    decl.set_untrusted_content_hint(b);
                }
                Some("available") => {
                    if static_bool(value) != Some(true) {
                        let guard = self.to_proto_cel(value);
                        decl.set_availability_guard(guard);
                    }
                }
                Some("exposedTo") => match value.without_parentheses() {
                    Expression::ArrayExpression(arr) => {
                        for el in &arr.elements {
                            match el.as_expression().and_then(|e| self.static_string_option(e)) {
                                Some(origin) if !origin.is_empty() => {
                                    decl.exposed_to_mut().push(origin.as_str())
                                }
                                _ => self.mcp_error(
                                    format!("useTool('{name}') `exposedTo` entries must be string literals."),
                                    p.span,
                                    "exposedTo: ['https://agent.example']",
                                ),
                            }
                        }
                    }
                    _ => self.mcp_error(
                        format!("useTool('{name}') `exposedTo` must be an array of origins."),
                        p.span,
                        "exposedTo: ['https://agent.example']",
                    ),
                },
                Some("scope") => match self.static_string_option(value).as_deref() {
                    Some("foreground") => {
                        decl.set_execution_scope(AgentToolExecutionScope::ForegroundUi)
                    }
                    Some("background") => {
                        decl.set_execution_scope(AgentToolExecutionScope::BackgroundCapable)
                    }
                    _ => self.mcp_error(
                        format!("useTool('{name}') `scope` must be 'foreground' or 'background'."),
                        p.span,
                        "scope: 'foreground'",
                    ),
                },
                Some("execute") => execute = Some((value, p.span)),
                Some("result") => result_opt = Some(value),
                other => self.mcp_error(
                    format!(
                        "useTool('{name}') has an unknown option `{}`.",
                        other.unwrap_or("<computed>")
                    ),
                    p.span,
                    "The options are description, title, parameters, form, autoSubmit, available, readOnly, consequential, untrustedContent, exposedTo, scope, execute and result.",
                ),
            }
        }
        if decl.execution_scope() == AgentToolExecutionScope::Unspecified {
            decl.set_execution_scope(AgentToolExecutionScope::ForegroundUi);
        }

        let text = self.budgeted_description(
            "tool",
            &name,
            description,
            TOOL_DESCRIPTION_BUDGET,
            call.span,
        );
        decl.set_description(&text);

        if let Some(obj) = parameters {
            let mut seen = HashSet::new();
            for param in self.lower_tool_params(&name, obj, &mut seen) {
                decl.parameters_mut().push(param);
            }
        }
        let clash = first_wire_name_clash(decl.parameters().iter().map(|p| {
            (
                p.name().to_str().unwrap_or("").to_string(),
                p.wire_name().to_str().unwrap_or("").to_string(),
            )
        }));
        if let Some(clash) = clash {
            self.mcp_error(
                format!("Two parameters of tool `{name}` reach agents as `{clash}`."),
                call.span,
                "Rename the parameters so they differ within their first 25 characters.",
            );
            return;
        }

        if form.is_none() && execute.is_none() {
            self.mcp_error(
                format!("useTool('{name}') needs an `execute` handler or a `form` to submit."),
                call.span,
                "Add `execute: (args) => { ... }`, or `form: '<form id>'`.",
            );
            return;
        }
        if auto_submit && form.is_none() {
            self.mcp_error(
                format!("useTool('{name}') sets `autoSubmit` without a `form`; there is nothing to submit."),
                call.span,
                "Remove `autoSubmit`, or link the tool to a form with `form: '<form id>'`.",
            );
        }
        decl.set_auto_submit(auto_submit && form.is_some());
        if decl.consequential_hint() && !self.opts.trusted {
            if decl.auto_submit() {
                self.error_at(
                    DiagnosticCode::UntrustedConsequentialAutoSubmit,
                    format!("Tool `{name}` is consequential and auto-submits on an untrusted route."),
                    call.span,
                    "An untrusted route's content is not vouched for by the app, so a consequential tool there must leave the final step to the user: an agent may fill the form, but not submit it on its own.",
                    "Remove `autoSubmit`, or add the route to `sandbox.trusted_routes` in aether_app_config.json.",
                );
            } else if form.is_none() {
                self.error_at(
                    DiagnosticCode::UntrustedConsequentialAutoSubmit,
                    format!("Tool `{name}` is consequential without a `form` on an untrusted route."),
                    call.span,
                    "An untrusted route's content is not vouched for by the app, so a consequential tool there must leave the final step to the user on a real form.",
                    "Link the tool to a `<form>` (`form: '<form id>'`) so the user submits it, or add the route to `sandbox.trusted_routes` in aether_app_config.json.",
                );
            }
        }

        if let Some((handler, span)) = execute {
            let (lowered, inferred_result) =
                self.lower_value_returning_handler("useTool", TRIGGER_EXECUTE, handler, span.start);
            if let Some(lowered) = lowered {
                decl.set_on_execute(Self::lowered_action_proto(&lowered));
            }
            if result_opt.is_none() {
                if let Some(res_cel) = inferred_result {
                    decl.set_result_expr(res_cel);
                }
            }
        }
        if let Some(res_expr) = result_opt {
            let res_cel = self.lower_tool_result_option(res_expr, execute.map(|(h, _)| h));
            decl.set_result_expr(res_cel);
        }

        let index = self.screen.agent_tools().len();
        if let Some((form_id, span)) = form {
            decl.set_source_form_node_id(&form_id);
            self.agents.pending_forms.push(PendingFormTool {
                index,
                form_id,
                tool_name: name.clone(),
                span,
                has_execute: execute.is_some(),
            });
        }
        self.screen.agent_tools_mut().push(decl);
    }

    fn static_bool_option(
        &mut self,
        tool: &str,
        option: &str,
        value: &Expression<'_>,
        span: Span,
    ) -> bool {
        match static_bool(value) {
            Some(b) => b,
            None => {
                self.mcp_error(
                    format!("useTool('{tool}') `{option}` must be `true` or `false`."),
                    span,
                    "Annotations are part of the tool's declaration, not bindings.",
                );
                false
            }
        }
    }

    /// The parameters an object literal declares, in order.
    fn lower_tool_params(
        &mut self,
        tool: &str,
        obj: &'a ObjectExpression<'a>,
        seen: &mut HashSet<String>,
    ) -> Vec<AgentToolParam> {
        let mut out = Vec::new();
        for prop in &obj.properties {
            let ObjectPropertyKind::ObjectProperty(p) = prop else {
                self.mcp_error(
                    format!("useTool('{tool}') parameters cannot be spread."),
                    obj.span,
                    "Write each parameter out.",
                );
                continue;
            };
            let Some(pname) = property_key(&p.key).map(str::to_string) else {
                self.mcp_error(
                    format!("useTool('{tool}') parameter names must be written out."),
                    p.span,
                    "parameters: { code: { type: 'string' } }",
                );
                continue;
            };
            if let Some(param) = self.lower_tool_param(tool, &pname, &p.value, p.span, seen) {
                out.push(param);
            }
        }
        out
    }

    fn lower_tool_param(
        &mut self,
        tool: &str,
        pname: &str,
        value: &'a Expression<'a>,
        span: Span,
        seen: &mut HashSet<String>,
    ) -> Option<AgentToolParam> {
        if !is_valid_tool_identifier(pname) {
            self.mcp_error(
                format!("Parameter `{pname}` of tool `{tool}` must be 1-{NAME_HARD_LIMIT} characters of letters, digits, `_`, `.` and `-`."),
                span,
                "Use a snake_case or camelCase parameter name.",
            );
            return None;
        }
        if !seen.insert(pname.to_string()) {
            self.mcp_error(
                format!("Tool `{tool}` declares parameter `{pname}` more than once."),
                span,
                "Give each parameter a distinct name.",
            );
            return None;
        }
        let Expression::ObjectExpression(schema) = value.without_parentheses() else {
            self.mcp_error(
                format!("Parameter `{pname}` of tool `{tool}` must be an object literal schema."),
                span,
                "code: { type: 'string', description: '...', required: true }",
            );
            return None;
        };
        let mut param = AgentToolParam::new();
        param.set_name(pname);
        if let Some(wire) = wire_name(pname) {
            self.budget_warning(
                format!("Parameter name `{pname}` of tool `{tool}` is {} characters; agents see `{wire}`.", pname.len()),
                span,
                "Keep parameter names within 30 characters.",
            );
            param.set_wire_name(&wire);
        }
        let mut description = None;
        let mut properties: Option<&'a ObjectExpression<'a>> = None;
        for prop in &schema.properties {
            let ObjectPropertyKind::ObjectProperty(p) = prop else {
                continue;
            };
            let v = &p.value;
            match property_key(&p.key) {
                Some("type") => {
                    match self.static_string_option(v).as_deref().and_then(param_type_of) {
                        Some(t) => param.set_type(t),
                        None => self.mcp_error(
                            format!("Parameter `{pname}` of tool `{tool}` has an unknown `type`."),
                            p.span,
                            "type is one of 'string', 'number', 'integer', 'boolean', 'string[]', 'object'.",
                        ),
                    }
                }
                Some("description") => description = self.static_string_option(v),
                Some("required") => {
                    let b = self.static_bool_option(tool, "required", v, p.span);
                    param.set_required(b);
                }
                Some("enum") => match v.without_parentheses() {
                    Expression::ArrayExpression(arr) => {
                        for el in &arr.elements {
                            match el.as_expression().and_then(|e| self.static_string_option(e)) {
                                Some(choice) => param.enum_values_mut().push(choice.as_str()),
                                None => self.mcp_error(
                                    format!("Parameter `{pname}` of tool `{tool}`: `enum` entries must be string literals."),
                                    p.span,
                                    "enum: ['economy', 'business']",
                                ),
                            }
                        }
                    }
                    _ => self.mcp_error(
                        format!("Parameter `{pname}` of tool `{tool}`: `enum` must be an array."),
                        p.span,
                        "enum: ['economy', 'business']",
                    ),
                },
                Some("pattern") => match self.static_string_option(v) {
                    Some(pattern) => param.set_pattern(&pattern),
                    None => self.mcp_error(
                        format!("Parameter `{pname}` of tool `{tool}`: `pattern` must be a string literal."),
                        p.span,
                        "pattern: '^[A-Z]{3}$'",
                    ),
                },
                Some("bind") => match self.state_key_of(v) {
                    Some(key) => param.set_bound_state_key(&key),
                    None => self.mcp_error(
                        format!("Parameter `{pname}` of tool `{tool}`: `bind` must name a state variable."),
                        p.span,
                        "const [code, setCode] = useState(''); ... bind: code",
                    ),
                },
                Some("properties") => match v.without_parentheses() {
                    Expression::ObjectExpression(obj) => properties = Some(obj),
                    _ => self.mcp_error(
                        format!("Parameter `{pname}` of tool `{tool}`: `properties` must be an object literal."),
                        p.span,
                        "properties: { city: { type: 'string' } }",
                    ),
                },
                other => self.mcp_error(
                    format!(
                        "Parameter `{pname}` of tool `{tool}` has an unknown key `{}`.",
                        other.unwrap_or("<computed>")
                    ),
                    p.span,
                    "The keys are type, description, required, enum, pattern, bind and properties.",
                ),
            }
        }
        if param.r#type() == AgentToolParamType::Unspecified {
            param.set_type(AgentToolParamType::String);
        }
        if let Some(obj) = properties {
            if param.r#type() != AgentToolParamType::Object {
                self.mcp_error(
                    format!("Parameter `{pname}` of tool `{tool}` declares `properties` but is not `type: 'object'`."),
                    span,
                    "Add `type: 'object'`, or remove `properties`.",
                );
            } else {
                let mut nested_seen = HashSet::new();
                for nested in self.lower_tool_params(tool, obj, &mut nested_seen) {
                    param.properties_mut().push(nested);
                }
            }
        }
        let owner = format!("{tool}.{pname}");
        let text = self.budgeted_description(
            "parameter",
            &owner,
            description,
            PARAM_DESCRIPTION_BUDGET,
            span,
        );
        param.set_description(&text);
        Some(param)
    }

    /// The state key a `bind: someState` names: the state variable's key, as
    /// a binding of it would read it.
    fn state_key_of(&mut self, expr: &'a Expression<'a>) -> Option<String> {
        if !matches!(expr.without_parentheses(), Expression::Identifier(_)) {
            return None;
        }
        let cel = self.to_proto_cel(expr);
        let view = cel.as_view();
        view.has_ident_expr()
            .then(|| view.ident_expr().name().to_str().unwrap_or("").to_string())
            .filter(|k| !k.is_empty() && !k.starts_with('$'))
    }

    /// Fills the form-linked tools from their `<form>`s, once the tree is
    /// built: each named control the author did not declare becomes a
    /// parameter (a declared one gains the control's bindings), and a tool
    /// without `execute` runs the form's `onSubmit`. Clients write the
    /// arguments into the parameters' `bound_state_key`s and `bound_node_id`
    /// inputs before running `on_execute`, so the action is copied as is.
    pub(super) fn finish_agent_tools(&mut self, root: layout_rust_proto::UINodeView<'_>) {
        let pending = std::mem::take(&mut self.agents.pending_forms);
        for tool in pending {
            let Some(form) = find_node(root, &tool.form_id) else {
                self.mcp_error(
                    format!(
                        "useTool('{}') links `form: '{}'`, but no element on this screen has that id.",
                        tool.tool_name, tool.form_id
                    ),
                    tool.span,
                    "Give the `<form>` that id (`<form id=\"...\">`), or fix the `form` option.",
                );
                continue;
            };
            if form.semantic_tag() != layout_rust_proto::SemanticTag::Form {
                self.mcp_error(
                    format!(
                        "useTool('{}') links `form: '{}'`, which is not a `<form>`.",
                        tool.tool_name, tool.form_id
                    ),
                    tool.span,
                    "Point `form` at a `<form>` element.",
                );
                continue;
            }
            let mut declared: Vec<AgentToolParam> = self
                .screen
                .agent_tools()
                .get(tool.index)
                .map(|d| d.parameters().iter().map(|p| p.to_owned()).collect())
                .unwrap_or_default();
            let mut by_name: HashSet<String> =
                declared.iter().map(|p| p.name().to_str().unwrap_or("").to_string()).collect();
            let mut harvested: Vec<AgentToolParam> = Vec::new();
            let mut controls = Vec::new();
            collect_form_controls(form, &mut controls);
            for control in controls {
                let name = control.form_field_name().to_str().unwrap_or("").to_string();
                if !is_valid_tool_identifier(&name) {
                    continue;
                }
                let node_id = control.id().to_str().unwrap_or("").to_string();
                let state_key = control.input_state_key().to_str().unwrap_or("").to_string();
                if let Some(param) =
                    declared.iter_mut().find(|p| p.name().to_str().unwrap_or("") == name)
                {
                    if param.bound_node_id().is_empty() {
                        param.set_bound_node_id(&node_id);
                    }
                    if param.bound_state_key().is_empty() {
                        param.set_bound_state_key(&state_key);
                    }
                }
                if !by_name.insert(name.clone()) {
                    continue;
                }
                let mut param = AgentToolParam::new();
                param.set_name(&name);
                if let Some(wire) = wire_name(&name) {
                    self.budget_warning(
                        format!(
                            "Form control `{name}` of tool `{}` is {} characters; agents see `{wire}`.",
                            tool.tool_name,
                            name.len()
                        ),
                        tool.span,
                        "Keep form control names within 30 characters.",
                    );
                    param.set_wire_name(&wire);
                }
                param.set_type(match control.r#type() {
                    NodeType::Checkbox | NodeType::Switch => AgentToolParamType::Boolean,
                    NodeType::Slider => AgentToolParamType::Number,
                    NodeType::Input
                        if control.input_type() == layout_rust_proto::InputType::Number =>
                    {
                        AgentToolParamType::Number
                    }
                    _ => AgentToolParamType::String,
                });
                let written = [control.label(), control.a11y_label(), control.input_placeholder()]
                    .into_iter()
                    .map(|s| s.to_str().unwrap_or("").trim().to_string())
                    .find(|s| !s.is_empty());
                let owner = format!("{}.{name}", tool.tool_name);
                let text = self.budgeted_description(
                    "parameter",
                    &owner,
                    written,
                    PARAM_DESCRIPTION_BUDGET,
                    tool.span,
                );
                param.set_description(&text);
                let mut required = control.a11y_required();
                for rule in control.validation_rules().iter() {
                    match rule.rule_type().to_str().unwrap_or("") {
                        "required" => required = true,
                        "pattern" => param.set_pattern(rule.pattern().to_str().unwrap_or("")),
                        _ => {}
                    }
                }
                param.set_required(required);
                for option in control.select_options().iter() {
                    let value = option.value().to_str().unwrap_or("");
                    let value = if value.is_empty() {
                        option.label().to_str().unwrap_or("")
                    } else {
                        value
                    };
                    if !value.is_empty() && !option.disabled() {
                        param.enum_values_mut().push(value);
                    }
                }
                param.set_bound_node_id(&node_id);
                param.set_bound_state_key(&state_key);
                harvested.push(param);
            }

            let clash = first_wire_name_clash(declared.iter().chain(harvested.iter()).map(|p| {
                (
                    p.name().to_str().unwrap_or("").to_string(),
                    p.wire_name().to_str().unwrap_or("").to_string(),
                )
            }));
            if let Some(clash) = clash {
                self.mcp_error(
                    format!(
                        "Two parameters of tool `{}` reach agents as `{clash}`.",
                        tool.tool_name
                    ),
                    tool.span,
                    "Rename the form controls or parameters so they differ within their first 25 characters.",
                );
                continue;
            }

            // Without `execute`, the tool runs the form's own `onSubmit`, in
            // whatever single encoding (commands or script) it was lowered to.
            let on_execute = if tool.has_execute {
                None
            } else {
                form.actions()
                    .iter()
                    .find(|a| a.trigger().to_str().unwrap_or("") == TRIGGER_SUBMIT)
                    .map(|a| {
                        let mut action = a.to_owned();
                        action.set_trigger(TRIGGER_EXECUTE);
                        action
                    })
            };

            if let Some(mut decl) = self.screen.agent_tools_mut().get_mut(tool.index) {
                decl.parameters_mut().clear();
                for param in declared.into_iter().chain(harvested) {
                    decl.parameters_mut().push(param);
                }
                if let Some(action) = on_execute {
                    decl.set_on_execute(action);
                }
            }
        }
    }

    // --- <McpApp> -----------------------------------------------------------

    /// Starts an `<McpApp>` element; its attributes go through
    /// [`Self::lower_mcp_app_attribute`] and it ends in
    /// [`Self::finish_mcp_app`].
    pub(super) fn begin_mcp_app(&mut self, span: Span) {
        self.agents.embed = Some(EmbedBuilder { embed: McpAppEmbed::new(), has_uri: false, span });
    }

    /// Lowers one `<McpApp>` attribute; `false` for an attribute the element
    /// does not own (`style`, `className`, `id`, ...), which lowers as on any
    /// node.
    pub(super) fn lower_mcp_app_attribute(
        &mut self,
        name: &str,
        attr: &'a JSXAttribute<'a>,
    ) -> bool {
        let span = attr.span;
        if MCP_APP_MANAGED_ATTRS.contains(&name) {
            self.mcp_error(
                format!("`<McpApp>` manages its frame itself; `{name}` cannot be set."),
                span,
                "Remove the attribute: the embed's `uri` decides what the frame loads.",
            );
            return true;
        }
        let expr: Option<&'a Expression<'a>> = match &attr.value {
            Some(JSXAttributeValue::ExpressionContainer(c)) => c.expression.as_expression(),
            _ => None,
        };
        let text: Option<String> = match &attr.value {
            Some(JSXAttributeValue::StringLiteral(s)) => Some(s.value.to_string()),
            Some(JSXAttributeValue::ExpressionContainer(c)) => match &c.expression {
                JSXExpression::StringLiteral(s) => Some(s.value.to_string()),
                other => other.as_expression().and_then(|e| self.static_string_option(e)),
            },
            _ => None,
        };
        match name {
            "uri" => {
                if let Some(uri) = text {
                    if !uri.starts_with("ui://") || uri.len() <= "ui://".len() {
                        self.mcp_error(
                            format!("`<McpApp uri=\"{uri}\">` is not a `ui://` resource URI."),
                            span,
                            "uri=\"ui://server/resource\"",
                        );
                    } else if let Some(b) = &mut self.agents.embed {
                        b.embed.set_resource_uri(&uri);
                        b.has_uri = true;
                    }
                } else if let Some(e) = expr {
                    let cel = self.to_proto_cel(e);
                    if let Some(b) = &mut self.agents.embed {
                        b.embed.set_resource_uri_expr(cel);
                        b.has_uri = true;
                    }
                }
            }
            "server" => match text {
                Some(server) if !server.is_empty() => {
                    if let Some(b) = &mut self.agents.embed {
                        b.embed.set_server(&server);
                    }
                }
                _ => self.mcp_error(
                    "`<McpApp server>` must be a string naming a server in `mcp.servers`.".to_string(),
                    span,
                    "server=\"flights\"",
                ),
            },
            "format" => match text.as_deref() {
                Some("auto") => {}
                Some("html") => {
                    if let Some(b) = &mut self.agents.embed {
                        b.embed.set_static_format(McpAppFormat::Html);
                    }
                }
                Some("aether") => {
                    if let Some(b) = &mut self.agents.embed {
                        b.embed.set_static_format(McpAppFormat::AetherPb);
                    }
                }
                _ => self.mcp_error(
                    "`<McpApp format>` must be \"auto\", \"html\" or \"aether\", written as a literal.".to_string(),
                    span,
                    "format=\"auto\"",
                ),
            },
            "displayMode" => {
                let mode = match text.as_deref() {
                    Some("inline") => Some(McpAppDisplayMode::Inline),
                    Some("pip") => Some(McpAppDisplayMode::Pip),
                    Some("fullscreen") => Some(McpAppDisplayMode::Fullscreen),
                    _ => None,
                };
                match mode {
                    Some(mode) => {
                        if let Some(b) = &mut self.agents.embed {
                            b.embed.set_display_mode(mode);
                        }
                    }
                    None => self.mcp_error(
                        "`<McpApp displayMode>` must be \"inline\", \"pip\" or \"fullscreen\", written as a literal.".to_string(),
                        span,
                        "displayMode=\"inline\"",
                    ),
                }
            }
            "input" | "result" => match expr {
                Some(e) => {
                    let cel = self.to_proto_cel(e);
                    if let Some(b) = &mut self.agents.embed {
                        if name == "input" {
                            b.embed.set_input_expr(cel);
                        } else {
                            b.embed.set_result_expr(cel);
                        }
                    }
                }
                None => self.mcp_error(
                    format!("`<McpApp {name}>` must be an expression: `{name}={{...}}`."),
                    span,
                    "input={{ flightId }}",
                ),
            },
            handler if MCP_APP_HANDLERS.contains(&handler) => match expr {
                Some(e) => {
                    let trigger: &'static str =
                        MCP_APP_HANDLERS.iter().find(|t| **t == handler).copied().unwrap_or("");
                    if trigger == "onToolCall" {
                        let (lowered, result_cel) =
                            self.lower_value_returning_handler("McpApp", trigger, e, span.start);
                        if let Some(lowered) = lowered {
                            let mut action = Self::lowered_action_proto(&lowered);
                            action.set_trigger(trigger);
                            if let Some(b) = &mut self.agents.embed {
                                b.embed.actions_mut().push(action);
                            }
                        }
                        if let Some(cel) = result_cel {
                            if let Some(b) = &mut self.agents.embed {
                                b.embed.set_tool_call_result_expr(cel);
                            }
                        }
                    } else if let Some(lowered) = self.lower_handler("McpApp", trigger, e, span.start) {
                        let mut action = Self::lowered_action_proto(&lowered);
                        // `lower_handler` spells a frame's `onMessage` as the
                        // iframe trigger `message`; an embed keeps its own name.
                        action.set_trigger(trigger);
                        if let Some(b) = &mut self.agents.embed {
                            b.embed.actions_mut().push(action);
                        }
                    }
                }
                None => self.mcp_error(
                    format!("`<McpApp {handler}>` must be a function."),
                    span,
                    "onToolCall={(e) => ...}",
                ),
            },
            // Any other handler is a typo or a DOM event a frame never fires
            // for its host: refused rather than silently dropped.
            other if other.len() > 2
                && other.starts_with("on")
                && other[2..].starts_with(|c: char| c.is_ascii_uppercase()) =>
            {
                self.mcp_error(
                    format!("`<McpApp>` has no `{other}` handler; the handlers are {}.", MCP_APP_HANDLERS.join(", ")),
                    span,
                    "Use one of the listed handlers.",
                );
            }
            _ => return false,
        }
        true
    }

    /// Ends an `<McpApp>` element: pushes the `McpAppEmbed` onto the screen and
    /// lowers the slot according to the format matrix:
    /// - `format="html"` -> `SOLE` `NODE_TYPE_HTML` (`sandbox="allow-scripts"`).
    /// - `format="aether"`, or `format="auto"` with no explicit `server` and a static `uri`
    ///   matching a same-app producer screen -> `SOLE` `NODE_TYPE_LAZY_VIEW` (`static_format =
    ///   AETHER_PB`).
    /// - `format="auto"` with a dynamic or external/unknown URI -> `HOST` `NODE_TYPE_BOX`
    ///   containing `HTML_CONTENT` (`mcp_apps.<id>.format == "html"`) and `AETHER_CONTENT`
    ///   (`mcp_apps.<id>.format == "aether"`), with `accepted_formats = [AETHER_PB, HTML]`.
    pub(super) fn finish_mcp_app(&mut self, elem: &'a JSXElement<'a>, node: &mut UINodeMut<'_>) {
        let Some(mut builder) = self.agents.embed.take() else {
            return;
        };
        // Sandboxed whatever else is wrong: a refused embed that a permissive
        // compile still ships is never an unsandboxed frame.
        node.set_sandbox("allow-scripts");
        if self.walk.in_repeater > 0 {
            self.mcp_error(
                "`<McpApp>` cannot be rendered per row of a runtime list yet: each embed needs its own id and state.".to_string(),
                builder.span,
                "Render a fixed number of `<McpApp>` elements, or map over a list known at compile time.",
            );
            return;
        }
        let has_children = elem.children.iter().any(|c| match c {
            JSXChild::Text(t) => !t.value.trim().is_empty(),
            _ => true,
        });
        if has_children {
            self.mcp_error(
                "`<McpApp>` takes no children; the embedded app renders its own content.".to_string(),
                elem.opening_element.span,
                "Remove the children. Wrap the embed in `<Suspense>` / `<ErrorBoundary>` for loading and error UI.",
            );
        }
        if !builder.has_uri {
            self.mcp_error(
                "`<McpApp>` needs a `uri`.".to_string(),
                builder.span,
                "<McpApp uri=\"ui://server/resource\" />",
            );
            return;
        }
        let id = node.id().to_str().unwrap_or("").to_string();
        if !is_valid_embed_id(&id) {
            self.mcp_error(
                format!("`<McpApp id=\"{id}\">` must be letters, digits, `_` and `-`: it names the embed's state."),
                builder.span,
                "id=\"seat_map\"",
            );
            return;
        }
        if !self.agents.embed_ids.insert(id.clone()) {
            self.mcp_error(
                format!("Two `<McpApp>` elements on this screen have the id `{id}`."),
                builder.span,
                "Give each embed a distinct id.",
            );
            return;
        }
        builder.embed.set_id(&id);
        let static_uri = builder.embed.resource_uri().to_str().unwrap_or("").to_string();
        let explicit_server = builder.embed.server().to_str().unwrap_or("");
        if builder.embed.static_format() == McpAppFormat::Unspecified
            && explicit_server.is_empty()
            && !static_uri.is_empty()
            && self.graph.resolver.is_known_mcp_app_uri(&static_uri)
        {
            builder.embed.set_static_format(McpAppFormat::AetherPb);
        }
        match builder.embed.static_format() {
            McpAppFormat::Html => {
                node.mcp_app_slot_mut().set_embed_id(&id);
                node.mcp_app_slot_mut().set_role(McpAppSlotRole::Sole);
            }
            McpAppFormat::AetherPb => {
                node.set_type(NodeType::LazyView);
                node.set_sandbox("");
                node.mcp_app_slot_mut().set_embed_id(&id);
                node.mcp_app_slot_mut().set_role(McpAppSlotRole::Sole);
            }
            _ => {
                builder.embed.accepted_formats_mut().push(McpAppFormat::AetherPb);
                builder.embed.accepted_formats_mut().push(McpAppFormat::Html);
                node.set_type(NodeType::Box);
                node.set_sandbox("");
                node.mcp_app_slot_mut().set_embed_id(&id);
                node.mcp_app_slot_mut().set_role(McpAppSlotRole::Host);
                let format_key = format!("mcp_apps.{id}.format");
                let html_id = format!("{id}_html");
                let pb_id = format!("{id}_pb");
                self.emit(&mut super::tree::Parent::Node(node), |_, html_child| {
                    html_child.set_id(&html_id);
                    html_child.set_type(NodeType::Html);
                    html_child.set_sandbox("allow-scripts");
                    html_child.mcp_app_slot_mut().set_embed_id(&id);
                    html_child.mcp_app_slot_mut().set_role(McpAppSlotRole::HtmlContent);
                    super::element::guard_node(
                        html_child,
                        cel_binary("_==_", ident_expr(&format_key), cel_string("html")),
                    );
                });
                self.emit(&mut super::tree::Parent::Node(node), |_, pb_child| {
                    pb_child.set_id(&pb_id);
                    pb_child.set_type(NodeType::LazyView);
                    pb_child.mcp_app_slot_mut().set_embed_id(&id);
                    pb_child.mcp_app_slot_mut().set_role(McpAppSlotRole::AetherContent);
                    super::element::guard_node(
                        pb_child,
                        cel_binary("_==_", ident_expr(&format_key), cel_string("aether")),
                    );
                });
            }
        }
        self.screen.mcp_app_embeds_mut().push(builder.embed);
    }

    // --- export const mcpApp --------------------------------------------------

    /// `export const mcpApp = { uri, csp, prefersBorder, ... }`: the screen's
    /// producer metadata, for exporting it as a `ui://` resource.
    pub(super) fn extract_mcp_app_export(&mut self, init: &'a Expression<'a>) {
        let Expression::ObjectExpression(obj) = init.without_parentheses() else {
            self.mcp_error(
                "`export const mcpApp` must be an object literal.".to_string(),
                init.span(),
                "export const mcpApp = { uri: 'ui://app/screen' };",
            );
            return;
        };
        let mut has_uri = false;
        for prop in &obj.properties {
            let ObjectPropertyKind::ObjectProperty(p) = prop else {
                continue;
            };
            let key = property_key(&p.key);
            let v = &p.value;
            match key {
                Some("uri") => match self.static_string_option(v) {
                    Some(uri) if uri.starts_with("ui://") && uri.len() > "ui://".len() => {
                        self.screen.mcp_app_meta_mut().set_resource_uri(&uri);
                        has_uri = true;
                    }
                    _ => self.mcp_error(
                        "`mcpApp.uri` must be a `ui://` URI literal.".to_string(),
                        p.span,
                        "uri: 'ui://app/screen'",
                    ),
                },
                Some("prefersBorder") => match static_bool(v) {
                    Some(b) => self.screen.mcp_app_meta_mut().set_prefers_border(b),
                    None => self.mcp_error(
                        "`mcpApp.prefersBorder` must be `true` or `false`.".to_string(),
                        p.span,
                        "prefersBorder: false",
                    ),
                },
                Some("domain") => match self.static_string_option(v) {
                    Some(d) => self.screen.mcp_app_meta_mut().set_domain(&d),
                    None => self.mcp_error(
                        "`mcpApp.domain` must be a string literal.".to_string(),
                        p.span,
                        "domain: 'https://app.example'",
                    ),
                },
                Some(list @ ("visibility" | "permissions")) => {
                    let allowed: &[&str] = if list == "visibility" {
                        &["model", "app"]
                    } else {
                        &["camera", "microphone", "geolocation", "clipboardWrite"]
                    };
                    for item in self.static_string_list(v, p.span, list) {
                        if !allowed.contains(&item.as_str()) {
                            self.mcp_error(
                                format!("`mcpApp.{list}` has an unknown entry `{item}`; the entries are {}.", allowed.join(", ")),
                                p.span,
                                "Use only the listed values.",
                            );
                            continue;
                        }
                        let mut meta = self.screen.mcp_app_meta_mut();
                        if list == "visibility" {
                            meta.visibility_mut().push(item.as_str());
                        } else {
                            meta.permissions_mut().push(item.as_str());
                        }
                    }
                }
                Some("csp") => {
                    let Expression::ObjectExpression(csp) = v.without_parentheses() else {
                        self.mcp_error(
                            "`mcpApp.csp` must be an object literal.".to_string(),
                            p.span,
                            "csp: { connectDomains: ['https://api.example'] }",
                        );
                        continue;
                    };
                    for cprop in &csp.properties {
                        let ObjectPropertyKind::ObjectProperty(cp) = cprop else {
                            continue;
                        };
                        let ckey = property_key(&cp.key).unwrap_or("<computed>").to_string();
                        if !matches!(
                            ckey.as_str(),
                            "connectDomains" | "resourceDomains" | "frameDomains" | "baseUriDomains"
                        ) {
                            self.mcp_error(
                                format!("`mcpApp.csp` has an unknown key `{ckey}`."),
                                cp.span,
                                "The keys are connectDomains, resourceDomains, frameDomains and baseUriDomains.",
                            );
                            continue;
                        }
                        for domain in self.static_string_list(&cp.value, cp.span, &ckey) {
                            let mut meta = self.screen.mcp_app_meta_mut();
                            match ckey.as_str() {
                                "connectDomains" => meta.csp_connect_domains_mut().push(domain.as_str()),
                                "resourceDomains" => meta.csp_resource_domains_mut().push(domain.as_str()),
                                "frameDomains" => meta.csp_frame_domains_mut().push(domain.as_str()),
                                _ => meta.csp_base_uri_domains_mut().push(domain.as_str()),
                            }
                        }
                    }
                }
                Some("entrypoints") => {
                    let Expression::ArrayExpression(arr) = v.without_parentheses() else {
                        self.mcp_error(
                            "`mcpApp.entrypoints` must be an array.".to_string(),
                            p.span,
                            "entrypoints: [{ type: 'aux_pane', title: 'Seat map' }]",
                        );
                        continue;
                    };
                    for el in &arr.elements {
                        let Some(Expression::ObjectExpression(entry)) =
                            el.as_expression().map(Expression::without_parentheses)
                        else {
                            self.mcp_error(
                                "`mcpApp.entrypoints` entries must be object literals.".to_string(),
                                p.span,
                                "{ type: 'aux_pane', title: 'Seat map' }",
                            );
                            continue;
                        };
                        let mut ep = layout_rust_proto::McpAppEntrypoint::new();
                        for eprop in &entry.properties {
                            let ObjectPropertyKind::ObjectProperty(e) = eprop else {
                                continue;
                            };
                            match property_key(&e.key) {
                                Some("type") => match self.static_string_option(&e.value).as_deref() {
                                    Some(t @ ("inline" | "aux_pane" | "global")) => ep.set_type(t),
                                    _ => self.mcp_error(
                                        "An entrypoint `type` must be \"inline\", \"aux_pane\" or \"global\".".to_string(),
                                        e.span,
                                        "type: 'aux_pane'",
                                    ),
                                },
                                Some(field @ ("title" | "icon")) => match self.static_string_option(&e.value) {
                                    Some(s) if field == "title" => ep.set_title(&s),
                                    Some(s) => ep.set_icon(&s),
                                    None => self.mcp_error(
                                        format!("An entrypoint `{field}` must be a string literal."),
                                        e.span,
                                        "title: 'Seat map'",
                                    ),
                                },
                                Some("defaultArguments") => {
                                    let Expression::ObjectExpression(args) = e.value.without_parentheses() else {
                                        self.mcp_error(
                                            "An entrypoint `defaultArguments` must be an object literal of strings.".to_string(),
                                            e.span,
                                            "defaultArguments: { flightId: 'UA123' }",
                                        );
                                        continue;
                                    };
                                    for aprop in &args.properties {
                                        let ObjectPropertyKind::ObjectProperty(a) = aprop else {
                                            continue;
                                        };
                                        match (property_key(&a.key), self.static_string_option(&a.value)) {
                                            (Some(k), Some(val)) => {
                                                ep.default_arguments_mut().insert(k, val.as_str());
                                            }
                                            _ => self.mcp_error(
                                                "Entrypoint `defaultArguments` values must be string literals.".to_string(),
                                                a.span,
                                                "defaultArguments: { flightId: 'UA123' }",
                                            ),
                                        }
                                    }
                                }
                                other => self.mcp_error(
                                    format!("An entrypoint has an unknown key `{}`.", other.unwrap_or("<computed>")),
                                    e.span,
                                    "The keys are type, title, icon and defaultArguments.",
                                ),
                            }
                        }
                        self.screen.mcp_app_meta_mut().entrypoints_mut().push(ep);
                    }
                }
                other => self.mcp_error(
                    format!("`export const mcpApp` has an unknown key `{}`.", other.unwrap_or("<computed>")),
                    p.span,
                    "The keys are uri, csp, prefersBorder, domain, visibility, permissions and entrypoints.",
                ),
            }
        }
        if !has_uri {
            self.mcp_error(
                "`export const mcpApp` needs a `uri`.".to_string(),
                obj.span,
                "export const mcpApp = { uri: 'ui://app/screen' };",
            );
            self.screen.clear_mcp_app_meta();
        }
    }

    /// The string literals of an array, each refused one reported.
    fn static_string_list(
        &mut self,
        expr: &'a Expression<'a>,
        span: Span,
        what: &str,
    ) -> Vec<String> {
        let Expression::ArrayExpression(arr) = expr.without_parentheses() else {
            self.mcp_error(
                format!("`{what}` must be an array of string literals."),
                span,
                "['https://api.example']",
            );
            return Vec::new();
        };
        let mut out = Vec::new();
        for el in &arr.elements {
            match el.as_expression().and_then(|e| self.static_string_option(e)) {
                Some(s) if !s.is_empty() => out.push(s),
                _ => self.mcp_error(
                    format!("`{what}` entries must be non-empty string literals."),
                    span,
                    "['https://api.example']",
                ),
            }
        }
        out
    }

    /// Lowers `useTool(..., { result: ... })`: either a function `(args) => expr`
    /// or a direct expression reading state (and `args` if `execute` bound it).
    fn lower_tool_result_option(
        &mut self,
        res_expr: &'a Expression<'a>,
        execute_expr: Option<&'a Expression<'a>>,
    ) -> ProtoExpr {
        match res_expr.without_parentheses() {
            Expression::ArrowFunctionExpression(arrow) => {
                if let Some(body) = arrow.body.as_expression() {
                    let outer = self
                        .walk
                        .handler_event
                        .replace(actions::handler_params_of(res_expr, TRIGGER_EXECUTE));
                    let cel = self.to_proto_cel(body);
                    self.walk.handler_event = outer;
                    return cel;
                }
                if let [Statement::ReturnStatement(ret)] = arrow_statements(arrow) {
                    if let Some(body) = &ret.argument {
                        let outer = self
                            .walk
                            .handler_event
                            .replace(actions::handler_params_of(res_expr, TRIGGER_EXECUTE));
                        let cel = self.to_proto_cel(body);
                        self.walk.handler_event = outer;
                        return cel;
                    }
                }
            }
            Expression::FunctionExpression(func) => {
                if let Some(body) = &func.body {
                    if let [Statement::ReturnStatement(ret)] = body.statements.as_slice() {
                        if let Some(arg) = &ret.argument {
                            let outer = self
                                .walk
                                .handler_event
                                .replace(actions::handler_params_of(res_expr, TRIGGER_EXECUTE));
                            let cel = self.to_proto_cel(arg);
                            self.walk.handler_event = outer;
                            return cel;
                        }
                    }
                }
            }
            _ => {}
        }
        let bindings = execute_expr
            .map(|h| actions::handler_params_of(h, TRIGGER_EXECUTE))
            .unwrap_or_default();
        let outer = self.walk.handler_event.replace(bindings);
        let cel = self.to_proto_cel(res_expr);
        self.walk.handler_event = outer;
        cel
    }

    /// Lowers a handler whose return value is consumed by the runtime
    /// (`useTool` `execute` and `<McpApp onToolCall>`). When the body consists
    /// of synchronous declarative commands followed by a CEL-lowerable return
    /// expression (or a concise arrow returning a CEL expression), splits it
    /// into typed `Command`s plus a `ProtoExpr` result so every platform --
    /// including `--no-script` and native clients -- runs the same logic.
    pub(super) fn lower_value_returning_handler(
        &mut self,
        tag_name: &str,
        canonical_name: &'static str,
        expr: &'a Expression<'a>,
        span_start: u32,
    ) -> (Option<actions::LoweredAction<'static>>, Option<ProtoExpr>) {
        let mut effective_expr = expr;
        let mut handler_view = self.scope.view;
        for _ in 0..2 {
            let bound_name: Option<std::borrow::Cow<'_, str>> = match effective_expr
                .without_parentheses()
            {
                Expression::Identifier(ident) => {
                    Some(std::borrow::Cow::Borrowed(ident.name.as_str()))
                }
                Expression::StaticMemberExpression(mem) => match mem.object.without_parentheses() {
                    Expression::Identifier(obj) => {
                        Some(std::borrow::Cow::Owned(format!("{}.{}", obj.name, mem.property.name)))
                    }
                    _ => None,
                },
                _ => None,
            };
            let Some(name) = bound_name else {
                break;
            };
            if let Some(Bound { value: BoundValue::Expression(bound_expr), view }) =
                self.bound_in(&name, handler_view)
            {
                effective_expr = bound_expr;
                handler_view = view;
            } else {
                break;
            }
        }

        let unwrapped = effective_expr.without_parentheses();
        let (is_async, concise_body, block_stmts) = match unwrapped {
            Expression::ArrowFunctionExpression(arrow) => {
                let concise = arrow.body.as_expression();
                (arrow.r#async, concise, concise.is_none().then(|| arrow_statements(arrow)))
            }
            Expression::FunctionExpression(func) => {
                (func.r#async, None, func.body.as_ref().map(|b| b.statements.as_slice()))
            }
            _ => return (self.lower_handler(tag_name, canonical_name, expr, span_start), None),
        };

        // 1. Concise arrow: `(args) => setState(...)` stays a command; any other non-void CEL
        //    expression becomes `result_expr` with no command action.
        if let Some(body_expr) = concise_body {
            if is_void_or_undefined_expr(body_expr) {
                return (self.lower_handler(tag_name, canonical_name, expr, span_start), None);
            }
            let saved_sink = self.sink.clone();
            let saved_inlined = self.audit.inlined_helpers.clone();
            let outer_event = self
                .walk
                .handler_event
                .replace(actions::handler_params_of(effective_expr, canonical_name));
            let outer_root = std::mem::replace(
                &mut self.walk.event_root,
                event_root_for_trigger(canonical_name),
            );
            let outer_tail = std::mem::replace(&mut self.walk.handler_tail, true);
            let cmds = self
                .within_view(handler_view, |this| this.jsx_expr_to_typed_commands(effective_expr));
            self.walk.handler_tail = outer_tail;
            self.walk.event_root = outer_root;
            self.walk.handler_event = outer_event;
            *self.sink = saved_sink;
            self.audit.inlined_helpers = saved_inlined;
            if !cmds.is_empty() {
                return (self.lower_handler(tag_name, canonical_name, expr, span_start), None);
            }

            let saved_sink = self.sink.clone();
            let outer_event = self
                .walk
                .handler_event
                .replace(actions::handler_params_of(effective_expr, canonical_name));
            let cel_res =
                self.within_view(handler_view, |this| this.try_to_proto_cel(body_expr).ok());
            self.walk.handler_event = outer_event;
            if let Some(cel) = cel_res {
                return (None, Some(cel));
            }
            *self.sink = saved_sink;
            return (self.lower_handler(tag_name, canonical_name, expr, span_start), None);
        }

        // 2. Block body ending in `return <expr>;`.
        let Some(stmts) = block_stmts else {
            return (self.lower_handler(tag_name, canonical_name, expr, span_start), None);
        };
        let Some(last_idx) = stmts.iter().rposition(|s| !matches!(s, Statement::EmptyStatement(_)))
        else {
            return (self.lower_handler(tag_name, canonical_name, expr, span_start), None);
        };
        let Some(Statement::ReturnStatement(ret)) = stmts.get(last_idx) else {
            return (self.lower_handler(tag_name, canonical_name, expr, span_start), None);
        };
        let Some(ret_expr) = &ret.argument else {
            return (self.lower_handler(tag_name, canonical_name, expr, span_start), None);
        };
        let prefix = &stmts[..last_idx];
        let has_waited = self.within_view(handler_view, |this| {
            prefix.iter().any(|s| this.waited_statement(s).is_some())
        });
        if (!prefix.is_empty() && is_async) || has_waited {
            return (self.lower_handler(tag_name, canonical_name, expr, span_start), None);
        }

        let saved_sink = self.sink.clone();
        let saved_inlined = self.audit.inlined_helpers.clone();
        if let Some((mut cmds, cel)) = self.try_lower_prefix_and_return(
            canonical_name,
            effective_expr,
            handler_view,
            prefix,
            ret_expr,
        ) {
            if !cmds.is_empty() {
                self.within_view(handler_view, |this| {
                    this.finish_entity_commands(&mut cmds, effective_expr.span());
                });
                if !self.check_untrusted_batch_limit(
                    tag_name,
                    canonical_name,
                    effective_expr,
                    handler_view,
                    &cmds,
                ) {
                    return (None, None);
                }
            }
            let action = (!cmds.is_empty()).then_some(actions::LoweredAction {
                trigger: canonical_name,
                debounce_ms: None,
                throttle_ms: None,
                payload: actions::ActionPayload::Typed(cmds),
            });
            let res = (!is_void_or_undefined_expr(ret_expr)).then_some(cel);
            return (action, res);
        }
        *self.sink = saved_sink;
        self.audit.inlined_helpers = saved_inlined;
        (self.lower_handler(tag_name, canonical_name, expr, span_start), None)
    }

    fn try_lower_prefix_and_return(
        &mut self,
        canonical_name: &'static str,
        effective_expr: &'a Expression<'a>,
        handler_view: View,
        prefix: &'a [Statement<'a>],
        ret_expr: &'a Expression<'a>,
    ) -> Option<(Vec<Command>, ProtoExpr)> {
        let lower_once = |this: &mut Self| -> Option<(Vec<Command>, ProtoExpr)> {
            let outer_event = this
                .walk
                .handler_event
                .replace(actions::handler_params_of(effective_expr, canonical_name));
            let outer_root = std::mem::replace(
                &mut this.walk.event_root,
                event_root_for_trigger(canonical_name),
            );
            let outer_tail = std::mem::replace(&mut this.walk.handler_tail, true);
            let out = this.within_view(handler_view, |inner| {
                let base_locals = inner.walk.handler_cel_locals.len();
                let mut cmds = Vec::new();
                let mut returned = None;
                let ok = inner.statements_to_commands_inner(prefix, &mut cmds, true, &mut returned);
                let cel = if ok && returned.is_none() {
                    inner.try_to_proto_cel(ret_expr).ok()
                } else {
                    None
                };
                inner.walk.handler_cel_locals.truncate(base_locals);
                cel.map(|c| (cmds, c))
            });
            this.walk.handler_tail = outer_tail;
            this.walk.event_root = outer_root;
            this.walk.handler_event = outer_event;
            out
        };

        let (cmds, cel) = lower_once(self)?;
        let check_with_return = |cmds: &[Command], cel: &ProtoExpr| -> Vec<Command> {
            let mut all = cmds.to_vec();
            let mut sp = SetStateParams::new();
            sp.set_key("_ae_return");
            sp.set_value_expr(cel.clone());
            all.push(super::commands::set_state_command(sp));
            all
        };
        match snapshot::stale_command_reads(
            &check_with_return(&cmds, &cel),
            &[],
            &self.state.derived_bindings,
        ) {
            snapshot::CommandReads::Fresh => Some((cmds, cel)),
            snapshot::CommandReads::Ambiguous => None,
            snapshot::CommandReads::Stale(keys) => {
                if keys.iter().any(|k| self.is_snapshotted(k)) {
                    return None;
                }
                let diagnostics = self.sink.clone();
                let base = self.walk.snapshots.len();
                for key in &keys {
                    self.walk.snapshots.push((key.clone(), snapshot::snapshot_key(key)));
                }
                let second = lower_once(self);
                self.walk.snapshots.truncate(base);
                *self.sink = diagnostics;
                let (lowered_cmds, lowered_cel) = second?;
                let combined = check_with_return(&lowered_cmds, &lowered_cel);
                let mut snap_cmds = Vec::new();
                for key in &keys {
                    let scratch = snapshot::snapshot_key(key);
                    if !snapshot::commands_mention(&combined, &scratch) {
                        continue;
                    }
                    let mut current = ProtoExpr::new();
                    current.ident_expr_mut().set_name(key.as_str());
                    let mut sp = SetStateParams::new();
                    sp.set_key(scratch);
                    sp.set_value_expr(current);
                    snap_cmds.push(super::commands::set_state_command(sp));
                }
                snap_cmds.extend(lowered_cmds);
                match snapshot::stale_command_reads(
                    &check_with_return(&snap_cmds, &lowered_cel),
                    &keys,
                    &self.state.derived_bindings,
                ) {
                    snapshot::CommandReads::Fresh => Some((snap_cmds, lowered_cel)),
                    _ => None,
                }
            }
        }
    }
}

fn is_void_or_undefined_expr(expr: &Expression<'_>) -> bool {
    match expr.without_parentheses() {
        Expression::Identifier(id) => id.name.as_str() == "undefined",
        Expression::UnaryExpression(u) => u.operator == oxc_syntax::operator::UnaryOperator::Void,
        _ => false,
    }
}

/// The first name agents would see twice among `(name, wire_name)` pairs.
fn first_wire_name_clash(params: impl Iterator<Item = (String, String)>) -> Option<String> {
    let mut seen = HashSet::new();
    for (name, wire) in params {
        let shown = if wire.is_empty() { name } else { wire };
        if !seen.insert(shown.clone()) {
            return Some(shown);
        }
    }
    None
}

/// The node with `id` under (or at) `node`.
fn find_node<'v>(
    node: layout_rust_proto::UINodeView<'v>,
    id: &str,
) -> Option<layout_rust_proto::UINodeView<'v>> {
    if node.id().to_str().unwrap_or("") == id {
        return Some(node);
    }
    node.children().iter().find_map(|child| find_node(child, id))
}

/// The named form controls under `form`, in document order. Password and
/// file inputs are never exposed to agents.
fn collect_form_controls<'v>(
    node: layout_rust_proto::UINodeView<'v>,
    out: &mut Vec<layout_rust_proto::UINodeView<'v>>,
) {
    for child in node.children().iter() {
        let is_control = matches!(
            child.r#type(),
            NodeType::Input
                | NodeType::Picker
                | NodeType::Checkbox
                | NodeType::Switch
                | NodeType::RadioButton
                | NodeType::Slider
        );
        let secret = child.r#type() == NodeType::Input
            && matches!(
                child.input_type(),
                layout_rust_proto::InputType::Password | layout_rust_proto::InputType::File
            );
        if is_control && !secret && !child.form_field_name().is_empty() {
            out.push(child);
        }
        collect_form_controls(child, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_names_are_stable_and_within_budget() {
        assert_eq!(wire_name("search_flights"), None);
        let long = "search_available_flights_for_the_selected_route";
        let wire = wire_name(long).unwrap();
        assert_eq!(wire.len(), TOOL_NAME_BUDGET);
        assert!(wire.starts_with(&long[..WIRE_NAME_PREFIX]));
        assert_eq!(wire_name(long), Some(wire.clone()));
        assert!(is_valid_tool_identifier(&wire));
        assert_ne!(wire_name(&format!("{long}x")), Some(wire));
    }

    #[test]
    fn truncation_cuts_at_a_word_and_fits() {
        assert_eq!(truncate_words("short", 10), None);
        let cut = truncate_words("alpha beta gamma delta", 12).unwrap();
        assert_eq!(cut, "alpha beta\u{2026}");
        assert!(cut.chars().count() <= 12);
        let unbroken = truncate_words("abcdefghijklmnop", 5).unwrap();
        assert_eq!(unbroken, "abcd\u{2026}");
    }

    #[test]
    fn humanize_reads_snake_and_camel_case() {
        assert_eq!(humanize("search_flights"), "Search flights");
        assert_eq!(humanize("applyCoupon"), "Apply coupon");
        assert_eq!(humanize("cart.items-count"), "Cart items count");
    }

    #[test]
    fn identifiers_follow_webmcp_rules() {
        assert!(is_valid_tool_identifier("a.b-c_d9"));
        assert!(!is_valid_tool_identifier(""));
        assert!(!is_valid_tool_identifier("has space"));
        assert!(!is_valid_tool_identifier(&"x".repeat(129)));
        assert!(is_valid_embed_id("seat_map-1"));
        assert!(!is_valid_embed_id("seat.map"));
    }
}
