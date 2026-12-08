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
  title = "Lesson 14: Offline resilience and persistence",
  description =
    "Eager layout manifests, IndexedDB offline state, and zero-waterfall multiplatform rendering in Aether.",
  offline = "eager",
)
class OfflineScreen {
  companion object {
    // Remix-Style Loader: Prepares initial dynamic state on the backend
    fun loader(): Map<String, Any> {
      return mapOf(
        "news_feed" to
          listOf(
            mapOf(
              "id" to "story_1",
              "title" to "Offline-first server-driven UI architecture in production",
              "summary" to
                "How Aether caches layout ASTs and dynamic state in local client storage for 0ms cold paint.",
              "timestamp" to "Just now",
            ),
            mapOf(
              "id" to "story_2",
              "title" to "Zero-Waterfall Multiplatform Rendering",
              "summary" to
                "Eliminating client-side network roundtrips with pre-bound server-driven state.",
              "timestamp" to "5m ago",
            ),
          )
      )
    }

    // Remix-Style Action: Handles mutations and returns state deltas
    fun action(payload: Map<String, Any>): Map<String, Any> {
      return mapOf("last_synced" to System.currentTimeMillis(), "status" to "synced")
    }
  }

  @Composable
  fun Content(newsFeed: List<Map<String, Any?>> = emptyList()) {
    Column(modifier = Modifier.tutorialScreenContainer()) {
      TutorialHeader(prevPath = "13_component_gallery", nextPath = "15_async_resources")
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
              text = "Lesson 14: Offline resilience and persistence",
              modifier = Modifier.tutorialTitleLarge().a11yHeadingLevel(1),
            )
            Text(
              text =
                "Learn how eager layout manifests and multi-tier IndexedDB storage enable fast startup rendering and offline network resilience.",
              modifier = Modifier.tutorialBodyMedium(),
            )
          }

          // Offline Engine Architecture Overview
          Column(
            verticalArrangement = Arrangement.spacedBy(8.dp),
            modifier =
              Modifier.padding(16.dp)
                .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
                .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
          ) {
            Text(
              text = "Offline resilience",
              fontSize = 20.sp,
              fontWeight = FontWeight.Bold,
              color = AetherTheme.colors.text,
              modifier = Modifier.a11yHeadingLevel(2),
            )
            Text(
              text =
                "This screen uses offline=\"eager\" to pre-cache the page layout manifest during idle time. Dynamic state data is injected by the backend and cached in local client storage (IndexedDB on Web, SQLite on Mobile) for fast offline cold paints.",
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
              text = "Persisted data feed (cached layout)",
              fontSize = 16.sp,
              fontWeight = FontWeight.SemiBold,
              color = AetherTheme.colors.primary,
              modifier = Modifier.a11yHeadingLevel(3),
            )
            Text(
              text =
                "The news feed below is bound directly to the layout and cached locally. If you disable your network connection, Aether loads the layout and renders cached data immediately from client storage without network waterfalls.",
              color = AetherTheme.colors.textMuted,
              fontSize = 14.sp,
              modifier = Modifier.paragraph(),
            )
          }

          // Render Persisted Feed Items
          Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
            LazyColumn {
              items(newsFeed, key = { it["id"] as String }) { item ->
                Column(
                  verticalArrangement = Arrangement.spacedBy(8.dp),
                  modifier =
                    Modifier.padding(12.dp)
                      .background(AetherTheme.colors.surfaceContainer, RoundedCornerShape(12.dp))
                      .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
                ) {
                  Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                  ) {
                    Box(
                      modifier =
                        Modifier.padding(horizontal = 6.dp, vertical = 2.dp)
                          .background(AetherTheme.colors.primarySubtle, RoundedCornerShape(4.dp))
                    ) {
                      Text(
                        text = item["category"] as String,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.Bold,
                        color = AetherTheme.colors.primary,
                      )
                    }
                    Text(
                      text = item["source"] as String,
                      fontSize = 12.sp,
                      color = AetherTheme.colors.textMuted,
                    )
                    Spacer(modifier = Modifier.weight(1.0f))
                    Text(
                      text = item["time"] as String,
                      fontSize = 12.sp,
                      color = AetherTheme.colors.textMuted,
                    )
                  }
                  Text(
                    text = item["title"] as String,
                    fontSize = 14.sp,
                    fontWeight = FontWeight.Bold,
                    color = AetherTheme.colors.text,
                    modifier = Modifier.paragraph(),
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
