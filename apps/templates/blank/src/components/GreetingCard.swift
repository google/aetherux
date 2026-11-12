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

struct GreetingCard: View {
  let name: String
  var role: String = "Developer"

  var body: some View {
    VStack(alignment: .leading, spacing: 8) {
      Text("Hello, \(name)! 👋")
        .font(.system(size: 18, weight: .semibold))
        .foregroundStyle(AetherTheme.colors.text)

      Text("Role: \(role)")
        .font(.system(size: 14))
        .foregroundStyle(AetherTheme.colors.textMuted)
    }
    .padding(16)
    .frame(maxWidth: .infinity, alignment: .leading)
    .background(AetherTheme.colors.surface)
    .clipShape(RoundedRectangle(cornerRadius: 12))
    .overlay(
      RoundedRectangle(cornerRadius: 12)
        .stroke(AetherTheme.colors.border, lineWidth: 1)
    )
  }
}
