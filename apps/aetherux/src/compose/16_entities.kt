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

@file:Suppress("WildcardImport")

package demo.compose

import com.google.aetherux.dsl.*
import com.google.aetherux.styles.*

@Screen(
  title = "Lesson 16: Normalized entities and cross-screen sync",
  description =
    "Edit a normalized entity once and see it change on every screen, with optimistic saves that roll back when the server rejects them.",
)
@Composable
fun EntitiesScreen() {
  var selectedProductId by rememberSessionState("selectedId", "item_1")
  // The edits waiting for Save; empty means "unchanged".
  var draftPrice by remember { mutableStateOf("") }
  var draftStatus by remember { mutableStateOf("") }
  var simulateError by remember { mutableStateOf(false) }
  // The last save's outcome: "idle", "pending", "saved" or "failed".
  var saveState by remember { mutableStateOf("idle") }
  var saveMessage by remember { mutableStateOf("Change the price or the stock status, then save.") }
  val (product, updateProduct) = rememberEntity("product", selectedProductId ?: "item_1")
  // Declared so the catalog loads when this screen is opened directly. Lesson 15 declares the
  // same set with the same options: a resource id names one cache entry for the whole app
  // (AE1089 otherwise).
  val (catalogIds) =
    rememberEntitySet(
      "inventory_items",
      "/resources/initial_feed.json",
      entityType = "product",
      staleTimeMs = 300000,
    )

  val activeTitle =
    product.title
      ?: (if (selectedProductId == "item_2") "Wireless Noise-Canceling Earbuds"
      else if (selectedProductId == "item_3") "Mechanical Ergonomic Keyboard"
      else "Coffee Maker Pro")
  val activePrice =
    product.price
      ?: (if (selectedProductId == "item_2") "$129.99"
      else if (selectedProductId == "item_3") "$159.00" else "$79.99")
  val activeStatus = product.status ?: "In Stock"
  // An empty draft is falsy, so it falls back to the saved value.
  val shownPrice = draftPrice ?: activePrice
  val shownStatus = draftStatus ?: activeStatus
  val hasDraft = draftPrice != "" || draftStatus != ""

  Column(modifier = Modifier.tutorialScreenContainer()) {
    TutorialHeader(prevPath = "15_async_resources", nextPath = "17_i18n")
    Column(
      verticalArrangement = Arrangement.spacedBy(16.dp),
      modifier = Modifier.weight(1.0f).verticalScroll(rememberScrollState()).padding(16.dp),
    ) {
      // Lesson Intro Card
      Column(
        verticalArrangement = Arrangement.spacedBy(8.dp),
        modifier =
          Modifier.padding(16.dp)
            .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
            .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
      ) {
        Text(
          text = "Lesson 16: Normalized entities and cross-screen sync",
          modifier = Modifier.tutorialTitleLarge().a11yHeadingLevel(1),
        )
        Text(
          text =
            "Lesson 15 and this screen share the inventory_items entity set, so each product is stored once. Save an edit here and Lesson 15 shows it immediately, before the server answers. If the server rejects the change, it is rolled back on both screens.",
          modifier = Modifier.tutorialBodyMedium().paragraph(),
        )
      }

      // Product Selector
      Column(
        verticalArrangement = Arrangement.spacedBy(12.dp),
        modifier =
          Modifier.padding(16.dp)
            .background(AetherTheme.colors.surfaceSubtle, RoundedCornerShape(12.dp))
            .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
      ) {
        Text(
          text = "Product",
          fontSize = 16.sp,
          fontWeight = FontWeight.SemiBold,
          color = AetherTheme.colors.text,
        )
        Row(
          horizontalArrangement = Arrangement.spacedBy(8.dp),
          modifier = Modifier.flexWrap("wrap"),
        ) {
          listOf("item_1", "item_2", "item_3").forEach { id ->
            Button(
              onClick = {
                selectedProductId = id
                draftPrice = ""
                draftStatus = ""
                saveState = "idle"
                saveMessage = "Change the price or the stock status, then save."
              },
              variant =
                if ((selectedProductId ?: "item_1") == id) ComponentVariant.Primary
                else ComponentVariant.Outline,
              size = ComponentSize.Small,
            ) {
              Text(
                text =
                  if (id == "item_1") "Coffee Maker"
                  else if (id == "item_2") "Earbuds" else "Keyboard"
              )
            }
          }
        }
      }

      // Editor Card
      Column(
        verticalArrangement = Arrangement.spacedBy(16.dp),
        modifier =
          Modifier.padding(16.dp)
            .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
            .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
      ) {
        Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
          Text(
            text = activeTitle,
            fontSize = 18.sp,
            fontWeight = FontWeight.Bold,
            color = AetherTheme.colors.text,
            modifier = Modifier.a11yHeadingLevel(2),
          )
          Text(
            text = "Saved: " + activePrice + " · " + activeStatus,
            fontSize = 14.sp,
            color = AetherTheme.colors.textMuted,
          )
        }

        // Price
        Row(
          horizontalArrangement = Arrangement.spacedBy(12.dp),
          verticalAlignment = Alignment.CenterVertically,
          modifier = Modifier.fillMaxWidth().flexWrap("wrap"),
        ) {
          Text(
            text = "Price",
            fontSize = 14.sp,
            fontWeight = FontWeight.SemiBold,
            color = AetherTheme.colors.text,
          )
          Spacer(modifier = Modifier.weight(1f))
          Row(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
            modifier = Modifier.flexWrap("wrap"),
          ) {
            Button(
              onClick = {
                val cur =
                  parseNumber(
                    shownPrice,
                    mapOf("style" to "currency", "currency" to "USD", "locale" to "en-US"),
                  ) ?: 50
                // The catalog feed stores prices as en-US USD strings ("$79.99"), and this
                // handler parses them back, so the value written to the entity must use that
                // same wire format rather than the device locale.
                draftPrice =
                  formatNumber(
                    Math.max(10, cur - 10),
                    mapOf("style" to "currency", "currency" to "USD", "locale" to "en-US"),
                  )
              },
              variant = ComponentVariant.Outline,
              size = ComponentSize.Small,
            ) {
              Text("− $10")
            }
            Text(
              text = shownPrice,
              fontSize = 16.sp,
              fontWeight = FontWeight.Bold,
              textAlign = TextAlign.Center,
              color = AetherTheme.colors.text,
              modifier = Modifier.minWidth(72.dp),
            )
            Button(
              onClick = {
                val cur =
                  parseNumber(
                    shownPrice,
                    mapOf("style" to "currency", "currency" to "USD", "locale" to "en-US"),
                  ) ?: 50
                draftPrice =
                  formatNumber(
                    cur + 10,
                    mapOf("style" to "currency", "currency" to "USD", "locale" to "en-US"),
                  )
              },
              variant = ComponentVariant.Outline,
              size = ComponentSize.Small,
            ) {
              Text("+ $10")
            }
          }
        }

        // Stock status
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
          Text(
            text = "Stock status",
            fontSize = 14.sp,
            fontWeight = FontWeight.SemiBold,
            color = AetherTheme.colors.text,
          )
          SegmentedControl(
            value = shownStatus,
            options = listOf("In Stock", "Low Stock"),
            onChange = { draftStatus = it },
          )
        }

        // Server failure simulation
        Row(
          horizontalArrangement = Arrangement.spacedBy(12.dp),
          verticalAlignment = Alignment.CenterVertically,
          modifier = Modifier.fillMaxWidth(),
        ) {
          Column(
            verticalArrangement = Arrangement.spacedBy(2.dp),
            modifier = Modifier.weight(1f),
          ) {
            Text(
              text = "Simulate server error (404)",
              fontSize = 14.sp,
              fontWeight = FontWeight.SemiBold,
              color = AetherTheme.colors.text,
            )
            Text(
              text = "Save to an endpoint that does not exist, so the change is rolled back.",
              fontSize = 12.sp,
              color = AetherTheme.colors.textMuted,
            )
          }
          Switch(
            checked = simulateError,
            stateKey = "simulateError",
            modifier = Modifier.a11yLabel("Simulate server error"),
          )
        }

        // Actions
        Row(
          horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End),
          modifier = Modifier.fillMaxWidth().flexWrap("wrap"),
        ) {
          Button(
            onClick = {
              draftPrice = ""
              draftStatus = ""
              saveState = "idle"
              saveMessage = "Changes discarded."
            },
            variant = ComponentVariant.Ghost,
            size = ComponentSize.Medium,
            disabled = !hasDraft,
          ) {
            Text("Discard")
          }
          // The optimistic patch and the request that confirms it share one rollbackId: a
          // failed request restores the fields on every screen before onError runs.
          Button(
            onClick = {
              updateProduct(
                "price" to shownPrice,
                "status" to shownStatus,
                rollbackId = "lesson16_save",
              )
              draftPrice = ""
              draftStatus = ""
              saveState = "pending"
              saveMessage = "Saving… Lesson 15 already shows the new values."
              dispatchAction(
                url =
                  if (simulateError) "/api/products/mutate_nonexistent_endpoint_404"
                  else "/resources/mutation_ack.json",
                rollbackOnError = true,
                rollbackId = "lesson16_save",
                onSuccess = {
                  saveState = "saved"
                  saveMessage = "✓ Saved on every screen."
                },
                onError = { err: ActionError ->
                  saveState = "failed"
                  saveMessage = "✕ ${err.message}. The change was rolled back on every screen."
                },
              )
            },
            variant = ComponentVariant.Primary,
            size = ComponentSize.Medium,
            disabled = !hasDraft,
          ) {
            Text("Save changes")
          }
        }

        // Save result
        Box(
          modifier =
            Modifier.padding(vertical = 10.dp, horizontal = 14.dp)
              .minHeight(38.dp)
              .display("flex")
              .alignItems("center")
              .background(
                if (saveState == "saved") Color("var(--color-success-subtle, #ecfdf5)")
                else if (saveState == "failed") Color("var(--color-error-subtle, #fef2f2)")
                else Color("var(--color-surface-container, #f1f5f9)"),
                RoundedCornerShape(8.dp),
              )
              .border(
                1.dp,
                if (saveState == "saved") Color("var(--color-success, #059669)")
                else if (saveState == "failed") Color("var(--color-error, #dc2626)")
                else Color("var(--color-border, #e2e8f0)"),
                RoundedCornerShape(8.dp),
              )
              .a11yLive("polite")
        ) {
          Text(
            text = saveMessage,
            fontSize = 14.sp,
            fontWeight = FontWeight.SemiBold,
            color =
              if (saveState == "saved") Color("var(--color-success, #047857)")
              else if (saveState == "failed") Color("var(--color-error, #b91c1c)")
              else Color("var(--color-text, #334155)"),
          )
        }
      }

      // Cross-Screen Verification Callout
      Column(
        verticalArrangement = Arrangement.spacedBy(10.dp),
        modifier =
          Modifier.padding(16.dp)
            .background(AetherTheme.colors.surfaceSubtle, RoundedCornerShape(12.dp))
            .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
      ) {
        Text(
          text = "See it on Lesson 15",
          fontSize = 16.sp,
          fontWeight = FontWeight.Bold,
          color = AetherTheme.colors.text,
          modifier = Modifier.a11yHeadingLevel(3),
        )
        Text(
          text =
            "The catalog there reads the same entities, so saved prices and Low Stock badges are already live without a network fetch. This demo is served from static files: Reload from server on Lesson 15 fetches the original catalog again, where a real backend would return the saved values.",
          color = AetherTheme.colors.textMuted,
          fontSize = 14.sp,
        )
        Row {
          Button(
            onClick = { navigate("15_async_resources", prefetch = "hover", transition = "slide-right") },
            variant = ComponentVariant.Outline,
            size = ComponentSize.Medium,
          ) {
            Text("Open Lesson 15 →")
          }
        }
      }
    }
  }
}
