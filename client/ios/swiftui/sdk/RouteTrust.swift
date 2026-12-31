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

// Route trust model, action scheduling state and small concurrency helpers shared by the
// SwiftUI canvas, the action interpreter and the native plugin dispatcher.

import Foundation
import SwiftUI
import aether_client_core_shared
import os

// MARK: - RouteTrust

/// Describes how much the currently rendered route is trusted.
///
/// Trust is decided by the host application (or the server manifest it validated) and flows
/// down through the SwiftUI environment. Every action, command and plugin call receives the
/// `RouteTrust` of the route that produced it and there is no implicit "trusted" default.
public struct RouteTrust: Equatable, Sendable {
  /// Whether the route is host owned. Untrusted routes are confined to `sandbox.` state keys,
  /// an RPC allowlist and a restricted set of URL schemes.
  public let isTrusted: Bool
  /// RPC endpoint patterns an untrusted route may call. Ignored for trusted routes.
  public let allowedRpc: [String]
  /// The route path currently rendered (used for reload and relative resolution).
  public let currentRoute: String
  /// The origin (`scheme://host:port`) of the app this route belongs to when it is not the host's
  /// own: a developer host (`"app_kind": "dev_host"`) shows each origin it opens in a session of
  /// its own. `nil` for the host's own routes. In such a session the camera, clipboard reads and
  /// location ask the user first (`RuntimeEnv.capabilityConsent`), even on a trusted
  /// route, because the developer trusted the app to act like its own build, not to read this
  /// device unasked.
  public let sessionOrigin: String?
  /// Whether this trusted, non-MCP-guest, non-session route may issue plain `http://` script
  /// fetches to strict loopback hosts (`127.0.0.1`, `localhost`, `::1`). Mirrors
  /// `sandbox.allow_loopback_http` in `aether_app_config.json`. Default false.
  public let allowLoopbackHttp: Bool

  public init(
    isTrusted: Bool,
    allowedRpc: [String] = [],
    currentRoute: String = "",
    sessionOrigin: String? = nil,
    allowLoopbackHttp: Bool = false
  ) {
    self.isTrusted = isTrusted
    self.allowedRpc = allowedRpc
    self.currentRoute = currentRoute
    self.sessionOrigin = sessionOrigin
    self.allowLoopbackHttp = allowLoopbackHttp
  }

  /// Trust for content authored by the host application itself.
  public static let hostOwned = RouteTrust(isTrusted: true)

  /// Trust for third party or server supplied content.
  public static func untrusted(route: String, allowedRpc: [String]) -> RouteTrust {
    RouteTrust(isTrusted: false, allowedRpc: allowedRpc, currentRoute: route)
  }

  /// Returns a copy pointing at a different current route. The session origin stays: a route
  /// change never takes an app out of its session. So does the loopback policy, which is the app's.
  public func withRoute(_ route: String) -> RouteTrust {
    RouteTrust(
      isTrusted: isTrusted, allowedRpc: allowedRpc, currentRoute: route,
      sessionOrigin: sessionOrigin, allowLoopbackHttp: allowLoopbackHttp)
  }

  /// The URL schemes a navigation or `open_url` target may use: the same fixed list on every
  /// platform and for every trust level (web: `navigateSafe`; Android: `isAllowedUrlScheme`).
  static let allowedSchemes: Set<String> = ["https", "http", "mailto", "tel"]

  /// Scheme allowlist, the same for trusted and untrusted routes. Relative and scheme-less
  /// targets are always allowed because they resolve against the host base URL. Anything not on
  /// the allowlist (javascript:, data:, file:,
  /// blob:, content:, custom app schemes, ...) is rejected, and so is a target whose scheme
  /// position holds something that is not a syntactically valid scheme (`java\tscript:`,
  /// `1http:`, ...): WHATWG parsers strip tabs and newlines and would still run such a target, so
  /// it fails closed here rather than passing as a relative path.
  public func allowsScheme(of target: String) -> Bool {
    switch RouteTrust.classifyScheme(of: target) {
    case .relative:
      return true
    case .malformed:
      return false
    case .scheme(let scheme):
      return RouteTrust.allowedSchemes.contains(scheme)
    }
  }

  /// Extracts a lowercased URL scheme without going through `URL`, which rejects many of the
  /// malformed inputs we specifically want to classify (for example `javascript:alert(1)`).
  /// `nil` means "no valid scheme"; `classifyScheme(of:)` tells a relative target apart from a
  /// malformed one.
  static func scheme(of target: String) -> String? {
    if case .scheme(let scheme) = classifyScheme(of: target) { return scheme }
    return nil
  }

  /// How the leading part of a navigation or fetch target reads.
  enum SchemeClassification: Equatable {
    /// No scheme: a path, query or fragment that resolves against the host base URL.
    case relative
    /// A syntactically valid scheme (`[A-Za-z][A-Za-z0-9+.-]*`), lowercased.
    case scheme(String)
    /// A `:` precedes any `/`, `?` or `#` but the text before it is not a valid scheme (it
    /// contains whitespace, control characters, non-ASCII letters or starts with a digit). Every
    /// policy check fails closed on this.
    case malformed
  }

  /// Characters browsers strip from both ends of a URL before parsing: ASCII whitespace and C0
  /// controls, plus the Unicode whitespace `trimmingCharacters(in: .whitespacesAndNewlines)`
  /// already removed.
  static let urlEdgeTrimSet: CharacterSet = CharacterSet.whitespacesAndNewlines.union(
    .controlCharacters)

  /// Classifies `target` by its scheme position without going through `URL`. Only the text
  /// before the first `:`, `/`, `?` or `#` is considered, so `/a:b`, `foo/bar:baz` and `?q=a:b`
  /// are relative, while protocol-relative URLs (`//host/path`) are rejected as `.malformed`.
  static func classifyScheme(of target: String) -> SchemeClassification {
    let trimmed = target.trimmingCharacters(in: urlEdgeTrimSet)
    if trimmed.hasPrefix("//") { return .malformed }
    guard
      let stop = trimmed.firstIndex(where: { $0 == ":" || $0 == "/" || $0 == "?" || $0 == "#" }),
      trimmed[stop] == ":"
    else {
      return .relative
    }
    let candidate = trimmed[trimmed.startIndex..<stop]
    guard isValidSchemeSyntax(candidate) else { return .malformed }
    return .scheme(candidate.lowercased())
  }

  /// RFC 3986 scheme syntax, ASCII only: `Character.isLetter` would also accept fullwidth or
  /// otherwise confusable letters that no URL parser treats as a scheme.
  static func isValidSchemeSyntax<S: StringProtocol>(_ candidate: S) -> Bool {
    var isFirst = true
    for scalar in candidate.unicodeScalars {
      let value = scalar.value
      let isLetter = (value >= 0x41 && value <= 0x5A) || (value >= 0x61 && value <= 0x7A)
      if isFirst {
        guard isLetter else { return false }
        isFirst = false
        continue
      }
      let isDigit = value >= 0x30 && value <= 0x39
      guard isLetter || isDigit || value == 0x2B || value == 0x2D || value == 0x2E else {
        return false
      }
    }
    return !isFirst
  }
}

/// Canonicalises a route or endpoint before it is compared against a block or allow list, so
/// that `/settings/../admin`, `//admin`, `/%61dmin` and `admin/x` are all compared as `/admin…`.
/// See `NormalizedRoute` for the rules; the result is `scheme://host[:port]/path` for absolute
/// `http(s)` targets and an absolute `/path` for everything relative.
public func normalizeRoutePath(_ raw: String) -> String {
  if raw.trimmingCharacters(in: RouteTrust.urlEdgeTrimSet).isEmpty { return "" }
  return NormalizedRoute(parsing: raw).canonicalString
}

/// A route or endpoint reduced to what the allow and block lists compare: the origin, when the
/// target names one, and a canonical path.
///
/// The path is percent-decoded repeatedly (so `%2561dmin` cannot hide `admin`), has `.` and `..`
/// segments resolved, empty segments collapsed and always starts with `/`. A decoded `%2F` and a
/// backslash both count as separators: that is the conservative reading for a block list (the
/// server may treat them so) and costs an allow list nothing.
struct NormalizedRoute: Equatable {
  /// Lowercased scheme, or `nil` for a relative target.
  var scheme: String?
  /// Lowercased host of an absolute `http(s)` target.
  var host: String?
  /// Explicit port of an absolute `http(s)` target.
  var port: Int?
  /// Canonical path (see the type comment). For non-`http(s)` schemes it is the raw remainder
  /// after the scheme, which no policy check consumes.
  var path: String
  /// True when the target contains ASCII control characters, a scheme position that does not
  /// hold a valid scheme, or an `http(s)` URL Foundation cannot parse. Policy checks fail closed
  /// on it; the string form is still produced so callers that only display it keep working.
  var isMalformed: Bool

  static let webSchemes: Set<String> = ["http", "https"]

  /// Rounds of percent-decoding applied to a path; enough to unwrap `%252561`, bounded so a
  /// pathological input cannot keep the decoder busy.
  static let maxDecodeRounds = 3

  init(scheme: String?, host: String?, port: Int?, path: String, isMalformed: Bool) {
    self.scheme = scheme
    self.host = host
    self.port = port
    self.path = path
    self.isMalformed = isMalformed
  }

  /// Parses a layout- or script-supplied target. Web URLs go through `URLComponents`, so the
  /// origin seen here is the one `URLSession` would connect to.
  init(parsing raw: String) {
    var text = raw.trimmingCharacters(in: RouteTrust.urlEdgeTrimSet)
    var malformed = false
    if text.unicodeScalars.contains(where: NormalizedRoute.isAsciiControl) {
      // Browsers drop embedded tabs and newlines; comparing the stripped text keeps a block list
      // effective, while the flag keeps an allow list from ever accepting such a target.
      malformed = true
      let kept = text.unicodeScalars.filter { !NormalizedRoute.isAsciiControl($0) }
      text = String(String.UnicodeScalarView(kept))
    }
    switch RouteTrust.classifyScheme(of: text) {
    case .relative:
      self.init(
        scheme: nil, host: nil, port: nil,
        path: NormalizedRoute.canonicalPath(NormalizedRoute.pathPart(of: text[...])),
        isMalformed: malformed)
    case .malformed:
      self.init(
        scheme: nil, host: nil, port: nil,
        path: NormalizedRoute.canonicalPath(NormalizedRoute.pathPart(of: text[...])),
        isMalformed: true)
    case .scheme(let scheme):
      guard let colon = text.firstIndex(of: ":") else {
        self.init(scheme: nil, host: nil, port: nil, path: "/", isMalformed: true)
        return
      }
      let remainder = text[text.index(after: colon)...]
      guard NormalizedRoute.webSchemes.contains(scheme) else {
        self.init(
          scheme: scheme, host: nil, port: nil, path: String(remainder), isMalformed: malformed)
        return
      }
      if remainder.hasPrefix("//"), let components = URLComponents(string: text),
        let host = components.host, !host.isEmpty
      {
        self.init(
          scheme: scheme, host: NormalizedRoute.canonicalHost(host), port: components.port,
          path: NormalizedRoute.canonicalPath(components.percentEncodedPath[...]),
          isMalformed: malformed)
      } else {
        // `https:foo`, `https:///x`, or something Foundation refuses: keep the path for the
        // string form, but nothing that fails to parse as a web URL can pass a policy check.
        var afterAuthority = remainder
        if afterAuthority.hasPrefix("//") {
          afterAuthority = afterAuthority.dropFirst(2)
          let pathStart = afterAuthority.firstIndex(where: { $0 == "/" || $0 == "?" || $0 == "#" })
          afterAuthority = afterAuthority[(pathStart ?? afterAuthority.endIndex)...]
        }
        self.init(
          scheme: scheme, host: nil, port: nil,
          path: NormalizedRoute.canonicalPath(NormalizedRoute.pathPart(of: afterAuthority)),
          isMalformed: true)
      }
    }
  }

  /// The already-parsed form used for `http.fetch`, whose request is built from the same `URL`.
  init(url: URL) {
    guard let components = URLComponents(url: url, resolvingAgainstBaseURL: true),
      let scheme = components.scheme?.lowercased()
    else {
      self.init(scheme: nil, host: nil, port: nil, path: "/", isMalformed: true)
      return
    }
    guard NormalizedRoute.webSchemes.contains(scheme) else {
      let remainder = url.absoluteString.dropFirst(scheme.count + 1)
      self.init(scheme: scheme, host: nil, port: nil, path: String(remainder), isMalformed: false)
      return
    }
    guard let host = components.host, !host.isEmpty else {
      self.init(
        scheme: scheme, host: nil, port: nil,
        path: NormalizedRoute.canonicalPath(components.percentEncodedPath[...]), isMalformed: true)
      return
    }
    self.init(
      scheme: scheme, host: NormalizedRoute.canonicalHost(host), port: components.port,
      path: NormalizedRoute.canonicalPath(components.percentEncodedPath[...]), isMalformed: false)
  }

  /// Port the target is reached on: the explicit one, else the scheme default.
  var effectivePort: Int? {
    port ?? NormalizedRoute.defaultPort(for: scheme)
  }

  /// True when both targets name a scheme, host and effective port and they are equal.
  func hasSameOrigin(as other: NormalizedRoute) -> Bool {
    guard let scheme = scheme, let host = host, scheme == other.scheme, host == other.host else {
      return false
    }
    return effectivePort == other.effectivePort
  }

  /// The form `normalizeRoutePath` returns.
  var canonicalString: String {
    guard let scheme = scheme else { return path }
    guard let host = host else { return "\(scheme):\(path)" }
    let portPart = port.map { ":\($0)" } ?? ""
    return "\(scheme)://\(host)\(portPart)\(path)"
  }

  static func defaultPort(for scheme: String?) -> Int? {
    switch scheme {
    case "https": return 443
    case "http": return 80
    default: return nil
    }
  }

  static func isAsciiControl(_ scalar: Unicode.Scalar) -> Bool {
    scalar.value < 0x20 || scalar.value == 0x7F
  }

  /// Lowercases and strips the brackets of an IPv6 literal, which Foundation reports
  /// inconsistently across OS versions.
  static func canonicalHost(_ host: String) -> String {
    host.lowercased()
      .replacingOccurrences(of: "[", with: "")
      .replacingOccurrences(of: "]", with: "")
  }

  /// The text before the first `?` or `#`.
  static func pathPart(of text: Substring) -> Substring {
    guard let stop = text.firstIndex(where: { $0 == "?" || $0 == "#" }) else { return text }
    return text[text.startIndex..<stop]
  }

  /// Percent-decodes (bounded, lossy), splits on `/` and `\`, drops `.` and empty segments,
  /// resolves `..` and re-joins with a leading `/`.
  static func canonicalPath(_ rawPath: Substring) -> String {
    var decoded = String(rawPath)
    for _ in 0..<maxDecodeRounds {
      let next = percentDecodedLossy(decoded)
      if next == decoded { break }
      decoded = next
    }
    var segments: [String] = []
    for segment in decoded.split(whereSeparator: { $0 == "/" || $0 == "\\" }) {
      if segment == "." { continue }
      if segment == ".." {
        if !segments.isEmpty { segments.removeLast() }
        continue
      }
      segments.append(String(segment))
    }
    return "/" + segments.joined(separator: "/")
  }

  /// Decodes every well-formed `%XX` escape; malformed escapes stay as they are and byte sequences
  /// that are not valid UTF-8 become U+FFFD, so unlike `removingPercentEncoding` this never fails.
  static func percentDecodedLossy(_ text: String) -> String {
    guard text.contains("%") else { return text }
    let input = Array(text.utf8)
    var bytes: [UInt8] = []
    bytes.reserveCapacity(input.count)
    var index = 0
    while index < input.count {
      if input[index] == UInt8(ascii: "%"), index + 2 < input.count,
        let high = hexValue(input[index + 1]), let low = hexValue(input[index + 2])
      {
        bytes.append(high << 4 | low)
        index += 3
      } else {
        bytes.append(input[index])
        index += 1
      }
    }
    return String(decoding: bytes, as: UTF8.self)
  }

  static func hexValue(_ byte: UInt8) -> UInt8? {
    switch byte {
    case UInt8(ascii: "0")...UInt8(ascii: "9"): return byte - UInt8(ascii: "0")
    case UInt8(ascii: "a")...UInt8(ascii: "f"): return byte - UInt8(ascii: "a") + 10
    case UInt8(ascii: "A")...UInt8(ascii: "F"): return byte - UInt8(ascii: "A") + 10
    default: return nil
    }
  }
}

// MARK: - Environment plumbing

private struct RouteTrustKey: EnvironmentKey {
  static let defaultValue: RouteTrust = .untrusted(route: "", allowedRpc: [])
}

private struct ActionSchedulerKey: EnvironmentKey {
  static let defaultValue: ActionScheduler = .shared
}

extension EnvironmentValues {
  /// Trust of the route being rendered. Defaults to untrusted so that any view rendered outside
  /// a `AetherHost` fails closed.
  public var routeTrust: RouteTrust {
    get { self[RouteTrustKey.self] }
    set { self[RouteTrustKey.self] = newValue }
  }

  /// Scheduler owning debounce, throttle and timer state for the enclosing canvas.
  public var actionScheduler: ActionScheduler {
    get { self[ActionSchedulerKey.self] }
    set { self[ActionSchedulerKey.self] = newValue }
  }
}

// MARK: - Trust registry

/// Maps a `StateStore` to the trust of the canvas currently rendering it.
///
/// Used only by the compatibility entry points that do not yet receive a `RouteTrust` from
/// their caller (`ComponentRegistry`). Lookups fail closed to an untrusted route.
public final class RouteTrustRegistry: @unchecked Sendable {
  public static let shared = RouteTrustRegistry()
  private let lock = NSLock()
  private let entries = NSMapTable<StateStore, RouteTrustBox>.weakToStrongObjects()
  private let lastHostRoutes = NSMapTable<StateStore, NSString>.weakToStrongObjects()

  private final class RouteTrustBox {
    let trust: RouteTrust
    init(_ trust: RouteTrust) { self.trust = trust }
  }

  /// Records `trust` for `stateStore` and tells the store, so the core resolves expression reads of
  /// `storage.*` / `session.*` inside `sandbox.` on an untrusted route (`setRouteTrusted`).
  public func register(_ trust: RouteTrust, for stateStore: StateStore) {
    lock.lock()
    let previousRoute =
      entries.object(forKey: stateStore)?.trust.currentRoute
      ?? (lastHostRoutes.object(forKey: stateStore) as String?)
    entries.setObject(RouteTrustBox(trust), forKey: stateStore)
    if !trust.currentRoute.isEmpty {
      lastHostRoutes.setObject(trust.currentRoute as NSString, forKey: stateStore)
    }
    lock.unlock()
    stateStore.setRouteTrusted(trusted: trust.isTrusted)
    if trust.sessionOrigin != nil { stateStore.refuseHostEvents() }
    if !trust.currentRoute.isEmpty {
      let active = stateStore.getState(key: "sys.active_route") ?? ""
      let existingSeed = stateStore.getState(key: "_aether_loc_route") ?? ""
      let keepInPageSeed =
        previousRoute == trust.currentRoute
        && !active.isEmpty
        && active != trust.currentRoute
        && existingSeed == active
        && isKnownInPageRoute(stateStore: stateStore, active)
      if !keepInPageSeed {
        RouterLocationRegistry.shared.seedRoute(trust.currentRoute, for: stateStore)
      }
    }
  }

  public func unregister(_ stateStore: StateStore) {
    lock.lock()
    entries.removeObject(forKey: stateStore)
    lock.unlock()
    SseSubscriptionRegistry.shared.closeAll(for: stateStore)
    ActiveFetchRegistry.shared.cancelAll(for: stateStore)
    RouterLocationRegistry.shared.clear(for: stateStore)
    AetherBlobRegistry.shared.releaseAll(for: stateStore)
  }

  public func trust(for stateStore: StateStore) -> RouteTrust {
    lock.lock()
    defer { lock.unlock() }
    return entries.object(forKey: stateStore)?.trust ?? .untrusted(route: "", allowedRpc: [])
  }

  private final class TemplateTrustBox {
    var trusted: [String: Bool] = [:]
  }

  private let templates = NSMapTable<StateStore, TemplateTrustBox>.weakToStrongObjects()

  /// Records whether the screen that registered `path`'s router template (a `<Route>`) was
  /// trusted, for `templateTrusted(path:for:)`.
  public func registerTemplate(path: String, trusted: Bool, for stateStore: StateStore) {
    lock.lock()
    defer { lock.unlock() }
    let box = templates.object(forKey: stateStore) ?? TemplateTrustBox()
    box.trusted[path] = trusted
    templates.setObject(box, forKey: stateStore)
  }

  /// Whether the screen that registered `path`'s router template was trusted; false when no
  /// screen did (fails closed).
  public func templateTrusted(path: String, for stateStore: StateStore) -> Bool {
    lock.lock()
    defer { lock.unlock() }
    return templates.object(forKey: stateStore)?.trusted[path] ?? false
  }
}

// MARK: - UserActivation

/// Transient user activation: the browser's model (HTML "transient activation"), the same on
/// Android (`UserActivation.kt`) and web (`navigator.userActivation`). Kept per state store, which
/// is per canvas, as Android keeps it per viewport.
///
/// A user gesture opens a short window (`windowSeconds`) in which an untrusted route may use
/// capabilities that are safe only when the user asked for them: writing the clipboard (a route
/// acting on its own could silently replace what the user copied, "pastejacking") and opening the
/// share sheet (unprompted, it is spam or phishing under the app's name). Sharing consumes the
/// activation, as `navigator.share` does, so one tap opens one sheet. Reading the clipboard is never
/// allowed on an untrusted route, gesture or not: it would hand over whatever another app copied
/// (passwords, one-time codes). Trusted routes do not consult this.
///
/// Only a real gesture counts: an action whose trigger is in `gestureTriggers`, dispatched for user
/// input. A script's `node.click()` does not grant activation, as `element.click()` does not.
public final class UserActivation: @unchecked Sendable {
  public static let shared = UserActivation()

  /// How long a gesture lasts; Chrome's transient activation window.
  public static let windowSeconds: TimeInterval = 5

  /// Action triggers that come from the user's own input.
  public static let gestureTriggers: Set<String> = [
    "onTap", "onPress", "onClick", "onDoubleTap", "onLongPress", "onImageLongPress",
    "onContextMenu", "onSubmit",
    "onKeyDown", "onKeyUp", "onChange", "onInput",
  ]

  private final class GestureBox {
    let at: TimeInterval
    init(_ at: TimeInterval) { self.at = at }
  }

  private let lock = NSLock()
  private let gestures = NSMapTable<StateStore, GestureBox>.weakToStrongObjects()
  private let clock: () -> TimeInterval

  /// Internal so tests can drive the clock; hosts share `shared`.
  init(clock: @escaping () -> TimeInterval = { ProcessInfo.processInfo.systemUptime }) {
    self.clock = clock
  }

  /// Records a user gesture on the canvas rendering `stateStore`.
  public func notifyGesture(for stateStore: StateStore) {
    lock.lock()
    defer { lock.unlock() }
    gestures.setObject(GestureBox(clock()), forKey: stateStore)
  }

  /// Whether a gesture happened on that canvas within the last `windowSeconds`.
  public func isActive(for stateStore: StateStore) -> Bool {
    lock.lock()
    defer { lock.unlock() }
    return isActiveLocked(stateStore)
  }

  /// Uses up the activation, returning whether there was one (`navigator.share` semantics).
  public func consume(for stateStore: StateStore) -> Bool {
    lock.lock()
    defer { lock.unlock() }
    guard isActiveLocked(stateStore) else { return false }
    gestures.removeObject(forKey: stateStore)
    return true
  }

  private func isActiveLocked(_ stateStore: StateStore) -> Bool {
    guard let at = gestures.object(forKey: stateStore)?.at else { return false }
    let elapsed = clock() - at
    return elapsed >= 0 && elapsed <= UserActivation.windowSeconds
  }
}

// MARK: - ActionScheduler

/// Owns all time-based action state (debounce, throttle, script timers) for one canvas.
///
/// Replaces the previous file-global dictionaries, which were mutated from arbitrary threads
/// without synchronisation and shared between every canvas in the process.
///
/// Every pending debounce / timer is an `Entry` tagged with a process-unique `token`. The sleeping
/// task remembers its own token and, when it wakes, fires only if the table still holds *that*
/// entry (`claim`). Removal is therefore identity-checked: a body that lost the race against a
/// newer `debounce(key:)` / `setTimeout(id:)` for the same key, against `clearTimeout`, or against
/// `cancelAll()` never runs and never removes the newer handle. The entry is inserted *before* the
/// task exists, so a zero-delay task that runs to completion before its handle is stored still
/// finds its own entry, and `cancelAll()` racing the insertion still wins (the late-stored handle
/// is cancelled on the spot).
public final class ActionScheduler: ObservableObject, @unchecked Sendable {
  public static let shared = ActionScheduler()

  /// One pending debounce or timer.
  private struct Entry {
    let token: UInt64
    /// `nil` between the entry being inserted and its task handle being stored.
    var task: Task<Void, Never>?
  }

  private enum Table {
    case debounce
    case timeout
  }

  private let lock = NSLock()
  private var debounceEntries: [String: Entry] = [:]
  private var timeoutEntries: [String: Entry] = [:]
  private var throttleLastFiredMs: [String: UInt64] = [:]
  private var tokenCounter: UInt64 = 0
  private var timerIdCounter: UInt64 = 0
  /// The live `SET_TIMER` timers, by key, with the token of the start that owns each.
  private var commandTimerTokens: [String: UInt64] = [:]

  public init() {}

  deinit {
    cancelAll()
  }

  private static func nowMs() -> UInt64 {
    DispatchTime.now().uptimeNanoseconds / 1_000_000
  }

  /// Returns true when an action keyed by `throttleKey` may fire now, recording the firing.
  /// Synchronous by design: throttled actions must run inline on the first call.
  public func shouldFire(throttleKey: String, windowMs: Int) -> Bool {
    let now = ActionScheduler.nowMs()
    lock.lock()
    defer { lock.unlock() }
    let last = throttleLastFiredMs[throttleKey] ?? 0
    if last != 0, now >= last, now - last < UInt64(max(0, windowMs)) {
      return false
    }
    throttleLastFiredMs[throttleKey] = now
    return true
  }

  /// Runs `body` on the main actor after `delayMs`, cancelling any pending body for `key`.
  public func debounce(key: String, delayMs: Int, _ body: @escaping @MainActor () -> Void) {
    schedule(in: .debounce, key: key, delayMs: delayMs, body)
  }

  /// Script visible timer (`timers.setTimeout`). Returns immediately. A timer already pending
  /// under `id` is cancelled first, so callers without an id of their own use `nextTimerId()`.
  public func setTimeout(id: String, delayMs: Int, _ body: @escaping @MainActor () -> Void) {
    schedule(in: .timeout, key: id, delayMs: delayMs, body)
  }

  /// Cancels the timer pending under `id`. Returns `false` when there was none (it already fired,
  /// was cleared, or never existed), which is what `timer.clearTimeout` reports to the script.
  @discardableResult
  public func clearTimeout(id: String) -> Bool {
    lock.lock()
    let entry = timeoutEntries.removeValue(forKey: id)
    lock.unlock()
    entry?.task?.cancel()
    return entry != nil
  }

  /// Mints a timer id that cannot collide with a script-chosen callback id.
  public func nextTimerId() -> String {
    lock.lock()
    defer { lock.unlock() }
    timerIdCounter += 1
    return "_aether_timer_\(timerIdCounter)"
  }

  /// Number of debounces and timers currently pending; a test seam for the identity checks.
  internal var pendingCount: Int {
    lock.lock()
    defer { lock.unlock() }
    return debounceEntries.count + timeoutEntries.count
  }

  /// Longest delay a debounce or timer can be scheduled with: one day, far below the point at
  /// which converting milliseconds to nanoseconds overflows `UInt64`.
  public static let maxDelayMs = 86_400_000

  /// `delayMs` clamped to `0...maxDelayMs` and converted to nanoseconds; the delay reaches this
  /// class as an `Int` that may have come from a script or a layout attribute.
  private static func sleepNanoseconds(delayMs: Int) -> UInt64 {
    UInt64(min(max(0, delayMs), maxDelayMs)) * 1_000_000
  }

  /// Cancels every pending debounce and timer. Called when the owning canvas disappears.
  public func cancelAll() {
    lock.lock()
    let pending =
      debounceEntries.values.compactMap(\.task) + timeoutEntries.values.compactMap(\.task)
    debounceEntries.removeAll()
    timeoutEntries.removeAll()
    throttleLastFiredMs.removeAll()
    commandTimerTokens.removeAll()
    lock.unlock()
    pending.forEach { $0.cancel() }
  }

  // MARK: Command timers (`SET_TIMER` / `CANCEL_TIMER`, STATE_SEMANTICS.md §11.2)

  /// Starts a command timer: `body` runs after `intervalMs` and, with `repeats`, every interval
  /// until cancelled. A non-empty `id` first cancels the live timer with that id; an empty one is
  /// anonymous. A repeating timer re-arms only while its start still owns the id, so a cancel that
  /// lands while `body` runs is final.
  public func startCommandTimer(
    id: String, intervalMs: Int, repeats: Bool, _ body: @escaping @MainActor () -> Void
  ) {
    lock.lock()
    tokenCounter += 1
    let token = tokenCounter
    let key = id.isEmpty ? "_aether_cmd_timer_anon_\(token)" : "_aether_cmd_timer_\(id)"
    commandTimerTokens[key] = token
    lock.unlock()
    armCommandTimer(key: key, token: token, intervalMs: intervalMs, repeats: repeats, body)
  }

  private func armCommandTimer(
    key: String, token: UInt64, intervalMs: Int, repeats: Bool,
    _ body: @escaping @MainActor () -> Void
  ) {
    schedule(in: .timeout, key: key, delayMs: intervalMs) { [weak self] in
      guard let self, self.ownsCommandTimer(key: key, token: token) else { return }
      if !repeats { self.releaseCommandTimer(key: key, token: token) }
      body()
      if repeats, self.ownsCommandTimer(key: key, token: token) {
        self.armCommandTimer(
          key: key, token: token, intervalMs: intervalMs, repeats: repeats, body)
      }
    }
  }

  private func ownsCommandTimer(key: String, token: UInt64) -> Bool {
    lock.lock()
    defer { lock.unlock() }
    return commandTimerTokens[key] == token
  }

  private func releaseCommandTimer(key: String, token: UInt64) {
    lock.lock()
    if commandTimerTokens[key] == token { commandTimerTokens.removeValue(forKey: key) }
    lock.unlock()
  }

  /// Cancels the live command timer with `id`; no-op for an empty id or none live.
  public func cancelCommandTimer(id: String) {
    guard !id.isEmpty else { return }
    let key = "_aether_cmd_timer_\(id)"
    lock.lock()
    commandTimerTokens.removeValue(forKey: key)
    lock.unlock()
    clearTimeout(id: key)
  }

  /// Cancels every command timer: the screen that started them is leaving.
  public func cancelCommandTimers() {
    lock.lock()
    let keys = Array(commandTimerTokens.keys)
    commandTimerTokens.removeAll()
    lock.unlock()
    keys.forEach { clearTimeout(id: $0) }
  }

  // MARK: Entry bookkeeping (all under `lock`)

  private func entries(_ table: Table) -> [String: Entry] {
    switch table {
    case .debounce: return debounceEntries
    case .timeout: return timeoutEntries
    }
  }

  private func setEntry(_ table: Table, key: String, _ entry: Entry?) {
    switch table {
    case .debounce: debounceEntries[key] = entry
    case .timeout: timeoutEntries[key] = entry
    }
  }

  /// Inserts a fresh entry for `key` (superseding any pending one), then creates the sleeping
  /// task and stores its handle -- unless the entry was already superseded or cancelled while
  /// the task was being created, in which case the new task is cancelled immediately.
  private func schedule(
    in table: Table, key: String, delayMs: Int, _ body: @escaping @MainActor () -> Void
  ) {
    let nanoseconds = ActionScheduler.sleepNanoseconds(delayMs: delayMs)
    lock.lock()
    tokenCounter += 1
    let token = tokenCounter
    let superseded = entries(table)[key]?.task
    setEntry(table, key: key, Entry(token: token, task: nil))
    lock.unlock()
    superseded?.cancel()

    let task = Task { [weak self] in
      try? await Task.sleep(nanoseconds: nanoseconds)
      guard !Task.isCancelled, let self = self else { return }
      // Linearisation point: the body runs only if this exact entry is still the live one.
      guard self.claim(table, key: key, token: token) else { return }
      await MainActor.run { body() }
    }

    lock.lock()
    if entries(table)[key]?.token == token {
      setEntry(table, key: key, Entry(token: token, task: task))
      lock.unlock()
    } else {
      // Superseded, cleared or `cancelAll()`-ed between the insert and here (or a zero-delay task
      // that already claimed and fired). Nothing references this task any more, so stop it.
      lock.unlock()
      task.cancel()
    }
  }

  /// Removes the entry for `key` iff it still carries `token`. Returns whether it did.
  private func claim(_ table: Table, key: String, token: UInt64) -> Bool {
    lock.lock()
    defer { lock.unlock() }
    guard entries(table)[key]?.token == token else { return false }
    setEntry(table, key: key, nil)
    return true
  }
}

// MARK: - Render telemetry

/// Measures render latency from the moment a layout is applied to the moment the root node
/// first appears on screen, reporting through `Telemetry`.
public final class RenderTelemetry: @unchecked Sendable {
  public static let shared = RenderTelemetry()
  private let lock = NSLock()
  private var pendingUptimeNs: [String: UInt64] = [:]
  private var completedDurationUs: [String: Int64] = [:]

  /// Opens a render timing window for `surfaceId` at `startUptimeNs` (defaults to now).
  ///
  /// When `overwrite` is `false` and a window is already open for `surfaceId` (for example,
  /// opened at the start of `applyLayoutAndDerive` before `onViewAppear`), the earlier start
  /// timestamp is preserved so Phase 1 (arena parse and state derivation) stays included.
  public func begin(
    surfaceId: String,
    startUptimeNs: UInt64 = DispatchTime.now().uptimeNanoseconds,
    overwrite: Bool = true
  ) {
    var shouldLogStart = false
    lock.lock()
    if overwrite || pendingUptimeNs[surfaceId] == nil {
      pendingUptimeNs[surfaceId] = startUptimeNs
      shouldLogStart = true
    }
    lock.unlock()
    if shouldLogStart {
      Telemetry.shared.logRenderStart(surfaceId: surfaceId)
    }
  }

  /// Closes the render timing window for `surfaceId`, stores the microsecond duration, and
  /// reports rounded milliseconds (`>= 1` when elapsed > 0) to `Telemetry`.
  @discardableResult
  public func complete(surfaceId: String, success: Bool = true) -> Int64? {
    let endNs = DispatchTime.now().uptimeNanoseconds
    lock.lock()
    guard let startNs = pendingUptimeNs.removeValue(forKey: surfaceId) else {
      lock.unlock()
      return nil
    }
    let elapsedNs = endNs >= startNs ? (endNs - startNs) : 0
    let durationUs = Int64(elapsedNs / 1_000)
    completedDurationUs[surfaceId] = durationUs
    lock.unlock()
    let durationMs = elapsedNs > 0 ? max(1, Int64((elapsedNs + 500_000) / 1_000_000)) : 0
    Telemetry.shared.logRenderComplete(
      surfaceId: surfaceId, durationMs: durationMs, success: success)
    return durationUs
  }

  /// Most recently completed render duration in microseconds for `surfaceId`.
  public func lastDurationUs(forSurfaceId surfaceId: String) -> Int64? {
    lock.lock()
    defer { lock.unlock() }
    return completedDurationUs[surfaceId]
  }

  /// Clears pending and completed measurements.
  public func reset() {
    lock.lock()
    pendingUptimeNs.removeAll()
    completedDurationUs.removeAll()
    lock.unlock()
  }
}

// MARK: - Concurrency helpers

/// Runs `body` on the main actor, synchronously when already on the main thread.
///
/// The synchronous path matters for callers such as `FocusRegistry.focus` whose tests observe the
/// result immediately after the call. This is the single place in the SDK that inspects the
/// current thread.
func onMainActor(_ body: @escaping @MainActor () -> Void) {
  if Thread.isMainThread {
    MainActor.assumeIsolated(body)
  } else {
    Task { @MainActor in body() }
  }
}

extension View {
  /// `onChange(of:)` with the new value only, through the two-parameter form (the single
  /// parameter form is deprecated).
  nonisolated func onValueChange<V: Equatable>(
    of value: V, perform action: @escaping (V) -> Void
  ) -> some View {
    self.onChange(of: value) { _, newValue in action(newValue) }
  }
}
