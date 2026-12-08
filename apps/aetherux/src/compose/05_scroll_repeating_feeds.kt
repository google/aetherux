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
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.*
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.*
import coil3.compose.AsyncImage
import com.google.aetherux.*
import com.google.aetherux.styles.*

@Screen(
  title = "Lesson 5: Repeated feeds and lists",
  description =
    "Efficient infinite scrolling, lazy viewport hydration, and virtualized feeds in Aether.",
)
@Composable
fun ScrollRepeatingFeedsScreen(newsFeed: List<Map<String, Any?>> = emptyList()) {
  var searchQuery by remember { mutableStateOf("") }

  Column(modifier = Modifier.tutorialScreenContainer()) {
    TutorialHeader(prevPath = "04_navigation_routing", nextPath = "06_gestures_animations")

    Column(modifier = Modifier.weight(1.0f).verticalScroll(rememberScrollState())) {
      Column(
        verticalArrangement = Arrangement.spacedBy(16.dp),
        modifier = Modifier.tutorialColumn().padding(16.dp),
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
            text = "Lesson 5: Repeated feeds and lists",
            modifier = Modifier.tutorialTitleLarge().a11yHeadingLevel(1),
          )
          Text(
            text =
              "Learn how to render dynamic lists using the repeat_items layout loop. Type in the field below to filter list items in real time.",
            modifier = Modifier.tutorialBodyMedium(),
          )
        }

        // Section 1: Server-Side Static Unrolled Feed
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
          Text(
            text = "Server-side static feed (unfiltered)",
            modifier = Modifier.tutorialTitleMedium().a11yHeadingLevel(2),
          )
          Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
            LazyColumn {
              items(newsFeed, key = { it["id"] as String }) { item ->
                Column(
                  verticalArrangement = Arrangement.spacedBy(8.dp),
                  modifier =
                    Modifier.padding(12.dp)
                      .background(AetherTheme.colors.surfaceSubtle, RoundedCornerShape(12.dp))
                      .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
                ) {
                  Row(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    modifier = Modifier.fillMaxWidth(),
                  ) {
                    Box(
                      modifier =
                        Modifier.padding(horizontal = 6.dp, vertical = 2.dp)
                          .background(AetherTheme.colors.accentSubtle, RoundedCornerShape(4.dp))
                    ) {
                      Text(
                        text = item["category"] as String,
                        color = AetherTheme.colors.accent,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.Bold,
                      )
                    }
                    Text(
                      text = item["source"] as String,
                      color = AetherTheme.colors.textMuted,
                      fontSize = 12.sp,
                    )
                    Spacer(modifier = Modifier.weight(1.0f))
                    Text(
                      text = item["time"] as String,
                      color = AetherTheme.colors.textMuted,
                      fontSize = 12.sp,
                    )
                  }
                  Text(
                    text = item["title"] as String,
                    color = AetherTheme.colors.text,
                    fontSize = 14.sp,
                    fontWeight = FontWeight.Bold,
                    modifier = Modifier.paragraph(),
                  )
                }
              }
            }
          }
        }

        // Section 2: Client-Side Dynamic Repeater Feed
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
          Text(
            text = "Client-side dynamic repeater feed (real-time filter)",
            modifier = Modifier.tutorialTitleMedium().a11yHeadingLevel(2),
          )
          Box(modifier = Modifier.padding(4.dp).fillMaxWidth()) {
            OutlinedTextField(
              value = searchQuery,
              onValueChange = { searchQuery = it },
              placeholder = { Text("Filter feed items") },
              keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
              singleLine = true,
            )
          }
          Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
            LazyColumn {
              items(
                newsFeed.filter { item ->
                  searchQuery.isEmpty() ||
                    (item["title"] as String? ?: "").lowercase().contains(searchQuery.lowercase()) ||
                    (item["source"] as String? ?: "").lowercase().contains(searchQuery.lowercase())
                },
                key = { it["id"] as String },
              ) { item ->
                Column(
                  verticalArrangement = Arrangement.spacedBy(8.dp),
                  modifier =
                    Modifier.padding(12.dp)
                      .background(AetherTheme.colors.surfaceContainer, RoundedCornerShape(12.dp))
                      .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
                ) {
                  Row(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    modifier = Modifier.fillMaxWidth(),
                  ) {
                    Box(
                      modifier =
                        Modifier.padding(horizontal = 6.dp, vertical = 2.dp)
                          .background(AetherTheme.colors.primarySubtle, RoundedCornerShape(4.dp))
                    ) {
                      Text(
                        text = item["category"] as String,
                        color = AetherTheme.colors.primary,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.Bold,
                      )
                    }
                    Text(
                      text = item["source"] as String,
                      color = AetherTheme.colors.textMuted,
                      fontSize = 12.sp,
                    )
                    Spacer(modifier = Modifier.weight(1.0f))
                    Text(
                      text = item["time"] as String,
                      color = AetherTheme.colors.textMuted,
                      fontSize = 12.sp,
                    )
                  }
                  Text(
                    text = item["title"] as String,
                    color = AetherTheme.colors.text,
                    fontSize = 14.sp,
                    fontWeight = FontWeight.Bold,
                    modifier = Modifier.paragraph(),
                  )
                  Box(modifier = Modifier.height(100.dp).clip(RoundedCornerShape(6.dp))) {
                    AsyncImage(
                      model = item["imageUrl"] as String,
                      contentDescription = item["title"] as String,
                      contentScale = ContentScale.Crop,
                      modifier = Modifier.fillMaxSize().zoomable().gallery("news-feed"),
                    )
                  }
                }
              }
            }
          }

          // Scroll-triggered lazy subcomponent
          Column(
            verticalArrangement = Arrangement.spacedBy(8.dp),
            modifier = Modifier.padding(top = 12.dp),
          ) {
            Text(
              text = "Scroll-triggered lazy subcomponent",
              modifier = Modifier.tutorialTitleMedium().a11yHeadingLevel(2),
            )
            LazyView(src = "lazy_feed_item", modifier = Modifier.minHeight(140.dp).fillMaxWidth()) {
              Box(
                modifier =
                  Modifier.tutorialShimmerCard()
                    .infiniteAnimation("pulse:1500")
                    .height(140.dp)
                    .clip(RoundedCornerShape(12.dp))
              )
            }
          }
        }
      }
    }
  }
}
