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
