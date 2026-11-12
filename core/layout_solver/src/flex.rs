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

//! Flex mode: CSS Flexbox Level 1 §9 for the direct children of one
//! container (README.md §3, steps F0–F12 and §3.1).
//!
//! The algorithm runs in *logical* coordinates: `main_pos` / `cross_pos` are
//! offsets from the main-start / cross-start edges of the content box. Only
//! the final mapping to physical frames knows where those edges are, so
//! `*-reverse`, RTL and `wrap-reverse` are each a flipped edge (Flexbox §5.1,
//! §5.2) rather than a separate code path.

use crate::common::{
    clamp, dim, layout_out_of_flow, lp, margins, measure_input, padding_border, ratio_transfer,
    relative_offset, ContainerBox, Measurer, SizeConstraints,
};
use crate::geometry::{Point, Rect, Size};
use crate::host::{AvailableSpace, LayoutHost, LayoutInput, LayoutOutput, RunMode, SizingMode};
use crate::record::{ChildFrame, FLAG_BASELINE_SOURCE};
use crate::style::{
    AlignContent, AlignItems, BoxSizing, ComputedLayout, Display, FlexAxis, JustifyContent,
    Overflow, TextDirection,
};

/// Slack for "does the next item fit on this line" (F4). Chromium compares
/// in 1/64 px `LayoutUnit`s, so sub-1/64 float noise must not break a line.
const LINE_FIT_EPSILON: f32 = 1.0 / 128.0;

/// Which physical axis is main, and which physical edges are main-start and
/// cross-start.
#[derive(Debug, Clone, Copy)]
struct Axes {
    row: bool,
    /// Main-start is the right (row) or bottom (column) edge.
    main_flip: bool,
    /// Cross-start is the bottom (row) or right (column) edge.
    cross_flip: bool,
}

impl Axes {
    fn new(c: &ComputedLayout) -> Self {
        let row = c.flex_direction == FlexAxis::Row;
        let rtl = c.direction == TextDirection::Rtl;
        let wrap_reverse = c.flex_wrap && c.flex_wrap_reverse;
        // F9: a row's main-start is inline-start (the right edge in RTL);
        // a column's cross axis is the inline axis, so RTL flips it instead.
        Self {
            row,
            main_flip: if row { rtl != c.flex_reverse } else { c.flex_reverse },
            cross_flip: if row { wrap_reverse } else { rtl != wrap_reverse },
        }
    }

    fn main<T: Copy>(&self, s: Size<T>) -> T {
        if self.row {
            s.width
        } else {
            s.height
        }
    }

    fn cross<T: Copy>(&self, s: Size<T>) -> T {
        if self.row {
            s.height
        } else {
            s.width
        }
    }

    fn size<T>(&self, main: T, cross: T) -> Size<T> {
        if self.row {
            Size::new(main, cross)
        } else {
            Size::new(cross, main)
        }
    }

    /// `(main_start, main_end, cross_start, cross_end)` physical edges.
    fn edges<T: Copy>(&self, r: Rect<T>) -> (T, T, T, T) {
        let (ms, me) = match (self.row, self.main_flip) {
            (true, false) => (r.left, r.right),
            (true, true) => (r.right, r.left),
            (false, false) => (r.top, r.bottom),
            (false, true) => (r.bottom, r.top),
        };
        let (cs, ce) = match (self.row, self.cross_flip) {
            (true, false) => (r.top, r.bottom),
            (true, true) => (r.bottom, r.top),
            (false, false) => (r.left, r.right),
            (false, true) => (r.right, r.left),
        };
        (ms, me, cs, ce)
    }
}

/// One in-flow flex item, in logical terms.
#[derive(Debug, Clone)]
struct Item {
    index: usize,
    /// Effective `align-self` (`normal` resolved to `Stretch`; `baseline`
    /// that cannot participate resolved to `FlexStart`).
    align: AlignItems,
    flex_grow: f32,
    flex_shrink: f32,
    /// Margins on the main-start, main-end, cross-start, cross-end edges;
    /// `auto` counts as 0 here and is tracked in `auto_*`.
    m_ms: f32,
    m_me: f32,
    m_cs: f32,
    m_ce: f32,
    auto_ms: bool,
    auto_me: bool,
    auto_cs: bool,
    auto_ce: bool,
    pb_main: f32,
    pb_cross: f32,
    flex_basis: Option<f32>,
    size_main: Option<f32>,
    size_cross: Option<f32>,
    /// Specified `min-*` on the main axis; `None` is `auto` (F3a).
    min_main_specified: Option<f32>,
    /// Used minimum main size, once resolved (including the automatic
    /// minimum).
    min_main: Option<f32>,
    max_main: Option<f32>,
    min_cross: Option<f32>,
    max_cross: Option<f32>,
    /// Cross size known before flexing: definite, or stretched in a
    /// single-line container with a definite cross size (Flexbox §9.8).
    known_cross: Option<f32>,
    aspect_ratio: Option<f32>,
    /// `box-sizing: content-box`: `aspect_ratio` is of the content box.
    content_box: bool,
    /// `overflow` clips on the main axis, or the item is a scroll container:
    /// the automatic minimum is 0.
    clips_main: bool,
    basis: f32,
    hypothetical: f32,
    target: f32,
    frozen: bool,
    violation: f32,
    hypothetical_cross: f32,
    cross: f32,
    /// Participating items only: first baseline from the border-box top.
    baseline: Option<f32>,
    main_pos: f32,
    cross_pos: f32,
}

impl Item {
    fn margin_main(&self) -> f32 {
        self.m_ms + self.m_me
    }

    fn margin_cross(&self) -> f32 {
        self.m_cs + self.m_ce
    }

    fn stretches(&self) -> bool {
        self.align == AlignItems::Stretch
            && self.size_cross.is_none()
            && !self.auto_cs
            && !self.auto_ce
    }

    fn clamp_cross(&self, v: f32) -> f32 {
        clamp(v, self.min_cross, self.max_cross).max(self.pb_cross)
    }
}

#[derive(Debug, Clone, Copy)]
struct Line {
    start: usize,
    end: usize,
    cross: f32,
    /// Largest distance from the line's cross-start to a participating
    /// item's baseline (F8a).
    max_above: f32,
    pos: f32,
}

fn justify(jc: Option<JustifyContent>, free: f32, n: usize) -> (f32, f32) {
    let n = n as f32;
    match jc.unwrap_or(JustifyContent::FlexStart) {
        JustifyContent::FlexStart => (0.0, 0.0),
        JustifyContent::FlexEnd => (free, 0.0),
        JustifyContent::Center => (free / 2.0, 0.0),
        // CSS Align 3 §5.3 fallbacks for negative free space: `space-between`
        // → `flex-start`; `space-around`/`space-evenly` → `safe center`, which
        // overflows at the end like `flex-start` (Chromium, case 60; README Q2).
        JustifyContent::SpaceBetween if free > 0.0 && n > 1.0 => (0.0, free / (n - 1.0)),
        JustifyContent::SpaceBetween => (0.0, 0.0),
        JustifyContent::SpaceAround if free > 0.0 => (free / (2.0 * n), free / n),
        JustifyContent::SpaceEvenly if free > 0.0 => (free / (n + 1.0), free / (n + 1.0)),
        JustifyContent::SpaceAround | JustifyContent::SpaceEvenly => (0.0, 0.0),
    }
}

struct Solver<'a, 'm, 'h, H: LayoutHost + ?Sized> {
    c: &'a ComputedLayout,
    children: &'a [ComputedLayout],
    ax: Axes,
    cbx: ContainerBox,
    m: &'m mut Measurer<'h, H>,
}

pub(crate) fn solve<H: LayoutHost + ?Sized>(
    c: &ComputedLayout,
    children: &[ComputedLayout],
    input: &LayoutInput,
    m: &mut Measurer<'_, H>,
    out: &mut [ChildFrame],
) -> LayoutOutput {
    let cbx = ContainerBox::new(c, input);
    let mut s = Solver { c, children, ax: Axes::new(c), cbx, m };
    s.run(input.run_mode == RunMode::PerformLayout, out)
}

impl<H: LayoutHost + ?Sized> Solver<'_, '_, '_, H> {
    fn inner(&self) -> Size<Option<f32>> {
        self.cbx.inner
    }

    /// Available cross space for an item's content box, given its margins.
    fn cross_avail(&self, it: &Item) -> AvailableSpace {
        match it.known_cross {
            Some(v) => AvailableSpace::Definite(v),
            None => match self.ax.cross(self.cbx.inner_avail) {
                AvailableSpace::Definite(v) => {
                    AvailableSpace::Definite((v - it.margin_cross()).max(0.0))
                }
                other => other,
            },
        }
    }

    /// Content-based main size of `it` under `main_space` (F3 step E).
    fn measure_main(&mut self, it: &Item, main_space: AvailableSpace, mode: SizingMode) -> f32 {
        let input = measure_input(
            self.ax.size(None, it.known_cross),
            self.ax.size(main_space, self.cross_avail(it)),
            self.inner(),
            mode,
        );
        self.ax.main(self.m.measure(it.index, &input))
    }

    fn build_item(&self, index: usize, style: &ComputedLayout) -> Item {
        let ax = self.ax;
        let inner = self.inner();
        let pb = padding_border(style, inner.width);
        let (ms, me, cs, ce) = ax.edges(margins(style, inner.width));
        let cons = SizeConstraints::resolve(style, inner, pb);
        let pb_size = Size::new(pb.horizontal(), pb.vertical());
        let pb_main = ax.main(pb_size);
        let content_box = style.box_sizing == BoxSizing::ContentBox;
        let flex_basis = dim(style.flex_basis, ax.main(inner))
            .map(|v| (if content_box { v + pb_main } else { v }).max(pb_main));
        let wrap_reverse = self.c.flex_wrap && self.c.flex_wrap_reverse;
        let mut align = style.align_self.or(self.c.align_items).unwrap_or(AlignItems::Stretch);
        // F8a: baseline alignment only applies along a row's cross axis, and
        // not to items with an `auto` cross margin. With `wrap-reverse` it
        // behaves as `flex-start` (cross-start = the far edge), matching
        // Chromium on fixture 61 (README.md §3.1 F8a).
        if align == AlignItems::Baseline
            && (!ax.row || wrap_reverse || cs.is_none() || ce.is_none())
        {
            align = AlignItems::FlexStart;
        }
        let overflow_main = ax.main(style.overflow);
        let mut it = Item {
            index,
            align,
            flex_grow: style.flex_grow.max(0.0),
            flex_shrink: style.flex_shrink.max(0.0),
            m_ms: ms.unwrap_or(0.0),
            m_me: me.unwrap_or(0.0),
            m_cs: cs.unwrap_or(0.0),
            m_ce: ce.unwrap_or(0.0),
            auto_ms: ms.is_none(),
            auto_me: me.is_none(),
            auto_cs: cs.is_none(),
            auto_ce: ce.is_none(),
            pb_main,
            pb_cross: ax.cross(pb_size),
            flex_basis,
            size_main: ax.main(cons.size),
            size_cross: ax.cross(cons.size),
            min_main_specified: ax.main(cons.min),
            min_main: None,
            max_main: ax.main(cons.max),
            min_cross: ax.cross(cons.min),
            max_cross: ax.cross(cons.max),
            known_cross: None,
            aspect_ratio: style.aspect_ratio.filter(|r| *r > 0.0 && r.is_finite()),
            content_box,
            clips_main: style.is_scroll_container || overflow_main == Overflow::Clip,
            basis: 0.0,
            hypothetical: 0.0,
            target: 0.0,
            frozen: false,
            violation: 0.0,
            hypothetical_cross: 0.0,
            cross: 0.0,
            baseline: None,
            main_pos: 0.0,
            cross_pos: 0.0,
        };
        it.min_main = it.min_main_specified.map(|v| v.max(it.pb_main));
        it.known_cross = it.size_cross.or_else(|| {
            if !self.c.flex_wrap && it.stretches() {
                ax.cross(inner).map(|ic| it.clamp_cross(ic - it.margin_cross()))
            } else {
                None
            }
        });
        it
    }

    /// Used minimum main size, resolving the automatic minimum on first use
    /// (F3a, Flexbox §4.5).
    fn min_main(&mut self, k: usize, items: &mut [Item]) -> f32 {
        if let Some(v) = items[k].min_main {
            return v;
        }
        let it = &items[k];
        let v = if it.clips_main {
            0.0
        } else {
            let content =
                self.measure_main(it, AvailableSpace::MinContent, SizingMode::ContentSize);
            let content = it.max_main.map_or(content, |mx| content.min(mx));
            it.size_main.map_or(content, |specified| specified.min(content))
        };
        let v = v.max(items[k].pb_main);
        items[k].min_main = Some(v);
        v
    }

    /// F3: flex base size and hypothetical main size.
    fn base_sizes(&mut self, items: &mut [Item]) {
        let main_definite = self.ax.main(self.inner()).is_some();
        let content_space = match self.ax.main(self.cbx.inner_avail) {
            AvailableSpace::MinContent => AvailableSpace::MinContent,
            _ => AvailableSpace::MaxContent,
        };
        for k in 0..items.len() {
            let it = &items[k];
            let mut needs_min = false;
            let basis = if let Some(fb) = it.flex_basis {
                // With an auto main size the automatic minimum is the
                // content size, which may exceed any explicit basis.
                needs_min = it.size_main.map_or(true, |s| fb < s);
                fb
            } else if it.flex_grow > 0.0 && main_definite {
                // Aether emits `flex-basis: 0%` for every growing item
                // (plan C2) when `flex-basis` is not explicitly set; against
                // an indefinite main size it is content (C3), handled by the
                // arms below.
                needs_min = true;
                0.0
            } else if let Some(size) = it.size_main {
                size
            } else if let (Some(ratio), Some(cross)) = (it.aspect_ratio, it.known_cross) {
                needs_min = true;
                ratio_transfer(ratio, it.content_box, cross, it.pb_cross, it.pb_main, !self.ax.row)
            } else {
                self.measure_main(it, content_space, SizingMode::InherentSize)
            };
            // The automatic minimum is at most min(specified, content), so
            // it can only raise a definite or content-based basis that is
            // already at least that large; resolve it lazily otherwise.
            let min = if needs_min || items[k].min_main.is_some() {
                Some(self.min_main(k, items))
            } else {
                None
            };
            let it = &mut items[k];
            it.basis = basis;
            it.hypothetical = clamp(basis, min, it.max_main).max(it.pb_main);
        }
    }

    /// F10 (main axis): the container's inner main size when not definite.
    fn container_inner_main(&mut self, items: &[Item], gap: f32) -> f32 {
        if let Some(v) = self.ax.main(self.inner()) {
            return v;
        }
        let gaps = gap * items.len().saturating_sub(1) as f32;
        let max_content: f32 =
            items.iter().map(|it| it.hypothetical + it.margin_main()).sum::<f32>() + gaps;
        let content = match self.ax.main(self.cbx.inner_avail) {
            AvailableSpace::MaxContent => max_content,
            AvailableSpace::MinContent => self.min_content_main(items, gap),
            // Fit-content: min(max-content, max(min-content, available)).
            AvailableSpace::Definite(av) if max_content <= av => max_content,
            AvailableSpace::Definite(av) => {
                max_content.min(self.min_content_main(items, gap).max(av))
            }
        };
        let outer = if self.ax.row {
            self.cbx.outer_width(content)
        } else {
            self.cbx.outer_height(content)
        };
        (outer - self.ax.main(Size::new(self.cbx.pb.horizontal(), self.cbx.pb.vertical()))).max(0.0)
    }

    /// Min-content main size: the sum (single-line) or the largest
    /// (multi-line) of the items' min-content contributions (Flexbox §9.9.1,
    /// as Chromium implements it).
    fn min_content_main(&mut self, items: &[Item], gap: f32) -> f32 {
        let mut contributions = Vec::with_capacity(items.len());
        for it in items {
            let size = match it.size_main {
                Some(v) => v,
                None => self.measure_main(it, AvailableSpace::MinContent, SizingMode::InherentSize),
            };
            contributions.push(
                clamp(size, it.min_main_specified, it.max_main).max(it.pb_main) + it.margin_main(),
            );
        }
        if self.c.flex_wrap {
            contributions.into_iter().fold(0.0, f32::max)
        } else {
            contributions.iter().sum::<f32>() + gap * items.len().saturating_sub(1) as f32
        }
    }

    /// F4: greedy line breaking by outer hypothetical main size.
    fn collect_lines(&self, items: &[Item], inner_main: f32, gap: f32) -> Vec<Line> {
        let line = |start, end| Line { start, end, cross: 0.0, max_above: 0.0, pos: 0.0 };
        if !self.c.flex_wrap || items.is_empty() {
            return vec![line(0, items.len())];
        }
        let mut lines = Vec::new();
        let mut start = 0;
        let mut used = 0.0;
        for (k, it) in items.iter().enumerate() {
            let outer = it.hypothetical + it.margin_main();
            if k > start && used + gap + outer > inner_main + LINE_FIT_EPSILON {
                lines.push(line(start, k));
                start = k;
                used = outer;
            } else {
                used += if k > start { gap + outer } else { outer };
            }
        }
        lines.push(line(start, items.len()));
        lines
    }

    /// F5: resolve flexible lengths on one line (Flexbox §9.7).
    fn resolve_flexible_lengths(&mut self, items: &mut [Item], inner_main: f32, gap: f32) {
        let n = items.len();
        if n == 0 {
            return;
        }
        let gaps = gap * (n - 1) as f32;
        let sum_hypothetical: f32 = items.iter().map(|it| it.hypothetical + it.margin_main()).sum();
        let growing = sum_hypothetical + gaps < inner_main;
        for k in 0..n {
            let it = &mut items[k];
            it.target = it.hypothetical;
            let factor = if growing { it.flex_grow } else { it.flex_shrink };
            it.frozen = factor == 0.0
                || (growing && it.basis > it.hypothetical)
                || (!growing && it.basis < it.hypothetical);
            if !it.frozen {
                self.min_main(k, items);
            }
        }
        let outer_sum = |items: &[Item]| -> f32 {
            items
                .iter()
                .map(|it| (if it.frozen { it.target } else { it.basis }) + it.margin_main())
                .sum()
        };
        let initial_free = inner_main - gaps - outer_sum(items);
        loop {
            if items.iter().all(|it| it.frozen) {
                break;
            }
            let mut free = inner_main - gaps - outer_sum(items);
            let factor_sum: f32 = items
                .iter()
                .filter(|it| !it.frozen)
                .map(|it| if growing { it.flex_grow } else { it.flex_shrink })
                .sum();
            if factor_sum < 1.0 {
                let scaled = initial_free * factor_sum;
                if scaled.abs() < free.abs() {
                    free = scaled;
                }
            }
            if growing {
                if factor_sum > 0.0 {
                    for it in items.iter_mut().filter(|it| !it.frozen) {
                        it.target = it.basis + free * (it.flex_grow / factor_sum);
                    }
                }
            } else {
                let scaled_sum: f32 = items
                    .iter()
                    .filter(|it| !it.frozen)
                    .map(|it| it.flex_shrink * (it.basis - it.pb_main).max(0.0))
                    .sum();
                for it in items.iter_mut().filter(|it| !it.frozen) {
                    it.target = if scaled_sum > 0.0 {
                        let scaled = it.flex_shrink * (it.basis - it.pb_main).max(0.0);
                        it.basis + free * (scaled / scaled_sum)
                    } else {
                        it.basis
                    };
                }
            }
            let mut total_violation = 0.0;
            for it in items.iter_mut().filter(|it| !it.frozen) {
                let clamped = clamp(it.target, it.min_main, it.max_main).max(it.pb_main);
                it.violation = clamped - it.target;
                total_violation += it.violation;
                it.target = clamped;
            }
            for it in items.iter_mut().filter(|it| !it.frozen) {
                it.frozen = total_violation == 0.0
                    || (total_violation > 0.0 && it.violation > 0.0)
                    || (total_violation < 0.0 && it.violation < 0.0);
            }
        }
    }

    /// F6: hypothetical cross sizes (and baselines, F8a).
    fn cross_sizes(&mut self, items: &mut [Item], single_line_definite: bool) {
        for k in 0..items.len() {
            let it = &items[k];
            let cross = if let Some(v) = it.size_cross {
                v
            } else if let Some(ratio) = it.aspect_ratio {
                it.clamp_cross(ratio_transfer(
                    ratio,
                    it.content_box,
                    it.target,
                    it.pb_main,
                    it.pb_cross,
                    self.ax.row,
                ))
            } else if let (true, true, Some(v)) =
                (single_line_definite, it.stretches(), it.known_cross)
            {
                // Stretched to the line, which is the container's inner cross
                // size: no need to ask the host.
                v
            } else {
                let input = measure_input(
                    self.ax.size(Some(it.target), None),
                    self.ax.size(AvailableSpace::Definite(it.target), self.cross_avail(it)),
                    self.inner(),
                    SizingMode::InherentSize,
                );
                it.clamp_cross(self.ax.cross(self.m.measure(it.index, &input)))
            };
            let it = &mut items[k];
            it.hypothetical_cross = cross;
            if it.align == AlignItems::Baseline {
                let size = self.ax.size(it.target, cross);
                // Synthesized from the border-box bottom edge when the host
                // has none (CSS Align 3 §9.1).
                it.baseline = Some(self.m.baseline(it.index, size).unwrap_or(size.height));
            }
        }
    }

    fn run(&mut self, perform: bool, out: &mut [ChildFrame]) -> LayoutOutput {
        let ax = self.ax;
        let c = self.c;
        let inner = self.inner();
        let gap_main = lp(ax.main(c.gap), ax.main(inner)).max(0.0);
        let gap_cross = lp(ax.cross(c.gap), ax.cross(inner)).max(0.0);
        let pb = self.cbx.pb;
        let pb_size = Size::new(pb.horizontal(), pb.vertical());

        // F2: items, excluded children, out-of-flow children.
        let mut items = Vec::new();
        let mut out_of_flow = Vec::new();
        for (i, style) in self.children.iter().enumerate() {
            if style.display == Display::None {
                if perform {
                    out[i] = ChildFrame::EXCLUDED;
                }
            } else if style.position.is_out_of_flow() {
                out_of_flow.push(i);
            } else {
                items.push(self.build_item(i, style));
            }
        }

        self.base_sizes(&mut items);
        let inner_main = self.container_inner_main(&items, gap_main);
        let mut lines = self.collect_lines(&items, inner_main, gap_main);
        for line in &lines {
            self.resolve_flexible_lengths(&mut items[line.start..line.end], inner_main, gap_main);
        }

        // F6: cross sizes, line cross sizes, container cross size.
        let definite_cross = ax.cross(inner);
        let single_line_definite = !c.flex_wrap && definite_cross.is_some();
        self.cross_sizes(&mut items, single_line_definite);
        let pb_cross = ax.cross(pb_size);
        let min_inner_cross = ax.cross(self.cbx.constraints.min).map(|v| (v - pb_cross).max(0.0));
        let max_inner_cross = ax.cross(self.cbx.constraints.max).map(|v| (v - pb_cross).max(0.0));
        for line in lines.iter_mut() {
            let mut max_outer = 0.0f32;
            let mut above = 0.0f32;
            let mut below = 0.0f32;
            for it in &items[line.start..line.end] {
                let outer = it.hypothetical_cross + it.margin_cross();
                match it.baseline {
                    Some(b) => {
                        above = above.max(it.m_cs + b);
                        below = below.max(outer - it.m_cs - b);
                    }
                    None => max_outer = max_outer.max(outer),
                }
            }
            line.max_above = above;
            line.cross = match (single_line_definite, definite_cross) {
                (true, Some(v)) => v,
                _ if !c.flex_wrap => {
                    clamp(max_outer.max(above + below), min_inner_cross, max_inner_cross)
                }
                _ => max_outer.max(above + below),
            };
        }
        let line_count = lines.len();
        let inner_cross = match definite_cross {
            Some(v) => v,
            None => {
                let content = lines.iter().map(|l| l.cross).sum::<f32>()
                    + gap_cross * line_count.saturating_sub(1) as f32;
                let outer = if ax.row {
                    self.cbx.outer_height(content)
                } else {
                    self.cbx.outer_width(content)
                };
                (outer - pb_cross).max(0.0)
            }
        };
        let (mut line_pos, line_between) = if c.flex_wrap && line_count > 0 {
            let ac = c.align_content.unwrap_or(AlignContent::Stretch);
            let used =
                lines.iter().map(|l| l.cross).sum::<f32>() + gap_cross * (line_count - 1) as f32;
            let free = inner_cross - used;
            let n = line_count as f32;
            match ac {
                AlignContent::Stretch => {
                    if free > 0.0 {
                        let extra = free / n;
                        for line in lines.iter_mut() {
                            line.cross += extra;
                        }
                    }
                    (0.0, 0.0)
                }
                AlignContent::FlexStart => (0.0, 0.0),
                AlignContent::FlexEnd => (free, 0.0),
                AlignContent::Center => (free / 2.0, 0.0),
                AlignContent::SpaceBetween if free > 0.0 && line_count > 1 => {
                    (0.0, free / (n - 1.0))
                }
                AlignContent::SpaceBetween => (0.0, 0.0),
                AlignContent::SpaceAround if free > 0.0 => (free / (2.0 * n), free / n),
                AlignContent::SpaceEvenly if free > 0.0 => (free / (n + 1.0), free / (n + 1.0)),
                AlignContent::SpaceAround | AlignContent::SpaceEvenly => (0.0, 0.0),
            }
        } else {
            if let Some(line) = lines.first_mut() {
                line.cross = inner_cross;
            }
            (0.0, 0.0)
        };

        // F7 / F8: stretch, then main and cross positions.
        for line in lines.iter_mut() {
            line.pos = line_pos;
            line_pos += line.cross + gap_cross + line_between;
            let line_items = &mut items[line.start..line.end];
            let n = line_items.len();
            for it in line_items.iter_mut() {
                it.cross = if it.stretches() {
                    it.clamp_cross(line.cross - it.margin_cross())
                } else {
                    it.hypothetical_cross
                };
            }
            let used: f32 = line_items.iter().map(|it| it.target + it.margin_main()).sum::<f32>()
                + gap_main * n.saturating_sub(1) as f32;
            let free = inner_main - used;
            let autos = line_items
                .iter()
                .map(|it| it.auto_ms as usize + it.auto_me as usize)
                .sum::<usize>();
            let (start, between, auto_share) = if free > 0.0 && autos > 0 {
                (0.0, 0.0, free / autos as f32)
            } else {
                let (start, between) = justify(c.justify_content, free, n);
                (start, between, 0.0)
            };
            let mut pos = start;
            for it in line_items.iter_mut() {
                pos += it.m_ms + if it.auto_ms { auto_share } else { 0.0 };
                it.main_pos = pos;
                pos += it.target
                    + it.m_me
                    + if it.auto_me { auto_share } else { 0.0 }
                    + gap_main
                    + between;

                let free_cross = line.cross - it.cross - it.margin_cross();
                let offset = if it.auto_cs || it.auto_ce {
                    match (free_cross > 0.0, it.auto_cs, it.auto_ce) {
                        (true, true, true) => free_cross / 2.0,
                        (true, true, false) => free_cross,
                        _ => 0.0,
                    }
                } else {
                    match it.align {
                        AlignItems::FlexStart | AlignItems::Stretch => 0.0,
                        AlignItems::FlexEnd => free_cross,
                        AlignItems::Center => free_cross / 2.0,
                        AlignItems::Baseline => {
                            line.max_above - it.m_cs - it.baseline.unwrap_or(0.0)
                        }
                    }
                };
                it.cross_pos = line.pos + offset + it.m_cs;
            }
        }

        let size = ax.size(inner_main + ax.main(pb_size), inner_cross + pb_cross);
        if !perform {
            return LayoutOutput { size, first_baseline: None };
        }

        // Logical → physical.
        let inner_size = ax.size(inner_main, inner_cross);
        let to_physical = |main_pos: f32, cross_pos: f32, main: f32, cross: f32| -> Point<f32> {
            let main_coord = if ax.main_flip { inner_main - main_pos - main } else { main_pos };
            let cross_coord =
                if ax.cross_flip { inner_cross - cross_pos - cross } else { cross_pos };
            let p = ax.size(main_coord, cross_coord);
            Point { x: pb.left + p.width, y: pb.top + p.height }
        };
        for it in &items {
            let origin = to_physical(it.main_pos, it.cross_pos, it.target, it.cross);
            let rel = relative_offset(&self.children[it.index], inner_size);
            let s = ax.size(it.target, it.cross);
            out[it.index] = ChildFrame {
                x: origin.x + rel.x,
                y: origin.y + rel.y,
                width: s.width,
                height: s.height,
                flags: 0,
            };
        }

        // F11: as the sole item, aligned by `justify-content` and
        // `align-self` (Flexbox §4.1).
        for &i in &out_of_flow {
            let style = &self.children[i];
            let align = style.align_self.or(c.align_items).unwrap_or(AlignItems::Stretch);
            let jc = c.justify_content;
            let static_position = |sz: Size<f32>, mg: Rect<f32>| {
                let (ms, me, cs, ce) = ax.edges(mg);
                let (start, _) = justify(jc, inner_main - ax.main(sz) - ms - me, 1);
                let free_cross = inner_cross - ax.cross(sz) - cs - ce;
                let offset = match align {
                    AlignItems::FlexEnd => free_cross,
                    AlignItems::Center => free_cross / 2.0,
                    _ => 0.0,
                };
                to_physical(start + ms, offset + cs, ax.main(sz), ax.cross(sz))
            };
            out[i] = layout_out_of_flow(i, style, size, self.cbx.border, self.m, static_position);
        }

        // Flexbox §8.5: the first line's baseline-aligned items, else its
        // first item (synthesized from its border box).
        let defer = self.m.defers_first_baseline();
        let first_baseline = lines.first().and_then(|line| {
            let line_items = &items[line.start..line.end];
            let it = line_items.iter().find(|it| it.baseline.is_some()).or(line_items.first())?;
            let frame = out[it.index];
            if defer {
                // The host resolves it from the marked item (README.md §6.2).
                out[it.index].flags |= FLAG_BASELINE_SOURCE;
                return it.baseline.map(|b| frame.y + b);
            }
            let b = match it.baseline {
                Some(b) => b,
                None => self
                    .m
                    .baseline(it.index, Size::new(frame.width, frame.height))
                    .unwrap_or(frame.height),
            };
            Some(frame.y + b)
        });
        LayoutOutput { size, first_baseline }
    }
}
