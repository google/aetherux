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
title: "UI generativa con A2UI"
sidebar_title: "A2UI"
layout: "default"
---

Además de Compose (`.kt`), SwiftUI (`.swift`), JSX (`.tsx`), Flutter (`.dart`) y
Markdown (`.md`), Aether es compatible de forma nativa con
**[A2UI](https://a2ui.org)** para que los agentes de IA y los LLM puedan generar
y transmitir superficies de interfaz de usuario declarativas que se renderizan
de forma nativa en Android, iOS, Web, Windows y Flutter.

Para consultar la especificación de A2UI, el formato de mensajes y el catálogo
estándar de componentes, visita la documentación oficial de A2UI en
**[https://a2ui.org](https://a2ui.org)**.

## Cuándo elegir entre A2UI y los dialectos completos de Aether

* **Usa A2UI (`.a2ui`, `.a2ui.json`, `.a2ui.jsonl`)** cuando un agente de IA o
  un endpoint de LLM transmita formularios, tarjetas y modales declarativos del
  catálogo estándar de componentes de A2UI sin necesidad de estilos
  personalizados ni scripts del lado del cliente.
*   **Usa Compose, SwiftUI, JSX o Flutter sin CSS** cuando quieras una creación
    semántica compacta con acceso completo a comprensiones de datos
    (`map`/`filter`/`reduce`), diseños adaptables, formato sensible a la
    configuración regional (`Intl` / `formatNumber`), `<svg>` / `<canvas>` en
    línea y estilos de tema personalizados. Consulta
    [Generación de código con IA y de diseño a código](ai_codegen).

## Cómo usar A2UI en un proyecto de Aether

### 1. Coloca los archivos A2UI en `src/`

Agrega archivos `.a2ui`, `.a2ui.json` o `.a2ui.jsonl` en cualquier lugar dentro
de `src/` en tu aplicación de Aether junto con tus rutas `.kt`, `.swift`,
`.tsx`, `.dart` y `.md`:

```text
my_app/
├── aether_app_config.json
└── src/
    ├── index.kt
    └── flights/
        └── booking.a2ui.json
```

### 2. Ejecuta o compila con `bin/aether`

Usa los comandos estándar de la CLI `bin/aether` para previsualizar o empaquetar
tu aplicación:

```bash
# Inicia el servidor de desarrollo en vivo y previsualiza en todas las plataformas
bin/aether dev --app apps/my_app

# Compila el paquete multiplataforma de la aplicación
bin/aether build --app apps/my_app
```

`bin/aether` detecta y compila automáticamente todas las rutas A2UI en `src/`
para que se rendericen de forma nativa en Android, iOS, Web, Windows y Flutter
sin configuración adicional en el cliente.

### 3. Habilidad de agente preinstalada

Cada proyecto creado con `bin/aether init <app_name>` incluye la habilidad
`aether_a2ui` en `.agents/skills/aether_a2ui/`, lo que proporciona a los agentes
de codificación con IA instrucciones integradas para generar superficies A2UI
válidas en tu espacio de trabajo.
