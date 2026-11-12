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

//! Unit tests for the flex and overlay modes against opaque leaves. The
//! cross-platform corpus test (`tests/corpus_test.rs`) covers whole trees.

use crate::host::FFI_MODE_LAYOUT;
use crate::*;

/// Leaves with a fixed intrinsic size and optional baseline.
struct Leaves {
    intrinsic: Vec<Size<f32>>,
    baselines: Vec<Option<f32>>,
}

impl LayoutHost for Leaves {
    fn measure(&mut self, child: usize, input: &LayoutInput) -> Size<f32> {
        let s = self.intrinsic[child];
        Size::new(
            input.known_dimensions.width.unwrap_or(s.width),
            input.known_dimensions.height.unwrap_or(s.height),
        )
    }

    fn baseline(&mut self, child: usize, _: Size<f32>) -> Option<f32> {
        self.baselines.get(child).copied().flatten()
    }
}

fn host(n: usize) -> Leaves {
    Leaves { intrinsic: vec![Size::new(0.0, 0.0); n], baselines: vec![None; n] }
}

fn fixed(w: f32, h: f32) -> ComputedLayout {
    ComputedLayout {
        display: Display::Leaf,
        size: Size::new(Dimension::Length(w), Dimension::Length(h)),
        ..Default::default()
    }
}

fn exact(w: f32, h: f32) -> LayoutInput {
    LayoutInput::from_ffi(w, w, h, h, FFI_MODE_LAYOUT, f32::NAN, f32::NAN).unwrap()
}

fn layout(
    c: &ComputedLayout,
    children: &[ComputedLayout],
    input: &LayoutInput,
    h: &mut Leaves,
) -> (LayoutOutput, Vec<(f32, f32, f32, f32)>) {
    let mut out = vec![ChildFrame::default(); children.len()];
    let result = solve_container(c, children, input, h, &mut out).unwrap();
    (result, out.iter().map(|f| (f.x, f.y, f.width, f.height)).collect())
}

fn row() -> ComputedLayout {
    ComputedLayout::default()
}

fn column() -> ComputedLayout {
    ComputedLayout { flex_direction: FlexAxis::Column, ..Default::default() }
}

#[test]
fn row_places_items_from_main_start_and_stretches_cross() {
    let kids = [
        ComputedLayout {
            size: Size::new(Dimension::Length(10.0), Dimension::Auto),
            ..fixed(0.0, 0.0)
        },
        fixed(20.0, 5.0),
    ];
    let (_, f) = layout(&row(), &kids, &exact(100.0, 50.0), &mut host(2));
    assert_eq!(f, vec![(0.0, 0.0, 10.0, 50.0), (10.0, 0.0, 20.0, 5.0)]);
}

#[test]
fn reverse_rtl_and_wrap_reverse_flip_edges() {
    let kids = [fixed(10.0, 10.0), fixed(20.0, 10.0)];
    let rr = ComputedLayout { flex_reverse: true, ..row() };
    let (_, f) = layout(&rr, &kids, &exact(100.0, 50.0), &mut host(2));
    assert_eq!((f[0].0, f[1].0), (90.0, 70.0));

    let rtl = ComputedLayout { direction: TextDirection::Rtl, ..row() };
    let (_, f) = layout(&rtl, &kids, &exact(100.0, 50.0), &mut host(2));
    assert_eq!((f[0].0, f[1].0), (90.0, 70.0));

    // RTL and row-reverse cancel out.
    let rtl_rr = ComputedLayout { flex_reverse: true, ..rtl.clone() };
    let (_, f) = layout(&rtl_rr, &kids, &exact(100.0, 50.0), &mut host(2));
    assert_eq!((f[0].0, f[1].0), (0.0, 10.0));

    let cr = ComputedLayout { flex_reverse: true, ..column() };
    let (_, f) = layout(&cr, &kids, &exact(100.0, 50.0), &mut host(2));
    assert_eq!((f[0].1, f[1].1), (40.0, 30.0));
    // RTL flips a column's cross axis: `stretch` fills, `flex-start` is right.
    let cr_rtl = ComputedLayout {
        direction: TextDirection::Rtl,
        align_items: Some(AlignItems::FlexStart),
        ..cr
    };
    let (_, f) = layout(&cr_rtl, &kids, &exact(100.0, 50.0), &mut host(2));
    assert_eq!((f[0].0, f[1].0), (90.0, 80.0));

    // Two lines of 60 in a 100-wide box: wrap-reverse stacks from the bottom.
    let wr = ComputedLayout {
        flex_wrap: true,
        flex_wrap_reverse: true,
        align_items: Some(AlignItems::FlexStart),
        ..row()
    };
    let kids = [fixed(60.0, 10.0), fixed(60.0, 20.0)];
    let input = LayoutInput { known_dimensions: Size::new(Some(100.0), None), ..exact(100.0, 0.0) };
    let (out, f) = layout(&wr, &kids, &input, &mut host(2));
    assert_eq!(out.size, Size::new(100.0, 30.0));
    assert_eq!(f, vec![(0.0, 20.0, 60.0, 10.0), (0.0, 0.0, 60.0, 20.0)]);
}

#[test]
fn grow_shrink_and_justify() {
    let grow = |g: f32| ComputedLayout { flex_grow: g, ..fixed(0.0, 10.0) };
    let kids = [
        ComputedLayout { size: Size::new(Dimension::Auto, Dimension::Length(10.0)), ..grow(1.0) },
        grow(2.0),
    ];
    let kids = [kids[0].clone(), ComputedLayout { size: kids[0].size, ..kids[1].clone() }];
    let (_, f) = layout(&row(), &kids, &exact(300.0, 10.0), &mut host(2));
    assert_eq!((f[0].2, f[1].0, f[1].2), (100.0, 100.0, 200.0));

    // 2 × 80 in 100: equal shrink weights → 50 each.
    let kids = [fixed(80.0, 10.0), fixed(80.0, 10.0)];
    let (_, f) = layout(&row(), &kids, &exact(100.0, 10.0), &mut host(2));
    assert_eq!((f[0].2, f[1].0), (50.0, 50.0));

    let kids = [fixed(10.0, 10.0), fixed(10.0, 10.0), fixed(10.0, 10.0)];
    let c = ComputedLayout { justify_content: Some(JustifyContent::SpaceBetween), ..row() };
    let (_, f) = layout(&c, &kids, &exact(100.0, 10.0), &mut host(3));
    assert_eq!((f[1].0, f[2].0), (45.0, 90.0));
    let c = ComputedLayout { justify_content: Some(JustifyContent::SpaceEvenly), ..row() };
    let (_, f) = layout(&c, &kids, &exact(70.0, 10.0), &mut host(3));
    assert_eq!((f[0].0, f[1].0, f[2].0), (10.0, 30.0, 50.0));
}

#[test]
fn baseline_aligns_first_baselines_and_reports_container_baseline() {
    let c = ComputedLayout { align_items: Some(AlignItems::Baseline), ..row() };
    let kids = [fixed(30.0, 20.0), fixed(60.0, 40.0)];
    let mut h = host(2);
    h.baselines = vec![Some(15.0), Some(30.0)];
    let (out, f) = layout(&c, &kids, &exact(200.0, 100.0), &mut h);
    assert_eq!((f[0].1, f[1].1), (15.0, 0.0));
    assert_eq!(out.first_baseline, Some(30.0));

    // Without host baselines, baselines are synthesized from the bottom edge.
    let (_, f) = layout(&c, &kids, &exact(200.0, 100.0), &mut host(2));
    assert_eq!((f[0].1, f[1].1), (20.0, 0.0));
}

/// [`Leaves`] that defer the container baseline and count baseline queries.
struct Deferring {
    leaves: Leaves,
    asked: Vec<usize>,
}

impl LayoutHost for Deferring {
    fn measure(&mut self, child: usize, input: &LayoutInput) -> Size<f32> {
        self.leaves.measure(child, input)
    }

    fn baseline(&mut self, child: usize, size: Size<f32>) -> Option<f32> {
        self.asked.push(child);
        self.leaves.baseline(child, size)
    }

    fn defers_first_baseline(&self) -> bool {
        true
    }
}

#[test]
fn deferring_host_gets_baseline_source_flag_instead_of_a_query() {
    use crate::record::FLAG_BASELINE_SOURCE;
    let solve = |c: &ComputedLayout, kids: &[ComputedLayout], h: &mut Deferring| {
        let mut out = vec![ChildFrame::default(); kids.len()];
        let result = solve_container(c, kids, &exact(200.0, 100.0), h, &mut out).unwrap();
        (result.first_baseline, out.iter().map(|f| f.flags).collect::<Vec<_>>())
    };
    let deferring = |baselines: Vec<Option<f32>>| Deferring {
        leaves: Leaves { intrinsic: vec![Size::new(0.0, 0.0); 2], baselines },
        asked: Vec::new(),
    };
    let kids = [fixed(30.0, 20.0), fixed(60.0, 40.0)];

    // No baseline alignment: nothing is asked, the first item is the source.
    for c in [column(), row(), ComputedLayout { display: Display::Overlay, ..row() }] {
        let mut h = deferring(vec![Some(15.0), Some(30.0)]);
        let (first, flags) = solve(&c, &kids, &mut h);
        assert!(h.asked.is_empty(), "{:?} asked {:?}", c.display, h.asked);
        assert_eq!(first, None);
        assert_eq!(flags, vec![FLAG_BASELINE_SOURCE, 0]);
    }

    // Baseline alignment still asks the aligned items, and the known source
    // baseline is reported as well as flagged.
    let c = ComputedLayout { align_items: Some(AlignItems::Baseline), ..row() };
    let mut h = deferring(vec![Some(15.0), Some(30.0)]);
    let (first, flags) = solve(&c, &kids, &mut h);
    assert_eq!(h.asked, vec![0, 1]);
    assert_eq!(first, Some(30.0));
    assert_eq!(flags, vec![FLAG_BASELINE_SOURCE, 0]);
}

#[test]
fn content_sized_container_measures_leaves() {
    let leaf = ComputedLayout { display: Display::Leaf, ..Default::default() };
    let mut h = host(2);
    h.intrinsic = vec![Size::new(50.0, 20.0), Size::new(30.0, 40.0)];
    let input = LayoutInput {
        run_mode: RunMode::ComputeSize,
        known_dimensions: Size::NONE,
        available_space: Size::new(AvailableSpace::MaxContent, AvailableSpace::MaxContent),
        ..exact(0.0, 0.0)
    };
    let mut none = [];
    let out = solve_container(&row(), &[leaf.clone(), leaf.clone()], &input, &mut h, &mut none);
    assert_eq!(out.unwrap().size, Size::new(80.0, 40.0));
    let out = solve_container(&column(), &[leaf.clone(), leaf], &input, &mut h, &mut none);
    assert_eq!(out.unwrap().size, Size::new(50.0, 60.0));
}

#[test]
fn absolute_children_use_insets_or_static_position() {
    let c = ComputedLayout {
        justify_content: Some(JustifyContent::Center),
        align_items: Some(AlignItems::FlexEnd),
        padding: Rect::all(LengthPercentage::Length(5.0)),
        ..row()
    };
    let abs = |inset: Rect<LengthPercentageAuto>| ComputedLayout {
        position: Position::Absolute,
        inset,
        ..fixed(10.0, 10.0)
    };
    let kids = [
        abs(Rect::all(LengthPercentageAuto::Auto)),
        abs(Rect {
            right: LengthPercentageAuto::Length(0.0),
            ..Rect::all(LengthPercentageAuto::Auto)
        }),
        ComputedLayout { display: Display::None, ..fixed(10.0, 10.0) },
    ];
    let mut out = vec![ChildFrame::default(); 3];
    solve_container(&c, &kids, &exact(100.0, 50.0), &mut host(3), &mut out).unwrap();
    assert_eq!((out[0].x, out[0].y, out[0].flags), (45.0, 35.0, record::FLAG_OUT_OF_FLOW));
    // Insets are against the padding box; `bottom: auto` keeps the static y.
    assert_eq!((out[1].x, out[1].y), (90.0, 35.0));
    assert_eq!(out[2], ChildFrame::EXCLUDED);
}

#[test]
fn overlay_stretches_and_self_aligns_in_the_cell() {
    let c = ComputedLayout {
        display: Display::Overlay,
        padding: Rect::all(LengthPercentage::Length(10.0)),
        ..Default::default()
    };
    let auto = ComputedLayout { display: Display::Leaf, ..Default::default() };
    let centered = ComputedLayout {
        justify_self: Some(AlignItems::Center),
        align_self: Some(AlignItems::Center),
        ..fixed(20.0, 10.0)
    };
    let end = ComputedLayout {
        justify_self: Some(AlignItems::FlexEnd),
        align_self: Some(AlignItems::FlexEnd),
        ..fixed(20.0, 10.0)
    };
    let kids = [auto, centered, end];
    let (out, f) = layout(&c, &kids, &exact(120.0, 70.0), &mut host(3));
    assert_eq!(out.size, Size::new(120.0, 70.0));
    assert_eq!(f[0], (10.0, 10.0, 100.0, 50.0));
    assert_eq!(f[1], (50.0, 30.0, 20.0, 10.0));
    assert_eq!(f[2], (90.0, 50.0, 20.0, 10.0));

    // RTL: inline-start is the right edge.
    let rtl = ComputedLayout {
        direction: TextDirection::Rtl,
        justify_items: Some(AlignItems::FlexStart),
        ..c.clone()
    };
    let (_, f) = layout(&rtl, &[fixed(20.0, 10.0)], &exact(120.0, 70.0), &mut host(1));
    assert_eq!(f[0].0, 90.0);
}

#[test]
fn overlay_content_size_is_the_largest_item() {
    let c = ComputedLayout { display: Display::Overlay, ..Default::default() };
    let leaf = ComputedLayout { display: Display::Leaf, ..Default::default() };
    let mut h = host(2);
    h.intrinsic = vec![Size::new(50.0, 20.0), Size::new(30.0, 40.0)];
    let mut input = LayoutInput {
        known_dimensions: Size::NONE,
        available_space: Size::new(AvailableSpace::MaxContent, AvailableSpace::MaxContent),
        ..exact(0.0, 0.0)
    };
    let (out, f) = layout(&c, &[leaf.clone(), leaf.clone()], &input, &mut h);
    assert_eq!(out.size, Size::new(50.0, 40.0));
    // Both stretch to the cell.
    assert_eq!(f, vec![(0.0, 0.0, 50.0, 40.0), (0.0, 0.0, 50.0, 40.0)]);
    // `minmax(0, 1fr)`: the min-content width is 0.
    input.available_space.width = AvailableSpace::MinContent;
    let (out, _) = layout(&c, &[leaf.clone(), leaf], &input, &mut h);
    assert_eq!(out.size.width, 0.0);
}

#[test]
fn content_box_sizes_measure_the_content_box() {
    // width 50 + padding 10/10 + border 2/2 = a 74-wide border box; min/max likewise.
    let content = |w: f32| ComputedLayout {
        box_sizing: BoxSizing::ContentBox,
        padding: Rect::all(LengthPercentage::Length(10.0)),
        border: Rect::all(2.0),
        ..fixed(w, 20.0)
    };
    let (_, f) = layout(&row(), &[content(50.0)], &exact(200.0, 100.0), &mut host(1));
    assert_eq!((f[0].2, f[0].3), (74.0, 44.0));

    let capped = ComputedLayout {
        max_size: Size::new(Dimension::Length(30.0), Dimension::Auto),
        ..content(50.0)
    };
    let (_, f) = layout(&row(), &[capped], &exact(200.0, 100.0), &mut host(1));
    assert_eq!(f[0].2, 54.0);

    // The same declarations under border-box: the padding fits inside.
    let border = ComputedLayout { box_sizing: BoxSizing::BorderBox, ..content(50.0) };
    let (_, f) = layout(&row(), &[border], &exact(200.0, 100.0), &mut host(1));
    assert_eq!((f[0].2, f[0].3), (50.0, 24.0));
}

#[test]
fn content_box_aspect_ratio_is_of_the_content_box() {
    // Content 40 wide at 2:1 is 20 tall; padding 5 all round adds 10 to each axis.
    let item = ComputedLayout {
        display: Display::Leaf,
        box_sizing: BoxSizing::ContentBox,
        size: Size::new(Dimension::Length(40.0), Dimension::Auto),
        aspect_ratio: Some(2.0),
        padding: Rect::all(LengthPercentage::Length(5.0)),
        align_self: Some(AlignSelf::FlexStart),
        ..Default::default()
    };
    let (_, f) = layout(&row(), &[item], &exact(200.0, 100.0), &mut host(1));
    assert_eq!((f[0].2, f[0].3), (50.0, 30.0));
}
