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

//! Aether's shared structural layout solver: CSS flexbox plus a 1×1 overlay,
//! one container at a time, with opaque host-measured children.
//!
//! See `README.md` next to this crate for the spec mapping, the frozen API
//! and FFI record layout, and what is deliberately out of scope.
//!
//! Hosts are not wired to the solver yet (Phase 3); until then every host
//! keeps its legacy native layout.

mod common;
mod flex;
mod overlay;

pub mod geometry;
pub mod host;
pub mod record;
pub mod style;

pub use geometry::{Point, Rect, Size};
pub use host::{
    AvailableSpace, LayoutHost, LayoutInput, LayoutOutput, RunMode, SizingMode, WireInput,
};
pub use record::{ChildFrame, SolveError};
pub use style::{
    AlignContent, AlignItems, AlignSelf, BoxSizing, ComputedLayout, Dimension, Display, FlexAxis,
    JustifyContent, LengthPercentage, LengthPercentageAuto, Overflow, Position, TextDirection,
};

/// Lays out the direct children of one solver-owned container.
///
/// - `container` must have [`Display::Flex`] or [`Display::Overlay`].
/// - `children` are the container's children in tree order, **including** `display: none` and
///   out-of-flow ones, so `out[i]` always belongs to tree child `i` (README.md §6.2).
/// - In [`RunMode::PerformLayout`], `out[..children.len()]` receives one frame per child. In
///   [`RunMode::ComputeSize`], `out` is not touched and may be empty.
/// - `host` answers content-size queries for children whose size style alone does not determine. It
///   may re-enter `solve_container`.
pub fn solve_container<H: LayoutHost + ?Sized>(
    container: &ComputedLayout,
    children: &[ComputedLayout],
    input: &LayoutInput,
    host: &mut H,
    out: &mut [ChildFrame],
) -> Result<LayoutOutput, SolveError> {
    validate(container, children, input, out)?;
    let mut m = common::Measurer::new(host);
    Ok(match container.display {
        Display::Overlay => overlay::solve(container, children, input, &mut m, out),
        _ => flex::solve(container, children, input, &mut m, out),
    })
}

/// Border-box size of a leaf with style `leaf` for the size query `input`, applying the same
/// box rules as a solved container (F1/F10): `known_dimensions` or a definite `size`, padding
/// and border, and `min-*` / `max-*`. `content` answers for the content box: it gets the
/// content-box query and returns the content size. Height is asked at the final content width,
/// so a `max-width` that narrows the box also rewraps its content.
///
/// For hosts whose leaves measure only their content (for example text shaped in its content
/// box), as [`LayoutHost::measure`] must return the border box.
pub fn measure_leaf(
    leaf: &ComputedLayout,
    input: &LayoutInput,
    mut content: impl FnMut(&LayoutInput) -> Size<f32>,
) -> Size<f32> {
    let b = common::ContainerBox::new(leaf, input);
    let query = |known: Size<Option<f32>>, avail: Size<AvailableSpace>| LayoutInput {
        run_mode: RunMode::ComputeSize,
        known_dimensions: known,
        available_space: avail,
        min_size: Size::ZERO,
        ..*input
    };
    let width = match b.outer.width {
        Some(w) => w,
        None => {
            let q = query(Size::new(None, b.inner.height), b.inner_avail);
            b.outer_width(content(&q).width)
        }
    };
    let height = match b.outer.height {
        Some(h) => h,
        None => {
            let inner_w = (width - b.pb.horizontal()).max(0.0);
            let avail = Size::new(AvailableSpace::Definite(inner_w), b.inner_avail.height);
            b.outer_height(content(&query(Size::new(Some(inner_w), None), avail)).height)
        }
    };
    Size::new(width, height)
}

fn validate(
    container: &ComputedLayout,
    children: &[ComputedLayout],
    input: &LayoutInput,
    out: &[ChildFrame],
) -> Result<(), SolveError> {
    if !matches!(container.display, Display::Flex | Display::Overlay) {
        return Err(SolveError::InvalidInput);
    }
    let finite_non_negative = |v: f32| v.is_finite() && v >= 0.0;
    let known = [input.known_dimensions.width, input.known_dimensions.height];
    let parent = [input.parent_size.width, input.parent_size.height];
    let avail = [input.available_space.width, input.available_space.height];
    if known.iter().chain(parent.iter()).flatten().any(|&v| !finite_non_negative(v))
        || avail.iter().filter_map(|a| a.definite()).any(|v| !finite_non_negative(v))
        || !finite_non_negative(input.min_size.width)
        || !finite_non_negative(input.min_size.height)
    {
        return Err(SolveError::InvalidInput);
    }
    if input.run_mode == RunMode::PerformLayout && out.len() < children.len() {
        return Err(SolveError::BufferTooSmall { required: record::required_len(children.len()) });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct PanicHost;
    impl LayoutHost for PanicHost {
        fn measure(&mut self, _: usize, _: &LayoutInput) -> Size<f32> {
            panic!("fixed-size children must not be measured");
        }
    }

    fn layout_input(w: f32, h: f32) -> LayoutInput {
        LayoutInput::from_ffi(w, w, h, h, host::FFI_MODE_LAYOUT, f32::NAN, f32::NAN).unwrap()
    }

    #[test]
    fn computed_layout_default_is_css_initial_values() {
        let s = ComputedLayout::default();
        assert_eq!(s.flex_shrink, 1.0);
        assert_eq!(s.flex_grow, 0.0);
        assert_eq!(s.size, Size::new(Dimension::Auto, Dimension::Auto));
        assert_eq!(s.inset, Rect::all(LengthPercentageAuto::Auto));
        assert_eq!(s.margin, Rect::all(LengthPercentageAuto::Length(0.0)));
        assert_eq!(s.flex_direction, FlexAxis::Row);
        assert_eq!((s.justify_content, s.align_items, s.align_self), (None, None, None));
        assert!(s.is_in_flow());
        assert!(!s.is_positioned());
    }

    #[test]
    fn in_flow_excludes_hidden_and_out_of_flow() {
        let hidden = ComputedLayout { display: Display::None, ..Default::default() };
        let abs = ComputedLayout { position: Position::Absolute, ..Default::default() };
        let fixed = ComputedLayout { position: Position::Fixed, ..Default::default() };
        let rel = ComputedLayout { position: Position::Relative, ..Default::default() };
        assert!(!hidden.is_in_flow() && !abs.is_in_flow() && !fixed.is_in_flow());
        assert!(rel.is_in_flow() && rel.is_positioned());
    }

    fn fixed(w: f32, h: f32) -> ComputedLayout {
        ComputedLayout {
            display: Display::Leaf,
            size: Size::new(Dimension::Length(w), Dimension::Length(h)),
            ..Default::default()
        }
    }

    #[test]
    fn fixed_size_children_never_measure() {
        let container = ComputedLayout::default();
        let children = vec![fixed(10.0, 20.0); 2];
        let mut out = [ChildFrame::default(); 2];
        let result = solve_container(
            &container,
            &children,
            &layout_input(360.0, 200.0),
            &mut PanicHost,
            &mut out,
        );
        assert_eq!(result.unwrap().size, Size::new(360.0, 200.0));
        assert_eq!((out[1].x, out[1].y, out[1].width, out[1].height), (10.0, 0.0, 10.0, 20.0));
    }

    #[test]
    fn rejects_leaf_or_hidden_containers() {
        for display in [Display::Leaf, Display::None] {
            let container = ComputedLayout { display, ..Default::default() };
            let result =
                solve_container(&container, &[], &layout_input(1.0, 1.0), &mut PanicHost, &mut []);
            assert_eq!(result, Err(SolveError::InvalidInput));
        }
    }

    #[test]
    fn rejects_non_finite_hand_built_input() {
        let mut input = layout_input(10.0, 10.0);
        input.available_space.width = AvailableSpace::Definite(f32::NAN);
        let result =
            solve_container(&ComputedLayout::default(), &[], &input, &mut PanicHost, &mut []);
        assert_eq!(result, Err(SolveError::InvalidInput));
    }

    #[test]
    fn short_frame_slice_is_buffer_too_small_only_when_laying_out() {
        let container = ComputedLayout::default();
        let children = vec![fixed(1.0, 1.0); 3];
        let result = solve_container(
            &container,
            &children,
            &layout_input(10.0, 10.0),
            &mut PanicHost,
            &mut [],
        );
        assert_eq!(result, Err(SolveError::BufferTooSmall { required: record::required_len(3) }));

        let size_only = LayoutInput { run_mode: RunMode::ComputeSize, ..layout_input(10.0, 10.0) };
        let result = solve_container(&container, &children, &size_only, &mut PanicHost, &mut []);
        assert_eq!(result.unwrap().size, Size::new(10.0, 10.0));
    }

    #[test]
    fn flex_basis_and_align_content_distribute_lines() {
        let container = ComputedLayout {
            flex_direction: FlexAxis::Row,
            flex_wrap: true,
            align_content: Some(AlignContent::SpaceBetween),
            gap: Size::new(LengthPercentage::Length(10.0), LengthPercentage::Length(8.0)),
            ..Default::default()
        };
        let item = ComputedLayout {
            display: Display::Leaf,
            flex_basis: Dimension::Length(40.0),
            size: Size::new(Dimension::Length(20.0), Dimension::Length(20.0)),
            ..Default::default()
        };
        let children = vec![item; 4];
        let mut out = [ChildFrame::default(); 4];
        let result = solve_container(
            &container,
            &children,
            &layout_input(100.0, 100.0),
            &mut PanicHost,
            &mut out,
        )
        .unwrap();
        assert_eq!(result.size, Size::new(100.0, 100.0));
        // Line 1: two items of width 40 with column_gap 10 -> x = 0, 50, y = 0.
        assert_eq!((out[0].x, out[0].y, out[0].width, out[0].height), (0.0, 0.0, 40.0, 20.0));
        assert_eq!((out[1].x, out[1].y, out[1].width, out[1].height), (50.0, 0.0, 40.0, 20.0));
        // Line 2: align-content: space-between places the second 20px line at y = 80.
        assert_eq!((out[2].x, out[2].y, out[2].width, out[2].height), (0.0, 80.0, 40.0, 20.0));
        assert_eq!((out[3].x, out[3].y, out[3].width, out[3].height), (50.0, 80.0, 40.0, 20.0));
    }
}

#[cfg(test)]
mod solver_tests;
