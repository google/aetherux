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

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.outlined.FavoriteBorder
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.google.aetherux.AetherTheme
import com.google.aetherux.NativeView
import com.google.aetherux.Screen
import com.google.aetherux.minHeight
import components.GreetingCard

@Screen(title = "Welcome to {{APP_NAME}}! 🚀")
@Composable
fun IndexScreen() {
  var count by remember { mutableStateOf(0) }
  var userName by remember { mutableStateOf("Aether Explorer") }

  Column(
    verticalArrangement = Arrangement.spacedBy(24.dp),
    modifier = Modifier.background(AetherTheme.colors.surface).minHeight("100vh").padding(32.dp),
  ) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
      Text(
        text = "Welcome to {{APP_NAME}}! 🚀",
        fontSize = 28.sp,
        fontWeight = FontWeight.Bold,
        color = AetherTheme.colors.text,
      )
      Text(
        text = "Your clean, cross-platform AetherUX application is ready.",
        fontSize = 16.sp,
        color = AetherTheme.colors.textMuted,
      )
    }

    GreetingCard(name = userName)

    Column(
      verticalArrangement = Arrangement.spacedBy(16.dp),
      modifier =
        Modifier.background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
          .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp))
          .padding(20.dp),
    ) {
      Text(text = "Interactive State Demo", fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
      Text(text = "Current count: $count", fontSize = 14.sp, color = AetherTheme.colors.textMuted)
      Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Icon(
          Icons.Outlined.FavoriteBorder,
          contentDescription = "Favorite",
          tint = AetherTheme.colors.primary,
          modifier = Modifier.size(24.dp),
        )
        Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = null)
      }
      Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Button(
          onClick = { count += 1 },
          modifier =
            Modifier.background(AetherTheme.colors.primary, RoundedCornerShape(8.dp))
              .padding(horizontal = 16.dp, vertical = 10.dp),
        ) {
          Text(text = "Increment Count", color = Color.White)
        }
        Button(
          onClick = { count = 0 },
          modifier =
            Modifier.background(AetherTheme.colors.surface, RoundedCornerShape(8.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(8.dp))
              .padding(horizontal = 16.dp, vertical = 10.dp),
        ) {
          Text(text = "Reset", color = AetherTheme.colors.text)
        }
      }
    }

    NativeView(
      type = "CustomCard",
      props =
        mapOf(
          "title" to "Custom Native View",
          "description" to "This component is rendered inside an isolated native viewport sandbox.",
        ),
    )
  }
}
