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

/** Types for the `mermaid-live` package. */

/** How a diagram is colored; `auto` is `css-vars`. */
export type Theme = 'light' | 'dark' | 'css-vars' | 'auto';

/** Options for `render`, `validate` and `renderScene`. */
export interface RenderOptions {
  /** `light` (default), `dark`, or `css-vars` / `auto` (`var(--mermaid-*)`). */
  theme?: Theme;
  /** Treat `code` as a prefix of a diagram still arriving. */
  streaming?: boolean;
  /**
   * Also report flowchart edges, state transitions and class / ER relationships
   * as hit targets (`kind: 'edge'`, with `from` and `to`).
   */
  edgeHits?: boolean;
}

/** One compiler finding. */
export interface Diagnostic {
  /** Stable code, `ML101` ... `ML402`. */
  code: string;
  severity: 'error' | 'warning' | 'info';
  /** 1-based line, or 0 when the finding is about the whole diagram (e.g. `ML101`). */
  line: number;
  /** 1-based column, or 0 when the finding is about the whole line. */
  column: number;
  message: string;
  suggestedFix: string | null;
}

/** A tappable region of the diagram, in diagram units. */
export interface HitTarget {
  /** `node`, `subgraph`, `participant`, `message`, `state`, `class`, `entity`, `slice`, `bar`, `point`, `edge`. */
  kind: string;
  /** The id the author wrote (`Client`, `e1` in `A e1@--> B`), `message-N`, a slice label, `{series}:{category}` or `edge-N`. */
  id: string;
  label: string;
  x: number;
  y: number;
  width: number;
  height: number;
  /** From `click Id callback`. */
  callback: string | null;
  /** From `click Id "tooltip"`. */
  tooltip: string | null;
  /**
   * The exact outline inside the bounds, `[x0, y0, x1, y1, ...]`: a closed
   * polygon, or with a positive `strokeSlop` an open polyline. Absent when the
   * bounds are the shape.
   */
  polygon?: number[];
  /** When positive, `polygon` is an open polyline that hits within this distance. */
  strokeSlop?: number;
  /** An edge's source node id (`[*]` for a state diagram's start or end). */
  from?: string;
  /** An edge's target node id. */
  to?: string;
}

/** What the compiler found: kind, size, counts, diagnostics and hit targets. */
export interface Report {
  /** `flowchart`, `sequence`, `state`, `class`, `er`, `pie`, `xychart`, or `unknown`. */
  kind: string;
  /** Whether anything was drawn. */
  drawn: boolean;
  width: number;
  height: number;
  nodeCount: number;
  edgeCount: number;
  diagnostics: Diagnostic[];
  hits: HitTarget[];
}

/** Where the compiler comes from; by default `mermaid_live.wasm` next to the module. */
export function setWasmSource(
  source: string | URL | ArrayBuffer | Uint8Array | WebAssembly.Module,
): void;
/** Loads the compiler ahead of the first render. */
export function init(): Promise<void>;
/** Mermaid source to SVG; `svg` is empty when nothing was drawn. */
export function render(
  code: string,
  options?: RenderOptions,
): Promise<{svg: string; report: Report}>;
/** Checks without drawing. */
export function validate(
  code: string,
  options?: Pick<RenderOptions, 'streaming'>,
): Promise<Report>;
/** Mermaid source to the CL2D and AE2D binary scenes. */
export function renderScene(
  code: string,
  options?: RenderOptions,
): Promise<{cl2d: Uint8Array; ae2d: Uint8Array; report: Report}>;
/** Whether `(x, y)` hits `hit`: inside its bounds, then inside its outline if it has one. */
export function hitContains(hit: HitTarget, x: number, y: number): boolean;
/** `hit`'s tap priority: nodes 0, edges 1, groups (subgraphs) 2; lower wins. */
export function hitRank(hit: HitTarget): number;
/** `hit`'s size for choosing among overlapping targets: outline area, else `width * height`. */
export function hitArea(hit: HitTarget): number;
/** The target at `(x, y)` in diagram units: nodes beat edges beat subgraphs, then the smallest. */
export function hitTest(
  hits: HitTarget[],
  x: number,
  y: number,
): HitTarget | null;
