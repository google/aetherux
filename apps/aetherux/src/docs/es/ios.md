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

El SDK de iOS de Aether (`AetherUXSdk`) renderiza diseños binarios de IU
precompilados y superficies de agentes en vivo de [A2UI](a2ui) directamente
mediante vistas nativas de SwiftUI, sin `WKWebView` ni puentes de JavaScript en
las rutas declarativas. Puedes integrar `AetherHost` dentro de una tarjeta
individual, `.sheet` o `UIHostingController` en una aplicación de iOS existente,
o compilar y publicar una aplicación independiente de iOS desde la CLI.

> [!TIP] Además de usar iOS como entorno de ejecución de cliente, tu equipo
> puede crear pantallas multiplataforma directamente en SwiftUI
> (`struct Screen: View` con `@State`, `@AppStorage`, `@SceneStorage` y
> `@ViewBuilder`) ejecutando `bin/aether init my-app --dialect=swiftui` o
> `bin/aether migrate <src> --from=swiftui`. Cada ruta `.swift` se compila sin
> Xcode hacia las mismas cargas útiles nativas en Android, iOS, Web y Flutter.

## Integra `AetherHost` en una aplicación de iOS existente

Monta `AetherHost` dentro de cualquier `View` existente de SwiftUI (o
envuélvelo en `UIHostingController` para pantallas de UIKit) para renderizar una
superficie inalámbrica controlada por el servidor o una tarjeta de agente A2UI
en entorno aislado junto con tus vistas nativas actuales:

<!-- snippet: host -->

```swift
import AetherUXSdk
import Foundation
import SwiftUI
import aether_client_core_shared

public struct CheckoutPromoSection: View {
  let cartTotalCents: Int
  let onApplyCoupon: @Sendable (String) -> Void

  @State private var viewportState = AetherHostState()
  @State private var stateStore = StateStore()

  public var body: some View {
    VStack(alignment: .leading, spacing: 12) {
      Text("Recommended offer")
        .font(.headline)

      AetherHost(
        viewportState: viewportState,
        stateStore: stateStore,
        trust: .hostOwned
      )
    }
    .padding(16)
    .onAppear {
      stateStore.setState(key: "cart.total_cents", value: String(cartTotalCents))
      HostFunctionRegistry.shared.register("shop.applyCoupon") { call in
        if let code = call.args["code"] {
          onApplyCoupon(code)
        }
        return nil
      }
    }
    .onChange(of: cartTotalCents) { newValue in
      stateStore.setState(key: "cart.total_cents", value: String(newValue))
    }
    .onDisappear {
      HostFunctionRegistry.shared.unregister("shop.applyCoupon")
    }
  }
}
```

Puntos clave de integración al incrustar superficies en una aplicación de iOS
existente:

*   **Confianza explícita de ruta (`RouteTrust`)**: pasa `.hostOwned` para rutas
    propias empaquetadas o servidas por tu backend, o
    `RouteTrust.untrusted(route: "/agent/card", allowedRpc: [...])` para
    confinar la IU dinámica o generada por agentes a claves de estado
    `sandbox.*` y a una lista explícita de llamadas RPC permitidas.
*   **Estado bidireccional (`StateStore`)**: envía estado de Swift hacia la
    superficie integrada con `stateStore.setState(key:value:)` y lee u observa
    las actualizaciones a través de `ObservableStateStore`.
*   **Devoluciones de llamada del host (`HostFunctionRegistry`)**: registra
    clausuras de Swift con `HostFunctionRegistry.shared.register("...")` para
    que los diseños puedan activar hojas nativas de Apple Pay, transiciones de
    navegación o llamadas de analítica mediante `Aether.host("...")`. Consulta
    [Funciones del host](host_functions).
*   **Vistas nativas personalizadas**: expón componentes existentes de SwiftUI o
    `UIViewRepresentable` (como vistas de MapKit, RealityKit o Lottie) como
    paquetes de vistas nativas con control de versiones y respaldo automático en
    el servidor para compilaciones anteriores en App Store. Consulta
    [Vistas nativas](native_views).

## Compila y publica una aplicación de iOS greenfield

Si estás creando una aplicación multiplataforma greenfield para Android, iOS,
Web y Flutter —o iniciando el arnés de iOS para probar rutas integradas—, puedes
generar y compilar el proyecto desde `apps/templates/blank/ios` sin configurar
manualmente archivos de proyecto de Xcode:

```bash
# 1. Compile layouts and build the iOS SwiftUI harness
make build-ios

# 2. Launch on the iOS Simulator with live hot reload
make run-ios

# 3. Synchronize changes from a remote development host to a local Mac
make sync
```

Durante la compilación, la cadena de herramientas ejecuta siete pasos
automáticamente:

1.  Compila las pantallas de Compose, SwiftUI, JSX y Flutter en diseños binarios
    de IU precompilados.
2. Prepara los paquetes precompilados, los tokens de diseño y los estilos en `ios/Resources/`.
3. Escribe los ajustes de red del servidor de `aether_app_config.json` en `Resources/aether_network_config.json`.
4. Escribe la identidad visual de la aplicación en `Info.plist` (`CFBundleDisplayName` y `CFBundleName`).
5. Genera el catálogo de recursos de Apple (`Assets.xcassets/AppIcon.appiconset`) a partir de `src/icon.svg`.
6. Resuelve los paquetes de vistas nativas de la aplicación, los valida frente a `client_versions.json` y genera `NativeViewsRegistry.swift` a partir de los manifiestos de los paquetes.
7. Compila el arnés del paquete Swift.

### Monta `AetherHost` en una `ContentView` independiente

En una aplicación independiente, `ContentView.swift` inicializa el
almacenamiento persistente en caché de diseños con SQLite y monta
`AetherHost` como la vista raíz:

<!-- snippet: host
enum NativeViewsRegistry { static func registerAll() {} }
func loadNetworkConfig() {}
func loadOfflineBundle() {}
func startLiveStreamListener() {}
-->

```swift
import AetherUXSdk
import Foundation
import SwiftUI
import aether_client_core_shared

public struct ContentView: View {
  @State private var viewportState = AetherHostState()
  @State private var stateStore = StateStore()
  @State private var isReady = false
  @State private var layoutCache: LayoutCache = {
    let cache = LayoutCache()
    let paths = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)
    let dbPath = paths[0].appendingPathComponent("aether_layout_cache.db").path

    if let storageProvider = StorageProvider(databasePath: dbPath) {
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
    NavigationStack {
      Group {
        if isReady {
          AetherHost(
            viewportState: viewportState,
            stateStore: stateStore,
            trust: .hostOwned,
            layoutCache: layoutCache
          )
        } else {
          ProgressView("Loading app...")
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

### Ciclo de vida de arranque

En el siguiente diagrama se ilustra cómo se inicializa el cliente de iOS al
abrirse:

```text
┌────────────────────────────────────────────────────────┐
│ 1. Launch app                                          │
└──────────────────────────┬─────────────────────────────┘
                           ▼
┌────────────────────────────────────────────────────────┐
│ 2. Load local bundled assets                           │
│    Render initial frame locally                        │
└──────────────────────────┬─────────────────────────────┘
                           ▼
┌────────────────────────────────────────────────────────┐
│ 3. Connect dev SSE stream (/_aether/api/v1/subscribe)  │
│    Live recomposition on code edits (hot reload)       │
└────────────────────────────────────────────────────────┘
```

1. **Arranque en frío sin conexión**: al iniciarse, `ContentView` lee los diseños empaquetados directamente desde los recursos de `Bundle.main` y renderiza el primer fotograma localmente sin esperar una respuesta de la red.
2.  **Flujo de actualizaciones en vivo (SSE)**: en el modo de desarrollo, la
    aplicación se conecta a
    `http://127.0.0.1:8080/_aether/api/v1/subscribe?platform=ios` para recibir
    actualizaciones de IU en tiempo real y deltas de estado a medida que editas
    los archivos.

### Configura la red y la identidad visual

La canalización de compilación de iOS lee los ajustes de red e identidad visual de tu proyecto directamente desde `aether_app_config.json`:

*   **Configuración de red**: configura el host y el puerto en el bloque
    `server` de `aether_app_config.json`. El script de compilación escribe la
    configuración del endpoint para el Simulador de iOS:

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

## Ejecuta durante el desarrollo

### Inicia el servidor de desarrollo

Para habilitar la recarga en caliente mediante SSE en vivo mientras desarrollas, inicia el servidor de desarrollo de Aether:

```bash
bin/aether dev --app=my-app
```

> [!NOTE]
> El Simulador de iOS comparte la pila de red de tu Mac y se conecta directamente a `127.0.0.1:8080`.

### Ejecuta desde Xcode

1. Abre el proyecto en Xcode:

   ```bash
   open apps/my-app/ios
   ```

2.  Selecciona un simulador de destino en la barra de herramientas superior (por
    ejemplo, **iPhone 16 Pro**).
3. Presiona `Cmd+R` para compilar y ejecutar.

### Ejecuta desde la línea de comandos

También puedes arrancar el simulador y compilar la aplicación desde tu terminal
con `xcrun` y `xcodebuild`:

```bash
# Boot the target simulator
xcrun simctl boot "iPhone 16 Pro"

# Build and run with xcodebuild
xcodebuild -scheme AetherApp -destination "platform=iOS Simulator,name=iPhone 16 Pro"
```

## Publica una versión en producción

### Configura el identificador del paquete

1. Inicia sesión en [Apple Developer](https://developer.apple.com), navega hasta **Certificates, Identifiers & Profiles** y registra un **App ID** (por ejemplo, `com.yourcompany.myapp`).
2. Actualiza `CFBundleIdentifier` en `apps/my-app/ios/Info.plist`:

   ```xml
   <key>CFBundleIdentifier</key>
   <string>com.yourcompany.myapp</string>
   ```

### Configura la firma en Xcode

1. Abre `apps/my-app/ios` en Xcode.
2. Selecciona el destino **AetherApp** y abre la pestaña **Signing & Capabilities**.
3. Habilita **Automatically manage signing** y selecciona tu **Team** de Apple Developer.

### Compila el paquete de diseños de producción

Compila el paquete de diseños de Aether para producción:

```bash
bin/aether build --mode=production --app=my-app
```

En el caso de un host para desarrolladores (`"app_kind": "dev_host"`) destinado
a App Store o TestFlight, agrega `--distribution store` para que el paquete
utilice `sandbox.external_routes.store.allow` en lugar de `allow`.

### Archiva y sube la aplicación

1. Establece el destino de ejecución en la barra de herramientas de Xcode en **Any iOS Device (arm64)**.
2. Selecciona **Product** > **Archive**.
3. Cuando se abra la ventana Organizer, haz clic en **Distribute App**.
4. Selecciona **App Store Connect** y haz clic en **Upload**.

### Envía a App Store Connect

1. Abre [App Store Connect](https://appstoreconnect.apple.com), selecciona **My Apps** y elige tu aplicación.
2. Verifica la compilación subida en **TestFlight**.
3. Completa los metadatos de tu ficha de App Store (capturas de pantalla, descripción, palabras clave y detalles de privacidad).
4. Adjunta la compilación y haz clic en **Submit for Review**.

## Inspecciona errores y registros en tiempo de ejecución

Durante el desarrollo, el SDK de iOS captura las excepciones no controladas en tiempo de ejecución y las reenvía al servidor de desarrollo:

*   **Informes de fallos**: captura excepciones no controladas con trazas de
    pila formateadas en simuladores de iOS y dispositivos conectados.
*   **Registros unificados**: los errores de iOS capturados aparecen en la
    pestaña **Console** de Studio y se pueden consultar desde tu terminal con
    `bin/aether logs --source ios`.
