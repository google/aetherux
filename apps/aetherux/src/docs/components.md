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
title: "UI extensions and differences"
sidebar_title: "UI extensions and differences"
description: "Cross-dialect component mapping, Aether-specific primitives (LazyView, Suspense, Icon, useTool, McpApp), gestures, media, and 2D graphics rules."
layout: "default"
---

Standard layout containers, typography, buttons, form inputs, and dialogs follow
normal Jetpack Compose, SwiftUI, JSX, and Flutter syntax (explore runnable
examples in the live [Compose](/compose/00_overview_hub),
[SwiftUI](/swiftui/00_overview_hub), [JSX](/jsx/00_overview_hub), and
[Flutter](/flutter/00_overview_hub) tutorials). This reference covers only
cross-dialect mappings, Aether-specific primitives, and platform behavior
differences.

## Cross-dialect primitive map and layout rules

| Category | Compose (`.kt`) | SwiftUI (`.swift`) | JSX (`.tsx`) | Flutter (`.dart`) |
| :--- | :--- | :--- | :--- | :--- |
| **Stacks and overlays** | `Column`, `Row`, `Box`, `LazyColumn` | `VStack`, `HStack`, `ZStack`, `ScrollView` | `<VStack>`, `<HStack>`, `<Box>`, `<ScrollView>` | `Column`, `Row`, `Stack`, `ListView` |
| **Text and rich runs** | `Text`, `buildAnnotatedString` | `Text`, concatenated `Text` runs | `<Text>`, `<h1>`–`<h6>`, `<p>`, `<strong>`, `<Link>` | `Text`, `Text.rich(TextSpan(...))` |
| **Controls and inputs** | `Button`, `OutlinedTextField`, `Switch`, `Checkbox`, `Slider`, `FilterChip`, `SegmentedButton` | `Button`, `TextField`, `Toggle`, `Slider`, `Picker` (`.segmented`), `DatePicker` | `<Button>`, `<Input>`, `<Switch>`, `<Checkbox>`, `<Slider>`, `<Chip>`, `<SegmentedControl>`, `<Picker>`, `<DatePicker>` | `ElevatedButton`, `TextField`, `Switch`, `Checkbox`, `Slider`, `FilterChip`, `SegmentedButton` |
| **Progress and disclosures** | `LinearProgressIndicator`, `CircularProgressIndicator` | `ProgressView`, `Gauge`, `DisclosureGroup` | `<ProgressBar>`, `<ActivityIndicator>`, `<Gauge>`, `<details>` | `LinearProgressIndicator`, `CircularProgressIndicator`, `ExpansionTile` |
| **Dialogs, sheets, and alerts** | `AlertDialog`, `ModalBottomSheet`, `ModalNavigationDrawer` | `.alert`, `.sheet`, `NavigationSplitView` | `<Dialog>`, `<Modal>`, `<Drawer>`, `Aether.alert(...)` | `AlertDialog`, `showModalBottomSheet`, `Drawer` |
| **Tables** | `Table`, `TableRow`, `TableCell` (`Modifier.colSpan`, `tableScope`) | `Grid`, `GridRow` | `<table>`, `<thead>`, `<tbody>`, `<tr>`, `<th>`, `<td>` | `DataTable`, `Table`, `TableRow` |

Key layout differences across platforms:

*   **`Box` alignment (`AE1080`)**: `Box` compiles to a single-cell overlay
    grid. Align children with `justifyItems` and `alignItems` (or Compose
    `contentAlignment`), not `justifyContent` or `alignContent`.
*   **Fixed-height scroll rows (`AE1081`)**: `ScrollView` `itemHeight` sets a
    fixed row size along the scroll axis unless a direct child overrides its own
    height (or width on horizontal lists).
*   **Text children and list keys (`AE1012`, `AE1037`)**: Pass text as children
    (`<Text>Label</Text>`), not as a `text=` prop (`AE1012`). Provide a stable
    `key` on repeated `.map(...)` elements (`AE1037`).
*   **Static visibility options (`AE1088`)**: Viewport tracking attributes
    (`visibleRatio`, `exitRatio`, `dwellMs`, `once`, `visibilityGroup`) compile
    to static action fields rather than runtime bindings.

## Streaming and deferred subtrees (`Suspense` and `LazyView`)

*   **`Suspense`**: Displays its `fallback` subtree (`Fallback {}` in Compose,
    `fallback:` in SwiftUI and JSX) while nested async queries, `<LazyView>`
    routes, or `<McpApp>` frames load.
*   **`LazyView`**: Fetches and mounts another route (`src` or `lazyTargetUrl`)
    once it comes within one viewport of the screen (`loading="lazy"`, default)
    or immediately on mount (`loading="eager"`). Reserve placeholder space with
    `minHeight` to avoid layout shifts.
*   **Reactive `LazyView` targets**: `src` accepts a reactive expression (such
    as ``src={`/flights/${tab}`}``). When the URL changes, Aether cancels any
    in-flight load, keeps the previous subtree visible until the new route is
    ready, tears down the old subtree's lifecycle scopes, and trips the nearest
    `<ErrorBoundary>` on failure. Targets are restricted to same-origin routes
    and `SECURITY_SAFE_URL`.
*   **`SubtreeTemplate`**: Declares a reusable `templateId` subtree instantiated
    across repeated rows without duplicating wire nodes.

## Icons, Material Symbols, and custom SVGs

Aether resolves icons statically so mobile bundles ship only referenced glyphs:

*   **Catalog icons (`150` semantic names)**: Names such as `home`, `search`,
    `favorite`, and `settings` render as native SF Symbols on iOS and Material
    Symbols on Android, Web, and Flutter. Unknown unprefixed names warn with
    `AE1093`.
*   **Material Symbols (`~2,500+` glyphs)**: Reference any glyph with
    `material:<name>` in JSX (`<Icon name="material:rocket_launch" size={20}/>`)
    and SwiftUI (`Image(systemName: "material:rocket_launch")`),
    `Icons.Default.<Name>` in Compose, or `Symbols.<name>` in Flutter. Typos
    fail with edit-distance suggestions (`AE1102`).
*   **Custom brand SVGs**: Register SVG files under `icons.custom.entries` in
    `aether_app_config.json` and reference them by key (`<Icon name="brand"/>`).
*   **Static icon rules**: Corner style is app-wide via the `icon-style.family`
    token rather than per-icon `Icons.Rounded.*` (`AE1094`). `fill` (`"outline"`
    or `"filled"`) must be a static literal (`AE1092`), bitmap assets belong in
    `<Image>` (`AE1095`, `AE1096`), and unbounded runtime icon strings warn with
    `AE1103` unless allowlisted in `icons.material.include`.

## Gestures, rate limiting, and delayed actions

*   **Supported triggers**: `onClick` (`onPress`, `onTap`), `onLongPress`,
    `onDoubleTap`, `onAppear`, `onDisappear`, `onDragStart`, `onDragMove`,
    `onDragEnd`, and declarative drag-and-drop (`draggable`, `dragData`,
    `onDrop`). String event handlers fail (`AE1011`), desktop-only pointer hover
    handlers warn on mobile (`AE1014`), and multiple unmerged `onDragEnd`
    handlers on one node warn with `AE2114`.
*   **Drag physics, pinch, and rotate**: A drag bound to state
    (`onDrag={(dx) => setX(dx)}`) can take `dragBounds={{ minX: -600, maxX: 0 }}`
    (past a limit it rubber-bands on Apple platforms and clamps elsewhere, or
    set `behavior: 'clamp' | 'rubberBand'`), `snapPointsX={[0, -300, -600]}` /
    `snapPointsY` (or percentages of the node's own size, measured when the
    drag starts: `snapPointsX={['0%', '-50%', '-100%']}`),
    `snapIndexKey="page"`, and `releaseSpring="spring(snappy)"`.
    On release the value flings with the platform's own decay and springs to
    the nearest snap point; `$event.snapIndex` reaches `onDragEnd`.
    `onPinch={(s) => setScale(s)}` (with `minScale` / `maxScale`) and
    `onRotate={(deg) => setAngle(deg)}` bind two-finger gestures. Compose
    lowers `detectTransformGestures`, `transformable`, and
    `Modifier.dragBounds` / `snapPoints` / `releaseSpring`; SwiftUI lowers
    `MagnifyGesture`, `RotateGesture`, and `.dragBounds` / `.snapPoints` /
    `.releaseSpring`; Flutter lowers `GestureDetector(onScaleUpdate:)` and
    `DragPhysics`. Malformed values are `AE1067`.
*   **Pinch and rotate limits**: past `minScale` / `maxScale` or
    `minRotation` / `maxRotation` the value rubber-bands and springs back when
    the fingers lift, as both platforms' photo viewers do
    (`transformBehavior="clamp"` stops at the limit). When the last finger
    lifts, `onPinchEnd` then `onRotateEnd` run once each with `$event.scale`,
    `rotation`, `focalX`, and `focalY` (the pointers' centroid). Compose's `anchoredDraggable` lowers to snap
    points and an index key.
*   **Scroll-linked state**: `const y = useScrollOffset('feed')` (or
    `useScrollProgress`, 0 to 1) reads the offset of the scroll view with
    `id="feed"`, written once per frame while it scrolls and clamped to its
    scrollable extent. Drive only paint-only properties from it, such as a
    fading or shrinking header (`style={{ opacity: 1 - y / 200 }}`); a size,
    position, text, class, or bound flag that reads it is `AE1106`. In RTL
    a horizontal scroll reports its logical offset (0 at the right edge). Compose lowers
    `rememberScrollState()` with `Modifier.verticalScroll(state)` (read
    `state.value`), SwiftUI `.onScrollGeometryChange(for:of:action:)`, and
    Flutter a `ScrollController` listener that copies `controller.offset` into
    state.
*   **Collapsing header**: `<CollapsingHeader variant="large" leading>` around an
    `<AppBar>` (an optional leading navigation icon when `leading` is set, then
    the title and actions) and a `<ScrollView>` draws each platform's own
    collapsing app bar: Material 3's large, medium, or small top app bar on
    Android, Flutter, and the web, and native iOS `.navigationTitle` +
    `.toolbar` (or iOS large-title metrics outside `NavigationStack`) on Apple
    platforms. `behavior` is `exitUntilCollapsed` (the default; it shrinks to
    the toolbar row), `enterAlways` (it comes back on any reverse scroll), or
    `pinned`; `snap={false}` stops it settling to the nearer end.
    `useCollapsedFraction('id')` is two-way: it reads how far it has collapsed
    (0 to 1) for paint-only effects, and writing `0` or `1` expands or collapses
    the header with the platform's own animation. Compose lowers a
    `LargeTopAppBar` (`navigationIcon`, `title`, `actions`) with a
    `TopAppBarDefaults` scroll behavior, SwiftUI a large `.navigationTitle`
    over a `ScrollView`, and Flutter a `SliverAppBar.large` in a
    `CustomScrollView`.
*   **Scroll transitions**: `scrollTransition={{ opacity: 0.3, scale: 0.75 }}`
    on an element inside a `<ScrollView>` fades and shrinks it as it leaves
    the viewport at either edge, tracking the scroll; `{{ leading: {...},
    trailing: {...} }}` sets each edge (`offsetX`, `offsetY` in dp and
    `rotation` in degrees too). With reduced motion only the opacity
    changes. SwiftUI's `.scrollTransition { content, phase in ... }` lowers
    to it; on the web it runs as a CSS view-timeline animation where the
    browser supports one. On the web, opacity and transform that read a
    single scroll-linked value also run as scroll-driven CSS animations,
    off the main thread, where supported.
*   **Bottom-sheet detents**: `<BottomSheet open={open} detents={[0.25, 0.5, 1]}
    detentKey="sheetDetent" backgroundInteractionUpTo={0}>` (or
    `<Dialog presentation="bottomSheet">`) snaps across fractions in `(0, 1]`,
    `"300dp"` heights, or `"fit"` (`fit_content`). `detentKey` is two-way
    (0-based active detent index); `dragIndicator` defaults to platform
    convention (iOS on 2+ detents, Material always); and
    `backgroundInteractionUpTo` keeps the backdrop interactive up through the
    named detent index. SwiftUI's `.presentationDetents([...])` and
    `.presentationDragIndicator(...)` lower directly to these fields.
*   **Dual-thumb range slider**: `<Slider inputStateKey="minPrice"
    rangeEndKey="maxPrice" min={0} max={100} step={5} minDistance={10} />`
    renders two thumbs on one track (Material 3 `RangeSlider` on Android, a
    custom two-thumb slider with per-thumb adjustable accessibility on iOS,
    `RangeSlider` on Flutter, and paired `<input type="range">` controls on the
    web), reusing `min`, `max`, `step`, tick, and haptic settings.
*   **Rate limiting and delays**: Rate-limit high-frequency events or chain
    timed transitions natively without blocking the UI thread using
    `Aether.debounce(ms, fn)`, `Aether.throttle(ms, fn)`, and
    `Aether.delayed(ms, fn)` (`debounce(fn, ms)`, `throttle(fn, ms)`, and
    `delayed(ms) { ... }` in Compose):

<!-- snippet: expr
const [query, setQuery] = useState("");
-->

```jsx
<Input
  placeholder="Search..."
  onChange={Aether.debounce(300, (e) => setQuery(e.target.value))}
/>
```

## Images, video, and audio

*   **`<Image>` and `<picture>`**: Supports `src`, `srcSet`, `alt`,
    `loading` (`"lazy"` or `"eager"`), `fetchPriority`, and `autoMirror`
    (`mirrorInRtl`) to flip directional icons automatically in RTL locales. On
    mobile, `<picture>` automatically skips `<source>` formats unsupported by
    the OS decoder (such as AVIF or JPEG XL); `<source>` attributes must be
    static strings (`AE1085`).
*   **`<Video>` and `<Audio>`**: Render native OS playback controls (`VideoView`
    and `MediaPlayer` on Android, `AVPlayer` on iOS, `<video>` and `<audio>` on
    Web, `VideoPlayer` on Flutter) with `poster`, `playsInline`, `preload`, and
    `recycler` (hardware decoder recycling in scrolling feeds).
*   **Adaptive streaming and media policy (`AE1097`, `AE2115`, `AE2116`)**:
    Baseline `<Video>` supports progressive MP4 and WebM; HLS (`.m3u8`), DASH
    (`.mpd`), and `<track>` subtitles require the media native view package
    (`AE2115`). `background`, `pip`, `remotePlayback`, and `mediaSession` object
    literals must be static (`AE1097`) and enabled under `media` in
    `aether_app_config.json` (`AE2116`).

## Transitions and springs

Property changes, entrances, and exits animate natively on every platform. Each
dialect's idiom lowers to the same transition tracks:

*   **Changes**: `style={{ transition: 'opacity 200ms ease-out, transform spring' }}`
    in JSX, a modifier reading `animateFloatAsState(..., animationSpec = ...)`
    in Compose, `.animation(_:value:)` in SwiftUI, or `AnimatedOpacity`,
    `AnimatedScale`, `AnimatedRotation`, `AnimatedSlide`, `AnimatedSize`, and
    `AnimatedContainer` (`duration:`, `curve:`) in Flutter. Opacity, transform,
    background color, text color (`color`, which also reaches the texts that
    inherit it; Compose `Text(color = animated)`, SwiftUI `.foregroundColor`
    with `.animation`, Flutter `AnimatedDefaultTextStyle`), width, and height
    animate per property; other properties use the node's duration. In
    SwiftUI, `withAnimation(.snappy) { expanded.toggle() }` animates the views
    in the same `View` whose `.opacity`, `.scaleEffect`, `.rotationEffect`,
    `.offset`, `.background`, or `.foregroundColor` reads `expanded` (directly
    or through a computed property).
*   **Entrances and exits**: `enterFrom={{ opacity: 0, transform: 'translateY(16px)' }}`
    and `exitTo={{ opacity: 0 }}` on a conditionally rendered JSX element,
    `AnimatedVisibility(enter = fadeIn() + slideInVertically(), exit = fadeOut())`
    in Compose, `.transition(.opacity)` (`.scale`, `.offset`, `.move(edge:)`,
    `.slide`, `.asymmetric(...)`) in SwiftUI, or `AnimatedSwitcher` in Flutter.
    Entrances also play on the screen's first paint. A percentage translate
    (`translateY(100%)`, Compose `slideInVertically { it }`, SwiftUI
    `.move(edge:)`) slides by that fraction of the node's own size.
*   **Springs**: `spring` is the platform's default spring (Material 3 on
    Android, SwiftUI's on iOS, and the visitor's OS on the web). Use
    `spring(snappy)`, `spring(bouncy)`, `spring(gentle)`, or
    `spring(<stiffness>, <damping>)` in CSS, `spring()`, `spring(dampingRatio,
    stiffness)`, and `MaterialTheme.motionScheme.*Spec()` in Compose, and
    `.smooth`, `.snappy`, `.bouncy`, `.spring(response:dampingFraction:)`, and
    `.interpolatingSpring(...)` in SwiftUI. Easing curves (`tween(easing =
    FastOutSlowInEasing)`, `.easeInOut(duration:)`, `Curves.fastOutSlowIn`)
    compile to exact cubic-beziers.
*   **Diagnostics**: A `transition` or `enterFrom` value no track can carry is
    `AE1067`. An animation spec, transition, or curve without a declarative
    equivalent (`keyframes`, `.repeatForever()`, a custom `Curve`) is an
    `AE2002` warning, and the value jumps to its target.

## SVG and 2D Canvas

*   **Declarative `<svg>`**: Supports vector shapes plus `<animate>` and
    `<animateTransform>` (authored as `<svg>` in JSX, `Canvas` with
    `rememberInfiniteTransition` in Compose, `TimelineView(.animation)` with
    `Canvas` in SwiftUI, or `CustomPaint` with `AnimationController` in
    Flutter). Runs without client scripting: browsers run native SMIL (paused
    offscreen and under `prefers-reduced-motion`), while mobile runtimes replay
    a compiled `AE2D` binary display list. Event-based `begin="click"` triggers
    are rejected (`AE1066`); each SVG caps at 256 animations and 32 group depth
    levels.
*   **Procedural `<canvas>`**: Draws immediate-mode 2D frames via `onDraw` in
    JSX (`<canvas width={300} height={120} onDraw={...} />`),
    `Canvas(animate = true)` in Compose, `ScriptCanvas(onDraw:)` in SwiftUI, or
    animated `CustomPaint` in Flutter. Set `animate`, `targetFps` (`30`, `60`,
    or `120`), and `watch` to control redraws.

## Agent tools (`useTool`) and `<McpApp>`

*   **`useTool(name, options)`**: Exposes screen actions or forms to agents
    across Web (WebMCP `document.modelContext`), Android (`AgentTools`, plus
    Android 16 AppFunctions when `"agent_tools"` sets
    `"android_app_functions": true`), iOS (`Intents.shared` and generated App
    Intents), and Flutter (`AgentToolBridge`):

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

    Keep tool and parameter names at 30 characters or fewer and descriptions at
    500 characters or fewer (`150` for parameters; `AE1098` hashes or truncates
    over-budget metadata, and `AE1100` flags invalid declarations). Tools return
    up to `1,500` characters (`256 KiB` max input JSON). On untrusted routes,
    `consequential: true` tools must link a `<form>` (`form: "<id>"`) without
    `autoSubmit` (`AE1099`) so the user confirms submission.

*   **`<McpApp>`**: Embeds a `ui://` MCP App resource (SEP-1865) inside
    `<Suspense>` and `<ErrorBoundary>`, negotiating native `format: "aether"`
    rendering for your own `export const mcpApp` screens or a sandboxed
    opaque-origin web frame for external HTML resources. See
    [Stream live A2UI surfaces](a2ui) and
    [Embed in Web](web#publish-a-screen-as-an-mcp-app).

## What's next

*   Embed custom platform widgets or sandboxed HTML in
    [Register native views](native_views).
*   Configure state scopes, entity caches, and server deltas in
    [State and data scopes](state).
*   Style components with W3C design tokens in
    [Design tokens and themes](theming).
