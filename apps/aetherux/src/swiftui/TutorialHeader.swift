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

struct TutorialHeader: View {
  var prevPath: String? = nil
  var prevLabel: String = "◀ Previous"
  var nextPath: String? = nil
  var nextLabel: String = "Next ▶"
  var homePath: String = "00_overview_hub"
  var homeLabel: String = "🏠 Tutorial"

  @Environment(\.aetherRouter) private var router

  var body: some View {
    // The bar spans the screen; its contents line up with the page column.
    VStack(spacing: 0) {
      HStack {
        Button(homeLabel) {
          router.push(homePath, ["prefetch": "hover", "transition": "fade"])
        }
        .buttonStyle(.borderless)
        .controlSize(.small)
        .tutorialNavPill()

        Spacer()

        HStack(spacing: 8) {
          if let prev = prevPath {
            Button(prevLabel) {
              router.push(prev, ["prefetch": "hover", "transition": "slide-right"])
            }
            .buttonStyle(.borderless)
            .controlSize(.small)
            .tutorialNavPill()
          }
          if let next = nextPath {
            Button(nextLabel) {
              router.push(next, ["prefetch": "eager", "transition": "slide-left"])
            }
            .buttonStyle(.borderless)
            .controlSize(.small)
            .tutorialNavPill()
          }
        }
      }
      .tutorialHeaderRow()
      .tutorialColumn()
    }
    .tutorialHeaderContainer()
    .frame(maxWidth: .infinity)
  }
}

/// A lesson card: a padded, bordered, rounded column. The JSX lessons draw the same cards with
/// inline styles; the defaults are their intro card's.
struct TutorialCard<Content: View>: View {
  var spacing: CGFloat = 8
  var cornerRadius: CGFloat = 12
  var backgroundColor: Color = AetherTheme.colors.surface
  @ViewBuilder let content: () -> Content

  var body: some View {
    VStack(alignment: .leading, spacing: spacing) {
      content()
    }
    .padding(16)
    .frame(maxWidth: .infinity, alignment: .leading)
    .background(backgroundColor)
    .clipShape(RoundedRectangle(cornerRadius: cornerRadius))
    .overlay(
      RoundedRectangle(cornerRadius: cornerRadius)
        .stroke(AetherTheme.colors.border, lineWidth: 1)
    )
  }
}
