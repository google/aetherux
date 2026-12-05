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

/// Aether 3D canvas (`package:aether_flutter/three_live.dart`).
///
/// Runs an ahead-of-time compiled Three.js scene. `code` receives `THREE` and
/// `scene`; Flutter has no built-in 3D scene widget.
library aether_three_live;

import 'widgets.dart';

class ThreeLive extends Widget {
  final String code;
  final bool autoRotate;

  const ThreeLive({super.key, required this.code, this.autoRotate = false});
}
