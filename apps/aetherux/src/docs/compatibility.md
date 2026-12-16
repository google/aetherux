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
title: "Dialect differences and lean mode"
sidebar_title: "Dialect differences and lean mode"
description: "Standalone vs. runtime import rules, compiler profiles, lean scripting-disabled builds, and supported Compose, SwiftUI, JSX, and Flutter constructs."
layout: "default"
---

Aether compiles the declarative UI subset of Jetpack Compose, SwiftUI, JSX, and
Flutter in pure Rust to one native layout protocol. Use this reference to check
import rules for standalone verification versus Aether runtime apps, configure
compiler profiles and lean mobile builds, and review lowered language features.
For A2UI v1.0 and A2UI Express, see [Stream live A2UI surfaces](a2ui).

## Standalone verification vs. Aether runtime imports

How you write imports depends on whether the file runs in an existing app
without the Aether runtime or compiles into an Aether bundle:

| Mode | Import and extension rules | Diagnostics |
| :--- | :--- | :--- |
| **Standalone verification** (`--standalone` or `standalone: true`) | Keep normal framework imports (`import React, { useState } from "react"`, `import SwiftUI`, `androidx.compose.*`, `package:flutter/material.dart`). Don't use `@Screen`, `AetherTheme`, `Color(hex:)`, or unimported JSX globals. | Flags Aether-only constructs as `AE2119` with the standard framework idiom; suppresses `AE1093` and `AE6001` through `AE6003`. |
| **Aether runtime** (embedded `AetherHost` or standalone Aether app) | Compose, SwiftUI, and Flutter use standard UI imports. **JSX uses zero imports by default**: hooks (`useState`, `useMemo`, `useCallback`, `useRouter`, `useSession`, `useStorage`, `useQuery`, `useEntity`, `useTranslation`, `useTool`) and primitives (`<VStack>`, `<HStack>`, `<Box>`, `<Text>`, `<Button>`, `<Icon>`, `<McpApp>`) are ambient globals (`ambient.d.ts`). | Redundant `'react'` or `'aetherux'` imports emit `AE1032`. Migration shims for `'react-router-dom'`, `'react-i18next'`, `'clsx'`, and `'lucide-react'` are accepted; arbitrary npm UI packages emit `AE1004`. |

## Compiler profiles

Set `compiler.profile` in `aether_app_config.json` (or pass `--profile` to
`aether build`) to control diagnostic thresholds:

```json
{
  "compiler": {
    "profile": "parity"
  }
}
```

| Profile | Behavior | When to use |
| :--- | :--- | :--- |
| **`permissive`** | Fails only on fatal syntax or configuration errors (`FATAL`). | Rapid local prototyping and exploratory refactors. |
| **`parity`** *(default)* | Fails on fatal and compilation errors (`total_errors > 0`); warnings pass. | Day-to-day feature development. |
| **`strict`** | Fails on any error or warning (`total_errors > 0` or `total_warnings > 0`). | Production release builds and CI gates. |

## Lean builds (`"scripting": "disabled"`)

By default, mobile runtimes embed the Boa JavaScript engine to run imperative
event closures and helper scripts. When your screens use only declarative UI,
CEL expressions, and built-in actions, disable scripting in
`aether_app_config.json` (or pass `aether build --scripting disabled`):

```json
{
  "scripting": "disabled"
}
```

Disabling scripting links the lean native core on Android, iOS, and Flutter,
saving `1.5 to 1.6 MB` compressed (`2.4 to 3.3 MB` total mobile delta):

*   **Declarative actions keep running**: `SetState`, `ToggleState`, `Navigate`,
    `Back`, `OpenUrl`, `ServerAction`, and `Parallel` execute natively on all
    platforms without JavaScript.
*   **Imperative closures are pruned (`AE2101`, `AE2102`)**: Handlers that
    can't lower to declarative AST commands are pruned (`AE2101`), and
    screen-level `script_module` helpers are omitted (`AE2102`). Both are errors
    under `parity` and `strict` so features aren't dropped silently.
*   **Route trust is orthogonal**: Untrusted routes outside
    `sandbox.trusted_routes` still run scripts when scripting is enabled,
    isolated inside Boa on mobile or a `null`-origin `<iframe>` on the web, and
    capped at eight commands per event trigger (`AE1040`).

## JSX HTML and attribute lowering

Standard HTML elements and ARIA attributes in JSX lower to multiplatform nodes
while keeping their semantic tags for web SSR:

| HTML or attribute | Lowered node or behavior | Notes |
| :--- | :--- | :--- |
| `<div>`, `<section>`, `<main>`, `<article>`, `<header>`, `<footer>`, `<nav>`, `<aside>`, `<form>` | `<Box>` (`<form>` sets `role="form"` and binds submit buttons) | Prefer semantic tags or `<VStack>` and `<HStack>`. |
| `<span>`, `<label>`, `<p>`, `<h1>`–`<h6>` | `<Text>` (`<h1>`–`<h6>` set `a11yHeadingLevel` `1` through `6`) | Preserves inline `<span>` vs. block `<p>` semantics on the web. |
| `<button>`, `<input>`, `<textarea>`, `<select>` | `<Button>`, `<Input>`, `<TextArea>`, `<Picker>`, `<Checkbox>`, `<RadioButton>`, `<DatePicker>` | Controlled `<Input value={x} onChange={...} />` lowers to native two-way state binding without a runtime closure. |
| `<a href>`, `<Link href>` | Interactive link (`Navigate` for app routes, `OpenUrl` for external URLs) | Combining `target="_blank"` with a `Navigate` handler emits `AE1075`. |
| `<img>`, `<picture>`, `<video>`, `<audio>` | `<Image>`, responsive image binding, `<Video>`, `<Audio>` | `<picture>` `<source>` attributes must be static strings (`AE1085`). See [UI extensions and differences](components). |
| `<iframe>` | `<HTML>` sandboxed web viewport | Preserves `src`, `srcDoc`, `params`, `sandbox`, and `title`. See [Register native views](native_views#embed-sandboxed-html-and-iframes). |
| `<svg>`, `<canvas>` | Vector `AE2D` display list or procedural `<Canvas>` | See [UI extensions and differences](components#svg-and-2d-canvas). |
| `<table>`, `<thead>`, `<tbody>`, `<tfoot>`, `<tr>`, `<th>`, `<td>` | Native table containers and cells (`colSpan`, `rowSpan`, `scope="col"` or `"row"`) | Invalid `scope` (`AE1045`) or span (`AE1046`) emits a diagnostic. |
| `aria-label`, `alt`, `role`, `aria-hidden`, `aria-description`, `aria-level` | `a11yLabel`, `a11yRole`, `a11yHidden`, `a11yHint`, `a11yHeadingLevel` | Maps to TalkBack, VoiceOver, ARIA, and Flutter `Semantics`. |
| `lang="..."` or `lang={...}` | Sets `language_tag` and scopes default formatter locale | Runtime formatter options inside a `lang` scope emit `AE2504`. |

Escape literal braces or TeX math in JSX text (`$x^{2}$`, `\frac{a}{b}`);
unescaped TeX braces emit `AE1101` (auto-repaired by `aether fix`).

## Hooks and component patterns

| Pattern | Compiler behavior | Constraints and diagnostics |
| :--- | :--- | :--- |
| `function Comp(p)` and `const Comp = (p) => ...` | Inlined across module and file boundaries with lexical scope capture and per-instance state | Declare components with `function` or `const` (never `let` or `var`, `AE1047`). Recursive components emit `AE1057`. |
| `React.memo(Comp)` and `forwardRef((p, ref) => ...)` | Unwrapped at compile time; `ref` binds the caller's `ref` prop | `useMemo` and `useCallback` also unwrap into reactive CEL bindings and AST actions. |
| Early-return `if` / `else` and `switch` | Synthesizes mutually exclusive `render_condition` branches; prunes dead static branches | Call all hooks before any early `return`; hooks after a guard or non-`const` body statements emit `AE1071`. |
| Rest props (`...rest`), JSX spread (`{...rest}`), and component props (`<IconSlot />`) | Expands statically known prop maps, merges `style` in source order, and inlines component-valued props | Unexpandable dynamic spreads emit `AE1070`; specifying `children` as both prop and nested child emits `AE1072`. |
| Static JSX lookup maps (`{VIEWS[tab] ?? <Fallback />}`) | Lowers `const` object or array tables of JSX elements to `render_condition` branches | Supports string and numeric keys, projections (`STEPS[i].panel`), and `??` or `\|\|` fallbacks. |
| `useEffect(fn, [])` and `useLayoutEffect(fn, [])` | Lowers empty-dependency effects to node `onAppear` and cleanup to `onDisappear` (`AE1027`) | Non-empty dependency arrays emit `AE1002`; hooks inside script modules emit `AE2107`. |

## Expressions, formatting, and responsive queries

Expressions compile to native CEL ASTs evaluated identically on Android, iOS,
Web, and Flutter:

*   **Collections and strings**: `.map`, `.filter`, `.flatMap`, `.reduce`,
    `.find`, `.findLast`, `.findIndex`, `.findLastIndex`, `.some`, and `.every`
    support destructuring and pure block bodies (`const`, `let`, `if`, `switch`,
    bounded loops, `return`). Array and object spreads (`[...a, b]`,
    `{ ...obj, [k]: v }`), `clsx` / `classnames`, static `Object.keys` /
    `values` / `entries`, `.join`, `.split`, `.padStart`, `.padEnd`, `.repeat`,
    `.at`, `.charAt`, `.indexOf`, `.concat`, `parseInt`, `parseFloat`, and
    `Number.*` predicates all compile to CEL. Multi-part `new Date(y, m, ...)`
    evaluates in UTC across platforms (`AE1079`).
*   **Locale-aware formatting**: `formatNumber`, `formatDateTime`,
    `formatRelativeTime`, `formatList`, `Intl.*` formatters, `.toLocaleString()`
    (disambiguated at compile time between `Date` and numeric receivers), and
    Kotlin `NumberFormat`, `DateFormat`, `RelativeDateTimeFormatter`,
    `ListFormatter`, and single-specifier `"%.2f".format(n)` lower to native
    `android.icu`, Apple Foundation, Web `Intl`, and Flutter `intl` calls.
*   **Responsive `@media` and `useMedia`**: Stylesheet `@media` rules support
    `min-width`, `max-width`, `min-height`, `max-height` (in `px`; `em` and
    `rem` emit `AE1055`), `orientation`, and `prefers-color-scheme` (web-only
    `hover` and `pointer` evaluate to `false` on mobile, `AE1054`). Use
    `useMedia(query)` only for conditional rendering—using it inside `style` or
    `className` emits `AE1086` (prefer `@media` rules instead).

## What's next

*   Check Aether-specific components, icons, media, and graphics in
    [UI extensions and differences](components).
*   Review CSS rules, animations, and `.web.css` files in
    [Design tokens and themes](theming).
*   Explore state scopes and CEL bindings in [State and data scopes](state).
