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

import androidx.compose.animation.core.*
import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.shape.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.input.pointer.*
import androidx.compose.ui.text.font.*
import androidx.compose.ui.text.style.*
import androidx.compose.ui.unit.*
import com.google.aetherux.*
import com.google.aetherux.styles.*
import kotlin.math.roundToInt

@OptIn(ExperimentalMaterial3Api::class)
@Screen(
  title = "Lesson 6: Gestures and micro-animations",
  description =
    "Direct manipulation gestures, drag-drop physics, and declarative micro-animations in Aether.",
)
@Composable
fun GesturesAnimationsScreen() {
  Column(modifier = Modifier.tutorialScreenContainer()) {
    TutorialHeader(prevPath = "05_scroll_repeating_feeds", nextPath = "07_vector_canvas")

    var lastGesture by remember { mutableStateOf("None") }
    var isPressed by remember { mutableStateOf(false) }
    var dragX by remember { mutableFloatStateOf(0f) }
    var cards by remember {
      mutableStateOf(
        listOf("1. Prioritize Tasks", "2. Execute Implementation", "3. Verify Across Platforms")
      )
    }
    var draggedIdx by remember { mutableIntStateOf(-1) }
    var snapX by remember { mutableFloatStateOf(0f) }
    var snapIdx by remember { mutableIntStateOf(0) }
    var zoomScale by remember { mutableFloatStateOf(1f) }
    var zoomAngle by remember { mutableFloatStateOf(0f) }
    var bottomSheetOpen by remember { mutableStateOf(false) }
    var sheetDetent by remember { mutableIntStateOf(0) }
    var minPrice by remember { mutableFloatStateOf(80f) }
    var maxPrice by remember { mutableFloatStateOf(320f) }

    Column(modifier = Modifier.weight(1.0f).verticalScroll(rememberScrollState())) {
      Column(
        verticalArrangement = Arrangement.spacedBy(16.dp),
        modifier = Modifier.tutorialColumn().padding(16.dp),
      ) {
        // Lesson Intro Card
        Column(
          verticalArrangement = Arrangement.spacedBy(8.dp),
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
        ) {
          Text(
            text = "Lesson 6: Gestures and micro-animations",
            modifier = Modifier.tutorialTitleLarge().a11yHeadingLevel(1),
          )
          Text(
            text =
              "Learn how to handle double taps, long presses, drag offsets, and drag-and-drop card reordering.",
            modifier = Modifier.tutorialBodyMedium(),
          )
        }

        Text(
          text = "Advanced interactions",
          modifier = Modifier.tutorialTitleMedium().a11yHeadingLevel(2),
        )

        // Section 1: Double Tap & Long Press
        Box(
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp))
        ) {
          Column(
            verticalArrangement = Arrangement.spacedBy(12.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
          ) {
            Text(text = "Tap gestures", modifier = Modifier.a11yHeadingLevel(3))
            Text(
              text = "Double-tap or long-press the card below.",
              color = AetherTheme.colors.textMuted,
              fontSize = 12.sp,
              modifier = Modifier.paragraph(),
            )

            // Telemetry Indicator
            Text(
              text = "Last Gesture: $lastGesture",
              color = AetherTheme.colors.primary,
              fontSize = 14.sp,
              fontWeight = FontWeight.Bold,
              modifier = Modifier.id("telemetry_label"),
            )

            // Platform-Agnostic Reactive Gesture Card
            Box(
              contentAlignment = Alignment.Center,
              modifier =
                Modifier.id("gesture_card")
                  .align(Alignment.CenterHorizontally)
                  .padding(24.dp)
                  .background(
                    if (isPressed) AetherTheme.colors.primary else AetherTheme.colors.surfaceSubtle,
                    RoundedCornerShape(12.dp),
                  )
                  .border(
                    3.dp,
                    if (isPressed) Color("#fff") else AetherTheme.colors.primary,
                    RoundedCornerShape(12.dp),
                  )
                  .combinedClickable(
                    onClick = {},
                    onDoubleClick = {
                      isPressed = true
                      lastGesture = "Double-tapped"
                    },
                    onLongClick = {
                      isPressed = false
                      lastGesture = "Long-pressed"
                    },
                  ),
            ) {
              Text(
                text = if (isPressed) "Long press to reset" else "Double-tap or long-press",
                color = if (isPressed) Color("#fff") else AetherTheme.colors.text,
                fontSize = 16.sp,
                fontWeight = FontWeight.Bold,
                modifier = Modifier.id("card_text"),
              )
            }
          }
        }

        // Section 2: Drag Bindings
        Column(
          verticalArrangement = Arrangement.spacedBy(12.dp),
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
        ) {
          Text(text = "Horizontal swipe coordinates", modifier = Modifier.a11yHeadingLevel(3))
          Text(
            text =
              "Drag the card left and right to see reactive translation coordinates in real time.",
            color = AetherTheme.colors.textMuted,
            fontSize = 12.sp,
            modifier = Modifier.paragraph(),
          )

          // Drag Container Track
          Box(
            modifier =
              Modifier.fillMaxWidth()
                .height(60.dp)
                .background(AetherTheme.colors.surfaceSubtle, RoundedCornerShape(30.dp))
                .padding(4.dp)
                .clip(RoundedCornerShape(30.dp))
          ) {
            // Swipeable Thumb
            Box(
              contentAlignment = Alignment.Center,
              modifier =
                Modifier.size(52.dp)
                  .background(AetherTheme.colors.primary, RoundedCornerShape(26.dp))
                  .transform("translate(${dragX}px, 0px)")
                  .gestureDragXKey("dragX"),
            ) {
              Text(
                text = "↔",
                color = AetherTheme.colors.onPrimary,
                fontSize = 20.sp,
                fontWeight = FontWeight.Bold,
                textAlign = TextAlign.Center,
                modifier = Modifier.lineHeight("100%"),
              )
            }
          }

          Text(
            text = "Drag Offset: ${dragX.roundToInt()}px",
            color = AetherTheme.colors.primary,
            fontSize = 12.sp,
            fontWeight = FontWeight.Bold,
            textAlign = TextAlign.Center,
            modifier = Modifier.id("drag_offset_label"),
          )
        }

        // Section 3: Drag & Drop Card Reordering
        Column(
          verticalArrangement = Arrangement.spacedBy(12.dp),
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
        ) {
          Text(text = "Drag and drop card reordering", modifier = Modifier.a11yHeadingLevel(3))
          Text(
            text = "Drag and drop the cards to reorder them in the list.",
            color = AetherTheme.colors.textMuted,
            fontSize = 12.sp,
            modifier = Modifier.paragraph(),
          )

          Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            LazyColumn {
              itemsIndexed(cards, key = { idx, _ -> idx }) { idx, card ->
                Row(
                  horizontalArrangement = Arrangement.SpaceBetween,
                  verticalAlignment = Alignment.CenterVertically,
                  modifier =
                    Modifier.id("dnd_card_$idx")
                      .padding(14.dp)
                      .background(
                        if (draggedIdx == idx) AetherTheme.colors.surfaceSubtle
                        else AetherTheme.colors.surface,
                        RoundedCornerShape(8.dp),
                      )
                      .border(
                        if (draggedIdx == idx) 2.dp else 1.dp,
                        if (draggedIdx == idx) AetherTheme.colors.primary
                        else AetherTheme.colors.border,
                        RoundedCornerShape(8.dp),
                      )
                      .cursor("grab")
                      .draggable(true)
                      .onDragStart { draggedIdx = idx }
                      .onDragOver { preventDefault() }
                      .onDragEnd { draggedIdx = -1 }
                      .onDrop {
                        cards =
                          listOf(0, 1, 2).map { i ->
                            if (i == idx) cards[draggedIdx]
                            else if (draggedIdx < idx && i >= draggedIdx && i < idx) cards[i + 1]
                            else if (draggedIdx > idx && i <= draggedIdx && i > idx) cards[i - 1]
                            else cards[i]
                          }
                        draggedIdx = -1
                      },
                ) {
                  Text(
                    text = card,
                    color = AetherTheme.colors.text,
                    fontSize = 14.sp,
                    fontWeight = FontWeight.Bold,
                  )
                  Text(text = "⋮⋮", color = AetherTheme.colors.textMuted, fontSize = 12.sp)
                }
              }
            }
          }
        }

        // Section 4: Snap-Point Swipe Card
        Column(
          verticalArrangement = Arrangement.spacedBy(12.dp),
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
        ) {
          Text(text = "Snap-point swipe card", modifier = Modifier.a11yHeadingLevel(3))
          Text(
            text = "Drag left or right and release to fling and spring onto the nearest snap stop.",
            color = AetherTheme.colors.textMuted,
            fontSize = 12.sp,
            modifier = Modifier.paragraph(),
          )
          Box(
            modifier =
              Modifier.fillMaxWidth()
                .height(60.dp)
                .background(AetherTheme.colors.surfaceSubtle, RoundedCornerShape(30.dp))
                .padding(4.dp)
                .clipToBounds()
          ) {
            Box(
              contentAlignment = Alignment.Center,
              modifier =
                Modifier.id("snap_card")
                  .size(width = 96.dp, height = 52.dp)
                  .background(AetherTheme.colors.primary, RoundedCornerShape(26.dp))
                  .transform("translate(${snapX}px, 0px)")
                  .dragBounds(minX = 0f, maxX = 200f)
                  .snapPoints(x = listOf(0f, 100f, 200f), indexKey = "snapIdx")
                  .releaseSpring(spring())
                  .gestureDragXKey("snapX"),
            ) {
              Text(
                text = "Snap ↔",
                color = AetherTheme.colors.onPrimary,
                fontSize = 14.sp,
                fontWeight = FontWeight.Bold,
              )
            }
          }
          Text(
            text = "Snap Stop: $snapIdx",
            color = AetherTheme.colors.primary,
            fontSize = 12.sp,
            fontWeight = FontWeight.Bold,
            modifier = Modifier.id("snap_stop_label"),
          )
        }

        // Section 5: Pinch & Rotate Surface
        Column(
          horizontalAlignment = Alignment.CenterHorizontally,
          verticalArrangement = Arrangement.spacedBy(12.dp),
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
        ) {
          Text(text = "Pinch and rotate surface", modifier = Modifier.a11yHeadingLevel(3))
          Text(
            text =
              "Pinch to zoom (0.5x–3.0x) or twist to rotate (-45° to 45°), with rubber-band bounce back.",
            color = AetherTheme.colors.textMuted,
            fontSize = 12.sp,
            modifier = Modifier.paragraph(),
          )
          Box(
            contentAlignment = Alignment.Center,
            modifier =
              Modifier.id("pinch_surface")
                .size(width = 140.dp, height = 90.dp)
                .background(AetherTheme.colors.surfaceSubtle, RoundedCornerShape(12.dp))
                .border(2.dp, AetherTheme.colors.primary, RoundedCornerShape(12.dp))
                .scale(zoomScale)
                .pointerInput(Unit) {
                  detectTransformGestures { _, _, zoom, rotation ->
                    zoomScale = (zoomScale * zoom).coerceIn(0.5f, 3f)
                    zoomAngle = (zoomAngle + rotation).coerceIn(-45f, 45f)
                  }
                },
          ) {
            Text(
              text = "Pinch / Rotate",
              color = AetherTheme.colors.text,
              fontSize = 14.sp,
              fontWeight = FontWeight.Bold,
            )
          }
          Text(
            text = "Scale: $zoomScale",
            color = AetherTheme.colors.primary,
            fontSize = 12.sp,
            fontWeight = FontWeight.Bold,
            modifier = Modifier.id("pinch_label"),
          )
          Button(
            onClick = {
              zoomScale = 1f
              zoomAngle = 0f
            }
          ) {
            Text(text = "Reset transform")
          }
        }

        // Section 6: Multi-Detent Bottom Sheet
        Column(
          verticalArrangement = Arrangement.spacedBy(12.dp),
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
        ) {
          Text(text = "Multi-detent bottom sheet", modifier = Modifier.a11yHeadingLevel(3))
          Text(
            text = "Open a platform-native bottom sheet with peek, half, and full detents.",
            color = AetherTheme.colors.textMuted,
            fontSize = 12.sp,
            modifier = Modifier.paragraph(),
          )
          Row { Button(onClick = { bottomSheetOpen = true }) { Text(text = "Open detent sheet") } }
        }

        // Section 7: Price-Range Filter
        Column(
          verticalArrangement = Arrangement.spacedBy(12.dp),
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
        ) {
          Text(text = "Price-range filter", modifier = Modifier.a11yHeadingLevel(3))
          Text(
            text = "Drag both thumbs on one track with a minimum separation of $40.",
            color = AetherTheme.colors.textMuted,
            fontSize = 12.sp,
            modifier = Modifier.paragraph(),
          )
          Slider(
            value = minPrice,
            onValueChange = { minPrice = it },
            valueRange = 0f..500f,
            modifier = Modifier.id("price_range"),
          )
          Text(
            text = "Min: $$minPrice",
            color = AetherTheme.colors.primary,
            fontSize = 12.sp,
            fontWeight = FontWeight.Bold,
            modifier = Modifier.id("price_range_label"),
          )
        }

        if (bottomSheetOpen) {
          ModalBottomSheet(onDismissRequest = { bottomSheetOpen = false }) {
            Column(
              verticalArrangement = Arrangement.spacedBy(12.dp),
              modifier = Modifier.padding(16.dp),
            ) {
              Text(text = "Place details", modifier = Modifier.a11yHeadingLevel(3))
              Text(
                text = "Active detent index: $sheetDetent",
                color = AetherTheme.colors.textMuted,
                fontSize = 14.sp,
                modifier = Modifier.paragraph(),
              )
              Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(onClick = { sheetDetent = 0 }) { Text(text = "Peek") }
                Button(onClick = { sheetDetent = 1 }) { Text(text = "Half") }
                Button(onClick = { sheetDetent = 2 }) { Text(text = "Full") }
              }
              Button(onClick = { bottomSheetOpen = false }) { Text(text = "Close") }
            }
          }
        }
      }
    }
  }
}
