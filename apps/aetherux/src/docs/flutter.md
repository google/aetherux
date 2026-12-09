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
title: "Embed in Flutter"
sidebar_title: "Flutter"
description: "Install package:aether_flutter and embed native A2UI or server-driven surfaces inside an existing Flutter widget tree."
layout: "default"
---

Install `package:aether_flutter` to embed live A2UI and server-driven surfaces
inside any Flutter widget tree. The SDK renders native Flutter widgets backed
by the shared Rust core over `dart:ffi`.

## Before you begin

*   **Flutter SDK**: 3.32 or higher.
*   **Dart SDK**: 3.6 or higher.

## Install the package

Add `aether_flutter` as a Git dependency in `pubspec.yaml`:

```yaml
dependencies:
  aether_flutter:
    git:
      url: https://github.com/google/aetherux.git
      path: client/flutter/sdk
      ref: main
```

Run `flutter pub get` to fetch the package. To link against a local repository
checkout instead, replace `git:` with `path: ../aetherux/client/flutter/sdk`.

The declarative Flutter SDK adds `2.4 MB` compressed to an existing Flutter
app, or `4.0 MB` when bundling the embedded JavaScript engine for scripted
routes. See [Why Aether](why#runtime-cost) for the full breakdown.

## Embed `AetherHost`

Create a `RuntimeController`, load compiled layout bytes, attach a `StateBridge`
for shared state and host callbacks, and mount `AetherHost` in your widget
tree:

<!-- snippet: host -->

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
      ..registerHostFunction(
        'checkout',
        (instanceId, args, payload, payloadType) async {
          // Trigger native Flutter checkout flow.
          return null;
        },
      );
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
      body: AetherHost(controller: _controller),
    );
  }
}
```

## Connect state, host functions, and agent tools

*   **Two-way state (`StateBridge`)**: Push Dart values into the embedded
    surface with `setInt`, `setString`, or `setBool`, and subscribe to surface
    mutations without rebuilding the entire page.
*   **Host callbacks**: Register async Dart handlers with
    `registerHostFunction` so layouts can trigger host navigation or platform
    plugins through `Aether.host("...")`. See
    [Call host functions](host_functions).
*   **Agent tools**: Expose screen actions registered via `useTool` to host
    agents through `AgentToolBridge`.
*   **Deterministic disposal**: Call `_bridge.dispose()` and
    `_controller.dispose()` in `State.dispose()` to release Rust FFI handles
    immediately.

## Troubleshoot

*   **Unified runtime logs**: During development, the Flutter SDK forwards
    uncaught Dart and FFI layout errors to `aether dev`. Inspect them in the
    Studio **Console** tab or run `aether logs --source flutter`.
*   **FFI library loading**: Run `aether doctor --platform=flutter` to verify
    that Dart native assets and the shared Rust core library are staged.

## What's next

*   Stream live agent responses into `AetherHost` in
    [Stream live A2UI surfaces](a2ui).
*   Build and ship a standalone Flutter target in
    [Create and preview an app](multiplatform_apps).
*   Review Flutter runtime internals in
    [`client/flutter/README.md`](https://github.com/google/aetherux/blob/main/client/flutter/README.md).
