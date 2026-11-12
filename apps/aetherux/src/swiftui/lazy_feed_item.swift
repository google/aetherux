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

struct LazyFeedItem: View {
  var body: some View {
    VStack(alignment: .leading, spacing: 6) {
      HStack(spacing: 8) {
        Text("Lazy loaded")
          .font(.system(size: 12, weight: .bold))
          .foregroundStyle(AetherTheme.colors.onPrimary)
          .padding(.horizontal, 6)
          .padding(.vertical, 2)
          .background(AetherTheme.colors.primary)
          .clipShape(RoundedRectangle(cornerRadius: 4))

        Text("Featured subcomponent stream")
          .font(.system(size: 12))
          .foregroundStyle(AetherTheme.colors.primary)
      }

      Text("Dynamic viewport component activated")
        .font(.system(size: 16, weight: .bold))
        .foregroundStyle(AetherTheme.colors.primary)
        .accessibilityHeading(.h3)

      Text(
        "The application streamed and mounted this component bundle dynamically when you scrolled to the bottom of the feed."
      )
      .font(.system(size: 12))
      .foregroundStyle(AetherTheme.colors.primary)
      .lineSpacing(AetherTheme.leading.relaxed)
    }
    .padding(16)
    .frame(maxWidth: .infinity, alignment: .leading)
    .background(AetherTheme.colors.primarySubtle)
    .clipShape(RoundedRectangle(cornerRadius: 12))
    .overlay(
      RoundedRectangle(cornerRadius: 12)
        .stroke(AetherTheme.colors.primary, lineWidth: 2)
    )
  }
}
