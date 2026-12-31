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

<!-- disableFinding(LINK_RELATIVE_G3DOC) -->

# Known limitations

This document lists known gaps in Aether. Fixes for these gaps are deferred
until there's a real need.

## Motion

### Hover and pressed color changes

On Android, iOS, and Flutter, hover and pressed color changes animate, but they
don't count toward the node's `onTransitionComplete` batch. If an action needs
to run after a color transition completes, drive the color change from state
instead.

### Text color animation paths

On Flutter, text color doesn't animate inside `WidgetSpan` elements or editable
rich text. On iOS, animating text color falls back from the fast text renderer
for the duration of the animation, which looks the same but costs more to
render.

### `Crossfade` and `AnimatedContent` differences

Compose `Crossfade` and `AnimatedContent` with branched content differ from
Compose in four ways:

*   The branch that appears later in source order renders on top, whereas
    Compose always renders incoming content on top. This is visible only when
    incoming content slides over opaque outgoing content.
*   When an exit transition animates the same property as the enter transition,
    the exit uses the enter transition's timing.
*   A `transitionSpec` that selects different animations by direction always
    uses its first branch.
*   On Flutter, the container resizes to the incoming branch immediately.

### Interrupted CSS springs on the web

When a spring running as a CSS transition is interrupted mid-flight, it restarts
from zero velocity because CSS transitions can't express an initial velocity.
The JavaScript spring path and all native clients preserve velocity.

### `@starting-style`

CSS `@starting-style` rules are ignored. Use `enterFrom` and `exitTo` for entry
and exit animations.

## Gestures and scroll views

### Flutter collapsing headers

Aether draws Flutter collapsing headers directly using Material 3 dimensions and
behaviors rather than Flutter's `SliverAppBar`. Aether's scroll view manages its
own `ScrollController` for index scrolling, scroll-linked state, and scroll
triggers, which `CustomScrollView` can't share.

### iOS large titles for enter-always and pinned headers

Aether uses the native iOS navigation bar with a large title where UIKit
supports the behavior. The `ENTER_ALWAYS` and `PINNED` large-title modes fall
back to a drawn header because `UINavigationBar` doesn't support them.

### Fling projection on iOS and Flutter

Fling end positions on iOS and Flutter use Aether's shared projection formula
rather than platform helpers. The shared formula is within 0.08% of native
platform results.

### iOS scroll-linked state performance

Scroll views that write scroll-linked state keys render through the standard
SwiftUI path instead of the flat renderer. Behavior is identical, but rendering
cost is higher.

## Persistent storage

### Strings that spell JSON after a restart

On Android, iOS, and Flutter, `storage.*` values are saved as plain text. A
string that spells JSON, such as `"0"`, `"true"`, or `"[1,2]"`, stays a string
until the app restarts, then reads back as the number, boolean, or list. The web
saves JSON and keeps the type. Convert the value where it is read
(`String(value)`) if the type matters.

## Compiler coverage

The following table lists animation and gesture constructs that compile without
animating as written. Values jump to their target state instead, and the
compiler emits an `AE2002` warning where it can detect the unsupported form.

| Source | Unsupported construct | Alternative |
| :--- | :--- | :--- |
| Flutter | `AnimationController` driven from event handlers and `SpringSimulation` | Implicit animations such as `AnimatedContainer` and `AnimatedOpacity` |
| Compose | `updateTransition` | `animate*AsState`, `AnimatedVisibility`, and `AnimatedContent` |
| Compose, Flutter | Scroll transitions | Author in JSX (`scrollTransition`) or SwiftUI (`.scrollTransition`) |
| SwiftUI, Flutter | Snap points as a fraction of node size | Explicit dp snap points |
| Compose | Drag bounds on fraction-of-size anchors | Explicit dp anchors |
| SwiftUI | `withAnimation` reaching a child view through `let` or `@Binding`, or nested `withAnimation` blocks | Apply `.animation(_:value:)` directly on the child view |

### Constants changed by a top-level statement

A constant that a top-level statement changes (`CONFIG.size = 24;`) gets its
value when the screen's scripts load, not at build time:

*   Server-rendered HTML leaves it empty until then.
*   `style={CONFIG.box}` and `{...CONFIG.box}` report `AE1058`. Name the
    properties: `style={{ fontSize: CONFIG.box.fontSize }}`.
*   A helper that reads it, called with a list row's variable, reports `AE1058`.
    Read the constant in the row: `{x * CONFIG.scale}`.
*   A list or table whose items hold functions stays as declared, and the
    statement that changes it reports `AE1113`, even when only handlers read it.
*   A change made inside a function the statement calls, or through a second
    top-level name for the same object, is not seen: bindings show the declared
    value. Build the final value in the declaration instead.

## See also

*   [Dialect differences and lean mode](../apps/aetherux/src/docs/compatibility.md)
*   [Aether state and motion semantics](../conformance/STATE_SEMANTICS.md)
