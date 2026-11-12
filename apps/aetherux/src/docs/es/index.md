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
title: "Descripción general"
sidebar_title: "Descripción general"
layout: "default"
---

Aether es un framework de interfaz de usuario nativa con prioridad en la IA para
Android, iOS, la Web y Flutter que ofrece actualizaciones rápidas controladas
por el servidor. Puedes integrar Aether como una superficie de interfaz de
usuario controlada por el servidor dentro de una aplicación existente, o usar
Aether para crear una aplicación multipantalla.

## Arquitectura central y modelo mental

*   **Creación con prioridad en la IA**: **Compose** (`--dialect=compose`, el
    dialecto predeterminado), **SwiftUI** (`--dialect=swiftui`), **JSX**
    (`--dialect=jsx`) y **Flutter** (`--dialect=flutter`) son dialectos de
    creación de primera clase que se compilan en menos de un milisegundo en Rust
    puro sin sobrecarga de JVM ni Xcode.
* **Representación intermedia (IR) multiplataforma**: las pantallas se compilan en una representación intermedia ligera, compacta e independiente de la plataforma, estilizada con tokens de diseño estándar del W3C.
* **Renderizado nativo**:
  - **Android**: Jetpack Compose nativo (`UiViewportCanvas`) con accesibilidad completa.
  - **iOS y macOS**: SwiftUI nativo (`UiViewportCanvas`) con accesibilidad completa.
  - **Web**: HTML semántico con un entorno de ejecución ligero en JS y accesibilidad completa.
* **Extensibilidad**: crea componentes personalizados puramente a partir de primitivas multiplataforma de Aether, o registra componentes nativos totalmente personalizados (como una tarjeta personalizada, un mapa o un reproductor de video optimizado para cada plataforma) mediante el protocolo de Vistas Nativas (`src/native_views/`) con renderizado de respaldo automático y control por versión.

## Cómo funciona

Creas componentes en Compose, SwiftUI, JSX o Flutter, los compilas en un paquete
binario compacto y los envías a los clientes nativos y web.

## Plataformas compatibles

En la siguiente tabla se muestran las plataformas compatibles, sus renderizadores principales y las versiones mínimas requeridas:

| Plataforma | Renderizador principal | Versión mínima |
| :--- | :--- | :--- |
| **Android** | Jetpack Compose | Android 8.0+ (API 26+), Compose 1.5+ |
| **iOS** | SwiftUI | iOS 15.0+ |
| **Web** | HTML y JavaScript | Chrome 90+, Safari 14+, Firefox 88+, Edge 90+ |

## Creación

Puedes crear pantallas de Aether en Compose (predeterminado), SwiftUI, JSX,
Flutter o Markdown. Tu pestaña de idioma seleccionada persiste en todas las
páginas de documentación. En el siguiente ejemplo se muestra un contador
interactivo escrito en Compose, SwiftUI, JSX y Flutter:

\=== "Compose"

```kotlin
import androidx.compose.runtime.*
import com.google.aetherux.dsl.*

@Composable
fun Counter() {
  var count by remember { mutableStateOf(0) }

  Row(
    horizontalArrangement = Arrangement.spacedBy(8.dp),
    verticalAlignment = Alignment.CenterVertically,
  ) {
    Text("Count: $count", fontSize = 18.sp, fontWeight = FontWeight.Bold)
    Button(onClick = { count += 1 }) {
      Text("Increment")
    }
  }
}
```

\=== "SwiftUI"

```swift
import SwiftUI

@Screen(title: "Counter")
struct Counter: View {
  @State private var count = 0

  var body: some View {
    HStack(spacing: 8) {
      Text("Count: \(count)")
        .font(.system(size: 18, weight: .bold))
      Button("Increment") {
        count += 1
      }
    }
  }
}
```

\=== "JSX"

```jsx
import { Stack, Text, Button, useState } from 'aetherux';

export function Counter() {
  const [count, setCount] = useState(0);

  return (
    <Stack direction="horizontal" spacing={8} alignment="center">
      <Text style={{ fontSize: 18, fontWeight: "bold" }}>Count: {count}</Text>
      <Button title="Increment" onClick={() => setCount(c => c + 1)} />
    </Stack>
  );
}
```

\=== "Flutter"

```dart
import 'package:flutter/material.dart';
import 'package:aether_flutter/aether_flutter.dart';

@Screen(title: 'Counter')
class Counter extends StatefulWidget {
  const Counter({super.key});

  @override
  State<Counter> createState() => _CounterState();
}

class _CounterState extends State<Counter> {
  int count = 0;

  @override
  Widget build(BuildContext context) {
    return Row(
      spacing: 8,
      crossAxisAlignment: CrossAxisAlignment.center,
      children: [
        Text(
          'Count: $count',
          style: const TextStyle(fontSize: 18, fontWeight: FontWeight.bold),
        ),
        ElevatedButton(
          onPressed: () => setState(() => count += 1),
          child: const Text('Increment'),
        ),
      ],
    );
  }
}
```

## Próximos pasos

* **[Guía de inicio rápido](quickstart)**: crea y ejecuta tu primer proyecto de Aether en cinco minutos.
* **[Generación de código con IA y de diseño a código](ai_codegen)**: genera pantallas con componentes semánticos sin CSS o traduce diseños con `bin/aether inspect`.
* **[UI generativa con A2UI](a2ui)**: crea y transmite superficies declarativas de [A2UI](https://a2ui.org) en aplicaciones multiplataforma.
* **[Primitivas de diseño](primitives)**: explora contenedores de diseño como `Box`, `Stack` y `ScrollView`.
* **[Estado y reactividad](state)**: descubre cómo funcionan juntos el estado local, el almacenamiento del cliente y los datos del servidor.
* **[SDK de cliente](android)**: integra Aether en aplicaciones existentes de Android, iOS o la Web.
