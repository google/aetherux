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
  title: 'Lesson 11: In-page navigation and smooth scrolling',
  description:
    'Anchor links, smooth programmatic scrolling, sticky headers, and viewport spy in Aether.',
};

export default function InPageNavigation(props: any) {
  return (
    <main>
      <VStack className="tutorial-screen-container">
        {/* Shared Tutorial Onboarding Header */}
        <TutorialHeader
          prevPath="10_device_integrations"
          nextPath="12_streaming_ssr"
        />

        {/* Dynamic Navigation Sticky Bar */}
        <div
          style={{
            padding: 12,
            backgroundColor: 'var(--color-surface)',
            borderBottom: '1px solid var(--color-border)',
            zIndex: 10,
          }}>
          <HStack
            className="tutorial-column"
            style={{gap: 12, alignItems: 'center', flexWrap: 'wrap'}}>
            <span
              style={{
                fontWeight: 'bold',
                fontSize: 'var(--text-sm)',
                color: 'var(--color-text)',
              }}>
              Chapters:
            </span>

            {/* Section Quick Links using semantic anchor elements */}
            <a
              href="#intro"
              className="tutorial-nav-pill"
              style={{
                fontSize: 'var(--text-xs)',
                fontWeight: '500',
                color: 'var(--color-text-muted)',
                cursor: 'pointer',
              }}>
              Introduction
            </a>

            <a
              href="#features"
              className="tutorial-nav-pill"
              style={{
                fontSize: 'var(--text-xs)',
                fontWeight: '500',
                color: 'var(--color-text-muted)',
                cursor: 'pointer',
              }}>
              Features
            </a>

            <a
              href="#faq"
              className="tutorial-nav-pill"
              style={{
                fontSize: 'var(--text-xs)',
                fontWeight: '500',
                color: 'var(--color-text-muted)',
                cursor: 'pointer',
              }}>
              FAQ
            </a>
          </HStack>
        </div>

        {/* Content Scroll Area */}
        <ScrollView style={{flexDirection: 'column', flexGrow: 1}}>
          <VStack className="tutorial-column" style={{padding: 16, gap: 24}}>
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
                  Lesson 11: In-page navigation and smooth scrolling
                </h1>
                <p className="tutorial-body-medium">
                  Implement smooth scrolling anchors and compile responsive
                  navigation links into native web anchors and mobile viewports.
                </p>
              </VStack>
            </div>

            {/* Section 1: Introduction */}
            <VStack id="intro" style={{gap: 8, paddingBottom: 60}}>
              <h2 className="tutorial-title-medium">
                Introduction and overview
              </h2>
              <p
                style={{
                  fontSize: 'var(--text-sm)',
                  color: 'var(--color-text-muted)',
                  lineHeight: 'var(--leading-normal)',
                  margin: 0,
                  whiteSpace: 'pre-line',
                }}>
                {
                  'In-page anchor navigation enables smooth movement across large documents and multi-step workflows. AetherUX lets you define declarative scroll anchors and in-page navigation without writing custom view controllers or manual scroll listeners.\n\nSelect any chapter button in the sticky header bar above to jump directly to target sections. Across Web, Android, and iOS, the Aether runtime automatically calculates container dimensions, accounts for sticky header offsets, and animates the viewport smoothly using native animation curves.'
                }
              </p>
            </VStack>

            {/* Section 2: Core Features */}
            <VStack
              id="features"
              style={{
                gap: 8,
                paddingBottom: 60,
                borderTop: '1px solid var(--color-border)',
                paddingTop: 16,
              }}>
              <h2 className="tutorial-title-medium">
                Web SDK implementation details
              </h2>
              <p
                style={{
                  fontSize: 'var(--text-sm)',
                  color: 'var(--color-text-muted)',
                  lineHeight: 'var(--leading-normal)',
                  margin: 0,
                  whiteSpace: 'pre-line',
                }}>
                {
                  'AetherUX compiles declarative layout trees into binary payloads and client-side JavaScript bundles. When compiling in-page anchor actions on the Web:\n\n1. Semantic HTML compilation: Section headings automatically map to semantic tags (h1–h6), while navigational buttons compile to accessible anchor elements (a).\n\n2. Isolated container scrolling: Instead of triggering full-window document jumps, the Web SDK runtime inspects the DOM tree to locate the nearest scrollable ScrollView container (overflow-y: auto).\n\n3. Exact delta calculations: The runtime computes relative offset coordinates (targetScrollTop = scrollTop + (elTop - containerTop)) and executes smooth scrolling without shifting outer application shells or iframe viewports.'
                }
              </p>
            </VStack>

            {/* Section 3: FAQ */}
            <VStack
              id="faq"
              style={{
                gap: 8,
                paddingBottom: 120,
                borderTop: '1px solid var(--color-border)',
                paddingTop: 16,
              }}>
              <h2 className="tutorial-title-medium">
                Frequently asked questions
              </h2>
              <p
                style={{
                  fontSize: 'var(--text-sm)',
                  color: 'var(--color-text-muted)',
                  lineHeight: 'var(--leading-normal)',
                  margin: 0,
                  whiteSpace: 'pre-line',
                }}>
                {
                  'Q: How does in-page navigation maintain cross-platform parity?\nAetherUX achieves identical behavior across Web, Android, iOS, and Windows. While Web uses DOM-isolated scrollIntoView and scrollTo APIs, Android Compose leverages ScrollState.animateScrollToItem(), and iOS SwiftUI uses ScrollViewReader.scrollTo(). All platforms respect your declarative anchor IDs cleanly.\n\nQ: Can in-page anchor actions be combined with state updates?\nYes! In-page anchor actions can be chained alongside state mutations, dynamic analytics event logging, or programmatic focus requests within a single declarative event handler.\n\nQ: What happens if a target anchor ID is missing or conditionally rendered?\nThe Aether runtime performs safe target resolution. If a target ID is temporarily hidden or not yet mounted in the active view hierarchy, the navigation request degrades gracefully without throwing runtime errors or disrupting the user experience.'
                }
              </p>

              {/* Back to top link card */}
              <a
                href="#intro"
                style={{
                  marginTop: 16,
                  alignSelf: 'flex-start',
                  fontSize: 'var(--text-xs)',
                  fontWeight: 'bold',
                  color: 'var(--color-primary)',
                  cursor: 'pointer',
                }}>
                Scroll to top
              </a>
            </VStack>
          </VStack>
        </ScrollView>
      </VStack>
    </main>
  );
}
