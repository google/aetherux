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
 * Web interaction helpers shared by `<d3-live>` and hosts that run the engine
 * elsewhere (Aether's sandboxed `<ae-d3-live>`): selection state, keyboard
 * focus order, outline-following focus and selection rings, ARIA
 * announcements, event payloads, and pointer-to-chart mapping.
 *
 * Engine-free and small (`d3-live-interaction.min.mjs`), so a host that runs
 * the engine in an iframe does not load it twice.
 */

/** The pick fields interaction needs (a `D3PickRegion` or a sandbox summary of one). */
export interface PickLike {
  readonly id: string;
  readonly kind: string;
  readonly label?: string;
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
  readonly polygon?: readonly number[];
  readonly strokeSlop?: number;
  readonly tooltip?: string;
  readonly from?: string;
  readonly to?: string;
  readonly datum?: unknown;
  readonly events?: readonly string[];
}

/** How `setSelection` combines new ids with the current selection. */
export type SelectMode = 'replace' | 'add' | 'remove' | 'toggle' | 'clear';

/** Where a selection change came from (reported on `select` events). */
export type SelectSource = 'pointer' | 'keyboard' | 'api' | 'ai';

/** The event payload for a pick (`d3-mark-click`, `onMarkClick`, `onEdgeClick`, ...). */
export interface PickDetail {
  readonly id: string;
  readonly kind: string;
  readonly label: string;
  readonly tooltip: string;
  readonly from: string;
  readonly to: string;
  readonly datum: unknown;
}

/** Combines `ids` with `current` per `mode`, keeping first-seen order and no duplicates. */
export function applySelection(
  current: readonly string[],
  ids: readonly string[],
  mode: SelectMode,
): string[] {
  if (mode === 'clear') return [];
  const uniq = (xs: readonly string[]) => Array.from(new Set(xs));
  if (mode === 'replace') return uniq(ids);
  if (mode === 'add') return uniq([...current, ...ids]);
  if (mode === 'remove') return current.filter((id) => !ids.includes(id));
  const out = current.slice();
  for (const id of ids) {
    const i = out.indexOf(id);
    if (i >= 0) {
      out.splice(i, 1);
    } else {
      out.push(id);
    }
  }
  return out;
}

/** Parses a selection attribute or prop: a JSON array, an array, or comma-separated ids. */
export function parseIdList(raw: unknown): string[] {
  if (raw == null || raw === '') return [];
  if (Array.isArray(raw)) return raw.map(String).filter(Boolean);
  const s = String(raw).trim();
  if (s.startsWith('[')) {
    try {
      const v = JSON.parse(s) as unknown;
      if (Array.isArray(v)) return v.map(String).filter(Boolean);
    } catch {
      // Fall through to comma-separated.
    }
  }
  return s
    .split(',')
    .map((x) => x.trim())
    .filter(Boolean);
}

/** Whether `p` is an edge. */
export function isEdge(p: PickLike): boolean {
  return p.kind === 'edge';
}

/**
 * Whether a pick is a target for the host's pointer and keyboard interaction.
 * Edges are targets only with `edgeHits` or when the script listens on them,
 * as `<mermaid-live edge-hits>` does.
 */
export function isInteractive(p: PickLike, edgeHits: boolean): boolean {
  if (!isEdge(p)) return true;
  return edgeHits || (p.events?.length ?? 0) > 0;
}

/** The keyboard focus order: interactive picks, marks before edges before groups, in paint order. */
export function focusOrder<T extends PickLike>(
  picks: readonly T[],
  edgeHits: boolean,
): T[] {
  const rank = (p: PickLike) =>
    p.kind === 'edge' ? 1 : p.kind === 'subgraph' ? 2 : 0;
  return picks
    .map((p, i) => ({p, i}))
    .filter(({p}) => isInteractive(p, edgeHits))
    .sort((a, b) => rank(a.p) - rank(b.p) || a.i - b.i)
    .map(({p}) => p);
}

/**
 * The focus index after `key` (`ArrowRight`/`ArrowDown` next, `ArrowLeft`/
 * `ArrowUp` previous, `Home`, `End`), wrapping; null for other keys.
 */
export function nextFocusIndex(
  count: number,
  current: number,
  key: string,
): number | null {
  if (count <= 0) return null;
  switch (key) {
    case 'ArrowRight':
    case 'ArrowDown':
      return current < 0 ? 0 : (current + 1) % count;
    case 'ArrowLeft':
    case 'ArrowUp':
      return current < 0 ? count - 1 : (current - 1 + count) % count;
    case 'Home':
      return 0;
    case 'End':
      return count - 1;
    default:
      return null;
  }
}

/** The event payload for `p`. */
export function pickDetail(p: PickLike): PickDetail {
  return {
    id: p.id,
    kind: p.kind || 'mark',
    label: p.label || p.id,
    tooltip: p.tooltip || '',
    from: p.from || '',
    to: p.to || '',
    datum: p.datum,
  };
}

/** What a screen reader announces for `p` (`"edge API → DB, selected"`). */
export function announcement(p: PickLike, selected?: boolean): string {
  let text = `${p.kind || 'mark'} ${p.label || p.id}`;
  if (isEdge(p) && p.from && p.to && !(p.label ?? '').includes('→')) {
    text += `, ${p.from} → ${p.to}`;
  }
  if (selected === true) text += ', selected';
  if (selected === false) text += ', not selected';
  return text;
}

/** An SVG ring tracing `p`: its closed outline, open polyline (edges), or bounding box. */
export function ringShape(p: PickLike): {
  tag: 'rect' | 'polygon' | 'polyline';
  attrs: Record<string, string>;
} {
  const poly = p.polygon ?? [];
  const n = poly.length - (poly.length % 2);
  const open = (p.strokeSlop ?? 0) > 0;
  if (n >= (open ? 4 : 6)) {
    const pts: string[] = [];
    for (let i = 0; i + 1 < n; i += 2) pts.push(`${poly[i]},${poly[i + 1]}`);
    return {tag: open ? 'polyline' : 'polygon', attrs: {points: pts.join(' ')}};
  }
  const pad = 2;
  return {
    tag: 'rect',
    attrs: {
      x: String(p.x - pad),
      y: String(p.y - pad),
      width: String(Math.max(0, p.width) + pad * 2),
      height: String(Math.max(0, p.height) + pad * 2),
      rx: '3',
    },
  };
}

/** Parses an SVG `viewBox` into `[x, y, w, h]`, or null. */
export function parseViewBox(value: unknown): [number, number, number, number] | null {
  const n = String(value ?? '')
    .trim()
    .split(/[\s,]+/)
    .map(Number);
  return n.length === 4 && n.every(Number.isFinite) && n[2] > 0 && n[3] > 0
    ? [n[0], n[1], n[2], n[3]]
    : null;
}

/** Maps a client point to chart units for an `<svg>` in `rect` with `viewBox` (`xMidYMid meet`). */
export function clientToChart(
  clientX: number,
  clientY: number,
  rect: {left: number; top: number; width: number; height: number},
  viewBox: readonly number[],
): {x: number; y: number} | null {
  const [vx, vy, vw, vh] = viewBox;
  if (!(rect.width > 0 && rect.height > 0 && vw > 0 && vh > 0)) return null;
  const scale = Math.min(rect.width / vw, rect.height / vh);
  const offsetX = (rect.width - vw * scale) / 2;
  const offsetY = (rect.height - vh * scale) / 2;
  return {
    x: vx + (clientX - rect.left - offsetX) / scale,
    y: vy + (clientY - rect.top - offsetY) / scale,
  };
}

/** Zooms `viewBox` by `factor` (> 1 in) around `(cx, cy)`, clamped to 1/20..4× of `home`. */
export function zoomViewBox(
  viewBox: readonly number[],
  home: readonly number[],
  factor: number,
  cx: number,
  cy: number,
): [number, number, number, number] {
  const [x, y, w, h] = viewBox;
  const nw = Math.min(home[2] * 4, Math.max(home[2] / 20, w / factor));
  const k = nw / w;
  return [cx - (cx - x) * k, cy - (cy - y) * k, nw, h * k];
}

/** A brush selection from a drag: `[x0, x1]`, `[y0, y1]`, or `[[x0, y0], [x1, y1]]`. */
export function brushSelection(
  axis: 'x' | 'y' | 'xy' | undefined,
  start: {x: number; y: number},
  end: {x: number; y: number},
): number[] | number[][] {
  const x0 = Math.min(start.x, end.x);
  const x1 = Math.max(start.x, end.x);
  const y0 = Math.min(start.y, end.y);
  const y1 = Math.max(start.y, end.y);
  if (axis === 'x') return [x0, x1];
  if (axis === 'y') return [y0, y1];
  return [
    [x0, y0],
    [x1, y1],
  ];
}

/** Styles for the ring overlay and live region; `--chart-focus-ring` and `--chart-select-*` theme them. */
export const OVERLAY_CSS = [
  '.ring-layer{position:absolute;inset:0;pointer-events:none;overflow:visible}',
  '.ring-layer .sel{fill:var(--chart-select-fill,rgba(37,99,235,.12));stroke:var(--chart-select-ring,#2563eb);stroke-width:2;vector-effect:non-scaling-stroke;stroke-linejoin:round}',
  '.ring-layer .sel.edge{fill:none;stroke-width:4;stroke-opacity:.7}',
  '.ring-layer .focus{fill:none;stroke:var(--chart-focus-ring,#2563eb);stroke-width:2;stroke-dasharray:4 3;vector-effect:non-scaling-stroke}',
  '.sr-only{position:absolute;width:1px;height:1px;margin:-1px;padding:0;overflow:hidden;clip:rect(0 0 0 0);border:0;white-space:nowrap}',
].join('\n');

const SVG_NS = 'http://www.w3.org/2000/svg';

/** Creates the ring overlay `<svg>` (place it over the chart, inside the same positioned box). */
export function createRingLayer(doc: Document): SVGSVGElement {
  const layer = doc.createElementNS(SVG_NS, 'svg');
  layer.setAttribute('class', 'ring-layer');
  layer.setAttribute('aria-hidden', 'true');
  layer.setAttribute('part', 'rings');
  return layer;
}

/** Creates a polite, visually hidden ARIA live region. */
export function createLiveRegion(doc: Document): HTMLElement {
  const live = doc.createElement('div');
  live.className = 'sr-only';
  live.setAttribute('role', 'status');
  live.setAttribute('aria-live', 'polite');
  live.setAttribute('aria-atomic', 'true');
  return live;
}

/**
 * Redraws `layer` to cover `chartSvg` exactly (same box and `viewBox`) with a
 * selection ring per selected pick and a dashed focus ring on `focusedId`.
 */
export function renderRings(
  layer: SVGSVGElement,
  chartSvg: Element | null,
  host: Element,
  picks: readonly PickLike[],
  selectedIds: readonly string[],
  focusedId: string | null,
): void {
  const doc = layer.ownerDocument;
  layer.replaceChildren();
  if (!chartSvg) return;
  const vb =
    parseViewBox(chartSvg.getAttribute('viewBox')) ??
    ([0, 0, Number(chartSvg.getAttribute('width')) || 1, Number(chartSvg.getAttribute('height')) || 1] as const);
  layer.setAttribute('viewBox', vb.join(' '));
  const box = chartSvg.getBoundingClientRect?.();
  const hostBox = host.getBoundingClientRect?.();
  if (box && hostBox) {
    layer.style.left = `${box.left - hostBox.left}px`;
    layer.style.top = `${box.top - hostBox.top}px`;
    layer.style.width = `${box.width}px`;
    layer.style.height = `${box.height}px`;
  }
  const byId = new Map(picks.map((p) => [p.id, p]));
  const draw = (p: PickLike, cls: string) => {
    const {tag, attrs} = ringShape(p);
    const el = doc.createElementNS(SVG_NS, tag);
    for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, v);
    el.setAttribute('class', isEdge(p) && tag === 'polyline' ? `${cls} edge` : cls);
    layer.appendChild(el);
  };
  for (const id of selectedIds) {
    const p = byId.get(id);
    if (p) draw(p, 'sel');
  }
  const f = focusedId !== null ? byId.get(focusedId) : undefined;
  if (f) draw(f, 'focus');
}

export {darkTokenCss} from './theme';
export {
  CHUNK_IDS,
  requiredChunksForCode as requiredChunks,
  type ChunkId,
} from './chunks/manifest';
