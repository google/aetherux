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

/// Signature-accurate subset of `package:easy_debounce` (`easy_debounce.dart` and
/// `easy_throttle.dart`). `dartc` lowers both to the Aether runtime's debounce /
/// throttle wrappers; the tag only needs to be unique per call site.
library easy_debounce;

class EasyDebounce {
  static void debounce(
    String tag,
    Duration duration,
    void Function() onExecute,
  ) {}
  static void cancel(String tag) {}
}

class EasyThrottle {
  static void throttle(
    String tag,
    Duration duration,
    void Function() onExecute, {
    void Function()? onAfter,
  }) {}
}
