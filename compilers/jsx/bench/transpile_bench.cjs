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

// The TypeScript baseline: `ts.transpileModule` over the same routes.
//
// A `.cjs` file because the project's package.json declares `"type":
// "module"`, and `typescript.js` is a CommonJS module loaded with `require`.
//
// This is the cheapest thing a Node toolchain does to a .tsx file -- one
// file, no type checking, no bundling, JSX and TypeScript syntax rewritten to
// plain JavaScript text. It is a lower bound for "what a Node-based pipeline
// pays before it has done anything Aether-specific", not an equivalent of the
// Aether compiler, which also lowers the module to the layout protocol and
// serializes it.
//
//   node transpile_bench.cjs --typescript <typescript.js> --routes <dir>
//                           [--iterations N] [--warmup N] [--filter s]
//     Warm: loads every NN_*.tsx once, runs --warmup untimed rounds, then
//     --iterations timed rounds interleaved across routes; prints JSON in the
//     same shape as aether_compiler_bench.
//
//   node transpile_bench.cjs --typescript <typescript.js> --once <file.tsx>
//     Cold: one transpile; prints {name, us, output_bytes}. run.py times the
//     whole process around it.

'use strict';

const fs = require('fs');
const path = require('path');

function parseArgs(argv) {
  const args = { iterations: 200, warmup: 20, filter: null, once: null, routes: null, typescript: null };
  for (let i = 0; i < argv.length; i += 2) {
    const flag = argv[i];
    const value = argv[i + 1];
    if (value === undefined) {
      throw new Error(`${flag} requires a value`);
    }
    switch (flag) {
      case '--typescript': args.typescript = value; break;
      case '--routes': args.routes = value; break;
      case '--iterations': args.iterations = Number(value); break;
      case '--warmup': args.warmup = Number(value); break;
      case '--filter': args.filter = value; break;
      case '--once': args.once = value; break;
      default: throw new Error(`Unknown argument: ${flag}`);
    }
  }
  if (!args.typescript) {
    throw new Error('--typescript <path to typescript.js> is required');
  }
  return args;
}

function loadTypescript(file) {
  // A bare `require` would resolve through node_modules; the benchmark names
  // the exact file so the version in the table is the version that ran.
  return require(path.resolve(file));
}

function transpileOptions(ts, fileName) {
  return {
    fileName,
    reportDiagnostics: false,
    compilerOptions: {
      jsx: ts.JsxEmit.ReactJSX,
      jsxImportSource: 'react',
      target: ts.ScriptTarget.ES2020,
      module: ts.ModuleKind.ESNext,
      isolatedModules: true,
      sourceMap: false,
    },
  };
}

function percentile(sorted, p) {
  if (sorted.length === 0) return 0;
  const rank = Math.ceil((p / 100) * sorted.length);
  return sorted[Math.min(Math.max(rank, 1), sorted.length) - 1];
}

function stats(samples) {
  const sorted = samples.slice().sort((a, b) => a - b);
  const mean = sorted.reduce((a, b) => a + b, 0) / Math.max(sorted.length, 1);
  return {
    min_us: sorted[0] || 0,
    median_us: percentile(sorted, 50),
    p95_us: percentile(sorted, 95),
    mean_us: Math.round(mean),
    samples: sorted.length,
  };
}

function microsSince(start) {
  return Number((process.hrtime.bigint() - start) / 1000n);
}

function main() {
  const args = parseArgs(process.argv.slice(2));
  const ts = loadTypescript(args.typescript);

  if (args.once) {
    const source = fs.readFileSync(args.once, 'utf8');
    const start = process.hrtime.bigint();
    const out = ts.transpileModule(source, transpileOptions(ts, args.once));
    const us = microsSince(start);
    process.stdout.write(JSON.stringify({
      name: path.basename(args.once, '.tsx'),
      us,
      output_bytes: Buffer.byteLength(out.outputText, 'utf8'),
      typescript_version: ts.version,
    }) + '\n');
    return;
  }

  if (!args.routes) {
    throw new Error('--routes <dir> or --once <file> is required');
  }
  const routes = fs.readdirSync(args.routes)
    .filter((name) => /^\d\d_.*\.tsx$/.test(name))
    .filter((name) => !args.filter || name.includes(args.filter))
    .sort()
    .map((name) => {
      const file = path.join(args.routes, name);
      const source = fs.readFileSync(file, 'utf8');
      return { name: name.replace(/\.tsx$/, ''), file, source, source_bytes: Buffer.byteLength(source, 'utf8') };
    });
  if (routes.length === 0) {
    throw new Error(`no NN_*.tsx routes under ${args.routes}`);
  }

  const outputBytes = new Array(routes.length).fill(0);
  for (let round = 0; round < args.warmup; round++) {
    routes.forEach((route, idx) => {
      const out = ts.transpileModule(route.source, transpileOptions(ts, route.file));
      outputBytes[idx] = Buffer.byteLength(out.outputText, 'utf8');
    });
  }

  const perRoute = routes.map(() => []);
  const perRound = [];
  for (let round = 0; round < args.iterations; round++) {
    let roundTotal = 0;
    routes.forEach((route, idx) => {
      const start = process.hrtime.bigint();
      ts.transpileModule(route.source, transpileOptions(ts, route.file));
      const us = microsSince(start);
      perRoute[idx].push(us);
      roundTotal += us;
    });
    perRound.push(roundTotal);
  }

  const report = {
    tool: 'transpile_bench.cjs',
    typescript_version: ts.version,
    node_version: process.version,
    iterations: args.iterations,
    warmup: args.warmup,
    routes: routes.map((route, idx) => ({
      name: route.name,
      source_bytes: route.source_bytes,
      output_bytes: outputBytes[idx],
      ...stats(perRoute[idx]),
    })),
    all_routes: stats(perRound),
  };
  process.stdout.write(JSON.stringify(report, null, 2) + '\n');
}

try {
  main();
} catch (e) {
  process.stderr.write(`${e.message}\n`);
  process.exit(1);
}
