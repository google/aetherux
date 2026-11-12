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

//! Built-in components: which `NodeType` each is identified by, and the
//! built-ins that lower to primitives (`Chip`). A built-in never carries its
//! name in `custom_type`, which is data only: a native view's registry key or
//! a host-rendered component's name.

use super::*;
use crate::lower::attr_table::StaticAttr;

/// The node types whose props belong to their own component rather than to
/// a primitive: host-rendered custom components, native views, and the
/// built-ins that render as components of their own on every platform.
pub(super) fn is_component_node_type(t: NodeType) -> bool {
    matches!(
        t,
        NodeType::Custom
            | NodeType::NativeView
            | NodeType::Screen
            | NodeType::LazyView
            | NodeType::ErrorBoundary
            | NodeType::Audio
            | NodeType::Icon
            | NodeType::SegmentedControl
            | NodeType::AppBar
            | NodeType::DialogActions
    )
}

/// The node types that lay out as a `Stack`: the stack itself and the
/// built-ins that are stacks with a role (`AppBar`, `DialogActions`).
pub(super) fn is_stack_layout(t: NodeType) -> bool {
    matches!(t, NodeType::Stack | NodeType::AppBar | NodeType::DialogActions)
}

/// Primitives whose attributes keep a custom component's routing -- an
/// unknown word or a bound style key goes to `component_props`, not to a
/// typed field -- though the node is a plain `Box` with no `custom_type`
/// (React Native's `<StatusBar barStyle="dark-content" />`).
pub(super) fn is_component_props_tag(tag_name: &str) -> bool {
    matches!(tag_name, "StatusBar" | "Slot")
}

/// Whether the call to `<Chip>` is interactive: it has a press handler.
fn chip_is_interactive(elem: &JSXElement<'_>) -> bool {
    elem.opening_element.attributes.iter().any(|item| match item {
        JSXAttributeItem::Attribute(attr) => match &attr.name {
            JSXAttributeName::Identifier(id) => {
                matches!(id.name.as_str(), "onClick" | "onPress" | "onTap")
            }
            JSXAttributeName::NamespacedName(_) => false,
        },
        JSXAttributeItem::SpreadAttribute(_) => false,
    })
}

/// A chip's variant and size as classes (`ae-chip-outline`, `ae-chip-sm`),
/// read from the typed fields its attributes set, then its selected state and
/// bound variant or size (`finish_chip_state`).
pub(super) fn finish_chip_classes(node: &mut UINodeMut<'_>) {
    use layout_rust_proto::{ComponentSize, ComponentVariant};
    let variant = match node.variant() {
        ComponentVariant::Primary => Some("ae-chip-primary"),
        ComponentVariant::Secondary => Some("ae-chip-secondary"),
        ComponentVariant::Outline => Some("ae-chip-outline"),
        ComponentVariant::Ghost => Some("ae-chip-ghost"),
        ComponentVariant::Destructive => Some("ae-chip-destructive"),
        _ => None,
    };
    let size = match node.size() {
        ComponentSize::Xs => Some("ae-chip-xs"),
        ComponentSize::Sm => Some("ae-chip-sm"),
        ComponentSize::Md => Some("ae-chip-md"),
        ComponentSize::Lg => Some("ae-chip-lg"),
        ComponentSize::Xl => Some("ae-chip-xl"),
        _ => None,
    };
    for class in [variant, size].into_iter().flatten() {
        node.class_selectors_mut().push(class);
    }
    finish_chip_state(node);
}

/// A chip's `selected` and a bound `variant` or `size`, in the shapes every platform
/// reads (the s3 chip contract):
/// - a pressable chip (a button) is a toggle: `selected` is both `is_selected` (which selects the
///   `.ae-chip:selected` style) and `a11y_pressed`; bound, the `selected` and `aria-pressed`
///   bindings;
/// - a plain chip is a selectable item: `a11y_selected` (which selects the same style); bound, the
///   `aria-selected` binding;
/// - a bound `variant` or `size` switches the variant/size class at run time: it is the class
///   expression `"ae-chip-" + variant` / `"ae-chip-" + size`, added to any other.
pub(super) fn finish_chip_state(node: &mut UINodeMut<'_>) {
    use crate::expr::lower::{cel_binary, cel_string, cel_ternary};
    let pressable = node.r#type() == NodeType::Button;
    if node.has_is_selected() {
        let on = node.is_selected();
        if pressable {
            node.set_a11y_pressed(on);
        } else {
            node.set_a11y_selected(on);
            node.clear_is_selected();
        }
    }
    if let Some(ast) = super::styles::state_binding_ast(node.as_view(), "selected") {
        if pressable {
            push_binding(node, "aria-pressed", ast);
        } else {
            super::styles::remove_state_binding(node, "selected");
            push_binding(node, "aria-selected", ast);
        }
    }
    let append_class = |node: &mut UINodeMut<'_>, class: ProtoExpr| {
        let expr = if node.has_class_expr() {
            let mut existing = ProtoExpr::new();
            existing.copy_from(node.class_expr());
            cel_binary("_+_", cel_binary("_+_", existing, cel_string(" ")), class)
        } else {
            class
        };
        node.set_class_expr(expr);
    };
    if let Some(ast) = super::styles::state_binding_ast(node.as_view(), "variant") {
        super::styles::remove_state_binding(node, "variant");
        // `danger` is the button variant's other spelling of `destructive`
        // (`.ae-chip-destructive`): no `.ae-chip-danger` rule exists.
        let word = cel_ternary(
            cel_binary("_==_", ast.clone(), cel_string("danger")),
            cel_string("destructive"),
            ast,
        );
        let class = cel_binary("_+_", cel_string("ae-chip-"), word);
        append_class(node, class);
    }
    if let Some(ast) = super::styles::state_binding_ast(node.as_view(), "size") {
        super::styles::remove_state_binding(node, "size");
        let class = cel_binary("_+_", cel_string("ae-chip-"), ast);
        append_class(node, class);
    }
}

/// The attributes that name a `<NativeView>`'s view type (its package):
/// `type`, and `viewType` as Kotlin's `NativeView` spells it.
pub(super) fn is_native_view_type_attr(name: &str) -> bool {
    matches!(name, "type" | "viewType")
}

/// The names [`Lowerer::lower_builtin_component`] lowers: the built-in
/// components a tag reaches only when it resolves to nothing else.
pub(super) fn is_builtin_component_name(tag_name: &str) -> bool {
    matches!(tag_name, "Icon" | "AppBar" | "DialogActions" | "Chip" | "Divider")
}

impl<'a> Lowerer<'a> {
    /// The built-in components that are not plain tags: reached when an
    /// uppercase tag resolves to nothing local, or is imported from the
    /// framework itself (`import { Icon } from 'aether'`). `None` for any
    /// other name. Each is identified by its `NodeType` alone.
    pub(super) fn lower_builtin_component(
        tag_name: &str,
        elem: &JSXElement<'_>,
        node: &mut UINodeMut<'_>,
    ) -> Option<NodeType> {
        Some(match tag_name {
            "Icon" => NodeType::Icon,
            "AppBar" => {
                node.set_a11y_role("header");
                node.set_semantic_tag(SemanticTag::Header);
                node.class_selectors_mut().push("ae-app-bar");
                NodeType::AppBar
            }
            "DialogActions" => {
                node.class_selectors_mut().push("ae-dialog-actions");
                NodeType::DialogActions
            }
            // Lowered as `Badge` is: a styled label, or a button when it can
            // be pressed. Its variant and size classes follow the attributes
            // (`finish_chip_classes`).
            "Chip" => {
                node.class_selectors_mut().push("ae-chip");
                if chip_is_interactive(elem) {
                    node.set_a11y_role("button");
                    NodeType::Button
                } else {
                    let ty = text_or_box(elem);
                    if ty == NodeType::Text {
                        node.set_semantic_tag(SemanticTag::Span);
                    }
                    ty
                }
            }
            // A separator: the same semantic `hr` every platform renders, plus the
            // divider class. Orientation is set via `orientation="vertical"` or `vertical`.
            "Divider" => {
                node.set_semantic_tag(SemanticTag::Hr);
                node.class_selectors_mut().push(aether_common::constants::CLASS_DIVIDER);
                NodeType::Box
            }
            _ => return None,
        })
    }

    /// `<Icon name="…">` checked against the shared icon table
    /// (`aether_common::icons`, `core/styles/icons.json`):
    /// - an outline alias (`favorite_border`) becomes its semantic name with `icon_fill` OUTLINE,
    ///   unless `fill` / `filled` chose a fill, so the node says what it means and no client needs
    ///   to know the alias;
    /// - a name the table doesn't know is `warning[AE1093]` and passes through as written.
    ///
    /// A bound name, a token reference (`$sys.icon.share`,
    /// `var(--sys-icon-share)`, which the app's tokens resolve) and a raw
    /// `sf:` / `material:` glyph are left alone.
    pub(super) fn finish_icon_name(&mut self, elem: &JSXElement<'a>, node: &mut UINodeMut<'_>) {
        use aether_common::icons::{self, MATERIAL_PREFIX, SF_PREFIX};
        if super::styles::state_binding_ast(node.as_view(), "name").is_some() {
            return;
        }
        let raw = node.text_value().to_str().unwrap_or("").trim().to_string();
        if raw.is_empty()
            || icons::semantic_key(&raw) != raw
            || raw.starts_with(SF_PREFIX)
            || raw.starts_with(MATERIAL_PREFIX)
        {
            return;
        }
        match icons::table().find(&raw) {
            Some(m) if m.implies_outline => {
                let name = m.name;
                node.set_text_value(name);
                if node.form_field_name().to_str().is_ok_and(|f| f.trim() == raw) {
                    node.set_form_field_name(name);
                }
                if node.component_props().get("name").is_some() {
                    let mut lv = LiteralValue::new();
                    lv.set_string_value(name);
                    node.component_props_mut().insert("name", lv);
                }
                if node.icon_fill() == layout_rust_proto::IconFill::Unspecified {
                    node.set_icon_fill(layout_rust_proto::IconFill::Outline);
                }
            }
            Some(_) => {}
            None => {
                let span = elem
                    .opening_element
                    .attributes
                    .iter()
                    .find_map(|item| match item {
                        JSXAttributeItem::Attribute(attr) => match &attr.name {
                            JSXAttributeName::Identifier(id) if id.name == "name" => {
                                Some(attr.span)
                            }
                            _ => None,
                        },
                        JSXAttributeItem::SpreadAttribute(_) => None,
                    })
                    .unwrap_or(elem.opening_element.span);
                self.warning_at(
                    DiagnosticCode::UnknownIconName,
                    format!("`<Icon name=\"{raw}\">` is not an Aether icon name."),
                    span,
                    "Icon names are Aether semantic names (`back`, `share`, `more`), their aliases, or glyph names listed in core/styles/icons.json. An unknown name passes through as written, so only a platform whose glyph set happens to know it draws anything.",
                    "Use a semantic name from core/styles/icons.json, or name a glyph directly with `sf:<symbol>` (iOS) or `material:<name>` (Android and web).",
                );
            }
        }
    }

    /// `<NativeView type="X">` (or `viewType="X"`): `X` is the node's
    /// `custom_type`, the native-view package's registry key, so the node
    /// goes through the same resolution, manifest typing, trust and prune as
    /// Kotlin's `NativeView(type = "X")` and a registered tag such as
    /// `<Lottie>`. The value must be known at compile time -- a literal, a
    /// template literal without substitutions, or a name bound to one -- since
    /// the package is resolved and bundled when the route compiles; any other
    /// value is `error[AE1091]` and the node stays the generic host. With no
    /// `type` it is the generic host, as before.
    pub(super) fn lower_native_view_type(
        &mut self,
        elem: &JSXElement<'a>,
        node: &mut UINodeMut<'_>,
    ) {
        for item in &elem.opening_element.attributes {
            let JSXAttributeItem::Attribute(attr) = item else {
                continue;
            };
            let name = match &attr.name {
                JSXAttributeName::Identifier(ident) => ident.name.as_str(),
                JSXAttributeName::NamespacedName(ns) => ns.name.name.as_str(),
            };
            if !is_native_view_type_attr(name) {
                continue;
            }
            let value: Option<String> = match &attr.value {
                Some(JSXAttributeValue::StringLiteral(s)) => Some(s.value.to_string()),
                Some(JSXAttributeValue::ExpressionContainer(c)) => {
                    match c.expression.as_expression().map(Expression::without_parentheses) {
                        Some(Expression::TemplateLiteral(tpl)) if tpl.expressions.is_empty() => {
                            self.extract_static_template_literal(tpl)
                        }
                        Some(
                            Expression::NumericLiteral(_)
                            | Expression::BooleanLiteral(_)
                            | Expression::ArrayExpression(_)
                            | Expression::ObjectExpression(_),
                        ) => None,
                        Some(expr) => self.extract_static_expr_value(expr).map(Cow::into_owned),
                        None => None,
                    }
                }
                _ => None,
            };
            match value {
                Some(view_type) => {
                    let view_type = view_type.trim();
                    if !view_type.is_empty() {
                        node.set_custom_type(view_type);
                    }
                }
                None => self.error_at(
                    DiagnosticCode::NativeViewTypeNotStatic,
                    format!(
                        "`<NativeView>` `{name}` must be a string literal: it names the native-view package."
                    ),
                    attr.span,
                    "A native view's type is its package's registry key (`custom_type`). The package is resolved, bundled and checked against the route's trust when the route compiles, so the type must be known then. The node renders as the generic native-view host.",
                    "Write the package name as a string (`type=\"CustomCard\"`), or render one `<NativeView>` per package and choose between them with a condition.",
                ),
            }
            return;
        }
    }

    /// A native view's `props={{ title, count: 2 }}`: each entry is a prop of
    /// its own, named like an attribute (native_views/README.md §6.1), since
    /// every client reads a native view's props by key. A static value is
    /// `component_props[key]` -- typed by the package manifest when it declares
    /// the key, else the literal as written (a string, a whole number, a
    /// number, a boolean, or a list / object of literals) -- and any other
    /// value is the binding `state_bindings[key]`, as Kotlin's
    /// `props = mapOf("title" to …)` lowers. Returns false, leaving the
    /// attribute to the generic path, for an object the compiler cannot split
    /// by name: a spread, a computed key, a method or accessor.
    pub(super) fn lower_native_view_props(
        &mut self,
        node: &mut UINodeMut<'_>,
        obj: &'a ObjectExpression<'a>,
    ) -> bool {
        let mut entries: Vec<(&'a str, &'a Expression<'a>, u32)> = Vec::new();
        for prop in &obj.properties {
            let ObjectPropertyKind::ObjectProperty(p) = prop else {
                return false;
            };
            if p.computed || p.method || p.kind != PropertyKind::Init {
                return false;
            }
            let Some(key) = Self::object_property_key_name(&p.key) else {
                return false;
            };
            entries.push((key, &p.value, p.span.start));
        }
        let component = node.custom_type().to_str().unwrap_or("").to_string();
        let schema = aether_web_ssr::native_views::native_view_schema(&component);
        for (key, value, span_start) in entries {
            let Some(lv) = self.static_state_value(value) else {
                if let Some(schema) = &schema {
                    if !schema.props.contains_key(key) {
                        let text = String::new();
                        let attr = StaticAttr { name: key, value: &text, span_start };
                        self.report_undeclared_native_view_prop(node, &attr);
                    }
                }
                let ast = self.to_proto_cel(value);
                push_binding(node, key, ast);
                continue;
            };
            let declared = schema.as_ref().is_some_and(|s| s.props.contains_key(key));
            let scalar = !(lv.has_list_value() || lv.has_struct_value());
            if declared && scalar {
                let text = literal_value_to_str(&lv.as_view());
                let attr = StaticAttr { name: key, value: &text, span_start };
                self.apply_native_view_prop(node, attr);
                continue;
            }
            if schema.is_some() && !declared {
                let text = literal_value_to_str(&lv.as_view());
                let attr = StaticAttr { name: key, value: &text, span_start };
                self.report_undeclared_native_view_prop(node, &attr);
            }
            node.component_props_mut().insert(key, lv);
        }
        true
    }
}
