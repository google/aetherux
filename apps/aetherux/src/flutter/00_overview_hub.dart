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
import 'package:flutter_svg/flutter_svg.dart';

import 'global.dart';

class LessonEntry {
  final String id;
  final String route;
  final String title;
  final String summary;
  final Color tint;

  const LessonEntry({
    required this.id,
    required this.route,
    required this.title,
    required this.summary,
    required this.tint,
  });
}

@Screen(
  title: 'Aether Tutorial',
  description:
      'Cross-platform Server-Driven UI engine with native performance.',
)
class OverviewHub extends StatelessWidget {
  const OverviewHub({super.key});

  static const List<LessonEntry> _lessons = [
    LessonEntry(
      id: '01',
      route: '01_layout_fundamentals',
      title: '1. Layout and primitives',
      summary: 'Learn how to use foundational layout primitives: Box, Stack, custom spacing, typography, and static assets.',
      tint: Color.fromRGBO(99, 102, 241, 0.14),
    ),
    LessonEntry(
      id: '02',
      route: '02_interactive_states',
      title: '2. State and user inputs',
      summary:
          'Accept text input and trigger state updates using action bindings.',
      tint: Color.fromRGBO(59, 130, 246, 0.14),
    ),
    LessonEntry(
      id: '03',
      route: '03_design_tokens_theming',
      title: '3. Design tokens and theming',
      summary: 'Support light and dark themes using semantic design tokens and accessibility labels.',
      tint: Color.fromRGBO(6, 182, 212, 0.14),
    ),
    LessonEntry(
      id: '04',
      route: '04_navigation_routing',
      title: '4. Multi-screen navigation',
      summary: 'Embed routing tables with URL-synced client-side navigation transitions.',
      tint: Color.fromRGBO(16, 185, 129, 0.14),
    ),
    LessonEntry(
      id: '05',
      route: '05_scroll_repeating_feeds',
      title: '5. Repeated feeds and lists',
      summary: 'Render dynamic scrollable lists from structured array data.',
      tint: Color.fromRGBO(245, 158, 11, 0.14),
    ),
    LessonEntry(
      id: '06',
      route: '06_gestures_animations',
      title: '6. Gestures and animations',
      summary: 'Handle drag gestures and configure spring or ease animations.',
      tint: Color.fromRGBO(249, 115, 22, 0.14),
    ),
    LessonEntry(
      id: '07',
      route: '07_vector_canvas',
      title: '7. 2D and 3D graphics',
      summary: 'Draw lines, cubic curves, rectangles, and custom fills with graphics commands.',
      tint: Color.fromRGBO(244, 63, 94, 0.14),
    ),
    LessonEntry(
      id: '08',
      route: '08_rich_third_party_views',
      title: '8. Web sandboxes and native views',
      summary: 'Embed Google Maps, video player viewports, and custom sandboxed HTML blocks.',
      tint: Color.fromRGBO(168, 85, 247, 0.14),
    ),
    LessonEntry(
      id: '09',
      route: '09_todomvc',
      title: '9. Complete application: TodoMVC',
      summary: 'Explore a stateful task list tracking additions, completions, filtering, and removals.',
      tint: Color.fromRGBO(99, 102, 241, 0.14),
    ),
    LessonEntry(
      id: '10',
      route: '10_device_integrations',
      title: '10. Native device and OS integrations',
      summary: 'Test hardware and system integrations across mobile, desktop, and web platforms.',
      tint: Color.fromRGBO(59, 130, 246, 0.14),
    ),
    LessonEntry(
      id: '11',
      route: '11_inpage_navigation',
      title: '11. In-page navigation and smooth scrolling',
      summary: 'Implement smooth scrolling anchors and compile responsive navigation links into native web anchor tags and mobile viewports.',
      tint: Color.fromRGBO(6, 182, 212, 0.14),
    ),
    LessonEntry(
      id: '12',
      route: '12_streaming_ssr',
      title: '12. Streaming server-side rendering (SSR) and Suspense',
      summary: 'Deliver initial shells in the first HTTP chunk while streaming complex subtrees asynchronously.',
      tint: Color.fromRGBO(16, 185, 129, 0.14),
    ),
    LessonEntry(
      id: '13',
      route: '13_component_gallery',
      title: '13. Standard components gallery',
      summary: 'Explore Aether\'s suite of multiplatform standard components: Switch, Checkbox, RadioGroup, Picker, SegmentedControl, Slider, Pickers, Dialog, and Drawer.',
      tint: Color.fromRGBO(245, 158, 11, 0.14),
    ),
    LessonEntry(
      id: '14',
      route: '14_offline',
      title: '14. Offline resilience and persistence',
      summary: 'Pre-cache layout manifests in IndexedDB during idle time for fast offline navigation and persistence.',
      tint: Color.fromRGBO(249, 115, 22, 0.14),
    ),
    LessonEntry(
      id: '15',
      route: '15_async_resources',
      title: '15. Async resources and state deltas',
      summary: 'Fetch remote feeds declaratively with useQuery and dispatch atomic state mutations (append, update, remove).',
      tint: Color.fromRGBO(244, 63, 94, 0.14),
    ),
    LessonEntry(
      id: '16',
      route: '16_entities',
      title: '16. Normalized entities and cross-screen sync',
      summary: 'Zero-copy normalized entity store with direct memory slab mapping, cross-screen reactive sync, and real-network optimistic rollbacks.',
      tint: Color.fromRGBO(168, 85, 247, 0.14),
    ),
    LessonEntry(
      id: '17',
      route: '17_i18n',
      title: '17. Internationalization',
      summary: 'Translated messages, plural and ordinal rules, locale-aware number and date formatting, right-to-left layout, and localized validation messages.',
      tint: Color.fromRGBO(99, 102, 241, 0.14),
    ),
  ];

  @override
  Widget build(BuildContext context) {
    final router = Navigator.of(context);
    final theme = Theme.of(context);

    return Scaffold(
      backgroundColor: theme.colorScheme.surfaceContainerLow,
      body: Column(
        children: [
          Container(
            width: double.infinity,
            padding: kScreenPadding,
            decoration: BoxDecoration(
              color: theme.colorScheme.surface,
              border: Border(
                bottom: BorderSide(color: theme.colorScheme.outlineVariant),
              ),
            ),
            child: TutorialColumn(
              padding: EdgeInsets.zero,
              child: Row(
                spacing: 8,
                children: [
                  GestureDetector(
                    onTap: () => router.pushNamed('/flutter/index'),
                    child: Row(
                      mainAxisSize: MainAxisSize.min,
                      spacing: 8,
                      children: [
                        SvgPicture.asset(
                          theme.brightness == Brightness.dark
                              ? '/images/aetherux_logo_white.svg'
                              : '/images/aetherux_logo_black.svg',
                          width: 132,
                          height: 22,
                          semanticsLabel: 'AetherUX',
                        ),
                      ],
                    ),
                  ),
                  Padding(
                    padding: const EdgeInsets.only(left: 12),
                    child: Text(
                      'Tutorial overview',
                      style: TextStyle(
                        fontSize: 14,
                        fontWeight: FontWeight.w600,
                        color: theme.colorScheme.onSurfaceVariant,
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
                  spacing: 16,
                  children: [
                    TutorialCard(
                      padding: const EdgeInsets.all(20),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 8,
                        children: [
                          Text(
                            'Aether Tutorial',
                            style: theme.textTheme.headlineSmall,
                          ),
                          Text(
                            'This interactive workspace provides a progressive tutorial suite. Select any card below to load the source code into your editor and preview the layout in the simulators.',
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
                      'Onboarding curriculum',
                      style: theme.textTheme.titleLarge,
                    ),
                    Column(
                      spacing: 12,
                      children: [
                        for (final lesson in _lessons)
                          GestureDetector(
                            key: ValueKey(lesson.id),
                            onTap: () => router.pushNamed(lesson.route),
                            child: Container(
                              width: double.infinity,
                              padding: kScreenPadding,
                              decoration: BoxDecoration(
                                color: lesson.tint,
                                borderRadius: kCardBorderRadius,
                                border: Border.all(
                                  color: theme.colorScheme.outlineVariant,
                                ),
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
                              child: Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                spacing: 6,
                                children: [
                                  Text(lesson.title, style: kCardTitleStyle),
                                  Text(
                                    lesson.summary,
                                    style: TextStyle(
                                      fontSize: 12,
                                      color: theme.colorScheme.onSurfaceVariant,
                                      height: 1.5,
                                    ),
                                  ),
                                ],
                              ),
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
