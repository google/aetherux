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
title: "Imágenes, video y audio"
layout: "default"
---

Aether proporciona primitivas multimedia integradas —`<Image>`, `<picture>`, `<Video>` y `<Audio>`— que se renderizan con decodificadores y controles de reproducción nativos de la plataforma en Android (`AsyncImage`, `VideoView`, `MediaPlayer`), iOS (`AsyncImage`, `AVPlayer`) y la Web (`<img>`, `<picture>`, `<video>`, `<audio>`).

Para gráficos vectoriales y dibujo 2D en modo inmediato, consulta [Gráficos SVG y Canvas](graphics). Para fragmentos de HTML aislados y contenido incrustado de terceros, consulta [HTML en entorno aislado y vistas web](webviews).

## Imágenes

`<Image>` (o `<img>`) muestra imágenes remotas o locales con reserva de relación de aspecto, carga diferida, variantes de densidad e inversión para idiomas de derecha a izquierda (RTL).

En la siguiente tabla se enumeran las propiedades compatibles con `<Image>`:

```props
- name: src
  type: "string"
  required: true
  description: URL remota o ruta de recurso local.

- name: "srcSet / srcset"
  type: "string"
  description: Cadena de imágenes candidatas adaptables (`"url 1x, url 2x"`).

- name: alt
  type: "string"
  description: Descripción de accesibilidad para lectores de pantalla.

- name: "autoMirror / mirrorInRtl"
  type: "boolean"
  default: "false"
  description: Invierte horizontalmente los iconos direccionales en configuraciones regionales de derecha a izquierda (RTL).

- name: decoding
  type: '"async" | "sync" | "auto"'
  description: Sugerencia de decodificación de la imagen.

- name: "fetchPriority / fetchpriority"
  type: '"high" | "low" | "auto"'
  description: Sugerencia de prioridad de descarga de red.

- name: loading
  type: '"lazy" | "eager"'
  description: Estrategia de carga de la imagen.
```

En el siguiente ejemplo se renderiza un banner principal con carga diferida y una relación de aspecto de 16:9:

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

### Elementos `<picture>` adaptables

Un elemento `<picture>` con elementos secundarios
`<source media srcSet sizes type>` en JSX (o un `AsyncImage` / `Image.network`
adaptable en Compose y Dart) renderiza un `<picture>` nativo en la Web y se
compila en una vinculación de imagen adaptable en Android, iOS, Windows y
Flutter:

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

Los formatos de imagen que los decodificadores móviles nativos no admiten (como AVIF o JPEG XL) se omiten automáticamente en dispositivos móviles en favor de un `<source>` compatible o del `<img>` de respaldo. Los atributos de origen deben ser cadenas estáticas (`AE1085`).

## Video y audio

`<Video>` (o `<video>`) y `<Audio>` (o `<audio>`) integran reproducción multimedia nativa respaldada por `VideoView` y `MediaPlayer` en Android, `AVPlayer` en iOS y `<video>` y `<audio>` en la Web, con compatibilidad para el reciclaje del decodificador de hardware en feeds con desplazamiento.

En la siguiente tabla se describen las propiedades multimedia compatibles con `<Video>` y `<Audio>`:

```props
- name: src
  type: "string"
  required: true
  description: URL multimedia remota (MP4, WebM, HLS, DASH, MP3, AAC) o ruta de recurso local. Admite vinculaciones de estado dinámicas.

- name: poster
  type: "string"
  description: Imagen en miniatura que se muestra en `<Video>` mientras se carga o está en pausa.

- name: autoPlay
  type: "boolean"
  default: "false"
  description: Inicia automáticamente la reproducción cuando está listo (requiere `muted` para video).

- name: controls
  type: "boolean"
  default: "true"
  description: Muestra los controles de reproducción nativos (reproducir, pausar, barra de búsqueda).

- name: loop
  type: "boolean"
  default: "false"
  description: Reproduce el contenido multimedia de forma continua cuando llega al final.

- name: muted
  type: "boolean"
  default: "false"
  description: Silencia la salida de audio.

- name: playsInline
  type: "boolean"
  default: "false"
  description: Reproduce el video en línea dentro de los límites de la página en dispositivos móviles sin forzar la pantalla completa.

- name: preload
  type: '"auto" | "metadata" | "none"'
  description: Sugerencia de almacenamiento en búfer multimedia.

- name: recycler
  type: "boolean"
  default: "false"
  description: Habilita el reciclaje del decodificador de hardware de instancia única en `<Video>` en feeds con desplazamiento.
```

En el siguiente ejemplo se integran un reproductor de video 16:9 y un reproductor de audio:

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

## Sesiones multimedia

Una sesión multimedia es lo que el sistema operativo muestra y controla para el
contenido que se está reproduciendo: metadatos en la pantalla de bloqueo y en
las notificaciones, botones del control remoto, los auriculares y la pantalla de
bloqueo, reproducción en segundo plano, imagen en imagen (PiP) y reproducción
remota (AirPlay, la API de Remote Playback, Cast). Una aplicación tiene una sola
sesión, y el nodo que la posee es el último en haber iniciado reproducción
audible con `mediaSession` configurado (`conformance/STATE_SEMANTICS.md` §23).
La reproducción automática silenciada en línea nunca toma la sesión.

```props
- name: mediaSession
  type: "{ title, artist, album, artwork, duration }"
  description: Metadatos de reproducción actual. Configurarlo permite que el nodo posea la sesión multimedia. Cada campo admite enlaces reactivos.

- name: background
  type: '"none" | "audio"'
  default: '"none"'
  description: '`"audio"` mantiene en reproducción al propietario de la sesión cuando la aplicación pasa a segundo plano. Requiere `media.background_audio`.'

- name: pip
  type: '"none" | "manual" | "auto"'
  default: '"none"'
  description: 'Solo en `<Video>`. `"manual"` activa imagen en imagen al llamar a `enterPip()`; `"auto"` también la activa cuando el usuario sale de la aplicación mientras el propietario reproduce. Requiere `media.pip`.'

- name: remotePlayback
  type: "boolean"
  default: "false"
  description: Habilita rutas de reproducción remota y `requestRemotePlayback()`. Requiere `media.remote_playback`.

- name: onPipChange
  type: "(e: { pip: boolean }) => void"
  description: Se dispara cuando el nodo entra o sale del modo de imagen en imagen.

- name: onRemotePlaybackChange
  type: "(e: { remote: boolean, deviceName: string }) => void"
  description: Se dispara cuando la reproducción remota se conecta o desconecta.

- name: onNextTrack / onPreviousTrack
  type: "() => void"
  description: Siguiente y anterior desde controles remotos, auriculares y pantalla de bloqueo mientras el nodo posee la sesión.
```

`useVideo(id)` agrega `enterPip()`, `exitPip()` y `requestRemotePlayback()`.
Reproducir, pausar y buscar desde la pantalla de bloqueo van directamente al
reproductor y emiten sus eventos habituales `onPlay`, `onPause` y
`onTimeUpdate`. Los diseños pueden leer `media.<id>.session`, `media.<id>.pip` y
`media.<id>.remote`.

Estas capacidades son opcionales por aplicación en `aether_app_config.json`. El
empaquetador genera a partir de ellas los manifiestos de plataforma (el servicio
en primer plano de Android y `supportsPictureInPicture`, así como
`UIBackgroundModes: audio` en iOS), y cada cliente ignora cualquier capacidad no
declarada; el compilador emite una advertencia (`AE2116`).

```json
"media": {
  "background_audio": true,
  "pip": true,
  "remote_playback": ["airplay", "web", "cast"],
  "cast_receiver_app_id": "CC1AD845"
}
```

`"airplay"` y `"web"` no añaden peso adicional; `"cast"` vincula los módulos de
Cast únicamente cuando algún nodo usa `remotePlayback`. Una ruta no confiable
puede reproducir contenido multimedia, pero nunca posee la sesión, ni reproduce
en segundo plano, ni entra en PiP ni transmite por Cast.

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
