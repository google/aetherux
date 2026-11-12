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

// Sandbox key registry, RPC and destination allowlists, security limits.

import Foundation
import SwiftUI
import aether_client_core_shared
import os

#if canImport(UIKit)
  import UIKit
#endif

// MARK: - Sandbox key registry

/// `sandbox.*` keys written on behalf of untrusted routes, grouped by the store they were written
/// to, so that leaving an untrusted route purges exactly that canvas' keys and never another
/// canvas'. Stores are weak keys (as in `RouteTrustRegistry`): a store that goes away takes its
/// entry with it and a later store can never inherit its keys.
final class SandboxKeyRegistry: @unchecked Sendable {
  static let shared = SandboxKeyRegistry()

  private final class Entry {
    var keys: Set<String> = []
    /// Generation of the store-less registrations this store has already cleared.
    var purgedUnscopedGeneration: UInt64 = 0
  }

  private let lock = NSLock()
  private let entries = NSMapTable<StateStore, Entry>.weakToStrongObjects()
  /// Keys registered without a store, each with the generation of its latest registration. The
  /// writer is unknown, so every store clears each of them once per registration.
  private var unscopedKeys: [String: UInt64] = [:]
  private var unscopedGeneration: UInt64 = 0

  func record(_ key: String, for stateStore: StateStore) {
    stateStore.recordSandboxKey(key: key)
  }

  func record(_ key: String) {
    lock.lock()
    defer { lock.unlock() }
    unscopedGeneration += 1
    unscopedKeys[key] = unscopedGeneration
  }

  /// Removes and returns the store-less keys `stateStore` has to clear since it last purged.
  /// Per-store keys are owned by the Rust `StateStore` (`stateStore.purgeSandboxState()`).
  func takeUnscopedKeys(for stateStore: StateStore) -> [String] {
    lock.lock()
    defer { lock.unlock() }
    let entry = self.entry(for: stateStore)
    var keys: [String] = []
    for (key, generation) in unscopedKeys where generation > entry.purgedUnscopedGeneration {
      keys.append(key)
    }
    entry.purgedUnscopedGeneration = unscopedGeneration
    return keys
  }

  /// Keys currently registered for `stateStore` alone (diagnostics and tests).
  func keys(for stateStore: StateStore) -> Set<String> {
    Set(stateStore.getSandboxKeys())
  }

  private func entry(for stateStore: StateStore) -> Entry {
    if let existing = entries.object(forKey: stateStore) { return existing }
    let created = Entry()
    entries.setObject(created, forKey: stateStore)
    return created
  }
}

/// Records a `sandbox.` key written to `stateStore` on behalf of an untrusted route, so the next
/// departure from that route (`purgeSandboxState`) clears it on that store and no other.
public func recordSandboxKey(key: String, stateStore: StateStore) {
  stateStore.recordSandboxKey(key: key)
}

/// Store-less form for callers that cannot name the store. Because the writer is unknown the key
/// is cleared by every store that purges after this call, so a canvas may see `""` written for a
/// key it never held; prefer `recordSandboxKey(key:stateStore:)`.
public func recordSandboxKey(key: String) {
  SandboxKeyRegistry.shared.record(key)
}

/// Clears the sandbox keys recorded for `stateStore`; called when its route is left.
public func purgeSandboxState(stateStore: StateStore) {
  stateStore.purgeSandboxState()
  for key in SandboxKeyRegistry.shared.takeUnscopedKeys(for: stateStore) {
    stateStore.setState(key: key, value: "")
  }
}

// MARK: - RPC allowlist

/// Compiled glob regexes keyed by their glob, so a pattern is compiled once per process instead
/// of once per call. Patterns are host-authored, so the cache is small; it is still bounded in
/// case a host generates them.
final class GlobRegexCache: @unchecked Sendable {
  static let shared = GlobRegexCache()

  static let maxEntries = 256

  private let lock = NSLock()
  private var regexes: [String: NSRegularExpression] = [:]

  /// `*` matches any run of characters (including `/`); everything else is literal.
  func regex(forGlob glob: String) -> NSRegularExpression? {
    lock.lock()
    defer { lock.unlock() }
    if let cached = regexes[glob] { return cached }
    let escapedParts = glob.components(separatedBy: "*").map {
      NSRegularExpression.escapedPattern(for: $0)
    }
    let pattern = "^" + escapedParts.joined(separator: ".*") + "$"
    guard let compiled = try? NSRegularExpression(pattern: pattern) else { return nil }
    if regexes.count >= GlobRegexCache.maxEntries { regexes.removeAll() }
    regexes[glob] = compiled
    return compiled
  }

  /// Whole-string glob match; a glob without `*` is a plain equality test.
  func matches(glob: String, _ text: String) -> Bool {
    if !glob.contains("*") { return glob == text }
    guard let regex = regex(forGlob: glob) else { return false }
    return regex.firstMatch(in: text, range: NSRange(location: 0, length: text.utf16.count)) != nil
  }
}

/// One entry of a route's `allowedRpc` list. See `isRpcAllowed(endpoint:allowedRpc:)` for the
/// two shapes.
struct RpcAllowPattern {
  /// Required scheme of an origin pattern; `nil` for `*://` and for path patterns.
  let scheme: String?
  /// Host glob of an origin pattern; `nil` marks a path pattern.
  let hostGlob: String?
  /// Explicit port of an origin pattern; `nil` means the scheme default.
  let port: Int?
  /// Glob compared against the endpoint's canonical path.
  let pathGlob: String

  /// `nil` when the text cannot be a pattern (empty, userinfo in the host, a non-numeric port or a
  /// non-web scheme); such entries allow nothing.
  init?(_ raw: String) {
    let text = raw.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !text.isEmpty else { return nil }
    guard let schemeSeparator = text.range(of: "://") else {
      scheme = nil
      hostGlob = nil
      port = nil
      // `*/api/*` keeps its leading wildcard; anything else is anchored at the root.
      pathGlob = (text.hasPrefix("/") || text.hasPrefix("*")) ? text : "/" + text
      return
    }
    let schemeText = text[text.startIndex..<schemeSeparator.lowerBound].lowercased()
    if schemeText == "*" {
      scheme = nil
    } else {
      guard NormalizedRoute.webSchemes.contains(schemeText) else { return nil }
      scheme = schemeText
    }
    let rest = text[schemeSeparator.upperBound...]
    let hostEnd = rest.firstIndex(of: "/") ?? rest.endIndex
    var hostPort = rest[rest.startIndex..<hostEnd].lowercased()
    guard !hostPort.isEmpty, !hostPort.contains("@") else { return nil }
    if !hostPort.hasSuffix("]"), let colon = hostPort.lastIndex(of: ":") {
      let portText = hostPort[hostPort.index(after: colon)...]
      guard let value = Int(portText), (1...65535).contains(value) else { return nil }
      port = value
      hostPort = String(hostPort[hostPort.startIndex..<colon])
    } else {
      port = nil
    }
    hostGlob = NormalizedRoute.canonicalHost(hostPort)
    let pathText = String(rest[hostEnd...])
    pathGlob = pathText.isEmpty ? "/*" : pathText
  }

  /// `route` must already have its origin filled in (relative endpoints take the base URL's).
  func matches(_ route: NormalizedRoute, isSameOrigin: Bool) -> Bool {
    if let hostGlob = hostGlob {
      guard let host = route.host else { return false }
      if let scheme = scheme, scheme != route.scheme { return false }
      guard GlobRegexCache.shared.matches(glob: hostGlob, host) else { return false }
      let expectedPort = port ?? NormalizedRoute.defaultPort(for: route.scheme)
      guard route.effectivePort == expectedPort else { return false }
    } else if !isSameOrigin {
      return false
    }
    return GlobRegexCache.shared.matches(glob: pathGlob, route.path)
  }
}

/// Whether an untrusted route on `currentRoute` may invalidate `tagPattern`; the same rule as
/// Android (`isUntrustedInvalidationAllowed`) and web (`invalidateResources` in `rpc.ts`).
///
/// The pattern must be a plain tag glob (ASCII letters, digits, `_ . : - *`), must not be only
/// wildcards and dots, and must be scoped to the route: it is the route's tag prefix
/// (`/a/b-c` -> `a_b_c`), bare or as `route:<prefix>`, either alone or followed by a separator
/// (`_ . : -`), so `/home` cannot reach `homepage_*` with `home*`. A route with no tag prefix
/// (unknown, or `/`) may invalidate nothing. The core's matcher
/// (`StateStore.invalidationMatchesResource`) anchors globs at both ends, so the prefix confines
/// the match.
func isUntrustedInvalidationAllowed(tagPattern: String, currentRoute: String) -> Bool {
  if tagPattern.isEmpty || tagPattern.allSatisfy({ $0 == "*" || $0 == "." }) { return false }
  let allowed = Set("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_.:-*")
  if !tagPattern.allSatisfy({ allowed.contains($0) }) { return false }
  var trimmed = Substring(currentRoute)
  while trimmed.hasPrefix("/") { trimmed = trimmed.dropFirst() }
  while trimmed.hasSuffix("/") { trimmed = trimmed.dropLast() }
  let cleanRoute = String(trimmed.map { $0 == "/" || $0 == "." || $0 == "-" ? "_" : $0 })
  if cleanRoute.isEmpty { return false }
  func scoped(to prefix: String) -> Bool {
    guard tagPattern.hasPrefix(prefix) else { return false }
    let rest = tagPattern.dropFirst(prefix.count)
    guard let next = rest.first else { return true }
    return "_.:-".contains(next)
  }
  return scoped(to: cleanRoute) || scoped(to: "route:" + cleanRoute)
}

/// Whether an untrusted route may call `endpoint` under its `allowedRpc` list.
///
/// The endpoint is canonicalised first (`NormalizedRoute`: percent-decoded, `..` resolved,
/// leading `/` forced), so `/api/%2E%2E/admin` is compared as `/admin`; a malformed endpoint or
/// one with a non-`http(s)` scheme is never allowed. Patterns come in two shapes:
///
/// - **Path patterns** (`/api/*`, `api/users`, `*/api/*`, `*`) name no host. They are compared
///   against the path only and only match **same-origin** endpoints: relative ones, and absolute
///   ones whose scheme, host and port equal `RuntimeEnv.shared.baseURL`, which is where
///   relative endpoints are sent (`RuntimeEnv.resolve`). `*` therefore means "anything on
///   the host's own origin", never "anywhere".
/// - **Origin patterns** (`https://api.example.com/v1/*`, `https://*.example.com`,
///   `*://cdn.example.com:8443/assets/*`) name the scheme (`*` for either web scheme), a host
///   glob and an optional port (the scheme default when omitted) before the first `/`; the rest
///   is the path glob, `/*` when omitted. Only an endpoint on exactly that origin can match.
///
/// `*` matches any run of characters, including `/`. Path comparison is case-sensitive.
public func isRpcAllowed(endpoint: String, allowedRpc: [String]) -> Bool {
  if allowedRpc.isEmpty { return false }
  return isRpcAllowed(route: NormalizedRoute(parsing: endpoint), allowedRpc: allowedRpc)
}

/// `isRpcAllowed(endpoint:allowedRpc:)` for a URL that has already been parsed, so the check runs
/// on exactly the URL the request (or a redirect of it) will use.
func isRpcAllowed(url: URL, allowedRpc: [String]) -> Bool {
  if allowedRpc.isEmpty { return false }
  return isRpcAllowed(route: NormalizedRoute(url: url), allowedRpc: allowedRpc)
}

private func isRpcAllowed(route: NormalizedRoute, allowedRpc: [String]) -> Bool {
  if route.isMalformed { return false }
  if let scheme = route.scheme, !NormalizedRoute.webSchemes.contains(scheme) { return false }
  let base = NormalizedRoute(url: RuntimeEnv.shared.baseURL)
  var effective = route
  let isSameOrigin: Bool
  if route.host == nil {
    // Relative endpoints resolve against the base URL, so that is the origin they are sent to.
    effective.scheme = base.scheme
    effective.host = base.host
    effective.port = base.port
    isSameOrigin = true
  } else {
    isSameOrigin = route.hasSameOrigin(as: base)
  }
  for pattern in allowedRpc {
    guard let allow = RpcAllowPattern(pattern) else { continue }
    if allow.matches(effective, isSameOrigin: isSameOrigin) { return true }
  }
  return false
}

// MARK: - Destination block list

/// Whether an untrusted route may navigate to `target`.
///
/// `blockedHostRoutes` names the host application's privileged routes. It is matched against the
/// canonical path (`NormalizedRoute`: percent-decoded, `..` resolved, `//` collapsed, leading `/`
/// forced, lowercased) of every target, absolute or relative: the host's own origin cannot be
/// recognised reliably (aliases, trailing dots, IP literals), so `https://anyhost/admin` is
/// treated as `/admin`. Malformed targets are denied.
func isDestinationAllowed(
  target: String,
  isTrusted: Bool,
  blockedHostRoutes: [String] = ["/settings*", "/admin*", "/account*", "/debug*"]
) -> Bool {
  if isTrusted { return true }
  let route = NormalizedRoute(parsing: target)
  if route.isMalformed { return false }
  if let scheme = route.scheme, !NormalizedRoute.webSchemes.contains(scheme) { return false }
  let clean = route.path.lowercased()
  for pattern in blockedHostRoutes {
    let p = pattern.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    if p.hasSuffix("*") {
      let prefix = String(p.dropLast())
      if clean.hasPrefix(prefix)
        || clean == prefix.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
      {
        return false
      }
    } else {
      if clean == p { return false }
    }
  }
  return true
}

/// True when `targetUrl` is a route the current layout already declares (a ROUTER's ROUTE child),
/// in which case navigation only switches `sys.active_route` and never fetches a new layout.
///
/// The four keys are the ones `RouterBootstrapView.registerRoutesAndBootstrap` writes, in both
/// leading-slash spellings; the same four Android checks (UiViewportCanvas.kt).
internal func isKnownInPageRoute(stateStore: StateStore, _ targetUrl: String) -> Bool {
  let cleanUrl = targetUrl.hasPrefix("/") ? String(targetUrl.dropFirst()) : targetUrl
  return stateStore.getState(key: "_aether_known_routes.\(cleanUrl)") == "true"
    || stateStore.getState(key: "_aether_known_routes./\(cleanUrl)") == "true"
    || stateStore.getState(key: "_aether_route_titles.\(cleanUrl)") != nil
    || stateStore.getState(key: "_aether_route_titles.\(targetUrl)") != nil
}

internal enum SecurityConstants {
  static let maxRecursionDepthTrusted = 16
  static let maxRecursionDepthUntrusted = 3
  static let maxActionBatchTrusted = 64
  static let maxActionBatchUntrusted = 8
  static let minDelayMsUntrusted = 50
  static let maxSleepMsUntrusted = 10_000
  static let maxSleepMsTrusted = 30_000
  /// Longest script timer or duration accepted from a plugin call (one day).
  static let maxTimerMs = ActionScheduler.maxDelayMs
  static let sandboxPrefix = "sandbox."
  /// Longest text (UTF-16 code units) an untrusted route may write to the clipboard; a longer
  /// write is refused, not truncated (STATE_SEMANTICS.md §6).
  static let maxClipboardSize = 10_000
}

// MARK: - Numeric hardening

/// Converts a script- or layout-supplied millisecond value to `Int` without trapping.
///
/// `Int(Double)` aborts the process for NaN, infinities and anything outside `Int`'s range, and
/// JSON delivers all of them (`1e300`), so every duration that reaches an integer conversion goes
/// through here: non-finite values become `min`, finite ones are clamped to `min...max` (one day
/// by default, longer than any UI timer needs and far below the nanosecond overflow of
/// `Task.sleep`). Use `Int32(clamping:)` on the result where a narrower type is needed.
func clampedMilliseconds(
  _ value: Double, min lower: Double = 0, max upper: Double = Double(SecurityConstants.maxTimerMs)
) -> Int {
  guard value.isFinite else { return Int(lower) }
  return Int(Swift.min(Swift.max(value, lower), upper))
}
