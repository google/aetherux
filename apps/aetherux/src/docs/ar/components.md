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
title: "كتالوج المكونات"
layout: "default"
---

يتضمن Aether مكتبة من مكونات واجهة المستخدم متعددة المنصات التي تُعرَض باستخدام عناصر تحكم أصلية على Android وiOS والويب. تستهلك المكونات القياسية رموز التصميم المهيأة في `tokens.json` و`tokens.map.json`. للاطّلاع على تفاصيل حول تخصيص رموز الألوان والخطوط والمسافات، راجِع [رموز التصميم والسمات](theming). وللاطّلاع على حاويات التخطيط، راجِع [عناصر التخطيط الأساسية](primitives). وللاطّلاع على الوسائط والرسومات وعروض الويب والمكونات الأصلية المخصّصة، راجِع [الصور والفيديو والصوت](media)، و[رسومات SVG وCanvas](graphics)، و[عناصر HTML المعزولة وعروض الويب](webviews)، و[العروض الأصلية](native_views).

## الطباعة والنصوص (`Text` و`Paragraph`)

يعرض `<Text>` (و`<Paragraph>` / `<p>`) النصوص مع طباعة متجاوبة، وربط برموز التصميم، واقتطاع النصوص متعددة الأسطر.

يوضّح الجدول التالي الخصائص المدعومة في `<Text>`:

```props
- name: "fontSize / size"
  type: "number | SpValue"
  description: حجم الخط بالبكسل أو بالبكسل المستقل عن المقياس (`sp`).

- name: "fontWeight / weight"
  type: '"normal" | "medium" | "semibold" | "bold"'
  description: سُمك الخط.

- name: color
  type: "string | Color"
  description: رمز اللون السداسي عشري للنص أو مرجع رمز التصميم.

- name: "textAlign / alignment"
  type: '"left" | "center" | "right" | "start" | "end"'
  description: المحاذاة الأفقية للنص.

- name: maxLines
  type: "number"
  description: الحد الأقصى لعدد الأسطر قبل الاقتطاع بعلامة الحذف.
```

يعرض المثال التالي عنوانًا بخط عريض في JSX وCompose وDart:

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

### النص المنسَّق

تندمج العناصر السطرية المتداخلة داخل حاوية نصية في عقدة نصية واحدة ذات مقاطع منسَّقة عبر Android وiOS والويب:

* **المقاطع القابلة للنقر**: يؤدي إرفاق `onClick` أو `onLongPress` بعنصر `<span>` سطري (أو `Text` متداخل في Compose) إلى جعل نطاق النص هذا تفاعليًا مع الحفاظ على الفقرة المحيطة كتخطيط نصي واحد.
* **الصور السطرية**: يؤدي وضع عنصر `<img src width height alt>` ثابت (أو `Image` في Compose) داخل فقرة إلى تضمين الصورة على نفس السطر مع خط الأساس للنص. استخدِم `style={{ verticalAlign: "middle" }}` (أو `"baseline"` / `"bottom"`) للتحكم في المحاذاة العمودية.
* **أنماط المقاطع**: يؤدي ضبط `borderRadius` و`backgroundColor` على عنصر `span` سطري إلى رسم تمييز دائري الحواف. كما يُدعم كلٌّ من `textDecorationStyle` (`dotted`، `dashed`، `double`، `wavy`) و`fontVariationSettings` (`'"wght" 650, "wdth" 75'`) على المقاطع الفردية.

تدعم عناصر النص أيضًا مفتاحَي نمط تخطيط إضافيين يتجاوزان CSS القياسي:

```props
- name: autoSize
  type: "string"
  description: يقلّص حجم الخط من الحد الأقصى نزولاً حتى يتسع النص ضمن `maxLines` (مثل `"12px 20px"`، أو `"12px 20px 2px"`، أو `"18px, 16px, 14px"`).

- name: textTruncation
  type: '"end" | "start" | "middle" | "end-at-word"'
  default: '"end"'
  description: يتحكم في موضع اقتطاع النص الفائض. ينطبق `start` و`middle` على النص المكون من سطر واحد؛ بينما يُقتطع النص متعدد الأسطر في النهاية.
```

يجمع المثال التالي بين شارة إشارة قابلة للنقر وأيقونة شارة سطرية وتسطير منقط داخل فقرة نصية منسَّقة واحدة:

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

## الأزرار

يُطلِق `<Button>` تحديثات الحالة التصريحية وإجراءات الخادم والتنقل بين المسارات مع استجابة ضغط أصلية خاصة بالمنصة.

يوضّح الجدول التالي الخصائص المدعومة في `<Button>`:

```props
- name: variant
  type: '"primary" | "secondary" | "outline" | "ghost" | "destructive"'
  default: '"primary"'
  description: متغير النمط المرئي (`ComponentVariant` في Kotlin).

- name: size
  type: '"xs" | "sm" | "md" | "lg" | "xl"'
  default: '"md"'
  description: الإعداد المسبق لحجم الزر (`ComponentSize` في Kotlin).

- name: disabled
  type: "boolean"
  default: "false"
  description: يعطّل التفاعل عبر المؤشر ولوحة المفاتيح.

- name: "onClick / onTap"
  type: "Action"
  description: الإجراء الذي يتم تشغيله عند تنشيط الزر.
```

يعرض المثال التالي زر إتمام الدفع الأساسي مع الجلب المسبق عند الظهور في منفذ العرض:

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

## عناصر التحكم في النماذج

يوفر Aether عناصر تحكم في النماذج مرتبطة بالحالة — بما في ذلك `<Input>` و`<Switch>` و`<Checkbox>` و`<Slider>` و`<SegmentedControl>` و`<Picker>` و`<DatePicker>` — مع قواعد تحقق من جانب العميل.

يوضّح الجدول التالي الخصائص المدعومة في `<Input>`:

```props
- name: value
  type: "string | number"
  description: قيمة الإدخال الحالية المرتبطة بالحالة.

- name: stateKey
  type: "string"
  description: مفتاح الحالة الذي يتم تحديثه عندما يعدّل المستخدم حقل الإدخال.

- name: placeholder
  type: "string"
  description: نص عنصر نائب يظهر عندما تكون قيمة الإدخال فارغة.

- name: multiline
  type: "boolean"
  default: "false"
  description: يعرض منطقة نصية متعددة الأسطر عندما تكون القيمة `true`.

- name: rules
  type: "Array<ValidationRule>"
  description: قواعد التحقق التي يقيّمها العميل (`required`، `pattern`، `minLength`، `maxLength`، `customCel`).

- name: syncTrigger
  type: '"onChange" | "onBlur"'
  default: '"onChange"'
  description: يتحكم في توقيت مزامنة العميل لربط الإدخال.
```

يربط المثال التالي حقل إدخال بريد إلكتروني خاضعًا للتحقق، ومفتاح تبديل، وشريط تمرير، وعنصر تحكم مقسَّمًا بالحالة المحلية:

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

## أقسام الكشف وأشرطة التقدم والمقاييس

يدعم Aether أقسام الكشف القابلة للطي (`<Details>` و`<Summary>`)، ومؤشرات التقدم المحددة وغير المحددة (`<ProgressBar>`)، ومقاييس العتبات (`<Gauge>`)، والطبقات العائمة المشروطة (`<Dialog>` و`<Drawer>`). للاطّلاع على الوثائق الكاملة حول مربعات الحوار والألواح والأدراج، راجِع [الطبقات العائمة ومربعات الحوار والأدراج](overlays).

يلخّص الجدول التالي عناصر الواجهة التفاعلية هذه:

| المكوّن           | JSX                                       | Compose                                | Dart                            | الوصف       |
| :---------------- | :---------------------------------------- | :------------------------------------- | :------------------------------ | :---------- |
| **`Details` /     | `<details                                 | `Details(open = true) { Summary { ...  | `ExpansionTile(title:           | حاوية كشف   |
: `Summary`**       : open><summary>...</summary>...</details>` : } ... }`                               : Text(...), initiallyExpanded\:  : قابلة للطي  :
:                   :                                           :                                        : true, children\: [...])`        : ورأس        :
:                   :                                           :                                        :                                 : للتبديل.    :
| **`ProgressBar`** | `<ProgressBar value={65} max={100} />` أو | `LinearProgressIndicator(progress = {  | `LinearProgressIndicator(value: | شريط إكمال  |
:                   : `<progress>`                              : 0.65f })`                              : 0.65)`                          : محدد أو غير :
:                   :                                           :                                        :                                 : محدد (احذف  :
:                   :                                           :                                        :                                 : `value`     :
:                   :                                           :                                        :                                 : للوضع غير   :
:                   :                                           :                                        :                                 : المحدد).    :
| **`Gauge`**       | `<Gauge value={78} min={0} max={100}      | `Gauge(value = 78.0, min = 0.0, max =  | `Gauge(value: 78, min: 0, max:  | مقياس عتبات |
:                   : low={50} high={80} optimum={20} />` أو    : 100.0, low = 50.0, high = 80.0,        : 100, low\: 50, high\: 80,       : قياسي يلوّن :
:                   : `<meter>`                                 : optimum = 20.0)`                       : optimum\: 20)`                  : الشريط      :
:                   :                                           :                                        :                                 : بناءً على   :
:                   :                                           :                                        :                                 : مناطق `low` :
:                   :                                           :                                        :                                 : و`high`     :
:                   :                                           :                                        :                                 : و`optimum`. :
| **`Dialog`**      | `<Dialog visibleKey="showModal" modal     | `if (showModal) { AlertDialog(...) }`  | `AlertDialog(title: ...,        | طبقة عائمة  |
:                   : dismissible>`                             :                                        : content\: ..., actions\:        : لمربع حوار  :
:                   :                                           :                                        : [...])`                         : مشروط أو    :
:                   :                                           :                                        :                                 : غير مشروط.  :
| **`Drawer`**      | `<Drawer visibleKey="drawerOpen"          | `ModalNavigationDrawer(drawerState =   | `Drawer(child: ...)`            | لوح جانبي   |
:                   : anchor="right">`                          : drawerState, ...)`                     :                                 : أو سفلي     :
:                   :                                           :                                        :                                 : مثبَّت      :
:                   :                                           :                                        :                                 : بالحافة.    :

يعرض المثال التالي بطاقة كشف قابلة للطي، وشريط تقدم، ومقياس عتبات:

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

## المكونات المخصصة

يمكنك تجميع العناصر الأساسية والمكونات القياسية في مكونات مخصصة قابلة لإعادة
الاستخدام باستخدام تصريحات الدوال القياسية أو دوال السهم `const` في JSX، ودوال
`@Composable` في Compose، وفئات `StatelessWidget` / `StatefulWidget` في Dart.

تُدمج المكونات المخصصة مباشرةً وقت الترجمة وتدعم القيم الافتراضية للمعاملات، وتركيب العناصر الفرعية (`children`)، وشروط الحراسة للإرجاع المبكر (`if` / `else` و`switch`)، وتفكيك باقي الخصائص (`...rest`)، وتمرير خصائص JSX (`<Button {...rest} />`):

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

### المكونات الممرَّرة كخصائص

في JSX، يمكن للخاصية أيضًا قبول مرجع إلى مكوّن وعرضه كوسم JSX (مثل موضع أيقونة):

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

للاطّلاع على تفاصيل التوافق مع أغلفة React (مثل `React.memo` و`forwardRef` وقواعد الخطافات مع شروط الحراسة)، راجِع [التوافق مع React وCompose](compatibility).

## إمكانية الوصول

يربط Aether خصائص إمكانية الوصول التصريحية بالتقنيات المساعدة الأصلية عبر Android وiOS والويب:

| السمة أو المعدِّل | الهدف | Android (TalkBack) | iOS (VoiceOver) | Web | الوصف |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `a11yLabel` | جميع المكونات | `contentDescription` | `accessibilityLabel` | `aria-label` | نص التسمية لقارئ الشاشة. |
| `a11yRole` | جميع المكونات | دلالات `Role` | `accessibilityTraits` | `role` | الدور الدلالي (`"button"`، `"heading"`، `"switch"`، `"checkbox"`، `"slider"`). |
| `a11yHint` | العناصر التفاعلية | تسمية / تلميح النقر | `accessibilityHint` | `aria-description` | تلميح الإجراء الذي تعلنه قارئات الشاشة. |
| `a11yHeadingLevel` | `<Text>` | دلالات `heading()` | سمة العنوان | `aria-level` / `<h1>`–`<h6>` | الرتبة الدلالية للعنوان (`1` إلى `6`). |
| `a11yHidden` | جميع المكونات | `invisibleToUser()` | `accessibilityHidden(true)` | `aria-hidden="true"` | يخفي العناصر الزخرفية عن التقنيات المساعدة. |
