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

export function initConcurrentScheduler(ctx?: any): void {
  const win = window as any;
  if (win.__ae_scheduler_init) return;
  const originalApplyImmediate = win.Aether?.applyStateUpdateImmediate;

  if (typeof originalApplyImmediate !== 'function') {
    return;
  }
  win.__ae_scheduler_init = true;

  win.Aether.applyStateUpdateImmediate = function (
    stateDelta: Record<string, any>,
    options?: unknown,
  ) {
    const slotRegistry: Map<string, any[]> =
      win.Aether?._slotRegistry ?? new Map();
    let totalBindings = 0;

    for (const key of Object.keys(stateDelta)) {
      const list = slotRegistry.get(key);
      if (list) {
        totalBindings += list.length;
      }
    }

    // Fast Path: Execute light updates (< 50 DOM bindings) synchronously in 0 ms
    if (totalBindings < 50) {
      originalApplyImmediate(stateDelta, options);
      return;
    }

    // Concurrent Path: Time-sliced chunk execution across 5ms browser animation frames
    console.debug(
      '⏳ [Aether Concurrent Scheduler]',
      `High DOM impact (${totalBindings} bindings). Time-slicing update...`,
    );

    const entries = Object.entries(stateDelta);
    let idx = 0;
    const channel =
      typeof MessageChannel !== 'undefined' ? new MessageChannel() : null;

    function processChunk() {
      const startMs = performance.now();
      const chunkDelta: Record<string, any> = {};

      while (idx < entries.length && performance.now() - startMs < 5.0) {
        const [k, v] = entries[idx++];
        chunkDelta[k] = v;
      }

      originalApplyImmediate(chunkDelta, options);

      if (idx < entries.length) {
        // Yield to browser UI thread before processing remaining delta
        if (typeof win.scheduler !== 'undefined' && win.scheduler.postTask) {
          win.scheduler.postTask(processChunk, {priority: 'user-visible'});
        } else if (channel) {
          channel.port1.onmessage = processChunk;
          channel.port2.postMessage(null);
        } else {
          setTimeout(processChunk, 0);
        }
      } else {
        console.debug(
          '⏳ [Aether Concurrent Scheduler]',
          `Completed time-sliced execution of ${entries.length} state keys.`,
        );
      }
    }

    processChunk();
  };
}

if (typeof window !== 'undefined') {
  const win = window as any;
  win.AetherPlugins = win.AetherPlugins ?? {};
  const schedulerPlugin = {
    name: 'concurrent_scheduler',
    init: initConcurrentScheduler,
  };
  win.AetherPlugins.concurrent_scheduler = schedulerPlugin;
  if (win.Aether?.registerPlugin) {
    win.Aether.registerPlugin('concurrent_scheduler', schedulerPlugin);
  }
}
