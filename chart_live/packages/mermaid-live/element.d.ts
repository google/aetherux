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

/** Types for `mermaid-live/element`. */

import type {Diagnostic, HitTarget, Report} from './mermaid-live';

/** The events `<mermaid-live>` dispatches, by name. */
export interface MermaidLiveEventMap {
  render: CustomEvent<{
    kind: string;
    width: number;
    height: number;
    nodeCount: number;
    edgeCount: number;
    report: Report;
  }>;
  error: CustomEvent<{diagnostics: Diagnostic[]; report: Report}>;
  'node-click': CustomEvent<HitTarget>;
  'node-hover': CustomEvent<HitTarget | null>;
  /** With the `edge-hits` attribute: an edge, transition or relationship (`kind: 'edge'`). */
  'edge-click': CustomEvent<HitTarget>;
  'edge-hover': CustomEvent<HitTarget | null>;
}

/** The `<mermaid-live>` custom element. */
export class MermaidLiveElement extends HTMLElement {
  /** Mermaid source; setting it redraws. Defaults to the `code` attribute or an inner `<script type="text/mermaid">`. */
  code: string;
  /** The last drawn diagram's report. */
  readonly report: Report | null;
  /** Resolves when the current source has been drawn or refused. */
  readonly updateComplete: Promise<void>;
  /** Resets pan and zoom. */
  resetView(): void;
  addEventListener<K extends keyof MermaidLiveEventMap>(
    type: K,
    listener: (this: MermaidLiveElement, ev: MermaidLiveEventMap[K]) => unknown,
    options?: boolean | AddEventListenerOptions,
  ): void;
  addEventListener(
    type: string,
    listener: EventListenerOrEventListenerObject,
    options?: boolean | AddEventListenerOptions,
  ): void;
}

/** Dark values of the `--mermaid-*` tokens. */
export const DARK_TOKENS: Readonly<Record<string, string>>;
/** Registers the element under another name. */
export function defineMermaidLive(name?: string): void;

declare global {
  interface HTMLElementTagNameMap {
    'mermaid-live': MermaidLiveElement;
  }
}
