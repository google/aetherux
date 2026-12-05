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

/** Lazily forwards `d3-color` primitives from Core so `chromatic` never duplicates them. */
/* tslint:disable:enforce-comments-on-exported-symbols */

import {getShared} from './shared-runtime';

type Fn = (...args: unknown[]) => unknown;
const col = () => getShared().color as Record<string, Fn>;

export const rgb = (...args: unknown[]) => col()['rgb'](...args);
export const cubehelix = (...args: unknown[]) => col()['cubehelix'](...args);
export const lab = (...args: unknown[]) => col()['lab'](...args);
export const hcl = (...args: unknown[]) => col()['hcl'](...args);
