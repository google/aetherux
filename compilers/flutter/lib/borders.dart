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

/// Aether border styles Flutter does not ship (`package:aether_flutter/borders.dart`).
///
/// Flutter's `BorderStyle` is only `none` / `solid`, so a dashed outline (drop
/// zones, placeholders, streamed-in regions) is an Aether widget-free
/// decoration: `BoxDecoration(border: DashedBorder.all(color: ..., width: 1))`.
/// On Flutter it paints as the equivalent solid `Border.all`; Aether renders
/// it dashed on every platform.
library aether_borders;

import 'painting.dart';

/// A uniform dashed border on all four sides.
class DashedBorder extends Border {
  DashedBorder.all({Color color = const Color(0xFF000000), double width = 1.0})
    : super.fromBorderSide(BorderSide(color: color, width: width));
}
