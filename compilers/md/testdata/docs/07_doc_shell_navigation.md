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
title: "Overview"
sidebar_title: "Overview"
layout: "default"
---

Aether is a multi-platform UI framework for Android, iOS, Web, Windows, and
Flutter. You can use Aether to build complete applications from scratch or embed
dynamic surfaces into an existing app.

## Core architecture and mental model

*   **AI-first authoring**: **TypeScript / JSX** (`--dialect=jsx`, the default)
    is Aether's primary, recommended authoring dialect—it compiles in
    sub-millisecond Rust with zero JVM overhead and produces the highest token
    efficiency and first-shot accuracy with LLMs. **Kotlin Compose**
    (`--dialect=kt`) and **Dart / Flutter** (`--dialect=dart`) are supported as
    opt-in ecosystem bridges for Android and Flutter teams and for migrating
    existing Compose or Flutter screens.
*   **Cross-platform IR**: Screens compile into a lightweight, compact,
    platform-independent intermediate representation, styled with W3C-standard
    design tokens.
*   **Native rendering**:
    -   **Android**: Native Jetpack Compose (`UiViewportCanvas`) with full
        accessibility.
    -   **iOS**: Native SwiftUI (`UiViewportCanvas`) with full accessibility.
    -   **Web**: Semantic HTML with a lightweight JS runtime and full
        accessibility.
    -   **Windows**: Native WinUI 3 (`UiViewportCanvas`) with full
        accessibility.
    -   **Flutter**: Native Flutter widgets (`UiViewportCanvas`) with full
        accessibility.
*   **Extensibility**: Build custom components purely out of cross-platform
    Aether primitives, or register fully custom native components via the Native
    Views protocol (`src/native_views/`) with automatic fallback rendering and
    version gating.

## Navigation and shell chrome

Use the top bar controls to copy the page Markdown, toggle the color theme,
search across documentation, or open the navigation drawer on mobile viewports.
