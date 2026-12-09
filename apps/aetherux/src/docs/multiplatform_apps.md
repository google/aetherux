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
title: "Create and preview an app"
sidebar_title: "Create and preview an app"
description: "Scaffold a standalone Aether app in Compose, SwiftUI, JSX, or Flutter and preview live edits in Aether Studio and on your phone."
layout: "default"
---

Scaffold a new app in Compose, SwiftUI, JSX, or Flutter, configure branding and
networking, and preview live edits across Android, iOS, Web, and Flutter. To
verify components in an existing codebase without the Aether runtime, see
[Verify AI-generated UI](mcp); to render sandboxed agent UI inside an existing
app,
see [Embed AI-generated UI](quickstart).

## Before you begin

Install the Aether CLI and check your local environment:

```bash
curl -fsSLO https://raw.githubusercontent.com/google/aetherux/main/install.sh
sh install.sh
aether doctor
```

In-process Rust screen compilers require no mobile SDKs during authoring and
web/QR preview. Building standalone native binaries later (see
[Build native release packages](release_packages)) requires Java 17 and the
Android SDK for Android, macOS and Xcode for iOS, or Flutter 3.32+ for Flutter.

## Scaffold a project

Create a starter workspace in your preferred authoring dialect (`compose`,
`swiftui`, `jsx`, or `flutter`):

```bash
aether init my-app --dialect=compose
cd my-app
```

Pass `--platform=flutter` (or add `"flutter"` to `"platforms"` in
`aether_app_config.json`) to opt into a Flutter client target alongside Android,
iOS, and Web.

`aether init` creates this project layout:

```text
my-app/
├── aether_app_config.json   # App manifest, routes, and trust settings
├── AGENTS.md                # Preconfigured agent rules and .agents/skills/
├── src/
│   ├── index.kt             # Landing screen (.kt, .swift, .tsx, or .dart)
│   ├── components/          # Reusable UI components
│   └── styles/              # Design tokens (tokens.json, tokens.map.json)
└── dist/                    # Compiled layouts, CSS, and client bundles
```

You can mix dialects or drop `.a2ui`, `.a2ui.json`, and `.a2ui.jsonl` routes
directly into `src/`; the compiler builds every route into the same IR.

## Preview in Aether Studio and on your phone

Start the local development server and SSE hot-reload stream:

```bash
aether dev
```

`aether dev` serves your app in three places at once:

*   **Aether Studio (`http://localhost:8080/_aether`)**: Side-by-side Android,
    iOS, Web, and Flutter previews, a live editor, a design token inspector, and
    a network timeline.
*   **Your phone (`aether dev --qr`)**: Scan the terminal QR code with the
    **AetherUX** companion app on Android or iOS to preview routes natively
    without installing Android Studio or Xcode.
*   **Native harnesses**: Connected Android emulators, iOS Simulators, and
    Flutter runners subscribe to `/_aether/api/v1/subscribe` over SSE for
    instant subtree updates while booting offline from bundled assets.

Edit `src/index.kt` (`index.swift`, `index.tsx`, or `index.dart`) and save to
hot-reload all connected previews in milliseconds.

## Configure branding and dev networking

Standalone harnesses read app metadata and server addresses from
`aether_app_config.json`:

*   **App branding**: `"name"` populates Android `@string/app_name`, iOS
    `CFBundleDisplayName` / `CFBundleName`, and Flutter `AppBundle` metadata.
    `"app_icon"` (`src/icon.svg`) generates Android launcher icons, the iOS
    `AppIcon.appiconset`, and web favicons.
*   **Dev-server endpoint**: Configure `host` and `port` under `"server"`.
    Android debug builds automatically rewrite `127.0.0.1` to the emulator
    loopback address (`10.0.2.2`), while the iOS Simulator connects to
    `127.0.0.1:8080` directly.

## Troubleshoot preview issues

*   **Unified client logs**: Mobile and web harnesses forward unhandled
    exceptions, layout errors, and network failures to the dev server. Inspect
    them in the Studio **Console** tab or run `aether logs --source android`
    (`ios`, `flutter`, or `web`).
*   **Android emulator connectivity**: Verify `aether_network_config.json`
    points to `10.0.2.2` rather than `127.0.0.1` when testing in an emulator.

## What's next

*   [Build native release packages](release_packages): Sign and ship Android
    `.aab`, iOS `.ipa`, Web, and Flutter store builds.
*   [Routes, cache, and prefetch](navigation): Add multi-screen routes, offline
    cold-start bundles, and link prefetching.
*   [Push notifications](notifications): Configure FCM, APNs, and Web Push with
    cold-start route tap routing.
*   [Deploy to CDN and static hosts](production): Host over-the-air `.pb` and
    web bundles on GCS, S3, or a CDN.
