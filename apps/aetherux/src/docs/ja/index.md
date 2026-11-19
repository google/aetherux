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

Aether は、**Android、iOS、Web、Flutter** 向けのコンパイラ、ヘッドレス検証エンジン、およびクロスプラットフォーム レンダリング
ランタイムを備えた AI ファーストのネイティブ UI フレームワークです。

## Aether を導入する 2 つの方法

Aether を導入すると、既存のアプリに生成 UI やサーバー駆動型の更新を追加したり、新しいマルチプラットフォーム アプリを開発したりできます。

*   **既存アプリ内へのライブ サーフェスの埋め込み**: [Android](android)、[iOS](ios)、[Web](web)、または
    [Flutter](flutter) の既存の任意の画面、カード、ボトムシート内に `AetherHost`（または `<aether-host>`
    カスタム要素）をマウントします。`WebView` や Wasm ピクセル キャンバスではなく、ネイティブの Jetpack
    Compose、SwiftUI、セマンティック HTML、および Flutter ウィジェットで描画されるため、ライブの [A2UI](a2ui)
    エージェント レスポンスのストリーミングや無線（OTA）サーバー駆動型サーフェスの配信を実現できます。
*   **[グリーンフィールドのマルチプラットフォーム アプリ開発](quickstart)**: 共有画面を Compose、SwiftUI、JSX、または
    Flutter で一度記述し、オフライン バンドル、ローカリゼーション、および Server-Sent
    Events（SSE）によるライブ更新を備えたネイティブ アプリを **Android、iOS、Web、Flutter** 全体に出荷できます。

どちらのワークフローでも、[`bin/aether mcp`](mcp) を使用することで、コーディング エージェントは
Xcode、Gradle、ブラウザを起動することなく、高速なヘッドレス検証ループ（`inspect` → `validate` → `fix` → `fit`
→ `render` → `sim`）を実行できます。

## コア アーキテクチャ

*   **4 つのオーサリング言語**:
    **Compose**（`--dialect=compose`）、**SwiftUI**（`--dialect=swiftui`）、インポート不要の
    **JSX**（`--dialect=jsx`）、および **Flutter**（`--dialect=flutter`）はいずれも、JVM や
    Xcode デーモンのオーバーヘッドなしで高速にコンパイルされ、まったく同じクロスプラットフォーム表現になります。
*   **UI レイアウト ツリー**: 画面は、リアクティブなデータ バインディング、W3C デザイントークン、および増分 UI 更新を備えた決定論的な
    UI レイアウト ツリーにコンパイルされます。
*   **プラットフォーム ネイティブのレンダリング**:
    *   **Android**: TalkBack ユーザー補助（アクセシビリティ）に完全対応したネイティブ Jetpack
        Compose（`AetherHost`）。
    *   **iOS**: VoiceOver ユーザー補助に完全対応したネイティブ SwiftUI（`AetherHost`）。
    *   **Web**: 軽量な Direct-DOM JavaScript ランタイムと完全なユーザー補助を備えた、サーバーサイド
        レンダリングによるセマンティック HTML。
    *   **Flutter**: Dart FFI を介した完全なユーザー補助対応のネイティブ Flutter
        ウィジェット（`AetherHost`）。
*   **拡張可能なホスト連携**: 型付きの[ホスト関数](host_functions)の登録、`useTool` による AI
    エージェントへの画面アクションの公開、[MCP App](mcp)
    の埋め込み、またはプラットフォーム固有の[ネイティブ ビュー](native_views)（地図、Lottie アニメーション、3D
    シーンなど）の自動フォールバック レンダリングおよびバージョン ゲーティング付きマウントが可能です。

## 対応プラットフォーム

次の表に、サポートされているプラットフォーム、主なレンダラ、および最小ランタイム バージョンを示します。

| プラットフォーム    | 主なレンダラ                       | 最小バージョン                         |
| :---------- | :--------------------------- | :------------------------------ |
| **Android** | Jetpack Compose              | Android 8.0+ (API 26+), Compose |
:             :                              : 1.5+                            :
| **iOS**     | SwiftUI                      | iOS 15.0+                       |
| **Web**     | HTML と Direct-DOM JavaScript | Chrome 90+, Safari 14+, Firefox |
:             :                              : 88+, Edge 90+                   :
| **Flutter** | Flutter ウィジェットと Rust FFI     | Flutter 3.19+, Dart 3.3+        |

## 好みの言語でオーサリングする

**Compose**、**SwiftUI**、**JSX**、**Flutter**、**Markdown**、および **A2UI**
はすべて同じ中間表現にコンパイルされ、選択したコードタブはドキュメント ページ間で保持されます。Compose、SwiftUI、Flutter
では標準のプラットフォーム インポートを使用し、JSX では最初からインポート不要のアンビエント フックとプリミティブを利用できます。

次の例は、インタラクティブなカウンター コンポーネントを示しています。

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

## 次のステップ

*   **[クイックスタート](quickstart)**: 既存アプリへのライブ サーフェスの埋め込み、`aether mcp`
    の接続、またはグリーンフィールドのマルチプラットフォーム アプリのスキャフォールディングを行います。
*   **[MCP サーバーと CLI 検証](mcp)**: Aether の検証ツールをコーディング エージェントに接続します。
*   **[AI コード生成](ai_codegen)**: セマンティック プリミティブで画面を生成したり、`inspect`、`fix`、`fit`
    でデザインモックに適合させたりします。
*   **[A2UI とライブ エージェント ストリーミング](a2ui)**: **A2UI** エージェント サーフェスを
    **Android、iOS、Web、Flutter** 全体でリアルタイムにストリーミングします。
*   **[クライアント SDK](android)**: 既存の **Android、iOS、Web、Flutter** アプリに `AetherHost`
    を埋め込みます。
