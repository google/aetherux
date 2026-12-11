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
name: aether_flutter_genui
description: Generates idiomatic, layout-verified Aether Flutter (.dart) screens from functional prompts using StatelessWidget/StatefulWidget, setState, CustomPaint, and clean widget collection patterns.
---

# Aether Flutter / Dart — Prompt-to-UI (GenUI) Skill

Use this skill when generating an Aether Flutter (`.dart`) screen or component
from a functional prompt.

## Core Rules

1.  **Entrypoint, State & Helper Methods (`StatelessWidget` /
    `StatefulWidget`)**:
    -   `import 'package:flutter/material.dart';` and define a `StatelessWidget`
        or `StatefulWidget` + `State<T>` with
        `Widget build(BuildContext context)`.
    -   Declare reactive screen state as fields on `State<T>` (`int count = 0;`,
        `List<TaskItem> tasks = [...];`, `Set<String> selectedIds = {};`).
        Custom model classes, `enum` declarations, `static const` data tables,
        computed getters (`String get summaryLabel { ... }` or `=> ...`), helper
        methods (`void _handleTap(...)`, `Widget _buildCard(...)`), and private
        `StatelessWidget` sub-widgets
        (`class _StatBadge extends StatelessWidget`) are all supported.
    -   `initState()` and `late final` controllers (`AnimationController`,
        `TabController`, `TextEditingController`, `VideoViewController`,
        `VideoPlayerController.networkUrl(Uri.parse(url))`, as a field
        initializer or assigned in `initState`, with `value.isPlaying`) are
        supported. Annotation arguments must be constants: for an entity keyed
        by state, use `@Entity('product', keyGetter: 'productId')` with a
        `String get productId => ...;` getter. For interactive verification
        steps (`steps.txt`), update state synchronously inside
        `setState(() { ... })` in `onTap`, `onPressed`, `onChanged`, or
        `onSelectionChanged` callbacks so every tap immediately updates the
        rendered UI without waiting on a `Timer`.
    -   **Motion**: implicit animation widgets (`AnimatedContainer`,
        `AnimatedOpacity`, `AnimatedPadding`, `AnimatedAlign`, `AnimatedScale`,
        `AnimatedRotation`, `AnimatedSlide`, `AnimatedSize` with `duration:` and
        `curve:`) lower to transition tracks, and `AnimatedSwitcher` fades
        children in and out. `Curves.*` cubic curves map exactly; elastic and
        bounce curves become a bouncy spring with an `AE2002` warning.
        Imperative `AnimationController` / `SpringSimulation` motion is not
        lowered.
    -   **Gestures**: `GestureDetector(onPanUpdate: ..., onScaleUpdate: (d) =>
        setState(() => scale = d.scale.clamp(0.5, 4.0)))` binds drag and pinch.
        For carousels wrap it in `DragPhysics(minX:, maxX:, snapPointsX: [...],
        snapIndexKey: 'page', child: ...)` from
        `package:aether_flutter/gestures.dart`. `d.rotation` (radians) binds
        rotation; `onScaleEnd` runs once as `onPinchEnd`, when the last finger
        lifts. Write a radians rotation only from `onScaleUpdate` (any other
        write is `AE1107`); keep a resettable rotation in degrees
        (`d.rotation * 180 / pi`).
    -   **Scroll-linked headers**: in `initState`, `_scroll.addListener(() =>
        setState(() => _offset = _scroll.offset))` with `ListView(controller:
        _scroll)` makes `_offset` the frame-aligned scroll offset. Read it
        only in `Opacity` / `Transform`; layout or text that reads it is
        `AE1106`.
    -   **Collapsing app bars**: `CustomScrollView(slivers:
        [SliverAppBar.large(leading: ..., title: Text('Inbox'), actions: [...]),
        SliverList.list(children: [...])])` collapses natively on every
        platform (`SliverAppBar.medium`, `SliverAppBar(pinned: true)`,
        `SliverAppBar(floating: true, snap: true)`). Prefer platform-default
        motion curves (`Curves.fastOutSlowIn` or implicit widget defaults)
        rather than hardcoded custom spring parameters.
    -   Inside `setState(() { ... })`, both in-place collection/map/model
        mutations (`items.add(...)`, `items.removeAt(i)`, `items[i] = ...`,
        `items[i]['status'] = 'ACK'`, `task.done = !task.done`) and immutable
        reassignments (`items = items.where(...).toList()`) compile cleanly.
2.  **`build()` Structure, Collections & Responsive Layouts**:
    -   In `build()`, you may compute local variables (including `if` / `else`
        assignments) before `return`, call helper methods (`_buildHeader()`),
        and compose child `StatelessWidget` classes.
    -   Inside `children: <Widget>[...]`, idiomatic Dart collection-`if`
        (`if (cond) Widget(...) else if (other) ...[...]`), collection-`for`
        (`for (final item in items) Widget(...)`,
        `for (int i = 0; i < n; i++) Widget(...)`), spread
        `...items.map((item) => Widget(...))`, and
        `List.generate(n, (i) => Widget(...))` are all supported.
    -   Use `Column(spacing: 12, children: [...])`,
        `Row(spacing: 8, children: [...])`,
        `Wrap(spacing: 8, runSpacing: 8, ...)`, `Stack`, `Expanded`, `Flexible`,
        `Padding`, `Container`, `Card`, and `ListView` / `SingleChildScrollView`
        / `GridView.count`.
    -   For responsive viewports, read
        `final isWide = MediaQuery.of(context).size.width >= 600;` (or
        `MediaQuery.sizeOf(context).width >= 600` or `LayoutBuilder`) and branch
        with `isWide ? Row(...) : Column(...)` or
        `Flex(direction: isWide ? Axis.horizontal : Axis.vertical, ...)`.
3.  **Graphics, Icons, Rich Text & Layout Hygiene (`AE1102`, `AE1103`,
    `AE6101`–`AE6202`)**:
    -   Use `Icon(Icons.<name>, size: 20, color: ...)` (or `Symbols.<name>` from
        pub.dev's `material_symbols_icons`, imported from
        `package:material_symbols_icons/symbols.dart`; together they cover the
        150 cross-platform catalog icons and ~2,500+ Material Symbols instanced
        at compile time, and `AE1102` flags unknown names with edit-distance
        suggestions), custom app SVGs registered under `icons.custom.entries` in
        `aether_app_config.json` via
        `SvgPicture.asset('assets/icons/<name>.svg', width: 20, height: 20)`
        (not `ImageIcon(AssetImage(...))`: Flutter's `AssetImage` cannot decode
        an SVG),
        `CustomPaint(size: const Size(W, H), painter: ...)` (`drawArc`,
        `drawCircle`, `drawOval`, `drawLine`, `drawRect`, `drawRRect`,
        `drawPath`) for vector graphics and charts, and `Text(...)` or
        `Text.rich(TextSpan(children: [...]))` for typography. Conditional
        (`cond ? Icons.favorite : Icons.favorite_border`) and `static const` map
        icon lookups resolve at compile time; open-ended runtime icon names emit
        `AE1103` unless listed in `icons.material.include`.
    -   **No overlapping or nested clickable targets (`AE6202`)**: Never wrap a
        `Row`, `Column`, or `Container` in `GestureDetector` / `InkWell` if it
        also contains child buttons, switches, or sliders, and separate sibling
        controls with `spacing: 8` or `SizedBox(width: 8)` /
        `SizedBox(height: 8)`.
    -   **Layer overlays inside `Stack` (`AE6104`)**: When layering a text
        readout or badge over a `CustomPaint` or progress ring, place both
        inside `SizedBox(width: D, height: D, child: Stack(alignment:
        Alignment.center, children: [...]))` rather than as adjacent siblings.
    -   **No horizontal overflow or single-word label wrapping (`AE6102` /
        `AE6105`)**: Wrap flexible title columns in `Expanded(child: ...)`
        inside rows with right-side buttons or badges, and let short text
        badges, chips, and labels size to their content rather than setting
        narrow fixed widths that force single words to wrap (`AE6105`).
    -   **No zero-size or clipped containers (`AE6101` / `AE6103`)**: Always
        pass an explicit non-zero `size: Size(W, H)` (or wrap in `SizedBox`) on
        every `CustomPaint`, progress bar, and divider (`AE6101`). Do not set a
        tight fixed `height` on the root `Container` or on cards/rows that hold
        multiple lines of text or variable-length lists (`AE6103`); let
        containers wrap their content height naturally with `padding`.
    -   **Rows that fit a 390dp phone**: Give each of 2-4 equal segments or
        tabs `Expanded(child: ...)`, put 4+ pills or chips in
        `Wrap(spacing: 8, runSpacing: 8, children: [...])` or
        `SingleChildScrollView(scrollDirection: Axis.horizontal, child: Row(...))`,
        and wrap the text of a 3-item header row in `Expanded`/`Flexible`.
    -   **Semantic controls, labeled toggles, and text input**: Use `Switch`,
        `Checkbox`, `Slider`, `LinearProgressIndicator`, and `SegmentedButton`
        rather than drawing them from `Container`s. A labeled checkbox or switch
        is `CheckboxListTile` / `SwitchListTile` (tapping the title toggles it),
        not a `Row` of `Text` and a bare control. Bind
        `TextField(onChanged: (v) => setState(() => _text = v))` to a `String`
        field (a `TextEditingController` also works).
    -   **Clear interactive control labels**: Include clear visible `Text(...)`
        on interactive buttons and toggles, `IconButton(tooltip: ...)` on icon
        buttons, or wrap unlabeled controls in
        `Semantics(label: ..., child: Switch(...))` (such as `+`, `-`, `Play` /
        `Pause`, `Reset`, `Dismiss` / `Acknowledge`, or item names) so both
        users and automated interaction steps can target them reliably.
4.  **Real Flutter / pub.dev APIs Only (`AE2002`)**: Every named parameter,
    static member, and widget class must exist in the real API (stubs in
    `compilers/flutter/lib/*.dart`); see
    `compilers/flutter/docs/authoring_dart.md` §8. Never call `Aether.*` (except
    the MCP guest bridge `Aether.mcpApp.*`). In particular:
    -   Disable buttons with `onPressed: enabled ? handler : null`; small
        spinners are `SizedBox.square(dimension: 20, child:
        CircularProgressIndicator(strokeWidth: 2))`; determinate bars are
        `LinearProgressIndicator(value: v / 100)`.
    -   Use `SegmentedButton<T>(segments: [ButtonSegment(...)], selected: {v},
        onSelectionChanged: (s) => setState(() => v = s.first))`,
        `DropdownButton<String>(items: [...].map((p) => DropdownMenuItem(value:
        p, child: Text(p))).toList(), ...)`, `CheckboxListTile(title: ...)`,
        `ExpansionTile(initiallyExpanded: ..., title: ..., children: [...])`,
        and `DataTable(columns: [...], rows: [...])`.
    -   Haptics: `HapticFeedback.lightImpact()`
        (`package:flutter/services.dart`) or
        `Haptics.vibrate(HapticsType.success)`
        (`package:haptic_feedback/haptic_feedback.dart`); clipboard:
        `Clipboard.setData(ClipboardData(text: ...))`; navigation:
        `Navigator.of(context).pushNamed('route')`.
    -   Server actions: `await http.post(Uri.parse('/api/x'), body: {...})`
        (`import 'package:http/http.dart' as http;`); the response is a state
        delta the runtime applies, so do not parse it.
