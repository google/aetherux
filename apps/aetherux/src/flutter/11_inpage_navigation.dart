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
  title: 'Lesson 11: In-page navigation and smooth scrolling',
  description: 'Anchor links, smooth programmatic scrolling, sticky headers, and viewport spy in Aether.',
)
class InPageNavigationScreen extends StatefulWidget {
  const InPageNavigationScreen({super.key});

  @override
  State<InPageNavigationScreen> createState() => _InPageNavigationScreenState();
}

class _InPageNavigationScreenState extends State<InPageNavigationScreen> {
  final introKey = GlobalKey();
  final featuresKey = GlobalKey();
  final faqKey = GlobalKey();

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);

    return Scaffold(
      backgroundColor: theme.colorScheme.surfaceContainerLow,
      body: Column(
        children: [
          const TutorialHeader(
            prevPath: '10_device_integrations',
            nextPath: '12_streaming_ssr',
          ),
          Container(
            width: double.infinity,
            padding: const EdgeInsets.all(12),
            decoration: BoxDecoration(
              color: theme.colorScheme.surface,
              border: Border(
                bottom: BorderSide(color: theme.colorScheme.outlineVariant),
              ),
            ),
            child: TutorialColumn(
              padding: EdgeInsets.zero,
              child: Wrap(
                spacing: 12,
                crossAxisAlignment: WrapCrossAlignment.center,
                children: [
                  Text(
                    'Chapters:',
                    style: theme.textTheme.bodyMedium?.copyWith(
                      fontWeight: FontWeight.w700,
                      color: theme.colorScheme.onSurface,
                    ),
                  ),
                  TextButton(
                    style: TextButton.styleFrom(
                      padding: const EdgeInsets.symmetric(
                        horizontal: 13,
                        vertical: 7,
                      ),
                      foregroundColor: theme.colorScheme.onSurfaceVariant,
                      shape: const StadiumBorder(),
                    ),
                    onPressed: () => Scrollable.ensureVisible(
                      introKey.currentContext!,
                      duration: const Duration(milliseconds: 300),
                      curve: Curves.easeInOut,
                    ),
                    child: const Text(
                      'Introduction',
                      style: TextStyle(
                        fontSize: 12,
                        fontWeight: FontWeight.w500,
                        height: 1,
                      ),
                    ),
                  ),
                  TextButton(
                    style: TextButton.styleFrom(
                      padding: const EdgeInsets.symmetric(
                        horizontal: 13,
                        vertical: 7,
                      ),
                      foregroundColor: theme.colorScheme.onSurfaceVariant,
                      shape: const StadiumBorder(),
                    ),
                    onPressed: () => Scrollable.ensureVisible(
                      featuresKey.currentContext!,
                      duration: const Duration(milliseconds: 300),
                      curve: Curves.easeInOut,
                    ),
                    child: const Text(
                      'Features',
                      style: TextStyle(
                        fontSize: 12,
                        fontWeight: FontWeight.w500,
                        height: 1,
                      ),
                    ),
                  ),
                  TextButton(
                    style: TextButton.styleFrom(
                      padding: const EdgeInsets.symmetric(
                        horizontal: 13,
                        vertical: 7,
                      ),
                      foregroundColor: theme.colorScheme.onSurfaceVariant,
                      shape: const StadiumBorder(),
                    ),
                    onPressed: () => Scrollable.ensureVisible(
                      faqKey.currentContext!,
                      duration: const Duration(milliseconds: 300),
                      curve: Curves.easeInOut,
                    ),
                    child: const Text(
                      'FAQ',
                      style: TextStyle(
                        fontSize: 12,
                        fontWeight: FontWeight.w500,
                        height: 1,
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
          Expanded(
            child: SingleChildScrollView(
              child: TutorialColumn(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  spacing: 24,
                  children: [
                    TutorialCard(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 8,
                        children: [
                          Text(
                            'Lesson 11: In-page navigation and smooth scrolling',
                            style: theme.textTheme.headlineSmall,
                          ),
                          Text(
                            'Implement smooth scrolling anchors and compile responsive navigation links into native web anchors and mobile viewports.',
                            style: theme.textTheme.bodyMedium,
                          ),
                        ],
                      ),
                    ),
                    Container(
                      key: introKey,
                      padding: const EdgeInsets.only(bottom: 60),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 8,
                        children: [
                          Text(
                            'Introduction and overview',
                            style: theme.textTheme.titleLarge,
                          ),
                          Text(
                            'In-page anchor navigation enables smooth movement across large documents and multi-step workflows. AetherUX lets you define declarative scroll anchors and in-page navigation without writing custom view controllers or manual scroll listeners.\n\nSelect any chapter button in the sticky header bar above to jump directly to target sections. Across Web, Android, and iOS, the Aether runtime automatically calculates container dimensions, accounts for sticky header offsets, and animates the viewport smoothly using native animation curves.',
                            style: theme.textTheme.bodyMedium?.copyWith(
                              color: theme.colorScheme.onSurfaceVariant,
                            ),
                          ),
                        ],
                      ),
                    ),
                    Container(
                      key: featuresKey,
                      padding: const EdgeInsets.only(top: 16, bottom: 60),
                      decoration: BoxDecoration(
                        border: Border(
                          top: BorderSide(
                            color: theme.colorScheme.outlineVariant,
                          ),
                        ),
                      ),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 8,
                        children: [
                          Text(
                            'Web SDK implementation details',
                            style: theme.textTheme.titleLarge,
                          ),
                          Text(
                            'AetherUX compiles declarative layout trees into binary payloads and client-side JavaScript bundles. When compiling in-page anchor actions on the Web:\n\n1. Semantic HTML compilation: Section headings automatically map to semantic tags (h1–h6), while navigational buttons compile to accessible anchor elements (a).\n\n2. Isolated container scrolling: Instead of triggering full-window document jumps, the Web SDK runtime inspects the DOM tree to locate the nearest scrollable ScrollView container (overflow-y: auto).\n\n3. Exact delta calculations: The runtime computes relative offset coordinates (targetScrollTop = scrollTop + (elTop - containerTop)) and executes smooth scrolling without shifting outer application shells or iframe viewports.',
                            style: theme.textTheme.bodyMedium?.copyWith(
                              color: theme.colorScheme.onSurfaceVariant,
                            ),
                          ),
                        ],
                      ),
                    ),
                    Container(
                      key: faqKey,
                      padding: const EdgeInsets.only(top: 16, bottom: 120),
                      decoration: BoxDecoration(
                        border: Border(
                          top: BorderSide(
                            color: theme.colorScheme.outlineVariant,
                          ),
                        ),
                      ),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 8,
                        children: [
                          Text(
                            'Frequently asked questions',
                            style: theme.textTheme.titleLarge,
                          ),
                          Text(
                            'Q: How does in-page navigation maintain cross-platform parity?\nAetherUX achieves identical behavior across Web, Android, iOS, and Windows. While Web uses DOM-isolated scrollIntoView and scrollTo APIs, Android Compose leverages ScrollState.animateScrollToItem(), and iOS SwiftUI uses ScrollViewReader.scrollTo(). All platforms respect your declarative anchor IDs cleanly.\n\nQ: Can in-page anchor actions be combined with state updates?\nYes! In-page anchor actions can be chained alongside state mutations, dynamic analytics event logging, or programmatic focus requests within a single declarative event handler.\n\nQ: What happens if a target anchor ID is missing or conditionally rendered?\nThe Aether runtime performs safe target resolution. If a target ID is temporarily hidden or not yet mounted in the active view hierarchy, the navigation request degrades gracefully without throwing runtime errors or disrupting the user experience.',
                            style: theme.textTheme.bodyMedium?.copyWith(
                              color: theme.colorScheme.onSurfaceVariant,
                            ),
                          ),
                          Container(
                            margin: const EdgeInsets.only(top: 16),
                            child: TextButton(
                              onPressed: () => Scrollable.ensureVisible(
                                introKey.currentContext!,
                                duration: const Duration(milliseconds: 300),
                                curve: Curves.easeInOut,
                              ),
                              child: Text(
                                'Scroll to top',
                                style: theme.textTheme.labelSmall?.copyWith(
                                  fontWeight: FontWeight.w700,
                                  color: theme.colorScheme.primary,
                                ),
                              ),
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
