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
title: "Capacidades del dispositivo y archivos"
layout: "default"
---

Aether ofrece APIs de dispositivo integradas para respuesta háptica, acceso al portapapeles, hojas para compartir del sistema, cámara y escaneo de códigos QR, así como diálogos nativos en Android, iOS y la Web sin necesidad de código de puente personalizado para cada plataforma.

## Descripción general

Las APIs de dispositivo están disponibles como funciones auxiliares de entorno
en JSX, funciones de acción declarativas en Compose y llamadas de acción
`Aether.*` en Dart. En la siguiente tabla se resumen las capacidades de
dispositivo integradas:

| API | Propósito | Plataformas |
| :--- | :--- | :--- |
| **`haptic`** | Activa patrones táctiles de respuesta háptica | Android, iOS, Web |
| **`clipboard`** | Lee y escribe texto en el portapapeles del sistema | Android, iOS, Web |
| **`share`** | Abre la hoja para compartir nativa del sistema | Android, iOS, Web |
| **`camera`** | Captura fotos, selecciona imágenes y escanea códigos QR | Android, iOS, Web |
| **`alert` / `confirm`** | Muestra diálogos nativos de alerta y confirmación del sistema | Android, iOS, Web |

## Respuesta háptica

Activa patrones de vibración táctil para interacciones del usuario como toques de botones, confirmaciones o estados de error:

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

Los estilos de respuesta admitidos incluyen `"light"`, `"medium"`, `"heavy"`, `"selection"`, `"success"`, `"warning"` y `"error"`.

## Portapapeles

Lee y escribe texto en el portapapeles del sistema desde los controladores de eventos:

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

## Hoja para compartir del sistema

Invoca la hoja para compartir nativa de la plataforma para compartir URLs y texto:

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

## Cámara y escaneo de códigos QR

Usa las acciones de `camera` para escanear códigos QR, capturar fotos o seleccionar imágenes de la galería del dispositivo y escribir el resultado directamente en el estado reactivo:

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

## Alertas y confirmaciones nativas

Muestra diálogos nativos de alerta y confirmación del sistema con etiquetas de botones y callbacks personalizados:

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

## Enlaces externos

Para navegar entre pantallas dentro de tu aplicación, usa `navigate("/path")` o `<Link href="/path">`. Para abrir un sitio web externo en el navegador del sistema, establece `target="_blank"`:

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
