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

/// Agent tools (`useTool`, `UIScreen.agent_tools`) on Flutter, mirroring
/// Android (`AgentTools.kt`), iOS (`Intents.swift`), and web
/// (`runtime/src/plugins/webmcp.ts`).
///
/// The Rust core (`core/src/agent_tools.rs`, bridged through `c_bridge.rs`)
/// owns the catalog and each tool's availability, the wire-name to author-name
/// argument mapping, the gated `bound_state_key` writes, `$event` binding, and
/// `result_expr` evaluation. This module owns the Flutter side: following the
/// shown screen, filling bound text fields, running `on_execute` through the
/// controller's [ActionDispatcher], waiting for the user to submit a
/// form-linked tool without `autoSubmit` (Chrome's declarative WebMCP
/// semantics), and the `com.google.aetherux/agent_tools` method channel the
/// host app's AppFunctions / App Intents forward to.
library;

import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

import '../protocol/client_protocol.dart';
import '../widgets/runtime_controller.dart';

/// One parameter of an agent tool.
@immutable
final class AgentToolParam {
  /// Creates a parameter descriptor.
  const AgentToolParam({
    required this.name,
    required this.wireName,
    this.description = '',
    this.type = 'string',
    this.required = false,
    this.enumValues = const <String>[],
    this.properties = const <AgentToolParam>[],
  });

  /// Decodes one parameter of the core's catalog JSON.
  factory AgentToolParam.fromJson(Map<String, Object?> json) => AgentToolParam(
    name: _str(json['name']),
    wireName: _str(json['wireName'], _str(json['name'])),
    description: _str(json['description']),
    type: _str(json['type'], 'string'),
    required: json['required'] == true,
    enumValues: _strList(json['enumValues']),
    properties: _params(json['properties']),
  );

  /// The author's name.
  final String name;

  /// The name agents see (`wire_name`, AE1098; [name] when it fits).
  final String wireName;

  final String description;

  /// The JSON Schema type (`string`, `number`, `integer`, `boolean`, `array`,
  /// `object`).
  final String type;
  final bool required;
  final List<String> enumValues;

  /// The properties of an `object` parameter.
  final List<AgentToolParam> properties;
}

/// One agent tool: generated from the app's screens
/// (`lib/mcp/aether_generated_tools.dart`) or read from the shown screen's
/// catalog ([AgentToolBridge.tools]).
@immutable
final class AgentToolDescriptor {
  /// Creates a tool descriptor.
  const AgentToolDescriptor({
    required this.name,
    required this.wireName,
    this.title = '',
    this.description = '',
    this.executionScope = 'foreground',
    this.readOnlyHint = false,
    this.consequentialHint = false,
    this.untrustedContentHint = false,
    this.exposedTo = const <String>[],
    this.parameters = const <AgentToolParam>[],
    this.available = true,
    this.sourceFormNodeId = '',
    this.autoSubmit = false,
  });

  /// Decodes one tool of the core's catalog JSON.
  factory AgentToolDescriptor.fromJson(Map<String, Object?> json) =>
      AgentToolDescriptor(
        name: _str(json['name']),
        wireName: _str(json['wireName'], _str(json['name'])),
        title: _str(json['title']),
        description: _str(json['description']),
        executionScope: _str(json['executionScope'], 'foreground'),
        readOnlyHint: json['readOnlyHint'] == true,
        consequentialHint: json['consequentialHint'] == true,
        untrustedContentHint: json['untrustedContentHint'] == true,
        exposedTo: _strList(json['exposedTo']),
        parameters: _params(json['parameters']),
        available: json['available'] != false,
        sourceFormNodeId: _str(json['sourceFormNodeId']),
        autoSubmit: json['autoSubmit'] == true,
      );

  /// The author's name.
  final String name;

  /// The name agents see (`wire_name`, AE1098; [name] when it fits).
  final String wireName;

  final String title;
  final String description;

  /// `foreground` or `background`.
  final String executionScope;
  final bool readOnlyHint;
  final bool consequentialHint;
  final bool untrustedContentHint;

  /// The agent surfaces the tool is exposed to (empty: all).
  final List<String> exposedTo;
  final List<AgentToolParam> parameters;

  /// Whether its `availability_guard` holds now (always `true` for generated
  /// descriptors).
  final bool available;

  /// The form a form-linked tool fills (`useTool(..., {form})`).
  final String sourceFormNodeId;
  final bool autoSubmit;
}

String _str(Object? v, [String fallback = '']) =>
    v is String && v.isNotEmpty ? v : fallback;

List<String> _strList(Object? v) => v is List
    ? List<String>.unmodifiable(v.whereType<String>())
    : const <String>[];

List<AgentToolParam> _params(Object? v) => v is List
    ? List<AgentToolParam>.unmodifiable(
        v.whereType<Map<String, Object?>>().map(AgentToolParam.fromJson),
      )
    : const <AgentToolParam>[];

/// Why an agent's call of a tool failed; [message] is meant for the agent.
final class AgentToolException implements Exception {
  /// Creates an exception with [message].
  const AgentToolException(this.message);

  final String message;

  @override
  String toString() => 'AgentToolException: $message';
}

/// Decoded `c_aether_viewport_agent_tool_prepare_invocation` buffer.
@visibleForTesting
final class AgentToolInvocation {
  const AgentToolInvocation({
    required this.ok,
    required this.error,
    this.tool = '',
    this.eventJson = '{}',
    this.fields = const <(String, String)>[],
    this.awaitUserSubmit = false,
    this.formNodeId = '',
    this.actions = const <ClientAction>[],
  });

  /// Decodes [bytes] (cursor encoding of `agent_tools.rs`).
  factory AgentToolInvocation.decode(Uint8List bytes) {
    if (bytes.isEmpty) {
      return const AgentToolInvocation(
        ok: false,
        error: 'No screen with agent tools is showing.',
      );
    }
    try {
      final c = UpbBinaryCursor(bytes);
      final ok = c.readBool();
      final error = c.readString();
      if (!ok) {
        return AgentToolInvocation(ok: false, error: error);
      }
      final tool = c.readString();
      final eventJson = c.readString();
      final n = c.readInt32().clamp(0, 4096);
      final fields = List<(String, String)>.generate(
        n,
        (_) => (c.readString(), c.readString()),
        growable: false,
      );
      final awaitUserSubmit = c.readBool();
      final formNodeId = c.readString();
      final m = c.readInt32().clamp(0, 64);
      final actions = List<ClientAction>.generate(
        m,
        (_) => ClientAction.read(c),
        growable: false,
      );
      return AgentToolInvocation(
        ok: true,
        error: '',
        tool: tool,
        eventJson: eventJson,
        fields: fields,
        awaitUserSubmit: awaitUserSubmit,
        formNodeId: formNodeId,
        actions: actions,
      );
    } on Object {
      return const AgentToolInvocation(
        ok: false,
        error: 'The tool call could not be prepared.',
      );
    }
  }

  final bool ok;
  final String error;

  /// The tool's author name.
  final String tool;

  /// `$event` (`{type: "execute", args, agentInvoked}`).
  final String eventJson;

  /// `(bound_node_id, value_json)` of the controls to fill.
  final List<(String, String)> fields;
  final bool awaitUserSubmit;
  final String formNodeId;
  final List<ClientAction> actions;
}

/// Decoded `c_aether_viewport_agent_tool_submission` buffer.
@visibleForTesting
final class AgentToolSubmission {
  const AgentToolSubmission({
    required this.eventJson,
    required this.result,
    this.actions = const <ClientAction>[],
  });

  /// Decodes [bytes] (cursor encoding of `agent_tools.rs`).
  factory AgentToolSubmission.decode(Uint8List bytes) {
    if (bytes.isEmpty) {
      return const AgentToolSubmission(eventJson: '{}', result: '');
    }
    try {
      final c = UpbBinaryCursor(bytes);
      final eventJson = c.readString();
      final result = c.readString();
      final m = c.readInt32().clamp(0, 64);
      final actions = List<ClientAction>.generate(
        m,
        (_) => ClientAction.read(c),
        growable: false,
      );
      return AgentToolSubmission(
        eventJson: eventJson,
        result: result,
        actions: actions,
      );
    } on Object {
      return const AgentToolSubmission(eventJson: '{}', result: '');
    }
  }

  final String eventJson;
  final String result;
  final List<ClientAction> actions;
}

final class _PendingKey {
  const _PendingKey(this.source, this.formNodeId);

  final RuntimeController source;
  final String formNodeId;

  @override
  bool operator ==(Object other) =>
      other is _PendingKey &&
      identical(source, other.source) &&
      formNodeId == other.formNodeId;

  @override
  int get hashCode => Object.hash(identityHashCode(source), formNodeId);
}

final class _PendingSubmit {
  _PendingSubmit(this.completer, this.timer);

  final Completer<void> completer;
  final Timer timer;
}

/// The agent tools of one [RuntimeController]'s screen
/// ([RuntimeController.agentTools]).
///
/// [tools] lists the shown screen's tools with their current availability and
/// [availableTools] those whose `availability_guard` holds; both follow screen
/// changes and state writes. [invokeTool] runs a tool: the core maps the
/// agent's argument names back to the author's, writes the bound state keys
/// and binds `$event = {type: "execute", args, agentInvoked}` to `on_execute`,
/// which runs through the controller's action dispatcher under the route's
/// trust; the call returns the tool's `result_expr`. A form-linked tool
/// without `autoSubmit` fills its form and returns once the user submitted it.
///
/// The root controller that applied a layout last is [active]: the
/// `com.google.aetherux/agent_tools` method channel (`listTools`,
/// `invokeTool`) forwards to it.
final class AgentToolBridge {
  /// Creates the bridge of [controller]; [RuntimeController.agentTools] owns
  /// it.
  AgentToolBridge(this._controller);

  /// How long a form-linked tool without `autoSubmit` waits for the user to
  /// submit its form.
  static const Duration formSubmitTimeout = Duration(minutes: 5);

  /// The method channel the host app's AppFunctions / App Intents call.
  static const String channelName = 'com.google.aetherux/agent_tools';

  static AgentToolBridge? _active;
  static bool _channelInstalled = false;

  /// The bridge of the root controller that applied a layout last, or `null`.
  static AgentToolBridge? get active => _active;

  final RuntimeController _controller;
  final List<RuntimeController> _subSources = <RuntimeController>[];
  final ValueNotifier<List<AgentToolDescriptor>> _tools =
      ValueNotifier<List<AgentToolDescriptor>>(const <AgentToolDescriptor>[]);
  final ValueNotifier<List<AgentToolDescriptor>> _availableTools =
      ValueNotifier<List<AgentToolDescriptor>>(const <AgentToolDescriptor>[]);
  final Map<_PendingKey, _PendingSubmit> _pending =
      <_PendingKey, _PendingSubmit>{};
  String _lastCatalog = '[]';
  bool _listening = false;
  bool _refreshScheduled = false;
  bool _disposed = false;

  /// The shown screen's tools with their current availability.
  ValueListenable<List<AgentToolDescriptor>> get tools => _tools;

  /// The shown screen's tools whose `availability_guard` holds.
  ValueListenable<List<AgentToolDescriptor>> get availableTools =>
      _availableTools;

  List<RuntimeController> _allSources() => _subSources.isEmpty
      ? <RuntimeController>[_controller]
      : <RuntimeController>[
          _controller,
          ..._subSources.where((s) => !s.isDisposed),
        ];

  void _syncListener() {
    if (_disposed || _controller.stateStore.isDisposed) {
      return;
    }
    final needed = _allSources().any((s) => s.tree.agentToolsHasTools);
    // A screen without tools only clears the list: no state listener.
    if (needed && !_listening) {
      _controller.stateStore.addKeyListener(_onStateKey);
      _listening = true;
    } else if (!needed && _listening) {
      _controller.stateStore.removeKeyListener(_onStateKey);
      _listening = false;
    }
  }

  /// Attaches a mounted `LAZY_VIEW` sub-viewport in mount order; the root
  /// screen wins on duplicate `wireName`s.
  void addSource(RuntimeController subController) {
    if (_disposed ||
        subController.isDisposed ||
        identical(subController, _controller)) {
      return;
    }
    if (!_subSources.any((s) => identical(s, subController))) {
      _subSources.add(subController);
      _syncListener();
      refresh();
    }
  }

  /// Detaches a `LAZY_VIEW` sub-viewport and fails any calls waiting for its
  /// forms.
  void removeSource(RuntimeController subController) {
    final before = _subSources.length;
    _subSources.removeWhere((s) => identical(s, subController));
    if (_subSources.length != before) {
      cancelPendingFor(subController, 'The screen changed.');
      _syncListener();
      refresh();
    }
  }

  void _onSubSourceLayoutApplied(RuntimeController subController) {
    if (_disposed || !_subSources.any((s) => identical(s, subController))) {
      return;
    }
    cancelPendingFor(subController, 'The screen changed.');
    _syncListener();
    refresh();
  }

  /// Re-reads the catalog for the layout [RuntimeController] just applied;
  /// a call still waiting for its form's submission fails (its screen left).
  void onLayoutApplied({required bool isRoot}) {
    if (_disposed) {
      return;
    }
    cancelPendingFor(_controller, 'The screen changed.');
    _syncListener();
    if (isRoot) {
      _active = this;
      _installChannel();
    } else {
      final root = _controller.rootController;
      if (!identical(root, _controller)) {
        root.agentTools._onSubSourceLayoutApplied(_controller);
      }
    }
    refresh();
  }

  /// Re-reads the catalog (guards evaluated against the store) and publishes
  /// changes.
  void refresh() {
    _refreshScheduled = false;
    if (_disposed || _controller.isDisposed) {
      return;
    }
    _syncListener();
    final String catalog;
    var all = const <AgentToolDescriptor>[];
    if (_subSources.isEmpty) {
      catalog = _controller.tree.agentToolsHasTools
          ? _controller.tree.agentToolsCatalog(_controller.stateStore.nativePtr)
          : '[]';
      if (catalog == _lastCatalog) {
        return;
      }
      _lastCatalog = catalog;
      all = _decodeCatalogJson(catalog);
    } else {
      final seen = <String>{};
      final mergedRaw = <Map<String, Object?>>[];
      for (final src in _allSources()) {
        if (!src.tree.agentToolsHasTools) {
          continue;
        }
        final raw = src.tree.agentToolsCatalog(src.stateStore.nativePtr);
        try {
          final decoded = jsonDecode(raw);
          if (decoded is List) {
            for (final entry in decoded.whereType<Map<String, Object?>>()) {
              final wire = _str(entry['wireName'], _str(entry['name']));
              if (wire.isNotEmpty && seen.add(wire)) {
                mergedRaw.add(entry);
              }
            }
          }
        } on FormatException {
          // Ignore a malformed catalog buffer from a single source.
        }
      }
      catalog = mergedRaw.isEmpty ? '[]' : jsonEncode(mergedRaw);
      if (catalog == _lastCatalog) {
        return;
      }
      _lastCatalog = catalog;
      all = List<AgentToolDescriptor>.unmodifiable(
        mergedRaw.map(AgentToolDescriptor.fromJson),
      );
    }
    _tools.value = all;
    _availableTools.value = List<AgentToolDescriptor>.unmodifiable(
      all.where((t) => t.available),
    );
  }

  static List<AgentToolDescriptor> _decodeCatalogJson(String catalog) {
    try {
      final decoded = jsonDecode(catalog);
      if (decoded is List) {
        return List<AgentToolDescriptor>.unmodifiable(
          decoded.whereType<Map<String, Object?>>().map(
            AgentToolDescriptor.fromJson,
          ),
        );
      }
    } on FormatException {
      // Fall through to empty list.
    }
    return const <AgentToolDescriptor>[];
  }

  RuntimeController _selectSource(String nameOrWireName) {
    if (_subSources.isEmpty) {
      return _controller;
    }
    final seenWire = <String>{};
    final catalogs = <(RuntimeController, List<AgentToolDescriptor>)>[
      for (final src in _allSources())
        (
          src,
          src.tree.agentToolsHasTools
              ? _decodeCatalogJson(
                  src.tree.agentToolsCatalog(src.stateStore.nativePtr),
                ).where((t) => seenWire.add(t.wireName)).toList(growable: false)
              : const <AgentToolDescriptor>[],
        ),
    ];
    for (final (src, tools) in catalogs) {
      if (tools.any((t) => t.wireName == nameOrWireName)) {
        return src;
      }
    }
    for (final (src, tools) in catalogs) {
      if (tools.any((t) => t.name == nameOrWireName)) {
        return src;
      }
    }
    return _controller;
  }

  void _onStateKey(String key, String? value) {
    if (_refreshScheduled || _disposed) {
      return;
    }
    _refreshScheduled = true;
    scheduleMicrotask(refresh);
  }

  /// Runs tool [nameOrWireName] (its wire name, or its author name) with
  /// [args] (keyed by wire names) on the shown screen and returns its result.
  ///
  /// Throws [AgentToolException] when the screen declares no such tool,
  /// its guard does not hold, the arguments are invalid, or the user did not
  /// submit its form.
  Future<String> invokeTool(
    String nameOrWireName, [
    Map<String, Object?> args = const <String, Object?>{},
  ]) async {
    final String argsJson;
    try {
      argsJson = jsonEncode(args);
    } on JsonUnsupportedObjectError {
      throw const AgentToolException('The arguments are not JSON.');
    }
    return invokeToolJson(nameOrWireName, argsJson);
  }

  /// [invokeTool] with the arguments as a JSON object string.
  Future<String> invokeToolJson(String nameOrWireName, String argsJson) async {
    _checkAlive();
    final src = _selectSource(nameOrWireName);
    final tree = src.tree;
    final store = src.stateStore;
    final prepared = AgentToolInvocation.decode(
      tree.agentToolPrepareInvocation(
        nameOrWireName,
        argsJson,
        store.nativePtr,
      ),
    );
    if (!prepared.ok) {
      throw AgentToolException(
        prepared.error.isEmpty
            ? 'The tool call could not be prepared.'
            : prepared.error,
      );
    }
    // The bound state keys are written; the screen's inputs read them.
    store.drainNativeChanges();
    for (final (nodeId, valueJson) in prepared.fields) {
      src.fillAgentToolField(nodeId, _fieldText(valueJson));
    }
    if (prepared.awaitUserSubmit) {
      return _awaitSubmission(src, prepared);
    }
    _dispatchOn(src, prepared.actions, 'agent:${prepared.tool}');
    await _settle();
    _checkSourceAlive(src);
    return src.tree.agentToolEvaluateResult(
      prepared.tool,
      prepared.eventJson,
      store.nativePtr,
    );
  }

  Future<String> _awaitSubmission(
    RuntimeController src,
    AgentToolInvocation prepared,
  ) async {
    final key = _PendingKey(src, prepared.formNodeId);
    _pending
        .remove(key)
        ?.fail(const AgentToolException('Superseded by a newer call.'));
    final completer = Completer<void>();
    final timer = Timer(formSubmitTimeout, () {
      final p = _pending[key];
      if (p != null && identical(p.completer, completer)) {
        _pending.remove(key);
        completer.completeError(
          const AgentToolException('The user did not submit the form in time.'),
        );
      }
    });
    _pending[key] = _PendingSubmit(completer, timer);
    await completer.future;
    _checkSourceAlive(src);
    final store = src.stateStore;
    final submission = AgentToolSubmission.decode(
      src.tree.agentToolSubmission(
        prepared.tool,
        prepared.eventJson,
        store.nativePtr,
      ),
    );
    if (submission.actions.isEmpty) {
      return submission.result;
    }
    // The tool's own `execute` runs with the submitted arguments.
    _dispatchOn(src, submission.actions, 'agent:${prepared.tool}:submit');
    await _settle();
    _checkSourceAlive(src);
    final result = src.tree.agentToolEvaluateResult(
      prepared.tool,
      submission.eventJson,
      store.nativePtr,
    );
    return result.isEmpty ? submission.result : result;
  }

  bool _completePending(_PendingKey key) {
    final p = _pending.remove(key);
    if (p == null) {
      return false;
    }
    p.timer.cancel();
    p.completer.complete();
    return true;
  }

  /// The user submitted [formNodeId] inside [source]'s viewport.
  void onFormSubmittedFor(RuntimeController source, String formNodeId) {
    _completePending(_PendingKey(source, formNodeId));
  }

  /// The user submitted form [formNodeId]: a call waiting for it returns.
  void onFormSubmitted(String formNodeId) {
    if (!_completePending(_PendingKey(_controller, formNodeId))) {
      for (final s in _subSources) {
        if (_completePending(_PendingKey(s, formNodeId))) {
          break;
        }
      }
    }
    final root = _controller.rootController;
    if (!identical(root, _controller)) {
      root.agentTools.onFormSubmittedFor(_controller, formNodeId);
    }
  }

  /// Fails calls waiting on [source]'s forms with [reason].
  void cancelPendingFor(RuntimeController source, String reason) {
    final victims = <_PendingSubmit>[];
    _pending.removeWhere((key, value) {
      if (identical(key.source, source)) {
        victims.add(value);
        return true;
      }
      return false;
    });
    for (final p in victims) {
      p.fail(AgentToolException(reason));
    }
  }

  /// Fails every call waiting for a form submission with [reason].
  void cancelPending(String reason) {
    if (_pending.isEmpty) {
      return;
    }
    final all = _pending.values.toList(growable: false);
    _pending.clear();
    for (final p in all) {
      p.fail(AgentToolException(reason));
    }
  }

  /// Detaches from the controller (on [RuntimeController.dispose]).
  void dispose() {
    if (_disposed) {
      return;
    }
    cancelPending('The screen closed.');
    _subSources.clear();
    if (_listening && !_controller.stateStore.isDisposed) {
      _controller.stateStore.removeKeyListener(_onStateKey);
    }
    _listening = false;
    _disposed = true;
    if (identical(_active, this)) {
      _active = null;
    }
    _lastCatalog = '[]';
    _tools.value = const <AgentToolDescriptor>[];
    _availableTools.value = const <AgentToolDescriptor>[];
    _tools.dispose();
    _availableTools.dispose();
  }

  void _checkAlive() {
    if (_disposed || _controller.isDisposed) {
      throw const AgentToolException('The screen closed.');
    }
  }

  void _checkSourceAlive(RuntimeController src) {
    _checkAlive();
    if (src.isDisposed) {
      throw const AgentToolException('The screen changed.');
    }
  }

  static void _dispatchOn(
    RuntimeController src,
    List<ClientAction> actions,
    String nodeKey,
  ) {
    for (var i = 0; i < actions.length; i++) {
      src.actionDispatcher.dispatchActionSync(
        actions[i],
        nodeKey: '$nodeKey:$i',
        userGesture: false,
      );
    }
  }

  /// Lets the work the actions scheduled (state drains, listeners) run.
  static Future<void> _settle() => Future<void>.microtask(() {});

  static String _fieldText(String valueJson) {
    try {
      final v = jsonDecode(valueJson);
      return switch (v) {
        null => '',
        final String s => s,
        num() || bool() => '$v',
        _ => valueJson,
      };
    } on FormatException {
      return valueJson;
    }
  }

  static void _installChannel() {
    if (_channelInstalled) {
      return;
    }
    try {
      const MethodChannel(channelName).setMethodCallHandler(_handleChannelCall);
      _channelInstalled = true;
    } on Object {
      // No binding (a headless isolate): only in-process callers.
    }
  }

  static Future<Object?> _handleChannelCall(MethodCall call) async {
    final bridge = _active;
    switch (call.method) {
      case 'listTools':
        return bridge == null || bridge._disposed ? '[]' : bridge._lastCatalog;
      case 'invokeTool':
        final a = call.arguments;
        final name = a is Map ? a['name'] : null;
        final raw = a is Map ? a['arguments'] : null;
        if (name is! String || name.isEmpty) {
          throw PlatformException(
            code: 'invalid_arguments',
            message: '`invokeTool` needs a tool `name`.',
          );
        }
        if (bridge == null) {
          throw PlatformException(
            code: 'agent_tool_error',
            message: 'No screen with agent tools is showing.',
          );
        }
        try {
          if (raw is String) {
            return await bridge.invokeToolJson(name, raw);
          }
          return await bridge.invokeTool(
            name,
            raw is Map
                ? raw.cast<String, Object?>()
                : const <String, Object?>{},
          );
        } on AgentToolException catch (e) {
          throw PlatformException(code: 'agent_tool_error', message: e.message);
        }
      default:
        throw MissingPluginException('No method `${call.method}`.');
    }
  }
}

extension on _PendingSubmit {
  void fail(AgentToolException error) {
    timer.cancel();
    if (!completer.isCompleted) {
      completer.completeError(error);
    }
  }
}
