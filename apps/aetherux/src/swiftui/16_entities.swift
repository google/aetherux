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
  title: "Lesson 16: Normalized entities and cross-screen sync",
  description:
    "Edit a normalized entity once and see it change on every screen, with optimistic saves that roll back when the server rejects them."
)
struct GlobalEntitiesScreen: View {
  @Environment(\.aetherRouter) private var router
  @SceneStorage("selectedId") private var selectedId = "item_1"
  // The edits waiting for Save; empty means "unchanged".
  @State private var draftPrice = ""
  @State private var draftStatus = ""
  @State private var simulateError = false
  // The last save's outcome: "idle", "pending", "saved" or "failed".
  @State private var saveState = "idle"
  @State private var saveMessage = "Change the price or the stock status, then save."

  @AetherEntity("product", id: \GlobalEntitiesScreen.productId)
  private var product

  /// The product the editor shows: the selected one, or the first.
  var productId: String { selectedId.isEmpty ? "item_1" : selectedId }

  // Declared so the catalog loads when this screen is opened directly. Lesson 15 declares the
  // same set with the same options: a resource id names one cache entry for the whole app
  // (AE1089 otherwise).
  @AetherEntitySet(
    "inventory_items",
    fetchUrl: "/resources/initial_feed.json",
    entityType: "product",
    staleTimeMs: 300000
  )
  private var inventory

  var activeTitle: String {
    product?.title
      ?? (selectedId == "item_2"
        ? "Wireless Noise-Canceling Earbuds"
        : selectedId == "item_3" ? "Mechanical Ergonomic Keyboard" : "Coffee Maker Pro")
  }

  var activePrice: String {
    product?.price
      ?? (selectedId == "item_2" ? "$129.99" : selectedId == "item_3" ? "$159.00" : "$79.99")
  }

  var activeStatus: String { product?.status ?? "In Stock" }
  var shownPrice: String { draftPrice.isEmpty ? activePrice : draftPrice }
  var shownStatus: String { draftStatus.isEmpty ? activeStatus : draftStatus }
  var hasDraft: Bool { !draftPrice.isEmpty || !draftStatus.isEmpty }

  var body: some View {
    VStack(spacing: 0) {
      TutorialHeader(
        prevPath: "15_async_resources",
        nextPath: "17_i18n"
      )

      ScrollView {
        VStack(alignment: .leading, spacing: 16) {
          TutorialCard {
            Text("Lesson 16: Normalized entities and cross-screen sync")
              .tutorialTitleLarge()
              .accessibilityHeading(.h1)

            Text(
              "Lesson 15 and this screen share the inventory_items entity set, so each product is stored once. Save an edit here and Lesson 15 shows it immediately, before the server answers. If the server rejects the change, it is rolled back on both screens."
            )
            .tutorialBodyMedium()
          }

          TutorialCard(spacing: 12, backgroundColor: AetherTheme.colors.surfaceSubtle) {
            Text("Product")
              .font(.body.weight(.semibold))
              .foregroundStyle(AetherTheme.colors.text)

            FlowLayout(spacing: 8) {
              ForEach(["item_1", "item_2", "item_3"], id: \.self) { id in
                Button(id == "item_1" ? "Coffee Maker" : id == "item_2" ? "Earbuds" : "Keyboard") {
                  selectedId = id
                  draftPrice = ""
                  draftStatus = ""
                  saveState = "idle"
                  saveMessage = "Change the price or the stock status, then save."
                }
                .buttonStyle(
                  (selectedId.isEmpty ? "item_1" : selectedId) == id ? .primary : .outline
                )
                .controlSize(.small)
              }
            }
          }

          TutorialCard(spacing: 16) {
            VStack(alignment: .leading, spacing: 4) {
              Text(activeTitle)
                .font(.headline.bold())
                .foregroundStyle(AetherTheme.colors.text)
                .accessibilityHeading(.h2)

              Text("Saved: \(activePrice) · \(activeStatus)")
                .font(.subheadline)
                .foregroundStyle(AetherTheme.colors.textMuted)
            }

            HStack(alignment: .center, spacing: 0) {
              Text("Price")
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(AetherTheme.colors.text)

              Spacer(minLength: 12)

              HStack(alignment: .center, spacing: 8) {
                Button("− $10") {
                  let cur =
                    (try? Double(
                      shownPrice,
                      format: .currency(code: "USD").locale(Locale(identifier: "en-US")))) ?? 50
                  // The catalog feed stores prices as en-US USD strings ("$79.99"), so the value
                  // written to the entity uses that wire format rather than the device locale.
                  draftPrice = max(10, cur - 10).formatted(
                    .currency(code: "USD").locale(Locale(identifier: "en-US")))
                }
                .buttonStyle(.outline)
                .controlSize(.small)

                Text(shownPrice)
                  .font(.body.bold())
                  .foregroundStyle(AetherTheme.colors.text)
                  .multilineTextAlignment(.center)
                  .frame(minWidth: 72)

                Button("+ $10") {
                  let cur =
                    (try? Double(
                      shownPrice,
                      format: .currency(code: "USD").locale(Locale(identifier: "en-US")))) ?? 50
                  draftPrice = (cur + 10).formatted(
                    .currency(code: "USD").locale(Locale(identifier: "en-US")))
                }
                .buttonStyle(.outline)
                .controlSize(.small)
              }
            }
            .frame(maxWidth: .infinity)

            VStack(alignment: .leading, spacing: 8) {
              Text("Stock status")
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(AetherTheme.colors.text)

              Picker(
                "Stock status",
                selection: Binding(get: { shownStatus }, set: { draftStatus = $0 })
              ) {
                Text("In Stock").tag("In Stock")
                Text("Low Stock").tag("Low Stock")
              }
              .pickerStyle(.segmented)
              .labelsHidden()
            }

            HStack(alignment: .center, spacing: 0) {
              VStack(alignment: .leading, spacing: 2) {
                Text("Simulate server error (404)")
                  .font(.subheadline.weight(.semibold))
                  .foregroundStyle(AetherTheme.colors.text)

                Text("Save to an endpoint that does not exist, so the change is rolled back.")
                  .font(.caption)
                  .foregroundStyle(AetherTheme.colors.textMuted)
              }

              Spacer(minLength: 12)

              Toggle("", isOn: $simulateError)
                .labelsHidden()
                .accessibilityLabel("Simulate server error")
            }
            .frame(maxWidth: .infinity)

            HStack(spacing: 8) {
              Spacer(minLength: 0)

              Button("Discard") {
                draftPrice = ""
                draftStatus = ""
                saveState = "idle"
                saveMessage = "Changes discarded."
              }
              .buttonStyle(.ghost)
              .controlSize(.regular)
              .disabled(!hasDraft)

              // The optimistic patch and the request that confirms it share one rollbackId: a
              // failed request restores the fields on every screen before `catch` runs.
              Button("Save changes") {
                $product.update(
                  ["price": shownPrice, "status": shownStatus], rollbackId: "lesson16_save")
                draftPrice = ""
                draftStatus = ""
                saveState = "pending"
                saveMessage = "Saving… Lesson 15 already shows the new values."
                Task {
                  do {
                    try await Aether.dispatchAction(
                      simulateError
                        ? "/api/products/mutate_nonexistent_endpoint_404"
                        : "/resources/mutation_ack.json",
                      rollbackOnError: true,
                      rollbackId: "lesson16_save"
                    )
                    saveState = "saved"
                    saveMessage = "✓ Saved on every screen."
                  } catch {
                    saveState = "failed"
                    saveMessage =
                      "✕ \(error.localizedDescription). The change was rolled back on every screen."
                  }
                }
              }
              .buttonStyle(.borderedProminent)
              .controlSize(.regular)
              .disabled(!hasDraft)
            }
            .frame(maxWidth: .infinity)

            HStack {
              Text(saveMessage)
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(
                  saveState == "saved"
                    ? AetherTheme.colors.success
                    : saveState == "failed" ? AetherTheme.colors.error : AetherTheme.colors.text
                )
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 10)
            .frame(maxWidth: .infinity, minHeight: 38, alignment: .leading)
            .background(
              saveState == "saved"
                ? AetherTheme.colors.successSubtle
                : saveState == "failed"
                  ? AetherTheme.colors.errorSubtle : AetherTheme.colors.surfaceContainer
            )
            .clipShape(RoundedRectangle(cornerRadius: 8))
            .overlay(
              RoundedRectangle(cornerRadius: 8)
                .stroke(
                  saveState == "saved"
                    ? AetherTheme.colors.success
                    : saveState == "failed" ? AetherTheme.colors.error : AetherTheme.colors.border,
                  lineWidth: 1
                )
            )
            .accessibilityAddTraits(.updatesFrequently)
          }

          TutorialCard(spacing: 10, backgroundColor: AetherTheme.colors.surfaceSubtle) {
            Text("See it on Lesson 15")
              .font(.body.bold())
              .foregroundStyle(AetherTheme.colors.text)
              .accessibilityHeading(.h3)

            Text(
              "The catalog there reads the same entities, so saved prices and Low Stock badges are already live without a network fetch. This demo is served from static files: Reload from server on Lesson 15 fetches the original catalog again, where a real backend would return the saved values."
            )
            .font(.subheadline)
            .foregroundStyle(AetherTheme.colors.textMuted)
            .lineSpacing(AetherTheme.leading.normal)

            HStack {
              Button("Open Lesson 15 →") {
                router.push(
                  "15_async_resources", ["prefetch": "hover", "transition": "slide-right"])
              }
              .buttonStyle(.outline)
              .controlSize(.regular)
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
