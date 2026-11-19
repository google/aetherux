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
title: "Guía de inicio rápido"
layout: "default"
---

Puedes adoptar Aether para agregar IU generativa y actualizaciones controladas
por el servidor a una aplicación existente, o para desarrollar una nueva
aplicación multiplataforma:

*   **[Integra superficies en vivo en una aplicación existente](#embed-live-surfaces-in-an-existing-app)**:
    monta un `AetherHost` dentro de una aplicación existente
    en **Android, iOS, Web y Flutter** para transmitir IU de agentes con
    [A2UI](a2ui) o entregar superficies inalámbricas controladas por el
    servidor.
*   **[Genera la estructura de una aplicación multiplataforma greenfield](#scaffold-a-greenfield-multiplatform-app)**:
    escribe pantallas compartidas una sola vez y previsualízalas en todas las
    plataformas con recarga en caliente en vivo y vista previa en teléfono.

En cualquiera de los dos flujos de trabajo, conecta [`aether mcp`](mcp) a un
agente de programación para obtener una verificación rápida sin interfaz
gráfica.

## Instala la CLI de Aether

Instala los binarios precompilados de la CLI y del entorno de ejecución de
AetherUX directamente desde GitHub:

```bash
curl -fsSLO https://raw.githubusercontent.com/google/aetherux/main/install.sh
sh install.sh
```

Si prefieres compilar desde el código fuente, clona el repositorio y ejecuta
`make doctor` y `make setup`:

```bash
git clone https://github.com/google/aetherux.git
cd aetherux
make doctor
make setup
```

El comando `make doctor` comprueba las siguientes herramientas locales:

*   **Python 3.9+**: empaquetado de recursos y orquestación de la CLI.
*   **Rust y Cargo 1.75+**: compiladores en Rust puro, renderizador sin interfaz
    gráfica y servidor HTTP/2.
*   **Node.js 18+ o `esbuild`**: empaquetado de TypeScript y del entorno de
    ejecución web.
*   **JDK de Java 17+, Android SDK, Swift 5.9+ y Flutter SDK** *(opcional)*:
    solo se necesitan al compilar binarios host nativos; las pantallas de
    Compose, SwiftUI, JSX y Flutter se compilan en Rust puro.

### Conecta `aether mcp` a tu agente de programación (opcional)

Agrega `aether mcp` a la configuración MCP de tu agente de programación (por
ejemplo, `.mcp.json` o `~/.gemini/settings.json`) para que tu agente pueda
validar, corregir automáticamente (`aether fix`), ajustar al píxel
(`aether fit`) y simular pantallas de Aether:

```json
{
  "mcpServers": {
    "aether": {
      "command": "aether",
      "args": ["mcp"]
    }
  }
}
```

Consulta [Servidor MCP y verificación por CLI](mcp) para ver la referencia
completa de herramientas.

## Integra superficies en vivo en una aplicación existente {#embed-live-surfaces-in-an-existing-app}

Monta una superficie host de Aether dentro de cualquier pantalla, tarjeta u hoja
inferior existente para renderizar IU inalámbrica controlada por el servidor o
transmitir respuestas en vivo de agentes con [A2UI](a2ui):

\=== "Android"

<!-- snippet: host -->

```kotlin
import androidx.compose.runtime.*
import com.google.aetherux.render.LayoutCache
import com.google.aetherux.render.RouteResolver
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.AetherHost
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.applyResolvedRoute

@Composable
fun PromoCardSlot(layoutCache: LayoutCache) {
  val viewport = remember { AetherHostState() }
  val stateStore = remember { StateStore() }

  DisposableEffect(Unit) {
    RouteResolver.resolveLocal("/promo_card", layoutCache)?.let { route ->
      applyResolvedRoute(route, viewport, stateStore, layoutCache)
    }
    onDispose {
      viewport.close()
      stateStore.close()
    }
  }

  AetherHost(
    viewportState = viewport,
    stateStore = stateStore,
    layoutCache = layoutCache,
  )
}
```

\=== "iOS"

<!-- snippet: host -->

```swift
import AetherUXSdk
import SwiftUI
import aether_client_core_shared

struct PromoCardSlot: View {
  @State private var viewport = AetherHostState()
  @State private var stateStore = StateStore()

  var body: some View {
    AetherHost(
      viewportState: viewport,
      stateStore: stateStore,
      trust: .hostOwned
    )
  }
}
```

\=== "Web"

<!-- snippet: host -->

```tsx
import { AetherHost } from '@aetherux/react';

export function PromoCardSlot() {
  return <AetherHost serverUrl="https://ui.example.com" route="/promo_card" />;
}
```

\=== "Flutter"

<!-- snippet: host -->

```dart
import 'package:aether_flutter/aether_flutter.dart';
import 'package:flutter/material.dart';

class PromoCardSlot extends StatelessWidget {
  const PromoCardSlot({super.key, required this.controller});
  final RuntimeController controller;

  @override
  Widget build(BuildContext context) {
    return AetherHost(controller: controller);
  }
}
```

Consulta las guías completas de integración para [Android](android), [iOS](ios),
[Web](web) y [Flutter](flutter) a fin de conectar el estado bidireccional del
host (`StateStore` y `StateBridge`), las devoluciones de llamada de
`HostFunctionRegistry` y las vistas nativas.

## Genera la estructura de una aplicación multiplataforma greenfield {#scaffold-a-greenfield-multiplatform-app}

Usa `bin/aether init` para generar la estructura de una aplicación
multiplataforma greenfield —o un entorno local de creación para rutas que sirvas
dentro de una aplicación host existente— con `--dialect=compose`,
`--dialect=swiftui`, `--dialect=jsx` o `--dialect=flutter`:

```bash
bin/aether init my-app --dialect=compose
cd my-app
bin/aether dev
```

Este comando crea la siguiente estructura de proyecto:

```text
my-app/
├── aether_app_config.json   # Application configuration and route mappings
├── AGENTS.md                # Preconfigured AI agent rules and .agents/skills/
├── src/
│   ├── index.kt             # Landing screen (.kt, .swift, .tsx, or .dart)
│   ├── components/          # Reusable UI components
│   └── styles/              # Design tokens (tokens.json, tokens.map.json)
└── dist/                    # Compiled routes, CSS, and client bundles
```

Abre `http://localhost:8080/_aether` en tu navegador para iniciar **Aether
Studio**, que ofrece vistas previas lado a lado para **Android, iOS, Web y
Flutter**, un editor Monaco en vivo, un inspector de tokens de diseño y una
línea de tiempo de red. Para previsualizar en un teléfono físico sin Android
Studio ni Xcode, escanea el código QR de la terminal con la aplicación
complementaria **AetherUX** en Android o iOS.

## Edita tu primera pantalla

Abre `src/index.kt` (o `src/index.swift`, `src/index.tsx` o `src/index.dart`)
para crear una pantalla con un contador interactivo. Compose, SwiftUI y Flutter
usan importaciones estándar de la plataforma, mientras que JSX usa `useState`
ambiental sin importaciones:

\=== "Compose"

```kotlin
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@Composable
fun HomeScreen() {
  var likes by remember { mutableStateOf(0) }

  Box(
    modifier = Modifier
      .background(Color(0xFFF8FAFC))
      .padding(24.dp)
      .fillMaxHeight()
  ) {
    Column(
      verticalArrangement = Arrangement.spacedBy(16.dp),
      horizontalAlignment = Alignment.CenterHorizontally,
    ) {
      Text(
        "Hello Aether!",
        fontSize = 24.sp,
        fontWeight = FontWeight.Bold,
        color = Color(0xFF0F172A),
      )
      Text(
        "Likes: $likes",
        fontSize = 16.sp,
        color = Color(0xFF64748B),
      )
      Button(onClick = { likes += 1 }) {
        Text("Like Screen")
      }
    }
  }
}
```

\=== "SwiftUI"

```swift
import SwiftUI

struct HomeScreen: View {
  @State private var likes = 0

  var body: some View {
    VStack(spacing: 16) {
      Text("Hello Aether!")
        .font(.system(size: 24, weight: .bold))
        .foregroundStyle(Color(red: 15 / 255, green: 23 / 255, blue: 42 / 255))
      Text("Likes: \(likes)")
        .font(.system(size: 16))
        .foregroundStyle(Color(red: 100 / 255, green: 116 / 255, blue: 139 / 255))
      Button("Like Screen") {
        likes += 1
      }
      .buttonStyle(.borderedProminent)
    }
    .padding(24)
    .frame(maxWidth: .infinity, maxHeight: .infinity)
    .background(Color(red: 248 / 255, green: 250 / 255, blue: 252 / 255))
  }
}
```

\=== "JSX"

```tsx
export default function HomeScreen() {
  const [likes, setLikes] = useState(0);

  return (
    <div style={{ backgroundColor: '#F8FAFC', padding: 24, minHeight: '100%' }}>
      <div
        style={{
          display: 'flex',
          flexDirection: 'column',
          alignItems: 'center',
          gap: 16,
        }}
      >
        <h1 style={{ fontSize: 24, fontWeight: 'bold', color: '#0F172A', margin: 0 }}>
          Hello Aether!
        </h1>
        <p style={{ fontSize: 16, color: '#64748B', margin: 0 }}>
          Likes: {likes}
        </p>
        <button onClick={() => setLikes((n) => n + 1)}>Like Screen</button>
      </div>
    </div>
  );
}
```

\=== "Flutter"

```dart
import 'package:flutter/material.dart';

class HomeScreen extends StatefulWidget {
  const HomeScreen({super.key});

  @override
  State<HomeScreen> createState() => _HomeScreenState();
}

class _HomeScreenState extends State<HomeScreen> {
  int likes = 0;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.all(24),
      color: const Color(0xFFF8FAFC),
      child: Column(
        spacing: 16,
        crossAxisAlignment: CrossAxisAlignment.center,
        children: [
          const Text(
            'Hello Aether!',
            style: TextStyle(
              fontSize: 24,
              fontWeight: FontWeight.bold,
              color: Color(0xFF0F172A),
            ),
          ),
          Text(
            'Likes: $likes',
            style: const TextStyle(fontSize: 16, color: Color(0xFF64748B)),
          ),
          ElevatedButton(
            onPressed: () => setState(() => likes += 1),
            child: const Text('Like Screen'),
          ),
        ],
      ),
    );
  }
}
```

Guarda el archivo para recargar en caliente tus cambios en Aether Studio, la
aplicación móvil complementaria y los simuladores conectados.

## Compila paquetes greenfield independientes

Ejecuta los siguientes comandos para compilar e iniciar paquetes greenfield
independientes:

=== "Android"

```bash
make build-android
make run-android
```

=== "iOS"

```bash
make build-ios
make run-ios
```

\=== "Web"

```bash
bin/aether build --platform=web
make server
```

\=== "Flutter"

```bash
bin/aether build --platform=flutter
cd flutter && flutter run
```
