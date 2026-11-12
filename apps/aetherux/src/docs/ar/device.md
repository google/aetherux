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
title: "إمكانات الجهاز والملفات"
layout: "default"
---

يوفّر Aether واجهات برمجة تطبيقات (APIs) مدمجة للجهاز لدعم الاستجابة اللمسية، والوصول إلى الحافظة، ولوحات المشاركة الخاصة بالنظام، والكاميرا ومسح رموز QR، ومربعات الحوار الأصلية عبر Android وiOS والويب دون الحاجة إلى كتابة كود ربط مخصّص لكل منصة.

## نظرة عامة

تتوفر واجهات برمجة تطبيقات الجهاز كأدوات مساعدة محيطة في JSX ودوال إجراءات
تصريحية في Compose واستدعاءات `Aether.*` في Dart. يلخّص الجدول التالي إمكانات
الجهاز المدمجة:

| واجهة API | الغرض | المنصات |
| :--- | :--- | :--- |
| **`haptic`** | تشغيل أنماط الاستجابة اللمسية الاهتزازية | Android وiOS والويب |
| **`clipboard`** | قراءة النصوص وكتابتها في حافظة النظام | Android وiOS والويب |
| **`share`** | فتح لوحة المشاركة الأصلية في النظام | Android وiOS والويب |
| **`camera`** | التقاط الصور واختيارها ومسح رموز QR | Android وiOS والويب |
| **`alert` / `confirm`** | عرض مربعات حوار التنبيه والتأكيد الأصلية في النظام | Android وiOS والويب |

## الاستجابة اللمسية

شغّل أنماط اهتزاز لمسية لتفاعلات المستخدم مثل النقرات على الأزرار أو التأكيدات أو حالات الخطأ:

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

تشمل أنماط الاستجابة المدعومة `"light"` و`"medium"` و`"heavy"` و`"selection"` و`"success"` و`"warning"` و`"error"`.

## الحافظة

اقرأ النصوص واكتبها في حافظة النظام من معالجات الأحداث:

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

## لوحة المشاركة في النظام

استدعِ لوحة المشاركة الأصلية للمنصة لمشاركة عناوين URL والنصوص:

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

## الكاميرا ومسح رموز QR

استخدم إجراءات `camera` لمسح رموز QR أو التقاط الصور أو اختيار صور من مكتبة الجهاز وكتابة النتيجة مباشرةً في الحالة التفاعلية:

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

## التنبيهات والتأكيدات الأصلية

اعرض مربعات حوار التنبيه والتأكيد الأصلية في النظام مع تسميات أزرار ودوال رد نداء (callbacks) مخصّصة:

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

## الروابط الخارجية

للتنقل بين الشاشات داخل تطبيقك، استخدم `navigate("/path")` أو `<Link href="/path">`. لفتح موقع ويب خارجي في متصفح النظام، اضبط `target="_blank"`:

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
