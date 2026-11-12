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

//! Solver output: [`ChildFrame`], the flat `f32` record layout shared by the
//! JNI and C entry points, and the error codes (README.md §6.2).
//!
//! Buffer layout, in `f32` slots, native byte order (Android: a direct
//! `ByteBuffer` with `order(ByteOrder.nativeOrder())`):
//!
//! ```text
//! [0] container_w   [1] container_h   [2] revision_lo   [3] revision_hi
//! [4] content_w     [5] content_h     [6] first_baseline
//! then, per child in record order (including excluded children):
//! [x, y, w, h, flags]
//! ```
//!
//! - `revision_lo`/`revision_hi` are the low/high `u32` halves of the tree revision, **bit-cast**
//!   into the slot. Hosts read them as integers (`ByteBuffer.getInt(8)`), never as floats.
//! - `content_w`/`content_h` are the container's content box (border box minus padding and
//!   border): the percentage basis (`parent_w`/`parent_h`) the host passes to each child's own
//!   solve.
//! - `first_baseline` is [`crate::LayoutOutput::first_baseline`], `NaN` for none. A host answers a
//!   parent's baseline query for this container with it.
//! - `flags` is a small non-negative integer stored as an exact `f32` value (`0.0`, `1.0`, `2.0`,
//!   …); read it with `toInt()`.
//! - `x`/`y` are physical, relative to the container's **border-box** origin. The host must not
//!   also apply the container's own padding or border as a layout modifier (the solver consumed
//!   them).
//! - In [`crate::RunMode::ComputeSize`] only the header is written.

use crate::geometry::Size;

/// Child is `display: none`: zero frame, the host skips placement.
pub const FLAG_EXCLUDED: u32 = 1 << 0;
/// Child is `position: absolute | fixed`, placed by `inset` (F11).
pub const FLAG_OUT_OF_FLOW: u32 = 1 << 1;
/// Child's first baseline is the container's (Flexbox §8.5, Grid §9.3). Set
/// only for a host that defers the container baseline
/// ([`crate::LayoutHost::defers_first_baseline`]): the container's baseline is
/// this child's `y` plus its first baseline, or plus its height when it has
/// none.
pub const FLAG_BASELINE_SOURCE: u32 = 1 << 2;
/// Mask of the bits defined today. Higher bits are reserved and written as 0
/// (one is earmarked for README.md open question Q1).
pub const FLAGS_DEFINED: u32 = FLAG_EXCLUDED | FLAG_OUT_OF_FLOW | FLAG_BASELINE_SOURCE;

/// `f32` slots before the first child record.
pub const HEADER_LEN: usize = 7;
/// `f32` slots per child record.
pub const RECORD_LEN: usize = 5;

/// The solved border box of one child.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ChildFrame {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// `FLAG_*` bits.
    pub flags: u32,
}

impl ChildFrame {
    pub const EXCLUDED: Self =
        Self { x: 0.0, y: 0.0, width: 0.0, height: 0.0, flags: FLAG_EXCLUDED };
}

/// Why a solve produced no layout. Hosts fall back to the legacy native
/// layout for that container and frame on any error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SolveError {
    /// The `NodeHandle` generation no longer matches the tree (adapter-level).
    StaleHandle,
    /// The output buffer is smaller than [`required_len`]. Hosts grow the
    /// buffer to at least this many `f32` slots and retry.
    BufferTooSmall { required: usize },
    /// Malformed arguments (NaN or negative constraints, unknown mode, a
    /// container whose `display` is not `Flex`/`Overlay`).
    InvalidInput,
    /// A valid input the solver does not handle; the host uses the legacy
    /// path. Reserved: the flex and overlay modes handle every valid input
    /// today, but a host must keep the fallback for future limits.
    Unsupported,
}

/// Negative FFI return codes. `>= 0` is the number of child records written.
pub const ERR_STALE_HANDLE: i32 = -1;
pub const ERR_BUFFER_TOO_SMALL: i32 = -2;
pub const ERR_INVALID_INPUT: i32 = -3;
pub const ERR_UNSUPPORTED: i32 = -4;
/// The host's measure callback failed (a JVM exception, or a C callback that
/// returned non-zero). Produced by the core's FFI entry points, never by
/// [`crate::solve_container`]. On Android the exception stays pending and is
/// rethrown when the native call returns.
pub const ERR_HOST_FAILURE: i32 = -5;

impl SolveError {
    pub const fn code(self) -> i32 {
        match self {
            Self::StaleHandle => ERR_STALE_HANDLE,
            Self::BufferTooSmall { .. } => ERR_BUFFER_TOO_SMALL,
            Self::InvalidInput => ERR_INVALID_INPUT,
            Self::Unsupported => ERR_UNSUPPORTED,
        }
    }
}

/// `f32` slots needed for `child_count` records.
pub const fn required_len(child_count: usize) -> usize {
    HEADER_LEN + child_count * RECORD_LEN
}

/// Decoded header of an output buffer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OutputHeader {
    /// The container's border-box size.
    pub size: Size<f32>,
    pub revision: u64,
    /// The container's content box: the percentage basis for its children's
    /// own solves.
    pub content_size: Size<f32>,
    pub first_baseline: Option<f32>,
}

/// Writes the header and, when `frames` is non-empty, one record per frame.
/// Returns the number of records written (the FFI return value).
pub fn write_output(
    out: &mut [f32],
    header: &OutputHeader,
    frames: &[ChildFrame],
) -> Result<i32, SolveError> {
    let required = required_len(frames.len());
    if out.len() < required {
        return Err(SolveError::BufferTooSmall { required });
    }
    let count = i32::try_from(frames.len()).map_err(|_| SolveError::InvalidInput)?;
    out[0] = header.size.width;
    out[1] = header.size.height;
    out[2] = f32::from_bits(header.revision as u32);
    out[3] = f32::from_bits((header.revision >> 32) as u32);
    out[4] = header.content_size.width;
    out[5] = header.content_size.height;
    out[6] = header.first_baseline.unwrap_or(f32::NAN);
    for (frame, slot) in frames.iter().zip(out[HEADER_LEN..required].chunks_exact_mut(RECORD_LEN)) {
        slot[0] = frame.x;
        slot[1] = frame.y;
        slot[2] = frame.width;
        slot[3] = frame.height;
        slot[4] = (frame.flags & FLAGS_DEFINED) as f32;
    }
    Ok(count)
}

/// Reads back a buffer written by [`write_output`]. This is the reference
/// decoder that the Kotlin and Swift readers mirror, and is used by tests.
pub fn read_output(buf: &[f32], count: usize) -> Option<(OutputHeader, Vec<ChildFrame>)> {
    if buf.len() < required_len(count) {
        return None;
    }
    let header = OutputHeader {
        size: Size::new(buf[0], buf[1]),
        revision: u64::from(buf[2].to_bits()) | (u64::from(buf[3].to_bits()) << 32),
        content_size: Size::new(buf[4], buf[5]),
        first_baseline: Some(buf[6]).filter(|b| !b.is_nan()),
    };
    let frames = buf[HEADER_LEN..required_len(count)]
        .chunks_exact(RECORD_LEN)
        .map(|r| ChildFrame { x: r[0], y: r[1], width: r[2], height: r[3], flags: r[4] as u32 })
        .collect();
    Some((header, frames))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(size: Size<f32>) -> OutputHeader {
        OutputHeader { size, revision: 0, content_size: size, first_baseline: None }
    }

    #[test]
    fn round_trips_header_and_records() {
        let frames = [
            ChildFrame { x: 0.0, y: 0.0, width: 100.0, height: 40.5, flags: 0 },
            ChildFrame::EXCLUDED,
            ChildFrame { x: -12.25, y: 8.0, width: 30.0, height: 30.0, flags: FLAG_OUT_OF_FLOW },
        ];
        // A revision whose halves are NaN bit patterns must survive the
        // bit-cast unchanged.
        let revision = 0x7fc0_0001_ffff_ffff_u64;
        let header = OutputHeader {
            size: Size::new(360.0, 200.0),
            revision,
            content_size: Size::new(344.0, 184.0),
            first_baseline: Some(12.5),
        };
        let mut buf = vec![0.0; required_len(frames.len())];
        assert_eq!(write_output(&mut buf, &header, &frames), Ok(3));
        let (decoded_header, decoded) = read_output(&buf, 3).unwrap();
        assert_eq!(decoded_header, header);
        assert_eq!(decoded, frames);

        // No baseline travels as NaN.
        let header = OutputHeader { first_baseline: None, ..header };
        write_output(&mut buf, &header, &frames).unwrap();
        assert!(buf[6].is_nan());
        assert_eq!(read_output(&buf, 3).unwrap().0, header);
    }

    #[test]
    fn record_layout_is_frozen() {
        assert_eq!(HEADER_LEN, 7);
        assert_eq!(RECORD_LEN, 5);
        assert_eq!(required_len(0), 7);
        assert_eq!(required_len(3), 22);
        assert_eq!(FLAG_EXCLUDED, 1);
        assert_eq!(FLAG_OUT_OF_FLOW, 2);
        let mut buf = vec![0.0; required_len(1)];
        let frame = ChildFrame { x: 1.0, y: 2.0, width: 3.0, height: 4.0, flags: FLAG_OUT_OF_FLOW };
        let header = OutputHeader {
            size: Size::new(5.0, 6.0),
            revision: 7,
            content_size: Size::new(8.0, 9.0),
            first_baseline: Some(10.0),
        };
        write_output(&mut buf, &header, &[frame]).unwrap();
        assert_eq!(
            buf,
            [5.0, 6.0, f32::from_bits(7), f32::from_bits(0), 8.0, 9.0, 10.0, 1.0, 2.0, 3.0, 4.0, 2.0]
        );
    }

    #[test]
    fn reserved_flag_bits_are_written_as_zero() {
        let mut buf = vec![0.0; required_len(1)];
        let frame = ChildFrame { flags: 0xff, ..ChildFrame::default() };
        write_output(&mut buf, &header(Size::ZERO), &[frame]).unwrap();
        assert_eq!(buf[HEADER_LEN + 4], FLAGS_DEFINED as f32);
    }

    #[test]
    fn header_only_for_compute_size() {
        let mut buf = [0.0; HEADER_LEN];
        assert_eq!(write_output(&mut buf, &header(Size::new(10.0, 20.0)), &[]), Ok(0));
        assert_eq!(buf[..2], [10.0, 20.0]);
    }

    #[test]
    fn short_buffer_reports_required_len() {
        let mut buf = [0.0; 8];
        assert_eq!(
            write_output(&mut buf, &header(Size::ZERO), &[ChildFrame::default(); 2]),
            Err(SolveError::BufferTooSmall { required: 17 })
        );
        assert_eq!(read_output(&buf, 2), None);
    }

    #[test]
    fn error_codes_are_frozen_and_negative() {
        assert_eq!(SolveError::StaleHandle.code(), -1);
        assert_eq!(SolveError::BufferTooSmall { required: 9 }.code(), -2);
        assert_eq!(SolveError::InvalidInput.code(), -3);
        assert_eq!(SolveError::Unsupported.code(), -4);
        assert_eq!(ERR_HOST_FAILURE, -5);
    }
}
