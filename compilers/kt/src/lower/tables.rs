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

//! Lowers Compose semantic table, list, and disclosure elements (`Table`,
//! `TableCaption`/`Caption`, `ColGroup`, `Col`, `Thead`, `Tbody`, `Tfoot`,
//! `TableRow`/`Tr`, `TableHeader`/`Th`, `TableCell`/`Td`, `Ul`, `Ol`, `Li`,
//! `Dl`, `Dt`, `Dd`, `Details`, `Summary`, `Fieldset`, `Legend`) into
//! canonical HTML/TSX tags.

use crate::ast::{CallArg, Expr, LambdaExpr};
use crate::expr::ExprLowerContext;
use crate::lower::components::{
    extract_single_unstyled_text_child, format_opening_tag, lower_stmt_list_to_jsx,
};
use crate::lower::modifiers::{format_jsx_attr_val, lower_modifier_chain};
use crate::lower::state_hooks::ExtractedHooks;
use crate::lower::styles::find_arg;

/// Maps a Compose table/list/disclosure function name to its canonical HTML tag.
pub fn resolve_table_or_list_tag(fn_name: &str) -> Option<&'static str> {
    match fn_name {
        "Table" => Some("table"),
        "TableCaption" | "Caption" => Some("caption"),
        "ColGroup" | "Colgroup" => Some("colgroup"),
        "Col" => Some("col"),
        "Thead" | "THead" => Some("thead"),
        "Tbody" | "TBody" | "TableBody" => Some("tbody"),
        "Tfoot" | "TFoot" | "TableFooter" => Some("tfoot"),
        "TableRow" | "Tr" => Some("tr"),
        "TableHeader" | "TableHeaderCell" | "Th" => Some("th"),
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

/// Lowers a table, list, or disclosure composable call into JSX lines.
pub fn lower_table_or_list_call(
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

    for arg in args {
        let Some(name) = arg.name.as_deref() else {
            continue;
        };
        if name == "modifier" {
            continue;
        }
        match name {
            "id" => modi.attrs.push(("id".to_string(), format_jsx_attr_val(&arg.value, ctx))),
            "scope" | "tableScope" => {
                modi.attrs.push(("scope".to_string(), format_jsx_attr_val(&arg.value, ctx)));
            }
            "colSpan" | "colspan" => {
                modi.attrs
                    .push(("colSpan".to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value))));
            }
            "rowSpan" | "rowspan" => {
                modi.attrs
                    .push(("rowSpan".to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value))));
            }
            "span" => {
                modi.attrs
                    .push(("span".to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value))));
            }
            "open" => {
                if matches!(arg.value, Expr::BoolLit(true, _)) {
                    modi.attrs.push(("open".to_string(), "{true}".to_string()));
                } else {
                    modi.attrs
                        .push(("open".to_string(), format!("{{{}}}", ctx.lower_expr(&arg.value))));
                }
            }
            _ => {}
        }
    }

    let Some(tl) = trailing_lambda else {
        let open = format_opening_tag(tag, &modi, true);
        return vec![format!("{pad}{open}")];
    };

    // For leaf-like text containers (`caption`, `th`, `td`, `summary`, `li`, `dt`, `dd`, `legend`),
    // if the body is a single unstyled `Text(...)`, emit the text directly inside the tag.
    if matches!(tag, "caption" | "th" | "td" | "summary" | "li" | "dt" | "dd" | "legend") {
        if let Some(inline_text) = extract_single_unstyled_text_child(&tl.body, ctx) {
            let open = format_opening_tag(tag, &modi, false);
            return vec![format!("{pad}{open}{inline_text}</{tag}>")];
        }
    }

    let mut out = Vec::new();
    let open = format_opening_tag(tag, &modi, false);
    out.push(format!("{pad}{open}"));
    out.extend(lower_stmt_list_to_jsx(&tl.body, ctx, hooks, indent + 2));
    out.push(format!("{pad}</{tag}>"));
    out
}
