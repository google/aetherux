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

/// Complete WAI-ARIA, HTML5 `SemanticTag`, `table_cell`, `cite_url`,
/// `labels_node_id`, and `test_id` accessibility semantics for AetherUX Flutter
/// widgets, mirroring Android's `NodeAccessibility.kt` and iOS's
/// `NodeAccessibility.swift`.
library;

import 'dart:async';
import 'dart:ui' show LocaleStringAttribute, SemanticsRole, StringAttribute;

import 'package:flutter/rendering.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';

import '../ffi/upb_node.g.dart';
import '../ffi/upb_tree.dart';
import '../protocol/client_protocol.dart';
import '../security/route_trust.dart';
import '../state/state_write_gate.dart';
import 'node_style.dart';
import 'runtime_controller.dart';
import 'transitions.dart';

/// Child [SemanticsTag] attached to polite live regions (`aria-live="polite"`
/// and `<output>` implicit `status` role).
const SemanticsTag aetherLivePoliteSemanticsTag = SemanticsTag(
  'aether.live.polite',
);

/// Child [SemanticsTag] attached to assertive live regions
/// (`aria-live="assertive"`).
const SemanticsTag aetherLiveAssertiveSemanticsTag = SemanticsTag(
  'aether.live.assertive',
);

/// Child [SemanticsTag] attached to combobox / dropdown controls (`PICKER`,
/// `DATE_PICKER`, `<select>`, `role="combobox"`).
const SemanticsTag aetherComboBoxSemanticsTag = SemanticsTag(
  'aether.role.combobox',
);

/// Child [SemanticsTag] attached to progress / meter indicators whose accessible
/// value uses human prose (`a11y_value_text`) or indeterminate state.
const SemanticsTag aetherProgressBarSemanticsTag = SemanticsTag(
  'aether.role.progressbar',
);

/// Returns the canonical [SemanticsTag] recording an Aether landmark or widget
/// role (`aether.role.<role>`) when Flutter's debug role checks disallow
/// direct [SemanticsRole] assignment on arbitrary author DOM subtrees.
SemanticsTag aetherRoleSemanticsTag(String role) =>
    SemanticsTag('aether.role.$role');

/// Label of the custom accessibility action exposed for `UINode.cite_url`
/// (`<blockquote cite>`, `<q cite>`, `<del cite>`, `<ins cite>`), matching
/// Android `CITE_SOURCE_ACTION_LABEL` and iOS `citeSourceActionLabel`.
const String aetherCiteSourceActionLabel = 'Open source';

/// Metadata wrapper recording `UINode.a11y_activation_point_x/y` in the render
/// tree for assistive inspection and hit dispatch.
final class AccessibilityActivationPoint {
  /// Creates an activation point record in logical pixels (`dp`).
  const AccessibilityActivationPoint(this.offset);

  /// Logical-pixel offset relative to the node's top-left corner.
  final Offset offset;
}

/// Implicit accessibility role carried by an HTML5 [SemanticTag] when no
/// explicit `UINode.a11y_role` overrides it.
enum SemanticTagA11yRole {
  /// Generic or structural element with no implicit widget role.
  none,

  /// `<button>`.
  button,

  /// `<area>` / `<a>` with destination.
  link,

  /// `<img>`, `<picture>`, `<canvas>`.
  image,

  /// `<table>`.
  table,

  /// `<thead>`, `<tbody>`, `<tfoot>`.
  rowGroup,

  /// `<tr>`.
  row,

  /// `<th>`.
  headerCell,

  /// `<td>`.
  cell,

  /// `<menu>`, `<ul>`, `<ol>`, `<dl>`.
  list,

  /// `<li>`.
  listItem,

  /// `<fieldset>`, `<optgroup>`, `<map>`, `<iframe>`, `<embed>`, `<object>`,
  /// `<math>`, `<video>`, `<audio>`, `<figure>`, `<details>`, `<hgroup>`,
  /// `<address>`.
  group,

  /// `<dialog>`.
  dialog,

  /// `<progress>`, `<meter>`.
  progress,

  /// `<output>`.
  status,

  /// `<select>`.
  dropdown,

  /// `<mark>`.
  highlight,

  /// `<time>`.
  time,

  /// `<main>`.
  main,

  /// `<nav>`.
  navigation,

  /// `<aside>`.
  complementary,

  /// `<footer>`.
  contentInfo,

  /// `<section>`, `<article>`, `<header>`, `<search>`.
  region,

  /// `<form>`.
  form,
}

/// Exhaustively maps all 110 [SemanticTag] protocol cases to their
/// implicit [SemanticTagA11yRole].
SemanticTagA11yRole semanticTagA11yRole(SemanticTag tag) {
  switch (tag) {
    case SemanticTag.button:
    case SemanticTag.summary:
      return SemanticTagA11yRole.button;

    case SemanticTag.a:
    case SemanticTag.area:
      return SemanticTagA11yRole.link;

    case SemanticTag.img:
    case SemanticTag.picture:
    case SemanticTag.canvas:
      return SemanticTagA11yRole.image;

    case SemanticTag.table:
      return SemanticTagA11yRole.table;

    case SemanticTag.thead:
    case SemanticTag.tbody:
    case SemanticTag.tfoot:
      return SemanticTagA11yRole.rowGroup;

    case SemanticTag.tr:
      return SemanticTagA11yRole.row;

    case SemanticTag.th:
      return SemanticTagA11yRole.headerCell;

    case SemanticTag.td:
      return SemanticTagA11yRole.cell;

    case SemanticTag.menu:
    case SemanticTag.ul:
    case SemanticTag.ol:
    case SemanticTag.dl:
      return SemanticTagA11yRole.list;

    case SemanticTag.li:
      return SemanticTagA11yRole.listItem;

    case SemanticTag.fieldset:
    case SemanticTag.optgroup:
    case SemanticTag.map:
    case SemanticTag.iframe:
    case SemanticTag.embed:
    case SemanticTag.object:
    case SemanticTag.math:
    case SemanticTag.video:
    case SemanticTag.audio:
    case SemanticTag.figure:
    case SemanticTag.details:
    case SemanticTag.hgroup:
    case SemanticTag.address:
      return SemanticTagA11yRole.group;

    case SemanticTag.dialog:
      return SemanticTagA11yRole.dialog;

    case SemanticTag.progress:
    case SemanticTag.meter:
      return SemanticTagA11yRole.progress;

    case SemanticTag.output:
      return SemanticTagA11yRole.status;

    case SemanticTag.select:
      return SemanticTagA11yRole.dropdown;

    case SemanticTag.mark:
      return SemanticTagA11yRole.highlight;

    case SemanticTag.time:
      return SemanticTagA11yRole.time;

    case SemanticTag.main:
      return SemanticTagA11yRole.main;

    case SemanticTag.nav:
      return SemanticTagA11yRole.navigation;

    case SemanticTag.aside:
      return SemanticTagA11yRole.complementary;

    case SemanticTag.footer:
      return SemanticTagA11yRole.contentInfo;

    case SemanticTag.section:
    case SemanticTag.article:
    case SemanticTag.header:
    case SemanticTag.search:
      return SemanticTagA11yRole.region;

    case SemanticTag.form:
      return SemanticTagA11yRole.form;

    case SemanticTag.unspecified:
    case SemanticTag.div:
    case SemanticTag.legend:
    case SemanticTag.span:
    case SemanticTag.p:
    case SemanticTag.blockquote:
    case SemanticTag.pre:
    case SemanticTag.code:
    case SemanticTag.h1:
    case SemanticTag.h2:
    case SemanticTag.h3:
    case SemanticTag.h4:
    case SemanticTag.h5:
    case SemanticTag.h6:
    case SemanticTag.strong:
    case SemanticTag.b:
    case SemanticTag.em:
    case SemanticTag.i:
    case SemanticTag.u:
    case SemanticTag.s:
    case SemanticTag.del:
    case SemanticTag.ins:
    case SemanticTag.small:
    case SemanticTag.kbd:
    case SemanticTag.samp:
    case SemanticTag.varVariant:
    case SemanticTag.abbr:
    case SemanticTag.cite:
    case SemanticTag.dfn:
    case SemanticTag.data:
    case SemanticTag.sub:
    case SemanticTag.sup:
    case SemanticTag.q:
    case SemanticTag.wbr:
    case SemanticTag.bdi:
    case SemanticTag.bdo:
    case SemanticTag.ruby:
    case SemanticTag.rt:
    case SemanticTag.rp:
    case SemanticTag.br:
    case SemanticTag.hr:
    case SemanticTag.dt:
    case SemanticTag.dd:
    case SemanticTag.label:
    case SemanticTag.datalist:
    case SemanticTag.option:
    case SemanticTag.textarea:
    case SemanticTag.caption:
    case SemanticTag.colgroup:
    case SemanticTag.col:
    case SemanticTag.figcaption:
    case SemanticTag.source:
    case SemanticTag.template:
    case SemanticTag.slot:
    case SemanticTag.html:
    case SemanticTag.head:
    case SemanticTag.body:
    case SemanticTag.title:
    case SemanticTag.style:
    case SemanticTag.input:
    case SemanticTag.track:
    case SemanticTag.param:
      return SemanticTagA11yRole.none;
  }
}

/// Converts an `aria-current` token (`UINode.a11y_current`) to its spoken state
/// announcement, or `null` when unset / `"false"`. Mirrors Android & iOS.
String? ariaCurrentDescription(String token) {
  switch (token.trim().toLowerCase()) {
    case '':
    case 'false':
      return null;
    case 'page':
      return 'Current page';
    case 'step':
      return 'Current step';
    case 'location':
      return 'Current location';
    case 'date':
      return 'Current date';
    case 'time':
      return 'Current time';
    default:
      return 'Current';
  }
}

/// Converts a `TableHeaderScope` wire value (`UINode.table_cell.scope`) to its
/// spoken announcement, or `null` when unset. Mirrors Android & iOS.
String? tableHeaderScopeDescription(int scope) {
  switch (scope) {
    case 1:
      return 'Row header';
    case 2:
      return 'Column header';
    case 3:
      return 'Row group header';
    case 4:
      return 'Column group header';
    default:
      return null;
  }
}

/// Resolves the accessible text contributed by a node referenced by ID
/// (`a11y_labelled_by`, `a11y_controls`, `table_cell.header_ids`).
///
/// When [preferAbbreviation] is `true` (used for `table_cell.header_ids`), a
/// header cell's non-empty `table_cell.abbreviation` wins over its full text.
String? referencedNodeText(
  UpbTree tree,
  String rawId, {
  bool preferAbbreviation = false,
}) {
  final vp = tree.viewportPtr;
  if (vp == 0) {
    return null;
  }
  var clean = rawId.trim();
  if (clean.startsWith('#')) {
    clean = clean.substring(1);
  }
  if (clean.isEmpty) {
    return null;
  }
  final target = tree.findById(clean);
  if (!tree.isValid(target)) {
    return null;
  }
  if (preferAbbreviation) {
    final abbr = target.tableCellAbbreviation(vp).trim();
    if (abbr.isNotEmpty) {
      return abbr;
    }
  }
  final a11yLbl = target.a11yLabel(vp).trim();
  if (a11yLbl.isNotEmpty) {
    return a11yLbl;
  }
  final txt = target.textValue(vp).trim();
  if (txt.isNotEmpty) {
    return txt;
  }
  final coalesced = tree.coalescedText(target).trim();
  if (coalesced.isNotEmpty) {
    return coalesced;
  }
  final lbl = target.label(vp).trim();
  if (lbl.isNotEmpty) {
    return lbl;
  }
  final title = target.nodeTitle(vp).trim();
  return title.isNotEmpty ? title : null;
}

/// Validates and normalizes `UINode.cite_url` (`<blockquote cite>`, `<q cite>`,
/// `<del cite>`, `<ins cite>`), allowing only `http`/`https` URLs permitted by
/// the route's trust policy ([isDestinationAllowed]).
String? citeSourceTarget(
  String citeUrl, {
  required bool isTrusted,
  List<String> allowedDestinations = const <String>[],
}) {
  final url = citeUrl.trim();
  if (url.isEmpty) {
    return null;
  }
  final sep = url.indexOf('://');
  if (sep <= 0) {
    return null;
  }
  final scheme = url.substring(0, sep).toLowerCase();
  if (scheme != 'http' && scheme != 'https') {
    return null;
  }
  if (!isTrusted &&
      !isDestinationAllowed(
        target: url,
        isTrusted: false,
        allowedDestinations: allowedDestinations,
      )) {
    return null;
  }
  return url;
}

/// Parses a BCP-47 language tag (`UINode.language_tag`) into a Flutter
/// [Locale], or `null` when empty.
Locale? parseAetherBcp47Locale(String rawTag) {
  final cleaned = rawTag.trim();
  if (cleaned.isEmpty) {
    return null;
  }
  final parts = cleaned
      .split(RegExp(r'[-_]'))
      .where((p) => p.isNotEmpty)
      .toList();
  if (parts.isEmpty) {
    return null;
  }
  final languageCode = parts[0].toLowerCase();
  if (parts.length == 1) {
    return Locale(languageCode);
  }
  if (parts.length == 2) {
    final second = parts[1];
    if (second.length == 4) {
      final script =
          second[0].toUpperCase() + second.substring(1).toLowerCase();
      return Locale.fromSubtags(languageCode: languageCode, scriptCode: script);
    }
    return Locale(languageCode, second.toUpperCase());
  }
  final second = parts[1];
  if (second.length == 4) {
    final script = second[0].toUpperCase() + second.substring(1).toLowerCase();
    return Locale.fromSubtags(
      languageCode: languageCode,
      scriptCode: script,
      countryCode: parts[2].toUpperCase(),
    );
  }
  return Locale(languageCode, second.toUpperCase());
}

/// Computes `<table>` dimensions (`rows` and `columns`, honoring
/// `table_cell.column_span`).
({int rowCount, int columnCount}) tableCollectionDimensions(
  UpbTree tree,
  UpbNode table,
) {
  final vp = tree.viewportPtr;
  var rows = 0;
  var firstRow = UpbNode.none;
  final childCount = tree.childCount(table);
  for (var i = 0; i < childCount; i++) {
    final child = tree.childAt(table, i);
    final tag =
        SemanticTag.fromValue(child.semanticTag(vp)) ?? SemanticTag.unspecified;
    if (tag == SemanticTag.tr) {
      rows++;
      if (!firstRow.isValid) {
        firstRow = child;
      }
    } else if (tag == SemanticTag.thead ||
        tag == SemanticTag.tbody ||
        tag == SemanticTag.tfoot) {
      final groupCount = tree.childCount(child);
      for (var j = 0; j < groupCount; j++) {
        final groupChild = tree.childAt(child, j);
        final groupChildTag =
            SemanticTag.fromValue(groupChild.semanticTag(vp)) ??
            SemanticTag.unspecified;
        if (groupChildTag == SemanticTag.tr) {
          rows++;
          if (!firstRow.isValid) {
            firstRow = groupChild;
          }
        }
      }
    }
  }
  var columns = 0;
  if (firstRow.isValid) {
    final cellCount = tree.childCount(firstRow);
    for (var i = 0; i < cellCount; i++) {
      final cell = tree.childAt(firstRow, i);
      final span = cell.tableCellColumnSpan(vp);
      columns += span > 1 ? span : 1;
    }
  }
  return (rowCount: rows, columnCount: columns > 0 ? columns : 1);
}

bool _isSelfSemanticNodeType(NodeType nodeType) {
  switch (nodeType) {
    case NodeType.button:
    case NodeType.input:
    case NodeType.checkbox:
    case NodeType.radioButton:
    case NodeType.slider:
    case NodeType.switchVariant:
    case NodeType.picker:
    case NodeType.datePicker:
    case NodeType.segmentedControl:
      return true;
    default:
      return false;
  }
}

bool _subtreeHasIndependentA11yChild(UpbTree tree, UpbNode parent) {
  final vp = tree.viewportPtr;
  final count = tree.childCount(parent);
  for (var i = 0; i < count; i++) {
    final child = tree.childAt(parent, i);
    if (!tree.isValid(child)) {
      continue;
    }
    if (child.a11yHidden(vp) || (child.hasInert(vp) && child.inert(vp))) {
      continue;
    }
    final childType = NodeType.fromValue(child.type(vp)) ?? NodeType.box;
    final childSemTag =
        SemanticTag.fromValue(child.semanticTag(vp)) ?? SemanticTag.unspecified;
    final childTagRole = semanticTagA11yRole(childSemTag);
    if (_isSelfSemanticNodeType(childType) ||
        child.testId(vp).isNotEmpty ||
        child.a11yLabel(vp).isNotEmpty ||
        child.a11yLabelledBy(vp).isNotEmpty ||
        child.a11yRole(vp).isNotEmpty ||
        child.a11yLive(vp) != 0 ||
        child.a11yHeadingLevel(vp) > 0 ||
        childTagRole == SemanticTagA11yRole.row ||
        childTagRole == SemanticTagA11yRole.headerCell ||
        childTagRole == SemanticTagA11yRole.cell ||
        childTagRole == SemanticTagA11yRole.listItem ||
        (childType != NodeType.image && child.url(vp).isNotEmpty)) {
      return true;
    }
    if (_subtreeHasIndependentA11yChild(tree, child)) {
      return true;
    }
  }
  return false;
}

AttributedString _attributedWithLocale(String text, Locale locale) =>
    AttributedString(
      text,
      attributes: <StringAttribute>[
        LocaleStringAttribute(
          range: TextRange(start: 0, end: text.length),
          locale: locale,
        ),
      ],
    );

String _formatNumber(double v) {
  if (!v.isFinite) {
    return '';
  }
  final asInt = v.truncateToDouble();
  return v == asInt ? v.toInt().toString() : v.toString();
}

/// Activates or focuses the control referenced by `<label for="...">`
/// (`UINode.labels_node_id`).
void activateLabelledControl({
  required RuntimeController controller,
  required BuildContext context,
  required String rawTargetId,
}) {
  var targetId = rawTargetId.trim();
  if (targetId.startsWith('#')) {
    targetId = targetId.substring(1);
  }
  if (targetId.isEmpty || controller.isDisposed) {
    return;
  }
  final tree = controller.tree;
  final vp = tree.viewportPtr;
  if (vp == 0) {
    return;
  }
  controller.focusNodeFor(targetId).requestFocus();

  final target = tree.findById(targetId);
  if (!tree.isValid(target)) {
    return;
  }
  if (target.disabled(vp) ||
      (target.hasA11yDisabled(vp) && target.a11yDisabled(vp))) {
    return;
  }
  final targetType = NodeType.fromValue(target.type(vp)) ?? NodeType.box;
  final store = controller.stateStore;
  final isTrusted = store.isRouteTrusted;

  if (targetType == NodeType.checkbox ||
      targetType == NodeType.switchVariant ||
      targetType == NodeType.radioButton) {
    if (target.readOnly(vp)) {
      return;
    }
    final rawKey = target.inputStateKey(vp);
    final effKey = rawKey.isNotEmpty
        ? StateWriteGate.controlReadKey(key: rawKey, isTrusted: isTrusted)
        : '';
    final boundVal = effKey.isNotEmpty ? store.getString(effKey) : null;
    final textVal = target.textValue(vp);
    final radioTargetVal = textVal.isNotEmpty ? textVal : 'true';
    final isRadio = targetType == NodeType.radioButton;
    final curChecked = isRadio
        ? (boundVal != null
              ? boundVal == radioTargetVal
              : (target.hasChecked(vp) && target.checked(vp)))
        : (boundVal != null
              ? (boundVal == 'true' || boundVal == '1')
              : ((target.hasChecked(vp) && target.checked(vp)) ||
                    textVal == 'true' ||
                    textVal == '1'));
    final nextChecked = isRadio ? true : !curChecked;
    if (rawKey.isNotEmpty) {
      store.writeGated(
        key: rawKey,
        value: isRadio ? radioTargetVal : (nextChecked ? 'true' : 'false'),
        source: StateWriteSource.layoutCommand,
        isTrusted: isTrusted,
      );
    }
    final actions = _decodeMatchingNodeActions(tree, target, const <String>{
      'onChange',
      'onTap',
      'onClick',
    });
    for (final action in actions) {
      unawaited(
        controller.actionDispatcher.dispatchAction(
          action,
          nodeKey: targetId,
          context: context,
          userGesture: true,
          event: <String, Object?>{
            'value': isRadio ? radioTargetVal : nextChecked,
            'checked': nextChecked,
          },
        ),
      );
    }
  } else if (targetType == NodeType.button) {
    final actions = _decodeMatchingNodeActions(tree, target, const <String>{
      'onTap',
      'onClick',
      'onPress',
      'tap',
      'click',
      'press',
    });
    for (final action in actions) {
      unawaited(
        controller.actionDispatcher.dispatchAction(
          action,
          nodeKey: targetId,
          context: context,
          userGesture: true,
        ),
      );
    }
  }
}

List<ClientAction> _decodeMatchingNodeActions(
  UpbTree tree,
  UpbNode node,
  Set<String> triggers,
) {
  final out = <ClientAction>[];
  var idx = 0;
  while (true) {
    final bytes = tree.actionBytes(node, idx);
    if (bytes == null || bytes.isEmpty) {
      break;
    }
    final action = ClientAction.fromProtoBytes(bytes);
    if (action != null && triggers.contains(action.trigger)) {
      out.add(action);
    }
    idx++;
  }
  return out;
}

bool _isHiddenOrInertNode(int vp, UpbNode n) =>
    n.a11yHidden(vp) || (n.hasInert(vp) && n.inert(vp));

bool _hasNoIntermediateOuterSemantics(UpbTree tree, UpbNode n) {
  final vp = tree.viewportPtr;
  final flags = tree.renderFlags(n);
  return (flags & RenderFlags.hasOpacity) == 0 &&
      !nodeHasAnyAnimationOrTransition(vp, n) &&
      n.sharedElementTag(vp).isEmpty;
}

String _effectiveTableStructuralRole(int vp, UpbNode n) {
  final raw = n.a11yRole(vp).trim().toLowerCase();
  if (raw.isNotEmpty) {
    switch (raw) {
      case 'table':
      case 'grid':
        return 'table';
      case 'row':
        return 'row';
      case 'cell':
      case 'gridcell':
        return 'cell';
      case 'columnheader':
      case 'rowheader':
        return 'columnheader';
      default:
        return 'other';
    }
  }
  final tag =
      SemanticTag.fromValue(n.semanticTag(vp)) ?? SemanticTag.unspecified;
  switch (semanticTagA11yRole(tag)) {
    case SemanticTagA11yRole.table:
      return 'table';
    case SemanticTagA11yRole.rowGroup:
      return 'rowgroup';
    case SemanticTagA11yRole.row:
      return 'row';
    case SemanticTagA11yRole.headerCell:
      return 'columnheader';
    case SemanticTagA11yRole.cell:
      return 'cell';
    default:
      return '';
  }
}

bool _isTransparentRowGroupNode(UpbTree tree, UpbNode n) {
  final vp = tree.viewportPtr;
  if (_isHiddenOrInertNode(vp, n) ||
      _effectiveTableStructuralRole(vp, n) != 'rowgroup' ||
      !_hasNoIntermediateOuterSemantics(tree, n)) {
    return false;
  }
  final nodeType = NodeType.fromValue(n.type(vp)) ?? NodeType.box;
  return !_isSelfSemanticNodeType(nodeType) &&
      (tree.renderFlags(n) & RenderFlags.hasA11yProps) == 0 &&
      n.testId(vp).isEmpty &&
      n.languageTag(vp).isEmpty &&
      n.citeUrl(vp).isEmpty &&
      n.a11yLabel(vp).isEmpty &&
      n.a11yLabelledBy(vp).isEmpty &&
      n.a11yHint(vp).isEmpty &&
      n.a11yHeadingLevel(vp) == 0 &&
      n.a11yLive(vp) == 0 &&
      n.nodeTitle(vp).isEmpty;
}

bool _isStrictFlutterRow(UpbTree tree, UpbNode row) {
  final vp = tree.viewportPtr;
  if (_isHiddenOrInertNode(vp, row) ||
      _effectiveTableStructuralRole(vp, row) != 'row' ||
      !_hasNoIntermediateOuterSemantics(tree, row)) {
    return false;
  }
  final count = tree.childCount(row);
  var visibleCells = 0;
  for (var i = 0; i < count; i++) {
    final child = tree.childAt(row, i);
    if (!tree.isValid(child) || _isHiddenOrInertNode(vp, child)) {
      continue;
    }
    final role = _effectiveTableStructuralRole(vp, child);
    if ((role != 'cell' && role != 'columnheader') ||
        !_hasNoIntermediateOuterSemantics(tree, child)) {
      return false;
    }
    visibleCells++;
  }
  return visibleCells > 0;
}

bool _isStrictFlutterTable(UpbTree tree, UpbNode tbl) {
  final vp = tree.viewportPtr;
  if (_isHiddenOrInertNode(vp, tbl) ||
      _effectiveTableStructuralRole(vp, tbl) != 'table') {
    return false;
  }
  final count = tree.childCount(tbl);
  var visibleRows = 0;
  for (var i = 0; i < count; i++) {
    final child = tree.childAt(tbl, i);
    if (!tree.isValid(child) || _isHiddenOrInertNode(vp, child)) {
      continue;
    }
    if (_isStrictFlutterRow(tree, child)) {
      visibleRows++;
      continue;
    }
    if (_isTransparentRowGroupNode(tree, child)) {
      final gCount = tree.childCount(child);
      var groupRows = 0;
      for (var j = 0; j < gCount; j++) {
        final gChild = tree.childAt(child, j);
        if (!tree.isValid(gChild) || _isHiddenOrInertNode(vp, gChild)) {
          continue;
        }
        if (!_isStrictFlutterRow(tree, gChild)) {
          return false;
        }
        groupRows++;
      }
      if (groupRows == 0) {
        return false;
      }
      visibleRows += groupRows;
      continue;
    }
    return false;
  }
  return visibleRows > 0;
}

bool _hasStrictTableAncestor(UpbTree tree, UpbNode row) {
  var p = tree.parentOf(row);
  if (!tree.isValid(p)) {
    return false;
  }
  if (_isTransparentRowGroupNode(tree, p)) {
    p = tree.parentOf(p);
  }
  return tree.isValid(p) && _isStrictFlutterTable(tree, p);
}

bool _hasStrictRowParent(UpbTree tree, UpbNode cell) {
  final p = tree.parentOf(cell);
  return tree.isValid(p) &&
      _isStrictFlutterRow(tree, p) &&
      _hasStrictTableAncestor(tree, p);
}

bool _hasStrictListParent(UpbTree tree, UpbNode item) {
  final vp = tree.viewportPtr;
  if (!_hasNoIntermediateOuterSemantics(tree, item)) {
    return false;
  }
  final p = tree.parentOf(item);
  if (!tree.isValid(p) || _isHiddenOrInertNode(vp, p)) {
    return false;
  }
  final pRaw = p.a11yRole(vp).trim().toLowerCase();
  if (pRaw.isNotEmpty) {
    return pRaw == 'list';
  }
  final pTag =
      SemanticTag.fromValue(p.semanticTag(vp)) ?? SemanticTag.unspecified;
  return semanticTagA11yRole(pTag) == SemanticTagA11yRole.list;
}

void _dispatchFallbackAssistiveTap({
  required RuntimeController controller,
  required BuildContext context,
  required UpbTree tree,
  required UpbNode node,
  required NodeType nodeType,
  required String slotKey,
}) {
  final vp = tree.viewportPtr;
  if (vp == 0 || !tree.isValid(node) || controller.isDisposed) {
    return;
  }
  if (nodeType == NodeType.checkbox ||
      nodeType == NodeType.switchVariant ||
      nodeType == NodeType.radioButton) {
    if (node.readOnly(vp)) {
      return;
    }
    final store = controller.stateStore;
    final isTrusted = store.isRouteTrusted;
    final rawKey = node.inputStateKey(vp);
    final effKey = rawKey.isNotEmpty
        ? StateWriteGate.controlReadKey(key: rawKey, isTrusted: isTrusted)
        : '';
    final boundVal = effKey.isNotEmpty ? store.getString(effKey) : null;
    final textVal = node.textValue(vp);
    final radioTargetVal = textVal.isNotEmpty ? textVal : 'true';
    final rawRole = node.a11yRole(vp).trim().toLowerCase();
    final isRadio =
        nodeType == NodeType.radioButton ||
        rawRole == 'radio' ||
        rawRole == 'radiobutton';
    final curChecked = isRadio
        ? (boundVal != null
              ? boundVal == radioTargetVal
              : (node.hasChecked(vp) && node.checked(vp)))
        : (boundVal != null
              ? (boundVal == 'true' || boundVal == '1')
              : ((node.hasChecked(vp) && node.checked(vp)) ||
                    textVal == 'true' ||
                    textVal == '1'));
    final nextChecked = isRadio ? true : !curChecked;
    if (rawKey.isNotEmpty) {
      store.writeGated(
        key: rawKey,
        value: isRadio ? radioTargetVal : (nextChecked ? 'true' : 'false'),
        source: StateWriteSource.layoutCommand,
        isTrusted: isTrusted,
      );
    }
    final actions = _decodeMatchingNodeActions(tree, node, const <String>{
      'onChange',
      'onTap',
      'onClick',
    });
    for (final action in actions) {
      unawaited(
        controller.actionDispatcher.dispatchAction(
          action,
          nodeKey: slotKey,
          context: context,
          userGesture: true,
          event: <String, Object?>{
            'value': isRadio ? radioTargetVal : nextChecked,
            'checked': nextChecked,
          },
        ),
      );
    }
    return;
  }

  final actions = _decodeMatchingNodeActions(tree, node, const <String>{
    'onTap',
    'onClick',
    'onPress',
    'tap',
    'click',
    'press',
  });
  if (actions.isNotEmpty) {
    for (final action in actions) {
      unawaited(
        controller.actionDispatcher.dispatchAction(
          action,
          nodeKey: slotKey,
          context: context,
          userGesture: true,
        ),
      );
    }
    return;
  }

  final linkUrl = nodeType != NodeType.image ? node.url(vp).trim() : '';
  if (linkUrl.isNotEmpty) {
    unawaited(
      controller.actionDispatcher.dispatchCommand(
        ClientCommand(
          commandType: 2,
          payloadTag: 3,
          payload: NavigateCommandPayload(screenId: linkUrl),
          once: false,
        ),
        context: context,
      ),
    );
  }
}

void _stepAssistiveSlider({
  required RuntimeController controller,
  required BuildContext context,
  required UpbTree tree,
  required UpbNode node,
  required String slotKey,
  required double nextValue,
}) {
  final vp = tree.viewportPtr;
  if (vp == 0 || !tree.isValid(node) || controller.isDisposed) {
    return;
  }
  final store = controller.stateStore;
  final isTrusted = store.isRouteTrusted;
  final rawKey = node.inputStateKey(vp);
  if (rawKey.isNotEmpty) {
    store.writeGated(
      key: rawKey,
      value: _formatNumber(nextValue),
      source: StateWriteSource.layoutCommand,
      isTrusted: isTrusted,
    );
  }
  // Discrete assistive steps emit `onInput` before `onChange`
  // (STATE_SEMANTICS.md §10).
  for (final trigger in const <String>['onInput', 'onChange']) {
    final actions = _decodeMatchingNodeActions(tree, node, <String>{trigger});
    for (final action in actions) {
      unawaited(
        controller.actionDispatcher.dispatchAction(
          action,
          nodeKey: slotKey,
          context: context,
          userGesture: true,
          event: <String, Object?>{'value': nextValue},
        ),
      );
    }
  }
}

final class _NodeSemantics extends Semantics {
  _NodeSemantics({
    super.container,
    super.explicitChildNodes,
    super.excludeSemantics,
    super.identifier,
    super.label,
    super.attributedLabel,
    super.value,
    super.attributedValue,
    super.increasedValue,
    super.decreasedValue,
    super.hint,
    super.button,
    super.link,
    super.linkUrl,
    super.image,
    super.header,
    super.headingLevel,
    super.slider,
    super.checked,
    super.toggled,
    super.inMutuallyExclusiveGroup,
    super.selected,
    super.enabled,
    super.readOnly,
    super.isRequired,
    super.expanded,
    super.liveRegion,
    super.scopesRoute,
    super.namesRoute,
    super.role,
    super.controlsNodes,
    super.validationResult,
    super.localeForSubtree,
    super.minValue,
    super.maxValue,
    super.onTap,
    super.onIncrease,
    super.onDecrease,
    super.customSemanticsActions,
    super.child,
  });

  @override
  RenderSemanticsAnnotations createRenderObject(BuildContext context) {
    return _RenderNodeSemanticsAnnotations(
      container: container,
      explicitChildNodes: explicitChildNodes,
      excludeSemantics: excludeSemantics,
      blockUserActions: blockUserActions,
      properties: properties,
      localeForSubtree: localeForSubtree,
      textDirection:
          properties.textDirection ?? Directionality.maybeOf(context),
    );
  }
}

final class _RenderNodeSemanticsAnnotations extends RenderSemanticsAnnotations {
  _RenderNodeSemanticsAnnotations({
    required super.properties,
    super.container,
    super.explicitChildNodes,
    super.excludeSemantics,
    super.blockUserActions,
    super.localeForSubtree,
    super.textDirection,
  });

  @override
  Rect get semanticBounds => Rect.fromLTWH(
    0.0,
    0.0,
    size.width > 0.0 ? size.width : 1.0,
    size.height > 0.0 ? size.height : 1.0,
  );
}

/// Wraps [child] with the complete WAI-ARIA, HTML5 `SemanticTag`, `table_cell`,
/// `cite_url`, `labels_node_id`, `language_tag`, and `test_id` semantics for
/// [node].
Widget wrapWithNodeAccessibility({
  required BuildContext context,
  required RuntimeController controller,
  required UpbTree tree,
  required UpbNode node,
  required UpbNode styleNode,
  required NodeType nodeType,
  required int renderFlags,
  required bool isDark,
  required bool isHighContrast,
  required String slotKey,
  required Widget child,
  VoidCallback? onAssistiveTap,
  void Function(List<ClientAction> actions)? onFireInlineRunActions,
}) {
  final vp = tree.viewportPtr;
  if (vp == 0 || !tree.isValid(node)) {
    return child;
  }

  if (node.a11yHidden(vp) || (node.hasInert(vp) && node.inert(vp))) {
    return ExcludeSemantics(child: child);
  }

  var wrapped = child;

  // `<label for="...">` (`labels_node_id`) tap-to-focus/activate target control.
  final rawLabelsNodeId = node.labelsNodeId(vp).trim();
  if (rawLabelsNodeId.isNotEmpty) {
    wrapped = GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: () => activateLabelledControl(
        controller: controller,
        context: context,
        rawTargetId: rawLabelsNodeId,
      ),
      child: wrapped,
    );
  }

  // `a11y_activation_point_x` / `a11y_activation_point_y`.
  final hasActX = node.hasA11yActivationPointX(vp);
  final hasActY = node.hasA11yActivationPointY(vp);
  if (hasActX || hasActY) {
    wrapped = MetaData(
      metaData: AccessibilityActivationPoint(
        Offset(
          hasActX ? node.a11yActivationPointX(vp) : 0.0,
          hasActY ? node.a11yActivationPointY(vp) : 0.0,
        ),
      ),
      child: wrapped,
    );
  }

  final testId = node.testId(vp);
  final rawLang = node.languageTag(vp);
  final locale = parseAetherBcp47Locale(rawLang);
  final rawSemanticTag =
      SemanticTag.fromValue(node.semanticTag(vp)) ?? SemanticTag.unspecified;
  final tagRole = semanticTagA11yRole(rawSemanticTag);
  final rawRole = node.a11yRole(vp).trim().toLowerCase();
  final hasExplicitRole = rawRole.isNotEmpty;
  final effectiveTagRole = hasExplicitRole ? SemanticTagA11yRole.none : tagRole;

  final isSelfSemantic = _isSelfSemanticNodeType(nodeType);
  final tableScope = node.tableCellScope(vp);
  final tableHeaderCount = node.tableCellHeaderIdsCount(vp);
  final tableColSpan = node.tableCellColumnSpan(vp);
  final tableRowSpan = node.tableCellRowSpan(vp);
  final hasTableCell =
      tableScope != 0 ||
      tableHeaderCount > 0 ||
      tableColSpan > 1 ||
      tableRowSpan > 1;
  final rawCiteUrl = node.citeUrl(vp);
  final isLinkNode =
      rawRole == 'link' ||
      (!hasExplicitRole &&
          effectiveTagRole == SemanticTagA11yRole.link &&
          nodeType != NodeType.image &&
          node.url(vp).isNotEmpty);

  // Collect inline link / action runs for paragraphs (`multi_link_runs`).
  var inlineRuns = const <({String label, List<ClientAction> actions})>[];
  ResolvedTypography? resolvedTextTypo;
  if (nodeType == NodeType.text && !isLinkNode) {
    final typoHi = tree.typoHi(node);
    final hasSpansOrCoalesced = (typoHi & (1 << 61)) != 0;
    final hasIndRuns = node.truncationIndicatorStyledRunsCount(vp) > 0;
    if (hasSpansOrCoalesced || hasIndRuns) {
      final mqSize = MediaQuery.maybeSizeOf(context);
      resolvedTextTypo = ResolvedTypography.resolve(
        tree: tree,
        node: node,
        styleNode: styleNode,
        isDark: isDark,
        isHighContrast: isHighContrast,
        viewportWidth: mqSize?.width ?? 390.0,
        viewportHeight: mqSize?.height ?? 844.0,
      );
      inlineRuns = resolvedTextTypo.collectInteractiveInlineRuns(tree, node);
    }
  }

  final hasA11yFlag = (renderFlags & RenderFlags.hasA11yProps) != 0;
  final needsSemantics =
      hasA11yFlag ||
      isSelfSemantic ||
      testId.isNotEmpty ||
      locale != null ||
      (effectiveTagRole != SemanticTagA11yRole.none &&
          effectiveTagRole != SemanticTagA11yRole.rowGroup) ||
      hasTableCell ||
      rawCiteUrl.isNotEmpty ||
      inlineRuns.isNotEmpty ||
      nodeType == NodeType.image ||
      nodeType == NodeType.progress ||
      node.a11yLabel(vp).isNotEmpty ||
      node.a11yLabelledBy(vp).isNotEmpty ||
      node.a11yHint(vp).isNotEmpty ||
      node.a11yHeadingLevel(vp) > 0 ||
      node.a11yLive(vp) != 0 ||
      node.nodeTitle(vp).isNotEmpty;

  if (!needsSemantics) {
    return wrapped;
  }

  // Accessible name computation (WAI-ARIA precedence: `aria-labelledby` ->
  // `aria-label` -> `title`).
  final rawLabelledBy = node.a11yLabelledBy(vp);
  String? labelledByText;
  if (rawLabelledBy.isNotEmpty) {
    final resolved = rawLabelledBy
        .split(RegExp(r'[\s]+'))
        .map((id) => referencedNodeText(tree, id))
        .whereType<String>()
        .where((s) => s.isNotEmpty)
        .join(' ');
    if (resolved.isNotEmpty) {
      labelledByText = resolved;
    }
  }
  final typedLabel = node.a11yLabel(vp).trim();
  final nodeTitle = node.nodeTitle(vp).trim();
  final explicitName =
      labelledByText ??
      (typedLabel.isNotEmpty
          ? typedLabel
          : (nodeTitle.isNotEmpty ? nodeTitle : null));

  // Accessible description (`a11y_hint` / `node_title` fallback matching Web &
  // Android `NodeAccessibility.kt`).
  final rawHint = node.a11yHint(vp).trim();
  final String? baseHint;
  if (nodeTitle.isEmpty) {
    baseHint = rawHint.isNotEmpty ? rawHint : null;
  } else if (typedLabel.isNotEmpty || labelledByText != null) {
    baseHint = nodeTitle;
  } else {
    baseHint = null;
  }

  // State parts (`Expanded`/`Collapsed`, `a11y_current`, `a11y_value_text`,
  // `<mark>`, `<time datetime>`, `<th scope>`, `a11y_busy`, `a11y_value_now`).
  final stateParts = <String>[];
  bool? expandedProp;
  if (node.hasA11yExpanded(vp)) {
    final exp = node.a11yExpanded(vp);
    expandedProp = exp;
    stateParts.add(exp ? 'Expanded' : 'Collapsed');
  }
  final currentDesc = ariaCurrentDescription(node.a11yCurrent(vp));
  if (currentDesc != null) {
    stateParts.add(currentDesc);
  }
  final valueText = node.a11yValueText(vp).trim();
  if (valueText.isNotEmpty) {
    stateParts.add(valueText);
  } else if (node.hasA11yValueNow(vp)) {
    final formattedNow = _formatNumber(node.a11yValueNow(vp));
    if (formattedNow.isNotEmpty) {
      stateParts.add(formattedNow);
    }
  }
  if (node.hasA11yBusy(vp) && node.a11yBusy(vp)) {
    stateParts.add('Busy');
  }
  if (!hasExplicitRole) {
    switch (effectiveTagRole) {
      case SemanticTagA11yRole.highlight:
        stateParts.add('Highlighted');
      case SemanticTagA11yRole.time:
        final dt = node.dateTime(vp).trim();
        if (dt.isNotEmpty && dt != node.textValue(vp).trim()) {
          stateParts.add(dt);
        }
      case SemanticTagA11yRole.headerCell:
        if (hasTableCell) {
          final scopeDesc = tableHeaderScopeDescription(
            node.tableCellScope(vp),
          );
          if (scopeDesc != null) {
            stateParts.add(scopeDesc);
          }
        }
      default:
        break;
    }
  } else if (hasTableCell) {
    final scopeDesc = tableHeaderScopeDescription(node.tableCellScope(vp));
    if (scopeDesc != null) {
      stateParts.add(scopeDesc);
    }
  }

  // Hint parts (`a11y_controls`, `table_cell.header_ids`, span info).
  final hintParts = <String>[];
  if (baseHint != null) {
    hintParts.add(baseHint);
  }
  final rawControls = node.a11yControls(vp).trim();
  Set<String>? controlsNodeIds;
  if (rawControls.isNotEmpty) {
    final ids = rawControls
        .split(RegExp(r'[\s]+'))
        .map((s) => s.startsWith('#') ? s.substring(1) : s)
        .where((s) => s.isNotEmpty)
        .toList();
    if (ids.isNotEmpty) {
      controlsNodeIds = ids.toSet();
      final names = ids
          .map((id) => referencedNodeText(tree, id))
          .whereType<String>()
          .where((s) => s.isNotEmpty)
          .join(', ');
      if (names.isNotEmpty) {
        hintParts.add('Controls $names');
      }
    }
  }
  if (hasTableCell) {
    final headerCount = node.tableCellHeaderIdsCount(vp);
    if (headerCount > 0) {
      final headers = <String>[];
      for (var i = 0; i < headerCount; i++) {
        final hText = referencedNodeText(
          tree,
          node.tableCellHeaderIds(vp, i),
          preferAbbreviation: true,
        );
        if (hText != null && hText.isNotEmpty) {
          headers.add(hText);
        }
      }
      if (headers.isNotEmpty) {
        hintParts.add(headers.join(', '));
      }
    }
    final colSpan = node.tableCellColumnSpan(vp);
    final rowSpan = node.tableCellRowSpan(vp);
    if (colSpan > 1) {
      hintParts.add('Spans $colSpan columns');
    }
    if (rowSpan > 1) {
      hintParts.add('Spans $rowSpan rows');
    }
  }
  if (!hasExplicitRole && effectiveTagRole == SemanticTagA11yRole.table) {
    final dims = tableCollectionDimensions(tree, node);
    if (dims.rowCount > 0) {
      hintParts.add('${dims.rowCount} rows, ${dims.columnCount} columns');
    }
  }

  var mergedStateText = <String>[
    ...stateParts,
    ...hintParts,
  ].where((s) => s.isNotEmpty).join(', ');

  // Role & trait flags.
  bool? isButton;
  bool? isLink;
  Uri? linkUri;
  bool? isImage;
  bool? isHeader;
  bool? isSlider;
  bool? isChecked;
  bool? isToggled;
  bool? inMutuallyExclusiveGroup;
  bool? isSelected;
  bool? isEnabled;
  bool? isReadOnly;
  bool? isRequired;
  bool? scopesRoute;
  bool? namesRoute;
  bool? liveRegion;
  SemanticsTag? liveTag;
  SemanticsTag? roleTag;
  SemanticsRole? semanticsRole;
  var wantsProgressSemantics = false;

  final headingLevelRaw = node.a11yHeadingLevel(vp);
  final validHeadingLevel = (headingLevelRaw >= 1 && headingLevelRaw <= 6)
      ? headingLevelRaw
      : null;
  if (validHeadingLevel != null) {
    isHeader = true;
  }

  // Node-type intrinsic control semantics (for non-Input controls).
  final effectiveDisabled =
      node.disabled(vp) || (node.hasA11yDisabled(vp) && node.a11yDisabled(vp));

  if (nodeType == NodeType.button) {
    isButton = true;
    isEnabled = !effectiveDisabled;
  } else if (nodeType == NodeType.checkbox ||
      nodeType == NodeType.switchVariant ||
      nodeType == NodeType.radioButton) {
    final store = controller.stateStore;
    final isTrusted = store.isRouteTrusted;
    final rawKey = node.inputStateKey(vp);
    final effKey = rawKey.isNotEmpty
        ? StateWriteGate.controlReadKey(key: rawKey, isTrusted: isTrusted)
        : '';
    final boundVal = effKey.isNotEmpty ? store.getString(effKey) : null;
    final textVal = node.textValue(vp);
    final radioTargetVal = textVal.isNotEmpty ? textVal : 'true';
    final isSwitch = nodeType == NodeType.switchVariant || rawRole == 'switch';
    final isRadio =
        nodeType == NodeType.radioButton ||
        rawRole == 'radio' ||
        rawRole == 'radiobutton';
    final resolvedChecked = node.hasA11yChecked(vp)
        ? node.a11yChecked(vp)
        : (isRadio
              ? (boundVal != null
                    ? boundVal == radioTargetVal
                    : (node.hasChecked(vp) && node.checked(vp)))
              : (boundVal != null
                    ? (boundVal == 'true' || boundVal == '1')
                    : ((node.hasChecked(vp) && node.checked(vp)) ||
                          textVal == 'true' ||
                          textVal == '1')));
    isEnabled = !(effectiveDisabled || node.readOnly(vp));
    if (isSwitch) {
      isToggled = resolvedChecked;
    } else if (isRadio) {
      isChecked = resolvedChecked;
      inMutuallyExclusiveGroup = true;
    } else {
      isChecked = resolvedChecked;
    }
  } else if (nodeType == NodeType.slider) {
    isSlider = true;
    isEnabled = !(effectiveDisabled || node.readOnly(vp));
  } else if (nodeType == NodeType.picker || nodeType == NodeType.datePicker) {
    roleTag = aetherComboBoxSemanticsTag;
    isEnabled = !(effectiveDisabled || node.readOnly(vp));
  } else if (nodeType == NodeType.image) {
    isImage = true;
  } else if (nodeType == NodeType.progress) {
    wantsProgressSemantics = true;
  }

  // Explicit `a11y_role` overrides or augments role semantics.
  if (hasExplicitRole) {
    switch (rawRole) {
      case 'button':
        isButton = true;
      case 'link':
        isLink = true;
      case 'image':
      case 'img':
        isImage = true;
      case 'heading':
      case 'header':
        isHeader = true;
      case 'checkbox':
        if (isToggled == null) {
          isChecked ??= node.hasA11yChecked(vp)
              ? node.a11yChecked(vp)
              : (node.hasChecked(vp) && node.checked(vp));
        }
      case 'switch':
        isChecked = null;
        inMutuallyExclusiveGroup = null;
        isToggled ??= node.hasA11yChecked(vp)
            ? node.a11yChecked(vp)
            : (node.hasChecked(vp) && node.checked(vp));
      case 'radio':
      case 'radiobutton':
        if (isToggled == null) {
          isChecked ??= node.hasA11yChecked(vp)
              ? node.a11yChecked(vp)
              : (node.hasChecked(vp) && node.checked(vp));
          inMutuallyExclusiveGroup = true;
        }
      case 'slider':
        isSlider = true;
      case 'tab':
        semanticsRole = SemanticsRole.tab;
      case 'tablist':
        roleTag = aetherRoleSemanticsTag('tablist');
      case 'tabpanel':
        semanticsRole = SemanticsRole.tabPanel;
      case 'combobox':
      case 'dropdownlist':
        roleTag = aetherComboBoxSemanticsTag;
      case 'listbox':
        roleTag = aetherRoleSemanticsTag('listbox');
      case 'option':
        roleTag = aetherRoleSemanticsTag('option');
      case 'list':
        semanticsRole = SemanticsRole.list;
      case 'listitem':
        if (_hasStrictListParent(tree, node)) {
          semanticsRole = SemanticsRole.listItem;
        } else {
          roleTag = aetherRoleSemanticsTag('listitem');
        }
      case 'table':
      case 'grid':
        if (_isStrictFlutterTable(tree, node)) {
          semanticsRole = SemanticsRole.table;
        } else {
          roleTag = aetherRoleSemanticsTag('table');
        }
      case 'row':
        if (_isStrictFlutterRow(tree, node) &&
            _hasStrictTableAncestor(tree, node)) {
          semanticsRole = SemanticsRole.row;
        } else {
          roleTag = aetherRoleSemanticsTag('row');
        }
      case 'cell':
      case 'gridcell':
        if (_hasStrictRowParent(tree, node)) {
          semanticsRole = SemanticsRole.cell;
        } else {
          roleTag = aetherRoleSemanticsTag('cell');
        }
      case 'columnheader':
      case 'rowheader':
        if (_hasStrictRowParent(tree, node)) {
          semanticsRole = SemanticsRole.columnHeader;
        } else {
          roleTag = aetherRoleSemanticsTag('columnheader');
        }
        isHeader = true;
      case 'dialog':
        semanticsRole = SemanticsRole.dialog;
      case 'alertdialog':
        semanticsRole = SemanticsRole.alertDialog;
      case 'alert':
        semanticsRole = SemanticsRole.alert;
        liveTag = aetherLiveAssertiveSemanticsTag;
      case 'status':
        semanticsRole = SemanticsRole.status;
        liveTag = aetherLivePoliteSemanticsTag;
      case 'progressbar':
      case 'meter':
        wantsProgressSemantics = true;
      case 'menu':
      case 'menubar':
      case 'menuitem':
      case 'menuitemcheckbox':
      case 'menuitemradio':
      case 'radiogroup':
      case 'tooltip':
      case 'main':
      case 'navigation':
      case 'complementary':
      case 'contentinfo':
      case 'region':
      case 'banner':
      case 'search':
        roleTag = aetherRoleSemanticsTag(rawRole);
      case 'form':
        semanticsRole = SemanticsRole.form;
      default:
        break;
    }
  } else {
    switch (effectiveTagRole) {
      case SemanticTagA11yRole.button:
        isButton = true;
      case SemanticTagA11yRole.link:
        if (nodeType != NodeType.image && node.url(vp).isNotEmpty) {
          isLink = true;
        }
      case SemanticTagA11yRole.image:
        isImage = true;
      case SemanticTagA11yRole.table:
        if (_isStrictFlutterTable(tree, node)) {
          semanticsRole ??= SemanticsRole.table;
        } else {
          roleTag ??= aetherRoleSemanticsTag('table');
        }
      case SemanticTagA11yRole.row:
        if (_isStrictFlutterRow(tree, node) &&
            _hasStrictTableAncestor(tree, node)) {
          semanticsRole ??= SemanticsRole.row;
        } else {
          roleTag ??= aetherRoleSemanticsTag('row');
        }
      case SemanticTagA11yRole.headerCell:
        if (_hasStrictRowParent(tree, node)) {
          semanticsRole ??= SemanticsRole.columnHeader;
        } else {
          roleTag ??= aetherRoleSemanticsTag('columnheader');
        }
        isHeader = true;
      case SemanticTagA11yRole.cell:
        if (_hasStrictRowParent(tree, node)) {
          semanticsRole ??= SemanticsRole.cell;
        } else {
          roleTag ??= aetherRoleSemanticsTag('cell');
        }
      case SemanticTagA11yRole.list:
        semanticsRole ??= SemanticsRole.list;
      case SemanticTagA11yRole.listItem:
        if (_hasStrictListParent(tree, node)) {
          semanticsRole ??= SemanticsRole.listItem;
        } else {
          roleTag ??= aetherRoleSemanticsTag('listitem');
        }
      case SemanticTagA11yRole.dialog:
        semanticsRole ??= SemanticsRole.dialog;
      case SemanticTagA11yRole.progress:
        wantsProgressSemantics = true;
      case SemanticTagA11yRole.status:
        semanticsRole ??= SemanticsRole.status;
        if (node.a11yLive(vp) == 0) {
          liveTag = aetherLivePoliteSemanticsTag;
        }
      case SemanticTagA11yRole.dropdown:
        roleTag ??= aetherComboBoxSemanticsTag;
      case SemanticTagA11yRole.main:
        roleTag ??= aetherRoleSemanticsTag('main');
      case SemanticTagA11yRole.navigation:
        roleTag ??= aetherRoleSemanticsTag('navigation');
      case SemanticTagA11yRole.complementary:
        roleTag ??= aetherRoleSemanticsTag('complementary');
      case SemanticTagA11yRole.contentInfo:
        roleTag ??= aetherRoleSemanticsTag('contentinfo');
      case SemanticTagA11yRole.region:
        roleTag ??= aetherRoleSemanticsTag('region');
      case SemanticTagA11yRole.form:
        semanticsRole ??= SemanticsRole.form;
      case SemanticTagA11yRole.rowGroup:
      case SemanticTagA11yRole.group:
      case SemanticTagA11yRole.highlight:
      case SemanticTagA11yRole.time:
      case SemanticTagA11yRole.none:
        break;
    }
  }

  // Explicit state overrides (`a11y_checked`, `a11y_selected`, `is_selected`,
  // `a11y_disabled`, `a11y_readonly`, `a11y_required`, `a11y_pressed`,
  // `a11y_modal`, `a11y_live`).
  if (nodeType != NodeType.input) {
    if (node.hasA11yChecked(vp)) {
      if (isToggled != null) {
        isToggled = node.a11yChecked(vp);
      } else {
        isChecked = node.a11yChecked(vp);
      }
    }
    if (node.hasA11yPressed(vp)) {
      if (isChecked == null) {
        isToggled = node.a11yPressed(vp);
      }
    }
    if (node.hasA11ySelected(vp)) {
      isSelected = node.a11ySelected(vp);
    } else if (node.hasIsSelected(vp)) {
      isSelected = node.isSelected(vp);
    }
    if (node.hasA11yDisabled(vp)) {
      isEnabled = !node.a11yDisabled(vp);
    } else if (node.disabled(vp)) {
      isEnabled = false;
    }
    if (node.hasA11yReadonly(vp)) {
      isReadOnly = node.a11yReadonly(vp);
    }
  } else {
    if (effectiveDisabled) {
      isEnabled = false;
    }
    if (node.hasA11yReadonly(vp)) {
      isReadOnly = node.a11yReadonly(vp);
    } else if (node.readOnly(vp)) {
      isReadOnly = true;
    }
  }

  if (node.hasA11yRequired(vp)) {
    isRequired = node.a11yRequired(vp);
  }
  final validationResult = node.hasA11yInvalid(vp)
      ? (node.a11yInvalid(vp)
            ? SemanticsValidationResult.invalid
            : SemanticsValidationResult.valid)
      : SemanticsValidationResult.none;

  final a11yLive = node.a11yLive(vp);
  if (a11yLive == 1) {
    liveRegion = true;
    liveTag = aetherLivePoliteSemanticsTag;
  } else if (a11yLive == 2) {
    liveRegion = true;
    liveTag = aetherLiveAssertiveSemanticsTag;
  }
  // Flutter `_noLiveRegion` forbids setting `liveRegion: true` when `role` is
  // `alert` or `status` (those roles imply live announcement on their own).
  if (semanticsRole == SemanticsRole.alert ||
      semanticsRole == SemanticsRole.status) {
    liveRegion = null;
  }

  var minValStr = node.hasA11yValueMin(vp)
      ? _formatNumber(node.a11yValueMin(vp))
      : null;
  var maxValStr = node.hasA11yValueMax(vp)
      ? _formatNumber(node.a11yValueMax(vp))
      : null;

  if (wantsProgressSemantics) {
    final hasNonNumericState =
        valueText.isNotEmpty ||
        expandedProp != null ||
        currentDesc != null ||
        (node.hasA11yBusy(vp) && node.a11yBusy(vp)) ||
        hintParts.isNotEmpty;
    final isMeter = rawSemanticTag == SemanticTag.meter || rawRole == 'meter';
    final hasNumericNow =
        node.hasA11yValueNow(vp) || node.hasProgressValue(vp) || isMeter;
    if (hasNonNumericState) {
      roleTag = aetherProgressBarSemanticsTag;
    } else if (hasNumericNow) {
      final minNum = node.hasA11yValueMin(vp)
          ? node.a11yValueMin(vp)
          : (node.hasMinValueNumber(vp) ? node.minValueNumber(vp) : 0.0);
      final defaultMax =
          (node.hasProgressValue(vp) &&
              !node.hasMaxValueNumber(vp) &&
              !node.hasA11yValueMax(vp))
          ? 1.0
          : 100.0;
      final rawMax = node.hasA11yValueMax(vp)
          ? node.a11yValueMax(vp)
          : (node.hasMaxValueNumber(vp) ? node.maxValueNumber(vp) : defaultMax);
      final maxNum = (rawMax.isFinite && rawMax > minNum)
          ? rawMax
          : (minNum + 1.0);
      final rawNow = node.hasA11yValueNow(vp)
          ? node.a11yValueNow(vp)
          : (node.hasProgressValue(vp)
                ? node.progressValue(vp)
                : (double.tryParse(tree.renderedText(node).trim()) ?? minNum));
      final clampedNow = (rawNow.isFinite ? rawNow : minNum).clamp(
        minNum,
        maxNum,
      );
      semanticsRole = SemanticsRole.progressBar;
      mergedStateText = _formatNumber(clampedNow);
      minValStr = _formatNumber(minNum);
      maxValStr = _formatNumber(maxNum);
    } else {
      semanticsRole = SemanticsRole.loadingSpinner;
      roleTag = aetherProgressBarSemanticsTag;
    }
  }

  var effectiveOnTap = (!effectiveDisabled && onAssistiveTap != null)
      ? onAssistiveTap
      : null;
  VoidCallback? effectiveOnIncrease;
  VoidCallback? effectiveOnDecrease;
  String? increasedValStr;
  String? decreasedValStr;

  if (semanticsRole == SemanticsRole.tab) {
    isSelected ??= false;
  }
  final needsAssistiveTapHandler =
      semanticsRole == SemanticsRole.tab ||
      isButton == true ||
      isLink == true ||
      nodeType == NodeType.checkbox ||
      nodeType == NodeType.switchVariant ||
      nodeType == NodeType.radioButton;
  if (needsAssistiveTapHandler && !effectiveDisabled) {
    final isReadOnlyToggle =
        (nodeType == NodeType.checkbox ||
            nodeType == NodeType.switchVariant ||
            nodeType == NodeType.radioButton) &&
        node.readOnly(vp);
    if (!isReadOnlyToggle) {
      effectiveOnTap ??= () => _dispatchFallbackAssistiveTap(
        controller: controller,
        context: context,
        tree: tree,
        node: node,
        nodeType: nodeType,
        slotKey: slotKey,
      );
    }
  }

  if (nodeType == NodeType.slider && !effectiveDisabled && !node.readOnly(vp)) {
    final store = controller.stateStore;
    final rawKey = node.inputStateKey(vp);
    final effKey = rawKey.isNotEmpty
        ? StateWriteGate.controlReadKey(
            key: rawKey,
            isTrusted: store.isRouteTrusted,
          )
        : '';
    final boundVal = effKey.isNotEmpty ? store.getString(effKey) : null;
    final min = node.hasMinValueNumber(vp) ? node.minValueNumber(vp) : 0.0;
    final rawMax = node.hasMaxValueNumber(vp) ? node.maxValueNumber(vp) : 100.0;
    final max = rawMax > min ? rawMax : min + 1.0;
    final step = (node.hasValueStep(vp) && node.valueStep(vp) > 0)
        ? node.valueStep(vp)
        : (max - min) / 10.0;
    final cur = (double.tryParse(boundVal ?? node.textValue(vp)) ?? min).clamp(
      min,
      max,
    );
    if (cur < max) {
      final inc = (cur + step).clamp(min, max);
      if (mergedStateText.isNotEmpty) {
        increasedValStr = _formatNumber(inc);
      }
      effectiveOnIncrease = () => _stepAssistiveSlider(
        controller: controller,
        context: context,
        tree: tree,
        node: node,
        slotKey: slotKey,
        nextValue: inc,
      );
    }
    if (cur > min) {
      final dec = (cur - step).clamp(min, max);
      if (mergedStateText.isNotEmpty) {
        decreasedValStr = _formatNumber(dec);
      }
      effectiveOnDecrease = () => _stepAssistiveSlider(
        controller: controller,
        context: context,
        tree: tree,
        node: node,
        slotKey: slotKey,
        nextValue: dec,
      );
    }
  }

  if (isLink == true) {
    final rawUrl = node.url(vp).trim();
    if (rawUrl.isNotEmpty) {
      linkUri = Uri.tryParse(rawUrl);
    }
  }

  // Final label resolution (including `image_alt` on `IMAGE` and coalesced
  // paragraph text on `multi_link_runs`).
  var effectiveLabel = explicitName;
  if (effectiveLabel == null && nodeType == NodeType.image) {
    final alt = node.imageAlt(vp).trim();
    if (alt.isNotEmpty) {
      effectiveLabel = alt;
    }
  }
  if (effectiveLabel == null &&
      inlineRuns.isNotEmpty &&
      resolvedTextTypo != null) {
    final fullPara = resolvedTextTypo.plainRenderedText(tree, node);
    if (fullPara.isNotEmpty) {
      effectiveLabel = fullPara;
    }
  }
  String? inputHintText;
  if (nodeType == NodeType.input) {
    final ph = node.inputPlaceholder(vp).trim();
    if (ph.isNotEmpty) {
      inputHintText = ph;
    }
  }

  if (node.hasA11yModal(vp) && node.a11yModal(vp)) {
    scopesRoute = true;
    if (effectiveLabel != null && effectiveLabel.isNotEmpty) {
      namesRoute = true;
    }
  }

  // Custom semantics actions (`cite_url` `"Open source"` + inline link runs).
  Map<CustomSemanticsAction, VoidCallback>? customActions;
  final citeTarget = citeSourceTarget(
    rawCiteUrl,
    isTrusted: controller.stateStore.isRouteTrusted,
    allowedDestinations: controller.actionDispatcher.allowedDestinations,
  );
  if (citeTarget != null) {
    customActions = <CustomSemanticsAction, VoidCallback>{
      const CustomSemanticsAction(label: aetherCiteSourceActionLabel): () {
        unawaited(
          controller.actionDispatcher.dispatchCommand(
            ClientCommand(
              commandType: 2,
              payloadTag: 3,
              payload: NavigateCommandPayload(screenId: citeTarget),
              once: false,
            ),
            context: context,
          ),
        );
      },
    };
  }
  if (inlineRuns.isNotEmpty && onFireInlineRunActions != null) {
    customActions ??= <CustomSemanticsAction, VoidCallback>{};
    for (final run in inlineRuns) {
      customActions[CustomSemanticsAction(label: run.label)] = () =>
          onFireInlineRunActions(run.actions);
    }
  }

  // Determine child semantics merging vs exclusion vs explicit child nodes:
  // - When `inlineRuns` is non-empty, `RichText` would otherwise split the
  //   paragraph into separate link child `SemanticsNode`s; setting
  //   `excludeSemantics: true` (while `RichText`'s `TapGestureRecognizer`s still
  //   receive pointer taps) keeps a single paragraph node with one custom
  //   action per inline link (`multi_link_runs`).
  // - When `explicitName` (`a11y_labelled_by` / `a11y_label` / `node_title`) is
  //   set on a non-`INPUT` node with no independent descendant a11y nodes,
  //   `excludeSemantics: true` ensures `aria-label` replaces shown child text
  //   (`labelled-btn`, `labelled-div`) instead of concatenating `"Delete item\nX"`.
  // - When `explicitName` is set on a container that DOES have independent
  //   descendant a11y nodes, `explicitChildNodes: true` keeps the container's
  //   own label intact without hiding child controls.
  var excludeChildSemantics = false;
  var explicitChildNodes = false;
  if (inlineRuns.isNotEmpty) {
    excludeChildSemantics = true;
  } else if (nodeType == NodeType.segmentedControl ||
      (nodeType == NodeType.svg && node.svgElementHitRegionsCount(vp) > 0) ||
      semanticsRole == SemanticsRole.table ||
      semanticsRole == SemanticsRole.row ||
      semanticsRole == SemanticsRole.list) {
    explicitChildNodes = true;
  } else if (explicitName != null && nodeType != NodeType.input) {
    if (_subtreeHasIndependentA11yChild(tree, node)) {
      explicitChildNodes = true;
    } else {
      excludeChildSemantics = true;
    }
  } else if ((node.hasA11yIsContainer(vp) && node.a11yIsContainer(vp)) ||
      effectiveTagRole == SemanticTagA11yRole.group ||
      effectiveTagRole == SemanticTagA11yRole.dialog) {
    explicitChildNodes = false;
  }

  final hasLabel = effectiveLabel != null && effectiveLabel.isNotEmpty;
  final hasValue = nodeType != NodeType.input && mergedStateText.isNotEmpty;
  final effectiveHint = nodeType == NodeType.input
      ? <String>[
          if (mergedStateText.isNotEmpty) mergedStateText,
          ?inputHintText,
        ].join(', ')
      : '';

  // Preserve explicit accessible nodes (such as `<div role="button"
  // aria-label="Close" />`) in Flutter's `SemanticsOwner` tree even when their
  // visual layout box has zero width or height (`SemanticsNode.isInvisible`
  // otherwise drops `rect.isEmpty` nodes), without altering layout `size`.
  Widget semanticsWidget = _NodeSemantics(
    container: true,
    explicitChildNodes: explicitChildNodes,
    excludeSemantics: excludeChildSemantics,
    identifier: testId.isNotEmpty ? testId : null,
    label: (hasLabel && locale == null) ? effectiveLabel : null,
    attributedLabel: (hasLabel && locale != null)
        ? _attributedWithLocale(effectiveLabel, locale)
        : null,
    value: (hasValue && locale == null) ? mergedStateText : null,
    attributedValue: (hasValue && locale != null)
        ? _attributedWithLocale(mergedStateText, locale)
        : null,
    increasedValue: increasedValStr,
    decreasedValue: decreasedValStr,
    hint: effectiveHint.isNotEmpty ? effectiveHint : null,
    button: isButton,
    link: isLink,
    linkUrl: linkUri,
    image: isImage,
    header: isHeader,
    headingLevel: validHeadingLevel,
    slider: isSlider,
    checked: isChecked,
    toggled: isToggled,
    inMutuallyExclusiveGroup: inMutuallyExclusiveGroup,
    selected: isSelected,
    enabled: isEnabled,
    readOnly: isReadOnly,
    isRequired: isRequired,
    expanded: expandedProp,
    liveRegion: liveRegion,
    scopesRoute: scopesRoute,
    namesRoute: namesRoute,
    role: semanticsRole,
    controlsNodes: controlsNodeIds,
    validationResult: validationResult,
    localeForSubtree: locale,
    minValue: (minValStr != null && minValStr.isNotEmpty) ? minValStr : null,
    maxValue: (maxValStr != null && maxValStr.isNotEmpty) ? maxValStr : null,
    onTap: effectiveOnTap,
    onIncrease: effectiveOnIncrease,
    onDecrease: effectiveOnDecrease,
    customSemanticsActions: (customActions != null && customActions.isNotEmpty)
        ? customActions
        : null,
    child: wrapped,
  );

  if (roleTag != null) {
    semanticsWidget = Semantics(
      tagForChildren: roleTag,
      child: semanticsWidget,
    );
  }
  if (liveTag != null) {
    semanticsWidget = Semantics(
      tagForChildren: liveTag,
      child: semanticsWidget,
    );
  }

  return semanticsWidget;
}
