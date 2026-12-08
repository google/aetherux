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

export const metadata = {
  title: 'Aether Tutorial',
  description:
    'Cross-platform Server-Driven UI engine with native performance.',
};

export default function OverviewHub(props: any) {
  const router = useRouter();
  const theme = useTheme();

  return (
    <main>
      <VStack className="tutorial-screen-container">
        {/* Header */}
        <div
          style={{
            padding: 16,
            backgroundColor: 'var(--color-surface)',
            borderBottom: '1px solid var(--color-border)',
          }}>
          <HStack
            className="tutorial-column"
            style={{
              gap: 8,
              alignItems: 'center',
              flexWrap: 'nowrap',
            }}>
            <HStack
              style={{
                gap: 8,
                alignItems: 'center',
                flexShrink: 0,
                width: 'auto',
              }}
              onClick={() => router.push('/')}>
              <img
                src={
                  theme === 'dark'
                    ? '/images/aetherux_logo_white.svg'
                    : '/images/aetherux_logo_black.svg'
                }
                style={{
                  width: '132px',
                  height: '22px',
                  flexShrink: 0,
                }}
                alt="AetherUX"
              />
            </HStack>
            <span className="tutorial-header-subtitle">Tutorial overview</span>
          </HStack>
        </div>

        {/* Intro Card */}
        <ScrollView style={{flexDirection: 'column', flexGrow: 1}}>
          <VStack className="tutorial-column" style={{padding: 16, gap: 16}}>
            <div className="tutorial-card-surface">
              <VStack style={{gap: 8}}>
                <h1 className="tutorial-title-large">Aether Tutorial</h1>
                <p
                  style={{
                    fontSize: 'var(--text-sm)',
                    color: 'var(--color-text-muted)',
                  }}>
                  This interactive workspace provides a progressive tutorial
                  suite. Select any card below to load the source code into your
                  editor and preview the layout in the simulators.
                </p>
              </VStack>
            </div>

            <h2 className="tutorial-title-medium">Onboarding curriculum</h2>

            {/* Grid of Tutorial Cards */}
            <VStack style={{gap: 12}}>
              {/* Step 1 */}
              <div
                className="tutorial-card-interactive"
                style={{backgroundColor: 'rgba(99, 102, 241, 0.14)'}}
                onClick={() =>
                  router.push('01_layout_fundamentals', {prefetch: 'eager'})
                }>
                <VStack style={{gap: 6}}>
                  <h3>1. Layout and primitives</h3>
                  <p
                    style={{
                      fontSize: 'var(--text-xs)',
                      color: 'var(--color-text-muted)',
                    }}>
                    Learn how to use foundational layout primitives: Box, Stack,
                    custom spacing, typography, and static assets.
                  </p>
                </VStack>
              </div>

              {/* Step 2 */}
              <div
                className="tutorial-card-interactive"
                style={{backgroundColor: 'rgba(59, 130, 246, 0.14)'}}
                onClick={() => router.push('02_interactive_states')}>
                <VStack style={{gap: 6}}>
                  <h3>2. State and user inputs</h3>
                  <p
                    style={{
                      fontSize: 'var(--text-xs)',
                      color: 'var(--color-text-muted)',
                    }}>
                    Accept text input and trigger state updates using action
                    bindings.
                  </p>
                </VStack>
              </div>

              {/* Step 3 */}
              <div
                className="tutorial-card-interactive"
                style={{backgroundColor: 'rgba(6, 182, 212, 0.14)'}}
                onClick={() => router.push('03_design_tokens_theming')}>
                <VStack style={{gap: 6}}>
                  <h3>3. Design tokens and theming</h3>
                  <p
                    style={{
                      fontSize: 'var(--text-xs)',
                      color: 'var(--color-text-muted)',
                    }}>
                    Support light and dark themes using semantic design tokens
                    and accessibility labels.
                  </p>
                </VStack>
              </div>

              {/* Step 4 */}
              <div
                className="tutorial-card-interactive"
                style={{backgroundColor: 'rgba(16, 185, 129, 0.14)'}}
                onClick={() => router.push('04_navigation_routing')}>
                <VStack style={{gap: 6}}>
                  <h3>4. Multi-screen navigation</h3>
                  <p
                    style={{
                      fontSize: 'var(--text-xs)',
                      color: 'var(--color-text-muted)',
                    }}>
                    Embed routing tables with URL-synced client-side navigation
                    transitions.
                  </p>
                </VStack>
              </div>

              {/* Step 5 */}
              <div
                className="tutorial-card-interactive"
                style={{backgroundColor: 'rgba(245, 158, 11, 0.14)'}}
                onClick={() => router.push('05_scroll_repeating_feeds')}>
                <VStack style={{gap: 6}}>
                  <h3>5. Repeated feeds and lists</h3>
                  <p
                    style={{
                      fontSize: 'var(--text-xs)',
                      color: 'var(--color-text-muted)',
                    }}>
                    Render dynamic scrollable lists from structured array data.
                  </p>
                </VStack>
              </div>

              {/* Step 6 */}
              <div
                className="tutorial-card-interactive"
                style={{backgroundColor: 'rgba(249, 115, 22, 0.14)'}}
                onClick={() => router.push('06_gestures_animations')}>
                <VStack style={{gap: 6}}>
                  <h3>6. Gestures and animations</h3>
                  <p
                    style={{
                      fontSize: 'var(--text-xs)',
                      color: 'var(--color-text-muted)',
                    }}>
                    Handle drag gestures and configure spring or ease
                    animations.
                  </p>
                </VStack>
              </div>

              {/* Step 7 */}
              <div
                className="tutorial-card-interactive"
                style={{backgroundColor: 'rgba(244, 63, 94, 0.14)'}}
                onClick={() => router.push('07_vector_canvas')}>
                <VStack style={{gap: 6}}>
                  <h3>7. 2D and 3D graphics</h3>
                  <p
                    style={{
                      fontSize: 'var(--text-xs)',
                      color: 'var(--color-text-muted)',
                    }}>
                    Draw lines, cubic curves, rectangles, and custom fills with
                    graphics commands.
                  </p>
                </VStack>
              </div>

              {/* Step 8 */}
              <div
                className="tutorial-card-interactive"
                style={{backgroundColor: 'rgba(168, 85, 247, 0.14)'}}
                onClick={() => router.push('08_rich_third_party_views')}>
                <VStack style={{gap: 6}}>
                  <h3>8. Web sandboxes and native views</h3>
                  <p
                    style={{
                      fontSize: 'var(--text-xs)',
                      color: 'var(--color-text-muted)',
                    }}>
                    Embed Google Maps, video player viewports, and custom
                    sandboxed HTML blocks.
                  </p>
                </VStack>
              </div>

              {/* Step 9 */}
              <div
                className="tutorial-card-interactive"
                style={{backgroundColor: 'rgba(99, 102, 241, 0.14)'}}
                onClick={() => router.push('09_todomvc')}>
                <VStack style={{gap: 6}}>
                  <h3>9. Complete application: TodoMVC</h3>
                  <p
                    style={{
                      fontSize: 'var(--text-xs)',
                      color: 'var(--color-text-muted)',
                    }}>
                    Explore a stateful task list tracking additions,
                    completions, filtering, and removals.
                  </p>
                </VStack>
              </div>

              {/* Step 10 */}
              <div
                className="tutorial-card-interactive"
                style={{backgroundColor: 'rgba(59, 130, 246, 0.14)'}}
                onClick={() => router.push('10_device_integrations')}>
                <VStack style={{gap: 6}}>
                  <h3>10. Native device and OS integrations</h3>
                  <p
                    style={{
                      fontSize: 'var(--text-xs)',
                      color: 'var(--color-text-muted)',
                    }}>
                    Test hardware and system integrations across mobile,
                    desktop, and web platforms.
                  </p>
                </VStack>
              </div>

              {/* Step 11: In-Page Navigation */}
              <div
                className="tutorial-card-interactive"
                style={{backgroundColor: 'rgba(6, 182, 212, 0.14)'}}
                onClick={() => router.push('11_inpage_navigation')}>
                <VStack style={{gap: 6}}>
                  <h3>11. In-page navigation and smooth scrolling</h3>
                  <p
                    style={{
                      fontSize: 'var(--text-xs)',
                      color: 'var(--color-text-muted)',
                    }}>
                    Implement smooth scrolling anchors and compile responsive
                    navigation links into native web anchor tags and mobile
                    viewports.
                  </p>
                </VStack>
              </div>

              {/* Step 12: Streaming SSR & Suspense */}
              <div
                className="tutorial-card-interactive"
                style={{backgroundColor: 'rgba(16, 185, 129, 0.14)'}}
                onClick={() => router.push('12_streaming_ssr')}>
                <VStack style={{gap: 6}}>
                  <h3>
                    12. Streaming server-side rendering (SSR) and Suspense
                  </h3>
                  <p
                    style={{
                      fontSize: 'var(--text-xs)',
                      color: 'var(--color-text-muted)',
                    }}>
                    Deliver initial shells in the first HTTP chunk while
                    streaming complex subtrees asynchronously.
                  </p>
                </VStack>
              </div>

              {/* Step 13: Component Gallery */}
              <div
                className="tutorial-card-interactive"
                style={{backgroundColor: 'rgba(245, 158, 11, 0.14)'}}
                onClick={() => router.push('13_component_gallery')}>
                <VStack style={{gap: 6}}>
                  <h3>13. Standard components gallery</h3>
                  <p
                    style={{
                      fontSize: 'var(--text-xs)',
                      color: 'var(--color-text-muted)',
                    }}>
                    Explore Aether's suite of multiplatform standard components:
                    Switch, Checkbox, RadioGroup, Picker, SegmentedControl,
                    Slider, Pickers, Dialog, and Drawer.
                  </p>
                </VStack>
              </div>

              {/* Step 14: Offline Resilience */}
              <div
                className="tutorial-card-interactive"
                style={{backgroundColor: 'rgba(249, 115, 22, 0.14)'}}
                onClick={() => router.push('14_offline')}>
                <VStack style={{gap: 6}}>
                  <h3>14. Offline resilience and persistence</h3>
                  <p
                    style={{
                      fontSize: 'var(--text-xs)',
                      color: 'var(--color-text-muted)',
                    }}>
                    Pre-cache layout manifests in IndexedDB during idle time for
                    fast offline navigation and persistence.
                  </p>
                </VStack>
              </div>

              {/* Step 15: Async resources and state deltas */}
              <div
                className="tutorial-card-interactive"
                style={{backgroundColor: 'rgba(244, 63, 94, 0.14)'}}
                onClick={() => router.push('15_async_resources')}>
                <VStack style={{gap: 6}}>
                  <h3>15. Async resources and state deltas</h3>
                  <p
                    style={{
                      fontSize: 'var(--text-xs)',
                      color: 'var(--color-text-muted)',
                    }}>
                    Fetch remote feeds declaratively with useQuery and dispatch
                    atomic state mutations (append, update, remove).
                  </p>
                </VStack>
              </div>

              {/* Step 16: Normalized Entities and Cross-Screen Sync */}
              <div
                className="tutorial-card-interactive"
                style={{backgroundColor: 'rgba(168, 85, 247, 0.14)'}}
                onClick={() => router.push('16_entities')}>
                <VStack style={{gap: 6}}>
                  <h3>16. Normalized entities and cross-screen sync</h3>
                  <p
                    style={{
                      fontSize: 'var(--text-xs)',
                      color: 'var(--color-text-muted)',
                    }}>
                    Zero-copy normalized entity store with direct memory slab
                    mapping, cross-screen reactive sync, and real-network
                    optimistic rollbacks.
                  </p>
                </VStack>
              </div>

              {/* Step 17: Internationalization */}
              <div
                className="tutorial-card-interactive"
                style={{backgroundColor: 'rgba(99, 102, 241, 0.14)'}}
                onClick={() => router.push('17_i18n')}>
                <VStack style={{gap: 6}}>
                  <h3>17. Internationalization</h3>
                  <p
                    style={{
                      fontSize: 'var(--text-xs)',
                      color: 'var(--color-text-muted)',
                    }}>
                    Translated messages, plural and ordinal rules, locale-aware
                    number and date formatting, right-to-left layout, and
                    localized validation messages.
                  </p>
                </VStack>
              </div>
            </VStack>
          </VStack>
        </ScrollView>
      </VStack>
    </main>
  );
}
