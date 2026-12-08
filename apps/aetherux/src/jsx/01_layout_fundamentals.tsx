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
  title: 'Lesson 1: Layout primitives',
  description: 'Master flexbox, responsive stacks, and alignment in Aether.',
};

export default function LayoutFundamentals(props: any) {
  return (
    <main>
      <VStack className="tutorial-screen-container">
        <TutorialHeader
          prevPath="00_overview_hub"
          nextPath="02_interactive_states"
        />

        {/* Content body */}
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
                <h1 className="tutorial-title-large">
                  Lesson 1: Layout primitives
                </h1>
                <p
                  style={{
                    fontSize: 'var(--text-sm)',
                    color: 'var(--color-text-muted)',
                    margin: 0,
                  }}>
                  Learn the foundational building blocks of AetherUX layouts:
                  Stack for vertical or horizontal arrangements, Box for borders
                  and container styles, and typography weights.
                </p>
              </VStack>
            </div>

            <h2 className="tutorial-title-medium">Layout structures</h2>

            {/* Stack Direction Row Demo */}
            <div
              style={{
                padding: 16,
                border: '1px solid var(--color-border)',
                borderRadius: 8,
              }}>
              <VStack style={{gap: 8}}>
                <h4>Horizontal stack (row layout)</h4>
                <HStack style={{gap: 12}}>
                  <div
                    style={{
                      width: '60px',
                      height: '40px',
                      backgroundColor: '#ef4444',
                      borderRadius: 6,
                    }}
                  />
                  <div
                    style={{
                      width: '60px',
                      height: '40px',
                      backgroundColor: '#3b82f6',
                      borderRadius: 6,
                    }}
                  />
                  <div
                    style={{
                      width: '60px',
                      height: '40px',
                      backgroundColor: '#10b981',
                      borderRadius: 6,
                    }}
                  />
                </HStack>
              </VStack>
            </div>

            {/* Card Styling Demo */}
            <div
              style={{
                padding: 16,
                border: '1px solid var(--color-border)',
                borderRadius: 12,
              }}>
              <VStack style={{gap: 12}}>
                <h3>Style box containers</h3>

                {/* Inner image element */}
                <div
                  style={{
                    height: '120px',
                    borderRadius: 8,
                    overflow: 'hidden',
                    backgroundColor: '#cbd5e1',
                  }}>
                  <img
                    style={{width: '100%', height: '100%', objectFit: 'cover'}}
                    src="/images/bath.png"
                    alt="Scenic view of the historic Roman Baths"
                  />
                </div>

                <p
                  style={{
                    fontSize: 'var(--text-sm)',
                    color: 'var(--color-text-muted)',
                    margin: 0,
                  }}>
                  A Box acts as a generic layout container. By setting borders,
                  padding, shadows, and clipBounds, you can build cards that
                  match native platform styling.
                </p>
              </VStack>
            </div>

            {/* Typography Weights & Colors */}
            <div
              style={{
                padding: 16,
                border: '1px solid var(--color-border)',
                borderRadius: 8,
              }}>
              <VStack style={{gap: 8}}>
                <h4>Format text and font sizes</h4>
                <p
                  style={{
                    fontSize: 'var(--text-2xl)',
                    fontWeight: '700',
                    lineHeight: 'var(--leading-tight)',
                    color: 'var(--color-primary)',
                    margin: 0,
                  }}>
                  Headline (2xl / bold)
                </p>
                <p
                  style={{
                    fontSize: 'var(--text-lg)',
                    fontWeight: '600',
                    lineHeight: 'var(--leading-snug)',
                    color: 'var(--color-text)',
                    margin: 0,
                  }}>
                  Subheadline (lg / semibold)
                </p>
                <p
                  style={{
                    fontSize: 'var(--text-base)',
                    fontWeight: '400',
                    lineHeight: 'var(--leading-normal)',
                    color: 'var(--color-text)',
                    margin: 0,
                  }}>
                  Body text (base / regular)
                </p>
                <p
                  style={{
                    fontSize: 'var(--text-xs)',
                    fontWeight: '500',
                    lineHeight: 'var(--leading-normal)',
                    color: 'var(--color-text-muted)',
                    margin: 0,
                  }}>
                  Caption or secondary metadata (xs / muted)
                </p>
              </VStack>
            </div>
          </VStack>
        </ScrollView>
      </VStack>
    </main>
  );
}
