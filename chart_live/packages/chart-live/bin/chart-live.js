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
 * @fileoverview Zero-install launcher: `npx chart-live mcp`, `npx chart-live d3 render ...`.
 *
 * Runs, in order: `$CHART_LIVE_BIN`, a local Cargo build (`target/release` or
 * `target/debug` of the chart-live workspace), or the release binary for this
 * platform, downloaded once into `~/.cache/chart-live/v<version>/`.
 */

'use strict';

const fs = require('fs');
const os = require('os');
const path = require('path');
const https = require('https');
const {spawnSync} = require('child_process');

const pkg = require('../package.json');

/** The release artifact name and lookup paths for a platform. */
function platformInfo(platform = process.platform, arch = process.arch) {
  const ext = platform === 'win32' ? '.exe' : '';
  const osTag = platform === 'darwin' ? 'macos' : platform === 'win32' ? 'windows' : 'linux';
  const archTag = arch === 'arm64' ? (platform === 'darwin' ? 'arm64' : 'aarch64') : 'x86_64';
  const artifact = `chart-live-${osTag}-${archTag}${ext}`;
  const cacheRoot =
    process.env.XDG_CACHE_HOME || path.join(os.homedir() || os.tmpdir(), '.cache');
  const cacheDir = path.join(cacheRoot, 'chart-live', `v${pkg.version}`);
  const workspace = path.resolve(__dirname, '../../..');
  const candidates = [
    process.env.CHART_LIVE_BIN || '',
    path.join(workspace, 'target', 'release', `chart-live${ext}`),
    path.join(workspace, 'target', 'debug', `chart-live${ext}`),
    path.join(cacheDir, artifact),
  ].filter(Boolean);
  return {
    artifact,
    cacheDir,
    cached: path.join(cacheDir, artifact),
    candidates,
    url: `https://github.com/google/aetherux/releases/download/v${
        pkg.version}/${artifact}`,
  };
}

function download(url, dest, redirects = 5) {
  return new Promise((resolve, reject) => {
    https
      .get(url, {headers: {'User-Agent': `chart-live-npx/${pkg.version}`}}, (res) => {
        if (res.statusCode >= 300 && res.statusCode < 400 && res.headers.location && redirects > 0) {
          res.resume();
          resolve(download(res.headers.location, dest, redirects - 1));
          return;
        }
        if (res.statusCode !== 200) {
          res.resume();
          reject(new Error(`HTTP ${res.statusCode} for ${url}`));
          return;
        }
        const tmp = `${dest}.part`;
        const out = fs.createWriteStream(tmp, {mode: 0o755});
        res.pipe(out);
        out.on('finish', () => out.close(() => {
          fs.renameSync(tmp, dest);
          resolve(dest);
        }));
        out.on('error', reject);
      })
      .on('error', reject);
  });
}

async function resolveBinary(info = platformInfo()) {
  const found = info.candidates.find((p) => fs.existsSync(p));
  if (found) return found;
  fs.mkdirSync(info.cacheDir, {recursive: true});
  process.stderr.write(`chart-live: downloading ${info.artifact} v${pkg.version}...\n`);
  return download(info.url, info.cached);
}

async function main() {
  let bin;
  try {
    bin = await resolveBinary();
  } catch (err) {
    process.stderr.write(
      `chart-live: no binary for ${process.platform}-${process.arch} (${err.message}).\n` +
        'Build one with `cargo install --path crates/chart-cli` or set CHART_LIVE_BIN.\n',
    );
    process.exit(1);
  }
  const res = spawnSync(bin, process.argv.slice(2), {stdio: 'inherit'});
  process.exit(res.status === null ? 1 : res.status);
}

if (require.main === module) {
  main();
}

module.exports = {platformInfo, resolveBinary};
