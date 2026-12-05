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
 * Main ESM package entrypoint for `d3-live` (`d3-live.min.mjs`): includes Core plus all 7
 * chunks pre-registered so synchronous `compile()` works out-of-the-box for all D3 v7 APIs.
 * Use `d3-live/core` (`compileAsync` / `<d3-live>`) on the web to download chunks on demand.
 */

export {
  CHUNK_IDS,
  compile,
  compileAsync,
  d3,
  dispatch,
  drop,
  hitTest,
  installSandboxHardening,
  isChunkLoaded,
  loadedChunkIds,
  nativeKernels,
  preloadChunks,
  requiredChunks,
  step,
  validate,
  type ChunkId,
  type ChunkLoaderFn,
  type CompileRequest,
  type CompileResult,
  type DispatchResult,
  type EmittedChartEvent,
  type InputEventSpec,
} from './engine';
export type {
  D3BehaviorEntry,
  D3Diagnostic,
  D3NodePatch,
  D3PickRegion,
  D3Scene,
  D3SceneNode,
  D3TooltipOverlay,
  D3TweenEntry,
} from './vdom';

import './chunks/chunk-geo';
import './chunks/chunk-chromatic';
import './chunks/chunk-delaunay';
import './chunks/chunk-hierarchy';
import './chunks/chunk-force';
import './chunks/chunk-behaviors';
import './chunks/chunk-data';
