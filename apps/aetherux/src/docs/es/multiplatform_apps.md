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
title: "Crear y previsualizar una app"
sidebar_title: "Crear y previsualizar una app"
description: "Genera la estructura de una app independiente de Aether en Compose, SwiftUI, JSX o Flutter y previsualiza cambios en vivo en Aether Studio y en tu teléfono."
layout: "default"
---

Genera la estructura de una nueva app en Compose, SwiftUI, JSX o
Flutter, configura la identidad visual y la red, y previsualiza cambios
en vivo en Android, iOS, la web y Flutter. Para verificar componentes en
una base de código existente sin el entorno de ejecución de Aether,
consulta [Verificar IU generada por IA](mcp); para renderizar IU de
agentes en sandbox dentro de una app existente, consulta
[Integrar IU generada por IA](quickstart).

## Antes de comenzar

Instala la CLI de Aether y verifica tu entorno local:

```bash
curl -fsSLO https://raw.githubusercontent.com/google/aetherux/main/install.sh
sh install.sh
aether doctor
```

Los compiladores de pantallas en Rust integrados en el proceso no
requieren SDK móviles durante el desarrollo ni la vista previa web o por
código QR. Compilar binarios nativos independientes más adelante
(consulta [Compilar paquetes de lanzamiento nativos](release_packages))
requiere Java 17 y el SDK de Android para Android, macOS y Xcode para
iOS, o Flutter 3.24+ para Flutter.

## Generar la estructura de un proyecto

Crea un espacio de trabajo inicial en tu dialecto de desarrollo
preferido (`compose`, `swiftui`, `jsx` o `flutter`):

```bash
aether init my-app --dialect=compose
cd my-app
```

Pasa `--platform=flutter` (o agrega `"flutter"` a `"platforms"` en
`aether_app_config.json`) para habilitar un destino de cliente Flutter
junto con Android, iOS y la web.

`aether init` crea esta estructura de proyecto:

```text
my-app/
├── aether_app_config.json   # App manifest, routes, and trust settings
├── AGENTS.md                # Preconfigured agent rules and .agents/skills/
├── src/
│   ├── index.kt             # Landing screen (.kt, .swift, .tsx, or .dart)
│   ├── components/          # Reusable UI components
│   └── styles/              # Design tokens (tokens.json, tokens.map.json)
└── dist/                    # Compiled layouts, CSS, and client bundles
```

Puedes combinar dialectos o colocar rutas `.a2ui`, `.a2ui.json` y
`.a2ui.jsonl` directamente en `src/`; el compilador compila cada ruta en
la misma representación intermedia (IR).

## Previsualizar en Aether Studio y en tu teléfono

Inicia el servidor de desarrollo local y la transmisión de recarga en
caliente por SSE:

```bash
aether dev
```

`aether dev` sirve tu app en tres lugares al mismo tiempo:

*   **Aether Studio (`http://localhost:8080/_aether`)**: Vistas previas
    en paralelo para Android, iOS, la web y Flutter, un editor en vivo,
    un inspector de tokens de diseño y una línea de tiempo de red.
*   **Tu teléfono (`aether dev --qr`)**: Escanea el código QR de la
    terminal con la app complementaria **AetherUX** en Android o iOS
    para previsualizar rutas de forma nativa sin instalar Android Studio
    ni Xcode.
*   **Arneses nativos**: Los emuladores de Android, simuladores de iOS y
    ejecutores de Flutter conectados se suscriben a
    `/_aether/api/v1/subscribe` mediante SSE para recibir
    actualizaciones instantáneas de subárboles mientras inician sin
    conexión desde los recursos empaquetados.

Edita `src/index.kt` (`index.swift`, `index.tsx` o `index.dart`) y
guarda el archivo para recargar en caliente todas las vistas previas
conectadas en milisegundos.

## Configurar la identidad visual y la red de desarrollo

Los arneses independientes leen los metadatos de la app y las
direcciones del servidor desde `aether_app_config.json`:

*   **Identidad visual de la app**: `"name"` completa `@string/app_name`
    en Android, `CFBundleDisplayName` / `CFBundleName` en iOS y los
    metadatos de `AppBundle` en Flutter. `"app_icon"` (`src/icon.svg`)
    genera los íconos de inicio de Android, el `AppIcon.appiconset` de
    iOS y los favicons web.
*   **Endpoint del servidor de desarrollo**: Configura `host` y `port`
    en `"server"`. Las compilaciones de depuración de Android reescriben
    automáticamente `127.0.0.1` a la dirección de loopback del emulador
    (`10.0.2.2`), mientras que el simulador de iOS se conecta a
    `127.0.0.1:8080` directamente.

## Solucionar problemas de vista previa

*   **Registros de cliente unificados**: Los arneses móviles y web
    reenvían excepciones no controladas, errores de diseño y fallos de
    red al servidor de desarrollo. Inspecciónalos en la pestaña
    **Console** de Studio o ejecuta `aether logs --source android`
    (`ios`, `flutter` o `web`).
*   **Conectividad del emulador de Android**: Verifica que
    `aether_network_config.json` apunte a `10.0.2.2` en lugar de
    `127.0.0.1` al realizar pruebas en un emulador.

## Siguientes pasos

*   [Compilar paquetes de lanzamiento nativos](release_packages): Firma
    y publica compilaciones para tiendas en Android (`.aab`), iOS
    (`.ipa`), la web y Flutter.
*   [Rutas, caché y precarga](navigation): Agrega rutas de múltiples
    pantallas, paquetes sin conexión para inicio en frío y precarga de
    enlaces.
*   [Notificaciones push](notifications): Configura FCM, APNs y Web Push
    con enrutamiento de toques en inicio en frío.
*   [Desplegar en CDN y hosts estáticos](production): Aloja paquetes
    `.pb` inalámbricos (OTA) y paquetes web en GCS, S3 o una CDN.
