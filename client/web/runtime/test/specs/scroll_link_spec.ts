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

// Scroll-linked state (STATE_SEMANTICS.md §13): `scrollLink` replays
// `core/src/scroll_primitives.rs::SCROLL_LINK_VECTORS`.

import {scrollLink} from '../../src/scroll_views';

// [offset, viewport, content, expected offset, expected progress]
const SCROLL_LINK_VECTORS: Array<[number, number, number, number, number]> = [
  [0, 600, 1800, 0, 0],
  [300, 600, 1800, 300, 0.25],
  [1200, 600, 1800, 1200, 1],
  [-40, 600, 1800, 0, 0],
  [1260, 600, 1800, 1200, 1],
  [12, 600, 400, 0, 0],
  [123.456, 600, 1600, 123.5, 0.1235],
  [1, 100, 103, 1, 0.3333],
];

describe('scroll-linked state (SCROLL_LINK_VECTORS)', () => {
  for (const [off, vp, content, wantOff, wantP] of SCROLL_LINK_VECTORS) {
    it(`offset ${off} of ${content - vp}`, () => {
      expect(scrollLink(off, vp, content)).toEqual([wantOff, wantP]);
    });
  }

  it('treats a non-finite offset as 0', () => {
    expect(scrollLink(NaN, 100, 300)).toEqual([0, 0]);
  });
});
