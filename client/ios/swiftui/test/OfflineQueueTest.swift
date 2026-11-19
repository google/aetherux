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
import XCTest
import aether_client_core_shared

@testable import aether_client_ios_sdk

/// The iOS offline action queue (STATE_SEMANTICS.md §6a).
extension AetherHostTests {

  /// Requests the fake server saw: method, path, `Idempotency-Key`, body.
  private final class OfflineServer: @unchecked Sendable {
    private let lock = NSLock()
    private var statuses: [Int]
    private var _offline = true
    private var _seen: [(String, String, String?, Data)] = []
    let body: Data

    init(statuses: [Int], body: String = "{}") {
      self.statuses = statuses
      self.body = Data(body.utf8)
    }

    var offline: Bool {
      get {
        lock.lock()
        defer { lock.unlock() }
        return _offline
      }
      set {
        lock.lock()
        _offline = newValue
        lock.unlock()
      }
    }

    var seen: [(String, String, String?, Data)] {
      lock.lock()
      defer { lock.unlock() }
      return _seen
    }

    func handle(_ request: URLRequest) throws -> (HTTPURLResponse, Data) {
      // `MockURLProtocol.requestHandler` is process-wide: a route prefetch a previous test left in
      // flight (`GET /<route>.pb`) can land here. Only the app's actions count as seen.
      guard request.url?.path.hasPrefix("/api/") == true else { throw URLError(.cancelled) }
      lock.lock()
      defer { lock.unlock() }
      if _offline { throw URLError(.notConnectedToInternet) }
      let status = statuses.count > 1 ? statuses.removeFirst() : statuses[0]
      let sent = request.httpBody ?? request.httpBodyStream.map { Data(reading: $0) } ?? Data()
      _seen.append(
        (
          request.httpMethod ?? "", request.url?.path ?? "",
          request.value(forHTTPHeaderField: "Idempotency-Key"), sent
        ))
      let response = HTTPURLResponse(
        url: request.url!, statusCode: status, httpVersion: nil,
        headerFields: ["Content-Type": "application/json"])!
      return (response, body)
    }
  }

  private func offlineQueueFixture(
    _ patterns: [String], server: OfflineServer, store: StateStore
  ) async -> (URL, URL) {
    let originalBase = RuntimeEnv.shared.baseURL
    let dir = FileManager.default.temporaryDirectory.appendingPathComponent(
      "aether_offline_\(UUID().uuidString)", isDirectory: true)
    try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    OfflineQueue.shared.resetForTest()
    OfflineQueue.shared.isOnlineOverrideForTest = { true }
    RuntimeEnv.shared.baseURL = URL(string: "https://app.example.test")!
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [MockURLProtocol.self]
    urlSessionForServerActions = URLSession(configuration: config)
    MockURLProtocol.requestHandler = { try server.handle($0) }
    await MainActor.run {
      OfflineQueue.shared.configure(
        policy: OfflinePolicy(queue: patterns), stateStore: store, storageDirectory: dir)
    }
    return (dir, originalBase)
  }

  private func tearDownOfflineQueue(_ fixture: (URL, URL)) {
    let (dir, originalBase) = fixture
    RuntimeEnv.shared.baseURL = originalBase
    OfflineQueue.shared.resetForTest()
    urlSessionForServerActions = URLSession.shared
    MockURLProtocol.requestHandler = nil
    try? FileManager.default.removeItem(at: dir)
  }

  private func save(_ store: StateStore, path: String = "/api/todos") async {
    _ = await executeServerAction(
      urlStr: "https://app.example.test\(path)", params: ["title": "Milk"], targetKey: nil,
      errorStateKey: "save_error", stateStore: store, snapshot: ["status": "idle"],
      rollbackOnError: true, trust: RouteTrust(isTrusted: true, currentRoute: "/todos"))
  }

  func testOfflinePolicyMatchesExactPathsAndPrefixes() {
    let policy = OfflinePolicy(queue: ["/api/todos", "/api/notes/*"])
    XCTAssertTrue(policy.matchesPath("/api/todos"))
    XCTAssertFalse(policy.matchesPath("/api/todos/1"))
    XCTAssertTrue(policy.matchesPath("/api/notes/1"))
    XCTAssertFalse(policy.matchesPath("/api/notes"))
    XCTAssertEqual(OfflinePolicy.fromBundle(bundleBytes: Data()), .closed)
  }

  /// No response: kept with its optimistic value and no error; replayed later with a stable
  /// `Idempotency-Key`, and the reply's state applies.
  func testOfflineActionIsQueuedAndReplayedWithAnIdempotencyKey() async {
    let store = StateStore()
    store.setState(key: "status", value: "pending")
    let server = OfflineServer(statuses: [200], body: #"{"saved":"yes"}"#)
    let dir = await offlineQueueFixture(["/api/todos"], server: server, store: store)
    defer { tearDownOfflineQueue(dir) }

    await save(store)
    XCTAssertEqual(OfflineQueue.shared.pendingCount, 1)
    XCTAssertEqual(store.getState(key: "status"), "pending")
    XCTAssertNil(store.getState(key: "save_error"))
    XCTAssertEqual(store.getState(key: "sys.offline.pending"), "1")
    let entry = OfflineQueue.shared.readEntries()[0]
    XCTAssertEqual(entry.method, "POST")
    XCTAssertEqual(entry.route, "/todos")
    XCTAssertTrue(entry.trusted)

    server.offline = false
    await OfflineQueue.shared.flush()
    XCTAssertEqual(OfflineQueue.shared.pendingCount, 0)
    XCTAssertEqual(store.getState(key: "sys.offline.pending"), "0")
    XCTAssertEqual(store.getState(key: "saved"), "yes")
    XCTAssertEqual(
      server.seen.count, 1,
      "requests: \(server.seen.map { "\($0.0) \($0.1) key=\($0.2 ?? "-")" }), entry \(entry.id)")
    XCTAssertEqual(server.seen[0].0, "POST")
    XCTAssertEqual(server.seen[0].1, "/api/todos")
    XCTAssertEqual(server.seen[0].2, entry.id)
    XCTAssertTrue(String(decoding: server.seen[0].3, as: UTF8.self).contains("Milk"))
  }

  /// 503 keeps the oldest action and stops; 409 rejects it.
  func testOfflineReplayRetriesInOrderAndRejectsOnAFinalAnswer() async {
    let store = StateStore()
    let server = OfflineServer(statuses: [503, 409, 200])
    let dir = await offlineQueueFixture(["/api/*"], server: server, store: store)
    defer { tearDownOfflineQueue(dir) }
    await save(store)
    await save(store, path: "/api/notes")
    XCTAssertEqual(OfflineQueue.shared.pendingCount, 2)

    server.offline = false
    await OfflineQueue.shared.flush()
    XCTAssertEqual(server.seen.count, 1, "a later action never overtakes the first")
    XCTAssertEqual(OfflineQueue.shared.readEntries()[0].attempts, 1)

    await OfflineQueue.shared.flush()
    XCTAssertEqual(OfflineQueue.shared.pendingCount, 0)
    let rejected = store.getState(key: "sys.offline.rejected") ?? ""
    XCTAssertTrue(rejected.contains("409"), rejected)
    XCTAssertTrue(rejected.contains("/api/todos"), rejected)
    XCTAssertEqual(server.seen.map { $0.1 }, ["/api/todos", "/api/todos", "/api/notes"])
  }

  func testUnlistedOfflineActionFailsAsUsual() async {
    let store = StateStore()
    let server = OfflineServer(statuses: [200])
    let dir = await offlineQueueFixture(["/api/todos"], server: server, store: store)
    defer { tearDownOfflineQueue(dir) }
    await save(store, path: "/api/other")
    XCTAssertEqual(OfflineQueue.shared.pendingCount, 0)
    XCTAssertEqual(store.getState(key: "save_error"), "Network error: offline")
    XCTAssertEqual(store.getState(key: "status"), "idle")
  }

  func testAnotherAccountDiscardsTheOfflineQueue() async {
    let store = StateStore()
    let server = OfflineServer(statuses: [200])
    let dir = await offlineQueueFixture(["/api/todos"], server: server, store: store)
    defer { tearDownOfflineQueue(dir) }
    OfflineQueue.shared.onAuthSnapshot(status: "signed_in", accountId: "alice")
    await save(store)
    XCTAssertEqual(OfflineQueue.shared.readEntries().first?.account, "alice")
    OfflineQueue.shared.onAuthSnapshot(status: "signed_in", accountId: "alice")
    OfflineQueue.shared.onAuthSnapshot(status: "unknown", accountId: nil)
    XCTAssertEqual(OfflineQueue.shared.pendingCount, 1)
    OfflineQueue.shared.onAuthSnapshot(status: "signed_in", accountId: "bob")
    XCTAssertEqual(OfflineQueue.shared.pendingCount, 0)
    XCTAssertEqual(store.getState(key: "sys.offline.pending"), "0")
  }

  func testForeignOriginGrpcAndGetActionsAreNeverQueued() async {
    let store = StateStore()
    let dir = await offlineQueueFixture(
      ["/api/todos"], server: OfflineServer(statuses: [200]), store: store)
    defer { tearDownOfflineQueue(dir) }
    let q = OfflineQueue.shared
    let own = URL(string: "https://app.example.test/api/todos")!
    XCTAssertTrue(q.isQueueable(url: own, method: "POST", isGrpc: false, trust: .hostOwned))
    XCTAssertFalse(
      q.isQueueable(
        url: URL(string: "https://evil.example/api/todos")!, method: "POST", isGrpc: false,
        trust: .hostOwned))
    XCTAssertFalse(q.isQueueable(url: own, method: "GET", isGrpc: false, trust: .hostOwned))
    XCTAssertFalse(q.isQueueable(url: own, method: "POST", isGrpc: true, trust: .hostOwned))
    XCTAssertFalse(
      q.isQueueable(
        url: own, method: "POST", isGrpc: false,
        trust: RouteTrust(isTrusted: true, sessionOrigin: "https://other.example")))
  }
}
