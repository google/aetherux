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

import 'package:flutter/foundation.dart';

import '../widgets/action_dispatcher.dart';
import '../widgets/runtime_controller.dart';
import 'observable_state_store.dart';

final class _BoundKeyValueNotifier<T> extends ValueNotifier<T> {
  _BoundKeyValueNotifier({required this.cell, required this.decode})
    : super(decode(cell.value)) {
    cell.addListener(_onCellChanged);
  }

  final KeyCell cell;
  final T Function(String? raw) decode;
  bool _detached = false;

  void _onCellChanged(String? nextRaw) {
    if (_detached) {
      return;
    }
    value = decode(nextRaw);
  }

  void detach() {
    if (_detached) {
      return;
    }
    _detached = true;
    cell.removeListener(_onCellChanged);
  }

  @override
  void dispose() {
    detach();
    super.dispose();
  }
}

/// Ergonomic two-way state and host-function bridge for brownfield Flutter
/// applications embedding an `AetherHost` or `AppScreen`.
///
/// Allows standard Flutter widgets (`ValueListenableBuilder`, `AnimatedBuilder`,
/// Riverpod/Bloc/Provider adapters) to observe and mutate keys in
/// [StateStore] with automatic listener cleanup on [dispose].
final class StateBridge {
  /// Creates a brownfield bridge bound to [stateStore] (and optional
  /// [controller] for host-function registration).
  StateBridge({required this.stateStore, this.controller});

  /// Creates a brownfield bridge directly from an [RuntimeController].
  factory StateBridge.fromController(RuntimeController controller) {
    return StateBridge(
      stateStore: controller.stateStore,
      controller: controller,
    );
  }

  /// Underlying reactive Aether state store.
  final StateStore stateStore;

  /// Optional controller used to register host functions.
  final RuntimeController? controller;

  final List<_BoundKeyValueNotifier<Object?>> _notifiers =
      <_BoundKeyValueNotifier<Object?>>[];
  bool _disposed = false;

  /// Whether this bridge has been disposed.
  bool get isDisposed => _disposed;

  ValueListenable<T> _watchWithDecoder<T>(
    String key,
    T Function(String? raw) decode,
  ) {
    _checkAlive();
    final notifier = _BoundKeyValueNotifier<T>(
      cell: stateStore.cellForKey(key),
      decode: decode,
    );
    _notifiers.add(notifier);
    return notifier;
  }

  /// Returns a [ValueListenable] tracking [key] as a [String] (or
  /// [defaultValue] when unset).
  ValueListenable<String> watchString(String key, {String defaultValue = ''}) =>
      _watchWithDecoder<String>(key, (raw) => raw ?? defaultValue);

  /// Returns a [ValueListenable] tracking [key] as a [bool] (`'true'` / `'1'`).
  ValueListenable<bool> watchBool(String key, {bool defaultValue = false}) =>
      _watchWithDecoder<bool>(key, (raw) {
        if (raw == null || raw.isEmpty) {
          return defaultValue;
        }
        final normalized = raw.trim().toLowerCase();
        if (normalized == 'true' || normalized == '1') {
          return true;
        }
        if (normalized == 'false' || normalized == '0') {
          return false;
        }
        return defaultValue;
      });

  /// Returns a [ValueListenable] tracking [key] as an [int].
  ValueListenable<int> watchInt(String key, {int defaultValue = 0}) =>
      _watchWithDecoder<int>(key, (raw) {
        if (raw == null || raw.isEmpty) {
          return defaultValue;
        }
        return int.tryParse(raw.trim()) ??
            double.tryParse(raw.trim())?.toInt() ??
            defaultValue;
      });

  /// Returns a [ValueListenable] tracking [key] as a [double].
  ValueListenable<double> watchDouble(
    String key, {
    double defaultValue = 0.0,
  }) => _watchWithDecoder<double>(key, (raw) {
    if (raw == null || raw.isEmpty) {
      return defaultValue;
    }
    return double.tryParse(raw.trim()) ?? defaultValue;
  });

  /// Returns a [ValueListenable] tracking [key] decoded via [decode] from
  /// [StateStore.getJson].
  ValueListenable<T> watchJson<T>(
    String key,
    T Function(Object? decodedJson) decode,
  ) => _watchWithDecoder<T>(key, (_) => decode(stateStore.getJson(key)));

  /// Reads [key] as a [String], returning [defaultValue] if unset.
  String getString(String key, {String defaultValue = ''}) =>
      stateStore.getString(key) ?? defaultValue;

  /// Reads [key] as a [bool], returning [defaultValue] if unset.
  bool getBool(String key, {bool defaultValue = false}) {
    final raw = stateStore.getString(key);
    if (raw == null || raw.isEmpty) {
      return defaultValue;
    }
    return raw == 'true' || raw == '1';
  }

  /// Reads [key] as an [int], returning [defaultValue] if unset or non-numeric.
  int getInt(String key, {int defaultValue = 0}) {
    final raw = stateStore.getString(key);
    if (raw == null || raw.isEmpty) {
      return defaultValue;
    }
    return int.tryParse(raw.trim()) ??
        double.tryParse(raw.trim())?.toInt() ??
        defaultValue;
  }

  /// Reads [key] as a [double], returning [defaultValue] if unset.
  double getDouble(String key, {double defaultValue = 0.0}) {
    final raw = stateStore.getString(key);
    if (raw == null || raw.isEmpty) {
      return defaultValue;
    }
    return double.tryParse(raw.trim()) ?? defaultValue;
  }

  /// Writes a trusted host [String] [value] to [key].
  void setString(String key, String value) {
    _checkAlive();
    stateStore.setString(key, value);
  }

  /// Writes a trusted host [bool] [value] to [key].
  void setBool(String key, bool value) {
    _checkAlive();
    stateStore.setString(key, value ? 'true' : 'false');
  }

  /// Writes a trusted host [int] [value] to [key].
  void setInt(String key, int value) {
    _checkAlive();
    stateStore.setString(key, value.toString());
  }

  /// Writes a trusted host [double] [value] to [key].
  void setDouble(String key, double value) {
    _checkAlive();
    stateStore.setString(key, value.toString());
  }

  /// Writes a structured JSON-encodable [value] (`Map`, `List`, `num`, `bool`,
  /// `String`, or `null`) to [key].
  bool setJson(String key, Object? value) {
    _checkAlive();
    return stateStore.setJson(key, value);
  }

  /// Removes [key] from the state store.
  void remove(String key) {
    _checkAlive();
    stateStore.remove(key);
  }

  /// Executes synchronous host state [updates] in a coalesced batch.
  void batch(void Function() updates) {
    _checkAlive();
    stateStore.beginBatch();
    try {
      updates();
    } finally {
      if (!stateStore.isDisposed) {
        stateStore.commitBatch();
      }
    }
  }

  /// Registers a host function callable via `COMMAND_TYPE_INVOKE_HOST_FUNCTION`
  /// on the bound [controller].
  void registerHostFunction(String functionId, HostFunctionHandler handler) {
    _checkAlive();
    final ctrl = controller;
    if (ctrl == null) {
      throw StateError(
        'Cannot registerHostFunction on StateBridge without a bound '
        'RuntimeController.',
      );
    }
    ctrl.actionDispatcher.registerHostFunction(functionId, handler);
  }

  /// Registers an async host function returning a [HostFunctionReply] on the
  /// bound [controller].
  void registerAsyncHostFunction(
    String functionId,
    AsyncHostFunctionHandler handler, {
    bool allowUntrusted = false,
  }) {
    _checkAlive();
    final ctrl = controller;
    if (ctrl == null) {
      throw StateError(
        'Cannot registerAsyncHostFunction on StateBridge without a bound '
        'RuntimeController.',
      );
    }
    ctrl.actionDispatcher.registerAsyncHostFunction(
      functionId,
      handler,
      allowUntrusted: allowUntrusted,
    );
  }

  void _checkAlive() {
    if (_disposed) {
      throw StateError('StateBridge has already been disposed.');
    }
  }

  /// Detaches and disposes all [ValueListenable]s created by this bridge.
  void dispose() {
    if (_disposed) {
      return;
    }
    _disposed = true;
    for (final notifier in _notifiers) {
      notifier.dispose();
    }
    _notifiers.clear();
  }
}
