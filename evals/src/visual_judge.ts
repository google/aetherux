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
import * as zlib from 'node:zlib';
import {generateCode} from './llm_client.ts';
import type {
  CliOptions,
  EvalTask,
  RenderCliReport,
  VisualQualityBreakdown,
} from './types.ts';

export interface DecodedPng {
  width: number;
  height: number;
  rgba: Uint8Array;
}

function paethPredictor(a: number, b: number, c: number): number {
  const p = a + b - c;
  const pa = Math.abs(p - a);
  const pb = Math.abs(p - b);
  const pc = Math.abs(p - c);
  if (pa <= pb && pa <= pc) return a;
  if (pb <= pc) return b;
  return c;
}

export function decodeRgbaPng(pngBytes: Buffer): DecodedPng {
  const sig = [137, 80, 78, 71, 13, 10, 26, 10];
  for (let i = 0; i < 8; i++) {
    if (pngBytes[i] !== sig[i]) {
      throw new Error('Invalid PNG signature');
    }
  }

  let offset = 8;
  let width = 0;
  let height = 0;
  let colorType = 6;
  const idatChunks: Buffer[] = [];

  while (offset + 8 <= pngBytes.length) {
    const length = pngBytes.readUInt32BE(offset);
    const chunkType = pngBytes
      .subarray(offset + 4, offset + 8)
      .toString('ascii');
    const chunkData = pngBytes.subarray(offset + 8, offset + 8 + length);

    if (chunkType === 'IHDR') {
      width = chunkData.readUInt32BE(0);
      height = chunkData.readUInt32BE(4);
      colorType = chunkData[9] ?? 6;
    } else if (chunkType === 'IDAT') {
      idatChunks.push(chunkData);
    } else if (chunkType === 'IEND') {
      break;
    }
    offset += 12 + length;
  }

  const bpp = colorType === 6 ? 4 : colorType === 2 ? 3 : 4;
  const raw = zlib.inflateSync(Buffer.concat(idatChunks));
  const stride = width * bpp;
  const rgba = new Uint8Array(width * height * 4);
  const recon = new Uint8Array(height * stride);

  for (let y = 0; y < height; y++) {
    const filterType = raw[y * (stride + 1)] ?? 0;
    const rowInOffset = y * (stride + 1) + 1;
    const rowOutOffset = y * stride;

    for (let x = 0; x < stride; x++) {
      const filt = raw[rowInOffset + x] ?? 0;
      const a = x >= bpp ? (recon[rowOutOffset + x - bpp] ?? 0) : 0;
      const b = y > 0 ? (recon[rowOutOffset - stride + x] ?? 0) : 0;
      const c =
        y > 0 && x >= bpp ? (recon[rowOutOffset - stride + x - bpp] ?? 0) : 0;

      let val = filt;
      if (filterType === 1) val = (filt + a) & 0xff;
      else if (filterType === 2) val = (filt + b) & 0xff;
      else if (filterType === 3) val = (filt + ((a + b) >> 1)) & 0xff;
      else if (filterType === 4) val = (filt + paethPredictor(a, b, c)) & 0xff;
      recon[rowOutOffset + x] = val;
    }

    for (let px = 0; px < width; px++) {
      const dst = (y * width + px) * 4;
      const src = rowOutOffset + px * bpp;
      rgba[dst] = recon[src] ?? 0;
      rgba[dst + 1] = recon[src + 1] ?? 0;
      rgba[dst + 2] = recon[src + 2] ?? 0;
      rgba[dst + 3] = bpp === 4 ? (recon[src + 3] ?? 255) : 255;
    }
  }

  return {width, height, rgba};
}

function analyzeQuadrant(
  img: DecodedPng,
  x0: number,
  y0: number,
  w: number,
  h: number,
): {nonBgRatio: number; colorBuckets: number} {
  const rBg = img.rgba[(y0 * img.width + x0) * 4] ?? 0;
  const gBg = img.rgba[(y0 * img.width + x0) * 4 + 1] ?? 0;
  const bBg = img.rgba[(y0 * img.width + x0) * 4 + 2] ?? 0;

  let nonBgPixels = 0;
  const totalPixels = Math.max(1, w * h);
  const buckets = new Set<number>();

  for (let y = y0; y < y0 + h; y += 2) {
    for (let x = x0; x < x0 + w; x += 2) {
      const idx = (y * img.width + x) * 4;
      const r = img.rgba[idx] ?? 0;
      const g = img.rgba[idx + 1] ?? 0;
      const b = img.rgba[idx + 2] ?? 0;
      const diff = Math.abs(r - rBg) + Math.abs(g - gBg) + Math.abs(b - bBg);
      if (diff > 24) {
        nonBgPixels += 4;
      }
      const bucket = ((r >> 5) << 6) | ((g >> 5) << 3) | (b >> 5);
      buckets.add(bucket);
    }
  }

  return {
    nonBgRatio: Math.min(1, nonBgPixels / totalPixels),
    colorBuckets: buckets.size,
  };
}

export async function evaluateVisualQuality(
  task: EvalTask,
  report: RenderCliReport,
  contactSheetPath: string | undefined,
  options: CliOptions,
): Promise<VisualQualityBreakdown> {
  if (!contactSheetPath || !fs.existsSync(contactSheetPath)) {
    return {
      nonBlankScore: 0,
      multiViewportScore: 0,
      visualContrastScore: 0,
      spatialCoverageScore: 0,
      stepResponseScore: 0,
      totalVisualScore: 0,
    };
  }

  let nonBlankScore = 0;
  let visualContrastScore = 0;
  let spatialCoverageScore = 0;

  try {
    const decoded = decodeRgbaPng(fs.readFileSync(contactSheetPath));
    const halfW = Math.floor(decoded.width / 2);
    const halfH = Math.floor(decoded.height / 2);

    const q1 = analyzeQuadrant(decoded, 0, 0, halfW, halfH);
    const q2 = analyzeQuadrant(decoded, halfW, 0, halfW, halfH);
    const q3 = analyzeQuadrant(decoded, 0, halfH, halfW, halfH);
    const q4 = analyzeQuadrant(decoded, halfW, halfH, halfW, halfH);

    const populatedQuadrants = [q1, q2, q3, q4].filter(
      (q) => q.nonBgRatio >= 0.015 && q.colorBuckets >= 3,
    ).length;

    nonBlankScore = Math.round((populatedQuadrants / 4) * 20);
    const avgBuckets =
      (q1.colorBuckets + q2.colorBuckets + q3.colorBuckets + q4.colorBuckets) /
      4;
    visualContrastScore = Math.min(20, Math.round((avgBuckets / 12) * 20));
    const avgCoverage =
      (q1.nonBgRatio + q2.nonBgRatio + q3.nonBgRatio + q4.nonBgRatio) / 4;
    spatialCoverageScore =
      avgCoverage >= 0.04 && avgCoverage <= 0.85
        ? 20
        : avgCoverage > 0.015
          ? 12
          : 0;
  } catch {
    nonBlankScore = report.visible_node_count > 0 ? 15 : 0;
    visualContrastScore = 10;
    spatialCoverageScore = 10;
  }

  const auditViolations = (report.audit?.diagnostics ?? []).filter(
    (d) => !d.code.startsWith('AE4'),
  ).length;
  const multiViewportScore =
    auditViolations === 0 ? 20 : Math.max(0, 20 - auditViolations * 4);

  const stepResponseScore = (report.script_errors ?? []).length === 0 ? 20 : 0;

  let totalVisualScore =
    nonBlankScore +
    multiViewportScore +
    visualContrastScore +
    spatialCoverageScore +
    stepResponseScore;

  let vlmRubricScore: number | undefined;
  let vlmCritique: string | undefined;

  if (options.vlmJudge && options.provider !== 'cmd') {
    try {
      const judgeModel = options.vlmJudgeModel || options.model;
      const vlmRes = await generateCode({
        provider: options.provider,
        model: judgeModel,
        dialect: 'jsx',
        thinkingLevel: 'low',
        apiKey: options.apiKey,
        baseUrl: options.baseUrl,
        systemPrompt:
          'You are a strict UI visual quality judge. Inspect the 2x2 contact sheet PNG and return JSON only: {"score": <0..100>, "critique": "<1 sentence>"}',
        userPrompt: `Task: ${task.id} (${task.title}). Rate visual hierarchy, alignment, readability, and polish from 0 to 100.`,
        imagePaths: [contactSheetPath],
      });
      const jsonMatch = vlmRes.rawText.match(/\{[\s\S]*\}/);
      if (jsonMatch) {
        const parsed = JSON.parse(jsonMatch[0]) as {
          score?: number;
          critique?: string;
        };
        if (typeof parsed.score === 'number') {
          vlmRubricScore = Math.max(0, Math.min(100, Math.round(parsed.score)));
          vlmCritique = parsed.critique;
          totalVisualScore = Math.round(
            0.7 * totalVisualScore + 0.3 * vlmRubricScore,
          );
        }
      }
    } catch {
      // Fall back to deterministic raster score if VLM call fails
    }
  }

  return {
    nonBlankScore,
    multiViewportScore,
    visualContrastScore,
    spatialCoverageScore,
    stepResponseScore,
    vlmRubricScore,
    vlmCritique,
    totalVisualScore,
    quadSheetPngPath: contactSheetPath,
  };
}
