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
title: "概要"
sidebar_title: "概要"
layout: "default"
---

Aether は、高速なサーバー駆動型アップデートを提供する Android、iOS、ウェブ、Flutter 向けの AI ファーストなネイティブ UI
フレームワークです。既存のアプリ内にサーバー駆動型 UI サーフェスとして Aether を組み込むことも、Aether を使用してマルチスクリーン
アプリケーションを構築することもできます。

## コア アーキテクチャとメンタルモデル

*   **AI ファーストのオーサリング**:
    **Compose**（`--dialect=compose`、デフォルト）、**SwiftUI**（`--dialect=swiftui`）、**JSX**（`--dialect=jsx`）、**Flutter**（`--dialect=flutter`）はいずれも第一級のオーサリング言語であり、JVM
    や Xcode のオーバーヘッドなしで純粋な Rust によりサブミリ秒でコンパイルされます。
* **クロスプラットフォーム IR**: 画面は軽量かつコンパクトでプラットフォームに依存しない中間表現にコンパイルされ、W3C 標準のデザイントークンでスタイリングされます。
* **ネイティブ レンダリング**:
  - **Android**: 完全なユーザー補助（アクセシビリティ）を備えたネイティブ Jetpack Compose（`UiViewportCanvas`）。
  - **iOS および macOS**: 完全なユーザー補助を備えたネイティブ SwiftUI（`UiViewportCanvas`）。
  - **Web**: 軽量な JS ランタイムと完全なユーザー補助を備えたセマンティック HTML。
* **拡張性**: クロスプラットフォームの Aether プリミティブのみを組み合わせてカスタム コンポーネントを構築することも、ネイティブ ビュー プロトコル（`src/native_views/`）を介して各プラットフォーム向けに最適化された完全なカスタム ネイティブ コンポーネント（カスタムカード、マップ、動画プレーヤーなど）を自動フォールバック レンダリングとバージョン ゲーティング付きで登録することもできます。

## 仕組み

Compose、SwiftUI、JSX、または Flutter でコンポーネントを作成し、コンパクトなバイナリ UI
ペイロードにコンパイルして、ネイティブおよびウェブのクライアントに配信します。

## 対応プラットフォーム

サポートされているプラットフォーム、主なレンダラ、最小バージョンは以下のとおりです。

| プラットフォーム | 主なレンダラ | 最小バージョン |
| :--- | :--- | :--- |
| **Android** | Jetpack Compose | Android 8.0+ (API 26+), Compose 1.5+ |
| **iOS** | SwiftUI | iOS 15.0+ |
| **Web** | HTML と JavaScript | Chrome 90+, Safari 14+, Firefox 88+, Edge 90+ |

## 作成

Aether の画面は Compose（デフォルト）、SwiftUI、JSX、Flutter、または Markdown
で作成できます。選択したコードタブはすべてのドキュメント ページで保持されます。次の例は、Compose、SwiftUI、JSX、Flutter
で記述したインタラクティブなカウンター コンポーネントです。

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
import { Stack, Text, Button, useState } from 'aetherux';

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

## 次のステップ

* **[クイックスタート](quickstart)**: 5 分で最初の Aether プロジェクトを作成して実行します。
* **[AI コード生成と Design-to-Code](ai_codegen)**: CSS 不要のセマンティック コンポーネントで画面を生成したり、`bin/aether inspect` でデザインモックを変換したりします。
* **[A2UI による生成 UI](a2ui)**: [A2UI](https://a2ui.org) ペイロードを使用してマルチプラットフォームの生成 UI を構築・配信します。
* **[レイアウト プリミティブ](primitives)**: `Box`、`Stack`、`ScrollView` などのレイアウト コンテナについて学びます。
* **[状態とリアクティブ性](state)**: ローカル状態、クライアント ストレージ、サーバーデータの連携方法を理解します。
* **[クライアント SDK](android)**: 既存の Android、iOS、ウェブアプリに Aether を組み込みます。
