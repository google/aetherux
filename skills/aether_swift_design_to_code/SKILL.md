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
name: aether_swift_design_to_code
description: Translates visual mockups and calibration specs into pixel-accurate Aether SwiftUI (.swift).
---

# Aether SwiftUI — Design-to-Code Essentials

-   **Match Calibration Specs & All Target Mocks**: Apply exact dimensions
    (`.frame(width: W, height: H)`), paddings (`.padding(P)`,
    `.padding(.horizontal, X)`, `.padding(.vertical, Y)`), stack spacing
    (`VStack(spacing: S)`, `HStack(spacing: S)`), corner radii
    (`.clipShape(RoundedRectangle(cornerRadius: R))`), colors
    (`Color(hex: 0xFFRRGGBB)` or `Color(red: ..., green: ..., blue: ...)`), and
    typography (`.font(.system(size: F, weight: .bold))`,
    `.foregroundStyle(...)`) from `CALIBRATION.md` and `SPEC.md`. Inspect both
    `initial.png` and `step_1.png` so post-interaction text and values match
    verbatim.
-   **Respect Inside-Out Modifier Order**: Place inner `.padding(...)` and
    `.frame(...)` *before* `.background(...)`, `.clipShape(...)`, and
    `.overlay(RoundedRectangle(...).stroke(...))`; place outer spacing *after*
    `.background(...)`.
-   **Hit-Target & Overflow Hygiene**: Do not attach `.onTapGesture` to a parent
    container that also contains `Button` children (`AE6202`). Always pass an
    explicit `.frame(width: W, height: H)` on `Canvas { context, size in ... }`
    views (`AE6101`), and avoid tight fixed `height` values on containers with
    multi-line text (`AE6103`).
-   **Interactive Verification Steps**: Store mutable state in
    `@State private var ...` properties and mutate them directly inside
    `Button(...) { ... }` or `.onTapGesture { ... }` closures so every step in
    `steps.txt` updates the UI deterministically.
