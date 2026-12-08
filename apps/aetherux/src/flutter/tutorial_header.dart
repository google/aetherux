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

class TutorialHeader extends StatelessWidget {
  final String? prevPath;
  final String prevLabel;
  final String? nextPath;
  final String nextLabel;
  final String homePath;
  final String homeLabel;

  const TutorialHeader({
    super.key,
    this.prevPath,
    this.prevLabel = '◀ Previous',
    this.nextPath,
    this.nextLabel = 'Next ▶',
    this.homePath = '00_overview_hub',
    this.homeLabel = '🏠 Tutorial',
  });

  @override
  Widget build(BuildContext context) {
    final router = Navigator.of(context);
    final theme = Theme.of(context);

    return Container(
      width: double.infinity,
      padding: const EdgeInsets.all(12),
      decoration: BoxDecoration(
        color: theme.colorScheme.surface,
        border: Border(
          bottom: BorderSide(color: theme.colorScheme.outlineVariant),
        ),
      ),
      // The bar spans the screen; its contents line up with the page column.
      child: TutorialColumn(
        padding: EdgeInsets.zero,
        child: Row(
          mainAxisAlignment: MainAxisAlignment.spaceBetween,
          crossAxisAlignment: CrossAxisAlignment.center,
          children: [
            TextButton(
              onPressed: () => router.pushNamed(
                homePath,
                arguments: const NavigationOptions(
                  prefetch: PrefetchMode.hover,
                  transition: PageTransition.fade,
                ),
              ),
              child: Text(
                homeLabel,
                style: kNavButtonTextStyle.copyWith(
                  color: theme.colorScheme.onSurface,
                ),
              ),
            ),
            Row(
              spacing: 8,
              children: [
                if (prevPath != null)
                  TextButton(
                    onPressed: () => router.pushNamed(
                      prevPath!,
                      arguments: const NavigationOptions(
                        prefetch: PrefetchMode.hover,
                        transition: PageTransition.slideRight,
                      ),
                    ),
                    child: Text(
                      prevLabel,
                      style: kNavButtonTextStyle.copyWith(
                        color: theme.colorScheme.onSurface,
                      ),
                    ),
                  ),
                if (nextPath != null)
                  TextButton(
                    onPressed: () => router.pushNamed(
                      nextPath!,
                      arguments: const NavigationOptions(
                        prefetch: PrefetchMode.eager,
                        transition: PageTransition.slideLeft,
                      ),
                    ),
                    child: Text(
                      nextLabel,
                      style: kNavButtonTextStyle.copyWith(
                        color: theme.colorScheme.onSurface,
                      ),
                    ),
                  ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}
