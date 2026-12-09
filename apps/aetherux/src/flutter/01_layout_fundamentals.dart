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
  title: 'Lesson 1: Layout primitives',
  description: 'Master flexbox, responsive stacks, and alignment in Aether.',
)
class LayoutFundamentals extends StatelessWidget {
  const LayoutFundamentals({super.key});

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);

    return Scaffold(
      backgroundColor: theme.colorScheme.surfaceContainerLow,
      body: Column(
        children: [
          const TutorialHeader(
            prevPath: '00_overview_hub',
            nextPath: '02_interactive_states',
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
                            'Lesson 1: Layout primitives',
                            style: theme.textTheme.headlineSmall,
                          ),
                          Text(
                            'Learn the foundational building blocks of AetherUX layouts: Stack for vertical or horizontal arrangements, Box for borders and container styles, and typography weights.',
                            style: TextStyle(
                              fontSize: 14,
                              color: theme.colorScheme.onSurfaceVariant,
                              height: 1.5,
                            ),
                          ),
                        ],
                      ),
                    ),
                    Text(
                      'Layout structures',
                      style: theme.textTheme.titleLarge,
                    ),
                    TutorialCard(
                      borderRadius: kSubtleBorderRadius,
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 8,
                        children: [
                          const Text(
                            'Horizontal stack (row layout)',
                            style: kSectionSubtitleStyle,
                          ),
                          Row(
                            spacing: 12,
                            children: [
                              Container(
                                width: 60,
                                height: 40,
                                decoration: BoxDecoration(
                                  color: const Color(0xFFEF4444),
                                  borderRadius: BorderRadius.circular(6),
                                ),
                              ),
                              Container(
                                width: 60,
                                height: 40,
                                decoration: BoxDecoration(
                                  color: const Color(0xFF3B82F6),
                                  borderRadius: BorderRadius.circular(6),
                                ),
                              ),
                              Container(
                                width: 60,
                                height: 40,
                                decoration: BoxDecoration(
                                  color: const Color(0xFF10B981),
                                  borderRadius: BorderRadius.circular(6),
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
                          const Text(
                            'Style box containers',
                            style: kCardTitleStyle,
                          ),
                          ClipRRect(
                            borderRadius: kSubtleBorderRadius,
                            child: Container(
                              width: double.infinity,
                              height: 120,
                              color: const Color(0xFFCBD5E1),
                              child: Image.asset(
                                '/images/bath.png',
                                width: double.infinity,
                                height: 120,
                                fit: BoxFit.cover,
                                semanticLabel:
                                    'Scenic view of the historic Roman Baths',
                              ),
                            ),
                          ),
                          Text(
                            'A Box acts as a generic layout container. By setting borders, padding, shadows, and clipBounds, you can build cards that match native platform styling.',
                            style: TextStyle(
                              fontSize: 14,
                              color: theme.colorScheme.onSurfaceVariant,
                              height: 1.5,
                            ),
                          ),
                        ],
                      ),
                    ),
                    TutorialCard(
                      borderRadius: kSubtleBorderRadius,
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 8,
                        children: [
                          const Text(
                            'Format text and font sizes',
                            style: kSectionSubtitleStyle,
                          ),
                          Text(
                            'Headline (2xl / bold)',
                            style: TextStyle(
                              fontSize: 24,
                              fontWeight: FontWeight.bold,
                              height: 1.25,
                              color: theme.colorScheme.primary,
                            ),
                          ),
                          Text(
                            'Subheadline (lg / semibold)',
                            style: TextStyle(
                              fontSize: 18,
                              fontWeight: FontWeight.w600,
                              height: 1.375,
                              color: theme.colorScheme.onSurface,
                            ),
                          ),
                          Text(
                            'Body text (base / regular)',
                            style: TextStyle(
                              fontSize: 16,
                              fontWeight: FontWeight.w400,
                              height: 1.5,
                              color: theme.colorScheme.onSurface,
                            ),
                          ),
                          Text(
                            'Caption or secondary metadata (xs / muted)',
                            style: theme.textTheme.bodySmall?.copyWith(
                              fontWeight: FontWeight.w500,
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
