/**
 * @license
 * Copyright 2026 Google LLC
 * SPDX-License-Identifier: Apache-2.0
 */

// Runs a game's rules and simulation off the main thread, so that a slow rule can't freeze the
// screen around it.

const base = new URL('..', self.location.href);
let ready = null;

/** Sets up the simulation, the rules, and what runs them. */
async function start() {
  importScripts(new URL('three-live-simulation.min.js', base).href);
  const module = fetch(new URL('three_live_sim.wasm', base));
  self.__aether_game_sim__ = await self.ThreeLiveSimulation.Simulation.load(module);
  // Rules get no way to reach the network or storage, as on phones, or to run WebAssembly of their
  // own, which the page allows for the simulation.
  for (const name of ['WebAssembly', 'fetch', 'XMLHttpRequest', 'WebSocket', 'EventSource', 'WebTransport', 'indexedDB', 'caches', 'BroadcastChannel']) {
    Object.defineProperty(self, name, {value: undefined});
  }
  importScripts(new URL('app/runtime.js', base).href, new URL('app/game.js', base).href);
  Object.defineProperty(self, 'importScripts', {value: undefined});
}

self.onmessage = async ({data}) => {
  const {id, call, args} = data;
  try {
    await (ready = ready || start());
    const result = self.__aether_game__[call](...args);
    const transfer = result instanceof Uint8Array ? [result.buffer] : [];
    self.postMessage({id, result}, transfer);
  } catch (error) {
    self.postMessage({id, error: (error && error.message) || String(error)});
  }
};
