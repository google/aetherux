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

/// A catalog row, normalized by type `product` in the shared entity store.
struct CatalogProduct: Identifiable {
  let id: String
  let title: String
  let status: String
  let price: String
}

@Screen(
  title: "Lesson 15: Async resources and state deltas",
  description: "Declarative resource fetching, useEntitySet, and atomic state mutations in Aether."
)
struct AsyncResourcesScreen: View {
  @Environment(\.aetherRouter) private var router
  @SceneStorage("selectedId") private var selectedId: String?
  @State private var resourceStatus = "⚡ Live catalog synchronized"

  // Lesson 16 declares the same set with the same options: a resource id names one cache entry
  // for the whole app (AE1089 otherwise).
  @AetherEntitySet(
    "inventory_items",
    fetchUrl: "/resources/initial_feed.json",
    entityType: "product",
    staleTimeMs: 300000
  )
  private var items: [CatalogProduct]

  var body: some View {
    VStack(spacing: 0) {
      TutorialHeader(
        prevPath: "14_offline",
        nextPath: "16_entities"
      )

      ScrollView {
        VStack(alignment: .leading, spacing: 16) {
          TutorialCard {
            Text("Lesson 15: Async resources and state deltas")
              .tutorialTitleLarge()
              .accessibilityHeading(.h1)

            Text(
              "Fetch a catalog declaratively with useEntitySet and apply atomic state deltas (append, update, remove). Lesson 16 edits the same entities, so its changes are reflected here across screens. This demo is served from static files: Reload from server fetches the original catalog again, where a real backend would return the saved values."
            )
            .tutorialBodyMedium()
          }

          TutorialCard {
            Text("Asynchronous resource loading")
              .font(.title3.bold())
              .foregroundStyle(AetherTheme.colors.text)
              .accessibilityHeading(.h2)

            Text(
              "The useEntitySet hook connects declarative views to remote API endpoints with configurable caching, stale-while-revalidate policies, and atomic mutation helpers."
            )
            .font(.subheadline)
            .foregroundStyle(AetherTheme.colors.textMuted)
            .lineSpacing(AetherTheme.leading.normal)
          }

          TutorialCard(spacing: 12, backgroundColor: AetherTheme.colors.surfaceSubtle) {
            Text("Live resource mutations")
              .font(.body.weight(.semibold))
              .foregroundStyle(AetherTheme.colors.primary)
              .accessibilityHeading(.h3)

            FlowLayout(spacing: 8) {
              Button("Reload from server") {
                $items.reload(force: true)
                resourceStatus = "⚡ Live catalog synchronized"
              }
              .buttonStyle(.borderedProminent)
              .controlSize(.small)

              Button("Add") {
                Aether.dispatchAction("/resources/delta_append.json")
              }
              .buttonStyle(.bordered)
              .controlSize(.small)

              Button("Update") {
                Aether.dispatchAction("/resources/delta_update.json")
              }
              .buttonStyle(.bordered)
              .controlSize(.small)

              Button("Delete") {
                Aether.dispatchAction("/resources/delta_remove.json")
              }
              .buttonStyle(.bordered)
              .controlSize(.small)
            }

            HStack {
              Text(resourceStatus)
                .font(.subheadline.weight(.medium))
                .foregroundStyle(AetherTheme.colors.text)
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 10)
            .frame(maxWidth: .infinity, minHeight: 38, alignment: .leading)
            .background(AetherTheme.colors.surfaceContainer)
            .clipShape(RoundedRectangle(cornerRadius: 8))
            .overlay(
              RoundedRectangle(cornerRadius: 8)
                .stroke(AetherTheme.colors.border, lineWidth: 1)
            )

            VStack(alignment: .leading, spacing: 8) {
              ForEach(items) { item in
                HStack(alignment: .center, spacing: 12) {
                  VStack(alignment: .leading, spacing: 4) {
                    Text(item.title)
                      .font(.subheadline.weight(.semibold))
                      .foregroundStyle(AetherTheme.colors.text)

                    HStack(alignment: .center, spacing: 8) {
                      Text("ID: \(item.id)")
                        .font(.caption)
                        .foregroundStyle(AetherTheme.colors.textMuted)

                      Text(item.status.isEmpty ? "In Stock" : item.status)
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(
                          item.status == "Low Stock"
                            ? Color(red: 146 / 255, green: 64 / 255, blue: 14 / 255)
                            : item.status == "New Arrival"
                              ? Color(red: 30 / 255, green: 64 / 255, blue: 175 / 255) : Color(red: 6 / 255, green: 95 / 255, blue: 70 / 255)
                        )
                        .padding(.horizontal, 8)
                        .padding(.vertical, 2)
                        .background(
                          item.status == "Low Stock"
                            ? Color(red: 255 / 255, green: 251 / 255, blue: 235 / 255)
                            : item.status == "New Arrival"
                              ? Color(red: 239 / 255, green: 246 / 255, blue: 255 / 255) : Color(red: 236 / 255, green: 253 / 255, blue: 245 / 255)
                        )
                        .clipShape(RoundedRectangle(cornerRadius: 4))
                        .overlay(
                          RoundedRectangle(cornerRadius: 4)
                            .stroke(
                              item.status == "Low Stock"
                                ? Color(red: 253 / 255, green: 230 / 255, blue: 138 / 255)
                                : item.status == "New Arrival"
                                  ? Color(red: 191 / 255, green: 219 / 255, blue: 254 / 255) : Color(red: 167 / 255, green: 243 / 255, blue: 208 / 255),
                              lineWidth: 1
                            )
                        )
                    }
                  }

                  Spacer(minLength: 0)

                  Text(item.price)
                    .font(.body.bold())
                    .foregroundStyle(AetherTheme.colors.text)
                    .lineLimit(1)
                }
                .padding(12)
                .frame(maxWidth: .infinity)
                .background(AetherTheme.colors.surface)
                .clipShape(RoundedRectangle(cornerRadius: 8))
                .overlay(
                  RoundedRectangle(cornerRadius: 8)
                    .stroke(AetherTheme.colors.border, lineWidth: 1)
                )
                .onTapGesture {
                  selectedId = item.id
                  router.push("16_entities", ["prefetch": "hover", "transition": "slide-left"])
                }
              }
            }
            .padding(.top, 8)
          }
        }
        .padding(16)
        .tutorialColumn()
      }
    }
    .tutorialScreenContainer()
  }
}
