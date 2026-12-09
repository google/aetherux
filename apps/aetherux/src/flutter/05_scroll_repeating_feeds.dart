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
import 'lazy_feed_item.dart';
import 'tutorial_header.dart';

class FeedStory {
  final String id;
  final String category;
  final String source;
  final String time;
  final String title;
  final String imageUrl;

  const FeedStory({
    required this.id,
    required this.category,
    required this.source,
    required this.time,
    required this.title,
    required this.imageUrl,
  });
}

@Screen(
  title: 'Lesson 5: Repeated feeds and lists',
  description: 'Efficient infinite scrolling, lazy viewport hydration, and virtualized feeds in Aether.',
)
class ScrollRepeatingFeeds extends StatefulWidget {
  final List<FeedStory> newsFeed;

  const ScrollRepeatingFeeds({super.key, this.newsFeed = const []});

  @override
  State<ScrollRepeatingFeeds> createState() => _ScrollRepeatingFeedsState();
}

class _ScrollRepeatingFeedsState extends State<ScrollRepeatingFeeds> {
  String searchQuery = '';

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);

    return Scaffold(
      backgroundColor: theme.colorScheme.surfaceContainerLow,
      body: Column(
        children: [
          const TutorialHeader(
            prevPath: '04_navigation_routing',
            nextPath: '06_gestures_animations',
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
                            'Lesson 5: Repeated feeds and lists',
                            style: theme.textTheme.headlineSmall,
                          ),
                          Text(
                            'Learn how to render dynamic lists using the repeat_items layout loop. Type in the field below to filter list items in real time.',
                            style: theme.textTheme.bodyMedium,
                          ),
                        ],
                      ),
                    ),
                    Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      spacing: 8,
                      children: [
                        Text(
                          'Server-side static feed (unfiltered)',
                          style: theme.textTheme.titleLarge,
                        ),
                        Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          spacing: 12,
                          children: [
                            for (final item in widget.newsFeed)
                              Container(
                                key: ValueKey(item.id),
                                width: double.infinity,
                                padding: const EdgeInsets.all(12),
                                decoration: BoxDecoration(
                                  color: theme.colorScheme.surfaceContainerLow,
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
                                            color: theme
                                                .colorScheme
                                                .tertiaryContainer,
                                            borderRadius: BorderRadius.circular(
                                              4,
                                            ),
                                          ),
                                          child: Text(
                                            item.category,
                                            style: theme.textTheme.labelSmall
                                                ?.copyWith(
                                                  fontWeight: FontWeight.bold,
                                                  color: theme
                                                      .colorScheme
                                                      .tertiary,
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
                                      style: theme.textTheme.bodyMedium
                                          ?.copyWith(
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
                    Column(
                      spacing: 8,
                      children: [
                        Text(
                          'Client-side dynamic repeater feed (real-time filter)',
                          style: theme.textTheme.titleLarge,
                        ),
                        Padding(
                          padding: const EdgeInsets.all(4),
                          child: TextField(
                            controller: TextEditingController(
                              text: searchQuery,
                            ),
                            decoration: const InputDecoration(
                              hintText: 'Filter feed items',
                            ),
                            onChanged: (val) =>
                                setState(() => searchQuery = val),
                          ),
                        ),
                        Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          spacing: 12,
                          children: [
                            for (final item in widget.newsFeed.where(
                              (item) =>
                                  searchQuery.isEmpty ||
                                  item.title.toLowerCase().contains(
                                    searchQuery.toLowerCase(),
                                  ) ||
                                  item.source.toLowerCase().contains(
                                    searchQuery.toLowerCase(),
                                  ),
                            ))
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
                                            color: theme
                                                .colorScheme
                                                .primaryContainer,
                                            borderRadius: BorderRadius.circular(
                                              4,
                                            ),
                                          ),
                                          child: Text(
                                            item.category,
                                            style: theme.textTheme.labelSmall
                                                ?.copyWith(
                                                  fontWeight: FontWeight.bold,
                                                  color:
                                                      theme.colorScheme.primary,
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
                                      style: theme.textTheme.bodyMedium
                                          ?.copyWith(
                                            fontWeight: FontWeight.bold,
                                            color: theme.colorScheme.onSurface,
                                          ),
                                    ),
                                    ClipRRect(
                                      borderRadius: BorderRadius.circular(6),
                                      child: Image.network(
                                        item.imageUrl,
                                        semanticLabel: item.title,
                                        width: double.infinity,
                                        height: 100,
                                        fit: BoxFit.cover,
                                      ),
                                    ),
                                  ],
                                ),
                              ),
                          ],
                        ),
                        Padding(
                          padding: const EdgeInsets.only(top: 12),
                          child: Column(
                            spacing: 8,
                            children: [
                              Text(
                                'Scroll-triggered lazy subcomponent',
                                style: theme.textTheme.titleLarge,
                              ),
                              FutureBuilder<bool>(
                                future: Future.value(true),
                                builder: (context, snapshot) {
                                  if (snapshot.connectionState ==
                                      ConnectionState.waiting) {
                                    return Container(
                                      width: double.infinity,
                                      height: 140,
                                      decoration: BoxDecoration(
                                        color: theme
                                            .colorScheme
                                            .surfaceContainerLow,
                                        borderRadius: kCardBorderRadius,
                                      ),
                                    );
                                  }
                                  return const LazyFeedItem();
                                },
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
