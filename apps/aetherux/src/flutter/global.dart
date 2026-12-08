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

import 'package:flutter/material.dart';

/// Shared layout and typography constants used across the Aether Flutter tutorial suite.
const EdgeInsets kScreenPadding = EdgeInsets.all(16);
const BorderRadius kCardBorderRadius = BorderRadius.all(Radius.circular(12));
const BorderRadius kSubtleBorderRadius = BorderRadius.all(Radius.circular(8));

const TextStyle kCardTitleStyle = TextStyle(
  fontSize: 16,
  fontWeight: FontWeight.w600,
);
const TextStyle kSectionSubtitleStyle = TextStyle(
  fontSize: 15,
  fontWeight: FontWeight.w600,
);
const TextStyle kChapterTitleStyle = TextStyle(
  fontSize: 18,
  fontWeight: FontWeight.w600,
);
const TextStyle kChapterBodyStyle = TextStyle(fontSize: 14, height: 1.5);
const TextStyle kLabelBoldStyle = TextStyle(
  fontSize: 14,
  fontWeight: FontWeight.w700,
);
const TextStyle kLabelSemiboldStyle = TextStyle(
  fontSize: 14,
  fontWeight: FontWeight.w600,
);
const TextStyle kNavButtonTextStyle = TextStyle(
  fontSize: 12,
  fontWeight: FontWeight.w600,
);

/// A tutorial page's content column (`.tutorial-column` in
/// `styles/global.css`): full width on phones, centered at 760 on tablets and
/// desktops.
class TutorialColumn extends StatelessWidget {
  final Widget child;
  final EdgeInsets padding;

  const TutorialColumn({
    super.key,
    required this.child,
    this.padding = kScreenPadding,
  });

  @override
  Widget build(BuildContext context) {
    return Center(
      child: Container(
        width: double.infinity,
        constraints: const BoxConstraints(maxWidth: 760),
        padding: padding,
        child: child,
      ),
    );
  }
}

/// Shared pure-Flutter card surface widget used across the Aether tutorial corpus.
class TutorialCard extends StatelessWidget {
  final Widget child;
  final Color? backgroundColor;
  final EdgeInsets padding;
  final BorderRadius borderRadius;

  const TutorialCard({
    super.key,
    required this.child,
    this.backgroundColor,
    this.padding = kScreenPadding,
    this.borderRadius = kCardBorderRadius,
  });

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Container(
      width: double.infinity,
      padding: padding,
      decoration: BoxDecoration(
        color: backgroundColor ?? theme.colorScheme.surface,
        borderRadius: borderRadius,
        border: Border.all(color: theme.colorScheme.outlineVariant),
      ),
      child: child,
    );
  }
}
