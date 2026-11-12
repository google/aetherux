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
  .foregroundStyle(Color(hex: 0x0F172A))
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
Paragraph(
  maxLines = 2,
  modifier = Modifier.textTruncation("end-at-word").autoSize("12px 16px"),
) {
  Text(
    text = "@bob",
    modifier = Modifier
      .clickable { navigate("/u/bob") }
      .background(Color(0xFFE0E0FF), RoundedCornerShape(8.dp)),
  )
  Text(text = " ")
  Image(src = "/verified.png", alt = "verified", modifier = Modifier.size(14.dp))
  Text(text = " shared a clip", modifier = Modifier.textDecorationStyle("dotted"))
}
```

\=== "SwiftUI"

```swift
HStack(spacing: 4) {
  Text("@bob")
    .padding(.horizontal, 6)
    .background(Color(hex: 0xE0E0FF))
    .cornerRadius(8)
    .onTapGesture {
      Aether.navigate("/u/bob")
    }
  AsyncImage(url: "/verified.png", alt: "verified")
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
  variant = ComponentVariant.Primary,
  size = ComponentSize.Large,
  onClick = { navigate("/checkout", prefetch = "viewport") },
) {
  Text("Proceed to Checkout")
}
```

\=== "SwiftUI"

```swift
Button("Proceed to Checkout") {
  Aether.navigate("/checkout", prefetch: "viewport")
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

```kotlin
Column(verticalArrangement = Arrangement.spacedBy(16.dp)) {
  OutlinedTextField(
    value = email,
    onValueChange = { email = it },
    placeholder = { Text("Enter email address") },
    rules = listOf(
      required("Email is required"),
      pattern("^[^@]+@[^@]+\\.[^@]+$", "Invalid email format"),
    ),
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
      min = 0f,
      max = 100f,
      step = 5f,
    )
  }

  SegmentedControl(
    value = frequency,
    options = listOf("Daily", "Weekly", "Monthly"),
    onValueChange = { frequency = it },
  )
}
```

\=== "SwiftUI"

```swift
VStack(alignment: .leading, spacing: 16) {
  TextField("Enter email address", text: $email)

  HStack(spacing: 16) {
    Toggle("", isOn: $notificationsEnabled)
    Slider(value: $volume, in: 0...100, step: 5)
  }

  SegmentedControl(
    selection: $frequency,
    options: ["Daily", "Weekly", "Monthly"]
  )
}
```

=== "JSX"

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
  Details(modifier = Modifier.className("tutorial-details-card"), open = true) {
    Summary {
      Text("Cluster deployment configuration", fontWeight = FontWeight.Bold)
    }
    Box(modifier = Modifier.padding(top = 8.dp)) {
      Text(
        "3 replicas running across us-central1 with automated failover.",
        color = AetherTheme.colors.textSecondary,
      )
    }
  }

  LinearProgressIndicator(progress = { 0.65f }, modifier = Modifier.fillMaxWidth())

  Gauge(
    value = 68.0,
    min = 0.0,
    max = 100.0,
    low = 50.0,
    high = 80.0,
    optimum = 20.0,
    modifier = Modifier.fillMaxWidth(),
  )
}
```

\=== "SwiftUI"

```swift
VStack(alignment: .leading, spacing: 12) {
  DisclosureGroup("Cluster deployment configuration", isExpanded: true) {
    Text("3 replicas running across us-central1 with automated failover.")
      .foregroundStyle(AetherTheme.colors.textMuted)
      .padding(.top, 8)
  }
  .className("tutorial-details-card")

  ProgressView(value: 65, total: 100)
    .frame(maxWidth: .infinity)

  Gauge(value: 68, in: 0...100)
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
  variant: ComponentVariant = ComponentVariant.Primary,
  modifier: Modifier = Modifier,
  onClick: () -> Unit,
) {
  Button(variant = variant, modifier = modifier, onClick = onClick) {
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
        .foregroundStyle(Color(hex: 0xEF4444))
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

```jsx
function IconButton({ icon: Icon = PlusIcon, label }) {
  return (
    <Button>
      <Icon size={16} />
      <Text>{label}</Text>
    </Button>
  );
}

<IconButton icon={StarIcon} label="Favorite" />
<IconButton icon={saved ? CheckIcon : PlusIcon} label="Save" />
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
