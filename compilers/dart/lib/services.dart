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

/// Signature-accurate subset of `package:flutter/services.dart`.
library flutter.services;

class HapticFeedback {
  static Future<void> vibrate() async {}
  static Future<void> lightImpact() async {}
  static Future<void> mediumImpact() async {}
  static Future<void> heavyImpact() async {}
  static Future<void> selectionClick() async {}
}

class ClipboardData {
  final String? text;
  const ClipboardData({required this.text});
}

class Clipboard {
  static const String kTextPlain = 'text/plain';
  static Future<void> setData(ClipboardData data) async {}
  static Future<ClipboardData?> getData(String format) async => null;
}

/// In Aether, `const MethodChannel('aether/host').invokeMethod(name, args)` calls a
/// host function registered in `src/host_functions/` (lowered to `Aether.host`).
class MethodChannel {
  final String name;
  const MethodChannel(this.name);
  Future<T?> invokeMethod<T>(String method, [Object? arguments]) async => null;
}
