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
title: "ホスト関数"
layout: "default"
---

**ホスト関数**とは、デバイス上（ウェブではページ内）で動作し、レイアウトから名前で呼び出せるアプリ側のコードです。組み込みのデバイス API
では提供されていない処理（アプリ独自の設定画面を開く、アナリティクス SDK にイベントを渡す、ネイティブ
コードだけが保持している値を読み取るなど）が必要な場合に使用します。

レイアウトからは `Aether.host(id, args?)` でホスト関数を呼び出します。

\=== "Compose"

```kotlin
Button(onClick = { Aether.host("acme.openSettings") }) { Text("Settings") }
Button(onClick = { Aether.host("acme.logEvent", "name" to "opened") }) { Text("Log") }
```

\=== "SwiftUI"

```swift
HStack(spacing: 8) {
  Button("Settings") {
    Aether.host("acme.openSettings")
  }
  Button("Log") {
    Aether.host("acme.logEvent", ["name": "opened"])
  }
}
```

\=== "JSX"

```tsx
<Button onClick={() => Aether.host('acme.openSettings')}>Settings</Button>
<Button onClick={() => Aether.host('acme.logEvent', {name: 'opened'})}>Log</Button>
```

\=== "Flutter"

```dart
Row(
  spacing: 8,
  children: [
    ElevatedButton(
      onPressed: () =>
          const MethodChannel('aether/host').invokeMethod('acme.openSettings'),
      child: const Text('Settings'),
    ),
    ElevatedButton(
      onPressed: () => const MethodChannel('aether/host')
          .invokeMethod('acme.logEvent', {'name': 'opened'}),
      child: const Text('Log'),
    ),
  ],
)
```

ID
は文字列リテラルでなければなりません。これにより、レイアウトが到達できるすべての関数がソースコード上で明示されます。引数の値はステートを参照でき、コマンド実行時に評価されます。

4 つのコンパイラはすべて、`router.push` と同様に各呼び出しをハンドラ内の `INVOKE_HOST_FUNCTION`
コマンドへと変換します。各プラットフォームはその ID で登録されている処理を実行し、未登録のプラットフォームでは呼び出しをログに記録してスキップするため、1
つのレイアウトがあらゆるプラットフォームでそのまま動作します。

## シンプルな方法: `src/host_functions/`

必要なプラットフォームごとに最大 3 つのファイルをアプリに配置します。`bin/aether build` が生成アプリおよびウェブ
ビルドへそれらを組み込み、各プラットフォームの起動時に自動登録します。Android や iOS のプロジェクトを個別に開く必要はありません。

```text
src/host_functions/
├── android.kt   # optional
├── ios.swift    # optional
└── web.ts       # optional
```

### Android: `android.kt`

<!-- snippet: host -->

```kotlin
package com.google.aetherux.app.host

import android.content.Context
import com.google.aetherux.render.HostFunctionRegistry

object AppHostFunctions {
  fun registerAll(app: Context) {
    HostFunctionRegistry.register("acme.openSettings") { call ->
      // call.args, call.payload and call.event; return a StateDelta's bytes, or null.
      null
    }
  }
}
```

ビルド時にこのファイルは Android アプリの `com/google/aetherux/app/host/AppHostFunctions.kt`
としてコピーされ、最初のレイアウトを描画する前に `AppHostFunctions.registerAll(applicationContext)` が 1
度呼び出されます。

### iOS: `ios.swift`

<!-- snippet: host -->

```swift
import AetherUXSdk

enum AppHostFunctions {
  static func registerAll() {
    HostFunctionRegistry.shared.register("acme.openSettings") { call in
      nil  // or a serialized StateDelta
    }
  }
}
```

ビルド時にこのファイルは iOS アプリの `Sources/Host/` にコピーされ、起動時に
`AppHostFunctions.registerAll()` が呼び出されます。

対応するファイルが存在しないプラットフォームでは、空の `registerAll` が自動生成されます。

### Web: `web.ts`

```ts
import type {HostFunctions} from 'aether/host';

function track(name: string) {
  console.log('event', name);
}

export default {
  'acme.openSettings': {run: () => { location.assign('/settings'); }},
  'acme.logEvent': {allowUntrusted: true, run: ({args}) => track(String(args['name']))},
} satisfies HostFunctions;
```

デフォルト エクスポートで各 ID を `run(call, event?)` 関数にマッピングします。関数は適用するステート デルタ（またはその
Promise）を返すことができます。

バンドラは TypeScript の型情報を除去し、`/_aether/scripts/host_functions.<hash>.js`
として出力します。フルページ表示ではランタイムの後に読み込まれ、ページ起動前にすべてのエントリが登録されます。このファイルは外部モジュールをバンドルせず単独で配信されるため、`import type`
以外のインポートは使用できません。ヘルパー関数は同じファイル内に記述してください。値のインポート、複数のエクスポート、または `enum`
のような実行時コードを持つ TypeScript
構文が含まれている場合、バンドラはビルドを失敗させます（この検査がないと、関数が暗黙的に欠落し、ユーザーがタップした時点で初めて失敗するためです）。

信頼されていないルートはサンドボックス フレーム内で実行され、このスクリプトを読み込むことはありません。

## 手動での登録: 独自のコードから登録する

SDK
を既存アプリに埋め込む場合や生成ハーネスをカスタマイズする場合は、任意の場所からレジストリを直接呼び出せます。フォルダの作成は不要で、両方の方法を併用することも可能です。

| プラットフォーム | 呼び出し                                      |
| -------- | ----------------------------------------- |
| Android  | `HostFunctionRegistry.register(id,        |
:          : allowUntrusted) { call -> … }`            :
| iOS      | `HostFunctionRegistry.shared.register(id, |
:          : allowUntrusted\:) { call in … }`          :
| Web      | `Aether.host.register(id, (call, event)   |
:          : => …, {allowUntrusted})`                  :
| Windows  | `HostFunctionRegistry.Shared.Register(id, |
:          : call => …, allowUntrusted)`               :
| Flutter  | `HostFunctionRegistry.register(id,        |
:          : (instanceId, args, payload, type) async   :
:          : => …, allowUntrusted\: …)`                :

## 信頼モデル

*   **デフォルトでは信頼されたルートのみ。** ホスト関数はアプリの権限でアプリ
    コードを実行するため、クライアントが信頼を保証できないルートからは呼び出せません。
*   **`allowUntrusted` で関数単位にオプトイン。**
    フラグはすべてのプラットフォームで共通です。信頼されていないルート用の別ファイルは存在しないため、レイアウトが呼び出せるすべての関数を 1
    つのファイルで一覧できます。
*   **開発者ホストのセッションからは常に拒否。** `allowUntrusted`
    が許可するのは、あくまで*自身のアプリ*内の信頼されていないルートです。開発者ホストのセッション内で開かれた別オリジンのアプリは、信頼設定にかかわらずホスト側の関数を一切呼び出せません（Android
    と iOS は呼び出しを拒否し、ウェブにはホスト セッションがありません）。
*   **`aether.*` の ID は予約済み。** 生成アプリ自身が提供する組み込み関数用です。独自の関数には `acme.*`
    などのプレフィックスを付けてください。
*   **引数はレイアウト由来のデータ。** 外部入力と同様に必ず検証してください。

## 組み込みホスト関数

ID                            | 対象                                                | 動作
----------------------------- | ------------------------------------------------- | ---
`aether.devHost.resetOrigins` | Android および iOS の開発者ホスト（`"app_kind": "dev_host"`） | 記憶された「信頼済み / 未信頼として開く」の選択と権限の回答をすべて消去し、開いているセッションを閉じます。

AetherUX ランチャーの **Recent layouts** にある **Clear** ボタンは、最近のアプリ一覧を消去した後に
`aether.devHost.resetOrigins` を呼び出します。ウェブではこの ID に何も登録されていないため、呼び出しは何も行いません。
