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
title: "API del dispositivo"
sidebar_title: "API del dispositivo"
description: "API multiplataforma integradas para respuesta háptica, portapapeles, hojas para compartir del sistema, escaneo de cámara y códigos QR, diálogos nativos y enlaces externos."
layout: "default"
---

Aether encapsula capacidades comunes del dispositivo —respuesta háptica,
portapapeles, hojas para compartir del sistema, escaneo con cámara y de
códigos QR, diálogos nativos de confirmación y enlaces a navegadores
externos— como comandos tipados en Android, iOS, la web y Flutter sin
código de puente personalizado. Las variables globales directas del
navegador (`navigator.clipboard`, `window.alert`) se reducen o emiten
advertencias (`AE1028`, `AE1035`); las opciones de comando desconocidas
emiten `AE2105`.

## Mapa de API del dispositivo entre dialectos

| Capacidad | Compose (`.kt`) | SwiftUI (`.swift`) | JSX (`.tsx`) | Flutter (`.dart`) |
| :--- | :--- | :--- | :--- | :--- |
| **Respuesta háptica** (`light`, `medium`, `heavy`, `selection`, `success`, `warning`, `error`) | `LocalHapticFeedback.current.performHapticFeedback(...)` | `haptic(.medium)` | `Aether.haptics("medium")` | `HapticFeedback.mediumImpact()` |
| **Escritura en el portapapeles** | `LocalClipboardManager.current.setText(AnnotatedString(...))` | `Aether.copyToClipboard("...")` | `Aether.clipboard.writeText("...")` | `Clipboard.setData(ClipboardData(text: '...'))` |
| **Lectura del portapapeles** | `Aether.clipboard.readText(onResult = { ... })` | `Aether.clipboard.readText { ... }` | `await Aether.clipboard.readText()` | `await Clipboard.getData(Clipboard.kTextPlain)` |
| **Hoja para compartir del sistema** | `share(title = "...", url = "...")` | `ShareLink("...", item: URL(...)!)` | `Aether.share({ title, url })` | `Share.share('...', subject: '...')` |
| **Selector de fotos** | `Aether.camera.pickImage(onSuccess = { ... })` | `Aether.camera.pickImage(["targetStateKey": ...])` | `Aether.camera.pickImage({ targetStateKey })` | `Aether.camera.pickImage({'targetStateKey': ...})` |
| **Diálogo de confirmación del sistema** | `confirm(message, title, onConfirm = { ... })` | `.confirmationDialog(..., isPresented: $show)` | `Aether.dialog.confirm(msg, { title, onConfirm })` | `showDialog(context: ..., builder: ...)` |
| **Enlace a navegador externo** | `LocalUriHandler.current.openUri("https://...")` | `Link("...", destination: URL(...)!)` | `<Link href="https://..." target="_blank">` | `Link(uri: ..., target: LinkTarget.blank, ...)` |

Las rutas no confiables pueden activar respuestas no sensibles con límite
de frecuencia (como respuesta háptica o enlaces a navegadores externos),
pero no pueden leer el portapapeles ni acceder a la cámara sin interacción
del usuario.

## Cámara y escaneo de códigos QR

Puedes activar un escaneo único de códigos QR del sistema o integrar un
visor `CameraView` en vivo mediante `Aether.camera` o la API de escáner
estándar de cada plataforma (`GmsBarcodeScanning` en Android,
`CodeScannerView` o `DataScannerViewController` de VisionKit en iOS,
`MobileScanner` en Flutter y `Aether.camera.scanQrCode()` en JSX):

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

| Plataforma | Escaneo único | Visor en vivo (`onBarcodeScanned`) |
| :--- | :--- | :--- |
| **Android** | Escáner de códigos de Google (impacto casi nulo en el tamaño del APK; respaldo con CameraX) | CameraX + ML Kit (enlazado automáticamente cuando una ruta usa `onBarcodeScanned`) |
| **iOS** | `DataScannerViewController` de VisionKit (respaldo con `AVFoundation`) | `AVFoundation` (requiere `NSCameraUsageDescription` en `Info.plist`) |
| **Web** | Modal `BarcodeDetector` del navegador | Flujo `BarcodeDetector` |
| **Flutter** | Hoja `mobile_scanner` a pantalla completa | Widget `mobile_scanner` en línea |

Cerrar el escáner no realiza ninguna acción; si se deniega el permiso o
falta el hardware, se ejecuta el controlador de errores con
`PermissionDenied` o `CameraUnavailable`.

### Configuración del escáner en Android y Safari

*   **Android sin Servicios de Google Play**: Configura
    `"android": { "scanner": { "viewfinder": true, "bundled_decoder": true } }`
    en `aether_app_config.json` para incluir el modelo independiente de
    códigos de barras de ML Kit (`~2.4 MB` por ABI) en lugar de descargarlo
    mediante Servicios de Google Play (`~200 kB` sin empaquetar).
*   **Respaldo en Safari y Firefox (`jsQR`)**: Los navegadores sin
    `BarcodeDetector` informan `CameraUnavailable` a menos que autoalojes
    `jsQR.js` en tu origen y configures
    `"web": { "head": { "qr_decoder": "/vendor/jsQR.js" } }` en
    `aether_app_config.json`. Chrome, Edge y los clientes móviles omiten el
    script.

## Siguientes pasos

*   Administra el inicio de sesión y las credenciales en
    [Autenticación](auth).
*   Registra tokens push y dirige los toques en
    [Notificaciones push](notifications).
*   Expón API personalizadas de la plataforma en
    [Funciones del host](host_functions).
