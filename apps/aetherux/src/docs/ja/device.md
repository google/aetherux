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
title: "デバイス機能とファイル"
layout: "default"
---

Aether には、触覚フィードバック（ハプティクス）、クリップボードへのアクセス、システムの共有シート、カメラと QR コードのスキャン、ネイティブ ダイアログのための組み込みデバイス API が用意されており、プラットフォーム固有のカスタム ブリッジコードを記述することなく Android、iOS、ウェブで利用できます。

## 概要

デバイス API は、JSX ではアンビエント ヘルパー、Compose では宣言型アクション関数、Dart では `Aether.*`
アクション呼び出しとして利用できます。次の表に、組み込みのデバイス機能をまとめます。

| API | 用途 | プラットフォーム |
| :--- | :--- | :--- |
| **`haptic`** | 触覚フィードバックのパターンをトリガーします | Android, iOS, Web |
| **`clipboard`** | システムのクリップボードに対してテキストの読み書きを行います | Android, iOS, Web |
| **`share`** | OS 標準の共有シートを開きます | Android, iOS, Web |
| **`camera`** | 写真の撮影、画像の選択、QR コードのスキャンを行います | Android, iOS, Web |
| **`alert` / `confirm`** | OS 標準のアラート ダイアログと確認ダイアログを表示します | Android, iOS, Web |

## 触覚フィードバック

ボタンのタップ、確認操作、エラー状態などのユーザー操作に対して、触覚的な振動パターンをトリガーします。

\=== "Compose"

```kotlin
val haptic = LocalHapticFeedback.current

Button(onClick = { haptic.performHapticFeedback(HapticFeedbackType.LongPress) }) {
  Text("Tap for feedback")
}
```

\=== "SwiftUI"

```swift
Button("Tap for feedback") {
  haptic("medium")
}
```

=== "JSX"

```jsx
<Button onClick={() => haptic("medium")}>
  Tap for feedback
</Button>
```

\=== "Flutter"

```dart
ElevatedButton(
  onPressed: () => haptic('medium'),
  child: const Text('Tap for feedback'),
)
```

サポートされているフィードバック スタイルは、`"light"`、`"medium"`、`"heavy"`、`"selection"`、`"success"`、`"warning"`、`"error"` です。

## クリップボード

イベント ハンドラからシステムのクリップボードに対してテキストの読み書きを行います。

\=== "Compose"

```kotlin
val clipboard = LocalClipboardManager.current
var pastedInput by remember { mutableStateOf("") }

Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
  Button(onClick = { clipboard.setText(AnnotatedString("PromoCode2026")) }) {
    Text("Copy code")
  }

  Button(onClick = { Aether.clipboard.readText(targetStateKey = "pastedInput") }) {
    Text("Paste text")
  }
}
```

\=== "SwiftUI"

```swift
HStack(spacing: 8) {
  Button("Copy code") {
    clipboard.writeText("PromoCode2026")
  }

  Button("Paste text") {
    pastedInput = clipboard.readText()
  }
}
```

=== "JSX"

```jsx
<Row style={{ gap: 8 }}>
  <Button onClick={() => clipboard.writeText("PromoCode2026")}>
    Copy code
  </Button>

  <Button
    onClick={async () => {
      const text = await clipboard.readText();
      setPastedInput(text);
    }}
  >
    Paste text
  </Button>
</Row>
```

\=== "Flutter"

```dart
Row(
  spacing: 8,
  children: [
    ElevatedButton(
      onPressed: () => clipboard.writeText('PromoCode2026'),
      child: const Text('Copy code'),
    ),
    ElevatedButton(
      onPressed: () async {
        final text = await clipboard.readText();
        setState(() => pastedInput = text);
      },
      child: const Text('Paste text'),
    ),
  ],
)
```

## システムの共有シート

プラットフォームのネイティブ共有シートを呼び出して、URL やテキストを共有します。

\=== "Compose"

```kotlin
Button(
  onClick = share(
    title = "Check out this product",
    url = "https://example.com/item/42"
  )
) {
  Text("Share product")
}
```

\=== "SwiftUI"

```swift
Button("Share product") {
  share([
    "title": "Check out this product",
    "url": "https://example.com/item/42",
  ])
}
```

=== "JSX"

```jsx
<Button
  onClick={() =>
    share({
      title: "Check out this product",
      url: "https://example.com/item/42",
    })
  }
>
  Share product
</Button>
```

\=== "Flutter"

```dart
ElevatedButton(
  onPressed: () => share({
    'title': 'Check out this product',
    'url': 'https://example.com/item/42',
  }),
  child: const Text('Share product'),
)
```

## カメラと QR コードのスキャン

`camera` アクションを使用して、QR コードのスキャン、写真の撮影、またはデバイスのライブラリからの画像選択を行い、結果をリアクティブ状態に直接書き込みます。

\=== "Compose"

```kotlin
Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
  Button(
    onClick = camera.scanQr(
      targetStateKey = "scannedCode",
      errorStateKey = "scanError"
    )
  ) {
    Text("Scan QR code")
  }

  Button(
    onClick = camera.pickImage(
      targetStateKey = "selectedPhotoUri"
    )
  ) {
    Text("Choose photo")
  }
}
```

\=== "SwiftUI"

```swift
HStack(spacing: 8) {
  Button("Scan QR code") {
    camera.scanQr([
      "targetStateKey": "scannedCode",
      "errorStateKey": "scanError",
    ])
  }

  Button("Choose photo") {
    camera.pickImage([
      "targetStateKey": "selectedPhotoUri",
    ])
  }
}
```

=== "JSX"

```jsx
<Row style={{ gap: 8 }}>
  <Button
    onClick={() =>
      camera.scanQr({
        targetStateKey: "scannedCode",
        errorStateKey: "scanError",
      })
    }
  >
    Scan QR code
  </Button>

  <Button
    onClick={() =>
      camera.pickImage({
        targetStateKey: "selectedPhotoUri",
      })
    }
  >
    Choose photo
  </Button>
</Row>
```

\=== "Flutter"

```dart
Row(
  spacing: 8,
  children: [
    ElevatedButton(
      onPressed: () => camera.scanQr({
        'targetStateKey': 'scannedCode',
        'errorStateKey': 'scanError',
      }),
      child: const Text('Scan QR code'),
    ),
    ElevatedButton(
      onPressed: () => camera.pickImage({
        'targetStateKey': 'selectedPhotoUri',
      }),
      child: const Text('Choose photo'),
    ),
  ],
)
```

## ネイティブのアラートと確認ダイアログ

カスタムのボタンラベルとコールバックを使用して、OS 標準のアラート ダイアログや確認ダイアログを表示します。

\=== "Compose"

```kotlin
Button(
  onClick = {
    confirm(
      message = "Are you sure you want to remove this item?",
      title = "Confirm deletion",
      confirmLabel = "Delete",
      cancelLabel = "Cancel",
      onConfirm = { items = emptyList() },
    )
  }
) {
  Text("Delete item")
}
```

\=== "SwiftUI"

```swift
Button("Delete item") {
  Aether.confirm(
    "Are you sure you want to remove this item?",
    [
      "title": "Confirm deletion",
      "confirmLabel": "Delete",
      "cancelLabel": "Cancel",
    ]
  )
  items = []
}
```

=== "JSX"

```jsx
<Button
  onClick={() =>
    Aether.confirm("Are you sure you want to remove this item?", {
      title: "Confirm deletion",
      confirmLabel: "Delete",
      cancelLabel: "Cancel",
      onConfirm: () => setItems([]),
    })
  }
>
  Delete item
</Button>
```

\=== "Flutter"

```dart
ElevatedButton(
  onPressed: () => showDialog(
    context: context,
    builder: (context) => AlertDialog(
      title: const Text('Confirm deletion'),
      content: const Text('Are you sure you want to remove this item?'),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: const Text('Cancel'),
        ),
        FilledButton(
          onPressed: () {
            setState(() => items = []);
            Navigator.pop(context);
          },
          child: const Text('Delete'),
        ),
      ],
    ),
  ),
  child: const Text('Delete item'),
)
```

## 外部リンク

アプリ内の画面間を移動するには、`navigate("/path")` または `<Link href="/path">` を使用します。外部のウェブサイトをシステムのブラウザで開くには、`target="_blank"` を設定します。

\=== "Compose"

```kotlin
val uriHandler = LocalUriHandler.current

Text(
  "Visit website",
  color = AetherTheme.colors.primary,
  modifier = Modifier.clickable { uriHandler.openUri("https://example.com") },
)
```

\=== "SwiftUI"

```swift
Link("Visit website", destination: "https://example.com")
```

\=== "JSX"

```jsx
<Link href="https://example.com" target="_blank">
  Visit website
</Link>
```

\=== "Flutter"

```dart
// package:url_launcher/link.dart
Link(
  uri: Uri.parse('https://example.com'),
  target: LinkTarget.blank,
  builder: (context, followLink) => TextButton(
    onPressed: followLink,
    child: const Text('Visit website'),
  ),
)
```
