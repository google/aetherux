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

// client/web/runtime/src/plugins/playback.ts
//
// Lazy chunk publishing the shared playback model (STATE_SEMANTICS.md §16,
// playback.ts) as `Aether.playback` for native view packages with
// `"playback": true` (native_views/README.md §6.4). The SSR preloads it only
// on pages that render such a package (`required_plugins`). A package that
// may run before the chunk evaluates waits for the `aether:playback` event
// this dispatches.

import {parsePlaybackState, Playback} from '../playback';

const playbackPlugin = {name: 'playback', Playback, parsePlaybackState};

if (typeof window !== 'undefined') {
  const win = window as any;
  win.Aether = win.Aether ?? {};
  win.Aether.playback ??= {Playback, parsePlaybackState};
  win.AetherPlugins = win.AetherPlugins ?? {};
  win.AetherPlugins.playback = playbackPlugin;
  if (win.Aether.registerPlugin) {
    win.Aether.registerPlugin('playback', playbackPlugin);
  }
  window.dispatchEvent(new CustomEvent('aether:playback'));
}
