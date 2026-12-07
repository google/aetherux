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

import AetherProtocol
import Foundation
import SQLite3
import XCTest
import aether_client_core_shared

@testable import AetherUXSdk

/// `StorageProvider` corruption recovery, `RuntimeObserver` endpoint/crash-breadcrumb behaviour
/// and the bounded `ResourceCacheManager` (audit round 2, P2 hygiene).
final class LifecycleHygieneTests: XCTestCase {
  private var databasePath: String!
  private var originalBaseURL: URL!
  private var originalDevMode = true
  private var originalSession: URLSession!
  private var originalBreadcrumbURL: URL!

  override func setUp() {
    super.setUp()
    databasePath =
      FileManager.default.temporaryDirectory
      .appendingPathComponent("aether_storage_\(UUID().uuidString).sqlite").path
    originalBaseURL = RuntimeEnv.shared.baseURL
    originalDevMode = RuntimeEnv.shared.isDevMode
    originalSession = RuntimeObserver.shared.session
    originalBreadcrumbURL = RuntimeObserver.shared.crashBreadcrumbURL
  }

  override func tearDown() {
    MockURLProtocol.requestHandler = nil
    for suffix in ["", "-wal", "-shm", "-journal"] {
      try? FileManager.default.removeItem(atPath: databasePath + suffix)
    }
    RuntimeEnv.shared.baseURL = originalBaseURL
    RuntimeEnv.shared.isDevMode = originalDevMode
    RuntimeObserver.shared.session = originalSession
    RuntimeObserver.shared.crashBreadcrumbURL = originalBreadcrumbURL
    RuntimeObserver.shared.endpointOverrideForTesting = nil
    super.tearDown()
  }

  /// Polls `condition` on the main run loop. The observer posts from a `.utility` queue, and CI
  /// runs this suite next to its flat-canvas twin and the macOS suite on a 3-core runner, where
  /// utility work can wait seconds for a thread; the ceiling allows for that, and a passing run
  /// returns as soon as the condition holds.
  @discardableResult
  private func waitUntil(
    timeout: TimeInterval = 15, _ what: String, file: StaticString = #filePath,
    line: UInt = #line, _ condition: () -> Bool
  ) -> Bool {
    let deadline = Date().addingTimeInterval(timeout)
    while Date() < deadline {
      if condition() { return true }
      RunLoop.current.run(until: Date().addingTimeInterval(0.01))
    }
    if condition() { return true }
    XCTFail("timed out waiting for \(what)", file: file, line: line)
    return false
  }

  // MARK: - StorageProvider

  private func makeProvider(file: StaticString = #filePath, line: UInt = #line) throws
    -> StorageProvider
  {
    return try XCTUnwrap(StorageProvider(databasePath: databasePath), file: file, line: line)
  }

  func testStorageRoundTripsValuesAndDistinguishesEmptyFromMissing() throws {
    let provider = try makeProvider()
    XCTAssertNil(try provider.getItem(namespace: "ns", key: "missing"))

    try provider.setItem(namespace: "ns", key: "k", value: Data("hello".utf8), ttlSecs: 0)
    XCTAssertEqual(try provider.getItem(namespace: "ns", key: "k"), Data("hello".utf8))

    // An empty value is a value: it must read back as empty `Data`, not as `nil`.
    try provider.setItem(namespace: "ns", key: "empty", value: Data(), ttlSecs: 0)
    let empty = try provider.getItem(namespace: "ns", key: "empty")
    XCTAssertNotNil(empty)
    XCTAssertEqual(empty, Data())

    // Replacing a value replaces it.
    try provider.setItem(namespace: "ns", key: "k", value: Data("again".utf8), ttlSecs: 0)
    XCTAssertEqual(try provider.getItem(namespace: "ns", key: "k"), Data("again".utf8))
    XCTAssertEqual(provider.recoveryCount, 0)
  }

  func testStorageRemoveAndClearNamespaceAreScoped() throws {
    let provider = try makeProvider()
    try provider.setItem(namespace: "a", key: "k1", value: Data("1".utf8), ttlSecs: 0)
    try provider.setItem(namespace: "a", key: "k2", value: Data("2".utf8), ttlSecs: 0)
    try provider.setItem(namespace: "b", key: "k1", value: Data("3".utf8), ttlSecs: 0)

    try provider.removeItem(namespace: "a", key: "k1")
    XCTAssertNil(try provider.getItem(namespace: "a", key: "k1"))
    XCTAssertEqual(try provider.getItem(namespace: "a", key: "k2"), Data("2".utf8))
    XCTAssertEqual(try provider.getItem(namespace: "b", key: "k1"), Data("3".utf8))

    try provider.clearNamespace(namespace: "a")
    XCTAssertNil(try provider.getItem(namespace: "a", key: "k2"))
    XCTAssertEqual(try provider.getItem(namespace: "b", key: "k1"), Data("3".utf8))

    // Removing what is not there is not an error.
    try provider.removeItem(namespace: "a", key: "k1")
    try provider.clearNamespace(namespace: "never")
  }

  func testStorageValuesExpireAfterTtl() throws {
    let provider = try makeProvider()
    // TTL is stored with one-second granularity, so a 2s TTL is visible for at least one second.
    try provider.setItem(namespace: "ns", key: "ttl", value: Data("x".utf8), ttlSecs: 2)
    XCTAssertEqual(try provider.getItem(namespace: "ns", key: "ttl"), Data("x".utf8))
    Thread.sleep(forTimeInterval: 2.1)
    XCTAssertNil(
      try provider.getItem(namespace: "ns", key: "ttl"), "expired values read as missing")
  }

  func testStorageRecreatesAFileThatIsNotADatabase() throws {
    var garbage = Data(count: 4096)
    for i in 0..<garbage.count { garbage[i] = UInt8(truncatingIfNeeded: i &* 31 &+ 7) }
    try garbage.write(to: URL(fileURLWithPath: databasePath))

    // Previously this returned a provider whose every call failed with SQLITE_NOTADB forever.
    let provider = try makeProvider()
    XCTAssertEqual(provider.recoveryCount, 1)
    try provider.setItem(namespace: "ns", key: "k", value: Data("ok".utf8), ttlSecs: 0)
    XCTAssertEqual(try provider.getItem(namespace: "ns", key: "k"), Data("ok".utf8))

    // The recreated file is a real database: a second provider on the same path opens cleanly
    // and sees the data.
    let second = try makeProvider()
    XCTAssertEqual(second.recoveryCount, 0)
    XCTAssertEqual(try second.getItem(namespace: "ns", key: "k"), Data("ok".utf8))
  }

  func testStorageRecoversFromCorruptionReportedMidSession() throws {
    let provider = try makeProvider()
    try provider.setItem(namespace: "ns", key: "before", value: Data("1".utf8), ttlSecs: 0)

    // SQLite reports corruption from a prepare/step; the failing call throws...
    provider.injectedFailureCodeForTesting = SQLITE_CORRUPT
    XCTAssertThrowsError(try provider.getItem(namespace: "ns", key: "before")) { error in
      XCTAssertEqual((error as NSError).domain, "StorageProvider")
      XCTAssertEqual((error as NSError).code, Int(SQLITE_CORRUPT))
    }
    // ...and the database has been discarded and recreated so the next call works.
    XCTAssertEqual(provider.recoveryCount, 1)
    XCTAssertNil(try provider.getItem(namespace: "ns", key: "before"), "the damaged file is gone")
    try provider.setItem(namespace: "ns", key: "after", value: Data("2".utf8), ttlSecs: 0)
    XCTAssertEqual(try provider.getItem(namespace: "ns", key: "after"), Data("2".utf8))

    // An ordinary failure does not throw the database away.
    provider.injectedFailureCodeForTesting = SQLITE_BUSY
    XCTAssertThrowsError(try provider.removeItem(namespace: "ns", key: "after"))
    XCTAssertEqual(provider.recoveryCount, 1)
    XCTAssertEqual(try provider.getItem(namespace: "ns", key: "after"), Data("2".utf8))
  }

  // MARK: - RuntimeObserver

  /// One `POST /_aether/api/dev/logs` as the observer sent it: the endpoint, the `Content-Type`
  /// and the decoded `ClientLogBatch`. `fields` flattens the first entry (`stack` only when the
  /// entry carries one) so assertions read the same way for every level.
  private struct CapturedPost {
    let url: URL
    let contentType: String?
    let batch: Aetherux_Protocol_ClientLogBatch

    var fields: [String: String] {
      guard let entry = batch.entries.first else { return [:] }
      var fields = [
        "level": entry.level, "tag": entry.tag, "source": entry.source, "message": entry.message,
      ]
      if entry.hasStack { fields["stack"] = entry.stack }
      return fields
    }
  }

  /// Routes the observer's posts through `MockURLProtocol` and collects them.
  private func captureObserverPosts() -> (() -> [CapturedPost]) {
    let lock = NSLock()
    var posts: [CapturedPost] = []
    MockURLProtocol.requestHandler = { request in
      let body = request.httpBodyStream.map { Data(reading: $0) } ?? request.httpBody ?? Data()
      if let url = request.url, url.path.hasSuffix("/_aether/api/dev/logs") {
        // The dev server reads this body as `ClientLogBatch` because of its `Content-Type`; a body
        // that does not decode is recorded as an empty batch so the assertions fail on it.
        let batch = (try? Aetherux_Protocol_ClientLogBatch(serializedBytes: body)) ?? .init()
        lock.lock()
        posts.append(
          CapturedPost(
            url: url, contentType: request.value(forHTTPHeaderField: "Content-Type"), batch: batch))
        lock.unlock()
      }
      // What the dev server answers a protobuf batch with.
      let response = HTTPURLResponse(
        url: request.url!, statusCode: 204, httpVersion: nil, headerFields: nil)!
      return (response, Data())
    }
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [MockURLProtocol.self]
    RuntimeObserver.shared.session = URLSession(configuration: config)
    return {
      lock.lock()
      defer { lock.unlock() }
      return posts
    }
  }

  func testLogEndpointFollowsTheCurrentBaseURLUntilConfigured() {
    let posts = captureObserverPosts()
    let observer = RuntimeObserver.shared
    observer.endpointOverrideForTesting = nil
    RuntimeEnv.shared.isDevMode = true

    RuntimeEnv.shared.baseURL = URL(string: "https://a.example")!
    observer.logWarn(tag: "t", message: "first")
    waitUntil("first post") { posts().count >= 1 }
    let first = posts().first
    XCTAssertEqual(first?.url.host, "a.example")
    // The wire body is the protobuf `ClientLogBatch` the dev-logs endpoint accepts -- the body
    // Android sends -- one entry per log line, with `source` naming the platform.
    XCTAssertEqual(first?.contentType, "application/x-protobuf")
    XCTAssertEqual(first?.batch.entries.count, 1)
    XCTAssertEqual(first?.fields["source"], "ios:client")
    XCTAssertEqual(first?.fields["level"], "WARN")
    XCTAssertEqual(first?.fields["tag"], "t")
    XCTAssertEqual(first?.fields["message"], "first")
    XCTAssertNil(first?.fields["stack"], "a warning without an error carries no stack")

    // The host reconfigured its base URL after the first log: later logs must follow it.
    RuntimeEnv.shared.baseURL = URL(string: "https://b.example")!
    observer.logError(tag: "t", message: "second", error: URLError(.timedOut))
    waitUntil("second post") { posts().count >= 2 }
    XCTAssertEqual(posts().last?.url.host, "b.example")
    XCTAssertEqual(posts().last?.fields["level"], "ERROR")
    XCTAssertNotNil(posts().last?.fields["stack"])

    // Outside dev mode nothing is sent.
    RuntimeEnv.shared.isDevMode = false
    observer.logWarn(tag: "t", message: "silent")
    let settle = expectation(description: "settle")
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.3) { settle.fulfill() }
    wait(for: [settle], timeout: 2)
    XCTAssertEqual(posts().count, 2)
  }

  func testConfigureFixesTheEndpoint() {
    let posts = captureObserverPosts()
    let observer = RuntimeObserver.shared
    RuntimeEnv.shared.isDevMode = true
    observer.crashBreadcrumbURL = FileManager.default.temporaryDirectory.appendingPathComponent(
      "aether_no_crash_\(UUID().uuidString).txt")
    observer.configure(baseUrl: "https://dev.example/")
    RuntimeEnv.shared.baseURL = URL(string: "https://elsewhere.example")!
    observer.logWarn(tag: "t", message: "configured")
    waitUntil("post") { posts().count >= 1 }
    XCTAssertEqual(posts().first?.url.absoluteString, "https://dev.example/_aether/api/dev/logs")
  }

  func testPreviousLaunchBreadcrumbIsUploadedAsFatalAndDeleted() throws {
    let posts = captureObserverPosts()
    let observer = RuntimeObserver.shared
    RuntimeEnv.shared.isDevMode = true
    let breadcrumb = FileManager.default.temporaryDirectory.appendingPathComponent(
      "aether_last_crash_\(UUID().uuidString).txt")
    defer { try? FileManager.default.removeItem(at: breadcrumb) }
    let contents =
      "SIGTRAP\n0   libswiftCore.dylib   0x0000000102aa1234 frame one\n1   TestHost   0x0000000102bb5678 frame two\n"
    try contents.write(to: breadcrumb, atomically: true, encoding: .utf8)
    observer.crashBreadcrumbURL = breadcrumb

    observer.configure(baseUrl: "https://crash.example")

    waitUntil("the FATAL upload") {
      posts().contains { $0.fields["level"] == "FATAL" }
    }
    let fatal = try XCTUnwrap(posts().first { $0.fields["level"] == "FATAL" })
    XCTAssertEqual(fatal.url.host, "crash.example")
    XCTAssertEqual(fatal.contentType, "application/x-protobuf")
    XCTAssertEqual(fatal.fields["source"], "ios:client")
    XCTAssertEqual(fatal.fields["tag"], "iOSCrash")
    XCTAssertEqual(fatal.fields["message"], "Previous launch terminated by SIGTRAP")
    XCTAssertEqual(fatal.fields["stack"], contents.trimmingCharacters(in: .newlines))
    XCTAssertFalse(
      FileManager.default.fileExists(atPath: breadcrumb.path),
      "an uploaded breadcrumb must not be reported again on the next launch")

    // A second configure without a breadcrumb uploads nothing more.
    observer.configure(baseUrl: "https://crash.example")
    let settle = expectation(description: "settle")
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.3) { settle.fulfill() }
    wait(for: [settle], timeout: 2)
    XCTAssertEqual(posts().filter { $0.fields["level"] == "FATAL" }.count, 1)
  }

  func testConfigureInstallsCrashSignalHandlersOnce() {
    _ = captureObserverPosts()
    let observer = RuntimeObserver.shared
    RuntimeEnv.shared.isDevMode = true
    observer.crashBreadcrumbURL = FileManager.default.temporaryDirectory.appendingPathComponent(
      "aether_handler_\(UUID().uuidString).txt")
    observer.configure(baseUrl: "https://dev.example")
    observer.configure(baseUrl: "https://dev.example")
    XCTAssertTrue(observer.crashSignalHandlersInstalled)

    // An alternate signal stack is active so stack-overflow traps do not double-fault.
    var activeStack = stack_t()
    XCTAssertEqual(sigaltstack(nil, &activeStack), 0)
    XCTAssertEqual(activeStack.ss_flags & SS_DISABLE, 0)
    XCTAssertGreaterThanOrEqual(activeStack.ss_size, crashAlternateStackSize)

    // Every crash signal now has a non-default, non-ignored disposition with `SA_ONSTACK`.
    for sig in [SIGTRAP, SIGILL, SIGABRT, SIGSEGV, SIGBUS, SIGFPE] {
      var current = sigaction()
      sigaction(sig, nil, &current)
      let handler = unsafeBitCast(current.__sigaction_u.__sa_handler, to: Int.self)
      XCTAssertNotEqual(handler, 0, "signal \(sig) still has the default disposition")
      XCTAssertNotEqual(handler, 1, "signal \(sig) is ignored")
      XCTAssertNotEqual(current.sa_flags & SA_ONSTACK, 0, "signal \(sig) must run on sigaltstack")
    }
  }

  func testWriteCrashBacktraceFramesEmitsHexPCsWithoutDladdr() throws {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent(
      "aether_frames_\(UUID().uuidString).txt")
    defer { try? FileManager.default.removeItem(at: url) }
    let fd = open(url.path, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0o600)
    XCTAssertGreaterThanOrEqual(fd, 0)
    var frames: [UnsafeMutableRawPointer?] = [
      UnsafeMutableRawPointer(bitPattern: 0x0000_0001_02aa_1234),
      UnsafeMutableRawPointer(bitPattern: 0x0000_0001_02bb_dead),
    ]
    frames.withUnsafeBufferPointer { buf in
      if let base = buf.baseAddress {
        writeCrashBacktraceFrames(base, count: buf.count, to: fd)
      }
    }
    close(fd)
    let text = try String(contentsOf: url, encoding: .utf8)
    XCTAssertEqual(
      text,
      "#0  0x0000000102aa1234\n#1  0x0000000102bbdead\n"
    )
  }

  // MARK: - ResourceCacheManager

  func testResourceCacheEvictsLeastRecentlyUsedEntryFirst() {
    let cache = ResourceCacheManager()
    for i in 0..<ResourceCacheManager.maxEntries {
      cache.set(
        resourceId: "r\(i)", url: "https://x/\(i)", contentType: nil, body: Data("b\(i)".utf8))
    }
    XCTAssertEqual(cache.count, ResourceCacheManager.maxEntries)
    // Touch the oldest entry so it is no longer the eviction victim.
    XCTAssertNotNil(cache.get(resourceId: "r0"))
    cache.set(
      resourceId: "overflow", url: "https://x/overflow", contentType: nil, body: Data("o".utf8))
    XCTAssertEqual(cache.count, ResourceCacheManager.maxEntries)
    XCTAssertNotNil(cache.get(resourceId: "r0"), "a recently read entry survives")
    XCTAssertNil(cache.get(resourceId: "r1"), "the least recently used entry is evicted")
    XCTAssertNotNil(cache.get(resourceId: "overflow"))
  }

  func testResourceCacheHonoursByteBudgetAndRejectsOversizeBodies() {
    let cache = ResourceCacheManager()
    let quarter = Data(repeating: 0x78, count: ResourceCacheManager.maxTotalBytes / 4)
    for i in 0..<4 {
      cache.set(resourceId: "q\(i)", url: "https://x/q\(i)", contentType: nil, body: quarter)
    }
    XCTAssertEqual(cache.count, 4)
    XCTAssertEqual(cache.totalBodyBytes, ResourceCacheManager.maxTotalBytes)

    // One more byte over budget evicts the oldest quarter.
    cache.set(resourceId: "tiny", url: "https://x/tiny", contentType: nil, body: Data("y".utf8))
    XCTAssertEqual(cache.count, 4)
    XCTAssertNil(cache.get(resourceId: "q0"))
    XCTAssertNotNil(cache.get(resourceId: "q1"))
    XCTAssertLessThanOrEqual(cache.totalBodyBytes, ResourceCacheManager.maxTotalBytes)

    // A body larger than the whole budget is not cached, and replaces nothing but itself.
    let huge = Data(repeating: 0x7A, count: ResourceCacheManager.maxTotalBytes + 1)
    cache.set(resourceId: "q1", url: "https://x/q1", contentType: nil, body: huge)
    XCTAssertNil(cache.get(resourceId: "q1"), "the stale entry under the same id is dropped")
    XCTAssertEqual(cache.count, 3)
    XCTAssertNotNil(cache.get(resourceId: "q2"))

    cache.clear()
    XCTAssertEqual(cache.count, 0)
    XCTAssertEqual(cache.totalBodyBytes, 0)
  }

  func testResourceCacheInvalidateByGlobReturnsEvictedEntriesAndKeepsAccounting() {
    let cache = ResourceCacheManager()
    cache.set(
      resourceId: "user:1", url: "https://api.example/users/1", contentType: nil,
      body: Data("aa".utf8))
    cache.set(
      resourceId: "user:2", url: "https://api.example/users/2", contentType: nil,
      body: Data("bbb".utf8))
    cache.set(
      resourceId: "post:1", url: "https://api.example/posts/1", contentType: nil,
      body: Data("c".utf8))

    let evicted = cache.invalidate(tagPattern: "user:*").sorted { $0.resourceId < $1.resourceId }
    XCTAssertEqual(evicted.map(\.resourceId), ["user:1", "user:2"])
    XCTAssertEqual(
      evicted.map(\.url), ["https://api.example/users/1", "https://api.example/users/2"])
    XCTAssertEqual(cache.count, 1)
    XCTAssertEqual(cache.totalBodyBytes, 1)

    // Patterns match ids, not URLs, and a pattern without `*` is an exact match.
    XCTAssertTrue(cache.invalidate(tagPattern: "https://api.example/posts/*").isEmpty)
    XCTAssertTrue(cache.invalidate(tagPattern: "").isEmpty)
    XCTAssertEqual(cache.invalidate(tagPattern: "post:1").count, 1)
    XCTAssertEqual(cache.count, 0)
    cache.set(resourceId: "a.b", url: "https://x/a.b", contentType: nil, body: Data("1".utf8))
    XCTAssertTrue(cache.invalidate(tagPattern: "a?b").isEmpty, "no regex metacharacters")
    XCTAssertEqual(cache.invalidate(tagPattern: "a.b").count, 1)
  }
}
