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

Aether is an AI-First Native UI framework for Android, iOS, Web and Flutter that
delivers fast, server-driven updates. You can embed Aether as a server-driven UI
surface inside an existing app, or use Aether to build a multiscreen
application.

## Core architecture and mental model

*   **AI-first authoring**: **Compose** (`--dialect=compose`, the default),
    **SwiftUI** (`--dialect=swiftui`), **JSX** (`--dialect=jsx`), and
    **Flutter** (`--dialect=flutter`) are first-class authoring dialects that
    all compile in sub-millisecond pure Rust with zero JVM or Xcode daemon
    overhead into the exact same cross-platform representation.
* **Cross-platform IR**: Screens compile into a lightweight, compact, platform-independent intermediate representation, styled with W3C-standard design tokens.
* **Native rendering**:
    - **Android**: Native Jetpack Compose (`UiViewportCanvas`) with full accessibility.
    - **iOS**: Native SwiftUI (`UiViewportCanvas`) with full accessibility.
    - **Web**: Semantic HTML with a lightweight JS runtime and full accessibility.
    -   **Flutter**: Native Flutter widgets (`UiViewportCanvas`) with full
        accessibility.
* **Extensibility**: Build custom components purely out of cross-platform Aether primitives, or register fully custom native components (such as a custom card, map, or video player optimized for each platform) via the Native Views protocol (`src/native_views/`) with automatic fallback rendering and version gating.

## How it works

You author components in Compose, SwiftUI, JSX, or Flutter, compile them into a
compact binary UI payload, and stream them to native and web clients.

## Target platforms

The following table lists the supported platforms, primary renderers, and minimum versions:

| Platform | Primary renderer | Minimum version |
| :--- | :--- | :--- |
| **Android** | Jetpack Compose | Android 8.0+ (API 26+), Compose 1.5+ |
| **iOS** | SwiftUI | iOS 15.0+ |
| **Web** | HTML and JavaScript | Chrome 90+, Safari 14+, Firefox 88+, Edge 90+ |
| **Flutter** | Flutter Widgets + Rust FFI | Flutter 3.19+, Dart 3.3+ |

## Authoring

**Compose** (the default), **SwiftUI**, **JSX**, **Flutter**, and **Markdown**
all compile to the exact same intermediate representation. Your selected code
tab persists across documentation pages. The following example shows an
interactive counter component written in Compose, SwiftUI, JSX, and Flutter:

\=== "Compose"

```kotlin
import androidx.compose.runtime.*
import com.google.aetherux.dsl.*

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

@Screen(title: "Counter")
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

```jsx
import { Stack, Text, Button, useState } from 'aether';

export function Counter() {
  const [count, setCount] = useState(0);

  return (
    <Stack direction="horizontal" spacing={8} alignment="center">
      <Text style={{ fontSize: 18, fontWeight: "bold" }}>Count: {count}</Text>
      <Button title="Increment" onClick={() => setCount(c => c + 1)} />
    </Stack>
  );
}
```

\=== "Flutter"

```dart
import 'package:flutter/material.dart';
import 'package:aether_flutter/aether_flutter.dart';

@Screen(title: 'Counter')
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

* **[Quickstart](quickstart)**: Create and run your first Aether project in five minutes.
*   **[AI code generation and design-to-code](ai_codegen)**: Generate screens
    with zero-CSS semantic components or translate mockups with
    `bin/aether inspect`.
*   **[Generative UI with A2UI](a2ui)**: Compile `.a2ui` and `.a2ui.jsonl` agent
    payloads into native multi-platform UI.
* **[Layout primitives](primitives)**: Explore layout containers like `Box`, `Stack`, and `ScrollView`.
* **[State and reactivity](state)**: Learn how local state, client storage, and server data work together.
* **[Client SDKs](android)**: Embed Aether into existing Android, iOS, Web, Windows, or Flutter apps.
