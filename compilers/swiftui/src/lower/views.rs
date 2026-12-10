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

//! Lowers built-in SwiftUI `View`s and `Shape`s (`VStack`, `HStack`, `ZStack`,
//! `ScrollView`, `NavigationStack`, `NavigationLink`, `List`, `Form`, `Section`,
//! `Group`, `GroupBox`, `TabView`, `GeometryReader`, `Spacer`, `Divider`,
//! `Text`, `Label`, `Link`, `Button`, `TextField`, `SecureField`, `TextEditor`,
//! `Toggle`, `Slider`, `Stepper`, `Picker`, `DatePicker`, `ProgressView`,
//! `Gauge`, `Image`, `AsyncImage`, `Icon`, `Circle`, `Capsule`, `Rectangle`,
//! `RoundedRectangle`, `Color`, `LinearGradient`, `Dialog`, `Drawer`, etc.)
//! into canonical TSX elements.

use crate::ast::{CallArg, ClosureExpr, ClosureParam, Expr, Stmt};
use crate::expr::methods::format_obj_key;
use crate::expr::{format_float, quote_js_string, ExprLowerContext};
use crate::lower::actions::lower_action_handler;
use crate::lower::components::{
    extract_single_unstyled_text_child, format_inline_text_expr, format_opening_tag,
    lower_custom_view_call, lower_stmt_list_to_jsx_with_parent, lower_view_expr_to_jsx,
};
use crate::lower::modifiers::{
    extract_numeric_style, format_jsx_attr_val, wrap_with_outer_layers, LoweredModifier,
    LoweredViewModifiers,
};
use crate::lower::native_views::{is_native_view_name, lower_native_view_call};
use crate::lower::repeaters::{lower_foreach_call, lower_lazy_stack_or_grid};
use crate::lower::state_hooks::ExtractedHooks;
use crate::lower::styles::{
    apply_shape_expr_radius, find_arg, lower_2d_alignment, lower_color_style_val,
    lower_dimension_style_val, lower_horizontal_alignment, lower_vertical_alignment,
    normalize_sf_symbol_name, try_lower_gradient_expr,
};
use crate::lower::tables::{
    lower_disclosure_group_call, lower_swiftui_grid_call, lower_table_or_list_call,
    resolve_table_or_list_tag,
};
use crate::lower::vector_canvas::{lower_canvas_call, lower_svg_call};

/// Extracts `(read_js, write_fn)` from a `$binding` argument (`$query`, `$form.email`,
/// `$items[i].done`). `write_fn` takes a JS value expression string (e.g. `"e.target.value"`) and
/// returns the JS setter statement.
pub fn extract_binding_read_and_write(
    expr: &Expr,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
) -> (String, Option<Box<dyn Fn(&str) -> String>>) {
    // `$item` / `$item.done` inside `ForEach($items) { $item in ... }`: read the loop element,
    // write back through the collection.
    if let Some(rewritten) = ctx.rewrite_element_binding(expr) {
        let (_, write) = extract_binding_read_and_write(&rewritten, ctx, hooks);
        let read_js = ctx.lower_expr(match expr {
            Expr::Binding { target, .. } => target.as_ref(),
            other => other,
        });
        return (read_js, write);
    }
    let target = match expr {
        Expr::Binding { target, .. } => target.as_ref(),
        other => other,
    };

    // 0. `Binding(get: { shown }, set: { draft = $0 })`: read through the getter; a write runs the
    // setter's statements with its parameter bound to the new value.
    if let Expr::Call { callee, args: b_args, .. } = target {
        if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Binding") {
            if let (Some(Expr::Closure(get_cl)), Some(Expr::Closure(set_cl))) =
                (find_arg(b_args, "get", None), find_arg(b_args, "set", None))
            {
                let read_js =
                    crate::expr::comprehensions::lower_closure_expr_body(&get_cl.body, ctx);
                let set_cl = set_cl.clone();
                let ctx = ctx.clone();
                let hooks = hooks.clone();
                return (
                    read_js,
                    Some(Box::new(move |val_js: &str| {
                        let mut c = ctx.clone();
                        let pname = match set_cl.params.first() {
                            Some(ClosureParam::Single { name, .. }) => name.clone(),
                            _ => "__p0".to_string(),
                        };
                        c.local_vars.remove(&pname);
                        c.aliases.insert(pname, val_js.to_string());
                        let stmts = crate::lower::actions::lower_action_stmt_block_with_mode(
                            &set_cl.body,
                            &c,
                            &hooks,
                            false,
                        );
                        match &stmts[..] {
                            [one] => one.clone(),
                            _ => format!("{{ {}; }}", stmts.join("; ")),
                        }
                    })),
                );
            }
        }
    }

    // 1. `$query`
    if let Expr::Ident(var_name, _) = target {
        let read_js = ctx.resolve_ident_js(var_name);
        if hooks.binding_vars.contains(var_name) {
            let cb = ExtractedHooks::binding_callback_for(var_name);
            return (read_js, Some(Box::new(move |val_js| format!("{cb}({val_js})"))));
        }
        if !ctx.local_vars.contains(var_name) && hooks.is_state_var(var_name) {
            let setter = hooks.setter_for(var_name);
            return (read_js, Some(Box::new(move |val_js| format!("{setter}({val_js})"))));
        }
        return (read_js, None);
    }

    // 2. `$form.email` or `$items[idx].done`
    if let Expr::Member { target: sub_t, name: field, .. } = target {
        if let Expr::Ident(var_name, _) = sub_t.as_ref() {
            if !ctx.local_vars.contains(var_name) && hooks.is_state_var(var_name) {
                let state_ident = hooks.resolve_state_ident(var_name).to_string();
                let setter = hooks.setter_for(var_name);
                let fld = format_obj_key(field);
                let read_js = format!("{state_ident}.{field}");
                return (
                    read_js,
                    Some(Box::new(move |val_js| {
                        format!("{setter}({{...{state_ident}, {fld}: {val_js}}})")
                    })),
                );
            }
        }
        if let Expr::Subscript { target: arr_base, args: sub_args, .. } = sub_t.as_ref() {
            if let (Expr::Ident(var_name, _), Some(idx_arg)) = (arr_base.as_ref(), sub_args.first())
            {
                if !ctx.local_vars.contains(var_name) && hooks.is_state_var(var_name) {
                    let state_ident = hooks.resolve_state_ident(var_name).to_string();
                    let setter = hooks.setter_for(var_name);
                    let idx_js = ctx.lower_expr(&idx_arg.value);
                    let fld = format_obj_key(field);
                    let read_js = format!("{state_ident}[{idx_js}].{field}");
                    return (
                        read_js,
                        Some(Box::new(move |val_js| {
                            format!(
                                "{setter}({state_ident}.map((__el: any, __i: number) => __i === ({idx_js}) ? {{...__el, {fld}: {val_js}}} : __el))"
                            )
                        })),
                    );
                }
            }
        }
    }

    // 3. `$items[idx]`
    if let Expr::Subscript { target: arr_base, args: sub_args, .. } = target {
        if let (Expr::Ident(var_name, _), Some(idx_arg)) = (arr_base.as_ref(), sub_args.first()) {
            if !ctx.local_vars.contains(var_name) && hooks.is_state_var(var_name) {
                let state_ident = hooks.resolve_state_ident(var_name).to_string();
                let setter = hooks.setter_for(var_name);
                let idx_js = ctx.lower_expr(&idx_arg.value);
                let read_js = format!("{state_ident}[{idx_js}]");
                return (
                    read_js,
                    Some(Box::new(move |val_js| {
                        format!(
                            "{setter}({state_ident}.map((__el: any, __i: number) => __i === ({idx_js}) ? {val_js} : __el))"
                        )
                    })),
                );
            }
        }
    }

    (ctx.lower_expr(target), None)
}

/// Dispatches a base SwiftUI `View` call + unwrapped `view_mods` into canonical JSX lines.
#[allow(clippy::too_many_arguments)]
pub fn lower_swiftui_view_call(
    fn_name: &str,
    base_expr: &Expr,
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    additional_trailing_closures: &[(String, ClosureExpr)],
    view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    // 0. A `struct Card: View` (or `Badge`, `Avatar`, ...) declared in this file or workspace
    //    shadows the same-named built-in, exactly as it does in Swift.
    if fn_name.starts_with(|c: char| c.is_ascii_uppercase())
        && ctx.component_params.contains_key(fn_name)
    {
        return lower_custom_view_call(
            fn_name,
            args,
            trailing_closure,
            additional_trailing_closures,
            view_mods,
            ctx,
            hooks,
            indent,
        );
    }

    // 1. Repeaters & Lazy grids/stacks
    if fn_name == "ForEach" {
        return lower_foreach_call(
            args,
            trailing_closure,
            view_mods.parent_is_hstack,
            ctx,
            hooks,
            indent,
        );
    }
    if matches!(fn_name, "LazyVStack" | "LazyHStack" | "LazyVGrid" | "LazyHGrid") {
        return lower_lazy_stack_or_grid(
            fn_name,
            args,
            trailing_closure,
            view_mods,
            ctx,
            hooks,
            indent,
        );
    }

    // 2. Vector & Canvas
    if matches!(fn_name, "Svg" | "SVG") {
        return lower_svg_call(args, trailing_closure, view_mods, ctx, hooks, indent);
    }
    // `ScriptCanvas(width:height:animate:targetFps:onDraw:)`: Aether's JavaScript-drawn canvas.
    if fn_name == "Canvas" || fn_name == "ScriptCanvas" {
        return lower_canvas_call(args, trailing_closure, view_mods, ctx, hooks, indent);
    }
    if fn_name == "Path" || ctx.shape_structs.contains_key(fn_name) {
        return crate::lower::vector_canvas::lower_path_view_call(
            base_expr, view_mods, ctx, hooks, indent,
        );
    }

    // 3. Grids, Tables, Lists & DisclosureGroup
    if matches!(fn_name, "Grid" | "GridRow") {
        return lower_swiftui_grid_call(
            fn_name,
            args,
            trailing_closure,
            view_mods,
            ctx,
            hooks,
            indent,
        );
    }
    if fn_name == "DisclosureGroup" {
        return lower_disclosure_group_call(
            args,
            trailing_closure,
            additional_trailing_closures,
            view_mods,
            ctx,
            hooks,
            indent,
        );
    }
    if let Some(table_tag) = resolve_table_or_list_tag(fn_name) {
        return lower_table_or_list_call(
            table_tag,
            args,
            trailing_closure,
            view_mods,
            ctx,
            hooks,
            indent,
        );
    }

    // 4. A `CodeScannerView` in a layout is a live viewfinder (`lower/code_scanner.rs`).
    if fn_name == "CodeScannerView" {
        if let Some(completion) =
            crate::lower::code_scanner::completion_closure(args, trailing_closure)
        {
            return crate::lower::code_scanner::lower_viewfinder(
                args, completion, view_mods, ctx, hooks, indent,
            );
        }
    }

    // 5. Native viewport extensions
    if is_native_view_name(fn_name) {
        return lower_native_view_call(
            fn_name,
            args,
            trailing_closure,
            view_mods,
            ctx,
            hooks,
            indent,
        );
    }

    // 5. Shapes & Colors used directly as SwiftUI Views!
    if matches!(
        fn_name,
        "Circle"
            | "Capsule"
            | "Rectangle"
            | "RoundedRectangle"
            | "UnevenRoundedRectangle"
            | "Ellipse"
    ) {
        return lower_shape_view_call(fn_name, base_expr, view_mods, ctx, hooks, indent);
    }
    if matches!(fn_name, "Color" | "LinearGradient" | "RadialGradient") {
        return lower_color_or_gradient_view_call(base_expr, view_mods, ctx, hooks, indent);
    }

    // 6. Core SwiftUI layout, typography, controls, media & overlays
    match fn_name {
        "VStack" | "HStack" => {
            lower_stack_call(fn_name, args, trailing_closure, view_mods, ctx, hooks, indent)
        }
        // Aether's wrapping row: lays children out like an `HStack` and wraps them onto new
        // lines when they run out of width (`FlowLayout(spacing: 8) { ... }`).
        "FlowLayout" => {
            let mut view_mods = view_mods;
            view_mods.inner.styles.push(("flexWrap".to_string(), "'wrap'".to_string()));
            if !view_mods.inner.styles.iter().any(|(k, _)| k == "width" || k == "flex")
                && trailing_closure.is_some_and(|tc| stmts_have_full_width_child(&tc.body, ctx))
            {
                view_mods.inner.styles.push(("width".to_string(), "'100%'".to_string()));
            }
            lower_stack_call("HStack", args, trailing_closure, view_mods, ctx, hooks, indent)
        }
        "ZStack" => lower_zstack_call(args, trailing_closure, view_mods, ctx, hooks, indent),
        "Box" | "Card" | "Avatar" | "GroupBox" => {
            lower_box_like_call(fn_name, args, trailing_closure, view_mods, ctx, hooks, indent)
        }
        "Group" | "AnyView" | "TimelineView" | "ScrollViewReader" => {
            // `TimelineView(.animation) { timeline in Canvas { ... } }`: a frame-driven canvas.
            if fn_name == "TimelineView" {
                if let Some(tc) = trailing_closure {
                    if let Some(lines) = crate::lower::vector_canvas::lower_timeline_canvas(
                        tc,
                        view_mods.clone(),
                        ctx,
                        hooks,
                        indent,
                    ) {
                        return lines;
                    }
                }
            }
            if let Some(tc) = trailing_closure {
                let inner = lower_stmt_list_to_jsx_with_parent(
                    &tc.body,
                    view_mods.parent_is_hstack,
                    ctx,
                    hooks,
                    indent,
                );
                wrap_with_outer_layers(inner, &view_mods.outer_wrappers, ctx, hooks, indent)
            } else if let Some(first) = args.first() {
                let inner = crate::lower::components::lower_view_expr_to_jsx(
                    &first.value,
                    view_mods.parent_is_hstack,
                    ctx,
                    hooks,
                    indent,
                );
                wrap_with_outer_layers(inner, &view_mods.outer_wrappers, ctx, hooks, indent)
            } else {
                Vec::new()
            }
        }
        "EmptyView" | "EditButton" => Vec::new(),
        // `ViewThatFits` picks the first child that fits; the widest (first) is the best static
        // approximation on web.
        "ViewThatFits" => {
            let first =
                trailing_closure.and_then(|tc| tc.body.iter().find(|s| matches!(s, Stmt::Expr(_))));
            let inner = first
                .map(|s| {
                    lower_stmt_list_to_jsx_with_parent(
                        std::slice::from_ref(s),
                        false,
                        ctx,
                        hooks,
                        indent,
                    )
                })
                .unwrap_or_default();
            wrap_with_outer_layers(inner, &view_mods.outer_wrappers, ctx, hooks, indent)
        }
        "ControlGroup" => {
            lower_stack_call("HStack", &[], trailing_closure, view_mods, ctx, hooks, indent)
        }
        "ContentUnavailableView" => lower_content_unavailable_call(
            args,
            trailing_closure,
            additional_trailing_closures,
            view_mods,
            ctx,
            hooks,
            indent,
        ),
        "ShareLink" => lower_share_link_call(args, trailing_closure, view_mods, ctx, hooks, indent),
        "NavigationSplitView" => lower_navigation_split_view_call(
            trailing_closure,
            additional_trailing_closures,
            view_mods,
            ctx,
            hooks,
            indent,
        ),
        // `Tab("Home", systemImage: "house") { ... }` outside a selection-driven `TabView`.
        "Tab" => {
            let inner = trailing_closure
                .map(|tc| lower_stmt_list_to_jsx_with_parent(&tc.body, false, ctx, hooks, indent))
                .unwrap_or_default();
            wrap_with_outer_layers(inner, &view_mods.outer_wrappers, ctx, hooks, indent)
        }
        "GeometryReader" => {
            lower_geometry_reader_call(trailing_closure, view_mods, ctx, hooks, indent)
        }
        "NavigationStack" | "NavigationView" => {
            lower_navigation_stack_call(args, trailing_closure, view_mods, ctx, hooks, indent)
        }
        "TabView" => lower_tab_view_call(args, trailing_closure, view_mods, ctx, hooks, indent),
        "Menu" => lower_menu_call(args, trailing_closure, view_mods, ctx, hooks, indent),
        "NavigationLink" => lower_navigation_link_call(
            args,
            trailing_closure,
            additional_trailing_closures,
            view_mods,
            ctx,
            hooks,
            indent,
        ),
        "ScrollView" => {
            lower_scroll_view_call(args, trailing_closure, view_mods, ctx, hooks, indent)
        }
        "List" | "Form" => {
            lower_list_or_form_call(fn_name, args, trailing_closure, view_mods, ctx, hooks, indent)
        }
        "Section" => lower_section_call(
            args,
            trailing_closure,
            additional_trailing_closures,
            view_mods,
            ctx,
            hooks,
            indent,
        ),
        "Spacer" => lower_spacer_call(args, view_mods, ctx, hooks, indent),
        "AetherTrans" => lower_aether_trans_call(args, view_mods, ctx, hooks, indent),
        "Divider" => lower_divider_call(view_mods, ctx, hooks, indent),
        "Text" => lower_text_call(args, view_mods, ctx, hooks, indent),
        "Label" => lower_label_call(
            args,
            trailing_closure,
            additional_trailing_closures,
            view_mods,
            ctx,
            hooks,
            indent,
        ),
        "LabeledContent" => lower_labeled_content_call(
            args,
            trailing_closure,
            additional_trailing_closures,
            view_mods,
            ctx,
            hooks,
            indent,
        ),
        "Link" => lower_link_call(args, trailing_closure, view_mods, ctx, hooks, indent),
        "Button" | "Badge" | "Chip" => lower_button_call(
            fn_name,
            args,
            trailing_closure,
            additional_trailing_closures,
            view_mods,
            ctx,
            hooks,
            indent,
        ),
        "TextField" | "SecureField" | "TextEditor" | "Input" => {
            lower_text_input_call(fn_name, args, view_mods, ctx, hooks, indent)
        }
        "Toggle" | "Switch" | "Checkbox" | "Radio" => {
            lower_toggle_call(fn_name, args, trailing_closure, view_mods, ctx, hooks, indent)
        }
        "Slider" => lower_slider_call(args, view_mods, ctx, hooks, indent),
        "Stepper" => lower_stepper_call(args, trailing_closure, view_mods, ctx, hooks, indent),
        "Picker" | "SegmentedControl" | "Select" => {
            lower_picker_call(fn_name, args, trailing_closure, view_mods, ctx, hooks, indent)
        }
        "Option" => lower_option_call(args, trailing_closure, view_mods, ctx, hooks, indent),
        "DatePicker" => lower_date_picker_call(args, view_mods, ctx, hooks, indent),
        "ProgressView" | "ActivityIndicator" => {
            lower_progress_view_call(fn_name, args, view_mods, ctx, hooks, indent)
        }
        "Gauge" => lower_gauge_call(args, view_mods, ctx, hooks, indent),
        "Image" | "AsyncImage" => lower_image_or_sf_symbol_call(
            fn_name,
            args,
            trailing_closure,
            view_mods,
            ctx,
            hooks,
            indent,
        ),
        "Icon" => lower_explicit_icon_call(args, view_mods, ctx, hooks, indent),
        "Video" | "VideoPlayer" | "Audio" => {
            lower_media_call(fn_name, args, view_mods, ctx, hooks, indent)
        }
        "Html" | "HTML" | "Iframe" | "WebView" => {
            lower_iframe_call(args, view_mods, ctx, hooks, indent)
        }
        "Dialog" | "Drawer" => lower_dialog_or_drawer_call(
            fn_name,
            args,
            trailing_closure,
            view_mods,
            ctx,
            hooks,
            indent,
        ),
        "Suspense" | "ErrorBoundary" | "LazyView" => lower_boundary_or_lazy_view_call(
            fn_name,
            args,
            trailing_closure,
            view_mods,
            ctx,
            hooks,
            indent,
        ),
        "McpApp" => lower_mcp_app_view_call(args, view_mods, ctx, hooks, indent),
        "AetherTool" | "useTool" => Vec::new(), // hoisted in `state_hooks`
        _ => lower_custom_view_call(
            fn_name,
            args,
            trailing_closure,
            additional_trailing_closures,
            view_mods,
            ctx,
            hooks,
            indent,
        ),
    }
}

/// Whether any view in `stmts` (looking through `if`/`switch` branches, `ForEach` bodies, and
/// `@ViewBuilder` helpers) expands horizontally (`maxWidth: .infinity`, `Spacer()`, `Divider()`,
/// `Slider()`, `ProgressView()`, `GeometryReader`, unframed shapes/colors/canvas, etc.).
pub(crate) fn stmts_have_full_width_child(stmts: &[Stmt], ctx: &ExprLowerContext) -> bool {
    stmts.iter().any(|st| match st {
        Stmt::Expr(e) | Stmt::Return { value: Some(e), .. } => expr_is_full_width_view(e, ctx),
        Stmt::If { then_branch, else_branch, .. } => {
            stmts_have_full_width_child(then_branch, ctx)
                || stmts_have_full_width_child(else_branch, ctx)
        }
        Stmt::Switch { cases, .. } => {
            cases.iter().any(|c| stmts_have_full_width_child(&c.body, ctx))
        }
        _ => false,
    })
}

fn expr_is_full_width_view(e: &Expr, ctx: &ExprLowerContext) -> bool {
    let (base, steps) = crate::lower::modifiers::split_view_and_modifiers(e);
    let framed_infinity = steps.iter().any(|st| {
        st.name == "frame"
            && (find_arg(st.args, "maxWidth", None)
                .is_some_and(|v| lower_dimension_style_val(v, ctx) == "'100%'")
                || find_arg(st.args, "width", None).is_some_and(|v| {
                    let w_val = lower_dimension_style_val(v, ctx);
                    w_val == "'100%'" || w_val.contains('%')
                }))
    });
    if framed_infinity {
        return true;
    }
    let has_explicit_width =
        steps.iter().any(|st| st.name == "frame" && find_arg(st.args, "width", None).is_some());
    if has_explicit_width {
        return false;
    }
    match base {
        Expr::Ident(name, _) => {
            if let Some(crate::expr::ViewHelperDecl::ComputedProp(prop)) =
                ctx.view_helpers.get(name)
            {
                if !ctx.inline_stack.contains(name) {
                    if let Some(getter) = &prop.getter {
                        let mut sub = ctx.clone();
                        sub.inline_stack.push(name.clone());
                        return stmts_have_full_width_child(getter, &sub);
                    }
                }
            }
            crate::lower::styles::try_lower_color_expr_with_ctx(base, ctx).is_some()
        }
        Expr::Member { target, name, .. } => {
            if matches!(target.as_ref(), Expr::SelfRef(_)) {
                if let Some(crate::expr::ViewHelperDecl::ComputedProp(prop)) =
                    ctx.view_helpers.get(name)
                {
                    if !ctx.inline_stack.contains(name) {
                        if let Some(getter) = &prop.getter {
                            let mut sub = ctx.clone();
                            sub.inline_stack.push(name.clone());
                            return stmts_have_full_width_child(getter, &sub);
                        }
                    }
                }
            }
            crate::lower::styles::try_lower_color_expr_with_ctx(base, ctx).is_some()
        }
        Expr::LeadingDot { .. } => {
            crate::lower::styles::try_lower_color_expr_with_ctx(base, ctx).is_some()
        }
        Expr::Call { callee, args, trailing_closure, additional_trailing_closures, .. } => {
            let fn_name_opt = match callee.as_ref() {
                Expr::Ident(n, _) => Some(n.as_str()),
                Expr::Member { target, name, .. }
                    if matches!(target.as_ref(), Expr::SelfRef(_)) =>
                {
                    Some(name.as_str())
                }
                _ => None,
            };
            let Some(fn_name) = fn_name_opt else {
                return false;
            };
            if matches!(
                fn_name,
                "Spacer"
                    | "Divider"
                    | "Slider"
                    | "TextField"
                    | "SecureField"
                    | "TextEditor"
                    | "ProgressView"
                    | "GeometryReader"
                    | "ScrollView"
                    | "List"
                    | "Form"
                    | "Table"
                    | "Rectangle"
                    | "RoundedRectangle"
                    | "UnevenRoundedRectangle"
                    | "Capsule"
                    | "Circle"
                    | "Ellipse"
                    | "Color"
                    | "LinearGradient"
                    | "RadialGradient"
                    | "Canvas"
                    | "Path"
            ) || ctx.shape_structs.contains_key(fn_name)
                || ctx.full_width_components.contains(fn_name)
            {
                return true;
            }
            if matches!(
                fn_name,
                "VStack"
                    | "HStack"
                    | "ZStack"
                    | "LazyVStack"
                    | "LazyHStack"
                    | "LazyVGrid"
                    | "Grid"
                    | "Group"
                    | "ForEach"
            ) {
                return trailing_closure
                    .as_ref()
                    .is_some_and(|tc| stmts_have_full_width_child(&tc.body, ctx));
            }
            if fn_name == "Button" {
                let lbl_cl = additional_trailing_closures
                    .iter()
                    .find(|(l, _)| l == "label")
                    .map(|(_, c)| c)
                    .or_else(|| {
                        if find_arg(args, "action", None).is_some()
                            || find_arg(args, "onClick", None).is_some()
                        {
                            trailing_closure.as_deref()
                        } else {
                            None
                        }
                    });
                return lbl_cl.is_some_and(|cl| stmts_have_full_width_child(&cl.body, ctx));
            }
            if let Some(crate::expr::ViewHelperDecl::Func(f)) = ctx.view_helpers.get(fn_name) {
                if !ctx.inline_stack.contains(&f.name) {
                    let mut sub = ctx.clone();
                    sub.inline_stack.push(f.name.clone());
                    return stmts_have_full_width_child(&f.body, &sub);
                }
            }
            false
        }
        Expr::Ternary { then_expr, else_expr, .. } => {
            expr_is_full_width_view(then_expr, ctx) || expr_is_full_width_view(else_expr, ctx)
        }
        _ => false,
    }
}

fn stmts_have_full_height_child(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|st| match st {
        Stmt::Expr(e) | Stmt::Return { value: Some(e), .. } => {
            let (base, steps) = crate::lower::modifiers::split_view_and_modifiers(e);
            let framed_h = steps.iter().any(|s| {
                s.name == "frame"
                    && find_arg(s.args, "maxHeight", None).is_some_and(
                        |v| matches!(v, Expr::LeadingDot { name, .. } if name == "infinity"),
                    )
            });
            let has_fixed_h = steps
                .iter()
                .any(|s| s.name == "frame" && find_arg(s.args, "height", None).is_some());
            if framed_h {
                return true;
            }
            if has_fixed_h {
                return false;
            }
            matches!(
                base,
                Expr::Call { callee, .. }
                    if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Spacer")
            )
        }
        Stmt::If { then_branch, else_branch, .. } => {
            stmts_have_full_height_child(then_branch) || stmts_have_full_height_child(else_branch)
        }
        _ => false,
    })
}

fn stmts_have_positioned_child(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|s| match s {
        Stmt::Expr(e) | Stmt::Return { value: Some(e), .. } => expr_has_position_modifier(e),
        Stmt::If { then_branch, else_branch, .. } => {
            stmts_have_positioned_child(then_branch) || stmts_have_positioned_child(else_branch)
        }
        _ => false,
    })
}

fn expr_has_position_modifier(expr: &Expr) -> bool {
    let (base, steps) = crate::lower::modifiers::split_view_and_modifiers(expr);
    if steps.iter().any(|s| s.name == "position") {
        return true;
    }
    if let Expr::Call { callee, trailing_closure: Some(tc), .. } = base {
        if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "ForEach" || n == "Group") {
            return stmts_have_positioned_child(&tc.body);
        }
    }
    false
}

fn lower_stack_call(
    fn_name: &str,
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let is_hstack = fn_name == "HStack";
    // A `VStack` or `HStack` that holds a full-width child (`maxWidth: .infinity`, `Spacer()`,
    // `Divider()`, `Slider()`, `ProgressView()`, etc.) spans its container as SwiftUI lays it out.
    if !view_mods.inner.styles.iter().any(|(k, _)| k == "width" || k == "flex" || k == "position")
        && trailing_closure.is_some_and(|tc| stmts_have_full_width_child(&tc.body, ctx))
    {
        if view_mods.parent_is_hstack {
            view_mods.inner.styles.push(("flex".to_string(), "1".to_string()));
            if !view_mods.inner.styles.iter().any(|(k, _)| k == "minWidth") {
                view_mods.inner.styles.push(("minWidth".to_string(), "0".to_string()));
            }
        } else {
            view_mods.inner.styles.push(("width".to_string(), "'100%'".to_string()));
        }
    }
    if !is_hstack
        && ctx.parent_is_zstack
        && !view_mods
            .inner
            .styles
            .iter()
            .any(|(k, _)| k == "height" || k == "flex" || k == "position")
        && trailing_closure.is_some_and(|tc| stmts_have_full_height_child(&tc.body))
    {
        view_mods.inner.styles.push(("height".to_string(), "'100%'".to_string()));
    }
    // In SwiftUI, a view with `.position(x:y:)` proposes and accepts the full parent size;
    // when an `HStack`/`VStack` without an explicit frame wraps `.position(...)` children,
    // expand it to 100%x100% so child coordinates are relative to the container's `(0, 0)`.
    if !view_mods.inner.styles.iter().any(|(k, _)| k == "width" || k == "position")
        && trailing_closure.is_some_and(|tc| stmts_have_positioned_child(&tc.body))
    {
        view_mods.inner.styles.push(("width".to_string(), "'100%'".to_string()));
        if !view_mods.inner.styles.iter().any(|(k, _)| k == "height") {
            view_mods.inner.styles.push(("height".to_string(), "'100%'".to_string()));
        }
    }
    let tag = view_mods
        .inner
        .semantic_tag
        .as_deref()
        .unwrap_or(if is_hstack { "HStack" } else { "VStack" })
        .to_string();

    // A `.frame(...)` on the stack itself places the stack's content inside the frame: its
    // `alignment` is (horizontal, vertical), so the main axis takes the vertical part on a
    // `VStack` and the horizontal part on an `HStack`; with no `alignment`, a frame larger than
    // the content along the main axis centers it (SwiftUI's default `.center`).
    if let Some(frame) = view_mods.inner_frame {
        let styles = &mut view_mods.inner.styles;
        if let Some((h_al, v_al)) = frame.alignment {
            styles.retain(|(k, _)| k != "justifyContent" && k != "alignItems");
            let (main, cross) = if is_hstack { (h_al, v_al) } else { (v_al, h_al) };
            styles.push(("justifyContent".to_string(), main.to_string()));
            styles.push(("alignItems".to_string(), cross.to_string()));
        } else if (if is_hstack { frame.sized_w } else { frame.sized_h })
            && !styles.iter().any(|(k, _)| k == "justifyContent")
        {
            styles.push(("justifyContent".to_string(), "'center'".to_string()));
        }
    }

    if let Some(al) = find_arg(args, "alignment", None) {
        let ai_opt =
            if is_hstack { lower_vertical_alignment(al) } else { lower_horizontal_alignment(al) };
        if let Some(ai) = ai_opt {
            view_mods.inner.styles.retain(|(k, _)| k != "alignItems");
            view_mods.inner.styles.push(("alignItems".to_string(), ai));
        }
    } else if !view_mods.inner.styles.iter().any(|(k, _)| k == "alignItems") {
        // SwiftUI's `VStack` and `HStack` both default to `.center` cross-axis alignment!
        view_mods.inner.styles.push(("alignItems".to_string(), "'center'".to_string()));
    }

    let gap = find_arg(args, "spacing", None)
        .map(|e| lower_dimension_style_val(e, ctx))
        .unwrap_or_else(|| "8".to_string());
    if !view_mods.inner.styles.iter().any(|(k, _)| k == "gap") {
        view_mods.inner.styles.push(("gap".to_string(), gap));
    }

    // Propagate tight container height to direct single-line `Text` children (`AE6104` calibration)
    let mut child_ctx = ctx.clone();
    child_ctx.parent_is_zstack = false;
    let pad_v = extract_vertical_padding_sum(&view_mods.inner.styles);
    if let Some(fixed_h) = extract_numeric_style(&view_mods.inner.styles, "height") {
        let content_h = (fixed_h - pad_v).max(1.0);
        if is_hstack {
            child_ctx.tight_container_height = Some(content_h);
        }
        child_ctx.container_height = Some(content_h);
    } else if let Some(ch) = child_ctx.container_height {
        if pad_v > 0.0 {
            child_ctx.container_height = Some((ch - pad_v).max(1.0));
        }
    }

    let Some(tc) = trailing_closure else {
        let open = format_opening_tag(&tag, &view_mods.inner, true);
        return wrap_with_outer_layers(
            vec![format!("{pad}{open}")],
            &view_mods.outer_wrappers,
            ctx,
            hooks,
            indent,
        );
    };

    let mut lines = Vec::new();
    let open = format_opening_tag(&tag, &view_mods.inner, false);
    lines.push(format!("{pad}{open}"));
    lines.extend(lower_stmt_list_to_jsx_with_parent(
        &tc.body,
        is_hstack,
        &child_ctx,
        hooks,
        indent + 2,
    ));
    lines.push(format!("{pad}</{tag}>"));

    wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent)
}

fn extract_vertical_padding_sum(styles: &[(String, String)]) -> f64 {
    let mut pad_v = 0.0_f64;
    for (k, v) in styles {
        if let Ok(fv) = v.parse::<f64>() {
            match k.as_str() {
                "padding" => pad_v += fv * 2.0,
                "paddingTop" | "paddingBottom" | "paddingBlockStart" | "paddingBlockEnd" => {
                    pad_v += fv;
                }
                _ => {}
            }
        }
    }
    pad_v
}

fn lower_zstack_call(
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    if !view_mods.parent_is_hstack
        && !view_mods
            .inner
            .styles
            .iter()
            .any(|(k, _)| k == "width" || k == "flex" || k == "position")
        && trailing_closure.is_some_and(|tc| stmts_have_full_width_child(&tc.body, ctx))
    {
        view_mods.inner.styles.push(("width".to_string(), "'100%'".to_string()));
    }
    if let Some(al) = find_arg(args, "alignment", Some(0)) {
        if let Some((h_al, v_al)) = lower_2d_alignment(al) {
            view_mods.inner.styles.push(("justifyContent".to_string(), h_al.to_string()));
            view_mods.inner.styles.push(("alignItems".to_string(), v_al.to_string()));
        }
    } else {
        if !view_mods.inner.styles.iter().any(|(k, _)| k == "justifyContent") {
            view_mods.inner.styles.push(("justifyContent".to_string(), "'center'".to_string()));
        }
        if !view_mods.inner.styles.iter().any(|(k, _)| k == "alignItems") {
            view_mods.inner.styles.push(("alignItems".to_string(), "'center'".to_string()));
        }
    }
    let Some(tc) = trailing_closure else {
        let open = format_opening_tag("ZStack", &view_mods.inner, true);
        return wrap_with_outer_layers(
            vec![format!("{pad}{open}")],
            &view_mods.outer_wrappers,
            ctx,
            hooks,
            indent,
        );
    };
    let mut child_ctx = ctx.clone();
    child_ctx.parent_is_zstack = true;
    let pad_v = extract_vertical_padding_sum(&view_mods.inner.styles);
    if let Some(fixed_h) = extract_numeric_style(&view_mods.inner.styles, "height") {
        child_ctx.container_height = Some((fixed_h - pad_v).max(1.0));
    } else if let Some(ch) = child_ctx.container_height {
        if pad_v > 0.0 {
            child_ctx.container_height = Some((ch - pad_v).max(1.0));
        }
    }
    let mut lines = Vec::new();
    let open = format_opening_tag("ZStack", &view_mods.inner, false);
    lines.push(format!("{pad}{open}"));
    lines.extend(lower_stmt_list_to_jsx_with_parent(
        &tc.body,
        false,
        &child_ctx,
        hooks,
        indent + 2,
    ));
    lines.push(format!("{pad}</ZStack>"));
    wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent)
}

fn lower_box_like_call(
    fn_name: &str,
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    // Aether JSX has no `<Card>` / `<Avatar>` element (those names are A2UI-only), so every
    // box-like view lowers to `<Box>`, as `compilers/compose` does for Compose `Card` and
    // `Surface`. `Card` and `GroupBox` keep their surface look through design tokens.
    let tag = "Box";
    if matches!(fn_name, "Card" | "GroupBox") {
        let has = |k: &str| view_mods.inner.styles.iter().any(|(sk, _)| sk == k);
        let mut surface = Vec::new();
        if !has("backgroundColor") && !has("background") {
            surface.push(("backgroundColor".to_string(), "'var(--color-surface)'".to_string()));
        }
        if !has("borderRadius") {
            surface.push(("borderRadius".to_string(), "12".to_string()));
        }
        if !has("padding") && !has("paddingTop") && !has("paddingInlineStart") {
            surface.push(("padding".to_string(), "16".to_string()));
        }
        surface.append(&mut view_mods.inner.styles);
        view_mods.inner.styles = surface;
    }
    for arg in args {
        if let Some(lbl) = arg.label.as_deref() {
            match lbl {
                "id" => view_mods
                    .inner
                    .attrs
                    .push(("id".to_string(), format_jsx_attr_val(&arg.value, ctx))),
                _ => {}
            }
        }
    }

    let mut child_ctx = ctx.clone();
    if let Some(fixed_h) = extract_numeric_style(&view_mods.inner.styles, "height") {
        child_ctx.tight_container_height = Some(fixed_h);
    }

    let Some(tc) = trailing_closure else {
        let open = format_opening_tag(tag, &view_mods.inner, true);
        return wrap_with_outer_layers(
            vec![format!("{pad}{open}")],
            &view_mods.outer_wrappers,
            ctx,
            hooks,
            indent,
        );
    };

    let mut lines = Vec::new();
    let open = format_opening_tag(tag, &view_mods.inner, false);
    lines.push(format!("{pad}{open}"));
    if fn_name == "GroupBox" {
        // `GroupBox("Title") { ... }` or `GroupBox(label: Text("Title")) { ... }`.
        let lbl_e = args
            .iter()
            .find(|a| a.label.is_none() || a.label.as_deref() == Some("label"))
            .map(|a| &a.value);
        if let Some(lbl_e) = lbl_e {
            let lbl_text = match lbl_e {
                Expr::Call { callee, args: t_args, .. } if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Text" || n == "Label") => {
                    t_args.first().map(|a| &a.value).unwrap_or(lbl_e)
                }
                other => other,
            };
            let txt = format_inline_text_expr(lbl_text, ctx);
            lines.push(format!(
                "{pad}  <span style={{{{fontWeight: '600', fontSize: 14}}}}>{txt}</span>"
            ));
        }
    }
    lines.extend(lower_stmt_list_to_jsx_with_parent(
        &tc.body,
        false,
        &child_ctx,
        hooks,
        indent + 2,
    ));
    lines.push(format!("{pad}</{tag}>"));
    wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent)
}

/// Shapes and colors take all the space offered, so `.frame(maxHeight: 1)` makes one
/// `min(offered, 1)` tall: in practice the max. A finite numeric `maxWidth` / `maxHeight`
/// without an explicit size on that axis becomes the size, rather than a `'100%'` of a
/// container that may itself be content-sized (and collapse the shape to zero).
pub(crate) fn clamp_greedy_view_to_finite_max(styles: &mut Vec<(String, String)>) {
    for (size, max) in [("width", "maxWidth"), ("height", "maxHeight")] {
        if styles.iter().any(|(k, _)| k == size) {
            continue;
        }
        let finite = styles
            .iter()
            .find(|(k, _)| k == max)
            .and_then(|(_, v)| v.parse::<f64>().ok())
            .filter(|n| n.is_finite());
        if let Some(n) = finite {
            styles.push((size.to_string(), n.to_string()));
        }
    }
}

fn lower_shape_view_call(
    fn_name: &str,
    base_expr: &Expr,
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    clamp_greedy_view_to_finite_max(&mut view_mods.inner.styles);
    if !view_mods.inner.styles.iter().any(|(k, _)| k == "width") {
        view_mods.inner.styles.push(("width".to_string(), "'100%'".to_string()));
    }
    if !view_mods.inner.styles.iter().any(|(k, _)| k == "height") {
        if view_mods.parent_is_hstack
            && extract_numeric_style(&view_mods.inner.styles, "width").is_some()
        {
            if let Some(outer_box) = view_mods.outer_wrappers.iter_mut().find_map(|w| match w {
                crate::lower::modifiers::OuterWrapper::Box(m) => Some(m),
                _ => None,
            }) {
                outer_box.styles.push(("alignSelf".to_string(), "'stretch'".to_string()));
                outer_box.styles.push(("display".to_string(), "'flex'".to_string()));
                outer_box.styles.push(("flexDirection".to_string(), "'column'".to_string()));
                view_mods.inner.styles.push(("flex".to_string(), "1".to_string()));
            } else {
                view_mods.inner.styles.push(("alignSelf".to_string(), "'stretch'".to_string()));
            }
        } else {
            view_mods.inner.styles.push(("height".to_string(), "'100%'".to_string()));
        }
    }
    if fn_name == "Ellipse" {
        view_mods.inner.styles.push(("borderRadius".to_string(), "'50%'".to_string()));
    } else {
        apply_shape_expr_radius(base_expr, ctx, &mut view_mods.inner.styles);
    }
    // A shape's foreground style is its fill: `RoundedRectangle(...).foregroundColor(.orange)`
    // paints the shape, so `color` (which a `<Box>` ignores) becomes `backgroundColor`.
    let has_bg =
        view_mods.inner.styles.iter().any(|(k, _)| k == "backgroundColor" || k == "background");
    if !has_bg {
        for (k, _) in view_mods.inner.styles.iter_mut() {
            if k == "color" {
                *k = "backgroundColor".to_string();
            }
        }
    }
    let open = format_opening_tag("Box", &view_mods.inner, true);
    wrap_with_outer_layers(
        vec![format!("{pad}{open}")],
        &view_mods.outer_wrappers,
        ctx,
        hooks,
        indent,
    )
}

fn lower_color_or_gradient_view_call(
    base_expr: &Expr,
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    clamp_greedy_view_to_finite_max(&mut view_mods.inner.styles);
    if !view_mods.inner.styles.iter().any(|(k, _)| k == "width") {
        view_mods.inner.styles.push(("width".to_string(), "'100%'".to_string()));
    }
    if !view_mods.inner.styles.iter().any(|(k, _)| k == "height") {
        view_mods.inner.styles.push(("height".to_string(), "'100%'".to_string()));
    }
    if let Some(grad) = try_lower_gradient_expr(base_expr, ctx) {
        view_mods.inner.styles.push(("backgroundImage".to_string(), quote_js_string(&grad)));
    } else {
        view_mods
            .inner
            .styles
            .push(("backgroundColor".to_string(), lower_color_style_val(base_expr, ctx)));
    }
    let open = format_opening_tag("Box", &view_mods.inner, true);
    wrap_with_outer_layers(
        vec![format!("{pad}{open}")],
        &view_mods.outer_wrappers,
        ctx,
        hooks,
        indent,
    )
}

fn stmts_contain_vector_or_shape(stmts: &[Stmt], ctx: &ExprLowerContext) -> bool {
    stmts.iter().any(|s| match s {
        Stmt::Expr(e) | Stmt::Return { value: Some(e), .. } => {
            let (base, _) = crate::lower::modifiers::split_view_and_modifiers(e);
            if let Expr::Call { callee, trailing_closure, .. } = base {
                if let Expr::Ident(n, _) = callee.as_ref() {
                    if n == "Path" || n == "Canvas" || ctx.shape_structs.contains_key(n) {
                        return true;
                    }
                }
                if let Some(tc) = trailing_closure {
                    if stmts_contain_vector_or_shape(&tc.body, ctx) {
                        return true;
                    }
                }
            }
            false
        }
        Stmt::If { then_branch, else_branch, .. } => {
            stmts_contain_vector_or_shape(then_branch, ctx)
                || stmts_contain_vector_or_shape(else_branch, ctx)
        }
        _ => false,
    })
}

fn lower_geometry_reader_call(
    trailing_closure: Option<&ClosureExpr>,
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let Some(tc) = trailing_closure else {
        return Vec::new();
    };
    let pad = " ".repeat(indent);
    let mut geo_ctx = ctx.clone();
    let geo_param = tc
        .params
        .first()
        .and_then(|p| match p {
            ClosureParam::Single { name, .. } => Some(name.clone()),
            _ => None,
        })
        .unwrap_or_else(|| "geo".to_string());
    let has_vector = stmts_contain_vector_or_shape(&tc.body, ctx);
    if has_vector {
        let w = extract_numeric_style(&view_mods.inner.styles, "width").unwrap_or(200.0);
        let h = extract_numeric_style(&view_mods.inner.styles, "height").unwrap_or(100.0);
        let w_str = crate::expr::format_float(w);
        let h_str = crate::expr::format_float(h);
        geo_ctx
            .aliases
            .insert(format!("{geo_param}.size"), format!("{{width: {w_str}, height: {h_str}}}"));
        geo_ctx.aliases.insert(format!("{geo_param}.size.width"), w_str);
        geo_ctx.aliases.insert(format!("{geo_param}.size.height"), h_str);
    } else {
        geo_ctx.aliases.insert(
            format!("{geo_param}.size"),
            "{width: __ae_viewportWidth, height: __ae_viewportHeight}".to_string(),
        );
        geo_ctx.aliases.insert(format!("{geo_param}.size.width"), "__ae_viewportWidth".to_string());
        geo_ctx
            .aliases
            .insert(format!("{geo_param}.size.height"), "__ae_viewportHeight".to_string());
    }

    if !view_mods.inner.styles.iter().any(|(k, _)| k == "width") {
        view_mods.inner.styles.push(("width".to_string(), "'100%'".to_string()));
    }
    // A `GeometryReader` takes all the space it is offered on both axes: the rest of a VStack's
    // height (`flex: 1`), or an HStack's full height.
    if !view_mods
        .inner
        .styles
        .iter()
        .any(|(k, _)| matches!(k.as_str(), "height" | "flex" | "maxHeight"))
    {
        if view_mods.parent_is_hstack {
            view_mods.inner.styles.push(("alignSelf".to_string(), "'stretch'".to_string()));
        } else {
            // No `minHeight: 0`: a reader in a content-sized column (a ScrollView) keeps at
            // least its content's height instead of collapsing.
            view_mods.inner.styles.push(("flex".to_string(), "1".to_string()));
        }
    }
    let view_stmt_count = tc
        .body
        .iter()
        .filter(|s| matches!(s, Stmt::Expr(_) | Stmt::If { .. } | Stmt::Switch { .. }))
        .count();
    let tag = if has_vector && view_stmt_count > 1 { "ZStack" } else { "Box" };
    let open = format_opening_tag(tag, &view_mods.inner, false);
    let mut lines = Vec::new();
    lines.push(format!("{pad}{open}"));
    lines.extend(lower_stmt_list_to_jsx_with_parent(&tc.body, false, &geo_ctx, hooks, indent + 2));
    lines.push(format!("{pad}</{tag}>"));
    wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent)
}

fn lower_navigation_stack_call(
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let Some(tc) = trailing_closure else {
        return Vec::new();
    };
    let pad = " ".repeat(indent);

    let mut dest_closures = view_mods.navigation_destinations.clone();
    dest_closures.extend(find_nested_navigation_destinations(&tc.body));
    let path_arg = find_arg(args, "path", Some(0));

    // When `NavigationStack(path: $path)` or `.navigationDestination(...)` is present, lower to
    // Aether's declarative in-page `<Router>` + `<Route>` stack!
    if path_arg.is_some() || !dest_closures.is_empty() {
        let initial_path = path_arg
            .and_then(|pa| match pa {
                Expr::Binding { target, .. } => Some(target.as_ref()),
                other => Some(other),
            })
            .and_then(|t| match t {
                Expr::Ident(v, _) => hooks.nav_path_vars.get(v).cloned(),
                _ => None,
            })
            .unwrap_or_else(|| "/home".to_string());

        let router_title = view_mods
            .navigation_title
            .as_ref()
            .and_then(|e| match e {
                Expr::StringLit(s, _) => Some(s.clone()),
                _ => None,
            })
            .or_else(|| ctx.screen_title.clone());

        let mut lines = Vec::new();
        let router_title_attr =
            router_title.as_deref().map(|t| format!(" title=\"{t}\"")).unwrap_or_default();
        lines.push(format!(
            "{pad}<Router initialPath=\"{initial_path}\" historyMode=\"browser\" width=\"100%\" height=\"100%\"{router_title_attr}>"
        ));

        let home_title = find_nested_navigation_title(&tc.body)
            .and_then(|e| match e {
                Expr::StringLit(s, _) => Some(s),
                _ => None,
            })
            .or_else(|| ctx.screen_title.as_ref().map(|t| format!("{t} home")));
        let home_title_attr =
            home_title.as_deref().map(|t| format!(" title=\"{t}\"")).unwrap_or_default();
        lines.push(format!("{pad}  <Route path=\"{initial_path}\"{home_title_attr}>"));
        lines.extend(lower_stmt_list_to_jsx_with_parent(&tc.body, false, ctx, hooks, indent + 4));
        lines.push(format!("{pad}  </Route>"));

        for dest_tc in &dest_closures {
            for stmt in &dest_tc.body {
                if let Stmt::Switch { cases, .. } = stmt {
                    for c in cases {
                        if c.is_default {
                            continue;
                        }
                        for (pat, _) in &c.items {
                            if let crate::ast::SwitchPattern::Expr(Expr::StringLit(route_path, _)) =
                                pat
                            {
                                let route_title =
                                    find_nested_navigation_title(&c.body).and_then(|e| match e {
                                        Expr::StringLit(s, _) => Some(s),
                                        _ => None,
                                    });
                                let route_title_attr = route_title
                                    .as_deref()
                                    .map(|t| format!(" title=\"{t}\""))
                                    .unwrap_or_default();
                                lines.push(format!(
                                    "{pad}  <Route path=\"{route_path}\"{route_title_attr}>"
                                ));
                                lines.extend(lower_stmt_list_to_jsx_with_parent(
                                    &c.body,
                                    false,
                                    ctx,
                                    hooks,
                                    indent + 4,
                                ));
                                lines.push(format!("{pad}  </Route>"));
                            }
                        }
                    }
                }
            }
        }

        lines.push(format!("{pad}</Router>"));
        return wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent);
    }

    if !view_mods.inner.styles.iter().any(|(k, _)| k == "width") {
        view_mods.inner.styles.push(("width".to_string(), "'100%'".to_string()));
    }
    // A large title over the stack's scroll view collapses with it (§13).
    if let Some(header) =
        crate::lower::collapsing_header::lower_large_title(&tc.body, ctx, hooks, indent + 2)
    {
        let open = format_opening_tag("VStack", &view_mods.inner, false);
        let mut lines = vec![format!("{pad}{open}")];
        lines.extend(header);
        lines.push(format!("{pad}</VStack>"));
        return wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent);
    }
    let nav_title = find_nested_navigation_title(&tc.body).or(view_mods.navigation_title.clone());
    let open = format_opening_tag("VStack", &view_mods.inner, false);
    let mut lines = Vec::new();
    lines.push(format!("{pad}{open}"));
    if let Some(title_expr) = nav_title {
        let title_txt = format_inline_text_expr(&title_expr, ctx);
        lines.push(format!(
            "{pad}  <h1 style={{{{margin: 0, fontSize: 24, fontWeight: '700'}}}}>{title_txt}</h1>"
        ));
    }
    lines.extend(lower_stmt_list_to_jsx_with_parent(&tc.body, false, ctx, hooks, indent + 2));
    lines.push(format!("{pad}</VStack>"));
    wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent)
}

fn find_nested_navigation_destinations(stmts: &[Stmt]) -> Vec<ClosureExpr> {
    let mut out = Vec::new();
    for s in stmts {
        if let Stmt::Expr(e) = s {
            let (_, steps) = crate::lower::modifiers::split_view_and_modifiers(e);
            for st in steps {
                if st.name == "navigationDestination" {
                    if let Some(tc) = st.trailing_closure.or_else(|| {
                        find_arg(st.args, "destination", None).and_then(|a| match a {
                            Expr::Closure(c) => Some(c),
                            _ => None,
                        })
                    }) {
                        out.push(tc.clone());
                    }
                }
            }
        }
    }
    out
}

fn find_nested_navigation_title(stmts: &[Stmt]) -> Option<Expr> {
    for s in stmts {
        if let Stmt::Expr(e) = s {
            let (_, steps) = crate::lower::modifiers::split_view_and_modifiers(e);
            for st in steps {
                if st.name == "navigationTitle" {
                    if let Some(arg) = st.args.first() {
                        return Some(arg.value.clone());
                    }
                }
            }
        }
    }
    None
}

fn lower_navigation_link_call(
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    additional_trailing_closures: &[(String, ClosureExpr)],
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let href_expr = find_arg(args, "value", None)
        .or_else(|| find_arg(args, "destination", None))
        .or_else(|| args.get(1).map(|a| &a.value));
    if let Some(href) = href_expr {
        view_mods.inner.attrs.push(("href".to_string(), format_jsx_attr_val(href, ctx)));
    }
    let label_cl = additional_trailing_closures
        .iter()
        .find(|(l, _)| l == "label")
        .map(|(_, c)| c)
        .or(trailing_closure);
    if let Some(lc) = label_cl {
        let mut lines = Vec::new();
        let open = format_opening_tag("a", &view_mods.inner, false);
        lines.push(format!("{pad}{open}"));
        lines.extend(lower_stmt_list_to_jsx_with_parent(&lc.body, false, ctx, hooks, indent + 2));
        lines.push(format!("{pad}</a>"));
        return wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent);
    }
    if let Some(title_e) = args.first().filter(|a| a.label.is_none()).map(|a| &a.value) {
        let txt = format_inline_text_expr(title_e, ctx);
        let open = format_opening_tag("a", &view_mods.inner, false);
        return wrap_with_outer_layers(
            vec![format!("{pad}{open}{txt}</a>")],
            &view_mods.outer_wrappers,
            ctx,
            hooks,
            indent,
        );
    }
    Vec::new()
}

fn lower_scroll_view_call(
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let is_horiz = args.first().is_some_and(|a| match &a.value {
        Expr::LeadingDot { name, .. } | Expr::Member { name, .. } => name == "horizontal",
        _ => false,
    });
    view_mods.inner.styles.push((
        "flexDirection".to_string(),
        if is_horiz { "'row'".to_string() } else { "'column'".to_string() },
    ));
    if !is_horiz {
        if !view_mods.inner.styles.iter().any(|(k, _)| k == "width" || k == "maxWidth") {
            view_mods.inner.styles.push(("width".to_string(), "'100%'".to_string()));
        }
        if !view_mods
            .inner
            .styles
            .iter()
            .any(|(k, _)| k == "height" || k == "maxHeight" || k == "flex")
        {
            view_mods.inner.styles.push(("flex".to_string(), "1".to_string()));
        }
    }
    let Some(tc) = trailing_closure else {
        let open = format_opening_tag("ScrollView", &view_mods.inner, true);
        return wrap_with_outer_layers(
            vec![format!("{pad}{open}")],
            &view_mods.outer_wrappers,
            ctx,
            hooks,
            indent,
        );
    };
    let mut lines = Vec::new();
    let open = format_opening_tag("ScrollView", &view_mods.inner, false);
    lines.push(format!("{pad}{open}"));
    lines.extend(lower_stmt_list_to_jsx_with_parent(&tc.body, is_horiz, ctx, hooks, indent + 2));
    lines.push(format!("{pad}</ScrollView>"));
    wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent)
}

fn lower_list_or_form_call(
    fn_name: &str,
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let tag = if fn_name == "Form" { "form" } else { "VStack" };
    if tag == "VStack" {
        if !view_mods.inner.styles.iter().any(|(k, _)| k == "width") {
            view_mods.inner.styles.push(("width".to_string(), "'100%'".to_string()));
        }
        if !view_mods.inner.styles.iter().any(|(k, _)| k == "gap") {
            view_mods.inner.styles.push(("gap".to_string(), "8".to_string()));
        }
    }

    // Data-driven `List(items, id: \.id) { item in ... }`!
    // An unlabeled data argument (`List(items) { Text($0) }`) makes it data-driven even when the
    // row closure uses `$0` shorthand instead of a named parameter.
    if fn_name == "List" && args.iter().any(|a| a.label.is_none()) {
        if let Some(tc) = trailing_closure {
            let mut lines = Vec::new();
            let open = format_opening_tag("VStack", &view_mods.inner, false);
            lines.push(format!("{pad}{open}"));
            lines.extend(lower_foreach_call(args, Some(tc), false, ctx, hooks, indent + 2));
            lines.push(format!("{pad}</VStack>"));
            return wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent);
        }
    }

    let Some(tc) = trailing_closure else {
        let open = format_opening_tag(tag, &view_mods.inner, true);
        return wrap_with_outer_layers(
            vec![format!("{pad}{open}")],
            &view_mods.outer_wrappers,
            ctx,
            hooks,
            indent,
        );
    };
    let mut lines = Vec::new();
    let open = format_opening_tag(tag, &view_mods.inner, false);
    lines.push(format!("{pad}{open}"));
    lines.extend(lower_stmt_list_to_jsx_with_parent(&tc.body, false, ctx, hooks, indent + 2));
    lines.push(format!("{pad}</{tag}>"));
    wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent)
}

fn lower_section_call(
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    additional_trailing_closures: &[(String, ClosureExpr)],
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    if !view_mods.inner.styles.iter().any(|(k, _)| k == "gap") {
        view_mods.inner.styles.push(("gap".to_string(), "8".to_string()));
    }
    if !view_mods.inner.styles.iter().any(|(k, _)| k == "width") {
        view_mods.inner.styles.push(("width".to_string(), "'100%'".to_string()));
    }
    let open = format_opening_tag("VStack", &view_mods.inner, false);
    let mut lines = Vec::new();
    lines.push(format!("{pad}{open}"));
    let section_caption = |e: &Expr, ctx: &ExprLowerContext, lines: &mut Vec<String>| {
        // A plain `Text("Account")` header gets the same caption styling as `Section("Account")`.
        let caption_src = match e {
            Expr::Call { callee, args, trailing_closure: None, .. }
                if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Text")
                    && args.len() == 1
                    && args[0].label.is_none() =>
            {
                Some(&args[0].value)
            }
            Expr::StringLit(..) | Expr::StringTemplate(..) | Expr::Ident(..) => Some(e),
            _ => None,
        };
        if let Some(src) = caption_src {
            let txt = format_inline_text_expr(src, ctx);
            lines.push(format!(
                "{pad}  <span style={{{{fontSize: 12, fontWeight: '600', color: 'var(--color-text-muted)', textTransform: 'uppercase'}}}}>{txt}</span>"
            ));
        } else {
            lines.extend(lower_view_expr_to_jsx(e, false, ctx, hooks, indent + 2));
        }
    };
    if let Some(hdr_e) = args.first().filter(|a| a.label.is_none()).map(|a| &a.value) {
        section_caption(hdr_e, ctx, &mut lines);
    } else if let Some(hdr_e) = find_arg(args, "header", None) {
        // `Section(header: Text("Account")) { ... }`
        section_caption(hdr_e, ctx, &mut lines);
    } else if let Some((_, hdr_cl)) =
        additional_trailing_closures.iter().find(|(l, _)| l == "header")
    {
        lines.extend(lower_stmt_list_to_jsx_with_parent(
            &hdr_cl.body,
            false,
            ctx,
            hooks,
            indent + 2,
        ));
    }
    if let Some(tc) = trailing_closure {
        lines.extend(lower_stmt_list_to_jsx_with_parent(&tc.body, false, ctx, hooks, indent + 2));
    } else if let Some(Expr::Closure(content)) = find_arg(args, "content", None) {
        lines.extend(lower_stmt_list_to_jsx_with_parent(
            &content.body,
            false,
            ctx,
            hooks,
            indent + 2,
        ));
    }
    // `Section { ... } footer: { Text("...") }` or `Section(footer: Text("..."))`
    if let Some((_, ftr_cl)) = additional_trailing_closures.iter().find(|(l, _)| l == "footer") {
        lines.extend(lower_stmt_list_to_jsx_with_parent(
            &ftr_cl.body,
            false,
            ctx,
            hooks,
            indent + 2,
        ));
    } else if let Some(ftr_e) = find_arg(args, "footer", None) {
        lines.extend(lower_view_expr_to_jsx(ftr_e, false, ctx, hooks, indent + 2));
    }
    lines.push(format!("{pad}</VStack>"));
    wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent)
}

fn lower_spacer_call(
    args: &[CallArg],
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let has_explicit_size = view_mods
        .inner
        .styles
        .iter()
        .any(|(k, _)| matches!(k.as_str(), "width" | "height" | "maxWidth" | "maxHeight"));
    if !has_explicit_size {
        view_mods.inner.styles.push(("flex".to_string(), "1".to_string()));
    } else if !view_mods.inner.styles.iter().any(|(k, _)| k == "flexShrink") {
        view_mods.inner.styles.push(("flexShrink".to_string(), "0".to_string()));
    }
    if let Some(min_len) = find_arg(args, "minLength", Some(0)) {
        let v = lower_dimension_style_val(min_len, ctx);
        view_mods.inner.styles.push(("minWidth".to_string(), v.clone()));
        view_mods.inner.styles.push(("minHeight".to_string(), v));
    }
    let open = format_opening_tag("Box", &view_mods.inner, true);
    wrap_with_outer_layers(
        vec![format!("{pad}{open}")],
        &view_mods.outer_wrappers,
        ctx,
        hooks,
        indent,
    )
}

fn lower_divider_call(
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    for (k, _) in view_mods.inner.styles.iter_mut() {
        match k.as_str() {
            "padding" => *k = "margin".to_string(),
            "paddingTop" | "paddingBlockStart" => *k = "marginTop".to_string(),
            "paddingBottom" | "paddingBlockEnd" => *k = "marginBottom".to_string(),
            "paddingLeft" | "paddingInlineStart" => *k = "marginLeft".to_string(),
            "paddingRight" | "paddingInlineEnd" => *k = "marginRight".to_string(),
            _ => {}
        }
    }
    if view_mods.parent_is_hstack {
        if !view_mods.inner.styles.iter().any(|(k, _)| k == "width") {
            view_mods.inner.styles.push(("width".to_string(), "1".to_string()));
        }
        if !view_mods.inner.styles.iter().any(|(k, _)| k == "height") {
            if let Some(outer_box) = view_mods.outer_wrappers.iter_mut().find_map(|w| match w {
                crate::lower::modifiers::OuterWrapper::Box(m) => Some(m),
                _ => None,
            }) {
                outer_box.styles.push(("alignSelf".to_string(), "'stretch'".to_string()));
                outer_box.styles.push(("display".to_string(), "'flex'".to_string()));
                outer_box.styles.push(("flexDirection".to_string(), "'column'".to_string()));
                view_mods.inner.styles.push(("flex".to_string(), "1".to_string()));
            } else {
                view_mods.inner.styles.push(("alignSelf".to_string(), "'stretch'".to_string()));
            }
        }
        if !view_mods.inner.styles.iter().any(|(k, _)| k == "backgroundColor" || k == "background")
        {
            view_mods
                .inner
                .styles
                .push(("backgroundColor".to_string(), "'var(--color-border)'".to_string()));
        }
    } else {
        if !view_mods.inner.styles.iter().any(|(k, _)| k == "width") {
            view_mods.inner.styles.push(("width".to_string(), "'100%'".to_string()));
        }
        if !view_mods.inner.styles.iter().any(|(k, _)| k == "height") {
            view_mods.inner.styles.push(("height".to_string(), "1".to_string()));
        }
    }
    // A `Divider` keeps its thickness when its stack overflows, as SwiftUI never compresses it.
    if !view_mods.inner.styles.iter().any(|(k, _)| k == "flexShrink" || k == "flex") {
        view_mods.inner.styles.push(("flexShrink".to_string(), "0".to_string()));
    }
    // A SwiftUI `Divider` is a hairline with no space around it; `hr`'s base rule adds a
    // 16px vertical margin, so reset it unless the author set one (`.padding`).
    if !view_mods.inner.styles.iter().any(|(k, _)| k.starts_with("margin")) {
        view_mods.inner.styles.push(("margin".to_string(), "0".to_string()));
    }
    let open = format_opening_tag("hr", &view_mods.inner, true);
    wrap_with_outer_layers(
        vec![format!("{pad}{open}")],
        &view_mods.outer_wrappers,
        ctx,
        hooks,
        indent,
    )
}

fn lower_text_call(
    args: &[CallArg],
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let tag = view_mods.inner.semantic_tag.as_deref().unwrap_or("span").to_string();

    // SwiftUI `Text` breaks lines at `\n`; HTML collapses them unless told to keep them.
    if args.first().is_some_and(|a| matches!(&a.value, Expr::StringLit(s, _) if s.contains('\n')))
        && !view_mods.inner.styles.iter().any(|(k, _)| k == "whiteSpace")
    {
        view_mods.inner.styles.push(("whiteSpace".to_string(), "'pre-line'".to_string()));
    }
    // Clamp `lineHeight` when inside a tight container height (`AE6104` calibration)
    let has_lh = view_mods.inner.styles.iter().any(|(k, _)| k == "lineHeight");
    let has_own_h = view_mods.inner.styles.iter().any(|(k, _)| k == "height");
    if !has_lh {
        let font_size = extract_numeric_style(&view_mods.inner.styles, "fontSize").unwrap_or(16.0);
        if has_own_h {
            if let Some(own_h) = extract_numeric_style(&view_mods.inner.styles, "height") {
                if own_h > 0.0 && own_h >= font_size * 0.65 && own_h < font_size * 1.25 {
                    view_mods.inner.styles.push(("lineHeight".to_string(), format_float(own_h)));
                }
            } else if let Some((_, h_expr)) =
                view_mods.inner.styles.iter().find(|(k, _)| k == "height").cloned()
            {
                if !h_expr.contains('%') {
                    view_mods.inner.styles.push(("lineHeight".to_string(), h_expr));
                }
            }
        } else if let Some(tight_h) = ctx.tight_container_height {
            if tight_h > 0.0 && tight_h >= font_size * 0.65 && tight_h < font_size * 1.25 {
                view_mods.inner.styles.push(("lineHeight".to_string(), format_float(tight_h)));
            }
        } else if let Some(scale) = ctx.tight_line_height_scale {
            let lh = ((font_size * scale + 1e-9) * 100.0).floor() / 100.0;
            if lh > 0.0 {
                view_mods.inner.styles.push(("lineHeight".to_string(), format_float(lh)));
            }
        }
    }

    if matches!(tag.as_str(), "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "p")
        && !view_mods.inner.styles.iter().any(|(k, _)| k.starts_with("margin"))
    {
        view_mods.inner.styles.push(("margin".to_string(), "0".to_string()));
    }

    // SwiftUI's `.frame(width:height:)` defaults to `alignment: .center`: when both axes
    // are sized on a `Text` without an explicit alignment (e.g. a 40x40 icon box or badge),
    // center the glyph inside the frame rather than pinning it to the top-left corner.
    if let Some(frame) = view_mods.inner_frame {
        if frame.alignment.is_none() && frame.sized_w && frame.sized_h {
            let styles = &mut view_mods.inner.styles;
            if !styles.iter().any(|(k, _)| k == "display") {
                styles.push(("display".to_string(), "'flex'".to_string()));
            }
            if !styles.iter().any(|(k, _)| k == "justifyContent") {
                styles.push(("justifyContent".to_string(), "'center'".to_string()));
            }
            if !styles.iter().any(|(k, _)| k == "alignItems") {
                styles.push(("alignItems".to_string(), "'center'".to_string()));
            }
            if !styles.iter().any(|(k, _)| k == "textAlign") {
                styles.push(("textAlign".to_string(), "'center'".to_string()));
            }
        }
    }

    let is_localized_table =
        args.iter().any(|a| matches!(a.label.as_deref(), Some("tableName" | "bundle" | "comment")));
    let content = if let Some(first) = args.first() {
        if is_localized_table {
            let key_js = ctx.lower_expr(&first.value);
            format!("{{t({key_js})}}")
        } else if let Some(style) = find_arg(args, "style", None) {
            // `Text(date, style: .time | .date | .relative | .timer | .offset)`
            let style_name = match style {
                Expr::LeadingDot { name, .. } | Expr::Member { name, .. } => name.as_str(),
                _ => "date",
            };
            let v = ctx.lower_expr(&first.value);
            match style_name {
                "relative" | "offset" | "timer" => format!("{{formatRelativeTime({v})}}"),
                "time" => format!("{{formatDateTime({v}, 'time')}}"),
                _ => format!("{{formatDateTime({v}, 'date')}}"),
            }
        } else if let Some(fmt) = find_arg(args, "format", None) {
            // `Text(price, format: .currency(code: "USD"))` / `.percent` / `.number`
            let span = first.value.span();
            let call = Expr::Call {
                callee: Box::new(Expr::Member {
                    target: Box::new(first.value.clone()),
                    optional_chain: false,
                    name: "formatted".to_string(),
                    span,
                }),
                type_args: Vec::new(),
                args: vec![CallArg { label: None, value: fmt.clone(), span }],
                trailing_closure: None,
                additional_trailing_closures: Vec::new(),
                span,
            };
            format!("{{{}}}", ctx.lower_expr(&call))
        } else {
            format_inline_text_expr(&first.value, ctx)
        }
    } else {
        String::new()
    };

    let open = format_opening_tag(&tag, &view_mods.inner, false);
    wrap_with_outer_layers(
        vec![format!("{pad}{open}{content}</{tag}>")],
        &view_mods.outer_wrappers,
        ctx,
        hooks,
        indent,
    )
}

fn lower_label_call(
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    additional_trailing_closures: &[(String, ClosureExpr)],
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    if !view_mods.inner.styles.iter().any(|(k, _)| k == "alignItems") {
        view_mods.inner.styles.push(("alignItems".to_string(), "'center'".to_string()));
    }
    if !view_mods.inner.styles.iter().any(|(k, _)| k == "gap") {
        view_mods.inner.styles.push(("gap".to_string(), "6".to_string()));
    }
    let open = format_opening_tag("HStack", &view_mods.inner, false);
    let mut lines = vec![format!("{pad}{open}")];

    if let (Some(title_cl), Some((_, icon_cl))) =
        (trailing_closure, additional_trailing_closures.iter().find(|(l, _)| l == "icon"))
    {
        lines.extend(lower_stmt_list_to_jsx_with_parent(
            &icon_cl.body,
            true,
            ctx,
            hooks,
            indent + 2,
        ));
        lines.extend(lower_stmt_list_to_jsx_with_parent(
            &title_cl.body,
            true,
            ctx,
            hooks,
            indent + 2,
        ));
    } else {
        if let Some(sys_img) = find_arg(args, "systemImage", None).or_else(|| {
            find_arg(args, "image", None).filter(|e| {
                expr_is_custom_icon(e, ctx)
                    || matches!(
                        ctx.resolve_expr(e),
                        Expr::StringLit(s, _)
                            if s.starts_with(aether_common::icons::MATERIAL_PREFIX)
                                || s.starts_with(aether_common::icons::APP_PREFIX)
                    )
            })
        }) {
            let icon_attr = lower_icon_name_attr(sys_img, ctx);
            let icon_sz = view_mods
                .inner
                .styles
                .iter()
                .find(|(k, _)| k == "fontSize")
                .and_then(|(_, v)| parse_icon_font_size(v))
                .or_else(|| {
                    view_mods.inner.classes.iter().find_map(|c| parse_icon_font_size_class(c))
                })
                .unwrap_or_else(|| "16".to_string());
            lines.push(format!("{pad}  <Icon name={icon_attr} size={{{icon_sz}}} />"));
        }
        if let Some(title_e) = args.first().map(|a| &a.value) {
            let txt = format_inline_text_expr(title_e, ctx);
            lines.push(format!("{pad}  <span>{txt}</span>"));
        }
    }

    lines.push(format!("{pad}</HStack>"));
    wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent)
}

fn find_first_id_in_stmts(stmts: &[Stmt]) -> Option<Expr> {
    for st in stmts {
        if let Stmt::Expr(e) = st {
            if let Some(id) = find_first_id_in_expr(e) {
                return Some(id);
            }
        }
    }
    None
}

fn find_first_id_in_expr(e: &Expr) -> Option<Expr> {
    let (base, steps) = crate::lower::modifiers::split_view_and_modifiers(e);
    for step in &steps {
        if step.name == "id" {
            if let Some(arg) = step.args.first() {
                return Some(arg.value.clone());
            }
        }
    }
    if let Expr::Call { trailing_closure: Some(tc), .. } = base {
        return find_first_id_in_stmts(&tc.body);
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn lower_labeled_content_call(
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    additional_trailing_closures: &[(String, ClosureExpr)],
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    if let Some((_, label_cl)) = additional_trailing_closures.iter().find(|(l, _)| l == "label") {
        if !view_mods.inner.styles.iter().any(|(k, _)| k == "width") {
            view_mods.inner.styles.push(("width".to_string(), "'100%'".to_string()));
        }
        if !view_mods.inner.styles.iter().any(|(k, _)| k == "gap") {
            view_mods.inner.styles.push(("gap".to_string(), "8".to_string()));
        }
        let target_id = trailing_closure.and_then(|tc| find_first_id_in_stmts(&tc.body));
        let labeled_stmts: Vec<Stmt> = label_cl
            .body
            .iter()
            .map(|st| match st {
                Stmt::Expr(e) => {
                    let span = e.span();
                    let mut m_args = vec![CallArg {
                        label: Some("role".to_string()),
                        value: Expr::LeadingDot { name: "label".to_string(), span },
                        span,
                    }];
                    if let Some(id_e) = &target_id {
                        m_args.push(CallArg {
                            label: Some("id".to_string()),
                            value: id_e.clone(),
                            span,
                        });
                    }
                    Stmt::Expr(Expr::Call {
                        callee: Box::new(Expr::Member {
                            target: Box::new(e.clone()),
                            optional_chain: false,
                            name: "accessibilityLabeledPair".to_string(),
                            span,
                        }),
                        type_args: Vec::new(),
                        args: m_args,
                        trailing_closure: None,
                        additional_trailing_closures: Vec::new(),
                        span,
                    })
                }
                other => other.clone(),
            })
            .collect();
        let open = format_opening_tag("VStack", &view_mods.inner, false);
        let mut lines = vec![format!("{pad}{open}")];
        lines.extend(lower_stmt_list_to_jsx_with_parent(
            &labeled_stmts,
            false,
            ctx,
            hooks,
            indent + 2,
        ));
        if let Some(tc) = trailing_closure {
            lines.extend(lower_stmt_list_to_jsx_with_parent(
                &tc.body,
                false,
                ctx,
                hooks,
                indent + 2,
            ));
        }
        lines.push(format!("{pad}</VStack>"));
        return wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent);
    }
    view_mods.inner.styles.push(("width".to_string(), "'100%'".to_string()));
    view_mods.inner.styles.push(("alignItems".to_string(), "'center'".to_string()));
    view_mods.inner.styles.push(("justifyContent".to_string(), "'space-between'".to_string()));
    let open = format_opening_tag("HStack", &view_mods.inner, false);
    let mut lines = vec![format!("{pad}{open}")];
    if let Some(lbl_e) = args.first().map(|a| &a.value) {
        let lbl_txt = format_inline_text_expr(lbl_e, ctx);
        lines.push(format!("{pad}  <span>{lbl_txt}</span>"));
    }
    if let Some(val_e) = find_arg(args, "value", Some(1)) {
        let val_txt = format_inline_text_expr(val_e, ctx);
        lines.push(format!(
            "{pad}  <span style={{{{color: 'var(--color-text-muted)'}}}}>{val_txt}</span>"
        ));
    } else if let Some(tc) = trailing_closure {
        lines.extend(lower_stmt_list_to_jsx_with_parent(&tc.body, true, ctx, hooks, indent + 2));
    }
    lines.push(format!("{pad}</HStack>"));
    wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent)
}

fn lower_link_call(
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    if let Some(dest) =
        find_arg(args, "destination", Some(1)).or_else(|| find_arg(args, "href", None))
    {
        view_mods.inner.attrs.push(("href".to_string(), format_jsx_attr_val(dest, ctx)));
    }
    if let Some(tc) = trailing_closure {
        let mut lines = Vec::new();
        let open = format_opening_tag("a", &view_mods.inner, false);
        lines.push(format!("{pad}{open}"));
        lines.extend(lower_stmt_list_to_jsx_with_parent(&tc.body, false, ctx, hooks, indent + 2));
        lines.push(format!("{pad}</a>"));
        return wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent);
    }
    let content = args.first().map(|a| format_inline_text_expr(&a.value, ctx)).unwrap_or_default();
    let open = format_opening_tag("a", &view_mods.inner, false);
    wrap_with_outer_layers(
        vec![format!("{pad}{open}{content}</a>")],
        &view_mods.outer_wrappers,
        ctx,
        hooks,
        indent,
    )
}

#[allow(clippy::too_many_arguments)]
fn lower_button_call(
    fn_name: &str,
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    additional_trailing_closures: &[(String, ClosureExpr)],
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let tag = match fn_name {
        "Badge" => "Badge",
        "Chip" => "Chip",
        _ => "Button",
    };

    // Map `.buttonStyle(.bordered)` / `.borderedProminent` / `.plain` + `role: .destructive`
    if let Some(role_e) = find_arg(args, "role", None) {
        if matches!(role_e, Expr::LeadingDot { name, .. } if name == "destructive") {
            view_mods.inner.attrs.push(("variant".to_string(), "\"destructive\"".to_string()));
        }
    } else if let Some(variant) = find_arg(args, "variant", None).and_then(|e| match e {
        Expr::LeadingDot { name, .. } => Some(name.clone()),
        _ => None,
    }) {
        // `Badge("New", variant: .outline)`.
        view_mods.inner.attrs.push(("variant".to_string(), format!("\"{variant}\"")));
    } else if let Some(bstyle) = &view_mods.button_style {
        if let Some(v) = button_style_variant(bstyle) {
            view_mods.inner.attrs.push(("variant".to_string(), format!("\"{v}\"")));
        }
    } else if let Some(Expr::Ternary { cond, then_expr, else_expr, .. }) =
        &view_mods.button_style_expr
    {
        let map_variant = |e: &Expr| match e {
            Expr::LeadingDot { name, .. } | Expr::Member { name, .. } => {
                format!("'{}'", button_style_variant(name).unwrap_or("primary"))
            }
            _ => "'primary'".to_string(),
        };
        let c_js = ctx.lower_expr(cond);
        let t_v = map_variant(then_expr);
        let e_v = map_variant(else_expr);
        view_mods.inner.attrs.push(("variant".to_string(), format!("{{{c_js} ? {t_v} : {e_v}}}")));
    }

    // Handle explicit `action:` or `onClick:` arg vs trailing action closure!
    let explicit_action_arg =
        find_arg(args, "action", None).or_else(|| find_arg(args, "onClick", None));
    let label_trailing =
        additional_trailing_closures.iter().find(|(l, _)| l == "label").map(|(_, c)| c);

    if let Some(act_expr) = explicit_action_arg {
        let handler = lower_action_handler(act_expr, "onClick", ctx, hooks);
        view_mods.inner.attrs.push(("onClick".to_string(), format!("{{{handler}}}")));
    } else if fn_name == "Button" {
        if let Some(tc) = trailing_closure {
            let handler = crate::lower::actions::lower_closure_action(tc, "onClick", ctx, hooks);
            view_mods.inner.attrs.push(("onClick".to_string(), format!("{{{handler}}}")));
        }
    }

    // Determine button label content:
    // Case 1: `Button { action } label: { ... }`
    if let Some(lbl_cl) = label_trailing {
        return lower_button_custom_label_closure(tag, lbl_cl, view_mods, ctx, hooks, indent);
    }

    // Case 2: `Button(action: { ... }) { ... }`
    if explicit_action_arg.is_some() {
        if let Some(tc) = trailing_closure {
            return lower_button_custom_label_closure(tag, tc, view_mods, ctx, hooks, indent);
        }
    }

    // Case 3: `Button("Save") { ... }` or `Badge("New")`
    let title_expr = find_arg(args, "title", Some(0)).or_else(|| find_arg(args, "text", None));
    let content = title_expr.map(|e| format_inline_text_expr(e, ctx)).unwrap_or_default();
    let open = format_opening_tag(tag, &view_mods.inner, false);
    wrap_with_outer_layers(
        vec![format!("{pad}{open}{content}</{tag}>")],
        &view_mods.outer_wrappers,
        ctx,
        hooks,
        indent,
    )
}

fn lower_button_custom_label_closure(
    tag: &str,
    lbl_cl: &ClosureExpr,
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    if let Some(inline_txt) = extract_single_unstyled_text_child(&lbl_cl.body, ctx) {
        let open = format_opening_tag(tag, &view_mods.inner, false);
        return wrap_with_outer_layers(
            vec![format!("{pad}{open}{inline_txt}</{tag}>")],
            &view_mods.outer_wrappers,
            ctx,
            hooks,
            indent,
        );
    }
    if tag == "Button" && lbl_cl.body.len() == 1 {
        if let Stmt::Expr(expr) | Stmt::Return { value: Some(expr), .. } = &lbl_cl.body[0] {
            let (base, steps) = crate::lower::modifiers::split_view_and_modifiers(expr);
            if let Expr::Call {
                callee,
                args: t_args,
                trailing_closure: None,
                additional_trailing_closures,
                ..
            } = base
            {
                if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Text")
                    && t_args.len() == 1
                    && t_args[0].label.is_none()
                    && additional_trailing_closures.is_empty()
                {
                    let mut t_mods = crate::lower::modifiers::lower_swiftui_modifiers(
                        &steps,
                        view_mods.parent_is_hstack,
                        ctx,
                        hooks,
                    );
                    if t_mods.outer_wrappers.is_empty() && t_mods.inner.semantic_tag.is_none() {
                        t_mods.inner.styles.retain(|(k, _)| k != "textAlign");
                        t_mods.inner.styles.extend(view_mods.inner.styles);
                        view_mods.inner.styles = t_mods.inner.styles;
                        view_mods.inner.classes.extend(t_mods.inner.classes);
                        view_mods.inner.dynamic_classes.extend(t_mods.inner.dynamic_classes);
                        view_mods.inner.attrs.extend(t_mods.inner.attrs);
                        if !view_mods.inner.attrs.iter().any(|(k, _)| k == "variant") {
                            view_mods
                                .inner
                                .attrs
                                .push(("variant".to_string(), "\"ghost\"".to_string()));
                        }
                        if !view_mods.inner.styles.iter().any(|(k, _)| k.starts_with("padding")) {
                            view_mods.inner.styles.push(("padding".to_string(), "0".to_string()));
                        } else {
                            let has_horiz_pad = view_mods.inner.styles.iter().any(|(k, _)| {
                                matches!(
                                    k.as_str(),
                                    "padding"
                                        | "paddingLeft"
                                        | "paddingRight"
                                        | "paddingInline"
                                        | "paddingInlineStart"
                                        | "paddingInlineEnd"
                                )
                            });
                            if !has_horiz_pad {
                                view_mods
                                    .inner
                                    .styles
                                    .push(("paddingLeft".to_string(), "0".to_string()));
                                view_mods
                                    .inner
                                    .styles
                                    .push(("paddingRight".to_string(), "0".to_string()));
                            }
                            let has_vert_pad = view_mods.inner.styles.iter().any(|(k, _)| {
                                matches!(
                                    k.as_str(),
                                    "padding"
                                        | "paddingTop"
                                        | "paddingBottom"
                                        | "paddingBlock"
                                        | "paddingBlockStart"
                                        | "paddingBlockEnd"
                                )
                            });
                            if !has_vert_pad {
                                view_mods
                                    .inner
                                    .styles
                                    .push(("paddingTop".to_string(), "0".to_string()));
                                view_mods
                                    .inner
                                    .styles
                                    .push(("paddingBottom".to_string(), "0".to_string()));
                            }
                        }
                        let inline_txt = format_inline_text_expr(&t_args[0].value, ctx);
                        let open = format_opening_tag(tag, &view_mods.inner, false);
                        return wrap_with_outer_layers(
                            vec![format!("{pad}{open}{inline_txt}</{tag}>")],
                            &view_mods.outer_wrappers,
                            ctx,
                            hooks,
                            indent,
                        );
                    }
                }
            }
        }
    }
    let container_tag = if tag == "Button" {
        view_mods.inner.attrs.retain(|(k, _)| k != "variant");
        if !view_mods.inner.attrs.iter().any(|(k, _)| k == "role") {
            view_mods.inner.attrs.push(("role".to_string(), "\"button\"".to_string()));
        }
        if !view_mods
            .inner
            .styles
            .iter()
            .any(|(k, _)| k == "width" || k == "flex" || k == "position")
            && stmts_have_full_width_child(&lbl_cl.body, ctx)
        {
            if view_mods.parent_is_hstack {
                view_mods.inner.styles.push(("flex".to_string(), "1".to_string()));
            } else {
                view_mods.inner.styles.push(("width".to_string(), "'100%'".to_string()));
            }
        }
        "Box"
    } else {
        tag
    };
    let mut lines = Vec::new();
    let open = format_opening_tag(container_tag, &view_mods.inner, false);
    lines.push(format!("{pad}{open}"));
    lines.extend(lower_stmt_list_to_jsx_with_parent(
        &lbl_cl.body,
        container_tag != "Box",
        ctx,
        hooks,
        indent + 2,
    ));
    lines.push(format!("{pad}</{container_tag}>"));
    wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent)
}

fn lower_text_input_call(
    fn_name: &str,
    args: &[CallArg],
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    // `TextField(_:text:axis: .vertical)` grows to several lines: a textarea, like `TextEditor`,
    // but keeping its placeholder.
    let multiline = fn_name == "TextEditor"
        || find_arg(args, "axis", None)
            .is_some_and(|e| matches!(e, Expr::LeadingDot { name, .. } if name == "vertical"));
    let tag = if multiline { "textarea" } else { "Input" };
    if fn_name == "SecureField" {
        view_mods.inner.attrs.push(("type".to_string(), "\"password\"".to_string()));
    }

    // Placeholder (`TextField("Search...", text: $query)` or `placeholder:`)
    if let Some(ph_expr) = find_arg(args, "placeholder", None)
        .or_else(|| find_arg(args, "prompt", None))
        .or_else(|| args.first().filter(|a| a.label.is_none()).map(|a| &a.value))
    {
        if fn_name != "TextEditor" {
            let ph_inner = match ph_expr {
                Expr::Call { callee, args: t_args, .. } if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Text") => {
                    t_args.first().map(|a| &a.value).unwrap_or(ph_expr)
                }
                other => other,
            };
            view_mods
                .inner
                .attrs
                .push(("placeholder".to_string(), format_jsx_attr_val(ph_inner, ctx)));
        }
    }

    if let Some(txt_arg) = find_arg(args, "text", None).or_else(|| find_arg(args, "value", None)) {
        let (read_js, write_opt) = extract_binding_read_and_write(txt_arg, ctx, hooks);
        view_mods.inner.attrs.push(("value".to_string(), format!("{{{read_js}}}")));
        if let Some(write_fn) = write_opt {
            let set_stmt = write_fn("e.target.value");
            view_mods
                .inner
                .attrs
                .push(("onChange".to_string(), format!("{{(e: any) => {set_stmt}}}")));
        }
    }

    if view_mods.outer_wrappers.is_empty()
        && !view_mods
            .inner
            .styles
            .iter()
            .any(|(k, _)| k.starts_with("background") || k.starts_with("border"))
        && view_mods.inner.styles.iter().any(|(k, _)| k.starts_with("padding"))
    {
        let mut outer_styles = Vec::new();
        let mut inner_styles = Vec::new();
        for (k, v) in view_mods.inner.styles.drain(..) {
            if k.starts_with("padding") {
                outer_styles.push((k, v));
            } else {
                inner_styles.push((k, v));
            }
        }
        if inner_styles.iter().any(|(k, v)| k == "width" && v == "'100%'") {
            outer_styles.push(("width".to_string(), "'100%'".to_string()));
        }
        view_mods.inner.styles = inner_styles;
        view_mods.outer_wrappers.push(crate::lower::modifiers::OuterWrapper::Box(
            crate::lower::modifiers::LoweredModifier { styles: outer_styles, ..Default::default() },
        ));
    }
    apply_swiftui_text_field_defaults(
        &mut view_mods.inner.styles,
        &mut view_mods.inner.classes,
        multiline,
    );
    // In SwiftUI, `TextField`, `SecureField`, and `TextEditor` are horizontally flexible views:
    // inside an `HStack` they take remaining horizontal space (`flex: 1, minWidth: 0`), and
    // inside a vertical container (whose default alignment is `.center` or `.leading`, not
    // `stretch`) they expand to fill the proposed width (`width: '100%'`) unless explicitly
    // constrained (`.frame(width:)`, `.fixedSize()`, `.position(...)`, etc.).
    let is_h_constrained = |styles: &[(String, String)]| {
        styles.iter().any(|(k, _)| {
            matches!(k.as_str(), "width" | "flexShrink" | "position")
                || (view_mods.parent_is_hstack && matches!(k.as_str(), "flex" | "flexGrow"))
        })
    };
    let constrained = is_h_constrained(&view_mods.inner.styles)
        || view_mods.outer_wrappers.iter().any(|w| match w {
            crate::lower::modifiers::OuterWrapper::Box(m) => is_h_constrained(&m.styles),
            _ => false,
        });
    if !constrained {
        if view_mods.parent_is_hstack {
            if let Some(crate::lower::modifiers::OuterWrapper::Box(outer)) =
                view_mods.outer_wrappers.last_mut()
            {
                view_mods.inner.styles.push(("width".to_string(), "'100%'".to_string()));
                outer.styles.push(("flex".to_string(), "1".to_string()));
                if !outer.styles.iter().any(|(k, _)| k == "minWidth") {
                    outer.styles.push(("minWidth".to_string(), "0".to_string()));
                }
            } else {
                view_mods.inner.styles.push(("flex".to_string(), "1".to_string()));
                if !view_mods.inner.styles.iter().any(|(k, _)| k == "minWidth") {
                    view_mods.inner.styles.push(("minWidth".to_string(), "0".to_string()));
                }
            }
        } else {
            view_mods.inner.styles.push(("width".to_string(), "'100%'".to_string()));
        }
    }

    let open = format_opening_tag(tag, &view_mods.inner, true);
    wrap_with_outer_layers(
        vec![format!("{pad}{open}")],
        &view_mods.outer_wrappers,
        ctx,
        hooks,
        indent,
    )
}

/// SwiftUI's own text-field metrics for whatever the author did not set. The default
/// (`.automatic` / `.plain` on iOS) has no bezel, background, or padding and is one line of
/// its font tall. `.textFieldStyle(.roundedBorder)` is each platform's own field: no inline box,
/// so iOS draws its rounded bezel, Android its Material 3 field, and web its default `<input>`.
/// `.textFieldStyle(.aether)` is the Aether design-system field (the `ae-input` class) on every
/// platform. The style may be set on the field or on any view around it (the closest wins;
/// `.plain` / `.automatic` reset it). Any explicit `.padding`, `.background`, `.border` /
/// overlay stroke, `.cornerRadius`, `.frame(height:)`, or `.font` is kept as written.
fn apply_swiftui_text_field_defaults(
    styles: &mut Vec<(String, String)>,
    classes: &mut Vec<String>,
    multiline: bool,
) {
    use crate::lower::modifiers::{
        inherited_text_field_style, TEXT_FIELD_ROUNDED_CLASS, TEXT_FIELD_STYLE_CLASSES,
        TEXT_FIELD_THEMED_CLASS,
    };
    // The field's own `.textFieldStyle`, else the one an enclosing view set.
    let style = classes
        .iter()
        .find_map(|c| TEXT_FIELD_STYLE_CLASSES.iter().copied().find(|m| m == c))
        .or_else(inherited_text_field_style);
    let rounded = style == Some(TEXT_FIELD_ROUNDED_CLASS);
    let themed = style == Some(TEXT_FIELD_THEMED_CLASS);
    classes.retain(|c| !TEXT_FIELD_STYLE_CLASSES.contains(&c.as_str()));
    // `.textFieldStyle(.aether)`: the Aether design-system field, styled by the theme.
    if themed {
        if !classes.iter().any(|c| c == "ae-input") {
            classes.push("ae-input".to_string());
        }
        return;
    }
    // `.textFieldStyle(.roundedBorder)`: the platform's own field.
    if rounded {
        return;
    }
    let has = |styles: &Vec<(String, String)>, prefix: &str| {
        styles.iter().any(|(k, _)| k.starts_with(prefix))
    };
    let set = |styles: &mut Vec<(String, String)>, k: &str, v: String| {
        if !styles.iter().any(|(sk, _)| sk == k) {
            styles.push((k.to_string(), v));
        }
    };
    if !has(styles, "padding") {
        set(styles, "padding", "0".to_string());
    }
    if !has(styles, "background") {
        set(styles, "backgroundColor", "'transparent'".to_string());
    }
    if !has(styles, "border") {
        set(styles, "border", "'none'".to_string());
    }
    // One line tall (a vertical-axis field grows with its content instead).
    if !multiline
        && !has(styles, "height")
        && !styles.iter().any(|(k, _)| k == "minHeight" || k == "flex" || k == "flexGrow")
    {
        let font = styles
            .iter()
            .find(|(k, _)| k == "fontSize")
            .and_then(|(_, v)| v.trim_matches('\'').trim_end_matches("px").parse::<f64>().ok())
            .unwrap_or(17.0);
        let num = |k: &str| {
            styles
                .iter()
                .find(|(sk, _)| sk == k)
                .and_then(|(_, v)| v.trim_matches('\'').trim_end_matches("px").parse::<f64>().ok())
                .unwrap_or(0.0)
        };
        let insets = num("paddingTop") + num("paddingBottom");
        let height = (font * 1.2).round() + insets;
        set(styles, "height", format!("{height}"));
    }
}

fn lower_toggle_call(
    fn_name: &str,
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let control_tag = match fn_name {
        "Checkbox" => "Checkbox",
        "Radio" => "Radio",
        _ if view_mods.toggle_style.as_deref() == Some("checkbox") => "Checkbox",
        _ => "Switch",
    };

    let on_arg = find_arg(args, "isOn", None).or_else(|| find_arg(args, "checked", None));
    // `isOn: Binding(get:set:)` reads through the getter and runs the setter on change.
    if let Some(on_arg) = on_arg {
        let (read_js, write_opt) = extract_binding_read_and_write(on_arg, ctx, hooks);
        view_mods.inner.attrs.push(("checked".to_string(), format!("{{{read_js}}}")));
        if let Some(write_fn) = write_opt {
            let set_stmt = write_fn("e.target.checked");
            view_mods
                .inner
                .attrs
                .push(("onChange".to_string(), format!("{{(e: any) => {set_stmt}}}")));
        }
    }

    // A checkbox-style toggle carries its title as the checkbox's own label.
    if control_tag == "Checkbox" && fn_name == "Toggle" && trailing_closure.is_none() {
        if let Some(title) = args
            .first()
            .filter(|a| a.label.is_none())
            .filter(|a| !matches!(&a.value, Expr::StringLit(t, _) if t.is_empty()))
        {
            view_mods
                .inner
                .attrs
                .push(("label".to_string(), format_jsx_attr_val(&title.value, ctx)));
        }
        let open = format_opening_tag(control_tag, &view_mods.inner, true);
        return wrap_with_outer_layers(
            vec![format!("{pad}{open}")],
            &view_mods.outer_wrappers,
            ctx,
            hooks,
            indent,
        );
    }

    // If `Toggle("Wi-Fi", isOn: $wifi)` has a title string or trailing label closure, render row
    // with label + Switch!
    if fn_name == "Toggle" {
        if let Some(tc) = trailing_closure {
            let mut row_modi = LoweredModifier::default();
            row_modi.styles.push(("width".to_string(), "'100%'".to_string()));
            row_modi.styles.push(("alignItems".to_string(), "'center'".to_string()));
            row_modi.styles.push(("justifyContent".to_string(), "'space-between'".to_string()));
            let row_open = format_opening_tag("HStack", &row_modi, false);
            let switch_open = format_opening_tag(control_tag, &view_mods.inner, true);
            let mut lines = vec![format!("{pad}{row_open}")];
            lines.extend(lower_stmt_list_to_jsx_with_parent(
                &tc.body,
                true,
                ctx,
                hooks,
                indent + 2,
            ));
            lines.push(format!("{pad}  {switch_open}"));
            lines.push(format!("{pad}</HStack>"));
            return wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent);
        }
        if let Some(lbl_e) = args.first().filter(|a| a.label.is_none()).map(|a| &a.value) {
            if !matches!(lbl_e, Expr::StringLit(s, _) if s.is_empty()) {
                let mut row_modi = LoweredModifier::default();
                row_modi.styles.push(("width".to_string(), "'100%'".to_string()));
                row_modi.styles.push(("alignItems".to_string(), "'center'".to_string()));
                row_modi.styles.push(("justifyContent".to_string(), "'space-between'".to_string()));
                let row_open = format_opening_tag("HStack", &row_modi, false);
                let switch_open = format_opening_tag(control_tag, &view_mods.inner, true);
                let txt = format_inline_text_expr(lbl_e, ctx);
                let lines = vec![
                    format!("{pad}{row_open}"),
                    format!("{pad}  <span>{txt}</span>"),
                    format!("{pad}  {switch_open}"),
                    format!("{pad}</HStack>"),
                ];
                return wrap_with_outer_layers(
                    lines,
                    &view_mods.outer_wrappers,
                    ctx,
                    hooks,
                    indent,
                );
            }
        }
    }

    let open = format_opening_tag(control_tag, &view_mods.inner, true);
    wrap_with_outer_layers(
        vec![format!("{pad}{open}")],
        &view_mods.outer_wrappers,
        ctx,
        hooks,
        indent,
    )
}

fn lower_slider_call(
    args: &[CallArg],
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    if let Some(val_arg) = find_arg(args, "value", Some(0)) {
        let (read_js, write_opt) = extract_binding_read_and_write(val_arg, ctx, hooks);
        view_mods.inner.attrs.push(("value".to_string(), format!("{{{read_js}}}")));
        if let Some(write_fn) = write_opt {
            let set_stmt = write_fn("e.target.value");
            view_mods
                .inner
                .attrs
                .push(("onChange".to_string(), format!("{{(e: any) => {set_stmt}}}")));
        }
    }
    if let Some(in_arg) = find_arg(args, "in", Some(1)) {
        if let Expr::Binary { op: crate::ast::BinOp::ClosedRange, left, right, .. } = in_arg {
            view_mods
                .inner
                .attrs
                .push(("min".to_string(), format!("{{{}}}", ctx.lower_expr(left))));
            view_mods
                .inner
                .attrs
                .push(("max".to_string(), format!("{{{}}}", ctx.lower_expr(right))));
        }
    }
    if let Some(step_arg) = find_arg(args, "step", None) {
        view_mods
            .inner
            .attrs
            .push(("step".to_string(), format!("{{{}}}", ctx.lower_expr(step_arg))));
    }

    let open = format_opening_tag("Slider", &view_mods.inner, true);
    wrap_with_outer_layers(
        vec![format!("{pad}{open}")],
        &view_mods.outer_wrappers,
        ctx,
        hooks,
        indent,
    )
}

fn lower_stepper_call(
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    view_mods.inner.styles.push(("alignItems".to_string(), "'center'".to_string()));
    view_mods.inner.styles.push(("justifyContent".to_string(), "'space-between'".to_string()));
    if !view_mods.inner.styles.iter().any(|(k, _)| k == "gap") {
        view_mods.inner.styles.push(("gap".to_string(), "8".to_string()));
    }
    let step_js =
        find_arg(args, "step", None).map(|e| ctx.lower_expr(e)).unwrap_or_else(|| "1".to_string());
    let bounds = find_arg(args, "in", None).and_then(|e| match e {
        Expr::Binary { op: crate::ast::BinOp::ClosedRange, left, right, .. } => {
            Some((ctx.lower_expr(left), ctx.lower_expr(right)))
        }
        _ => None,
    });

    let (dec_stmt, inc_stmt) = if let Some(val_arg) = find_arg(args, "value", None) {
        let (read_js, write_opt) = extract_binding_read_and_write(val_arg, ctx, hooks);
        if let Some(write_fn) = write_opt {
            let dec_expr = match &bounds {
                Some((lo, _)) => format!("Math.max({lo}, ({read_js}) - ({step_js}))"),
                None => format!("({read_js}) - ({step_js})"),
            };
            let inc_expr = match &bounds {
                Some((_, hi)) => format!("Math.min({hi}, ({read_js}) + ({step_js}))"),
                None => format!("({read_js}) + ({step_js})"),
            };
            (write_fn(&dec_expr), write_fn(&inc_expr))
        } else {
            ("undefined".to_string(), "undefined".to_string())
        }
    } else {
        ("undefined".to_string(), "undefined".to_string())
    };

    let open = format_opening_tag("HStack", &view_mods.inner, false);
    let mut lines = vec![format!("{pad}{open}")];
    if let Some(tc) = trailing_closure {
        lines.extend(lower_stmt_list_to_jsx_with_parent(&tc.body, true, ctx, hooks, indent + 2));
    } else if let Some(lbl_e) = args.first().filter(|a| a.label.is_none()).map(|a| &a.value) {
        let txt = format_inline_text_expr(lbl_e, ctx);
        lines.push(format!("{pad}  <span>{txt}</span>"));
    }
    lines.push(format!("{pad}  <HStack style={{{{gap: 4}}}}>"));
    lines.push(format!("{pad}    <Button onClick={{() => {dec_stmt}}}>-</Button>"));
    lines.push(format!("{pad}    <Button onClick={{() => {inc_stmt}}}>+</Button>"));
    lines.push(format!("{pad}  </HStack>"));
    lines.push(format!("{pad}</HStack>"));
    wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent)
}

fn lower_picker_call(
    fn_name: &str,
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let is_segmented =
        fn_name == "SegmentedControl" || view_mods.picker_style.as_deref() == Some("segmented");

    if let Some(sel_arg) =
        find_arg(args, "selection", None).or_else(|| find_arg(args, "value", None))
    {
        let (read_js, write_opt) = extract_binding_read_and_write(sel_arg, ctx, hooks);
        view_mods.inner.attrs.push(("value".to_string(), format!("{{{read_js}}}")));
        if let Some(write_fn) = write_opt {
            let set_stmt = write_fn("e.target.value");
            view_mods
                .inner
                .attrs
                .push(("onChange".to_string(), format!("{{(e: any) => {set_stmt}}}")));
        }
    }

    if is_segmented {
        if let Some(opts_arg) = find_arg(args, "options", None) {
            view_mods
                .inner
                .attrs
                .push(("options".to_string(), format!("{{{}}}", ctx.lower_expr(opts_arg))));
        } else if let Some(tc) = trailing_closure {
            let opts = extract_segmented_options_from_picker_body(&tc.body, ctx);
            if !opts.is_empty() {
                view_mods
                    .inner
                    .attrs
                    .push(("options".to_string(), format!("{{[{}]}}", opts.join(", "))));
            }
        }
        let open = format_opening_tag("SegmentedControl", &view_mods.inner, true);
        return wrap_with_outer_layers(
            vec![format!("{pad}{open}")],
            &view_mods.outer_wrappers,
            ctx,
            hooks,
            indent,
        );
    }

    let Some(tc) = trailing_closure else {
        let open = format_opening_tag("Picker", &view_mods.inner, true);
        return wrap_with_outer_layers(
            vec![format!("{pad}{open}")],
            &view_mods.outer_wrappers,
            ctx,
            hooks,
            indent,
        );
    };

    let mut lines = Vec::new();
    let open = format_opening_tag("Picker", &view_mods.inner, false);
    lines.push(format!("{pad}{open}"));
    for stmt in &tc.body {
        lines.extend(lower_picker_option_stmt(stmt, ctx, hooks, indent + 2));
    }
    lines.push(format!("{pad}</Picker>"));
    wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent)
}

fn extract_segmented_options_from_picker_body(
    stmts: &[Stmt],
    ctx: &ExprLowerContext,
) -> Vec<String> {
    let mut out = Vec::new();
    for stmt in stmts {
        if let Stmt::Expr(expr) = stmt {
            let (base, steps) = crate::lower::modifiers::split_view_and_modifiers(expr);
            if let Expr::Call { callee, args, .. } = base {
                if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Text") && !args.is_empty() {
                    let lbl_js = ctx.lower_expr(&args[0].value);
                    let val_js = steps
                        .iter()
                        .find(|s| s.name == "tag")
                        .and_then(|s| s.args.first())
                        .map(|a| ctx.lower_expr(&a.value))
                        .unwrap_or_else(|| lbl_js.clone());
                    out.push(format!("{{label: {lbl_js}, value: {val_js}}}"));
                }
            }
        }
    }
    out
}

fn lower_picker_option_stmt(
    stmt: &Stmt,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    if let Stmt::Expr(expr) = stmt {
        let (base, steps) = crate::lower::modifiers::split_view_and_modifiers(expr);
        if let Expr::Call { callee, args, .. } = base {
            if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Text") && !args.is_empty() {
                let txt = format_inline_text_expr(&args[0].value, ctx);
                let val_attr = steps
                    .iter()
                    .find(|s| s.name == "tag")
                    .and_then(|s| s.args.first())
                    .map(|a| format!(" value={}", format_jsx_attr_val(&a.value, ctx)))
                    .unwrap_or_default();
                return vec![format!("{pad}<option{val_attr}>{txt}</option>")];
            }
        }
    }
    lower_stmt_list_to_jsx_with_parent(std::slice::from_ref(stmt), false, ctx, hooks, indent)
}

fn lower_option_call(
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    if let Some(v_e) = find_arg(args, "value", Some(0)) {
        view_mods.inner.attrs.push(("value".to_string(), format_jsx_attr_val(v_e, ctx)));
    }
    let content = if let Some(lbl_e) = find_arg(args, "label", Some(1)) {
        format_inline_text_expr(lbl_e, ctx)
    } else if let Some(tc) = trailing_closure {
        extract_single_unstyled_text_child(&tc.body, ctx).unwrap_or_default()
    } else {
        String::new()
    };
    let open = format_opening_tag("option", &view_mods.inner, false);
    wrap_with_outer_layers(
        vec![format!("{pad}{open}{content}</option>")],
        &view_mods.outer_wrappers,
        ctx,
        hooks,
        indent,
    )
}

fn lower_date_picker_call(
    args: &[CallArg],
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    if let Some(sel_arg) =
        find_arg(args, "selection", None).or_else(|| find_arg(args, "value", Some(0)))
    {
        let (read_js, write_opt) = extract_binding_read_and_write(sel_arg, ctx, hooks);
        view_mods.inner.attrs.push(("value".to_string(), format!("{{{read_js}}}")));
        if let Some(write_fn) = write_opt {
            let set_stmt = write_fn("e.target.value");
            view_mods
                .inner
                .attrs
                .push(("onChange".to_string(), format!("{{(e: any) => {set_stmt}}}")));
        }
    }
    // The title is the field's visible prompt (`DatePicker("YYYY-MM-DD", selection: $d)`).
    if let Some(title) =
        args.first().filter(|a| a.label.is_none() && matches!(a.value, Expr::StringLit(..)))
    {
        view_mods
            .inner
            .attrs
            .push(("placeholder".to_string(), format_jsx_attr_val(&title.value, ctx)));
    }
    let open = format_opening_tag("DatePicker", &view_mods.inner, true);
    wrap_with_outer_layers(
        vec![format!("{pad}{open}")],
        &view_mods.outer_wrappers,
        ctx,
        hooks,
        indent,
    )
}

fn lower_progress_view_call(
    fn_name: &str,
    args: &[CallArg],
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let is_indeterminate_label_only = find_arg(args, "value", None).is_none()
        && (args.is_empty()
            || (args.len() == 1
                && args[0].label.is_none()
                && ctx.is_definitely_string(&args[0].value)));
    if fn_name == "ActivityIndicator" || is_indeterminate_label_only {
        let open = format_opening_tag("ActivityIndicator", &view_mods.inner, true);
        return wrap_with_outer_layers(
            vec![format!("{pad}{open}")],
            &view_mods.outer_wrappers,
            ctx,
            hooks,
            indent,
        );
    }
    if let Some(v_e) = find_arg(args, "value", Some(0)) {
        view_mods.inner.attrs.push(("value".to_string(), format!("{{{}}}", ctx.lower_expr(v_e))));
    }
    let max_js = find_arg(args, "total", Some(1))
        .map(|e| ctx.lower_expr(e))
        .unwrap_or_else(|| "1".to_string());
    view_mods.inner.attrs.push(("max".to_string(), format!("{{{max_js}}}")));
    let open = format_opening_tag("ProgressBar", &view_mods.inner, true);
    wrap_with_outer_layers(
        vec![format!("{pad}{open}")],
        &view_mods.outer_wrappers,
        ctx,
        hooks,
        indent,
    )
}

fn lower_gauge_call(
    args: &[CallArg],
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    if let Some(v_e) = find_arg(args, "value", Some(0)) {
        view_mods.inner.attrs.push(("value".to_string(), format!("{{{}}}", ctx.lower_expr(v_e))));
    }
    if let Some(in_e) = find_arg(args, "in", Some(1)) {
        if let Expr::Binary { op: crate::ast::BinOp::ClosedRange, left, right, .. } = in_e {
            view_mods
                .inner
                .attrs
                .push(("min".to_string(), format!("{{{}}}", ctx.lower_expr(left))));
            view_mods
                .inner
                .attrs
                .push(("max".to_string(), format!("{{{}}}", ctx.lower_expr(right))));
        }
    }
    // The meter's threshold zones (`low:`, `high:`, `optimum:`), which color the bar.
    for zone in ["low", "high", "optimum"] {
        if let Some(z) = find_arg(args, zone, None) {
            view_mods.inner.attrs.push((zone.to_string(), format!("{{{}}}", ctx.lower_expr(z))));
        }
    }
    let open = format_opening_tag("meter", &view_mods.inner, true);
    wrap_with_outer_layers(
        vec![format!("{pad}{open}")],
        &view_mods.outer_wrappers,
        ctx,
        hooks,
        indent,
    )
}

fn parse_icon_font_size(v: &str) -> Option<String> {
    if v.chars().all(|c| c.is_ascii_digit()) {
        Some(v.to_string())
    } else {
        match v {
            "'var(--text-xs)'" => Some("12".to_string()),
            "'var(--text-sm)'" => Some("14".to_string()),
            "'var(--text-base)'" => Some("16".to_string()),
            "'var(--text-lg)'" => Some("18".to_string()),
            "'var(--text-xl)'" => Some("20".to_string()),
            "'var(--text-2xl)'" => Some("24".to_string()),
            "'var(--text-3xl)'" => Some("30".to_string()),
            _ => None,
        }
    }
}

fn parse_icon_font_size_class(cls: &str) -> Option<String> {
    match cls {
        "ae-font-caption" | "ae-font-caption2" => Some("12".to_string()),
        "ae-font-subheadline" | "ae-font-footnote" => Some("14".to_string()),
        "ae-font-body" | "ae-font-callout" => Some("16".to_string()),
        "ae-font-headline" => Some("18".to_string()),
        "ae-font-title3" => Some("20".to_string()),
        "ae-font-title2" => Some("24".to_string()),
        "ae-font-title" | "ae-font-large-title" => Some("30".to_string()),
        _ => None,
    }
}

fn normalize_swift_icon_literal<'a>(s: &'a str, ctx: &ExprLowerContext) -> &'a str {
    if ctx.icons_config.has_custom_icon(s) {
        return s.strip_prefix(aether_common::icons::APP_PREFIX).unwrap_or(s);
    }
    if s.starts_with(aether_common::icons::MATERIAL_PREFIX) {
        return s;
    }
    normalize_sf_symbol_name(s)
}

fn expr_is_custom_icon(expr: &Expr, ctx: &ExprLowerContext) -> bool {
    match ctx.resolve_expr(expr) {
        Expr::StringLit(s, _) => ctx.icons_config.has_custom_icon(s),
        Expr::Ternary { then_expr, else_expr, .. } => {
            expr_is_custom_icon(then_expr, ctx) && expr_is_custom_icon(else_expr, ctx)
        }
        _ => false,
    }
}

fn lower_icon_name_expr_js(expr: &Expr, ctx: &ExprLowerContext) -> String {
    match ctx.resolve_expr(expr) {
        Expr::StringLit(s, _) => quote_js_string(normalize_swift_icon_literal(s, ctx)),
        Expr::Ternary { cond, then_expr, else_expr, .. } => format!(
            "({} ? {} : {})",
            ctx.lower_expr(cond),
            lower_icon_name_expr_js(then_expr, ctx),
            lower_icon_name_expr_js(else_expr, ctx)
        ),
        _ => ctx.lower_expr(expr),
    }
}

fn lower_icon_name_attr(expr: &Expr, ctx: &ExprLowerContext) -> String {
    match ctx.resolve_expr(expr) {
        Expr::StringLit(s, _) => format!("\"{}\"", normalize_swift_icon_literal(s, ctx)),
        _ => format!("{{{}}}", lower_icon_name_expr_js(expr, ctx)),
    }
}

fn lower_image_or_sf_symbol_call(
    fn_name: &str,
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    // 1. `Image(systemName: "star.fill")`, `Image(aetherIcon: "material:rocket_launch")`, or
    //    `Image("brand_mark")` (when `"brand_mark"` is declared in `icons.custom`) -> `<Icon ...
    //    />`!
    if fn_name == "Image" {
        let custom_asset_arg = if find_arg(args, "url", None).is_none()
            && find_arg(args, "src", None).is_none()
            && find_arg(args, "uiImage", None).is_none()
            && find_arg(args, "nsImage", None).is_none()
        {
            args.first()
                .filter(|a| a.label.is_none() || a.label.as_deref() == Some("name"))
                .map(|a| &a.value)
                .filter(|e| expr_is_custom_icon(e, ctx))
        } else {
            None
        };
        if let Some(sys_e) = find_arg(args, "systemName", None)
            .or_else(|| find_arg(args, "aetherIcon", None))
            .or(custom_asset_arg)
        {
            let (name_attr, outline_fill) = match ctx.resolve_expr(sys_e) {
                Expr::StringLit(s, _) if s == "heart" => {
                    ("\"favorite\"".to_string(), Some("\"outline\""))
                }
                _ => (lower_icon_name_attr(sys_e, ctx), None),
            };
            view_mods.inner.attrs.push(("name".to_string(), name_attr));
            if let Some(fl) = outline_fill {
                if !view_mods.inner.attrs.iter().any(|(k, _)| k == "fill") {
                    view_mods.inner.attrs.push(("fill".to_string(), fl.to_string()));
                }
            }
            if !view_mods.inner.attrs.iter().any(|(k, _)| k == "tint") {
                if let Some((_, c)) = view_mods.inner.styles.iter().find(|(k, _)| k == "color") {
                    // A literal color becomes a string attribute; anything else (a conditional
                    // or state-bound color) stays an expression.
                    let is_plain_literal = c.len() >= 2
                        && c.starts_with('\'')
                        && c.ends_with('\'')
                        && !c[1..c.len() - 1].contains('\'');
                    let tint_str = if is_plain_literal {
                        format!("\"{}\"", &c[1..c.len() - 1])
                    } else {
                        format!("{{{c}}}")
                    };
                    view_mods.inner.styles.retain(|(k, _)| k != "color");
                    view_mods.inner.attrs.push(("tint".to_string(), tint_str));
                }
            }
            if !view_mods.inner.attrs.iter().any(|(k, _)| k == "size") {
                let w = view_mods
                    .inner
                    .styles
                    .iter()
                    .find(|(k, _)| k == "width")
                    .map(|(_, v)| v.clone());
                let h = view_mods
                    .inner
                    .styles
                    .iter()
                    .find(|(k, _)| k == "height")
                    .map(|(_, v)| v.clone());
                let fs = view_mods
                    .inner
                    .styles
                    .iter()
                    .find(|(k, _)| k == "fontSize")
                    .map(|(_, v)| v.clone());
                if let (Some(wv), Some(hv)) = (&w, &h) {
                    if wv == hv && wv.chars().all(|c| c.is_ascii_digit()) {
                        view_mods.inner.styles.retain(|(k, _)| k != "width" && k != "height");
                        view_mods.inner.attrs.push(("size".to_string(), format!("{{{wv}}}")));
                    }
                }
                if !view_mods.inner.attrs.iter().any(|(k, _)| k == "size") {
                    let fs_num = fs.as_deref().and_then(parse_icon_font_size).or_else(|| {
                        view_mods.inner.classes.iter().find_map(|c| parse_icon_font_size_class(c))
                    });
                    if let Some(fsv) = fs_num {
                        view_mods.inner.styles.retain(|(k, _)| k != "fontSize");
                        view_mods.inner.classes.retain(|c| parse_icon_font_size_class(c).is_none());
                        view_mods.inner.attrs.push(("size".to_string(), format!("{{{fsv}}}")));
                    } else if let (Some(wv), None) =
                        (w.as_ref().filter(|v| v.chars().all(|c| c.is_ascii_digit())), &h)
                    {
                        view_mods.inner.styles.retain(|(k, _)| k != "width");
                        view_mods.inner.attrs.push(("size".to_string(), format!("{{{wv}}}")));
                    } else if let (None, Some(hv)) =
                        (&w, h.as_ref().filter(|v| v.chars().all(|c| c.is_ascii_digit())))
                    {
                        view_mods.inner.styles.retain(|(k, _)| k != "height");
                        view_mods.inner.attrs.push(("size".to_string(), format!("{{{hv}}}")));
                    } else if w.is_none()
                        && h.is_none()
                        && !view_mods.inner.attrs.iter().any(|(k, _)| k == "aria-hidden")
                    {
                        view_mods.inner.attrs.push(("size".to_string(), "{18}".to_string()));
                    }
                }
                if w.is_some() && h.is_none() {
                    if let Some(wv) = w {
                        view_mods.inner.styles.push(("height".to_string(), wv));
                    }
                } else if h.is_some() && w.is_none() {
                    if let Some(hv) = h {
                        view_mods.inner.styles.push(("width".to_string(), hv));
                    }
                }
            }
            let open = format_opening_tag("Icon", &view_mods.inner, true);
            return wrap_with_outer_layers(
                vec![format!("{pad}{open}")],
                &view_mods.outer_wrappers,
                ctx,
                hooks,
                indent,
            );
        }
    }

    // 2. `AsyncImage(url: ...)` or `Image("hero")` -> `<img src=... />`!
    if fn_name == "AsyncImage" {
        if let Some(tc) = trailing_closure {
            for stmt in &tc.body {
                if let Stmt::Expr(e) | Stmt::Return { value: Some(e), .. } = stmt {
                    let (_, inner_steps) = crate::lower::modifiers::split_view_and_modifiers(e);
                    if !inner_steps.is_empty() {
                        let mut inner_mods = crate::lower::modifiers::lower_swiftui_modifiers(
                            &inner_steps,
                            false,
                            ctx,
                            hooks,
                        );
                        inner_mods.inner.styles.extend(view_mods.inner.styles);
                        view_mods.inner.styles = inner_mods.inner.styles;
                        inner_mods.inner.attrs.extend(view_mods.inner.attrs);
                        view_mods.inner.attrs = inner_mods.inner.attrs;
                        inner_mods.inner.classes.extend(view_mods.inner.classes);
                        view_mods.inner.classes = inner_mods.inner.classes;
                        inner_mods.outer_wrappers.extend(view_mods.outer_wrappers);
                        view_mods.outer_wrappers = inner_mods.outer_wrappers;
                    }
                }
            }
        }
    }
    if let Some(src_e) = find_arg(args, "url", None)
        .or_else(|| find_arg(args, "src", None))
        .or_else(|| args.first().map(|a| &a.value))
    {
        let unwrapped_src = unwrap_media_url_expr(src_e);
        view_mods.inner.attrs.push(("src".to_string(), format_jsx_attr_val(unwrapped_src, ctx)));
    }
    if let Some(alt_e) = find_arg(args, "alt", None) {
        view_mods.inner.attrs.push(("alt".to_string(), format_jsx_attr_val(alt_e, ctx)));
    } else {
        // An image's `.accessibilityLabel` is its text alternative (stock `AsyncImage` has no
        // `alt:`), emitted after `src` as `alt:` is.
        if let Some(pos) = view_mods.inner.attrs.iter().position(|(k, _)| k == "aria-label") {
            let (_, label) = view_mods.inner.attrs.remove(pos);
            let src_pos = view_mods.inner.attrs.iter().position(|(k, _)| k == "src");
            let at = src_pos.map_or(view_mods.inner.attrs.len(), |p| p + 1);
            view_mods.inner.attrs.insert(at, ("alt".to_string(), label));
        }
    }
    let open = format_opening_tag("img", &view_mods.inner, true);
    wrap_with_outer_layers(
        vec![format!("{pad}{open}")],
        &view_mods.outer_wrappers,
        ctx,
        hooks,
        indent,
    )
}

fn lower_explicit_icon_call(
    args: &[CallArg],
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    if let Some(name_e) = find_arg(args, "name", Some(0)) {
        view_mods.inner.attrs.push(("name".to_string(), lower_icon_name_attr(name_e, ctx)));
    }
    if let Some(sz_e) = find_arg(args, "size", None) {
        view_mods.inner.attrs.push(("size".to_string(), format!("{{{}}}", ctx.lower_expr(sz_e))));
    } else if !view_mods.inner.attrs.iter().any(|(k, _)| k == "aria-hidden") {
        view_mods.inner.attrs.push(("size".to_string(), "{20}".to_string()));
    }
    if let Some(fill_e) = find_arg(args, "fill", None) {
        let f_val = match fill_e {
            Expr::LeadingDot { name, .. } if name == "filled" => "1".to_string(),
            Expr::LeadingDot { name, .. } if name == "outline" => "0".to_string(),
            other => ctx.lower_expr(other),
        };
        view_mods.inner.attrs.push(("fill".to_string(), format!("{{{f_val}}}")));
    }
    let open = format_opening_tag("Icon", &view_mods.inner, true);
    wrap_with_outer_layers(
        vec![format!("{pad}{open}")],
        &view_mods.outer_wrappers,
        ctx,
        hooks,
        indent,
    )
}

fn unwrap_media_url_expr(mut expr: &Expr) -> &Expr {
    loop {
        match expr {
            Expr::Unary { op: crate::ast::UnaryOp::ForceUnwrap, expr: inner, .. } => {
                expr = inner;
            }
            Expr::Call { callee, args, .. } if matches!(callee.as_ref(), Expr::Ident(n, _) if matches!(n.as_str(), "AVPlayer" | "URL")) => {
                if let Some(first) = args.first() {
                    expr = &first.value;
                } else {
                    return expr;
                }
            }
            _ => return expr,
        }
    }
}

fn lower_media_call(
    fn_name: &str,
    args: &[CallArg],
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let tag = if fn_name == "Audio" { "audio" } else { "video" };
    let mut has_player_arg = false;
    for (idx, arg) in args.iter().enumerate() {
        let lbl = arg.label.as_deref().unwrap_or(if idx == 0 { "src" } else { "" });
        match lbl {
            "src" | "url" | "player" => {
                if lbl == "player" {
                    has_player_arg = true;
                }
                let src_expr = unwrap_media_url_expr(&arg.value);
                view_mods.inner.attrs.push(("src".to_string(), format_jsx_attr_val(src_expr, ctx)));
            }
            "poster" | "id" | "preload" => {
                let val_expr = unwrap_media_url_expr(&arg.value);
                view_mods.inner.attrs.push((lbl.to_string(), format_jsx_attr_val(val_expr, ctx)));
            }
            "controls" | "autoPlay" | "loop" | "muted" | "playsInline" | "remotePlayback" => {
                view_mods
                    .inner
                    .attrs
                    .push((lbl.to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value))));
            }
            "background" | "pip" => {
                let v = match &arg.value {
                    Expr::LeadingDot { name: case_name, .. } => format!("\"{case_name}\""),
                    Expr::Member { name, .. } => format!("\"{name}\""),
                    other => format_jsx_attr_val(other, ctx),
                };
                view_mods.inner.attrs.push((lbl.to_string(), v));
            }
            "mediaSession" => {
                if let Expr::Call { args: ms_args, .. } = &arg.value {
                    let fields: Vec<String> = ms_args
                        .iter()
                        .filter_map(|a| {
                            let k = a.label.as_deref()?;
                            Some(format!("{k}: {}", ctx.lower_expr(&a.value)))
                        })
                        .collect();
                    view_mods.inner.attrs.push((
                        "mediaSession".to_string(),
                        format!("{{{{ {} }}}}", fields.join(", ")),
                    ));
                } else {
                    view_mods
                        .inner
                        .attrs
                        .push(("mediaSession".to_string(), format_jsx_attr_val(&arg.value, ctx)));
                }
            }
            _ => {}
        }
    }
    if fn_name == "VideoPlayer"
        && has_player_arg
        && !view_mods.inner.attrs.iter().any(|(k, _)| k == "controls")
    {
        view_mods.inner.attrs.push(("controls".to_string(), "{true}".to_string()));
    }
    let open = format_opening_tag(tag, &view_mods.inner, true);
    wrap_with_outer_layers(
        vec![format!("{pad}{open}")],
        &view_mods.outer_wrappers,
        ctx,
        hooks,
        indent,
    )
}

fn lower_iframe_call(
    args: &[CallArg],
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    // iOS 26 WebKit: `WebView(page)` shows what `page.load(...)` loaded
    // (`ExtractedHooks::web_pages`).
    if let Some(Expr::Ident(page, _)) = args.first().filter(|a| a.label.is_none()).map(|a| &a.value)
    {
        if let Some(src) = hooks.web_pages.get(page) {
            match src {
                crate::lower::state_hooks::WebPageSource::Html(html) => view_mods
                    .inner
                    .attrs
                    .push(("srcDoc".to_string(), format_jsx_attr_val(html, ctx))),
                crate::lower::state_hooks::WebPageSource::Url(url) => view_mods.inner.attrs.push((
                    "src".to_string(),
                    format_jsx_attr_val(unwrap_media_url_expr(url), ctx),
                )),
                crate::lower::state_hooks::WebPageSource::Unloaded => {}
            }
            let open = format_opening_tag("iframe", &view_mods.inner, true);
            return wrap_with_outer_layers(
                vec![format!("{pad}{open}")],
                &view_mods.outer_wrappers,
                ctx,
                hooks,
                indent,
            );
        }
    }
    for (idx, arg) in args.iter().enumerate() {
        let lbl = arg.label.as_deref().unwrap_or(if idx == 0 { "srcDoc" } else { "" });
        match lbl {
            "html" | "srcDoc" => view_mods
                .inner
                .attrs
                .push(("srcDoc".to_string(), format_jsx_attr_val(&arg.value, ctx))),
            "src" | "url" => {
                let unwrapped_src = unwrap_media_url_expr(&arg.value);
                view_mods
                    .inner
                    .attrs
                    .push(("src".to_string(), format_jsx_attr_val(unwrapped_src, ctx)));
            }
            "sandbox" | "title" | "id" => {
                view_mods.inner.attrs.push((lbl.to_string(), format_jsx_attr_val(&arg.value, ctx)))
            }
            _ => {}
        }
    }
    let open = format_opening_tag("iframe", &view_mods.inner, true);
    wrap_with_outer_layers(
        vec![format!("{pad}{open}")],
        &view_mods.outer_wrappers,
        ctx,
        hooks,
        indent,
    )
}

fn lower_dialog_or_drawer_call(
    fn_name: &str,
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    for (idx, arg) in args.iter().enumerate() {
        let lbl = arg.label.as_deref().unwrap_or(if idx == 0 { "open" } else { "" });
        match lbl {
            "open" | "isPresented" | "visibleKey" => {
                let (read_js, _) = extract_binding_read_and_write(&arg.value, ctx, hooks);
                view_mods.inner.attrs.push(("open".to_string(), format!("{{{read_js}}}")));
            }
            "direction" | "edge" | "anchor" => {
                let d = match &arg.value {
                    Expr::LeadingDot { name, .. } | Expr::Member { name, .. } => {
                        format!("\"{}\"", name.to_ascii_lowercase())
                    }
                    other => format_jsx_attr_val(other, ctx),
                };
                view_mods.inner.attrs.push(("direction".to_string(), d));
            }
            "id" => {
                view_mods.inner.attrs.push(("id".to_string(), format_jsx_attr_val(&arg.value, ctx)))
            }
            "modal" | "dismissible" | "backdropBlur" => view_mods
                .inner
                .attrs
                .push((lbl.to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value)))),
            _ => {}
        }
    }
    let Some(tc) = trailing_closure else {
        let open = format_opening_tag(fn_name, &view_mods.inner, true);
        return wrap_with_outer_layers(
            vec![format!("{pad}{open}")],
            &view_mods.outer_wrappers,
            ctx,
            hooks,
            indent,
        );
    };
    let mut lines = Vec::new();
    let open = format_opening_tag(fn_name, &view_mods.inner, false);
    lines.push(format!("{pad}{open}"));
    lines.extend(lower_stmt_list_to_jsx_with_parent(&tc.body, false, ctx, hooks, indent + 2));
    lines.push(format!("{pad}</{fn_name}>"));
    wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent)
}

fn lower_boundary_or_lazy_view_call(
    fn_name: &str,
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    if fn_name == "LazyView" {
        if let Some(url_e) = find_arg(args, "lazyTargetUrl", Some(0))
            .or_else(|| find_arg(args, "src", None))
            .or_else(|| find_arg(args, "url", None))
        {
            view_mods
                .inner
                .attrs
                .push(("lazyTargetUrl".to_string(), format_jsx_attr_val(url_e, ctx)));
        }
    }
    if let Some(fb_e) = find_arg(args, "fallback", None) {
        if let Expr::Closure(fl) = fb_e {
            let fb_lines = lower_stmt_list_to_jsx_with_parent(&fl.body, false, ctx, hooks, 0);
            let fb_joined = fb_lines.iter().map(|s| s.trim()).collect::<Vec<_>>().join("\n");
            view_mods.inner.attrs.push(("fallback".to_string(), format!("{{{fb_joined}}}")));
        }
    }
    let Some(tc) = trailing_closure else {
        let open = format_opening_tag(fn_name, &view_mods.inner, true);
        return wrap_with_outer_layers(
            vec![format!("{pad}{open}")],
            &view_mods.outer_wrappers,
            ctx,
            hooks,
            indent,
        );
    };
    let mut lines = Vec::new();
    let open = format_opening_tag(fn_name, &view_mods.inner, false);
    lines.push(format!("{pad}{open}"));
    lines.extend(lower_stmt_list_to_jsx_with_parent(&tc.body, false, ctx, hooks, indent + 2));
    lines.push(format!("{pad}</{fn_name}>"));
    wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent)
}

fn lower_mcp_app_view_call(
    args: &[CallArg],
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    for (idx, arg) in args.iter().enumerate() {
        let lbl = arg.label.as_deref().unwrap_or(if idx == 0 { "uri" } else { "" });
        if lbl.is_empty() {
            continue;
        }
        if lbl.starts_with("on") && lbl.chars().nth(2).is_some_and(|c| c.is_ascii_uppercase()) {
            let handler = lower_action_handler(&arg.value, lbl, ctx, hooks);
            view_mods.inner.attrs.push((lbl.to_string(), format!("{{{handler}}}")));
        } else {
            view_mods.inner.attrs.push((lbl.to_string(), format_jsx_attr_val(&arg.value, ctx)));
        }
    }
    let open = format_opening_tag("McpApp", &view_mods.inner, true);
    wrap_with_outer_layers(
        vec![format!("{pad}{open}")],
        &view_mods.outer_wrappers,
        ctx,
        hooks,
        indent,
    )
}

fn lower_tab_view_call(
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let Some(tc_orig) = trailing_closure else {
        return Vec::new();
    };
    let mut desugared = tc_orig.clone();
    desugared.body = tc_orig.body.iter().map(desugar_tab_stmt).collect();
    let tc = &desugared;
    let pad = " ".repeat(indent);
    if !view_mods.inner.styles.iter().any(|(k, _)| k == "width") {
        view_mods.inner.styles.push(("width".to_string(), "'100%'".to_string()));
    }
    if !view_mods.inner.styles.iter().any(|(k, _)| k == "gap") {
        view_mods.inner.styles.push(("gap".to_string(), "12".to_string()));
    }

    let sel_binding =
        find_arg(args, "selection", Some(0)).map(|e| extract_binding_read_and_write(e, ctx, hooks));

    let open = format_opening_tag("VStack", &view_mods.inner, false);
    let mut lines = vec![format!("{pad}{open}")];

    if let Some((read_js, write_opt)) = sel_binding {
        let mut opts_entries = Vec::new();
        let mut tab_labels: Vec<(String, String)> = Vec::new();
        let mut pane_blocks = Vec::new();

        for (idx, stmt) in tc.body.iter().enumerate() {
            if let Stmt::Expr(tab_expr) = stmt {
                let (_, steps) = crate::lower::modifiers::split_view_and_modifiers(tab_expr);
                let t_mods =
                    crate::lower::modifiers::lower_swiftui_modifiers(&steps, false, ctx, hooks);
                let tag_js = t_mods
                    .tag_expr
                    .as_ref()
                    .map(|e| ctx.lower_expr(e))
                    .unwrap_or_else(|| idx.to_string());
                let lbl_js = t_mods
                    .tab_item
                    .as_ref()
                    .and_then(|cl| extract_tab_item_label(&cl.body, ctx))
                    .unwrap_or_else(|| format!("'Tab {}'", idx + 1));
                opts_entries.push(format!("{{label: {lbl_js}, value: {tag_js}}}"));
                tab_labels.push((lbl_js.clone(), tag_js.clone()));

                let pane_lines = crate::lower::components::lower_view_expr_to_jsx(
                    tab_expr,
                    false,
                    ctx,
                    hooks,
                    indent + 4,
                );
                pane_blocks.push((tag_js, pane_lines));
            }
        }

        if !opts_entries.is_empty() {
            // `<Tabs>` (lower/tabs.rs in the JSX compiler): a tablist of the
            // `.tabItem` labels and one panel per `.tag`.
            let on_change_attr = if let Some(write_fn) = write_opt {
                format!(" onChange={{(v: any) => {}}}", write_fn("v"))
            } else {
                String::new()
            };
            let open = format_opening_tag("Tabs", &view_mods.inner, false);
            let open =
                open.replacen("<Tabs", &format!("<Tabs value={{{read_js}}}{on_change_attr}"), 1);
            let mut lines = vec![format!("{pad}{open}")];
            lines.push(format!("{pad}  <TabList>"));
            for (lbl_js, tag_js) in &tab_labels {
                lines.push(format!("{pad}    <Tab value={{{tag_js}}}>{{{lbl_js}}}</Tab>"));
            }
            lines.push(format!("{pad}  </TabList>"));
            for (tag_js, p_lines) in pane_blocks {
                lines.push(format!("{pad}  <TabPanel value={{{tag_js}}}>"));
                lines.extend(p_lines);
                lines.push(format!("{pad}  </TabPanel>"));
            }
            lines.push(format!("{pad}</Tabs>"));
            return wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent);
        }
    }

    lines.extend(lower_stmt_list_to_jsx_with_parent(&tc.body, false, ctx, hooks, indent + 2));
    lines.push(format!("{pad}</VStack>"));
    wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent)
}

/// Desugars iOS 18 `Tab("A", systemImage: "a", value: x) { content }` into the classic
/// `content.tabItem { Label("A", systemImage: "a") }.tag(x)` form handled by `TabView`.
fn desugar_tab_stmt(stmt: &Stmt) -> Stmt {
    let Stmt::Expr(Expr::Call { callee, args, trailing_closure: Some(tc), span, .. }) = stmt else {
        return stmt.clone();
    };
    if !matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Tab") {
        return stmt.clone();
    }
    let span = *span;
    let content = match tc.body.as_slice() {
        [Stmt::Expr(e)] => e.clone(),
        _ => Expr::Call {
            callee: Box::new(Expr::Ident("Group".to_string(), span)),
            type_args: Vec::new(),
            args: Vec::new(),
            trailing_closure: Some(tc.clone()),
            additional_trailing_closures: Vec::new(),
            span,
        },
    };
    let mut label_args: Vec<CallArg> =
        args.iter().filter(|a| a.label.as_deref() != Some("value")).cloned().collect();
    if label_args.is_empty() {
        label_args.push(CallArg { label: None, value: Expr::StringLit(String::new(), span), span });
    }
    let label = Expr::Call {
        callee: Box::new(Expr::Ident("Label".to_string(), span)),
        type_args: Vec::new(),
        args: label_args,
        trailing_closure: None,
        additional_trailing_closures: Vec::new(),
        span,
    };
    let mut out = Expr::Call {
        callee: Box::new(Expr::Member {
            target: Box::new(content),
            optional_chain: false,
            name: "tabItem".to_string(),
            span,
        }),
        type_args: Vec::new(),
        args: Vec::new(),
        trailing_closure: Some(Box::new(ClosureExpr {
            captures: Vec::new(),
            params: Vec::new(),
            return_type: None,
            body: vec![Stmt::Expr(label)],
            span,
        })),
        additional_trailing_closures: Vec::new(),
        span,
    };
    if let Some(v) = find_arg(args, "value", None) {
        out = Expr::Call {
            callee: Box::new(Expr::Member {
                target: Box::new(out),
                optional_chain: false,
                name: "tag".to_string(),
                span,
            }),
            type_args: Vec::new(),
            args: vec![CallArg { label: None, value: v.clone(), span }],
            trailing_closure: None,
            additional_trailing_closures: Vec::new(),
            span,
        };
    }
    Stmt::Expr(out)
}

fn simple_call(name: &str, args: Vec<CallArg>, span: crate::diag::Span) -> Expr {
    Expr::Call {
        callee: Box::new(Expr::Ident(name.to_string(), span)),
        type_args: Vec::new(),
        args,
        trailing_closure: None,
        additional_trailing_closures: Vec::new(),
        span,
    }
}

/// `ContentUnavailableView("No Mail", systemImage: "tray", description: Text("..."))` or the
/// closure form `ContentUnavailableView { Label(...) } description: { ... } actions: { ... }`.
fn lower_content_unavailable_call(
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    additional_trailing_closures: &[(String, ClosureExpr)],
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    for (k, v) in [("alignItems", "'center'"), ("gap", "8"), ("padding", "24"), ("width", "'100%'")]
    {
        if !view_mods.inner.styles.iter().any(|(ek, _)| ek == k) {
            view_mods.inner.styles.push((k.to_string(), v.to_string()));
        }
    }
    let open = format_opening_tag("VStack", &view_mods.inner, false);
    let mut lines = vec![format!("{pad}{open}")];
    let muted = "color: 'var(--color-text-muted)'";
    if let Some(img) = find_arg(args, "systemImage", None) {
        let span = img.span();
        let icon = simple_call(
            "Image",
            vec![CallArg { label: Some("systemName".to_string()), value: img.clone(), span }],
            span,
        );
        lines.push(format!("{pad}  <Box style={{{{fontSize: 40, {muted}}}}}>"));
        lines.extend(crate::lower::components::lower_view_expr_to_jsx(
            &icon,
            false,
            ctx,
            hooks,
            indent + 4,
        ));
        lines.push(format!("{pad}  </Box>"));
    }
    if let Some(title) = args.first().filter(|a| a.label.is_none()).map(|a| &a.value) {
        let txt = format_inline_text_expr(title, ctx);
        lines.push(format!(
            "{pad}  <span style={{{{fontSize: 20, fontWeight: '700'}}}}>{txt}</span>"
        ));
    } else if let Some(tc) = trailing_closure {
        lines.extend(lower_stmt_list_to_jsx_with_parent(&tc.body, false, ctx, hooks, indent + 2));
    }
    if let Some(desc) = find_arg(args, "description", None) {
        lines.push(format!("{pad}  <Box style={{{{{muted}, textAlign: 'center'}}}}>"));
        lines.extend(crate::lower::components::lower_view_expr_to_jsx(
            desc,
            false,
            ctx,
            hooks,
            indent + 4,
        ));
        lines.push(format!("{pad}  </Box>"));
    }
    for label in ["description", "actions"] {
        if let Some((_, cl)) = additional_trailing_closures.iter().find(|(l, _)| l == label) {
            lines.extend(lower_stmt_list_to_jsx_with_parent(
                &cl.body,
                false,
                ctx,
                hooks,
                indent + 2,
            ));
        }
    }
    lines.push(format!("{pad}</VStack>"));
    wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent)
}

/// `ShareLink(item: url)` / `ShareLink("Share", item: url)`: web has no share sheet guarantee, so
/// copy the item to the clipboard (and toast) from a button.
fn lower_share_link_call(
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    // `item: URL(string: "https://...")!` is a constant URL string; anything else is stringified.
    let item_js = match find_arg(args, "item", None) {
        None => "''".to_string(),
        Some(e) => {
            let unwrapped = match e {
                Expr::Unary { op: crate::ast::UnaryOp::ForceUnwrap, expr, .. } => expr.as_ref(),
                other => other,
            };
            let literal_url = match unwrapped {
                Expr::Call { callee, args: u_args, .. } if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "URL") => {
                    match find_arg(u_args, "string", Some(0)) {
                        Some(lit @ Expr::StringLit(..)) => Some(ctx.lower_expr(lit)),
                        _ => None,
                    }
                }
                Expr::StringLit(..) => Some(ctx.lower_expr(unwrapped)),
                _ => None,
            };
            literal_url.unwrap_or_else(|| format!("String({})", ctx.lower_expr(e)))
        }
    };
    // `subject:` titles the share (`Text("...")` or a string).
    let subject_js = find_arg(args, "subject", None).map(|e| match e {
        Expr::Call { callee, args: t_args, .. }
            if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Text") =>
        {
            t_args.first().map(|a| ctx.lower_expr(&a.value)).unwrap_or_else(|| "''".to_string())
        }
        other => ctx.lower_expr(other),
    });
    let share_payload = match subject_js {
        Some(t) => format!("{{title: {t}, url: {item_js}}}"),
        None => format!("{{url: {item_js}}}"),
    };
    view_mods
        .inner
        .attrs
        .push(("onClick".to_string(), format!("{{() => Aether.share({share_payload})}}")));
    if let Some(style) = view_mods.button_style.as_deref() {
        if let Some(v) = button_style_variant(style) {
            view_mods.inner.attrs.push(("variant".to_string(), format!("\"{v}\"")));
        }
    }
    let open = format_opening_tag("Button", &view_mods.inner, false);
    let mut lines = vec![format!("{pad}{open}")];
    if let Some(lbl) = args.first().filter(|a| a.label.is_none()).map(|a| &a.value) {
        lines.push(format!("{pad}  {}", format_inline_text_expr(lbl, ctx)));
    } else if let Some(tc) = trailing_closure {
        lines.extend(lower_stmt_list_to_jsx_with_parent(&tc.body, false, ctx, hooks, indent + 2));
    } else {
        lines.push(format!("{pad}  Share"));
    }
    lines.push(format!("{pad}</Button>"));
    wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent)
}

/// `NavigationSplitView { sidebar } content: { ... } detail: { ... }` -> side-by-side columns.
fn lower_navigation_split_view_call(
    trailing_closure: Option<&ClosureExpr>,
    additional_trailing_closures: &[(String, ClosureExpr)],
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    for (k, v) in [("width", "'100%'"), ("gap", "16"), ("alignItems", "'flex-start'")] {
        if !view_mods.inner.styles.iter().any(|(ek, _)| ek == k) {
            view_mods.inner.styles.push((k.to_string(), v.to_string()));
        }
    }
    let open = format_opening_tag("HStack", &view_mods.inner, false);
    let mut lines = vec![format!("{pad}{open}")];
    let mut columns: Vec<(&str, &ClosureExpr)> = Vec::new();
    if let Some(tc) = trailing_closure {
        columns.push(("sidebar", tc));
    }
    for label in ["content", "detail"] {
        if let Some((_, cl)) = additional_trailing_closures.iter().find(|(l, _)| l == label) {
            columns.push((label, cl));
        }
    }
    for (label, cl) in columns {
        let style =
            if label == "detail" { "flex: 1, gap: 8" } else { "width: 280, flexShrink: 0, gap: 8" };
        lines.push(format!("{pad}  <VStack style={{{{{style}}}}}>"));
        lines.extend(lower_stmt_list_to_jsx_with_parent(&cl.body, false, ctx, hooks, indent + 4));
        lines.push(format!("{pad}  </VStack>"));
    }
    lines.push(format!("{pad}</HStack>"));
    wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent)
}

fn extract_tab_item_label(stmts: &[Stmt], ctx: &ExprLowerContext) -> Option<String> {
    for stmt in stmts {
        if let Stmt::Expr(Expr::Call { callee, args, .. }) = stmt {
            if let Expr::Ident(name, _) = callee.as_ref() {
                if matches!(name.as_str(), "Label" | "Text") && !args.is_empty() {
                    return Some(ctx.lower_expr(&args[0].value));
                }
            }
        }
    }
    None
}

fn lower_menu_call(
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let open = format_opening_tag("details", &view_mods.inner, false);
    let mut lines = vec![format!("{pad}{open}")];
    if let Some(lbl_e) = args.first().map(|a| &a.value) {
        let txt = format_inline_text_expr(lbl_e, ctx);
        lines.push(format!("{pad}  <summary>{txt}</summary>"));
    }
    if let Some(tc) = trailing_closure {
        lines.push(format!("{pad}  <VStack style={{{{alignItems: 'flex-start', gap: 6}}}}>"));
        lines.extend(lower_stmt_list_to_jsx_with_parent(&tc.body, false, ctx, hooks, indent + 4));
        lines.push(format!("{pad}  </VStack>"));
    }
    lines.push(format!("{pad}</details>"));
    wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent)
}

/// Maps a SwiftUI `ButtonStyle` name to the component `variant`.
fn button_style_variant(style: &str) -> Option<&str> {
    match style {
        "borderedProminent" | "BorderedProminentButtonStyle" => Some("primary"),
        "bordered" | "BorderedButtonStyle" => Some("secondary"),
        "plain" | "borderless" | "PlainButtonStyle" | "BorderlessButtonStyle" => Some("ghost"),
        // An app-defined style named after a component variant
        // (`extension ButtonStyle where Self == OutlineButtonStyle { static var outline }`).
        v @ ("primary" | "secondary" | "outline" | "ghost" | "destructive" | "link") => Some(v),
        _ => None,
    }
}

/// `AetherTrans("legal.terms", values: ["date": d], components: ["b": .bold, "link": .link("/t")])`
/// -> `<Trans i18nKey="legal.terms" values={{date: d}} components={{b: <b />, link: <a href="/t"
/// />}} />`: a catalog message whose `<b>`/`<link>` tags render as styled runs.
fn lower_aether_trans_call(
    args: &[CallArg],
    view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    // `<Trans>` takes only message props; text styling and attributes go on a wrapping run.
    let mut trans = LoweredModifier::default();
    if let Some(key) = find_arg(args, "i18nKey", Some(0)) {
        trans.attrs.push(("i18nKey".to_string(), format_jsx_attr_val(key, ctx)));
    }
    if let Some(values) = find_arg(args, "values", None) {
        trans.attrs.push(("values".to_string(), format!("{{{}}}", ctx.lower_expr(values))));
    }
    if let Some(Expr::DictLit(entries, _)) = find_arg(args, "components", None) {
        let mut parts = Vec::new();
        for (k, v) in entries {
            let Expr::StringLit(tag_key, _) = k else {
                continue;
            };
            let element = match v {
                Expr::LeadingDot { name, .. } => match name.as_str() {
                    "bold" => Some("<b />".to_string()),
                    "italic" => Some("<i />".to_string()),
                    "underline" => Some("<u />".to_string()),
                    "code" | "monospaced" => Some("<code />".to_string()),
                    _ => None,
                },
                Expr::Call { callee, args: c_args, .. } => match callee.as_ref() {
                    Expr::LeadingDot { name, .. } if name == "link" => c_args
                        .first()
                        .map(|a| format!("<a href={} />", format_jsx_attr_val(&a.value, ctx))),
                    _ => None,
                },
                _ => None,
            };
            if let Some(el) = element {
                parts.push(format!("{}: {el}", format_obj_key(tag_key)));
            }
        }
        if !parts.is_empty() {
            trans.attrs.push(("components".to_string(), format!("{{{{{}}}}}", parts.join(", "))));
        }
    }
    let trans_tag = format_opening_tag("Trans", &trans, true);
    let m = &view_mods.inner;
    let bare = m.classes.is_empty()
        && m.dynamic_classes.is_empty()
        && m.styles.is_empty()
        && m.attrs.is_empty()
        && m.semantic_tag.is_none();
    let lines = if bare {
        vec![format!("{pad}{trans_tag}")]
    } else {
        let tag = m.semantic_tag.clone().unwrap_or_else(|| "span".to_string());
        let open = format_opening_tag(&tag, m, false);
        vec![format!("{pad}{open}{trans_tag}</{tag}>")]
    };
    wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent)
}
