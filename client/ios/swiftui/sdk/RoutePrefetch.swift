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

// Route prefetch LRU cache (`PrefetchManager`) and viewport impression tracking modifiers.

import Combine
import CryptoKit
import Foundation
import MapKit
import SwiftUI
import WebKit
import aether_client_core_shared
import os

#if canImport(UIKit)
  import UIKit
#endif

/// Warms navigation targets ahead of a tap and keeps the fetched layout bytes in a small LRU.
///
/// Entries are the raw response bytes (a serialised `LayoutResponse`), bounded by entry count and
/// total size with the least recently used route evicted first. A route whose bytes are cached and
/// fresh, or whose fetch is still in flight, is not requested again, so the press gesture that
/// calls `prefetch(route:)` on every touch-down costs at most one request per route per `maxAge`.
/// Hosts take the bytes with `consume(route:)` when they navigate, or peek with `prefetched(route:)`.
///
/// Entries are keyed by the route resolved against the base URL when it was requested, not by the
/// route as written: in a developer host's origin session the base URL follows the session, so
/// `/` names the session's server there and the host's elsewhere, and neither may be handed the
/// other's layout. A host drops a closed session's entries with `evict(origin:)`.
public final class PrefetchManager: @unchecked Sendable {
  public static let shared = PrefetchManager()

  /// Upper bound on cached routes.
  public static let maxEntries = 32
  /// Upper bound on the summed size of cached bytes. A single response above this is not cached.
  public static let maxTotalBytes = 8 * 1024 * 1024
  /// Age after which cached bytes count as absent: `prefetched(route:)` returns nil for them and
  /// the next `prefetch(route:)` fetches again.
  public static var maxAge: TimeInterval {
    get { maxAgeLock.withLock { _maxAge } }
    set { maxAgeLock.withLock { _maxAge = newValue } }
  }
  private static let maxAgeLock = NSLock()
  /// Guarded by `maxAgeLock`.
  nonisolated(unsafe) private static var _maxAge: TimeInterval = 300
  /// How many distinct requested routes `prefetchedRoutes` remembers.
  private static let maxRequestedRoutes = 64

  private struct Entry {
    /// The route as requested, for `cachedRoutes`.
    let route: String
    let data: Data
    let storedAt: TimeInterval
  }

  /// How `prefetch(route:)` performs its GET: through the session server actions use, so a test
  /// override of `urlSessionForServerActions` (and the LFH headers) applies to prefetches too.
  /// The user's credentials go along where the attachment rule allows them (STATE_SEMANTICS.md
  /// §22), with one refresh and retry on a 401.
  static let defaultFetch: @Sendable (URLRequest) async throws -> (Data, URLResponse) = {
    request in
    try await Auth.shared.data(for: request, kind: .route, trust: .hostOwned) {
      try await urlSessionForServerActions.data(for: $0)
    }
  }

  /// In-flight fetches and cached entries, both keyed by resolved URL (`cacheResolvedURL`).
  private var activeTasks = [String: Task<Void, Never>]()
  private var entries: [String: Entry] = [:]
  /// Keys of `entries`, least recently used first.
  private var lruOrder: [String] = []
  private var totalBytes = 0
  /// Routes a prefetch was asked for, oldest first. Kept separately from `entries` so a caller can
  /// tell that a target was warmed without depending on whether the fetch has finished or failed.
  private var requestedRoutes: [String] = []
  private var _fetch = PrefetchManager.defaultFetch
  private let lock = NSLock()

  /// The fetch behind `prefetch(route:)`. Internal so a test can hold a fetch in flight and count
  /// how many the manager starts, which is what the de-duplication guarantee is about.
  var fetch: @Sendable (URLRequest) async throws -> (Data, URLResponse) {
    get {
      lock.lock()
      defer { lock.unlock() }
      return _fetch
    }
    set {
      lock.lock()
      defer { lock.unlock() }
      _fetch = newValue
    }
  }

  /// Routes a prefetch has been requested for (bounded to the most recent `maxRequestedRoutes`).
  public var prefetchedRoutes: Set<String> {
    lock.lock()
    defer { lock.unlock() }
    return Set(requestedRoutes)
  }

  /// Routes whose bytes are cached, still fresh, and on the server they resolve to now: what
  /// `prefetched(route:)` would return.
  public var cachedRoutes: Set<String> {
    lock.lock()
    defer { lock.unlock() }
    let now = Date().timeIntervalSince1970
    return Set(
      entries.filter { key, entry in
        now - entry.storedAt <= Self.maxAge && Self.resolvedRouteKey(entry.route) == key
      }.map { $0.value.route })
  }

  /// Resolves `route` against `RuntimeEnv.shared` (including `basePath`) as a cache key.
  private static func resolvedRouteKey(_ route: String) -> String? {
    RuntimeEnv.shared.resolveRoute(route)?.absoluteString
  }

  /// The cache key for `route`: trimmed and resolved against the current base URL, or nil.
  private static func key(for route: String) -> (route: String, key: String)? {
    let clean = route.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !clean.isEmpty, let key = resolvedRouteKey(clean) else { return nil }
    return (clean, key)
  }

  public func prefetch(route: String) {
    let clean = route.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !clean.isEmpty else { return }
    // Resolved now, so the request and its cache key name the server showing at the tap.
    let key = Self.resolvedRouteKey(clean)
    lock.lock()
    noteRequestedLocked(clean)
    guard let key, let url = URL(string: key) else {
      lock.unlock()
      return
    }
    if activeTasks[key] != nil || freshEntryLocked(key) != nil {
      lock.unlock()
      return
    }
    let fetch = _fetch
    // The scope of the session showing now, if any: a response that lands after the session
    // closed must not add its styles to the host's.
    let scope = NativeAssetSessions.activeScope
    // Utility rather than background QoS: the fetch is racing the tap that follows the
    // touch-down, and background work can be deferred for seconds on a busy device, by which
    // time the navigation has already paid full price for the layout.
    let task = Task.detached(priority: .utility) { [weak self] in
      defer {
        self?.finishTask(for: key)
      }
      var req = URLRequest(url: url)
      req.httpMethod = "GET"
      LfhCache.shared.applyHeaders(to: &req)
      guard let (data, response) = try? await fetch(req),
        let httpResponse = response as? HTTPURLResponse,
        (200...299).contains(httpResponse.statusCode),
        !data.isEmpty,
        !Task.isCancelled
      else { return }
      // A static layout names styles/tokens it does not carry; land them before it can mount.
      await NativeAssetFetcher.fetchMissing(for: data, scope: scope, load: fetch)
      guard !Task.isCancelled else { return }
      self?.store(key: key, route: clean, data: data)
    }
    activeTasks[key] = task
    lock.unlock()
  }

  /// The cached bytes for `route`, if fresh; counts as a use for LRU purposes.
  public func prefetched(route: String) -> Data? {
    guard let (_, key) = Self.key(for: route) else { return nil }
    lock.lock()
    defer { lock.unlock() }
    guard let entry = freshEntryLocked(key) else { return nil }
    touchLocked(key)
    return entry.data
  }

  /// Removes and returns the cached bytes for `route`, if fresh.
  public func consume(route: String) -> Data? {
    guard let (_, key) = Self.key(for: route) else { return nil }
    lock.lock()
    defer { lock.unlock() }
    let entry = freshEntryLocked(key)
    removeEntryLocked(key)
    return entry?.data
  }

  /// Caches `data` for `route`, evicting least recently used routes until the bounds hold. Bytes
  /// that alone exceed `maxTotalBytes` are dropped. Internal so tests can fill the cache directly.
  func store(route: String, data: Data) {
    guard let (clean, key) = Self.key(for: route) else { return }
    store(key: key, route: clean, data: data)
  }

  private func store(key: String, route: String, data: Data) {
    guard !data.isEmpty, data.count <= Self.maxTotalBytes else { return }
    lock.lock()
    defer { lock.unlock() }
    removeEntryLocked(key)
    entries[key] = Entry(route: route, data: data, storedAt: Date().timeIntervalSince1970)
    lruOrder.append(key)
    totalBytes += data.count
    while entries.count > Self.maxEntries || totalBytes > Self.maxTotalBytes,
      let oldest = lruOrder.first
    {
      removeEntryLocked(oldest)
    }
  }

  /// Must be called with `lock` held. Nil for an absent or expired entry (expired entries are
  /// dropped on the way).
  private func freshEntryLocked(_ route: String) -> Entry? {
    guard let entry = entries[route] else { return nil }
    if Date().timeIntervalSince1970 - entry.storedAt > Self.maxAge {
      removeEntryLocked(route)
      return nil
    }
    return entry
  }

  /// Must be called with `lock` held.
  private func touchLocked(_ route: String) {
    if let index = lruOrder.firstIndex(of: route) {
      lruOrder.remove(at: index)
      lruOrder.append(route)
    }
  }

  /// Must be called with `lock` held.
  private func removeEntryLocked(_ route: String) {
    guard let entry = entries.removeValue(forKey: route) else { return }
    totalBytes -= entry.data.count
    if let index = lruOrder.firstIndex(of: route) {
      lruOrder.remove(at: index)
    }
  }

  /// Must be called with `lock` held.
  private func noteRequestedLocked(_ route: String) {
    if let index = requestedRoutes.firstIndex(of: route) {
      requestedRoutes.remove(at: index)
    }
    requestedRoutes.append(route)
    if requestedRoutes.count > Self.maxRequestedRoutes {
      requestedRoutes.removeFirst(requestedRoutes.count - Self.maxRequestedRoutes)
    }
  }

  private func finishTask(for route: String) {
    lock.lock()
    activeTasks.removeValue(forKey: route)
    lock.unlock()
  }

  /// Cancels an in-flight fetch for `route`; bytes already cached stay cached.
  public func cancelPrefetch(route: String) {
    guard let (_, key) = Self.key(for: route) else { return }
    lock.lock()
    if let task = activeTasks.removeValue(forKey: key) {
      task.cancel()
    }
    lock.unlock()
  }

  /// Drops every entry and in-flight fetch for `origin` (`scheme://host:port`). A developer host
  /// calls this when it closes that origin's session, so nothing the session warmed outlives it.
  public func evict(origin: String) {
    lock.lock()
    defer { lock.unlock() }
    for (key, task) in activeTasks where isOnOrigin(key, origin) {
      task.cancel()
      activeTasks.removeValue(forKey: key)
    }
    for key in entries.keys where isOnOrigin(key, origin) {
      removeEntryLocked(key)
    }
  }

  public func clear() {
    lock.lock()
    for (_, task) in activeTasks {
      task.cancel()
    }
    activeTasks.removeAll()
    entries.removeAll()
    lruOrder.removeAll()
    totalBytes = 0
    requestedRoutes.removeAll()
    lock.unlock()
  }
}

/// Impression logging for nodes that carry a tracking VE or logging properties.
struct ImpressionTrackingModifier: ViewModifier {
  let node: UpbNode
  let vp: Int64
  let nodeId: String
  let isEnabled: Bool

  @ViewBuilder
  func body(content: Content) -> some View {
    if isEnabled {
      content.modifier(TrackImpressionViewModifier(node: node, vp: vp, nodeId: nodeId))
    } else {
      content
    }
  }
}

/// SwiftUI Modifier to detect viewport appearances and fire impression reports cleanly.
struct TrackImpressionViewModifier: ViewModifier {
  let node: UpbNode
  let vp: Int64
  let nodeId: String
  @State private var hasLoggedImpression = false

  func body(content: Content) -> some View {
    content
      .onAppear {
        guard !hasLoggedImpression else { return }
        Telemetry.shared.logImpression(
          elementId: nodeId,
          metadata: node.telemetryMetadata(vp: vp),
          payload: node.loggingPayload(vp: vp)
        )
        hasLoggedImpression = true
      }
  }
}
