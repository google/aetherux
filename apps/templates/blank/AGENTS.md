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

This is an Aether cross-platform application that compiles into native UI for
**Android** (Jetpack Compose), **iOS** (SwiftUI), **Web** (HTML + JS runtime),
and **Flutter**.

## 1. Pre-Installed Agent Skills

Check `.agents/skills/` (or the repository `skills/` directory) before authoring
or modifying screens:

-   **Prompt-to-UI (Semantic GenUI)**:
    -   Compose (`.kt`): `.agents/skills/aether_compose_genui/SKILL.md`
    -   SwiftUI (`.swift`): `.agents/skills/aether_swiftui_genui/SKILL.md`
    -   JSX (`.tsx`): `.agents/skills/aether_jsx_genui/SKILL.md`
    -   Flutter (`.dart`): `.agents/skills/aether_flutter_genui/SKILL.md`
-   **Design-to-Code (Mock / Screenshot to UI)**:
    -   Compose (`.kt`): `.agents/skills/aether_compose_design_to_code/SKILL.md`
    -   SwiftUI (`.swift`):
        `.agents/skills/aether_swiftui_design_to_code/SKILL.md`
    -   JSX (`.tsx`): `.agents/skills/aether_jsx_design_to_code/SKILL.md`
    -   Flutter (`.dart`):
        `.agents/skills/aether_flutter_design_to_code/SKILL.md`
-   **Migration**:
    -   Compose to Aether: `.agents/skills/aether_compose_migrate/SKILL.md`
    -   SwiftUI to Aether: `.agents/skills/aether_swiftui_migrate/SKILL.md`
    -   Flutter to Aether: `.agents/skills/aether_flutter_migrate/SKILL.md`
-   **A2UI Streaming**:
    -   `.agents/skills/aether_a2ui/SKILL.md`
-   **Full / Multi-Screen App Architecture** *(optional; skip for single screens)*:
    -   `.agents/skills/aether_app_architecture/SKILL.md`

## 2. Key Authoring Conventions

-   **Idiomatic Dialect Imports & Zero-Import JSX**:
    -   Author Compose (`androidx.compose.*`), SwiftUI (`import SwiftUI`), and
        Flutter (`import 'package:flutter/material.dart'`) screens with standard
        platform imports.
    -   In JSX/TSX, write **zero-import** components by default
        (`ambient.d.ts`): hooks (`useState`, `useSession`, `useStorage`,
        `useMemo`, `useCallback`, `useRouter`, `useTheme`, `useQuery`,
        `useEntity`, `useEntitySet`, `useTranslation`, `useAuth`,
        `useNotifications`, `useTool`) and primitives (`<Screen>`, `<Box>`,
        `<Stack>`, `<VStack>`, `<HStack>`, `<ZStack>`, `<ScrollView>`,
        `<AppBar>`, `<Divider>`, `<Text>`, `<Button>`, `<Badge>`, `<Chip>`,
        `<Input>`, `<Picker>`, `<SegmentedControl>`, `<DatePicker>`, `<Switch>`,
        `<Checkbox>`, `<RadioButton>`, `<Slider>`, `<ProgressBar>`,
        `<ActivityIndicator>`, `<Gauge>`, `<Dialog>`, `<Modal>`, `<Drawer>`,
        `<Image>`, `<Icon>`) are ambient globals—do **not** write redundant
        `import ... from 'react'` or `'aetherux'` statements (`AE1032`).
        (`aether.d.ts` provides migration shims for `'react-router-dom'`,
        `'react-i18next'`, `'clsx'`, and `'lucide-react'` when migrating
        existing React code.)
    -   Do **not** import unsupported third-party npm UI libraries. Only
        supported shims and relative project imports (`./components/...`,
        `./lib/...`) are allowed.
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
-   **Styles (`src/styles/`)**:
    -   `tokens.json` holds the design tokens; change the brand there (every
        platform's variants follow the semantic colors).
    -   `theme.css` (and `theme.web.css`) is the app's theme: Aether's default
        look, copied from `core/styles/aether-theme.css`. It compiles into the
        `theme` layer, above the framework's structure and below `global.css`.
        Edit or replace it to restyle controls; delete it for platform-native
        controls.
    -   `global.css` (and `global.web.css`) holds the app's own classes.
-   **Data, Navigation & Host Wiring**:
    -   Place a `<route>.mock.json` sidecar next to `<route>.tsx` for offline
        mock data, or query live endpoints via `useQuery('id', '/api/...')`.
    -   Navigate with `Aether.router.push('/route')` (or `useRouter()`).
    -   **Shared-by-default split**: Keep all state, networking, workflows, and
        UI in shared routes, `src/components/`, and `src/lib/` using built-ins
        (global `fetch`, `Aether.secureStorage`, `Aether.blobs`,
        `Aether.device.showFilePicker`, `Aether.clipboard`, `Aether.share`,
        `Aether.openUrl`, `Aether.subscribe`, `useStorage`/`useSession`).
        Reserve `Aether.host('fn_id', { ... })` in `src/host_functions/`
        (`web.ts`, `android.kt`, `ios.swift`, `flutter.dart`, or matching
        subdirectories) strictly for thin OS, hardware, binary, or CPU-heavy
        primitives Aether does not provide. See
        `.agents/skills/aether_app_architecture/SKILL.md` for the full built-ins
        cheat sheet, opt-in Web plugin flags, and Boa/IPC limits.
-   **Locale-Aware Formatting**:
    -   Use `formatNumber(value, "currency:USD")`,
        `formatNumber(value, "percent")`, or `formatDateTime(ts, "relative")`
        instead of manual `.toFixed()` string concatenation.
-   **Icons & Custom Brand SVGs (`AE1102` / `AE1103`)**:
    -   Built-in cross-platform catalog icons (`home`, `search`, `favorite`,
        `settings`, etc.) render as native SF Symbols on iOS and styled Material
        Symbols on Android, Web, and Flutter.
    -   Use any of the ~2,500+ Material Symbols via `material:<name>` in JSX
        (`<Icon name="material:rocket_launch" size={20} />`),
        `Icons.Default.<Name>` / `Icons.Rounded.<Name>` in Compose,
        `Icons.<name>` / `Symbols.<name>` in Flutter, or
        `Image(systemName: "material:<name>")` in SwiftUI (`AE1102` flags typos
        with edit-distance suggestions).
    -   Register custom brand SVGs in `aether_app_config.json` under
        `icons.custom.entries` (such as `src/icons/brand_mark.svg`) and render
        them with `<Icon name="brand_mark" />` (or `app:brand_mark`),
        `Icon(painter = painterResource(R.drawable.brand_mark), ...)`,
        `SvgPicture.asset('assets/icons/brand_mark.svg')`, or
        `Image("brand_mark")`.
    -   Conditional/ternary and static-map icon expressions are resolved at
        compile time; open-ended runtime icon strings emit `AE1103` unless
        listed in `icons.material.include`.

## 3. Build, debugging, and verification commands

-   **Live dev server**: `aether dev --app apps/{{APP_NAME}}` (`--qr` prints
    a LAN QR code for Android and iOS companion preview)
-   **Build and check structured diagnostics**:
    `aether build --app apps/{{APP_NAME}} --diagnostic-format json`
-   **Stream AI-formatted runtime error logs**: `aether logs --format=ai`
    (or `aether logs -e`)
-   **Inspect a reference mock**: `aether inspect <path/to/mock.png>`
