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

// client/web/runtime/test/run_specs.js
//
// Runs the web runtime specs under jasmine. tools/testing/run_web_specs.py
// (`bin/aether test web`) builds the runtime bundle and the spec bundle with
// esbuild and starts this with --tier=all; jasmine and jsdom come from
// client/web/runtime/node_modules.
//
// Usage:
//   node run_specs.js --specs <specs.bundle.js> --runtime <aether.latest.js>
//                     --goldens <client/web/ssr/testdata/golden> [--tier all|node]
//                     [--testdata <tools/testing/testdata>]
//                     [--conformance <conformance/testdata>]
//
// --tier=node runs only the DOM-free specs and reports the booted-page tier
// as pending; use it where jsdom is not installed.
//
// --testdata names the directory holding the vectors shared with the SSR
// tests (route_trust_vectors.json). It defaults to tools/testing/testdata
// resolved relative to --goldens, which is where it sits in the source tree.
//
// --conformance names the directory holding the cross-platform corpora
// (state_semantics_corpus.json). It defaults to conformance/testdata resolved
// relative to --goldens the same way.
//
// The spec bundle reads the resolved paths from globalThis.__AETHER_SPEC_ENV__
// (see harness.ts). Relative paths are resolved against the working directory.

'use strict';

const fs = require('fs');
const path = require('path');

function readArgs(argv) {
  const out = { tier: 'all' };
  for (const a of argv) {
    const m = /^--([a-z]+)=(.*)$/.exec(a);
    if (!m) {
      throw new Error(`run_specs.js: unrecognised argument ${JSON.stringify(a)}`);
    }
    out[m[1]] = m[2];
  }
  for (const k of ['specs', 'runtime', 'goldens']) {
    if (!out[k]) throw new Error(`run_specs.js: --${k}=<path> is required`);
  }
  if (out.tier !== 'all' && out.tier !== 'node') {
    throw new Error(`run_specs.js: --tier must be "all" or "node", got ${JSON.stringify(out.tier)}`);
  }
  return out;
}

function resolvePath(p) {
  const resolved = path.resolve(p);
  if (!fs.existsSync(resolved)) {
    throw new Error(`run_specs.js: ${p} not found (resolved to ${resolved})`);
  }
  return resolved;
}

function main() {
  const args = readArgs(process.argv.slice(2));
  const goldens = resolvePath(args.goldens);
  const env = {
    tier: args.tier,
    specs: resolvePath(args.specs),
    runtime: resolvePath(args.runtime),
    goldens,
    testdata: resolvePath(
      args.testdata || path.join(goldens, '..', '..', '..', '..', '..', 'tools', 'testing', 'testdata'),
    ),
    conformance: resolvePath(
      args.conformance || path.join(goldens, '..', '..', '..', '..', '..', 'conformance', 'testdata'),
    ),
  };

  if (env.tier === 'all') {
    try {
      require.resolve('jsdom');
    } catch (_) {
      console.error(
        'run_specs.js: the DOM tier needs jsdom, which is not installed.\n' +
        '  Run `npm install` in client/web/runtime (see its package.json), or pass\n' +
        '  --tier=node to run only the DOM-free specs.',
      );
      process.exit(2);
    }
  } else {
    console.log('run_specs.js: --tier=node, DOM-tier specs are reported as pending.');
  }

  globalThis.__AETHER_SPEC_ENV__ = env;

  const Jasmine = require('jasmine');
  const jasmine = new Jasmine({ projectBaseDir: path.dirname(env.specs) });
  jasmine.loadConfig({ random: false });
  jasmine.exitOnCompletion = true;
  jasmine.execute([env.specs]);
}

main();
