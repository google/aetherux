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
  title: "Lesson 4: Navigation and routing",
  description:
    "Master stack routing, nested views, declarative URL transitions, and deep linking in Aether."
)
struct NavigationRoutingScreen: View {
  @State private var path: [String] = []

  var body: some View {
    NavigationStack(path: $path) {
      VStack(spacing: 0) {
        TutorialHeader(
          prevPath: "03_design_tokens_theming",
          nextPath: "05_scroll_repeating_feeds"
        )

        ScrollView {
          VStack(alignment: .leading, spacing: 16) {
            TutorialCard {
              Text("Lesson 4: Navigation and routing")
                .tutorialTitleLarge()
                .accessibilityHeading(.h1)

              Text(
                "Learn how to handle multi-screen routing with client-side navigation using declarative Router and Route tags."
              )
              .tutorialBodyMedium()
            }

            VStack(spacing: 16) {
              Text("Sub-route screen: /home")
                .font(.body.weight(.medium))
                .foregroundStyle(AetherTheme.colors.text)

              Text(
                "This is the default view loaded inside the demo's local Router path. Tap below to navigate to a sub-route."
              )
              .font(.subheadline)
              .foregroundStyle(AetherTheme.colors.textMuted)
              .multilineTextAlignment(.center)
              .lineSpacing(AetherTheme.leading.normal)

              Button("Go to details screen") {
                path.append("/details")
              }
              .buttonStyle(.borderedProminent)
              .controlSize(.regular)
            }
            .padding(24)
            .frame(maxWidth: .infinity)
            .background(AetherTheme.colors.surfaceSubtle)
            .clipShape(RoundedRectangle(cornerRadius: 12))
            .overlay(
              RoundedRectangle(cornerRadius: 12)
                .stroke(AetherTheme.colors.border, lineWidth: 1)
            )
          }
          .padding(16)
          .tutorialColumn()
        }
      }
      .tutorialScreenContainer()
      .navigationTitle("Lesson 4: Navigation and routing home")
      .navigationDestination(for: String.self) { route in
        switch route {
        case "/details":
          VStack(spacing: 0) {
            VStack(spacing: 0) {
              HStack(spacing: 8) {
                Button("Back") {
                  path.removeLast()
                }
                .buttonStyle(.borderless)
                .controlSize(.small)

                Spacer()

                Text("Sub-route details")
                  .tutorialTitleMedium()
                  .accessibilityHeading(.h2)

                Spacer()

                Color.clear
                  .frame(width: 60, height: 1)
              }
              .tutorialColumn()
            }
            .padding(12)
            .frame(maxWidth: .infinity)
            .background(AetherTheme.colors.surfaceContainer)

            Divider()

            ScrollView {
              VStack(alignment: .leading, spacing: 16) {
                VStack(spacing: 16) {
                  Text("Sub-route screen: /details")
                    .font(.body.weight(.medium))
                    .foregroundStyle(AetherTheme.colors.text)

                  Text(
                    "The router pushed this screen onto the navigation stack. You can return to /home or replace the history state."
                  )
                  .font(.subheadline)
                  .foregroundStyle(AetherTheme.colors.textMuted)
                  .multilineTextAlignment(.center)
                  .lineSpacing(AetherTheme.leading.normal)

                  HStack(spacing: 12) {
                    Button("Back to home") {
                      path.removeLast()
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.regular)

                    Button("Replace with /home") {
                      path.removeAll()
                    }
                    .buttonStyle(.outline)
                    .controlSize(.regular)
                  }
                }
                .padding(24)
                .frame(maxWidth: .infinity)
                .background(AetherTheme.colors.surfaceSubtle)
                .clipShape(RoundedRectangle(cornerRadius: 12))
                .overlay(
                  RoundedRectangle(cornerRadius: 12)
                    .stroke(AetherTheme.colors.border, lineWidth: 1)
                )
              }
              .padding(16)
              .tutorialColumn()
            }
          }
          .frame(maxWidth: .infinity, maxHeight: .infinity)
          .background(AetherTheme.colors.surface)
          .navigationTitle("Lesson 4: Details screen")
        default:
          EmptyView()
        }
      }
    }
  }
}
