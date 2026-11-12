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

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:aether_flutter_devtools/aether_flutter_devtools.dart';
import 'package:aether_flutter/aether_flutter.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

/// Agent tools on Flutter (`agent_tool_bridge.dart` over
/// `core/src/agent_tools.rs`), mirroring `AgentToolsTest.kt`.

Map<String, Object?> _setState(String key, String eventPath) =>
    <String, Object?>{
      'type': 'SET_STATE',
      'key': key,
      'value_expr': <String, Object?>{'ident': eventPath},
    };

Map<String, Object?> _searchTool({
  String form = '',
  bool guarded = false,
  bool autoSubmit = false,
}) => <String, Object?>{
  'name': 'search_flights_between_two_airports',
  'wire_name': 'search_flights',
  'description': 'Search for flights.',
  'parameters': <Object?>[
    <String, Object?>{
      'name': 'origin_airport_code',
      'wire_name': 'origin',
      'type': 'string',
      'required': true,
      'bound_state_key': 'origin',
      'bound_node_id': 'origin_input',
    },
  ],
  'on_execute': <String, Object?>{
    'trigger': 'onExecute',
    'commands': <Object?>[
      _setState('searched', r'$event.args.origin_airport_code'),
    ],
  },
  'result_expr': <String, Object?>{'ident': 'searched'},
  if (guarded) 'availability_guard': <String, Object?>{'ident': 'loggedIn'},
  'read_only_hint': true,
  'exposed_to': <Object?>['com.example.agent'],
  'source_form_node_id': form,
  'auto_submit': autoSubmit,
};

RuntimeController _applied(
  Map<String, Object?> tool, {
  String screenId = 'agent_tools',
}) {
  final ctrl = RuntimeController();
  addTearDown(ctrl.dispose);
  ctrl.loadLayoutBytes(
    FlutterDevtools.buildLayoutResponse(<String, Object?>{
      'screen_id': screenId,
      'agent_tools': <Object?>[tool],
      'root': <String, Object?>{
        'type': 'NODE_TYPE_BOX',
        'id': 'root',
        'children': <Object?>[
          <String, Object?>{
            'type': 'NODE_TYPE_BOX',
            'id': 'search_form',
            'actions': <Object?>[
              <String, Object?>{
                'trigger': 'onSubmit',
                'commands': <Object?>[_setState('submitted', r'$event.type')],
              },
            ],
          },
        ],
      },
    }),
  );
  return ctrl;
}

Future<void> _flush() => Future<void>.delayed(Duration.zero);

File _findCorpusRunfile(String relativeSuffix) {
  for (final prefix in <String>['', '../', '../../', '../../../']) {
    final f = File('$prefix$relativeSuffix');
    if (f.existsSync()) {
      return f;
    }
  }
  final srcDir = Platform.environment['TEST_SRCDIR'];
  if (srcDir != null && srcDir.isNotEmpty) {
    for (final entity in Directory(
      srcDir,
    ).listSync(recursive: true, followLinks: true)) {
      if (entity is File &&
          entity.path.replaceAll(r'\', '/').endsWith(relativeSuffix)) {
        return entity;
      }
    }
  }
  throw StateError('$relativeSuffix not found in runfiles');
}

final class _TrackedCall {
  bool settled = false;
  String? result;
  String? error;
  Future<void> done = Future<void>.value();
}

/// The shape `agent_tools_codegen.dart_tool_descriptors` emits
/// (`lib/mcp/aether_generated_tools.dart`).
abstract final class _GeneratedTools {
  static const List<AgentToolDescriptor> all = [
    AgentToolDescriptor(
      name: 'search_flights',
      wireName: 'search_flights',
      title: 'Search flights',
      description: 'Search for \'cheap\' flights. \$x',
      executionScope: 'foreground',
      readOnlyHint: true,
      consequentialHint: false,
      parameters: [
        AgentToolParam(
          name: 'cabin',
          wireName: 'cabin',
          description: '',
          type: 'string',
          required: false,
          enumValues: ['eco', 'biz'],
        ),
        AgentToolParam(
          name: 'filters',
          wireName: 'filters',
          description: '',
          type: 'object',
          required: false,
          properties: [
            AgentToolParam(
              name: 'max.price',
              wireName: 'max.price',
              description: '',
              type: 'number',
              required: false,
            ),
          ],
        ),
      ],
    ),
  ];
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('generated descriptors are constants', () {
    final tool = _GeneratedTools.all.single;
    expect(tool.description, r"Search for 'cheap' flights. $x");
    expect(tool.available, isTrue);
    expect(tool.parameters.first.enumValues, <String>['eco', 'biz']);
    expect(tool.parameters.last.properties.single.type, 'number');
  });

  test('catalog follows the availability guard', () async {
    final ctrl = _applied(_searchTool(guarded: true));
    final bridge = ctrl.agentTools;

    final tool = bridge.tools.value.single;
    expect(tool.name, 'search_flights_between_two_airports');
    expect(tool.wireName, 'search_flights');
    expect(tool.description, 'Search for flights.');
    expect(tool.readOnlyHint, isTrue);
    expect(tool.exposedTo, <String>['com.example.agent']);
    expect(tool.available, isFalse);
    expect(tool.parameters.single.wireName, 'origin');
    expect(tool.parameters.single.required, isTrue);
    expect(bridge.availableTools.value, isEmpty);
    expect(AgentToolBridge.active, same(bridge));

    var notified = 0;
    bridge.availableTools.addListener(() => notified++);
    ctrl.stateStore.setJson('loggedIn', true);
    await _flush();
    expect(bridge.tools.value.single.available, isTrue);
    expect(bridge.availableTools.value.single.wireName, 'search_flights');
    expect(notified, 1);

    // An unrelated write republishes nothing.
    ctrl.stateStore.setString('unrelated', 'x');
    await _flush();
    expect(notified, 1);

    await expectLater(
      bridge.invokeTool('search_flights', <String, Object?>{'origin': 'SFO'}),
      completion('SFO'),
    );
    ctrl.stateStore.setJson('loggedIn', false);
    await _flush();
    await expectLater(
      bridge.invokeTool('search_flights', <String, Object?>{'origin': 'SFO'}),
      throwsA(isA<AgentToolException>()),
    );
  });

  test(
    'invokeTool maps wire names, writes bound state, runs on_execute',
    () async {
      final ctrl = _applied(_searchTool());
      final field = ctrl.textControllerFor('origin_input', '');

      final result = await ctrl.agentTools.invokeTool(
        'search_flights',
        <String, Object?>{'origin': 'SFO'},
      );
      expect(result, 'SFO');
      expect(ctrl.stateStore.getString('origin'), 'SFO');
      expect(ctrl.stateStore.getString('searched'), 'SFO');
      expect(field.text, 'SFO');

      // The author's name works too.
      expect(
        await ctrl.agentTools.invokeToolJson(
          'search_flights_between_two_airports',
          '{"origin":"JFK"}',
        ),
        'JFK',
      );
    },
  );

  test('invokeTool refuses bad calls with a message for the agent', () async {
    final ctrl = _applied(_searchTool());
    final bridge = ctrl.agentTools;

    Future<String> message(Future<String> call) async {
      try {
        await call;
      } on AgentToolException catch (e) {
        return e.message;
      }
      return '';
    }

    expect(await message(bridge.invokeTool('nope')), contains('Unknown tool'));
    expect(
      await message(bridge.invokeTool('search_flights')),
      contains('Missing required argument: origin'),
    );
    expect(
      await message(bridge.invokeToolJson('search_flights', '[1]')),
      contains('JSON object'),
    );
    expect(
      await message(
        bridge.invokeTool('search_flights', <String, Object?>{
          'origin': Object(),
        }),
      ),
      contains('not JSON'),
    );
    expect(ctrl.stateStore.getString('searched'), isNull);
  });

  test('a form-linked tool without autoSubmit waits for the user', () async {
    final ctrl = _applied(_searchTool(form: 'search_form'));
    final bridge = ctrl.agentTools;

    final first = bridge.invokeTool('search_flights', <String, Object?>{
      'origin': 'LAX',
    });
    final firstOutcome = first.then<Object?>(
      (v) => v,
      onError: (Object e) => e,
    );
    final second = bridge.invokeTool('search_flights', <String, Object?>{
      'origin': 'SFO',
    });
    await _flush();
    // The form is filled; nothing ran yet.
    expect(ctrl.stateStore.getString('origin'), 'SFO');
    expect(ctrl.stateStore.getString('searched'), isNull);
    final superseded = await firstOutcome;
    expect(superseded, isA<AgentToolException>());
    expect((superseded! as AgentToolException).message, contains('Superseded'));

    // Another form's submission does not count.
    bridge.onFormSubmitted('other_form');
    await _flush();
    expect(ctrl.stateStore.getString('searched'), isNull);

    bridge.onFormSubmitted('search_form');
    expect(await second, 'SFO');
    expect(ctrl.stateStore.getString('searched'), 'SFO');
  });

  test('a waiting call fails when the screen changes', () async {
    final ctrl = _applied(_searchTool(form: 'search_form'));
    final call = ctrl.agentTools.invokeTool('search_flights', <String, Object?>{
      'origin': 'SFO',
    });
    final outcome = call.then<Object?>((v) => v, onError: (Object e) => e);
    ctrl.loadLayoutBytes(
      FlutterDevtools.buildLayoutResponse(<String, Object?>{
        'screen_id': 'no_tools',
        'root': <String, Object?>{'type': 'NODE_TYPE_BOX', 'id': 'root'},
      }),
    );
    final error = await outcome;
    expect(error, isA<AgentToolException>());
    expect(ctrl.agentTools.tools.value, isEmpty);
  });

  test('autoSubmit runs on_execute without waiting', () async {
    final ctrl = _applied(_searchTool(form: 'search_form', autoSubmit: true));
    expect(
      await ctrl.agentTools.invokeTool('search_flights', <String, Object?>{
        'origin': 'SEA',
      }),
      'SEA',
    );
  });

  test('the method channel forwards to the active screen', () async {
    final ctrl = _applied(_searchTool(), screenId: 'agent_tools_channel');
    expect(AgentToolBridge.active, same(ctrl.agentTools));
    const codec = StandardMethodCodec();
    final messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;

    Future<Object?> call(String method, [Object? args]) async {
      final completer = Completer<Object?>();
      await messenger.handlePlatformMessage(
        AgentToolBridge.channelName,
        codec.encodeMethodCall(MethodCall(method, args)),
        (reply) {
          try {
            completer.complete(codec.decodeEnvelope(reply!));
          } on PlatformException catch (e) {
            completer.complete(e);
          }
        },
      );
      return completer.future;
    }

    final listed = jsonDecode((await call('listTools'))! as String) as List;
    expect((listed.single as Map)['wireName'], 'search_flights');
    expect(
      await call('invokeTool', <String, Object?>{
        'name': 'search_flights',
        'arguments': '{"origin":"BOS"}',
      }),
      'BOS',
    );
    expect(
      await call('invokeTool', <String, Object?>{
        'name': 'search_flights',
        'arguments': <String, Object?>{'origin': 'ORD'},
      }),
      'ORD',
    );
    final refused = await call('invokeTool', <String, Object?>{
      'name': 'search_flights',
    });
    expect(refused, isA<PlatformException>());
    expect((refused! as PlatformException).code, 'agent_tool_error');

    ctrl.dispose();
    expect(AgentToolBridge.active, isNull);
    expect(await call('listTools'), '[]');
  });

  test('unbound form field is filled and collected after invokeTool', () async {
    final ctrl = RuntimeController();
    addTearDown(ctrl.dispose);
    ctrl.loadLayoutBytes(
      FlutterDevtools.buildLayoutResponse(<String, Object?>{
        'screen_id': 'agent_tools_unbound',
        'agent_tools': <Object?>[
          <String, Object?>{
            'name': 'book_ticket',
            'description': 'Book a ticket.',
            'source_form_node_id': 'ticket_form',
            'parameters': <Object?>[
              <String, Object?>{
                'name': 'city',
                'type': 'string',
                'required': true,
                'bound_node_id': 'city_in',
              },
            ],
          },
        ],
        'root': <String, Object?>{
          'type': 'NODE_TYPE_BOX',
          'id': 'root',
          'children': <Object?>[
            <String, Object?>{
              'type': 'NODE_TYPE_BOX',
              'id': 'ticket_form',
              'semantic_tag': 'SEMANTIC_TAG_FORM',
              'children': <Object?>[
                <String, Object?>{
                  'type': 'NODE_TYPE_INPUT',
                  'id': 'city_in',
                  'form_field_name': 'departure_city',
                },
              ],
            },
          ],
        },
      }),
    );

    final call = ctrl.agentTools.invokeTool('book_ticket', <String, Object?>{
      'city': 'SFO',
    });
    await _flush();
    expect(ctrl.collectFormData('ticket_form')['departure_city'], 'SFO');
    ctrl.agentTools.onFormSubmitted('ticket_form');
    expect(await call, contains('"city":"SFO"'));
  });

  test('lazy sub-screens expose tools in mount order with root winning', () async {
    final root = RuntimeController();
    addTearDown(root.dispose);
    root.loadLayoutBytes(
      FlutterDevtools.buildLayoutResponse(<String, Object?>{
        'screen_id': 'lazy_root_empty',
        'root': <String, Object?>{'type': 'NODE_TYPE_BOX', 'id': 'root'},
      }),
    );
    expect(root.agentTools.tools.value, isEmpty);

    final sub1 = root.createSubViewportController();
    sub1.loadLayoutBytes(
      FlutterDevtools.buildLayoutResponse(<String, Object?>{
        'screen_id': 'lazy_sub_1',
        'agent_tools': <Object?>[
          <String, Object?>{
            ..._searchTool(guarded: true),
            'name': 'lazy_search',
            'wire_name': 'lazy_search',
          },
        ],
        'root': <String, Object?>{'type': 'NODE_TYPE_BOX', 'id': 'sub_root'},
      }),
    );
    root.agentTools.addSource(sub1);
    expect(root.agentTools.tools.value.map((t) => t.wireName), <String>[
      'lazy_search',
    ]);
    expect(root.agentTools.tools.value.single.available, isFalse);

    // Guard flips through the shared StateStore even though root has no tools.
    root.stateStore.setJson('loggedIn', true);
    await _flush();
    expect(root.agentTools.tools.value.single.available, isTrue);

    final subField = sub1.textControllerFor('origin_input', '');
    expect(
      await root.agentTools.invokeTool('lazy_search', <String, Object?>{
        'origin': 'DEN',
      }),
      'DEN',
    );
    expect(subField.text, 'DEN');

    sub1.dispose();
    expect(root.agentTools.tools.value, isEmpty);

    // Duplicate wireName: root wins (even when guarded off), then mount order.
    root.stateStore.setJson('loggedIn', false);
    root.loadLayoutBytes(
      FlutterDevtools.buildLayoutResponse(<String, Object?>{
        'screen_id': 'lazy_root_with_tool',
        'agent_tools': <Object?>[
          <String, Object?>{
            ..._searchTool(guarded: true),
            'description': 'root_desc',
          },
        ],
        'root': <String, Object?>{'type': 'NODE_TYPE_BOX', 'id': 'root'},
      }),
    );

    final subA = root.createSubViewportController();
    subA.loadLayoutBytes(
      FlutterDevtools.buildLayoutResponse(<String, Object?>{
        'screen_id': 'lazy_sub_dup_a',
        'agent_tools': <Object?>[
          <String, Object?>{..._searchTool(), 'description': 'sub_a_desc'},
          <String, Object?>{
            ..._searchTool(form: 'shared_form'),
            'name': 'shared_lazy',
            'wire_name': 'shared_lazy',
            'description': 'first_lazy',
          },
        ],
        'root': <String, Object?>{'type': 'NODE_TYPE_BOX', 'id': 'sub_a'},
      }),
    );
    final subB = root.createSubViewportController();
    subB.loadLayoutBytes(
      FlutterDevtools.buildLayoutResponse(<String, Object?>{
        'screen_id': 'lazy_sub_dup_b',
        'agent_tools': <Object?>[
          <String, Object?>{
            ..._searchTool(form: 'shared_form'),
            'name': 'shared_lazy',
            'wire_name': 'shared_lazy',
            'description': 'second_lazy',
          },
        ],
        'root': <String, Object?>{'type': 'NODE_TYPE_BOX', 'id': 'sub_b'},
      }),
    );
    root.agentTools.addSource(subA);
    root.agentTools.addSource(subB);

    expect(root.agentTools.tools.value.map((t) => t.wireName), <String>[
      'search_flights',
      'shared_lazy',
    ]);
    expect(root.agentTools.tools.value[0].description, 'root_desc');
    expect(root.agentTools.tools.value[0].available, isFalse);
    expect(root.agentTools.tools.value[1].description, 'first_lazy');

    // Guarded root tool is not shadowed by subA's available duplicate.
    await expectLater(
      root.agentTools.invokeTool('search_flights', <String, Object?>{
        'origin': 'SFO',
      }),
      throwsA(
        isA<AgentToolException>().having(
          (e) => e.message,
          'message',
          contains('not available'),
        ),
      ),
    );

    // Form submit on subB does not satisfy subA's pending call; unmounting
    // subA cancels subA's call and promotes subB.
    final waitingA = root.agentTools
        .invokeTool('shared_lazy', <String, Object?>{'origin': 'PDX'})
        .then<Object?>((v) => v, onError: (Object e) => e);
    await _flush();
    subB.agentTools.onFormSubmitted('shared_form');
    await _flush();
    subA.dispose();
    final errA = await waitingA;
    expect(errA, isA<AgentToolException>());
    expect((errA! as AgentToolException).message, contains('screen changed'));
    expect(root.agentTools.tools.value.last.description, 'second_lazy');

    final waitingB = root.agentTools.invokeTool(
      'shared_lazy',
      <String, Object?>{'origin': 'SEA'},
    );
    await _flush();
    subB.agentTools.onFormSubmitted('shared_form');
    expect(await waitingB, 'SEA');
    subB.dispose();
  });

  test('replays shared agent tools conformance corpus', () async {
    final corpus = jsonDecode(
      _findCorpusRunfile('conformance/testdata/agent_tools_corpus.json')
          .readAsStringSync(),
    ) as Map<String, Object?>;
    final cases = (corpus['cases']! as List<Object?>)
        .cast<Map<String, Object?>>();
    expect(cases.length, greaterThanOrEqualTo(7));

    for (final testCase in cases) {
      final caseId = testCase['id']! as String;
      final isTrusted = testCase['is_trusted']! as bool;
      final store = StateStore(isTrusted: isTrusted);
      final initialState =
          (testCase['initial_state'] as Map<String, Object?>? ??
                  const <String, Object?>{})
              .cast<String, String>();
      for (final entry in initialState.entries) {
        store.setString(entry.key, entry.value);
      }

      final root = RuntimeController(stateStore: store);
      final subSlots = <String, RuntimeController>{};
      final pendingCalls = <String, _TrackedCall>{};

      try {
        root.loadLayoutBytes(
          base64Decode(testCase['screen_pb_base64']! as String),
        );
        await _flush();

        final subScreens =
            (testCase['sub_screens'] as Map<String, Object?>? ??
                    const <String, Object?>{})
                .cast<String, Map<String, Object?>>();
        final steps = (testCase['steps']! as List<Object?>)
            .cast<Map<String, Object?>>();

        for (var stepIdx = 0; stepIdx < steps.length; stepIdx++) {
          final step = steps[stepIdx];
          final op = step['op']! as String;
          final ctx = '[$caseId step $stepIdx $op]';

          switch (op) {
            case 'assert_catalog':
              await _flush();
              final cat = root.agentTools.tools.value;
              final expectedAll = (step['all_wire_names']! as List<Object?>)
                  .cast<String>();
              final expectedAvail =
                  (step['available_wire_names']! as List<Object?>)
                      .cast<String>();
              expect(
                cat.map((t) => t.wireName).toList(),
                expectedAll,
                reason: '$ctx all_wire_names',
              );
              expect(
                cat.where((t) => t.available).map((t) => t.wireName).toList(),
                expectedAvail,
                reason: '$ctx available_wire_names',
              );
              expect(
                root.agentTools.availableTools.value
                    .map((t) => t.wireName)
                    .toList(),
                expectedAvail,
                reason: '$ctx availableTools notifier',
              );
              final expTools = (step['expected_tools'] as List<Object?>?)
                  ?.cast<Map<String, Object?>>();
              if (expTools != null && expTools.isNotEmpty) {
                expect(
                  cat.length,
                  expTools.length,
                  reason: '$ctx expected_tools count',
                );
                for (var i = 0; i < expTools.length; i++) {
                  final exp = expTools[i];
                  final got = cat[i];
                  expect(got.name, exp['name'], reason: '$ctx tool[$i].name');
                  expect(
                    got.wireName,
                    exp['wire_name'],
                    reason: '$ctx tool[$i].wireName',
                  );
                  expect(
                    got.description,
                    exp['description'],
                    reason: '$ctx tool[$i].description',
                  );
                  expect(
                    got.available,
                    exp['available'],
                    reason: '$ctx tool[$i].available',
                  );
                  expect(
                    got.consequentialHint,
                    (exp['consequential_hint'] as bool?) ?? false,
                    reason: '$ctx tool[$i].consequentialHint',
                  );
                  expect(
                    got.readOnlyHint,
                    (exp['read_only_hint'] as bool?) ?? false,
                    reason: '$ctx tool[$i].readOnlyHint',
                  );
                }
              }

            case 'set_state':
              final key = step['key']! as String;
              final value = step['value']! as String;
              if ((step['is_json'] as bool?) ?? false) {
                store.setJson(key, jsonDecode(value));
              } else {
                store.setString(key, value);
              }
              await _flush();

            case 'edit_control':
              final vpId = step['viewport']! as String;
              final formId = step['form_id']! as String;
              final stateKey = (step['state_key'] as String?) ?? '';
              final implicitKey = (step['implicit_state_key'] as String?) ?? '';
              final value = step['value']! as String;
              if (stateKey.isNotEmpty) {
                store.writeGated(
                  key: stateKey,
                  value: value,
                  source: StateWriteSource.layoutCommand,
                  isTrusted: isTrusted,
                );
              } else if (implicitKey.isNotEmpty) {
                final slotCtrl = vpId == 'root' ? root : subSlots[vpId]!;
                slotCtrl.setFormFieldValue(formId, implicitKey, value);
              }
              await _flush();

            case 'assert_state':
              final expected = (step['expected']! as Map<String, Object?>)
                  .cast<String, String>();
              for (final entry in expected.entries) {
                final actual = store.getString(entry.key);
                if (entry.value == '__ABSENT__') {
                  expect(
                    actual,
                    isNull,
                    reason: '$ctx state[${entry.key}] should be absent',
                  );
                } else {
                  expect(
                    actual,
                    entry.value,
                    reason: '$ctx state[${entry.key}]',
                  );
                }
              }

            case 'invoke_ok':
              final got = await root.agentTools.invokeToolJson(
                step['tool']! as String,
                step['args_json']! as String,
              );
              await _flush();
              expect(got, step['expected_result']! as String, reason: ctx);

            case 'invoke_err':
              String? errMsg;
              try {
                await root.agentTools.invokeToolJson(
                  step['tool']! as String,
                  step['args_json']! as String,
                );
              } on AgentToolException catch (e) {
                errMsg = e.message;
              }
              await _flush();
              expect(errMsg, isNotNull, reason: '$ctx expected error');
              expect(
                errMsg,
                contains(step['expected_error_substring']! as String),
                reason: ctx,
              );

            case 'start_pending_invoke':
              final callId = step['call_id']! as String;
              final tracked = _TrackedCall();
              tracked.done = root.agentTools
                  .invokeToolJson(
                    step['tool']! as String,
                    step['args_json']! as String,
                  )
                  .then(
                    (res) {
                      tracked.settled = true;
                      tracked.result = res;
                    },
                    onError: (Object err) {
                      tracked.settled = true;
                      tracked.error = err is AgentToolException
                          ? err.message
                          : err.toString();
                    },
                  );
              await _flush();
              pendingCalls[callId] = tracked;

            case 'assert_pending':
              final callId = step['call_id']! as String;
              final tracked = pendingCalls[callId]!;
              expect(
                tracked.settled,
                isFalse,
                reason: '$ctx expected $callId still pending',
              );

            case 'submit_form':
              final vpId = step['viewport']! as String;
              final formId = step['form_id']! as String;
              final slotCtrl = vpId == 'root' ? root : subSlots[vpId];
              if (slotCtrl != null) {
                final formNode = slotCtrl.tree.findById(formId);
                if (slotCtrl.tree.isValid(formNode)) {
                  await slotCtrl.submitForm(formId);
                } else {
                  root.agentTools.onFormSubmittedFor(slotCtrl, formId);
                }
              }
              await _flush();

            case 'await_call_ok':
              final callId = step['call_id']! as String;
              final tracked = pendingCalls[callId]!;
              await tracked.done;
              await _flush();
              expect(
                tracked.error,
                isNull,
                reason: '$ctx unexpected error: ${tracked.error}',
              );
              expect(
                tracked.result,
                step['expected_result']! as String,
                reason: ctx,
              );

            case 'await_call_err':
              final callId = step['call_id']! as String;
              final tracked = pendingCalls[callId]!;
              await tracked.done;
              await _flush();
              expect(tracked.error, isNotNull, reason: '$ctx expected error');
              expect(
                tracked.error,
                contains(step['expected_error_substring']! as String),
                reason: ctx,
              );

            case 'mount_sub_screen':
              final slotId = step['slot']! as String;
              final subId = step['sub_screen_id']! as String;
              final subPb = base64Decode(
                subScreens[subId]!['screen_pb_base64']! as String,
              );
              final existing = subSlots[slotId];
              if (existing != null) {
                existing.loadLayoutBytes(subPb);
              } else {
                final subCtrl = root.createSubViewportController();
                subCtrl.loadLayoutBytes(subPb);
                root.agentTools.addSource(subCtrl);
                subSlots[slotId] = subCtrl;
              }
              await _flush();

            case 'unmount_sub_screen':
              final slotId = step['slot']! as String;
              subSlots.remove(slotId)?.dispose();
              await _flush();

            case 'replace_root_screen':
              final subId = step['sub_screen_id']! as String;
              final subPb = base64Decode(
                subScreens[subId]!['screen_pb_base64']! as String,
              );
              root.loadLayoutBytes(subPb);
              await _flush();

            default:
              fail('$ctx unhandled step op $op');
          }
        }
      } finally {
        for (final sub in subSlots.values) {
          sub.dispose();
        }
        root.dispose();
        store.dispose();
      }
    }
  });
}
