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

// AetherUX TSX-to-Preact JS Compiler Helper
// Location: server/src/compiler_helper.js
import ts from 'typescript';
import fs from 'fs';
import path from 'path';

function main() {
  const args = process.argv.slice(2);
  if (args.length < 2) {
    console.error("Usage: node compiler_helper.js <input_file.tsx> <output_file.js>");
    process.exit(1);
  }

  const inputPath = args[0];
  const outputPath = args[1];

  try {
    const tsxCode = fs.readFileSync(inputPath, 'utf8');
    const result = ts.transpileModule(tsxCode, {
      compilerOptions: {
        target: ts.ScriptTarget.ES2022,
        module: ts.ModuleKind.ESNext,
        jsx: ts.JsxEmit.React,
        jsxFactory: 'h',
        jsxFragmentFactory: 'Fragment',
      }
    });

    // Ensure parent directories exist for the output file
    const parentDir = path.dirname(outputPath);
    if (!fs.existsSync(parentDir)) {
      fs.mkdirSync(parentDir, { recursive: true });
    }

    fs.writeFileSync(outputPath, result.outputText, 'utf8');
    console.log(`[CompilerHelper] Successfully compiled ${inputPath} -> ${outputPath}`);
  } catch (err) {
    console.error(`[CompilerHelper Error] Compilation failed: ${err.message}`);
    process.exit(1);
  }
}

main();
