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

/// Pluggable persistent storage adapters for `storage.*` keys in
/// `StateStore` (`STATE_SEMANTICS.md` §3, §22).
///
/// Pure Dart (`dart:convert` + `dart:io`) so `dart_vm_test` targets and
/// Flutter host apps share the same implementation without requiring `dart:ui`
/// or third-party native plugins.
library;

import 'dart:convert';
import 'dart:io';

/// Persistent backing store for trusted `storage.*` keys in an
/// `StateStore`, partitioned by [namespace] (`'default'` when signed out,
/// `'account:<id>'` when signed in).
abstract interface class StorageAdapter {
  /// Returns all persisted `storage.*` entries for [namespace].
  Map<String, String> readAll({String namespace = 'default'});

  /// Persists [value] for [key] under [namespace].
  void write(String key, String value, {String namespace = 'default'});

  /// Removes [key] under [namespace].
  void remove(String key, {String namespace = 'default'});

  /// Clears persisted entries for [namespace], or all namespaces when
  /// [namespace] is `null`.
  void clear({String? namespace});
}

/// In-memory [StorageAdapter] suitable for ephemeral sessions and tests.
final class MemoryStorageAdapter implements StorageAdapter {
  /// Creates an empty in-memory storage adapter, optionally seeded with
  /// [initialEntries] in `'default'`.
  MemoryStorageAdapter([Map<String, String>? initialEntries]) {
    if (initialEntries != null && initialEntries.isNotEmpty) {
      final bucket = _buckets.putIfAbsent('default', () => <String, String>{});
      for (final entry in initialEntries.entries) {
        if (entry.key.startsWith('storage.')) {
          bucket[entry.key] = entry.value;
        }
      }
    }
  }

  final Map<String, Map<String, String>> _buckets =
      <String, Map<String, String>>{};

  @override
  Map<String, String> readAll({String namespace = 'default'}) {
    final ns = namespace.isEmpty ? 'default' : namespace;
    final bucket = _buckets[ns];
    if (bucket == null || bucket.isEmpty) {
      return const <String, String>{};
    }
    return Map<String, String>.unmodifiable(Map<String, String>.of(bucket));
  }

  @override
  void write(String key, String value, {String namespace = 'default'}) {
    if (!key.startsWith('storage.')) {
      return;
    }
    final ns = namespace.isEmpty ? 'default' : namespace;
    _buckets.putIfAbsent(ns, () => <String, String>{})[key] = value;
  }

  @override
  void remove(String key, {String namespace = 'default'}) {
    final ns = namespace.isEmpty ? 'default' : namespace;
    _buckets[ns]?.remove(key);
  }

  @override
  void clear({String? namespace}) {
    if (namespace == null) {
      _buckets.clear();
    } else {
      final ns = namespace.isEmpty ? 'default' : namespace;
      _buckets.remove(ns);
    }
  }
}

/// JSON file-backed [StorageAdapter] persisting `storage.*` namespaces
/// atomically on disk using `dart:io`.
final class JsonFileStorageAdapter implements StorageAdapter {
  /// Creates a JSON file storage adapter backed by [file].
  JsonFileStorageAdapter(this.file);

  /// Backing JSON file path on disk.
  final File file;

  Map<String, Map<String, String>>? _cache;

  Map<String, Map<String, String>> _ensureLoaded() {
    final existing = _cache;
    if (existing != null) {
      return existing;
    }
    final loaded = <String, Map<String, String>>{};
    try {
      if (file.existsSync()) {
        final raw = file.readAsStringSync();
        if (raw.trim().isNotEmpty) {
          final decoded = jsonDecode(raw);
          if (decoded is Map) {
            final nsMap = decoded['namespaces'];
            if (nsMap is Map) {
              for (final nsEntry in nsMap.entries) {
                final nsKey = nsEntry.key;
                final nsVal = nsEntry.value;
                if (nsKey is String && nsVal is Map) {
                  final bucket = <String, String>{};
                  for (final kv in nsVal.entries) {
                    if (kv.key is String &&
                        (kv.key as String).startsWith('storage.') &&
                        kv.value != null) {
                      bucket[kv.key as String] = kv.value.toString();
                    }
                  }
                  if (bucket.isNotEmpty) {
                    loaded[nsKey] = bucket;
                  }
                }
              }
            } else {
              // Flat map fallback (`{"storage.theme": "dark"}`).
              final defaultBucket = <String, String>{};
              for (final kv in decoded.entries) {
                if (kv.key is String &&
                    (kv.key as String).startsWith('storage.') &&
                    kv.value != null) {
                  defaultBucket[kv.key as String] = kv.value.toString();
                }
              }
              if (defaultBucket.isNotEmpty) {
                loaded['default'] = defaultBucket;
              }
            }
          }
        }
      }
    } on Object {
      // Corrupt or unreadable storage file fails open with an empty map rather
      // than crashing app startup.
    }
    _cache = loaded;
    return loaded;
  }

  void _flush(Map<String, Map<String, String>> data) {
    try {
      final parent = file.parent;
      if (!parent.existsSync()) {
        parent.createSync(recursive: true);
      }
      final payload = jsonEncode(<String, Object?>{'namespaces': data});
      final tmp = File('${file.path}.tmp');
      tmp.writeAsStringSync(payload, flush: true);
      tmp.renameSync(file.path);
    } on Object {
      try {
        file.writeAsStringSync(
          jsonEncode(<String, Object?>{'namespaces': data}),
          flush: true,
        );
      } on Object {
        // Read-only filesystem: in-memory `_cache` remains authoritative for
        // the current session.
      }
    }
  }

  @override
  Map<String, String> readAll({String namespace = 'default'}) {
    final ns = namespace.isEmpty ? 'default' : namespace;
    final data = _ensureLoaded();
    final bucket = data[ns];
    if (bucket == null || bucket.isEmpty) {
      return const <String, String>{};
    }
    return Map<String, String>.unmodifiable(Map<String, String>.of(bucket));
  }

  @override
  void write(String key, String value, {String namespace = 'default'}) {
    if (!key.startsWith('storage.')) {
      return;
    }
    final ns = namespace.isEmpty ? 'default' : namespace;
    final data = _ensureLoaded();
    final bucket = data.putIfAbsent(ns, () => <String, String>{});
    if (bucket[key] == value) {
      return;
    }
    bucket[key] = value;
    _flush(data);
  }

  @override
  void remove(String key, {String namespace = 'default'}) {
    final ns = namespace.isEmpty ? 'default' : namespace;
    final data = _ensureLoaded();
    final bucket = data[ns];
    if (bucket == null || !bucket.containsKey(key)) {
      return;
    }
    bucket.remove(key);
    if (bucket.isEmpty) {
      data.remove(ns);
    }
    _flush(data);
  }

  @override
  void clear({String? namespace}) {
    final data = _ensureLoaded();
    if (namespace == null) {
      if (data.isEmpty) {
        return;
      }
      data.clear();
    } else {
      final ns = namespace.isEmpty ? 'default' : namespace;
      if (!data.containsKey(ns)) {
        return;
      }
      data.remove(ns);
    }
    _flush(data);
  }
}
