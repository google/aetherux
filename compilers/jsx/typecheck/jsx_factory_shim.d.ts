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

// Bazel's ts_library compiles JSX with jsxFactory="element" and
// jsxFragmentFactory="fragment". Declaring them here lets ts_library type-check
// Aether .tsx screens and snippets without modifying the canonical OSS .d.ts
// files in client/web/runtime/.
declare function element(
  type: unknown,
  props: Record<string, unknown> | null,
  ...children: unknown[]
): JSX.Element;

declare function fragment(props?: {readonly children?: unknown}): JSX.Element;
