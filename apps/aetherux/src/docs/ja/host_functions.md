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
sidebar_title: "ホスト関数"
description: "Aether.host と HostFunctionRegistry を使用して、Aether レイアウトから Kotlin、Swift、TypeScript、Dart のネイティブ ホスト コールバックを呼び出す方法を説明します。"
layout: "default"
---

`Aether.host(id, args?)` を使用すると、任意のレイアウトから名前を
指定してネイティブまたはホストページのアプリコードを呼び出せます。
ネイティブの決済シートの表示、アナリティクス SDK の実行、ホスト
専用の状態の読み取りなど、組み込みの[デバイス API](device) を
超えるアプリ固有のロジックが画面で必要な場合にホスト関数を使用
します。

## レイアウトからホスト関数を呼び出す

静的な文字列リテラルの `id`（`acme.*` などの独自の名前空間
プレフィックスを使用してください。`aether.*` は予約済みです）と、
任意のリアクティブ引数を渡します。

=== "Compose"

```kotlin
Button(onClick = { Aether.host("acme.openSettings") }) { Text("Settings") }
Button(onClick = { Aether.host("acme.logEvent", "name" to "opened") }) { Text("Log") }
```

=== "SwiftUI"

```swift
HStack(spacing: 8) {
  Button("Settings") { Aether.host("acme.openSettings") }
  Button("Log") { Aether.host("acme.logEvent", ["name": "opened"]) }
}
```

=== "JSX"

```tsx
<Button onClick={() => Aether.host("acme.openSettings")}>Settings</Button>
<Button onClick={() => Aether.host("acme.logEvent", { name: "opened" })}>Log</Button>
```

=== "Flutter"

```dart
ElevatedButton(
  onPressed: () => const MethodChannel('aether/host')
      .invokeMethod('acme.logEvent', {'name': 'opened'}),
  child: const Text('Log'),
)
```

各呼び出しは `INVOKE_HOST_FUNCTION` コマンドにコンパイルされます。
プラットフォーム側で `id` に対応するハンドラが登録されていない
場合は、呼び出しをログに記録して安全にスキップします。

### スクリプトから戻り値を待機する

非同期スクリプト ハンドラ内では、`await Aether.host(id, args?)` はハンドラの
JSON 結果で解決される `Promise` を返します（ハンドラが未登録の場合、値を返さない
場合、または `null` を返す場合は `undefined`）。ネイティブ クライアントでは、
ハンドラが返した `StateDelta` は `Promise` が解決される前に適用され、シリアライズ
された `args` と `resultJson` の上限はいずれも 256 KiB UTF-8 です（`functionId` の
上限は 256 バイト UTF-8）。信頼されていないルートから `allowUntrusted = false` の
関数や予約済みの `aether.*` ID を呼び出した場合、および MCP App ゲストから
`callTool` 以外のホスト関数を呼び出した場合は `SecurityError` で拒否されます。

## `src/host_functions/` でのハンドラ登録

スタンドアロンの Aether アプリでは、任意のハンドラ ファイルを
`src/host_functions/`（`android.kt`、`ios.swift`、`web.ts`）に
配置します。`aether build` を実行すると、各ターゲットへ自動的に
組み込まれます。

=== "Android (`src/host_functions/android.kt`)"

<!-- snippet: host -->

```kotlin
package com.google.aetherux.app.host

import android.content.Context
import com.google.aetherux.render.HostFunctionRegistry

object AppHostFunctions {
  fun registerAll(app: Context) {
    HostFunctionRegistry.register("acme.openSettings") { call ->
      // Read call.args, call.payload, and call.event; return StateDelta bytes or null.
      null
    }
  }
}
```

=== "iOS (`src/host_functions/ios.swift`)"

<!-- snippet: host -->

```swift
import AetherUXSdk

enum AppHostFunctions {
  static func registerAll() {
    HostFunctionRegistry.shared.register("acme.openSettings") { call in
      nil  // Or return serialized StateDelta bytes
    }
  }
}
```

=== "ウェブ (`src/host_functions/web.ts`)"

```ts
import type { HostFunctions } from "aether/host";

export default {
  "acme.openSettings": {
    run: () => {
      location.assign("/settings");
    },
  },
  "acme.logEvent": {
    allowUntrusted: true,
    run: ({ args }) => console.log("event", String(args["name"])),
  },
} satisfies HostFunctions;
```

`web.ts`（`web.ts` がない場合は `src/host_functions/web/index.ts`。両方存在すると
エラーになります）は、推移的な相対インポートとともに
`/_aether/scripts/host_functions.<hash>.js` の単一スクリプトへバンドルされます。

### 複数ファイルのホスト関数と共有モジュール

*   **ウェブ（`web.ts` / `web/index.ts`）**: `src/host_functions/web/` 配下の
    ヘルパーや `src/lib/` 配下の共有モジュールを相対パス（`./...` または `../...`）で
    インポートできます（Node ツールと共有する明示的な `.mjs` ファイルを含む）。
    名前付き・エイリアス・デフォルト・名前空間（`import * as ns`）の各インポートと、
    再エクスポート（`export { ... } from`、`export * from`、`export * as ns`）に
    対応しています。インポートされた各モジュールは独自のスコープでラップされ、
    ダイヤモンド依存は 1 回だけ評価されます。ベア npm 指定子（`import type { HostFunctions } from "aether/host"`
    などの `import type` を除く）、構文上またはシンボリックリンクで `src/` 外に出る
    インポート（`AE1061`）、循環インポート、トップレベル `await` / `for await`、
    動的 `import()`、`import.meta`、およびランタイム TypeScript/JSX 構文（`enum`、
    非アンビエント `namespace`、パラメータ プロパティ、デコレータ、JSX）は拒否されます。
    型のみのインポート／再エクスポートには `type` 修飾子（`import type`、
    `import { type Foo }`、`export type { ... }`、`verbatimModuleSyntax` 相当）を
    使用してください。名前付き／デフォルト インポートはモジュール評価時の
    スナップショットとして束縛され、名前空間インポートと再エクスポートはライブ
    ゲッター経由で読み取られます。`.ts` ファイル（および公開アセットとして決して
    コピーされない `src/host_functions/`）とは異なり、`src/lib/` 配下の `.mjs`
    モジュールは静的アセットとして `dist/lib/` にもそのままコピーされます。
    `web.ts`、`web/`、またはインポート先ヘルパーを編集した際は、`aether build` を
    実行して新しいハッシュ付きスクリプトを出力してください。リビルド後、`aether dev` が
    新しいハッシュ付き URL を読み込みます（削除されたスクリプトは解除されます）。
*   **Android**: `src/host_functions/android.kt` のみ、
    `src/host_functions/android/**/*.kt` のみ（`AppHostFunctions.registerAll` を定義）、
    または段階的移行のために両方を併用できます。`*.kt` ファイルのみが
    `app/src/main/java/com/google/aetherux/app/host/` にコピーされます。
*   **iOS と macOS**: `ios.swift` のみ、`ios/**/*.swift` のみ、または両方を併用でき、
    `Sources/Host/` にステージングされます。macOS では `macos.swift` や
    `macos/**/*.swift` がある場合はそちらを使用し、どちらにも `.swift` ファイルが
    含まれない場合は `ios.swift` / `ios/` にフォールバックします。ステージングされる
    すべての `.swift` ファイルは、全サブディレクトリを通じてベース名が大文字・小文字を
    区別せずに一意である必要があり（Xcode Debug ビルドのため）、予約済みハーネス名
    （`AetherApp.swift`、`ContentView.swift`、`NativeViewsRegistry.swift`、
    `AetherGeneratedAppIntents.swift`、`MediaCast.swift`）は使用できません。
*   **Flutter**: `flutter.dart` のみ、`flutter/**/*.dart` のみ（ハーネスが
    `host/app_host_functions.dart` をインポートするため `flutter/app_host_functions.dart`
    が必須）、または両方を併用でき、SDK インポートが自動書き換えされたうえで
    `lib/host/` にステージングされます。
*   **閉じ込めと衝突**: 対象外のファイル（`README.md` や `.DS_Store` など）は
    無視されます。ステージング先エントリ ファイル（`AppHostFunctions.kt`、
    `AppHostFunctions.swift`、`app_host_functions.dart`、大文字・小文字を区別しない）
    とのファイル名衝突や、`src/host_functions/` 外を指すシンボリックリンクは拒否されます。
    以前のビルドで残った古いファイルはステージング前に削除されます。

## 埋め込み先ホストアプリでの直接登録

既存のアプリ内に `AetherHost` を埋め込む場合は、SDK のレジストリに
ハンドラを直接登録します。

| プラットフォーム | 登録 API |
| :--- | :--- |
| **Android** | `HostFunctionRegistry.register(id, allowUntrusted) { call -> ... }` または `registerAsync(id, allowUntrusted) { call, cb -> ... }` |
| **iOS** | `HostFunctionRegistry.shared.register(id, allowUntrusted:) { call in ... }` または `registerAsync(id, allowUntrusted:) { call in ... }` |
| **ウェブ** | `Aether.host.register(id, async (call, event) => ..., { allowUntrusted })` |
| **Flutter** | `StateBridge.registerHostFunction(...)` / `registerAsyncHostFunction(...)`（または `HostFunctionRegistry.registerAsync(...)`） |
| **React Native** | `<AetherHost>` の `hostFunctions={['acme.logEvent']}` と `onHostCall={(name, args) => ...}` |

## 画面にイベントを送る

ホスト関数はスクリプトからアプリを呼び出します。逆方向（別のアプリから
開かれたファイル、キーボードショートカット、ファイルのドロップ）では、
アプリがイベントを送り、画面のスクリプトがその種類を待ち受けます。

```tsx
export default function Viewer() {
  const [path, setPath] = useState("");
  useEffect(() => {
    return Aether.onHostEvent?.("file-opened", (file) => setPath(file.path));
  }, []);
  return <Text>{path}</Text>;
}
```

| プラットフォーム | 送信 |
| :--- | :--- |
| Android | `HostEvents.emit(stateStore, "file-opened", """{"path": "/a.pdf"}""")` |
| iOS | `HostEvents.emit(stateStore, type: "file-opened", payloadJson: #"{"path": "/a.pdf"}"#)` |
| Flutter | `controller.emitHostEvent('file-opened', {'path': '/a.pdf'})` |
| Web | `Aether.emitHostEvent("file-opened", { path: "/a.pdf" })` |

*   **コールドスタートでも失われない**: スクリプトが待ち受ける前に送られた
    イベントは、ルートが変わっても保持されます。保持できるのは 64 件、
    合計 1 MiB までで、超えると古いものから破棄されます。
*   **上限**: ペイロードは 256 KiB、16 階層までの JSON、種類は 256 バイト
    までです。拒否されたイベントに対して `emit` は `false` を返します。
*   **信頼されたルートのみ**: 信頼されていないルート、MCP アプリ、開発者
    ホスト内で開いた外部オリジンはイベントを受け取りません。
*   **Web ではオプトイン**: `aether_app_config.json` に
    `"web": { "plugins": { "host_events": true } }` を追加します。ランタイムの
    読み込み前に実行される可能性があるページのコードでは
    `(window.__ae_host_events ??= []).push([type, payload])` を使います。

## 信頼ルール

*   **デフォルトでは信頼済みルートのみ**: ホスト関数で明示的に
    `allowUntrusted = true` を設定しない限り、信頼されていない
    ルートからはホスト関数を呼び出せません。
*   **クロスオリジン開発ホストの分離**: `allowUntrusted = true` を
    設定していても、デベロッパー ホスト（`"app_kind": "dev_host"`）
    内で開かれた外部オリジンからは、ホストアプリの関数を決して
    呼び出せません。組み込みの `aether.devHost.resetOrigins` は、
    デベロッパー ホスト自身の画面でのみ実行されます。
*   **入力の検証**: `call.args` は信頼されていないユーザー入力
    として扱ってください。

## 次のステップ

*   [ネイティブビュー](native_views)でカスタムのプラットフォーム
    ウィジェットをラップする。
*   [Android](android)、[iOS](ios)、[ウェブ](web)、
    [Flutter](flutter)、または
    [React Native](react_native) に `AetherHost` を埋め込む。
