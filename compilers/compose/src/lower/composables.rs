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

//! Lowers built-in Jetpack Compose / Aether DSL UI composables (`Column`,
//! `Row`, `Box`, `ScrollView`, `Text`, `Paragraph`, `Button`, `Input`,
//! `Switch`, `Checkbox`, `Slider`, `SegmentedControl`, `Picker`, `DatePicker`,
//! `ProgressBar`, `ActivityIndicator`, `Gauge`/`Meter`, `Dialog`, `Drawer`,
//! `Image`, `Video`, `Audio`, `Icon`, `Link`, `Suspense`, `LazyView`, etc.)
//! into canonical TSX elements.

use crate::ast::{CallArg, Expr, LambdaExpr, Stmt};
use crate::diag::Span;
use crate::expr::const_fold::{eval_static_float, eval_static_int};
use crate::expr::i18n::{is_annotated_string_resource_call, lower_annotated_string_to_trans_jsx};
use crate::expr::{quote_js_string, ExprLowerContext};
use crate::lower::actions::lower_action_handler;
use crate::lower::components::{
    extract_single_unstyled_text_child, format_inline_text_expr, format_opening_tag,
    lower_custom_composable_call, lower_stmt_list_to_jsx,
};
use crate::lower::modifiers::{
    apply_border_stroke_expr, apply_colors_defaults_expr, apply_padding_values_expr,
    extract_string_or_enum_lower, format_jsx_attr_val, lower_modifier_chain, LoweredModifier,
};
use crate::lower::native_views::{is_native_view_composable, lower_native_view_call};
use crate::lower::repeaters::lower_lazy_container;
use crate::lower::state_hooks::ExtractedHooks;
use crate::lower::styles::{
    apply_shape_radius, apply_text_style_expr, find_arg, lower_alignment_single, lower_arrangement,
    lower_box_content_alignment, lower_color_style_val, lower_dimension_style_val,
    lower_font_style_val, lower_font_weight_style_val, lower_text_align_val,
    lower_text_decoration_val, typography_role_class,
};
use crate::lower::vector_canvas::{lower_canvas_call, lower_svg_call};

/// Lowers any composable call into JSX lines.
pub fn lower_composable_call(
    fn_name: &str,
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    // 1. Lazy repeaters (`LazyColumn`, `LazyRow`, `LazyVerticalGrid`)
    if matches!(fn_name, "LazyColumn" | "LazyRow" | "LazyVerticalGrid") {
        return lower_lazy_container(fn_name, args, trailing_lambda, ctx, hooks, indent);
    }

    // 2. Vector & Canvas (`Svg`, `SVG`, `VectorCanvas`, `Canvas`)
    if matches!(fn_name, "Svg" | "SVG" | "VectorCanvas") {
        return lower_svg_call(args, trailing_lambda, ctx, hooks, indent);
    }
    if matches!(fn_name, "Canvas" | "canvas") {
        return lower_canvas_call(args, trailing_lambda, ctx, hooks, indent);
    }

    // 3. Native viewport extensions (`NativeChart`, `NativeVideoPlayer`, `NativeMarkdown`,
    //    `NativeMapView`, `NativeWebView`, `CameraView`, `NativeView`)
    if is_native_view_composable(fn_name) {
        return lower_native_view_call(fn_name, args, trailing_lambda, ctx, hooks, indent);
    }

    // 4. Stock Compose layout, text, form, media, and overlay composables. Any other name is a
    //    composable the app defines (or an unresolved one).
    match fn_name {
        "Column" | "Row" | "FlowRow" | "FlowColumn" => {
            lower_stack_call(fn_name, args, trailing_lambda, ctx, hooks, indent)
        }
        "Box" | "Card" | "ElevatedCard" | "OutlinedCard" | "Surface" | "BoxWithConstraints"
        | "Scaffold" => lower_box_call(fn_name, args, trailing_lambda, ctx, hooks, indent),
        "Spacer" => lower_spacer_call(args, ctx, hooks, indent),
        "Divider" | "HorizontalDivider" | "VerticalDivider" => {
            lower_divider_call(fn_name, args, ctx, hooks, indent)
        }
        "Form" => lower_form_call(args, trailing_lambda, ctx, hooks, indent),
        "NavHost" => lower_nav_host_call(args, trailing_lambda, ctx, hooks, indent),
        "composable" | "route" => lower_nav_route_call(args, trailing_lambda, ctx, hooks, indent),
        "Dialog" => lower_dialog_call(args, trailing_lambda, ctx, hooks, indent),
        "AlertDialog" => lower_alert_dialog_call(args, trailing_lambda, ctx, hooks, indent),
        "ModalNavigationDrawer" => {
            lower_modal_navigation_drawer_call(args, trailing_lambda, ctx, hooks, indent)
        }
        "ModalDrawerSheet" | "DismissibleDrawerSheet" | "PermanentDrawerSheet" => {
            lower_drawer_sheet_call(args, trailing_lambda, ctx, hooks, indent)
        }
        "NavigationDrawerItem" => lower_navigation_drawer_item_call(args, ctx, hooks, indent),
        "ModalBottomSheet" => lower_bottom_sheet_call(args, trailing_lambda, ctx, hooks, indent),
        "TabRow"
        | "PrimaryTabRow"
        | "SecondaryTabRow"
        | "ScrollableTabRow"
        | "PrimaryScrollableTabRow"
        | "SecondaryScrollableTabRow" => {
            lower_tab_row_call(args, trailing_lambda, ctx, hooks, indent)
        }
        "Tab" | "LeadingIconTab" => lower_tab_call(args, trailing_lambda, ctx, hooks, indent),
        "Suspense" | "ErrorBoundary" => {
            lower_suspense_or_boundary_call(fn_name, args, trailing_lambda, ctx, hooks, indent)
        }
        "LazyView" => lower_lazy_view_call(args, trailing_lambda, ctx, hooks, indent),
        "Text" => lower_text_call(args, trailing_lambda, ctx, hooks, indent),
        "Button"
        | "DestructiveButton"
        | "OutlinedButton"
        | "TextButton"
        | "FilledTonalButton"
        | "ElevatedButton"
        | "IconButton"
        | "FloatingActionButton"
        | "SmallFloatingActionButton"
        | "ExtendedFloatingActionButton"
        | "Badge" => lower_button_call(fn_name, args, trailing_lambda, ctx, hooks, indent),
        "FilterChip" | "AssistChip" | "InputChip" | "SuggestionChip" => {
            lower_chip_call(fn_name, args, trailing_lambda, ctx, hooks, indent)
        }
        "TextField" | "OutlinedTextField" => lower_input_call(fn_name, args, ctx, hooks, indent),
        "BasicTextField" => lower_basic_text_field_call(args, ctx, hooks, indent),
        "AnimatedContent" | "Crossfade" => {
            lower_animated_content_call(fn_name, args, trailing_lambda, ctx, hooks, indent)
        }
        "Checkbox" | "RadioButton" | "Switch" => {
            lower_toggle_control_call(fn_name, args, ctx, hooks, indent)
        }
        "Slider" => lower_slider_call(args, ctx, hooks, indent, false),
        "RangeSlider" => lower_slider_call(args, ctx, hooks, indent, true),
        "SingleChoiceSegmentedButtonRow" => {
            lower_segmented_button_row_call(args, trailing_lambda, ctx, hooks, indent)
        }
        "ExposedDropdownMenuBox" => {
            lower_exposed_dropdown_call(args, trailing_lambda, ctx, hooks, indent)
        }
        "SegmentedButton" => {
            lower_button_call("OutlinedButton", args, trailing_lambda, ctx, hooks, indent)
        }
        "DatePicker" => lower_date_picker_call(args, ctx, hooks, indent),
        "LinearProgressIndicator" => lower_progress_call(args, ctx, hooks, indent),
        "CircularProgressIndicator" => lower_activity_indicator_call(args, ctx, hooks, indent),
        "Image" | "AsyncImage" => lower_image_call(args, ctx, hooks, indent),
        "Video" | "Audio" => lower_media_call(fn_name, args, ctx, hooks, indent),
        "PlayerSurface" => lower_player_surface_call(args, ctx, hooks, indent),
        "AndroidView" => lower_android_view_call(args, trailing_lambda, ctx, hooks, indent),
        "WebView" => lower_accompanist_webview_call(args, ctx, hooks, indent),
        "Icon" => lower_icon_call(args, ctx, hooks, indent),
        "Html" | "HTML" | "Iframe" | "iframe" => lower_iframe_call(args, ctx, hooks, indent),
        "McpApp" => lower_mcp_app_call(args, trailing_lambda, ctx, hooks, indent),
        "MaterialTheme" | "AetherTheme" => {
            if let Some(tl) = trailing_lambda {
                lower_stmt_list_to_jsx(&tl.body, ctx, hooks, indent)
            } else {
                Vec::new()
            }
        }
        "AnimatedVisibility" => {
            let Some(tl) = trailing_lambda else {
                return Vec::new();
            };
            if let Some(lines) = lower_animated_visibility(args, tl, ctx, hooks, indent) {
                return lines;
            }
            if let Some(vis) = find_arg(args, "visible", Some(0)) {
                crate::lower::components::lower_if_stmt_to_jsx(
                    vis,
                    &tl.body,
                    &[],
                    ctx,
                    hooks,
                    indent,
                )
            } else {
                lower_stmt_list_to_jsx(&tl.body, ctx, hooks, indent)
            }
        }
        "OptIn" | "Suppress" => Vec::new(),
        _ => lower_custom_composable_call(fn_name, args, trailing_lambda, ctx, hooks, indent),
    }
}

/// `AnimatedVisibility(visible, enter = ..., exit = ...) { ... }` as a conditional `<Box>` with
/// mount / unmount transitions (STATE_SEMANTICS.md §17.4). Without `enter` / `exit`, Compose's
/// defaults: fade in and expand, shrink and fade out. `None` when `visible` is not an argument.
fn lower_animated_visibility(
    args: &[CallArg],
    tl: &LambdaExpr,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Option<Vec<String>> {
    use crate::diag::Span;
    use crate::lower::motion;
    let vis = find_arg(args, "visible", Some(0))?;
    let default_call = |name: &str| Expr::Call {
        callee: Box::new(Expr::Ident(name.to_string(), Span::default())),
        type_args: Vec::new(),
        args: Vec::new(),
        trailing_lambda: None,
        span: Span::default(),
    };
    let enter_default = Expr::Binary {
        op: crate::ast::BinOp::Add,
        left: Box::new(default_call("fadeIn")),
        right: Box::new(default_call("expandVertically")),
        span: Span::default(),
    };
    let exit_default = Expr::Binary {
        op: crate::ast::BinOp::Add,
        left: Box::new(default_call("shrinkVertically")),
        right: Box::new(default_call("fadeOut")),
        span: Span::default(),
    };
    let enter = motion::visibility_motion(
        find_arg(args, "enter", Some(2)).unwrap_or(&enter_default),
        ctx,
        false,
    );
    let exit = motion::visibility_motion(
        find_arg(args, "exit", Some(3)).unwrap_or(&exit_default),
        ctx,
        true,
    );
    let pad = " ".repeat(indent);
    let inner = " ".repeat(indent + 2);
    let mut open = format!("{inner}<Box");
    if let Some(e) = enter.endpoints_js() {
        open.push_str(&format!(" enterFrom={e}"));
    }
    if let Some(e) = exit.endpoints_js() {
        open.push_str(&format!(" exitTo={e}"));
    }
    let transition = motion::visibility_transition(&enter, &exit);
    if !transition.is_empty() {
        open.push_str(&format!(" style={{{{ transition: '{}' }}}}", transition.join(", ")));
    }
    open.push('>');
    let body = lower_stmt_list_to_jsx(&tl.body, ctx, hooks, indent + 4);
    let mut lines = vec![open];
    lines.extend(body);
    lines.push(format!("{inner}</Box>"));
    if let Some(static_val) = crate::expr::const_fold::eval_static_bool(vis, ctx) {
        return Some(if static_val {
            lines.into_iter().map(|l| l.strip_prefix("  ").unwrap_or(&l).to_string()).collect()
        } else {
            Vec::new()
        });
    }
    let cond_js = ctx.lower_expr(vis);
    let mut out = vec![format!("{pad}{{{cond_js} && (")];
    out.extend(lines);
    out.push(format!("{pad})}}"));
    Some(out)
}

fn lower_stack_call(
    fn_name: &str,
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

    let is_row = matches!(fn_name, "Row" | "FlowRow");
    let default_tag = if is_row { "HStack" } else { "VStack" };
    let mut tag = modi.semantic_tag.as_deref().unwrap_or(default_tag).to_string();
    if modi.semantic_tag.is_none() {
        let has_vert_scroll = !is_row
            && modi
                .styles
                .iter()
                .any(|(k, v)| k == "overflowY" && matches!(v.as_str(), "'auto'" | "'scroll'"));
        let has_horiz_scroll = is_row
            && modi
                .styles
                .iter()
                .any(|(k, v)| k == "overflowX" && matches!(v.as_str(), "'auto'" | "'scroll'"));
        if has_vert_scroll {
            modi.styles.retain(|(k, _)| k != "overflowY");
            if !modi.styles.iter().any(|(k, _)| k == "flexDirection") {
                modi.styles.push(("flexDirection".to_string(), "'column'".to_string()));
            }
            tag = "ScrollView".to_string();
        } else if has_horiz_scroll {
            modi.styles.retain(|(k, _)| k != "overflowX");
            if !modi.styles.iter().any(|(k, _)| k == "flexDirection") {
                modi.styles.push(("flexDirection".to_string(), "'row'".to_string()));
            }
            tag = "ScrollView".to_string();
        }
    }

    if matches!(fn_name, "FlowRow" | "FlowColumn") {
        modi.styles.push(("flexWrap".to_string(), "'wrap'".to_string()));
    }

    for arg in args {
        match arg.name.as_deref() {
            Some("modifier") => {}
            Some("id" | "debugId") => {
                modi.attrs.push(("id".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            Some("horizontalArrangement" | "verticalArrangement") => {
                let (jc, gap) = lower_arrangement(&arg.value, ctx);
                if let Some(j) = jc {
                    modi.styles.push(("justifyContent".to_string(), j));
                }
                if let Some(g) = gap {
                    modi.styles.push(("gap".to_string(), g));
                }
            }
            Some("horizontalAlignment" | "verticalAlignment") => {
                if let Some(ai) = lower_alignment_single(&arg.value) {
                    modi.styles.push(("alignItems".to_string(), ai));
                }
            }
            Some("gap") => {
                modi.styles.push(("gap".to_string(), lower_dimension_style_val(&arg.value, ctx)));
            }
            None => {
                let (jc, gap) = lower_arrangement(&arg.value, ctx);
                if jc.is_some() || gap.is_some() {
                    if let Some(j) = jc {
                        modi.styles.push(("justifyContent".to_string(), j));
                    }
                    if let Some(g) = gap {
                        modi.styles.push(("gap".to_string(), g));
                    }
                } else if let Some(ai) = lower_alignment_single(&arg.value) {
                    modi.styles.push(("alignItems".to_string(), ai));
                }
            }
            _ => {}
        }
    }

    emit_container(&tag, &modi, trailing_lambda, ctx, hooks, indent, &pad)
}

fn lower_box_call(
    fn_name: &str,
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

    // Compose `Box`, `Card`, and `Surface` stack their children on top of each other, which is
    // `<Box>`; a plain `<div>` lays out as a block.
    let default_tag = if fn_name == "Scaffold" { "VStack" } else { "Box" };
    let tag = modi.semantic_tag.as_deref().unwrap_or(default_tag).to_string();

    for arg in args {
        match arg.name.as_deref() {
            Some("modifier") => {}
            Some("id" | "debugId") => {
                modi.attrs.push(("id".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            Some("horizontalArrangement") => {
                if !modi.styles.iter().any(|(k, _)| k == "flexDirection") {
                    modi.styles.push(("flexDirection".to_string(), "'row'".to_string()));
                }
                let (jc, gap) = lower_arrangement(&arg.value, ctx);
                if let Some(j) = jc {
                    modi.styles.push(("justifyContent".to_string(), j));
                }
                if let Some(g) = gap {
                    modi.styles.push(("gap".to_string(), g));
                }
            }
            Some("verticalArrangement") => {
                let (jc, gap) = lower_arrangement(&arg.value, ctx);
                if let Some(j) = jc {
                    modi.styles.push(("justifyContent".to_string(), j));
                }
                if let Some(g) = gap {
                    modi.styles.push(("gap".to_string(), g));
                }
            }
            Some("horizontalAlignment" | "verticalAlignment") => {
                if let Some(ai) = lower_alignment_single(&arg.value) {
                    modi.styles.push(("alignItems".to_string(), ai));
                }
            }
            Some("transform") => {
                if !modi.styles.iter().any(|(k, _)| k == "transform") {
                    modi.styles
                        .push(("transform".to_string(), quote_or_lower_str(&arg.value, ctx)));
                }
            }
            Some("color" | "backgroundColor" | "containerColor") => {
                modi.styles
                    .push(("backgroundColor".to_string(), lower_color_style_val(&arg.value, ctx)));
            }
            Some("contentColor") => {
                modi.styles.push(("color".to_string(), lower_color_style_val(&arg.value, ctx)));
            }
            Some("colors") => {
                apply_colors_defaults_expr(&arg.value, ctx, &mut modi.styles);
            }
            Some("contentPadding") => {
                apply_padding_values_expr(&arg.value, ctx, &mut modi.styles);
            }
            Some("border") => {
                if !apply_border_stroke_expr(&arg.value, None, ctx, &mut modi.styles) {
                    modi.styles.push(("border".to_string(), quote_or_lower_str(&arg.value, ctx)));
                }
            }
            Some("shape") => {
                apply_shape_radius(&arg.value, ctx, &mut modi.styles);
            }
            Some(
                name @ ("onClick" | "onTap" | "onPress" | "onDoubleTap" | "onLongPress"
                | "onDragStart" | "onDragOver" | "onDragEnd" | "onDrop"),
            ) => {
                let jsx_attr = match name {
                    "onTap" | "onPress" => "onClick",
                    other => other,
                };
                if !modi.attrs.iter().any(|(k, _)| k == jsx_attr) {
                    let handler = lower_action_handler(&arg.value, jsx_attr, ctx, hooks);
                    modi.attrs.push((jsx_attr.to_string(), format!("{{{handler}}}")));
                }
            }
            Some("contentAlignment") | None => {
                let (ai, jc) = lower_box_content_alignment(&arg.value);
                if ai.is_some() || jc.is_some() {
                    if let Some(a) = ai {
                        modi.styles.push(("alignItems".to_string(), a));
                    }
                    if let Some(j) = jc {
                        modi.styles.push(("justifyContent".to_string(), j));
                    }
                }
            }
            _ => {}
        }
    }

    if fn_name == "BoxWithConstraints" {
        let mut bw_ctx = ctx.clone();
        bw_ctx.aliases.insert("maxWidth".to_string(), "__ae_viewportWidth".to_string());
        bw_ctx.aliases.insert("maxHeight".to_string(), "__ae_viewportHeight".to_string());
        return emit_container(&tag, &modi, trailing_lambda, &bw_ctx, hooks, indent, &pad);
    }

    if fn_name == "Scaffold" {
        // A top app bar with a scroll behavior: a collapsing header (§13).
        if let Some(lines) = crate::lower::collapsing_header::lower_scaffold(
            args,
            trailing_lambda,
            &tag,
            &modi,
            ctx,
            hooks,
            indent,
        ) {
            return lines;
        }
        let mut child_lines = Vec::new();
        if let Some(Expr::Lambda(top_tl)) = find_arg(args, "topBar", None) {
            child_lines.extend(lower_stmt_list_to_jsx(&top_tl.body, ctx, hooks, indent + 2));
        }
        if let Some(tl) = trailing_lambda {
            let mut body_ctx = ctx.clone();
            if let Some(crate::ast::LambdaParam::Single(p)) = tl.params.first() {
                body_ctx.aliases.insert(p.clone(), "0".to_string());
            }
            child_lines.extend(lower_stmt_list_to_jsx(&tl.body, &body_ctx, hooks, indent + 2));
        }
        if let Some(Expr::Lambda(bot_tl)) = find_arg(args, "bottomBar", None) {
            child_lines.extend(lower_stmt_list_to_jsx(&bot_tl.body, ctx, hooks, indent + 2));
        }
        if let Some(Expr::Lambda(fab_tl)) = find_arg(args, "floatingActionButton", None) {
            child_lines.extend(lower_stmt_list_to_jsx(&fab_tl.body, ctx, hooks, indent + 2));
        }
        if child_lines.is_empty() {
            let open = format_opening_tag(&tag, &modi, true);
            return vec![format!("{pad}{open}")];
        }
        let mut out = Vec::new();
        let open = format_opening_tag(&tag, &modi, false);
        out.push(format!("{pad}{open}"));
        out.extend(child_lines);
        out.push(format!("{pad}</{tag}>"));
        return out;
    }

    emit_container(&tag, &modi, trailing_lambda, ctx, hooks, indent, &pad)
}

fn lower_spacer_call(
    args: &[CallArg],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let modi = find_arg(args, "modifier", Some(0))
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();
    let open = format_opening_tag("div", &modi, true);
    vec![format!("{pad}{open}")]
}

fn lower_form_call(
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

    for arg in args {
        let Some(name) = arg.name.as_deref() else {
            continue;
        };
        match name {
            "modifier" => {}
            "id" | "debugId" => {
                modi.attrs.push(("id".to_string(), format_jsx_attr_val(&arg.value, ctx)))
            }
            "onSubmit" => {
                let handler = lower_action_handler(&arg.value, "onSubmit", ctx, hooks);
                modi.attrs.push(("onSubmit".to_string(), format!("{{{handler}}}")));
            }
            "encType" | "enctype" => {
                modi.attrs.push(("encType".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "method" => {
                modi.attrs.push(("method".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "action" => {
                modi.attrs.push(("action".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "noValidate" | "novalidate" => {
                modi.attrs.push((
                    "noValidate".to_string(),
                    format!("{{{}}}", ctx.lower_expr(&arg.value)),
                ));
            }
            _ => {}
        }
    }

    emit_container("form", &modi, trailing_lambda, ctx, hooks, indent, &pad)
}

fn lower_nav_host_call(
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

    for (idx, arg) in args.iter().enumerate() {
        let name = arg.name.as_deref().unwrap_or(match idx {
            0 => "navController",
            1 => "startDestination",
            _ => "",
        });
        match name {
            "" | "modifier" | "navController" => {}
            "startDestination" | "initialPath" => {
                modi.attrs.push(("initialPath".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "historyMode" | "title" | "id" => {
                modi.attrs.push((name.to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            other => {
                modi.attrs.push((other.to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
        }
    }

    emit_container("Router", &modi, trailing_lambda, ctx, hooks, indent, &pad)
}

fn lower_nav_route_call(
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

    for (idx, arg) in args.iter().enumerate() {
        let name = arg.name.as_deref().unwrap_or(if idx == 0 { "route" } else { "" });
        match name {
            "modifier" | "" => {}
            "route" | "path" => {
                modi.attrs.push(("path".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "title" | "id" => {
                modi.attrs.push((name.to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            other => {
                modi.attrs.push((other.to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
        }
    }

    emit_container("Route", &modi, trailing_lambda, ctx, hooks, indent, &pad)
}

fn lower_divider_call(
    fn_name: &str,
    args: &[CallArg],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

    if fn_name != "Hr" {
        if !modi.classes.iter().any(|c| c == "divider") {
            modi.classes.push("divider".to_string());
        }
        if fn_name == "VerticalDivider" {
            if !modi.classes.iter().any(|c| c == "divider-vertical") {
                modi.classes.push("divider-vertical".to_string());
            }
            modi.attrs.push(("role".to_string(), "\"separator\"".to_string()));
            modi.attrs.push(("aria-orientation".to_string(), "\"vertical\"".to_string()));
        }
    }
    if let Some(color_expr) = find_arg(args, "color", None) {
        modi.styles.push(("backgroundColor".to_string(), lower_color_style_val(color_expr, ctx)));
    }
    if let Some(thick_expr) = find_arg(args, "thickness", None) {
        let dim_key = if fn_name == "VerticalDivider" { "width" } else { "height" };
        modi.styles.push((dim_key.to_string(), lower_dimension_style_val(thick_expr, ctx)));
    }
    if !modi.styles.iter().any(|(k, _)| k == "flexShrink" || k == "flex") {
        modi.styles.push(("flexShrink".to_string(), "0".to_string()));
    }
    if fn_name != "Hr" && !modi.styles.iter().any(|(k, _)| k.starts_with("margin")) {
        modi.styles.push(("margin".to_string(), "0".to_string()));
    }

    let open = format_opening_tag("hr", &modi, true);
    vec![format!("{pad}{open}")]
}

fn lower_dialog_call(
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

    for (idx, arg) in args.iter().enumerate() {
        let name = arg.name.as_deref().unwrap_or(if idx == 0 { "visibleKey" } else { "" });
        match name {
            "modifier" | "" => {}
            "id" | "debugId" => {
                modi.attrs.push(("id".to_string(), format_jsx_attr_val(&arg.value, ctx)))
            }
            "visibleKey" | "open" => {
                let open_val = match &arg.value {
                    Expr::StringLit(k, _) => {
                        let ident = hooks.resolve_state_ident(k);
                        format!("{{{ident}}}")
                    }
                    other => format!("{{{}}}", ctx.lower_expr(other)),
                };
                modi.attrs.push(("open".to_string(), open_val));
            }
            "ariaModal" => {
                if matches!(arg.value, Expr::BoolLit(true, _)) {
                    modi.attrs.push(("aria-modal".to_string(), "\"true\"".to_string()));
                } else {
                    modi.attrs
                        .push(("aria-modal".to_string(), format_jsx_attr_val(&arg.value, ctx)));
                }
            }
            "modal" => {
                if matches!(arg.value, Expr::BoolLit(false, _)) {
                    modi.attrs.push(("modal".to_string(), "{false}".to_string()));
                }
            }
            "dismissible" => {
                modi.attrs.push((
                    "dismissible".to_string(),
                    format!("{{{}}}", ctx.lower_expr(&arg.value)),
                ));
            }
            "backdropBlur" => {
                modi.attrs.push((
                    "backdropBlur".to_string(),
                    format!("{{{}}}", ctx.lower_expr(&arg.value)),
                ));
            }
            "onDismissRequest" | "onCancel" | "onDismiss" => {
                let handler = lower_action_handler(&arg.value, "onCancel", ctx, hooks);
                modi.attrs.push(("onCancel".to_string(), format!("{{{handler}}}")));
            }
            _ => {}
        }
    }

    emit_container("Dialog", &modi, trailing_lambda, ctx, hooks, indent, &pad)
}

fn lower_alert_dialog_call(
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

    if !modi.attrs.iter().any(|(k, _)| k == "aria-modal") {
        modi.attrs.push(("aria-modal".to_string(), "\"true\"".to_string()));
    }

    let mut icon_lam: Option<&LambdaExpr> = None;
    let mut title_lam: Option<&LambdaExpr> = None;
    let mut text_lam: Option<&LambdaExpr> = None;
    let mut confirm_lam: Option<&LambdaExpr> = None;
    let mut dismiss_lam: Option<&LambdaExpr> = None;

    for arg in args {
        let Some(name) = arg.name.as_deref() else {
            continue;
        };
        match name {
            "modifier" | "tonalElevation" | "properties" => {}
            "id" | "debugId" => {
                modi.attrs.push(("id".to_string(), format_jsx_attr_val(&arg.value, ctx)))
            }
            "visibleKey" | "open" => {
                let open_val = match &arg.value {
                    Expr::StringLit(k, _) => {
                        let ident = hooks.resolve_state_ident(k);
                        format!("{{{ident}}}")
                    }
                    other => format!("{{{}}}", ctx.lower_expr(other)),
                };
                modi.attrs.push(("open".to_string(), open_val));
            }
            "onDismissRequest" | "onCancel" | "onDismiss" => {
                let handler = lower_action_handler(&arg.value, "onCancel", ctx, hooks);
                modi.attrs.push(("onCancel".to_string(), format!("{{{handler}}}")));
            }
            "dismissible" => {
                modi.attrs.push((
                    "dismissible".to_string(),
                    format!("{{{}}}", ctx.lower_expr(&arg.value)),
                ));
            }
            "containerColor" | "backgroundColor" => {
                modi.styles
                    .push(("backgroundColor".to_string(), lower_color_style_val(&arg.value, ctx)));
            }
            "shape" => apply_shape_radius(&arg.value, ctx, &mut modi.styles),
            "icon" => {
                if let Expr::Lambda(l) = ctx.resolve_expr(&arg.value) {
                    icon_lam = Some(l);
                }
            }
            "title" => {
                if let Expr::Lambda(l) = ctx.resolve_expr(&arg.value) {
                    title_lam = Some(l);
                }
            }
            "text" => {
                if let Expr::Lambda(l) = ctx.resolve_expr(&arg.value) {
                    text_lam = Some(l);
                }
            }
            "confirmButton" => {
                if let Expr::Lambda(l) = ctx.resolve_expr(&arg.value) {
                    confirm_lam = Some(l);
                }
            }
            "dismissButton" => {
                if let Expr::Lambda(l) = ctx.resolve_expr(&arg.value) {
                    dismiss_lam = Some(l);
                }
            }
            _ => {}
        }
    }

    let has_slots = icon_lam.is_some()
        || title_lam.is_some()
        || text_lam.is_some()
        || confirm_lam.is_some()
        || dismiss_lam.is_some();
    if !has_slots {
        return emit_container("Dialog", &modi, trailing_lambda, ctx, hooks, indent, &pad);
    }

    let inner_pad = " ".repeat(indent + 2);
    let mut children = Vec::new();
    if let Some(l) = icon_lam {
        children.extend(lower_stmt_list_to_jsx(&l.body, ctx, hooks, indent + 2));
    }
    if let Some(l) = title_lam {
        children.extend(lower_stmt_list_to_jsx(&l.body, ctx, hooks, indent + 2));
    }
    if let Some(l) = text_lam {
        children.extend(lower_stmt_list_to_jsx(&l.body, ctx, hooks, indent + 2));
    }
    if dismiss_lam.is_some() || confirm_lam.is_some() {
        children.push(format!("{inner_pad}<DialogActions>"));
        if let Some(l) = dismiss_lam {
            children.extend(lower_stmt_list_to_jsx(&l.body, ctx, hooks, indent + 4));
        }
        if let Some(l) = confirm_lam {
            children.extend(lower_stmt_list_to_jsx(&l.body, ctx, hooks, indent + 4));
        }
        children.push(format!("{inner_pad}</DialogActions>"));
    }
    if let Some(tl) = trailing_lambda {
        children.extend(lower_stmt_list_to_jsx(&tl.body, ctx, hooks, indent + 2));
    }

    let mut out = Vec::new();
    let open = format_opening_tag("Dialog", &modi, children.is_empty());
    out.push(format!("{pad}{open}"));
    if !children.is_empty() {
        out.extend(children);
        out.push(format!("{pad}</Dialog>"));
    }
    out
}

fn lower_modal_navigation_drawer_call(
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let inner_pad = " ".repeat(indent + 2);
    let has_explicit_modifier = find_arg(args, "modifier", None).is_some();
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

    if !modi.styles.iter().any(|(k, _)| k == "width") {
        modi.styles.push(("width".to_string(), "'100%'".to_string()));
    }

    let mut drawer_modi = LoweredModifier::default();
    let default_dir = if matches!(ctx.layout_direction.as_deref(), Some("rtl" | "end")) {
        "\"right\""
    } else {
        "\"left\""
    };
    drawer_modi.attrs.push(("direction".to_string(), default_dir.to_string()));
    let mut drawer_content_lam: Option<&LambdaExpr> = None;
    let mut body_content_lam: Option<&LambdaExpr> = trailing_lambda;

    for (idx, arg) in args.iter().enumerate() {
        let name = arg.name.as_deref().unwrap_or(if idx == 0 { "drawerContent" } else { "" });
        match name {
            "drawerContent" => {
                if let Expr::Lambda(l) = ctx.resolve_expr(&arg.value) {
                    drawer_content_lam = Some(l);
                }
            }
            "content" => {
                if let Expr::Lambda(l) = ctx.resolve_expr(&arg.value) {
                    body_content_lam = Some(l);
                }
            }
            "drawerState" | "open" | "visibleKey" => {
                let open_val = format_drawer_open_attr(&arg.value, ctx, hooks);
                drawer_modi.attrs.push(("open".to_string(), open_val));
            }
            "anchor" | "direction" | "side" => {
                let dir = extract_string_or_enum_lower(&arg.value)
                    .map(|s| format!("\"{s}\""))
                    .unwrap_or_else(|| format_jsx_attr_val(&arg.value, ctx));
                drawer_modi.attrs.retain(|(k, _)| k != "direction");
                drawer_modi.attrs.push(("direction".to_string(), dir));
            }
            "scrimColor" | "modifier" | "gesturesEnabled" => {}
            _ => {}
        }
    }

    let body_is_empty = body_content_lam.is_none_or(|bl| bl.body.is_empty());
    if body_is_empty && !has_explicit_modifier {
        if let Some(dc) = drawer_content_lam {
            let drawer_children = lower_stmt_list_to_jsx(&dc.body, ctx, hooks, indent + 2);
            let d_open = format_opening_tag("Drawer", &drawer_modi, drawer_children.is_empty());
            let mut out = vec![format!("{pad}{d_open}")];
            if !drawer_children.is_empty() {
                out.extend(drawer_children);
                out.push(format!("{pad}</Drawer>"));
            }
            return out;
        }
    }

    let mut out = Vec::new();
    let open = format_opening_tag("VStack", &modi, false);
    out.push(format!("{pad}{open}"));
    if let Some(dc) = drawer_content_lam {
        let drawer_children = lower_stmt_list_to_jsx(&dc.body, ctx, hooks, indent + 4);
        let d_open = format_opening_tag("Drawer", &drawer_modi, drawer_children.is_empty());
        out.push(format!("{inner_pad}{d_open}"));
        if !drawer_children.is_empty() {
            out.extend(drawer_children);
            out.push(format!("{inner_pad}</Drawer>"));
        }
    }
    if let Some(bl) = body_content_lam {
        out.extend(lower_stmt_list_to_jsx(&bl.body, ctx, hooks, indent + 2));
    }
    out.push(format!("{pad}</VStack>"));
    out
}

fn format_drawer_open_attr(expr: &Expr, ctx: &ExprLowerContext, hooks: &ExtractedHooks) -> String {
    match expr {
        Expr::StringLit(k, _) => {
            let ident = hooks.resolve_state_ident(k);
            return format!("{{{ident}}}");
        }
        Expr::Ident(id, _) if hooks.var_to_state_ident.contains_key(id) => {
            return format!("{{{}}}", ctx.lower_expr(expr));
        }
        _ => {}
    }
    let resolved = ctx.resolve_expr(expr);
    if let Expr::Call { callee, args, .. } = resolved {
        let cname = match callee.as_ref() {
            Expr::Ident(n, _) | Expr::Member { name: n, .. } => n.as_str(),
            _ => "",
        };
        if matches!(cname, "DrawerState" | "rememberDrawerState") {
            if let Some(init_arg) = find_arg(args, "initialValue", Some(0)) {
                return format!("{{{}}}", lower_drawer_value_bool_expr(init_arg, ctx));
            }
            return "{false}".to_string();
        }
    }
    format!("{{{}}}", lower_drawer_value_bool_expr(resolved, ctx))
}

fn lower_drawer_value_bool_expr(expr: &Expr, ctx: &ExprLowerContext) -> String {
    let res = ctx.resolve_expr(expr);
    match res {
        Expr::Member { name, .. } if name == "Open" => "true".to_string(),
        Expr::Member { name, .. } if name == "Closed" => "false".to_string(),
        Expr::IfExpr { cond, then_branch, else_branch, .. } => {
            let t_open = then_branch.last().and_then(|s| match s {
                Stmt::Expr(Expr::Member { name, .. }) if name == "Open" => Some(true),
                Stmt::Expr(Expr::Member { name, .. }) if name == "Closed" => Some(false),
                _ => None,
            });
            let e_open = else_branch.last().and_then(|s| match s {
                Stmt::Expr(Expr::Member { name, .. }) if name == "Open" => Some(true),
                Stmt::Expr(Expr::Member { name, .. }) if name == "Closed" => Some(false),
                _ => None,
            });
            match (t_open, e_open) {
                (Some(true), Some(false)) => ctx.lower_expr(cond),
                (Some(false), Some(true)) => format!("!({})", ctx.lower_expr(cond)),
                (Some(b), Some(b2)) if b == b2 => b.to_string(),
                _ => ctx.lower_expr(res),
            }
        }
        other => ctx.lower_expr(other),
    }
}

fn lower_drawer_sheet_call(
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();
    if !modi.styles.iter().any(|(k, _)| k.starts_with("padding")) {
        modi.styles.push(("padding".to_string(), "16".to_string()));
    }
    if !modi.styles.iter().any(|(k, _)| k == "gap") {
        modi.styles.push(("gap".to_string(), "8".to_string()));
    }
    emit_container("VStack", &modi, trailing_lambda, ctx, hooks, indent, &pad)
}

fn lower_navigation_drawer_item_call(
    args: &[CallArg],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();
    if !modi.styles.iter().any(|(k, _)| k == "width") {
        modi.styles.push(("width".to_string(), "'100%'".to_string()));
    }
    if !modi.styles.iter().any(|(k, _)| k == "justifyContent") {
        modi.styles.push(("justifyContent".to_string(), "'flex-start'".to_string()));
    }

    let mut label_expr: Option<&Expr> = None;
    let mut icon_expr: Option<&Expr> = None;
    for arg in args {
        let Some(name) = arg.name.as_deref() else {
            continue;
        };
        match name {
            "selected" => {
                if matches!(ctx.resolve_expr(&arg.value), Expr::BoolLit(true, _)) {
                    modi.attrs.push(("variant".to_string(), "\"secondary\"".to_string()));
                } else if matches!(ctx.resolve_expr(&arg.value), Expr::BoolLit(false, _)) {
                    modi.attrs.push(("variant".to_string(), "\"ghost\"".to_string()));
                } else {
                    let s_js = ctx.lower_expr(&arg.value);
                    modi.attrs.push((
                        "variant".to_string(),
                        format!("{{({s_js}) ? 'secondary' : 'ghost'}}"),
                    ));
                }
            }
            "onClick" => {
                let handler = lower_action_handler(&arg.value, "onClick", ctx, hooks);
                modi.attrs.push(("onClick".to_string(), format!("{{{handler}}}")));
            }
            "label" => label_expr = Some(&arg.value),
            "icon" => icon_expr = Some(&arg.value),
            _ => {}
        }
    }
    if !modi.attrs.iter().any(|(k, _)| k == "variant") {
        modi.attrs.push(("variant".to_string(), "\"ghost\"".to_string()));
    }

    if icon_expr.is_none() {
        if let Some(le) = label_expr {
            if let Some(text_e) = extract_text_slot_expr(ctx.resolve_expr(le)) {
                let inline = format_inline_text_expr(text_e, ctx);
                let open = format_opening_tag("Button", &modi, false);
                return vec![format!("{pad}{open}{inline}</Button>")];
            }
        }
    }

    let mut children = Vec::new();
    if let Some(ie) = icon_expr {
        if let Expr::Lambda(l) = ctx.resolve_expr(ie) {
            children.extend(lower_stmt_list_to_jsx(&l.body, ctx, hooks, indent + 2));
        }
    }
    if let Some(le) = label_expr {
        if let Expr::Lambda(l) = ctx.resolve_expr(le) {
            children.extend(lower_stmt_list_to_jsx(&l.body, ctx, hooks, indent + 2));
        }
    }
    let open = format_opening_tag("Button", &modi, children.is_empty());
    let mut out = vec![format!("{pad}{open}")];
    if !children.is_empty() {
        out.extend(children);
        out.push(format!("{pad}</Button>"));
    }
    out
}

/// `BottomSheet` / `ModalBottomSheet`: a dialog presented as a sheet
/// (`<BottomSheet>`), open while `visibleKey` (or `open`) holds. Swiping it
/// down, the scrim and back write `false` to that key.
fn lower_bottom_sheet_call(
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();
    let mut has_detents = false;
    let mut has_drag_indicator = false;
    let mut drag_handle_indicator: Option<bool> = None;
    let mut sheet_state_detents: Option<&'static str> = None;
    for (idx, arg) in args.iter().enumerate() {
        let name = arg.name.as_deref().unwrap_or(if idx == 0 { "visibleKey" } else { "" });
        match name {
            "id" | "debugId" => {
                modi.attrs.push(("id".to_string(), format_jsx_attr_val(&arg.value, ctx)))
            }
            "visibleKey" | "open" => {
                let open_val = match &arg.value {
                    Expr::StringLit(k, _) => {
                        let ident = hooks.resolve_state_ident(k);
                        format!("{{{ident}}}")
                    }
                    other => format!("{{{}}}", ctx.lower_expr(other)),
                };
                modi.attrs.push(("open".to_string(), open_val));
            }
            "modal" | "dismissible" | "peekFraction" | "scrimOpacity"
            | "backgroundInteractionUpTo" => {
                modi.attrs.push((name.to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value))));
            }
            "detents" => {
                has_detents = true;
                modi.attrs.push(("detents".to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value))));
            }
            "detentKey" => {
                modi.attrs.push(("detentKey".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "dragIndicator" => {
                has_drag_indicator = true;
                modi.attrs.push(("dragIndicator".to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value))));
            }
            "dragHandle" => {
                drag_handle_indicator = Some(!matches!(arg.value, Expr::NullLit(_)));
            }
            "sheetState" => {
                if let Expr::Call { callee, args: state_args, .. } = &arg.value {
                    if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "rememberModalBottomSheetState")
                    {
                        let skip_partial = find_arg(state_args, "skipPartiallyExpanded", Some(0))
                            .is_some_and(|e| matches!(e, Expr::BoolLit(true, _)));
                        sheet_state_detents = Some(if skip_partial { "{[1]}" } else { "{[0.5, 1]}" });
                    }
                }
            }
            "onDismissRequest" | "onCancel" | "onDismiss" => {
                let handler = lower_action_handler(&arg.value, "onCancel", ctx, hooks);
                modi.attrs.push(("onCancel".to_string(), format!("{{{handler}}}")));
            }
            _ => {}
        }
    }
    if !has_detents {
        if let Some(detents) = sheet_state_detents {
            modi.attrs.push(("detents".to_string(), detents.to_string()));
        }
    }
    if !has_drag_indicator {
        if let Some(show) = drag_handle_indicator {
            modi.attrs.push(("dragIndicator".to_string(), format!("{{{show}}}")));
        }
    }
    // A stock `ModalBottomSheet` is shown whenever it is composed (`if (open) { ... }`).
    if !modi.attrs.iter().any(|(k, _)| k == "open") {
        modi.attrs.push(("open".to_string(), "{true}".to_string()));
    }
    emit_container("BottomSheet", &modi, trailing_lambda, ctx, hooks, indent, &pad)
}

/// `TabRow(selectedTabIndex = i) { Tab(...) ... }` (and the Material 3
/// `PrimaryTabRow` family): a `<TabList>` of the tabs in its lambda. The
/// panels are the screen's own `when (i)`, as in Compose.
fn lower_tab_row_call(
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();
    if let Some(id) = find_arg(args, "id", None) {
        modi.attrs.push(("id".to_string(), format_jsx_attr_val(id, ctx)));
    }
    if !modi.styles.iter().any(|(k, _)| k == "width") {
        modi.styles.push(("width".to_string(), "'100%'".to_string()));
    }
    emit_container("TabList", &modi, trailing_lambda, ctx, hooks, indent, &pad)
}

/// `Tab(selected = ..., onClick = { ... }, text = { Text("A") })`: a
/// `<Tab selected onClick>` whose label is the `text` lambda (or the
/// trailing content lambda).
fn lower_tab_call(
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();
    let mut label: Option<&LambdaExpr> = None;
    for (idx, arg) in args.iter().enumerate() {
        let name = arg.name.as_deref().unwrap_or(match idx {
            0 => "selected",
            1 => "onClick",
            _ => "",
        });
        match name {
            "id" | "debugId" => {
                modi.attrs.push(("id".to_string(), format_jsx_attr_val(&arg.value, ctx)))
            }
            "selected" => modi
                .attrs
                .push(("selected".to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value)))),
            "onClick" => {
                let handler = lower_action_handler(&arg.value, "onClick", ctx, hooks);
                modi.attrs.push(("onClick".to_string(), format!("{{{handler}}}")));
            }
            "enabled" => {
                if let Expr::BoolLit(false, _) = &arg.value {
                    modi.attrs.push(("disabled".to_string(), "{true}".to_string()));
                } else if !matches!(arg.value, Expr::BoolLit(true, _)) {
                    modi.attrs.push((
                        "disabled".to_string(),
                        format!("{{!({})}}", ctx.lower_expr(&arg.value)),
                    ));
                }
            }
            "text" => {
                if let Expr::Lambda(l) = &arg.value {
                    label = Some(l);
                }
            }
            _ => {}
        }
    }
    emit_container("Tab", &modi, label.or(trailing_lambda), ctx, hooks, indent, &pad)
}

fn lower_suspense_or_boundary_call(
    fn_name: &str,
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

    if let Some(fb_arg) = find_arg(args, "fallback", None) {
        if let Expr::Lambda(fl) = fb_arg {
            let fb_lines = lower_stmt_list_to_jsx(&fl.body, ctx, hooks, 0);
            let fb_joined = fb_lines.iter().map(|s| s.trim()).collect::<Vec<_>>().join("\n");
            modi.attrs.push(("fallback".to_string(), format!("{{{fb_joined}}}")));
        }
    }

    let Some(tl) = trailing_lambda else {
        let open = format_opening_tag(fn_name, &modi, true);
        return vec![format!("{pad}{open}")];
    };

    let mut fallback_body: Option<&[Stmt]> = None;
    let mut child_stmts = Vec::new();
    for stmt in &tl.body {
        if let Stmt::Expr(Expr::Call { callee, trailing_lambda: Some(fb_tl), .. }) = stmt {
            if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Fallback") {
                fallback_body = Some(&fb_tl.body);
                continue;
            }
        }
        child_stmts.push(stmt.clone());
    }

    if let Some(fb_stmts) = fallback_body {
        let fb_lines = lower_stmt_list_to_jsx(fb_stmts, ctx, hooks, 0);
        let fb_joined = fb_lines.iter().map(|s| s.trim()).collect::<Vec<_>>().join("\n");
        modi.attrs.push(("fallback".to_string(), format!("{{{fb_joined}}}")));
    }

    let mut out = Vec::new();
    let open = format_opening_tag(fn_name, &modi, false);
    out.push(format!("{pad}{open}"));
    out.extend(lower_stmt_list_to_jsx(&child_stmts, ctx, hooks, indent + 2));
    out.push(format!("{pad}</{fn_name}>"));
    out
}

fn lower_lazy_view_call(
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

    for (idx, arg) in args.iter().enumerate() {
        let name = arg.name.as_deref().unwrap_or(if idx == 0 { "lazyTargetUrl" } else { "" });
        if matches!(name, "lazyTargetUrl" | "src" | "url") {
            modi.attrs.push(("lazyTargetUrl".to_string(), format_jsx_attr_val(&arg.value, ctx)));
        }
    }

    emit_container("LazyView", &modi, trailing_lambda, ctx, hooks, indent, &pad)
}

/// The Material type role a `Text(style = ...)` names: `MaterialTheme.typography.headlineMedium`
/// (or `AetherTheme.typography.*`, or either with `.copy(...)`) -> `"headlineMedium"`.
fn typography_role<'a>(expr: &'a Expr, ctx: &'a ExprLowerContext) -> Option<&'a str> {
    match ctx.resolve_expr(expr) {
        Expr::Member { target, name, .. } => match ctx.resolve_expr(target) {
            Expr::Member { name: scope, .. } if scope == "typography" => Some(name.as_str()),
            _ => None,
        },
        Expr::Call { callee, .. } => match callee.as_ref() {
            Expr::Member { target, name, .. } if name == "copy" => typography_role(target, ctx),
            _ => None,
        },
        _ => None,
    }
}

/// The heading level a Material type role stands for. The display roles are the screen's
/// hero text and `headlineLarge` its title (`h1`); the smaller headlines and titles step down
/// one level each (`headlineMedium` `h2` ... `titleSmall` `h6`). Body and label roles are not
/// headings.
fn heading_tag_for_typography_role(role: &str) -> Option<&'static str> {
    Some(match role {
        "displayLarge" | "displayMedium" | "displaySmall" | "headlineLarge" => "h1",
        "headlineMedium" => "h2",
        "headlineSmall" => "h3",
        "titleLarge" => "h4",
        "titleMedium" => "h5",
        "titleSmall" => "h6",
        _ => return None,
    })
}

fn is_heading_tag(tag: &str) -> bool {
    matches!(tag, "h1" | "h2" | "h3" | "h4" | "h5" | "h6")
}

fn lower_text_call(
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

    // A Material type role names a heading level (`headlineMedium` -> `h2`); a bare
    // `semantics { heading() }` is an `h2`. Any other `Text` is a `span`.
    let style_arg = find_arg(args, "style", None);
    let role_name = style_arg.and_then(|e| typography_role(e, ctx));
    let role_heading = role_name.and_then(heading_tag_for_typography_role);
    let tag = match (modi.semantic_tag.as_deref(), role_heading) {
        (Some(t), Some(h)) if is_heading_tag(t) => h.to_string(),
        (Some(t), _) => t.to_string(),
        (None, Some(h)) => h.to_string(),
        (None, None) => "span".to_string(),
    };

    if let Some(style_expr) = style_arg {
        apply_text_style_expr(style_expr, ctx, &mut modi.classes, &mut modi.styles);
    }

    let mut text_expr: Option<&Expr> = None;
    for (idx, arg) in args.iter().enumerate() {
        let name = arg.name.as_deref().unwrap_or(if idx == 0 { "text" } else { "" });
        match name {
            "modifier" | "style" | "" => {}
            "text" | "value" => text_expr = Some(&arg.value),
            "id" | "debugId" => {
                modi.attrs.push(("id".to_string(), format_jsx_attr_val(&arg.value, ctx)))
            }
            "dir" => {
                modi.attrs.push(("dir".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "lang" => {
                modi.attrs.push(("lang".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "color" => {
                modi.styles.push(("color".to_string(), lower_color_style_val(&arg.value, ctx)));
                // `Text(color = c)` with `val c by animateColorAsState(...)`: a color transition
                // track (STATE_SEMANTICS.md §17.3).
                if let Some(spec) =
                    crate::lower::motion::animated_values_in(std::slice::from_ref(arg), None, ctx)
                        .first()
                {
                    crate::lower::motion::push_transition(&mut modi.styles, &spec.css_entry("color"));
                }
            }
            "fontSize" => {
                modi.styles
                    .push(("fontSize".to_string(), lower_dimension_style_val(&arg.value, ctx)));
            }
            "fontWeight" => {
                modi.styles
                    .push(("fontWeight".to_string(), lower_font_weight_style_val(&arg.value, ctx)));
            }
            "fontStyle" => {
                modi.styles.push(("fontStyle".to_string(), lower_font_style_val(&arg.value, ctx)));
            }
            "fontFamily" => {
                modi.styles.push(("fontFamily".to_string(), quote_or_lower_str(&arg.value, ctx)));
            }
            "lineHeight" => {
                modi.styles
                    .push(("lineHeight".to_string(), lower_dimension_style_val(&arg.value, ctx)));
            }
            "letterSpacing" => {
                modi.styles.push((
                    "letterSpacing".to_string(),
                    lower_dimension_style_val(&arg.value, ctx),
                ));
            }
            "textAlign" => {
                modi.styles.push(("textAlign".to_string(), lower_text_align_val(&arg.value, ctx)));
            }
            "textDecoration" => {
                modi.styles.push((
                    "textDecoration".to_string(),
                    lower_text_decoration_val(&arg.value, ctx),
                ));
            }
            "maxLines" => {
                let v = ctx.lower_expr(&arg.value);
                modi.styles.push(("maxLines".to_string(), v.clone()));
                if v == "1" && !modi.styles.iter().any(|(k, _)| k == "whiteSpace") {
                    modi.styles.push(("whiteSpace".to_string(), "'nowrap'".to_string()));
                }
            }
            "overflow" => {
                if let Some(ov) = extract_string_or_enum_lower(&arg.value) {
                    // `TextOverflow.StartEllipsis` / `MiddleEllipsis` (single line) truncate at
                    // the start / middle.
                    if let Some(at) =
                        ov.strip_suffix("ellipsis").filter(|at| matches!(*at, "start" | "middle"))
                    {
                        modi.styles.push(("textTruncation".to_string(), format!("'{at}'")));
                    }
                    if ov.contains("ellipsis") {
                        modi.styles.push(("textOverflow".to_string(), "'ellipsis'".to_string()));
                        if !modi.styles.iter().any(|(k, _)| k == "overflow") {
                            modi.styles.push(("overflow".to_string(), "'hidden'".to_string()));
                        }
                    } else if ov.contains("clip") {
                        modi.styles.push(("textOverflow".to_string(), "'clip'".to_string()));
                    }
                }
            }
            // `autoSize = TextAutoSize.StepBased(minFontSize = 12.sp, maxFontSize = 16.sp,
            // stepSize = 1.sp)`: shrink from the maximum until the text fits its `maxLines`.
            "autoSize" => {
                if let Some(range) = text_auto_size_range(&arg.value, ctx) {
                    modi.styles.push(("autoSize".to_string(), format!("'{range}'")));
                }
            }
            "softWrap" => {
                if matches!(ctx.resolve_expr(&arg.value), Expr::BoolLit(false, _)) {
                    modi.styles.push(("whiteSpace".to_string(), "'nowrap'".to_string()));
                }
            }
            _ => {}
        }
    }

    // Clamp implicit `lineHeight` when a direct single-line `Text` sits inside a tight
    // ink/cap-height calibrated container (e.g. `Row(Modifier.height(15.dp))` around `17.sp` text)
    // so unclipped text struts do not protrude into adjacent siblings (`AE6104`).
    let has_line_height = modi.styles.iter().any(|(k, _)| k == "lineHeight")
        || role_name.and_then(typography_role_class).is_some();
    let has_multi_lines =
        modi.styles.iter().rev().find(|(k, _)| k == "maxLines").is_some_and(|(_, v)| v != "1");
    let has_own_height = modi.styles.iter().any(|(k, _)| k == "height");
    let has_newline = text_expr.is_some_and(|te| expr_has_explicit_newline(te, ctx));
    if !has_line_height && !has_multi_lines && !has_own_height && !has_newline {
        let font_size = extract_numeric_style_val(&modi.styles, "fontSize").unwrap_or(14.0);
        let own_chrome_v =
            extract_vertical_padding_sum(&modi.styles) + extract_vertical_border_sum(&modi.styles);
        if let Some(tight_h) = ctx.tight_container_height {
            let avail_h = tight_h - own_chrome_v;
            if avail_h > 0.0 && avail_h >= font_size * 0.70 && avail_h < font_size * 1.25 {
                modi.styles.push(("lineHeight".to_string(), crate::expr::format_float(avail_h)));
            }
        } else if let Some(scale) = ctx.tight_line_height_scale {
            let lh = ((font_size * scale + 1e-9) * 100.0).floor() / 100.0;
            if lh > 0.0 {
                modi.styles.push(("lineHeight".to_string(), crate::expr::format_float(lh)));
            }
        }
    }

    // A Compose `Text` has no margin, but a heading or `<p>` gets the base sheet's. When the
    // text is styled inline (`modi.styles` non-empty) and neither an explicit `margin` nor a
    // stylesheet class (which may set its own margin) applies, reset it to `margin: 0`.
    if (tag == "p" || matches!(tag.as_str(), "h1" | "h2" | "h3" | "h4" | "h5" | "h6"))
        && !modi.styles.is_empty()
        && !modi.styles.iter().any(|(k, _)| k.starts_with("margin"))
        && modi.classes.is_empty()
    {
        modi.styles.push(("margin".to_string(), "0".to_string()));
    }

    if let Some(te) = text_expr {
        let resolved_te = ctx.resolve_expr(te);
        if is_annotated_string_resource_call(resolved_te) {
            if let Some(trans_jsx) = lower_annotated_string_to_trans_jsx(resolved_te, ctx) {
                let open = format_opening_tag(&tag, &modi, false);
                return vec![format!("{pad}{open}{trans_jsx}</{tag}>")];
            }
        }
        if matches!(tag.as_str(), "span" | "a") {
            if let Some(standalone_link) =
                try_lower_standalone_annotated_link(resolved_te, &mut modi, ctx, hooks)
            {
                let open = format_opening_tag("a", &modi, false);
                return vec![format!("{pad}{open}{standalone_link}</a>")];
            }
        }
        if let Some(annotated_jsx) = try_lower_build_annotated_string(resolved_te, ctx, hooks) {
            let open = format_opening_tag(&tag, &modi, false);
            return vec![format!("{pad}{open}{annotated_jsx}</{tag}>")];
        }
        let inline_content = format_inline_text_expr(te, ctx);
        let open = format_opening_tag(&tag, &modi, false);
        return vec![format!("{pad}{open}{inline_content}</{tag}>")];
    }

    if let Some(tl) = trailing_lambda {
        // Inline rich text children inside `Text { ... }` or `Paragraph { ... }`
        if let Some(inline_children) = try_lower_inline_rich_children(&tl.body, ctx, hooks) {
            let open = format_opening_tag(&tag, &modi, false);
            return vec![format!("{pad}{open}{inline_children}</{tag}>")];
        }
        return emit_container(&tag, &modi, Some(tl), ctx, hooks, indent, &pad);
    }

    let open = format_opening_tag(&tag, &modi, true);
    vec![format!("{pad}{open}")]
}

fn try_lower_inline_rich_children(
    stmts: &[Stmt],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
) -> Option<String> {
    let mut parts = Vec::new();
    for stmt in stmts {
        let Stmt::Expr(Expr::Call { callee, args, trailing_lambda: None, .. }) = stmt else {
            return None;
        };
        let Expr::Ident(cname, _) = callee.as_ref() else {
            return None;
        };
        if cname != "Text" {
            return None;
        }
        let text_arg = find_arg(args, "text", Some(0))?;
        let content = format_inline_text_expr(text_arg, ctx);
        let has_modifier = find_arg(args, "modifier", None).is_some();
        if !has_modifier && args.len() == 1 {
            parts.push(content);
        } else {
            let sub_lines = lower_text_call(args, None, ctx, hooks, 0);
            parts.push(sub_lines.join(""));
        }
    }
    Some(parts.join(""))
}

#[derive(Default)]
struct LoweredLinkAnnotation {
    href: Option<String>,
    on_click: Option<String>,
    classes: Vec<String>,
    styles: Vec<(String, String)>,
}

fn try_lower_standalone_annotated_link(
    expr: &Expr,
    modi: &mut LoweredModifier,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
) -> Option<String> {
    let Expr::Call { callee, trailing_lambda: Some(tl), .. } = ctx.resolve_expr(expr) else {
        return None;
    };
    let is_builder = match callee.as_ref() {
        Expr::Ident(n, _) => n == "buildAnnotatedString",
        Expr::Member { name, .. } => name == "buildAnnotatedString",
        _ => false,
    };
    if !is_builder {
        return None;
    }

    let mut local_ctx = ctx.clone();
    let mut with_link_call: Option<(&[CallArg], &LambdaExpr)> = None;
    for stmt in &tl.body {
        match stmt {
            Stmt::Prop(prop) => {
                if let Some(init) = &prop.init {
                    let val_js = local_ctx.lower_expr(init);
                    local_ctx.local_vars.remove(&prop.name);
                    local_ctx.aliases.insert(prop.name.clone(), val_js);
                    local_ctx
                        .expr_aliases
                        .insert(prop.name.clone(), local_ctx.resolve_expr(init).clone());
                }
            }
            Stmt::Expr(Expr::Call { callee, args, trailing_lambda: Some(link_tl), .. }) => {
                let fn_name = match callee.as_ref() {
                    Expr::Ident(n, _) | Expr::Member { name: n, .. } => n.as_str(),
                    _ => "",
                };
                if fn_name != "withLink" || with_link_call.is_some() {
                    return None;
                }
                with_link_call = Some((args, link_tl));
            }
            _ => return None,
        }
    }

    let (link_args, link_tl) = with_link_call?;
    let link_expr = find_arg(link_args, "link", Some(0))?;
    let parsed_link = extract_link_annotation(link_expr, &local_ctx, hooks)?;
    if parsed_link.href.is_none() && parsed_link.on_click.is_none() {
        return None;
    }

    let inner = lower_annotated_string_stmts(&link_tl.body, &local_ctx, hooks)?;
    for cls in parsed_link.classes {
        if !modi.classes.contains(&cls) {
            modi.classes.push(cls);
        }
    }
    for (sk, sv) in parsed_link.styles {
        modi.styles.retain(|(k, _)| k != &sk);
        modi.styles.push((sk, sv));
    }
    if let Some(href) = parsed_link.href {
        if !modi.attrs.iter().any(|(k, _)| k == "href") {
            modi.attrs.push(("href".to_string(), href));
        }
    }
    if let Some(on_click) = parsed_link.on_click {
        if !modi.attrs.iter().any(|(k, _)| k == "onClick") {
            modi.attrs.push(("onClick".to_string(), on_click));
        }
    }
    Some(inner)
}

fn try_lower_build_annotated_string(
    expr: &Expr,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
) -> Option<String> {
    let Expr::Call { callee, trailing_lambda: Some(tl), .. } = ctx.resolve_expr(expr) else {
        return None;
    };
    let is_builder = match callee.as_ref() {
        Expr::Ident(n, _) => n == "buildAnnotatedString",
        Expr::Member { name, .. } => name == "buildAnnotatedString",
        _ => false,
    };
    if !is_builder {
        return None;
    }
    lower_annotated_string_stmts(&tl.body, ctx, hooks)
}

fn lower_annotated_string_stmts(
    stmts: &[Stmt],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
) -> Option<String> {
    let mut parts = Vec::new();
    let mut local_ctx = ctx.clone();
    let mut style_stack: Vec<(String, String)> = Vec::new();

    for stmt in stmts {
        match stmt {
            Stmt::Prop(prop) => {
                if let Some(init) = &prop.init {
                    let val_js = local_ctx.lower_expr(init);
                    local_ctx.local_vars.remove(&prop.name);
                    local_ctx.aliases.insert(prop.name.clone(), val_js);
                    local_ctx
                        .expr_aliases
                        .insert(prop.name.clone(), local_ctx.resolve_expr(init).clone());
                }
            }
            Stmt::If { cond, then_branch, else_branch, .. } => {
                if let Some(b) = crate::expr::const_fold::eval_static_bool(cond, &local_ctx) {
                    let branch = if b { then_branch } else { else_branch };
                    if let Some(s) = lower_annotated_string_stmts(branch, &local_ctx, hooks) {
                        parts.push(s);
                    }
                    continue;
                }
                let cond_js = local_ctx.lower_expr(cond);
                let then_jsx = lower_annotated_string_stmts(then_branch, &local_ctx, hooks)?;
                let wrap_inline = |s: &str| {
                    if s.starts_with('<') {
                        s.to_string()
                    } else {
                        format!("<span>{s}</span>")
                    }
                };
                if else_branch.is_empty() {
                    parts.push(format!("{{{cond_js} && {}}}", wrap_inline(&then_jsx)));
                } else {
                    let else_jsx = lower_annotated_string_stmts(else_branch, &local_ctx, hooks)?;
                    parts.push(format!(
                        "{{{cond_js} ? {} : {}}}",
                        wrap_inline(&then_jsx),
                        wrap_inline(&else_jsx)
                    ));
                }
            }
            Stmt::Expr(Expr::Call { callee, args, trailing_lambda, .. }) => {
                let fn_name = match callee.as_ref() {
                    Expr::Ident(n, _) | Expr::Member { name: n, .. } => n.as_str(),
                    _ => "",
                };
                match fn_name {
                    "append" => {
                        if let Some(a) = args.first() {
                            parts.push(format_inline_text_expr(&a.value, &local_ctx));
                        }
                    }
                    "appendLine" => {
                        if let Some(a) = args.first() {
                            parts.push(format_inline_text_expr(&a.value, &local_ctx));
                        }
                        parts.push("{\"\\n\"}".to_string());
                    }
                    "withStyle" => {
                        let tl = trailing_lambda.as_deref()?;
                        let inner = lower_annotated_string_stmts(&tl.body, &local_ctx, hooks)?;
                        let style_arg = find_arg(args, "style", Some(0));
                        let (open, close) = style_arg
                            .map(|e| format_span_style_tags(e, &local_ctx))
                            .unwrap_or_else(|| ("<span>".to_string(), "</span>".to_string()));
                        parts.push(format!("{open}{inner}{close}"));
                    }
                    "withLink" => {
                        let tl = trailing_lambda.as_deref()?;
                        let inner = lower_annotated_string_stmts(&tl.body, &local_ctx, hooks)?;
                        let mut a_modi = LoweredModifier::default();
                        if let Some(parsed) = find_arg(args, "link", Some(0))
                            .and_then(|e| extract_link_annotation(e, &local_ctx, hooks))
                        {
                            a_modi.classes = parsed.classes;
                            a_modi.styles = parsed.styles;
                            if let Some(href) = parsed.href {
                                a_modi.attrs.push(("href".to_string(), href));
                            }
                            if let Some(on_click) = parsed.on_click {
                                a_modi.attrs.push(("onClick".to_string(), on_click));
                            }
                        }
                        let open = format_opening_tag("a", &a_modi, false);
                        parts.push(format!("{open}{inner}</a>"));
                    }
                    "pushStyle" => {
                        let style_arg = find_arg(args, "style", Some(0));
                        let pair = style_arg
                            .map(|e| format_span_style_tags(e, &local_ctx))
                            .unwrap_or_else(|| ("<span>".to_string(), "</span>".to_string()));
                        parts.push(pair.0.clone());
                        style_stack.push(pair);
                    }
                    "pushStringAnnotation" | "pushLink" => {
                        let href_attr = find_arg(args, "annotation", Some(1))
                            .or_else(|| find_arg(args, "url", Some(0)))
                            .map(|e| format!(" href={}", format_jsx_attr_val(e, &local_ctx)))
                            .unwrap_or_default();
                        let open = format!("<a{href_attr}>");
                        parts.push(open.clone());
                        style_stack.push((open, "</a>".to_string()));
                    }
                    "pop" => {
                        if let Some((_, close)) = style_stack.pop() {
                            parts.push(close);
                        }
                    }
                    _ => return None,
                }
            }
            _ => return None,
        }
    }
    while let Some((_, close)) = style_stack.pop() {
        parts.push(close);
    }
    Some(parts.join(""))
}

fn extract_link_annotation(
    expr: &Expr,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
) -> Option<LoweredLinkAnnotation> {
    let Expr::Call { callee, args, trailing_lambda, .. } = ctx.resolve_expr(expr) else {
        return None;
    };
    let name = match callee.as_ref() {
        Expr::Ident(n, _) | Expr::Member { name: n, .. } => n.as_str(),
        _ => "",
    };
    let mut out = LoweredLinkAnnotation::default();
    match name {
        "Url" => {
            out.href = find_arg(args, "url", Some(0)).map(|u| format_jsx_attr_val(u, ctx));
            if let Some(styles_expr) = find_arg(args, "styles", Some(1)) {
                apply_text_link_styles(styles_expr, ctx, &mut out.classes, &mut out.styles);
            }
            let listener_expr = find_arg(args, "linkInteractionListener", Some(2));
            if let Some(handler) = extract_link_interaction_listener(
                listener_expr,
                trailing_lambda.as_deref(),
                ctx,
                hooks,
            ) {
                out.on_click = Some(format!("{{{handler}}}"));
            }
            Some(out)
        }
        "Clickable" => {
            if let Some(styles_expr) = find_arg(args, "styles", None) {
                apply_text_link_styles(styles_expr, ctx, &mut out.classes, &mut out.styles);
            } else if let Some(pos1) = args.get(1).filter(|a| a.name.is_none()) {
                if !is_link_listener_arg(&pos1.value, ctx) {
                    apply_text_link_styles(&pos1.value, ctx, &mut out.classes, &mut out.styles);
                }
            }
            let listener_expr = find_arg(args, "linkInteractionListener", None).or_else(|| {
                args.iter()
                    .skip(1)
                    .find(|a| a.name.is_none() && is_link_listener_arg(&a.value, ctx))
                    .map(|a| &a.value)
            });
            if let Some(handler) = extract_link_interaction_listener(
                listener_expr,
                trailing_lambda.as_deref(),
                ctx,
                hooks,
            ) {
                out.on_click = Some(format!("{{{handler}}}"));
            }
            Some(out)
        }
        _ => None,
    }
}

fn is_link_listener_arg(expr: &Expr, ctx: &ExprLowerContext) -> bool {
    match ctx.resolve_expr(expr) {
        Expr::Lambda(_) => true,
        Expr::Call { callee, .. } => matches!(
            callee.as_ref(),
            Expr::Ident(n, _) | Expr::Member { name: n, .. } if n == "LinkInteractionListener"
        ),
        _ => false,
    }
}

fn apply_text_link_styles(
    expr: &Expr,
    ctx: &ExprLowerContext,
    classes: &mut Vec<String>,
    styles: &mut Vec<(String, String)>,
) {
    let resolved = ctx.resolve_expr(expr);
    if let Expr::Call { callee, args, .. } = resolved {
        let cname = match callee.as_ref() {
            Expr::Ident(n, _) | Expr::Member { name: n, .. } => n.as_str(),
            _ => "",
        };
        if cname == "TextLinkStyles" {
            if let Some(s_arg) = find_arg(args, "style", Some(0)) {
                apply_text_style_expr(s_arg, ctx, classes, styles);
            }
            return;
        }
    }
    apply_text_style_expr(resolved, ctx, classes, styles);
}

fn extract_link_interaction_listener(
    listener_arg: Option<&Expr>,
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
) -> Option<String> {
    if let Some(arg_expr) = listener_arg {
        let resolved = ctx.resolve_expr(arg_expr);
        if let Expr::Call { callee, args, trailing_lambda: inner_tl, .. } = resolved {
            let is_sam = matches!(
                callee.as_ref(),
                Expr::Ident(n, _) | Expr::Member { name: n, .. } if n == "LinkInteractionListener"
            );
            if is_sam {
                if let Some(tl) = inner_tl.as_deref() {
                    let lam_expr = Expr::Lambda(tl.clone());
                    return Some(lower_action_handler(&lam_expr, "onClick", ctx, hooks));
                }
                if let Some(first) = args.first() {
                    return Some(lower_action_handler(&first.value, "onClick", ctx, hooks));
                }
            }
        }
        if !matches!(resolved, Expr::NullLit(_)) {
            return Some(lower_action_handler(resolved, "onClick", ctx, hooks));
        }
    }
    if let Some(tl) = trailing_lambda {
        let lam_expr = Expr::Lambda(tl.clone());
        return Some(lower_action_handler(&lam_expr, "onClick", ctx, hooks));
    }
    None
}

fn format_span_style_tags(style_expr: &Expr, ctx: &ExprLowerContext) -> (String, String) {
    let mut modi = LoweredModifier::default();
    apply_text_style_expr(style_expr, ctx, &mut modi.classes, &mut modi.styles);

    let mut tag = "span";
    let mut consumed_idx: Option<usize> = None;
    for (idx, (k, v)) in modi.styles.iter().enumerate() {
        if k == "fontWeight"
            && matches!(v.as_str(), "'600'" | "'700'" | "'800'" | "'900'" | "'bold'")
        {
            tag = "strong";
            consumed_idx = Some(idx);
            break;
        }
        if k == "fontStyle" && v == "'italic'" {
            tag = "em";
            consumed_idx = Some(idx);
            break;
        }
        if k == "fontFamily" && v == "'monospace'" {
            tag = "code";
            consumed_idx = Some(idx);
            break;
        }
        if k == "textDecoration" && v == "'underline'" {
            tag = "u";
            consumed_idx = Some(idx);
            break;
        }
        if k == "textDecoration" && v == "'line-through'" {
            tag = "s";
            consumed_idx = Some(idx);
            break;
        }
    }
    if let Some(idx) = consumed_idx {
        if modi.styles.len() == 1 && modi.classes.is_empty() {
            return (format!("<{tag}>"), format!("</{tag}>"));
        }
        modi.styles.remove(idx);
    }
    (format_opening_tag(tag, &modi, false), format!("</{tag}>"))
}

/// The Material 3 Expressive button size a `ButtonDefaults.<Size>ContainerHeight` anywhere in
/// `expr` names: `(Some(aether_size), height_dp)`, or `(None, height_dp)` for a size beyond
/// Aether's scale (Large, ExtraLarge), which keeps its inline height.
pub(crate) fn expressive_button_size(expr: &Expr) -> Option<(Option<&'static str>, i64)> {
    fn find(expr: &Expr) -> Option<(Option<&'static str>, i64)> {
        match expr {
            Expr::Member { target, name, .. } => {
                if matches!(target.as_ref(), Expr::Ident(t, _) if t == "ButtonDefaults") {
                    if let Some(hit) = expressive_container_height(name) {
                        return Some(hit);
                    }
                }
                find(target)
            }
            Expr::Call { callee, args, .. } => {
                find(callee).or_else(|| args.iter().find_map(|a| find(&a.value)))
            }
            _ => None,
        }
    }
    find(expr)
}

/// `ButtonDefaults.<name>`'s Material 3 Expressive container height: the nearest Aether size and
/// the height in dp.
pub(crate) fn expressive_container_height(name: &str) -> Option<(Option<&'static str>, i64)> {
    Some(match name {
        "ExtraSmallContainerHeight" => (Some("sm"), 32),
        "SmallContainerHeight" | "MinHeight" => (Some("md"), 40),
        "MediumContainerHeight" => (Some("xl"), 56),
        "LargeContainerHeight" => (None, 96),
        "ExtraLargeContainerHeight" => (None, 136),
        _ => return None,
    })
}

/// The Aether button variant a stock `colors = ButtonDefaults.<x>Colors(...)` stands for, as a
/// JSX attribute value: `buttonColors()` is `primary`, `buttonColors(containerColor = <error>)`
/// `destructive`, `filledTonalButtonColors()` / `elevatedButtonColors()` `secondary`,
/// `outlinedButtonColors()` `outline`, `textButtonColors()` `ghost`. `if (c) A else B` over two
/// of these is a conditional variant (`{(c ? 'primary' : 'ghost')}`), so a toggle stays one
/// button. `None` for custom colors, which lower to inline styles.
fn button_colors_variant(expr: &Expr, ctx: &ExprLowerContext) -> Option<String> {
    let resolved = ctx.resolve_expr(expr);
    if let Expr::IfExpr { cond, then_branch, else_branch, .. } = resolved {
        let branch = |stmts: &[Stmt]| match stmts {
            [Stmt::Expr(e)] => static_button_colors_variant(e, ctx),
            _ => None,
        };
        let (a, b) = (branch(then_branch)?, branch(else_branch)?);
        let cond_js = ctx.lower_expr(cond);
        return Some(format!("{{({cond_js} ? '{a}' : '{b}')}}"));
    }
    static_button_colors_variant(resolved, ctx).map(|v| format!("\"{v}\""))
}

/// Whether a button's `border` is `ButtonDefaults.outlinedButtonBorder(...)`, `null`, or an
/// `if` choosing between them.
fn is_default_button_border(expr: &Expr, ctx: &ExprLowerContext) -> bool {
    match ctx.resolve_expr(expr) {
        Expr::NullLit(_) => true,
        Expr::Call { callee, .. } => matches!(
            callee.as_ref(),
            Expr::Member { target, name, .. }
                if name == "outlinedButtonBorder"
                    && matches!(target.as_ref(), Expr::Ident(t, _) if t == "ButtonDefaults")
        ),
        Expr::IfExpr { then_branch, else_branch, .. } => [then_branch, else_branch]
            .iter()
            .all(|b| matches!(b.as_slice(), [Stmt::Expr(e)] if is_default_button_border(e, ctx))),
        _ => false,
    }
}

fn static_button_colors_variant(expr: &Expr, ctx: &ExprLowerContext) -> Option<&'static str> {
    let Expr::Call { callee, args, .. } = ctx.resolve_expr(expr) else { return None };
    let Expr::Member { target, name, .. } = callee.as_ref() else { return None };
    if !matches!(target.as_ref(), Expr::Ident(t, _) if t == "ButtonDefaults") {
        return None;
    }
    let container = find_arg(args, "containerColor", Some(0))
        .and_then(|c| crate::lower::styles::try_lower_theme_expr(ctx.resolve_expr(c)));
    match (name.as_str(), container.as_deref()) {
        ("buttonColors", Some("var(--color-error)")) => Some("destructive"),
        ("buttonColors", None) if args.is_empty() => Some("primary"),
        ("buttonColors", Some("var(--color-primary)")) => Some("primary"),
        ("filledTonalButtonColors" | "elevatedButtonColors", None) if args.is_empty() => {
            Some("secondary")
        }
        ("outlinedButtonColors", None) if args.is_empty() => Some("outline"),
        ("textButtonColors", None) if args.is_empty() => Some("ghost"),
        _ => None,
    }
}

/// The Aether badge variant for a stock `Badge(containerColor = ...)`: Material 3's
/// `colorScheme.primary` is `primary`, `secondary` / `secondaryContainer` `secondary`, `error`
/// `destructive`, and `Color.Transparent` (with an outline `Modifier.border`) `outline`.
fn badge_container_variant(expr: &Expr, ctx: &ExprLowerContext) -> Option<&'static str> {
    let resolved = ctx.resolve_expr(expr);
    if let Expr::Member { target, name, .. } = resolved {
        if matches!(target.as_ref(), Expr::Ident(t, _) if t == "Color") && name == "Transparent" {
            return Some("outline");
        }
        let is_color_scheme = matches!(
            target.as_ref(),
            Expr::Member { target: theme, name: scheme, .. }
                if scheme == "colorScheme"
                    && matches!(theme.as_ref(), Expr::Ident(t, _) if t == "MaterialTheme")
        );
        if is_color_scheme {
            return match name.as_str() {
                "primary" => Some("primary"),
                "secondary" | "secondaryContainer" => Some("secondary"),
                "error" => Some("destructive"),
                _ => None,
            };
        }
    }
    None
}

fn lower_button_call(
    fn_name: &str,
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

    let tag = if fn_name == "Badge" { "Badge" } else { "Button" };
    if let Some(style_expr) = find_arg(args, "style", None) {
        apply_text_style_expr(style_expr, ctx, &mut modi.classes, &mut modi.styles);
    }
    let mut text_expr: Option<&Expr> = None;
    let mut icon_lam: Option<&LambdaExpr> = None;
    let mut label_lam: Option<&LambdaExpr> = None;
    let mut has_variant = false;
    let mut badge_variant_from_color = false;
    for (idx, arg) in args.iter().enumerate() {
        let default_pos = if fn_name == "Badge" { "text" } else { "onClick" };
        let name = arg.name.as_deref().unwrap_or(if idx == 0 { default_pos } else { "" });
        match name {
            "modifier" | "style" | "" => {}
            "id" | "debugId" => {
                modi.attrs.push(("id".to_string(), format_jsx_attr_val(&arg.value, ctx)))
            }
            "text" | "label" => {
                if let Expr::Lambda(l) = ctx.resolve_expr(&arg.value) {
                    label_lam = Some(l);
                } else {
                    text_expr = Some(&arg.value);
                }
            }
            "icon" => {
                if let Expr::Lambda(l) = ctx.resolve_expr(&arg.value) {
                    icon_lam = Some(l);
                }
            }
            "a11yLabel" | "ariaLabel" => {
                modi.attrs.push(("aria-label".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "a11yHint" | "ariaDescription" => {
                modi.attrs
                    .push(("aria-description".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "title" => {
                modi.attrs.push(("title".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "onClick" | "onTap" | "onPress" => {
                let is_empty_submit = matches!(&arg.value, Expr::Lambda(l) if l.body.is_empty())
                    && modi.attrs.iter().any(|(k, v)| k == "type" && v == "\"submit\"");
                if !is_empty_submit {
                    let handler = lower_action_handler(&arg.value, "onClick", ctx, hooks);
                    modi.attrs.push(("onClick".to_string(), format!("{{{handler}}}")));
                }
            }
            "variant" => {
                has_variant = true;
                let v = map_component_variant(&arg.value, ctx);
                modi.attrs.push(("variant".to_string(), v));
            }
            "size" => {
                let s = map_component_size(&arg.value, ctx);
                modi.attrs.push(("size".to_string(), s));
            }
            "type" | "buttonType" => {
                let t = extract_string_or_enum_lower(&arg.value)
                    .map(|s| format!("\"{}\"", s.strip_prefix("button_type_").unwrap_or(&s)))
                    .unwrap_or_else(|| format_jsx_attr_val(&arg.value, ctx));
                modi.attrs.push(("type".to_string(), t));
            }
            "disabled" => {
                modi.attrs
                    .push(("disabled".to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value))));
            }
            "enabled" => {
                if let Expr::BoolLit(b, _) = &arg.value {
                    if !b {
                        modi.attrs.push(("disabled".to_string(), "{true}".to_string()));
                    }
                } else if let Expr::Unary { op: crate::ast::UnaryOp::Not, expr: inner, .. } =
                    &arg.value
                {
                    // `enabled = !cond` is `disabled={cond}`.
                    modi.attrs
                        .push(("disabled".to_string(), format!("{{{}}}", ctx.lower_expr(inner))));
                } else {
                    modi.attrs.push((
                        "disabled".to_string(),
                        format!("{{!({})}}", ctx.lower_expr(&arg.value)),
                    ));
                }
            }
            "color" => {
                modi.styles.push(("color".to_string(), lower_color_style_val(&arg.value, ctx)));
            }
            "fontSize" => {
                modi.styles
                    .push(("fontSize".to_string(), lower_dimension_style_val(&arg.value, ctx)));
            }
            "fontWeight" => {
                modi.styles
                    .push(("fontWeight".to_string(), lower_font_weight_style_val(&arg.value, ctx)));
            }
            "fontStyle" => {
                modi.styles.push(("fontStyle".to_string(), lower_font_style_val(&arg.value, ctx)));
            }
            "fontFamily" => {
                modi.styles.push(("fontFamily".to_string(), quote_or_lower_str(&arg.value, ctx)));
            }
            "lineHeight" => {
                modi.styles
                    .push(("lineHeight".to_string(), lower_dimension_style_val(&arg.value, ctx)));
            }
            "letterSpacing" => {
                modi.styles.push((
                    "letterSpacing".to_string(),
                    lower_dimension_style_val(&arg.value, ctx),
                ));
            }
            "textAlign" => {
                modi.styles.push(("textAlign".to_string(), lower_text_align_val(&arg.value, ctx)));
            }
            "containerColor" if fn_name == "Badge" && !has_variant => {
                if let Some(v) = badge_container_variant(&arg.value, ctx) {
                    has_variant = true;
                    badge_variant_from_color = true;
                    modi.attrs.push(("variant".to_string(), format!("\"{v}\"")));
                } else {
                    modi.styles.push((
                        "backgroundColor".to_string(),
                        lower_color_style_val(&arg.value, ctx),
                    ));
                }
            }
            "containerColor" | "backgroundColor" => {
                modi.styles
                    .push(("backgroundColor".to_string(), lower_color_style_val(&arg.value, ctx)));
            }
            "contentColor" => {
                modi.styles.push(("color".to_string(), lower_color_style_val(&arg.value, ctx)));
            }
            // Stock button colors are the Aether variants (`buttonColors(containerColor =
            // MaterialTheme.colorScheme.error)` is the destructive button), also chosen at
            // runtime: `colors = if (selected) buttonColors() else textButtonColors()`.
            "colors" if !has_variant && button_colors_variant(&arg.value, ctx).is_some() => {
                has_variant = true;
                let v = button_colors_variant(&arg.value, ctx).unwrap_or_default();
                modi.attrs.push(("variant".to_string(), v));
            }
            "colors" => {
                apply_colors_defaults_expr(&arg.value, ctx, &mut modi.styles);
            }
            // `ButtonDefaults.contentPaddingFor(<size>ContainerHeight)`: the size class's own
            // padding.
            "contentPadding" if expressive_button_size(&arg.value).is_some() => {}
            "contentPadding" => {
                apply_padding_values_expr(&arg.value, ctx, &mut modi.styles);
            }
            // `ButtonDefaults.outlinedButtonBorder(...)` (or `null`, per branch) is the outline
            // variant's own border.
            "border" if is_default_button_border(&arg.value, ctx) => {}
            "border" => {
                if !apply_border_stroke_expr(&arg.value, None, ctx, &mut modi.styles) {
                    modi.styles.push(("border".to_string(), quote_or_lower_str(&arg.value, ctx)));
                }
            }
            "shape" => {
                apply_shape_radius(&arg.value, ctx, &mut modi.styles);
            }
            _ => {}
        }
    }

    // A badge whose variant comes from its stock colors takes the variant's colors, outline and
    // pill shape: the `contentColor` and the outline variant's `Modifier.border(..., CircleShape)`
    // restate them.
    if badge_variant_from_color {
        modi.styles.retain(|(k, _)| {
            !matches!(
                k.as_str(),
                "color" | "border" | "borderWidth" | "borderStyle" | "borderColor" | "borderRadius"
            )
        });
    }

    // Material 3 Expressive sizes (`Modifier.height(ButtonDefaults.ExtraSmallContainerHeight)`,
    // `contentPadding = ButtonDefaults.contentPaddingFor(...)`) are the nearest Aether size: the
    // size class carries the height and padding, so the inline height it implies is dropped.
    if !modi.attrs.iter().any(|(k, _)| k == "size") {
        let inferred = args
            .iter()
            .filter(|a| matches!(a.name.as_deref(), Some("modifier" | "contentPadding")))
            .find_map(|a| expressive_button_size(&a.value));
        if let Some((size, height_dp)) = inferred {
            if let Some(size) = size {
                modi.attrs.push(("size".to_string(), format!("\"{size}\"")));
                let height = height_dp.to_string();
                modi.styles.retain(|(k, v)| {
                    !(matches!(k.as_str(), "height" | "minHeight")
                        && v.trim_matches('\'') == height)
                });
            }
        }
    }

    if !has_variant {
        // Material 3's `Button` is the filled, primary-colored button; `DestructiveButton`
        // (`com.google.aetherux`) the error-colored one.
        let default_variant = match fn_name {
            "Button" | "SmallFloatingActionButton" | "FloatingActionButton" => Some("primary"),
            "DestructiveButton" => Some("destructive"),
            "OutlinedButton" => Some("outline"),
            "TextButton" => Some("ghost"),
            "FilledTonalButton" | "ElevatedButton" => Some("secondary"),
            "IconButton" if !modi.styles.iter().any(|(k, _)| k == "backgroundColor") => {
                Some("ghost")
            }
            _ => None,
        };
        if let Some(dv) = default_variant {
            modi.attrs.push(("variant".to_string(), format!("\"{dv}\"")));
        }
    }

    if let Some(te) = text_expr {
        let inline_content = format_inline_text_expr(te, ctx);
        let open = format_opening_tag(tag, &modi, false);
        return vec![format!("{pad}{open}{inline_content}</{tag}>")];
    }

    if icon_lam.is_some() || label_lam.is_some() {
        if icon_lam.is_none() {
            if let Some(ll) = label_lam {
                if let Some(inline_text) = extract_single_unstyled_text_child(&ll.body, ctx) {
                    let open = format_opening_tag(tag, &modi, false);
                    return vec![format!("{pad}{open}{inline_text}</{tag}>")];
                }
            }
        }
        let open = format_opening_tag(tag, &modi, false);
        let mut out = vec![format!("{pad}{open}")];
        if let Some(il) = icon_lam {
            out.extend(lower_stmt_list_to_jsx(&il.body, ctx, hooks, indent + 2));
        }
        if let Some(ll) = label_lam {
            out.extend(lower_stmt_list_to_jsx(&ll.body, ctx, hooks, indent + 2));
        }
        if let Some(tl) = trailing_lambda {
            out.extend(lower_stmt_list_to_jsx(&tl.body, ctx, hooks, indent + 2));
        }
        out.push(format!("{pad}</{tag}>"));
        return out;
    }

    if let Some(tl) = trailing_lambda {
        if let Some(inline_text) = extract_single_unstyled_text_child(&tl.body, ctx) {
            let open = format_opening_tag(tag, &modi, false);
            return vec![format!("{pad}{open}{inline_text}</{tag}>")];
        }
    }

    emit_container(tag, &modi, trailing_lambda, ctx, hooks, indent, &pad)
}

fn lower_chip_call(
    _fn_name: &str,
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

    let mut label_expr: Option<&Expr> = None;
    let mut leading_icon_expr: Option<&Expr> = None;
    let mut has_on_click = false;

    for (idx, arg) in args.iter().enumerate() {
        let name = arg.name.as_deref().unwrap_or(match idx {
            0 => "text",
            _ => "",
        });
        match name {
            "modifier" | "" => {}
            "id" | "debugId" => {
                modi.attrs.push(("id".to_string(), format_jsx_attr_val(&arg.value, ctx)))
            }
            "text" | "label" => label_expr = Some(&arg.value),
            "leadingIcon" | "icon" => leading_icon_expr = Some(&arg.value),
            "onClick" | "onTap" | "onPress" => {
                has_on_click = true;
                let handler = lower_action_handler(&arg.value, "onClick", ctx, hooks);
                modi.attrs.push(("onClick".to_string(), format!("{{{handler}}}")));
            }
            "colors" => {
                apply_colors_defaults_expr(&arg.value, ctx, &mut modi.styles);
            }
            "border" => {
                if !apply_border_stroke_expr(&arg.value, None, ctx, &mut modi.styles) {
                    modi.styles.push(("border".to_string(), quote_or_lower_str(&arg.value, ctx)));
                }
            }
            "shape" => {
                apply_shape_radius(&arg.value, ctx, &mut modi.styles);
            }
            _ => {}
        }
    }

    let tag = if has_on_click { "Button" } else { "Badge" };

    let mut child_lines = Vec::new();
    if let Some(Expr::Lambda(icon_tl)) = leading_icon_expr {
        child_lines.extend(lower_stmt_list_to_jsx(&icon_tl.body, ctx, hooks, indent + 2));
    }
    if let Some(le) = label_expr {
        if let Expr::Lambda(label_tl) = le {
            if child_lines.is_empty() {
                if let Some(inline_text) = extract_single_unstyled_text_child(&label_tl.body, ctx) {
                    let open = format_opening_tag(tag, &modi, false);
                    return vec![format!("{pad}{open}{inline_text}</{tag}>")];
                }
            }
            child_lines.extend(lower_stmt_list_to_jsx(&label_tl.body, ctx, hooks, indent + 2));
        } else if child_lines.is_empty() {
            let inline_content = format_inline_text_expr(le, ctx);
            let open = format_opening_tag(tag, &modi, false);
            return vec![format!("{pad}{open}{inline_content}</{tag}>")];
        } else {
            let inline_content = format_inline_text_expr(le, ctx);
            child_lines.push(format!("{pad}  <span>{inline_content}</span>"));
        }
    }
    if let Some(tl) = trailing_lambda {
        child_lines.extend(lower_stmt_list_to_jsx(&tl.body, ctx, hooks, indent + 2));
    }

    if child_lines.is_empty() {
        let open = format_opening_tag(tag, &modi, true);
        return vec![format!("{pad}{open}")];
    }
    let mut out = Vec::new();
    let open = format_opening_tag(tag, &modi, false);
    out.push(format!("{pad}{open}"));
    out.extend(child_lines);
    out.push(format!("{pad}</{tag}>"));
    out
}

fn lower_input_call(
    fn_name: &str,
    args: &[CallArg],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

    // A multi-line field: stock `singleLine = false` said explicitly, or `minLines` / `maxLines`
    // above one (Compose's own default wraps too, but an unmarked field stays an `<input>`).
    let more_than_one_line = |name: &str| {
        find_arg(args, name, None)
            .and_then(|e| eval_static_int(ctx.resolve_expr(e)))
            .is_some_and(|n| n > 1)
    };
    let is_multiline = matches!(find_arg(args, "multiline", None), Some(Expr::BoolLit(true, _)))
        || matches!(find_arg(args, "singleLine", None), Some(Expr::BoolLit(false, _)))
        || more_than_one_line("minLines")
        || more_than_one_line("maxLines")
        || modi.semantic_tag.as_deref() == Some("textarea");

    let tag = if fn_name == "TextArea" || is_multiline { "textarea" } else { "input" };

    let mut has_on_change = false;
    let mut inferred_state_var: Option<String> = None;

    for (idx, arg) in args.iter().enumerate() {
        let name = arg.name.as_deref().unwrap_or(match idx {
            0 => "value",
            1 => "onValueChange",
            _ => "",
        });
        match name {
            "modifier" | "" => {}
            "id" | "debugId" => {
                modi.attrs.push(("id".to_string(), format_jsx_attr_val(&arg.value, ctx)))
            }
            "type" | "inputType" => {
                let t = extract_string_or_enum_lower(&arg.value)
                    .map(|s| format!("\"{s}\""))
                    .unwrap_or_else(|| format_jsx_attr_val(&arg.value, ctx));
                modi.attrs.retain(|(k, _)| k != "type");
                modi.attrs.push(("type".to_string(), t));
            }
            // Stock `keyboardActions = KeyboardActions(onDone = { ... })` (or `onGo`, `onSearch`,
            // `onSend`): the action runs on the field's Enter key.
            "keyboardActions" => {
                if let Expr::Call { callee, args: ka_args, .. } = &arg.value {
                    if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "KeyboardActions") {
                        let action = ["onDone", "onGo", "onSearch", "onSend"]
                            .iter()
                            .find_map(|n| find_arg(ka_args, n, None));
                        if let Some(act) = action {
                            if !matches!(act, Expr::Lambda(l) if l.body.is_empty()) {
                                let handler = lower_action_handler(act, "onImeAction", ctx, hooks);
                                modi.attrs.retain(|(k, _)| k != "onKeyDown");
                                modi.attrs
                                    .push(("onKeyDown".to_string(), format!("{{{handler}}}")));
                            }
                        }
                    }
                }
            }
            // Stock `keyboardOptions = KeyboardOptions(keyboardType = ..., imeAction = ...)` (or
            // `KeyboardOptions.Default.copy(...)`): the keyboard a field asks for is the web input
            // `type` (`Email` -> `email`, an `ImeAction.Search` key -> `search`).
            "keyboardOptions" => {
                if let Some(t) = keyboard_options_input_type(&arg.value) {
                    if !modi.attrs.iter().any(|(k, _)| k == "type") {
                        modi.attrs.push(("type".to_string(), format!("\"{t}\"")));
                    }
                }
            }
            "value" => {
                if let Some(sv) = find_state_var_in_expr(&arg.value, hooks) {
                    inferred_state_var = Some(sv);
                }
                modi.attrs.push(("value".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "stateKey" => {
                if let Expr::StringLit(k, _) = &arg.value {
                    inferred_state_var = Some(k.clone());
                }
            }
            "placeholder" => {
                let inner_expr = extract_text_slot_expr(&arg.value).unwrap_or(&arg.value);
                modi.attrs.push(("placeholder".to_string(), format_jsx_attr_val(inner_expr, ctx)));
            }
            "label" => {
                let inner_expr = extract_text_slot_expr(&arg.value).unwrap_or(&arg.value);
                modi.attrs.push(("label".to_string(), format_jsx_attr_val(inner_expr, ctx)));
            }
            "shape" => {
                apply_shape_radius(&arg.value, ctx, &mut modi.styles);
            }
            "colors" => {
                apply_colors_defaults_expr(&arg.value, ctx, &mut modi.styles);
            }
            "name" => {
                modi.attrs.push(("name".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "required" => {
                if matches!(arg.value, Expr::BoolLit(true, _)) {
                    modi.attrs.push(("required".to_string(), "{true}".to_string()));
                } else {
                    modi.attrs.push((
                        "required".to_string(),
                        format!("{{{}}}", ctx.lower_expr(&arg.value)),
                    ));
                }
            }
            "disabled" | "readOnly" => {
                modi.attrs.push((name.to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value))));
            }
            "minLength" | "maxLength" | "rows" | "cols" => {
                modi.attrs.push((name.to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value))));
            }
            "min" | "max" | "step" | "pattern" | "autoComplete" | "inputMode" | "title" => {
                modi.attrs.push((name.to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "onValueChange" | "onChange" => {
                has_on_change = true;
                let handler = lower_action_handler(&arg.value, "onValueChange", ctx, hooks);
                modi.attrs.push(("onChange".to_string(), format!("{{{handler}}}")));
            }
            "onKeyDown" | "onFocus" | "onBlur" | "onInvalid" => {
                let handler = lower_action_handler(&arg.value, name, ctx, hooks);
                modi.attrs.push((name.to_string(), format!("{{{handler}}}")));
            }
            // `BasicTextField` draws no chrome of its own (see `lower_basic_text_field_call`).
            BASIC_TEXT_FIELD_ARG => {
                for (k, v) in
                    [("border", "'none'"), ("backgroundColor", "'transparent'"), ("padding", "0")]
                {
                    if !modi.styles.iter().any(|(sk, _)| sk == k) {
                        modi.styles.push((k.to_string(), v.to_string()));
                    }
                }
            }
            _ => {}
        }
    }

    if !has_on_change {
        if let Some(sv) = inferred_state_var {
            let setter = hooks.setter_for(&sv);
            modi.attrs.push((
                "onChange".to_string(),
                format!("{{(e: any) => {setter}(e.target.value)}}"),
            ));
        }
    }

    let open = format_opening_tag(tag, &modi, true);
    vec![format!("{pad}{open}")]
}

/// Internal marker argument: the input is a `BasicTextField` (unstyled).
const BASIC_TEXT_FIELD_ARG: &str = "__aetherBasicTextField";

/// The web input `type` a stock `KeyboardOptions(keyboardType = ..., imeAction = ...)` (or
/// `KeyboardOptions.Default.copy(...)`) asks for: the keyboard type first (`Email`, `Password`,
/// `Number`, `Phone`, `Uri`), else a search key.
fn keyboard_options_input_type(expr: &Expr) -> Option<&'static str> {
    let Expr::Call { callee, args, .. } = expr else { return None };
    let is_keyboard_options = match callee.as_ref() {
        Expr::Ident(n, _) => n == "KeyboardOptions",
        Expr::Member { target, name, .. } if name == "copy" => match target.as_ref() {
            Expr::Member { target: inner, name: def, .. } if def == "Default" => {
                matches!(inner.as_ref(), Expr::Ident(n, _) if n == "KeyboardOptions")
            }
            _ => false,
        },
        _ => false,
    };
    if !is_keyboard_options {
        return None;
    }
    let member = |name: &str| match find_arg(args, name, None) {
        Some(Expr::Member { name, .. }) => Some(name.as_str()),
        _ => None,
    };
    let from_type = match member("keyboardType") {
        Some("Email") => Some("email"),
        Some("Password" | "NumberPassword") => Some("password"),
        Some("Number" | "Decimal") => Some("number"),
        Some("Phone") => Some("tel"),
        Some("Uri") => Some("url"),
        _ => None,
    };
    from_type.or(match member("imeAction") {
        Some("Search") => Some("search"),
        _ => None,
    })
}

/// Whether `cond` checks that a text value is empty (`v.isEmpty()`, `v.isBlank()`,
/// `v.text.isEmpty()`, `v == ""`).
fn is_empty_text_check(cond: &Expr) -> bool {
    match cond {
        Expr::Call { callee, args, .. } if args.is_empty() => {
            matches!(&**callee, Expr::Member { name, .. } if name == "isEmpty" || name == "isBlank")
        }
        Expr::Binary { left, right, .. } => {
            matches!(&**right, Expr::StringLit(s, _) if s.is_empty())
                || matches!(&**left, Expr::StringLit(s, _) if s.is_empty())
        }
        _ => false,
    }
}

/// The literal of a lone `Text("...")` statement list.
fn lone_text_literal(stmts: &[Stmt]) -> Option<String> {
    let [Stmt::Expr(Expr::Call { callee, args, .. })] = stmts else { return None };
    if !matches!(&**callee, Expr::Ident(n, _) if n == "Text") {
        return None;
    }
    let text = find_arg(args, "text", Some(0))?;
    match text {
        Expr::StringLit(s, _) => Some(s.clone()),
        _ => None,
    }
}

/// Removes the placeholder idiom `if (value.isEmpty()) { Text("Hint") }` from a
/// `decorationBox` body (recursing into nested container lambdas) and returns the hint.
/// That `Text` is the field's placeholder, so it becomes the input's `placeholder`.
fn take_decoration_placeholder(body: &[Stmt], found: &mut Option<String>) -> Vec<Stmt> {
    let mut out = Vec::with_capacity(body.len());
    for stmt in body {
        let (cond, then_branch, else_branch) = match stmt {
            Stmt::If { cond, then_branch, else_branch, .. } => {
                (Some(cond), then_branch, else_branch)
            }
            Stmt::Expr(Expr::IfExpr { cond, then_branch, else_branch, .. }) => {
                (Some(&**cond), then_branch, else_branch)
            }
            _ => (None, &Vec::new(), &Vec::new()),
        };
        if let Some(cond) = cond {
            if found.is_none() && else_branch.is_empty() && is_empty_text_check(cond) {
                if let Some(hint) = lone_text_literal(then_branch) {
                    *found = Some(hint);
                    continue;
                }
            }
        }
        if let Stmt::Expr(Expr::Call { callee, type_args, args, trailing_lambda: Some(l), span }) =
            stmt
        {
            let mut lambda = (**l).clone();
            lambda.body = take_decoration_placeholder(&l.body, found);
            out.push(Stmt::Expr(Expr::Call {
                callee: callee.clone(),
                type_args: type_args.clone(),
                args: args.clone(),
                trailing_lambda: Some(Box::new(lambda)),
                span: span.clone(),
            }));
            continue;
        }
        out.push(stmt.clone());
    }
    out
}

/// `BasicTextField(value, onValueChange, decorationBox = { inner -> ... inner() ... })`:
/// an unstyled text input. Without a `decorationBox` it is the input itself; with one,
/// the decoration renders around it and `inner()` places the input. The decoration's
/// empty-value hint (`if (value.isEmpty()) Text("...")`) is the input's placeholder.
fn lower_basic_text_field_call(
    args: &[CallArg],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let decoration = args.iter().find_map(|a| match (&a.name, &a.value) {
        (Some(n), Expr::Lambda(l)) if n == "decorationBox" => Some(l),
        _ => None,
    });
    let span = args.first().map(|a| a.span.clone()).unwrap_or_default();
    let mut input_args: Vec<CallArg> =
        args.iter().filter(|a| a.name.as_deref() != Some("decorationBox")).cloned().collect();
    input_args.push(CallArg {
        name: Some(BASIC_TEXT_FIELD_ARG.to_string()),
        value: Expr::BoolLit(true, span.clone()),
        span: span.clone(),
    });
    let Some(decoration) = decoration else {
        return lower_input_call("TextField", &input_args, ctx, hooks, indent);
    };
    let mut placeholder = None;
    let body = take_decoration_placeholder(&decoration.body, &mut placeholder);
    if let Some(hint) = placeholder {
        if find_arg(&input_args, "placeholder", None).is_none() {
            input_args.push(CallArg {
                name: Some("placeholder".to_string()),
                value: Expr::StringLit(hint, span.clone()),
                span: span.clone(),
            });
        }
    }
    let slot_name = match decoration.params.first() {
        Some(crate::ast::LambdaParam::Single(n)) => n.clone(),
        _ => "innerTextField".to_string(),
    };
    let input_call = Expr::Call {
        callee: Box::new(Expr::Ident("TextField".to_string(), span.clone())),
        type_args: Vec::new(),
        args: input_args,
        trailing_lambda: None,
        span: span.clone(),
    };
    let slot = LambdaExpr { params: Vec::new(), body: vec![Stmt::Expr(input_call)], span };
    let mut deco_ctx = ctx.clone();
    deco_ctx.slot_lambdas.insert(slot_name, (slot, Box::new(ctx.clone())));
    lower_stmt_list_to_jsx(&body, &deco_ctx, hooks, indent)
}

/// `AnimatedContent(targetState = s) { v -> ... }` / `Crossfade(s) { v -> ... }`: the content
/// for the current state, with the lambda parameter bound to the target state. When the content
/// switches between branches (`if` / `else if` / `when`), each branch mounts with the
/// container's enter transition and unmounts with its exit (STATE_SEMANTICS.md §17.4):
/// `Crossfade` fades in and out with its `animationSpec` (default `tween(300)`),
/// `AnimatedContent` uses `transitionSpec`'s two sides (default: Compose's fade + scale in, fade
/// out). The branches overlap in a stacking `Box`, as in Compose; the branch later in source
/// order draws on top (Compose draws the incoming content on top). A property has
/// one transition, so an exit that animates a property the enter also animates (the default
/// `fadeOut(tween(90))` against `fadeIn(tween(220, 90))`) runs with the enter's timing: the
/// branches cross-dissolve rather than fade out, then in. Content that
/// changes in place (no branches) renders without a transition. `label` does not affect the
/// screen; a `modifier` or `contentAlignment` goes on the `Box`.
fn lower_animated_content_call(
    fn_name: &str,
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let content = trailing_lambda.or_else(|| {
        args.iter().find_map(|a| match (&a.name, &a.value) {
            (Some(n), Expr::Lambda(l)) if n == "content" => Some(l),
            _ => None,
        })
    });
    let Some(content) = content else { return Vec::new() };
    let mut content_ctx = ctx.clone();
    if let Some(target) = find_arg(args, "targetState", Some(0)) {
        let param = match content.params.first() {
            Some(crate::ast::LambdaParam::Single(n)) => n.clone(),
            None => "it".to_string(),
            Some(crate::ast::LambdaParam::Destructured(_)) => String::new(),
        };
        if !param.is_empty() && param != "_" {
            content_ctx.local_vars.remove(&param);
            content_ctx.aliases.insert(param.clone(), ctx.lower_expr(target));
            content_ctx.expr_aliases.insert(param, ctx.resolve_expr(target).clone());
        }
    }
    let enter = animated_content_enter(fn_name, args);
    let exit = animated_content_exit(fn_name, args);
    let mut content = content.clone();
    let (body, branched) = crossfade_branches(&content.body, &enter, &exit);
    content.body = body;
    let box_args: Vec<CallArg> = args
        .iter()
        .filter(|a| matches!(a.name.as_deref(), Some("modifier" | "contentAlignment")))
        .cloned()
        .collect();
    if box_args.is_empty() && !branched {
        return lower_stmt_list_to_jsx(&content.body, &content_ctx, hooks, indent);
    }
    let mut body_only = content.clone();
    body_only.params.clear();
    lower_composable_call("Box", &box_args, Some(&body_only), &content_ctx, hooks, indent)
}

fn synth_call(name: &str, args: Vec<(Option<&str>, Expr)>) -> Expr {
    Expr::Call {
        callee: Box::new(Expr::Ident(name.to_string(), Span::default())),
        type_args: Vec::new(),
        args: args
            .into_iter()
            .map(|(n, value)| CallArg { name: n.map(str::to_string), value, span: Span::default() })
            .collect(),
        trailing_lambda: None,
        span: Span::default(),
    }
}

fn synth_tween(duration: i64, delay: i64) -> Expr {
    let mut args = vec![(Some("durationMillis"), Expr::IntLit(duration, Span::default()))];
    if delay > 0 {
        args.push((Some("delayMillis"), Expr::IntLit(delay, Span::default())));
    }
    synth_call("tween", args)
}

/// The enter transition each branch of a `Crossfade` / `AnimatedContent` mounts with:
/// `Crossfade`'s `fadeIn(animationSpec)` (default `tween(300)`), `AnimatedContent`'s
/// `transitionSpec` enter side, or Compose's `AnimatedContent` default
/// (`fadeIn(tween(220, 90)) + scaleIn(0.92f, tween(220, 90))`).
fn animated_content_enter(fn_name: &str, args: &[CallArg]) -> Expr {
    if fn_name == "Crossfade" {
        let spec = find_arg(args, "animationSpec", None)
            .cloned()
            .unwrap_or_else(|| synth_tween(300, 0));
        return synth_call("fadeIn", vec![(Some("animationSpec"), spec)]);
    }
    if let Some(Expr::Lambda(l)) = find_arg(args, "transitionSpec", None) {
        if let Some((enter, _exit)) = crate::lower::motion::split_together_with(&l.body) {
            return enter;
        }
    }
    Expr::Binary {
        op: crate::ast::BinOp::Add,
        left: Box::new(synth_call("fadeIn", vec![(Some("animationSpec"), synth_tween(220, 90))])),
        right: Box::new(synth_call(
            "scaleIn",
            vec![
                (Some("initialScale"), Expr::FloatLit(0.92, Span::default())),
                (Some("animationSpec"), synth_tween(220, 90)),
            ],
        )),
        span: Span::default(),
    }
}

/// The exit transition each branch of a `Crossfade` / `AnimatedContent` unmounts with:
/// `Crossfade`'s `fadeOut(animationSpec)` (default `tween(300)`), `AnimatedContent`'s
/// `transitionSpec` exit side, or Compose's `AnimatedContent` default (`fadeOut(tween(90))`).
fn animated_content_exit(fn_name: &str, args: &[CallArg]) -> Expr {
    if fn_name == "Crossfade" {
        let spec = find_arg(args, "animationSpec", None)
            .cloned()
            .unwrap_or_else(|| synth_tween(300, 0));
        return synth_call("fadeOut", vec![(Some("animationSpec"), spec)]);
    }
    if let Some(Expr::Lambda(l)) = find_arg(args, "transitionSpec", None) {
        if let Some((_enter, exit)) = crate::lower::motion::split_together_with(&l.body) {
            return exit;
        }
    }
    synth_call("fadeOut", vec![(Some("animationSpec"), synth_tween(90, 0))])
}

/// Wraps each branch of the single top-level `if` / `else if` / `when` in `content` in an
/// always-visible `AnimatedVisibility(enter, exit)`, so switching branches mounts the new
/// content with `enter` and keeps the outgoing one for its `exit` (§17.4). An exiting node keeps
/// its layout box, so the caller stacks the branches in a `Box`; in a column they would sit one
/// above the other for the length of the transition. Returns the content and whether it had
/// branches; other content is returned unchanged.
fn crossfade_branches(content: &[Stmt], enter: &Expr, exit: &Expr) -> (Vec<Stmt>, bool) {
    fn wrap(body: &[Stmt], enter: &Expr, exit: &Expr) -> Vec<Stmt> {
        // `else if`: the nested `if` is a chain of branches, each wrapped on its own.
        if let [only] = body {
            if let Some(chained) = wrap_branches(only, enter, exit) {
                return vec![chained];
            }
        }
        if body.is_empty() {
            return Vec::new();
        }
        let mut call = synth_call(
            "AnimatedVisibility",
            vec![
                (Some("visible"), Expr::BoolLit(true, Span::default())),
                (Some("enter"), enter.clone()),
                (Some("exit"), exit.clone()),
            ],
        );
        if let Expr::Call { trailing_lambda, .. } = &mut call {
            *trailing_lambda = Some(Box::new(LambdaExpr {
                params: Vec::new(),
                body: body.to_vec(),
                span: Span::default(),
            }));
        }
        vec![Stmt::Expr(call)]
    }
    fn wrap_when(
        branches: &[crate::ast::WhenBranch],
        enter: &Expr,
        exit: &Expr,
    ) -> Vec<crate::ast::WhenBranch> {
        branches
            .iter()
            .map(|b| crate::ast::WhenBranch { body: wrap(&b.body, enter, exit), ..b.clone() })
            .collect()
    }
    fn wrap_branches(stmt: &Stmt, enter: &Expr, exit: &Expr) -> Option<Stmt> {
        Some(match stmt {
            Stmt::If { cond, then_branch, else_branch, span } => Stmt::If {
                cond: cond.clone(),
                then_branch: wrap(then_branch, enter, exit),
                else_branch: wrap(else_branch, enter, exit),
                span: span.clone(),
            },
            Stmt::When { subject, branches, span } => Stmt::When {
                subject: subject.clone(),
                branches: wrap_when(branches, enter, exit),
                span: span.clone(),
            },
            Stmt::Expr(Expr::IfExpr { cond, then_branch, else_branch, span }) => {
                Stmt::Expr(Expr::IfExpr {
                    cond: cond.clone(),
                    then_branch: wrap(then_branch, enter, exit),
                    else_branch: wrap(else_branch, enter, exit),
                    span: span.clone(),
                })
            }
            Stmt::Expr(Expr::WhenExpr { subject, branches, span }) => Stmt::Expr(Expr::WhenExpr {
                subject: subject.clone(),
                branches: wrap_when(branches, enter, exit),
                span: span.clone(),
            }),
            _ => return None,
        })
    }
    let meaningful: Vec<usize> = content
        .iter()
        .enumerate()
        .filter(|(_, s)| !matches!(s, Stmt::Prop(_) | Stmt::LocalFun(_)))
        .map(|(i, _)| i)
        .collect();
    let [only] = meaningful.as_slice() else { return (content.to_vec(), false) };
    let Some(wrapped) = wrap_branches(&content[*only], enter, exit) else {
        return (content.to_vec(), false);
    };
    let mut out = content.to_vec();
    out[*only] = wrapped;
    (out, true)
}

fn lower_toggle_control_call(
    fn_name: &str,
    args: &[CallArg],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

    let tag = match fn_name {
        "Checkbox" => "Checkbox",
        "RadioButton" | "Radio" => "RadioButton",
        _ => "Switch",
    };

    let mut has_on_change = false;
    let mut inferred_state_var: Option<String> = None;

    for (idx, arg) in args.iter().enumerate() {
        let name = arg.name.as_deref().unwrap_or(match idx {
            0 => "checked",
            1 => "onCheckedChange",
            _ => "",
        });
        match name {
            "modifier" | "" => {}
            "id" | "debugId" => {
                modi.attrs.push(("id".to_string(), format_jsx_attr_val(&arg.value, ctx)))
            }
            "checked" | "selected" => {
                if let Some(sv) = find_state_var_in_expr(&arg.value, hooks) {
                    inferred_state_var = Some(sv);
                }
                modi.attrs
                    .push(("checked".to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value))));
            }
            "stateKey" => {
                if let Expr::StringLit(k, _) = &arg.value {
                    inferred_state_var = Some(k.clone());
                }
            }
            "label" => {
                modi.attrs.push(("label".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "name" | "value" => {
                modi.attrs.push((name.to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "required" => {
                if matches!(arg.value, Expr::BoolLit(true, _)) {
                    modi.attrs.push(("required".to_string(), "{true}".to_string()));
                } else {
                    modi.attrs.push((
                        "required".to_string(),
                        format!("{{{}}}", ctx.lower_expr(&arg.value)),
                    ));
                }
            }
            "disabled" => {
                modi.attrs
                    .push(("disabled".to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value))));
            }
            "onCheckedChange" | "onChange" | "onClick" => {
                has_on_change = true;
                let handler = lower_action_handler(&arg.value, "onCheckedChange", ctx, hooks);
                modi.attrs.push(("onChange".to_string(), format!("{{{handler}}}")));
            }
            _ => {}
        }
    }

    if !has_on_change {
        if let Some(sv) = inferred_state_var {
            let setter = hooks.setter_for(&sv);
            modi.attrs.push((
                "onChange".to_string(),
                format!("{{(e: any) => {setter}(e.target.checked)}}"),
            ));
        }
    }

    let open = format_opening_tag(tag, &modi, true);
    vec![format!("{pad}{open}")]
}

fn lower_slider_call(
    args: &[CallArg],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
    is_range: bool,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

    let mut has_on_input = false;
    let mut is_range_slider = is_range;
    let mut inferred_state_var: Option<String> = None;
    let mut range_bounds: Option<(f64, f64)> = None;
    let mut m3_steps: Option<i64> = None;

    fn unwrap_to_float<'a>(expr: &'a Expr, ctx: &ExprLowerContext) -> &'a Expr {
        match expr {
            Expr::Call { callee, args: c_args, trailing_lambda: None, .. }
                if c_args.is_empty()
                    && matches!(
                        callee.as_ref(),
                        Expr::Member { name, target, null_safe: false, .. }
                            if name == "toFloat" && ctx.is_int_expr(target)
                    ) =>
            {
                let Expr::Member { target, .. } = callee.as_ref() else { unreachable!() };
                target.as_ref()
            }
            other => other,
        }
    }

    for (idx, arg) in args.iter().enumerate() {
        let name = arg.name.as_deref().unwrap_or(match idx {
            0 => "value",
            1 => "onValueChange",
            _ => "",
        });
        match name {
            "modifier" | "" => {}
            "id" | "debugId" => {
                modi.attrs.push(("id".to_string(), format_jsx_attr_val(&arg.value, ctx)))
            }
            "value" => {
                if let Expr::Binary { op: crate::ast::BinOp::Range, left, right, .. } = &arg.value {
                    is_range_slider = true;
                    let start_expr = unwrap_to_float(left, ctx);
                    let end_expr = unwrap_to_float(right, ctx);
                    if let Some(sv) = find_state_var_in_expr(start_expr, hooks) {
                        inferred_state_var = Some(sv);
                    }
                    modi.attrs.push((
                        "value".to_string(),
                        format!("{{{}}}", ctx.lower_expr(start_expr)),
                    ));
                    if let Some(end_sv) = find_state_var_in_expr(end_expr, hooks) {
                        modi.attrs.push(("rangeEndKey".to_string(), format!("\"{end_sv}\"")));
                    }
                } else {
                    // Stock M3 `Slider` takes `Float`, so an `Int` state is passed as `v.toFloat()`;
                    // only unwrap `.toFloat()` on an integer expression (never `String.toFloat()`).
                    let val_expr = unwrap_to_float(&arg.value, ctx);
                    if let Some(sv) = find_state_var_in_expr(val_expr, hooks) {
                        inferred_state_var = Some(sv);
                    }
                    modi.attrs.push((
                        "value".to_string(),
                        format!("{{{}}}", ctx.lower_expr(val_expr)),
                    ));
                }
            }
            "rangeEndKey" => {
                is_range_slider = true;
                modi.attrs.retain(|(k, _)| k != "rangeEndKey");
                modi.attrs.push(("rangeEndKey".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "minDistance" => {
                modi.attrs.push((
                    "minDistance".to_string(),
                    format!("{{{}}}", ctx.lower_expr(&arg.value)),
                ));
            }
            "stateKey" => {
                if let Expr::StringLit(k, _) = &arg.value {
                    inferred_state_var = Some(k.clone());
                }
            }
            "min" | "max" | "step" => {
                modi.attrs.retain(|(k, _)| k != name);
                modi.attrs.push((name.to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value))));
            }
            // Stock M3 `valueRange = 0f..100f` and `steps = 19` (`n` intermediate ticks -> `n + 1`
            // intervals).
            "valueRange" => {
                if let Expr::Binary { op: crate::ast::BinOp::Range, left, right, .. } =
                    ctx.resolve_expr(&arg.value)
                {
                    if let (Some(lo), Some(hi)) =
                        (eval_static_float(left), eval_static_float(right))
                    {
                        range_bounds = Some((lo, hi));
                    }
                    if !modi.attrs.iter().any(|(k, _)| k == "min") {
                        modi.attrs
                            .push(("min".to_string(), format!("{{{}}}", ctx.lower_expr(left))));
                    }
                    if !modi.attrs.iter().any(|(k, _)| k == "max") {
                        modi.attrs
                            .push(("max".to_string(), format!("{{{}}}", ctx.lower_expr(right))));
                    }
                }
            }
            "steps" => {
                if let Some(n) = eval_static_int(ctx.resolve_expr(&arg.value)) {
                    if n > 0 {
                        m3_steps = Some(n);
                    }
                }
            }
            "label" => {
                modi.attrs.push(("label".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "name" => {
                modi.attrs.push(("name".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "required" => {
                if matches!(arg.value, Expr::BoolLit(true, _)) {
                    modi.attrs.push(("required".to_string(), "{true}".to_string()));
                } else {
                    modi.attrs.push((
                        "required".to_string(),
                        format!("{{{}}}", ctx.lower_expr(&arg.value)),
                    ));
                }
            }
            "disabled" => {
                modi.attrs
                    .push(("disabled".to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value))));
            }
            "onValueChange" => {
                // For `RangeSlider(value = start..end, onValueChange = { r -> ... })`, the
                // start/end keys are already bound directly via `value` + `rangeEndKey`; emit the
                // direct two-way setter for the start key below instead of lowering `r.start`.
                if is_range_slider {
                    continue;
                }
                has_on_input = true;
                // `{ vol = it.roundToInt() }` / `{ vol = it.toInt() }` on an `Int` state is a
                // direct two-way binding (`setVol(e.target.value)` -> `input_state_key`). Emit as
                // `onInput` so `onValueChangeFinished` (`onChange`) never collides.
                if let Some(sv) = slider_direct_int_assign(&arg.value, hooks) {
                    let setter = hooks.setter_for(&sv);
                    modi.attrs.push((
                        "onInput".to_string(),
                        format!("{{(e: any) => {setter}(e.target.value)}}"),
                    ));
                } else {
                    let handler = lower_action_handler(&arg.value, "onValueChange", ctx, hooks);
                    // Compose `Slider.onValueChange` fires continuously while dragging, matching
                    // Aether's `onInput` (STATE_SEMANTICS.md §10).
                    modi.attrs.push(("onInput".to_string(), format!("{{{handler}}}")));
                }
            }
            "onValueChangeFinished" | "onChange" => {
                let handler = lower_action_handler(&arg.value, "onChange", ctx, hooks);
                modi.attrs.push(("onChange".to_string(), format!("{{{handler}}}")));
            }
            _ => {}
        }
    }

    if let (Some((lo, hi)), Some(n)) = (range_bounds, m3_steps) {
        if !modi.attrs.iter().any(|(k, _)| k == "step") {
            let step = (hi - lo) / ((n + 1) as f64);
            modi.attrs
                .push(("step".to_string(), format!("{{{}}}", crate::expr::format_float(step))));
        }
    }

    if !has_on_input {
        if let Some(sv) = inferred_state_var {
            let setter = hooks.setter_for(&sv);
            modi.attrs.push((
                "onInput".to_string(),
                format!("{{(e: any) => {setter}(e.target.value)}}"),
            ));
        }
    }

    let open = format_opening_tag("Slider", &modi, true);
    vec![format!("{pad}{open}")]
}

/// For `{ state = it.roundToInt() }` / `{ state = it.toInt() }` on a `Slider`, returns `state`
/// when it is a known state variable so the slider keeps its direct `input_state_key` binding.
fn slider_direct_int_assign(expr: &Expr, hooks: &ExtractedHooks) -> Option<String> {
    let Expr::Lambda(lam) = expr else { return None };
    let param = match lam.params.first() {
        Some(crate::ast::LambdaParam::Single(p)) => p.as_str(),
        None => "it",
        _ => return None,
    };
    let [Stmt::Assign {
        target: Expr::Ident(sv, _), op: crate::ast::AssignOp::Assign, value, ..
    }] = lam.body.as_slice()
    else {
        return None;
    };
    if !hooks.var_to_state_ident.contains_key(sv) && !hooks.state_keys.contains(sv) {
        return None;
    }
    match value {
        Expr::Call { callee, args, trailing_lambda: None, .. } if args.is_empty() => {
            if let Expr::Member { target, name, .. } = callee.as_ref() {
                if matches!(name.as_str(), "roundToInt" | "toInt")
                    && matches!(target.as_ref(), Expr::Ident(p, _) if p == param)
                {
                    return Some(sv.clone());
                }
            }
            None
        }
        _ => None,
    }
}

fn lower_selection_control_call(
    fn_name: &str,
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

    let tag = match fn_name {
        "SegmentedControl" => "SegmentedControl",
        "Select" if trailing_lambda.is_some() => "select",
        _ => "Picker",
    };

    let mut has_on_change = false;
    let mut inferred_state_var: Option<String> = None;

    for (idx, arg) in args.iter().enumerate() {
        let name = arg.name.as_deref().unwrap_or(match idx {
            0 => "value",
            1 => "options",
            _ => "",
        });
        match name {
            "modifier" | "" => {}
            "id" | "debugId" => {
                modi.attrs.push(("id".to_string(), format_jsx_attr_val(&arg.value, ctx)))
            }
            "value" | "selectedValue" | "selectedOption" => {
                if let Some(sv) = find_state_var_in_expr(&arg.value, hooks) {
                    inferred_state_var = Some(sv);
                }
                modi.attrs
                    .push(("value".to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value))));
            }
            "stateKey" => {
                if let Expr::StringLit(k, _) = &arg.value {
                    inferred_state_var = Some(k.clone());
                }
            }
            "options" => {
                modi.attrs
                    .push(("options".to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value))));
            }
            "label" => {
                modi.attrs.push(("label".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "name" => {
                modi.attrs.push(("name".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "required" => {
                if matches!(arg.value, Expr::BoolLit(true, _)) {
                    modi.attrs.push(("required".to_string(), "{true}".to_string()));
                } else {
                    modi.attrs.push((
                        "required".to_string(),
                        format!("{{{}}}", ctx.lower_expr(&arg.value)),
                    ));
                }
            }
            "disabled" => {
                modi.attrs
                    .push(("disabled".to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value))));
            }
            "onValueChange" | "onOptionSelected" | "onChange" => {
                has_on_change = true;
                let handler = lower_action_handler(&arg.value, "onValueChange", ctx, hooks);
                modi.attrs.push(("onChange".to_string(), format!("{{{handler}}}")));
            }
            _ => {}
        }
    }

    if !has_on_change {
        if let Some(sv) = inferred_state_var {
            let setter = hooks.setter_for(&sv);
            modi.attrs.push((
                "onChange".to_string(),
                format!("{{(e: any) => {setter}(e.target.value)}}"),
            ));
        }
    }

    emit_container(tag, &modi, trailing_lambda, ctx, hooks, indent, &pad)
}

/// A single-choice loop: `options.forEach { option -> Item(selected = value == option,
/// onClick = { state = option }) }`, where `Item` is `item_fn`.
struct SingleChoiceLoop<'a> {
    /// The loop's iterable.
    options: &'a Expr,
    /// The state variable the item's `onClick` assigns the loop variable to.
    state: String,
    /// What the item compares the loop variable to (`selected = value == option`), when that is
    /// not `state` itself.
    value: Option<&'a Expr>,
    /// The loop variable, and the rest of the item's `onClick` after the state write, which run
    /// on a change with the variable bound to the picked option.
    var: &'a str,
    then: Vec<Stmt>,
}

/// Finds a [`SingleChoiceLoop`] in `stmts`. `forEachIndexed { i, option -> }` and
/// `for (option in options)` work the same, and the item may sit inside other calls' trailing
/// lambdas (`ExposedDropdownMenu { ... }`).
fn find_single_choice_loop<'a>(stmts: &'a [Stmt], item_fn: &str) -> Option<SingleChoiceLoop<'a>> {
    for stmt in stmts {
        let (iterable, var, body): (&Expr, &str, &[Stmt]) = match stmt {
            Stmt::For { vars, iterable, body, .. } => match vars.last() {
                Some(v) => (iterable, v.as_str(), body.as_slice()),
                None => continue,
            },
            Stmt::Expr(Expr::Call { callee, trailing_lambda: Some(l), .. }) => {
                match callee.as_ref() {
                    Expr::Member { target, name, .. }
                        if name == "forEach" || name == "forEachIndexed" =>
                    {
                        let param =
                            if name == "forEach" { l.params.first() } else { l.params.get(1) };
                        match param {
                            Some(crate::ast::LambdaParam::Single(v)) => {
                                (target.as_ref(), v.as_str(), l.body.as_slice())
                            }
                            _ => continue,
                        }
                    }
                    _ => {
                        if let Some(found) = find_single_choice_loop(&l.body, item_fn) {
                            return Some(found);
                        }
                        continue;
                    }
                }
            }
            _ => continue,
        };
        if let Some((state, value, then)) = find_choice_item(body, item_fn, var) {
            return Some(SingleChoiceLoop { options: iterable, state, value, var, then });
        }
    }
    None
}

/// In `item_fn(selected = value == var, onClick = { state = var; ... })`, the state variable,
/// the compared value (when it is not the state variable), and the statements after the write.
/// Searches nested calls.
fn find_choice_item<'a>(
    stmts: &'a [Stmt],
    item_fn: &str,
    var: &str,
) -> Option<(String, Option<&'a Expr>, Vec<Stmt>)> {
    let is_var = |e: &Expr| matches!(e, Expr::Ident(n, _) if n == var);
    for stmt in stmts {
        let Stmt::Expr(Expr::Call { callee, args, trailing_lambda, .. }) = stmt else { continue };
        if matches!(callee.as_ref(), Expr::Ident(n, _) if n == item_fn) {
            let (state, then) = match find_arg(args, "onClick", None) {
                Some(Expr::Lambda(on_click)) => {
                    let at = on_click.body.iter().position(|s| {
                        matches!(s, Stmt::Assign {
                            target: Expr::Ident(_, _),
                            op: crate::ast::AssignOp::Assign,
                            value,
                            ..
                        } if is_var(value))
                    });
                    match at.map(|i| (&on_click.body[i], i)) {
                        Some((Stmt::Assign { target: Expr::Ident(state, _), .. }, i)) => (
                            Some(state.clone()),
                            on_click.body.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, s)| s.clone()).collect(),
                        ),
                        _ => (None, Vec::new()),
                    }
                }
                _ => (None, Vec::new()),
            };
            if let Some(state) = state {
                let value = match find_arg(args, "selected", None) {
                    Some(Expr::Binary { op: crate::ast::BinOp::Eq, left, right, .. }) => {
                        let other = if is_var(right) {
                            Some(left.as_ref())
                        } else if is_var(left) {
                            Some(right.as_ref())
                        } else {
                            None
                        };
                        other.filter(|e| !matches!(e, Expr::Ident(n, _) if *n == state))
                    }
                    _ => None,
                };
                return Some((state, value, then));
            }
        }
        if let Some(l) = trailing_lambda {
            if let Some(found) = find_choice_item(&l.body, item_fn, var) {
                return Some(found);
            }
        }
    }
    None
}

/// Lowers a [`SingleChoiceLoop`] to `tag_fn` (`SegmentedControl` / `Picker`): its value is
/// what the items compare against (else the state variable), its options the loop's
/// iterable, and a change writes the state variable.
fn lower_single_choice_selection(
    tag_fn: &str,
    modifier: Option<&Expr>,
    choice: &SingleChoiceLoop<'_>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let span = crate::diag::Span::default();
    let state = Expr::Ident(choice.state.clone(), span.clone());
    let mut sel_args = vec![
        CallArg {
            name: Some("value".to_string()),
            value: choice.value.cloned().unwrap_or_else(|| state.clone()),
            span: span.clone(),
        },
        CallArg {
            name: Some("options".to_string()),
            value: choice.options.clone(),
            span: span.clone(),
        },
    ];
    // A segmented button's `onClick` may go on after the write (to navigate, say); a dropdown
    // item's rest only closes its menu, which the native picker does itself.
    let then: &[Stmt] = if tag_fn == "SegmentedControl" { &choice.then } else { &[] };
    if choice.value.is_some() || !then.is_empty() {
        // `{ state = it; ... }`: name the write when the value is not the state variable, and
        // run the rest of the item's `onClick` with its loop variable bound to the pick.
        let mut body = vec![Stmt::Assign {
            target: state,
            op: crate::ast::AssignOp::Assign,
            value: Expr::Ident("it".to_string(), span.clone()),
            span: span.clone(),
        }];
        if !then.is_empty() {
            body.push(Stmt::Prop(crate::ast::PropDecl {
                annotations: Vec::new(),
                is_var: false,
                is_by_delegate: false,
                name: choice.var.to_string(),
                destructured_names: Vec::new(),
                type_ann: None,
                init: Some(Expr::Ident("it".to_string(), span.clone())),
                span: span.clone(),
            }));
            body.extend(then.iter().cloned());
        }
        sel_args.push(CallArg {
            name: Some("onChange".to_string()),
            value: Expr::Lambda(LambdaExpr { params: Vec::new(), body, span: span.clone() }),
            span: span.clone(),
        });
    }
    if let Some(m) = modifier {
        sel_args.push(CallArg { name: Some("modifier".to_string()), value: m.clone(), span });
    }
    lower_selection_control_call(tag_fn, &sel_args, None, ctx, hooks, indent)
}

/// `SingleChoiceSegmentedButtonRow { options.forEach { o -> SegmentedButton(onClick = { s = o },
/// ...) } }` -> `<SegmentedControl value={s} options={options} />`. Any other row lays out its
/// buttons in a `Row`.
fn lower_segmented_button_row_call(
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    if let Some(choice) =
        trailing_lambda.and_then(|tl| find_single_choice_loop(&tl.body, "SegmentedButton"))
    {
        let modifier = find_arg(args, "modifier", None);
        return lower_single_choice_selection(
            "SegmentedControl",
            modifier,
            &choice,
            ctx,
            hooks,
            indent,
        );
    }
    lower_stack_call("Row", args, trailing_lambda, ctx, hooks, indent)
}

/// `ExposedDropdownMenuBox { TextField(...); ExposedDropdownMenu { options.forEach { o ->
/// DropdownMenuItem(onClick = { s = o }, ...) } } }` -> `<Picker value={s} options={options} />`,
/// each platform's native menu picker. Any other box lowers as a `Box`.
fn lower_exposed_dropdown_call(
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    if let Some(choice) =
        trailing_lambda.and_then(|tl| find_single_choice_loop(&tl.body, "DropdownMenuItem"))
    {
        let modifier = find_arg(args, "modifier", None);
        return lower_single_choice_selection("Picker", modifier, &choice, ctx, hooks, indent);
    }
    lower_box_call("Box", args, trailing_lambda, ctx, hooks, indent)
}

fn lower_date_picker_call(
    args: &[CallArg],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

    let mut has_on_change = false;
    let mut inferred_state_var: Option<String> = None;

    for (idx, arg) in args.iter().enumerate() {
        let name = arg.name.as_deref().unwrap_or(if idx == 0 { "value" } else { "" });
        match name {
            "modifier" | "" => {}
            "id" | "debugId" => {
                modi.attrs.push(("id".to_string(), format_jsx_attr_val(&arg.value, ctx)))
            }
            "value" => {
                if let Some(sv) = find_state_var_in_expr(&arg.value, hooks) {
                    inferred_state_var = Some(sv);
                }
                modi.attrs
                    .push(("value".to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value))));
            }
            "stateKey" => {
                if let Expr::StringLit(k, _) = &arg.value {
                    inferred_state_var = Some(k.clone());
                }
            }
            "placeholder" | "min" | "max" | "name" => {
                modi.attrs.push((name.to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "required" => {
                if matches!(arg.value, Expr::BoolLit(true, _)) {
                    modi.attrs.push(("required".to_string(), "{true}".to_string()));
                } else {
                    modi.attrs.push((
                        "required".to_string(),
                        format!("{{{}}}", ctx.lower_expr(&arg.value)),
                    ));
                }
            }
            "disabled" => {
                modi.attrs
                    .push(("disabled".to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value))));
            }
            "onValueChange" | "onChange" => {
                has_on_change = true;
                let handler = lower_action_handler(&arg.value, "onValueChange", ctx, hooks);
                modi.attrs.push(("onChange".to_string(), format!("{{{handler}}}")));
            }
            _ => {}
        }
    }

    if !has_on_change {
        if let Some(sv) = inferred_state_var {
            let setter = hooks.setter_for(&sv);
            modi.attrs.push((
                "onChange".to_string(),
                format!("{{(e: any) => {setter}(e.target.value)}}"),
            ));
        }
    }

    let open = format_opening_tag("DatePicker", &modi, true);
    vec![format!("{pad}{open}")]
}

/// A progress value: Material 3's `progress = { fraction }` lambda (stock Compose) or a plain
/// value. Without a `max`, the value is a `0..1` fraction, as `<progress>` reads it.
fn progress_value_expr(expr: &Expr) -> &Expr {
    match expr {
        Expr::Lambda(l) if l.params.is_empty() => match l.body.as_slice() {
            [Stmt::Expr(inner)] => inner,
            _ => expr,
        },
        _ => expr,
    }
}

fn lower_progress_call(
    args: &[CallArg],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

    let mut is_indeterminate = false;
    for arg in args {
        if arg.name.as_deref() == Some("indeterminate") {
            if matches!(arg.value, Expr::BoolLit(true, _)) {
                is_indeterminate = true;
            }
        }
    }

    for (idx, arg) in args.iter().enumerate() {
        let name = arg.name.as_deref().unwrap_or(if idx == 0 { "value" } else { "" });
        match name {
            "modifier" | "indeterminate" | "" => {}
            "value" | "progress" => {
                if !is_indeterminate && !matches!(arg.value, Expr::NullLit(_)) {
                    let v = progress_value_expr(&arg.value);
                    modi.attrs.push(("value".to_string(), format!("{{{}}}", ctx.lower_expr(v))));
                }
            }
            "max" => {
                modi.attrs.push(("max".to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value))));
            }
            "color" => {
                modi.styles.push(("color".to_string(), lower_color_style_val(&arg.value, ctx)));
            }
            "trackColor" => {
                modi.styles
                    .push(("backgroundColor".to_string(), lower_color_style_val(&arg.value, ctx)));
            }
            _ => {}
        }
    }

    let open = format_opening_tag("progress", &modi, true);
    vec![format!("{pad}{open}")]
}

fn lower_activity_indicator_call(
    args: &[CallArg],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

    for (idx, arg) in args.iter().enumerate() {
        let name = arg.name.as_deref().unwrap_or(if idx == 0 { "progress" } else { "" });
        match name {
            "size" => modi.attrs.push(("size".to_string(), map_component_size(&arg.value, ctx))),
            "color" => {
                let c = lower_color_style_val(&arg.value, ctx);
                modi.attrs.push(("color".to_string(), format!("\"{}\"", c.trim_matches('\''))));
            }
            "value" | "progress" => {
                if !matches!(arg.value, Expr::NullLit(_)) {
                    let v = progress_value_expr(&arg.value);
                    modi.attrs.push(("value".to_string(), format!("{{{}}}", ctx.lower_expr(v))));
                }
            }
            "max" => {
                modi.attrs.push(("max".to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value))));
            }
            _ => {}
        }
    }

    let open = format_opening_tag("ActivityIndicator", &modi, true);
    vec![format!("{pad}{open}")]
}

fn lower_image_call(
    args: &[CallArg],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

    for (idx, arg) in args.iter().enumerate() {
        let name = arg.name.as_deref().unwrap_or(match idx {
            0 => "src",
            1 => "contentDescription",
            _ => "",
        });
        match name {
            "modifier" | "" => {}
            "id" | "debugId" => {
                modi.attrs.push(("id".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "src" | "url" | "model" | "painter" | "bitmap" | "imageVector" => {
                let src_expr = unwrap_image_source_expr(&arg.value, ctx);
                modi.attrs.push(("src".to_string(), format_jsx_attr_val(src_expr, ctx)));
            }
            "alt" | "contentDescription" => {
                if !matches!(arg.value, Expr::NullLit(_)) {
                    modi.attrs.push(("alt".to_string(), format_jsx_attr_val(&arg.value, ctx)));
                }
            }
            "contentScale" => {
                let fit = map_content_scale(&arg.value, ctx);
                modi.styles.push(("objectFit".to_string(), fit));
            }
            "loading" | "gallery" => {
                modi.attrs.push((name.to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "zoomable" => {
                modi.attrs
                    .push(("zoomable".to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value))));
            }
            "autoMirror" | "mirrorInRtl" => {
                modi.attrs.push((
                    "autoMirror".to_string(),
                    format!("{{{}}}", ctx.lower_expr(&arg.value)),
                ));
            }
            _ => {}
        }
    }

    let open = format_opening_tag("img", &modi, true);
    vec![format!("{pad}{open}")]
}

fn lower_media_call(
    fn_name: &str,
    args: &[CallArg],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

    let tag = if fn_name == "Video" { "video" } else { "audio" };
    for (idx, arg) in args.iter().enumerate() {
        let name = arg.name.as_deref().unwrap_or(if idx == 0 { "src" } else { "" });
        if name == "modifier" || name.is_empty() {
            continue;
        }
        match name {
            "id" | "debugId" => {
                modi.attrs.push(("id".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "mediaSession" => {
                if let Expr::Call { args: ms_args, .. } = &arg.value {
                    let mut fields = Vec::new();
                    for (ms_idx, ma) in ms_args.iter().enumerate() {
                        let k = ma.name.as_deref().unwrap_or(match ms_idx {
                            0 => "title",
                            1 => "artist",
                            2 => "album",
                            3 => "artwork",
                            _ => "",
                        });
                        if !k.is_empty() {
                            fields.push(format!("{k}: {}", ctx.lower_expr(&ma.value)));
                        }
                    }
                    modi.attrs.push((
                        "mediaSession".to_string(),
                        format!("{{{{{}}}}}", fields.join(", ")),
                    ));
                } else {
                    modi.attrs.push((
                        "mediaSession".to_string(),
                        format!("{{{}}}", ctx.lower_expr(&arg.value)),
                    ));
                }
            }
            "background" | "pip" => {
                if let Some(ev) = extract_string_or_enum_lower(&arg.value) {
                    modi.attrs.push((name.to_string(), format!("\"{ev}\"")));
                } else {
                    modi.attrs.push((name.to_string(), format_jsx_attr_val(&arg.value, ctx)));
                }
            }
            "remotePlayback" => {
                if let Expr::BoolLit(b, _) = &arg.value {
                    if !b {
                        modi.attrs
                            .push(("disableRemotePlayback".to_string(), "{true}".to_string()));
                    } else {
                        modi.attrs.push(("remotePlayback".to_string(), "{true}".to_string()));
                    }
                } else {
                    modi.attrs.push((
                        "remotePlayback".to_string(),
                        format!("{{{}}}", ctx.lower_expr(&arg.value)),
                    ));
                }
            }
            _ if name.starts_with("on") => {
                let handler = lower_action_handler(&arg.value, name, ctx, hooks);
                modi.attrs.push((name.to_string(), format!("{{{handler}}}")));
            }
            _ => {
                modi.attrs.push((name.to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
        }
    }

    let open = format_opening_tag(tag, &modi, true);
    vec![format!("{pad}{open}")]
}

fn unwrap_image_source_expr<'a>(expr: &'a Expr, ctx: &'a ExprLowerContext) -> &'a Expr {
    let resolved = ctx.resolve_expr(expr);
    if let Expr::Call { callee, args, .. } = resolved {
        if let Expr::Ident(fn_name, _) = callee.as_ref() {
            if matches!(
                fn_name.as_str(),
                "painterResource" | "imageResource" | "vectorResource" | "loadAssetImageBitmap"
            ) {
                if let Some(first) = args.first() {
                    return ctx.resolve_expr(&first.value);
                }
            }
        }
    }
    resolved
}

fn is_painter_resource_call(expr: &Expr, ctx: &ExprLowerContext) -> bool {
    let resolved = ctx.resolve_expr(expr);
    if let Expr::Call { callee, .. } = resolved {
        if let Expr::Ident(fn_name, _) = callee.as_ref() {
            return matches!(
                fn_name.as_str(),
                "painterResource" | "imageResource" | "vectorResource" | "loadAssetImageBitmap"
            );
        }
    }
    false
}

fn lower_icon_call(
    args: &[CallArg],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    if args.iter().any(|a| {
        crate::validate::extract_custom_icon_from_resource_expr(&a.value, &ctx.icons_config)
            .is_none()
            && (matches!(a.name.as_deref(), Some("painter" | "bitmap"))
                || is_painter_resource_call(&a.value, ctx))
    }) {
        return lower_image_call(args, ctx, hooks, indent);
    }
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

    for (idx, arg) in args.iter().enumerate() {
        let name = arg.name.as_deref().unwrap_or(match idx {
            0 => "imageVector",
            1 => "contentDescription",
            _ => "",
        });
        match name {
            "modifier" | "" => {}
            "imageVector" | "name" | "icon" | "painter" => {
                let (icon_name, fill_opt) = resolve_icon_vector(&arg.value, ctx);
                modi.attrs.push(("name".to_string(), icon_name));
                if let Some(fill) = fill_opt {
                    if !modi.attrs.iter().any(|(k, _)| k == "fill") {
                        modi.attrs.push(("fill".to_string(), format!("\"{fill}\"")));
                    }
                }
            }
            "fill" => {
                let mut parts = Vec::new();
                collect_member_chain(&arg.value, &mut parts);
                if let Some(last) = parts.last().map(String::as_str) {
                    match last {
                        "Outline" => {
                            modi.attrs.push(("fill".to_string(), "\"outline\"".to_string()))
                        }
                        "Filled" => modi.attrs.push(("fill".to_string(), "\"filled\"".to_string())),
                        _ => {}
                    }
                }
            }
            "contentDescription" | "alt" => {
                if matches!(arg.value, Expr::NullLit(_)) {
                    modi.attrs.push(("aria-hidden".to_string(), "\"true\"".to_string()));
                } else {
                    modi.attrs
                        .push(("aria-label".to_string(), format_jsx_attr_val(&arg.value, ctx)));
                }
            }
            "tint" | "color" => {
                let c = lower_color_style_val(&arg.value, ctx);
                modi.attrs.push(("tint".to_string(), format!("\"{}\"", c.trim_matches('\''))));
            }
            "size" => {
                if let Some(iv) = eval_static_int(&arg.value) {
                    modi.attrs.push(("size".to_string(), format!("{{{iv}}}")));
                } else {
                    let dim = lower_dimension_style_val(&arg.value, ctx);
                    modi.attrs.push(("size".to_string(), format!("{{{dim}}}")));
                }
            }
            _ => {}
        }
    }

    if !modi.attrs.iter().any(|(k, _)| k == "size") {
        let w = modi.styles.iter().find(|(k, _)| k == "width").map(|(_, v)| v.clone());
        let h = modi.styles.iter().find(|(k, _)| k == "height").map(|(_, v)| v.clone());
        if let (Some(wv), Some(hv)) = (w, h) {
            if wv == hv && wv.chars().all(|c| c.is_ascii_digit()) {
                modi.styles.retain(|(k, _)| k != "width" && k != "height" && k != "flexShrink");
                modi.attrs.push(("size".to_string(), format!("{{{wv}}}")));
            }
        }
    }

    let open = format_opening_tag("Icon", &modi, true);
    vec![format!("{pad}{open}")]
}

fn resolve_icon_vector(expr: &Expr, ctx: &ExprLowerContext) -> (String, Option<&'static str>) {
    if let Expr::StringLit(s, _) = expr {
        if let Some((canon, _)) = ctx.icons_config.resolve_custom_icon(s) {
            return (format!("\"{canon}\""), None);
        }
        return (format!("\"{s}\""), None);
    }
    if let Some(custom_name) =
        crate::validate::extract_custom_icon_from_resource_expr(expr, &ctx.icons_config)
    {
        return (format!("\"{custom_name}\""), None);
    }
    // Check `Icons.Outlined.FavoriteBorder` or `Icons.AutoMirrored.Filled.ArrowBack`
    let mut parts = Vec::new();
    collect_member_chain(expr, &mut parts);
    if !parts.is_empty() && parts.first().is_some_and(|p| p == "Icons") {
        let last = parts.last().map(String::as_str).unwrap_or("");
        let is_outlined = parts.iter().any(|p| p == "Outlined");
        if let Some(m) = aether_common::icons::find_identifier(last) {
            let fill = if is_outlined || m.implies_outline { Some("outline") } else { None };
            return (format!("\"{}\"", m.name), fill);
        }
        let snake = aether_common::icons::pascal_to_snake(last);
        if aether_material_icons::is_material_symbol(&snake) {
            return (
                format!("\"material:{snake}\""),
                if is_outlined { Some("outline") } else { None },
            );
        }
        return (
            format!("\"{}\"", crate::lower::styles::camel_to_kebab(last)),
            if is_outlined { Some("outline") } else { None },
        );
    }
    (format_jsx_attr_val(expr, ctx), None)
}

fn collect_member_chain(expr: &Expr, out: &mut Vec<String>) {
    match expr {
        Expr::Ident(n, _) => out.push(n.clone()),
        Expr::Member { target, name, .. } => {
            collect_member_chain(target, out);
            out.push(name.clone());
        }
        _ => {}
    }
}

fn lower_iframe_call(
    args: &[CallArg],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

    for (idx, arg) in args.iter().enumerate() {
        let name = arg.name.as_deref().unwrap_or(if idx == 0 { "srcDoc" } else { "" });
        match name {
            "html" | "sourceHTML" | "sourceHtml" | "content" | "srcDoc" | "srcdoc" => {
                modi.attrs.push(("srcDoc".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "src" | "url" => {
                modi.attrs.push(("src".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "sandbox" | "title" => {
                modi.attrs.push((name.to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            _ => {}
        }
    }

    let open = format_opening_tag("iframe", &modi, true);
    vec![format!("{pad}{open}")]
}

fn lower_android_view_call(
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

    let factory_lam = find_arg(args, "factory", Some(0))
        .and_then(|e| match ctx.resolve_expr(e) {
            Expr::Lambda(l) => Some(l),
            _ => None,
        })
        .or_else(|| if args.is_empty() { trailing_lambda } else { None });
    let update_lam = find_arg(args, "update", None).and_then(|e| match ctx.resolve_expr(e) {
        Expr::Lambda(l) => Some(l),
        _ => None,
    });

    if let Some(fl) = factory_lam {
        if let Some(kind) = detect_android_view_kind(&fl.body) {
            if kind == "PlayerView" {
                let mut player_expr: Option<Expr> = None;
                let mut use_controller: Option<Expr> = None;
                extract_player_view_props(&fl.body, &mut player_expr, &mut use_controller);
                if let Some(ul) = update_lam {
                    extract_player_view_props(&ul.body, &mut player_expr, &mut use_controller);
                }
                let controls = use_controller
                    .unwrap_or_else(|| Expr::BoolLit(true, crate::diag::Span::default()));
                return lower_exo_player_video_call(
                    player_expr.as_ref(),
                    Some(&controls),
                    modi,
                    args,
                    ctx,
                    hooks,
                    indent,
                );
            }
            if kind == "WebView" {
                let pad = " ".repeat(indent);
                let mut src: Option<Expr> = None;
                let mut src_doc: Option<Expr> = None;
                let mut js_enabled = false;
                let mut title: Option<Expr> = None;
                extract_webview_props(
                    &fl.body,
                    ctx,
                    &mut src,
                    &mut src_doc,
                    &mut js_enabled,
                    &mut title,
                );
                if let Some(ul) = update_lam {
                    extract_webview_props(
                        &ul.body,
                        ctx,
                        &mut src,
                        &mut src_doc,
                        &mut js_enabled,
                        &mut title,
                    );
                }
                for arg in args {
                    if matches!(arg.name.as_deref(), Some("id" | "debugId")) {
                        modi.attrs.push(("id".to_string(), format_jsx_attr_val(&arg.value, ctx)));
                    }
                }
                if let Some(s) = src_doc {
                    modi.attrs.push(("srcDoc".to_string(), format_jsx_attr_val(&s, ctx)));
                } else if let Some(u) = src {
                    modi.attrs.push(("src".to_string(), format_jsx_attr_val(&u, ctx)));
                }
                if js_enabled {
                    modi.attrs.push(("sandbox".to_string(), "\"allow-scripts\"".to_string()));
                }
                if let Some(t) = title {
                    let t_val = format_jsx_attr_val(&t, ctx);
                    if !modi.attrs.iter().any(|(k, _)| k == "aria-label") {
                        modi.attrs.push(("aria-label".to_string(), t_val.clone()));
                    }
                    modi.attrs.push(("title".to_string(), t_val));
                }
                let open = format_opening_tag("iframe", &modi, true);
                return vec![format!("{pad}{open}")];
            }
        }
    }

    let pad = " ".repeat(indent);
    let open = format_opening_tag("iframe", &modi, true);
    vec![format!("{pad}{open}")]
}

fn detect_android_view_kind(stmts: &[Stmt]) -> Option<&'static str> {
    for stmt in stmts {
        match stmt {
            Stmt::Prop(p) => {
                if let Some(init) = &p.init {
                    if let Some(k) = detect_android_view_ctor_kind(init) {
                        return Some(k);
                    }
                }
            }
            Stmt::Expr(e) | Stmt::Return { value: Some(e), .. } => {
                if let Some(k) = detect_android_view_ctor_kind(e) {
                    return Some(k);
                }
            }
            _ => {}
        }
    }
    None
}

fn detect_android_view_ctor_kind(expr: &Expr) -> Option<&'static str> {
    let Expr::Call { callee, .. } = expr else {
        return None;
    };
    match callee.as_ref() {
        Expr::Ident(n, _) => match n.as_str() {
            "WebView" => Some("WebView"),
            "PlayerView" | "StyledPlayerView" => Some("PlayerView"),
            _ => None,
        },
        Expr::Member { target, name, .. } => {
            if matches!(name.as_str(), "apply" | "also" | "let" | "run") {
                return detect_android_view_ctor_kind(target);
            }
            match name.as_str() {
                "WebView" => Some("WebView"),
                "PlayerView" | "StyledPlayerView" => Some("PlayerView"),
                _ => None,
            }
        }
        _ => None,
    }
}

fn extract_webview_props(
    stmts: &[Stmt],
    ctx: &ExprLowerContext,
    src: &mut Option<Expr>,
    src_doc: &mut Option<Expr>,
    js_enabled: &mut bool,
    title: &mut Option<Expr>,
) {
    for stmt in stmts {
        match stmt {
            Stmt::Prop(p) => {
                if let Some(init) = &p.init {
                    extract_webview_expr(init, ctx, src, src_doc, js_enabled, title);
                }
            }
            Stmt::Assign { target, value, .. } => {
                let prop_name = match target {
                    Expr::Ident(n, _) => n.as_str(),
                    Expr::Member { name, .. } => name.as_str(),
                    _ => "",
                };
                if prop_name == "javaScriptEnabled" {
                    if let Some(b) = crate::expr::const_fold::eval_static_bool(value, ctx) {
                        *js_enabled = b;
                    }
                } else if prop_name == "contentDescription" {
                    *title = Some(value.clone());
                }
            }
            Stmt::Expr(e) | Stmt::Return { value: Some(e), .. } => {
                extract_webview_expr(e, ctx, src, src_doc, js_enabled, title);
            }
            _ => {}
        }
    }
}

fn extract_webview_expr(
    expr: &Expr,
    ctx: &ExprLowerContext,
    src: &mut Option<Expr>,
    src_doc: &mut Option<Expr>,
    js_enabled: &mut bool,
    title: &mut Option<Expr>,
) {
    let Expr::Call { callee, args, trailing_lambda, .. } = expr else {
        return;
    };
    let mname = match callee.as_ref() {
        Expr::Ident(n, _) => n.as_str(),
        Expr::Member { target, name, .. } => {
            extract_webview_expr(target, ctx, src, src_doc, js_enabled, title);
            name.as_str()
        }
        _ => "",
    };
    match mname {
        "apply" | "also" | "let" | "run" => {
            if let Some(tl) = trailing_lambda {
                extract_webview_props(&tl.body, ctx, src, src_doc, js_enabled, title);
            }
        }
        "loadUrl" => {
            if let Some(u) = find_arg(args, "url", Some(0)) {
                *src = Some(u.clone());
                *src_doc = None;
            }
        }
        "loadData" => {
            if let Some(d) = find_arg(args, "data", Some(0)) {
                *src_doc = Some(d.clone());
                *src = None;
            }
        }
        "loadDataWithBaseURL" => {
            if let Some(d) = find_arg(args, "data", Some(1)) {
                *src_doc = Some(d.clone());
                *src = None;
            }
        }
        "setJavaScriptEnabled" => {
            if let Some(first) = args.first() {
                if let Some(b) = crate::expr::const_fold::eval_static_bool(&first.value, ctx) {
                    *js_enabled = b;
                }
            }
        }
        _ => {}
    }
}

fn extract_player_view_props(
    stmts: &[Stmt],
    player_expr: &mut Option<Expr>,
    use_controller: &mut Option<Expr>,
) {
    for stmt in stmts {
        match stmt {
            Stmt::Prop(p) => {
                if let Some(init) = &p.init {
                    extract_player_view_expr(init, player_expr, use_controller);
                }
            }
            Stmt::Assign { target, value, .. } => {
                let pname = match target {
                    Expr::Ident(n, _) => n.as_str(),
                    Expr::Member { name, .. } => name.as_str(),
                    _ => "",
                };
                match pname {
                    "player" => *player_expr = Some(value.clone()),
                    "useController" => *use_controller = Some(value.clone()),
                    _ => {}
                }
            }
            Stmt::Expr(e) | Stmt::Return { value: Some(e), .. } => {
                extract_player_view_expr(e, player_expr, use_controller);
            }
            _ => {}
        }
    }
}

fn extract_player_view_expr(
    expr: &Expr,
    player_expr: &mut Option<Expr>,
    use_controller: &mut Option<Expr>,
) {
    let Expr::Call { callee, args, trailing_lambda, .. } = expr else {
        return;
    };
    let mname = match callee.as_ref() {
        Expr::Ident(n, _) => n.as_str(),
        Expr::Member { target, name, .. } => {
            extract_player_view_expr(target, player_expr, use_controller);
            name.as_str()
        }
        _ => "",
    };
    match mname {
        "apply" | "also" | "let" | "run" => {
            if let Some(tl) = trailing_lambda {
                extract_player_view_props(&tl.body, player_expr, use_controller);
            }
        }
        "setPlayer" => {
            if let Some(first) = args.first() {
                *player_expr = Some(first.value.clone());
            }
        }
        "setUseController" => {
            if let Some(first) = args.first() {
                *use_controller = Some(first.value.clone());
            }
        }
        _ => {}
    }
}

fn lower_accompanist_webview_call(
    args: &[CallArg],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

    let mut src: Option<Expr> = None;
    let mut src_doc: Option<Expr> = None;
    let mut js_enabled = false;
    let mut title: Option<Expr> = None;

    if let Some(state_arg) = find_arg(args, "state", Some(0)) {
        let resolved_state = ctx.resolve_expr(state_arg);
        if let Expr::Call { callee, args: s_args, .. } = resolved_state {
            let sname = match callee.as_ref() {
                Expr::Ident(n, _) | Expr::Member { name: n, .. } => n.as_str(),
                _ => "",
            };
            match sname {
                "rememberWebViewState" => {
                    if let Some(u) = find_arg(s_args, "url", Some(0)) {
                        src = Some(u.clone());
                    }
                }
                "rememberWebViewStateWithHTMLData" => {
                    if let Some(d) = find_arg(s_args, "data", Some(0)) {
                        src_doc = Some(d.clone());
                    }
                }
                _ => {}
            }
        }
    }

    for arg in args {
        match arg.name.as_deref() {
            Some("id" | "debugId") => {
                modi.attrs.push(("id".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            Some("url" | "src") if src.is_none() => {
                src = Some(arg.value.clone());
            }
            Some("html" | "data" | "srcDoc") if src_doc.is_none() => {
                src_doc = Some(arg.value.clone());
            }
            Some("title") => {
                title = Some(arg.value.clone());
            }
            Some("onCreated") => {
                if let Expr::Lambda(lam) = ctx.resolve_expr(&arg.value) {
                    extract_webview_props(
                        &lam.body,
                        ctx,
                        &mut src,
                        &mut src_doc,
                        &mut js_enabled,
                        &mut title,
                    );
                }
            }
            _ => {}
        }
    }

    if let Some(d) = src_doc {
        modi.attrs.push(("srcDoc".to_string(), format_jsx_attr_val(&d, ctx)));
    } else if let Some(u) = src {
        modi.attrs.push(("src".to_string(), format_jsx_attr_val(&u, ctx)));
    }
    if js_enabled && !modi.attrs.iter().any(|(k, _)| k == "sandbox") {
        modi.attrs.push(("sandbox".to_string(), "\"allow-scripts\"".to_string()));
    }
    if let Some(t) = title {
        modi.attrs.push(("title".to_string(), format_jsx_attr_val(&t, ctx)));
    }

    let open = format_opening_tag("iframe", &modi, true);
    vec![format!("{pad}{open}")]
}

fn lower_player_surface_call(
    args: &[CallArg],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();
    let player_expr = find_arg(args, "player", Some(0));
    let controls_false = Expr::BoolLit(false, crate::diag::Span::default());
    lower_exo_player_video_call(player_expr, Some(&controls_false), modi, args, ctx, hooks, indent)
}

fn lower_exo_player_video_call(
    player_expr: Option<&Expr>,
    controls_expr: Option<&Expr>,
    mut modi: LoweredModifier,
    call_args: &[CallArg],
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    for arg in call_args {
        if matches!(arg.name.as_deref(), Some("id" | "debugId"))
            && !modi.attrs.iter().any(|(k, _)| k == "id")
        {
            modi.attrs.push(("id".to_string(), format_jsx_attr_val(&arg.value, ctx)));
        }
    }

    let resolved_spec = player_expr.and_then(|pe| match pe {
        Expr::Ident(pvar, _) => ctx.exo_players.get(pvar).cloned(),
        other => {
            crate::lower::state_hooks::try_parse_exo_player_expr(other, "ae_inline_player", ctx)
        }
    });

    if let Some(spec) = resolved_spec {
        if spec.used_imperatively && !modi.attrs.iter().any(|(k, _)| k == "id") {
            modi.attrs.push(("id".to_string(), format!("\"{}\"", spec.target_node_id)));
        }
        if let Some(src_e) = &spec.src {
            modi.attrs.push(("src".to_string(), format_jsx_attr_val(src_e, ctx)));
        }
        if let Some(ctrl_e) = controls_expr {
            modi.attrs.push(("controls".to_string(), format_jsx_attr_val(ctrl_e, ctx)));
        }
        if let Some(ap_e) = &spec.auto_play {
            if !matches!(ap_e, Expr::BoolLit(false, _)) {
                modi.attrs.push(("autoPlay".to_string(), format_jsx_attr_val(ap_e, ctx)));
            }
        }
        if let Some(loop_e) = &spec.loop_playback {
            if !matches!(loop_e, Expr::BoolLit(false, _)) {
                modi.attrs.push(("loop".to_string(), format_jsx_attr_val(loop_e, ctx)));
            }
        }
        if let Some(muted_e) = &spec.muted {
            if !matches!(muted_e, Expr::BoolLit(false, _)) {
                modi.attrs.push(("muted".to_string(), format_jsx_attr_val(muted_e, ctx)));
            }
        }
        if let Some(rate_e) = &spec.playback_rate {
            modi.attrs.push(("playbackRate".to_string(), format_jsx_attr_val(rate_e, ctx)));
        }
        if !spec.media_session_fields.is_empty() {
            let fields: Vec<String> = spec
                .media_session_fields
                .iter()
                .map(|(k, v)| format!("{k}: {}", ctx.lower_expr(v)))
                .collect();
            modi.attrs.push(("mediaSession".to_string(), format!("{{{{{}}}}}", fields.join(", "))));
        }
        lower_exo_player_listeners(&spec.listeners, &mut modi, ctx, hooks);
    } else if let Some(ctrl_e) = controls_expr {
        modi.attrs.push(("controls".to_string(), format_jsx_attr_val(ctrl_e, ctx)));
    }

    let open = format_opening_tag("video", &modi, true);
    vec![format!("{pad}{open}")]
}

fn lower_exo_player_listeners(
    listeners: &[Expr],
    modi: &mut LoweredModifier,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
) {
    for listener in listeners {
        let Expr::ObjectLiteral { methods, .. } = listener else {
            continue;
        };
        for m in methods {
            let param_name = m.params.first().map(|p| p.name.as_str()).unwrap_or("it");
            match m.name.as_str() {
                "onIsPlayingChanged" => {
                    for (is_play, attr_name) in [(true, "onPlay"), (false, "onPause")] {
                        let mut b_ctx = ctx.clone();
                        b_ctx.aliases.insert(
                            param_name.to_string(),
                            if is_play { "true" } else { "false" }.to_string(),
                        );
                        b_ctx
                            .expr_aliases
                            .insert(param_name.to_string(), Expr::BoolLit(is_play, m.span));
                        let pruned = prune_listener_stmts_bool(&m.body, param_name, is_play);
                        if !pruned.is_empty() {
                            let stmts = crate::lower::actions::lower_action_stmt_block(
                                &pruned, &b_ctx, hooks,
                            );
                            if !stmts.is_empty() {
                                modi.attrs.push((
                                    attr_name.to_string(),
                                    format!("{{() => {{ {}; }}}}", stmts.join("; ")),
                                ));
                            }
                        }
                    }
                }
                "onPlaybackStateChanged" => {
                    for (state_const, state_num, attr_name) in [
                        ("STATE_ENDED", 4_i64, "onEnded"),
                        ("STATE_READY", 3_i64, "onLoadedMetadata"),
                    ] {
                        let pruned =
                            prune_playback_state_stmts(&m.body, param_name, state_const, state_num);
                        if !pruned.is_empty() {
                            let stmts =
                                crate::lower::actions::lower_action_stmt_block(&pruned, ctx, hooks);
                            if !stmts.is_empty() {
                                modi.attrs.push((
                                    attr_name.to_string(),
                                    format!("{{() => {{ {}; }}}}", stmts.join("; ")),
                                ));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

fn prune_listener_stmts_bool(stmts: &[Stmt], param: &str, val: bool) -> Vec<Stmt> {
    let mut out = Vec::new();
    for s in stmts {
        match s {
            Stmt::If { cond, then_branch, else_branch, .. } => {
                match eval_listener_bool_cond(cond, param, val) {
                    Some(true) => out.extend(prune_listener_stmts_bool(then_branch, param, val)),
                    Some(false) => out.extend(prune_listener_stmts_bool(else_branch, param, val)),
                    None => out.push(s.clone()),
                }
            }
            _ => out.push(s.clone()),
        }
    }
    out
}

fn eval_listener_bool_cond(cond: &Expr, param: &str, val: bool) -> Option<bool> {
    match cond {
        Expr::Ident(n, _) if n == param => Some(val),
        Expr::Unary { op: crate::ast::UnaryOp::Not, expr: inner, .. } => {
            eval_listener_bool_cond(inner, param, val).map(|b| !b)
        }
        _ => None,
    }
}

fn prune_playback_state_stmts(
    stmts: &[Stmt],
    param: &str,
    target_const: &str,
    target_num: i64,
) -> Vec<Stmt> {
    let matches_state = |e: &Expr| -> bool {
        match e {
            Expr::Member { name, .. } | Expr::Ident(name, _) => name == target_const,
            Expr::IntLit(v, _) => *v == target_num,
            _ => false,
        }
    };
    let mut out = Vec::new();
    for s in stmts {
        match s {
            Stmt::If { cond, then_branch, else_branch, .. } => {
                if let Expr::Binary { op: crate::ast::BinOp::Eq, left, right, .. } = cond {
                    let left_is_param = matches!(left.as_ref(), Expr::Ident(n, _) if n == param);
                    let right_is_param = matches!(right.as_ref(), Expr::Ident(n, _) if n == param);
                    if left_is_param {
                        if matches_state(right) {
                            out.extend(then_branch.iter().cloned());
                        } else {
                            out.extend(prune_playback_state_stmts(
                                else_branch,
                                param,
                                target_const,
                                target_num,
                            ));
                        }
                    } else if right_is_param && matches_state(left) {
                        out.extend(then_branch.iter().cloned());
                    }
                }
            }
            Stmt::When { subject: Some(Expr::Ident(n, _)), branches, .. } if n == param => {
                for b in branches {
                    if b.conditions
                        .iter()
                        .any(|c| matches!(c, crate::ast::WhenCond::Expr(e) if matches_state(e)))
                    {
                        out.extend(b.body.iter().cloned());
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn lower_mcp_app_call(
    args: &[CallArg],
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

    for (idx, arg) in args.iter().enumerate() {
        let name = arg.name.as_deref().unwrap_or(if idx == 0 { "uri" } else { "" });
        match name {
            "modifier" | "" => {}
            "id" | "debugId" => {
                modi.attrs.push(("id".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "uri" | "src" | "url" => {
                modi.attrs.push(("uri".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "server" => {
                modi.attrs.push(("server".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "format" => {
                let fmt_val = extract_string_or_enum_lower(&arg.value)
                    .map(|s| format!("\"{s}\""))
                    .unwrap_or_else(|| format_jsx_attr_val(&arg.value, ctx));
                modi.attrs.push(("format".to_string(), fmt_val));
            }
            "displayMode" => {
                let dm_val = extract_string_or_enum_lower(&arg.value)
                    .map(|s| format!("\"{s}\""))
                    .unwrap_or_else(|| format_jsx_attr_val(&arg.value, ctx));
                modi.attrs.push(("displayMode".to_string(), dm_val));
            }
            "input" | "result" => {
                modi.attrs.push((name.to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value))));
            }
            "onToolCall" | "onMessage" | "onContextUpdate" | "onOpenLink" | "onLoad"
            | "onError" => {
                let handler = lower_action_handler(&arg.value, name, ctx, hooks);
                modi.attrs.push((name.to_string(), format!("{{{handler}}}")));
            }
            _ => {}
        }
    }

    emit_container("McpApp", &modi, trailing_lambda, ctx, hooks, indent, &pad)
}

fn parse_css_px_number(raw: &str) -> Option<f64> {
    let trimmed = raw.trim().trim_matches('\'').trim_matches('"').trim();
    if let Ok(v) = trimmed.parse::<f64>() {
        return Some(v);
    }
    let first_tok = trimmed.split_whitespace().next().unwrap_or(trimmed);
    first_tok.strip_suffix("px").unwrap_or(first_tok).trim().parse::<f64>().ok()
}

fn extract_numeric_style_val(styles: &[(String, String)], key: &str) -> Option<f64> {
    styles.iter().rev().find(|(k, _)| k == key).and_then(|(_, v)| parse_css_px_number(v))
}

fn extract_horizontal_padding_sum(styles: &[(String, String)]) -> f64 {
    let base = extract_numeric_style_val(styles, "padding").unwrap_or(0.0);
    let ph = extract_numeric_style_val(styles, "paddingInline")
        .or_else(|| extract_numeric_style_val(styles, "paddingHorizontal"));
    let pl = extract_numeric_style_val(styles, "paddingLeft")
        .or_else(|| extract_numeric_style_val(styles, "paddingInlineStart"))
        .or(ph)
        .unwrap_or(base);
    let pr = extract_numeric_style_val(styles, "paddingRight")
        .or_else(|| extract_numeric_style_val(styles, "paddingInlineEnd"))
        .or(ph)
        .unwrap_or(base);
    pl + pr
}

fn extract_vertical_padding_sum(styles: &[(String, String)]) -> f64 {
    let base = extract_numeric_style_val(styles, "padding").unwrap_or(0.0);
    let pv = extract_numeric_style_val(styles, "paddingBlock")
        .or_else(|| extract_numeric_style_val(styles, "paddingVertical"));
    let pt = extract_numeric_style_val(styles, "paddingTop").or(pv).unwrap_or(base);
    let pb = extract_numeric_style_val(styles, "paddingBottom").or(pv).unwrap_or(base);
    pt + pb
}

fn extract_vertical_border_sum(styles: &[(String, String)]) -> f64 {
    let base = extract_numeric_style_val(styles, "borderWidth")
        .or_else(|| extract_numeric_style_val(styles, "border"))
        .unwrap_or(0.0);
    let bt = extract_numeric_style_val(styles, "borderTopWidth")
        .or_else(|| extract_numeric_style_val(styles, "borderTop"))
        .unwrap_or(base);
    let bb = extract_numeric_style_val(styles, "borderBottomWidth")
        .or_else(|| extract_numeric_style_val(styles, "borderBottom"))
        .unwrap_or(base);
    bt + bb
}

fn expr_has_explicit_newline(expr: &Expr, ctx: &ExprLowerContext) -> bool {
    match ctx.resolve_expr(expr) {
        Expr::StringLit(s, _) => s.contains('\n'),
        Expr::StringTemplate(parts, _) => parts
            .iter()
            .any(|p| matches!(p, crate::ast::StringPart::Literal(s) if s.contains('\n'))),
        _ => false,
    }
}

/// Returns `Some((font_size_dp, extra_vertical_chrome_dp))` when `stmt` is a single-line text
/// band without an explicit `lineHeight` or `height`.
fn extract_stmt_text_band(stmt: &Stmt, ctx: &ExprLowerContext) -> Option<(f64, f64)> {
    let Stmt::Expr(Expr::Call { callee, args, trailing_lambda, .. }) = stmt else {
        return None;
    };
    let Expr::Ident(fn_name, _) = callee.as_ref() else {
        return None;
    };
    if fn_name == "Text" {
        if find_arg(args, "lineHeight", None).is_some() {
            return None;
        }
        if let Some(te) = find_arg(args, "text", Some(0)) {
            if expr_has_explicit_newline(te, ctx) {
                return None;
            }
        }
        if let Some(ml) = find_arg(args, "maxLines", None) {
            if eval_static_int(ctx.resolve_expr(ml)).is_some_and(|n| n > 1) {
                return None;
            }
        }
        let mut fs = 14.0;
        let mut extra_v = 0.0;
        if let Some(m_expr) = find_arg(args, "modifier", None) {
            let m = lower_modifier_chain(m_expr, ctx, &ExtractedHooks::default());
            if m.styles.iter().any(|(k, _)| k == "lineHeight" || k == "height") {
                return None;
            }
            if m.styles.iter().rev().find(|(k, _)| k == "maxLines").is_some_and(|(_, v)| v != "1") {
                return None;
            }
            if let Some(m_fs) = extract_numeric_style_val(&m.styles, "fontSize") {
                fs = m_fs;
            }
            extra_v +=
                extract_vertical_padding_sum(&m.styles) + extract_vertical_border_sum(&m.styles);
        }
        if let Some(style_expr) = find_arg(args, "style", None) {
            let mut tmp_classes = Vec::new();
            let mut tmp = Vec::new();
            apply_text_style_expr(style_expr, ctx, &mut tmp_classes, &mut tmp);
            if !tmp_classes.is_empty() || tmp.iter().any(|(k, _)| k == "lineHeight") {
                return None;
            }
            if let Some(s_fs) = extract_numeric_style_val(&tmp, "fontSize") {
                fs = s_fs;
            }
        }
        if let Some(fs_expr) = find_arg(args, "fontSize", None) {
            let fs_str = lower_dimension_style_val(fs_expr, ctx);
            if let Ok(parsed) = fs_str.trim().parse::<f64>() {
                fs = parsed;
            } else {
                return None;
            }
        }
        return Some((fs, extra_v));
    }
    if fn_name == "Row" {
        let mut row_extra_v = 0.0;
        if let Some(m_expr) = find_arg(args, "modifier", None) {
            let row_mod = lower_modifier_chain(m_expr, ctx, &ExtractedHooks::default());
            if row_mod.styles.iter().any(|(k, _)| k == "height") {
                return None;
            }
            row_extra_v = extract_vertical_padding_sum(&row_mod.styles)
                + extract_vertical_border_sum(&row_mod.styles);
        }
        let tl = trailing_lambda.as_ref()?;
        if tl.body.is_empty() {
            return None;
        }
        let mut max_fs: f64 = 0.0;
        let mut max_child_extra: f64 = 0.0;
        for child_stmt in &tl.body {
            let (cfs, c_extra) = extract_stmt_text_band(child_stmt, ctx)?;
            if cfs > max_fs {
                max_fs = cfs;
            }
            if c_extra > max_child_extra {
                max_child_extra = c_extra;
            }
        }
        return (max_fs > 0.0).then_some((max_fs, row_extra_v + max_child_extra));
    }
    None
}

fn emit_container(
    tag: &str,
    modi: &LoweredModifier,
    trailing_lambda: Option<&LambdaExpr>,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
    pad: &str,
) -> Vec<String> {
    let Some(tl) = trailing_lambda else {
        let open = format_opening_tag(tag, modi, true);
        return vec![format!("{pad}{open}")];
    };

    let mut child_ctx = ctx.clone();
    child_ctx.tight_container_height = None;
    child_ctx.parent_content_height_budget = None;
    child_ctx.in_flex_wrap = modi
        .styles
        .iter()
        .any(|(k, v)| k == "flexWrap" && matches!(v.as_str(), "'wrap'" | "'wrap-reverse'"));
    if tag != "HStack" || ctx.tight_line_height_scale.is_none() {
        child_ctx.tight_line_height_scale = None;
    }

    if let Some(own_w) = extract_numeric_style_val(&modi.styles, "width") {
        let pad_h = extract_horizontal_padding_sum(&modi.styles);
        child_ctx.container_width = Some((own_w - pad_h).max(1.0));
    }
    if let Some(own_h_box) = extract_numeric_style_val(&modi.styles, "height") {
        let pad_v = extract_vertical_padding_sum(&modi.styles);
        child_ctx.container_height = Some((own_h_box - pad_v).max(1.0));
    }

    let clips_overflow = modi.styles.iter().any(|(k, v)| {
        matches!(k.as_str(), "overflow" | "overflowY")
            && matches!(v.as_str(), "'hidden'" | "'scroll'" | "'auto'")
    });
    if !clips_overflow && tag != "ScrollView" {
        let pad_v = extract_vertical_padding_sum(&modi.styles);
        let border_v = extract_vertical_border_sum(&modi.styles);
        let own_h = extract_numeric_style_val(&modi.styles, "height");
        if matches!(tag, "HStack" | "Box") {
            if let Some(h) = own_h {
                let inner_h = (h - pad_v - border_v).max(0.0);
                if inner_h > 0.0 {
                    child_ctx.tight_container_height = Some(inner_h);
                    child_ctx.parent_content_height_budget = Some((inner_h, tl.body.len() == 1));
                    child_ctx.tight_line_height_scale = None;
                }
            }
        } else if tag == "VStack" {
            let has_explicit_height = modi.styles.iter().any(|(k, _)| k == "height");
            let is_full_h = modi
                .styles
                .iter()
                .any(|(k, v)| k == "height" && v == "'100%'" || k == "flex" && v == "1");
            let eff_h = own_h.or_else(|| {
                ctx.parent_content_height_budget.and_then(|(parent_h, parent_single_child)| {
                    if is_full_h || (!has_explicit_height && parent_single_child) {
                        Some(parent_h)
                    } else {
                        None
                    }
                })
            });
            if let Some(total_h) = eff_h {
                let gap = extract_numeric_style_val(&modi.styles, "rowGap")
                    .or_else(|| extract_numeric_style_val(&modi.styles, "gap"))
                    .unwrap_or(0.0);
                let n = tl.body.len();
                if n > 0 {
                    let mut font_sizes = Vec::with_capacity(n);
                    let mut extra_chrome_sum = 0.0;
                    let mut all_text_bands = true;
                    for s in &tl.body {
                        if let Some((fs, extra_v)) = extract_stmt_text_band(s, ctx) {
                            font_sizes.push(fs);
                            extra_chrome_sum += extra_v;
                        } else {
                            all_text_bands = false;
                            break;
                        }
                    }
                    if all_text_bands {
                        let sum_f: f64 = font_sizes.iter().sum();
                        let avail_text_h =
                            total_h - pad_v - border_v - extra_chrome_sum - gap * ((n - 1) as f64);
                        if sum_f > 0.0
                            && avail_text_h >= sum_f * 0.70
                            && avail_text_h < sum_f * 1.25
                        {
                            child_ctx.tight_line_height_scale = Some(avail_text_h / sum_f);
                        }
                    }
                }
            }
        }
    }

    let child_lines = lower_stmt_list_to_jsx(&tl.body, &child_ctx, hooks, indent + 2);
    if child_lines.is_empty() {
        let open = format_opening_tag(tag, modi, true);
        return vec![format!("{pad}{open}")];
    }
    let mut out = Vec::new();
    let open = format_opening_tag(tag, modi, false);
    out.push(format!("{pad}{open}"));
    out.extend(child_lines);
    out.push(format!("{pad}</{tag}>"));
    out
}

fn map_component_variant(expr: &Expr, ctx: &ExprLowerContext) -> String {
    if let Some(raw) = extract_string_or_enum_lower(expr) {
        let clean = raw.strip_prefix("component_variant_").unwrap_or(&raw);
        return format!("\"{clean}\"");
    }
    format_jsx_attr_val(expr, ctx)
}

fn map_component_size(expr: &Expr, ctx: &ExprLowerContext) -> String {
    if let Some(raw) = extract_string_or_enum_lower(expr) {
        let clean = raw.strip_prefix("component_size_").unwrap_or(&raw);
        let mapped = match clean {
            "extrasmall" | "xs" => "xs",
            "small" | "sm" => "sm",
            "medium" | "md" => "md",
            "large" | "lg" => "lg",
            "extralarge" | "xl" => "xl",
            other => other,
        };
        return format!("\"{mapped}\"");
    }
    format_jsx_attr_val(expr, ctx)
}

fn map_content_scale(expr: &Expr, ctx: &ExprLowerContext) -> String {
    if let Some(raw) = extract_string_or_enum_lower(expr) {
        let mapped = match raw.as_str() {
            "crop" | "cover" => "cover",
            "fit" | "inside" | "contain" => "contain",
            "fillbounds" | "fill" => "fill",
            "none" => "none",
            other => other,
        };
        return quote_js_string(mapped);
    }
    quote_or_lower_str(expr, ctx)
}

fn quote_or_lower_str(expr: &Expr, ctx: &ExprLowerContext) -> String {
    match expr {
        Expr::StringLit(s, _) => quote_js_string(s),
        other => ctx.lower_expr(other),
    }
}

fn find_state_var_in_expr(expr: &Expr, hooks: &ExtractedHooks) -> Option<String> {
    match expr {
        Expr::Ident(name, _) => {
            let ident = hooks.resolve_state_ident(name);
            if hooks.state_keys.contains(ident) {
                Some(ident.to_string())
            } else {
                None
            }
        }
        Expr::Call { callee, .. } => {
            if let Expr::Member { target, name, .. } = callee.as_ref() {
                if name == "orElse" {
                    return find_state_var_in_expr(target, hooks);
                }
            }
            None
        }
        Expr::Binary { op: crate::ast::BinOp::Elvis, left, .. } => {
            find_state_var_in_expr(left, hooks)
        }
        _ => None,
    }
}

fn extract_text_slot_expr(expr: &Expr) -> Option<&Expr> {
    if let Expr::Lambda(tl) = expr {
        if let Some(Stmt::Expr(Expr::Call { callee, args, .. })) = tl.body.last() {
            if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "Text") {
                return find_arg(args, "text", Some(0));
            }
        }
    }
    None
}

/// `TextAutoSize.StepBased(minFontSize = a.sp, maxFontSize = b.sp[, stepSize = c.sp])` (named
/// or positional) -> `"apx bpx[ cpx]"`, the `autoSize` text style; `None` for anything else.
fn text_auto_size_range(expr: &Expr, ctx: &ExprLowerContext) -> Option<String> {
    let Expr::Call { callee, args, .. } = expr else { return None };
    let Expr::Member { target, name, .. } = callee.as_ref() else { return None };
    if !matches!(target.as_ref(), Expr::Ident(t, _) if t == "TextAutoSize") || name != "StepBased" {
        return None;
    }
    let order = ["minFontSize", "maxFontSize", "stepSize"];
    let mut px: [Option<String>; 3] = [None, None, None];
    for (i, a) in args.iter().enumerate() {
        let slot = match a.name.as_deref() {
            Some(n) => order.iter().position(|o| *o == n)?,
            None => i,
        };
        let v = crate::lower::styles::lower_dimension_style_val(&a.value, ctx);
        if slot >= 3 || v.parse::<f64>().is_err() {
            return None;
        }
        px[slot] = Some(format!("{v}px"));
    }
    let (Some(min), Some(max)) = (&px[0], &px[1]) else { return None };
    Some(match &px[2] {
        Some(step) => format!("{min} {max} {step}"),
        None => format!("{min} {max}"),
    })
}

#[cfg(test)]
mod single_choice_tests {
    use crate::diag::ComposeDiagnosticSink;
    use crate::{transpile_compose_str_to_tsx, ComposeCompileOptions};
    use std::path::Path;

    #[test]
    fn segmented_button_on_click_runs_its_statements_after_the_write() {
        let src = r#"
package demo.compose
import androidx.compose.material3.*
import androidx.compose.runtime.*
import com.google.aetherux.*

@Composable
fun DialectScreen() {
    var dialect by remember { mutableStateOf("Compose") }
    var saved by remember { mutableStateOf("") }
    SingleChoiceSegmentedButtonRow {
        listOf("Compose", "JSX").forEachIndexed { index, label ->
            SegmentedButton(
                selected = dialect == label,
                onClick = {
                    dialect = label
                    saved = label.lowercase()
                    navigate("/next", replace = true)
                },
                shape = SegmentedButtonDefaults.itemShape(index = index, count = 2),
            ) {
                Text(label)
            }
        }
    }
}
"#;
        let mut sink = ComposeDiagnosticSink::new();
        let tsx = transpile_compose_str_to_tsx(
            src,
            Path::new("DialectScreen.kt"),
            &ComposeCompileOptions::default(),
            &mut sink,
        )
        .expect("should transpile")
        .tsx_source;
        assert!(tsx.contains("<SegmentedControl value={dialect}"), "{tsx}");
        assert!(tsx.contains("options={['Compose', 'JSX']}"), "{tsx}");
        assert!(tsx.contains("setDialect(e.target.value)"), "{tsx}");
        assert!(tsx.contains("setSaved("), "{tsx}");
        assert!(tsx.contains("replace: true"), "{tsx}");
        assert!(!tsx.contains("SegmentedButton"), "{tsx}");
    }
}
