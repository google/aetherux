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

import Combine
import Foundation
import aether_client_core_shared

/// One agent tool (`useTool`) of the screen that shows, from the shared core's catalog
/// (`core/src/agent_tools.rs`).
public struct AgentTool: Equatable, Sendable {
  public let name: String
  /// The name agents see (`wire_name`, AE1098).
  public let wireName: String
  public let title: String
  public let description: String
  /// Whether its `availability_guard` holds now.
  public let available: Bool
  /// `"foreground"` or `"background"`.
  public let executionScope: String
  public let readOnlyHint: Bool
  public let consequentialHint: Bool
  public let untrustedContentHint: Bool
  /// Agent origins allowed to call it (WebMCP `exposedTo`); empty for any.
  public let exposedTo: [String]
  /// The tool's parameters, as the catalog's JSON array.
  public let parametersJson: String
}

/// Why an agent's call of a tool failed; the message is meant for the agent.
public struct AgentToolError: LocalizedError, Equatable, Sendable {
  public let message: String
  public init(_ message: String) { self.message = message }
  public var errorDescription: String? { message }
}

/// The agent tools of the screen the app shows, for the App Intents `tools/scaffolder.py`
/// generates (`AetherGeneratedAppIntents.swift`) or an in-app agent.
///
/// The shown `UiViewportCanvas` attaches its screen; `tools` lists its tools with their current
/// availability, `addListener` follows changes, and `invoke` runs a tool on that screen: the core
/// maps the agent's argument names back to the author's, writes the bound state keys and binds
/// `$event = {args, agentInvoked}` to `on_execute`, which runs through the normal action
/// dispatcher; the call returns the tool's `result_expr`. A form-linked tool without `autoSubmit`
/// fills its form and returns once the user submitted it, as Chrome's declarative WebMCP forms do.
@MainActor
public final class Intents {
  public static let shared = Intents()

  /// How long a form-linked tool without `autoSubmit` waits for the user to submit its form.
  public static let formSubmitTimeoutSeconds: TimeInterval = 300

  /// Runs one action through the canvas's dispatcher.
  typealias Dispatch = @MainActor (ClientAction, String) -> Void

  private struct PendingKey: Hashable {
    let viewportId: ObjectIdentifier
    let formId: String
  }

  private final class Session {
    let viewportState: UiViewportState
    let stateStore: StateStore
    var generation: Int32
    var dispatch: Dispatch
    init(
      viewportState: UiViewportState,
      stateStore: StateStore,
      generation: Int32,
      dispatch: @escaping Dispatch
    ) {
      self.viewportState = viewportState
      self.stateStore = stateStore
      self.generation = generation
      self.dispatch = dispatch
    }
  }

  private var session: Session?
  private var subSessions: [Session] = []
  private weak var observedStore: StateStore?
  private var drainCancellable: AnyCancellable?
  private var listeners: [UUID: ([AgentTool]) -> Void] = [:]
  /// Calls waiting for the user to submit a form, keyed by `(viewportState, formId)`.
  private var pending: [PendingKey: (id: UUID, cont: CheckedContinuation<Void, Error>)] = [:]

  private static func treeGeneration(of viewportState: UiViewportState) -> Int32 {
    c_upb_tree_generation(viewportState.getRawPointerOrZero())
  }

  private func syncDrainSubscription() {
    guard let root = session,
      allSessions.contains(where: { $0.viewportState.agentToolsHasTools() })
    else {
      drainCancellable = nil
      observedStore = nil
      return
    }
    if observedStore === root.stateStore, drainCancellable != nil {
      return
    }
    observedStore = root.stateStore
    drainCancellable = StateChangeDrain.drain(for: root.stateStore).events.sink { [weak self] _ in
      guard let self else { return }
      if Thread.isMainThread {
        MainActor.assumeIsolated {
          self.refresh()
        }
      } else {
        Task { @MainActor in
          self.refresh()
        }
      }
    }
  }

  private var allSessions: [Session] {
    guard let root = session else { return [] }
    return subSessions.isEmpty ? [root] : [root] + subSessions
  }

  private func selectSession(for tool: String) -> Session? {
    guard let root = session else { return nil }
    if subSessions.isEmpty { return root }
    var seenWire = Set<String>()
    let catalogs: [(Session, [AgentTool])] = allSessions.map { s in
      let decoded =
        s.viewportState.agentToolsHasTools()
        ? Self.decodeCatalog(s.viewportState.agentToolsCatalogEncoded(store: s.stateStore))
          .filter { seenWire.insert($0.wireName).inserted }
        : []
      return (s, decoded)
    }
    if let hit = catalogs.first(where: { $0.1.contains { $0.wireName == tool } }) {
      return hit.0
    }
    if let hit = catalogs.first(where: { $0.1.contains { $0.name == tool } }) {
      return hit.0
    }
    return root
  }

  /// The tools of the screen that shows (empty when none shows).
  public private(set) var tools: [AgentTool] = []

  init() {}

  /// Adds `listener` and calls it with the current tools; keep the returned token to stay
  /// subscribed, and pass it to `removeListener` to stop.
  @discardableResult
  public func addListener(_ listener: @escaping ([AgentTool]) -> Void) -> UUID {
    let id = UUID()
    listeners[id] = listener
    listener(tools)
    return id
  }

  public func removeListener(_ id: UUID) {
    listeners[id] = nil
  }

  /// Runs `tool` (its wire name, or its author name) with `arguments` keyed by wire names on the
  /// screen that shows, and returns its result.
  public func invoke(tool: String, arguments: [String: Any]) async throws -> String {
    guard JSONSerialization.isValidJSONObject(arguments),
      let data = try? JSONSerialization.data(withJSONObject: arguments),
      let json = String(data: data, encoding: .utf8)
    else {
      throw AgentToolError("The arguments are not valid JSON.")
    }
    return try await invokeJson(tool: tool, argumentsJson: json)
  }

  /// Runs `tool` (its wire name, or its author name) with `argumentsJson` (a JSON object string
  /// keyed by wire names) on the screen that shows, and returns its result.
  public func invokeJson(tool: String, argumentsJson: String) async throws -> String {
    guard let s = selectSession(for: tool) else {
      throw AgentToolError("No screen with agent tools is showing.")
    }
    let prepared = Self.decodeInvocation(
      s.viewportState.agentToolPrepareInvocation(
        name: tool, wireArgsJson: argumentsJson, store: s.stateStore))
    guard prepared.ok else { throw AgentToolError(prepared.error) }
    let vp = s.viewportState.getRawPointerOrZero()
    for (nodeId, _) in prepared.fields where !nodeId.isEmpty {
      FormRegistry.shared.unregister(nodeId: nodeId)
      if vp != 0 {
        let node = upbFindById(vp: vp, id: nodeId)
        if node.isValid {
          let fieldName = formFieldName(of: node, vp: vp) ?? nodeId
          FormRegistry.shared.unregisterField(
            formId: owningFormId(of: node, vp: vp), fieldName: fieldName)
        }
      }
    }
    if prepared.awaitUserSubmit {
      return try await awaitSubmission(prepared, session: s)
    }
    for (i, action) in prepared.actions.enumerated() {
      s.dispatch(action, "agent:\(prepared.tool):\(i)")
    }
    await Self.settle()
    return s.viewportState.agentToolEvaluateResult(
      name: prepared.tool, eventJson: prepared.eventJson, store: s.stateStore)
  }

  // MARK: Canvas wiring

  /// Attaches the shown screen (idempotent) and re-reads its catalog when the viewport or layout
  /// generation changes.
  func attach(viewportState: UiViewportState, stateStore: StateStore, dispatch: @escaping Dispatch)
  {
    let gen = Self.treeGeneration(of: viewportState)
    if let s = session, s.viewportState === viewportState, s.stateStore === stateStore {
      s.dispatch = dispatch
      if s.generation != gen {
        s.generation = gen
        cancelPending(for: viewportState, reason: "The screen changed.")
        syncDrainSubscription()
        refresh()
      }
      return
    }
    cancelPending("The screen changed.")
    subSessions.removeAll()
    session = Session(
      viewportState: viewportState, stateStore: stateStore, generation: gen, dispatch: dispatch)
    syncDrainSubscription()
    refresh()
  }

  /// The screen `viewportState` shows is leaving.
  func detach(viewportState: UiViewportState) {
    guard let s = session, s.viewportState === viewportState else { return }
    session = nil
    subSessions.removeAll()
    syncDrainSubscription()
    cancelPending("The screen closed.")
    publish([])
  }

  /// Attaches a mounted `<LazyView>` sub-screen in mount order; the root screen wins on duplicates.
  func addSubViewport(
    viewportState: UiViewportState, stateStore: StateStore, dispatch: @escaping Dispatch
  ) {
    guard let root = session, root.stateStore === stateStore, root.viewportState !== viewportState
    else { return }
    let gen = Self.treeGeneration(of: viewportState)
    if let existing = subSessions.first(where: { $0.viewportState === viewportState }) {
      existing.dispatch = dispatch
      if existing.generation != gen {
        existing.generation = gen
        cancelPending(for: viewportState, reason: "The screen changed.")
        syncDrainSubscription()
        refresh()
      }
      return
    }
    subSessions.append(
      Session(
        viewportState: viewportState, stateStore: stateStore, generation: gen, dispatch: dispatch))
    syncDrainSubscription()
    refresh()
  }

  /// Detaches a `<LazyView>` sub-screen and fails any calls waiting for its forms.
  func removeSubViewport(viewportState: UiViewportState) {
    let before = subSessions.count
    subSessions.removeAll { $0.viewportState === viewportState }
    guard subSessions.count != before else { return }
    cancelPending(for: viewportState, reason: "The screen changed.")
    syncDrainSubscription()
    refresh()
  }

  /// Re-reads the catalog (guards evaluated against the store) and publishes changes.
  func refresh() {
    guard session != nil else { return publish([]) }
    syncDrainSubscription()
    var seen = Set<String>()
    var merged: [AgentTool] = []
    for s in allSessions where s.viewportState.agentToolsHasTools() {
      for tool in Self.decodeCatalog(s.viewportState.agentToolsCatalogEncoded(store: s.stateStore))
      where seen.insert(tool.wireName).inserted {
        merged.append(tool)
      }
    }
    publish(merged)
  }

  /// The user submitted form `formId` of the screen `viewportState` shows.
  func formSubmitted(viewportState: UiViewportState, formId: String) {
    guard allSessions.contains(where: { $0.viewportState === viewportState }) else { return }
    let key = PendingKey(viewportId: ObjectIdentifier(viewportState), formId: formId)
    pending.removeValue(forKey: key)?.cont.resume()
  }

  /// `attach` from the canvas (any isolation): runs synchronously on the main thread or hops to it.
  nonisolated static func canvasShows(
    viewportState: UiViewportState, stateStore: StateStore,
    dispatch: @escaping @MainActor (ClientAction, String) -> Void
  ) {
    if Thread.isMainThread {
      MainActor.assumeIsolated {
        Intents.shared.attach(
          viewportState: viewportState, stateStore: stateStore, dispatch: dispatch)
      }
    } else {
      Task { @MainActor in
        Intents.shared.attach(
          viewportState: viewportState, stateStore: stateStore, dispatch: dispatch)
      }
    }
  }

  /// `detach` from the canvas (any isolation): runs synchronously on the main thread or hops to it.
  nonisolated static func canvasLeaves(viewportState: UiViewportState) {
    if Thread.isMainThread {
      MainActor.assumeIsolated {
        Intents.shared.detach(viewportState: viewportState)
      }
    } else {
      Task { @MainActor in Intents.shared.detach(viewportState: viewportState) }
    }
  }

  /// Attaches a `<LazyView>` sub-viewport on the main actor.
  nonisolated static func lazyViewShows(
    viewportState: UiViewportState, stateStore: StateStore,
    dispatch: @escaping @MainActor (ClientAction, String) -> Void
  ) {
    if Thread.isMainThread {
      MainActor.assumeIsolated {
        Intents.shared.addSubViewport(
          viewportState: viewportState, stateStore: stateStore, dispatch: dispatch)
      }
    } else {
      Task { @MainActor in
        Intents.shared.addSubViewport(
          viewportState: viewportState, stateStore: stateStore, dispatch: dispatch)
      }
    }
  }

  /// Detaches a `<LazyView>` sub-viewport on the main actor.
  nonisolated static func lazyViewLeaves(viewportState: UiViewportState) {
    if Thread.isMainThread {
      MainActor.assumeIsolated {
        Intents.shared.removeSubViewport(viewportState: viewportState)
      }
    } else {
      Task { @MainActor in
        Intents.shared.removeSubViewport(viewportState: viewportState)
      }
    }
  }

  /// `formSubmitted` from any thread (the form's submit path).
  nonisolated static func notifyFormSubmitted(viewportState: UiViewportState, formId: String) {
    if Thread.isMainThread {
      MainActor.assumeIsolated {
        Intents.shared.formSubmitted(viewportState: viewportState, formId: formId)
      }
    } else {
      Task { @MainActor in
        Intents.shared.formSubmitted(viewportState: viewportState, formId: formId)
      }
    }
  }

  func cancelPending(for viewportState: UiViewportState, reason: String) {
    let targetId = ObjectIdentifier(viewportState)
    var victims: [CheckedContinuation<Void, Error>] = []
    for (k, v) in pending where k.viewportId == targetId {
      victims.append(v.cont)
      pending.removeValue(forKey: k)
    }
    for c in victims { c.resume(throwing: AgentToolError(reason)) }
  }

  func cancelPending(_ reason: String) {
    let all = pending.values
    pending.removeAll()
    for p in all { p.cont.resume(throwing: AgentToolError(reason)) }
  }

  private func publish(_ next: [AgentTool]) {
    guard next != tools else { return }
    tools = next
    for l in listeners.values { l(next) }
  }

  private func awaitSubmission(_ prepared: Invocation, session s: Session) async throws -> String {
    let key = PendingKey(viewportId: ObjectIdentifier(s.viewportState), formId: prepared.formNodeId)
    let id = UUID()
    let timeout = Task { @MainActor [weak self] in
      try? await Task.sleep(nanoseconds: UInt64(Self.formSubmitTimeoutSeconds * 1_000_000_000))
      guard let self, let p = self.pending[key], p.id == id else { return }
      self.pending[key] = nil
      p.cont.resume(throwing: AgentToolError("The user did not submit the form in time."))
    }
    defer { timeout.cancel() }
    try await withCheckedThrowingContinuation { (cont: CheckedContinuation<Void, Error>) in
      if let old = pending.removeValue(forKey: key) {
        old.cont.resume(throwing: AgentToolError("Superseded by a newer call."))
      }
      pending[key] = (id, cont)
    }
    let submission = Self.decodeSubmission(
      s.viewportState.agentToolSubmission(
        name: prepared.tool, agentEventJson: prepared.eventJson, store: s.stateStore))
    if submission.actions.isEmpty { return submission.result }
    for (i, action) in submission.actions.enumerated() {
      s.dispatch(action, "agent:\(prepared.tool):submit:\(i)")
    }
    await Self.settle()
    let result = s.viewportState.agentToolEvaluateResult(
      name: prepared.tool, eventJson: submission.eventJson, store: s.stateStore)
    return result.isEmpty ? submission.result : result
  }

  /// Lets the work an action scheduled (state drains, the next frame) run.
  private static func settle() async {
    try? await Task.sleep(nanoseconds: 16_000_000)
  }

  // MARK: Core buffers (cursor format of `core/src/agent_tools.rs`)

  struct Invocation {
    var ok = false
    var error = ""
    var tool = ""
    var eventJson = ""
    var fields: [(String, String)] = []
    var awaitUserSubmit = false
    var formNodeId = ""
    var actions: [ClientAction] = []
  }

  struct Submission {
    var eventJson = "{}"
    var result = ""
    var actions: [ClientAction] = []
  }

  static func decodeInvocation(_ data: Data) -> Invocation {
    guard !data.isEmpty else {
      return Invocation(ok: false, error: "The screen is not available.")
    }
    var c = UpbBinaryCursor(data)
    var out = Invocation()
    out.ok = c.bool()
    out.error = c.str()
    if c.isMalformed { return Invocation(ok: false, error: "The tool could not be prepared.") }
    if !out.ok { return out }
    out.tool = c.str()
    out.eventJson = c.str()
    for _ in 0..<c.count() { out.fields.append((c.str(), c.str())) }
    out.awaitUserSubmit = c.bool()
    out.formNodeId = c.str()
    out.actions = readActions(&c)
    return c.isMalformed ? Invocation(ok: false, error: "The tool could not be prepared.") : out
  }

  static func decodeSubmission(_ data: Data) -> Submission {
    guard !data.isEmpty else { return Submission() }
    var c = UpbBinaryCursor(data)
    var out = Submission()
    out.eventJson = c.str()
    out.result = c.str()
    out.actions = readActions(&c)
    return c.isMalformed ? Submission() : out
  }

  private static func readActions(_ c: inout UpbBinaryCursor) -> [ClientAction] {
    let count = c.count()
    var out: [ClientAction] = []
    for _ in 0..<count {
      let action = ClientAction(cursor: &c)
      if c.isMalformed { break }
      out.append(action)
    }
    return out
  }

  /// Decodes `agentToolsCatalogEncoded(store:)`; a malformed buffer decodes to no tools.
  static func decodeCatalog(_ data: Data) -> [AgentTool] {
    guard !data.isEmpty else { return [] }
    var c = UpbBinaryCursor(data)
    var out: [AgentTool] = []
    for _ in 0..<c.count() {
      let name = c.str()
      let wireName = c.str()
      let title = c.str()
      let description = c.str()
      let available = c.bool()
      let scope = c.str()
      let readOnly = c.bool()
      let consequential = c.bool()
      let untrusted = c.bool()
      var exposed: [String] = []
      for _ in 0..<c.count() { exposed.append(c.str()) }
      let params = c.str()
      if c.isMalformed { return [] }
      out.append(
        AgentTool(
          name: name, wireName: wireName, title: title, description: description,
          available: available, executionScope: scope, readOnlyHint: readOnly,
          consequentialHint: consequential, untrustedContentHint: untrusted,
          exposedTo: exposed, parametersJson: params))
    }
    return out
  }

  /// An object parameter (passed as JSON text by App Intents) as a JSON value; text that is not
  /// a JSON object stays a string, and the core reports the type mismatch.
  public nonisolated static func jsonObject(_ text: String) -> Any {
    guard let data = text.data(using: .utf8),
      let obj = try? JSONSerialization.jsonObject(with: data),
      obj is [String: Any]
    else { return text }
    return obj
  }
}
