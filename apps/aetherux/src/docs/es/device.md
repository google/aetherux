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
  haptic(.medium)
}
```

=== "JSX"

```jsx
<Button onClick={() => Aether.haptics("medium")}>
  Tap for feedback
</Button>
```

\=== "Flutter"

```dart
ElevatedButton(
  onPressed: () => HapticFeedback.mediumImpact(),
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

  Button(onClick = { Aether.clipboard.readText(onResult = { text -> pastedInput = text }) }) {
    Text("Paste text")
  }
}
```

\=== "SwiftUI"

<!-- snippet: expr
@State private var pastedInput = ""
-->

```swift
HStack(spacing: 8) {
  Button("Copy code") {
    Aether.copyToClipboard("PromoCode2026")
  }

  Button("Paste text") {
    Aether.clipboard.readText { text in
      pastedInput = text
    }
  }
}
```

=== "JSX"

<!-- snippet: expr
const [pastedInput, setPastedInput] = useState("");
-->

```jsx
<HStack style={{ gap: 8 }}>
  <Button onClick={() => Aether.clipboard.writeText("PromoCode2026")}>
    Copy code
  </Button>

  <Button
    onClick={async () => {
      const text = await Aether.clipboard.readText();
      setPastedInput(text);
    }}
  >
    Paste text
  </Button>
</HStack>
```

\=== "Flutter"

<!-- snippet: expr
String pastedInput = '';
-->

```dart
Row(
  spacing: 8,
  children: [
    ElevatedButton(
      onPressed: () => Clipboard.setData(const ClipboardData(text: 'PromoCode2026')),
      child: const Text('Copy code'),
    ),
    ElevatedButton(
      onPressed: () async {
        final data = await Clipboard.getData(Clipboard.kTextPlain);
        setState(() => pastedInput = data?.text ?? '');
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
  onClick = {
    share(
      title = "Check out this product",
      url = "https://example.com/item/42",
    )
  }
) {
  Text("Share product")
}
```

\=== "SwiftUI"

```swift
ShareLink(
  "Share product",
  item: URL(string: "https://example.com/item/42")!,
  subject: Text("Check out this product")
)
```

=== "JSX"

```jsx
<Button
  onClick={() =>
    Aether.share({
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
  onPressed: () => Share.share(
    'https://example.com/item/42',
    subject: 'Check out this product',
  ),
  child: const Text('Share product'),
)
```

## Cámara y escaneo de códigos QR

Usa las acciones de `camera` para escanear códigos QR, capturar fotos o seleccionar imágenes de la galería del dispositivo y escribir el resultado directamente en el estado reactivo:

\=== "Compose"

<!-- snippet: expr
var scannedCode by remember { mutableStateOf("") }
var scanError by remember { mutableStateOf("") }
var selectedPhotoUri by remember { mutableStateOf("") }
-->

```kotlin
Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
  Button(
    onClick = {
      Aether.camera.scanQrCode(
        onSuccess = { code -> scannedCode = code },
        onError = { error -> scanError = error.message },
      )
    }
  ) {
    Text("Scan QR code")
  }

  Button(
    onClick = {
      Aether.camera.pickImage(onSuccess = { uri -> selectedPhotoUri = uri })
    }
  ) {
    Text("Choose photo")
  }
}
```

\=== "SwiftUI"

```swift
HStack(spacing: 8) {
  Button("Scan QR code") {
    Aether.camera.scanQr([
      "targetStateKey": "scannedCode",
      "errorStateKey": "scanError",
    ])
  }

  Button("Choose photo") {
    Aether.camera.pickImage([
      "targetStateKey": "selectedPhotoUri",
    ])
  }
}
```

=== "JSX"

```jsx
<HStack style={{ gap: 8 }}>
  <Button
    onClick={() =>
      Aether.camera.scanQrCode({
        targetStateKey: "scannedCode",
        errorStateKey: "scanError",
      })
    }
  >
    Scan QR code
  </Button>

  <Button
    onClick={() =>
      Aether.camera.pickImage({
        targetStateKey: "selectedPhotoUri",
      })
    }
  >
    Choose photo
  </Button>
</HStack>
```

\=== "Flutter"

```dart
Row(
  spacing: 8,
  children: [
    ElevatedButton(
      onPressed: () => Aether.camera.scanQr({
        'targetStateKey': 'scannedCode',
        'errorStateKey': 'scanError',
      }),
      child: const Text('Scan QR code'),
    ),
    ElevatedButton(
      onPressed: () => Aether.camera.pickImage({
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

<!-- snippet: expr
var items by remember { mutableStateOf(listOf("Draft", "Archive")) }
-->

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

<!-- snippet: expr
@State private var showConfirm = false
@State private var items = ["Draft", "Archive"]
-->

```swift
Button("Delete item") {
  showConfirm = true
}
.confirmationDialog("Confirm deletion", isPresented: $showConfirm) {
  Button("Delete", role: .destructive) {
    items = []
  }
  Button("Cancel", role: .cancel) {}
} message: {
  Text("Are you sure you want to remove this item?")
}
```

=== "JSX"

<!-- snippet: expr
const [items, setItems] = useState(["Draft", "Archive"]);
-->

```jsx
<Button
  onClick={() =>
    Aether.dialog.confirm("Are you sure you want to remove this item?", {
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

<!-- snippet: expr
List<String> items = ['Draft', 'Archive'];
-->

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
Link("Visit website", destination: URL(string: "https://example.com")!)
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
