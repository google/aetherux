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

import * as React from 'react';

/** Event payload emitted when an interactive diagram node is activated. */
export interface MermaidNodeClickEvent {
  id: string;
  /** `node`, `subgraph`, `participant`, `message`, `state`, `class`, `entity`, `slice`, `bar` or `point`. */
  kind: string;
  label: string;
  callback: string;
  tooltip: string;
}

/** Event payload emitted when a diagram edge, transition or relationship is activated. */
export interface MermaidEdgeClickEvent {
  /** The id the author gave the edge (`e1` in `A e1@--> B`), else `edge-N` (its `linkStyle` index). */
  id: string;
  kind: 'edge';
  label: string;
  /** The source node's id (`[*]` for a state diagram's start or end). */
  from: string;
  /** The target node's id. */
  to: string;
}

/** Event payload emitted when a diagram finishes rendering on the client. */
export interface MermaidRenderEvent {
  width: number;
  height: number;
}

/** Event payload emitted when client-side Mermaid compilation reports an error. */
export interface MermaidErrorEvent {
  code: string;
  line: number;
  message: string;
  suggestedFix: string;
}

/** Props accepted by the `@aether/mermaid-live` `MermaidLive` component. */
export interface MermaidLiveProps {
  id?: string;
  /** Inline Mermaid diagram source (mutually exclusive with `src`). */
  code?: string;
  /** Build-time path to a `.mmd` file inside `src/` (mutually exclusive with `code`). */
  src?: string;
  /** Diagram color theme (`auto` | `light` | `dark` | `css-vars`). */
  theme?: 'auto' | 'light' | 'dark' | 'css-vars';
  /** Show an inline Mermaid source editor alongside the diagram. */
  editable?: boolean;
  /** Render complete prefixes while diagram source is streaming. */
  streaming?: boolean;
  /** Enable pinch-zoom and pan gestures in the client renderer. */
  panZoom?: boolean;
  /** Show a Diagram / Source segmented switcher. */
  showSource?: boolean;
  /** Mirror horizontal diagram flow direction for right-to-left layouts. */
  rtl?: boolean;
  /** A node (or subgraph, participant, state, class, entity, slice, bar, point) was clicked. */
  onNodeClick?: (event: MermaidNodeClickEvent) => void;
  /**
   * An edge, transition or relationship was clicked. Edges are clickable only when this is set;
   * nodes win where they overlap.
   */
  onEdgeClick?: (event: MermaidEdgeClickEvent) => void;
  onRender?: (event: MermaidRenderEvent) => void;
  onError?: (event: MermaidErrorEvent) => void;
  width?: string | number;
  height?: string | number;
  style?: React.CSSProperties;
  fallback?: React.ReactNode;
}

/**
 * Mermaid diagram view backed by Mermaid-Live.
 *
 * Constant `code` and checked-in `src` `.mmd` files compile at build time into
 * zero-runtime `Svg` nodes with accessible hit regions; client-editable or
 * pan-zoomable instances compile on device via the Mermaid-Live engine.
 */
export declare const MermaidLive: React.FC<MermaidLiveProps>;
// tslint:disable-next-line:no-default-export
export default MermaidLive;
