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

struct FeedStory: Identifiable {
  let id: String
  let category: String
  let source: String
  let time: String
  let title: String
  let imageUrl: String
}

@Screen(
  title: "Lesson 5: Repeated feeds and lists",
  description:
    "Efficient infinite scrolling, lazy viewport hydration, and virtualized feeds in Aether."
)
struct ScrollRepeatingFeedsScreen: View {
  /// The route's news feed, supplied by the server with the screen.
  let newsFeed: [FeedStory]
  @State private var searchQuery = ""

  var filteredStories: [FeedStory] {
    newsFeed.filter { item in
      searchQuery.isEmpty
        || item.title.lowercased().contains(searchQuery.lowercased())
        || item.source.lowercased().contains(searchQuery.lowercased())
    }
  }

  var body: some View {
    VStack(spacing: 0) {
      TutorialHeader(
        prevPath: "04_navigation_routing",
        nextPath: "06_gestures_animations"
      )

      ScrollView {
        VStack(alignment: .leading, spacing: 16) {
          TutorialCard {
            Text("Lesson 5: Repeated feeds and lists")
              .tutorialTitleLarge()
              .accessibilityHeading(.h1)

            Text(
              "Learn how to render dynamic lists using the repeat_items layout loop. Type in the field below to filter list items in real time."
            )
            .tutorialBodyMedium()
          }

          VStack(alignment: .leading, spacing: 8) {
            Text("Server-side static feed (unfiltered)")
              .tutorialTitleMedium()
              .accessibilityHeading(.h2)

            VStack(alignment: .leading, spacing: 12) {
              ForEach(newsFeed) { item in
                VStack(alignment: .leading, spacing: 8) {
                  HStack(spacing: 8) {
                    Text(item.category)
                      .font(.caption.bold())
                      .foregroundStyle(AetherTheme.colors.accent)
                      .padding(.horizontal, 6)
                      .padding(.vertical, 2)
                      .background(AetherTheme.colors.accentSubtle)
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
                .background(AetherTheme.colors.surfaceSubtle)
                .clipShape(RoundedRectangle(cornerRadius: 12))
                .overlay(
                  RoundedRectangle(cornerRadius: 12)
                    .stroke(AetherTheme.colors.border, lineWidth: 1)
                )
              }
            }
          }

          VStack(alignment: .leading, spacing: 8) {
            Text("Client-side dynamic repeater feed (real-time filter)")
              .tutorialTitleMedium()
              .accessibilityHeading(.h2)

            TextField("Filter feed items", text: $searchQuery)
              .textFieldStyle(.roundedBorder)
              .padding(4)

            VStack(alignment: .leading, spacing: 12) {
              ForEach(filteredStories) { item in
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
                  AsyncImage(url: URL(string: item.imageUrl)) { image in
                    image
                      .resizable()
                      .scaledToFill()
                  } placeholder: {
                    Color.clear
                  }
                  .accessibilityLabel(item.title)
                    .frame(maxWidth: .infinity, minHeight: 100, maxHeight: 100)
                    .clipShape(RoundedRectangle(cornerRadius: 6))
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

            VStack(alignment: .leading, spacing: 8) {
              Text("Scroll-triggered lazy subcomponent")
                .tutorialTitleMedium()
                .accessibilityHeading(.h2)

              LazyView(lazyTargetUrl: "lazy_feed_item") {
                VStack {}
                  .frame(maxWidth: .infinity, minHeight: 140, maxHeight: 140)
                  .tutorialShimmerCard()
                  .clipShape(RoundedRectangle(cornerRadius: 12))
              }
              .frame(maxWidth: .infinity, minHeight: 140)
            }
            .padding(.top, 12)
          }
        }
        .padding(16)
        .tutorialColumn()
      }
    }
    .tutorialScreenContainer()
  }
}
