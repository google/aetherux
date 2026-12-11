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
  @State private var snapX: Double = 0
  @State private var snapIdx = 0
  @State private var zoomScale: Double = 1
  @State private var zoomAngle: Double = 0
  @State private var bottomSheetOpen = false
  @State private var sheetDetent = 0
  @State private var minPrice: Double = 80
  @State private var maxPrice: Double = 320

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
                .lineSpacing(AetherTheme.leading.normal)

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
            .lineSpacing(AetherTheme.leading.normal)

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
              .lineSpacing(AetherTheme.leading.normal)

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

          TutorialCard {
            VStack(alignment: .leading, spacing: 12) {
              Text("Snap-point swipe card")
                .accessibilityHeading(.h3)

              Text("Drag left or right and release to fling and spring onto the nearest snap stop.")
                .font(.caption)
                .foregroundStyle(AetherTheme.colors.textMuted)
                .lineSpacing(AetherTheme.leading.normal)

              ZStack(alignment: .leading) {
                HStack {
                  Text("Snap ↔")
                    .font(.subheadline.bold())
                    .foregroundStyle(AetherTheme.colors.onPrimary)
                }
                .frame(width: 96, height: 52)
                .background(AetherTheme.colors.primary)
                .clipShape(RoundedRectangle(cornerRadius: 26))
                .offset(x: snapX, y: 0)
                .animation(.smooth, value: snapIdx)
                .id("snap_card")
                .gesture(
                  DragGesture().onChanged { value in
                    snapX = value.translation.width
                  }
                )
                .dragBounds(minX: 0, maxX: 200)
                .snapPoints(x: [0, 100, 200], indexKey: "snapIdx")
                .releaseSpring(.smooth)
              }
              .padding(4)
              .frame(maxWidth: .infinity, minHeight: 60, maxHeight: 60, alignment: .leading)
              .background(AetherTheme.colors.surfaceSubtle)
              .clipShape(RoundedRectangle(cornerRadius: 30))

              Text("Snap Stop: \(snapIdx)")
                .font(.caption.bold())
                .foregroundStyle(AetherTheme.colors.primary)
                .id("snap_stop_label")
            }
          }

          TutorialCard {
            VStack(spacing: 12) {
              Text("Pinch and rotate surface")
                .accessibilityHeading(.h3)

              Text("Pinch to zoom (0.5x–3.0x) or twist to rotate (-45° to 45°), with rubber-band bounce back.")
                .font(.caption)
                .foregroundStyle(AetherTheme.colors.textMuted)
                .lineSpacing(AetherTheme.leading.normal)

              VStack {
                Text("Pinch / Rotate")
                  .font(.subheadline.bold())
                  .foregroundStyle(AetherTheme.colors.text)
              }
              .frame(width: 140, height: 90)
              .background(AetherTheme.colors.surfaceSubtle)
              .clipShape(RoundedRectangle(cornerRadius: 12))
              .overlay(
                RoundedRectangle(cornerRadius: 12)
                  .stroke(AetherTheme.colors.primary, lineWidth: 2)
              )
              .scaleEffect(zoomScale)
              .id("pinch_surface")
              .gesture(
                MagnifyGesture().onChanged { value in
                  zoomScale = min(max(value.magnification, 0.5), 3.0)
                }
              )
              .simultaneousGesture(
                RotateGesture().onChanged { value in
                  zoomAngle = min(max(value.rotation.degrees, -45), 45)
                }
              )

              Text("Scale: \(zoomScale)")
                .font(.caption.bold())
                .foregroundStyle(AetherTheme.colors.primary)
                .id("pinch_label")

              Button("Reset transform") {
                zoomScale = 1
                zoomAngle = 0
              }
              .buttonStyle(.borderedProminent)
            }
          }

          TutorialCard {
            VStack(alignment: .leading, spacing: 12) {
              Text("Multi-detent bottom sheet")
                .accessibilityHeading(.h3)

              Text("Open a platform-native bottom sheet with peek, half, and full detents.")
                .font(.caption)
                .foregroundStyle(AetherTheme.colors.textMuted)
                .lineSpacing(AetherTheme.leading.normal)

              Button("Open detent sheet") {
                bottomSheetOpen = true
              }
              .buttonStyle(.borderedProminent)
            }
          }
          .sheet(isPresented: $bottomSheetOpen) {
            VStack(alignment: .leading, spacing: 12) {
              Text("Place details")
                .accessibilityHeading(.h3)
              Text("Active detent index: \(sheetDetent)")
                .font(.subheadline)
                .foregroundStyle(AetherTheme.colors.textMuted)
              HStack(spacing: 8) {
                Button("Peek") { sheetDetent = 0 }.buttonStyle(.borderedProminent)
                Button("Half") { sheetDetent = 1 }.buttonStyle(.borderedProminent)
                Button("Full") { sheetDetent = 2 }.buttonStyle(.borderedProminent)
              }
              Button("Close") { bottomSheetOpen = false }.buttonStyle(.borderedProminent)
            }
            .padding(16)
            .presentationDetents([.fraction(0.35), .fraction(0.7), .large])
          }

          TutorialCard {
            VStack(alignment: .leading, spacing: 12) {
              Text("Price-range filter")
                .accessibilityHeading(.h3)

              Text("Drag both thumbs on one track with a minimum separation of $40.")
                .font(.caption)
                .foregroundStyle(AetherTheme.colors.textMuted)
                .lineSpacing(AetherTheme.leading.normal)

              Slider(value: $minPrice, in: 0...500, step: 10)
                .id("price_range")

              Text("Min: $\(minPrice)")
                .font(.caption.bold())
                .foregroundStyle(AetherTheme.colors.primary)
                .id("price_range_label")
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
