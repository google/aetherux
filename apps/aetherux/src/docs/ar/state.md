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
title: "الحالة والتخزين والنماذج"
sidebar_title: "الحالة والتخزين والنماذج"
description: "نطاقات الحالة الخمسة (props وstate وsession وstorage وsys)، وخطافات الحالة والكيانات عبر الصيغ، والتراجع التفاؤلي، وتحديثات state_delta التفاضلية من الخادم."
layout: "default"
---

يقيّم Aether الارتباطات التفاعلية محلياً بلغة Rust باستخدام أشجار الصياغة
المجردة (ASTs) للغة التعبيرات المشتركة (CEL) وأوامر الحالة التصريحية—فلا
حاجة إلى آلة JavaScript افتراضية (VM) لإدارة الحالة القياسية أو التعبيرات
المشتقة أو التحديثات التفاؤلية للكيانات.

## نطاقات الحالة الخمسة

| النطاق | دورة الحياة ومخزن الإسناد | قواعد الوصول والثقة |
| :--- | :--- | :--- |
| **`props`** | خصائص للقراءة فقط من المكون الأب أو بيانات الخادم وقت الطلب (`props.user`). | متاح عبر شجرة المكونات بالكامل. |
| **`state`** | حالة محلية قابلة للتغيير خاصة بالشاشة (`state.<key>`)؛ يُعاد تعيينها عند إلغاء تركيب المسار. | تقتصر المسارات غير الموثوقة على مفاتيح `sandbox.*`. |
| **`session`** | حالة العملية في الذاكرة (`session.<key>`، و`sessionStorage` على الويب) يُحتفظ بها عبر التنقلات بين المسارات. | للمسارات الموثوقة فقط. |
| **`storage`** | تخزين دائم على الجهاز (`storage.<key>`، وSQLite على الجوّال، و`localStorage` على الويب). | للمسارات الموثوقة فقط. |
| **`sys`** | إشارات للقراءة فقط للجهاز ومنفذ العرض (`sys.theme`، `sys.screenWidth`، `sys.locale`). | قابل للقراءة في جميع المسارات. |

ازرع بيانات وضع عدم الاتصال أو المعاينة بوضع ملف جانبي باسم
`<route>.mock.json` بجوار ملف المسار، أو استورد ملف `.json` ثابتاً
(`import data from "./d.json"` يزرع `state.data` وقت التصريف؛ ويؤدي ملف
JSON المفقود أو المشوه إلى فشل البناء بالرمز `AE1063`).

## العناصر الأساسية للحالة والموارد عبر الصيغ

| الغرض | Compose (`.kt`) | SwiftUI (`.swift`) | JSX (`.tsx`) | Flutter (`.dart`) |
| :--- | :--- | :--- | :--- | :--- |
| **حالة الشاشة** | `remember { mutableStateOf(...) }` | `@State` | `useState(init)` | حقول `State<T>` + `setState` |
| **حالة الجلسة** | `rememberSessionState(key, init)` | `@SceneStorage(key)` | `useSession(init)` / `useSession(key, init)` | `@SessionState` |
| **التخزين الدائم** | `rememberStorageState(key, init)` | `@AppStorage(key)` | `useStorage(init)` / `useStorage(key, init)` | `@PersistentState` |
| **استعلام HTTP مخزّن مؤقتاً** | `rememberQuery(id, url)` | `@AetherQuery(id, url:)` | `useQuery(id, url, opts?)` | `@QueryResource` |
| **كيان مُطبَّع** | `rememberEntity(type, id)` | `@AetherEntity(type, id:)` | `useEntity(type, id)` | `@EntityResource` |
| **مجموعة كيانات** | `rememberEntitySet(id, opts)` | `@AetherEntitySet(id, ...)` | `useEntitySet(id, opts)` | `@EntitySetResource` |
| **النماذج والسياق** | `serverAction(...)`، معاملات معجمية | `Aether.dispatchAction(...)` | `useActionState`, `useOptimistic`, `useContext` | `http.post` + `setState` |

قيود المصرّف على تصريحات الحالة:

*   **المُهيئات الحرفية (`AE1059`، `AE1069`)**: يجب أن تكون القيم الابتدائية
    للحالة قيماً حرفية ثابتة وقت التصريف (`AE1059`). تبدأ السلسلة النصية التي
    تشبه JSON، مثل `useState('{"kind": "plan2d"}')` في محرر الشيفرة، سلسلة نصية
    على كل العملاء؛ مرّر مصفوفة فعلية أو كائناً حرفياً (`useState([1, 2])`)
    عندما تقصد مجموعة. يرفض `AE1069` نص JSON فقط حيث يعيد العميل قراءة القيمة من
    نص غير مُنمّط: القيم الابتدائية لـ `useStorage`، والقيم الافتراضية للتجارب،
    وحالة مكوّن يُعرض تحت شرط.
*   **عدم تعريف حالة محلية داخل صفوف التكرار (`AE1090`)**: تُدمج المكونات
    المعروضة داخل `.map(...)` أو `renderItem` في قالب تكرار مشترك واحد
    (`Each`). يؤدي التصريح عن `useState` داخل مكون فرعي متكرر إلى مشاركة
    خانة حالة واحدة عبر كل صف (`AE1090`)؛ خزِّن الحالة الخاصة بكل عنصر في
    سجل القائمة نفسه، أو في خريطة مفهرسة بمعرّف العنصر، أو عبر
    `useEntity`.
*   **نطاق الحالة في الخطافات المخصصة والمكونات (`AE1111`، `AE1112`)**:
    يدمج Aether الخطافات المخصصة (`use*`) والمكونات الفرعية بشكل ثابت وقت
    التصريف. يُخصَّص `useState` داخل خطاف مخصص أو مكون فرعي لكل موضع استدعاء
    (`<Name>_N__<var>`) لعزل النسخ عن بعضها؛ استخدم القيمة ودالة التحديث
    المُعادَتين من الخطاف بدلاً من `Aether.read("var")` / `Aether.write("var", ...)`
    (`AE1112`). أما `useStorage` و`useSession` فتظلان عالميتين دائماً
    (`storage.<key>`، `session.<key>`) دون بادئة نسخة، وتدعمان مفتاحاً صريحاً
    مسطحاً (`useStorage("density", "cozy")`, يتحقق منه `AE1111`). كما تُرفع
    دوال JS داخل الخطافات المخصصة مرة واحدة لكل نسخة خطاف في وحدة السكربت
    بدلاً من تكرارها في كل موضع استدعاء.
*   **تعليمات المستوى الأعلى (`AE1113`، `AE1114`)**: تُنفَّذ التعليمات في أعلى
    المسار أو في وحدة يستوردها (`Object.assign(registry, {...})` أو `init()` أو
    حلقة) مرة واحدة عند تحميل سكربتات الشاشة، بالترتيب الذي يقيّم به JavaScript
    الوحدات. إذا رمت تعليمة خطأً يُبلَّغ عنه في وحدة التحكم وتستمر الشاشة في
    العمل. أما التعليمة التي تحتاج شيئاً بلا قيمة وقت التشغيل (JSX أو مكوناً أو
    استيراد حزمة أو `import.meta` أو `await` في المستوى الأعلى) فتُستبعد مع
    `AE1113`. ويحذّر `AE1114` عندما يخفي خطاف استيراداً بالاسم نفسه لا يستخدمه
    شيء آخر.
*   **الارتباطات ذات الأنواع المحددة (`AE1042`-`AE1044`، `AE1058`)**: يجب
    أن ترتبط قوائم الاختيار المتعدد بحالة من نوع مصفوفة بدلاً من السلاسل
    النصية المفردة (`AE1042`، `AE1043`). تُصدر تعبيرات الربط أو مرشحات
    القوائم غير المدعومة الرمز `AE1058` أو `AE1044`.

## الكيانات المُطبَّعة والتراجع التفاؤلي

يتطلب كل من `useQuery` و`useEntitySet` تحديد `fetchUrl` صريح (`AE1083`)،
كما يتطلب `useEntitySet` سلسلة `entityType` نصية خالية من الرمز `:`
(`AE1082`). ونظراً لأن كل مسار يتشارك مُدخل ذاكرة تخزين مؤقت واحداً على
مستوى التطبيق لكل معرّف مورد `id`، فإن تصريح مسارين عن المعرّف `id` نفسه
بخيارات تخزين مؤقت أو جلب مختلفة يؤدي إلى فشل البناء (`AE1089`).

اربط `rollbackId` في `updateEntity` (أو `removeEntity`) مع الخيار
`rollbackOnError: true` في `Aether.serverAction` (`serverAction` في
Compose، و`Aether.dispatchAction` في SwiftUI) للتراجع تلقائياً عن
التعديلات الفاشلة:

```tsx
export default function PostCard({ postId }: { postId: string }) {
  const [post, updatePost] = useEntity("post", postId);

  const handleLike = () => {
    updatePost(
      (prev) => ({ likes: (prev?.likes || 0) + 1 }),
      { rollbackId: "rb_like" }
    );
    Aether.serverAction(
      "/api/posts/like",
      { id: postId },
      { rollbackOnError: true, rollbackId: "rb_like" }
    );
  };

  return <Button onClick={handleLike}>Likes: {post?.likes || 0}</Button>;
}
```

إذا وصلت عملية إعادة جلب في الخلفية أو تحديث تفاضلي من الخادم أثناء وجود
تعديل تفاؤلي قيد الإرسال، يعيد Aether إرساء حقول الخادم المحدّثة أسفل
القيم التفاؤلية المعلّقة بحيث يستعيد أي تراجع لاحق أحدث لقطة من الخادم.

## استجابات `state_delta` التزايدية

يمكن لنقاط نهاية الإجراءات (عبر `POST` بصيغة JSON أو إجراء `SubmitAction`
في gRPC) ترقيع الحالة والكيانات المُطبَّعة في موضعها دون إعادة إرسال شجرة
التخطيط، مما يحافظ على موضع التمرير وتركيز الإدخال والحركات النشطة:

```json
{
  "state_delta": [
    { "op": "replace", "path": "/likes", "value": 43 },
    { "op": "add", "path": "/comments", "value": { "id": "c1", "text": "Nice!" } }
  ],
  "result": { "status": "ok" },
  "entities": {
    "comment:c1": { "id": "c1", "text": "Nice!" }
  }
}
```

| عملية الترقيع `op` | الهدف | سلوك العميل |
| :--- | :--- | :--- |
| **`replace`** | مفتاح مفرد أو خريطة أو قائمة | يحدّث المفتاح ويعيد تقييم الارتباطات المعتمدة عليه فقط. |
| **`add`** | مفتاح قائمة | يُلحق العناصر (وينشئ القائمة إن لم تكن مضبوطة) ويركّب صفوف التكرار الجديدة فقط. |
| **`remove`** (مع `value`) | مفتاح قائمة | يزيل العناصر المتساوية بعمق مع `value` مع الإبقاء على نسخ الصفوف المتبقية. |
| **`remove`** (دون `value`) | أي مفتاح حالة | يحذف المفتاح من مخزن الحالة. |

## مفاتيح بيئة `sys` المدمجة

| المفتاح | النوع | الوصف |
| :--- | :--- | :--- |
| `sys.platform` | `"android" \| "ios" \| "web" \| "flutter"` | معرّف المنصة المضيفة. |
| `sys.screenWidth`, `sys.screenHeight` | `number` | أبعاد منفذ العرض بالبكسل المستقل عن الكثافة (`dp` أو `px` في CSS). |
| `sys.theme` | `"light" \| "dark"` | نظام الألوان النشط للنظام أو التطبيق. |
| `sys.contrast` | `"normal" \| "more"` | تفضيل إمكانية الوصول النشط للتباين العالي. |
| `sys.locale`, `sys.deviceLocale` | `string` | لغة التطبيق المتفاوض عليها (للرسائل) واللغة الإقليمية للجهاز (لتنسيق الأرقام والتواريخ). |
| `sys.dir` | `"ltr" \| "rtl"` | اتجاه التخطيط النشط. |
| `sys.network` | `"wifi" \| "cellular" \| "offline"` | حالة اتصال الجهاز (يتتبع `sys.offline.pending` و`sys.offline.rejected` التعديلات المجدولة دون اتصال). |
| `sys.experiments` | `Record<string, unknown>` | رايات التجارب النشطة وتعيينات المتغيرات. راجع [تشغيل التجارب](experimentation). |

## الخطوات التالية

*   اضبط انتقالات المسارات والتخزين المؤقت باستراتيجية SWR وطوابير عدم
    الاتصال في [المسارات والتخزين المؤقت والجلب المسبق](navigation).
*   شارك الحالة بين تطبيق مضيف أصلي ومكون `AetherHost` في
    [تضمين واجهة مستخدم مولّدة بالذكاء الاصطناعي](quickstart).
*   عالِج إجراءات الخادم في الواجهة الخلفية عبر [إعداد الخادم](server).
