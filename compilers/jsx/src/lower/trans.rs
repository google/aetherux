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

//! `<Trans i18nKey components={{…}} values={{…}} />` lowering (rich-text
//! messages, i18n plan P3).
//!
//! Only react-i18next's *components-map* form is supported. The element
//! becomes one `NODE_TYPE_TEXT` node with two bindings, both evaluated per
//! locale on the client:
//!
//! * `value`: `formatMessage(key, params)`, the plain text (what a client that predates rich text
//!   shows);
//! * `__ae_rich_runs`: `formatMessageRuns(key, params)`, the UTF-16 ranges each catalog tag's text
//!   occupies;
//!
//! plus `rich_text_components`, mapping each tag name to a `StyledRun` style
//! template. Renderers style the ranges from the templates; no markup is ever
//! rendered as HTML. The children-as-default form (`<Trans>Hello <b>x</b></Trans>`)
//! is a diagnostic.

use super::*;
use expr_rust_proto::expr::create_struct::Entry as ProtoStructEntry;

/// The element types a `components` entry may use (allowlist v1).
const TRANS_COMPONENT_ELEMENTS: &str =
    "<b/>, <strong/>, <i/>, <em/>, <code/>, <br/>, <a href/>, <Link href/>";

/// `formatMessage` parameter names `<Trans>` accepts as props of their own.
const TRANS_PARAM_PROPS: &[&str] = &["count", "context", "ordinal"];

impl<'a> Lowerer<'a> {
    /// Lowers `<Trans>` into `node` (see the module docs).
    pub(super) fn lower_trans_element(
        &mut self,
        elem: &'a JSXElement<'a>,
        node: &mut UINodeMut<'_>,
    ) -> Result<(), CompileError> {
        self.walk.current_span = elem.opening_element.span;
        self.walk.current_tag_kind = crate::span_table::TAG_KIND_ELEMENT;
        self.assign_next_node_id(node);
        node.set_type(NodeType::Text);
        node.set_semantic_tag(SemanticTag::Span);

        if elem.children.iter().any(|c| match c {
            JSXChild::Text(t) => !t.value.trim().is_empty(),
            _ => true,
        }) {
            self.trans_error(
                "`<Trans>` children are not supported; only the `components` map form is.".to_string(),
                Some("Move the default text into the catalog (or `defaults=\"…\"`) and pass `components={{ b: <b/> }}`."),
                elem.opening_element.span,
            );
        }

        let mut key: Option<String> = None;
        let mut explicit_ns: Option<String> = None;
        let mut default_value: Option<String> = None;
        let mut entries: Vec<ProtoStructEntry> = Vec::new();

        for item in &elem.opening_element.attributes {
            let JSXAttributeItem::Attribute(attr) = item else {
                self.trans_error(
                    "`<Trans>` does not accept spread props.".to_string(),
                    Some("Pass `i18nKey`, `values`, `components`, `count`, `context` and `ns` explicitly."),
                    item.span(),
                );
                continue;
            };
            let name = match &attr.name {
                JSXAttributeName::Identifier(id) => id.name.as_str(),
                JSXAttributeName::NamespacedName(ns) => ns.name.name.as_str(),
            };
            match name {
                "i18nKey" | "ns" | "defaults" => {
                    let Some(text) = trans_static_string(attr.value.as_ref()) else {
                        self.trans_error(
                            format!("`<Trans {name}>` must be a string literal."),
                            Some("Use a static string so the compiler can ship the message with the screen."),
                            attr.span,
                        );
                        continue;
                    };
                    match name {
                        "i18nKey" => key = Some(text.to_string()),
                        "ns" => explicit_ns = Some(text.to_string()),
                        _ => {
                            default_value = Some(text.to_string());
                            entries.push(trans_entry("defaultValue", trans_cel_string(text)));
                        }
                    }
                }
                "values" => {
                    let Some(Expression::ObjectExpression(obj)) =
                        trans_attr_expression(attr.value.as_ref())
                            .map(|e| e.get_inner_expression())
                    else {
                        self.trans_error(
                            "`<Trans values>` must be an object literal.".to_string(),
                            Some("Write `values={{ name: user.name }}`."),
                            attr.span,
                        );
                        continue;
                    };
                    for prop in &obj.properties {
                        let ObjectPropertyKind::ObjectProperty(p) = prop else {
                            self.trans_error(
                                "`<Trans values>` does not accept spread properties.".to_string(),
                                None,
                                prop.span(),
                            );
                            continue;
                        };
                        let Some(prop_name) = trans_property_name(&p.key) else {
                            self.trans_error(
                                "`<Trans values>` keys must be static.".to_string(),
                                None,
                                p.span,
                            );
                            continue;
                        };
                        let value = self.to_proto_cel(&p.value);
                        entries.push(trans_entry(&prop_name, value));
                    }
                }
                "components" => self.lower_trans_components(attr, node),
                _ if TRANS_PARAM_PROPS.contains(&name) => {
                    let Some(expr) = trans_attr_expression(attr.value.as_ref()) else {
                        if let Some(text) = trans_static_string(attr.value.as_ref()) {
                            entries.push(trans_entry(name, trans_cel_string(text)));
                        }
                        continue;
                    };
                    let value = self.to_proto_cel(expr);
                    entries.push(trans_entry(name, value));
                }
                "t" | "i18n" | "tOptions" | "shouldUnescape" | "parent" | "children" => {
                    self.trans_error(
                        format!("`<Trans {name}>` is not supported."),
                        Some("Use `i18nKey`, `values`, `components`, `count`, `context`, `ns` and `defaults`."),
                        attr.span,
                    );
                }
                _ => {
                    self.trans_error(
                        format!("Unknown `<Trans>` prop `{name}`."),
                        Some("Use `i18nKey`, `values`, `components`, `count`, `context`, `ns` and `defaults`."),
                        attr.span,
                    );
                }
            }
        }

        let Some(raw_key) = key.filter(|k| !k.trim().is_empty()) else {
            self.trans_error(
                "`<Trans>` needs a static `i18nKey`.".to_string(),
                Some("Add `i18nKey=\"section.message\"`."),
                elem.opening_element.span,
            );
            return Ok(());
        };
        let resolved = I18nScope::default().resolve_key(&raw_key, explicit_ns.as_deref());
        self.record_i18n_key_entry(
            &resolved,
            default_value.as_deref(),
            false,
            elem.opening_element.span,
        );

        let params = if entries.is_empty() {
            None
        } else {
            let mut map_expr = ProtoExpr::new();
            for e in entries {
                map_expr.struct_expr_mut().entries_mut().push(e);
            }
            Some(map_expr)
        };
        push_binding(node, "value", trans_call("formatMessage", &resolved, params.clone()));
        push_binding(
            node,
            aether_common::constants::ATTR_RICH_RUNS,
            trans_call("formatMessageRuns", &resolved, params),
        );
        Ok(())
    }

    /// Lowers `components={{ b: <b/>, link: <Link href="/terms"/> }}` into
    /// `node.rich_text_components`.
    fn lower_trans_components(&mut self, attr: &'a JSXAttribute<'a>, node: &mut UINodeMut<'_>) {
        let Some(Expression::ObjectExpression(obj)) =
            trans_attr_expression(attr.value.as_ref()).map(|e| e.get_inner_expression())
        else {
            self.trans_error(
                "`<Trans components>` must be an object literal mapping tag names to elements.".to_string(),
                Some("Write `components={{ b: <b/>, link: <Link href=\"/terms\"/> }}`; the array form is not supported."),
                attr.span,
            );
            return;
        };
        for prop in &obj.properties {
            let ObjectPropertyKind::ObjectProperty(p) = prop else {
                self.trans_error(
                    "`<Trans components>` does not accept spread properties.".to_string(),
                    None,
                    prop.span(),
                );
                continue;
            };
            let Some(tag) = trans_property_name(&p.key) else {
                self.trans_error(
                    "`<Trans components>` keys must be static.".to_string(),
                    None,
                    p.span,
                );
                continue;
            };
            if !aether_common::is_allowed_rich_text_tag(&tag)
                && !tag.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            {
                self.trans_error(
                    format!("`<Trans components>` key `{tag}` is not a valid tag name."),
                    None,
                    p.span,
                );
                continue;
            }
            let Expression::JSXElement(el) = p.value.get_inner_expression() else {
                self.trans_error(
                    format!("`<Trans components>` entry `{tag}` must be a JSX element ({TRANS_COMPONENT_ELEMENTS})."),
                    None,
                    p.value.span(),
                );
                continue;
            };
            let Some(style) = self.trans_component_style(el) else {
                continue;
            };
            let mut component = layout_rust_proto::RichTextComponent::new();
            component.set_tag(tag.as_str());
            component.set_style(style);
            node.rich_text_components_mut().push(component);
        }
    }

    /// The `StyledRun` template for one `components` element, or `None` (with
    /// a diagnostic) when the element is outside the allowlist.
    fn trans_component_style(
        &mut self,
        el: &'a JSXElement<'a>,
    ) -> Option<layout_rust_proto::StyledRun> {
        let tag = get_element_tag_name(&el.opening_element.name);
        let mut style = layout_rust_proto::StyledRun::new();
        match tag {
            "b" => {
                style.set_semantic_tag(SemanticTag::B);
                style.set_weight(700);
            }
            "strong" => {
                style.set_semantic_tag(SemanticTag::Strong);
                style.set_weight(700);
            }
            "i" => {
                style.set_semantic_tag(SemanticTag::I);
                style.set_italic(true);
            }
            "em" => {
                style.set_semantic_tag(SemanticTag::Em);
                style.set_italic(true);
            }
            "code" => {
                style.set_semantic_tag(SemanticTag::Code);
                style.set_monospace(true);
            }
            "br" => {
                style.set_semantic_tag(SemanticTag::Br);
            }
            "a" | "Link" => {
                style.set_semantic_tag(SemanticTag::A);
                let href = el.opening_element.attributes.iter().find_map(|item| match item {
                    JSXAttributeItem::Attribute(a)
                        if matches!(&a.name, JSXAttributeName::Identifier(id) if id.name == "href" || id.name == "to") =>
                    {
                        Some(trans_static_string(a.value.as_ref()))
                    }
                    _ => None,
                });
                match href {
                    Some(Some(url)) if !url.trim().is_empty() => style.set_link_url(url),
                    _ => {
                        self.trans_error(
                            format!("`<{tag}>` in `<Trans components>` needs a static `href`."),
                            Some("Write `<Link href=\"/terms\"/>`."),
                            el.opening_element.span,
                        );
                        return None;
                    }
                }
            }
            _ => {
                self.trans_error(
                    format!("`<{tag}>` is not supported in `<Trans components>`; use one of {TRANS_COMPONENT_ELEMENTS}."),
                    Some("Rich-text messages style text runs; they cannot embed arbitrary components."),
                    el.opening_element.span,
                );
                return None;
            }
        }
        if !el.children.is_empty() {
            self.trans_error(
                format!("`<{tag}>` in `<Trans components>` must be empty; its text comes from the catalog."),
                None,
                el.opening_element.span,
            );
        }
        Some(style)
    }

    fn trans_error(&self, message: String, fix: Option<&str>, span: Span) {
        self.push_i18n_diagnostic(
            DiagnosticSeverity::Error,
            DiagnosticCode::UnsupportedJsxApi,
            message,
            "`<Trans>` is lowered to a rich-text node: the catalog message decides the words and the `components` map decides how each tagged run is styled.",
            fix,
            span,
        );
    }
}

fn trans_static_string<'b>(value: Option<&'b JSXAttributeValue<'b>>) -> Option<&'b str> {
    match value? {
        JSXAttributeValue::StringLiteral(s) => Some(s.value.as_str()),
        JSXAttributeValue::ExpressionContainer(c) => {
            match c.expression.as_expression()?.get_inner_expression() {
                Expression::StringLiteral(s) => Some(s.value.as_str()),
                Expression::TemplateLiteral(t) if t.expressions.is_empty() => {
                    t.quasis.first().and_then(|q| q.value.cooked.as_deref())
                }
                _ => None,
            }
        }
        _ => None,
    }
}

fn trans_attr_expression<'b>(
    value: Option<&'b JSXAttributeValue<'b>>,
) -> Option<&'b Expression<'b>> {
    match value? {
        JSXAttributeValue::ExpressionContainer(c) => c.expression.as_expression(),
        _ => None,
    }
}

fn trans_property_name(key: &PropertyKey<'_>) -> Option<String> {
    match key {
        PropertyKey::StaticIdentifier(id) => Some(id.name.to_string()),
        PropertyKey::StringLiteral(s) => Some(s.value.to_string()),
        PropertyKey::NumericLiteral(n)
            if n.value.fract() == 0.0 && n.value >= 0.0 && n.value < 1e9 =>
        {
            Some(format!("{}", n.value as u64))
        }
        _ => None,
    }
}

fn trans_cel_string(text: &str) -> ProtoExpr {
    let mut e = ProtoExpr::new();
    e.const_expr_mut().set_string_value(text);
    e
}

fn trans_entry(key: &str, value: ProtoExpr) -> ProtoStructEntry {
    let mut entry = ProtoStructEntry::new();
    entry.set_map_key(trans_cel_string(key));
    entry.set_value(value);
    entry
}

fn trans_call(function: &str, key: &str, params: Option<ProtoExpr>) -> ProtoExpr {
    let mut e = ProtoExpr::new();
    let mut call = e.call_expr_mut();
    call.set_function(function);
    call.args_mut().push(trans_cel_string(key));
    if let Some(p) = params {
        call.args_mut().push(p);
    }
    e
}
