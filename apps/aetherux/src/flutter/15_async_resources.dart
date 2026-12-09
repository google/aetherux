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
import 'package:http/http.dart' as http;

import 'global.dart';
import 'tutorial_header.dart';

@Screen(
  title: 'Lesson 15: Async resources and state deltas',
  description: 'Declarative resource fetching, useEntitySet, and atomic state mutations in Aether.',
)
class AsyncResourcesDemoScreen extends StatefulWidget {
  const AsyncResourcesDemoScreen({super.key});

  @override
  State<AsyncResourcesDemoScreen> createState() =>
      _AsyncResourcesDemoScreenState();
}

class _AsyncResourcesDemoScreenState extends State<AsyncResourcesDemoScreen> {
  String resourceStatus = '⚡ Live catalog synchronized';

  @SessionState()
  String selectedId = '';

  @EntitySet(
    'inventory_items',
    url: '/resources/initial_feed.json',
    entityType: 'product',
    staleTimeMs: 300000,
  )
  List<Map<String, dynamic>> items = [];

  @override
  Widget build(BuildContext context) {
    final router = Navigator.of(context);
    final theme = Theme.of(context);

    return Scaffold(
      backgroundColor: theme.colorScheme.surfaceContainerLow,
      body: Column(
        children: [
          const TutorialHeader(prevPath: '14_offline', nextPath: '16_entities'),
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
                            'Lesson 15: Async resources and state deltas',
                            style: theme.textTheme.headlineSmall,
                          ),
                          Text(
                            'Fetch a catalog declaratively with useEntitySet and apply atomic state deltas (append, update, remove). Lesson 16 edits the same entities, so its changes are reflected here across screens. This demo is served from static files: Reload from server fetches the original catalog again, where a real backend would return the saved values.',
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
                            'Asynchronous resource loading',
                            style: theme.textTheme.titleLarge?.copyWith(
                              fontSize: 20,
                              fontWeight: FontWeight.w700,
                              color: theme.colorScheme.onSurface,
                            ),
                          ),
                          Text(
                            'The useEntitySet hook connects declarative views to remote API endpoints with configurable caching, stale-while-revalidate policies, and atomic mutation helpers.',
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
                            'Live resource mutations',
                            style: theme.textTheme.titleSmall?.copyWith(
                              fontSize: 16,
                              fontWeight: FontWeight.w600,
                              color: theme.colorScheme.primary,
                            ),
                          ),
                          Wrap(
                            spacing: 8,
                            runSpacing: 8,
                            children: [
                              ElevatedButton(
                                style: ElevatedButton.styleFrom(
                                  visualDensity: VisualDensity.compact,
                                ),
                                onPressed: () {
                                  http.get(
                                    Uri.parse('/resources/initial_feed.json'),
                                  );
                                  setState(
                                    () => resourceStatus =
                                        '⚡ Live catalog synchronized',
                                  );
                                },
                                child: const Text('Reload from server'),
                              ),
                              FilledButton.tonal(
                                style: FilledButton.styleFrom(
                                  visualDensity: VisualDensity.compact,
                                ),
                                onPressed: () => http.post(
                                  Uri.parse('/resources/delta_append.json'),
                                ),
                                child: const Text('Add'),
                              ),
                              FilledButton.tonal(
                                style: FilledButton.styleFrom(
                                  visualDensity: VisualDensity.compact,
                                ),
                                onPressed: () => http.post(
                                  Uri.parse('/resources/delta_update.json'),
                                ),
                                child: const Text('Update'),
                              ),
                              FilledButton.tonal(
                                style: FilledButton.styleFrom(
                                  visualDensity: VisualDensity.compact,
                                ),
                                onPressed: () => http.post(
                                  Uri.parse('/resources/delta_remove.json'),
                                ),
                                child: const Text('Delete'),
                              ),
                            ],
                          ),
                          Container(
                            width: double.infinity,
                            padding: const EdgeInsets.symmetric(
                              horizontal: 14,
                              vertical: 10,
                            ),
                            decoration: BoxDecoration(
                              color: theme.colorScheme.surfaceContainer,
                              borderRadius: kSubtleBorderRadius,
                              border: Border.all(
                                color: theme.colorScheme.outlineVariant,
                              ),
                            ),
                            child: Row(
                              children: [
                                Text(
                                  resourceStatus,
                                  style: TextStyle(
                                    fontSize: 14,
                                    fontWeight: FontWeight.w500,
                                    color: theme.colorScheme.onSurface,
                                  ),
                                ),
                              ],
                            ),
                          ),
                          Padding(
                            padding: const EdgeInsets.only(top: 8),
                            child: Column(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              spacing: 8,
                              children: [
                                for (final item in items)
                                  GestureDetector(
                                    key: ValueKey(item['id']),
                                    onTap: () {
                                      setState(() => selectedId = item['id']);
                                      router.pushNamed(
                                        '16_entities',
                                        arguments: const NavigationOptions(
                                          prefetch: PrefetchMode.hover,
                                          transition: PageTransition.slideLeft,
                                        ),
                                      );
                                    },
                                    child: Container(
                                      padding: const EdgeInsets.all(12),
                                      decoration: BoxDecoration(
                                        color: theme.colorScheme.surface,
                                        borderRadius: kSubtleBorderRadius,
                                        border: Border.all(
                                          color:
                                              theme.colorScheme.outlineVariant,
                                        ),
                                      ),
                                      child: Row(
                                        spacing: 12,
                                        children: [
                                          Column(
                                            crossAxisAlignment:
                                                CrossAxisAlignment.start,
                                            spacing: 4,
                                            children: [
                                              Text(
                                                item['title'],
                                                style: TextStyle(
                                                  fontSize: 14,
                                                  fontWeight: FontWeight.w600,
                                                  color: theme
                                                      .colorScheme
                                                      .onSurface,
                                                ),
                                              ),
                                              Row(
                                                spacing: 8,
                                                children: [
                                                  Text(
                                                    'ID: ${item['id']}',
                                                    style: TextStyle(
                                                      fontSize: 12,
                                                      color: theme
                                                          .colorScheme
                                                          .onSurfaceVariant,
                                                    ),
                                                  ),
                                                  Container(
                                                    padding:
                                                        const EdgeInsets.symmetric(
                                                          horizontal: 8,
                                                          vertical: 2,
                                                        ),
                                                    decoration: BoxDecoration(
                                                      color:
                                                          item['status'] ==
                                                              'Low Stock'
                                                          ? const Color(
                                                              0xFFFFFBEB,
                                                            )
                                                          : item['status'] ==
                                                                'New Arrival'
                                                          ? const Color(
                                                              0xFFEFF6FF,
                                                            )
                                                          : const Color(
                                                              0xFFECFDF5,
                                                            ),
                                                      borderRadius:
                                                          BorderRadius.circular(
                                                            4,
                                                          ),
                                                      border: Border.all(
                                                        color:
                                                            item['status'] ==
                                                                'Low Stock'
                                                            ? const Color(
                                                                0xFFFDE68A,
                                                              )
                                                            : item['status'] ==
                                                                  'New Arrival'
                                                            ? const Color(
                                                                0xFFBFDBFE,
                                                              )
                                                            : const Color(
                                                                0xFFA7F3D0,
                                                              ),
                                                      ),
                                                    ),
                                                    child: Text(
                                                      item['status'] ??
                                                          'In Stock',
                                                      style: TextStyle(
                                                        fontSize: 12,
                                                        fontWeight:
                                                            FontWeight.w600,
                                                        color:
                                                            item['status'] ==
                                                                'Low Stock'
                                                            ? const Color(
                                                                0xFF92400E,
                                                              )
                                                            : item['status'] ==
                                                                  'New Arrival'
                                                            ? const Color(
                                                                0xFF1E40AF,
                                                              )
                                                            : const Color(
                                                                0xFF065F46,
                                                              ),
                                                      ),
                                                    ),
                                                  ),
                                                ],
                                              ),
                                            ],
                                          ),
                                          const Spacer(),
                                          Text(
                                            item['price'],
                                            style: TextStyle(
                                              fontSize: 16,
                                              fontWeight: FontWeight.w700,
                                              color:
                                                  theme.colorScheme.onSurface,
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
