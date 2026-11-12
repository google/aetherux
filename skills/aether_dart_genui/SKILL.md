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
name: aether_dart_genui
description: Generates idiomatic, layout-verified Aether Flutter (.dart) screens from functional prompts using StatelessWidget/StatefulWidget, setState, CustomPaint, and clean widget collection patterns.
---

# Aether Flutter / Dart — Prompt-to-UI (GenUI) Skill

Use this skill when generating an Aether Flutter (`.dart`) screen or component
from a functional prompt.

## Core Rules

1.  **Entrypoint & State (`State<T>`)**:
    -   Import `package:flutter/material.dart;` and define a `StatelessWidget`
        or `StatefulWidget` + `State<T>` with
        `Widget build(BuildContext context)`.
    -   Initialize all `State<T>` fields inline with literals
        (`int count = 0;`). Do not use `late`, `initState()`, or `Timer`.
    -   Write `setState(() { ... })` inline inside widget callbacks (`onTap`,
        `onPressed`) so every tap in the verification script immediately updates
        the rendered UI. Do not define separate helper methods (`void _onTap()`,
        `Widget _buildRow()`) on `State<T>`.
    -   Keep mutable state in flat scalars or flat primitive lists (`List<int>`,
        `List<bool>`, `List<String>`); do not mutate nested map keys inside
        `setState` (`items[i]['status'] = 'ACK'`).
2.  **`build()` Structure & Widget Lists (`AE1047` / `AE1058` / `AE1060`)**:
    -   Before `return` in `build()`, only declare single-line `final` variables
        (no imperative `for` or `if` statement blocks, `AE1060`, and do not
        assign `Widget` trees to local variables, `AE1058`).
    -   Inside `children: [...]`, use expression-bodied
        `items.map((item) => Widget(...)).toList()` or
        `List.generate(n, (i) => Widget(...))`.
    -   For responsive layouts, read
        `final isWide = MediaQuery.of(context).size.width >= 600;` and branch
        with `isWide ? Row(...) : Column(...)` (never `Flex(direction: ...)`,
        `AE1047`).
3.  **Graphics, Icons & Layout Hygiene (`AE6101`–`AE6202`)**:
    -   Use `CustomPaint(size: const Size(W, H), painter: ...)` (`drawArc`,
        `drawCircle`, `drawLine`, `drawRect`, `drawRRect`, `drawPath`) or
        Unicode symbols (`+`, `-`, `✓`, `▾`) for custom graphics. Use plain
        `Text(...)` widgets instead of `Text.rich(TextSpan(...))`.
    -   **No overlapping or nested clickable targets (`AE6202`)**: Never wrap a
        `Row` or `Container` in `GestureDetector` if it also contains child
        buttons, and separate sibling controls with `SizedBox(width: 8)` /
        `SizedBox(height: 8)`.
    -   **Layer overlays inside `Stack` (`AE6104`)**: When layering a text
        readout or badge over a `CustomPaint` or visual indicator, place both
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
    -   **Clear interactive control labels**: Include clear visible `Text(...)`
        on interactive buttons and toggles, `IconButton(tooltip: ...)` on icon
        buttons, or wrap unlabeled controls in
        `Semantics(label: ..., child: Switch(...))` (such as `+`, `-`, `Play` /
        `Pause`, `Reset`, `Dismiss` / `Acknowledge`, or item names) so both
        users and automated interaction steps can target them reliably.
4.  **Real Flutter / pub.dev APIs Only (`AE2002`)**: Every named parameter,
    static member, and widget class must exist in the real API (stubs in
    `compilers/dart/lib/*.dart`); see `compilers/dart/docs/authoring_dart.md`
    §8. Never call `Aether.*` (except the MCP guest bridge `Aether.mcpApp.*`).
    In particular:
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
