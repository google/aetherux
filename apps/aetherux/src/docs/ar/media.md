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
AsyncImage(
  model = "/images/hero_banner.png",
  contentDescription = "Hero Banner",
  contentScale = ContentScale.Crop,
  modifier = Modifier.aspectRatio(16f / 9f).clip(RoundedCornerShape(8.dp)).loading("lazy"),
)
```

\=== "SwiftUI"

```swift
AsyncImage(url: URL(string: "/images/hero_banner.png"))
  .accessibilityLabel("Hero Banner")
  .aspectRatio(16.0 / 9.0, contentMode: .fit)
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
`<source media srcSet sizes type>` في JSX (أو `AsyncImage` / `Image.network`
المتجاوب في Compose وDart) عنصر `<picture>` أصليًا على الويب ويُترجم إلى ربط
صورة متجاوبة على Android وiOS وWindows وFlutter:

\=== "Compose"

```kotlin
val wide = LocalConfiguration.current.screenWidthDp >= 768
AsyncImage(
  model = if (wide) "/images/hero-desktop.webp" else "/images/hero-mobile.png",
  contentDescription = "Product showcase",
  modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)),
)
```

\=== "SwiftUI"

```swift
GeometryReader { geo in
  AsyncImage(
    url: URL(
      string: geo.size.width >= 768
        ? "/images/hero-desktop.webp"
        : "/images/hero-mobile.png")
  )
  .accessibilityLabel("Product showcase")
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
    url: "https://vjs.zencdn.net/v/oceans.mp4",
    poster: "https://vjs.zencdn.net/v/oceans.png",
    controls: true
  )
  .frame(height: 220)
  .frame(maxWidth: .infinity)
  .cornerRadius(8)

  Audio(
    url: "https://www.soundhelix.com/examples/mp3/SoundHelix-Song-1.mp3",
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

## جلسات الوسائط

جلسة الوسائط هي ما يعرضه نظام التشغيل ويتحكّم فيه للوسائط قيد التشغيل: بيانات
التعريف على شاشة القفل وفي الإشعارات، وأزرار جهاز التحكم عن بُعد وسماعة الرأس
وشاشة القفل، والتشغيل في الخلفية، ووضع صورة داخل صورة (PiP)، والتشغيل عن بُعد
(AirPlay وواجهة Remote Playback API وCast). يمتلك التطبيق جلسة واحدة، والعقدة
المالكة لها هي آخر عقدة بدأت تشغيلًا مسموعًا مع ضبط `mediaSession`
(`conformance/STATE_SEMANTICS.md` §23). ولا يستحوذ التشغيل التلقائي المضمّن
المكتوم على الجلسة أبدًا.

```props
- name: mediaSession
  type: "{ title, artist, album, artwork, duration }"
  description: بيانات تعريف المحتوى قيد التشغيل الآن. يتيح ضبطها للعقدة امتلاك جلسة الوسائط، ويمكن ربط كل حقل تفاعليًا.

- name: background
  type: '"none" | "audio"'
  default: '"none"'
  description: 'يبقي `"audio"` مالك الجلسة قيد التشغيل عند انتقال التطبيق إلى الخلفية. يتطلّب `media.background_audio`.'

- name: pip
  type: '"none" | "manual" | "auto"'
  default: '"none"'
  description: 'لعنصر `<Video>` فقط. يدخل `"manual"` وضع صورة داخل صورة عند استدعاء `enterPip()`، كما يدخله `"auto"` تلقائيًا عند مغادرة المستخدم للتطبيق أثناء تشغيل مالك الجلسة. يتطلّب `media.pip`.'

- name: remotePlayback
  type: "boolean"
  default: "false"
  description: يتيح مسارات التشغيل عن بُعد واستدعاء `requestRemotePlayback()`. يتطلّب `media.remote_playback`.

- name: onPipChange
  type: "(e: { pip: boolean }) => void"
  description: يُطلَق عند دخول العقدة في وضع صورة داخل صورة أو خروجها منه.

- name: onRemotePlaybackChange
  type: "(e: { remote: boolean, deviceName: string }) => void"
  description: يُطلَق عند اتصال التشغيل عن بُعد أو انقطاعه.

- name: onNextTrack / onPreviousTrack
  type: "() => void"
  description: الانتقال إلى المقطع التالي أو السابق من عناصر التحكم عن بُعد وسماعة الرأس وشاشة القفل أثناء امتلاك العقدة للجلسة.
```

يضيف `useVideo(id)` الدوال `enterPip()` و`exitPip()` و`requestRemotePlayback()`.
وتنتقل أوامر التشغيل والإيقاف المؤقت والتقديم/التأخير من شاشة القفل مباشرةً إلى
المشغّل وتُطلق أحداثه المعتادة `onPlay` و`onPause` و`onTimeUpdate`. ويمكن
للتخطيطات قراءة `media.<id>.session` و`media.<id>.pip` و`media.<id>.remote`.

هذه الإمكانات اختيارية لكل تطبيق في `aether_app_config.json`. يولّد حازم التطبيق
ملفات بيان المنصات منها (خدمة الواجهة الأمامية في Android وخاصية
`supportsPictureInPicture`، ووضع `UIBackgroundModes: audio` في iOS)، ويتجاهل كل
عميل أي إمكانات تطلبها العقدة خارج ما تم تفعيله؛ كما يصدر المترجم تحذيرًا
(`AE2116`).

```json
"media": {
  "background_audio": true,
  "pip": true,
  "remote_playback": ["airplay", "web", "cast"],
  "cast_receiver_app_id": "CC1AD845"
}
```

لا يضيف `"airplay"` و`"web"` أي حمل إضافي؛ أمّا `"cast"` فيربط وحدات Cast فقط
عندما تستخدم عقدة ما `remotePlayback`. ويمكن للمسار غير الموثوق تشغيل الوسائط،
لكنه لا يمتلك الجلسة أبدًا ولا يشغّل في الخلفية ولا يدخل وضع PiP ولا يبث عبر
Cast.

\=== "Compose"

<!-- snippet: expr
data class VideoItem(val url: String, val title: String, val channel: String, val thumb: String)
val video = VideoItem("https://example.com/v.mp4", "Oceans", "Aether", "https://example.com/v.png")
fun playNext() {}
-->

```kotlin
val player = rememberVideo("watch")
Video(
  src = video.url,
  mediaSession = MediaSession(title = video.title, artist = video.channel, artwork = video.thumb),
  background = MediaBackground.Audio,
  pip = Pip.Auto,
  remotePlayback = true,
  modifier = Modifier.id("watch").onNextTrack { playNext() },
)
Button(onClick = { player.enterPip() }) { Text("Picture-in-picture") }
```

\=== "SwiftUI"

<!-- snippet: expr
struct VideoItem { let url: String; let title: String; let channel: String; let thumb: String }
---
let video = VideoItem(url: "https://example.com/v.mp4", title: "Oceans", channel: "Aether", thumb: "https://example.com/v.png")
let player = useVideo("watch")
func playNext() {}
-->

```swift
VStack(spacing: 8) {
  Video(
    id: "watch",
    url: video.url,
    mediaSession: MediaSession(
      title: video.title,
      artist: video.channel,
      artwork: video.thumb
    ),
    background: .audio,
    pip: .auto,
    remotePlayback: true
  )
  .onNextTrack { playNext() }

  Button("Picture-in-picture") {
    player.enterPip()
  }
}
```

\=== "JSX"

<!-- snippet: expr
function playNext() {}
---
const video = { url: "https://example.com/v.mp4", title: "Oceans", channel: "Aether", thumb: "https://example.com/v.png" };
-->

```jsx
const player = useVideo('watch');
<Video
  id="watch"
  src={video.url}
  mediaSession={{ title: video.title, artist: video.channel, artwork: video.thumb }}
  background="audio"
  pip="auto"
  remotePlayback
  onNextTrack={() => playNext()}
/>
<Button onClick={() => player.enterPip()}>Picture-in-picture</Button>
```

\=== "Flutter"

<!-- snippet: expr
class VideoItem {
  const VideoItem(this.url, this.title, this.channel, this.thumb);
  final String url, title, channel, thumb;
}
---
final video = const VideoItem('https://example.com/v.mp4', 'Oceans', 'Aether', 'https://example.com/v.png');
final _player = VideoViewController();
void playNext() {}
-->

```dart
Column(
  spacing: 8,
  children: [
    VideoView(
      url: video.url,
      controller: _player,
      mediaMetadata: MediaMetadata(
        title: video.title,
        artist: video.channel,
        artUri: Uri.parse(video.thumb),
      ),
      allowBackgroundPlayback: true,
      pictureInPicture: PictureInPictureMode.auto,
      allowRemotePlayback: true,
      onNextTrack: () => playNext(),
    ),
    ElevatedButton(
      onPressed: () => _player.enterPictureInPicture(),
      child: const Text('Picture-in-picture'),
    ),
  ],
)
```
