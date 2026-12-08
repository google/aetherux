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
  title: 'Lesson 4: Navigation and routing',
  description: 'Master stack routing, nested views, declarative URL transitions, and deep linking in Aether.',
)
class NavigationRouting extends StatefulWidget {
  const NavigationRouting({super.key});

  @override
  State<NavigationRouting> createState() => _NavigationRoutingState();
}

class _NavigationRoutingState extends State<NavigationRouting> {
  String currentSubRoute = '/home';

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);

    return Scaffold(
      backgroundColor: theme.colorScheme.surfaceContainerLow,
      body: Column(
        children: [
          if (currentSubRoute == '/home')
            const TutorialHeader(
              prevPath: '03_design_tokens_theming',
              nextPath: '05_scroll_repeating_feeds',
            )
          else
            Container(
              width: double.infinity,
              padding: const EdgeInsets.all(12),
              decoration: BoxDecoration(
                color: theme.colorScheme.surfaceContainer,
                border: Border(
                  bottom: BorderSide(color: theme.colorScheme.outlineVariant),
                ),
              ),
              child: TutorialColumn(
                padding: EdgeInsets.zero,
                child: Row(
                  spacing: 8,
                  children: [
                    TextButton(
                      style: TextButton.styleFrom(
                        visualDensity: VisualDensity.compact,
                      ),
                      onPressed: () =>
                          setState(() => currentSubRoute = '/home'),
                      child: const Text('Back'),
                    ),
                    const Spacer(),
                    Text(
                      'Sub-route details',
                      style: theme.textTheme.titleLarge,
                    ),
                    const Spacer(),
                    const SizedBox(width: 60, height: 1),
                  ],
                ),
              ),
            ),
          Expanded(
            child: SingleChildScrollView(
              child: TutorialColumn(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  spacing: 16,
                  children: [
                    if (currentSubRoute == '/home')
                      TutorialCard(
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          spacing: 8,
                          children: [
                            Text(
                              'Lesson 4: Navigation and routing',
                              style: theme.textTheme.headlineSmall,
                            ),
                            Text(
                              'Learn how to handle multi-screen routing with client-side navigation using declarative Router and Route tags.',
                              style: theme.textTheme.bodyMedium,
                            ),
                          ],
                        ),
                      ),
                    if (currentSubRoute == '/home')
                      TutorialCard(
                        padding: const EdgeInsets.all(24),
                        backgroundColor: theme.colorScheme.surfaceContainerLow,
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.center,
                          spacing: 16,
                          children: [
                            Text(
                              'Sub-route screen: /home',
                              style: TextStyle(
                                fontSize: 16,
                                fontWeight: FontWeight.w500,
                                color: theme.colorScheme.onSurface,
                              ),
                            ),
                            Text(
                              'This is the default view loaded inside the demo\'s local Router path. Tap below to navigate to a sub-route.',
                              textAlign: TextAlign.center,
                              style: TextStyle(
                                fontSize: 14,
                                color: theme.colorScheme.onSurfaceVariant,
                                height: 1.5,
                              ),
                            ),
                            ElevatedButton(
                              onPressed: () =>
                                  setState(() => currentSubRoute = '/details'),
                              child: const Text('Go to details screen'),
                            ),
                          ],
                        ),
                      )
                    else
                      TutorialCard(
                        padding: const EdgeInsets.all(24),
                        backgroundColor: theme.colorScheme.surfaceContainerLow,
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.center,
                          spacing: 16,
                          children: [
                            Text(
                              'Sub-route screen: /details',
                              style: TextStyle(
                                fontSize: 16,
                                fontWeight: FontWeight.w500,
                                color: theme.colorScheme.onSurface,
                              ),
                            ),
                            Text(
                              'The router pushed this screen onto the navigation stack. You can return to /home or replace the history state.',
                              textAlign: TextAlign.center,
                              style: TextStyle(
                                fontSize: 14,
                                color: theme.colorScheme.onSurfaceVariant,
                                height: 1.5,
                              ),
                            ),
                            Row(
                              mainAxisAlignment: MainAxisAlignment.center,
                              spacing: 12,
                              children: [
                                FilledButton.tonal(
                                  onPressed: () =>
                                      setState(() => currentSubRoute = '/home'),
                                  child: const Text('Back to home'),
                                ),
                                OutlinedButton(
                                  onPressed: () =>
                                      setState(() => currentSubRoute = '/home'),
                                  child: const Text('Replace with /home'),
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
