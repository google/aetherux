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

import 'dart:math';

import 'package:aether_flutter/aether_annotations.dart';
import 'package:flutter/material.dart';
import 'package:http/http.dart' as http;
import 'package:intl/intl.dart';

import 'global.dart';
import 'tutorial_header.dart';

@Screen(
  title: 'Lesson 16: Normalized entities and cross-screen sync',
  description: 'Edit a normalized entity once and see it change on every screen, with optimistic saves that roll back when the server rejects them.',
)
class GlobalEntitiesDemoScreen extends StatefulWidget {
  const GlobalEntitiesDemoScreen({super.key});

  @override
  State<GlobalEntitiesDemoScreen> createState() =>
      _GlobalEntitiesDemoScreenState();
}

class _GlobalEntitiesDemoScreenState extends State<GlobalEntitiesDemoScreen> {
  @SessionState()
  String selectedId = 'item_1';

  String draftPrice = '';
  String draftStatus = '';
  bool simulateError = false;
  String saveState = 'idle';
  String saveMessage = 'Change the price or the stock status, then save.';

  @Entity('product', keyGetter: 'productId')
  Map<String, dynamic> product = {};

  String get productId => selectedId.isNotEmpty ? selectedId : 'item_1';

  @EntitySet(
    'inventory_items',
    url: '/resources/initial_feed.json',
    entityType: 'product',
    staleTimeMs: 300000,
  )
  List<Map<String, dynamic>> inventoryItems = [];

  String get activeTitle =>
      product['title'] ??
      (selectedId == 'item_2'
          ? 'Wireless Noise-Canceling Earbuds'
          : selectedId == 'item_3'
          ? 'Mechanical Ergonomic Keyboard'
          : 'Coffee Maker Pro');

  String get activePrice =>
      product['price'] ??
      (selectedId == 'item_2'
          ? '\$129.99'
          : selectedId == 'item_3'
          ? '\$159.00'
          : '\$79.99');

  String get activeStatus => product['status'] ?? 'In Stock';

  String get shownPrice => draftPrice.isNotEmpty ? draftPrice : activePrice;

  String get shownStatus => draftStatus.isNotEmpty ? draftStatus : activeStatus;

  bool get hasDraft => draftPrice != '' || draftStatus != '';

  @override
  Widget build(BuildContext context) {
    final router = Navigator.of(context);
    final theme = Theme.of(context);

    return Scaffold(
      backgroundColor: theme.colorScheme.surfaceContainerLow,
      body: Column(
        children: [
          const TutorialHeader(
            prevPath: '15_async_resources',
            nextPath: '17_i18n',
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
                            'Lesson 16: Normalized entities and cross-screen sync',
                            style: theme.textTheme.headlineSmall,
                          ),
                          Text(
                            'Lesson 15 and this screen share the inventory_items entity set, so each product is stored once. Save an edit here and Lesson 15 shows it immediately, before the server answers. If the server rejects the change, it is rolled back on both screens.',
                            style: theme.textTheme.bodyMedium,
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
                            'Product',
                            style: TextStyle(
                              fontSize: 16,
                              fontWeight: FontWeight.w600,
                              color: theme.colorScheme.onSurface,
                            ),
                          ),
                          Wrap(
                            spacing: 8,
                            runSpacing: 8,
                            children: [
                              for (final id in ['item_1', 'item_2', 'item_3'])
                                ChoiceChip(
                                  key: ValueKey(id),
                                  label: Text(
                                    id == 'item_1'
                                        ? 'Coffee Maker'
                                        : id == 'item_2'
                                        ? 'Earbuds'
                                        : 'Keyboard',
                                  ),
                                  selected:
                                      (selectedId.isNotEmpty
                                          ? selectedId
                                          : 'item_1') ==
                                      id,
                                  onSelected: (_) => setState(() {
                                    selectedId = id;
                                    draftPrice = '';
                                    draftStatus = '';
                                    saveState = 'idle';
                                    saveMessage = 'Change the price or the stock status, then save.';
                                  }),
                                ),
                            ],
                          ),
                        ],
                      ),
                    ),
                    TutorialCard(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 16,
                        children: [
                          Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            spacing: 4,
                            children: [
                              Text(
                                activeTitle,
                                style: theme.textTheme.titleLarge?.copyWith(
                                  fontSize: 18,
                                  fontWeight: FontWeight.w700,
                                  color: theme.colorScheme.onSurface,
                                ),
                              ),
                              Text(
                                'Saved: $activePrice · $activeStatus',
                                style: TextStyle(
                                  fontSize: 14,
                                  color: theme.colorScheme.onSurfaceVariant,
                                ),
                              ),
                            ],
                          ),
                          Row(
                            mainAxisAlignment: MainAxisAlignment.spaceBetween,
                            spacing: 12,
                            children: [
                              Text(
                                'Price',
                                style: TextStyle(
                                  fontSize: 14,
                                  fontWeight: FontWeight.w600,
                                  color: theme.colorScheme.onSurface,
                                ),
                              ),
                              Row(
                                spacing: 8,
                                children: [
                                  OutlinedButton(
                                    style: OutlinedButton.styleFrom(
                                      visualDensity: VisualDensity.compact,
                                    ),
                                    onPressed: () {
                                      setState(() {
                                        final cur =
                                            NumberFormat.simpleCurrency(
                                              locale: 'en_US',
                                              name: 'USD',
                                            ).tryParse(shownPrice) ??
                                            50;
                                        draftPrice =
                                            NumberFormat.simpleCurrency(
                                              locale: 'en_US',
                                              name: 'USD',
                                            ).format(max(10, cur - 10));
                                      });
                                    },
                                    child: const Text('− \$10'),
                                  ),
                                  ConstrainedBox(
                                    constraints: const BoxConstraints(
                                      minWidth: 72,
                                    ),
                                    child: Text(
                                      shownPrice,
                                      textAlign: TextAlign.center,
                                      style: TextStyle(
                                        fontSize: 16,
                                        fontWeight: FontWeight.w700,
                                        color: theme.colorScheme.onSurface,
                                      ),
                                    ),
                                  ),
                                  OutlinedButton(
                                    style: OutlinedButton.styleFrom(
                                      visualDensity: VisualDensity.compact,
                                    ),
                                    onPressed: () {
                                      setState(() {
                                        final cur =
                                            NumberFormat.simpleCurrency(
                                              locale: 'en_US',
                                              name: 'USD',
                                            ).tryParse(shownPrice) ??
                                            50;
                                        draftPrice =
                                            NumberFormat.simpleCurrency(
                                              locale: 'en_US',
                                              name: 'USD',
                                            ).format(cur + 10);
                                      });
                                    },
                                    child: const Text('+ \$10'),
                                  ),
                                ],
                              ),
                            ],
                          ),
                          Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            spacing: 8,
                            children: [
                              Text(
                                'Stock status',
                                style: TextStyle(
                                  fontSize: 14,
                                  fontWeight: FontWeight.w600,
                                  color: theme.colorScheme.onSurface,
                                ),
                              ),
                              SegmentedButton<String>(
                                segments: const [
                                  ButtonSegment(
                                    value: 'In Stock',
                                    label: Text('In Stock'),
                                  ),
                                  ButtonSegment(
                                    value: 'Low Stock',
                                    label: Text('Low Stock'),
                                  ),
                                ],
                                selected: {shownStatus},
                                onSelectionChanged: (selection) => setState(
                                  () => draftStatus = selection.first,
                                ),
                              ),
                            ],
                          ),
                          Row(
                            mainAxisAlignment: MainAxisAlignment.spaceBetween,
                            spacing: 12,
                            children: [
                              Expanded(
                                child: Column(
                                  crossAxisAlignment: CrossAxisAlignment.start,
                                  spacing: 2,
                                  children: [
                                    Text(
                                      'Simulate server error (404)',
                                      style: TextStyle(
                                        fontSize: 14,
                                        fontWeight: FontWeight.w600,
                                        color: theme.colorScheme.onSurface,
                                      ),
                                    ),
                                    Text(
                                      'Save to an endpoint that does not exist, so the change is rolled back.',
                                      style: TextStyle(
                                        fontSize: 12,
                                        color:
                                            theme.colorScheme.onSurfaceVariant,
                                      ),
                                    ),
                                  ],
                                ),
                              ),
                              Semantics(
                                label: 'Simulate server error',
                                child: Switch(
                                  value: simulateError,
                                  onChanged: (val) =>
                                      setState(() => simulateError = val),
                                ),
                              ),
                            ],
                          ),
                          Row(
                            mainAxisAlignment: MainAxisAlignment.end,
                            spacing: 8,
                            children: [
                              TextButton(
                                onPressed: hasDraft
                                    ? () {
                                        setState(() {
                                          draftPrice = '';
                                          draftStatus = '';
                                          saveState = 'idle';
                                          saveMessage = 'Changes discarded.';
                                        });
                                      }
                                    : null,
                                child: const Text('Discard'),
                              ),
                              if (simulateError)
                                ElevatedButton(
                                  onPressed: hasDraft
                                      ? () async {
                                          final previous = product;
                                          setState(() {
                                            product = {
                                              ...product,
                                              'price': shownPrice,
                                              'status': shownStatus,
                                            };
                                            draftPrice = '';
                                            draftStatus = '';
                                            saveState = 'pending';
                                            saveMessage = 'Saving… Lesson 15 already shows the new values.';
                                          });
                                          try {
                                            await http.post(
                                              Uri.parse(
                                                '/api/products/mutate_nonexistent_endpoint_404',
                                              ),
                                            );
                                            setState(() {
                                              saveState = 'saved';
                                              saveMessage =
                                                  '✓ Saved on every screen.';
                                            });
                                          } catch (e) {
                                            setState(() {
                                              product = previous;
                                              saveState = 'failed';
                                              saveMessage =
                                                  '✕ $e. The change was rolled back on every screen.';
                                            });
                                          }
                                        }
                                      : null,
                                  child: const Text('Save changes'),
                                )
                              else
                                ElevatedButton(
                                  onPressed: hasDraft
                                      ? () async {
                                          final previous = product;
                                          setState(() {
                                            product = {
                                              ...product,
                                              'price': shownPrice,
                                              'status': shownStatus,
                                            };
                                            draftPrice = '';
                                            draftStatus = '';
                                            saveState = 'pending';
                                            saveMessage = 'Saving… Lesson 15 already shows the new values.';
                                          });
                                          try {
                                            await http.post(
                                              Uri.parse(
                                                '/resources/mutation_ack.json',
                                              ),
                                            );
                                            setState(() {
                                              saveState = 'saved';
                                              saveMessage =
                                                  '✓ Saved on every screen.';
                                            });
                                          } catch (e) {
                                            setState(() {
                                              product = previous;
                                              saveState = 'failed';
                                              saveMessage =
                                                  '✕ $e. The change was rolled back on every screen.';
                                            });
                                          }
                                        }
                                      : null,
                                  child: const Text('Save changes'),
                                ),
                            ],
                          ),
                          Container(
                            padding: const EdgeInsets.symmetric(
                              horizontal: 14,
                              vertical: 10,
                            ),
                            decoration: BoxDecoration(
                              color: saveState == 'saved'
                                  ? const Color(0xFFECFDF5)
                                  : saveState == 'failed'
                                  ? const Color(0xFFFEF2F2)
                                  : theme.colorScheme.surfaceContainer,
                              borderRadius: kSubtleBorderRadius,
                              border: Border.all(
                                color: saveState == 'saved'
                                    ? const Color(0xFF059669)
                                    : saveState == 'failed'
                                    ? const Color(0xFFDC2626)
                                    : theme.colorScheme.outlineVariant,
                              ),
                            ),
                            child: Row(
                              children: [
                                Text(
                                  saveMessage,
                                  style: TextStyle(
                                    fontSize: 14,
                                    fontWeight: FontWeight.w600,
                                    color: saveState == 'saved'
                                        ? const Color(0xFF047857)
                                        : saveState == 'failed'
                                        ? const Color(0xFFB91C1C)
                                        : theme.colorScheme.onSurface,
                                  ),
                                ),
                              ],
                            ),
                          ),
                        ],
                      ),
                    ),
                    TutorialCard(
                      backgroundColor: theme.colorScheme.surfaceContainerLow,
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 10,
                        children: [
                          Text(
                            'See it on Lesson 15',
                            style: theme.textTheme.titleSmall?.copyWith(
                              fontSize: 16,
                              fontWeight: FontWeight.w700,
                              color: theme.colorScheme.onSurface,
                            ),
                          ),
                          Text(
                            'The catalog there reads the same entities, so saved prices and Low Stock badges are already live without a network fetch. This demo is served from static files: Reload from server on Lesson 15 fetches the original catalog again, where a real backend would return the saved values.',
                            style: TextStyle(
                              fontSize: 14,
                              color: theme.colorScheme.onSurfaceVariant,
                              height: 1.5,
                            ),
                          ),
                          Row(
                            children: [
                              OutlinedButton(
                                onPressed: () => router.pushNamed(
                                  '15_async_resources',
                                  arguments: const NavigationOptions(
                                    prefetch: PrefetchMode.hover,
                                    transition: PageTransition.slideRight,
                                  ),
                                ),
                                child: const Text('Open Lesson 15 →'),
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
