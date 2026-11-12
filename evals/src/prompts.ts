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

import * as fs from 'node:fs';
import * as path from 'node:path';
import type {Arm, Dialect, EvalTask, StageOutcome} from './types.ts';

export const DIALECT_EXTENSION: Record<Dialect, string> = {
  kt: '.kt',
  swift: '.swift',
  jsx: '.tsx',
  dart: '.dart',
};

export const DIALECT_FENCE: Record<Dialect, string> = {
  kt: 'kotlin',
  swift: 'swift',
  jsx: 'tsx',
  dart: 'dart',
};

export const VANILLA_SYSTEM_PROMPTS: Record<Dialect, string> = {
  kt: [
    'You are an expert Android Jetpack Compose UI engineer.',
    'Return a single self-contained `.kt` file defining a `@Composable fun Component()` entrypoint.',
    'Requirements:',
    '- Use idiomatic Jetpack Compose primitives (`Column`, `Row`, `Box`, `Text`, `Button`, `Modifier`, `remember`, `mutableStateOf`).',
    '- Ensure every interactive control has a clear text label and wired `clickable` or `onClick` handler.',
    '- Do not depend on external third-party libraries.',
    '- Return ONLY the code inside a ```kotlin ... ``` fenced block.',
  ].join('\n'),
  swift: [
    'You are an expert Apple SwiftUI UI engineer.',
    'Return a single self-contained `.swift` file importing `SwiftUI` and defining a `struct Component: View` with `var body: some View`.',
    'Requirements:',
    '- Use idiomatic SwiftUI primitives (`VStack`, `HStack`, `ZStack`, `Text`, `Button`, `ForEach`, `Canvas`, `@State`, postfix `.padding(...)`, `.frame(...)`, `.background(...)`, `.clipShape(...)` modifiers).',
    '- Ensure every interactive control has a clear text label and wired `Button` action or `.onTapGesture` closure.',
    '- Do not import `UIKit`, `AppKit`, `Combine`, or third-party Swift packages.',
    '- Return ONLY the code inside a ```swift ... ``` fenced block.',
  ].join('\n'),
  jsx: [
    'You are an expert React TypeScript UI engineer.',
    'Return a single self-contained `.tsx` file exporting a default React functional component (`export default function Component()`).',
    'Requirements:',
    '- Use standard React hooks (`useState`) and semantic HTML/JSX or flexbox inline styles.',
    '- Ensure every interactive control has a clear text label and wired click/tap handler.',
    '- Do not import external third-party npm component libraries.',
    '- Return ONLY the code inside a ```tsx ... ``` fenced block.',
  ].join('\n'),
  dart: [
    'You are an expert Flutter Dart UI engineer.',
    'Return a single self-contained `.dart` file defining a `StatelessWidget` or `StatefulWidget` with a `Widget build(BuildContext context)` method.',
    'Requirements:',
    '- Use idiomatic Flutter widgets (`Column`, `Row`, `Container`, `Padding`, `Expanded`, `Text`, `Text.rich`, `GestureDetector`, `ElevatedButton`, `Icon`, `CustomPaint`, `setState`).',
    '- Ensure every interactive control has a clear text label and wired `onTap` or `onPressed` callback.',
    '- Do not depend on external pub.dev packages.',
    '- Return ONLY the code inside a ```dart ... ``` fenced block.',
  ].join('\n'),
};

function loadSkillMarkdown(repoRoot: string, skillDirName: string): string {
  const skillPath = path.join(repoRoot, 'skills', skillDirName, 'SKILL.md');
  if (fs.existsSync(skillPath)) {
    return fs.readFileSync(skillPath, 'utf8');
  }
  return '';
}

export function buildSystemPrompt(
  repoRoot: string,
  dialect: Dialect,
  arm: Arm,
  track: 'p2c' | 'd2c',
): string {
  if (arm === 'vanilla' || arm === 'smoke') {
    return VANILLA_SYSTEM_PROMPTS[dialect];
  }
  const skillFolder =
    track === 'p2c'
      ? `aether_${dialect}_genui`
      : `aether_${dialect}_design_to_code`;
  const skillMd = loadSkillMarkdown(repoRoot, skillFolder);
  return [
    VANILLA_SYSTEM_PROMPTS[dialect],
    '',
    'Follow the Aether UX authoring and layout rules below:',
    skillMd,
  ].join('\n');
}

export function buildTaskUserPrompt(
  repoRoot: string,
  task: EvalTask,
  dialect: Dialect,
  arm: Arm,
): {promptText: string; imagePaths: string[]} {
  const ext = DIALECT_EXTENSION[dialect];
  const fence = DIALECT_FENCE[dialect];

  if (task.track === 'p2c') {
    const stepsPath = path.join(
      repoRoot,
      'evals',
      'tasks',
      'prompt_to_code',
      task.stepsFile,
    );
    const stepsContent = fs.existsSync(stepsPath)
      ? fs.readFileSync(stepsPath, 'utf8').trim()
      : '';
    const promptLines = [
      `Task ID: ${task.id} (${task.title})`,
      `Target Dialect: ${dialect.toUpperCase()} (${ext})`,
      `Target Viewport: ${task.viewport}dp (density ${task.density}x)`,
      '',
      'Specification:',
      task.prompt,
    ];
    if (stepsContent) {
      promptLines.push(
        '',
        'Interactive Verification Script (your UI will be tested against these exact commands):',
        '```text',
        stepsContent,
        '```',
      );
    }
    promptLines.push(
      '',
      'Layout & Accessibility Requirements:',
      `- Must render cleanly inside ${task.viewport}dp with zero node overlaps, zero text clipping, and zero out-of-bounds elements.`,
      `- Output ONLY a single complete \`\`\`${fence} ... \`\`\` code block.`,
    );
    return {promptText: promptLines.join('\n'), imagePaths: []};
  }

  // Design-to-Code (d2c) track
  const taskDir = path.join(
    repoRoot,
    'evals',
    'tasks',
    'design_to_code',
    task.slug,
  );
  const stepsPath = path.join(taskDir, task.stepsFile);
  const stepsContent = fs.existsSync(stepsPath)
    ? fs.readFileSync(stepsPath, 'utf8').trim()
    : '';
  const imagePaths: string[] = [];
  for (const relMock of task.visibleMocks) {
    const p = path.join(taskDir, relMock);
    if (fs.existsSync(p)) {
      imagePaths.push(p);
    }
  }

  const lines = [
    `Design-to-Code Task: ${task.id} (${task.title})`,
    `Target Dialect: ${dialect.toUpperCase()} (${ext})`,
    `Target Viewport: ${task.viewport}dp (density ${task.density}x)`,
    '',
    task.prompt,
  ];

  if (stepsContent) {
    lines.push(
      '',
      'Interactive Steps (`steps.txt`):',
      '```text',
      stepsContent,
      '```',
    );
  }

  if (arm === 'guided') {
    const calibrationPath = path.join(taskDir, 'inspect', 'CALIBRATION.md');
    const specPath = path.join(taskDir, 'inspect', 'SPEC.md');
    const annotatedPng = path.join(taskDir, 'inspect', 'initial.annotated.png');
    if (fs.existsSync(annotatedPng)) {
      imagePaths.push(annotatedPng);
    }
    if (fs.existsSync(calibrationPath)) {
      lines.push(
        '',
        'Aether Inspect Calibration Reference:',
        fs.readFileSync(calibrationPath, 'utf8').trim(),
      );
    } else if (fs.existsSync(specPath)) {
      lines.push(
        '',
        'Aether Inspect Extracted Spec (`inspect/SPEC.md`):',
        fs.readFileSync(specPath, 'utf8').trim(),
      );
    }
  }

  lines.push(
    '',
    `Return ONLY a single self-contained \`\`\`${fence} ... \`\`\` code block.`,
  );

  return {promptText: lines.join('\n'), imagePaths};
}

export function buildRepairPrompt(
  task: EvalTask,
  dialect: Dialect,
  previousCode: string,
  outcome: StageOutcome,
  appliedFixCodes: string[] = [],
): string {
  const fence = DIALECT_FENCE[dialect];
  const appliedFixText =
    appliedFixCodes.length > 0
      ? [
          '### Already Fixed Mechanically',
          `\`aether fix\` already applied ${appliedFixCodes.length} compiler-prescribed edit(s) (${[
            ...new Set(appliedFixCodes),
          ].join(
            ', ',
          )}) to the code below. Keep them; the findings listed here are what remains.`,
          '',
        ].join('\n')
      : '';
  const actionableDiagnostics = outcome.compilerDiagnostics.filter(
    (d) => !d.severity || d.severity === 'ERROR' || d.severity === 'WARNING',
  );
  const diagnosticsText =
    actionableDiagnostics.length > 0
      ? actionableDiagnostics
          .map(
            (d) =>
              `- [${d.code}] (${d.severity}) Line ${d.line}:${d.column}: ${d.message}${
                d.suggestion ? ` Fix: ${d.suggestion}` : ''
              }`,
          )
          .join('\n')
      : 'None (compiled cleanly).';

  const scriptErrorsText =
    outcome.scriptErrors.length > 0
      ? outcome.scriptErrors.map((e) => `- ${e}`).join('\n')
      : 'None.';

  const auditText =
    outcome.auditFindings.length > 0
      ? outcome.auditFindings.map((f) => `- ${f}`).join('\n')
      : outcome.auditClean
        ? '0 layout violations.'
        : `${outcome.auditViolations} layout violation(s) detected.`;

  const threshold =
    task.track === 'd2c' ? (task.passThresholdPct ?? 90.0) : 90.0;
  const similarityFeedback =
    task.track === 'd2c' && outcome.minSimilarityPct !== null
      ? [
          `Visual Similarity vs Target Mocks: min=${outcome.minSimilarityPct.toFixed(2)}% (threshold=${threshold.toFixed(1)}%)`,
          outcome.initialSimilarityPct !== null
            ? `- initial.png similarity: ${outcome.initialSimilarityPct.toFixed(2)}%`
            : '',
          outcome.interactiveSimilarityPct !== null
            ? `- step_1.png similarity: ${outcome.interactiveSimilarityPct.toFixed(2)}%`
            : '',
        ]
          .filter(Boolean)
          .join('\n')
      : '';

  const hasOverflowOrClip = outcome.auditFindings.some(
    (f) =>
      f.includes('[AE6103]') ||
      f.includes('[AE6104]') ||
      f.includes('[AE6105]') ||
      f.includes('[AE6202]') ||
      f.includes('[AE6101]'),
  );
  const hasIdenticalStep = outcome.scriptErrors.some((e) =>
    e.includes('identical to initial.png'),
  );
  const repairHints: string[] = [];
  if (hasOverflowOrClip) {
    repairHints.push(
      '- **Layout & Clipping Hints**: For `[AE6103]`/`[AE6104]`/`[AE6105]` overflow or clipping, reduce container padding/gaps/font-sizes, make long vertical lists scrollable (`overflowY: "auto"` / `verticalScroll` / `ScrollView` / `SingleChildScrollView` / `ListView`), avoid combining horizontal `.offset(x = ...)` with `.fillMaxWidth()` / `.frame(maxWidth: .infinity)`, and ensure flexible children in rows/columns can shrink (`flex: 1, minWidth: 0` / `Modifier.weight(1f)` / `.frame(maxWidth: .infinity)` / `Expanded`). For `[AE6202]` overlapping interactive targets, separate sibling buttons or place them in a non-overlapping row/column.',
    );
  }
  if (hasIdenticalStep) {
    repairHints.push(
      '- **Interactivity Hints**: `step_1.png is identical to initial.png` means the interactive tap/drag did not visibly change the rendered UI. Ensure the interactive controls at the target coordinates or matching the target labels are wired to reactive state (`useState` / `remember { mutableStateOf(...) }` / `@State` / `setState`) and that the state change visibly updates the rendered text, selection highlight, or list items.',
    );
  }
  const repairHintsSection =
    repairHints.length > 0
      ? `\n### Targeted Repair Guidance\n${repairHints.join('\n')}`
      : '';

  return [
    `Your previous ${dialect.toUpperCase()} implementation for task "${task.id}" did not pass all verification checks.`,
    '',
    appliedFixText,
    '### Compiler Diagnostics',
    diagnosticsText,
    '',
    `### Interactive Steps (${outcome.stepsPassed}/${outcome.stepsTotal} passed)`,
    scriptErrorsText,
    '',
    '### Layout & Accessibility Audit',
    auditText,
    similarityFeedback
      ? `\n### Pixel Similarity Feedback\n${similarityFeedback}`
      : '',
    repairHintsSection,
    '',
    '### Previous Code',
    `\`\`\`${fence}`,
    previousCode.trim(),
    '```',
    '',
    `Fix all compiler diagnostics, interactive step failures, and layout audit violations. Return ONLY the complete corrected \`\`\`${fence} ... \`\`\` code block.`,
  ]
    .filter(Boolean)
    .join('\n');
}
