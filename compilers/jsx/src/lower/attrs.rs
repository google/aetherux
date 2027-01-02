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

//! Attribute lowering: `apply_attribute` (the JSX attribute dispatcher --
//! handlers, bindings, two-way form state, `style`, the alias map) and
//! `apply_attribute_kv` (a static attribute applied through the attribute
//! table, `attr_table.rs`, with the untyped-attribute policy for a name with
//! no row and the `Set::Custom` rows as methods), with the form-validation
//! rule helpers (`finish_validation_rules`) and the value refusals
//! (`refuse_attribute_value`, `AE1066`). A child module of `lower.rs`
//! (Stage 2.1), so `use super::*` sees every private field and helper; the
//! 1,200-line name/value `match` became the table in Stage 5.3.

use super::attr_table::{Set, StaticAttr};
use super::*;
use aether_style_kv::CssKeyword;

/// Converts an authored `min` or `max` attribute into a typed bound.
///
/// A numeric literal takes the `number` arm; anything else is carried through
/// verbatim as an ISO-8601 date, time or date-time, which is the form the
/// date-flavoured input types use. Borrows throughout: the string arm copies
/// straight into the arena and the numeric arm allocates nothing at all.
pub(super) fn value_bound(raw: &str) -> ValueBound {
    let mut bound = ValueBound::new();
    if let Ok(n) = raw.parse::<f64>() {
        bound.set_number(n);
    } else {
        bound.set_iso_8601(raw);
    }
    bound
}

pub(crate) fn is_html_attribute(name: &str) -> bool {
    name.starts_with("data-")
        || name.starts_with("aria-")
        || name.starts_with("ae-")
        || matches!(
            name,
            "accept"
                | "accept-charset"
                | "acceptCharset"
                | "accesskey"
                | "accessKey"
                | "action"
                | "align"
                | "allow"
                | "allowfullscreen"
                | "allowFullScreen"
                | "allowpaymentrequest"
                | "alt"
                | "as"
                | "async"
                | "autocapitalize"
                | "autocomplete"
                | "autocorrect"
                | "autoCorrect"
                | "autofocus"
                | "autoplay"
                | "capture"
                | "charset"
                | "checked"
                | "cite"
                | "class"
                | "cols"
                | "colspan"
                | "content"
                | "contenteditable"
                | "contentEditable"
                | "contextmenu"
                | "contextMenu"
                | "controls"
                | "controlslist"
                | "coords"
                | "crossorigin"
                | "datetime"
                | "decoding"
                | "default"
                | "defer"
                | "dir"
                | "dirname"
                | "disabled"
                | "download"
                | "draggable"
                | "enctype"
                | "encType"
                | "enterkeyhint"
                | "enterKeyHint"
                | "exportparts"
                | "fetchpriority"
                | "for"
                | "form"
                | "formaction"
                | "formAction"
                | "formenctype"
                | "formEncType"
                | "formmethod"
                | "formMethod"
                | "formnovalidate"
                | "formNoValidate"
                | "formtarget"
                | "formTarget"
                | "headers"
                | "height"
                | "hidden"
                | "high"
                | "href"
                | "hreflang"
                | "http-equiv"
                | "httpEquiv"
                | "id"
                | "inert"
                | "inputmode"
                | "inputMode"
                | "integrity"
                | "is"
                | "ismap"
                | "isMap"
                | "itemid"
                | "itemId"
                | "itemprop"
                | "itemProp"
                | "itemref"
                | "itemRef"
                | "itemscope"
                | "itemScope"
                | "itemtype"
                | "itemType"
                | "kind"
                | "label"
                | "lang"
                | "list"
                | "loading"
                | "loop"
                | "low"
                | "max"
                | "maxlength"
                | "minlength"
                | "media"
                | "method"
                | "min"
                | "multiple"
                | "muted"
                | "name"
                | "nomodule"
                | "nonce"
                | "novalidate"
                | "noValidate"
                | "open"
                | "optimum"
                | "part"
                | "pattern"
                | "ping"
                | "placeholder"
                | "playsinline"
                | "popover"
                | "popovertarget"
                | "popovertargetaction"
                | "poster"
                | "preload"
                | "readonly"
                | "referrerpolicy"
                | "rel"
                | "required"
                | "reversed"
                | "role"
                | "rows"
                | "rowspan"
                | "sandbox"
                | "scope"
                | "selected"
                | "shape"
                | "size"
                | "sizes"
                | "slot"
                | "span"
                | "spellcheck"
                | "spellCheck"
                | "src"
                | "srcdoc"
                | "srclang"
                | "srcset"
                | "start"
                | "step"
                | "style"
                | "tabindex"
                | "tabIndex"
                | "target"
                | "title"
                | "translate"
                | "type"
                | "usemap"
                | "useMap"
                | "value"
                | "virtualkeyboardpolicy"
                | "width"
                | "wrap"
                | "fill"
                | "stroke"
                | "stroke-width"
                | "viewBox"
                | "d"
                | "cx"
                | "cy"
                | "r"
                | "rx"
                | "ry"
                | "x"
                | "y"
                | "x1"
                | "y1"
                | "x2"
                | "y2"
                | "transform"
                | "xmlns"
        )
}

pub(crate) fn is_reserved_word(name: &str) -> bool {
    matches!(
        name,
        "key"
            | "ref"
            | "children"
            | "dangerouslySetInnerHTML"
            | "suppressContentEditableWarning"
            | "suppressHydrationWarning"
            | "break"
            | "case"
            | "catch"
            | "class"
            | "const"
            | "continue"
            | "debugger"
            | "default"
            | "delete"
            | "do"
            | "else"
            | "enum"
            | "export"
            | "extends"
            | "false"
            | "finally"
            | "for"
            | "function"
            | "if"
            | "implements"
            | "import"
            | "in"
            | "instanceof"
            | "interface"
            | "let"
            | "new"
            | "null"
            | "package"
            | "private"
            | "protected"
            | "public"
            | "return"
            | "static"
            | "super"
            | "switch"
            | "this"
            | "throw"
            | "true"
            | "try"
            | "typeof"
            | "var"
            | "void"
            | "while"
            | "with"
            | "yield"
    )
}

/// Presence-with-veto semantics for HTML boolean attributes (`selected`,
/// `disabled`, `checked`, ...), on a string value.
///
/// An HTML boolean attribute is true by its mere presence: `<option selected>`
/// carries no value and still selects, and per the HTML spec `selected=""`
/// and `selected="selected"` are also true. JSX authors can additionally
/// write an explicit value, and `selected={false}` must NOT select. So
/// presence is the default and only an explicitly falsey value vetoes it.
///
/// The obvious alternative — "true only when the value parses as true" — is
/// the right rule for *valued* attributes but wrongly rejects the bare and
/// empty-string forms that dominate real HTML (`disabled="disabled"` would
/// mean enabled), so it is not used here.
///
/// A valueless JSX attribute reaches the attribute table as the string
/// `"true"` (the `None` arm of `static_str_owned` in `apply_attribute`), so
/// `""`, `"true"` and `"1"` are the truth tokens, `"false"` (any case) and
/// `"0"` the vetoes. `None` means the string is not a truth token at all
/// (`required="Enter a name"`), for the arms where such a value has its own
/// meaning.
pub(super) fn attr_bool_token(val_str: &str) -> Option<bool> {
    if val_str.is_empty() || val_str == "1" || val_str.eq_ignore_ascii_case("true") {
        Some(true)
    } else if val_str == "0" || val_str.eq_ignore_ascii_case("false") {
        Some(false)
    } else {
        None
    }
}

/// [`attr_bool_token`] with presence as the fallback: any string that is not
/// an explicit veto counts as true. Enumerated attributes whose tokens carry
/// other meanings (`autocorrect="off"`, `draggable="auto"`) are handled by
/// name at their own arms.
pub(super) fn attr_bool(val_str: &str) -> bool {
    attr_bool_token(val_str).unwrap_or(true)
}

/// Whether a (canonicalised) prop name is a React event handler: `on`
/// followed by an upper-case letter, as in `onClick` or `onEndReached`. A
/// plain `starts_with("on")` took `online={...}` and `once={...}` for
/// handlers and compiled their values as actions.
pub(super) fn is_event_handler_name(name: &str) -> bool {
    name.strip_prefix("on")
        .and_then(|rest| rest.chars().next())
        .is_some_and(|c| c.is_ascii_uppercase())
}

/// Priority of a validation rule type: HTML's own `ValidityState` order
/// (valueMissing, patternMismatch, tooLong, tooShort, rangeUnderflow,
/// rangeOverflow). Clients report the first failing rule, so this decides
/// which message an empty field shows.
pub(super) fn validation_rule_rank(rule_type: &str) -> u8 {
    match rule_type {
        "required" => 0,
        "pattern" => 1,
        "maxlength" => 2,
        "minlength" => 3,
        "min" => 4,
        "max" => 5,
        _ => 6,
    }
}

/// The attribute-order-independent part of validation; runs once after every
/// attribute of a host element has been applied.
///
/// * A `title` becomes the message of every `required`/`pattern` rule that has no author-supplied
///   message, so `required title="Name"` and `title="Name" required` compile alike. (The arms
///   themselves never look at the title: it may not have been applied yet, and a string-literal
///   `title` never even reaches `apply_attribute_kv`.)
/// * Rules are ordered by [`validation_rule_rank`], stably, so two rules of one type keep the
///   author's order. Android's `validateInput` returns the first failing rule's message, and
///   `pattern required` should not make an empty field complain about its format.
pub(super) fn finish_validation_rules(node: &mut UINodeMut<'_>) {
    if node.validation_rules().is_empty() {
        return;
    }
    let title = node.node_title().to_str().unwrap_or("").to_string();
    if !title.is_empty() {
        let mut rules = node.validation_rules_mut();
        for i in 0..rules.len() {
            if let Some(mut rule) = rules.get_mut(i) {
                let rule_type = rule.rule_type().to_str().unwrap_or("");
                let message = rule.error_message().to_str().unwrap_or("");
                if matches!(rule_type, "required" | "pattern") && message.is_empty() {
                    rule.set_error_message(&title);
                }
            }
        }
    }
    let ranks: Vec<u8> = node
        .validation_rules()
        .iter()
        .map(|rule| validation_rule_rank(rule.rule_type().to_str().unwrap_or("")))
        .collect();
    if ranks.windows(2).all(|pair| pair[0] <= pair[1]) {
        return;
    }
    let mut ordered: Vec<(u8, layout_rust_proto::ValidationRule)> = Vec::with_capacity(ranks.len());
    for (rank, view) in ranks.iter().zip(node.validation_rules().iter()) {
        let mut copy = layout_rust_proto::ValidationRule::new();
        copy.copy_from(view);
        ordered.push((*rank, copy));
    }
    ordered.sort_by_key(|(rank, _)| *rank);
    let mut rules = node.validation_rules_mut();
    rules.clear();
    for (_, rule) in ordered {
        rules.push(rule);
    }
}

/// Propagates a node's `form_enc_type` (`<form encType>`, `<button formEncType>`)
/// onto any `CommandType::ServerAction` on that node (and, for a `<form>`, onto
/// descendant nodes within the form that do not declare their own `form_enc_type`)
/// whose `enc_type` is still `Unspecified`.
///
/// Returns the URLs of the server actions that end up `multipart/form-data`
/// while resolved to gRPC (`lower/endpoints.rs` reports them as AE2110).
pub(super) fn propagate_form_enc_type(node: &mut UINodeMut<'_>) -> Vec<String> {
    let mut multipart_grpc = Vec::new();
    let enc_type = node.form_enc_type();
    if enc_type != layout_rust_proto::FormEncType::Unspecified {
        propagate_form_enc_type_to_node(node, enc_type, &mut multipart_grpc);
    }
    multipart_grpc
}

fn propagate_form_enc_type_to_node(
    node: &mut UINodeMut<'_>,
    inherited_enc_type: layout_rust_proto::FormEncType,
    multipart_grpc: &mut Vec<String>,
) {
    let own = node.form_enc_type();
    let active =
        if own != layout_rust_proto::FormEncType::Unspecified { own } else { inherited_enc_type };
    if !node.actions().is_empty() {
        let mut actions = node.actions_mut();
        for i in 0..actions.len() {
            if let Some(mut action) = actions.get_mut(i) {
                propagate_form_enc_type_in_commands(action.commands_mut(), active, multipart_grpc);
            }
        }
    }
    let mut children = node.children_mut();
    for i in 0..children.len() {
        if let Some(mut child) = children.get_mut(i) {
            propagate_form_enc_type_to_node(&mut child, active, multipart_grpc);
        }
    }
}

fn propagate_form_enc_type_in_commands(
    mut commands: protobuf::RepeatedMut<'_, layout_rust_proto::Command>,
    enc_type: layout_rust_proto::FormEncType,
    multipart_grpc: &mut Vec<String>,
) {
    for i in 0..commands.len() {
        if let Some(mut cmd) = commands.get_mut(i) {
            propagate_form_enc_type_in_single_command(&mut cmd, enc_type, multipart_grpc);
        }
    }
}

fn propagate_form_enc_type_in_single_command(
    cmd: &mut layout_rust_proto::CommandMut<'_>,
    enc_type: layout_rust_proto::FormEncType,
    multipart_grpc: &mut Vec<String>,
) {
    use layout_rust_proto::{ActionTransport, CommandType, FormEncType};
    match cmd.r#type() {
        CommandType::ServerAction => {
            if cmd.server_action_params().enc_type() == FormEncType::Unspecified {
                cmd.server_action_params_mut().set_enc_type(enc_type);
                // Only where this propagation set it: an explicit
                // `multipart/form-data` was reported when the action was
                // lowered, and an inner element's was reported by that
                // element's own propagation.
                let sap = cmd.server_action_params();
                if enc_type == FormEncType::Multipart
                    && (sap.mobile_transport() == ActionTransport::Grpc
                        || sap.web_transport() == ActionTransport::Grpc)
                {
                    multipart_grpc.push(sap.url().to_string());
                }
            }
            propagate_form_enc_type_in_commands(
                cmd.server_action_params_mut().on_success_mut(),
                enc_type,
                multipart_grpc,
            );
            propagate_form_enc_type_in_commands(
                cmd.server_action_params_mut().on_error_mut(),
                enc_type,
                multipart_grpc,
            );
        }
        CommandType::Batch => {
            propagate_form_enc_type_in_commands(
                cmd.batch_params_mut().commands_mut(),
                enc_type,
                multipart_grpc,
            );
        }
        CommandType::Parallel => {
            propagate_form_enc_type_in_commands(
                cmd.parallel_command_params_mut().commands_mut(),
                enc_type,
                multipart_grpc,
            );
        }
        CommandType::Delayed => {
            if cmd.delayed_command_params().has_command() {
                let mut delayed = cmd.delayed_command_params_mut();
                let mut sub = delayed.command_mut();
                propagate_form_enc_type_in_single_command(&mut sub, enc_type, multipart_grpc);
            }
        }
        CommandType::SetTimer => {
            propagate_form_enc_type_in_commands(
                cmd.set_timer_params_mut().commands_mut(),
                enc_type,
                multipart_grpc,
            );
        }
        CommandType::ForEach => {
            propagate_form_enc_type_in_commands(
                cmd.for_each_params_mut().commands_mut(),
                enc_type,
                multipart_grpc,
            );
        }
        CommandType::Let => {
            propagate_form_enc_type_in_commands(
                cmd.let_params_mut().commands_mut(),
                enc_type,
                multipart_grpc,
            );
        }
        CommandType::Dialog => {
            propagate_form_enc_type_in_commands(
                cmd.dialog_params_mut().on_confirm_mut(),
                enc_type,
                multipart_grpc,
            );
            propagate_form_enc_type_in_commands(
                cmd.dialog_params_mut().on_cancel_mut(),
                enc_type,
                multipart_grpc,
            );
        }
        CommandType::Camera => {
            propagate_form_enc_type_in_commands(
                cmd.camera_params_mut().on_success_mut(),
                enc_type,
                multipart_grpc,
            );
            propagate_form_enc_type_in_commands(
                cmd.camera_params_mut().on_error_mut(),
                enc_type,
                multipart_grpc,
            );
        }
        CommandType::Conditional => {
            propagate_form_enc_type_in_commands(
                cmd.conditional_params_mut().then_commands_mut(),
                enc_type,
                multipart_grpc,
            );
            propagate_form_enc_type_in_commands(
                cmd.conditional_params_mut().else_commands_mut(),
                enc_type,
                multipart_grpc,
            );
        }
        _ => {}
    }
}

/// AE1066: why a value outside an attribute's kind is an error instead of
/// a default.
pub(super) const UNKNOWN_ATTRIBUTE_VALUE_EXPLANATION: &str = "This attribute only accepts specific typed values on built-in primitives. Invalid values are left unset and fail `parity` and `strict` builds (custom components and native views receive the attribute as a prop instead).";

impl<'a> Lowerer<'a> {
    /// The condition a `Dialog` / `Drawer` element's content renders under:
    /// its `open` (or `visible`) attribute, as a state key named by a string
    /// (`open="isOpen"`) or an expression (`open={isOpen}`). `None` for any
    /// other element and for one that is always open (no attribute, or a
    /// literal true).
    pub(super) fn overlay_open_guard(
        &self,
        elem: &'a JSXElement<'a>,
        mapped_type: NodeType,
    ) -> Option<ProtoExpr> {
        if !matches!(mapped_type, NodeType::Dialog | NodeType::Drawer) {
            return None;
        }
        let closed = || {
            let mut e = ProtoExpr::new();
            e.const_expr_mut().set_bool_value(false);
            e
        };
        let from_string = |s: &str| match attr_bool_token(s) {
            Some(true) => None,
            Some(false) => Some(closed()),
            None => Some(crate::expr::lower::ident_expr(s)),
        };
        let value = elem.opening_element.attributes.iter().find_map(|item| match item {
            JSXAttributeItem::Attribute(attr) => match &attr.name {
                JSXAttributeName::Identifier(id)
                    if matches!(id.name.as_str(), "open" | "visible") =>
                {
                    Some(attr.value.as_ref())
                }
                _ => None,
            },
            JSXAttributeItem::SpreadAttribute(_) => None,
        })?;
        match value {
            None => None,
            Some(JSXAttributeValue::StringLiteral(s)) => from_string(s.value.as_str()),
            Some(JSXAttributeValue::ExpressionContainer(c)) => {
                let expr = c.expression.as_expression()?;
                match expr.get_inner_expression() {
                    Expression::BooleanLiteral(b) => (!b.value).then(closed),
                    Expression::StringLiteral(s) => from_string(s.value.as_str()),
                    _ => Some(
                        self.try_to_proto_cel(expr)
                            .unwrap_or_else(|_| crate::expr::lower::unknown_expr()),
                    ),
                }
            }
            Some(_) => None,
        }
    }

    pub(super) fn apply_attribute(
        &mut self,
        node: &mut UINodeMut<'_>,
        tag_name: &str,
        name: &str,
        val_opt: Option<&'a JSXAttributeValue<'a>>,
        span_start: u32,
    ) -> Result<(), CompileError> {
        // Handle React ref prop -> map to element ID and custom property
        if name == PROP_REF {
            let (ref_name_opt, ref_ident) = match val_opt {
                Some(JSXAttributeValue::ExpressionContainer(c)) => {
                    match c.expression.as_expression() {
                        Some(expr) => match expr.without_parentheses() {
                            Expression::Identifier(ident) => {
                                (Some(ident.name.to_string()), Some(&**ident))
                            }
                            _ => (None, None),
                        },
                        None => (None, None),
                    }
                }
                Some(JSXAttributeValue::StringLiteral(s)) => (Some(s.value.to_string()), None),
                _ => (None, None),
            };

            if let Some(r_name) = ref_name_opt {
                if node.id().is_empty() {
                    self.assign_next_node_id(node);
                }
                let target_id = node.id().to_str().unwrap_or("").to_string();
                self.classify_ref_target(ref_ident, &r_name, target_id);
            }
            return Ok(());
        }

        // Bottom-sheet detents (STATE_SEMANTICS.md §32): `detents={[0.25, 0.5, 1]}` / `"fit"` / `"300dp"`.
        if name == "detents" {
            if let Some(JSXAttributeValue::ExpressionContainer(c)) = val_opt {
                if let Some(Expression::ArrayExpression(arr)) = c.expression.as_expression() {
                    for el in &arr.elements {
                        let Some(expr) = el.as_expression() else { continue };
                        let mut detent = layout_rust_proto::SheetDetent::new();
                        match expr.without_parentheses() {
                            Expression::NumericLiteral(n) => {
                                let v = n.value as f32;
                                if v > 0.0 && v <= 1.0 {
                                    detent.set_fraction(v);
                                } else if v > 1.0 {
                                    detent.set_height_dp(v);
                                } else {
                                    continue;
                                }
                            }
                            Expression::StringLiteral(s) => {
                                let raw = s.value.as_str().trim();
                                if matches!(raw, "fit" | "fitContent" | "fit_content") {
                                    detent.set_fit_content(true);
                                } else if raw == "medium" {
                                    detent.set_fraction(0.5);
                                } else if raw == "large" {
                                    detent.set_fraction(1.0);
                                } else if let Some(num) =
                                    raw.strip_suffix("dp").or_else(|| raw.strip_suffix("px"))
                                {
                                    if let Ok(v) = num.trim().parse::<f32>() {
                                        if v > 0.0 {
                                            detent.set_height_dp(v);
                                        } else {
                                            continue;
                                        }
                                    } else {
                                        continue;
                                    }
                                } else {
                                    continue;
                                }
                            }
                            _ => continue,
                        }
                        node.dialog_sheet_detents_mut().push(detent);
                    }
                }
            }
            return Ok(());
        }

        // Visibility options configure the node's visibility actions
        // (`finish_visibility_actions`, after its handlers are lowered).
        if super::actions::VISIBILITY_OPTION_PROPS.contains(&name) {
            return Ok(());
        }

        // An icon's fill is typed data, not a binding: no client re-reads it.
        if node.r#type() == NodeType::Icon && matches!(name, "fill" | "filled") {
            if let Some(JSXAttributeValue::ExpressionContainer(c)) = val_opt {
                let is_static = match &c.expression {
                    JSXExpression::StringLiteral(_) | JSXExpression::BooleanLiteral(_) => true,
                    other => other
                        .as_expression()
                        .is_some_and(|e| self.extract_static_expr_value(e).is_some()),
                };
                if !is_static {
                    self.error_at(
                        DiagnosticCode::IconFillNotStatic,
                        format!("`<Icon>` `{name}` must be a static value."),
                        c.span,
                        "An icon's fill (`icon_fill`) is typed and cannot be bound: no client re-evaluates it.",
                        "Write `fill=\"outline\"` or `fill=\"filled\"`, or render two icons and choose between them with a condition.",
                    );
                    return Ok(());
                }
            }
        }

        // Check non-standard event handler props
        let mapped_event_name = match name {
            "onclick" => TRIGGER_CLICK,
            "onchange" => TRIGGER_CHANGE,
            "onsubmit" => TRIGGER_SUBMIT,
            "oninvalid" => TRIGGER_INVALID,
            "onblur" => TRIGGER_BLUR,
            "onfocus" => TRIGGER_FOCUS,
            "onmousedown" => TRIGGER_PRESS,
            "onmeshclick" => TRIGGER_MESH_CLICK,
            "oncamerachange" => TRIGGER_CAMERA_CHANGE,
            "onmessage" | "onMessage" => "onMessage",
            "onimagelongpress" => TRIGGER_IMAGE_LONG_PRESS,
            "ontimeupdate" => "onTimeUpdate",
            "onloadedmetadata" => "onLoadedMetadata",
            "onended" => "onEnded",
            "onplay" => "onPlay",
            "onpause" => "onPause",
            "onwaiting" => "onWaiting",
            "onplaying" => "onPlaying",
            "onfullscreenchange" => "onFullscreenChange",
            "onpipchange" => "onPipChange",
            "onremoteplaybackchange" => "onRemotePlaybackChange",
            "onnexttrack" => "onNextTrack",
            "onprevioustrack" => "onPreviousTrack",
            "onnotification" => "onNotification",
            "onclose" => "onClose",
            "onopenchange" => "onOpenChange",
            _ => name,
        };

        // Canonical prop alias mapping
        let canonical_name = match mapped_event_name {
            "htmlFor" => "for",
            "defaultValue" => "value",
            "defaultChecked" => "checked",
            "readOnly" => "readonly",
            "autoFocus" => PROP_AUTOFOCUS,
            "minLength" => "minlength",
            "maxLength" => "maxlength",
            "aria-label" | "accessibilityLabel" | "a11y-label" => "a11yLabel",
            "aria-describedby" | "aria-description" | "accessibilityHint" | "a11y-hint" => {
                "a11yHint"
            }
            "nodeTitle" => "title",
            "aria-hidden" => "a11yHidden",
            "aria-expanded" => "a11yExpanded",
            "aria-live" => "a11yLive",
            "role" => "a11yRole",
            "class" => "className",
            "datetime" => "dateTime",
            "tabindex" => "tabIndex",
            "novalidate" => "noValidate",
            "autocomplete" => "autoComplete",
            "enctype" => "encType",
            "formaction" => "formAction",
            "formmethod" => "formMethod",
            "formnovalidate" => "formNoValidate",
            "formtarget" => "formTarget",
            "selectedValue" | "selectedDate" => "value",
            "gestureOnDoubleTap" => "onDoubleTap",
            "gestureOnLongPress" => "onLongPress",
            "gestureOnSwipe" => "onSwipe",
            "gestureOnSwipeLeft" => "onSwipeLeft",
            "gestureOnSwipeRight" => "onSwipeRight",
            "gestureOnSwipeUp" => "onSwipeUp",
            "gestureOnSwipeDown" => "onSwipeDown",
            "srcSet" => "srcset",
            "autoPlay" => "autoplay",
            "playsInline" => "playsinline",
            "srcDoc" => "srcdoc",
            "crossOrigin" => "crossorigin",
            "referrerPolicy" => "referrerpolicy",
            "fetchPriority" => "fetchpriority",
            "colSpan" => "colspan",
            "rowSpan" => "rowspan",
            "cellSpacing" => "cellspacing",
            "cellPadding" => "cellpadding",
            "onBarCodeScanned" => "onBarcodeScanned",
            "data-test" | "testID" | "testId" => "data-testid",
            // FlatList / infinite-scroll spellings collapse onto the one
            // trigger the typed `scroll_on_end_reached` field is keyed by.
            "onLoadMore" | "onReachEnd" => "onEndReached",
            "onEndReachedThreshold" => "endReachedThreshold",
            "loadingKey" | "scrollIsLoadingKey" => "isLoadingKey",
            "estimatedItemSize" | "itemSize" => "itemHeight",
            "overscanCount" => "overscan",
            "cameraType" => "facing",
            "imageGallery" | "data-gallery" => "gallery",
            "data-zoomable" => "zoomable",
            "syncDebounceMs" | "sync_debounce_ms" | "debounceMs" => "syncDebounce",
            "confirmLabel" => "confirmText",
            "cancelText" | "cancelLabel" | "dismissLabel" => "dismissText",
            "disableremoteplayback" => "disableRemotePlayback",
            "remoteplayback" => "remotePlayback",
            "mediasession" => "mediaSession",
            _ => mapped_event_name,
        };

        // Media session fields (STATE_SEMANTICS.md §23) on a VIDEO / AUDIO / MediaPlayer node.
        if super::media::is_media_node(node.as_view())
            && self.apply_media_session_attribute(node, canonical_name, val_opt, span_start)
        {
            return Ok(());
        }

        if canonical_name == "primaryAction" {
            if let Some(JSXAttributeValue::ExpressionContainer(c)) = val_opt {
                if let Some(expr) = c.expression.as_expression() {
                    if let Expression::ObjectExpression(obj) = expr.without_parentheses() {
                        for prop in &obj.properties {
                            let ObjectPropertyKind::ObjectProperty(p) = prop else {
                                continue;
                            };
                            let prop_name = match &p.key {
                                PropertyKey::StaticIdentifier(id) => id.name.as_str(),
                                PropertyKey::Identifier(id) => id.name.as_str(),
                                PropertyKey::StringLiteral(s) => s.value.as_str(),
                                _ => continue,
                            };
                            match prop_name {
                                "icon" => {
                                    if let Some(s) = self.extract_static_expr_value(&p.value) {
                                        let mut lv = LiteralValue::new();
                                        lv.set_string_value(&*s);
                                        node.component_props_mut().insert("primaryActionIcon", lv);
                                    } else {
                                        let proto_cel = self.to_proto_cel(&p.value);
                                        push_binding(node, "primaryActionIcon", proto_cel);
                                    }
                                }
                                "label" | "title" | "text" => {
                                    if let Some(s) = self.extract_static_expr_value(&p.value) {
                                        let mut lv = LiteralValue::new();
                                        lv.set_string_value(&*s);
                                        node.component_props_mut().insert("primaryActionLabel", lv);
                                    } else {
                                        let proto_cel = self.to_proto_cel(&p.value);
                                        push_binding(node, "primaryActionLabel", proto_cel);
                                    }
                                }
                                "onPress" | "onClick" | "action" => {
                                    if let Some(lowered) = self.lower_handler(
                                        tag_name,
                                        "onPrimaryAction",
                                        &p.value,
                                        p.span.start,
                                    ) {
                                        Self::emit_action(node, "onPrimaryAction", lowered);
                                    }
                                }
                                _ => {}
                            }
                        }
                        return Ok(());
                    }
                }
            }
            return Ok(());
        }

        if canonical_name == "params" {
            let mut static_json_str = "{}".to_string();
            if let Some(JSXAttributeValue::ExpressionContainer(c)) = val_opt {
                if let Some(expr) = c.expression.as_expression() {
                    let initial_val = self.expr_to_initial_json(expr);
                    if initial_val != serde_json::Value::Null {
                        static_json_str = serde_json::to_string(&initial_val)
                            .unwrap_or_else(|_| "{}".to_string());
                    } else if let Some(s) = self.extract_static_expr_value(expr) {
                        static_json_str = s.into_owned();
                    }
                    node.set_embed_params(&static_json_str);

                    if !self.is_static_expr(expr) {
                        let proto_cel = self.to_proto_cel(expr);
                        push_binding(node, "params", proto_cel);
                    }
                    return Ok(());
                }
            } else if let Some(s) = attr_value_to_str(val_opt) {
                node.set_embed_params(&*s);
                return Ok(());
            }
        }

        if canonical_name == "srcdoc" {
            if let Some(JSXAttributeValue::ExpressionContainer(c)) = val_opt {
                if let Some(expr) = c.expression.as_expression() {
                    let unwrapped = expr.without_parentheses();
                    if let Some(static_str) = self.extract_static_expr_value(unwrapped) {
                        node.set_html_source(&*static_str);
                        return Ok(());
                    } else if let Expression::TemplateLiteral(tpl) = unwrapped {
                        if let Some(static_str) = self.extract_static_template_literal(tpl) {
                            node.set_html_source(&static_str);
                            return Ok(());
                        } else {
                            let proto_cel = self.to_proto_cel(expr);
                            push_binding(node, "html_source", proto_cel);
                            return Ok(());
                        }
                    } else {
                        let proto_cel = self.to_proto_cel(expr);
                        push_binding(node, "html_source", proto_cel);
                        return Ok(());
                    }
                }
            } else if let Some(s) = attr_value_to_str(val_opt) {
                node.set_html_source(&*s);
                return Ok(());
            }
        }

        if canonical_name == "options" {
            // A scalar is taken as a single choice rather than refused: a
            // string is one value. The reading is applied here in the
            // compiler, so all three platforms receive the same bytes and
            // nothing diverges at runtime.
            //
            // What is never done is splitting on a delimiter. "Philadelphia,
            // PA" is one choice, and guessing otherwise corrupts the data with
            // no way for the author to find out.
            let scalar: Option<&'a str> = match val_opt {
                Some(JSXAttributeValue::StringLiteral(s)) => Some(s.value.as_str()),
                Some(JSXAttributeValue::ExpressionContainer(c)) => {
                    match c.expression.as_expression().map(|e| e.without_parentheses()) {
                        Some(Expression::StringLiteral(s)) => Some(s.value.as_str()),
                        _ => None,
                    }
                }
                _ => None,
            };

            if let Some(text) = scalar {
                let span = self.resolve_source_span(span_start as usize, 0);
                let file_path_str = self.walk.file_path.display().to_string();
                // Only a delimiter makes the author's intent ambiguous. A
                // plain string says exactly what it means, so it earns advice
                // rather than a warning that would fail a strict build.
                let diag = if text.contains(',') {
                    AetherDiagnostic::warning_code(
                        DiagnosticCode::ChoiceListReadAsOneChoice,
                        &format!(
                            "`options` was given the string \"{}\", which becomes one choice, not {}.",
                            text,
                            text.split(',').count()
                        ),
                        &*file_path_str,
                    )
                    .with_explanation(
                        "A delimited string cannot express a choice that contains the \
                         delimiter, so \"Philadelphia, PA\" would silently become two \
                         entries. The string is taken whole instead.",
                    )
                    .with_suggested_fix(
                        "Write the choices as an array: options={['Daily', 'Weekly']}.",
                    )
                } else {
                    AetherDiagnostic::suggestion_code(
                        DiagnosticCode::ChoiceListWrittenAsString,
                        "`options` takes a list of choices.",
                        &*file_path_str,
                    )
                    .with_suggested_fix("Write the choice as an array: options={['Daily']}.")
                };
                self.sink.push(diag.with_span(span));

                let mut opt = layout_rust_proto::SelectOption::new();
                opt.set_label(text);
                node.select_options_mut().push(opt);
                return Ok(());
            }

            let arr_expr = match val_opt {
                Some(JSXAttributeValue::ExpressionContainer(c)) => {
                    match c.expression.as_expression().map(|e| e.without_parentheses()) {
                        Some(Expression::ArrayExpression(arr)) => Some(arr),
                        // A non-literal expression is a reactive options list,
                        // which is not modelled yet. Left alone deliberately
                        // rather than silently dropped to a scalar.
                        _ => None,
                    }
                }
                _ => None,
            };

            if let Some(arr) = arr_expr {
                for el in arr.elements.iter() {
                    let Some(expr) = el.as_expression().map(|e| e.without_parentheses()) else {
                        continue;
                    };
                    let mut opt = layout_rust_proto::SelectOption::new();
                    match expr {
                        Expression::StringLiteral(s) => opt.set_label(s.value.as_str()),
                        Expression::NumericLiteral(n) => opt.set_label(&*number_text(n)),
                        Expression::UnaryExpression(_) => match signed_number_text(expr) {
                            Some(n) => opt.set_label(&*n),
                            None => continue,
                        },
                        Expression::Identifier(ident) => opt.set_label(ident.name.as_str()),
                        Expression::ObjectExpression(obj) => {
                            for prop in obj.properties.iter() {
                                let ObjectPropertyKind::ObjectProperty(p) = prop else {
                                    continue;
                                };
                                let Some(key) = p.key.static_name() else {
                                    continue;
                                };
                                match (key.as_ref(), p.value.without_parentheses()) {
                                    ("label", Expression::StringLiteral(s)) => {
                                        opt.set_label(s.value.as_str())
                                    }
                                    ("value", Expression::StringLiteral(s)) => {
                                        opt.set_value(s.value.as_str())
                                    }
                                    ("disabled", Expression::BooleanLiteral(b)) => {
                                        opt.set_disabled(b.value)
                                    }
                                    _ => {}
                                }
                            }
                            if opt.label().is_empty() {
                                continue;
                            }
                        }
                        _ => continue,
                    }
                    node.select_options_mut().push(opt);
                }
                return Ok(());
            }
        }

        let native_view_declares_title = node.r#type() == NodeType::NativeView
            && aether_web_ssr::native_views::native_view_schema(
                node.custom_type().to_str().unwrap_or(""),
            )
            .is_some_and(|s| s.props.contains_key("title"));
        if canonical_name == "title" && !native_view_declares_title {
            if let Some(s) = match val_opt {
                Some(JSXAttributeValue::StringLiteral(s)) => Some(s.value.as_str()),
                Some(JSXAttributeValue::ExpressionContainer(c)) => match &c.expression {
                    JSXExpression::StringLiteral(s) => Some(s.value.as_str()),
                    _ => None,
                },
                _ => None,
            } {
                self.record_untranslated_attribute_literal("title", s);
                if tag_name == "Screen" {
                    self.screen.set_title(s);
                } else {
                    node.set_node_title(s);
                    node.set_a11y_hint(s);
                }
                return Ok(());
            }
        }

        if canonical_name == "description" && tag_name == "Screen" {
            if let Some(s) = match val_opt {
                Some(JSXAttributeValue::StringLiteral(s)) => Some(s.value.as_str()),
                Some(JSXAttributeValue::ExpressionContainer(c)) => match &c.expression {
                    JSXExpression::StringLiteral(s) => Some(s.value.as_str()),
                    _ => None,
                },
                _ => None,
            } {
                self.screen.set_description(s);
                return Ok(());
            }
        }

        if (canonical_name == "prefetchDefault" || canonical_name == "prefetch-default")
            && tag_name == "Screen"
        {
            if let Some(s) = match val_opt {
                Some(JSXAttributeValue::StringLiteral(s)) => Some(s.value.as_str()),
                Some(JSXAttributeValue::ExpressionContainer(c)) => match &c.expression {
                    JSXExpression::StringLiteral(s) => Some(s.value.as_str()),
                    JSXExpression::BooleanLiteral(b) => {
                        Some(if b.value { "true" } else { "false" })
                    }
                    _ => None,
                },
                None => Some("true"),
                _ => None,
            } {
                let strat = match s {
                    "none" | "false" => PrefetchStrategy::None,
                    "hover" | "intent" => PrefetchStrategy::Hover,
                    _ => PrefetchStrategy::Viewport,
                };
                self.screen.set_prefetch_default(strat);
                node.set_prefetch_strategy(strat);
                return Ok(());
            }
        }

        if matches!(canonical_name, "channels" | "channel") && tag_name == "Screen" {
            match val_opt {
                Some(JSXAttributeValue::StringLiteral(s)) => {
                    self.push_screen_channel(s.value.as_str());
                }
                Some(JSXAttributeValue::ExpressionContainer(c)) => {
                    if let Some(expr) = c.expression.as_expression() {
                        self.extract_channels_from_expr(expr);
                    }
                }
                _ => {}
            }
            return Ok(());
        }

        if canonical_name == "dangerouslySetInnerHTML" {
            if let Some(JSXAttributeValue::ExpressionContainer(c)) = val_opt {
                if let Some(expr) = c.expression.as_expression() {
                    if let Expression::ObjectExpression(obj) = expr.without_parentheses() {
                        for prop in &obj.properties {
                            if let ObjectPropertyKind::ObjectProperty(p) = prop {
                                let is_html = match &p.key {
                                    PropertyKey::StaticIdentifier(id) => id.name == "__html",
                                    PropertyKey::Identifier(id) => id.name == "__html",
                                    PropertyKey::StringLiteral(s) => s.value == "__html",
                                    _ => false,
                                };
                                if is_html {
                                    if let Some(html_val) = self.extract_static_expr_value(&p.value)
                                    {
                                        node.set_type(NodeType::Html);
                                        node.set_html_source(&*html_val);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            return Ok(());
        }

        if canonical_name == "scrollTransition" {
            self.apply_scroll_transition_attr(node, val_opt, span_start);
            return Ok(());
        }

        if canonical_name == "style"
            || canonical_name == "contentContainerStyle"
            || canonical_name == "stylex"
        {
            if let Some(JSXAttributeValue::ExpressionContainer(c)) = val_opt {
                if let Some(expr) = c.expression.as_expression() {
                    self.apply_style_expression(node, expr)?;
                    return Ok(());
                }
            }
        }

        if canonical_name == "rules" || canonical_name == "validationRules" {
            if let Some(JSXAttributeValue::ExpressionContainer(c)) = val_opt {
                if let Some(expr) = c.expression.as_expression() {
                    if let Expression::ObjectExpression(obj) = expr.without_parentheses() {
                        for prop in &obj.properties {
                            if let ObjectPropertyKind::ObjectProperty(p) = prop {
                                let pk = match &p.key {
                                    PropertyKey::StaticIdentifier(id) => Some(id.name.as_str()),
                                    PropertyKey::Identifier(id) => Some(id.name.as_str()),
                                    _ => None,
                                };
                                if pk == Some("required") {
                                    let mut rule = layout_rust_proto::ValidationRule::new();
                                    rule.set_rule_type("required");
                                    if let Expression::StringLiteral(s) =
                                        p.value.without_parentheses()
                                    {
                                        rule.set_error_message(s.value.as_str());
                                    }
                                    node.validation_rules_mut().push(rule);
                                } else if pk == Some("pattern") {
                                    let mut rule = layout_rust_proto::ValidationRule::new();
                                    rule.set_rule_type("pattern");
                                    if let Expression::ObjectExpression(pat_obj) =
                                        p.value.without_parentheses()
                                    {
                                        for pp in &pat_obj.properties {
                                            if let ObjectPropertyKind::ObjectProperty(pp_prop) = pp
                                            {
                                                let pp_k = match &pp_prop.key {
                                                    PropertyKey::StaticIdentifier(id) => {
                                                        Some(id.name.as_str())
                                                    }
                                                    PropertyKey::Identifier(id) => {
                                                        Some(id.name.as_str())
                                                    }
                                                    _ => None,
                                                };
                                                if pp_k == Some("value") {
                                                    if let Expression::StringLiteral(s) =
                                                        pp_prop.value.without_parentheses()
                                                    {
                                                        rule.set_pattern(s.value.as_str());
                                                    }
                                                } else if pp_k == Some("message") {
                                                    if let Expression::StringLiteral(s) =
                                                        pp_prop.value.without_parentheses()
                                                    {
                                                        rule.set_error_message(s.value.as_str());
                                                    }
                                                }
                                            }
                                        }
                                    } else if let Expression::StringLiteral(s) =
                                        p.value.without_parentheses()
                                    {
                                        rule.set_pattern(s.value.as_str());
                                    }
                                    node.validation_rules_mut().push(rule);
                                }
                            }
                        }
                        return Ok(());
                    }
                }
            }
        }

        if canonical_name == "source" {
            let src_url_opt: Option<Cow<'a, str>> = match val_opt {
                Some(JSXAttributeValue::StringLiteral(s)) => Some(Cow::Borrowed(s.value.as_str())),
                Some(JSXAttributeValue::ExpressionContainer(c)) => match &c.expression {
                    JSXExpression::StringLiteral(s) => Some(Cow::Borrowed(s.value.as_str())),
                    _ => {
                        if let Some(expr) = c.expression.as_expression() {
                            match expr.without_parentheses() {
                                Expression::StringLiteral(s) => {
                                    Some(Cow::Borrowed(s.value.as_str()))
                                }
                                Expression::ObjectExpression(obj) => {
                                    obj.properties.iter().find_map(|p| {
                                        if let ObjectPropertyKind::ObjectProperty(prop) = p {
                                            let pk = match &prop.key {
                                                PropertyKey::StaticIdentifier(id) => {
                                                    Some(id.name.as_str())
                                                }
                                                PropertyKey::Identifier(id) => {
                                                    Some(id.name.as_str())
                                                }
                                                PropertyKey::StringLiteral(s) => {
                                                    Some(s.value.as_str())
                                                }
                                                _ => None,
                                            };
                                            if pk == Some("uri")
                                                || pk == Some("url")
                                                || pk == Some("src")
                                            {
                                                if let Expression::StringLiteral(s) =
                                                    prop.value.without_parentheses()
                                                {
                                                    return Some(Cow::Borrowed(s.value.as_str()));
                                                }
                                            }
                                        }
                                        None
                                    })
                                }
                                Expression::CallExpression(call) => {
                                    let path = self.get_callee_path(&call.callee);
                                    if path.as_slice() == ["require"] {
                                        if let Some(first_arg) =
                                            call.arguments.first().and_then(|a| a.as_expression())
                                        {
                                            if let Expression::StringLiteral(s) =
                                                first_arg.without_parentheses()
                                            {
                                                Some(Cow::Borrowed(s.value.as_str()))
                                            } else {
                                                None
                                            }
                                        } else {
                                            None
                                        }
                                    } else {
                                        None
                                    }
                                }
                                Expression::Identifier(id) => self
                                    .image_import(id.name.as_str())
                                    .map(|path| Cow::Owned(path.to_owned())),
                                _ => None,
                            }
                        } else {
                            None
                        }
                    }
                },
                _ => None,
            };

            if let Some(src_url) = src_url_opt {
                let final_url = if node.r#type() == NodeType::Html {
                    Cow::Owned(aether_web_ssr::route::resolve_canonical_url(
                        &src_url,
                        &self.current_route_id(),
                    ))
                } else {
                    src_url
                };
                node.set_url(&*final_url);
                if matches!(node.r#type(), NodeType::Video | NodeType::Audio) {
                    node.set_media_src(&*final_url);
                }
                return Ok(());
            } else if let Some(JSXAttributeValue::ExpressionContainer(c)) = val_opt {
                if let Some(expr) = c.expression.as_expression() {
                    let proto_cel = self.to_proto_cel(expr);
                    push_binding(node, "url", proto_cel);
                    return Ok(());
                }
            }
        }

        if canonical_name == "camera" {
            if let Some(JSXAttributeValue::ExpressionContainer(c)) = val_opt {
                if let Some(expr) = c.expression.as_expression() {
                    let proto_cel = self.to_proto_cel(expr);
                    push_binding(node, "camera", proto_cel);
                    return Ok(());
                }
            }
        }

        if (canonical_name == "open" || canonical_name == "visible")
            && (node.r#type() == NodeType::Dialog || node.r#type() == NodeType::Drawer)
        {
            // A Drawer and a Dialog carry their visibility on different typed
            // fields (112 vs 108). Web SSR reads only `drawer_visible_key` for
            // `<Drawer>` (html.rs `"Drawer"` arm), so routing both through the
            // dialog fields left web drawers permanently hidden.
            let is_drawer = node.r#type() == NodeType::Drawer;
            // A string value is either a truth token (`open="true"`) or the
            // name of the state key that drives visibility (`open="isOpen"`),
            // exactly what `open={isOpen}` means below; it must not fall
            // through to the `<details open>` arm, which sets a different
            // field.
            let string_value: Option<&str> = match val_opt {
                Some(JSXAttributeValue::StringLiteral(s)) => Some(s.value.as_str()),
                Some(JSXAttributeValue::ExpressionContainer(c)) => {
                    match c.expression.as_expression().map(|e| e.get_inner_expression()) {
                        Some(Expression::StringLiteral(s)) => Some(s.value.as_str()),
                        _ => None,
                    }
                }
                _ => None,
            };
            let vis_opt = match (string_value, val_opt) {
                (Some(s), _) => attr_bool_token(s),
                (None, Some(JSXAttributeValue::ExpressionContainer(c))) => c
                    .expression
                    .as_expression()
                    .and_then(|expr| match expr.get_inner_expression() {
                        Expression::BooleanLiteral(b) => Some(b.value),
                        _ => None,
                    }),
                (None, None) => Some(true),
                _ => None,
            };
            if let (Some(key), None) = (string_value, vis_opt) {
                if is_drawer {
                    if !node.has_drawer_modal() {
                        node.set_drawer_modal(true);
                    }
                    node.set_drawer_visible_key(key);
                } else {
                    node.set_dialog_modal(true);
                    node.set_dialog_visible_key(key);
                }
                return Ok(());
            }

            if let Some(is_vis) = vis_opt {
                let key = if is_vis { "true" } else { "false" };
                if is_drawer {
                    if !node.has_drawer_modal() {
                        node.set_drawer_modal(true);
                    }
                    node.set_drawer_visible_key(key);
                } else {
                    node.set_dialog_modal(true);
                    node.set_dialog_visible_key(key);
                }
                return Ok(());
            } else if let Some(JSXAttributeValue::ExpressionContainer(c)) = val_opt {
                if let Some(expr) = c.expression.as_expression() {
                    if let Expression::Identifier(ident) = expr.without_parentheses() {
                        let target_key = self
                            .state_key_named(ident.name.as_str())
                            .map_or_else(|| ident.name.to_string(), str::to_owned);
                        if is_drawer {
                            node.set_drawer_visible_key(&target_key);
                        } else {
                            node.set_dialog_visible_key(&target_key);
                        }
                    }
                    let proto_cel = self.to_proto_cel(expr);
                    push_binding(node, "open", proto_cel);
                    return Ok(());
                }
            }
        }

        if canonical_name == "placeholderTextColor" {
            let color_opt = match val_opt {
                Some(JSXAttributeValue::StringLiteral(s)) => Some(s.value.as_str()),
                Some(JSXAttributeValue::ExpressionContainer(c)) => {
                    c.expression.as_expression().and_then(|expr| match expr.without_parentheses() {
                        Expression::StringLiteral(s) => Some(s.value.as_str()),
                        _ => None,
                    })
                }
                _ => None,
            };
            if let Some(s) = color_opt {
                let mut lv = LiteralValue::new();
                lv.set_string_value(s);
                node.component_props_mut().insert("placeholderTextColor", lv);
                return Ok(());
            }
        }

        if matches!(
            canonical_name,
            "confirmText" | "dismissText" | "primaryActionIcon" | "primaryActionLabel"
        ) {
            let str_opt = match val_opt {
                Some(JSXAttributeValue::StringLiteral(s)) => Some(Cow::Borrowed(s.value.as_str())),
                Some(JSXAttributeValue::ExpressionContainer(c)) => c
                    .expression
                    .as_expression()
                    .and_then(|expr| self.extract_static_expr_value(expr)),
                _ => None,
            };
            if let Some(s) = str_opt {
                let mut lv = LiteralValue::new();
                lv.set_string_value(&*s);
                node.component_props_mut().insert(canonical_name, lv);
                return Ok(());
            } else if let Some(JSXAttributeValue::ExpressionContainer(c)) = val_opt {
                if let Some(expr) = c.expression.as_expression() {
                    let proto_cel = self.to_proto_cel(expr);
                    push_binding(node, canonical_name, proto_cel);
                    return Ok(());
                }
            }
        }

        if canonical_name == "secureTextEntry" {
            let is_sec = match val_opt {
                Some(JSXAttributeValue::StringLiteral(s)) => attr_bool(s.value.as_str()),
                Some(JSXAttributeValue::ExpressionContainer(c)) => c
                    .expression
                    .as_expression()
                    .map(|expr| match expr.get_inner_expression() {
                        Expression::BooleanLiteral(b) => b.value,
                        Expression::StringLiteral(s) => attr_bool(s.value.as_str()),
                        Expression::NumericLiteral(n) => n.value != 0.0,
                        _ => true,
                    })
                    .unwrap_or(true),
                None => true,
                _ => true,
            };
            if is_sec {
                node.set_input_type(InputType::Password);
            }
            return Ok(());
        }

        if (canonical_name == "onChange"
            || canonical_name == "onChangeText"
            || canonical_name == "onValueChange"
            || canonical_name == "onInput")
            && (tag_name == "input"
                || tag_name == "textarea"
                || tag_name == "Input"
                || tag_name == "TextInput"
                || tag_name == "Switch"
                || tag_name == "Picker"
                || tag_name == "select"
                || tag_name == "Slider")
        {
            if let Some(JSXAttributeValue::ExpressionContainer(c)) = val_opt {
                if let Some(expr) = c.expression.as_expression() {
                    let binding = self.two_way_binding_key(expr, canonical_name);
                    // A `value` that is not the state the handler writes
                    // (`value={editorValue}` falling back to a template
                    // while `onChange` writes `customText`) is a one-way
                    // value: binding the control to the handler's key would
                    // render that key instead. The value lowers as the
                    // control's `value` binding and the handler as an
                    // ordinary action -- on every edit, as React's text
                    // `onChange` runs (the clients' `onChange` trigger is the
                    // commit: blur or Enter), so it lowers as `onInput`.
                    let is_slider = node.r#type() == layout_rust_proto::NodeType::Slider;
                    let existing_key = node.input_state_key().to_str().unwrap_or("").to_owned();
                    let slider_key_mismatch = is_slider
                        && matches!(
                            &binding,
                            Some(TwoWayBinding::Whole(key) | TwoWayBinding::Leading(key))
                                if (!existing_key.is_empty() && existing_key != *key)
                                    || self.walk.control_value.is_some_and(|value| {
                                        !self.slider_value_matches_key(value, key)
                                    })
                        );
                    let declined = slider_key_mismatch
                        || matches!(
                            &binding,
                            Some(TwoWayBinding::Whole(key) | TwoWayBinding::Leading(key))
                                if self.walk.control_value.is_some_and(|value| {
                                    !self.control_value_reads_key(value, key, tag_name)
                                })
                        );
                    if declined && canonical_name == "onChange" && !is_slider {
                        return self
                            .apply_attribute(node, tag_name, "onInput", val_opt, span_start);
                    }
                    let binding = if declined { None } else { binding };
                    match binding {
                        Some(TwoWayBinding::Whole(state_key)) => {
                            if node.input_state_key().is_empty() {
                                node.set_input_state_key(&state_key);
                            }
                            return Ok(());
                        }
                        // The binding stays, and the handler is emitted whole
                        // below as well. The runtime syncs the bound key
                        // before it runs the handler, so the handler's own
                        // store repeats the same value and the statements
                        // after it run.
                        Some(TwoWayBinding::Leading(state_key)) => {
                            if node.input_state_key().is_empty() {
                                node.set_input_state_key(&state_key);
                            }
                        }
                        None => {}
                    }
                }
            }
        }

        // `className` is read before the general path: a class list is text,
        // so a template literal and a `+` are both just the list written in
        // pieces. What folds becomes `class_selectors`; what genuinely
        // depends on state becomes `class_expr`, which the clients add to the
        // selectors rather than replacing them.
        if canonical_name == "className" {
            if let Some(JSXAttributeValue::ExpressionContainer(c)) = val_opt {
                if let Some(expr) = c.expression.as_expression() {
                    match self.resolve_class_list(expr) {
                        ClassList::Static(list) => {
                            self.apply_attribute_kv(node, canonical_name, &list, span_start);
                        }
                        ClassList::Dynamic(expr) => self.apply_class_expr(node, expr),
                        ClassList::StyleEntry(operand) => {
                            self.refuse_style_entry_class(node, &operand, span_start);
                        }
                    }
                    return Ok(());
                }
            }
        }

        let static_str = match val_opt {
            Some(JSXAttributeValue::StringLiteral(s)) => Some(Cow::Borrowed(s.value.as_str())),
            Some(JSXAttributeValue::Element(_)) | Some(JSXAttributeValue::Fragment(_)) => None,
            Some(JSXAttributeValue::ExpressionContainer(c)) => match &c.expression {
                JSXExpression::StringLiteral(s) => Some(Cow::Borrowed(s.value.as_str())),
                JSXExpression::NumericLiteral(n) => Some(number_text(n)),
                JSXExpression::BooleanLiteral(b) => Some(bool_text(b.value)),
                _ => {
                    if let Some(expr) = c.expression.as_expression() {
                        self.extract_static_expr_value(expr)
                            .or_else(|| {
                                if self.binds_number(node.as_view(), canonical_name) {
                                    return None;
                                }
                                self.static_number(expr, self.scope.view)
                                    .map(|n| Cow::Owned(n.to_string()))
                            })
                            .or_else(|| {
                                // A gesture attribute also takes the other literals
                                // `literal_json` reads.
                                aether_style_kv::gesture::is_gesture_attr(canonical_name)
                                    .then(|| literal_json(expr.without_parentheses()))
                                    .flatten()
                                    .map(|v| Cow::Owned(v.to_string()))
                            })
                    } else {
                        None
                    }
                }
            },
            None => Some(Cow::Borrowed("true")),
        };

        if let Some(s) = static_str {
            if is_event_handler_name(canonical_name) {
                // Text is never a handler, whatever form it took to get here.
                let value = val_opt.map(|_| &*s);
                self.reject_string_handler(
                    node.as_view(),
                    tag_name,
                    canonical_name,
                    value,
                    span_start,
                );
                return Ok(());
            }
            if matches!(canonical_name, "a11yLabel" | "a11yHint" | "alt" | "placeholder")
                && val_opt.is_some()
            {
                self.record_untranslated_attribute_literal(canonical_name, &s);
            }
            self.apply_attribute_kv(node, canonical_name, &s, span_start);
        } else if let Some(JSXAttributeValue::ExpressionContainer(c)) = val_opt {
            if let Some(expr) = c.expression.as_expression() {
                if is_event_handler_name(canonical_name) {
                    if matches!(canonical_name, "onDrag" | "onPinch" | "onRotate") {
                        // `onDrag={(x, y) => { setX(x); setY(y); }}` is
                        // entirely expressed by `GestureConfig.drag_x_key` /
                        // `drag_y_key`: the web gesture plugin and the mobile
                        // canvases read those keys and never dispatch an
                        // `onDrag` Action. The setters are recorded in source
                        // order (first = horizontal, second = vertical). When
                        // every statement is such a setter call, no Action is
                        // built — which also keeps lean apps free of an AE2101
                        // for arguments that are gesture deltas, not commands.
                        let mut setter_keys: Vec<String> = Vec::new();
                        let mut all_setters = true;
                        let mut record_setter = |e: &Expression<'a>, this: &Self| {
                            if let Expression::CallExpression(call) = e.without_parentheses() {
                                if let Expression::Identifier(id) =
                                    call.callee.without_parentheses()
                                {
                                    if let Some(k) = this.setter_key_named(id.name.as_str()) {
                                        setter_keys.push(k.to_owned());
                                        return true;
                                    }
                                }
                            }
                            false
                        };
                        if let Expression::ArrowFunctionExpression(arrow) =
                            expr.without_parentheses()
                        {
                            if let Some(body_expr) = arrow.body.as_expression() {
                                all_setters &= record_setter(body_expr, self);
                            } else {
                                // `arrow_single_expr` would return only the
                                // first statement of a block; every statement
                                // has to be seen to find the second setter.
                                for stmt in arrow_statements(arrow) {
                                    if let Statement::ExpressionStatement(s) = stmt {
                                        all_setters &= record_setter(&s.expression, self);
                                    } else {
                                        all_setters = false;
                                    }
                                }
                            }
                        } else {
                            all_setters = false;
                        }
                        // Written in place: replacing the whole GestureConfig
                        // here would erase an `on_long_press`/`on_double_tap`
                        // mirrored by an earlier attribute on the same node.
                        // `onPinch={(s) => setScale(s)}` and `onRotate={(deg) => setAngle(deg)}`
                        // name `GestureConfig.scale_key` / `rotation_key` the same way (§31.4).
                        match canonical_name {
                            "onPinch" => {
                                if let Some(k) = setter_keys.first() {
                                    node.gesture_mut().set_scale_key(k);
                                }
                            }
                            "onRotate" => {
                                if let Some(k) = setter_keys.first() {
                                    node.gesture_mut().set_rotation_key(k);
                                }
                            }
                            _ => {
                                if let Some(x_key) = setter_keys.first() {
                                    node.gesture_mut().set_drag_x_key(x_key);
                                }
                                if let Some(y_key) = setter_keys.get(1) {
                                    node.gesture_mut().set_drag_y_key(y_key);
                                }
                            }
                        }
                        if all_setters && !setter_keys.is_empty() {
                            return Ok(());
                        }
                    }
                    // Lowered in `actions.rs`; landed here by the one emit
                    // site. A handler that comes to nothing (`() => {}`, a
                    // capped batch, no script tier) has no Action at all.
                    if let Some(lowered) =
                        self.lower_handler(tag_name, canonical_name, expr, span_start)
                    {
                        self.record_drag_axis_trigger(canonical_name);
                        if Self::emit_action(node, canonical_name, lowered) {
                            let node_id = node.id().to_string();
                            self.report_unmerged_drag_end(&node_id, canonical_name, span_start);
                        }
                    }
                } else if canonical_name != "fallback"
                    && !(node.r#type() == NodeType::NativeView && canonical_name == "children")
                {
                    let proto_cel = self.to_proto_cel(expr);
                    if self.binds_style_field(node.as_view(), canonical_name) {
                        if cel_has_theme_ternary(&proto_cel.as_view()) {
                            let node_id = node.id().to_string();
                            let what = format!("`{canonical_name}`");
                            self.report_theme_ternary(&what, expr.span(), &node_id);
                        }
                        if cel_reads_media(&proto_cel.as_view()) {
                            let node_id = node.id().to_string();
                            let what = format!("`{canonical_name}`");
                            self.report_media_in_style(&what, expr.span(), &node_id);
                        }
                        // The same typed `StyleOverride` a `style={{...}}` entry lowers to.
                        if let Some((k1, k2)) = super::styles::dual_edge_style_keys(canonical_name)
                        {
                            if super::styles::cel_has_multi_token_string(&proto_cel.as_view()) {
                                // `paddingInline={on ? '8px 16px' : 4}`: no single
                                // edge carries two values, so it stays the
                                // string-keyed binding it was (web reads it).
                                push_binding(node, canonical_name, proto_cel);
                            } else {
                                push_style_binding(node, k1, proto_cel.clone());
                                push_style_binding(node, k2, proto_cel);
                            }
                        } else if let Some(edges) =
                            super::styles::quad_edge_style_keys(canonical_name)
                        {
                            if super::styles::cel_has_multi_token_string(&proto_cel.as_view()) {
                                push_binding(node, canonical_name, proto_cel);
                            } else {
                                for edge in edges {
                                    push_style_binding(node, edge, proto_cel.clone());
                                }
                            }
                        } else {
                            let style_key =
                                if node.r#type() == NodeType::Icon && canonical_name == "tint" {
                                    "color"
                                } else {
                                    canonical_name
                                };
                            push_style_binding(node, style_key, proto_cel);
                        }
                    } else {
                        self.report_undeclared_bound_prop(node, canonical_name, span_start);
                        let binding_key =
                            if matches!(canonical_name, "href" | "to" | "src" | "source")
                                || (canonical_name == "lazyTargetUrl"
                                    && node.r#type() == NodeType::LazyView)
                            {
                                "url"
                            } else if canonical_name == "attributed"
                                && node.r#type() == NodeType::Text
                            {
                                // `<Text attributed={msg} />`: the text and its runs
                                // as one runtime value (aether_common::attributed).
                                aether_common::constants::ATTR_ATTRIBUTED
                            } else if canonical_name == "text" && node.r#type() == NodeType::Text {
                                "value"
                            } else {
                                canonical_name
                            };
                        if node.r#type() == NodeType::Icon && canonical_name == "name" {
                            push_binding(node, "text", proto_cel.clone());
                        }
                        if node.r#type() == NodeType::Icon && canonical_name == "size" {
                            push_style_binding(node, "width", proto_cel.clone());
                            push_style_binding(node, "height", proto_cel.clone());
                            push_style_binding(node, "fontSize", proto_cel.clone());
                        }
                        push_binding(node, binding_key, proto_cel);
                    }
                }
            }
        }

        Ok(())
    }

    /// A node whose props belong to its own component -- an imported custom
    /// component, a native view -- rather than to one of the primitives.
    pub(super) fn is_custom_node(node: UINodeView<'_>) -> bool {
        is_component_node_type(node.r#type())
    }

    /// [`Self::is_custom_node`], or a primitive whose props are its
    /// component's own (`StatusBar`, `Slot`: the walk's
    /// `component_props_element`).
    pub(super) fn takes_component_props(&self, node: UINodeView<'_>) -> bool {
        self.walk.component_props_element || Self::is_custom_node(node)
    }

    /// Whether a bound attribute `name` on `node` is a style property: a
    /// [`StyleField`] key (`backgroundColor`, `width`, `opacity`, ...) or
    /// dual-edge shorthand (`paddingHorizontal`, `marginVertical`, ...) on a
    /// primitive. It lowers to a `StyleOverride`, as the same key in a
    /// `style` object does. A custom node's props are its component's own,
    /// and a drawer's `direction` is the edge it opens from, so both stay
    /// string-keyed bindings. A bound key outside the closed set (`flex`)
    /// also stays a binding, as the static attribute stays a component prop:
    /// the core does not style from it.
    fn binds_style_field(&self, node: UINodeView<'_>, name: &str) -> bool {
        let is_icon = node.r#type() == NodeType::Icon;
        if is_icon && (name == "color" || name == "tint") {
            return true;
        }
        let is_builtin_layout_slot =
            matches!(node.r#type(), NodeType::AppBar | NodeType::DialogActions | NodeType::Screen);
        (!self.takes_component_props(node) || is_icon || is_builtin_layout_slot)
            && !(name == "direction" && node.r#type() == NodeType::Drawer)
            && (aether_style_kv::style_field_for_key(name).is_some()
                || super::styles::dual_edge_style_keys(name).is_some()
                || super::styles::quad_edge_style_keys(name).is_some())
    }

    /// Whether a static attribute `name` with no typed home on `node` is a
    /// style property ([`Self::binds_style_field`], or the `flex` shorthand),
    /// written as the same entry in `style`. Not the names that mean something
    /// else where they get here: a `direction` its own row did not read as an
    /// axis, a table's HTML `border`, an SVG root's `opacity` (its own field,
    /// which a style would apply twice), and an icon's own props.
    fn is_static_style_attribute(&self, node: UINodeView<'_>, name: &str) -> bool {
        let names_something_else = match name {
            "direction" => true,
            "border" => node.semantic_tag() == SemanticTag::Table,
            "opacity" => node.r#type() == NodeType::Svg,
            _ => node.r#type() == NodeType::Icon,
        };
        !names_something_else
            && (self.binds_style_field(node, name)
                || (name == "flex" && !self.takes_component_props(node)))
    }

    /// Whether a number that is not a bare literal (`-8`, a module constant)
    /// given to `name` on `node` stays a binding: a style property
    /// (`marginTop`) and a component's own prop, which take it either way, and
    /// a `<Text text>`, which has no static home that renders.
    fn binds_number(&self, node: UINodeView<'_>, name: &str) -> bool {
        self.takes_component_props(node)
            || self.binds_style_field(node, name)
            || name == "flex"
            || (name == "text" && node.r#type() == NodeType::Text)
    }

    /// `value` is not a value the typed `attribute` takes on this primitive
    /// -- a word outside an enumerated attribute's vocabulary, or text that
    /// is not the number a numeric one takes: `error[AE1066]`, and the field
    /// is left unset -- never defaulted (D4) -- so `parity` and `strict` fail
    /// and `permissive` renders the client's default. `accepted` words the
    /// message ("primary, secondary, outline, ghost and destructive"; "whole
    /// numbers"). On a custom node the vocabulary is the component's own, so
    /// the value goes to `component_props` as written instead (it used to
    /// vanish there too).
    pub(super) fn refuse_attribute_value(
        &mut self,
        node: &mut UINodeMut<'_>,
        attribute: &str,
        value: &str,
        accepted: &str,
        span_start: u32,
    ) {
        if self.takes_component_props(node.as_view()) {
            if node.r#type() == NodeType::Icon && attribute == "size" {
                let mut ls = node.layout_style_mut();
                aether_style_kv::write_dimension_value(value, || ls.width_mut());
                aether_style_kv::write_dimension_value(value, || ls.height_mut());
                let mut ts = ls.text_style_mut();
                aether_style_kv::write_dimension_value(value, || ts.font_size_mut());
                // A dp size that is one of the named icon sizes is that size too
                // (`size={24}` is `size="lg"`), as Kotlin's `Modifier.size(24.dp)`.
                if let Some(named) = icon_component_size(value) {
                    node.set_size(named);
                }
                return;
            }
            let mut lv = LiteralValue::new();
            lv.set_string_value(value);
            node.component_props_mut().insert(attribute, lv);
            return;
        }
        self.report_unknown_attribute_value(node, attribute, value, accepted, span_start);
    }

    /// `error[AE1066]`: `value` is not one of the words (or the kind of
    /// number) typed `attribute` takes, `accepted`; nothing is written.
    pub(super) fn report_unknown_attribute_value(
        &mut self,
        node: &UINodeMut<'_>,
        attribute: &str,
        value: &str,
        accepted: &str,
        span_start: u32,
    ) {
        let span = self.resolve_source_span(span_start as usize, 0);
        let node_id = node.id().to_string();
        let mut diag = AetherDiagnostic::error_code(
            DiagnosticCode::UnknownAttributeValue,
            format!("`{attribute}=\"{value}\"` is not a value `{attribute}` takes; the values are {accepted}."),
            self.walk.file_path.to_string_lossy().to_string(),
        )
        .with_explanation(UNKNOWN_ATTRIBUTE_VALUE_EXPLANATION)
        .with_span(span);
        if !node_id.is_empty() {
            diag = diag.with_node_id(node_id);
        }
        // `size="default"`: the word for what leaving the attribute out gives.
        if value == "default" {
            let removal = crate::fix::default_attribute_removal(
                self.module().source,
                span_start as usize,
                attribute,
            );
            if let Some(edit) = removal {
                diag = diag
                    .with_suggested_fix(format!(
                        "Leave `{attribute}` out: without it the primitive uses its default."
                    ))
                    .with_replacement(edit.start_offset, edit.end_offset, edit.replacement_text);
            }
        }
        self.push_diagnostic_once(diag);
    }

    /// Attributes that are untyped *by design* and must not raise AE1049.
    ///
    /// `data-*` is application-owned payload the schema deliberately does not model,
    /// and `ae-*` is a framework directive namespace consumed before lowering. The
    /// named keys are Google-internal logging escape hatches that carry opaque blobs.
    ///
    /// Note `aria-*` is deliberately NOT exempt: the attributes with a typed home are
    /// rewritten to their typed spelling earlier (e.g. `aria-hidden` -> `a11yHidden`
    /// in `apply_attribute`), so any `aria-*` still reaching the catch-all genuinely
    /// has no field and genuinely is dropped on mobile.
    pub(super) fn is_intentionally_untyped_attribute(name: &str) -> bool {
        name.starts_with("data-")
            || name.starts_with("ae-")
            || matches!(name, "client-logging-properties" | "maps-logging-properties")
    }

    /// AE1049: an attribute with no row in the attribute table (or a form
    /// attribute whose row *is* the passthrough) landed in one of the two
    /// untyped string maps. This is the attribute-side counterpart to AE1048.
    ///
    /// The two maps are not equally bad, so the message distinguishes them:
    ///   * `component_props`  - read by Android, iOS and SSR, but untyped and unenforced.
    ///   * `html_passthrough` - read by SSR only. **Neither mobile client reads it**, so the
    ///     attribute is silently dropped on Android and iOS entirely.
    pub(super) fn report_untyped_attribute(
        &mut self,
        key: &str,
        went_to_html_passthrough: bool,
        span_start: u32,
        node_id: &str,
    ) {
        if Self::is_intentionally_untyped_attribute(key) {
            return;
        }
        let span = self.resolve_source_span(span_start as usize, 0);
        let file_path_str = self.walk.file_path.to_string_lossy();
        let (map_name, consequence) = if went_to_html_passthrough {
            (
                "html_passthrough",
                "Only web SSR reads html_passthrough. Android and iOS have an accessor for it but no call sites, so this attribute is dropped entirely on both mobile platforms.",
            )
        } else {
            (
                "component_props",
                "component_props is an untyped string map. Mobile clients can read it, but the key is not part of the schema, so nothing guarantees the client and the transcoder agree on its spelling or its value format.",
            )
        };
        self.sink.push(
            AetherDiagnostic::warning_code(
                DiagnosticCode::UntypedAttributeDropped,
                &format!(
                    "Attribute '{}' has no strongly typed UINode mapping and was emitted to {}.",
                    key, map_name
                ),
                &*file_path_str,
            )
            .with_span(span)
            .with_node_id(node_id)
            .with_explanation(consequence)
            .with_suggested_fix(
                "Use an equivalent typed attribute if one exists. Otherwise file a schema gap: add a typed field to layout.proto, a row in the compiler's attribute table (attr_table.rs), and client support.",
            ),
        );
    }

    /// `sandbox="..."` on an embedded frame: HTML's tokens, ASCII
    /// case-insensitive, de-duplicated and written lower-case in source
    /// order, or the whole value `none`/`false`, which the web SSR reads as
    /// "no sandbox" on a trusted route. Anything else is AE1064 (an error:
    /// a misspelt `allow-same-origin` moves a trust boundary) and is left
    /// out of the value; with nothing recognised the attribute is dropped
    /// and the platform's default sandbox applies. The valueless form
    /// (`<iframe sandbox />`, HTML's "every restriction") arrives as the
    /// text `true` and is reported the same way: the protocol has no
    /// spelling for an empty allowance set.
    pub(super) fn apply_sandbox_attribute(
        &mut self,
        node: &mut UINodeMut<'_>,
        value: &str,
        span_start: u32,
    ) {
        let trimmed = value.trim();
        if trimmed.eq_ignore_ascii_case("none") || trimmed.eq_ignore_ascii_case("false") {
            node.set_sandbox(&trimmed.to_ascii_lowercase());
            return;
        }
        let mut kept: Vec<String> = Vec::new();
        let mut unknown: Vec<&str> = Vec::new();
        for token in trimmed.split_ascii_whitespace() {
            let lower = token.to_ascii_lowercase();
            if Self::SANDBOX_TOKENS.contains(&lower.as_str()) {
                if !kept.contains(&lower) {
                    kept.push(lower);
                }
            } else {
                unknown.push(token);
            }
        }
        if !unknown.is_empty() || kept.is_empty() {
            let outcome = if kept.is_empty() {
                "nothing recognised was left, so the attribute was dropped and the platform's default sandbox applies".to_string()
            } else {
                format!("the value was written as '{}'", kept.join(" "))
            };
            let message = if unknown.is_empty() {
                format!("Attribute 'sandbox' names no token ('{}'); {}.", value, outcome)
            } else {
                format!(
                    "Attribute 'sandbox' has {} HTML does not define ({}); {}.",
                    if unknown.len() == 1 { "a token" } else { "tokens" },
                    unknown.iter().map(|t| format!("'{}'", t)).collect::<Vec<_>>().join(", "),
                    outcome
                )
            };
            let span = self.resolve_source_span(span_start as usize, "sandbox".len());
            let file_path_str = self.walk.file_path.to_string_lossy();
            let node_id = node.id().to_string();
            self.sink.push(
                AetherDiagnostic::error_code(DiagnosticCode::UnknownSandboxToken, &message, &*file_path_str)
                    .with_span(span)
                    .with_node_id(&node_id)
                    .with_explanation(
                        "The `sandbox` attribute only accepts standard HTML sandbox allowlist tokens or `\"none\"`. Unknown tokens, bare `sandbox`, or empty values are rejected to prevent accidental security misconfigurations.",
                    )
                    .with_suggested_fix(&format!(
                        "List the allowances from: {}. Write sandbox=\"none\" to embed a trusted frame without a sandbox.",
                        Self::SANDBOX_TOKENS.join(" ")
                    )),
            );
        }
        if !kept.is_empty() {
            let dangerous: Vec<&str> = kept
                .iter()
                .map(|t| t.as_str())
                .filter(|t| {
                    !aether_common::constants::is_untrusted_safe_sandbox_token(t)
                        && (!self.opts.trusted || *t != "allow-same-origin")
                })
                .collect();
            if !dangerous.is_empty() {
                let span = self.resolve_source_span(span_start as usize, "sandbox".len());
                let file = self.walk.file_path.to_string_lossy();
                let node_id = node.id().to_string();
                let safe_list = aether_common::constants::UNTRUSTED_SAFE_SANDBOX_TOKENS.join(" ");
                let msg = format!(
                    "Attribute 'sandbox' includes unsafe/restricted token(s) ({}); untrusted routes allow only {}.",
                    dangerous.join(", "),
                    safe_list
                );
                self.sink.push(
                    AetherDiagnostic::warning_code(DiagnosticCode::UnsafeSandboxToken, &msg, &*file)
                        .with_span(span)
                        .with_node_id(&node_id)
                        .with_explanation("Top-navigation, popup-escape, storage-access, and untrusted `allow-same-origin` tokens weaken frame isolation and are stripped on untrusted routes.")
                        .with_suggested_fix(&format!(
                            "Restrict `sandbox` to safe tokens ({safe_list}) or ensure the route is marked trusted."
                        )),
                );
            }
            node.set_sandbox(&kept.join(" "));
        }
    }

    /// A static attribute: the row for `name` in the attribute table decides
    /// how the text is read and what a value outside its kind is; a name with
    /// no row takes the untyped policy. The value is text whatever form it
    /// took in the source (a string literal, a folded `{expr}`, a number, a
    /// boolean); a valueless attribute arrives as the text `"true"` (the
    /// `None` arm of `static_str_owned` in `apply_attribute`).
    pub(super) fn apply_attribute_kv(
        &mut self,
        node: &mut UINodeMut<'_>,
        name: &str,
        value: &str,
        span_start: u32,
    ) {
        let attr = StaticAttr { name, value, span_start };
        if self.apply_native_view_prop(node, attr) {
            return;
        }
        // Gesture physics (STATE_SEMANTICS.md §31): bounds, snap points, release spring, scale
        // limits and the scale / rotation / snap-index keys, written in place on the node's
        // `GestureConfig` so drag keys from `onDrag` survive.
        if aether_style_kv::gesture::is_gesture_attr(name) {
            let outcome =
                aether_style_kv::gesture::apply_gesture_attr(&mut node.gesture_mut(), name, value);
            if let Some(outcome @ aether_style_kv::StyleKvOutcome::Rejected { .. }) = outcome {
                let nid = node.id().to_string();
                self.report_style_outcome(
                    outcome,
                    name,
                    value,
                    span_start,
                    span_start + name.len() as u32,
                    &nid,
                );
            }
            return;
        }
        // Mount / unmount transition endpoints (STATE_SEMANTICS.md §17.4): `enterFrom={{...}}`
        // and `exitTo={{...}}` style objects, folded to JSON.
        if matches!(name, "enterFrom" | "exitTo") {
            let pairs: Option<Vec<(String, String)>> =
                serde_json::from_str::<serde_json::Value>(value).ok().and_then(|v| {
                    v.as_object().map(|o| {
                        o.iter()
                            .map(|(k, v)| {
                                let text = match v {
                                    serde_json::Value::String(s) => s.clone(),
                                    other => other.to_string(),
                                };
                                (k.clone(), text)
                            })
                            .collect()
                    })
                });
            match pairs.map(|p| aether_style_kv::transition::parse_endpoints(&p)) {
                Some(Ok(endpoints)) => aether_style_kv::transition::apply_endpoints(
                    &mut node.animation_mut(),
                    &endpoints,
                    name == "exitTo",
                ),
                _ => {
                    let nid = node.id().to_string();
                    self.report_style_outcome(
                        aether_style_kv::StyleKvOutcome::Rejected {
                            accepts: aether_style_kv::transition::ENDPOINTS_ACCEPTS,
                        },
                        name,
                        value,
                        span_start,
                        span_start + name.len() as u32,
                        &nid,
                    );
                }
            }
            return;
        }
        match attr_table::lookup(name) {
            Some(Set::Text(write)) => write(node, value),
            // `alt=""` and a bare `alt` (the text "true") are both HTML's bare
            // form, and neither is the word "true".
            Some(Set::BareText { bare, set }) => {
                set(node, if value.is_empty() || value == "true" { bare } else { value })
            }
            Some(Set::Bool(write)) => write(node, attr_bool(value)),
            Some(Set::Int(write)) => match value.parse::<i32>() {
                Ok(n) => write(node, n),
                Err(_) => {
                    self.refuse_attribute_value(node, name, value, "whole numbers", span_start)
                }
            },
            Some(Set::Number(write)) => match value.parse::<f64>() {
                Ok(n) => write(node, n),
                Err(_) => self.refuse_attribute_value(node, name, value, "numbers", span_start),
            },
            Some(Set::Number32(write)) => match value.parse::<f32>() {
                Ok(n) => write(node, n),
                Err(_) => self.refuse_attribute_value(node, name, value, "numbers", span_start),
            },
            Some(Set::Enum(vocab)) => match vocab.write_for(value) {
                Some(write) => write(node, value),
                None => {
                    self.refuse_attribute_value(node, vocab.name, value, vocab.accepted, span_start)
                }
            },
            Some(Set::Custom(apply)) => apply(self, node, attr),
            None => self.apply_untyped_attribute(node, attr),
        }
    }

    /// A static attribute on a `NATIVE_VIEW` whose package has a manifest
    /// (native_views/README.md §2): a declared prop is the node's own
    /// (`component_props`) whatever the attribute table says about the name
    /// elsewhere, typed as declared -- `loop="true"` is a boolean,
    /// `playbackSpeed="2"` a number -- and a value outside the declared type
    /// is `error[AE1066]`, left unset. Returns false for a name the manifest
    /// doesn't declare (`id`, layout, style), which takes the table.
    pub(super) fn apply_native_view_prop(
        &mut self,
        node: &mut UINodeMut<'_>,
        attr: StaticAttr<'_>,
    ) -> bool {
        use aether_web_ssr::native_views::NativeViewPropType as Ty;
        if node.r#type() != NodeType::NativeView {
            return false;
        }
        let component = node.custom_type().to_str().unwrap_or("").to_string();
        let Some(schema) = aether_web_ssr::native_views::native_view_schema(&component) else {
            return false;
        };
        let Some(ty) = schema.props.get(attr.name) else {
            return false;
        };
        let mut lv = LiteralValue::new();
        let accepted: Option<String> = match ty {
            Ty::String | Ty::Other => {
                lv.set_string_value(attr.value);
                None
            }
            Ty::Number => match attr.value.trim().parse::<f64>() {
                Ok(n) if n.is_finite() => {
                    lv.set_double_value(n);
                    None
                }
                _ => Some("numbers".to_string()),
            },
            Ty::Integer => match attr.value.trim().parse::<i64>() {
                Ok(n) => {
                    lv.set_int_value(n);
                    None
                }
                Err(_) => Some("whole numbers".to_string()),
            },
            Ty::Boolean => match attr.value {
                "true" | "" => {
                    lv.set_bool_value(true);
                    None
                }
                "false" => {
                    lv.set_bool_value(false);
                    None
                }
                _ => Some("true and false".to_string()),
            },
            Ty::Enum(values) => {
                if values.iter().any(|v| v == attr.value) {
                    lv.set_string_value(attr.value);
                    None
                } else {
                    Some(values.join(", "))
                }
            }
        };
        match accepted {
            None => {
                node.component_props_mut().insert(attr.name, lv);
            }
            Some(accepted) => {
                let span = self.resolve_source_span(attr.span_start as usize, 0);
                let node_id = node.id().to_string();
                let mut diag = AetherDiagnostic::error_code(
                    DiagnosticCode::UnknownAttributeValue,
                    format!(
                        "`{}=\"{}\"` is not a value <{component}>'s `{}` takes ({}); the values are {accepted}.",
                        attr.name, attr.value, attr.name, schema.package
                    ),
                    self.walk.file_path.to_string_lossy().to_string(),
                )
                .with_explanation(UNKNOWN_ATTRIBUTE_VALUE_EXPLANATION)
                .with_span(span);
                if !node_id.is_empty() {
                    diag = diag.with_node_id(node_id);
                }
                self.push_diagnostic_once(diag);
            }
        }
        true
    }

    /// A name with no row in the table. `data-*` is application-owned
    /// payload; an HTML attribute goes to the web's passthrough and is
    /// reported (`AE1049`), since no mobile client reads that map; anything
    /// else that is not a reserved word is a prop of the component's own,
    /// and a string prop stays a string (D5): `zip="02134"` is the text
    /// 02134, not the number 2134. Every client reads that map as text
    /// anyway, so nothing is lost by not guessing.
    pub(super) fn apply_untyped_attribute(
        &mut self,
        node: &mut UINodeMut<'_>,
        attr: StaticAttr<'_>,
    ) {
        if let Some(suffix) = attr.name.strip_prefix("data-") {
            node.data_attributes_mut().insert(suffix, attr.value);
        } else if is_html_attribute(attr.name) {
            let mut lv = LiteralValue::new();
            lv.set_string_value(attr.value);
            let node_id = node.id().to_string();
            node.html_passthrough_mut().insert(attr.name, lv);
            self.report_untyped_attribute(attr.name, true, attr.span_start, &node_id);
        } else if !is_reserved_word(attr.name) {
            if node.r#type() == NodeType::Icon && (attr.name == "color" || attr.name == "tint") {
                let mut ls = node.layout_style_mut();
                let mut ts = ls.text_style_mut();
                aether_style_kv::write_color_value(attr.value, || ts.color_mut());
            }
            if self.is_static_style_attribute(node.as_view(), attr.name) {
                self.apply_static_style_attribute(node, attr);
                return;
            }
            self.report_undeclared_native_view_prop(node, &attr);
            let mut lv = LiteralValue::new();
            lv.set_string_value(attr.value);
            node.component_props_mut().insert(attr.name, lv);
        }
    }

    // -----------------------------------------------------------------------
    // The `Set::Custom` rows: attributes whose value means a node-type
    // dispatch, a change of compiler state, or a finding that is not AE1066.
    // -----------------------------------------------------------------------

    /// `<Icon fill="outline|filled">`: the typed `icon_fill`, which variant of
    /// the glyph every platform draws. Any other word is `error[AE1066]`.
    pub(super) fn icon_fill_attribute(&mut self, node: &mut UINodeMut<'_>, attr: StaticAttr<'_>) {
        use layout_rust_proto::IconFill;
        match attr.value {
            "outline" => node.set_icon_fill(IconFill::Outline),
            "filled" => node.set_icon_fill(IconFill::Filled),
            other => self.report_unknown_attribute_value(
                node,
                "fill",
                other,
                "outline and filled (on an icon)",
                attr.span_start,
            ),
        }
    }

    /// `<Icon filled>`: shorthand for `fill="filled"`; `filled={false}` sets
    /// nothing. Off an icon the name is no attribute of ours.
    pub(super) fn icon_filled_attribute(&mut self, node: &mut UINodeMut<'_>, attr: StaticAttr<'_>) {
        if node.r#type() != NodeType::Icon {
            return self.apply_untyped_attribute(node, attr);
        }
        match attr.value {
            "true" | "" => node.set_icon_fill(layout_rust_proto::IconFill::Filled),
            "false" => {}
            other => self.report_unknown_attribute_value(
                node,
                "filled",
                other,
                "true and false",
                attr.span_start,
            ),
        }
    }

    /// Marks a semantic `<hr>` / `<Divider>` as a vertical separator: adds
    /// `.ae-divider-vertical`, `role="separator"`, and `aria-orientation="vertical"`.
    fn set_divider_vertical(node: &mut UINodeMut<'_>) {
        if !node
            .class_selectors()
            .iter()
            .any(|c| c.to_str().ok() == Some(aether_common::constants::CLASS_DIVIDER_VERTICAL))
        {
            node.class_selectors_mut().push(aether_common::constants::CLASS_DIVIDER_VERTICAL);
        }
        node.set_a11y_role("separator");
        let mut lv = LiteralValue::new();
        lv.set_string_value("vertical");
        node.html_passthrough_mut().insert("aria-orientation", lv);
    }

    /// `<Divider orientation="vertical" | "horizontal">`: sets vertical separator
    /// classes and ARIA attributes when `"vertical"`; `"horizontal"` is the default.
    /// Off an `<hr>` / `<Divider>` the name is no attribute of ours.
    pub(super) fn divider_orientation_attribute(
        &mut self,
        node: &mut UINodeMut<'_>,
        attr: StaticAttr<'_>,
    ) {
        if node.semantic_tag() != SemanticTag::Hr {
            return self.apply_untyped_attribute(node, attr);
        }
        match attr.value {
            "vertical" => Self::set_divider_vertical(node),
            "horizontal" => {}
            other => self.report_unknown_attribute_value(
                node,
                "orientation",
                other,
                "horizontal and vertical",
                attr.span_start,
            ),
        }
    }

    /// `<Divider vertical>`: boolean shorthand for `orientation="vertical"`.
    /// `vertical={false}` sets nothing. Off an `<hr>` / `<Divider>` the name
    /// is no attribute of ours.
    pub(super) fn divider_vertical_attribute(
        &mut self,
        node: &mut UINodeMut<'_>,
        attr: StaticAttr<'_>,
    ) {
        if node.semantic_tag() != SemanticTag::Hr {
            return self.apply_untyped_attribute(node, attr);
        }
        match attr.value {
            "true" | "" => Self::set_divider_vertical(node),
            "false" => {}
            other => self.report_unknown_attribute_value(
                node,
                "vertical",
                other,
                "true and false",
                attr.span_start,
            ),
        }
    }

    /// `id`: a `ref` parsed earlier on this element already pointed at the
    /// node's id, which may have been synthesised. Re-point it now that the
    /// author-supplied id is known, so the resolution stays in compiler state
    /// instead of riding on the node.
    pub(super) fn id_attribute(&mut self, node: &mut UINodeMut<'_>, attr: StaticAttr<'_>) {
        let prev_id = node.id().to_str().unwrap_or("").to_string();
        node.set_id(attr.value);
        self.link_scroll_view_id(node, attr.value);
        self.span_table.record_explicit_id(attr.value, self.walk.node_ids);
        if !prev_id.is_empty() && prev_id != attr.value {
            self.repoint_refs(&prev_id, attr.value);
        }
    }

    /// `src` / `url` / `href` / `to`: the node's URL -- resolved against the
    /// current route on an HTML node -- and a video's media source as well.
    pub(super) fn url_attribute(&mut self, node: &mut UINodeMut<'_>, attr: StaticAttr<'_>) {
        if node.r#type() == NodeType::Html {
            let resolved =
                aether_web_ssr::route::resolve_canonical_url(attr.value, &self.current_route_id());
            node.set_url(&resolved);
        } else {
            node.set_url(attr.value);
        }
        if node.r#type() == NodeType::Video {
            node.set_media_src(attr.value);
        }
    }

    /// `lazyTargetUrl` on a `LazyView`: the route it loads, in the typed `url`,
    /// which is the only place Android and iOS look for it (the SSR reads `url`
    /// too). On any other element it is the component's own prop.
    pub(super) fn lazy_target_url_attribute(
        &mut self,
        node: &mut UINodeMut<'_>,
        attr: StaticAttr<'_>,
    ) {
        if node.r#type() == NodeType::LazyView {
            node.set_url(attr.value);
        } else {
            self.apply_untyped_attribute(node, attr);
        }
    }

    /// `direction` / `anchor` / `side` / `placement` / `edge` on a drawer
    /// (field 113): the web-facing token set the SSR `CLASS_DRAWER-{dir}`
    /// class and the mobile registries key on. `direction` on a `Stack` or
    /// `ScrollView` is its flex axis instead (see [`Self::layout_direction`]).
    /// On any other node the words are the component's own and take the
    /// untyped policy.
    pub(super) fn drawer_edge(&mut self, node: &mut UINodeMut<'_>, attr: StaticAttr<'_>) {
        if node.r#type() != NodeType::Drawer {
            if attr.name == "direction" && Self::layout_direction(node, attr.value) {
                return;
            }
            return self.apply_untyped_attribute(node, attr);
        }
        let edge = match attr.value {
            "start" | "leading" => "start",
            "end" | "trailing" => "end",
            other => other,
        };
        node.set_drawer_direction(edge);
    }

    /// `direction="horizontal" | "vertical"` (or any word
    /// `aether_style_kv::parse_direction` reads, e.g. `row`) on a
    /// `Stack` or `ScrollView`: `layout_style.direction`, the axis the layout
    /// solver, SSR and both mobile renderers read. Before this it fell to
    /// `component_props`, which none of them read, so a documented
    /// `<ScrollView direction="horizontal">` laid out vertically.
    ///
    /// An inline `flexDirection` wins, as inline style wins over an
    /// attribute in CSS: the element lowering clears the element-implied
    /// default (`HStack`, `tr`, ...) before the attributes, so a direction
    /// already set here can only have come from the style, and a style read
    /// after this overwrites it. Returns false (the attribute stays untyped,
    /// as before) on any other node or an unrecognized word.
    fn layout_direction(node: &mut UINodeMut<'_>, value: &str) -> bool {
        if !is_stack_layout(node.r#type()) && node.r#type() != NodeType::ScrollView {
            return false;
        }
        let Some(axis) = aether_style_kv::parse_direction(value) else {
            return false;
        };
        // Spelled as `flexDirection` lowers (`aether_style_kv`): the canonical
        // axis word, with a `-reverse` order in `flex_reverse`.
        if node.layout_style().direction().is_unset() {
            let reverse = value.trim().to_ascii_lowercase().ends_with("-reverse");
            let mut ls = node.layout_style_mut();
            ls.set_direction(if axis.is_horizontal() {
                layout_rust_proto::StackDirection::Horizontal
            } else {
                layout_rust_proto::StackDirection::Vertical
            });
            ls.set_flex_reverse(reverse);
        }
        true
    }

    /// `scope` on a header cell: one of HTML's four scopes, ASCII
    /// case-insensitive, with the ARIA role it implies; anything else is
    /// `AE1045` (a warning: the cell still renders) and is discarded.
    pub(super) fn table_header_scope(&mut self, node: &mut UINodeMut<'_>, attr: StaticAttr<'_>) {
        use layout_rust_proto::TableHeaderScope;
        let (role, scope) = match attr.value.to_ascii_lowercase().as_str() {
            "row" => ("rowheader", TableHeaderScope::Row),
            "col" => ("columnheader", TableHeaderScope::Col),
            "rowgroup" => ("rowheader", TableHeaderScope::RowGroup),
            "colgroup" => ("columnheader", TableHeaderScope::ColGroup),
            _ => {
                let span = self.resolve_source_span(attr.span_start as usize, 0);
                let file_path_str = self.walk.file_path.display().to_string();
                let diag = AetherDiagnostic::warning_code(
                    DiagnosticCode::InvalidTableHeaderScope,
                    &format!("`scope=\"{}\"` is not a valid table header scope.", attr.value),
                    &*file_path_str,
                )
                .with_explanation(
                    "Header cells only accept four scopes: \"row\", \"col\", \"rowgroup\", or \"colgroup\". Unrecognized values are discarded.",
                )
                .with_suggested_fix(
                    "Use one of the standard scopes: scope=\"col\", scope=\"row\", scope=\"colgroup\", or scope=\"rowgroup\".",
                );
                self.sink.push(diag.with_span(span));
                return;
            }
        };
        node.set_a11y_role(role);
        node.table_cell_mut().set_scope(scope);
    }

    /// `colspan` / `rowspan`: a positive whole number; anything else is
    /// `AE1046` (a warning: the span defaults to 1) and is not written.
    pub(super) fn table_cell_span(&mut self, node: &mut UINodeMut<'_>, attr: StaticAttr<'_>) {
        match attr.value.trim().parse::<u32>() {
            Ok(span) if span >= 1 => {
                if attr.name == "colspan" {
                    node.table_cell_mut().set_column_span(span);
                } else {
                    node.table_cell_mut().set_row_span(span);
                }
            }
            _ => {
                let span = self.resolve_source_span(attr.span_start as usize, 0);
                let file_path_str = self.walk.file_path.display().to_string();
                let diag = AetherDiagnostic::warning_code(
                    DiagnosticCode::InvalidTableCellSpan,
                    &format!("`{}=\"{}\"` is not a valid span. A cell span must be a positive integer.", attr.name, attr.value),
                    &*file_path_str,
                )
                .with_explanation(
                    "Table cells can only span one or more rows or columns. Invalid or non-positive spans default to 1.",
                )
                .with_suggested_fix(&format!("Use a positive integer: {}=\"2\".", attr.name));
                self.sink.push(diag.with_span(span));
            }
        }
    }

    /// `action`, `method`, `formAction`, `formMethod`, `formTarget`: form
    /// attributes the web reads as written and no mobile client has a field
    /// for, which `AE1049` says. The lower-case HTML spellings (`formaction`,
    /// `formmethod`, `formtarget`) are folded onto these names by the alias
    /// map in `apply_attribute`. (`encType` / `formEncType` / `formenctype`
    /// map to the strongly typed `UINode.form_enc_type` field instead.)
    pub(super) fn form_passthrough(&mut self, node: &mut UINodeMut<'_>, attr: StaticAttr<'_>) {
        if matches!(attr.name, "action" | "formAction")
            && !self.form_action_allowed(attr.name, attr.value, attr.span_start)
        {
            return;
        }
        let mut lv = LiteralValue::new();
        lv.set_string_value(attr.value);
        node.html_passthrough_mut().insert(attr.name, lv);
        let node_id = node.id().to_string();
        self.report_untyped_attribute(attr.name, true, attr.span_start, &node_id);
    }

    /// `noValidate` / `formNoValidate`: the same passthrough, as a boolean.
    pub(super) fn no_validate_passthrough(
        &mut self,
        node: &mut UINodeMut<'_>,
        attr: StaticAttr<'_>,
    ) {
        let mut lv = LiteralValue::new();
        lv.set_bool_value(attr_bool(attr.value));
        node.html_passthrough_mut().insert(attr.name, lv);
        let node_id = node.id().to_string();
        self.report_untyped_attribute(attr.name, true, attr.span_start, &node_id);
    }

    /// `step`: a number, or the word `any` -- an explicit zero is how "no
    /// granularity" is spelled on the wire (see `value_step` in
    /// layout.proto).
    pub(super) fn step_attribute(&mut self, node: &mut UINodeMut<'_>, attr: StaticAttr<'_>) {
        if attr.value == "any" {
            node.set_value_step(0.0);
        } else if let Ok(n) = attr.value.parse::<f64>() {
            node.set_value_step(n);
        } else {
            self.refuse_attribute_value(
                node,
                "step",
                attr.value,
                "a number or any",
                attr.span_start,
            );
        }
    }

    /// `type` is overloaded across three unrelated elements: `<button type>`
    /// picks a form action, `<input type>` picks a widget, and `<ol type>` /
    /// `<ul type>` pick a marker glyph. The list meaning is disambiguated on
    /// `semantic_tag` (set at node creation, before any attribute is
    /// applied), not on NodeType: both lists lower to NodeType::Stack. No
    /// node is both a list and a button or an input, so the list branch can
    /// return early. On anything else (`<source>`, `<link>`, `<style>`)
    /// `type` is a MIME type or a keyword the web reads as written.
    pub(super) fn type_attribute(&mut self, node: &mut UINodeMut<'_>, attr: StaticAttr<'_>) {
        let StaticAttr { value, span_start, .. } = attr;
        if matches!(node.semantic_tag(), SemanticTag::Ol | SemanticTag::Ul) {
            use layout_rust_proto::ListMarkerStyle;
            let style = match value {
                "1" => Some(ListMarkerStyle::Decimal),
                "a" => Some(ListMarkerStyle::LowerAlpha),
                "A" => Some(ListMarkerStyle::UpperAlpha),
                "i" => Some(ListMarkerStyle::LowerRoman),
                "I" => Some(ListMarkerStyle::UpperRoman),
                "disc" => Some(ListMarkerStyle::Disc),
                "circle" => Some(ListMarkerStyle::Circle),
                "square" => Some(ListMarkerStyle::Square),
                "none" => Some(ListMarkerStyle::None),
                _ => {
                    self.refuse_attribute_value(
                        node,
                        "type",
                        value,
                        "1, a, A, i, I, disc, circle, square and none (on a list)",
                        span_start,
                    );
                    None
                }
            };
            if let Some(style) = style {
                node.list_marker_mut().set_style(style);
            }
            return;
        }
        if node.r#type() == NodeType::Button {
            use layout_rust_proto::ButtonType;
            match value {
                "submit" => node.set_button_type(ButtonType::Submit),
                "reset" => node.set_button_type(ButtonType::Reset),
                "button" => node.set_button_type(ButtonType::Button),
                _ => self.refuse_attribute_value(
                    node,
                    "type",
                    value,
                    "submit, reset and button (on a button)",
                    span_start,
                ),
            }
            return;
        }
        if matches!(
            node.r#type(),
            NodeType::Checkbox | NodeType::RadioButton | NodeType::Slider | NodeType::DatePicker
        ) {
            return;
        }
        if node.r#type() == NodeType::Input {
            // `checkbox`, `radio`, `range`, the date kinds and the button
            // kinds never get here: they re-typed the node at creation and
            // returned above.
            let input_type = match value {
                "text" => InputType::Text,
                "password" => InputType::Password,
                "email" => InputType::Email,
                "number" => InputType::Number,
                "tel" => InputType::Phone,
                "url" => InputType::Url,
                "search" => InputType::Search,
                "date" => InputType::Date,
                "time" => InputType::Time,
                "datetime-local" => InputType::DateTime,
                "color" => InputType::Color,
                "file" => InputType::File,
                // HTML's remaining input types have no native form. The web
                // renders them from html_passthrough, as it always has;
                // mobile renders a plain text field, which is said (AE1049)
                // rather than discovered.
                "hidden" | "image" | "month" | "week" => {
                    let mut lv = LiteralValue::new();
                    lv.set_string_value(value);
                    node.html_passthrough_mut().insert("type", lv);
                    let span = self.resolve_source_span(span_start as usize, 0);
                    let node_id = node.id().to_string();
                    self.push_diagnostic_once(
                        AetherDiagnostic::warning_code(
                            DiagnosticCode::UntypedAttributeDropped,
                            format!("`type=\"{value}\"` has no native input type and was emitted to html_passthrough."),
                            self.walk.file_path.to_string_lossy().to_string(),
                        )
                        .with_span(span)
                        .with_node_id(node_id)
                        .with_explanation("Only web SSR reads html_passthrough. Android and iOS render this node as a plain text input.")
                        .with_suggested_fix("Render the field on the web only, or file a schema gap: add the value to InputType, an arm here, and client support."),
                    );
                    return;
                }
                _ => {
                    return self.refuse_attribute_value(
                        node,
                        "type",
                        value,
                        "text, password, email, number, tel, url, search, date, time, datetime-local, color, file, checkbox, radio, range, submit, reset, button, hidden, image, month and week (on an input)",
                        span_start,
                    )
                }
            };
            node.set_input_type(input_type);
            return;
        }
        let mut lv = LiteralValue::new();
        lv.set_string_value(value);
        node.html_passthrough_mut().insert("type", lv);
    }
}

/// The named icon size a dp value is (14, 16, 20, 24 or 32), if any.
fn icon_component_size(value: &str) -> Option<layout_rust_proto::ComponentSize> {
    use layout_rust_proto::ComponentSize;
    let dp = value.trim().trim_end_matches("dp").trim_end_matches("px").parse::<f32>().ok()?;
    Some(match dp {
        d if d == 14.0 => ComponentSize::Xs,
        d if d == 16.0 => ComponentSize::Sm,
        d if d == 20.0 => ComponentSize::Md,
        d if d == 24.0 => ComponentSize::Lg,
        d if d == 32.0 => ComponentSize::Xl,
        _ => return None,
    })
}
