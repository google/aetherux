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

import 'package:aether_flutter/aether_annotations.dart';
import 'package:aether_flutter/gestures.dart';
import 'package:flutter/material.dart';

import 'global.dart';
import 'tutorial_header.dart';

@Screen(
  title: 'Lesson 6: Gestures and micro-animations',
  description: 'Direct manipulation gestures, drag-drop physics, and declarative micro-animations in Aether.',
)
class GesturesAnimationsScreen extends StatefulWidget {
  const GesturesAnimationsScreen({super.key});

  @override
  State<GesturesAnimationsScreen> createState() =>
      _GesturesAnimationsScreenState();
}

class _GesturesAnimationsScreenState extends State<GesturesAnimationsScreen> {
  double dragX = 0;
  bool isPressed = false;
  String lastGesture = 'None';
  List<String> cards = [
    '1. Prioritize Tasks',
    '2. Execute Implementation',
    '3. Verify Across Platforms',
  ];
  int draggedIdx = -1;
  double snapX = 0;
  int snapIdx = 0;
  double zoomScale = 1;
  double zoomAngle = 0;
  int sheetDetent = 0;
  double minPrice = 80;
  double maxPrice = 320;

  void handleCardDrop(int targetIdx) {
    setState(() {
      if (draggedIdx >= 0 && draggedIdx != targetIdx) {
        final next = List.of(cards);
        final moved = next.removeAt(draggedIdx);
        next.insert(targetIdx, moved);
        cards = next;
      }
      draggedIdx = -1;
    });
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);

    return Scaffold(
      backgroundColor: theme.colorScheme.surfaceContainerLow,
      body: Column(
        children: [
          const TutorialHeader(
            prevPath: '05_scroll_repeating_feeds',
            nextPath: '07_vector_canvas',
          ),
          Expanded(
            child: SingleChildScrollView(
              child: TutorialColumn(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  spacing: 16,
                  children: [
                    TutorialCard(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 8,
                        children: [
                          Text(
                            'Lesson 6: Gestures and micro-animations',
                            style: theme.textTheme.headlineSmall,
                          ),
                          Text(
                            'Learn how to handle double taps, long presses, drag offsets, and drag-and-drop card reordering.',
                            style: theme.textTheme.bodyMedium,
                          ),
                        ],
                      ),
                    ),
                    Text(
                      'Advanced interactions',
                      style: theme.textTheme.titleLarge,
                    ),
                    TutorialCard(
                      child: Column(
                        spacing: 12,
                        crossAxisAlignment: CrossAxisAlignment.center,
                        children: [
                          Text(
                            'Tap gestures',
                            style: theme.textTheme.titleSmall,
                          ),
                          SizedBox(
                            width: double.infinity,
                            child: Text(
                              'Double-tap or long-press the card below.',
                              style: TextStyle(
                                fontSize: 12,
                                color: theme.colorScheme.onSurfaceVariant,
                                height: 1.5,
                              ),
                            ),
                          ),
                          Text(
                            'Last Gesture: $lastGesture',
                            key: const ValueKey('telemetry_label'),
                            style: theme.textTheme.labelLarge?.copyWith(
                              fontWeight: FontWeight.w700,
                              color: theme.colorScheme.primary,
                            ),
                          ),
                          GestureDetector(
                            onDoubleTap: () {
                              setState(() {
                                isPressed = true;
                                lastGesture = 'Double-tapped';
                              });
                            },
                            onLongPress: () {
                              setState(() {
                                isPressed = false;
                                lastGesture = 'Long-pressed';
                              });
                            },
                            child: Container(
                              key: const ValueKey('gesture_card'),
                              padding: const EdgeInsets.all(24),
                              alignment: Alignment.center,
                              decoration: BoxDecoration(
                                color: isPressed
                                    ? theme.colorScheme.primary
                                    : theme.colorScheme.surfaceContainerLow,
                                borderRadius: kCardBorderRadius,
                                border: Border.all(
                                  color: isPressed
                                      ? const Color(0xFFFFFFFF)
                                      : theme.colorScheme.primary,
                                  width: 3,
                                ),
                              ),
                              child: Text(
                                isPressed
                                    ? 'Long press to reset'
                                    : 'Double-tap or long-press',
                                key: const ValueKey('card_text'),
                                style: theme.textTheme.bodyLarge?.copyWith(
                                  fontWeight: FontWeight.w700,
                                  color: isPressed
                                      ? const Color(0xFFFFFFFF)
                                      : theme.colorScheme.onSurface,
                                ),
                              ),
                            ),
                          ),
                        ],
                      ),
                    ),
                    TutorialCard(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 12,
                        children: [
                          Text(
                            'Horizontal swipe coordinates',
                            style: theme.textTheme.titleSmall,
                          ),
                          Text(
                            'Drag the card left and right to see reactive translation coordinates in real time.',
                            style: TextStyle(
                              fontSize: 12,
                              color: theme.colorScheme.onSurfaceVariant,
                              height: 1.5,
                            ),
                          ),
                          Container(
                            width: double.infinity,
                            height: 60,
                            padding: const EdgeInsets.all(4),
                            decoration: BoxDecoration(
                              color: theme.colorScheme.surfaceContainerLow,
                              borderRadius: BorderRadius.circular(30),
                            ),
                            child: GestureDetector(
                              onHorizontalDragUpdate: (details) =>
                                  setState(() => dragX += details.delta.dx),
                              child: Transform.translate(
                                offset: Offset(dragX, 0),
                                child: Container(
                                  width: 52,
                                  height: 52,
                                  alignment: Alignment.center,
                                  decoration: BoxDecoration(
                                    color: theme.colorScheme.primary,
                                    borderRadius: BorderRadius.circular(26),
                                  ),
                                  child: Text(
                                    '↔',
                                    textAlign: TextAlign.center,
                                    style: theme.textTheme.titleLarge?.copyWith(
                                      fontSize: 20,
                                      fontWeight: FontWeight.w700,
                                      color: theme.colorScheme.onPrimary,
                                      height: 1,
                                    ),
                                  ),
                                ),
                              ),
                            ),
                          ),
                          SizedBox(
                            width: double.infinity,
                            child: Text(
                              'Drag Offset: ${dragX.round()}px',
                              key: const ValueKey('drag_offset_label'),
                              textAlign: TextAlign.center,
                              style: theme.textTheme.labelSmall?.copyWith(
                                fontWeight: FontWeight.w700,
                                color: theme.colorScheme.primary,
                              ),
                            ),
                          ),
                        ],
                      ),
                    ),
                    TutorialCard(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 12,
                        children: [
                          Text(
                            'Drag and drop card reordering',
                            style: theme.textTheme.titleSmall,
                          ),
                          Text(
                            'Drag and drop the cards to reorder them in the list.',
                            style: TextStyle(
                              fontSize: 12,
                              color: theme.colorScheme.onSurfaceVariant,
                              height: 1.5,
                            ),
                          ),
                          Column(
                            spacing: 8,
                            children: [
                              for (final (idx, card) in cards.indexed)
                                DragTarget<int>(
                                  key: ValueKey(idx),
                                  onAcceptWithDetails: (_) =>
                                      handleCardDrop(idx),
                                  builder:
                                      (
                                        context,
                                        candidateData,
                                        rejectedData,
                                      ) => Draggable<int>(
                                        data: idx,
                                        feedback: Material(
                                          child: Text(
                                            card,
                                            style: kLabelBoldStyle,
                                          ),
                                        ),
                                        onDragStarted: () =>
                                            setState(() => draggedIdx = idx),
                                        onDragEnd: (_) =>
                                            setState(() => draggedIdx = -1),
                                        child: Container(
                                          key: ValueKey('dnd_card_$idx'),
                                          padding: const EdgeInsets.all(14),
                                          decoration: BoxDecoration(
                                            color: draggedIdx == idx
                                                ? theme
                                                      .colorScheme
                                                      .surfaceContainerLow
                                                : theme.colorScheme.surface,
                                            borderRadius: kSubtleBorderRadius,
                                            border: Border.all(
                                              color: draggedIdx == idx
                                                  ? theme.colorScheme.primary
                                                  : theme
                                                        .colorScheme
                                                        .outlineVariant,
                                              width: draggedIdx == idx ? 2 : 1,
                                            ),
                                          ),
                                          child: Row(
                                            mainAxisAlignment:
                                                MainAxisAlignment.spaceBetween,
                                            children: [
                                              Text(
                                                card,
                                                style: kLabelBoldStyle.copyWith(
                                                  color: theme
                                                      .colorScheme
                                                      .onSurface,
                                                ),
                                              ),
                                              Text(
                                                '⋮⋮',
                                                style: TextStyle(
                                                  fontSize: 12,
                                                  color: theme
                                                      .colorScheme
                                                      .onSurfaceVariant,
                                                ),
                                              ),
                                            ],
                                          ),
                                        ),
                                      ),
                                ),
                            ],
                          ),
                        ],
                      ),
                    ),
                    TutorialCard(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 12,
                        children: [
                          Text(
                            'Snap-point swipe card',
                            style: theme.textTheme.titleSmall,
                          ),
                          Text(
                            'Drag left or right and release to fling and spring onto the nearest snap stop.',
                            style: TextStyle(
                              fontSize: 12,
                              color: theme.colorScheme.onSurfaceVariant,
                            ),
                          ),
                          Container(
                            width: double.infinity,
                            height: 60,
                            padding: const EdgeInsets.all(4),
                            decoration: BoxDecoration(
                              color: theme.colorScheme.surfaceContainerLow,
                              borderRadius: BorderRadius.circular(30),
                            ),
                            child: Row(
                              children: [
                                DragPhysics(
                                  minX: 0,
                                  maxX: 200,
                                  snapPointsX: const [0, 100, 200],
                                  snapIndexKey: 'snapIdx',
                                  child: GestureDetector(
                                    onHorizontalDragUpdate: (d) =>
                                        setState(() => snapX += d.delta.dx),
                                    child: Transform.translate(
                                      offset: Offset(snapX, 0),
                                      child: Container(
                                        key: const ValueKey('snap_card'),
                                        width: 96,
                                        height: 52,
                                        alignment: Alignment.center,
                                        decoration: BoxDecoration(
                                          color: theme.colorScheme.primary,
                                          borderRadius: BorderRadius.circular(
                                            26,
                                          ),
                                        ),
                                        child: Text(
                                          'Snap ↔',
                                          style: kLabelBoldStyle.copyWith(
                                            color: theme.colorScheme.onPrimary,
                                          ),
                                        ),
                                      ),
                                    ),
                                  ),
                                ),
                              ],
                            ),
                          ),
                          Text(
                            'Snap Stop: $snapIdx',
                            key: const ValueKey('snap_stop_label'),
                            style: TextStyle(
                              fontSize: 12,
                              fontWeight: FontWeight.bold,
                              color: theme.colorScheme.primary,
                            ),
                          ),
                        ],
                      ),
                    ),
                    TutorialCard(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.center,
                        spacing: 12,
                        children: [
                          Text(
                            'Pinch and rotate surface',
                            style: theme.textTheme.titleSmall,
                          ),
                          Text(
                            'Pinch to zoom (0.5x–3.0x) or twist to rotate (-45° to 45°), with rubber-band bounce back.',
                            style: TextStyle(
                              fontSize: 12,
                              color: theme.colorScheme.onSurfaceVariant,
                            ),
                          ),
                          GestureDetector(
                            onScaleUpdate: (d) => setState(() {
                              zoomScale = d.scale.clamp(0.5, 3.0);
                              zoomAngle = (d.rotation * 180 / 3.14159265).clamp(
                                -45.0,
                                45.0,
                              );
                            }),
                            child: Transform.scale(
                              scale: zoomScale,
                              child: Container(
                                key: const ValueKey('pinch_surface'),
                                width: 140,
                                height: 90,
                                alignment: Alignment.center,
                                decoration: BoxDecoration(
                                  color: theme.colorScheme.surfaceContainerLow,
                                  borderRadius: BorderRadius.circular(12),
                                  border: Border.all(
                                    color: theme.colorScheme.primary,
                                    width: 2,
                                  ),
                                ),
                                child: Text(
                                  'Pinch / Rotate',
                                  style: kLabelBoldStyle.copyWith(
                                    color: theme.colorScheme.onSurface,
                                  ),
                                ),
                              ),
                            ),
                          ),
                          Text(
                            'Scale: $zoomScale',
                            key: const ValueKey('pinch_label'),
                            style: TextStyle(
                              fontSize: 12,
                              fontWeight: FontWeight.bold,
                              color: theme.colorScheme.primary,
                            ),
                          ),
                          ElevatedButton(
                            onPressed: () => setState(() {
                              zoomScale = 1;
                              zoomAngle = 0;
                            }),
                            child: const Text('Reset transform'),
                          ),
                        ],
                      ),
                    ),
                    TutorialCard(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 12,
                        children: [
                          Text(
                            'Multi-detent bottom sheet',
                            style: theme.textTheme.titleSmall,
                          ),
                          Text(
                            'Open a platform-native bottom sheet with peek, half, and full detents.',
                            style: TextStyle(
                              fontSize: 12,
                              color: theme.colorScheme.onSurfaceVariant,
                            ),
                          ),
                          ElevatedButton(
                            onPressed: () => showModalBottomSheet(
                              context: context,
                              builder: (ctx) => Padding(
                                padding: const EdgeInsets.all(16),
                                child: Column(
                                  crossAxisAlignment: CrossAxisAlignment.start,
                                  spacing: 12,
                                  children: [
                                    Text(
                                      'Place details',
                                      style: theme.textTheme.titleSmall,
                                    ),
                                    Text('Active detent index: $sheetDetent'),
                                    Row(
                                      spacing: 8,
                                      children: [
                                        ElevatedButton(
                                          onPressed: () =>
                                              setState(() => sheetDetent = 0),
                                          child: const Text('Peek'),
                                        ),
                                        ElevatedButton(
                                          onPressed: () =>
                                              setState(() => sheetDetent = 1),
                                          child: const Text('Half'),
                                        ),
                                        ElevatedButton(
                                          onPressed: () =>
                                              setState(() => sheetDetent = 2),
                                          child: const Text('Full'),
                                        ),
                                      ],
                                    ),
                                    ElevatedButton(
                                      onPressed: () => Navigator.pop(ctx),
                                      child: const Text('Close'),
                                    ),
                                  ],
                                ),
                              ),
                            ),
                            child: const Text('Open detent sheet'),
                          ),
                        ],
                      ),
                    ),
                    TutorialCard(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 12,
                        children: [
                          Text(
                            'Price-range filter',
                            style: theme.textTheme.titleSmall,
                          ),
                          Text(
                            'Drag both thumbs on one track with a minimum separation of \$40.',
                            style: TextStyle(
                              fontSize: 12,
                              color: theme.colorScheme.onSurfaceVariant,
                            ),
                          ),
                          Slider(
                            key: const ValueKey('price_range'),
                            value: minPrice,
                            min: 0,
                            max: 500,
                            divisions: 50,
                            onChanged: (v) => setState(() => minPrice = v),
                          ),
                          Text(
                            'Min: \$$minPrice',
                            key: const ValueKey('price_range_label'),
                            style: TextStyle(
                              fontSize: 12,
                              fontWeight: FontWeight.bold,
                              color: theme.colorScheme.primary,
                            ),
                          ),
                        ],
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}
