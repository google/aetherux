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
import os
import Network
import aether_client_core_shared

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

// MARK: - Wire format

/// One complete event from a `text/event-stream` response.
internal struct SseEvent: Equatable {
  /// The `event:` field, `"message"` when the server sent none (or an empty one).
  var name: String
  /// The `data:` lines joined with `"\n"`, or `nil` when the event carried no `data:` field at
  /// all. An event with a single empty `data:` line has `data == ""`; the distinction matters for
  /// reload requests, which are meaningful without a body.
  var data: String?
  /// The last `id:` field seen in this event, if any.
  var id: String?
  /// The `retry:` field in seconds, if the event carried a well-formed one.
  var retry: TimeInterval?
}

/// Incremental parser for the `text/event-stream` wire format
/// (https://html.spec.whatwg.org/multipage/server-sent-events.html#event-stream-interpretation).
///
/// Pure and queue-agnostic so it can be tested byte by byte; `SseClient` owns one per connection.
/// Lines end in `\n`, `\r\n` or a lone `\r` (a `\r` at the end of one chunk followed by `\n` at the
/// start of the next is a single terminator). Lines are split at the byte level, so a multibyte
/// UTF-8 sequence straddling two chunks is never decoded until it is complete. A single line that
/// is not valid UTF-8 is a server bug and is skipped without dropping the stream.
///
/// Memory is bounded on both axes: the unterminated tail of a line and the accumulated payload of
/// the event being built are each capped at `maxEventBytes`. An event that exceeds it is dropped
/// whole (the rest of it is discarded up to the next event boundary) and parsing resumes with the
/// next event, so one oversized push cannot grow the process without bound or kill the stream.
/// Each `feed` scans its input once and trims the consumed prefix once, so parsing is linear in
/// the bytes received rather than quadratic in the lines per chunk.
internal struct SseEventParser {
  /// Default cap on the tail of an unterminated line and on one event's payload: 1 MiB.
  static let defaultMaxEventBytes = 1 << 20

  let maxEventBytes: Int

  /// Most recent `id:` field value, updated as soon as the line is parsed (the spec sets the last
  /// event id per field, not per dispatched event). Sent back as `Last-Event-ID` on reconnects.
  private(set) var lastEventId: String?
  /// Most recent well-formed `retry:` value, in seconds.
  private(set) var retryInterval: TimeInterval?
  /// Events dropped because they exceeded `maxEventBytes`.
  private(set) var droppedEvents = 0
  /// Complete lines skipped because they were not valid UTF-8.
  private(set) var invalidLines = 0

  private var buffer = Data()
  /// Bytes at the front of `buffer` that a previous `feed` already scanned without finding a
  /// terminator. The next `feed` resumes after them, so a long line delivered in many small chunks
  /// is scanned once, not once per chunk.
  private var scannedTailBytes = 0
  /// The previous chunk ended in `\r`, so a `\n` at the start of the next one is not a new line.
  private var pendingCarriageReturn = false
  /// The current line already exceeded the cap; its remaining bytes are skipped up to the next
  /// terminator.
  private var discardingLine = false
  /// The event being built already exceeded the cap; everything up to the next boundary is
  /// dropped.
  private var discardingEvent = false

  private var eventName = "message"
  private var dataLines: [String] = []
  private var dataBytes = 0
  private var eventId: String?
  private var eventRetry: TimeInterval?

  init(maxEventBytes: Int = SseEventParser.defaultMaxEventBytes) {
    self.maxEventBytes = maxEventBytes
  }

  /// Forgets any partial line and partial event, e.g. when a new connection is opened.
  /// `lastEventId` and `retryInterval` survive: they describe the stream, not the connection.
  mutating func reset() {
    buffer.removeAll(keepingCapacity: false)
    scannedTailBytes = 0
    pendingCarriageReturn = false
    discardingLine = false
    discardingEvent = false
    resetEvent()
  }

  /// Consumes `chunk` and returns every event completed by it, in order.
  mutating func feed(_ chunk: Data) -> [SseEvent] {
    var events: [SseEvent] = []
    guard !chunk.isEmpty else { return events }
    buffer.append(chunk)

    let end = buffer.endIndex
    var lineStart = buffer.startIndex
    // Resume at the first byte of `chunk`; the tail before it holds no terminator.
    var cursor = buffer.index(buffer.startIndex, offsetBy: scannedTailBytes)
    if pendingCarriageReturn {
      // A pending `\r` means the previous line was terminated, so the tail is empty and `cursor`
      // is the first byte of the chunk.
      pendingCarriageReturn = false
      if buffer[cursor] == 0x0A {
        cursor = buffer.index(after: cursor)
        lineStart = cursor
      }
    }

    while cursor < end {
      let byte = buffer[cursor]
      guard byte == 0x0A || byte == 0x0D else {
        cursor = buffer.index(after: cursor)
        continue
      }
      let line = buffer[lineStart..<cursor]
      cursor = buffer.index(after: cursor)
      if byte == 0x0D {
        if cursor < end {
          if buffer[cursor] == 0x0A { cursor = buffer.index(after: cursor) }
        } else {
          pendingCarriageReturn = true
        }
      }
      lineStart = cursor
      if discardingLine {
        discardingLine = false
        continue
      }
      if let event = consume(line: line) { events.append(event) }
    }

    // Trim everything consumed in one go. Whatever is left is the unterminated tail of a line.
    buffer.removeSubrange(buffer.startIndex..<lineStart)
    scannedTailBytes = buffer.count
    if buffer.count > maxEventBytes {
      // One line longer than the whole event budget: drop what we have and everything up to its
      // terminator, and drop the event it belongs to.
      buffer.removeAll(keepingCapacity: false)
      scannedTailBytes = 0
      discardingLine = true
      markEventOversized()
    }
    return events
  }

  // MARK: Lines

  /// Interprets one complete line. Returns the finished event on an empty line.
  private mutating func consume(line: Data) -> SseEvent? {
    if line.isEmpty { return finishEvent() }
    if line.first == 0x3A { return nil }  // ":" comment / keep-alive
    guard let text = String(data: line, encoding: .utf8) else {
      invalidLines += 1
      return nil
    }
    let field: Substring
    var value: Substring
    if let colon = text.firstIndex(of: ":") {
      field = text[text.startIndex..<colon]
      value = text[text.index(after: colon)...]
      if value.hasPrefix(" ") { value = value.dropFirst() }
    } else {
      field = Substring(text)
      value = ""
    }
    switch field {
    case "event":
      eventName = value.isEmpty ? "message" : String(value)
    case "data":
      guard !discardingEvent else { return nil }
      dataBytes += value.utf8.count + 1
      if dataBytes > maxEventBytes {
        markEventOversized()
      } else {
        dataLines.append(String(value))
      }
    case "id":
      // A NUL makes the value unusable as a header; the spec ignores such ids.
      if !value.contains("\u{0}") {
        let id = String(value)
        eventId = id
        lastEventId = id
      }
    case "retry":
      if !value.isEmpty, value.allSatisfy({ $0.isASCII && $0.isNumber }),
        let millis = Double(value)
      {
        let seconds = millis / 1000.0
        eventRetry = seconds
        retryInterval = seconds
      }
    default:
      break  // Unknown fields are ignored per spec.
    }
    return nil
  }

  private mutating func markEventOversized() {
    if !discardingEvent {
      discardingEvent = true
      droppedEvents += 1
    }
    dataLines.removeAll(keepingCapacity: false)
  }

  private mutating func finishEvent() -> SseEvent? {
    defer { resetEvent() }
    if discardingEvent { return nil }
    let data = dataLines.isEmpty ? nil : dataLines.joined(separator: "\n")
    return SseEvent(name: eventName, data: data, id: eventId, retry: eventRetry)
  }

  private mutating func resetEvent() {
    eventName = "message"
    dataLines.removeAll(keepingCapacity: true)
    dataBytes = 0
    eventId = nil
    eventRetry = nil
    discardingEvent = false
  }
}

// MARK: - Client

/// Real-Time Server-Sent Events (SSE) Channel Client for iOS SwiftUI.
/// Subscribes to real-time server pushes across one or more channels (`subscribe(channels:)`)
/// or to the dev server's single-channel endpoint (`connect(channel:)`). Hosts observe raw
/// events through `onEvent` and reload requests through `onReloadRequested`.
///
/// All mutable state (`activeChannels`, the parser, the session/task and the reconnect
/// bookkeeping) is confined to `queue`. `URLSession` delegate callbacks are delivered on an
/// operation queue bound to `queue`, so parsing never races with subscribe/unsubscribe.
///
/// The session's delegate is a private proxy that holds the client weakly. `URLSession` retains
/// its delegate until it is invalidated, so with the client as the delegate the only code that
/// invalidates the session (`deinit`) could never run while a stream was open: a host that
/// dropped its last reference without calling `close()` leaked the socket and the reconnect loop
/// for the life of the process. With the proxy, dropping the client tears the stream down.
public final class SseClient: NSObject, @unchecked Sendable {
  /// Event names whose payload may carry state: an RFC 6902-style array under `state_delta` /
  /// `patch` / `operations`, or a `dynamic_state` object. The set is the one the web runtime hands
  /// to `handlePushMessage` (`plugins/sse.ts`) plus the legacy `state` name; the mapping itself is
  /// the Rust core's `aetherJsonStateUpdates(.pushMessage)`, shared with Android. The envelope is
  /// never merged, so a `connected` or `{"reload":true}` body yields no writes.
  private static let stateEventNames: Set<String> = [
    "message", "state", "state_delta", "tree_patches", "layout_response", "layout_update",
  ]
  /// Event name that carries a `visual_tree` payload.
  private static let layoutEventName = "layout"
  /// Event names that ask the host to re-fetch its layout; see `onReloadRequested`.
  ///
  /// Server contract (`server/src/handlers/subscribe.rs`, `file_watcher.rs`): `layout_update` is a
  /// global reload (a dist bundle, style or script changed, or a manual reload); `file_changed` is
  /// a source edit, which the server delivers only for the subscribed `route` (so it is passed);
  /// `resync_required` means the broadcast lagged and events were missed; `reconnect` is reserved.
  private static let reloadEventNames: Set<String> = [
    "layout_update", "file_changed", "reconnect", "resync_required",
  ]
  /// Cap on one event's payload and on an unterminated line; see `SseEventParser`.
  static let maxBufferBytes = SseEventParser.defaultMaxEventBytes
  static let minBackoff: TimeInterval = 1
  static let maxBackoff: TimeInterval = 30
  /// A connection that stays open this long has proven the server healthy even if it delivered
  /// no event yet (a quiet channel), so the next drop restarts the backoff ladder from the bottom.
  static let stableConnectionInterval: TimeInterval = 10

  private let baseUrl: URL
  private let subscribePath: String
  private let stateStore: ObservableStateStore
  private let onLayoutUpdate: ((Data) -> Void)?
  private let logger = RuntimeEnv.shared.logger

  private let queue = DispatchQueue(label: "com.google.aetherux.sse", qos: .userInitiated)
  private let delegateQueue: OperationQueue

  // Host hooks. Set from any thread, read on `queue`, invoked on the main queue.
  private let hookLock = NSLock()
  private var onEventHook: ((_ name: String, _ json: [String: Any]) -> Void)?
  private var onRawEventHook: (@Sendable (_ name: String, _ data: String) -> Void)?
  private var onReloadRequestedHook: (() -> Void)?
  private var onErrorHook: (@Sendable (String) -> Void)?
  private var onCloseHook: (@Sendable () -> Void)?
  private var clientVersionValue = SseClient.defaultClientVersion
  private var allowsPlainHTTPValue = false
  private var autoReconnectValue = true
  private var verbatimEndpointValue = false
  private var redirectPolicyValue: ScriptFetchPolicy?

  /// The client version of a build that wasn't stamped (native_views/README.md §5).
  public static let defaultClientVersion = "v1"

  /// The client version this build was stamped with (`client_version` in the
  /// scaffolder-generated `aether_network_config.json`). Sent as `X-Aether-Client-Version` and
  /// `client_version=`; the server resolves it through `client_versions.json` to the native view
  /// packages this build linked. Read when a stream opens.
  public var clientVersion: String {
    get {
      hookLock.lock()
      defer { hookLock.unlock() }
      return clientVersionValue
    }
    set {
      hookLock.lock()
      defer { hookLock.unlock() }
      clientVersionValue = newValue
    }
  }

  /// Lets this stream use plain `http://` outside dev mode. A developer host sets it for the
  /// streams of the apps it opens in sessions of their own: those are dev servers on the local
  /// network by definition, and must hot reload even when the host itself is a release build.
  /// Read when a stream opens.
  public var allowsPlainHTTP: Bool {
    get {
      hookLock.lock()
      defer { hookLock.unlock() }
      return allowsPlainHTTPValue
    }
    set {
      hookLock.lock()
      defer { hookLock.unlock() }
      allowsPlainHTTPValue = newValue
    }
  }

  /// Fired on the main queue for every event carrying a `data:` field (including plain text or
  /// non-object JSON), before `JSONSerialization`.
  public var onRawEvent: (@Sendable (_ name: String, _ data: String) -> Void)? {
    get {
      hookLock.lock()
      defer { hookLock.unlock() }
      return onRawEventHook
    }
    set {
      hookLock.lock()
      defer { hookLock.unlock() }
      onRawEventHook = newValue
    }
  }

  /// Fired on the main queue when a stream ends without scheduling a reconnect (e.g. EOF with
  /// `autoReconnect == false`). Not called when `close()` tears the stream down.
  public var onClose: (@Sendable () -> Void)? {
    get {
      hookLock.lock()
      defer { hookLock.unlock() }
      return onCloseHook
    }
    set {
      hookLock.lock()
      defer { hookLock.unlock() }
      onCloseHook = newValue
    }
  }

  /// Whether the client automatically reconnects on clean EOF or errors. Default true.
  public var autoReconnect: Bool {
    get {
      hookLock.lock()
      defer { hookLock.unlock() }
      return autoReconnectValue
    }
    set {
      hookLock.lock()
      defer { hookLock.unlock() }
      autoReconnectValue = newValue
    }
  }

  /// When true (with `connect(channel: nil)`), connect to `subscribePath` verbatim without
  /// appending Aether query parameters or applying implicit reload/state-delta handling.
  public var verbatimEndpoint: Bool {
    get {
      hookLock.lock()
      defer { hookLock.unlock() }
      return verbatimEndpointValue
    }
    set {
      hookLock.lock()
      defer { hookLock.unlock() }
      verbatimEndpointValue = newValue
    }
  }

  /// Optional per-hop redirect policy (mirrors script `http.fetch` enforcement).
  internal var redirectPolicy: ScriptFetchPolicy? {
    get {
      hookLock.lock()
      defer { hookLock.unlock() }
      return redirectPolicyValue
    }
    set {
      hookLock.lock()
      defer { hookLock.unlock() }
      redirectPolicyValue = newValue
    }
  }

  /// Fired on the main queue for every event whose `data:` payload parses as a JSON object, with
  /// the event name (`message` when the server sent none) and the parsed object. Runs in addition
  /// to the built-in `dynamic_state` / `visual_tree` handling, so hosts can layer their own
  /// protocol on the same stream instead of opening a second one.
  public var onEvent: ((_ name: String, _ json: [String: Any]) -> Void)? {
    get {
      hookLock.lock()
      defer { hookLock.unlock() }
      return onEventHook
    }
    set {
      hookLock.lock()
      defer { hookLock.unlock() }
      onEventHook = newValue
    }
  }

  /// Fired on the main queue when the server sends a `layout_update`, `file_changed`,
  /// `reconnect` or `resync_required` event, regardless of payload. Intended for dev live-reload:
  /// the host re-fetches its layout rather than interpreting the event body.
  public var onReloadRequested: (() -> Void)? {
    get {
      hookLock.lock()
      defer { hookLock.unlock() }
      return onReloadRequestedHook
    }
    set {
      hookLock.lock()
      defer { hookLock.unlock() }
      onReloadRequestedHook = newValue
    }
  }

  /// Fired on the main queue when a stream response is rejected or the connection fails.
  public var onError: (@Sendable (String) -> Void)? {
    get {
      hookLock.lock()
      defer { hookLock.unlock() }
      return onErrorHook
    }
    set {
      hookLock.lock()
      defer { hookLock.unlock() }
      onErrorHook = newValue
    }
  }

  // Everything below is only touched on `queue`.
  private var activeChannels = Set<String>()
  /// Set by `connect(channel:)`: subscribe with the singular `channel` query parameter (or none
  /// at all) instead of the multi-channel `channels=` list.
  private var singleChannelMode = false
  private var singleChannel: String?
  private var session: URLSession?
  private var task: URLSessionDataTask?
  private var authTask: Task<Void, Never>?
  private var streamGeneration: UInt64 = 0
  private var activeRedirectGuard: ScriptFetchRedirectGuard?
  private var parser = SseEventParser()
  private var isClosed = false
  private var reconnectAttempt = 0
  private var reconnectWorkItem: DispatchWorkItem?
  private var pendingStatePayloads: [String] = []
  private var pendingStateFlushItem: DispatchWorkItem?
  /// Guarded by `hookLock` (read from the main queue and written by `close()`).
  private var isClosedFlag = false
  private var hadConnectionError = false
  private var wasPathSatisfied: Bool? = nil
  private var pathMonitor: NWPathMonitor?
  private var foregroundObserver: NSObjectProtocol?
  /// True when the connection has failed at least once before opening or since last opening, so
  /// a host (`ContentView`) can distinguish a recovery after an initial offline boot (`-1004`)
  /// from an ordinary initial connection.
  public var didRecoverFromError: Bool {
    hookLock.lock()
    defer { hookLock.unlock() }
    return _didRecoverFromError
  }
  private var _didRecoverFromError = false
  /// Set when `didReceive response:` rejected the current response (non-2xx or not an event
  /// stream). The resulting `didCompleteWithError` arrives as a cancellation, which must then be
  /// treated as a failure that schedules a reconnect, not as a caller-initiated stop.
  private var rejectedCurrentResponse = false
  private var rejectedRedirectError: String?
  private var stopReconnectForCurrentResponse = false
  private var sawHttpsInCurrentStream = false
  /// When the current response was accepted, and how many events it has delivered: together they
  /// decide whether the connection "proved itself" (see `stableConnectionInterval`).
  private var streamOpenedAt: TimeInterval?
  private var eventsOnCurrentStream = 0

  /// Default frame-coalescing window for consecutive SSE state payloads (~1 VSync at 60 Hz).
  internal static let defaultCoalesceInterval: TimeInterval = 1.0 / 60.0

  /// State-payload keys recognized by Rust `apply_push_messages_json`.
  private static let statePayloadKeys = [
    "state_delta", "stateDelta", "patch", "operations", "dynamic_state",
    "tree_patches_proto", "treePatchesProto",
  ]

  /// Base of the backoff ladder. Production uses `minBackoff`; tests inject a small value so the
  /// whole ladder runs in milliseconds.
  private let backoffBase: TimeInterval

  /// Coalescing window before dispatching buffered SSE state payloads to the main queue.
  private let coalesceInterval: TimeInterval

  /// Base configuration for the stream's `URLSession`. Timeouts are applied on top of it when a
  /// stream is opened. Injected by tests to install a `URLProtocol` stub.
  private let sessionConfiguration: URLSessionConfiguration

  public convenience init(
    baseUrl: URL,
    stateStore: ObservableStateStore,
    onLayoutUpdate: ((Data) -> Void)? = nil,
    sessionConfiguration: URLSessionConfiguration = .default,
    subscribePath: String = "/_aether/api/v1/subscribe"
  ) {
    self.init(
      baseUrl: baseUrl, stateStore: stateStore, onLayoutUpdate: onLayoutUpdate,
      sessionConfiguration: sessionConfiguration, backoffBase: SseClient.minBackoff,
      subscribePath: subscribePath)
  }

  internal init(
    baseUrl: URL,
    stateStore: ObservableStateStore,
    onLayoutUpdate: ((Data) -> Void)?,
    sessionConfiguration: URLSessionConfiguration,
    backoffBase: TimeInterval,
    coalesceInterval: TimeInterval = SseClient.defaultCoalesceInterval,
    subscribePath: String = "/_aether/api/v1/subscribe"
  ) {
    self.baseUrl = baseUrl
    self.subscribePath = subscribePath
    self.stateStore = stateStore
    self.onLayoutUpdate = onLayoutUpdate
    self.sessionConfiguration = sessionConfiguration
    self.backoffBase = max(0.001, backoffBase)
    self.coalesceInterval = max(0, coalesceInterval)
    let dq = OperationQueue()
    dq.maxConcurrentOperationCount = 1
    dq.underlyingQueue = queue
    self.delegateQueue = dq
    super.init()
    installRecoveryMonitors()
  }

  /// Watches app foregrounding and network path updates so a stream parked in a 30s backoff
  /// (for instance, while an SSH tunnel or local dev server is being started) wakes and retries
  /// immediately as soon as the user switches back to the Simulator or connectivity changes.
  private func installRecoveryMonitors() {
    #if canImport(UIKit)
      let notifName: Notification.Name? = UIApplication.willEnterForegroundNotification
    #elseif canImport(AppKit)
      let notifName: Notification.Name? = NSApplication.willBecomeActiveNotification
    #else
      let notifName: Notification.Name? = nil
    #endif
    if let notifName {
      foregroundObserver = NotificationCenter.default.addObserver(
        forName: notifName, object: nil, queue: nil
      ) { [weak self] _ in
        self?.retryPendingReconnectNow()
      }
    }
    let monitor = NWPathMonitor()
    monitor.pathUpdateHandler = { [weak self] path in
      self?.handlePathUpdateLocked(isSatisfied: path.status == .satisfied)
    }
    monitor.start(queue: queue)
    pathMonitor = monitor
  }

  private func handlePathUpdateLocked(isSatisfied: Bool) {
    if wasPathSatisfied == false && isSatisfied {
      retryPendingReconnectNow()
    }
    wasPathSatisfied = isSatisfied
  }

  /// Immediately triggers a reconnect if one is currently waiting on a backoff timer.
  public func retryPendingReconnectNow() {
    queue.async { [weak self] in
      guard let self = self, !self.isClosed, self.autoReconnect, self.hasSubscriptionLocked else {
        return
      }
      guard self.reconnectWorkItem != nil else { return }
      self.reconnectWorkItem?.cancel()
      self.reconnectWorkItem = nil
      self.reconnectAttempt = 0
      self.restartStreamLocked(resetStreamPosition: false)
    }
  }

  // MARK: - Public API

  /// Adds `channels` to the subscription and (re)opens the stream. A no-op when every channel is
  /// already subscribed and the stream is live or a reconnect is pending, so a view that
  /// re-subscribes on every appearance does not tear down a healthy connection.
  public func subscribe(channels: [String]) {
    guard !channels.isEmpty else { return }
    queue.async { [weak self] in
      guard let self = self, !self.isClosed else { return }
      let resolved = channels.map { self.interpolateChannel($0) }.filter { !$0.isEmpty }
      guard !resolved.isEmpty else { return }
      let requested = Set(resolved)
      if !self.singleChannelMode, requested.isSubset(of: self.activeChannels),
        self.isStreamingOrPendingLocked
      {
        return
      }
      let endpointChanged = self.singleChannelMode || !requested.isSubset(of: self.activeChannels)
      self.singleChannelMode = false
      self.singleChannel = nil
      self.activeChannels.formUnion(requested)
      self.reconnectAttempt = 0
      self.restartStreamLocked(resetStreamPosition: endpointChanged)
    }
  }

  /// Opens the stream against the dev server's single-channel endpoint. When `channel` is nil
  /// the `channel` query parameter is omitted entirely and the server applies its default
  /// (`development`). Calling this replaces any `subscribe(channels:)` subscription. A no-op when
  /// already connected (or reconnecting) to the same channel.
  public func connect(channel: String? = nil) {
    queue.async { [weak self] in
      guard let self = self, !self.isClosed else { return }
      let resolvedChannel = channel.map { self.interpolateChannel($0) }
      if self.singleChannelMode, self.singleChannel == resolvedChannel,
        self.isStreamingOrPendingLocked
      {
        return
      }
      let endpointChanged = !self.singleChannelMode || self.singleChannel != resolvedChannel
      self.activeChannels.removeAll()
      self.singleChannelMode = true
      self.singleChannel = resolvedChannel
      self.reconnectAttempt = 0
      self.restartStreamLocked(resetStreamPosition: endpointChanged)
    }
  }

  /// Removes `channels` from the subscription; a no-op when none of them was subscribed.
  public func unsubscribe(channels: [String]) {
    queue.async { [weak self] in
      guard let self = self, !self.isClosed else { return }
      let resolved = Set(channels.map { self.interpolateChannel($0) }).union(channels)
      guard !self.activeChannels.isDisjoint(with: resolved) else { return }
      self.activeChannels.subtract(resolved)
      if !self.hasSubscriptionLocked {
        self.tearDownConnectionLocked()
      } else {
        self.reconnectAttempt = 0
        self.restartStreamLocked(resetStreamPosition: true)
      }
    }
  }

  private var isClosedThreadSafe: Bool {
    hookLock.lock()
    defer { hookLock.unlock() }
    return isClosedFlag
  }

  public func close() {
    hookLock.lock()
    isClosedFlag = true
    hookLock.unlock()
    queue.async { [weak self] in
      guard let self = self else { return }
      self.isClosed = true
      self.pendingStateFlushItem?.cancel()
      self.pendingStateFlushItem = nil
      self.pendingStatePayloads.removeAll()
      self.pathMonitor?.cancel()
      self.pathMonitor = nil
      if let obs = self.foregroundObserver {
        NotificationCenter.default.removeObserver(obs)
        self.foregroundObserver = nil
      }
      self.activeChannels.removeAll()
      self.singleChannelMode = false
      self.singleChannel = nil
      self.tearDownConnectionLocked()
    }
  }

  deinit {
    // Reachable while a stream is open because the session only retains the proxy. Nothing else
    // references `self` any more (the proxy and the work item hold it weakly), so the
    // queue-confined state can be torn down from here directly.
    pathMonitor?.cancel()
    if let obs = foregroundObserver {
      NotificationCenter.default.removeObserver(obs)
    }
    reconnectWorkItem?.cancel()
    pendingStateFlushItem?.cancel()
    authTask?.cancel()
    task?.cancel()
    session?.invalidateAndCancel()
  }

  // MARK: - Test seams

  /// Reconnect bookkeeping, read on `queue`. Internal for tests; never call from `queue` itself.
  internal struct DebugSnapshot: Equatable {
    var reconnectAttempt: Int
    var retryBase: TimeInterval?
    var lastEventId: String?
    var isStreaming: Bool
    var isReconnectPending: Bool
  }

  internal func debugSnapshot() -> DebugSnapshot {
    queue.sync {
      DebugSnapshot(
        reconnectAttempt: reconnectAttempt,
        retryBase: parser.retryInterval,
        lastEventId: parser.lastEventId,
        isStreaming: task != nil,
        isReconnectPending: reconnectWorkItem != nil)
    }
  }

  // MARK: - Connection lifecycle (queue-confined)

  private var hasSubscriptionLocked: Bool {
    singleChannelMode || !activeChannels.isEmpty
  }

  private var isStreamingOrPendingLocked: Bool {
    authTask != nil || task != nil || reconnectWorkItem != nil
  }

  private func tearDownConnectionLocked() {
    streamGeneration &+= 1
    authTask?.cancel()
    authTask = nil
    reconnectWorkItem?.cancel()
    reconnectWorkItem = nil
    task?.cancel()
    task = nil
    session?.invalidateAndCancel()
    session = nil
    activeRedirectGuard = nil
    streamOpenedAt = nil
    eventsOnCurrentStream = 0
    parser.reset()
  }

  private func isSchemeAllowed(_ url: URL) -> Bool {
    switch url.scheme?.lowercased() {
    case "https":
      return true
    case "http":
      return RuntimeEnv.shared.isDevMode || allowsPlainHTTP
    default:
      return false
    }
  }

  private func interpolateChannel(_ raw: String) -> String {
    guard raw.contains("${") else { return raw }
    var out = ""
    var rest = raw[...]
    while let openRange = rest.range(of: "${") {
      out.append(contentsOf: rest[..<openRange.lowerBound])
      let afterOpen = rest[openRange.upperBound...]
      guard let closeRange = afterOpen.range(of: "}") else {
        out.append(contentsOf: rest[openRange.lowerBound...])
        rest = rest[rest.endIndex...]
        break
      }
      let key = String(afterOpen[..<closeRange.lowerBound]).trimmingCharacters(
        in: .whitespacesAndNewlines)
      if let resolved = stateStore.getState(key: key), !resolved.isEmpty {
        out.append(resolved)
      } else {
        out.append("${\(key)}")
      }
      rest = afterOpen[closeRange.upperBound...]
    }
    out.append(contentsOf: rest)
    return out
  }

  /// Opens a fresh connection for the current subscription.
  ///
  /// `resetStreamPosition` forgets the `Last-Event-ID` / `retry:` learned so far; it is set when
  /// the subscription (and therefore the endpoint) changed and cleared for a reconnect of the
  /// same stream, where the id lets the server resume where the client left off.
  private func emitErrorIfNotClosed(_ message: String) {
    guard !isClosedThreadSafe, let hook = onError else { return }
    DispatchQueue.main.async { [weak self] in
      guard let self, !self.isClosedThreadSafe else { return }
      hook(message)
    }
  }

  private func emitCloseIfNotClosed() {
    guard !isClosedThreadSafe, let hook = onClose else { return }
    DispatchQueue.main.async { [weak self] in
      guard let self, !self.isClosedThreadSafe else { return }
      hook()
    }
  }

  private func restartStreamLocked(resetStreamPosition: Bool) {
    // Invalidate any previous session before creating a new one so its delegate reference and
    // sockets are released instead of leaking.
    tearDownConnectionLocked()
    if resetStreamPosition {
      parser = SseEventParser()
    }

    guard hasSubscriptionLocked else { return }
    guard isSchemeAllowed(baseUrl) else {
      let scheme = self.baseUrl.scheme ?? "<none>"
      logger.error(
        "SseClient refusing to connect: scheme of \(scheme, privacy: .public) is not permitted"
      )
      emitErrorIfNotClosed("SecurityError: scheme of \(scheme) is not permitted")
      if !autoReconnect { emitCloseIfNotClosed() }
      return
    }

    let cleanPath = subscribePath.trimmingCharacters(in: .whitespacesAndNewlines)
    let rawPath = cleanPath.isEmpty ? "_aether/api/v1/subscribe" : cleanPath
    let qIndex = rawPath.firstIndex(of: "?")
    let isVerbatim = verbatimEndpoint && singleChannelMode && singleChannel == nil
    let url: URL
    if isVerbatim {
      let normalized = rawPath.hasPrefix("/") ? rawPath : "/\(rawPath)"
      let cleanBase = baseUrl.absoluteString.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
      guard let verbatimUrl = URL(string: cleanBase + normalized) else {
        emitErrorIfNotClosed("Invalid SSE endpoint URL")
        if !autoReconnect { emitCloseIfNotClosed() }
        return
      }
      url = verbatimUrl
    } else {
      let pathPart = String(qIndex.map { rawPath[..<$0] } ?? rawPath[...])
        .trimmingCharacters(in: CharacterSet(charactersIn: "/"))
      let queryPart = qIndex.map { String(rawPath[rawPath.index(after: $0)...]) }
      let baseWithPath = pathPart.isEmpty ? baseUrl : baseUrl.appendingPathComponent(pathPart)
      let targetUrl: URL
      if let queryPart, !queryPart.isEmpty,
        let withQuery = URL(string: baseWithPath.absoluteString + "?" + queryPart)
      {
        targetUrl = withQuery
      } else {
        targetUrl = baseWithPath
      }
      var components = URLComponents(url: targetUrl, resolvingAgainstBaseURL: true)
      var queryItems: [URLQueryItem] = components?.queryItems ?? []
      if singleChannelMode {
        if let channel = singleChannel.map({ interpolateChannel($0) }) {
          queryItems.append(URLQueryItem(name: "channel", value: channel))
        }
      } else {
        let resolvedChannels = activeChannels.map { interpolateChannel($0) }.sorted()
        queryItems.append(
          URLQueryItem(name: "channels", value: resolvedChannels.joined(separator: ",")))
      }
      queryItems.append(URLQueryItem(name: "platform", value: PlatformShim.currentName))
      queryItems.append(URLQueryItem(name: "client_version", value: clientVersion))
      // The server scopes `file_changed` to the subscribed route; without one, every source edit
      // in the project asks this screen to reload. Prefer the canvas's active route trust, falling
      // back to `sys.active_route` when no canvas route is registered.
      let trustRoute = RouteTrustRegistry.shared.trust(for: stateStore.core).currentRoute
      let subscribedRoute =
        !trustRoute.isEmpty ? trustRoute : stateStore.getState(key: "sys.active_route")
      if let route = subscribedRoute, !route.isEmpty {
        queryItems.append(URLQueryItem(name: "route", value: route))
      }
      components?.queryItems = queryItems
      guard let builtUrl = components?.url else {
        emitErrorIfNotClosed("Invalid SSE endpoint URL")
        if !autoReconnect { emitCloseIfNotClosed() }
        return
      }
      url = builtUrl
    }

    let effectiveTrust = effectiveTrustForAuth()
    let needsAuth = Auth.shared.kind(for: .resource, url: url, trust: effectiveTrust) != nil
    if !needsAuth {
      openStreamTaskLocked(url: url, isVerbatim: isVerbatim, extraHeaders: [:])
      return
    }

    let gen = streamGeneration
    let configCopy = (sessionConfiguration.copy() as? URLSessionConfiguration) ?? .default
    let tokenDelegate = TokenRedirectDelegate(
      initialHttps: url.scheme?.lowercased() == "https",
      redirectPolicy: redirectPolicy)
    let tokenSession = URLSession(
      configuration: configCopy, delegate: tokenDelegate, delegateQueue: nil)
    let channelList: [String]
    if singleChannelMode {
      channelList = singleChannel.map { [interpolateChannel($0)] } ?? []
    } else {
      channelList = activeChannels.map { interpolateChannel($0) }.sorted()
    }
    let useTokenEndpoint = !isVerbatim && Self.subscribeTokenURL(from: url) != nil

    authTask = Task { [weak self] in
      defer { tokenSession.finishTasksAndInvalidate() }
      do {
        if useTokenEndpoint, let tokenURL = Self.subscribeTokenURL(from: url) {
          var tokenReq = URLRequest(url: tokenURL)
          tokenReq.httpMethod = "POST"
          tokenReq.setValue("application/json", forHTTPHeaderField: "Accept")
          tokenReq.setValue("application/json", forHTTPHeaderField: "Content-Type")
          tokenReq.setValue(PlatformShim.currentName, forHTTPHeaderField: "X-Aether-Platform")
          tokenReq.setValue(self?.clientVersion ?? "1.0.0", forHTTPHeaderField: "X-Aether-Client-Version")
          tokenReq.httpBody = try? JSONSerialization.data(withJSONObject: ["channels": channelList])
          tokenReq.timeoutInterval = 30
          let (data, response) = try await Auth.shared.data(
            for: tokenReq, kind: .resource, trust: effectiveTrust
          ) { req in
            try await tokenSession.data(for: req)
          }
          guard !Task.isCancelled else {
            tokenSession.invalidateAndCancel()
            return
          }
          let status = (response as? HTTPURLResponse)?.statusCode ?? 0
          if status == 200 {
            let parsed = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
            let tok = (parsed?["token"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            let headers = tok.isEmpty ? [:] : ["X-Aether-Subscribe-Token": tok]
            self?.finishAuthAndOpenStream(
              generation: gen, url: url, isVerbatim: isVerbatim, extraHeaders: headers)
            return
          }
          if status == 404 || status == 405 || status == 501 {
            let attached = await Auth.shared.attach(.resource, url: url, trust: effectiveTrust)
            guard !Task.isCancelled else { return }
            self?.finishAuthAndOpenStream(
              generation: gen, url: url, isVerbatim: isVerbatim,
              extraHeaders: attached?.credential.headers ?? [:])
            return
          }
          let permanent = (status == 400 || status == 401 || status == 403)
          self?.handleAuthFailure(
            generation: gen,
            message: "SSE subscribe token rejected with HTTP \(status)",
            permanent: permanent)
          return
        }

        let attached = await Auth.shared.attach(.resource, url: url, trust: effectiveTrust)
        guard !Task.isCancelled else { return }
        self?.finishAuthAndOpenStream(
          generation: gen, url: url, isVerbatim: isVerbatim,
          extraHeaders: attached?.credential.headers ?? [:])
      } catch is CancellationError {
        tokenSession.invalidateAndCancel()
        return
      } catch {
        guard !Task.isCancelled else {
          tokenSession.invalidateAndCancel()
          return
        }
        let msg = error.localizedDescription
        let permanent = msg.hasPrefix("SecurityError:")
        self?.handleAuthFailure(generation: gen, message: msg, permanent: permanent)
      }
    }
  }

  private func effectiveTrustForAuth() -> RouteTrust {
    let registered = RouteTrustRegistry.shared.trust(for: stateStore.core)
    if McpAppGuestRegistry.shared.isGuest(stateStore.core) {
      return RouteTrust(isTrusted: false, allowedRpc: [], currentRoute: registered.currentRoute)
    }
    return registered
  }

  private static func subscribeTokenURL(from streamURL: URL) -> URL? {
    guard var comps = URLComponents(url: streamURL, resolvingAgainstBaseURL: true),
      comps.path.hasSuffix("/subscribe")
    else { return nil }
    comps.path += "/token"
    comps.query = nil
    comps.fragment = nil
    return comps.url
  }

  private func finishAuthAndOpenStream(
    generation: UInt64, url: URL, isVerbatim: Bool, extraHeaders: [String: String]
  ) {
    queue.async { [weak self] in
      guard let self = self, !self.isClosed, self.streamGeneration == generation else { return }
      self.authTask = nil
      self.openStreamTaskLocked(url: url, isVerbatim: isVerbatim, extraHeaders: extraHeaders)
    }
  }

  private func handleAuthFailure(generation: UInt64, message: String, permanent: Bool) {
    queue.async { [weak self] in
      guard let self = self, !self.isClosed, self.streamGeneration == generation else { return }
      self.authTask = nil
      self.hadConnectionError = true
      self.emitErrorIfNotClosed(message)
      if self.autoReconnect && !permanent {
        self.scheduleReconnectLocked()
      } else {
        self.emitCloseIfNotClosed()
      }
    }
  }

  private func openStreamTaskLocked(
    url: URL, isVerbatim: Bool, extraHeaders: [String: String]
  ) {
    var request = URLRequest(url: url)
    request.setValue("text/event-stream", forHTTPHeaderField: "Accept")
    request.setValue("no-cache", forHTTPHeaderField: "Cache-Control")
    if !isVerbatim {
      request.setValue(PlatformShim.currentName, forHTTPHeaderField: "X-Aether-Platform")
      request.setValue(clientVersion, forHTTPHeaderField: "X-Aether-Client-Version")
    }
    if let lastEventId = parser.lastEventId, !lastEventId.isEmpty {
      request.setValue(lastEventId, forHTTPHeaderField: "Last-Event-ID")
    }
    for (name, value) in extraHeaders {
      request.setValue(value, forHTTPHeaderField: name)
    }
    request.timeoutInterval = 60

    // Copy so the caller-provided configuration is never mutated behind their back.
    let config = (sessionConfiguration.copy() as? URLSessionConfiguration) ?? .default
    config.timeoutIntervalForRequest = 60
    config.timeoutIntervalForResource = 3600
    rejectedCurrentResponse = false
    rejectedRedirectError = nil
    stopReconnectForCurrentResponse = false
    sawHttpsInCurrentStream = (url.scheme?.lowercased() == "https")
    activeRedirectGuard = redirectPolicy.map { ScriptFetchRedirectGuard(policy: $0) }
    let proxy = SessionDelegateProxy(client: self)
    let newSession = URLSession(
      configuration: config, delegate: proxy, delegateQueue: delegateQueue)
    session = newSession
    task = newSession.dataTask(with: request)
    task?.resume()
  }

  /// Delay before reconnect number `attempt` (0-based): exponential backoff on top of the
  /// server's `retry:` hint (or `base` when it sent none), scaled by `jitter` and capped at
  /// `maxBackoff`. The hint is a base rather than a fixed delay so a server that asks for a short
  /// retry and keeps failing still backs off; a hint below `base` is raised to it. Pure so the
  /// ladder can be tested without a clock.
  static func reconnectDelay(
    base: TimeInterval, retryHint: TimeInterval?, attempt: Int, jitter: Double
  ) -> TimeInterval {
    let floor = min(maxBackoff, max(base, retryHint ?? base))
    let exponential = floor * pow(2.0, Double(min(max(attempt, 0), 16)))
    return min(maxBackoff, exponential * jitter)
  }

  private func scheduleReconnectLocked() {
    guard !isClosed, autoReconnect, hasSubscriptionLocked, reconnectWorkItem == nil else { return }
    // Up to 50% additive jitter so clients that lost the same server do not reconnect in lockstep.
    let delay = Self.reconnectDelay(
      base: backoffBase, retryHint: parser.retryInterval, attempt: reconnectAttempt,
      jitter: Double.random(in: 1.0...1.5))
    reconnectAttempt = min(reconnectAttempt + 1, 16)

    let item = DispatchWorkItem { [weak self] in
      guard let self = self else { return }
      self.reconnectWorkItem = nil
      guard !self.isClosed else { return }
      self.restartStreamLocked(resetStreamPosition: false)
    }
    reconnectWorkItem = item
    logger.debug("SseClient reconnecting in \(delay, format: .fixed(precision: 1))s")
    queue.asyncAfter(deadline: .now() + delay, execute: item)
  }

  // MARK: - Stream callbacks (delivered on `queue` through `SessionDelegateProxy`)

  fileprivate func streamWillRedirect(
    session: URLSession,
    task: URLSessionTask,
    response: HTTPURLResponse,
    newRequest request: URLRequest,
    completionHandler: @escaping (URLRequest?) -> Void
  ) {
    guard session === self.session else {
      completionHandler(nil)
      return
    }
    func rejectRedirect(_ reason: String) {
      hadConnectionError = true
      rejectedRedirectError = nil
      rejectedCurrentResponse = false
      stopReconnectForCurrentResponse = true
      sawHttpsInCurrentStream = false
      streamOpenedAt = nil
      eventsOnCurrentStream = 0
      activeRedirectGuard = nil
      reconnectWorkItem?.cancel()
      reconnectWorkItem = nil
      let oldTask = self.task
      let oldSession = self.session
      self.task = nil
      self.session = nil
      parser.reset()
      logger.error("SseClient blocked redirect: \(reason, privacy: .public)")
      emitErrorIfNotClosed(reason)
      emitCloseIfNotClosed()
      completionHandler(nil)
      oldTask?.cancel()
      oldSession?.invalidateAndCancel()
    }
    if response.url?.scheme?.lowercased() == "https" {
      sawHttpsInCurrentStream = true
    }
    guard let target = request.url, let targetScheme = target.scheme?.lowercased() else {
      rejectRedirect("SecurityError: Redirect target URL is invalid")
      return
    }
    if let guardObj = activeRedirectGuard {
      guard var policy = guardObj.policy else {
        rejectRedirect("SecurityError: Redirect blocked: SSE task carries no policy")
        return
      }
      if sawHttpsInCurrentStream { policy.initialScheme = "https" }
      if policy.isMcpGuest {
        rejectRedirect("SecurityError: SSE redirect is blocked for MCP App guests")
        return
      }
      if let reason = policy.denialReason(for: target) {
        rejectRedirect(reason)
        return
      }
      if targetScheme == "https" { sawHttpsInCurrentStream = true }
      guardObj.urlSession(
        session, task: task, willPerformHTTPRedirection: response, newRequest: request,
        completionHandler: completionHandler)
      return
    }
    if !NormalizedRoute.webSchemes.contains(targetScheme) {
      rejectRedirect("SecurityError: Only http(s) URLs may be subscribed to")
      return
    }
    if sawHttpsInCurrentStream && targetScheme != "https" {
      rejectRedirect("SecurityError: Redirect from https to http is not allowed")
      return
    }
    if targetScheme == "https" { sawHttpsInCurrentStream = true }
    var mutableRequest = request
    if let sourceURL = response.url ?? task.currentRequest?.url ?? task.originalRequest?.url,
      !sameHttpOrigin(sourceURL, target),
      let fields = mutableRequest.allHTTPHeaderFields
    {
      for key in fields.keys
      where crossOriginStrippedHeaders.contains(
        key.trimmingCharacters(in: .whitespacesAndNewlines).lowercased())
      {
        mutableRequest.setValue(nil, forHTTPHeaderField: key)
      }
    }
    completionHandler(mutableRequest)
  }

  /// Accepts only a 2xx `text/event-stream` response. Anything else (a 5xx from a restarting dev
  /// server, a 401/403, a captive-portal or proxy login page served as 200 `text/html`) is
  /// cancelled before a single byte reaches the line parser. Permanent 4xx (400/401/403/404) and
  /// denied redirects stop without reconnecting; transient errors retry when `autoReconnect` is true.
  fileprivate func streamDidReceive(
    session: URLSession, response: URLResponse,
    completionHandler: @escaping (URLSession.ResponseDisposition) -> Void
  ) {
    guard session === self.session else {
      completionHandler(.cancel)
      return
    }
    if let http = response as? HTTPURLResponse {
      guard (200..<300).contains(http.statusCode) else {
        let code = http.statusCode
        rejectedCurrentResponse = true
        let message: String
        if let redirectErr = rejectedRedirectError {
          rejectedRedirectError = nil
          stopReconnectForCurrentResponse = true
          message = redirectErr
        } else {
          if code == 400 || code == 401 || code == 403 || code == 404 {
            stopReconnectForCurrentResponse = true
          }
          message = "SSE subscribe rejected with HTTP \(code)"
        }
        logger.error("SseClient rejected stream: \(message, privacy: .public)")
        emitErrorIfNotClosed(message)
        completionHandler(.cancel)
        return
      }
      if let contentType = http.value(forHTTPHeaderField: "Content-Type"),
        !contentType.lowercased().hasPrefix("text/event-stream")
      {
        logger.error(
          "SseClient rejected stream: Content-Type \(contentType, privacy: .public) is not text/event-stream"
        )
        rejectedCurrentResponse = true
        emitErrorIfNotClosed(
          "SSE subscribe rejected: Content-Type \(contentType) is not text/event-stream")
        completionHandler(.cancel)
        return
      }
    }
    // A 2xx alone does not reset the backoff ladder: a server that answers 200 and closes at once
    // would otherwise be hammered at the minimum interval forever. The connection has to prove
    // itself first (an event, or staying open); see `streamDidComplete`.
    streamOpenedAt = Date().timeIntervalSince1970
    eventsOnCurrentStream = 0
    if hadConnectionError {
      hookLock.lock()
      _didRecoverFromError = true
      hookLock.unlock()
    }
    completionHandler(.allow)
  }

  fileprivate func streamDidReceive(session: URLSession, data: Data) {
    guard session === self.session else { return }
    let dropped = parser.droppedEvents
    let events = parser.feed(data)
    if parser.droppedEvents != dropped {
      logger.error(
        "SseClient dropped an event larger than \(Self.maxBufferBytes) bytes; the stream continues"
      )
    }
    for event in events {
      eventsOnCurrentStream += 1
      dispatch(event)
    }
  }

  fileprivate func streamDidComplete(session: URLSession, task: URLSessionTask, error: Error?) {
    guard session === self.session, task === self.task else { return }
    let wasRejected = rejectedCurrentResponse
    let pendingRedirectErr = rejectedRedirectError
    let stopReconnect = stopReconnectForCurrentResponse
    rejectedCurrentResponse = false
    rejectedRedirectError = nil
    stopReconnectForCurrentResponse = false
    sawHttpsInCurrentStream = false
    if let pendingRedirectErr {
      hadConnectionError = true
      emitErrorIfNotClosed(pendingRedirectErr)
    } else if !wasRejected, !stopReconnect, let error = error as NSError?,
      error.domain == NSURLErrorDomain, error.code == NSURLErrorCancelled
    {
      return
    } else if wasRejected {
      hadConnectionError = true
      logger.info("SseClient stream rejected")
    } else if let error = error {
      hadConnectionError = true
      let message = error.localizedDescription
      logger.info("SseClient stream ended with error: \(message, privacy: .public)")
      emitErrorIfNotClosed(message)
    } else {
      logger.info("SseClient stream ended")
    }
    if let openedAt = streamOpenedAt {
      let lifetime = Date().timeIntervalSince1970 - openedAt
      if eventsOnCurrentStream > 0 || lifetime >= Self.stableConnectionInterval {
        reconnectAttempt = 0
      }
    }
    streamOpenedAt = nil
    eventsOnCurrentStream = 0
    self.task = nil
    parser.reset()
    if autoReconnect && !stopReconnect {
      scheduleReconnectLocked()
    } else {
      activeRedirectGuard = nil
      self.session?.invalidateAndCancel()
      self.session = nil
      emitCloseIfNotClosed()
    }
  }

  // MARK: - Event handling (queue-confined)

  private func dispatch(_ event: SseEvent) {
    // Reload requests are meaningful without a body, so they are dispatched before the
    // data-bearing path, which needs at least one `data:` line. Flush any previously buffered
    // state payloads first so they land strictly before the reload callback.
    if !verbatimEndpoint, Self.reloadEventNames.contains(event.name), let hook = onReloadRequested {
      flushPendingStateLocked()
      DispatchQueue.main.async { hook() }
    }
    guard let payload = event.data else { return }
    handleEvent(event: event.name, dataString: payload)
  }

  private func enqueueStatePayloadLocked(_ dataString: String) {
    guard !isClosed else { return }
    pendingStatePayloads.append(dataString)
    if coalesceInterval <= 0 {
      flushPendingStateLocked()
      return
    }
    guard pendingStateFlushItem == nil else { return }
    let item = DispatchWorkItem { [weak self] in
      self?.flushPendingStateLocked()
    }
    pendingStateFlushItem = item
    queue.asyncAfter(deadline: .now() + coalesceInterval, execute: item)
  }

  private func flushPendingStateLocked() {
    pendingStateFlushItem?.cancel()
    pendingStateFlushItem = nil
    guard !isClosed, !pendingStatePayloads.isEmpty else {
      pendingStatePayloads.removeAll()
      return
    }
    let batch = pendingStatePayloads
    pendingStatePayloads.removeAll(keepingCapacity: true)
    let core = stateStore.core
    DispatchQueue.main.async { [weak self] in
      guard let self, !self.isClosedThreadSafe else { return }
      // Trust is the canvas' registration for this store and fails closed to an untrusted
      // route, so a stream that outlives its screen, or one opened before the canvas
      // appeared, can only write inside the sandbox.
      let trust = RouteTrustRegistry.shared.trust(for: core)
      _ = try? core.applyPushMessagesJson(bodies: batch, isTrusted: trust.isTrusted)
    }
  }

  private func handleEvent(event: String, dataString: String) {
    if let rawHook = onRawEvent {
      DispatchQueue.main.async { rawHook(event, dataString) }
    }
    if verbatimEndpoint { return }
    guard let data = dataString.data(using: .utf8) else { return }
    let json: [String: Any]
    do {
      guard let parsed = try JSONSerialization.jsonObject(with: data) as? [String: Any] else {
        return
      }
      json = parsed
    } catch {
      logger.error(
        "SseClient failed to parse JSON event: \(error.localizedDescription, privacy: .public)")
      return
    }

    if let hook = onEvent {
      nonisolated(unsafe) let transferredJson = json
      DispatchQueue.main.async { hook(event, transferredJson) }
    }

    if Self.stateEventNames.contains(event) {
      let hasStatePayload = Self.statePayloadKeys.contains { json[$0] != nil }
      if hasStatePayload {
        enqueueStatePayloadLocked(dataString)
      }
    }

    if event == Self.layoutEventName, let visualTree = json["visual_tree"] as? String {
      // The visual tree is a serialized protobuf and is transported as base64. Fall back to the
      // raw UTF-8 bytes only if the payload is not valid base64.
      let treeData =
        Data(base64Encoded: visualTree, options: [.ignoreUnknownCharacters])
        ?? visualTree.data(using: .utf8)
      if let treeData = treeData, let onLayoutUpdate = onLayoutUpdate {
        flushPendingStateLocked()
        DispatchQueue.main.async {
          onLayoutUpdate(treeData)
        }
      }
    }
  }
}

// MARK: - Session delegate proxy

/// The object `URLSession` retains as its delegate. Holds the client weakly and forwards the
/// three callbacks the stream needs; once the client is gone every callback is a no-op and a
/// pending response is cancelled.
private final class SessionDelegateProxy: NSObject, URLSessionDataDelegate, @unchecked Sendable {
  private weak var client: SseClient?

  init(client: SseClient) {
    self.client = client
    super.init()
  }

  func urlSession(
    _ session: URLSession,
    task: URLSessionTask,
    willPerformHTTPRedirection response: HTTPURLResponse,
    newRequest request: URLRequest,
    completionHandler: @escaping (URLRequest?) -> Void
  ) {
    guard let client = client else {
      completionHandler(nil)
      return
    }
    client.streamWillRedirect(
      session: session, task: task, response: response, newRequest: request,
      completionHandler: completionHandler)
  }

  func urlSession(
    _ session: URLSession, dataTask: URLSessionDataTask, didReceive response: URLResponse,
    completionHandler: @escaping (URLSession.ResponseDisposition) -> Void
  ) {
    guard let client = client else {
      completionHandler(.cancel)
      return
    }
    client.streamDidReceive(
      session: session, response: response, completionHandler: completionHandler)
  }

  func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
    client?.streamDidReceive(session: session, data: data)
  }

  func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
    client?.streamDidComplete(session: session, task: task, error: error)
  }
}

private final class TokenRedirectDelegate: NSObject, URLSessionTaskDelegate, @unchecked Sendable {
  private var sawHttps: Bool
  private let redirectGuard: ScriptFetchRedirectGuard?

  init(initialHttps: Bool, redirectPolicy: ScriptFetchPolicy?) {
    self.sawHttps = initialHttps
    self.redirectGuard = redirectPolicy.map { ScriptFetchRedirectGuard(policy: $0) }
    super.init()
  }

  func urlSession(
    _ session: URLSession,
    task: URLSessionTask,
    willPerformHTTPRedirection response: HTTPURLResponse,
    newRequest request: URLRequest,
    completionHandler: @escaping (URLRequest?) -> Void
  ) {
    if response.url?.scheme?.lowercased() == "https" {
      sawHttps = true
    }
    guard let target = request.url, let targetScheme = target.scheme?.lowercased() else {
      completionHandler(nil)
      return
    }
    if let redirectGuard {
      guard var policy = redirectGuard.policy else {
        completionHandler(nil)
        return
      }
      if sawHttps { policy.initialScheme = "https" }
      if policy.isMcpGuest || policy.denialReason(for: target) != nil {
        completionHandler(nil)
        return
      }
      redirectGuard.urlSession(
        session, task: task, willPerformHTTPRedirection: response, newRequest: request,
        completionHandler: completionHandler)
      return
    }
    guard NormalizedRoute.webSchemes.contains(targetScheme),
      !(sawHttps && targetScheme != "https")
    else {
      completionHandler(nil)
      return
    }
    if targetScheme == "https" { sawHttps = true }
    var mutableRequest = request
    if let sourceURL = response.url ?? task.currentRequest?.url ?? task.originalRequest?.url,
      !sameHttpOrigin(sourceURL, target),
      let fields = mutableRequest.allHTTPHeaderFields
    {
      for key in fields.keys
      where crossOriginStrippedHeaders.contains(
        key.trimmingCharacters(in: .whitespacesAndNewlines).lowercased())
      {
        mutableRequest.setValue(nil, forHTTPHeaderField: key)
      }
    }
    completionHandler(mutableRequest)
  }
}
