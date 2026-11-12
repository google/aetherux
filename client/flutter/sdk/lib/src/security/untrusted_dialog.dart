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

import 'package:flutter/widgets.dart';

/// Callback invoked when an untrusted route attempts to navigate to an external
/// or cross-trust destination.
///
/// Returning `true` authorizes the navigation; returning `false` cancels it.
typedef UntrustedNavigationHandler = Future<bool> Function(
  BuildContext? context,
  String destinationUrl,
);

/// Displays a modal confirmation dialog asking the user whether to follow
/// [destinationUrl] initiated from an untrusted screen.
Future<bool> showUntrustedNavigationConfirmationDialog(
  BuildContext context, {
  required String destinationUrl,
}) async {
  final approved = await showGeneralDialog<bool>(
    context: context,
    barrierDismissible: true,
    barrierLabel: 'Dismiss',
    barrierColor: const Color(0x8A000000),
    pageBuilder: (dialogContext, _, _) => Center(
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 360),
        child: DecoratedBox(
          decoration: const BoxDecoration(
            color: Color(0xFFFFFFFF),
            borderRadius: BorderRadius.all(Radius.circular(14)),
            boxShadow: <BoxShadow>[
              BoxShadow(
                color: Color(0x3D000000),
                blurRadius: 18,
                offset: Offset(0, 6),
              ),
            ],
          ),
          child: Padding(
            padding: const EdgeInsets.all(20),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: <Widget>[
                const Text(
                  'Leave current screen?',
                  style: TextStyle(
                    fontSize: 18,
                    fontWeight: FontWeight.w600,
                    color: Color(0xFF1F1F1F),
                  ),
                ),
                const SizedBox(height: 12),
                Text(
                  'An untrusted screen wants to open:\n\n$destinationUrl',
                  style: const TextStyle(
                    fontSize: 14,
                    color: Color(0xFF444746),
                  ),
                ),
                const SizedBox(height: 20),
                Row(
                  mainAxisAlignment: MainAxisAlignment.end,
                  children: <Widget>[
                    _DialogActionButton(
                      label: 'Cancel',
                      primary: false,
                      onTap: () => Navigator.of(dialogContext).pop(false),
                    ),
                    const SizedBox(width: 8),
                    _DialogActionButton(
                      label: 'Continue',
                      primary: true,
                      onTap: () => Navigator.of(dialogContext).pop(true),
                    ),
                  ],
                ),
              ],
            ),
          ),
        ),
      ),
    ),
  );
  return approved ?? false;
}

final class _DialogActionButton extends StatelessWidget {
  const _DialogActionButton({
    required this.label,
    required this.primary,
    required this.onTap,
  });

  final String label;
  final bool primary;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) => Semantics(
    button: true,
    child: GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: onTap,
      child: MouseRegion(
        cursor: SystemMouseCursors.click,
        child: DecoratedBox(
          decoration: BoxDecoration(
            color: primary ? const Color(0xFF0B57D0) : const Color(0x00000000),
            borderRadius: const BorderRadius.all(Radius.circular(20)),
          ),
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 10),
            child: Text(
              label,
              style: TextStyle(
                fontSize: 14,
                fontWeight: FontWeight.w500,
                color: primary
                    ? const Color(0xFFFFFFFF)
                    : const Color(0xFF0B57D0),
              ),
            ),
          ),
        ),
      ),
    ),
  );
}
