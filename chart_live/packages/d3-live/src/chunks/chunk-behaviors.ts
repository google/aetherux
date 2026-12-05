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

/** On-demand `behaviors` chunk (`zoom`, `drag`, `brush` with native gesture hooks). */
/* tslint:disable:enforce-comments-on-exported-symbols */

import * as behaviorPkg from '../behaviors';
import {registerChunk} from './shared-runtime';

const behaviorExports: Record<string, unknown> = {
  zoom: behaviorPkg.zoom,
  zoomIdentity: behaviorPkg.zoomIdentity,
  zoomTransform: behaviorPkg.zoomTransform,
  ZoomTransform: behaviorPkg.ZoomTransform,
  drag: behaviorPkg.drag,
  dragDisable: behaviorPkg.dragDisable,
  dragEnable: behaviorPkg.dragEnable,
  brush: behaviorPkg.brush,
  brushX: behaviorPkg.brushX,
  brushY: behaviorPkg.brushY,
  brushSelection: behaviorPkg.brushSelection,
};

registerChunk('behaviors', behaviorExports);

// `chunkId` / `chunkExports` let a second Core copy adopt this chunk from the ESM module cache.
export {behaviorExports, behaviorExports as chunkExports};
export const chunkId = 'behaviors';
