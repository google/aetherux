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
  title: 'Lesson 3: Design tokens, theming, and accessibility',
  description:
    'Learn dynamic theming, CSS design tokens, and multiplatform accessibility landmarks in Aether.',
};

export default function DesignTokensTheming(props: any) {
  const [a11yLog, setA11yLog] = useState(
    'Select any component to inspect its multiplatform screen reader announcement.',
  );

  return (
    <main>
      <VStack className="tutorial-screen-container">
        <TutorialHeader
          prevPath="02_interactive_states"
          nextPath="04_navigation_routing"
        />

        <ScrollView style={{flexDirection: 'column', flexGrow: 1}}>
          <VStack style={{padding: 16, gap: 20}}>
            {/* Overview card */}
            <div
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                borderRadius: 12,
                border: '1px solid var(--color-border)',
              }}>
              <VStack style={{gap: 8}}>
                <h1 className="tutorial-title-large">
                  Lesson 3: Design tokens, theming, and accessibility
                </h1>
                <p className="tutorial-body-medium">
                  Aether provides a cross-platform design token engine
                  conforming to W3C DTCG standards, paired with native
                  accessibility tree compilation across Android, iOS, and Web.
                </p>
              </VStack>
            </div>

            {/* Component variants, semantic tokens, and accessibility */}
            <VStack style={{gap: 12}}>
              <h2 className="tutorial-title-medium">
                Component variants, tokens, and accessibility
              </h2>
              <p
                style={{
                  fontSize: 'var(--text-sm)',
                  color: 'var(--color-text-muted)',
                  margin: 0,
                }}>
                Standard components automatically resolve semantic theme tokens
                and compile accessibility attributes across Android (TalkBack),
                iOS (VoiceOver), and Web (ARIA).
              </p>

              <div
                style={{
                  padding: 16,
                  backgroundColor: 'var(--color-surface)',
                  borderRadius: 12,
                  border: '1px solid var(--color-border)',
                }}>
                <VStack style={{gap: 16}}>
                  <VStack style={{gap: 8}}>
                    <span
                      style={{
                        fontSize: 'var(--text-xs)',
                        fontWeight: 'bold',
                        color: 'var(--color-text-muted)',
                      }}>
                      Button variants (interactive screen reader demo)
                    </span>
                    <p
                      style={{
                        fontSize: 'var(--text-xs)',
                        color: 'var(--color-text-muted)',
                        margin: 0,
                      }}>
                      Select a button to inspect the announcement produced by
                      native screen readers.
                    </p>

                    <HStack style={{gap: 8, flexWrap: 'wrap'}}>
                      <Button
                        variant="primary"
                        size="sm"
                        aria-label="Primary action button"
                        title="Provides supplementary guidance to assistive technologies"
                        onClick={() =>
                          setA11yLog(
                            'Screen reader speech: "Primary action button, button. Provides supplementary guidance to assistive technologies."',
                          )
                        }>
                        Primary
                      </Button>
                      <Button
                        variant="secondary"
                        size="sm"
                        aria-label="Secondary action button"
                        title="Opens additional options"
                        onClick={() =>
                          setA11yLog(
                            'Screen reader speech: "Secondary action button, button. Opens additional options."',
                          )
                        }>
                        Secondary
                      </Button>
                      <Button
                        variant="outline"
                        size="sm"
                        aria-label="Outline action button"
                        title="Toggles secondary view"
                        onClick={() =>
                          setA11yLog(
                            'Screen reader speech: "Outline action button, button. Toggles secondary view."',
                          )
                        }>
                        Outline
                      </Button>
                      <Button
                        variant="ghost"
                        size="sm"
                        aria-label="Ghost action button"
                        onClick={() =>
                          setA11yLog(
                            'Screen reader speech: "Ghost action button, button."',
                          )
                        }>
                        Ghost
                      </Button>
                      <Button
                        variant="destructive"
                        size="sm"
                        aria-label="Destructive action button"
                        title="Warning: this action is irreversible"
                        onClick={() =>
                          setA11yLog(
                            'Screen reader speech: "Destructive action button, button. Warning: this action is irreversible."',
                          )
                        }>
                        Destructive
                      </Button>
                    </HStack>

                    {/* Simulated screen reader console */}
                    <div
                      style={{
                        padding: 12,
                        backgroundColor: 'var(--color-surface)',
                        borderRadius: 8,
                        border: '1px dashed var(--color-border)',
                      }}>
                      <VStack style={{gap: 4}}>
                        <span
                          style={{
                            fontSize: 'var(--text-xs)',
                            fontWeight: 'bold',
                            color: 'var(--color-text-muted)',
                          }}>
                          Simulated screen reader speech output:
                        </span>
                        <span
                          style={{
                            fontSize: 'var(--text-xs)',
                            color: 'var(--color-primary)',
                            lineHeight: 'var(--leading-normal)',
                          }}>
                          {a11yLog}
                        </span>
                      </VStack>
                    </div>

                    {/* Decorative element */}
                    <div
                      aria-hidden="true"
                      style={{
                        padding: 10,
                        backgroundColor: 'var(--color-surface)',
                        borderRadius: 8,
                        border: '1px solid var(--color-border)',
                        alignItems: 'center',
                      }}>
                      <span
                        style={{
                          fontSize: 'var(--text-xs)',
                          color: 'var(--color-text-muted)',
                        }}>
                        Decorative visual banner (aria-hidden="true" — ignored
                        by screen readers)
                      </span>
                    </div>
                  </VStack>

                  <VStack style={{gap: 8}}>
                    <span
                      style={{
                        fontSize: 'var(--text-xs)',
                        fontWeight: 'bold',
                        color: 'var(--color-text-muted)',
                      }}>
                      Badge variants
                    </span>
                    <HStack style={{gap: 8, flexWrap: 'wrap'}}>
                      <Badge variant="primary" size="md">
                        Primary
                      </Badge>
                      <Badge variant="secondary" size="md">
                        Secondary
                      </Badge>
                      <Badge variant="outline" size="md">
                        Outline
                      </Badge>
                      <Badge variant="destructive" size="md">
                        Destructive
                      </Badge>
                    </HStack>
                  </VStack>
                </VStack>
              </div>
            </VStack>

            {/* Surface elevation */}
            <VStack style={{gap: 12}}>
              <h2 className="tutorial-title-medium">Surface elevation</h2>

              <div
                style={{
                  padding: 16,
                  backgroundColor: 'var(--color-surface)',
                  borderRadius: 12,
                  border: '1px solid var(--color-border)',
                }}>
                <VStack style={{gap: 12}}>
                  <p
                    style={{
                      fontSize: 'var(--text-sm)',
                      color: 'var(--color-text-muted)',
                      margin: 0,
                    }}>
                    Elevation tokens define layered depth via ambient and key
                    shadows.
                  </p>
                  <HStack style={{gap: 12, marginTop: 4, flexWrap: 'wrap'}}>
                    <div
                      style={{
                        padding: 16,
                        backgroundColor: 'var(--color-surface)',
                        borderRadius: 'var(--radius-md, 8px)',
                        border: '1px solid var(--color-border)',
                        boxShadow: 'var(--shadow-0)',
                        flexGrow: 1,
                        alignItems: 'center',
                      }}>
                      <span
                        style={{fontSize: 'var(--text-xs)', fontWeight: '600'}}>
                        Level 0
                      </span>
                    </div>
                    <div
                      style={{
                        padding: 16,
                        backgroundColor: 'var(--color-surface)',
                        borderRadius: 'var(--radius-md, 8px)',
                        boxShadow: 'var(--shadow-1)',
                        flexGrow: 1,
                        alignItems: 'center',
                      }}>
                      <span
                        style={{fontSize: 'var(--text-xs)', fontWeight: '600'}}>
                        Level 1
                      </span>
                    </div>
                    <div
                      style={{
                        padding: 16,
                        backgroundColor: 'var(--color-surface)',
                        borderRadius: 'var(--radius-md, 8px)',
                        boxShadow: 'var(--shadow-2)',
                        flexGrow: 1,
                        alignItems: 'center',
                      }}>
                      <span
                        style={{fontSize: 'var(--text-xs)', fontWeight: '600'}}>
                        Level 2
                      </span>
                    </div>
                    <div
                      style={{
                        padding: 16,
                        backgroundColor: 'var(--color-surface)',
                        borderRadius: 'var(--radius-md, 8px)',
                        boxShadow: 'var(--shadow-3)',
                        flexGrow: 1,
                        alignItems: 'center',
                      }}>
                      <span
                        style={{fontSize: 'var(--text-xs)', fontWeight: '600'}}>
                        Level 3
                      </span>
                    </div>
                  </HStack>
                </VStack>
              </div>
            </VStack>
          </VStack>
        </ScrollView>
      </VStack>
    </main>
  );
}
