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

// The web gesture physics against conformance/testdata/gesture_vectors.json
// (STATE_SEMANTICS.md §31), replayed in both families: the page picks one
// through resolvePlatformStyle().

import {
  applyBounds,
  boundedRotation,
  boundedScale,
  parseGestureSpec,
  pinchScale,
  transformSettleTarget,
  releaseTarget,
  resolveSnapPoints,
  flingDistance,
} from '../../src/gesture_physics';
import type {PlatformStyle} from '../../src/platform_style';
import {readConformanceJson} from '../harness';

interface Vectors {
  platforms: Record<string, string>;
  tolerance: {position: number; projection: number; transform: number};
  bounds: Array<{
    value: number;
    min?: number;
    max?: number;
    behavior: number;
    coefficient?: number;
    dimension?: number;
    expected: Record<PlatformStyle, number>;
  }>;
  projection: Array<{
    position: number;
    velocity: number;
    expected: Record<PlatformStyle, number>;
  }>;
  snap_fractions: Array<{
    points: number[];
    fractions: number[];
    size: number;
    expected: number[];
  }>;
  release: Array<{
    position: number;
    velocity: number;
    snap_points: number[];
    min?: number;
    max?: number;
    same_index: boolean;
    expected: Record<PlatformStyle, {target: number; index: number | null} | null>;
  }>;
  pinch: Array<{
    start: number;
    gesture_scale: number;
    min?: number;
    max?: number;
    expected: number;
  }>;
  transform: Array<{
    kind: 'scale' | 'rotation';
    start: number;
    delta: number;
    min?: number;
    max?: number;
    behavior: number;
    expected: Record<PlatformStyle, {value: number; settle: number | null}>;
  }>;
}

const FAMILIES: PlatformStyle[] = ['material', 'apple'];

describe('gesture vectors (conformance/testdata/gesture_vectors.json)', () => {
  const v = readConformanceJson<Vectors>('gesture_vectors.json');

  it('maps both web families', () => {
    expect(v.platforms['web_material']).toBe('material');
    expect(v.platforms['web_apple']).toBe('apple');
  });

  it('bounds', () => {
    for (const c of v.bounds) {
      for (const f of FAMILIES) {
        const got = applyBounds(
          c.value,
          c.min,
          c.max,
          c.behavior,
          c.coefficient,
          f,
          c.dimension,
        );
        expect(Math.abs(got - c.expected[f]))
          .withContext(`${JSON.stringify(c)} ${f}`)
          .toBeLessThanOrEqual(v.tolerance.position);
      }
    }
  });

  it('projection', () => {
    for (const c of v.projection) {
      for (const f of FAMILIES) {
        const got = c.position + flingDistance(c.velocity, f);
        expect(Math.abs(got - c.expected[f]))
          .withContext(`${JSON.stringify(c)} ${f}`)
          .toBeLessThanOrEqual(v.tolerance.projection);
      }
    }
  });

  it('snap_fractions', () => {
    expect(v.snap_fractions.length).toBeGreaterThan(0);
    for (const c of v.snap_fractions) {
      expect(resolveSnapPoints(c.points, c.fractions, c.size) ?? [])
        .withContext(JSON.stringify(c))
        .toEqual(c.expected);
    }
  });

  it('release', () => {
    for (const c of v.release) {
      const indices: number[] = [];
      for (const f of FAMILIES) {
        const got = releaseTarget(c.position, c.velocity, c.snap_points, c.min, c.max, f);
        const want = c.expected[f];
        if (want === null) {
          expect(got).withContext(`${JSON.stringify(c)} ${f}`).toBeNull();
          continue;
        }
        expect(got).withContext(`${JSON.stringify(c)} ${f}`).not.toBeNull();
        const [target, index] = got!;
        expect(Math.abs(target - want.target)).toBeLessThanOrEqual(v.tolerance.position);
        expect(index).toBe(want.index ?? -1);
        indices.push(index);
      }
      if (c.same_index) expect(indices[0]).toBe(indices[indices.length - 1]);
    }
  });

  it('pinch', () => {
    for (const c of v.pinch) {
      expect(pinchScale(c.start, c.gesture_scale, c.min, c.max)).toBeCloseTo(c.expected, 9);
    }
  });

  it('transform (pinch / rotation bounds and settle)', () => {
    for (const c of v.transform) {
      for (const f of FAMILIES) {
        const fn = c.kind === 'scale' ? boundedScale : boundedRotation;
        const got = fn(c.start, c.delta, c.min, c.max, c.behavior);
        const want = c.expected[f];
        expect(Math.abs(got - want.value)).toBeLessThanOrEqual(v.tolerance.transform);
        expect(transformSettleTarget(got, c.min, c.max)).toEqual(want.settle);
      }
    }
  });

  it('parses the SSR attribute and tolerates garbage', () => {
    const spec = parseGestureSpec('{"sx":[0,-300],"bx":[-300,0],"bb":3}');
    expect(spec?.sx).toEqual([0, -300]);
    expect(spec?.bb).toBe(3);
    expect(parseGestureSpec('{nope')).toBeNull();
    expect(parseGestureSpec(null)).toBeNull();
  });
});
