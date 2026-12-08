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
  title: "Lesson 12: Server-side streaming and Suspense",
  description:
    "Out-of-order HTML chunk streaming, Suspense boundaries, and zero-JS progressive hydration in Aether."
)
struct StreamingSsrScreen: View {
  var body: some View {
    VStack(spacing: 0) {
      TutorialHeader(
        prevPath: "11_inpage_navigation",
        nextPath: "13_component_gallery"
      )

      ScrollView {
        VStack(alignment: .leading, spacing: 16) {
          TutorialCard {
            Text("Lesson 12: Server-side streaming and Suspense")
              .tutorialTitleLarge()
              .accessibilityHeading(.h1)

            Text(
              "Learn how out-of-order HTML stream chunks and Suspense boundaries deliver fast initial time-to-first-byte (TTFB) shells with minimal layout shifts."
            )
            .tutorialBodyMedium()
          }

          TutorialCard {
            Text("Initial server shell")
              .font(.title3.bold())
              .foregroundStyle(AetherTheme.colors.text)
              .accessibilityHeading(.h2)

            Text(
              "The server delivers everything above the <Suspense /> boundary synchronously in the first HTTP response chunk, minimizing layout shifts and optimizing network efficiency."
            )
            .font(.subheadline)
            .foregroundStyle(AetherTheme.colors.textMuted)
            .lineSpacing(AetherTheme.leading.normal)
          }

          Suspense(
            fallback: {
              VStack {}
                .frame(maxWidth: .infinity, minHeight: 100, maxHeight: 100)
                .tutorialShimmerCard()
                .animatePulse()
                .clipShape(RoundedRectangle(cornerRadius: 12))
            }
          ) {
            VStack(alignment: .leading, spacing: 8) {
              Text("Streamed subtree with Suspense")
                .font(.headline)
                .foregroundStyle(AetherTheme.colors.primary)
                .accessibilityHeading(.h3)

              Text(
                "The server streams this section after initial paint using <template> and <script> DOM replacement without requiring client-side stream reader libraries."
              )
              .font(.subheadline)
              .foregroundStyle(AetherTheme.colors.textMuted)
              .lineSpacing(AetherTheme.leading.normal)
            }
            .padding(16)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(AetherTheme.colors.surfaceSubtle)
            .clipShape(RoundedRectangle(cornerRadius: 12))
            .overlay(
              RoundedRectangle(cornerRadius: 12)
                .stroke(AetherTheme.colors.border, style: StrokeStyle(lineWidth: 1, dash: [4]))
            )
          }
        }
        .padding(16)
        .tutorialColumn()
      }
    }
    .tutorialScreenContainer()
  }
}
