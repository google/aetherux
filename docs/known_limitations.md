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

These are gaps we know about and chose not to fix yet. Usually the fix costs
more than the gap seems to matter. We track them here, not as GitHub issues.
If a user files an issue with a real need, we fix it then.

When a PR leaves a gap, add it here. When a PR fixes one, delete it.

## Motion

**Hover and pressed colors don't finish a transition batch.**
Android, iOS and Flutter animate these color changes, but they don't count
toward `onTransitionComplete`. Workaround: don't wait on
`onTransitionComplete` for a hover or pressed color. Change the color from
state instead.

**Some text doesn't animate its color.**
On Flutter: rich text inside `WidgetSpan`s, and editable rich text. On iOS,
animating text works but uses a slower renderer while it animates.

**Crossfade and AnimatedContent differ slightly from Compose.**
These come from Compose `Crossfade` and `AnimatedContent`:

*   The branch that comes later in the source is drawn on top. Compose always
    draws the new content on top. You only see this when new content slides
    over old content that isn't transparent.
*   If the exit and the enter animate the same property, the exit uses the
    enter's timing.
*   A `transitionSpec` that changes with direction always uses its first
    choice.
*   On Flutter, the box jumps to the new content's size.

**On the web, an interrupted CSS spring restarts from zero speed.**
CSS transitions can't start with a speed. The JavaScript spring path and the
native clients keep the speed.

**`@starting-style` is ignored.** Use `enterFrom` and `exitTo` instead.

## Gestures and scrolling

**Flutter's collapsing header is drawn by Aether, not `SliverAppBar`.**
It follows Material 3, but it isn't Flutter's widget. Aether's scroll view
needs its own `ScrollController`, and `CustomScrollView` can't share it.

**iOS can't use the native large title for every header behavior.**
`ENTER_ALWAYS` and `PINNED` headers are drawn by Aether, because
`UINavigationBar` doesn't support them.

**iOS and Flutter use Aether's formula to predict where a fling stops.**
It's within 0.08% of the platform's own result.

**On iOS, scroll views that write scroll-linked state render more slowly.**
They can't use the fast flat renderer. They look and behave the same.

## Compiler coverage

These compile, but the value jumps instead of animating. Where the compiler
can tell, it shows an `AE2002` warning.

| Source | Not supported | Use instead |
| :--- | :--- | :--- |
| Flutter | `AnimationController` started from event handlers; `SpringSimulation` | Implicit animations like `AnimatedContainer` |
| Compose | `updateTransition` | `animate*AsState`, `AnimatedVisibility`, `AnimatedContent` |
| Compose, Flutter | Scroll transitions | Write them in JSX or SwiftUI |
| SwiftUI, Flutter | Snap points as a fraction of the size | dp snap points |
| Compose | Drags anchored to a fraction of the size have no bounds | dp anchors |
| SwiftUI | `withAnimation` that reaches a child view through `let` or `@Binding`, or is nested | `.animation(_:value:)` on the child |

## See also

*   [Dialect differences](../apps/aetherux/src/docs/compatibility.md): what
    each source language supports.
*   [`STATE_SEMANTICS.md`](../conformance/STATE_SEMANTICS.md): how motion,
    gestures and scrolling are supposed to work.
