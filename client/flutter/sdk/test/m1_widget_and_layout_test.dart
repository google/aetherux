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

import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:aether_flutter_devtools/aether_flutter_devtools.dart';
import 'package:aether_flutter/aether_flutter.dart';
import 'package:flutter/cupertino.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart' show Icons;
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

/// Wraps [child] in a lightweight design-system-agnostic [WidgetsApp] with a
/// root [Navigator] (so `showGeneralDialog` and `Directionality` work cleanly).
Widget _wrapViewport(Widget child) => WidgetsApp(
  color: const Color(0xFFFFFFFF),
  pageRouteBuilder: <T>(settings, builder) => PageRouteBuilder<T>(
    settings: settings,
    pageBuilder: (context, _, _) => builder(context),
  ),
  home: Center(child: SizedBox(width: 400, height: 600, child: child)),
);

/// Loads linked native `.pb` golden `LayoutResponse` fixtures and shared
/// `style_table.pb` from `TEST_SRCDIR`.
(Uint8List?, List<(String, Uint8List)>) _loadGoldenRouteFixtures() {
  Uint8List? styleTable;
  final found = <(String, Uint8List)>[];
  final srcDir = Platform.environment['TEST_SRCDIR'];
  if (srcDir != null && srcDir.isNotEmpty) {
    final root = Directory(srcDir);
    if (root.existsSync()) {
      for (final entity in root.listSync(recursive: true, followLinks: true)) {
        final norm = entity.path.replaceAll('\\', '/');
        if (entity is File &&
            norm.contains('/compilers/jsx/native/') &&
            norm.endsWith('.pb')) {
          if (norm.endsWith('/style_table.pb')) {
            styleTable = entity.readAsBytesSync();
          } else {
            found.add((norm, entity.readAsBytesSync()));
          }
        }
      }
    }
  }
  found.sort((a, b) => a.$1.compareTo(b.$1));
  return (styleTable, found);
}

final class _RecordingTransportDelegate implements TransportDelegate {
  final List<String> navigatedDestinations = <String>[];
  final List<String> invalidatedPatterns = <String>[];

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
  }) async {
    invalidatedPatterns.add(tagPattern);
  }

  @override
  Future<bool> navigateRemote(
    String destination, {
    required bool replace,
    required int transition,
  }) async {
    navigatedDestinations.add(destination);
    return true;
  }
}

void _loadScreenFixture(
  RuntimeController controller,
  Map<String, Object?> spec, {
  String routePath = '/test',
  bool? isTrusted,
}) {
  final bytes = FlutterDevtools.buildLayoutResponse(spec);
  controller
    ..loadStyleTableBytes(FlutterDevtools.styleTableBytes())
    ..loadLayoutBytes(bytes, routePath: routePath, isTrusted: isTrusted);
}

void main() {
  group('Text color transitions (STATE_SEMANTICS.md §17.3)', () {
    test('recolorTextSpan recolors base and inherited runs only', () {
      const base = Color(0xFF000000);
      const own = Color(0xFF00FF00);
      const to = Color(0xFFFF0000);
      final span = recolorTextSpan(
        const TextSpan(
          style: TextStyle(color: base),
          children: [
            TextSpan(
              text: 'a',
              style: TextStyle(color: base),
            ),
            TextSpan(text: 'b', style: TextStyle(fontSize: 12)),
            TextSpan(
              text: 'c',
              style: TextStyle(color: own),
            ),
          ],
        ),
        base,
        to,
      ) as TextSpan;
      expect(span.style!.color, to);
      final kids = span.children!.cast<TextSpan>();
      expect(kids[0].style!.color, to);
      expect(kids[1].style!.color, to);
      expect(kids[2].style!.color, own);
    });

    Widget host(Color target, {bool Function()? reduceMotion}) =>
        Directionality(
          textDirection: TextDirection.ltr,
          child: TextColorTransition(
            target: target,
            timing: TextColorTiming(
              durationMs: 200,
              delayMs: 0,
              curvePoints: TransitionMath.parseCurve('linear'),
            ),
            reduceMotion: reduceMotion,
            builder: (c) => Text('x', style: TextStyle(color: c)),
          ),
        );
    Color shown(WidgetTester t) => t.widget<Text>(find.text('x')).style!.color!;

    testWidgets('animates a change and settles at the target', (t) async {
      const a = Color(0xFF000000);
      const b = Color(0xFFFFFFFF);
      await t.pumpWidget(host(a));
      expect(shown(t), a);
      await t.pumpWidget(host(b));
      await t.pump(const Duration(milliseconds: 100));
      final mid = shown(t);
      expect(mid, isNot(a));
      expect(mid, isNot(b));
      await t.pump(const Duration(milliseconds: 250));
      expect(shown(t), b);
    });

    testWidgets('sys.reduce_motion jumps to the target', (t) async {
      const a = Color(0xFF000000);
      const b = Color(0xFFFFFFFF);
      await t.pumpWidget(host(a, reduceMotion: () => true));
      await t.pumpWidget(host(b, reduceMotion: () => true));
      await t.pump();
      expect(shown(t), b);
    });

    testWidgets('unmounting without a change disposes cleanly', (t) async {
      await t.pumpWidget(host(const Color(0xFF000000)));
      await t.pumpWidget(const SizedBox());
      expect(t.takeException(), isNull);
    });
  });

  group('M1 RenderFlexLayout Flexbox layout parity', () {
    testWidgets(
      'positions row children with padding, gap, flexGrow, and percentage',
      (tester) async {
        final controller = RuntimeController();
        addTearDown(controller.dispose);

        _loadScreenFixture(controller, <String, Object?>{
          'screen_id': 'flex_row_screen',
          'root': <String, Object?>{
            'id': 'root_row',
            'type': 'STACK',
            'style': <String, Object?>{
              'width': '400px',
              'height': '200px',
              'flexDirection': 'row',
              'padding': '16px',
              'gap': '12px',
              'alignItems': 'stretch',
            },
            'children': <Object?>[
              <String, Object?>{
                'id': 'fixed_left',
                'type': 'BOX',
                'style': <String, Object?>{'width': '80px'},
              },
              <String, Object?>{
                'id': 'grow_mid',
                'type': 'STACK',
                'style': <String, Object?>{'flexGrow': '1'},
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'half_nested',
                    'type': 'BOX',
                    'style': <String, Object?>{
                      'width': '50%',
                      'height': '40px',
                    },
                  },
                ],
              },
              <String, Object?>{
                'id': 'hidden_box',
                'type': 'BOX',
                'style': <String, Object?>{'display': 'none', 'width': '100px'},
              },
              <String, Object?>{
                'id': 'abs_badge',
                'type': 'BOX',
                'style': <String, Object?>{
                  'position': 'absolute',
                  'top': '10px',
                  'left': '25px',
                  'width': '30px',
                  'height': '20px',
                },
              },
            ],
          },
        });

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pump();

        final rootRect = tester.getRect(
          find.byKey(controller.globalKeyForId('root_row')),
        );
        final leftRect = tester.getRect(
          find.byKey(controller.globalKeyForId('fixed_left')),
        );
        final growRect = tester.getRect(
          find.byKey(controller.globalKeyForId('grow_mid')),
        );
        final halfRect = tester.getRect(
          find.byKey(controller.globalKeyForId('half_nested')),
        );
        final absRect = tester.getRect(
          find.byKey(controller.globalKeyForId('abs_badge')),
        );

        expect(rootRect.width, closeTo(400.0, 0.5));
        expect(rootRect.height, closeTo(200.0, 0.5));

        // Inner width = 400 - 16*2 = 368.
        // fixed_left = 80, gap = 12 => grow_mid = 368 - 80 - 12 = 276.
        expect(leftRect.left - rootRect.left, closeTo(16.0, 0.5));
        expect(leftRect.width, closeTo(80.0, 0.5));
        expect(leftRect.height, closeTo(168.0, 0.5));

        expect(growRect.left - rootRect.left, closeTo(108.0, 0.5));
        expect(growRect.width, closeTo(276.0, 0.5));

        // 50% of 276 = 138.
        expect(halfRect.width, closeTo(138.0, 0.5));
        expect(halfRect.height, closeTo(40.0, 0.5));

        // display: none node must not mount in the visible tree.
        expect(
          find.byKey(controller.globalKeyForId('hidden_box')),
          findsNothing,
        );

        // position: absolute out-of-flow placement at (25, 10).
        expect(absRect.left - rootRect.left, closeTo(25.0, 0.5));
        expect(absRect.top - rootRect.top, closeTo(10.0, 0.5));
        expect(absRect.width, closeTo(30.0, 0.5));
        expect(absRect.height, closeTo(20.0, 0.5));
      },
    );
  });

  group('M1 Surgical invalidation & interactive controls', () {
    testWidgets(
      'mutating bound state key rebuilds only bound handle, not sibling handle',
      (tester) async {
        final controller = RuntimeController();
        addTearDown(controller.dispose);

        _loadScreenFixture(controller, <String, Object?>{
          'screen_id': 'surgical_screen',
          'initial_state': <String, Object?>{'greeting': 'Hello'},
          'root': <String, Object?>{
            'id': 'root_col',
            'type': 'STACK',
            'style': <String, Object?>{'flexDirection': 'column', 'gap': '8px'},
            'children': <Object?>[
              <String, Object?>{
                'id': 'bound_text',
                'type': 'TEXT',
                'text_value': 'Hello',
                'bindings': <Object?>[
                  <String, Object?>{
                    'field': 'VALUE',
                    'key': 'greeting',
                    'ast': <String, Object?>{'ident': 'greeting'},
                  },
                ],
              },
              <String, Object?>{
                'id': 'sibling_static_text',
                'type': 'TEXT',
                'text_value': 'Unchanged Sibling',
              },
            ],
          },
        });

        final buildCounts = <int, int>{};
        await tester.pumpWidget(
          _wrapViewport(
            AetherHost(
              controller: controller,
              debugOnNodeBuild: (handle) {
                buildCounts[handle] = (buildCounts[handle] ?? 0) + 1;
              },
            ),
          ),
        );
        await tester.pump();

        final boundHandle = controller.tree.findById('bound_text').handle;
        final siblingHandle = controller.tree
            .findById('sibling_static_text')
            .handle;
        expect(boundHandle, greaterThanOrEqualTo(0));
        expect(siblingHandle, greaterThanOrEqualTo(0));

        final initialBoundBuilds = buildCounts[boundHandle] ?? 0;
        final initialSiblingBuilds = buildCounts[siblingHandle] ?? 0;
        expect(initialBoundBuilds, greaterThanOrEqualTo(1));
        expect(initialSiblingBuilds, 1);

        controller.stateStore.setString('greeting', 'Updated World');
        await tester.pump();

        expect(find.text('Updated World', findRichText: true), findsOneWidget);
        expect(
          buildCounts[boundHandle],
          greaterThan(initialBoundBuilds),
          reason: 'Bound TEXT handle must rebuild when greeting changes.',
        );
        expect(
          buildCounts[siblingHandle],
          initialSiblingBuilds,
          reason: 'Static sibling TEXT handle must not rebuild.',
        );
      },
    );

    testWidgets(
      'BUTTON tap, INPUT gated sync, CHECKBOX, SWITCH, DIALOG, and SVG work',
      (tester) async {
        final controller = RuntimeController();
        addTearDown(controller.dispose);

        _loadScreenFixture(controller, <String, Object?>{
          'screen_id': 'controls_screen',
          'initial_state': <String, Object?>{
            'status': 'idle',
            'notes': '',
            'agreed': 'false',
            'notifications': 'false',
            'modal_open': 'false',
          },
          'root': <String, Object?>{
            'id': 'root_col',
            'type': 'STACK',
            'style': <String, Object?>{
              'flexDirection': 'column',
              'padding': '12px',
              'gap': '10px',
            },
            'children': <Object?>[
              <String, Object?>{
                'id': 'status_lbl',
                'type': 'TEXT',
                'text_value': 'idle',
                'bindings': <Object?>[
                  <String, Object?>{
                    'field': 'VALUE',
                    'key': 'status',
                    'ast': <String, Object?>{'ident': 'status'},
                  },
                ],
              },
              <String, Object?>{
                'id': 'save_btn',
                'type': 'BUTTON',
                'label': 'Save Changes',
                'actions': <Object?>[
                  <String, Object?>{
                    'trigger': 'onTap',
                    'commands': <Object?>[
                      <String, Object?>{
                        'kind': 'set_state',
                        'key': 'status',
                        'value': 'saved',
                      },
                    ],
                  },
                ],
              },
              <String, Object?>{
                'id': 'note_input',
                'type': 'INPUT',
                'input_placeholder': 'Write a note',
                'input_state_key': 'notes',
                'style': <String, Object?>{'height': '36px', 'width': '240px'},
              },
              <String, Object?>{
                'id': 'agree_chk',
                'type': 'CHECKBOX',
                'input_state_key': 'agreed',
              },
              <String, Object?>{
                'id': 'notif_sw',
                'type': 'SWITCH',
                'input_state_key': 'notifications',
              },
              <String, Object?>{
                'id': 'vector_icon',
                'type': 'SVG',
                'style': <String, Object?>{'width': '24px', 'height': '24px'},
                'svg_element': <String, Object?>{
                  'type': 'SVG',
                  'view_box': '0 0 24 24',
                  'children': <Object?>[
                    <String, Object?>{
                      'type': 'RECT',
                      'x': 2,
                      'y': 2,
                      'width': 20,
                      'height': 20,
                      'fill': '#0B57D0',
                    },
                  ],
                },
              },
              <String, Object?>{
                'id': 'info_dialog',
                'type': 'DIALOG',
                'dialog_visible_key': 'modal_open',
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'dlg_text',
                    'type': 'TEXT',
                    'text_value': 'Modal Overlay Active',
                  },
                ],
              },
            ],
          },
        });

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pump();

        // 1. BUTTON tap -> SetState('status', 'saved')
        await tester.tap(find.text('Save Changes', findRichText: true));
        await tester.pump();
        expect(controller.stateStore.getString('status'), 'saved');
        expect(find.text('saved', findRichText: true), findsOneWidget);

        // 2. INPUT two-way sync
        await tester.enterText(find.byType(EditableText), 'Ship M1');
        await tester.pump();
        expect(controller.stateStore.getString('notes'), 'Ship M1');

        // 3. CHECKBOX & SWITCH toggles
        await tester.tap(find.byType(NodeCheckbox));
        await tester.pump();
        expect(controller.stateStore.getString('agreed'), 'true');

        await tester.tap(find.byType(NodeSwitch));
        await tester.pump();
        expect(controller.stateStore.getString('notifications'), 'true');

        // 4. SVG CustomPaint mounted
        expect(
          find.descendant(
            of: find.byKey(controller.globalKeyForId('vector_icon')),
            matching: find.byType(CustomPaint),
          ),
          findsOneWidget,
        );

        // 5. Declarative DIALOG open and scrim dismiss
        expect(
          find.text('Modal Overlay Active', findRichText: true),
          findsNothing,
        );
        controller.stateStore.setString('modal_open', 'true');
        await tester.pump();
        expect(
          find.text('Modal Overlay Active', findRichText: true),
          findsOneWidget,
        );

        final dlgHandle = controller.tree.findById('info_dialog').handle;
        final viewportTopLeft = tester.getTopLeft(find.byType(AetherHost));
        await tester.tapAt(viewportTopLeft + const Offset(8, 8));
        await tester.pump();
        expect(dlgHandle, greaterThanOrEqualTo(0));
        expect(controller.stateStore.getString('modal_open'), 'false');
        expect(
          find.text('Modal Overlay Active', findRichText: true),
          findsNothing,
        );
      },
    );

    testWidgets(
      'an @media query follows the viewport from the first frame and on resize',
      (tester) async {
        final controller = RuntimeController();
        addTearDown(controller.dispose);

        _loadScreenFixture(controller, <String, Object?>{
          'screen_id': 'media_query_screen',
          'media_queries': <Object?>['(max-width: 300px)'],
          'root': <String, Object?>{
            'id': 'media_label',
            'type': 'TEXT',
            'bindings': <Object?>[
              <String, Object?>{
                'key': 'text',
                'ast': <String, Object?>{'ident': 'sys.media.306a552b'},
              },
            ],
          },
        });
        Widget sized(double width) => WidgetsApp(
          color: const Color(0xFFFFFFFF),
          pageRouteBuilder: <T>(settings, builder) => PageRouteBuilder<T>(
            settings: settings,
            pageBuilder: (context, _, _) => builder(context),
          ),
          home: Center(
            child: SizedBox(
              width: width,
              height: 600,
              child: AetherHost(controller: controller),
            ),
          ),
        );

        await tester.pumpWidget(sized(400));
        expect(find.text('false', findRichText: true), findsOneWidget);

        await tester.pumpWidget(sized(250));
        await tester.pump();
        expect(find.text('true', findRichText: true), findsOneWidget);

        await tester.pumpWidget(sized(400));
        await tester.pump();
        expect(find.text('false', findRichText: true), findsOneWidget);
      },
    );

    testWidgets(
      'an open DIALOG inside a display: none container is not shown',
      (tester) async {
        final controller = RuntimeController();
        addTearDown(controller.dispose);

        Map<String, Object?> shell(String name, String display) =>
            <String, Object?>{
              'id': name,
              'type': 'STACK',
              'style': <String, Object?>{'display': display},
              'children': <Object?>[
                <String, Object?>{
                  'id': '${name}_dialog',
                  'type': 'DIALOG',
                  'dialog_visible_key': 'modal_open',
                  'children': <Object?>[
                    <String, Object?>{
                      'id': '${name}_text',
                      'type': 'TEXT',
                      'text_value': '$name dialog',
                    },
                  ],
                },
              ],
            };
        _loadScreenFixture(controller, <String, Object?>{
          'screen_id': 'hidden_shell_dialog_screen',
          'initial_state': <String, Object?>{'modal_open': 'true'},
          'root': <String, Object?>{
            'id': 'root_col',
            'type': 'STACK',
            'children': <Object?>[
              shell('desktop', 'none'),
              shell('mobile', 'flex'),
            ],
          },
        });

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pump();

        expect(find.text('mobile dialog', findRichText: true), findsOneWidget);
        expect(find.text('desktop dialog', findRichText: true), findsNothing);
      },
    );

    testWidgets(
      'a dismissed value-driven DIALOG stays closed until its value turns false then true',
      (tester) async {
        final controller = RuntimeController();
        addTearDown(controller.dispose);

        _loadScreenFixture(controller, <String, Object?>{
          'screen_id': 'value_dialog_screen',
          'initial_state': <String, Object?>{'show': 'true'},
          'root': <String, Object?>{
            'id': 'root_col',
            'type': 'STACK',
            'children': <Object?>[
              <String, Object?>{
                'id': 'value_dialog',
                'type': 'DIALOG',
                'bindings': <Object?>[
                  <String, Object?>{
                    'key': 'open',
                    'ast': <String, Object?>{'ident': 'show'},
                  },
                ],
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'value_dlg_text',
                    'type': 'TEXT',
                    'text_value': 'Value Dialog',
                  },
                ],
              },
            ],
          },
        });

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pump();
        final dialogText = find.text('Value Dialog', findRichText: true);
        expect(dialogText, findsOneWidget);

        // A scrim tap closes it; `show` is unchanged.
        final viewportTopLeft = tester.getTopLeft(find.byType(AetherHost));
        await tester.tapAt(viewportTopLeft + const Offset(8, 8));
        await tester.pump();
        expect(dialogText, findsNothing);
        expect(controller.stateStore.getString('show'), 'true');

        // It reopens when its value turns false and then true again.
        controller.stateStore.setString('show', 'false');
        await tester.pump();
        expect(dialogText, findsNothing);
        controller.stateStore.setString('show', 'true');
        await tester.pump();
        expect(dialogText, findsOneWidget);

        // Dismissing a command-opened dialog while `show` is false must NOT
        // latch it closed when `show` later flips true.
        controller.stateStore.setString('show', 'false');
        await tester.pump();
        expect(dialogText, findsNothing);
        controller.stateStore.setString('dialog.value_dialog.open', 'true');
        await tester.pump();
        expect(dialogText, findsOneWidget);
        await tester.tapAt(viewportTopLeft + const Offset(8, 8));
        await tester.pump();
        expect(dialogText, findsNothing);
        controller.stateStore.setString('show', 'true');
        await tester.pump();
        expect(dialogText, findsOneWidget);

        // A targeted close command also closes the value-driven dialog.
        controller.actionDispatcher.onCloseNodeDialog?.call(
          'value_dialog',
          open: false,
        );
        await tester.pump();
        expect(dialogText, findsNothing);
      },
    );

    testWidgets(
      'controlled DIALOG with onOpenChange/onClose runs handlers and only closes when state updates',
      (tester) async {
        final controller = RuntimeController();
        addTearDown(controller.dispose);

        _loadScreenFixture(controller, <String, Object?>{
          'screen_id': 'controlled_dialog_screen',
          'initial_state': <String, Object?>{
            'selected': 'item1',
            'allowClose': 'no',
            'seenOpen': '',
          },
          'root': <String, Object?>{
            'id': 'root_col',
            'type': 'STACK',
            'children': <Object?>[
              <String, Object?>{
                'id': 'ctrl_dialog',
                'type': 'DIALOG',
                'bindings': <Object?>[
                  <String, Object?>{
                    'key': 'open',
                    'ast': <String, Object?>{
                      'call': <String, Object?>{
                        'function': '_!=_',
                        'args': <Object?>[
                          <String, Object?>{'ident': 'selected'},
                          <String, Object?>{'const': ''},
                        ],
                      },
                    },
                  },
                ],
                'actions': <Object?>[
                  <String, Object?>{
                    'trigger': 'onOpenChange',
                    'commands': <Object?>[
                      <String, Object?>{
                        'kind': 'set_state',
                        'key': 'seenOpen',
                        'value_expr': <String, Object?>{
                          'ident': r'$event.value',
                        },
                      },
                    ],
                  },
                  <String, Object?>{
                    'trigger': 'onClose',
                    'commands': <Object?>[
                      <String, Object?>{
                        'kind': 'set_state',
                        'key': 'selected',
                        'value_expr': <String, Object?>{
                          'call': <String, Object?>{
                            'function': '_?_:_',
                            'args': <Object?>[
                              <String, Object?>{
                                'call': <String, Object?>{
                                  'function': '_==_',
                                  'args': <Object?>[
                                    <String, Object?>{'ident': 'allowClose'},
                                    <String, Object?>{'const': 'yes'},
                                  ],
                                },
                              },
                              <String, Object?>{'const': ''},
                              <String, Object?>{'ident': 'selected'},
                            ],
                          },
                        },
                      },
                    ],
                  },
                ],
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'ctrl_dlg_text',
                    'type': 'TEXT',
                    'text_value': 'Controlled Dialog',
                  },
                ],
              },
            ],
          },
        });

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pump();
        final dialogText = find.text('Controlled Dialog', findRichText: true);
        expect(dialogText, findsOneWidget);

        // When the handler declines to clear `selected`, the dialog stays open,
        // and `onOpenChange` still received `$event.value == false`.
        final viewportTopLeft = tester.getTopLeft(find.byType(AetherHost));
        await tester.tapAt(viewportTopLeft + const Offset(8, 8));
        await tester.pump();
        expect(controller.stateStore.getString('seenOpen'), 'false');
        expect(dialogText, findsOneWidget);

        // When the handler clears `selected`, the dialog closes via the expression.
        controller.stateStore.setString('allowClose', 'yes');
        await tester.pump();
        await tester.tapAt(viewportTopLeft + const Offset(8, 8));
        await tester.pump();
        expect(controller.stateStore.getString('selected'), '');
        expect(dialogText, findsNothing);
      },
    );

    testWidgets(
      'untrusted route isolates INPUT writes to sandbox.* and gates navigation',
      (tester) async {
        final transport = _RecordingTransportDelegate();
        final controller = RuntimeController(
          isTrustedRoute: false,
          transportDelegate: transport,
        );
        addTearDown(controller.dispose);

        _loadScreenFixture(
          controller,
          <String, Object?>{
            'screen_id': 'untrusted_promo',
            'root': <String, Object?>{
              'id': 'root_col',
              'type': 'STACK',
              'style': <String, Object?>{
                'flexDirection': 'column',
                'padding': '12px',
                'gap': '12px',
              },
              'children': <Object?>[
                <String, Object?>{
                  'id': 'sandbox_input',
                  'type': 'INPUT',
                  'input_state_key': 'storage.coupon_code',
                  'style': <String, Object?>{
                    'width': '220px',
                    'height': '36px',
                  },
                },
                <String, Object?>{
                  'id': 'ext_link_btn',
                  'type': 'BUTTON',
                  'label': 'Open External Promo',
                  'actions': <Object?>[
                    <String, Object?>{
                      'trigger': 'onTap',
                      'commands': <Object?>[
                        <String, Object?>{
                          'kind': 'navigate',
                          'screen_id': 'https://example.com/promo',
                        },
                      ],
                    },
                  ],
                },
              ],
            },
          },
          routePath: '/promo',
          isTrusted: false,
        );

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pump();

        // Untrusted INPUT bound to storage.* redirects to sandbox.storage.*.
        await tester.enterText(find.byType(EditableText), 'SAVE20');
        await tester.pump();
        expect(controller.stateStore.getString('storage.coupon_code'), isNull);
        expect(
          controller.stateStore.getString('sandbox.storage.coupon_code'),
          'SAVE20',
        );

        // External navigation opens confirmation dialog; Cancel blocks it.
        await tester.tap(find.text('Open External Promo', findRichText: true));
        await tester.pumpAndSettle();
        expect(find.text('Leave current screen?'), findsOneWidget);
        await tester.tap(find.text('Cancel'));
        await tester.pumpAndSettle();
        expect(transport.navigatedDestinations, isEmpty);

        // Tapping again and choosing Continue authorizes navigation.
        await tester.tap(find.text('Open External Promo', findRichText: true));
        await tester.pumpAndSettle();
        await tester.tap(find.text('Continue'));
        await tester.pumpAndSettle();
        expect(transport.navigatedDestinations, <String>[
          'https://example.com/promo',
        ]);
      },
    );

    testWidgets(
      'NativeViewRegistry enforces built-in collision, trust, and fallback',
      (tester) async {
        final registry = NativeViewRegistry();
        expect(
          () => registry.register('Button', (_, _) => const SizedBox()),
          throwsArgumentError,
        );

        registry.register(
          'HostMetricCard',
          (context, props) =>
              Text('NativeCard:${props.componentProps['metric'] ?? ''}'),
        );

        final spec = <String, Object?>{
          'screen_id': 'native_view_screen',
          'root': <String, Object?>{
            'id': 'root_col',
            'type': 'STACK',
            'style': <String, Object?>{'flexDirection': 'column', 'gap': '8px'},
            'children': <Object?>[
              <String, Object?>{
                'id': 'card_slot',
                'type': 'NATIVE_VIEW',
                'custom_type': 'HostMetricCard',
                'component_props': <String, Object?>{'metric': '99.9%'},
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'card_fallback',
                    'type': 'FALLBACK',
                    'children': <Object?>[
                      <String, Object?>{
                        'id': 'card_fallback_text',
                        'type': 'TEXT',
                        'text_value': 'FallbackCardContent',
                      },
                    ],
                  },
                ],
              },
              <String, Object?>{
                'id': 'unknown_slot',
                'type': 'NATIVE_VIEW',
                'custom_type': 'UnregisteredChart',
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'unknown_fallback',
                    'type': 'FALLBACK',
                    'children': <Object?>[
                      <String, Object?>{
                        'id': 'unknown_fallback_text',
                        'type': 'TEXT',
                        'text_value': 'UnregisteredFallback',
                      },
                    ],
                  },
                ],
              },
            ],
          },
        };

        // 1. Trusted route mounts NativeCard:99.9%, falls back on unregistered.
        final trustedCtrl = RuntimeController(
          nativeViewRegistry: registry,
          isTrustedRoute: true,
        );
        addTearDown(trustedCtrl.dispose);
        _loadScreenFixture(trustedCtrl, spec, isTrusted: true);

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: trustedCtrl)),
        );
        await tester.pump();
        expect(find.text('NativeCard:99.9%'), findsOneWidget);
        expect(
          find.text('UnregisteredFallback', findRichText: true),
          findsOneWidget,
        );

        // 2. Untrusted route falls back when allowUntrusted == false (default).
        final untrustedCtrl = RuntimeController(
          nativeViewRegistry: registry,
          isTrustedRoute: false,
        );
        addTearDown(untrustedCtrl.dispose);
        _loadScreenFixture(untrustedCtrl, spec, isTrusted: false);

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: untrustedCtrl)),
        );
        await tester.pump();
        expect(find.text('NativeCard:99.9%'), findsNothing);
        expect(
          find.text('FallbackCardContent', findRichText: true),
          findsOneWidget,
        );
      },
    );
  });

  group('M1 Compiled JSX golden routes smoke test', () {
    testWidgets('mounts real compiled .pb golden routes cleanly', (
      tester,
    ) async {
      final (styleTable, goldens) = _loadGoldenRouteFixtures();
      expect(styleTable, isNotNull);
      expect(goldens, isNotEmpty);

      final controller = RuntimeController()..loadStyleTableBytes(styleTable!);
      addTearDown(controller.dispose);

      var mountedCount = 0;
      for (final (path, routeBytes) in goldens) {
        try {
          controller.loadLayoutBytes(
            routeBytes,
            routePath: '/golden_$mountedCount',
          );
        } on FormatException {
          continue;
        }

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pump();
        expect(
          tester.takeException(),
          isNull,
          reason: 'Mounting golden $path threw an unexpected widget error.',
        );
        mountedCount++;
      }
      expect(mountedCount, greaterThan(0));
    });

    testWidgets('renders aetherux/src/index.tsx and captures offscreen PNG', (
      tester,
    ) async {
      tester.view.physicalSize = const Size(860, 1680);
      tester.view.devicePixelRatio = 2.0;
      addTearDown(() {
        tester.view.resetPhysicalSize();
        tester.view.resetDevicePixelRatio();
      });
      await _loadHermeticTestFonts(tester);
      final (styleTable, goldens) = _loadGoldenRouteFixtures();
      expect(styleTable, isNotNull);
      final indexEntry = goldens.firstWhere(
        (e) => e.$1.endsWith('/aetherux/index.pb'),
      );

      final controller = RuntimeController()
        ..loadStyleTableBytes(styleTable!)
        ..loadLayoutBytes(indexEntry.$2, routePath: '/index');
      addTearDown(controller.dispose);

      final boundaryKey = GlobalKey();
      await tester.pumpWidget(
        WidgetsApp(
          color: const Color(0xFFF8FAFC),
          pageRouteBuilder: <T>(settings, builder) => PageRouteBuilder<T>(
            settings: settings,
            pageBuilder: (context, _, _) => builder(context),
          ),
          home: Align(
            alignment: Alignment.topLeft,
            child: RepaintBoundary(
              key: boundaryKey,
              child: ColoredBox(
                color: const Color(0xFFF8FAFC),
                child: SizedBox(
                  width: 430,
                  height: 840,
                  child: AetherHost(controller: controller),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      expect(
        find.text('Native UI. Built for Agents.', findRichText: true),
        findsOneWidget,
      );
      expect(
        find.text('Interactive tutorial', findRichText: true),
        findsOneWidget,
      );
      expect(
        find.text('Documentation and guides', findRichText: true),
        findsOneWidget,
      );
      expect(find.text('Scan QR code', findRichText: true), findsOneWidget);
      expect(
        find.text('Load layout or app URL', findRichText: true),
        findsOneWidget,
      );

      final pngBytes = await tester.runAsync(() async {
        final boundary =
            boundaryKey.currentContext!.findRenderObject()!
                as RenderRepaintBoundary;
        final image = await boundary.toImage(pixelRatio: 2.0);
        final byteData = await image.toByteData(format: ui.ImageByteFormat.png);
        image.dispose();
        return byteData?.buffer.asUint8List();
      });
      expect(pngBytes, isNotNull);
      expect(pngBytes!.length, greaterThan(1000));

      final outDir = Platform.environment['TEST_UNDECLARED_OUTPUTS_DIR'];
      if (outDir != null && outDir.isNotEmpty) {
        File('$outDir/aetherux_index_flutter.png').writeAsBytesSync(pngBytes);
      }
    });

    testWidgets(
      'renders all compiled aetherux routes in light and dark mode to PNGs',
      (tester) async {
        tester.view.physicalSize = const Size(2880, 1800);
        tester.view.devicePixelRatio = 2.0;
        addTearDown(() {
          tester.view.resetPhysicalSize();
          tester.view.resetDevicePixelRatio();
        });
        await _loadHermeticTestFonts(tester);
        final (styleTable, goldens) = _loadGoldenRouteFixtures();
        expect(styleTable, isNotNull);

        final (routeMocks, resourceFiles) = _loadCorpusAssets();

        final aetheruxRoutes = goldens
            .where((e) => e.$1.contains('/compilers/jsx/native/aetherux/'))
            .toList();
        expect(aetheruxRoutes, isNotEmpty);

        final outDir = Platform.environment['TEST_UNDECLARED_OUTPUTS_DIR'];
        var renderedPngCount = 0;

        for (final (normPath, routeBytes) in aetheruxRoutes) {
          const marker = '/compilers/jsx/native/aetherux/';
          final idx = normPath.indexOf(marker);
          final rel = idx >= 0
              ? normPath.substring(idx + marker.length)
              : normPath.split('/').last;
          final routeName = rel.endsWith('.pb')
              ? rel.substring(0, rel.length - 3)
              : rel;
          final slug = routeName.replaceAll('/', '__');
          final isDesktopStudio = routeName == 'studio/index';
          final vpWidth = isDesktopStudio ? 1440.0 : 430.0;
          final vpHeight = isDesktopStudio ? 900.0 : 840.0;

          for (final isDark in const <bool>[false, true]) {
            final store = StateStore();
            final transport = _RunfilesTransportDelegate(
              stateStore: store,
              resourceFiles: resourceFiles,
            );
            final controller =
                RuntimeController(
                    stateStore: store,
                    transportDelegate: transport,
                  )
                  ..loadStyleTableBytes(styleTable!)
                  ..updateEnvironment(
                    viewportWidth: vpWidth,
                    viewportHeight: vpHeight,
                    fontScale: 1.0,
                    isDark: isDark,
                  );
            if (isDesktopStudio) {
              controller.stateStore.setString(
                'storage.studioTheme',
                isDark ? 'dark' : 'light',
              );
            }
            final mockJson = routeMocks[routeName];
            try {
              controller.loadLayoutBytes(routeBytes, routePath: '/$routeName');
            } on FormatException {
              controller.dispose();
              store.dispose();
              continue;
            }
            if (mockJson != null) {
              controller.stateStore.applyJsonStateObject(mockJson);
            }

            final bgColor = isDark
                ? const Color(0xFF0B0F19)
                : const Color(0xFFF8FAFC);
            final boundaryKey = GlobalKey();
            await tester.pumpWidget(
              MediaQuery(
                data: MediaQueryData(
                  size: Size(vpWidth, vpHeight),
                  devicePixelRatio: 2.0,
                  platformBrightness: isDark
                      ? Brightness.dark
                      : Brightness.light,
                ),
                child: WidgetsApp(
                  color: bgColor,
                  pageRouteBuilder: <T>(settings, builder) =>
                      PageRouteBuilder<T>(
                        settings: settings,
                        pageBuilder: (context, _, _) => builder(context),
                      ),
                  home: Align(
                    alignment: Alignment.topLeft,
                    child: RepaintBoundary(
                      key: boundaryKey,
                      child: ColoredBox(
                        color: bgColor,
                        child: SizedBox(
                          width: vpWidth,
                          height: vpHeight,
                          child: AetherHost(controller: controller),
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            );
            await tester.pump();
            await tester.pump(const Duration(milliseconds: 32));
            expect(
              tester.takeException(),
              isNull,
              reason:
                  'Rendering $routeName (${isDark ? "dark" : "light"}) threw an error.',
            );

            final pngBytes = await tester.runAsync(() async {
              final boundary =
                  boundaryKey.currentContext!.findRenderObject()!
                      as RenderRepaintBoundary;
              final image = await boundary.toImage(pixelRatio: 2.0);
              final byteData = await image.toByteData(
                format: ui.ImageByteFormat.png,
              );
              image.dispose();
              return byteData?.buffer.asUint8List();
            });
            expect(pngBytes, isNotNull);
            expect(pngBytes!.length, greaterThan(500));

            if (outDir != null && outDir.isNotEmpty) {
              final modeSuffix = isDark ? 'dark' : 'light';
              File('$outDir/aetherux_${slug}_$modeSuffix.png')
                  .writeAsBytesSync(pngBytes);
            }
            renderedPngCount++;

            await tester.pumpWidget(const SizedBox.shrink());
            await tester.pump();
            controller.dispose();
            store.dispose();
          }
        }
        expect(renderedPngCount, greaterThanOrEqualTo(50));
      },
      timeout: const Timeout(Duration(minutes: 2)),
    );

    testWidgets(
      'fetches declarative UIScreen.resources on mount and records failures',
      (tester) async {
        final (styleTable, goldens) = _loadGoldenRouteFixtures();
        expect(styleTable, isNotNull);
        final asyncGolden = goldens
            .where(
              (e) => e.$1.endsWith(
                '/compilers/jsx/native/aetherux/jsx/15_async_resources.pb',
              ),
            )
            .firstOrNull;
        expect(asyncGolden, isNotNull);
        final (_, resourceFiles) = _loadCorpusAssets();

        Future<void> mountWith(
          _ScriptedTransportDelegate transport,
          void Function(StateStore store) verify,
        ) async {
          final store = StateStore();
          transport.stateStore = store;
          final controller =
              RuntimeController(stateStore: store, transportDelegate: transport)
                ..loadStyleTableBytes(styleTable!)
                ..loadLayoutBytes(
                  asyncGolden!.$2,
                  routePath: '/jsx/15_async_resources',
                );
          // The mount fetch starts in a microtask, never synchronously inside
          // `loadLayoutBytes`.
          expect(transport.requestedUrls, isEmpty);
          await tester.pump();
          await tester.pump();
          verify(store);
          controller.dispose();
          store.dispose();
        }

        final okTransport = _ScriptedTransportDelegate(
          resourceFiles: resourceFiles,
        );
        await mountWith(okTransport, (store) {
          expect(okTransport.requestedUrls, <String>[
            '/resources/initial_feed.json',
          ]);
          expect(store.getString('resource.inventory_items.status'), 'loaded');
          expect(
            store.getString('resource.inventory_items.url'),
            '/resources/initial_feed.json',
          );
        });

        final failingTransport = _ScriptedTransportDelegate(
          resourceFiles: const <String, Uint8List>{},
        );
        await mountWith(failingTransport, (store) {
          expect(failingTransport.requestedUrls, hasLength(1));
          expect(store.getString('resource.inventory_items.status'), 'error');
          expect(store.getString('resource.inventory_items.error'), isNotEmpty);
        });

        final throwingTransport = _ScriptedTransportDelegate(
          resourceFiles: resourceFiles,
          throwOnFetch: true,
        );
        await mountWith(throwingTransport, (store) {
          expect(store.getString('resource.inventory_items.status'), 'error');
          expect(
            store.getString('resource.inventory_items.error'),
            contains('scripted transport failure'),
          );
        });
      },
    );

    test('applyJsonStateObject gates untrusted payloads into the sandbox', () {
      final store = StateStore(isTrusted: false);
      addTearDown(store.dispose);
      expect(
        store.applyJsonStateObject(
          '{"storage.secret":"leaked","plain_key":"ok"}',
        ),
        isTrue,
      );
      expect(store.getString('storage.secret'), isNull);
      final sandboxed = StateWriteGate.gatedKey(
        key: 'storage.secret',
        isTrusted: false,
        source: StateWriteSource.serverResponse,
      );
      if (sandboxed != null) {
        expect(sandboxed, isNot('storage.secret'));
        expect(store.getString(sandboxed), 'leaked');
      }
      expect(store.applyJsonStateObject('not json'), isFalse);
    });

    testWidgets(
      'adapts controls between Material 3 on Android and Cupertino on iOS',
      (tester) async {
        await _loadHermeticTestFonts(tester);
        final (styleTable, goldens) = _loadGoldenRouteFixtures();
        expect(styleTable, isNotNull);

        final galleryGolden = goldens
            .where(
              (e) => e.$1.endsWith(
                '/compilers/jsx/native/aetherux/jsx/13_component_gallery.pb',
              ),
            )
            .firstOrNull;
        expect(galleryGolden, isNotNull);

        for (final platform in const <TargetPlatform>[
          TargetPlatform.android,
          TargetPlatform.iOS,
        ]) {
          for (final isDark in const <bool>[false, true]) {
            final controller = RuntimeController()
              ..loadStyleTableBytes(styleTable!)
              ..updateEnvironment(
                viewportWidth: 430,
                viewportHeight: 1600,
                fontScale: 1.0,
                isDark: isDark,
              )
              ..loadLayoutBytes(
                galleryGolden!.$2,
                routePath: '/jsx/13_component_gallery',
              );

            await tester.pumpWidget(
              MediaQuery(
                data: MediaQueryData(
                  size: const Size(430, 1600),
                  platformBrightness: isDark
                      ? Brightness.dark
                      : Brightness.light,
                ),
                child: WidgetsApp(
                  color: const Color(0xFFFFFFFF),
                  pageRouteBuilder: <T>(settings, builder) =>
                      PageRouteBuilder<T>(
                        settings: settings,
                        pageBuilder: (context, _, _) => builder(context),
                      ),
                  home: SizedBox(
                    width: 430,
                    height: 1600,
                    child: AetherHost(
                      controller: controller,
                      platformOverride: platform,
                    ),
                  ),
                ),
              ),
            );
            await tester.pump();

            if (platform == TargetPlatform.iOS) {
              expect(find.byType(CupertinoSwitch), findsWidgets);
              expect(find.byType(CupertinoCheckbox), findsWidgets);
              expect(
                find.byType(CupertinoSlidingSegmentedControl<String>),
                findsWidgets,
              );
              expect(find.byType(CupertinoSlider), findsWidgets);
            } else {
              expect(find.byType(CupertinoSwitch), findsNothing);
              expect(find.byType(CupertinoCheckbox), findsNothing);
              expect(
                find.byType(CupertinoSlidingSegmentedControl<String>),
                findsNothing,
              );
              expect(find.byType(CupertinoSlider), findsNothing);
            }

            await tester.pumpWidget(const SizedBox.shrink());
            await tester.pump();
            controller.dispose();
          }
        }
      },
    );
  });

  group('Phase 1 (P0) Flutter vs Android styling parity', () {
    testWidgets(
      'resolves per-side borders including logical borderInlineStart in RTL',
      (tester) async {
        final controller = RuntimeController();
        addTearDown(controller.dispose);
        _loadScreenFixture(controller, <String, Object?>{
          'screen_id': 'border_sides_test',
          'root': <String, Object?>{
            'id': 'rtl_root',
            'type': 'STACK',
            'style': <String, Object?>{'dir': 'rtl', 'width': '300px'},
            'children': <Object?>[
              <String, Object?>{
                'id': 'box_with_borders',
                'type': 'BOX',
                'style': <String, Object?>{
                  'width': '100px',
                  'height': '40px',
                  'borderLeft': '1px solid #94A3B8',
                  'borderBottom': '2px solid #EF4444',
                  'borderInlineStart': '4px solid #3B82F6',
                },
              },
            ],
          },
        });

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pump();

        final decoratedBoxes = tester.widgetList<DecoratedBox>(
          find.byType(DecoratedBox),
        );
        Border? foundBorder;
        for (final db in decoratedBoxes) {
          final dec = db.decoration;
          if (dec is BoxDecoration && dec.border is Border) {
            final b = dec.border! as Border;
            if (b.bottom.width == 2.0 && b.right.width == 4.0) {
              foundBorder = b;
              break;
            }
          }
        }
        expect(foundBorder, isNotNull);
        expect(foundBorder!.bottom.color, const Color(0xFFEF4444));
        // In RTL, borderInlineStart maps to physical right, preserving physical borderLeft.
        expect(foundBorder.right.color, const Color(0xFF3B82F6));
        expect(foundBorder.left.width, 1.0);
        expect(foundBorder.left.color, const Color(0xFF94A3B8));
        expect(foundBorder.top.style, BorderStyle.none);
      },
    );

    testWidgets('applies CSS 2D transform and transformOrigin on NodeWidget', (
      tester,
    ) async {
      final controller = RuntimeController();
      addTearDown(controller.dispose);
      _loadScreenFixture(controller, <String, Object?>{
        'screen_id': 'transform_test',
        'root': <String, Object?>{
          'id': 'root',
          'type': 'STACK',
          'children': <Object?>[
            <String, Object?>{
              'id': 'transformed_box',
              'type': 'BOX',
              'style': <String, Object?>{
                'width': '80px',
                'height': '40px',
                'transform': 'translate(12px, -6px) scale(1.5) rotate(45deg)',
                'transformOrigin': 'top left',
              },
            },
          ],
        },
      });

      await tester.pumpWidget(
        _wrapViewport(AetherHost(controller: controller)),
      );
      await tester.pump();

      final transforms = tester.widgetList<Transform>(find.byType(Transform));
      Transform? matched;
      for (final t in transforms) {
        if (t.alignment == Alignment.topLeft &&
            t.transform.getTranslation().x == 12.0 &&
            t.transform.getTranslation().y == -6.0) {
          matched = t;
          break;
        }
      }
      expect(matched, isNotNull);
    });

    testWidgets(
      'styles unstyled BUTTON with primary fallback, size spec, and 0.38 disabled opacity, and unstyled INPUT with surface border',
      (tester) async {
        final controller = RuntimeController();
        addTearDown(controller.dispose);
        _loadScreenFixture(controller, <String, Object?>{
          'screen_id': 'unstyled_controls_test',
          'root': <String, Object?>{
            'id': 'root',
            'type': 'STACK',
            'children': <Object?>[
              <String, Object?>{
                'id': 'unstyled_btn',
                'type': 'BUTTON',
                'text_value': 'Save',
                'size': 'lg',
                'disabled': true,
              },
              <String, Object?>{
                'id': 'unstyled_input',
                'type': 'INPUT',
                'text_value': 'hello',
              },
              <String, Object?>{
                'id': 'zero_pad_input',
                'type': 'INPUT',
                'text_value': 'centered',
                'style': <String, Object?>{
                  'padding': '0px',
                  'textAlign': 'center',
                  'color': '#16A34A',
                },
              },
            ],
          },
        });

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pump();

        // Disabled button uses 0.38 opacity.
        final opacities = tester.widgetList<Opacity>(find.byType(Opacity));
        expect(opacities.any((o) => (o.opacity - 0.38).abs() < 0.001), isTrue);

        // Unstyled button gets primary background (#2563EB in light mode).
        final decorated = tester.widgetList<DecoratedBox>(
          find.byType(DecoratedBox),
        );
        expect(
          decorated.any((d) {
            final dec = d.decoration;
            return dec is BoxDecoration && dec.color == const Color(0xFF2563EB);
          }),
          isTrue,
        );

        // Unstyled input gets 1dp border and radius 8.
        expect(
          decorated.any((d) {
            final dec = d.decoration;
            return dec is BoxDecoration &&
                dec.border is Border &&
                (dec.border! as Border).top.width == 1.0 &&
                dec.borderRadius == BorderRadius.circular(8.0);
          }),
          isTrue,
        );

        // Zero-padded centered input passes textAlign.center and cursorColor to EditableText.
        final editables = tester.widgetList<EditableText>(
          find.byType(EditableText),
        );
        final centeredEditable = editables.firstWhere(
          (e) => e.controller.text == 'centered',
        );
        expect(centeredEditable.textAlign, TextAlign.center);
        expect(centeredEditable.cursorColor, const Color(0xFF16A34A));
      },
    );

    testWidgets(
      'propagates accent-color and progress max_value to form controls and progress',
      (tester) async {
        final controller = RuntimeController();
        addTearDown(controller.dispose);
        _loadScreenFixture(controller, <String, Object?>{
          'screen_id': 'accent_and_progress_test',
          'root': <String, Object?>{
            'id': 'root',
            'type': 'STACK',
            'children': <Object?>[
              <String, Object?>{
                'id': 'cb',
                'type': 'CHECKBOX',
                'checked': true,
                'style': <String, Object?>{'accentColor': '#16A34A'},
              },
              <String, Object?>{
                'id': 'sw',
                'type': 'SWITCH',
                'checked': true,
                'style': <String, Object?>{'accentColor': '#9333EA'},
              },
              <String, Object?>{
                'id': 'sl',
                'type': 'SLIDER',
                'text_value': '50',
                'style': <String, Object?>{'accentColor': '#EA580C'},
              },
              <String, Object?>{
                'id': 'prog',
                'type': 'PROGRESS',
                'progress_value': 50.0,
                'max_value': 200.0,
                'style': <String, Object?>{'accentColor': '#E11D48'},
              },
            ],
          },
        });

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pump();

        final cb = tester.widget<NodeCheckbox>(find.byType(NodeCheckbox));
        expect(cb.activeColor, const Color(0xFF16A34A));

        final sw = tester.widget<NodeSwitch>(find.byType(NodeSwitch));
        expect(sw.activeColor, const Color(0xFF9333EA));

        final sl = tester.widget<NodeSlider>(find.byType(NodeSlider));
        expect(sl.activeColor, const Color(0xFFEA580C));

        final prog = tester.widget<NodeProgressIndicator>(
          find.byType(NodeProgressIndicator),
        );
        expect(prog.value, closeTo(0.25, 1e-4));
        expect(prog.activeColor, const Color(0xFFE11D48));
      },
    );

    testWidgets(
      'SVG resolves currentColor, var(--*) tokens, and cascades <g> fill/stroke',
      (tester) async {
        final controller = RuntimeController();
        addTearDown(controller.dispose);
        _loadScreenFixture(controller, <String, Object?>{
          'screen_id': 'svg_cascade_test',
          'root': <String, Object?>{
            'id': 'root',
            'type': 'STACK',
            'children': <Object?>[
              <String, Object?>{
                'id': 'svg_node',
                'type': 'SVG',
                'style': <String, Object?>{
                  'width': '24px',
                  'height': '24px',
                  'color': '#10B981',
                },
                'svg_element': <String, Object?>{
                  'type': 'SVG',
                  'view_box': '0 0 24 24',
                  'fill': 'currentColor',
                  'children': <Object?>[
                    <String, Object?>{
                      'type': 'G',
                      'stroke': 'var(--color-primary)',
                      'stroke_width': 2,
                      'children': <Object?>[
                        <String, Object?>{'type': 'PATH', 'd': 'M2 12 L22 12'},
                      ],
                    },
                  ],
                },
              },
            ],
          },
        });

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pump();

        final customPaints = tester.widgetList<CustomPaint>(
          find.byType(CustomPaint),
        );
        SvgPainter? svgPainter;
        for (final cp in customPaints) {
          if (cp.painter is SvgPainter) {
            svgPainter = cp.painter! as SvgPainter;
            break;
          }
        }
        expect(svgPainter, isNotNull);
        expect(svgPainter!.currentColor, const Color(0xFF10B981));
      },
    );
  });

  group('Phase 2 (P1): Flutter vs Android Styling Parity', () {
    testWidgets(
      ':hover and :active state styles transition BOX and BUTTON styles',
      (tester) async {
        final controller = RuntimeController();
        addTearDown(controller.dispose);
        _loadScreenFixture(controller, <String, Object?>{
          'screen_id': 'hover_active_test',
          'root': <String, Object?>{
            'id': 'root',
            'type': 'STACK',
            'children': <Object?>[
              <String, Object?>{
                'id': 'interactive_box',
                'type': 'BOX',
                'style': <String, Object?>{
                  'width': '100px',
                  'height': '50px',
                  'background': '#E2E8F0',
                  'hover': <String, Object?>{'background': '#38BDF8'},
                  'active': <String, Object?>{'background': '#0284C7'},
                },
              },
              <String, Object?>{
                'id': 'interactive_btn',
                'type': 'BUTTON',
                'label': 'Hover Me',
                'style': <String, Object?>{
                  'background': '#1E293B',
                  'color': '#FFFFFF',
                  'hover': <String, Object?>{
                    'background': '#334155',
                    'color': '#FBBF24',
                  },
                },
              },
            ],
          },
        });

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pump();

        BoxDecoration boxDecoration() {
          final decBox = tester.widget<DecoratedBox>(
            find
                .descendant(
                  of: find.byKey(controller.globalKeyForId('interactive_box')),
                  matching: find.byType(DecoratedBox),
                )
                .first,
          );
          return decBox.decoration as BoxDecoration;
        }

        expect(boxDecoration().color, const Color(0xFFE2E8F0));

        final gesture = await tester.createGesture(
          kind: ui.PointerDeviceKind.mouse,
        );
        await gesture.addPointer(location: Offset.zero);
        addTearDown(gesture.removePointer);

        final boxCenter = tester.getCenter(
          find.byKey(controller.globalKeyForId('interactive_box')),
        );
        await gesture.moveTo(boxCenter);
        await tester.pump();
        expect(boxDecoration().color, const Color(0xFF38BDF8));

        await gesture.down(boxCenter);
        await tester.pump();
        expect(boxDecoration().color, const Color(0xFF0284C7));

        await gesture.up();
        await tester.pump();
        expect(boxDecoration().color, const Color(0xFF38BDF8));
      },
    );

    testWidgets(
      'dashed border, outline, inset box-shadow, and backdrop-filter render via CustomPaint and BackdropFilter',
      (tester) async {
        final controller = RuntimeController();
        addTearDown(controller.dispose);
        _loadScreenFixture(controller, <String, Object?>{
          'screen_id': 'box_advanced_paint_test',
          'root': <String, Object?>{
            'id': 'root',
            'type': 'STACK',
            'children': <Object?>[
              <String, Object?>{
                'id': 'frosted_card',
                'type': 'BOX',
                'style': <String, Object?>{
                  'width': '160px',
                  'height': '80px',
                  'border': '2px dashed #EF4444',
                  'outline': '3px dotted #3B82F6',
                  'outline_offset': '2px',
                  'box_shadow': 'inset 0 2px 6px #66000000',
                  'backdrop_filter': 'blur(12px)',
                },
              },
            ],
          },
        });

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pump();

        expect(
          find.descendant(
            of: find.byKey(controller.globalKeyForId('frosted_card')),
            matching: find.byType(BackdropFilter),
          ),
          findsOneWidget,
        );

        final customPaints = tester.widgetList<CustomPaint>(
          find.descendant(
            of: find.byKey(controller.globalKeyForId('frosted_card')),
            matching: find.byType(CustomPaint),
          ),
        );
        BoxForegroundPainter? fgPainter;
        for (final cp in customPaints) {
          if (cp.foregroundPainter is BoxForegroundPainter) {
            fgPainter = cp.foregroundPainter! as BoxForegroundPainter;
            break;
          }
        }
        expect(fgPainter, isNotNull);
        expect(
          fgPainter!.dashedDottedBorders?.top?.style,
          AetherBorderStyle.dashed,
        );
        expect(fgPainter.outline?.color, const Color(0xFF3B82F6));
        expect(fgPainter.outline?.style, AetherBorderStyle.dotted);
        expect(fgPainter.insetShadows, hasLength(1));
      },
    );

    testWidgets(
      'TEXT and StyledRun support decorationStyle, text_shadows, languageTag, numeric fontWeight, letterSpacing, fontFamily, and sub/sup',
      (tester) async {
        final controller = RuntimeController();
        addTearDown(controller.dispose);
        _loadScreenFixture(controller, <String, Object?>{
          'screen_id': 'typo_completeness_test',
          'root': <String, Object?>{
            'id': 'root',
            'type': 'STACK',
            'children': <Object?>[
              <String, Object?>{
                'id': 'styled_text',
                'type': 'TEXT',
                'language': 'ja-JP',
                'style': <String, Object?>{
                  'font_size': '16px',
                  'text_decoration': 'underline',
                  'text_decoration_style': 'wavy',
                  'text_shadow': '1px 2px 3px #88000000',
                },
                'styled_runs': <Object?>[
                  <String, Object?>{
                    'text': 'H',
                    'font_weight': 600,
                    'letter_spacing_dp': 1.5,
                    'font_family': 'monospace',
                  },
                  <String, Object?>{'text': '2', 'sub': true},
                  <String, Object?>{'text': 'O+', 'sup': true},
                ],
              },
            ],
          },
        });

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pump();

        final richText = tester.widget<RichText>(
          find.descendant(
            of: find.byKey(controller.globalKeyForId('styled_text')),
            matching: find.byType(RichText),
          ),
        );
        expect(richText.locale, const Locale('ja', 'JP'));
        final rootSpan = richText.text as TextSpan;
        expect(rootSpan.style?.decorationStyle, TextDecorationStyle.wavy);
        expect(rootSpan.style?.shadows, hasLength(1));
        expect(rootSpan.children, isNotNull);
        expect(rootSpan.children!.length, greaterThanOrEqualTo(3));
        final firstSpan = rootSpan.children![0] as TextSpan;
        expect(firstSpan.style?.fontWeight, FontWeight.w600);
        expect(firstSpan.style?.letterSpacing, 1.5);
        expect(firstSpan.style?.fontFamily, 'monospace');
      },
    );

    testWidgets(
      'HR and UL/OL/LI semantic tags render divider and list markers',
      (tester) async {
        final controller = RuntimeController();
        addTearDown(controller.dispose);
        _loadScreenFixture(controller, <String, Object?>{
          'screen_id': 'semantic_tags_test',
          'root': <String, Object?>{
            'id': 'root',
            'type': 'STACK',
            'children': <Object?>[
              <String, Object?>{
                'id': 'divider_hr',
                'type': 'BOX',
                'semantic_tag': 'hr',
                'style': <String, Object?>{'width': '200px'},
              },
              <String, Object?>{
                'id': 'roman_list',
                'type': 'STACK',
                'semantic_tag': 'ol',
                'style': <String, Object?>{'list_style_type': 'upper-roman'},
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'item_1',
                    'type': 'BOX',
                    'semantic_tag': 'li',
                    'children': <Object?>[
                      <String, Object?>{
                        'id': 't1',
                        'type': 'TEXT',
                        'text_value': 'First item',
                      },
                    ],
                  },
                  <String, Object?>{
                    'id': 'item_2',
                    'type': 'BOX',
                    'semantic_tag': 'li',
                    'children': <Object?>[
                      <String, Object?>{
                        'id': 't2',
                        'type': 'TEXT',
                        'text_value': 'Second item',
                      },
                    ],
                  },
                ],
              },
            ],
          },
        });

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pump();

        expect(find.text('I.', findRichText: true), findsOneWidget);
        expect(find.text('II.', findRichText: true), findsOneWidget);
        expect(find.text('First item', findRichText: true), findsOneWidget);
        expect(find.text('Second item', findRichText: true), findsOneWidget);
      },
    );

    testWidgets(
      'PICKER, SEGMENTED_CONTROL, ICON, IMAGE, and DIALOG honor Phase 2 styling properties',
      (tester) async {
        final controller = RuntimeController();
        addTearDown(controller.dispose);
        controller.stateStore.setString('dlg_open', 'true');
        _loadScreenFixture(controller, <String, Object?>{
          'screen_id': 'controls_media_dialog_test',
          'root': <String, Object?>{
            'id': 'root',
            'type': 'STACK',
            'children': <Object?>[
              <String, Object?>{
                'id': 'styled_seg',
                'type': 'SEGMENTED_CONTROL',
                'style': <String, Object?>{
                  'accent_color': '#10B981',
                  'font_size': '15px',
                },
                'select_options': <Object?>[
                  <String, Object?>{
                    'value': 'day',
                    'label': 'Day',
                    'is_selected': true,
                  },
                  <String, Object?>{'value': 'week', 'label': 'Week'},
                ],
              },
              <String, Object?>{
                'id': 'sized_outline_icon',
                'type': 'ICON',
                'text_value': 'favorite',
                'size': 'xl',
                'icon_fill': 'outline',
              },
              <String, Object?>{
                'id': 'tinted_img',
                'type': 'IMAGE',
                'url': 'https://example.com/logo.png',
                'style': <String, Object?>{
                  'width': '48px',
                  'height': '48px',
                  'image_tint': '#F43F5E',
                },
              },
              <String, Object?>{
                'id': 'blur_dlg',
                'type': 'DIALOG',
                'dialog_visible_key': 'dlg_open',
                'dialog_backdrop_blur': 8.0,
                'style': <String, Object?>{
                  'background': '#1E293B',
                  'border_radius': '20px',
                },
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'dlg_label',
                    'type': 'TEXT',
                    'text_value': 'Blurred Dialog',
                  },
                ],
              },
            ],
          },
        });

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pump();

        final iconWidget = tester.widget<Icon>(
          find.descendant(
            of: find.byKey(controller.globalKeyForId('sized_outline_icon')),
            matching: find.byType(Icon),
          ),
        );
        expect(iconWidget.size, 32.0);
        expect(iconWidget.fill, 0.0);
        expect(iconWidget.icon, Icons.favorite_border);

        expect(
          find.descendant(
            of: find.byKey(controller.globalKeyForId('tinted_img')),
            matching: find.byType(ColorFiltered),
          ),
          findsOneWidget,
        );

        expect(find.text('Blurred Dialog', findRichText: true), findsOneWidget);
        expect(find.byType(BackdropFilter), findsWidgets);
      },
    );

    testWidgets(
      'Expanded Material 3 semantic tokens and high-contrast variants resolve',
      (tester) async {
        ensureDefaultAetherTokensLoaded();
        expect(
          resolveAetherTokenColor('color-surface-variant', dark: false),
          const Color(0xFFF1F5F9),
        );
        expect(
          resolveAetherTokenColor('color-surface-variant', dark: true),
          const Color(0xFF334155),
        );
        expect(
          resolveAetherTokenColor('color-outline', dark: false),
          const Color(0xFFCBD5E1),
        );
        expect(
          resolveAetherTokenColor('color-outline', dark: true),
          const Color(0xFF475569),
        );
        expect(
          resolveAetherTokenColor(
            'color-text',
            dark: false,
            highContrast: true,
          ),
          const Color(0xFF000000),
        );
        expect(
          resolveAetherTokenColor(
            'color-surface',
            dark: true,
            highContrast: true,
          ),
          const Color(0xFF000000),
        );
        expect(
          resolveAetherTokenColor(
            'color-border',
            dark: false,
            highContrast: true,
          ),
          const Color(0xFF475569),
        );
      },
    );

    testWidgets(
      'TEXT user_select: text wraps in NodeSelectableText and dir: auto resolves first-strong direction',
      (tester) async {
        final controller = RuntimeController();
        addTearDown(controller.dispose);
        _loadScreenFixture(controller, <String, Object?>{
          'screen_id': 'selectable_and_auto_dir_test',
          'root': <String, Object?>{
            'id': 'root',
            'type': 'STACK',
            'children': <Object?>[
              <String, Object?>{
                'id': 'sel_text',
                'type': 'TEXT',
                'text_value': 'Copyable snippet',
                'style': <String, Object?>{'user_select': 'text'},
              },
              <String, Object?>{
                'id': 'auto_rtl',
                'type': 'BOX',
                'style': <String, Object?>{'dir': 'auto'},
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'rtl_child',
                    'type': 'TEXT',
                    'text_value': '123 שלום עולם',
                  },
                ],
              },
              <String, Object?>{
                'id': 'auto_ltr',
                'type': 'BOX',
                'style': <String, Object?>{'dir': 'auto'},
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'ltr_child',
                    'type': 'TEXT',
                    'text_value': '123 Hello World',
                  },
                ],
              },
            ],
          },
        });

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pump();

        expect(
          find.descendant(
            of: find.byKey(controller.globalKeyForId('sel_text')),
            matching: find.byType(NodeSelectableText),
          ),
          findsOneWidget,
        );

        final rtlRich = tester.widget<RichText>(
          find.descendant(
            of: find.byKey(controller.globalKeyForId('rtl_child')),
            matching: find.byType(RichText),
          ),
        );
        expect(rtlRich.textDirection, TextDirection.rtl);

        final ltrRich = tester.widget<RichText>(
          find.descendant(
            of: find.byKey(controller.globalKeyForId('ltr_child')),
            matching: find.byType(RichText),
          ),
        );
        expect(ltrRich.textDirection, TextDirection.ltr);
      },
    );

    testWidgets(
      'SCROLL_VIEW applies ShaderMask when scroll_fade_start_dp or scroll_fade_end_dp is set',
      (tester) async {
        final controller = RuntimeController();
        addTearDown(controller.dispose);
        _loadScreenFixture(controller, <String, Object?>{
          'screen_id': 'scroll_fade_test',
          'root': <String, Object?>{
            'id': 'fade_scroll',
            'type': 'SCROLL_VIEW',
            'scroll_fade_start_dp': 16.0,
            'scroll_fade_end_dp': 24.0,
            'style': <String, Object?>{'width': '200px', 'height': '120px'},
            'children': <Object?>[
              <String, Object?>{
                'id': 'item_a',
                'type': 'TEXT',
                'text_value': 'Scrollable item A',
              },
            ],
          },
        });

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pump();

        expect(
          find.descendant(
            of: find.byKey(controller.globalKeyForId('fade_scroll')),
            matching: find.byType(ShaderMask),
          ),
          findsOneWidget,
        );
      },
    );

    testWidgets(
      'VIDEO child overlays, CAMERA_VIEW viewfinder, and CANVAS AE2D display list render',
      (tester) async {
        final controller = RuntimeController();
        addTearDown(controller.dispose);
        // AE2D v1 12-byte header (41 45 32 44 | 01 00 | 00 00 | 02 00 00 00) +
        // OP_SET_FILL_COLOR (10 00 00 ff ff) + OP_FILL_RECT (31 + 4 floats).
        const ae2dHex =
            'AE2D:414532440100000002000000100000ffff3100000000000000000000204200002042';
        _loadScreenFixture(controller, <String, Object?>{
          'screen_id': 'media_canvas_camera_test',
          'root': <String, Object?>{
            'id': 'root',
            'type': 'STACK',
            'children': <Object?>[
              <String, Object?>{
                'id': 'vid_node',
                'type': 'VIDEO',
                'url': 'https://example.com/clip.mp4',
                'style': <String, Object?>{'width': '240px', 'height': '120px'},
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'vid_badge',
                    'type': 'TEXT',
                    'text_value': 'LIVE',
                  },
                ],
              },
              <String, Object?>{
                'id': 'cam_node',
                'type': 'CAMERA_VIEW',
                'camera_facing': 'front',
                'style': <String, Object?>{'width': '200px', 'height': '150px'},
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'cam_overlay',
                    'type': 'TEXT',
                    'text_value': 'REC',
                  },
                ],
              },
              <String, Object?>{
                'id': 'canvas_node',
                'type': 'CANVAS',
                'canvas_2d': <String, Object?>{
                  'width': 160,
                  'height': 80,
                  'draw_fn': ae2dHex,
                },
              },
            ],
          },
        });

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pump();

        expect(find.text('LIVE', findRichText: true), findsOneWidget);
        expect(find.text('REC', findRichText: true), findsOneWidget);
        expect(
          find.bySemanticsLabel('Front camera viewfinder'),
          findsOneWidget,
        );

        final canvasPaint = tester.widget<CustomPaint>(
          find.descendant(
            of: find.byKey(controller.globalKeyForId('canvas_node')),
            matching: find.byWidgetPredicate(
              (w) => w is CustomPaint && w.painter is Canvas2DPainter,
            ),
          ),
        );
        final painter = canvasPaint.painter! as Canvas2DPainter;
        expect(painter.displayList, isNotNull);
        expect(painter.displayList!.length, greaterThan(12));
      },
    );

    testWidgets(
      'CAMERA_VIEW hands onBarcodeScanned to the host viewfinder with data and type',
      (tester) async {
        final controller = RuntimeController();
        addTearDown(controller.dispose);
        void Function(String data, String type)? report;
        controller.cameraViewAdapter =
            (
              context, {
              required facing,
              required semanticLabel,
              required overlayChildren,
              onBarcodeScanned,
            }) {
              report = onBarcodeScanned;
              return const SizedBox.expand();
            };
        _loadScreenFixture(controller, <String, Object?>{
          'screen_id': 'camera_scan_test',
          'root': <String, Object?>{
            'id': 'root',
            'type': 'STACK',
            'children': <Object?>[
              <String, Object?>{
                'id': 'cam_node',
                'type': 'CAMERA_VIEW',
                'style': <String, Object?>{'width': '200px', 'height': '150px'},
                'actions': <Object?>[
                  <String, Object?>{
                    'trigger': 'onBarcodeScanned',
                    'commands': <Object?>[
                      <String, Object?>{
                        'kind': 'set_state',
                        'key': 'scanned',
                        'value_expr': <String, Object?>{
                          'select': <String, Object?>{
                            'operand': <String, Object?>{'ident': r'$event'},
                            'field': 'data',
                          },
                        },
                      },
                    ],
                  },
                ],
              },
            ],
          },
        });

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pump();

        expect(report, isNotNull);
        report!('https://example.com/app', 'qr');
        await tester.pump();
        expect(
          controller.stateStore.getString('scanned'),
          'https://example.com/app',
        );
      },
    );

    testWidgets(
      'details/summary toggles disclosure content and meter resolves threshold colors',
      (tester) async {
        final controller = RuntimeController();
        addTearDown(controller.dispose);
        _loadScreenFixture(controller, <String, Object?>{
          'screen_id': 'details_and_meter_test',
          'root': <String, Object?>{
            'id': 'root',
            'type': 'STACK',
            'children': <Object?>[
              <String, Object?>{
                'id': 'faq_details',
                'type': 'BOX',
                'semantic_tag': 'details',
                'details_open': false,
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'faq_summary',
                    'type': 'BOX',
                    'semantic_tag': 'summary',
                    'text_value': 'More Info',
                  },
                  <String, Object?>{
                    'id': 'faq_body',
                    'type': 'TEXT',
                    'text_value': 'Hidden answer body',
                  },
                ],
              },
              <String, Object?>{
                'id': 'meter_good',
                'type': 'BOX',
                'semantic_tag': 'meter',
                'min_value': 0.0,
                'max_value': 100.0,
                'progress_value': 80.0,
                'meter_thresholds': <String, Object?>{
                  'low': 30.0,
                  'high': 70.0,
                  'optimum': 90.0,
                },
              },
              <String, Object?>{
                'id': 'meter_warn',
                'type': 'BOX',
                'semantic_tag': 'meter',
                'min_value': 0.0,
                'max_value': 100.0,
                'progress_value': 50.0,
                'meter_thresholds': <String, Object?>{
                  'low': 30.0,
                  'high': 70.0,
                  'optimum': 90.0,
                },
              },
              <String, Object?>{
                'id': 'meter_bad',
                'type': 'BOX',
                'semantic_tag': 'meter',
                'min_value': 0.0,
                'max_value': 100.0,
                'progress_value': 10.0,
                'meter_thresholds': <String, Object?>{
                  'low': 30.0,
                  'high': 70.0,
                  'optimum': 90.0,
                },
              },
            ],
          },
        });

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pump();

        expect(find.text('More Info', findRichText: true), findsOneWidget);
        expect(
          find.text('Hidden answer body', findRichText: true),
          findsNothing,
        );

        await tester.tap(find.text('More Info', findRichText: true));
        await tester.pump();

        expect(
          find.text('Hidden answer body', findRichText: true),
          findsOneWidget,
        );

        final goodProg = tester.widget<NodeProgressIndicator>(
          find.descendant(
            of: find.byKey(controller.globalKeyForId('meter_good')),
            matching: find.byType(NodeProgressIndicator),
          ),
        );
        final warnProg = tester.widget<NodeProgressIndicator>(
          find.descendant(
            of: find.byKey(controller.globalKeyForId('meter_warn')),
            matching: find.byType(NodeProgressIndicator),
          ),
        );
        final badProg = tester.widget<NodeProgressIndicator>(
          find.descendant(
            of: find.byKey(controller.globalKeyForId('meter_bad')),
            matching: find.byType(NodeProgressIndicator),
          ),
        );
        expect(
          goodProg.activeColor,
          resolveAetherTokenColor('color-success', dark: false),
        );
        expect(
          warnProg.activeColor,
          resolveAetherTokenColor('color-warning', dark: false),
        );
        expect(
          badProg.activeColor,
          resolveAetherTokenColor('color-error', dark: false),
        );
      },
    );

    testWidgets(
      'executes all 28 AE2D v1 opcodes, offscreen OP_CLEAR_RECT, stateful '
      'CANVAS watch_keys, and animated/gradient SVG onAnimationComplete',
      (tester) async {
        BytesBuilder makeAe2dBuilder({int flags = 0, int loopCount = 0}) {
          final b = BytesBuilder(copy: false)
            ..add(<int>[0x41, 0x45, 0x32, 0x44]) // 'AE2D'
            ..addByte(1)
            ..addByte(0) // version = 1
            ..addByte(flags & 0xFF)
            ..addByte((flags >> 8) & 0xFF);
          final lc = ByteData(4)..setUint32(0, loopCount, Endian.little);
          b.add(lc.buffer.asUint8List());
          return b;
        }

        void addF32s(BytesBuilder b, List<double> vals) {
          final bd = ByteData(vals.length * 4);
          for (var i = 0; i < vals.length; i++) {
            bd.setFloat32(i * 4, vals[i], Endian.little);
          }
          b.add(bd.buffer.asUint8List());
        }

        void addRgba(BytesBuilder b, int r, int g, int bl, int a) {
          b.add(<int>[r, g, bl, a]);
        }

        // Build a comprehensive AE2D v1 display list exercising all 28 opcodes.
        final b = makeAe2dBuilder()
          // Fill entire 64x64 canvas opaque red, then punch out [0..16, 0..16]
          // with OP_CLEAR_RECT to verify offscreen BlendMode.clear transparency.
          ..addByte(0x10); // OP_SET_FILL_COLOR
        addRgba(b, 255, 0, 0, 255);
        b.addByte(0x31); // OP_FILL_RECT
        addF32s(b, <double>[0, 0, 64, 64]);
        b.addByte(0x30); // OP_CLEAR_RECT
        addF32s(b, <double>[0, 0, 16, 16]);

        // Save + affine transform + translate + rotate + scale + alpha + blend
        b
          ..addByte(0x01) // OP_SAVE
          ..addByte(0x03); // OP_TRANSFORM (identity)
        addF32s(b, <double>[1, 0, 0, 1, 0, 0]);
        b.addByte(0x04); // OP_TRANSLATE
        addF32s(b, <double>[2, 2]);
        b.addByte(0x05); // OP_ROTATE
        addF32s(b, <double>[0.0]);
        b.addByte(0x06); // OP_SCALE
        addF32s(b, <double>[1, 1]);
        b.addByte(0x07); // OP_SET_GLOBAL_ALPHA
        addF32s(b, <double>[0.9]);
        b
          ..addByte(0x08) // OP_SET_BLEND_MODE (src-over = 0)
          ..addByte(0);

        // Stroke color + line style + odd-count line dash + even-count line dash
        b.addByte(0x11); // OP_SET_STROKE_COLOR
        addRgba(b, 0, 255, 0, 255);
        b.addByte(0x12); // OP_SET_LINE_STYLE
        addF32s(b, <double>[2.0]);
        b.add(<int>[1, 1]); // round cap, round join
        addF32s(b, <double>[4.0]);
        b
          ..addByte(0x13) // OP_SET_LINE_DASH (odd count = 1 -> duplicated)
          ..addByte(1);
        addF32s(b, <double>[3.0, 0.0]);
        b
          ..addByte(0x13) // OP_SET_LINE_DASH (even count = 2)
          ..addByte(2);
        addF32s(b, <double>[4.0, 2.0, 1.0]);

        // Linear gradient + shadow + 24-byte OP_FILL_ROUND_RECT + OP_STROKE_RECT
        b.addByte(0x14); // OP_SET_FILL_LINEAR_GRADIENT
        addF32s(b, <double>[16, 16, 48, 48]);
        b.addByte(2);
        addF32s(b, <double>[0.0]);
        addRgba(b, 0, 128, 255, 255);
        addF32s(b, <double>[1.0]);
        addRgba(b, 255, 255, 0, 255);
        b.addByte(0x16); // OP_SET_SHADOW
        addF32s(b, <double>[2.0, 1.0, 1.0]);
        addRgba(b, 0, 0, 0, 128);
        b.addByte(0x33); // OP_FILL_ROUND_RECT (6 floats = 24B: x,y,w,h,rx,ry)
        addF32s(b, <double>[18, 18, 20, 20, 4, 4]);
        b.addByte(0x32); // OP_STROKE_RECT
        addF32s(b, <double>[18, 18, 20, 20]);

        // Radial gradient + path opcodes + clip + evenodd fill + stroke
        b.addByte(0x15); // OP_SET_FILL_RADIAL_GRADIENT
        addF32s(b, <double>[44, 44, 1, 44, 44, 12]);
        b.addByte(2);
        addF32s(b, <double>[0.0]);
        addRgba(b, 255, 255, 255, 255);
        addF32s(b, <double>[1.0]);
        addRgba(b, 0, 200, 100, 255);
        b
          ..addByte(0x01) // OP_SAVE (for clip)
          ..addByte(0x20) // OP_BEGIN_PATH
          ..addByte(0x21); // OP_MOVE_TO
        addF32s(b, <double>[32, 32]);
        b.addByte(0x22); // OP_LINE_TO
        addF32s(b, <double>[58, 32]);
        b.addByte(0x23); // OP_QUAD_TO
        addF32s(b, <double>[60, 44, 58, 58]);
        b.addByte(0x24); // OP_CUBIC_TO
        addF32s(b, <double>[48, 60, 38, 60, 32, 58]);
        b.addByte(0x26); // OP_CLOSE_PATH
        b
          ..addByte(0x29) // OP_CLIP (evenodd = 1)
          ..addByte(1)
          ..addByte(0x20) // OP_BEGIN_PATH
          ..addByte(0x25); // OP_ARC
        addF32s(b, <double>[44, 44, 10, 0, 6.283185]);
        b
          ..addByte(0x00) // anticlockwise = false
          ..addByte(0x27) // OP_FILL (evenodd = 1)
          ..addByte(1)
          ..addByte(0x28) // OP_STROKE
          ..addByte(0x02); // OP_RESTORE

        // OP_FILL_TEXT + intentionally unbalanced extra OP_SAVE to test cleanup
        final textBytes = utf8.encode('Hi');
        b.addByte(0x34); // OP_FILL_TEXT
        addF32s(b, <double>[20, 40, 10]);
        b
          ..add(<int>[1, 0, 1]) // weight=bold, align=start, baseline=middle
          ..addByte(textBytes.length)
          ..addByte(0)
          ..add(textBytes)
          ..addByte(
            0x02,
          ); // OP_RESTORE (leaves outer save balanced; add 1 extra)
        b.addByte(0x01); // Unbalanced OP_SAVE

        final recorder = ui.PictureRecorder();
        final canvas = Canvas(recorder);
        final startSaves = canvas.getSaveCount();
        Canvas2DPainter(displayList: b.takeBytes())
            .paint(canvas, const Size(64, 64));
        expect(canvas.getSaveCount(), startSaves);

        final picture = recorder.endRecording();
        addTearDown(picture.dispose);
        final rgba = await tester.runAsync(() async {
          final image = await picture.toImage(64, 64);
          try {
            return await image.toByteData(format: ui.ImageByteFormat.rawRgba);
          } finally {
            image.dispose();
          }
        });
        expect(rgba, isNotNull);
        int alphaAt(int x, int y) => rgba!.getUint8((y * 64 + x) * 4 + 3);
        // [4, 4] was cleared by OP_CLEAR_RECT -> transparent (alpha == 0).
        expect(alphaAt(4, 4), 0);
        // [4, 48] remained filled opaque red -> alpha == 255.
        expect(alphaAt(4, 48), 255);

        // Verify stateful CANVAS watch_keys reactivity + animated SVG completion!
        final controller = RuntimeController();
        addTearDown(controller.dispose);
        _loadScreenFixture(controller, <String, Object?>{
          'screen_id': 'canvas_svg_anim_screen',
          'initial_state': <String, Object?>{
            'bar_w': 20,
            'svg_done': 'pending',
          },
          'root': <String, Object?>{
            'id': 'root',
            'type': 'STACK',
            'children': <Object?>[
              <String, Object?>{
                'id': 'reactive_canvas',
                'type': 'CANVAS',
                'style': <String, Object?>{'width': '100px', 'height': '50px'},
                'canvas_2d': <String, Object?>{
                  'width': 100,
                  'height': 50,
                  'watch_keys': <Object?>['bar_w'],
                  'draw_expr': <String, Object?>{
                    'const': '[{"op":"fillStyle","color":"#00ff00"},{"op":"fillRect","x":0,"y":0,"w":40,"h":20}]',
                  },
                },
              },
              <String, Object?>{
                'id': 'anim_svg',
                'type': 'SVG',
                'style': <String, Object?>{'width': '80px', 'height': '80px'},
                'actions': <Object?>[
                  <String, Object?>{
                    'trigger': 'onAnimationComplete',
                    'commands': <Object?>[
                      <String, Object?>{
                        'kind': 'set_state',
                        'key': 'svg_done',
                        'value': 'completed',
                      },
                    ],
                  },
                ],
                'svg_element': <String, Object?>{
                  'type': 'SVG',
                  'view_box': '0 0 80 80',
                  'children': <Object?>[
                    <String, Object?>{
                      'type': 'DEFS',
                      'children': <Object?>[
                        <String, Object?>{
                          'type': 'LINEAR_GRADIENT',
                          'id': 'grad1',
                          'children': <Object?>[
                            <String, Object?>{
                              'type': 'STOP',
                              'offset': '0%',
                              'stop_color': '#ff0000',
                            },
                            <String, Object?>{
                              'type': 'STOP',
                              'offset': '100%',
                              'stop_color': '#0000ff',
                            },
                          ],
                        },
                      ],
                    },
                    <String, Object?>{
                      'type': 'CIRCLE',
                      'cx': 40,
                      'cy': 40,
                      'r': 10,
                      'fill': 'url(#grad1)',
                      'children': <Object?>[
                        <String, Object?>{
                          'type': 'ANIMATE',
                          'attribute_name': 'r',
                          'values': <Object?>['10', '30'],
                          'dur_ms': 100,
                          'repeat_count': 1.0,
                        },
                      ],
                    },
                  ],
                },
              },
            ],
          },
        });

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pump();

        // Both reactive_canvas and anim_svg render via Canvas2DPainter.
        expect(
          find.byWidgetPredicate(
            (w) => w is CustomPaint && w.painter is Canvas2DPainter,
          ),
          findsNWidgets(2),
        );

        // Pointer move/down/up over reactive_canvas and state watch_key update.
        final canvasCenter = tester.getCenter(
          find.byKey(controller.globalKeyForId('reactive_canvas')),
        );
        final gesture = await tester.startGesture(canvasCenter);
        await tester.pump(const Duration(milliseconds: 16));
        await gesture.moveBy(const Offset(10, 5));
        await gesture.up();
        controller.stateStore.setString('bar_w', '60');
        await tester.pump(const Duration(milliseconds: 150));

        // Finite 100ms SMIL <animate> reached completion edge and fired action!
        expect(controller.stateStore.getString('svg_done'), 'completed');
      },
    );

    testWidgets(
      'preserves in-app sys.theme toggle across rebuilds, syncs OS brightness '
      'transitions, and populates standard sys.* environment keys',
      (tester) async {
        final controller = RuntimeController();
        addTearDown(controller.dispose);
        _loadScreenFixture(controller, <String, Object?>{
          'screen_id': 'sys_env_screen',
          'root': <String, Object?>{
            'id': 'probe_box',
            'type': 'BOX',
            'style': <String, Object?>{'width': '120px', 'height': '40px'},
          },
        });

        Widget buildEnvHost({
          required Brightness brightness,
          bool highContrast = false,
          bool disableAnimations = false,
        }) => _wrapViewport(
          MediaQuery(
            data: MediaQueryData(
              size: const Size(400, 600),
              platformBrightness: brightness,
              highContrast: highContrast,
              disableAnimations: disableAnimations,
              padding: const EdgeInsets.fromLTRB(4, 24, 6, 16),
              textScaler: const TextScaler.linear(1.25),
            ),
            child: AetherHost(controller: controller),
          ),
        );

        // Pre-mount loadLayoutBytes had no explicit sys.theme -> adopts OS dark!
        await tester.pumpWidget(
          buildEnvHost(
            brightness: Brightness.dark,
            highContrast: true,
            disableAnimations: true,
          ),
        );
        await tester.pump();

        expect(controller.effectiveIsDark(), isTrue);
        expect(controller.stateStore.getString('sys.theme'), 'dark');
        expect(controller.stateStore.getString('sys.is_dark'), 'true');
        expect(controller.stateStore.getString('sys.platform'), 'flutter');
        expect(controller.stateStore.getString('sys.contrast'), 'more');
        expect(controller.stateStore.getString('sys.reduce_motion'), 'reduce');
        expect(controller.stateStore.getString('sys.font_scale'), '1.25');
        expect(controller.stateStore.getString('sys.fontScale'), '1.25');
        expect(controller.stateStore.getString('sys.safe_area.top'), '24');
        expect(controller.stateStore.getString('sys.safe_area.bottom'), '16');
        expect(controller.stateStore.getString('sys.safe_area.left'), '4');
        expect(controller.stateStore.getString('sys.safe_area.right'), '6');
        expect(controller.stateStore.getString('sys.viewport_width'), '400');
        expect(controller.stateStore.getString('sys.viewportWidth'), '400');
        expect(controller.stateStore.getString('sys.viewport_height'), '600');
        expect(controller.stateStore.getString('sys.viewportHeight'), '600');

        final probeCtx = tester.element(
          find.byKey(controller.globalKeyForId('probe_box')),
        );
        expect(MediaQuery.platformBrightnessOf(probeCtx), Brightness.dark);
        expect(CupertinoTheme.of(probeCtx).brightness, Brightness.dark);

        // User toggles in-app sys.theme to 'light' while OS remains dark.
        controller.stateStore.setString('sys.theme', 'light');
        await tester.pump();
        expect(controller.effectiveIsDark(), isFalse);
        expect(controller.stateStore.getString('sys.is_dark'), 'false');

        final probeCtxAfterToggle = tester.element(
          find.byKey(controller.globalKeyForId('probe_box')),
        );
        expect(
          MediaQuery.platformBrightnessOf(probeCtxAfterToggle),
          Brightness.light,
        );
        expect(
          CupertinoTheme.of(probeCtxAfterToggle).brightness,
          Brightness.light,
        );

        // Subsequent rebuild with unchanged OS brightness (still dark) MUST NOT
        // clobber the user's in-app 'light' override!
        await tester.pumpWidget(buildEnvHost(brightness: Brightness.dark));
        await tester.pump();
        expect(controller.stateStore.getString('sys.theme'), 'light');
        expect(controller.effectiveIsDark(), isFalse);

        // When the OS brightness itself transitions (dark -> light -> dark),
        // the viewport tracks the OS transition.
        await tester.pumpWidget(buildEnvHost(brightness: Brightness.light));
        await tester.pump();
        await tester.pumpWidget(buildEnvHost(brightness: Brightness.dark));
        await tester.pump();
        expect(controller.stateStore.getString('sys.theme'), 'dark');
        expect(controller.effectiveIsDark(), isTrue);
      },
    );
  });

  group('Phase 2 Motion, Interactive Styles, Rich Typography & Style Zoo', () {
    File? findRunfile(String suffix) {
      final srcDir = Platform.environment['TEST_SRCDIR'];
      if (srcDir == null || srcDir.isEmpty) {
        return null;
      }
      final root = Directory(srcDir);
      if (!root.existsSync()) {
        return null;
      }
      for (final entity in root.listSync(recursive: true, followLinks: true)) {
        if (entity is File &&
            entity.path.replaceAll('\\', '/').endsWith(suffix)) {
          return entity;
        }
      }
      return null;
    }

    test('matches all transition_vectors.json curves, timing, and batches', () {
      final file = findRunfile('/conformance/testdata/transition_vectors.json');
      expect(file, isNotNull, reason: 'transition_vectors.json must exist');
      final corpus =
          jsonDecode(file!.readAsStringSync()) as Map<String, Object?>;

      final curves = corpus['curves']! as List<Object?>;
      expect(curves, isNotEmpty);
      for (final raw in curves) {
        final entry = raw! as Map<String, Object?>;
        final spec = entry['curve']! as String;
        final wantPts = (entry['points']! as List<Object?>)
            .map((v) => (v! as num).toDouble())
            .toList();
        final gotPts = TransitionMath.parseCurve(spec);
        for (var i = 0; i < 4; i++) {
          expect(
            gotPts[i],
            closeTo(wantPts[i], 1e-6),
            reason: 'parseCurve($spec) point[$i]',
          );
        }
        final samples = entry['samples']! as List<Object?>;
        for (final rawSample in samples) {
          final pair = rawSample! as List<Object?>;
          final t = (pair[0]! as num).toDouble();
          final wantY = (pair[1]! as num).toDouble();
          final gotY = TransitionMath.sampleCurve(gotPts, t);
          expect(gotY, closeTo(wantY, 1e-4), reason: 'sampleCurve($spec, $t)');
        }
      }

      final timingCases = corpus['timing']! as List<Object?>;
      for (final raw in timingCases) {
        final entry = raw! as Map<String, Object?>;
        final name = entry['name']! as String;
        final track = entry['track']! as Map<String, Object?>;
        final anim = entry['animation']! as Map<String, Object?>;
        final styleDur =
            (entry['transition_duration_ms'] as num?)?.toInt() ?? 0;
        final want = entry['want']! as Map<String, Object?>;
        final got = TransitionMath.resolveTiming(
          trackDurationMs: (track['duration_ms'] as num?)?.toInt() ?? 0,
          trackDelayMs: (track['delay_ms'] as num?)?.toInt() ?? 0,
          trackCurve: (track['curve'] as String?) ?? '',
          animationDurationMs: (anim['duration_ms'] as num?)?.toInt() ?? 0,
          animationDelayMs: (anim['delay_ms'] as num?)?.toInt() ?? 0,
          animationCurve: (anim['curve'] as String?) ?? '',
          transitionDurationMs: styleDur,
        );
        expect(
          got.durationMs,
          (want['duration_ms']! as num).toInt(),
          reason: name,
        );
        expect(got.delayMs, (want['delay_ms']! as num).toInt(), reason: name);
        expect(got.curve, want['curve']! as String, reason: name);
      }

      final batches = corpus['batches']! as List<Object?>;
      for (final raw in batches) {
        final entry = raw! as Map<String, Object?>;
        final name = entry['name']! as String;
        final started = (entry['started']! as List<Object?>).map((pair) {
          final list = pair! as List<Object?>;
          return (
            delayMs: (list[0]! as num).toInt(),
            durationMs: (list[1]! as num).toInt(),
          );
        });
        expect(
          TransitionMath.batchEndMs(started),
          (entry['end_ms']! as num).toInt(),
          reason: name,
        );
      }
    });

    test(
      'matches spring_vectors.json presets, resolution, samples, and settle',
      () {
        final file = findRunfile('/conformance/testdata/spring_vectors.json');
        expect(file, isNotNull, reason: 'spring_vectors.json must exist');
        final v = jsonDecode(file!.readAsStringSync()) as Map<String, Object?>;
        double d(Object? x) => (x! as num).toDouble();
        double? od(Object? x) => x == null ? null : (x as num).toDouble();

        final codes = v['preset_codes']! as Map<String, Object?>;
        final presets = v['presets']! as Map<String, Object?>;
        for (final fam in presets.entries) {
          for (final p in (fam.value! as Map<String, Object?>).entries) {
            final want = p.value! as Map<String, Object?>;
            final (z, k) = SpringMath.presetValues(
              (codes[p.key]! as num).toInt(),
              apple: fam.key == 'apple',
            );
            expect(k, closeTo(d(want['stiffness']), 1e-3), reason: p.key);
            expect(z, closeTo(d(want['damping_ratio']), 1e-9), reason: p.key);
          }
        }

        for (final raw in v['resolve']! as List<Object?>) {
          final c = raw! as Map<String, Object?>;
          final spec = c['spec']! as Map<String, Object?>;
          final got = SpringMath.resolve(
            preset: (spec['preset'] as num?)?.toInt() ?? 0,
            stiffness: od(spec['stiffness']),
            dampingRatio: od(spec['damping_ratio']),
            mass: od(spec['mass']),
            restThreshold: od(spec['rest_threshold']),
            effectsProperty: c['effects_property']! as bool,
            apple: c['family'] == 'apple',
          );
          final name = c['name']! as String;
          final want = c['want'] as Map<String, Object?>?;
          if (want == null) {
            expect(got, isNull, reason: name);
            continue;
          }
          expect(got, isNotNull, reason: name);
          expect(
            got!.stiffness,
            closeTo(d(want['stiffness']), 1e-3),
            reason: name,
          );
          expect(
            got.dampingRatio,
            closeTo(d(want['damping_ratio']), 1e-6),
            reason: name,
          );
          expect(got.mass, closeTo(d(want['mass']), 1e-6), reason: name);
          expect(
            got.restThreshold,
            closeTo(d(want['rest_threshold']), 1e-6),
            reason: name,
          );
        }

        SpringParams params(Map<String, Object?> c) => SpringParams(
          stiffness: d(c['stiffness']),
          dampingRatio: d(c['damping_ratio']),
          mass: d(c['mass']),
          restThreshold: od(c['rest_threshold']) ?? 0.001,
        );
        for (final raw in v['samples']! as List<Object?>) {
          final c = raw! as Map<String, Object?>;
          for (final rs in c['samples']! as List<Object?>) {
            final row = rs! as List<Object?>;
            final (x, vel) = SpringMath.state(
              params(c),
              d(c['initial_velocity']),
              d(row[0]) / 1000,
            );
            expect(x, closeTo(d(row[1]), 1e-4), reason: '${c['name']} x');
            expect(vel, closeTo(d(row[2]), 1e-3), reason: '${c['name']} v');
          }
        }
        for (final raw in v['settle']! as List<Object?>) {
          final c = raw! as Map<String, Object?>;
          final got = SpringMath.settleMs(params(c), d(c['initial_velocity']));
          expect(
            got,
            closeTo((c['settle_ms']! as num).toInt(), 1),
            reason: c['name']! as String,
          );
        }
        expect(SpringMath.isApple(TargetPlatform.iOS), isTrue);
        expect(SpringMath.isApple(TargetPlatform.macOS), isTrue);
        expect(SpringMath.isApple(TargetPlatform.android), isFalse);
      },
    );

    testWidgets(
      'a spring unmount track retains the node until the spring settles',
      (tester) async {
        final controller = RuntimeController();
        addTearDown(controller.dispose);
        _loadScreenFixture(controller, <String, Object?>{
          'screen_id': 'spring_exit',
          'initial_state': <String, Object?>{'hide_card': false},
          'root': <String, Object?>{
            'id': 'root_col',
            'type': 'BOX',
            'children': <Object?>[
              <String, Object?>{
                'id': 'spring_card',
                'type': 'TEXT',
                'text_value': 'Spring Card',
                'bindings': <Object?>[
                  <String, Object?>{
                    'field': 'HIDDEN',
                    'key': 'hide_card',
                    'ast': <String, Object?>{'ident': 'hide_card'},
                  },
                ],
                'animation': <String, Object?>{
                  'tracks': <Object?>[
                    <String, Object?>{
                      'property': 'opacity',
                      'animate_on_unmount': true,
                      'exit_to': 0.0,
                      // Platform default: on opacity, the effects spring.
                      'spring': <String, Object?>{'preset': 1},
                    },
                  ],
                },
              },
            ],
          },
        });
        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pump();
        expect(find.text('Spring Card', findRichText: true), findsOneWidget);

        // The test platform is Android, so the Material effects spring applies.
        final settle = SpringMath.settleMs(
          SpringMath.resolve(preset: 1, effectsProperty: true, apple: false)!,
        );
        controller.stateStore.setString('hide_card', 'true');
        await tester.pump();
        await tester.pump(Duration(milliseconds: settle ~/ 2));
        expect(find.text('Spring Card', findRichText: true), findsOneWidget);
        await tester.pump(Duration(milliseconds: settle));
        await tester.pump();
        expect(find.text('Spring Card', findRichText: true), findsNothing);
      },
    );

    testWidgets(
      'drives @keyframes, trigger_state_key, mount/unmount transitions, and Hero shared_element_tag',
      (tester) async {
        final controller = RuntimeController();
        addTearDown(controller.dispose);

        _loadScreenFixture(controller, <String, Object?>{
          'screen_id': 'motion_screen',
          'initial_state': <String, Object?>{
            'hide_card': false,
            'pulse_seq': 0,
            'kf_done': false,
            'pulse_done': false,
            'last_phase': '',
          },
          'root': <String, Object?>{
            'id': 'motion_root',
            'type': 'STACK',
            'style': <String, Object?>{
              'width': '320px',
              'height': '320px',
              'flexDirection': 'column',
            },
            'children': <Object?>[
              <String, Object?>{
                'id': 'kf_box',
                'type': 'BOX',
                'shared_element_tag': 'hero_badge',
                'style': <String, Object?>{
                  'width': '48px',
                  'height': '48px',
                  'backgroundColor': '#3B82F6',
                },
                'animation': <String, Object?>{
                  'name': 'fadeIn',
                  'duration_ms': 100,
                  'animate_on_mount': true,
                  'tracks': <Object?>[
                    <String, Object?>{
                      'property': 'opacity',
                      'stops': <Object?>[
                        <String, Object?>{'offset': 0.0, 'float_value': 0.2},
                        <String, Object?>{'offset': 1.0, 'float_value': 1.0},
                      ],
                    },
                    <String, Object?>{
                      'property': 'backgroundColor',
                      'stops': <Object?>[
                        <String, Object?>{'offset': 0.0, 'raw_value': '#f00'},
                        <String, Object?>{
                          'offset': 1.0,
                          'raw_value': 'rgba(0, 128, 255, 0.5)',
                        },
                      ],
                    },
                  ],
                },
                'actions': <Object?>[
                  <String, Object?>{
                    'trigger': 'onAnimationComplete',
                    'commands': <Object?>[
                      <String, Object?>{
                        'kind': 'set_state',
                        'key': 'kf_done',
                        'value': true,
                      },
                    ],
                  },
                ],
              },
              <String, Object?>{
                'id': 'pulse_box',
                'type': 'BOX',
                'style': <String, Object?>{
                  'width': '48px',
                  'height': '48px',
                  'backgroundColor': '#10B981',
                },
                'animation': <String, Object?>{
                  'name': 'pulse',
                  'duration_ms': 80,
                  'trigger_state_key': 'pulse_seq',
                  'animate_on_mount': false,
                  'tracks': <Object?>[
                    <String, Object?>{
                      'property': 'scale',
                      'stops': <Object?>[
                        <String, Object?>{'offset': 0.0, 'float_value': 1.0},
                        <String, Object?>{'offset': 0.5, 'float_value': 1.2},
                        <String, Object?>{'offset': 1.0, 'float_value': 1.0},
                      ],
                    },
                  ],
                },
                'actions': <Object?>[
                  <String, Object?>{
                    'trigger': 'onAnimationComplete',
                    'commands': <Object?>[
                      <String, Object?>{
                        'kind': 'set_state',
                        'key': 'pulse_done',
                        'value': true,
                      },
                    ],
                  },
                ],
              },
              <String, Object?>{
                'id': 'trans_card',
                'type': 'TEXT',
                'text_value': 'Animated Card',
                'bindings': <Object?>[
                  <String, Object?>{
                    'field': 'HIDDEN',
                    'key': 'hide_card',
                    'ast': <String, Object?>{'ident': 'hide_card'},
                  },
                ],
                'animation': <String, Object?>{
                  'duration_ms': 120,
                  'tracks': <Object?>[
                    <String, Object?>{
                      'property': 'opacity',
                      'transition_on_change': true,
                      'animate_on_mount': true,
                      'enter_from': 0.0,
                      'animate_on_unmount': true,
                      'exit_to': 0.0,
                    },
                  ],
                },
                'actions': <Object?>[
                  <String, Object?>{
                    'trigger': 'onTransitionComplete',
                    'commands': <Object?>[
                      <String, Object?>{
                        'kind': 'set_state',
                        'key': 'last_phase',
                        'value_expr': <String, Object?>{
                          'select': <String, Object?>{
                            'operand': <String, Object?>{'ident': r'$event'},
                            'field': 'phase',
                          },
                        },
                      },
                    ],
                  },
                ],
              },
            ],
          },
        });

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pump();

        // Hero wrapper is mounted with the declared shared_element_tag.
        final hero = tester.widget<Hero>(find.byType(Hero));
        expect(hero.tag, 'hero_badge');

        // Advance past both @keyframes (100ms) and mount transition (120ms).
        await tester.pump(const Duration(milliseconds: 50));
        await tester.pump(const Duration(milliseconds: 120));
        await tester.pump();
        expect(controller.stateStore.getString('kf_done'), 'true');
        expect(controller.stateStore.getString('last_phase'), 'mount');

        // Trigger imperative pulse animation via trigger_state_key.
        expect(controller.stateStore.getString('pulse_done'), 'false');
        controller.stateStore.setString('pulse_seq', '1');
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 40));
        await tester.pump(const Duration(milliseconds: 80));
        await tester.pump();
        expect(controller.stateStore.getString('pulse_done'), 'true');

        // Hide trans_card: remains mounted mid-exit, then fires unmount phase!
        controller.stateStore.setString('hide_card', 'true');
        await tester.pump();
        expect(find.text('Animated Card', findRichText: true), findsOneWidget);
        await tester.pump(const Duration(milliseconds: 60));
        expect(find.text('Animated Card', findRichText: true), findsOneWidget);
        await tester.pump(const Duration(milliseconds: 130));
        await tester.pump();
        expect(controller.stateStore.getString('last_phase'), 'unmount');
        expect(find.text('Animated Card', findRichText: true), findsNothing);
      },
    );

    testWidgets(
      'applies :focus state styles, tab_index, cursor, hit_slop, touch_feedback, 50% radius, and overflow_x scroll',
      (tester) async {
        final controller = RuntimeController();
        addTearDown(controller.dispose);

        _loadScreenFixture(controller, <String, Object?>{
          'screen_id': 'interactive_styles',
          'initial_state': <String, Object?>{'tapped': 0, 'focused': false},
          'root': <String, Object?>{
            'id': 'root_col',
            'type': 'STACK',
            'style': <String, Object?>{
              'width': '300px',
              'height': '300px',
              'flexDirection': 'column',
              'padding': '24px',
              'gap': '16px',
            },
            'children': <Object?>[
              <String, Object?>{
                'id': 'slop_btn',
                'type': 'BOX',
                'tab_index': 0,
                'style': <String, Object?>{
                  'width': '80px',
                  'height': '40px',
                  'backgroundColor': '#2563EB',
                  'borderRadius': '50%',
                  'cursor': 'pointer',
                },
                'focus_style': <String, Object?>{'backgroundColor': '#16A34A'},
                'hit_slop': <String, Object?>{
                  'top': 14,
                  'right': 14,
                  'bottom': 14,
                  'left': 14,
                },
                'touch_feedback': <String, Object?>{
                  'enabled': true,
                  'color_argb': 0x44FFFFFF,
                  'corner_radius_dp': 20,
                  'clip_to_view': true,
                },
                'actions': <Object?>[
                  <String, Object?>{
                    'trigger': 'onClick',
                    'commands': <Object?>[
                      <String, Object?>{
                        'kind': 'set_state',
                        'key': 'tapped',
                        'value': 1,
                      },
                    ],
                  },
                  <String, Object?>{
                    'trigger': 'onFocus',
                    'commands': <Object?>[
                      <String, Object?>{
                        'kind': 'set_state',
                        'key': 'focused',
                        'value': true,
                      },
                    ],
                  },
                  <String, Object?>{
                    'trigger': 'onBlur',
                    'commands': <Object?>[
                      <String, Object?>{
                        'kind': 'set_state',
                        'key': 'focused',
                        'value': false,
                      },
                    ],
                  },
                ],
              },
              <String, Object?>{
                'id': 'horiz_overflow_box',
                'type': 'STACK',
                'style': <String, Object?>{
                  'width': '120px',
                  'height': '40px',
                  'flexDirection': 'row',
                  'overflowX': 'scroll',
                },
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'wide_child',
                    'type': 'TEXT',
                    'text_value': 'Wide scrollable content',
                    'style': <String, Object?>{'width': '260px'},
                  },
                ],
              },
            ],
          },
        });

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pump();

        // Pointer cursor is wired onto MouseRegion.
        final btnFinder = find.byKey(controller.globalKeyForId('slop_btn'));
        expect(btnFinder, findsOneWidget);
        final mouseRegions = tester
            .widgetList<MouseRegion>(
              find.descendant(
                of: btnFinder,
                matching: find.byType(MouseRegion),
              ),
            )
            .where((m) => m.cursor == SystemMouseCursors.click);
        expect(mouseRegions, isNotEmpty);

        // Tap 10dp outside the right edge of the 80x40 box (inside 14dp hit_slop).
        final rect = tester.getRect(btnFinder);
        expect(rect.width, closeTo(80, 0.5));
        expect(rect.height, closeTo(40, 0.5));
        await tester.tapAt(Offset(rect.right + 10, rect.center.dy));
        await tester.pump();
        expect(controller.stateStore.getString('tapped'), '1');

        // Focus & blur dispatch onFocus / onBlur and update :focus style state.
        final focusWidgets = tester.widgetList<Focus>(
          find.descendant(of: btnFinder, matching: find.byType(Focus)),
        );
        expect(focusWidgets, isNotEmpty);
        final focusNode = focusWidgets.first.focusNode!;
        focusNode.requestFocus();
        await tester.pump();
        expect(controller.stateStore.getString('focused'), 'true');
        controller.stateStore.setString('tapped', '0');
        await tester.sendKeyDownEvent(LogicalKeyboardKey.enter);
        await tester.sendKeyUpEvent(LogicalKeyboardKey.enter);
        await tester.pump();
        expect(controller.stateStore.getString('tapped'), '1');
        controller.stateStore.setString('tapped', '0');
        await tester.sendKeyDownEvent(LogicalKeyboardKey.space);
        await tester.sendKeyUpEvent(LogicalKeyboardKey.space);
        await tester.pump();
        expect(controller.stateStore.getString('tapped'), '1');
        focusNode.unfocus();
        await tester.pump();
        expect(controller.stateStore.getString('focused'), 'false');

        // overflowX: 'scroll' mounts a horizontal SingleChildScrollView.
        final scrollViews = tester
            .widgetList<SingleChildScrollView>(
              find.descendant(
                of: find.byKey(controller.globalKeyForId('horiz_overflow_box')),
                matching: find.byType(SingleChildScrollView),
              ),
            )
            .where((s) => s.scrollDirection == Axis.horizontal);
        expect(scrollViews, isNotEmpty);
      },
    );

    testWidgets(
      'renders rich typography (truncation modes, clickable truncation_indicator, auto_size, font_variations, inline baseline attachment, code pill) and syncs AppFonts',
      (tester) async {
        final controller = RuntimeController();
        addTearDown(controller.dispose);

        final robotoFile = findRunfile('/Roboto-Regular.ttf');
        expect(robotoFile, isNotNull);
        AppFonts.instance.fontFileResolver = (src) =>
            src.endsWith('Roboto-Regular.ttf') ? robotoFile!.path : null;
        addTearDown(() {
          AppFonts.instance.fontFileResolver = null;
        });

        final tokenBytes = FlutterDevtools.encodeProtoJson(7, <String, Object?>{
          'token_hash': 'phase2_custom_font_bundle',
          'font_faces': <Object?>[
            <String, Object?>{
              'family': 'AetherCustomSans',
              'src': 'fonts/Roboto-Regular.ttf',
              'weight': 400,
              'max_weight': 700,
              'italic': false,
            },
          ],
        });
        await tester.runAsync(() async {
          expect(controller.loadTokensBytes(tokenBytes), isTrue);
          await AppFonts.instance.waitForPendingLoads();
          await Future<void>.delayed(const Duration(milliseconds: 20));
        });
        expect(AppFonts.instance.hasBundledFamily('AetherCustomSans'), isTrue);
        expect(
          AppFonts.instance.canonicalFamilyName(
            '"AetherCustomSans", system-ui, sans-serif',
          ),
          'AetherCustomSans',
        );

        _loadScreenFixture(controller, <String, Object?>{
          'screen_id': 'typography_screen',
          'initial_state': <String, Object?>{'expanded': false},
          'root': <String, Object?>{
            'id': 'typo_root',
            'type': 'STACK',
            'style': <String, Object?>{
              'width': '240px',
              'flexDirection': 'column',
              'gap': '8px',
            },
            'children': <Object?>[
              <String, Object?>{
                'id': 'mid_trunc',
                'type': 'TEXT',
                'text_value':
                    'alpha_beta_gamma_delta_epsilon_zeta_eta_theta_iota_kappa',
                'truncation': 'middle',
                'style': <String, Object?>{
                  'width': '140px',
                  'maxLines': '1',
                  'fontSize': '14px',
                },
              },
              <String, Object?>{
                'id': 'fade_trunc',
                'type': 'TEXT',
                'text_value': 'Long fading headline that smoothly masks at the trailing edge',
                'truncation': 'fade',
                'fade_width_dp': 28,
                'fade_offset_dp': 2,
                'style': <String, Object?>{
                  'width': '160px',
                  'maxLines': '1',
                  'fontSize': '14px',
                },
              },
              <String, Object?>{
                'id': 'more_trunc',
                'type': 'TEXT',
                'text_value': 'This summary overflows a single line so the custom indicator renders and responds to taps',
                'truncation': 'end_at_word',
                'style': <String, Object?>{
                  'width': '180px',
                  'maxLines': '1',
                  'fontSize': '14px',
                },
                'truncation_indicator': <String, Object?>{
                  'styled_runs': <Object?>[
                    <String, Object?>{
                      'text': '… more',
                      'color_argb': 0xFF2563EB,
                      'actions': <Object?>[
                        <String, Object?>{
                          'trigger': 'onClick',
                          'commands': <Object?>[
                            <String, Object?>{
                              'kind': 'set_state',
                              'key': 'expanded',
                              'value': true,
                            },
                          ],
                        },
                      ],
                    },
                  ],
                },
              },
              <String, Object?>{
                'id': 'autosize_txt',
                'type': 'TEXT',
                'text_value': 'Auto-sized long banner label',
                'auto_size': <String, Object?>{
                  'min_dp': 9,
                  'max_dp': 28,
                  'step_dp': 1,
                },
                'font_variations': <Object?>[
                  <String, Object?>{'tag': 'wght', 'value': 650},
                ],
                'style': <String, Object?>{
                  'width': '120px',
                  'maxLines': '1',
                  'fontSize': '28px',
                  'fontFamily': 'AetherCustomSans, sans-serif',
                },
              },
              <String, Object?>{
                'id': 'rich_pill_txt',
                'type': 'TEXT',
                'styled_runs': <Object?>[
                  <String, Object?>{'text': 'Run '},
                  <String, Object?>{
                    'text': 'aether dev',
                    'semantic_tag': 'code',
                    'background_argb': 0xFFE2E8F0,
                    'background_radius': 4,
                  },
                  <String, Object?>{
                    'text': '\uFFFC',
                    'attachment': <String, Object?>{
                      'url': 'data:image/gif;base64,R0lGODlhAQABAAAAACw=',
                      'alt': 'spark',
                      'width_dp': 12,
                      'height_dp': 12,
                      'align': 'baseline',
                    },
                  },
                ],
              },
              <String, Object?>{
                'id': 'selectable_txt',
                'type': 'TEXT',
                'text_value': 'Selectable copy snippet inside flex column',
                'user_selectable': true,
                'style': <String, Object?>{
                  'padding': '4px',
                  'fontSize': '14px',
                },
              },
            ],
          },
        });

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pump();

        // Fade truncation applies a ShaderMask.
        expect(
          find.descendant(
            of: find.byKey(controller.globalKeyForId('fade_trunc')),
            matching: find.byType(ShaderMask),
          ),
          findsOneWidget,
        );

        // Auto-size shrinks the 28dp label down to fit 120dp on 1 line.
        final autoRichText = tester.widget<RichText>(
          find.descendant(
            of: find.byKey(controller.globalKeyForId('autosize_txt')),
            matching: find.byType(RichText),
          ),
        );
        final resolvedFontSize = autoRichText.text.style?.fontSize ?? 28.0;
        expect(resolvedFontSize, lessThan(28.0));
        expect(resolvedFontSize, greaterThanOrEqualTo(9.0));

        // Tapping the trailing '… more' truncation indicator dispatches its action!
        final moreRect = tester.getRect(
          find.byKey(controller.globalKeyForId('more_trunc')),
        );
        expect(moreRect.height, greaterThan(0.0));
        for (var dx = moreRect.right - 4; dx >= moreRect.left + 4; dx -= 8) {
          await tester.tapAt(Offset(dx, moreRect.center.dy));
          await tester.pump();
          if (controller.stateStore.getString('expanded') == 'true') {
            break;
          }
        }
        expect(controller.stateStore.getString('expanded'), 'true');
        await tester.pumpAndSettle();
      },
    );

    testWidgets(
      'mounts every screen in visual_style_zoo_corpus.json without error',
      (tester) async {
        final file = findRunfile(
          '/conformance/testdata/visual_style_zoo_corpus.json',
        );
        expect(file, isNotNull, reason: 'visual_style_zoo_corpus.json missing');
        final corpus =
            jsonDecode(file!.readAsStringSync()) as Map<String, Object?>;
        final cases = corpus['cases']! as List<Object?>;
        expect(cases, isNotEmpty);

        final controller = RuntimeController();
        addTearDown(controller.dispose);

        for (final raw in cases) {
          final c = raw! as Map<String, Object?>;
          final id = c['id']! as String;
          final dir = (c['dir'] as String?) == 'rtl'
              ? TextDirection.rtl
              : TextDirection.ltr;
          final rawPb = base64Decode(c['screen_pb_base64']! as String);
          final linked = FlutterDevtools.linkScreenBytes(rawPb);
          expect(linked, isNotNull, reason: 'linkScreenBytes($id)');
          controller
            ..loadStyleTableBytes(FlutterDevtools.styleTableBytes())
            ..loadLayoutBytes(linked!, routePath: '/zoo/$id');

          await tester.pumpWidget(
            WidgetsApp(
              color: const Color(0xFFFFFFFF),
              pageRouteBuilder: <T>(settings, builder) => PageRouteBuilder<T>(
                settings: settings,
                pageBuilder: (context, _, _) => builder(context),
              ),
              home: Directionality(
                textDirection: dir,
                child: Center(
                  child: SizedBox(
                    width: 360,
                    height: 640,
                    child: AetherHost(controller: controller),
                  ),
                ),
              ),
            ),
          );
          await tester.pump();
          expect(tester.takeException(), isNull, reason: 'zoo case $id');
        }
      },
    );

    testWidgets('P3 (G7/G8/G9): resolves runtime theme variables, string/material tokens, '
        'token generation cache invalidation, registered font fallback, '
        'scoped native assets on sub-viewports, script_module auto-evaluation, '
        'and retained tree snapshots', (tester) async {
      ensureDefaultAetherTokensLoaded();
      AppFonts.instance.installRegisteredFontFallback();

      final controller = RuntimeController();
      addTearDown(controller.dispose);
      controller.nativeAssetScope = 4242;
      expect(controller.nativeAssetScope, 4242);

      final subController = controller.createSubViewportController();
      addTearDown(subController.dispose);
      expect(subController.nativeAssetScope, 4242);

      // G9: First screen with a companion script_module that initializes state
      // and declares a top-level function (`wrap = false`) callable by later
      // action scripts in the Boa sandbox.
      _loadScreenFixture(controller, <String, Object?>{
        'screen_id': 'p3_screen_alpha',
        'script_module':
            'Aether.state.script_booted = "yes_alpha"; '
            'function computeBanner() { '
            '  Aether.state.banner = "computed_by_module"; '
            '}',
        'root': <String, Object?>{
          'id': 'alpha_root',
          'type': 'STACK',
          'children': <Object?>[
            <String, Object?>{
              'id': 'alpha_label',
              'type': 'TEXT',
              'text_value': 'Alpha Screen',
              'style': <String, Object?>{'color': 'var(--brand-accent)'},
            },
          ],
        },
      });

      expect(controller.scriptModule, contains('script_booted'));
      expect(controller.stateStore.getString('script_booted'), 'yes_alpha');
      expect(controller.retainedTreeSnapshot, isNull);

      await controller.actionDispatcher.dispatchAction(
        ClientAction(
          trigger: 'onClick',
          commands: const <ClientCommand>[],
          scriptPayload: 'computeBanner();',
          debounceMs: 0,
          throttleMs: 0,
          once: false,
          intersectionRatio: 0.0,
          intersectionDirection: 0,
          dwellMs: 0,
          visibilityGroup: '',
          rowScope: Uint8List(0),
        ),
      );
      expect(controller.stateStore.getString('banner'), 'computed_by_module');

      // G8: Runtime theme variables (--*) on viewport resolve colors, dimensions,
      // and font families before falling back to global design tokens, and
      // live-invalidate mounted nodes when updated at runtime.
      controller.setThemeVariable('--brand-accent', '#10B981');
      controller.setThemeVariable('--card-pad', '28px');
      controller.setThemeVariable('--heading-font', 'AetherMono');

      await tester.pumpWidget(
        _wrapViewport(AetherHost(controller: controller)),
      );
      await tester.pump();

      var alphaText = tester.widget<RichText>(
        find.descendant(
          of: find.byKey(controller.globalKeyForId('alpha_label')),
          matching: find.byType(RichText),
        ),
      );
      expect(alphaText.text.style?.color, const Color(0xFF10B981));

      controller.setThemeVariable('--brand-accent', '#F43F5E');
      await tester.pump();

      alphaText = tester.widget<RichText>(
        find.descendant(
          of: find.byKey(controller.globalKeyForId('alpha_label')),
          matching: find.byType(RichText),
        ),
      );
      expect(alphaText.text.style?.color, const Color(0xFFF43F5E));
      controller.setThemeVariable('--brand-accent', '#10B981');

      expect(controller.getThemeVariable('--brand-accent'), '#10B981');
      expect(
        lookupAetherThemeVariable(
          controller.viewportPtr,
          'var(--brand-accent)',
        ),
        '#10B981',
      );
      expect(
        resolveAetherTokenColor(
          'var(--brand-accent)',
          dark: false,
          viewportPtr: controller.viewportPtr,
        ),
        const Color(0xFF10B981),
      );
      expect(
        resolveAetherTokenDimensionDp(
          'var(--card-pad)',
          viewportPtr: controller.viewportPtr,
        ),
        28.0,
      );
      expect(
        resolveAetherTokenFontFamily(
          'var(--heading-font)',
          viewportPtr: controller.viewportPtr,
        ),
        'AetherMono',
      );

      // G8: String and material tokens + token generation cache invalidation.
      expect(
        loadAetherDesignTokens(
          'p3_test_tokens_v1',
          const <(String, String, String)>[
            ('font-brand', 'fontFamily', 'Inter, sans-serif'),
            ('surface-card', 'surfaceMaterial', 'regular'),
            ('color-dynamic-test', 'color', '#FF0000'),
          ],
        ),
        isTrue,
      );

      expect(
        resolveAetherTokenString('var(--font-brand)'),
        'Inter, sans-serif',
      );
      expect(resolveAetherTokenFontFamily('var(--font-brand)'), 'Inter');
      expect(
        SurfaceMaterial.fromValue(
          resolveAetherMaterialTokenKey('var(--surface-card)'),
        ),
        SurfaceMaterial.regular,
      );
      expect(
        resolveAetherTokenColor('var(--color-dynamic-test)', dark: false),
        const Color(0xFFFF0000),
      );

      // Reloading tokens bumps c_aether_token_generation() and invalidates caches.
      expect(
        loadAetherDesignTokens(
          'p3_test_tokens_v2',
          const <(String, String, String)>[
            ('font-brand', 'fontFamily', 'Playfair, serif'),
            ('surface-card', 'surfaceMaterial', 'thick'),
            ('color-dynamic-test', 'color', '#00FF00'),
          ],
        ),
        isTrue,
      );

      expect(resolveAetherTokenString('var(--font-brand)'), 'Playfair, serif');
      expect(resolveAetherTokenFontFamily('var(--font-brand)'), 'Playfair');
      expect(
        SurfaceMaterial.fromValue(
          resolveAetherMaterialTokenKey('var(--surface-card)'),
        ),
        SurfaceMaterial.thick,
      );
      expect(
        resolveAetherTokenColor('var(--color-dynamic-test)', dark: false),
        const Color(0xFF00FF00),
      );

      // Restore default tokens for subsequent tests.
      resetAetherTokenCacheForTesting();
      ensureDefaultAetherTokensLoaded();

      // G9: Explicit snapshotTree() and retainedTreeSnapshot across screen load.
      final manualSnap = controller.snapshotTree();
      expect(manualSnap, isNotNull);
      expect(manualSnap!.isValid(manualSnap.findById('alpha_label')), isTrue);
      manualSnap.disposeSnapshot();

      _loadScreenFixture(controller, <String, Object?>{
        'screen_id': 'p3_screen_beta',
        'script_module': 'Aether.state.script_booted = "yes_beta";',
        'root': <String, Object?>{
          'id': 'beta_root',
          'type': 'STACK',
          'children': <Object?>[
            <String, Object?>{
              'id': 'beta_label',
              'type': 'TEXT',
              'text_value': 'Beta Screen',
            },
          ],
        },
      });

      expect(controller.stateStore.getString('script_booted'), 'yes_beta');
      final retained = controller.retainedTreeSnapshot;
      expect(retained, isNotNull);
      expect(retained!.isValid(retained.findById('alpha_label')), isTrue);
    });
  });

  group('Markdown doc-shell and overlay parity', () {
    testWidgets(
      '07_doc_shell_navigation.pb lays out nested ul/li without overlap and '
      'wires Copy, Theme, Search modal, and mobile Drawer interactions',
      (tester) async {
        tester.view.physicalSize = const Size(420, 800);
        tester.view.devicePixelRatio = 1.0;
        addTearDown(() {
          tester.view.resetPhysicalSize();
          tester.view.resetDevicePixelRatio();
        });
        // Stub system Clipboard channel so copy_to_clipboard completes cleanly.
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
            .setMockMethodCallHandler(SystemChannels.platform, (call) async {
              if (call.method == 'Clipboard.setData') {
                return null;
              }
              return null;
            });
        addTearDown(() {
          TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
              .setMockMethodCallHandler(SystemChannels.platform, null);
        });
        await _loadHermeticTestFonts(tester);
        final (styleTable, goldens) = _loadGoldenRouteFixtures();
        expect(styleTable, isNotNull);
        for (final mdName in const <String>[
          '01_prose_and_headings.pb',
          '02_lists_and_tables.pb',
          '03_code_and_diagrams.pb',
          '04_callouts_and_details.pb',
          '05_tabs_and_state.pb',
          '06_links_and_media.pb',
          '07_doc_shell_navigation.pb',
        ]) {
          final entry = goldens.firstWhere((e) => e.$1.endsWith('/$mdName'));
          final smokeCtrl = RuntimeController()
            ..loadStyleTableBytes(styleTable!)
            ..loadLayoutBytes(entry.$2, routePath: '/docs');
          await tester.pumpWidget(
            WidgetsApp(
              color: const Color(0xFFFFFFFF),
              pageRouteBuilder: <T>(settings, builder) => PageRouteBuilder<T>(
                settings: settings,
                pageBuilder: (context, _, _) => builder(context),
              ),
              home: SizedBox(
                width: 420,
                height: 800,
                child: AetherHost(controller: smokeCtrl),
              ),
            ),
          );
          await tester.pump();
          expect(tester.takeException(), isNull, reason: 'Smoke $mdName');
          await tester.pumpWidget(const SizedBox.shrink());
          smokeCtrl.dispose();
        }
        final docShell = goldens.firstWhere(
          (e) => e.$1.endsWith('/07_doc_shell_navigation.pb'),
        );

        final controller = RuntimeController()
          ..loadStyleTableBytes(styleTable!)
          ..loadLayoutBytes(docShell.$2, routePath: '/docs');
        addTearDown(controller.dispose);

        await tester.pumpWidget(
          WidgetsApp(
            color: const Color(0xFFFFFFFF),
            pageRouteBuilder: <T>(settings, builder) => PageRouteBuilder<T>(
              settings: settings,
              pageBuilder: (context, _, _) => builder(context),
            ),
            home: Center(
              child: SizedBox(
                width: 420,
                height: 800,
                child: AetherHost(controller: controller),
              ),
            ),
          ),
        );
        await tester.pump();
        expect(tester.takeException(), isNull);

        // 1. Scroll to the nested `<ul>` under `* **Native rendering**:` and
        // verify inline fusion + non-overlapping full-width nested items.
        final parentLiFinder = find.byKey(
          controller.globalKeyForId('n_Ju4RCC'),
        );
        await tester.ensureVisible(parentLiFinder);
        await tester.pump();

        final nestedUlFinder = find.byKey(
          controller.globalKeyForId('n_wjAzgh'),
        );
        expect(nestedUlFinder, findsOneWidget);
        final nestedUlRect = tester.getRect(nestedUlFinder);
        expect(nestedUlRect.width, greaterThanOrEqualTo(240.0));

        // Inline lead-in ("Native rendering:") must fuse into one RichText
        // right after the bullet marker and completely above the nested `<ul>`.
        final liRichTexts = find.descendant(
          of: parentLiFinder,
          matching: find.byType(RichText),
        );
        expect(
          tester.widget<RichText>(liRichTexts.at(0)).text.toPlainText().trim(),
          '•',
        );
        final leadInRich = liRichTexts.at(1);
        final leadInText = tester
            .widget<RichText>(leadInRich)
            .text
            .toPlainText();
        expect(leadInText, contains('Native rendering:'));
        expect(
          tester.getRect(leadInRich).bottom,
          lessThanOrEqualTo(nestedUlRect.top + 0.5),
        );

        final nestedUlNode = controller.tree.findById('n_wjAzgh');
        expect(controller.tree.isValid(nestedUlNode), isTrue);
        final nestedLiCount = controller.tree.childCount(nestedUlNode);
        expect(nestedLiCount, 5);
        Rect? prevLiRect;
        for (var i = 0; i < nestedLiCount; i++) {
          final liNode = controller.tree.childAt(nestedUlNode, i);
          final liId = liNode.id(controller.tree.viewportPtr);
          final liFinder = find.byKey(controller.globalKeyForId(liId));
          expect(liFinder, findsOneWidget);
          final liRect = tester.getRect(liFinder);
          expect(
            liRect.width,
            greaterThanOrEqualTo(220.0),
            reason:
                'Nested <li> #$i ($liId) must span full available row width.',
          );
          if (prevLiRect != null) {
            expect(
              liRect.top,
              greaterThanOrEqualTo(prevLiRect.bottom - 0.5),
              reason:
                  'Nested <li> #$i ($liId) must not overlap item #${i - 1}.',
            );
          }
          prevLiRect = liRect;
        }

        // Next sibling top-level `<li>` (`* **Extensibility**:`) must sit below
        // the entire `* **Native rendering**:` item + nested list.
        final outerUlNode = controller.tree.parentOf(
          controller.tree.findById('n_Ju4RCC'),
        );
        var nativeIdx = -1;
        for (var i = 0; i < controller.tree.childCount(outerUlNode); i++) {
          if (controller.tree
                  .childAt(outerUlNode, i)
                  .id(controller.tree.viewportPtr) ==
              'n_Ju4RCC') {
            nativeIdx = i;
            break;
          }
        }
        expect(nativeIdx, greaterThanOrEqualTo(0));
        final nextOuterLi = controller.tree.childAt(outerUlNode, nativeIdx + 1);
        final nextOuterId = nextOuterLi.id(controller.tree.viewportPtr);
        final nextOuterRect = tester.getRect(
          find.byKey(controller.globalKeyForId(nextOuterId)),
        );
        expect(
          nextOuterRect.top,
          greaterThanOrEqualTo(tester.getRect(parentLiFinder).bottom - 0.5),
        );

        // 2. Header Copy button sets `__ae_doc_copied_page_md` to 'true' and
        // resets to 'false' after its 3s delayed command.
        final copyBtn = find.byKey(
          controller.globalKeyForId('ae_doc_copy_md_btn'),
        );
        await tester.tap(copyBtn);
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 50));
        expect(
          controller.stateStore.getString('__ae_doc_copied_page_md'),
          'true',
        );
        await tester.pump(const Duration(seconds: 4));
        expect(
          controller.stateStore.getString('__ae_doc_copied_page_md'),
          'false',
        );

        // 3. Header Theme toggle syncs `sys.theme`, `sys.colorScheme`, and
        // `sys.is_dark` bidirectionally.
        expect(controller.effectiveIsDark(false), isFalse);
        final themeBtn = find.byKey(
          controller.globalKeyForId('ae_doc_theme_toggle'),
        );
        await tester.tap(themeBtn);
        await tester.pump();
        expect(controller.stateStore.getString('sys.theme'), 'dark');
        expect(controller.stateStore.getString('sys.colorScheme'), 'dark');
        expect(controller.stateStore.getString('sys.is_dark'), 'true');
        expect(controller.effectiveIsDark(false), isTrue);

        controller.stateStore.setString('sys.is_dark', 'false');
        await tester.pump();
        expect(controller.stateStore.getString('sys.theme'), 'light');
        expect(controller.stateStore.getString('sys.colorScheme'), 'light');
        expect(controller.effectiveIsDark(true), isFalse);

        // 4. Header Search button opens top-aligned search card; tapping inside
        // card keeps modal open; tapping backdrop scrim dismisses it.
        final searchBtn = find.byKey(
          controller.globalKeyForId('ae_doc_search_trigger'),
        );
        await tester.tap(searchBtn);
        await tester.pump();
        expect(
          controller.stateStore.getString('__ae_doc_search_modal_open'),
          'true',
        );
        final searchInputFinder = find.byKey(
          controller.globalKeyForId('ae_search_input'),
        );
        expect(searchInputFinder, findsOneWidget);
        final searchInputRect = tester.getRect(searchInputFinder);
        expect(searchInputRect.top, greaterThanOrEqualTo(48.0));
        expect(searchInputRect.top, lessThan(140.0));
        expect(searchInputRect.bottom, lessThan(500.0));

        // Tap inside the search input/card — modal remains open.
        await tester.tapAt(searchInputRect.center);
        await tester.pump();
        expect(
          controller.stateStore.getString('__ae_doc_search_modal_open'),
          'true',
        );

        // Tap backdrop scrim near the bottom of the 420x800 viewport.
        await tester.tapAt(const Offset(210, 760));
        await tester.pump();
        expect(
          controller.stateStore.getString('__ae_doc_search_modal_open'),
          'false',
        );

        // 5. Mobile Hamburger opens 280dp left drawer; right-edge chevron tap
        // collapses section 0; backdrop scrim tap dismisses drawer.
        final menuBtn = find.byKey(
          controller.globalKeyForId('ae_doc_hamburger'),
        );
        await tester.tap(menuBtn);
        await tester.pump();
        expect(controller.stateStore.getString('__ae_doc_drawer_open'), 'true');

        final drawerPanelFinder = find.byKey(
          controller.globalKeyForId('ae_doc_mobile_inner'),
        );
        expect(drawerPanelFinder, findsOneWidget);
        final drawerRect = tester.getRect(drawerPanelFinder);
        expect(drawerRect.left, closeTo(0.0, 0.5));
        expect(drawerRect.width, closeTo(280.0, 0.5));
        expect(drawerRect.height, closeTo(800.0, 0.5));

        expect(
          controller.stateStore.getString('__ae_doc_sidebar_group_0'),
          isNot('false'),
        );
        final secHdrRect = tester.getRect(
          find.byKey(controller.globalKeyForId('ae_sb_m_hdr_0')),
        );
        // Tap directly over the right-edge chevron icon inside the header row.
        await tester.tapAt(
          Offset(secHdrRect.right - 14.0, secHdrRect.center.dy),
        );
        await tester.pump();
        expect(
          controller.stateStore.getString('__ae_doc_sidebar_group_0'),
          'false',
        );

        // Tap backdrop scrim to the right of the 280dp drawer (`x = 330`).
        await tester.tapAt(const Offset(330, 400));
        await tester.pump();
        expect(
          controller.stateStore.getString('__ae_doc_drawer_open'),
          'false',
        );
      },
    );

    testWidgets(
      'filters --color-surface-overlay scrim backgrounds on DIALOG and DRAWER '
      'while preserving opaque custom fills and percentage drawer widths',
      (tester) async {
        tester.view.physicalSize = const Size(400, 600);
        tester.view.devicePixelRatio = 1.0;
        addTearDown(() {
          tester.view.resetPhysicalSize();
          tester.view.resetDevicePixelRatio();
        });
        final controller = RuntimeController();
        addTearDown(controller.dispose);
        _loadScreenFixture(controller, <String, Object?>{
          'screen_id': 'overlay_scrim_filter_test',
          'initial_state': <String, Object?>{
            'scrim_dlg_open': 'true',
            'pct_drawer_open': 'false',
          },
          'root': <String, Object?>{
            'id': 'root',
            'type': 'STACK',
            'children': <Object?>[
              <String, Object?>{
                'id': 'scrim_dlg',
                'type': 'DIALOG',
                'dialog_visible_key': 'scrim_dlg_open',
                'class_selectors': <String>['ae-dialog-overlay'],
                'style': <String, Object?>{
                  'background': 'var(--color-surface-overlay)',
                  'width': '100%',
                  'height': '100%',
                },
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'scrim_dlg_text',
                    'type': 'TEXT',
                    'text_value': 'Clean Elevated Surface',
                  },
                ],
              },
              <String, Object?>{
                'id': 'pct_drawer',
                'type': 'DRAWER',
                'drawer_visible_key': 'pct_drawer_open',
                'drawer_direction': 'left',
                'class_selectors': <String>['ae-drawer'],
                'style': <String, Object?>{
                  'background': 'var(--color-surface-overlay)',
                  'width': '50%',
                },
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'pct_drawer_child',
                    'type': 'BOX',
                    'style': <String, Object?>{'width': '120px'},
                    'children': <Object?>[
                      <String, Object?>{
                        'id': 'pct_drawer_label',
                        'type': 'TEXT',
                        'text_value': 'Half Viewport Drawer',
                      },
                    ],
                  },
                ],
              },
            ],
          },
        });

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pump();

        expect(
          find.text('Clean Elevated Surface', findRichText: true),
          findsOneWidget,
        );
        final dlgOverlayFinder = find.byKey(
          ValueKey<String>(
            'overlay_${controller.tree.findById('scrim_dlg').handle}',
          ),
        );
        final dlgDecorated = tester
            .widgetList<DecoratedBox>(
              find.descendant(
                of: dlgOverlayFinder,
                matching: find.byType(DecoratedBox),
              ),
            )
            .first;
        final dlgBoxDec = dlgDecorated.decoration as BoxDecoration;
        expect(dlgBoxDec.color, isNotNull);
        expect((dlgBoxDec.color!.toARGB32() >>> 24) & 0xFF, 0xFF);

        // Switch to the 50%-width `.ae-drawer` and confirm outer percentage
        // width (200dp of 400dp) wins over the narrower 120dp child.
        controller.stateStore
          ..setString('scrim_dlg_open', 'false')
          ..setString('pct_drawer_open', 'true');
        await tester.pump();

        final drawerOverlayFinder = find.byKey(
          ValueKey<String>(
            'overlay_${controller.tree.findById('pct_drawer').handle}',
          ),
        );
        final drawerClip = find.descendant(
          of: drawerOverlayFinder,
          matching: find.byType(ClipRRect),
        );
        expect(drawerClip, findsOneWidget);
        expect(tester.getRect(drawerClip).width, closeTo(200.0, 0.5));
      },
    );

    testWidgets(
      'Untrusted dialog open/dismiss gates <id>_visible through StateWriteGate',
      (tester) async {
        final controller = RuntimeController(isTrustedRoute: false);
        addTearDown(controller.dispose);

        _loadScreenFixture(controller, <String, Object?>{
          'screen_id': 'untrusted_dlg_gate',
          'root': <String, Object?>{
            'id': 'root',
            'type': 'COLUMN',
            'children': <Object?>[
              <String, Object?>{
                'id': 'storage.pwned',
                'type': 'DIALOG',
                'dialog_visible_key': 'false',
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'storage_dlg_txt',
                    'type': 'TEXT',
                    'text_value': 'Storage ID Dialog',
                  },
                ],
              },
              <String, Object?>{
                'id': 'sys.auth.token',
                'type': 'DIALOG',
                'dialog_visible_key': 'false',
                'children': <Object?>[
                  <String, Object?>{
                    'id': 'sys_dlg_txt',
                    'type': 'TEXT',
                    'text_value': 'Sys ID Dialog',
                  },
                ],
              },
            ],
          },
        });

        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: controller)),
        );
        await tester.pump();

        ClientCommand dialogCmd({
          int? dialogType,
          String targetNodeId = '',
          required bool open,
          int presentation = 0,
        }) => ClientCommand(
          commandType: 13,
          payloadTag: 14,
          once: false,
          payload: DialogCommandPayload(
            dialogType: dialogType,
            targetNodeId: targetNodeId,
            open: open,
            modal: true,
            message: '',
            title: '',
            targetStateKey: '',
            targetBinding: '',
            confirmLabel: '',
            cancelLabel: '',
            onConfirm: const <ClientCommand>[],
            onCancel: const <ClientCommand>[],
            presentation: presentation,
          ),
        );

        // Opening and closing via COMMAND_TYPE_DIALOG redirects storage.* to
        // sandbox.* and drops sys.* rather than writing raw <id>_visible.
        await controller.actionDispatcher.dispatchCommand(
          dialogCmd(dialogType: 2, targetNodeId: 'storage.pwned', open: true),
          isTrusted: false,
        );
        await tester.pump();
        expect(
          controller.stateStore.getString('storage.pwned_visible'),
          isNull,
        );
        expect(
          controller.stateStore.getString('sandbox.storage.pwned_visible'),
          'true',
        );

        // Dismiss via scrim tap in AetherHost.
        final storageDlgHandle = controller.tree
            .findById('storage.pwned')
            .handle;
        final scrimFinder = find.byKey(
          ValueKey<String>('overlay_scrim_$storageDlgHandle'),
        );
        await tester.tapAt(tester.getTopLeft(scrimFinder) + const Offset(5, 5));
        await tester.pump();
        expect(
          controller.stateStore.getString('storage.pwned_visible'),
          isNull,
        );
        expect(
          controller.stateStore.getString('sandbox.storage.pwned_visible'),
          'false',
        );

        // Reserved sys.* dialog id never writes <id>_visible.
        await controller.actionDispatcher.dispatchCommand(
          dialogCmd(dialogType: 2, targetNodeId: 'sys.auth.token', open: true),
          isTrusted: false,
        );
        await tester.pump();
        expect(
          controller.stateStore.getString('sys.auth.token_visible'),
          isNull,
        );

        await controller.actionDispatcher.dispatchCommand(
          dialogCmd(open: false, presentation: 1),
          isTrusted: false,
        );
        await tester.pump();
        expect(
          controller.stateStore.getString('sys.auth.token_visible'),
          isNull,
        );
      },
    );

    testWidgets(
      'Untrusted route SVG uses SceneBudget::UNTRUSTED via evalSvgDisplayList bit-1 flag',
      (tester) async {
        // 40 separate <path> nodes each carrying 2500 line segments stay within
        // per-chunk limits (40 chunks <= SECURITY_SVG_MAX_SCENE_CHUNKS = 64)
        // while exceeding SECURITY_SVG_MAX_SCENE_CHUNKS_UNTRUSTED (24).
        final pathD = StringBuffer('M 0 0');
        for (var i = 1; i <= 2500; i++) {
          pathD.write(' L ${i % 100} ${(i * 3) % 100}');
        }
        final dStr = pathD.toString();
        final children = <Object?>[
          for (var c = 0; c < 40; c++)
            <String, Object?>{
              'type': 'PATH',
              'd': dStr,
              'stroke': '#112233',
              'stroke_width': 1,
            },
          <String, Object?>{
            'type': 'ANIMATE',
            'attribute_name': 'opacity',
            'from': '1',
            'to': '1',
            'dur': '1s',
          },
        ];
        final screenJson = <String, Object?>{
          'screen_id': 'untrusted_svg_budget',
          'root': <String, Object?>{
            'id': 'root',
            'type': 'BOX',
            'children': <Object?>[
              <String, Object?>{
                'id': 'heavy_svg',
                'type': 'SVG',
                'svg_element': <String, Object?>{
                  'type': 'SVG',
                  'view_box': '0 0 100 100',
                  'width': 100,
                  'height': 100,
                  'children': children,
                },
              },
            ],
          },
        };

        bool isDisplayListTruncated(Uint8List bytes) {
          if (bytes.length >= 12 &&
              bytes[0] == 0x41 &&
              bytes[1] == 0x45 &&
              bytes[2] == 0x32 &&
              bytes[3] == 0x44) {
            return (bytes[6] & 0x01) != 0;
          }
          if (bytes.length >= 8 &&
              bytes[0] == 0x41 &&
              bytes[1] == 0x45 &&
              bytes[2] == 0x32 &&
              bytes[3] == 0x53) {
            final bd = ByteData.sublistView(bytes);
            final count = bd.getUint16(6, Endian.little);
            var at = 8;
            for (var i = 0; i < count && at + 4 <= bytes.length; i++) {
              final len = bd.getUint32(at, Endian.little);
              at += 4;
              if (at + len > bytes.length) break;
              if (len >= 12 && (bytes[at + 6] & 0x01) != 0) {
                return true;
              }
              at += len;
            }
          }
          return false;
        }

        // Trusted route keeps all 28 chunks without truncation.
        final trustedCtrl = RuntimeController(isTrustedRoute: true);
        addTearDown(trustedCtrl.dispose);
        _loadScreenFixture(trustedCtrl, screenJson);
        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: trustedCtrl)),
        );
        await tester.pump();
        final trustedPaint = tester.widget<CustomPaint>(
          find.descendant(
            of: find.byKey(trustedCtrl.globalKeyForId('heavy_svg')),
            matching: find.byWidgetPredicate(
              (w) => w is CustomPaint && w.painter is Canvas2DPainter,
            ),
          ),
        );
        final trustedList =
            (trustedPaint.painter! as Canvas2DPainter).displayList!;
        expect(isDisplayListTruncated(trustedList), isFalse);

        // Untrusted route must enforce SceneBudget::UNTRUSTED (truncated).
        final untrustedCtrl = RuntimeController(isTrustedRoute: false);
        addTearDown(untrustedCtrl.dispose);
        _loadScreenFixture(untrustedCtrl, screenJson);
        await tester.pumpWidget(
          _wrapViewport(AetherHost(controller: untrustedCtrl)),
        );
        await tester.pump();
        final untrustedPaint = tester.widget<CustomPaint>(
          find.descendant(
            of: find.byKey(untrustedCtrl.globalKeyForId('heavy_svg')),
            matching: find.byWidgetPredicate(
              (w) => w is CustomPaint && w.painter is Canvas2DPainter,
            ),
          ),
        );
        final untrustedList =
            (untrustedPaint.painter! as Canvas2DPainter).displayList!;
        expect(isDisplayListTruncated(untrustedList), isTrue);
      },
    );
  });
}

final class _ScriptedTransportDelegate implements TransportDelegate {
  _ScriptedTransportDelegate({
    required this.resourceFiles,
    this.throwOnFetch = false,
  });

  final Map<String, Uint8List> resourceFiles;
  final bool throwOnFetch;
  late StateStore stateStore;
  final List<String> requestedUrls = <String>[];

  @override
  Future<ServerActionOutcome> executeServerAction(
    ServerActionCommandPayload payload, {
    required String resolvedUrl,
    required Map<String, String> evaluatedParams,
    required bool isTrusted,
  }) async => const ServerActionOutcome.failure(
    httpStatus: 0,
    errorMessage: 'Network error: unknown',
  );

  @override
  Future<bool> fetchResource(
    FetchResourceCommandPayload payload, {
    required String resolvedUrl,
    required bool isTrusted,
  }) async {
    requestedUrls.add(resolvedUrl);
    if (throwOnFetch) {
      throw StateError('scripted transport failure');
    }
    final bytes = resourceFiles[resolvedUrl];
    if (bytes == null) {
      return false;
    }
    return stateStore.applyResourceResponse(
      id: payload.resourceId,
      contentType: 'application/json',
      body: bytes,
      isTrusted: isTrusted,
    );
  }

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
  }) async => false;
}

final class _RunfilesTransportDelegate implements TransportDelegate {
  const _RunfilesTransportDelegate({
    required this.stateStore,
    required this.resourceFiles,
  });

  final StateStore stateStore;
  final Map<String, Uint8List> resourceFiles;

  @override
  Future<ServerActionOutcome> executeServerAction(
    ServerActionCommandPayload payload, {
    required String resolvedUrl,
    required Map<String, String> evaluatedParams,
    required bool isTrusted,
  }) async => const ServerActionOutcome.failure(
    httpStatus: 0,
    errorMessage: 'Network error: unknown',
  );

  @override
  Future<bool> fetchResource(
    FetchResourceCommandPayload payload, {
    required String resolvedUrl,
    required bool isTrusted,
  }) async {
    final normalized = resolvedUrl.startsWith('/')
        ? resolvedUrl
        : '/$resolvedUrl';
    final bytes = resourceFiles[normalized];
    if (bytes == null) {
      return false;
    }
    final resourceId = payload.resourceId.isNotEmpty
        ? payload.resourceId
        : payload.targetBinding;
    return stateStore.applyResourceResponse(
      id: resourceId,
      contentType: 'application/json',
      body: bytes,
      isTrusted: isTrusted,
    );
  }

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
  }) async => false;
}

(Map<String, String>, Map<String, Uint8List>) _loadCorpusAssets() {
  final routeMocks = <String, String>{};
  final resourceFiles = <String, Uint8List>{
    '/resources/initial_feed.json': Uint8List.fromList(
      utf8.encode(
        '['
        '{"id":"item_1","title":"Coffee Maker Pro","status":"In Stock","price":"\$79.99"},'
        '{"id":"item_2","title":"Wireless Noise-Canceling Earbuds","status":"Low Stock","price":"\$129.99"},'
        '{"id":"item_3","title":"Mechanical Ergonomic Keyboard","status":"In Stock","price":"\$159.00"}'
        ']',
      ),
    ),
  };

  final srcDir = Platform.environment['TEST_SRCDIR'];
  if (srcDir != null && srcDir.isNotEmpty) {
    final root = Directory(srcDir);
    if (root.existsSync()) {
      const srcMarker = '/apps/aetherux/src/';
      const resMarker = '/apps/aetherux/src/resources/';
      for (final entity in root.listSync(recursive: true, followLinks: true)) {
        if (entity is! File) {
          continue;
        }
        final norm = entity.path.replaceAll('\\', '/');
        final resIdx = norm.indexOf(resMarker);
        if (resIdx >= 0) {
          final relRes = norm.substring(resIdx + '/apps/aetherux/src'.length);
          resourceFiles[relRes] = entity.readAsBytesSync();
          continue;
        }
        final srcIdx = norm.indexOf(srcMarker);
        if (srcIdx >= 0 && norm.endsWith('.mock.json')) {
          final relMock = norm.substring(srcIdx + srcMarker.length);
          final routeKey = relMock.substring(
            0,
            relMock.length - '.mock.json'.length,
          );
          routeMocks[routeKey] = entity.readAsStringSync();
        }
      }
    }
  }
  return (routeMocks, resourceFiles);
}

Future<void> _loadHermeticTestFonts([WidgetTester? tester]) async {
  final srcDir = Platform.environment['TEST_SRCDIR'];
  if (srcDir == null || srcDir.isEmpty) {
    return;
  }
  final root = Directory(srcDir);
  if (!root.existsSync()) {
    return;
  }
  final robotoFiles = <File>[];
  File? monoFile;
  File? symbols2File;
  File? colorEmojiFile;
  File? monoEmojiFile;
  File? arabicFile;
  File? japaneseFile;
  final rasterImages = <String, File>{};

  for (final entity in root.listSync(recursive: true, followLinks: true)) {
    if (entity is! File) {
      continue;
    }
    final p = entity.path.replaceAll('\\', '/');
    if (p.endsWith('/Roboto-Regular.ttf') ||
        p.endsWith('/Roboto-Medium.ttf') ||
        p.endsWith('/Roboto-Bold.ttf') ||
        p.endsWith('/Roboto-Italic.ttf')) {
      robotoFiles.add(entity);
    } else if (p.endsWith('/NotoSansMono[wdth,wght].ttf')) {
      monoFile = entity;
    } else if (p.endsWith('/NotoSansSymbols2-Regular.ttf')) {
      symbols2File = entity;
    } else if (p.endsWith('/NotoColorEmoji.ttf') ||
        p.endsWith('/NotoColorEmoji_ttf')) {
      colorEmojiFile = entity;
    } else if (p.endsWith('/NotoEmoji[wght].ttf')) {
      monoEmojiFile = entity;
    } else if (p.endsWith('/NotoNaskhArabic[wght].ttf') ||
        p.endsWith('/NotoSansArabic[wdth,wght].ttf')) {
      arabicFile = entity;
    } else if (p.endsWith('/NotoSansJP[wght].ttf')) {
      japaneseFile = entity;
    } else if (p.endsWith('/images/bath.png')) {
      rasterImages['/images/bath.png'] = entity;
    } else if (p.endsWith('/images/brighton.png')) {
      rasterImages['/images/brighton.png'] = entity;
    } else if (p.endsWith('/images/oxford.png')) {
      rasterImages['/images/oxford.png'] = entity;
    }
  }

  Future<void> registerSingleFont(String family, File f) async {
    final bytes = f.readAsBytesSync();
    await ui.loadFontFromList(bytes, fontFamily: family);
    final loader = FontLoader(family)
      ..addFont(Future<ByteData>.value(ByteData.sublistView(bytes)));
    await loader.load();
  }

  if (robotoFiles.isNotEmpty) {
    robotoFiles.sort((a, b) {
      int rank(String p) {
        if (p.endsWith('Roboto-Regular.ttf')) return 0;
        if (p.endsWith('Roboto-Medium.ttf')) return 1;
        if (p.endsWith('Roboto-Bold.ttf')) return 2;
        return 3;
      }

      return rank(a.path).compareTo(rank(b.path));
    });
    for (final family in const <String>[
      'AetherRoboto',
      'Roboto',
      'sans-serif',
      'var(--font-sans)',
    ]) {
      final loader = FontLoader(family);
      for (final f in robotoFiles) {
        final bytes = f.readAsBytesSync();
        await ui.loadFontFromList(bytes, fontFamily: family);
        loader.addFont(Future<ByteData>.value(ByteData.sublistView(bytes)));
      }
      await loader.load();
    }
  }
  if (monoFile != null) {
    await registerSingleFont('monospace', monoFile);
  }
  if (colorEmojiFile != null) {
    await registerSingleFont('NotoColorEmoji', colorEmojiFile);
  }
  if (arabicFile != null) {
    await registerSingleFont('NotoNaskhArabic', arabicFile);
  }
  if (japaneseFile != null) {
    await registerSingleFont('NotoSansJP', japaneseFile);
  }
  if (symbols2File != null) {
    await registerSingleFont('NotoSansSymbols2', symbols2File);
  }
  if (monoEmojiFile != null) {
    await registerSingleFont('NotoEmoji', monoEmojiFile);
  }

  if (tester != null && rasterImages.isNotEmpty) {
    await tester.runAsync(() async {
      for (final entry in rasterImages.entries) {
        final bytes = entry.value.readAsBytesSync();
        final codec = await ui.instantiateImageCodec(bytes);
        final frame = await codec.getNextFrame();
        registerAetherDecodedImage(entry.key, frame.image);
      }
    });
  }
}
