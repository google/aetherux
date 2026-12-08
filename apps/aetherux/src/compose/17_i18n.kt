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

import android.icu.text.ListFormatter
import android.icu.text.RelativeDateTimeFormatter
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.res.*
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.*
import androidx.compose.ui.unit.*
import coil3.compose.AsyncImage
import com.google.aetherux.*
import com.google.aetherux.styles.*

@Screen(
  title = "Lesson 17: Internationalization",
  description =
    "Translated messages, plural and ordinal rules, locale-aware number and date formatting, right-to-left layout and localized validation messages.",
)
@Composable
fun InternationalizationScreen() {
  var count by remember { mutableIntStateOf(1) }
  var place by remember { mutableIntStateOf(1) }
  var gender by remember { mutableStateOf("other") }
  var displayName by remember { mutableStateOf("") }
  val sys = LocalAetherSys.current
  val decrementLabel = stringResource("i18n_demo.plural.decrement")
  val incrementLabel = stringResource("i18n_demo.plural.increment")

  Column(modifier = Modifier.tutorialScreenContainer()) {
    TutorialHeader(
      prevPath = "16_entities",
      nextPath = "00_overview_hub",
      homeLabel = stringResource("i18n_demo.nav_home"),
      prevLabel = stringResource("i18n_demo.nav_prev"),
      nextLabel = stringResource("i18n_demo.nav_next"),
    )
    Column(modifier = Modifier.weight(1.0f).verticalScroll(rememberScrollState())) {
      Column(
        verticalArrangement = Arrangement.spacedBy(16.dp),
        modifier = Modifier.tutorialColumn().padding(16.dp),
      ) {
        // Lesson intro
        Column(
          verticalArrangement = Arrangement.spacedBy(8.dp),
          modifier = Modifier.tutorialCardSurface(),
        ) {
          Text(
            text = stringResource("i18n_demo.title"),
            modifier = Modifier.tutorialTitleLarge().a11yHeadingLevel(1),
          )
          Text(text = stringResource("i18n_demo.intro"), modifier = Modifier.tutorialBodyMedium())
        }

        // 1. Language switcher
        Column(
          verticalArrangement = Arrangement.spacedBy(12.dp),
          modifier = Modifier.id("i18n-language").tutorialCardSurface(),
        ) {
          Text(
            text = stringResource("i18n_demo.language.heading"),
            modifier = Modifier.a11yHeadingLevel(3),
          )
          Row(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            modifier = Modifier.flexWrap("wrap"),
          ) {
            FilledTonalButton(
              onClick = { Aether.setLocale("en") },
              modifier = Modifier.lang("en").height(ButtonDefaults.ExtraSmallContainerHeight),
              contentPadding =
                ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
            ) {
              Text("English")
            }
            FilledTonalButton(
              onClick = { Aether.setLocale("es") },
              modifier = Modifier.lang("es").height(ButtonDefaults.ExtraSmallContainerHeight),
              contentPadding =
                ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
            ) {
              Text("Español")
            }
            FilledTonalButton(
              onClick = { Aether.setLocale("ar") },
              modifier = Modifier.lang("ar").height(ButtonDefaults.ExtraSmallContainerHeight),
              contentPadding =
                ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
            ) {
              Text("العربية")
            }
            FilledTonalButton(
              onClick = { Aether.setLocale("ja") },
              modifier = Modifier.lang("ja").height(ButtonDefaults.ExtraSmallContainerHeight),
              contentPadding =
                ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
            ) {
              Text("日本語")
            }
            TextButton(
              onClick = { Aether.setLocale("") },
              modifier = Modifier.height(ButtonDefaults.ExtraSmallContainerHeight),
              contentPadding =
                ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
            ) {
              Text(stringResource("i18n_demo.language.deviceDefault"))
            }
          }
          Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(
              text = stringResource("i18n_demo.language.active", "language" to sys.locale),
              modifier = Modifier.tutorialBodySmall(),
            )
            Text(
              text = stringResource("i18n_demo.language.deviceLocale", "tag" to sys.deviceLocale),
              modifier = Modifier.tutorialBodySmall(),
            )
            Text(
              text = stringResource("i18n_demo.language.direction", "dir" to sys.dir),
              modifier = Modifier.tutorialBodySmall(),
            )
          }
        }

        // 2. Cardinal plurals
        Column(
          verticalArrangement = Arrangement.spacedBy(12.dp),
          modifier = Modifier.id("i18n-plural").tutorialCardSurface(),
        ) {
          Text(
            text = stringResource("i18n_demo.plural.heading"),
            modifier = Modifier.a11yHeadingLevel(3),
          )
          Text(
            text = stringResource("i18n_demo.plural.body"),
            modifier = Modifier.tutorialBodySmall(),
          )
          Row(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
            modifier = Modifier.flexWrap("wrap"),
          ) {
            FilledTonalButton(
              onClick = { count = if (count > 0) count - 1 else 0 },
              modifier =
                Modifier.semantics { contentDescription = decrementLabel }
                  .height(ButtonDefaults.ExtraSmallContainerHeight),
              contentPadding =
                ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
            ) {
              Text("−")
            }
            Text(
              text = pluralStringResource("i18n_demo.plural.items", count),
              modifier = Modifier.id("i18n-plural-value").tutorialBodyMedium().minWidth(220.dp),
            )
            FilledTonalButton(
              onClick = { count = if (count < 12) count + 1 else 12 },
              modifier =
                Modifier.semantics { contentDescription = incrementLabel }
                  .height(ButtonDefaults.ExtraSmallContainerHeight),
              contentPadding =
                ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
            ) {
              Text("+")
            }
            TextButton(
              onClick = { count = 100 },
              modifier = Modifier.height(ButtonDefaults.ExtraSmallContainerHeight),
              contentPadding =
                ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
            ) {
              Text(stringResource("i18n_demo.plural.hundred"))
            }
          }
        }

        // 3. Ordinals and context
        Column(
          verticalArrangement = Arrangement.spacedBy(12.dp),
          modifier = Modifier.id("i18n-ordinal").tutorialCardSurface(),
        ) {
          Text(
            text = stringResource("i18n_demo.ordinal.heading"),
            modifier = Modifier.a11yHeadingLevel(3),
          )
          Row(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
          ) {
            FilledTonalButton(
              onClick = { place = if (place >= 24) 1 else place + 1 },
              modifier = Modifier.height(ButtonDefaults.ExtraSmallContainerHeight),
              contentPadding =
                ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
            ) {
              Text("+1")
            }
            Text(
              text = stringResource("i18n_demo.ordinal.place", "count" to place, "ordinal" to true),
              modifier = Modifier.tutorialBodyMedium(),
            )
          }
          Text(
            text = stringResource("i18n_demo.context.heading"),
            modifier = Modifier.a11yHeadingLevel(3),
          )
          Row(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            modifier = Modifier.flexWrap("wrap"),
          ) {
            FilledTonalButton(
              onClick = { gender = "male" },
              modifier = Modifier.height(ButtonDefaults.ExtraSmallContainerHeight),
              contentPadding =
                ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
            ) {
              Text(stringResource("i18n_demo.context.male"))
            }
            FilledTonalButton(
              onClick = { gender = "female" },
              modifier = Modifier.height(ButtonDefaults.ExtraSmallContainerHeight),
              contentPadding =
                ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
            ) {
              Text(stringResource("i18n_demo.context.female"))
            }
            FilledTonalButton(
              onClick = { gender = "other" },
              modifier = Modifier.height(ButtonDefaults.ExtraSmallContainerHeight),
              contentPadding =
                ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
            ) {
              Text(stringResource("i18n_demo.context.other"))
            }
          }
          Text(
            text = stringResource("i18n_demo.context.invite", "context" to gender),
            modifier = Modifier.tutorialBodyMedium(),
          )
        }

        // 4. Locale-aware formatting (device locale, not app language)
        Column(
          verticalArrangement = Arrangement.spacedBy(12.dp),
          modifier = Modifier.id("i18n-format").tutorialCardSurface(),
        ) {
          Text(
            text = stringResource("i18n_demo.format.heading"),
            modifier = Modifier.a11yHeadingLevel(3),
          )
          Text(
            text = stringResource("i18n_demo.format.body", "tag" to sys.deviceLocale),
            modifier = Modifier.tutorialBodySmall(),
          )
          Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Row(
              horizontalArrangement = Arrangement.SpaceBetween,
              modifier = Modifier.flexWrap("wrap"),
            ) {
              Text(
                text = stringResource("i18n_demo.format.decimal"),
                modifier = Modifier.tutorialBodySmall(),
              )
              Text(text = formatNumber(1234567.891), modifier = Modifier.tutorialBodySmall())
            }
            Row(horizontalArrangement = Arrangement.SpaceBetween) {
              Text(
                text = stringResource("i18n_demo.format.currency"),
                modifier = Modifier.tutorialBodySmall(),
              )
              Text(
                text = formatNumber(1234.5, "currency:EUR"),
                modifier = Modifier.tutorialBodySmall(),
              )
            }
            Row(horizontalArrangement = Arrangement.SpaceBetween) {
              Text(
                text = stringResource("i18n_demo.format.merchant"),
                modifier = Modifier.tutorialBodySmall(),
              )
              // `Modifier.locale` scopes formatting: always yen, in Japanese style.
              Text(
                text = formatNumber(1234.5, "currency:JPY"),
                modifier = Modifier.locale("ja-JP").tutorialBodySmall(),
              )
            }
            Row(horizontalArrangement = Arrangement.SpaceBetween) {
              Text(
                text = stringResource("i18n_demo.format.percent"),
                modifier = Modifier.tutorialBodySmall(),
              )
              Text(text = formatNumber(0.256, "percent"), modifier = Modifier.tutorialBodySmall())
            }
            Row(horizontalArrangement = Arrangement.SpaceBetween) {
              Text(
                text = stringResource("i18n_demo.format.compact"),
                modifier = Modifier.tutorialBodySmall(),
              )
              Text(text = formatNumber(1234567, "compact"), modifier = Modifier.tutorialBodySmall())
            }
            Row(horizontalArrangement = Arrangement.SpaceBetween) {
              Text(
                text = stringResource("i18n_demo.format.date"),
                modifier = Modifier.tutorialBodySmall(),
              )
              Text(
                text = formatDateTime(1767225600000L, "long"),
                modifier = Modifier.tutorialBodySmall(),
              )
            }
            Row(horizontalArrangement = Arrangement.SpaceBetween) {
              Text(
                text = stringResource("i18n_demo.format.relative"),
                modifier = Modifier.tutorialBodySmall(),
              )
              // Lowers to formatRelativeTime(-1, "day", {numeric: "auto"}): "yesterday".
              Text(
                text =
                  RelativeDateTimeFormatter.getInstance()
                    .format(
                      RelativeDateTimeFormatter.Direction.LAST,
                      RelativeDateTimeFormatter.AbsoluteUnit.DAY,
                    ),
                modifier = Modifier.tutorialBodySmall(),
              )
            }
            Row(horizontalArrangement = Arrangement.SpaceBetween) {
              Text(
                text = stringResource("i18n_demo.format.list"),
                modifier = Modifier.tutorialBodySmall(),
              )
              Text(
                text = ListFormatter.getInstance().format(listOf("Ada", "Grace", "Linus")),
                modifier = Modifier.tutorialBodySmall(),
              )
            }
            Text(
              text = stringResource("i18n_demo.format.due", "days" to 3),
              modifier = Modifier.tutorialBodySmall(),
            )
            Text(
              text =
                stringResource("i18n_demo.format.basket", "items" to "[\"tea\",\"milk\",\"bread\"]"),
              modifier = Modifier.tutorialBodySmall(),
            )
            Text(
              text = stringResource("i18n_demo.format.nested"),
              modifier = Modifier.tutorialBodySmall(),
            )
            Text(
              text =
                annotatedStringResource(
                  "i18n_demo.format.rich",
                  "b" to SpanStyle(fontWeight = FontWeight.Bold),
                  "link" to LinkAnnotation.Url("/docs/i18n"),
                ),
              modifier = Modifier.tutorialBodySmall(),
            )
          }
        }

        // 5. Right-to-left layout
        Column(
          verticalArrangement = Arrangement.spacedBy(12.dp),
          modifier = Modifier.id("i18n-rtl").tutorialCardSurface(),
        ) {
          Text(
            text = stringResource("i18n_demo.rtl.heading"),
            modifier = Modifier.a11yHeadingLevel(3),
          )
          Text(text = stringResource("i18n_demo.rtl.body"), modifier = Modifier.tutorialBodySmall())
          Row(
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
            modifier =
              Modifier.className("ps-4")
                .padding(start = 16.dp)
                .borderStart(4.dp, AetherTheme.colors.primary),
          ) {
            AsyncImage(
              model = "/images/aetherux_icon_black.svg",
              contentDescription = stringResource("i18n_demo.rtl.logoAlt"),
              modifier = Modifier.size(24.dp).flexShrink(0f),
            )
            Text(
              text = stringResource("i18n_demo.rtl.next"),
              modifier = Modifier.tutorialBodyMedium(),
            )
            Text(
              text = "→",
              modifier =
                Modifier.id("i18n-rtl-arrow")
                  .className("ms-2 rtl:-scale-x-100")
                  .marginStart(8.dp)
                  .a11yHidden(true)
                  .autoMirror(true),
            )
          }
          Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(
              text = stringResource("i18n_demo.rtl.mixedLabel"),
              modifier = Modifier.tutorialBodySmall(),
            )
            Text(
              text = stringResource("i18n_demo.rtl.mixedSample"),
              modifier =
                Modifier.id("i18n-rtl-mixed")
                  .dir("auto")
                  .tutorialBodyMedium()
                  .padding(8.dp)
                  .background(Color.Transparent, RoundedCornerShape(8.dp))
                  .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(8.dp)),
            )
          }
        }

        // 6. Localized framework validation messages
        Column(
          verticalArrangement = Arrangement.spacedBy(12.dp),
          modifier = Modifier.id("i18n-form").tutorialCardSurface(),
        ) {
          Text(
            text = stringResource("i18n_demo.form.heading"),
            modifier = Modifier.a11yHeadingLevel(3),
          )
          Text(text = stringResource("i18n_demo.form.body"), modifier = Modifier.tutorialBodySmall())
          Form {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
              Text(
                text = stringResource("i18n_demo.form.nameLabel"),
                fontWeight = FontWeight.Medium,
                modifier = Modifier.tutorialBodySmall(),
              )
              Row(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
              ) {
                OutlinedTextField(
                  value = displayName,
                  onValueChange = { displayName = it },
                  placeholder = { Text(stringResource("i18n_demo.form.namePlaceholder")) },
                  singleLine = true,
                  modifier =
                    Modifier.id("i18n-display-name")
                      .weight(1.0f)
                      .formField(required = true, minLength = 2),
                )
                Button(onClick = {}, modifier = Modifier.formSubmit()) {
                  Text(stringResource("i18n_demo.form.submit"))
                }
              }
            }
          }
        }
      }
    }
  }
}
