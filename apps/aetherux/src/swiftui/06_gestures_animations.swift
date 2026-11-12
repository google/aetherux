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
  title: "Lesson 6: Gestures and micro-animations",
  description:
    "Direct manipulation gestures, drag-drop physics, and declarative micro-animations in Aether."
)
struct GesturesAnimationsScreen: View {
  @State private var dragX: Double = 0
  @State private var isPressed = false
  @State private var lastGesture = "None"
  @State private var cards: [String] = [
    "1. Prioritize Tasks",
    "2. Execute Implementation",
    "3. Verify Across Platforms",
  ]
  @State private var draggedIdx = -1

  func handleCardDrop(_ targetIdx: Int) {
    if draggedIdx >= 0 && draggedIdx != targetIdx {
      var next = cards
      let moved = next.remove(at: draggedIdx)
      next.insert(moved, at: targetIdx)
      cards = next
    }
    draggedIdx = -1
  }

  var body: some View {
    VStack(spacing: 0) {
      TutorialHeader(
        prevPath: "05_scroll_repeating_feeds",
        nextPath: "07_vector_canvas"
      )

      ScrollView {
        VStack(alignment: .leading, spacing: 16) {
          TutorialCard {
            Text("Lesson 6: Gestures and micro-animations")
              .tutorialTitleLarge()
              .accessibilityHeading(.h1)

            Text(
              "Learn how to handle double taps, long presses, drag offsets, and drag-and-drop card reordering."
            )
            .tutorialBodyMedium()
          }

          Text("Advanced interactions")
            .tutorialTitleMedium()
            .accessibilityHeading(.h2)

          TutorialCard {
            VStack(spacing: 12) {
              Text("Tap gestures")
                .accessibilityHeading(.h3)

              Text("Double-tap or long-press the card below.")
                .font(.caption)
                .foregroundStyle(AetherTheme.colors.textMuted)
                .frame(maxWidth: .infinity, alignment: .leading)
                .lineSpacing(AetherTheme.leading.relaxed)

              Text("Last Gesture: " + lastGesture)
                .font(.subheadline.bold())
                .foregroundStyle(AetherTheme.colors.primary)
                .id("telemetry_label")

              VStack {
                Text(isPressed ? "Long press to reset" : "Double-tap or long-press")
                  .font(.body.bold())
                  .foregroundStyle(isPressed ? Color.white : AetherTheme.colors.text)
                  .id("card_text")
              }
              .padding(24)
              .background(isPressed ? AetherTheme.colors.primary : AetherTheme.colors.surfaceSubtle)
              .clipShape(RoundedRectangle(cornerRadius: 12))
              .overlay(
                RoundedRectangle(cornerRadius: 12)
                  .stroke(isPressed ? Color.white : AetherTheme.colors.primary, lineWidth: 3)
              )
              .id("gesture_card")
              .onTapGesture(count: 2) {
                isPressed = true
                lastGesture = "Double-tapped"
              }
              .onLongPressGesture {
                isPressed = false
                lastGesture = "Long-pressed"
              }
            }
            .frame(maxWidth: .infinity)
          }

          TutorialCard(spacing: 12) {
            Text("Horizontal swipe coordinates")
              .accessibilityHeading(.h3)

            Text(
              "Drag the card left and right to see reactive translation coordinates in real time."
            )
            .font(.caption)
            .foregroundStyle(AetherTheme.colors.textMuted)
            .lineSpacing(AetherTheme.leading.relaxed)

            ZStack(alignment: .leading) {
              ZStack {
                Text("↔")
                  .font(.title3.bold())
                  .foregroundStyle(AetherTheme.colors.onPrimary)
              }
              .frame(width: 52, height: 52)
              .background(AetherTheme.colors.primary)
              .clipShape(Capsule())
              .offset(x: dragX, y: 0)
              .gesture(
                DragGesture()
                  .onChanged { value in
                    dragX = value.translation.width
                  }
              )
            }
            .padding(4)
            .frame(maxWidth: .infinity, minHeight: 60, maxHeight: 60, alignment: .leading)
            .background(AetherTheme.colors.surfaceSubtle)
            .clipShape(Capsule())

            Text("Drag Offset: \(Int(dragX.rounded()))px")
              .font(.caption.bold())
              .foregroundStyle(AetherTheme.colors.primary)
              .multilineTextAlignment(.center)
              .frame(maxWidth: .infinity)
              .id("drag_offset_label")
          }

          TutorialCard(spacing: 12) {
            Text("Drag and drop card reordering")
              .accessibilityHeading(.h3)

            Text("Drag and drop the cards to reorder them in the list.")
              .font(.caption)
              .foregroundStyle(AetherTheme.colors.textMuted)
              .lineSpacing(AetherTheme.leading.relaxed)

            VStack(alignment: .leading, spacing: 8) {
              ForEach(Array(cards.enumerated()), id: \.offset) { idx, card in
                HStack {
                  Text(card)
                    .font(.subheadline.bold())
                    .foregroundStyle(AetherTheme.colors.text)

                  Spacer()

                  Text("⋮⋮")
                    .font(.caption)
                    .foregroundStyle(AetherTheme.colors.textMuted)
                }
                .padding(14)
                .frame(maxWidth: .infinity)
                .background(
                  draggedIdx == idx ? AetherTheme.colors.surfaceSubtle : AetherTheme.colors.surface
                )
                .clipShape(RoundedRectangle(cornerRadius: 8))
                .overlay(
                  RoundedRectangle(cornerRadius: 8)
                    .stroke(
                      draggedIdx == idx ? AetherTheme.colors.primary : AetherTheme.colors.border,
                      lineWidth: draggedIdx == idx ? 2 : 1
                    )
                )
                .id("dnd_card_\(idx)")
                .onDrag {
                  draggedIdx = idx
                  return NSItemProvider()
                }
                .onDrop(of: [.text], isTargeted: nil) { _ in
                  handleCardDrop(idx)
                  return true
                }
              }
            }
          }
        }
        .padding(16)
      }
    }
    .tutorialScreenContainer()
  }
}
