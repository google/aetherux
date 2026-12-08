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
  title: "Lesson 3: Design tokens, theming, and accessibility",
  description:
    "Learn dynamic theming, CSS design tokens, and multiplatform accessibility landmarks in Aether."
)
struct DesignTokensThemingScreen: View {
  @State private var a11yLog =
    "Select any component to inspect its multiplatform screen reader announcement."

  var body: some View {
    VStack(spacing: 0) {
      TutorialHeader(
        prevPath: "02_interactive_states",
        nextPath: "04_navigation_routing"
      )

      ScrollView {
        VStack(alignment: .leading, spacing: 20) {
          TutorialCard {
            Text("Lesson 3: Design tokens, theming, and accessibility")
              .tutorialTitleLarge()
              .accessibilityHeading(.h1)

            Text(
              "Aether provides a cross-platform design token engine conforming to W3C DTCG standards, paired with native accessibility tree compilation across Android, iOS, and Web."
            )
            .tutorialBodyMedium()
          }

          VStack(alignment: .leading, spacing: 12) {
            Text("Component variants, tokens, and accessibility")
              .tutorialTitleMedium()
              .accessibilityHeading(.h2)

            Text(
              "Standard components automatically resolve semantic theme tokens and compile accessibility attributes across Android (TalkBack), iOS (VoiceOver), and Web (ARIA)."
            )
            .font(.subheadline)
            .foregroundStyle(AetherTheme.colors.textMuted)
            .lineSpacing(AetherTheme.leading.normal)

            TutorialCard(spacing: 16) {
              VStack(alignment: .leading, spacing: 8) {
                Text("Button variants (interactive screen reader demo)")
                  .font(.caption.bold())
                  .foregroundStyle(AetherTheme.colors.textMuted)

                Text(
                  "Select a button to inspect the announcement produced by native screen readers."
                )
                .font(.caption)
                .foregroundStyle(AetherTheme.colors.textMuted)
                .lineSpacing(AetherTheme.leading.normal)

                FlowLayout(spacing: 8) {
                  Button("Primary") {
                    a11yLog =
                      "Screen reader speech: \"Primary action button, button. Provides supplementary guidance to assistive technologies.\""
                  }
                  .buttonStyle(.borderedProminent)
                  .controlSize(.small)
                  .accessibilityLabel("Primary action button")
                  .help("Provides supplementary guidance to assistive technologies")
                  Button("Secondary") {
                    a11yLog =
                      "Screen reader speech: \"Secondary action button, button. Opens additional options.\""
                  }
                  .buttonStyle(.bordered)
                  .controlSize(.small)
                  .accessibilityLabel("Secondary action button")
                  .help("Opens additional options")
                  Button("Outline") {
                    a11yLog =
                      "Screen reader speech: \"Outline action button, button. Toggles secondary view.\""
                  }
                  .buttonStyle(.outline)
                  .controlSize(.small)
                  .accessibilityLabel("Outline action button")
                  .help("Toggles secondary view")
                  Button("Ghost") {
                    a11yLog =
                      "Screen reader speech: \"Ghost action button, button.\""
                  }
                  .buttonStyle(.borderless)
                  .controlSize(.small)
                  .accessibilityLabel("Ghost action button")
                  Button("Destructive", role: .destructive) {
                    a11yLog =
                      "Screen reader speech: \"Destructive action button, button. Warning: this action is irreversible.\""
                  }
                  .controlSize(.small)
                  .accessibilityLabel("Destructive action button")
                  .help("Warning: this action is irreversible")
                }

                VStack(alignment: .leading, spacing: 4) {
                  Text("Simulated screen reader speech output:")
                    .font(.caption.bold())
                    .foregroundStyle(AetherTheme.colors.textMuted)

                  Text(a11yLog)
                    .font(.caption)
                    .foregroundStyle(AetherTheme.colors.primary)
                }
                .padding(12)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(AetherTheme.colors.surface)
                .clipShape(RoundedRectangle(cornerRadius: 8))
                .overlay(
                  RoundedRectangle(cornerRadius: 8)
                    .stroke(AetherTheme.colors.border, style: StrokeStyle(lineWidth: 1, dash: [4]))
                )

                VStack {
                  Text(
                    "Decorative visual banner (aria-hidden=\"true\" — ignored by screen readers)"
                  )
                  .font(.caption)
                  .foregroundStyle(AetherTheme.colors.textMuted)
                }
                .padding(10)
                .frame(maxWidth: .infinity)
                .background(AetherTheme.colors.surface)
                .clipShape(RoundedRectangle(cornerRadius: 8))
                .overlay(
                  RoundedRectangle(cornerRadius: 8)
                    .stroke(AetherTheme.colors.border, lineWidth: 1)
                )
                .accessibilityHidden(true)
              }

              VStack(alignment: .leading, spacing: 8) {
                Text("Badge variants")
                  .font(.caption.bold())
                  .foregroundStyle(AetherTheme.colors.textMuted)

                FlowLayout(spacing: 8) {
                  Badge("Primary", variant: .primary)
                    .controlSize(.regular)
                  Badge("Secondary", variant: .secondary)
                    .controlSize(.regular)
                  Badge("Outline", variant: .outline)
                    .controlSize(.regular)
                  Badge("Destructive", variant: .destructive)
                    .controlSize(.regular)
                }
              }
            }
          }

          VStack(alignment: .leading, spacing: 12) {
            Text("Surface elevation")
              .tutorialTitleMedium()
              .accessibilityHeading(.h2)

            TutorialCard(spacing: 12) {
              Text("Elevation tokens define layered depth via ambient and key shadows.")
                .font(.subheadline)
                .foregroundStyle(AetherTheme.colors.textMuted)
                .lineSpacing(AetherTheme.leading.normal)

              FlowLayout(spacing: 12) {
                VStack {
                  Text("Level 0")
                    .font(.caption.weight(.semibold))
                }
                .padding(16)
                .frame(maxWidth: .infinity)
                .background(AetherTheme.colors.surface)
                .clipShape(RoundedRectangle(cornerRadius: 8))
                .overlay(
                  RoundedRectangle(cornerRadius: 8)
                    .stroke(AetherTheme.colors.border, lineWidth: 1)
                )
                .shadow(AetherTheme.elevation.level0)
                VStack {
                  Text("Level 1")
                    .font(.caption.weight(.semibold))
                }
                .padding(16)
                .frame(maxWidth: .infinity)
                .background(AetherTheme.colors.surface)
                .clipShape(RoundedRectangle(cornerRadius: 8))
                .shadow(AetherTheme.elevation.level1)
                VStack {
                  Text("Level 2")
                    .font(.caption.weight(.semibold))
                }
                .padding(16)
                .frame(maxWidth: .infinity)
                .background(AetherTheme.colors.surface)
                .clipShape(RoundedRectangle(cornerRadius: 8))
                .shadow(AetherTheme.elevation.level2)
                VStack {
                  Text("Level 3")
                    .font(.caption.weight(.semibold))
                }
                .padding(16)
                .frame(maxWidth: .infinity)
                .background(AetherTheme.colors.surface)
                .clipShape(RoundedRectangle(cornerRadius: 8))
                .shadow(AetherTheme.elevation.level3)
              }
              .padding(.top, 4)
            }
          }
        }
        .padding(16)
        .tutorialColumn()
      }
    }
    .tutorialScreenContainer()
  }
}
