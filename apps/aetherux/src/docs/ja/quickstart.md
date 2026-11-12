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

5 分以内に Aether の利用を開始できます。このガイドでは、環境の確認、プロジェクトの雛形作成、開発サーバーの起動、および Android、iOS、ウェブでのライブ レイアウトのプレビュー方法を説明します。

## 環境のセットアップ

### スタンドアロン CLI のインストール

ビルド済みの AetherUX CLI とランタイム バイナリを GitHub から直接インストールします。

```bash
curl -fsSLO https://raw.githubusercontent.com/google/aetherux/main/install.sh
sh install.sh
```

### またはソースからビルド

リポジトリをクローンし、組み込みの診断コマンドを実行して、必要なコンパイラとランタイムがマシンにインストールされていることを確認します。

```bash
git clone https://github.com/google/aetherux.git
cd aetherux
make doctor
```

`make doctor` コマンドは次のツールを確認します。

* **Python 3.9+**: アセットのバンドルと CLI ツール。
* **Rust および Cargo 1.75+**: コア コンパイラ、レイアウト エンジン、サーバー。
* **Node.js 18+ または `esbuild`**: TypeScript およびウェブ ランタイムのバンドラ。
*   **Java 17+ JDK** *（任意）*: Android APK のビルドにのみ必要です。Compose 画面は JVM を使わずに純粋な
    Rust でコンパイルされます。
* **Swift 5.9+ および Android SDK** *（任意）*: ネイティブ モバイル ハーネス。

不足しているツールがある場合、`make doctor` はお使いのオペレーティング システム向けのインストール コマンドを表示します。

### ローカル依存関係のインストール

セットアップ ターゲットを実行して、ローカル依存関係をインストールし、CLI ラッパーを構成します。

```bash
make setup
```

## 開発サーバーの起動

ホットリロードを有効にしてローカル サーバーを起動します。

```bash
make dev
```

ブラウザで `http://localhost:8080/_aether` を開くと、インタラクティブなワークベンチである **Aether Studio** が起動し、次の機能を利用できます。

*   Android、iOS、ウェブ、Windows、Flutter 向けのマルチプラットフォーム プレビュー。
* ホットリロード対応のライブ コードエディタ。
* デザイントークン インスペクタとネットワーク タイムライン。

### スマートフォンでのプレビュー（QR コード）

スタンドアロンのモバイル バイナリをビルドする前に実機でアプリをテストするには、`make dev`（または
`bin/aether dev`）がターミナルに表示する QR コードを Android または iOS の **AetherUX** コンパニオン
アプリでスキャンします。コンパニオン アプリは分離された開発者セッションでプロジェクトを開き、Xcode や Android Studio
をインストールすることなく、本物の Jetpack Compose と SwiftUI をライブ ホットリロード付きで描画します。

開発用のウォッチャーなしで本番モードのサーバーを起動するには、次のコマンドを実行します。

```bash
make server
```

## プロジェクトの雛形作成

標準テンプレートから新しいアプリケーションを作成します（デフォルトのオーサリング言語は **Compose** `--dialect=compose`
です。SwiftUI、JSX、Flutter の場合は `--dialect=swiftui`、`--dialect=jsx`、または
`--dialect=flutter` を渡します）。

```bash
bin/aether init my-app
cd my-app
```

このコマンドは次のプロジェクト構成を作成します。

```text
my-app/
├── aether_app_config.json   # Application configuration and route mappings
├── src/
│   ├── index.kt             # Default landing screen (or index.swift / index.tsx / index.dart)
│   ├── components/          # Reusable UI components
│   └── styles/              # Design tokens (tokens.json, tokens.map.json)
└── dist/                    # Compiled routes, CSS, and Kotlin/Swift artifacts
```

## 最初の画面の作成

`src/index.kt`（または `src/index.swift` / `src/index.tsx` /
`src/index.dart`）を編集して、インタラクティブなカウンター画面を作成します。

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

ファイルを保存します。変更内容はブラウザと接続されているモバイル シミュレータに自動的に再読み込みされます。

## モバイル向けのビルド

次のコマンドを使用して、Android エミュレータまたは iOS シミュレータでプロジェクトをビルドして起動します。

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
