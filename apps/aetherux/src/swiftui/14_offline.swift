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

struct OfflineStory: Identifiable {
  let id: String
  let category: String
  let source: String
  let time: String
  let title: String
}

@Screen(
  title: "Lesson 14: Offline resilience and persistence",
  description:
    "Eager layout manifests, IndexedDB offline state, and zero-waterfall multiplatform rendering in Aether.",
  offline: "eager"
)
struct OfflineResilienceScreen: View {
  /// The route's news feed, injected by the backend with the screen and cached for offline paints.
  let newsFeed: [OfflineStory]

  var body: some View {
    VStack(spacing: 0) {
      TutorialHeader(
        prevPath: "13_component_gallery",
        nextPath: "15_async_resources"
      )

      ScrollView {
        VStack(alignment: .leading, spacing: 16) {
          TutorialCard {
            Text("Lesson 14: Offline resilience and persistence")
              .tutorialTitleLarge()
              .accessibilityHeading(.h1)

            Text(
              "Learn how eager layout manifests and multi-tier IndexedDB storage enable fast startup rendering and offline network resilience."
            )
            .tutorialBodyMedium()
          }

          TutorialCard {
            Text("Offline resilience")
              .font(.title3.bold())
              .foregroundStyle(AetherTheme.colors.text)
              .accessibilityHeading(.h2)

            Text(
              "This screen uses offline=\"eager\" to pre-cache the page layout manifest during idle time. Dynamic state data is injected by the backend and cached in local client storage (IndexedDB on Web, SQLite on Mobile) for fast offline cold paints."
            )
            .font(.subheadline)
            .foregroundStyle(AetherTheme.colors.textMuted)
            .lineSpacing(AetherTheme.leading.normal)
          }

          TutorialCard(spacing: 12, backgroundColor: AetherTheme.colors.surfaceSubtle) {
            Text("Persisted data feed (cached layout)")
              .font(.body.weight(.semibold))
              .foregroundStyle(AetherTheme.colors.primary)
              .accessibilityHeading(.h3)

            Text(
              "The news feed below is bound directly to the layout and cached locally. If you disable your network connection, Aether loads the layout and renders cached data immediately from client storage without network waterfalls."
            )
            .font(.subheadline)
            .foregroundStyle(AetherTheme.colors.textMuted)
            .lineSpacing(AetherTheme.leading.normal)
          }

          VStack(alignment: .leading, spacing: 12) {
            ForEach(newsFeed) { item in
              VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 8) {
                  Text(item.category)
                    .font(.caption.bold())
                    .foregroundStyle(AetherTheme.colors.primary)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(AetherTheme.colors.primarySubtle)
                    .clipShape(RoundedRectangle(cornerRadius: 4))

                  Text(item.source)
                    .font(.caption)
                    .foregroundStyle(AetherTheme.colors.textMuted)

                  Spacer()

                  Text(item.time)
                    .font(.caption)
                    .foregroundStyle(AetherTheme.colors.textMuted)
                }
                .frame(maxWidth: .infinity)

                Text(item.title)
                  .font(.subheadline.bold())
                  .foregroundStyle(AetherTheme.colors.text)
                  .lineSpacing(AetherTheme.leading.normal)
              }
              .padding(12)
              .frame(maxWidth: .infinity, alignment: .leading)
              .background(AetherTheme.colors.surfaceContainer)
              .clipShape(RoundedRectangle(cornerRadius: 12))
              .overlay(
                RoundedRectangle(cornerRadius: 12)
                  .stroke(AetherTheme.colors.border, lineWidth: 1)
              )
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
