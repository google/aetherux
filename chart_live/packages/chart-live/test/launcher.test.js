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

'use strict';

const assert = require('node:assert/strict');
const test = require('node:test');
const {platformInfo} = require('../bin/chart-live.js');
const {version} = require('../package.json');

test('maps platforms to release artifacts', () => {
  assert.equal(platformInfo('linux', 'x64').artifact, 'chart-live-linux-x86_64');
  assert.equal(platformInfo('darwin', 'arm64').artifact, 'chart-live-macos-arm64');
  assert.equal(platformInfo('win32', 'x64').artifact, 'chart-live-windows-x86_64.exe');
  assert.equal(
      platformInfo('linux', 'arm64').url.endsWith(`/releases/download/v${version}/chart-live-linux-aarch64`),
      true,
  );
});

test('prefers CHART_LIVE_BIN', () => {
  process.env.CHART_LIVE_BIN = '/opt/chart-live';
  assert.equal(platformInfo().candidates[0], '/opt/chart-live');
  delete process.env.CHART_LIVE_BIN;
});
