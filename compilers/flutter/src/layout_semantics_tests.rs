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

//! Flutter layout and collection semantics the lowering keeps: flex children that shrink into
//! their share, rows whose mapped `Expanded` children fill the width, `LayoutBuilder` sizes
//! relative to the parent, counted loops over a `Map`, and getters that sort or filter a local
//! list (never dropping a statement they cannot fold).

use super::*;

/// A `StatefulWidget` screen whose state class has `fields`, `getters` and the `build` body
/// `build`.
fn screen(fields: &str, getters: &str, build: &str) -> String {
    format!(
        r#"
import 'package:flutter/material.dart';

class Item {{
  final String name;
  final int weight;
  final double price;
  final int stops;
  final Color color;
  const Item(this.name, this.weight, this.price, this.stops, this.color);
}}

class Probe extends StatefulWidget {{
  const Probe({{super.key}});
  @override
  State<Probe> createState() => _ProbeState();
}}

class _ProbeState extends State<Probe> {{
  List<Item> _items = const [
    Item('a', 3, 30.0, 0, Color(0xFFEF4444)),
    Item('b', 1, 10.0, 1, Color(0xFF3B82F6)),
  ];
  Map<String, int> _breakdown = const {{'DNS': 12, 'TLS': 30}};
  int _mode = 0;
  int _sort = 0;
  double _ratio = 0.4;
{fields}
{getters}

  @override
  Widget build(BuildContext context) {{
{build}
  }}
}}
"#
    )
}

fn tsx(src: &str) -> String {
    let mut sink = DartDiagnosticSink::new();
    transpile_dart_str_to_tsx(
        src,
        Path::new("probe.dart"),
        &DartCompileOptions::default(),
        &mut sink,
    )
    .expect("lowers")
    .tsx_source
}

/// Compiles `src` all the way to a `UIScreen`, asserting no error diagnostics.
fn compiles_cleanly(src: &str) {
    let mut sink = DartDiagnosticSink::new();
    let res =
        compile_dart_str(src, Path::new("probe.dart"), &DartCompileOptions::default(), &mut sink);
    assert!(res.is_ok(), "compile failed: {:?}\n{}", sink.diagnostics(), tsx(src));
}

#[test]
fn expanded_and_flexible_shrink_into_their_share() {
    let src = screen(
        "",
        "",
        r#"    return Row(
      children: [
        const SizedBox(width: 146, height: 40),
        Expanded(
          child: Column(children: [
            const Text('Protein'),
            LinearProgressIndicator(value: _ratio),
          ]),
        ),
        Flexible(child: Text('A long label that should wrap inside its share')),
      ],
    );"#,
    );
    let out = tsx(&src);
    assert!(
        out.contains("flexGrow: 1, flexBasis: 0, flexShrink: 1, minWidth: 0"),
        "Expanded shrinks below its content's min-content width:\n{out}"
    );
    assert!(
        out.contains("flexGrow: 1, flexShrink: 1, minWidth: 0"),
        "Flexible shrinks below its content's min-content width:\n{out}"
    );
    compiles_cleanly(&src);
}

#[test]
fn expanded_children_of_a_column_keep_their_content_height() {
    let src = screen(
        "",
        "",
        r#"    return Column(children: [
      Expanded(child: Column(children: const [Text('PRIMARY'), Text('FL 360')])),
      const SizedBox(height: 16),
      Expanded(child: Column(children: const [Text('AP1'), Text('Next waypoint')])),
    ]);"#,
    );
    let out = tsx(&src);
    assert!(
        !out.contains("minHeight: 0"),
        "a content-sized column would stack zero-basis children on each other:\n{out}"
    );
}

#[test]
fn a_flex_childs_own_minimum_wins() {
    let src = screen(
        "",
        "",
        r#"    return Row(
      children: [
        Expanded(
          child: ConstrainedBox(
            constraints: const BoxConstraints(minWidth: 40),
            child: const Text('x'),
          ),
        ),
      ],
    );"#,
    );
    let out = tsx(&src);
    assert!(out.contains("minWidth: 40"), "{out}");
    assert!(!out.contains("minWidth: 0"), "{out}");
}

#[test]
fn a_row_of_mapped_or_looped_expanded_children_fills_the_width() {
    for children in [
        "_items.map((item) => Expanded(flex: item.weight, child: Container(color: item.color))).toList()",
        "[for (final item in _items) Expanded(flex: item.weight, child: Container(color: item.color))]",
        "[for (int i = 0; i < _items.length; i++) Expanded(flex: _items[i].weight, child: Container(color: _items[i].color))]",
        "[if (_mode == 0) Expanded(child: Container(color: const Color(0xFF000000)))]",
    ] {
        let src = screen(
            "",
            "",
            &format!(
                r#"    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        ClipRRect(
          borderRadius: BorderRadius.circular(6),
          child: SizedBox(height: 10, child: Row(children: {children})),
        ),
      ],
    );"#
            ),
        );
        let out = tsx(&src);
        let row = out.lines().find(|l| l.contains("height: 10")).unwrap_or_default();
        assert!(row.contains("width: '100%'"), "{children}: the bar's row fills the width:\n{out}");
        compiles_cleanly(&src);
    }
}

#[test]
fn layout_builder_sizes_are_fractions_of_the_parent() {
    let src = screen(
        "",
        "",
        r#"    return Column(children: [
      LayoutBuilder(builder: (context, constraints) {
        final half = constraints.maxWidth * 0.5;
        return Container(width: half, height: 4, color: const Color(0xFF22C55E));
      }),
      LayoutBuilder(builder: (context, constraints) {
        final fill = (constraints.maxWidth * _ratio).clamp(0.0, constraints.maxWidth);
        return Container(width: fill, height: 5, color: const Color(0xFFF97316));
      }),
      LayoutBuilder(builder: (context, constraints) {
        final w = constraints.maxWidth > 0 ? constraints.maxWidth : 300.0;
        return SizedBox(width: w, height: 10, child: const Text('bar'));
      }),
      LayoutBuilder(builder: (context, constraints) {
        return constraints.maxWidth > 600 ? const Text('wide') : const Text('narrow');
      }),
      LayoutBuilder(builder: (context, constraints) {
        return SizedBox(width: constraints.maxWidth - 32, child: const Text('inset'));
      }),
    ]);"#,
    );
    let out = tsx(&src);
    assert!(out.contains("width: '50%'"), "maxWidth * 0.5 is half the parent:\n{out}");
    assert!(
        out.contains("width: `${Math.min(Math.max((_ratio), 0), 1) * 100}%`"),
        "a clamped fraction stays within the parent:\n{out}"
    );
    assert!(out.contains("width: '100%'"), "a guarded maxWidth is the whole parent:\n{out}");
    assert!(
        out.contains("__ae_viewportWidth > 600"),
        "a breakpoint keeps reading the viewport's width:\n{out}"
    );
    assert!(
        out.contains("__ae_viewportWidth - 32"),
        "a size no percentage expresses keeps the viewport's width:\n{out}"
    );
    assert!(out.contains("useWindowDimensions()"), "{out}");
    assert!(!out.contains("__ae_lbMax"), "no placeholder leaks into the TSX:\n{out}");
    compiles_cleanly(&src);
}

#[test]
fn a_counted_loop_over_a_map_reads_its_entries() {
    let src = screen(
        "",
        "",
        r#"    return Row(children: [
      for (int i = 0; i < _breakdown.length; i++)
        Expanded(
          flex: _breakdown.values.elementAt(i),
          child: Text('${_breakdown.keys.elementAt(i)}: ${_breakdown.values.elementAt(i)}ms'),
        ),
    ]);"#,
    );
    let out = tsx(&src);
    assert!(out.contains("Object.entries(_breakdown).map((__entry_i) =>"), "{out}");
    assert!(out.contains("flexGrow: __entry_i[1]"), "{out}");
    assert!(out.contains("{__entry_i[0]}: {__entry_i[1]}ms"), "{out}");
    assert!(!out.contains("_breakdown.map("), "a Map has no `.map`:\n{out}");
    compiles_cleanly(&src);
}

#[test]
fn a_getter_that_filters_then_sorts_a_copy_keeps_both() {
    let src = screen(
        "",
        r#"  List<Item> get _shown {
    List<Item> list = List.from(_items);
    if (_mode == 1) {
      list = list.where((f) => f.stops == 0).toList();
    } else if (_mode == 2) {
      list = list.where((f) => f.price < 20).toList();
    }
    if (_sort == 0) {
      list.sort((a, b) => a.price.compareTo(b.price));
    } else {
      list.sort((a, b) => a.name.compareTo(b.name));
    }
    return list;
  }"#,
        r#"    final shown = _shown;
    return Column(children: shown.map((f) => Text(f.name)).toList());"#,
    );
    let out = tsx(&src);
    let getter = out.lines().find(|l| l.contains("const _shown =")).expect("getter const");
    assert!(getter.contains(".sort("), "the sort is kept:\n{getter}");
    assert!(getter.contains(".filter("), "the filters are kept:\n{getter}");
    assert!(getter.contains("_items"), "the sort reads the filtered copy:\n{getter}");
    assert!(!getter.contains("[...list]"), "every `list` is its previous value:\n{getter}");
    assert!(!getter.contains("compareTo"), "{getter}");
    assert!(
        getter.contains("((a.price) < (b.price) ? -1 : ((a.price) > (b.price) ? 1 : 0))"),
        "{getter}"
    );
    compiles_cleanly(&src);
}

#[test]
fn a_getter_sorting_without_a_comparator_orders_like_dart() {
    let src = screen(
        "",
        r#"  List<double> get _prices {
    final list = _items.map((i) => i.price).toList();
    list.sort();
    return list;
  }"#,
        r#"    return Column(children: _prices.map((p) => Text('$p')).toList());"#,
    );
    let out = tsx(&src);
    let getter = out.lines().find(|l| l.contains("const _prices =")).expect("getter const");
    assert!(
        getter.contains(".sort((__a, __b) => ((__a) < (__b) ? -1 : ((__a) > (__b) ? 1 : 0)))"),
        "JS's default sort compares strings:\n{getter}"
    );
}

#[test]
fn a_getter_mutating_a_local_in_a_way_the_fold_cannot_express_runs_as_written() {
    let src = screen(
        "",
        r#"  List<String> get _names {
    final list = <String>['a', 'b'];
    list.shuffle();
    return list;
  }"#,
        r#"    return Column(children: _names.map((n) => Text(n)).toList());"#,
    );
    let out = tsx(&src);
    let getter = out.lines().find(|l| l.contains("const _names =")).expect("getter const");
    assert!(getter.contains("(() =>"), "falls back to the body as written:\n{out}");
    assert!(out.contains("list.shuffle()"), "the statement is not dropped:\n{out}");
}

#[test]
fn compare_to_lowers_to_an_ordering() {
    assert_eq!(
        crate::expr::lower_dart_expr("a.price.compareTo(b.price)"),
        "((a.price) < (b.price) ? -1 : ((a.price) > (b.price) ? 1 : 0))"
    );
    assert_eq!(
        crate::expr::lower_dart_expr("next().compareTo(other())"),
        "((__a, __b) => (__a < __b ? -1 : (__a > __b ? 1 : 0)))(next(), other())"
    );
    assert_eq!(
        crate::expr::lower_dart_expr("Comparable.compare(a, b)"),
        "((a) < (b) ? -1 : ((a) > (b) ? 1 : 0))"
    );
}

#[test]
fn layout_builder_and_fractional_children_stretch_un_sized_ancestors_in_non_stretch_columns() {
    let src = screen(
        "",
        "",
        r#"    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        LayoutBuilder(
          builder: (context, constraints) {
            final double w = constraints.maxWidth;
            return SizedBox(
              height: 16,
              child: Stack(
                alignment: Alignment.centerLeft,
                children: [
                  Container(width: w, height: 4, color: const Color(0xFFE2E8F0)),
                  Container(width: w * 0.65, height: 4, color: const Color(0xFF3B82F6)),
                  Positioned(
                    left: w * 0.65,
                    child: Container(width: 12, height: 12, color: const Color(0xFF1D4ED8)),
                  ),
                ],
              ),
            );
          },
        ),
        LayoutBuilder(
          builder: (context, constraints) {
            return SizedBox(
              height: 12,
              child: Stack(
                children: [
                  Container(
                    width: constraints.maxWidth * 0.4,
                    height: 6,
                    color: const Color(0xFF10B981),
                  ),
                ],
              ),
            );
          },
        ),
        SizedBox(
          height: 8,
          child: FractionallySizedBox(
            alignment: Alignment.centerLeft,
            widthFactor: 0.5,
            child: Container(color: const Color(0xFFF59E0B)),
          ),
        ),
      ],
    );"#,
    );
    let out = tsx(&src);
    let h16 = out.lines().find(|l| l.contains("height: 16")).unwrap_or_default();
    assert!(
        h16.contains("width: '100%'"),
        "Stack wrapping constraint-sized tracks must stretch horizontally in a start-aligned Column:\n{out}"
    );
    let h12 = out.lines().find(|l| l.contains("<ZStack style={{height: 12,")).unwrap_or_default();
    assert!(
        h12.contains("width: '100%'"),
        "Stack wrapping a fractional constraint child must also stretch horizontally:\n{out}"
    );
    let h8 = out.lines().find(|l| l.contains("height: 8")).unwrap_or_default();
    assert!(
        h8.contains("width: '100%'"),
        "SizedBox wrapping a FractionallySizedBox must stretch horizontally:\n{out}"
    );
    assert!(out.contains("left: '65%'"), "Positioned left fraction lowers to percentage:\n{out}");
    compiles_cleanly(&src);
}

#[test]
fn scaffold_body_fills_viewport_height_when_it_stretches_vertically() {
    // Sole `body:` with a Column containing an Expanded scroll view must fill `<main>` so CSS
    // Flexbox does not collapse the `flex: 1 1 0%; min-height: 0` scroll area to 0px.
    let sole_body = screen(
        "",
        "",
        r#"    return Scaffold(
      body: Column(
        children: [
          const Text('Header'),
          Expanded(
            child: SingleChildScrollView(
              child: Column(children: const [Text('Row 1'), Text('Row 2')]),
            ),
          ),
        ],
      ),
    );"#,
    );
    let out = tsx(&sole_body);
    let root_col = out.lines().find(|l| l.contains("<VStack")).unwrap_or_default();
    assert!(
        root_col.contains("height: '100%'"),
        "Scaffold sole body Column with Expanded child must fill viewport height:\n{out}"
    );
    compiles_cleanly(&sole_body);

    // Multi-slot Scaffold (`appBar:` + `body:`) must flex-grow `body:` to share `<main>` cleanly
    // instead of overflowing with `height: '100%'`.
    let with_app_bar = screen(
        "",
        "",
        r#"    return Scaffold(
      appBar: AppBar(title: const Text('Title')),
      body: Column(
        children: [
          Expanded(
            child: SingleChildScrollView(
              child: Column(children: const [Text('Row 1')]),
            ),
          ),
        ],
      ),
    );"#,
    );
    let out = tsx(&with_app_bar);
    let root_col = out.lines().find(|l| l.contains("<VStack")).unwrap_or_default();
    assert!(
        root_col.contains("flexGrow: 1") && root_col.contains("minHeight: 0"),
        "Scaffold body alongside AppBar must flex into remaining height:\n{out}"
    );
    assert!(
        !root_col.contains("height: '100%'"),
        "Scaffold body alongside AppBar must not set height: 100%:\n{out}"
    );
    compiles_cleanly(&with_app_bar);

    // Content-sized Scaffold body without Expanded/flex children stays auto-height so `<main>`
    // scrolls naturally.
    let content_body = screen(
        "",
        "",
        r#"    return Scaffold(
      body: Column(children: const [Text('Static A'), Text('Static B')]),
    );"#,
    );
    let out = tsx(&content_body);
    let root_col = out.lines().find(|l| l.contains("<VStack")).unwrap_or_default();
    assert!(
        !root_col.contains("height: '100%'") && !root_col.contains("flexGrow: 1"),
        "Content-sized Scaffold body without flex children must remain auto-height:\n{out}"
    );
    compiles_cleanly(&content_body);
}
