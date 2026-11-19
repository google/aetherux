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
title: "クイックスタート"
layout: "default"
---

Aether を導入すると、既存のアプリに生成 UI やサーバー駆動型の更新を追加したり、新しいマルチプラットフォーム アプリを開発したりできます。

*   **[既存アプリ内へのライブ サーフェスの埋め込み](#embed-live-surfaces-in-an-existing-app)**:
    **Android、iOS、Web、Flutter** の既存アプリ内に `AetherHost`
    をマウントし、[A2UI](a2ui) エージェント UI のストリーミングやサーバー駆動型サーフェスの無線（OTA）配信を行います。
*   **[グリーンフィールドのマルチプラットフォーム アプリのスキャフォールディング](#scaffold-a-greenfield-multiplatform-app)**:
    共有画面を一度記述し、ライブ ホットリロードとスマートフォン プレビューを使用して各プラットフォームでプレビューします。

どちらのワークフローでも、コーディング エージェントに [`aether mcp`](mcp) を接続することで、高速なヘッドレス検証を実行できます。

## Aether CLI のインストール

ビルド済みの AetherUX CLI とランタイム バイナリを GitHub から直接インストールします。

```bash
curl -fsSLO https://raw.githubusercontent.com/google/aetherux/main/install.sh
sh install.sh
```

ソースからビルドする場合は、リポジトリをクローンして `make doctor` と `make setup` を実行します。

```bash
git clone https://github.com/google/aetherux.git
cd aetherux
make doctor
make setup
```

`make doctor` コマンドは次のローカルツールを確認します。

*   **Python 3.9+**: アセットのバンドルと CLI オーケストレーション。
*   **Rust および Cargo 1.75+**: 純粋な Rust コンパイラ、ヘッドレス レンダラ、および HTTP/2 サーバー。
*   **Node.js 18+ または `esbuild`**: TypeScript および Web ランタイムのバンドル。
*   **Java 17+ JDK、Android SDK、Swift 5.9+、および Flutter SDK** *（任意）*: ネイティブのホスト
    バイナリをビルドする場合にのみ必要です。Compose、SwiftUI、JSX、および Flutter の画面は純粋な Rust でコンパイルされます。

### コーディング エージェントに `aether mcp` を接続する（任意）

コーディング エージェントの MCP 設定（たとえば `.mcp.json` や `~/.gemini/settings.json`）に
`aether mcp` を追加すると、エージェントが Aether
画面の検証、自動修正（`aether fix`）、ピクセルフィット（`aether fit`）、シミュレーションを実行できるようになります。

```json
{
  "mcpServers": {
    "aether": {
      "command": "aether",
      "args": ["mcp"]
    }
  }
}
```

ツールの完全なリファレンスについては、[MCP サーバーと CLI 検証](mcp)をご覧ください。

## 既存アプリにライブ サーフェスを埋め込む {#embed-live-surfaces-in-an-existing-app}

既存の任意の画面、カード、またはボトムシート内に Aether ホスト サーフェスをマウントすることで、無線（OTA）によるサーバー駆動型 UI
のレンダリングや、ライブの [A2UI](a2ui) エージェント レスポンスのストリーミングを行えます。

\=== "Android"

<!-- snippet: host -->

```kotlin
import androidx.compose.runtime.*
import com.google.aetherux.render.LayoutCache
import com.google.aetherux.render.RouteResolver
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.AetherHost
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.applyResolvedRoute

@Composable
fun PromoCardSlot(layoutCache: LayoutCache) {
  val viewport = remember { AetherHostState() }
  val stateStore = remember { StateStore() }

  DisposableEffect(Unit) {
    RouteResolver.resolveLocal("/promo_card", layoutCache)?.let { route ->
      applyResolvedRoute(route, viewport, stateStore, layoutCache)
    }
    onDispose {
      viewport.close()
      stateStore.close()
    }
  }

  AetherHost(
    viewportState = viewport,
    stateStore = stateStore,
    layoutCache = layoutCache,
  )
}
```

\=== "iOS"

<!-- snippet: host -->

```swift
import AetherUXSdk
import SwiftUI
import aether_client_core_shared

struct PromoCardSlot: View {
  @State private var viewport = AetherHostState()
  @State private var stateStore = StateStore()

  var body: some View {
    AetherHost(
      viewportState: viewport,
      stateStore: stateStore,
      trust: .hostOwned
    )
  }
}
```

\=== "Web"

<!-- snippet: host -->

```tsx
import { AetherHost } from '@aetherux/react';

export function PromoCardSlot() {
  return <AetherHost serverUrl="https://ui.example.com" route="/promo_card" />;
}
```

\=== "Flutter"

<!-- snippet: host -->

```dart
import 'package:aether_flutter/aether_flutter.dart';
import 'package:flutter/material.dart';

class PromoCardSlot extends StatelessWidget {
  const PromoCardSlot({super.key, required this.controller});
  final RuntimeController controller;

  @override
  Widget build(BuildContext context) {
    return AetherHost(controller: controller);
  }
}
```

双方向のホスト状態（`StateStore` や `StateBridge`）、`HostFunctionRegistry` コールバック、およびネイティブ
ビューの接続方法については、[Android](android)、[iOS](ios)、[Web](web)、および [Flutter](flutter)
の各統合ガイドをご覧ください。

## グリーンフィールドのマルチプラットフォーム アプリをスキャフォールディングする {#scaffold-a-greenfield-multiplatform-app}

グリーンフィールドのマルチプラットフォーム アプリ（または既存のホストアプリへ配信するルート用のローカル オーサリング
ワークベンチ）をスキャフォールディングするには、`--dialect=compose`、`--dialect=swiftui`、`--dialect=jsx`、または
`--dialect=flutter` を指定して `bin/aether init` を実行します。

```bash
bin/aether init my-app --dialect=compose
cd my-app
bin/aether dev
```

このコマンドは次のプロジェクト構成を作成します。

```text
my-app/
├── aether_app_config.json   # Application configuration and route mappings
├── AGENTS.md                # Preconfigured AI agent rules and .agents/skills/
├── src/
│   ├── index.kt             # Landing screen (.kt, .swift, .tsx, or .dart)
│   ├── components/          # Reusable UI components
│   └── styles/              # Design tokens (tokens.json, tokens.map.json)
└── dist/                    # Compiled routes, CSS, and client bundles
```

ブラウザで `http://localhost:8080/_aether` を開くと **Aether Studio**
が起動し、**Android、iOS、Web、Flutter** の並列プレビュー、ライブ Monaco エディタ、デザイントークン
インスペクタ、およびネットワーク タイムラインを利用できます。Android Studio や Xcode
を使わずにスマートフォンの実機でプレビューするには、Android または iOS の **AetherUX** コンパニオン アプリでターミナルの QR
コードをスキャンします。

## 最初の画面を編集する

`src/index.kt`（または
`src/index.swift`、`src/index.tsx`、`src/index.dart`）を開き、インタラクティブなカウンター画面を構築します。Compose、SwiftUI、Flutter
では標準のプラットフォーム インポートを使用し、JSX ではインポート不要のアンビエント `useState` を使用します。

\=== "Compose"

```kotlin
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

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
      Button(onClick = { likes += 1 }) {
        Text("Like Screen")
      }
    }
  }
}
```

\=== "SwiftUI"

```swift
import SwiftUI

struct HomeScreen: View {
  @State private var likes = 0

  var body: some View {
    VStack(spacing: 16) {
      Text("Hello Aether!")
        .font(.system(size: 24, weight: .bold))
        .foregroundStyle(Color(red: 15 / 255, green: 23 / 255, blue: 42 / 255))
      Text("Likes: \(likes)")
        .font(.system(size: 16))
        .foregroundStyle(Color(red: 100 / 255, green: 116 / 255, blue: 139 / 255))
      Button("Like Screen") {
        likes += 1
      }
      .buttonStyle(.borderedProminent)
    }
    .padding(24)
    .frame(maxWidth: .infinity, maxHeight: .infinity)
    .background(Color(red: 248 / 255, green: 250 / 255, blue: 252 / 255))
  }
}
```

\=== "JSX"

```tsx
export default function HomeScreen() {
  const [likes, setLikes] = useState(0);

  return (
    <div style={{ backgroundColor: '#F8FAFC', padding: 24, minHeight: '100%' }}>
      <div
        style={{
          display: 'flex',
          flexDirection: 'column',
          alignItems: 'center',
          gap: 16,
        }}
      >
        <h1 style={{ fontSize: 24, fontWeight: 'bold', color: '#0F172A', margin: 0 }}>
          Hello Aether!
        </h1>
        <p style={{ fontSize: 16, color: '#64748B', margin: 0 }}>
          Likes: {likes}
        </p>
        <button onClick={() => setLikes((n) => n + 1)}>Like Screen</button>
      </div>
    </div>
  );
}
```

\=== "Flutter"

```dart
import 'package:flutter/material.dart';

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

ファイルを保存すると、Aether Studio、モバイル コンパニオン アプリ、および接続されているシミュレータ全体で変更内容がホットリロードされます。

## スタンドアロンのグリーンフィールド パッケージをビルドする

次のコマンドを実行して、スタンドアロンのグリーンフィールド パッケージをビルドして起動します。

=== "Android"

```bash
make build-android
make run-android
```

=== "iOS"

```bash
make build-ios
make run-ios
```

\=== "Web"

```bash
bin/aether build --platform=web
make server
```

\=== "Flutter"

```bash
bin/aether build --platform=flutter
cd flutter && flutter run
```
