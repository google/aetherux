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
title: "Integrar en iOS"
sidebar_title: "iOS"
description: "Instala el SDK de SwiftUI para iOS de Aether e integra superficies nativas A2UI o dirigidas por servidor con AetherHost."
layout: "default"
---

Instala el paquete Swift `AetherSwiftUI` (`AetherUXSdk`) para integrar
superficies A2UI en vivo y dirigidas por servidor dentro de cualquier `View`
de SwiftUI, `.sheet` o `UIHostingController`. Las superficies se renderizan
directamente mediante SwiftUI sin `WKWebView` ni puente de JavaScript en las
rutas declarativas.

## Antes de comenzar

*   **Destino de implementación**: iOS 16.0 o superior.
*   **Cadena de herramientas de Swift**: Swift 5.9 o superior (compatible
    con concurrencia estricta de Swift 6).

## Instala el SDK

Agrega el paquete `AetherSwiftUI` que apunta a
`client/ios/swiftui/Package.swift` desde una copia de lanzamiento o una URL
de Git en `Package.swift` (o en Xcode desde **File** > **Add Package
Dependencies**):

<!-- snippet: skip -->

```swift
dependencies: [
  .package(path: "../aetherux/client/ios/swiftui")
],
targets: [
  .target(
    name: "YourApp",
    dependencies: [
      .product(name: "AetherUXSdk", package: "AetherSwiftUI")
    ]
  )
]
```

El paquete incluye `AetherClientCoreSharedFFI.xcframework` para el núcleo
compartido en Rust. El SDK declarativo de iOS agrega `3.3 MB` comprimidos a
un archivo `.ipa`, o `4.8 MB` con el motor de JavaScript integrado para
rutas con scripts. Consulta [Por qué Aether](why#runtime-cost) para ver el
desglose completo.

## Integra `AetherHost`

Monta `AetherHost` dentro de cualquier vista de SwiftUI, aplica una carga
útil de diseño compilada con `applySerializedLayout`, sincroniza el estado
del host mediante `StateStore` y registra callbacks con
`HostFunctionRegistry`:

<!-- snippet: host -->

```swift
import AetherUXSdk
import Foundation
import SwiftUI
import aether_client_core_shared

public struct CheckoutPromoSection: View {
  let layoutBytes: Data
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
      try? applySerializedLayout(
        bytes: layoutBytes,
        viewportState: viewportState,
        stateStore: stateStore
      )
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

## Configura la confianza, el estado y los callbacks del host

*   **Confianza de ruta explícita (`RouteTrust`)**: Pasa `.hostOwned` para
    rutas propias administradas por tu backend, o
    `RouteTrust.untrusted(route: "/agent/card", allowedRpc: [...])` para
    confinar la IU dinámica o generada por un agente a claves de estado
    `sandbox.*` y a una lista explícita de RPC permitidas.
*   **Estado bidireccional (`StateStore`)**: Envía el estado de Swift a la
    superficie integrada con `stateStore.setState(key:value:)` y observa los
    cambios de la superficie mediante `ObservableStateStore`.
*   **Callbacks del host (`HostFunctionRegistry`)**: Registra clausuras de
    Swift con `HostFunctionRegistry.shared.register("...")` para que los
    diseños puedan invocar hojas de Apple Pay, navegación o analíticas con
    `Aether.host("...")`. Consulta [Funciones del host](host_functions).
*   **Vistas nativas personalizadas**: Expón componentes existentes de
    SwiftUI o `UIViewRepresentable` (como vistas de MapKit, RealityKit o
    Lottie) como paquetes condicionados por versión con respaldo automático
    en compilaciones anteriores. Consulta [Vistas nativas](native_views).

## Solución de problemas

*   **Registros unificados del entorno de ejecución**: Durante el
    desarrollo, el SDK de iOS reenvía las excepciones no capturadas y las
    trazas de pila con formato a `aether dev`. Inspecciónalas en la pestaña
    **Console** de Studio o ejecuta `aether logs --source ios`.
*   **XCFramework faltante**: Si compilas desde una copia del código fuente
    en lugar de un paquete tarball de lanzamiento, ejecuta primero
    `make build-ios` para preparar
    `Frameworks/AetherClientCoreSharedFFI.xcframework`.

## Próximos pasos

*   Transmite respuestas de agentes en vivo dentro de `AetherHost` en
    [Transmitir superficies A2UI en vivo](a2ui).
*   Compila y publica una app de iOS independiente en
    [Crear y previsualizar una app](multiplatform_apps).
*   Revisa los detalles internos del entorno de ejecución de iOS en
    [`client/ios/swiftui/README.md`](https://github.com/google/aetherux/blob/main/client/ios/swiftui/README.md).
