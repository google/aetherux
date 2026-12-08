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
import androidx.compose.ui.draw.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.*
import androidx.compose.ui.unit.*
import coil3.compose.AsyncImage
import com.google.aetherux.*
import com.google.aetherux.styles.*

@Screen(
  title = "Lesson 1: Layout primitives",
  description = "Master flexbox, responsive stacks, and alignment in Aether.",
)
@Composable
fun LayoutFundamentalsScreen() {
  Column(modifier = Modifier.tutorialScreenContainer()) {
    TutorialHeader(prevPath = "00_overview_hub", nextPath = "02_interactive_states")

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
            text = "Lesson 1: Layout primitives",
            modifier = Modifier.tutorialTitleLarge().a11yHeadingLevel(1),
          )
          Text(
            text =
              "Learn the foundational building blocks of AetherUX layouts: Stack for vertical or horizontal arrangements, Box for borders and container styles, and typography weights.",
            color = AetherTheme.colors.textMuted,
            fontSize = 14.sp,
            modifier = Modifier.paragraph(),
          )
        }

        Text(
          text = "Layout structures",
          modifier = Modifier.tutorialTitleMedium().a11yHeadingLevel(2),
        )

        // Stack Direction Row Demo
        Column(
          verticalArrangement = Arrangement.spacedBy(8.dp),
          modifier =
            Modifier.padding(16.dp)
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(8.dp)),
        ) {
          Text(text = "Horizontal stack (row layout)", modifier = Modifier.a11yHeadingLevel(4))
          Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Box(
              modifier =
                Modifier.width(60.dp).height(40.dp).background(Color.Red, RoundedCornerShape(6.dp))
            )
            Box(
              modifier =
                Modifier.width(60.dp).height(40.dp).background(Color.Blue, RoundedCornerShape(6.dp))
            )
            Box(
              modifier =
                Modifier.width(60.dp)
                  .height(40.dp)
                  .background(Color.Green, RoundedCornerShape(6.dp))
            )
          }
        }

        // Card Styling Demo
        Column(
          verticalArrangement = Arrangement.spacedBy(12.dp),
          modifier =
            Modifier.padding(16.dp)
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
        ) {
          Text(text = "Style box containers", modifier = Modifier.a11yHeadingLevel(3))

          Box(
            modifier =
              Modifier.height(120.dp).clip(RoundedCornerShape(8.dp)).background(Color(0xFFCBD5E1))
          ) {
            AsyncImage(
              model = "/images/bath.png",
              contentDescription = "Scenic view of the historic Roman Baths",
              contentScale = ContentScale.Crop,
              modifier = Modifier.fillMaxSize(),
            )
          }

          Text(
            text =
              "A Box acts as a generic layout container. By setting borders, padding, shadows, and clipBounds, you can build cards that match native platform styling.",
            color = AetherTheme.colors.textMuted,
            fontSize = 14.sp,
            modifier = Modifier.paragraph(),
          )
        }

        // Typography Weights & Colors
        Column(
          verticalArrangement = Arrangement.spacedBy(8.dp),
          modifier =
            Modifier.padding(16.dp)
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(8.dp)),
        ) {
          Text(text = "Format text and font sizes", modifier = Modifier.a11yHeadingLevel(4))
          Text(
            text = "Headline (2xl / bold)",
            color = AetherTheme.colors.primary,
            fontSize = 24.sp,
            fontWeight = FontWeight.Bold,
            modifier = Modifier.lineHeight("var(--leading-tight)"),
          )
          Text(
            text = "Subheadline (lg / semibold)",
            color = AetherTheme.colors.text,
            fontSize = 18.sp,
            fontWeight = FontWeight.SemiBold,
            modifier = Modifier.lineHeight("var(--leading-snug)"),
          )
          Text(
            text = "Body text (base / regular)",
            color = AetherTheme.colors.text,
            fontSize = 16.sp,
            fontWeight = FontWeight.Normal,
            modifier = Modifier.lineHeight("var(--leading-normal)"),
          )
          Text(
            text = "Caption or secondary metadata (xs / muted)",
            color = AetherTheme.colors.textMuted,
            fontSize = 12.sp,
            fontWeight = FontWeight.Medium,
            modifier = Modifier.lineHeight("var(--leading-normal)"),
          )
        }
      }
    }
  }
}
