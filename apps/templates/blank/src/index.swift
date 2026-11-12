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

@Screen(title: "Welcome to {{APP_NAME}}! 🚀")
struct IndexScreen: View {
  @State private var count = 0
  @State private var userName = "Aether Explorer"

  var body: some View {
    VStack(alignment: .leading, spacing: 24) {
      VStack(alignment: .leading, spacing: 8) {
        Text("Welcome to {{APP_NAME}}! 🚀")
          .font(.system(size: 28, weight: .bold))
          .foregroundStyle(AetherTheme.colors.text)

        Text("Your clean, cross-platform AetherUX application is ready.")
          .font(.system(size: 16))
          .foregroundStyle(AetherTheme.colors.textMuted)
      }

      GreetingCard(name: userName)

      VStack(alignment: .leading, spacing: 16) {
        Text("Interactive State Demo")
          .font(.system(size: 16, weight: .semibold))
          .foregroundStyle(AetherTheme.colors.text)

        Text("Current count: \(count)")
          .font(.system(size: 14))
          .foregroundStyle(AetherTheme.colors.textMuted)

        HStack(spacing: 8) {
          Image(systemName: "heart")
            .foregroundStyle(AetherTheme.colors.primary)
            .frame(width: 24, height: 24)
            .accessibilityLabel("Favorite")

          Image(systemName: "chevron.backward")
            .accessibilityHidden(true)
        }

        HStack(spacing: 12) {
          Button("Increment Count") {
            count += 1
          }
          .buttonStyle(.borderedProminent)

          Button("Reset") {
            count = 0
          }
          .buttonStyle(.bordered)
        }
      }
      .padding(20)
      .frame(maxWidth: .infinity, alignment: .leading)
      .background(AetherTheme.colors.surface)
      .clipShape(RoundedRectangle(cornerRadius: 12))
      .overlay(
        RoundedRectangle(cornerRadius: 12)
          .stroke(AetherTheme.colors.border, lineWidth: 1)
      )

      NativeView(
        type: "CustomCard",
        props: [
          "title": "Custom Native View",
          "description": "This component is rendered inside an isolated native viewport sandbox.",
        ]
      )
    }
    .padding(32)
    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    .background(AetherTheme.colors.background)
  }
}
