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

import {execFileSync} from 'node:child_process';
import * as fs from 'node:fs';
import {createRequire} from 'node:module';
import * as path from 'node:path';
import {fileURLToPath} from 'node:url';
import * as zlib from 'node:zlib';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const require = createRequire(import.meta.url);
const esbuild = require('esbuild');
const tscBin = require.resolve('typescript/bin/tsc');

const distDir = path.join(__dirname, 'dist');
fs.rmSync(distDir, {recursive: true, force: true});
fs.mkdirSync(distDir, {recursive: true});

const common = {
  bundle: true,
  minify: true,
  target: 'es2020',
  legalComments: 'none',
};

await esbuild.build({
  ...common,
  format: 'esm',
  entryPoints: [path.join(__dirname, 'src/index.ts')],
  outfile: path.join(distDir, 'index.js'),
});

await esbuild.build({
  ...common,
  format: 'esm',
  entryPoints: [path.join(__dirname, 'src/define.ts')],
  outfile: path.join(distDir, 'define.js'),
});

await esbuild.build({
  ...common,
  format: 'esm',
  entryPoints: [path.join(__dirname, 'src/guest.ts')],
  outfile: path.join(distDir, 'guest.js'),
});

await esbuild.build({
  ...common,
  format: 'iife',
  globalName: 'AetherHostGuest',
  entryPoints: [path.join(__dirname, 'src/guest.ts')],
  outfile: path.join(distDir, 'guest.min.js'),
  footer: {js: 'AetherHostGuest.installAetherHostGuest();'},
});

execFileSync(process.execPath, [tscBin, '-p', path.join(__dirname, 'tsconfig.json')], {
  stdio: 'inherit',
});

const budgets = [
  ['index.js', 5 * 1024],
  ['define.js', 5 * 1024],
  ['guest.js', 2.5 * 1024],
  ['guest.min.js', 2.5 * 1024],
];

for (const [file, maxGz] of budgets) {
  const raw = fs.readFileSync(path.join(distDir, file));
  const gz = zlib.gzipSync(raw, {level: 9}).length;
  console.log(`dist/${file}: ${raw.length} B raw, ${gz} B gz (budget ${maxGz} B)`);
  if (gz > maxGz) {
    throw new Error(`dist/${file} exceeded gzip budget: ${gz} > ${maxGz}`);
  }
}
