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

class OfflineStory {
  final String id;
  final String category;
  final String source;
  final String time;
  final String title;

  const OfflineStory({
    required this.id,
    required this.category,
    required this.source,
    required this.time,
    required this.title,
  });
}

@Screen(
  title: 'Lesson 14: Offline resilience and persistence',
  description: 'Eager layout manifests, IndexedDB offline state, and zero-waterfall multiplatform rendering in Aether.',
  offline: 'eager',
)
class OfflineResilienceDemoScreen extends StatelessWidget {
  final List<OfflineStory> newsFeed;

  const OfflineResilienceDemoScreen({super.key, this.newsFeed = const []});

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);

    return Scaffold(
      backgroundColor: theme.colorScheme.surfaceContainerLow,
      body: Column(
        children: [
          const TutorialHeader(
            prevPath: '13_component_gallery',
            nextPath: '15_async_resources',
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
                            'Lesson 14: Offline resilience and persistence',
                            style: theme.textTheme.headlineSmall,
                          ),
                          Text(
                            'Learn how eager layout manifests and multi-tier IndexedDB storage enable fast startup rendering and offline network resilience.',
                            style: theme.textTheme.bodyMedium,
                          ),
                        ],
                      ),
                    ),
                    TutorialCard(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 8,
                        children: [
                          Text(
                            'Offline resilience',
                            style: theme.textTheme.titleLarge?.copyWith(
                              fontSize: 20,
                              fontWeight: FontWeight.bold,
                            ),
                          ),
                          Text(
                            'This screen uses offline="eager" to pre-cache the page layout manifest during idle time. Dynamic state data is injected by the backend and cached in local client storage (IndexedDB on Web, SQLite on Mobile) for fast offline cold paints.',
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
                      backgroundColor: theme.colorScheme.surfaceContainerLow,
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 12,
                        children: [
                          Text(
                            'Persisted data feed (cached layout)',
                            style: theme.textTheme.titleMedium?.copyWith(
                              color: theme.colorScheme.primary,
                            ),
                          ),
                          Text(
                            'The news feed below is bound directly to the layout and cached locally. If you disable your network connection, Aether loads the layout and renders cached data immediately from client storage without network waterfalls.',
                            style: TextStyle(
                              fontSize: 14,
                              color: theme.colorScheme.onSurfaceVariant,
                              height: 1.5,
                            ),
                          ),
                        ],
                      ),
                    ),
                    Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      spacing: 12,
                      children: [
                        for (final item in newsFeed)
                          Container(
                            key: ValueKey(item.id),
                            width: double.infinity,
                            padding: const EdgeInsets.all(12),
                            decoration: BoxDecoration(
                              color: theme.colorScheme.surfaceContainer,
                              borderRadius: kCardBorderRadius,
                              border: Border.all(
                                color: theme.colorScheme.outlineVariant,
                              ),
                            ),
                            child: Column(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              spacing: 8,
                              children: [
                                Row(
                                  spacing: 8,
                                  children: [
                                    Container(
                                      padding: const EdgeInsets.symmetric(
                                        horizontal: 6,
                                        vertical: 2,
                                      ),
                                      decoration: BoxDecoration(
                                        color:
                                            theme.colorScheme.primaryContainer,
                                        borderRadius: BorderRadius.circular(4),
                                      ),
                                      child: Text(
                                        item.category,
                                        style: theme.textTheme.labelSmall
                                            ?.copyWith(
                                              fontWeight: FontWeight.bold,
                                              color: theme.colorScheme.primary,
                                            ),
                                      ),
                                    ),
                                    Text(
                                      item.source,
                                      style: theme.textTheme.bodySmall,
                                    ),
                                    const Spacer(),
                                    Text(
                                      item.time,
                                      style: theme.textTheme.bodySmall,
                                    ),
                                  ],
                                ),
                                Text(
                                  item.title,
                                  style: theme.textTheme.bodyMedium?.copyWith(
                                    fontWeight: FontWeight.bold,
                                    color: theme.colorScheme.onSurface,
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
