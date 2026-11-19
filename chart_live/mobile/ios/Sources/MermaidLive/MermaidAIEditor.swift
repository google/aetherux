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

import Foundation

/// One chat turn sent to a model.
public struct AIChatMessage: Equatable, Sendable {
  public var role: String
  public var content: String

  public init(role: String, content: String) {
    self.role = role
    self.content = content
  }
}

/// The model behind `MermaidAIEditor`: any provider (Gemini, an on-device model, a test fake). The
/// library makes no network calls of its own.
public protocol MermaidModelProvider: Sendable {
  func complete(_ messages: [AIChatMessage]) async throws -> String
}

/// The outcome of an edit: the new source (or the old one, unchanged) and why.
public struct MermaidEditResult: Sendable {
  /// The source to show: the edit when it compiled, else the original.
  public var code: String
  /// Whether `code` is new.
  public var applied: Bool
  /// How many model calls it took (1, or 2 with a repair).
  public var attempts: Int
  /// The last candidate's diagnostics.
  public var diagnostics: [MermaidDiagnostic]
}

/// Edits or writes a diagram with a model: sends the source plus the instruction, validates the
/// reply with the compiler, makes one repair attempt with the diagnostics, and returns the new
/// source only if it compiles.
public struct MermaidAIEditor: Sendable {
  public static let systemPrompt =
    "You write Mermaid diagrams for Mermaid-Live. Supported: flowchart/graph, "
    + "sequenceDiagram, stateDiagram-v2, classDiagram, erDiagram, pie, xychart-beta. "
    + "At most 500 nodes and 1000 edges. Links (click ... href) are dropped; "
    + "`click Id callback` and `click Id \"tooltip\"` work. Quote labels with "
    + "punctuation: A[\"Load (cached)\"]. Reply with one ```mermaid block and nothing else."

  let provider: any MermaidModelProvider
  let validate: @Sendable (String) throws -> MermaidReport
  let maxRepairs: Int

  public init(
    provider: any MermaidModelProvider,
    validate: @escaping @Sendable (String) throws -> MermaidReport = {
      try MermaidRenderer.validate($0)
    },
    maxRepairs: Int = 1
  ) {
    self.provider = provider
    self.validate = validate
    self.maxRepairs = maxRepairs
  }

  /// Applies `instruction` to `code` (empty `code` writes a new diagram).
  public func edit(_ code: String, instruction: String) async throws -> MermaidEditResult {
    let trimmed = code.trimmingCharacters(in: .whitespacesAndNewlines)
    var messages = [
      AIChatMessage(role: "system", content: Self.systemPrompt),
      AIChatMessage(
        role: "user",
        content: trimmed.isEmpty
          ? "Write a diagram: \(instruction)"
          : "Diagram:\n```mermaid\n\(trimmed)\n```\n\nChange: \(instruction)"),
    ]
    var attempts = 0
    var diagnostics: [MermaidDiagnostic] = []
    while attempts <= maxRepairs {
      attempts += 1
      let reply = try await provider.complete(messages)
      let candidate = Self.extractMermaid(reply)
      let report = try validate(candidate)
      diagnostics = report.diagnostics
      if report.drawn && report.errors.isEmpty {
        return MermaidEditResult(
          code: candidate, applied: true, attempts: attempts, diagnostics: diagnostics)
      }
      messages.append(AIChatMessage(role: "assistant", content: reply))
      messages.append(
        AIChatMessage(
          role: "user",
          content: "That diagram does not compile:\n"
            + diagnostics.map { "- \($0)" }.joined(separator: "\n")
            + "\nReply with the corrected diagram only."))
    }
    return MermaidEditResult(
      code: code, applied: false, attempts: attempts, diagnostics: diagnostics)
  }

  /// The first fenced block in `reply` (```mermaid or bare ```), or the whole reply.
  public static func extractMermaid(_ reply: String) -> String {
    var body = reply
    if let open = reply.range(of: "```") {
      let afterFence = reply[open.upperBound...]
      if let newline = afterFence.firstIndex(of: "\n") {
        let info = afterFence[..<newline].trimmingCharacters(in: .whitespaces).lowercased()
        let rest = afterFence[afterFence.index(after: newline)...]
        if info.isEmpty || info == "mermaid", let close = rest.range(of: "```") {
          body = String(rest[..<close.lowerBound])
        }
      }
    }
    return body.trimmingCharacters(in: .whitespacesAndNewlines) + "\n"
  }
}
