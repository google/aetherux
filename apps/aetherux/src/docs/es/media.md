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

### Elementos `<picture>` adaptables

Un elemento `<picture>` con elementos secundarios
`<source media srcSet sizes type>` en JSX (o un `Picture` / `Image.network`
adaptable en Compose y Dart) renderiza un `<picture>` nativo en la Web y se
compila en una vinculación de imagen adaptable en Android, iOS, Windows y
Flutter:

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
