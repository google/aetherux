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
import SwiftUI
import aether_client_core_shared
import os

/// The one consumer of a core `StateStore`'s change queue on iOS.
///
/// The Rust store invokes a `StateChangeSink` synchronously on the writing thread for every
/// committed change. The drain coalesces those callbacks into a single main-thread pass per
/// run-loop turn, pops the queue once, and fans the batch out to every subscriber (the canvas,
/// `ObservableStateStore`, tests). This is what closes the reactive loop for writes that used to
/// reach the store without anybody posting a wake-up afterwards -- typed `SET_STATE`, control
/// commits, server-action responses, plugin results -- and it is also why the canvas and the
/// observable wrapper can no longer starve each other: there is exactly one `pollStateChanges`
/// call per batch, here.
///
/// Android reaches the same design through the JNI `StateChangeListener` registered in
/// `AetherHost.kt`; `StateChangeSink` is that listener's UniFFI-facing twin.
public final class StateChangeDrain: @unchecked Sendable {
  /// One batch of committed changes, in commit order.
  public struct Event {
    public let changes: [StateChange]
    /// True when the batch was produced by a subscriber's own state derivation and re-published
    /// through `publishDerived(_:)`; such a batch must not trigger derivation again.
    public let isDerived: Bool
  }

  /// Bridges the Rust callback to the drain without retaining it: the Rust store owns the sink
  /// for as long as it is registered, and the drain must not be kept alive by its own store.
  /// `@unchecked Sendable` (the callback protocol requires `Sendable`): the only stored state is
  /// a weak reference, which the runtime reads and zeroes atomically.
  private final class Sink: StateChangeSink, @unchecked Sendable {
    weak var drain: StateChangeDrain?
    init(drain: StateChangeDrain) { self.drain = drain }
    func onStateChanged(key: String, value: String) {
      drain?.scheduleDrain()
    }
  }

  private static let registryLock = NSLock()
  /// Guarded by `registryLock`.
  nonisolated(unsafe) private static let registry =
    NSMapTable<StateStore, StateChangeDrain>.weakToStrongObjects()

  /// The drain for `store`, created on first use. Registering more than one sink per store would
  /// split the queue between consumers again, so this is the only constructor.
  public static func drain(for store: StateStore) -> StateChangeDrain {
    registryLock.lock()
    defer { registryLock.unlock() }
    if let existing = registry.object(forKey: store) { return existing }
    let drain = StateChangeDrain(store: store)
    registry.setObject(drain, forKey: store)
    return drain
  }

  /// Delivers what a user interaction just wrote to `store` in the same main-thread turn (see
  /// `drainAfterUserInteraction()`). Looks up the store's drain without creating one: a store
  /// nobody drains (a headless test, a host that polls itself) keeps its queue untouched.
  static func drainAfterUserInteraction(on store: StateStore) {
    guard PerfFlags.optimizedUpdates, Thread.isMainThread else { return }
    registryLock.lock()
    let drain = registry.object(forKey: store)
    registryLock.unlock()
    drain?.drainAfterUserInteraction()
  }

  private weak var store: StateStore?
  private let subject = PassthroughSubject<Event, Never>()
  private let lock = NSLock()
  private var drainScheduled = false
  private var deferredPendingChanges: [StateChange] = []
  private var sinkToken: UInt64 = 0
  /// True while `drainNow` is delivering a batch. Main thread only.
  private var isDraining = false

  private init(store: StateStore) {
    self.store = store
    sinkToken = store.registerChangeSink(sink: Sink(drain: self))
  }

  deinit {
    store?.unregisterChangeSink(token: sinkToken)
  }

  /// Delivers one `Event` per drained batch, on the main thread.
  public var events: AnyPublisher<Event, Never> { subject.eraseToAnyPublisher() }

  /// Called from the sink on the writing thread. The first change after a drain schedules the
  /// next one; every further change before it runs is folded into the same pass.
  fileprivate func scheduleDrain() {
    lock.lock()
    let schedule = !drainScheduled
    drainScheduled = true
    lock.unlock()
    guard schedule else { return }
    DispatchQueue.main.async { [weak self] in
      self?.drainNow()
    }
  }

  /// Pops everything the core has queued and delivers it, synchronously, to every subscriber.
  /// Main thread only. Returns the batch, empty when nothing was pending.
  ///
  /// Not re-entrant (with `PerfFlags.optimizedUpdates`): a call made while a batch is being
  /// delivered (a subscriber that writes state and drains again from inside its handler) returns
  /// empty and leaves the new changes to the next scheduled pass, so subscribers always observe
  /// batches one at a time and in order.
  @discardableResult
  public func drainNow() -> [StateChange] {
    dispatchPrecondition(condition: .onQueue(.main))
    if isDraining && PerfFlags.optimizedUpdates {
      scheduleDrain()
      return []
    }
    lock.lock()
    drainScheduled = false
    let deferred = deferredPendingChanges
    deferredPendingChanges.removeAll()
    lock.unlock()
    let polled: [StateChange]
    if let store = store, store.hasPendingStateChanges() {
      polled = store.pollStateChanges()
    } else {
      polled = []
    }
    let changes = deferred.isEmpty ? polled : (polled.isEmpty ? deferred : deferred + polled)
    guard !changes.isEmpty else { return [] }
    let wasDraining = isDraining
    isDraining = true
    defer { isDraining = wasDraining }
    subject.send(Event(changes: changes, isDerived: false))
    return changes
  }

  /// Delivers the state a user interaction (tap, control commit, text submit) just committed in
  /// the same main-thread turn instead of on the next run-loop hop, so the re-render lands in the
  /// frame that handled the touch. Mirrors Android, where the interaction's write drains
  /// synchronously on the UI thread. A no-op off the main thread, while a batch is already being
  /// delivered, or with `PerfFlags.optimizedUpdates` off (the asynchronous pass that the
  /// write already scheduled then delivers it, exactly as before).
  public func drainAfterUserInteraction() {
    guard PerfFlags.optimizedUpdates, Thread.isMainThread, !isDraining else { return }
    drainNow()
  }

  /// Re-publishes changes a subscriber pulled from the queue itself right after running state
  /// derivation, so the other subscribers see them too. Main thread only.
  public func publishDerived(_ changes: [StateChange]) {
    dispatchPrecondition(condition: .onQueue(.main))
    guard !changes.isEmpty else { return }
    subject.send(Event(changes: changes, isDerived: true))
  }

  /// Enqueues changes that were already polled before an active render pass so the next
  /// `drainNow()` delivers them synchronously (preserving order ahead of later store writes).
  internal func deferPending(_ changes: [StateChange]) {
    guard !changes.isEmpty else { return }
    lock.lock()
    deferredPendingChanges.append(contentsOf: changes)
    lock.unlock()
    scheduleDrain()
  }
}

/// High-Performance, Combine-Native Reactive State Store Wrapper for SwiftUI.
/// Wraps the UniFFI-generated StateStore and exposes state values reactively,
/// allowing SwiftUI views to bind to individual keys and redraw automatically.
///
/// Thread-safety: all mutable state is guarded by `lock`, so `setState`/`getState` may be called
/// from any thread (for example the SSE delegate queue). Publishing always happens on the main
/// thread. Per-key changes are delivered through `publisher(for:)`; `objectWillChange` fires only
/// for multi-key updates (batch commits, drained changes, deltas) so that a single key change does
/// not invalidate every observer of the store.
///
/// The wrapper never polls the core itself: `StateChangeDrain` delivers every committed change
/// (including writes made through the raw `StateStore` by typed commands, scripts and server
/// actions) and the cache is reconciled from those, so a cached value can never go stale.
public final class ObservableStateStore: ObservableObject, @unchecked Sendable {
  public let objectWillChange = ObservableObjectPublisher()

  private let coreStore: StateStore
  private let lock = NSLock()
  private var values: [String: String] = [:]
  private var isBatching: Bool = false
  private var pendingBatchValues: [String: String] = [:]
  private var keySubjects: [String: PassthroughSubject<String, Never>] = [:]
  private var cancellables = Set<AnyCancellable>()

  public init(coreStore: StateStore) {
    self.coreStore = coreStore
    ensureFoundationLocaleFormatter(in: coreStore)

    // Every committed core change -- whoever wrote it -- arrives here exactly once, on the main
    // thread, so the cache is reconciled without this wrapper ever touching the core queue.
    StateChangeDrain.drain(for: coreStore).events
      .sink { [weak self] event in
        self?.absorb(event.changes)
      }
      .store(in: &cancellables)
  }

  /// The core store this wrapper publishes. Route trust (`RouteTrustRegistry`) and the state-write
  /// gate (`writeGatedState`) are keyed on the core store, so code holding only the wrapper -- the
  /// SSE client -- reaches them through this. Writes made directly on it are reconciled into the
  /// wrapper's cache by `StateChangeDrain` like every other core write.
  public var core: StateStore { coreStore }

  // MARK: - Publishing

  /// Publisher that emits the new value whenever `key` changes. Removal is delivered as `""`.
  public func publisher(for key: String) -> AnyPublisher<String, Never> {
    lock.lock()
    defer { lock.unlock() }
    return subjectLocked(for: key).eraseToAnyPublisher()
  }

  /// Must be called with `lock` held.
  private func subjectLocked(for key: String) -> PassthroughSubject<String, Never> {
    if let existing = keySubjects[key] { return existing }
    let subject = PassthroughSubject<String, Never>()
    keySubjects[key] = subject
    return subject
  }

  /// Emits per-key notifications (and optionally `objectWillChange`) on the main thread. Always
  /// asynchronous so that a write issued during a SwiftUI body evaluation never publishes inline.
  /// The canvas is woken by `StateChangeDrain`, once per batch, not from here.
  private func publish(_ updates: [String: String], wholeStore: Bool) {
    guard !updates.isEmpty || wholeStore else { return }
    DispatchQueue.main.async { [weak self] in
      guard let self = self else { return }
      if wholeStore {
        self.objectWillChange.send()
      }
      self.lock.lock()
      let subjects = updates.compactMap { key, value in
        self.keySubjects[key].map { ($0, value) }
      }
      self.lock.unlock()
      for (subject, value) in subjects {
        subject.send(value)
      }
    }
  }

  // MARK: - Reads

  /**
   * Retrieves the state value for the given key.
   * If the value is cached locally, returns it immediately.
   * Otherwise, queries the native Rust store and caches the result. Reading never publishes.
   */
  public func getState(key: String) -> String? {
    lock.lock()
    if let cachedVal = values[key] {
      lock.unlock()
      return cachedVal
    }
    lock.unlock()

    let val = coreStore.getState(key: key)
    if let val = val {
      lock.lock()
      // Only fill the cache if a concurrent write did not get there first.
      if values[key] == nil {
        values[key] = val
      }
      lock.unlock()
    }
    return val
  }

  // MARK: - Writes

  /**
   * Mutates a state variable in both the local cache and the native Rust store.
   * Automatically posts a patch trigger notification to notify all other listeners.
   */
  public func setState(key: String, value: String) {
    coreStore.setState(key: key, value: value)

    lock.lock()
    if isBatching {
      pendingBatchValues[key] = value
      lock.unlock()
      return
    }
    values[key] = value
    lock.unlock()

    publish([key: value], wholeStore: false)
  }

  /**
   * Removes a state variable from the core store and the local cache. Subscribers of the key
   * observe an empty string, which is also what a subsequent `getState` resolves to.
   */
  public func removeState(key: String) {
    coreStore.removeState(key: key)

    lock.lock()
    if isBatching {
      pendingBatchValues[key] = ""
      lock.unlock()
      return
    }
    values.removeValue(forKey: key)
    lock.unlock()

    publish([key: ""], wholeStore: false)
  }

  /**
   * Begins transactional batching of state mutations.
   * Suppresses immediate UI notification until commitBatch() is invoked.
   */
  public func beginBatch() {
    lock.lock()
    isBatching = true
    pendingBatchValues.removeAll()
    lock.unlock()
    coreStore.beginBatch()
  }

  /**
   * Commits transactional batching of state mutations.
   * Flushes accumulated values and broadcasts a single update notification.
   */
  public func commitBatch() {
    lock.lock()
    isBatching = false
    let batchUpdates = pendingBatchValues
    pendingBatchValues.removeAll()
    for (k, v) in batchUpdates {
      if v.isEmpty {
        values.removeValue(forKey: k)
      } else {
        values[k] = v
      }
    }
    lock.unlock()

    coreStore.commitBatch()
    publish(batchUpdates, wholeStore: true)
  }

  /// Outcome of `applyStateDelta(deltaBytes:)`.
  public struct StateDeltaResult: Equatable {
    /// Number of operations the core applied: state-path writes plus entity / entity-set
    /// operations, which the core routes to the entity arena itself.
    public let opsApplied: UInt32
  }

  /**
   * Applies a binary StateDelta payload in one core call and one batch: state-path operations go
   * to the native state store (removes are true deletes) and entity / entity-set operations to
   * the Rust entity arena. The Swift wrapper does not decode the delta itself. The resulting state
   * changes reach the cache through `StateChangeDrain` like every other core write.
   *
   * A non-empty payload that applies nothing is logged: a malformed delta from the network should
   * be visible in the console.
   */
  @discardableResult
  public func applyStateDelta(deltaBytes: Data) -> StateDeltaResult {
    let opsApplied = coreStore.applyStateDelta(bytes: deltaBytes)
    if opsApplied == 0 && !deltaBytes.isEmpty {
      RuntimeEnv.shared.logger.warning(
        "[ObservableStateStore] StateDelta of \(deltaBytes.count, privacy: .public) bytes applied no operations"
      )
    }
    return StateDeltaResult(opsApplied: opsApplied)
  }

  /**
   * Merges one drained batch of core changes into the reactive cache. Only keys whose cached
   * value actually differs are published, so writes that went through `setState` (already
   * published per-key) do not trigger a second, whole-store invalidation. A removal arrives as
   * an empty value and clears the cache entry, so a later `getState` asks the core again.
   * Always runs on the main thread.
   */
  private func absorb(_ changes: [StateChange]) {
    guard !changes.isEmpty else { return }

    var updates: [String: String] = [:]
    lock.lock()
    for change in changes {
      let cached = values[change.key]
      if change.value.isEmpty {
        values.removeValue(forKey: change.key)
        if cached != "" { updates[change.key] = "" }
      } else if change.value.hasPrefix("\u{0000}__aether_eval_v") {
        values.removeValue(forKey: change.key)
        updates[change.key] = change.value
      } else if cached != change.value {
        values[change.key] = change.value
        updates[change.key] = change.value
      }
    }
    let subjects: [(PassthroughSubject<String, Never>, String)] = updates.compactMap { key, value in
      guard let subject = keySubjects[key] else { return nil }
      if value.hasPrefix("\u{0000}__aether_eval_v") {
        let resolved = coreStore.getState(key: key) ?? ""
        values[key] = resolved
        return (subject, resolved)
      }
      return (subject, value)
    }
    lock.unlock()

    guard !updates.isEmpty else { return }
    objectWillChange.send()
    for (subject, value) in subjects {
      subject.send(value)
    }
  }
}
