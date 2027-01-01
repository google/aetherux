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
    /// Converts a `lucide-react` or `lucide-react-native` PascalCase component
    /// tag (`Heart`, `HeartIcon`, `LucideArrowLeft`, `Trash2`, `X`, `Plus`)
    /// into its Aether semantic icon key.
    pub(super) fn lucide_tag_to_icon_name(tag_name: &str) -> String {
        use aether_common::icons;
        let stripped_prefix =
            tag_name.strip_prefix("Lucide").filter(|rest| !rest.is_empty()).unwrap_or(tag_name);
        let core = stripped_prefix
            .strip_suffix("Icon")
            .filter(|rest| !rest.is_empty())
            .unwrap_or(stripped_prefix);
        let mapped = match core {
            "X" => "close",
            "Plus" => "add",
            "Minus" => "remove",
            "Trash" | "Trash2" => "delete",
            "Share2" => "share",
            "Edit" | "Edit2" | "Edit3" | "Pencil" => "edit",
            "Bell" => "notifications",
            "Mail" => "email",
            "MapPin" => "location_on",
            "Eye" => "visibility",
            "EyeOff" => "visibility_off",
            "Sliders" | "SlidersHorizontal" => "tune",
            _ => "",
        };
        if !mapped.is_empty() {
            if let Some(m) = icons::table().find(mapped) {
                return m.name.to_string();
            }
            return mapped.to_string();
        }
        let mut snake = String::with_capacity(core.len() + 4);
        for (idx, ch) in core.chars().enumerate() {
            if ch.is_ascii_uppercase() {
                if idx > 0 {
                    snake.push('_');
                }
                snake.push(ch.to_ascii_lowercase());
            } else {
                snake.push(ch);
            }
        }
        if let Some(m) = icons::table().find(&snake) {
            return m.name.to_string();
        }
        let trimmed_digits = snake.trim_end_matches(|c: char| c.is_ascii_digit() || c == '_');
        if !trimmed_digits.is_empty() {
            if let Some(m) = icons::table().find(trimmed_digits) {
                return m.name.to_string();
            }
            if let Some(v) = icons::catalog_variant(trimmed_digits) {
                return v;
            }
        }
        if let Some(v) = icons::catalog_variant(&snake) {
            return v;
        }
        snake
    }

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
    /// (`aether_common::icons`, `core/styles/icons.json`), Material Symbols
    /// (`material:<name>`), and declared `icons.custom` entries:
    /// - an outline alias (`favorite_border`) becomes its semantic name with `icon_fill` OUTLINE,
    ///   unless `fill` / `filled` chose a fill, so the node says what it means and no client needs
    ///   to know the alias;
    /// - a custom icon (`brand_mark` or `app:brand_mark`) normalizes to `brand_mark`;
    /// - a `material:<name>` glyph not in Material Symbols is `error[AE1102]` with an edit-distance
    ///   suggestion;
    /// - a dynamic `name={...}` expression checks all literal branches and emits `warning[AE1103]`
    ///   (fixed `Warning` severity; blocking in `strict`) when any branch is unbounded at runtime
    ///   while `icons.material.include` is empty;
    /// - any other unknown static name is `warning[AE1093]` and passes through as written.
    pub(super) fn finish_icon_name(&mut self, elem: &JSXElement<'a>, node: &mut UINodeMut<'_>) {
        use aether_common::icons::{self, APP_PREFIX, MATERIAL_PREFIX, SF_PREFIX};
        let span = elem
            .opening_element
            .attributes
            .iter()
            .find_map(|item| match item {
                JSXAttributeItem::Attribute(attr) => match &attr.name {
                    JSXAttributeName::Identifier(id) if id.name == "name" => Some(attr.span),
                    _ => None,
                },
                JSXAttributeItem::SpreadAttribute(_) => None,
            })
            .unwrap_or(elem.opening_element.span);

        if let Some(ast) = super::styles::state_binding_ast(node.as_view(), "name") {
            let mut literals = Vec::new();
            let mut has_unbounded = false;
            inspect_cel_icon_expr(
                &ast.as_view(),
                self.screen.as_view(),
                0,
                &mut literals,
                &mut has_unbounded,
            );
            for lit in literals {
                self.check_icon_literal(&lit, span);
            }
            if has_unbounded && self.opts.icons_config.material.include.is_empty() {
                self.warning_at(
                    DiagnosticCode::DynamicIconNotBounded,
                    "`<Icon name={...}>` uses an unbounded runtime expression while `icons.material.include` is empty.".to_string(),
                    span,
                    "Compile-time icon bundling treeshakes glyphs to static icon names and finite conditional branches; an arbitrary runtime string may name a glyph absent from the shipped IconBundle.",
                    "Use a conditional over literal icon names (`active ? \"favorite\" : \"favorite_border\"`), or list runtime-reachable Material Symbols in `icons.material.include` in `aether_app_config.json`.",
                );
            }
            return;
        }

        let raw = node.text_value().to_str().unwrap_or("").trim().to_string();
        if raw.is_empty() || icons::semantic_key(&raw) != raw || raw.starts_with(SF_PREFIX) {
            return;
        }
        if raw.starts_with(MATERIAL_PREFIX) {
            self.check_icon_literal(&raw, span);
            return;
        }
        if let Some((canon_custom, _)) = self.opts.icons_config.resolve_custom_icon(&raw) {
            let canon = canon_custom.to_string();
            if raw != canon {
                node.set_text_value(canon.as_str());
                if node.form_field_name().to_str().is_ok_and(|f| f.trim() == raw) {
                    node.set_form_field_name(canon.as_str());
                }
                if node.component_props().get("name").is_some() {
                    let mut lv = LiteralValue::new();
                    lv.set_string_value(canon.as_str());
                    node.component_props_mut().insert("name", lv);
                }
            }
            return;
        }
        if let Some(missing_app) = raw.strip_prefix(APP_PREFIX) {
            self.warning_at(
                DiagnosticCode::UnknownIconName,
                format!(
                    "`<Icon name=\"{raw}\">` references custom icon `{missing_app}`, which is not declared in `icons.custom`."
                ),
                span,
                "An `app:<name>` icon draws from the app's custom SVG icon bundle (`icons.custom.dir` or `icons.custom.entries` in `aether_app_config.json`).",
                "Add the `.svg` file to `icons.custom.dir` or declare it under `icons.custom.entries` in `aether_app_config.json`.",
            );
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
                self.warning_at(
                    DiagnosticCode::UnknownIconName,
                    format!("`<Icon name=\"{raw}\">` is not an Aether icon name."),
                    span,
                    "Icon names are Aether semantic names (`back`, `share`, `more`), their aliases, glyph names listed in core/styles/icons.json, custom SVG icons in `icons.custom`, or `material:<name>` symbols.",
                    "Use a semantic name from core/styles/icons.json, a declared custom icon name, `sf:<symbol>` (iOS), or `material:<name>`.",
                );
            }
        }
    }

    fn check_icon_literal(&mut self, raw: &str, span: Span) {
        use aether_common::icons::{self, APP_PREFIX, MATERIAL_PREFIX, SF_PREFIX};
        let trimmed = raw.trim();
        if trimmed.is_empty()
            || icons::semantic_key(trimmed) != trimmed
            || trimmed.starts_with(SF_PREFIX)
        {
            return;
        }
        if let Some(mat_name) = trimmed.strip_prefix(MATERIAL_PREFIX) {
            if !aether_material_icons::is_material_symbol(mat_name) {
                let sug = aether_material_icons::suggest_material_symbol(mat_name);
                let msg = match sug {
                    Some(s) => format!(
                        "`<Icon name=\"{trimmed}\">` is not a Material Symbols icon (did you mean `material:{s}`?)."
                    ),
                    None => format!("`<Icon name=\"{trimmed}\">` is not a Material Symbols icon."),
                };
                let fix = match sug {
                    Some(s) => format!(
                        "Replace `\"{trimmed}\"` with `\"material:{s}\"`, or use a semantic name from `core/styles/icons.json`."
                    ),
                    None => "Use a valid snake_case Material Symbols name (`material:trending_up`) or a semantic name from `core/styles/icons.json`.".to_string(),
                };
                self.error_at(
                    DiagnosticCode::UnknownMaterialSymbol,
                    msg,
                    span,
                    "A `material:<name>` icon is instanced at build time from the Material Symbols variable font; an unknown name cannot be drawn on any platform.",
                    &fix,
                );
            }
            return;
        }
        if self.opts.icons_config.has_custom_icon(trimmed) {
            return;
        }
        if trimmed.starts_with(APP_PREFIX) || icons::table().find(trimmed).is_none() {
            self.warning_at(
                DiagnosticCode::UnknownIconName,
                format!("`<Icon name=\"{trimmed}\">` is not an Aether icon name."),
                span,
                "Icon names are Aether semantic names (`back`, `share`, `more`), their aliases, glyph names listed in core/styles/icons.json, custom SVG icons in `icons.custom`, or `material:<name>` symbols.",
                "Use a semantic name from core/styles/icons.json, a declared custom icon name, `sf:<symbol>` (iOS), or `material:<name>`.",
            );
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

    /// Whether a `NATIVE_VIEW` node belongs to a Contract 4 container package (`"children": true`).
    pub(super) fn native_view_accepts_children(node: &UINodeMut<'_>) -> bool {
        let component = node.custom_type().to_str().unwrap_or("");
        aether_web_ssr::native_views::native_view_schema(component).is_some_and(|s| s.children)
    }

    /// A native view's children (native view contract 3): `error[AE1104]` at
    /// the first one, and none are lowered. A native view's content comes
    /// from its props and its per-instance fallback from `fallback={…}`; its
    /// package could not interpret Aether nodes passed to it. Whitespace and
    /// `{/* comments */}` are not children.
    pub(super) fn refuse_native_view_children(&mut self, tag_name: &str, elem: &JSXElement<'a>) {
        let first = elem.children.iter().find(|c| match c {
            JSXChild::Text(t) => !t.value.trim().is_empty(),
            JSXChild::ExpressionContainer(ec) => {
                !matches!(ec.expression, JSXExpression::EmptyExpression(_))
            }
            _ => true,
        });
        let Some(child) = first else {
            return;
        };
        self.error_at(
            DiagnosticCode::NativeViewChildren,
            format!("`<{tag_name}>` takes no children."),
            child.span(),
            "A leaf native view is drawn by its package on each platform, which reads only its props (only Contract 4 container native views declaring `\"children\": true` accept authored JSX children). Pass fallback content through `fallback={...}`, which Aether renders when the view is unavailable (not in this client, or blocked on an untrusted route) and as the web's first paint. The children are dropped.",
            "Pass content through the view's props, a fallback through `fallback={...}`, or declare `\"contract\": \"^4\"` and `\"children\": true` in the package manifest for a container native view.",
        );
    }

    /// A name `component`'s manifest doesn't declare reached the untyped
    /// policy on its `NATIVE_VIEW`: a typo, or a prop the package doesn't have.
    /// `warning[AE1049]`, naming the declared props; the value is still passed.
    pub(super) fn report_undeclared_native_view_prop(
        &mut self,
        node: &UINodeMut<'_>,
        attr: &StaticAttr<'_>,
    ) {
        if node.r#type() != NodeType::NativeView {
            return;
        }
        let component = node.custom_type().to_str().unwrap_or("").to_string();
        let Some(schema) = aether_web_ssr::native_views::native_view_schema(&component) else {
            return;
        };
        let mut known: Vec<&str> = schema.props.keys().map(String::as_str).collect();
        known.sort_unstable();
        let span = self.resolve_source_span(attr.span_start as usize, 0);
        let mut diag = AetherDiagnostic::warning_code(
            DiagnosticCode::UntypedAttributeDropped,
            &format!(
                "`{}` is not a prop of <{component}> ({}); its props are {}.",
                attr.name,
                schema.package,
                known.join(", ")
            ),
            &*self.walk.file_path.to_string_lossy(),
        )
        .with_span(span)
        .with_explanation(
            "A native view's props are declared in its package manifest (aether_native_view.json). Android, iOS and web read only those.",
        );
        let node_id = node.id().to_string();
        if !node_id.is_empty() {
            diag = diag.with_node_id(node_id);
        }
        self.push_diagnostic_once(diag);
    }

    /// [`Self::report_undeclared_native_view_prop`] for a bound attribute
    /// (`selectedMesh={mesh}`). Names a static attribute isn't reported for are
    /// skipped here too: declared props, ones the attribute table or an arm of
    /// its own handles on every node, `data-*`, HTML attributes and reserved
    /// words; and `props={...}`, an object that couldn't be split by name.
    pub(super) fn report_undeclared_bound_prop(
        &mut self,
        node: &UINodeMut<'_>,
        name: &str,
        span_start: u32,
    ) {
        if node.r#type() != NodeType::NativeView
            || attr_table::lookup(name).is_some()
            || aether_style_kv::gesture::is_gesture_attr(name)
            || matches!(name, "enterFrom" | "exitTo" | "options" | "placeholderTextColor" | "props")
            || name.starts_with("data-")
            || is_html_attribute(name)
            || is_reserved_word(name)
        {
            return;
        }
        let component = node.custom_type().to_str().unwrap_or("").to_string();
        let declared = aether_web_ssr::native_views::native_view_schema(&component)
            .is_some_and(|schema| schema.props.contains_key(name));
        if !declared {
            self.report_undeclared_native_view_prop(
                node,
                &StaticAttr { name, value: "", span_start },
            );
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

/// Walks a lowered CEL `Expr` for `<Icon name={...}>`: collects every string-literal value
/// branch (`literals`) and sets `*has_unbounded = true` if any branch evaluates to a runtime
/// value other than a string constant, conditional (`_?_:_`), coalesce (`??` / `||`), constant
/// map/list lookup (`_[_]`), or derived CEL `const` binding (`__ae_derived_cel_*`).
fn inspect_cel_icon_expr(
    expr: &expr_rust_proto::ExprView<'_>,
    screen: layout_rust_proto::UIScreenView<'_>,
    depth: usize,
    literals: &mut Vec<String>,
    has_unbounded: &mut bool,
) {
    if depth > 8 {
        *has_unbounded = true;
        return;
    }
    if expr.has_const_expr() {
        if expr.const_expr().has_string_value() {
            if let Ok(s) = expr.const_expr().string_value().to_str() {
                literals.push(s.to_string());
                return;
            }
        }
        *has_unbounded = true;
        return;
    }
    if expr.has_ident_expr() {
        let name = expr.ident_expr().name().to_str().unwrap_or("");
        if name.starts_with("__ae_derived_") {
            if let Some(db) =
                screen.derived_bindings().iter().find(|d| d.key().to_str() == Ok(name))
            {
                if db.has_expr() {
                    inspect_cel_icon_expr(&db.expr(), screen, depth + 1, literals, has_unbounded);
                    return;
                }
            }
        }
        *has_unbounded = true;
        return;
    }
    if expr.has_call_expr() {
        let call = expr.call_expr();
        let fn_name = call.function().to_str().unwrap_or("");
        if matches!(fn_name, "_?_:_" | "_?:_") && call.args().len() == 3 {
            if let Some(then_arg) = call.args().get(1) {
                inspect_cel_icon_expr(&then_arg, screen, depth + 1, literals, has_unbounded);
            }
            if let Some(else_arg) = call.args().get(2) {
                inspect_cel_icon_expr(&else_arg, screen, depth + 1, literals, has_unbounded);
            }
            return;
        }
        if matches!(fn_name, "??" | "_||_" | "coalesce") && call.args().len() == 2 {
            if let Some(lhs) = call.args().get(0) {
                inspect_cel_icon_expr(&lhs, screen, depth + 1, literals, has_unbounded);
            }
            if let Some(rhs) = call.args().get(1) {
                inspect_cel_icon_expr(&rhs, screen, depth + 1, literals, has_unbounded);
            }
            return;
        }
        if fn_name == "_[_]" && call.args().len() == 2 {
            if let Some(container) = call.args().get(0) {
                if container.has_struct_expr() && !container.struct_expr().entries().is_empty() {
                    for entry in container.struct_expr().entries() {
                        if entry.has_value() {
                            inspect_cel_icon_expr(
                                &entry.value(),
                                screen,
                                depth + 1,
                                literals,
                                has_unbounded,
                            );
                        } else {
                            *has_unbounded = true;
                        }
                    }
                    return;
                }
                if container.has_list_expr() && !container.list_expr().elements().is_empty() {
                    for elem in container.list_expr().elements() {
                        inspect_cel_icon_expr(&elem, screen, depth + 1, literals, has_unbounded);
                    }
                    return;
                }
            }
        }
        *has_unbounded = true;
        for arg in call.args().iter() {
            if arg.has_const_expr() && arg.const_expr().has_string_value() {
                if let Ok(s) = arg.const_expr().string_value().to_str() {
                    literals.push(s.to_string());
                }
            }
        }
        return;
    }
    *has_unbounded = true;
}
