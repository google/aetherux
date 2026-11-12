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
  title = "Lesson 5: Repeated feeds and lists",
  description =
    "Efficient infinite scrolling, lazy viewport hydration, and virtualized feeds in Aether.",
)
@Composable
fun ScrollRepeatingFeedsScreen() {
  var searchQuery by remember { mutableStateOf("") }

  Column(modifier = Modifier.tutorialScreenContainer()) {
    TutorialHeader(prevPath = "04_navigation_routing", nextPath = "06_gestures_animations")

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
          text = "Lesson 5: Repeated feeds and lists",
          modifier = Modifier.tutorialTitleLarge().a11yHeadingLevel(1),
        )
        Text(
          text =
            "Learn how to render dynamic lists using the repeat_items layout loop. Type in the field below to filter list items in real time.",
          modifier = Modifier.tutorialBodyMedium().paragraph(),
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
            items("news_feed", key = { it.id }) { item ->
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
                      text = item.category,
                      color = AetherTheme.colors.accent,
                      fontSize = 12.sp,
                      fontWeight = FontWeight.Bold,
                    )
                  }
                  Text(
                    text = item.source,
                    color = AetherTheme.colors.textMuted,
                    fontSize = 12.sp,
                  )
                  Spacer(modifier = Modifier.weight(1.0f))
                  Text(
                    text = item.time,
                    color = AetherTheme.colors.textMuted,
                    fontSize = 12.sp,
                  )
                }
                Text(
                  text = item.title,
                  color = AetherTheme.colors.text,
                  fontSize = 14.sp,
                  fontWeight = FontWeight.Bold,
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
            type = "search",
            singleLine = true,
          )
        }
        Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
          LazyColumn(filterQuery = "searchQuery", filterFields = listOf("title", "source")) {
            items("news_feed", key = { it.id }) { item ->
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
                      text = item.category,
                      color = AetherTheme.colors.primary,
                      fontSize = 12.sp,
                      fontWeight = FontWeight.Bold,
                    )
                  }
                  Text(
                    text = item.source,
                    color = AetherTheme.colors.textMuted,
                    fontSize = 12.sp,
                  )
                  Spacer(modifier = Modifier.weight(1.0f))
                  Text(
                    text = item.time,
                    color = AetherTheme.colors.textMuted,
                    fontSize = 12.sp,
                  )
                }
                Text(
                  text = item.title,
                  color = AetherTheme.colors.text,
                  fontSize = 14.sp,
                  fontWeight = FontWeight.Bold,
                )
                Box(modifier = Modifier.height(100.dp).clip(RoundedCornerShape(6.dp))) {
                  Image(
                    src = item.imageUrl,
                    alt = item.title,
                    contentScale = ContentScale.Crop,
                    zoomable = true,
                    gallery = "news-feed",
                    modifier = Modifier.fillMaxSize(),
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
          LazyView(
            lazyTargetUrl = "lazy_feed_item",
            modifier = Modifier.minHeight(140.dp).fillMaxWidth(),
          ) {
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
