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

// Size budget for the compiler shipped to browsers. Lower the budget when the
// build shrinks; raising it needs a reason in the change description.

import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {test} from 'node:test';
import {gzipSync} from 'node:zlib';

const BUDGET_GZIP_BYTES = 145 * 1024;

test('mermaid_live.wasm stays within its gzip budget', async () => {
  const wasm =
      await readFile(new URL('../src/mermaid_live.wasm', import.meta.url));
  const gz = gzipSync(wasm, {level: 9}).length;
  assert.ok(
      gz <= BUDGET_GZIP_BYTES,
      `${gz} B gzipped > budget ${BUDGET_GZIP_BYTES} B`);
});

test('the element and API stay small', async () => {
  let total = 0;
  for (const f of ['element.js', 'wasm.js', 'index.js', 'read_file_browser.js']) {
    total += gzipSync(await readFile(new URL(`../src/${f}`, import.meta.url)))
                 .length;
  }
  assert.ok(total <= 12 * 1024, `${total} B gzipped`);
});
