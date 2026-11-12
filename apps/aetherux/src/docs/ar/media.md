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
title: "الصور والفيديو والصوت"
layout: "default"
---

يوفّر Aether عناصر وسائط أساسية مدمجة — `<Image>`، و`<picture>`، و`<Video>`، و`<Audio>` — تُعرض باستخدام فاكّات الترميز وعناصر التحكم في التشغيل الأصلية للمنصة عبر Android (`AsyncImage`، و`VideoView`، و`MediaPlayer`)، وiOS (`AsyncImage`، و`AVPlayer`)، والويب (`<img>`، و`<picture>`، و`<video>`، و`<audio>`).

للاطّلاع على الرسومات المتجهة والرسم ثنائي الأبعاد بالوضع الفوري، راجع [رسومات SVG وCanvas](graphics). وللاطّلاع على مقتطفات HTML المعزولة وتضمينات الطرف الثالث، راجع [عناصر HTML المعزولة وعروض الويب](webviews).

## الصور

يعرض `<Image>` (أو `<img>`) الصور البعيدة أو المحلية مع حجز نسبة العرض إلى الارتفاع، والتحميل الكسول، ومتغيرات الكثافة، والعكس في تخطيطات الكتابة من اليمين إلى اليسار (RTL).

يوضّح الجدول التالي الخصائص المدعومة في `<Image>`:

```props
- name: src
  type: "string"
  required: true
  description: عنوان URL بعيد أو مسار أصل محلي.

- name: "srcSet / srcset"
  type: "string"
  description: سلسلة الصور المرشحة المتجاوبة (`"url 1x, url 2x"`).

- name: alt
  type: "string"
  description: وصف إمكانية الوصول لقارئات الشاشة.

- name: "autoMirror / mirrorInRtl"
  type: "boolean"
  default: "false"
  description: يعكس الأيقونات الاتجاهية أفقيًا في اللغات التي تُكتب من اليمين إلى اليسار (RTL).

- name: decoding
  type: '"async" | "sync" | "auto"'
  description: تلميح فك ترميز الصورة.

- name: "fetchPriority / fetchpriority"
  type: '"high" | "low" | "auto"'
  description: تلميح أولوية التنزيل عبر الشبكة.

- name: loading
  type: '"lazy" | "eager"'
  description: إستراتيجية تحميل الصورة.
```

يعرض المثال التالي بانر رئيسيًا بتحميل كسول ونسبة عرض إلى ارتفاع تبلغ 16:9:

\=== "Compose"

```kotlin
Image(
  src = "/images/hero_banner.png",
  alt = "Hero Banner",
  loading = "lazy",
  contentScale = ContentScale.Crop,
  modifier = Modifier.aspectRatio(16f / 9f).clip(RoundedCornerShape(8.dp)),
)
```

\=== "SwiftUI"

```swift
AsyncImage(url: "/images/hero_banner.png", alt: "Hero Banner")
  .aspectRatio(16.0 / 9.0)
  .cornerRadius(8)
```

=== "JSX"

```jsx
<Image
  src="/images/hero_banner.png"
  alt="Hero Banner"
  loading="lazy"
  style={{
    aspectRatio: "16/9",
    borderRadius: 8,
    objectFit: "cover",
  }}
/>
```

\=== "Flutter"

```dart
ClipRRect(
  borderRadius: BorderRadius.circular(8),
  child: AspectRatio(
    aspectRatio: 16 / 9,
    child: Image.network(
      '/images/hero_banner.png',
      semanticLabel: 'Hero Banner',
      fit: BoxFit.cover,
    ),
  ),
)
```

### عناصر `<picture>` المتجاوبة

يعرض العنصر `<picture>` الذي يحتوي على عناصر فرعية
`<source media srcSet sizes type>` في JSX (أو `Picture` / `Image.network`
المتجاوب في Compose وDart) عنصر `<picture>` أصليًا على الويب ويُترجم إلى ربط صورة
متجاوبة على Android وiOS وWindows وFlutter:

\=== "Compose"

```kotlin
Picture(
  sources = listOf(
    PictureSource(
      media = "(min-width: 768px)",
      srcSet = "/images/hero-desktop.webp 1x, /images/hero-desktop@2x.webp 2x",
      type = "image/webp",
    ),
  ),
  src = "/images/hero-mobile.png",
  alt = "Product showcase",
  modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)),
)
```

\=== "SwiftUI"

```swift
GeometryReader { geo in
  AsyncImage(
    url: geo.size.width >= 768
      ? "/images/hero-desktop.webp"
      : "/images/hero-mobile.png",
    alt: "Product showcase"
  )
  .frame(maxWidth: .infinity)
  .cornerRadius(12)
}
```

\=== "JSX"

```jsx
<picture>
  <source
    media="(min-width: 768px)"
    srcSet="/images/hero-desktop.webp 1x, /images/hero-desktop@2x.webp 2x"
    type="image/webp"
  />
  <img
    src="/images/hero-mobile.png"
    alt="Product showcase"
    style={{ width: "100%", borderRadius: 12 }}
  />
</picture>
```

\=== "Flutter"

```dart
ClipRRect(
  borderRadius: BorderRadius.circular(12),
  child: Image.network(
    MediaQuery.of(context).size.width >= 768
        ? '/images/hero-desktop.webp'
        : '/images/hero-mobile.png',
    width: double.infinity,
    semanticLabel: 'Product showcase',
  ),
)
```

يتم تخطي تنسيقات الصور التي لا تدعمها فاكّات الترميز الأصلية على الأجهزة الجوالة (مثل AVIF أو JPEG XL) تلقائيًا على الجوال لصالح عنصر `<source>` مدعوم أو العنصر الاحتياطي `<img>`. ويجب أن تكون سمات المصدر سلاسل نصية ساكنة (`AE1085`).

## الفيديو والصوت

يدمج `<Video>` (أو `<video>`) و`<Audio>` (أو `<audio>`) تشغيل الوسائط الأصلي المدعوم بـ `VideoView` و`MediaPlayer` على Android، و`AVPlayer` على iOS، و`<video>` و`<audio>` على الويب، مع دعم إعادة تدوير فاكّ الترميز العتادي في الخلاصات القابلة للتمرير.

يوضّح الجدول التالي خصائص الوسائط المدعومة في `<Video>` و`<Audio>`:

```props
- name: src
  type: "string"
  required: true
  description: عنوان URL للوسائط البعيدة (MP4، وWebM، وHLS، وDASH، وMP3، وAAC) أو مسار الأصل المحلي. يدعم ارتباطات الحالة الديناميكية.

- name: poster
  type: "string"
  description: صورة مصغّرة تُعرَض على `<Video>` أثناء التحميل أو الإيقاف المؤقت.

- name: autoPlay
  type: "boolean"
  default: "false"
  description: يبدأ التشغيل تلقائيًا عند الجاهزية (يتطلب `muted` للفيديو).

- name: controls
  type: "boolean"
  default: "true"
  description: يعرض عناصر التحكم الأصلية في التشغيل (تشغيل، إيقاف مؤقت، شريط التمرير).

- name: loop
  type: "boolean"
  default: "false"
  description: يعيد تشغيل الوسائط باستمرار عند وصول التشغيل إلى النهاية.

- name: muted
  type: "boolean"
  default: "false"
  description: يكتم إخراج الصوت.

- name: playsInline
  type: "boolean"
  default: "false"
  description: يشغّل الفيديو داخل حدود الصفحة على الأجهزة الجوالة دون فرض ملء الشاشة.

- name: preload
  type: '"auto" | "metadata" | "none"'
  description: تلميح التخزين المؤقت للوسائط.

- name: recycler
  type: "boolean"
  default: "false"
  description: يفعّل إعادة تدوير فاكّ الترميز العتادي أحادي النسخة على `<Video>` عبر الخلاصات القابلة للتمرير.
```

يدمج المثال التالي مشغّل فيديو بنسبة عرض إلى ارتفاع 16:9 ومشغّل صوت:

\=== "Compose"

```kotlin
Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
  Video(
    src = "https://vjs.zencdn.net/v/oceans.mp4",
    poster = "https://vjs.zencdn.net/v/oceans.png",
    controls = true,
    playsInline = true,
    modifier = Modifier.fillMaxWidth().height(220.dp).clip(RoundedCornerShape(8.dp)),
  )
  Audio(
    src = "https://www.soundhelix.com/examples/mp3/SoundHelix-Song-1.mp3",
    controls = true,
    preload = "metadata",
    modifier = Modifier.fillMaxWidth(),
  )
}
```

\=== "SwiftUI"

```swift
VStack(spacing: 12) {
  Video(
    src: "https://vjs.zencdn.net/v/oceans.mp4",
    poster: "https://vjs.zencdn.net/v/oceans.png",
    controls: true
  )
  .frame(maxWidth: .infinity, height: 220)
  .cornerRadius(8)

  Audio(
    src: "https://www.soundhelix.com/examples/mp3/SoundHelix-Song-1.mp3",
    controls: true,
    preload: "metadata"
  )
  .frame(maxWidth: .infinity)
}
```

=== "JSX"

```jsx
<Stack direction="vertical" spacing={12}>
  <Video
    src="https://vjs.zencdn.net/v/oceans.mp4"
    poster="https://vjs.zencdn.net/v/oceans.png"
    controls={true}
    playsInline={true}
    style={{ width: "100%", height: 220, borderRadius: 8 }}
  />
  <Audio
    src="https://www.soundhelix.com/examples/mp3/SoundHelix-Song-1.mp3"
    controls={true}
    preload="metadata"
    style={{ width: "100%" }}
  />
</Stack>
```

\=== "Flutter"

```dart
// package:aether_flutter/media.dart
Column(
  spacing: 12,
  children: [
    ClipRRect(
      borderRadius: BorderRadius.circular(8),
      child: const SizedBox(
        height: 220,
        child: VideoView(
          url: 'https://vjs.zencdn.net/v/oceans.mp4',
          posterUrl: 'https://vjs.zencdn.net/v/oceans.png',
          showControls: true,
          playsInline: true,
        ),
      ),
    ),
    const AudioView(
      url: 'https://www.soundhelix.com/examples/mp3/SoundHelix-Song-1.mp3',
      showControls: true,
      preload: AudioPreload.metadata,
    ),
  ],
)
```
