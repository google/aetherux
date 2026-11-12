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

//! How a handler's call arguments become command fields: a compile-time
//! literal (`static_command_json` and the `*_or_refuse` family over it), a
//! CEL expression (`*_or_cel_or_refuse`), or a finding that sends the handler
//! to the script tier (the `refuse_*` family). Options objects are walked
//! here against a family's `command_table::Options` by `apply_options`,
//! which is where an unknown option name becomes `AE2105` and an option the
//! wire cannot carry `AE2104`. Split out of `commands.rs`, whose families
//! all read their arguments through these.

use super::command_table::{OptKind, OptRow, OptSite, Options};
use super::commands::{
    is_undefined_or_null, UNKNOWN_COMMAND_OPTION_EXPLANATION, UNSUPPORTED_COMMAND_VALUE_EXPLANATION,
};
use super::*;

/// A command field that accepts either a compile-time string or a CEL expression.
pub(super) enum TextOrCel {
    Static(String),
    Cel(ProtoExpr),
}

impl TextOrCel {
    pub(super) fn set_dialog_message(self, dp: &mut DialogParams) {
        match self {
            Self::Static(s) => {
                dp.clear_message_expr();
                dp.set_message(&s);
            }
            Self::Cel(e) => {
                dp.set_message("");
                dp.set_message_expr(e);
            }
        }
    }

    pub(super) fn set_dialog_title(self, dp: &mut DialogParams) {
        match self {
            Self::Static(s) => {
                dp.clear_title_expr();
                if !s.is_empty() {
                    dp.set_title(&s);
                }
            }
            Self::Cel(e) => {
                dp.set_title("");
                dp.set_title_expr(e);
            }
        }
    }
}

/// A command field that accepts either a compile-time number or a CEL expression.
pub(super) enum NumberOrCel {
    Static(f64),
    Cel(ProtoExpr),
}

/// A command field that accepts either a compile-time boolean or a CEL expression.
pub(super) enum BoolOrCel {
    Static(bool),
    Cel(ProtoExpr),
}

impl<'a> Lowerer<'a> {
    /// The static name of an object-literal key (`{ foo: 1 }` or
    /// `{ "foo": 1 }`); computed keys have none.
    pub(super) fn object_property_key_name<'e>(key: &'e PropertyKey<'e>) -> Option<&'e str> {
        match key {
            PropertyKey::StaticIdentifier(ident) => Some(ident.name.as_str()),
            PropertyKey::Identifier(ident) => Some(ident.name.as_str()),
            PropertyKey::StringLiteral(s) => Some(s.value.as_str()),
            _ => None,
        }
    }

    /// The literal a typed command's scalar field carries for `expr`: `null`
    /// (an empty value), a boolean, a number or a string, folded through
    /// [`Self::static_command_json`]. `None` when the value needs the runtime.
    pub(super) fn expr_to_literal_value(&self, expr: &'a Expression<'a>) -> Option<LiteralValue> {
        match self.static_command_json(expr)? {
            serde_json::Value::Array(_) | serde_json::Value::Object(_) => None,
            scalar => Some(json_to_literal_value(&scalar)),
        }
    }

    /// The literal a `SetState` stores for `expr`: an array or object literal
    /// whose every leaf is a literal (`[1, 2.5]`, `{ a: [{ b: "x" }] }`,
    /// `[]`) as a native `list_value` / `struct_value`, else what
    /// [`Self::expr_to_literal_value`] folds. `None` when the value needs the
    /// runtime -- a spread, a computed key, a name, a call anywhere inside --
    /// and the caller lowers the CEL that computes it instead.
    pub(super) fn static_state_value(&self, expr: &'a Expression<'a>) -> Option<LiteralValue> {
        match expr.get_inner_expression() {
            inner @ (Expression::ArrayExpression(_) | Expression::ObjectExpression(_)) => {
                literal_json(inner).map(|value| json_to_literal_value(&value))
            }
            _ => self.expr_to_literal_value(expr),
        }
    }

    /// What the compiler knows `expr` to be when a typed command needs a
    /// scalar: a literal (a negated one included), a template literal made of
    /// literals, or a name bound to one -- a module constant, a prop of the
    /// component being inlined, an image import. `None` for anything the
    /// runtime has to compute, and for arrays, objects and functions, which no
    /// scalar field can carry. State never folds: hook results are not bound
    /// values.
    pub(super) fn static_command_json(
        &self,
        expr: &'a Expression<'a>,
    ) -> Option<serde_json::Value> {
        let inner = expr.get_inner_expression();
        match inner {
            // Every `${...}` part has to be static too; module constants
            // count, which is why this does not go through
            // `extract_static_template_literal`.
            Expression::TemplateLiteral(tpl) => {
                let mut out = String::new();
                for (i, quasi) in tpl.quasis.iter().enumerate() {
                    out.push_str(
                        quasi
                            .value
                            .cooked
                            .as_ref()
                            .map_or(quasi.value.raw.as_str(), |c| c.as_str()),
                    );
                    if let Some(part) = tpl.expressions.get(i) {
                        out.push_str(&self.static_command_text(part)?);
                    }
                }
                return Some(serde_json::Value::String(out));
            }
            Expression::ArrayExpression(_)
            | Expression::ObjectExpression(_)
            | Expression::ArrowFunctionExpression(_)
            | Expression::FunctionExpression(_) => return None,
            _ => {}
        }
        match self.initial_state_json(inner) {
            Some(serde_json::Value::Array(_) | serde_json::Value::Object(_)) => None,
            Some(value) => Some(value),
            // Image imports, and props bound through several components.
            None => self
                .extract_static_expr_value(inner)
                .map(|text| serde_json::Value::String(text.into_owned())),
        }
    }

    /// [`Self::static_command_json`] as the text a string field stores.
    pub(super) fn static_command_text(&self, expr: &'a Expression<'a>) -> Option<String> {
        match self.static_command_json(expr)? {
            serde_json::Value::String(s) => Some(s),
            serde_json::Value::Number(n) => Some(n.to_string()),
            serde_json::Value::Bool(b) => Some(b.to_string()),
            _ => None,
        }
    }

    /// [`Self::static_command_text`], or a CEL expression when `expr` is a
    /// runtime scalar expression, else the AE2104 refusal.
    pub(super) fn text_or_cel_or_refuse(
        &mut self,
        expr: &'a Expression<'a>,
        field: &str,
    ) -> Option<TextOrCel> {
        if let Some(text) = self.static_command_text(expr) {
            return Some(TextOrCel::Static(text));
        }
        if matches!(
            expr.get_inner_expression(),
            Expression::ArrayExpression(_)
                | Expression::ObjectExpression(_)
                | Expression::ArrowFunctionExpression(_)
                | Expression::FunctionExpression(_)
        ) || self.is_unattached_handle_expr(expr)
        {
            return self.refuse_dynamic_command_value(expr, field);
        }
        match self.try_to_proto_cel(expr) {
            Ok(cel) => Some(TextOrCel::Cel(cel)),
            Err(_) => self.refuse_dynamic_command_value(expr, field),
        }
    }

    /// [`Self::static_command_number_or_refuse`], or a CEL expression when
    /// `expr` is computed at runtime, else AE2104/AE2105.
    pub(super) fn number_or_cel_or_refuse(
        &mut self,
        expr: &'a Expression<'a>,
        field: &str,
    ) -> Option<NumberOrCel> {
        if let Some(text) = self.static_command_text(expr) {
            return match text.trim().parse::<f64>() {
                Ok(n) => Some(NumberOrCel::Static(n)),
                Err(_) => self.refuse_unknown_command_option(
                    expr,
                    "a number",
                    &text,
                    "use a numeric literal",
                ),
            };
        }
        if matches!(
            expr.get_inner_expression(),
            Expression::ArrayExpression(_)
                | Expression::ObjectExpression(_)
                | Expression::ArrowFunctionExpression(_)
                | Expression::FunctionExpression(_)
        ) || self.is_unattached_handle_expr(expr)
        {
            return self.refuse_dynamic_command_value(expr, field);
        }
        match self.try_to_proto_cel(expr) {
            Ok(cel) => Some(NumberOrCel::Cel(cel)),
            Err(_) => self.refuse_dynamic_command_value(expr, field),
        }
    }

    /// [`Self::static_command_bool_or_refuse`], or a CEL expression when
    /// `expr` is computed at runtime, else AE2104/AE2105.
    pub(super) fn bool_or_cel_or_refuse(
        &mut self,
        expr: &'a Expression<'a>,
        field: &str,
    ) -> Option<BoolOrCel> {
        if let Some(text) = self.static_command_text(expr) {
            return match text.trim().to_ascii_lowercase().as_str() {
                "true" => Some(BoolOrCel::Static(true)),
                "false" => Some(BoolOrCel::Static(false)),
                _ => self.refuse_unknown_command_option(
                    expr,
                    "a boolean",
                    &text,
                    "use `true` or `false`",
                ),
            };
        }
        if matches!(
            expr.get_inner_expression(),
            Expression::ArrayExpression(_)
                | Expression::ObjectExpression(_)
                | Expression::ArrowFunctionExpression(_)
                | Expression::FunctionExpression(_)
        ) || self.is_unattached_handle_expr(expr)
        {
            return self.refuse_dynamic_command_value(expr, field);
        }
        match self.try_to_proto_cel(expr) {
            Ok(cel) => Some(BoolOrCel::Cel(cel)),
            Err(_) => self.refuse_dynamic_command_value(expr, field),
        }
    }

    /// [`Self::static_command_text`], or the AE2104 refusal. `field` names
    /// the value for the message, e.g. "The clipboard text".
    pub(super) fn static_command_text_or_refuse(
        &mut self,
        expr: &'a Expression<'a>,
        field: &str,
    ) -> Option<String> {
        match self.static_command_text(expr) {
            Some(text) => Some(text),
            None => self.refuse_dynamic_command_value(expr, field),
        }
    }

    /// The number a numeric command field gets for `expr`: AE2104 when the
    /// value is computed at runtime, AE2105 when it is static but not a
    /// number (`{ quality: "high" }`).
    pub(super) fn static_command_number_or_refuse(
        &mut self,
        expr: &'a Expression<'a>,
        field: &str,
    ) -> Option<f64> {
        let text = self.static_command_text_or_refuse(expr, field)?;
        match text.trim().parse::<f64>() {
            Ok(n) => Some(n),
            Err(_) => {
                self.refuse_unknown_command_option(expr, "a number", &text, "use a numeric literal")
            }
        }
    }

    /// The boolean a flag field gets for `expr`, on the same terms.
    pub(super) fn static_command_bool_or_refuse(
        &mut self,
        expr: &'a Expression<'a>,
        field: &str,
    ) -> Option<bool> {
        let text = self.static_command_text_or_refuse(expr, field)?;
        match text.trim().to_ascii_lowercase().as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => self.refuse_unknown_command_option(
                expr,
                "a boolean",
                &text,
                "use `true` or `false`",
            ),
        }
    }

    /// A typed command met a value it can only carry as a literal -- the wire
    /// field is a plain string or number with no `_expr` twin yet -- and
    /// `expr` is not one: computed at runtime, or an array, object or
    /// function no scalar field holds. `field` names the value, e.g. "The
    /// clipboard text". See [`Self::refuse_command_value`].
    pub(super) fn refuse_dynamic_command_value<T>(
        &mut self,
        expr: &Expression<'a>,
        field: &str,
    ) -> Option<T> {
        let what = match expr.get_inner_expression() {
            Expression::ArrayExpression(_) => "is an array",
            Expression::ObjectExpression(_) => "is an object",
            Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_) => {
                "is a function"
            }
            _ => "is computed at runtime",
        };
        self.refuse_command_value(
            expr,
            format!("{field} {what}, but the native command can only carry a literal here, so this handler runs as a script instead of as a native command."),
        )
    }

    /// Reports `warning[AE2104]` with `message` at `expr` and returns `None`,
    /// so the command, and with it the whole handler, takes the script tier
    /// rather than shipping the expression's source text as the value.
    pub(super) fn refuse_command_value<T>(
        &mut self,
        expr: &Expression<'a>,
        message: String,
    ) -> Option<T> {
        self.refuse_command_value_at(expr.span(), message)
    }

    /// [`Self::refuse_command_value`] at a span that is not an expression's:
    /// a spread, a computed key, a whole call.
    pub(super) fn refuse_command_value_at<T>(&mut self, span: Span, message: String) -> Option<T> {
        let diag =
            AetherDiagnostic::warning_code(
                DiagnosticCode::UnsupportedCommandValue,
                message,
                self.walk.file_path.to_string_lossy().to_string(),
            )
            .with_explanation(UNSUPPORTED_COMMAND_VALUE_EXPLANATION)
            .with_span(self.resolve_source_span(
                span.start as usize,
                span.end.saturating_sub(span.start) as usize,
            ));
        self.push_diagnostic_once(diag);
        None
    }

    /// `command` takes the option `key` -- it is in the runtime's signature,
    /// or in the platform API the call is spelled in -- but the wire has no
    /// field for it yet. Not a typo, so `warning[AE2104]` and the script
    /// tier, which runs the option as written.
    pub(super) fn refuse_uncarried_command_option<T>(
        &mut self,
        span: Span,
        command: &str,
        key: &str,
    ) -> Option<T> {
        self.refuse_command_value_at(
            span,
            format!("`{command}` accepts `{key}`, but the native command has no field for it yet, so this handler runs as a script instead of as a native command."),
        )
    }

    /// `command` was called without the `what` it needs (`serverAction()`
    /// with no URL). The native command has nothing to carry; the script
    /// tier at least runs what the author wrote. `warning[AE2104]`.
    pub(super) fn refuse_missing_command_argument<T>(
        &mut self,
        call: &CallExpression<'a>,
        command: &str,
        what: &str,
    ) -> Option<T> {
        self.refuse_command_value_at(
            call.span,
            format!("`{command}` names no {what}, and the native command needs a literal one, so this handler runs as a script instead of as a native command."),
        )
    }

    /// `value`, read from `expr`, is not one of the names `what` accepts
    /// (`accepted` says what is). Reports `error[AE2105]` and returns `None`:
    /// the command is dropped rather than mapped to a default the author did
    /// not ask for, so `parity` and `strict` fail and `permissive` takes the
    /// script tier.
    pub(super) fn refuse_unknown_command_option<T>(
        &mut self,
        expr: &Expression<'a>,
        what: &str,
        value: &str,
        accepted: &str,
    ) -> Option<T> {
        self.refuse_unknown_command_option_at(expr.span(), what, value, accepted)
    }

    /// [`Self::refuse_unknown_command_option`] at a span that is not an
    /// expression's: an option's key.
    pub(super) fn refuse_unknown_command_option_at<T>(
        &mut self,
        span: Span,
        what: &str,
        value: &str,
        accepted: &str,
    ) -> Option<T> {
        let diag =
            AetherDiagnostic::error_code(
                DiagnosticCode::UnknownCommandOption,
                format!("`{value}` is not {what}; {accepted}."),
                self.walk.file_path.to_string_lossy().to_string(),
            )
            .with_explanation(UNKNOWN_COMMAND_OPTION_EXPLANATION)
            .with_span(self.resolve_source_span(
                span.start as usize,
                span.end.saturating_sub(span.start) as usize,
            ));
        self.push_diagnostic_once(diag);
        None
    }

    /// Walks the options object of a native command against its table. Each
    /// option is looked up by name: a name the command does not know is
    /// `error[AE2105]` -- `{ targetStateKy: 'x' }` used to be accepted and
    /// ignored -- unless it is one of the table's `uncarried`, an option the
    /// command's own API takes that the wire has no field for, which is
    /// `warning[AE2104]`. A spread or a computed key, which nothing can
    /// check at compile time, is AE2104 as well. A known option's value is
    /// read by its row's kind (`apply_option`); `None` once anything was
    /// refused.
    pub(super) fn apply_options<P>(
        &mut self,
        spec: &'static Options<P>,
        params: &mut P,
        obj: &'a ObjectExpression<'a>,
    ) -> Option<()> {
        let command = spec.command;
        for prop in &obj.properties {
            let p = match prop {
                ObjectPropertyKind::ObjectProperty(p) => p,
                ObjectPropertyKind::SpreadProperty(spread) => {
                    return self.refuse_command_value_at(
                        spread.span,
                        format!("`{command}` gets its options from a spread, which the native command cannot carry: each option has to be spelled out, so this handler runs as a script instead of as a native command."),
                    )
                }
            };
            let Some(key) = Self::object_property_key_name(&p.key) else {
                return self.refuse_command_value_at(
                    p.key.span(),
                    format!("`{command}` gets an option under a computed key, which the native command cannot carry, so this handler runs as a script instead of as a native command."),
                );
            };
            if spec.uncarried.contains(&key) {
                return self.refuse_uncarried_command_option(p.span, command, key);
            }
            let Some(row) = spec.rows.iter().find(|row| row.names.contains(&key)) else {
                return self.refuse_unknown_command_option_at(
                    p.span,
                    &format!("an option of `{command}`"),
                    key,
                    spec.accepted,
                );
            };
            self.apply_option(spec, row, params, key, &p.value)?;
        }
        Some(())
    }

    /// One option's value, read as its row's kind says and written by the
    /// row. Every kind but `Custom` reads a static value: a runtime value is
    /// AE2104, a static one outside the kind (a word outside the vocabulary,
    /// text where a number is due) AE2105.
    fn apply_option<P>(
        &mut self,
        spec: &'static Options<P>,
        row: &'static OptRow<P>,
        params: &mut P,
        key: &str,
        value: &'a Expression<'a>,
    ) -> Option<()> {
        match &row.kind {
            OptKind::Text(write) => {
                write(params, &self.static_command_text_or_refuse(value, row.field)?)
            }
            OptKind::TextOrExpr(write_text, write_expr) => {
                match self.text_or_cel_or_refuse(value, row.field)? {
                    TextOrCel::Static(s) => write_text(params, &s),
                    TextOrCel::Cel(e) => write_expr(params, e),
                }
            }
            OptKind::Bool(write) => {
                write(params, self.static_command_bool_or_refuse(value, row.field)?)
            }
            OptKind::Number(write) => {
                write(params, self.static_command_number_or_refuse(value, row.field)?)
            }
            OptKind::NumberOrExpr(write_num, write_expr) => {
                match self.number_or_cel_or_refuse(value, row.field)? {
                    NumberOrCel::Static(n) => write_num(params, n),
                    NumberOrCel::Cel(e) => write_expr(params, e),
                }
            }
            OptKind::Enum(vocab) => {
                let text = self.static_command_text_or_refuse(value, row.field)?;
                match vocab.write_for(&text) {
                    Some(write) => write(params),
                    None => {
                        return self.refuse_unknown_command_option(
                            value,
                            vocab.what,
                            &text,
                            vocab.accepted,
                        )
                    }
                }
            }
            OptKind::Custom(read) => {
                read(self, params, value, OptSite { command: spec.command, key, field: row.field })?
            }
        }
        Some(())
    }

    /// `arg` as the options object of a command, handed to `apply`. An
    /// argument that is not an object literal -- and not `undefined` -- is
    /// AE2104: its options cannot be read at compile time. `what` names it
    /// for the message ("The dialog options").
    pub(super) fn with_options_object(
        &mut self,
        arg: &'a Expression<'a>,
        what: &str,
        apply: impl FnOnce(&mut Self, &'a ObjectExpression<'a>) -> Option<()>,
    ) -> Option<()> {
        match arg.without_parentheses() {
            Expression::ObjectExpression(obj) => apply(self, obj),
            other if is_undefined_or_null(other) => Some(()),
            other => self.refuse_dynamic_command_value(other, what),
        }
    }
}
