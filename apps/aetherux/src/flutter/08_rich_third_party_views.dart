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
import 'package:aether_flutter/media.dart';
import 'package:aether_flutter/native_map_view.dart';
import 'package:flutter/material.dart';
import 'package:webview_flutter/webview_flutter.dart';

import 'global.dart';
import 'tutorial_header.dart';

@Screen(
  title: 'Lesson 8: Media, graphics and embedded content',
  description: 'Embed images, video, audio, sandboxed HTML/iframes, maps, and canvas across Web, Android, and iOS in Aether.',
)
class RichThirdPartyViewsScreen extends StatelessWidget {
  const RichThirdPartyViewsScreen({super.key});

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);

    return Scaffold(
      backgroundColor: theme.colorScheme.surfaceContainerLow,
      body: Column(
        children: [
          const TutorialHeader(
            prevPath: '07_vector_canvas',
            nextPath: '09_todomvc',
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
                            'Lesson 8: Media, graphics and embedded content',
                            style: theme.textTheme.headlineSmall,
                          ),
                          Text(
                            'Learn how to embed rich media primitives (images, video, audio), sandboxed HTML/iframes, and platform-native viewports (maps and canvas) across Android, iOS, and Web.',
                            style: theme.textTheme.bodyMedium,
                          ),
                        ],
                      ),
                    ),
                    Text(
                      'Media and embedded primitives',
                      style: theme.textTheme.titleLarge,
                    ),
                    TutorialCard(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 8,
                        children: [
                          Text(
                            'Responsive image (<img> / <Image>)',
                            style: theme.textTheme.titleSmall,
                          ),
                          Text(
                            'Images support srcset density variants, aspect-ratio constraints, lazy loading, and accessible alt text.',
                            style: TextStyle(
                              fontSize: 12,
                              color: theme.colorScheme.onSurfaceVariant,
                              height: 1.5,
                            ),
                          ),
                          Container(
                            height: 140,
                            decoration: BoxDecoration(
                              borderRadius: kSubtleBorderRadius,
                              border: Border.all(
                                color: theme.colorScheme.outlineVariant,
                              ),
                            ),
                            child: Image.network(
                              'https://images.unsplash.com/photo-1579546929518-9e396f3cc809?w=600&auto=format&fit=crop',
                              width: double.infinity,
                              height: double.infinity,
                              fit: BoxFit.cover,
                              semanticLabel: 'Abstract colorful gradient',
                            ),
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
                            'Native video player (<video> / <Video>)',
                            style: theme.textTheme.titleSmall,
                          ),
                          Text(
                            'Standard video playback rendered natively via HTML5 <video> on Web, VideoView on Android, and AVPlayer on iOS.',
                            style: TextStyle(
                              fontSize: 12,
                              color: theme.colorScheme.onSurfaceVariant,
                              height: 1.5,
                            ),
                          ),
                          Container(
                            height: 160,
                            decoration: BoxDecoration(
                              color: const Color(0xFF000000),
                              borderRadius: kSubtleBorderRadius,
                            ),
                            child: const SizedBox(
                              width: double.infinity,
                              height: double.infinity,
                              child: VideoView(
                                url: 'https://vjs.zencdn.net/v/oceans.mp4',
                                posterUrl:
                                    'https://vjs.zencdn.net/v/oceans.png',
                                showControls: true,
                                playsInline: true,
                              ),
                            ),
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
                            'Native audio player (<audio> / <Audio>)',
                            style: theme.textTheme.titleSmall,
                          ),
                          Text(
                            'Lightweight audio streaming with native playback controls, progress slider, and duration formatting.',
                            style: TextStyle(
                              fontSize: 12,
                              color: theme.colorScheme.onSurfaceVariant,
                              height: 1.5,
                            ),
                          ),
                          const SizedBox(
                            width: double.infinity,
                            child: AudioView(
                              url: 'https://www.soundhelix.com/examples/mp3/SoundHelix-Song-1.mp3',
                              showControls: true,
                              preload: AudioPreload.metadata,
                            ),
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
                            'Sandboxed HTML view (<iframe> / <HTML>)',
                            style: theme.textTheme.titleSmall,
                          ),
                          Text(
                            'Embed sandboxed HTML or iframe containers to render rich web pages and interactive third-party embeds safely.',
                            style: TextStyle(
                              fontSize: 12,
                              color: theme.colorScheme.onSurfaceVariant,
                              height: 1.5,
                            ),
                          ),
                          Container(
                            height: 120,
                            decoration: BoxDecoration(
                              borderRadius: kSubtleBorderRadius,
                              border: Border.all(
                                color: theme.colorScheme.outlineVariant,
                              ),
                            ),
                            child: SizedBox(
                              width: double.infinity,
                              height: double.infinity,
                              child: WebViewWidget(
                                controller: WebViewController()
                                  ..loadHtmlString(
                                    "<div style='padding:16px;background:#1e293b;color:#38bdf8;font-family:sans-serif;height:100%;box-sizing:border-box;'><h3>Hello from Sandboxed iframe!</h3><p style='color:#94a3b8;font-size:11px;'>This is a sandboxed web view loading plain HTML strings.</p></div>",
                                  ),
                              ),
                            ),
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
                            'Native map viewport (<NativeMapView>)',
                            style: theme.textTheme.titleSmall,
                          ),
                          Text(
                            'Native clients register custom viewports to embed native widgets with robust fallback handling.',
                            style: TextStyle(
                              fontSize: 12,
                              color: theme.colorScheme.onSurfaceVariant,
                              height: 1.5,
                            ),
                          ),
                          ClipRRect(
                            borderRadius: kSubtleBorderRadius,
                            child: SizedBox(
                              width: double.infinity,
                              height: 180,
                              child: NativeMapView(
                                latitude: 37.4220,
                                longitude: -122.0841,
                                zoom: 14,
                                fallback: Container(
                                  height: double.infinity,
                                  padding: const EdgeInsets.all(24),
                                  alignment: Alignment.center,
                                  decoration: BoxDecoration(
                                    color: const Color(0xFFFCA5A5),
                                    borderRadius: kSubtleBorderRadius,
                                  ),
                                  child: Text(
                                    "Platform-native map isn't supported in this client version.",
                                    style: theme.textTheme.labelSmall?.copyWith(
                                      fontWeight: FontWeight.w700,
                                      color: const Color(0xFF991B1B),
                                    ),
                                  ),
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
