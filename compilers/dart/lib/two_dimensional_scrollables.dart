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

/// Signature-accurate subset of the Flutter team's
/// `package:two_dimensional_scrollables` (`TableView`). `dartc` lowers
/// `TableView.list` to a semantic `<table>`: `pinnedRowCount` header rows
/// become `<thead>`, a last row whose `rowBuilder` span draws a leading
/// (top) border becomes `<tfoot>`, `TableViewCell(columnMergeStart:,
/// columnMergeSpan:)` becomes `colSpan`, and `columnBuilder` fractional
/// extents become `<col>` widths.
library two_dimensional_scrollables;

import 'painting.dart';
import 'widgets.dart';

abstract class TableSpanExtent {
  const TableSpanExtent();
}

class FixedTableSpanExtent extends TableSpanExtent {
  const FixedTableSpanExtent(double pixels);
}

class FractionalTableSpanExtent extends TableSpanExtent {
  const FractionalTableSpanExtent(double fraction);
}

class RemainingTableSpanExtent extends TableSpanExtent {
  const RemainingTableSpanExtent();
}

class TableSpanBorder {
  const TableSpanBorder({
    BorderSide leading = BorderSide.none,
    BorderSide trailing = BorderSide.none,
  });
}

class TableSpanDecoration {
  const TableSpanDecoration({
    TableSpanBorder? border,
    Color? color,
    BorderRadius? borderRadius,
  });
}

class TableSpanPadding {
  const TableSpanPadding({double leading = 0, double trailing = 0});
  const TableSpanPadding.all(double value);
}

class TableSpan {
  const TableSpan({
    required TableSpanExtent extent,
    TableSpanPadding? padding,
    TableSpanDecoration? backgroundDecoration,
    TableSpanDecoration? foregroundDecoration,
  });
}

class TableViewCell extends Widget {
  const TableViewCell({
    super.key,
    int? rowMergeStart,
    int? rowMergeSpan,
    int? columnMergeStart,
    int? columnMergeSpan,
    bool addRepaintBoundaries = true,
    required Widget child,
  });
}

class TableVicinity {
  final int row;
  final int column;
  const TableVicinity({required this.row, required this.column});
}

class TableView extends Widget {
  const TableView.list({
    super.key,
    bool primary = false,
    Axis mainAxis = Axis.vertical,
    int pinnedRowCount = 0,
    int pinnedColumnCount = 0,
    required TableSpan Function(int index) columnBuilder,
    required TableSpan Function(int index) rowBuilder,
    List<List<TableViewCell>> cells = const [],
  });
  const TableView.builder({
    super.key,
    int pinnedRowCount = 0,
    int pinnedColumnCount = 0,
    int? columnCount,
    int? rowCount,
    required TableSpan Function(int index) columnBuilder,
    required TableSpan Function(int index) rowBuilder,
    required TableViewCell Function(
      BuildContext context,
      TableVicinity vicinity,
    )
    cellBuilder,
  });
}
