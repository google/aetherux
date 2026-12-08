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
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.font.*
import androidx.compose.ui.unit.*
import com.google.aetherux.*
import com.google.aetherux.styles.*

@Screen(
  title = "Lesson 3: Design tokens, theming, and accessibility",
  description =
    "Learn dynamic theming, CSS design tokens, and multiplatform accessibility landmarks in Aether.",
)
@Composable
fun DesignTokensThemingScreen() {
  Column(modifier = Modifier.tutorialScreenContainer()) {
    TutorialHeader(prevPath = "02_interactive_states", nextPath = "04_navigation_routing")

    var a11yLog by remember {
      mutableStateOf(
        "Select any component to inspect its multiplatform screen reader announcement."
      )
    }

    Column(modifier = Modifier.weight(1.0f).verticalScroll(rememberScrollState())) {
      Column(
        verticalArrangement = Arrangement.spacedBy(20.dp),
        modifier = Modifier.tutorialColumn().padding(16.dp),
      ) {
        // Overview card
        Column(
          verticalArrangement = Arrangement.spacedBy(8.dp),
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
        ) {
          Text(
            text = "Lesson 3: Design tokens, theming, and accessibility",
            modifier = Modifier.tutorialTitleLarge().a11yHeadingLevel(1),
          )
          Text(
            text =
              "Aether provides a cross-platform design token engine conforming to W3C DTCG standards, paired with native accessibility tree compilation across Android, iOS, and Web.",
            modifier = Modifier.tutorialBodyMedium(),
          )
        }

        // Component variants, semantic tokens, and accessibility
        Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
          Text(
            text = "Component variants, tokens, and accessibility",
            modifier = Modifier.tutorialTitleMedium().a11yHeadingLevel(2),
          )
          Text(
            text =
              "Standard components automatically resolve semantic theme tokens and compile accessibility attributes across Android (TalkBack), iOS (VoiceOver), and Web (ARIA).",
            color = AetherTheme.colors.textMuted,
            fontSize = 14.sp,
            modifier = Modifier.paragraph(),
          )

          Column(
            verticalArrangement = Arrangement.spacedBy(16.dp),
            modifier =
              Modifier.padding(16.dp)
                .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
                .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
          ) {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
              Text(
                text = "Button variants (interactive screen reader demo)",
                color = AetherTheme.colors.textMuted,
                fontSize = 12.sp,
                fontWeight = FontWeight.Bold,
              )
              Text(
                text =
                  "Select a button to inspect the announcement produced by native screen readers.",
                color = AetherTheme.colors.textMuted,
                fontSize = 12.sp,
                modifier = Modifier.paragraph(),
              )

              Row(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                modifier = Modifier.flexWrap("wrap"),
              ) {
                Button(
                  onClick = {
                    a11yLog =
                      "Screen reader speech: \"Primary action button, button. Provides supplementary guidance to assistive technologies.\""
                  },
                  modifier =
                    Modifier.semantics { contentDescription = "Primary action button" }
                      .a11yHint("Provides supplementary guidance to assistive technologies")
                      .title("Provides supplementary guidance to assistive technologies")
                      .height(ButtonDefaults.ExtraSmallContainerHeight),
                  contentPadding =
                    ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
                ) {
                  Text("Primary")
                }
                FilledTonalButton(
                  onClick = {
                    a11yLog =
                      "Screen reader speech: \"Secondary action button, button. Opens additional options.\""
                  },
                  modifier =
                    Modifier.semantics { contentDescription = "Secondary action button" }
                      .a11yHint("Opens additional options")
                      .title("Opens additional options")
                      .height(ButtonDefaults.ExtraSmallContainerHeight),
                  contentPadding =
                    ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
                ) {
                  Text("Secondary")
                }
                OutlinedButton(
                  onClick = {
                    a11yLog =
                      "Screen reader speech: \"Outline action button, button. Toggles secondary view.\""
                  },
                  modifier =
                    Modifier.semantics { contentDescription = "Outline action button" }
                      .a11yHint("Toggles secondary view")
                      .title("Toggles secondary view")
                      .height(ButtonDefaults.ExtraSmallContainerHeight),
                  contentPadding =
                    ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
                ) {
                  Text("Outline")
                }
                TextButton(
                  onClick = { a11yLog = "Screen reader speech: \"Ghost action button, button.\"" },
                  modifier =
                    Modifier.semantics { contentDescription = "Ghost action button" }
                      .height(ButtonDefaults.ExtraSmallContainerHeight),
                  contentPadding =
                    ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
                ) {
                  Text("Ghost")
                }
                DestructiveButton(
                  onClick = {
                    a11yLog =
                      "Screen reader speech: \"Destructive action button, button. Warning: this action is irreversible.\""
                  },
                  modifier =
                    Modifier.semantics { contentDescription = "Destructive action button" }
                      .a11yHint("Warning: this action is irreversible")
                      .title("Warning: this action is irreversible")
                      .height(ButtonDefaults.ExtraSmallContainerHeight),
                  contentPadding =
                    ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
                ) {
                  Text("Destructive")
                }
              }

              // Simulated screen reader console
              Column(
                verticalArrangement = Arrangement.spacedBy(4.dp),
                modifier =
                  Modifier.padding(12.dp)
                    .background(AetherTheme.colors.surface, RoundedCornerShape(8.dp))
                    .borderDashed(1.dp, AetherTheme.colors.border),
              ) {
                Text(
                  text = "Simulated screen reader speech output:",
                  color = AetherTheme.colors.textMuted,
                  fontSize = 12.sp,
                  fontWeight = FontWeight.Bold,
                )
                Text(
                  text = a11yLog,
                  color = AetherTheme.colors.primary,
                  fontSize = 12.sp,
                  modifier = Modifier.lineHeight("var(--leading-normal)"),
                )
              }

              // Decorative element
              Box(
                contentAlignment = Alignment.CenterStart,
                modifier =
                  Modifier.padding(10.dp)
                    .background(AetherTheme.colors.surface, RoundedCornerShape(8.dp))
                    .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(8.dp))
                    .a11yHidden(true),
              ) {
                Text(
                  text =
                    "Decorative visual banner (aria-hidden=\"true\" — ignored by screen readers)",
                  color = AetherTheme.colors.textMuted,
                  fontSize = 12.sp,
                )
              }
            }

            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
              Text(
                text = "Badge variants",
                color = AetherTheme.colors.textMuted,
                fontSize = 12.sp,
                fontWeight = FontWeight.Bold,
              )
              Row(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                modifier = Modifier.flexWrap("wrap"),
              ) {
                Badge(containerColor = MaterialTheme.colorScheme.primary) { Text("Primary") }
                Badge(containerColor = MaterialTheme.colorScheme.secondaryContainer) {
                  Text("Secondary")
                }
                Badge(
                  containerColor = Color.Transparent,
                  contentColor = MaterialTheme.colorScheme.onSurface,
                  modifier = Modifier.border(1.dp, MaterialTheme.colorScheme.outline, CircleShape),
                ) {
                  Text("Outline")
                }
                Badge(containerColor = MaterialTheme.colorScheme.error) { Text("Destructive") }
              }
            }
          }
        }

        // Surface elevation
        Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
          Text(
            text = "Surface elevation",
            modifier = Modifier.tutorialTitleMedium().a11yHeadingLevel(2),
          )

          Column(
            verticalArrangement = Arrangement.spacedBy(12.dp),
            modifier =
              Modifier.padding(16.dp)
                .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
                .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
          ) {
            Text(
              text = "Elevation tokens define layered depth via ambient and key shadows.",
              color = AetherTheme.colors.textMuted,
              fontSize = 14.sp,
              modifier = Modifier.paragraph(),
            )
            Row(
              horizontalArrangement = Arrangement.spacedBy(12.dp),
              modifier = Modifier.padding(top = 4.dp).flexWrap("wrap"),
            ) {
              Box(
                contentAlignment = Alignment.CenterStart,
                modifier =
                  Modifier.weight(1.0f)
                    .padding(16.dp)
                    .background(AetherTheme.colors.surface, RoundedCornerShape(8.dp))
                    .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(8.dp))
                    .boxShadow("var(--shadow-0)"),
              ) {
                Text(text = "Level 0", fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
              }
              Box(
                contentAlignment = Alignment.CenterStart,
                modifier =
                  Modifier.weight(1.0f)
                    .padding(16.dp)
                    .background(AetherTheme.colors.surface, RoundedCornerShape(8.dp))
                    .boxShadow("var(--shadow-1)"),
              ) {
                Text(text = "Level 1", fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
              }
              Box(
                contentAlignment = Alignment.CenterStart,
                modifier =
                  Modifier.weight(1.0f)
                    .padding(16.dp)
                    .background(AetherTheme.colors.surface, RoundedCornerShape(8.dp))
                    .boxShadow("var(--shadow-2)"),
              ) {
                Text(text = "Level 2", fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
              }
              Box(
                contentAlignment = Alignment.CenterStart,
                modifier =
                  Modifier.weight(1.0f)
                    .padding(16.dp)
                    .background(AetherTheme.colors.surface, RoundedCornerShape(8.dp))
                    .boxShadow("var(--shadow-3)"),
              ) {
                Text(text = "Level 3", fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
              }
            }
          }
        }
      }
    }
  }
}
