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

@_exported import ChartScene
import SwiftUI

/// A Mermaid diagram drawn natively: no WebView, no network. Compiles off the main thread; the last
/// drawn diagram stays on screen until new `code` draws (atomic swap), so streaming and editing
/// never flash an error.
///
/// ```swift
/// MermaidLive(code: code, theme: .auto, panZoom: true) { hit in
///   showDetails(hit.id)
/// }
/// .onEdgeTap { edge in showFlow(from: edge.from, to: edge.to) }
/// .onMermaidError { diagnostics in /* show, or send back to the model */ }
/// ```
///
/// `onNodeTap` gets nodes, subgraphs, participants, messages, states, classes, entities, slices,
/// bars and points. Edges, transitions and relationships are tappable only with `onEdgeTap`
/// (`kind == "edge"`, with `from` and `to`); nodes win where they overlap.
public struct MermaidLive: View {
  let code: String
  let theme: MermaidTheme
  let streaming: Bool
  let panZoom: Bool
  let onNodeTap: ((HitTarget) -> Void)?
  var onEdgeTapAction: ((HitTarget) -> Void)?
  var selectionBinding: Binding<Set<String>>?
  var onError: (([MermaidDiagnostic]) -> Void)?
  var onRender: ((MermaidReport) -> Void)?

  @State private var shown: MermaidRender?
  @Environment(\.colorScheme) private var colorScheme

  public init(
    code: String, theme: MermaidTheme = .auto, streaming: Bool = false, panZoom: Bool = false,
    onNodeTap: ((HitTarget) -> Void)? = nil
  ) {
    self.code = code
    self.theme = theme
    self.streaming = streaming
    self.panZoom = panZoom
    self.onNodeTap = onNodeTap
  }

  /// Makes edges, transitions and relationships tappable, calling `action` with the edge.
  public func onEdgeTap(_ action: @escaping (HitTarget) -> Void) -> MermaidLive {
    var copy = self
    copy.onEdgeTapAction = action
    return copy
  }

  /// Draws outline-following rings around the selected hits and enables tap-to-select (a tap
  /// selects the target, a tap on empty space clears).
  public func selection(_ binding: Binding<Set<String>>) -> MermaidLive {
    var copy = self
    copy.selectionBinding = binding
    return copy
  }

  /// Called with the diagnostics when new code draws nothing or has errors.
  public func onMermaidError(_ action: @escaping ([MermaidDiagnostic]) -> Void) -> MermaidLive {
    var copy = self
    copy.onError = action
    return copy
  }

  /// Called with the report when new code draws.
  public func onMermaidRender(_ action: @escaping (MermaidReport) -> Void) -> MermaidLive {
    var copy = self
    copy.onRender = action
    return copy
  }

  private struct Key: Equatable {
    let code: String
    let theme: MermaidTheme
    let streaming: Bool
    let edgeHits: Bool
  }

  public var body: some View {
    content
      .task(
        id: Key(code: code, theme: theme, streaming: streaming, edgeHits: onEdgeTapAction != nil)
      ) {
        let (code, theme, streaming) = (self.code, self.theme, self.streaming)
        let edgeHits = onEdgeTapAction != nil
        let result = await Task.detached(priority: .userInitiated) {
          try? MermaidRenderer.render(
            code, theme: theme, streaming: streaming, edgeHits: edgeHits)
        }.value
        guard !Task.isCancelled else { return }
        guard let result else {
          onError?([
            MermaidDiagnostic(
              code: "ML000", severity: .error, line: 1, column: 1, message: "failed",
              suggestedFix: nil)
          ])
          return
        }
        if result.scene != nil {
          shown = result
          onRender?(result.report)
        }
        if result.scene == nil || !result.report.errors.isEmpty {
          onError?(result.report.diagnostics)
        }
      }
  }

  /// Routes a tap to `onEdgeTap` or `onNodeTap` by kind, and to the selection.
  private var onHit: ((HitTarget) -> Void)? {
    chartHitHandler(onMark: onNodeTap, onEdge: onEdgeTapAction, selection: selectionBinding)
  }

  @ViewBuilder private var content: some View {
    if let render = shown, let scene = render.scene {
      let ratio = scene.width > 0 && scene.height > 0 ? CGFloat(scene.width / scene.height) : 1
      ChartSceneCanvas(
        scene: scene, dark: theme == .auto && colorScheme == .dark, panZoom: panZoom,
        selectedIds: selectionBinding?.wrappedValue ?? [], onHit: onHit,
        onMiss: selectionBinding.map { binding in { binding.wrappedValue = [] } }
      )
      .aspectRatio(ratio, contentMode: .fit)
      .accessibilityElement()
      .accessibilityLabel(
        "\(render.report.kind) diagram, \(render.report.nodeCount) nodes, "
          + "\(render.report.edgeCount) edges"
      )
      .accessibilityAddTraits(.isImage)
    } else {
      Color.clear
    }
  }
}
