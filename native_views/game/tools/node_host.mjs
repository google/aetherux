/**
 * @license
 * Copyright 2026 Google LLC
 * SPDX-License-Identifier: Apache-2.0
 */

// The gym's optional faster engine: the same calls as `aether_render script-host`, in Node with
// the WebAssembly simulation that web apps use. Arguments: the simulation's dist folder, and the
// compiled game.

import {readFileSync} from 'node:fs';
import {join} from 'node:path';
import {createInterface} from 'node:readline';
import vm from 'node:vm';

const [, , simulation, game] = process.argv;
const write = process.stdout.write.bind(process.stdout);
const run = (path) => vm.runInThisContext(readFileSync(path, 'utf8'), {filename: path});
run(join(simulation, 'three-live-simulation.min.js'));
globalThis.__aether_game_sim__ = await globalThis.ThreeLiveSimulation.Simulation.load(
    readFileSync(join(simulation, 'three_live_sim.wasm')));
run(join(game, 'runtime.js'));
run(join(game, 'game.js'));

for await (const line of createInterface({input: process.stdin})) {
  if (!line.trim()) continue;
  let answer;
  try {
    const {call, args = []} = JSON.parse(line);
    const path = call.split('.');
    const name = path.pop();
    const owner = path.reduce((object, key) => object[key], globalThis);
    answer = {value: owner[name](...args) ?? null};
  } catch (error) {
    answer = {error: (error && error.message) || String(error)};
  }
  write(JSON.stringify(answer) + '\n');
}
