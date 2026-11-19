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
title: "Flutter との統合"
sidebar_title: "Flutter との統合"
layout: "default"
---

Aether は、`dart:ffi` を介して共有 Rust コアを基盤とするオプトイン方式の Flutter クライアント
SDK（`package:aether_flutter`）を提供し、オフライン アセットのバンドルと Server-Sent Events（SSE）によるライブ
ホットリロードをサポートしています。既存の Flutter アプリ内に無線（OTA）サーバー駆動型サーフェスや [A2UI](a2ui) サーフェスとして
`AetherHost` を埋め込むことも、Android、iOS、ウェブと並べてスタンドアロンの Flutter
ターゲットをスキャフォールディングして出荷することもできます。

> [!TIP] Flutter をクライアント ランタイムのターゲットにするだけでなく、既存の Flutter コードベースを持つチームは
> `bin/aether init my-app --dialect=flutter` または
> `bin/aether migrate <src> --from=flutter`
> を実行することで、Dart（`package:flutter/material.dart` を使用した `StatelessWidget` および
> `StatefulWidget`）でクロスプラットフォームの Aether 画面を直接作成できます。すべての `.dart`
> ルートは、**Android、iOS、ウェブ、Flutter** 全体で同じネイティブ UI および SSR HTML ペイロードにコンパイルされます。

## 既存の Flutter アプリに `AetherHost` を埋め込む

既存の任意の Flutter ウィジェット ツリー内に `AetherHost` を埋め込むことで、コンパイル済みレイアウトやストリーミング A2UI
エージェント カードをレンダリングし、`StateBridge` を介してホストアプリと状態やコールバックを共有できます。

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
          // Trigger native Flutter checkout flow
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

## グリーンフィールド Flutter ターゲットのスキャフォールディングとビルド

グリーンフィールド（新規アプリ構築）のマルチプラットフォーム アプリにおいて、Flutter はオプトイン方式のターゲット
プラットフォームです。`aether_app_config.json` の `"platforms"` 配列に `"flutter"` を追加するか、CLI に
`--platform=flutter` を渡します。

```bash
# 1. Scaffold a project with Flutter enabled
bin/aether init my-app --platform=flutter

# 2. Compile layouts and stage the Flutter package in apps/my-app/flutter/
bin/aether build my-app --platform=flutter

# 3. Verify Flutter toolchain prerequisites (Flutter SDK, Dart FFI)
bin/aether doctor --platform=flutter
```

ビルド中、ツールチェーンは次の 4 つのステップを自動的に実行します。

1.  Compose、SwiftUI、JSX、および Flutter（`.dart`）の画面を事前コンパイルされたバイナリ UI
    レイアウトにコンパイルします。
2.  事前コンパイルされたバンドル、デザイントークン、初期シード状態を `flutter/assets/aether/` にステージングします。
3.  `aether_app_config.json` からルート メタデータとネットワーク設定を含む
    `flutter/lib/aether_bundle.dart` を生成します。
4.  アプリのネイティブ ビュー パッケージを解決し、`pubspec_deps` を `pubspec.yaml` にマージしたうえで、パッケージ
    マニフェストから `flutter/lib/native/native_views_registry.dart` を生成します。

### 起動ライフサイクル

次の図は、起動時に Flutter クライアントがどのように初期化されるかを示しています。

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

1.  **オフライン コールド スタート**: 起動すると、`AppScreen` は Flutter
    アセット（`assets/aether/`）からバンドル済みレイアウトを直接読み込み、ネットワーク
    レスポンスを待たずに最初のフレームをローカルでレンダリングします。
2.  **ライブ更新ストリーム（SSE）**: 開発モードでは、`SseClient` が
    `/_aether/api/v1/subscribe?platform=flutter` に接続し、ファイルを編集するたびにリアルタイムの UI
    更新と状態デルタを受信します。

### ネットワークとブランディングの設定

Flutter のビルド パイプラインは、プロジェクトのネットワーク設定とブランディング設定を `aether_app_config.json`
から直接読み取ります。

*   **ネットワーク設定**: `aether_app_config.json` の `server` ブロックでホストとポートを設定します。ステージング
    スクリプトはエンドポイント設定を `lib/aether_bundle.dart` に書き込みます。

    ```json
    {
      "host": "127.0.0.1",
      "port": 8080,
      "subscribe_path": "/_aether/api/v1/subscribe",
      "default_route": "/index",
      "client_version": "v1"
    }
    ```

*   **アプリのブランディング**: ビルドスクリプトは `aether_app_config.json` の `"name"` プロパティから
    `AppBundle` と `pubspec.yaml` のアプリタイトルを設定します。

## 開発中の実行

### 開発サーバーの起動

開発中に SSE によるライブ ホットリロードを有効にするには、Aether 開発サーバーを起動します。

```bash
bin/aether dev --app=my-app
```

### Flutter CLI での実行

ステージングされた Flutter ディレクトリに移動し、ターゲット デバイス上で起動します。

```bash
cd apps/my-app/flutter
flutter run
```

## ランタイム エラーとログの確認

開発中、Flutter SDK は未捕捉の Dart エラーや FFI レイアウト エラーを捕捉し、開発サーバーに転送します。

*   **クラッシュ レポート**: 未捕捉のランタイム エラー、レイアウトのアタッチ エラー、ネットワーク障害を捕捉します。
*   **統合ログ**: 捕捉された Flutter のエラーは Studio の **Console** タブに表示され、ターミナルから
    `bin/aether logs --source flutter` でクエリを実行できます。
