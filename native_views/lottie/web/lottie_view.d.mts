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

/** Types for `lottie_view.mjs` (the `<aether-lottie>` element module). */

/** Whether a Lottie key path (`*` = one name, `**` = any number) matches `path`. */
export function matchKeyPath(pattern: string[], path: string[]): boolean;

/** One `valueOverrides` entry (`aether_native_view.json`, `LottieValueOverride`). */
export interface LottieValueOverride {
  keyPath?: string[];
  property: string;
  value: unknown;
}

/** Applies `valueOverrides` to parsed Lottie JSON in place and returns it. */
export function applyValueOverrides<T>(data: T, overrides: LottieValueOverride[] | null): T;

/** Extracts and parses the animation JSON from a `.lottie` (dotLottie ZIP) archive. */
export function extractDotLottieJson(
  buffer: ArrayBuffer | Uint8Array,
  maxBytes?: number,
): Promise<any>;

