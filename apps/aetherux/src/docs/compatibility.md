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
title: "Compiler profiles and lean apps"
layout: "default"
---

Aether compiles declarative UI source code into multi-platform layouts without
requiring a client-side JavaScript engine for standard components and state. You
can configure compiler profiles to enforce diagnostic strictness, disable
scripting to produce lean applications, and use standard Compose, SwiftUI,
HTML/React, and Flutter/Dart idioms that lower directly to Aether's intermediate
representation.

For information on authoring stylesheets and design tokens, see [Design tokens and theming](theming).

## Compiler profiles

Aether provides three compiler profiles to balance rapid local prototyping against strict validation in production CI pipelines.

Configure the compiler profile in `aether_app_config.json` under the `compiler` key, or pass the `--profile` flag to `bin/aether build`:

```json
{
  "name": "MyAetherApp",
  "version": "1.0.0",
  "compiler": {
    "profile": "parity"
  }
}
```

The following table describes each compiler profile:

| Profile | Behavior | Recommended use case |
| :--- | :--- | :--- |
| **`permissive`** | Halts compilation only on fatal errors (`FATAL`). Standard diagnostic errors (such as `AE2101` and `AE2102`) and warnings don't halt the build. | Rapid prototyping, exploratory refactoring, and local experiments. |
| **`parity`** *(default)* | Halts compilation if any fatal error or standard compilation error occurs (`total_errors > 0`). Warnings don't halt the build. | Standard local development and feature testing. |
| **`strict`** | Halts compilation if any error or warning occurs (`total_errors > 0 || total_warnings > 0`). | Production release builds and CI quality gates. |

## Scripting and lean apps

By default, Aether enables client scripting, which embeds the Boa JavaScript engine on mobile platforms to execute imperative closures and companion scripts. If your application only uses declarative UI and built-in state actions, you can disable scripting to generate lean client bundles.

Configure the `scripting` setting in `aether_app_config.json`:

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

You can also override scripting from the command line:

```bash
bin/aether build --scripting disabled
```

On Android, `bin/aether build --platform=android` then builds and stages the lean core library, which omits the Boa engine.

### Action pruning

When you disable scripting, the compiler analyzes all event handlers and gestures:

* **Declarative actions**: Handlers that lower to declarative AST commands (such as `SetState`, `ToggleState`, `Navigate`, `Back`, `OpenUrl`, or `Parallel`) continue to execute natively on Android, iOS, Web, Windows, and Flutter.
* **Non-declarative actions**: Handlers containing imperative JavaScript closures that can't be lowered to declarative AST commands are pruned from the compiled `node.actions` map. Pruning prevents mobile touch listeners, gesture recognizers, and ripple animations from attaching to non-functional nodes.

When the compiler prunes an action, it emits diagnostic `AE2101` (`Severity: Error`).

### Script module omission

When scripting is disabled, the compiler omits the compiled `script_module` bytecode and source strings from the client bundle, reducing bundle size and memory usage.

When the compiler omits a script module, it emits diagnostic `AE2102` (`Severity: Error`).

### Client footprint reduction

Disabling scripting across your application reduces client binary size in two ways:

1. **Compile-time exclusion**: Script execution is disabled during compilation, producing a lean build without script engine overhead.
2. **Lean native targets**: Mobile harnesses link against the lean core library on Android and iOS, saving several megabytes in package size.

## Compiler diagnostics for lean apps

The following table lists the diagnostics emitted when building with scripting disabled:

| Code | Severity | Description | Resolution |
| :--- | :--- | :--- | :--- |
| **`AE2101`** | `Error` | Action omitted because the handler can't be lowered to declarative AST commands and scripting is disabled. | Rewrite the event handler using declarative actions (such as `onTap={() => setCount(c => c + 1)}` or `onClick={() => Aether.navigate("/home")}`), or set `"scripting": "enabled"` in `aether_app_config.json`. |
| **`AE2102`** | `Error` | Helper function omitted from the screen's script module because scripting is disabled. | Replace the helper with declarative commands and expressions, or set `"scripting": "enabled"` in `aether_app_config.json`. |

In `permissive` mode, compilation succeeds despite `AE2101` or `AE2102` errors. In `parity` and `strict` profiles, these errors halt compilation to prevent unintentional feature loss.

Route trust doesn't affect whether a script module is emitted: when scripting is enabled, an untrusted route outside `sandbox.trusted_routes` ships the same script module as a trusted route. The client runtime determines where that script executes—with host privileges for a trusted route, or inside the sandbox (Boa on mobile, or a `null`-origin iframe on the web) for an untrusted route. For untrusted routes, the compiler also enforces a limit of eight commands per event trigger (`AE1040`).

## HTML element aliases

When you write standard HTML elements in JSX, the compiler lowers them to multi-platform primitives while preserving their semantic HTML tags for web SSR and accessibility:

| HTML element | Compiler behavior | Recommended approach |
| :--- | :--- | :--- |
| `<div>`, `<section>`, `<main>`, `<article>`, `<header>`, `<footer>`, `<nav>`, `<aside>`, `<form>` | Lowers to `<Box>` (sets `role="form"` on `<form>` and propagates submit actions to child `<button type="submit">`). | Use `<Box>`, `<Stack>`, or semantic HTML containers directly. |
| `<span>`, `<label>`, `<p>` | Lowers to `<Text>` while preserving inline `<span>` vs. block `<p>` semantics. | Use `<Text>`, `<span>`, or `<p>` directly. |
| `<h1>` through `<h6>` | Lowers to `<Text>` with `a11yHeadingLevel` set to `1` through `6`. | Use `<h1>`–`<h6>` or `<Text a11yHeadingLevel={1}>`. |
| `<button>`, `<input type="button">`, `<input type="submit">` | Lowers to `<Button>` (inherits enclosing `<form onSubmit>` action if `type="submit"`). | Use `<Button>` or `<button>` directly. |
| `<a href="...">`, `<Link href="...">`, `<Link to="...">` | Lowers to an interactive link node with `Navigate` for internal routes or `OpenUrl` for external URLs. | Use `<Link href="...">` or `<a href="...">`. |
| `<img>`, `<input type="image">` | Lowers to `<Image>` (preserves `src`, `srcSet`, `alt`, `loading`, `decoding`, `fetchPriority`, `crossOrigin`, and `referrerPolicy`). | Use `<Image src="..." />` or `<img>`. See [Images, video, and audio](media). |
| `<video>` | Lowers to `<Video>` (preserves `src`, `poster`, `controls`, `autoPlay`, `loop`, `muted`, `playsInline`, `preload`, and `crossOrigin`). | Use `<Video src="..." />` or `<video>`. See [Images, video, and audio](media). |
| `<audio>` | Lowers to `<Audio>` (preserves `src`, `controls`, `autoPlay`, `loop`, `muted`, `preload`, and `crossOrigin`). | Use `<Audio src="..." />` or `<audio>`. See [Images, video, and audio](media). |
| `<iframe>` | Lowers to `<HTML>` sandboxed web view (preserves `srcDoc` or `src`, `params`, `sandbox`, and `title`). | Use `<HTML sourceHTML="..." />` or `<iframe>`. See [Sandboxed HTML and webviews](webviews). |
| `<canvas>` | Lowers to a 2D `<Canvas>` surface when `onDraw` / `draw` is provided, or a native canvas viewport. | Use `<svg>` or `<canvas onDraw={...} />`. See [SVG and Canvas graphics](graphics). |
| `<input>`, `<input type="text">`, `<textarea>` | Lowers to `<Input>` / `<TextArea>`. | Use `<Input>` or `<input>` directly. |
| `<input type="checkbox">` | Lowers to `<Checkbox>`. | Use `<Checkbox>` or `<input type="checkbox">`. |
| `<input type="radio">` | Lowers to `<RadioButton>`. | Use `<RadioButton>` or `<input type="radio">`. |
| `<select>` | Lowers to `<Picker>`. | Use `<Picker>` or `<select>`. |
| `<input type="date">` | Lowers to `<DatePicker>`. | Use `<DatePicker>` or `<input type="date">`. |
| `<table>`, `<thead>`, `<tbody>`, `<tfoot>`, `<tr>`, `<th>`, `<td>`, `<caption>`, `<colgroup>`, `<col>` | Lowers to structured table containers and cells with `a11yRole` (`row`, `columnheader`, `rowheader`, `cell`, `caption`) and `colSpan` / `rowSpan` metadata. | Use `<Table>`, `<TableRow>`, `<TableHeader>`, `<TableCell>`, or standard HTML `<table>` elements. |

## HTML and web attribute aliases

The compiler normalizes common web attributes and ARIA properties to multi-platform node properties:

| Web attribute | Compiler behavior | Recommended approach |
| :--- | :--- | :--- |
| `onClick={...}` | Lowers to the primary tap/click trigger (`onPress` / `onTap`). | Use `onClick={...}`, `onPress={...}`, or `onTap={...}`. |
| `class="..."` | Normalizes to `className`. | Use `className="..."`. |
| `colSpan={...}` / `colspan="..."` | Sets the cell's column span (`Modifier.colSpan(n)` in Kotlin). | Use `colSpan` or `Modifier.colSpan(n)`. |
| `rowSpan={...}` / `rowspan="..."` | Sets the cell's row span (`Modifier.rowSpan(n)` in Kotlin). | Use `rowSpan` or `Modifier.rowSpan(n)`. |
| `scope="col\|row"` | Sets `scope` and assigns `a11yRole="columnheader"` or `"rowheader"`. | Use `scope="col"` or `Modifier.tableScope("col")`. |
| `aria-label="..."`, `alt="..."` | Lowers to `a11yLabel`. | Use `a11yLabel="..."` or `alt="..."`. |
| `role="..."` | Lowers to `a11yRole`. | Use `a11yRole="..."` or `role="..."`. |
| `aria-hidden={true}` | Lowers to `a11yHidden`. | Use `a11yHidden={true}`. |
| `aria-description="..."`, `aria-describedby="..."` | Lowers to `a11yHint`. | Use `a11yHint="..."`. |
| `aria-level="..."` | Lowers to `a11yHeadingLevel`. | Use `a11yHeadingLevel={...}`. |
| `style={{ flexDirection: "row" }}` | Lowers to horizontal stack layout (`direction="horizontal"`). | Use `<Stack direction="horizontal">` or `<HStack>`. |
| `style={{ cornerRadius: ... }}` | Normalizes to `borderRadius`. | Use `borderRadius`. |
| `lang="..."` / `lang={...}` | Sets the node's `language_tag` (when literal) or `lang` state binding, and sets the default `locale` for formatter calls (`formatNumber`, `formatDateTime`, `formatRelativeTime`, `formatList`, `Intl.*`) in the subtree. | An explicit `locale` option on a formatter call overrides the inherited `lang` scope; passing runtime options inside a `lang` scope emits warning `AE2504`. |

## Supported hooks

The JSX compiler lowers standard React and Aether hooks at compile time:

| Hook | Compiler behavior | Recommended approach |
| :--- | :--- | :--- |
| `useRouter` | Returns `{ push, replace, back, prefetch }`. | Use `router.push()` or `Aether.navigate()`. |
| `useNavigate` | Returns a callable `navigate(to, { replace })` function with `-1` back support. | Use `useNavigate()` or `Aether.navigate()`. |
| `useEffect`, `useLayoutEffect` | `useEffect(fn, [])` lowers to `onAppear` and `onDisappear` actions on the owning node (`AE1027`), running after mount on every platform; a returned cleanup function becomes the `onDisappear` handler. Non-empty dependency arrays emit `AE1002`. Any hook call that would otherwise remain in the script module emits `AE2107` and is omitted. | Prefer declarative lifecycle triggers (`onAppear`, `onDisappear`, `onChange`) or `useQuery` / `useEntitySet`. |
| `useMemo` | Unwraps `useMemo(() => expr, deps)` (including block bodies with `const` declarations) at compile time into a reactive CEL binding. | Use standard expressions or `useMemo`. |
| `useCallback` | Unwraps `useCallback(fn, deps)` at compile time so event handlers (`onClick={handleSave}`) lower directly to declarative AST commands. | Pass callback functions or `useCallback` handlers directly. |
| `useRef` | Maps to element identity keys (`id`). | Use component `id` props or state variables. |
| `useId` | Generates a deterministic compile-time string ID. | Use semantic string IDs (such as `id="pricing"`) or `useId()`. |

## Supported component and control-flow patterns

The compiler lowers React component declarations, control-flow guards, and prop-forwarding patterns at compile time:

| Pattern                 | Compiler behavior       | Notes                    |
| :---------------------- | :---------------------- | :----------------------- |
| `function Comp(props)   | Inlined at call sites   | Supports default         |
: {}` and `const Comp =   : across module and file  : parameter values, nested :
: (props) => ...`         : boundaries (`export     : destructuring, and JSX   :
:                         : const`, `export         : child-position           :
:                         : default`), or nested    : render-helper calls      :
:                         : inside another          : (`{renderChip(x)}`).     :
:                         : component body with     : Mutable `let` / `var`    :
:                         : lexical scope capture   : component bindings emit  :
:                         : and per-instance state. : `AE1047`.                :
| `React.memo(Comp)` and  | Unwrapped transparently | The second `ref`         |
: `forwardRef((props,     : at compile time.        : parameter of             :
: ref) => ...)`           :                         : `forwardRef` binds the   :
:                         :                         : caller's `ref={...}`     :
:                         :                         : attribute.               :
| Early-return `if` /     | Synthesizes mutually    | Statically known boolean |
: `else` guards (`if      : exclusive               : or literal conditions    :
: (loading) return        : `render_condition`      : prune dead branches at   :
: <Spinner />;`)          : guards across returned  : compile time.            :
:                         : branches.               :                          :
| `switch (disc) { case   | Synthesizes equality    | Supports multi-case      |
: ...\: return <View />;  : and fallback guards for : fallthrough into a       :
: }`                      : each returning case.    : shared `return`.         :
| Rest-prop destructuring | Expands statically      | Explicit attributes      |
: (`const { a, ...rest    : known and forwarded     : written after            :
: } = props`) and JSX     : prop maps onto both     : `{...rest}` override     :
: spread (`<Box {...rest} : custom components and   : earlier spread keys;     :
: />`)                    : native host elements.   : `style` objects merge in :
:                         :                         : source order.            :
| Component passed as a   | Inlines the referenced  | A ternary between two    |
: prop (`<Icon />` where  : component, whether      : components renders both  :
: `Icon` is a prop or     : passed in, forwarded,   : behind                   :
: local variable)         : or defaulted.           : `render_condition`       :
:                         :                         : guards; a non-component  :
:                         :                         : value emits `AE1047`.    :
| Static JSX lookup maps  | Lowers `const`          | Supports literal         |
: and arrays              : object/array tables of  : string/number keys,      :
: (`{VIEWS[tab] ??        : JSX elements into       : array element            :
: <Fallback />}`)         : mutually exclusive      : projections              :
:                         : `render_condition`      : (`STEPS[i].panel`), and  :
:                         : branches.               : optional `??` / `||` JSX :
:                         :                         : fallbacks.               :

Always call hooks at the top of a component body before any early `return`. Calling a hook after an early-return guard clause emits warning `AE1071`, and declaring a hook inside a conditional return branch emits error `AE1071`.

```jsx
import { memo, forwardRef } from "react";

// React.memo and forwardRef wrappers are unwrapped transparently at compile time
export const ActionButton = memo(
  forwardRef(({ label, variant = "primary", ...rest }, ref) => {
    return <Button ref={ref} variant={variant} {...rest} title={label} />;
  })
);
```

## Supported collection and string expressions

Aether lowers array comprehensions, static object iteration, and string and array methods into native CEL AST calls evaluated identically on Android, iOS, Web, Windows, and Flutter:

| Expression                | Compiled form         | Behavior                 |
| :------------------------ | :-------------------- | :----------------------- |
| `arr.map(fn)`,            | CEL comprehension     | Supports `(item, index,  |
: `arr.filter(fn)`,         :                       : array)` / `(acc, item,   :
: `arr.reduce(fn, init?)`   :                       : index, array)`           :
:                           :                       : parameters, identifier,  :
:                           :                       : object (`({ id, name =   :
:                           :                       : "N/A" })`), and array    :
:                           :                       : (`([k, v])`)             :
:                           :                       : destructuring, and pure  :
:                           :                       : block bodies             :
:                           :                       : (`const`/`let`,          :
:                           :                       : `if`/`switch`, bounded   :
:                           :                       : loops, `return`);        :
:                           :                       : omitting `init` folds    :
:                           :                       : from the first element   :
:                           :                       : (`null` when empty).     :
| `arr.find(fn)`,           | CEL comprehension     | `find` / `findLast`      |
: `arr.findLast(fn)`,       :                       : return the matching      :
: `arr.findIndex(fn)`,      :                       : element or `null`;       :
: `arr.findLastIndex(fn)`,  :                       : `findIndex` /            :
: `arr.some(fn)`,           :                       : `findLastIndex` return   :
: `arr.every(fn)`           :                       : the matching index or    :
:                           :                       : `-1`; `some` and `every` :
:                           :                       : return booleans with     :
:                           :                       : short-circuit            :
:                           :                       : evaluation.              :
| `arr.flatMap(fn)`         | CEL comprehension     | Flattens one level; list |
:                           : over `concat`         : results are spliced in   :
:                           :                       : and scalar values are    :
:                           :                       : kept.                    :
| `[...a, x, ...b]`, `{     | `[].concat(a, [x],    | Spreads lists into a     |
: ...obj, [k]\: v }`        : b)`, CEL map merge    : list literal and lowers  :
:                           :                       : both static and dynamic  :
:                           :                       : object spreads (and      :
:                           :                       : computed keys) directly  :
:                           :                       : to native CEL map        :
:                           :                       : expressions.             :
| `clsx(...)`,              | Static class list or  | Folds static arguments   |
: `classnames(...)`         : CEL string/ternary    : at compile time and      :
:                           :                       : lowers dynamic strings,  :
:                           :                       : `&&` guards, arrays, and :
:                           :                       : `{ class\: cond }`       :
:                           :                       : objects.                 :
| `helper(x)` (module-level | Inlined CEL or        | `const` bindings, `if    |
: helper)                   : derived state slot    : (...) return` guards,    :
:                           :                       : and transitive helper    :
:                           :                       : calls inline to CEL;     :
:                           :                       : imperative helpers       :
:                           :                       : derive at runtime.       :
| `Object.keys(obj)`,       | Compile-time folded   | Folds static object      |
: `Object.values(obj)`,     : list or unrolled JSX  : literals, module         :
: `Object.entries(obj)`     : nodes                 : constants, and forwarded :
:                           :                       : prop maps in both value  :
:                           :                       : expressions and          :
:                           :                       : `.map(...)` JSX          :
:                           :                       : children.                :
| `arr.join(sep?)`,         | `join(arr, sep)`,     | `join` defaults the      |
: `str.split(sep)`          : `split(str, sep)`     : separator to `","` and   :
:                           :                       : renders `null` elements  :
:                           :                       : as `""`.                 :
| `str.padStart(len,        | `padStart`, `padEnd`, | Performs UTF-16          |
: fill?)`, `str.padEnd(len, : `repeat`              : code-unit padding and    :
: fill?)`,                  :                       : repetition matching      :
: `str.repeat(count)`       :                       : ECMA-262.                :
| `strOrArr.at(i)`,         | `at(receiver, i)`,    | `at` supports negative   |
: `str.charAt(i)`           : `charAt(str, i)`      : indices from the end;    :
:                           :                       : `charAt` returns `""`    :
:                           :                       : when out of bounds.      :
| `strOrArr.indexOf(needle, | `indexOf`, `concat`   | Performs substring or    |
: from?)`,                  :                       : strict element index     :
: `strOrArr.concat(...)`    :                       : search (`-1` when        :
:                           :                       : absent) and string or    :
:                           :                       : array concatenation.     :
| `parseInt(s, radix?)`,    | `parseInt`,           | Parses integers (radices |
: `Number.parseInt(...)`,   : `parseFloat`, CEL     : `2`–`36` or `0x` hex     :
: `parseFloat(s)`,          : numeric predicates    : auto-detection) and      :
: `isNaN(x)`, `isFinite(x)` :                       : floats, and evaluates    :
: `Number.isFinite(x)`,     :                       : ECMA-262 numeric         :
: `Number.isInteger(x)`,    :                       : predicates (`isNaN`,     :
: `Number.isSafeInteger(x)` :                       : `isFinite`,              :
:                           :                       : `Number.isInteger`,      :
:                           :                       : `Number.isSafeInteger`). :

## Supported formatting APIs

Aether compiles number and date/time formatting expressions into declarative CEL
calls (`formatNumber`, `formatDateTime`, `formatRelativeTime`, `formatList`,
`toFixed`, `toExponential`, `toPrecision`) evaluated by the host platform's
native locale engine (`android.icu` on Android, Foundation formatters on iOS,
`Intl` on Web, ICU / `CultureInfo` on Windows, and ICU / `intl` on Flutter):

| Source API (Compose, SwiftUI, JSX, or Flutter)               | Compiled CEL AST           | Behavior and options                  |
| :----------------------------------------------------------- | :------------------------- | :------------------------------------ |
| `formatNumber(n, presetOrOptions?)`                          | `formatNumber(n,           | Formats a number or numeric string in |
:                                                              : presetOrOptions)`          : the active locale                     :
:                                                              :                            : (`sys.deviceLocale`, falling back to  :
:                                                              :                            : `sys.locale`, or an explicit `locale` :
:                                                              :                            : option). Supports string presets      :
:                                                              :                            : (`"decimal"`, `"integer"`,            :
:                                                              :                            : `"percent"`, `"compact"`,             :
:                                                              :                            : `"currency\:<ISO-4217>"`) or an       :
:                                                              :                            : `Intl.NumberFormat` options map       :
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
| `n.toLocaleString(locale?, opts?)` (non-`Date` receiver)     | `formatNumber(n, opts ∪    | Lowers to `formatNumber`, preserving  |
:                                                              : {locale})`                 : any BCP 47 `locale` argument or       :
:                                                              :                            : `opts` map.                           :
| `new Intl.NumberFormat(locale?, opts?).format(n)`            | `formatNumber(n, opts ∪    | Lowers inline `Intl.NumberFormat`     |
:                                                              : {locale})`                 : instantiation and `.format(n)` to     :
:                                                              :                            : `formatNumber`.                       :
| `n.toFixed(digits?)` / `toFixed(n, digits?)`                 | `toFixed(n, digits)`       | Locale-independent fixed-point        |
:                                                              :                            : formatting following ECMA-262         :
:                                                              :                            : `Number.prototype.toFixed` (`"."`     :
:                                                              :                            : decimal separator, no grouping).      :
:                                                              :                            : Concatenating `toFixed` into UI text  :
:                                                              :                            : (such as `'$' + x.toFixed(2)`)        :
:                                                              :                            : triggers the                          :
:                                                              :                            : `aether-ux/prefer-format-number` lint :
:                                                              :                            : rule.                                 :
| `n.toExponential(digits?)`, `n.toPrecision(precision?)`      | `toExponential(n,          | Locale-independent exponential and    |
:                                                              : digits)`, `toPrecision(n,  : significant-digit formatting          :
:                                                              : precision)`                : following ECMA-262                    :
:                                                              :                            : `Number.prototype.toExponential` and  :
:                                                              :                            : `Number.prototype.toPrecision`.       :
| `formatDateTime(ts, presetOrOptions?)`                       | `formatDateTime(ts,        | Formats an epoch-millisecond          |
:                                                              : presetOrOptions)`          : timestamp or ISO-8601 string in the   :
:                                                              :                            : active locale. Supports string        :
:                                                              :                            : presets (`"date"`, `"short"`,         :
:                                                              :                            : `"medium"`, `"long"`, `"full"`,       :
:                                                              :                            : `"time"`, `"datetime"`, `"relative"`, :
:                                                              :                            : `"iso"`) or an `Intl.DateTimeFormat`  :
:                                                              :                            : options map (`dateStyle`,             :
:                                                              :                            : `timeStyle`, `year`, `month`, `day`,  :
:                                                              :                            : `weekday`, `hour`, `minute`,          :
:                                                              :                            : `second`, `hour12`, `timeZone`,       :
:                                                              :                            : `locale`).                            :
| `new Date(ts).toLocaleString(locale?, opts?)`,               | `formatDateTime(ts, opts ∪ | Lowers `Date` locale formatting       |
: `.toLocaleDateString(...)`, `.toLocaleTimeString(...)`       : {locale})`                 : methods to `formatDateTime`.          :
| `new Intl.DateTimeFormat(locale?, opts?).format(ts)`         | `formatDateTime(ts, opts ∪ | Lowers inline `Intl.DateTimeFormat`   |
:                                                              : {locale})`                 : instantiation and `.format(ts)` to    :
:                                                              :                            : `formatDateTime`.                     :
| `formatRelativeTime(value, unit, opts?)`                     | `formatRelativeTime(value, | Formats `value` `unit`s from now      |
:                                                              : unit, opts)`               : (`"in 2 days"`, `"3 hr. ago"`).       :
:                                                              :                            : `unit` is `year`, `quarter`, `month`, :
:                                                              :                            : `week`, `day`, `hour`, `minute`, or   :
:                                                              :                            : `second`; options are `numeric`       :
:                                                              :                            : (`"always"` or `"auto"`), `style`     :
:                                                              :                            : (`long`, `short`, `narrow`), and      :
:                                                              :                            : `locale`.                             :
| `new Intl.RelativeTimeFormat(locale?, opts?).format(value,   | `formatRelativeTime(value, | Lowers inline                         |
: unit)`                                                       : unit, opts ∪ {locale})`    : `Intl.RelativeTimeFormat`             :
:                                                              :                            : instantiation to                      :
:                                                              :                            : `formatRelativeTime`.                 :
| `formatList(items, opts?)`                                   | `formatList(items, opts)`  | Joins a list into localized prose     |
:                                                              :                            : (`"a, b, and c"`). Options are `type` :
:                                                              :                            : (`conjunction`, `disjunction`,        :
:                                                              :                            : `unit`), `style` (`long`, `short`,    :
:                                                              :                            : `narrow`), and `locale`.              :
| `new Intl.ListFormat(locale?, opts?).format(items)`          | `formatList(items, opts ∪  | Lowers inline `Intl.ListFormat`       |
:                                                              : {locale})`                 : instantiation to `formatList`.        :
| `NumberFormat.getNumberInstance(locale?)` /                  | `formatNumber(n, opts)`    | In Kotlin, lowers                     |
: `getIntegerInstance` / `getPercentInstance` /                :                            : `java.text.NumberFormat` and          :
: `getCurrencyInstance` / `CompactDecimalFormat.getInstance`   :                            : `android.icu.text.NumberFormat` /     :
: (`.format(n)`)                                               :                            : `CompactDecimalFormat` chains         :
:                                                              :                            : (including `.apply { currency = ...;  :
:                                                              :                            : minimumFractionDigits = ... }`) to    :
:                                                              :                            : `formatNumber`.                       :
| `String.format(locale?, fmt, n)` / `"%.2f".format(n)` /      | `formatNumber(n, opts)` or | In Kotlin, lowers single-specifier    |
: `"%,d".format(n)`                                            : `toFixed(n, d)`            : `"%.Nf".format(n)` and                :
:                                                              :                            : `String.format(locale?, "%.Nf", n)`   :
:                                                              :                            : to `formatNumber` (or `toFixed(n, N)` :
:                                                              :                            : when `Locale.ROOT` is used without    :
:                                                              :                            : grouping); `"%,d"` and `"%d"` lower   :
:                                                              :                            : to `formatNumber(n, "integer")`.      :
| `DateFormat.getDateInstance` / `getTimeInstance` /           | `formatDateTime(ts,        | In Kotlin, lowers `DateFormat`        |
: `getDateTimeInstance` (`.format(ts)`),                       : presetOrOptions)`          : factories and                         :
: `DateUtils.getRelativeTimeSpanString(ts)`                    :                            : `DateUtils.getRelativeTimeSpanString` :
:                                                              :                            : to `formatDateTime`.                  :
| `DateUtils.getRelativeTimeSpanString(ts, now,                | `formatRelativeTime(...)`  | With `now =                           |
: minResolution)`                                              : / `formatDateTime(ts,      : System.currentTimeMillis()`, lowers   :
:                                                              : 'relative')`               : to the auto-unit `'relative'` preset; :
:                                                              :                            : otherwise selects seconds, minutes,   :
:                                                              :                            : hours, days, or `medium` date based   :
:                                                              :                            : on `minResolution`.                   :
| `RelativeDateTimeFormatter.getInstance(locale?).format(...)` | `formatRelativeTime(±q,    | In Kotlin, lowers ICU relative        |
:                                                              : unit, opts)`               : formatting (`LAST`/`NEXT` sign the    :
:                                                              :                            : quantity, and absolute units use      :
:                                                              :                            : `numeric\: "auto"`).                  :
| `ListFormatter.getInstance(locale?, Type?,                   | `formatList(items, opts)`  | Maps `Type.AND`/`OR`/`UNITS` to       |
: Width?).format(items)`                                       :                            : `conjunction`/`disjunction`/`unit`    :
:                                                              :                            : and `Width.WIDE`/`SHORT`/`NARROW` to  :
:                                                              :                            : `long`/`short`/`narrow`.              :

### `Date` vs. number disambiguation for `.toLocaleString()`

Because JavaScript's `.toLocaleString()` exists on both `Number.prototype` and `Date.prototype`, the JSX compiler disambiguates receivers at compile time:

1. **`Date` receivers**: `new Date(x).toLocaleString(...)`, `.toLocaleDateString(...)`, `.toLocaleTimeString(...)`, identifiers with date/time names (`date`, `time`, `timestamp`, `createdAt`, `updatedAt`), or options literals containing date/time keys (`dateStyle`, `timeStyle`, `year`, `month`, `day`, `weekday`, `hour`, `minute`, `second`, `timeZone`) lower to `formatDateTime`.
2. **Numeric receivers**: All other receivers (such as `state.price.toLocaleString()`, `count.toLocaleString('de-DE')`, or `(total * 1.08).toLocaleString('en-US', { style: 'currency', currency: 'USD' })`) lower to `formatNumber`.

## Supported i18n APIs

Aether compiles `react-i18next` and Compose resource APIs to the same `formatMessage(key, params)` binding, resolved against the screen's message catalog in `sys.locale`. See [Internationalization](i18n) for details on catalogs, locale negotiation, and RTL layout:

| Source API | Compiled form | Notes |
| :--- | :--- | :--- |
| `useTranslation(ns?, { keyPrefix? })` | Binds `t` and `i18n` for the component | `lng` is rejected because a screen carries one active locale. |
| `t(key, opts?)`, `i18n.t(...)`, `Aether.i18n.t(...)` | `formatMessage(key, params)` | Supports `count`, `ordinal`, `context`, `defaultValue`, `ns`, `ns:key`, selectors (`t($ => $.a.b)`), and static-prefix templates. |
| `i18n.language`, `i18n.resolvedLanguage` | `sys.locale` | Reads the active BCP 47 locale tag. |
| `i18n.dir()` / `i18n.dir("ar")` | `sys.dir` / folded `"rtl"` | Passing a dynamic tag argument emits `AE1058`. |
| `i18n.changeLanguage(tag?)` | `SET_LOCALE` action | Persists the locale choice and re-renders; a malformed literal tag emits `AE2105`. |
| `stringResource(Res.string.id, args...)` | `formatMessage(key, params)` | Positional arguments bind to placeholders in order; `"name" to v` binds by name. |
| `pluralStringResource(Res.plurals.id, count, args...)` | `formatMessage(key, { count, ... })` | Resolves CLDR plural categories. |
| `AppCompatDelegate.setApplicationLocales(...)` | `SET_LOCALE` action | Passing an empty locale list resets to the device locale. |
| `<Trans i18nKey values? components? count? context? ns? defaults? />` | `Text` with `formatMessage` and `formatMessageRuns` | Catalog tags (`<b>`, `<strong>`, `<i>`, `<em>`, `<code>`, `<br/>`, `<link>`, `<0>`) style runs through the `components` map. |
| `<Translation>`, `returnObjects`, `i18n.on`, `withTranslation`, `<I18nextProvider>` | Rejected with a diagnostic | The compiler diagnostic names the supported replacement API. |

## Cross-platform CSS animations and keyframes

Aether converts standard CSS `@keyframes` and animation utility classes into native multi-platform animation tracks:

| Pattern               | Compilation behavior  | Native client target         |
| :-------------------- | :-------------------- | :--------------------------- |
| `@keyframes <name> {  | Parsed into typed     | Retained in the web          |
: 0% { ... } 100% { ... : `AnimationTrack`      : stylesheet and compiled to   :
: } }`                  : stops (opacity,       : native animation             :
:                       : scale, rotation,      : configurations.              :
:                       : translation,          :                              :
:                       : background color).    :                              :
| `.animate-pulse`      | Infinite pulse        | Native                       |
:                       : animation (`opacity\: : `rememberInfiniteTransition` :
:                       : 1 -> 0.5 -> 1`).      : (Compose), `withAnimation`   :
:                       :                       : (SwiftUI), and               :
:                       :                       : `AnimationController`        :
:                       :                       : (Flutter).                   :
| `.animate-spin`       | Infinite 360-degree   | Native `graphicsLayer`       |
:                       : rotation              : rotation (Compose),          :
:                       : (`transform\:         : `rotationEffect` (SwiftUI),  :
:                       : rotate(0deg) ->       : and `RotationTransition`     :
:                       : rotate(360deg)`).     : (Flutter).                   :
| `.animate-ping`       | Expanding scale and   | Native multi-track scale and |
:                       : fade effect (`scale\: : alpha animation.             :
:                       : 1 -> 2`, `opacity\: 1 :                              :
:                       : -> 0`).               :                              :
| `.animate-bounce`     | Continuous vertical   | Native Y-translation         |
:                       : bounce (`transform\:  : keyframe sequence.           :
:                       : translateY(-25%)`).   :                              :
| `animation: "pulse 2s | Shorthand parsed into | Native Jetpack Compose,      |
: ease-in-out           : multi-track keyframe  : SwiftUI, and Flutter         :
: infinite"`            : specifications.       : declarative animation        :
:                       :                       : runtime.                     :

## Unsupported CSS selectors on native clients

Because Jetpack Compose, SwiftUI, and Flutter construct layout trees from
component properties rather than a global DOM tree, complex CSS combinators
can't be resolved across native widget trees and are dropped during native
compilation:

| Unsupported selector    | Example                | Recommended alternative  |
: pattern                 :                        :                          :
| :---------------------- | :--------------------- | :----------------------- |
| **Child combinators**   | `.card > .title`       | Apply `.card-title`      |
:                         :                        : directly or use a        :
:                         :                        : compound class           :
:                         :                        : (`.card.title`).         :
| **Descendant            | `div .title`           | Apply a flat utility     |
: combinators**           :                        : class directly to the    :
:                         :                        : target element.          :
| **Sibling combinators** | `input + label`, `h1 ~ | Use component state      |
:                         : p`                     : bindings or direct class :
:                         :                        : modifiers.               :
| **Pseudo-elements**     | `.badge::before`,      | Render explicit child    |
:                         : `.badge\:\:after`      : components (`<Text>`,    :
:                         :                        : `<Box>`, or `<Image>`).  :
| **Structural            | `:nth-child()`,        | Apply conditional styles |
: pseudo-classes**        : `\:first-child`,       : in JSX, Kotlin, or Dart  :
:                         : `\:has()`              : based on the item index. :

## Responsive design: `@media`, `<picture>`, and `useMedia`

Aether resolves media queries at build time so a single stylesheet stays
responsive across Android, iOS, Web, and Flutter:

*   **`@media` rules**: Media queries in multi-platform CSS compile into
    conditional style cases on each node. Web clients receive standard `@media`
    CSS rules, while Android, iOS, and Flutter clients evaluate the style cases
    against the live window size, orientation, and color scheme. Supported
    cross-platform features are `min-width`, `max-width`, `min-height`,
    `max-height` (in `px`), `orientation`, and `prefers-color-scheme`.
*   **`<picture>`**: A `<picture>` element with
    `<source media srcSet sizes type>` children renders a native `<picture>` on
    the web and compiles into a responsive image binding on Android, iOS, and
    Flutter. Image formats that native decoders don't support (such as AVIF or
    JPEG XL) are skipped on native clients in favor of the `<img>` fallback.
    Source attributes must be static strings (`AE1085`).
* **`useMedia(query)`**: Returns a reactive boolean for conditional rendering (such as swapping a desktop sidebar for a mobile bottom bar). Don't use `useMedia` inside `style=`, `className=`, or style props (`AE1086`); write an `@media` rule in your stylesheet instead.

Web-specific media features (such as `hover` or `pointer`) evaluate to `false` on native clients (`AE1054`). Breakpoints in font-relative units (such as `em` or `rem`) emit an error (`AE1055`); use `px` instead.

## Web-only styles with `.web.css`

If your application requires web-specific CSS rules that don't apply to native clients (such as CSS Grid templates, complex selectors, or pseudo-elements), place those rules in a companion file with the `.web.css` extension.

For any stylesheet declared in `aether_app_config.json` (such as `styles/theme.css`), Aether automatically includes the companion `styles/theme.web.css` file when building for the web:

```text
src/
└── styles/
    ├── theme.css        # Multi-platform styles (Android, iOS, Web, Flutter)
    └── theme.web.css    # Web-only rules (CSS Grid, ::after, print styles)
```

Rules in `.web.css` files are bundled for web clients and ignored during native client compilation.

## Inspect dropped styles with `styles.dropped.css`

When the CSS compiler encounters selectors that can't be lowered to mobile layout trees, it emits compiler diagnostics and writes the dropped rules to `dist/_aether/styles/styles.dropped.css`:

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

## Side-by-side comparison

The following example compares a product card written with Aether primitives against standard HTML markup. Both compile to the same multi-platform layout tree:

=== "Aether primitives"

```jsx
import { Box, Stack, Text, Image, Button, useState } from 'aether';

export function ProductCard({ item }) {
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

=== "Standard HTML markup"

```jsx
import { useState } from 'aether';

export function ProductCard({ item }) {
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
