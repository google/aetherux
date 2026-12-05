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
import 'package:flutter/services.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:mobile_scanner/mobile_scanner.dart';

import 'global.dart';

@Screen(
  title: 'AetherUX',
  description: 'Native UI. Built for Agents. Explore interactive lessons covering layout fundamentals, reactive states, design tokens, gestures, and native integrations.',
)
class AetherUXHomeScreen extends StatefulWidget {
  const AetherUXHomeScreen({super.key});

  @override
  State<AetherUXHomeScreen> createState() => _AetherUXHomeScreenState();
}

class _AetherUXHomeScreenState extends State<AetherUXHomeScreen> {
  final targetUrl = TextEditingController();
  String errorMessage = '';
  bool showCameraFallback = false;

  @Persisted()
  List<Map<String, dynamic>> recentApps = const [];

  /// Puts [url] first in the persisted recent list, shown as `host/path` for
  /// an http(s) URL.
  void _recordRecentApp(String url) {
    final name = url.startsWith('http://') || url.startsWith('https://')
        ? url
              .replaceAll(RegExp(r'^https?:[/][/]'), '')
              .replaceAll(RegExp(r'[?#].*$'), '')
              .replaceAll(RegExp(r'[/]$'), '')
        : url;
    setState(() {
      recentApps = [
        {
          'url': url,
          'name': name,
          'timestamp': DateTime.now().millisecondsSinceEpoch,
        },
        ...recentApps.where((app) => app['url'] != url),
      ].take(4).toList();
    });
  }

  void _launchUrl() {
    final clean = targetUrl.text.trim();
    if (clean.isNotEmpty) {
      HapticFeedback.lightImpact();
      setState(() => errorMessage = '');
      targetUrl.clear();
      _recordRecentApp(clean);
      Navigator.of(context).pushNamed(clean);
    } else {
      HapticFeedback.vibrate();
      setState(() => errorMessage = 'Please enter a valid layout or app URL.');
    }
  }

  void _openScanned(String code) {
    final clean = code.trim();
    if (clean.isEmpty) return;
    HapticFeedback.mediumImpact();
    _recordRecentApp(clean);
    Navigator.of(context).pushNamed(clean);
  }

  /// Switches the home page to another dialect's version.
  void _switchDialect(String value) {
    if (value != 'flutter') {
      final route = value == 'jsx' ? '/index' : '/$value/index';
      Navigator.of(context).pushReplacementNamed(route);
    }
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final muted = theme.colorScheme.onSurfaceVariant;
    return Scaffold(
      body: SingleChildScrollView(
        child: Center(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 640),
            child: Padding(
              padding: const EdgeInsets.all(24),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                spacing: 20,
                children: [
                  // Brand
                  Padding(
                    padding: const EdgeInsets.only(top: 16),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.center,
                      spacing: 20,
                      children: [
                        SvgPicture.asset(
                          theme.brightness == Brightness.dark
                              ? '/images/aetherux_logo_white.svg'
                              : '/images/aetherux_logo_black.svg',
                          width: 180,
                          height: 30,
                          semanticsLabel: 'AetherUX',
                        ),
                        Text(
                          'Native UI. Built for Agents.',
                          textAlign: TextAlign.center,
                          style: TextStyle(
                            fontSize: 14,
                            fontWeight: FontWeight.w500,
                            letterSpacing: 0.2,
                            color: muted,
                          ),
                        ),
                      ],
                    ),
                  ),

                  if (errorMessage.isNotEmpty)
                    Container(
                      padding: const EdgeInsets.all(12),
                      decoration: BoxDecoration(
                        color: theme.colorScheme.errorContainer,
                        borderRadius: kSubtleBorderRadius,
                      ),
                      child: Text(
                        errorMessage,
                        style: TextStyle(
                          fontSize: 12,
                          color: theme.colorScheme.onErrorContainer,
                        ),
                      ),
                    ),

                  // 1. Interactive tutorial, in the dialect this page is written in.
                  TutorialCard(
                    padding: const EdgeInsets.all(20),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      spacing: 12,
                      children: [
                        Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          spacing: 4,
                          children: [
                            const Text(
                              'Interactive tutorial',
                              style: kCardTitleStyle,
                            ),
                            Text(
                              'Hands-on interactive lessons covering layouts, reactive state, design tokens, and device APIs across all four authoring frameworks.',
                              style: TextStyle(
                                fontSize: 12,
                                height: 1.5,
                                color: muted,
                              ),
                            ),
                          ],
                        ),
                        SegmentedButton<String>(
                          style: const ButtonStyle(
                            visualDensity: VisualDensity.compact,
                          ),
                          segments: const [
                            ButtonSegment(
                              value: 'compose',
                              label: Text('Compose'),
                            ),
                            ButtonSegment(
                              value: 'swiftui',
                              label: Text('SwiftUI'),
                            ),
                            ButtonSegment(value: 'jsx', label: Text('JSX')),
                            ButtonSegment(
                              value: 'flutter',
                              label: Text('Flutter'),
                            ),
                          ],
                          selected: const {'flutter'},
                          onSelectionChanged: (selection) =>
                              _switchDialect(selection.first),
                        ),
                        FilledButton(
                          onPressed: () => Navigator.pushNamed(
                            context,
                            '/flutter/00_overview_hub',
                          ),
                          child: const Text('Start tutorial ➔'),
                        ),
                      ],
                    ),
                  ),

                  // 2. Documentation
                  TutorialCard(
                    padding: const EdgeInsets.all(20),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      spacing: 12,
                      children: [
                        Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          spacing: 4,
                          children: [
                            const Text(
                              'Documentation and guides',
                              style: kCardTitleStyle,
                            ),
                            Text(
                              'Practical guides for embedding in Android and iOS apps and integrating server-driven UI.',
                              style: TextStyle(
                                fontSize: 12,
                                height: 1.5,
                                color: muted,
                              ),
                            ),
                          ],
                        ),
                        FilledButton.tonal(
                          onPressed: () =>
                              Navigator.pushNamed(context, '/docs'),
                          child: const Text('Explore docs ➔'),
                        ),
                      ],
                    ),
                  ),

                  // 3. QR scan: opens the system scanner (mobile_scanner, in a modal)
                  // and opens the code it reads.
                  InkWell(
                    onTap: () async {
                      final code = await showModalBottomSheet<String>(
                        context: context,
                        isScrollControlled: true,
                        builder: (context) => MobileScanner(
                          controller: MobileScannerController(
                            formats: const [BarcodeFormat.qrCode],
                          ),
                          onDetect: (capture) => Navigator.pop(
                            context,
                            capture.barcodes.first.rawValue,
                          ),
                          errorBuilder: (context, error) {
                            WidgetsBinding.instance.addPostFrameCallback((_) {
                              Navigator.pop(context);
                              HapticFeedback.vibrate();
                              setState(() => showCameraFallback = true);
                            });
                            return const SizedBox.shrink();
                          },
                        ),
                      );
                      if (code == null) return;
                      _openScanned(code);
                    },
                    child: Container(
                      padding: const EdgeInsets.all(16),
                      decoration: BoxDecoration(
                        color: theme.colorScheme.surfaceContainer,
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
                      child: Row(
                        crossAxisAlignment: CrossAxisAlignment.center,
                        spacing: 14,
                        children: [
                          Container(
                            width: 40,
                            height: 40,
                            alignment: Alignment.center,
                            decoration: BoxDecoration(
                              color: theme.colorScheme.surface,
                              borderRadius: kSubtleBorderRadius,
                              border: Border.all(
                                color: theme.colorScheme.outlineVariant,
                              ),
                            ),
                            child: const Text(
                              '📷',
                              style: TextStyle(fontSize: 20),
                            ),
                          ),
                          Expanded(
                            child: Column(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              spacing: 2,
                              children: [
                                const Text(
                                  'Scan QR code',
                                  style: kCardTitleStyle,
                                ),
                                Text.rich(
                                  TextSpan(
                                    text: 'Aether Studio or Terminal: ',
                                    style: TextStyle(
                                      fontSize: 12,
                                      height: 1.5,
                                      color: muted,
                                    ),
                                    children: const [
                                      TextSpan(
                                        text: 'bin/aether dev',
                                        style: TextStyle(
                                          fontFamily: 'monospace',
                                        ),
                                      ),
                                    ],
                                  ),
                                ),
                              ],
                            ),
                          ),
                          Text(
                            '➔',
                            style: TextStyle(
                              fontSize: 14,
                              fontWeight: FontWeight.w600,
                              color: muted,
                            ),
                          ),
                        ],
                      ),
                    ),
                  ),

                  // 4. Manual URL
                  TutorialCard(
                    padding: const EdgeInsets.all(20),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      spacing: 12,
                      children: [
                        const Text(
                          'Load layout or app URL',
                          style: kCardTitleStyle,
                        ),
                        Row(
                          spacing: 8,
                          children: [
                            Expanded(
                              child: TextField(
                                controller: targetUrl,
                                decoration: const InputDecoration(
                                  hintText: 'https://example.com/welcome',
                                  border: OutlineInputBorder(),
                                ),
                                onSubmitted: (_) => _launchUrl(),
                              ),
                            ),
                            FilledButton.tonal(
                              onPressed: () => _launchUrl(),
                              child: const Text('Launch ➔'),
                            ),
                          ],
                        ),
                      ],
                    ),
                  ),

                  // 5. Recent layouts
                  if (recentApps.isNotEmpty)
                    TutorialCard(
                      padding: const EdgeInsets.all(20),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        spacing: 12,
                        children: [
                          Row(
                            mainAxisAlignment: MainAxisAlignment.spaceBetween,
                            crossAxisAlignment: CrossAxisAlignment.center,
                            children: [
                              const Text(
                                'Recent layouts',
                                style: kCardTitleStyle,
                              ),
                              // Forgets every opened app: this list, and on an
                              // Android or iOS developer host the trust and
                              // permission answers given to each origin
                              // (host_functions.md).
                              TextButton(
                                onPressed: () {
                                  setState(() => recentApps = const []);
                                  const MethodChannel(
                                    'aether/host',
                                  ).invokeMethod('aether.devHost.resetOrigins');
                                },
                                child: Text(
                                  'Clear',
                                  style: TextStyle(fontSize: 12, color: muted),
                                ),
                              ),
                            ],
                          ),
                          ...recentApps.map(
                            (app) => Card(
                              child: ListTile(
                                leading: const Text('🌐'),
                                title: Text('${app['name']}'),
                                subtitle: Text(
                                  '${app['url']}',
                                  style: TextStyle(fontSize: 12, color: muted),
                                ),
                                onTap: () => Navigator.pushNamed(
                                  context,
                                  '${app['url']}',
                                ),
                              ),
                            ),
                          ),
                        ],
                      ),
                    ),

                  if (showCameraFallback)
                    Card(
                      color: theme.colorScheme.surfaceContainer,
                      child: Padding(
                        padding: const EdgeInsets.all(24),
                        child: Column(
                          spacing: 14,
                          children: [
                            const Text('📷', style: TextStyle(fontSize: 30)),
                            const Text(
                              'Camera unavailable',
                              style: kCardTitleStyle,
                            ),
                            Text(
                              "No camera was found, permission was denied, or QR detection isn't supported on this browser. Try again or enter a layout URL.",
                              textAlign: TextAlign.center,
                              style: TextStyle(fontSize: 14, color: muted),
                            ),
                            Row(
                              spacing: 10,
                              children: [
                                Expanded(
                                  child: FilledButton(
                                    onPressed: () => setState(
                                      () => showCameraFallback = false,
                                    ),
                                    child: const Text('Enter URL'),
                                  ),
                                ),
                                Expanded(
                                  child: OutlinedButton(
                                    onPressed: () => setState(
                                      () => showCameraFallback = false,
                                    ),
                                    child: const Text('Close'),
                                  ),
                                ),
                              ],
                            ),
                          ],
                        ),
                      ),
                    ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}
