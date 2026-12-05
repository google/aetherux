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

/** Core seedable Numerical Recipes LCG and shared default random source hook. */
/* tslint:disable:enforce-comments-on-exported-symbols */

export type Rng = () => number;

const LCG_MUL = 0x19660d;
const LCG_INC = 0x3c6ef35f;
const LCG_EPS = 1 / 0x100000000;

/** Numerical Recipes LCG matching `d3.randomLcg`; seeds in `[0, 1)` scale to 32 bits. */
export function randomLcg(seed: number = Math.random()): Rng {
  let state = (0 <= seed && seed < 1 ? seed / LCG_EPS : Math.abs(seed)) | 0;
  return () => {
    state = (LCG_MUL * state + LCG_INC) | 0;
    return LCG_EPS * (state >>> 0);
  };
}

let defaultSource: Rng = () => Math.random();

/** Sets the default random source used by seeded distributions and `d3.shuffle`. */
export function setDefaultRandomSource(rng: Rng): void {
  defaultSource = rng;
}

/** Returns the active default random source. */
export function getDefaultRandomSource(): Rng {
  return defaultSource;
}
