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
use crate::expr::const_fold::eval_static_int;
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
    lower_text_decoration_val,
};
use crate::lower::tables::{lower_table_or_list_call, resolve_table_or_list_tag};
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

    // 3. Semantic tables, lists, disclosure (`Table`, `Thead`, `Tbody`, `Tr`, `Th`, `Td`,
    //    `Details`, `Summary`, `Ul`, `Ol`, `Li`, `Dl`, `Dt`, `Dd`, `Fieldset`, `Legend`)
    if let Some(table_tag) = resolve_table_or_list_tag(fn_name) {
        return lower_table_or_list_call(table_tag, args, trailing_lambda, ctx, hooks, indent);
    }

    // 4. Native viewport extensions (`NativeChart`, `NativeVideoPlayer`, `NativeMarkdown`,
    //    `NativeMapView`, `NativeWebView`, `CameraView`, `NativeView`)
    if is_native_view_composable(fn_name) {
        return lower_native_view_call(fn_name, args, trailing_lambda, ctx, hooks, indent);
    }

    // 5. Built-in layout, text, form, media, and overlay composables
    match fn_name {
        "Column" | "Row" | "FlowRow" | "FlowColumn" => {
            lower_stack_call(fn_name, args, trailing_lambda, ctx, hooks, indent)
        }
        "Box" | "Card" | "ElevatedCard" | "OutlinedCard" | "Surface" | "Avatar"
        | "BoxWithConstraints" | "Scaffold" => {
            lower_box_call(fn_name, args, trailing_lambda, ctx, hooks, indent)
        }
        "Spacer" => lower_spacer_call(args, ctx, hooks, indent),
        "Divider" | "HorizontalDivider" | "VerticalDivider" | "Hr" => {
            lower_divider_call(fn_name, args, ctx, hooks, indent)
        }
        "ScrollView" => lower_scroll_view_call(args, trailing_lambda, ctx, hooks, indent),
        "Form" => lower_form_call(args, trailing_lambda, ctx, hooks, indent),
        "NavHost" => lower_nav_host_call(args, trailing_lambda, ctx, hooks, indent),
        "composable" | "route" => lower_nav_route_call(args, trailing_lambda, ctx, hooks, indent),
        "Dialog" | "Modal" => lower_dialog_call(args, trailing_lambda, ctx, hooks, indent),
        "AlertDialog" => lower_alert_dialog_call(args, trailing_lambda, ctx, hooks, indent),
        "Drawer" => lower_drawer_call(fn_name, args, trailing_lambda, ctx, hooks, indent),
        "ModalNavigationDrawer" => {
            lower_modal_navigation_drawer_call(args, trailing_lambda, ctx, hooks, indent)
        }
        "ModalDrawerSheet" | "DismissibleDrawerSheet" | "PermanentDrawerSheet" => {
            lower_drawer_sheet_call(args, trailing_lambda, ctx, hooks, indent)
        }
        "NavigationDrawerItem" => {
            lower_navigation_drawer_item_call(args, ctx, hooks, indent)
        }
        "BottomSheet" | "ModalBottomSheet" => {
            lower_bottom_sheet_call(args, trailing_lambda, ctx, hooks, indent)
        }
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
        "Text" | "Paragraph" | "P" | "Span" | "H1" | "H2" | "H3" | "H4" | "H5" | "H6"
        | "Strong" | "Bold" | "Emphasis" | "Italic" | "Underline" | "Strikethrough" | "Del"
        | "Code" | "Pre" | "Small" | "Mark" | "Kbd" | "Blockquote" | "Label" | "Time"
        | "Output" => lower_text_like_call(fn_name, args, trailing_lambda, ctx, hooks, indent),
        "Link" | "A" => lower_link_call(args, trailing_lambda, ctx, hooks, indent),
        "Button"
        | "OutlinedButton"
        | "TextButton"
        | "FilledTonalButton"
        | "ElevatedButton"
        | "IconButton"
        | "FloatingActionButton"
        | "SmallFloatingActionButton"
        | "ExtendedFloatingActionButton"
        | "Badge" => lower_button_call(fn_name, args, trailing_lambda, ctx, hooks, indent),
        "Chip" | "FilterChip" | "AssistChip" | "InputChip" | "SuggestionChip" => {
            lower_chip_call(fn_name, args, trailing_lambda, ctx, hooks, indent)
        }
        "Input" | "TextField" | "OutlinedTextField" | "TextArea" => {
            lower_input_call(fn_name, args, ctx, hooks, indent)
        }
        "Checkbox" | "RadioButton" | "Radio" | "Switch" => {
            lower_toggle_control_call(fn_name, args, ctx, hooks, indent)
        }
        "Slider" => lower_slider_call(args, ctx, hooks, indent),
        "SegmentedControl" | "Picker" | "Select" | "Dropdown" => {
            lower_selection_control_call(fn_name, args, trailing_lambda, ctx, hooks, indent)
        }
        "Option" | "OptGroup" => {
            let tag = if fn_name == "Option" { "option" } else { "optgroup" };
            lower_option_call(tag, args, trailing_lambda, ctx, hooks, indent)
        }
        "DatePicker" => lower_date_picker_call(args, ctx, hooks, indent),
        "ProgressBar" | "LinearProgressIndicator" => lower_progress_call(args, ctx, hooks, indent),
        "ActivityIndicator" | "CircularProgressIndicator" => {
            lower_activity_indicator_call(args, ctx, hooks, indent)
        }
        "Gauge" | "Meter" => lower_meter_call(args, ctx, hooks, indent),
        "Image" | "AsyncImage" => lower_image_call(args, ctx, hooks, indent),
        "Video" | "Audio" => lower_media_call(fn_name, args, ctx, hooks, indent),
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
        modi.styles.push(("height".to_string(), lower_dimension_style_val(thick_expr, ctx)));
    }

    let open = format_opening_tag("hr", &modi, true);
    vec![format!("{pad}{open}")]
}

fn lower_scroll_view_call(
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

    // Remove `overflowY` / `overflowX` from `ScrollView` styles (since `<ScrollView>` is already
    // scrollable)
    let is_horiz_mod = modi.styles.iter().any(|(k, _)| k == "overflowX");
    modi.styles.retain(|(k, _)| k != "overflowY" && k != "overflowX");

    let mut is_horizontal = is_horiz_mod;
    for arg in args {
        let Some(name) = arg.name.as_deref() else {
            continue;
        };
        match name {
            "modifier" => {}
            "id" | "debugId" => {
                modi.attrs.push(("id".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "horizontal" => {
                if matches!(arg.value, Expr::BoolLit(true, _)) {
                    is_horizontal = true;
                }
            }
            "direction" => {
                if extract_string_or_enum_lower(&arg.value).as_deref() == Some("horizontal") {
                    is_horizontal = true;
                }
            }
            "virtual" | "virtualized" => {
                modi.attrs.push((
                    "virtualized".to_string(),
                    format!("{{{}}}", ctx.lower_expr(&arg.value)),
                ));
            }
            "itemHeight" => {
                let v = lower_dimension_style_val(&arg.value, ctx);
                modi.attrs.push(("itemHeight".to_string(), format!("{{{v}}}")));
            }
            "overscan" => {
                modi.attrs
                    .push(("overscan".to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value))));
            }
            "endReachedThreshold" | "onEndReachedThreshold" => {
                modi.attrs.push((
                    "onEndReachedThreshold".to_string(),
                    format!("{{{}}}", ctx.lower_expr(&arg.value)),
                ));
            }
            "isLoadingKey" | "loadingKey" => {
                if let Expr::StringLit(k, _) = &arg.value {
                    let ident = hooks.resolve_state_ident(k);
                    modi.attrs.push(("loadingKey".to_string(), format!("\"{ident}\"")));
                } else {
                    modi.attrs
                        .push(("loadingKey".to_string(), format_jsx_attr_val(&arg.value, ctx)));
                }
            }
            "onEndReached" | "onLoadMore" => {
                let handler = lower_action_handler(&arg.value, "onEndReached", ctx, hooks);
                modi.attrs.push(("onEndReached".to_string(), format!("{{{handler}}}")));
            }
            _ => {}
        }
    }

    if is_horizontal {
        modi.styles.insert(0, ("flexDirection".to_string(), "'row'".to_string()));
    } else if !modi.styles.iter().any(|(k, _)| k == "flexDirection") {
        modi.styles.insert(0, ("flexDirection".to_string(), "'column'".to_string()));
    }

    emit_container("ScrollView", &modi, trailing_lambda, ctx, hooks, indent, &pad)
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
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

    if !modi.styles.iter().any(|(k, _)| k == "width") {
        modi.styles.push(("width".to_string(), "'100%'".to_string()));
    }

    let mut drawer_modi = LoweredModifier::default();
    drawer_modi.attrs.push(("direction".to_string(), "\"left\"".to_string()));
    let mut drawer_content_lam: Option<&LambdaExpr> = None;

    for (idx, arg) in args.iter().enumerate() {
        let name = arg.name.as_deref().unwrap_or(if idx == 0 { "drawerContent" } else { "" });
        match name {
            "drawerContent" => {
                if let Expr::Lambda(l) = ctx.resolve_expr(&arg.value) {
                    drawer_content_lam = Some(l);
                }
            }
            "drawerState" | "open" | "visibleKey" => {
                let open_val = match &arg.value {
                    Expr::StringLit(k, _) => {
                        let ident = hooks.resolve_state_ident(k);
                        format!("{{{ident}}}")
                    }
                    other => format!("{{{}}}", ctx.lower_expr(other)),
                };
                drawer_modi.attrs.push(("open".to_string(), open_val));
            }
            "anchor" | "direction" | "side" => {
                let dir = extract_string_or_enum_lower(&arg.value)
                    .map(|s| format!("\"{s}\""))
                    .unwrap_or_else(|| format_jsx_attr_val(&arg.value, ctx));
                drawer_modi.attrs.push(("direction".to_string(), dir));
            }
            "scrimColor" | "modifier" | "gesturesEnabled" => {}
            _ => {}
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
    if let Some(tl) = trailing_lambda {
        out.extend(lower_stmt_list_to_jsx(&tl.body, ctx, hooks, indent + 2));
    }
    out.push(format!("{pad}</VStack>"));
    out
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

fn lower_drawer_call(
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

    let mut has_direction = false;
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
            "anchor" | "direction" | "side" => {
                let dir = extract_string_or_enum_lower(&arg.value)
                    .map(|s| format!("\"{s}\""))
                    .unwrap_or_else(|| format_jsx_attr_val(&arg.value, ctx));
                modi.attrs.push(("direction".to_string(), dir));
                has_direction = true;
            }
            "modal" => {
                modi.attrs
                    .push(("modal".to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value))));
            }
            _ => {}
        }
    }
    if !has_direction && fn_name != "Drawer" {
        modi.attrs.push(("direction".to_string(), "\"bottom\"".to_string()));
    }

    emit_container("Drawer", &modi, trailing_lambda, ctx, hooks, indent, &pad)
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
            "modal" | "dismissible" | "peekFraction" | "scrimOpacity" => {
                modi.attrs.push((name.to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value))));
            }
            "onDismissRequest" | "onCancel" | "onDismiss" => {
                let handler = lower_action_handler(&arg.value, "onCancel", ctx, hooks);
                modi.attrs.push(("onCancel".to_string(), format!("{{{handler}}}")));
            }
            _ => {}
        }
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

fn lower_text_like_call(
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

    let default_tag = match fn_name {
        "H1" => "h1",
        "H2" => "h2",
        "H3" => "h3",
        "H4" => "h4",
        "H5" => "h5",
        "H6" => "h6",
        "Paragraph" | "P" => "p",
        "Strong" | "Bold" => "strong",
        "Emphasis" | "Italic" => "em",
        "Underline" => "u",
        "Strikethrough" | "Del" => "s",
        "Code" => "code",
        "Pre" => "pre",
        "Small" => "small",
        "Mark" => "mark",
        "Kbd" => "kbd",
        "Blockquote" => "blockquote",
        "Label" => "label",
        "Time" => "time",
        "Output" => "output",
        _ => "span",
    };
    let tag = modi.semantic_tag.as_deref().unwrap_or(default_tag).to_string();

    if let Some(style_expr) = find_arg(args, "style", None) {
        apply_text_style_expr(style_expr, ctx, &mut modi.styles);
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
            "forId" | "htmlFor" => {
                modi.attrs.push(("htmlFor".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "dateTime" | "datetime" => {
                modi.attrs.push(("dateTime".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "dir" => {
                modi.attrs.push(("dir".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "lang" => {
                modi.attrs.push(("lang".to_string(), format_jsx_attr_val(&arg.value, ctx)));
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
    let has_line_height = modi.styles.iter().any(|(k, _)| k == "lineHeight");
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
        if let Some(annotated_jsx) = try_lower_build_annotated_string(resolved_te, ctx) {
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
        let text_arg = find_arg(args, "text", Some(0))?;
        let content = format_inline_text_expr(text_arg, ctx);
        let has_modifier = find_arg(args, "modifier", None).is_some();
        if cname == "Text" && !has_modifier && args.len() == 1 {
            parts.push(content);
        } else {
            let sub_lines = lower_text_like_call(cname, args, None, ctx, hooks, 0);
            parts.push(sub_lines.join(""));
        }
    }
    Some(parts.join(""))
}

fn try_lower_build_annotated_string(expr: &Expr, ctx: &ExprLowerContext) -> Option<String> {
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
    lower_annotated_string_stmts(&tl.body, ctx)
}

fn lower_annotated_string_stmts(stmts: &[Stmt], ctx: &ExprLowerContext) -> Option<String> {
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
                    local_ctx.expr_aliases.insert(prop.name.clone(), local_ctx.resolve_expr(init).clone());
                }
            }
            Stmt::If { cond, then_branch, else_branch, .. } => {
                if let Some(b) = crate::expr::const_fold::eval_static_bool(cond, &local_ctx) {
                    let branch = if b { then_branch } else { else_branch };
                    if let Some(s) = lower_annotated_string_stmts(branch, &local_ctx) {
                        parts.push(s);
                    }
                    continue;
                }
                let cond_js = local_ctx.lower_expr(cond);
                let then_jsx = lower_annotated_string_stmts(then_branch, &local_ctx)?;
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
                    let else_jsx = lower_annotated_string_stmts(else_branch, &local_ctx)?;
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
                        let inner = lower_annotated_string_stmts(&tl.body, &local_ctx)?;
                        let style_arg = find_arg(args, "style", Some(0));
                        let (open, close) =
                            style_arg.map(|e| format_span_style_tags(e, &local_ctx)).unwrap_or_else(
                                || ("<span>".to_string(), "</span>".to_string()),
                            );
                        parts.push(format!("{open}{inner}{close}"));
                    }
                    "withLink" => {
                        let tl = trailing_lambda.as_deref()?;
                        let inner = lower_annotated_string_stmts(&tl.body, &local_ctx)?;
                        let href_attr = find_arg(args, "link", Some(0))
                            .and_then(|e| extract_link_annotation_url(e, &local_ctx))
                            .map(|h| format!(" href={h}"))
                            .unwrap_or_default();
                        parts.push(format!("<a{href_attr}>{inner}</a>"));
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

fn extract_link_annotation_url(expr: &Expr, ctx: &ExprLowerContext) -> Option<String> {
    if let Expr::Call { callee, args, .. } = ctx.resolve_expr(expr) {
        let name = match callee.as_ref() {
            Expr::Ident(n, _) | Expr::Member { name: n, .. } => n.as_str(),
            _ => "",
        };
        if name == "Url" {
            return find_arg(args, "url", Some(0)).map(|u| format_jsx_attr_val(u, ctx));
        }
    }
    None
}

fn format_span_style_tags(style_expr: &Expr, ctx: &ExprLowerContext) -> (String, String) {
    let mut modi = LoweredModifier::default();
    apply_text_style_expr(style_expr, ctx, &mut modi.styles);

    let mut tag = "span";
    let mut consumed_idx: Option<usize> = None;
    for (idx, (k, v)) in modi.styles.iter().enumerate() {
        if k == "fontWeight" && matches!(v.as_str(), "'600'" | "'700'" | "'800'" | "'900'" | "'bold'") {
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
        if modi.styles.len() == 1 {
            return (format!("<{tag}>"), format!("</{tag}>"));
        }
        modi.styles.remove(idx);
    }
    (format_opening_tag(tag, &modi, false), format!("</{tag}>"))
}

fn lower_link_call(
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

    let mut text_expr: Option<&Expr> = None;
    for (idx, arg) in args.iter().enumerate() {
        let name = arg.name.as_deref().unwrap_or(match idx {
            0 => "text",
            1 => "href",
            _ => "",
        });
        match name {
            "modifier" | "" => {}
            "text" => text_expr = Some(&arg.value),
            "href" | "url" | "to" => {
                modi.attrs.push(("href".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "target" => {
                modi.attrs.push(("target".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "rel" => {
                modi.attrs.push(("rel".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "download" => {
                modi.attrs.push(("download".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "prefetch" => {
                modi.attrs.push(("prefetch".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "replace" => {
                modi.attrs
                    .push(("replace".to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value))));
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
            "textDecoration" => {
                modi.styles.push((
                    "textDecoration".to_string(),
                    lower_text_decoration_val(&arg.value, ctx),
                ));
            }
            "onClick" | "onTap" => {
                let handler = lower_action_handler(&arg.value, "onClick", ctx, hooks);
                modi.attrs.push(("onClick".to_string(), format!("{{{handler}}}")));
            }
            _ => {}
        }
    }

    if let Some(te) = text_expr {
        let inline_content = format_inline_text_expr(te, ctx);
        let open = format_opening_tag("a", &modi, false);
        return vec![format!("{pad}{open}{inline_content}</a>")];
    }

    emit_container("a", &modi, trailing_lambda, ctx, hooks, indent, &pad)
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
        apply_text_style_expr(style_expr, ctx, &mut modi.styles);
    }
    let mut text_expr: Option<&Expr> = None;
    let mut icon_lam: Option<&LambdaExpr> = None;
    let mut label_lam: Option<&LambdaExpr> = None;
    let mut has_variant = false;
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
                let handler = lower_action_handler(&arg.value, "onClick", ctx, hooks);
                modi.attrs.push(("onClick".to_string(), format!("{{{handler}}}")));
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
            "containerColor" | "backgroundColor" => {
                modi.styles
                    .push(("backgroundColor".to_string(), lower_color_style_val(&arg.value, ctx)));
            }
            "contentColor" => {
                modi.styles.push(("color".to_string(), lower_color_style_val(&arg.value, ctx)));
            }
            "colors" => {
                apply_colors_defaults_expr(&arg.value, ctx, &mut modi.styles);
            }
            "contentPadding" => {
                apply_padding_values_expr(&arg.value, ctx, &mut modi.styles);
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

    if !has_variant {
        let default_variant = match fn_name {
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

    let is_multiline = matches!(find_arg(args, "multiline", None), Some(Expr::BoolLit(true, _)))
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
                modi.attrs.push(("type".to_string(), t));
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
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = find_arg(args, "modifier", None)
        .map(|m| lower_modifier_chain(m, ctx, hooks))
        .unwrap_or_default();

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
            "min" | "max" | "step" => {
                modi.attrs.push((name.to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value))));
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

    let open = format_opening_tag("Slider", &modi, true);
    vec![format!("{pad}{open}")]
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

fn lower_option_call(
    tag: &str,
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

    let mut text_expr: Option<&Expr> = None;
    for arg in args {
        let Some(name) = arg.name.as_deref() else {
            continue;
        };
        match name {
            "value" => modi.attrs.push(("value".to_string(), format_jsx_attr_val(&arg.value, ctx))),
            "label" => modi.attrs.push(("label".to_string(), format_jsx_attr_val(&arg.value, ctx))),
            "text" => text_expr = Some(&arg.value),
            "disabled" => modi
                .attrs
                .push(("disabled".to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value)))),
            _ => {}
        }
    }

    if let Some(te) = text_expr {
        let inline_content = format_inline_text_expr(te, ctx);
        let open = format_opening_tag(tag, &modi, false);
        return vec![format!("{pad}{open}{inline_content}</{tag}>")];
    }

    emit_container(tag, &modi, trailing_lambda, ctx, hooks, indent, &pad)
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
                    modi.attrs
                        .push(("value".to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value))));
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
                    modi.attrs
                        .push(("value".to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value))));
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

fn lower_meter_call(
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
        let name = arg.name.as_deref().unwrap_or(if idx == 0 { "value" } else { "" });
        if matches!(name, "value" | "min" | "max" | "low" | "high" | "optimum") {
            modi.attrs.push((name.to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value))));
        }
    }

    let open = format_opening_tag("meter", &modi, true);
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
        matches!(a.name.as_deref(), Some("painter" | "bitmap"))
            || is_painter_resource_call(&a.value, ctx)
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
            "imageVector" | "name" | "icon" => {
                let (icon_name, fill_opt) = resolve_icon_vector(&arg.value, ctx);
                modi.attrs.push(("name".to_string(), icon_name));
                if let Some(fill) = fill_opt {
                    modi.attrs.push(("fill".to_string(), format!("\"{fill}\"")));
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
                modi.styles.retain(|(k, _)| k != "width" && k != "height");
                modi.attrs.push(("size".to_string(), format!("{{{wv}}}")));
            }
        }
    }

    let open = format_opening_tag("Icon", &modi, true);
    vec![format!("{pad}{open}")]
}

fn resolve_icon_vector(expr: &Expr, ctx: &ExprLowerContext) -> (String, Option<&'static str>) {
    if let Expr::StringLit(s, _) = expr {
        return (format!("\"{s}\""), None);
    }
    // Check `Icons.Outlined.FavoriteBorder` or `Icons.AutoMirrored.Filled.ArrowBack`
    let mut parts = Vec::new();
    collect_member_chain(expr, &mut parts);
    if !parts.is_empty() {
        let last = parts.last().map(String::as_str).unwrap_or("");
        let is_outlined = parts.iter().any(|p| p == "Outlined");
        let base = last.strip_suffix("Border").unwrap_or(last);
        let mapped = match base {
            "ArrowBack" => "back",
            "ArrowForward" => "forward",
            "Favorite" => "favorite",
            other => {
                return (
                    format!("\"{}\"", crate::lower::styles::camel_to_kebab(other)),
                    if is_outlined { Some("outline") } else { None },
                );
            }
        };
        return (format!("\"{mapped}\""), if is_outlined { Some("outline") } else { None });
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
    if matches!(
        fn_name.as_str(),
        "Text" | "Paragraph" | "P" | "Span" | "H1" | "H2" | "H3" | "H4" | "H5" | "H6" | "Label"
    ) {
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
            let mut tmp = Vec::new();
            apply_text_style_expr(style_expr, ctx, &mut tmp);
            if tmp.iter().any(|(k, _)| k == "lineHeight") {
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
    if tag != "HStack" || ctx.tight_line_height_scale.is_none() {
        child_ctx.tight_line_height_scale = None;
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
