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

/** Sankey flow layout (a d3-sankey compatible engine extension). */
/* tslint:disable:enforce-comments-on-exported-symbols */

import {getShared} from './chunks/shared-runtime';
import {clampRange} from './numfmt';
import type {SafeMap as SafeMapType, SafeSet as SafeSetType} from './safe-collections';

// =============================================================================
// 3. Sankey Flow Layout (`d3.sankey`, `d3.sankeyLinkHorizontal`)
// =============================================================================

export interface SankeyNode {
  index?: number;
  id?: string | number;
  name?: string;
  value?: number;
  depth?: number;
  height?: number;
  layer?: number;
  x0?: number;
  x1?: number;
  y0?: number;
  y1?: number;
  sourceLinks?: SankeyLink[];
  targetLinks?: SankeyLink[];
  [key: string]: unknown;
}

export interface SankeyLink {
  index?: number;
  source: SankeyNode | string | number;
  target: SankeyNode | string | number;
  value: number;
  y0?: number;
  y1?: number;
  width?: number;
  [key: string]: unknown;
}

export function sankeyLeft(node: SankeyNode): number {
  return node.depth ?? 0;
}
export function sankeyRight(node: SankeyNode, numLayers: number): number {
  return numLayers - 1 - (node.height ?? 0);
}
export function sankeyJustify(node: SankeyNode, numLayers: number): number {
  return node.sourceLinks && node.sourceLinks.length > 0
    ? (node.depth ?? 0)
    : numLayers - 1;
}
export function sankeyCenter(node: SankeyNode): number {
  return node.targetLinks && node.targetLinks.length > 0
    ? (node.depth ?? 0)
    : node.sourceLinks && node.sourceLinks.length > 0
      ? Math.max(
          0,
          Math.min(
            ...node.sourceLinks.map(
              (l) => ((l.target as SankeyNode).depth ?? 1) - 1,
            ),
          ),
        )
      : 0;
}

export function sankey() {
  let x0 = 0;
  let y0 = 0;
  let x1 = 1;
  let y1 = 1;
  let nodeWidth = 24;
  let nodePadding = 8;
  let idFn: (n: SankeyNode, i: number) => string | number = (n, i) =>
    n.id ?? n.index ?? i;
  let alignFn: (n: SankeyNode, numLayers: number) => number = sankeyJustify;
  let iterations = 6;

  const layout = (graph: {nodes: SankeyNode[]; links: SankeyLink[]}) => {
    const nodes = graph.nodes.map((n, i) => ({
      ...n,
      index: i,
      sourceLinks: [] as SankeyLink[],
      targetLinks: [] as SankeyLink[],
    }));
    const MapCtor = getShared().SafeMap as new <K, V>() => SafeMapType<K, V>;
    const byId = new MapCtor<string | number, SankeyNode>();
    nodes.forEach((n, i) => byId.set(idFn(n, i), n));

    const links = graph.links.map((l, i) => {
      const src =
        typeof l.source === 'object'
          ? (nodes[(l.source as SankeyNode).index ?? 0] ?? l.source)
          : (byId.get(l.source) ?? nodes[Number(l.source)]);
      const tgt =
        typeof l.target === 'object'
          ? (nodes[(l.target as SankeyNode).index ?? 0] ?? l.target)
          : (byId.get(l.target) ?? nodes[Number(l.target)]);
      const linkObj: SankeyLink = {
        ...l,
        index: i,
        source: src,
        target: tgt,
        value: +l.value || 0,
      };
      src.sourceLinks!.push(linkObj);
      tgt.targetLinks!.push(linkObj);
      return linkObj;
    });

    for (const n of nodes) {
      const outSum = n.sourceLinks!.reduce((s, l) => s + l.value, 0);
      const inSum = n.targetLinks!.reduce((s, l) => s + l.value, 0);
      n.value =
        n.value !== undefined
          ? Math.max(+n.value, outSum, inSum)
          : Math.max(outSum, inSum);
    }

    // Compute forward depths via BFS.
    const SetCtor = getShared().SafeSet as new <T>() => SafeSetType<T>;
    let current = nodes;
    let depth = 0;
    while (current.length > 0 && depth <= nodes.length) {
      const next = new SetCtor<SankeyNode>();
      for (const n of current) {
        n.depth = depth;
        for (const l of n.sourceLinks!) next.add(l.target as SankeyNode);
      }
      current = Array.from(next);
      depth += 1;
    }

    // Compute reverse heights.
    current = nodes;
    let h = 0;
    while (current.length > 0 && h <= nodes.length) {
      const next = new SetCtor<SankeyNode>();
      for (const n of current) {
        n.height = h;
        for (const l of n.targetLinks!) next.add(l.source as SankeyNode);
      }
      current = Array.from(next);
      h += 1;
    }

    const numLayers = Math.max(1, ...nodes.map((n) => (n.depth ?? 0) + 1));
    const colGap = numLayers > 1 ? (x1 - x0 - nodeWidth) / (numLayers - 1) : 0;
    const columns: SankeyNode[][] = Array.from({length: numLayers}, () => []);
    for (const n of nodes) {
      const layer = clampRange(
        Math.floor(alignFn(n, numLayers)),
        0,
        numLayers - 1,
      );
      n.layer = layer;
      n.x0 = x0 + layer * colGap;
      n.x1 = n.x0 + nodeWidth;
      columns[layer].push(n);
    }

    let ky = Infinity;
    for (const col of columns) {
      if (col.length === 0) continue;
      const sumVal = col.reduce((s, n) => s + (n.value ?? 0), 0);
      const scale = (y1 - y0 - (col.length - 1) * nodePadding) / (sumVal || 1);
      if (scale < ky) ky = scale;
    }
    if (!Number.isFinite(ky) || ky <= 0) ky = 1;

    for (const col of columns) {
      let curY = y0;
      for (const n of col) {
        n.y0 = curY;
        n.y1 = curY + (n.value ?? 0) * ky;
        curY = n.y1 + nodePadding;
        for (const l of n.sourceLinks!) l.width = l.value * ky;
      }
      const extra = y1 - (curY - nodePadding);
      if (extra > 0 && col.length > 0) {
        const shift = extra / 2;
        for (const n of col) {
          n.y0! += shift;
          n.y1! += shift;
        }
      }
    }

    // Relax vertical positions across iterations.
    for (let iter = 0; iter < iterations; iter++) {
      for (let c = 1; c < columns.length; c++) {
        for (const n of columns[c]) {
          if (n.targetLinks!.length === 0) continue;
          let wy = 0;
          let wSum = 0;
          for (const l of n.targetLinks!) {
            const src = l.source as SankeyNode;
            wy += ((src.y0! + src.y1!) / 2) * l.value;
            wSum += l.value;
          }
          if (wSum > 0) {
            const center = (n.y0! + n.y1!) / 2;
            const delta = (wy / wSum - center) * (0.6 / (iter + 1));
            n.y0! += delta;
            n.y1! += delta;
          }
        }
        resolveColumnCollisions(columns[c], y0, y1, nodePadding);
      }
    }

    // Compute link vertical anchor offsets (`y0`, `y1`).
    for (const n of nodes) {
      n.sourceLinks!.sort(
        (a, b) =>
          ((a.target as SankeyNode).y0 ?? 0) -
          ((b.target as SankeyNode).y0 ?? 0),
      );
      n.targetLinks!.sort(
        (a, b) =>
          ((a.source as SankeyNode).y0 ?? 0) -
          ((b.source as SankeyNode).y0 ?? 0),
      );
      let sy = n.y0 ?? 0;
      for (const l of n.sourceLinks!) {
        l.y0 = sy + (l.width ?? 0) / 2;
        sy += l.width ?? 0;
      }
      let ty = n.y0 ?? 0;
      for (const l of n.targetLinks!) {
        l.y1 = ty + (l.width ?? 0) / 2;
        ty += l.width ?? 0;
      }
    }

    return {nodes, links};
  };

  layout.nodeId = (fn?: (n: SankeyNode, i: number) => string | number) => {
    if (!fn) return idFn;
    idFn = fn;
    return layout;
  };
  layout.nodeAlign = (fn?: (n: SankeyNode, numLayers: number) => number) => {
    if (!fn) return alignFn;
    alignFn = fn;
    return layout;
  };
  layout.nodeWidth = (w?: number) => {
    if (w === undefined) return nodeWidth;
    nodeWidth = +w;
    return layout;
  };
  layout.nodePadding = (p?: number) => {
    if (p === undefined) return nodePadding;
    nodePadding = +p;
    return layout;
  };
  layout.extent = (ext?: ReadonlyArray<readonly [number, number]>) => {
    if (!ext) {
      return [
        [x0, y0],
        [x1, y1],
      ];
    }
    x0 = +ext[0][0];
    y0 = +ext[0][1];
    x1 = +ext[1][0];
    y1 = +ext[1][1];
    return layout;
  };
  layout.size = (sz?: readonly [number, number]) => {
    if (!sz) return [x1 - x0, y1 - y0];
    x0 = 0;
    y0 = 0;
    x1 = +sz[0];
    y1 = +sz[1];
    return layout;
  };
  layout.iterations = (it?: number) => {
    if (it === undefined) return iterations;
    iterations = Math.max(0, it | 0);
    return layout;
  };
  layout.nodeSort = () => layout;
  layout.linkSort = () => layout;
  return layout;
}

function resolveColumnCollisions(
  col: SankeyNode[],
  yMin: number,
  yMax: number,
  pad: number,
): void {
  col.sort((a, b) => (a.y0 ?? 0) - (b.y0 ?? 0));
  let cur = yMin;
  for (const n of col) {
    const dy = cur - (n.y0 ?? 0);
    if (dy > 0) {
      n.y0! += dy;
      n.y1! += dy;
    }
    cur = (n.y1 ?? 0) + pad;
  }
  const overflow = cur - pad - yMax;
  if (overflow > 0) {
    let top = yMax;
    for (let i = col.length - 1; i >= 0; i--) {
      const n = col[i];
      const dy = (n.y1 ?? 0) - top;
      if (dy > 0) {
        n.y0! -= dy;
        n.y1! -= dy;
      }
      top = (n.y0 ?? 0) - pad;
    }
  }
}

export function sankeyLinkHorizontal() {
  const makeLink = getShared().linkHorizontal as () => {
    source(fn: (d: SankeyLink) => [number, number]): {
      target(fn: (d: SankeyLink) => [number, number]): unknown;
    };
  };
  return makeLink()
    .source((d) => [(d.source as SankeyNode).x1 ?? 0, d.y0 ?? 0])
    .target((d) => [(d.target as SankeyNode).x0 ?? 0, d.y1 ?? 0]);
}
