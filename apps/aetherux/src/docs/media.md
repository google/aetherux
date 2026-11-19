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
title: "Images, video, and audio"
layout: "default"
---

Aether provides built-in media primitives—`<Image>`, `<picture>`, `<Video>`, and `<Audio>`—that render with native platform decoders and playback controls across Android (`AsyncImage`, `VideoView`, `MediaPlayer`), iOS (`AsyncImage`, `AVPlayer`), Web (`<img>`, `<picture>`, `<video>`, `<audio>`), Windows (`CachedImage`, `MediaPlayerElement`), and Flutter (`Image.network`, `VideoPlayer`).

For vector graphics and immediate-mode 2D drawing, see [SVG and Canvas graphics](graphics). For isolated HTML snippets and third-party embeds, see [Sandboxed HTML and webviews](webviews).

## Images

`<Image>` (or `<img>`) displays remote or local images with aspect-ratio reservation, lazy loading, density variants, and right-to-left (RTL) mirroring.

The following table lists the properties supported on `<Image>`:

```props
- name: src
  type: "string"
  required: true
  description: Remote URL or local asset path.

- name: "srcSet / srcset"
  type: "string"
  description: Responsive image candidate string (`"url 1x, url 2x"`).

- name: alt
  type: "string"
  description: Accessibility description for screen readers.

- name: "autoMirror / mirrorInRtl"
  type: "boolean"
  default: "false"
  description: Mirrors directional icons horizontally in right-to-left (RTL) locales.

- name: decoding
  type: '"async" | "sync" | "auto"'
  description: Image decoding hint.

- name: "fetchPriority / fetchpriority"
  type: '"high" | "low" | "auto"'
  description: Network download priority hint.

- name: loading
  type: '"lazy" | "eager"'
  description: Image loading strategy.
```

The following example renders a lazy-loaded hero banner with a 16:9 aspect ratio:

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

### Responsive `<picture>` elements

A `<picture>` element with `<source media srcSet sizes type>` children in JSX
(or an `AsyncImage` / `Image.network` whose source depends on the window width
in Compose, SwiftUI, and Flutter) renders a native `<picture>` on the web and
compiles into a responsive image binding on Android, iOS, Windows, and Flutter:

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

Image formats that native mobile decoders don't support (such as AVIF or JPEG XL) are skipped automatically on mobile in favor of a supported `<source>` or the fallback `<img>`. Source attributes must be static strings (`AE1085`).

## Video and audio

`<Video>` (or `<video>`) and `<Audio>` (or `<audio>`) embed native media
playback backed by `VideoView` / Media3 and `MediaPlayer` on Android, `AVPlayer`
on iOS, `<video>` and `<audio>` on Web, `MediaPlayerElement` on Windows, and
`VideoPlayer` on Flutter, with support for hardware decoder recycling in
scrolling feeds. In Compose, the compiler also lowers stock Media3 `ExoPlayer`
with `PlayerSurface(player = exoPlayer)` (`controls = false`),
`AndroidView(factory = { PlayerView(it).apply { player = exoPlayer } })`
(`controls = true`), and
`DisposableEffect(exoPlayer) { onDispose { exoPlayer.release() } }`; use `Video`
from `com.google.aetherux` when `poster`, `pip`, `background`, or
`remotePlayback` are needed, and `Audio` for standalone audio controls.

The following table describes the media properties supported on `<Video>` and `<Audio>`:

```props
- name: src
  type: "string"
  required: true
  description: Remote media URL (MP4, WebM, HLS, DASH, MP3, AAC) or local asset path. Supports dynamic state bindings.

- name: poster
  type: "string"
  description: Thumbnail image displayed on `<Video>` while loading or paused.

- name: autoPlay
  type: "boolean"
  default: "false"
  description: Automatically starts playback when ready (requires `muted` for video).

- name: controls
  type: "boolean"
  default: "true"
  description: Displays native playback controls (play, pause, seek bar).

- name: loop
  type: "boolean"
  default: "false"
  description: Replays media continuously when playback reaches the end.

- name: muted
  type: "boolean"
  default: "false"
  description: Mutes audio output.

- name: playsInline
  type: "boolean"
  default: "false"
  description: Plays video inline within the page bounds on mobile without forcing fullscreen.

- name: preload
  type: '"auto" | "metadata" | "none"'
  description: Media buffering hint.

- name: recycler
  type: "boolean"
  default: "false"
  description: Enables single-instance hardware decoder recycling on `<Video>` across scrolling feeds.
```

The following example embeds a 16:9 video player and an audio player:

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

## Media sessions

A media session is what the operating system shows and controls for the media
that is playing: lock-screen and notification metadata, remote, headset and
lock-screen buttons, background playback, picture-in-picture (PiP) and remote
playback (AirPlay, the Remote Playback API, Cast). An app has one session, and
the node that owns it is the one that most recently started audible playback
with `mediaSession` set (`conformance/STATE_SEMANTICS.md` §23). Muted inline
autoplay never takes it.

```props
- name: mediaSession
  type: "{ title, artist, album, artwork, duration }"
  description: Now-playing metadata. Setting it lets the node own the media session. Each field may be bound.

- name: background
  type: '"none" | "audio"'
  default: '"none"'
  description: '`"audio"` keeps the session owner playing when the app goes to the background. Needs `media.background_audio`.'

- name: pip
  type: '"none" | "manual" | "auto"'
  default: '"none"'
  description: '`<Video>` only. `"manual"` enters picture-in-picture on `enterPip()`; `"auto"` also enters it when the user leaves the app while the owner plays. Needs `media.pip`.'

- name: remotePlayback
  type: "boolean"
  default: "false"
  description: Allows remote playback routes and `requestRemotePlayback()`. Needs `media.remote_playback`.

- name: onPipChange
  type: "(e: { pip: boolean }) => void"
  description: Fires when the node enters or leaves picture-in-picture.

- name: onRemotePlaybackChange
  type: "(e: { remote: boolean, deviceName: string }) => void"
  description: Fires when remote playback connects or disconnects.

- name: onNextTrack / onPreviousTrack
  type: "() => void"
  description: Next and previous from remote, headset and lock-screen controls, while the node owns the session.
```

`useVideo(id)` adds `enterPip()`, `exitPip()` and `requestRemotePlayback()`.
Play, pause and seek from the lock screen go straight to the player and raise
its usual `onPlay`, `onPause` and `onTimeUpdate`. Layouts can read
`media.<id>.session`, `media.<id>.pip` and `media.<id>.remote`.

The capabilities are opt-in per app, in `aether_app_config.json`. The bundler
writes the platform manifests from them (the Android foreground service and
`supportsPictureInPicture`, the iOS `UIBackgroundModes: audio`), and every
client ignores what a node asks for beyond them; the compiler warns (`AE2116`).

```json
"media": {
  "background_audio": true,
  "pip": true,
  "remote_playback": ["airplay", "web", "cast"],
  "cast_receiver_app_id": "CC1AD845"
}
```

`"airplay"` and `"web"` cost nothing; `"cast"` links the Cast modules, and only
when a node uses `remotePlayback`. A route that is not trusted may play media
but never owns the session, plays in the background, enters PiP or casts.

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
