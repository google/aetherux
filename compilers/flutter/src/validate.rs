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

//! Static AST validator enforcing sandbox, concurrency, and Zero-JS guardrails
//! (`AE1011`, `AE1092`..`AE1096`, `AE1107`, `AE2001`..`AE2005`, `AE2010`..`AE2012`, `AE2101`,
//! `AE2102`).

use crate::ast::{ClassKind, DartFile, UiExpr, WidgetNode};
use crate::diag::{DartDiagnosticSink, Span};
use crate::syntax::{Kind, Node, SourceFile};

const FORBIDDEN_DART_IMPORTS: &[&str] = &[
    "dart:io",
    "dart:ffi",
    "dart:html",
    "dart:isolate",
    "dart:mirrors",
    "dart:js",
    "dart:js_interop",
    "package:flutter/rendering.dart",
];

const FORBIDDEN_SUPERCLASSES: &[&str] = &[
    "RenderObject",
    "RenderBox",
    "RenderSliver",
    "SingleChildRenderObjectWidget",
    "MultiChildRenderObjectWidget",
    "LeafRenderObjectWidget",
    "Element",
    "ComponentElement",
    "RenderObjectElement",
];

const FORBIDDEN_SVG_WIDGETS: &[&str] =
    &["Svg", "SvgPath", "SvgCircle", "SvgRect", "SvgLine", "SvgText", "SvgAnimate"];

/// Validates a parsed [`DartFile`] AST against Aether's static guardrails.
pub fn validate_dart_ast(
    file: &DartFile,
    src: &str,
    scripting_enabled: bool,
    sink: &mut DartDiagnosticSink,
) {
    validate_dart_ast_with_icons(
        file,
        src,
        scripting_enabled,
        &aether_common::icons_config::IconsConfig::default(),
        sink,
    );
}

thread_local! {
    static ACTIVE_ICONS_CONFIG: std::cell::RefCell<aether_common::icons_config::IconsConfig> =
        std::cell::RefCell::new(aether_common::icons_config::IconsConfig::default());
}

struct IconsValidationGuard(aether_common::icons_config::IconsConfig);

impl Drop for IconsValidationGuard {
    fn drop(&mut self) {
        ACTIVE_ICONS_CONFIG.with(|slot| {
            *slot.borrow_mut() = std::mem::take(&mut self.0);
        });
    }
}

/// Validates a parsed [`DartFile`] AST with an explicit [`IconsConfig`].
/// `@Entity` / `@EntityResource` takes exactly one of `key:` (a constant) or `keyGetter:`
/// (the name of a getter or field on the same `State`) (`AE2002`).
fn validate_entity_keys(
    cls: &crate::ast::ClassDecl,
    file_name: &str,
    sink: &mut DartDiagnosticSink,
) {
    for field in &cls.fields {
        let crate::ast::StateFieldKind::EntityResource { key, key_getter, .. } = &field.kind else {
            continue;
        };
        let msg = match key_getter {
            Some(_) if !key.is_empty() => format!(
                "`@Entity` field '{}' sets both `key:` and `keyGetter:`; pass only one",
                field.name
            ),
            Some(name)
                if !cls.getters.iter().any(|g| &g.name == name)
                    && !cls.fields.iter().any(|f| &f.name == name) =>
            {
                format!(
                    "`@Entity(keyGetter: '{name}')` on '{}' names no getter or field of '{}'; declare `String get {name} => ...;`",
                    field.name, cls.name
                )
            }
            Some(_) => continue,
            None if key.is_empty() => format!(
                "`@Entity` field '{}' needs a `key:` constant, or `keyGetter:` naming a getter for a key computed from state",
                field.name
            ),
            None => continue,
        };
        sink.error("AE2002", file_name, field.span, msg);
    }
}

/// A radians rotation field (an `onScaleUpdate` assigns it Flutter's `details.rotation`) is
/// derived from the degrees key the gesture writes (STATE_SEMANTICS.md §31.4), so any other
/// write to it (a `setState`, an `initState` assignment) would be lost: `AE1107`.
fn validate_radian_rotation_writes(
    cls: &crate::ast::ClassDecl,
    file_name: &str,
    sink: &mut DartDiagnosticSink,
) {
    use crate::lower::gestures::{rotation_target, scale_update_callbacks};
    if cls.kind != ClassKind::StateClass {
        return;
    }
    let mut radians = std::collections::BTreeSet::new();
    for method in &cls.methods {
        for cb in scale_update_callbacks(method.body_source.as_str()) {
            if let Some((state, _, _, true)) = rotation_target(&cb) {
                radians.insert(state);
            }
        }
    }
    for method in &cls.methods {
        let mut body = method.body_source.as_str().to_string();
        for cb in scale_update_callbacks(method.body_source.as_str()) {
            body = body.replacen(&cb, "", 1);
        }
        for state in &radians {
            if writes_field(&body, state) {
                sink.error(
                    "AE1107",
                    file_name,
                    method.span,
                    format!(
                        "'{state}' holds the pinch rotation in radians, derived from the degrees the \
                         gesture writes; '{}' writes it too, and that write would be lost. Write it \
                         only from `onScaleUpdate`",
                        method.name
                    ),
                );
            }
        }
    }
}

/// Whether `source` assigns `field` (`=`, a compound assignment, `++` / `--`), as a bare name or
/// `this.field`.
fn writes_field(source: &str, field: &str) -> bool {
    let is_ident = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '$';
    let mut from = 0;
    while let Some(at) = source[from..].find(field) {
        let start = from + at;
        let end = start + field.len();
        from = end;
        let before = &source[..start];
        let prev = before.chars().next_back();
        let bare = match prev {
            Some('.') => before.trim_end_matches('.').ends_with("this"),
            Some(c) => !is_ident(c),
            None => true,
        };
        if !bare || source[end..].chars().next().is_some_and(is_ident) {
            continue;
        }
        let after = source[end..].trim_start();
        let assigns = (after.starts_with('=') && !after.starts_with("=="))
            || ["+=", "-=", "*=", "/=", "~/=", "%=", "??=", "++", "--"]
                .iter()
                .any(|op| after.starts_with(op));
        let prefixed = {
            let b = before.trim_end_matches('.').trim_end_matches("this").trim_end();
            b.ends_with("++") || b.ends_with("--")
        };
        if assigns || prefixed {
            return true;
        }
    }
    false
}

pub fn validate_dart_ast_with_icons(
    file: &DartFile,
    src: &str,
    scripting_enabled: bool,
    icons_config: &aether_common::icons_config::IconsConfig,
    sink: &mut DartDiagnosticSink,
) {
    let _icons_guard = ACTIVE_ICONS_CONFIG.with(|slot| {
        let prev = std::mem::replace(&mut *slot.borrow_mut(), icons_config.clone());
        IconsValidationGuard(prev)
    });
    // 1. Validate imports (`AE2002`)
    for imp in &file.imports {
        if FORBIDDEN_DART_IMPORTS.iter().any(|f| imp.uri == *f || imp.uri.starts_with(f)) {
            sink.error(
                "AE2002",
                &file.file_name,
                imp.span,
                format!(
                    "Forbidden platform/VM import '{}' in Aether Flutter screen; screens must compile to pure declarative UIScreen Protobuf",
                    imp.uri
                ),
            );
        }
    }

    // 2. Reject removed `@StyleSheet(...)` annotation (`AE2002`)
    if file.style_sheet.is_some() {
        sink.error(
            "AE2002",
            &file.file_name,
            Span::new(1, 1, 0, src.len().min(16)),
            "Non-Flutter `@StyleSheet(...)` is not supported in Aether Dart; style widgets with idiomatic Flutter `Container`, `Padding`, `SizedBox`, `BoxDecoration`, and `TextStyle`",
        );
    }

    // 2b. Validate `@Screen(scriptModule: ...)` (`AE2102`)
    if let Some(ann) = &file.screen_annotation {
        if ann.script_module.is_some() && !scripting_enabled {
            sink.error(
                "AE2102",
                &file.file_name,
                ann.span,
                "@Screen(scriptModule: ...) is forbidden when scripting is disabled (Zero-JS mode)",
            );
        }
    }

    PAINTERS.with(|m| {
        *m.borrow_mut() = file
            .classes
            .iter()
            .filter(|c| c.kind == ClassKind::CustomPainter)
            .map(|c| (c.name.clone(), c.clone()))
            .collect();
    });

    // 3. Validate classes (`AE2001`, `AE2002`)
    let mut has_widget_class = false;
    for cls in &file.classes {
        validate_entity_keys(cls, &file.file_name, sink);
        validate_radian_rotation_writes(cls, &file.file_name, sink);
        if let Some(sup) = &cls.superclass {
            if FORBIDDEN_SUPERCLASSES.contains(&sup.as_str()) {
                sink.error(
                    "AE2002",
                    &file.file_name,
                    cls.span,
                    format!(
                        "Class '{}' extends low-level Flutter '{}'; only StatelessWidget, StatefulWidget, State<T>, and CustomPainter are supported",
                        cls.name, sup
                    ),
                );
            }
        }
        match cls.kind {
            ClassKind::StatelessWidget | ClassKind::StateClass => {
                has_widget_class = true;
                if cls.build_method().is_none() {
                    sink.error(
                        "AE2001",
                        &file.file_name,
                        cls.span,
                        format!(
                            "Widget class '{}' is missing a `Widget build(BuildContext context)` method",
                            cls.name
                        ),
                    );
                } else if let Some(bm) = cls.build_method() {
                    if bm.root_widget.is_none() && bm.root_ui.is_none() && !sink.has_errors() {
                        sink.error(
                            "AE1060",
                            &file.file_name,
                            bm.span,
                            format!(
                                "`build(BuildContext context)` in '{}' emitted 0 UI widgets; return a root Widget (`Column`, `Row`, `Container`, `Text`, etc.).",
                                cls.name
                            ),
                        );
                    }
                }
            }
            ClassKind::StatefulWidget | ClassKind::CustomPainter => {
                has_widget_class = true;
            }
            ClassKind::StyleClass => {
                sink.error(
                    "AE2002",
                    &file.file_name,
                    cls.span,
                    format!(
                        "Non-Flutter style class '{}' (`@StyleSheet` / `GlobalStyles` / `_Styles`) is not supported; use standard Flutter widgets and `const` `TextStyle` / `Color` constants",
                        cls.name
                    ),
                );
            }
            ClassKind::DataClass => {}
        }

        for method in &cls.methods {
            let owner_widget_name = cls.state_widget_target.as_deref().unwrap_or(&cls.name);
            if let Some(ui) = &method.root_ui {
                validate_ui_expr(ui, &file.file_name, scripting_enabled, sink);
                if method.name == "build" {
                    check_recursive_ui_expr(ui, owner_widget_name, &file.file_name, sink);
                }
            } else if let Some(root) = &method.root_widget {
                validate_widget_tree(root, &file.file_name, scripting_enabled, sink);
                if method.name == "build" {
                    check_recursive_widget_call(root, owner_widget_name, &file.file_name, sink);
                }
            }
        }
    }

    for func in &file.top_functions {
        if let Some(ui) = &func.root_ui {
            validate_ui_expr(ui, &file.file_name, scripting_enabled, sink);
        } else if let Some(root) = &func.root_widget {
            validate_widget_tree(root, &file.file_name, scripting_enabled, sink);
        }
    }

    if !has_widget_class && file.classes.is_empty() {
        sink.error(
            "AE2001",
            &file.file_name,
            Span::new(1, 1, 0, src.len().min(16)),
            "Dart file does not declare any StatelessWidget or StatefulWidget class",
        );
    }

    // 4. Syntax-tree checks for removed Aether-specific deltas (`AE2002`), blocking calls
    //    (`AE2003`), and imperative side effects inside callbacks (`AE2101`).
    check_syntax_guardrails(src, &file.file_name, scripting_enabled, sink);
}

fn validate_ui_expr(
    ui: &UiExpr,
    file_name: &str,
    scripting_enabled: bool,
    sink: &mut DartDiagnosticSink,
) {
    match ui {
        UiExpr::Widget(w) => validate_widget_tree(w, file_name, scripting_enabled, sink),
        UiExpr::Fragment(items) => {
            for item in items {
                validate_ui_expr(item, file_name, scripting_enabled, sink);
            }
        }
        UiExpr::If { then_branch, .. } | UiExpr::MapCall { body: then_branch, .. } => {
            validate_ui_expr(then_branch, file_name, scripting_enabled, sink);
        }
        UiExpr::Ternary { then_branch, else_branch, .. } => {
            validate_ui_expr(then_branch, file_name, scripting_enabled, sink);
            validate_ui_expr(else_branch, file_name, scripting_enabled, sink);
        }
        UiExpr::StringLit(_) | UiExpr::Expr(_) => {}
    }
}

thread_local! {
    /// The screen's `CustomPainter` classes while [`validate_dart_ast`] runs, for `AE2010`.
    static PAINTERS: std::cell::RefCell<std::collections::BTreeMap<String, crate::ast::ClassDecl>> =
        std::cell::RefCell::new(std::collections::BTreeMap::new());
}

/// `AE2010`: a painter a repeating `AnimationController` drives must stay inside the
/// animated-canvas subset (`lower/canvas_js.rs`). `AE2011`: Flutter's `Image` cannot
/// decode SVG. (A table whose rows cannot be enumerated, `AE2012`, is reported by its idiom,
/// `idioms/widgets/tables.rs`.)
fn check_parity_guardrails(node: &WidgetNode, file_name: &str, sink: &mut DartDiagnosticSink) {
    if node.widget_type == "CustomPaint" {
        if let Some(p) = node.named_args.get("painter") {
            if crate::lower::canvas_js::is_animated_painter(p) {
                let result = PAINTERS
                    .with(|m| crate::lower::canvas_js::compile_animated_painter(p, &m.borrow()));
                if let Err(errors) = result {
                    sink.error(
                        "AE2010",
                        file_name,
                        node.span,
                        format!(
                            "This animated `CustomPainter` draws outside the animated canvas subset: {}",
                            errors.join("; ")
                        ),
                    );
                }
            }
        }
    }
    if matches!(node.widget_type.as_str(), "Image.network" | "Image.asset" | "Image") {
        let src = node.positional_args.first().map(|a| a.as_str().trim()).unwrap_or("");
        let path = src.trim_matches(|c| c == '\'' || c == '"');
        let path = path.split(['?', '#']).next().unwrap_or(path);
        if src.len() >= 2
            && path.to_ascii_lowercase().ends_with(".svg")
            && !path.starts_with("data:")
        {
            sink.error(
                "AE2011",
                file_name,
                node.span,
                format!(
                    "`{}({src})` loads an SVG, which Flutter's `Image` cannot decode",
                    node.widget_type
                ),
            );
        }
    }
}

fn validate_widget_tree(
    node: &WidgetNode,
    file_name: &str,
    scripting_enabled: bool,
    sink: &mut DartDiagnosticSink,
) {
    check_parity_guardrails(node, file_name, sink);
    // Implicit animations without a declarative equivalent (`AE2002`, a warning).
    if let Some(message) = crate::lower::motion::unsupported_animation(node) {
        sink.warning("AE2002", file_name, node.span, message);
    }
    // Reject removed Aether-specific non-Flutter deltas (`AE2002`)
    if node.widget_type == "Box" {
        sink.error(
            "AE2002",
            file_name,
            node.span,
            "Non-Flutter `Box` widget is not supported; use standard Flutter `Container`, `SizedBox`, `Padding`, or `DecoratedBox`",
        );
    }
    if FORBIDDEN_SVG_WIDGETS.contains(&node.widget_type.as_str()) {
        sink.error(
            "AE2002",
            file_name,
            node.span,
            format!(
                "Non-Flutter `{}` widget is not supported; use `Icon(Icons.<name>)` for icons or `CustomPaint(painter: ...)` + `CustomPainter` for custom vector graphics",
                node.widget_type
            ),
        );
    }
    if node.named_args.contains_key("className") {
        sink.error(
            "AE2002",
            file_name,
            node.span,
            format!(
                "Non-Flutter `className:` prop on `{}` is not supported; use standard Flutter `Container`, `Padding`, `SizedBox`, `BoxDecoration`, and `TextStyle`",
                node.widget_type
            ),
        );
    }
    if node.named_args.get("style").is_some_and(|s| subtree_calls_ident(s.tree(), "BoxStyle")) {
        sink.error(
            "AE2002",
            file_name,
            node.span,
            format!(
                "Non-Flutter `BoxStyle(...)` on `{}` is not supported; use `Container(padding:, margin:, decoration: BoxDecoration(...))` or `TextStyle(...)`",
                node.widget_type
            ),
        );
    }
    if matches!(node.widget_type.as_str(), "Text" | "SelectableText")
        && node.named_args.contains_key("children")
    {
        sink.error(
            "AE2002",
            file_name,
            node.span,
            format!(
                "Non-Flutter `{}(..., children: [...])` is not supported; use `Text.rich(TextSpan(text: ..., children: [...]))` or `RichText(text: TextSpan(...))`",
                node.widget_type
            ),
        );
    }
    if node.named_args.contains_key("onDrag") {
        sink.error(
            "AE2002",
            file_name,
            node.span,
            format!(
                "Non-Flutter `onDrag:` prop on `{}` is not supported; use `GestureDetector(onHorizontalDragUpdate: ...)` / `GestureDetector(onPanUpdate: ...)` or `Slider(...)`",
                node.widget_type
            ),
        );
    }

    // Check string literal event handlers (`AE1011`)
    for handler_key in
        ["onPressed", "onChanged", "onSubmitted", "onTap", "onLongPress", "onDoubleTap"]
    {
        if let Some(val) = node.named_args.get(handler_key) {
            if matches!(val.expr().kind, Kind::Str(_, _)) {
                sink.error(
                    "AE1011",
                    file_name,
                    node.span,
                    format!(
                        "Event handler `{handler_key}` on `{}` cannot be a string literal; pass a Dart closure `() {{ ... }}`",
                        node.widget_type
                    ),
                );
            } else if !scripting_enabled {
                validate_callback_purity(
                    val.tree(),
                    handler_key,
                    &node.widget_type,
                    file_name,
                    node.span,
                    sink,
                );
            }
        }
    }

    // Check `DropdownButton` `items` (`AE2004`, `AE2005`)
    if node.widget_type.starts_with("DropdownButton") {
        if let Some(items_val) = node.named_args.get("items") {
            if let Kind::Str(inner, _) = &items_val.expr().kind {
                if inner.contains(',') {
                    sink.warning(
                        "AE2004",
                        file_name,
                        node.span,
                        "Comma-delimited string passed to `DropdownButton(items: ...)` instead of a List<DropdownMenuItem>",
                    );
                } else {
                    sink.suggestion(
                        "AE2005",
                        file_name,
                        node.span,
                        "Single string literal passed to `DropdownButton(items: ...)` instead of a List<DropdownMenuItem>",
                    );
                }
            }
        }
    }

    // Check `Icon` / `ImageIcon` (`AE1092`..`AE1095`, `AE1102`)
    let icons_config = ACTIVE_ICONS_CONFIG.with(|slot| slot.borrow().clone());
    if node.widget_type == "ImageIcon" {
        let is_declared_custom = node
            .positional_args
            .first()
            .and_then(|a| crate::lower::icons::resolve_custom_asset_icon(a.as_str(), &icons_config))
            .is_some();
        if !is_declared_custom {
            sink.error(
                "AE1095",
                file_name,
                node.span,
                "`ImageIcon` bitmap/asset icons are not supported unless referencing a declared `icons.custom` SVG; use `Icons.<name>`, `Symbols.<name>`, or `SvgPicture.asset(...)`",
            );
        }
    } else if node.widget_type == "Icon" {
        if let Some(first_arg) = node.positional_args.first() {
            let expr = first_arg.expr().without_const();
            if let Some((ns @ ("Icons" | "Symbols"), icon_member)) = expr.qualified() {
                if icon_member.starts_with("rounded_")
                    || icon_member.starts_with("sharp_")
                    || icon_member.starts_with("twotone_")
                {
                    sink.warning(
                        "AE1094",
                        file_name,
                        node.span,
                        format!(
                            "`{ns}.{icon_member}` sets the icon style, which is set app-wide by the `icon-style.family` token"
                        ),
                    );
                } else if !crate::lower::icons::is_known_material_icon(&format!(
                    "{ns}.{icon_member}"
                )) {
                    let hint = aether_material_icons::suggest_material_symbol(icon_member)
                        .map(|sug| format!(" (did you mean `{ns}.{sug}`?)"))
                        .unwrap_or_default();
                    sink.error(
                        "AE1102",
                        file_name,
                        node.span,
                        format!("Icon `{ns}.{icon_member}` is not in Material Symbols{hint}"),
                    );
                }
            } else if matches!(expr.call_ident(), Some("AssetImage" | "NetworkImage")) {
                let is_custom = expr.call_ident() == Some("AssetImage")
                    && crate::lower::icons::resolve_custom_asset_icon(
                        first_arg.as_str(),
                        &icons_config,
                    )
                    .is_some();
                if !is_custom {
                    sink.error(
                        "AE1095",
                        file_name,
                        node.span,
                        "`Icon` cannot take an `AssetImage` or `NetworkImage` unless referencing a declared `icons.custom` SVG; use `Icons.<name>`",
                    );
                }
            } else {
                // A conditional (`selected ? Icons.videocam : Icons.add`): every icon it reads.
                for icon_member in crate::lower::icons::icon_members(first_arg.as_str()) {
                    if !crate::lower::icons::is_known_material_icon(icon_member) {
                        let hint = aether_material_icons::suggest_material_symbol(icon_member)
                            .map(|sug| format!(" (did you mean `Icons.{sug}`?)"))
                            .unwrap_or_default();
                        sink.error(
                            "AE1102",
                            file_name,
                            node.span,
                            format!("Icon `Icons.{icon_member}` is not in Material Symbols{hint}"),
                        );
                    }
                }
            }
        }
        if let Some(fill_val) = node.named_args.get("fill") {
            let f = fill_val.as_str().trim();
            let is_icon_fill = fill_val.expr().qualified().is_some_and(|(t, _)| t == "IconFill");
            if !is_icon_fill && f != "0.0" && f != "1.0" {
                sink.error(
                    "AE1092",
                    file_name,
                    node.span,
                    format!("`Icon(fill: {f})` must be `IconFill.Outline`, `IconFill.Filled`, or `0.0`/`1.0`"),
                );
            }
        }
    }

    if let Some(ui) = &node.child_ui {
        validate_ui_expr(ui, file_name, scripting_enabled, sink);
    }
    for ui in &node.children_ui {
        validate_ui_expr(ui, file_name, scripting_enabled, sink);
    }
    for ui in node.named_ui_args.values() {
        validate_ui_expr(ui, file_name, scripting_enabled, sink);
    }
}

fn subtree_calls_ident(node: &Node, ident_name: &str) -> bool {
    if matches!(&node.kind, Kind::Str(_, _)) {
        return false;
    }
    if let Kind::Call { callee, .. } = &node.kind {
        if callee.ident() == Some(ident_name) {
            return true;
        }
    }
    node.children().iter().any(|c| subtree_calls_ident(c, ident_name))
}

fn check_recursive_ui_expr(
    ui: &UiExpr,
    owner_widget_name: &str,
    file_name: &str,
    sink: &mut DartDiagnosticSink,
) {
    match ui {
        UiExpr::Widget(w) => check_recursive_widget_call(w, owner_widget_name, file_name, sink),
        UiExpr::Fragment(items) => {
            for item in items {
                check_recursive_ui_expr(item, owner_widget_name, file_name, sink);
            }
        }
        UiExpr::If { then_branch, .. } | UiExpr::MapCall { body: then_branch, .. } => {
            check_recursive_ui_expr(then_branch, owner_widget_name, file_name, sink);
        }
        UiExpr::Ternary { then_branch, else_branch, .. } => {
            check_recursive_ui_expr(then_branch, owner_widget_name, file_name, sink);
            check_recursive_ui_expr(else_branch, owner_widget_name, file_name, sink);
        }
        UiExpr::StringLit(_) | UiExpr::Expr(_) => {}
    }
}

fn check_recursive_widget_call(
    node: &WidgetNode,
    owner_widget_name: &str,
    file_name: &str,
    sink: &mut DartDiagnosticSink,
) {
    if node.widget_type == owner_widget_name {
        sink.error(
            "AE1057",
            file_name,
            node.span,
            format!(
                "Recursive widget instantiation `{owner_widget_name}(...)` inside `{owner_widget_name}.build`; Aether compiles UI trees statically and cannot unroll unbounded recursion."
            ),
        );
        return;
    }
    if let Some(ui) = &node.child_ui {
        check_recursive_ui_expr(ui, owner_widget_name, file_name, sink);
    }
    for ui in &node.children_ui {
        check_recursive_ui_expr(ui, owner_widget_name, file_name, sink);
    }
    for ui in node.named_ui_args.values() {
        check_recursive_ui_expr(ui, owner_widget_name, file_name, sink);
    }
}

fn validate_callback_purity(
    callback_node: &Node,
    handler_key: &str,
    widget_type: &str,
    file_name: &str,
    span: Span,
    sink: &mut DartDiagnosticSink,
) {
    if let Some(pattern) = find_forbidden_callback_construct(callback_node) {
        sink.error(
            "AE2101",
            file_name,
            span,
            format!(
                "`{pattern}` is not allowed in the `{handler_key}` callback on `{widget_type}`"
            ),
        );
    }
}

fn find_forbidden_callback_construct(node: &Node) -> Option<&'static str> {
    match &node.kind {
        Kind::Str(_, _) => return None,
        Kind::Call { callee, .. } => {
            if let Some(id) = callee.ident() {
                match id {
                    "print" => return Some("print("),
                    "debugPrint" => return Some("debugPrint("),
                    "HttpClient" => return Some("HttpClient("),
                    _ => {}
                }
            }
            if let Some(qual) = callee.qualified() {
                match qual {
                    ("http", "get") => return Some("http.get("),
                    ("http", "post") => return Some("http.post("),
                    ("Future", "delayed") => return Some("Future.delayed("),
                    ("Timer", "periodic") => return Some("Timer.periodic("),
                    ("Isolate", "spawn") => return Some("Isolate.spawn("),
                    _ => {}
                }
            }
        }
        Kind::Group { tag: "while" | "do", .. } => return Some("while ("),
        _ => {}
    }
    for child in node.children() {
        if let Some(found) = find_forbidden_callback_construct(child) {
            return Some(found);
        }
    }
    None
}

fn check_syntax_guardrails(
    src: &str,
    file_name: &str,
    scripting_enabled: bool,
    sink: &mut DartDiagnosticSink,
) {
    let file = SourceFile::new(src);
    walk_syntax_guardrails(file.root(), &file, file_name, scripting_enabled, sink);
}

fn walk_syntax_guardrails(
    node: &Node,
    file: &SourceFile,
    file_name: &str,
    scripting_enabled: bool,
    sink: &mut DartDiagnosticSink,
) {
    if matches!(&node.kind, Kind::Str(_, _)) {
        return;
    }

    let already_ae2002_on_line = |sink: &DartDiagnosticSink, line: usize| {
        sink.diagnostics().iter().any(|d| d.code == "AE2002" && d.span.line == line)
    };

    match &node.kind {
        Kind::Call { callee, .. } => {
            let span = file.span(&callee.range);
            if let Some(id) = callee.ident() {
                if id == "BoxStyle" && !already_ae2002_on_line(sink, span.line) {
                    sink.error(
                        "AE2002",
                        file_name,
                        span,
                        "Non-Flutter `BoxStyle(...)` is not supported; use standard Flutter `Container`, `Padding`, `SizedBox`, `BoxDecoration`, and `TextStyle`",
                    );
                } else if FORBIDDEN_SVG_WIDGETS.contains(&id)
                    && !already_ae2002_on_line(sink, span.line)
                {
                    sink.error(
                        "AE2002",
                        file_name,
                        span,
                        format!(
                            "Non-Flutter `{id}` widget is not supported; use `Icon(Icons.<name>)` for icons or `CustomPaint(painter: ...)` + `CustomPainter` for custom vector graphics"
                        ),
                    );
                } else if (id == "useState" || id == "useEffect")
                    && !already_ae2002_on_line(sink, span.line)
                {
                    let foreign = if id == "useState" { "useState(" } else { "useEffect(" };
                    sink.error(
                        "AE2002",
                        file_name,
                        span,
                        format!(
                            "Non-Flutter construct `{foreign}` is not supported in Aether Dart; use idiomatic Flutter `StatefulWidget` + `State<T>` and standard wrapper widgets (`Padding`, `Container`, `SizedBox`)"
                        ),
                    );
                } else if id == "sleep" {
                    sink.error(
                        "AE2003",
                        file_name,
                        span,
                        "Forbidden synchronous blocking call `sleep(` inside UI definition",
                    );
                } else if !scripting_enabled
                    && (id == "print" || id == "HttpClient")
                    && !sink.diagnostics().iter().any(|d| d.code == "AE2101")
                {
                    sink.error(
                        "AE2101",
                        file_name,
                        span,
                        "Event handler has side effects that are not allowed",
                    );
                }
            } else if let Kind::Member { target, name, .. } = &callee.kind {
                if target.ident() == Some("stdin") && name == "readLineSync" {
                    sink.error(
                        "AE2003",
                        file_name,
                        span,
                        "Forbidden synchronous blocking call `stdin.readLineSync(` inside UI definition",
                    );
                } else if matches!(
                    name.as_str(),
                    "readAsStringSync" | "readAsBytesSync" | "writeAsStringSync"
                ) {
                    sink.error(
                        "AE2003",
                        file_name,
                        span,
                        format!(
                            "Forbidden synchronous blocking call `.{name}(` inside UI definition"
                        ),
                    );
                } else if !scripting_enabled
                    && target.ident() == Some("Future")
                    && name == "delayed"
                    && !sink.diagnostics().iter().any(|d| d.code == "AE2101")
                {
                    sink.error(
                        "AE2101",
                        file_name,
                        span,
                        "Event handler has side effects that are not allowed",
                    );
                }
            }
        }
        Kind::Named { name, .. } if name == "className" || name == "onDrag" => {
            let span = file.span(&node.range);
            if !already_ae2002_on_line(sink, span.line) {
                let msg = if name == "className" {
                    "Non-Flutter `className:` prop is not supported; use standard Flutter `Container`, `Padding`, `SizedBox`, `BoxDecoration`, and `TextStyle`"
                } else {
                    "Non-Flutter `onDrag:` prop is not supported; use `GestureDetector(onHorizontalDragUpdate: ...)` / `GestureDetector(onPanUpdate: ...)` or `Slider(...)`"
                };
                sink.error("AE2002", file_name, span, msg);
            }
        }
        Kind::Member { target, .. } => {
            if let Some(id) = target.ident() {
                let span = file.span(&target.range);
                if id == "Modifier" && !already_ae2002_on_line(sink, span.line) {
                    sink.error(
                        "AE2002",
                        file_name,
                        span,
                        "Non-Flutter construct `Modifier.` is not supported in Aether Dart; use idiomatic Flutter `StatefulWidget` + `State<T>` and standard wrapper widgets (`Padding`, `Container`, `SizedBox`)",
                    );
                } else if FORBIDDEN_SVG_WIDGETS.contains(&id)
                    && !already_ae2002_on_line(sink, span.line)
                {
                    sink.error(
                        "AE2002",
                        file_name,
                        span,
                        format!(
                            "Non-Flutter `{id}` widget is not supported; use `Icon(Icons.<name>)` for icons or `CustomPaint(painter: ...)` + `CustomPainter` for custom vector graphics"
                        ),
                    );
                }
            }
        }
        Kind::Ident(id) if id == "remember" => {
            let after = file.text(&(node.range.end..file.as_str().len())).trim_start();
            let span = file.span(&node.range);
            if after.starts_with('{') && !already_ae2002_on_line(sink, span.line) {
                sink.error(
                    "AE2002",
                    file_name,
                    span,
                    "Non-Flutter construct `remember {` is not supported in Aether Dart; use idiomatic Flutter `StatefulWidget` + `State<T>` and standard wrapper widgets (`Padding`, `Container`, `SizedBox`)",
                );
            }
        }
        _ => {}
    }

    for child in node.children() {
        walk_syntax_guardrails(child, file, file_name, scripting_enabled, sink);
    }
}
