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

//! Scroll view semantics shared by every client (STATE_SEMANTICS.md §13).
//!
//! The clients own the geometry (Compose `LazyListState.layoutInfo`, SwiftUI geometry, the
//! DOM) and mirror these functions. This module is the reference that the shared vectors
//! ([`ACTIVE_ITEM_VECTORS`], [`ALIGN_VECTORS`], [`ADVANCE_VECTORS`], [`SCROLL_LINK_VECTORS`],
//! [`SCROLL_LINK_RTL_VECTORS`], [`LAZY_OFFSET_VECTORS`],
//! [`SCROLL_TRANSITION_PHASE_VECTORS`], [`SCROLL_TRANSITION_VALUE_VECTORS`])
//! pin; the Kotlin, Swift
//! and TypeScript code replays the same tables.
//!
//! All positions are along the scroll axis, in the content's coordinate space, measured from
//! the logical leading edge (so RTL horizontal scrolls are already flipped).

/// Where an index scroll puts the item (`ScrollNodeParams.align`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    /// The item's leading edge at the viewport's leading edge.
    Start,
    /// The item's centre at the viewport's centre.
    Center,
    /// The item's trailing edge at the viewport's trailing edge.
    End,
    /// No scroll when the item is fully visible; otherwise the smallest scroll that shows it
    /// (`Start` when it is before the viewport or larger than it, `End` when it is after).
    Nearest,
}

/// `ScrollSnapMode` values (layout.proto).
pub const SNAP_NONE: i32 = 0;
pub const SNAP_START: i32 = 1;
pub const SNAP_CENTER: i32 = 2;
pub const SNAP_END: i32 = 3;

/// `ScrollNodeParams.align`; empty or unknown falls back to the target's snap alignment, else
/// `Start`.
pub fn resolve_align(align: &str, snap_mode: i32) -> Align {
    match align {
        "start" => Align::Start,
        "center" => Align::Center,
        "end" => Align::End,
        "nearest" => Align::Nearest,
        _ => match snap_mode {
            SNAP_CENTER => Align::Center,
            SNAP_END => Align::End,
            _ => Align::Start,
        },
    }
}

/// Clamps an index scroll target to `[0, count - 1]`; `None` when there are no items.
pub fn clamp_index(index: i64, count: usize) -> Option<usize> {
    if count == 0 {
        return None;
    }
    Some(index.clamp(0, count as i64 - 1) as usize)
}

/// The scroll offset that puts the item `[item_start, item_end)` where `align` asks, in a
/// viewport of `viewport_len` currently scrolled to `offset`, clamped to
/// `[0, max(0, content_len - viewport_len)]`.
pub fn align_offset(
    item_start: f32,
    item_end: f32,
    offset: f32,
    viewport_len: f32,
    content_len: f32,
    align: Align,
) -> f32 {
    let target = match align {
        Align::Start => item_start,
        Align::Center => (item_start + item_end) / 2.0 - viewport_len / 2.0,
        Align::End => item_end - viewport_len,
        Align::Nearest => {
            if item_start >= offset && item_end <= offset + viewport_len {
                offset
            } else if item_start < offset || item_end - item_start > viewport_len {
                item_start
            } else {
                item_end - viewport_len
            }
        }
    };
    let max = (content_len - viewport_len).max(0.0);
    target.clamp(0.0, max)
}

/// The active item (`scroll_active_item_state_key`): with snap CENTER, the item that
/// intersects the viewport centre; otherwise the first item, in logical order, that is at
/// least partly visible in `[viewport_start, viewport_end)`. `-1` when none is.
///
/// `items` are `(start, end)` in logical order; an item touching the viewport only at an edge
/// is not visible.
pub fn active_item(
    items: &[(f32, f32)],
    viewport_start: f32,
    viewport_end: f32,
    snap_mode: i32,
) -> i32 {
    if snap_mode == SNAP_CENTER {
        let centre = (viewport_start + viewport_end) / 2.0;
        // The centre may fall in a gap between items: then the nearest visible item wins,
        // the earlier one on a tie.
        let mut best: Option<(usize, f32)> = None;
        for (i, &(s, e)) in items.iter().enumerate() {
            if s <= centre && centre < e {
                return i as i32;
            }
            if e <= viewport_start || s >= viewport_end {
                continue;
            }
            let d = if centre < s { s - centre } else { centre - e };
            if best.map_or(true, |(_, bd)| d < bd) {
                best = Some((i, d));
            }
        }
        return best.map_or(-1, |(i, _)| i as i32);
    }
    for (i, &(s, e)) in items.iter().enumerate() {
        if e > viewport_start && s < viewport_end {
            return i as i32;
        }
    }
    -1
}

/// The next auto-advance index after `current`, or `None` to stop.
pub fn next_auto_advance(current: usize, count: usize, looping: bool) -> Option<usize> {
    if count == 0 {
        return None;
    }
    if current + 1 < count {
        Some(current + 1)
    } else if looping && count > 1 {
        Some(0)
    } else {
        None
    }
}

/// The values a scroll view writes to `scroll_offset_key` / `scroll_progress_key` (§13): the
/// logical `offset` clamped to `[0, extent]`, where `extent = content_len - viewport_len` (never
/// negative), and that offset as a fraction of the extent (0 when the content does not scroll).
/// The offset is rounded to 0.1 dp and the progress to 4 decimals, so a frame that moves less
/// writes nothing.
pub fn scroll_link(offset: f32, viewport_len: f32, content_len: f32) -> (f32, f32) {
    let extent = (content_len - viewport_len).max(0.0);
    let clamped = if offset.is_finite() { offset.clamp(0.0, extent) } else { 0.0 };
    let progress = if extent > 0.0 { clamped / extent } else { 0.0 };
    ((clamped * 10.0).round() / 10.0, (progress * 10_000.0).round() / 10_000.0)
}

/// A scroll transition's phase (§13, scroll transition) for a node spanning
/// `[item_start, item_end]` in a viewport spanning `[viewport_start, viewport_end]`, both along
/// the scroll axis in logical coordinates (leading edge first). 0 while the node is fully
/// visible or covers the viewport; otherwise `-(1 - ratio)` when it is cut by (or lies beyond)
/// the leading edge and `+(1 - ratio)` at the trailing edge, where `ratio` is its visible length
/// over `min(node length, viewport length)`. A zero-length node is 0 inside the viewport and
/// ±1 outside it. Rounded to 4 decimals; 0 for a degenerate viewport or non-finite input.
pub fn scroll_transition_phase(
    item_start: f32,
    item_end: f32,
    viewport_start: f32,
    viewport_end: f32,
) -> f32 {
    let finite = [item_start, item_end, viewport_start, viewport_end].iter().all(|v| v.is_finite());
    let viewport_len = viewport_end - viewport_start;
    if !finite || viewport_len <= 0.0 {
        return 0.0;
    }
    let len = item_end - item_start;
    let side = if item_start < viewport_start { -1.0 } else { 1.0 };
    if len <= 0.0 {
        let inside = item_start >= viewport_start && item_start <= viewport_end;
        return if inside { 0.0 } else { side };
    }
    let visible = (item_end.min(viewport_end) - item_start.max(viewport_start)).max(0.0);
    let ratio = (visible / len.min(viewport_len)).min(1.0);
    if ratio >= 1.0 {
        return 0.0;
    }
    let phase = side * (1.0 - ratio);
    (phase * 10_000.0).round() / 10_000.0
}

/// A scroll transition property at `phase` (§13): `identity` at 0, interpolated linearly to the
/// leading edge's value at -1 or the trailing edge's at +1 (an unset edge keeps the identity).
/// `|phase|` is clamped to 1.
pub fn scroll_transition_value(
    phase: f32,
    identity: f32,
    leading: Option<f32>,
    trailing: Option<f32>,
) -> f32 {
    if !phase.is_finite() {
        return identity;
    }
    let target = if phase < 0.0 { leading } else { trailing }.unwrap_or(identity);
    identity + (target - identity) * phase.abs().min(1.0)
}

/// `(item_start, item_end, viewport_start, viewport_end, expected_phase)`.
pub const SCROLL_TRANSITION_PHASE_VECTORS: &[(f32, f32, f32, f32, f32)] = &[
    // Fully visible.
    (100.0, 200.0, 0.0, 600.0, 0.0),
    // Half cut by the leading edge, then the trailing edge.
    (-50.0, 50.0, 0.0, 600.0, -0.5),
    (550.0, 650.0, 0.0, 600.0, 0.5),
    (-25.0, 75.0, 0.0, 600.0, -0.25),
    // Just outside: the far end of the transition.
    (-100.0, 0.0, 0.0, 600.0, -1.0),
    (600.0, 700.0, 0.0, 600.0, 1.0),
    (-900.0, -800.0, 0.0, 600.0, -1.0),
    // Longer than the viewport: identity while it covers it, else measured against the
    // viewport's length.
    (-200.0, 1000.0, 0.0, 600.0, 0.0),
    (-300.0, 500.0, 0.0, 600.0, -0.1667),
    (200.0, 1000.0, 0.0, 600.0, 0.3333),
    // A viewport that does not start at 0.
    (950.0, 1050.0, 1000.0, 1600.0, -0.5),
    // Zero-length nodes and degenerate viewports.
    (300.0, 300.0, 0.0, 600.0, 0.0),
    (-10.0, -10.0, 0.0, 600.0, -1.0),
    (0.0, 100.0, 0.0, 0.0, 0.0),
];

/// `(phase, identity, leading, trailing, expected_value)`.
pub const SCROLL_TRANSITION_VALUE_VECTORS: &[(f32, f32, Option<f32>, Option<f32>, f32)] = &[
    (0.0, 1.0, Some(0.3), Some(0.3), 1.0),
    (-0.5, 1.0, Some(0.3), Some(0.3), 0.65),
    (0.25, 0.0, Some(-20.0), Some(20.0), 5.0),
    (-0.25, 0.0, Some(-20.0), Some(20.0), -5.0),
    (1.0, 1.0, None, Some(0.5), 0.5),
    (-1.0, 1.0, None, Some(0.5), 1.0),
    (-2.0, 0.0, Some(30.0), Some(30.0), 30.0),
];

/// A lazy list's scroll position for scroll-linked state (§13), `(offset, extent)`, when the
/// platform keeps no absolute offset (Compose's `LazyListState`). `sizes[i]` is item `i`'s
/// main-axis size the last time it was laid out (`None` if it never was); items never measured
/// count at the mean measured size. The offset is the sizes before `first_index`, plus one
/// `spacing` per item, plus `first_scroll_offset`; the content is every item, the gaps between
/// them and both content paddings. The ends are exact: 0 when the list cannot scroll back and the
/// extent when it cannot scroll forward. `None` before any item is measured.
#[allow(clippy::too_many_arguments)]
pub fn lazy_list_offset(
    sizes: &[Option<f32>],
    first_index: usize,
    first_scroll_offset: f32,
    spacing: f32,
    padding_before: f32,
    padding_after: f32,
    viewport_len: f32,
    can_scroll_back: bool,
    can_scroll_forward: bool,
) -> Option<(f32, f32)> {
    let measured: Vec<f32> = sizes.iter().flatten().copied().collect();
    if measured.is_empty() {
        return None;
    }
    let mean = measured.iter().sum::<f32>() / measured.len() as f32;
    let size = |s: &Option<f32>| s.unwrap_or(mean);
    let n = sizes.len();
    let content = sizes.iter().map(size).sum::<f32>()
        + spacing * n.saturating_sub(1) as f32
        + padding_before
        + padding_after;
    let extent = (content - viewport_len).max(0.0);
    let first = first_index.min(n);
    let offset = if !can_scroll_back {
        0.0
    } else if !can_scroll_forward {
        extent
    } else {
        sizes[..first].iter().map(size).sum::<f32>() + spacing * first as f32 + first_scroll_offset
    };
    Some((offset, extent))
}

/// [`lazy_list_offset`] vectors.
pub struct LazyOffsetVector {
    pub sizes: &'static [Option<f32>],
    pub first_index: usize,
    pub first_scroll_offset: f32,
    pub spacing: f32,
    pub padding_before: f32,
    pub padding_after: f32,
    pub viewport_len: f32,
    pub can_scroll_back: bool,
    pub can_scroll_forward: bool,
    /// `(offset, extent)`, or `None` before any item is measured.
    pub expected: Option<(f32, f32)>,
}

const MIXED: &[Option<f32>] =
    &[Some(100.0), Some(40.0), Some(200.0), Some(40.0), Some(100.0), Some(40.0)];

pub const LAZY_OFFSET_VECTORS: &[LazyOffsetVector] = &[
    // Mixed row heights, all measured: the offset is the exact sum (100 + 40 + 2 gaps + 30), not a
    // mean of whichever rows happen to be visible.
    LazyOffsetVector {
        sizes: MIXED,
        first_index: 2,
        first_scroll_offset: 30.0,
        spacing: 8.0,
        padding_before: 0.0,
        padding_after: 0.0,
        viewport_len: 100.0,
        can_scroll_back: true,
        can_scroll_forward: true,
        expected: Some((186.0, 460.0)),
    },
    // Scrolling within the tall row moves the offset one-for-one.
    LazyOffsetVector {
        sizes: MIXED,
        first_index: 2,
        first_scroll_offset: 31.0,
        spacing: 8.0,
        padding_before: 0.0,
        padding_after: 0.0,
        viewport_len: 100.0,
        can_scroll_back: true,
        can_scroll_forward: true,
        expected: Some((187.0, 460.0)),
    },
    // Crossing into the next row is continuous: the end of row 2 is the start of row 3.
    LazyOffsetVector {
        sizes: MIXED,
        first_index: 3,
        first_scroll_offset: 0.0,
        spacing: 8.0,
        padding_before: 0.0,
        padding_after: 0.0,
        viewport_len: 100.0,
        can_scroll_back: true,
        can_scroll_forward: true,
        expected: Some((364.0, 460.0)),
    },
    // Rows never laid out (a jump past them) count at the mean measured size, 50.
    LazyOffsetVector {
        sizes: &[None, None, Some(40.0), Some(60.0), Some(50.0), None],
        first_index: 2,
        first_scroll_offset: 10.0,
        spacing: 0.0,
        padding_before: 16.0,
        padding_after: 16.0,
        viewport_len: 120.0,
        can_scroll_back: true,
        can_scroll_forward: true,
        expected: Some((110.0, 212.0)),
    },
    // The ends are exact whatever the estimate.
    LazyOffsetVector {
        sizes: MIXED,
        first_index: 0,
        first_scroll_offset: 0.0,
        spacing: 8.0,
        padding_before: 0.0,
        padding_after: 0.0,
        viewport_len: 100.0,
        can_scroll_back: false,
        can_scroll_forward: true,
        expected: Some((0.0, 460.0)),
    },
    LazyOffsetVector {
        sizes: MIXED,
        first_index: 4,
        first_scroll_offset: 2.0,
        spacing: 8.0,
        padding_before: 0.0,
        padding_after: 0.0,
        viewport_len: 100.0,
        can_scroll_back: true,
        can_scroll_forward: false,
        expected: Some((460.0, 460.0)),
    },
    // Content shorter than the viewport never scrolls.
    LazyOffsetVector {
        sizes: &[Some(20.0), Some(20.0)],
        first_index: 0,
        first_scroll_offset: 0.0,
        spacing: 4.0,
        padding_before: 0.0,
        padding_after: 0.0,
        viewport_len: 300.0,
        can_scroll_back: false,
        can_scroll_forward: false,
        expected: Some((0.0, 0.0)),
    },
    // Nothing measured yet.
    LazyOffsetVector {
        sizes: &[None, None],
        first_index: 0,
        first_scroll_offset: 0.0,
        spacing: 0.0,
        padding_before: 0.0,
        padding_after: 0.0,
        viewport_len: 300.0,
        can_scroll_back: false,
        can_scroll_forward: true,
        expected: None,
    },
];

/// `(offset, viewport_len, content_len, expected_offset, expected_progress)`.
pub const SCROLL_LINK_VECTORS: &[(f32, f32, f32, f32, f32)] = &[
    (0.0, 600.0, 1800.0, 0.0, 0.0),
    (300.0, 600.0, 1800.0, 300.0, 0.25),
    (1200.0, 600.0, 1800.0, 1200.0, 1.0),
    // Overscroll (iOS bounce, Android stretch) is not reported.
    (-40.0, 600.0, 1800.0, 0.0, 0.0),
    (1260.0, 600.0, 1800.0, 1200.0, 1.0),
    // Content that fits never scrolls.
    (12.0, 600.0, 400.0, 0.0, 0.0),
    // Rounding: 0.1 dp, 4 decimals.
    (123.456, 600.0, 1600.0, 123.5, 0.1235),
    (1.0, 100.0, 103.0, 1.0, 0.3333),
];

/// How a platform reports a horizontal scroll position in a right-to-left layout (§13).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RtlScrollOrigin {
    /// Already logical: 0 at the leading (right) edge, growing toward the end (Compose
    /// `ScrollState` / `LazyListState`, Flutter's `ScrollPosition`).
    Logical = 0,
    /// 0 at the leading edge, growing negative toward the end (the web's `scrollLeft`).
    Negative = 1,
    /// Measured from the physical left edge, which is the logical end (UIKit's `contentOffset`,
    /// SwiftUI geometry frames).
    Physical = 2,
}

/// The logical scroll position (0 at the leading edge, growing toward the logical end) of a
/// horizontal scroll view whose platform reports `position` with `origin`. Unchanged in LTR. Feed
/// the result to [`scroll_link`], which clamps it.
pub fn logical_scroll_position(
    position: f32,
    viewport_len: f32,
    content_len: f32,
    rtl: bool,
    origin: RtlScrollOrigin,
) -> f32 {
    if !rtl {
        return position;
    }
    match origin {
        RtlScrollOrigin::Logical => position,
        RtlScrollOrigin::Negative => -position,
        RtlScrollOrigin::Physical => (content_len - viewport_len).max(0.0) - position,
    }
}

/// RTL horizontal scroll views: `(position, viewport_len, content_len, origin, expected_offset,
/// expected_progress)`, where `origin` is a [`RtlScrollOrigin`] discriminant and the expectation
/// is `scroll_link(logical_scroll_position(..., rtl = true, origin), ...)`. Each platform's
/// convention reaches the same logical offset, clamped at both ends.
pub const SCROLL_LINK_RTL_VECTORS: &[(f32, f32, f32, u8, f32, f32)] = &[
    // Logical (Compose, Flutter): unchanged.
    (0.0, 300.0, 1000.0, 0, 0.0, 0.0),
    (350.0, 300.0, 1000.0, 0, 350.0, 0.5),
    (700.0, 300.0, 1000.0, 0, 700.0, 1.0),
    (-40.0, 300.0, 1000.0, 0, 0.0, 0.0),
    (760.0, 300.0, 1000.0, 0, 700.0, 1.0),
    // Negative (web `scrollLeft`): 0 down to -extent.
    (0.0, 300.0, 1000.0, 1, 0.0, 0.0),
    (-350.0, 300.0, 1000.0, 1, 350.0, 0.5),
    (-700.0, 300.0, 1000.0, 1, 700.0, 1.0),
    (25.0, 300.0, 1000.0, 1, 0.0, 0.0),
    (-780.0, 300.0, 1000.0, 1, 700.0, 1.0),
    // Physical (UIKit, SwiftUI frames): the leading edge rests at the extent.
    (700.0, 300.0, 1000.0, 2, 0.0, 0.0),
    (350.0, 300.0, 1000.0, 2, 350.0, 0.5),
    (175.0, 300.0, 1000.0, 2, 525.0, 0.75),
    (0.0, 300.0, 1000.0, 2, 700.0, 1.0),
    (740.0, 300.0, 1000.0, 2, 0.0, 0.0),
    (-30.0, 300.0, 1000.0, 2, 700.0, 1.0),
    // Content that fits never scrolls, whatever the convention.
    (0.0, 300.0, 200.0, 2, 0.0, 0.0),
    (-10.0, 300.0, 200.0, 1, 0.0, 0.0),
];

/// `(items, viewport_start, viewport_end, snap_mode, expected)`.
pub const ACTIVE_ITEM_VECTORS: &[(&[(f32, f32)], f32, f32, i32, i32)] = &[
    // Leading-edge rule: the first partly visible item.
    (&[(0.0, 100.0), (110.0, 210.0), (220.0, 320.0)], 0.0, 150.0, SNAP_NONE, 0),
    (&[(0.0, 100.0), (110.0, 210.0), (220.0, 320.0)], 99.0, 249.0, SNAP_NONE, 0),
    // Touching only at the edge is not visible.
    (&[(0.0, 100.0), (110.0, 210.0), (220.0, 320.0)], 100.0, 250.0, SNAP_NONE, 1),
    (&[(0.0, 100.0), (110.0, 210.0), (220.0, 320.0)], 105.0, 255.0, SNAP_START, 1),
    // Centre rule.
    (&[(0.0, 100.0), (110.0, 210.0), (220.0, 320.0)], 60.0, 210.0, SNAP_CENTER, 1),
    // Centre in a gap: the nearest visible item, the earlier one on a tie.
    (&[(0.0, 100.0), (110.0, 210.0), (220.0, 320.0)], 30.0, 180.0, SNAP_CENTER, 0),
    (&[(0.0, 100.0), (110.0, 210.0), (220.0, 320.0)], 31.0, 181.0, SNAP_CENTER, 1),
    // Nothing visible.
    (&[(0.0, 100.0)], 200.0, 300.0, SNAP_NONE, -1),
    (&[(0.0, 100.0)], 200.0, 300.0, SNAP_CENTER, -1),
    (&[], 0.0, 100.0, SNAP_NONE, -1),
];

/// `(item_start, item_end, offset, viewport_len, content_len, align, expected)`.
pub const ALIGN_VECTORS: &[(f32, f32, f32, f32, f32, Align, f32)] = &[
    (300.0, 400.0, 0.0, 200.0, 1000.0, Align::Start, 300.0),
    (300.0, 400.0, 0.0, 200.0, 1000.0, Align::Center, 250.0),
    (300.0, 400.0, 0.0, 200.0, 1000.0, Align::End, 200.0),
    // Clamped to the scroll range.
    (900.0, 1000.0, 0.0, 200.0, 1000.0, Align::Start, 800.0),
    (0.0, 100.0, 500.0, 200.0, 1000.0, Align::Center, 0.0),
    // Nearest: visible stays, before aligns start, after aligns end.
    (300.0, 400.0, 250.0, 200.0, 1000.0, Align::Nearest, 250.0),
    (300.0, 400.0, 350.0, 200.0, 1000.0, Align::Nearest, 300.0),
    (300.0, 400.0, 0.0, 200.0, 1000.0, Align::Nearest, 200.0),
    // Content shorter than the viewport never scrolls.
    (50.0, 100.0, 0.0, 200.0, 150.0, Align::End, 0.0),
];

/// `(current, count, looping, expected)`.
pub const ADVANCE_VECTORS: &[(usize, usize, bool, Option<usize>)] = &[
    (0, 3, false, Some(1)),
    (2, 3, false, None),
    (2, 3, true, Some(0)),
    (0, 1, true, None),
    (0, 0, true, None),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_item_vectors() {
        for (i, &(items, s, e, snap, want)) in ACTIVE_ITEM_VECTORS.iter().enumerate() {
            assert_eq!(active_item(items, s, e, snap), want, "vector {i}");
        }
    }

    #[test]
    fn align_vectors() {
        for (i, &(s, e, off, vp, content, align, want)) in ALIGN_VECTORS.iter().enumerate() {
            assert_eq!(align_offset(s, e, off, vp, content, align), want, "vector {i}");
        }
    }

    #[test]
    fn advance_vectors() {
        for (i, &(cur, count, looping, want)) in ADVANCE_VECTORS.iter().enumerate() {
            assert_eq!(next_auto_advance(cur, count, looping), want, "vector {i}");
        }
    }

    #[test]
    fn scroll_link_vectors() {
        for (i, &(off, vp, content, want_off, want_p)) in SCROLL_LINK_VECTORS.iter().enumerate() {
            assert_eq!(scroll_link(off, vp, content), (want_off, want_p), "vector {i}");
        }
        assert_eq!(scroll_link(f32::NAN, 100.0, 300.0), (0.0, 0.0));
    }

    #[test]
    fn scroll_link_rtl_vectors() {
        let origins =
            [RtlScrollOrigin::Logical, RtlScrollOrigin::Negative, RtlScrollOrigin::Physical];
        for (i, &(pos, vp, content, origin, want_off, want_p)) in
            SCROLL_LINK_RTL_VECTORS.iter().enumerate()
        {
            let origin = origins[usize::from(origin)];
            let logical = logical_scroll_position(pos, vp, content, true, origin);
            assert_eq!(scroll_link(logical, vp, content), (want_off, want_p), "rtl vector {i}");
            // LTR positions are already logical.
            assert_eq!(logical_scroll_position(pos, vp, content, false, origin), pos);
        }
    }

    #[test]
    fn scroll_transition_vectors() {
        for (i, &(is, ie, vs, ve, want)) in SCROLL_TRANSITION_PHASE_VECTORS.iter().enumerate() {
            assert_eq!(scroll_transition_phase(is, ie, vs, ve), want, "phase vector {i}");
        }
        for (i, &(phase, identity, leading, trailing, want)) in
            SCROLL_TRANSITION_VALUE_VECTORS.iter().enumerate()
        {
            let got = scroll_transition_value(phase, identity, leading, trailing);
            assert!((got - want).abs() < 1e-5, "value vector {i}: {got} != {want}");
        }
        assert_eq!(scroll_transition_phase(f32::NAN, 1.0, 0.0, 600.0), 0.0);
        assert_eq!(scroll_transition_value(f32::NAN, 1.0, Some(0.0), Some(0.0)), 1.0);
    }

    #[test]
    fn lazy_offset_vectors() {
        for (i, v) in LAZY_OFFSET_VECTORS.iter().enumerate() {
            let got = lazy_list_offset(
                v.sizes,
                v.first_index,
                v.first_scroll_offset,
                v.spacing,
                v.padding_before,
                v.padding_after,
                v.viewport_len,
                v.can_scroll_back,
                v.can_scroll_forward,
            );
            assert_eq!(got, v.expected, "lazy vector {i}");
        }
    }

    #[test]
    fn align_and_clamp_defaults() {
        assert_eq!(resolve_align("", SNAP_NONE), Align::Start);
        assert_eq!(resolve_align("", SNAP_CENTER), Align::Center);
        assert_eq!(resolve_align("", SNAP_END), Align::End);
        assert_eq!(resolve_align("nearest", SNAP_CENTER), Align::Nearest);
        assert_eq!(resolve_align("bogus", SNAP_START), Align::Start);
        assert_eq!(clamp_index(-3, 4), Some(0));
        assert_eq!(clamp_index(9, 4), Some(3));
        assert_eq!(clamp_index(0, 0), None);
    }
}
