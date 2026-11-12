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
title: "Integración con iOS"
layout: "default"
---

Aether proporciona una canalización de cliente iOS basada en configuración y construida sobre SwiftUI, con empaquetado de recursos sin conexión y recarga en caliente (hot reload) en vivo mediante Server-Sent Events (SSE).

## Generación de estructura y compilación

Puedes generar la estructura de proyectos iOS de Aether a partir de la plantilla inicial (`apps/templates/blank/ios`) y compilarlos con la CLI sin configurar manualmente los archivos de proyecto de Xcode:

```bash
# 1. Compile layouts and build the iOS SwiftUI harness
make build-ios

# 2. Launch on the iOS Simulator with live hot reload
make run-ios

# 3. Synchronize changes from a remote development host to a local Mac
make sync
```

Durante la compilación, la cadena de herramientas realiza automáticamente los siguientes pasos:

1.  Compila las pantallas en Compose, SwiftUI, JSX y Flutter en diseños binarios
    de interfaz precompilados.
2. Prepara los paquetes precompilados, los tokens de diseño y los estilos en `ios/Resources/`.
3. Escribe los ajustes de red del servidor de `aether_app_config.json` en `Resources/aether_network_config.json`.
4. Escribe la identidad visual de la aplicación en `Info.plist` (`CFBundleDisplayName` y `CFBundleName`).
5. Genera el catálogo de recursos de Apple (`Assets.xcassets/AppIcon.appiconset`) a partir de `src/icon.svg`.
6. Resuelve los paquetes de vistas nativas de la aplicación, los valida frente a `client_versions.json` y genera `NativeViewsRegistry.swift` a partir de los manifiestos de los paquetes.
7. Compila el arnés del paquete Swift.

## Lienzo del área visible (Viewport canvas)

La vista host (`ContentView.swift`) monta `UiViewportCanvas` para renderizar los diseños compilados de forma nativa con SwiftUI:

```swift
import AetherUXSdk
import Foundation
import SwiftUI
import aether_client_core_shared

public struct ContentView: View {
  @StateObject private var viewportState = ObservableViewportState()
  @State private var stateStore = StateStore.new()
  @State private var layoutCache: LayoutCache = {
    let cache = LayoutCache()
    let paths = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)
    let dbPath = paths[0].appendingPathComponent("aether_layout_cache.db").path

    if let storageProvider = AppleStorageProvider(databasePath: dbPath) {
      try? cache.initialize(
        storageProvider: storageProvider,
        maxGlobalBytes: 52_428_800,
        maxNamespaceBytes: nil,
        writeMode: nil
      )
    }
    return cache
  }()

  public init() {}

  public var body: some View {
    NavigationView {
      VStack {
        if viewportState.hasRoot {
          UiViewportCanvas(
            viewportState: viewportState.underlying,
            stateStore: stateStore,
            scriptModule: nil
          )
        } else {
          ProgressView("Loading Aether App...")
        }
      }
      .onAppear {
        loadNetworkConfig()
        NativeViewsRegistry.registerAll()
        loadOfflineBundle()
        startLiveStreamListener()
      }
    }
  }
}
```

## Ciclo de vida de arranque

En el siguiente diagrama se ilustra cómo se inicializa el cliente de iOS al iniciarse:

```text
┌────────────────────────────────────────────────────────┐
│ 1. Launch app                                          │
└──────────────────────────┬─────────────────────────────┘
                           ▼
┌────────────────────────────────────────────────────────┐
│ 2. Load local bundled assets (AetherBundle.load())     │
│    Render initial frame locally                        │
└──────────────────────────┬─────────────────────────────┘
                           ▼
┌────────────────────────────────────────────────────────┐
│ 3. Connect dev SSE stream (/_aether/api/v1/subscribe)  │
│    Live recomposition on code edits (hot reload)       │
└────────────────────────────────────────────────────────┘
```

1. **Arranque en frío sin conexión**: al iniciarse, `ContentView` lee los diseños empaquetados directamente desde los recursos de `Bundle.main` y renderiza el primer fotograma localmente sin esperar una respuesta de la red.
2. **Flujo de actualizaciones en vivo (SSE)**: en el modo de desarrollo, la aplicación se conecta a `http://127.0.0.1:8080/_aether/api/v1/subscribe?platform=ios` para recibir actualizaciones de la IU y deltas de estado en tiempo real a medida que editas los archivos.

## Redes e identidad visual

La canalización de compilación de iOS lee los ajustes de red e identidad visual de tu proyecto directamente desde `aether_app_config.json`:

* **Configuración de red**: configuras el host y el puerto en el bloque `server` de `aether_app_config.json`. El script de compilación escribe la configuración del endpoint para el Simulador de iOS:

  ```json
  {
    "host": "127.0.0.1",
    "port": 8080,
    "subscribe_path": "/_aether/api/v1/subscribe",
    "default_route": "/index",
    "client_version": "v1"
  }
  ```

* **Identidad visual de la aplicación**: el script de compilación completa `CFBundleDisplayName` y `CFBundleName` en `Info.plist` a partir de la propiedad `"name"` en `aether_app_config.json`.

## Flujo de trabajo de desarrollo

### Iniciar el servidor de desarrollo

Para habilitar la recarga en caliente mediante SSE en vivo mientras desarrollas, inicia el servidor de desarrollo de Aether:

```bash
bin/aether dev --app=my-app
```

> [!NOTE]
> El Simulador de iOS comparte la pila de red de tu Mac y se conecta directamente a `127.0.0.1:8080`.

### Ejecutar desde Xcode

1. Abre el proyecto en Xcode:

   ```bash
   open apps/my-app/ios
   ```

2. Selecciona un simulador de destino en la barra de herramientas superior (por ejemplo, **iPhone 15 Pro - iOS 17**).
3. Presiona `Cmd+R` para compilar y ejecutar.

### Ejecutar desde la línea de comandos

También puedes iniciar el simulador y compilar la aplicación desde tu terminal usando `xcrun` y `xcodebuild`:

```bash
# Boot the target simulator
xcrun simctl boot "iPhone 15 Pro"

# Build and run with xcodebuild
xcodebuild -scheme AetherApp -destination "platform=iOS Simulator,name=iPhone 15 Pro"
```

## Lanzamiento en producción

### Configurar el identificador del paquete (Bundle ID)

1. Inicia sesión en [Apple Developer](https://developer.apple.com), navega hasta **Certificates, Identifiers & Profiles** y registra un **App ID** (por ejemplo, `com.yourcompany.myapp`).
2. Actualiza `CFBundleIdentifier` en `apps/my-app/ios/Info.plist`:

   ```xml
   <key>CFBundleIdentifier</key>
   <string>com.yourcompany.myapp</string>
   ```

### Configurar la firma en Xcode

1. Abre `apps/my-app/ios` en Xcode.
2. Selecciona el destino **AetherApp** y abre la pestaña **Signing & Capabilities**.
3. Habilita **Automatically manage signing** y selecciona tu **Team** de Apple Developer.

### Compilar el paquete de diseños de producción

Compila el paquete de diseños de Aether para producción:

```bash
bin/aether build --mode=production --app=my-app
```

### Archivar y subir

1. Establece el destino de ejecución en la barra de herramientas de Xcode en **Any iOS Device (arm64)**.
2. Selecciona **Product** > **Archive**.
3. Cuando se abra la ventana Organizer, haz clic en **Distribute App**.
4. Selecciona **App Store Connect** y haz clic en **Upload**.

### Enviar a App Store Connect

1. Abre [App Store Connect](https://appstoreconnect.apple.com), selecciona **My Apps** y elige tu aplicación.
2. Verifica la compilación subida en **TestFlight**.
3. Completa los metadatos de tu ficha de App Store (capturas de pantalla, descripción, palabras clave y detalles de privacidad).
4. Adjunta la compilación y haz clic en **Submit for Review**.

## Informes de errores en tiempo de ejecución y registros

Durante el desarrollo, el SDK de iOS captura las excepciones no controladas en tiempo de ejecución y las reenvía al servidor de desarrollo:

* **Informes de fallos**: captura excepciones no controladas con trazas de pila (backtraces) formateadas en simuladores de iOS y dispositivos conectados.
* **Registros unificados**: los errores de iOS capturados aparecen en la pestaña **Console** de Studio y se pueden inspeccionar desde la terminal con `bin/aether logs --source ios`.
