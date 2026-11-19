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

/// Signature-accurate subset of `package:haptic_feedback/haptic_feedback.dart`.
///
/// Notification-style haptics (success / warning / error) that the Flutter SDK's
/// `HapticFeedback` does not provide. `dartc` lowers `Haptics.vibrate(type)` to
/// the Aether runtime haptics command.
library haptic_feedback;

enum HapticsType {
  success,
  warning,
  error,
  light,
  medium,
  heavy,
  rigid,
  soft,
  selection,
}

class Haptics {
  static Future<bool> canVibrate() async => true;
  static Future<void> vibrate(HapticsType type) async {}
}
