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

// Physics springs (STATE_SEMANTICS.md §30), mirroring `common/src/spring.rs`
// and pinned by `conformance/testdata/spring_vectors.json` (`spring_spec.ts`).
// Positions are normalized: a spring starts at 0 and settles at 1; velocities
// are in travel per second.

/** A resolved spring: `[stiffness, damping_ratio, mass, rest_threshold]`. */
export type SpringParams = readonly [number, number, number, number];

/** Settle times are capped at 10 s. */
export const MAX_SETTLE_MS = 10000;

/** The normalized `[position, velocity]` `t` seconds after starting at 0 with velocity `v0`. */
export function springState(
  p: SpringParams,
  v0: number,
  t: number,
): [number, number] {
  const w0 = Math.sqrt(p[0] / p[2]);
  const z = p[1];
  const y0 = -1;
  if (t <= 0) return [0, v0];
  if (Math.abs(z - 1) < 1e-6) {
    const e = Math.exp(-w0 * t);
    const b = v0 + w0 * y0;
    return [1 + e * (y0 + b * t), e * (b - w0 * (y0 + b * t))];
  }
  if (z < 1) {
    const wd = w0 * Math.sqrt(1 - z * z);
    const b = (v0 + z * w0 * y0) / wd;
    const e = Math.exp(-z * w0 * t);
    const c = Math.cos(wd * t);
    const s = Math.sin(wd * t);
    return [
      1 + e * (y0 * c + b * s),
      e * ((b * wd - z * w0 * y0) * c - (y0 * wd + z * w0 * b) * s),
    ];
  }
  const root = Math.sqrt(z * z - 1);
  const r1 = -w0 * (z - root);
  const r2 = -w0 * (z + root);
  const c2 = (v0 - r1 * y0) / (r2 - r1);
  const c1 = y0 - c2;
  const e1 = Math.exp(r1 * t);
  const e2 = Math.exp(r2 * t);
  return [1 + c1 * e1 + c2 * e2, c1 * r1 * e1 + c2 * r2 * e2];
}

/**
 * The first whole millisecond at which the spring is within `rest_threshold`
 * of its target and slower than `rest_threshold · ω0` (§30.2).
 */
export function springSettleMs(p: SpringParams, v0 = 0): number {
  const r = p[3];
  const vmax = r * Math.sqrt(p[0] / p[2]);
  for (let ms = 0; ms <= MAX_SETTLE_MS; ms++) {
    const [x, v] = springState(p, v0, ms / 1000);
    if (Math.abs(x - 1) < r && Math.abs(v) < vmax) return ms;
  }
  return MAX_SETTLE_MS;
}

/** The spring (from rest) as a CSS `linear()` easing over its settle time (§30.4). */
export function springCssLinear(p: SpringParams): string {
  const stops = 32;
  const dur = Math.max(1, springSettleMs(p)) / 1000;
  const parts: string[] = [];
  for (let i = 0; i <= stops; i++) {
    let v = 1;
    if (i === 0) {
      v = 0;
    } else if (i < stops) {
      v = Math.round(springState(p, 0, (dur * i) / stops)[0] * 10000) / 10000;
    }
    parts.push(String(Object.is(v, -0) ? 0 : v));
  }
  return `linear(${parts.join(', ')})`;
}
