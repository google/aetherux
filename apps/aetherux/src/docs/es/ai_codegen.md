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

Aether está diseñado para la ingeniería de interfaces de usuario asistida por IA
y la UI generativa en vivo. Debido a que Aether compila **Compose** idiomático
(`.kt`, el dialecto predeterminado), **SwiftUI** (`.swift`), **JSX** (`.tsx`),
**Flutter** (`.dart`) y **A2UI** (`.a2ui`, `.a2ui.json`, `.a2ui.jsonl`) en Rust
puro en un paquete de UI multiplataforma compacto, los LLM pueden generar
pantallas multiplataforma que se renderizan de forma nativa en Android, iOS,
Web, Windows y Flutter sin código específico para cada cliente.

## Cómo elegir un modo de generación de código

Selecciona el flujo de trabajo que coincida con tus requisitos de entrada y
latencia (usa el dialecto de creación de tu proyecto: **Compose**, **SwiftUI**,
**JSX** o **Flutter**, con **Compose** como opción predeterminada para proyectos
nuevos):

| Modo             | Entrada           | Dialectos         | Cuándo usarlo     |
:                  :                   : compatibles       :                   :
| :--------------- | :---------------- | :---------------- | :---------------- |
| **1.             | Instrucción de    | Aether Compose    | Generar           |
: Prompt-to-UI     : texto o           : (`.kt`), SwiftUI  : formularios       :
: (GenUI semántico : especificación    : (`.swift`), JSX   : interactivos,     :
: sin CSS)**       : funcional         : (`.tsx`) o        : paneles, tarjetas :
:                  :                   : Flutter (`.dart`) : y flujos con ~36% :
:                  :                   : sin estilos       : menos tokens de   :
:                  :                   :                   : salida y          :
:                  :                   :                   : adaptación        :
:                  :                   :                   : automática al     :
:                  :                   :                   : tema.             :
| **2.             | Captura de        | Aether Compose    | Reproducir un     |
: Design-to-Code   : pantalla, diseño  : (`.kt`), SwiftUI  : diseño visual     :
: (De diseño a     : PNG o exportación : (`.swift`), JSX   : específico, una   :
: UI)**            : de Figma          : (`.tsx`) o        : paleta de colores :
:                  :                   : Flutter (`.dart`) : y una jerarquía   :
:                  :                   : estilizados con   : de espaciado en   :
:                  :                   : tokens            : Android, iOS,     :
:                  :                   :                   : Web, Windows y    :
:                  :                   :                   : Flutter.          :
| **3. Streaming   | Salida de         | A2UI (`.a2ui`,    | Transmitir        |
: de A2UI en       : herramientas de   : `.a2ui.json`,     : tarjetas y        :
: vivo**           : un agente o       : `.a2ui.jsonl`)    : formularios de UI :
:                  : respuesta de LLM  :                   : declarativos      :
:                  : en streaming      :                   : ligeros           :
:                  :                   :                   : directamente      :
:                  :                   :                   : desde un agente   :
:                  :                   :                   : mediante SSE o    :
:                  :                   :                   : WebSockets.       :
:                  :                   :                   : Consulta [UI      :
:                  :                   :                   : generativa con    :
:                  :                   :                   : A2UI](a2ui).      :

## Habilidades de agente preinstaladas y `llms.txt`

Cada proyecto creado con `bin/aether init <app_name>` incluye:

* **`AGENTS.md`**: instrucciones a nivel de espacio de trabajo para agentes de
  codificación con IA.
* **`.agents/skills/`**: habilidades específicas por tarea adaptadas al dialecto
    de tu proyecto:
    *   `aether_kt_genui` / `aether_swift_genui` / `aether_jsx_genui` /
        `aether_dart_genui`: reglas de creación semántica de Prompt-to-UI.
    *   `aether_kt_design_to_code` / `aether_swift_design_to_code` /
        `aether_jsx_design_to_code` / `aether_dart_design_to_code`: inspección
        visual de diseños y ajuste de ciclo cerrado.
    *   `aether_kt_migrate` / `aether_swift_migrate` / `aether_dart_migrate`:
        migración automatizada y guiada desde Jetpack Compose, SwiftUI y
        Flutter.
    * `aether_a2ui`: flujos de trabajo y reglas de creación de UI generativa con
      [A2UI](https://a2ui.org).
* **`llms.txt`**: una referencia compacta en un solo archivo en la raíz del
  repositorio (`llms.txt`) y en `/docs/llms.txt` que puedes pegar en cualquier
  prompt de un LLM externo.

## Prompt-to-UI: creación semántica sin CSS

Al generar una interfaz de usuario a partir de un prompt de texto (sin una
maqueta de píxeles), indica al modelo que **omita los atributos `style={{...}}`
en línea y `className`** y que componga las pantallas a partir de las primitivas
semánticas HTML/JSX de Aether (`<Screen>`, `<VStack>`, `<HStack>`, `<fieldset>`,
`<legend>`, `<h1>`–`<h6>`, `<p>`, `<label>`, `<Input>`, `<SegmentedControl>`,
`<Picker>`, `<DatePicker>`, `<Chip>`, `<Badge>`, `<Button>`, `<Dialog>`).

Dado que `aether-components.css` y los resolutores nativos de tokens de Compose,
SwiftUI y Flutter aplican estilos automáticamente a los componentes semánticos a
partir de `tokens.json`, Aether JSX sin CSS logra:

* **~36% menos tokens de salida** y **~46% menos líneas de código** que el JSX
  estilizado manualmente.
*   **Adaptación automática al modo claro y oscuro** en Android, iOS, Web y
    Flutter.
* **Cero código repetitivo de importación**: todas las primitivas, componentes
  semánticos y hooks están declarados de forma ambiental en `ambient.d.ts`.

\=== "Compose"

```kotlin
import androidx.compose.runtime.*
import com.google.aetherux.dsl.*

@Screen(title = "Submit Expense Claim")
@Composable
fun ExpenseClaimScreen() {
  var title by remember { mutableStateOf("") }
  var amount by remember { mutableStateOf("") }
  var category by remember { mutableStateOf("Travel") }
  var date by remember { mutableStateOf("2026-05-01") }

  Card {
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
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
        rules = listOf(required("Description is required")),
      )
      OutlinedTextField(
        value = amount,
        onValueChange = { amount = it },
        label = { Text("Amount (USD)") },
        type = "number",
        rules = listOf(required("Amount is required")),
      )
      Text("Category", fontSize = 14.sp, fontWeight = FontWeight.Medium)
      SegmentedControl(
        value = category,
        options = listOf("Travel", "Meals", "Lodging"),
        onValueChange = { category = it },
      )
      Text("Receipt Date", fontSize = 14.sp, fontWeight = FontWeight.Medium)
      DatePicker(
        value = date,
        min = "2026-01-01",
        max = "2026-12-31",
        onValueChange = { date = it },
      )
      Button(
        variant = ComponentVariant.Primary,
        enabled = title.isNotEmpty() && amount.isNotEmpty(),
        onClick = Aether.host(
          "submit_expense",
          "title" to title,
          "amount" to amount,
          "category" to category,
          "date" to date,
        ),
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

@Screen(title: "Submit Expense Claim")
struct ExpenseClaimScreen: View {
  @State private var title = ""
  @State private var amount = ""
  @State private var category = "Travel"
  @State private var date = "2026-05-01"

  var body: some View {
    Card {
      VStack(alignment: .leading, spacing: 12) {
        Text("Submit Expense Claim")
          .font(.title2.bold())
        Text("Description")
        TextField("Client dinner or flight", text: $title)
        Text("Amount (USD)")
        TextField("0.00", text: $amount)
        Text("Category")
        SegmentedControl(
          selection: $category,
          options: ["Travel", "Meals", "Lodging"]
        )
        Text("Receipt Date")
        DatePicker("Receipt Date", selection: $date)
        Button("Submit Claim") {
          Aether.host(
            "submit_expense",
            [
              "title": title,
              "amount": amount,
              "category": category,
              "date": date,
            ]
          )
        }
        .buttonStyle(.borderedProminent)
        .disabled(title.isEmpty || amount.isEmpty)
      }
    }
  }
}
```

\=== "JSX"

```tsx
export default function ExpenseClaimScreen() {
  const [title, setTitle] = useState("");
  const [amount, setAmount] = useState("");
  const [category, setCategory] = useState("Travel");
  const [date, setDate] = useState("2026-05-01");

  return (
    <Screen title="Submit Expense Claim">
      <fieldset>
        <legend>Expense Details</legend>
        <VStack>
          <h2>Submit Expense Claim</h2>
          <label>
            Description
            <Input
              placeholder="Client dinner or flight"
              value={title}
              onChange={(e) => setTitle(e.target.value)}
              required="Description is required"
            />
          </label>
          <label>
            Amount (USD)
            <Input
              type="number"
              value={amount}
              onChange={(e) => setAmount(e.target.value)}
              required="Amount is required"
              min={1}
              max={10000}
            />
          </label>
          <label>
            Category
            <SegmentedControl
              options={["Travel", "Meals", "Lodging"]}
              selected={category}
              onChange={(e) => setCategory(e.target.value)}
            />
          </label>
          <label>
            Receipt Date
            <DatePicker
              value={date}
              min="2026-01-01"
              max="2026-12-31"
              onChange={(e) => setDate(e.target.value)}
            />
          </label>
          <Button
            variant="primary"
            disabled={!title || !amount}
            onClick={() =>
              Aether.host("submit_expense", { title, amount, category, date })
            }
          >
            Submit Claim
          </Button>
        </VStack>
      </fieldset>
    </Screen>
  );
}
```

\=== "Flutter"

```dart
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:aether_flutter/aether_flutter.dart';

@Screen(title: 'Submit Expense Claim')
class ExpenseClaimScreen extends StatefulWidget {
  const ExpenseClaimScreen({super.key});

  @override
  State<ExpenseClaimScreen> createState() => _ExpenseClaimScreenState();
}

class _ExpenseClaimScreenState extends State<ExpenseClaimScreen> {
  String title = '';
  String amount = '';
  String category = 'Travel';
  String date = '2026-05-01';

  @override
  Widget build(BuildContext context) {
    return Card(
      child: Column(
        spacing: 12,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          const Text('Submit Expense Claim', style: TextStyle(fontSize: 20, fontWeight: FontWeight.bold)),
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
            onSelectionChanged: (selection) => setState(() => category = selection.first),
          ),
          InputDatePickerFormField(
            initialDate: DateTime.parse(date),
            firstDate: DateTime(2026),
            lastDate: DateTime(2026, 12, 31),
            onDateSubmitted: (picked) => setState(
              () => date = picked.toIso8601String().substring(0, 10),
            ),
          ),
          ElevatedButton(
            onPressed: (title.isEmpty || amount.isEmpty)
                ? null
                : () => const MethodChannel('aether/host').invokeMethod('submit_expense', {
                      'title': title,
                      'amount': amount,
                      'category': category,
                      'date': date,
                    }),
            child: const Text('Submit Claim'),
          ),
        ],
      ),
    );
  }
}
```

## Design-to-Code: traducción de diseños y capturas de pantalla

Al traducir una maqueta visual o una captura de pantalla de Figma a código de
Aether, usa las herramientas de inspección visual de Aether en lugar de adivinar
las dimensiones en píxeles a simple vista:

### 1. Extrae la estructura de diseño y color (`bin/aether inspect`)

Ejecuta `bin/aether inspect` sobre el PNG de referencia para segmentar la imagen
en un árbol jerárquico de cuadros delimitadores con colores hexadecimales de
fondo y primer plano medidos, relleno, espaciado y relaciones de aspecto:

```bash
bin/aether inspect path/to/mockup.png
```

De forma predeterminada, el inspector imprime en `stdout` una tabla Markdown de
calibración de diseño y color, y escribe superposiciones visuales anotadas
(`<frame>.annotated.png`, `<frame>.annotated.layout.png`) en
`./<mockup>.inspect/`. Pasa `--emit md,json,overlay` cuando también quieras el
JSON `MockIR` con:

* **`bbox`**: `[x, y, width, height]` en píxeles para cada región detectada.
* **`bg` y `fg`**: colores hexadecimales dominantes de superficie y primer plano
  (`#RRGGBB`).
* **`padding` y `gap`**: relleno interior medido y espaciado entre elementos
  hermanos.
* **`children`**: regiones secundarias anidadas ordenadas de arriba hacia abajo
  y de izquierda a derecha.

### 2. Asigna colores y espaciados compartidos a `tokens.json`

Coloca la paleta principal y los tokens de superficie del diseño en
`src/styles/tokens.json` y haz referencia a ellos mediante
`var(--color-surface)`, `var(--color-primary)` y `var(--color-text-muted)` (o
`AetherTheme.colors.*` en Compose).

### 3. Compilación de ciclo cerrado y depuración en tiempo de ejecución

1. **Diagnósticos del compilador legibles por máquina**: ejecuta
   `bin/aether build --diagnostic-format json` para que los agentes de
   codificación puedan analizar códigos de error estructurados
   (`AE1xxx`–`AE2xxx`), rangos de código fuente y correcciones sugeridas
   (`suggested_fix`).
2. **Registros de ejecución con formato para IA**: ejecuta
   `bin/aether logs --format=ai` (o `bin/aether logs -e`) para inspeccionar
   errores en tiempo de ejecución, errores 404 y fallos en un formato compacto
   de una sola línea adaptado a las ventanas de contexto de los LLM.
3. **Verificación visual iterativa**: vuelve a ejecutar `bin/aether inspect` en
   las capturas renderizadas para comparar los cuadros delimitadores medidos, el
   espaciado y los colores de superficie con el diseño de referencia.
