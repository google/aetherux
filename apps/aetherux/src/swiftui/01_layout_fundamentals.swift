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
  title: "Lesson 1: Layout primitives",
  description: "Master flexbox, responsive stacks, and alignment in Aether."
)
struct LayoutFundamentalsScreen: View {
  var body: some View {
    VStack(spacing: 0) {
      TutorialHeader(
        prevPath: "00_overview_hub",
        nextPath: "02_interactive_states"
      )

      ScrollView {
        VStack(alignment: .leading, spacing: 16) {
          TutorialCard {
            Text("Lesson 1: Layout primitives")
              .tutorialTitleLarge()
              .accessibilityHeading(.h1)

            Text(
              "Learn the foundational building blocks of AetherUX layouts: Stack for vertical or horizontal arrangements, Box for borders and container styles, and typography weights."
            )
            .font(.subheadline)
            .foregroundStyle(AetherTheme.colors.textMuted)
            .lineSpacing(AetherTheme.leading.relaxed)
          }

          Text("Layout structures")
            .tutorialTitleMedium()
            .accessibilityHeading(.h2)

          TutorialCard(cornerRadius: 8, backgroundColor: AetherTheme.colors.background) {
            Text("Horizontal stack (row layout)")
              .accessibilityHeading(.h4)

            HStack(spacing: 12) {
              RoundedRectangle(cornerRadius: 6)
                .fill(Color(hex: 0xEF4444))
                .frame(width: 60, height: 40)

              RoundedRectangle(cornerRadius: 6)
                .fill(Color(hex: 0x3B82F6))
                .frame(width: 60, height: 40)

              RoundedRectangle(cornerRadius: 6)
                .fill(Color(hex: 0x10B981))
                .frame(width: 60, height: 40)
            }
          }

          TutorialCard(spacing: 12, backgroundColor: AetherTheme.colors.background) {
            Text("Style box containers")
              .accessibilityHeading(.h3)

            AsyncImage(
              url: "/images/bath.png",
              alt: "Scenic view of the historic Roman Baths"
            )
            .scaledToFill()
            .frame(maxWidth: .infinity, minHeight: 120, maxHeight: 120)
            .background(Color(hex: 0xCBD5E1))
            .clipShape(RoundedRectangle(cornerRadius: 8))

            Text(
              "A Box acts as a generic layout container. By setting borders, padding, shadows, and clipBounds, you can build cards that match native platform styling."
            )
            .font(.subheadline)
            .foregroundStyle(AetherTheme.colors.textMuted)
            .lineSpacing(AetherTheme.leading.relaxed)
          }

          TutorialCard(cornerRadius: 8, backgroundColor: AetherTheme.colors.background) {
            Text("Format text and font sizes")
              .accessibilityHeading(.h4)

            Text("Headline (2xl / bold)")
              .font(.title2)
              .foregroundStyle(AetherTheme.colors.primary)
              .lineSpacing(AetherTheme.leading.tight)

            Text("Subheadline (lg / semibold)")
              .font(.headline)
              .foregroundStyle(AetherTheme.colors.text)
              .lineSpacing(AetherTheme.leading.snug)

            Text("Body text (base / regular)")
              .font(.body)
              .foregroundStyle(AetherTheme.colors.text)
              .lineSpacing(AetherTheme.leading.normal)

            Text("Caption or secondary metadata (xs / muted)")
              .font(.caption.weight(.medium))
              .foregroundStyle(AetherTheme.colors.textMuted)
              .lineSpacing(AetherTheme.leading.normal)
          }
        }
        .padding(16)
      }
    }
    .tutorialScreenContainer()
  }
}
