// Copyright 2026 Google LLC
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

use super::*;
use crate::ast::UiExpr;

/// The internal call `src` lowers to (the call itself when no idiom owns it).
fn lower(src: &str) -> String {
    lower_call_text(src).expect("supported shape").unwrap_or_else(|| src.to_string())
}

fn unsupported(src: &str) -> (&'static str, String) {
    lower_call_text(src).expect_err("unsupported shape")
}

/// `src` parsed as a widget, through the parser's idiom hook.
fn parse(src: &str) -> WidgetNode {
    crate::parser::parse_widget(&DartCode::new(src)).expect("a widget")
}

#[test]
fn buttons_take_disabled_style_and_lang() {
    let out = lower(
        "TextButton(style: TextButton.styleFrom(visualDensity: VisualDensity.compact), onPressed: items.isEmpty ? null : clear, child: const Text('Clear'))",
    );
    assert_eq!(
        out,
        "TextButton(visualDensity: VisualDensity.compact, disabled: items.isEmpty, onPressed: clear, child: const Text('Clear'))"
    );
    let out = lower(
        "FilledButton(onPressed: hasDraft ? () { save(); } : null, child: Text('English', locale: const Locale('en')))",
    );
    assert_eq!(
        out,
        "FilledButton(lang: 'en', disabled: !hasDraft, onPressed: () { save(); }, child: Text('English'))"
    );
    // Other `styleFrom` arguments stay on the style.
    let out = lower(
        "FilledButton(style: FilledButton.styleFrom(visualDensity: v, padding: p), onPressed: go, child: x)",
    );
    assert_eq!(
        out,
        "FilledButton(visualDensity: v, style: FilledButton.styleFrom(padding: p), onPressed: go, child: x)"
    );
    // Only the first `style:` is the one `styleFrom(visualDensity:)` is read from.
    assert_eq!(
        lower("ElevatedButton(style: ElevatedButton.styleFrom(visualDensity: v), style: s, onPressed: go, child: x)"),
        "ElevatedButton(visualDensity: v, style: s, onPressed: go, child: x)"
    );
}

#[test]
fn a_labelled_control_takes_the_label() {
    let out = lower(
        "Semantics(label: 'Dark mode', child: FilledButton(onPressed: on ? go : null, child: x))",
    );
    assert_eq!(
        out,
        "FilledButton(semanticLabel: 'Dark mode', disabled: !on, onPressed: go, child: x)"
    );
    // Any other `Semantics` is left as it is.
    assert!(lower_call_text("Semantics(label: 'x', child: Text('y'))").unwrap().is_none());
}

#[test]
fn progress_indicators_take_size_and_max() {
    assert_eq!(
        lower("SizedBox.square(dimension: 20, child: CircularProgressIndicator(strokeWidth: 2))"),
        "CircularProgressIndicator(size: 'small')"
    );
    assert_eq!(
        lower("SizedBox(width: 40, height: 40, child: CircularProgressIndicator())"),
        "CircularProgressIndicator(size: 'large')"
    );
    assert_eq!(lower("LinearProgressIndicator()"), "LinearProgressIndicator(max: 100)");
    assert_eq!(
        lower("LinearProgressIndicator(value: done / 100, minHeight: 4)"),
        "LinearProgressIndicator(value: done, max: 100, minHeight: 4)"
    );
    assert!(lower_call_text("LinearProgressIndicator(value: 0.5)").unwrap().is_none());
}

#[test]
fn selection_controls_become_aether_controls() {
    assert_eq!(
        lower(
            "SegmentedButton<String>(segments: const [ButtonSegment(value: 'Daily', label: Text('Daily'))], selected: {freq}, onSelectionChanged: (s) => setState(() => freq = s.first))"
        ),
        "SegmentedControl(value: freq, options: const ['Daily'], onChanged: (s) => setState(() => freq = s))"
    );
    assert_eq!(
        lower(
            "DropdownButton<String>(value: plan, items: const ['A', 'B'].map((p) => DropdownMenuItem(value: p, child: Text(p))).toList(), onChanged: f)"
        ),
        "DropdownButton(value: plan, options: const ['A', 'B'], onChanged: f)"
    );
    assert_eq!(
        lower(
            "CheckboxListTile(value: v, title: const Text('Subscribe'), dense: true, onChanged: f)"
        ),
        "Checkbox(value: v, label: 'Subscribe', onChanged: f)"
    );
    assert_eq!(
        lower(
            "InputDatePickerFormField(initialDate: DateTime.parse(d), fieldHintText: 'Pick', onDateSubmitted: (x) => setState(() => d = x.toIso8601String().substring(0, 10)))"
        ),
        "DatePicker(value: d, placeholder: 'Pick', onChanged: (x) => setState(() => d = x))"
    );
}

#[test]
fn expansion_tiles_become_details_with_a_summary() {
    assert_eq!(
        lower(
            "ExpansionTile(initiallyExpanded: true, title: const Text('More'), shape: s, children: [Text('a'), Text('b')])"
        ),
        "ExpansionTile(open: true, shape: s, children: [Summary(child: const Text('More')), Text('a'), Text('b')])"
    );
}

#[test]
fn svg_pictures_become_images() {
    assert_eq!(
        lower("SvgPicture.network('https://x/logo.svg', width: 24, semanticsLabel: 'Logo', colorFilter: f)"),
        "SvgImage.network('https://x/logo.svg', width: 24, semanticLabel: 'Logo')"
    );
    assert_eq!(
        lower("SvgPicture.string('<svg/>')"),
        format!("SvgImage.network('data:image/svg+xml;base64,{}')", media::base64("<svg/>"))
    );
    assert_eq!(unsupported("SvgPicture.memory(bytes)").0, "AE2011");
}

#[test]
fn base64_matches_rfc_4648() {
    assert_eq!(media::base64(""), "");
    assert_eq!(media::base64("f"), "Zg==");
    assert_eq!(media::base64("fo"), "Zm8=");
    assert_eq!(media::base64("foo"), "Zm9v");
    assert_eq!(media::base64("foobar"), "Zm9vYmFy");
}

#[test]
fn links_and_extension_views_take_their_attributes() {
    assert_eq!(
        lower(
            "Link(uri: Uri.parse('https://example.com'), target: LinkTarget.blank, builder: (context, followLink) => TextButton(onPressed: followLink, child: const Text('Visit')))"
        ),
        "Link(href: 'https://example.com', target: '_blank', child: const Text('Visit'))"
    );
    assert_eq!(
        lower("VideoView(url: u, showControls: true, controller: _video, preload: Preload.auto)"),
        "VideoPlayer(src: u, controls: true, id: 'video', preload: 'auto')"
    );
    assert_eq!(
        lower("NativeMapView(latitude: 37.4, longitude: -122.1, fallback: f)"),
        "NativeMapView(latitude: '37.4', longitude: '-122.1', width: '100%', height: '100%', fallback: f)"
    );
    assert_eq!(
        lower(
            "Lottie.network(u, repeat: true, errorBuilder: (c, e, s) => const Icon(Icons.error))"
        ),
        "Lottie(url: u, playbackState: 'playing', loop: true, fallback: const Icon(Icons.error))"
    );
    assert_eq!(
        lower("WebViewWidget(controller: WebViewController()..loadHtmlString(html))"),
        "HtmlElementView(srcDoc: html)"
    );
}

#[test]
fn linear_gauge_ranges_become_meter_thresholds() {
    assert_eq!(
        lower(
            "SfLinearGauge(ranges: const [LinearGaugeRange(startValue: 80, endValue: 100, color: Colors.red), LinearGaugeRange(startValue: 0, endValue: 50, color: Colors.green), LinearGaugeRange(startValue: 50, endValue: 80, color: Colors.amber)], barPointers: [LinearBarPointer(value: load)])"
        ),
        "Meter(value: load, min: 0, max: 100, low: 50, high: 80, optimum: 25)"
    );
    let (code, message) = unsupported("SfLinearGauge(ranges: const [])");
    assert_eq!(code, UNSUPPORTED_IDIOM);
    assert!(message.contains("barPointers"), "{message}");
}

#[test]
fn data_tables_become_sections() {
    let out = lower(
        "DataTable(columns: const [DataColumn(label: Text('Region'))], rows: const [DataRow(cells: [DataCell(Semantics(header: true, child: Text('EU'))), DataCell(Text('1'))])], sortAscending: true)",
    );
    assert_eq!(
        out,
        "DataTable(children: [TableHead(children: [TableRow(children: [TableHeaderCell(scope: 'col', child: Text('Region'))])]), TableBody(children: [TableRow(children: [TableHeaderCell(scope: 'row', child: Text('EU')), TableCell(child: Text('1'))])])])"
    );
    // Mapped rows keep their `DataRow`s, which lower on their own as they are parsed.
    let out = lower(
        "DataTable(columns: const [DataColumn(label: Text('N'))], rows: items.map((i) => DataRow(cells: [DataCell(Text(i))])).toList())",
    );
    assert!(out.contains("TableBody(children: [...items.map((i) => DataRow("), "{out}");
    assert_eq!(
        lower("DataRow(cells: [DataCell(Text(i))], selected: s)"),
        "TableRow(children: [DataCell(Text(i))])"
    );
    assert_eq!(lower("DataCell(Text(i))"), "TableCell(child: Text(i))");
    // Rows the compiler cannot enumerate.
    let (code, message) = unsupported("DataTable(columns: const [], rows: _rows())");
    assert_eq!(code, "AE2012");
    assert!(message.contains("`DataTable(rows: ...)`"), "{message}");
}

#[test]
fn semantic_flutter_tables_become_sections() {
    let out = lower(
        "Table(columnWidths: const {0: FractionColumnWidth(0.6), 1: FractionColumnWidth(0.4)}, children: const [TableRow(children: [Semantics(header: true, child: Text('Region')), Semantics(header: true, child: Text('Up'))]), TableRow(children: [Semantics(header: true, child: Text('eu')), Text('99%')])])",
    );
    assert!(out.starts_with("DataTable("), "{out}");
    assert!(
        out.contains(
            "TableColGroup(children: [FractionallySizedBox(widthFactor: 0.6, child: TableCol())"
        ),
        "{out}"
    );
    assert!(
        out.contains("TableHead(children: [TableRow(children: [TableHeaderCell(scope: 'col', child: Text('Region'))"),
        "{out}"
    );
    assert!(
        out.contains("TableRow(children: [TableHeaderCell(scope: 'row', child: Text('eu')), TableCell(child: Text('99%'))])"),
        "{out}"
    );
    // A plain `Table` is left as it is; one whose rows cannot be enumerated is `AE2012`.
    assert!(lower_call_text("Table(children: [TableRow(children: [Text('a')])])")
        .unwrap()
        .is_none());
    assert_eq!(unsupported("Table(children: rows)").0, "AE2012");
}

#[test]
fn table_view_list_becomes_sections_with_colspan_and_footer() {
    let out = lower(
        "TableView.list(pinnedRowCount: 1, columnBuilder: (i) => TableSpan(extent: FractionalTableSpanExtent(const [0.5, 0.25, 0.25][i])), rowBuilder: (i) => i == 2 ? const TableSpan(extent: FixedTableSpanExtent(40), foregroundDecoration: TableSpanDecoration(border: TableSpanBorder(leading: BorderSide(width: 2)))) : const TableSpan(extent: FixedTableSpanExtent(40)), cells: const [[TableViewCell(child: Text('Region')), TableViewCell(child: Text('Up')), TableViewCell(child: Text('Status'))], [TableViewCell(child: Semantics(header: true, child: Text('us'))), TableViewCell(child: Text('99%')), TableViewCell(child: Text('Active'))], [TableViewCell(child: Text('Average')), TableViewCell(columnMergeStart: 1, columnMergeSpan: 2, child: Text('99% ok')), TableViewCell(columnMergeStart: 1, columnMergeSpan: 2, child: Text('99% ok'))]])",
    );
    assert!(
        out.contains("TableColGroup(children: [FractionallySizedBox(widthFactor: 0.5"),
        "{out}"
    );
    assert!(out.contains("TableHead(children: [TableRow(children: [TableHeaderCell(scope: 'col', child: Text('Region'))"), "{out}");
    assert!(out.contains("TableHeaderCell(scope: 'row', child: Text('us'))"), "{out}");
    assert!(
        out.contains("TableFoot(children: [TableRow(children: [TableCell(child: Text('Average')), TableCell(colSpan: 2, child: Text('99% ok'))])])"),
        "{out}"
    );
    assert_eq!(unsupported("TableView.builder(cellBuilder: b)").0, UNSUPPORTED_IDIOM);
}

#[test]
fn translated_rich_text_becomes_trans() {
    assert_eq!(
        lower(
            "StyledText(text: l10n.t('legal.terms'), style: s, tags: {'b': StyledTextTag(style: b), 'link': StyledTextActionTag((text, attrs) => open())})"
        ),
        "l10n.rich('legal.terms', style: s, components: {'b': const Text(''), 'link': TextButton(onPressed: () => open(), child: const Text(''))})"
    );
    assert_eq!(unsupported("StyledText(text: 'plain')").0, UNSUPPORTED_IDIOM);
}

#[test]
fn the_parser_lowers_nested_idioms() {
    let w = parse(
        "Column(children: [ExpansionTile(title: Text('More'), children: [CheckboxListTile(value: v, title: Text('Opt'), onChanged: f)])])",
    );
    let UiExpr::Widget(tile) = &w.children_ui[0] else { panic!("{w:?}") };
    assert_eq!(tile.named_args.get("open"), None);
    let kinds: Vec<&str> = tile
        .children_ui
        .iter()
        .filter_map(|c| match c {
            UiExpr::Widget(k) => Some(k.widget_type.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(kinds, ["Summary", "Checkbox"]);
}

#[test]
fn a_header_before_a_table_is_its_caption() {
    let w = parse(
        "Column(children: [Semantics(header: true, child: Padding(padding: p, child: Text('Regions'))), SizedBox(child: Table(children: [TableRow(children: [Semantics(header: true, child: Text('A'))])])), Text('after')])",
    );
    assert_eq!(w.children_ui.len(), 2, "{w:?}");
    let UiExpr::Widget(sized) = &w.children_ui[0] else { panic!("{w:?}") };
    let table = sized.child().expect("table");
    assert_eq!(table.widget_type, "DataTable");
    let UiExpr::Widget(first) = &table.children_ui[0] else { panic!("{table:?}") };
    assert_eq!(first.widget_type, "Padding");
    assert_eq!(first.child().map(|c| c.widget_type.as_str()), Some("TableCaption"));
}

#[test]
fn unsupported_shapes_are_reported_once_at_the_authored_span() {
    let diags = IdiomDiagnostics::begin();
    let src = "Column(children: [\n  ExpansionTile(title: Text('t'), children: [\n    SegmentedButton(selected: {x}),\n  ]),\n])";
    parse(src);
    let mut sink = DartDiagnosticSink::new();
    diags.drain("t.dart", &mut sink);
    let found: Vec<_> = sink.diagnostics().iter().map(|d| (d.code, d.span.line)).collect();
    assert_eq!(found, [(UNSUPPORTED_IDIOM, 3)], "{:?}", sink.diagnostics());
    assert_eq!(sink.diagnostics()[0].severity, Severity::Error);
}

#[test]
fn source_map_preserves_authored_lines_across_class_idioms_and_widget_reparses() {
    let authored = "\
class _S extends State<S> {\n\
  final todo = TextEditingController();\n\
  @override\n\
  Widget build(BuildContext context) => Column(children: [\n\
    TextField(controller: todo),\n\
    ExpansionTile(title: const Text('More'), children: [\n\
      SegmentedButton(selected: {todo}),\n\
    ]),\n\
  ]);\n\
}\n";
    let file = crate::idioms::desugar_idiomatic_flutter_file(
        authored,
        &crate::idioms::IdiomContext::default(),
    );
    let diags = IdiomDiagnostics::begin();
    let mut sink = DartDiagnosticSink::new();
    let ast = crate::parser::parse_source_file(&file, "s.dart", &mut sink);
    diags.drain("s.dart", &mut sink);
    let found: Vec<_> = sink.diagnostics().iter().map(|d| (d.code, d.span.line)).collect();
    assert_eq!(found, [(UNSUPPORTED_IDIOM, 7)], "{:?}", sink.diagnostics());
    let root = ast.classes[0].build_method().unwrap().root_widget.as_ref().unwrap();
    let UiExpr::Widget(tile) = &root.children_ui[1] else { panic!("{root:?}") };
    assert_eq!(tile.span.line, 6);
    let UiExpr::Widget(seg) = &tile.children_ui[1] else { panic!("{tile:?}") };
    assert_eq!(seg.span.line, 7);

    #[test]
    fn segmented_button_keeps_labels_that_differ_from_values() {
        let out = lower(
            "SegmentedButton<String>(segments: const [ButtonSegment(value: 'jsx', label: Text('JSX')), ButtonSegment(value: 'compose', label: Text('Compose'))], selected: const {'jsx'}, onSelectionChanged: (s) => go(s.first))",
        );
        assert!(
            out.contains(
                "{'label': 'JSX', 'value': 'jsx'}, {'label': 'Compose', 'value': 'compose'}"
            ),
            "{out}"
        );
    }
}

#[test]
fn segmented_button_preserves_style() {
    let out = lower(
        "SegmentedButton<String>(style: const ButtonStyle(visualDensity: VisualDensity.compact), segments: const [ButtonSegment(value: 'a', label: Text('A'))], selected: const {'a'})",
    );
    assert!(
        out.contains("style: const ButtonStyle(visualDensity: VisualDensity.compact)"),
        "{out}"
    );
}
