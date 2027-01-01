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

import 'package:flutter/widgets.dart';

import '../ffi/upb_node.g.dart';
import '../state/observable_state_store.dart';
import '../state/state_write_gate.dart';

/// Immutable prop bag passed to a registered [NativeViewBuilder].
final class NativeViewProps {
  /// Creates native-view props for [node] inside [viewportPtr].
  const NativeViewProps({
    required this.viewportPtr,
    required this.node,
    required this.customType,
    required this.componentProps,
    required this.dataAttributes,
    required this.stateStore,
    required this.isTrustedRoute,
    required this.children,
    this.contentChildren = const <Widget>[],
  });

  /// Live native `AetherHostState` pointer for reading typed `UpbNode` fields.
  final int viewportPtr;

  /// Arena handle of the `NODE_TYPE_NATIVE_VIEW` or `NODE_TYPE_CUSTOM` node.
  final UpbNode node;

  /// Registered component key from `UINode.custom_type`.
  final String customType;

  /// Evaluated stringified values from `UINode.component_props`.
  final Map<String, String> componentProps;

  /// Author-defined `data-*` attributes from `UINode.data_attributes`.
  final Map<String, String> dataAttributes;

  /// Bound reactive state store for reading or writing state keys.
  final StateStore stateStore;

  /// Whether the enclosing screen is trusted.
  final bool isTrustedRoute;

  /// The node's per-instance fallback: its `FALLBACK` child, authored as
  /// `fallback` (native view contract 3/4). Empty when it has none.
  final List<Widget> children;

  /// Authored non-`FALLBACK` child Aether nodes for container native views
  /// declaring `"children": true` (native view contract 4). Empty for leaf views.
  final List<Widget> contentChildren;

  /// Writes [value] to [key] gated under [StateWriteSource.layoutCommand].
  String? writeState(String key, String value) => stateStore.writeGated(
    key: key,
    value: value,
    source: StateWriteSource.layoutCommand,
    isTrusted: isTrustedRoute,
  );
}

/// Builds a Flutter [Widget] for a registered `NativeView` or `Custom` node.
typedef NativeViewBuilder = Widget Function(
  BuildContext context,
  NativeViewProps props,
);

final class _NativeViewEntry {
  const _NativeViewEntry({required this.builder, required this.allowUntrusted});

  final NativeViewBuilder builder;
  final bool allowUntrusted;
}

/// Registry mapping `UINode.custom_type` identifiers to Flutter builders.
///
/// Built-in node types are always dispatched via `UINode.type`; this registry
/// rejects registrations that collide with built-in `NodeType` enum names
/// and enforces per-component `allowUntrusted` sandboxing.
final class NativeViewRegistry {
  /// Creates an empty native view registry.
  NativeViewRegistry();

  static final Set<String> _reservedBuiltInNames = <String>{
    for (final nodeType in NodeType.values)
      if (nodeType != NodeType.nativeView && nodeType != NodeType.custom)
        _normalizeTag(nodeType.name),
  };

  final Map<String, _NativeViewEntry> _entries = <String, _NativeViewEntry>{};

  static String _normalizeTag(String raw) {
    final trimmed = raw.trim().toLowerCase().replaceAll('_', '');
    if (trimmed.endsWith('variant')) {
      return trimmed.substring(0, trimmed.length - 'variant'.length);
    }
    return trimmed;
  }

  /// Registers [builder] under [customType].
  ///
  /// Throws [ArgumentError] if [customType] is empty or collides with a
  /// built-in `NodeType` name. Unless [allowUntrusted] is `true`, the
  /// builder is skipped on untrusted routes and falls back to node children.
  void register(
    String customType,
    NativeViewBuilder builder, {
    bool allowUntrusted = false,
  }) {
    final trimmed = customType.trim();
    if (trimmed.isEmpty) {
      throw ArgumentError.value(
        customType,
        'customType',
        'Native view customType must be non-empty.',
      );
    }
    if (_reservedBuiltInNames.contains(_normalizeTag(trimmed))) {
      throw ArgumentError.value(
        customType,
        'customType',
        'Cannot register a native view whose name collides with a built-in '
            'UINode.type.',
      );
    }
    _entries[trimmed] = _NativeViewEntry(
      builder: builder,
      allowUntrusted: allowUntrusted,
    );
  }

  /// Removes any builder registered for [customType].
  bool unregister(String customType) => _entries.remove(customType) != null;

  /// Whether a builder is registered for [customType].
  bool contains(String customType) => _entries.containsKey(customType);

  /// Builds the registered widget for [props], or falls back to
  /// [props.children] (or [SizedBox.shrink]) when unregistered or blocked on an
  /// untrusted route.
  Widget build(BuildContext context, NativeViewProps props) {
    final entry = _entries[props.customType];
    if (entry == null || (!props.isTrustedRoute && !entry.allowUntrusted)) {
      return _buildFallback(props.children);
    }
    return entry.builder(context, props);
  }

  static Widget _buildFallback(List<Widget> children) {
    if (children.isEmpty) {
      return const SizedBox.shrink();
    }
    if (children.length == 1) {
      return children.first;
    }
    return Wrap(direction: Axis.vertical, children: children);
  }
}
