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
title: "Compatibilidad con React y Compose"
layout: "default"
---

Aether compila código fuente de IU declarativa en diseños multiplataforma sin
requerir un motor de JavaScript en el cliente para los componentes y el estado
estándar. Puedes configurar perfiles del compilador para aplicar rigor en los
diagnósticos, deshabilitar el uso de scripts a fin de producir aplicaciones
ligeras y utilizar modismos estándar de Compose, SwiftUI, HTML/React y
Flutter/Dart que se reducen directamente a la representación intermedia de
Aether.

Para obtener información sobre la creación de hojas de estilo y tokens de diseño, consulta [Tokens de diseño y temas](theming).

## Perfiles del compilador

Aether ofrece tres perfiles del compilador para equilibrar la creación rápida de prototipos locales con la validación estricta en las canalizaciones de CI de producción.

Configura el perfil del compilador en `aether_app_config.json` bajo la clave `compiler`, o pasa el indicador `--profile` a `bin/aether build`:

```json
{
  "name": "MyAetherApp",
  "version": "1.0.0",
  "compiler": {
    "profile": "parity"
  }
}
```

En la siguiente tabla se describe cada perfil del compilador:

| Perfil | Comportamiento | Caso de uso recomendado |
| :--- | :--- | :--- |
| **`permissive`** | Detiene la compilación solo ante errores fatales (`FATAL`). Los errores de diagnóstico estándar (como `AE2101` y `AE2102`) y las advertencias no detienen el build. | Creación rápida de prototipos, refactorización exploratoria y experimentos locales. |
| **`parity`** *(predeterminado)* | Detiene la compilación si ocurre algún error fatal o error de compilación estándar (`total_errors > 0`). Las advertencias no detienen el build. | Desarrollo local estándar y pruebas de funciones. |
| **`strict`** | Detiene la compilación si ocurre algún error o advertencia (`total_errors > 0 || total_warnings > 0`). | Compilaciones de lanzamiento a producción y controles de calidad en CI. |

## Scripts y aplicaciones ligeras

De forma predeterminada, Aether habilita el uso de scripts en el cliente, lo que integra el motor de JavaScript Boa en las plataformas móviles para ejecutar clausuras imperativas y scripts complementarios. Si tu aplicación solo utiliza IU declarativa y acciones de estado integradas, puedes deshabilitar los scripts para generar paquetes de cliente ligeros.

Configura el ajuste `scripting` en `aether_app_config.json`:

```json
{
  "name": "MyAetherApp",
  "version": "1.0.0",
  "compiler": {
    "profile": "parity"
  },
  "scripting": "disabled"
}
```

También puedes anular la configuración de scripts desde la línea de comandos:

```bash
bin/aether build --scripting disabled
```

En Android, `bin/aether build --platform=android` compila y prepara la biblioteca central ligera, que omite el motor Boa.

### Poda de acciones

Cuando deshabilitas el uso de scripts, el compilador analiza todos los controladores de eventos y gestos:

*   **Acciones declarativas**: los controladores que se reducen a comandos AST
    declarativos (como `SetState`, `ToggleState`, `Navigate`, `Back`, `OpenUrl`
    o `Parallel`) siguen ejecutándose de forma nativa en Android, iOS, Web y
    Flutter.
* **Acciones no declarativas**: los controladores que contienen clausuras imperativas de JavaScript que no pueden reducirse a comandos AST declarativos se podan del mapa `node.actions` compilado. La poda evita que los detectores táctiles móviles, los reconocedores de gestos y las animaciones de ondas se adjunten a nodos no funcionales.

Cuando el compilador poda una acción, emite el diagnóstico `AE2101` (`Severity: Error`).

### Omisión del módulo de scripts

Cuando el uso de scripts está deshabilitado, el compilador omite el bytecode `script_module` compilado y las cadenas de código fuente del paquete de cliente, lo que reduce el tamaño del paquete y el uso de memoria.

Cuando el compilador omite un módulo de scripts, emite el diagnóstico `AE2102` (`Severity: Error`).

### Reducción del tamaño del cliente

Deshabilitar los scripts en toda tu aplicación reduce el tamaño del binario del
cliente:

*   **Exclusión en tiempo de compilación**: la ejecución de scripts se
    deshabilita durante la compilación, lo que produce una compilación ligera
    sin sobrecarga del motor de scripts.
*   **Destinos nativos ligeros**: los arneses móviles se vinculan con la
    biblioteca principal ligera en Android e iOS, lo que ahorra varios megabytes
    en el tamaño del paquete.

## Diagnósticos del compilador para aplicaciones ligeras

En la siguiente tabla se enumeran los diagnósticos emitidos al compilar con el uso de scripts deshabilitado:

| Código | Gravedad | Descripción | Resolución |
| :--- | :--- | :--- | :--- |
| **`AE2101`** | `Error` | Acción omitida porque el controlador no puede reducirse a comandos AST declarativos y el uso de scripts está deshabilitado. | Reescribe el controlador de eventos mediante acciones declarativas (como `onTap={() => setCount(c => c + 1)}` o `onClick={() => Aether.navigate("/home")}`), o establece `"scripting": "enabled"` en `aether_app_config.json`. |
| **`AE2102`** | `Error` | Función auxiliar omitida del módulo de scripts de la pantalla porque el uso de scripts está deshabilitado. | Reemplaza la función auxiliar por comandos y expresiones declarativas, o establece `"scripting": "enabled"` en `aether_app_config.json`. |

En el modo `permissive`, la compilación se completa correctamente a pesar de los errores `AE2101` o `AE2102`. En los perfiles `parity` y `strict`, estos errores detienen la compilación para evitar la pérdida involuntaria de funciones.

La confianza de la ruta no afecta si se emite un módulo de scripts: cuando el uso de scripts está habilitado, una ruta que no es de confianza fuera de `sandbox.trusted_routes` envía el mismo módulo de scripts que una ruta de confianza. El entorno de ejecución del cliente determina dónde se ejecuta ese script: con privilegios de host para una ruta de confianza, o dentro del entorno aislado (Boa en dispositivos móviles o un iframe de origen `null` en la Web) para una ruta que no es de confianza. Para las rutas que no son de confianza, el compilador también aplica un límite de ocho comandos por activador de evento (`AE1040`).

## Alias de elementos HTML

Cuando escribes elementos HTML estándar en JSX, el compilador los reduce a primitivas multiplataforma mientras conserva sus etiquetas HTML semánticas para el SSR web y la accesibilidad:

| Elemento HTML | Comportamiento del compilador | Enfoque recomendado |
| :--- | :--- | :--- |
| `<div>`, `<section>`, `<main>`, `<article>`, `<header>`, `<footer>`, `<nav>`, `<aside>`, `<form>` | Se reduce a `<Box>` (establece `role="form"` en `<form>` y propaga las acciones de envío a los elementos secundarios `<button type="submit">`). | Usa `<Box>`, `<Stack>` o contenedores HTML semánticos directamente. |
| `<span>`, `<label>`, `<p>` | Se reduce a `<Text>` conservando la semántica en línea de `<span>` frente a la de bloque de `<p>`. | Usa `<Text>`, `<span>` o `<p>` directamente. |
| `<h1>` a `<h6>` | Se reduce a `<Text>` con `a11yHeadingLevel` establecido de `1` a `6`. | Usa `<h1>`–`<h6>` o `<Text a11yHeadingLevel={1}>`. |
| `<button>`, `<input type="button">`, `<input type="submit">` | Se reduce a `<Button>` (hereda la acción `<form onSubmit>` contenedora si es `type="submit"`). | Usa `<Button>` o `<button>` directamente. |
| `<a href="...">`, `<Link href="...">`, `<Link to="...">` | Se reduce a un nodo de enlace interactivo con `Navigate` para rutas internas u `OpenUrl` para URL externas. | Usa `<Link href="...">` o `<a href="...">`. |
| `<img>`, `<input type="image">` | Se reduce a `<Image>` (conserva `src`, `srcSet`, `alt`, `loading`, `decoding`, `fetchPriority`, `crossOrigin` y `referrerPolicy`). | Usa `<Image src="..." />` o `<img>`. Consulta [Imágenes, video y audio](media). |
| `<video>` | Se reduce a `<Video>` (conserva `src`, `poster`, `controls`, `autoPlay`, `loop`, `muted`, `playsInline`, `preload` y `crossOrigin`). | Usa `<Video src="..." />` o `<video>`. Consulta [Imágenes, video y audio](media). |
| `<audio>` | Se reduce a `<Audio>` (conserva `src`, `controls`, `autoPlay`, `loop`, `muted`, `preload` y `crossOrigin`). | Usa `<Audio src="..." />` o `<audio>`. Consulta [Imágenes, video y audio](media). |
| `<iframe>` | Se reduce a la vista web en entorno aislado `<HTML>` (conserva `srcDoc` o `src`, `params`, `sandbox` y `title`). | Usa `<HTML sourceHTML="..." />` o `<iframe>`. Consulta [HTML en entorno aislado y vistas web](webviews). |
| `<canvas>` | Se reduce a una superficie `<Canvas>` 2D cuando se proporciona `onDraw` / `draw`, o a una ventana gráfica de lienzo nativa. | Usa `<svg>` o `<canvas onDraw={...} />`. Consulta [Gráficos SVG y Canvas](graphics). |
| `<input>`, `<input type="text">`, `<textarea>` | Se reduce a `<Input>` / `<TextArea>`. | Usa `<Input>` o `<input>` directamente. |
| `<input type="checkbox">` | Se reduce a `<Checkbox>`. | Usa `<Checkbox>` o `<input type="checkbox">`. |
| `<input type="radio">` | Se reduce a `<RadioButton>`. | Usa `<RadioButton>` o `<input type="radio">`. |
| `<select>` | Se reduce a `<Picker>`. | Usa `<Picker>` o `<select>`. |
| `<input type="date">` | Se reduce a `<DatePicker>`. | Usa `<DatePicker>` o `<input type="date">`. |
| `<table>`, `<thead>`, `<tbody>`, `<tfoot>`, `<tr>`, `<th>`, `<td>`, `<caption>`, `<colgroup>`, `<col>` | Se reduce a contenedores y celdas de tabla estructurados con `a11yRole` (`row`, `columnheader`, `rowheader`, `cell`, `caption`) y metadatos `colSpan` / `rowSpan`. | Usa `<Table>`, `<TableRow>`, `<TableHeader>`, `<TableCell>` o elementos HTML `<table>` estándar. |

## Alias de atributos HTML y web

El compilador normaliza los atributos web comunes y las propiedades ARIA en propiedades de nodos multiplataforma:

| Atributo web | Comportamiento del compilador | Enfoque recomendado |
| :--- | :--- | :--- |
| `onClick={...}` | Se reduce al activador principal de toque/clic (`onPress` / `onTap`). | Usa `onClick={...}`, `onPress={...}` u `onTap={...}`. |
| `class="..."` | Se normaliza a `className`. | Usa `className="..."`. |
| `colSpan={...}` / `colspan="..."` | Establece la expansión de columnas de la celda (`Modifier.colSpan(n)` en Kotlin). | Usa `colSpan` o `Modifier.colSpan(n)`. |
| `rowSpan={...}` / `rowspan="..."` | Establece la expansión de filas de la celda (`Modifier.rowSpan(n)` en Kotlin). | Usa `rowSpan` o `Modifier.rowSpan(n)`. |
| `scope="col\|row"` | Establece `scope` y asigna `a11yRole="columnheader"` o `"rowheader"`. | Usa `scope="col"` o `Modifier.tableScope("col")`. |
| `aria-label="..."`, `alt="..."` | Se reduce a `a11yLabel`. | Usa `a11yLabel="..."` o `alt="..."`. |
| `role="..."` | Se reduce a `a11yRole`. | Usa `a11yRole="..."` o `role="..."`. |
| `aria-hidden={true}` | Se reduce a `a11yHidden`. | Usa `a11yHidden={true}`. |
| `aria-description="..."`, `aria-describedby="..."` | Se reduce a `a11yHint`. | Usa `a11yHint="..."`. |
| `aria-level="..."` | Se reduce a `a11yHeadingLevel`. | Usa `a11yHeadingLevel={...}`. |
| `style={{ flexDirection: "row" }}` | Se reduce a un diseño de pila horizontal (`direction="horizontal"`). | Usa `<Stack direction="horizontal">` o `<HStack>`. |
| `style={{ cornerRadius: ... }}` | Se normaliza a `borderRadius`. | Usa `borderRadius`. |
| `lang="..."` / `lang={...}` | Establece el `language_tag` del nodo (cuando es literal) o el enlace de estado `lang`, y define el `locale` predeterminado para las llamadas a formateadores (`formatNumber`, `formatDateTime`, `formatRelativeTime`, `formatList`, `Intl.*`) en el subárbol. | Una opción `locale` explícita en una llamada al formateador anula el ámbito `lang` heredado; pasar opciones en tiempo de ejecución dentro de un ámbito `lang` emite la advertencia `AE2504`. |

## Hooks compatibles

El compilador de JSX reduce los hooks estándar de React y Aether en tiempo de compilación:

| Hook | Comportamiento del compilador | Enfoque recomendado |
| :--- | :--- | :--- |
| `useRouter` | Devuelve `{ push, replace, back, prefetch }`. | Usa `router.push()` o `Aether.navigate()`. |
| `useNavigate` | Devuelve una función invocable `navigate(to, { replace })` con compatibilidad con `-1` para retroceder. | Usa `useNavigate()` o `Aether.navigate()`. |
| `useEffect`, `useLayoutEffect` | `useEffect(fn, [])` se reduce a las acciones `onAppear` y `onDisappear` en el nodo propietario (`AE1027`), ejecutándose tras el montaje en todas las plataformas; una función de limpieza devuelta se convierte en el controlador `onDisappear`. Los arreglos de dependencias no vacíos emiten `AE1002`. Cualquier llamada a hook que de otro modo permanecería en el módulo de scripts emite `AE2107` y se omite. | Prefiere activadores de ciclo de vida declarativos (`onAppear`, `onDisappear`, `onChange`) o `useQuery` / `useEntitySet`. |
| `useMemo` | Desempaqueta `useMemo(() => expr, deps)` (incluidos los cuerpos de bloque con declaraciones `const`) en tiempo de compilación en un enlace CEL reactivo. | Usa expresiones estándar o `useMemo`. |
| `useCallback` | Desempaqueta `useCallback(fn, deps)` en tiempo de compilación para que los controladores de eventos (`onClick={handleSave}`) se reduzcan directamente a comandos AST declarativos. | Pasa funciones de devolución de llamada o controladores `useCallback` directamente. |
| `useRef` | Se asigna a claves de identidad de elementos (`id`). | Usa propiedades `id` de componentes o variables de estado. |
| `useId` | Genera un ID de cadena determinista en tiempo de compilación. | Usa ID de cadena semánticos (como `id="pricing"`) o `useId()`. |

## Patrones compatibles de componentes y flujo de control

El compilador reduce las declaraciones de componentes de React, las guardas de flujo de control y los patrones de reenvío de propiedades en tiempo de compilación:

| Patrón                 | Comportamiento del       | Notas                    |
:                        : compilador               :                          :
| :--------------------- | :----------------------- | :----------------------- |
| `function Comp(props)  | Se incrustan en los      | Admite valores de        |
: {}` y `const Comp =    : sitios de llamada a      : parámetros               :
: (props) => ...`        : través de los límites de : predeterminados,         :
:                        : módulos y archivos       : desestructuración        :
:                        : (`export const`, `export : anidada y llamadas a     :
:                        : default`), o anidados    : funciones auxiliares de  :
:                        : dentro del cuerpo de     : renderizado JSX en       :
:                        : otro componente con      : posición secundaria      :
:                        : captura del ámbito       : (`{renderChip(x)}`). Los :
:                        : léxico y estado por      : enlaces mutables `let` / :
:                        : instancia.               : `var` emiten `AE1047`.   :
| `React.memo(Comp)` y   | Se desempaquetan de      | El segundo parámetro     |
: `forwardRef((props,    : forma transparente en    : `ref` de `forwardRef`    :
: ref) => ...)`          : tiempo de compilación.   : vincula el atributo      :
:                        :                          : `ref={...}` del          :
:                        :                          : llamador.                :
| Guardas `if` / `else`  | Sintetiza guardas        | Las condiciones          |
: de retorno anticipado  : `render_condition`       : booleanas o literales    :
: (`if (loading) return  : mutuamente excluyentes   : conocidas estáticamente  :
: <Spinner />;`)         : en las ramas devueltas.  : podan las ramas          :
:                        :                          : inactivas en tiempo de   :
:                        :                          : compilación.             :
| `switch (disc) { case  | Sintetiza guardas de     | Admite la caída entre    |
: ...\: return <View />; : igualdad y de respaldo   : múltiples casos          :
: }`                     : para cada caso que       : (`fallthrough`) hacia un :
:                        : devuelve un valor.       : `return` compartido.     :
| Desestructuración de   | Expande mapas de         | Los atributos explícitos |
: propiedades restantes  : propiedades conocidos    : escritos después de      :
: (`const { a, ...rest   : estáticamente y          : `{...rest}` anulan las   :
: } = props`) y          : reenviados tanto en      : claves propagadas        :
: propagación JSX (`<Box : componentes              : anteriores; los objetos  :
: {...rest} />`)         : personalizados como en   : `style` se fusionan en   :
:                        : elementos de host        : el orden del código      :
:                        : nativos.                 : fuente.                  :
| Componente pasado como | Incrusta el componente   | Un operador ternario     |
: propiedad (`<Icon />`  : referenciado, ya sea     : entre dos componentes    :
: donde `Icon` es una    : pasado, reenviado o      : renderiza ambos detrás   :
: propiedad o variable   : establecido por defecto. : de guardas               :
: local)                 :                          : `render_condition`; un   :
:                        :                          : valor que no es un       :
:                        :                          : componente emite         :
:                        :                          : `AE1047`.                :
| Mapas y arreglos       | Reduce tablas `const` de | Admite claves literales  |
: estáticos de búsqueda  : objetos o arreglos de    : de cadena o número,      :
: JSX (`{VIEWS[tab] ??   : elementos JSX a ramas    : proyecciones de          :
: <Fallback />}`)        : `render_condition`       : elementos de arreglo     :
:                        : mutuamente excluyentes.  : (`STEPS[i].panel`) y     :
:                        :                          : valores de respaldo JSX  :
:                        :                          : opcionales `??` / `||`.  :

Llama siempre a los hooks en la parte superior del cuerpo del componente antes de cualquier `return` anticipado. Llamar a un hook después de una cláusula de guarda de retorno anticipado emite la advertencia `AE1071`, y declarar un hook dentro de una rama de retorno condicional emite el error `AE1071`.

```jsx
import { memo, forwardRef } from "react";

// React.memo and forwardRef wrappers are unwrapped transparently at compile time
export const ActionButton = memo(
  forwardRef(({ label, variant = "primary", ...rest }, ref) => {
    return <Button ref={ref} variant={variant} {...rest} title={label} />;
  })
);
```

## Expresiones compatibles de colecciones y cadenas

Aether reduce las comprensiones de arreglos, la iteración de objetos estáticos y los métodos de cadenas y arreglos a llamadas AST de CEL nativas que se evalúan de forma idéntica en la Web, Android e iOS:

| Expresión                 | Forma compilada       | Comportamiento           |
| :------------------------ | :-------------------- | :----------------------- |
| `arr.map(fn)`,            | Comprensión CEL       | Admite parámetros        |
: `arr.filter(fn)`,         :                       : `(item, index, array)` / :
: `arr.reduce(fn, init?)`   :                       : `(acc, item, index,      :
:                           :                       : array)`,                 :
:                           :                       : desestructuración por    :
:                           :                       : identificador, objeto    :
:                           :                       : (`({ id, name = "N/A"    :
:                           :                       : })`) y arreglo (`([k,    :
:                           :                       : v])`), y cuerpos de      :
:                           :                       : bloque puros             :
:                           :                       : (`const`/`let`,          :
:                           :                       : `if`/`switch`, bucles    :
:                           :                       : acotados, `return`); si  :
:                           :                       : se omite `init`, pliega  :
:                           :                       : desde el primer elemento :
:                           :                       : (`null` cuando está      :
:                           :                       : vacía).                  :
| `arr.find(fn)`,           | Comprensión CEL       | `find` / `findLast`      |
: `arr.findLast(fn)`,       :                       : devuelven el elemento    :
: `arr.findIndex(fn)`,      :                       : coincidente o `null`;    :
: `arr.findLastIndex(fn)`,  :                       : `findIndex` /            :
: `arr.some(fn)`,           :                       : `findLastIndex`          :
: `arr.every(fn)`           :                       : devuelven el índice      :
:                           :                       : coincidente o `-1`;      :
:                           :                       : `some` y `every`         :
:                           :                       : devuelven booleanos con  :
:                           :                       : evaluación de            :
:                           :                       : cortocircuito.           :
| `arr.flatMap(fn)`         | Comprensión CEL sobre | Aplana un nivel; los     |
:                           : `concat`              : resultados de lista se   :
:                           :                       : empalman y los valores   :
:                           :                       : escalares se conservan.  :
| `[...a, x, ...b]`, `{     | `[].concat(a, [x],    | Propaga listas en un     |
: ...obj, [k]\: v }`        : b)`, fusión de mapa   : literal de lista y       :
:                           : CEL                   : reduce directamente      :
:                           :                       : tanto las propagaciones  :
:                           :                       : de objetos estáticos     :
:                           :                       : como dinámicos (y claves :
:                           :                       : calculadas) a            :
:                           :                       : expresiones de mapa CEL  :
:                           :                       : nativas.                 :
| `clsx(...)`,              | Lista de clases       | Pliega argumentos        |
: `classnames(...)`         : estática o            : estáticos en tiempo de   :
:                           : cadena/ternario CEL   : compilación y reduce     :
:                           :                       : cadenas dinámicas,       :
:                           :                       : guardas `&&`, arreglos y :
:                           :                       : objetos `{ class\: cond  :
:                           :                       : }`.                      :
| `helper(x)` (función      | CEL incrustado o      | Los enlaces `const`, las |
: auxiliar a nivel de       : ranura de estado      : guardas `if (...)        :
: módulo)                   : derivado              : return` y las llamadas   :
:                           :                       : auxiliares transitivas   :
:                           :                       : se incrustan en CEL; las :
:                           :                       : funciones auxiliares     :
:                           :                       : imperativas se derivan   :
:                           :                       : en tiempo de ejecución.  :
| `Object.keys(obj)`,       | Lista plegada en      | Pliega literales de      |
: `Object.values(obj)`,     : tiempo de compilación : objetos estáticos,       :
: `Object.entries(obj)`     : o nodos JSX           : constantes de módulo y   :
:                           : desplegados           : mapas de propiedades     :
:                           :                       : reenviados tanto en      :
:                           :                       : expresiones de valor     :
:                           :                       : como en elementos        :
:                           :                       : secundarios JSX          :
:                           :                       : `.map(...)`.             :
| `arr.join(sep?)`,         | `join(arr, sep)`,     | `join` usa `","` como    |
: `str.split(sep)`          : `split(str, sep)`     : separador predeterminado :
:                           :                       : y renderiza los          :
:                           :                       : elementos `null` como    :
:                           :                       : `""`.                    :
| `str.padStart(len,        | `padStart`, `padEnd`, | Realiza relleno de       |
: fill?)`, `str.padEnd(len, : `repeat`              : unidades de código       :
: fill?)`,                  :                       : UTF-16 y repetición      :
: `str.repeat(count)`       :                       : conforme a ECMA-262.     :
| `strOrArr.at(i)`,         | `at(receiver, i)`,    | `at` admite índices      |
: `str.charAt(i)`           : `charAt(str, i)`      : negativos desde el       :
:                           :                       : final; `charAt` devuelve :
:                           :                       : `""` cuando está fuera   :
:                           :                       : de los límites.          :
| `strOrArr.indexOf(needle, | `indexOf`, `concat`   | Realiza búsqueda de      |
: from?)`,                  :                       : subcadenas o de índice   :
: `strOrArr.concat(...)`    :                       : estricto de elementos    :
:                           :                       : (`-1` cuando no está     :
:                           :                       : presente) y              :
:                           :                       : concatenación de cadenas :
:                           :                       : o arreglos.              :
| `parseInt(s, radix?)`,    | `parseInt`,           | Analiza enteros (bases   |
: `Number.parseInt(...)`,   : `parseFloat`,         : `2`–`36` o detección     :
: `parseFloat(s)`,          : predicados numéricos  : automática hexadecimal   :
: `isNaN(x)`, `isFinite(x)` : CEL                   : `0x`) y flotantes, y     :
: `Number.isFinite(x)`,     :                       : evalúa predicados        :
: `Number.isInteger(x)`,    :                       : numéricos conforme a     :
: `Number.isSafeInteger(x)` :                       : ECMA-262 (`isNaN`,       :
:                           :                       : `isFinite`,              :
:                           :                       : `Number.isInteger`,      :
:                           :                       : `Number.isSafeInteger`). :

## API de formato compatibles

Aether compila expresiones de formato de números y de fecha/hora en llamadas CEL
declarativas (`formatNumber`, `formatDateTime`, `formatRelativeTime`,
`formatList`, `toFixed`, `toExponential`, `toPrecision`) evaluadas por el motor
de configuración regional nativo de la plataforma host (`Intl` en la Web,
`android.icu` en Android y formateadores Foundation en iOS):

| API de origen (JSX, Kotlin o Dart)                           | AST de CEL compilado       | Comportamiento y opciones             |
| :----------------------------------------------------------- | :------------------------- | :------------------------------------ |
| `formatNumber(n, presetOrOptions?)`                          | `formatNumber(n,           | Da formato a un número o cadena       |
:                                                              : presetOrOptions)`          : numérica en la configuración regional :
:                                                              :                            : activa (`sys.deviceLocale`, con       :
:                                                              :                            : respaldo en `sys.locale`, o una       :
:                                                              :                            : opción `locale` explícita). Admite    :
:                                                              :                            : ajustes preestablecidos de cadena     :
:                                                              :                            : (`"decimal"`, `"integer"`,            :
:                                                              :                            : `"percent"`, `"compact"`,             :
:                                                              :                            : `"currency\:<ISO-4217>"`) o un mapa   :
:                                                              :                            : de opciones de `Intl.NumberFormat`    :
:                                                              :                            : (`style`, `currency`,                 :
:                                                              :                            : `currencyDisplay`, `unit`,            :
:                                                              :                            : `unitDisplay`, `notation`,            :
:                                                              :                            : `compactDisplay`, `signDisplay`,      :
:                                                              :                            : `useGrouping`,                        :
:                                                              :                            : `minimumIntegerDigits`,               :
:                                                              :                            : `minimumFractionDigits`,              :
:                                                              :                            : `maximumFractionDigits`,              :
:                                                              :                            : `minimumSignificantDigits`,           :
:                                                              :                            : `maximumSignificantDigits`,           :
:                                                              :                            : `locale`).                            :
| `n.toLocaleString(locale?, opts?)` (receptor que no es       | `formatNumber(n, opts ∪    | Se reduce a `formatNumber`,           |
: `Date`)                                                      : {locale})`                 : conservando cualquier argumento       :
:                                                              :                            : `locale` BCP 47 o mapa `opts`.        :
| `new Intl.NumberFormat(locale?, opts?).format(n)`            | `formatNumber(n, opts ∪    | Reduce la creación de instancias en   |
:                                                              : {locale})`                 : línea de `Intl.NumberFormat` y        :
:                                                              :                            : `.format(n)` a `formatNumber`.        :
| `n.toFixed(digits?)` / `toFixed(n, digits?)`                 | `toFixed(n, digits)`       | Formato de punto fijo independiente   |
:                                                              :                            : de la configuración regional según    :
:                                                              :                            : `Number.prototype.toFixed` de         :
:                                                              :                            : ECMA-262 (separador decimal `"."`,    :
:                                                              :                            : sin agrupación). Concatenar `toFixed` :
:                                                              :                            : en el texto de la IU (como `'$' +     :
:                                                              :                            : x.toFixed(2)`) activa la regla de     :
:                                                              :                            : lint                                  :
:                                                              :                            : `aether-ux/prefer-format-number`.     :
| `n.toExponential(digits?)`, `n.toPrecision(precision?)`      | `toExponential(n,          | Formato exponencial y de dígitos      |
:                                                              : digits)`, `toPrecision(n,  : significativos independiente de la    :
:                                                              : precision)`                : configuración regional según          :
:                                                              :                            : `Number.prototype.toExponential` y    :
:                                                              :                            : `Number.prototype.toPrecision` de     :
:                                                              :                            : ECMA-262.                             :
| `formatDateTime(ts, presetOrOptions?)`                       | `formatDateTime(ts,        | Da formato a una marca de tiempo en   |
:                                                              : presetOrOptions)`          : milisegundos de época o a una cadena  :
:                                                              :                            : ISO-8601 en la configuración regional :
:                                                              :                            : activa. Admite ajustes                :
:                                                              :                            : preestablecidos de cadena (`"date"`,  :
:                                                              :                            : `"short"`, `"medium"`, `"long"`,      :
:                                                              :                            : `"full"`, `"time"`, `"datetime"`,     :
:                                                              :                            : `"relative"`, `"iso"`) o un mapa de   :
:                                                              :                            : opciones de `Intl.DateTimeFormat`     :
:                                                              :                            : (`dateStyle`, `timeStyle`, `year`,    :
:                                                              :                            : `month`, `day`, `weekday`, `hour`,    :
:                                                              :                            : `minute`, `second`, `hour12`,         :
:                                                              :                            : `timeZone`, `locale`).                :
| `new Date(ts).toLocaleString(locale?, opts?)`,               | `formatDateTime(ts, opts ∪ | Reduce los métodos de formato de      |
: `.toLocaleDateString(...)`, `.toLocaleTimeString(...)`       : {locale})`                 : configuración regional de `Date` a    :
:                                                              :                            : `formatDateTime`.                     :
| `new Intl.DateTimeFormat(locale?, opts?).format(ts)`         | `formatDateTime(ts, opts ∪ | Reduce la creación de instancias en   |
:                                                              : {locale})`                 : línea de `Intl.DateTimeFormat` y      :
:                                                              :                            : `.format(ts)` a `formatDateTime`.     :
| `formatRelativeTime(value, unit, opts?)`                     | `formatRelativeTime(value, | Da formato a `value` unidades         |
:                                                              : unit, opts)`               : (`unit`) a partir de ahora (`"in 2    :
:                                                              :                            : days"`, `"3 hr. ago"`). `unit` es     :
:                                                              :                            : `year`, `quarter`, `month`, `week`,   :
:                                                              :                            : `day`, `hour`, `minute` o `second`;   :
:                                                              :                            : las opciones son `numeric`            :
:                                                              :                            : (`"always"` o `"auto"`), `style`      :
:                                                              :                            : (`long`, `short`, `narrow`) y         :
:                                                              :                            : `locale`.                             :
| `new Intl.RelativeTimeFormat(locale?, opts?).format(value,   | `formatRelativeTime(value, | Reduce la creación de instancias en   |
: unit)`                                                       : unit, opts ∪ {locale})`    : línea de `Intl.RelativeTimeFormat` a  :
:                                                              :                            : `formatRelativeTime`.                 :
| `formatList(items, opts?)`                                   | `formatList(items, opts)`  | Une una lista en prosa localizada     |
:                                                              :                            : (`"a, b, and c"`). Las opciones son   :
:                                                              :                            : `type` (`conjunction`, `disjunction`, :
:                                                              :                            : `unit`), `style` (`long`, `short`,    :
:                                                              :                            : `narrow`) y `locale`.                 :
| `new Intl.ListFormat(locale?, opts?).format(items)`          | `formatList(items, opts ∪  | Reduce la creación de instancias en   |
:                                                              : {locale})`                 : línea de `Intl.ListFormat` a          :
:                                                              :                            : `formatList`.                         :
| `NumberFormat.getNumberInstance(locale?)` /                  | `formatNumber(n, opts)`    | En Kotlin, reduce las cadenas         |
: `getIntegerInstance` / `getPercentInstance` /                :                            : `java.text.NumberFormat` y            :
: `getCurrencyInstance` / `CompactDecimalFormat.getInstance`   :                            : `android.icu.text.NumberFormat` /     :
: (`.format(n)`)                                               :                            : `CompactDecimalFormat` (incluido      :
:                                                              :                            : `.apply { currency = ...;             :
:                                                              :                            : minimumFractionDigits = ... }`) a     :
:                                                              :                            : `formatNumber`.                       :
| `String.format(locale?, fmt, n)` / `"%.2f".format(n)` /      | `formatNumber(n, opts)` o  | En Kotlin, reduce `"%.Nf".format(n)`  |
: `"%,d".format(n)`                                            : `toFixed(n, d)`            : de un solo especificador y            :
:                                                              :                            : `String.format(locale?, "%.Nf", n)` a :
:                                                              :                            : `formatNumber` (o `toFixed(n, N)`     :
:                                                              :                            : cuando se usa `Locale.ROOT` sin       :
:                                                              :                            : agrupación); `"%,d"` y `"%d"` se      :
:                                                              :                            : reducen a `formatNumber(n,            :
:                                                              :                            : "integer")`.                          :
| `DateFormat.getDateInstance` / `getTimeInstance` /           | `formatDateTime(ts,        | En Kotlin, reduce las fábricas        |
: `getDateTimeInstance` (`.format(ts)`),                       : presetOrOptions)`          : `DateFormat` y                        :
: `DateUtils.getRelativeTimeSpanString(ts)`                    :                            : `DateUtils.getRelativeTimeSpanString` :
:                                                              :                            : a `formatDateTime`.                   :
| `DateUtils.getRelativeTimeSpanString(ts, now,                | `formatRelativeTime(...)`  | Con `now =                            |
: minResolution)`                                              : / `formatDateTime(ts,      : System.currentTimeMillis()`, se       :
:                                                              : 'relative')`               : reduce al ajuste preestablecido       :
:                                                              :                            : `'relative'` de unidad automática; de :
:                                                              :                            : lo contrario, selecciona segundos,    :
:                                                              :                            : minutos, horas, días o fecha `medium` :
:                                                              :                            : según `minResolution`.                :
| `RelativeDateTimeFormatter.getInstance(locale?).format(...)` | `formatRelativeTime(±q,    | En Kotlin, reduce el formato relativo |
:                                                              : unit, opts)`               : de ICU (`LAST`/`NEXT` asignan el      :
:                                                              :                            : signo a la cantidad y las unidades    :
:                                                              :                            : absolutas usan `numeric\: "auto"`).   :
| `ListFormatter.getInstance(locale?, Type?,                   | `formatList(items, opts)`  | Asigna `Type.AND`/`OR`/`UNITS` a      |
: Width?).format(items)`                                       :                            : `conjunction`/`disjunction`/`unit` y  :
:                                                              :                            : `Width.WIDE`/`SHORT`/`NARROW` a       :
:                                                              :                            : `long`/`short`/`narrow`.              :

### Desambiguación entre `Date` y número para `.toLocaleString()`

Dado que `.toLocaleString()` de JavaScript existe tanto en `Number.prototype` como en `Date.prototype`, el compilador de JSX desambigua los receptores en tiempo de compilación:

1. **Receptores `Date`**: `new Date(x).toLocaleString(...)`, `.toLocaleDateString(...)`, `.toLocaleTimeString(...)`, identificadores con nombres de fecha/hora (`date`, `time`, `timestamp`, `createdAt`, `updatedAt`) o literales de opciones que contienen claves de fecha/hora (`dateStyle`, `timeStyle`, `year`, `month`, `day`, `weekday`, `hour`, `minute`, `second`, `timeZone`) se reducen a `formatDateTime`.
2. **Receptores numéricos**: todos los demás receptores (como `state.price.toLocaleString()`, `count.toLocaleString('de-DE')` o `(total * 1.08).toLocaleString('en-US', { style: 'currency', currency: 'USD' })`) se reducen a `formatNumber`.

## API de internacionalización (i18n) compatibles

Aether compila `react-i18next` y las API de recursos de Compose en el mismo enlace `formatMessage(key, params)`, resuelto con respecto al catálogo de mensajes de la pantalla en `sys.locale`. Consulta [Internacionalización](i18n) para obtener detalles sobre los catálogos, la negociación de configuración regional y el diseño RTL:

| API de origen | Forma compilada | Notas |
| :--- | :--- | :--- |
| `useTranslation(ns?, { keyPrefix? })` | Vincula `t` e `i18n` para el componente | Se rechaza `lng` porque una pantalla lleva una sola configuración regional activa. |
| `t(key, opts?)`, `i18n.t(...)`, `Aether.i18n.t(...)` | `formatMessage(key, params)` | Admite `count`, `ordinal`, `context`, `defaultValue`, `ns`, `ns:key`, selectores (`t($ => $.a.b)`) y plantillas de prefijo estático. |
| `i18n.language`, `i18n.resolvedLanguage` | `sys.locale` | Lee la etiqueta de configuración regional BCP 47 activa. |
| `i18n.dir()` / `i18n.dir("ar")` | `sys.dir` / `"rtl"` plegado | Pasar un argumento de etiqueta dinámico emite `AE1058`. |
| `i18n.changeLanguage(tag?)` | Acción `SET_LOCALE` | Persiste la elección de configuración regional y vuelve a renderizar; una etiqueta literal con formato incorrecto emite `AE2105`. |
| `stringResource(Res.string.id, args...)` | `formatMessage(key, params)` | Los argumentos posicionales se vinculan a los marcadores de posición en orden; `"name" to v` se vincula por nombre. |
| `pluralStringResource(Res.plurals.id, count, args...)` | `formatMessage(key, { count, ... })` | Resuelve las categorías de plurales CLDR. |
| `AppCompatDelegate.setApplicationLocales(...)` | Acción `SET_LOCALE` | Pasar una lista de configuraciones regionales vacía restablece la configuración regional del dispositivo. |
| `<Trans i18nKey values? components? count? context? ns? defaults? />` | `Text` con `formatMessage` y `formatMessageRuns` | Las etiquetas del catálogo (`<b>`, `<strong>`, `<i>`, `<em>`, `<code>`, `<br/>`, `<link>`, `<0>`) aplican estilo a los fragmentos mediante el mapa `components`. |
| `<Translation>`, `returnObjects`, `i18n.on`, `withTranslation`, `<I18nextProvider>` | Rechazado con un diagnóstico | El diagnóstico del compilador indica la API de reemplazo compatible. |

## Animaciones CSS y fotogramas clave multiplataforma

Aether convierte las reglas `@keyframes` estándar de CSS y las clases de utilidad de animación en pistas de animación nativas multiplataforma:

| Patrón | Comportamiento de compilación | Destino móvil nativo |
| :--- | :--- | :--- |
| `@keyframes <name> { 0% { ... } 100% { ... } }` | Se analiza en paradas `AnimationTrack` tipadas (opacidad, escala, rotación, traslación, color de fondo). | Se conserva en la hoja de estilo web y se compila en configuraciones de animación nativas. |
| `.animate-pulse` | Animación de pulso infinito (`opacity: 1 -> 0.5 -> 1`). | `rememberInfiniteTransition` nativo (Compose) y `withAnimation` (SwiftUI). |
| `.animate-spin` | Rotación infinita de 360 grados (`transform: rotate(0deg) -> rotate(360deg)`). | Rotación `graphicsLayer` nativa (Compose) y `rotationEffect` (SwiftUI). |
| `.animate-ping` | Efecto de expansión de escala y desvanecimiento (`scale: 1 -> 2`, `opacity: 1 -> 0`). | Animación nativa multipista de escala y canal alfa. |
| `.animate-bounce` | Rebote vertical continuo (`transform: translateY(-25%)`). | Secuencia nativa de fotogramas clave de traslación en Y. |
| `animation: "pulse 2s ease-in-out infinite"` | Notación abreviada analizada en especificaciones de fotogramas clave multipista. | Entorno de ejecución de animación declarativa nativo de Compose y SwiftUI. |

## Selectores CSS no compatibles en móviles nativos

Debido a que Jetpack Compose y SwiftUI construyen árboles de diseño a partir de las propiedades de los componentes en lugar de un árbol DOM global, los combinadores CSS complejos no se pueden resolver en los árboles de widgets nativos y se descartan durante la compilación móvil:

| Patrón de selector no   | Ejemplo                | Alternativa recomendada  |
: compatible              :                        :                          :
| :---------------------- | :--------------------- | :----------------------- |
| **Combinadores de       | `.card > .title`       | Aplica `.card-title`     |
: elementos secundarios** :                        : directamente o usa una   :
:                         :                        : clase compuesta          :
:                         :                        : (`.card.title`).         :
| **Combinadores de       | `div .title`           | Aplica una clase de      |
: descendientes**         :                        : utilidad plana           :
:                         :                        : directamente al elemento :
:                         :                        : de destino.              :
| **Combinadores de       | `input + label`, `h1 ~ | Usa enlaces de estado de |
: hermanos**              : p`                     : componentes o            :
:                         :                        : modificadores de clase   :
:                         :                        : directos.                :
| **Pseudoelementos**     | `.badge::before`,      | Renderiza componentes    |
:                         : `.badge\:\:after`      : secundarios explícitos   :
:                         :                        : (`<Text>`, `<Box>` o     :
:                         :                        : `<Image>`).              :
| **Pseudoclases          | `:nth-child()`,        | Aplica estilos           |
: estructurales**         : `\:first-child`,       : condicionales en JSX,    :
:                         : `\:has()`              : Kotlin o Dart según el   :
:                         :                        : índice del elemento.     :

## Diseño adaptable: `@media`, `<picture>` y `useMedia`

Aether resuelve las consultas de medios en tiempo de compilación para que una sola hoja de estilo siga siendo adaptable en la Web, Android e iOS:

* **Reglas `@media`**: las consultas de medios en CSS multiplataforma se compilan en casos de estilo condicionales en cada nodo. Los clientes web reciben reglas CSS `@media` estándar, mientras que los clientes de Android e iOS evalúan los casos de estilo en función del tamaño de la ventana en vivo, la orientación y el esquema de color. Las características multiplataforma compatibles son `min-width`, `max-width`, `min-height`, `max-height` (en `px`), `orientation` y `prefers-color-scheme`.
* **`<picture>`**: un elemento `<picture>` con elementos secundarios `<source media srcSet sizes type>` renderiza un `<picture>` nativo en la Web y se compila en un enlace de imagen adaptable en Android e iOS. Los formatos de imagen que los decodificadores móviles nativos no admiten (como AVIF o JPEG XL) se omiten en dispositivos móviles a favor del respaldo `<img>`. Los atributos de origen deben ser cadenas estáticas (`AE1085`).
* **`useMedia(query)`**: devuelve un booleano reactivo para el renderizado condicional (como cambiar una barra lateral de escritorio por una barra inferior móvil). No uses `useMedia` dentro de `style=`, `className=` ni propiedades de estilo (`AE1086`); escribe en su lugar una regla `@media` en tu hoja de estilo.

Las características de medios específicas de la Web (como `hover` o `pointer`) se evalúan como `false` en Android e iOS (`AE1054`). Los puntos de interrupción en unidades relativas a la fuente (como `em` o `rem`) emiten un error (`AE1055`); usa `px` en su lugar.

## Estilos exclusivos para la Web con `.web.css`

Si tu aplicación requiere reglas CSS específicas para la Web que no se aplican a dispositivos móviles (como CSS Grid, selectores complejos o pseudoelementos), coloca esas reglas en un archivo complementario con la extensión `.web.css`.

Para cualquier hoja de estilo declarada en `aether_app_config.json` (como `styles/theme.css`), Aether incluye automáticamente el archivo complementario `styles/theme.web.css` al compilar para la Web:

```text
src/
└── styles/
    ├── theme.css        # Multi-platform styles (Android, iOS, Web, Flutter)
    └── theme.web.css    # Web-only rules (CSS Grid, ::after, print styles)
```

Las reglas en los archivos `.web.css` se empaquetan para los clientes web y se
ignoran durante la compilación de clientes nativos.

## Inspección de estilos descartados con `styles.dropped.css`

Cuando el compilador de CSS encuentra selectores que no se pueden reducir a árboles de diseño móviles, emite diagnósticos del compilador y escribe las reglas descartadas en `dist/_aether/styles/styles.dropped.css`:

```css
/* Aether CSS Transcoder: Dropped Selectors Report
 * The selectors below were found in shared *.css files but cannot be
 * mapped to native client layout engines (Jetpack Compose, SwiftUI, and Flutter).
 * - To make these styles cross-platform, use flat utility classes.
 * - For web-only styles, move them to a companion *.web.css file.
 */

/* Dropped: .card > h3 (Child combinator)
   Suggestion: Direct tree combinators are not supported on native mobile runtimes. Apply class '.card-title' directly or use compound class (such as '.card.title'). */
.card > h3 {
  font-size: 20px;
  font-weight: 600;
}

/* Dropped: .badge::after (Pseudo-element)
   Suggestion: Pseudo-elements cannot be mapped to native mobile view trees. Render an explicit child <Text>, <Box>, or <Icon> component instead, or move web-only decorative rules to a companion *.web.css file. */
.badge::after {
  content: "NEW";
  margin-left: 4px;
}
```

## Comparación lado a lado

En el siguiente ejemplo se compara una tarjeta de producto escrita con
primitivas ambientales de diseño de Aether frente a marcado HTML estándar. Ambos
se compilan en el mismo árbol de diseño multiplataforma:

\=== "Primitivas ambientales de diseño"

```tsx
export function ProductCard({ item }: { item: { imageUrl: string; title: string } }) {
  const [likes, setLikes] = useState(0);

  return (
    <Box
      style={{
        padding: 16,
        backgroundColor: "var(--color-surface)",
        borderRadius: 12,
      }}
    >
      <Stack direction="vertical" spacing={12}>
        <Image
          src={item.imageUrl}
          alt={item.title}
          style={{ width: "100%", height: 200, borderRadius: 8 }}
        />
        <Text style={{ fontSize: 18, fontWeight: "bold" }}>
          {item.title}
        </Text>
        <Text style={{ color: "var(--color-text-muted)" }}>
          Likes: {likes}
        </Text>
        <Button title="Like" onClick={() => setLikes(l => l + 1)} />
      </Stack>
    </Box>
  );
}
```

=== "Marcado HTML estándar"

```tsx
export function ProductCard({ item }: { item: { imageUrl: string; title: string } }) {
  const [likes, setLikes] = useState(0);

  return (
    <div
      style={{
        padding: 16,
        backgroundColor: "var(--color-surface)",
        borderRadius: 12,
      }}
    >
      <div
        style={{
          display: "flex",
          flexDirection: "column",
          gap: 12,
        }}
      >
        <img
          src={item.imageUrl}
          alt={item.title}
          style={{ width: "100%", height: 200, borderRadius: 8, objectFit: "cover" }}
        />
        <h3 style={{ fontSize: 18, fontWeight: "bold", margin: 0 }}>
          {item.title}
        </h3>
        <p style={{ color: "var(--color-text-muted)", margin: 0 }}>
          {`Likes: ${likes}`}
        </p>
        <button onClick={() => setLikes(likes + 1)}>Like</button>
      </div>
    </div>
  );
}
```
