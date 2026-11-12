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

// Node tier: the runtime's mirror of the server's route matcher, walked
// against tools/testing/testdata/route_trust_vectors.json -- the same corpus
// the SSR walks in `route_trust_vectors_agree` (client/web/ssr/src/route.rs).
// The server decides trust and the runtime only receives the decision, so this
// file exists to keep the two matchers from drifting: a case that disagrees
// here is a case where the runtime's blocked-route and RPC policies would name
// a different route than the server did.
//
// Every disagreement is reported, not just the first, so one run diagnoses the
// whole drift.

import {
  isRouteTrustedByPatterns,
  routeTrustKey,
} from '../../src/plugins/common';
import {readTestdataJson} from '../harness';

interface KeyCase {
  route: string;
  key: string | null;
}

interface TrustCase {
  route: string;
  trusted: boolean;
}

interface WildcardCase {
  patterns: string[];
  route: string;
  trusted: boolean;
}

interface RouteTrustVectors {
  patterns: string[];
  keys: KeyCase[];
  trust: TrustCase[];
  wildcards: WildcardCase[];
}

const vectors = readTestdataJson<RouteTrustVectors>('route_trust_vectors.json');

describe('route trust vectors (shared with the SSR matcher)', () => {
  it('carries the corpus both sides expect', () => {
    // The same floors the Rust test asserts: a truncated file must fail rather
    // than silently pass with a handful of cases.
    expect(vectors.keys.length).toBeGreaterThanOrEqual(40);
    expect(vectors.trust.length).toBeGreaterThanOrEqual(40);
    expect(vectors.wildcards.length).toBeGreaterThanOrEqual(10);
    expect(vectors.patterns.length).toBeGreaterThan(0);
  });

  it('agrees with the SSR on every trust key', () => {
    const failures: string[] = [];
    for (const {route, key} of vectors.keys) {
      const expected = key === undefined ? null : key;
      const actual = routeTrustKey(route);
      if (actual !== expected) {
        failures.push(
          `key ${JSON.stringify(route)}: expected ${JSON.stringify(expected)}, got ${JSON.stringify(actual)}`,
        );
      }
    }
    expect(failures).toEqual([]);
  });

  it('agrees with the SSR on every trust decision', () => {
    const failures: string[] = [];
    for (const {route, trusted} of vectors.trust) {
      const actual = isRouteTrustedByPatterns(route, vectors.patterns);
      if (actual !== trusted) {
        failures.push(
          `trust ${JSON.stringify(route)}: expected ${trusted}, got ${actual}`,
        );
      }
    }
    expect(failures).toEqual([]);
  });

  it('agrees with the SSR on every pattern form', () => {
    const failures: string[] = [];
    for (const {patterns, route, trusted} of vectors.wildcards) {
      const actual = isRouteTrustedByPatterns(route, patterns);
      if (actual !== trusted) {
        failures.push(
          `wildcards ${JSON.stringify(route)} against ${JSON.stringify(patterns)}: ` +
            `expected ${trusted}, got ${actual}`,
        );
      }
    }
    expect(failures).toEqual([]);
  });
});
