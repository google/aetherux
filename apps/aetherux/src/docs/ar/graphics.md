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
title: "رسومات SVG وCanvas"
layout: "default"
---

يوفّر Aether عنصرين أساسيين للرسومات ثنائية الأبعاد (2D) يُعرضان بصورة أصلية عبر أنظمة Android وiOS والويب دون استخدام WebViews:

*   **`<svg>`** تصريحي. استخدمه للأيقونات والرسوم التوضيحية والمقاييس والرسومات
    المتجهة مع `<animate>` و`<animateTransform>` (يُكتب عبر `Canvas` مع
    `rememberInfiniteTransition` في Compose، أو `TimelineView(.animation)` مع
    `Canvas` في SwiftUI، أو `<svg>` في JSX، أو `CustomPaint` مع
    `AnimationController` في Flutter). ولا يتطلب برمجة نصية من جانب العميل.
* **`<canvas>` / `Canvas()`** يعمل بالوضع الفوري (immediate-mode). تكتب فيه دالة `onDraw` تعيد رسم السطح في كل إطار. استخدمه للمخططات البيانية والمحاكاة وأشرطة التمرير الزمنية (scrubbers) والرسم الإجرائي.

يُفضّل استخدام `<svg>` عندما يكون قادرًا على التعبير عن تصميمك المرئي؛ إذ يتميز بعبء تشغيل أقل، ويعمل عند تعطيل البرامج النصية، ويستخدم رسوم SMIL المتحركة الأصلية في المتصفح على الويب.

## عنصر `<svg>` المتحرّك

اكتب رسوم SMIL المتحركة كعناصر فرعية داخل `<svg>`:

\=== "Compose"

```kotlin
// يقود rememberInfiniteTransition المتكرر نصف القطر: يحوّله ktc إلى SVG <animate>.
val transition = rememberInfiniteTransition(label = "pulse")
val radius by
  transition.animateFloat(
    initialValue = 8f,
    targetValue = 22f,
    animationSpec =
      infiniteRepeatable(
        animation = tween(durationMillis = 750),
        repeatMode = RepeatMode.Reverse,
      ),
    label = "r",
  )

Canvas(modifier = Modifier.size(300.dp, 80.dp)) {
  drawCircle(
    color = Color(0xFF3B82F6),
    radius = radius,
    center = Offset(150f, 40f),
  )
}
```

\=== "SwiftUI"

```swift
// يعيد TimelineView رسم Canvas في كل إطار: يأخذ swc عيّنات من نصف القطر على مدى دورة واحدة ويحوّلها إلى SVG <animate>.
TimelineView(.animation) { timeline in
  Canvas { context, size in
    let phase =
      timeline.date.timeIntervalSinceReferenceDate
        .truncatingRemainder(dividingBy: 1.5) / 1.5
    let radius = 8 + 14 * (1 - abs(1 - 2 * phase))
    context.fill(
      Path(
        ellipseIn: CGRect(
          x: 150 - radius, y: 40 - radius, width: radius * 2, height: radius * 2)),
      with: .color(Color(red: 59 / 255, green: 130 / 255, blue: 246 / 255)))
  }
}
.frame(width: 300, height: 80)
```

=== "JSX"

```jsx
<svg viewBox="0 0 300 80" width="100%" height="100%">
  <circle cx={150} cy={40} r={8} fill="#3b82f6">
    <animate attributeName="r" values="8;22;8" dur="1.5s" repeatCount="indefinite" />
  </circle>
</svg>
```

\=== "Flutter"

```dart
// A repeating Tween drives the radius: dartc lowers it to SVG <animate>.
class PulseDotPainter extends CustomPainter {
  PulseDotPainter({required this.radius}) : super(repaint: radius);

  final Animation<double> radius;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.drawCircle(
      const Offset(150, 40),
      radius.value,
      Paint()..color = const Color(0xFF3B82F6),
    );
  }

  @override
  bool shouldRepaint(covariant PulseDotPainter oldDelegate) => false;
}

// In a State with TickerProviderStateMixin: 8 -> 22 -> 8 every 1.5 s.
late final AnimationController _pulse = AnimationController(
  vsync: this,
  duration: const Duration(milliseconds: 750),
)..repeat(reverse: true);

CustomPaint(
  size: const Size(300, 80),
  painter: PulseDotPainter(
    radius: Tween<double>(begin: 8, end: 22).animate(_pulse),
  ),
)
```

يعمل عنصر `<svg>` المتحرّك عبر المنصات على النحو التالي:

* **الويب**: يصدر العرض من جانب الخادم (SSR) ترميز SVG قياسيًا وينفّذ المتصفح SMIL بصورة أصلية. تعمل وحدة وقت تشغيل كسولة التحميل (`svg_motion`، التي تُحمَّل فقط في الصفحات التي تحتوي على SMIL) على مزامنة الرسوم المتحركة عند `t = 0` أثناء الإماهة (hydration)، وتوقفها مؤقتًا عندما يكون SVG خارج الشاشة، أو عندما تكون علامة تبويب المتصفح مخفية، أو عندما يفضّل المستخدم تقليل الحركة.
* **Android وiOS**: تقيّم نواة Rust استيفاءات SMIL وتترجم SVG إلى قائمة عرض ثنائية بصيغة `AE2D` تعيد المنصة المضيفة تشغيلها في كل إطار.
* **المشغِّلات غير المدعومة**: يرفض المترجم سمات `begin` القائمة على الأحداث (مثل `begin="click"`) (`AE1066`). استخدم إزاحة زمنية رقمية مثل `0s` أو `250ms` بدلاً من ذلك.
* **الحدود لكل SVG**: يتم تقييم 256 عنصرًا كحد أقصى من عناصر `<animate>` و`<animateTransform>` لكل إطار SVG (`SECURITY_SVG_MAX_ANIMATIONS`)، ويُترجَم تداخل `<g>` / `<svg>` حتى 32 مستوى (`SECURITY_SVG_MAX_DEPTH`).

## `<canvas>` و`onDraw`

استخدم `<canvas>` في JSX أو `Canvas(...)` في Compose أو `CustomPaint` مع
`CustomPainter` في Dart لرسم رسومات ثنائية الأبعاد إجرائية:

\=== "Compose"

```kotlin
Canvas(
  modifier = Modifier.size(300.dp, 120.dp),
  animate = true,
) {
  val path = Path()
  for (x in 0..300 step 6) {
    val y = 60f + sin(x * 0.05f + t * 3f) * 32f
    if (x == 0) path.moveTo(x.toFloat(), y) else path.lineTo(x.toFloat(), y)
  }
  drawPath(
    path = path,
    color = Color(0xFF10B981),
    style = Stroke(width = 2.dp.toPx()),
  )
}
```

\=== "SwiftUI"

```swift
ScriptCanvas(
  animate: true,
  targetFps: 120,
  onDraw: """
    (ctx, frame, state) => {
      ctx.clearRect(0, 0, frame.width, frame.height);
      ctx.strokeStyle = '#10b981';
      ctx.lineWidth = 2;
      ctx.beginPath();
      for (let x = 0; x <= frame.width; x += 6) {
        const y = frame.height / 2 + Math.sin(x * 0.05 + frame.t * 3) * 32;
        if (x === 0) ctx.moveTo(x, y); else ctx.lineTo(x, y);
      }
      ctx.stroke();
    }
  """
)
.frame(width: 300, height: 120)
```

=== "JSX"

```jsx
<canvas
  width={300}
  height={120}
  animate={true}
  targetFps={120}
  onDraw={(ctx, frame, state) => {
    ctx.clearRect(0, 0, frame.width, frame.height);
    ctx.strokeStyle = "#10b981";
    ctx.lineWidth = 2;
    ctx.beginPath();
    for (let x = 0; x <= frame.width; x += 6) {
      const y = frame.height / 2 + Math.sin(x * 0.05 + frame.t * 3) * 32;
      if (x === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();
  }}
>
  Sine wave animation
</canvas>
```

\=== "Flutter"

```dart
// A painter a repeating AnimationController drives compiles to an animated
// <canvas>: paint() runs every frame and the controller's value is its phase.
class SineWavePainter extends CustomPainter {
  SineWavePainter(this.animation) : super(repaint: animation);

  final Animation<double> animation;

  @override
  void paint(Canvas canvas, Size size) {
    final phase = animation.value * 2 * math.pi;
    final wave = Path();
    for (var x = 0.0; x <= size.width; x += 6) {
      final y = size.height / 2 + math.sin(x * 0.05 + phase) * 32;
      if (x == 0) {
        wave.moveTo(x, y);
      } else {
        wave.lineTo(x, y);
      }
    }
    canvas.drawPath(
      wave,
      Paint()
        ..color = const Color(0xFF10B981)
        ..style = PaintingStyle.stroke
        ..strokeWidth = 2,
    );
  }

  @override
  bool shouldRepaint(covariant SineWavePainter oldDelegate) => false;
}

// In a State with TickerProviderStateMixin: one period every 2π/3 s.
late final AnimationController _wave = AnimationController(
  vsync: this,
  duration: const Duration(milliseconds: 2094),
)..repeat();

Semantics(
  label: 'Sine wave',
  child: CustomPaint(size: const Size(300, 120), painter: SineWavePainter(_wave)),
)
```

### خصائص Canvas

يوضّح الجدول التالي الخصائص المدعومة في `<canvas>` / `Canvas()`:

```props
- name: onDraw
  type: "(ctx, frame, state, props) => void"
  required: true
  description: دالة رد النداء للرسم بالوضع الفوري.

- name: "width, height"
  type: "number"
  default: "300, 150"
  description: حجم الرسم المنطقي. يحجز نسبة العرض إلى الارتفاع قبل الإطار الأول لمنع إزاحات التخطيط.

- name: animate
  type: "boolean"
  default: "inferred"
  description: يعيد الرسم باستمرار. إذا حُذفت، يتم تمكينها تلقائيًا عندما تقرأ `onDraw` كلاً من `frame.t` أو `frame.dt` أو `frame.frameCount` أو `frame.pointer`.

- name: "children / fallbackText"
  type: "string"
  description: النص البديل المكشوف لقارئات الشاشة والمعروض عند تعطيل البرامج النصية.

- name: targetFps
  type: "number"
  default: "120"
  description: الحد الأقصى لمعدل الإطارات عند التحريك (`30`، `60`، `120`).

- name: watch
  type: "string[]"
  default: "inferred"
  description: مفاتيح الحالة التي تؤدي إلى إعادة الرسم عند تغيّرها. إذا حُذفت، يستنتجها المترجم من قراءات `state.<key>`.
```

في Compose، استخدِم استدعاءات `DrawScope` القياسية (`drawRect` و`drawLine` و`drawCircle` و`Path` و`drawPath`) مباشرةً داخل التعبير البرمجي اللاحق `Canvas { ... }` (حيث تتوفر `size` و`center` و`t` في النطاق). في JSX وSwiftUI، تستقبل `onDraw` المعاملات `(ctx, frame, state) => { ... }` أو ترسم عبر سياق لوحة الرسم.

### عقد `onDraw`

تستدعي بيئة التشغيل `onDraw(ctx, frame, state, props)` مرة واحدة لكل إطار وفقًا للقواعد التالية:

* **إعادة رسم السطح بالكامل في كل إطار**: يبدأ كل إطار من سطح شفاف مع حالة `ctx` الافتراضية.
* **إبقاء `onDraw` للقراءة فقط**: يُعدّ كل من `state` و`props` عرضين مجمّدين، ويؤدي تعديلهما إلى إطلاق خطأ. إن استدعاء `setState` أو `Aether.write` أو `Aether.storage` أو `fetch` أو `setTimeout` أو `setInterval` أو واجهات برمجة تطبيقات الإضافات داخل `onDraw` يمثّل خطأ ترجمة (`AE2106`) ويفشل أيضًا وقت التشغيل. لتعديل الحالة استجابةً لإدخال المستخدم، أرفق معالج أحداث مثل `onPointerUp` أو `onClick` بعنصر `<canvas>`.
* **حفظ الحالة الخاصة بكل canvas في `frame.scratch` فقط**: لا يُضمن بقاء متغيرات الإغلاق والوحدة عبر الإطارات لأن محرك البرامج النصية على الأجهزة الجوالة قد يعيد التعيين بين الإطارات، كما أن مسارات الويب غير الموثوقة تعمل داخل iframe معزول (sandbox). استخدم `frame.scratch` للحالة العابرة للإطارات.
* **الالتزام بحدود التنفيذ لكل إطار**: إذا تجاوز إطار ما ميزانية التنفيذ المخصصة له (راجع [حدود التنفيذ](#execution-limits))، تسقط بيئة التشغيل ذلك الإطار وتحتفظ بالإطار السابق على الشاشة.
* **العرض بخط أنابيب خارج الخيط الرئيسي على الأجهزة الجوالة**: على نظامَي Android وiOS، يعمل عنصر canvas المتحرّك خارج خيط واجهة المستخدم ويعرض الإطار المكتمل للنبضة الرأسية (vsync) السابقة بينما يرسم خيط البرامج النصية الإطار التالي. تبلغ ميزانيته 16 مللي ثانية من وقت وحدة المعالجة المركزية لخيط البرامج النصية لكل إطار، بحيث يعمل رسم يستغرق 10 مللي ثانية بسلاسة بمعدل 60 إطارًا في الثانية دون تعطيل خيط واجهة المستخدم. أما عناصر canvas غير المتحركة فتُرسم بشكل متزامن قبل العرض.
* **الخفض التكيّفي لمعدل الإطارات على الأجهزة الجوالة**: إذا تجاوزت `onDraw` نسبة 70% من الفاصل الزمني للإطار لمدة 8 إطارات متتالية على Android أو iOS، يخفض canvas معدل إطاراته إلى النصف (على سبيل المثال، من 120 إطارًا في الثانية إلى 60 إطارًا في الثانية، أو إلى 30 إطارًا في الثانية إذا تجاوزت عمليات الرسم 90% من الفاصل الزمني الأطول) ويعود لرفعه مجددًا بمجرد بقاء أوقات الرسم أقل من 50% من الفاصل الزمني الأسرع لمدة ثانيتين. يبلّغ `frame.dt` دائمًا عن الوقت الفعلي المنقضي بين الإطارات المرسومة.

### الكائن `frame`

المعامل `frame` المُمرَّر إلى `onDraw` مجمّد ويحتوي على الخصائص التالية:

```props
- name: "width, height"
  type: "number"
  description: العرض والارتفاع المنطقيان المطابقان لخاصيتَي `width` و`height`.

- name: dpr
  type: "number"
  description: نسبة البكسل للجهاز. ارسم بالإحداثيات المنطقية؛ إذ تتولى المنصة تغيير الحجم تلقائيًا.

- name: "t, dt"
  type: "number"
  description: الثواني المنقضية منذ تركيب canvas (`t`) ومنذ الإطار المرسوم السابق (`dt`).

- name: frameCount
  type: "number"
  description: إجمالي الإطارات المرسومة حتى الآن لهذا الـ canvas.

- name: pointer
  type: "{ x: number; y: number; isDown: boolean; velocityX: number; velocityY: number }"
  description: إحداثيات المؤشر وسرعته بالإحداثيات المنطقية (الأسماء المختصرة: `down`، `vx`، `vy`).

- name: scratch
  type: "Float64Array"
  description: مصفوفة `Float64Array` مكوّنة من 2,048 رقمًا (16 كيبيبايت، `CANVAS_SCRATCH_BYTES`) تستمر عبر الإطارات. استخدمها للنوابض والجسيمات والتنعيم.

- name: format
  type: "{ number, dateTime, toFixed }"
  description: منسِّقات مدركة للإعدادات المحلية: `format.number(value, options?)` و`format.dateTime(ts, options?)` و`format.toFixed(value, digits)`. تستخدم هذه المنسِّقات نفس محرك الإعدادات المحلية مثل بقية واجهة المستخدم.
```

### واجهة `ctx` API المدعومة

ينفّذ المعامل `ctx` مجموعة فرعية متعددة المنصات من `CanvasRenderingContext2D`:

* **الحالة**: `save`، `restore`.
* **التحويلات**: `translate`، `rotate`، `scale`، `transform`، `setTransform`، `resetTransform`.
* **المسارات**: `beginPath`، `closePath`، `moveTo`، `lineTo`، `quadraticCurveTo`، `bezierCurveTo`، `arc`، `arcTo`، `ellipse`، `rect`، `roundRect`، `fill(fillRule?)`، `stroke`، `clip(fillRule?)`، و`drawPath(svgPathData)` لسلسلة مسار `d` في SVG.
* **الأشكال**: `clearRect`، `fillRect`، `strokeRect`، `fillRoundRect(x, y, w, h, rx, ry?)`.
* **النص**: `fillText`، `strokeText`، `measureText`.
* **الخطوط**: `setLineDash`، `getLineDash`.
* **التدرجات اللونية**: `createLinearGradient`، `createRadialGradient`، و`addColorStop(offset, color)`.
* **الخصائص**: `fillStyle`، `strokeStyle`، `lineWidth`، `lineCap`، `lineJoin`، `miterLimit`، `lineDashOffset`، `globalAlpha`، `globalCompositeOperation`، `font`، `textAlign`، `textBaseline`، `shadowColor`، `shadowBlur`، `shadowOffsetX`، `shadowOffsetY`، وخاصيتا `width` و`height` للقراءة فقط.

تقبل الألوان أي سلسلة ألوان CSS، أو رمز تصميم (`var(--color-primary)`)، أو `currentColor`.

على الأجهزة الجوالة، يستعلم `measureText` من المنصة مرة واحدة لكل خط وسلسلة نصية فريدين ويخزّن النتيجة مؤقتًا. إذا طلب إطار واحد أكثر من 32 قياسًا غير مخزّن مؤقتًا، تستخدم الاستدعاءات المتبقية عرضًا تقديريًا لذلك الإطار وتخزّن القياس الدقيق للمنصة مؤقتًا في الإطار التالي.

### واجهات برمجة تطبيقات canvas المستثناة

لا تُدعم واجهات برمجة التطبيقات التي تعيد قراءة البكسلات أو تحمّل موارد خارجية أو تمكّن البصمة الرقمية (fingerprinting). يؤدي استدعاء أي من الطرق التالية إلى إصدار خطأ الترجمة `AE2106` وإطلاق `TypeError` وقت التشغيل:

* `getImageData`، `putImageData`، `createImageData`
* `drawImage`، `createPattern`
*   `isPointInStroke`
* `toDataURL`، `toBlob`
* `ctx.filter`

لدمج صورة مع canvas، ضع طبقة `<Image>` خلف أو فوق `<canvas>` داخل `<Box>`.

### حدود التنفيذ

عندما يصل إطار إلى حد الأوامر أو البايتات، يتم تجاهل استدعاءات الرسم اللاحقة في ذلك الإطار مع الحفاظ على الأوامر السابقة في الإطار. عندما تطلق `onDraw` استثناءً أو تتجاوز الميزانية الزمنية، يحتفظ canvas بإطاره السابق.

يسرد الجدول التالي حدود التنفيذ لكل إطار المطبّقة عبر المنصات:

| الحد | القيمة | الثابت |
| :--- | :--- | :--- |
| وقت الرسم لكل إطار (متزامن) | 4 مللي ثانية | `SECURITY_CANVAS_EXECUTION_CEILING_MS` |
| وقت الرسم لكل إطار (canvas متحرّك على Android وiOS) | 16 مللي ثانية من وقت وحدة المعالجة المركزية لخيط البرامج النصية (64 مللي ثانية للوقت الفعلي) | `SECURITY_CANVAS_PIPELINED_CPU_BUDGET_MS`, `SECURITY_CANVAS_PIPELINED_WALL_CEILING_MS` |
| أوامر الرسم لكل إطار | 4,096 | `SECURITY_CANVAS_MAX_COMMANDS` |
| حجم قائمة العرض لكل إطار | 64 كيبيبايت | `SECURITY_CANVAS_MAX_BYTES` |
| تكرارات الحلقات لكل إطار (الأجهزة الجوالة) | 4,096 | `SECURITY_CANVAS_MAX_LOOP_ITERATIONS` |
| عمق الاستدعاء الذاتي (recursion) لكل إطار (الأجهزة الجوالة) | 16 | `SECURITY_CANVAS_MAX_RECURSION_DEPTH` |
| التدرجات اللونية لكل إطار | 256 | `SECURITY_CANVAS_MAX_GRADIENTS` |
| نقاط توقف الألوان لكل تدرج | 32 | `CANVAS_MAX_GRADIENT_STOPS` |
| إدخالات `setLineDash` | 16 | `CANVAS_MAX_DASH_ENTRIES` |
| عمق تداخل `save()` | 64 | `SECURITY_CANVAS_MAX_SAVE_DEPTH` |
| حجم المخزن المؤقت (scratch buffer) | 16 كيبيبايت (2,048 قيمة `Float64`) | `CANVAS_SCRATCH_BYTES` |

### الحركة والرؤية وإمكانية الوصول

* **تقليل الحركة**: عندما يمكّن المستخدم تقليل الحركة (Reduce Motion في iOS، أو إزالة الرسوم المتحركة في Android، أو `prefers-reduced-motion` على الويب)، تتوقف الرسوم المتحركة المعتمدة على الوقت ويعرض canvas إطاره عند `t = 0`. صمِّم إطار `t = 0` بحيث ينقل محتوى ذا معنى بحد ذاته.
* **الإيقاف المؤقت خارج الشاشة وفي الخلفية**: تتوقف عناصر canvas وSVG المتحركة مؤقتًا عندما تكون خارج الشاشة، أو عندما تكون علامة تبويب المتصفح مخفية، أو عندما ينتقل تطبيق الجوال إلى الخلفية، وتستأنف عملها تلقائيًا عند ظهورها مرة أخرى.
* **قارئات الشاشة**: وفِّر نصًا بديلاً وصفيًا عبر العناصر الفرعية (`children`) أو `fallbackText` حتى تتمكن التقنيات المساعدة من إعلان محتوى canvas.

### المسارات غير الموثوقة

على الويب، تُنفَّذ دالة رد النداء `onDraw` الخاصة بمسار غير موثوق داخل iframe معزول (sandbox) وتسجّل أوامر الرسم التي تعيد الصفحة المضيفة تشغيلها على عنصر canvas. ينطبق نفس العقد وحدود التنفيذ، مع ثلاث قواعد عزل إضافية:

* تُسلسَل الإحداثيات والمعاملات المسجَّلة كأعداد عشرية بحجم 32 بت (بما يطابق الأجهزة الجوالة).
* إذا لم تستجب البيئة المعزولة خلال 250 مللي ثانية، يتوقف canvas مؤقتًا ويحتفظ بآخر إطار معروض له.
* عندما تصرّح جميع عناصر canvas المعزولة في الصفحة عن مفاتيح `watch` أو تستنتجها، تمرّر الصفحة المضيفة مفاتيح الحالة ذات المستوى الأعلى تلك فقط إلى البيئة المعزولة. وتؤدي قراءة مفتاح حالة غير مراقَب إلى إرجاع `undefined` وتسجيل تحذير لمرة واحدة في وحدة التحكم يذكر اسم المفتاح المطلوب إضافته إلى `watch`.

على الأجهزة الجوالة، تعمل دوال الرسم غير الموثوقة في مجال برمجي معزول ومفصول عن المسارات الموثوقة.

## حِزم العروض الأصلية لرسوم Lottie والمشاهد ثلاثية الأبعاد

بالنسبة إلى الرسوم المتحركة المتجهة المؤلَّفة في After Effects أو منافذ العرض التفاعلية ثلاثية الأبعاد والواقع الممتد (3D/XR)، يوفّر Aether حزمتين رسميتين من حِزم العروض الأصلية للطرف الأول:

* **`@aether/lottie` (`<Lottie>` / `Lottie()`)**: تشغّل رسوم Bodymovin المتجهة بصيغة JSON (`.json`) و`dotLottie` (`.lottie`) بصورة أصلية عبر `lottie-compose` على Android، و`lottie-ios` على iOS، و`lottie-web` على الويب.
* **`@aether/three-live` (`<ThreeLive>` / `ThreeLive()`, `<xr-live>`)**: تعرض مشاهد ثلاثية الأبعاد تفاعلية وأصول GLB/glTF عبر الويب (`<three-live>` WebGL2/WebXR)، وAndroid (Filament)، وiOS (RealityKit).

ونظرًا لأن هذه الحِزم تُعدّ [عروضًا أصلية](native_views) معيارية وليست عناصر أساسية مدمجة، صرّح عنها ضمن `native_views` في `aether_app_config.json` وراجع حِزمها المصدرية (`native_views/lottie/` و`native_views/three-live/`) للاطّلاع على مخططات الخصائص الكاملة، وعناصر التحكم في التشغيل، وتفاصيل إعدادات المنصات.
