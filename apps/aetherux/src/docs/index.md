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
title: "Aether overview"
sidebar_title: "Aether overview"
description: "Verify, repair, and safely embed AI-generated UI in Jetpack Compose, SwiftUI, Web, Flutter, and React Native—offline or live at request time."
layout: "default"
---

**Verify, repair, and embed AI-generated UI—natively.**

Models write their best UI in languages they already know—Jetpack Compose,
SwiftUI, React (JSX), and Flutter—rather than custom schemas or DSLs. Aether
compiles all four in pure Rust, with no Xcode, Gradle, emulator, or browser, so
you can **verify and pixel-fit screens in your IDE** or **embed live
LLM-generated UI inside a native capability sandbox** (no `WebView`) on
Android, iOS, Web, Flutter, and React Native.

![Animated progression of a Jetpack Compose EV charging card from a zero-shot agent draft (64.3% exact pixels), to mechanical aether_fix and aether_fit tuning with zero model tokens (88.3% exact, 93.5% fit), to the final verified UI (99.0% aligned match)](/images/docs/hero_mcp_fit.gif)

## What you can do with Aether

*   **[Verify AI-generated UI](mcp)** *(no Aether runtime required)*: Connect
    `npx -y @aetherux/mcp`—or run Aether inline on your server—to compile,
    render, audit accessibility (WCAG AA contrast, `48x48 dp` tap targets,
    screen-reader labels, `2x` large text, RTL), and pixel-fit new AI-generated
    Compose, SwiftUI, React, or Flutter screens with zero model tokens for
    mechanical fixes.
*   **[Embed AI-generated UI](quickstart)** *(`2.4 to 3.3 MB` mobile,
    under `8 kB` web)*: Compile request-time LLM-generated Compose, SwiftUI,
    JSX, or Flutter (plus [A2UI](a2ui) for interop) into a data-only binary IR
    (`no WebView, no eval`) confined inside an untrusted capability sandbox in
    your Android, iOS, Web, Flutter, or React Native app.

## Supported platforms

Aether renders with platform-native controls rather than a `WebView` or custom
canvas. Each target platform requires these minimum SDK versions:

| Platform | Native renderer | Minimum version |
| :--- | :--- | :--- |
| **Android** | Jetpack Compose | Android 8.0 (API 26), Compose 1.5 |
| **iOS** | SwiftUI | iOS 16.0 |
| **Web** | Semantic HTML and Direct-DOM JavaScript | Chrome 90, Safari 14, Firefox 88, Edge 90 |
| **Flutter** | Flutter widgets over Rust FFI | Flutter 3.32, Dart 3.8 |
| **React Native** | Android Compose and iOS SwiftUI hosts | React Native 0.76 (New Architecture) |

## Interactive tutorials

Open the live tutorial suite to inspect runnable screens across layout, state,
forms, theming, and internationalization in your preferred dialect:

*   [Compose tutorials](/compose/00_overview_hub)
*   [SwiftUI tutorials](/swiftui/00_overview_hub)
*   [JSX tutorials](/jsx/00_overview_hub)
*   [Flutter tutorials](/flutter/00_overview_hub)

## What's next

*   Compare Aether against `WebView` sandboxes, emulator MCP loops, A2UI
    renderers, and cross-platform frameworks, and inspect full benchmarks in
    [Why Aether](why).
*   Check supported language constructs and lean mobile builds in
    [Dialect differences and lean mode](compatibility).
*   Prototyping a greenfield multiplatform app? Scaffold and preview one with
    `aether init` in [Create and preview an app](multiplatform_apps).
