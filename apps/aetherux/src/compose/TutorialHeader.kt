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
import androidx.compose.ui.text.font.*
import androidx.compose.ui.unit.*
import com.google.aetherux.*
import com.google.aetherux.styles.*

@Composable
fun TutorialHeader(
  prevPath: String? = null,
  prevLabel: String = "◀ Previous",
  nextPath: String? = null,
  nextLabel: String = "Next ▶",
  homePath: String = "00_overview_hub",
  homeLabel: String = "🏠 Tutorial",
  modifier: Modifier = Modifier,
) {
  // The bar spans the screen; its contents line up with the page column.
  Column(modifier = modifier.tutorialHeaderContainer().fillMaxWidth()) {
    Row(
      modifier = Modifier.tutorialHeaderRow().tutorialColumn(),
      horizontalArrangement = Arrangement.SpaceBetween,
      verticalAlignment = Alignment.CenterVertically,
    ) {
      // Tutorial Hub button
      TextButton(
        onClick = { navigate(homePath, prefetch = "hover", transition = "fade") },
        modifier = Modifier.tutorialNavPill().height(ButtonDefaults.ExtraSmallContainerHeight),
        contentPadding = ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
      ) {
        Text(text = homeLabel, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
      }

      // Prev / Next action pill group
      Row(
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
      ) {
        // Previous button
        if (prevPath != null) {
          TextButton(
            onClick = { navigate(prevPath, prefetch = "hover", transition = "slide-right") },
            modifier = Modifier.tutorialNavPill().height(ButtonDefaults.ExtraSmallContainerHeight),
            contentPadding =
              ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
          ) {
            Text(text = prevLabel, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
          }
        }

        // Next button
        if (nextPath != null) {
          TextButton(
            onClick = { navigate(nextPath, prefetch = "eager", transition = "slide-left") },
            modifier = Modifier.tutorialNavPill().height(ButtonDefaults.ExtraSmallContainerHeight),
            contentPadding =
              ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
          ) {
            Text(text = nextLabel, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
          }
        }
      }
    }
  }
}

@Composable
fun tutorialHeader(
  prevPath: String? = null,
  prevLabel: String = "◀ Previous",
  nextPath: String? = null,
  nextLabel: String = "Next ▶",
  homePath: String = "00_overview_hub",
  homeLabel: String = "🏠 Tutorial",
  modifier: Modifier = Modifier,
) {
  TutorialHeader(prevPath, prevLabel, nextPath, nextLabel, homePath, homeLabel, modifier)
}
