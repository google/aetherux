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
 * Handoff between Core and on-demand chunks across both IIFE (`d3-live-engine.min.js`) and ESM
 * (`d3-live-core.min.mjs` / `d3-live-element.min.mjs`) builds.
 *
 * Chunks bundled into the same build as Core bind to it directly. Separately loaded chunks find
 * Core through a frozen, non-writable global hub, which fans each registration out to every Core
 * copy in the realm (each Core decides whether to accept it).
 */
/* tslint:disable:enforce-comments-on-exported-symbols */

import type {AccelKernels} from '../accel';
import type {Selection} from '../selection';
import type {Timer, Transition} from '../transition';
import type {HostBridge2D, VNode} from '../vdom';
import type {ChunkId} from './manifest';

export interface SharedRuntime {
  // Core host / RNG / collections
  readonly getHostBridge: () => HostBridge2D | undefined;
  readonly getAccelKernels: () => Readonly<AccelKernels>;
  readonly getDefaultRandomSource: () => () => number;
  readonly SafeMap: unknown;
  readonly SafeSet: unknown;
  // Virtual selection & transition primitives needed by `behaviors` & `force`
  readonly select: (selector: unknown) => Selection;
  readonly Selection: typeof Selection;
  readonly VNode: typeof VNode;
  readonly timer: (
    callback: (elapsed: number) => void,
    delay?: number,
    time?: number,
  ) => Timer;
  readonly timeout: (
    callback: (elapsed: number) => void,
    delay?: number,
    time?: number,
  ) => Timer;
  readonly interval: (
    callback: (elapsed: number) => void,
    delay?: number,
    time?: number,
  ) => Timer;
  readonly now: () => number;
  readonly interrupt: (node: VNode, name?: string) => void;
  readonly Transition: typeof Transition;
  // Shared `d3-*` primitives already in Core
  readonly array: Readonly<Record<string, unknown>>;
  readonly color: Readonly<Record<string, unknown>>;
  readonly interpolate: Readonly<Record<string, unknown>>;
  readonly path: Readonly<Record<string, unknown>>;
  readonly dispatch: Readonly<Record<string, unknown>>;
  readonly linkHorizontal: unknown;
}

export type ChunkRegistrar = (
  id: ChunkId,
  exportsObj: Readonly<Record<string, unknown>>,
) => void;

interface ChunkHub {
  readonly shared: SharedRuntime;
  readonly register: ChunkRegistrar;
  readonly addRegistrar: (register: ChunkRegistrar) => void;
}

// Non-identifier, non-enumerable globalThis key (avoids boa_engine's non-atomic GlobalSymbolRegistry
// race across concurrent threads while remaining unreachable by bare identifier or lexical globalThis).
const HUB_KEY = 'd3_live.chunk_hub';

// Set when Core is part of this bundle; chunks bundled alongside it bind here first.
let localShared: SharedRuntime | undefined;
let localRegistrar: ChunkRegistrar | undefined;

function globalHub(): ChunkHub | undefined {
  const hub = (globalThis as unknown as Record<string, unknown>)[HUB_KEY] as
    | ChunkHub
    | undefined;
  return hub && typeof hub === 'object' ? hub : undefined;
}

export function installSharedRuntime(
  shared: SharedRuntime,
  register: ChunkRegistrar,
): void {
  const frozen = Object.freeze({...shared});
  localShared = frozen;
  localRegistrar = register;
  const existing = globalHub();
  if (existing && typeof existing.addRegistrar === 'function') {
    existing.addRegistrar(register);
    return;
  }
  const registrars: ChunkRegistrar[] = [register];
  const hub: ChunkHub = Object.freeze({
    shared: frozen,
    register: (id: ChunkId, exportsObj: Readonly<Record<string, unknown>>) => {
      for (const r of registrars.slice()) r(id, exportsObj);
    },
    addRegistrar: (r: ChunkRegistrar) => {
      if (typeof r === 'function' && registrars.indexOf(r) < 0) {
        registrars.push(r);
      }
    },
  });
  try {
    Object.defineProperty(globalThis, HUB_KEY, {
      value: hub,
      enumerable: false,
      configurable: false,
      writable: false,
    });
  } catch {
    // A non-extensible global: bundled chunks still bind through `localRegistrar`.
  }
}

export function getShared(): SharedRuntime {
  const s = localShared ?? globalHub()?.shared;
  if (!s) {
    throw new Error('D3-Live Core runtime must be loaded before chunks.');
  }
  return s;
}

export function registerChunk(
  id: ChunkId,
  exportsObj: Readonly<Record<string, unknown>>,
): void {
  if (localRegistrar) {
    localRegistrar(id, exportsObj);
    return;
  }
  globalHub()?.register(id, exportsObj);
}
