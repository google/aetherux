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

/**
 * `Aether.onHostEvent(type, handler)` and `Aether.emitHostEvent(type, payload)`:
 * page code outside the screen handing something that happened (a file drop, a
 * keyboard shortcut) to the screen's script. The rules are the native core's
 * (`core/src/host_events.rs`): an event waits for a listener of its type on a
 * trusted route, across a route change too.
 *
 * Opt-in plugin (`"web": {"plugins": {"host_events": true}}`). Page code that
 * may run before the runtime has loaded pushes to a plain array instead, which
 * this plugin drains and then takes over:
 *
 *     (window.__ae_host_events ??= []).push(['file-opened', {uri}]);
 */

import {isRuntimeRouteTrusted} from './common';

type HostEventHandler = (payload: any) => void;

interface HeldEvent {
  type: string;
  json: string;
  bytes: number;
}

interface Listener {
  type: string;
  fn: HostEventHandler;
  /** How many navigations had started when it was added. */
  nav: number;
  active: boolean;
}

const MAX_TYPE_BYTES = 256;
const MAX_PAYLOAD_BYTES = 256 * 1024;
const MAX_PAYLOAD_DEPTH = 16;
const MAX_HELD = 64;
const MAX_HELD_BYTES = 1024 * 1024;
const MAX_LISTENERS = 64;

const byteLength = (s: string) => new TextEncoder().encode(s).byteLength;

/** How deeply a parsed JSON value nests: 0 for a scalar. */
function depthOf(value: unknown): number {
  if (value === null || typeof value !== 'object') return 0;
  let deepest = 0;
  for (const item of Object.values(value)) {
    deepest = Math.max(deepest, depthOf(item));
  }
  return deepest + 1;
}

export function installHostEvents(win: any): void {
  if (!win || win.__ae_host_events_installed) return;
  win.__ae_host_events_installed = true;
  const Aether = (win.Aether = win.Aether || {});

  const held: HeldEvent[] = [];
  let heldBytes = 0;
  const listeners: Listener[] = [];
  let scheduled = false;
  let navs = 0;

  const allowed = () =>
    win.AetherPlugins?.mcp_app_guest == null &&
    win.__AE_MCP_APP__ !== true &&
    isRuntimeRouteTrusted(win);

  function take(index: number): HeldEvent {
    const [event] = held.splice(index, 1);
    heldBytes -= event.bytes;
    return event;
  }

  // One event per task, so a slow listener doesn't hold up the page for all.
  function schedule(): void {
    if (scheduled) return;
    scheduled = true;
    win.setTimeout(deliver, 0);
  }

  function deliver(): void {
    scheduled = false;
    if (!allowed()) return;
    const index = held.findIndex((e) =>
      listeners.some((l) => l.type === e.type),
    );
    if (index < 0) return;
    const event = take(index);
    schedule();
    for (const listener of listeners.slice()) {
      if (!listener.active || listener.type !== event.type) continue;
      try {
        listener.fn(JSON.parse(event.json));
      } catch (err) {
        console.error(err);
      }
    }
  }

  function emit(type: unknown, payload?: unknown): boolean {
    if (win.AetherPlugins?.mcp_app_guest != null || win.__AE_MCP_APP__ === true)
      return false;
    if (typeof type !== 'string' || !type || byteLength(type) > MAX_TYPE_BYTES)
      return false;
    let json: string;
    let bytes: number;
    try {
      json = JSON.stringify(payload ?? null) ?? 'null';
      bytes = byteLength(json);
      if (bytes > MAX_PAYLOAD_BYTES) return false;
      if (depthOf(JSON.parse(json)) > MAX_PAYLOAD_DEPTH) return false;
    } catch {
      return false;
    }
    bytes += byteLength(type);
    held.push({type, json, bytes});
    heldBytes += bytes;
    while (held.length > MAX_HELD || heldBytes > MAX_HELD_BYTES) {
      const dropped = take(0);
      console.warn(
        `[Aether] Host event ${dropped.type} dropped: too many are waiting for a listener.`,
      );
    }
    schedule();
    return true;
  }

  Aether.emitHostEvent = emit;
  Aether.onHostEvent = (type: unknown, fn: unknown): (() => void) => {
    if (typeof type !== 'string' || !type || typeof fn !== 'function')
      return () => {};
    if (!allowed() || listeners.length >= MAX_LISTENERS) return () => {};
    const listener: Listener = {
      type,
      fn: fn as HostEventHandler,
      nav: navs,
      active: true,
    };
    listeners.push(listener);
    schedule();
    return () => {
      if (!listener.active) return;
      listener.active = false;
      listeners.splice(listeners.indexOf(listener), 1);
    };
  };

  // A route that loads ends the listeners of the one before it. Its own script
  // may have run by `navigation-complete`, so listeners added since the
  // navigation started stay. A move within the page never completes.
  win.addEventListener('aether:navigation', () => navs++);
  win.addEventListener('aether:navigation-complete', () => {
    for (let i = listeners.length - 1; i >= 0; i--) {
      if (listeners[i].nav >= navs) continue;
      listeners[i].active = false;
      listeners.splice(i, 1);
    }
    // The new route may be the first trusted one.
    schedule();
  });

  const early = win.__ae_host_events;
  win.__ae_host_events = {
    push: (...events: Array<[string, unknown?]>) => {
      for (const event of events) {
        if (Array.isArray(event)) emit(event[0], event[1]);
      }
    },
  };
  if (Array.isArray(early)) win.__ae_host_events.push(...early);
}

const hostEventsPlugin = {name: 'host_events', installHostEvents};

if (typeof window !== 'undefined') {
  const win = window as any;
  win.AetherPlugins = win.AetherPlugins ?? {};
  win.AetherPlugins.host_events = hostEventsPlugin;
  win.Aether?.registerPlugin?.('host_events', hostEventsPlugin);
  installHostEvents(win);
}

export default hostEventsPlugin;
