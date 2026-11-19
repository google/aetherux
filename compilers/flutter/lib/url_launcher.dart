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

/// Signature-accurate subset of `package:url_launcher` (`link.dart`).
///
/// `Link(uri: ..., builder: (context, followLink) => ...)` lowers to an anchor.
library url_launcher;

import 'widgets.dart';

class LinkTarget {
  const LinkTarget._();
  static const LinkTarget defaultTarget = LinkTarget._();
  static const LinkTarget self = LinkTarget._();
  static const LinkTarget blank = LinkTarget._();
}

class Link extends Widget {
  final Uri? uri;
  final LinkTarget target;
  final Widget Function(
    BuildContext context,
    Future<void> Function()? followLink,
  )
  builder;

  const Link({
    super.key,
    required this.uri,
    this.target = LinkTarget.defaultTarget,
    required this.builder,
  });
}

Future<bool> launchUrl(Uri url) async => true;
