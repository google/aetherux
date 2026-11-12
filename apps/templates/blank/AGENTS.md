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

# Agent Instructions for `{{APP_NAME}}`

This is an AetherUX cross-platform application that compiles into native UI for
**Android** (Jetpack Compose), **iOS** (SwiftUI), **Web** (HTML + JS runtime),
and **Flutter**.

## 1. Pre-Installed Agent Skills

Check `.agents/skills/` (or the repository `skills/` directory) before authoring
or modifying screens:

-   **Prompt-to-UI (Semantic GenUI)**:
    -   Compose (`.kt`): `.agents/skills/aether_kt_genui/SKILL.md`
    -   SwiftUI (`.swift`): `.agents/skills/aether_swift_genui/SKILL.md`
    -   JSX (`.tsx`): `.agents/skills/aether_jsx_genui/SKILL.md`
    -   Flutter (`.dart`): `.agents/skills/aether_dart_genui/SKILL.md`
-   **Design-to-Code (Mock / Screenshot to UI)**:
    -   Compose (`.kt`): `.agents/skills/aether_kt_design_to_code/SKILL.md`
    -   SwiftUI (`.swift`):
        `.agents/skills/aether_swift_design_to_code/SKILL.md`
    -   JSX (`.tsx`): `.agents/skills/aether_jsx_design_to_code/SKILL.md`
    -   Flutter (`.dart`): `.agents/skills/aether_dart_design_to_code/SKILL.md`
-   **Migration**:
    -   Compose to Aether: `.agents/skills/aether_kt_migrate/SKILL.md`
    -   SwiftUI to Aether: `.agents/skills/aether_swift_migrate/SKILL.md`
    -   Flutter to Aether: `.agents/skills/aether_dart_migrate/SKILL.md`
-   **A2UI / A2UI Express Streaming**:
    -   `.agents/skills/aether_a2ui/SKILL.md`

## 2. Key Authoring Conventions

-   **Ambient Globals (JSX/TSX)**:
    -   All Aether components (`<Screen>`, `<Box>`, `<Stack>`, `<VStack>`,
        `<HStack>`, `<ZStack>`, `<ScrollView>`, `<AppBar>`, `<Divider>`,
        `<Text>`, `<Button>`, `<Badge>`, `<Chip>`, `<Input>`, `<Picker>`,
        `<SegmentedControl>`, `<DatePicker>`, `<Switch>`, `<Checkbox>`,
        `<RadioButton>`, `<Slider>`, `<ProgressBar>`, `<ActivityIndicator>`,
        `<Gauge>`, `<Dialog>`, `<Modal>`, `<Drawer>`, `<Image>`, `<Icon>`) and
        hooks (`useState`, `useSession`, `useStorage`, `useMemo`, `useCallback`,
        `useRouter`, `useTheme`, `useQuery`, `useEntity`, `useEntitySet`,
        `useTranslation`, `useAuth`, `useNotifications`) are ambiently declared
        in `ambient.d.ts`.
    -   Do **not** import external npm UI libraries. Only relative project
        imports (`./components/...`) or `'aetherux'` / `'aether'` are supported.
-   **Prompt-to-UI vs. Design-to-Code**:
    -   When generating UI from a functional prompt without a visual mockup,
        **omit inline CSS** (`style={{...}}` / `className`) and use built-in
        semantic tags and components (`<VStack>`, `<HStack>`, `<section>`,
        `<fieldset>`, `<h2>`, `<p>`, `<label>`, `<Input required="..." />`,
        `<SegmentedControl>`, `<Picker>`, `<DatePicker>`,
        `<Button variant="primary">`). Do not use A2UI-only tag names
        (`<ChoicePicker>`, `<DateTimeInput>`, `<Tabs>`) or
        `<Text variant="...">` in `.tsx`.
    -   When matching a screenshot or mockup, run
        `bin/aether inspect <mock.png>` first to get the Markdown layout/color
        calibration table and `<frame>.annotated.png` overlay, and map shared
        palette values into `src/styles/tokens.json`.
-   **Data, Navigation & Host Wiring**:
    -   Place a `<route>.mock.json` sidecar next to `<route>.tsx` for offline
        mock data, or query live endpoints via `useQuery('id', '/api/...')`.
    -   Navigate with `Aether.router.push('/route')` (or `useRouter()`), and
        invoke host capabilities with `Aether.host('fn_id', { ... })` registered
        in `src/host_functions/{web.ts,android.kt,ios.swift}`.
-   **Locale-Aware Formatting**:
    -   Use `formatNumber(value, "currency:USD")`,
        `formatNumber(value, "percent")`, or `formatDateTime(ts, "relative")`
        instead of manual `.toFixed()` string concatenation.

## 3. Build, Debugging, and Verification Commands

-   **Live dev server**: `bin/aether dev --app apps/{{APP_NAME}}` (`--qr` prints
    a LAN QR code for Android/iOS companion preview)
-   **Build & check structured diagnostics**:
    `bin/aether build --app apps/{{APP_NAME}} --diagnostic-format json`
-   **Stream AI-formatted runtime error logs**: `bin/aether logs --format=ai`
    (or `bin/aether logs -e`)
-   **Inspect a reference mock**: `bin/aether inspect <path/to/mock.png>`
