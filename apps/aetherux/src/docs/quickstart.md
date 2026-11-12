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
title: "Quickstart"
layout: "default"
---

Get up and running with Aether in under five minutes. This guide shows you how to verify your environment, scaffold a project, run the development server, and preview live layouts on Android, iOS, Web, Windows, and Flutter.

## Set up your environment

### Install the standalone CLI

Install the prebuilt AetherUX CLI and runtime binaries directly from GitHub:

```bash
curl -fsSLO https://raw.githubusercontent.com/google/aetherux/main/install.sh
sh install.sh
```

### Or build from source

Clone the repository and run the built-in diagnostic command to verify that the required compilers and runtimes are installed on your machine:

```bash
git clone https://github.com/google/aetherux.git
cd aetherux
make doctor
```

The `make doctor` command checks the following tools:

* **Python 3.9+**: Asset bundling and CLI tooling.
* **Rust and Cargo 1.75+**: Core compilers, layout engine, and server.
* **Node.js 18+ or `esbuild`**: TypeScript and Web runtime bundler.
*   **Java 17+ JDK** *(optional)*: Only needed for Android APK builds; Compose
    screens compile in pure Rust without a JVM.
* **Android SDK, Swift 5.9+, .NET 8 / Windows App SDK, and Flutter SDK** *(optional)*: Native platform harnesses.

If a tool is missing, `make doctor` prints installation commands for your operating system.

### Install local dependencies

Run the setup target to install local dependencies and configure CLI wrappers:

```bash
make setup
```

## Start the development server

Start the local server with hot reloading enabled:

```bash
make dev
```

Open `http://localhost:8080/_aether` in your browser to launch **Aether Studio**, the interactive workbench featuring:

* Multi-platform previews for Android, iOS, Web, Windows, and Flutter.
* A live code editor with hot reload.
* A design token inspector and network timeline.

### Preview on your phone (QR code)

To test your app on a physical phone before building a standalone mobile binary,
scan the QR code printed in your terminal by `make dev` (or `bin/aether dev`)
using the **AetherUX** companion app on Android or iOS. The companion app opens
your project in an isolated developer session and renders real Jetpack Compose
and SwiftUI with live hot reload—no Xcode or Android Studio required.

To start the server in production mode without development watchers, run the following command:

```bash
make server
```

## Scaffold a project

**Compose** (`--dialect=compose`) is Aether's default authoring dialect when
`--dialect` is omitted. You can also scaffold with **SwiftUI**
(`--dialect=swiftui`), **JSX** (`--dialect=jsx`), or **Flutter**
(`--dialect=flutter`)—all four dialects compile in sub-millisecond pure Rust to
the same cross-platform UI bundle.

Create a new application from the standard template:

```bash
bin/aether init my-app
cd my-app
```

This command creates the following project layout:

```text
my-app/
├── aether_app_config.json   # Application configuration and route mappings
├── src/
│   ├── index.kt             # Default landing screen (or index.swift / index.tsx / index.dart)
│   ├── components/          # Reusable UI components
│   └── styles/              # Design tokens (tokens.json, tokens.map.json)
└── dist/                    # Compiled routes, CSS, and native client artifacts
```

## Create your first screen

Edit `src/index.kt` (or `src/index.swift`, `src/index.tsx`, or `src/index.dart`
if you scaffolded with `--dialect=swiftui`, `--dialect=jsx`, or
`--dialect=flutter`) to build an interactive counter screen:

\=== "Compose"

```kotlin
import androidx.compose.runtime.*
import com.google.aetherux.dsl.*

@Screen(title = "Home")
@Composable
fun HomeScreen() {
  var likes by remember { mutableStateOf(0) }

  Box(
    modifier = Modifier
      .background(Color(0xFFF8FAFC))
      .padding(24.dp)
      .fillMaxHeight()
  ) {
    Column(
      verticalArrangement = Arrangement.spacedBy(16.dp),
      horizontalAlignment = Alignment.CenterHorizontally,
    ) {
      Text(
        "Hello Aether!",
        fontSize = 24.sp,
        fontWeight = FontWeight.Bold,
        color = Color(0xFF0F172A),
      )
      Text(
        "Likes: $likes",
        fontSize = 16.sp,
        color = Color(0xFF64748B),
      )
      Button(
        variant = ComponentVariant.Primary,
        onClick = { likes += 1 },
      ) {
        Text("Like Screen")
      }
    }
  }
}
```

\=== "SwiftUI"

```swift
import SwiftUI

@Screen(title: "Home")
struct HomeScreen: View {
  @State private var likes = 0

  var body: some View {
    VStack(spacing: 16) {
      Text("Hello Aether!")
        .font(.system(size: 24, weight: .bold))
        .foregroundStyle(Color(hex: 0x0F172A))
      Text("Likes: \(likes)")
        .font(.system(size: 16))
        .foregroundStyle(Color(hex: 0x64748B))
      Button("Like Screen") {
        likes += 1
      }
      .buttonStyle(.borderedProminent)
    }
    .padding(24)
    .frame(maxWidth: .infinity, maxHeight: .infinity)
    .background(Color(hex: 0xF8FAFC))
  }
}
```

\=== "JSX"

```jsx
import { Box, Stack, Text, Button, useState } from 'aetherux';

export default function HomeScreen() {
  const [likes, setLikes] = useState(0);

  return (
    <Box style={{ backgroundColor: "#F8FAFC", padding: 24, minHeight: "100%" }}>
      <Stack direction="vertical" spacing={16} alignment="center">
        <Text style={{ fontSize: 24, fontWeight: "bold", color: "#0F172A" }}>
          Hello Aether!
        </Text>
        <Text style={{ fontSize: 16, color: "#64748B" }}>
          Likes: {likes}
        </Text>
        <Button
          variant="primary"
          onClick={() => setLikes(likes + 1)}
        >
          Like Screen
        </Button>
      </Stack>
    </Box>
  );
}
```

\=== "Flutter"

```dart
import 'package:flutter/material.dart';
import 'package:aether_flutter/aether_flutter.dart';

@Screen(title: 'Home')
class HomeScreen extends StatefulWidget {
  const HomeScreen({super.key});

  @override
  State<HomeScreen> createState() => _HomeScreenState();
}

class _HomeScreenState extends State<HomeScreen> {
  int likes = 0;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.all(24),
      color: const Color(0xFFF8FAFC),
      child: Column(
        spacing: 16,
        crossAxisAlignment: CrossAxisAlignment.center,
        children: [
          const Text(
            'Hello Aether!',
            style: TextStyle(
              fontSize: 24,
              fontWeight: FontWeight.bold,
              color: Color(0xFF0F172A),
            ),
          ),
          Text(
            'Likes: $likes',
            style: const TextStyle(fontSize: 16, color: Color(0xFF64748B)),
          ),
          ElevatedButton(
            onPressed: () => setState(() => likes += 1),
            child: const Text('Like Screen'),
          ),
        ],
      ),
    );
  }
}
```

Save the file. Your changes automatically reload in the browser, in the AetherUX
mobile companion app, and in connected mobile simulators.

## Build for native clients

Use the following commands to build and launch your project on your target platform:

=== "Android"

```bash
# 1. Compile layouts and build the Android debug APK
make build-android

# 2. Launch on an Android emulator or connected device with hot reload
make run-android
```

=== "iOS"

```bash
# 1. Compile layouts and build the iOS SwiftUI harness
make build-ios

# 2. Launch on the iOS Simulator with hot reload
make run-ios
```

=== "Flutter"

```bash
# 1. Compile layouts and stage the Flutter package
bin/aether build --platform=flutter

# 2. Launch with the Flutter CLI
cd flutter && flutter run
```
