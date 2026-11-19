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
name: aether_flutter_migrate
description: Migrates existing standard Flutter (.dart) screens into Aether Dart (.dart) or directly into Aether's primary JSX (.tsx) authoring dialect.
---

# Aether Flutter / Dart Migration Skill (`aether_flutter_migrate`)

Use this skill when migrating:

1.  **Standard Flutter (`package:flutter/material.dart`) -> Aether Dart
    (`.dart`)**
2.  **Standard Flutter or Aether Dart (`.dart`) -> Aether JSX (`.tsx`,
    recommended default dialect)**

## Path A: Standard Flutter -> Aether Dart (`.dart`)

1.  **Add `@Screen` Annotation**:
    -   Import `package:aether_flutter/aether_annotations.dart`.
    -   Annotate the entry `StatelessWidget` or `StatefulWidget` with
        `@Screen(title: '...')`.
2.  **Replace Imperative I/O & Controllers with Declarative State /
    Annotations**:
    -   Keep `TextEditingController` fields (`controller:`, `.text`, `.clear()`)
        or use a `String` field on `State<T>` with `TextField(onChanged: (v) =>
        setState(() => field = v), decoration: const InputDecoration(...))`.
    -   Replace `FutureBuilder` / `StreamBuilder` / `http.get(...)` with
        `@QueryResource(id: '...', url: '...')` or `@EntitySetResource(...)`.
        Keep `http.post(Uri.parse('/api/x'), body: {...})` calls in event
        handlers: they become server actions whose response is a state delta the
        runtime applies, so drop any response parsing.
    -   Replace `SharedPreferences` reads/writes with `@PersistentState('key')`.
    -   Remove `dart:io`, `dart:ffi`, `dart:isolate`, and custom `RenderObject`
        subclasses (`AE2002`).
    -   Keep idiomatic Flutter / pub.dev calls as-is:
        `onPressed: enabled ? handler : null`, `HapticFeedback.*`,
        `Clipboard.setData`, `Share.share`, `Navigator.of(context).pushNamed`,
        `const MethodChannel('aether/host').invokeMethod(...)`, gen-l10n
        `AppLocalizations.of(context)!` getters, `NumberFormat` / `DateFormat`,
        `SegmentedButton`, `DropdownButton(items: ...)`, `DataTable`,
        `MobileScanner`, and `WebViewWidget`. Only parameters, static members,
        and widget classes declared in `compilers/flutter/lib/*.dart` compile
        (`AE2002`); do not introduce `Aether.*` calls (except
        `Aether.mcpApp.*`).
3.  **Theme & Icons**:
    -   Read `final theme = Theme.of(context);` for `colorScheme` and
        `textTheme` tokens, and use standard `Icon(Icons.<name>)` or
        `CustomPaint` + `CustomPainter` for vector graphics.

## Path B: Flutter / Aether Dart (`.dart`) -> Aether JSX (`.tsx`)

To deterministically transpile an Aether Dart file to Aether JSX, run `dartc`
with `--emit-tsx`:

```bash
bazel run //compilers/flutter:dartc -- --emit-tsx path/to/screen.dart path/to/screen.tsx
```

### Widget-to-JSX Mapping Reference

Flutter / Aether Dart (`.dart`)                      | Aether JSX (`.tsx`)
:--------------------------------------------------- | :------------------
`@Screen(title: 'Home')`                             | `<Screen title="Home">` or `export const metadata = { title: 'Home' }`
`StatefulWidget` + `State<T>` field `int count = 0;` | `const [count, setCount] = useState(0);`
`@SessionState() String draft = '';`                 | `const [draft, setDraft] = useSession('');` (stored under `session.draft`)
`@PersistentState() List<T> items = [];`             | `const [items, setItems] = useStorage([]);` (stored under `storage.items`)
`@QueryResource(id: 'q', url: '/api')`               | `const [q, { loading, error, refetch }] = useQuery('q', '/api');`
`setState(() { count += 1; })`                       | `setCount(count + 1)`
`Column(spacing: 12, children: [...])`               | `<VStack style={{gap: 12}}>...</VStack>`
`Row(spacing: 8, children: [...])`                   | `<HStack style={{gap: 8}}>...</HStack>`
`Stack(children: [...])`                             | `<ZStack>...</ZStack>`
`Padding` / `SizedBox` / `Container`                 | Folded into `style={{padding: ..., width: ..., backgroundColor: ...}}` on child node
`ListView.builder(itemCount: list.length, ...)`      | `{list.map((item, index) => (...))}`
`ElevatedButton(onPressed: fn, child: Text('Go'))`   | `<Button variant="primary" onClick={fn}>Go</Button>`
`Icon(Icons.favorite, size: 20, color: ...)`         | `<Icon name="favorite" size={20} tint="..." />` or `<svg viewBox="0 0 24 24">...</svg>`
`CustomPaint(size: Size(w, h), painter: ...)`        | `<svg viewBox="0 0 w h">...</svg>`
`Navigator.of(context).pushNamed('/x')`              | `Aether.router.push('/x')` (or `const router = useRouter(); router.push('/x')`)
`Theme.of(context).colorScheme.surface`              | `'var(--color-surface)'`
