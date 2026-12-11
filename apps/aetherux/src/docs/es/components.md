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
title: "Componentes y diseño"
sidebar_title: "Componentes y diseño"
description: "Asignación de componentes entre dialectos, primitivas específicas de Aether (LazyView, Suspense, Icon, useTool, McpApp), gestos, contenido multimedia y reglas de gráficos 2D."
layout: "default"
---

Los contenedores de diseño estándar, la tipografía, los botones, las
entradas de formulario y los cuadros de diálogo siguen la sintaxis habitual
de Jetpack Compose, SwiftUI, JSX y Flutter (explora ejemplos ejecutables en
los tutoriales interactivos de [Compose](/compose/00_overview_hub),
[SwiftUI](/swiftui/00_overview_hub), [JSX](/jsx/00_overview_hub) y
[Flutter](/flutter/00_overview_hub)). Esta referencia abarca únicamente las
asignaciones entre dialectos, las primitivas específicas de Aether y las
diferencias de comportamiento entre plataformas.

## Mapa de primitivas entre dialectos y reglas de diseño

| Categoría | Compose (`.kt`) | SwiftUI (`.swift`) | JSX (`.tsx`) | Flutter (`.dart`) |
| :--- | :--- | :--- | :--- | :--- |
| **Pilas y superposiciones** | `Column`, `Row`, `Box`, `LazyColumn` | `VStack`, `HStack`, `ZStack`, `ScrollView` | `<VStack>`, `<HStack>`, `<Box>`, `<ScrollView>` | `Column`, `Row`, `Stack`, `ListView` |
| **Texto y tramos enriquecidos** | `Text`, `buildAnnotatedString` | `Text`, tramos de `Text` concatenados | `<Text>`, `<h1>`–`<h6>`, `<p>`, `<strong>`, `<Link>` | `Text`, `Text.rich(TextSpan(...))` |
| **Controles y entradas** | `Button`, `OutlinedTextField`, `Switch`, `Checkbox`, `Slider`, `FilterChip`, `SegmentedButton` | `Button`, `TextField`, `Toggle`, `Slider`, `Picker` (`.segmented`), `DatePicker` | `<Button>`, `<Input>`, `<Switch>`, `<Checkbox>`, `<Slider>`, `<Chip>`, `<SegmentedControl>`, `<Picker>`, `<DatePicker>` | `ElevatedButton`, `TextField`, `Switch`, `Checkbox`, `Slider`, `FilterChip`, `SegmentedButton` |
| **Progreso y secciones desplegables** | `LinearProgressIndicator`, `CircularProgressIndicator` | `ProgressView`, `Gauge`, `DisclosureGroup` | `<ProgressBar>`, `<ActivityIndicator>`, `<Gauge>`, `<details>` | `LinearProgressIndicator`, `CircularProgressIndicator`, `ExpansionTile` |
| **Diálogos, hojas y alertas** | `AlertDialog`, `ModalBottomSheet`, `ModalNavigationDrawer` | `.alert`, `.sheet`, `NavigationSplitView` | `<Dialog>`, `<Modal>`, `<Drawer>`, `Aether.alert(...)` | `AlertDialog`, `showModalBottomSheet`, `Drawer` |
| **Tablas** | `Table`, `TableRow`, `TableCell` (`Modifier.colSpan`, `tableScope`) | `Grid`, `GridRow` | `<table>`, `<thead>`, `<tbody>`, `<tr>`, `<th>`, `<td>` | `DataTable`, `Table`, `TableRow` |

Diferencias clave de diseño entre plataformas:

*   **Alineación de `Box` (`AE1080`)**: `Box` se compila en una cuadrícula
    de superposición de una sola celda. Alinea los elementos secundarios
    con `justifyItems` y `alignItems` (o `contentAlignment` en Compose), no
    con `justifyContent` ni `alignContent`.
*   **Filas de desplazamiento de altura fija (`AE1081`)**: `itemHeight` en
    `ScrollView` define un tamaño fijo de fila a lo largo del eje de
    desplazamiento, a menos que un elemento secundario directo anule su
    propia altura (o su ancho en listas horizontales).
*   **Elementos secundarios de texto y claves de lista (`AE1012`,
    `AE1037`)**: Pasa el texto como contenido secundario
    (`<Text>Label</Text>`), no como una prop `text=` (`AE1012`).
    Proporciona una `key` estable en los elementos repetidos con
    `.map(...)` (`AE1037`).
*   **Opciones estáticas de visibilidad (`AE1088`)**: Los atributos de
    seguimiento del área visible (`visibleRatio`, `exitRatio`, `dwellMs`,
    `once`, `visibilityGroup`) se compilan en campos de acción estáticos
    en lugar de vinculaciones en tiempo de ejecución.

## Transmisión y subárboles diferidos (`Suspense` y `LazyView`)

*   **`Suspense`**: Muestra su subárbol `fallback` (`Fallback {}` en
    Compose, `fallback:` en SwiftUI y JSX) mientras se cargan consultas
    asíncronas anidadas, rutas `<LazyView>` o marcos `<McpApp>`.
*   **`LazyView`**: Obtiene y monta otra ruta (`src` o `lazyTargetUrl`)
    cuando entra a una pantalla de distancia del área visible
    (`loading="lazy"`, predeterminado) o inmediatamente al montarse
    (`loading="eager"`). Reserva espacio de marcador de posición con
    `minHeight` para evitar desplazamientos de diseño.
*   **Destinos reactivos de `LazyView`**: `src` acepta una expresión
    reactiva (como ``src={`/flights/${tab}`}``). Cuando cambia la URL,
    Aether cancela cualquier carga en curso, mantiene visible el subárbol
    anterior hasta que la nueva ruta esté lista, desmonta los ámbitos de
    ciclo de vida del subárbol anterior y activa el `<ErrorBoundary>` más
    cercano si ocurre un error. Los destinos se restringen a rutas del
    mismo origen y a `SECURITY_SAFE_URL`.
*   **`SubtreeTemplate`**: Declara un subárbol reutilizable con
    `templateId` que se instancia en filas repetidas sin duplicar nodos en
    el protocolo.

## Íconos, Material Symbols y SVG personalizados {#icons-material-symbols-and-custom-svgs}

Aether resuelve los íconos de forma estática para que los paquetes móviles
incluyan únicamente los glifos referenciados:

*   **Íconos del catálogo (`150` nombres semánticos)**: Nombres como
    `home`, `search`, `favorite` y `settings` se renderizan como SF
    Symbols nativos en iOS y Material Symbols en Android, la web y
    Flutter. Los nombres sin prefijo desconocidos emiten la advertencia
    `AE1093`.
*   **Material Symbols (`~2,500+` glifos)**: Referencia cualquier glifo
    con `material:<name>` en JSX
    (`<Icon name="material:rocket_launch" size={20}/>`) y SwiftUI
    (`Image(systemName: "material:rocket_launch")`),
    `Icons.Default.<Name>` en Compose o `Symbols.<name>` en Flutter. Los
    errores tipográficos fallan con sugerencias por distancia de edición
    (`AE1102`).
*   **Archivos SVG de marca personalizados**: Registra archivos SVG en
    `icons.custom.entries` dentro de `aether_app_config.json` y
    referéncialos por clave (`<Icon name="brand"/>`).
*   **Reglas estáticas de íconos**: El estilo de esquinas se aplica a toda
    la app mediante el token `icon-style.family`, en lugar de usar
    `Icons.Rounded.*` por ícono (`AE1094`). `fill` (`"outline"` o
    `"filled"`) debe ser un literal estático (`AE1092`), los recursos de
    mapa de bits deben ir en `<Image>` (`AE1095`, `AE1096`) y las cadenas
    de íconos dinámicas sin acotar en tiempo de ejecución emiten la
    advertencia `AE1103`, a menos que se incluyan en la lista permitida
    `icons.material.include`.

## Gestos, limitación de frecuencia y acciones diferidas

*   **Activadores admitidos**: `onClick` (`onPress`, `onTap`),
    `onLongPress`, `onDoubleTap`, `onAppear`, `onDisappear`,
    `onDragStart`, `onDragMove`, `onDragEnd` y arrastrar y soltar
    declarativo (`draggable`, `dragData`, `onDrop`). Los controladores de
    eventos en cadena fallan (`AE1011`), los controladores de puntero al
    pasar el cursor exclusivos de escritorio advierten en dispositivos
    móviles (`AE1014`) y varios controladores `onDragEnd` sin fusionar en
    un mismo nodo emiten la advertencia `AE2114`.
*   **Física de arrastre, pellizco y rotación**: Un arrastre vinculado al
    estado (`onDrag={(dx) => setX(dx)}`) admite `dragBounds={{ minX: -600, maxX: 0 }}`
    (al pasar un límite se estira como una banda elástica en las plataformas de
    Apple y se detiene en las demás, o fija `behavior: 'clamp' | 'rubberBand'`),
    `snapPointsX={[0, -300, -600]}` / `snapPointsY` (o porcentajes del tamaño
    del propio nodo, medido al empezar el arrastre:
    `snapPointsX={['0%', '-50%', '-100%']}`), `snapIndexKey="page"` y
    `releaseSpring="spring(snappy)"`. Al soltar, el valor se desliza con la
    inercia propia de la plataforma y vuelve con un resorte al punto de anclaje
    más cercano; `$event.snapIndex` llega a `onDragEnd`.
    `onPinch={(s) => setScale(s)}` (con `minScale` / `maxScale`) y
    `onRotate={(deg) => setAngle(deg)}` vinculan los gestos de dos dedos.
    Compose traduce `detectTransformGestures`, `transformable` y
    `Modifier.dragBounds` / `snapPoints` / `releaseSpring`; SwiftUI traduce
    `MagnifyGesture`, `RotateGesture` y `.dragBounds` / `.snapPoints` /
    `.releaseSpring`; Flutter traduce `GestureDetector(onScaleUpdate:)` y
    `DragPhysics`. Los valores mal formados producen `AE1067`.
*   **Límites de pellizco y rotación**: más allá de `minScale` / `maxScale` o
    `minRotation` / `maxRotation`, el valor se estira con resistencia y vuelve
    al soltar los dedos, como en los visores de fotos de ambas plataformas
    (`transformBehavior="clamp"` se detiene en el límite). Al levantar el
    último dedo, `onPinchEnd` y luego `onRotateEnd` se ejecutan una vez cada
    uno con `$event.scale`, `rotation`, `focalX` y `focalY` (el centroide de
    los punteros). `anchoredDraggable` de Compose se traduce
    a puntos de ajuste y una clave de índice.
*   **Estado vinculado al desplazamiento**: `const y = useScrollOffset('feed')`
    (o `useScrollProgress`, de 0 a 1) lee el desplazamiento de la vista con
    `id="feed"`, que se escribe una vez por fotograma mientras se desplaza y
    se limita a su extensión desplazable. Úsalo solo para propiedades de
    pintado, como un encabezado que se desvanece o se encoge
    (`style={{ opacity: 1 - y / 200 }}`); un tamaño, una posición, un texto,
    una clase o un indicador enlazado que lo lea produce `AE1106`. En RTL,
    un desplazamiento horizontal informa su posición lógica (0 en el borde
    derecho). Compose traduce `rememberScrollState()` con
    `Modifier.verticalScroll(state)` (lee `state.value`), SwiftUI
    `.onScrollGeometryChange(for:of:action:)` y Flutter un listener de
    `ScrollController` que copia `controller.offset` en el estado.
*   **Encabezado plegable**: `<CollapsingHeader variant="large" leading>`
    alrededor de un `<AppBar>` (un ícono de navegación inicial opcional cuando
    `leading` está activo, seguido del título y las acciones) y una
    `<ScrollView>` dibuja la barra superior plegable propia de cada plataforma:
    la barra superior grande, mediana o pequeña de Material 3 en Android,
    Flutter y la web, y `.navigationTitle` + `.toolbar` nativos de iOS (o las
    medidas del título grande de iOS fuera de `NavigationStack`) en las
    plataformas de Apple. `behavior` es `exitUntilCollapsed` (el valor
    predeterminado; se reduce a la fila de la barra de herramientas),
    `enterAlways` (vuelve con cualquier desplazamiento inverso) o `pinned`;
    `snap={false}` evita que se asiente en el extremo más cercano.
    `useCollapsedFraction('id')` es bidireccional: lee cuánto se ha plegado
    (de 0 a 1) para efectos de pintado, y escribir `0` o `1` expande o pliega
    el encabezado con la animación propia de la plataforma. Compose traduce un
    `LargeTopAppBar` (`navigationIcon`, `title`, `actions`) con un
    comportamiento de desplazamiento de `TopAppBarDefaults`, SwiftUI un
    `.navigationTitle` grande sobre una `ScrollView` y Flutter un
    `SliverAppBar.large` en un `CustomScrollView`.
*   **Transiciones de desplazamiento**: `scrollTransition={{ opacity: 0.3, scale: 0.75 }}`
    en un elemento dentro de una `<ScrollView>` lo atenúa y lo reduce a
    medida que sale del área visible por cualquiera de los bordes,
    siguiendo el desplazamiento; `{{ leading: {...}, trailing: {...} }}`
    define cada borde (también `offsetX`, `offsetY` en dp y `rotation` en
    grados). Con movimiento reducido solo cambia la opacidad. SwiftUI
    traduce `.scrollTransition { content, phase in ... }` a esta forma; en
    la web se ejecuta como una animación CSS de línea de tiempo de vista
    cuando el navegador la admite. En la web, la opacidad y la
    transformación que leen un único valor vinculado al desplazamiento
    también se ejecutan como animaciones CSS impulsadas por el
    desplazamiento, fuera del hilo principal, donde se admiten.
*   **Detents de hoja inferior**: `<BottomSheet open={open} detents={[0.25, 0.5, 1]}
    detentKey="sheetDetent" backgroundInteractionUpTo={0}>` (o
    `<Dialog presentation="bottomSheet">`) se ajusta entre fracciones en
    `(0, 1]`, alturas `"300dp"` o `"fit"` (`fit_content`). `detentKey` es
    bidireccional (índice activo basado en 0); `dragIndicator` sigue el valor
    predeterminado de cada plataforma (iOS con 2+ detents, Material siempre); y
    `backgroundInteractionUpTo` mantiene interactivo el fondo hasta el índice
    indicado. En SwiftUI, `.presentationDetents([...])` y
    `.presentationDragIndicator(...)` se traducen directamente a estos campos.
*   **Control deslizante de rango con doble mando**:
    `<Slider inputStateKey="minPrice" rangeEndKey="maxPrice" min={0} max={100}
    step={5} minDistance={10} />` renderiza dos mandos en una sola pista
    (`RangeSlider` de Material 3 en Android, control personalizado de dos mandos
    con accesibilidad ajustable por mando en iOS, `RangeSlider` en Flutter y
    controles `<input type="range">` emparejados en la web), reutilizando `min`,
    `max`, `step`, marcas y háptica.
*   **Limitación de frecuencia y retrasos**: Limita la frecuencia de
    eventos de alta tasa o encadena transiciones temporizadas de forma
    nativa sin bloquear el subproceso de IU mediante
    `Aether.debounce(ms, fn)`, `Aether.throttle(ms, fn)` y
    `Aether.delayed(ms, fn)` (`debounce(fn, ms)`, `throttle(fn, ms)` y
    `delayed(ms) { ... }` en Compose):

<!-- snippet: expr
const [query, setQuery] = useState("");
-->

```jsx
<Input
  placeholder="Search..."
  onChange={Aether.debounce(300, (e) => setQuery(e.target.value))}
/>
```

## Imágenes, video y audio

*   **`<Image>` y `<picture>`**: Admiten `src`, `srcSet`, `alt`, `loading`
    (`"lazy"` o `"eager"`), `fetchPriority` y `autoMirror` (`mirrorInRtl`)
    para invertir automáticamente los íconos direccionales en
    configuraciones regionales RTL. En dispositivos móviles, `<picture>`
    omite automáticamente los formatos `<source>` no compatibles con el
    decodificador del sistema operativo (como AVIF o JPEG XL); los
    atributos de `<source>` deben ser cadenas estáticas (`AE1085`).
*   **`<Video>` y `<Audio>`**: Renderizan controles de reproducción
    nativos del sistema operativo (`VideoView` y `MediaPlayer` en Android,
    `AVPlayer` en iOS, `<video>` y `<audio>` en la web, `VideoPlayer` en
    Flutter) con `poster`, `playsInline`, `preload` y `recycler`
    (reciclaje de decodificadores por hardware en feeds con
    desplazamiento).
*   **Transmisión adaptativa y política multimedia (`AE1097`, `AE2115`,
    `AE2116`)**: El componente `<Video>` base admite MP4 progresivo y
    WebM; HLS (`.m3u8`), DASH (`.mpd`) y los subtítulos `<track>`
    requieren el paquete de vista nativa multimedia (`AE2115`). Los
    literales de objeto `background`, `pip`, `remotePlayback` y
    `mediaSession` deben ser estáticos (`AE1097`) y habilitarse en `media`
    dentro de `aether_app_config.json` (`AE2116`).

## Transiciones y resortes

Los cambios de propiedades, las entradas y las salidas se animan de forma
nativa en todas las plataformas. La forma idiomática de cada dialecto se
compila en las mismas pistas de transición:

*   **Cambios**: `style={{ transition: 'opacity 200ms ease-out, transform spring' }}`
    en JSX, un modificador que lee `animateFloatAsState(..., animationSpec = ...)`
    en Compose, `.animation(_:value:)` en SwiftUI, o `AnimatedOpacity`,
    `AnimatedScale`, `AnimatedRotation`, `AnimatedSlide`, `AnimatedSize` y
    `AnimatedContainer` (`duration:`, `curve:`) en Flutter. La opacidad, la
    transformación, el color de fondo, el color del texto (`color`, que también
    llega a los textos que lo heredan), el ancho y la altura se animan por
    propiedad; las demás propiedades usan la duración del nodo. En SwiftUI,
    `withAnimation(.snappy) { expanded.toggle() }` anima las vistas del mismo
    `View` cuyo `.opacity`, `.scaleEffect`, `.rotationEffect`, `.offset`,
    `.background` o `.foregroundColor` lee `expanded` (directamente o mediante
    una propiedad calculada).
*   **Entradas y salidas**: `enterFrom={{ opacity: 0, transform: 'translateY(16px)' }}`
    y `exitTo={{ opacity: 0 }}` en un elemento JSX que se renderiza con una
    condición, `AnimatedVisibility(enter = fadeIn() + slideInVertically(), exit = fadeOut())`
    en Compose, `.transition(.opacity)` (`.scale`, `.offset`, `.move(edge:)`,
    `.slide`, `.asymmetric(...)`) en SwiftUI, o `AnimatedSwitcher` en Flutter.
    Las entradas también se reproducen en el primer renderizado de la pantalla.
    Una traslación en porcentaje (`translateY(100%)`, `slideInVertically { it }`
    en Compose, `.move(edge:)` en SwiftUI) desplaza esa fracción del tamaño del
    propio nodo.
*   **Resortes**: `spring` es el resorte predeterminado de la plataforma
    (Material 3 en Android, el de SwiftUI en iOS y el del sistema operativo del
    visitante en la web). Usa `spring(snappy)`, `spring(bouncy)`,
    `spring(gentle)` o `spring(<rigidez>, <amortiguación>)` en CSS, `spring()`,
    `spring(dampingRatio, stiffness)` y `MaterialTheme.motionScheme.*Spec()`
    en Compose, y `.smooth`, `.snappy`, `.bouncy`,
    `.spring(response:dampingFraction:)` e `.interpolatingSpring(...)` en
    SwiftUI. Las curvas de aceleración (`tween(easing = FastOutSlowInEasing)`,
    `.easeInOut(duration:)`, `Curves.fastOutSlowIn`) se compilan en curvas
    cubic-bezier exactas.
*   **Diagnósticos**: Un valor de `transition` o `enterFrom` que ninguna pista
    puede representar produce `AE1067`. Una especificación de animación, una
    transición o una curva sin equivalente declarativo (`keyframes`,
    `.repeatForever()`, un `Curve` personalizado) produce una advertencia
    `AE2002`, y el valor salta a su destino.

## SVG y Canvas 2D {#svg-and-2d-canvas}

*   **`<svg>` declarativo**: Admite formas vectoriales además de
    `<animate>` y `<animateTransform>` (escritos como `<svg>` en JSX,
    `Canvas` con `rememberInfiniteTransition` en Compose,
    `TimelineView(.animation)` con `Canvas` en SwiftUI o `CustomPaint` con
    `AnimationController` en Flutter). Se ejecuta sin secuencias de
    comandos en el cliente: los navegadores ejecutan SMIL nativo (en pausa
    fuera de pantalla y con `prefers-reduced-motion`), mientras que los
    entornos de ejecución móviles reproducen una lista de visualización
    binaria `AE2D` compilada. Se rechazan los activadores `begin="click"`
    basados en eventos (`AE1066`); cada SVG tiene un límite de 256
    animaciones y 32 niveles de profundidad de grupo.
*   **`<canvas>` procedimental**: Dibuja fotogramas 2D en modo inmediato
    mediante `onDraw` en JSX
    (`<canvas width={300} height={120} onDraw={...} />`),
    `Canvas(animate = true)` en Compose, `ScriptCanvas(onDraw:)` en
    SwiftUI o `CustomPaint` animado en Flutter. Configura `animate`,
    `targetFps` (`30`, `60` o `120`) y `watch` para controlar el
    redibujado.

## Herramientas de agente (`useTool`) y `<McpApp>`

*   **`useTool(name, options)`**: Expone acciones de pantalla o
    formularios a los agentes en la web (WebMCP `document.modelContext`),
    Android (`AgentTools`, además de AppFunctions de Android 16 cuando
    `"agent_tools"` establece `"android_app_functions": true`), iOS
    (`Intents.shared` y App Intents generados) y Flutter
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

    Mantén los nombres de herramientas y parámetros en 30 caracteres o
    menos y las descripciones en 500 caracteres o menos (`150` para
    parámetros; `AE1098` aplica hash o trunca los metadatos que exceden el
    presupuesto, y `AE1100` marca declaraciones no válidas). Las
    herramientas devuelven hasta `1,500` caracteres (`256 KiB` como máximo
    de JSON de entrada). En rutas no confiables, las herramientas con
    `consequential: true` deben vincular un `<form>` (`form: "<id>"`) sin
    `autoSubmit` (`AE1099`) para que el usuario confirme el envío.

*   **`<McpApp>`**: Integra un recurso de MCP App `ui://` (SEP-1865)
    dentro de `<Suspense>` y `<ErrorBoundary>`, negociando el renderizado
    nativo `format: "aether"` para tus propias pantallas con
    `export const mcpApp` o un marco web aislado de origen opaco para
    recursos HTML externos. Consulta
    [Transmitir superficies A2UI en vivo](a2ui) e
    [Integrar en la web](web#publish-a-screen-as-an-mcp-app).

## Siguientes pasos

*   Integra widgets personalizados de plataforma o HTML aislado en
    [Vistas nativas](native_views).
*   Configura ámbitos de estado, cachés de entidades y deltas del servidor
    en [Estado, almacenamiento y formularios](state).
*   Aplica estilos a los componentes con tokens de diseño del W3C en
    [Temas y estilos](theming).
