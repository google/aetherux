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

/**
 * Pure-math `interpolateTransformCss` and `interpolateTransformSvg` without browser
 * `DOMMatrix` or `document.createElementNS` dependencies, so transform interpolators run
 * identically in Boa and web realms.
 */
/* tslint:disable:enforce-comments-on-exported-symbols */

import {interpolateNumber} from 'd3-interpolate';

type InterpolatorFn<T> = (t: number) => T;

interface Decomposed {
  readonly translateX: number;
  readonly translateY: number;
  readonly rotate: number;
  readonly skewX: number;
  readonly scaleX: number;
  readonly scaleY: number;
}

const IDENTITY: Decomposed = {
  translateX: 0,
  translateY: 0,
  rotate: 0,
  skewX: 0,
  scaleX: 1,
  scaleY: 1,
};
const DEG = 180 / Math.PI;

function decompose(
  a: number,
  b: number,
  c: number,
  d: number,
  e: number,
  f: number,
): Decomposed {
  let scaleX = Math.sqrt(a * a + b * b);
  if (scaleX) {
    a /= scaleX;
    b /= scaleX;
  }
  let skewX = a * c + b * d;
  if (skewX) {
    c -= a * skewX;
    d -= b * skewX;
  }
  const scaleY = Math.sqrt(c * c + d * d);
  if (scaleY) {
    c /= scaleY;
    d /= scaleY;
    skewX /= scaleY;
  }
  if (a * d < b * c) {
    a = -a;
    b = -b;
    skewX = -skewX;
    scaleX = -scaleX;
  }
  return {
    translateX: e,
    translateY: f,
    rotate: Math.atan2(b, a) * DEG,
    skewX: Math.atan(skewX) * DEG,
    scaleX,
    scaleY,
  };
}

type M = [number, number, number, number, number, number];
const mul = (m: M, n: M): M => [
  m[0] * n[0] + m[2] * n[1],
  m[1] * n[0] + m[3] * n[1],
  m[0] * n[2] + m[2] * n[3],
  m[1] * n[2] + m[3] * n[3],
  m[0] * n[4] + m[2] * n[5] + m[4],
  m[1] * n[4] + m[3] * n[5] + m[5],
];

function transformMatrix(value: string, css: boolean): M {
  let m: M = [1, 0, 0, 1, 0, 0];
  const re =
    /(matrix|translateX|translateY|translate|scaleX|scaleY|scale|rotate|skewX|skewY)\s*\(([^)]*)\)/g;
  let t: RegExpExecArray | null;
  while ((t = re.exec(String(value)))) {
    const args = t[2];
    const v = args
      .split(/[\s,]+/)
      .filter(Boolean)
      .map((s) => parseFloat(s));
    const ang = (x: number) =>
      css && /rad/.test(args) ? x : (x * Math.PI) / 180;
    let n: M;
    switch (t[1]) {
      case 'matrix':
        n = [v[0], v[1], v[2], v[3], v[4], v[5]];
        break;
      case 'translate':
        n = [1, 0, 0, 1, v[0] || 0, v[1] || 0];
        break;
      case 'translateX':
        n = [1, 0, 0, 1, v[0] || 0, 0];
        break;
      case 'translateY':
        n = [1, 0, 0, 1, 0, v[0] || 0];
        break;
      case 'scale':
        n = [v[0], 0, 0, v[1] ?? v[0], 0, 0];
        break;
      case 'scaleX':
        n = [v[0], 0, 0, 1, 0, 0];
        break;
      case 'scaleY':
        n = [1, 0, 0, v[0], 0, 0];
        break;
      case 'rotate': {
        const r = ang(v[0] || 0);
        const cx = v[1] || 0;
        const cy = v[2] || 0;
        n = [Math.cos(r), Math.sin(r), -Math.sin(r), Math.cos(r), 0, 0];
        if (cx || cy) {
          n = mul(mul([1, 0, 0, 1, cx, cy], n), [1, 0, 0, 1, -cx, -cy]);
        }
        break;
      }
      case 'skewX':
        n = [1, 0, Math.tan(ang(v[0] || 0)), 1, 0, 0];
        break;
      default:
        n = [1, Math.tan(ang(v[0] || 0)), 0, 1, 0, 0];
    }
    m = mul(m, n);
  }
  return m;
}

function parseTransform(value: unknown, css: boolean): Decomposed {
  if (value == null || value === '' || value === 'none') return IDENTITY;
  return decompose(...transformMatrix(String(value), css));
}

function transformInterp(
  css: boolean,
  pxComma: string,
  pxParen: string,
  degParen: string,
): (a: unknown, b: unknown) => InterpolatorFn<string> {
  return (a: unknown, b: unknown): InterpolatorFn<string> => {
    const da = parseTransform(a, css);
    const db = parseTransform(b, css);
    const s: Array<string | null> = [];
    const q: Array<{i: number; x: InterpolatorFn<number>}> = [];
    const pop = () => (s.length ? s.pop() + ' ' : '');
    if (da.translateX !== db.translateX || da.translateY !== db.translateY) {
      const i = s.push('translate(', null, pxComma, null, pxParen);
      q.push(
        {i: i - 4, x: interpolateNumber(da.translateX, db.translateX)},
        {i: i - 2, x: interpolateNumber(da.translateY, db.translateY)},
      );
    } else if (db.translateX || db.translateY) {
      s.push('translate(' + db.translateX + pxComma + db.translateY + pxParen);
    }
    let ra = da.rotate;
    let rb = db.rotate;
    if (ra !== rb) {
      if (ra - rb > 180) rb += 360;
      else if (rb - ra > 180) ra += 360;
      q.push({
        i: s.push(pop() + 'rotate(', null, degParen) - 2,
        x: interpolateNumber(ra, rb),
      });
    } else if (rb) {
      s.push(pop() + 'rotate(' + rb + degParen);
    }
    if (da.skewX !== db.skewX) {
      q.push({
        i: s.push(pop() + 'skewX(', null, degParen) - 2,
        x: interpolateNumber(da.skewX, db.skewX),
      });
    } else if (db.skewX) {
      s.push(pop() + 'skewX(' + db.skewX + degParen);
    }
    if (da.scaleX !== db.scaleX || da.scaleY !== db.scaleY) {
      const i = s.push(pop() + 'scale(', null, ',', null, ')');
      q.push(
        {i: i - 4, x: interpolateNumber(da.scaleX, db.scaleX)},
        {i: i - 2, x: interpolateNumber(da.scaleY, db.scaleY)},
      );
    } else if (db.scaleX !== 1 || db.scaleY !== 1) {
      s.push(pop() + 'scale(' + db.scaleX + ',' + db.scaleY + ')');
    }
    return (t) => {
      for (const o of q) s[o.i] = String(o.x(t));
      return s.join('');
    };
  };
}

export const interpolateTransformCss = transformInterp(
  true,
  'px, ',
  'px)',
  'deg)',
);
export const interpolateTransformSvg = transformInterp(false, ', ', ')', ')');
