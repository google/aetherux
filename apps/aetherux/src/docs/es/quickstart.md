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

Comienza a usar Aether en menos de cinco minutos. En esta guía se muestra cómo verificar tu entorno, generar la estructura de un proyecto, ejecutar el servidor de desarrollo y previsualizar diseños en vivo en Android, iOS y la Web.

## Configura tu entorno

### Instala la CLI independiente

Instala los binarios precompilados de la CLI y del entorno de ejecución de
AetherUX directamente desde GitHub:

```bash
curl -fsSLO https://raw.githubusercontent.com/google/aetherux/main/install.sh
sh install.sh
```

### O compila desde el código fuente

Clona el repositorio y ejecuta el comando de diagnóstico integrado para verificar que los compiladores y entornos de ejecución necesarios estén instalados en tu máquina:

```bash
git clone https://github.com/google/aetherux.git
cd aetherux
make doctor
```

El comando `make doctor` verifica las siguientes herramientas:

* **Python 3.9+**: empaquetado de recursos y herramientas de CLI.
* **Rust y Cargo 1.75+**: compiladores principales, motor de diseño y servidor.
* **Node.js 18+ o `esbuild`**: empaquetador de TypeScript y del entorno de ejecución web.
*   **JDK de Java 17+** *(opcional)*: solo necesario para compilaciones de APK
    de Android; las pantallas de Compose se compilan en Rust puro sin JVM.
* **Swift 5.9+ y Android SDK** *(opcional)*: entornos de prueba móviles nativos.

Si falta alguna herramienta, `make doctor` muestra los comandos de instalación para tu sistema operativo.

### Instala las dependencias locales

Ejecuta el objetivo de configuración para instalar las dependencias locales y configurar los contenedores de la CLI:

```bash
make setup
```

## Inicia el servidor de desarrollo

Inicia el servidor local con la recarga en caliente habilitada:

```bash
make dev
```

Abre `http://localhost:8080/_aether` en tu navegador para iniciar **Aether Studio**, el entorno de trabajo interactivo que incluye:

*   Vistas previas multiplataforma para Android, iOS, Web, Windows y Flutter.
* Un editor de código en vivo con recarga en caliente.
* Un inspector de tokens de diseño y una línea de tiempo de red.

### Vista previa en tu teléfono (código QR)

Para probar tu aplicación en un teléfono físico antes de compilar un binario
móvil independiente, escanea el código QR impreso en tu terminal por `make dev`
(o `bin/aether dev`) con la aplicación complementaria **AetherUX** en Android o
iOS. La aplicación complementaria abre tu proyecto en una sesión de desarrollo
aislada y renderiza Jetpack Compose y SwiftUI reales con recarga en caliente en
vivo, sin necesidad de instalar Xcode ni Android Studio.

Para iniciar el servidor en modo de producción sin observadores de desarrollo, ejecuta el siguiente comando:

```bash
make server
```

## Genera la estructura de un proyecto

Crea una nueva aplicación a partir de la plantilla estándar (**Compose** con
`--dialect=compose` es el dialecto predeterminado; pasa `--dialect=swiftui`,
`--dialect=jsx` o `--dialect=flutter` para SwiftUI, JSX o Flutter):

```bash
bin/aether init my-app
cd my-app
```

Este comando crea la siguiente estructura de proyecto:

```text
my-app/
├── aether_app_config.json   # Application configuration and route mappings
├── src/
│   ├── index.kt             # Default landing screen (or index.swift / index.tsx / index.dart)
│   ├── components/          # Reusable UI components
│   └── styles/              # Design tokens (tokens.json, tokens.map.json)
└── dist/                    # Compiled routes, CSS, and Kotlin/Swift artifacts
```

## Crea tu primera pantalla

Edita `src/index.kt` (o `src/index.swift`, `src/index.tsx` o `src/index.dart`)
para crear una pantalla con un contador interactivo:

\=== "Compose"

```kotlin
import androidx.compose.runtime.*
import com.google.aetherux.dsl.*

@Screen(title = "Home")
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
      Button(
        variant = ComponentVariant.Primary,
        onClick = { likes += 1 },
      ) {
        Text("Like Screen")
      }
    }
  }
}
```

\=== "SwiftUI"

```swift
import SwiftUI

@Screen(title: "Home")
struct HomeScreen: View {
  @State private var likes = 0

  var body: some View {
    VStack(spacing: 16) {
      Text("Hello Aether!")
        .font(.system(size: 24, weight: .bold))
        .foregroundStyle(Color(hex: 0x0F172A))
      Text("Likes: \(likes)")
        .font(.system(size: 16))
        .foregroundStyle(Color(hex: 0x64748B))
      Button("Like Screen") {
        likes += 1
      }
      .buttonStyle(.borderedProminent)
    }
    .padding(24)
    .frame(maxWidth: .infinity, maxHeight: .infinity)
    .background(Color(hex: 0xF8FAFC))
  }
}
```

\=== "JSX"

```jsx
import { Box, Stack, Text, Button, useState } from 'aetherux';

export default function HomeScreen() {
  const [likes, setLikes] = useState(0);

  return (
    <Box style={{ backgroundColor: "#F8FAFC", padding: 24, minHeight: "100%" }}>
      <Stack direction="vertical" spacing={16} alignment="center">
        <Text style={{ fontSize: 24, fontWeight: "bold", color: "#0F172A" }}>
          Hello Aether!
        </Text>
        <Text style={{ fontSize: 16, color: "#64748B" }}>
          Likes: {likes}
        </Text>
        <Button
          variant="primary"
          onClick={() => setLikes(likes + 1)}
        >
          Like Screen
        </Button>
      </Stack>
    </Box>
  );
}
```

\=== "Flutter"

```dart
import 'package:flutter/material.dart';
import 'package:aether_flutter/aether_flutter.dart';

@Screen(title: 'Home')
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

Guarda el archivo. Los cambios se recargarán automáticamente en el navegador y en los simuladores móviles conectados.

## Compila para dispositivos móviles

Usa los siguientes comandos para compilar y ejecutar tu proyecto en un emulador de Android o un simulador de iOS:

=== "Android"

```bash
# 1. Compile layouts and build the Android debug APK
make build-android

# 2. Launch on an Android emulator or connected device with hot reload
make run-android
```

=== "iOS"

```bash
# 1. Compile layouts and build the iOS SwiftUI harness
make build-ios

# 2. Launch on the iOS Simulator with hot reload
make run-ios
```
