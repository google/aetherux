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
 * SVG geometry for the virtual DOM: `getTotalLength()` / `getPointAtLength()` on paths and basic
 * shapes, by flattening outlines to polylines (curves and arcs subdivided to ~0.05 px).
 */

type Pt = [number, number];

function cubicPts(out: Pt[], p0: Pt, p1: Pt, p2: Pt, p3: Pt): void {
  const est = Math.hypot(p1[0] - p0[0], p1[1] - p0[1]) + Math.hypot(p2[0] - p1[0], p2[1] - p1[1]) + Math.hypot(p3[0] - p2[0], p3[1] - p2[1]);
  const n = Math.min(512, Math.max(8, Math.ceil(est * 2)));
  for (let s = 1; s <= n; s++) {
    const t = s / n;
    const u = 1 - t;
    out.push([
      u * u * u * p0[0] + 3 * u * u * t * p1[0] + 3 * u * t * t * p2[0] + t * t * t * p3[0],
      u * u * u * p0[1] + 3 * u * u * t * p1[1] + 3 * u * t * t * p2[1] + t * t * t * p3[1],
    ]);
  }
}

function arcPts(out: Pt[], x0: number, y0: number, rx: number, ry: number, phi: number, large: boolean, sweep: boolean, x: number, y: number): void {
  if (rx === 0 || ry === 0 || (x0 === x && y0 === y)) {
    if (x0 !== x || y0 !== y) out.push([x, y]);
    return;
  }
  // Endpoint to center parameterization (SVG 1.1 implementation notes, F.6.5).
  const cos = Math.cos(phi);
  const sin = Math.sin(phi);
  const dx = (x0 - x) / 2;
  const dy = (y0 - y) / 2;
  const x1 = cos * dx + sin * dy;
  const y1 = -sin * dx + cos * dy;
  const lambda = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
  if (lambda > 1) {
    rx *= Math.sqrt(lambda);
    ry *= Math.sqrt(lambda);
  }
  const num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
  const den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
  let co = Math.sqrt(Math.max(0, num / den));
  if (large === sweep) co = -co;
  const cx1 = (co * rx * y1) / ry;
  const cy1 = (-co * ry * x1) / rx;
  const cx = cos * cx1 - sin * cy1 + (x0 + x) / 2;
  const cy = sin * cx1 + cos * cy1 + (y0 + y) / 2;
  const ang = (ux: number, uy: number, vx: number, vy: number) => Math.atan2(ux * vy - uy * vx, ux * vx + uy * vy);
  const t1 = ang(1, 0, (x1 - cx1) / rx, (y1 - cy1) / ry);
  let dt = ang((x1 - cx1) / rx, (y1 - cy1) / ry, (-x1 - cx1) / rx, (-y1 - cy1) / ry);
  if (!sweep && dt > 0) dt -= 2 * Math.PI;
  if (sweep && dt < 0) dt += 2 * Math.PI;
  const n = Math.min(1024, Math.max(8, Math.ceil(Math.abs(dt) * Math.max(rx, ry) * 2)));
  for (let s = 1; s <= n; s++) {
    const a = t1 + (dt * s) / n;
    const ex = rx * Math.cos(a);
    const ey = ry * Math.sin(a);
    out.push(s === n ? [x, y] : [cos * ex - sin * ey + cx, sin * ex + cos * ey + cy]);
  }
}

/** Flattens SVG path data into polylines (one per subpath). */
export function flattenPath(d: string): Pt[][] {
  const tokens = String(d).match(/[a-zA-Z]|[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?/g) || [];
  const paths: Pt[][] = [];
  let cur: Pt[] = [];
  let x = 0, y = 0, sx = 0, sy = 0;
  let cx2 = 0, cy2 = 0, qx = 0, qy = 0;
  let prev = '';
  let cmd = '';
  let i = 0;
  const num = () => Number(tokens[i++]);
  const isNum = () => i < tokens.length && !/^[a-zA-Z]$/.test(tokens[i]);
  while (i < tokens.length) {
    if (/^[a-zA-Z]$/.test(tokens[i])) cmd = tokens[i++];
    else if (!cmd) break;
    const rel = cmd >= 'a';
    const C = cmd.toUpperCase();
    const ox = rel ? x : 0;
    const oy = rel ? y : 0;
    if (C === 'Z') {
      if (cur.length) cur.push([sx, sy]);
      x = sx; y = sy;
      prev = 'Z';
      if (!isNum()) continue;
    }
    if (!isNum()) break;
    switch (C) {
      case 'M':
        if (cur.length > 1) paths.push(cur);
        x = ox + num(); y = oy + num();
        sx = x; sy = y;
        cur = [[x, y]];
        cmd = rel ? 'l' : 'L';
        break;
      case 'L': x = ox + num(); y = oy + num(); cur.push([x, y]); break;
      case 'H': x = ox + num(); cur.push([x, y]); break;
      case 'V': y = (rel ? y : 0) + num(); cur.push([x, y]); break;
      case 'C': case 'S': {
        let x1: number, y1: number;
        if (C === 'C') { x1 = ox + num(); y1 = oy + num(); }
        else if (prev === 'C' || prev === 'S') { x1 = 2 * x - cx2; y1 = 2 * y - cy2; }
        else { x1 = x; y1 = y; }
        const x2 = ox + num(), y2 = oy + num(), ex = ox + num(), ey = oy + num();
        cubicPts(cur, [x, y], [x1, y1], [x2, y2], [ex, ey]);
        cx2 = x2; cy2 = y2; x = ex; y = ey;
        break;
      }
      case 'Q': case 'T': {
        let x1: number, y1: number;
        if (C === 'Q') { x1 = ox + num(); y1 = oy + num(); }
        else if (prev === 'Q' || prev === 'T') { x1 = 2 * x - qx; y1 = 2 * y - qy; }
        else { x1 = x; y1 = y; }
        const ex = ox + num(), ey = oy + num();
        cubicPts(cur, [x, y], [x + (2 / 3) * (x1 - x), y + (2 / 3) * (y1 - y)], [ex + (2 / 3) * (x1 - ex), ey + (2 / 3) * (y1 - ey)], [ex, ey]);
        qx = x1; qy = y1; x = ex; y = ey;
        break;
      }
      case 'A': {
        const rx = Math.abs(num()), ry = Math.abs(num()), rot = (num() * Math.PI) / 180;
        const large = num() !== 0, sweep = num() !== 0;
        const ex = ox + num(), ey = oy + num();
        arcPts(cur, x, y, rx, ry, rot, large, sweep, ex, ey);
        x = ex; y = ey;
        break;
      }
      default:
        i = tokens.length;
    }
    prev = C;
  }
  if (cur.length > 1) paths.push(cur);
  return paths;
}

interface AttrSource {
  readonly tag: string;
  getAttribute(name: string): string | null;
}

/** The outline of a shape element as polylines, or [] when it has no length. */
export function shapeOutline(node: AttrSource): Pt[][] {
  const n = (k: string) => Number(node.getAttribute(k) ?? 0) || 0;
  switch (node.tag.toLowerCase()) {
    case 'path': return flattenPath(node.getAttribute('d') ?? '');
    case 'line': return [[[n('x1'), n('y1')], [n('x2'), n('y2')]]];
    case 'polyline':
    case 'polygon': {
      const v = (node.getAttribute('points') ?? '').trim().split(/[\s,]+/).map(Number);
      const pts: Pt[] = [];
      for (let k = 0; k + 1 < v.length; k += 2) pts.push([v[k], v[k + 1]]);
      if (node.tag.toLowerCase() === 'polygon' && pts.length) pts.push(pts[0]);
      return pts.length > 1 ? [pts] : [];
    }
    case 'rect': {
      const x = n('x'), y = n('y'), w = n('width'), h = n('height');
      return [[[x, y], [x + w, y], [x + w, y + h], [x, y + h], [x, y]]];
    }
    case 'circle':
    case 'ellipse': {
      const cx = n('cx'), cy = n('cy');
      const rx = node.tag.toLowerCase() === 'circle' ? n('r') : n('rx');
      const ry = node.tag.toLowerCase() === 'circle' ? n('r') : n('ry');
      const pts: Pt[] = [[cx + rx, cy]];
      arcPts(pts, cx + rx, cy, rx, ry, 0, false, true, cx - rx, cy);
      arcPts(pts, cx - rx, cy, rx, ry, 0, false, true, cx + rx, cy);
      return [pts];
    }
    default: return [];
  }
}

/** Total length of polylines. */
export function outlineLength(paths: Pt[][]): number {
  let len = 0;
  for (const p of paths) for (let k = 1; k < p.length; k++) len += Math.hypot(p[k][0] - p[k - 1][0], p[k][1] - p[k - 1][1]);
  return len;
}

/** The point `dist` along polylines (clamped to the ends). */
export function pointAlong(paths: Pt[][], dist: number): {x: number; y: number} {
  let left = Math.max(0, dist);
  let last: Pt = [0, 0];
  for (const p of paths) {
    if (p.length) last = p[0];
    for (let k = 1; k < p.length; k++) {
      const seg = Math.hypot(p[k][0] - p[k - 1][0], p[k][1] - p[k - 1][1]);
      if (left <= seg && seg > 0) {
        const t = left / seg;
        return {x: p[k - 1][0] + (p[k][0] - p[k - 1][0]) * t, y: p[k - 1][1] + (p[k][1] - p[k - 1][1]) * t};
      }
      left -= seg;
      last = p[k];
    }
  }
  return {x: last[0], y: last[1]};
}
