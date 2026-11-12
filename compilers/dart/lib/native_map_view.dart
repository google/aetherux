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

/// Aether native map viewport (`package:aether_flutter/native_map_view.dart`).
///
/// Embeds the platform map (MapKit, Google Maps, or a web map) registered by the
/// native client. Size it with a parent `SizedBox`; `fallback` renders on clients
/// without a registered map view.
library aether_native_map_view;

import 'widgets.dart';

class NativeMapView extends Widget {
  final double latitude;
  final double longitude;
  final double zoom;
  final Widget? fallback;

  const NativeMapView({
    super.key,
    required this.latitude,
    required this.longitude,
    this.zoom = 12,
    this.fallback,
  });
}
