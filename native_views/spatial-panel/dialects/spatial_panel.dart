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

/// Spatial UI panel (`package:aether_flutter/spatial_panel.dart`).
///
/// Projects Aether UI children into 3D space on XR hosts with automatic 2D
/// progressive fallback (`bottom-sheet`, `top-bar`, `floating`, `projected`,
/// `inline`, or `hidden`).
library aether_spatial_panel;

import 'widgets.dart';

class SpatialPanelMountEvent {
  final String mode;
  final String panelId;

  const SpatialPanelMountEvent({this.mode = '', this.panelId = ''});
}

class SpatialPanelUnmountEvent {
  final String panelId;

  const SpatialPanelUnmountEvent({this.panelId = ''});
}

class SpatialPanelDismissEvent {
  final String panelId;

  const SpatialPanelDismissEvent({this.panelId = ''});
}

class SpatialPanelMoveEvent {
  final double x;
  final double y;
  final double z;

  const SpatialPanelMoveEvent({this.x = 0, this.y = 0, this.z = 0});
}

class SpatialPanel extends Widget {
  final String? id;
  final String target;
  final String anchor;
  final double distance;
  final String offset;
  final String position;
  final String rotation;
  final String node;
  final String slot;
  final double widthMeters;
  final double maxHeightMeters;
  final String billboard;
  final bool movable;
  final int dpi;
  final String fallbackMode;
  final bool open;
  final String title;
  final void Function(SpatialPanelMountEvent)? onMount;
  final void Function(SpatialPanelUnmountEvent)? onUnmount;
  final void Function(SpatialPanelDismissEvent)? onDismiss;
  final void Function(SpatialPanelMoveEvent)? onMove;
  final Widget? fallback;
  final Widget? child;
  final List<Widget>? children;

  const SpatialPanel({
    super.key,
    this.id,
    this.target = '',
    this.anchor = 'head',
    this.distance = 1.2,
    this.offset = '0 0 0',
    this.position = '0 1.4 -0.8',
    this.rotation = '0 0 0',
    this.node = '',
    this.slot = '',
    this.widthMeters = 0.48,
    this.maxHeightMeters = 0.6,
    this.billboard = 'y',
    this.movable = false,
    this.dpi = 1000,
    this.fallbackMode = 'bottom-sheet',
    this.open = true,
    this.title = '',
    this.onMount,
    this.onUnmount,
    this.onDismiss,
    this.onMove,
    this.fallback,
    this.child,
    this.children,
  });
}
