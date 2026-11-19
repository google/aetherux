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

// Reference `aether fit --render-cmd` adapter for React (`.tsx` / `.jsx`): bundles the component
// with esbuild and screenshots it in headless Chromium with Playwright.
//
//   aether fit --input src/Card.tsx --golden card.png --standalone \
//     --render-cmd 'node tools/fit/harnesses/web_playwright.mjs {source_file} {out_png} {width_px} {height_px} {density}'
//
// Needs `esbuild`, `playwright` (with `npx playwright install chromium`), `react`, and
// `react-dom` resolvable from the component's directory, the working directory, or NODE_PATH.
// The component is the module's default export (or its first exported function). Imports
// relative to the original file resolve against AETHER_ORIGINAL_FILE's directory.

import {createRequire} from 'node:module';
import * as path from 'node:path';
import * as process from 'node:process';

const [srcArg, outPng, widthPx, heightPx, densityArg = '1'] = process.argv.slice(2);
if (!srcArg || !outPng || !widthPx || !heightPx) {
  console.error('usage: web_playwright.mjs <source.tsx> <out.png> <width_px> <height_px> [density]');
  process.exit(2);
}
const density = Number(densityArg) || 1;
const width = Math.max(1, Math.round(Number(widthPx) / density));
const height = Math.max(1, Math.round(Number(heightPx) / density));
const original = process.env.AETHER_ORIGINAL_FILE || srcArg;
const resolveDir = path.dirname(path.resolve(original));

// Resolve the tools from the project first, then from here.
const req = createRequire(path.join(resolveDir, 'noop.js'));
const load = async (name) => {
  try {
    return await import(req.resolve(name));
  } catch {
    return await import(name);
  }
};
const {build} = await load('esbuild');
const {chromium} = await load('playwright');

const entry = `
import * as Candidate from ${JSON.stringify(path.resolve(srcArg))};
import {createElement} from 'react';
import {createRoot} from 'react-dom/client';
const Component = Candidate.default ?? Object.values(Candidate).find((v) => typeof v === 'function');
createRoot(document.getElementById('root')).render(createElement(Component));
`;
const bundle = await build({
  stdin: {contents: entry, resolveDir, loader: 'tsx'},
  bundle: true,
  write: false,
  outdir: 'out',
  format: 'iife',
  jsx: 'automatic',
  loader: {'.png': 'dataurl', '.jpg': 'dataurl', '.svg': 'dataurl', '.woff2': 'dataurl'},
  define: {'process.env.NODE_ENV': '"production"'},
  nodePaths: (process.env.NODE_PATH || '').split(path.delimiter).filter(Boolean),
  logLevel: 'error',
});
const js = bundle.outputFiles.filter((f) => f.path.endsWith('.js')).map((f) => f.text).join('\n');
const css = bundle.outputFiles.filter((f) => f.path.endsWith('.css')).map((f) => f.text).join('\n');

const browser = await chromium.launch();
try {
  const page = await browser.newPage({viewport: {width, height}, deviceScaleFactor: density});
  await page.setContent(
    `<!doctype html><html><head><meta charset="utf-8"><style>html,body{margin:0;background:#fff}${css}</style></head>` +
      `<body><div id="root"></div><script>${js.replaceAll('</script', '<\\/script')}</script></body></html>`,
  );
  await page.evaluate(() => document.fonts.ready);
  await page.screenshot({path: outPng});
} finally {
  await browser.close();
}
