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
title: "Integración con Flutter"
sidebar_title: "Integración con Flutter"
layout: "default"
---

Aether proporciona un SDK de cliente opcional para Flutter
(`package:aether_flutter`) respaldado por el núcleo compartido en Rust mediante
`dart:ffi`, con empaquetado de recursos sin conexión y recarga en caliente en
vivo a través de Server-Sent Events (SSE). Puedes integrar `AetherHost` como una
superficie inalámbrica controlada por el servidor o de [A2UI](a2ui) dentro de
una aplicación de Flutter existente, o bien generar y distribuir un destino
independiente de Flutter junto con Android, iOS y Web.

> [!TIP] Además de usar Flutter como entorno de ejecución de cliente, los
> equipos con bases de código existentes en Flutter pueden crear pantallas
> multiplataforma de Aether directamente en Dart (`StatelessWidget` y
> `StatefulWidget` con `package:flutter/material.dart`) ejecutando
> `bin/aether init my-app --dialect=flutter` o
> `bin/aether migrate <src> --from=flutter`. Cada ruta `.dart` se compila en las
> mismas cargas útiles de IU nativa y HTML con SSR para Android, iOS, Web y
> Flutter.

## Integra `AetherHost` en una aplicación de Flutter existente

Integra `AetherHost` dentro de cualquier árbol de widgets existente de Flutter
para renderizar diseños compilados o tarjetas de agentes A2UI en transmisión, y
comparte estado y devoluciones de llamada con tu aplicación host mediante
`StateBridge`:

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
          // Trigger native Flutter checkout flow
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

## Genera y compila un destino greenfield de Flutter

En aplicaciones multiplataforma greenfield, Flutter es una plataforma de destino
opcional. Agrega `"flutter"` al arreglo `"platforms"` en
`aether_app_config.json`, o pasa `--platform=flutter` a la CLI:

```bash
# 1. Scaffold a project with Flutter enabled
bin/aether init my-app --platform=flutter

# 2. Compile layouts and stage the Flutter package in apps/my-app/flutter/
bin/aether build my-app --platform=flutter

# 3. Verify Flutter toolchain prerequisites (Flutter SDK, Dart FFI)
bin/aether doctor --platform=flutter
```

Durante la compilación, la cadena de herramientas ejecuta cuatro pasos
automáticamente:

1.  Compila las pantallas de Compose, SwiftUI, JSX y Flutter (`.dart`) en
    diseños binarios de IU precompilados.
2.  Prepara los paquetes precompilados, los tokens de diseño y el estado inicial
    en `flutter/assets/aether/`.
3.  Genera `flutter/lib/aether_bundle.dart` con los metadatos de rutas y los
    ajustes de red de `aether_app_config.json`.
4.  Resuelve los paquetes de vistas nativas de la aplicación, fusiona
    `pubspec_deps` en `pubspec.yaml` y genera
    `flutter/lib/native/native_views_registry.dart` a partir de los manifiestos
    de los paquetes.

### Ciclo de vida de arranque

En el siguiente diagrama se ilustra cómo se inicializa el cliente de Flutter al
abrirse:

```text
┌────────────────────────────────────────────────────────┐
│ 1. Launch app                                          │
└──────────────────────────┬─────────────────────────────┘
                           ▼
┌────────────────────────────────────────────────────────┐
│ 2. Load local bundled assets (AppBundle.load())        │
│    Render initial frame locally                        │
└──────────────────────────┬─────────────────────────────┘
                           ▼
┌────────────────────────────────────────────────────────┐
│ 3. Connect dev SSE stream (/_aether/api/v1/subscribe)  │
│    Live subtree rebuilds on code edits (hot reload)    │
└────────────────────────────────────────────────────────┘
```

1.  **Arranque en frío sin conexión**: al iniciarse, `AppScreen` lee los diseños
    empaquetados directamente desde los recursos de Flutter (`assets/aether/`) y
    renderiza el primer fotograma localmente sin esperar una respuesta de la
    red.
2.  **Flujo de actualizaciones en vivo (SSE)**: en el modo de desarrollo,
    `SseClient` se conecta a `/_aether/api/v1/subscribe?platform=flutter` para
    recibir actualizaciones de IU en tiempo real y deltas de estado a medida que
    editas los archivos.

### Configura la red y la identidad visual

La canalización de compilación de Flutter lee los ajustes de red e identidad
visual de tu proyecto directamente desde `aether_app_config.json`:

*   **Configuración de red**: configura el host y el puerto en el bloque
    `server` de `aether_app_config.json`. El script de preparación escribe la
    configuración del endpoint en `lib/aether_bundle.dart`:

    ```json
    {
      "host": "127.0.0.1",
      "port": 8080,
      "subscribe_path": "/_aether/api/v1/subscribe",
      "default_route": "/index",
      "client_version": "v1"
    }
    ```

*   **Identidad visual de la aplicación**: el script de compilación completa el
    título de la aplicación en `AppBundle` y `pubspec.yaml` a partir de la
    propiedad `"name"` en `aether_app_config.json`.

## Ejecuta durante el desarrollo

### Inicia el servidor de desarrollo

Para habilitar la recarga en caliente mediante SSE en vivo mientras desarrollas,
inicia el servidor de desarrollo de Aether:

```bash
bin/aether dev --app=my-app
```

### Ejecuta con la CLI de Flutter

Navega al directorio preparado de Flutter e inicia la aplicación en tu
dispositivo de destino:

```bash
cd apps/my-app/flutter
flutter run
```

## Inspecciona errores y registros en tiempo de ejecución

Durante el desarrollo, el SDK de Flutter captura los errores no controlados de
Dart y de diseño por FFI y los reenvía al servidor de desarrollo:

*   **Informes de fallos**: captura errores no controlados en tiempo de
    ejecución, errores al adjuntar diseños y fallos de red.
*   **Registros unificados**: los errores de Flutter capturados aparecen en la
    pestaña **Console** de Studio y se pueden consultar desde tu terminal con
    `bin/aether logs --source flutter`.
