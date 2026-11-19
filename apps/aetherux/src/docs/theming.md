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
title: "Design tokens and theming"
layout: "default"
---

Aether uses a W3C-compliant design token architecture to manage colors, typography, shapes, spacing, and motion across Android, iOS, Web, Windows, and Flutter. The compiler translates your design tokens into native theme models on client runtimes and CSS custom properties on the web, and lets you map tokens exported from external design tools without manual file modifications.

## Design token architecture

Aether separates your brand token definitions from framework internals using two files in your application's `src/styles/` directory:

* `src/styles/tokens.json`: The design token dictionary that defines raw design values following the W3C Design Tokens Community Group (DTCG) format.
* `src/styles/tokens.map.json`: An alias mapping file that connects external design token paths to Aether system slots.

### W3C design token format

Token definitions use the standard `$type` and `$value` schema. You define mode variations, such as dark mode palettes, using the `modes` property:

```json
{
  "$schema": "https://aetherux.dev/schemas/tokens.v1.json",
  "sys": {
    "color": {
      "primary": {
        "$type": "color",
        "$value": "#4F46E5",
        "$description": "High-emphasis brand action color",
        "modes": {
          "dark": "#818CF8"
        }
      },
      "surface": {
        "$type": "color",
        "$value": "#FFFFFF",
        "modes": {
          "dark": "#18181B"
        }
      },
      "on-surface": {
        "$type": "color",
        "$value": "#18181B",
        "modes": {
          "dark": "#F4F4F5"
        }
      }
    },
    "shape": {
      "corner-small": { "$type": "dimension", "$value": 6 },
      "corner-medium": { "$type": "dimension", "$value": 12 },
      "corner-full": { "$type": "dimension", "$value": 9999 }
    },
    "spacing": {
      "xs": { "$type": "dimension", "$value": 4 },
      "sm": { "$type": "dimension", "$value": 8 },
      "md": { "$type": "dimension", "$value": 16 }
    },
    "motion": {
      "duration-normal": { "$type": "duration", "$value": "0.2s" },
      "easing-standard": { "$type": "cubicBezier", "$value": [0.4, 0.0, 0.2, 1.0] }
    }
  }
}
```

### High-contrast modes

Add `highContrast` (and optionally `highContrastDark`) to a color token's `modes` object to provide accessible high-contrast values. Aether applies these overrides automatically when the user enables increased contrast on their device (Android 14+ contrast settings, iOS Increase Contrast, `prefers-contrast: more` on the web, Windows `AccessibilitySettings.HighContrast`, and Flutter `MediaQueryData.highContrast`):

```json
"outline": {
  "$type": "color",
  "$value": "#CBD5E1",
  "modes": {
    "dark": "#3F3F46",
    "highContrast": "#000000",
    "highContrastDark": "#FFFFFF"
  }
}
```

The runtime resolves token values for each active theme and contrast combination in the following order:

| Active mode | Resolved value |
| :--- | :--- |
| Light | `$value` |
| Dark | `modes.dark`, or `$value` if omitted |
| Light, high contrast | `modes.highContrast`, or `$value` if omitted |
| Dark, high contrast | `modes.highContrastDark`, or `modes.highContrast` (if `modes.dark` is omitted), or `modes.dark`, or `$value` |

Prefer design tokens over `sys.theme` ternaries in style definitions. Tokens switch theme and contrast modes in a single paint pass, whereas inline ternaries require re-evaluation, ship every branch in the layout payload, and don't automatically adapt to high-contrast settings. The compiler emits diagnostic `AE1084` when it detects `sys.theme` ternaries inside `style` or `className` attributes. For non-style logic, expressions can read `sys.contrast` (`"more"` or `"normal"`). On the web, Aether sets `<html data-contrast="more|normal">` before first paint, and you can override it during testing with the `?contrast=more` or `?contrast=normal` query parameter.

### System token slots

Aether components reference standardized token slots (`color.*`, `space.*`, `radius.*`, `text.*`, and `shadow.*`) across platforms. The following table lists the primary system token slots and their generated CSS custom properties:

| Token path | Category | Description | Web CSS variable |
| :--- | :--- | :--- | :--- |
| `color.primary` | Color | Primary brand action color | `--color-primary` |
| `color.on-primary` | Color | Content color rendered on top of `color.primary` | `--color-on-primary` |
| `color.surface` | Color | Base container and background color | `--color-surface` |
| `color.on-surface` | Color | Primary text and icon color on surfaces | `--color-on-surface` |
| `color.on-surface-variant` | Color | Secondary text and muted icon color | `--color-on-surface-variant` |
| `color.border` | Color | Structural borders and dividers | `--color-border` |
| `radius.sm` | Shape | Small radius for inputs, chips, and checkboxes | `--radius-sm` |
| `radius.md` | Shape | Medium radius for cards and dialogs | `--radius-md` |
| `radius.full` | Shape | Pill radius for switches and segmented controls | `--radius-full` |
| `space.2` | Spacing | Compact element padding (8px) | `--space-2` |
| `space.4` | Spacing | Standard container padding (16px) | `--space-4` |
| `text.base` | Typography | Standard body font size (16px) | `--text-base` |
| `text.sm` | Typography | Compact body font size (14px) | `--text-sm` |
| `shadow.sm` | Elevation | Subtle container drop shadow | `--shadow-sm` |
| `shadow.md` | Elevation | Medium card and overlay drop shadow | `--shadow-md` |

## Configure token mappings

Design systems and third-party tools often use custom naming hierarchies. Instead of renaming tokens in your design tool exports, you can map external token paths to Aether system slots in `src/styles/tokens.map.json`.

### Map external design tokens

The following `tokens.map.json` file maps custom design system keys to Aether system token slots:

```json
{
  "$schema": "https://aetherux.dev/schemas/tokens.map.v1.json",
  "mappings": {
    "Global.Brand.Primary500": "color.primary",
    "Global.Brand.White": "color.on-primary",
    "Semantic.Light.Surface.Default": "color.surface",
    "Semantic.Light.Text.Primary": "color.on-surface",
    "Radius.Small": "radius.sm",
    "Radius.Medium": "radius.md",
    "Layout.Spacing.16": "space.4"
  }
}
```

During compilation, Aether reads `tokens.map.json` and resolves each slot from your `tokens.json` file. Any slot omitted from `tokens.map.json` falls back to its built-in default value.

### Import tokens from external tools

Follow these steps to import tokens from Figma (Tokens Studio), Style Dictionary, or Material Theme Builder:

1. Export your design tokens from your design tool as a JSON file.
2. Copy the exported file to `src/styles/tokens.json` in your Aether project.
3. Update `src/styles/tokens.map.json` to map your exported token paths to Aether system slots.
4. Run `bin/aether build` to generate updated theme files for all target platforms.

## Multiplatform theme outputs

When you run `bin/aether build`, the compiler resolves your token mappings and generates platform-specific theme artifacts:

```
src/styles/tokens.json + tokens.map.json
                  │
                  ▼
         bin/aether build
                  │
 ┌────────────────┼────────────────┬────────────────┐
 ▼                ▼                ▼                ▼
Android          iOS              Web             SDUI
AppTheme.kt  AppTheme.swift   tokens.css       tokens.json
```

* **Android (`AppTheme.kt`)**: Emits a Jetpack Compose `MaterialTheme` color scheme and typography configuration.
* **iOS (`AppTheme.swift`)**: Emits SwiftUI `Color` and token definitions that resolve light, dark, and high-contrast variations.
* **Web (`tokens.css`)**: Emits CSS custom properties with dark and high-contrast mode overrides into `dist/_aether/styles/tokens.css`.
* **Server-Driven UI (`tokens.json`)**: Emits compact JSON token bundles consumed by client engines for over-the-air (OTA) theme updates.

## Apply design tokens in layouts

You can reference design tokens in inline styles or modifiers across Compose,
SwiftUI, JSX, and Flutter:

\=== "Compose"

```kotlin
Column(
  modifier = Modifier
    .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
    .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp))
    .padding(16.dp),
  verticalArrangement = Arrangement.spacedBy(4.dp),
) {
  Text(
    "Adaptive theme card",
    color = MaterialTheme.colorScheme.onSurface,
    fontWeight = FontWeight.Bold,
    fontSize = 16.sp,
  )
  Text(
    "Styling updates automatically when switching light, dark, and high-contrast modes.",
    color = MaterialTheme.colorScheme.onSurfaceVariant,
    fontSize = 14.sp,
  )
}
```

\=== "SwiftUI"

```swift
VStack(alignment: .leading, spacing: 4) {
  Text("Adaptive theme card")
    .font(.system(size: 16, weight: .bold))
    .foregroundStyle(AetherTheme.colors.text)
  Text("Styling updates automatically when switching light, dark, and high-contrast modes.")
    .font(.system(size: 14))
    .foregroundStyle(AetherTheme.colors.textMuted)
}
.padding(16)
.background(AetherTheme.colors.surface)
.cornerRadius(12)
.border(AetherTheme.colors.border, width: 1)
```

=== "JSX"

```jsx
<VStack
  style={{
    backgroundColor: "var(--color-surface)",
    padding: "var(--space-4)",
    borderRadius: "var(--radius-md)",
    border: "1px solid var(--color-border)",
    gap: "var(--space-1)",
  }}
>
  <Text
    style={{
      color: "var(--color-on-surface)",
      fontWeight: "bold",
      fontSize: 16,
    }}
  >
    Adaptive theme card
  </Text>
  <Text
    style={{
      color: "var(--color-on-surface-variant)",
      fontSize: 14,
    }}
  >
    Styling updates automatically when switching light, dark, and high-contrast modes.
  </Text>
</VStack>
```

\=== "Flutter"

```dart
final colors = Theme.of(context).colorScheme;
Container(
  padding: const EdgeInsets.all(16),
  decoration: BoxDecoration(
    color: colors.surface,
    borderRadius: BorderRadius.circular(12),
    border: Border.all(color: colors.outline, width: 1),
  ),
  child: Column(
    spacing: 4,
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      Text(
        'Adaptive theme card',
        style: TextStyle(
          color: colors.onSurface,
          fontWeight: FontWeight.bold,
          fontSize: 16,
        ),
      ),
      Text(
        'Styling updates automatically when switching light, dark, and high-contrast modes.',
        style: TextStyle(
          color: colors.onSurfaceVariant,
          fontSize: 14,
        ),
      ),
    ],
  ),
)
```

## Author cross-platform CSS stylesheets

In addition to inline styles, you can author shared stylesheets using standard
CSS. Aether's CSS compiler translates these rules into native Jetpack Compose,
SwiftUI, and Flutter styling models, and scoped CSS on the web.

The following table summarizes the CSS selectors supported across all platforms:

| Selector type          | Syntax example           | Compilation behavior     |
| :--------------------- | :----------------------- | :----------------------- |
| **Class selectors**    | `.card { padding: 16px;  | Maps directly to native  |
:                        : }`                       : view styling for         :
:                        :                          : elements with a matching :
:                        :                          : `className`.             :
| **Compound class       | `.btn.primary {          | Merges styles for        |
: selectors**            : background\: #1a73e8; }` : elements that declare    :
:                        :                          : both classes             :
:                        :                          : (`className="btn         :
:                        :                          : primary"`).              :
| **Interaction states** | `.card:hover`,           | Compiles to native       |
:                        : `.btn\:active`,          : touch, focus, and        :
:                        : `input\:focus`           : pointer state handlers   :
:                        :                          : across Jetpack Compose,  :
:                        :                          : SwiftUI, Web, and        :
:                        :                          : Flutter.                 :
| **HTML tag selectors** | `button`, `input`,       | Targets matching Aether  |
:                        : `select`, `h1`–`h6`,     : component primitives and :
:                        : `p`, `a`, `table`        : typography elements.     :
| **Keyframes and        | `@keyframes spin { ...   | Compiles to Jetpack      |
: animations**           : }`, `.animate-spin`      : Compose, SwiftUI, and    :
:                        :                          : Flutter declarative      :
:                        :                          : animations.              :
| **Design token         | `var(--color-primary)`,  | Resolves dynamically to  |
: references**           : `var(--space-4)`         : active design tokens     :
:                        :                          : across light, dark, and  :
:                        :                          : high-contrast modes.     :

For details on mobile CSS selector constraints and compiler profiles, see [Compiler profiles and lean apps](compatibility).

## Theme your app with `theme.css`

Aether's own stylesheets give you structure and design tokens: layout, overlays,
accessibility, and the token roles that color each component variant. The look
of your controls comes from your app's theme, `src/styles/theme.css`:

| File                     | Layer    | Holds                                |
| :----------------------- | :------- | :----------------------------------- |
| `src/styles/tokens.json` | `tokens` | Your design tokens (colors, spacing, |
:                          :          : radii, type)                         :
| `src/styles/theme.css`   | `theme`  | Your component look: button sizes,   |
: (+ `theme.web.css`)      :          : field boxes, badge and chip shapes,  :
:                          :          : prose                                :
| `src/styles/global.css`  | `app`    | Your app's own classes and screens   |
: (+ `global.web.css`)     :          :                                      :

The bundler finds `theme.css` by convention, next to `global.css`, and compiles
it into the `theme` layer on Android, iOS, Flutter, and the web
(`@layer components, theme, app`). A theme rule overrides the framework's
structure, and any `global.css` rule overrides the theme, whatever their
specificity. `bin/aether init` copies Aether's default theme
(`core/styles/aether-theme.css`) into new apps; edit it, replace it, or delete
it. Without a `theme.css`, controls keep their platform's own look (Material 3
on Android, SwiftUI on iOS, the browser's on the web).

A markdown docs site's shell follows the same split: its structure (bars,
rails, scrolling, breakpoints) is in `components`, and its look is in `theme`,
after your theme's rules, so your button and field sizes don't resize the
shell's own controls. Restyle the shell from `global.css`.

### Restyle variants through tokens

A component variant is a token role, not a look: `.ae-button-primary` reads
`--button-primary-bg`, `--button-primary-fg`, and `--button-primary-border`,
which fall back to the semantic colors (`--color-primary`,
`--color-on-primary`). Destructive buttons fall back to `--color-error` and
`--color-on-error`, badges read `--badge-<variant>-*`, and chips read
`--chip-<variant>-*`. Android, iOS, and Flutter draw the same variants from the
same semantic tokens, so you rebrand every platform by changing them in
`tokens.json`:

```json
{
  "color": {
    "primary": { "$type": "color", "$value": "#7C3AED", "modes": { "dark": "#A78BFA" } },
    "error": { "$type": "color", "$value": "#E11D48", "modes": { "dark": "#FB7185" } }
  }
}
```

To give one variant its own color without changing the semantic palette, define
its role tokens in `tokens.json`. Every platform reads them: web through the
`var(--button-secondary-bg, ...)` fallback chain, and Android, iOS, and Flutter
when they draw the variant.

```json
{
  "button": {
    "secondary": {
      "bg": { "$type": "color", "$value": "#EDE9FE", "modes": { "dark": "#2E1065" } },
      "fg": { "$type": "color", "$value": "#5B21B6", "modes": { "dark": "#DDD6FE" } }
    }
  }
}
```

Don't color a variant class in `theme.css` or `global.css`
(`.ae-button-secondary { background-color: ... }`): only web reads that rule.
The compiler warns about it (`AE5009`) and names the role token to define
instead.

## Bundle your own fonts

By default, text draws with each platform's system font (Roboto on Android, SF
Pro on iOS, `system-ui` on the web, and the platform default font on Flutter).
To use your brand font on every platform, declare it with a standard
`@font-face` rule in one of your global stylesheets and name it first in the
`font.sans` (or `font.mono`) design token:

```css
/* src/styles/app.css (listed in app_styles.global_styles) */
@font-face {
  font-family: "Brand Sans";
  src: url("../fonts/BrandSans.woff2") format("woff2"),
       url("../fonts/BrandSans-Regular.ttf") format("truetype");
  font-weight: 400;
}
@font-face {
  font-family: "Brand Sans";
  src: url("../fonts/BrandSans-Bold.ttf") format("truetype");
  font-weight: 700;
}
```

```json
{ "font": { "sans": { "$type": "fontFamily", "$value": "'Brand Sans', system-ui, sans-serif" } } }
```

`bin/aether build` serves the files to the web (the rule's URLs are rewritten to
the app root), lists every face in the native design tokens, and copies the
files to `dist/_aether/bundles/aether_fonts/`. Package that folder as the
Android `assets/aether_fonts/` directory and as an `aether_fonts` folder in your
iOS app's bundle resources; the SDKs register the faces on launch. Text that
names a bundled family (`font-family: "Brand Display"`) draws with it, and text
that would draw with the system font draws with the `font.sans` family instead,
on the platform text stack and the FastText fast path alike. Weights the rules
do not declare match as CSS does (the nearest heavier or lighter face,
synthesized bold above them); a variable face declares its range
(`font-weight: 100 900`).

Native clients load TrueType or OpenType files only: list a `.ttf` / `.otf`
source next to any WOFF2 one. To load the files from somewhere else, set
`AetherFonts.fontFileResolver` (Android and iOS).

## Configure app icon and vector icon assets

`aether_app_config.json` separates your application's brand mark from in-page UI
vector icons:

*   **`app_icon`**: Your app's launcher icon, web favicon, PWA icon, and docs
    header fallback (`src/assets/app_icon.svg` or an inline glyph; top-level
    `"icon"` remains accepted as a deprecated alias).
*   **`icons`**: Compile-time vector icon configuration for Material Symbols and
    custom SVG brand icons across Android, iOS, Web, and Flutter.

```json
{
  "name": "Acme",
  "app_icon": "src/assets/app_icon.svg",
  "icons": {
    "material": {
      "include": ["rocket_launch", "bolt"]
    },
    "custom": {
      "dir": "src/icons",
      "entries": {
        "brand_mark": {
          "src": "src/icons/brand_mark.svg",
          "tint": "original",
          "mirror_rtl": false
        }
      },
      "overrides": {
        "search": {
          "src": "src/icons/brand_search.svg",
          "platforms": ["android", "web", "flutter"]
        }
      }
    }
  }
}
```

### Material Symbols (`material:<name>`)

In addition to the 150 cross-platform catalog icons (which render native SF
Symbols on iOS and vector glyphs on Android, Web, and Flutter), screens can
reference any Material Symbol (`material:trending_up` in JSX and SwiftUI,
`Icons.Outlined.TrendingUp` in Compose, or `Icons.trending_up` in Flutter).
`bin/aether build` instances only the glyphs and `{fill, weight}` variants your
app uses—styled by your `icon-style.family` (`outlined`, `rounded`, or `sharp`)
and `icon-style.grade` design tokens—without shipping a multi-megabyte icon
font. Misspelled symbol names fail compilation with `AE1102` and a closest-match
suggestion.

When an icon name is chosen by an open-ended runtime expression (for example,
`<Icon name={row.icon} />`), list the runtime-reachable symbol names in
`icons.material.include`; otherwise the compiler emits `AE1103` (a warning in
`permissive` and `parity` profiles, blocking in `strict`). Finite conditional
branches (`active ? "favorite" : "favorite_border"`) are statically extracted
automatically with no `include` list required.

### Custom SVG icons

Drop `.svg` files into `src/icons/` (configured via `icons.custom.dir`) or
register per-icon entries in `icons.custom.entries` to use your own vector icons
by filename stem (`<Icon name="brand_mark" />` or
`<Icon name="app:brand_mark" />`):

*   **`"tint": "current"`** (default): Flattens monochrome fills and strokes to
    follow the icon node's foreground color across light, dark, and
    high-contrast themes.
*   **`"tint": "original"`**: Preserves multi-color solid fills and group/path
    opacities for brand marks while rejecting raster `<image>`, `<text>`,
    `<filter>`, and `<mask>` elements at build time.
*   **`icons.custom.overrides`**: Replaces built-in catalog icons on the listed
    `platforms` (defaulting to `["android", "web", "flutter"]` so iOS keeps
    native SF Symbols unless `"ios"` is listed explicitly).

Mobile SDKs load icons from the hashed `IconBundle` (`aether_icons.pb` /
`AetherIcons.pb`) with OTA delta updates, while web SSR inlines a single
deduplicated `<svg><symbol>` sprite per page with lazy JSON fallback for
client-side route transitions.
