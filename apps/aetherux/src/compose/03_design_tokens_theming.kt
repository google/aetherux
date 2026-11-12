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
      mutableStateOf("Select any component to inspect its multiplatform screen reader announcement.")
    }

    Column(
      verticalArrangement = Arrangement.spacedBy(20.dp),
      modifier = Modifier.weight(1.0f).verticalScroll(rememberScrollState()).padding(16.dp),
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
          modifier = Modifier.tutorialBodyMedium().paragraph(),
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
                variant = ComponentVariant.Primary,
                size = ComponentSize.Small,
                a11yLabel = "Primary action button",
                a11yHint = "Provides supplementary guidance to assistive technologies",
                modifier = Modifier.title("Provides supplementary guidance to assistive technologies"),
              ) {
                Text("Primary")
              }
              Button(
                onClick = {
                  a11yLog =
                    "Screen reader speech: \"Secondary action button, button. Opens additional options.\""
                },
                variant = ComponentVariant.Secondary,
                size = ComponentSize.Small,
                a11yLabel = "Secondary action button",
                a11yHint = "Opens additional options",
                modifier = Modifier.title("Opens additional options"),
              ) {
                Text("Secondary")
              }
              Button(
                onClick = {
                  a11yLog =
                    "Screen reader speech: \"Outline action button, button. Toggles secondary view.\""
                },
                variant = ComponentVariant.Outline,
                size = ComponentSize.Small,
                a11yLabel = "Outline action button",
                a11yHint = "Toggles secondary view",
                modifier = Modifier.title("Toggles secondary view"),
              ) {
                Text("Outline")
              }
              Button(
                onClick = { a11yLog = "Screen reader speech: \"Ghost action button, button.\"" },
                variant = ComponentVariant.Ghost,
                size = ComponentSize.Small,
                a11yLabel = "Ghost action button",
              ) {
                Text("Ghost")
              }
              Button(
                onClick = {
                  a11yLog =
                    "Screen reader speech: \"Destructive action button, button. Warning: this action is irreversible.\""
                },
                variant = ComponentVariant.Destructive,
                size = ComponentSize.Small,
                a11yLabel = "Destructive action button",
                a11yHint = "Warning: this action is irreversible",
                modifier = Modifier.title("Warning: this action is irreversible"),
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
              contentAlignment = Alignment.CenterHorizontally,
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
              Badge(variant = ComponentVariant.Primary, size = ComponentSize.Medium) {
                Text("Primary")
              }
              Badge(variant = ComponentVariant.Secondary, size = ComponentSize.Medium) {
                Text("Secondary")
              }
              Badge(variant = ComponentVariant.Outline, size = ComponentSize.Medium) {
                Text("Outline")
              }
              Badge(variant = ComponentVariant.Destructive, size = ComponentSize.Medium) {
                Text("Destructive")
              }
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
          )
          Row(
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            modifier = Modifier.padding(top = 4.dp).flexWrap("wrap"),
          ) {
            Box(
              contentAlignment = Alignment.CenterHorizontally,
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
              contentAlignment = Alignment.CenterHorizontally,
              modifier =
                Modifier.weight(1.0f)
                  .padding(16.dp)
                  .background(AetherTheme.colors.surface, RoundedCornerShape(8.dp))
                  .boxShadow("var(--shadow-1)"),
            ) {
              Text(text = "Level 1", fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
            }
            Box(
              contentAlignment = Alignment.CenterHorizontally,
              modifier =
                Modifier.weight(1.0f)
                  .padding(16.dp)
                  .background(AetherTheme.colors.surface, RoundedCornerShape(8.dp))
                  .boxShadow("var(--shadow-2)"),
            ) {
              Text(text = "Level 2", fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
            }
            Box(
              contentAlignment = Alignment.CenterHorizontally,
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
