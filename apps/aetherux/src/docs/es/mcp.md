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
title: "Servidor MCP y verificación por CLI"
sidebar_title: "MCP y verificación por CLI"
description: "Conecta el servidor de Model Context Protocol (MCP) y la CLI de Aether para validar, corregir automáticamente, auditar diseños, ajustar al píxel y simular superficies de IU."
tags: [mcp, cli, ai, codegen, inspect, fix, fit]
layout: "default"
---

Aether incluye un servidor integrado de Model Context Protocol (MCP)
(`bin/aether mcp`) y comandos complementarios de CLI que proporcionan a los
agentes de programación un compilador visual determinista, un auditor de diseño
y un motor de ajuste de píxeles para **Android, iOS, Web y Flutter**.

En lugar de esperar a Gradle, las vistas previas de Xcode o un navegador sin
interfaz gráfica tras cada edición, tu agente de programación puede validar,
autorreparar, ajustar al píxel y simular rutas de Aether y superficies de
[A2UI](a2ui) directamente:

*   **Creación de superficies integradas o aplicaciones greenfield**: verifica
    rutas `.kt`, `.swift`, `.tsx`, `.dart`, `.md` y `.a2ui` frente a las reglas
    de diseño `AE4001`–`AE4008`, repara diagnósticos de Aether sin consumir
    tokens de LLM (`aether_fix`), ajusta literales numéricos de estilo a
    maquetas PNG (`aether_fit`) y simula interacciones de usuario de varios
    pasos (`aether_sim`).
*   **Calibración de maquetas basada solo en píxeles (`aether_inspect` /
    `bin/aether inspect`)**: mide cualquier PNG exportado desde Figma, Sketch o
    Penpot únicamente a partir de sus píxeles para generar una tabla Markdown de
    calibración ajustada a un presupuesto de tokens, JSON de diseño estructurado
    y superposiciones etiquetadas con ID, incluso sobre maquetas de diseño fuera
    de un espacio de trabajo de Aether.

## Configura `aether mcp` en tu agente de programación

Registra `aether mcp` como un servidor MCP por `stdio` en la configuración de tu
agente de programación (por ejemplo, `.mcp.json` o `~/.gemini/settings.json`).
Si trabajas dentro de un clon del repositorio, apunta `command` a `./bin/aether`
en lugar de `aether`:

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

Una vez conectado, el servidor MCP también expone la referencia de creación de
Aether (`llms.txt`) y las habilidades por dialecto (`aether_compose_genui`,
`aether_swiftui_genui`, `aether_jsx_genui`, `aether_flutter_genui`,
`aether_a2ui` y las habilidades de diseño a código) como recursos MCP.

## Flujo de trabajo de verificación en ciclo cerrado para agentes

Al generar o editar una superficie de Aether —ya sea integrada dentro de una
aplicación host existente o como parte de una aplicación multiplataforma
greenfield—, el agente ejecuta un ciclo rápido de verificación sin interfaz
gráfica antes de presentar el resultado:

```mermaid
%%{aether: {mirrorInRtl: true}}%%
flowchart LR
    A["Maqueta PNG<br/>o instrucción"] --> B["aether_inspect<br/>(tabla de calibración)"]
    B --> C["El agente escribe rutas Aether<br/>.kt, .swift, .tsx o .dart"]
    C --> D["aether_fix + aether_fit<br/>(0 tokens de LLM)"]
    D --> E["aether_render + aether_sim<br/>(verificación visual y de estado)"]
    E --> F["Empaquetar para host integrado<br/>o aplicación greenfield"]
```

Las pantallas de Compose, SwiftUI y Flutter usan importaciones estándar de cada
plataforma, mientras que las pantallas de JSX usan primitivas y hooks
ambientales sin importaciones:

\=== "Compose"

```kotlin
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

@Composable
fun PlanSummaryCard() {
  var annual by remember { mutableStateOf(true) }
  Card(modifier = Modifier.fillMaxWidth().padding(16.dp)) {
    Row(
      modifier = Modifier.padding(16.dp),
      horizontalArrangement = Arrangement.spacedBy(12.dp),
      verticalAlignment = Alignment.CenterVertically,
    ) {
      Column(modifier = Modifier.weight(1f)) {
        Text("Pro Workspace", style = MaterialTheme.typography.titleMedium)
        Text(if (annual) "$12 / month (billed annually)" else "$15 / month")
      }
      Switch(checked = annual, onCheckedChange = { annual = it })
    }
  }
}
```

\=== "SwiftUI"

```swift
import SwiftUI

struct PlanSummaryCard: View {
  @State private var annual = true

  var body: some View {
    HStack(spacing: 12) {
      VStack(alignment: .leading, spacing: 4) {
        Text("Pro Workspace")
          .font(.headline)
        Text(annual ? "$12 / month (billed annually)" : "$15 / month")
          .font(.subheadline)
          .foregroundStyle(.secondary)
      }
      Spacer()
      Toggle("", isOn: $annual)
        .labelsHidden()
    }
    .padding(16)
  }
}
```

\=== "JSX"

```tsx
export default function PlanSummaryCard() {
  const [annual, setAnnual] = useState(true);

  return (
    <div style={{ display: 'flex', alignItems: 'center', gap: 12, padding: 16 }}>
      <div style={{ flex: 1 }}>
        <h3 style={{ margin: 0 }}>Pro Workspace</h3>
        <p style={{ margin: '4px 0 0' }}>
          {annual ? '$12 / month (billed annually)' : '$15 / month'}
        </p>
      </div>
      <input
        type="checkbox"
        checked={annual}
        onChange={(e) => setAnnual(e.target.checked)}
        aria-label="Annual billing"
      />
    </div>
  );
}
```

\=== "Flutter"

```dart
import 'package:flutter/material.dart';

class PlanSummaryCard extends StatefulWidget {
  const PlanSummaryCard({super.key});

  @override
  State<PlanSummaryCard> createState() => _PlanSummaryCardState();
}

class _PlanSummaryCardState extends State<PlanSummaryCard> {
  bool annual = true;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Card(
      margin: const EdgeInsets.all(16),
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Row(
          spacing: 12,
          children: [
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text('Pro Workspace', style: theme.textTheme.titleMedium),
                  Text(annual ? '\$12 / month (billed annually)' : '\$15 / month'),
                ],
              ),
            ),
            Switch(
              value: annual,
              onChanged: (value) => setState(() => annual = value),
            ),
          ],
        ),
      ),
    );
  }
}
```

## Referencia de herramientas MCP

Llama a las herramientas de verificación de ciclo interno en el orden que se
indica en la siguiente tabla antes de invocar herramientas de compilación o de
servidor para todo el proyecto:

| Herramienta           | Propósito                                            |
| :-------------------- | :--------------------------------------------------- |
| **`aether_validate`** | Ejecuta diagnósticos estáticos de sintaxis,          |
:                       : semántica y entorno aislado (`AE1xxx`–`AE2xxx`)      :
:                       : sobre archivos `.kt`, `.swift`, `.tsx`, `.dart`,     :
:                       : `.md` o `.a2ui` y previsualiza correcciones          :
:                       : aplicables automáticamente.                          :
| **`aether_fix`**      | Aplica correcciones deterministas del compilador de  |
:                       : Aether (variantes del catálogo de íconos `AE1093`,   :
:                       : importaciones de plataforma sin usar `AE2002`,       :
:                       : escapes de texto JSX `AE1001`, matemáticas TeX       :
:                       : `AE1101`, importaciones faltantes `AE1047` y         :
:                       : `attr="default"` `AE1066`) sin consumir tokens de    :
:                       : LLM.                                                 :
| **`aether_inspect`**  | Extrae una tabla Markdown de calibración de diseño y |
:                       : color a partir de cualquier PNG de maqueta de        :
:                       : destino, o renderiza tu código fuente de Aether sin  :
:                       : interfaz gráfica para comprobar las auditorías de    :
:                       : diseño `AE4001`–`AE4008` y calcular el SSIM frente a :
:                       : una maqueta.                                         :
| **`aether_fit`**      | Ajusta literales numéricos de estilo (`fontSize`,    |
:                       : `padding`, `gap`, `borderRadius`, `width` y          :
:                       : `height`) mediante descenso de coordenadas para      :
:                       : maximizar el SSIM visual frente a un PNG de maqueta  :
:                       : sin consumir tokens de LLM.                          :
| **`aether_render`**   | Renderiza un único tamaño de ventana o una hoja de   |
:                       : contacto adaptable de dos por dos (`320x568`,        :
:                       : `390x844`, `768x1024` y `1280x800`), además de       :
:                       : superposiciones opcionales de diferencias visuales   :
:                       : lado a lado.                                         :
| **`aether_sim`**      | Ejecuta una secuencia programada de acciones del     |
:                       : usuario (`click`, `input`, `submit` y `navigate`) y  :
:                       : devuelve una tira de imágenes PNG horizontal junto   :
:                       : con las diferencias de estado de cada paso.          :
| **`aether_compile`**  | Devuelve el JSON del árbol de diseño de IU           |
:                       : compilado, el mapa de estado inicial y la tabla de   :
:                       : expresiones reducidas para su inspección.            :
| **`aether_i18n`**     | Extrae claves de traducción, verifica las categorías |
:                       : de plurales ICU y comprueba la integridad de los     :
:                       : catálogos regionales en `locales/*.json`.            :
| **`aether_logs`**     | Devuelve errores recientes de compilación y tiempo   |
:                       : de ejecución, deduplicados y formateados para IA,    :
:                       : desde el servidor de desarrollo activo.              :
| **`aether_build`**    | Compila un directorio completo de aplicación Aether  |
:                       : en paquetes de producción o desarrollo para          :
:                       : **Android, iOS, Web y Flutter**.                     :
| **`aether_server`**   | Inicia, detiene o consulta el estado del servidor de |
:                       : desarrollo de Aether en segundo plano y del entorno  :
:                       : de trabajo Studio.                                   :

## Ejecuta el mismo ciclo desde la CLI

Cada operación MCP de ciclo interno tiene un comando equivalente directo en la
CLI `bin/aether` para scripts locales y canalizaciones de integración continua
(CI):

```bash
# 1. Calibrate layout bounds, typography, and hex colors from any Figma export
bin/aether inspect designs/checkout_mock.png

# 2. Apply deterministic zero-token AST fixes to a generated Aether screen
bin/aether fix --input src/CheckoutScreen.kt

# 3. Pixel-fit numeric spacing, font sizes, and corner radii to the mock
bin/aether fit --input src/CheckoutScreen.kt --golden designs/checkout_mock.png

# 4. Run headless layout audits (AE4001-AE4008) and verify SSIM in CI
bin/aether render --source src/CheckoutScreen.kt --golden designs/checkout_mock.png --audit
```

## Próximos pasos

*   **[Generación de IU con IA](ai_codegen)**: profundiza en las reglas de
    generación de instrucciones a IU, los códigos de auditoría visual
    `AE4001`–`AE4008` y el conjunto de evaluación de 50 tareas en `evals/`.
*   **[A2UI y transmisión de agentes en vivo](a2ui)**: transmite respuestas de
    **A2UI** desde agentes de backend hacia aplicaciones nativas, o expón
    acciones interactivas de pantalla con `useTool` y `<McpApp>`.
*   **[SDK de cliente](android)**: integra un `AetherHost` en aplicaciones
    existentes de **Android, iOS, Web y Flutter**.
