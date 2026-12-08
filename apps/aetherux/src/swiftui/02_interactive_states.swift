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

@Screen(
  title: "Lesson 2: State and user inputs",
  description: "Explore reactive local state, session state, and form controls in Aether."
)
struct InteractiveStatesScreen: View {
  @State private var count = 0
  @State private var stepValue = 1
  @SceneStorage("username") private var username = ""
  @State private var zipcode = ""
  @SceneStorage("bio") private var bio = ""
  @Environment(\.colorScheme) private var colorScheme

  // Derived on every render rather than stored: the error clears as soon as
  // the text is a five-digit ZIP code, with no handler to keep in sync.
  var zipInvalid: Bool {
    !zipcode.isEmpty && zipcode.range(of: "^[0-9]{5}$", options: .regularExpression) == nil
  }

  var body: some View {
    VStack(spacing: 0) {
      TutorialHeader(
        prevPath: "01_layout_fundamentals",
        nextPath: "03_design_tokens_theming"
      )

      ScrollView {
        VStack(alignment: .leading, spacing: 16) {
          TutorialCard {
            Text("Lesson 2: State and user inputs")
              .tutorialTitleLarge()
              .accessibilityHeading(.h1)

            Text(
              "Learn how to accept text input and bind user interactions, such as taps and typing, to dynamic local variables."
            )
            .tutorialBodyMedium()
          }

          Text("State-driven UI updates")
            .tutorialTitleMedium()
            .accessibilityHeading(.h2)

          TutorialCard {
            VStack(spacing: 8) {
              Text("Reactive counter")
                .accessibilityHeading(.h3)

              VStack {
                Text("\(count)")
                  .tutorialDisplay()
                  .foregroundStyle(AetherTheme.colors.primary)
                  .multilineTextAlignment(.center)
                  .frame(maxWidth: .infinity)
                  .id("badge_counter_text")
              }
              .padding(16)
              .frame(width: 80, height: 80, alignment: .center)
              .background(AetherTheme.colors.primarySubtle)
              .clipShape(RoundedRectangle(cornerRadius: 24))

              HStack(spacing: 16) {
                Button("Decrement") {
                  count -= 1
                }
                .buttonStyle(.bordered)
                .controlSize(.regular)

                Button("Increment") {
                  count += 1
                }
                .buttonStyle(.bordered)
                .controlSize(.regular)
              }
              .frame(maxWidth: .infinity, alignment: .center)
            }
            .frame(maxWidth: .infinity)
          }

          TutorialCard(spacing: 12) {
            Text("Dynamic text input")
              .accessibilityHeading(.h3)

            TextField("Type your name", text: $username)
              .textFieldStyle(.roundedBorder)

            VStack(alignment: .leading, spacing: 4) {
              TextField("Enter five-digit ZIP code", text: $zipcode)
                .textFieldStyle(.roundedBorder)
                .help("Enter a five-digit ZIP code")

              if zipInvalid {
                Text("Enter a five-digit ZIP code")
                  .font(.caption)
                  .foregroundStyle(AetherTheme.colors.error)
              }
            }

            TextField("Type your bio", text: $bio, axis: .vertical)
              .textFieldStyle(.roundedBorder)

            HStack(spacing: 6) {
              Text("Hello,")
                .font(.subheadline)
                .foregroundStyle(AetherTheme.colors.textMuted)

              Text(username.isEmpty ? "Stranger" : username + "!")
                .font(.subheadline.bold())
                .foregroundStyle(AetherTheme.colors.primary)
            }
            .padding(12)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(AetherTheme.colors.surfaceSubtle)
            .clipShape(RoundedRectangle(cornerRadius: 8))
            .overlay(
              RoundedRectangle(cornerRadius: 8)
                .stroke(AetherTheme.colors.border, lineWidth: 1)
            )

            VStack(alignment: .leading, spacing: 6) {
              Text("Bio:")
                .font(.caption.bold())
                .foregroundStyle(AetherTheme.colors.textMuted)

              Text(bio.isEmpty ? "No bio provided" : bio)
                .font(.subheadline)
                .foregroundStyle(AetherTheme.colors.text)
            }
            .padding(12)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(colorScheme == .dark ? Color(red: 15 / 255, green: 23 / 255, blue: 42 / 255) : Color(red: 248 / 255, green: 250 / 255, blue: 252 / 255))
            .clipShape(RoundedRectangle(cornerRadius: 8))
          }
        }
        .padding(16)
        .tutorialColumn()
      }
    }
    .tutorialScreenContainer()
  }
}
