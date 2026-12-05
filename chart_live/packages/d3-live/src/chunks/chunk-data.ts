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

/** On-demand `data` chunk (`d3-dsv` + seeded `d3-random` distributions). */
/* tslint:disable:enforce-comments-on-exported-symbols */

import * as dsvPkg from 'd3-dsv';
import * as randomPkg from '../random';
import {registerChunk} from './shared-runtime';

const dataExports: Record<string, unknown> = {
  ...(dsvPkg as unknown as Record<string, unknown>),
  ...(randomPkg as unknown as Record<string, unknown>),
};

registerChunk('data', dataExports);

// `chunkId` / `chunkExports` let a second Core copy adopt this chunk from the ESM module cache.
export {dataExports, dataExports as chunkExports};
export const chunkId = 'data';
