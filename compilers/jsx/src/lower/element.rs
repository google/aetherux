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

//! Element lowering: a host element and its attributes, children and text
//! (`lower_host_element`, `lower_jsx_child`, `lower_jsx_expression` --
//! conditionals, fragments, bound text), the static readers the attribute
//! and command lowerers share (`extract_static_expr_value`, `is_static_expr`)
//! and the SVG subtree. Moved from `lower.rs` (Stage 2.1) into a child
//! module, so `use super::*` sees every private field and helper. Every
//! function here lowers *into* its place in the tree -- the [`Parent`] the
//! markup renders under, or the node a host element is -- and adds nodes
//! only through [`Lowerer::emit`] (`tree.rs`, Stage 5.6).

use super::*;
use aether_style_kv::CssKeyword;

pub(super) fn literal_value_to_str(v: &layout_rust_proto::LiteralValueView<'_>) -> String {
    if v.has_string_value() {
        v.string_value().to_str().unwrap_or("").to_string()
    } else if v.has_int_value() {
        format!("{}", v.int_value())
    } else if v.has_double_value() {
        format!("{}", v.double_value())
    } else if v.has_bool_value() {
        format!("{}", v.bool_value())
    } else {
        String::new()
    }
}

/// [`attr_bool`] for a value that already sits in one of the untyped maps.
pub(super) fn literal_value_to_html_bool(v: &layout_rust_proto::LiteralValueView<'_>) -> bool {
    if v.has_bool_value() {
        v.bool_value()
    } else if v.has_string_value() {
        attr_bool(v.string_value().to_str().unwrap_or(""))
    } else if v.has_int_value() {
        v.int_value() != 0
    } else {
        // No arm set at all: the attribute was present but carried no value.
        true
    }
}

/// The tag an element was written with, as the compiler keys components and
/// host elements: the last segment of a member name (`<Foo.Bar>` is `Bar`).
pub(super) fn jsx_tag_name<'a>(elem: &'a JSXElement<'a>) -> &'a str {
    get_element_tag_name(&elem.opening_element.name)
}

/// Renders `node` only while `cond` holds. A node that already carries a
/// render condition -- from an `&&` or a ternary nested inside this one --
/// keeps it, conjoined with `cond`: the runtimes read one
/// `conditional_render` binding per node, so two would not both apply.
pub(super) fn guard_node(node: &mut UINodeMut<'_>, cond: ProtoExpr) {
    if crate::expr::const_fold::const_truthiness(&cond) == Some(true) {
        return;
    }
    let mut bindings = node.state_bindings_mut();
    for i in 0..bindings.len() {
        let Some(mut binding) = bindings.get_mut(i) else {
            break;
        };
        if aether_style_kv::effective_binding_field(binding.as_view())
            == Some(layout_rust_proto::BindingField::ConditionalRender)
        {
            let combined = cel_and(cond, binding.ast());
            binding.set_ast(combined);
            return;
        }
    }
    let mut binding = bindings.push_default();
    binding.set_field(layout_rust_proto::BindingField::ConditionalRender);
    binding.set_ast(cond);
}

pub(super) fn get_element_tag_name<'e>(name: &'e JSXElementName<'e>) -> &'e str {
    match name {
        JSXElementName::Identifier(ident) => ident.name.as_str(),
        JSXElementName::IdentifierReference(ident) => ident.name.as_str(),
        JSXElementName::NamespacedName(ns) => ns.name.name.as_str(),
        JSXElementName::MemberExpression(mem) => mem.property.name.as_str(),
        JSXElementName::ThisExpression(_) => "this",
    }
}

/// What one child of `<Html>` contributes to the document.
pub(super) enum HtmlChildKind<'a> {
    Static(Cow<'a, str>),
    Dynamic(&'a Expression<'a>),
    /// Not HTML content at all (an element, a fragment, a spread). Already
    /// reported as AE1015; the child contributes nothing.
    Invalid,
}

/// The text a literal attribute value stands for, borrowed from the source
/// where it can be (a string, a boolean, most numbers).
pub(super) fn attr_value_to_str<'a>(val: Option<&JSXAttributeValue<'a>>) -> Option<Cow<'a, str>> {
    match val {
        Some(JSXAttributeValue::StringLiteral(s)) => Some(Cow::Borrowed(s.value.as_str())),
        Some(JSXAttributeValue::ExpressionContainer(c)) => match &c.expression {
            JSXExpression::StringLiteral(s) => Some(Cow::Borrowed(s.value.as_str())),
            JSXExpression::NumericLiteral(n) => Some(number_text(n)),
            JSXExpression::BooleanLiteral(b) => Some(bool_text(b.value)),
            _ => None,
        },
        _ => None,
    }
}

/// `true` or `false`, as a boolean renders in text.
pub(super) fn bool_text(value: bool) -> Cow<'static, str> {
    Cow::Borrowed(if value { "true" } else { "false" })
}

/// The text a numeric literal renders as -- what `n.value.to_string()`
/// prints -- borrowed from the source when the literal is written the way
/// `f64`'s `Display` would print it: plain decimal digits, no leading zero
/// but a lone `0`, no trailing zero after the point, no exponent, separator
/// or radix prefix, and at most fifteen digits in all, the most a decimal
/// can have and still be the unique shortest name of its double. Anything
/// else (`1.0`, `.5`, `1e3`, `0x10`, `1_000`, a longer literal) is printed.
pub(super) fn number_text<'a>(n: &NumericLiteral<'a>) -> Cow<'a, str> {
    if let Some(raw) = n.raw.as_ref().map(|raw| raw.as_str()) {
        if number_prints_as_written(raw) {
            return Cow::Borrowed(raw);
        }
    }
    Cow::Owned(n.value.to_string())
}

fn number_prints_as_written(raw: &str) -> bool {
    let (int_part, frac_part) = match raw.split_once('.') {
        Some((int_part, frac_part)) => (int_part, Some(frac_part)),
        None => (raw, None),
    };
    let int_ok = int_part == "0"
        || (!int_part.starts_with('0')
            && !int_part.is_empty()
            && int_part.bytes().all(|b| b.is_ascii_digit()));
    let frac_ok = match frac_part {
        None => true,
        Some(frac) => {
            !frac.is_empty() && !frac.ends_with('0') && frac.bytes().all(|b| b.is_ascii_digit())
        }
    };
    int_ok && frac_ok && raw.bytes().filter(u8::is_ascii_digit).count() <= 15
}

/// The text of a node as its parts are found: nothing yet, one part
/// borrowed from the source, or several parts joined -- so the usual
/// single-part text costs no copy.
#[derive(Default)]
pub(super) struct TextRun<'a>(Option<Cow<'a, str>>);

impl<'a> TextRun<'a> {
    pub(super) fn push(&mut self, part: Cow<'a, str>) {
        match &mut self.0 {
            None => self.0 = Some(part),
            Some(text) => text.to_mut().push_str(&part),
        }
    }

    /// The joined text, or `None` when no part was pushed (an empty part
    /// still counts: `<Text>{""}</Text>` has the empty text).
    pub(super) fn finish(self) -> Option<Cow<'a, str>> {
        self.0
    }
}

impl<'a> Lowerer<'a> {
    pub(super) fn current_route_id(&self) -> String {
        let derived = self.derive_route_id(&self.walk.file_path);
        if !derived.is_empty() {
            return derived;
        }
        self.screen.screen_id().to_str().unwrap_or("/jsx/index").to_string()
    }

    /// Enters the element's `lang` formatting scope (static `lang="..."` or
    /// dynamic `lang={expr}`) for both CEL expressions and script handlers.
    fn enter_element_lang_scope(
        &mut self,
        elem: &'a JSXElement<'a>,
    ) -> Option<crate::expr::lower::ScopedFormatLocale> {
        let attr = elem.opening_element.attributes.iter().find_map(|item| {
            let JSXAttributeItem::Attribute(attr) = item else { return None };
            let JSXAttributeName::Identifier(id) = &attr.name else { return None };
            (id.name.as_str() == "lang").then_some(attr)
        })?;
        let static_val = attr_value_to_str(attr.value.as_ref()).or_else(|| {
            let Some(JSXAttributeValue::ExpressionContainer(c)) = attr.value.as_ref() else {
                return None;
            };
            let expr = c.expression.as_expression()?;
            self.extract_static_expr_value(expr)
        });
        if let Some(val) = static_val {
            let trimmed = val.trim();
            if trimmed.is_empty() {
                return None;
            }
            let canonical = aether_common::locale_direction::canonicalize_tag(trimmed)
                .unwrap_or_else(|| trimmed.to_string());
            self.scope.script_locales.push(ScopedScriptLocale::Static(canonical.clone()));
            return Some(crate::expr::lower::ScopedFormatLocale::enter(&canonical));
        }
        let Some(JSXAttributeValue::ExpressionContainer(c)) = attr.value.as_ref() else {
            return None;
        };
        let expr = c.expression.as_expression()?;
        if commands::is_undefined_or_null(expr) {
            return None;
        }
        let cel_expr = self.try_to_proto_cel(expr).ok()?;
        self.scope.script_locales.push(ScopedScriptLocale::Expr {
            module: self.walk.module,
            view: self.scope.view,
            expr,
        });
        Some(crate::expr::lower::ScopedFormatLocale::enter_expr(cel_expr))
    }

    /// Lowers one JSX element under `parent`: a component tag is inlined
    /// (its body may render nothing, one node or two), anything else is
    /// exactly one node. The guards live here -- a component that renders
    /// itself, inlining past [`limits::MAX_ELEMENT_DEPTH`], an output tree
    /// nesting past it once components are inlined -- so that
    /// `inline_component` and `lower_host_element`, with their many exits,
    /// never touch the counters.
    pub(super) fn lower_jsx_element(
        &mut self,
        parent: &mut Parent<'_, '_>,
        elem: &'a JSXElement<'a>,
    ) -> Result<(), CompileError> {
        let tag_name = jsx_tag_name(elem);
        if let JSXElementName::MemberExpression(mem) = &elem.opening_element.name {
            if let Some((comp_func, module)) = self.resolve_jsx_member_component(mem) {
                return self.inline_component(parent, elem, tag_name, comp_func, module);
            }
            if let Some(choice) = self.resolve_jsx_member_component_choice(mem) {
                return self.inline_component_choice(parent, elem, choice);
            }
        } else {
            if let Some((comp_func, module)) = self.resolve_component(tag_name) {
                return self.inline_component(parent, elem, tag_name, comp_func, module);
            }
            if let Some(choice) = self.component_value_of_tag(tag_name) {
                return self.inline_component_choice(parent, elem, choice);
            }
        }
        // A static or dynamic `lang` scopes the default formatting locale for
        // every formatter call lowered in this element and its subtree (`P6`).
        let prev_script_locales = self.scope.script_locales.len();
        let _format_locale_scope = self.enter_element_lang_scope(elem);
        let result = (|| {
            if Self::is_named_fragment(elem) {
                // `key` is the only prop React gives a fragment; a repeater
                // reads it off the element itself.
                return self.lower_fragment_children(parent, elem.span, &elem.children);
            }
            if tag_name == "I18nextProvider" {
                self.push_i18n_diagnostic(
                    DiagnosticSeverity::Warning,
                    DiagnosticCode::UnsupportedJsxApi,
                    "`<I18nextProvider>` is ignored because Aether manages locale catalogs automatically from `aether_app_config.json`.".to_string(),
                    "Aether resolves the active locale's catalog per screen on the server and ships it in the screen payload.",
                    Some("Remove `<I18nextProvider>` and configure `i18n` in `aether_app_config.json`."),
                    elem.opening_element.span,
                );
                for child in &elem.children {
                    self.lower_jsx_child(parent, child)?;
                }
                return Ok(());
            }
            if super::tabs::is_tabs_tag(tag_name) {
                return self.lower_tabs_element(parent, elem, tag_name);
            }
            if tag_name == "Trans" {
                return self.one_output_level_deeper(elem.span, |cx| {
                    cx.emit(parent, |cx, node| cx.lower_trans_element(elem, node))
                });
            }
            if tag_name == "Translation" {
                self.push_i18n_diagnostic(
                    DiagnosticSeverity::Error,
                    DiagnosticCode::UnsupportedJsxApi,
                    "`<Translation>` is not supported; use `useTranslation()` and `t('key', { ... })` instead.".to_string(),
                    "Render-prop translation components cannot be lowered into cross-platform native text nodes.",
                    Some("Replace `<Translation>` with `const { t } = useTranslation()` and `t('key', { ... })`, or use `<Trans i18nKey components>` for rich text."),
                    elem.opening_element.span,
                );
                for child in &elem.children {
                    self.lower_jsx_child(parent, child)?;
                }
                return Ok(());
            }
            self.one_output_level_deeper(elem.span, |cx| {
                cx.emit(parent, |cx, node| cx.lower_host_element(elem, tag_name, node))
            })
        })();
        self.scope.script_locales.truncate(prev_script_locales);
        result
    }

    /// Runs `lower` with the output tree one level deeper and one node
    /// larger, or fails with AE1056 when the node it would build at `span`
    /// nests past [`limits::MAX_ELEMENT_DEPTH`] or is the first past
    /// [`limits::MAX_SUBSTITUTION_NODES`]. Every element and fragment of the
    /// output tree is built through here, so these two counters are the
    /// whole of the accounting.
    pub(super) fn one_output_level_deeper(
        &mut self,
        span: Span,
        lower: impl FnOnce(&mut Self) -> Result<(), CompileError>,
    ) -> Result<(), CompileError> {
        if self.budget.output_depth >= limits::MAX_ELEMENT_DEPTH {
            let message = format!(
                "Elements are nested {} levels deep here once components are inlined; the compiler accepts at most {}.",
                self.budget.output_depth + 1,
                limits::MAX_ELEMENT_DEPTH
            );
            return Err(self.fatal_at(
                DiagnosticCode::NestingLimitExceeded,
                message,
                span,
                limits::LimitKind::Element.explanation(),
            ));
        }
        if self.budget.output_nodes >= limits::MAX_SUBSTITUTION_NODES {
            let message = format!(
                "The screen expands to more than {} elements once components, props and constants are substituted; this one is the first past the limit.",
                limits::MAX_SUBSTITUTION_NODES
            );
            return Err(self.fatal_at(
                DiagnosticCode::NestingLimitExceeded,
                message,
                span,
                "The compiler copies a component's markup into the tree wherever it is used, and markup bound to a constant or passed as a prop wherever that name is rendered, so a chain of constants that each render the previous one more than once grows without bound. Render the repeated part as a list over data instead, so it is expanded once at runtime rather than copied at compile time.",
            ));
        }
        self.budget.output_nodes += 1;
        self.budget.output_depth += 1;
        let result = lower(self);
        self.budget.output_depth -= 1;
        result
    }

    /// Lowers a host element -- any tag that is not a component -- into
    /// `node`, its place in the tree. Entered only through
    /// `lower_jsx_element`, which owns the depth accounting.
    pub(super) fn lower_host_element(
        &mut self,
        elem: &'a JSXElement<'a>,
        tag_name: &'a str,
        node: &mut UINodeMut<'_>,
    ) -> Result<(), CompileError> {
        self.walk.current_span = elem.opening_element.span;
        self.walk.current_tag_kind = crate::span_table::TAG_KIND_ELEMENT;
        self.assign_next_node_id(node);
        let mut id_buf = [0u8; 8];
        let current_node_id = self.format_current_node_id(&mut id_buf);

        let mapped_type = match tag_name {
            "Box"
            | "ZStack"
            | "div"
            | "View"
            | "SafeAreaView"
            | "KeyboardAvoidingView"
            | "TouchableOpacity"
            | "Pressable"
            | "TouchableHighlight"
            | "TouchableWithoutFeedback"
            | "TouchableBounce" => {
                if tag_name == "div" {
                    node.set_semantic_tag(SemanticTag::Div);
                }
                NodeType::Box
            }
            "Screen" => NodeType::Screen,
            "SegmentedControl" => NodeType::SegmentedControl,
            "main" => {
                node.set_a11y_role("main");
                node.set_semantic_tag(SemanticTag::Main);
                NodeType::Box
            }
            "section" => {
                node.set_a11y_role("region");
                node.set_semantic_tag(SemanticTag::Section);
                NodeType::Box
            }
            "article" => {
                node.set_a11y_role("article");
                node.set_semantic_tag(SemanticTag::Article);
                NodeType::Box
            }
            "header" => {
                node.set_a11y_role("header");
                node.set_semantic_tag(SemanticTag::Header);
                NodeType::Box
            }
            "footer" => {
                node.set_a11y_role("contentinfo");
                node.set_semantic_tag(SemanticTag::Footer);
                NodeType::Box
            }
            "nav" => {
                node.set_a11y_role("navigation");
                node.set_semantic_tag(SemanticTag::Nav);
                NodeType::Box
            }
            "aside" => {
                node.set_a11y_role("complementary");
                node.set_semantic_tag(SemanticTag::Aside);
                NodeType::Box
            }
            "address" => {
                node.set_a11y_role("group");
                node.set_semantic_tag(SemanticTag::Address);
                NodeType::Box
            }
            "hgroup" => {
                node.set_a11y_role("group");
                node.set_semantic_tag(SemanticTag::Hgroup);
                NodeType::Box
            }
            "search" => {
                node.set_a11y_role("search");
                node.set_semantic_tag(SemanticTag::Search);
                NodeType::Box
            }
            "form" => {
                node.set_a11y_role("form");
                node.set_semantic_tag(SemanticTag::Form);
                NodeType::Box
            }
            "blockquote" => {
                node.set_semantic_tag(SemanticTag::Blockquote);
                NodeType::Box
            }
            "hr" => {
                node.set_semantic_tag(SemanticTag::Hr);
                NodeType::Box
            }
            "Stack" | "HStack" | "VStack" => NodeType::Stack,
            "ul" => {
                node.set_a11y_role("list");
                node.set_semantic_tag(SemanticTag::Ul);
                NodeType::Stack
            }
            "ol" => {
                node.set_a11y_role("list");
                node.set_semantic_tag(SemanticTag::Ol);
                NodeType::Stack
            }
            "dl" => {
                node.set_a11y_role("list");
                node.set_semantic_tag(SemanticTag::Dl);
                NodeType::Stack
            }
            "li" => {
                node.set_a11y_role("listitem");
                node.set_semantic_tag(SemanticTag::Li);
                NodeType::Box
            }
            "dt" => {
                node.set_a11y_role("term");
                node.set_semantic_tag(SemanticTag::Dt);
                NodeType::Text
            }
            "dd" => {
                node.set_a11y_role("definition");
                node.set_semantic_tag(SemanticTag::Dd);
                NodeType::Text
            }
            "Badge" => {
                node.set_semantic_tag(SemanticTag::Span);
                node.class_selectors_mut().push("ae-badge");
                NodeType::Text
            }
            "Text" | "span" => {
                if tag_name == "span" {
                    node.set_semantic_tag(SemanticTag::Span);
                }
                NodeType::Text
            }
            "p" => {
                node.set_semantic_tag(SemanticTag::P);
                NodeType::Text
            }
            "strong" | "b" | "em" | "i" | "u" | "s" | "del" | "ins" | "code" | "pre" | "small"
            | "sub" | "sup" | "mark" | "kbd" | "samp" | "var" | "abbr" | "cite" | "dfn"
            | "time" | "data" | "br" | "wbr" | "bdi" | "bdo" | "ruby" | "rt" | "rp" | "q" => {
                let stag = match tag_name {
                    "strong" => SemanticTag::Strong,
                    "b" => SemanticTag::B,
                    "em" => SemanticTag::Em,
                    "i" => SemanticTag::I,
                    "u" => SemanticTag::U,
                    "s" => SemanticTag::S,
                    "del" => SemanticTag::Del,
                    "ins" => SemanticTag::Ins,
                    "code" => SemanticTag::Code,
                    "pre" => SemanticTag::Pre,
                    "small" => SemanticTag::Small,
                    "sub" => SemanticTag::Sub,
                    "sup" => SemanticTag::Sup,
                    "mark" => SemanticTag::Mark,
                    "kbd" => SemanticTag::Kbd,
                    "samp" => SemanticTag::Samp,
                    "var" => SemanticTag::Var,
                    "abbr" => SemanticTag::Abbr,
                    "cite" => SemanticTag::Cite,
                    "dfn" => SemanticTag::Dfn,
                    "time" => SemanticTag::Time,
                    "data" => SemanticTag::Data,
                    "br" => SemanticTag::Br,
                    "wbr" => SemanticTag::Wbr,
                    "bdi" => SemanticTag::Bdi,
                    "bdo" => SemanticTag::Bdo,
                    "ruby" => SemanticTag::Ruby,
                    "rt" => SemanticTag::Rt,
                    "rp" => SemanticTag::Rp,
                    "q" => SemanticTag::Q,
                    _ => SemanticTag::Unspecified,
                };
                node.set_semantic_tag(stag);
                if stag == SemanticTag::Bdi
                    && node.layout_style().layout_direction()
                        == layout_rust_proto::LayoutDirection::Unspecified
                {
                    node.layout_style_mut()
                        .set_layout_direction(layout_rust_proto::LayoutDirection::Auto);
                }
                NodeType::Text
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let lvl = tag_name[1..].parse::<i32>().unwrap_or(1);
                node.set_a11y_heading_level(lvl);
                let stag = match lvl {
                    1 => SemanticTag::H1,
                    2 => SemanticTag::H2,
                    3 => SemanticTag::H3,
                    4 => SemanticTag::H4,
                    5 => SemanticTag::H5,
                    6 => SemanticTag::H6,
                    _ => SemanticTag::Unspecified,
                };
                node.set_semantic_tag(stag);
                NodeType::Text
            }
            "Image" | "img" => {
                if tag_name == "img" {
                    node.set_semantic_tag(SemanticTag::Img);
                }
                NodeType::Image
            }
            // `type` picks the node type, for the HTML spelling and the
            // primitive alike: `<Input type="checkbox">` is a checkbox
            // everywhere, not a text field that the web alone dresses up.
            "input" | "Input" | "TextInput" => {
                let type_opt = elem.opening_element.attributes.iter().find_map(|attr| {
                    if let JSXAttributeItem::Attribute(jsx_attr) = attr {
                        let name = match &jsx_attr.name {
                            JSXAttributeName::Identifier(ident) => ident.name.as_str(),
                            JSXAttributeName::NamespacedName(ns) => ns.name.name.as_str(),
                        };
                        if name == "type" {
                            match &jsx_attr.value {
                                Some(JSXAttributeValue::StringLiteral(s)) => Some(s.value.as_str()),
                                Some(JSXAttributeValue::ExpressionContainer(c)) => {
                                    if let JSXExpression::StringLiteral(s) = &c.expression {
                                        Some(s.value.as_str())
                                    } else {
                                        None
                                    }
                                }
                                _ => None,
                            }
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                });
                match type_opt {
                    Some("checkbox") => NodeType::Checkbox,
                    Some("radio") => NodeType::RadioButton,
                    Some("range") => NodeType::Slider,
                    Some("date") | Some("time") | Some("datetime-local") => NodeType::DatePicker,
                    Some("submit") | Some("button") | Some("reset") => {
                        node.set_a11y_role("button");
                        NodeType::Button
                    }
                    _ => NodeType::Input,
                }
            }
            "Checkbox" => NodeType::Checkbox,
            "RadioButton" | "Radio" => NodeType::RadioButton,
            "Slider" => NodeType::Slider,
            "Switch" => NodeType::Switch,
            "Picker" | "select" => {
                if tag_name == "select" {
                    node.set_semantic_tag(SemanticTag::Select);
                }
                NodeType::Picker
            }
            "DatePicker" => NodeType::DatePicker,
            "textarea" => {
                node.set_input_multiline(true);
                node.set_semantic_tag(SemanticTag::Textarea);
                NodeType::Input
            }
            "option" | "Option" => {
                node.set_semantic_tag(SemanticTag::Option);
                NodeType::Text
            }
            "optgroup" => {
                node.set_semantic_tag(SemanticTag::Optgroup);
                NodeType::Box
            }
            "label" => {
                node.set_semantic_tag(SemanticTag::Label);
                text_or_box(elem)
            }
            "fieldset" => {
                node.set_a11y_role("group");
                node.set_semantic_tag(SemanticTag::Fieldset);
                NodeType::Box
            }
            "legend" => {
                node.set_semantic_tag(SemanticTag::Legend);
                NodeType::Text
            }
            "datalist" => {
                node.set_semantic_tag(SemanticTag::Datalist);
                NodeType::Box
            }
            "output" => {
                node.set_a11y_role("status");
                node.set_a11y_live(layout_rust_proto::A11YLiveMode::A11YLivePolite);
                node.set_semantic_tag(SemanticTag::Output);
                NodeType::Text
            }
            "ScrollView" => NodeType::ScrollView,
            "Svg" | "svg" => NodeType::Svg,
            "Video" | "video" => {
                if tag_name == "video" {
                    node.set_semantic_tag(SemanticTag::Video);
                }
                NodeType::Video
            }
            "Audio" | "audio" => {
                if tag_name == "audio" {
                    node.set_semantic_tag(SemanticTag::Audio);
                }
                NodeType::Audio
            }
            // An MCP App embed renders as a sandboxed frame (`lower/agents.rs`).
            "McpApp" => NodeType::Html,
            "Html" | "HTML" | "html" | "iframe" => {
                if tag_name == "iframe" {
                    node.set_semantic_tag(SemanticTag::Iframe);
                }
                NodeType::Html
            }
            "canvas" | "Canvas" => {
                if tag_name == "canvas" {
                    node.set_semantic_tag(SemanticTag::Canvas);
                }
                NodeType::Canvas
            }
            "Suspense" => NodeType::Suspense,
            "CameraView" => {
                node.class_selectors_mut().push("camera-view");
                NodeType::CameraView
            }
            "Dialog" | "dialog" => {
                if tag_name == "dialog" {
                    node.set_semantic_tag(SemanticTag::Dialog);
                }
                NodeType::Dialog
            }
            "Modal" => {
                node.set_dialog_modal(true);
                node.class_selectors_mut().push("modal");
                NodeType::Dialog
            }
            // A modal sheet anchored to the bottom edge (STATE_SEMANTICS.md
            // §14): Compose `ModalBottomSheet`, SwiftUI `.sheet`, Flutter
            // `showModalBottomSheet`. Its openness is a dialog's (`open`,
            // `visibleKey`); swiping it down, the scrim and Escape write
            // `false` back like a dialog's backdrop does.
            "BottomSheet" | "Sheet" => {
                node.set_dialog_modal(true);
                node.set_a11y_modal(true);
                node.set_dialog_presentation(layout_rust_proto::DialogPresentation::BottomSheet);
                NodeType::Dialog
            }
            // React Native's spinner: the progress indicator drawn as a ring
            // (`size="small" | "large"` is the typed `size`; `value` makes it
            // determinate).
            "ActivityIndicator" => {
                node.set_a11y_role("progressbar");
                node.set_progress_style(layout_rust_proto::ProgressStyle::Circular);
                NodeType::Progress
            }
            // A primitive whose props are still the component's own (React
            // Native's `barStyle`): see `is_component_props_tag`.
            "StatusBar" => NodeType::Box,
            "FlatList" | "SectionList" => NodeType::Each,
            "Drawer" => NodeType::Drawer,
            "details" | "Details" => {
                node.set_a11y_role("group");
                node.set_semantic_tag(SemanticTag::Details);
                NodeType::Box
            }
            "summary" | "Summary" => {
                node.set_a11y_role("button");
                node.set_semantic_tag(SemanticTag::Summary);
                NodeType::Box
            }
            "progress" | "ProgressBar" => {
                node.set_a11y_role("progressbar");
                if tag_name == "progress" {
                    node.set_semantic_tag(SemanticTag::Progress);
                }
                NodeType::Progress
            }
            "meter" | "Gauge" => {
                node.set_a11y_role("meter");
                if tag_name == "meter" {
                    node.set_semantic_tag(SemanticTag::Meter);
                }
                NodeType::Box
            }
            "Button" | "button" => {
                node.set_a11y_role("button");
                NodeType::Button
            }
            "Link" | "a" => {
                let has_block_children = elem.children.iter().any(|c| match c {
                    JSXChild::Element(el) => {
                        let child_tag = match &el.opening_element.name {
                            JSXElementName::Identifier(ident) => ident.name.as_str(),
                            JSXElementName::IdentifierReference(ident) => ident.name.as_str(),
                            JSXElementName::NamespacedName(ns) => ns.name.name.as_str(),
                            JSXElementName::MemberExpression(mem) => mem.property.name.as_str(),
                            JSXElementName::ThisExpression(_) => "this",
                        };
                        matches!(
                            child_tag,
                            "Box"
                                | "ZStack"
                                | "div"
                                | "VStack"
                                | "HStack"
                                | "Stack"
                                | "ScrollView"
                                | "Image"
                                | "img"
                                | "section"
                                | "article"
                                | "main"
                                | "header"
                                | "footer"
                                | "nav"
                                | "aside"
                                | "ul"
                                | "ol"
                                | "dl"
                                | "li"
                        )
                    }
                    _ => false,
                });

                node.set_a11y_role("link");
                node.set_semantic_tag(SemanticTag::A);

                if has_block_children {
                    NodeType::Box
                } else {
                    NodeType::Text
                }
            }
            "table" => {
                node.set_a11y_role("table");
                node.set_semantic_tag(SemanticTag::Table);
                NodeType::Stack
            }
            "thead" => {
                node.set_a11y_role("rowgroup");
                node.set_semantic_tag(SemanticTag::Thead);
                NodeType::Stack
            }
            "tbody" => {
                node.set_a11y_role("rowgroup");
                node.set_semantic_tag(SemanticTag::Tbody);
                NodeType::Stack
            }
            "tfoot" => {
                node.set_a11y_role("rowgroup");
                node.set_semantic_tag(SemanticTag::Tfoot);
                NodeType::Stack
            }
            "tr" => {
                node.set_a11y_role("row");
                node.layout_style_mut()
                    .set_direction(layout_rust_proto::StackDirection::Horizontal);
                node.set_semantic_tag(SemanticTag::Tr);
                NodeType::Stack
            }
            // A cell holding only text and inline content is itself the text
            // node (`<td>{row.id}</td>` renders `<td>1</td>`, not a `<span>`
            // inside the cell), as `label` is.
            "th" => {
                node.set_a11y_role("columnheader");
                node.set_semantic_tag(SemanticTag::Th);
                text_or_box(elem)
            }
            "td" => {
                node.set_a11y_role("cell");
                node.set_semantic_tag(SemanticTag::Td);
                text_or_box(elem)
            }
            "caption" => {
                node.set_a11y_role("caption");
                node.set_semantic_tag(SemanticTag::Caption);
                NodeType::Text
            }
            "colgroup" => {
                node.set_semantic_tag(SemanticTag::Colgroup);
                NodeType::Box
            }
            "col" => {
                node.set_semantic_tag(SemanticTag::Col);
                NodeType::Box
            }
            "figure" => {
                node.set_a11y_role("figure");
                node.set_semantic_tag(SemanticTag::Figure);
                NodeType::Box
            }
            "figcaption" => {
                node.set_a11y_role("caption");
                node.set_semantic_tag(SemanticTag::Figcaption);
                NodeType::Text
            }
            "menu" => {
                node.set_a11y_role("list");
                node.set_semantic_tag(SemanticTag::Menu);
                NodeType::Stack
            }
            "picture" => {
                node.set_semantic_tag(SemanticTag::Picture);
                NodeType::Box
            }
            "source" => {
                node.set_semantic_tag(SemanticTag::Source);
                NodeType::Box
            }
            "track" | "Track" => {
                node.set_semantic_tag(SemanticTag::Track);
                NodeType::Box
            }
            "math" => {
                node.set_semantic_tag(SemanticTag::Math);
                let src = self.module().source;
                let start = elem.span.start as usize;
                let end = (elem.span.end as usize).min(src.len());
                if start < end {
                    node.set_html_source(&src[start..end]);
                }
                self.report_non_standard_element("math", "Html", elem.opening_element.span);
                NodeType::Html
            }
            "template" => {
                node.set_semantic_tag(SemanticTag::Template);
                self.report_non_standard_element("template", "Box", elem.opening_element.span);
                NodeType::Box
            }
            "slot" => {
                node.set_semantic_tag(SemanticTag::Slot);
                self.report_non_standard_element("slot", "Box", elem.opening_element.span);
                NodeType::Box
            }
            "head" | "body" | "title" | "style" | "map" | "area" | "embed" | "object" | "param" => {
                let sem = match tag_name {
                    "head" => SemanticTag::Head,
                    "body" => SemanticTag::Body,
                    "title" => SemanticTag::Title,
                    "style" => SemanticTag::Style,
                    "map" => SemanticTag::Map,
                    "area" => SemanticTag::Area,
                    "embed" => SemanticTag::Embed,
                    "object" => SemanticTag::Object,
                    "param" => SemanticTag::Param,
                    _ => SemanticTag::Unspecified,
                };
                node.set_semantic_tag(sem);
                self.report_non_standard_element(tag_name, "Box", elem.opening_element.span);
                NodeType::Box
            }
            "Each" => NodeType::Each,
            "Router" => NodeType::Router,
            "Route" => NodeType::Route,
            "LazyView" => NodeType::LazyView,
            "ErrorBoundary" => NodeType::ErrorBoundary,
            // The generic host. A static `type` (alias `viewType`) names the
            // native-view package: it is the node's `custom_type`, the
            // registry key every platform resolves, as Kotlin's
            // `NativeView(type = …)` and a registered tag (`<Lottie>`) set it.
            "NativeView" => {
                self.lower_native_view_type(elem, node);
                NodeType::NativeView
            }
            "Slot" => NodeType::Box,
            _ => {
                if tag_name.starts_with(char::is_uppercase) {
                    if let Some((title, why, fix)) = self.out_of_scope_component(tag_name) {
                        let span = self.resolve_source_span(
                            elem.opening_element.span.start as usize,
                            (elem
                                .opening_element
                                .span
                                .end
                                .saturating_sub(elem.opening_element.span.start))
                                as usize,
                        );
                        let mut diag = AetherDiagnostic::error_code(
                            DiagnosticCode::UnresolvedImportedComponent,
                            format!("<{tag_name}> does not resolve to a component. {why}"),
                            self.walk.file_path.display().to_string(),
                        )
                        .with_title(title)
                        .with_target(tag_name, node.id().to_str().unwrap_or(""))
                        .with_span(span)
                        .with_explanation(
                            "Components are inlined at compile time and must resolve to a top-level function declaration in the current file or an imported module.",
                        )
                        .with_suggested_fix(&fix);
                        if let Some(edit) = self.missing_import_replacement(tag_name) {
                            diag = diag.with_replacement(
                                edit.start_offset,
                                edit.end_offset,
                                edit.replacement_text,
                            );
                        } else if let Some(edit) = self.builtin_import_removal(tag_name) {
                            diag = diag
                                .with_suggested_fix(format!(
                                    "<{tag_name}> is a built-in component: remove `{tag_name}` from this import."
                                ))
                                .with_replacement(
                                    edit.start_offset,
                                    edit.end_offset,
                                    edit.replacement_text,
                                );
                        }
                        self.sink.push(diag);
                        NodeType::Box
                    } else if let Some(import_src) =
                        self.module().imports.get(tag_name).map(|bound| bound.source)
                    {
                        let is_native_src = import_src == "aetherux"
                            || import_src == "aether"
                            || import_src.starts_with("@aether/")
                            || import_src.contains("native_views");
                        if let Some(builtin) = is_native_src
                            .then(|| Self::lower_builtin_component(tag_name, elem, node))
                            .flatten()
                        {
                            builtin
                        } else if is_native_src
                            && aether_web_ssr::native_views::is_registered_native_view(tag_name)
                        {
                            node.set_custom_type(tag_name);
                            NodeType::NativeView
                        } else if import_src.starts_with('.')
                            || import_src.contains("custom_types")
                            || import_src.contains("components")
                            || is_native_src
                        {
                            node.set_custom_type(tag_name);
                            NodeType::Custom
                        } else {
                            let span = self.resolve_source_span(
                                elem.opening_element.span.start as usize,
                                (elem
                                    .opening_element
                                    .span
                                    .end
                                    .saturating_sub(elem.opening_element.span.start))
                                    as usize,
                            );
                            self.sink.push(
                                AetherDiagnostic::error_code(
                                    DiagnosticCode::UnresolvedImportedComponent,
                                    &format!(
                                        "Symbol '{}' imported from '{}' does not resolve to a component, custom type, or registered native view.",
                                        tag_name, import_src
                                    ),
                                    &self.walk.file_path.display().to_string(),
                                )
                                .with_target(tag_name, node.id().to_str().unwrap_or(""))
                                .with_span(span),
                            );
                            NodeType::Box
                        }
                    } else if let Some((why, fix)) = self.uninlinable_component(tag_name) {
                        // A component this file declares, in a shape the
                        // inliner does not take (1.14).
                        let span = self.resolve_source_span(
                            elem.opening_element.span.start as usize,
                            (elem
                                .opening_element
                                .span
                                .end
                                .saturating_sub(elem.opening_element.span.start))
                                as usize,
                        );
                        self.sink.push(
                            AetherDiagnostic::error_code(
                                DiagnosticCode::UnresolvedImportedComponent,
                                format!("<{tag_name}> does not resolve to a component. {why}"),
                                self.walk.file_path.display().to_string(),
                            )
                            .with_title("Component Cannot Be Inlined")
                            .with_target(tag_name, node.id().to_str().unwrap_or(""))
                            .with_span(span)
                            .with_explanation(
                                "Components are inlined at compile time and must be declared as top-level `function` declarations.",
                            )
                            .with_suggested_fix(&fix),
                        );
                        NodeType::Box
                    } else if let Some(builtin) =
                        Self::lower_builtin_component(tag_name, elem, node)
                    {
                        builtin
                    } else {
                        let span = self.resolve_source_span(
                            elem.opening_element.span.start as usize,
                            (elem
                                .opening_element
                                .span
                                .end
                                .saturating_sub(elem.opening_element.span.start))
                                as usize,
                        );
                        let libraries = self.libraries_exporting(tag_name);
                        let (message, fix) = if libraries.len() > 1 {
                            (
                                format!(
                                    "<{tag_name}> is exported by more than one component library ({}), so it is not in scope without an import.",
                                    libraries.join(", ")
                                ),
                                format!("Import {tag_name} from the library you mean."),
                            )
                        } else {
                            (
                                format!(
                                    "Unknown component <{tag_name}>. Components, custom types, and native views must be explicitly imported before use."
                                ),
                                format!(
                                    "Import {{ {tag_name} }} from \"path/to/{tag_name}\" or \"/native_views/{tag_name}\"."
                                ),
                            )
                        };
                        self.sink.push(
                            AetherDiagnostic::error_code(
                                DiagnosticCode::UnresolvedImportedComponent,
                                message,
                                self.walk.file_path.display().to_string(),
                            )
                            .with_title("Unknown Component or Native View")
                            .with_target(tag_name, node.id().to_str().unwrap_or(""))
                            .with_span(span)
                            .with_explanation(
                                "Uppercase tags must either resolve to a built-in primitive, an in-scope local component, an explicitly imported symbol, or a component of a configured component library."
                            )
                            .with_suggested_fix(&fix),
                        );
                        NodeType::Box
                    }
                } else if tag_name.contains('-') {
                    // A custom element (`<my-widget>`): a host-rendered
                    // component, named by its tag.
                    node.set_custom_type(tag_name);
                    NodeType::Custom
                } else {
                    self.report_non_standard_element(tag_name, "Box", elem.opening_element.span);
                    NodeType::Box
                }
            }
        };
        node.set_type(mapped_type);

        if mapped_type == NodeType::Svg {
            return self.lower_svg_node(elem, node, tag_name, current_node_id);
        }

        if mapped_type == NodeType::Canvas {
            return self.lower_canvas_node(elem, node, tag_name, current_node_id);
        }

        if node.semantic_tag() == layout_rust_proto::SemanticTag::Math {
            for attr in &elem.opening_element.attributes {
                if let JSXAttributeItem::Attribute(jsx_attr) = attr {
                    let attr_name = match &jsx_attr.name {
                        JSXAttributeName::Identifier(ident) => ident.name.as_str(),
                        JSXAttributeName::NamespacedName(ns) => ns.name.name.as_str(),
                    };
                    self.validate_jsx_attribute(tag_name, current_node_id, attr_name, jsx_attr);
                    self.apply_attribute(
                        node,
                        tag_name,
                        attr_name,
                        jsx_attr.value.as_ref(),
                        jsx_attr.span.start,
                    )?;
                }
            }
            return Ok(());
        }

        if tag_name == "FlatList" || tag_name == "SectionList" {
            return self.lower_flat_list_repeater(elem, node, tag_name, current_node_id);
        }

        // Element-implied direction is a default: an explicit `direction` or
        // `flexDirection` style prop must win, so only set it when unset.
        if node.layout_style().direction().is_unset() {
            if tag_name == "HStack" || tag_name == "AppBar" || tag_name == "DialogActions" {
                node.layout_style_mut()
                    .set_direction(layout_rust_proto::StackDirection::Horizontal);
            } else if tag_name == "VStack"
                || tag_name == "ul"
                || tag_name == "ol"
                || tag_name == "dl"
            {
                node.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Vertical);
            }
        }

        if tag_name == "ScrollView" {
            node.layout_style_mut().set_flex_grow(1.0);
            node.set_scroll_indicator_visible(true);
        }

        // 2. Direct Typed Props Lowering
        //
        // The element-implied direction is held aside while the attributes
        // lower, so the axis is decided as inline `flexDirection` > the
        // `direction` attribute > the element default whatever order they
        // are written in: `direction` only fills an unset axis, so finding
        // one set means the style set it (see `layout_direction`).
        let implied_direction = node.layout_style().direction();
        if !implied_direction.is_unset() {
            node.layout_style_mut().set_direction(layout_rust_proto::StackDirection::Unspecified);
        }
        let prev_input_validity = if node.r#type() == NodeType::Input {
            let next_val = self.compute_input_validity(&elem.opening_element.attributes);
            std::mem::replace(&mut self.walk.input_validity, next_val)
        } else {
            self.walk.input_validity.take()
        };
        // The web runtime prevents a form's native submission unless it has
        // an `action`; a spread may carry one.
        let native_action = elem.opening_element.attributes.iter().any(|attr| match attr {
            JSXAttributeItem::Attribute(a) => a.is_identifier("action"),
            JSXAttributeItem::SpreadAttribute(_) => true,
        });
        let prev_native_action =
            std::mem::replace(&mut self.walk.form_has_native_action, native_action);
        // Only this element's own attributes: its children, fallback and
        // text lower with the flag as their own element sets it.
        let prev_component_props_element = std::mem::replace(
            &mut self.walk.component_props_element,
            is_component_props_tag(tag_name),
        );
        let is_mcp_app = tag_name == "McpApp";
        if is_mcp_app {
            self.begin_mcp_app(elem.opening_element.span);
        }
        for attr in &elem.opening_element.attributes {
            match attr {
                JSXAttributeItem::Attribute(jsx_attr) => {
                    let attr_name = match &jsx_attr.name {
                        JSXAttributeName::Identifier(ident) => ident.name.as_str(),
                        JSXAttributeName::NamespacedName(ns) => ns.name.name.as_str(),
                    };
                    // `<McpApp>`'s own props configure its embed, not the node.
                    if is_mcp_app && self.lower_mcp_app_attribute(attr_name, jsx_attr) {
                        continue;
                    }
                    // `<NativeView>`'s view type was read when the node was
                    // typed (`lower_native_view_type`); it is not a prop.
                    if tag_name == "NativeView" && is_native_view_type_attr(attr_name) {
                        continue;
                    }
                    if node.r#type() == NodeType::NativeView && attr_name == "props" {
                        if let Some(JSXAttributeValue::ExpressionContainer(c)) = &jsx_attr.value {
                            if let Some(Expression::ObjectExpression(obj)) =
                                c.expression.as_expression().map(Expression::without_parentheses)
                            {
                                if self.lower_native_view_props(node, obj) {
                                    continue;
                                }
                            }
                        }
                    }
                    self.validate_jsx_attribute(tag_name, current_node_id, attr_name, jsx_attr);
                    self.apply_attribute(
                        node,
                        tag_name,
                        attr_name,
                        jsx_attr.value.as_ref(),
                        jsx_attr.span.start,
                    )?;
                }
                JSXAttributeItem::SpreadAttribute(spread) => {
                    self.apply_host_spread_attribute(
                        node,
                        tag_name,
                        spread,
                        !elem.children.is_empty(),
                    )?;
                }
            }
        }
        self.walk.component_props_element = prev_component_props_element;
        if is_mcp_app {
            self.finish_mcp_app(elem, node);
        }
        self.walk.input_validity = prev_input_validity;
        self.walk.form_has_native_action = prev_native_action;
        if !implied_direction.is_unset() && node.layout_style().direction().is_unset() {
            node.layout_style_mut().set_direction(implied_direction);
        }

        self.validate_jsx_element_post_attributes(tag_name, current_node_id, elem);

        if node.r#type() == NodeType::Box {
            self.validate_box_content_distribution(tag_name, current_node_id, elem, node);
        }

        if (tag_name == "Button" || tag_name == "button") && self.walk.inside_form {
            if node.button_type() == layout_rust_proto::ButtonType::Unspecified {
                node.set_button_type(layout_rust_proto::ButtonType::Submit);
            }
        }

        if node.r#type() == NodeType::Input {
            let state_key = node.input_state_key().to_str().unwrap_or("").to_string();
            if !state_key.is_empty() {
                let mut rules = node.validation_rules_mut();
                for i in 0..rules.len() {
                    if let Some(mut rule) = rules.get_mut(i) {
                        if !rule.has_cel_condition() {
                            let rt = rule.rule_type().to_str().unwrap_or("");
                            if rt == "required" {
                                rule.set_cel_condition(crate::expr::lower::build_cel_required(
                                    &state_key,
                                ));
                            } else if rt == "pattern" && !rule.pattern().is_empty() {
                                let pat = rule.pattern().to_str().unwrap_or("");
                                rule.set_cel_condition(crate::expr::lower::build_cel_matches(
                                    &state_key, pat,
                                ));
                            }
                        }
                    }
                }
            }
        }

        // Automatic Image Optimization: zero-CLS dimensions, preload priority, and default LQIP
        if node.r#type() == NodeType::Image {
            let img_url = node.url().to_str().unwrap_or("").to_string();
            if !img_url.is_empty() {
                if node.image_priority() {
                    let mut already_preloaded = false;
                    for p in self.screen.preload_images().iter() {
                        if p.to_str().unwrap_or("") == img_url {
                            already_preloaded = true;
                            break;
                        }
                    }
                    if !already_preloaded {
                        self.screen.preload_images_mut().push(&img_url);
                    }
                }

                // An explicit `placeholder="none"` arrives as the typed field
                // set to the empty string, which is why presence rather than
                // emptiness is the question being asked here.
                let is_explicit_none =
                    node.has_image_placeholder() && node.image_placeholder().is_empty();

                if node.image_width() == 0 || node.image_height() == 0 {
                    let current_screen_id = self.screen.screen_id().to_str().unwrap_or("/index");
                    if let Some(meta) = aether_web_ssr::lookup_cached_image_metadata(
                        &img_url,
                        current_screen_id,
                        self.opts.resolve_dir.as_deref().map(std::path::Path::new),
                    ) {
                        if node.image_width() == 0 {
                            node.set_image_width(meta.width as i32);
                        }
                        if node.image_height() == 0 {
                            node.set_image_height(meta.height as i32);
                        }
                        if !is_explicit_none
                            && node.image_placeholder().is_empty()
                            && !meta.placeholder.is_empty()
                        {
                            node.set_image_placeholder(&meta.placeholder);
                        }
                        if !meta.srcset.is_empty() && node.image_srcset().is_empty() {
                            node.set_image_srcset(&meta.srcset);
                        }
                    }
                } else if !is_explicit_none && node.image_placeholder().is_empty() {
                    let w = node.image_width() as u32;
                    let h = node.image_height() as u32;
                    node.set_image_placeholder(&aether_web_ssr::generate_lqip_placeholder(
                        w, h, None,
                    ));
                }

                let current_ph = node.image_placeholder().to_str().unwrap_or("");
                if current_ph.starts_with('#') {
                    let w = if node.image_width() > 0 { node.image_width() as u32 } else { 100 };
                    let h = if node.image_height() > 0 { node.image_height() as u32 } else { 100 };
                    node.set_image_placeholder(&aether_web_ssr::generate_lqip_placeholder(
                        w,
                        h,
                        Some(current_ph),
                    ));
                }
            }
        }

        finish_validation_rules(node);
        self.finish_form_enc_type(elem, node);

        // Generate pairwise compound classes for O(1) mobile stylesheet lookup
        // (the web renderer leaves them out of `class`: `is_compound_class`).
        if node.class_selectors().len() >= 2 {
            let classes: Vec<String> = node
                .class_selectors()
                .iter()
                .map(|s| s.to_str().unwrap_or("").to_string())
                .collect();
            let mut compounds = Vec::new();
            for (i, c1) in classes.iter().enumerate() {
                for c2 in &classes[i + 1..] {
                    let compound = aether_web_ssr::css::compound_class_name(c1, c2);
                    if !compounds.contains(&compound) {
                        compounds.push(compound);
                    }
                }
            }
            for comp in compounds {
                node.class_selectors_mut().push(&comp);
            }
        }

        // `<McpApp>` children were refused by `finish_mcp_app`; its frame's
        // document is the embed's, never inline markup.
        if mapped_type == NodeType::Html && !is_mcp_app {
            let has_non_empty_child = elem.children.iter().any(|c| match c {
                JSXChild::Text(t) => !t.value.trim().is_empty(),
                _ => true,
            });
            let meaningful_children: Vec<&'a JSXChild<'a>> = if has_non_empty_child {
                elem.children
                    .iter()
                    .filter(|c| match c {
                        JSXChild::Text(t) => !t.value.trim().is_empty(),
                        _ => true,
                    })
                    .collect()
            } else {
                Vec::new()
            };

            if meaningful_children.len() == 1 {
                match self.extract_html_child_source(meaningful_children[0]) {
                    HtmlChildKind::Static(raw_html) => {
                        node.set_html_source(&*raw_html);
                    }
                    HtmlChildKind::Dynamic(expr) => {
                        let cel_ast = self.to_proto_cel(expr);
                        push_binding(node, "html_source", cel_ast);
                    }
                    HtmlChildKind::Invalid => {}
                }
            } else if meaningful_children.len() > 1 {
                let mut static_accum = String::new();
                let mut has_dynamic = false;
                let mut has_error = false;
                for child in &meaningful_children {
                    match self.extract_html_child_source(child) {
                        HtmlChildKind::Static(s) => {
                            static_accum.push_str(&s);
                        }
                        HtmlChildKind::Dynamic(_) => {
                            has_dynamic = true;
                        }
                        HtmlChildKind::Invalid => {
                            has_error = true;
                        }
                    }
                }
                if has_dynamic {
                    let span = self.resolve_source_span(
                        elem.span.start as usize,
                        (elem.span.end.saturating_sub(elem.span.start)) as usize,
                    );
                    self.sink.push(
                        AetherDiagnostic::error_code(
                            DiagnosticCode::MultipleDynamicHtmlChildren,
                            "Multiple dynamic children in <Html> are not supported; combine them into a single string expression or template literal.",
                            &*self.walk.file_path.to_string_lossy(),
                        )
                        .with_span(span)
                        .with_component_name("Html")
                        .with_explanation(
                            "<Html> maps to a single iframe/WebView source document. Multiple dynamic children cannot be independently assigned to the iframe source."
                        )
                        .with_suggested_fix(
                            "Use template string interpolation: <Html>{`${header}${content}`}</Html>"
                        ),
                    );
                } else if !has_error && !static_accum.is_empty() {
                    node.set_html_source(&static_accum);
                }
            }

            return Ok(());
        }

        // 3. Lower Children
        let has_nested_elements = elem.children.iter().any(|c| match c {
            JSXChild::Element(_) | JSXChild::Fragment(_) => true,
            JSXChild::ExpressionContainer(ec) => ec
                .expression
                .as_expression()
                .is_some_and(|e| self.expr_renders_jsx_in(e, self.scope.view, 8)),
            _ => false,
        });
        if mapped_type == NodeType::Text && !has_nested_elements {
            enum TextPart<'p> {
                Static(Cow<'p, str>),
                Dynamic(expr_rust_proto::Expr),
            }
            let mut parts: Vec<TextPart<'a>> = Vec::new();
            for child in &elem.children {
                match child {
                    // The JSX whitespace rule, as React renders it: text on
                    // one line kept as written (`<Text> Save </Text>` is
                    // `" Save "`), lines joined with one space. (A lone child
                    // used to be trimmed, and lines kept their breaks and
                    // indentation.)
                    JSXChild::Text(t) => {
                        if let Some(text) = super::tree::jsx_text(t.value.as_str()) {
                            parts.push(TextPart::Static(text));
                        }
                    }
                    JSXChild::ExpressionContainer(c) => match &c.expression {
                        JSXExpression::StringLiteral(s) => {
                            parts.push(TextPart::Static(Cow::Borrowed(s.value.as_str())))
                        }
                        JSXExpression::NumericLiteral(n) => {
                            parts.push(TextPart::Static(number_text(n)))
                        }
                        JSXExpression::BooleanLiteral(b) => {
                            parts.push(TextPart::Static(bool_text(b.value)))
                        }
                        _ => {
                            if let Some(expr) = c.expression.as_expression() {
                                match expr.without_parentheses() {
                                    Expression::BooleanLiteral(b) => {
                                        parts.push(TextPart::Static(bool_text(b.value)));
                                        continue;
                                    }
                                    Expression::NumericLiteral(n) => {
                                        parts.push(TextPart::Static(number_text(n)));
                                        continue;
                                    }
                                    Expression::StringLiteral(s) => {
                                        parts.push(TextPart::Static(Cow::Borrowed(
                                            s.value.as_str(),
                                        )));
                                        continue;
                                    }
                                    Expression::Identifier(ident) => {
                                        if let Some(Bound {
                                            value: BoundValue::String(s), ..
                                        }) = self.bound(ident.name.as_str())
                                        {
                                            parts.push(TextPart::Static(Cow::Borrowed(s)));
                                            continue;
                                        }
                                    }
                                    Expression::StaticMemberExpression(mem) => {
                                        let full_path = format!(
                                            "{}.{}",
                                            match mem.object.without_parentheses() {
                                                Expression::Identifier(id) => id.name.as_str(),
                                                _ => "",
                                            },
                                            mem.property.name.as_str()
                                        );
                                        if let Some(Bound {
                                            value: BoundValue::String(s), ..
                                        }) = self.bound(&full_path)
                                        {
                                            parts.push(TextPart::Static(Cow::Borrowed(s)));
                                            continue;
                                        }
                                    }
                                    _ => {}
                                }
                                let proto_cel = self.to_proto_cel(expr);
                                parts.push(match crate::expr::const_fold::const_text(&proto_cel) {
                                    Some(text) => TextPart::Static(Cow::Owned(text)),
                                    None => TextPart::Dynamic(proto_cel),
                                });
                            }
                        }
                    },
                    _ => {}
                }
            }
            let has_dynamic = parts.iter().any(|p| matches!(p, TextPart::Dynamic(_)));
            if !has_dynamic {
                let mut text = TextRun::default();
                for part in parts {
                    if let TextPart::Static(s) = part {
                        text.push(s);
                    }
                }
                if let Some(text) = text.finish() {
                    node.set_text_value(&*text);
                }
            } else {
                // The children join as a string whatever they hold, and
                // `_+_` concatenates only when an operand is one. The fold
                // is left-associative, so once a string is on the left it
                // stays there; the one addition that can lack a string is
                // the first, when the first two children are both
                // expressions (`<Text>{a}{b} items</Text>`: `a + b` would
                // add two numbers). Seed an empty string then -- the same
                // rule as a template literal's (`expr/lower.rs`).
                let first_two_are_dynamic =
                    matches!(parts.as_slice(), [TextPart::Dynamic(_), TextPart::Dynamic(_), ..]);
                if first_two_are_dynamic {
                    parts.insert(0, TextPart::Static(Cow::Borrowed("")));
                }
                let combined = parts
                    .into_iter()
                    .map(|part| match part {
                        TextPart::Static(s) => {
                            let mut e = expr_rust_proto::Expr::new();
                            e.const_expr_mut().set_string_value(&*s);
                            e
                        }
                        TextPart::Dynamic(e) => e,
                    })
                    .reduce(|lhs, rhs| cel_binary("_+_", lhs, rhs));
                if let Some(expr) = combined {
                    push_binding(node, "value", expr);
                }
            }
        } else if mapped_type == NodeType::Text
            && tag_name != "option"
            && tag_name != "Option"
            && self.try_lower_static_inline_styled_runs(&elem.children, node)
        {
            // All inline children are static text or static inline formatting
            // tags (`<strong>`, `<code>`, `<em>`, `<a>`, etc.) and have been
            // folded into `node.text_value` + `node.styled_runs` with zero
            // child `UINode` allocations.
        } else {
            let prev_inside_form = self.walk.inside_form;
            if tag_name == "form" {
                self.walk.inside_form = true;
            }
            let is_picture = node.semantic_tag() == SemanticTag::Picture;
            // A closed `Dialog` / `Drawer` is unmounted until opened: its
            // content renders under its `open` condition.
            let overlay_guard = self.overlay_open_guard(elem, mapped_type);
            if tag_name == "DialogActions" {
                if let Some((dismiss_child, confirm_child)) =
                    self.dialog_actions_reordered_pair(elem)
                {
                    self.lower_jsx_child(&mut Parent::Node(node), dismiss_child)?;
                    self.lower_jsx_child(&mut Parent::Node(node), confirm_child)?;
                } else {
                    self.lower_jsx_children(&mut Parent::Node(node), &elem.children, None)?;
                }
            } else {
                // A `<picture>`'s `<source>`s are not views: `lower_picture_sources`
                // reads them into the `<img>`'s `image_sources` below.
                let children = elem.children.iter().filter(|child| {
                    !(is_picture
                        && matches!(child, JSXChild::Element(e)
                            if get_element_tag_name(&e.opening_element.name) == "source"))
                });
                if mapped_type != NodeType::Picker {
                    self.lower_jsx_children(
                        &mut Parent::Node(node),
                        children,
                        overlay_guard.as_ref(),
                    )?;
                } else {
                    for child in children {
                        // `<optgroup>` is a grouping label, not a view: no platform
                        // renders it as a box. Its options belong in the parent's
                        // option list, tagged with the group heading, or the mobile
                        // clients — which only read `select_options` — see an empty
                        // picker.
                        if let JSXChild::Element(child_elem) = child {
                            if get_element_tag_name(&child_elem.opening_element.name) == "optgroup"
                            {
                                let group_label = self
                                    .static_attribute_value(child_elem, "label")
                                    .unwrap_or(Cow::Borrowed(""));
                                for grandchild in &child_elem.children {
                                    self.lower_jsx_child(
                                        &mut Parent::Picker {
                                            picker: node,
                                            group_label: &group_label,
                                        },
                                        grandchild,
                                    )?;
                                }
                                continue;
                            }
                        }
                        self.lower_jsx_child(
                            &mut Parent::Picker { picker: node, group_label: "" },
                            child,
                        )?;
                    }
                }
            }
            self.walk.inside_form = prev_inside_form;
            if node.semantic_tag() == SemanticTag::Picture {
                self.lower_picture_sources(elem, node);
            }
            if matches!(
                mapped_type,
                NodeType::Suspense
                    | NodeType::Custom
                    | NodeType::NativeView
                    | NodeType::LazyView
                    | NodeType::ErrorBoundary
                    | NodeType::Screen
                    | NodeType::Audio
                    | NodeType::Icon
                    | NodeType::SegmentedControl
            ) {
                for attr in &elem.opening_element.attributes {
                    let JSXAttributeItem::Attribute(jsx_attr) = attr else {
                        continue;
                    };
                    let attr_name = match &jsx_attr.name {
                        JSXAttributeName::Identifier(ident) => ident.name.as_str(),
                        JSXAttributeName::NamespacedName(ns) => ns.name.name.as_str(),
                    };
                    if attr_name != "fallback" {
                        continue;
                    }
                    let (element, expression) = match &jsx_attr.value {
                        Some(JSXAttributeValue::Element(el)) => (Some(&**el), None),
                        Some(JSXAttributeValue::ExpressionContainer(c)) => {
                            (None, c.expression.as_expression())
                        }
                        _ => (None, None),
                    };
                    if element.is_none() && expression.is_none() {
                        continue;
                    }
                    self.emit(
                        &mut Parent::Node(node),
                        |cx, fallback| -> Result<(), CompileError> {
                            fallback.set_type(NodeType::Fallback);
                            if let Some(el) = element {
                                cx.lower_jsx_element(&mut Parent::Node(fallback), el)?;
                            }
                            if let Some(expr) = expression {
                                cx.lower_jsx_expression(&mut Parent::Node(fallback), expr)?;
                            }
                            // The fallback takes its id after its children's, as
                            // it did when it was built last.
                            cx.walk.current_span = attr.span();
                            cx.walk.current_tag_kind = crate::span_table::TAG_KIND_FALLBACK;
                            cx.assign_next_node_id(fallback);
                            Ok(())
                        },
                    )?;
                }
            }
        }

        // After the children: AE1081 reads the rows as lowered.
        if node.r#type() == NodeType::ScrollView {
            self.validate_scroll_item_size(tag_name, current_node_id, elem, node);
        }

        if tag_name == "Chip" && node.r#type() != NodeType::Custom {
            finish_chip_classes(node);
        }
        if node.r#type() == NodeType::Icon {
            self.finish_icon_name(elem, node);
        }
        self.finish_link_actions(elem, tag_name, node);
        self.finish_visibility_actions(elem, node);
        self.finish_form_enc_type(elem, node);

        Ok(())
    }

    /// When `<DialogActions>` has two button children authored in
    /// `[confirm, dismiss]` order (e.g. primary/confirm button first,
    /// cancel/dismiss button second), returns `Some((dismiss, confirm))` so the
    /// lowered tree normalizes to `[dismiss, confirm]` (matching both iOS HIG
    /// leading-cancel / trailing-confirm and Material 3 trailing-cluster
    /// dismiss-left-of-confirm).
    fn dialog_actions_reordered_pair(
        &self,
        elem: &'a JSXElement<'a>,
    ) -> Option<(&'a JSXChild<'a>, &'a JSXChild<'a>)> {
        let mut elem_children = Vec::new();
        for child in &elem.children {
            match child {
                JSXChild::Text(t) if t.value.trim().is_empty() => continue,
                JSXChild::Element(el) => elem_children.push((child, &**el)),
                _ => return None,
            }
        }
        if elem_children.len() != 2 {
            return None;
        }
        let (first_child, first_el) = elem_children[0];
        let (second_child, second_el) = elem_children[1];

        let is_confirm_el = |el: &'a JSXElement<'a>| -> bool {
            let variant = self.static_attribute_value(el, "variant").unwrap_or_default();
            let data_role = self.static_attribute_value(el, "data-role").unwrap_or_default();
            let role = self.static_attribute_value(el, "role").unwrap_or_default();
            let btn_type = self.static_attribute_value(el, "type").unwrap_or_default();
            let class_name = self.static_attribute_value(el, "className").unwrap_or_default();
            variant.eq_ignore_ascii_case("primary")
                || variant.eq_ignore_ascii_case("destructive")
                || data_role.eq_ignore_ascii_case("confirm")
                || role.eq_ignore_ascii_case("confirm")
                || btn_type.eq_ignore_ascii_case("submit")
                || class_name.contains("primary")
                || class_name.contains("confirm")
        };
        let is_dismiss_el = |el: &'a JSXElement<'a>| -> bool {
            let variant = self.static_attribute_value(el, "variant").unwrap_or_default();
            let data_role = self.static_attribute_value(el, "data-role").unwrap_or_default();
            let role = self.static_attribute_value(el, "role").unwrap_or_default();
            let class_name = self.static_attribute_value(el, "className").unwrap_or_default();
            let text_is_dismiss = el.children.iter().any(|c| match c {
                JSXChild::Text(t) => {
                    let s = t.value.trim();
                    s.eq_ignore_ascii_case("cancel") || s.eq_ignore_ascii_case("dismiss")
                }
                _ => false,
            });
            variant.eq_ignore_ascii_case("secondary")
                || variant.eq_ignore_ascii_case("outline")
                || variant.eq_ignore_ascii_case("ghost")
                || data_role.eq_ignore_ascii_case("cancel")
                || data_role.eq_ignore_ascii_case("dismiss")
                || role.eq_ignore_ascii_case("cancel")
                || role.eq_ignore_ascii_case("dismiss")
                || class_name.contains("cancel")
                || class_name.contains("dismiss")
                || text_is_dismiss
        };

        if !is_dismiss_el(first_el)
            && (is_confirm_el(first_el) || is_dismiss_el(second_el))
            && is_dismiss_el(second_el)
        {
            Some((second_child, first_child))
        } else {
            None
        }
    }

    /// The text a static expression stands for -- a literal, a name bound to
    /// one, an image import, a literal array or object as JSON -- borrowed
    /// from the source wherever the source spells it the same way.
    pub(super) fn extract_static_expr_value(
        &self,
        expr: &'a Expression<'a>,
    ) -> Option<Cow<'a, str>> {
        self.extract_static_expr_value_in(expr, self.scope.view)
    }

    /// [`Self::extract_static_expr_value`] for an expression written at
    /// `view`: a value followed out of a prop or constant is read where it
    /// was written.
    pub(super) fn extract_static_expr_value_in(
        &self,
        expr: &'a Expression<'a>,
        view: View,
    ) -> Option<Cow<'a, str>> {
        let unwrapped = expr.without_parentheses();
        match unwrapped {
            Expression::StringLiteral(s) => Some(Cow::Borrowed(s.value.as_str())),
            Expression::NumericLiteral(n) => Some(number_text(n)),
            Expression::BooleanLiteral(b) => Some(bool_text(b.value)),
            Expression::Identifier(ident) => {
                if let Some(img_path) = self.image_import(ident.name.as_str()) {
                    return Some(Cow::Owned(img_path.to_owned()));
                }
                match self.bound_in(ident.name.as_str(), view)? {
                    Bound { value: BoundValue::String(s), .. } => Some(Cow::Borrowed(s)),
                    Bound { value: BoundValue::Number(n), .. } => Some(Cow::Owned(n.to_string())),
                    Bound { value: BoundValue::Bool(b), .. } => Some(bool_text(b)),
                    Bound { value: BoundValue::Expression(e), view } => {
                        self.extract_static_expr_value_in(e, view)
                    }
                    _ => None,
                }
            }
            Expression::StaticMemberExpression(mem) => {
                if let Expression::Identifier(obj_id) = mem.object.without_parentheses() {
                    if mem.property.name.as_str() == "src" {
                        if let Some(img_path) = self.image_import(obj_id.name.as_str()) {
                            return Some(Cow::Owned(img_path.to_owned()));
                        }
                    }
                }
                None
            }
            Expression::ArrayExpression(_) | Expression::ObjectExpression(_) => {
                literal_json(unwrapped)
                    .map(|jv| Cow::Owned(serde_json::to_string(&jv).unwrap_or_default()))
            }
            _ => None,
        }
    }

    pub(super) fn extract_static_template_literal(
        &self,
        tpl: &TemplateLiteral<'a>,
    ) -> Option<String> {
        self.extract_static_template_literal_in(tpl, self.scope.view)
    }

    /// [`Self::extract_static_template_literal`] for a literal written at `view`.
    pub(super) fn extract_static_template_literal_in(
        &self,
        tpl: &TemplateLiteral<'a>,
        view: View,
    ) -> Option<String> {
        let mut out = String::new();
        for (i, quasi) in tpl.quasis.iter().enumerate() {
            out.push_str(
                quasi.value.cooked.as_ref().map_or(quasi.value.raw.as_str(), |c| c.as_str()),
            );
            if i < tpl.expressions.len() {
                if let Some(static_val) =
                    self.extract_static_expr_value_in(&tpl.expressions[i], view)
                {
                    out.push_str(&static_val);
                } else {
                    return None;
                }
            }
        }
        Some(out)
    }

    /// What `child` contributes to an `<Html>` document. Anything that is
    /// not text or an expression is reported (AE1015) and yields `Invalid`.
    pub(super) fn extract_html_child_source(
        &mut self,
        child: &'a JSXChild<'a>,
    ) -> HtmlChildKind<'a> {
        match child {
            JSXChild::Text(text) => HtmlChildKind::Static(Cow::Borrowed(text.value.as_str())),
            JSXChild::ExpressionContainer(c) => {
                if let Some(expr) = c.expression.as_expression() {
                    let unwrapped = expr.without_parentheses();

                    // Check if expression resolves to a static constant or string literal
                    if let Some(static_str) = self.extract_static_expr_value(unwrapped) {
                        HtmlChildKind::Static(static_str)
                    } else if let Expression::TemplateLiteral(tpl) = unwrapped {
                        if let Some(static_str) = self.extract_static_template_literal(tpl) {
                            HtmlChildKind::Static(Cow::Owned(static_str))
                        } else {
                            // Dynamic template literal -> lowered to CEL string concatenation
                            HtmlChildKind::Dynamic(expr)
                        }
                    } else {
                        // Dynamic expression (e.g. identifier bound to useState/prop)
                        HtmlChildKind::Dynamic(expr)
                    }
                } else {
                    HtmlChildKind::Static(Cow::Borrowed(""))
                }
            }
            JSXChild::Element(elem) => {
                let tag_name = get_element_tag_name(&elem.opening_element.name);
                let (start, end) = (elem.span.start, elem.span.end);
                let span =
                    self.resolve_source_span(start as usize, (end.saturating_sub(start)) as usize);

                self.sink.push(
                    AetherDiagnostic::error_code(
                        DiagnosticCode::InvalidHtmlChild,
                        &format!(
                            "JSX element '{}' is not supported inside <Html>. <Html> only accepts HTML strings as children (e.g., <Html>{{'<div>...</div>'}}</Html> or <Html>{{htmlContent}}</Html>). To render native components, place them directly in the layout without an <Html> wrapper.",
                            tag_name
                        ),
                        &*self.walk.file_path.to_string_lossy(),
                    )
                    .with_span(span)
                    .with_component_name("Html")
                    .with_explanation(
                        "<Html> renders an isolated iframe or WebView for external HTML documents. Native JSX components cannot cross the iframe boundary and cannot be rendered inside it."
                    )
                    .with_suggested_fix(
                        "Wrap the HTML markup in a template literal or string expression, or place the component directly in the layout without an <Html> wrapper."
                    ),
                );
                HtmlChildKind::Invalid
            }
            JSXChild::Fragment(frag) => {
                let (start, end) = (frag.span.start, frag.span.end);
                let span =
                    self.resolve_source_span(start as usize, (end.saturating_sub(start)) as usize);

                self.sink.push(
                    AetherDiagnostic::error_code(
                        DiagnosticCode::InvalidHtmlChild,
                        "JSX fragments are not supported inside <Html>. <Html> only accepts HTML strings as children.",
                        &*self.walk.file_path.to_string_lossy(),
                    )
                    .with_span(span)
                    .with_component_name("Html")
                    .with_explanation(
                        "<Html> renders an isolated iframe or WebView for external HTML documents. Native JSX components cannot cross the iframe boundary and cannot be rendered inside it."
                    )
                    .with_suggested_fix(
                        "Pass an HTML string or template literal directly to <Html>."
                    ),
                );
                HtmlChildKind::Invalid
            }
            JSXChild::Spread(spread) => {
                let (start, end) = (spread.span.start, spread.span.end);
                let span =
                    self.resolve_source_span(start as usize, (end.saturating_sub(start)) as usize);
                self.sink.push(
                    AetherDiagnostic::error_code(
                        DiagnosticCode::InvalidHtmlChild,
                        "Spread children are not supported inside <Html>. <Html> only accepts HTML strings as children.",
                        &*self.walk.file_path.to_string_lossy(),
                    )
                    .with_span(span)
                    .with_component_name("Html")
                    .with_explanation(
                        "<Html> renders an isolated iframe or WebView for external HTML documents; its content has to be one string the compiler can see or bind."
                    )
                    .with_suggested_fix("Pass an HTML string or template literal directly to <Html>."),
                );
                HtmlChildKind::Invalid
            }
        }
    }

    pub(super) fn expr_to_initial_json(&self, expr: &Expression<'a>) -> serde_json::Value {
        self.expr_to_initial_json_in(expr, self.scope.view)
    }

    /// [`Self::expr_to_initial_json`] for an expression written at `view`.
    pub(super) fn expr_to_initial_json_in(
        &self,
        expr: &Expression<'a>,
        view: View,
    ) -> serde_json::Value {
        let unwrapped = expr.without_parentheses();
        match unwrapped {
            Expression::StringLiteral(s) => serde_json::Value::String(s.value.to_string()),
            Expression::NumericLiteral(n) => json_number(n.value),
            Expression::BooleanLiteral(b) => serde_json::Value::Bool(b.value),
            Expression::NullLiteral(_) => serde_json::Value::Null,
            Expression::ArrayExpression(arr) => {
                let elements: Vec<serde_json::Value> = arr
                    .elements
                    .iter()
                    .filter_map(|el| {
                        el.as_expression().map(|e| self.expr_to_initial_json_in(e, view))
                    })
                    .collect();
                serde_json::Value::Array(elements)
            }
            Expression::ObjectExpression(obj) => {
                let mut map = serde_json::Map::new();
                for prop in &obj.properties {
                    if let ObjectPropertyKind::ObjectProperty(p) = prop {
                        let key_name = match &p.key {
                            PropertyKey::StaticIdentifier(ident) => Some(ident.name.to_string()),
                            PropertyKey::Identifier(ident) => Some(ident.name.to_string()),
                            PropertyKey::StringLiteral(str_lit) => Some(str_lit.value.to_string()),
                            _ => None,
                        };
                        if let Some(k) = key_name {
                            map.insert(k, self.expr_to_initial_json_in(&p.value, view));
                        }
                    }
                }
                serde_json::Value::Object(map)
            }
            Expression::Identifier(ident) => {
                let name = ident.name.as_str();
                if let Some(init_val) = self.state.initial.get(name) {
                    return init_val.clone();
                }
                if let Some((_, Binding::StateValue { key })) =
                    self.binding_named_within(name, view.body)
                {
                    if let Some(init_val) = self.state.initial.get(key) {
                        return init_val.clone();
                    }
                }
                match self.bound_in(name, view) {
                    Some(Bound { value: BoundValue::String(s), .. }) => {
                        serde_json::Value::String(s.to_owned())
                    }
                    Some(Bound { value: BoundValue::Number(n), .. }) => serde_json::json!(n),
                    Some(Bound { value: BoundValue::Bool(b), .. }) => serde_json::Value::Bool(b),
                    Some(Bound { value: BoundValue::Expression(e), view }) => {
                        self.expr_to_initial_json_in(e, view)
                    }
                    _ => serde_json::Value::Null,
                }
            }
            Expression::LogicalExpression(logical) => {
                let left = self.expr_to_initial_json_in(&logical.left, view);
                let is_truthy =
                    !matches!(&left, serde_json::Value::Null | serde_json::Value::Bool(false))
                        && left.as_f64() != Some(0.0)
                        && left.as_str() != Some("");
                let keep_left = match logical.operator {
                    LogicalOperator::Or => is_truthy,
                    LogicalOperator::Coalesce => !left.is_null(),
                    LogicalOperator::And => !is_truthy,
                };
                if keep_left {
                    left
                } else {
                    self.expr_to_initial_json_in(&logical.right, view)
                }
            }
            Expression::ConditionalExpression(cond) => {
                let t = self.expr_to_initial_json_in(&cond.test, view);
                let is_truthy =
                    !matches!(&t, serde_json::Value::Null | serde_json::Value::Bool(false))
                        && t.as_f64() != Some(0.0)
                        && t.as_str() != Some("");
                let branch = if is_truthy { &cond.consequent } else { &cond.alternate };
                self.expr_to_initial_json_in(branch, view)
            }
            _ => serde_json::Value::Null,
        }
    }

    pub(super) fn is_static_expr(&self, expr: &Expression<'a>) -> bool {
        self.is_static_expr_in(expr, self.scope.view)
    }

    /// [`Self::is_static_expr`] for an expression written at `view`.
    pub(super) fn is_static_expr_in(&self, expr: &Expression<'a>, view: View) -> bool {
        let unwrapped = expr.without_parentheses();
        match unwrapped {
            Expression::StringLiteral(_)
            | Expression::NumericLiteral(_)
            | Expression::BooleanLiteral(_)
            | Expression::NullLiteral(_) => true,
            Expression::Identifier(ident) => matches!(
                self.bound_in(ident.name.as_str(), view).map(|bound| bound.value),
                Some(
                    BoundValue::String(_)
                        | BoundValue::Number(_)
                        | BoundValue::Bool(_)
                        | BoundValue::Null
                )
            ),
            Expression::ArrayExpression(arr) => arr.elements.iter().all(|el| match el {
                ArrayExpressionElement::SpreadElement(_) => false,
                ArrayExpressionElement::Elision(_) => true,
                _ => el.as_expression().map_or(false, |e| self.is_static_expr_in(e, view)),
            }),
            Expression::ObjectExpression(obj) => obj.properties.iter().all(|p| match p {
                ObjectPropertyKind::ObjectProperty(prop) => {
                    self.is_static_expr_in(&prop.value, view)
                }
                _ => false,
            }),
            Expression::TemplateLiteral(tpl) => {
                tpl.expressions.iter().all(|e| self.is_static_expr_in(e, view))
            }
            _ => false,
        }
    }

    /// Reads a statically-known string attribute off a JSX element.
    ///
    /// Only literal forms resolve: an attribute whose value is a dynamic
    /// expression has no compile-time string and yields `None`.
    pub(super) fn static_attribute_value(
        &self,
        elem: &JSXElement<'a>,
        name: &str,
    ) -> Option<Cow<'a, str>> {
        for attr in &elem.opening_element.attributes {
            let JSXAttributeItem::Attribute(jsx_attr) = attr else {
                continue;
            };
            let attr_name = match &jsx_attr.name {
                JSXAttributeName::Identifier(ident) => ident.name.as_str(),
                JSXAttributeName::NamespacedName(ns) => ns.name.name.as_str(),
            };
            if attr_name != name {
                continue;
            }
            return match &jsx_attr.value {
                Some(JSXAttributeValue::StringLiteral(s)) => Some(Cow::Borrowed(s.value.as_str())),
                Some(JSXAttributeValue::ExpressionContainer(c)) => match &c.expression {
                    JSXExpression::StringLiteral(s) => Some(Cow::Borrowed(s.value.as_str())),
                    JSXExpression::NumericLiteral(n) => Some(number_text(n)),
                    _ => None,
                },
                _ => None,
            };
        }
        None
    }

    /// Folds one `<option>` node into `parent.select_options`.
    ///
    /// `group_label` is the enclosing `<optgroup>` heading, empty when the
    /// option is not grouped.
    ///
    /// Label resolution follows the HTML spec: the `label` attribute wins over
    /// the child text, and the `value` attribute is the last resort. Value
    /// resolution is the mirror image, falling back to the label so that the
    /// common `<option>Red</option>` form needs no duplication.
    pub(super) fn collapse_select_option(
        &self,
        parent: &mut UINodeMut<'_>,
        child_node: UINodeView<'_>,
        group_label: &str,
    ) {
        let text_val = child_node.text_value().to_str().unwrap_or("").trim();
        let raw_label = child_node
            .html_passthrough()
            .get("label")
            .or_else(|| child_node.component_props().get("label"))
            .map(|lv| literal_value_to_str(&lv))
            .unwrap_or_default();
        let raw_val = child_node
            .html_passthrough()
            .get("value")
            .or_else(|| child_node.component_props().get("value"))
            .map(|lv| literal_value_to_str(&lv))
            .unwrap_or_default();
        let label = if !raw_label.is_empty() {
            raw_label
        } else if !text_val.is_empty() {
            text_val.to_string()
        } else if !raw_val.is_empty() {
            raw_val.clone()
        } else {
            String::new()
        };
        let val = if !raw_val.is_empty() { raw_val } else { label.clone() };
        let disabled = child_node.disabled()
            || child_node
                .html_passthrough()
                .get("disabled")
                .or_else(|| child_node.component_props().get("disabled"))
                .map(|lv| literal_value_to_html_bool(&lv))
                .unwrap_or(false);

        let is_selected = child_node
            .html_passthrough()
            .get("selected")
            .or_else(|| child_node.component_props().get("selected"))
            .map(|lv| literal_value_to_html_bool(&lv))
            .unwrap_or(false);
        // An explicit value on the picker, or a binding that will supply one,
        // outranks the option's own `selected`: the author said it twice and
        // the picker-level statement is the more specific one.
        if is_selected
            && parent.text_value().is_empty()
            && !parent.state_bindings().iter().any(|b| {
                aether_style_kv::effective_binding_field(b)
                    == Some(layout_rust_proto::BindingField::Value)
            })
        {
            parent.set_text_value(&val);
        }

        let mut options = parent.select_options_mut();
        let mut opt = options.push_default();
        opt.set_label(&label);
        opt.set_value(&val);
        opt.set_disabled(disabled);
        opt.set_is_selected(is_selected);
        if !group_label.is_empty() {
            opt.set_group_label(group_label);
        }
    }

    /// Lowers one JSX child under `parent`: nothing for whitespace, spreads
    /// and `{}`; one node for text and elements; and for expressions
    /// whatever `lower_jsx_expression` decides.
    pub(super) fn lower_jsx_child(
        &mut self,
        parent: &mut Parent<'_, '_>,
        child: &'a JSXChild<'a>,
    ) -> Result<(), CompileError> {
        match child {
            // Whitespace-only text between elements makes no node (a node
            // of spaces in a stack would take a row); other text keeps the
            // JSX whitespace rule, as inside a `<Text>`.
            JSXChild::Text(text) => {
                let raw = text.value.as_str();
                if !raw.trim().is_empty() {
                    if let Some(s) = super::tree::jsx_text(raw) {
                        self.walk.current_span = text.span;
                        self.text_node(parent, &s);
                    }
                }
                Ok(())
            }
            JSXChild::Element(elem) => self.lower_jsx_element(parent, elem),
            JSXChild::Fragment(frag) => self.lower_jsx_fragment(parent, frag),
            JSXChild::ExpressionContainer(c) => match &c.expression {
                JSXExpression::StringLiteral(s) => {
                    self.walk.current_span = s.span;
                    self.text_node(parent, s.value.as_str());
                    Ok(())
                }
                JSXExpression::NumericLiteral(n) => {
                    self.walk.current_span = n.span;
                    self.text_node(parent, &n.value.to_string());
                    Ok(())
                }
                _ => match c.expression.as_expression() {
                    Some(expr) => self.lower_jsx_expression(parent, expr),
                    None => Ok(()),
                },
            },
            JSXChild::Spread(_) => Ok(()),
        }
    }

    /// Lowers an expression in render position -- a JSX child, a component's
    /// return value, a `.map` callback body, a `fallback` -- under `parent`.
    ///
    /// Most expressions render exactly one node. The exceptions follow React:
    /// `null` and boolean literals render nothing; `cond && x` renders `x`
    /// guarded by `cond`; a ternary between two pieces of markup renders
    /// *both*, the consequent guarded by the test and the alternate by its
    /// negation, so neither branch is dropped at compile time. A ternary whose
    /// branches are both plain values stays one text node bound to the whole
    /// expression, which is what the runtimes expect for text and cheaper to
    /// evaluate.
    pub(super) fn lower_jsx_expression(
        &mut self,
        parent: &mut Parent<'_, '_>,
        expr: &'a Expression<'a>,
    ) -> Result<(), CompileError> {
        let unwrapped = expr.without_parentheses();
        match unwrapped {
            Expression::JSXElement(elem) => self.lower_jsx_element(parent, elem),
            Expression::JSXFragment(frag) => self.lower_jsx_fragment(parent, frag),
            Expression::NullLiteral(_) | Expression::BooleanLiteral(_) => Ok(()),
            Expression::CallExpression(call) => self.lower_call_expression(parent, unwrapped, call),
            Expression::ChainExpression(chain) => {
                if let ChainElement::CallExpression(call) = &chain.expression {
                    self.lower_call_expression(parent, unwrapped, call)
                } else if self.try_lower_static_jsx_lookup(parent, unwrapped)? {
                    Ok(())
                } else {
                    self.bound_text_node(parent, unwrapped);
                    Ok(())
                }
            }
            Expression::ConditionalExpression(cond) => {
                if !self.expr_contains_jsx(&cond.consequent)
                    && !self.expr_contains_jsx(&cond.alternate)
                {
                    self.bound_text_node(parent, unwrapped);
                    return Ok(());
                }
                if let Some(truthy) = self.static_truthiness(&cond.test) {
                    let branch = if truthy { &cond.consequent } else { &cond.alternate };
                    return self.lower_jsx_expression(parent, branch);
                }
                let test = self.to_proto_cel(&cond.test);
                if let Some(t) = crate::expr::const_fold::const_truthiness(&test) {
                    let branch = if t { &cond.consequent } else { &cond.alternate };
                    return self.lower_jsx_expression(parent, branch);
                }
                let not_test = cel_not(test.clone());
                let start = parent.mark();
                self.under_guard(&test, |this| {
                    this.lower_jsx_expression(parent, &cond.consequent)
                })?;
                let split = parent.mark();
                self.under_guard(&not_test, |this| {
                    this.lower_jsx_expression(parent, &cond.alternate)
                })?;
                if parent.rendered_since(split) {
                    parent.guard_since(split, cel_not(test.clone()));
                }
                parent.guard_between(start, split, test);
                Ok(())
            }
            Expression::Identifier(ident) => {
                if let Some(bound) = self.bound(ident.name.as_str()) {
                    return self.lower_bound(parent, bound);
                }
                self.bound_text_node(parent, unwrapped);
                Ok(())
            }
            Expression::StaticMemberExpression(mem) => {
                let object = match mem.object.without_parentheses() {
                    Expression::Identifier(id) => id.name.as_str(),
                    _ => "",
                };
                let full_path = format!("{}.{}", object, mem.property.name.as_str());
                if let Some(bound) = self.bound(&full_path) {
                    return self.lower_bound(parent, bound);
                }
                if self.try_lower_static_jsx_lookup(parent, unwrapped)? {
                    return Ok(());
                }
                self.bound_text_node(parent, unwrapped);
                Ok(())
            }
            Expression::ComputedMemberExpression(_) => {
                if self.try_lower_static_jsx_lookup(parent, unwrapped)? {
                    return Ok(());
                }
                self.bound_text_node(parent, unwrapped);
                Ok(())
            }
            Expression::LogicalExpression(log)
                if matches!(log.operator, LogicalOperator::Coalesce | LogicalOperator::Or) =>
            {
                if self.try_lower_static_jsx_lookup(parent, unwrapped)? {
                    return Ok(());
                }
                self.bound_text_node(parent, unwrapped);
                Ok(())
            }
            Expression::LogicalExpression(log) if log.operator == LogicalOperator::And => {
                let start = parent.mark();
                // The condition as written, lowered once and in force while
                // the right side lowers; the refusal of a numeric one below
                // is decided only once something rendered.
                let written = self.to_proto_cel(&log.left);
                if let Some(done) = self.lower_constant_and(parent, &written, &log.right) {
                    return done;
                }
                self.under_guard(&written, |this| this.lower_jsx_expression(parent, &log.right))?;
                if parent.rendered_since(start) {
                    // `{n && <X/>}` renders `n` itself when it is falsy:
                    // nothing for `false`, `null`, `undefined` and `""`,
                    // which a render condition reproduces, but the text `0`
                    // for a number, which it cannot. A left side known to be
                    // a number is refused (D4); one of a type the compiler
                    // cannot see is taken as the condition it is written as.
                    let cond = match self.known_numeric(&log.left) {
                        Some(kind) => self.refuse_binding(
                            format!("a render condition that is {kind} (`{{n && <X/>}}` shows `0` in React, not nothing)"),
                            log.left.span(),
                            unwrapped.span(),
                            Some("Compare it (`n > 0 && …`) or use a ternary (`n ? … : null`); both render the same on every client.".to_owned()),
                        ),
                        None => written,
                    };
                    parent.guard_since(start, cond);
                }
                Ok(())
            }
            _ => {
                self.bound_text_node(parent, unwrapped);
                Ok(())
            }
        }
    }

    /// Does `e` denote markup -- an element, a fragment, a name bound to one,
    /// a JSX render-helper call, or a static JSX lookup -- rather than a value?
    pub(super) fn is_jsx_like(&self, e: &'a Expression<'a>) -> bool {
        self.expr_renders_jsx_in(e, self.scope.view, 8)
    }

    /// Why `e` is a number whenever it has a value -- "a number", "an
    /// arithmetic result", "a `.length`", "state that starts as a number",
    /// "a numeric constant" -- or `None` when nothing says so. Syntax, plus
    /// what the compiler already knows about names: a prop or constant bound
    /// to a number or to such an expression, and state whose initial value
    /// is a number.
    pub(super) fn known_numeric(&self, e: &'a Expression<'a>) -> Option<&'static str> {
        self.known_numeric_within(e, 8, self.scope.view)
    }

    /// [`Self::known_numeric`] for an expression written at `view`,
    /// following at most `depth` names (constants can name each other in a
    /// cycle).
    pub(super) fn known_numeric_within(
        &self,
        e: &'a Expression<'a>,
        depth: usize,
        view: View,
    ) -> Option<&'static str> {
        use oxc_syntax::operator::{BinaryOperator, UnaryOperator};
        if depth == 0 {
            return None;
        }
        match e.get_inner_expression() {
            Expression::NumericLiteral(_) => Some("a number"),
            Expression::UnaryExpression(unary) => match unary.operator {
                UnaryOperator::UnaryNegation
                | UnaryOperator::UnaryPlus
                | UnaryOperator::BitwiseNot => Some("an arithmetic result"),
                _ => None,
            },
            Expression::BinaryExpression(bin) => match bin.operator {
                BinaryOperator::Subtraction
                | BinaryOperator::Multiplication
                | BinaryOperator::Division
                | BinaryOperator::Remainder
                | BinaryOperator::Exponential => Some("an arithmetic result"),
                // `+` concatenates as soon as either side is a string.
                BinaryOperator::Addition
                    if self.known_numeric_within(&bin.left, depth, view).is_some()
                        && self.known_numeric_within(&bin.right, depth, view).is_some() =>
                {
                    Some("an arithmetic result")
                }
                _ => None,
            },
            Expression::StaticMemberExpression(mem)
                if matches!(mem.property.name.as_str(), "length" | "size") =>
            {
                Some("a `.length`")
            }
            Expression::CallExpression(call) => match call.callee.get_inner_expression() {
                Expression::StaticMemberExpression(mem)
                    if matches!(
                        mem.property.name.as_str(),
                        "indexOf" | "lastIndexOf" | "findIndex"
                    ) =>
                {
                    Some("an index")
                }
                Expression::StaticMemberExpression(mem) if matches!(mem.object.get_inner_expression(), Expression::Identifier(id) if id.name == "Math") => {
                    Some("a `Math` result")
                }
                Expression::Identifier(id)
                    if matches!(id.name.as_str(), "parseInt" | "parseFloat" | "Number") =>
                {
                    Some("a parsed number")
                }
                _ => None,
            },
            Expression::Identifier(id) => {
                let name = id.name.as_str();
                match self.bound_in(name, view) {
                    Some(Bound { value: BoundValue::Number(_), .. }) => {
                        return Some("a numeric constant")
                    }
                    Some(Bound { value: BoundValue::Expression(inner), view }) => {
                        return self.known_numeric_within(inner, depth - 1, view);
                    }
                    Some(_) => return None,
                    None => {}
                }
                let named = self.binding_named_within(name, view.body);
                if let Some((body, Binding::ModuleValue { init: Some(constant) })) = named {
                    let module_scope = View { frame: None, body: Some(body) };
                    return self
                        .known_numeric_within(constant, depth - 1, module_scope)
                        .map(|_| "a numeric constant");
                }
                // A state value by its key; a bare name is its own key.
                let key = match named {
                    Some((_, Binding::StateValue { key })) => key.as_str(),
                    _ => name,
                };
                if let Some(spec) = self.state.repeater_scoped.get(key) {
                    if spec.default_cel.has_const_expr() {
                        let c = spec.default_cel.const_expr();
                        if c.has_int64_value() || c.has_double_value() || c.has_uint64_value() {
                            return Some("state that starts as a number");
                        }
                    }
                }
                if let Some(reason) = self.cel_derived_known_numeric(key) {
                    return Some(reason);
                }
                matches!(self.state.initial.get(key), Some(serde_json::Value::Number(_)))
                    .then_some("state that starts as a number")
            }
            _ => None,
        }
    }

    /// The truth value of a ternary's test when it is decided at compile
    /// time: a name bound to a literal prop or constant -- a string, a
    /// number, a boolean, `null` -- or to markup, which is an object and so
    /// true (`{icon ? <Slot>{icon}</Slot> : null}`).
    pub(super) fn static_truthiness(&self, test: &'a Expression<'a>) -> Option<bool> {
        let bound = match test.without_parentheses() {
            Expression::Identifier(ident) => self.bound(ident.name.as_str())?,
            Expression::StaticMemberExpression(m) => self.bound_member(m)?,
            _ => return None,
        };
        super::static_eval::bound_truthiness(bound.value)
    }

    fn lower_flat_list_repeater(
        &mut self,
        elem: &'a JSXElement<'a>,
        node: &mut UINodeMut<'_>,
        tag_name: &str,
        current_node_id: &str,
    ) -> Result<(), CompileError> {
        let mut array_path = String::new();
        let mut iter_var = "item".to_string();
        let mut index_var = "index".to_string();
        let mut callback_expr: Option<RenderCallback<'a>> = None;
        let mut filter_source: Option<(&'a Expression<'a>, u32)> = None;

        for attr in &elem.opening_element.attributes {
            if let JSXAttributeItem::Attribute(jsx_attr) = attr {
                let attr_name = match &jsx_attr.name {
                    JSXAttributeName::Identifier(ident) => ident.name.as_str(),
                    JSXAttributeName::NamespacedName(ns) => ns.name.name.as_str(),
                };
                self.validate_jsx_attribute(tag_name, current_node_id, attr_name, jsx_attr);
                if attr_name == "data" || attr_name == "sections" || attr_name == "items" {
                    if let Some(JSXAttributeValue::ExpressionContainer(c)) = &jsx_attr.value {
                        if let Some(expr) = c.expression.as_expression() {
                            array_path = self.resolve_collection_root_expr(expr);
                            if array_path.is_empty() {
                                array_path = resolve_collection_root_oxc_expr(expr);
                            }
                            filter_source = Some((expr, jsx_attr.span.start));
                        }
                    }
                } else if attr_name == "renderItem" {
                    if let Some(JSXAttributeValue::ExpressionContainer(c)) = &jsx_attr.value {
                        if let Some(expr) = c.expression.as_expression() {
                            match expr.without_parentheses() {
                                Expression::ArrowFunctionExpression(arrow) => {
                                    bind_render_item_params(
                                        &arrow.params,
                                        &mut iter_var,
                                        &mut index_var,
                                    );
                                    callback_expr = self.render_callback_value(arrow);
                                }
                                Expression::FunctionExpression(func) => {
                                    bind_render_item_params(
                                        &func.params,
                                        &mut iter_var,
                                        &mut index_var,
                                    );
                                    callback_expr = self.render_callback_function(func);
                                }
                                _ => {}
                            }
                        }
                    }
                }
                // The repeater consumed these above. As ordinary attributes
                // they would only add a junk binding: `data` duplicates
                // `items_state_key`, and a `renderItem` callback that
                // returns markup has no expression form.
                if !matches!(attr_name, "data" | "sections" | "items" | "renderItem") {
                    self.apply_attribute(
                        node,
                        tag_name,
                        attr_name,
                        jsx_attr.value.as_ref(),
                        jsx_attr.span.start,
                    )?;
                }
            }
        }

        let filter = filter_source.and_then(|(expr, span_start)| {
            self.resolve_repeater_filter(expr, span_start, &iter_var, &index_var)
        });

        let mut rep = node.repeater_mut();
        rep.set_items_state_key(&array_path);
        rep.set_item_variable_name(&iter_var);
        rep.set_index_variable_name(&index_var);
        let mut filter_pred: Option<ProtoExpr> = None;
        match filter {
            Some(RepeaterFilterSpec::Query { query_key, fields, match_mode, max_results }) => {
                let mut f = rep.filter_mut();
                f.set_query_state_key(&query_key);
                for field in &fields {
                    f.match_fields_mut().push(field.as_str());
                }
                if match_mode != FilterMatchMode::Substring {
                    f.set_match_mode(match_mode);
                }
                if let Some(max_res) = max_results {
                    f.set_max_results(max_res);
                }
            }
            Some(RepeaterFilterSpec::Predicate { pred, .. }) => {
                filter_pred = Some(pred);
            }
            None => {}
        }

        if let Some(cb) = callback_expr {
            let mut child_parent = Parent::Node(node);
            let start = child_parent.mark();
            self.lower_render_callback(&mut child_parent, cb)?;
            if let Some(pred) = filter_pred {
                if child_parent.rendered_since(start) {
                    child_parent.guard_since(start, pred);
                }
            }
        }

        Ok(())
    }
}

/// `Box` when `elem` has a child that is not text or an inline text element
/// (`span`, `strong`, `code`, ...): a fragment or any other element. Such an
/// element is a container (`Box`); otherwise it is a `Text` node.
pub(super) fn text_or_box(elem: &JSXElement<'_>) -> NodeType {
    let has_container_children = elem.children.iter().any(|c| match c {
        JSXChild::Element(el) => {
            let child_tag = get_element_tag_name(&el.opening_element.name);
            !matches!(
                child_tag,
                "Text"
                    | "span"
                    | "strong"
                    | "b"
                    | "em"
                    | "i"
                    | "u"
                    | "s"
                    | "small"
                    | "mark"
                    | "code"
                    | "sub"
                    | "sup"
                    | "abbr"
                    | "cite"
                    | "q"
                    | "time"
                    | "kbd"
                    | "samp"
                    | "var"
                    | "del"
                    | "ins"
                    | "br"
                    | "wbr"
            )
        }
        JSXChild::Fragment(_) => true,
        _ => false,
    });
    if has_container_children {
        NodeType::Box
    } else {
        NodeType::Text
    }
}

/// Binds a `renderItem` callback's parameters to the repeater's loop
/// variables: the first is the row (`item` -- or `section` -- when
/// destructured, else the parameter's own name), the second (or a
/// destructured `index`) the row index.
fn bind_render_item_params(
    params: &oxc_ast::ast::FormalParameters<'_>,
    iter_var: &mut String,
    index_var: &mut String,
) {
    if let Some(p0) = params.items.first() {
        match &p0.pattern {
            BindingPattern::ObjectPattern(obj) => {
                for prop in &obj.properties {
                    let pk = match &prop.key {
                        PropertyKey::StaticIdentifier(id) => id.name.as_str(),
                        PropertyKey::Identifier(id) => id.name.as_str(),
                        PropertyKey::StringLiteral(s) => s.value.as_str(),
                        _ => "",
                    };
                    let bound = match &prop.value {
                        BindingPattern::BindingIdentifier(id) => Some(id.name.to_string()),
                        _ => None,
                    };
                    if pk == "item" || pk == "section" {
                        *iter_var = bound.unwrap_or_else(|| pk.to_string());
                    } else if pk == "index" {
                        *index_var = bound.unwrap_or_else(|| "index".to_string());
                    }
                }
            }
            BindingPattern::BindingIdentifier(id) => *iter_var = id.name.to_string(),
            _ => {}
        }
    }
    if let Some(BindingPattern::BindingIdentifier(id)) = params.items.get(1).map(|p| &p.pattern) {
        *index_var = id.name.to_string();
    }
}
