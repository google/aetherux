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

//! Lowers SwiftUI `Grid` / `GridRow`, `Table` / `TableColumn`, and semantic
//! table/list/disclosure elements (`Thead`, `Tbody`, `Tr`, `Th`, `Td`,
//! `Details`, `Summary`, `DisclosureGroup`, `Ul`, `Ol`, `Li`) into TSX.

use crate::ast::{CallArg, ClosureExpr, Expr, Stmt};
use crate::expr::ExprLowerContext;
use crate::lower::components::{
    extract_single_unstyled_text_child, format_inline_text_expr, format_opening_tag,
    lower_stmt_list_to_jsx,
};
use crate::lower::modifiers::{
    format_jsx_attr_val, wrap_with_outer_layers, LoweredModifier, LoweredViewModifiers,
};
use crate::lower::state_hooks::ExtractedHooks;
use crate::lower::styles::{find_arg, lower_dimension_style_val, lower_horizontal_alignment};

/// Maps a semantic table, list, or disclosure View name to its HTML tag.
pub fn resolve_table_or_list_tag(fn_name: &str) -> Option<&'static str> {
    match fn_name {
        "DataTable" | "Table" => Some("table"),
        "TableCaption" | "Caption" => Some("caption"),
        "ColGroup" => Some("colgroup"),
        "Col" => Some("col"),
        "Thead" | "THead" => Some("thead"),
        "Tbody" | "TBody" | "TableBody" | "TableSection" => Some("tbody"),
        "Tfoot" | "TFoot" | "TableFooter" => Some("tfoot"),
        "DataTableRow" | "TableRow" | "TableHeaderRow" | "Tr" => Some("tr"),
        "TableHeader" | "Th" => Some("th"),
        "TableCell" | "Td" => Some("td"),
        "UnorderedList" | "Ul" => Some("ul"),
        "OrderedList" | "Ol" => Some("ol"),
        "ListItem" | "Li" => Some("li"),
        "DescriptionList" | "Dl" => Some("dl"),
        "DescriptionTerm" | "Dt" => Some("dt"),
        "DescriptionDetails" | "Dd" => Some("dd"),
        "Details" => Some("details"),
        "Summary" => Some("summary"),
        "Fieldset" => Some("fieldset"),
        "Legend" => Some("legend"),
        _ => None,
    }
}

/// Lowers SwiftUI `Grid(alignment:horizontalSpacing:verticalSpacing:) { GridRow { ... } }`.
pub fn lower_swiftui_grid_call(
    fn_name: &str,
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    if fn_name == "GridRow" {
        let mut row_modi = view_mods.inner;
        row_modi.styles.push(("width".to_string(), "'100%'".to_string()));
        if !row_modi.styles.iter().any(|(k, _)| k == "gap") {
            row_modi.styles.push(("gap".to_string(), "8".to_string()));
        }
        let Some(tc) = trailing_closure else {
            return vec![format!("{pad}{}", format_opening_tag("HStack", &row_modi, true))];
        };
        let mut lines = Vec::new();
        lines.push(format!("{pad}{}", format_opening_tag("HStack", &row_modi, false)));
        lines.extend(crate::lower::components::lower_stmt_list_to_jsx_with_parent(
            &tc.body,
            true,
            ctx,
            hooks,
            indent + 2,
        ));
        lines.push(format!("{pad}</HStack>"));
        return wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent);
    }

    // `Grid(...)`
    if let Some(al) = find_arg(args, "alignment", None) {
        if let Some(ai) = lower_horizontal_alignment(al) {
            view_mods.inner.styles.push(("alignItems".to_string(), ai));
        }
    }
    let v_space = find_arg(args, "verticalSpacing", None)
        .map(|e| lower_dimension_style_val(e, ctx))
        .unwrap_or_else(|| "8".to_string());
    view_mods.inner.styles.push(("gap".to_string(), v_space));

    let Some(tc) = trailing_closure else {
        return vec![format!("{pad}{}", format_opening_tag("VStack", &view_mods.inner, true))];
    };
    let mut lines = Vec::new();
    lines.push(format!("{pad}{}", format_opening_tag("VStack", &view_mods.inner, false)));
    lines.extend(lower_stmt_list_to_jsx(&tc.body, ctx, hooks, indent + 2));
    lines.push(format!("{pad}</VStack>"));
    wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent)
}

/// Lowers `Table` (including SwiftUI `Table(rows) { TableColumn("Name") { row in ... } }` AND
/// semantic HTML `Table { Thead { ... } Tbody { ... } }`), `DisclosureGroup`, and list/table tags.
pub fn lower_table_or_list_call(
    tag: &str,
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    mut view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);

    // Check SwiftUI data-driven `Table(items) { TableColumn("Col") { item in ... } }`!
    if tag == "table" && !args.is_empty() && args[0].label.is_none() {
        if let Some(tc) = trailing_closure {
            if let Some(data_table) =
                try_lower_swiftui_data_table(&args[0].value, tc, &view_mods, ctx, hooks, indent)
            {
                return data_table;
            }
        }
    }

    for arg in args {
        let Some(lbl) = arg.label.as_deref() else {
            continue;
        };
        match lbl {
            "id" => {
                view_mods.inner.attrs.push(("id".to_string(), format_jsx_attr_val(&arg.value, ctx)))
            }
            "scope" => view_mods
                .inner
                .attrs
                .push(("scope".to_string(), format_jsx_attr_val(&arg.value, ctx))),
            "colSpan" | "colspan" => view_mods
                .inner
                .attrs
                .push(("colSpan".to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value)))),
            "rowSpan" | "rowspan" => view_mods
                .inner
                .attrs
                .push(("rowSpan".to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value)))),
            "open" | "isExpanded" => view_mods
                .inner
                .attrs
                .push(("open".to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value)))),
            // `Col(width: "30%")`: a `<col>`'s CSS width.
            "width" if tag == "col" => view_mods
                .inner
                .styles
                .push(("width".to_string(), lower_dimension_style_val(&arg.value, ctx))),
            "span" if tag == "col" => view_mods
                .inner
                .attrs
                .push(("span".to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value)))),
            _ => {}
        }
    }

    let text_bearing =
        matches!(tag, "caption" | "th" | "td" | "summary" | "li" | "dt" | "dd" | "legend");
    // Title convenience initializer, e.g. `TableCell("12ms")` (like `Button("Save")`).
    if let (true, None, Some(first)) =
        (text_bearing, trailing_closure, args.first().filter(|a| a.label.is_none()))
    {
        let open = format_opening_tag(tag, &view_mods.inner, false);
        let txt = format_inline_text_expr(&first.value, ctx);
        return wrap_with_outer_layers(
            vec![format!("{pad}{open}{txt}</{tag}>")],
            &view_mods.outer_wrappers,
            ctx,
            hooks,
            indent,
        );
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

    if text_bearing {
        if let Some(inline_txt) = extract_single_unstyled_text_child(&tc.body, ctx) {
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

    let mut lines = Vec::new();
    let open = format_opening_tag(tag, &view_mods.inner, false);
    lines.push(format!("{pad}{open}"));
    lines.extend(lower_stmt_list_to_jsx(&tc.body, ctx, hooks, indent + 2));
    lines.push(format!("{pad}</{tag}>"));
    wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent)
}

fn try_lower_swiftui_data_table(
    data_expr: &Expr,
    tc: &ClosureExpr,
    view_mods: &LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Option<Vec<String>> {
    let mut columns: Vec<(&Expr, Option<&Expr>, Option<&ClosureExpr>)> = Vec::new();
    for stmt in &tc.body {
        if let Stmt::Expr(expr) = stmt {
            let (base_expr, _) = crate::lower::modifiers::split_view_and_modifiers(expr);
            if let Expr::Call { callee, args, trailing_closure: col_tc, .. } = base_expr {
                if matches!(callee.as_ref(), Expr::Ident(n, _) if n == "TableColumn")
                    && !args.is_empty()
                {
                    let header = &args[0].value;
                    let value_kp = find_arg(args, "value", Some(1));
                    columns.push((header, value_kp, col_tc.as_deref()));
                }
            }
        }
    }
    if columns.is_empty() {
        return None;
    }

    let pad = " ".repeat(indent);
    let coll_js = ctx.lower_expr(data_expr);
    let open = format_opening_tag("table", &view_mods.inner, false);
    let mut lines = Vec::new();
    lines.push(format!("{pad}{open}"));
    lines.push(format!("{pad}  <thead>"));
    lines.push(format!("{pad}    <tr>"));
    for (hdr, _, _) in &columns {
        let h_txt = crate::lower::components::format_inline_text_expr(hdr, ctx);
        lines.push(format!("{pad}      <th>{h_txt}</th>"));
    }
    lines.push(format!("{pad}    </tr>"));
    lines.push(format!("{pad}  </thead>"));
    lines.push(format!("{pad}  <tbody>"));
    lines.push(format!("{pad}    {{{coll_js}.map((__row: any, __rIdx: number) => ("));
    lines.push(format!("{pad}      <tr key={{__row.id ?? __rIdx}}>"));
    for (_, val_kp, col_tc) in &columns {
        if let Some(c_cl) = col_tc {
            let mut row_ctx = ctx.clone();
            let row_param = c_cl
                .params
                .first()
                .and_then(|p| match p {
                    crate::ast::ClosureParam::Single { name, .. } => Some(name.clone()),
                    _ => None,
                })
                .unwrap_or_else(|| "__p0".to_string());
            row_ctx.aliases.insert(row_param, "__row".to_string());
            let cell_lines = lower_stmt_list_to_jsx(&c_cl.body, &row_ctx, hooks, indent + 10);
            lines.push(format!("{pad}        <td>"));
            lines.extend(cell_lines);
            lines.push(format!("{pad}        </td>"));
        } else if let Some(Expr::KeyPath { path, .. }) = val_kp {
            lines.push(format!("{pad}        <td>{{__row.{}}}</td>", path.join(".")));
        } else {
            lines.push(format!("{pad}        <td />"));
        }
    }
    lines.push(format!("{pad}      </tr>"));
    lines.push(format!("{pad}    ))}}"));
    lines.push(format!("{pad}  </tbody>"));
    lines.push(format!("{pad}</table>"));

    Some(wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent))
}

/// Lowers `DisclosureGroup("Advanced") { ... }` and
/// `DisclosureGroup { ... } label: { Text("Advanced").bold() }` into
/// `<details><summary>...</summary>...</details>`.
#[allow(clippy::too_many_arguments)]
pub fn lower_disclosure_group_call(
    args: &[CallArg],
    trailing_closure: Option<&ClosureExpr>,
    additional_trailing_closures: &[(String, ClosureExpr)],
    view_mods: LoweredViewModifiers,
    ctx: &ExprLowerContext,
    hooks: &ExtractedHooks,
    indent: usize,
) -> Vec<String> {
    let pad = " ".repeat(indent);
    let mut modi = view_mods.inner;
    if let Some(exp_e) = find_arg(args, "isExpanded", None) {
        modi.attrs.push(("open".to_string(), format!("{{{}}}", ctx.lower_expr(exp_e))));
    }
    // SwiftUI's DisclosureGroup fills the proposed width (its label row is flexible).
    if !modi.styles.iter().any(|(k, _)| matches!(k.as_str(), "width" | "alignSelf")) {
        modi.styles.push(("alignSelf".to_string(), "'stretch'".to_string()));
    }
    let open = format_opening_tag("details", &modi, false);
    let mut lines = Vec::new();
    lines.push(format!("{pad}{open}"));
    let sum_open = format_opening_tag("summary", &LoweredModifier::default(), false);
    if let Some((_, label_cl)) = additional_trailing_closures.iter().find(|(l, _)| l == "label") {
        lines.push(format!("{pad}  {sum_open}"));
        lines.extend(lower_stmt_list_to_jsx(&label_cl.body, ctx, hooks, indent + 4));
        lines.push(format!("{pad}  </summary>"));
    } else if let Some(title_e) = args.first().filter(|a| a.label.is_none()).map(|a| &a.value) {
        let sum_txt = crate::lower::components::format_inline_text_expr(title_e, ctx);
        lines.push(format!("{pad}  {sum_open}{sum_txt}</summary>"));
    }
    if let Some(tc) = trailing_closure {
        lines.extend(lower_stmt_list_to_jsx(&tc.body, ctx, hooks, indent + 2));
    }
    lines.push(format!("{pad}</details>"));
    wrap_with_outer_layers(lines, &view_mods.outer_wrappers, ctx, hooks, indent)
}
