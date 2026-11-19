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
title: "Catálogo de componentes"
layout: "default"
---

Aether incluye una biblioteca de componentes de interfaz de usuario multiplataforma que se renderizan con controles nativos en Android, iOS y la Web. Los componentes estándar consumen tokens de diseño configurados en `tokens.json` y `tokens.map.json`. Para obtener detalles sobre cómo personalizar los tokens de colores, tipografía y espaciado, consulta [Tokens de diseño y temas](theming). Para imágenes y reproductores de video y audio, consulta [Imágenes, video y audio](media). Para gráficos 2D y animaciones vectoriales, consulta [Gráficos SVG y Canvas](graphics). Para HTML en entorno aislado e iframes, consulta [HTML en entorno aislado y vistas web](webviews).

## Tipografía (`Text` y `Paragraph`)

`<Text>` (y `<Paragraph>` / `<p>`) renderiza texto con tipografía adaptable, asignación de tokens de diseño y truncamiento de varias líneas.

En la siguiente tabla se describen las propiedades compatibles con `<Text>`:

```props
- name: "fontSize / size"
  type: "number | SpValue"
  description: Tamaño de fuente en píxeles o píxeles independientes de la escala (`sp`).

- name: "fontWeight / weight"
  type: '"normal" | "medium" | "semibold" | "bold"'
  description: Grosor de la fuente.

- name: color
  type: "string | Color"
  description: Código hexadecimal del color del texto o referencia a un token de diseño.

- name: "textAlign / alignment"
  type: '"left" | "center" | "right" | "start" | "end"'
  description: Alineación horizontal del texto.

- name: maxLines
  type: "number"
  description: Número máximo de líneas antes de truncar con puntos suspensivos.
```

En el siguiente ejemplo se renderiza un encabezado en negrita en JSX, Compose y
Dart:

\=== "Compose"

```kotlin
Text(
  text = "Order Confirmation #84920",
  fontSize = 18.sp,
  fontWeight = FontWeight.Bold,
  color = Color(0xFF0F172A),
)
```

\=== "SwiftUI"

```swift
Text("Order Confirmation #84920")
  .font(.system(size: 18, weight: .bold))
  .foregroundStyle(Color(red: 15 / 255, green: 23 / 255, blue: 42 / 255))
```

\=== "JSX"

```jsx
<Text style={{ fontSize: 18, fontWeight: "bold", color: "#0F172A" }}>
  Order Confirmation #84920
</Text>
```

\=== "Flutter"

```dart
const Text(
  'Order Confirmation #84920',
  style: TextStyle(
    fontSize: 18,
    fontWeight: FontWeight.bold,
    color: Color(0xFF0F172A),
  ),
)
```

### Texto enriquecido

Los elementos en línea anidados dentro de un contenedor de texto se combinan en un único nodo de texto con fragmentos con estilo en Android, iOS y la Web:

* **Fragmentos interactivos**: al asociar `onClick` u `onLongPress` a un `<span>` en línea (o un `Text` anidado en Compose), ese rango de texto se vuelve interactivo mientras el párrafo circundante se mantiene como un único diseño de texto.
* **Imágenes en línea**: al colocar un `<img src width height alt>` estático (o `Image` en Compose) dentro de un párrafo, la imagen se incrusta en línea con la línea base del texto. Usa `style={{ verticalAlign: "middle" }}` (o `"baseline"` / `"bottom"`) para controlar la alineación vertical.
* **Estilos de fragmentos**: configurar `borderRadius` y `backgroundColor` en un `span` en línea dibuja un resaltado en forma de píldora redondeada. También se admiten `textDecorationStyle` (`dotted`, `dashed`, `double`, `wavy`) y `fontVariationSettings` (`'"wght" 650, "wdth" 75'`) en fragmentos individuales.

Los elementos de texto también admiten dos claves de estilo de diseño adicionales además de CSS estándar:

```props
- name: autoSize
  type: "string"
  description: Reduce el tamaño de la fuente desde el máximo hasta que el texto cabe dentro de `maxLines` (como `"12px 20px"`, `"12px 20px 2px"` o `"18px, 16px, 14px"`).

- name: textTruncation
  type: '"end" | "start" | "middle" | "end-at-word"'
  default: '"end"'
  description: Controla dónde se trunca el texto que se desborda. `start` y `middle` se aplican al texto de una sola línea; el texto de varias líneas se trunca al final.
```

En el siguiente ejemplo se combinan una píldora de mención interactiva, un icono de insignia en línea y un subrayado punteado dentro de un único párrafo de texto enriquecido:

\=== "Compose"

```kotlin
Text(
  text = buildAnnotatedString {
    withLink(LinkAnnotation.Url("/u/bob")) {
      withStyle(SpanStyle(background = Color(0xFFE0E0FF))) { append("@bob") }
    }
    withStyle(SpanStyle(textDecoration = TextDecoration.Underline)) {
      append(" shared a clip")
    }
  },
  maxLines = 2,
  overflow = TextOverflow.Ellipsis,
  autoSize = TextAutoSize.StepBased(minFontSize = 12.sp, maxFontSize = 16.sp),
)
```

\=== "SwiftUI"

```swift
HStack(spacing: 4) {
  Text("@bob")
    .padding(.horizontal, 6)
    .background(Color(red: 224 / 255, green: 224 / 255, blue: 255 / 255))
    .cornerRadius(8)
    .onTapGesture {
      Aether.router.push("/u/bob")
    }
  AsyncImage(url: URL(string: "/verified.png"))
    .accessibilityLabel("verified")
    .frame(width: 14, height: 14)
  Text("shared a clip")
    .underline()
}
.lineLimit(2)
```

=== "JSX"

```jsx
<Text style={{ maxLines: 2, textTruncation: "end-at-word", autoSize: "12px 16px" }}>
  <span
    onClick={() => Aether.navigate("/u/bob")}
    style={{ backgroundColor: "#E0E0FF", borderRadius: 8 }}
  >
    @bob
  </span>{" "}
  <img
    src="/verified.png"
    alt="verified"
    width={14}
    height={14}
    style={{ verticalAlign: "middle" }}
  />{" "}
  <span style={{ textDecoration: "underline dotted" }}>shared a clip</span>
</Text>
```

\=== "Flutter"

```dart
Text.rich(
  TextSpan(
    children: [
      TextSpan(
        text: '@bob',
        style: const TextStyle(backgroundColor: Color(0xFFE0E0FF)),
      ),
      const TextSpan(text: ' '),
      WidgetSpan(
        alignment: PlaceholderAlignment.middle,
        child: Image.network('/verified.png', width: 14, height: 14),
      ),
      const TextSpan(
        text: ' shared a clip',
        style: TextStyle(
          decoration: TextDecoration.underline,
          decorationStyle: TextDecorationStyle.dotted,
        ),
      ),
    ],
  ),
  maxLines: 2,
  overflow: TextOverflow.ellipsis,
)
```

## Botones

`<Button>` activa actualizaciones de estado declarativas, acciones del servidor y navegación entre rutas con respuesta táctil nativa de la plataforma.

En la siguiente tabla se enumeran las propiedades compatibles con `<Button>`:

```props
- name: variant
  type: '"primary" | "secondary" | "outline" | "ghost" | "destructive"'
  default: '"primary"'
  description: Variante de estilo visual (`ComponentVariant` en Kotlin).

- name: size
  type: '"xs" | "sm" | "md" | "lg" | "xl"'
  default: '"md"'
  description: Tamaño predefinido del botón (`ComponentSize` en Kotlin).

- name: disabled
  type: "boolean"
  default: "false"
  description: Deshabilita la interacción con el puntero y el teclado.

- name: "onClick / onTap"
  type: "Action"
  description: Acción que se activa cuando se pulsa el botón.
```

En el siguiente ejemplo se renderiza un botón principal de pago con precarga en el viewport:

\=== "Compose"

```kotlin
Button(
  onClick = { navigate("/checkout", prefetch = "viewport") },
  modifier = Modifier.height(ButtonDefaults.MediumContainerHeight),
  contentPadding = ButtonDefaults.contentPaddingFor(ButtonDefaults.MediumContainerHeight),
) {
  Text("Proceed to Checkout")
}
```

\=== "SwiftUI"

```swift
Button("Proceed to Checkout") {
  Aether.router.push("/checkout", ["prefetch": "viewport"])
}
.buttonStyle(.borderedProminent)
```

=== "JSX"

```jsx
<Button
  variant="primary"
  size="lg"
  onClick={() => Aether.navigate("/checkout", { prefetch: "viewport" })}
>
  Proceed to Checkout
</Button>
```

\=== "Flutter"

```dart
ElevatedButton(
  onPressed: () => Navigator.of(context).pushNamed('/checkout'),
  child: const Text('Proceed to Checkout'),
)
```

## Controles de formulario

Aether ofrece controles de formulario vinculados al estado —incluidos `<Input>`, `<Switch>`, `<Checkbox>`, `<Slider>`, `<SegmentedControl>`, `<Picker>` y `<DatePicker>`— con reglas de validación en el cliente.

En la siguiente tabla se describen las propiedades compatibles con `<Input>`:

```props
- name: value
  type: "string | number"
  description: Valor de entrada actual vinculado al estado.

- name: stateKey
  type: "string"
  description: Clave de estado que se actualiza cuando el usuario edita la entrada.

- name: placeholder
  type: "string"
  description: Texto de marcador de posición que se muestra cuando el valor de entrada está vacío.

- name: multiline
  type: "boolean"
  default: "false"
  description: Renderiza un área de texto de varias líneas cuando es `true`.

- name: rules
  type: "Array<ValidationRule>"
  description: Reglas de validación evaluadas en el cliente (`required`, `pattern`, `minLength`, `maxLength`, `customCel`).

- name: syncTrigger
  type: '"onChange" | "onBlur"'
  default: '"onChange"'
  description: Controla cuándo sincroniza el cliente el enlace de entrada.
```

En el siguiente ejemplo se vinculan al estado local un campo de correo electrónico validado, un interruptor, un control deslizante y un control segmentado:

\=== "Compose"

<!-- snippet: expr
var email by remember { mutableStateOf("") }
var notificationsEnabled by remember { mutableStateOf(true) }
var volume by remember { mutableFloatStateOf(50f) }
var frequency by remember { mutableStateOf("Weekly") }
-->

```kotlin
Column(verticalArrangement = Arrangement.spacedBy(16.dp)) {
  OutlinedTextField(
    value = email,
    onValueChange = { email = it },
    placeholder = { Text("Enter email address") },
    modifier = Modifier.formField("email", required = true, pattern = "^[^@]+@[^@]+\\.[^@]+$"),
  )

  Row(
    horizontalArrangement = Arrangement.spacedBy(16.dp),
    verticalAlignment = Alignment.CenterVertically,
  ) {
    Switch(
      checked = notificationsEnabled,
      onCheckedChange = { notificationsEnabled = it },
    )
    Slider(
      value = volume,
      onValueChange = { volume = it },
      valueRange = 0f..100f,
      steps = 19,
    )
  }

  val frequencies = listOf("Daily", "Weekly", "Monthly")
  SingleChoiceSegmentedButtonRow {
    frequencies.forEachIndexed { index, option ->
      SegmentedButton(
        selected = frequency == option,
        onClick = { frequency = option },
        shape = SegmentedButtonDefaults.itemShape(index = index, count = frequencies.size),
      ) {
        Text(option)
      }
    }
  }
}
```

\=== "SwiftUI"

<!-- snippet: expr
@State private var email = ""
@State private var notificationsEnabled = true
@State private var volume = 50.0
@State private var frequency = "Weekly"
-->

```swift
VStack(alignment: .leading, spacing: 16) {
  TextField("Enter email address", text: $email)
    .required()
    .pattern("^[^@]+@[^@]+\\.[^@]+$")

  HStack(spacing: 16) {
    Toggle("", isOn: $notificationsEnabled)
    Slider(value: $volume, in: 0...100, step: 5)
  }

  Picker("Frequency", selection: $frequency) {
    Text("Daily").tag("Daily")
    Text("Weekly").tag("Weekly")
    Text("Monthly").tag("Monthly")
  }
  .pickerStyle(.segmented)
}
```

=== "JSX"

<!-- snippet: expr
const [email, setEmail] = useState("");
const [notificationsEnabled, setNotificationsEnabled] = useState(true);
const [volume, setVolume] = useState(50);
const [frequency, setFrequency] = useState("Weekly");
-->

```jsx
<Stack direction="vertical" spacing={16}>
  <Input
    placeholder="Enter email address"
    value={email}
    onChange={(e) => setEmail(e.target.value)}
    rules={[
      { required: true, message: "Email is required" },
      { pattern: "^[^@]+@[^@]+\\.[^@]+$", message: "Invalid email format" },
    ]}
  />

  <Stack direction="horizontal" spacing={16} alignment="center">
    <Switch
      checked={notificationsEnabled}
      onChange={(e) => setNotificationsEnabled(e.target.checked)}
    />
    <Slider
      min={0}
      max={100}
      step={5}
      value={volume}
      onChange={(e) => setVolume(Number(e.target.value))}
    />
  </Stack>

  <SegmentedControl
    value={frequency}
    options={["Daily", "Weekly", "Monthly"]}
    onChange={(val) => setFrequency(val)}
  />
</Stack>
```

\=== "Flutter"

<!-- snippet: expr
String email = '';
bool notificationsEnabled = true;
double volume = 50;
String frequency = 'Weekly';
-->

```dart
Column(
  spacing: 16,
  children: [
    TextField(
      decoration: const InputDecoration(hintText: 'Enter email address'),
      onChanged: (val) => setState(() => email = val),
    ),
    Row(
      spacing: 16,
      crossAxisAlignment: CrossAxisAlignment.center,
      children: [
        Switch(
          value: notificationsEnabled,
          onChanged: (val) => setState(() => notificationsEnabled = val),
        ),
        Slider(
          value: volume,
          min: 0,
          max: 100,
          divisions: 20,
          onChanged: (val) => setState(() => volume = val),
        ),
      ],
    ),
    SegmentedButton<String>(
      segments: const [
        ButtonSegment(value: 'Daily', label: Text('Daily')),
        ButtonSegment(value: 'Weekly', label: Text('Weekly')),
        ButtonSegment(value: 'Monthly', label: Text('Monthly')),
      ],
      selected: {frequency},
      onSelectionChanged: (selection) => setState(() => frequency = selection.first),
    ),
  ],
)
```

## Secciones desplegables, barras de progreso e indicadores

Aether admite secciones desplegables (`<Details>` y `<Summary>`), indicadores de progreso determinados e indeterminados (`<ProgressBar>`), medidores de umbrales (`<Gauge>`) y superposiciones modales (`<Dialog>` y `<Drawer>`). Para consultar la documentación completa sobre diálogos modales, hojas y paneles, visita [Superposiciones, diálogos y paneles](overlays).

En la siguiente tabla se resumen estos widgets interactivos:

| Componente        | JSX                                       | Compose                                | Dart                            | Descripción     |
| :---------------- | :---------------------------------------- | :------------------------------------- | :------------------------------ | :-------------- |
| **`Details` /     | `<details                                 | `Details(open = true) { Summary { ...  | `ExpansionTile(title:           | Contenedor      |
: `Summary`**       : open><summary>...</summary>...</details>` : } ... }`                               : Text(...), initiallyExpanded\:  : desplegable y   :
:                   :                                           :                                        : true, children\: [...])`        : encabezado para :
:                   :                                           :                                        :                                 : alternar su     :
:                   :                                           :                                        :                                 : visibilidad.    :
| **`ProgressBar`** | `<ProgressBar value={65} max={100} />` o  | `LinearProgressIndicator(progress = {  | `LinearProgressIndicator(value: | Barra de        |
:                   : `<progress>`                              : 0.65f })`                              : 0.65)`                          : progreso        :
:                   :                                           :                                        :                                 : determinada o   :
:                   :                                           :                                        :                                 : indeterminada   :
:                   :                                           :                                        :                                 : (omite `value`  :
:                   :                                           :                                        :                                 : para que sea    :
:                   :                                           :                                        :                                 : indeterminada). :
| **`Gauge`**       | `<Gauge value={78} min={0} max={100}      | `Gauge(value = 78.0, min = 0.0, max =  | `Gauge(value: 78, min: 0, max:  | Medidor escalar |
:                   : low={50} high={80} optimum={20} />` o     : 100.0, low = 50.0, high = 80.0,        : 100, low\: 50, high\: 80,       : de umbrales que :
:                   : `<meter>`                                 : optimum = 20.0)`                       : optimum\: 20)`                  : colorea la      :
:                   :                                           :                                        :                                 : barra según las :
:                   :                                           :                                        :                                 : zonas `low`,    :
:                   :                                           :                                        :                                 : `high` y        :
:                   :                                           :                                        :                                 : `optimum`.      :
| **`Dialog`**      | `<Dialog visibleKey="showModal" modal     | `if (showModal) { AlertDialog(...) }`  | `AlertDialog(title: ...,        | Superposición   |
:                   : dismissible>`                             :                                        : content\: ..., actions\:        : de diálogo      :
:                   :                                           :                                        : [...])`                         : modal o no      :
:                   :                                           :                                        :                                 : modal.          :
| **`Drawer`**      | `<Drawer visibleKey="drawerOpen"          | `ModalNavigationDrawer(drawerState =   | `Drawer(child: ...)`            | Panel lateral o |
:                   : anchor="right">`                          : drawerState, ...)`                     :                                 : inferior        :
:                   :                                           :                                        :                                 : anclado al      :
:                   :                                           :                                        :                                 : borde.          :

En el siguiente ejemplo se renderizan una tarjeta desplegable, una barra de progreso y un medidor de umbrales:

\=== "Compose"

```kotlin
Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
  var detailsExpanded by remember { mutableStateOf(true) }
  Column(modifier = Modifier.className("tutorial-details-card")) {
    Text(
      "Cluster deployment configuration",
      fontWeight = FontWeight.Bold,
      modifier = Modifier.clickable { detailsExpanded = !detailsExpanded },
    )
    if (detailsExpanded) {
      Text(
        "3 replicas running across us-central1 with automated failover.",
        color = AetherTheme.colors.textMuted,
        modifier = Modifier.padding(top = 8.dp),
      )
    }
  }

  LinearProgressIndicator(progress = { 0.65f }, modifier = Modifier.fillMaxWidth())

  // 68% is past the 50% warning threshold: color the bar for the zone.
  LinearProgressIndicator(
    progress = { 0.68f },
    color = MaterialTheme.colorScheme.tertiary,
    modifier = Modifier.fillMaxWidth(),
  )
}
```

\=== "SwiftUI"

<!-- snippet: expr
@State private var detailsExpanded = true
-->

```swift
VStack(alignment: .leading, spacing: 12) {
  DisclosureGroup("Cluster deployment configuration", isExpanded: $detailsExpanded) {
    Text("3 replicas running across us-central1 with automated failover.")
      .foregroundStyle(AetherTheme.colors.textMuted)
      .padding(.top, 8)
  }

  ProgressView(value: 65, total: 100)
    .frame(maxWidth: .infinity)

  Gauge(value: 68, in: 0...100, low: 50, high: 80, optimum: 20)
    .frame(maxWidth: .infinity)
}
```

\=== "JSX"

```jsx
<Stack direction="vertical" spacing={12}>
  <details className="tutorial-details-card" open>
    <summary style={{ fontWeight: "bold" }}>
      Cluster deployment configuration
    </summary>
    <Box style={{ paddingTop: 8, color: "var(--color-text-muted)" }}>
      <Text>3 replicas running across us-central1 with automated failover.</Text>
    </Box>
  </details>

  <ProgressBar value={65} max={100} style={{ width: "100%" }} />

  <Gauge
    value={68}
    min={0}
    max={100}
    low={50}
    high={80}
    optimum={20}
    style={{ width: "100%" }}
  />
</Stack>
```

\=== "Flutter"

```dart
Column(
  spacing: 12,
  children: [
    ExpansionTile(
      initiallyExpanded: true,
      title: const Text(
        'Cluster deployment configuration',
        style: TextStyle(fontWeight: FontWeight.bold),
      ),
      children: const [
        Padding(
          padding: EdgeInsets.only(top: 8),
          child: Text('3 replicas running across us-central1 with automated failover.'),
        ),
      ],
    ),
    const LinearProgressIndicator(value: 0.65),
    // A threshold gauge (<meter>): the ranges are its low / high zones and the
    // green range is the optimum zone.
    const SfLinearGauge(
      minimum: 0,
      maximum: 100,
      showLabels: false,
      showTicks: false,
      ranges: [
        LinearGaugeRange(startValue: 0, endValue: 50, color: Colors.green),
        LinearGaugeRange(startValue: 50, endValue: 80, color: Colors.amber),
        LinearGaugeRange(startValue: 80, endValue: 100, color: Colors.red),
      ],
      barPointers: [LinearBarPointer(value: 68)],
    ),
  ],
)
```

## Componentes personalizados

Puedes combinar primitivas y componentes estándar en componentes personalizados
reutilizables mediante declaraciones de funciones estándar o funciones de flecha
`const` en JSX, funciones `@Composable` en Compose y clases `StatelessWidget` /
`StatefulWidget` en Dart.

Los componentes personalizados se insertan en línea en tiempo de compilación y admiten valores de parámetros predeterminados, composición de `children`, cláusulas de guarda de retorno anticipado (`if` / `else` y `switch`), desestructuración del resto de propiedades (`...rest`) y propagación de propiedades en JSX (`<Button {...rest} />`):

\=== "Compose"

```kotlin
@Composable
fun ActionButton(
  label: String,
  modifier: Modifier = Modifier,
  colors: ButtonColors = ButtonDefaults.buttonColors(),
  onClick: () -> Unit,
) {
  Button(onClick = onClick, modifier = modifier, colors = colors) {
    Text(label)
  }
}

@Composable
fun StatusPanel(status: String, error: String, content: @Composable () -> Unit) {
  if (status == "loading") {
    Text("Loading...")
  } else if (status == "error") {
    Text(error, color = Color(0xFFEF4444))
  } else {
    Box(modifier = Modifier.padding(16.dp)) {
      content()
    }
  }
}
```

\=== "SwiftUI"

```swift
import SwiftUI

struct ActionButton: View {
  let label: String
  let onPress: () -> Void

  var body: some View {
    Button(label, action: onPress)
      .buttonStyle(.borderedProminent)
  }
}

struct StatusPanel: View {
  let status: String
  let error: String

  var body: some View {
    if status == "loading" {
      Text("Loading...")
    } else if status == "error" {
      Text(error)
        .foregroundStyle(Color(red: 239 / 255, green: 68 / 255, blue: 68 / 255))
    } else {
      VStack(alignment: .leading) {
        Text("Ready")
      }
      .padding(16)
    }
  }
}
```

\=== "JSX"

```jsx
export function ActionButton({ label, variant = "primary", ...rest }) {
  return <Button variant={variant} {...rest} title={label} />;
}

export function StatusPanel({ status, error, children }) {
  if (status === "loading") {
    return <Text>Loading...</Text>;
  }
  if (status === "error") {
    return <Text style={{ color: "#EF4444" }}>{error}</Text>;
  }
  return <Box style={{ padding: 16 }}>{children}</Box>;
}
```

\=== "Flutter"

```dart
class ActionButton extends StatelessWidget {
  final String label;
  final VoidCallback onPressed;

  const ActionButton({
    super.key,
    required this.label,
    required this.onPressed,
  });

  @override
  Widget build(BuildContext context) {
    return ElevatedButton(
      onPressed: onPressed,
      child: Text(label),
    );
  }
}

class StatusPanel extends StatelessWidget {
  final String status;
  final String error;
  final Widget child;

  const StatusPanel({
    super.key,
    required this.status,
    required this.error,
    required this.child,
  });

  @override
  Widget build(BuildContext context) {
    if (status == 'loading') {
      return const Text('Loading...');
    }
    if (status == 'error') {
      return Text(error, style: const TextStyle(color: Color(0xFFEF4444)));
    }
    return Padding(
      padding: const EdgeInsets.all(16),
      child: child,
    );
  }
}
```

### Componentes pasados como propiedades

En JSX, una propiedad también puede recibir una referencia a un componente y renderizarla como una etiqueta JSX (por ejemplo, un espacio para un ícono):

<!-- snippet: file
function PlusIcon() { return <Icon name="add" size="sm" />; }
function StarIcon() { return <Icon name="star" size="sm" />; }
function CheckIcon() { return <Icon name="check" size="sm" />; }
-->

```jsx
function IconButton({ icon: IconSlot = PlusIcon, label }) {
  return (
    <Button>
      <IconSlot />
      <Text>{label}</Text>
    </Button>
  );
}

export default function Toolbar({ saved }) {
  return (
    <HStack style={{ gap: 8 }}>
      <IconButton icon={StarIcon} label="Favorite" />
      <IconButton icon={saved ? CheckIcon : PlusIcon} label="Save" />
    </HStack>
  );
}
```

Para obtener detalles sobre la compatibilidad con envoltorios de React (como `React.memo`, `forwardRef` y las reglas de hooks con cláusulas de guarda), consulta [Compatibilidad con React y Compose](compatibility).

## Accesibilidad

Aether asigna propiedades declarativas de accesibilidad a las tecnologías de asistencia nativas en Android, iOS y la Web:

| Atributo o modificador | Destino | Android (TalkBack) | iOS (VoiceOver) | Web | Descripción |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `a11yLabel` | Todos los componentes | `contentDescription` | `accessibilityLabel` | `aria-label` | Texto de etiqueta para lectores de pantalla. |
| `a11yRole` | Todos los componentes | Semántica `Role` | `accessibilityTraits` | `role` | Rol semántico (`"button"`, `"heading"`, `"switch"`, `"checkbox"`, `"slider"`). |
| `a11yHint` | Elementos interactivos | Etiqueta / sugerencia de clic | `accessibilityHint` | `aria-description` | Sugerencia de acción anunciada por los lectores de pantalla. |
| `a11yHeadingLevel` | `<Text>` | Semántica `heading()` | Rasgo de encabezado | `aria-level` / `<h1>`–`<h6>` | Nivel jerárquico del encabezado (`1` a `6`). |
| `a11yHidden` | Todos los componentes | `invisibleToUser()` | `accessibilityHidden(true)` | `aria-hidden="true"` | Oculta los elementos decorativos de las tecnologías de asistencia. |
