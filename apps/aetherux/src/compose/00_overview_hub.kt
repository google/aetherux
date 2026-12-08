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

import androidx.compose.animation.*
import androidx.compose.animation.core.*
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.text.font.*
import androidx.compose.ui.unit.*
import coil3.compose.AsyncImage
import com.google.aetherux.*
import com.google.aetherux.styles.*

@Screen(
  title = "Aether Tutorial",
  description = "Cross-platform Server-Driven UI engine with native performance.",
)
@Composable
fun OverviewHubScreen() {
  val theme = rememberSystemState("theme")
  val isDark = theme == "dark"
  Column(modifier = Modifier.tutorialScreenContainer()) {
    // Header
    Box(
      modifier =
        Modifier.padding(16.dp)
          .background(AetherTheme.colors.surface)
          .borderBottom(1.dp, AetherTheme.colors.border)
    ) {
      Row(
        modifier = Modifier.tutorialColumn(),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
      ) {
        Row(
          modifier = Modifier.width("auto").flexShrink(0f).clickable { navigate("/compose/index") },
          horizontalArrangement = Arrangement.spacedBy(8.dp),
          verticalAlignment = Alignment.CenterVertically,
        ) {
          AsyncImage(
            model =
              if (isDark) "/images/aetherux_logo_white.svg" else "/images/aetherux_logo_black.svg",
            contentDescription = "AetherUX",
            modifier = Modifier.width(132.dp).height(22.dp).flexShrink(0f),
          )
        }
        Text(text = "Tutorial overview", modifier = Modifier.tutorialHeaderSubtitle())
      }
    }

    // Intro Card & Curriculum
    Column(modifier = Modifier.weight(1.0f).verticalScroll(rememberScrollState())) {
      Column(
        verticalArrangement = Arrangement.spacedBy(16.dp),
        modifier = Modifier.tutorialColumn().padding(16.dp),
      ) {
        Column(
          verticalArrangement = Arrangement.spacedBy(8.dp),
          modifier = Modifier.tutorialCardSurface(),
        ) {
          Text(text = "Aether Tutorial", modifier = Modifier.tutorialTitleLarge().a11yHeadingLevel(1))
          Text(
            text =
              "This interactive workspace provides a progressive tutorial suite. Select any card below to load the source code into your editor and preview the layout in the simulators.",
            color = AetherTheme.colors.textMuted,
            fontSize = 14.sp,
            modifier = Modifier.paragraph(),
          )
        }

        Text(
          text = "Onboarding curriculum",
          modifier = Modifier.tutorialTitleMedium().a11yHeadingLevel(2),
        )

        // Grid of Tutorial Cards
        Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
          // Step 1
          Column(
            verticalArrangement = Arrangement.spacedBy(6.dp),
            modifier =
              Modifier.tutorialCardInteractive()
                .background(Color(99, 102, 241).copy(alpha = 0.14f))
                .clickable { navigate("01_layout_fundamentals", prefetch = "eager") },
          ) {
            Text(text = "1. Layout and primitives", modifier = Modifier.a11yHeadingLevel(3))
            Text(
              text =
                "Learn how to use foundational layout primitives: Box, Stack, custom spacing, typography, and static assets.",
              color = AetherTheme.colors.textMuted,
              fontSize = 12.sp,
              modifier = Modifier.paragraph(),
            )
          }

          // Step 2
          Column(
            verticalArrangement = Arrangement.spacedBy(6.dp),
            modifier =
              Modifier.tutorialCardInteractive()
                .background(Color(59, 130, 246).copy(alpha = 0.14f))
                .clickable { navigate("02_interactive_states") },
          ) {
            Text(text = "2. State and user inputs", modifier = Modifier.a11yHeadingLevel(3))
            Text(
              text = "Accept text input and trigger state updates using action bindings.",
              color = AetherTheme.colors.textMuted,
              fontSize = 12.sp,
              modifier = Modifier.paragraph(),
            )
          }

          // Step 3
          Column(
            verticalArrangement = Arrangement.spacedBy(6.dp),
            modifier =
              Modifier.tutorialCardInteractive()
                .background(Color(6, 182, 212).copy(alpha = 0.14f))
                .clickable { navigate("03_design_tokens_theming") },
          ) {
            Text(text = "3. Design tokens and theming", modifier = Modifier.a11yHeadingLevel(3))
            Text(
              text =
                "Support light and dark themes using semantic design tokens and accessibility labels.",
              color = AetherTheme.colors.textMuted,
              fontSize = 12.sp,
              modifier = Modifier.paragraph(),
            )
          }

          // Step 4
          Column(
            verticalArrangement = Arrangement.spacedBy(6.dp),
            modifier =
              Modifier.tutorialCardInteractive()
                .background(Color(16, 185, 129).copy(alpha = 0.14f))
                .clickable { navigate("04_navigation_routing") },
          ) {
            Text(text = "4. Multi-screen navigation", modifier = Modifier.a11yHeadingLevel(3))
            Text(
              text = "Embed routing tables with URL-synced client-side navigation transitions.",
              color = AetherTheme.colors.textMuted,
              fontSize = 12.sp,
              modifier = Modifier.paragraph(),
            )
          }

          // Step 5
          Column(
            verticalArrangement = Arrangement.spacedBy(6.dp),
            modifier =
              Modifier.tutorialCardInteractive()
                .background(Color(245, 158, 11).copy(alpha = 0.14f))
                .clickable { navigate("05_scroll_repeating_feeds") },
          ) {
            Text(text = "5. Repeated feeds and lists", modifier = Modifier.a11yHeadingLevel(3))
            Text(
              text = "Render dynamic scrollable lists from structured array data.",
              color = AetherTheme.colors.textMuted,
              fontSize = 12.sp,
              modifier = Modifier.paragraph(),
            )
          }

          // Step 6
          Column(
            verticalArrangement = Arrangement.spacedBy(6.dp),
            modifier =
              Modifier.tutorialCardInteractive()
                .background(Color(249, 115, 22).copy(alpha = 0.14f))
                .clickable { navigate("06_gestures_animations") },
          ) {
            Text(text = "6. Gestures and animations", modifier = Modifier.a11yHeadingLevel(3))
            Text(
              text = "Handle drag gestures and configure spring or ease animations.",
              color = AetherTheme.colors.textMuted,
              fontSize = 12.sp,
              modifier = Modifier.paragraph(),
            )
          }

          // Step 7
          Column(
            verticalArrangement = Arrangement.spacedBy(6.dp),
            modifier =
              Modifier.tutorialCardInteractive()
                .background(Color(244, 63, 94).copy(alpha = 0.14f))
                .clickable { navigate("07_vector_canvas") },
          ) {
            Text(text = "7. 2D and 3D graphics", modifier = Modifier.a11yHeadingLevel(3))
            Text(
              text = "Draw lines, cubic curves, rectangles, and custom fills with graphics commands.",
              color = AetherTheme.colors.textMuted,
              fontSize = 12.sp,
              modifier = Modifier.paragraph(),
            )
          }

          // Step 8
          Column(
            verticalArrangement = Arrangement.spacedBy(6.dp),
            modifier =
              Modifier.tutorialCardInteractive()
                .background(Color(168, 85, 247).copy(alpha = 0.14f))
                .clickable { navigate("08_rich_third_party_views") },
          ) {
            Text(text = "8. Web sandboxes and native views", modifier = Modifier.a11yHeadingLevel(3))
            Text(
              text = "Embed Google Maps, video player viewports, and custom sandboxed HTML blocks.",
              color = AetherTheme.colors.textMuted,
              fontSize = 12.sp,
              modifier = Modifier.paragraph(),
            )
          }

          // Step 9
          Column(
            verticalArrangement = Arrangement.spacedBy(6.dp),
            modifier =
              Modifier.tutorialCardInteractive()
                .background(Color(99, 102, 241).copy(alpha = 0.14f))
                .clickable { navigate("09_todomvc") },
          ) {
            Text(text = "9. Complete application: TodoMVC", modifier = Modifier.a11yHeadingLevel(3))
            Text(
              text =
                "Explore a stateful task list tracking additions, completions, filtering, and removals.",
              color = AetherTheme.colors.textMuted,
              fontSize = 12.sp,
              modifier = Modifier.paragraph(),
            )
          }

          // Step 10
          Column(
            verticalArrangement = Arrangement.spacedBy(6.dp),
            modifier =
              Modifier.tutorialCardInteractive()
                .background(Color(59, 130, 246).copy(alpha = 0.14f))
                .clickable { navigate("10_device_integrations") },
          ) {
            Text(
              text = "10. Native device and OS integrations",
              modifier = Modifier.a11yHeadingLevel(3),
            )
            Text(
              text =
                "Test hardware and system integrations across mobile, desktop, and web platforms.",
              color = AetherTheme.colors.textMuted,
              fontSize = 12.sp,
              modifier = Modifier.paragraph(),
            )
          }

          // Step 11
          Column(
            verticalArrangement = Arrangement.spacedBy(6.dp),
            modifier =
              Modifier.tutorialCardInteractive()
                .background(Color(6, 182, 212).copy(alpha = 0.14f))
                .clickable { navigate("11_inpage_navigation") },
          ) {
            Text(
              text = "11. In-page navigation and smooth scrolling",
              modifier = Modifier.a11yHeadingLevel(3),
            )
            Text(
              text =
                "Implement smooth scrolling anchors and compile responsive navigation links into native web anchor tags and mobile viewports.",
              color = AetherTheme.colors.textMuted,
              fontSize = 12.sp,
              modifier = Modifier.paragraph(),
            )
          }

          // Step 12
          Column(
            verticalArrangement = Arrangement.spacedBy(6.dp),
            modifier =
              Modifier.tutorialCardInteractive()
                .background(Color(16, 185, 129).copy(alpha = 0.14f))
                .clickable { navigate("12_streaming_ssr") },
          ) {
            Text(
              text = "12. Streaming server-side rendering (SSR) and Suspense",
              modifier = Modifier.a11yHeadingLevel(3),
            )
            Text(
              text =
                "Deliver initial shells in the first HTTP chunk while streaming complex subtrees asynchronously.",
              color = AetherTheme.colors.textMuted,
              fontSize = 12.sp,
              modifier = Modifier.paragraph(),
            )
          }

          // Step 13
          Column(
            verticalArrangement = Arrangement.spacedBy(6.dp),
            modifier =
              Modifier.tutorialCardInteractive()
                .background(Color(245, 158, 11).copy(alpha = 0.14f))
                .clickable { navigate("13_component_gallery") },
          ) {
            Text(text = "13. Standard components gallery", modifier = Modifier.a11yHeadingLevel(3))
            Text(
              text =
                "Explore Aether's suite of multiplatform standard components: Switch, Checkbox, RadioGroup, Picker, SegmentedControl, Slider, Pickers, Dialog, and Drawer.",
              color = AetherTheme.colors.textMuted,
              fontSize = 12.sp,
              modifier = Modifier.paragraph(),
            )
          }

          // Step 14
          Column(
            verticalArrangement = Arrangement.spacedBy(6.dp),
            modifier =
              Modifier.tutorialCardInteractive()
                .background(Color(249, 115, 22).copy(alpha = 0.14f))
                .clickable { navigate("14_offline") },
          ) {
            Text(
              text = "14. Offline resilience and persistence",
              modifier = Modifier.a11yHeadingLevel(3),
            )
            Text(
              text =
                "Pre-cache layout manifests in IndexedDB during idle time for fast offline navigation and persistence.",
              color = AetherTheme.colors.textMuted,
              fontSize = 12.sp,
              modifier = Modifier.paragraph(),
            )
          }

          // Step 15
          Column(
            verticalArrangement = Arrangement.spacedBy(6.dp),
            modifier =
              Modifier.tutorialCardInteractive()
                .background(Color(244, 63, 94).copy(alpha = 0.14f))
                .clickable { navigate("15_async_resources") },
          ) {
            Text(
              text = "15. Async resources and state deltas",
              modifier = Modifier.a11yHeadingLevel(3),
            )
            Text(
              text =
                "Fetch remote feeds declaratively with useQuery and dispatch atomic state mutations (append, update, remove).",
              color = AetherTheme.colors.textMuted,
              fontSize = 12.sp,
              modifier = Modifier.paragraph(),
            )
          }

          // Step 16
          Column(
            verticalArrangement = Arrangement.spacedBy(6.dp),
            modifier =
              Modifier.tutorialCardInteractive()
                .background(Color(168, 85, 247).copy(alpha = 0.14f))
                .clickable { navigate("16_entities") },
          ) {
            Text(
              text = "16. Normalized entities and cross-screen sync",
              modifier = Modifier.a11yHeadingLevel(3),
            )
            Text(
              text =
                "Zero-copy normalized entity store with direct memory slab mapping, cross-screen reactive sync, and real-network optimistic rollbacks.",
              color = AetherTheme.colors.textMuted,
              fontSize = 12.sp,
              modifier = Modifier.paragraph(),
            )
          }

          // Step 17
          Column(
            verticalArrangement = Arrangement.spacedBy(6.dp),
            modifier =
              Modifier.tutorialCardInteractive()
                .background(Color(99, 102, 241).copy(alpha = 0.14f))
                .clickable { navigate("17_i18n") },
          ) {
            Text(text = "17. Internationalization", modifier = Modifier.a11yHeadingLevel(3))
            Text(
              text =
                "Translated messages, plural and ordinal rules, locale-aware number and date formatting, right-to-left layout, and localized validation messages.",
              color = AetherTheme.colors.textMuted,
              fontSize = 12.sp,
              modifier = Modifier.paragraph(),
            )
          }
        }
      }
    }
  }
}
