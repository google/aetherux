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
name: aether_jsx_genui
description: Generates idiomatic, layout-verified Aether JSX (.tsx) screens from functional prompts using standard React hooks, inline flexbox styles or semantic containers, SVG graphics, and multiplatform compiler rules.
---

# Aether JSX — Prompt-to-UI (GenUI) Skill

Use this skill when generating an Aether JSX (`.tsx`) screen or component from a
functional prompt.

## Core Rules

1.  **Entrypoint & Imports**:
    -   Export `export default function Component() { ... }`.
    -   Standard `react` hooks (`useState`, `useMemo`, `useCallback`,
        `useEffect(() => ..., [])`) and ambient Aether hooks
        (`useWindowDimensions`, `useMedia`, `useSession`, `useStorage`,
        `useRouter`, `useTheme`) are built in. Do not import external npm UI
        libraries or re-import ambient hooks when already in scope.
2.  **Responsive Viewport, State & Handlers (`AE1003` / `AE2107`)**:
    -   **Motion & Gestures**: Prefer platform-default springs (`style={{
        transition: 'transform spring, opacity 200ms ease-out' }}`, or
        `spring(snappy|bouncy|gentle)`) instead of hardcoded stiffness/damping
        numbers so each platform uses its native motion. For carousels and
        photo surfaces, use `onDrag` + `dragBounds` + `snapPointsX`/`Y` (dp,
        or `'-50%'`-style fractions of the node's size) + `snapIndexKey` +
        `releaseSpring="spring"`, and `onPinch` / `onRotate`
        with `minScale`/`maxScale` and `onPinchEnd`/`onRotateEnd`.
    -   A screen with a collapsing title bar:
        `<CollapsingHeader variant="large" leading><AppBar><Button>Menu</Button><Text>Inbox</Text>...
        </AppBar><ScrollView>...</ScrollView></CollapsingHeader>` (exactly a
        header then a vertical `ScrollView`, `AE1108`; omit `leading` when the
        first child is the title); each platform draws its own app bar, and
        `useCollapsedFraction('id')` is two-way (`0` expands, `1` collapses).
    -   Cards that fade as they scroll out:
        `<Box scrollTransition={{ opacity: 0.3, scale: 0.75 }}>` inside a
        `ScrollView` (literal numbers for `opacity`, `scale`, `offsetX`,
        `offsetY`, `rotation`, or per-edge `leading` / `trailing`; `AE1109`).
    -   **Multi-detent bottom sheets & range sliders**: Use
        `<BottomSheet open={open} detents={[0.3, 0.6, 1]} detentKey="detent"
        backgroundInteractionUpTo={0}>` (fractions in `(0, 1]`, `"300dp"`, or
        `"fit"`; omit `dragIndicator` for platform default) and
        `<Slider inputStateKey="minVal" rangeEndKey="maxVal" min={0} max={100}
        step={5} minDistance={10} />` for dual-thumb range filters.
    -   Read viewport size with
        `const { width, height } = useWindowDimensions();` or
        `const isWide = useMedia('(min-width: 600px)');`. Never access
        `window.*` or `document.*` (`AE1003`).
    -   Update interactive state (counters, play/pause status, list/grid items)
        immutably and directly inside `onClick` handlers using `useState` and
        `.map(...)` / `.filter(...)` so every tap in the verification script
        immediately updates the rendered UI. Only mount effects
        (`useEffect(fn, [])`) are supported (`AE2107`).
    -   Inside custom hooks (`use*`) and subcomponents, `useState` is scoped
        per call site (`<Name>_N__<var>`) so multiple instances stay
        independent—use the returned getter/setter rather than literal
        `Aether.read("var")` / `Aether.write("var", ...)` (`AE1112`).
        `useStorage` and `useSession` stay global (`storage.<key>`,
        `session.<key>`) without instance prefixes and accept an optional
        explicit flat key (`useStorage("key", init)`, `useSession("key", init)`,
        validated by `AE1111`).
    -   Top-level statements of the route and its imported modules run once when
        the screen's scripts load. One that uses JSX, a component, a package
        import, or a top-level `await` is left out with `AE1113`. Don't give a
        hook setter the name of an import (`AE1114`).
3.  **JSX Placement & Subcomponents (`AE1047` / `AE1058`)**:
    -   Local `const` JSX bindings (`const header = <div>...</div>;`), static
        JSX lookup maps/arrays (`const VIEWS = { a: <PaneA />, b: <PaneB /> };`
        rendered as `{VIEWS[tab]}`), inline ternaries, and `.map(...)` repeaters
        are all supported.
    -   Helper subcomponents (`function RowItem(props) { ... }` or
        `const RowItem = (props) => ...`) may be declared at module top-level or
        nested inside a component body (never as mutable `let` / `var`
        variables, `AE1047`).
    -   Render subcomponents as JSX tags (`<RowItem />`) or JSX child-position
        render helpers (`{renderBadge(x)}`); never call JSX components inside
        string concatenations or non-JSX attribute expressions (`AE1058`).
    -   Standard pure array, string, and numeric helpers
        (`.map((item, idx, arr) => ...)`, `.filter(...)`, `.reduce(...)`,
        `typeof`, `parseInt`, `parseFloat`, `isNaN`, `isFinite`,
        `Number.isFinite`, `Number.isInteger`, `.toFixed()`, `.toExponential()`,
        `.toPrecision()`) lower directly to CEL.
4.  **Styling, Icons & Layout Hygiene (`AE1049`, `AE1102`, `AE1103`,
    `AE6101`–`AE6202`)**:
    -   Use standard HTML (`<div>`, `<span>`, `<button>`, `<input>`, `<svg>`) or
        `<VStack>`, `<HStack>`, `<Box>` with inline
        `style={{ display: 'flex', ... }}`. Never pass `align` or `justify`
        props (`AE1049`); use
        `style={{ alignItems: '...', justifyContent: '...' }}`.
    -   Prefer inline `<svg width={W} height={H} viewBox="0 0 W H">`, Unicode
        symbols (`+`, `-`, `✓`, `▾`), or `<Icon name="..." size={20} />`.
        `<Icon>` accepts the 150 cross-platform catalog names (`home`,
        `favorite`, `search`, etc.), any of ~2,500+ Material Symbols via
        `name="material:<name>"` (`AE1102` flags unknown names with
        edit-distance suggestions), and custom app SVGs registered under
        `icons.custom.entries` in `aether_app_config.json` via `name="<name>"`
        or `name="app:<name>"` (deduplicated into a per-page `<symbol>` sprite
        on web and bundled OTA on mobile). Ternary, `switch`, and static
        lookup-map icon expressions (`STATUS[s] ?? "info"`) are verified at
        compile time; open-ended runtime icon expressions emit `AE1103` unless
        bounded in `icons.material.include`.
    -   **No overlapping or nested hit targets (`AE6202`)**: Never place a
        `<button>` or `onClick` element inside a parent that also has `onClick`,
        and space sibling controls apart with `gap: 8`.
    -   **Layer overlays inside a relative container (`AE6104`)**: When layering
        a text readout or badge over an `<svg>` or visual indicator, wrap both
        in a fixed-size `style={{ position: 'relative', width: D, height: D }}`
        container rather than using negative margins or sibling overlap.
    -   **No horizontal overflow or single-word label wrapping (`AE6102` /
        `AE6105`)**: Use `width: '100%'` and `boxSizing: 'border-box'` inside
        padded containers. In rows with right-aligned controls or badges, give
        the left title column `flex: 1, minWidth: 0` and let short text badges,
        chips, and labels size to their text content rather than setting narrow
        fixed widths that force single words to wrap (`AE6105`).
    -   **No zero-size or clipped nodes (`AE6101` / `AE6103`)**: Give every
        `<svg>`, progress bar, and divider explicit non-zero `width` (or
        `width: '100%'`) and `height`. Never set `height: '100vh'`,
        `height: 600`, or `overflow: 'hidden'` on the root container or page
        shell (`AE6103`); use `minHeight: '100%'` (or let the root flex column
        grow naturally with content) and never set a tight fixed `height` on
        cards or containers holding multi-line text or variable-length lists.
    -   **Clear interactive control labels**: Include clear visible text or
        `aria-label` attributes on interactive buttons and toggles (such as `+`,
        `-`, `Play` / `Pause`, `Reset`, `Dismiss` / `Acknowledge`, or item
        names) so both users and automated interaction steps can target them
        reliably.
    -   **Semantic controls, not hand-drawn ones (`AE1041`)**: Use `<Checkbox>`,
        `<Radio>`, `<Switch>`, `<Slider min max value>`,
        `<progress value max>`, `<Picker>` (or `<select>`) with `<option>`s,
        `<SegmentedControl>`, and `<input placeholder="...">` /
        `<textarea>` instead of drawing tracks, knobs, and boxes from `<div>`s.
        They render as each platform's real control; hand-drawn tracks and
        knobs match no platform and often trip `AE6101` / `AE6103`.
        Wrap a checkbox, radio, or switch and its text in one `<label>` so
        tapping the text toggles it, as in a browser (a radio group binds
        `checked={plan === 'a'}`):
        `<label style={{ display: 'flex', alignItems: 'center', gap: 8 }}><Checkbox checked={on} onChange={(e) => setOn(e.target.checked)} /><span>Remember me</span></label>`.
5.  **Text Hazards & Mechanical Fixes (`AE1001` / `AE1101`)**:
    -   In JSX text, `<`, `>` and `}` are syntax and `{...}` is an expression,
        so write comparisons, arrows and TeX math as string children:
        `{"x < 5"}`, `{"a -> b"}`, `{"$\\frac{a}{b}$"}`. `$x^{2}$` written as
        text renders `x2` (`AE1101`).
    -   When a screen fails to compile, run `bin/aether fix --input <file>` (or
        the `aether_fix` MCP tool) before rewriting anything: it applies the
        fixes the compiler prescribes (these text escapes, a missing component
        import, `size="default"`) and lists only the findings that need you.
