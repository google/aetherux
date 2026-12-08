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
import androidx.compose.foundation.shape.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.*
import androidx.compose.ui.unit.*
import com.google.aetherux.*
import com.google.aetherux.styles.*

@Screen(
  title = "Lesson 11: In-page navigation and smooth scrolling",
  description =
    "Anchor links, smooth programmatic scrolling, sticky headers, and viewport spy in Aether.",
)
@Composable
fun InpageNavigationScreen() {
  Column(modifier = Modifier.tutorialScreenContainer()) {
    TutorialHeader(prevPath = "10_device_integrations", nextPath = "12_streaming_ssr")

    // Dynamic Navigation Sticky Bar
    Box(
      modifier =
        Modifier.padding(12.dp)
          .background(AetherTheme.colors.surface)
          .borderBottom(1.dp, AetherTheme.colors.border)
          .zIndex(10f)
    ) {
      Row(
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
        modifier = Modifier.tutorialColumn().flexWrap("wrap"),
      ) {
        Text(
          text = "Chapters:",
          color = AetherTheme.colors.text,
          fontSize = 14.sp,
          fontWeight = FontWeight.Bold,
        )

        Text(
          text =
            buildAnnotatedString {
              withLink(LinkAnnotation.Url("#intro")) { append("Introduction") }
            },
          color = AetherTheme.colors.textMuted,
          fontSize = 12.sp,
          fontWeight = FontWeight.Medium,
          modifier = Modifier.tutorialNavPill().cursor("pointer"),
        )

        Text(
          text =
            buildAnnotatedString {
              withLink(LinkAnnotation.Url("#features")) { append("Features") }
            },
          color = AetherTheme.colors.textMuted,
          fontSize = 12.sp,
          fontWeight = FontWeight.Medium,
          modifier = Modifier.tutorialNavPill().cursor("pointer"),
        )

        Text(
          text = buildAnnotatedString { withLink(LinkAnnotation.Url("#faq")) { append("FAQ") } },
          color = AetherTheme.colors.textMuted,
          fontSize = 12.sp,
          fontWeight = FontWeight.Medium,
          modifier = Modifier.tutorialNavPill().cursor("pointer"),
        )
      }
    }

    Column(modifier = Modifier.weight(1.0f).verticalScroll(rememberScrollState())) {
      Column(
        verticalArrangement = Arrangement.spacedBy(24.dp),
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
            text = "Lesson 11: In-page navigation and smooth scrolling",
            modifier = Modifier.tutorialTitleLarge().a11yHeadingLevel(1),
          )
          Text(
            text =
              "Implement smooth scrolling anchors and compile responsive navigation links into native web anchors and mobile viewports.",
            modifier = Modifier.tutorialBodyMedium(),
          )
        }

        // Section 1: Introduction
        Column(
          verticalArrangement = Arrangement.spacedBy(8.dp),
          modifier = Modifier.id("intro").padding(bottom = 60.dp),
        ) {
          Text(
            text = "Introduction and overview",
            modifier = Modifier.tutorialTitleMedium().a11yHeadingLevel(2),
          )
          Text(
            text =
              "In-page anchor navigation enables smooth movement across large documents and multi-step workflows. AetherUX lets you define declarative scroll anchors and in-page navigation without writing custom view controllers or manual scroll listeners.\n\nSelect any chapter button in the sticky header bar above to jump directly to target sections. Across Web, Android, and iOS, the Aether runtime automatically calculates container dimensions, accounts for sticky header offsets, and animates the viewport smoothly using native animation curves.",
            color = AetherTheme.colors.textMuted,
            fontSize = 14.sp,
            modifier = Modifier.lineHeight("var(--leading-normal)").whiteSpace("pre-line"),
          )
        }

        // Section 2: Core Features
        Column(
          verticalArrangement = Arrangement.spacedBy(8.dp),
          modifier =
            Modifier.id("features")
              .padding(top = 16.dp, bottom = 60.dp)
              .borderTop(1.dp, AetherTheme.colors.border),
        ) {
          Text(
            text = "Web SDK implementation details",
            modifier = Modifier.tutorialTitleMedium().a11yHeadingLevel(2),
          )
          Text(
            text =
              "AetherUX compiles declarative layout trees into binary payloads and client-side JavaScript bundles. When compiling in-page anchor actions on the Web:\n\n1. Semantic HTML compilation: Section headings automatically map to semantic tags (h1–h6), while navigational buttons compile to accessible anchor elements (a).\n\n2. Isolated container scrolling: Instead of triggering full-window document jumps, the Web SDK runtime inspects the DOM tree to locate the nearest scrollable ScrollView container (overflow-y: auto).\n\n3. Exact delta calculations: The runtime computes relative offset coordinates (targetScrollTop = scrollTop + (elTop - containerTop)) and executes smooth scrolling without shifting outer application shells or iframe viewports.",
            color = AetherTheme.colors.textMuted,
            fontSize = 14.sp,
            modifier = Modifier.lineHeight("var(--leading-normal)").whiteSpace("pre-line"),
          )
        }

        // Section 3: FAQ
        Column(
          verticalArrangement = Arrangement.spacedBy(8.dp),
          modifier =
            Modifier.id("faq")
              .padding(top = 16.dp, bottom = 120.dp)
              .borderTop(1.dp, AetherTheme.colors.border),
        ) {
          Text(
            text = "Frequently asked questions",
            modifier = Modifier.tutorialTitleMedium().a11yHeadingLevel(2),
          )
          Text(
            text =
              "Q: How does in-page navigation maintain cross-platform parity?\nAetherUX achieves identical behavior across Web, Android, iOS, and Windows. While Web uses DOM-isolated scrollIntoView and scrollTo APIs, Android Compose leverages ScrollState.animateScrollToItem(), and iOS SwiftUI uses ScrollViewReader.scrollTo(). All platforms respect your declarative anchor IDs cleanly.\n\nQ: Can in-page anchor actions be combined with state updates?\nYes! In-page anchor actions can be chained alongside state mutations, dynamic analytics event logging, or programmatic focus requests within a single declarative event handler.\n\nQ: What happens if a target anchor ID is missing or conditionally rendered?\nThe Aether runtime performs safe target resolution. If a target ID is temporarily hidden or not yet mounted in the active view hierarchy, the navigation request degrades gracefully without throwing runtime errors or disrupting the user experience.",
            color = AetherTheme.colors.textMuted,
            fontSize = 14.sp,
            modifier = Modifier.lineHeight("var(--leading-normal)").whiteSpace("pre-line"),
          )

          Text(
            text =
              buildAnnotatedString {
                withLink(LinkAnnotation.Url("#intro")) { append("Scroll to top") }
              },
            color = AetherTheme.colors.primary,
            fontSize = 12.sp,
            fontWeight = FontWeight.Bold,
            modifier = Modifier.marginTop(16.dp).alignSelf("flex-start").cursor("pointer"),
          )
        }
      }
    }
  }
}
