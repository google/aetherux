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

/** On-demand `chromatic` chunk wrapping upstream `d3-scale-chromatic`. */
/* tslint:disable:enforce-comments-on-exported-symbols */

import * as chromaticExports from 'd3-scale-chromatic';
import {registerChunk} from './shared-runtime';

registerChunk(
  'chromatic',
  chromaticExports as unknown as Record<string, unknown>,
);

// `chunkId` / `chunkExports` let a second Core copy adopt this chunk from the ESM module cache.
export {chromaticExports, chromaticExports as chunkExports};
export const chunkId = 'chromatic';
