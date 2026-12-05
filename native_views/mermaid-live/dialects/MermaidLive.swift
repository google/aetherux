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

/// Event payload delivered to `MermaidLive`'s `onNodeTap` handler.
public struct MermaidNodeTapEvent {
  public let id: String
  public let kind: String
  public let label: String
  public let callback: String
  public let tooltip: String
}

/// Event payload delivered to `MermaidLive`'s `onEdgeTap` handler.
public struct MermaidEdgeTapEvent {
  /// The id the author gave the edge (`e1` in `A e1@--> B`), else `edge-N`.
  public let id: String
  public let kind: String
  public let label: String
  /// The source node's id (`[*]` for a state diagram's start or end).
  public let from: String
  /// The target node's id.
  public let to: String
}

/// Event payload delivered to `MermaidLive`'s `onRender` handler.
public struct MermaidRenderEvent {
  public let width: Double
  public let height: Double
}

/// Event payload delivered to `MermaidLive`'s `onError` handler.
public struct MermaidErrorEvent {
  public let code: String
  public let line: Int
  public let message: String
  public let suggestedFix: String
}

/// A Mermaid diagram (`@aether/mermaid-live`), compiled at build time when static or on device when
/// client-editable or pan-zoomable. `onNodeTap` gets nodes (and subgraphs, participants, states,
/// classes, entities, slices, bars, points); edges, transitions and relationships are tappable only
/// with `onEdgeTap`, and nodes win where they overlap.
public struct MermaidLive<Fallback: View>: View {
  let fallback: Fallback

  public init(
    id: String? = nil,
    code: String? = nil,
    src: String? = nil,
    theme: String = "auto",
    editable: Bool = false,
    streaming: Bool = false,
    panZoom: Bool = false,
    showSource: Bool = false,
    rtl: Bool = false,
    onNodeTap: ((MermaidNodeTapEvent) -> Void)? = nil,
    onEdgeTap: ((MermaidEdgeTapEvent) -> Void)? = nil,
    onRender: ((MermaidRenderEvent) -> Void)? = nil,
    onError: ((MermaidErrorEvent) -> Void)? = nil,
    @ViewBuilder fallback: () -> Fallback
  ) {
    self.fallback = fallback()
  }

  public var body: some View { fallback }
}

extension MermaidLive where Fallback == EmptyView {
  public init(
    id: String? = nil,
    code: String? = nil,
    src: String? = nil,
    theme: String = "auto",
    editable: Bool = false,
    streaming: Bool = false,
    panZoom: Bool = false,
    showSource: Bool = false,
    rtl: Bool = false,
    onNodeTap: ((MermaidNodeTapEvent) -> Void)? = nil,
    onEdgeTap: ((MermaidEdgeTapEvent) -> Void)? = nil,
    onRender: ((MermaidRenderEvent) -> Void)? = nil,
    onError: ((MermaidErrorEvent) -> Void)? = nil
  ) {
    self.fallback = EmptyView()
  }
}
