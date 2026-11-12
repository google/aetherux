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


export interface ActiveStudy {
  studyId: string;
  arm: string;
}

export function parseExperimentHeader(
  experimentHeaderStr: string,
): ActiveStudy[] {
  const activeStudies: ActiveStudy[] = [];
  if (!experimentHeaderStr) return activeStudies;

  let remaining = experimentHeaderStr;
  while (remaining.includes('[')) {
    const startIdx = remaining.indexOf('[');
    const afterStart = remaining.substring(startIdx + 1);
    const endIdx = afterStart.indexOf(']');
    if (endIdx !== -1) {
      const block = afterStart.substring(0, endIdx);
      const study = parseSingleStudyBlock(block);
      if (study) activeStudies.push(study);
      remaining = afterStart.substring(endIdx + 1);
    } else {
      break;
    }
  }

  return activeStudies;
}

function parseSingleStudyBlock(block: string): ActiveStudy | null {
  let studyId: string | null = null;
  let arm: string | null = null;

  const parts = block.split(',');
  for (const part of parts) {
    const kv = part.split('=');
    if (kv.length === 2) {
      const key = kv[0].trim();
      const val = kv[1].trim();
      if (key === 'study_id') studyId = val;
      if (key === 'arm') arm = val;
    }
  }

  if (studyId && arm) {
    return {studyId, arm};
  }
  return null;
}

const experimentsPlugin = {
  name: 'experiments',
  parseExperimentHeader,
};

if (typeof window !== 'undefined') {
  const win = window as any;
  win.AetherPlugins = win.AetherPlugins ?? {};
  win.AetherPlugins.experiments = experimentsPlugin;
  if (win.Aether?.registerPlugin) {
    win.Aether.registerPlugin('experiments', experimentsPlugin);
  }
}

