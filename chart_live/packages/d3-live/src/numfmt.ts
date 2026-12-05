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

/** Shared numeric rounding, clamping, and XML attribute escaping for D3-Live scenes. */

/** Full circle in radians (`2 * Math.PI`). */
export const TWO_PI = Math.PI * 2;
/** Quarter circle in radians (`Math.PI / 2`). */
export const HALF_PI = Math.PI * 0.5;
/** Degrees-to-radians conversion factor. */
export const DEG_TO_RAD = Math.PI / 180;
/** Radians-to-degrees conversion factor. */
export const RAD_TO_DEG = 180 / Math.PI;

const LEADING_FLOAT_RE = /^\s*[-+]?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?/i;

/** Parses a leading floating-point prefix (e.g. `"12.5px"` -> `12.5`) without calling `parseFloat`. */
export function parseLeadingFloat(raw: string): number {
  const m = LEADING_FLOAT_RE.exec(raw);
  return m ? Number(m[0]) : NaN;
}

/** Parses a 2-digit hexadecimal byte string (`"ff"` -> `255`) without calling `parseInt`. */
export function parseHexByte(twoChars: string): number {
  return /^[0-9a-f]{2}$/i.test(twoChars) ? Number(`0x${twoChars}`) : NaN;
}

/** Rounds `value` to 3 decimal places and normalizes `-0` to `0` for cross-VM determinism. */
export function round3(value: number): number {
  if (!Number.isFinite(value)) {
    return 0;
  }
  const snapped = Math.round(value * 1000) / 1000;
  return Object.is(snapped, -0) ? 0 : snapped;
}

/** Formats `value` up to `decimals` digits without trailing zeros. */
export function formatCoord(value: number, decimals = 3): string {
  if (!Number.isFinite(value)) {
    return '0';
  }
  const scale = 10 ** decimals;
  const snapped = Math.round(value * scale) / scale;
  if (Object.is(snapped, -0) || Math.abs(snapped) < 1e-9) {
    return '0';
  }
  if (Number.isInteger(snapped)) {
    return String(snapped);
  }
  return snapped.toFixed(decimals).replace(/\.?0+$/, '');
}

/** Clamps `value` into `[lower, upper]`. */
export function clampRange(
  value: number,
  lower: number,
  upper: number,
): number {
  if (value < lower) return lower;
  if (value > upper) return upper;
  return value;
}

/** Escapes XML text and attribute characters. */
export function escapeXmlText(raw: string): string {
  return String(raw)
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');
}

/** Normalizes camelCase style keys (`strokeWidth`) to CSS property names (`stroke-width`). */
export function normalizeCssProp(prop: string): string {
  if (prop.startsWith('--')) {
    return prop;
  }
  return prop.replace(/[A-Z]/g, (ch) => `-${ch.toLowerCase()}`);
}
