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

/** Public TypeScript declarations for the `d3-live` chart engine. */

/** Structured `DL*` diagnostic emitted during D3-Live compilation or execution. */
export interface D3Diagnostic {
  readonly code: string;
  readonly severity: 'error' | 'warning';
  readonly message: string;
  readonly hint?: string;
}

/** Interactive mark or edge hit region in scene coordinates. */
export interface D3PickRegion {
  readonly id: string;
  readonly nodeId: string;
  readonly kind: string;
  readonly label: string;
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
  readonly polygon: readonly number[];
  readonly strokeSlop: number;
  readonly tooltip?: string;
  readonly events: readonly string[];
  readonly datum?: unknown;
}

/** Node in the retained virtual SVG scene tree. */
export interface D3SceneNode {
  readonly tag: string;
  readonly id: string;
  readonly viewBox?: string;
  readonly attrs: Readonly<Record<string, string | number>>;
  readonly text?: string;
  readonly children: readonly D3SceneNode[];
}

/** Retained 2D chart scene produced by D3-Live compilation or event dispatch. */
export interface D3Scene {
  readonly sceneId: string;
  readonly width: number;
  readonly height: number;
  readonly viewBox: string;
  readonly tree: D3SceneNode;
  readonly picks: readonly D3PickRegion[];
  readonly behaviors: readonly unknown[];
  readonly tweens: readonly unknown[];
  readonly tooltip: {
    readonly visible: boolean;
    readonly text: string;
    readonly x: number;
    readonly y: number;
  } | null;
  readonly hasTimers: boolean;
  readonly measuredText: boolean;
}

/** Input parameters for compiling or validating a D3 v7 chart script. */
export interface CompileRequest {
  readonly sceneId?: string;
  readonly code: string;
  readonly data?: unknown;
  readonly state?: Record<string, unknown>;
  readonly width?: number;
  readonly height?: number;
  readonly theme?: string | Record<string, unknown>;
  readonly seed?: number;
  readonly maxNodes?: number;
  readonly trusted?: boolean;
  readonly currentColor?: string | number;
  readonly emitAe2d?: boolean;
  readonly includeSvg?: boolean;
}

/** Result of compiling a D3 v7 chart script. */
export interface CompileResult {
  readonly ok: boolean;
  readonly sceneId: string;
  readonly scene: D3Scene | null;
  readonly svg?: string;
  readonly ae2d?: Uint8Array;
  readonly diagnostics: readonly D3Diagnostic[];
  readonly emitted: ReadonlyArray<{
    readonly name: string;
    readonly payload: unknown;
  }>;
  readonly isStaticEligible: boolean;
}

/** Normalized pointer, zoom, drag, or brush input event dispatched to a scene. */
export interface InputEventSpec {
  readonly type: string;
  readonly x?: number;
  readonly y?: number;
  readonly dx?: number;
  readonly dy?: number;
  readonly k?: number;
  readonly dk?: number;
  readonly targetId?: string;
  readonly selection?: unknown;
}

/** Incremental patch and hit-test result of dispatching an event or stepping tweens. */
export interface DispatchResult {
  readonly ok: boolean;
  readonly sceneId: string;
  readonly hit: D3PickRegion | null;
  readonly mutated: boolean;
  readonly patches: ReadonlyArray<{
    readonly id: string;
    readonly attrs?: Record<string, unknown>;
    readonly text?: string;
  }> | null;
  readonly scene: D3Scene;
  readonly svg?: string;
  readonly ae2d?: Uint8Array;
  readonly diagnostics: readonly D3Diagnostic[];
  readonly emitted: ReadonlyArray<{
    readonly name: string;
    readonly payload: unknown;
  }>;
}

/** Identifiers of the 7 on-demand specialist D3 v7 chunks. */
export type ChunkId =
  | 'geo'
  | 'chromatic'
  | 'delaunay'
  | 'hierarchy'
  | 'force'
  | 'behaviors'
  | 'data';

/** Ordered list of all specialist lazy chunk IDs. */
export declare const CHUNK_IDS: readonly ChunkId[];

/** Optional custom asynchronous loader invoked by `preloadChunks` / `compileAsync`. */
export type ChunkLoaderFn = (id: ChunkId) => Promise<unknown>;

/** Locks down dynamic code constructors (`eval`, `Function`) inside isolated runtimes. */
export declare function installSandboxHardening(): boolean;

/** Compiles a D3 v7 chart script into a retained `D3Scene` and optional SVG / `AE2D`. */
export declare function compile(req: CompileRequest): CompileResult;

/** Asynchronously preloads any required specialist chunks, then compiles `req`. */
export declare function compileAsync(
  req: CompileRequest,
  loader?: ChunkLoaderFn,
): Promise<CompileResult>;

/** Preloads any unloaded specialist chunks referenced by `codeOrChunks`. */
export declare function preloadChunks(
  codeOrChunks: string | readonly ChunkId[],
  loader?: ChunkLoaderFn,
): Promise<void>;

/** Statically determines which specialist chunks `code` references. */
export declare function requiredChunks(code: string): ChunkId[];

/** Returns whether specialist chunk `id` is currently loaded in this realm. */
export declare function isChunkLoaded(id: ChunkId): boolean;

/** Returns the IDs of specialist chunks currently loaded in this realm. */
export declare function loadedChunkIds(): ChunkId[];

/**
 * Returns the names of the native kernels (`delaunay`, `contours`, ...) the host bound before
 * d3-live loaded; empty on the web, where D3 runs unaccelerated.
 */
export declare function nativeKernels(): string[];

/** Validates a D3 v7 chart script without retaining a mounted session. */
export declare function validate(req: CompileRequest): {
  ok: boolean;
  diagnostics: readonly D3Diagnostic[];
  markCount: number;
  pickCount: number;
  isStaticEligible: boolean;
};

/** Dispatches an input event against a mounted chart session. */
export declare function dispatch(
  sceneId: string,
  event: InputEventSpec,
  opts?: {emitAe2d?: boolean; includeSvg?: boolean},
): DispatchResult;

/** Advances active declarative transitions and timers on a mounted session by `dtMs`. */
export declare function step(
  sceneId: string,
  dtMs: number,
  opts?: {emitAe2d?: boolean; includeSvg?: boolean},
): DispatchResult;

/** Hit-tests `(x, y)` in scene coordinates against a mounted chart session. */
export declare function hitTest(
  sceneId: string,
  x: number,
  y: number,
): D3PickRegion | null;

/** Releases a mounted chart session. */
export declare function drop(sceneId: string): boolean;

/** Frozen D3 v7 namespace object exposed to chart scripts. */
export declare const d3: Record<string, unknown>;
