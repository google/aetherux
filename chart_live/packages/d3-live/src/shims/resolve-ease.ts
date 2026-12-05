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

/** Resolves an easing function or engine shorthand name using upstream `d3-ease`. */
/* tslint:disable:enforce-comments-on-exported-symbols */

import {
  easeBack,
  easeBounce,
  easeCircle,
  easeCubic,
  easeCubicIn,
  easeCubicInOut,
  easeCubicOut,
  easeElastic,
  easeExp,
  easeLinear,
  easeQuad,
  easeQuadIn,
  easeQuadInOut,
  easeQuadOut,
  easeSin,
  easeSinIn,
  easeSinInOut,
  easeSinOut,
} from 'd3-ease';

export type EaseFn = (t: number) => number;

const EASE_BY_NAME: Readonly<Record<string, EaseFn>> = {
  'linear': easeLinear,
  'quad': easeQuad,
  'quad-in': easeQuadIn,
  'quad-out': easeQuadOut,
  'quad-in-out': easeQuadInOut,
  'cubic': easeCubic,
  'cubic-in': easeCubicIn,
  'cubic-out': easeCubicOut,
  'cubic-in-out': easeCubicInOut,
  'sin': easeSin,
  'sin-in': easeSinIn,
  'sin-out': easeSinOut,
  'sin-in-out': easeSinInOut,
  'exp': easeExp,
  'circle': easeCircle,
  'back': easeBack,
  'bounce': easeBounce,
  'elastic': easeElastic,
};

/** Resolves an easing function from a callable or an engine shorthand name (`'cubic-in-out'`). */
export function resolveEase(fnOrName?: EaseFn | string): EaseFn {
  if (typeof fnOrName === 'function') return fnOrName;
  if (typeof fnOrName === 'string') {
    return EASE_BY_NAME[fnOrName] ?? easeCubicInOut;
  }
  return easeCubicInOut;
}
