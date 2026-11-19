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
title: "Standard components"
layout: "default"
---

Aether includes a library of multi-platform UI components that render with native platform controls on Android, iOS, Web, Windows, and Flutter. Standard components consume design tokens configured in `tokens.json` and `tokens.map.json`. For details on customizing colors, typography, and spacing tokens, see [Design tokens and theming](theming). For images, video, and audio players, see [Images, video, and audio](media). For 2D graphics and vector animations, see [SVG and Canvas graphics](graphics). For sandboxed HTML and iframes, see [Sandboxed HTML and webviews](webviews).

## Typography (`Text` and `Paragraph`)

`<Text>` (and `<Paragraph>` / `<p>`) renders text with responsive typography, design token mapping, and multi-line truncation.

The following table describes the properties supported on `<Text>`:

```props
- name: "fontSize / size"
  type: "number | SpValue"
  description: Font size in pixels or scale-independent pixels (`sp`).

- name: "fontWeight / weight"
  type: '"normal" | "medium" | "semibold" | "bold"'
  description: Font weight.

- name: color
  type: "string | Color"
  description: Text color hex code or design token reference.

- name: "textAlign / alignment"
  type: '"left" | "center" | "right" | "start" | "end"'
  description: Horizontal text alignment.

- name: maxLines
  type: "number"
  description: Maximum lines before ellipsis truncation.
```

The following example renders a bold heading in Compose, SwiftUI, JSX, and
Flutter:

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

### Rich text

Inline elements nested inside a text container fold into a single text node with styled runs across Android, iOS, Web, Windows, and Flutter:

* **Tappable runs**: Attaching `onClick` or `onLongPress` to an inline `<span>` (or a `withLink` span inside Compose's `buildAnnotatedString`) makes that text range interactive while keeping the surrounding paragraph as a single text layout.
* **Inline images**: Placing a static `<img src width height alt>` inside a paragraph (not yet available from Compose) embeds the image inline with the text baseline. Use `style={{ verticalAlign: "middle" }}` (or `"baseline"` / `"bottom"`) to control vertical alignment.
* **Run styles**: Setting `borderRadius` and `backgroundColor` on an inline span draws a rounded pill highlight. `textDecorationStyle` (`dotted`, `dashed`, `double`, `wavy`) and `fontVariationSettings` (`'"wght" 650, "wdth" 75'`) are also supported on individual runs.

Text elements also support two layout style keys beyond standard CSS:

```props
- name: autoSize
  type: "string"
  description: Shrinks the font size from the maximum down until the text fits within `maxLines` (such as `"12px 20px"`, `"12px 20px 2px"`, or `"18px, 16px, 14px"`).

- name: textTruncation
  type: '"end" | "start" | "middle" | "end-at-word"'
  default: '"end"'
  description: Controls where overflowing text is truncated. `start` and `middle` apply to single-line text; multi-line text truncates at the end.
```

The following example combines a tappable mention pill, an inline badge icon, and a dotted underline inside a single rich text paragraph:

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

## Buttons

`<Button>` triggers declarative state updates, server actions, and route navigation with platform-native press feedback.

The following table lists the properties supported on `<Button>`:

```props
- name: variant
  type: '"primary" | "secondary" | "outline" | "ghost" | "destructive"'
  default: '"primary"'
  description: Visual style variant (`ComponentVariant` in Compose).

- name: size
  type: '"xs" | "sm" | "md" | "lg" | "xl"'
  default: '"md"'
  description: Button size preset (`ComponentSize` in Compose).

- name: disabled
  type: "boolean"
  default: "false"
  description: Disables pointer and keyboard interaction.

- name: "onClick / onTap"
  type: "Action"
  description: Action triggered when the button is activated.
```

The following example renders a primary checkout button with viewport prefetching:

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

## Form controls

Aether provides state-bound form controls—including `<Input>`, `<ChoicePicker>`,
`<DateTimeInput>`, `<Switch>`, `<Checkbox>`, `<Slider>`, `<SegmentedControl>`,
`<Picker>`, and `<DatePicker>`—with client-side validation rules.

The following table describes the properties supported on `<Input>`:

```props
- name: label
  type: "string"
  description: Optional semantic field label rendered above the input control.

- name: value
  type: "string | number"
  description: Current input value bound to state.

- name: stateKey
  type: "string"
  description: State key updated when the user edits the input.

- name: placeholder
  type: "string"
  description: Placeholder text shown when the input value is empty.

- name: multiline
  type: "boolean"
  default: "false"
  description: Renders a multi-line text area when `true`.

- name: rules
  type: "Array<ValidationRule>"
  description: Client-evaluated validation rules (`required`, `pattern`, `minLength`, `maxLength`, `customCel`).

- name: syncTrigger
  type: '"onChange" | "onBlur"'
  default: '"onChange"'
  description: Controls when the client synchronizes the input binding.
```

The following example binds a validated email input, a toggle switch, a slider, and a segmented control to local state:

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

## Semantic cards, tabs, choice pickers, and modals

For rapid UI authoring and AI code generation (see [AI code generation and design-to-code](ai_codegen)), Aether provides high-level semantic components that automatically apply theme tokens from `tokens.json` without requiring inline CSS:

| Component           | Compose                  | SwiftUI                  | JSX                                 | Flutter                                | Description             |
| :------------------ | :----------------------- | :----------------------- | :---------------------------------- | :------------------------------------- | :---------------------- |
| **`Card`**          | `Card { Column { ... }   | `Card { VStack { ... }   | `<Card><VStack>...</VStack></Card>` | `Card(child: Column(children: [...]))` | Elevated surface        |
:                     : }`                       : }`                       :                                     :                                        : container styled with   :
:                     :                          :                          :                                     :                                        : `var(--color-surface)`, :
:                     :                          :                          :                                     :                                        : border, and radius      :
:                     :                          :                          :                                     :                                        : tokens.                 :
| **`VStack` /        | `Column` / `Row`         | `VStack` / `HStack`      | `<VStack>` / `<HStack>`             | `Column` / `Row`                       | Vertical or horizontal  |
: `HStack`**          :                          :                          :                                     :                                        : flex stack with default :
:                     :                          :                          :                                     :                                        : token gap spacing.      :
| **`ChoicePicker`**  | `ChoicePicker(label =    | `ChoicePicker("Plan",    | `<ChoicePicker label="Plan"         | `DropdownButton<String>(value: plan,   | Single-select           |
:                     : "Plan", variant =        : selection\: $plan,       : variant="mutuallyExclusive"         : items\: [...].map((p) =>               : (`"mutuallyExclusive"`) :
:                     : "mutuallyExclusive",     : options\: [...])`        : displayStyle="chips"                : DropdownMenuItem(value\: p, child\:    : or multi-select         :
:                     : options = listOf(...),   :                          : options={[...]} value={plan}        : Text(p))).toList(), onChanged\: (v) => : (`"multipleSelection"`) :
:                     : value = plan,            :                          : onChange={setPlan} />`              : setState(() => plan = v!))`            : choice group rendered   :
:                     : onValueChange = { plan = :                          :                                     :                                        : as checkboxes, radio    :
:                     : it })`                   :                          :                                     :                                        : buttons, or chips.      :
| **`DateTimeInput`** | `DateTimeInput(label =   | `DatePicker("Departure", | `<DateTimeInput label="Departure"   | `InputDatePickerFormField(initialDate: | Labeled date and/or     |
:                     : "Departure",             : selection\: $dt)`        : enableDate enableTime value={dt}    : dt, firstDate\: start, lastDate\: end, : time picker with        :
:                     : enableDate = true,       :                          : onChange={setDt} />`                : onDateSubmitted\: (v) => setState(()   : optional `min`, `max`,  :
:                     : enableTime = true,       :                          :                                     : => dt = v))`                           : and `rules`.            :
:                     : value = dt,              :                          :                                     :                                        :                         :
:                     : onValueChange = { dt =   :                          :                                     :                                        :                         :
:                     : it })`                   :                          :                                     :                                        :                         :
| **`Tabs`**          | `TabRow(selectedTabIndex | `TabView(selection:      | `<Tabs value={tab}                  | `DefaultTabController(length: 2,       | Interactive tab bar and |
:                     : = tab) { Tab(selected =  : $tab) { ... }`           : onChange={setTab}> <TabList> <Tab   : child\: Column(children\:              : conditional tab panel   :
:                     : tab == 0, onClick = {    :                          : value="overview">Overview</Tab>     : [TabBar(tabs\: [Tab(text\:             : container.              :
:                     : tab = 0 }, text = {      :                          : </TabList> <TabPanel                : 'Overview'), ...]),                    :                         :
:                     : Text("Overview") }) }` + :                          : value="overview">...</TabPanel>     : TabBarView(children\: [...])]))`       :                         :
:                     : `when (tab) { ... }`     :                          : </Tabs>`                            :                                        :                         :
| **`Modal`**         | `AlertDialog(onDismissRequest =  | `.sheet(isPresented:     | `<Modal visible={open} onClose={()  | `showDialog(context: context, builder: | Dismissible modal       |
:                     : { open = false }, ...)`        : $open) { ... }`          : => setOpen(false)}                  : (context) => AlertDialog(title\: ...,  : dialog overlay with     :
:                     :                                  :                          : title="Details">...</Modal>`        : content\: ..., actions\: [...]))`      : header and backdrop.    :

## Disclosure, progress bars, and gauges

Aether supports collapsible disclosure sections (`<Details>` and `<Summary>`), determinate and indeterminate progress indicators (`LinearProgressIndicator` / `<ProgressBar>`), threshold gauges (`<Gauge>`), and modal overlays (`AlertDialog` / `ModalNavigationDrawer` / `ModalBottomSheet`). For complete documentation on modals, sheets, and drawers, see [Overlays, modals, and drawers](overlays).

The following table summarizes these interactive widgets:

| Component         | Compose            | SwiftUI                 | JSX                                       | Flutter                                      | Description     |
| :---------------- | :----------------- | :---------------------- | :---------------------------------------- | :------------------------------------------- | :-------------- |
| **`Details` /     | `Details(open =    | `DisclosureGroup("...") | `<details                                 | `ExpansionTile(initiallyExpanded: true,      | Collapsible     |
: `Summary`**       : true) { Summary {  : { ... }`                : open><summary>...</summary>...</details>` : title\: ..., children\: [...])`              : disclosure      :
:                   : ... } ... }`       :                         :                                           :                                              : container and   :
:                   :                    :                         :                                           :                                              : toggle header.  :
| **`ProgressBar`** | `LinearProgressIndicator(progress | `ProgressView(value:    | `<ProgressBar value={65} max={100} />` or | `LinearProgressIndicator(value: 0.65)`       | Determinate or  |
:                   : = { 0.65f })`      : 65, total\: 100)`       : `<progress>`                              :                                              : indeterminate   :
:                   :                    :                         :                                           :                                              : completion bar  :
:                   :                    :                         :                                           :                                              : (omit `value`   :
:                   :                    :                         :                                           :                                              : for             :
:                   :                    :                         :                                           :                                              : indeterminate). :
| **`Gauge`**       | `Gauge(value =     | `Gauge(value: 78, in:   | `<Gauge value={78} min={0} max={100}      | `SfLinearGauge(ranges:                       | Scalar          |
:                   : 78.0, min = 0.0,   : 0...100) { ... }`       : low={50} high={80} optimum={20} />` or    : [LinearGaugeRange(startValue\: 0, endValue\: : threshold meter :
:                   : max = 100.0, low = :                         : `<meter>`                                 : 50, color\: Colors.green), ...],             : that colors the :
:                   : 50.0, high = 80.0, :                         :                                           : barPointers\: [LinearBarPointer(value\:      : bar based on    :
:                   : optimum = 20.0)`   :                         :                                           : 78)])`                                       : `low`, `high`,  :
:                   :                    :                         :                                           :                                              : and `optimum`   :
:                   :                    :                         :                                           :                                              : zones.          :
| **`Dialog`**      | `if (showModal) {  | `.sheet(isPresented:    | `<Dialog visibleKey="showModal" modal     | `showDialog(context: context, builder:       | Modal or        |
:                   : AlertDialog(...)   | $showModal)` /          : dismissible>`                             : (context) => AlertDialog(...))`              : non-modal       :
:                   : }`                 : `.alert(...)`           :                                           :                                              : dialog overlay. :
| **`Drawer`**      | `ModalNavigationDrawer(drawerState | `Drawer(isPresented:    | `<Drawer visibleKey="drawerOpen"          | `Scaffold(endDrawer: Drawer(child: ...))` +  | Edge-anchored   |
:                   : = drawerState, ...)` | $drawerOpen, edge\:     : anchor="right">`                          : `_scaffoldKey.currentState!.openEndDrawer()` : side or bottom  :
:                   :                    : .trailing)`             :                                           :                                              : sheet.          :

The following example renders a collapsible disclosure card, a progress bar, and a threshold gauge:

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

## Custom components

You can compose standard primitives and components into reusable custom
components using `@Composable` functions in Compose, `struct ...: View` or
`@ViewBuilder func` in SwiftUI, plain function declarations or `const` arrow
functions in JSX, and `StatelessWidget` classes or helper methods in Flutter.

Custom components are inlined at compile time and support default parameter values, `children` composition, early-return guard clauses (`if` / `else` and `switch`), rest-prop destructuring (`...rest`), and JSX prop spreading (`<Button {...rest} />`):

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

### Components passed as props

In JSX, a prop can also accept a component reference and render it as a JSX tag (such as an icon slot):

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

For details on React wrapper compatibility (such as `React.memo`, `forwardRef`, and hook rules with guard clauses), see [Compiler profiles and lean apps](compatibility).

## Agent tools and MCP Apps

> **Status:** `useTool`, `<McpApp>` embeds (see
> [Sandboxed HTML and webviews](webviews#mcp-app-embeds-mcpapp)), and
> `export const mcpApp` producer bundles ship across Web, Android, iOS, and
> Flutter.

`useTool(name, options)` offers a screen action to AI agents. Call it as a
statement in the screen's body. Every platform exposes the same tool, with the
same name, description and parameters:

```jsx
export default function Cart() {
  const [items, setItems] = useState([]);
  const [coupon, setCoupon] = useState('');
  useTool('apply_coupon', {
    description: 'Apply a promotional discount code to the active cart',
    available: items.length > 0,
    parameters: {
      code: { type: 'string', description: 'Uppercase promo code', required: true },
    },
    execute: (args) => {
      setCoupon(args.code);
      return `Applied ${args.code}`;
    },
  });
  return <Text>{coupon}</Text>;
}
```

A tool returns a result string to the calling agent either by returning a value
from `execute` (for example `(args) => expr` or
`{ setState(...); return expr; }`) or by passing an explicit `result` option
(`result: expr` or `result: (args) => expr`). Both lower to typed commands plus
a CEL `result_expr` in no-script mode (preserving React render-snapshot
semantics for state read after `setState`) and evaluate identically on Web and
all three native clients. Results are truncated to at most 1,500 Unicode scalar
values on a scalar boundary, and argument JSON payloads larger than 256 KiB are
refused.

With `form: '<form id>'`, the tool fills that `<form>` instead. Its named
controls become parameters whether or not they bind to `useState`: descriptions
come from their labels, unbound controls are filled and read back on submission,
and password and file inputs are skipped. Without `execute`, the tool runs the
form's `onSubmit`. `autoSubmit: true` lets an agent submit without a user
action.

Mark state-mutating or irreversible actions with `consequential: true`:

*   **Trusted routes.** The runtime forwards `consequentialHint: true` to the
    agent host (for example WebMCP annotations) so the host can confirm, and
    generated iOS App Intents call `requestConfirmation()` before running.
*   **Untrusted routes.** A `consequential: true` tool must link a `<form>`
    without `autoSubmit` so the user reviews the pre-filled values and submits
    explicitly (`AE1099` rejects execute-only or `autoSubmit: true`
    consequential tools at compile time). As defense in depth, the web and
    native runtimes also force fill-and-wait on untrusted consequential form
    tools and refuse untrusted execute-only consequential tools with
    `"This tool needs a trusted screen."`.

Tools declared inside mounted `<LazyView>` sub-screens are exposed alongside the
root screen's tools on the web and all native clients. When multiple mounted
views declare the same wire name, the root screen wins (even while its
`available` guard is false), followed by `<LazyView>` sub-screens in mount
order. Unmounting or reloading a `<LazyView>` removes its tools and cancels any
call waiting for one of its forms.

Chrome recommends at most 30 characters for tool and parameter names, 500 for
tool descriptions and 150 for parameter descriptions. Over budget (`AE1098`), a
name is replaced by a hashed wire name, and arguments map back to the name you
wrote. A description is truncated at a word boundary, and a missing one is
derived from the name. A declaration the compiler cannot make valid is `AE1100`.

On the web, tools reach agents through WebMCP (`document.modelContext`):

*   **Before scripts run.** A form-linked tool with no `available` condition and
    no `exposedTo` list is written onto its `<form>` as WebMCP's declarative
    attributes (`toolname`, `tooldescription`, `toolautosubmit`). A control
    whose parameter description says more than its `<label>` also gets
    `toolparamdescription`.
*   **After hydration.** The `webmcp` plugin, which loads only on screens with
    tools, registers every tool with `registerTool`. It removes the form
    attributes first, so no tool is registered twice, and re-stamps them if a
    streaming tree patch replaces a form or control node. It unregisters a tool
    while `available` is false and registers it again when it turns true. When
    an SPA navigation or tree patch removes the screen or table, it unregisters
    the removed tools.
*   **When an agent calls a tool.** The plugin writes the arguments to their
    bound state keys and form controls, firing `input` and `change` as typing
    would. It then runs `execute` (or the form's `onSubmit`) with the arguments,
    and returns what `execute` returned as a string of at most 1,500 characters.
*   **Forms without `autoSubmit`.** As with Chrome's declarative WebMCP forms,
    the tool fills in and focuses the form, then waits for the user to submit
    it. The agent's call returns only then, with the values the user actually
    submitted (they may have edited them). The form's `onSubmit` runs once, as
    for any submission; a tool's own `execute` runs after it with
    `$event.agentInvoked` false. The call fails if the agent cancels it, the
    form leaves the page, the agent calls the tool again, or nobody submits
    within five minutes. Agent-run handlers see `$event.agentInvoked` true.

On a route compiled untrusted, `execute` runs in the route's sandbox frame like
every other handler. It receives the same `$event.args`, and its return value
(plain JSON, at most 64 KB) comes back to the agent.

A browser without WebMCP gets the form attributes only, and they do nothing
there.

Native clients share one implementation of the tool semantics in the core
(`core/src/agent_tools.rs`): the guard, the mapping of wire names back to your
parameter names, bound and unbound form field state, the untrusted consequential
policy, and the result.

*   **Android.** `AgentTools` lists the shown screen's tools (including mounted
    `<LazyView>` sub-screens) and runs them
    (`AgentTools.invoke(name, argsJson)`), for an in-app agent. With
    `"agent_tools": {"android_app_functions": true}` in
    `aether_app_config.json`, the scaffolder also generates AppFunctions (one
    per tool, across all routes), keeps each foreground tool enabled through
    `AppFunctionManager.setAppFunctionEnabled` only while its screen shows and
    its `available` condition holds, and registers the service. AppFunctions
    need `compileSdk 36`, Kotlin 2 and the KSP plugin, so the option is off by
    default. To verify AppFunctions end to end, enable the config flag, build
    with KSP, and invoke or observe tool availability through
    `AppFunctionManager` on an Android 16+ (API 36) device or with AndroidX
    `AppFunctionTestRule` under Robolectric (`@Config(sdk = [36])`).
*   **iOS.** The scaffolder generates one App Intent per tool (across all
    routes), plus App Shortcuts for the tools that need no argument; intents for
    `consequential: true` tools call `requestConfirmation()` first. A foreground
    tool opens the app and runs on the screen (or mounted `<LazyView>`) that
    declares it; it fails when that screen isn't showing or its `available`
    condition doesn't hold. `Intents.shared` exposes the same tools to an in-app
    agent.
*   **Flutter.** `controller.agentTools` (an `AgentToolBridge`) lists the
    screen's tools (`tools`, `availableTools`, including mounted `<LazyView>`
    sub-screens) and runs them (`invokeTool(name, args)`). The bridge of the
    screen shown last is `AgentToolBridge.active`, and it answers `listTools`
    and `invokeTool` on the `com.google.aetherux/agent_tools` method channel, so
    the host app's AppFunctions or App Intents can forward to it. The scaffolder
    generates `lib/mcp/aether_generated_tools.dart` (`AetherGeneratedTools.all`)
    for registering the tools.

`<McpApp>` embeds an MCP App (a `ui://` resource, SEP-1865) in a sandboxed
frame. Handlers receive the app's request parameters, and value-returning
`onToolCall` handlers lower their return expression to `tool_call_result_expr`
for both no-script and script modes:

<!-- snippet: expr
const flightId = "UA123";
-->

```jsx
<ErrorBoundary fallback={<Text>Seat map unavailable.</Text>}>
  <Suspense fallback={<Box className="animate-pulse" />}>
    <McpApp
      uri="ui://flights/seat-map"
      input={{ flightId }}
      onToolCall={(e) => Aether.host('mcpToolCall', e)}
    />
  </Suspense>
</ErrorBoundary>
```

The handlers are `onToolCall`, `onMessage`, `onContextUpdate`, `onOpenLink`,
`onLoad` and `onError`. Embeds are untrusted unless `aether_app_config.json`
says otherwise. A screen can itself be published as an MCP App with `export
const mcpApp = { uri: 'ui://app/screen', csp: { connectDomains: [...] } }`.

An embed whose `uri` is one of your own `export const mcpApp` screens (or whose
resolver answers `format: "aether"`) renders natively on Android, iOS, Flutter,
and Windows instead of in a web view; an embed of unknown format negotiates
(`accept=aether,html`) and falls back to the web view when the server answers
HTML. The native guest runs in its own state store and script realm:

*   It reads `mcp.input`, `mcp.result`, `mcp.hostContext` and `mcp.active`, and
    talks to the host only through `Aether.mcpApp.callTool`, `sendMessage`,
    `updateModelContext`, `openLink` and `onTeardown` (or
    `Aether.host('callTool', { name, arguments })`), which run your handlers
    exactly as a web view's requests do.
*   Its network requests must match its `csp.connectDomains` unless the embed is
    trusted, and never carry your app's cookies or credentials.
*   Even when trusted, it cannot navigate your app, use the camera, location,
    biometrics, file picker, sign-in or notifications, or read the clipboard,
    and its `useTool` tools never reach your agent surface.
*   `_meta.ui.prefersBorder` draws a 1 dp border, and `<Suspense>` /
    `<ErrorBoundary>` wrap it as they wrap a web view.

## Accessibility

Aether maps declarative accessibility properties to native assistive technologies across Android, iOS, Web, Windows, and Flutter:

| Attribute or modifier | Target | Android (TalkBack) | iOS (VoiceOver) | Web | Windows (Narrator) | Flutter (Semantics) | Description |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `a11yLabel` | All components | `contentDescription` | `accessibilityLabel` | `aria-label` | `AutomationProperties.Name` | `Semantics(label:)` | Screen reader label text. |
| `a11yRole` | All components | `Role` semantics | `accessibilityTraits` | `role` | `AutomationControlType` | `Semantics` role flags | Semantic role (`"button"`, `"heading"`, `"switch"`, `"checkbox"`, `"slider"`). |
| `a11yHint` | Interactive elements | Click label / hint | `accessibilityHint` | `aria-description` | `AutomationProperties.HelpText` | `Semantics(hint:)` | Action hint announced by screen readers. |
| `a11yHeadingLevel` | `<Text>` | `heading()` semantics | Heading trait | `aria-level` / `<h1>`–`<h6>` | `AutomationProperties.HeadingLevel` | `Semantics(header: true)` | Semantic heading rank (`1` to `6`). |
| `a11yHidden` | All components | `invisibleToUser()` | `accessibilityHidden(true)` | `aria-hidden="true"` | `AccessibilityView="Raw"` | `ExcludeSemantics` | Hides decorative elements from assistive technologies. |
