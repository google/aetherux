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

/** Public TypeScript declarations for the `<d3-live>` Web Custom Element. */

import type {D3Diagnostic} from './d3-live';

/** A hit target: a mark, an edge (with `from` / `to`) or a group. */
export interface D3LivePick {
  readonly id: string;
  readonly kind: 'mark' | 'edge' | 'subgraph' | string;
  readonly label: string;
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
  readonly polygon: readonly number[];
  readonly strokeSlop: number;
  readonly tooltip?: string;
  readonly from?: string;
  readonly to?: string;
  readonly datum?: unknown;
}

/** Event payloads dispatched by `<d3-live>` (`bubbles: true, composed: true`). */
export interface D3LiveEventMap {
  'd3-render': CustomEvent<{
    readonly width: number;
    readonly height: number;
    readonly pickCount: number;
    readonly diagnostics: readonly D3Diagnostic[];
  }>;
  'd3-error': CustomEvent<{
    readonly diagnostics: readonly D3Diagnostic[];
    readonly streaming: boolean;
  }>;
  'd3-emit': CustomEvent<{
    readonly name: string;
    readonly payload: unknown;
  }>;
  'd3-mark-click': CustomEvent<D3LivePick>;
  'd3-mark-hover': CustomEvent<D3LivePick | null>;
  'd3-edge-click': CustomEvent<D3LivePick>;
  'd3-edge-hover': CustomEvent<D3LivePick | null>;
  'd3-select': CustomEvent<{
    readonly ids: string[];
    readonly primaryId: string;
    readonly source: 'pointer' | 'keyboard' | 'api' | 'ai' | string;
    readonly picks: D3LivePick[];
  }>;
  'd3-zoom': CustomEvent<{readonly k: number; readonly x: number; readonly y: number}>;
  'd3-brush': CustomEvent<{readonly selection: unknown}>;
  'd3-change': CustomEvent<{readonly code: string}>;
}

/**
 * Standalone `<d3-live>` custom element rendering D3 v7 scripts inside Shadow DOM SVG.
 *
 * Attributes: `code`, `width`, `height`, `theme` (`auto` | `light` | `dark` | `css-vars`),
 * `label`, `edge-hits`, `selectable`, `multi-select`, `selected-marks`, `pan-zoom`, `editable`,
 * `streaming`. Events: `d3-render`, `d3-error`, `d3-emit`, `d3-mark-click`, `d3-mark-hover`,
 * `d3-edge-click`, `d3-edge-hover`, `d3-select`, `d3-zoom`, `d3-brush`, `d3-change`.
 */
export declare class D3LiveElement extends HTMLElement {
  data: unknown;
  state: Record<string, unknown>;
  code: string;
  readonly picks: readonly D3LivePick[];
  selectedMarks: string[];
  renderChart(): void;
  setSelection(
    ids: readonly string[] | string,
    opts?: {mode?: 'replace' | 'add' | 'remove' | 'toggle' | 'clear'; source?: 'pointer' | 'keyboard' | 'api' | 'ai'; silent?: boolean},
  ): string[];
  focusMark(id: string | null): void;
  resetView(): void;
  validateCode(code: string, data?: unknown): {ok: boolean; diagnostics: Array<{code: string; severity: string; message: string; hint?: string}>; pickIds: string[]; svg?: string};
  validateCodeAsync(code: string, data?: unknown): Promise<{ok: boolean; diagnostics: Array<{code: string; severity: string; message: string; hint?: string}>; pickIds: string[]; svg?: string}>;
  renderSvg(code: string, data?: unknown): string | null;
  addEventListener<K extends keyof D3LiveEventMap>(
    type: K,
    listener: (this: D3LiveElement, ev: D3LiveEventMap[K]) => void,
    options?: boolean | AddEventListenerOptions,
  ): void;
  addEventListener(
    type: string,
    listener: EventListenerOrEventListenerObject,
    options?: boolean | AddEventListenerOptions,
  ): void;
  removeEventListener<K extends keyof D3LiveEventMap>(
    type: K,
    listener: (this: D3LiveElement, ev: D3LiveEventMap[K]) => void,
    options?: boolean | EventListenerOptions,
  ): void;
  removeEventListener(
    type: string,
    listener: EventListenerOrEventListenerObject,
    options?: boolean | EventListenerOptions,
  ): void;
}

/** Registers `<d3-live>` (or `tagName`) in `customElements` if not already defined. */
export declare function defineD3LiveElement(tagName?: string): void;

declare global {
  interface HTMLElementTagNameMap {
    'd3-live': D3LiveElement;
  }
}
