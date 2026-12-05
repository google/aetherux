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
 * Minimal Web Core ESM entrypoint (`d3-live/core` / `d3-live-core.min.mjs`): bundles only the
 * Core D3 v7 surface (~80% of charts) and loads specialist chunks dynamically via `compileAsync`
 * or `preloadChunks`.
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
