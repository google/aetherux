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
import androidx.compose.ui.text.style.*
import androidx.compose.ui.unit.*
import com.google.aetherux.*
import com.google.aetherux.styles.*

@Screen(
  title = "Lesson 2: State and user inputs",
  description = "Explore reactive local state, session state, and form controls in Aether.",
)
@Composable
fun InteractiveStatesScreen() {
  val theme = rememberSystemState("theme")
  Column(modifier = Modifier.tutorialScreenContainer()) {
    TutorialHeader(prevPath = "01_layout_fundamentals", nextPath = "03_design_tokens_theming")

    var count by remember { mutableIntStateOf(0) }
    var stepValue by remember { mutableIntStateOf(1) }
    var username by rememberSessionState("username", "")
    var zipcode by remember { mutableStateOf("") }
    // Derived on every recomposition rather than stored: the error clears as soon as the text
    // is a five-digit ZIP code, with no handler to keep in sync.
    val zipRegex = remember { Regex("^[0-9]{5}$") }
    val zipInvalid = zipcode != "" && !zipRegex.matches(zipcode)
    var bio by rememberSessionState("bio", "")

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
            text = "Lesson 2: State and user inputs",
            modifier = Modifier.tutorialTitleLarge().a11yHeadingLevel(1),
          )
          Text(
            text =
              "Learn how to accept text input and bind user interactions, such as taps and typing, to dynamic local variables.",
            modifier = Modifier.tutorialBodyMedium(),
          )
        }

        Text(
          text = "State-driven UI updates",
          modifier = Modifier.tutorialTitleMedium().a11yHeadingLevel(2),
        )

        // Section 1: Button Counter
        Box(
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp))
        ) {
          Column(
            verticalArrangement = Arrangement.spacedBy(8.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
          ) {
            Text(text = "Reactive counter", modifier = Modifier.a11yHeadingLevel(3))

            // Large Counter Display Badge
            Box(
              modifier =
                Modifier.padding(16.dp)
                  .background(AetherTheme.colors.primarySubtle, RoundedCornerShape(24.dp))
                  .size(80.dp),
              contentAlignment = Alignment.Center,
            ) {
              Text(
                text = count.toString(),
                color = AetherTheme.colors.primary,
                textAlign = TextAlign.Center,
                modifier =
                  Modifier.id("badge_counter_text")
                    .tutorialDisplay()
                    .fillMaxWidth()
                    .display("inline-block"),
              )
            }

            Row(
              modifier = Modifier.fillMaxWidth().flexWrap("wrap"),
              horizontalArrangement = Arrangement.spacedBy(16.dp, Alignment.CenterHorizontally),
            ) {
              FilledTonalButton(onClick = { count -= 1 }) { Text("Decrement") }

              FilledTonalButton(onClick = { count += 1 }) { Text("Increment") }
            }
          }
        }

        // Section 2: Input Box Bindings
        Column(
          verticalArrangement = Arrangement.spacedBy(12.dp),
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
        ) {
          Text(text = "Dynamic text input", modifier = Modifier.a11yHeadingLevel(3))

          OutlinedTextField(
            value = username,
            onValueChange = { username = it },
            placeholder = { Text("Type your name") },
            singleLine = true,
          )

          Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
            OutlinedTextField(
              value = zipcode,
              onValueChange = { zipcode = it },
              placeholder = { Text("Enter five-digit ZIP code") },
              isError = zipInvalid,
              singleLine = true,
              modifier =
                Modifier.title("Enter a five-digit ZIP code").a11yHint("Enter a five-digit ZIP code"),
            )
            if (zipInvalid) {
              Text(
                text = "Enter a five-digit ZIP code",
                color = Color("var(--color-error, #ef4444)"),
                fontSize = 12.sp,
              )
            }
          }

          OutlinedTextField(
            value = bio,
            onValueChange = { bio = it },
            placeholder = { Text("Type your bio") },
            singleLine = false,
          )

          Box(
            modifier =
              Modifier.padding(12.dp)
                .background(AetherTheme.colors.surfaceSubtle, RoundedCornerShape(8.dp))
                .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(8.dp))
          ) {
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
              Text(text = "Hello,", color = AetherTheme.colors.textMuted, fontSize = 14.sp)
              Text(
                text = if (username == "") "Stranger" else username + "!",
                color = AetherTheme.colors.primary,
                fontSize = 14.sp,
                fontWeight = FontWeight.Bold,
              )
            }
          }

          Column(
            verticalArrangement = Arrangement.spacedBy(6.dp),
            modifier =
              Modifier.padding(12.dp)
                .background(
                  if (theme == "dark") Color(0xFF0F172A) else Color(0xFFF8FAFC),
                  RoundedCornerShape(8.dp),
                ),
          ) {
            Text(
              text = "Bio:",
              color = AetherTheme.colors.textMuted,
              fontSize = 12.sp,
              fontWeight = FontWeight.Bold,
            )
            Text(
              text = bio.ifEmpty { "No bio provided" },
              color = AetherTheme.colors.text,
              fontSize = 14.sp,
            )
          }
        }
      }
    }
  }
}
