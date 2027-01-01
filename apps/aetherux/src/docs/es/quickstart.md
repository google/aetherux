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
title: "Integrar IU generada por IA"
sidebar_title: "Integrar IU generada por IA"
description: "Compila superficies en Compose, SwiftUI, JSX, Flutter o A2UI generadas por un LLM en tiempo de solicitud y renderízalas dentro de un sandbox de capacidades no confiable en Android, iOS, Web, Flutter y React Native."
layout: "default"
---

Renderiza IU generada por un LLM o un servicio de backend en tiempo de
solicitud dentro de tu app existente de Android, iOS, Web, Flutter o React
Native, sin `eval`, ejecución arbitraria de JavaScript ni un `WebView`.

Tu servidor compila código generado por el modelo en Compose (`.kt`),
SwiftUI (`.swift`), JSX (`.tsx`) o Flutter (`.dart`) en `5 a 38 ms` a una
carga útil de Protocol Buffer de solo datos (`.pb`), y `AetherHost` la monta
dentro de un **sandbox de capacidades no confiable** usando controles reales
de la plataforma (`60/120 fps`, modo oscuro del sistema y Dynamic Type).
Para transmitir token por token con el protocolo A2UI, consulta
[Transmitir superficies A2UI en vivo](a2ui).

![Canalización de IU con IA en tiempo de solicitud que muestra un agente de backend generando IU .kt o .tsx, el compilador en Rust produciendo un Protocol Buffer de solo datos y un AST de CEL en 5 a 38 ms, y AetherHost montando una superficie nativa no confiable mientras bloquea el acceso a la autenticación del host, el almacenamiento y los endpoints no autorizados](/images/docs/embed_sandbox_flow.png)

## Cómo protege el sandbox no confiable a tu app host

Montar una ruta generada por un agente como **no confiable** aplica cinco
límites estrictos en tiempo de ejecución en todas las plataformas:

*   **Carga útil de red de solo datos**: Los diseños declarativos, enlaces y
    actualizaciones de estado se compilan en nodos de Protocol Buffer y AST
    de CEL acotados. Con `"scripting": "disabled"`, las compilaciones
    móviles no incluyen ningún motor de JavaScript.
*   **Confinamiento de estado en `sandbox.*`**: Las superficies no
    confiables solo pueden leer y escribir claves efímeras `sandbox.*` (que
    se purgan automáticamente al navegar), nunca `session.*` del host,
    `storage.*` persistente ni credenciales `sys.auth.*`.
*   **RPC en lista de permitidos (`sandbox.allowed_rpc`)**: Los formularios
    y las acciones del servidor solo pueden enviar solicitudes a rutas
    relativas que autorices explícitamente; las URL no incluidas fallan.
*   **Puentes del host opcionales (`allowUntrusted`)**: Las funciones del
    host, las vistas nativas personalizadas y las lecturas del portapapeles
    se bloquean a menos que se registren explícitamente con
    `allowUntrusted = true`. Las herramientas marcadas con
    `consequential: true` requieren confirmación humana mediante formulario
    (`AE1099`).
*   **Ejecución acotada**: Los controladores de eventos tienen un límite de
    8 comandos declarativos (`AE1040`), las llamadas modales
    `alert`/`confirm` se degradan a avisos no bloqueantes dentro de la
    superficie y los scripts web (cuando están habilitados) se ejecutan
    dentro de un `<iframe>` aislado con origen `null`.

## Compila IU en tiempo de solicitud en tu backend

Cuando tu backend o agente genera un componente en tiempo de solicitud (por
ejemplo, una tarjeta interactiva de aprobación de viaje en Compose o JSX),
compílalo en el mismo proceso en `5 a 38 ms` con la CLI del compilador en
Rust o mediante [FFI C-ABI](server#in-process-native-ffi-and-host-adapters)
y devuelve los bytes `.pb`:

```bash
aether compile response_card.kt --scripting=disabled -o response_card.pb
```

## Monta una superficie no confiable en tu app host

SDK mínimos de plataforma: Android 8.0 (API 26, Compose 1.5), iOS 18.0
(Xcode 16), Chrome 90 / Safari 14 / Firefox 88, Flutter 3.32 o React Native
0.76 (New Architecture).

=== "Android"

Agrega `com.google.aetherux:aether-compose`, mantén
`viewport.isTrusted = false` (el valor predeterminado) con una lista
`allowedRpc` explícita y aplica los bytes `.pb`:

<!-- snippet: host -->

```kotlin
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import com.google.aetherux.render.AetherHost
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.applySerializedLayout

@Composable
fun AgentResponseSlot(layoutBytes: ByteArray) {
  val viewport = remember { AetherHostState() }
  val stateStore = remember { StateStore() }

  DisposableEffect(layoutBytes) {
    viewport.isTrusted = false
    viewport.allowedRpc = listOf("/api/agent/action")
    applySerializedLayout(layoutBytes, viewport, stateStore)
    onDispose {
      viewport.close()
      stateStore.close()
    }
  }

  AetherHost(
    viewportState = viewport,
    stateStore = stateStore,
  )
}
```

=== "iOS"

Agrega el paquete Swift `AetherSwiftUI` (`AetherUXSdk`) y pasa
`trust: .untrusted(route:allowedRpc:)` a `AetherHost`:

<!-- snippet: host -->

```swift
import AetherUXSdk
import Foundation
import SwiftUI
import aether_client_core_shared

struct AgentResponseSlot: View {
  let layoutBytes: Data

  @State private var viewport = AetherHostState()
  @State private var stateStore = StateStore()

  var body: some View {
    AetherHost(
      viewportState: viewport,
      stateStore: stateStore,
      trust: .untrusted(
        route: "/agent/card",
        allowedRpc: ["/api/agent/action"]
      )
    )
    .onAppear {
      try? applySerializedLayout(
        bytes: layoutBytes,
        viewportState: viewport,
        stateStore: stateStore
      )
    }
  }
}
```

=== "Web"

Compila la superficie con `aether build` (cualquier ruta omitida de
`sandbox.trusted_routes` en `aether_app_config.json` se ejecuta como no
confiable) e integra la página de la ruta servida en tu app host (por ejemplo,
mediante un `<iframe>` o como una [app de MCP](web)). Está previsto un paquete
npm independiente para el elemento personalizado `<aether-host>`;
`@aetherux/react` no está publicado.

=== "Flutter"

Agrega `aether_flutter` en `pubspec.yaml`, carga los bytes `.pb` compilados
en un `RuntimeController` y monta `AetherHost`:

<!-- snippet: host -->

```dart
import 'dart:typed_data';
import 'package:aether_flutter/aether_flutter.dart';
import 'package:flutter/material.dart';

class AgentResponseSlot extends StatefulWidget {
  const AgentResponseSlot({super.key, required this.layoutBytes});
  final Uint8List layoutBytes;

  @override
  State<AgentResponseSlot> createState() => _AgentResponseSlotState();
}

class _AgentResponseSlotState extends State<AgentResponseSlot> {
  late final RuntimeController _controller;

  @override
  void initState() {
    super.initState();
    _controller = RuntimeController()..loadLayoutBytes(widget.layoutBytes);
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return AetherHost(controller: _controller);
  }
}
```

=== "React Native"

Instala `@aetherux/react-native` y pasa `trust="untrusted"`:

<!-- snippet: skip -->

```tsx
import { AetherHost } from '@aetherux/react-native';

export function AgentResponseSlot({ tripId }: { tripId: string }) {
  return (
    <AetherHost
      source="https://ui.example.com/agent/card"
      trust="untrusted"
      state={{ 'sandbox.trip_id': tripId }}
      style={{ height: 260 }}
    />
  );
}
```

## Próximos pasos

*   Transmite fragmentos incrementales de A2UI mediante SSE a medida que
    llegan los tokens en [Transmitir superficies A2UI en vivo](a2ui).
*   Configura la sincronización de estado, la liberación del ciclo de vida y
    las compilaciones ligeras para [Android](android), [iOS](ios),
    [Web](web), [Flutter](flutter) o [React Native](react_native).
*   Expón callbacks aprobados explícitamente y widgets personalizados en
    [Funciones del host](host_functions) y [Vistas nativas](native_views).
*   Sirve diseños en tiempo de solicitud en el mismo proceso o mediante
    HTTP/2 en [Configurar el servidor](server) y [Autenticación](auth).
