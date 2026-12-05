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
sidebar_title: "Device APIs"
description: "Built-in cross-platform APIs for haptics, clipboard, system share sheets, camera and QR code scanning, native dialogs, and external links."
layout: "default"
---

Aether wraps common device capabilities—haptics, clipboard, system share sheets,
camera and QR scanning, native confirmation dialogs, and external browser
links—as typed commands across Android, iOS, Web, and Flutter without custom
bridge code. Direct browser globals (`navigator.clipboard`, `window.alert`)
lower or warn (`AE1028`, `AE1035`); unknown command options emit `AE2105`.

## Cross-dialect device API map

| Capability | Compose (`.kt`) | SwiftUI (`.swift`) | JSX (`.tsx`) | Flutter (`.dart`) |
| :--- | :--- | :--- | :--- | :--- |
| **Haptics** (`light`, `medium`, `heavy`, `selection`, `success`, `warning`, `error`) | `LocalHapticFeedback.current.performHapticFeedback(...)` | `haptic(.medium)` | `Aether.haptics("medium")` | `HapticFeedback.mediumImpact()` |
| **Clipboard write** | `LocalClipboardManager.current.setText(AnnotatedString(...))` | `Aether.copyToClipboard("...")` | `Aether.clipboard.writeText("...")` | `Clipboard.setData(ClipboardData(text: '...'))` |
| **Clipboard read** | `Aether.clipboard.readText(onResult = { ... })` | `Aether.clipboard.readText { ... }` | `await Aether.clipboard.readText()` | `await Clipboard.getData(Clipboard.kTextPlain)` |
| **System share sheet** | `share(title = "...", url = "...")` | `ShareLink("...", item: URL(...)!)` | `Aether.share({ title, url })` | `Share.share('...', subject: '...')` |
| **Photo picker** | `Aether.camera.pickImage(onSuccess = { ... })` | `Aether.camera.pickImage(["targetStateKey": ...])` | `Aether.camera.pickImage({ targetStateKey })` | `Aether.camera.pickImage({'targetStateKey': ...})` |
| **System confirm dialog** | `confirm(message, title, onConfirm = { ... })` | `.confirmationDialog(..., isPresented: $show)` | `Aether.dialog.confirm(msg, { title, onConfirm })` | `showDialog(context: ..., builder: ...)` |
| **External browser link** | `LocalUriHandler.current.openUri("https://...")` | `Link("...", destination: URL(...)!)` | `<Link href="https://..." target="_blank">` | `Link(uri: ..., target: LinkTarget.blank, ...)` |

Untrusted routes can trigger rate-limited non-sensitive feedback (such as
haptics or external browser links) but can't read the clipboard or access the
camera without user interaction.

## Camera and QR code scanning

You can trigger a one-shot system QR scan or embed a live `CameraView`
viewfinder using either `Aether.camera` or each platform's standard scanner API
(`GmsBarcodeScanning` on Android, `CodeScannerView` or VisionKit
`DataScannerViewController` on iOS, `MobileScanner` on Flutter, and
`Aether.camera.scanQrCode()` on JSX):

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

| Platform | One-shot scan | Live viewfinder (`onBarcodeScanned`) |
| :--- | :--- | :--- |
| **Android** | Google code scanner (near-zero APK size; CameraX fallback) | CameraX + ML Kit (linked automatically when a route uses `onBarcodeScanned`) |
| **iOS** | VisionKit `DataScannerViewController` (`AVFoundation` fallback) | `AVFoundation` (`NSCameraUsageDescription` required in `Info.plist`) |
| **Web** | Browser `BarcodeDetector` modal | `BarcodeDetector` stream |
| **Flutter** | Full-screen `mobile_scanner` sheet | Inline `mobile_scanner` widget |

Dismissing the scanner is a no-op; denied permission or missing hardware runs
the error handler with `PermissionDenied` or `CameraUnavailable`.

### Android and Safari scanner configuration

*   **Android without Google Play services**: Set
    `"android": { "scanner": { "viewfinder": true, "bundled_decoder": true } }`
    in `aether_app_config.json` to bundle the standalone ML Kit barcode model
    (`~2.4 MB` per ABI) instead of fetching it through Play services (`~200 kB`
    unbundled).
*   **Safari and Firefox fallback (`jsQR`)**: Browsers without `BarcodeDetector`
    report `CameraUnavailable` unless you self-host `jsQR.js` on your origin and
    set `"web": { "head": { "qr_decoder": "/vendor/jsQR.js" } }` in
    `aether_app_config.json`. Chrome, Edge, and mobile clients skip the script.

## What's next

*   Manage sign-in and credentials in [Authentication](auth).
*   Register push tokens and route taps in [Push notifications](notifications).
*   Expose custom platform APIs in [Call host functions](host_functions).
