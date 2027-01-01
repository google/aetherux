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

import SwiftUI

/// Event payload delivered to `SpatialPanel`'s `onMount` handler.
public struct SpatialPanelMountEvent {
  public let mode: String
  public let panelId: String
}

/// Event payload delivered to `SpatialPanel`'s `onUnmount` handler.
public struct SpatialPanelUnmountEvent {
  public let panelId: String
}

/// Event payload delivered to `SpatialPanel`'s `onDismiss` handler.
public struct SpatialPanelDismissEvent {
  public let panelId: String
}

/// Event payload delivered to `SpatialPanel`'s `onMove` handler.
public struct SpatialPanelMoveEvent {
  public let x: Double
  public let y: Double
  public let z: Double
}

/// Container native view (Contract 4) projecting Aether UI children into 3D space
/// with automatic 2D progressive fallback (`native_views/spatial-panel`).
public struct SpatialPanel<Content: View, Fallback: View>: View {
  let content: Content
  let fallback: Fallback

  public init(
    id: String? = nil,
    target: String = "",
    anchor: String = "head",
    distance: Double = 1.2,
    offset: String = "0 0 0",
    position: String = "0 1.4 -0.8",
    rotation: String = "0 0 0",
    node: String = "",
    slot: String = "",
    widthMeters: Double = 0.48,
    maxHeightMeters: Double = 0.6,
    billboard: String = "y",
    movable: Bool = false,
    dpi: Int = 1000,
    fallbackMode: String = "bottom-sheet",
    open: Bool = true,
    title: String = "",
    onMount: ((SpatialPanelMountEvent) -> Void)? = nil,
    onUnmount: ((SpatialPanelUnmountEvent) -> Void)? = nil,
    onDismiss: ((SpatialPanelDismissEvent) -> Void)? = nil,
    onMove: ((SpatialPanelMoveEvent) -> Void)? = nil,
    @ViewBuilder fallback: () -> Fallback,
    @ViewBuilder content: () -> Content
  ) {
    self.fallback = fallback()
    self.content = content()
  }

  public var body: some View { content }
}

extension SpatialPanel where Fallback == EmptyView {
  public init(
    id: String? = nil,
    target: String = "",
    anchor: String = "head",
    distance: Double = 1.2,
    offset: String = "0 0 0",
    position: String = "0 1.4 -0.8",
    rotation: String = "0 0 0",
    node: String = "",
    slot: String = "",
    widthMeters: Double = 0.48,
    maxHeightMeters: Double = 0.6,
    billboard: String = "y",
    movable: Bool = false,
    dpi: Int = 1000,
    fallbackMode: String = "bottom-sheet",
    open: Bool = true,
    title: String = "",
    onMount: ((SpatialPanelMountEvent) -> Void)? = nil,
    onUnmount: ((SpatialPanelUnmountEvent) -> Void)? = nil,
    onDismiss: ((SpatialPanelDismissEvent) -> Void)? = nil,
    onMove: ((SpatialPanelMoveEvent) -> Void)? = nil,
    @ViewBuilder content: () -> Content
  ) {
    self.fallback = EmptyView()
    self.content = content()
  }
}

extension SpatialPanel where Content == EmptyView, Fallback == EmptyView {
  public init(
    id: String? = nil,
    target: String = "",
    anchor: String = "head",
    distance: Double = 1.2,
    offset: String = "0 0 0",
    position: String = "0 1.4 -0.8",
    rotation: String = "0 0 0",
    node: String = "",
    slot: String = "",
    widthMeters: Double = 0.48,
    maxHeightMeters: Double = 0.6,
    billboard: String = "y",
    movable: Bool = false,
    dpi: Int = 1000,
    fallbackMode: String = "bottom-sheet",
    open: Bool = true,
    title: String = "",
    onMount: ((SpatialPanelMountEvent) -> Void)? = nil,
    onUnmount: ((SpatialPanelUnmountEvent) -> Void)? = nil,
    onDismiss: ((SpatialPanelDismissEvent) -> Void)? = nil,
    onMove: ((SpatialPanelMoveEvent) -> Void)? = nil
  ) {
    self.fallback = EmptyView()
    self.content = EmptyView()
  }
}
