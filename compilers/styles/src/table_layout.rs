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

//! CSS table semantics the native renderers lack, folded into cell styles at link time.
//!
//! Android and iOS lay a table out as flex rows: each `tr` is a horizontal stack and each `td` /
//! `th` a child that stretches to the row's height. Two table-only properties mean nothing to
//! that layout, so the linker rewrites them into properties it does honor:
//!
//! - **`vertical-align` on a cell** places the cell's content in the row's height (CSS 2.2
//!   §17.5.3). The cell is stretched, so `middle` / `bottom` become its block-axis alignment:
//!   `align_items` on a Box (whose block axis is `align_items`) or `justify_content` on a vertical
//!   Stack. `top` and `baseline` are where content already sits (baseline is approximated as top).
//!   An authored alignment, a horizontal Stack, or a `display` other than block / table-cell keeps
//!   the cell as it is.
//! - **`border-collapse: collapse` on a table** merges the borders of adjacent cells (§17.6.2):
//!   each shared edge draws one border, not two. The wider border wins; on a tie, the one from the
//!   cell before (inline axis) or above (block axis) wins (§17.6.2.1's tie-break when the styles
//!   match). The losing side is removed from its cell.
//!
//! Approximations of the collapse fold: the kept border stays inside its cell rather than being
//! centered on the grid line, table / row / row-group borders do not join the merge, `rowspan` is
//! ignored by it (the native column layout below honors it), rows that are repeated at runtime (an
//! `EACH`) only merge within a row, and a cell's physical `border-left` / `border-right` are read
//! as inline-start / inline-end (LTR).
//!
//! Web renders real tables (`<td>` is `display: table-cell`), so web resolves through
//! [`crate::resolve`] and never sees this fold.

use std::collections::HashMap;

use protobuf::AsView as _;

use layout_rust_proto::{
    BorderCollapse, BorderSide, BorderSideView, BorderStyle, CssAlign, CssDisplay,
    CssJustifyContent, LayoutStyle, NodeType, SemanticTag, StackDirection, UINodeMut, UINodeView,
    VerticalAlign,
};

use crate::cascade::{resolve, LinkOptions, ResolvedStyle};
use crate::intent::{is_stack_layout, StyleIntent};
use crate::rules::RuleIndex;

/// Cell borders a collapsing table removes, as logical edges.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DroppedEdges {
    pub top: bool,
    pub bottom: bool,
    pub inline_start: bool,
    pub inline_end: bool,
}

impl DroppedEdges {
    fn any(self) -> bool {
        self.top || self.bottom || self.inline_start || self.inline_end
    }
}

/// The edges each cell of a collapsing table drops, keyed by the cell's child-index path below
/// the table node.
pub type CollapseMap = HashMap<Vec<usize>, DroppedEdges>;

/// `td` / `th`.
pub fn is_cell(tag: SemanticTag) -> bool {
    matches!(tag, SemanticTag::Td | SemanticTag::Th)
}

/// A `table` whose resolved style collapses its borders.
pub fn is_collapsing_table(intent: &StyleIntent, resolved: &ResolvedStyle) -> bool {
    intent.semantic_tag == SemanticTag::Table
        && resolved.base.border_collapse() == BorderCollapse::Collapse
}

/// Folds the table semantics into one cell's resolved style, in every interaction combo. A no-op
/// for non-cells and when `opts.table_layout` is off.
pub fn fold_cell(
    intent: &StyleIntent,
    drops: DroppedEdges,
    opts: &LinkOptions,
    resolved: &mut ResolvedStyle,
) {
    if !opts.table_layout || !is_cell(intent.semantic_tag) {
        return;
    }
    for style in &mut resolved.combos {
        fold_vertical_align(intent.node_type, style);
        if drops.any() {
            drop_edges(style, drops);
        }
    }
    if let Some(base) = resolved.combos.first() {
        resolved.base = base.clone();
    }
}

fn fold_vertical_align(node_type: NodeType, style: &mut LayoutStyle) {
    let (align, justify) = match style.vertical_align() {
        VerticalAlign::Middle => (CssAlign::Center, CssJustifyContent::Center),
        VerticalAlign::Bottom => (CssAlign::FlexEnd, CssJustifyContent::FlexEnd),
        _ => return,
    };
    if !matches!(
        style.display(),
        CssDisplay::Unspecified | CssDisplay::Block | CssDisplay::TableCell
    ) {
        return;
    }
    match node_type {
        NodeType::Box => {
            if style.align_items() == CssAlign::Unspecified {
                style.set_align_items(align);
            }
        }
        t if is_stack_layout(t) => {
            if matches!(style.direction(), StackDirection::Unspecified | StackDirection::Vertical)
                && style.justify_content() == CssJustifyContent::Unspecified
            {
                style.set_justify_content(justify);
            }
        }
        _ => {}
    }
}

/// Visible width of one border side; 0 when the side draws nothing. Token widths, which only
/// resolve on the device, count as 1.
fn side_width(side: BorderSideView<'_>) -> f32 {
    if side.style() == BorderStyle::None {
        return 0.0;
    }
    let dim = side.width_dim();
    if side.has_width_dim() && dim.has_dp() {
        dim.dp().max(0.0)
    } else if side.width() > 0.0 {
        side.width()
    } else if side.has_width_dim() {
        1.0
    } else {
        0.0
    }
}

/// A cell's visible border widths, as the renderers draw them: the `border` shorthand and every
/// `border_sides` side whose style is set both paint.
#[derive(Clone, Copy, Debug, Default)]
struct EdgeWidths {
    top: f32,
    bottom: f32,
    inline_start: f32,
    inline_end: f32,
}

fn edge_widths(style: &LayoutStyle) -> EdgeWidths {
    let all = if style.has_border() { side_width(style.border()) } else { 0.0 };
    let sides = style.border_sides();
    let side = |has: bool, s: BorderSideView<'_>| if has { side_width(s) } else { 0.0 };
    let logical = |has_l: bool, l: BorderSideView<'_>, has_p: bool, p: BorderSideView<'_>| {
        let w = side(has_l, l);
        if has_l && w > 0.0 {
            w
        } else {
            side(has_p, p)
        }
    };
    EdgeWidths {
        top: all.max(side(sides.has_top(), sides.top())),
        bottom: all.max(side(sides.has_bottom(), sides.bottom())),
        inline_start: all.max(logical(
            sides.has_start(),
            sides.start(),
            sides.has_left(),
            sides.left(),
        )),
        inline_end: all.max(logical(
            sides.has_end(),
            sides.end(),
            sides.has_right(),
            sides.right(),
        )),
    }
}

/// Removes `drops` from `style`. A `border` shorthand is first spread over the sides it covers so
/// one edge can go without the others.
fn drop_edges(style: &mut LayoutStyle, drops: DroppedEdges) {
    if style.has_border() && style.border().style() != BorderStyle::None {
        let all: BorderSide = style.border().to_owned();
        style.clear_border();
        let mut sides = style.border_sides_mut();
        if !sides.has_top() {
            sides.set_top(all.clone());
        }
        if !sides.has_bottom() {
            sides.set_bottom(all.clone());
        }
        if !sides.has_start() && !sides.has_left() {
            sides.set_start(all.clone());
        }
        if !sides.has_end() && !sides.has_right() {
            sides.set_end(all);
        }
    }
    let mut sides = style.border_sides_mut();
    if drops.top {
        sides.clear_top();
    }
    if drops.bottom {
        sides.clear_bottom();
    }
    if drops.inline_start {
        sides.clear_start();
        sides.clear_left();
    }
    if drops.inline_end {
        sides.clear_end();
        sides.clear_right();
    }
}

/// One cell of a statically known row.
struct Cell {
    path: Vec<usize>,
    column: usize,
    span: usize,
    widths: EdgeWidths,
}

/// The edges every cell of the collapsing `table` drops (see the module comment).
pub fn collapse_map(table: UINodeView<'_>, index: &RuleIndex, opts: &LinkOptions) -> CollapseMap {
    // Runs of rows that are adjacent in the static tree; a repeated or unknown child breaks a run.
    let mut runs: Vec<Vec<Vec<Cell>>> = vec![Vec::new()];
    let row = |node: UINodeView<'_>, path: Vec<usize>| -> Vec<Cell> {
        let mut column = 0;
        node.children()
            .iter()
            .enumerate()
            .filter(|(_, c)| is_cell(c.semantic_tag()))
            .map(|(i, c)| {
                let span = (c.table_cell().column_span() as usize).clamp(1, 1000);
                let resolved = resolve(&StyleIntent::from_ui_node(c), index, opts);
                let cell = Cell {
                    path: [path.as_slice(), &[i]].concat(),
                    column,
                    span,
                    widths: edge_widths(&resolved.base),
                };
                column += span;
                cell
            })
            .collect()
    };
    let break_run = |runs: &mut Vec<Vec<Vec<Cell>>>| {
        if runs.last().is_some_and(|r| !r.is_empty()) {
            runs.push(Vec::new());
        }
    };
    for (i, child) in table.children().iter().enumerate() {
        match child.semantic_tag() {
            SemanticTag::Tr => runs.last_mut().unwrap().push(row(child, vec![i])),
            SemanticTag::Thead | SemanticTag::Tbody | SemanticTag::Tfoot => {
                for (j, r) in child.children().iter().enumerate() {
                    if r.semantic_tag() == SemanticTag::Tr {
                        runs.last_mut().unwrap().push(row(r, vec![i, j]));
                    } else {
                        break_run(&mut runs);
                        repeated_rows(r, vec![i, j], &row, &mut runs);
                    }
                }
            }
            SemanticTag::Caption | SemanticTag::Colgroup | SemanticTag::Col => {}
            _ => {
                break_run(&mut runs);
                repeated_rows(child, vec![i], &row, &mut runs);
            }
        }
    }

    let mut map = CollapseMap::new();
    for run in &runs {
        for (r, cells) in run.iter().enumerate() {
            for pair in cells.windows(2) {
                let (prev, cur) = (&pair[0], &pair[1]);
                let (end, start) = (prev.widths.inline_end, cur.widths.inline_start);
                if end > 0.0 && start > 0.0 {
                    if start > end {
                        map.entry(prev.path.clone()).or_default().inline_end = true;
                    } else {
                        map.entry(cur.path.clone()).or_default().inline_start = true;
                    }
                }
            }
            let Some(above) = r.checked_sub(1).map(|a| &run[a]) else { continue };
            for cur in cells {
                let Some(up) =
                    above.iter().find(|u| u.column <= cur.column && cur.column < u.column + u.span)
                else {
                    continue;
                };
                let (bottom, top) = (up.widths.bottom, cur.widths.top);
                if bottom > 0.0 && top > 0.0 {
                    if top > bottom {
                        map.entry(up.path.clone()).or_default().bottom = true;
                    } else {
                        map.entry(cur.path.clone()).or_default().top = true;
                    }
                }
            }
        }
    }
    map
}

/// Rows under a node that is not a row group (an `EACH` and the like): each is its own run, so its
/// cells merge only within the row.
fn repeated_rows(
    node: UINodeView<'_>,
    path: Vec<usize>,
    row: &dyn Fn(UINodeView<'_>, Vec<usize>) -> Vec<Cell>,
    runs: &mut Vec<Vec<Vec<Cell>>>,
) {
    if node.semantic_tag() == SemanticTag::Table {
        return;
    }
    if node.semantic_tag() == SemanticTag::Tr {
        runs.push(vec![row(node, path)]);
        runs.push(Vec::new());
        return;
    }
    for (i, child) in node.children().iter().enumerate() {
        repeated_rows(child, [path.as_slice(), &[i]].concat(), row, runs);
    }
}

/// `.ae-table th` / `.ae-table td` (aether-components.web.css): the look web gives the cells of a
/// table without a class. Padding 12 x 16, then the bottom rule.
const CELL_PADDING_BLOCK: f32 = 12.0;
const CELL_PADDING_INLINE: f32 = 16.0;
const CELL_RULE_TOKEN: &str = "color-border";
const HEADER_RULE_WIDTH: f32 = 2.0;
const DATA_RULE_WIDTH: f32 = 1.0;
const HEADER_FONT_WEIGHT: u32 = 600;

/// Gives every table under `node` (and `node` itself) the column layout a browser's table layout
/// gives its cells, which the native flex rows lack, whatever the dialect (JSX, Kotlin, Markdown)
/// that emitted it:
///
/// - **Columns.** Each cell of a row takes its columns' share of the row: the `<col>` widths of the
///   table's `<colgroup>` (`30%`, `25%`, ...) as flex weights, else one share per column, a cell
///   spanning `colSpan` columns. A flex basis of 0 makes the shares exact, so the columns of every
///   row line up. A cell with its own `flex-grow` or `width` keeps it.
/// - **Row spans.** A `rowSpan` cell covers its columns in the rows below it, which have no cell
///   there (HTML's table forming algorithm): their cells move past the covered columns, and the
///   covered columns' share of the row becomes an inline margin on the cell after them (or on the
///   row's last cell, when they end the row), so every cell stays under its own column. The
///   spanning cell keeps its own row's height: a flex row cannot reach into the rows below.
/// - **Look.** A table without a class gets `.ae-table`'s cell look (web-only CSS, so it is written
///   here): padding and a bottom rule (2px under a `th`, 1px under a `td`), and bold `th`. A cell's
///   own padding, border or weight wins; a table with a class is styled by its author.
///
/// Written into each cell's own style, below the author's: web lays out real tables and never
/// links, so it is untouched. Idempotent: a second pass finds the values set.
pub fn lay_out_native_tables(node: &mut UINodeMut<'_>) {
    if node.semantic_tag() == SemanticTag::Table {
        lay_out_table(node);
    }
    let mut children = node.children_mut();
    for i in 0..children.len() {
        if let Some(mut child) = children.get_mut(i) {
            lay_out_native_tables(&mut child);
        }
    }
}

/// The `<col>` widths of `table`'s column groups, as weights (percent), one per column; empty
/// when no column has a percentage width. A column without one gets an equal part of the rest.
fn column_weights(table: UINodeView<'_>) -> Vec<f32> {
    let widths: Vec<Option<f32>> = table
        .children()
        .iter()
        .filter(|c| c.semantic_tag() == SemanticTag::Colgroup)
        .flat_map(|group| {
            group
                .children()
                .iter()
                .filter(|c| c.semantic_tag() == SemanticTag::Col)
                .map(|col| {
                    let w = col.layout_style().width();
                    (col.has_layout_style()
                        && col.layout_style().has_width()
                        && w.has_percentage()
                        && w.percentage() > 0.0)
                        .then(|| w.percentage() * 100.0)
                })
                .collect::<Vec<_>>()
        })
        .collect();
    if widths.iter().all(Option::is_none) {
        return Vec::new();
    }
    let known: f32 = widths.iter().flatten().sum();
    let missing = widths.iter().filter(|w| w.is_none()).count();
    let rest = if missing > 0 { ((100.0 - known) / missing as f32).max(1.0) } else { 0.0 };
    widths.into_iter().map(|w| w.unwrap_or(rest)).collect()
}

/// Where each cell of one statically known row sits in the table's column grid.
#[derive(Debug, Default)]
struct RowPlan {
    /// `(child index, first column, column span)` of each cell, in order.
    cells: Vec<(usize, usize, usize)>,
    /// Columns that a cell of a row above, spanning down (`rowSpan`), covers in this row: the row
    /// has no cell there.
    covered: Vec<bool>,
}

/// The column grid of `rows` (a table's rows, top to bottom): each cell takes the first columns
/// to the right of the previous cell that no `rowSpan` cell from above still covers (HTML's
/// table forming algorithm, §4.9.12.1).
fn plan_rows(rows: &[UINodeView<'_>]) -> Vec<RowPlan> {
    // Rows each column stays covered for, counting the current one.
    let mut remaining: Vec<usize> = Vec::new();
    let mut plans = Vec::with_capacity(rows.len());
    for row in rows {
        let covered: Vec<bool> = remaining.iter().map(|&r| r > 0).collect();
        let mut plan = RowPlan { covered, ..RowPlan::default() };
        let mut column = 0usize;
        for (i, cell) in row.children().iter().enumerate() {
            if !is_cell(cell.semantic_tag()) {
                continue;
            }
            while remaining.get(column).is_some_and(|&r| r > 0) {
                column += 1;
            }
            let span = (cell.table_cell().column_span() as usize).clamp(1, 1000);
            let row_span = (cell.table_cell().row_span() as usize).clamp(1, 65534);
            if remaining.len() < column + span {
                remaining.resize(column + span, 0);
            }
            for r in &mut remaining[column..column + span] {
                *r = row_span;
            }
            plan.cells.push((i, column, span));
            column += span;
        }
        for r in &mut remaining {
            *r = r.saturating_sub(1);
        }
        plans.push(plan);
    }
    plans
}

fn lay_out_table(table: &mut UINodeMut<'_>) {
    let weights = column_weights(table.as_view());
    let styled = table.class_selectors().is_empty();
    // The rows, top to bottom: direct `tr`s and those of the row groups.
    let mut row_paths: Vec<(usize, Option<usize>)> = Vec::new();
    for (i, child) in table.as_view().children().iter().enumerate() {
        match child.semantic_tag() {
            SemanticTag::Tr => row_paths.push((i, None)),
            SemanticTag::Thead | SemanticTag::Tbody | SemanticTag::Tfoot => {
                for (j, row) in child.children().iter().enumerate() {
                    if row.semantic_tag() == SemanticTag::Tr {
                        row_paths.push((i, Some(j)));
                    }
                }
            }
            _ => {}
        }
    }
    let plans = {
        let view = table.as_view();
        let mut plans = Vec::with_capacity(row_paths.len());
        let mut start = 0;
        while start < row_paths.len() {
            // HTML §4.9.12.1 ends `rowspan`s at each `thead`/`tbody`/`tfoot` boundary.
            let group = row_paths[start].1.map(|_| row_paths[start].0);
            let mut end = start + 1;
            while end < row_paths.len() && row_paths[end].1.map(|_| row_paths[end].0) == group {
                end += 1;
            }
            let rows: Vec<UINodeView<'_>> = row_paths[start..end]
                .iter()
                .filter_map(|&(i, j)| {
                    let child = view.children().get(i)?;
                    match j {
                        Some(j) => child.children().get(j),
                        None => Some(child),
                    }
                })
                .collect();
            plans.extend(plan_rows(&rows));
            start = end;
        }
        plans
    };
    let mut children = table.children_mut();
    for (&(i, j), plan) in row_paths.iter().zip(&plans) {
        let Some(mut child) = children.get_mut(i) else { continue };
        match j {
            None => lay_out_row(&mut child, &weights, styled, plan),
            Some(j) => {
                let mut rows = child.children_mut();
                if let Some(mut row) = rows.get_mut(j) {
                    lay_out_row(&mut row, &weights, styled, plan);
                }
            }
        }
    }
}

fn lay_out_row(row: &mut UINodeMut<'_>, weights: &[f32], styled: bool, plan: &RowPlan) {
    // A column past the `<col>`s weighs what an average one does.
    let fallback =
        if weights.is_empty() { 1.0 } else { weights.iter().sum::<f32>() / weights.len() as f32 };
    let weight_of = |c: usize| weights.get(c).copied().unwrap_or(fallback);
    // The row's columns: its own cells' and those a `rowSpan` cell from above covers.
    let row_columns = plan
        .cells
        .last()
        .map_or(0, |&(_, first, span)| first + span)
        .max(plan.covered.iter().rposition(|&c| c).map_or(0, |c| c + 1));
    let row_weight: f32 = (0..row_columns).map(weight_of).sum();
    // The share of the row a run of covered columns takes, as an inline margin: the cells after
    // it stay under their own columns, and the flex shares of the row's cells still line up.
    let covered_share = |from: usize, to: usize| -> Option<f32> {
        let w: f32 =
            (from..to).filter(|&c| plan.covered.get(c) == Some(&true)).map(weight_of).sum();
        (w > 0.0 && row_weight > 0.0).then(|| w / row_weight)
    };
    let mut cells = row.children_mut();
    for (n, &(i, column, span)) in plan.cells.iter().enumerate() {
        let Some(mut cell) = cells.get_mut(i) else { continue };
        let tag = cell.semantic_tag();
        let weight: f32 = (column..column + span).map(weight_of).sum();
        let prev_end = n.checked_sub(1).map_or(0, |p| plan.cells[p].1 + plan.cells[p].2);
        let lead = covered_share(prev_end, column);
        let trail = (n + 1 == plan.cells.len())
            .then(|| covered_share(column + span, row_columns))
            .flatten();

        let own = cell.layout_style();
        let sized = own.flex_grow() != 0.0 || own.has_width();
        let padded = own.has_padding();
        let ruled = own.has_border() || own.has_border_sides();
        let weighted = own.text_style().font_weight() != 0;
        let margined = own.has_margin();
        let mut ls = cell.layout_style_mut();
        if !sized {
            ls.set_flex_grow(weight);
            ls.flex_basis_mut().set_dp(0.0);
        }
        if !margined && (lead.is_some() || trail.is_some()) {
            let mut m = ls.margin_mut();
            if let Some(share) = lead {
                m.start_mut().set_percentage(share);
            }
            if let Some(share) = trail {
                m.end_mut().set_percentage(share);
            }
        }
        if !styled {
            continue;
        }
        if !padded {
            let mut p = ls.padding_mut();
            p.top_mut().set_dp(CELL_PADDING_BLOCK);
            p.bottom_mut().set_dp(CELL_PADDING_BLOCK);
            p.left_mut().set_dp(CELL_PADDING_INLINE);
            p.right_mut().set_dp(CELL_PADDING_INLINE);
        }
        let header = tag == SemanticTag::Th;
        if !ruled {
            let width = if header { HEADER_RULE_WIDTH } else { DATA_RULE_WIDTH };
            let mut sides = ls.border_sides_mut();
            let mut bottom = sides.bottom_mut();
            bottom.set_width(width);
            bottom.width_dim_mut().set_dp(width);
            bottom.set_style(BorderStyle::Solid);
            bottom.color_mut().set_token_key(CELL_RULE_TOKEN);
        }
        if header && !weighted {
            ls.text_style_mut().set_font_weight(HEADER_FONT_WEIGHT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cascade::link_screen;
    use layout_rust_proto::{Layer, StyleClass, UINode};

    fn solid(width: f32) -> BorderSide {
        let mut b = BorderSide::new();
        b.set_width(width);
        b.set_style(BorderStyle::Solid);
        b
    }

    fn tag_rule(tag: &str, f: impl FnOnce(&mut LayoutStyle)) -> StyleClass {
        let mut style = LayoutStyle::new();
        f(&mut style);
        let mut c = StyleClass::new();
        c.set_class_name(tag.to_string());
        c.set_layer(Layer::Components);
        c.set_base_style(style);
        c
    }

    fn index(rules: Vec<StyleClass>) -> RuleIndex {
        let mut index = RuleIndex::new();
        for r in rules {
            index.add_class(r, Layer::Components, "test.css");
        }
        index
    }

    fn node(id: &str, tag: SemanticTag, children: Vec<UINode>) -> UINode {
        let mut n = UINode::new();
        n.set_id(id);
        n.set_semantic_tag(tag);
        for c in children {
            n.children_mut().push(c);
        }
        n
    }

    /// A 2x2 `table > tbody > tr > td` grid.
    fn grid() -> UINode {
        let row = |r: usize| {
            node(
                &format!("tr{r}"),
                SemanticTag::Tr,
                (0..2).map(|c| node(&format!("c{r}{c}"), SemanticTag::Td, vec![])).collect(),
            )
        };
        node("t", SemanticTag::Table, vec![node("b", SemanticTag::Tbody, vec![row(0), row(1)])])
    }

    fn styles(root: &UINode, index: &RuleIndex) -> HashMap<String, LayoutStyle> {
        link_screen(root.as_view(), index, &LinkOptions::CSS)
            .into_iter()
            .map(|n| (n.intent.node_id.clone(), n.resolved.base))
            .collect()
    }

    fn rules(cell: impl FnOnce(&mut LayoutStyle)) -> RuleIndex {
        index(vec![
            tag_rule("table", |s| s.set_border_collapse(BorderCollapse::Collapse)),
            tag_rule("td", cell),
        ])
    }

    #[test]
    fn collapse_keeps_one_border_per_shared_edge() {
        let s = styles(&grid(), &rules(|s| s.set_border(solid(1.0))));
        let w = |id: &str| edge_widths(&s[id]);
        // The first cell keeps all four edges; its right neighbor and the cell below drop the
        // shared ones.
        let c00 = w("c00");
        assert_eq!((c00.top, c00.bottom, c00.inline_start, c00.inline_end), (1.0, 1.0, 1.0, 1.0));
        let c01 = w("c01");
        assert_eq!((c01.top, c01.inline_start, c01.inline_end), (1.0, 0.0, 1.0));
        let c10 = w("c10");
        assert_eq!((c10.top, c10.bottom, c10.inline_start), (0.0, 1.0, 1.0));
        let c11 = w("c11");
        assert_eq!((c11.top, c11.inline_start, c11.inline_end, c11.bottom), (0.0, 0.0, 1.0, 1.0));
        assert!(!s["c11"].has_border(), "the shorthand is spread over the sides");
    }

    #[test]
    fn separate_borders_and_bottom_only_rules_are_left_alone() {
        let sep = index(vec![tag_rule("td", |s| s.set_border(solid(1.0)))]);
        let s = styles(&grid(), &sep);
        assert!(s["c11"].has_border());
        // `td { border-bottom }` shares no edge, so collapsing changes nothing.
        let s = styles(&grid(), &rules(|s| s.border_sides_mut().set_bottom(solid(1.0))));
        assert_eq!(edge_widths(&s["c10"]).bottom, 1.0);
        assert_eq!(edge_widths(&s["c00"]).bottom, 1.0);
    }

    #[test]
    fn the_wider_border_wins_a_shared_edge() {
        let mut root = grid();
        // The second row's cells get a 3px top through an inline style.
        for c in 0..2 {
            let mut tbody = root.children_mut();
            let mut tbody = tbody.get_mut(0).unwrap();
            let mut rows = tbody.children_mut();
            let mut row = rows.get_mut(1).unwrap();
            let mut cells = row.children_mut();
            let mut cell = cells.get_mut(c).unwrap();
            cell.layout_style_mut().border_sides_mut().set_top(solid(3.0));
        }
        let s = styles(&root, &rules(|s| s.set_border(solid(1.0))));
        assert_eq!(edge_widths(&s["c10"]).top, 3.0);
        assert_eq!(edge_widths(&s["c00"]).bottom, 0.0);
    }

    #[test]
    fn vertical_align_becomes_the_cell_block_alignment() {
        let mut stack = node("s", SemanticTag::Td, vec![]);
        stack.set_type(NodeType::Stack);
        let root = node(
            "t",
            SemanticTag::Table,
            vec![node("r", SemanticTag::Tr, vec![node("box", SemanticTag::Td, vec![]), stack])],
        );
        let idx = index(vec![tag_rule("td", |s| s.set_vertical_align(VerticalAlign::Middle))]);
        let s = styles(&root, &idx);
        assert_eq!(s["box"].align_items(), CssAlign::Center);
        assert_eq!(s["box"].justify_content(), CssJustifyContent::Unspecified);
        assert_eq!(s["s"].justify_content(), CssJustifyContent::Center);
        // `top` is where content already sits; a non-cell keeps `vertical-align` unfolded.
        let idx = index(vec![tag_rule("td", |s| s.set_vertical_align(VerticalAlign::Top))]);
        assert!(styles(&root, &idx)["box"].align_items() == CssAlign::Unspecified);
        let idx = index(vec![tag_rule("table", |s| s.set_vertical_align(VerticalAlign::Bottom))]);
        assert!(styles(&root, &idx)["t"].align_items() == CssAlign::Unspecified);
    }

    /// `APP_BAR` / `DIALOG_ACTIONS` cells fold like the `STACK` they lay out as.
    #[test]
    fn stack_layout_cells_fold_like_a_stack() {
        for t in [NodeType::Stack, NodeType::AppBar, NodeType::DialogActions] {
            let mut cell = node("s", SemanticTag::Td, vec![]);
            cell.set_type(t);
            let root = node("t", SemanticTag::Table, vec![node("r", SemanticTag::Tr, vec![cell])]);
            let idx = index(vec![tag_rule("td", |s| s.set_vertical_align(VerticalAlign::Bottom))]);
            let s = styles(&root, &idx);
            assert_eq!(s["s"].justify_content(), CssJustifyContent::FlexEnd, "{t:?}");
            assert_eq!(s["s"].align_items(), CssAlign::Unspecified, "{t:?}");
        }
        assert!(!is_stack_layout(NodeType::Box));
        assert!(!is_stack_layout(NodeType::Custom));
    }

    /// A table's cells share each row by its `<col>` widths (basis 0, so columns line up), a
    /// `colSpan` cell takes its columns' sum, and an unclassed table gets `.ae-table`'s cell look.
    #[test]
    fn native_tables_get_column_weights_and_the_default_cell_look() {
        let col = |w: f32| {
            let mut c = node("", SemanticTag::Col, vec![]);
            c.layout_style_mut().width_mut().set_percentage(w);
            c
        };
        let cell = |id: &str, tag: SemanticTag, span: u32| {
            let mut c = node(id, tag, vec![]);
            if span > 0 {
                c.table_cell_mut().set_column_span(span);
            }
            c
        };
        let table = |class: Option<&str>| {
            let mut t = node(
                "t",
                SemanticTag::Table,
                vec![
                    node("cg", SemanticTag::Colgroup, vec![col(0.5), col(0.3), col(0.2)]),
                    node(
                        "h",
                        SemanticTag::Thead,
                        vec![node(
                            "r0",
                            SemanticTag::Tr,
                            vec![
                                cell("a", SemanticTag::Th, 0),
                                cell("b", SemanticTag::Th, 0),
                                cell("c", SemanticTag::Th, 0),
                            ],
                        )],
                    ),
                    node(
                        "r1",
                        SemanticTag::Tr,
                        vec![cell("d", SemanticTag::Td, 0), cell("e", SemanticTag::Td, 2)],
                    ),
                ],
            );
            if let Some(c) = class {
                t.class_selectors_mut().push(c);
            }
            t
        };
        let find = |root: &UINode, id: &str| -> LayoutStyle {
            fn walk(n: UINodeView<'_>, id: &str) -> Option<LayoutStyle> {
                if n.id() == id {
                    return Some(n.layout_style().to_owned());
                }
                n.children().iter().find_map(|c| walk(c, id))
            }
            walk(root.as_view(), id).unwrap()
        };

        let mut plain = table(None);
        lay_out_native_tables(&mut plain.as_mut());
        let (a, c, e) = (find(&plain, "a"), find(&plain, "c"), find(&plain, "e"));
        assert_eq!((a.flex_grow(), c.flex_grow(), e.flex_grow()), (50.0, 20.0, 50.0));
        assert!(a.flex_basis().has_dp() && a.flex_basis().dp() == 0.0);
        assert_eq!(a.padding().left().dp(), CELL_PADDING_INLINE);
        assert_eq!(a.border_sides().bottom().width(), HEADER_RULE_WIDTH);
        assert_eq!(a.text_style().font_weight(), HEADER_FONT_WEIGHT);
        assert_eq!(find(&plain, "d").border_sides().bottom().width(), DATA_RULE_WIDTH);
        // Idempotent.
        lay_out_native_tables(&mut plain.as_mut());
        let again = find(&plain, "e");
        assert_eq!(again.flex_grow(), 50.0);
        assert_eq!(again.padding().top().dp(), CELL_PADDING_BLOCK);

        // A table with a class keeps the column layout but not the look.
        let mut classed = table(Some("my-table"));
        lay_out_native_tables(&mut classed.as_mut());
        let a = find(&classed, "a");
        assert_eq!(a.flex_grow(), 50.0);
        assert!(!a.has_padding() && !a.has_border_sides() && a.text_style().font_weight() == 0);
    }

    /// A `rowSpan` cell covers its column in the rows below: their cells move past it, and its
    /// share of the row becomes an inline margin, so every cell stays under its own column.
    #[test]
    fn row_spans_keep_the_cells_below_under_their_columns() {
        let cell = |id: &str, row_span: u32| {
            let mut c = node(id, SemanticTag::Td, vec![]);
            if row_span > 0 {
                c.table_cell_mut().set_row_span(row_span);
            }
            c
        };
        let find = |root: &UINode, id: &str| -> LayoutStyle {
            fn walk(n: UINodeView<'_>, id: &str) -> Option<LayoutStyle> {
                if n.id() == id {
                    return Some(n.layout_style().to_owned());
                }
                n.children().iter().find_map(|c| walk(c, id))
            }
            walk(root.as_view(), id).unwrap()
        };
        // | a (rowspan 2) | b | c (rowspan 3) |
        // |  (covered)    | d |  (covered)    |
        // | e             | f |  (covered)    |
        let mut table = node(
            "t",
            SemanticTag::Table,
            vec![
                node("r0", SemanticTag::Tr, vec![cell("a", 2), cell("b", 0), cell("c", 3)]),
                node("r1", SemanticTag::Tr, vec![cell("d", 0)]),
                node("r2", SemanticTag::Tr, vec![cell("e", 0), cell("f", 0)]),
            ],
        );
        lay_out_native_tables(&mut table.as_mut());
        let third = 1.0 / 3.0;
        let d = find(&table, "d");
        assert_eq!(d.flex_grow(), 1.0);
        assert!((d.margin().start().percentage() - third).abs() < 1e-6, "{d:?}");
        assert!((d.margin().end().percentage() - third).abs() < 1e-6, "{d:?}");
        let (e, f) = (find(&table, "e"), find(&table, "f"));
        assert!(!e.has_margin(), "e takes the column a no longer covers");
        assert!(!f.margin().has_start());
        assert!((f.margin().end().percentage() - third).abs() < 1e-6, "{f:?}");
        assert!(!find(&table, "a").has_margin() && !find(&table, "b").has_margin());

        let rows: Vec<UINodeView<'_>> = table.as_view().children().iter().collect();
        let plans = plan_rows(&rows);
        assert_eq!(plans[1].cells, vec![(0, 1, 1)]);
        assert_eq!(plans[2].cells, vec![(0, 0, 1), (1, 1, 1)]);
        assert_eq!(plans[2].covered, vec![false, false, true]);
    }

    #[test]
    fn legacy_options_do_not_fold() {
        let idx = rules(|s| {
            s.set_border(solid(1.0));
            s.set_vertical_align(VerticalAlign::Bottom);
        });
        let linked = link_screen(grid().as_view(), &idx, &LinkOptions::LEGACY);
        assert!(linked.iter().all(|n| n.resolved.base.align_items() == CssAlign::Unspecified));
    }
}
