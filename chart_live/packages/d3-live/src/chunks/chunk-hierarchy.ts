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

/** On-demand `hierarchy` + `chord` + `sankey` chunk. */
/* tslint:disable:enforce-comments-on-exported-symbols */

import * as hierarchyPkg from 'd3-hierarchy';
import * as chordPkg from 'd3-chord';
import * as sankeyPkg from '../networks';
import {registerChunk} from './shared-runtime';

const hierarchyExports: Record<string, unknown> = {
  ...(hierarchyPkg as unknown as Record<string, unknown>),
  ...(chordPkg as unknown as Record<string, unknown>),
  ...(sankeyPkg as unknown as Record<string, unknown>),
};

registerChunk('hierarchy', hierarchyExports);

// `chunkId` / `chunkExports` let a second Core copy adopt this chunk from the ESM module cache.
export {hierarchyExports, hierarchyExports as chunkExports};
export const chunkId = 'hierarchy';
