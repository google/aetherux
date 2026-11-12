---
# Copyright 2026 Google LLC
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.
name: aether_dart_design_to_code
description: Translates visual mockups and calibration specs into pixel-accurate Aether Flutter (.dart).
---

# Aether Flutter / Dart — Design-to-Code Essentials

-   **Match Calibration Specs & All Target Mocks**: Use exact dimensions
    (`width`, `height`), paddings (`EdgeInsets`), spacing (`spacing: ...` or
    `SizedBox`), radii (`BorderRadius.circular(...)`), colors
    (`Color(0xFFRRGGBB)`), and `TextStyle` (`fontSize`, `fontWeight`, `color`)
    from `CALIBRATION.md` and `SPEC.md`. Always inspect both `initial.png` and
    `step_1.png` to copy the exact post-step text strings and values verbatim
    rather than guessing.
-   **Keep Widget Trees Inline**: Keep the widget tree directly inside
    `Widget build(BuildContext context)` so explicit `width`, `height`, and
    `padding` constraints are preserved on every container.
-   **Responsive Viewports**: Read
    `final isWide = MediaQuery.of(context).size.width >= 500;` when branching
    between wide and narrow layouts.
-   **Hit-Target & Overflow Hygiene**: Do not nest clickable `GestureDetector`
    or button widgets inside a clickable parent, and give custom-painted
    `CustomPaint` widgets explicit `size: Size(w, h)`. Do not set a tight fixed
    `height` on containers holding multi-line text (`AE6103`).
-   **Interactive Steps**: Use a `StatefulWidget` + `State<T>` subclass and
    mutate state inside `setState(() { ... })` so every tap in `steps.txt`
    matches `step_1.png`.
