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

/// Cross-platform accessibility conformance and WAI-ARIA / `SemanticTag` parity
/// tests for the Flutter client runtime (`a11y_conformance_corpus.json` on both
/// Material and Cupertino, plus exhaustive `a11y_*`, `table_cell`, `cite_url`,
/// `date_time`, `language_tag`, and `labels_node_id` verification).
library;

import 'dart:convert';
import 'dart:io';
import 'dart:ui'
    show CheckedState, LocaleStringAttribute, SemanticsRole, Tristate;

import 'package:aether_flutter_devtools/aether_flutter_devtools.dart';
import 'package:aether_flutter/aether_flutter.dart';
import 'package:flutter/cupertino.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';

File? _findRunfile(String suffix) {
  final srcDir = Platform.environment['TEST_SRCDIR'];
  if (srcDir == null || srcDir.isEmpty) {
    return null;
  }
  final root = Directory(srcDir);
  if (!root.existsSync()) {
    return null;
  }
  for (final entity in root.listSync(recursive: true, followLinks: true)) {
    if (entity is File && entity.path.replaceAll('\\', '/').endsWith(suffix)) {
      return entity;
    }
  }
  return null;
}

Widget _wrapForDesignSystem(
  Widget child, {
  required bool cupertino,
  Size size = const Size(360, 640),
}) {
  final content = Center(
    child: SizedBox(width: size.width, height: size.height, child: child),
  );
  if (cupertino) {
    return CupertinoApp(home: content);
  }
  return MaterialApp(home: Scaffold(body: content));
}

Map<String, Object?> _normalizeSemanticsNode(SemanticsNode node) {
  final data = node.getSemanticsData();
  final flags = data.flagsCollection;

  final String role;
  if (node.isTagged(aetherComboBoxSemanticsTag) ||
      data.role == SemanticsRole.comboBox) {
    role = 'combobox';
  } else if (flags.isButton) {
    role = 'button';
  } else if (flags.isLink) {
    role = 'link';
  } else if (flags.isToggled != Tristate.none) {
    role = 'switch';
  } else if (flags.isChecked != CheckedState.none) {
    role = flags.isInMutuallyExclusiveGroup ? 'radio' : 'checkbox';
  } else if (flags.isSlider) {
    role = 'slider';
  } else if (data.role == SemanticsRole.tab) {
    role = 'tab';
  } else if (flags.isImage) {
    role = 'image';
  } else if (flags.isHeader) {
    role = 'heading';
  } else {
    role = '';
  }

  final rawLabel = data.label.trim();
  final label = rawLabel.isNotEmpty
      ? rawLabel
      : _descendantSemanticsLabel(node);
  final value = data.value.trim();

  final states = <String>{};
  if (flags.isEnabled == Tristate.isFalse) {
    states.add('disabled');
  }
  if (flags.isChecked == CheckedState.isTrue ||
      flags.isToggled == Tristate.isTrue) {
    states.add('checked');
  }
  if (flags.isSelected == Tristate.isTrue) {
    states.add('selected');
  }
  if (node.isTagged(aetherLivePoliteSemanticsTag)) {
    states.add('live-polite');
  }
  if (node.isTagged(aetherLiveAssertiveSemanticsTag)) {
    states.add('live-assertive');
  }
  if (flags.isExpanded == Tristate.isTrue ||
      value == 'Expanded' ||
      value.startsWith('Expanded, ')) {
    states.add('expanded');
  }
  if (flags.isExpanded == Tristate.isFalse ||
      value == 'Collapsed' ||
      value.startsWith('Collapsed, ')) {
    states.add('collapsed');
  }
  final sortedStates = states.toList()..sort();

  final customActions = <String>[];
  final actionIds = data.customSemanticsActionIds;
  if (actionIds != null) {
    for (final id in actionIds) {
      final lbl = CustomSemanticsAction.getAction(id)?.label;
      if (lbl != null && lbl.isNotEmpty) {
        customActions.add(lbl);
      }
    }
    customActions.sort();
  }

  return <String, Object?>{
    'nodeId': data.identifier,
    'role': role,
    'label': label,
    'value': value,
    'heading': flags.isHeader,
    'states': sortedStates,
    'customActions': customActions,
  };
}

String _descendantSemanticsLabel(SemanticsNode node) {
  final parts = <String>[];
  node.visitChildren((child) {
    final childData = child.getSemanticsData();
    if (childData.flagsCollection.isHidden) {
      return true;
    }
    final own = childData.label.trim();
    if (own.isNotEmpty) {
      parts.add(own);
    } else {
      final nested = _descendantSemanticsLabel(child);
      if (nested.isNotEmpty) {
        parts.add(nested);
      }
    }
    return true;
  });
  return parts.join(' ');
}

void _walkSemanticsTree(
  SemanticsNode node,
  Map<String, SemanticsNode> nodesById,
  Map<String, Map<String, Object?>> recordsById,
) {
  final data = node.getSemanticsData();
  if (data.flagsCollection.isHidden) {
    return;
  }
  if (data.identifier.isNotEmpty) {
    nodesById[data.identifier] = node;
    recordsById[data.identifier] = _normalizeSemanticsNode(node);
  }
  node.visitChildren((child) {
    _walkSemanticsTree(child, nodesById, recordsById);
    return true;
  });
}

bool _recordsEqual(Map<String, Object?> a, Map<String, Object?> b) =>
    a['role'] == b['role'] &&
    a['label'] == b['label'] &&
    a['value'] == b['value'] &&
    a['heading'] == b['heading'] &&
    jsonEncode(a['states']) == jsonEncode(b['states']) &&
    jsonEncode(a['customActions']) == jsonEncode(b['customActions']);

final class _RecordingTransport implements TransportDelegate {
  final List<String> navigated = <String>[];

  @override
  Future<ServerActionOutcome> executeServerAction(
    ServerActionCommandPayload payload, {
    required String resolvedUrl,
    required Map<String, String> evaluatedParams,
    required bool isTrusted,
  }) async => const ServerActionOutcome.success(httpStatus: 200);

  @override
  Future<bool> fetchResource(
    FetchResourceCommandPayload payload, {
    required String resolvedUrl,
    required bool isTrusted,
  }) async => true;

  @override
  Future<void> invalidateResources(
    String tagPattern, {
    required bool isTrusted,
  }) async {}

  @override
  Future<bool> navigateRemote(
    String destination, {
    required bool replace,
    required int transition,
  }) async {
    navigated.add(destination);
    return true;
  }
}

void main() {
  group('Cross-platform a11y_conformance_corpus.json', () {
    for (final cupertino in <bool>[false, true]) {
      final modeName = cupertino ? 'cupertino' : 'material';
      testWidgets(
        'matches a11y_conformance_corpus.json in flutter/$modeName mode',
        (tester) async {
          debugDefaultTargetPlatformOverride = cupertino
              ? TargetPlatform.iOS
              : TargetPlatform.android;
          final semanticsHandle = tester.ensureSemantics();
          try {
            final corpusFile = _findRunfile(
              '/conformance/testdata/a11y_conformance_corpus.json',
            );
            final allowlistFile = _findRunfile(
              '/conformance/testdata/a11y_conformance_allowlist.json',
            );
            expect(corpusFile, isNotNull, reason: 'corpus file missing');
            expect(allowlistFile, isNotNull, reason: 'allowlist file missing');

            final corpus = jsonDecode(
              corpusFile!.readAsStringSync(),
            ) as Map<String, Object?>;
            final allowlistRoot = jsonDecode(
              allowlistFile!.readAsStringSync(),
            ) as Map<String, Object?>;
            final rawDivergences =
                (allowlistRoot['divergences'] as Map<String, Object?>?) ??
                const <String, Object?>{};
            final allowlistPrefix = 'flutter/$modeName/';
            final allowlist = <String, String>{
              for (final entry in rawDivergences.entries)
                if (entry.key.startsWith(allowlistPrefix))
                  entry.key.substring(allowlistPrefix.length): entry.value
                      .toString(),
            };

            final cases = corpus['cases']! as List<Object?>;
            final unlisted = <String>[];
            final stale = <String>[];
            var compared = 0;

            final controller = RuntimeController();
            addTearDown(controller.dispose);

            for (final rawCase in cases) {
              final c = rawCase! as Map<String, Object?>;
              final caseId = c['id']! as String;
              final rawPb = base64Decode(c['screen_pb_base64']! as String);
              final linked = FlutterDevtools.linkScreenBytes(rawPb);
              expect(linked, isNotNull, reason: 'linkScreenBytes($caseId)');

              controller
                ..loadStyleTableBytes(FlutterDevtools.styleTableBytes())
                ..loadLayoutBytes(linked!, routePath: '/a11y/$caseId');

              await tester.pumpWidget(
                _wrapForDesignSystem(
                  UiViewportCanvas(controller: controller),
                  cupertino: cupertino,
                ),
              );
              await tester.pump();
              expect(tester.takeException(), isNull, reason: 'case $caseId');

              final nodesById = <String, SemanticsNode>{};
              final actualById = <String, Map<String, Object?>>{};
              final rootSem = tester
                  .binding
                  .pipelineOwner
                  .semanticsOwner
                  ?.rootSemanticsNode;
              expect(rootSem, isNotNull);
              _walkSemanticsTree(rootSem!, nodesById, actualById);

              final expectedList = c['expected']! as List<Object?>;
              for (final rawExp in expectedList) {
                final want = Map<String, Object?>.from(
                  rawExp! as Map<String, Object?>,
                );
                final nodeId = want['nodeId']! as String;
                final key = '$caseId/$nodeId';
                final got = actualById[nodeId];
                final matches = got != null && _recordsEqual(want, got);
                compared++;
                if (allowlist.containsKey(key)) {
                  if (matches) {
                    stale.add(
                      'flutter/$modeName/$key now conforms — remove it',
                    );
                  }
                } else if (!matches) {
                  unlisted.add(
                    'flutter/$modeName/$key\n'
                    '  expected: ${jsonEncode(want)}\n'
                    '  actual:   ${got == null ? "<missing>" : jsonEncode(got)}',
                  );
                }
              }

              final absentList = c['absent']! as List<Object?>;
              for (final rawAbsent in absentList) {
                final nodeId = rawAbsent! as String;
                final key = '$caseId/$nodeId';
                final present = actualById.containsKey(nodeId);
                compared++;
                if (allowlist.containsKey(key)) {
                  if (!present) {
                    stale.add('flutter/$modeName/$key is now absent — remove');
                  }
                } else if (present) {
                  unlisted.add(
                    'flutter/$modeName/$key should be absent from semantics '
                    'tree, got ${jsonEncode(actualById[nodeId])}',
                  );
                }
              }
            }

            expect(
              compared,
              greaterThanOrEqualTo(20),
              reason: 'expected at least 20 corpus node assertions',
            );
            expect(
              [...unlisted, ...stale],
              isEmpty,
              reason: [...unlisted, ...stale].join('\n'),
            );
          } finally {
            semanticsHandle.dispose();
            debugDefaultTargetPlatformOverride = null;
          }
        },
      );
    }
  });

  group('SemanticTag & WAI-ARIA completeness', () {
    test('semanticTagA11yRole classifies all 110 SemanticTag cases', () {
      expect(SemanticTag.values.length, greaterThanOrEqualTo(110));
      for (final tag in SemanticTag.values) {
        expect(() => semanticTagA11yRole(tag), returnsNormally);
      }
      expect(semanticTagA11yRole(SemanticTag.main), SemanticTagA11yRole.main);
      expect(
        semanticTagA11yRole(SemanticTag.nav),
        SemanticTagA11yRole.navigation,
      );
      expect(
        semanticTagA11yRole(SemanticTag.aside),
        SemanticTagA11yRole.complementary,
      );
      expect(
        semanticTagA11yRole(SemanticTag.footer),
        SemanticTagA11yRole.contentInfo,
      );
      expect(
        semanticTagA11yRole(SemanticTag.section),
        SemanticTagA11yRole.region,
      );
      expect(semanticTagA11yRole(SemanticTag.form), SemanticTagA11yRole.form);
      expect(semanticTagA11yRole(SemanticTag.table), SemanticTagA11yRole.table);
      expect(
        semanticTagA11yRole(SemanticTag.th),
        SemanticTagA11yRole.headerCell,
      );
      expect(semanticTagA11yRole(SemanticTag.td), SemanticTagA11yRole.cell);
      expect(
        semanticTagA11yRole(SemanticTag.output),
        SemanticTagA11yRole.status,
      );
      expect(
        semanticTagA11yRole(SemanticTag.mark),
        SemanticTagA11yRole.highlight,
      );
      expect(semanticTagA11yRole(SemanticTag.time), SemanticTagA11yRole.time);
      expect(
        semanticTagA11yRole(SemanticTag.varVariant),
        SemanticTagA11yRole.none,
      );
    });

    testWidgets(
      'labelled_by, controls, current, value_text/range, busy, modal, '
      'validation, activation_point, language_tag, and date_time populate SemanticsData',
      (tester) async {
        final semanticsHandle = tester.ensureSemantics();
        try {
          final layoutBytes = FlutterDevtools.buildLayoutResponse(
            <String, Object?>{
              'root': <String, Object?>{
                'id': 'root',
                'type': 'STACK',
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'hdr_lbl',
                    'type': 'TEXT',
                    'text_value': 'Shipping speed',
                  },
                  <String, Object?>{
                    'id': 'panel_1',
                    'type': 'TEXT',
                    'text_value': 'Express delivery details',
                  },
                  <String, Object?>{
                    'id': 'ctrl_btn',
                    'test_id': 'ctrl-btn',
                    'type': 'BUTTON',
                    'a11y_labelled_by': 'hdr_lbl',
                    'a11y_controls': '#panel_1',
                    'a11y_current': 'step',
                    'a11y_expanded': true,
                    'a11y_busy': true,
                    'node_title': 'Choose shipping tier',
                    'a11y_activation_point_x': 12.0,
                    'a11y_activation_point_y': 18.0,
                    'children': <Object?>[
                      <String, Object?>{
                        'id': 'ctrl_txt',
                        'type': 'TEXT',
                        'text_value': 'Change',
                      },
                    ],
                  },
                  <String, Object?>{
                    'id': 'meter_1',
                    'test_id': 'meter-node',
                    'type': 'PROGRESS',
                    'semantic_tag': 'meter',
                    'progress_value': 0.75,
                    'a11y_label': 'Battery',
                    'a11y_value_text': '75 percent charged',
                    'a11y_value_min': 0.0,
                    'a11y_value_max': 100.0,
                  },
                  <String, Object?>{
                    'id': 'prog_1',
                    'test_id': 'prog-node',
                    'type': 'PROGRESS',
                    'progress_value': 0.6,
                    'a11y_label': 'Upload progress',
                  },
                  <String, Object?>{
                    'id': 'time_1',
                    'test_id': 'time-node',
                    'type': 'TEXT',
                    'semantic_tag': 'time',
                    'text_value': 'Tomorrow',
                    'date_time': '2026-11-05',
                    'language_tag': 'fr-CA',
                  },
                  <String, Object?>{
                    'id': 'modal_box',
                    'test_id': 'modal-box',
                    'type': 'BOX',
                    'a11y_role': 'dialog',
                    'a11y_label': 'Confirm order',
                    'a11y_modal': true,
                    'a11y_required': true,
                    'a11y_invalid': true,
                    'children': <Object?>[
                      <String, Object?>{
                        'id': 'modal_inner_btn',
                        'test_id': 'modal-ok',
                        'type': 'BUTTON',
                        'children': <Object?>[
                          <String, Object?>{
                            'id': 'modal_ok_t',
                            'type': 'TEXT',
                            'text_value': 'OK',
                          },
                        ],
                      },
                    ],
                  },
                ],
              },
            },
          );

          final controller = RuntimeController()
            ..loadStyleTableBytes(FlutterDevtools.styleTableBytes())
            ..loadLayoutBytes(layoutBytes, routePath: '/aria');
          addTearDown(controller.dispose);

          await tester.pumpWidget(
            _wrapForDesignSystem(
              UiViewportCanvas(controller: controller),
              cupertino: false,
            ),
          );
          await tester.pump();

          final nodesById = <String, SemanticsNode>{};
          final recordsById = <String, Map<String, Object?>>{};
          _walkSemanticsTree(
            tester.binding.pipelineOwner.semanticsOwner!.rootSemanticsNode!,
            nodesById,
            recordsById,
          );

          final ctrlSem = nodesById['ctrl-btn']!.getSemanticsData();
          expect(ctrlSem.label, 'Shipping speed');
          expect(ctrlSem.controlsNodes, contains('panel_1'));
          expect(ctrlSem.value, contains('Expanded'));
          expect(ctrlSem.value, contains('Current step'));
          expect(ctrlSem.value, contains('Busy'));
          expect(ctrlSem.value, contains('Choose shipping tier'));
          expect(ctrlSem.value, contains('Controls Express delivery details'));

          final actMetaFinder = find.byWidgetPredicate(
            (w) => w is MetaData && w.metaData is AccessibilityActivationPoint,
          );
          expect(actMetaFinder, findsOneWidget);
          final metaWidget = tester.widget<MetaData>(actMetaFinder);
          expect(
            (metaWidget.metaData as AccessibilityActivationPoint).offset,
            const Offset(12.0, 18.0),
          );

          final meterNode = nodesById['meter-node']!;
          expect(meterNode.isTagged(aetherProgressBarSemanticsTag), isTrue);
          final meterSem = meterNode.getSemanticsData();
          expect(meterSem.label, 'Battery');
          expect(meterSem.value, '75 percent charged');
          expect(meterSem.minValue, '0');
          expect(meterSem.maxValue, '100');

          final progSem = nodesById['prog-node']!.getSemanticsData();
          expect(progSem.role, SemanticsRole.progressBar);
          expect(progSem.label, 'Upload progress');
          expect(progSem.value, '0.6');
          expect(progSem.minValue, '0');
          expect(progSem.maxValue, '1');

          final timeSem = nodesById['time-node']!.getSemanticsData();
          expect(timeSem.value, '2026-11-05');
          final valAttrs = timeSem.attributedValue.attributes;
          expect(valAttrs, isNotEmpty);
          expect(
            (valAttrs.first as LocaleStringAttribute).locale,
            const Locale('fr', 'CA'),
          );

          final modalSem = nodesById['modal-box']!.getSemanticsData();
          expect(modalSem.role, SemanticsRole.dialog);
          expect(modalSem.flagsCollection.scopesRoute, isTrue);
          expect(modalSem.flagsCollection.namesRoute, isTrue);
          expect(modalSem.flagsCollection.isRequired, Tristate.isTrue);
          expect(modalSem.validationResult, SemanticsValidationResult.invalid);
          // Independent child button inside labelled modal remains exposed!
          expect(nodesById.containsKey('modal-ok'), isTrue);
        } finally {
          semanticsHandle.dispose();
        }
      },
    );

    testWidgets(
      'table, th/td table_cell (scope, abbreviation, header_ids, spans), '
      'cite_url security gating, and labels_node_id control activation work',
      (tester) async {
        final semanticsHandle = tester.ensureSemantics();
        try {
          final transport = _RecordingTransport();
          final layoutBytes = FlutterDevtools.buildLayoutResponse(
            <String, Object?>{
              'root': <String, Object?>{
                'id': 'root',
                'type': 'STACK',
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'tbl',
                    'test_id': 'price-table',
                    'type': 'STACK',
                    'semantic_tag': 'table',
                    'children': <Object?>[
                      <String, Object?>{
                        'id': 'r1',
                        'type': 'STACK',
                        'semantic_tag': 'tr',
                        'children': <Object?>[
                          <String, Object?>{
                            'id': 'th_plan',
                            'test_id': 'th-plan',
                            'type': 'TEXT',
                            'semantic_tag': 'th',
                            'text_value': 'Subscription Plan Name',
                            'table_cell': <String, Object?>{
                              'scope': 'col',
                              'abbreviation': 'Plan',
                            },
                          },
                          <String, Object?>{
                            'id': 'th_price',
                            'type': 'TEXT',
                            'semantic_tag': 'th',
                            'text_value': 'Monthly Price',
                            'table_cell': <String, Object?>{
                              'scope': 'col',
                              'column_span': 2,
                            },
                          },
                        ],
                      },
                      <String, Object?>{
                        'id': 'r2',
                        'type': 'STACK',
                        'semantic_tag': 'tr',
                        'children': <Object?>[
                          <String, Object?>{
                            'id': 'td_pro',
                            'test_id': 'td-pro',
                            'type': 'TEXT',
                            'semantic_tag': 'td',
                            'text_value': 'Pro Tier',
                            'table_cell': <String, Object?>{
                              'header_ids': <String>['th_plan'],
                              'column_span': 2,
                              'row_span': 3,
                            },
                          },
                        ],
                      },
                    ],
                  },
                  <String, Object?>{
                    'id': 'quote_1',
                    'test_id': 'quote-cite',
                    'type': 'TEXT',
                    'semantic_tag': 'blockquote',
                    'text_value': 'Simplicity is prerequisite for reliability.',
                    'cite_url': 'https://example.com/dijkstra',
                  },
                  <String, Object?>{
                    'id': 'lbl_opt',
                    'type': 'TEXT',
                    'semantic_tag': 'label',
                    'text_value': 'Enable notifications',
                    'labels_node_id': '#opt_chk',
                  },
                  <String, Object?>{
                    'id': 'opt_chk',
                    'test_id': 'opt-chk',
                    'type': 'CHECKBOX',
                    'input_state_key': 'notif_on',
                    'a11y_label': 'Notifications',
                  },
                ],
              },
            },
          );

          final controller = RuntimeController(transportDelegate: transport)
            ..loadStyleTableBytes(FlutterDevtools.styleTableBytes())
            ..loadLayoutBytes(
              layoutBytes,
              routePath: '/table-and-cite',
              isTrusted: true,
            );
          addTearDown(controller.dispose);

          await tester.pumpWidget(
            _wrapForDesignSystem(
              UiViewportCanvas(controller: controller),
              cupertino: false,
            ),
          );
          await tester.pump();

          final nodesById = <String, SemanticsNode>{};
          final recordsById = <String, Map<String, Object?>>{};
          _walkSemanticsTree(
            tester.binding.pipelineOwner.semanticsOwner!.rootSemanticsNode!,
            nodesById,
            recordsById,
          );

          // Table summary counts 2 rows and 3 columns (1 + colspan 2).
          final tblSem = nodesById['price-table']!.getSemanticsData();
          expect(tblSem.role, SemanticsRole.table);
          expect(tblSem.value, contains('2 rows, 3 columns'));

          // Header cell carries columnHeader role + header flag + scope state.
          final thSem = nodesById['th-plan']!.getSemanticsData();
          expect(thSem.role, SemanticsRole.columnHeader);
          expect(thSem.flagsCollection.isHeader, isTrue);
          expect(thSem.value, contains('Column header'));

          // Data cell resolves header_ids using preferAbbreviation ('Plan') + spans.
          final tdSem = nodesById['td-pro']!.getSemanticsData();
          expect(tdSem.role, SemanticsRole.cell);
          expect(tdSem.value, contains('Plan'));
          expect(tdSem.value, contains('Spans 2 columns'));
          expect(tdSem.value, contains('Spans 3 rows'));

          // Quote exposes "Open source" custom action and navigates when invoked.
          final quoteNode = nodesById['quote-cite']!;
          expect(
            recordsById['quote-cite']!['customActions'],
            equals(<String>[aetherCiteSourceActionLabel]),
          );
          final openSourceActionId = quoteNode
              .getSemanticsData()
              .customSemanticsActionIds!
              .first;
          tester.binding.pipelineOwner.semanticsOwner!.performAction(
            quoteNode.id,
            SemanticsAction.customAction,
            openSourceActionId,
          );
          await tester.pump();
          expect(transport.navigated, contains('https://example.com/dijkstra'));

          // Untrusted route without allowlist suppresses `cite_url` custom action.
          controller.loadLayoutBytes(
            layoutBytes,
            routePath: '/untrusted-cite',
            isTrusted: false,
          );
          await tester.pump();
          final untrustedRecords = <String, Map<String, Object?>>{};
          _walkSemanticsTree(
            tester.binding.pipelineOwner.semanticsOwner!.rootSemanticsNode!,
            <String, SemanticsNode>{},
            untrustedRecords,
          );
          expect(untrustedRecords['quote-cite']!['customActions'], isEmpty);

          // Re-load as trusted and verify tapping `<label for="#opt_chk">` toggles checkbox & focuses it!
          controller.loadLayoutBytes(
            layoutBytes,
            routePath: '/table-and-cite',
            isTrusted: true,
          );
          await tester.pump();
          expect(controller.stateStore.getString('notif_on'), isNull);
          await tester.tap(
            find.text('Enable notifications', findRichText: true),
          );
          await tester.pump();
          expect(controller.stateStore.getString('notif_on'), 'true');
          expect(controller.focusNodeFor('opt_chk').hasFocus, isTrue);

          // Assistive SemanticsAction.tap on opt-chk also toggles it back off!
          final refreshedNodes = <String, SemanticsNode>{};
          _walkSemanticsTree(
            tester.binding.pipelineOwner.semanticsOwner!.rootSemanticsNode!,
            refreshedNodes,
            <String, Map<String, Object?>>{},
          );
          tester.binding.pipelineOwner.semanticsOwner!.performAction(
            refreshedNodes['opt-chk']!.id,
            SemanticsAction.tap,
          );
          await tester.pump();
          expect(controller.stateStore.getString('notif_on'), 'false');
        } finally {
          semanticsHandle.dispose();
        }
      },
    );

    testWidgets(
      'slider assistive increase/decrease, input readOnly/hint, and segmented control segment semantics work',
      (tester) async {
        final semanticsHandle = tester.ensureSemantics();
        try {
          final layoutBytes = FlutterDevtools.buildLayoutResponse(
            <String, Object?>{
              'root': <String, Object?>{
                'id': 'root',
                'type': 'STACK',
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'vol_slider',
                    'test_id': 'vol-slider',
                    'type': 'SLIDER',
                    'input_state_key': 'vol',
                    'text_value': '40',
                    'min_value': 0.0,
                    'max_value': 100.0,
                    'value_step': 10.0,
                    'a11y_label': 'Volume',
                  },
                  <String, Object?>{
                    'id': 'bright_slider',
                    'test_id': 'bright-slider',
                    'type': 'SLIDER',
                    'input_state_key': 'bright',
                    'text_value': '40',
                    'a11y_value_now': 40.0,
                    'min_value': 0.0,
                    'max_value': 100.0,
                    'value_step': 10.0,
                    'a11y_label': 'Brightness',
                  },
                  <String, Object?>{
                    'id': 'ro_inp',
                    'test_id': 'ro-inp',
                    'type': 'INPUT',
                    'read_only': true,
                    'input_placeholder': 'Enter email',
                    'a11y_label': 'Email address',
                  },
                  <String, Object?>{
                    'id': 'seg_ctrl',
                    'test_id': 'seg-ctrl',
                    'type': 'SEGMENTED_CONTROL',
                    'input_state_key': 'view_mode',
                    'text_value': 'list',
                    'select_options': <Object?>[
                      <String, Object?>{'value': 'list', 'label': 'List'},
                      <String, Object?>{'value': 'grid', 'label': 'Grid'},
                    ],
                  },
                ],
              },
            },
          );

          final controller = RuntimeController()
            ..loadStyleTableBytes(FlutterDevtools.styleTableBytes())
            ..loadLayoutBytes(
              layoutBytes,
              routePath: '/controls',
              isTrusted: true,
            );
          addTearDown(controller.dispose);

          await tester.pumpWidget(
            _wrapForDesignSystem(
              UiViewportCanvas(controller: controller),
              cupertino: false,
            ),
          );
          await tester.pump();

          final nodesById = <String, SemanticsNode>{};
          _walkSemanticsTree(
            tester.binding.pipelineOwner.semanticsOwner!.rootSemanticsNode!,
            nodesById,
            <String, Map<String, Object?>>{},
          );

          final sliderNode = nodesById['vol-slider']!;
          expect(
            sliderNode.getSemanticsData().hasAction(SemanticsAction.increase),
            isTrue,
          );
          expect(
            sliderNode.getSemanticsData().hasAction(SemanticsAction.decrease),
            isTrue,
          );
          tester.binding.pipelineOwner.semanticsOwner!.performAction(
            sliderNode.id,
            SemanticsAction.increase,
          );
          await tester.pump();
          expect(controller.stateStore.getString('vol'), '50');

          final brightNode = nodesById['bright-slider']!;
          expect(brightNode.getSemanticsData().increasedValue, '50');
          expect(brightNode.getSemanticsData().decreasedValue, '30');

          final inpSem = nodesById['ro-inp']!.getSemanticsData();
          expect(inpSem.label, 'Email address');
          expect(inpSem.hint, contains('Enter email'));
          expect(inpSem.flagsCollection.isReadOnly, isTrue);

          final segNode = nodesById['seg-ctrl']!;
          final segChildren = <SemanticsNode>[];
          segNode.visitChildren((c) {
            segChildren.add(c);
            return true;
          });
          expect(segChildren, hasLength(2));
          expect(
            segChildren[0].getSemanticsData().flagsCollection.isSelected,
            Tristate.isTrue,
          );
          expect(
            segChildren[1].getSemanticsData().flagsCollection.isSelected,
            Tristate.isFalse,
          );
          tester.binding.pipelineOwner.semanticsOwner!.performAction(
            segChildren[1].id,
            SemanticsAction.tap,
          );
          await tester.pump();
          expect(controller.stateStore.getString('view_mode'), 'grid');
        } finally {
          semanticsHandle.dispose();
        }
      },
    );
  });
}
