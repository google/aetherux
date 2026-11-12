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
  Row(
    modifier = modifier.tutorialHeaderContainer().fillMaxWidth(),
    horizontalArrangement = Arrangement.SpaceBetween,
    verticalAlignment = Alignment.CenterVertically,
  ) {
    // Tutorial Hub button
    Button(
      onClick = { navigate(homePath, prefetch = "hover", transition = "fade") },
      variant = ComponentVariant.Ghost,
      size = ComponentSize.Sm,
      modifier = Modifier.tutorialNavPill(),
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
        Button(
          onClick = { navigate(prevPath, prefetch = "hover", transition = "slide-right") },
          variant = ComponentVariant.Ghost,
          size = ComponentSize.Sm,
          modifier = Modifier.tutorialNavPill(),
        ) {
          Text(text = prevLabel, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
        }
      }

      // Next button
      if (nextPath != null) {
        Button(
          onClick = { navigate(nextPath, prefetch = "eager", transition = "slide-left") },
          variant = ComponentVariant.Ghost,
          size = ComponentSize.Sm,
          modifier = Modifier.tutorialNavPill(),
        ) {
          Text(text = nextLabel, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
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
