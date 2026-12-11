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
title: "المكونات والتخطيط"
sidebar_title: "المكونات والتخطيط"
description: "تعيين المكونات عبر الصيغ المختلفة، والعناصر الأساسية الخاصة بإطار Aether (مثل LazyView وSuspense وIcon وuseTool وMcpApp)، والإيماءات، والوسائط، وقواعد الرسومات ثنائية الأبعاد."
layout: "default"
---

تتبع حاويات التخطيط القياسية والطباعة والأزرار ومدخلات النماذج ومربعات
الحوار صياغة Jetpack Compose وSwiftUI وJSX وFlutter المعتادة (استكشف
أمثلة قابلة للتشغيل في الدروس التفاعلية المباشرة لصيغ
[Compose](/compose/00_overview_hub) و[SwiftUI](/swiftui/00_overview_hub)
و[JSX](/jsx/00_overview_hub) و[Flutter](/flutter/00_overview_hub)). يغطي
هذا المرجع فقط التعيينات المقابلة عبر الصيغ، والعناصر الأساسية الخاصة
بإطار Aether، وفروق السلوك بين المنصات.

## خريطة العناصر الأساسية عبر الصيغ وقواعد التخطيط

| الفئة | Compose (`.kt`) | SwiftUI (`.swift`) | JSX (`.tsx`) | Flutter (`.dart`) |
| :--- | :--- | :--- | :--- | :--- |
| **المكدسات والطبقات المتراكبة** | `Column`, `Row`, `Box`, `LazyColumn` | `VStack`, `HStack`, `ZStack`, `ScrollView` | `<VStack>`, `<HStack>`, `<Box>`, `<ScrollView>` | `Column`, `Row`, `Stack`, `ListView` |
| **النصوص والمقاطع المنسّقة** | `Text`, `buildAnnotatedString` | `Text`، مقاطع `Text` متسلسلة | `<Text>`, `<h1>`-`<h6>`, `<p>`, `<strong>`, `<Link>` | `Text`, `Text.rich(TextSpan(...))` |
| **عناصر التحكم والمدخلات** | `Button`, `OutlinedTextField`, `Switch`, `Checkbox`, `Slider`, `FilterChip`, `SegmentedButton` | `Button`, `TextField`, `Toggle`, `Slider`, `Picker` (`.segmented`), `DatePicker` | `<Button>`, `<Input>`, `<Switch>`, `<Checkbox>`, `<Slider>`, `<Chip>`, `<SegmentedControl>`, `<Picker>`, `<DatePicker>` | `ElevatedButton`, `TextField`, `Switch`, `Checkbox`, `Slider`, `FilterChip`, `SegmentedButton` |
| **مؤشرات التقدم والأقسام القابلة للطي** | `LinearProgressIndicator`, `CircularProgressIndicator` | `ProgressView`, `Gauge`, `DisclosureGroup` | `<ProgressBar>`, `<ActivityIndicator>`, `<Gauge>`, `<details>` | `LinearProgressIndicator`, `CircularProgressIndicator`, `ExpansionTile` |
| **مربعات الحوار واللوحات السفلية والتنبيهات** | `AlertDialog`, `ModalBottomSheet`, `ModalNavigationDrawer` | `.alert`, `.sheet`, `NavigationSplitView` | `<Dialog>`, `<Modal>`, `<Drawer>`, `Aether.alert(...)` | `AlertDialog`, `showModalBottomSheet`, `Drawer` |
| **الجداول** | `Table`, `TableRow`, `TableCell` (`Modifier.colSpan`, `tableScope`) | `Grid`, `GridRow` | `<table>`, `<thead>`, `<tbody>`, `<tr>`, `<th>`, `<td>` | `DataTable`, `Table`, `TableRow` |

فروق التخطيط الرئيسية عبر المنصات:

*   **محاذاة `Box` (`AE1080`)**: يُصرَّف العنصر `Box` إلى شبكة تراكب
    أحادية الخلية. حاذِ العناصر الفرعية باستخدام `justifyItems`
    و`alignItems` (أو `contentAlignment` في Compose)، وليس باستخدام
    `justifyContent` أو `alignContent`.
*   **صفوف التمرير ثابتة الارتفاع (`AE1081`)**: تضبط الخاصية `itemHeight`
    في `ScrollView` حجماً ثابتاً للصف على طول محور التمرير، ما لم يتجاوز
    عنصر فرعي مباشر ارتفاعه الخاص (أو عرضه في القوائم الأفقية).
*   **النصوص الفرعية ومفاتيح القوائم (`AE1012`، `AE1037`)**: مرِّر النص
    كعنصر فرعي (`<Text>Label</Text>`)، وليس كخاصية `text=` (`AE1012`).
    وفِّر مفتاح `key` مستقراً على العناصر المتكررة عبر `.map(...)`
    (`AE1037`).
*   **خيارات الرؤية الثابتة (`AE1088`)**: تُصرَّف سمات تتبع منفذ العرض
    (`visibleRatio`، `exitRatio`، `dwellMs`، `once`، `visibilityGroup`)
    إلى حقول إجراءات ثابتة بدلاً من ارتباطات وقت التشغيل.

## البث والأشجار الفرعية المؤجلة (`Suspense` و`LazyView`)

*   **`Suspense`**: يعرض شجرته الفرعية الاحتياطية `fallback`
    (`Fallback {}` في Compose، و`fallback:` في SwiftUI وJSX) أثناء تحميل
    الاستعلامات غير المتزامنة المتداخلة، أو مسارات `<LazyView>`، أو
    إطارات `<McpApp>`.
*   **`LazyView`**: يجلب مساراً آخر ويركّبه (`src` أو `lazyTargetUrl`)
    بمجرد اقترابه بمقدار منفذ عرض واحد من الشاشة (`loading="lazy"`
    افتراضياً) أو فوراً عند التركيب (`loading="eager"`). احجز مساحة عنصر
    نائب باستخدام `minHeight` لتجنب إزاحات التخطيط.
*   **أهداف `LazyView` التفاعلية**: تقبل السمة `src` تعبيراً تفاعلياً
    (مثل ``src={`/flights/${tab}`}``). عند تغيّر عنوان URL، يلغي Aether
    أي عملية تحميل جارية، ويُبقي الشجرة الفرعية السابقة مرئية حتى يجهز
    المسار الجديد، ثم يفكك نطاقات دورة حياة الشجرة الفرعية القديمة،
    ويفعّل أقرب حدود أخطاء `<ErrorBoundary>` عند الفشل. تقتصر الأهداف على
    المسارات من نفس المصدر (same-origin) والعناوين المتوافقة مع
    `SECURITY_SAFE_URL`.
*   **`SubtreeTemplate`**: يصرّح عن شجرة فرعية قابلة لإعادة الاستخدام
    بمعرّف `templateId` يتم إنشاء نسخ منها عبر الصفوف المتكررة دون تكرار
    عقد النقل على الشبكة.

## الأيقونات ورموز Material Symbols وملفات SVG المخصصة {#icons-material-symbols-and-custom-svgs}

يحسم Aether الأيقونات بشكل ثابت في وقت التصريف بحيث لا تشحن حزم الجوّال
سوى الرموز الرسومية المُشار إليها:

*   **أيقونات الكتالوج (`150` اسماً دلالياً)**: تُعرض الأسماء مثل `home`
    و`search` و`favorite` و`settings` كرموز SF Symbols أصلية على iOS،
    وكرموز Material Symbols على Android والويب وFlutter. تُصدر الأسماء
    غير المعروفة الخالية من البادئة تحذيراً بالرمز `AE1093`.
*   **رموز Material Symbols (`~2,500+` رمز رسومي)**: أشِر إلى أي رمز
    باستخدام `material:<name>` في JSX
    (`<Icon name="material:rocket_launch" size={20}/>`) وفي SwiftUI
    (`Image(systemName: "material:rocket_launch")`)، أو
    `Icons.Default.<Name>` في Compose، أو `Symbols.<name>` في Flutter.
    تفشل الأخطاء الإملائية مع اقتراحات مبنية على مسافة التحرير (`AE1102`).
*   **ملفات SVG المخصصة للعلامة التجارية**: سجِّل ملفات SVG ضمن
    `icons.custom.entries` في `aether_app_config.json` وأشِر إليها
    بالمفتاح (`<Icon name="brand"/>`).
*   **قواعد الأيقونات الثابتة**: يُحدَّد نمط الزوايا على مستوى التطبيق
    بالكامل عبر الرمز التصميمي `icon-style.family` بدلاً من استخدام
    `Icons.Rounded.*` لكل أيقونة (`AE1094`). يجب أن تكون قيمة `fill`
    (`"outline"` أو `"filled"`) قيمة حرفية ثابتة (`AE1092`)، وتنتمي أصول
    الصور النقطية (bitmap) إلى `<Image>` (`AE1095`، `AE1096`)، كما تُصدر
    سلاسل الأيقونات النصية غير المقيّدة في وقت التشغيل تحذيراً بالرمز
    `AE1103` ما لم تُدرج في القائمة المسموح بها ضمن
    `icons.material.include`.

## الإيماءات وتقييد المعدل والإجراءات المؤجلة

*   **المشغّلات المدعومة**: `onClick` (`onPress`، `onTap`)، `onLongPress`،
    `onDoubleTap`، `onAppear`، `onDisappear`، `onDragStart`،
    `onDragMove`، `onDragEnd`، والسحب والإفلات التصريحي (`draggable`،
    `dragData`، `onDrop`). تفشل معالجات الأحداث النصية (`AE1011`)، وتُصدر
    معالجات تحويم المؤشر الخاصة بسطح المكتب تحذيراً على الجوّال
    (`AE1014`)، كما يُصدر وجود عدة معالجات `onDragEnd` غير مدمجة على عقدة
    واحدة تحذيراً بالرمز `AE2114`.
*   **فيزياء السحب والقرص والتدوير**: يقبل السحب المرتبط بالحالة
    (`onDrag={(dx) => setX(dx)}`) الخاصية `dragBounds={{ minX: -600, maxX: 0 }}`
    (بعد تجاوز الحد تتمدد القيمة كشريط مطاطي على منصات Apple وتتوقف عند الحد
    على غيرها، أو حدّد `behavior: 'clamp' | 'rubberBand'`)، و
    `snapPointsX={[0, -300, -600]}` / `snapPointsY` (أو نسبًا مئوية من حجم
    العقدة نفسها، يُقاس عند بدء السحب: `snapPointsX={['0%', '-50%', '-100%']}`)،
    و`snapIndexKey="page"`، و
    `releaseSpring="spring(snappy)"`. عند الإفلات تنزلق القيمة بتباطؤ المنصة
    نفسها ثم تعود بنابض إلى أقرب نقطة التقاط، ويصل `$event.snapIndex` إلى
    `onDragEnd`. يربط `onPinch={(s) => setScale(s)}` (مع `minScale` /
    `maxScale`) و`onRotate={(deg) => setAngle(deg)}` إيماءات الإصبعين. تحوّل
    Compose كلاً من `detectTransformGestures` و`transformable` و
    `Modifier.dragBounds` / `snapPoints` / `releaseSpring`، وتحوّل SwiftUI كلاً
    من `MagnifyGesture` و`RotateGesture` و`.dragBounds` / `.snapPoints` /
    `.releaseSpring`، وتحوّل Flutter كلاً من `GestureDetector(onScaleUpdate:)`
    و`DragPhysics`. القيم غير الصالحة تُنتج `AE1067`.
*   **حدود القرص والتدوير**: بعد `minScale` / `maxScale` أو
    `minRotation` / `maxRotation` تتمدد القيمة بمقاومة ثم ترتد عند رفع
    الأصابع، كما تفعل عارضات الصور في المنصتين (`transformBehavior="clamp"`
    يتوقف عند الحد). عند رفع آخر إصبع يعمل `onPinchEnd` ثم `onRotateEnd` مرة
    واحدة لكل منهما مع `$event.scale` و`rotation` و`focalX` و`focalY` (مركز
    نقاط اللمس). ويتحول
    `anchoredDraggable` في Compose إلى نقاط التقاط ومفتاح فهرس.
*   **الحالة المرتبطة بالتمرير**: تقرأ `const y = useScrollOffset('feed')`
    (أو `useScrollProgress` من 0 إلى 1) إزاحة عرض التمرير ذي
    `id="feed"`، وتُكتب مرة واحدة في كل إطار أثناء التمرير وتُقيَّد بمدى
    التمرير. استخدمها لخصائص الرسم فقط، مثل ترويسة تتلاشى أو تنكمش
    (`style={{ opacity: 1 - y / 200 }}`)؛ أما الحجم أو الموضع أو النص أو
    الفئة أو العلامة المرتبطة التي تقرؤها فتُنتج `AE1106`. في اتجاه RTL يُبلغ
    التمرير الأفقي عن إزاحته المنطقية (0 عند الحافة اليمنى). تحوّل Compose `rememberScrollState()` مع
    `Modifier.verticalScroll(state)` (اقرأ `state.value`)، وتحوّل SwiftUI
    `.onScrollGeometryChange(for:of:action:)`، وتحوّل Flutter مستمع
    `ScrollController` الذي ينسخ `controller.offset` إلى الحالة.
*   **الترويسة القابلة للطي**: يرسم `<CollapsingHeader variant="large" leading>`
    حول `<AppBar>` (أيقونة تنقل ابتدائية اختيارية عند تفعيل `leading`، ثم
    العنوان فالإجراءات) و`<ScrollView>` شريط التطبيق القابل للطي الخاص بكل
    منصة: الشريط العلوي الكبير أو المتوسط أو الصغير من Material 3 على Android
    وFlutter والويب، وشريط `.navigationTitle` + `.toolbar` الأصلي في iOS (أو
    مقاييس العنوان الكبير خارج `NavigationStack`) على منصات Apple. قيمة
    `behavior` هي `exitUntilCollapsed` (الافتراضية؛ ينكمش إلى صف شريط الأدوات)
    أو `enterAlways` (يعود مع أي تمرير عكسي) أو `pinned`؛ ويمنع `snap={false}`
    استقراره عند الطرف الأقرب. وتعمل `useCollapsedFraction('id')` في الاتجاهين:
    تقرأ مقدار الطي (من 0 إلى 1) لتأثيرات الرسم، وتؤدي كتابة `0` أو `1` إلى
    توسيع الترويسة أو طيّها بحركة المنصة الأصلية. تحوّل Compose شريط
    `LargeTopAppBar` (`navigationIcon` و`title` و`actions`) مع سلوك تمرير من
    `TopAppBarDefaults`، وتحوّل SwiftUI عنوان `.navigationTitle` كبيرًا فوق
    `ScrollView`، وتحوّل Flutter `SliverAppBar.large` داخل `CustomScrollView`.
*   **انتقالات التمرير**: يؤدي `scrollTransition={{ opacity: 0.3, scale: 0.75 }}`
    على عنصر داخل `<ScrollView>` إلى إخفائه تدريجيًا وتصغيره أثناء خروجه
    من منطقة العرض من أي من الحافتين، متتبعًا التمرير؛ ويحدد
    `{{ leading: {...}, trailing: {...} }}` كل حافة (وأيضًا `offsetX`
    و`offsetY` بوحدة dp و`rotation` بالدرجات). مع تقليل الحركة تتغير
    الشفافية فقط. تحوّل SwiftUI `.scrollTransition { content, phase in ... }`
    إلى هذا الشكل؛ وعلى الويب يعمل كرسوم متحركة CSS بخط زمني للعرض حين
    يدعمها المتصفح. وعلى الويب أيضًا، تعمل الشفافية والتحويل اللذان
    يقرآن قيمة واحدة مرتبطة بالتمرير كرسوم متحركة CSS يقودها التمرير،
    خارج الخيط الرئيسي، حيثما كانت مدعومة.
*   **مواضع توقف الورقة السفلية**: يتوقف
    `<BottomSheet open={open} detents={[0.25, 0.5, 1]} detentKey="sheetDetent"
    backgroundInteractionUpTo={0}>` (أو `<Dialog presentation="bottomSheet">`)
    عند نسب مئوية في `(0, 1]` أو ارتفاعات `"300dp"` أو `"fit"` (`fit_content`).
    الحقل `detentKey` ثنائي الاتجاه (فهرس الموضع النشط بدءًا من 0)؛ ويتبع
    `dragIndicator` افتراضي المنصة (iOS عند موضعين فأكثر، وMaterial دائمًا)؛
    ويسمح `backgroundInteractionUpTo` بالتفاعل مع الخلفية حتى الفهرس المحدد.
    وتحوّل SwiftUI كلًا من `.presentationDetents([...])` و
    `.presentationDragIndicator(...)` مباشرة إلى هذه الحقول.
*   **شريط تمرير النطاق بمقبضين**: يعرض
    `<Slider inputStateKey="minPrice" rangeEndKey="maxPrice" min={0} max={100}
    step={5} minDistance={10} />` مقبضين على مسار واحد (`RangeSlider` من
    Material 3 على Android، وعنصر مخصص بمقبضين مع إمكانية وصول قابلة للتعديل
    لكل مقبض على iOS، و`RangeSlider` على Flutter، وزوج من `<input type="range">`
    على الويب)، مع إعادة استخدام إعدادات `min` و`max` و`step` والعلامات والاهتزاز.
*   **تقييد المعدل والتأخيرات**: قيِّد معدل الأحداث عالية التردد أو اربط
    الانتقالات المؤقتة بشكل أصلي دون حظر خيط واجهة المستخدم عبر
    `Aether.debounce(ms, fn)` و`Aether.throttle(ms, fn)`
    و`Aether.delayed(ms, fn)` (أو `debounce(fn, ms)` و`throttle(fn, ms)`
    و`delayed(ms) { ... }` في Compose):

<!-- snippet: expr
const [query, setQuery] = useState("");
-->

```jsx
<Input
  placeholder="Search..."
  onChange={Aether.debounce(300, (e) => setQuery(e.target.value))}
/>
```

## الصور والفيديو والصوت

*   **`<Image>` و`<picture>`**: يدعمان `src` و`srcSet` و`alt` و`loading`
    (`"lazy"` أو `"eager"`) و`fetchPriority` و`autoMirror` (`mirrorInRtl`)
    لعكس الأيقونات الاتجاهية تلقائياً في اللغات التي تُكتب من اليمين إلى
    اليسار (RTL). على الجوّال، يتخطى `<picture>` تلقائياً تنسيقات
    `<source>` غير المدعومة في مفكك ترميز نظام التشغيل (مثل AVIF أو
    JPEG XL)؛ ويجب أن تكون سمات `<source>` سلاسل نصية ثابتة (`AE1085`).
*   **`<Video>` و`<Audio>`**: يعرضان عناصر تحكم التشغيل الأصلية للنظام
    (`VideoView` و`MediaPlayer` على Android، و`AVPlayer` على iOS،
    و`<video>` و`<audio>` على الويب، و`VideoPlayer` في Flutter) مع دعم
    `poster` و`playsInline` و`preload` و`recycler` (إعادة تدوير مفككات
    الترميز العتادية في خلاصات التمرير).
*   **البث التكيفي وسياسة الوسائط (`AE1097`، `AE2115`، `AE2116`)**: يدعم
    المكون الأساسي `<Video>` تنسيقي MP4 وWebM التدريجيين؛ بينما يتطلب كل
    من HLS (`.m3u8`) وDASH (`.mpd`) ومسارات الترجمة `<track>` حزمة العرض
    الأصلي للوسائط (`AE2115`). يجب أن تكون القيم الحرفية للكائنات
    `background` و`pip` و`remotePlayback` و`mediaSession` ثابتة
    (`AE1097`) ومفعّلة ضمن قسم `media` في `aether_app_config.json`
    (`AE2116`).

## الانتقالات والنوابض

تتحرّك تغييرات الخصائص وعمليات الظهور والاختفاء بشكل أصلي على كل المنصات.
وتُترجَم الصيغة المعتادة في كل لهجة إلى مسارات الانتقال نفسها:

*   **التغييرات**: `style={{ transition: 'opacity 200ms ease-out, transform spring' }}`
    في JSX، أو مُعدِّل يقرأ `animateFloatAsState(..., animationSpec = ...)`
    في Compose، أو `.animation(_:value:)` في SwiftUI، أو `AnimatedOpacity`
    و`AnimatedScale` و`AnimatedRotation` و`AnimatedSlide` و`AnimatedSize`
    و`AnimatedContainer` (`duration:` و`curve:`) في Flutter. تتحرّك الشفافية
    والتحويل ولون الخلفية ولون النص (`color`) والعرض والارتفاع لكل خاصية على
    حدة، وتستخدم الخصائص الأخرى مدة العقدة. وفي SwiftUI، تحرّك
    `withAnimation(.snappy) { expanded.toggle() }` العروضَ في `View` نفسه التي
    يقرأ فيها `.opacity` أو `.scaleEffect` أو `.rotationEffect` أو `.offset` أو
    `.background` أو `.foregroundColor` القيمةَ `expanded` (مباشرةً أو عبر خاصية
    محسوبة).
*   **الظهور والاختفاء**: `enterFrom={{ opacity: 0, transform: 'translateY(16px)' }}`
    و`exitTo={{ opacity: 0 }}` على عنصر JSX يُعرَض بشرط، أو
    `AnimatedVisibility(enter = fadeIn() + slideInVertically(), exit = fadeOut())`
    في Compose، أو `.transition(.opacity)` (و`.scale` و`.offset`
    و`.move(edge:)` و`.slide` و`.asymmetric(...)`) في SwiftUI، أو
    `AnimatedSwitcher` في Flutter. ويُشغَّل الظهور أيضًا عند أول عرض للشاشة.
    والإزاحة بنسبة مئوية (`translateY(100%)`، و`slideInVertically { it }` في
    Compose، و`.move(edge:)` في SwiftUI) تُزيح العقدة بتلك النسبة من حجمها.
*   **النوابض**: `spring` هو النابض الافتراضي للمنصة (Material 3 على Android،
    ونابض SwiftUI على iOS، ونظام تشغيل الزائر على الويب). استخدم
    `spring(snappy)` أو `spring(bouncy)` أو `spring(gentle)` أو
    `spring(<الصلابة>, <التخميد>)` في CSS، و`spring()`
    و`spring(dampingRatio, stiffness)` و`MaterialTheme.motionScheme.*Spec()`
    في Compose، و`.smooth` و`.snappy` و`.bouncy`
    و`.spring(response:dampingFraction:)` و`.interpolatingSpring(...)` في
    SwiftUI. وتُترجَم منحنيات التسارع (`tween(easing = FastOutSlowInEasing)`
    و`.easeInOut(duration:)` و`Curves.fastOutSlowIn`) إلى منحنيات cubic-bezier
    دقيقة.
*   **التشخيصات**: قيمة `transition` أو `enterFrom` لا يمكن لأي مسار حملها تُنتج
    `AE1067`. ومواصفة الحركة أو الانتقال أو المنحنى الذي لا مكافئ تصريحيًا له
    (`keyframes` و`.repeatForever()` و`Curve` مخصّص) تُنتج تحذيرًا `AE2002`،
    وتقفز القيمة إلى هدفها.

## رسومات SVG ولوحة الرسم ثنائية الأبعاد (2D Canvas) {#svg-and-2d-canvas}

*   **العنصر التصريحي `<svg>`**: يدعم الأشكال المتجهة بالإضافة إلى
    `<animate>` و`<animateTransform>` (تُكتب كـ `<svg>` في JSX، أو
    `Canvas` مع `rememberInfiniteTransition` في Compose، أو
    `TimelineView(.animation)` مع `Canvas` في SwiftUI، أو `CustomPaint`
    مع `AnimationController` في Flutter). يعمل دون برمجة نصية على العميل:
    تشغّل المتصفحات تحريك SMIL الأصلي (مع إيقافه مؤقتاً خارج الشاشة وعند
    تفعيل `prefers-reduced-motion`)، بينما تعيد بيئات تشغيل الجوّال عرض
    قائمة عرض ثنائية مصرَّفة بصيغة `AE2D`. تُرفض المشغّلات المبنية على
    الأحداث مثل `begin="click"` (`AE1066`)؛ ويبلغ الحد الأقصى لكل عنصر
    SVG نحو 256 حركة و32 مستوى من عمق المجموعات.
*   **العنصر الإجرائي `<canvas>`**: يرسم إطارات ثنائية الأبعاد بالوضع
    الفوري عبر `onDraw` في JSX
    (`<canvas width={300} height={120} onDraw={...} />`)، أو
    `Canvas(animate = true)` في Compose، أو `ScriptCanvas(onDraw:)` في
    SwiftUI، أو `CustomPaint` المتحرك في Flutter. اضبط `animate`
    و`targetFps` (`30` أو `60` أو `120`) و`watch` للتحكم في عمليات إعادة
    الرسم.

## أدوات الوكلاء (`useTool`) ومكون `<McpApp>`

*   **`useTool(name, options)`**: يتيح إجراءات الشاشة أو النماذج للوكلاء
    عبر الويب (WebMCP `document.modelContext`)، وAndroid (`AgentTools`،
    بالإضافة إلى ميزة AppFunctions في Android 16 عندما يضبط
    `"agent_tools"` الخيار `"android_app_functions": true`)، وiOS
    (`Intents.shared` وملفات App Intents المولّدة)، وFlutter
    (`AgentToolBridge`):

```tsx
export default function Cart() {
  const [coupon, setCoupon] = useState("");
  useTool("apply_coupon", {
    description: "Apply a promo code to the active cart",
    parameters: {
      code: { type: "string", description: "Promo code", required: true },
    },
    execute: (args) => {
      setCoupon(args.code);
      return `Applied ${args.code}`;
    },
  });
  return <Text>{coupon}</Text>;
}
```

    أبقِ أسماء الأدوات والمعاملات في حدود 30 حرفاً أو أقل، والأوصاف في
    حدود 500 حرف أو أقل (`150` للمعاملات؛ يقوم `AE1098` بتجزئة أو اقتطاع
    البيانات الوصفية المتجاوزة للميزانية، ويرصد `AE1100` التصريحات غير
    الصالحة). تُرجع الأدوات ما يصل إلى `1,500` حرف (`256 KiB` كحد أقصى
    لحجم JSON المدخل). في المسارات غير الموثوقة، يجب على الأدوات ذات
    الخيار `consequential: true` الارتباط بنموذج `<form>` (`form: "<id>"`)
    دون تفعيل `autoSubmit` (`AE1099`) حتى يؤكد المستخدم عملية الإرسال.

*   **`<McpApp>`**: يضمّن مورد تطبيق MCP بالبادئة `ui://` (SEP-1865) داخل
    `<Suspense>` و`<ErrorBoundary>`، مع التفاوض على العرض الأصلي بصيغة
    `format: "aether"` لشاشاتك الخاصة المصدّرة عبر `export const mcpApp`،
    أو إطار ويب معزول بمصدر معتم (opaque-origin) لموارد HTML الخارجية.
    راجع [بث أسطح A2UI المباشرة](a2ui)
    و[التضمين في الويب](web#publish-a-screen-as-an-mcp-app).

## الخطوات التالية

*   ضمِّن ودجات المنصة المخصصة أو كود HTML المعزول في
    [العروض الأصلية](native_views).
*   اضبط نطاقات الحالة وذاكرات التخزين المؤقت للكيانات وتحديثات الخادم
    التفاضلية في [الحالة والتخزين والنماذج](state).
*   نسِّق المكونات باستخدام رموز تصميم W3C في [السمات والأنماط](theming).
