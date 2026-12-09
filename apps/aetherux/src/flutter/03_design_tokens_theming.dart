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
import 'package:aether_flutter/borders.dart';
import 'package:flutter/material.dart';

import 'global.dart';
import 'tutorial_header.dart';

@Screen(
  title: 'Lesson 3: Design tokens, theming, and accessibility',
  description: 'Learn dynamic theming, CSS design tokens, and multiplatform accessibility landmarks in Aether.',
)
class DesignTokensTheming extends StatefulWidget {
  const DesignTokensTheming({super.key});

  @override
  State<DesignTokensTheming> createState() => _DesignTokensThemingState();
}

class _DesignTokensThemingState extends State<DesignTokensTheming> {
  String a11yLog =
      'Select any component to inspect its multiplatform screen reader announcement.';

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);

    return Scaffold(
      backgroundColor: theme.colorScheme.surfaceContainerLow,
      body: Column(
        children: [
          const TutorialHeader(
            prevPath: '02_interactive_states',
            nextPath: '04_navigation_routing',
          ),
          Expanded(
            child: SingleChildScrollView(
              child: TutorialColumn(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  spacing: 20,
                  children: [
                    TutorialCard(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 8,
                        children: [
                          Text(
                            'Lesson 3: Design tokens, theming, and accessibility',
                            style: theme.textTheme.headlineSmall,
                          ),
                          Text(
                            'Aether provides a cross-platform design token engine conforming to W3C DTCG standards, paired with native accessibility tree compilation across Android, iOS, and Web.',
                            style: theme.textTheme.bodyMedium,
                          ),
                        ],
                      ),
                    ),
                    Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      spacing: 12,
                      children: [
                        Text(
                          'Component variants, tokens, and accessibility',
                          style: theme.textTheme.titleLarge,
                        ),
                        Text(
                          'Standard components automatically resolve semantic theme tokens and compile accessibility attributes across Android (TalkBack), iOS (VoiceOver), and Web (ARIA).',
                          style: TextStyle(
                            fontSize: 14,
                            color: theme.colorScheme.onSurfaceVariant,
                            height: 1.5,
                          ),
                        ),
                        TutorialCard(
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            spacing: 16,
                            children: [
                              Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                spacing: 8,
                                children: [
                                  Text(
                                    'Button variants (interactive screen reader demo)',
                                    style: theme.textTheme.labelSmall?.copyWith(
                                      fontWeight: FontWeight.bold,
                                      color: theme.colorScheme.onSurfaceVariant,
                                    ),
                                  ),
                                  Text(
                                    'Select a button to inspect the announcement produced by native screen readers.',
                                    style: TextStyle(
                                      fontSize: 12,
                                      color: theme.colorScheme.onSurfaceVariant,
                                      height: 1.5,
                                    ),
                                  ),
                                  Wrap(
                                    spacing: 8,
                                    runSpacing: 8,
                                    children: [
                                      Semantics(
                                        label: 'Primary action button',
                                        button: true,
                                        child: ElevatedButton(
                                          style: ElevatedButton.styleFrom(
                                            visualDensity:
                                                VisualDensity.compact,
                                          ),
                                          onPressed: () => setState(() {
                                            a11yLog = 'Screen reader speech: "Primary action button, button. Provides supplementary guidance to assistive technologies."';
                                          }),
                                          child: const Text('Primary'),
                                        ),
                                      ),
                                      Semantics(
                                        label: 'Secondary action button',
                                        button: true,
                                        child: FilledButton.tonal(
                                          style: FilledButton.styleFrom(
                                            visualDensity:
                                                VisualDensity.compact,
                                          ),
                                          onPressed: () => setState(() {
                                            a11yLog = 'Screen reader speech: "Secondary action button, button. Opens additional options."';
                                          }),
                                          child: const Text('Secondary'),
                                        ),
                                      ),
                                      Semantics(
                                        label: 'Outline action button',
                                        button: true,
                                        child: OutlinedButton(
                                          style: OutlinedButton.styleFrom(
                                            visualDensity:
                                                VisualDensity.compact,
                                          ),
                                          onPressed: () => setState(() {
                                            a11yLog = 'Screen reader speech: "Outline action button, button. Toggles secondary view."';
                                          }),
                                          child: const Text('Outline'),
                                        ),
                                      ),
                                      Semantics(
                                        label: 'Ghost action button',
                                        button: true,
                                        child: TextButton(
                                          style: TextButton.styleFrom(
                                            visualDensity:
                                                VisualDensity.compact,
                                          ),
                                          onPressed: () => setState(() {
                                            a11yLog = 'Screen reader speech: "Ghost action button, button."';
                                          }),
                                          child: const Text('Ghost'),
                                        ),
                                      ),
                                      Semantics(
                                        label: 'Destructive action button',
                                        button: true,
                                        child: ElevatedButton(
                                          style: ElevatedButton.styleFrom(
                                            visualDensity:
                                                VisualDensity.compact,
                                            backgroundColor:
                                                theme.colorScheme.error,
                                            foregroundColor: Colors.white,
                                          ),
                                          onPressed: () => setState(() {
                                            a11yLog = 'Screen reader speech: "Destructive action button, button. Warning: this action is irreversible."';
                                          }),
                                          child: const Text('Destructive'),
                                        ),
                                      ),
                                    ],
                                  ),
                                  Container(
                                    width: double.infinity,
                                    padding: const EdgeInsets.all(12),
                                    decoration: BoxDecoration(
                                      color: theme.colorScheme.surface,
                                      borderRadius: kSubtleBorderRadius,
                                      border: DashedBorder.all(
                                        color: theme.colorScheme.outlineVariant,
                                      ),
                                    ),
                                    child: Column(
                                      crossAxisAlignment:
                                          CrossAxisAlignment.start,
                                      spacing: 4,
                                      children: [
                                        Text(
                                          'Simulated screen reader speech output:',
                                          style: theme.textTheme.labelSmall
                                              ?.copyWith(
                                                fontWeight: FontWeight.bold,
                                                color: theme
                                                    .colorScheme
                                                    .onSurfaceVariant,
                                              ),
                                        ),
                                        Text(
                                          a11yLog,
                                          style: theme.textTheme.bodySmall
                                              ?.copyWith(
                                                color:
                                                    theme.colorScheme.primary,
                                              ),
                                        ),
                                      ],
                                    ),
                                  ),
                                  Semantics(
                                    excludeSemantics: true,
                                    child: Container(
                                      width: double.infinity,
                                      padding: const EdgeInsets.all(10),
                                      alignment: Alignment.center,
                                      decoration: BoxDecoration(
                                        color: theme.colorScheme.surface,
                                        borderRadius: kSubtleBorderRadius,
                                        border: Border.all(
                                          color:
                                              theme.colorScheme.outlineVariant,
                                        ),
                                      ),
                                      child: Text(
                                        'Decorative visual banner (aria-hidden="true" — ignored by screen readers)',
                                        style: theme.textTheme.bodySmall,
                                      ),
                                    ),
                                  ),
                                ],
                              ),
                              Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                spacing: 8,
                                children: [
                                  Text(
                                    'Badge variants',
                                    style: theme.textTheme.labelSmall?.copyWith(
                                      fontWeight: FontWeight.bold,
                                      color: theme.colorScheme.onSurfaceVariant,
                                    ),
                                  ),
                                  Wrap(
                                    spacing: 8,
                                    runSpacing: 8,
                                    children: [
                                      Chip(
                                        backgroundColor:
                                            theme.colorScheme.primaryContainer,
                                        label: const Text('Primary'),
                                      ),
                                      const Chip(label: Text('Secondary')),
                                      Chip(
                                        side: BorderSide(
                                          color:
                                              theme.colorScheme.outlineVariant,
                                        ),
                                        label: const Text('Outline'),
                                      ),
                                      Chip(
                                        backgroundColor:
                                            theme.colorScheme.errorContainer,
                                        label: const Text('Destructive'),
                                      ),
                                    ],
                                  ),
                                ],
                              ),
                            ],
                          ),
                        ),
                      ],
                    ),
                    Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      spacing: 12,
                      children: [
                        Text(
                          'Surface elevation',
                          style: theme.textTheme.titleLarge,
                        ),
                        TutorialCard(
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            spacing: 12,
                            children: [
                              Text(
                                'Elevation tokens define layered depth via ambient and key shadows.',
                                style: TextStyle(
                                  fontSize: 14,
                                  color: theme.colorScheme.onSurfaceVariant,
                                  height: 1.5,
                                ),
                              ),
                              Padding(
                                padding: const EdgeInsets.only(top: 4),
                                child: IntrinsicHeight(
                                  child: Row(
                                    crossAxisAlignment:
                                        CrossAxisAlignment.stretch,
                                    spacing: 12,
                                    children: [
                                      Expanded(
                                        child: Container(
                                          padding: kScreenPadding,
                                          decoration: BoxDecoration(
                                            color: theme.colorScheme.surface,
                                            borderRadius: kSubtleBorderRadius,
                                            border: Border.all(
                                              color: theme
                                                  .colorScheme
                                                  .outlineVariant,
                                            ),
                                          ),
                                          child: const Center(
                                            child: Text(
                                              'Level 0',
                                              style: kNavButtonTextStyle,
                                            ),
                                          ),
                                        ),
                                      ),
                                      Expanded(
                                        child: Container(
                                          padding: kScreenPadding,
                                          decoration: BoxDecoration(
                                            color: theme.colorScheme.surface,
                                            borderRadius: kSubtleBorderRadius,
                                            boxShadow: const [
                                              BoxShadow(
                                                color: Color(0x0F000000),
                                                blurRadius: 3,
                                                offset: Offset(0, 1),
                                              ),
                                              BoxShadow(
                                                color: Color(0x0A000000),
                                                blurRadius: 2,
                                                offset: Offset(0, 1),
                                              ),
                                            ],
                                          ),
                                          child: const Center(
                                            child: Text(
                                              'Level 1',
                                              style: kNavButtonTextStyle,
                                            ),
                                          ),
                                        ),
                                      ),
                                      Expanded(
                                        child: Container(
                                          padding: kScreenPadding,
                                          decoration: BoxDecoration(
                                            color: theme.colorScheme.surface,
                                            borderRadius: kSubtleBorderRadius,
                                            boxShadow: const [
                                              BoxShadow(
                                                color: Color(0x14000000),
                                                blurRadius: 6,
                                                spreadRadius: -1,
                                                offset: Offset(0, 4),
                                              ),
                                              BoxShadow(
                                                color: Color(0x0A000000),
                                                blurRadius: 4,
                                                spreadRadius: -1,
                                                offset: Offset(0, 2),
                                              ),
                                            ],
                                          ),
                                          child: const Center(
                                            child: Text(
                                              'Level 2',
                                              style: kNavButtonTextStyle,
                                            ),
                                          ),
                                        ),
                                      ),
                                      Expanded(
                                        child: Container(
                                          padding: kScreenPadding,
                                          decoration: BoxDecoration(
                                            color: theme.colorScheme.surface,
                                            borderRadius: kSubtleBorderRadius,
                                            boxShadow: const [
                                              BoxShadow(
                                                color: Color(0x1A000000),
                                                blurRadius: 15,
                                                spreadRadius: -3,
                                                offset: Offset(0, 10),
                                              ),
                                              BoxShadow(
                                                color: Color(0x0D000000),
                                                blurRadius: 6,
                                                spreadRadius: -2,
                                                offset: Offset(0, 4),
                                              ),
                                            ],
                                          ),
                                          child: const Center(
                                            child: Text(
                                              'Level 3',
                                              style: kNavButtonTextStyle,
                                            ),
                                          ),
                                        ),
                                      ),
                                    ],
                                  ),
                                ),
                              ),
                            ],
                          ),
                        ),
                      ],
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
