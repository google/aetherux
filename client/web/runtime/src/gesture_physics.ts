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

// Gesture physics (STATE_SEMANTICS.md §31), mirroring `common/src/gestures.rs`
// and pinned by `conformance/testdata/gesture_vectors.json`
// (`gesture_physics_spec.ts`). Lengths are px (= dp) and velocities px/s. The
// family comes from `resolvePlatformStyle()`.

import type {PlatformStyle} from './platform_style';
import type {SpringParams} from './spring';

/** `BoundsBehavior` wire numbers. */
export const BOUNDS_CLAMP = 2;
export const BOUNDS_RUBBER_BAND = 3;

export const DEFAULT_RUBBER_BAND_COEFFICIENT = 0.55;
export const DEFAULT_RUBBER_BAND_DIMENSION = 400;
export const APPLE_DECELERATION_RATE = 0.998;
export const MATERIAL_SCROLL_FRICTION = 0.015;
const MATERIAL_INFLEXION = 0.35;
const MATERIAL_PHYSICAL_COEFF = 9.80665 * 39.37 * 160 * 0.84;

/** The `ae-gesture` attribute, as the SSR writes it (`html/gestures.rs`). */
export interface GestureSpec {
  sk?: string;
  rk?: string;
  ik?: string;
  bx?: [number | null, number | null];
  by?: [number | null, number | null];
  bb?: number;
  bc?: number;
  sx?: number[];
  sy?: number[];
  ms?: [number | null, number | null];
  sp?: {material: SpringParams; apple: SpringParams};
}

/** Parses an `ae-gesture` attribute; `null` when absent or malformed. */
export function parseGestureSpec(text: string | null): GestureSpec | null {
  if (!text) return null;
  try {
    const v = JSON.parse(text);
    return v && typeof v === 'object' ? (v as GestureSpec) : null;
  } catch {
    return null;
  }
}

/** Whether `behavior` is a rubber band in `family` (§31.2). */
export function isRubberBand(behavior: number, family: PlatformStyle): boolean {
  if (behavior === BOUNDS_CLAMP) return false;
  if (behavior === BOUNDS_RUBBER_BAND) return true;
  return family === 'apple';
}

/** The presented value of a drag whose unbounded value is `raw`. */
export function applyBounds(
  raw: number,
  min: number | null | undefined,
  max: number | null | undefined,
  behavior: number,
  coefficient: number | null | undefined,
  family: PlatformStyle,
): number {
  const rubber = isRubberBand(behavior, family);
  const c =
    coefficient != null && Number.isFinite(coefficient) && coefficient > 0
      ? coefficient
      : DEFAULT_RUBBER_BAND_COEFFICIENT;
  const d =
    min != null && max != null && max - min >= 1
      ? max - min
      : DEFAULT_RUBBER_BAND_DIMENSION;
  const band = (x: number) => (1 - 1 / ((x * c) / d + 1)) * d;
  if (min != null && raw < min) return rubber ? min - band(min - raw) : min;
  if (max != null && raw > max) return rubber ? max + band(raw - max) : max;
  return raw;
}

/** How far a fling at `velocity` carries under the family's decay (§31.3). */
export function flingDistance(velocity: number, family: PlatformStyle): number {
  if (!Number.isFinite(velocity) || velocity === 0) return 0;
  if (family === 'apple') {
    const r = APPLE_DECELERATION_RATE;
    return ((velocity / 1000) * r) / (1 - r);
  }
  const decel = Math.log(0.78) / Math.log(0.9);
  const fc = MATERIAL_SCROLL_FRICTION * MATERIAL_PHYSICAL_COEFF;
  const l = Math.log((MATERIAL_INFLEXION * Math.abs(velocity)) / fc);
  return Math.sign(velocity) * fc * Math.exp((decel / (decel - 1)) * l);
}

/** The index of the snap point nearest `value` (ties: lower index), or -1. */
export function nearestSnap(value: number, points: readonly number[]): number {
  let best = -1;
  let bestD = Infinity;
  for (let i = 0; i < points.length; i++) {
    const d = Math.abs(points[i] - value);
    if (d < bestD) {
      best = i;
      bestD = d;
    }
  }
  return best;
}

/**
 * Where a release comes to rest (§31.3): `[target, snapIndex]` (index -1
 * without snap points), or `null` when the value stays where it was released.
 */
export function releaseTarget(
  position: number,
  velocity: number,
  points: readonly number[] | undefined,
  min: number | null | undefined,
  max: number | null | undefined,
  family: PlatformStyle,
): [number, number] | null {
  if (points && points.length > 0) {
    let p = position + flingDistance(velocity, family);
    if (min != null) p = Math.max(p, min);
    if (max != null) p = Math.min(p, max);
    const i = nearestSnap(p, points);
    return [points[i], i];
  }
  if (min != null && position < min) return [min, -1];
  if (max != null && position > max) return [max, -1];
  return null;
}

/** A pinch's scale (§31.4): start · gesture scale, within the limits. */
export function pinchScale(
  start: number,
  gestureScale: number,
  min: number | null | undefined,
  max: number | null | undefined,
): number {
  let s = start * gestureScale;
  if (max != null) s = Math.min(s, max);
  if (min != null) s = Math.max(s, min);
  return s;
}
