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

//! Overlay mode: `.ae-box`, a grid with one `minmax(0, 1fr)` column and row
//! and every in-flow child in cell 1/1 (README.md §3.2).
//!
//! Because the single track is `minmax(0, 1fr)` it always fills the content
//! box, so the cell *is* the content box and `justify-content` /
//! `align-content` have nothing to distribute. The only intrinsic questions
//! are the container's own content size when it is not definite:
//! - width: 0 under a min-content constraint (CSS Grid §12.7: the used flex fraction is zero), the
//!   largest max-content contribution under a max-content constraint, and fit-content in between;
//! - height: the largest outer height of the items at their used widths.

use crate::common::{
    layout_out_of_flow, margins, measure_input, padding_border, ratio_transfer, relative_offset,
    ContainerBox, Measurer, SizeConstraints,
};
use crate::geometry::{Point, Rect, Size};
use crate::host::{AvailableSpace, LayoutHost, LayoutInput, LayoutOutput, RunMode, SizingMode};
use crate::record::{ChildFrame, FLAG_BASELINE_SOURCE};
use crate::style::{AlignItems, BoxSizing, ComputedLayout, Dimension, Display, TextDirection};

/// One in-flow overlay item.
#[derive(Debug, Clone, Copy)]
struct Item {
    index: usize,
    width: f32,
    height: f32,
    margin: Rect<f32>,
    auto_margin: Rect<bool>,
    /// First baseline from the border-box top, for `align-self: baseline`.
    baseline: Option<f32>,
}

/// Self-alignment as the fraction of the free space placed before the item.
fn fraction(align: AlignItems, start_is_far_edge: bool) -> f32 {
    let (start, end) = if start_is_far_edge { (1.0, 0.0) } else { (0.0, 1.0) };
    match align {
        AlignItems::FlexStart | AlignItems::Stretch | AlignItems::Baseline => start,
        AlignItems::FlexEnd => end,
        AlignItems::Center => 0.5,
    }
}

/// Offset of the margin box inside `free` space on one axis. `auto` margins
/// absorb positive free space before alignment applies (CSS Align 3 §4.2);
/// against zero or negative free space they are 0.
fn place(free: f32, auto_before: bool, auto_after: bool, align_fraction: f32) -> f32 {
    match (auto_before, auto_after) {
        (true, true) if free > 0.0 => free / 2.0,
        (true, false) if free > 0.0 => free,
        (false, true) if free > 0.0 => 0.0,
        // Unsafe alignment: an overflowing centered item overflows both
        // edges, as Chromium does for grid items.
        _ => free * align_fraction,
    }
}

/// Effective `justify-self` / `align-self`; `normal` is `stretch`, except
/// for items with an aspect ratio, where it is `start` (CSS Align 3 §6.1).
fn self_alignment(
    own: Option<AlignItems>,
    container: Option<AlignItems>,
    style: &ComputedLayout,
) -> AlignItems {
    match own.or(container) {
        Some(a) => a,
        None if style.aspect_ratio.is_some() => AlignItems::FlexStart,
        None => AlignItems::Stretch,
    }
}

pub(crate) fn solve<H: LayoutHost + ?Sized>(
    c: &ComputedLayout,
    children: &[ComputedLayout],
    input: &LayoutInput,
    m: &mut Measurer<'_, H>,
    out: &mut [ChildFrame],
) -> LayoutOutput {
    let perform = input.run_mode == RunMode::PerformLayout;
    let cbx = ContainerBox::new(c, input);
    let pb = cbx.pb;
    let rtl = c.direction == TextDirection::Rtl;

    let mut in_flow = Vec::new();
    let mut out_of_flow = Vec::new();
    for (i, style) in children.iter().enumerate() {
        if style.display == Display::None {
            if perform {
                out[i] = ChildFrame::EXCLUDED;
            }
        } else if style.position.is_out_of_flow() {
            out_of_flow.push(i);
        } else {
            in_flow.push(i);
        }
    }

    // Column track = content-box width.
    let inner_w = match cbx.inner.width {
        Some(w) => w,
        None => {
            let content = match cbx.inner_avail.width {
                AvailableSpace::MinContent => 0.0,
                AvailableSpace::MaxContent => max_content_width(children, &in_flow, &cbx, m),
                AvailableSpace::Definite(av) => {
                    max_content_width(children, &in_flow, &cbx, m).min(av)
                }
            };
            (cbx.outer_width(content) - pb.horizontal()).max(0.0)
        }
    };

    // Item widths, and heights against the (possibly indefinite) row.
    let mut items: Vec<Item> = in_flow
        .iter()
        .map(|&i| {
            let style = &children[i];
            let cell = Size::new(Some(inner_w), cbx.inner.height);
            sized_item(i, style, c, cell, cbx.inner_avail.height, m)
        })
        .collect();

    // Row track = content-box height.
    let inner_h = match cbx.inner.height {
        Some(h) => h,
        None => {
            let content =
                items.iter().map(|it| it.height + it.margin.vertical()).fold(0.0f32, f32::max);
            (cbx.outer_height(content) - pb.vertical()).max(0.0)
        }
    };
    let size = Size::new(inner_w + pb.horizontal(), inner_h + pb.vertical());
    if !perform {
        return LayoutOutput { size, first_baseline: None };
    }

    // With the row now definite, re-resolve heights that depend on it:
    // stretch and percentages.
    if cbx.inner.height.is_none() {
        for it in items.iter_mut() {
            let style = &children[it.index];
            let cell = Size::new(Some(inner_w), Some(inner_h));
            *it = sized_item(it.index, style, c, cell, AvailableSpace::Definite(inner_h), m);
        }
    }

    // Baselines (F8a in the overlay's single row).
    let mut max_above = 0.0f32;
    for it in items.iter_mut() {
        let style = &children[it.index];
        let align = self_alignment(style.align_self, c.align_items, style);
        if align == AlignItems::Baseline && !it.auto_margin.top && !it.auto_margin.bottom {
            let b = m.baseline(it.index, Size::new(it.width, it.height)).unwrap_or(it.height);
            it.baseline = Some(b);
            max_above = max_above.max(it.margin.top + b);
        }
    }

    let inner_size = Size::new(inner_w, inner_h);
    for it in &items {
        let style = &children[it.index];
        let justify = self_alignment(style.justify_self, c.justify_items, style);
        let align = self_alignment(style.align_self, c.align_items, style);
        let free_x = inner_w - it.width - it.margin.horizontal();
        let x = place(free_x, it.auto_margin.left, it.auto_margin.right, fraction(justify, rtl));
        let y = match it.baseline {
            Some(b) => max_above - it.margin.top - b,
            None => {
                let free_y = inner_h - it.height - it.margin.vertical();
                place(free_y, it.auto_margin.top, it.auto_margin.bottom, fraction(align, false))
            }
        };
        let rel = relative_offset(style, inner_size);
        out[it.index] = ChildFrame {
            x: pb.left + x + it.margin.left + rel.x,
            y: pb.top + y + it.margin.top + rel.y,
            width: it.width,
            height: it.height,
            flags: 0,
        };
    }

    // F11: the static position is as the sole item of a grid area that is
    // the padding box (CSS Grid §9.2), aligned by its self-alignment.
    let border = cbx.border;
    for &i in &out_of_flow {
        let style = &children[i];
        let justify = self_alignment(style.justify_self, c.justify_items, style);
        let align = self_alignment(style.align_self, c.align_items, style);
        let pad_w = size.width - border.horizontal();
        let pad_h = size.height - border.vertical();
        let static_position = |sz: Size<f32>, mg: Rect<f32>| Point {
            x: border.left
                + mg.left
                + (pad_w - sz.width - mg.horizontal()) * fraction(justify, rtl),
            y: border.top + mg.top + (pad_h - sz.height - mg.vertical()) * fraction(align, false),
        };
        out[i] = layout_out_of_flow(i, style, size, border, m, static_position);
    }

    // CSS Grid §9.3 / Align §9.1: the first baseline-aligned item in the
    // row, else the first item, synthesized from its border-box bottom.
    let defer = m.defers_first_baseline();
    let source = items.iter().find(|it| it.baseline.is_some()).or(items.first());
    let first_baseline = source.and_then(|it| {
        let frame = out[it.index];
        if defer {
            // The host resolves it from the marked item (README.md §6.2).
            out[it.index].flags |= FLAG_BASELINE_SOURCE;
            return it.baseline.map(|b| frame.y + b);
        }
        let b = it.baseline.unwrap_or_else(|| {
            m.baseline(it.index, Size::new(frame.width, frame.height)).unwrap_or(frame.height)
        });
        Some(frame.y + b)
    });
    LayoutOutput { size, first_baseline }
}

/// Largest outer max-content width of the in-flow items (percentages
/// against the indefinite track behave as `auto`).
fn max_content_width<H: LayoutHost + ?Sized>(
    children: &[ComputedLayout],
    in_flow: &[usize],
    cbx: &ContainerBox,
    m: &mut Measurer<'_, H>,
) -> f32 {
    let mut best = 0.0f32;
    for &i in in_flow {
        let style = &children[i];
        let pb = padding_border(style, None);
        let cons = SizeConstraints::resolve(style, Size::new(None, cbx.inner.height), pb);
        let mg = margins(style, None);
        let mg_h = mg.left.unwrap_or(0.0) + mg.right.unwrap_or(0.0);
        let mg_v = mg.top.unwrap_or(0.0) + mg.bottom.unwrap_or(0.0);
        let width = match cons.size.width {
            Some(w) => w,
            None => {
                let avail_h = match cbx.inner_avail.height {
                    AvailableSpace::Definite(h) => AvailableSpace::Definite((h - mg_v).max(0.0)),
                    other => other,
                };
                let measured = m.measure(
                    i,
                    &measure_input(
                        Size::new(None, cons.size.height),
                        Size::new(AvailableSpace::MaxContent, avail_h),
                        Size::new(None, cbx.inner.height),
                        SizingMode::InherentSize,
                    ),
                );
                cons.clamp_width(measured.width, pb)
            }
        };
        best = best.max(width + mg_h);
    }
    best
}

/// Sizes one item in a cell of width `cell.width` (always definite) and
/// height `cell.height` (`None` while the row is being sized).
fn sized_item<H: LayoutHost + ?Sized>(
    index: usize,
    style: &ComputedLayout,
    c: &ComputedLayout,
    cell: Size<Option<f32>>,
    avail_h: AvailableSpace,
    m: &mut Measurer<'_, H>,
) -> Item {
    let cell_w = cell.width.unwrap_or(0.0);
    // Grid item margins and padding resolve against the grid area's width.
    let pb = padding_border(style, cell.width);
    let mg = margins(style, cell.width);
    let margin = Rect {
        left: mg.left.unwrap_or(0.0),
        right: mg.right.unwrap_or(0.0),
        top: mg.top.unwrap_or(0.0),
        bottom: mg.bottom.unwrap_or(0.0),
    };
    let auto_margin = Rect {
        left: mg.left.is_none(),
        right: mg.right.is_none(),
        top: mg.top.is_none(),
        bottom: mg.bottom.is_none(),
    };
    let cons = SizeConstraints::resolve(style, cell, pb);
    let justify = self_alignment(style.justify_self, c.justify_items, style);
    let align = self_alignment(style.align_self, c.align_items, style);
    let stretch_w = justify == AlignItems::Stretch
        && style.size.width == Dimension::Auto
        && !auto_margin.left
        && !auto_margin.right;
    let stretch_h = align == AlignItems::Stretch
        && style.size.height == Dimension::Auto
        && !auto_margin.top
        && !auto_margin.bottom;

    let space_w = (cell_w - margin.horizontal()).max(0.0);
    let space_h = cell.height.map(|h| (h - margin.vertical()).max(0.0));
    let mut width = cons.size.width;
    let mut height = cons.size.height;
    if width.is_none() && stretch_w {
        width = Some(cons.clamp_width(space_w, pb));
    }
    if height.is_none() && stretch_h {
        height = space_h.map(|h| cons.clamp_height(h, pb));
    }
    if let Some(ratio) = style.aspect_ratio.filter(|r| *r > 0.0 && r.is_finite()) {
        let cbx = style.box_sizing == BoxSizing::ContentBox;
        let (pw, ph) = (pb.horizontal(), pb.vertical());
        match (width, height) {
            (Some(w), None) => {
                height = Some(cons.clamp_height(ratio_transfer(ratio, cbx, w, pw, ph, true), pb))
            }
            (None, Some(h)) => {
                width = Some(cons.clamp_width(ratio_transfer(ratio, cbx, h, ph, pw, false), pb))
            }
            _ => {}
        }
    }
    if width.is_none() || height.is_none() {
        let avail_h = match (space_h, avail_h) {
            (Some(h), _) => AvailableSpace::Definite(h),
            (None, AvailableSpace::Definite(h)) => {
                AvailableSpace::Definite((h - margin.vertical()).max(0.0))
            }
            (None, other) => other,
        };
        // Fit-content in the cell (CSS Grid §6.6 / Sizing 3 §3.1).
        let measured = m.measure(
            index,
            &measure_input(
                Size::new(width, height),
                Size::new(AvailableSpace::Definite(space_w), avail_h),
                cell,
                SizingMode::InherentSize,
            ),
        );
        let w = width.unwrap_or_else(|| cons.clamp_width(measured.width, pb));
        if width.is_none() && height.is_none() {
            // The height follows from the used width.
            width = Some(w);
            let measured = if (measured.width - w).abs() > f32::EPSILON {
                m.measure(
                    index,
                    &measure_input(
                        Size::new(Some(w), None),
                        Size::new(AvailableSpace::Definite(space_w), avail_h),
                        cell,
                        SizingMode::InherentSize,
                    ),
                )
            } else {
                measured
            };
            height = Some(cons.clamp_height(measured.height, pb));
        } else {
            width = Some(w);
            height = Some(height.unwrap_or_else(|| cons.clamp_height(measured.height, pb)));
        }
    }
    Item {
        index,
        width: width.unwrap_or(0.0),
        height: height.unwrap_or(0.0),
        margin,
        auto_margin,
        baseline: None,
    }
}
