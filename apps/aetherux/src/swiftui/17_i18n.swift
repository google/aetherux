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

import SwiftUI

/// SwiftUI showcase for Aether's i18n support. Every user-visible string is a catalog key in
/// apps/aetherux/locales/<language>.json; language names are endonyms and stay untranslated.
@Screen(
  title: "Lesson 17: Internationalization",
  description:
    "Translated messages, plural and ordinal rules, locale-aware number and date formatting, right-to-left layout and localized validation messages."
)
struct InternationalizationScreen: View {
  @Environment(\.aetherI18n) private var l10n
  @Environment(\.locale) private var locale
  @Environment(\.layoutDirection) private var layoutDirection
  @State private var count = 1
  @State private var place = 1
  @State private var gender = "other"
  @State private var displayName = ""

  var body: some View {
    VStack(spacing: 0) {
      TutorialHeader(
        prevPath: "16_entities",
        prevLabel: String(localized: "i18n_demo.nav_prev"),
        nextPath: "00_overview_hub",
        nextLabel: String(localized: "i18n_demo.nav_next"),
        homeLabel: String(localized: "i18n_demo.nav_home")
      )

      ScrollView {
        VStack(alignment: .leading, spacing: 16) {
          VStack(alignment: .leading, spacing: 8) {
            Text(String(localized: "i18n_demo.title"))
              .tutorialTitleLarge()
              .accessibilityHeading(.h1)

            Text(String(localized: "i18n_demo.intro"))
              .tutorialBodyMedium()
          }
          .frame(maxWidth: .infinity, alignment: .leading)
          .tutorialCardSurface()

          // 1. Language switcher
          VStack(alignment: .leading, spacing: 12) {
            Text(String(localized: "i18n_demo.language.heading"))
              .accessibilityHeading(.h3)

            FlowLayout(spacing: 8) {
              Button("English") {
                l10n.changeLocale("en")
              }
              .buttonStyle(.bordered)
              .controlSize(.small)
              .environment(\.locale, Locale(identifier: "en"))
              Button("Español") {
                l10n.changeLocale("es")
              }
              .buttonStyle(.bordered)
              .controlSize(.small)
              .environment(\.locale, Locale(identifier: "es"))
              Button("العربية") {
                l10n.changeLocale("ar")
              }
              .buttonStyle(.bordered)
              .controlSize(.small)
              .environment(\.locale, Locale(identifier: "ar"))
              Button("日本語") {
                l10n.changeLocale("ja")
              }
              .buttonStyle(.bordered)
              .controlSize(.small)
              .environment(\.locale, Locale(identifier: "ja"))
              Button(String(localized: "i18n_demo.language.deviceDefault")) {
                l10n.changeLocale()
              }
              .buttonStyle(.borderless)
              .controlSize(.small)
            }

            VStack(alignment: .leading, spacing: 4) {
              Text(
                String(
                  localized: "i18n_demo.language.active", values: ["language": locale.identifier])
              )
                .tutorialBodySmall()
              Text(
                String(
                  localized: "i18n_demo.language.deviceLocale",
                  values: ["tag": Locale.current.identifier])
              )
              .tutorialBodySmall()
              Text(
                String(localized: "i18n_demo.language.direction", values: ["dir": layoutDirection])
              )
                .tutorialBodySmall()
            }
          }
          .frame(maxWidth: .infinity, alignment: .leading)
          .tutorialCardSurface()
          .id("i18n-language")

          // 2. Cardinal plurals
          VStack(alignment: .leading, spacing: 12) {
            Text(String(localized: "i18n_demo.plural.heading"))
              .accessibilityHeading(.h3)

            Text(String(localized: "i18n_demo.plural.body"))
              .tutorialBodySmall()

            FlowLayout(spacing: 8) {
              Button("−") {
                count = count > 0 ? count - 1 : 0
              }
              .buttonStyle(.bordered)
              .controlSize(.small)
              .accessibilityLabel(String(localized: "i18n_demo.plural.decrement"))

              Text(String(localized: "i18n_demo.plural.items", count: count))
                .tutorialBodyMedium()
                .frame(minWidth: 220, alignment: .leading)
                .id("i18n-plural-value")

              Button("+") {
                count = count < 12 ? count + 1 : 12
              }
              .buttonStyle(.bordered)
              .controlSize(.small)
              .accessibilityLabel(String(localized: "i18n_demo.plural.increment"))

              Button(String(localized: "i18n_demo.plural.hundred")) {
                count = 100
              }
              .buttonStyle(.borderless)
              .controlSize(.small)
            }
          }
          .frame(maxWidth: .infinity, alignment: .leading)
          .tutorialCardSurface()
          .id("i18n-plural")

          // 3. Ordinals and context
          VStack(alignment: .leading, spacing: 12) {
            Text(String(localized: "i18n_demo.ordinal.heading"))
              .accessibilityHeading(.h3)

            HStack(spacing: 8) {
              Button("+1") {
                place = place >= 24 ? 1 : place + 1
              }
              .buttonStyle(.bordered)
              .controlSize(.small)

              Text(
                String(
                  localized: "i18n_demo.ordinal.place", count: place, values: ["ordinal": true])
              )
                .tutorialBodyMedium()
            }

            Text(String(localized: "i18n_demo.context.heading"))
              .accessibilityHeading(.h3)

            FlowLayout(spacing: 8) {
              Button(String(localized: "i18n_demo.context.male")) {
                gender = "male"
              }
              .buttonStyle(.bordered)
              .controlSize(.small)

              Button(String(localized: "i18n_demo.context.female")) {
                gender = "female"
              }
              .buttonStyle(.bordered)
              .controlSize(.small)

              Button(String(localized: "i18n_demo.context.other")) {
                gender = "other"
              }
              .buttonStyle(.bordered)
              .controlSize(.small)
            }

            Text(String(localized: "i18n_demo.context.invite", values: ["context": gender]))
              .tutorialBodyMedium()
          }
          .frame(maxWidth: .infinity, alignment: .leading)
          .tutorialCardSurface()
          .id("i18n-ordinal")

          // 4. Locale-aware formatting (device locale, not app language)
          VStack(alignment: .leading, spacing: 12) {
            Text(String(localized: "i18n_demo.format.heading"))
              .accessibilityHeading(.h3)

            Text(
              String(localized: "i18n_demo.format.body", values: ["tag": Locale.current.identifier])
            )
              .tutorialBodySmall()

            VStack(alignment: .leading, spacing: 4) {
              HStack(spacing: 8) {
                Text(String(localized: "i18n_demo.format.decimal"))
                  .tutorialBodySmall()
                Spacer(minLength: 0)
                Text(1234567.891.formatted(.number))
                  .tutorialBodySmall()
              }
              .frame(maxWidth: .infinity)
              HStack(spacing: 8) {
                Text(String(localized: "i18n_demo.format.currency"))
                  .tutorialBodySmall()
                Spacer(minLength: 0)
                Text(1234.5.formatted(.currency(code: "EUR")))
                  .tutorialBodySmall()
              }
              .frame(maxWidth: .infinity)
              HStack(spacing: 8) {
                Text(String(localized: "i18n_demo.format.merchant"))
                  .tutorialBodySmall()
                Spacer(minLength: 0)
                Text(1234.5.formatted(.currency(code: "JPY")))
                  .tutorialBodySmall()
                  // The locale scopes formatting: always yen, in Japanese style.
                  .environment(\.locale, Locale(identifier: "ja-JP"))
              }
              .frame(maxWidth: .infinity)
              HStack(spacing: 8) {
                Text(String(localized: "i18n_demo.format.percent"))
                  .tutorialBodySmall()
                Spacer(minLength: 0)
                Text(0.256.formatted(.percent))
                  .tutorialBodySmall()
              }
              .frame(maxWidth: .infinity)
              HStack(spacing: 8) {
                Text(String(localized: "i18n_demo.format.compact"))
                  .tutorialBodySmall()
                Spacer(minLength: 0)
                Text(1234567.formatted(.number.notation(.compactName)))
                  .tutorialBodySmall()
              }
              .frame(maxWidth: .infinity)
              HStack(spacing: 8) {
                Text(String(localized: "i18n_demo.format.date"))
                  .tutorialBodySmall()
                Spacer(minLength: 0)
                Text(
                  Date(timeIntervalSince1970: 1767225600).formatted(date: .long, time: .omitted)
                )
                .tutorialBodySmall()
              }
              .frame(maxWidth: .infinity)
              HStack(spacing: 8) {
                Text(String(localized: "i18n_demo.format.relative"))
                  .tutorialBodySmall()
                Spacer(minLength: 0)
                Text(
                  Calendar.current.date(byAdding: .day, value: -1, to: .now)!
                    .formatted(.relative(presentation: .named))
                )
                  .tutorialBodySmall()
              }
              .frame(maxWidth: .infinity)
              HStack(spacing: 8) {
                Text(String(localized: "i18n_demo.format.list"))
                  .tutorialBodySmall()
                Spacer(minLength: 0)
                Text(["Ada", "Grace", "Linus"].formatted(.list(type: .and)))
                  .tutorialBodySmall()
              }
              .frame(maxWidth: .infinity)
              Text(String(localized: "i18n_demo.format.due", values: ["days": 3]))
                .tutorialBodySmall()
              Text(
                String(
                  localized: "i18n_demo.format.basket",
                  values: ["items": "[\"tea\",\"milk\",\"bread\"]"])
              )
              .tutorialBodySmall()
              Text(String(localized: "i18n_demo.format.nested"))
                .tutorialBodySmall()
              AetherTrans(
                "i18n_demo.format.rich",
                components: ["b": .bold, "link": .link("/docs/i18n")]
              )
              .tutorialBodySmall()
            }
          }
          .frame(maxWidth: .infinity, alignment: .leading)
          .tutorialCardSurface()
          .id("i18n-format")

          // 5. Right-to-left layout
          VStack(alignment: .leading, spacing: 12) {
            Text(String(localized: "i18n_demo.rtl.heading"))
              .accessibilityHeading(.h3)

            Text(String(localized: "i18n_demo.rtl.body"))
              .tutorialBodySmall()

            // A start-edge accent bar: it follows the reading direction.
            HStack(alignment: .center, spacing: 16) {
              Rectangle()
                .fill(AetherTheme.colors.primary)
                .frame(width: 4, height: 24)

              HStack(alignment: .center, spacing: 12) {
                Image("/images/aetherux_icon_black.svg")
                  .resizable()
                  .frame(width: 24, height: 24)
                  .accessibilityLabel(String(localized: "i18n_demo.rtl.logoAlt"))

                Text(String(localized: "i18n_demo.rtl.next"))
                  .tutorialBodyMedium()

                Text("→")
                  .padding(.leading, 8)
                  .flipsForRightToLeftLayoutDirection(true)
                  .accessibilityHidden(true)
                  .id("i18n-rtl-arrow")
              }
            }

            VStack(alignment: .leading, spacing: 4) {
              Text(String(localized: "i18n_demo.rtl.mixedLabel"))
                .tutorialBodySmall()

              Text(String(localized: "i18n_demo.rtl.mixedSample"))
                .tutorialBodyMedium()
                .padding(8)
                .frame(maxWidth: .infinity, alignment: .leading)
                .overlay(
                  RoundedRectangle(cornerRadius: 8)
                    .stroke(AetherTheme.colors.border, lineWidth: 1)
                )
                .id("i18n-rtl-mixed")
            }
          }
          .frame(maxWidth: .infinity, alignment: .leading)
          .tutorialCardSurface()
          .id("i18n-rtl")

          // 6. Localized framework validation messages
          VStack(alignment: .leading, spacing: 12) {
            Text(String(localized: "i18n_demo.form.heading"))
              .accessibilityHeading(.h3)

            Text(String(localized: "i18n_demo.form.body"))
              .tutorialBodySmall()

            LabeledContent {
              HStack(alignment: .center, spacing: 8) {
                TextField(String(localized: "i18n_demo.form.namePlaceholder"), text: $displayName)
                  .frame(maxWidth: .infinity)
                  .required()
                  .minLength(2)
                  .id("i18n-display-name")

                Button(String(localized: "i18n_demo.form.submit")) {}
                  .buttonStyle(.borderedProminent)
                  .controlSize(.regular)
              }
              .frame(maxWidth: .infinity)
            } label: {
              Text(String(localized: "i18n_demo.form.nameLabel"))
                .tutorialBodySmall()
            }
          }
          .frame(maxWidth: .infinity, alignment: .leading)
          .tutorialCardSurface()
          .id("i18n-form")
        }
        .padding(16)
        .tutorialColumn()
      }
    }
    .tutorialScreenContainer()
  }
}
