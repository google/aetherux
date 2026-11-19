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

Aether es un framework de IU nativa con prioridad en la IA que cuenta con un
compilador, un motor de verificación sin interfaz gráfica y un entorno de
ejecución de renderizado multiplataforma para **Android, iOS, Web y Flutter**.

## Dos formas de adoptar Aether

Puedes adoptar Aether para agregar IU generativa y actualizaciones controladas
por el servidor a una aplicación existente, o para desarrollar una nueva
aplicación multiplataforma:

*   **Integra superficies en vivo en una aplicación existente**: monta un
    `AetherHost` (o el elemento personalizado `<aether-host>`) dentro de
    cualquier pantalla, tarjeta u hoja inferior existente en [Android](android),
    [iOS](ios), [Web](web) o [Flutter](flutter). Transmite respuestas en vivo de
    agentes con [A2UI](a2ui) o entrega superficies inalámbricas controladas por
    el servidor, renderizadas con Jetpack Compose nativo, SwiftUI, HTML
    semántico y widgets de Flutter en lugar de un `WebView` o un lienzo de
    píxeles en Wasm.
*   **[Crea una aplicación multiplataforma greenfield](quickstart)**: escribe
    pantallas compartidas una sola vez en Compose, SwiftUI, JSX o Flutter y
    entrega aplicaciones nativas en **Android, iOS, Web y Flutter** con paquetes
    sin conexión, localización y actualizaciones en vivo mediante Server-Sent
    Events (SSE).

En ambos flujos de trabajo, [`bin/aether mcp`](mcp) proporciona a los agentes de
programación un ciclo rápido de verificación sin interfaz gráfica (`inspect` →
`validate` → `fix` → `fit` → `render` → `sim`) sin iniciar Xcode, Gradle ni un
navegador.

## Arquitectura central

*   **Cuatro dialectos de creación**: **Compose** (`--dialect=compose`),
    **SwiftUI** (`--dialect=swiftui`), **JSX** sin importaciones
    (`--dialect=jsx`) y **Flutter** (`--dialect=flutter`) se compilan
    rápidamente sin sobrecarga de demonios de JVM ni de Xcode hacia exactamente
    la misma representación multiplataforma.
*   **Árbol de diseño de IU**: las pantallas se compilan en un árbol
    determinista de diseño de IU con enlaces reactivos de datos, tokens de
    diseño del W3C y actualizaciones incrementales de IU.
*   **Renderizado nativo por plataforma**:
    *   **Android**: Jetpack Compose nativo (`AetherHost`) con
        compatibilidad total de accesibilidad mediante TalkBack.
    *   **iOS**: SwiftUI nativo (`AetherHost`) con compatibilidad total de
        accesibilidad mediante VoiceOver.
    *   **Web**: HTML semántico renderizado en el servidor con un entorno de
        ejecución ligero de JavaScript directo al DOM y accesibilidad completa.
    *   **Flutter**: widgets nativos de Flutter (`AetherHost`) mediante
        Dart FFI con accesibilidad completa.
*   **Interoperabilidad extensible con el host**: registra
    [funciones del host](host_functions) tipadas, expón acciones de pantalla a
    agentes de IA con `useTool`, integra [MCP Apps](mcp) o monta
    [vistas nativas](native_views) específicas de cada plataforma (como mapas,
    animaciones Lottie o escenas 3D) con renderizado de respaldo automático y
    control por versión.

## Plataformas de destino

En la siguiente tabla se muestran las plataformas compatibles, sus
renderizadores principales y las versiones mínimas del entorno de ejecución:

| Plataforma  | Renderizador principal        | Versión mínima           |
| :---------- | :---------------------------- | :----------------------- |
| **Android** | Jetpack Compose               | Android 8.0+ (API 26+),  |
:             :                               : Compose 1.5+             :
| **iOS**     | SwiftUI                       | iOS 15.0+                |
| **Web**     | HTML y JavaScript directo al  | Chrome 90+, Safari 14+,  |
:             : DOM                           : Firefox 88+, Edge 90+    :
| **Flutter** | Widgets de Flutter y Rust FFI | Flutter 3.19+, Dart 3.3+ |

## Escribe código en tu dialecto preferido

**Compose**, **SwiftUI**, **JSX**, **Flutter**, **Markdown** y **A2UI** se
compilan en la misma representación intermedia, y la pestaña de código que
selecciones se conserva en todas las páginas de documentación. Compose, SwiftUI
y Flutter usan importaciones estándar de cada plataforma, mientras que JSX
ofrece primitivas y hooks ambientales sin importaciones desde el primer momento.

En el siguiente ejemplo se muestra un componente de contador interactivo:

\=== "Compose"

```kotlin
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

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

```tsx
export function Counter() {
  const [count, setCount] = useState(0);

  return (
    <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
      <span style={{ fontSize: 18, fontWeight: 'bold' }}>Count: {count}</span>
      <button onClick={() => setCount((c) => c + 1)}>Increment</button>
    </div>
  );
}
```

\=== "Flutter"

```dart
import 'package:flutter/material.dart';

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

*   **[Guía de inicio rápido](quickstart)**: integra una superficie en vivo en
    una aplicación existente, conecta `aether mcp` o genera la estructura de una
    aplicación multiplataforma greenfield.
*   **[Servidor MCP y verificación por CLI](mcp)**: conecta las herramientas de
    verificación de Aether a un agente de programación.
*   **[Generación de código con IA](ai_codegen)**: genera pantallas con
    primitivas semánticas o ajusta maquetas de diseño con `inspect`, `fix` y
    `fit`.
*   **[A2UI y transmisión de agentes en vivo](a2ui)**: transmite superficies de
    agentes **A2UI** en tiempo real en **Android, iOS, Web y Flutter**.
*   **[SDK de cliente](android)**: integra un `AetherHost` en aplicaciones
    existentes de **Android, iOS, Web y Flutter**.
