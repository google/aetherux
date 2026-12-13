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
title: "Known limitations"
sidebar_title: "Known limitations"
description: "Behavior Aether deliberately doesn't match yet, why, and what to do instead: motion, gestures, scroll views, and compiler coverage."
layout: "default"
---

Aether aims for platform-native behavior on every client, but a few cases
are knowingly left open: the fix costs more than the cases seem to need, or
it waits on a platform API. Each entry says what happens, why, and what to do
instead.

If one of these affects your app, [file an issue](https://github.com/google/aetherux/issues)
and say what you're building. A real use case is what moves an entry up.
When a limitation is fixed, its entry is removed from this page.

## Motion and transitions

### Hover and pressed color changes don't join the completion batch

**Clients:** Android, iOS, Flutter.

A color change from a hover or pressed state animates, but it doesn't count
toward the node's `onTransitionComplete` batch. A text with its own hover
color animates with its ancestor's color timing. Base color changes (from
state or a class change) join the batch normally.

**Instead:** don't chain an `onTransitionComplete` action on a hover or
pressed color change. Drive the change from state if something must run
after it.

### Some text paths don't animate color

**Clients:** Flutter, iOS.

On Flutter, text color doesn't animate in rich text's measuring path, inside
`WidgetSpan`s, or in editable rich text. On iOS, a text whose color is
animating leaves the fast text renderer for the length of the animation;
it looks the same but costs more.

**Instead:** for animated color, prefer plain text.

### Crossfade and AnimatedContent draw order and timing

**Source:** Compose `Crossfade` / `AnimatedContent` with branched content.

The outgoing and incoming branches overlap in a stacking box, but:

*   The branch later in source order draws on top. Compose draws the incoming
    content on top. This shows only when the new content slides over opaque
    old content.
*   An exit that animates the same property as the enter uses the enter's
    timing, so the default `AnimatedContent` spec cross-dissolves instead of
    fading out, then in.
*   A `transitionSpec` that picks animations by direction always uses its
    first branch.
*   On Flutter the box takes the new branch's size at once.

**Instead:** for slide-over transitions, give the branches transparent
backgrounds, or order the branches so the one that should end on top comes
later.

### Interrupted CSS transitions restart at zero velocity

**Clients:** web.

A spring that runs as a CSS transition and is interrupted mid-flight starts
again from rest. The JavaScript spring path, and every native client, keep
the velocity. CSS transitions can't express an initial velocity.

### `@starting-style` isn't supported

**Clients:** all, from CSS sources.

`@starting-style` rules are ignored. Entry animations come from `enterFrom`
(JSX) or the compiled source's enter transition.

**Instead:** use `enterFrom` and `exitTo`.

## Gestures and scroll views

### Flutter collapsing headers are drawn, not `SliverAppBar`

**Clients:** Flutter.

The collapsing header is drawn by Aether and follows Material 3 sizes and
behaviors, but it isn't Flutter's own `SliverAppBar`. Aether's scroll view
owns its `ScrollController` (for index scrolling, scroll-linked state and
triggers), which a `CustomScrollView` can't share.

### iOS large titles for enter-always and pinned headers

**Clients:** iOS.

A collapsing header uses the native navigation bar with a large title where
UIKit supports the behavior. The `ENTER_ALWAYS` and `PINNED` large-title
behaviors fall back to a drawn header, because `UINavigationBar` has neither.

### Fling projection uses one shared formula on iOS and Flutter

**Clients:** iOS, Flutter.

Where a fling ends is predicted with Aether's shared formula, not the
platform's own helper. It measures within 0.08% of native.

### Scroll views with scroll-linked state skip the iOS flat renderer

**Clients:** iOS.

A scroll view that writes scroll-linked state keys renders through the
regular SwiftUI path instead of the faster flat renderer. Behavior is the
same; only rendering cost differs.

## Compiler coverage

These constructs compile, but not to the motion or gesture you wrote: the
screen renders and the value jumps instead of animating. Where the compiler
can tell, it reports an `AE2002` warning.

| Source | Not lowered | Use instead |
| :--- | :--- | :--- |
| Flutter | `AnimationController` driven from event handlers, `SpringSimulation` (a repeating controller that drives a painter does lower) | Implicit animations (`AnimatedContainer`, `AnimatedOpacity`, ...) |
| Compose | `updateTransition` | `animate*AsState`, `AnimatedVisibility`, `AnimatedContent` |
| Compose, Flutter | Scroll transitions (no standard idiom to lower from) | Author in JSX (`scrollTransition`) or SwiftUI (`.scrollTransition`) |
| SwiftUI, Flutter | Snap points as a fraction of the node's size | JSX or Compose fraction anchors |
| Compose | Drags anchored to fractions of the node's size have no drag bounds | dp anchors, which bound the drag |
| SwiftUI | `withAnimation` reaching a child view through `let` / `@Binding`; nested `withAnimation` blocks; blocks that change no view property | `.animation(_:value:)` on the child, or keep the animated state in the view that renders it |

## What's next

*   See which constructs each source language supports in
    [Dialect differences and lean mode](compatibility).
*   Review animations and transitions in [Design tokens and themes](theming).
