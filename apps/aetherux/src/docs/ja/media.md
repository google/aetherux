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
title: "画像、動画、オーディオ"
layout: "default"
---

Aether は、Android（`AsyncImage`、`VideoView`、`MediaPlayer`）、iOS（`AsyncImage`、`AVPlayer`）、ウェブ（`<img>`、`<picture>`、`<video>`、`<audio>`）全体でネイティブ プラットフォームのデコーダと再生コントロールを使用してレンダリングされる組み込みメディア プリミティブ（`<Image>`、`<picture>`、`<Video>`、`<Audio>`）を提供します。

ベクター グラフィックスとイミディエイト モードの 2D 描画については、[SVG と Canvas グラフィックス](graphics)をご覧ください。分離された HTML スニペットやサードパーティの埋め込みコンテンツについては、[サンドボックス HTML と WebView](webviews)をご覧ください。

## 画像

`<Image>`（または `<img>`）は、アスペクト比の事前確保、遅延読み込み、解像度バリアント、右から左（RTL）への反転をサポートしてリモートまたはローカルの画像を表示します。

次の表に、`<Image>` でサポートされているプロパティを示します。

```props
- name: src
  type: "string"
  required: true
  description: リモート URL またはローカル アセットのパス。

- name: "srcSet / srcset"
  type: "string"
  description: レスポンシブ画像候補の文字列（`"url 1x, url 2x"`）。

- name: alt
  type: "string"
  description: スクリーン リーダー向けのユーザー補助の説明。

- name: "autoMirror / mirrorInRtl"
  type: "boolean"
  default: "false"
  description: 右から左（RTL）のロケールで方向を持つアイコンを水平方向に反転します。

- name: decoding
  type: '"async" | "sync" | "auto"'
  description: 画像のデコードヒント。

- name: "fetchPriority / fetchpriority"
  type: '"high" | "low" | "auto"'
  description: ネットワーク ダウンロードの優先度ヒント。

- name: loading
  type: '"lazy" | "eager"'
  description: 画像の読み込み戦略。
```

次の例では、16:9 のアスペクト比を持つ遅延読み込みヒーローバナーをレンダリングします。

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

### レスポンシブな `<picture>` 要素

JSX の `<source media srcSet sizes type>` 子要素を持つ `<picture>` 要素（または Compose /
Dart のレスポンシブな `AsyncImage` / `Image.network`）は、ウェブではネイティブの `<picture>`
をレンダリングし、Android、iOS、Windows、Flutter ではレスポンシブ画像バインディングにコンパイルされます。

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

ネイティブのモバイル デコーダでサポートされていない画像形式（AVIF や JPEG XL など）はモバイルでは自動的にスキップされ、サポートされている `<source>` またはフォールバックの `<img>` が優先されます。ソース属性は静的な文字列である必要があります（`AE1085`）。

## 動画とオーディオ

`<Video>`（または `<video>`）と `<Audio>`（または `<audio>`）は、Android の `VideoView` と `MediaPlayer`、iOS の `AVPlayer`、ウェブの `<video>` と `<audio>` を基盤とするネイティブ メディア再生を埋め込み、スクロール フィード内でのハードウェア デコーダの再利用もサポートします。

次の表に、`<Video>` と `<Audio>` でサポートされているメディア プロパティを示します。

```props
- name: src
  type: "string"
  required: true
  description: リモート メディア URL（MP4、WebM、HLS、DASH、MP3、AAC）またはローカル アセットのパス。動的な状態バインディングをサポートします。

- name: poster
  type: "string"
  description: 読み込み中または一時停止中に `<Video>` に表示されるサムネイル画像。

- name: autoPlay
  type: "boolean"
  default: "false"
  description: 準備完了時に自動的に再生を開始します（動画の場合は `muted` が必要です）。

- name: controls
  type: "boolean"
  default: "true"
  description: ネイティブの再生コントロール（再生、一時停止、シークバー）を表示します。

- name: loop
  type: "boolean"
  default: "false"
  description: 再生が末尾に達したときにメディアを繰り返し再生します。

- name: muted
  type: "boolean"
  default: "false"
  description: 音声出力をミュートにします。

- name: playsInline
  type: "boolean"
  default: "false"
  description: モバイルでフルスクリーンを強制せず、ページ領域内で動画をインライン再生します。

- name: preload
  type: '"auto" | "metadata" | "none"'
  description: メディア バッファリングのヒント。

- name: recycler
  type: "boolean"
  default: "false"
  description: スクロール フィード全体で `<Video>` の単一インスタンス ハードウェア デコーダの再利用を有効にします。
```

次の例では、16:9 の動画プレーヤーとオーディオ プレーヤーを埋め込みます。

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

## メディア セッション

メディア セッションは、再生中のメディアに対して OS
が表示および制御する仕組み（ロック画面や通知のメタデータ、リモコン・ヘッドセット・ロック画面のボタン、バックグラウンド再生、ピクチャー イン
ピクチャー（PiP）、AirPlay・Remote Playback API・Cast などのリモート再生）です。アプリ全体で 1
つのセッションを持ち、`mediaSession`
を設定して直近に音声付き再生を開始したノードがその所有権を持ちます（`conformance/STATE_SEMANTICS.md`
§23）。ミュート状態のインライン自動再生がセッションを取得することはありません。

```props
- name: mediaSession
  type: "{ title, artist, album, artwork, duration }"
  description: 再生中メディアのメタデータ。設定するとノードがメディア セッションを所有できるようになります。各フィールドにはデータ バインディングを使用できます。

- name: background
  type: '"none" | "audio"'
  default: '"none"'
  description: '`"audio"` を指定すると、アプリがバックグラウンドに移行してもセッション所有ノードの再生を継続します。`media.background_audio` が必要です。'

- name: pip
  type: '"none" | "manual" | "auto"'
  default: '"none"'
  description: '`<Video>` 専用。`"manual"` は `enterPip()` 呼び出し時にピクチャー イン ピクチャーへ移行し、`"auto"` はセッション所有ノードの再生中にユーザーがアプリを離れた際にも自動で移行します。`media.pip` が必要です。'

- name: remotePlayback
  type: "boolean"
  default: "false"
  description: リモート再生ルートと `requestRemotePlayback()` を有効にします。`media.remote_playback` が必要です。

- name: onPipChange
  type: "(e: { pip: boolean }) => void"
  description: ノードがピクチャー イン ピクチャーを開始または終了したときに発火します。

- name: onRemotePlaybackChange
  type: "(e: { remote: boolean, deviceName: string }) => void"
  description: リモート再生が接続または切断されたときに発火します。

- name: onNextTrack / onPreviousTrack
  type: "() => void"
  description: ノードがセッションを所有している間に、リモコン、ヘッドセット、ロック画面のコントロールから「次へ」「前へ」が操作されたときに発火します。
```

`useVideo(id)` を使うと、`enterPip()`、`exitPip()`、`requestRemotePlayback()`
を呼び出せます。ロック画面からの再生・一時停止・シークはプレーヤーに直接届き、通常の `onPlay`、`onPause`、`onTimeUpdate`
を発火します。レイアウトからは `media.<id>.session`、`media.<id>.pip`、`media.<id>.remote`
を参照できます。

これらの機能は `aether_app_config.json`
でアプリごとにオプトインします。バンドラはこの設定から各プラットフォームのマニフェスト（Android のフォアグラウンド サービスと
`supportsPictureInPicture`、iOS の
`UIBackgroundModes: audio`）を生成し、各クライアントは有効化されていない要求を無視します。未有効の機能を使用するとコンパイラが警告（`AE2116`）を出力します。

```json
"media": {
  "background_audio": true,
  "pip": true,
  "remote_playback": ["airplay", "web", "cast"],
  "cast_receiver_app_id": "CC1AD845"
}
```

`"airplay"` と `"web"` に追加コストはありません。`"cast"` はノードが `remotePlayback` を使用している場合にのみ
Cast モジュールをリンクします。信頼されていないルートでもメディアの再生自体は可能ですが、セッションの所有、バックグラウンド再生、PiP、Cast
は一切行えません。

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
