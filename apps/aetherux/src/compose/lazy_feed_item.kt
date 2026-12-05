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
fun LazyFeedItem() {
  Column(
    verticalArrangement = Arrangement.spacedBy(6.dp),
    modifier =
      Modifier.padding(16.dp)
        .background(AetherTheme.colors.primarySubtle, RoundedCornerShape(12.dp))
        .border(2.dp, AetherTheme.colors.primary, RoundedCornerShape(12.dp)),
  ) {
    Row(
      horizontalArrangement = Arrangement.spacedBy(8.dp),
      verticalAlignment = Alignment.CenterVertically,
    ) {
      Box(
        modifier =
          Modifier.padding(horizontal = 6.dp, vertical = 2.dp)
            .background(AetherTheme.colors.primary, RoundedCornerShape(4.dp))
      ) {
        Text(
          text = "Lazy loaded",
          color = AetherTheme.colors.onPrimary,
          fontSize = 12.sp,
          fontWeight = FontWeight.Bold,
        )
      }
      Text(
        text = "Featured subcomponent stream",
        color = AetherTheme.colors.primary,
        fontSize = 12.sp,
      )
    }

    Text(
      text = "Dynamic viewport component activated",
      modifier = Modifier.a11yHeadingLevel(3),
      color = AetherTheme.colors.primary,
      fontSize = 16.sp,
      fontWeight = FontWeight.Bold,
    )
    Text(
      text =
        "The application streamed and mounted this component bundle dynamically when you scrolled to the bottom of the feed.",
      color = AetherTheme.colors.primary,
      fontSize = 12.sp,
      modifier = Modifier.paragraph(),
    )
  }
}
