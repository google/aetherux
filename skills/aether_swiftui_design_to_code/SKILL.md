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
name: aether_swiftui_design_to_code
description: Translates visual mockups and calibration specs into pixel-accurate Aether SwiftUI (.swift).
---

# Aether SwiftUI — Design-to-Code Essentials

-   **Match Calibration Specs & All Target Mocks**: Apply exact dimensions
    (`.frame(width: W, height: H)`), paddings (`.padding(P)`,
    `.padding(.horizontal, X)`, `.padding(.vertical, Y)`), stack spacing
    (`VStack(spacing: S)`, `HStack(spacing: S)`), corner radii
    (`.clipShape(RoundedRectangle(cornerRadius: R))`), colors
    (`Color(red: 0x38 / 255, green: 0xBD / 255, blue: 0xF8 / 255)`; not
    `Color(hex:)`, which is not stock SwiftUI), and typography
    (`.font(.system(size: F, weight: .bold))`, `.foregroundStyle(...)`) from
    `CALIBRATION.md` and `SPEC.md`. Because `CALIBRATION.md` estimates font size
    from glyph pixel height (`11.5–13sp` often corresponds to `13.5–15sp`
    nominal point size), cross-check multi-line paragraph line breaks against
    `initial.png` and `step_1.png` so tall scrolling pages do not accumulate
    vertical drift.
-   **Respect Inside-Out Modifier Order & Subviews**: Place inner
    `.padding(...)` and `.frame(...)` *before* `.background(...)`,
    `.clipShape(...)` / `.cornerRadius(...)`, and
    `.overlay(RoundedRectangle(...).stroke(...))`; place outer spacing *after*
    `.background(...)`. Custom `Button(action: { ... }) { HStack { ... } }`
    labels, `ZStack` backgrounds
    (`RoundedRectangle(cornerRadius: R).fill(...)`), `Image(systemName: ...)` /
    `Label(..., systemImage: ...)`, child `View` structs, and
    `@ViewBuilder func` helpers all preserve their exact frames and styles.
-   **Hit-Target & Overflow Hygiene**: Do not attach `.onTapGesture` to a parent
    container that also contains `Button` children (`AE6202`). Always pass an
    explicit `.frame(width: W, height: H)` on `Canvas { context, size in ... }`
    views (`AE6101`), and avoid tight fixed `height` values on containers with
    multi-line text (`AE6103`).
-   **Controls, Inputs, and Pre-Staged Assets**: Reproduce switches, checkboxes,
    sliders, progress bars, and segmented controls with `Toggle`, `Slider`,
    `ProgressView(value:)`, and `Picker(...).pickerStyle(.segmented)`, and every
    text box in the mock as a `TextField("<visible hint>", text:)`. Load
    referenced images with `Image("/images/...")` or
    `AsyncImage(url: URL(string: "/images/..."))` and use pre-staged workspace
    components (`TutorialHeader`, `TutorialCard`, `.tutorialTitleLarge()`) when
    listed in the prompt instead of hand-drawing substitute headers or logos.
-   **Interactive Verification Steps & Platform-Default Motion**: Store mutable
    state in `@State private var ...` properties and mutate them directly
    (including struct field and array index mutations) inside
    `Button(...) { ... }` or `.onTapGesture { ... }` closures so every step in
    `steps.txt` updates the UI deterministically. When animating state or
    presenting sheets, prefer platform-default `.animation(.smooth, value:)` and
    `.presentationDetents([...])` over custom numeric spring parameters.
