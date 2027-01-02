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
import XCTest
import aether_client_core_shared

@testable import AetherUXSdk

/// Lifecycle, backoff and parser tests for `SseClient` (audit round 2, P2).
final class SseClientTests: XCTestCase {
  override func tearDown() {
    MockURLProtocol.requestHandler = nil
    StreamingURLProtocol.reset()
    SseSubscriptionRegistry.shared.sessionConfiguration = .default
    super.tearDown()
  }

  // MARK: - Helpers

  private func makeClient(
    host: String, backoffBase: TimeInterval = 0.02, store: ObservableStateStore? = nil
  ) -> SseClient {
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [StreamingURLProtocol.self]
    return SseClient(
      baseUrl: URL(string: "https://\(host)")!,
      stateStore: store ?? ObservableStateStore(coreStore: StateStore()),
      onLayoutUpdate: nil,
      sessionConfiguration: config,
      backoffBase: backoffBase)
  }

  /// Spins the main run loop until `condition` holds or `timeout` elapses. Hooks are delivered on
  /// the main queue, so a plain sleep would never see them.
  @discardableResult
  private func waitUntil(
    timeout: TimeInterval = 3, _ what: String, file: StaticString = #filePath,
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

  /// Lets the client's queue and the URL loading system settle for `seconds`.
  private func settle(_ seconds: TimeInterval) {
    let deadline = Date().addingTimeInterval(seconds)
    while Date() < deadline {
      RunLoop.current.run(until: Date().addingTimeInterval(0.01))
    }
  }

  private func feedAll(_ parser: inout SseEventParser, _ text: String) -> [SseEvent] {
    parser.feed(Data(text.utf8))
  }

  private func channels(of request: URLRequest) -> String? {
    guard let url = request.url,
      let items = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems
    else { return nil }
    return items.first(where: { $0.name == "channels" })?.value
  }

  // MARK: - Parser: line endings

  func testParserSplitsOnLfCrLfAndLoneCr() {
    var parser = SseEventParser()
    XCTAssertEqual(
      feedAll(&parser, "event: a\ndata: 1\n\n"),
      [SseEvent(name: "a", data: "1", id: nil, retry: nil)])
    XCTAssertEqual(
      feedAll(&parser, "data: 2\r\n\r\n"),
      [SseEvent(name: "message", data: "2", id: nil, retry: nil)])
    XCTAssertEqual(
      feedAll(&parser, "data: 3\r\r"),
      [SseEvent(name: "message", data: "3", id: nil, retry: nil)])
    // Several events in one chunk come out in order.
    XCTAssertEqual(
      feedAll(&parser, "data: 4\n\ndata: 5\n\n").map(\.data), ["4", "5"])
  }

  func testParserTreatsCrLfSplitAcrossChunksAsOneTerminator() {
    var parser = SseEventParser()
    XCTAssertEqual(feedAll(&parser, "data: x\r"), [])
    // The `\n` completes the previous `\r\n`; the `\r\n` after it is the blank line.
    XCTAssertEqual(feedAll(&parser, "\n\r\n").map(\.data), ["x"])

    // A lone `\r` at a chunk boundary followed by a non-`\n` byte is a complete terminator.
    XCTAssertEqual(feedAll(&parser, "data: y\r"), [])
    XCTAssertEqual(feedAll(&parser, "\r\n").map(\.data), ["y"])
  }

  func testParserHandlesEventSplitAtEveryByteBoundary() {
    let wire = "event: tick\nid: 9\ndata: héllo→🙂\ndata: second\n\n"
    var parser = SseEventParser()
    var events: [SseEvent] = []
    for byte in Data(wire.utf8) {
      events += parser.feed(Data([byte]))
    }
    XCTAssertEqual(
      events, [SseEvent(name: "tick", data: "héllo→🙂\nsecond", id: "9", retry: nil)],
      "a multibyte sequence split across chunks must be decoded once it is complete")
    XCTAssertEqual(parser.invalidLines, 0)
  }

  // MARK: - Parser: fields

  func testParserJoinsDataLinesAndHonoursOptionalSpace() {
    var parser = SseEventParser()
    XCTAssertEqual(feedAll(&parser, "data: a\ndata: b\ndata:\n\n").map(\.data), ["a\nb\n"])
    XCTAssertEqual(feedAll(&parser, "data:no-space\n\n").map(\.data), ["no-space"])
    XCTAssertEqual(
      feedAll(&parser, "data:  two-spaces\n\n").map(\.data), [" two-spaces"],
      "only a single leading space is stripped")
    XCTAssertEqual(
      feedAll(&parser, "data\n\n").map(\.data), [""],
      "a field without a colon has an empty value")
    XCTAssertEqual(
      feedAll(&parser, "data: with: colons\n\n").map(\.data), ["with: colons"],
      "only the first colon separates field from value")
  }

  func testParserIgnoresCommentsUnknownFieldsAndEmptyEventName() {
    var parser = SseEventParser()
    XCTAssertEqual(
      feedAll(&parser, ": keep-alive\nfoo: bar\ndata: 1\n\n"),
      [SseEvent(name: "message", data: "1", id: nil, retry: nil)])
    XCTAssertEqual(
      feedAll(&parser, "event:\ndata: 2\n\n").map(\.name), ["message"],
      "an empty event name falls back to message")
    // A blank line with no data yields a data-less event (reload requests need no body).
    XCTAssertEqual(
      feedAll(&parser, "event: reconnect\n\n"),
      [SseEvent(name: "reconnect", data: nil, id: nil, retry: nil)])
    // A comment-only block is still an event boundary.
    XCTAssertEqual(feedAll(&parser, ":c\n\n").map(\.data), [nil])
  }

  func testParserTracksLastEventIdAndRetry() {
    var parser = SseEventParser()
    XCTAssertNil(parser.lastEventId)
    XCTAssertNil(parser.retryInterval)

    let events = feedAll(&parser, "id: 7\nretry: 2500\ndata: x\n\n")
    XCTAssertEqual(events, [SseEvent(name: "message", data: "x", id: "7", retry: 2.5)])
    XCTAssertEqual(parser.lastEventId, "7")
    XCTAssertEqual(parser.retryInterval, 2.5)

    // The id is per field, not per dispatched event: it is remembered even without a blank line,
    // and the event it opens carries it.
    XCTAssertEqual(feedAll(&parser, "id: 8\n"), [])
    XCTAssertEqual(parser.lastEventId, "8")

    // Malformed values are ignored: non-numeric retry, retry in scientific notation, id with NUL.
    XCTAssertEqual(feedAll(&parser, "retry: soon\nretry: 1e3\nid: a\u{0}b\n\n").map(\.id), ["8"])
    XCTAssertEqual(parser.retryInterval, 2.5)
    XCTAssertEqual(parser.lastEventId, "8")
    XCTAssertEqual(
      feedAll(&parser, "id: c\u{0}\ndata: q\n\n").map(\.id), [nil],
      "an id containing NUL is dropped and does not become the stream position")
    XCTAssertEqual(parser.lastEventId, "8")

    // `reset()` forgets partial input but keeps the stream position.
    XCTAssertEqual(feedAll(&parser, "id: 9\ndata: partial"), [])
    parser.reset()
    XCTAssertEqual(parser.lastEventId, "9")
    XCTAssertEqual(parser.retryInterval, 2.5)
    XCTAssertEqual(
      feedAll(&parser, "data: after\n\n"),
      [SseEvent(name: "message", data: "after", id: nil, retry: nil)],
      "the partial data line must not leak into the next event")
  }

  // MARK: - Parser: robustness

  func testParserSkipsInvalidUtf8LineWithoutKillingStream() {
    var parser = SseEventParser()
    var chunk = Data("data: ".utf8)
    chunk.append(contentsOf: [0xFF, 0xFE, 0x80])
    chunk.append(Data("\ndata: ok\n\n".utf8))
    XCTAssertEqual(parser.feed(chunk).map(\.data), ["ok"])
    XCTAssertEqual(parser.invalidLines, 1)
    XCTAssertEqual(parser.droppedEvents, 0)
  }

  func testParserDropsEventLargerThanOneMebibyteAndContinues() {
    var parser = SseEventParser()
    let oversized =
      "data: " + String(repeating: "x", count: SseEventParser.defaultMaxEventBytes + 1)
    XCTAssertEqual(feedAll(&parser, oversized + "\n\n"), [])
    XCTAssertEqual(parser.droppedEvents, 1)
    XCTAssertEqual(feedAll(&parser, "data: small\n\n").map(\.data), ["small"])
    XCTAssertEqual(parser.droppedEvents, 1)
  }

  func testParserCapsAccumulatedDataLinesAndUnterminatedTail() {
    // Many `data:` lines with no blank line between them used to grow without bound.
    var parser = SseEventParser(maxEventBytes: 4096)
    let line = "data: " + String(repeating: "y", count: 1000) + "\n"
    for _ in 0..<5 {
      XCTAssertEqual(feedAll(&parser, line), [])
    }
    XCTAssertEqual(parser.droppedEvents, 1)
    XCTAssertEqual(feedAll(&parser, "\n"), [], "the oversized event is dropped, not dispatched")
    XCTAssertEqual(feedAll(&parser, "data: next\n\n").map(\.data), ["next"])

    // A single line that never terminates is cut off at the cap and skipped up to its terminator,
    // even when it arrives in many chunks.
    var tail = SseEventParser(maxEventBytes: 4096)
    let piece = String(repeating: "z", count: 1500)
    XCTAssertEqual(feedAll(&tail, "data: " + piece), [])
    XCTAssertEqual(feedAll(&tail, piece), [])
    XCTAssertEqual(feedAll(&tail, piece), [])  // > 4096 bytes without a terminator
    XCTAssertEqual(tail.droppedEvents, 1)
    XCTAssertEqual(
      feedAll(&tail, piece + "\n\n"), [], "rest of the long line and its event are dropped")
    XCTAssertEqual(feedAll(&tail, "data: after\n\n").map(\.data), ["after"])
    XCTAssertEqual(tail.droppedEvents, 1)
  }

  /// CPU time of the calling thread, in seconds. Unlike wall-clock time it does not count the time
  /// the thread spends waiting for a core, which on a loaded CI runner can dwarf the work itself.
  private func threadCpuSeconds() -> Double {
    var ts = timespec()
    clock_gettime(CLOCK_THREAD_CPUTIME_ID, &ts)
    return Double(ts.tv_sec) + Double(ts.tv_nsec) / 1e9
  }

  func testParserHandlesLongLineDeliveredBytewiseInReasonableTime() {
    // 200 KiB delivered one byte at a time: linear scanning finishes in well under a second of
    // CPU, rescanning the tail on every chunk would take minutes. Measured in thread CPU time:
    // wall-clock time took 8 s on a CI runner busy with other test targets.
    var parser = SseEventParser()
    let payload = String(repeating: "q", count: 200 * 1024)
    let start = threadCpuSeconds()
    var events: [SseEvent] = []
    for byte in Data(("data: " + payload + "\n\n").utf8) {
      events += parser.feed(Data([byte]))
    }
    XCTAssertEqual(events.count, 1)
    XCTAssertEqual(events.first?.data?.utf8.count, payload.utf8.count)
    XCTAssertLessThan(threadCpuSeconds() - start, 5)
  }

  // MARK: - Client: lifecycle

  /// `URLSession` retains its delegate; with the client as delegate `deinit` (the only place the
  /// session was invalidated) could never run while a stream was open, so a host that dropped its
  /// last reference without `close()` leaked the socket and the reconnect loop.
  func testClientIsDeallocatedWhileStreamIsOpenWithoutClose() {
    StreamingURLProtocol.install { _ in
      StreamingURLProtocol.Script(chunks: [Data("data: {\"k\":1}\n\n".utf8)], finish: false)
    }
    weak var weakClient: SseClient?
    let received = expectation(description: "event delivered on the open stream")
    received.assertForOverFulfill = false
    let host = "sse-deinit.example"
    autoreleasepool {
      let client = makeClient(host: host)
      weakClient = client
      client.onEvent = { _, _ in received.fulfill() }
      client.connect(channel: "dev")
      wait(for: [received], timeout: 5)
      XCTAssertTrue(client.debugSnapshot().isStreaming)
      XCTAssertEqual(StreamingURLProtocol.stopLoadingCount(host: host), 0)
      // Dropped here without close().
    }
    waitUntil("client to be deallocated") { weakClient == nil }
    waitUntil("the in-flight request to be cancelled") {
      StreamingURLProtocol.stopLoadingCount(host: host) >= 1
    }
  }

  func testCloseStopsStreamAndReconnectLoop() {
    StreamingURLProtocol.install { _ in StreamingURLProtocol.Script(chunks: [], finish: true) }
    let host = "sse-close.example"
    let client = makeClient(host: host)
    client.connect(channel: "dev")
    waitUntil("a reconnect") { StreamingURLProtocol.requestCount(host: host) >= 2 }
    client.close()
    settle(0.2)
    let afterClose = StreamingURLProtocol.requestCount(host: host)
    let snapshot = client.debugSnapshot()
    XCTAssertFalse(snapshot.isStreaming)
    XCTAssertFalse(snapshot.isReconnectPending)
    settle(0.3)
    XCTAssertEqual(
      StreamingURLProtocol.requestCount(host: host), afterClose, "no request after close()")
    // Subscribing after close is ignored.
    client.subscribe(channels: ["late"])
    settle(0.2)
    XCTAssertEqual(StreamingURLProtocol.requestCount(host: host), afterClose)
  }

  // MARK: - Client: backoff

  /// A server that answers 200 `text/event-stream` and closes at once used to reset the backoff
  /// on every response and was hammered at the minimum interval forever.
  func testBackoffGrowsWhenConnectionsCloseWithoutProvingThemselves() {
    StreamingURLProtocol.install { _ in StreamingURLProtocol.Script(chunks: [], finish: true) }
    let host = "sse-flap.example"
    let client = makeClient(host: host, backoffBase: 0.05)
    defer { client.close() }
    client.connect(channel: "dev")
    waitUntil("three attempts") { StreamingURLProtocol.requestCount(host: host) >= 3 }
    // Two reconnects have been scheduled by the time the third request opens, and neither
    // connection reset the ladder.
    XCTAssertGreaterThanOrEqual(client.debugSnapshot().reconnectAttempt, 2)

    // The ladder from here is 200ms, 400ms, 800ms (x jitter): a handful more in one second, not
    // the ~15 a fixed 50-75ms interval would produce.
    let before = StreamingURLProtocol.requestCount(host: host)
    settle(1.0)
    XCTAssertLessThanOrEqual(StreamingURLProtocol.requestCount(host: host) - before, 6)
  }

  func testBackoffResetsAfterConnectionDeliversAnEvent() {
    StreamingURLProtocol.install { _ in
      StreamingURLProtocol.Script(chunks: [Data("data: {\"n\":1}\n\n".utf8)], finish: true)
    }
    let host = "sse-reset.example"
    let client = makeClient(host: host, backoffBase: 0.05)
    defer { client.close() }
    client.connect(channel: "dev")
    waitUntil("four attempts") { StreamingURLProtocol.requestCount(host: host) >= 4 }
    // Every connection delivered an event, so the counter is reset before each reconnect is
    // scheduled and never exceeds one.
    XCTAssertLessThanOrEqual(client.debugSnapshot().reconnectAttempt, 1)
  }

  func testRetryFieldBecomesBaseOfNextReconnect() {
    StreamingURLProtocol.install { _ in
      StreamingURLProtocol.Script(
        chunks: [Data("retry: 300\ndata: {\"n\":1}\n\n".utf8)], finish: true)
    }
    let host = "sse-retry.example"
    let client = makeClient(host: host)  // 20ms base without the hint
    defer { client.close() }
    client.connect(channel: "dev")
    waitUntil("a reconnect") {
      StreamingURLProtocol.requestTimestamps(host: host).count >= 2
    }
    let snapshot = client.debugSnapshot()
    XCTAssertEqual(snapshot.retryBase, 0.3)
    let stamps = StreamingURLProtocol.requestTimestamps(host: host)
    XCTAssertGreaterThanOrEqual(
      stamps[1].timeIntervalSince(stamps[0]), 0.25,
      "the reconnect must wait for the server's retry hint, not the 20ms default")
  }

  func testReconnectDelayLadderHonoursRetryHintFloorAndCap() {
    typealias Ladder = SseClient
    XCTAssertEqual(Ladder.reconnectDelay(base: 1, retryHint: nil, attempt: 0, jitter: 1), 1)
    XCTAssertEqual(Ladder.reconnectDelay(base: 1, retryHint: nil, attempt: 3, jitter: 1), 8)
    XCTAssertEqual(Ladder.reconnectDelay(base: 1, retryHint: nil, attempt: 3, jitter: 1.5), 12)
    XCTAssertEqual(
      Ladder.reconnectDelay(base: 1, retryHint: nil, attempt: 10, jitter: 1.5), 30,
      "capped at maxBackoff")
    XCTAssertEqual(
      Ladder.reconnectDelay(base: 1, retryHint: 5, attempt: 0, jitter: 1), 5,
      "the server's retry hint is the base of the ladder")
    XCTAssertEqual(
      Ladder.reconnectDelay(base: 1, retryHint: 5, attempt: 1, jitter: 1), 10,
      "and a failing server still backs off from it")
    XCTAssertEqual(
      Ladder.reconnectDelay(base: 1, retryHint: 0.001, attempt: 0, jitter: 1), 1,
      "a hint below the floor is raised to it")
    XCTAssertEqual(
      Ladder.reconnectDelay(base: 1, retryHint: 600, attempt: 0, jitter: 1), 30,
      "a hint above the cap is clamped")
    XCTAssertEqual(
      Ladder.reconnectDelay(base: 0.02, retryHint: nil, attempt: 2, jitter: 1), 0.08,
      accuracy: 1e-9,
      "tests scale the whole ladder through the base")
  }

  // MARK: - Client: resumption

  func testReconnectSendsLastEventIdAndSubscriptionChangeForgetsIt() {
    StreamingURLProtocol.install { _ in
      StreamingURLProtocol.Script(
        chunks: [Data("id: evt-42\ndata: {\"n\":1}\n\n".utf8)], finish: true)
    }
    let host = "sse-lastid.example"
    let client = makeClient(host: host)
    defer { client.close() }
    client.connect(channel: "dev")
    waitUntil("a reconnect") { StreamingURLProtocol.requestCount(host: host) >= 2 }
    let requests = StreamingURLProtocol.recordedRequests(host: host)
    XCTAssertNil(requests[0].value(forHTTPHeaderField: "Last-Event-ID"))
    XCTAssertEqual(requests[1].value(forHTTPHeaderField: "Last-Event-ID"), "evt-42")
    XCTAssertEqual(client.debugSnapshot().lastEventId, "evt-42")

    // A different subscription is a different stream: the id must not be replayed against it.
    client.subscribe(channels: ["other"])
    waitUntil("the new subscription's request") {
      StreamingURLProtocol.recordedRequests(host: host).contains { channels(of: $0) == "other" }
    }
    let fresh = StreamingURLProtocol.recordedRequests(host: host).first {
      channels(of: $0) == "other"
    }
    XCTAssertNil(fresh?.value(forHTTPHeaderField: "Last-Event-ID"))
  }

  // MARK: - Client: idempotent subscription changes

  func testSubscribeWithAlreadyActiveChannelsDoesNotReconnect() {
    StreamingURLProtocol.install { _ in
      StreamingURLProtocol.Script(chunks: [Data(": hello\n\n".utf8)], finish: false)
    }
    let host = "sse-idem.example"
    let client = makeClient(host: host)
    defer { client.close() }
    client.subscribe(channels: ["a", "b"])
    waitUntil("first request") { StreamingURLProtocol.requestCount(host: host) >= 1 }
    waitUntil("stream open") { client.debugSnapshot().isStreaming }
    XCTAssertEqual(channels(of: StreamingURLProtocol.recordedRequests(host: host)[0]), "a,b")

    // Re-subscribing to active channels (in any order/subset) and unsubscribing from channels
    // that were never active must not tear down the healthy connection.
    client.subscribe(channels: ["a"])
    client.subscribe(channels: ["b", "a"])
    client.unsubscribe(channels: ["zzz"])
    settle(0.3)
    XCTAssertEqual(StreamingURLProtocol.requestCount(host: host), 1)
    XCTAssertEqual(StreamingURLProtocol.stopLoadingCount(host: host), 0)

    // A genuine change still restarts with the union of channels.
    client.subscribe(channels: ["c"])
    waitUntil("second request") { StreamingURLProtocol.requestCount(host: host) >= 2 }
    settle(0.2)
    XCTAssertEqual(StreamingURLProtocol.requestCount(host: host), 2)
    XCTAssertEqual(channels(of: StreamingURLProtocol.recordedRequests(host: host)[1]), "a,b,c")
    XCTAssertGreaterThanOrEqual(
      StreamingURLProtocol.stopLoadingCount(host: host), 1, "the previous stream was cancelled")

    // Removing a channel that is active narrows the subscription and reconnects once.
    client.unsubscribe(channels: ["a"])
    waitUntil("third request") { StreamingURLProtocol.requestCount(host: host) >= 3 }
    settle(0.2)
    XCTAssertEqual(StreamingURLProtocol.requestCount(host: host), 3)
    XCTAssertEqual(channels(of: StreamingURLProtocol.recordedRequests(host: host)[2]), "b,c")
  }

  func testConnectToSameChannelIsIdempotent() {
    StreamingURLProtocol.install { _ in
      StreamingURLProtocol.Script(chunks: [Data(": hello\n\n".utf8)], finish: false)
    }
    let host = "sse-connect-idem.example"
    let client = makeClient(host: host)
    defer { client.close() }
    client.connect(channel: "dev")
    waitUntil("first request") { StreamingURLProtocol.requestCount(host: host) >= 1 }
    waitUntil("stream open") { client.debugSnapshot().isStreaming }
    client.connect(channel: "dev")
    client.connect(channel: "dev")
    settle(0.3)
    XCTAssertEqual(StreamingURLProtocol.requestCount(host: host), 1)

    // A different channel reconnects.
    client.connect(channel: "staging")
    waitUntil("second request") { StreamingURLProtocol.requestCount(host: host) >= 2 }
    let url = StreamingURLProtocol.recordedRequests(host: host)[1].url
    let items = URLComponents(url: url!, resolvingAgainstBaseURL: false)?.queryItems
    XCTAssertEqual(items?.first(where: { $0.name == "channel" })?.value, "staging")
  }

  // MARK: - Client: state payloads and the trust gate (audit round 3, item 2)

  /// Three events as the server sends them: a `message` with a `dynamic_state` object (and an
  /// envelope that must not be merged), a `state_delta` with an RFC 6902 array (only `replace`
  /// ops write), and a final `message` whose sandbox key doubles as the "all applied" barrier.
  private static let statePayloadChunks: [Data] = [
    Data(
      "data: {\"event\":\"tick\",\"dynamic_state\":{\"a\":\"1\",\"sys.active_route\":\"/evil\"}}\n\n"
        .utf8),
    Data(
      ("event: state_delta\ndata: {\"state_delta\":[{\"op\":\"replace\",\"state_path\":\"/state.c\","
        + "\"value\":3},{\"op\":\"add\",\"state_path\":\"/d\",\"value\":4}]}\n\n").utf8),
    Data("data: {\"dynamic_state\":{\"sandbox.b\":\"2\"}}\n\n".utf8),
  ]

  /// On a host-owned route every state payload lands, in both shapes, through the shared Rust
  /// mapping -- except the renderer's own `sys.` keys, which no server payload may write, and the
  /// envelope, which is never state.
  func testStateEventsAreWrittenThroughTheTrustGateOnATrustedRoute() {
    StreamingURLProtocol.install { _ in
      StreamingURLProtocol.Script(chunks: Self.statePayloadChunks, finish: false)
    }
    let store = ObservableStateStore(coreStore: StateStore())
    RouteTrustRegistry.shared.register(.hostOwned, for: store.core)
    defer { RouteTrustRegistry.shared.unregister(store.core) }
    let client = makeClient(host: "sse-state-trusted.example", store: store)
    defer { client.close() }
    client.connect(channel: "dev")

    waitUntil("the last payload to be applied") { store.getState(key: "sandbox.b") == "2" }
    XCTAssertEqual(store.getState(key: "a"), "1")
    XCTAssertEqual(store.getState(key: "c"), "3", "a replace op writes its state_path")
    XCTAssertNil(store.getState(key: "d"), "only replace ops are flat-store writes")
    XCTAssertNil(store.getState(key: "sys.active_route"), "sys. is never writable from the wire")
    XCTAssertNil(store.getState(key: "event"), "the envelope itself is not state")
    XCTAssertNil(store.getState(key: "tick"))
  }

  /// A store nobody registered trust for is an untrusted route (the registry fails closed): the
  /// same stream may then write only inside `sandbox.`.
  func testStateEventsOnAnUntrustedRouteReachOnlyTheSandbox() {
    StreamingURLProtocol.install { _ in
      StreamingURLProtocol.Script(chunks: Self.statePayloadChunks, finish: false)
    }
    let store = ObservableStateStore(coreStore: StateStore())
    let client = makeClient(host: "sse-state-untrusted.example", store: store)
    defer { client.close() }
    client.connect(channel: "dev")

    waitUntil("the sandbox write to land") { store.getState(key: "sandbox.b") == "2" }
    XCTAssertNil(store.getState(key: "a"))
    XCTAssertNil(store.getState(key: "c"))
    XCTAssertNil(store.getState(key: "sys.active_route"))
  }

  /// The subscription names the active route so the server scopes `file_changed` to this
  /// screen's source, and omits it when the canvas has not published one.
  func testSubscribeRequestCarriesTheActiveRoute() {
    StreamingURLProtocol.install { _ in
      StreamingURLProtocol.Script(chunks: [Data(": hello\n\n".utf8)], finish: false)
    }
    let store = ObservableStateStore(coreStore: StateStore())
    store.setState(key: "sys.active_route", value: "/orders")
    let client = makeClient(host: "sse-route.example", store: store)
    defer { client.close() }
    client.connect(channel: "dev")
    waitUntil("the request") { StreamingURLProtocol.requestCount(host: "sse-route.example") >= 1 }
    let items = URLComponents(
      url: StreamingURLProtocol.recordedRequests(host: "sse-route.example")[0].url!,
      resolvingAgainstBaseURL: false
    )?.queryItems
    XCTAssertEqual(items?.first(where: { $0.name == "route" })?.value, "/orders")
    XCTAssertEqual(
      items?.first(where: { $0.name == "platform" })?.value, PlatformShim.currentName)

    let bare = makeClient(host: "sse-no-route.example")
    defer { bare.close() }
    bare.connect(channel: "dev")
    waitUntil("the second client's request") {
      StreamingURLProtocol.requestCount(host: "sse-no-route.example") >= 1
    }
    let bareItems = URLComponents(
      url: StreamingURLProtocol.recordedRequests(host: "sse-no-route.example")[0].url!,
      resolvingAgainstBaseURL: false
    )?.queryItems
    XCTAssertNil(bareItems?.first(where: { $0.name == "route" }))
  }

  /// An SSE `tree_patches` event carrying `tree_patches_proto` and `dynamic_state` applies both
  /// the gated state writes and enqueues `_aether_tree_patches` on the underlying `StateStore`.
  func testTreePatchesEventEnqueuesTreePatchesAndAppliesState() {
    // Minimal serialized `TreePatches` with one `RemoveNode(node_id: "x")`:
    // tag 1 (patches, len 5) -> tag 3 (remove, len 3) -> tag 1 (node_id, len 1, "x")
    let rawPatchBytes = Data([0x0A, 0x05, 0x1A, 0x03, 0x0A, 0x01, 0x78])
    let b64 = rawPatchBytes.base64EncodedString()
    let frame =
      "event: tree_patches\n"
      + "data: {\"event\":\"tree_patches\",\"dynamic_state\":{\"step\":\"patched\"},"
      + "\"tree_patches_proto\":\"\(b64)\"}\n\n"
    StreamingURLProtocol.install { _ in
      StreamingURLProtocol.Script(chunks: [Data(frame.utf8)], finish: false)
    }
    let store = ObservableStateStore(coreStore: StateStore())
    var drainedKeys = Set<String>()
    let sub = StateChangeDrain.drain(for: store.core).events.sink { event in
      for change in event.changes {
        drainedKeys.insert(change.key)
      }
    }
    defer { sub.cancel() }
    RouteTrustRegistry.shared.register(.hostOwned, for: store.core)
    defer { RouteTrustRegistry.shared.unregister(store.core) }
    let client = makeClient(host: "sse-tree-patches.example", store: store)
    defer { client.close() }
    client.connect(channel: "dev")

    waitUntil("the tree_patches event to apply") {
      store.getState(key: "step") == "patched" && drainedKeys.contains("_aether_tree_patches")
    }
    XCTAssertTrue(drainedKeys.contains("_aether_tree_patches"))
  }

  /// Rapid `append_text` SSE frames within one coalesce window merge into a single state update.
  func testAppendTextBurstCoalescesIntoSingleBatchAndRespectsTrust() {
    var wire = ""
    for i in 0..<8 {
      wire +=
        "event: state_delta\n"
        + "data: {\"state_delta\":[{\"op\":\"append_text\",\"path\":\"/reply\",\"value\":\"\(i)\"}]}\n\n"
    }
    StreamingURLProtocol.install { _ in
      StreamingURLProtocol.Script(chunks: [Data(wire.utf8)], finish: false)
    }
    let store = ObservableStateStore(coreStore: StateStore())
    var emissions: [String] = []
    let sub = store.publisher(for: "reply").sink { value in
      emissions.append(value)
    }
    defer { sub.cancel() }
    RouteTrustRegistry.shared.register(.hostOwned, for: store.core)
    defer { RouteTrustRegistry.shared.unregister(store.core) }
    let client = makeClient(host: "sse-append-burst.example", store: store)
    defer { client.close() }
    client.connect(channel: "dev")

    waitUntil("the coalesced append_text burst to emit once") {
      !emissions.isEmpty
    }
    XCTAssertEqual(emissions, ["01234567"])
    XCTAssertEqual(store.getState(key: "reply"), "01234567")

    // Untrusted route blocks non-sandbox append_text while allowing sandbox.* writes.
    let untrustedWire =
      "event: state_delta\n"
      + "data: {\"state_delta\":[{\"op\":\"append_text\",\"path\":\"/reply\",\"value\":\"nope\"},"
      + "{\"op\":\"append_text\",\"path\":\"/sandbox.ok\",\"value\":\"yes\"}]}\n\n"
    StreamingURLProtocol.install { _ in
      StreamingURLProtocol.Script(chunks: [Data(untrustedWire.utf8)], finish: false)
    }
    let untrustedStore = ObservableStateStore(coreStore: StateStore())
    var sandboxEmissions: [String] = []
    let untrustedSub = untrustedStore.publisher(for: "sandbox.ok").sink { value in
      sandboxEmissions.append(value)
    }
    defer { untrustedSub.cancel() }
    let untrustedClient = makeClient(host: "sse-append-untrusted.example", store: untrustedStore)
    defer { untrustedClient.close() }
    untrustedClient.connect(channel: "dev")
    waitUntil("the untrusted sandbox append_text to emit") {
      !sandboxEmissions.isEmpty
    }
    XCTAssertEqual(sandboxEmissions, ["yes"])
    XCTAssertNil(untrustedStore.getState(key: "reply"))
  }

  /// Custom `subscribePath` (including query parameters), `onError` delivery on HTTP 403, and
  /// end-to-end `Aether.subscribe` / `unsubscribe` / `RouteTrustRegistry.unregister` cleanup.
  func testCustomSubscribePathAndPluginDispatch() throws {
    final class LockedErrors: @unchecked Sendable {
      private let lock = NSLock()
      private var items: [String] = []
      func append(_ value: String) {
        lock.lock()
        items.append(value)
        lock.unlock()
      }
      var all: [String] {
        lock.lock()
        defer { lock.unlock() }
        return items
      }
    }

    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [StreamingURLProtocol.self]

    // 1. Custom subscribePath preserves query params and reports HTTP 403 via onError.
    let errHost = "sse-custom-err.example"
    StreamingURLProtocol.install { _ in
      StreamingURLProtocol.Script(status: 403, chunks: [], finish: true)
    }
    let errStore = ObservableStateStore(coreStore: StateStore())
    let errClient = SseClient(
      baseUrl: URL(string: "https://\(errHost)")!,
      stateStore: errStore,
      sessionConfiguration: config,
      subscribePath: "/api/events?session=abc")
    defer { errClient.close() }
    let errors = LockedErrors()
    errClient.onError = { errors.append($0) }
    errClient.subscribe(channels: ["studio"])
    waitUntil("custom subscribePath 403") { !errors.all.isEmpty }
    let errUrl = StreamingURLProtocol.recordedRequests(host: errHost).first?.url
    let errComps = errUrl.flatMap { URLComponents(url: $0, resolvingAgainstBaseURL: false) }
    XCTAssertEqual(errComps?.path, "/api/events")
    XCTAssertEqual(errComps?.queryItems?.first(where: { $0.name == "session" })?.value, "abc")
    XCTAssertEqual(errComps?.queryItems?.first(where: { $0.name == "channels" })?.value, "studio")
    XCTAssertTrue(errors.all[0].contains("403"))

    // 2. End-to-end Boa `Aether.subscribe` -> `dispatchNativePluginCall` -> events + state -> unsubscribe.
    let host = "sse-plugin.example"
    let wire =
      "event: connected\ndata: {\"ok\":true}\n\n"
      + "event: state_delta\ndata: {\"dynamic_state\":{\"sse_count\":\"7\"}}\n\n"
    StreamingURLProtocol.install { _ in
      StreamingURLProtocol.Script(chunks: [Data(wire.utf8)], finish: false)
    }
    SseSubscriptionRegistry.shared.sessionConfiguration = config
    let store = StateStore()
    let engine = AotEngine(stateStore: store, layoutCache: nil)
    RouteTrustRegistry.shared.register(.hostOwned, for: store)
    defer {
      SseSubscriptionRegistry.shared.sessionConfiguration = .default
      SseSubscriptionRegistry.shared.closeAll(for: store)
      RouteTrustRegistry.shared.unregister(store)
    }

    let script = """
      globalThis.__sseUnsub = Aether.subscribe(['studio'], {
        endpoint: 'https://\(host)/api/events?session=s1',
        onConnected: function(info) { Aether.write('cb.connected', String(info.ok)); },
        onStateDelta: function(d) { Aether.write('cb.delta', String(d.sse_count)); },
      });
      """
    let resData = engine.evaluateScriptSandboxedInRowScope(
      script: script, namespaceId: "sse-plugin-test", isTrusted: true, allowedRpc: ["*"],
      rowScope: Data())
    let resp = try ClientScriptExecutionResponse(serializedBytes: resData)
    XCTAssertEqual(resp.pluginCalls.count, 1)
    let ctx = PluginCallContext(
      engine: engine, trust: .hostOwned, stateStore: store, namespace: "sse-plugin-test")
    AetherUXSdk.dispatchNativePluginCall(call: resp.pluginCalls[0], context: ctx)

    waitUntil("SSE plugin callbacks and dynamic_state to apply") {
      store.getState(key: "cb.delta") == "7" && store.getState(key: "sse_count") == "7"
    }
    XCTAssertEqual(store.getState(key: "cb.connected"), "true")
    XCTAssertEqual(SseSubscriptionRegistry.shared.activeCount(for: store), 1)
    let reqUrl = StreamingURLProtocol.recordedRequests(host: host).first?.url
    let reqComps = reqUrl.flatMap { URLComponents(url: $0, resolvingAgainstBaseURL: false) }
    XCTAssertEqual(reqComps?.path, "/api/events")
    XCTAssertEqual(reqComps?.queryItems?.first(where: { $0.name == "session" })?.value, "s1")
    XCTAssertEqual(reqComps?.queryItems?.first(where: { $0.name == "channels" })?.value, "studio")

    let unsubData = engine.evaluateScriptSandboxedInRowScope(
      script: "globalThis.__sseUnsub();", namespaceId: "sse-plugin-test", isTrusted: true,
      allowedRpc: ["*"], rowScope: Data())
    let unsubResp = try ClientScriptExecutionResponse(serializedBytes: unsubData)
    XCTAssertEqual(unsubResp.pluginCalls.count, 1)
    AetherUXSdk.dispatchNativePluginCall(call: unsubResp.pluginCalls[0], context: ctx)
    XCTAssertEqual(SseSubscriptionRegistry.shared.activeCount(for: store), 0)

    // 3. Unregistering the store closes any remaining script-owned subscriptions.
    AetherUXSdk.dispatchNativePluginCall(call: resp.pluginCalls[0], context: ctx)
    XCTAssertEqual(SseSubscriptionRegistry.shared.activeCount(for: store), 1)
    RouteTrustRegistry.shared.unregister(store)
    XCTAssertEqual(SseSubscriptionRegistry.shared.activeCount(for: store), 0)

    // 4. Untrusted route without allowlist is rejected without opening a subscription.
    let untrustedStore = StateStore()
    let untrustedCtx = PluginCallContext(
      engine: engine, trust: .untrusted(route: "/u", allowedRpc: []), stateStore: untrustedStore)
    AetherUXSdk.dispatchNativePluginCall(call: resp.pluginCalls[0], context: untrustedCtx)
    XCTAssertEqual(SseSubscriptionRegistry.shared.activeCount(for: untrustedStore), 0)
  }

  func testExplicitEndpointVerbatimNoReconnectAndLoopback() throws {
    let savedDev = RuntimeEnv.shared.isDevMode
    let savedPolicy = RuntimeEnv.shared.appPolicy
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [StreamingURLProtocol.self]
    SseSubscriptionRegistry.shared.sessionConfiguration = config
    let store = StateStore()
    let engine = AotEngine(stateStore: store, layoutCache: nil)
    defer {
      RuntimeEnv.shared.isDevMode = savedDev
      RuntimeEnv.shared.appPolicy = savedPolicy
      SseSubscriptionRegistry.shared.sessionConfiguration = .default
      SseSubscriptionRegistry.shared.closeAll(for: store)
      RouteTrustRegistry.shared.unregister(store)
      StreamingURLProtocol.reset()
    }
    RuntimeEnv.shared.isDevMode = false
    RuntimeEnv.shared.appPolicy = ClientAppPolicy(
      devHost: false, externalAllow: [], perOriginTrust: false)

    let wire =
      "event: step\ndata: {\"pct\":50}\n\n"
      + "event: done\ndata: ok\n\n"
      + "event: message\ndata: {\"dynamic_state\":{\"injected\":\"bad\"}}\n\n"
    StreamingURLProtocol.install { _ in
      StreamingURLProtocol.Script(chunks: [Data(wire.utf8)], finish: true)
    }

    let endpoint = "http://127.0.0.1:4311/jobs/5/events?k=1"
    let script = """
      globalThis.__expEvs = [];
      Aether.subscribe({
        endpoint: '\(endpoint)',
        reconnect: false,
        onEvent: function(ev) {
          globalThis.__expEvs.push(ev.event + ':' + ev.data);
          Aether.write('exp.evs', globalThis.__expEvs.join('|'));
        },
        onError: function(e) { Aether.write('exp.err', e.name); },
        onClose: function() { Aether.write('exp.closed', 'yes'); },
      });
      """
    let resData = engine.evaluateScriptSandboxedInRowScope(
      script: script, namespaceId: "sse-exp-test", isTrusted: true, allowedRpc: ["*"],
      rowScope: Data())
    let resp = try ClientScriptExecutionResponse(serializedBytes: resData)
    XCTAssertEqual(resp.pluginCalls.count, 1)
    XCTAssertTrue(resp.pluginCalls[0].request == .sseSubscribe({
      var expected = ClientPluginCall.SseSubscribeRequest()
      expected.subscriptionID = resp.pluginCalls[0].callbackID
      expected.channels = []
      expected.endpoint = endpoint
      expected.noReconnect = true
      return expected
    }()))

    // Denied by default in release mode without allowLoopbackHttp.
    let deniedCtx = PluginCallContext(
      engine: engine, trust: .hostOwned, stateStore: store, namespace: "sse-exp-test")
    AetherUXSdk.dispatchNativePluginCall(call: resp.pluginCalls[0], context: deniedCtx)
    waitUntil("denied SSE error") { store.getState(key: "exp.err") == "SecurityError" }
    XCTAssertEqual(StreamingURLProtocol.requestCount(host: "127.0.0.1"), 0)

    // Allowed with allowLoopbackHttp = true: verbatim URL, plain-text + custom events, no reconnect.
    let resData2 = engine.evaluateScriptSandboxedInRowScope(
      script: script, namespaceId: "sse-exp-test", isTrusted: true, allowedRpc: ["*"],
      rowScope: Data())
    let resp2 = try ClientScriptExecutionResponse(serializedBytes: resData2)
    let okTrust = RouteTrust(isTrusted: true, allowLoopbackHttp: true)
    RouteTrustRegistry.shared.register(okTrust, for: store)
    let okCtx = PluginCallContext(
      engine: engine, trust: okTrust, stateStore: store, namespace: "sse-exp-test")
    AetherUXSdk.dispatchNativePluginCall(call: resp2.pluginCalls[0], context: okCtx)

    waitUntil("explicit SSE events and close") {
      store.getState(key: "exp.closed") == "yes"
    }
    Thread.sleep(forTimeInterval: 0.05)
    let reqs = StreamingURLProtocol.recordedRequests(host: "127.0.0.1")
    XCTAssertEqual(reqs.count, 1)
    XCTAssertEqual(reqs.first?.url?.absoluteString, endpoint)
    XCTAssertEqual(
      store.getState(key: "exp.evs"),
      "step:{\"pct\":50}|done:ok|message:{\"dynamic_state\":{\"injected\":\"bad\"}}")
    XCTAssertNil(store.getState(key: "injected"))
    XCTAssertEqual(SseSubscriptionRegistry.shared.activeCount(for: store), 0)

    // 3. https -> http redirect downgrade surfaces SecurityError and stops without retrying
    //    (even when reconnect defaults to true).
    let redirHost = "sse-redir.example"
    StreamingURLProtocol.install { req in
      if req.url?.host == redirHost {
        return StreamingURLProtocol.Script(
          status: 302,
          chunks: [],
          finish: true,
          redirectTo: URL(string: "http://127.0.0.1:4311/jobs/5/events"))
      }
      return StreamingURLProtocol.Script(chunks: [], finish: true)
    }
    let redirScript = """
      Aether.subscribe({
        endpoint: 'https://\(redirHost)/start',
        onError: function(e) { Aether.write('exp.rd_err', e.name); },
        onClose: function() { Aether.write('exp.rd_closed', 'yes'); },
      });
      """
    let rdData = engine.evaluateScriptSandboxedInRowScope(
      script: redirScript, namespaceId: "sse-exp-test", isTrusted: true, allowedRpc: ["*"],
      rowScope: Data())
    let rdResp = try ClientScriptExecutionResponse(serializedBytes: rdData)
    AetherUXSdk.dispatchNativePluginCall(call: rdResp.pluginCalls[0], context: okCtx)
    waitUntil("SSE redirect downgrade error and close") {
      store.getState(key: "exp.rd_err") == "SecurityError"
        && store.getState(key: "exp.rd_closed") == "yes"
    }
    XCTAssertEqual(store.getState(key: "exp.rd_err"), "SecurityError")
    XCTAssertEqual(store.getState(key: "exp.rd_closed"), "yes")
    Thread.sleep(forTimeInterval: 0.05)
    XCTAssertEqual(StreamingURLProtocol.requestCount(host: redirHost), 1)
    XCTAssertEqual(StreamingURLProtocol.requestCount(host: "127.0.0.1"), 0)
    XCTAssertEqual(SseSubscriptionRegistry.shared.activeCount(for: store), 0)
  }

  func testSubscribeMintsShortLivedTokenWith401RefreshAndSkipsUntrusted() {
    final class SseAuthTestProvider: CredentialProvider, @unchecked Sendable {
      var refreshes = 0
      func credential(for request: CredentialRequest) async -> Credential? {
        .bearer("stale-ios-tok")
      }
      func refresh(_ request: CredentialRequest, rejected: Credential) async -> Credential? {
        refreshes += 1
        return .bearer("fresh-ios-tok")
      }
    }

    let host = "sse-auth.example"
    let savedBaseURL = RuntimeEnv.shared.baseURL
    let savedPolicy = Auth.shared.policy
    let savedProvider = Auth.shared.provider
    let provider = SseAuthTestProvider()
    let store = ObservableStateStore(coreStore: StateStore())
    RouteTrustRegistry.shared.register(.hostOwned, for: store.core)
    RuntimeEnv.shared.baseURL = URL(string: "https://\(host)")!
    Auth.shared.policy = ClientAuthPolicy(enabled: true, mode: .bearer, origins: [])
    Auth.shared.provider = provider
    Auth.shared.clearCachedCredentials()
    defer {
      RouteTrustRegistry.shared.unregister(store.core)
      Auth.shared.clearCachedCredentials()
      Auth.shared.provider = savedProvider
      Auth.shared.policy = savedPolicy
      RuntimeEnv.shared.baseURL = savedBaseURL
    }

    StreamingURLProtocol.install { req in
      let path = req.url?.path ?? ""
      if path.hasSuffix("/subscribe/token") {
        let auth = req.value(forHTTPHeaderField: "Authorization")
        if auth == "Bearer stale-ios-tok" {
          return StreamingURLProtocol.Script(
            status: 401, contentType: "application/json", chunks: [], finish: true)
        }
        if auth == "Bearer fresh-ios-tok" {
          return StreamingURLProtocol.Script(
            status: 200,
            contentType: "application/json",
            chunks: [Data(#"{"token":"opaque-ios-sub-1","expires_in_secs":60}"#.utf8)],
            finish: true)
        }
        return StreamingURLProtocol.Script(
          status: 401, contentType: "application/json", chunks: [], finish: true)
      }
      return StreamingURLProtocol.Script(
        status: 200,
        chunks: [Data("event: connected\ndata: {\"ok\":true}\n\n".utf8)],
        finish: false)
    }

    let client = makeClient(host: host, store: store)
    client.autoReconnect = false
    let expConnected = expectation(description: "authenticated stream connected")
    client.onEvent = { name, _ in
      if name == "connected" { expConnected.fulfill() }
    }
    client.subscribe(channels: ["news"])
    wait(for: [expConnected], timeout: 3)
    client.close()

    XCTAssertEqual(provider.refreshes, 1)
    let recorded = StreamingURLProtocol.recordedRequests(host: host)
    XCTAssertEqual(recorded.count, 3)
    XCTAssertTrue(recorded[0].url?.path.hasSuffix("/subscribe/token") ?? false)
    XCTAssertEqual(recorded[0].value(forHTTPHeaderField: "Authorization"), "Bearer stale-ios-tok")
    XCTAssertEqual(recorded[1].value(forHTTPHeaderField: "Authorization"), "Bearer fresh-ios-tok")
    XCTAssertTrue(recorded[2].url?.path.hasSuffix("/subscribe") ?? false)
    XCTAssertEqual(
      recorded[2].value(forHTTPHeaderField: "X-Aether-Subscribe-Token"),
      "opaque-ios-sub-1")
    XCTAssertNil(recorded[2].value(forHTTPHeaderField: "Authorization"))

    // Untrusted route must skip /subscribe/token and send no subscribe token.
    StreamingURLProtocol.reset()
    StreamingURLProtocol.install { _ in
      StreamingURLProtocol.Script(
        status: 200,
        chunks: [Data("event: connected\ndata: {\"ok\":true}\n\n".utf8)],
        finish: false)
    }
    let untrustedStore = ObservableStateStore(coreStore: StateStore())
    RouteTrustRegistry.shared.register(
      RouteTrust(isTrusted: false, allowedRpc: ["*"]), for: untrustedStore.core)
    defer { RouteTrustRegistry.shared.unregister(untrustedStore.core) }
    let untrustedClient = makeClient(host: host, store: untrustedStore)
    untrustedClient.autoReconnect = false
    let expUntrusted = expectation(description: "untrusted stream connected")
    untrustedClient.onEvent = { name, _ in
      if name == "connected" { expUntrusted.fulfill() }
    }
    untrustedClient.subscribe(channels: ["public"])
    wait(for: [expUntrusted], timeout: 3)
    untrustedClient.close()

    let untrustedReqs = StreamingURLProtocol.recordedRequests(host: host)
    XCTAssertEqual(untrustedReqs.count, 1)
    XCTAssertTrue(untrustedReqs[0].url?.path.hasSuffix("/subscribe") ?? false)
    XCTAssertNil(untrustedReqs[0].value(forHTTPHeaderField: "X-Aether-Subscribe-Token"))
    XCTAssertNil(untrustedReqs[0].value(forHTTPHeaderField: "Authorization"))
  }
}

// MARK: - Streaming URLProtocol stub

/// A `URLProtocol` that plays a scripted `text/event-stream` response: the headers, then each
/// chunk in order, then either finishes or stays open until the task is cancelled. Records every
/// request (with a timestamp) and every `stopLoading` so tests can observe reconnects, request
/// headers and cancellation without a network.
final class StreamingURLProtocol: URLProtocol {
  struct Script {
    var status: Int = 200
    var contentType: String = "text/event-stream"
    var chunks: [Data] = []
    /// `true` ends the response after the chunks; `false` keeps it open.
    var finish: Bool = true
    var redirectTo: URL? = nil
  }

  private static let lock = NSLock()
  // Guarded by `lock` in every accessor below.
  private nonisolated(unsafe) static var scriptProvider: ((URLRequest) -> Script)?
  private nonisolated(unsafe) static var requests: [(request: URLRequest, at: Date)] = []
  /// The host of every request stopped in the current generation.
  private nonisolated(unsafe) static var stoppedHosts: [String] = []
  /// Bumped by `install` / `reset`: a stream a previous test left open that stops afterwards
  /// belongs to an older generation and is not counted against the current test.
  private nonisolated(unsafe) static var generation = 0
  /// The generation this request started in (set in `startLoading`).
  private var startedGeneration = -1

  static func install(_ provider: @escaping (URLRequest) -> Script) {
    lock.lock()
    defer { lock.unlock() }
    scriptProvider = provider
    requests = []
    stoppedHosts = []
    generation += 1
  }

  static func reset() {
    lock.lock()
    defer { lock.unlock() }
    scriptProvider = nil
    requests = []
    stoppedHosts = []
    generation += 1
  }

  /// The requests to `host`, in order. Every client test asserts on its own host only: a client
  /// an earlier test closed can still be finishing a reconnect when the next test installs its
  /// script, and that request (and its `stopLoading`) lands in the new generation.
  static func recordedRequests(host: String) -> [URLRequest] {
    lock.lock()
    defer { lock.unlock() }
    return requests.filter { $0.request.url?.host == host }.map(\.request)
  }

  static func requestCount(host: String) -> Int {
    recordedRequests(host: host).count
  }

  /// When the requests to `host` started. A client another test left reconnecting can still
  /// reach this protocol, so timing assertions look at their own host only.
  static func requestTimestamps(host: String) -> [Date] {
    lock.lock()
    defer { lock.unlock() }
    return requests.filter { $0.request.url?.host == host }.map(\.at)
  }

  /// How many requests to `host` were stopped (cancelled) in the current generation.
  static func stopLoadingCount(host: String) -> Int {
    lock.lock()
    defer { lock.unlock() }
    return stoppedHosts.filter { $0 == host }.count
  }

  override class func canInit(with request: URLRequest) -> Bool { true }

  override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

  override func startLoading() {
    Self.lock.lock()
    let provider = Self.scriptProvider
    Self.requests.append((request, Date()))
    startedGeneration = Self.generation
    Self.lock.unlock()
    guard let provider = provider, let url = request.url else {
      // A request after `tearDown`: fail it quietly instead of blaming the current test.
      client?.urlProtocol(self, didFailWithError: URLError(.cancelled))
      return
    }
    let script = provider(request)
    var headers = ["Content-Type": script.contentType]
    if let target = script.redirectTo {
      headers["Location"] = target.absoluteString
    }
    let response = HTTPURLResponse(
      url: url, statusCode: script.status, httpVersion: nil, headerFields: headers)!
    if let target = script.redirectTo {
      client?.urlProtocol(self, wasRedirectedTo: URLRequest(url: target), redirectResponse: response)
      return
    }
    client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
    for chunk in script.chunks {
      client?.urlProtocol(self, didLoad: chunk)
    }
    if script.finish {
      client?.urlProtocolDidFinishLoading(self)
    }
  }

  override func stopLoading() {
    Self.lock.lock()
    if startedGeneration == Self.generation { Self.stoppedHosts.append(request.url?.host ?? "") }
    Self.lock.unlock()
  }
}
