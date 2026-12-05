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

// `aether-mcp`: the `@aetherux/mcp` command. Runs the platform's
// `aether_render` binary (from the `@aetherux/mcp-<os>-<cpu>` optional
// dependency) with the fonts and native render harnesses this package ships.
//
//   npx -y @aetherux/mcp                           # MCP stdio server
//   npx @aetherux/mcp render Card.swift -o card.png
//   npx @aetherux/mcp fit --input Card.kt --golden mock.png --standalone

'use strict';

const childProcess = require('child_process');
const fs = require('fs');
const path = require('path');

const ROOT = path.join(__dirname, '..');
const SCOPE_PREFIX = '@aetherux/mcp-';
const SUBCOMMANDS = ['fit', 'fix', 'inspect', 'mcp', 'doctor', 'fonts'];

const USAGE = `Usage: aether-mcp <command> [options]

Compile, validate, render, fit and fix SwiftUI, Jetpack Compose, Flutter and React
components, from the command line or a coding agent (MCP).

Commands:
  render <file> -o <out.png>   Render a .swift / .kt / .dart / .tsx / .jsx component to PNG
  fit --input <file> --golden <mock.png> [--renderer <name>]
                               Tune numeric style literals to match a design mock
  fix --input <file>           Apply the compiler's machine-applicable fixes
  inspect <mock.png>           Measure a design mock (boxes, colors, type sizes)
  mcp                          Start the MCP stdio server (the default with no command
                               when stdin is not a terminal, as when an agent runs it)
  doctor [--json]              Check fonts and the native renderers fit can use
  fonts [list|install <pack>]  List or install optional font packs (cjk, emoji)
  version                      Print the version

Add --standalone to render, fit and fix for apps that do not use the Aether runtime.
Run '<command> --help' for a command's options.`;

/**
 * The machine's `<os>-<cpu>` release target name.
 * @return {string}
 */
function platformKey() {
  return `${process.platform}-${process.arch}`;
}

/**
 * The `<os>-<cpu>` targets this release has binaries for (its optional
 * dependencies).
 * @return {!Array<string>}
 */
function supportedPlatforms() {
  try {
    const pkg =
        JSON.parse(fs.readFileSync(path.join(ROOT, 'package.json'), 'utf8'));
    return Object.keys(pkg.optionalDependencies || {})
        .filter((name) => name.startsWith(SCOPE_PREFIX))
        .map((name) => name.slice(SCOPE_PREFIX.length));
  } catch (e) {
    return [];
  }
}

/**
 * The path of this platform's `aether_render` binary; exits when it is missing.
 * @return {string}
 */
function findBinary() {
  if (process.env.AETHER_RENDER_BIN) {
    return process.env.AETHER_RENDER_BIN;
  }
  const key = platformKey();
  const PLATFORMS = supportedPlatforms();
  if (!PLATFORMS.includes(key)) {
    fail(
        `@aetherux/mcp has no binary for ${key} (supported: ${
            PLATFORMS.join(', ')}).` +
            ' On Windows, run it inside WSL.',
    );
  }
  let pkgJson;
  try {
    pkgJson =
        require.resolve(`${SCOPE_PREFIX}${key}/package.json`, {paths: [ROOT]});
  } catch (e) {
    fail(
        `${SCOPE_PREFIX}${
            key} is not installed. It is an optional dependency of` +
            ' @aetherux/mcp: reinstall without --no-optional / --omit=optional.',
    );
  }
  const bin = path.join(path.dirname(pkgJson), 'bin', 'aether_render');
  if (!fs.existsSync(bin)) {
    fail(`${bin} is missing: reinstall @aetherux/mcp.`);
  }
  return bin;
}

/**
 * Prints `message` to stderr and exits with status 1.
 * @param {string} message
 */
function fail(message) {
  process.stderr.write(`aether-mcp: ${message}\n`);
  process.exit(1);
}

/**
 * This package's version.
 * @return {string}
 */
function version() {
  try {
    return JSON.parse(fs.readFileSync(path.join(ROOT, 'version.json'), 'utf8'))
        .version;
  } catch (e) {
    return require(path.join(ROOT, 'package.json')).version;
  }
}

/**
 * Runs the command in `argv` and returns its exit status.
 * @param {!Array<string>} argv The arguments after the script name.
 * @return {number}
 */
function main(argv) {
  let [command, ...rest] = argv;
  // With no command, a coding agent launching the MCP server (stdin is a pipe)
  // gets it, so the MCP config is just `npx -y @aetherux/mcp`; a person at a
  // terminal gets the usage.
  if (!command && !process.stdin.isTTY) {
    command = 'mcp';
  }
  if (!command || command === 'help' || command === '--help' ||
      command === '-h') {
    process.stdout.write(`${USAGE}\n`);
    return 0;
  }
  if (command === 'version' || command === '--version' || command === '-v') {
    process.stdout.write(`aether-mcp ${version()}\n`);
    return 0;
  }
  let args;
  if (command === 'render') {
    args = rest;
  } else if (SUBCOMMANDS.includes(command)) {
    args = [command, ...rest];
  } else {
    process.stderr.write(
        `aether-mcp: unknown command '${command}'\n\n${USAGE}\n`);
    return 1;
  }
  const env = {...process.env};
  env.AETHER_FONTS_DIR =
      env.AETHER_FONTS_DIR || path.join(ROOT, 'lib', 'fonts');
  env.AETHER_HARNESS_DIR =
      env.AETHER_HARNESS_DIR || path.join(ROOT, 'lib', 'harnesses');
  env.AETHER_VERSION_JSON =
      env.AETHER_VERSION_JSON || path.join(ROOT, 'version.json');
  const res =
      childProcess.spawnSync(findBinary(), args, {stdio: 'inherit', env});
  if (res.error) {
    fail(res.error.message);
  }
  if (res.signal) {
    process.kill(process.pid, res.signal);
  }
  return res.status === null ? 1 : res.status;
}

process.exitCode = main(process.argv.slice(2));
