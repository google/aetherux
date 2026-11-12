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

// The web Playback against conformance/testdata/playback_corpus.json,
// the corpus the core, Android and iOS playbacks run too.

import {Playback, parsePlaybackState} from '../../src/playback';
import {readConformanceJson} from '../harness';

interface CorpusStep {
  in: {
    t?: number;
    duration?: number;
    progress?: number;
    start?: number;
    end?: number;
    speed?: number;
    state?: string;
    loop?: boolean;
  };
  out: {
    progress: number;
    playing: boolean;
    completed: boolean;
    stopped: boolean;
    loops: number;
  };
}

interface CorpusCase {
  name: string;
  duration: number;
  steps: CorpusStep[];
}

describe('playback corpus (conformance/testdata/playback_corpus.json)', () => {
  const corpus = readConformanceJson<{cases: CorpusCase[]}>(
    'playback_corpus.json',
  );

  it('has cases', () => {
    expect(corpus.cases.length).toBeGreaterThanOrEqual(10);
  });

  for (const c of corpus.cases) {
    it(c.name, () => {
      const playback = new Playback();
      c.steps.forEach((step, i) => {
        const input = step.in;
        const got = playback.advance({
          tMs: input.t ?? 0,
          durationMs: input.duration ?? c.duration,
          progress: input.progress,
          progressStart: input.start ?? 0,
          progressEnd: input.end ?? 1,
          speed: input.speed ?? 1,
          state: parsePlaybackState(input.state ?? 'playing'),
          looping: input.loop ?? false,
        });
        const ctx = `${c.name} step ${i}`;
        expect(Math.abs(got.progress - step.out.progress))
          .withContext(
            `${ctx} progress ${got.progress} vs ${step.out.progress}`,
          )
          .toBeLessThan(1e-9);
        expect(got.playing)
          .withContext(`${ctx} playing`)
          .toBe(step.out.playing);
        expect(got.completed)
          .withContext(`${ctx} completed`)
          .toBe(step.out.completed);
        expect(got.stopped)
          .withContext(`${ctx} stopped`)
          .toBe(step.out.stopped);
        expect(got.loops).withContext(`${ctx} loops`).toBe(step.out.loops);
      });
    });
  }

  it('parses the playback state', () => {
    expect(parsePlaybackState('playing')).toBe('playing');
    expect(parsePlaybackState('PAUSED')).toBe('paused');
    expect(parsePlaybackState(undefined)).toBe('stopped');
    expect(parsePlaybackState('bogus')).toBe('stopped');
  });
});
