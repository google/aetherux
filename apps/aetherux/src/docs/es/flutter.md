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
title: "Integrar en Flutter"
sidebar_title: "Flutter"
description: "Instala package:aether_flutter e integra superficies A2UI nativas o dirigidas por servidor dentro de un árbol de widgets de Flutter existente."
layout: "default"
---

Instala `package:aether_flutter` para integrar superficies A2UI en vivo y
dirigidas por servidor dentro de cualquier árbol de widgets de Flutter. El
SDK renderiza widgets nativos de Flutter respaldados por el núcleo
compartido de Rust mediante `dart:ffi`.

## Antes de empezar

*   **SDK de Flutter**: 3.32 o superior.
*   **SDK de Dart**: 3.6 o superior.

## Instala el paquete

Agrega `aether_flutter` como dependencia de Git en `pubspec.yaml`:

```yaml
dependencies:
  aether_flutter:
    git:
      url: https://github.com/google/aetherux.git
      path: client/flutter/sdk
      ref: main
```

Ejecuta `flutter pub get` para obtener el paquete. Para enlazar en su lugar
con una copia local del repositorio, reemplaza `git:` por
`path: ../aetherux/client/flutter/sdk`.

El SDK declarativo de Flutter agrega `2.4 MB` comprimidos a una app de
Flutter existente, o `4.0 MB` al incluir el motor de JavaScript integrado
para rutas con scripts. Consulta [Por qué Aether](why#runtime-cost) para
ver el desglose completo.

## Integra `AetherHost`

Crea un `RuntimeController`, carga los bytes del diseño compilado, adjunta
un `StateBridge` para el estado compartido y los callbacks del host, y
monta `AetherHost` en tu árbol de widgets:

<!-- snippet: host -->

```dart
import 'dart:typed_data';
import 'package:aether_flutter/aether_flutter.dart';
import 'package:flutter/material.dart';

class CartHostPage extends StatefulWidget {
  const CartHostPage({super.key, required this.initialLayoutBytes});
  final Uint8List initialLayoutBytes;

  @override
  State<CartHostPage> createState() => _CartHostPageState();
}

class _CartHostPageState extends State<CartHostPage> {
  late final RuntimeController _controller;
  late final StateBridge _bridge;

  @override
  void initState() {
    super.initState();
    _controller = RuntimeController();
    _controller.loadLayoutBytes(widget.initialLayoutBytes);

    _bridge = StateBridge.fromController(_controller)
      ..setInt('cart.count', 2)
      ..registerHostFunction(
        'checkout',
        (instanceId, args, payload, payloadType) async {
          // Trigger native Flutter checkout flow.
          return null;
        },
      );
  }

  @override
  void dispose() {
    _bridge.dispose();
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      body: AetherHost(controller: _controller),
    );
  }
}
```

## Conecta el estado, las funciones del host y las herramientas de agentes

*   **Estado bidireccional (`StateBridge`)**: Envía valores de Dart a la
    superficie integrada con `setInt`, `setString` o `setBool`, y
    suscríbete a las mutaciones de la superficie sin reconstruir toda la
    página.
*   **Callbacks del host**: Registra controladores asíncronos de Dart con
    `registerHostFunction` para que los diseños puedan activar la
    navegación del host o complementos de la plataforma mediante
    `Aether.host("...")`. Consulta [Funciones del host](host_functions).
*   **Herramientas de agentes**: Expón las acciones de pantalla registradas
    mediante `useTool` a los agentes del host con `AgentToolBridge`.
*   **Liberación determinista**: Llama a `_bridge.dispose()` y
    `_controller.dispose()` en `State.dispose()` para liberar de inmediato
    los descriptores FFI de Rust.

## Solución de problemas

*   **Registros unificados del entorno de ejecución**: Durante el
    desarrollo, el SDK de Flutter reenvía los errores no capturados de Dart
    y de diseño FFI a `aether dev`. Inspecciónalos en la pestaña
    **Console** de Studio o ejecuta `aether logs --source flutter`.
*   **Carga de la biblioteca FFI**: Ejecuta
    `aether doctor --platform=flutter` para verificar que los recursos
    nativos de Dart y la biblioteca compartida del núcleo de Rust estén
    preparados.

## Siguientes pasos

*   Transmite respuestas de agentes en vivo en `AetherHost` en
    [Transmitir superficies A2UI en vivo](a2ui).
*   Compila y distribuye un destino de Flutter independiente en
    [Crear y previsualizar una app](multiplatform_apps).
*   Revisa el funcionamiento interno del entorno de ejecución de Flutter en
    [`client/flutter/README.md`](https://github.com/google/aetherux/blob/main/client/flutter/README.md).
