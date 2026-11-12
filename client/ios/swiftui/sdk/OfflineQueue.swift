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
import aether_client_core_shared
import os

#if canImport(Network)
  import Network
#endif
#if canImport(UIKit) && !os(watchOS)
  import UIKit
#endif

/// The server actions an app queues while offline (`AppPolicy.offline` in
/// `repository_bundle.proto`, `offline.queue` in `aether_app_config.json`), read only from the
/// compiled bundle the app ships (`fromBundle`) (STATE_SEMANTICS.md §6a).
public struct OfflinePolicy: Equatable, Sendable {
  /// Path patterns: `/api/todos` exactly, or every path under `/api/todos/` for `/api/todos/*`.
  public let queue: [String]

  public init(queue: [String] = []) {
    self.queue = queue
  }

  /// Nothing is queued (the default until configured from the shipped bundle).
  public static let closed = OfflinePolicy()

  /// Whether the app queues any action.
  public var enabled: Bool { !queue.isEmpty }

  /// Whether an action to `path` (a URL path, no query) is queued while offline.
  public func matchesPath(_ path: String) -> Bool {
    queue.contains { p in p.hasSuffix("*") ? path.hasPrefix(String(p.dropLast())) : path == p }
  }

  /// Decodes the `OfflinePolicy` stamped into `bundleBytes`, or `closed` without one.
  public static func fromBundle(bundleBytes: Data) -> OfflinePolicy {
    let queue = aetheruxClientOfflineQueue(bundleBytes: bundleBytes)
    return queue.isEmpty ? .closed : OfflinePolicy(queue: queue)
  }
}

/// One queued server action: the request exactly as it would have been sent, before credentials.
struct OfflineQueuedAction: Codable, Equatable, Sendable {
  /// Unique; sent as `Idempotency-Key` on every attempt.
  let id: String
  /// The resolved URL as sent.
  let url: String
  let method: String
  let headers: [String: String]
  let body: Data?
  /// `ServerActionParams.auth`.
  let endpointAuth: Int32
  /// Whether the dispatching route was trusted: a replay keeps its credentials rule (§22).
  let trusted: Bool
  /// The dispatching route's path: the reply's state applies only while it is shown.
  let route: String
  /// The rollback frame of its optimistic entity edit, unique to this entry.
  let rollbackId: String?
  let createdAt: Double
  /// Replies that asked to retry (5xx, 408, 425, 429, 401).
  var attempts: Int
  /// The signed-in account's id when it was queued; empty when signed out or without auth.
  let account: String
}

/// The iOS offline action queue (STATE_SEMANTICS.md §6a), the same contract as the web runtime's
/// (`plugins/rpc.ts`, `outbox.ts`) and Android's `OfflineQueue`.
///
/// A same-origin HTTP server action whose path the app lists in `offline.queue` and whose request
/// fails before any response arrives is kept here, as the exact request, instead of failing: its
/// optimistic edits stay applied and neither `error_state_key` nor `on_error` / `on_success` run.
/// The queue lives in Application Support (excluded from backups; it survives a relaunch) and is
/// sent oldest first when the network path becomes satisfied, when the host `configure`s it, or
/// on `flush()` (hosts call it when the scene becomes active), each request with an
/// `Idempotency-Key` that stays the same across attempts: a 2xx commits the edit; no response,
/// 401, 408, 425, 429 or 5xx keeps it and stops (after `maxReplayAttempts` such replies it is
/// rejected); any other status rejects it: the entity edit is rolled back and
/// `sys.offline.rejected` = `{url, status}`. `sys.offline.pending` holds the queue's length. Each
/// entry remembers the signed-in account it was queued under: once another account (or none)
/// signs in, it is discarded and its edit rolled back (`onAuthSnapshot`).
public final class OfflineQueue: @unchecked Sendable {
  public static let shared = OfflineQueue()

  /// Most queued actions; one more is refused (the action fails as offline).
  public static let maxEntries = 200
  /// Replies asking to retry after which a queued action is given up.
  public static let maxReplayAttempts = 5

  static let fileName = "aether_offline_actions.json"
  static let pendingKey = "sys.offline.pending"
  static let rejectedKey = "sys.offline.rejected"

  private let lock = NSLock()
  private var _policy = OfflinePolicy.closed
  private var storageDirectory: URL?
  private weak var stateStore: StateStore?
  private var currentRoute: (@MainActor @Sendable () -> String?)?
  private var currentAccount = ""
  private var accountResolved = false
  /// Bumped when entries are dropped: a drain that started before stops sending.
  private var generation = 0
  private var draining = false
  private var drainAgain = false
  private var observingForeground = false
  #if canImport(Network)
    private var monitor: NWPathMonitor?
    private var pathSatisfied = true
  #endif

  /// Called on the main actor with the path and status of a rejected action (the native
  /// counterpart of web's `aether:offline_action_rejected`).
  public var onRejected: (@MainActor @Sendable (String, Int) -> Void)? {
    get { locked { _onRejected } }
    set { locked { _onRejected = newValue } }
  }
  private var _onRejected: (@MainActor @Sendable (String, Int) -> Void)?

  /// Test seam: whether the device has a network; production asks `NWPathMonitor`.
  var isOnlineOverrideForTest: (@Sendable () -> Bool)? {
    get { locked { _isOnlineOverride } }
    set { locked { _isOnlineOverride = newValue } }
  }
  private var _isOnlineOverride: (@Sendable () -> Bool)?

  init() {}

  private func locked<T>(_ body: () -> T) -> T {
    lock.lock()
    defer { lock.unlock() }
    return body()
  }

  /// The app's policy; `closed` queues nothing.
  public var policy: OfflinePolicy {
    get { locked { _policy } }
    set { locked { _policy = newValue } }
  }

  /// Binds the queue to the app: `policy` from the shipped bundle (`OfflinePolicy.fromBundle`),
  /// `stateStore` for `sys.offline.*` and the queued edits, and `currentRoute`, the path of the
  /// route on screen (a replayed reply's state applies only while its route is shown; without it,
  /// always). Publishes `sys.offline.pending`, sends the queue if online, and sends it again
  /// whenever the network path becomes satisfied. `storageDirectory` overrides where the queue is
  /// kept (tests).
  @MainActor
  public func configure(
    policy: OfflinePolicy,
    stateStore: StateStore,
    currentRoute: (@MainActor @Sendable () -> String?)? = nil,
    storageDirectory: URL? = nil
  ) {
    let dir = storageDirectory ?? Self.defaultStorageDirectory()
    let (resolved, account) = locked { () -> (Bool, String) in
      _policy = policy
      self.storageDirectory = dir
      self.stateStore = stateStore
      self.currentRoute = currentRoute
      return (accountResolved, currentAccount)
    }
    // Signed in before the queue was bound: entries of another account go now.
    if resolved { dropEntries { $0.account != account } }
    let pending = readEntries().count
    if policy.enabled || pending > 0 { publishPending(stateStore, pending) }
    startMonitor()
    Task { await self.flush() }
  }

  /// Detaches `stateStore` when its owner goes away.
  public func unbind(_ stateStore: StateStore) {
    locked {
      if self.stateStore === stateStore {
        self.stateStore = nil
        currentRoute = nil
      }
    }
  }

  private static func defaultStorageDirectory() -> URL? {
    guard
      var dir = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)
        .first?.appendingPathComponent("aether", isDirectory: true)
    else { return nil }
    try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    var values = URLResourceValues()
    values.isExcludedFromBackup = true
    try? dir.setResourceValues(values)
    return dir
  }

  private func startMonitor() {
    #if canImport(UIKit) && !os(watchOS)
      // Back in the foreground: send what was queued (the web runtime's `visibilitychange`).
      let observe = locked { () -> Bool in
        defer { observingForeground = true }
        return !observingForeground
      }
      if observe {
        NotificationCenter.default.addObserver(
          forName: UIApplication.didBecomeActiveNotification, object: nil, queue: nil
        ) { [weak self] _ in
          guard let self else { return }
          Task { await self.flush() }
        }
      }
    #endif
    #if canImport(Network)
      let shouldStart = locked { () -> Bool in
        guard monitor == nil else { return false }
        monitor = NWPathMonitor()
        return true
      }
      guard shouldStart, let monitor = locked({ monitor }) else { return }
      monitor.pathUpdateHandler = { [weak self] path in
        guard let self else { return }
        let satisfied = path.status == .satisfied
        let becameOnline = self.locked { () -> Bool in
          let was = self.pathSatisfied
          self.pathSatisfied = satisfied
          return satisfied && !was
        }
        if becameOnline { Task { await self.flush() } }
      }
      monitor.start(queue: DispatchQueue(label: "com.google.aetherux.offline-queue"))
    #endif
  }

  private var isOnline: Bool {
    if let override = isOnlineOverrideForTest { return override() }
    #if canImport(Network)
      return locked { pathSatisfied }
    #else
      return true
    #endif
  }

  /// Whether a failed action is queued: an HTTP (not gRPC) action outside a foreign origin's
  /// session, with a body-carrying method, to the app's own server at a path the app lists.
  func isQueueable(url: URL, method: String, isGrpc: Bool, trust: RouteTrust) -> Bool {
    let (p, dir) = locked { (_policy, storageDirectory) }
    guard p.enabled, !isGrpc, trust.sessionOrigin == nil, dir != nil else { return false }
    let m = method.uppercased()
    guard m != "GET", m != "HEAD" else { return false }
    let base = RuntimeEnv.shared.baseURL
    guard Self.sameOrigin(url, base) else { return false }
    let path = url.path.isEmpty ? "/" : url.path
    return p.matchesPath(path)
  }

  static func sameOrigin(_ a: URL, _ b: URL) -> Bool {
    func port(_ u: URL) -> Int {
      if let p = u.port { return p }
      switch u.scheme?.lowercased() {
      case "https": return 443
      case "http": return 80
      default: return -1
      }
    }
    guard let ha = a.host?.lowercased(), let hb = b.host?.lowercased() else { return false }
    return a.scheme?.lowercased() == b.scheme?.lowercased() && ha == hb && port(a) == port(b)
  }

  /// Keeps `request` (as built, before credentials), which the device could not send.
  /// `rollbackId` is the action's compiled rollback id; its pending entity frame moves to one
  /// unique to this entry, so a second dispatch of the same action starts a frame of its own.
  /// Returns false (the caller fails the action as in §6) when the queue is full or could not be
  /// written.
  @MainActor
  func enqueue(
    request: URLRequest, trust: RouteTrust, endpointAuth: Int32, rollbackId: String?,
    stateStore: StateStore
  ) -> Bool {
    guard let url = request.url?.absoluteString else { return false }
    let id = UUID().uuidString.lowercased()
    var entryRollbackId: String? = nil
    if let rId = rollbackId, !rId.isEmpty {
      let renamed = "\(rId)#\(id)"
      if stateStore.renameEntityMutation(from: rId, to: renamed) { entryRollbackId = renamed }
    }
    var headers = request.allHTTPHeaderFields ?? [:]
    headers.removeValue(forKey: "Authorization")
    let entry = OfflineQueuedAction(
      id: id, url: url, method: request.httpMethod ?? "POST", headers: headers,
      body: request.httpBody, endpointAuth: endpointAuth, trusted: trust.isTrusted,
      route: trust.currentRoute, rollbackId: entryRollbackId,
      createdAt: Date().timeIntervalSince1970 * 1000, attempts: 0,
      account: locked { currentAccount })
    let count = locked { () -> Int in
      var list = readEntriesLocked()
      guard list.count < Self.maxEntries else { return -1 }
      list.append(entry)
      return writeEntriesLocked(list) ? list.count : -1
    }
    guard count >= 0 else {
      if let renamed = entryRollbackId, let rId = rollbackId {
        _ = stateStore.renameEntityMutation(from: renamed, to: rId)
      }
      return false
    }
    publishPending(stateStore, count)
    RuntimeEnv.shared.logger.info(
      "[Offline] Queued a \(entry.method, privacy: .public) action")
    return true
  }

  private enum ReplayOutcome {
    case sent
    case retry(attempts: Int)
    case rejected
  }

  private static func isRetryableStatus(_ status: Int) -> Bool {
    status == 401 || status == 408 || status == 425 || status == 429 || status >= 500
  }

  /// Sends the queued actions in order while the device is online. Stops at the first one that
  /// cannot be sent yet (no response, or a reply asking to retry), so later actions never
  /// overtake it. One drain runs at a time; a call during one runs another after it.
  public func flush() async {
    guard isOnline else { return }
    let start = locked { () -> StateStore? in
      guard let store = stateStore else { return nil }
      if draining {
        drainAgain = true
        return nil
      }
      draining = true
      return store
    }
    guard let store = start else { return }
    repeat {
      let startGeneration = locked { () -> Int in
        drainAgain = false
        return generation
      }
      for entry in readEntries() {
        let stale = locked { stateStore !== store || generation != startGeneration }
        if stale { break }
        let outcome = await replay(entry, store: store)
        if case .retry(let attempts) = outcome {
          updateEntries { list in
            list.map { e in
              var copy = e
              if e.id == entry.id { copy.attempts = attempts }
              return copy
            }
          }
          break
        }
        updateEntries { $0.filter { $0.id != entry.id } }
      }
    } while locked({ drainAgain }) && isOnline
    let left = readEntries().count
    locked { draining = false }
    await MainActor.run { publishPending(store, left) }
  }

  private func replay(_ entry: OfflineQueuedAction, store: StateStore) async -> ReplayOutcome {
    guard let url = URL(string: entry.url) else { return .rejected }
    var request = URLRequest(url: url)
    request.httpMethod = entry.method
    for (k, v) in entry.headers { request.setValue(v, forHTTPHeaderField: k) }
    request.setValue(entry.id, forHTTPHeaderField: "Idempotency-Key")
    request.httpBody = entry.body
    let trust = RouteTrust(isTrusted: entry.trusted, currentRoute: entry.route)
    let data: Data
    let status: Int
    let contentType: String?
    do {
      let (d, response) = try await Auth.shared.data(
        for: request, kind: .serverAction, trust: trust, endpointAuth: entry.endpointAuth
      ) { try await serverActionSession(trust: trust).data(for: $0) }
      guard let http = response as? HTTPURLResponse else { return .retry(attempts: entry.attempts) }
      data = d
      status = http.statusCode
      contentType = http.value(forHTTPHeaderField: "Content-Type")
    } catch {
      return .retry(attempts: entry.attempts)
    }
    if (200..<300).contains(status) {
      let route = locked { currentRoute }
      await MainActor.run {
        store.beginBatch()
        defer { store.commitBatch() }
        if let rId = entry.rollbackId { _ = store.commitEntityMutation(rollbackId: rId) }
        let onRoute =
          route.flatMap { $0() }.map { Self.normalizeRoute($0) == Self.normalizeRoute(entry.route) }
          ?? true
        if !data.isEmpty, onRoute {
          // Still on the dispatching route: its state envelope applies, under its trust.
          _ = try? store.applyServerActionResponse(
            contentType: contentType, body: data, targetKey: nil, targetBinding: nil,
            isTrusted: entry.trusted)
        }
      }
      return .sent
    }
    if Self.isRetryableStatus(status), entry.attempts + 1 < Self.maxReplayAttempts {
      return .retry(attempts: entry.attempts + 1)
    }
    // A final answer (409, 412, 422, ...): the edit never happened.
    let path = url.path
    let handler = onRejected
    await MainActor.run {
      store.beginBatch()
      if let rId = entry.rollbackId { _ = store.rollbackEntityMutation(rollbackId: rId) }
      let json =
        (try? JSONSerialization.data(
          withJSONObject: ["url": path, "status": status], options: [.withoutEscapingSlashes]))
        .flatMap { String(data: $0, encoding: .utf8) } ?? "{}"
      store.setState(key: Self.rejectedKey, value: json)
      store.commitBatch()
      handler?(path, status)
    }
    return .rejected
  }

  static func normalizeRoute(_ route: String) -> String {
    var r = route
    if let i = r.firstIndex(where: { $0 == "#" || $0 == "?" }) { r = String(r[..<i]) }
    while r.count > 1, r.hasSuffix("/") { r.removeLast() }
    return r.isEmpty ? "/" : r
  }

  /// Follows the signed-in account (`Auth.syncToStateStore`, §22): once a resolved
  /// `status` (`"signed_in"` / `"signed_out"`) names another account than an entry was queued
  /// under, that entry is discarded and its edit rolled back, since a queued request must never
  /// be sent under another account. An `"unknown"` status is a hold and changes nothing.
  public func onAuthSnapshot(status: String, accountId: String?) {
    guard status == "signed_in" || status == "signed_out" else { return }
    let account = status == "signed_in" ? (accountId ?? "") : ""
    locked {
      currentAccount = account
      accountResolved = true
    }
    dropEntries { $0.account != account }
  }

  /// Discards every queued action and rolls back their edits (a host's sign-out or data reset).
  public func clear() {
    dropEntries { _ in true }
  }

  private func dropEntries(_ predicate: (OfflineQueuedAction) -> Bool) {
    let (dropped, left, store) = locked {
      () -> ([OfflineQueuedAction], Int, StateStore?) in
      let list = readEntriesLocked()
      let gone = list.filter(predicate)
      guard !gone.isEmpty else { return ([], list.count, stateStore) }
      generation += 1
      let kept = list.filter { !predicate($0) }
      _ = writeEntriesLocked(kept)
      return (gone, kept.count, stateStore)
    }
    guard !dropped.isEmpty, let store else { return }
    store.beginBatch()
    for e in dropped {
      if let rId = e.rollbackId { _ = store.rollbackEntityMutation(rollbackId: rId) }
    }
    store.setState(key: Self.pendingKey, value: String(left))
    store.commitBatch()
  }

  /// How many actions wait in the queue.
  public var pendingCount: Int { readEntries().count }

  private func publishPending(_ store: StateStore, _ count: Int) {
    store.setState(key: Self.pendingKey, value: String(count))
  }

  func readEntries() -> [OfflineQueuedAction] { locked { readEntriesLocked() } }

  private func updateEntries(_ transform: ([OfflineQueuedAction]) -> [OfflineQueuedAction]) {
    locked { _ = writeEntriesLocked(transform(readEntriesLocked())) }
  }

  private func fileURL() -> URL? {
    storageDirectory?.appendingPathComponent(Self.fileName)
  }

  private func readEntriesLocked() -> [OfflineQueuedAction] {
    guard let file = fileURL(), let data = try? Data(contentsOf: file) else { return [] }
    guard let list = try? JSONDecoder().decode([OfflineQueuedAction].self, from: data) else {
      RuntimeEnv.shared.logger.error("[Offline] Unreadable queue discarded")
      return []
    }
    return list
  }

  private func writeEntriesLocked(_ list: [OfflineQueuedAction]) -> Bool {
    guard let file = fileURL() else { return false }
    if list.isEmpty {
      try? FileManager.default.removeItem(at: file)
      return true
    }
    do {
      let data = try JSONEncoder().encode(list)
      try data.write(to: file, options: [.atomic])
      return true
    } catch {
      RuntimeEnv.shared.logger.error(
        "[Offline] Could not write the queue: \(String(describing: error), privacy: .public)")
      return false
    }
  }

  /// Forgets the binding and the stored queue (tests).
  func resetForTest() {
    locked {
      if let file = fileURL() { try? FileManager.default.removeItem(at: file) }
      _policy = .closed
      storageDirectory = nil
      stateStore = nil
      currentRoute = nil
      currentAccount = ""
      accountResolved = false
      draining = false
      drainAgain = false
      _onRejected = nil
      _isOnlineOverride = nil
    }
  }
}
