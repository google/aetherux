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

//! The solver ↔ host protocol: what a solve is asked to do ([`LayoutInput`])
//! and how the solver asks a host for an opaque child's content size
//! ([`LayoutHost`]). Shapes follow Taffy's `LayoutInput` / measure-function
//! model on purpose (README.md §2), so a later switch to Taffy keeps the host
//! side unchanged.

use crate::geometry::Size;
use crate::record::SolveError;

/// Space offered along one axis (CSS Sizing §2.1 "available space").
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AvailableSpace {
    /// A definite amount of space, in dp.
    Definite(f32),
    /// Size under a min-content constraint (Compose `minIntrinsic*`, SwiftUI
    /// proposal `0`).
    MinContent,
    /// Size under a max-content constraint (Compose `maxIntrinsic*` /
    /// unbounded constraints, SwiftUI proposal `nil` or `.infinity`).
    MaxContent,
}

impl AvailableSpace {
    pub fn definite(self) -> Option<f32> {
        match self {
            Self::Definite(v) => Some(v),
            _ => None,
        }
    }
}

/// Whether a solve produces child frames or only the container's size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunMode {
    /// Full layout: container size plus one [`crate::ChildFrame`] per child.
    PerformLayout,
    /// Size only (intrinsic queries, host `measure` callbacks). No frames are
    /// written.
    ComputeSize,
}

/// Whether a node's own size properties apply (Taffy's `SizingMode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizingMode {
    /// Normal sizing: `size`, `min_size`, `max_size` and `aspect_ratio` apply.
    InherentSize,
    /// Content only: the node's own `size`, `min_size`, `max_size` and
    /// `aspect_ratio` are ignored (padding and border still count). Used for
    /// the content size suggestion of a flex item's automatic minimum size
    /// (Flexbox §4.5), so a `width: 200px` item with no content can still
    /// shrink. Leaf hosts answer with their content size, ignoring
    /// author-specified size modifiers where they can.
    ContentSize,
}

/// One solve request, for a container (`solve_container`) or for an opaque
/// child ([`LayoutHost::measure`]). All sizes are border-box dp.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutInput {
    pub run_mode: RunMode,
    /// Axes whose final border-box size is already fixed (stretched cross
    /// size, resolved main size, Compose `min == max`). Wins over style.
    pub known_dimensions: Size<Option<f32>>,
    /// Space for the node's border box (margins already subtracted).
    pub available_space: Size<AvailableSpace>,
    /// The containing block's content-box size: the basis for the node's own
    /// percentage `width`/`height`/`min`/`max`/`inset` (and, width only, its
    /// percentage padding and margin, Flexbox §4.2). `None` = indefinite, so
    /// percentage sizes behave as `auto` and percentage padding/margin as 0.
    pub parent_size: Size<Option<f32>>,
    /// Host floor: the container's final size is raised to at least this
    /// (Compose `Constraints.min*`). `Size::ZERO` for measure callbacks and
    /// SwiftUI.
    pub min_size: Size<f32>,
    pub sizing_mode: SizingMode,
}

/// Wire value of `mode` in the FFI entry points (README.md §6).
pub const FFI_MODE_LAYOUT: i32 = 0;
/// Intrinsic min-content query.
pub const FFI_MODE_MIN_CONTENT: i32 = 1;
/// Intrinsic max-content query.
pub const FFI_MODE_MAX_CONTENT: i32 = 2;

impl LayoutInput {
    /// Decodes the scalar FFI arguments shared by the JNI and C entry points
    /// (README.md §6.1).
    ///
    /// - An axis with `min == max` (finite) is known.
    /// - Otherwise, in [`FFI_MODE_LAYOUT`], a finite `max` is [`AvailableSpace::Definite`] and
    ///   `+INF` is [`AvailableSpace::MaxContent`].
    /// - Otherwise, in the intrinsic modes, the axis is [`AvailableSpace::MinContent`] /
    ///   [`AvailableSpace::MaxContent`] and `max` is ignored (Compose passes only the cross-axis
    ///   argument).
    /// - `parent_*` is `NaN` for an indefinite percentage basis.
    pub fn from_ffi(
        min_w: f32,
        max_w: f32,
        min_h: f32,
        max_h: f32,
        mode: i32,
        parent_w: f32,
        parent_h: f32,
    ) -> Result<Self, SolveError> {
        let run_mode = match mode {
            FFI_MODE_LAYOUT => RunMode::PerformLayout,
            FFI_MODE_MIN_CONTENT | FFI_MODE_MAX_CONTENT => RunMode::ComputeSize,
            _ => return Err(SolveError::InvalidInput),
        };
        let axis = |min: f32, max: f32| -> Result<(Option<f32>, AvailableSpace), SolveError> {
            // `NaN` fails every comparison, so it is rejected here too.
            if !(min >= 0.0 && max >= min) || min.is_infinite() {
                return Err(SolveError::InvalidInput);
            }
            if max.is_finite() && min == max {
                return Ok((Some(max), AvailableSpace::Definite(max)));
            }
            let avail = match mode {
                FFI_MODE_MIN_CONTENT => AvailableSpace::MinContent,
                FFI_MODE_MAX_CONTENT => AvailableSpace::MaxContent,
                _ if max.is_finite() => AvailableSpace::Definite(max),
                _ => AvailableSpace::MaxContent,
            };
            Ok((None, avail))
        };
        let basis = |v: f32| -> Result<Option<f32>, SolveError> {
            if v.is_nan() {
                Ok(None)
            } else if v >= 0.0 && v.is_finite() {
                Ok(Some(v))
            } else {
                Err(SolveError::InvalidInput)
            }
        };
        let (known_w, avail_w) = axis(min_w, max_w)?;
        let (known_h, avail_h) = axis(min_h, max_h)?;
        Ok(Self {
            run_mode,
            known_dimensions: Size::new(known_w, known_h),
            available_space: Size::new(avail_w, avail_h),
            parent_size: Size::new(basis(parent_w)?, basis(parent_h)?),
            min_size: Size::new(min_w, min_h),
            sizing_mode: SizingMode::InherentSize,
        })
    }
}

/// Wire value of an [`AvailableSpace`] kind (`avail_*_kind`).
pub const AVAIL_DEFINITE: i32 = 0;
pub const AVAIL_MIN_CONTENT: i32 = 1;
pub const AVAIL_MAX_CONTENT: i32 = 2;
/// Wire value of a [`RunMode`] (`run_mode`).
pub const RUN_PERFORM_LAYOUT: i32 = 0;
pub const RUN_COMPUTE_SIZE: i32 = 1;
/// Wire value of a [`SizingMode`] (`sizing_mode`).
pub const SIZING_INHERENT: i32 = 0;
pub const SIZING_CONTENT: i32 = 1;

/// [`LayoutInput`] as scalars: the arguments of a host's solve entry point and
/// of its measure callbacks (README.md §6.1).
///
/// The encoding is lossless, so a host that answers a measure callback for a
/// child that is itself a solver container forwards the callback's arguments
/// into that child's solve unchanged (with `run_mode` =
/// [`RUN_COMPUTE_SIZE`]). [`LayoutInput::from_ffi`] stays the reference for
/// mapping Compose `Constraints` onto a `LayoutInput`.
///
/// - `known_*`, `parent_*`: `NaN` = `None`.
/// - `avail_*`: read only when `avail_*_kind` is [`AVAIL_DEFINITE`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WireInput {
    pub run_mode: i32,
    pub known_w: f32,
    pub known_h: f32,
    pub avail_w_kind: i32,
    pub avail_w: f32,
    pub avail_h_kind: i32,
    pub avail_h: f32,
    pub parent_w: f32,
    pub parent_h: f32,
    pub min_w: f32,
    pub min_h: f32,
    pub sizing_mode: i32,
}

impl LayoutInput {
    /// Decodes [`WireInput`]. `NaN`, negative or infinite lengths (other
    /// than the `NaN` = `None` slots) and unknown enum values are
    /// [`SolveError::InvalidInput`].
    pub fn from_wire(w: &WireInput) -> Result<Self, SolveError> {
        let length = |v: f32| -> Result<f32, SolveError> {
            if v.is_finite() && v >= 0.0 {
                Ok(v)
            } else {
                Err(SolveError::InvalidInput)
            }
        };
        let optional = |v: f32| -> Result<Option<f32>, SolveError> {
            if v.is_nan() {
                Ok(None)
            } else {
                length(v).map(Some)
            }
        };
        let avail = |kind: i32, v: f32| -> Result<AvailableSpace, SolveError> {
            match kind {
                AVAIL_DEFINITE => length(v).map(AvailableSpace::Definite),
                AVAIL_MIN_CONTENT => Ok(AvailableSpace::MinContent),
                AVAIL_MAX_CONTENT => Ok(AvailableSpace::MaxContent),
                _ => Err(SolveError::InvalidInput),
            }
        };
        Ok(Self {
            run_mode: match w.run_mode {
                RUN_PERFORM_LAYOUT => RunMode::PerformLayout,
                RUN_COMPUTE_SIZE => RunMode::ComputeSize,
                _ => return Err(SolveError::InvalidInput),
            },
            known_dimensions: Size::new(optional(w.known_w)?, optional(w.known_h)?),
            available_space: Size::new(
                avail(w.avail_w_kind, w.avail_w)?,
                avail(w.avail_h_kind, w.avail_h)?,
            ),
            parent_size: Size::new(optional(w.parent_w)?, optional(w.parent_h)?),
            min_size: Size::new(length(w.min_w)?, length(w.min_h)?),
            sizing_mode: match w.sizing_mode {
                SIZING_INHERENT => SizingMode::InherentSize,
                SIZING_CONTENT => SizingMode::ContentSize,
                _ => return Err(SolveError::InvalidInput),
            },
        })
    }

    /// Encodes `self` as [`WireInput`]; the inverse of [`Self::from_wire`].
    pub fn to_wire(&self) -> WireInput {
        let avail = |a: AvailableSpace| match a {
            AvailableSpace::Definite(v) => (AVAIL_DEFINITE, v),
            AvailableSpace::MinContent => (AVAIL_MIN_CONTENT, 0.0),
            AvailableSpace::MaxContent => (AVAIL_MAX_CONTENT, 0.0),
        };
        let (avail_w_kind, avail_w) = avail(self.available_space.width);
        let (avail_h_kind, avail_h) = avail(self.available_space.height);
        WireInput {
            run_mode: match self.run_mode {
                RunMode::PerformLayout => RUN_PERFORM_LAYOUT,
                RunMode::ComputeSize => RUN_COMPUTE_SIZE,
            },
            known_w: self.known_dimensions.width.unwrap_or(f32::NAN),
            known_h: self.known_dimensions.height.unwrap_or(f32::NAN),
            avail_w_kind,
            avail_w,
            avail_h_kind,
            avail_h,
            parent_w: self.parent_size.width.unwrap_or(f32::NAN),
            parent_h: self.parent_size.height.unwrap_or(f32::NAN),
            min_w: self.min_size.width,
            min_h: self.min_size.height,
            sizing_mode: match self.sizing_mode {
                SizingMode::InherentSize => SIZING_INHERENT,
                SizingMode::ContentSize => SIZING_CONTENT,
            },
        }
    }
}

/// Result of a solve.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutOutput {
    /// The container's border-box size, in dp.
    pub size: Size<f32>,
    /// The container's first baseline, in dp from its border-box top (CSS
    /// Align 3 §9.1), for a parent that aligns it with `baseline`: the first
    /// baseline-aligned item's, else the first in-flow item's (synthesized
    /// from its border-box bottom when the host has none). `None` when there
    /// is no in-flow child, and always in [`RunMode::ComputeSize`]; the parent
    /// then synthesizes it from the container's border-box bottom.
    pub first_baseline: Option<f32>,
}

/// Measures opaque children for the solver.
///
/// Contract (README.md §4):
/// - Answer from **intrinsics only**. On Compose, never call `Measurable.measure()` here: the host
///   measures each child exactly once, after the solve, with the solved frame (plan §4.4 rule 1).
/// - `input.run_mode` is always [`RunMode::ComputeSize`].
/// - Return the child's **border-box** size in dp. Axes in `input.known_dimensions` must be echoed
///   back unchanged.
/// - Results must be finite and `>= 0`. The solver treats anything else as 0 (and debug builds
///   assert).
/// - Implementations may re-enter the solver (a child that is itself a solver container answers by
///   calling `solve_container` with `input`). The solver holds no locks or global state across this
///   call.
/// - The solver never calls `measure` for [`crate::Display::None`] children or for children whose
///   size is fully determined by style (plan §4.4 rule 3), which includes every
///   `is_scroll_container` child.
pub trait LayoutHost {
    fn measure(&mut self, child: usize, input: &LayoutInput) -> Size<f32>;

    /// First baseline of `child` laid out at border-box `size`, in dp from
    /// its border-box top (Phase 2a, README.md §3.1 F8a). Asked only for
    /// in-flow items that participate in `baseline` alignment in a row
    /// container. Text leaves answer with the platform's first-line baseline
    /// (Compose `FirstBaseline`, SwiftUI `.firstTextBaseline`); a child that
    /// is itself a solver container answers with its `first_baseline`.
    /// `None` (the default) makes the solver synthesize the baseline from the
    /// border-box bottom edge.
    fn baseline(&mut self, child: usize, size: Size<f32>) -> Option<f32> {
        let _ = (child, size);
        None
    }

    /// Whether the host resolves the container's own first baseline itself
    /// (Phase 7d, README.md §6.2). Then the solver asks [`Self::baseline`]
    /// only for `baseline`-aligned items: it marks the item that defines the
    /// container's baseline with [`crate::record::FLAG_BASELINE_SOURCE`] and
    /// reports [`LayoutOutput::first_baseline`] only when that item's baseline
    /// is already known from alignment. A host that only learns baselines by
    /// measuring (Compose) avoids a second solve and keeps the solve cacheable.
    fn defers_first_baseline(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INF: f32 = f32::INFINITY;
    const NAN: f32 = f32::NAN;

    #[test]
    fn fixed_constraints_are_known() {
        let input = LayoutInput::from_ffi(360.0, 360.0, 200.0, 200.0, 0, NAN, NAN).unwrap();
        assert_eq!(input.run_mode, RunMode::PerformLayout);
        assert_eq!(input.known_dimensions, Size::new(Some(360.0), Some(200.0)));
        assert_eq!(
            input.available_space,
            Size::new(AvailableSpace::Definite(360.0), AvailableSpace::Definite(200.0))
        );
        assert_eq!(input.parent_size, Size::NONE);
    }

    #[test]
    fn loose_and_unbounded_layout_constraints() {
        let input = LayoutInput::from_ffi(0.0, 360.0, 10.0, INF, 0, 400.0, NAN).unwrap();
        assert_eq!(input.known_dimensions, Size::NONE);
        assert_eq!(
            input.available_space,
            Size::new(AvailableSpace::Definite(360.0), AvailableSpace::MaxContent)
        );
        assert_eq!(input.min_size, Size::new(0.0, 10.0));
        assert_eq!(input.parent_size, Size::new(Some(400.0), None));
    }

    #[test]
    fn intrinsic_modes_ignore_max_on_unknown_axes() {
        // Compose `minIntrinsicWidth(height = 120)`.
        let input = LayoutInput::from_ffi(0.0, INF, 120.0, 120.0, 1, NAN, NAN).unwrap();
        assert_eq!(input.run_mode, RunMode::ComputeSize);
        assert_eq!(input.known_dimensions, Size::new(None, Some(120.0)));
        assert_eq!(input.available_space.width, AvailableSpace::MinContent);

        let input = LayoutInput::from_ffi(0.0, 500.0, 0.0, INF, 2, NAN, NAN).unwrap();
        assert_eq!(
            input.available_space,
            Size::new(AvailableSpace::MaxContent, AvailableSpace::MaxContent)
        );
    }

    #[test]
    fn wire_input_round_trips() {
        let inputs = [
            LayoutInput::from_ffi(360.0, 360.0, 0.0, INF, 0, 400.0, NAN).unwrap(),
            LayoutInput::from_ffi(0.0, INF, 50.0, 50.0, 1, NAN, 80.0).unwrap(),
            LayoutInput {
                run_mode: RunMode::ComputeSize,
                known_dimensions: Size::new(None, Some(12.5)),
                available_space: Size::new(
                    AvailableSpace::Definite(300.0),
                    AvailableSpace::MaxContent,
                ),
                parent_size: Size::new(Some(320.0), None),
                min_size: Size::new(4.0, 0.0),
                sizing_mode: SizingMode::ContentSize,
            },
        ];
        for input in inputs {
            assert_eq!(LayoutInput::from_wire(&input.to_wire()), Ok(input));
        }
    }

    #[test]
    fn wire_input_rejects_malformed_values() {
        let ok = LayoutInput::from_ffi(0.0, 100.0, 0.0, 100.0, 0, NAN, NAN).unwrap().to_wire();
        let bad = [
            WireInput { run_mode: 2, ..ok },
            WireInput { known_w: -1.0, ..ok },
            WireInput { known_h: INF, ..ok },
            WireInput { avail_w_kind: 3, ..ok },
            WireInput { avail_w_kind: AVAIL_DEFINITE, avail_w: NAN, ..ok },
            WireInput { parent_h: -0.5, ..ok },
            WireInput { min_w: NAN, ..ok },
            WireInput { sizing_mode: 2, ..ok },
        ];
        for w in bad {
            assert_eq!(LayoutInput::from_wire(&w), Err(SolveError::InvalidInput), "{w:?}");
        }
        // A non-definite axis ignores its value.
        let w = WireInput { avail_h_kind: AVAIL_MAX_CONTENT, avail_h: NAN, ..ok };
        assert_eq!(
            LayoutInput::from_wire(&w).unwrap().available_space.height,
            AvailableSpace::MaxContent
        );
    }

    #[test]
    fn rejects_malformed_arguments() {
        for (min_w, max_w, mode, parent_w) in [
            (NAN, 10.0, 0, NAN),
            (0.0, NAN, 0, NAN),
            (-1.0, 10.0, 0, NAN),
            (20.0, 10.0, 0, NAN),
            (INF, INF, 0, NAN),
            (0.0, 10.0, 3, NAN),
            (0.0, 10.0, -1, NAN),
            (0.0, 10.0, 0, -5.0),
            (0.0, 10.0, 0, INF),
        ] {
            assert_eq!(
                LayoutInput::from_ffi(min_w, max_w, 0.0, 0.0, mode, parent_w, NAN),
                Err(SolveError::InvalidInput),
                "min_w={min_w} max_w={max_w} mode={mode} parent_w={parent_w}"
            );
        }
    }
}
