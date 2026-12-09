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
import 'package:haptic_feedback/haptic_feedback.dart';
import 'package:mobile_scanner/mobile_scanner.dart';
import 'package:share_plus/share_plus.dart';

import 'global.dart';
import 'tutorial_header.dart';

@Screen(
  title: 'Lesson 10: Device and OS integrations',
  description: 'Native haptics, biometrics, camera/QR scanning, native sharing, and platform APIs in Aether.',
)
class DeviceIntegrationsDemoScreen extends StatefulWidget {
  const DeviceIntegrationsDemoScreen({super.key});

  @override
  State<DeviceIntegrationsDemoScreen> createState() =>
      _DeviceIntegrationsDemoScreenState();
}

class _DeviceIntegrationsDemoScreenState
    extends State<DeviceIntegrationsDemoScreen> {
  String clipboardStatus = '';
  String dialogResult = 'No action triggered yet.';
  bool showInpageModal = false;
  String targetInputField = '';
  CameraFacing cameraFacing = CameraFacing.back;
  bool showLiveCamera = false;
  String cameraBarcode = '';
  final FocusNode inputRef = FocusNode();

  void handleDialogConfirm() {
    setState(() {
      dialogResult = '✅ Dialog changes confirmed!';
    });
    Haptics.vibrate(HapticsType.success);
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);

    return Scaffold(
      backgroundColor: theme.colorScheme.surfaceContainerLow,
      body: Column(
        key: const ValueKey('root_scope'),
        children: [
          const TutorialHeader(
            prevPath: '09_todomvc',
            nextPath: '11_inpage_navigation',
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
                            'Lesson 10: Device and OS integrations',
                            style: theme.textTheme.headlineSmall,
                          ),
                          Text(
                            'Test hardware and system integrations across Android, iOS, macOS, Windows, and Web using Web Standards, Expo, React Native, or Canonical Aether.',
                            style: theme.textTheme.bodyMedium,
                          ),
                          Text.rich(
                            TextSpan(
                              text: 'Running on platform: ',
                              style: theme.textTheme.bodySmall,
                              children: [
                                TextSpan(
                                  text: theme.platform.name,
                                  style: const TextStyle(
                                    fontWeight: FontWeight.w700,
                                  ),
                                ),
                              ],
                            ),
                          ),
                        ],
                      ),
                    ),
                    TutorialCard(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 12,
                        children: [
                          Text(
                            'Haptic feedback',
                            style: theme.textTheme.titleLarge,
                          ),
                          Text(
                            'Trigger vibrations using Web Standards (navigator.vibrate), Expo (Haptics.*), or Aether (Aether.haptics(...)).',
                            style: theme.textTheme.bodySmall,
                          ),
                          Wrap(
                            spacing: 8,
                            runSpacing: 8,
                            children: [
                              FilledButton.tonal(
                                style: FilledButton.styleFrom(
                                  visualDensity: VisualDensity.compact,
                                ),
                                onPressed: () => HapticFeedback.vibrate(),
                                child: const Text('Vibrate (Web)'),
                              ),
                              FilledButton.tonal(
                                style: FilledButton.styleFrom(
                                  visualDensity: VisualDensity.compact,
                                ),
                                onPressed: () => HapticFeedback.heavyImpact(),
                                child: const Text('Heavy Impact (Expo)'),
                              ),
                              FilledButton.tonal(
                                style: FilledButton.styleFrom(
                                  visualDensity: VisualDensity.compact,
                                ),
                                onPressed: () =>
                                    Haptics.vibrate(HapticsType.success),
                                child: const Text('Success (Expo)'),
                              ),
                              FilledButton.tonal(
                                style: FilledButton.styleFrom(
                                  visualDensity: VisualDensity.compact,
                                ),
                                onPressed: () =>
                                    Haptics.vibrate(HapticsType.error),
                                child: const Text('Error Haptic (Aether)'),
                              ),
                            ],
                          ),
                        ],
                      ),
                    ),
                    TutorialCard(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 12,
                        children: [
                          Text(
                            'Share and clipboard',
                            style: theme.textTheme.titleLarge,
                          ),
                          Text(
                            'Access system clipboard and native sharing via standard navigator, Expo Clipboard, or Aether.',
                            style: theme.textTheme.bodySmall,
                          ),
                          Wrap(
                            spacing: 8,
                            runSpacing: 8,
                            children: [
                              FilledButton.tonal(
                                style: FilledButton.styleFrom(
                                  visualDensity: VisualDensity.compact,
                                ),
                                onPressed: () => Share.share(
                                  'https://aetherux.dev',
                                  subject: 'Aether UX Web',
                                ),
                                child: const Text('Share Link'),
                              ),
                              FilledButton.tonal(
                                style: FilledButton.styleFrom(
                                  visualDensity: VisualDensity.compact,
                                ),
                                onPressed: () {
                                  Clipboard.setData(
                                    const ClipboardData(
                                      text: 'Aether Web Standard Code',
                                    ),
                                  );
                                  Haptics.vibrate(HapticsType.success);
                                  setState(() {
                                    clipboardStatus = '✅ Copied "Aether Web Standard Code" to clipboard!';
                                  });
                                  Future.delayed(
                                    const Duration(milliseconds: 2000),
                                    () {
                                      setState(() => clipboardStatus = '');
                                    },
                                  );
                                },
                                child: const Text('Copy Text (Web)'),
                              ),
                              FilledButton.tonal(
                                style: FilledButton.styleFrom(
                                  visualDensity: VisualDensity.compact,
                                ),
                                onPressed: () {
                                  Clipboard.setData(
                                    const ClipboardData(
                                      text: 'Expo Clipboard Text',
                                    ),
                                  );
                                  HapticFeedback.selectionClick();
                                  setState(() {
                                    clipboardStatus = '✅ Copied "Expo Clipboard Text" to clipboard!';
                                  });
                                  Future.delayed(
                                    const Duration(milliseconds: 2000),
                                    () {
                                      setState(() => clipboardStatus = '');
                                    },
                                  );
                                },
                                child: const Text('Copy Text (Expo)'),
                              ),
                            ],
                          ),
                          if (clipboardStatus.isNotEmpty)
                            Text(
                              clipboardStatus,
                              style: theme.textTheme.labelSmall?.copyWith(
                                color: theme.colorScheme.primary,
                              ),
                            ),
                        ],
                      ),
                    ),
                    TutorialCard(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 12,
                        children: [
                          Text(
                            'Programmatic field focus',
                            style: theme.textTheme.titleLarge,
                          ),
                          Row(
                            spacing: 8,
                            crossAxisAlignment: CrossAxisAlignment.center,
                            children: [
                              Expanded(
                                child: TextField(
                                  key: const ValueKey('target_input_field'),
                                  focusNode: inputRef,
                                  decoration: const InputDecoration(
                                    hintText: 'Type anything here',
                                  ),
                                  onChanged: (val) =>
                                      setState(() => targetInputField = val),
                                ),
                              ),
                              FilledButton.tonal(
                                style: FilledButton.styleFrom(
                                  visualDensity: VisualDensity.compact,
                                ),
                                onPressed: () => inputRef.requestFocus(),
                                child: const Text('Focus input'),
                              ),
                            ],
                          ),
                        ],
                      ),
                    ),
                    TutorialCard(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 12,
                        children: [
                          Text(
                            'System modal dialog',
                            style: theme.textTheme.titleLarge,
                          ),
                          Text(
                            dialogResult,
                            style: theme.textTheme.bodyMedium?.copyWith(
                              color: theme.colorScheme.primary,
                            ),
                          ),
                          Wrap(
                            spacing: 8,
                            runSpacing: 8,
                            children: [
                              FilledButton.tonal(
                                style: FilledButton.styleFrom(
                                  visualDensity: VisualDensity.compact,
                                ),
                                onPressed: () => showDialog(
                                  context: context,
                                  builder: (context) => AlertDialog(
                                    title: const Text('Unsaved Changes'),
                                    content: const Text(
                                      'Do you want to save your progress?',
                                    ),
                                    actions: [
                                      TextButton(
                                        onPressed: handleDialogConfirm,
                                        child: const Text('Confirm'),
                                      ),
                                      TextButton(
                                        onPressed: () =>
                                            Navigator.of(context).pop(),
                                        child: const Text('Cancel'),
                                      ),
                                    ],
                                  ),
                                ),
                                child: const Text('Confirm Dialog (Aether)'),
                              ),
                              FilledButton.tonal(
                                style: FilledButton.styleFrom(
                                  visualDensity: VisualDensity.compact,
                                ),
                                onPressed: () => showDialog(
                                  context: context,
                                  builder: (context) => AlertDialog(
                                    title: const Text('React Native Alert'),
                                    content: const Text(
                                      'Triggered natively across platforms!',
                                    ),
                                    actions: [
                                      TextButton(
                                        onPressed: () =>
                                            Navigator.of(context).pop(),
                                        child: const Text('OK'),
                                      ),
                                    ],
                                  ),
                                ),
                                child: const Text('System Alert (RN)'),
                              ),
                            ],
                          ),
                        ],
                      ),
                    ),
                    TutorialCard(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 12,
                        children: [
                          Text(
                            'In-page modal dialog',
                            style: theme.textTheme.titleLarge,
                          ),
                          Text(
                            'This declarative in-page overlay renders directly in the component tree.',
                            style: theme.textTheme.bodyMedium?.copyWith(
                              color: theme.colorScheme.onSurfaceVariant,
                            ),
                          ),
                          Wrap(
                            spacing: 8,
                            children: [
                              FilledButton.tonal(
                                style: FilledButton.styleFrom(
                                  visualDensity: VisualDensity.compact,
                                ),
                                onPressed: () =>
                                    setState(() => showInpageModal = true),
                                child: const Text('Open in-page modal'),
                              ),
                            ],
                          ),
                          Visibility(
                            visible: showInpageModal,
                            child: Dialog(
                              child: Container(
                                constraints: const BoxConstraints(
                                  maxWidth: 320,
                                ),
                                padding: const EdgeInsets.all(20),
                                decoration: BoxDecoration(
                                  color: theme.colorScheme.surface,
                                  borderRadius: kCardBorderRadius,
                                  border: Border.all(
                                    color: theme.colorScheme.outlineVariant,
                                  ),
                                ),
                                child: Column(
                                  crossAxisAlignment: CrossAxisAlignment.start,
                                  spacing: 12,
                                  children: [
                                    Text(
                                      'In-page modal component',
                                      style: theme.textTheme.titleLarge,
                                    ),
                                    Text(
                                      'This is a custom declarative modal dialog rendered directly inside the Aether component tree.',
                                      style: theme.textTheme.bodyMedium,
                                    ),
                                    Row(
                                      mainAxisAlignment: MainAxisAlignment.end,
                                      children: [
                                        FilledButton.tonal(
                                          style: FilledButton.styleFrom(
                                            visualDensity:
                                                VisualDensity.compact,
                                          ),
                                          onPressed: () => setState(
                                            () => showInpageModal = false,
                                          ),
                                          child: const Text('Close modal'),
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
                    ),
                    TutorialCard(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 12,
                        children: [
                          Text(
                            'Live camera and viewfinder (<CameraView>)',
                            style: theme.textTheme.titleLarge,
                          ),
                          Text(
                            'Cross-platform Expo <CameraView> compiling to native camera surface on mobile and zero-VDOM video stream on Web.',
                            style: theme.textTheme.bodyMedium?.copyWith(
                              color: theme.colorScheme.onSurfaceVariant,
                            ),
                          ),
                          Wrap(
                            spacing: 8,
                            children: [
                              FilledButton.tonal(
                                style: FilledButton.styleFrom(
                                  visualDensity: VisualDensity.compact,
                                ),
                                onPressed: () => setState(
                                  () => showLiveCamera = !showLiveCamera,
                                ),
                                child: Text(
                                  showLiveCamera
                                      ? 'Hide camera'
                                      : 'Show live camera',
                                ),
                              ),
                              if (showLiveCamera)
                                FilledButton.tonal(
                                  style: FilledButton.styleFrom(
                                    visualDensity: VisualDensity.compact,
                                  ),
                                  onPressed: () => setState(() {
                                    cameraFacing =
                                        cameraFacing == CameraFacing.back
                                        ? CameraFacing.front
                                        : CameraFacing.back;
                                  }),
                                  child: Text(
                                    'Switch to ${cameraFacing == CameraFacing.back ? 'Front' : 'Back'} Camera',
                                  ),
                                ),
                            ],
                          ),
                          if (showLiveCamera)
                            Container(
                              width: double.infinity,
                              height: 240,
                              decoration: BoxDecoration(
                                borderRadius: kCardBorderRadius,
                                border: Border.all(
                                  color: theme.colorScheme.outlineVariant,
                                ),
                              ),
                              child: Stack(
                                children: [
                                  MobileScanner(
                                    key: ValueKey(cameraFacing),
                                    controller: MobileScannerController(
                                      facing: cameraFacing,
                                    ),
                                    onDetect: (capture) {
                                      setState(
                                        () => cameraBarcode =
                                            capture.barcodes.first.rawValue ??
                                            'Detected barcode',
                                      );
                                      Haptics.vibrate(HapticsType.success);
                                    },
                                  ),
                                  Positioned(
                                    bottom: 12,
                                    left: 12,
                                    right: 12,
                                    child: Container(
                                      padding: const EdgeInsets.all(8),
                                      decoration: BoxDecoration(
                                        color: const Color(0x99000000),
                                        borderRadius: kSubtleBorderRadius,
                                      ),
                                      child: Text(
                                        cameraBarcode.isNotEmpty
                                            ? 'Scanned: $cameraBarcode'
                                            : 'Live Viewfinder (${cameraFacing.name} camera)',
                                        textAlign: TextAlign.center,
                                        style: theme.textTheme.labelSmall
                                            ?.copyWith(
                                              color: const Color(0xFFFFFFFF),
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
