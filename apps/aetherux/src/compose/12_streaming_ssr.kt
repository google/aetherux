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
import androidx.compose.ui.text.font.*
import androidx.compose.ui.unit.*
import com.google.aetherux.*
import com.google.aetherux.styles.*

@Screen(
  title = "Lesson 12: Server-side streaming and Suspense",
  description =
    "Out-of-order HTML chunk streaming, Suspense boundaries, and zero-JS progressive hydration in Aether.",
)
@Composable
fun StreamingSsrScreen() {
  Column(modifier = Modifier.tutorialScreenContainer()) {
    TutorialHeader(prevPath = "11_inpage_navigation", nextPath = "13_component_gallery")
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
            text = "Lesson 12: Server-side streaming and Suspense",
            modifier = Modifier.tutorialTitleLarge().a11yHeadingLevel(1),
          )
          Text(
            text =
              "Learn how out-of-order HTML stream chunks and Suspense boundaries deliver fast initial time-to-first-byte (TTFB) shells with minimal layout shifts.",
            modifier = Modifier.tutorialBodyMedium(),
          )
        }

        // Above the Suspense Boundary - Delivered in Chunk 1
        Column(
          verticalArrangement = Arrangement.spacedBy(8.dp),
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
        ) {
          Text(
            text = "Initial server shell",
            fontSize = 20.sp,
            fontWeight = FontWeight.Bold,
            color = AetherTheme.colors.text,
            modifier = Modifier.a11yHeadingLevel(2),
          )
          Text(
            text =
              "The server delivers everything above the <Suspense /> boundary synchronously in the first HTTP response chunk, minimizing layout shifts and optimizing network efficiency.",
            color = AetherTheme.colors.textMuted,
            fontSize = 14.sp,
            modifier = Modifier.paragraph(),
          )
        }

        // Declarative Stream Boundary enclosing Streamed Subtree
        Suspense {
          Fallback {
            Box(
              modifier =
                Modifier.tutorialShimmerCard()
                  .className("animate-pulse")
                  .height(100.dp)
                  .clip(RoundedCornerShape(12.dp))
            )
          }

          Column(
            verticalArrangement = Arrangement.spacedBy(8.dp),
            modifier =
              Modifier.padding(16.dp)
                .background(AetherTheme.colors.surfaceSubtle, RoundedCornerShape(12.dp))
                .borderDashed(1.dp, AetherTheme.colors.border),
          ) {
            Text(
              text = "Streamed subtree with Suspense",
              fontSize = 18.sp,
              fontWeight = FontWeight.SemiBold,
              color = AetherTheme.colors.primary,
              modifier = Modifier.a11yHeadingLevel(3),
            )
            Text(
              text =
                "The server streams this section after initial paint using <template> and <script> DOM replacement without requiring client-side stream reader libraries.",
              color = AetherTheme.colors.textMuted,
              fontSize = 14.sp,
              modifier = Modifier.paragraph(),
            )
          }
        }
      }
    }
  }
}
