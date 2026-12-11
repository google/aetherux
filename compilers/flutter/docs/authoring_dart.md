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

# Authoring Aether Screens in Flutter / Dart

Aether's Dart compiler (`//compilers/flutter:dartc`) compiles idiomatic Flutter
`StatelessWidget` and `StatefulWidget` classes directly into cross-platform
`UIScreen` Protobuf payloads (`.pb`) for Android, iOS, Web, and Flutter.

## 1. Screen Structure (`StatelessWidget` & `StatefulWidget`)

Annotate your top-level widget class with `@Screen(title: '...')`:

```dart
import 'package:flutter/material.dart';
import 'package:aether_flutter/aether_annotations.dart';

@Screen(title: 'Counter Example')
class CounterScreen extends StatefulWidget {
  const CounterScreen({super.key});

  @override
  State<CounterScreen> createState() => _CounterScreenState();
}

class _CounterScreenState extends State<CounterScreen> {
  int count = 0;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Scaffold(
      body: Padding(
        padding: const EdgeInsets.all(24),
        child: Column(
          spacing: 12,
          children: [
            Text(
              'Count: $count',
              style: theme.textTheme.headlineMedium,
            ),
            ElevatedButton(
              onPressed: () {
                setState(() {
                  count += 1;
                });
              },
              child: const Text('Increment'),
            ),
          ],
        ),
      ),
    );
  }
}
```

## 2. State Annotations & Async Resources

Fields on `State<T>` default to screen-local reactive state (`state.<name>`).
Use annotations from `package:aether_flutter/aether_annotations.dart` for
session, persistent, experiment, or server-backed resources:

-   `@SessionState('key')`: Persists across in-tab navigation (`session.key`).
-   `@PersistentState('key')`: Persists across app restarts (`storage.key`).
-   `@Experiment('flag')`: Binds to a boolean experiment flag
    (`sys.experiments.flag`).
-   `@QueryResource(id: '...', url: '...')`: Declarative HTTP GET resource with
    `.data`, `.loading`, `.error`, and `.refetch()`.
-   `@Entity('Product', key: '\$id')` (or
    `@EntityResource(entityType: 'Product', key: '\$id')`): Normalized entity
    binding. Write it with `setState(() => product = {...product, 'price': p})`.
    Annotation arguments must be constants, so a key computed from state names a
    getter (or field) instead: `@Entity('Product', keyGetter: 'productId')` with
    `String get productId => selectedId.isNotEmpty ? selectedId : 'item_1';`.
-   `@EntitySet('products', url: '...', entityType: 'Product')` (or
    `@EntitySetResource(id: '...', url: '...', entityType: 'Product')`):
    Paginated normalized entity collection. Re-fetch it with
    `http.get(Uri.parse('<same url>'))`.

Session writes are plain `setState` on the annotated field:

```dart
@SessionState() String selectedId = '';
// ...
onTap: () => setState(() => selectedId = item.id),
```

Optimistic entity saves with rollback are written the way you would in plain
Flutter; the runtime applies the patch immediately and rolls it back if the
request fails:

```dart
import 'package:http/http.dart' as http;

Future<void> save(double p) async {
  final previous = product;
  setState(() => product = {...product, 'price': p});
  try {
    await http.post(Uri.parse('/api/products/save'), body: {'price': '$p'});
  } catch (e) {
    setState(() => product = previous);
  }
}
```

## 3. Wrapper Widget Folding

Standard Flutter composition wraps widgets in `Padding`, `SizedBox`, `Expanded`,
`Container`, `GestureDetector`, and `Semantics`. The Aether Dart compiler
automatically folds consecutive single-child wrapper chains onto the inner
semantic `UINode` so the compiled layout tree has zero wrapper bloat.

The folded layout keeps Flutter's constraint semantics:

*   `Expanded` / `Flexible` in a `Row` give their child at most its share of the
    row, however wide its content (a `LinearProgressIndicator`, a long `Text`):
    the child shrinks into its share instead of overflowing.
*   A `Row` with an `Expanded`, `Flexible` or `Spacer` child fills the width,
    also when the flex children come from `.map(...)`, a collection `for` or an
    `if` (a segmented bar: `Row(children: items.map((i) => Expanded(flex:
    i.weight, child: Container(color: i.color))).toList())`).
*   Inside a `LayoutBuilder`, a size computed from the constraints is relative
    to the parent: `width: constraints.maxWidth * f` (also clamped to
    `constraints.maxWidth`, or guarded by `constraints.maxWidth > 0 ? ... :`) is
    `f` of the parent's width. Elsewhere, such as a breakpoint
    (`constraints.maxWidth > 600`), the constraint reads as the viewport's size.

### Implicit animations

`AnimatedOpacity`, `AnimatedScale`, `AnimatedRotation`, `AnimatedSlide`,
`AnimatedSize`, `AnimatedContainer`, `AnimatedPadding`, and `AnimatedAlign` fold
like their static counterparts and animate natively with their `duration:` and
`curve:`. `Curves.*` and `Easing.*` compile to their exact cubic-beziers; the
elastic and bounce curves, which no bezier draws, run as the platform's bouncy
spring (an `AE2002` warning). `AnimatedSwitcher` fades its child in and out.
`AnimatedCrossFade` with a literal `duration:` fades the incoming child in.

## 4. Material Icons & Custom Vector Graphics (`Icon` & `CustomPaint`)

Use standard Flutter `Icon(Icons.<name>, size: 24, color: ...)` for Material
icons and `CustomPaint(size: const Size(w, h), painter: MyPainter(...))` +
`class MyPainter extends CustomPainter` (`canvas.drawLine`, `drawRect`,
`drawRRect`, `drawCircle`, `drawOval`, `drawArc`, and `drawPath` with `Paint`
and `Path`) for custom vector icons and reactive charts. Both lower directly to
compact `NODE_TYPE_SVG` vector nodes at compile time. Use `SvgPicture.network` /
`SvgPicture.asset` (`package:flutter_svg`) for SVG files: Flutter's `Image`
cannot decode SVG (`AE2011`).

Animate a painter with a repeating `AnimationController` in a `State` with
`SingleTickerProviderStateMixin` / `TickerProviderStateMixin`:

```dart
late final AnimationController _pulse = AnimationController(
  vsync: this,
  duration: const Duration(milliseconds: 750),
)..repeat(reverse: true);

// A `Tween` read by a shape attribute lowers to SVG `<animate>` (8 -> 22 -> 8 every 1.5 s).
CustomPaint(painter: PulsePainter(radius: Tween<double>(begin: 8, end: 22).animate(_pulse)))

// A painter that takes the controller (`super(repaint: animation)`) lowers to an animated
// `<canvas>`: `paint()` runs every frame, and `animation.value` is the controller's position
// in its cycle.
CustomPaint(size: const Size(300, 120), painter: WavePainter(_wave))
```

An animated painter draws with `Path` (`moveTo` / `lineTo` / `quadraticBezierTo`
/ `cubicTo` / `close`), `drawPath`, `drawLine`, `drawCircle`, and `drawRect`,
using locals, `for`, `if`, and `dart:math`; anything else is `AE2010`.

## 5. Idiomatic Styling: `ThemeData.textTheme`, `.copyWith(...)`, and Shared Style Constants

Rather than repeating inline `TextStyle(...)` or `BoxDecoration(...)` literals,
use standard Flutter styling idioms:

-   **Material 3 `TextTheme` roles**: `theme.textTheme.displayLarge` through
    `theme.textTheme.labelSmall` (or `Theme.of(context).textTheme.<role>`)
    automatically lower to semantic typography scales bound to
    `theme.colorScheme.onSurface` / `onSurfaceVariant`.
-   **`.copyWith(...)` chaining**: Customize any `TextTheme` preset or named
    `TextStyle` / `BoxDecoration` constant via `.copyWith(...)` (for example,
    `theme.textTheme.titleMedium?.copyWith(color: theme.colorScheme.primary)`).
-   **Shared `const` style objects**: Define reusable `const TextStyle`,
    `const BoxDecoration`, `const EdgeInsets`, and `const BorderRadius`
    constants at top level, as `static const` class fields, or in shared modules
    such as `global.dart`.
-   **Reusable `StatelessWidget` wrappers**: Encapsulate repeated container
    chrome (such as `TutorialCard`) in a `StatelessWidget` with a `child` slot.

## 6. WebMCP & Native Agent Tools (`useTool` & `@AgentTool`)

Declare agent-callable tools either inside `build()` / `initState()` via
`useTool(...)` or as methods on `State<T>` annotated with `@AgentTool(...)`.
Both compile into `UIScreen.agent_tools` across WebMCP, Android AppFunctions,
iOS App Intents, and Flutter / Desktop native hosts:

```dart
@AgentTool(
  name: 'reset_forecast',
  description: 'Reset forecast city and unit settings to defaults.',
  scope: ToolScope.foreground,
  parameters: {
    'defaultCity': ToolParam(
      type: 'string',
      description: 'Fallback city name',
      required: true,
      bind: 'city',
    ),
  },
)
Map<String, dynamic> resetForecast(Map<String, dynamic> args) {
  setState(() => units = 'metric');
  return {'resetTo': args['defaultCity']};
}
```

Form-linked tools (`useTool('submit_booking', description: '...', form:
'booking-form', autoSubmit: true)`) automatically harvest parameters from the
`ValueKey`-keyed fields of a `Form` keyed with the same id:

```dart
Form(
  key: const ValueKey('booking-form'),
  child: Column(children: [
    TextFormField(
      key: const ValueKey('destination'),
      decoration: const InputDecoration(labelText: 'Destination'),
      validator: (v) => (v == null || v.isEmpty) ? 'Required' : null,
    ),
    SwitchListTile(
      key: const ValueKey('flexible'),
      title: const Text('Flexible dates'),
      value: flexible,
      onChanged: (v) => setState(() => flexible = v),
    ),
  ]),
)
```

## 7. MCP Apps (`@McpApp`, `McpApp`, `useMcpApp`, `Aether.mcpApp`)

-   **Producer metadata (`@McpApp`)**: Annotate your widget class with
    `@McpApp(uri: 'ui://...', prefersBorder: true, domain: '...', visibility:
    ['model', 'app'], permissions: [...], csp: McpAppCsp(...), entrypoints:
    [McpAppEntrypoint(...)])` to populate `UIScreen.mcp_app_meta` and emit
    `.mcp.json` / `.mcp.html` sidecars.
-   **Guest state (`useMcpApp()` / `mcp`)**: Access reactive host inputs and
    tool results via `final guest = useMcpApp()` (or `mcp.input['key']`,
    `mcp.result['key']`, `mcp.hostContext`, `mcp.isStreaming`, `mcp.cancelled`).
-   **Guest bridge actions (`Aether.mcpApp`)**: Call `Aether.mcpApp.callTool`
    (or `callServerTool`), `sendMessage`, `updateModelContext`, `openLink`,
    `requestDisplayMode`, `downloadFile`, `requestTeardown`, and `onTeardown`.
-   **Host embeds (`McpApp(...)`)**: Embed an external or same-bundle `ui://`
    MCP App widget with `McpApp(id: '...', uri: 'ui://...', server: '...',
    format: McpAppFormat.auto, displayMode: McpAppDisplayMode.inline, input:
    {...}, onToolCall: (ev) => ..., onMessage: (ev) => ..., onOpenLink: (ev) =>
    ...)`.

## 8. Idiomatic Flutter & pub.dev APIs

Screens are written with real Flutter / pub.dev APIs. `dartc` rejects any named
parameter, static member, or widget class not declared in the signature-accurate
stubs in `compilers/flutter/lib/*.dart` (`AE2002`), and lowers the idioms below
into Aether components and runtime commands. Widget idioms (buttons, controls,
tables, media) are matched on the parsed widget tree (`src/idioms/widgets/`),
handler idioms (haptics, http, navigation, debounce) on the syntax tree of each
expression (`src/idioms/exprs.rs`), and class-level idioms (controllers, form
keys, drawers, sheets, tabs, entities) on the file's syntax tree before the
widget tree is built (`src/idioms/classes.rs`, `src/idioms/overlays.rs`,
`src/idioms/l10n.rs`). Every idiom replaces only the nodes it matches; the rest
of the file is compiled exactly as written. A named argument passed twice is an
error (`AE2002`), as it is in Dart. A widget an idiom owns but cannot map (a
`SegmentedButton` without `segments:`, a `TableView` other than
`TableView.list`) is an error, `AE2013`, at that widget. Apart from the MCP App
guest bridge (`Aether.mcpApp`), screens never call `Aether.*` directly.

### Buttons, progress & controls

```dart
FilledButton(
  onPressed: canSave ? save : null, // null disables the button
  style: FilledButton.styleFrom(visualDensity: VisualDensity.compact),
  child: const Text('Save'),
)
SizedBox.square(dimension: 20, child: CircularProgressIndicator(strokeWidth: 2))
LinearProgressIndicator()                      // indeterminate
LinearProgressIndicator(value: progress / 100) // determinate
SegmentedButton<String>(
  segments: const [
    ButtonSegment(value: 'day', label: Text('Day')),
    ButtonSegment(value: 'week', label: Text('Week')),
  ],
  selected: {range},
  onSelectionChanged: (s) => setState(() => range = s.first),
)
DropdownButton<String>(
  value: plan,
  items: plans.map((p) => DropdownMenuItem(value: p, child: Text(p))).toList(),
  onChanged: (v) => setState(() => plan = v!),
)
CheckboxListTile(
  title: const Text('Subscribe'),
  value: subscribed,
  onChanged: (v) => setState(() => subscribed = v!),
)
Semantics(
  label: 'Dark mode',
  child: Switch(value: dark, onChanged: (v) => setState(() => dark = v)),
)
InputDatePickerFormField(
  initialDate: DateTime(2026, 1, 1),
  firstDate: DateTime(2020),
  lastDate: DateTime(2030),
  onDateSubmitted: (d) => setState(() => date = d.toIso8601String().substring(0, 10)),
)
ExpansionTile(initiallyExpanded: true, title: const Text('Details'), children: [...])
DataTable(
  columns: const [DataColumn(label: Text('Name')), DataColumn(label: Text('Qty'))],
  rows: const [
    DataRow(cells: [
      DataCell(Semantics(header: true, child: Text('Apples'))), // row header
      DataCell(Text('3')),
    ]),
  ],
)
DataTable(
  columns: const [DataColumn(label: Text('Name')), DataColumn(label: Text('Qty'))],
  rows: items.map((i) => DataRow(cells: [DataCell(Text(i.name)), DataCell(Text('${i.qty}'))])).toList(),
)
// Column widths: a `Table` whose header cells are `Semantics(header: true, ...)`.
Table(
  columnWidths: const {0: FractionColumnWidth(0.6), 1: FractionColumnWidth(0.4)},
  children: const [
    TableRow(children: [
      Semantics(header: true, child: Text('Name')),
      Semantics(header: true, child: Text('Qty')),
    ]),
    TableRow(children: [Semantics(header: true, child: Text('Apples')), Text('3')]),
  ],
)
```

// A threshold gauge (`<meter>`): the ranges are its low / high zones, the green
range // is the optimum zone (`package:syncfusion_flutter_gauges/gauges.dart`).
SfLinearGauge( ranges: const [ LinearGaugeRange(startValue: 0, endValue: 50,
color: Colors.green), LinearGaugeRange(startValue: 50, endValue: 80, color:
Colors.amber), LinearGaugeRange(startValue: 80, endValue: 100, color:
Colors.red), ], barPointers: [LinearBarPointer(value: load)], ) // A caption,
column spans, and a footer: a `Semantics(header: true, ...)` right before a //
`TableView.list` (`package:two_dimensional_scrollables`). `pinnedRowCount` rows
are the // header, a last row whose `rowBuilder` span draws a leading border is
the footer, and a // merged cell (repeated at each index it covers) is one cell
with `colSpan`. Semantics(header: true, child: Text('Regions')), TableView.list(
pinnedRowCount: 1, columnBuilder: (i) => TableSpan(extent:
FractionalTableSpanExtent(const [0.5, 0.25, 0.25][i])), rowBuilder: (i) => i ==
2 ? const TableSpan( extent: FixedTableSpanExtent(40), foregroundDecoration:
TableSpanDecoration( border: TableSpanBorder(leading: BorderSide(width: 2)), ),
) : const TableSpan(extent: FixedTableSpanExtent(40)), cells: const [
[TableViewCell(child: Text('Region')), TableViewCell(child: Text('Uptime')),
TableViewCell(child: Text('Status'))], [TableViewCell(child: Text('us')),
TableViewCell(child: Text('99%')), TableViewCell(child: Text('Active'))], [
TableViewCell(child: Text('Average')), TableViewCell(columnMergeStart: 1,
columnMergeSpan: 2, child: Text('99% ok')), TableViewCell(columnMergeStart: 1,
columnMergeSpan: 2, child: Text('99% ok')), ], ], ) ```

`DataTable` rows and columns are list literals (with `for` / `if` / spread
elements) or `items.map((x) => ...).toList()`; `Table` children are list
literals. Anything else (a list held in a variable) is `AE2012`.

`IconButton` and the chips take `visualDensity:` directly; buttons take it via
`styleFrom`. Use `Semantics(label: ...)` (or `IconButton(tooltip: ...)`) to
label controls without visible text.

### Text input & forms

```dart
TextField(onChanged: (v) => setState(() => name = v))
// or a controller field:
final _noteController = TextEditingController();
TextField(controller: _noteController)
// ... _noteController.text, _noteController.clear()

final _formKey = GlobalKey<FormState>();
Form(key: _formKey, child: ...)
// ... if (_formKey.currentState!.validate()) { ... }
```

### Navigation, anchors & drawers

```dart
Navigator.of(context).pushNamed('settings'); // or Navigator.pushNamed(context, 'settings')
// Optional route hints, as typed route arguments (package:aether_flutter/aether_annotations.dart):
Navigator.of(context).pushNamed(
  'settings',
  arguments: const NavigationOptions(
    prefetch: PrefetchMode.hover,
    transition: PageTransition.slideLeft,
  ),
);

final introKey = GlobalKey();
Container(key: introKey, ...)
// ... Scrollable.ensureVisible(introKey.currentContext!,
//       duration: const Duration(milliseconds: 300), curve: Curves.easeInOut)

final _scaffoldKey = GlobalKey<ScaffoldState>();
Scaffold(
  key: _scaffoldKey,
  endDrawer: Drawer(child: TextButton(
    onPressed: () => Navigator.of(context).pop(), // closes the drawer
    child: const Text('Close'),
  )),
  onEndDrawerChanged: (open) => setState(() => drawerOpen = open),
  body: ... _scaffoldKey.currentState!.openEndDrawer() ...,
)
```

### Tabs & bottom sheets

```dart
DefaultTabController(
  length: 2,
  child: Column(children: [
    const TabBar(tabs: [Tab(text: 'Overview'), Tab(text: 'Specs')]),
    SizedBox(height: 240, child: TabBarView(children: [overview, specs])),
  ]),
)
ElevatedButton(
  onPressed: () => showModalBottomSheet(
    context: context,
    builder: (context) => FilledButton(
      onPressed: () => Navigator.pop(context),
      child: const Text('Apply'),
    ),
  ),
  child: const Text('Filters'),
)
```

Tabs lower to Aether's `<TabList>` / `<Tab>` / `<TabPanel>` (a `TabController`
field works too), and `showModalBottomSheet` to a `<BottomSheet>` placed after
the widget that opens it; `Navigator.pop(context)` inside it closes it. A
`FutureBuilder` / `StreamBuilder` whose builder handles `snapshot.hasError`
lowers to `<ErrorBoundary>` around `<Suspense>`.

### Device, host functions & server actions

```dart
import 'package:flutter/services.dart';
import 'package:haptic_feedback/haptic_feedback.dart';
import 'package:http/http.dart' as http;
import 'package:share_plus/share_plus.dart';

HapticFeedback.lightImpact(); // also mediumImpact, heavyImpact, selectionClick, vibrate
Haptics.vibrate(HapticsType.success); // success / warning / error
Clipboard.setData(ClipboardData(text: code));
Share.share(link, subject: 'Check this out');
const MethodChannel('aether/host').invokeMethod('submit_booking', {'origin': origin});
await http.post(Uri.parse('/api/cart/add'), body: {'sku': sku});
http.get(Uri.parse('/api/products')); // re-fetches the @EntitySet with this url
```

`http.post` to a server-action endpoint returns a state delta that the runtime
applies to state and entity sets, so the handler does not need to parse the
response.

### Camera, web views & media

```dart
Stack(children: [
  MobileScanner(
    controller: MobileScannerController(facing: CameraFacing.back),
    onDetect: (capture) => setState(() => code = capture.barcodes.first.rawValue ?? ''),
  ),
  Positioned(bottom: 16, left: 16, child: Text(code)),
])
WebViewWidget(controller: WebViewController()..loadHtmlString(html))
Lottie.network(url, repeat: true, errorBuilder: (c, e, s) => const Icon(Icons.image))
NativeMapView(latitude: 37.42, longitude: -122.08, zoom: 14, fallback: const Text('Map'))
ThreeLive(code: sceneCode, autoRotate: true)
VideoView(url: videoUrl, posterUrl: posterUrl, showControls: true)
AudioView(url: audioUrl, preload: AudioPreload.metadata)
// Stock package:video_player (no built-in controls). In the State:
// `late final _clip = VideoPlayerController.networkUrl(Uri.parse(videoUrl))..initialize();`
// then `_clip.play()` / `pause()` / `seekTo(Duration.zero)` from buttons.
VideoPlayer(_clip)
// Media session, background playback, picture-in-picture, remote playback. In the State:
// `final _player = VideoViewController();`, then `_player.enterPictureInPicture()`.
VideoView(
  url: videoUrl,
  controller: _player,
  mediaMetadata: MediaMetadata(title: title, artist: channel, artUri: Uri.parse(thumb)),
  allowBackgroundPlayback: true,
  pictureInPicture: PictureInPictureMode.auto,
  allowRemotePlayback: true,
  onNextTrack: playNext,
)
```

`MobileScanner` comes from `package:mobile_scanner/mobile_scanner.dart`,
`WebViewWidget` from `package:webview_flutter/webview_flutter.dart`, `Lottie`
from `package:lottie/lottie.dart`, and `NativeMapView`, `ThreeLive`, and
`VideoView` / `AudioView` from `package:aether_flutter/native_map_view.dart`,
`three_live.dart`, and `media.dart`. `VideoPlayer` / `VideoPlayerController`
come from `package:video_player/video_player.dart`; prefer `VideoView` when you
need platform controls, a poster, or media sessions. The controller must be
created with `VideoPlayerController.networkUrl(Uri.parse(url))`, in its field's
initializer or assigned to a `late VideoPlayerController` field in `initState`,
and configured with `initialize()` (any `.then(...)` is dropped: the native
player loads itself), `setLooping(true)`, `setVolume(0)`, or `play()`, as
cascades or as `initState` statements. `controller.value.isPlaying` reads
whether it is playing (a play / pause toggle works as written), and
`value.isInitialized` is `true`; other `value` fields (`aspectRatio`,
`position`) have no counterpart, so wrap the player in a fixed `AspectRatio`.

Flutter's `BorderStyle` has no `dashed`, so a dashed outline is
`BoxDecoration(border: DashedBorder.all(color: ..., width: 1))` from
`package:aether_flutter/borders.dart` (solid on stock Flutter). `Text` has no
`matchTextDirection`; mirror a text glyph in right-to-left locales with
`Transform.flip(flipX: Directionality.of(context) == TextDirection.rtl, child:
Text('→'))` (`Icon` and `Image` take `matchTextDirection: true` directly).

### Localization (gen-l10n)

```dart
import 'dart:ui';
import 'package:flutter_gen/gen_l10n/app_localizations.dart';
import 'package:aether_flutter/localization.dart';
import 'package:intl/intl.dart';
import 'package:styled_text/styled_text.dart';

final l10n = AppLocalizations.of(context)!;
Text(l10n.i18nDemoTitle)      // locales/en.json key `i18n_demo.title`
Text(l10n.greeting(name))     // placeholders, in order
Text(l10n.cartItems(count))   // plural / ordinal / select variants
context.setLocale(const Locale('es')); // context.resetLocale() for the device locale
Localizations.localeOf(context).languageCode
Directionality.of(context).name
PlatformDispatcher.instance.locale
NumberFormat.simpleCurrency(name: 'EUR').format(price) // decimalPattern(), percentPattern(), compact()
DateFormat.yMMMMd().format(date)
RelativeTimeFormat(null, RelativeTimeNumeric.auto).format(-1, RelativeTimeUnit.day)
ListFormat().format(['a', 'b', 'c'])
StyledText(
  text: l10n.terms, // 'Read the <link>terms</link> <b>now</b>'
  tags: {
    'b': StyledTextTag(style: const TextStyle(fontWeight: FontWeight.bold)),
    'link': StyledTextActionTag((_, __) => Navigator.of(context).pushNamed('terms')),
  },
)
Text(userText,
    textDirection: Bidi.detectRtlDirectionality(userText) ? TextDirection.rtl : TextDirection.ltr)
TextButton(onPressed: () => context.setLocale(const Locale('es')),
    child: Text('Español', locale: const Locale('es')))
```
