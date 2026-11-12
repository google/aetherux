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
title: "Flutter integration"
layout: "default"
---

Aether provides an opt-in Flutter client pipeline (`package:aether_flutter`) backed by the shared Rust core via `dart:ffi`, with offline asset bundling and live Server-Sent Events (SSE) hot reload.

## Scaffold and build

Flutter is an opt-in target platform. Add `"flutter"` to the `"platforms"` array in `aether_app_config.json`, or pass `--platform=flutter` to the CLI:

```bash
# 1. Scaffold a project with Flutter enabled
bin/aether init my-app --platform=flutter

# 2. Compile layouts and stage the Flutter package in apps/my-app/flutter/
bin/aether build my-app --platform=flutter

# 3. Verify Flutter toolchain prerequisites (Flutter SDK, Dart FFI)
bin/aether doctor --platform=flutter
```

During the build, the toolchain performs the following steps automatically:

1.  Compiles Compose, SwiftUI, JSX, and Flutter (`.dart`) screens into
    precompiled binary UI layouts.
2. Stages precompiled bundles, design tokens, and seed state into `flutter/assets/aether/`.
3. Generates `flutter/lib/aether_bundle.dart` with route metadata and network settings from `aether_app_config.json`.
4. Resolves the app's native view packages, merges `pubspec_deps` into `pubspec.yaml`, and generates `flutter/lib/native/native_views_registry.dart` from the package manifests.

> [!TIP] **Authoring screens in Flutter (`--dialect=flutter`):** In addition to
> targeting Flutter as a client runtime, teams with existing Flutter codebases
> can author Aether screens directly in Dart (`StatelessWidget` and
> `StatefulWidget`) by scaffolding with
> `bin/aether init my-app --dialect=flutter` or migrating with
> `bin/aether migrate <src> --from=flutter`. Every `.dart` route compiles to the
> same cross-platform UI and SSR HTML payloads as Compose, SwiftUI, and
> JSX—select the **Flutter** tab on any documentation page to view side-by-side
> examples.

## Viewport canvas

You can embed `UiViewportCanvas` as a server-driven surface inside an existing
Flutter widget tree and bridge state with `StateBridge`, or mount a full-screen
Aether route with `AppScreen`:

```dart
import 'dart:typed_data';
import 'package:aether_flutter/aether_flutter.dart';
import 'package:flutter/material.dart';

class CartHostPage extends StatefulWidget {
  const CartHostPage({super.key, required this.initialLayoutBytes});
  final Uint8List initialLayoutBytes;

  @override
  State<CartHostPage> createState() => _CartHostPageState();
}

class _CartHostPageState extends State<CartHostPage> {
  late final RuntimeController _controller;
  late final StateBridge _bridge;

  @override
  void initState() {
    super.initState();
    _controller = RuntimeController();
    _controller.loadLayoutBytes(widget.initialLayoutBytes);

    _bridge = StateBridge.fromController(_controller)
      ..setInt('cart.count', 2)
      ..registerHostFunction('checkout', (args) {
        // Trigger native Flutter checkout flow
      });
  }

  @override
  void dispose() {
    _bridge.dispose();
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      body: UiViewportCanvas(controller: _controller),
    );
  }
}
```

## Boot lifecycle

The following diagram illustrates how the Flutter client initializes on launch:

```text
┌────────────────────────────────────────────────────────┐
│ 1. Launch app                                          │
└──────────────────────────┬─────────────────────────────┘
                           ▼
┌────────────────────────────────────────────────────────┐
│ 2. Load local bundled assets (AppBundle.load())        │
│    Render initial frame locally                        │
└──────────────────────────┬─────────────────────────────┘
                           ▼
┌────────────────────────────────────────────────────────┐
│ 3. Connect dev SSE stream (/_aether/api/v1/subscribe)  │
│    Live subtree rebuilds on code edits (hot reload)    │
└────────────────────────────────────────────────────────┘
```

1.  **Offline cold start**: When launched, `AppScreen` reads bundled layouts
    directly from Flutter assets (`assets/aether/`) and renders the first frame
    locally without waiting for a network response.
2.  **Live update stream (SSE)**: In development mode, `SseClient` connects to
    `/_aether/api/v1/subscribe?platform=flutter` to receive real-time UI updates
    and state deltas as you edit files.

## Networking and branding

The Flutter build pipeline reads your project's network and branding settings directly from `aether_app_config.json`:

* **Network configuration**: You configure the host and port in the `server` block of `aether_app_config.json`. The staging script writes the endpoint configuration into `lib/aether_bundle.dart`:

  ```json
  {
    "host": "127.0.0.1",
    "port": 8080,
    "subscribe_path": "/_aether/api/v1/subscribe",
    "default_route": "/index",
    "client_version": "v1"
  }
  ```

*   **App branding**: The build script populates the app title in `AppBundle`
    and `pubspec.yaml` from the `"name"` property in `aether_app_config.json`.

## Development workflow

### Start the development server

To enable live SSE hot reloading while developing, start the Aether development server:

```bash
bin/aether dev --app=my-app
```

### Run with the Flutter CLI

Navigate to the staged Flutter directory and launch on your target device:

```bash
cd apps/my-app/flutter
flutter run
```

## Runtime error reporting and logs

During development, the Flutter SDK captures uncaught Dart and FFI layout errors and forwards them to the development server:

* **Crash reporting**: Captures uncaught runtime errors, layout attachment errors, and networking failures.
* **Unified logs**: Captured Flutter errors appear in the Studio **Console** tab and can be inspected from your terminal with `bin/aether logs --source flutter`.
