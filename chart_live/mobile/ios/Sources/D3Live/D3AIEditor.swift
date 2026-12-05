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

import ChartScene
import Foundation

/// The outcome of a `D3AIEditor` edit.
public struct D3EditResult: Sendable {
  /// The code to show: the edit when it passed, else the original.
  public var code: String
  public var applied: Bool
  public var attempts: Int
  /// The last candidate's diagnostics (`code`, `severity`, `message`).
  public var diagnostics: [[String: String]]
  /// Unmet constraints, if any.
  public var violations: [String]
  /// The model's one-line description of the change.
  public var summary: String
}

/// A talk-to-select result: apply `ids` with `mode` (`replace`, `add`, `remove`, `toggle`, `clear`).
public struct D3Selection: Sendable, Equatable {
  public var ids: [String]
  public var mode: String
  public var confidence: Double
  public var candidates: [String]
}

/// Checks an edit must pass besides compiling.
public struct D3EditConstraints: Sendable {
  public var preserveDataBinding = false
  public var preserveAxes = false
  public var noLintRegressions = false
  public var preservePicks: [String] = []

  public init(
    preserveDataBinding: Bool = false, preserveAxes: Bool = false, noLintRegressions: Bool = false,
    preservePicks: [String] = []
  ) {
    self.preserveDataBinding = preserveDataBinding
    self.preserveAxes = preserveAxes
    self.noLintRegressions = noLintRegressions
    self.preservePicks = preservePicks
  }

  var json: [String: Any] {
    [
      "preserveDataBinding": preserveDataBinding, "preserveAxes": preserveAxes,
      "noLintRegressions": noLintRegressions, "preservePicks": preservePicks,
    ]
  }
}

/// Edits D3-Live charts with any model, aware of the selection, with an undo stack. Prompts,
/// extraction, talk-to-select and constraint checks run in the shared Rust core
/// (`D3Renderer.aiCall`), identical to the CLI, MCP and web; the model call is yours.
///
/// ```swift
/// let editor = D3AIEditor(provider: myModel)
/// let sel = try editor.select(code, dataJson: data, query: "the top 3 bars")
/// let r = try await editor.edit(code, dataJson: data, instruction: "make these orange", selectedIds: sel.ids)
/// if r.applied { code = r.code }
/// ```
public final class D3AIEditor: @unchecked Sendable {
  let provider: any ChartModelProvider
  let maxRepairs: Int
  let aiCall: (String) -> String
  let report: (String, String) -> String
  private var undoStack: [String] = []
  private var redoStack: [String] = []
  private let lock = NSLock()

  public init(
    provider: any ChartModelProvider, maxRepairs: Int = 2, width: UInt32 = 640, height: UInt32 = 400,
    aiCall: @escaping (String) -> String = D3Renderer.aiCall,
    report: ((String, String) -> String)? = nil
  ) {
    self.provider = provider
    self.maxRepairs = maxRepairs
    self.aiCall = aiCall
    self.report =
      report ?? { code, data in D3Renderer.reportJSON(code, dataJson: data, width: width, height: height) }
  }

  public var canUndo: Bool { lock.withLock { !undoStack.isEmpty } }
  public var canRedo: Bool { lock.withLock { !redoStack.isEmpty } }

  /// Resolves a selection query against the chart's hit targets, offline.
  public func select(_ code: String, dataJson: String, query: String) throws -> D3Selection {
    let hits = Self.parse(report(code, dataJson))["hits"] ?? []
    let r = try call(["op": "select", "picks": hits, "query": query])
    return D3Selection(
      ids: r["ids"] as? [String] ?? [], mode: r["mode"] as? String ?? "replace",
      confidence: r["confidence"] as? Double ?? 0, candidates: r["candidates"] as? [String] ?? [])
  }

  /// Applies `instruction`; `selectedIds` are what "this" and "these" refer to.
  public func edit(
    _ code: String, dataJson: String, instruction: String, selectedIds: [String] = [],
    stateJson: String = "{}", constraints: D3EditConstraints = D3EditConstraints()
  ) async throws -> D3EditResult {
    let beforeReport = Self.parse(report(code, dataJson))
    let hits = beforeReport["hits"] as? [[String: Any]] ?? []
    let selection = hits.filter { selectedIds.contains($0["id"] as? String ?? "") }
    let req: [String: Any] = [
      "op": "edit_messages", "dialect": "d3", "code": code, "instruction": instruction,
      "data": Self.value(dataJson) ?? NSNull(), "state": Self.value(stateJson) ?? [:],
      "selection": selection, "constraints": constraints.json,
    ]
    var messages = Self.chat(try call(req)["messages"])
    let before = Self.validation(beforeReport)
    var diagnostics: [[String: String]] = []
    var violations: [String] = []
    var attempts = 0
    while attempts <= maxRepairs {
      attempts += 1
      let reply = try await provider.complete(messages)
      let candidate = try call(["op": "extract_code", "reply": reply])["code"] as? String ?? ""
      let after = Self.validation(Self.parse(report(candidate, dataJson)))
      let ok = after["ok"] as? Bool ?? false
      diagnostics = (after["diagnostics"] as? [[String: Any]] ?? []).map {
        $0.compactMapValues { $0 as? String }
      }
      violations =
        ok
        ? (try call([
          "op": "check_constraints", "constraints": constraints.json, "before": before, "after": after,
        ])["violations"] as? [String] ?? []) : []
      if ok && violations.isEmpty {
        lock.withLock {
          undoStack.append(code)
          redoStack.removeAll()
        }
        let tail = reply.components(separatedBy: "```").last ?? ""
        let summary = tail.split(separator: "\n").first.map { $0.trimmingCharacters(in: .whitespaces) } ?? ""
        return D3EditResult(
          code: candidate, applied: true, attempts: attempts, diagnostics: diagnostics, violations: [],
          summary: summary)
      }
      messages.append(AIChatMessage(role: "assistant", content: reply))
      let repair = try call([
        "op": "repair_message", "dialect": "d3", "diagnostics": after["diagnostics"] ?? [],
        "violations": violations,
      ])["message"]
      messages += Self.chat([repair as Any])
    }
    return D3EditResult(
      code: code, applied: false, attempts: attempts, diagnostics: diagnostics, violations: violations,
      summary: "")
  }

  /// The code before the last applied edit (pass `current` to allow redo).
  public func undo(current: String? = nil) -> String? {
    lock.withLock {
      guard let prev = undoStack.popLast() else { return nil }
      if let current { redoStack.append(current) }
      return prev
    }
  }

  /// Re-applies an undone edit (pass `current` to allow undo again).
  public func redo(current: String? = nil) -> String? {
    lock.withLock {
      guard let next = redoStack.popLast() else { return nil }
      if let current { undoStack.append(current) }
      return next
    }
  }

  private func call(_ request: [String: Any]) throws -> [String: Any] {
    let data = try JSONSerialization.data(withJSONObject: request)
    let reply = Self.parse(aiCall(String(decoding: data, as: UTF8.self)))
    if let e = reply["error"] as? String { throw D3AIError(message: e) }
    return reply
  }

  static func parse(_ json: String) -> [String: Any] {
    (try? JSONSerialization.jsonObject(with: Data(json.utf8))) as? [String: Any] ?? [:]
  }

  static func value(_ json: String) -> Any? {
    try? JSONSerialization.jsonObject(with: Data(json.utf8), options: [.fragmentsAllowed])
  }

  static func validation(_ report: [String: Any]) -> [String: Any] {
    let diags = report["diagnostics"] as? [[String: Any]] ?? []
    let ok = (report["ok"] as? Bool ?? false) && !diags.contains { ($0["severity"] as? String) == "error" }
    let ids = (report["hits"] as? [[String: Any]] ?? []).compactMap { $0["id"] as? String }
    return ["ok": ok, "diagnostics": diags, "pickIds": ids]
  }

  static func chat(_ messages: Any?) -> [AIChatMessage] {
    (messages as? [Any] ?? []).compactMap { m in
      guard let o = m as? [String: Any] else { return nil }
      let parts = o["parts"] as? [[String: Any]]
      let text = parts.map { $0.compactMap { $0["text"] as? String }.joined(separator: "\n") } ?? (o["content"] as? String ?? "")
      return AIChatMessage(role: o["role"] as? String ?? "user", content: text)
    }
  }
}

/// An error reported by the AI core.
public struct D3AIError: Error, Equatable {
  public var message: String
}
