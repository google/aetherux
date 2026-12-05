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

import 'package:aether_flutter/aether_flutter.dart';
import 'package:flutter/widgets.dart';

/// Installs the system camera (QR scanning and live `CAMERA_VIEW` previews)
/// on [controller].
///
/// This build has no camera package, so scans report `CameraUnavailable` and
/// `CAMERA_VIEW` draws its black placeholder. `stage_flutter.py` replaces this
/// file in staged apps with one that exports `mobile_scanner_camera.dart`.
void installSystemCamera(RuntimeController controller) {}

/// Returns [child]: without a camera package there is no scanner to host.
Widget wrapWithSystemCamera(Widget child) => child;
