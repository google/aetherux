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
title: "Temas y estilos"
sidebar_title: "Temas y estilos"
description: "Tokens de diseño del W3C (tokens.json y tokens.map.json), modos claro, oscuro y de alto contraste, capas de theme.css, reglas CSS, fuentes personalizadas e íconos vectoriales."
layout: "default"
---

Aether compila W3C Design Tokens (`src/styles/tokens.json`) y CSS
multiplataforma (`src/styles/theme.css` y `global.css`) en modelos de tema
nativos de Compose, SwiftUI y Flutter, junto con propiedades
personalizadas de CSS en la web.

## Tokens de diseño del W3C y modos de contraste

Define los tokens de marca en `src/styles/tokens.json` con `$type`,
`$value` y el campo opcional `modes` (`dark`, `highContrast` y
`highContrastDark`):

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

*   **Resolución de contraste y tema**: Los clientes alternan los valores
    claros, oscuros y de alto contraste (ajustes de contraste de Android
    14, Aumentar contraste en iOS, `prefers-contrast: more` o
    `?contrast=more` en la web y `MediaQueryData.highContrast` en Flutter)
    en una sola pasada de pintado. Evita operadores ternarios con
    `sys.theme` dentro de `style` o `className` (`AE1084`) y literales de
    color fijos donde correspondan tokens (`AE1030`); los hallazgos de
    auditoría `AE6203`, `AE6301` y `AE6302` verifican el contraste WCAG AA
    y la paridad cromática de referencia.
*   **Alias de tokens externos (`tokens.map.json`)**: Asigna rutas de
    Tokens Studio o Style Dictionary a ranuras de Aether (`color.primary`,
    `color.on-primary`, `color.surface`, `color.on-surface`,
    `color.on-surface-variant`, `color.border`, `radius.sm`, `radius.md`,
    `radius.full`, `space.2`, `space.4`, `text.base`, `text.sm`,
    `shadow.sm`, `shadow.md`) sin cambiar el nombre de las claves
    exportadas (`AE5008` marca referencias de tokens desconocidas):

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

Al ejecutar `aether build`, se generan `AppTheme.kt` (Android),
`AppTheme.swift` (iOS), `dist/_aether/styles/tokens.css` (web) y paquetes
de tokens OTA.

## Capas de hojas de estilo y tokens de rol de variante

Aether ordena las hojas de estilo en tres capas de cascada
(`@layer components, theme, app`):

| Archivo | Capa | Propósito |
| :--- | :--- | :--- |
| `src/styles/tokens.json` | `tokens` | Paleta semántica, espaciado, radios de borde, tipografía y sombras. |
| `src/styles/theme.css` (+ `theme.web.css`) | `theme` | Tamaño de componentes, cuadros de campos, formas de insignias y chips, y valores predeterminados de texto corrido (elimina `theme.css` para conservar la apariencia predeterminada de los controles de la plataforma). |
| `src/styles/global.css` (+ `global.web.css`) | `app` | Clases de utilidad y de componentes específicas de la app; anula `theme` independientemente de la especificidad. |

Rediseña las variantes de los componentes mediante tokens de rol en
`tokens.json` (como `button.secondary.bg` y `button.secondary.fg`,
`badge.<variant>.*` o `chip.<variant>.*`) para que Android, iOS, la web y
Flutter adopten la paleta. Definir colores directamente en clases
`.ae-button-*` en CSS aplica el estilo solo en la web y emite la
advertencia `AE5009`.

## Reglas CSS multiplataforma y diagnósticos

Los archivos `.css` compartidos se compilan en modificadores de vista y
animaciones nativos:

*   **Admitido en `.css` compartido**: Clases planas (`.card`), clases
    compuestas (`.btn.primary`), estados de interacción (`:hover`,
    `:active`, `:focus`), selectores de etiquetas HTML (`button`, `input`,
    `h1`–`h6`, `p`, `a`, `table`), referencias a tokens
    (`var(--color-primary)`) y animaciones de fotogramas clave
    (`@keyframes`, `.animate-pulse`, `.animate-spin`, `.animate-ping`,
    `.animate-bounce`).
*   **Reglas exclusivas para la web (`.web.css`)**: Coloca combinadores
    (`.card > h3`, `div .title`, `input + label`), pseudoelementos
    (`::before`, `::after`), pseudoclases estructurales (`:nth-child`,
    `:has`) o plantillas de CSS Grid en un archivo `.web.css`
    complementario. Usarlos en un `.css` compartido emite de `AE5000` a
    `AE5005` y escribe las reglas descartadas en
    `dist/_aether/styles/styles.dropped.css`.
*   **Diagnósticos de vinculación de estilos**: `AE1024` y `AE1048` marcan
    propiedades de estilo en línea sin tipo o exclusivas de la web que se
    descartan en dispositivos móviles; `AE1067` y `AE1068` marcan valores
    no admitidos o aproximados (como `fit-content` o `clamp()`); `AE1077`
    marca pasar un objeto `StyleSheet.create` a `className` en lugar de
    `style`; `AE5006` y `AE5007` advierten cuando las expresiones
    dinámicas de `className` no están acotadas o superan el límite de
    conmutación de estilos.

## Fuentes personalizadas y paquetes de íconos vectoriales

*   **Familias `@font-face` personalizadas**: Declara reglas `@font-face`
    en una hoja de estilo global (incluye un origen `.ttf` o `.otf` junto
    con `.woff2` para clientes nativos) y referencia la familia en
    `tokens.json` (`font.sans` o `font.mono`). `aether build` prepara los
    archivos de fuentes en `dist/_aether/bundles/aether_fonts/` para
    Android (`assets/aether_fonts/`) y el registro del paquete de iOS
    (personalizable mediante `AetherFonts.fontFileResolver`).
*   **Ícono del lanzador de la app y SVG personalizados**: Configura
    `"app_icon"` en `aether_app_config.json` para los íconos del lanzador
    y favicons, y define los íconos vectoriales en página dentro de
    `"icons"`:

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

`"tint": "current"` (predeterminado) adapta los archivos SVG
monocromáticos al color de primer plano, mientras que
`"tint": "original"` conserva los rellenos multicolor de marca. Consulta
[Componentes y diseño](components#icons-material-symbols-and-custom-svgs)
para ver las reglas de íconos `AE1102` y `AE1103`.

## Siguientes pasos

*   Localiza diseños e invierte el espaciado RTL en
    [Internacionalización y RTL](i18n).
*   Revisa las consultas `@media` admitidas en
    [Diferencias entre dialectos y modo ligero](compatibility).
