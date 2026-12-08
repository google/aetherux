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

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.shape.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.text.font.*
import androidx.compose.ui.unit.*
import com.google.aetherux.*
import com.google.aetherux.styles.*

@Screen(
  title = "Lesson 15: Async resources and state deltas",
  description = "Declarative resource fetching, useEntitySet, and atomic state mutations in Aether.",
)
@Composable
fun AsyncResourcesScreen() {
  val (inventoryItems, meta) =
    rememberEntitySet(
      "inventory_items",
      "/resources/initial_feed.json",
      entityType = "product",
      // Lesson 16 declares the same set with the same options: a resource id
      // names one cache entry for the whole app (AE1089 otherwise).
      staleTimeMs = 300000,
    )
  var selectedId by rememberSessionState<String>("selectedId")
  var resourceStatus by remember { mutableStateOf("⚡ Live catalog synchronized") }

  Column(modifier = Modifier.tutorialScreenContainer()) {
    TutorialHeader(prevPath = "14_offline", nextPath = "16_entities")
    Column(modifier = Modifier.weight(1.0f).verticalScroll(rememberScrollState())) {
      Column(
        verticalArrangement = Arrangement.spacedBy(16.dp),
        modifier = Modifier.tutorialColumn().padding(16.dp),
      ) {
        Column(
          verticalArrangement = Arrangement.spacedBy(8.dp),
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
        ) {
          Text(
            text = "Lesson 15: Async resources and state deltas",
            modifier = Modifier.tutorialTitleLarge().a11yHeadingLevel(1),
          )
          Text(
            text =
              "Fetch a catalog declaratively with useEntitySet and apply atomic state deltas (append, update, remove). Lesson 16 edits the same entities, so its changes are reflected here across screens. This demo is served from static files: Reload from server fetches the original catalog again, where a real backend would return the saved values.",
            modifier = Modifier.tutorialBodyMedium(),
          )
        }

        Column(
          verticalArrangement = Arrangement.spacedBy(8.dp),
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
        ) {
          Text(
            text = "Asynchronous resource loading",
            fontSize = 20.sp,
            fontWeight = FontWeight.Bold,
            color = AetherTheme.colors.text,
            modifier = Modifier.a11yHeadingLevel(2),
          )
          Text(
            text =
              "The useEntitySet hook connects declarative views to remote API endpoints with configurable caching, stale-while-revalidate policies, and atomic mutation helpers.",
            color = AetherTheme.colors.textMuted,
            fontSize = 14.sp,
            modifier = Modifier.paragraph(),
          )
        }

        Column(
          verticalArrangement = Arrangement.spacedBy(12.dp),
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surfaceSubtle, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
        ) {
          Text(
            text = "Live resource mutations",
            fontSize = 16.sp,
            fontWeight = FontWeight.SemiBold,
            color = AetherTheme.colors.primary,
            modifier = Modifier.a11yHeadingLevel(3),
          )
          Row(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            modifier = Modifier.flexWrap("wrap"),
          ) {
            Button(
              onClick = {
                fetchResource("inventory_items", force = true)
                resourceStatus = "⚡ Live catalog synchronized"
              },
              modifier = Modifier.height(ButtonDefaults.ExtraSmallContainerHeight),
              contentPadding =
                ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
            ) {
              Text("Reload from server")
            }
            FilledTonalButton(
              onClick = { serverAction("/resources/delta_append.json") },
              modifier = Modifier.height(ButtonDefaults.ExtraSmallContainerHeight),
              contentPadding =
                ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
            ) {
              Text("Add")
            }
            FilledTonalButton(
              onClick = { serverAction("/resources/delta_update.json") },
              modifier = Modifier.height(ButtonDefaults.ExtraSmallContainerHeight),
              contentPadding =
                ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
            ) {
              Text("Update")
            }
            FilledTonalButton(
              onClick = { serverAction("/resources/delta_remove.json") },
              modifier = Modifier.height(ButtonDefaults.ExtraSmallContainerHeight),
              contentPadding =
                ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
            ) {
              Text("Delete")
            }
          }

          Box(
            contentAlignment = Alignment.CenterStart,
            modifier =
              Modifier.padding(vertical = 10.dp, horizontal = 14.dp)
                .minHeight(38.dp)
                .background(
                  Color("var(--color-surface-container, #f1f5f9)"),
                  RoundedCornerShape(8.dp),
                )
                .border(1.dp, Color("var(--color-border, #e2e8f0)"), RoundedCornerShape(8.dp))
                .display("flex"),
          ) {
            Text(
              text = resourceStatus,
              fontSize = 14.sp,
              fontWeight = FontWeight.Medium,
              color = Color("var(--color-text, #334155)"),
            )
          }

          // Inventory Items Feed
          Column(
            verticalArrangement = Arrangement.spacedBy(8.dp),
            modifier = Modifier.padding(top = 8.dp),
          ) {
            LazyColumn {
              items(inventoryItems, key = { it["id"] as String }) { item ->
                Box(
                  modifier =
                    Modifier.padding(12.dp)
                      .background(AetherTheme.colors.surface, RoundedCornerShape(8.dp))
                      .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(8.dp))
                      .cursor("pointer")
                      .clickable {
                        selectedId = item["id"] as String
                        navigate("16_entities", prefetch = "hover", transition = "slide-left")
                      }
                ) {
                  Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                  ) {
                    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                      Text(
                        text = item["title"] as String,
                        fontSize = 14.sp,
                        fontWeight = FontWeight.SemiBold,
                        color = AetherTheme.colors.text,
                      )
                      Row(
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                      ) {
                        Text(
                          text = "ID: ${item["id"]}",
                          fontSize = 12.sp,
                          color = AetherTheme.colors.textMuted,
                        )
                        Box(
                          modifier =
                            Modifier.padding(horizontal = 8.dp, vertical = 2.dp)
                              .background(
                                if (item["status"] == "Low Stock") Color(0xfffbeb)
                                else if (item["status"] == "New Arrival") Color(0xeff6ff)
                                else Color(0xecfdf5),
                                RoundedCornerShape(4.dp),
                              )
                              .border(
                                1.dp,
                                if (item["status"] == "Low Stock") Color(0xfde68a)
                                else if (item["status"] == "New Arrival") Color(0xbfdbfe)
                                else Color(0xa7f3d0),
                                RoundedCornerShape(4.dp),
                              )
                        ) {
                          Text(
                            text = (item["status"] as String?).orEmpty().ifEmpty { "In Stock" },
                            fontSize = 12.sp,
                            fontWeight = FontWeight.SemiBold,
                            color =
                              if (item["status"] == "Low Stock") Color(0x92400e)
                              else if (item["status"] == "New Arrival") Color(0x1e40af)
                              else Color(0x065f46),
                          )
                        }
                      }
                    }
                    Spacer(modifier = Modifier.weight(1f))
                    Text(
                      text = item["price"] as String? ?: "",
                      maxLines = 1,
                      fontSize = 16.sp,
                      fontWeight = FontWeight.Bold,
                      color = AetherTheme.colors.text,
                    )
                  }
                }
              }
            }
          }
        }
      }
    }
  }
}
