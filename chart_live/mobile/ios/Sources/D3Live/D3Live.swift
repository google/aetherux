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

/// Standalone SwiftUI view drawing D3 v7 chart scripts natively via `ChartSceneCanvas` with zero
/// WebView or network access.
///
/// `onEdgeTap` makes links (`kind == "edge"`, with `from` / `to`) tap targets; marks win where
/// they overlap. `selection` draws outline-following rings and, as a binding, enables
/// tap-to-select (a tap selects the target, a tap on empty space clears).
public struct D3Live: View {
  let code: String
  let dataJson: String
  let width: UInt32
  let height: UInt32
  let theme: D3Theme
  let panZoom: Bool
  let onMarkTap: ((HitTarget) -> Void)?
  let onEdgeTap: ((HitTarget) -> Void)?
  let selection: Binding<Set<String>>?
  var onError: (([D3Diagnostic]) -> Void)?
  var onRender: ((D3Report) -> Void)?

  @State private var shown: D3Render?
  @Environment(\.colorScheme) private var colorScheme

  public init(
    code: String,
    dataJson: String = "[]",
    width: UInt32 = 640,
    height: UInt32 = 400,
    theme: D3Theme = .auto,
    panZoom: Bool = false,
    selection: Binding<Set<String>>? = nil,
    onMarkTap: ((HitTarget) -> Void)? = nil,
    onEdgeTap: ((HitTarget) -> Void)? = nil
  ) {
    self.code = code
    self.dataJson = dataJson
    self.width = width
    self.height = height
    self.theme = theme
    self.panZoom = panZoom
    self.onMarkTap = onMarkTap
    self.onEdgeTap = onEdgeTap
    self.selection = selection
  }

  /// Registers a callback invoked whenever compilation fails or produces `DL*` errors.
  public func onD3Error(_ action: @escaping ([D3Diagnostic]) -> Void) -> D3Live {
    var copy = self
    copy.onError = action
    return copy
  }

  /// Registers a callback invoked when a new chart scene renders cleanly.
  public func onD3Render(_ action: @escaping (D3Report) -> Void) -> D3Live {
    var copy = self
    copy.onRender = action
    return copy
  }

  private struct Key: Equatable {
    let code: String
    let dataJson: String
    let width: UInt32
    let height: UInt32
    let theme: D3Theme
  }

  public var body: some View {
    content
      .task(
        id: Key(code: code, dataJson: dataJson, width: width, height: height, theme: theme)
      ) {
        let (code, dataJson, width, height, theme) =
          (self.code, self.dataJson, self.width, self.height, self.theme)
        let result = await Task.detached(priority: .userInitiated) {
          try? D3Renderer.render(
            code, dataJson: dataJson, width: width, height: height, theme: theme)
        }.value
        guard !Task.isCancelled else { return }
        guard let result else {
          onError?([
            D3Diagnostic(code: "DL100", severity: .error, message: "render failed", hint: nil)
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

  @ViewBuilder private var content: some View {
    if let render = shown, let scene = render.scene {
      let ratio = scene.width > 0 && scene.height > 0 ? CGFloat(scene.width / scene.height) : 1
      ChartSceneCanvas(
        scene: scene,
        dark: theme == .auto && colorScheme == .dark,
        panZoom: panZoom,
        selectedIds: selection?.wrappedValue ?? [],
        onHit: chartHitHandler(onMark: onMarkTap, onEdge: onEdgeTap, selection: selection),
        onMiss: selection.map { binding in { binding.wrappedValue = [] } }
      )
      .aspectRatio(ratio, contentMode: .fit)
      .accessibilityElement()
      .accessibilityLabel(
        "D3 chart, \(render.report.itemCount) items, \(render.report.hits.count) marks"
      )
      .accessibilityAddTraits(.isImage)
    } else {
      Color.clear
    }
  }
}
