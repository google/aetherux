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
import androidx.navigation.compose.*
import com.google.aetherux.*
import com.google.aetherux.styles.*

@Screen(
  title = "Lesson 4: Navigation and routing",
  description =
    "Master stack routing, nested views, declarative URL transitions, and deep linking in Aether.",
)
@Composable
fun NavigationRoutingScreen() {
  val navController = rememberNavController()
  NavHost(
    navController = navController,
    startDestination = "/home",
    historyMode = "browser",
    title = "Lesson 4: Navigation and routing",
    modifier = Modifier.fillMaxSize().a11yHint("Lesson 4: Navigation and routing"),
  ) {
    // Route 1: Home screen
    composable(
      route = "/home",
      title = "Lesson 4: Navigation and routing home",
      modifier = Modifier.a11yHint("Lesson 4: Navigation and routing home"),
    ) {
      Column(modifier = Modifier.tutorialScreenContainer()) {
        TutorialHeader(
          prevPath = "03_design_tokens_theming",
          nextPath = "05_scroll_repeating_feeds",
        )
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
                text = "Lesson 4: Navigation and routing",
                modifier = Modifier.tutorialTitleLarge().a11yHeadingLevel(1),
              )
              Text(
                text =
                  "Learn how to handle multi-screen routing with client-side navigation using declarative Router and Route tags.",
                modifier = Modifier.tutorialBodyMedium(),
              )
            }

            // Demo Content
            Box(
              contentAlignment = Alignment.CenterStart,
              modifier =
                Modifier.padding(24.dp)
                  .background(AetherTheme.colors.surfaceSubtle, RoundedCornerShape(12.dp))
                  .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
            ) {
              Column(
                verticalArrangement = Arrangement.spacedBy(16.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
              ) {
                Text(
                  text = "Sub-route screen: /home",
                  color = AetherTheme.colors.text,
                  fontSize = 16.sp,
                  fontWeight = FontWeight.Medium,
                )
                Text(
                  text =
                    "This is the default view loaded inside the demo's local Router path. Tap below to navigate to a sub-route.",
                  color = AetherTheme.colors.textMuted,
                  fontSize = 14.sp,
                  textAlign = TextAlign.Center,
                  modifier = Modifier.paragraph(),
                )

                // Click to Push screen
                Button(onClick = { navController.navigate("/details") }) {
                  Text("Go to details screen")
                }
              }
            }
          }
        }
      }
    }

    // Route 2: Details screen
    composable(
      route = "/details",
      title = "Lesson 4: Details screen",
      modifier = Modifier.a11yHint("Lesson 4: Details screen"),
    ) {
      Column(modifier = Modifier.fillMaxSize().background(AetherTheme.colors.surface)) {
        // Header
        Box(
          modifier =
            Modifier.padding(12.dp)
              .background(AetherTheme.colors.surfaceContainer)
              .borderBottom(1.dp, AetherTheme.colors.border)
        ) {
          Row(
            modifier = Modifier.tutorialColumn(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
          ) {
            // Back navigation button
            TextButton(
              onClick = { navController.popBackStack() },
              modifier = Modifier.height(ButtonDefaults.ExtraSmallContainerHeight),
              contentPadding =
                ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
            ) {
              Text("Back")
            }
            Spacer(modifier = Modifier.weight(1.0f))
            Text(
              text = "Sub-route details",
              modifier = Modifier.tutorialTitleMedium().a11yHeadingLevel(2),
            )
            Spacer(modifier = Modifier.weight(1.0f))
            Box(modifier = Modifier.width(60.dp).height(1.dp))
          }
        }

        Column(modifier = Modifier.weight(1.0f).verticalScroll(rememberScrollState())) {
          Column(
            verticalArrangement = Arrangement.spacedBy(16.dp),
            modifier = Modifier.tutorialColumn().padding(16.dp),
          ) {
            // Demo Content for /details
            Box(
              contentAlignment = Alignment.CenterStart,
              modifier =
                Modifier.padding(24.dp)
                  .background(AetherTheme.colors.surfaceSubtle, RoundedCornerShape(12.dp))
                  .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
            ) {
              Column(
                verticalArrangement = Arrangement.spacedBy(16.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
              ) {
                Text(
                  text = "Sub-route screen: /details",
                  color = AetherTheme.colors.text,
                  fontSize = 16.sp,
                  fontWeight = FontWeight.Medium,
                )
                Text(
                  text =
                    "The router pushed this screen onto the navigation stack. You can return to /home or replace the history state.",
                  color = AetherTheme.colors.textMuted,
                  fontSize = 14.sp,
                  textAlign = TextAlign.Center,
                  modifier = Modifier.paragraph(),
                )

                Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                  // Pop button
                  FilledTonalButton(onClick = { navController.popBackStack() }) {
                    Text("Back to home")
                  }

                  // Replace route example
                  OutlinedButton(onClick = { navController.navigate("/home", replace = true) }) {
                    Text("Replace with /home")
                  }
                }
              }
            }
          }
        }
      }
    }
  }
}
