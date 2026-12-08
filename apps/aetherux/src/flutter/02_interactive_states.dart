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
  title: 'Lesson 2: State and user inputs',
  description: 'Explore reactive local state, session state, and form controls in Aether.',
)
class InteractiveStates extends StatefulWidget {
  const InteractiveStates({super.key});

  @override
  State<InteractiveStates> createState() => _InteractiveStatesState();
}

class _InteractiveStatesState extends State<InteractiveStates> {
  int count = 0;
  int stepValue = 1;

  @SessionState()
  String username = '';

  String zipcode = '';

  @SessionState()
  String bio = '';

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final zipInvalid =
        zipcode.isNotEmpty && !RegExp(r'^[0-9]{5}$').hasMatch(zipcode);

    return Scaffold(
      backgroundColor: theme.colorScheme.surfaceContainerLow,
      body: Column(
        children: [
          const TutorialHeader(
            prevPath: '01_layout_fundamentals',
            nextPath: '03_design_tokens_theming',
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
                            'Lesson 2: State and user inputs',
                            style: theme.textTheme.headlineSmall,
                          ),
                          Text(
                            'Learn how to accept text input and bind user interactions, such as taps and typing, to dynamic local variables.',
                            style: theme.textTheme.bodyMedium,
                          ),
                        ],
                      ),
                    ),
                    Text(
                      'State-driven UI updates',
                      style: theme.textTheme.titleLarge,
                    ),
                    TutorialCard(
                      child: Column(
                        spacing: 8,
                        crossAxisAlignment: CrossAxisAlignment.center,
                        children: [
                          Text(
                            'Reactive counter',
                            style: theme.textTheme.titleSmall,
                          ),
                          Container(
                            width: 80,
                            height: 80,
                            padding: const EdgeInsets.all(16),
                            alignment: Alignment.center,
                            decoration: BoxDecoration(
                              color: theme.colorScheme.primaryContainer,
                              borderRadius: BorderRadius.circular(24),
                            ),
                            child: Text(
                              '$count',
                              key: const ValueKey('badge_counter_text'),
                              textAlign: TextAlign.center,
                              style: theme.textTheme.headlineLarge?.copyWith(
                                color: theme.colorScheme.primary,
                              ),
                            ),
                          ),
                          Wrap(
                            spacing: 16,
                            alignment: WrapAlignment.center,
                            children: [
                              FilledButton.tonal(
                                onPressed: () => setState(() => count -= 1),
                                child: const Text('Decrement'),
                              ),
                              FilledButton.tonal(
                                onPressed: () => setState(() => count += 1),
                                child: const Text('Increment'),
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
                            'Dynamic text input',
                            style: theme.textTheme.titleSmall,
                          ),
                          TextField(
                            decoration: const InputDecoration(
                              hintText: 'Type your name',
                            ),
                            onChanged: (val) => setState(() => username = val),
                          ),
                          Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            spacing: 4,
                            children: [
                              TextField(
                                decoration: const InputDecoration(
                                  hintText: 'Enter five-digit ZIP code',
                                ),
                                onChanged: (val) =>
                                    setState(() => zipcode = val),
                              ),
                              if (zipInvalid)
                                Text(
                                  'Enter a five-digit ZIP code',
                                  style: theme.textTheme.bodySmall?.copyWith(
                                    color: theme.colorScheme.error,
                                  ),
                                ),
                            ],
                          ),
                          TextField(
                            maxLines: null,
                            decoration: const InputDecoration(
                              hintText: 'Type your bio',
                            ),
                            onChanged: (val) => setState(() => bio = val),
                          ),
                          Container(
                            width: double.infinity,
                            padding: const EdgeInsets.all(12),
                            decoration: BoxDecoration(
                              color: theme.colorScheme.surfaceContainerLow,
                              borderRadius: kSubtleBorderRadius,
                              border: Border.all(
                                color: theme.colorScheme.outlineVariant,
                              ),
                            ),
                            child: Row(
                              spacing: 6,
                              children: [
                                Text(
                                  'Hello,',
                                  style: theme.textTheme.bodyMedium?.copyWith(
                                    color: theme.colorScheme.onSurfaceVariant,
                                  ),
                                ),
                                Text(
                                  username.isEmpty ? 'Stranger' : '$username!',
                                  style: theme.textTheme.bodyMedium?.copyWith(
                                    fontWeight: FontWeight.w700,
                                    color: theme.colorScheme.primary,
                                  ),
                                ),
                              ],
                            ),
                          ),
                          Container(
                            width: double.infinity,
                            padding: const EdgeInsets.all(12),
                            decoration: BoxDecoration(
                              color: theme.brightness == Brightness.dark
                                  ? const Color(0xFF0F172A)
                                  : const Color(0xFFF8FAFC),
                              borderRadius: kSubtleBorderRadius,
                            ),
                            child: Column(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              spacing: 6,
                              children: [
                                Text(
                                  'Bio:',
                                  style: theme.textTheme.labelSmall?.copyWith(
                                    fontWeight: FontWeight.w700,
                                    color: theme.colorScheme.onSurfaceVariant,
                                  ),
                                ),
                                Text(
                                  bio.isEmpty ? 'No bio provided' : bio,
                                  style: theme.textTheme.bodyMedium?.copyWith(
                                    color: theme.colorScheme.onSurface,
                                  ),
                                ),
                              ],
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
