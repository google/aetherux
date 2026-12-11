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

import {clampRangeSlider, stepRangeSlider} from '../../src/plugins/forms';
import {readConformanceJson} from '../harness';

describe('range slider vectors (conformance/testdata/range_slider_vectors.json)', () => {
  const v = readConformanceJson('range_slider_vectors.json') as any;

  it('clamps and quantizes range pairs with min_distance', () => {
    for (const c of v.clamp) {
      const [s, e] = clampRangeSlider(
        c.start,
        c.end,
        c.min,
        c.max,
        c.step,
        c.min_distance,
        c.moved_start,
      );
      expect(Math.abs(s - c.expected_start)).toBeLessThanOrEqual(1e-4);
      expect(Math.abs(e - c.expected_end)).toBeLessThanOrEqual(1e-4);
    }
  });

  it('steps individual thumbs with min_distance', () => {
    for (const c of v.step) {
      const [s, e] = stepRangeSlider(
        c.start,
        c.end,
        c.min,
        c.max,
        c.step,
        c.min_distance,
        c.thumb_start,
        c.delta_steps,
      );
      expect(Math.abs(s - c.expected_start)).toBeLessThanOrEqual(1e-4);
      expect(Math.abs(e - c.expected_end)).toBeLessThanOrEqual(1e-4);
    }
  });
});
