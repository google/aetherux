#!/usr/bin/env node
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
 * Regenerates d3-live's conformance goldens from real D3 v7. Run it when D3 is upgraded or when
 * conformance/cases.mjs changes; the outputs are checked in and compared against the engine by
 * crates/d3-live/tests/conformance.rs.
 *
 *   node tools/gen_conformance.mjs --d3 <d3 v7 ESM bundle> --dom <linkedom esm/index.js>
 *
 * Writes conformance/d3-v7-surface.json (every export, and the methods of every probed object)
 * and conformance/cases.json + conformance/goldens.json (what each case emits under real D3).
 * Goldens hold only D3's outputs, never its source.
 */

import fs from 'node:fs';
import path from 'node:path';
import {fileURLToPath, pathToFileURL} from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const dir = path.join(here, '..', 'conformance');
const args = Object.fromEntries(
  process.argv.slice(2).reduce((acc, a, i, all) => (a.startsWith('--') ? [...acc, [a.slice(2), all[i + 1]]] : acc), []),
);
if (!args.d3 || !args.dom) {
  console.error('usage: gen_conformance.mjs --d3 <d3.mjs> --dom <linkedom/esm/index.js> [--only surface|cases]');
  process.exit(2);
}
const d3Url = pathToFileURL(path.resolve(args.d3)).href;
const {parseHTML} = await import(pathToFileURL(path.resolve(args.dom)).href);

// A fake clock and frame queue, so transitions and timers advance deterministically.
let fakeNow = 0;
let frames = [];
Object.defineProperty(globalThis, 'performance', {value: {now: () => fakeNow}, configurable: true});
Date.now = () => fakeNow;

function installDom(width, height) {
  const {document, window} = parseHTML(
    `<!doctype html><html><body><svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}"></svg></body></html>`,
  );
  window.requestAnimationFrame = (f) => frames.push(f);
  globalThis.window = window;
  globalThis.document = document;
  return document;
}

const SCRIPT_PARAMS = ['d3', 'svg', 'data', 'state', 'width', 'height', 'theme', 'emit'];
const harness = fs.readFileSync(path.join(dir, 'harness.js'), 'utf8');
let instance = 0;

async function freshD3() {
  return import(`${d3Url}?instance=${instance++}`);
}

async function surface() {
  installDom(300, 150);
  const d3 = await freshD3();
  const probe = new Function(fs.readFileSync(path.join(dir, 'probe.js'), 'utf8') + '\nreturn probe;')();
  const res = probe(d3, d3.selection.prototype, d3.transition.prototype);
  if (Object.keys(res.errors).length) throw new Error('probe errors under real D3: ' + JSON.stringify(res.errors));
  const out = {d3: d3.version, exports: res.exports, objects: res.objects};
  fs.writeFileSync(path.join(dir, 'd3-v7-surface.json'), JSON.stringify(out, null, 1) + '\n');
  console.log(`surface: ${out.exports.length} exports, ${Object.keys(out.objects).length} objects`);
}

async function cases() {
  const {default: list} = await import(pathToFileURL(path.join(dir, 'cases.mjs')).href);
  const seen = new Set();
  const outCases = [];
  const goldens = {};
  for (const c of list) {
    if (seen.has(c.id)) throw new Error(`duplicate case id ${c.id}`);
    seen.add(c.id);
    const width = c.width ?? 300;
    const height = c.height ?? 150;
    fakeNow = 0;
    frames = [];
    const document = installDom(width, height);
    const d3 = await freshD3();
    const emitted = [];
    const emit = (name, payload = null) => emitted.push([String(name), JSON.parse(JSON.stringify(payload ?? null))]);
    const svg = d3.select(document.querySelector('svg'));
    try {
      const fn = new Function(...SCRIPT_PARAMS, `"use strict";\n${harness}\n${c.code}`);
      fn(d3, svg, c.data ?? [], c.state ?? {}, width, height, {}, emit);
      for (let t = 0; t < (c.advance ?? 0); t += 10) {
        fakeNow += 10;
        const run = frames;
        frames = [];
        for (const f of run) f(fakeNow);
        d3.timerFlush();
      }
    } catch (e) {
      throw new Error(`case ${c.id} throws under real D3: ${e && e.stack || e}`);
    }
    outCases.push({id: c.id, code: c.code, data: c.data ?? [], width, height, advance: c.advance ?? 0});
    goldens[c.id] = emitted;
  }
  fs.writeFileSync(path.join(dir, 'cases.json'), JSON.stringify({harness, cases: outCases}, null, 1) + '\n');
  fs.writeFileSync(path.join(dir, 'goldens.json'), JSON.stringify(goldens, null, 1) + '\n');
  console.log(`cases: ${outCases.length}`);
}

if (args.only !== 'cases') await surface();
if (args.only !== 'surface') await cases();
process.exit(0);
