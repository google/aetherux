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

import {execFile} from 'node:child_process';
import * as fs from 'node:fs';
import * as path from 'node:path';
import {performance} from 'node:perf_hooks';
import {promisify} from 'node:util';
import type {
  Dialect,
  LlmTurnTelemetry,
  ProviderName,
  ThinkingLevel,
  TokenUsage,
} from './types.ts';

const execFileAsync = promisify(execFile);

export interface GenerateOptions {
  provider: ProviderName;
  model: string;
  systemPrompt: string;
  userPrompt: string;
  imagePaths?: string[];
  thinkingLevel: ThinkingLevel;
  apiKey?: string;
  baseUrl?: string;
  cmdTemplate?: string;
  workDir?: string;
  dialect: Dialect;
}

export interface GenerateResponse {
  rawText: string;
  code: string;
  telemetry: LlmTurnTelemetry;
}

export function emptyTokenUsage(): TokenUsage {
  return {
    inputTokens: 0,
    outputTokens: 0,
    thinkingTokens: 0,
    cachedTokens: 0,
    totalTokens: 0,
  };
}

export function addTokenUsage(a: TokenUsage, b: TokenUsage): TokenUsage {
  return {
    inputTokens: a.inputTokens + b.inputTokens,
    outputTokens: a.outputTokens + b.outputTokens,
    thinkingTokens: a.thinkingTokens + b.thinkingTokens,
    cachedTokens: a.cachedTokens + b.cachedTokens,
    totalTokens: a.totalTokens + b.totalTokens,
  };
}

export function extractCodeBlock(rawText: string, dialect: Dialect): string {
  const trimmed = rawText.trim();
  const langHints =
    dialect === 'jsx'
      ? ['tsx', 'jsx', 'typescript', 'javascript', 'ts', 'js']
      : dialect === 'kt'
        ? ['kotlin', 'kt', 'kts']
        : dialect === 'swift'
          ? ['swift', 'swiftui']
          : ['dart', 'flutter'];

  for (const hint of langHints) {
    const regex = new RegExp(`\`\`\`${hint}\\s*\\n([\\s\\S]*?)\`\`\``, 'i');
    const match = trimmed.match(regex);
    if (match && match[1]?.trim()) {
      return match[1].trim() + '\n';
    }
  }

  const genericFence = trimmed.match(/```[a-zA-Z0-9_-]*\s*\n([\s\S]*?)```/);
  if (genericFence && genericFence[1]?.trim()) {
    return genericFence[1].trim() + '\n';
  }

  const strippedUnclosedFence = trimmed
    .replace(/^```[a-zA-Z0-9_-]*\s*\n/, '')
    .replace(/\n```\s*$/, '');
  return strippedUnclosedFence.trim() + '\n';
}

function readImageBase64(imgPath: string): {mimeType: string; data: string} {
  const bytes = fs.readFileSync(imgPath);
  const ext = path.extname(imgPath).toLowerCase();
  const mimeType =
    ext === '.jpg' || ext === '.jpeg'
      ? 'image/jpeg'
      : ext === '.webp'
        ? 'image/webp'
        : 'image/png';
  return {mimeType, data: bytes.toString('base64')};
}

function thinkingBudgetForLevel(level: ThinkingLevel): number {
  switch (level) {
    case 'minimal':
      return 128;
    case 'low':
      return 1024;
    case 'medium':
      return 4096;
    case 'high':
      return 16384;
  }
}

let nextAllowedRequestTimeMs = 0;
const MIN_REQUEST_INTERVAL_MS = 1200;

async function paceRequest(): Promise<number> {
  const now = performance.now();
  const waitMs = Math.max(0, nextAllowedRequestTimeMs - now);
  nextAllowedRequestTimeMs =
    Math.max(now, nextAllowedRequestTimeMs) + MIN_REQUEST_INTERVAL_MS;
  if (waitMs > 0) {
    await new Promise((r) => setTimeout(r, waitMs));
  }
  return waitMs;
}

async function fetchJsonWithRetry(
  url: string,
  init: RequestInit,
  maxRetries = 12,
): Promise<{
  json: Record<string, unknown>;
  activeMs: number;
  backoffMs: number;
}> {
  let activeMs = 0;
  let backoffMs = 0;

  for (let attempt = 0; attempt <= maxRetries; attempt++) {
    backoffMs += await paceRequest();
    const t0 = performance.now();
    let res: Response;
    try {
      res = await fetch(url, {
        ...init,
        signal: init.signal ?? AbortSignal.timeout(300_000),
      });
    } catch (err) {
      activeMs += performance.now() - t0;
      if (attempt === maxRetries) {
        throw err;
      }
      const waitMs =
        Math.min(20000, 1500 * Math.pow(1.6, attempt)) + Math.random() * 1000;
      const b0 = performance.now();
      await new Promise((r) => setTimeout(r, waitMs));
      backoffMs += performance.now() - b0;
      continue;
    }
    activeMs += performance.now() - t0;

    if (res.ok) {
      const json = (await res.json()) as Record<string, unknown>;
      return {json, activeMs, backoffMs};
    }

    const bodyText = await res.text();
    const retryable = res.status === 429 || res.status >= 500;
    if (!retryable || attempt === maxRetries) {
      throw new Error(
        `HTTP ${res.status} from ${url}: ${bodyText.slice(0, 500)}`,
      );
    }

    const baseWait = Math.min(20000, 1500 * Math.pow(1.6, attempt));
    const jitter = Math.random() * 1000;
    const waitMs = baseWait + jitter;
    const b0 = performance.now();
    await new Promise((r) => setTimeout(r, waitMs));
    backoffMs += performance.now() - b0;
  }

  throw new Error(`Unreachable retry loop for ${url}`);
}

async function callGemini(opts: GenerateOptions): Promise<GenerateResponse> {
  const apiKey = opts.apiKey || process.env.GEMINI_API_KEY;
  if (!apiKey) {
    throw new Error('GEMINI_API_KEY is required when --provider=gemini');
  }
  const rawBaseUrl = (
    opts.baseUrl ||
    process.env.GEMINI_BASE_URL ||
    'https://generativelanguage.googleapis.com/v1beta'
  ).replace(/\/$/, '');
  const baseUrl = rawBaseUrl.endsWith('/v1beta')
    ? rawBaseUrl
    : `${rawBaseUrl}/v1beta`;
  const url = `${baseUrl}/models/${encodeURIComponent(opts.model)}:generateContent?key=${encodeURIComponent(apiKey)}`;

  const parts: Array<Record<string, unknown>> = [{text: opts.userPrompt}];
  for (const imgPath of opts.imagePaths ?? []) {
    if (fs.existsSync(imgPath)) {
      const {mimeType, data} = readImageBase64(imgPath);
      parts.push({inlineData: {mimeType, data}});
    }
  }

  const isGemini3 = opts.model.includes('gemini-3');
  const thinkingConfig = isGemini3
    ? {thinkingLevel: opts.thinkingLevel.toUpperCase()}
    : {thinkingBudget: thinkingBudgetForLevel(opts.thinkingLevel)};

  const payload = {
    systemInstruction: {
      parts: [{text: opts.systemPrompt}],
    },
    contents: [
      {
        role: 'user',
        parts,
      },
    ],
    generationConfig: {
      temperature: 0.2,
      maxOutputTokens: 65536,
      thinkingConfig,
    },
  };

  const {json, activeMs, backoffMs} = await fetchJsonWithRetry(url, {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
      'x-goog-api-key': apiKey,
    },
    body: JSON.stringify(payload),
  });

  const candidates = (json.candidates as Array<Record<string, unknown>>) ?? [];
  const firstContent =
    (candidates[0]?.content as Record<string, unknown>) ?? {};
  const resParts = (firstContent.parts as Array<Record<string, unknown>>) ?? [];
  const rawText = resParts
    .filter((p) => !p.thought && typeof p.text === 'string')
    .map((p) => p.text as string)
    .join('\n');

  const usage = (json.usageMetadata as Record<string, number>) ?? {};
  const inputTokens = usage.promptTokenCount ?? 0;
  const outputTokens = usage.candidatesTokenCount ?? 0;
  const thinkingTokens = usage.thoughtsTokenCount ?? 0;
  const cachedTokens = usage.cachedContentTokenCount ?? 0;
  const totalTokens =
    usage.totalTokenCount ?? inputTokens + outputTokens + thinkingTokens;

  return {
    rawText,
    code: extractCodeBlock(rawText, opts.dialect),
    telemetry: {
      llmMs: activeMs,
      backoffMs,
      tokens: {
        inputTokens,
        outputTokens,
        thinkingTokens,
        cachedTokens,
        totalTokens,
      },
    },
  };
}

async function callOpenAiCompatible(
  opts: GenerateOptions,
): Promise<GenerateResponse> {
  const isOllama = opts.provider === 'ollama';
  const apiKey =
    opts.apiKey || process.env.OPENAI_API_KEY || (isOllama ? 'ollama' : '');
  if (!apiKey && !isOllama) {
    throw new Error('OPENAI_API_KEY is required when --provider=openai');
  }
  const defaultBase = isOllama
    ? 'http://127.0.0.1:11434/v1'
    : 'https://api.openai.com/v1';
  const baseUrl = (
    opts.baseUrl ||
    process.env.OPENAI_BASE_URL ||
    defaultBase
  ).replace(/\/$/, '');
  const url = `${baseUrl}/chat/completions`;

  const userContent: Array<Record<string, unknown>> = [
    {type: 'text', text: opts.userPrompt},
  ];
  for (const imgPath of opts.imagePaths ?? []) {
    if (fs.existsSync(imgPath)) {
      const {mimeType, data} = readImageBase64(imgPath);
      userContent.push({
        type: 'image_url',
        image_url: {url: `data:${mimeType};base64,${data}`},
      });
    }
  }

  const payload: Record<string, unknown> = {
    model: opts.model,
    messages: [
      {role: 'system', content: opts.systemPrompt},
      {role: 'user', content: userContent},
    ],
    temperature: 0.2,
  };

  const {json, activeMs, backoffMs} = await fetchJsonWithRetry(url, {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
      ...(apiKey ? {Authorization: `Bearer ${apiKey}`} : {}),
    },
    body: JSON.stringify(payload),
  });

  const choices = (json.choices as Array<Record<string, unknown>>) ?? [];
  const message = (choices[0]?.message as Record<string, unknown>) ?? {};
  const rawText = typeof message.content === 'string' ? message.content : '';

  const usage = (json.usage as Record<string, unknown>) ?? {};
  const details =
    (usage.completion_tokens_details as Record<string, number>) ?? {};
  const promptDetails =
    (usage.prompt_tokens_details as Record<string, number>) ?? {};
  const inputTokens = Number(usage.prompt_tokens ?? 0);
  const outputTokens = Number(usage.completion_tokens ?? 0);
  const thinkingTokens = Number(details.reasoning_tokens ?? 0);
  const cachedTokens = Number(promptDetails.cached_tokens ?? 0);
  const totalTokens = Number(usage.total_tokens ?? inputTokens + outputTokens);

  return {
    rawText,
    code: extractCodeBlock(rawText, opts.dialect),
    telemetry: {
      llmMs: activeMs,
      backoffMs,
      tokens: {
        inputTokens,
        outputTokens,
        thinkingTokens,
        cachedTokens,
        totalTokens,
      },
    },
  };
}

async function callAnthropic(opts: GenerateOptions): Promise<GenerateResponse> {
  const apiKey = opts.apiKey || process.env.ANTHROPIC_API_KEY;
  if (!apiKey) {
    throw new Error('ANTHROPIC_API_KEY is required when --provider=anthropic');
  }
  const baseUrl = (opts.baseUrl || 'https://api.anthropic.com/v1').replace(
    /\/$/,
    '',
  );
  const url = `${baseUrl}/messages`;

  const contentBlocks: Array<Record<string, unknown>> = [];
  for (const imgPath of opts.imagePaths ?? []) {
    if (fs.existsSync(imgPath)) {
      const {mimeType, data} = readImageBase64(imgPath);
      contentBlocks.push({
        type: 'image',
        source: {
          type: 'base64',
          media_type: mimeType,
          data,
        },
      });
    }
  }
  contentBlocks.push({type: 'text', text: opts.userPrompt});

  const payload = {
    model: opts.model,
    max_tokens: 8192,
    system: opts.systemPrompt,
    messages: [{role: 'user', content: contentBlocks}],
  };

  const {json, activeMs, backoffMs} = await fetchJsonWithRetry(url, {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
      'x-api-key': apiKey,
      'anthropic-version': '2023-06-01',
    },
    body: JSON.stringify(payload),
  });

  const content = (json.content as Array<Record<string, unknown>>) ?? [];
  const rawText = content
    .filter((b) => b.type === 'text' && typeof b.text === 'string')
    .map((b) => b.text as string)
    .join('\n');

  const usage = (json.usage as Record<string, number>) ?? {};
  const inputTokens = usage.input_tokens ?? 0;
  const outputTokens = usage.output_tokens ?? 0;
  const cachedTokens = usage.cache_read_input_tokens ?? 0;
  const totalTokens = inputTokens + outputTokens;

  return {
    rawText,
    code: extractCodeBlock(rawText, opts.dialect),
    telemetry: {
      llmMs: activeMs,
      backoffMs,
      tokens: {
        inputTokens,
        outputTokens,
        thinkingTokens: 0,
        cachedTokens,
        totalTokens,
      },
    },
  };
}

async function callCommandProvider(
  opts: GenerateOptions,
): Promise<GenerateResponse> {
  if (!opts.cmdTemplate) {
    throw new Error('--cmd="<command>" is required when --provider=cmd');
  }
  const workDir = opts.workDir || process.cwd();
  const promptFile = path.join(workDir, 'prompt.txt');
  const systemFile = path.join(workDir, 'system_prompt.txt');
  const outFile = path.join(
    workDir,
    `out.${opts.dialect === 'jsx' ? 'tsx' : opts.dialect}`,
  );

  fs.writeFileSync(
    promptFile,
    `${opts.systemPrompt}\n\n---\n\n${opts.userPrompt}\n`,
    'utf8',
  );
  fs.writeFileSync(systemFile, opts.systemPrompt, 'utf8');

  const cmd = opts.cmdTemplate
    .replaceAll('{prompt_file}', promptFile)
    .replaceAll('{system_file}', systemFile)
    .replaceAll('{out_file}', outFile)
    .replaceAll('{work_dir}', workDir)
    .replaceAll('{dialect}', opts.dialect);

  const t0 = performance.now();
  const {stdout} = await execFileAsync('sh', ['-c', cmd], {
    cwd: workDir,
    maxBuffer: 16 * 1024 * 1024,
  });
  const llmMs = performance.now() - t0;

  let rawText = stdout;
  if (fs.existsSync(outFile)) {
    rawText = fs.readFileSync(outFile, 'utf8');
  }

  return {
    rawText,
    code: extractCodeBlock(rawText, opts.dialect),
    telemetry: {
      llmMs,
      backoffMs: 0,
      tokens: emptyTokenUsage(),
    },
  };
}

export async function generateCode(
  opts: GenerateOptions,
): Promise<GenerateResponse> {
  switch (opts.provider) {
    case 'gemini':
      return callGemini(opts);
    case 'openai':
    case 'ollama':
      return callOpenAiCompatible(opts);
    case 'anthropic':
      return callAnthropic(opts);
    case 'cmd':
      return callCommandProvider(opts);
  }
}
