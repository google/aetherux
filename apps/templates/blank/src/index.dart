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

import 'package:flutter/material.dart';

import 'components/greeting_card.dart';

const kCardTitleStyle = TextStyle(fontSize: 16, fontWeight: FontWeight.w600);
const kCardRadius = BorderRadius.circular(12);
const kButtonPadding = EdgeInsets.symmetric(horizontal: 16, vertical: 10);

class AppScreen extends StatefulWidget {
  const AppScreen({super.key});

  @override
  State<AppScreen> createState() => _AppScreenState();
}

class _AppScreenState extends State<AppScreen> {
  int count = 0;
  String userName = 'Aether Explorer';

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Scaffold(
      backgroundColor: theme.colorScheme.surfaceContainerLow,
      body: SingleChildScrollView(
        padding: const EdgeInsets.all(32),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          spacing: 24,
          children: [
            Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              spacing: 8,
              children: [
                Text(
                  'Welcome to {{APP_NAME}}! 🚀',
                  style: theme.textTheme.headlineLarge,
                ),
                Text(
                  'Your clean, cross-platform AetherUX application is ready.',
                  style: theme.textTheme.bodyMedium?.copyWith(fontSize: 16),
                ),
              ],
            ),
            GreetingCard(name: userName),
            Container(
              padding: const EdgeInsets.all(20),
              decoration: BoxDecoration(
                color: theme.colorScheme.surface,
                borderRadius: kCardRadius,
                border: Border.all(color: theme.colorScheme.outlineVariant),
              ),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                spacing: 16,
                children: [
                  const Text('Interactive State Demo', style: kCardTitleStyle),
                  Text(
                    'Current count: $count',
                    style: theme.textTheme.bodyMedium,
                  ),
                  Row(
                    spacing: 8,
                    children: [
                      Icon(
                        Icons.favorite_border,
                        color: theme.colorScheme.primary,
                        size: 24,
                        semanticLabel: 'Favorite',
                      ),
                      const Icon(Icons.arrow_back, size: 24),
                    ],
                  ),
                  Row(
                    spacing: 12,
                    children: [
                      ElevatedButton(
                        onPressed: () => setState(() => count += 1),
                        style: ElevatedButton.styleFrom(
                          backgroundColor: theme.colorScheme.primary,
                          foregroundColor: theme.colorScheme.onPrimary,
                          padding: kButtonPadding,
                        ),
                        child: const Text('Increment Count'),
                      ),
                      OutlinedButton(
                        onPressed: () => setState(() => count = 0),
                        style: OutlinedButton.styleFrom(
                          foregroundColor: theme.colorScheme.onSurface,
                          padding: kButtonPadding,
                        ),
                        child: const Text('Reset'),
                      ),
                    ],
                  ),
                ],
              ),
            ),
            const AndroidView(
              viewType: 'CustomCard',
              creationParams: {
                'title': 'Custom Native View',
                'description': 'This component is rendered inside an isolated native viewport sandbox.',
              },
            ),
          ],
        ),
      ),
    );
  }
}
