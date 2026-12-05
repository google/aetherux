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

# Aether Flutter / Dart Showcase Corpus (`src/flutter`)

This directory contains the 17-lesson Aether UX reference corpus authored in
idiomatic Flutter (`StatelessWidget` and `StatefulWidget` + `State<T>`). Every
route compiles via `//compilers/flutter:dartc` into a canonical `UIScreen`
Protobuf binary (`.pb`) with 1:1 wire parity against the JSX corpus in
`src/jsx/`.

## Authoring Conventions

-   **Widgets & State:** Use standard Flutter `StatelessWidget` for static or
    stateless screens and `StatefulWidget` + `State<T>` with
    `setState(() { ... })` for interactive screens.
-   **Context APIs:** Read theme tokens via `Theme.of(context)`, viewport
    metrics via `MediaQuery.of(context)`, navigation via
    `Navigator.of(context)`, and localized strings via
    `AppLocalizations.of(context)`.
-   **Pure Idiomatic Flutter Styling & Vector Graphics:** Style widgets with
    standard Flutter `Theme.of(context)` (`colorScheme` and `textTheme`),
    `Container` / `BoxDecoration` / `EdgeInsets` / `TextStyle`, and render icons
    and reactive charts using `Icon(Icons.*)` and `CustomPaint` +
    `CustomPainter` (which lower to `NODE_TYPE_SVG`). Non-Flutter foreign
    constructs (`BoxStyle`, `className`, `@StyleSheet`, `Svg*`) are strictly
    rejected (`AE2002`).
-   **Valid Flutter:** Every screen must type-check against the real Flutter SDK
    (an internal analyzer target checks this corpus): annotation arguments are
    constants (`@Entity('product', keyGetter: 'productId')` for a key computed
    from state), `const` only where Flutter allows it, and Aether-only APIs come
    from `package:aether_flutter/...` (`DashedBorder.all` in `borders.dart`,
    `VideoView` in `media.dart`).
-   **Zero-JS Purity:** Event callbacks (`onPressed`, `onChanged`,
    `onSubmitted`, `onTap`) lower to declarative Protobuf `Action` and `Command`
    messages.
