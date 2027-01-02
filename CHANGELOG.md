<!--
  Copyright 2026 Google LLC

  Licensed under the Apache License, Version 2.0 (the "License");
  you may not use this file except in compliance with the License.
  You may obtain a copy of the License at

      http://www.apache.org/licenses/LICENSE-2.0

  Unless required by applicable law or agreed to in writing, software
  distributed under the License is distributed on an "AS IS" BASIS,
  WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
  See the License for the specific language governing permissions and
  limitations under the License.
-->

# Changelog

All notable changes to Aether are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and releases follow
[Semantic Versioning](https://semver.org/). When you push a `v*` tag, the
release workflow publishes the matching section (for example `## [1.0.0]`) as
the GitHub Release notes, so rename **Unreleased** to the version before
tagging.

## [Unreleased]

### Added

*   A native view package can compile the app's own files (scenes, levels) into
    assets staged with its view on web, Android, iOS and macOS: `asset_compilers`
    in its manifest (`native_views/README.md` §8.6).

*   A native view package can export hooks, helpers and types next to its
    component: its manifest's `module` is a TypeScript file that screens import
    from the package name (`native_views/README.md` §8.5).

*   A native view package can list the web runtime plugins it needs, such as
    `actions` for host functions: `web.plugins` in its manifest. Apps that use
    the package get them, unless their own `web.plugins` turns them off
    (`native_views/README.md` §8.8).

*   `aether_compiler_cli --emit-script` compiles a TypeScript module and its
    imports into one plain script.

*   `aether build --optimize-for size` builds smaller Android, iOS, macOS and
    Flutter apps whose scripts run slower. The default is `speed`. With Bazel,
    it's `--//build_defs:optimize_for=size`.

### Changed

*   `aether fit` scores each candidate about twice as fast, with the same
    scores.

*   Release builds of the Android and Flutter libraries with scripting are
    optimized for speed, without debug assertions and with link-time
    optimization. On iOS and macOS, debug assertions are off too.

### Fixed

*   Generated Swift App Intents escape tabs in tool titles and descriptions
    so the Swift compiler accepts them.

*   Generated Flutter agent-tool descriptors keep each tool's
    `untrustedContentHint`, `exposedTo`, form link and `autoSubmit`
    instead of resetting them to defaults.

*   Android AppFunctions compile when an agent tool or parameter description
    contains a wildcard such as `image/*` that starts a nested Kotlin comment.

*   Third-party native view packages reject `web.entry` and `web.assets` paths
    or symlinks that escape the package directory. Bazel builds, which link each
    input file elsewhere, still accept an app's own views.

*   Apps that use a first-party native view with `web.host_functions` (such as
    `@aether/three-live`) build again where the build system links each package
    file to its own directory.

*   Generated Android AppFunctions and iOS App Intents now pass tool parameters
    named `args` through to the tool without shadowing them.

*   `@media` rules on Android, iOS, and Flutter use the window's real size from the
    first frame. A tablet used to draw the phone layout first, then switch.

*   `display: none` hides an element on Android and iOS, including from an
    `@media` rule, as it does on web and Flutter. Before, both shells of a screen
    that shows one on desktop and another on phones were drawn.

*   Styles that worked on mobile web but not on Android and iOS now lay out the
    same: `position: fixed` inside any container, percentage insets
    (`left: 50%`), an absolute child of a `Box` stretched between its insets
    (Android), rows with `overflow-x: auto`, and column buttons. An absolute
    child of a padded stack is placed from the padding edge, as on web.

*   A horizontal `ScrollView` in a column with no height of its own is as tall
    as its content on Android and in the shared layout solver.

*   `aether logs --follow` now respects `--epoch`, including epoch zero.

*   `aether logs --level all` includes DEBUG entries in both buffered and
    streaming output.

## [0.2.0] - 2026-12-28

### Changed

*   `chart_live` npm packages (`chart-live`, `@aetherux/d3-live`,
    `mermaid-live`) and workspace crates are bumped to `0.2.0` alongside the
    Aether release, and the release workflow publishes them via GitHub OIDC
    Trusted Publishing.

*   Linux release binaries (`linux-x64` and `linux-arm64`) are built and
    smoke-tested on `ubuntu-24.04` (`glibc 2.39+`), and the published container
    image is now based on `ubuntu:24.04` with build-time and pre-push
    `docker run --rm` smoke tests. The MCP Registry publish step now waits for
    both `npm` and `container` jobs to succeed.

*   The Flutter compiler builds large screens several times faster. The output
    is unchanged.

*   **Breaking:** the SwiftUI client (and the React Native binding, which embeds
    it) requires iOS 18 / macOS 15, up from iOS 16 / macOS 13. The Flutter
    client keeps its own floor. The iOS 16–17 fallbacks are gone: collapsing
    headers always settle on the scroll phase (no 200 ms rest), pinch and
    rotate always attach through `UIGestureRecognizerRepresentable` (no
    window-level overlay that accepted touches by bounds), and scroll
    transitions, snapping and scroll start / end always use SwiftUI's own
    APIs. Behavior on iOS 18 is unchanged. Apps that compile the SDK sources
    (scaffolded Xcode projects, generated Swift packages, the React Native
    example) now target iOS 18.

*   The JSX compiler warns (`AE1049`) when a native view is given a bound prop
    its package manifest doesn't declare (`<ThreeLive selectedMesh={mesh} />`),
    as it already did for a literal value. Such a prop used to compile clean and
    do nothing. A `strict` build with one now fails.

*   `aether render` no longer copies a full-page clip mask for every draw inside
    a clip, so tall screens with many clipped items render several times faster.
    The output is unchanged.

### Added

*   `install.sh` now supports `linux-arm64` (`arm64` / `aarch64`) for both
    `full` and `mcp` flavors.

*   `Aether.share({ title, text, url, dialogTitle, files })` (`ShareParams.files` /
    `ShareFile`) now supports sharing raw bytes (`Uint8Array` / base64 / `data:`
    URL) and fetchable file URLs across Web (`navigator.share({ files })` with
    download fallback), Android Compose (`AetherShareFileProvider` `content://`
    URIs with `ACTION_SEND` / `ACTION_SEND_MULTIPLE`), iOS SwiftUI (temp file
    `URL`s and `UIImage`-backed "Save Image" items in `UIActivityViewController`),
    and Flutter (`ShareFilesHandler`), enforcing route trust, `UserActivation`,
    `allowedRpc` / `connectDomains`, filename sanitization, and size/cache caps.
    The Web `device` plugin also now supports `"lazy"` loading (default in the
    blank starter template), automatically preloaded by SSR on routes that use
    device APIs and shrinking the starter bundle to ~94.8 kB min.gz.

*   `<Dialog>` and `<Drawer>` now support `onOpenChange` and `onClose` handlers
    across Web, iOS, Android and Flutter. On dismiss, `onOpenChange` receives
    `false` (`$event.value`) and `onClose` runs. On a value-driven overlay
    (`open={a && b}`), declaring either handler makes it controlled (it closes
    when the handler updates state); without a handler, dismiss closes it
    locally.

*   The Compose compiler lowers `slideIn { IntOffset(x, y) }` / `slideOut { ... }`
    per axis (constants in px, multiples of the size's `width` / `height` as
    fractions) and accepts `it.div(k)` / `it.times(k)` slide offsets. A slide
    offset that mentions the size but isn't a constant multiple of it (such as
    `{ it + 8 }`) now warns (`AE2002`) instead of quietly sliding by 24 px.
*   A stylesheet class's `transition: none` (or a transition naming only
    untracked properties) overrides a lower class's transition on Android, iOS
    and Flutter, as in CSS.
*   Stylesheet class `transition`s (`.card { transition: background-color
    200ms, color 150ms }`) animate per property on Android, iOS and Flutter,
    including text color, through `StyleClass.animation` tracks.
*   SwiftUI: an `if` on a state a `withAnimation` block writes fades its views
    in and out (SwiftUI's default `.opacity`), or runs their own `.transition`,
    with the block's animation.
*   `transition: all 300ms` also writes a text color track, so text color (and
    the texts that inherit it) animates on Android, iOS and Flutter as on the
    web.
*   Size-relative entrance / exit slides (`AnimationTrack.enter_from_fraction` /
    `exit_to_fraction`; JSX `enterFrom={{ transform: 'translateY(100%)' }}`,
    Compose `slideInVertically { it }` and its default, SwiftUI
    `.move(edge:)` / `.slide` / `.push(from:)`) slide by a fraction of the
    node's own size from where it rests on every client, where they used to
    move 24 dp.
*   SwiftUI `withAnimation(animation) { ... }` animates the paint modifiers
    (`.opacity`, `.scaleEffect`, `.offset`, `.background`, ...) of the views
    that read the states the block writes, with the block's animation; it no
    longer warns `AE2002` unless the animation has no declarative equivalent.
    `withAnimation(.x, { ... })` (body as an argument) now runs its body.
*   Snap points as fractions of the dragged node's size
    (`snap_fractions_x` / `snap_fractions_y`; JSX `snapPointsX={['0%', '-50%']}`;
    Compose `updateAnchors(DraggableAnchors { K at size.width * k })`).
*   Text color transitions (`ANIMATED_PROPERTY_TEXT_COLOR`), which also reach
    the texts that inherit the color, as CSS `color` does: JSX
    `transition: 'color 200ms'` (and `all` with a spring), Compose
    `Text(color = c)` with `val c by animateColorAsState(...)`, SwiftUI
    `.foregroundColor` + `.animation`, Flutter `AnimatedDefaultTextStyle`.
    Background and text color changes join the `onTransitionComplete` batch
    on every client.
*   Compose `Crossfade` / `AnimatedContent` with branched content animate
    between branches: the branches overlap in a stacking `Box`, the new one
    enters and the old one exits (an exit animating the same property as the
    enter uses the enter's timing; the branch later in source order draws on
    top). Flutter `AnimatedCrossFade` fades the new child in; the outgoing
    child is removed at once.
*   Physics springs for declarative transitions (`SpringSpec` on
    `AnimationTrack.spring` and `AnimationConfig.spring`, STATE_SEMANTICS.md
    §30). Presets resolve per platform: Material 3 motion scheme springs on
    Android, SwiftUI springs on iOS, and the target platform's family on
    Flutter. A re-targeted spring keeps its velocity on Android, iOS, and
    Flutter.
*   `web.platform_style` (`"auto"` by default, or `"material"` / `"apple"`):
    web spring transitions follow the visitor's OS.
*   Compilers lower authored motion to transition tracks: inline CSS
    `transition` (including `spring`, `spring(snappy|bouncy|gentle|effects)`,
    and `spring(stiffness, damping[, mass])` timing functions) and
    `enterFrom` / `exitTo` mount and unmount endpoints in JSX/TSX; Compose
    `animate*AsState` specs, `animateContentSize`, and `AnimatedVisibility`;
    SwiftUI `.animation(_:value:)` and `.transition(...)`; Flutter implicit
    `Animated*` widgets and `AnimatedSwitcher`. Specs with no declarative
    equivalent warn with `AE2002`.
*   Gesture physics (`GestureConfig`, STATE_SEMANTICS.md §31): drag bounds
    that rubber-band on Apple platforms and clamp elsewhere, snap points that a
    release reaches with the platform's own fling decay and a spring
    (`release_spring`, `snap_index_key`, `$event.snapIndex`), and pinch /
    rotation keys with scale limits, on Android, iOS, Web, and Flutter. Authored
    as `dragBounds` / `snapPointsX|Y` / `onPinch` / `onRotate` in TSX,
    `detectTransformGestures` / `transformable` / `Modifier.snapPoints` in
    Compose, `MagnifyGesture` / `RotateGesture` / `.snapPoints` in SwiftUI, and
    `GestureDetector(onScaleUpdate:)` / `DragPhysics` in Flutter. `aether_sim`
    replays `fling`, `pinch`, and `rotate` steps with `--platform` /
    `--platform-style` physics.
*   Scroll-linked state (`UINode.scroll_offset_key` / `scroll_progress_key`,
    STATE_SEMANTICS.md §13): a scroll view writes its clamped offset and
    progress to state once per frame, never as an action, on Android, iOS,
    Web, and Flutter. Authored as `useScrollOffset` / `useScrollProgress` in
    TSX, `rememberScrollState()` + `verticalScroll` in Compose,
    `.onScrollGeometryChange` in SwiftUI, and a `ScrollController` listener in
    Flutter. Bindings that read it must be paint-only (`AE1106`). `aether_sim`
    replays `scroll <id> <offset> [<extent>]` steps.
*   Gestures polish (STATE_SEMANTICS.md §31): a drag's rubber band stretches
    over the node's measured size; pinch and rotation get limits
    (`min_rotation` / `max_rotation`) and `transform_behavior`, rubber-banding
    past them and springing back when the fingers lift by default (as both
    platforms' photo viewers do); when the last finger lifts `onPinchEnd` then
    `onRotateEnd` run once each with `$event.scale` / `rotation` / `focalX` /
    `focalY` (the pointers' centroid). iOS pinches and rotates through
    `UIPinchGestureRecognizer` / `UIRotationGestureRecognizer`, so the focal
    point is live on every supported version. Compose `anchoredDraggable`
    lowers to snap points and an index key, and Flutter `details.rotation` to
    the rotation key (writing that radians state anywhere else is `AE1107`).
*   Collapsing header (STATE_SEMANTICS.md §13): `UINode.collapsing_header`
    makes a header and the vertical scroll view after it a platform-native
    collapsing app bar: Material 3 `LargeTopAppBar` / `MediumTopAppBar` /
    `TopAppBar` with their scroll behaviors on Android, iOS large-title
    metrics, a Flutter header over the scroll view, and a sticky header that
    collapses without script on the web (Material 3 or iOS metrics per
    `platform_style`). Large / medium / small variants, exit-until-collapsed /
    enter-always / pinned behaviors, snap, and a collapsed-fraction state key
    for paint-only effects. Authored as `<CollapsingHeader>` +
    `useCollapsedFraction` (TSX), a `Scaffold` top app bar with a
    `TopAppBarDefaults` scroll behavior (Compose), a large
    `.navigationTitle` over a `ScrollView` (SwiftUI), or a `SliverAppBar` in a
    `CustomScrollView` (Flutter); a malformed one is `AE1108`. `aether_sim`
    `scroll` steps write the fraction.
*   Collapsing header completion (STATE_SEMANTICS.md §13): native iOS
    `.navigationTitle` + `.navigationBarTitleDisplayMode(.large)` + `.toolbar`
    bar when the collapsing-header container is a `NavigationStack` frame root
    with a text title; `CollapsingHeader.leading` slot across all four clients
    and compilers (Compose `navigationIcon`, SwiftUI leading `ToolbarItem`,
    Flutter `leading`, JSX `leading`); two-way `collapsed_fraction_key` (`0`
    expands, `1` collapses with platform animation); Flutter header colors from
    Aether theme tokens; headless overlay layout geometry in `computed_solve`;
    and Android `render_flags` gating for collapsing containers.
*   Bottom-sheet detents (STATE_SEMANTICS.md §32): `UINode.dialog_sheet_detents`
    (229, `SheetDetent` oneof `fraction` / `height_dp` / `fit_content`),
    two-way `dialog_sheet_detent_key` (230), `dialog_sheet_drag_indicator`
    (231, platform default: iOS 2+ detents, Material always), and
    `dialog_sheet_background_interaction_up_to` (232). Shared reference math
    (`common/src/sheet_detents.rs`) and vectors (`sheet_detent_vectors.json`)
    replayed across Rust, Android, iOS, Flutter, and Web; TSX (`detents`,
    `detentKey`, `dragIndicator`, `backgroundInteractionUpTo`) and SwiftUI
    (`.presentationDetents`, `.presentationDragIndicator`) compiler lowering.
*   Scroll transitions (STATE_SEMANTICS.md §13): `UINode.scroll_transition`
    interpolates a node's opacity, scale, offset and rotation by its phase at
    the edges of the enclosing scroll view's viewport (per-edge effects;
    opacity only with reduced motion). Android draws it in a draw-phase
    layer, iOS 17+ through SwiftUI's own `.scrollTransition`, Flutter at
    paint time from the scrollable's viewport, and the web as a CSS
    view-timeline animation where supported. Authored as
    `scrollTransition={{...}}` (TSX) or `.scrollTransition { content, phase
    in ... }` (SwiftUI); a malformed one is `AE1109`.
*   Scroll polish (STATE_SEMANTICS.md §13): Android lazy lists report
    scroll-linked offsets from measured row sizes cached per item key
    (`LAZY_OFFSET_VECTORS`) instead of a mean of the visible rows, and the web
    SSR renders opacity / transform that read one scroll-linked key as
    scroll-driven CSS animations (`animation-timeline`) where supported.
*   Dual-thumb range slider (STATE_SEMANTICS.md §33): `UINode.slider_range_end_key`
    (233) and `UINode.slider_min_distance` (234). Shared reference math
    (`common/src/range_slider.rs`) and vectors (`range_slider_vectors.json`)
    replayed across Rust, Android (Material 3 `RangeSlider`), iOS (custom
    two-thumb `AetherRangeSlider` with per-thumb adjustable accessibility),
    Flutter (`RangeSlider`), and Web (paired `<input type="range">` on one track);
    TSX `rangeEndKey` and `minDistance` attributes.

### Fixed

*   Hardened the Rust server, React Native, and FFI layers: confined workspace,
    static, studio, fallback, and route file access inside their root
    directories; validated the `Host` header in `sitemap.xml` and `robots.txt`;
    pinned source origin and hardened React Native cookies and redirects;
    cleared pending JNI exceptions on failure paths; preserved overflow handles
    and React state props across async route loads; caught panics in
    repeater/reveal FFI; fixed rotated edge order in
    `queryAetherLayoutInsets`; and propagated `isTrusted` to Flutter
    `evalSvgDisplayList`.

*   `aether inspect` no longer slows down quadratically on long mocks. The
    report is unchanged.

*   JSX: static values that were dropped without a diagnostic now apply. A style
    attribute on a primitive (`<Box marginTop={8}>`, `<Text fontWeight="700">`)
    is the same entry in `style`, and warns (`AE1067`) on a value its property
    can't carry. `<Slider value={0.5}>` reaches Android and iOS, a number from a
    module constant (`min={MIN}`) is read, and negative literals are kept in
    `options` and SVG attributes.
*   Android: a slider whose maximum is not above its minimum renders with the
    range iOS uses.
*   iOS, Android and Flutter: dismissing a dialog or drawer whose `open` is a
    literal or an expression (back, scrim tap, swipe, auto-dismiss) closes it,
    as a browser's `<dialog>` does. It stays closed until its value turns false
    and then true again. Before, a dismiss had no state key to write, so the
    overlay stayed open.
*   iOS and Android: a list row's control bound to its loop variable
    (`checked={item.done}`, `value={item.name}`, `src={item.url}`) renders the
    row's value. The bare read was treated as a state key named `item.done`;
    the clients now leave row-scoped bindings to the core.
*   A dialog or drawer whose `open` is a literal (`open={true}`) or an
    expression (`open={a && b}`) opens on iOS, Android and Flutter. The clients
    read the visible key as a state key's name, so they looked up a key named
    `"true"`, and an expression had no key at all. The core now writes the
    evaluated `open` value onto the visible key as `"true"`/`"false"`, and the
    clients read that as the value. An empty or null result closes it, and a
    targeted open command still opens it. `open={isOpen}` still writes `isOpen`
    on dismiss.
*   The core marks each binding that reads a list row's variables
    (`StateBinding.reads_row_scope`). iOS renders the core's value for those
    instead of evaluating them without the row, so a loop variable that shares
    a name with a state key, and a row dialog's `visible` expression, render the
    row's value.
*   A script handler in a list row (`onClick={() => select(thread.id)}`) can
    read its row's variables and `$event` on Android, iOS and Flutter. The
    clients now pass the action's row scope to the script engine, which binds
    each variable before the script runs; before, the variables were undefined.
*   On native clients a script handler's `event` carries the interaction's
    payload (`event.target.value`, `event.target.checked`, and the `$event`
    fields), as on the web; it was a stub with empty values.
*   iOS: a scroll view's `onEndReached` (infinite scroll) fires. iOS read only
    the deprecated `scroll_on_end_reached` string, which compiled screens no
    longer carry; it now runs the typed `onEndReached` action, with its row
    scope, debounce and `once`, as Android and Flutter do.
*   iOS: a text or background expression over a list row's variables
    (`thread.a ? thread.a : thread.b`) renders the row's value instead of
    `null`. The client can't resolve loop variables, so it keeps the value the
    core evaluated for the row.
*   Flutter `AnimatedContainer`, `AnimatedPadding`, `AnimatedAlign` and
    `AnimatedFractionallySizedBox` name the properties they animate instead of
    `all`, so the color of descendant texts no longer animates (Flutter's widgets
    don't animate it). An elastic or bounce curve on a property with no track
    keeps its duration with an overshooting ease-out.

## [0.1.0] - 2026-12-05

### Added

*   `@aetherux/mcp`: headless `aether_render`, `aether_validate`, `aether_fit`,
    `aether_fix`, `aether_sim`, and `aether_inspect` for Jetpack Compose,
    SwiftUI, React, and Flutter, with no Aether runtime required.
*   Pure-Rust compilers for Compose, SwiftUI, JSX, Flutter, A2UI, and Markdown.
*   `AetherHost` untrusted capability sandbox for Android, iOS, Web, Flutter,
    and React Native.
*   GitHub Actions CI for the web runtime (type check, specs, invariants, and
    size ratchets), Python release tooling, Rust crates through the standalone
    Bazel build, and the Android SDK.
*   The standalone Bazel build covers the whole repository: Rust, protocol
    buffers, web bundles, fonts, and Python on Linux; Kotlin libraries and
    Robolectric tests with the Android SDK; and Swift libraries and Apple tests
    on macOS.
*   Release workflow that builds `linux-x64`, `linux-arm64`, and `darwin-arm64`
    tarballs and `chart-live` binaries, smoke-tests each tarball, and publishes
    the GitHub Release and the container image.
*   Chart-Live on npm (`mermaid-live`, `d3-live`, `chart-live`) and crates.io
    (`mermaid-live`, `d3-live`, `chart-live-cli`, and their supporting crates),
    published with `@aetherux/mcp` by `tools/publish_packages.py`.
*   Standalone Bazel build with Bzlmod (`MODULE.bazel`).
*   `SECURITY.md`, `CODE_OF_CONDUCT.md`, issue and pull request templates,
    `CODEOWNERS`, Dependabot, CodeQL, and OpenSSF Scorecard.

[Unreleased]: https://github.com/google/aetherux/compare/v0.1.0...main
[0.1.0]: https://github.com/google/aetherux/releases/tag/v0.1.0
