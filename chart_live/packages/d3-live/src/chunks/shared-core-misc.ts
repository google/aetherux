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

/** Lazily forwards `d3-path`, `d3-dispatch`, and virtual `d3-timer` primitives from Core. */
/* tslint:disable:enforce-comments-on-exported-symbols */

import {getShared} from './shared-runtime';

type Fn = (...args: unknown[]) => unknown;

export const path = (...args: unknown[]) =>
  (getShared().path['path'] as Fn)(...args);
export const pathRound = (...args: unknown[]) =>
  (getShared().path['pathRound'] as Fn)(...args);
export const dispatch = (...args: unknown[]) =>
  (getShared().dispatch['dispatch'] as Fn)(...args);
export const pointer = (...args: unknown[]) =>
  (getShared().dispatch['pointer'] as Fn)(...args);
export const pointers = (...args: unknown[]) =>
  (getShared().dispatch['pointers'] as Fn)(...args);
export const timer = (
  callback: (elapsed: number) => void,
  delay?: number,
  time?: number,
) => getShared().timer(callback, delay, time);
export const timeout = (
  callback: (elapsed: number) => void,
  delay?: number,
  time?: number,
) => getShared().timeout(callback, delay, time);
