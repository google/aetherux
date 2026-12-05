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

/** Lazily forwards `d3-interpolate` primitives from Core so specialist chunks never duplicate them. */
/* tslint:disable:enforce-comments-on-exported-symbols */

import {getShared} from './shared-runtime';

type Fn = (...args: unknown[]) => unknown;
const interp = () => getShared().interpolate as Record<string, Fn>;

export const interpolate = (...args: unknown[]) =>
  interp()['interpolate'](...args);
export const interpolateRgb = (...args: unknown[]) =>
  interp()['interpolateRgb'](...args);
export const interpolateRgbBasis = (...args: unknown[]) =>
  interp()['interpolateRgbBasis'](...args);
export const interpolateRgbBasisClosed = (...args: unknown[]) =>
  interp()['interpolateRgbBasisClosed'](...args);
export const interpolateCubehelixLong = (...args: unknown[]) =>
  interp()['interpolateCubehelixLong'](...args);
export const interpolateLab = (...args: unknown[]) =>
  interp()['interpolateLab'](...args);
export const piecewise = (...args: unknown[]) => interp()['piecewise'](...args);
