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

#[cfg(feature = "c_allocator")]
use std::alloc::{GlobalAlloc, Layout, System};

#[cfg(feature = "c_allocator")]
pub struct CGlobalAlloc;

#[cfg(feature = "c_allocator")]
unsafe impl GlobalAlloc for CGlobalAlloc {
    #[inline]
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        System.alloc(layout)
    }

    #[inline]
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout)
    }

    /// Forwarded rather than left to the trait default, which is `alloc`
    /// followed by a `memset` that commits every page. `calloc` hands back
    /// fresh zero pages untouched, which keeps large zeroed buffers (the
    /// `EntityArena` descriptor slab) out of RSS until they are written.
    #[inline]
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        System.alloc_zeroed(layout)
    }

    #[inline]
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        System.realloc(ptr, layout, new_size)
    }
}

#[cfg(feature = "c_allocator")]
#[global_allocator]
pub static GLOBAL_ALLOC: CGlobalAlloc = CGlobalAlloc;
