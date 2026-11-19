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

//! Tables: `DataTable`, a `Table` with semantic headers, and `TableView.list`
//! (two_dimensional_scrollables) -> the internal table sections (`TableColGroup`,
//! `TableHead`, `TableBody`, `TableFoot` of `TableRow`s of `TableHeaderCell` / `TableCell`).

use super::{semantics_header_child, Arg, Call, Ex, Lowered};
use crate::syntax::Kind;

const TABLE_ROWS: &str = "AE2012";

/// `DataTable(columns: [DataColumn(label: ...)], rows: [DataRow(cells: [DataCell(...)])])` ->
/// a `<thead>` of column headers and a `<tbody>` of rows; a leading `Semantics(header: true,
/// child: x)` cell is a row header. `rows` / `columns` may also be
/// `items.map((r) => DataRow(...)).toList()`, or list literals with collection-`for` / `if` /
/// spread elements: each lowers to a repeated `<tr>` (`DataRow`, `DataColumn`, and `DataCell`
/// lower on their own). Any other shape (a list held in a variable, a helper method's result)
/// is `AE2012`.
pub(super) fn data_table(call: &Call) -> Lowered {
    if call.ctor.is_some() {
        return Lowered::Keep;
    }
    let (cols, rows) = (call.named("columns"), call.named("rows"));
    if cols.is_none() && rows.is_none() {
        return Lowered::Keep;
    }
    let lowered = cols
        .zip(rows)
        .and_then(|(cols, rows)| Some((items(cols, &column_header)?, items(rows, &body_row)?)));
    let Some((heads, body)) = lowered else {
        let arg = if rows.is_some() { "rows" } else { "columns" };
        return Lowered::Unsupported {
            code: TABLE_ROWS,
            message: format!(
                "`DataTable({arg}: ...)` must be a list literal (with `for` / `if` / spread elements) or `items.map((x) => ...).toList()` so its rows can be lowered"
            ),
        };
    };
    let mut args: Vec<Arg> = call
        .args
        .iter()
        .filter(|a| {
            !matches!(
                a.name.as_deref(),
                Some(
                    "columns"
                        | "rows"
                        | "sortColumnIndex"
                        | "sortAscending"
                        | "onSelectAll"
                        | "showCheckboxColumn"
                        | "headingRowColor"
                        | "dataRowColor"
                        | "horizontalMargin"
                        | "checkboxHorizontalMargin"
                        | "dividerThickness"
                        | "clipBehavior"
                )
            )
        })
        .cloned()
        .collect();
    args.push(Arg::named(
        "children",
        format!(
            "[TableHead(children: [TableRow(children: [{heads}])]), TableBody(children: [{body}])]"
        ),
    ));
    Lowered::Replace(Call::new("DataTable", args).render())
}

/// The items of a `columns:` / `rows:` argument, joined by `, `: a list literal's elements
/// (`convert` for a plain item; a `for` / `if` / spread element as written), or
/// `...items.map((x) => ...)` for a `.map(...)` / `.map(...).toList()`.
fn items(a: &Ex, convert: &dyn Fn(&Ex) -> Option<String>) -> Option<String> {
    if let Some(list) = a.list() {
        let mut out = Vec::new();
        for item in &list {
            let is_ctrl_or_spread = match &item.node().kind {
                Kind::Group { tag: "for" | "if", .. } => true,
                Kind::Prefix { op, .. } => op == "..." || op == "...?",
                _ => false,
            };
            if is_ctrl_or_spread {
                out.push(item.text().to_string());
            } else {
                out.push(convert(item)?);
            }
        }
        return Some(out.join(", "));
    }
    let text = a.text().trim();
    let text = text.strip_suffix(".toList()").unwrap_or(text);
    (text.contains(".map(") && text.ends_with(')')).then(|| format!("...{text}"))
}

fn column_header(item: &Ex) -> Option<String> {
    let label = item.call()?.named("label")?.text().to_string();
    Some(format!("TableHeaderCell(scope: 'col', child: {label})"))
}

fn body_row(item: &Ex) -> Option<String> {
    let row = item.call()?;
    let cells = row.named("cells")?;
    let Some(cells) = cells.list() else { return Some(item.text().to_string()) };
    let mut out = Vec::new();
    for (idx, cell) in cells.iter().enumerate() {
        let child = cell.call()?.positional()?.clone();
        // A leading `Semantics(header: true, child: x)` cell is a row header.
        out.push(match (idx == 0).then(|| semantics_header_child(&child)).flatten() {
            Some(h) => format!("TableHeaderCell(scope: 'row', child: {h})"),
            None => format!("TableCell(child: {})", child.text()),
        });
    }
    Some(format!("TableRow(children: [{}])", out.join(", ")))
}

/// `DataRow(cells: [...])` -> `TableRow(children: [...])` (a row built by `.map(...)` or a
/// collection-`for`).
pub(super) fn data_row(call: &Call) -> Lowered {
    if call.ctor.is_some() {
        return Lowered::Keep;
    }
    let args = call
        .args
        .iter()
        .filter_map(|a| match a.name.as_deref() {
            Some("cells") => Some(Arg::named("children", a.value.text())),
            Some(_) => None,
            None => Some(a.clone()),
        })
        .collect();
    Lowered::Replace(Call::new("TableRow", args).render())
}

/// `DataColumn(label: x)` -> `TableHeaderCell(scope: 'col', child: x)`.
pub(super) fn data_column(call: &Call) -> Lowered {
    if call.ctor.is_some() {
        return Lowered::Keep;
    }
    match call.named("label") {
        Some(label) => {
            Lowered::Replace(format!("TableHeaderCell(scope: 'col', child: {})", label.text()))
        }
        None => Lowered::unsupported("`DataColumn` needs a `label:` to lower to a column header"),
    }
}

/// `DataCell(x)` -> `TableCell(child: x)`.
pub(super) fn data_cell(call: &Call) -> Lowered {
    if call.ctor.is_some() {
        return Lowered::Keep;
    }
    match call.positional() {
        Some(child) => Lowered::Replace(format!("TableCell(child: {})", child.text())),
        None => Lowered::unsupported("`DataCell` needs a child widget to lower to a table cell"),
    }
}

/// `Table(columnWidths: {0: FractionColumnWidth(.3), ...}, children: [TableRow(...)])` whose
/// header cells are `Semantics(header: true, child: ...)` -> the internal table sections
/// (`<colgroup>`, `<thead>` with column headers, `<tbody>` with row headers). `children` must
/// be a list literal (`AE2012`).
pub(super) fn semantic_table(call: &Call) -> Lowered {
    if call.ctor.is_some() {
        return Lowered::Keep;
    }
    let Some(children) = call.named("children") else { return Lowered::Keep };
    let Some(items) = children.list() else {
        return Lowered::Unsupported {
            code: TABLE_ROWS,
            message: "`Table(children: ...)` must be a list literal of `TableRow`s (with `for` / `if` / spread elements) so its rows can be lowered".to_string(),
        };
    };
    let rows: Vec<Vec<Ex>> = items
        .iter()
        .filter_map(|r| {
            let row = r.call()?;
            if row.name != "TableRow" {
                return None;
            }
            row.named("children")?.list()
        })
        .collect();
    if rows.is_empty() {
        return Lowered::Keep;
    }
    // Unwraps `TableCell(child: x)` and detects `Semantics(header: true, child: x)`.
    let cell = |a: &Ex| -> (bool, String) {
        let inner = a
            .call()
            .filter(|c| c.name == "TableCell" && c.ctor.is_none())
            .and_then(|c| c.named("child").cloned());
        let target = inner.as_ref().unwrap_or(a);
        match semantics_header_child(target) {
            Some(h) => (true, h),
            None => (false, target.text().to_string()),
        }
    };
    let head_is_header = rows[0].iter().all(|c| cell(c).0);
    let any_row_header = rows.iter().skip(1).any(|r| r.first().is_some_and(|c| cell(c).0));
    let widths = call.named("columnWidths");
    if !head_is_header && !any_row_header && widths.is_none() {
        return Lowered::Keep;
    }
    let mut sections = Vec::new();
    if let Some(entries) = widths.and_then(Ex::map_pairs) {
        let cols: Vec<String> = entries
            .iter()
            .map(|(_k, v)| {
                let factor = v
                    .find_call("FractionColumnWidth")
                    .and_then(|c| c.positional().map(|p| p.text().to_string()));
                match factor {
                    Some(f) => format!("FractionallySizedBox(widthFactor: {f}, child: TableCol())"),
                    None => "TableCol()".to_string(),
                }
            })
            .collect();
        sections.push(format!("TableColGroup(children: [{}])", cols.join(", ")));
    }
    let body_rows = if head_is_header {
        let heads: Vec<String> = rows[0]
            .iter()
            .map(|c| format!("TableHeaderCell(scope: 'col', child: {})", cell(c).1))
            .collect();
        sections.push(format!("TableHead(children: [TableRow(children: [{}])])", heads.join(", ")));
        &rows[1..]
    } else {
        &rows[..]
    };
    let body: Vec<String> = body_rows
        .iter()
        .map(|r| {
            let cells: Vec<String> = r
                .iter()
                .enumerate()
                .map(|(idx, c)| match cell(c) {
                    (true, x) if idx == 0 => format!("TableHeaderCell(scope: 'row', child: {x})"),
                    (_, x) => format!("TableCell(child: {x})"),
                })
                .collect();
            format!("TableRow(children: [{}])", cells.join(", "))
        })
        .collect();
    sections.push(format!("TableBody(children: [{}])", body.join(", ")));
    let mut args: Vec<Arg> = call
        .args
        .iter()
        .filter(|a| {
            !matches!(
                a.name.as_deref(),
                Some("children" | "columnWidths" | "border" | "defaultVerticalAlignment")
            )
        })
        .cloned()
        .collect();
    args.push(Arg::named("children", format!("[{}]", sections.join(", "))));
    Lowered::Replace(Call::new("DataTable", args).render())
}

/// `TableView.list(pinnedRowCount: n, columnBuilder: ..., rowBuilder: ...,
/// cells: [[TableViewCell(...), ...], ...])` -> the internal table sections:
///
/// - the first `pinnedRowCount` rows are `<thead>` column headers;
/// - `columnBuilder: (i) => TableSpan(extent: FractionalTableSpanExtent(f))` (one `f` for every
///   column, or `const [f0, f1, ...][i]`) is `<colgroup>`;
/// - `rowBuilder: (i) => i == k ? TableSpan(... TableSpanBorder(leading: ...)) : ...`, for the last
///   row `k`, makes that row the `<tfoot>`;
/// - `TableViewCell(columnMergeStart: a, columnMergeSpan: n)` is one cell with `colSpan: n`
///   (TableView repeats a merged cell at every index it covers; the copies after the first are
///   dropped);
/// - a leading `Semantics(header: true, child: x)` cell is a row header.
pub(super) fn table_view(call: &Call) -> Lowered {
    if call.ctor.as_deref() != Some("list") {
        return Lowered::unsupported(format!(
            "`{}` cannot be lowered; use `TableView.list(cells: [[...], ...])`",
            call.callee()
        ));
    }
    let Some(rows) = call.named("cells").and_then(Ex::list) else {
        return Lowered::unsupported(
            "`TableView.list(cells:)` must be a list literal of rows, each a list literal of `TableViewCell`s",
        );
    };
    let pinned: usize =
        call.named("pinnedRowCount").and_then(|a| a.text().parse().ok()).unwrap_or(0);
    let ncols = rows.iter().filter_map(|r| r.list().map(|c| c.len())).max().unwrap_or(0);
    let footer = call
        .named("rowBuilder")
        .and_then(footer_row)
        .filter(|&k| k + 1 == rows.len() && k >= pinned);

    let mut sections = Vec::new();
    if let Some(widths) = call.named("columnBuilder").and_then(|cb| column_fractions(cb, ncols)) {
        let cols: Vec<String> = widths
            .iter()
            .map(|f| format!("FractionallySizedBox(widthFactor: {f}, child: TableCol())"))
            .collect();
        sections.push(format!("TableColGroup(children: [{}])", cols.join(", ")));
    }
    let (mut head, mut body, mut foot) = (Vec::new(), Vec::new(), Vec::new());
    for (r_idx, row) in rows.iter().enumerate() {
        let Some(cells) = row.list() else { continue };
        let mut out = Vec::new();
        for (c_idx, cell) in cells.iter().enumerate() {
            let Some(cell) = cell.call() else { continue };
            let Some(child) = cell.named("child") else { continue };
            let merge_start: Option<usize> =
                cell.named("columnMergeStart").and_then(|a| a.text().parse().ok());
            if merge_start.is_some_and(|m| m != c_idx) {
                continue;
            }
            let span: usize =
                cell.named("columnMergeSpan").and_then(|a| a.text().parse().ok()).unwrap_or(1);
            let span_arg = if span > 1 { format!("colSpan: {span}, ") } else { String::new() };
            let header = semantics_header_child(child);
            out.push(if r_idx < pinned {
                let x = header.unwrap_or_else(|| child.text().to_string());
                format!("TableHeaderCell(scope: 'col', {span_arg}child: {x})")
            } else {
                match header {
                    Some(x) if c_idx == 0 => {
                        format!("TableHeaderCell(scope: 'row', {span_arg}child: {x})")
                    }
                    _ => format!("TableCell({span_arg}child: {})", child.text()),
                }
            });
        }
        let tr = format!("TableRow(children: [{}])", out.join(", "));
        if r_idx < pinned {
            head.push(tr);
        } else if Some(r_idx) == footer {
            foot.push(tr);
        } else {
            body.push(tr);
        }
    }
    if !head.is_empty() {
        sections.push(format!("TableHead(children: [{}])", head.join(", ")));
    }
    sections.push(format!("TableBody(children: [{}])", body.join(", ")));
    if !foot.is_empty() {
        sections.push(format!("TableFoot(children: [{}])", foot.join(", ")));
    }
    let mut args = Vec::new();
    if let Some(k) = call.named("key") {
        args.push(Arg::named("key", k.text()));
    }
    args.push(Arg::named("children", format!("[{}]", sections.join(", "))));
    Lowered::Replace(Call::new("DataTable", args).render())
}

/// The row a `rowBuilder: (i) => i == k ? <span with a leading border> : ...` gives a leading
/// (top) border: the footer convention.
fn footer_row(rb: &Ex) -> Option<usize> {
    let param = rb.closure_first_param()?;
    let mut found = None;
    rb.node().walk(&mut |n| {
        if found.is_some() {
            return;
        }
        let Kind::Ternary { cond, then, .. } = &n.kind else { return };
        let then_branch = rb.code().text(&then.range);
        if !(then_branch.contains("TableSpanBorder(") && then_branch.contains("leading:")) {
            return;
        }
        let Kind::Group { tag: "binary", children } = &cond.kind else { return };
        if children.len() != 2 {
            return;
        }
        let mid = rb.code().text(&(children[0].range.end..children[1].range.start)).trim();
        if mid != "==" {
            return;
        }
        let lhs = rb.code().text(&children[0].range).trim();
        let rhs = rb.code().text(&children[1].range).trim();
        let idx = if lhs == param {
            rhs.parse::<usize>().ok()
        } else if rhs == param {
            lhs.parse::<usize>().ok()
        } else {
            None
        };
        if idx.is_some() {
            found = idx;
        }
    });
    found
}

/// Per-column width fractions of a `columnBuilder`: one `FractionalTableSpanExtent(f)` for all
/// `ncols` columns, or `FractionalTableSpanExtent(const [f0, f1, ...][i])`.
fn column_fractions(cb: &Ex, ncols: usize) -> Option<Vec<String>> {
    let call = cb.find_call("FractionalTableSpanExtent")?;
    let arg = call.positional()?;
    if let Kind::Group { tag: "index", children } = &arg.node().kind {
        if let Some(target) = children.first() {
            let list = arg.sub_node(target).list()?;
            let items: Vec<String> = list.iter().map(|a| a.text().to_string()).collect();
            return (!items.is_empty()).then_some(items);
        }
    }
    if let Some(list) = arg.list() {
        let items: Vec<String> = list.iter().map(|a| a.text().to_string()).collect();
        return (!items.is_empty()).then_some(items);
    }
    (matches!(arg.node().kind, Kind::Lit | Kind::Ident(_)) && ncols > 0)
        .then(|| vec![arg.text().to_string(); ncols])
}
