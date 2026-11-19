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

//! Peak native stack use of a workload, by stack painting.
//!
//! A stack overflow aborts the process, so "does it fit in 4 MiB" cannot be
//! answered by trying. Instead the workload runs on a thread with a large
//! stack whose unused part was first filled with a pattern; afterwards the
//! deepest byte that no longer holds the pattern marks how far the stack grew.

use std::hint::black_box;

/// Bytes painted below the thread's entry frame. The thread gets this plus
/// [`HEADROOM_BYTES`].
pub const PAINT_BYTES: usize = 15 * 1024 * 1024;
/// Room above the painted region for the entry frame and the runtime.
pub const HEADROOM_BYTES: usize = 1024 * 1024;
const PATTERN: u8 = 0xA5;

/// The painted address range `[lo, hi)`.
#[derive(Clone, Copy)]
struct Painted {
    lo: usize,
    hi: usize,
}

/// Fills [`PAINT_BYTES`] of stack below the caller with [`PATTERN`]. The frame
/// is popped on return, but the bytes stay until something deeper overwrites
/// them.
#[inline(never)]
fn paint() -> Painted {
    let mut region = std::mem::MaybeUninit::<[u8; PAINT_BYTES]>::uninit();
    let base = region.as_mut_ptr().cast::<u8>();
    for i in 0..PAINT_BYTES {
        // SAFETY: `base..base + PAINT_BYTES` is this frame's own array.
        unsafe { std::ptr::write_volatile(base.add(i), PATTERN) };
    }
    black_box(&mut region);
    Painted { lo: base as usize, hi: base as usize + PAINT_BYTES }
}

/// The lowest address in `painted` whose byte changed, or `None` if the
/// workload never reached the painted region.
#[inline(never)]
fn deepest_touched(painted: Painted) -> Option<usize> {
    (painted.lo..painted.hi).find(|&addr| {
        // SAFETY: the range is mapped stack of this thread (it was this thread's
        // frame in `paint`); reading below the stack pointer is reading memory
        // the thread owns, and `read_volatile` keeps the compiler from assuming
        // its contents.
        unsafe { std::ptr::read_volatile(addr as *const u8) != PATTERN }
    })
}

/// Runs `work` on a fresh thread with a painted stack. Returns its result and
/// the peak stack it used, in bytes, measured from the thread's entry frame.
pub fn measure<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> (T, usize) {
    std::thread::Builder::new()
        .name("aether-script-bench".to_string())
        .stack_size(PAINT_BYTES + HEADROOM_BYTES)
        .spawn(move || {
            let entry_marker = 0u8;
            let top = black_box(&entry_marker) as *const u8 as usize;
            let painted = paint();
            let result = work();
            let deepest = deepest_touched(painted).unwrap_or(painted.hi);
            (result, top.saturating_sub(deepest))
        })
        .expect("spawn benchmark thread")
        .join()
        .expect("benchmark thread panicked")
}

/// Runs `work` on a fresh thread with exactly `stack_bytes` of stack, the way
/// the core's script worker runs. Only for workloads known to fit: an overflow
/// aborts the process.
pub fn run_with_stack<T: Send + 'static>(
    stack_bytes: usize,
    work: impl FnOnce() -> T + Send + 'static,
) -> T {
    std::thread::Builder::new()
        .name("aether-script-bench".to_string())
        .stack_size(stack_bytes)
        .spawn(work)
        .expect("spawn benchmark thread")
        .join()
        .expect("benchmark thread panicked")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[inline(never)]
    fn recurse(depth: usize) -> usize {
        let mut frame = [0u8; 1024];
        black_box(&mut frame);
        if depth == 0 {
            0
        } else {
            recurse(depth - 1) + black_box(frame[0]) as usize
        }
    }

    #[test]
    fn measures_deeper_work_as_more_stack() {
        let (_, shallow) = measure(|| recurse(10));
        let (_, deep) = measure(|| recurse(1000));
        // 1000 frames of at least 1 KiB each.
        assert!(deep >= 1000 * 1024, "deep={deep}");
        assert!(deep > shallow + 900 * 1024, "shallow={shallow} deep={deep}");
    }
}
