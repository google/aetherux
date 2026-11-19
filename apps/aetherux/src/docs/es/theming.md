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
title: "Tokens de diseño y temas"
layout: "default"
---

Aether utiliza una arquitectura de tokens de diseño compatible con el W3C para gestionar colores, tipografía, formas, espaciado y movimiento en Android, iOS y la Web. El compilador traduce tus tokens de diseño a modelos de temas nativos en dispositivos móviles y propiedades personalizadas de CSS en la Web, y te permite asignar tokens exportados desde herramientas de diseño externas sin modificar archivos manualmente.

## Arquitectura de tokens de diseño

Aether separa las definiciones de tokens de tu marca de los detalles internos del framework mediante dos archivos en el directorio `src/styles/` de tu aplicación:

* `src/styles/tokens.json`: el diccionario de tokens de diseño que define los valores de diseño sin procesar siguiendo el formato del W3C Design Tokens Community Group (DTCG).
* `src/styles/tokens.map.json`: un archivo de asignación de alias que conecta rutas de tokens de diseño externos con las ranuras del sistema de Aether.

### Formato de tokens de diseño del W3C

Las definiciones de tokens utilizan el esquema estándar `$type` y `$value`. Las variaciones de modo, como las paletas del modo oscuro, se definen mediante la propiedad `modes`:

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

### Modos de alto contraste

Añade `highContrast` (y, opcionalmente, `highContrastDark`) al objeto `modes` de un token de color para proporcionar valores accesibles de alto contraste. Aether aplica estas modificaciones automáticamente cuando el usuario activa el aumento de contraste en su dispositivo (ajustes de contraste en Android 14+, Aumentar contraste en iOS o `prefers-contrast: more` en la Web):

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

El entorno de ejecución resuelve los valores de los tokens para cada combinación activa de tema y contraste en el siguiente orden:

| Modo activo | Valor resuelto |
| :--- | :--- |
| Claro | `$value` |
| Oscuro | `modes.dark`, o `$value` si se omite |
| Claro, alto contraste | `modes.highContrast`, o `$value` si se omite |
| Oscuro, alto contraste | `modes.highContrastDark`, o `modes.highContrast` (si se omite `modes.dark`), o `modes.dark`, o `$value` |

Prioriza los tokens de diseño frente a las expresiones ternarias con `sys.theme` en las definiciones de estilos. Los tokens cambian de modo de tema y contraste en una sola pasada de pintado, mientras que las expresiones ternarias en línea requieren una reevaluación, envían todas las ramas en la carga útil del diseño y no se adaptan automáticamente a los ajustes de alto contraste. El compilador emite el diagnóstico `AE1084` cuando detecta expresiones ternarias con `sys.theme` dentro de atributos `style` o `className`. Para la lógica que no sea de estilo, las expresiones pueden leer `sys.contrast` (`"more"` o `"normal"`). En la Web, Aether establece `<html data-contrast="more|normal">` antes del primer pintado, y puedes reemplazarlo durante las pruebas con el parámetro de consulta `?contrast=more` o `?contrast=normal`.

### Ranuras de tokens del sistema

Los componentes de Aether hacen referencia a ranuras de tokens estandarizadas (`color.*`, `space.*`, `radius.*`, `text.*` y `shadow.*`) en todas las plataformas. En la siguiente tabla se enumeran las principales ranuras de tokens del sistema y sus propiedades personalizadas de CSS generadas:

| Ruta del token | Categoría | Descripción | Variable CSS en la Web |
| :--- | :--- | :--- | :--- |
| `color.primary` | Color | Color principal de acción de la marca | `--color-primary` |
| `color.on-primary` | Color | Color del contenido renderizado sobre `color.primary` | `--color-on-primary` |
| `color.surface` | Color | Color base de contenedores y fondos | `--color-surface` |
| `color.on-surface` | Color | Color principal de texto e iconos sobre superficies | `--color-on-surface` |
| `color.on-surface-variant` | Color | Color de texto secundario e iconos atenuados | `--color-on-surface-variant` |
| `color.border` | Color | Bordes estructurales y divisores | `--color-border` |
| `radius.sm` | Forma | Radio pequeño para campos de entrada, chips y casillas | `--radius-sm` |
| `radius.md` | Forma | Radio mediano para tarjetas y diálogos | `--radius-md` |
| `radius.full` | Forma | Radio en forma de píldora para interruptores y controles segmentados | `--radius-full` |
| `space.2` | Espaciado | Relleno compacto de elementos (8px) | `--space-2` |
| `space.4` | Espaciado | Relleno estándar de contenedores (16px) | `--space-4` |
| `text.base` | Tipografía | Tamaño de fuente estándar para el cuerpo de texto (16px) | `--text-base` |
| `text.sm` | Tipografía | Tamaño de fuente compacto para el cuerpo de texto (14px) | `--text-sm` |
| `shadow.sm` | Elevación | Sombra paralela sutil para contenedores | `--shadow-sm` |
| `shadow.md` | Elevación | Sombra paralela mediana para tarjetas y superposiciones | `--shadow-md` |

## Configurar asignaciones de tokens

Los sistemas de diseño y las herramientas de terceros suelen utilizar jerarquías de nombres personalizadas. En lugar de cambiar el nombre de los tokens en las exportaciones de tu herramienta de diseño, puedes asignar las rutas de los tokens externos a las ranuras del sistema de Aether en `src/styles/tokens.map.json`.

### Asignar tokens de diseño externos

El siguiente archivo `tokens.map.json` asigna claves personalizadas de un sistema de diseño a las ranuras de tokens del sistema de Aether:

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

Durante la compilación, Aether lee `tokens.map.json` y resuelve cada ranura a partir de tu archivo `tokens.json`. Cualquier ranura que se omita en `tokens.map.json` recurre a su valor predeterminado integrado.

### Importar tokens desde herramientas externas

Sigue estos pasos para importar tokens desde Figma (Tokens Studio), Style Dictionary o Material Theme Builder:

1. Exporta tus tokens de diseño desde tu herramienta de diseño como un archivo JSON.
2. Copia el archivo exportado en `src/styles/tokens.json` dentro de tu proyecto de Aether.
3. Actualiza `src/styles/tokens.map.json` para asignar las rutas de tus tokens exportados a las ranuras del sistema de Aether.
4. Ejecuta `bin/aether build` para generar los archivos de tema actualizados para todas las plataformas de destino.

## Salidas de temas multiplataforma

Cuando ejecutas `bin/aether build`, el compilador resuelve tus asignaciones de tokens y genera artefactos de tema específicos para cada plataforma:

```
src/styles/tokens.json + tokens.map.json
                  │
                  ▼
         bin/aether build
                  │
 ┌────────────────┼────────────────┬────────────────┐
 ▼                ▼                ▼                ▼
Web            Android            iOS             SDUI
tokens.css    AppTheme.kt    AppTheme.swift    tokens.json
```

* **Web (`tokens.css`)**: emite propiedades personalizadas de CSS con modificaciones para los modos oscuro y de alto contraste en `dist/_aether/styles/tokens.css`.
* **Android (`AppTheme.kt`)**: emite un esquema de colores y una configuración tipográfica de `MaterialTheme` para Jetpack Compose.
* **iOS (`AppTheme.swift`)**: emite definiciones de `Color` y tokens de SwiftUI que resuelven las variaciones de modo claro, oscuro y de alto contraste.
* **Interfaz de usuario dirigida por el servidor (`tokens.json`)**: emite un paquete JSON compacto que los clientes móviles utilizan para actualizaciones de temas inalámbricas (OTA).

## Aplicar tokens de diseño en los diseños

Puedes hacer referencia a los tokens de diseño en estilos en línea o
modificadores en JSX, Compose y Dart:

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

## Crear hojas de estilo CSS multiplataforma

Además de los estilos en línea, puedes crear hojas de estilo compartidas mediante CSS estándar. El compilador CSS de Aether traduce estas reglas a modelos de estilo nativos de Jetpack Compose y SwiftUI en dispositivos móviles, y a CSS con ámbito en la Web.

En la siguiente tabla se resumen los selectores CSS compatibles en todas las plataformas:

| Tipo de selector | Ejemplo de sintaxis | Comportamiento de compilación |
| :--- | :--- | :--- |
| **Selectores de clase** | `.card { padding: 16px; }` | Se asigna directamente al estilo de vista nativa para los elementos con un `className` coincidente. |
| **Selectores de clase compuestos** | `.btn.primary { background: #1a73e8; }` | Fusiona los estilos para los elementos que declaran ambas clases (`className="btn primary"`). |
| **Estados de interacción** | `.card:hover`, `.btn:active`, `input:focus` | Se compila en controladores nativos de estado táctil, de foco y de puntero en SwiftUI y Jetpack Compose. |
| **Selectores de etiquetas HTML** | `button`, `input`, `select`, `h1`–`h6`, `p`, `a`, `table` | Apunta a las primitivas de componentes y elementos tipográficos equivalentes de Aether. |
| **Fotogramas clave y animaciones** | `@keyframes spin { ... }`, `.animate-spin` | Se compila en `rememberInfiniteTransition` de Jetpack Compose y animaciones declarativas de SwiftUI. |
| **Referencias a tokens de diseño** | `var(--color-primary)`, `var(--space-4)` | Se resuelve dinámicamente en los tokens de diseño activos en los modos claro, oscuro y de alto contraste. |

Para obtener detalles sobre las restricciones de los selectores CSS en dispositivos móviles y los perfiles del compilador, consulta [Compatibilidad con React y Compose](compatibility).

## Aplicar un tema a tu app con `theme.css`

Las hojas de estilo de Aether te dan estructura y tokens de diseño: diseño,
superposiciones, accesibilidad y los roles de token que colorean cada variante
de componente. El aspecto de tus controles proviene del tema de tu app,
`src/styles/theme.css`:

| Archivo                  | Capa     | Contiene                               |
| :----------------------- | :------- | :------------------------------------- |
| `src/styles/tokens.json` | `tokens` | Tus tokens de diseño (colores,         |
:                          :          : espaciado, radios, tipografía)         :
| `src/styles/theme.css`   | `theme`  | El aspecto de tus componentes: tamaños |
: (+ `theme.web.css`)      :          : de botón, cajas de campo, formas de    :
:                          :          : insignias y chips, prosa               :
| `src/styles/global.css`  | `app`    | Las clases y pantallas propias de tu   |
: (+ `global.web.css`)     :          : app                                    :

El empaquetador encuentra `theme.css` por convención, junto a `global.css`, y lo
compila en la capa `theme` en Android, iOS, Flutter y la Web
(`@layer components, theme, app`). Una regla del tema anula la estructura del
framework, y cualquier regla de `global.css` anula el tema, sea cual sea su
especificidad. `bin/aether init` copia el tema predeterminado de Aether
(`core/styles/aether-theme.css`) en las apps nuevas; puedes editarlo,
reemplazarlo o eliminarlo. Sin `theme.css`, los controles conservan el aspecto
propio de su plataforma (Material 3 en Android, SwiftUI en iOS, el del navegador
en la Web).

El armazón de un sitio de documentación en markdown sigue la misma división: su
estructura (barras, rieles, desplazamiento, puntos de corte) está en
`components`, y su aspecto está en `theme`, después de las reglas de tu tema,
para que tus tamaños de botón y de campo no cambien el tamaño de los controles
propios del armazón. Cambia el estilo del armazón desde `global.css`.

### Cambiar el estilo de las variantes mediante tokens

Una variante de componente es un rol de token, no un aspecto:
`.ae-button-primary` lee `--button-primary-bg`, `--button-primary-fg` y
`--button-primary-border`, que recurren a los colores semánticos
(`--color-primary`, `--color-on-primary`). Los botones destructivos recurren a
`--color-error` y `--color-on-error`, las insignias leen `--badge-<variante>-*`
y los chips leen `--chip-<variante>-*`. Android, iOS y Flutter dibujan las
mismas variantes a partir de los mismos tokens semánticos, así que cambias la
marca de todas las plataformas modificándolos en `tokens.json`:

```json
{
  "color": {
    "primary": { "$type": "color", "$value": "#7C3AED", "modes": { "dark": "#A78BFA" } },
    "error": { "$type": "color", "$value": "#E11D48", "modes": { "dark": "#FB7185" } }
  }
}
```

Para darle a una variante su propio color sin cambiar la paleta semántica,
define sus tokens de rol en `tokens.json`. Todas las plataformas los leen: la
web, a través de la cadena de respaldo `var(--button-secondary-bg, ...)`, y
Android, iOS y Flutter, cuando dibujan la variante.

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

No colorees una clase de variante en `theme.css` ni en `global.css`
(`.ae-button-secondary { background-color: ... }`): solo la web lee esa regla.
El compilador lo advierte (`AE5009`) e indica el token de rol que debes definir
en su lugar.
