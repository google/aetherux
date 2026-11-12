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

/// Signature-accurate subset of `package:styled_text/styled_text.dart`.
///
/// Renders translated messages with inline tags (`Read the <link>guide</link>`).
library styled_text;

import 'painting.dart';
import 'widgets.dart';

abstract class StyledTextTagBase {
  const StyledTextTagBase();
}

class StyledTextTag extends StyledTextTagBase {
  final TextStyle? style;
  const StyledTextTag({this.style});
}

class StyledTextActionTag extends StyledTextTag {
  final void Function(String? text, Map<String?, String?> attributes) onTap;
  const StyledTextActionTag(this.onTap, {super.style});
}

class StyledTextWidgetTag extends StyledTextTagBase {
  final Widget child;
  const StyledTextWidgetTag(this.child);
}

class StyledText extends Widget {
  final String text;
  final Map<String, StyledTextTagBase> tags;
  final TextStyle? style;
  final TextAlign? textAlign;
  final bool newLineAsBreaks;

  const StyledText({
    super.key,
    required this.text,
    this.tags = const <String, StyledTextTagBase>{},
    this.style,
    this.textAlign,
    this.newLineAsBreaks = true,
  });
}
