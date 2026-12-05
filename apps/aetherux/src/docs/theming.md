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
title: "Design tokens and themes"
sidebar_title: "Design tokens and themes"
description: "W3C design tokens (tokens.json and tokens.map.json), light, dark, and high-contrast modes, theme.css layers, CSS rules, custom fonts, and vector icons."
layout: "default"
---

Aether compiles W3C Design Tokens (`src/styles/tokens.json`) and cross-platform
CSS (`src/styles/theme.css` and `global.css`) into native Compose, SwiftUI, and
Flutter theme models alongside CSS custom properties on the web.

## W3C design tokens and contrast modes

Define brand tokens in `src/styles/tokens.json` using `$type`, `$value`, and
optional `modes` (`dark`, `highContrast`, and `highContrastDark`):

```json
{
  "$schema": "https://aetherux.dev/schemas/tokens.v1.json",
  "color": {
    "primary": {
      "$type": "color",
      "$value": "#4F46E5",
      "modes": { "dark": "#818CF8" }
    },
    "surface": {
      "$type": "color",
      "$value": "#FFFFFF",
      "modes": { "dark": "#18181B" }
    },
    "border": {
      "$type": "color",
      "$value": "#CBD5E1",
      "modes": {
        "dark": "#3F3F46",
        "highContrast": "#000000",
        "highContrastDark": "#FFFFFF"
      }
    }
  }
}
```

*   **Contrast and theme resolution**: Clients switch light, dark, and
    high-contrast values (Android 14 contrast settings, iOS Increase Contrast,
    web `prefers-contrast: more` or `?contrast=more`, and Flutter
    `MediaQueryData.highContrast`) in one paint pass. Avoid `sys.theme`
    ternaries inside `style` or `className` (`AE1084`) or hardcoded color
    literals where tokens fit (`AE1030`); audit findings `AE6203`, `AE6301`,
    and `AE6302` check WCAG AA contrast and golden color parity.
*   **External token aliases (`tokens.map.json`)**: Map Tokens Studio or Style
    Dictionary paths to Aether slots (`color.primary`, `color.on-primary`,
    `color.surface`, `color.on-surface`, `color.on-surface-variant`,
    `color.border`, `radius.sm`, `radius.md`, `radius.full`, `space.2`,
    `space.4`, `text.base`, `text.sm`, `shadow.sm`, `shadow.md`) without
    renaming exported keys (`AE5008` flags unknown token references):

```json
{
  "$schema": "https://aetherux.dev/schemas/tokens.map.v1.json",
  "mappings": {
    "Global.Brand.Primary500": "color.primary",
    "Semantic.Light.Surface.Default": "color.surface",
    "Radius.Medium": "radius.md"
  }
}
```

Running `aether build` generates `AppTheme.kt` (Android), `AppTheme.swift`
(iOS), `dist/_aether/styles/tokens.css` (Web), and OTA token bundles.

## Stylesheet layers and variant role tokens

Aether orders stylesheets across three cascade layers
(`@layer components, theme, app`):

| File | Layer | Purpose |
| :--- | :--- | :--- |
| `src/styles/tokens.json` | `tokens` | Semantic palette, spacing, radii, typography, and shadows. |
| `src/styles/theme.css` (+ `theme.web.css`) | `theme` | Component sizing, field boxes, badge and chip shapes, and prose defaults (delete `theme.css` to keep default platform control chrome). |
| `src/styles/global.css` (+ `global.web.css`) | `app` | App-specific utility and component classes; overrides `theme` regardless of specificity. |

Restyle component variants through role tokens in `tokens.json` (such as
`button.secondary.bg` and `button.secondary.fg`, `badge.<variant>.*`, or
`chip.<variant>.*`) so Android, iOS, Web, and Flutter all pick up the palette.
Setting colors directly on `.ae-button-*` classes in CSS restyles only the web
and emits warning `AE5009`.

## Cross-platform CSS rules and diagnostics

Shared `.css` files compile to native view modifiers and animations:

*   **Supported in shared `.css`**: Flat classes (`.card`), compound classes
    (`.btn.primary`), interaction states (`:hover`, `:active`, `:focus`), HTML
    tag selectors (`button`, `input`, `h1`–`h6`, `p`, `a`, `table`), token
    references (`var(--color-primary)`), and keyframe animations (`@keyframes`,
    `.animate-pulse`, `.animate-spin`, `.animate-ping`, `.animate-bounce`).
*   **Web-only rules (`.web.css`)**: Place combinators (`.card > h3`,
    `div .title`, `input + label`), pseudo-elements (`::before`, `::after`),
    structural pseudo-classes (`:nth-child`, `:has`), or CSS Grid templates in a
    sibling `.web.css` file. Using them in shared `.css` emits `AE5000` through
    `AE5005` and writes dropped rules to
    `dist/_aether/styles/styles.dropped.css`.
*   **Style binding diagnostics**: `AE1024` and `AE1048` flag web-only or
    untyped inline style properties dropped on mobile; `AE1067` and `AE1068`
    flag unsupported or approximated values (like `fit-content` or `clamp()`);
    `AE1077` flags passing a `StyleSheet.create` object to `className` instead
    of `style`; `AE5006` and `AE5007` warn when dynamic `className` expressions
    are unbounded or exceed the style-switch cap.

## Custom fonts and vector icon bundles

*   **Custom `@font-face` families**: Declare `@font-face` rules in a global
    stylesheet (include a `.ttf` or `.otf` source alongside `.woff2` for native
    clients) and reference the family in `tokens.json` (`font.sans` or
    `font.mono`). `aether build` stages font files into
    `dist/_aether/bundles/aether_fonts/` for Android (`assets/aether_fonts/`)
    and iOS bundle registration (customizable via
    `AetherFonts.fontFileResolver`).
*   **App launcher icon and custom SVGs**: Set `"app_icon"` in
    `aether_app_config.json` for launcher icons and favicons, and configure
    in-page vector icons under `"icons"`:

```json
{
  "app_icon": "src/assets/app_icon.svg",
  "icons": {
    "material": { "include": ["rocket_launch", "bolt"] },
    "custom": {
      "dir": "src/icons",
      "entries": {
        "brand_mark": { "src": "src/icons/brand_mark.svg", "tint": "original" }
      }
    }
  }
}
```

`"tint": "current"` (default) adapts monochrome SVGs to the foreground color,
while `"tint": "original"` preserves multi-color brand fills. See [UI extensions
and differences](components#icons-material-symbols-and-custom-svgs) for `AE1102`
and `AE1103` icon rules.

## What's next

*   Localize layouts and mirror RTL spacing in [Internationalization](i18n).
*   Check supported `@media` queries in
    [Dialect differences and lean mode](compatibility).
