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

/** Lazily forwards `d3-array` primitives from Core so specialist chunks never duplicate them. */
/* tslint:disable:enforce-comments-on-exported-symbols */

import {getShared} from './shared-runtime';

type Fn = (...args: unknown[]) => unknown;
const arr = () => getShared().array as Record<string, Fn>;

export class Adder {
  private readonly inner: {add(x: number): void; valueOf(): number};

  constructor() {
    const Ctor = getShared().array['Adder'] as new () => {
      add(x: number): void;
      valueOf(): number;
    };
    this.inner = new Ctor();
  }

  add(x: number): void {
    this.inner.add(x);
  }

  valueOf(): number {
    return this.inner.valueOf();
  }
}

export const ascending = (...args: unknown[]) => arr()['ascending'](...args);
export const blur2 = (...args: unknown[]) => arr()['blur2'](...args);
export const extent = (...args: unknown[]) => arr()['extent'](...args);
export const max = (...args: unknown[]) => arr()['max'](...args);
export const merge = (...args: unknown[]) => arr()['merge'](...args);
export const nice = (...args: unknown[]) => arr()['nice'](...args);
export const range = (...args: unknown[]) => arr()['range'](...args);
export const thresholdSturges = (...args: unknown[]) =>
  arr()['thresholdSturges'](...args);
export const ticks = (...args: unknown[]) => arr()['ticks'](...args);
