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

import MermaidLive
import SwiftUI

/// A "describe a diagram" screen: type a request, any model writes or edits the diagram, and
/// `MermaidLive` draws it. Pass your own provider (Gemini, an on-device model, ...); the sample
/// makes no network calls of its own.
public struct MermaidLiveSample: View {
  let provider: any MermaidModelProvider
  @State private var code =
    "flowchart LR\n  A([Client]) -->|gRPC| B{Auth}\n  B -->|ok| C[(DB)]\n  B -->|no| D[Login]\n"
  @State private var request = ""
  @State private var status = "Tap a node, or describe a change."
  @State private var diagnostics: [MermaidDiagnostic] = []

  public init(provider: any MermaidModelProvider) { self.provider = provider }

  public var body: some View {
    ScrollView {
      VStack(alignment: .leading, spacing: 12) {
        MermaidLive(code: code, theme: .auto, panZoom: true) { hit in
          status = "\(hit.kind) \(hit.id): \(hit.label)"
        }
        .onMermaidError { diagnostics = $0 }
        .onMermaidRender { diagnostics = $0.diagnostics }
        Text(status).font(.callout)
        HStack {
          TextField("Describe a change", text: $request).textFieldStyle(.roundedBorder)
          Button("Edit") {
            let (current, instruction) = (code, request)
            Task {
              status = "Asking the model…"
              do {
                let result = try await MermaidAIEditor(provider: provider)
                  .edit(current, instruction: instruction)
                if result.applied { code = result.code }
                status = result.applied ? "Updated." : "The model's diagram did not compile."
                diagnostics = result.diagnostics
              } catch {
                status = "The model failed: \(error.localizedDescription)"
              }
            }
          }
        }
        TextEditor(text: $code).font(.system(.footnote, design: .monospaced)).frame(minHeight: 120)
        ForEach(Array(diagnostics.enumerated()), id: \.offset) { _, d in
          Text(d.description).font(.caption)
        }
      }
      .padding()
    }
  }
}
