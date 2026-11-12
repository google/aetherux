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

/// Signature-accurate subset of `package:flutter_svg`. `dartc` lowers
/// `SvgPicture.network` / `SvgPicture.asset` to an `<img>` of the SVG and
/// `SvgPicture.string` to inline `<svg>` markup.
library flutter_svg;

import 'painting.dart';
import 'widgets.dart';

class ColorFilter {
  const ColorFilter.mode(Color color, BlendMode blendMode);
}

enum BlendMode { srcIn, srcOver, src, dst, modulate, multiply }

class SvgPicture extends Widget {
  const SvgPicture.network(
    String url, {
    super.key,
    double? width,
    double? height,
    BoxFit fit = BoxFit.contain,
    Alignment alignment = Alignment.center,
    bool matchTextDirection = false,
    String? semanticsLabel,
    bool excludeFromSemantics = false,
    ColorFilter? colorFilter,
    Widget Function(BuildContext)? placeholderBuilder,
    Map<String, String>? headers,
  });
  const SvgPicture.asset(
    String assetName, {
    super.key,
    double? width,
    double? height,
    BoxFit fit = BoxFit.contain,
    Alignment alignment = Alignment.center,
    bool matchTextDirection = false,
    String? package,
    String? semanticsLabel,
    bool excludeFromSemantics = false,
    ColorFilter? colorFilter,
    Widget Function(BuildContext)? placeholderBuilder,
  });
  const SvgPicture.string(
    String string, {
    super.key,
    double? width,
    double? height,
    BoxFit fit = BoxFit.contain,
    Alignment alignment = Alignment.center,
    bool matchTextDirection = false,
    String? semanticsLabel,
    bool excludeFromSemantics = false,
    ColorFilter? colorFilter,
  });
}
