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
 * Offline build script for `d3-live` Core bundles and all 7 specialist lazy
 * chunks (IIFE + ESM), matching the package's Bazel build rules.
 */

import {execFileSync} from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import {fileURLToPath} from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const distDir = path.join(root, 'dist');
fs.mkdirSync(distDir, {recursive: true});

const localEsbuild = path.join(root, 'node_modules', '.bin', 'esbuild');
const workspaceEsbuild = path.join(
  root,
  '..',
  '..',
  'node_modules',
  '.bin',
  'esbuild',
);
const esbuild =
  process.env.ESBUILD_BIN ||
  (fs.existsSync(localEsbuild)
    ? localEsbuild
    : fs.existsSync(workspaceEsbuild)
      ? workspaceEsbuild
      : 'esbuild');
const banner =
  '/* SPDX-License-Identifier: Apache-2.0 AND ISC AND BSD-3-Clause */';

// d3-dsv builds row objects with `new Function`, which d3-live's sandbox
// (`installSandboxHardening`) blocks. Bundle a copy whose `objectConverter`
// builds them with a closure instead, as the monorepo's copy of d3-dsv does.
function sandboxSafeDsv() {
  const pkg = [
    path.join(root, 'node_modules', 'd3-dsv'),
    path.join(root, '..', '..', 'node_modules', 'd3-dsv'),
  ].find((dir) => fs.existsSync(path.join(dir, 'src', 'dsv.js')));
  if (!pkg) {
    throw new Error('d3-dsv is not installed; run `npm install` first');
  }
  const out = path.join(root, 'node_modules', '.cache', 'd3-live', 'd3-dsv');
  fs.rmSync(out, {recursive: true, force: true});
  fs.cpSync(path.join(pkg, 'src'), out, {recursive: true});
  const dsvPath = path.join(out, 'dsv.js');
  const dsv = fs.readFileSync(dsvPath, 'utf8');
  const patched = dsv.replace(
    /function objectConverter\(columns\) \{[\s\S]*?\n\}\n/,
    [
      'function objectConverter(columns) {',
      '  return function(d) {',
      '    var o = {};',
      '    for (var i = 0; i < columns.length; ++i) o[columns[i]] = d[i] || "";',
      '    return o;',
      '  };',
      '}',
      '',
    ].join('\n'),
  );
  if (patched === dsv) {
    throw new Error(`objectConverter not found in ${dsvPath}`);
  }
  fs.writeFileSync(dsvPath, patched);
  return './' + path.relative(root, path.join(out, 'index.js'));
}

// D3 packages resolve from node_modules by name. d3-live's own `internmap`,
// `d3-dispatch` and `d3-timer` replace the upstream ones, and d3-dsv is the
// sandbox-safe copy above.
const commonAliases = [
  '--alias:internmap=./src/safe-collections.ts',
  `--alias:d3-dsv=${sandboxSafeDsv()}`,
];

const coreAliases = [
  ...commonAliases,
  '--alias:d3-dispatch=./src/dispatch.ts',
  '--alias:d3-timer=./src/transition.ts',
];

// Chunks read the packages Core already carries from Core's shared runtime.
const chunkAliases = [
  ...commonAliases,
  '--alias:d3-array=./src/chunks/shared-array.ts',
  '--alias:d3-color=./src/chunks/shared-color.ts',
  '--alias:d3-interpolate=./src/chunks/shared-interpolate.ts',
  '--alias:d3-path=./src/chunks/shared-core-misc.ts',
  '--alias:d3-dispatch=./src/chunks/shared-core-misc.ts',
  '--alias:d3-timer=./src/chunks/shared-core-misc.ts',
];

function runEsbuild(args) {
  execFileSync(esbuild, args, {cwd: root, stdio: 'inherit'});
}

// Core bundles
runEsbuild([
  'src/compiler-bundle.ts',
  '--bundle',
  '--format=iife',
  '--global-name=D3LiveEngine',
  '--loader:.ts=ts',
  '--external:./d3-live-chunk-*.min.mjs',
  ...coreAliases,
  '--minify',
  '--legal-comments=none',
  `--banner:js=${banner}`,
  '--target=es2019',
  '--outfile=dist/d3-live-engine.min.js',
]);
runEsbuild([
  'src/index.ts',
  '--bundle',
  '--format=esm',
  '--loader:.ts=ts',
  '--external:./d3-live-chunk-*.min.mjs',
  ...coreAliases,
  '--minify',
  '--legal-comments=none',
  `--banner:js=${banner}`,
  '--target=es2019',
  '--outfile=dist/d3-live.min.mjs',
]);
runEsbuild([
  'src/core.ts',
  '--bundle',
  '--format=esm',
  '--loader:.ts=ts',
  '--external:./d3-live-chunk-*.min.mjs',
  ...coreAliases,
  '--minify',
  '--legal-comments=none',
  `--banner:js=${banner}`,
  '--target=es2019',
  '--outfile=dist/d3-live-core.min.mjs',
]);
runEsbuild([
  'src/sample-chart-chunk.ts',
  '--bundle',
  '--format=esm',
  '--loader:.ts=ts',
  ...commonAliases,
  '--minify',
  '--legal-comments=none',
  `--banner:js=${banner}`,
  '--target=es2019',
  '--outfile=dist/d3-live-sample-chart.min.mjs',
]);
runEsbuild([
  'src/element.ts',
  '--bundle',
  '--format=esm',
  '--loader:.ts=ts',
  '--external:./d3-live-chunk-*.min.mjs',
  ...coreAliases,
  '--minify',
  '--legal-comments=none',
  `--banner:js=${banner}`,
  '--target=es2019',
  '--outfile=dist/d3-live-element.min.mjs',
]);
runEsbuild([
  'src/interaction.ts',
  '--bundle',
  '--format=esm',
  '--loader:.ts=ts',
  '--minify',
  '--legal-comments=none',
  `--banner:js=${banner}`,
  '--target=es2019',
  '--outfile=dist/d3-live-interaction.min.mjs',
]);
runEsbuild([
  'src/ai.ts',
  '--bundle',
  '--format=esm',
  '--loader:.ts=ts',
  '--minify',
  '--legal-comments=none',
  `--banner:js=${banner}`,
  '--target=es2020',
  '--outfile=dist/d3-live-ai.min.mjs',
]);
runEsbuild([
  'src/ai.ts',
  '--bundle',
  '--format=iife',
  '--global-name=D3LiveAI',
  '--loader:.ts=ts',
  '--minify',
  '--legal-comments=none',
  '--target=es2020',
  '--outfile=dist/d3-live-ai.iife.js',
]);

// 7 on-demand specialist chunks (IIFE + ESM)
const chunkIds = [
  'geo',
  'chromatic',
  'delaunay',
  'hierarchy',
  'force',
  'behaviors',
  'data',
];
for (const id of chunkIds) {
  runEsbuild([
    `src/chunks/chunk-${id}.ts`,
    '--bundle',
    '--format=iife',
    '--loader:.ts=ts',
    ...chunkAliases,
    '--minify',
    '--legal-comments=none',
    `--banner:js=${banner}`,
    '--target=es2019',
    `--outfile=dist/d3-live-chunk-${id}.min.js`,
  ]);
  runEsbuild([
    `src/chunks/chunk-${id}.ts`,
    '--bundle',
    '--format=esm',
    '--loader:.ts=ts',
    ...chunkAliases,
    '--minify',
    '--legal-comments=none',
    `--banner:js=${banner}`,
    '--target=es2019',
    `--outfile=dist/d3-live-chunk-${id}.min.mjs`,
  ]);
}
