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

// The page's motion family (STATE_SEMANTICS.md §30.4). Every web
// `PLATFORM_DEFAULT` lookup goes through `resolvePlatformStyle()`.
//
// `web.platform_style: "material" | "apple"` pins the family: the server
// writes it as `data-ae-platform-style` on `<html>`. With `"auto"` (the
// default) the head script (`color_scheme.js`) sets the attribute before first
// paint from the host OS it detects (`data-os`): Apple on iOS, iPadOS and
// macOS, Material elsewhere. Without either, the family is Material, the same
// fallback the page's CSS uses without scripting.

/** The two motion families the web renders. */
export type PlatformStyle = 'material' | 'apple';

/** The page's motion family. */
export function resolvePlatformStyle(
  root: Element | null = typeof document !== 'undefined'
    ? document.documentElement
    : null,
): PlatformStyle {
  if (!root) return 'material';
  const pinned = root.getAttribute('data-ae-platform-style');
  if (pinned === 'apple' || pinned === 'material') return pinned;
  const os = root.getAttribute('data-os');
  return os === 'ios' || os === 'macos' ? 'apple' : 'material';
}
