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
title: "デバイス API"
sidebar_title: "デバイス API"
description: "ハプティクス、クリップボード、システムの共有シート、カメラと QR コードスキャン、ネイティブ ダイアログ、外部リンク向けの組み込みクロスプラットフォーム API について説明します。"
layout: "default"
---

Aether は、ハプティクス、クリップボード、システムの共有シート、
カメラと QR コードスキャン、ネイティブの確認ダイアログ、外部
ブラウザリンクといった一般的なデバイス機能をラップし、カスタムの
ブリッジコードなしで Android、iOS、ウェブ、Flutter にわたる型付き
コマンドとして提供します。ブラウザのグローバル API
（`navigator.clipboard`、`window.alert`）を直接使用すると変換
または警告（`AE1028`、`AE1035`）が行われ、不明なコマンド
オプションは `AE2105` を出力します。

## ダイアレクト別のデバイス API 対応表

| 機能 | Compose (`.kt`) | SwiftUI (`.swift`) | JSX (`.tsx`) | Flutter (`.dart`) |
| :--- | :--- | :--- | :--- | :--- |
| **ハプティクス**（`light`、`medium`、`heavy`、`selection`、`success`、`warning`、`error`） | `LocalHapticFeedback.current.performHapticFeedback(...)` | `haptic(.medium)` | `Aether.haptics("medium")` | `HapticFeedback.mediumImpact()` |
| **クリップボードへの書き込み** | `LocalClipboardManager.current.setText(AnnotatedString(...))` | `Aether.copyToClipboard("...")` | `Aether.clipboard.writeText("...")` | `Clipboard.setData(ClipboardData(text: '...'))` |
| **クリップボードの読み取り** | `Aether.clipboard.readText(onResult = { ... })` | `Aether.clipboard.readText { ... }` | `await Aether.clipboard.readText()` | `await Clipboard.getData(Clipboard.kTextPlain)` |
| **システムの共有シート** | `share(title = "...", url = "...")` | `ShareLink("...", item: URL(...)!)` | `Aether.share({ title, url })` | `Share.share('...', subject: '...')` |
| **フォトピッカー** | `Aether.camera.pickImage(onSuccess = { ... })` | `Aether.camera.pickImage(["targetStateKey": ...])` | `Aether.camera.pickImage({ targetStateKey })` | `Aether.camera.pickImage({'targetStateKey': ...})` |
| **システムの確認ダイアログ** | `confirm(message, title, onConfirm = { ... })` | `.confirmationDialog(..., isPresented: $show)` | `Aether.dialog.confirm(msg, { title, onConfirm })` | `showDialog(context: ..., builder: ...)` |
| **外部ブラウザリンク** | `LocalUriHandler.current.openUri("https://...")` | `Link("...", destination: URL(...)!)` | `<Link href="https://..." target="_blank">` | `Link(uri: ..., target: LinkTarget.blank, ...)` |

信頼されていないルートは、レート制限された機密性のない
フィードバック（ハプティクスや外部ブラウザリンクなど）を実行
できますが、ユーザーの操作なしにクリップボードを読み取ったり
カメラにアクセスしたりすることはできません。

## カメラと QR コードスキャン

`Aether.camera` または各プラットフォームの標準スキャナ API
（Android の `GmsBarcodeScanning`、iOS の `CodeScannerView`
または VisionKit の `DataScannerViewController`、Flutter の
`MobileScanner`、JSX の `Aether.camera.scanQrCode()`）を使用
して、単発のシステム QR スキャンを起動したり、ライブの
`CameraView` ビューファインダーを埋め込んだりできます。

<!-- snippet: skip -->

```tsx
<Button
  onClick={() =>
    Aether.camera
      .scanQrCode()
      .then((code) => setScannedCode(code))
      .catch((e) => {
        if (e?.message !== "Cancelled") setScanError(e.message);
      })
  }
>
  Scan QR code
</Button>
```

| プラットフォーム | 単発スキャン | ライブ ビューファインダー（`onBarcodeScanned`） |
| :--- | :--- | :--- |
| **Android** | Google コードスキャナ（APK サイズ増加ほぼゼロ、CameraX へのフォールバックあり） | CameraX + ML Kit（ルートで `onBarcodeScanned` を使用すると自動的にリンク） |
| **iOS** | VisionKit `DataScannerViewController`（`AVFoundation` へのフォールバックあり） | `AVFoundation`（`Info.plist` に `NSCameraUsageDescription` が必要） |
| **ウェブ** | ブラウザの `BarcodeDetector` モーダル | `BarcodeDetector` ストリーム |
| **Flutter** | フルスクリーンの `mobile_scanner` シート | インラインの `mobile_scanner` ウィジェット |

スキャナを閉じた場合は何も実行されません。権限が拒否された場合や
カメラ ハードウェアが存在しない場合は、`PermissionDenied` または
`CameraUnavailable` を伴ってエラーハンドラが実行されます。

### Android と Safari のスキャナ設定

*   **Google Play 開発者サービスのない Android 環境**:
    `aether_app_config.json` で
    `"android": { "scanner": { "viewfinder": true, "bundled_decoder": true } }`
    を設定すると、Play 開発者サービス経由で取得する（非バンドル時は
    `~200 kB`）代わりに、スタンドアロンの ML Kit バーコード モデル
    （ABI あたり `~2.4 MB`）がバンドルされます。
*   **Safari と Firefox のフォールバック（`jsQR`）**:
    `BarcodeDetector` 非対応のブラウザでは、同一オリジン上で
    `jsQR.js` をセルフホストし、`aether_app_config.json` で
    `"web": { "head": { "qr_decoder": "/vendor/jsQR.js" } }`
    を設定しない限り `CameraUnavailable` が返されます。Chrome、
    Edge、およびモバイル クライアントではこのスクリプトは
    スキップされます。

## 次のステップ

*   [認証](auth)でログインと認証情報を管理する。
*   [プッシュ通知](notifications)でプッシュ トークンの登録と通知
    タップ時のルーティングを行う。
*   [ホスト関数](host_functions)でカスタムのプラットフォーム API を
    公開する。
