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
 * Post-publish external-consumer smoke test for Aether's npm packages:
 *   - `@aetherux/mcp` (exports/bin, `doctor --json`, MCP stdio round-trip)
 *   - `@aetherux/d3-live` (exports, `tsc --noEmit`, `esbuild` bundle)
 *   - `mermaid-live` (exports, `tsc --noEmit`, `esbuild` bundle)
 *   - `chart-live` (exports/bin, `chart-live --help`)
 *
 * Installs into an isolated scratch directory with clean HOME/NPM_CONFIG_CACHE
 * and stripped GitHub/local override env vars.
 */

import {execFileSync, spawn} from 'node:child_process';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';

const PACKAGES = [
  '@aetherux/mcp',
  '@aetherux/d3-live',
  'mermaid-live',
  'chart-live',
];

const SUBPATHS = [
  '@aetherux/d3-live',
  '@aetherux/d3-live/element',
  'mermaid-live',
  'mermaid-live/element',
];

const SAMPLE_TSX = [
  'export default function Greeting() {',
  '  return (',
  '    <div style={{ padding: 16, backgroundColor: "#FFFFFF" }}>',
  '      <h1 style={{ fontSize: 24, color: "#111827" }}>Hello Aether</h1>',
  '    </div>',
  '  );',
  '}',
  '',
].join('\n');

function parseArgs(argv) {
  let version = 'latest';
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg.startsWith('--version=')) {
      version = arg.slice('--version='.length);
    } else if (arg === '--version' && i + 1 < argv.length) {
      version = argv[++i];
    } else if (arg === '--help' || arg === '-h') {
      console.log('Usage: node tools/testing/verify_npm_consumer.mjs [--version=<ver>]');
      process.exit(0);
    } else {
      throw new Error(`Unknown argument: ${arg}`);
    }
  }
  if (!/^[a-zA-Z0-9._-]+$/.test(version)) {
    throw new Error(`Invalid --version "${version}".`);
  }
  return {version};
}

function collectTargets(node, out) {
  if (typeof node === 'string') {
    out.push(node);
    return;
  }
  if (node && typeof node === 'object') {
    for (const v of Object.values(node)) {
      collectTargets(v, out);
    }
  }
}

function verifyPackageFiles(tmpDir, pkgName) {
  const pkgDir = path.join(tmpDir, 'node_modules', ...pkgName.split('/'));
  const pkg = JSON.parse(fs.readFileSync(path.join(pkgDir, 'package.json'), 'utf8'));
  const targets = [];
  if (pkg.exports) collectTargets(pkg.exports, targets);
  if (pkg.bin) collectTargets(pkg.bin, targets);
  if (typeof pkg.main === 'string') targets.push(pkg.main);
  if (typeof pkg.types === 'string') targets.push(pkg.types);
  const missing = [];
  for (const rel of new Set(targets)) {
    if (rel.includes('*')) continue;
    if (!fs.existsSync(path.join(pkgDir, rel))) {
      missing.push(rel);
    }
  }
  if (missing.length > 0) {
    throw new Error(`${pkgName} missing files referenced in package.json:\n  - ${missing.join('\n  - ')}`);
  }
  console.log(`[ok] ${pkgName}@${pkg.version}: ${new Set(targets).size} package.json target(s) exist.`);
}

async function verifyMcpRoundTrip(mcpBin, tsxPath, cwd, env) {
  const requests = [
    {
      jsonrpc: '2.0',
      id: 1,
      method: 'initialize',
      params: {
        protocolVersion: '2025-03-26',
        capabilities: {},
        clientInfo: {name: 'aether-npm-consumer-smoke', version: '0.0.1'},
      },
    },
    {jsonrpc: '2.0', id: 2, method: 'tools/list'},
    {
      jsonrpc: '2.0',
      id: 3,
      method: 'tools/call',
      params: {name: 'aether_render', arguments: {path: tsxPath, standalone: true}},
    },
  ];

  await new Promise((resolve, reject) => {
    const child = spawn(process.execPath, [mcpBin, 'mcp'], {
      cwd,
      env,
      stdio: ['pipe', 'pipe', 'pipe'],
    });
    const responses = new Map();
    let stdoutBuf = '';
    let stderrBuf = '';
    let settled = false;

    const finish = (err) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      try {
        child.kill();
      } catch {
        // ignore
      }
      if (err) reject(err);
      else resolve();
    };

    const timer = setTimeout(() => {
      finish(
        new Error(
          `MCP stdio smoke test timed out (got ids: ${[...responses.keys()].join(', ')}).\nstderr: ${stderrBuf}`,
        ),
      );
    }, 30_000);

    child.stderr.on('data', (c) => {
      stderrBuf += c.toString('utf8');
    });
    child.on('error', (err) => finish(err));
    child.on('exit', (code) => {
      if (!settled && responses.size < 3) {
        finish(
          new Error(
            `MCP server exited early (code=${code}) after ${responses.size}/3 responses.\nstderr: ${stderrBuf}`,
          ),
        );
      }
    });
    child.stdout.on('data', (c) => {
      stdoutBuf += c.toString('utf8');
      let nl;
      while ((nl = stdoutBuf.indexOf('\n')) !== -1) {
        const line = stdoutBuf.slice(0, nl).trim();
        stdoutBuf = stdoutBuf.slice(nl + 1);
        if (!line) continue;
        try {
          const msg = JSON.parse(line);
          if (msg && typeof msg.id !== 'undefined') responses.set(msg.id, msg);
        } catch (err) {
          finish(new Error(`Invalid JSON from MCP server: ${line}\n${err}`));
          return;
        }
      }
      if (responses.has(1) && responses.has(2) && responses.has(3)) {
        try {
          const tools = (responses.get(2).result?.tools ?? []).map((t) => t.name);
          if (!tools.includes('aether_render') || !tools.includes('aether_validate')) {
            throw new Error(`MCP tools/list missing core tools: ${tools.join(', ')}`);
          }
          const r3 = responses.get(3);
          if (r3.result?.isError) {
            throw new Error(`MCP aether_render returned error: ${JSON.stringify(r3)}`);
          }
          console.log(`[ok] @aetherux/mcp stdio round-trip passed (${tools.length} tools).`);
          finish();
        } catch (err) {
          finish(err);
        }
      }
    });

    child.stdin.write(requests.map((r) => JSON.stringify(r)).join('\n') + '\n');
    child.stdin.end();
  });
}

async function main() {
  const {version} = parseArgs(process.argv.slice(2));
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'aether-npm-consumer-'));
  try {
    const tmpHome = path.join(tmpDir, 'home');
    const tmpCache = path.join(tmpDir, 'npm-cache');
    fs.mkdirSync(tmpHome, {recursive: true});
    fs.mkdirSync(tmpCache, {recursive: true});

    const env = {
      ...process.env,
      HOME: tmpHome,
      USERPROFILE: tmpHome,
      XDG_CACHE_HOME: path.join(tmpHome, '.cache'),
      NPM_CONFIG_CACHE: tmpCache,
    };
    for (const k of [
      'GITHUB_TOKEN',
      'GH_TOKEN',
      'AETHER_RENDER_BIN',
      'AETHER_FIT_BIN',
      'AETHER_FIX_BIN',
      'AETHER_OUT_ROOT',
      'AETHER_FONTS_DIR',
      'AETHER_HARNESS_DIR',
      'AETHER_VERSION_JSON',
      'CHART_LIVE_BIN',
    ]) {
      delete env[k];
    }

    fs.writeFileSync(
      path.join(tmpDir, 'package.json'),
      JSON.stringify({name: 'aether-npm-consumer-smoke', private: true, type: 'module'}, null, 2) +
        '\n',
    );

    const specs = PACKAGES.map((p) => `${p}@${version}`);
    const npmCmd = process.platform === 'win32' ? 'npm.cmd' : 'npm';
    console.log(`[info] Installing ${specs.join(' ')} + esbuild + typescript into ${tmpDir}...`);
    execFileSync(
      npmCmd,
      ['install', '--no-audit', '--no-fund', ...specs, 'esbuild', 'typescript'],
      {cwd: tmpDir, env, stdio: 'inherit'},
    );

    for (const pkgName of PACKAGES) {
      verifyPackageFiles(tmpDir, pkgName);
    }

    const importLines = SUBPATHS.map((s, i) => `import * as m${i} from '${s}';`);
    fs.writeFileSync(
      path.join(tmpDir, 'index.ts'),
      [...importLines, `export const loaded = [${SUBPATHS.map((_, i) => `m${i}`).join(', ')}];`, ''].join('\n'),
    );
    fs.writeFileSync(
      path.join(tmpDir, 'tsconfig.json'),
      JSON.stringify(
        {
          compilerOptions: {
            target: 'ES2022',
            module: 'ESNext',
            moduleResolution: 'bundler',
            strict: false,
            noEmit: true,
            skipLibCheck: true,
          },
          include: ['index.ts'],
        },
        null,
        2,
      ) + '\n',
    );

    const binExt = process.platform === 'win32' ? '.cmd' : '';
    execFileSync(path.join(tmpDir, 'node_modules', '.bin', `tsc${binExt}`), ['--noEmit'], {
      cwd: tmpDir,
      env,
      stdio: 'inherit',
    });
    console.log(`[ok] tsc --noEmit passed across ${SUBPATHS.length} subpath imports.`);

    execFileSync(
      path.join(tmpDir, 'node_modules', '.bin', `esbuild${binExt}`),
      [
        'index.ts',
        '--bundle',
        '--format=esm',
        '--platform=browser',
        // mermaid-live/src/wasm.js guards `await import('node:fs/promises')`
        // behind `url.protocol === 'file:'` for Node headless loading.
        '--external:node:fs/promises',
        '--outfile=bundle.mjs',
      ],
      {cwd: tmpDir, env, stdio: 'inherit'},
    );
    console.log(
      `[ok] esbuild bundled ${SUBPATHS.length} subpath imports (${fs.statSync(path.join(tmpDir, 'bundle.mjs')).size} bytes).`,
    );

    const mcpPkg = JSON.parse(
      fs.readFileSync(path.join(tmpDir, 'node_modules', '@aetherux', 'mcp', 'package.json'), 'utf8'),
    );
    const mcpBinRel = typeof mcpPkg.bin === 'string' ? mcpPkg.bin : Object.values(mcpPkg.bin)[0];
    const mcpBin = path.join(tmpDir, 'node_modules', '@aetherux', 'mcp', mcpBinRel);
    const doctorOut = execFileSync(process.execPath, [mcpBin, 'doctor', '--json'], {
      cwd: tmpDir,
      env,
      encoding: 'utf8',
    });
    const doctorJson = JSON.parse(doctorOut);
    if (!doctorJson.fonts?.bundled) {
      throw new Error(`@aetherux/mcp doctor did not report bundled fonts: ${doctorOut.trim()}`);
    }
    console.log('[ok] @aetherux/mcp doctor --json reports bundled fonts.');

    const tsxPath = path.join(tmpDir, 'Greeting.tsx');
    fs.writeFileSync(tsxPath, SAMPLE_TSX);
    await verifyMcpRoundTrip(mcpBin, tsxPath, tmpDir, env);

    const chartPkg = JSON.parse(
      fs.readFileSync(path.join(tmpDir, 'node_modules', 'chart-live', 'package.json'), 'utf8'),
    );
    const chartBinRel =
      typeof chartPkg.bin === 'string' ? chartPkg.bin : Object.values(chartPkg.bin)[0];
    const chartBin = path.join(tmpDir, 'node_modules', 'chart-live', chartBinRel);
    execFileSync(process.execPath, [chartBin, '--help'], {cwd: tmpDir, env, stdio: 'pipe'});
    console.log('[ok] chart-live --help succeeded.');

    console.log(`\n[PASS] External npm consumer verification succeeded for version ${version}.`);
  } finally {
    fs.rmSync(tmpDir, {recursive: true, force: true});
  }
}

main().catch((err) => {
  console.error(`[FAIL] ${err instanceof Error ? err.message : String(err)}`);
  process.exit(1);
});
