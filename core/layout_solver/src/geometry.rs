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

//! Plain geometry containers. All lengths are density-independent pixels
//! (dp on Android, pt on iOS, CSS px on Web) as `f32`.

/// A width/height pair. `width` is always the physical horizontal axis.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Size<T> {
    pub width: T,
    pub height: T,
}

impl<T> Size<T> {
    pub const fn new(width: T, height: T) -> Self {
        Self { width, height }
    }
}

impl Size<f32> {
    pub const ZERO: Self = Self { width: 0.0, height: 0.0 };
}

impl<T> Size<Option<T>> {
    pub const NONE: Self = Self { width: None, height: None };
}

/// A physical point. `x` grows rightward and `y` grows downward in every
/// layout direction (the solver never emits logical coordinates).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point<T> {
    pub x: T,
    pub y: T,
}

/// Per-edge values on **physical** edges. Logical `start`/`end` edges from
/// `EdgeInsets` are resolved to `left`/`right` by the adapter before the
/// solver sees them (`EdgeInsets` doc in `layout.proto`: logical wins over
/// physical on the same edge).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect<T> {
    pub left: T,
    pub right: T,
    pub top: T,
    pub bottom: T,
}

impl<T: Copy> Rect<T> {
    pub const fn all(v: T) -> Self {
        Self { left: v, right: v, top: v, bottom: v }
    }
}

impl Rect<f32> {
    pub const ZERO: Self = Self::all(0.0);

    /// `left + right`.
    pub fn horizontal(&self) -> f32 {
        self.left + self.right
    }

    /// `top + bottom`.
    pub fn vertical(&self) -> f32 {
        self.top + self.bottom
    }
}
