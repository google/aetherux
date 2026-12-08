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

import SwiftUI

@Screen(
  title: "Lesson 11: In-page navigation and smooth scrolling",
  description:
    "Anchor links, smooth programmatic scrolling, sticky headers, and viewport spy in Aether."
)
struct InPageNavigationScreen: View {
  var body: some View {
    VStack(spacing: 0) {
      TutorialHeader(
        prevPath: "10_device_integrations",
        nextPath: "12_streaming_ssr"
      )

      VStack(spacing: 0) {
        FlowLayout(spacing: 12) {
          Text("Chapters:")
            .font(.subheadline.bold())
            .foregroundStyle(AetherTheme.colors.text)

          Link("Introduction", destination: URL(string: "#intro")!)
            .tutorialNavPill()
            .font(.caption.weight(.medium))
            .foregroundStyle(AetherTheme.colors.textMuted)
          Link("Features", destination: URL(string: "#features")!)
            .tutorialNavPill()
            .font(.caption.weight(.medium))
            .foregroundStyle(AetherTheme.colors.textMuted)
          Link("FAQ", destination: URL(string: "#faq")!)
            .tutorialNavPill()
            .font(.caption.weight(.medium))
            .foregroundStyle(AetherTheme.colors.textMuted)
        }
        .tutorialColumn()
      }
      .padding(12)
      .frame(maxWidth: .infinity, alignment: .leading)
      .background(AetherTheme.colors.surface)
      .zIndex(10)

      Divider()

      ScrollView {
        VStack(alignment: .leading, spacing: 24) {
          TutorialCard {
            Text("Lesson 11: In-page navigation and smooth scrolling")
              .tutorialTitleLarge()
              .accessibilityHeading(.h1)

            Text(
              "Implement smooth scrolling anchors and compile responsive navigation links into native web anchors and mobile viewports."
            )
            .tutorialBodyMedium()
          }

          VStack(alignment: .leading, spacing: 8) {
            Text("Introduction and overview")
              .tutorialTitleMedium()
              .accessibilityHeading(.h2)

            Text(
              "In-page anchor navigation enables smooth movement across large documents and multi-step workflows. AetherUX lets you define declarative scroll anchors and in-page navigation without writing custom view controllers or manual scroll listeners.\n\nSelect any chapter button in the sticky header bar above to jump directly to target sections. Across Web, Android, and iOS, the Aether runtime automatically calculates container dimensions, accounts for sticky header offsets, and animates the viewport smoothly using native animation curves."
            )
            .font(.subheadline)
            .foregroundStyle(AetherTheme.colors.textMuted)
            .lineSpacing(AetherTheme.leading.normal)
          }
          .padding(.bottom, 60)
          .id("intro")

          VStack(alignment: .leading, spacing: 8) {
            Text("Web SDK implementation details")
              .tutorialTitleMedium()
              .accessibilityHeading(.h2)

            Text(
              "AetherUX compiles declarative layout trees into binary payloads and client-side JavaScript bundles. When compiling in-page anchor actions on the Web:\n\n1. Semantic HTML compilation: Section headings automatically map to semantic tags (h1–h6), while navigational buttons compile to accessible anchor elements (a).\n\n2. Isolated container scrolling: Instead of triggering full-window document jumps, the Web SDK runtime inspects the DOM tree to locate the nearest scrollable ScrollView container (overflow-y: auto).\n\n3. Exact delta calculations: The runtime computes relative offset coordinates (targetScrollTop = scrollTop + (elTop - containerTop)) and executes smooth scrolling without shifting outer application shells or iframe viewports."
            )
            .font(.subheadline)
            .foregroundStyle(AetherTheme.colors.textMuted)
            .lineSpacing(AetherTheme.leading.normal)
          }
          .padding(.bottom, 60)
          .padding(.top, 16)
          .overlay(alignment: .top) {
            Divider()
            }
          .id("features")

          VStack(alignment: .leading, spacing: 8) {
            Text("Frequently asked questions")
              .tutorialTitleMedium()
              .accessibilityHeading(.h2)

            Text(
              "Q: How does in-page navigation maintain cross-platform parity?\nAetherUX achieves identical behavior across Web, Android, iOS, and Windows. While Web uses DOM-isolated scrollIntoView and scrollTo APIs, Android Compose leverages ScrollState.animateScrollToItem(), and iOS SwiftUI uses ScrollViewReader.scrollTo(). All platforms respect your declarative anchor IDs cleanly.\n\nQ: Can in-page anchor actions be combined with state updates?\nYes! In-page anchor actions can be chained alongside state mutations, dynamic analytics event logging, or programmatic focus requests within a single declarative event handler.\n\nQ: What happens if a target anchor ID is missing or conditionally rendered?\nThe Aether runtime performs safe target resolution. If a target ID is temporarily hidden or not yet mounted in the active view hierarchy, the navigation request degrades gracefully without throwing runtime errors or disrupting the user experience."
            )
            .font(.subheadline)
            .foregroundStyle(AetherTheme.colors.textMuted)
            .lineSpacing(AetherTheme.leading.normal)

            VStack(alignment: .leading) {
              Link("Scroll to top", destination: URL(string: "#intro")!)
                .font(.caption.bold())
                .foregroundStyle(AetherTheme.colors.primary)
            }
            .padding(.top, 16)
          }
          .padding(.bottom, 120)
          .padding(.top, 16)
          .overlay(alignment: .top) {
            Divider()
          }
          .id("faq")
        }
        .padding(16)
        .tutorialColumn()
      }
    }
    .tutorialScreenContainer()
  }
}
