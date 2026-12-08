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

import TutorialHeader from './TutorialHeader';

export const metadata = {
  title: 'Lesson 12: Server-side streaming and Suspense',
  description: 'Out-of-order HTML chunk streaming, Suspense boundaries, and zero-JS progressive hydration in Aether.',
};

export default function StreamingSsrDemo(props: any) {
  return (
    <main>
      <VStack className="tutorial-screen-container">
        <TutorialHeader
          prevPath="11_inpage_navigation"
          nextPath="13_component_gallery"
        />
        <ScrollView style={{flexDirection: 'column', flexGrow: 1}}>
          <VStack className="tutorial-column" style={{padding: 16, gap: 16}}>
            {/* Lesson Intro Card */}
            <div
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
              }}>
              <VStack style={{gap: 8}}>
                <h1 className="tutorial-title-large">Lesson 12: Server-side streaming and Suspense</h1>
                <p className="tutorial-body-medium">
                  Learn how out-of-order HTML stream chunks and Suspense boundaries deliver fast initial time-to-first-byte (TTFB) shells with minimal layout shifts.
                </p>
              </VStack>
            </div>

            {/* Above the Suspense Boundary - Delivered in Chunk 1 */}
            <div
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
              }}>
              <VStack style={{gap: 8}}>
                <h2
                  style={{
                    fontSize: 'var(--text-xl)',
                    fontWeight: 'bold',
                    color: 'var(--color-text)',
                    margin: 0,
                  }}>
                  Initial server shell
                </h2>
                <p
                  style={{
                    color: 'var(--color-text-muted)',
                    fontSize: 'var(--text-sm)',
                    margin: 0,
                  }}>
                  {'The server delivers everything above the <Suspense /> boundary synchronously in the first HTTP response chunk, minimizing layout shifts and optimizing network efficiency.'}
                </p>
              </VStack>
            </div>

            {/* Declarative Stream Boundary enclosing Streamed Subtree */}
            <Suspense
              fallback={
                <div
                  className="tutorial-shimmer-card animate-pulse"
                  style={{height: 100, borderRadius: 12}}
                />
              }>
              <div
                style={{
                  padding: 16,
                  backgroundColor: 'var(--color-surface-subtle)',
                  borderRadius: 12,
                  border: '1px dashed var(--color-border)',
                }}>
                <VStack style={{gap: 8}}>
                  <h3
                    style={{
                      fontSize: 'var(--text-lg)',
                      fontWeight: '600',
                      color: 'var(--color-primary)',
                      margin: 0,
                    }}>
                    Streamed subtree with Suspense
                  </h3>
                  <p
                    style={{
                      color: 'var(--color-text-muted)',
                      fontSize: 'var(--text-sm)',
                      margin: 0,
                    }}>
                    {'The server streams this section after initial paint using <template> and <script> DOM replacement without requiring client-side stream reader libraries.'}
                  </p>
                </VStack>
              </div>
            </Suspense>
          </VStack>
        </ScrollView>
      </VStack>
    </main>
  );
}
