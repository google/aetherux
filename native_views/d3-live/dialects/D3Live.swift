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

/// Event payload delivered to `D3Live`'s `onMarkTap` handler.
public struct D3MarkTapEvent {
  public let id: String
  public let kind: String
  public let label: String
  public let tooltip: String
  public let datum: String
  public let from: String
  public let to: String
}

/// Event payload delivered to `D3Live`'s `onMarkHover` handler.
public struct D3MarkHoverEvent {
  public let id: String
  public let kind: String
  public let label: String
  public let tooltip: String
  public let from: String
  public let to: String
}

/// Event payload delivered to `D3Live`'s `onSelect` handler (`ids` is a JSON array).
public struct D3SelectEvent {
  public let ids: String
  public let primaryId: String
  public let source: String
}

/// Event payload delivered to `D3Live`'s `onZoom` handler.
public struct D3ZoomEvent {
  public let k: Double
  public let x: Double
  public let y: Double
}

/// Event payload delivered to `D3Live`'s `onBrush` handler.
public struct D3BrushEvent {
  public let selection: String
}

/// Event payload delivered to `D3Live`'s `onEmit` handler.
public struct D3EmitEvent {
  public let name: String
  public let payload: String
}

/// Event payload delivered to `D3Live`'s `onError` handler.
public struct D3ErrorEvent {
  public let code: String
  public let message: String
  public let hint: String
}

/// A D3 v7 data visualization (`@aether/d3-live`), compiled ahead of time to zero-JS SVG when
/// static or executed inside Aether's single Boa runtime + `Ae2dCanvasPlayer` when interactive.
public struct D3Live<Fallback: View>: View {
  let fallback: Fallback

  public init(
    id: String? = nil,
    code: String? = nil,
    src: String? = nil,
    data: Any? = nil,
    state: Any? = nil,
    width: Double = 640,
    height: Double = 400,
    theme: String = "auto",
    sandbox: String = "auto",
    selectedMarks: Any? = nil,
    selectable: Bool = false,
    multiSelect: Bool = false,
    panZoom: Bool = false,
    streaming: Bool = false,
    onMarkTap: ((D3MarkTapEvent) -> Void)? = nil,
    onEdgeTap: ((D3MarkTapEvent) -> Void)? = nil,
    onMarkHover: ((D3MarkHoverEvent) -> Void)? = nil,
    onSelect: ((D3SelectEvent) -> Void)? = nil,
    onZoom: ((D3ZoomEvent) -> Void)? = nil,
    onBrush: ((D3BrushEvent) -> Void)? = nil,
    onEmit: ((D3EmitEvent) -> Void)? = nil,
    onError: ((D3ErrorEvent) -> Void)? = nil,
    @ViewBuilder fallback: () -> Fallback
  ) {
    self.fallback = fallback()
  }

  public var body: some View { fallback }
}

extension D3Live where Fallback == EmptyView {
  public init(
    id: String? = nil,
    code: String? = nil,
    src: String? = nil,
    data: Any? = nil,
    state: Any? = nil,
    width: Double = 640,
    height: Double = 400,
    theme: String = "auto",
    sandbox: String = "auto",
    selectedMarks: Any? = nil,
    selectable: Bool = false,
    multiSelect: Bool = false,
    panZoom: Bool = false,
    streaming: Bool = false,
    onMarkTap: ((D3MarkTapEvent) -> Void)? = nil,
    onEdgeTap: ((D3MarkTapEvent) -> Void)? = nil,
    onMarkHover: ((D3MarkHoverEvent) -> Void)? = nil,
    onSelect: ((D3SelectEvent) -> Void)? = nil,
    onZoom: ((D3ZoomEvent) -> Void)? = nil,
    onBrush: ((D3BrushEvent) -> Void)? = nil,
    onEmit: ((D3EmitEvent) -> Void)? = nil,
    onError: ((D3ErrorEvent) -> Void)? = nil
  ) {
    self.fallback = EmptyView()
  }
}
