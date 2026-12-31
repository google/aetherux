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

import * as crypto from 'node:crypto';
import * as fs from 'node:fs';
import * as path from 'node:path';
import type {
  Arm,
  Dialect,
  EvalTask,
  PromptContextMetadata,
  PromptDocSource,
  StageOutcome,
  Track,
} from './types.ts';

/** Human-readable display label for each supported Aether UI dialect. */
export const DIALECT_LABEL: Record<Dialect, string> = {
  kt: 'Compose',
  swift: 'SwiftUI',
  jsx: 'JSX',
  dart: 'Flutter',
};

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

function readRequiredPublicDoc(repoRoot: string, relPath: string): {
  content: string;
  source: PromptDocSource;
} {
  const fullPath = path.join(repoRoot, relPath);
  if (!fs.existsSync(fullPath)) {
    throw new Error(
      `Missing public documentation file required for eval prompt: ${relPath} (looked in ${fullPath}).`,
    );
  }
  const content = fs.readFileSync(fullPath, 'utf8');
  return {
    content,
    source: {
      path: relPath,
      sha256: crypto.createHash('sha256').update(content, 'utf8').digest('hex'),
      bytes: Buffer.byteLength(content, 'utf8'),
    },
  };
}

function loadSkillMarkdown(repoRoot: string, skillDirName: string): string {
  return readRequiredPublicDoc(repoRoot, path.join('skills', skillDirName, 'SKILL.md')).content;
}

/** Returns SHA-256 metadata for all public docs injected for `(dialect, arm, tracks)`. */
export function collectPromptContext(
  repoRoot: string,
  dialect: Dialect,
  arm: Arm,
  tracks: ReadonlyArray<Track>,
): PromptContextMetadata {
  if (arm === 'vanilla' || arm === 'smoke') {
    return {arm, sources: []};
  }
  if (arm === 'llms-txt') {
    return {arm, sources: [readRequiredPublicDoc(repoRoot, 'llms.txt').source]};
  }
  if (arm === 'readme') {
    return {arm, sources: [readRequiredPublicDoc(repoRoot, 'README.md').source]};
  }
  const skillPrefix = DIALECT_SKILL_PREFIX[dialect];
  const relPaths = new Set<string>();
  const effectiveTracks: ReadonlyArray<Track> = tracks.length > 0 ? tracks : ['p2c', 'd2c'];
  for (const track of effectiveTracks) {
    const folder =
      track === 'p2c'
        ? `aether_${skillPrefix}_genui`
        : `aether_${skillPrefix}_design_to_code`;
    relPaths.add(path.join('skills', folder, 'SKILL.md'));
  }
  const sources = [...relPaths]
    .sort()
    .map((rel) => readRequiredPublicDoc(repoRoot, rel).source);
  return {arm, sources};
}

const DIALECT_SKILL_PREFIX: Record<Dialect, string> = {
  kt: 'compose',
  swift: 'swiftui',
  jsx: 'jsx',
  dart: 'flutter',
};

/**
 * Appended to the system prompt with `--standalone`: the code goes into an ordinary app with no
 * Aether runtime, so it may use only the platform's own APIs.
 */
export const STANDALONE_SYSTEM_SUFFIX: Record<Dialect, string> = {
  kt: [
    'Standalone target: this composable goes into an ordinary Android app that does NOT use Aether.',
    '- Use only Jetpack Compose / Material 3 / AndroidX APIs and imports: no `com.google.aetherux` imports, no `@Screen`, no `DestructiveButton`, `Form`, `Video`, `Modifier.borderDashed` or other Aether extensions.',
  ].join('\n'),
  swift: [
    'Standalone target: this view goes into an ordinary iOS app that does NOT use Aether.',
    '- Use only SwiftUI and Foundation APIs: no `@Screen`, no `Aether*` types, no `Color(hex:)` (use `Color(red:green:blue:)`), no `.buttonStyle(.primary)` (use `.borderedProminent`), no `Badge`, `FlowLayout`, `Svg*`, or `DataTable`.',
  ].join('\n'),
  jsx: [
    'Standalone target: this component goes into an ordinary React app that does NOT use Aether.',
    "- Import every hook from `react` (`import { useState } from 'react';`) and every component you use; use DOM elements (`<div>`, `<span>`, `<button>`, `<input>`) with styles. No `<VStack>`/`<HStack>`/`<Text>` primitives without an import, no `@aether/*` imports, no `Aether` global, `aria-label` instead of `a11yLabel`.",
  ].join('\n'),
  dart: [
    'Standalone target: this widget goes into an ordinary Flutter app that does NOT use Aether.',
    '- Use only `package:flutter` APIs: no `package:aether_flutter/...` imports, no `@Screen`/`@SessionState`/`@Entity` annotations, no `DashedBorder`, `VideoView`, or `context.setLocale`.',
  ].join('\n'),
};

export function buildSystemPrompt(
  repoRoot: string,
  dialect: Dialect,
  arm: Arm,
  track: 'p2c' | 'd2c',
  standalone = false,
): string {
  const base = buildAetherSystemPrompt(repoRoot, dialect, arm, track);
  return standalone ? `${base}\n\n${STANDALONE_SYSTEM_SUFFIX[dialect]}` : base;
}

function buildAetherSystemPrompt(
  repoRoot: string,
  dialect: Dialect,
  arm: Arm,
  track: 'p2c' | 'd2c',
): string {
  if (arm === 'vanilla' || arm === 'smoke') {
    return VANILLA_SYSTEM_PROMPTS[dialect];
  }
  if (arm === 'llms-txt') {
    const doc = readRequiredPublicDoc(repoRoot, 'llms.txt').content;
    return [
      VANILLA_SYSTEM_PROMPTS[dialect],
      '',
      'Follow the public Aether documentation (`llms.txt`) below:',
      doc,
    ].join('\n');
  }
  if (arm === 'readme') {
    const doc = readRequiredPublicDoc(repoRoot, 'README.md').content;
    return [
      VANILLA_SYSTEM_PROMPTS[dialect],
      '',
      'Follow the public Aether documentation (`README.md`) below:',
      doc,
    ].join('\n');
  }
  const skillPrefix = DIALECT_SKILL_PREFIX[dialect];
  const skillFolder =
    track === 'p2c'
      ? `aether_${skillPrefix}_genui`
      : `aether_${skillPrefix}_design_to_code`;
  const skillMd = loadSkillMarkdown(repoRoot, skillFolder);
  return [
    VANILLA_SYSTEM_PROMPTS[dialect],
    '',
    'Follow the Aether UX authoring and layout rules below:',
    skillMd,
  ].join('\n');
}

function buildTutorialWorkspaceContextLines(
  dialect: Dialect,
  task: EvalTask,
): string[] {
  if (!task.id.startsWith('tut_')) {
    return [];
  }
  const commonAssets =
    '- Pre-staged workspace assets: `/images/aetherux_logo_black.svg`, `/images/bath.png`, `/images/brighton.png`, `/images/oxford.png`, `/resources/initial_feed.json`, `/resources/delta_append.json`, `/resources/delta_update.json`, `/resources/delta_remove.json`, `locales/{en,es,ar,ja}.json`, and screen mock state (`news_feed`, etc.).';
  if (dialect === 'jsx') {
    return [
      '',
      'Pre-Staged AetherUX Tutorial Workspace Context (Option A):',
      '- `TutorialHeader` is available at `./TutorialHeader` (`import TutorialHeader from "./TutorialHeader";`) with props `{ prevPath?: string; nextPath?: string; homePath?: string }`.',
      '- `NativeMapView` is available from `@aether/maps` (`import { NativeMapView } from "@aether/maps";`) and `ThreeLive` from `@aether/three-live` (`import { ThreeLive } from "@aether/three-live";`) when platform-native map or 3D scene views are needed.',
      '- Shared CSS classes from `styles/global.css` (`.tutorial-screen-container`, `.tutorial-card`, `.tutorial-card-surface`, `.tutorial-card-filled`, `.tutorial-title-large`, `.tutorial-section-subtitle`, `.tutorial-body-text`) and CSS custom properties (`var(--color-surface)`, `var(--color-border)`, `var(--color-primary)`, `var(--color-text-primary)`, `var(--color-text-secondary)`) are loaded automatically.',
      commonAssets,
    ];
  }
  if (dialect === 'kt') {
    return [
      '',
      'Pre-Staged AetherUX Tutorial Workspace Context (Option A):',
      '- `@Composable fun TutorialHeader(prevPath: String? = null, nextPath: String? = null, ...)` is pre-staged in the workspace (`import com.google.aetherux.styles.*` for the CSS class modifiers; UI imports come from `androidx.compose.*`).',
      '- Shared `Modifier` CSS class helpers from `styles/global.css` (`.tutorialScreenContainer()`, `.tutorialCard()`, `.tutorialCardSurface()`, `.tutorialCardFilled()`, `.tutorialTitleLarge()`, `.tutorialSectionSubtitle()`, `.tutorialBodyText()`) are available.',
      commonAssets,
    ];
  }
  if (dialect === 'dart') {
    return [
      '',
      'Pre-Staged AetherUX Tutorial Workspace Context (Option A):',
      '- `TutorialHeader({this.prevPath, this.nextPath})` and `TutorialCard({required this.child, ...})` are pre-staged in the workspace (`import "tutorial_header.dart";`, `import "global.dart";`).',
      commonAssets,
    ];
  }
  return [
    '',
    'Pre-Staged AetherUX Tutorial Workspace Context (Option A):',
    '- `TutorialHeader(prevPath: ..., nextPath: ...)` and `TutorialCard { ... }` are pre-staged in the workspace alongside `AetherTheme.colors` and `View` CSS modifier helpers (`.tutorialScreenContainer()`, `.tutorialCard()`, `.tutorialCardSurface()`, `.tutorialCardFilled()`, `.tutorialTitleLarge()`, `.tutorialSectionSubtitle()`, `.tutorialBodyText()`).',
    commonAssets,
  ];
}

export function buildTaskUserPrompt(
  repoRoot: string,
  task: EvalTask,
  dialect: Dialect,
  arm: Arm,
): {promptText: string; imagePaths: string[]} {
  const ext = DIALECT_EXTENSION[dialect];
  const fence = DIALECT_FENCE[dialect];
  const tasksBaseDir =
    task.tasksBaseDir || path.join(repoRoot, 'evals', 'tasks');
  const tutorialContextLines = buildTutorialWorkspaceContextLines(
    dialect,
    task,
  );

  if (task.track === 'p2c') {
    const stepsPath = path.join(tasksBaseDir, 'prompt_to_code', task.stepsFile);
    const stepsContent = fs.existsSync(stepsPath)
      ? fs.readFileSync(stepsPath, 'utf8').trim()
      : '';
    const promptLines = [
      `Task ID: ${task.id} (${task.title})`,
      `Target Dialect: ${DIALECT_LABEL[dialect]} (${ext})`,
      `Target Viewport: ${task.viewport}dp (density ${task.density}x)`,
      '',
      'Specification:',
      task.prompt,
      ...tutorialContextLines,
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
  const taskDir = path.join(tasksBaseDir, 'design_to_code', task.slug);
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
    `Target Dialect: ${DIALECT_LABEL[dialect]} (${ext})`,
    `Target Viewport: ${task.viewport}dp (density ${task.density}x)`,
    '',
    task.prompt,
    ...tutorialContextLines,
  ];

  if (stepsContent) {
    lines.push(
      '',
      'Interactive Steps (`steps.txt`):',
      '```text',
      stepsContent,
      '```',
      'Each step finds its target by visible text, accessibility label, or (for `type "<target>" "<text>"`) an input\'s placeholder or label, matched exactly as written in the step. Use these strings verbatim, even where the mock clips them.',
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

/** One image attached to a repair turn, and what it shows. */
export interface RepairImage {
  path: string;
  label: string;
}

/**
 * The images a repair turn shows the model, in order: the task's own images (a design's visible
 * mocks, and its annotated mock for the guided arm), then what the previous code rendered
 * (`captures/initial.png`, `captures/step_1.png`), then, for a design, where each render differs
 * from its mock (`*_diff.png`). The holdout render and its diff are never attached: the holdout
 * mock stays unseen. `capturesDir` is `null` when the code did not render.
 */
export function repairImages(
  taskImagePaths: string[],
  capturesDir: string | null,
  track: 'p2c' | 'd2c',
): RepairImage[] {
  const out: RepairImage[] = taskImagePaths.map((p) => ({
    path: p,
    label: p.endsWith('initial.annotated.png')
      ? 'target mock, annotated'
      : `target mock \`${path.basename(p)}\``,
  }));
  if (capturesDir === null) {
    return out;
  }
  for (const name of ['initial', 'step_1']) {
    const render = path.join(capturesDir, `${name}.png`);
    if (fs.existsSync(render)) {
      out.push({path: render, label: `your current render \`${name}.png\``});
    }
  }
  if (track === 'd2c') {
    for (const name of ['initial', 'step_1']) {
      const diff = path.join(capturesDir, `${name}_diff.png`);
      if (fs.existsSync(diff)) {
        out.push({
          path: diff,
          label: `where your \`${name}.png\` differs from its mock`,
        });
      }
    }
  }
  return out;
}

export function buildRepairPrompt(
  task: EvalTask,
  dialect: Dialect,
  previousCode: string,
  outcome: StageOutcome,
  appliedFixCodes: string[] = [],
  attachedImages: RepairImage[] = [],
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
    (d) =>
      !d.severity ||
      ['ERROR', 'FATAL', 'WARNING'].includes(String(d.severity).toUpperCase()),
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
          `Visual Similarity vs Target Mocks: min=${outcome.minSimilarityPct.toFixed(2)}%${
            outcome.minAlignedSimilarityPct != null
              ? ` (aligned=${outcome.minAlignedSimilarityPct.toFixed(2)}%)`
              : ''
          } (threshold=${threshold.toFixed(1)}%)`,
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

  const goldenFindingsText =
    task.track === 'd2c' && (outcome.goldenFindings?.length ?? 0) > 0
      ? [
          '### Scene-to-Golden Calibration Findings',
          ...(outcome.goldenFindings ?? []).map((f) => `- ${f}`),
        ].join('\n')
      : '';

  // Rely on the compiler/audit diagnostics' own `suggested_fix` strings rather
  // than hardcoded eval-only repair hints, so repair runs measure what real
  // users and agents see.
  const imagesSection =
    attachedImages.length > 0
      ? [
          '### Attached Images',
          ...attachedImages.map((img, i) => `${i + 1}. ${img.label}`),
          'Compare your render with the target (or, without a mock, with the task) and fix what differs or overflows.',
        ].join('\n')
      : '';

  return [
    `Your previous ${DIALECT_LABEL[dialect]} (${DIALECT_EXTENSION[dialect]}) implementation for task "${task.id}" did not pass all verification checks.`,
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
    goldenFindingsText ? `\n${goldenFindingsText}` : '',
    imagesSection ? `\n${imagesSection}` : '',
    '',
    '### Previous Code',
    `\`\`\`${fence}`,
    previousCode.trim(),
    '```',
    '',
    task.track === 'd2c'
      ? `Fix all compiler diagnostics, interactive step failures, and layout audit violations, and match every mock at ${threshold.toFixed(1)}% similarity or better: a design passes only when all of these hold. Return ONLY the complete corrected \`\`\`${fence} ... \`\`\` code block.`
      : `Fix all compiler diagnostics, interactive step failures, and layout audit violations: the task passes only when all of these hold. Return ONLY the complete corrected \`\`\`${fence} ... \`\`\` code block.`,
  ]
    .filter(Boolean)
    .join('\n');
}
