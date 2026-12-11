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
name: aether_flutter_design_to_code
description: Translates visual mockups and calibration specs into pixel-accurate Aether Flutter (.dart).
---

# Aether Flutter / Dart — Design-to-Code Essentials

-   **Match Calibration Specs & All Target Mocks**: Use exact dimensions
    (`width`, `height`), paddings (`EdgeInsets`), spacing (`spacing: ...` or
    `SizedBox`), radii (`BorderRadius.circular(...)`), colors
    (`Color(0xFFRRGGBB)`), and `TextStyle` (`fontSize`, `fontWeight`, `color`)
    from `CALIBRATION.md` and `SPEC.md`. Because `CALIBRATION.md` estimates font
    size from glyph pixel height (`11.5–13sp` often corresponds to `13.5–15sp`
    nominal point size), cross-check multi-line paragraph line breaks against
    `initial.png` and `step_1.png`, and use pre-staged workspace widgets
    (`TutorialHeader`, `TutorialCard`) when listed in the prompt.
-   **Preserve Explicit Box Constraints**: Whether building widgets inline in
    `Widget build(BuildContext context)` or via helper methods
    (`Widget _buildCard(...)`) and private `StatelessWidget` classes, preserve
    the explicit `width`, `height`, `padding`, and `spacing` constraints on
    every container, card, and button surface. Use `Row(spacing: ...)`,
    `Column(spacing: ...)`, collection-`if` / collection-`for`,
    `Icon(Icons.<name>, size: ...)`, `Text.rich(TextSpan(...))`, and
    `CustomPaint(size: const Size(W, H), painter: ...)`.
-   **Responsive Viewports**: Read
    `final isWide = MediaQuery.of(context).size.width >= 500;` (or
    `MediaQuery.sizeOf(context).width >= 500`) when branching between wide and
    narrow layouts.
-   **Hit-Target & Overflow Hygiene**: Do not nest clickable `GestureDetector`
    or button widgets inside a clickable parent (`AE6202`), and give
    `CustomPaint` widgets explicit `size: Size(w, h)` (`AE6101`). Do not set a
    tight fixed `height` on containers holding multi-line text (`AE6103`).
-   **Controls, Inputs, and Assets**: Reproduce switches, checkboxes,
    sliders, progress bars, and segmented controls with `Switch`,
    `CheckboxListTile`, `Slider`, `LinearProgressIndicator`, and
    `SegmentedButton`, and every text box in the mock as a
    `TextField(decoration: InputDecoration(hintText: '<visible hint>'))`. Load
    referenced images with `Image.asset('/images/...')` (an `.svg` with
    `SvgPicture.asset('/images/...')` from `package:flutter_svg`) rather than
    painting a substitute.
-   **Interactive Steps & Platform-Default Motion**: Use a `StatefulWidget` +
    `State<T>` subclass and mutate state inside `setState(() { ... })` (in-place
    list/map mutations and reassignments both work) so every tap in `steps.txt`
    matches `step_1.png`. Prefer platform-default implicit animations
    (`AnimatedContainer`, `AnimatedOpacity`, `AnimatedScale`) and
    `SliverAppBar.large` over custom spring math.
