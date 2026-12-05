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

/* tslint:disable:enforce-comments-on-exported-symbols no-default-export */

import type * as React from 'react';

export interface D3MarkClickEvent {
  readonly id: string;
  readonly kind: string;
  readonly label: string;
  readonly tooltip: string;
  readonly datum: string;
  /** Source node id when the mark is an edge (link). */
  readonly from: string;
  /** Target node id when the mark is an edge (link). */
  readonly to: string;
}

export interface D3MarkHoverEvent {
  readonly id: string;
  readonly kind: string;
  readonly label: string;
  readonly tooltip: string;
  readonly from: string;
  readonly to: string;
}

export interface D3SelectEvent {
  /** JSON array of selected hit ids. */
  readonly ids: string;
  readonly primaryId: string;
  /** `pointer`, `keyboard`, `brush` or `prop`. */
  readonly source: string;
}

export interface D3ZoomEvent {
  readonly k: number;
  readonly x: number;
  readonly y: number;
}

export interface D3BrushEvent {
  readonly selection: string;
}

export interface D3EmitEvent {
  readonly name: string;
  readonly payload: string;
}

export interface D3ErrorEvent {
  readonly code: string;
  readonly message: string;
  readonly hint: string;
}

/** Props accepted by the `@aether/d3-live` `D3Live` component. */
export interface D3LiveProps {
  id?: string;
  className?: string;
  style?: React.CSSProperties;
  /** Inline D3 v7 script receiving `(d3, svg, data, state, width, height, theme, emit)`. */
  code?: string;
  /** Checked-in `.d3.js` file path inside `src/` resolved at compile time. */
  src?: string;
  /** Dataset array/object (or JSON string) passed as `data`. */
  data?: unknown;
  /** State object (or JSON string) passed as `state`. */
  state?: Record<string, unknown> | string;
  width?: number;
  height?: number;
  theme?: 'auto' | 'light' | 'dark' | 'css-vars';
  sandbox?: 'auto' | 'iframe' | 'none';
  /** Selected hit ids (array or comma-separated string); drawn with selection rings. */
  selectedMarks?: readonly string[] | string;
  /** Taps and Enter select marks (also enabled by `onSelect`). */
  selectable?: boolean;
  /** Shift/Cmd taps and Shift+Enter toggle marks in the selection. */
  multiSelect?: boolean;
  /** Pinch, wheel and drag pan/zoom the chart when its script has no `d3.zoom`. */
  panZoom?: boolean;
  /** Code is still arriving: keep the last chart until new code compiles. */
  streaming?: boolean;
  onMarkClick?: (event: D3MarkClickEvent) => void;
  /** Fired instead of `onMarkClick` when an edge (link) is activated. */
  onEdgeClick?: (event: D3MarkClickEvent) => void;
  onMarkHover?: (event: D3MarkHoverEvent) => void;
  onSelect?: (event: D3SelectEvent) => void;
  onZoom?: (event: D3ZoomEvent) => void;
  onBrush?: (event: D3BrushEvent) => void;
  onEmit?: (event: D3EmitEvent) => void;
  onError?: (event: D3ErrorEvent) => void;
  fallback?: React.ReactNode;
  children?: React.ReactNode;
}

export declare const D3Live: React.FC<D3LiveProps>;
export default D3Live;
