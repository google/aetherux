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

//! Pieces shared by the flex and overlay algorithms: percentage resolution
//! (F0), the container's own box (F1/F10), the memoizing host wrapper, and
//! out-of-flow placement (F11).

use crate::geometry::{Point, Rect, Size};
use crate::host::{AvailableSpace, LayoutHost, LayoutInput, RunMode, SizingMode};
use crate::record::{ChildFrame, FLAG_OUT_OF_FLOW};
use crate::style::{
    BoxSizing, ComputedLayout, Dimension, LengthPercentage, LengthPercentageAuto, Position,
};

/// Resolves a size property. `Percent` against an indefinite basis behaves
/// as `auto` (CSS2 §10.2, §10.5).
pub(crate) fn dim(d: Dimension, basis: Option<f32>) -> Option<f32> {
    match d {
        Dimension::Auto => None,
        Dimension::Length(v) => Some(v),
        Dimension::Percent(p) => basis.map(|b| b * p),
    }
}

/// Resolves padding or gap. `Percent` against an indefinite basis is 0.
pub(crate) fn lp(v: LengthPercentage, basis: Option<f32>) -> f32 {
    match v {
        LengthPercentage::Length(v) => v,
        LengthPercentage::Percent(p) => basis.map_or(0.0, |b| b * p),
    }
}

/// Resolves a margin or inset. `None` is `auto`; `Percent` against an
/// indefinite basis is 0.
pub(crate) fn lpa(v: LengthPercentageAuto, basis: Option<f32>) -> Option<f32> {
    match v {
        LengthPercentageAuto::Length(v) => Some(v),
        LengthPercentageAuto::Percent(p) => Some(basis.map_or(0.0, |b| b * p)),
        LengthPercentageAuto::Auto => None,
    }
}

/// CSS clamping: `max` first, then `min`, so `min` wins when they conflict
/// (CSS2 §10.4).
pub(crate) fn clamp(v: f32, min: Option<f32>, max: Option<f32>) -> f32 {
    let mut v = v;
    if let Some(mx) = max {
        v = v.min(mx);
    }
    if let Some(mn) = min {
        v = v.max(mn);
    }
    v
}

pub(crate) fn rect_map<T: Copy, U>(r: Rect<T>, f: impl Fn(T) -> U) -> Rect<U> {
    Rect { left: f(r.left), right: f(r.right), top: f(r.top), bottom: f(r.bottom) }
}

pub(crate) fn rect_add(a: Rect<f32>, b: Rect<f32>) -> Rect<f32> {
    Rect {
        left: a.left + b.left,
        right: a.right + b.right,
        top: a.top + b.top,
        bottom: a.bottom + b.bottom,
    }
}

/// Padding plus border of `style`. Percentage padding resolves against the
/// containing block's width on all four sides (CSS2 §8.4, Flexbox §4.2).
pub(crate) fn padding_border(style: &ComputedLayout, cb_width: Option<f32>) -> Rect<f32> {
    let padding = rect_map(style.padding, |v| lp(v, cb_width).max(0.0));
    let border = rect_map(style.border, |v: f32| v.max(0.0));
    rect_add(padding, border)
}

/// Margins of `style` (`None` = `auto`), against the containing block width.
pub(crate) fn margins(style: &ComputedLayout, cb_width: Option<f32>) -> Rect<Option<f32>> {
    rect_map(style.margin, |v| lpa(v, cb_width))
}

/// A node's own border-box sizing constraints, resolved against `basis`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SizeConstraints {
    /// Preferred size (`None` = `auto`), already clamped by min/max and
    /// floored at padding + border (`box-sizing: border-box`).
    pub size: Size<Option<f32>>,
    pub min: Size<Option<f32>>,
    pub max: Size<Option<f32>>,
}

/// Transfers a border-box size on one axis through `aspect-ratio`
/// (width / height) to the other axis. The ratio is of the border box, or of
/// the content box under `box-sizing: content-box` (CSS Sizing 4 §5.1).
pub(crate) fn ratio_transfer(
    ratio: f32,
    content_box: bool,
    from: f32,
    from_pb: f32,
    to_pb: f32,
    to_height: bool,
) -> f32 {
    let from = if content_box { (from - from_pb).max(0.0) } else { from };
    let to = if to_height { from / ratio } else { from * ratio };
    if content_box {
        to + to_pb
    } else {
        to
    }
}

impl SizeConstraints {
    pub(crate) fn resolve(style: &ComputedLayout, basis: Size<Option<f32>>, pb: Rect<f32>) -> Self {
        let pb_size = Size::new(pb.horizontal(), pb.vertical());
        let content_box = style.box_sizing == BoxSizing::ContentBox;
        // Sizes are border-box from here on: a content-box size gains padding + border.
        let outer = |d: Dimension, basis: Option<f32>, pb: f32| {
            dim(d, basis).map(|v| if content_box { v + pb } else { v })
        };
        let min = Size::new(
            outer(style.min_size.width, basis.width, pb_size.width),
            outer(style.min_size.height, basis.height, pb_size.height),
        );
        let max = Size::new(
            outer(style.max_size.width, basis.width, pb_size.width),
            outer(style.max_size.height, basis.height, pb_size.height),
        );
        let mut size = Size::new(
            outer(style.size.width, basis.width, pb_size.width),
            outer(style.size.height, basis.height, pb_size.height),
        );
        // Aspect ratio transfers a definite size to an `auto` axis
        // (CSS Sizing 4 §5.1).
        if let Some(ratio) = style.aspect_ratio.filter(|r| *r > 0.0 && r.is_finite()) {
            let (pw, ph) = (pb_size.width, pb_size.height);
            match (size.width, size.height) {
                (Some(w), None) => {
                    let w = clamp(w, min.width, max.width);
                    size.height = Some(ratio_transfer(ratio, content_box, w, pw, ph, true));
                }
                (None, Some(h)) => {
                    let h = clamp(h, min.height, max.height);
                    size.width = Some(ratio_transfer(ratio, content_box, h, ph, pw, false));
                }
                _ => {}
            }
        }
        let size = Size::new(
            size.width.map(|w| clamp(w, min.width, max.width).max(pb_size.width)),
            size.height.map(|h| clamp(h, min.height, max.height).max(pb_size.height)),
        );
        Self { size, min, max }
    }

    /// Constraints of a node sized under [`SizingMode::ContentSize`].
    pub(crate) fn none() -> Self {
        Self { size: Size::NONE, min: Size::NONE, max: Size::NONE }
    }

    pub(crate) fn clamp_width(&self, w: f32, pb: Rect<f32>) -> f32 {
        clamp(w, self.min.width, self.max.width).max(pb.horizontal())
    }

    pub(crate) fn clamp_height(&self, h: f32, pb: Rect<f32>) -> f32 {
        clamp(h, self.min.height, self.max.height).max(pb.vertical())
    }
}

/// The container being solved: its own box and the space inside it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ContainerBox {
    pub border: Rect<f32>,
    /// Padding plus border.
    pub pb: Rect<f32>,
    /// Border-box constraints. `min` includes the host floor
    /// (`LayoutInput.min_size`).
    pub constraints: SizeConstraints,
    /// Border-box size on each axis when known before laying out children
    /// (`known_dimensions` or a definite style size).
    pub outer: Size<Option<f32>>,
    /// `outer` minus padding and border.
    pub inner: Size<Option<f32>>,
    /// Space for the content box on each axis. Definite whenever `inner` is.
    pub inner_avail: Size<AvailableSpace>,
}

impl ContainerBox {
    pub(crate) fn new(style: &ComputedLayout, input: &LayoutInput) -> Self {
        let parent = input.parent_size;
        let pb = padding_border(style, parent.width);
        let border = rect_map(style.border, |v: f32| v.max(0.0));
        let mut constraints = match input.sizing_mode {
            SizingMode::InherentSize => SizeConstraints::resolve(style, parent, pb),
            SizingMode::ContentSize => SizeConstraints::none(),
        };
        // The host floor behaves like an extra `min-*`.
        let floor = |min: Option<f32>, host: f32| {
            if host > 0.0 {
                Some(min.map_or(host, |m| m.max(host)))
            } else {
                min
            }
        };
        constraints.min.width = floor(constraints.min.width, input.min_size.width);
        constraints.min.height = floor(constraints.min.height, input.min_size.height);
        let outer = Size::new(
            input
                .known_dimensions
                .width
                .or(constraints.size.width.map(|w| constraints.clamp_width(w, pb))),
            input
                .known_dimensions
                .height
                .or(constraints.size.height.map(|h| constraints.clamp_height(h, pb))),
        );
        let inner = Size::new(
            outer.width.map(|w| (w - pb.horizontal()).max(0.0)),
            outer.height.map(|h| (h - pb.vertical()).max(0.0)),
        );
        let avail = |inner: Option<f32>, space: AvailableSpace, pb: f32| match inner {
            Some(v) => AvailableSpace::Definite(v),
            None => match space {
                AvailableSpace::Definite(v) => AvailableSpace::Definite((v - pb).max(0.0)),
                other => other,
            },
        };
        let mut inner_avail = Size::new(
            avail(inner.width, input.available_space.width, pb.horizontal()),
            avail(inner.height, input.available_space.height, pb.vertical()),
        );
        // Chromium has no distinct min-content *block* size: it lays the box
        // out with an indefinite height, so min-content height equals
        // max-content height (tie-breaker, README.md §9).
        if inner_avail.height == AvailableSpace::MinContent {
            inner_avail.height = AvailableSpace::MaxContent;
        }
        Self { border, pb, constraints, outer, inner, inner_avail }
    }

    /// Final border-box width from a content-box width (F10).
    pub(crate) fn outer_width(&self, content: f32) -> f32 {
        self.outer.width.unwrap_or_else(|| {
            self.constraints.clamp_width(content + self.pb.horizontal(), self.pb)
        })
    }

    /// Final border-box height from a content-box height (F10).
    pub(crate) fn outer_height(&self, content: f32) -> f32 {
        self.outer
            .height
            .unwrap_or_else(|| self.constraints.clamp_height(content + self.pb.vertical(), self.pb))
    }
}

/// Wraps the host: memoizes identical queries within one solve (README.md
/// §4), echoes known dimensions, and sanitizes answers.
pub(crate) struct Measurer<'a, H: LayoutHost + ?Sized> {
    host: &'a mut H,
    cache: Vec<(usize, LayoutInput, Size<f32>)>,
}

impl<'a, H: LayoutHost + ?Sized> Measurer<'a, H> {
    pub(crate) fn new(host: &'a mut H) -> Self {
        Self { host, cache: Vec::new() }
    }

    pub(crate) fn measure(&mut self, child: usize, input: &LayoutInput) -> Size<f32> {
        if let Some((_, _, size)) = self.cache.iter().find(|(c, i, _)| *c == child && i == input) {
            return *size;
        }
        let raw = self.host.measure(child, input);
        let sane = |v: f32| {
            debug_assert!(v.is_finite() && v >= 0.0, "host measured child {child} as {v}");
            if v.is_finite() && v >= 0.0 {
                v
            } else {
                0.0
            }
        };
        let size = Size::new(
            input.known_dimensions.width.unwrap_or_else(|| sane(raw.width)),
            input.known_dimensions.height.unwrap_or_else(|| sane(raw.height)),
        );
        self.cache.push((child, *input, size));
        size
    }

    pub(crate) fn baseline(&mut self, child: usize, size: Size<f32>) -> Option<f32> {
        self.host.baseline(child, size).filter(|b| b.is_finite())
    }

    /// [`LayoutHost::defers_first_baseline`].
    pub(crate) fn defers_first_baseline(&self) -> bool {
        self.host.defers_first_baseline()
    }
}

/// A size query for a child: content-size measurement, never layout.
pub(crate) fn measure_input(
    known: Size<Option<f32>>,
    available: Size<AvailableSpace>,
    parent: Size<Option<f32>>,
    sizing_mode: SizingMode,
) -> LayoutInput {
    LayoutInput {
        run_mode: RunMode::ComputeSize,
        known_dimensions: known,
        available_space: available,
        parent_size: parent,
        min_size: Size::ZERO,
        sizing_mode,
    }
}

/// Applies `position: relative` offsets (CSS2 §9.4.3): `left` wins over
/// `right` and `top` over `bottom`; percentages against the containing block.
pub(crate) fn relative_offset(style: &ComputedLayout, cb: Size<f32>) -> Point<f32> {
    if style.position != Position::Relative {
        return Point::default();
    }
    let l = lpa(style.inset.left, Some(cb.width));
    let r = lpa(style.inset.right, Some(cb.width));
    let t = lpa(style.inset.top, Some(cb.height));
    let b = lpa(style.inset.bottom, Some(cb.height));
    Point { x: l.or(r.map(|r| -r)).unwrap_or(0.0), y: t.or(b.map(|b| -b)).unwrap_or(0.0) }
}

/// Lays out one `position: absolute | fixed` child against the container's
/// padding box (F11). `static_position(border_box_size, margins)` returns the
/// physical border-box origin the child would have as the container's sole
/// in-flow child, used on axes where both insets are `auto`.
pub(crate) fn layout_out_of_flow<H: LayoutHost + ?Sized>(
    index: usize,
    style: &ComputedLayout,
    container_size: Size<f32>,
    border: Rect<f32>,
    m: &mut Measurer<'_, H>,
    static_position: impl Fn(Size<f32>, Rect<f32>) -> Point<f32>,
) -> ChildFrame {
    let cb = Size::new(
        (container_size.width - border.horizontal()).max(0.0),
        (container_size.height - border.vertical()).max(0.0),
    );
    let basis = Size::new(Some(cb.width), Some(cb.height));
    let l = lpa(style.inset.left, basis.width);
    let r = lpa(style.inset.right, basis.width);
    let t = lpa(style.inset.top, basis.height);
    let b = lpa(style.inset.bottom, basis.height);
    let pb = padding_border(style, basis.width);
    let margin = margins(style, basis.width);
    let c = SizeConstraints::resolve(style, basis, pb);

    // CSS2 §10.3.7 / §10.6.4: `auto` margins with both insets and a definite
    // size absorb the remaining space; otherwise they are 0.
    let mut ml = margin.left.unwrap_or(0.0);
    let mut mr = margin.right.unwrap_or(0.0);
    let mut mt = margin.top.unwrap_or(0.0);
    let mut mb = margin.bottom.unwrap_or(0.0);

    let stretch_w = match (style.size.width, l, r) {
        (Dimension::Auto, Some(l), Some(r)) => Some(c.clamp_width(cb.width - l - r - ml - mr, pb)),
        _ => None,
    };
    let stretch_h = match (style.size.height, t, b) {
        (Dimension::Auto, Some(t), Some(b)) => {
            Some(c.clamp_height(cb.height - t - b - mt - mb, pb))
        }
        _ => None,
    };
    let mut w = c.size.width.or(stretch_w);
    let mut h = c.size.height.or(stretch_h);
    if let Some(ratio) = style.aspect_ratio.filter(|r| *r > 0.0 && r.is_finite()) {
        let cbx = style.box_sizing == BoxSizing::ContentBox;
        let (pw, ph) = (pb.horizontal(), pb.vertical());
        match (w, h) {
            (Some(w0), None) => {
                h = Some(c.clamp_height(ratio_transfer(ratio, cbx, w0, pw, ph, true), pb))
            }
            (None, Some(h0)) => {
                w = Some(c.clamp_width(ratio_transfer(ratio, cbx, h0, ph, pw, false), pb))
            }
            _ => {}
        }
    }
    if w.is_none() || h.is_none() {
        // Shrink-to-fit in the space between the insets that are set.
        let avail_w = (cb.width - l.unwrap_or(0.0) - r.unwrap_or(0.0) - ml - mr).max(0.0);
        let avail_h = (cb.height - t.unwrap_or(0.0) - b.unwrap_or(0.0) - mt - mb).max(0.0);
        let measured = m.measure(
            index,
            &measure_input(
                Size::new(w, h),
                Size::new(AvailableSpace::Definite(avail_w), AvailableSpace::Definite(avail_h)),
                basis,
                SizingMode::InherentSize,
            ),
        );
        w = Some(w.unwrap_or_else(|| c.clamp_width(measured.width, pb)));
        h = Some(h.unwrap_or_else(|| c.clamp_height(measured.height, pb)));
    }
    let (w, h) = (w.unwrap_or(0.0), h.unwrap_or(0.0));

    if let (Some(l), Some(r)) = (l, r) {
        if margin.left.is_none() || margin.right.is_none() {
            let free = cb.width - l - r - w - ml - mr;
            match (margin.left.is_none(), margin.right.is_none()) {
                (true, true) if free > 0.0 => {
                    ml += free / 2.0;
                    mr += free / 2.0;
                }
                (true, false) => ml += free,
                (false, true) => mr += free,
                _ => {}
            }
        }
    }
    if let (Some(t), Some(b)) = (t, b) {
        if margin.top.is_none() || margin.bottom.is_none() {
            let free = cb.height - t - b - h - mt - mb;
            match (margin.top.is_none(), margin.bottom.is_none()) {
                (true, true) if free > 0.0 => {
                    mt += free / 2.0;
                    mb += free / 2.0;
                }
                (true, false) => mt += free,
                (false, true) => mb += free,
                _ => {}
            }
        }
    }

    let size = Size::new(w, h);
    let resolved_margins = Rect { left: ml, right: mr, top: mt, bottom: mb };
    let needs_static = (l.is_none() && r.is_none()) || (t.is_none() && b.is_none());
    let static_origin =
        if needs_static { static_position(size, resolved_margins) } else { Point::default() };
    let x = match (l, r) {
        (Some(l), _) => border.left + l + ml,
        (None, Some(r)) => container_size.width - border.right - r - mr - w,
        (None, None) => static_origin.x,
    };
    let y = match (t, b) {
        (Some(t), _) => border.top + t + mt,
        (None, Some(b)) => container_size.height - border.bottom - b - mb - h,
        (None, None) => static_origin.y,
    };
    ChildFrame { x, y, width: w, height: h, flags: FLAG_OUT_OF_FLOW }
}
