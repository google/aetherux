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
title: "Flutter に埋め込む"
sidebar_title: "Flutter"
description: "package:aether_flutter をインストールし、既存の Flutter ウィジェットツリー内にネイティブの A2UI やサーバー駆動型サーフェスを埋め込む方法を説明します。"
layout: "default"
---

`package:aether_flutter` をインストールすると、任意の Flutter
ウィジェットツリー内にライブの A2UI やサーバー駆動型サーフェスを
埋め込めます。この SDK は、`dart:ffi` を介して共有 Rust コアと
連携するネイティブの Flutter ウィジェットを描画します。

## 始める前に

*   **Flutter SDK**: 3.32 以降。
*   **Dart SDK**: 3.6 以降。

## パッケージのインストール

`pubspec.yaml` に Git 依存関係として `aether_flutter` を
追加します。

```yaml
dependencies:
  aether_flutter:
    git:
      url: https://github.com/google/aetherux.git
      path: client/flutter/sdk
      ref: main
```

`flutter pub get` を実行してパッケージを取得します。ローカルに
チェックアウトしたリポジトリにリンクする場合は、`git:` を
`path: ../aetherux/client/flutter/sdk` に置き換えてください。

宣言型の Flutter SDK を既存の Flutter アプリに追加した場合の
圧縮サイズは `2.4 MB`（スクリプト付きルート用に組み込み
JavaScript エンジンをバンドルする場合は `4.0 MB`）です。詳しい
内訳については、[Aether を選ぶ理由](why#runtime-cost)を
ご覧ください。

## `AetherHost` の埋め込み

`RuntimeController` を作成してコンパイル済みのレイアウトバイトを
読み込み、共有状態とホスト コールバック用の `StateBridge` を接続
して、ウィジェットツリーに `AetherHost` をマウントします。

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

## 状態、ホスト関数、エージェント ツールの連携

*   **双方向の状態同期（`StateBridge`）**: `setInt`、`setString`、
    または `setBool` で埋め込みサーフェスに Dart の値を反映し、
    ページ全体を再ビルドすることなくサーフェスの変更を
    サブスクライブできます。
*   **ホスト コールバック**: `registerHostFunction` で非同期の
    Dart ハンドラを登録すると、レイアウトから
    `Aether.host("...")` を介してホストのナビゲーションや
    プラットフォーム プラグインを呼び出せます。詳しくは
    [ホスト関数](host_functions)をご覧ください。
*   **エージェント ツール**: `useTool` で登録された画面
    アクションを、`AgentToolBridge` を通じてホスト側の
    エージェントに公開します。
*   **確実なリソース破棄**: `State.dispose()` 内で
    `_bridge.dispose()` と `_controller.dispose()` を呼び出し、
    Rust FFI ハンドルを即座に解放します。

## トラブルシューティング

*   **統合ランタイムログ**: 開発中、Flutter SDK は未捕捉の Dart
    エラーや FFI レイアウトエラーを `aether dev` に転送します。
    Studio の **Console** タブで確認するか、
    `aether logs --source flutter` を実行してください。
*   **FFI ライブラリの読み込み**:
    `aether doctor --platform=flutter` を実行し、Dart の
    ネイティブ アセットと共有 Rust コアライブラリが
    ステージングされていることを確認します。

## 次のステップ

*   [ライブ A2UI サーフェスをストリーミングする](a2ui)で、
    エージェントのライブレスポンスを `AetherHost` に
    ストリーミングする。
*   [アプリを作成してプレビューする](multiplatform_apps)で、
    スタンドアロンの Flutter ターゲットをビルドしてリリースする。
*   [`client/flutter/README.md`](https://github.com/google/aetherux/blob/main/client/flutter/README.md)
    で Flutter ランタイムの内部構造を確認する。
