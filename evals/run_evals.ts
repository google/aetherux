#!/usr/bin/env -S node --experimental-strip-types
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

import * as path from 'node:path';
import {fileURLToPath} from 'node:url';
import {parseCliArgs, runEvalSuite} from './src/cli.ts';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const REPO_ROOT = path.resolve(__dirname, '..');

async function main(): Promise<void> {
  const options = parseCliArgs(process.argv.slice(2), REPO_ROOT);
  const summaries = await runEvalSuite(REPO_ROOT, options);
  if (options.arm === 'smoke') {
    const allPassed = summaries.every(
      (s) => s.stages.plusRepairAndFit.overallPassRatePct === 100,
    );
    if (!allPassed) {
      process.exitCode = 1;
    }
  }
}

main().catch((err) => {
  console.error('❌ Aether Evals failed:', err);
  process.exit(1);
});
