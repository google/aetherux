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

Aether is an AI-First Native UI framework with a compiler, headless verification
engine, and cross-platform rendering runtime for **Android, iOS, Web, and
Flutter**.

## Two ways to adopt Aether

You can adopt Aether to add generative UI and server-driven updates to an
existing app, or to develop a new multiplatform app:

*   **Embed live surfaces in an existing app**: Mount an `AetherHost` (or
    `<aether-host>` custom element) inside any existing screen, card, or bottom
    sheet on [Android](android), [iOS](ios), [Web](web), or [Flutter](flutter).
    Stream live [A2UI](a2ui) agent responses or ship over-the-air server-driven
    surfaces—rendered with native Jetpack Compose, SwiftUI, semantic HTML, and
    Flutter widgets rather than a `WebView` or Wasm pixel canvas.
*   **[Build a greenfield multiplatform app](quickstart)**: Author shared
    screens once in Compose, SwiftUI, JSX, or Flutter and ship native apps
    across **Android, iOS, Web, and Flutter** with offline bundles,
    localization, and live Server-Sent Events (SSE) updates.

For both workflows, [`bin/aether mcp`](mcp) gives coding agents a fast headless
verification loop (`inspect` → `validate` → `fix` → `fit` → `render` → `sim`)
without booting Xcode, Gradle, or a browser.

## Core architecture

*   **Four authoring dialects**: **Compose** (`--dialect=compose`), **SwiftUI**
    (`--dialect=swiftui`), zero-import **JSX** (`--dialect=jsx`), and
    **Flutter** (`--dialect=flutter`) all compile fast with zero JVM or Xcode
    daemon overhead into the exact same cross-platform representation.
*   **UI layout tree**: Screens compile into a deterministic UI layout tree with
    reactive data bindings, W3C design tokens, and incremental UI updates.
*   **Platform-native rendering**:
    *   **Android**: Native Jetpack Compose (`AetherHost`) with full
        TalkBack accessibility.
    *   **iOS**: Native SwiftUI (`AetherHost`) with full VoiceOver
        accessibility.
    *   **Web**: Server-side rendered semantic HTML with a lightweight
        Direct-DOM JavaScript runtime and full accessibility.
    *   **Flutter**: Native Flutter widgets (`AetherHost`) over Dart FFI
        with full accessibility.
*   **Extensible host interop**: Register typed
    [host functions](host_functions), expose screen actions to AI agents with
    `useTool`, embed [MCP Apps](mcp), or mount platform-specific
    [native views](native_views) (such as maps, Lottie animations, or 3D scenes)
    with automatic fallback rendering and version gating.

## Target platforms

The following table lists the supported platforms, primary renderers, and
minimum runtime versions:

| Platform    | Primary renderer             | Minimum version                 |
| :---------- | :--------------------------- | :------------------------------ |
| **Android** | Jetpack Compose              | Android 8.0+ (API 26+), Compose |
:             :                              : 1.5+                            :
| **iOS**     | SwiftUI                      | iOS 15.0+                       |
| **Web**     | HTML and Direct-DOM          | Chrome 90+, Safari 14+, Firefox |
:             : JavaScript                   : 88+, Edge 90+                   :
| **Flutter** | Flutter Widgets and Rust FFI | Flutter 3.19+, Dart 3.3+        |

## Author in your preferred dialect

**Compose**, **SwiftUI**, **JSX**, **Flutter**, **Markdown**, and **A2UI** all
compile to the same intermediate representation, and your selected code tab
persists across documentation pages. Compose, SwiftUI, and Flutter use standard
platform imports, while JSX provides zero-import ambient hooks and primitives
out of the box.

The following example shows an interactive counter component:

\=== "Compose"

```kotlin
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@Composable
fun Counter() {
  var count by remember { mutableStateOf(0) }

  Row(
    horizontalArrangement = Arrangement.spacedBy(8.dp),
    verticalAlignment = Alignment.CenterVertically,
  ) {
    Text("Count: $count", fontSize = 18.sp, fontWeight = FontWeight.Bold)
    Button(onClick = { count += 1 }) {
      Text("Increment")
    }
  }
}
```

\=== "SwiftUI"

```swift
import SwiftUI

struct Counter: View {
  @State private var count = 0

  var body: some View {
    HStack(spacing: 8) {
      Text("Count: \(count)")
        .font(.system(size: 18, weight: .bold))
      Button("Increment") {
        count += 1
      }
    }
  }
}
```

\=== "JSX"

```tsx
export function Counter() {
  const [count, setCount] = useState(0);

  return (
    <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
      <span style={{ fontSize: 18, fontWeight: 'bold' }}>Count: {count}</span>
      <button onClick={() => setCount((c) => c + 1)}>Increment</button>
    </div>
  );
}
```

\=== "Flutter"

```dart
import 'package:flutter/material.dart';

class Counter extends StatefulWidget {
  const Counter({super.key});

  @override
  State<Counter> createState() => _CounterState();
}

class _CounterState extends State<Counter> {
  int count = 0;

  @override
  Widget build(BuildContext context) {
    return Row(
      spacing: 8,
      crossAxisAlignment: CrossAxisAlignment.center,
      children: [
        Text(
          'Count: $count',
          style: const TextStyle(fontSize: 18, fontWeight: FontWeight.bold),
        ),
        ElevatedButton(
          onPressed: () => setState(() => count += 1),
          child: const Text('Increment'),
        ),
      ],
    );
  }
}
```

## Next steps

*   **[Quickstart](quickstart)**: Embed a live surface in an existing app,
    connect `aether mcp`, or scaffold a greenfield multiplatform app.
*   **[MCP server and CLI verification](mcp)**: Connect Aether's verification
    tools to a coding agent.
*   **[AI code generation](ai_codegen)**: Generate screens with semantic
    primitives or match design mocks with `inspect`, `fix`, and `fit`.
*   **[A2UI and live agent streaming](a2ui)**: Stream **A2UI** agent surfaces in
    real time across **Android, iOS, Web, and Flutter**.
*   **[Client SDKs](android)**: Embed an `AetherHost` into existing **Android,
    iOS, Web, and Flutter** apps.
