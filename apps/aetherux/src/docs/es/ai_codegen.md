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
title: "Generación de código con IA y de diseño a código"
sidebar_title: "Generación con IA"
layout: "default"
---

Aether está diseñado para la ingeniería de IU asistida por IA y la IU generativa
en vivo en **Android, iOS, Web y Flutter**.

Dado que Aether compila **Compose** idiomático (`.kt`), **SwiftUI** (`.swift`),
**JSX** sin importaciones (`.tsx`), **Flutter** (`.dart`) y **A2UI** (`.a2ui` y
`.a2ui.json`) rápidamente, los agentes de programación pueden validar,
autorreparar, ajustar al píxel y simular superficies de IU, tanto si integras
superficies en vivo dentro de una aplicación existente como si creas una
aplicación multiplataforma greenfield.

## Elige un flujo de trabajo de generación

En la siguiente tabla se comparan los tres flujos de trabajo de IU con IA de
Aether:

| Flujo de trabajo | Entrada          | Formato de        | Cuándo usarlo      |
:                  :                  : creación          :                    :
| :--------------- | :--------------- | :---------------- | :----------------- |
| **De instrucción | Instrucción de   | Compose (`.kt`),  | Generar            |
: a IU (GenUI      : texto o          : SwiftUI           : formularios        :
: semántico)**     : especificación   : (`.swift`), JSX   : interactivos,      :
:                  : funcional        : (`.tsx`) o        : paneles, tarjetas  :
:                  :                  : Flutter (`.dart`) : y flujos con ~36%  :
:                  :                  :                   : menos tokens de    :
:                  :                  :                   : salida y           :
:                  :                  :                   : adaptación         :
:                  :                  :                   : automática a los   :
:                  :                  :                   : temas claro y      :
:                  :                  :                   : oscuro.            :
| **De diseño a    | Captura de       | Compose (`.kt`),  | Reproducir límites |
: código (maqueta  : pantalla,        : SwiftUI           : exactos,           :
: a IU)**          : maqueta PNG o    : (`.swift`), JSX   : tipografía,        :
:                  : exportación de   : (`.tsx`) o        : paletas de colores :
:                  : Figma            : Flutter (`.dart`) : y jerarquías de    :
:                  :                  :                   : espaciado en       :
:                  :                  :                   : **Android, iOS,    :
:                  :                  :                   : Web y Flutter**    :
:                  :                  :                   : mediante           :
:                  :                  :                   : [`bin/aether       :
:                  :                  :                   : mcp`](mcp).        :
| **Transmisión en | Salida de        | A2UI (`.a2ui`,    | Transmitir         |
: vivo con A2UI**  : herramientas de  : `.a2ui.json`,     : tarjetas,          :
:                  : un agente o      : `.a2ui.jsonl`)    : formularios y      :
:                  : respuesta de LLM :                   : modales de IU      :
:                  : en transmisión   :                   : declarativa        :
:                  :                  :                   : directamente desde :
:                  :                  :                   : un agente de       :
:                  :                  :                   : backend hacia      :
:                  :                  :                   : `AetherHost` :
:                  :                  :                   : o `<AetherHost>`.  :
:                  :                  :                   : Consulta [A2UI y   :
:                  :                  :                   : transmisión de     :
:                  :                  :                   : agentes en         :
:                  :                  :                   : vivo](a2ui).       :

## Habilidades de agente preinstaladas y `llms.txt`

Cada proyecto creado con `bin/aether init <app_name>` (y cada sesión conectada a
[`bin/aether mcp`](mcp)) incluye:

*   **`AGENTS.md`**: instrucciones del espacio de trabajo para agentes de
    programación.
*   **`.agents/skills/`**: habilidades específicas por tarea adaptadas a tu
    dialecto:
    *   `aether_compose_genui`, `aether_swiftui_genui`, `aether_jsx_genui` y
        `aether_flutter_genui`: reglas de creación semántica de instrucción a
        IU.
    *   `aether_compose_design_to_code`, `aether_swiftui_design_to_code`,
        `aether_jsx_design_to_code` y `aether_flutter_design_to_code`:
        calibración de maquetas, auditoría de diseño y ajuste numérico de
        estilos en ciclo cerrado.
    *   `aether_compose_migrate`, `aether_swiftui_migrate` y
        `aether_flutter_migrate`: migración guiada entre frameworks nativos y
        rutas de Aether.
    *   `aether_a2ui`: reglas de sintaxis de transmisión para **A2UI**.
*   **`llms.txt`**: una referencia compacta en un solo archivo en la raíz del
    repositorio (`llms.txt`) y en `/docs/llms.txt` para pegarla en cualquier
    instrucción de LLM.

## De instrucción a IU: creación semántica

Al generar IU a partir de una instrucción funcional sin una maqueta de píxeles,
indica al modelo que componga las pantallas a partir de componentes semánticos
—usando importaciones estándar de plataforma en Compose (`androidx.compose.*`),
SwiftUI (`SwiftUI`) y Flutter (`package:flutter/material.dart`), y etiquetas y
hooks ambientales sin importaciones en JSX— en lugar de CSS en línea detallado:

*   **~36% menos tokens de salida** y **~46% menos líneas de código** que los
    diseños estilizados manualmente.
*   **Adaptación automática a los modos claro y oscuro** en **Android, iOS, Web
    y Flutter**.
*   **Renderizado nativo directo** mediante las primitivas de IU de cada
    plataforma sin un DOM virtual.

\=== "Compose"

```kotlin
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@Composable
fun ExpenseClaimScreen() {
  var title by remember { mutableStateOf("") }
  var amount by remember { mutableStateOf("") }
  var category by remember { mutableStateOf("Travel") }

  Card(modifier = Modifier.fillMaxWidth().padding(16.dp)) {
    Column(
      modifier = Modifier.padding(16.dp),
      verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
      Text(
        "Submit Expense Claim",
        fontSize = 20.sp,
        fontWeight = FontWeight.Bold,
      )
      OutlinedTextField(
        value = title,
        onValueChange = { title = it },
        label = { Text("Description") },
        placeholder = { Text("Client dinner or flight") },
      )
      OutlinedTextField(
        value = amount,
        onValueChange = { amount = it },
        label = { Text("Amount (USD)") },
      )
      Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        listOf("Travel", "Meals", "Lodging").forEach { item ->
          FilterChip(
            selected = category == item,
            onClick = { category = item },
            label = { Text(item) },
          )
        }
      }
      Button(
        enabled = title.isNotEmpty() && amount.isNotEmpty(),
        onClick = { title = ""; amount = "" },
      ) {
        Text("Submit Claim")
      }
    }
  }
}
```

\=== "SwiftUI"

```swift
import SwiftUI

struct ExpenseClaimScreen: View {
  @State private var title = ""
  @State private var amount = ""
  @State private var category = "Travel"

  var body: some View {
    VStack(alignment: .leading, spacing: 12) {
      Text("Submit Expense Claim")
        .font(.title2.bold())
      TextField("Client dinner or flight", text: $title)
      TextField("Amount (USD)", text: $amount)
      Picker("Category", selection: $category) {
        Text("Travel").tag("Travel")
        Text("Meals").tag("Meals")
        Text("Lodging").tag("Lodging")
      }
      .pickerStyle(.segmented)
      Button("Submit Claim") {
        title = ""
        amount = ""
      }
      .buttonStyle(.borderedProminent)
      .disabled(title.isEmpty || amount.isEmpty)
    }
    .padding(16)
  }
}
```

\=== "JSX"

```tsx
export default function ExpenseClaimScreen() {
  const [title, setTitle] = useState('');
  const [amount, setAmount] = useState('');
  const [category, setCategory] = useState('Travel');

  return (
    <fieldset>
      <legend>Expense Details</legend>
      <h2>Submit Expense Claim</h2>
      <label>
        Description
        <input
          placeholder="Client dinner or flight"
          value={title}
          onChange={(e) => setTitle(e.target.value)}
          required
        />
      </label>
      <label>
        Amount (USD)
        <input
          type="number"
          value={amount}
          onChange={(e) => setAmount(e.target.value)}
          required
        />
      </label>
      <label>
        Category
        <select value={category} onChange={(e) => setCategory(e.target.value)}>
          <option value="Travel">Travel</option>
          <option value="Meals">Meals</option>
          <option value="Lodging">Lodging</option>
        </select>
      </label>
      <button
        disabled={!title || !amount}
        onClick={() => {
          setTitle('');
          setAmount('');
        }}
      >
        Submit Claim
      </button>
    </fieldset>
  );
}
```

\=== "Flutter"

```dart
import 'package:flutter/material.dart';

class ExpenseClaimScreen extends StatefulWidget {
  const ExpenseClaimScreen({super.key});

  @override
  State<ExpenseClaimScreen> createState() => _ExpenseClaimScreenState();
}

class _ExpenseClaimScreenState extends State<ExpenseClaimScreen> {
  String title = '';
  String amount = '';
  String category = 'Travel';

  @override
  Widget build(BuildContext context) {
    return Card(
      margin: const EdgeInsets.all(16),
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          spacing: 12,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            const Text(
              'Submit Expense Claim',
              style: TextStyle(fontSize: 20, fontWeight: FontWeight.bold),
            ),
            TextField(
              decoration: const InputDecoration(
                labelText: 'Description',
                hintText: 'Client dinner or flight',
              ),
              onChanged: (v) => setState(() => title = v),
            ),
            TextField(
              keyboardType: TextInputType.number,
              decoration: const InputDecoration(labelText: 'Amount (USD)'),
              onChanged: (v) => setState(() => amount = v),
            ),
            SegmentedButton<String>(
              segments: const [
                ButtonSegment(value: 'Travel', label: Text('Travel')),
                ButtonSegment(value: 'Meals', label: Text('Meals')),
                ButtonSegment(value: 'Lodging', label: Text('Lodging')),
              ],
              selected: {category},
              onSelectionChanged: (s) => setState(() => category = s.first),
            ),
            ElevatedButton(
              onPressed: (title.isEmpty || amount.isEmpty)
                  ? null
                  : () => setState(() {
                        title = '';
                        amount = '';
                      }),
              child: const Text('Submit Claim'),
            ),
          ],
        ),
      ),
    );
  }
}
```

## De diseño a código: la canalización de cuatro etapas en ciclo cerrado

En lugar de pedirle a un LLM que adivine coordenadas en píxeles a lo largo de
costosos reintentos con modelos de visión, Aether separa la **optimización
determinista de AST y valores numéricos** (cero tokens de LLM) de la **creación
semántica de diseños**:

```mermaid
%%{aether: {mirrorInRtl: true}}%%
flowchart LR
    M["1. Inspeccionar maqueta<br/>(aether inspect)"] --> G["Generación 0-shot<br/>(.kt, .swift, .tsx, .dart)"]
    G --> X["2. Autocorrección AST<br/>(aether fix, 0 tokens)"]
    X --> F["3. Ajuste por descenso de coordenadas<br/>(aether fit, 0 tokens)"]
    F --> R["4. Auditar y simular<br/>(aether_render / aether_sim)"]
```

### Etapa 1: Calibra límites y colores (`bin/aether inspect`)

Ejecuta `bin/aether inspect` sobre un PNG de destino o una exportación de Figma
antes de generar código:

```bash
bin/aether inspect designs/checkout_mock.png
```

De forma predeterminada, el inspector imprime en `stdout` una tabla Markdown de
calibración de diseño y color ajustada a un presupuesto de tokens (regiones
`[x, y, width, height]`, colores hexadecimales dominantes de superficie y texto,
relleno medido y espaciados entre elementos hermanos) y escribe superposiciones
visuales anotadas (`<frame>.annotated.png` y `<frame>.annotated.layout.png`) en
`./designs/checkout_mock.png.inspect/`. Pasa `--emit md,json,overlay` cuando
también necesites el JSON `MockIR` sin procesar.

### Etapa 2: Aplica autocorrecciones de AST sin tokens (`bin/aether fix`)

Antes de gastar otro turno de LLM en un error de compilación, ejecuta
`bin/aether fix` (o la herramienta MCP `aether_fix`). Aplica ediciones
deterministas en los cuatro dialectos:

*   **Compose, SwiftUI y Flutter**: normaliza las variantes de íconos no
    portátiles a glifos del catálogo multiplataforma (`AE1093`) y elimina
    importaciones exclusivas de la plataforma sin usar (`AE2002`).
*   **JSX y TSX**: escapa `<`, `>`, `}` sin procesar y llaves matemáticas TeX en
    el texto JSX (`AE1001` y `AE1101`), inserta importaciones faltantes de
    componentes locales (`AE1047`) y elimina atributos `attr="default"` no
    válidos (`AE1066`).

```bash
bin/aether fix --input src/CheckoutScreen.kt
```

### Etapa 3: Ajusta al píxel los literales numéricos de estilo (`bin/aether fit`)

Los LLM suelen aproximar los tamaños de fuente, el relleno, los espaciados y los
radios de esquina con una diferencia de algunos píxeles. `bin/aether fit` (y
`aether_fit` en MCP) ejecuta descenso de coordenadas determinista directamente
sobre los literales numéricos del AST (`fontSize`, `padding`, `gap`,
`borderRadius`, `width` y `height`), volviendo a renderizar en memoria tras cada
paso candidato para maximizar el SSIM frente al PNG de maqueta de destino,
usando **cero tokens de LLM**:

```bash
bin/aether fit --input src/CheckoutScreen.kt --golden designs/checkout_mock.png
```

### Etapa 4: Ejecuta auditorías de diseño sin interfaz gráfica y simulaciones interactivas

Verifica la salud del diseño y el comportamiento interactivo antes de confirmar
tus cambios:

*   **Auditorías visuales y de diseño (`AE4001`–`AE4008`)**: `aether_inspect` y
    `aether_render` detectan recortes de texto, superposición de elementos
    hermanos, desbordamiento del área visible, objetivos táctiles diminutos y
    pares de primer plano y fondo con bajo contraste en una hoja de contacto
    multiventana de dos por dos (`320x568`, `390x844`, `768x1024` y `1280x800`).
*   **Tiras de imágenes interactivas (`aether_sim`)**: programa acciones del
    usuario (`click`, `input`, `submit` y `navigate`) e inspecciona la tira
    horizontal de imágenes PNG renderizada junto con las diferencias de estado
    tras cada paso.
*   **Arnés de evaluación (`evals/`)**: mide tu modelo o instrucción con el
    conjunto de evaluación multidialecto de 50 tareas de Aether (`0-Shot` →
    `+ Fix` → `+ Fit` → `+ Repair`), documentado en `evals/README.md`.
