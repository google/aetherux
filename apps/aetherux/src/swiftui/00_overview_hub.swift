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

struct LessonEntry: Identifiable {
  let id: String
  let route: String
  let title: String
  let summary: String
  let tint: Color
  var eagerPrefetch: Bool = false
}

let tutorialLessons: [LessonEntry] = [
  LessonEntry(
    id: "01",
    route: "01_layout_fundamentals",
    title: "1. Layout and primitives",
    summary:
      "Learn how to use foundational layout primitives: Box, Stack, custom spacing, typography, and static assets.",
    tint: Color(red: 99 / 255, green: 102 / 255, blue: 241 / 255, opacity: 0.14),
    eagerPrefetch: true
  ),
  LessonEntry(
    id: "02",
    route: "02_interactive_states",
    title: "2. State and user inputs",
    summary:
      "Accept text input and trigger state updates using action bindings.",
    tint: Color(red: 59 / 255, green: 130 / 255, blue: 246 / 255, opacity: 0.14)
  ),
  LessonEntry(
    id: "03",
    route: "03_design_tokens_theming",
    title: "3. Design tokens and theming",
    summary:
      "Support light and dark themes using semantic design tokens and accessibility labels.",
    tint: Color(red: 6 / 255, green: 182 / 255, blue: 212 / 255, opacity: 0.14)
  ),
  LessonEntry(
    id: "04",
    route: "04_navigation_routing",
    title: "4. Multi-screen navigation",
    summary:
      "Embed routing tables with URL-synced client-side navigation transitions.",
    tint: Color(red: 16 / 255, green: 185 / 255, blue: 129 / 255, opacity: 0.14)
  ),
  LessonEntry(
    id: "05",
    route: "05_scroll_repeating_feeds",
    title: "5. Repeated feeds and lists",
    summary:
      "Render dynamic scrollable lists from structured array data.",
    tint: Color(red: 245 / 255, green: 158 / 255, blue: 11 / 255, opacity: 0.14)
  ),
  LessonEntry(
    id: "06",
    route: "06_gestures_animations",
    title: "6. Gestures and animations",
    summary:
      "Handle drag gestures and configure spring or ease animations.",
    tint: Color(red: 249 / 255, green: 115 / 255, blue: 22 / 255, opacity: 0.14)
  ),
  LessonEntry(
    id: "07",
    route: "07_vector_canvas",
    title: "7. 2D and 3D graphics",
    summary:
      "Draw lines, cubic curves, rectangles, and custom fills with graphics commands.",
    tint: Color(red: 244 / 255, green: 63 / 255, blue: 94 / 255, opacity: 0.14)
  ),
  LessonEntry(
    id: "08",
    route: "08_rich_third_party_views",
    title: "8. Web sandboxes and native views",
    summary:
      "Embed Google Maps, video player viewports, and custom sandboxed HTML blocks.",
    tint: Color(red: 168 / 255, green: 85 / 255, blue: 247 / 255, opacity: 0.14)
  ),
  LessonEntry(
    id: "09",
    route: "09_todomvc",
    title: "9. Complete application: TodoMVC",
    summary:
      "Explore a stateful task list tracking additions, completions, filtering, and removals.",
    tint: Color(red: 99 / 255, green: 102 / 255, blue: 241 / 255, opacity: 0.14)
  ),
  LessonEntry(
    id: "10",
    route: "10_device_integrations",
    title: "10. Native device and OS integrations",
    summary:
      "Test hardware and system integrations across mobile, desktop, and web platforms.",
    tint: Color(red: 59 / 255, green: 130 / 255, blue: 246 / 255, opacity: 0.14)
  ),
  LessonEntry(
    id: "11",
    route: "11_inpage_navigation",
    title: "11. In-page navigation and smooth scrolling",
    summary:
      "Implement smooth scrolling anchors and compile responsive navigation links into native web anchor tags and mobile viewports.",
    tint: Color(red: 6 / 255, green: 182 / 255, blue: 212 / 255, opacity: 0.14)
  ),
  LessonEntry(
    id: "12",
    route: "12_streaming_ssr",
    title: "12. Streaming server-side rendering (SSR) and Suspense",
    summary:
      "Deliver initial shells in the first HTTP chunk while streaming complex subtrees asynchronously.",
    tint: Color(red: 16 / 255, green: 185 / 255, blue: 129 / 255, opacity: 0.14)
  ),
  LessonEntry(
    id: "13",
    route: "13_component_gallery",
    title: "13. Standard components gallery",
    summary:
      "Explore Aether's suite of multiplatform standard components: Switch, Checkbox, RadioGroup, Picker, SegmentedControl, Slider, Pickers, Dialog, and Drawer.",
    tint: Color(red: 245 / 255, green: 158 / 255, blue: 11 / 255, opacity: 0.14)
  ),
  LessonEntry(
    id: "14",
    route: "14_offline",
    title: "14. Offline resilience and persistence",
    summary:
      "Pre-cache layout manifests in IndexedDB during idle time for fast offline navigation and persistence.",
    tint: Color(red: 249 / 255, green: 115 / 255, blue: 22 / 255, opacity: 0.14)
  ),
  LessonEntry(
    id: "15",
    route: "15_async_resources",
    title: "15. Async resources and state deltas",
    summary:
      "Fetch remote feeds declaratively with useQuery and dispatch atomic state mutations (append, update, remove).",
    tint: Color(red: 244 / 255, green: 63 / 255, blue: 94 / 255, opacity: 0.14)
  ),
  LessonEntry(
    id: "16",
    route: "16_entities",
    title: "16. Normalized entities and cross-screen sync",
    summary:
      "Zero-copy normalized entity store with direct memory slab mapping, cross-screen reactive sync, and real-network optimistic rollbacks.",
    tint: Color(red: 168 / 255, green: 85 / 255, blue: 247 / 255, opacity: 0.14)
  ),
  LessonEntry(
    id: "17",
    route: "17_i18n",
    title: "17. Internationalization",
    summary:
      "Translated messages, plural and ordinal rules, locale-aware number and date formatting, right-to-left layout, and localized validation messages.",
    tint: Color(red: 99 / 255, green: 102 / 255, blue: 241 / 255, opacity: 0.14)
  ),
]

@Screen(
  title: "Aether Tutorial",
  description: "Cross-platform Server-Driven UI engine with native performance."
)
struct OverviewHubScreen: View {
  @Environment(\.colorScheme) private var colorScheme
  @Environment(\.aetherRouter) private var router

  var body: some View {
    VStack(spacing: 0) {
      VStack(spacing: 0) {
        HStack(spacing: 8) {
          HStack(spacing: 8) {
            AsyncImage(
              url: URL(
                string: colorScheme == .dark
                  ? "/images/aetherux_logo_white.svg"
                  : "/images/aetherux_logo_black.svg")
            )
            .frame(width: 132, height: 22)
            .accessibilityLabel("AetherUX")
          }
          .onTapGesture {
            router.push("/swiftui/index")
          }

          Text("Tutorial overview")
            .tutorialHeaderSubtitle()

          Spacer()
        }
        .tutorialColumn()
      }
      .padding(16)
      .frame(maxWidth: .infinity)
      .background(AetherTheme.colors.surface)

      Divider()

      ScrollView {
        VStack(alignment: .leading, spacing: 16) {
          VStack(alignment: .leading, spacing: 8) {
            Text("Aether Tutorial")
              .tutorialTitleLarge()
              .accessibilityHeading(.h1)

            Text(
              "This interactive workspace provides a progressive tutorial suite. Select any card below to load the source code into your editor and preview the layout in the simulators."
            )
            .font(.subheadline)
            .foregroundStyle(AetherTheme.colors.textMuted)
            .lineSpacing(AetherTheme.leading.normal)
          }
          .tutorialCardSurface()

          Text("Onboarding curriculum")
            .tutorialTitleMedium()
            .accessibilityHeading(.h2)

          VStack(alignment: .leading, spacing: 12) {
            ForEach(tutorialLessons) { lesson in
              VStack(alignment: .leading, spacing: 6) {
                Text(lesson.title)
                  .accessibilityHeading(.h3)

                Text(lesson.summary)
                  .font(.caption)
                  .foregroundStyle(AetherTheme.colors.textMuted)
                  .lineSpacing(AetherTheme.leading.normal)
              }
              .frame(maxWidth: .infinity, alignment: .leading)
              .tutorialCardInteractive()
              .background(lesson.tint)
              .onTapGesture {
                if lesson.eagerPrefetch {
                  router.push(lesson.route, ["prefetch": "eager"])
                } else {
                  router.push(lesson.route)
                }
              }
            }
          }
        }
        .padding(16)
        .tutorialColumn()
      }
    }
    .tutorialScreenContainer()
  }
}
