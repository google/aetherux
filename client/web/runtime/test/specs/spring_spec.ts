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

// The web springs against conformance/testdata/spring_vectors.json
// (STATE_SEMANTICS.md §30), the vectors the core, Android, iOS and Flutter
// replay too, and the platform style resolver (§30.4).

import {resolvePlatformStyle} from '../../src/platform_style';
import {
  springCssLinear,
  springSettleMs,
  springState,
  type SpringParams,
} from '../../src/spring';
import {readConformanceJson} from '../harness';

interface Regime {
  name: string;
  stiffness: number;
  damping_ratio: number;
  mass: number;
  initial_velocity: number;
  rest_threshold?: number;
  samples?: Array<[number, number, number]>;
  settle_ms?: number;
}

interface Vectors {
  presets: Record<
    string,
    Record<string, {stiffness: number; damping_ratio: number}>
  >;
  samples: Regime[];
  settle: Regime[];
}

function params(r: Regime): SpringParams {
  return [r.stiffness, r.damping_ratio, r.mass, r.rest_threshold ?? 0.001];
}

describe('spring vectors (conformance/testdata/spring_vectors.json)', () => {
  const v = readConformanceJson<Vectors>('spring_vectors.json');

  it('has both platform families', () => {
    expect(Object.keys(v.presets).sort()).toEqual(['apple', 'material']);
  });

  for (const r of v.samples) {
    it(`samples: ${r.name}`, () => {
      for (const [ms, x, vel] of r.samples ?? []) {
        const [gx, gv] = springState(params(r), r.initial_velocity, ms / 1000);
        expect(Math.abs(gx - x)).toBeLessThan(1e-4);
        expect(Math.abs(gv - vel)).toBeLessThan(1e-3);
      }
    });
  }

  for (const r of v.settle) {
    it(`settle: ${r.name}`, () => {
      const got = springSettleMs(params(r), r.initial_velocity);
      expect(Math.abs(got - (r.settle_ms ?? -1))).toBeLessThanOrEqual(1);
    });
  }

  it('re-targets with the current velocity', () => {
    const p: SpringParams = [700, 0.9, 1, 0.001];
    const [x, vel] = springState(p, 0, 0.05);
    const from = 100 * x;
    const v0 = (100 * vel) / (200 - from);
    const [x2, v2] = springState(p, v0, 0);
    expect(from + (200 - from) * x2).toBeCloseTo(from, 9);
    expect((200 - from) * v2).toBeCloseTo(100 * vel, 6);
  });

  it('samples a CSS linear() easing over the settle time', () => {
    const css = springCssLinear([700, 0.9, 1, 0.001]);
    expect(css.startsWith('linear(0, ')).toBeTrue();
    expect(css.endsWith(', 1)')).toBeTrue();
    expect(css.split(', ').length).toBe(33);
    const bouncy = springCssLinear([800, 0.6, 1, 0.001]);
    const stops = bouncy.slice(7, -1).split(', ').map(Number);
    expect(stops.some((s) => s > 1)).toBeTrue();
  });
});

describe('resolvePlatformStyle (§30.4)', () => {
  const root = (attrs: Record<string, string>) =>
    ({getAttribute: (k: string) => attrs[k] ?? null}) as unknown as Element;

  it('follows a pinned style', () => {
    expect(
      resolvePlatformStyle(
        root({'data-ae-platform-style': 'apple', 'data-os': 'android'}),
      ),
    ).toBe('apple');
    expect(
      resolvePlatformStyle(
        root({'data-ae-platform-style': 'material', 'data-os': 'ios'}),
      ),
    ).toBe('material');
  });

  it('follows the host OS otherwise', () => {
    expect(resolvePlatformStyle(root({'data-os': 'ios'}))).toBe('apple');
    expect(resolvePlatformStyle(root({'data-os': 'macos'}))).toBe('apple');
    expect(resolvePlatformStyle(root({'data-os': 'windows'}))).toBe(
      'material',
    );
    expect(resolvePlatformStyle(root({}))).toBe('material');
    expect(resolvePlatformStyle(null)).toBe('material');
  });
});
