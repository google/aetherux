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
title: "Device APIs"
layout: "default"
---

Aether provides built-in device APIs for haptic feedback, clipboard access, system share sheets, camera and QR scanning, and native dialogs across Android, iOS, Web, Windows, and Flutter without requiring custom platform bridge code.

## Overview

Device APIs are available as declarative action functions in Compose, `Aether.*`
calls in SwiftUI and Flutter, and ambient helpers in JSX. The following table
summarizes the built-in device capabilities:

| API | Purpose | Platforms |
| :--- | :--- | :--- |
| **`haptic`** | Triggers tactile haptic feedback patterns | Android, iOS, Web, Windows, Flutter |
| **`clipboard`** | Reads and writes text to the system clipboard | Android, iOS, Web, Windows, Flutter |
| **`share`** | Opens the native system share sheet | Android, iOS, Web, Windows, Flutter |
| **`camera`** | Captures photos, picks images, and scans QR codes | Android, iOS, Web, Windows, Flutter |
| **`alert` / `confirm`** | Displays native system alert and confirmation dialogs | Android, iOS, Web, Windows, Flutter |

## Haptic feedback

Trigger tactile vibration patterns for user interactions such as button taps, confirmations, or error states:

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

Supported feedback styles include `"light"`, `"medium"`, `"heavy"`, `"selection"`, `"success"`, `"warning"`, and `"error"`.

## Clipboard

Read and write text to the system clipboard from event handlers:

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

## System share sheet

Invoke the native platform share sheet to share URLs and text:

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

## Camera and QR scanning

Use `camera` actions to scan QR codes, capture photos, or pick images from the device library and write the result directly into reactive state:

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

## Native alerts and confirmations

Display native system alert and confirmation dialogs with custom button labels and callbacks:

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

## External links

To navigate between screens inside your app, use `navigate("/path")` or `<Link href="/path">`. To open an external website in the system browser, set `target="_blank"`:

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
