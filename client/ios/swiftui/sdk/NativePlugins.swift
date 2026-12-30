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

// Native plugin dispatcher for script `aether.*` calls.

import Foundation
import SwiftUI
import aether_client_core_shared
import os

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

#if canImport(LocalAuthentication)
  import LocalAuthentication
#endif

/// Re-navigates to `currentRoute` with `replace: true` through `handleProtoCommand`, so the
/// host's NavigationListener re-fetches the route under the same trust rules as any NAVIGATE.
/// The fallback for `router.reload` when there is no shared-engine router to reload on. Reports
/// an error when there is no route.
private func reloadCurrentRouteViaNavigate(context: PluginCallContext, callbackId: String) {
  let route = context.trust.currentRoute.trimmingCharacters(in: .whitespacesAndNewlines)
  guard !route.isEmpty else {
    RuntimeEnv.shared.logger.debug("[NativePlugin] reload/refresh ignored: no current route")
    resolvePluginCallback(
      context, callbackId: callbackId, success: false,
      resultJson: jsonErrorPayload("No current route to reload"))
    return
  }
  var np = ClientNavigateParams()
  np.screenID = route
  np.replace = true
  var cmd = ClientCommand()
  cmd.type = .navigate
  cmd.navigateParams = np
  handleProtoCommand(
    cmd,
    stateStore: context.stateStore,
    navigationListener: context.navigationListener,
    layoutCache: context.layoutCache,
    namespace: context.namespace,
    trust: context.trust,
    scheduler: context.scheduler
  )
  resolvePluginCallback(
    context, callbackId: callbackId, success: true,
    resultJson: jsonObjectLiteral(["status": "ok"]))
}

/// JSON-encodes `text` as a string literal (quotes, backslashes and control characters escaped).
func jsonStringLiteral(_ text: String) -> String {
  if let data = try? JSONSerialization.data(withJSONObject: [text]),
    let arr = String(data: data, encoding: .utf8),
    arr.count >= 2
  {
    return String(arr.dropFirst().dropLast())
  }
  return "\"\""
}

/// JSON-encodes `object` through `JSONSerialization`, so a value that came from a script, a server
/// or the OS can never break out of the payload handed back to the script runtime.
func jsonObjectLiteral(_ object: [String: Any]) -> String {
  if JSONSerialization.isValidJSONObject(object),
    let data = try? JSONSerialization.data(withJSONObject: object),
    let text = String(data: data, encoding: .utf8)
  {
    return text
  }
  return "{}"
}

/// `{"error": message}` built through `jsonObjectLiteral`.
func jsonErrorPayload(_ message: String) -> String {
  return jsonObjectLiteral(["error": message])
}

/// Request headers a script may never set on `http.fetch`: they carry ambient credentials or
/// are owned by the transport. Compared case-insensitively; `Sec-*` and `Proxy-*` are prefixes.
let forbiddenScriptRequestHeaders: Set<String> = [
  "cookie", "authorization", "host", "origin", "referer", "set-cookie", "content-length",
  "connection", "transfer-encoding",
]

func isForbiddenScriptRequestHeader(_ name: String) -> Bool {
  let lower = name.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
  return forbiddenScriptRequestHeaders.contains(lower) || lower.hasPrefix("sec-")
    || lower.hasPrefix("proxy-")
}

/// The `SecurityError` an untrusted route receives for a plugin method it may not call now, or
/// `nil`. Reading the clipboard is never allowed (it would expose what other apps copied). Writing
/// it (at most `maxClipboardSize` characters) and opening the share sheet are allowed only right
/// after a user gesture
/// (`hasUserActivation`, see `UserActivation`), as browsers require; the SHARE command then
/// consumes the gesture. Checked by `dispatchNativePluginCall` before any parameter is read or
/// command routed. The same rule as Android and web.
func untrustedRouteDenial(
  plugin: String, method: String, hasUserActivation: Bool = false, textLength: Int = 0
) -> String? {
  switch (plugin, method) {
  case ("clipboard", "readText"):
    return "SecurityError: Clipboard read is blocked on untrusted routes"
  case ("clipboard", "writeText"):
    if !hasUserActivation {
      return "SecurityError: Clipboard write on an untrusted route needs a user gesture"
    }
    // At most `maxClipboardSize` UTF-16 code units; a longer write is refused whole with the
    // CLIPBOARD command's message, never truncated (STATE_SEMANTICS.md §6).
    return textLength > SecurityConstants.maxClipboardSize
      ? "clipboard.writeText on an untrusted route is limited to 10000 characters" : nil
  case ("share", "send"):
    return hasUserActivation
      ? nil : "SecurityError: Share on an untrusted route needs a user gesture"
  case ("secureStorage", _):
    return "SecurityError: Aether.secureStorage is only available on trusted routes"
  case ("blobs", _):
    return "SecurityError: Aether.blobs is only available on trusted routes"
  default:
    return nil
  }
}

/// The sensitive capabilities an app a developer host opened in a session of its own
/// (`RouteTrust.sessionOrigin`) must ask for (`RuntimeEnv.capabilityConsent`). The same
/// names as Android's `CapabilityConsent`.
public enum Capability {
  public static let camera = "camera"
  public static let clipboardRead = "clipboard_read"
  public static let location = "location"
}

/// Runs `granted` once `capability` may be used under `trust`: right away (on the calling thread)
/// for the host's own routes, on the main actor after the user allows it for a session's app, and
/// never -- running `denied` instead -- when the user refuses or no consent handler is installed
/// to ask. Exactly one of the two runs, once, even if the host answers twice.
func withCapabilityConsent(
  _ capability: String,
  trust: RouteTrust,
  denied: @escaping () -> Void,
  granted: @escaping () -> Void
) {
  guard let origin = trust.sessionOrigin else {
    granted()
    return
  }
  guard let consent = RuntimeEnv.shared.capabilityConsent else {
    RuntimeEnv.shared.logger.warning(
      "[Security] No consent handler is installed; refusing \(capability, privacy: .public)"
    )
    denied()
    return
  }
  // Handed to the main actor and run there only, once.
  let outcome = UncheckedSendableBox(value: (denied: denied, granted: granted))
  let settled = CapabilityConsentSettled()
  onMainActor {
    consent(origin, capability) { allowed in
      guard settled.claim() else { return }
      if allowed {
        outcome.value.granted()
      } else {
        RuntimeEnv.shared.logger.warning(
          "[Security] The user refused \(capability, privacy: .public) to a session's app")
        outcome.value.denied()
      }
    }
  }
}

/// Makes a consent answer count once.
private final class CapabilityConsentSettled: @unchecked Sendable {
  private let lock = NSLock()
  private var settled = false

  func claim() -> Bool {
    lock.lock()
    defer { lock.unlock() }
    if settled { return false }
    settled = true
    return true
  }
}

private let defaultScriptFetchTimeoutMs: UInt32 = 30_000
private let maxScriptFetchTimeoutMs: UInt32 = 300_000
private let defaultScriptFetchMaxBytes = 256 * 1024
private let maxScriptFetchResponseHeaders = 128
private let maxScriptFetchResponseHeaderBytes = 32 * 1024

internal let crossOriginStrippedHeaders: Set<String> = [
  "authorization", "proxy-authorization", "cookie", "x-api-key", "x-goog-api-key",
  "last-event-id", "x-aether-platform", "x-aether-client-version",
]
private let redirectGetStrippedBodyHeaders: Set<String> = [
  "content-type", "content-encoding", "content-language", "content-location",
]

internal func sameHttpOrigin(_ a: URL, _ b: URL) -> Bool {
  let schemeA = a.scheme?.lowercased() ?? ""
  let schemeB = b.scheme?.lowercased() ?? ""
  let hostA = a.host?.lowercased() ?? ""
  let hostB = b.host?.lowercased() ?? ""
  let portA = a.port ?? (schemeA == "https" ? 443 : 80)
  let portB = b.port ?? (schemeB == "https" ? 443 : 80)
  return schemeA == schemeB && hostA == hostB && portA == portB
}

internal func isStrictLoopbackHost(_ host: String) -> Bool {
  let trimmed = host.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
  return trimmed == "127.0.0.1" || trimmed == "localhost" || trimmed == "::1" || trimmed == "[::1]"
}

private struct ScriptFetchError: LocalizedError, Sendable {
  let message: String
  var errorDescription: String? { message }
}

private struct ValidatedSecretHeaderRef: Sendable {
  let headerName: String
  let lower: String
  let secretKey: String
  let prefix: String
}

private func sanitizeScriptFetchResponseHeaders(
  _ raw: [AnyHashable: Any]?
) -> Result<[String: String], ScriptFetchError> {
  guard let raw else { return .success([:]) }
  var headers: [String: String] = [:]
  var count = 0
  var totalBytes = 0
  for (k, v) in raw {
    let keyStr = String(describing: k)
    let valStr = String(describing: v)
    count += 1
    totalBytes += keyStr.utf8.count + valStr.utf8.count
    if count > maxScriptFetchResponseHeaders || totalBytes > maxScriptFetchResponseHeaderBytes {
      return .failure(
        ScriptFetchError(
          message:
            "Response headers exceed maximum limit (\(maxScriptFetchResponseHeaders) headers / \(maxScriptFetchResponseHeaderBytes) bytes)"
        ))
    }
    let lower = keyStr.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    if lower.isEmpty || lower == "set-cookie" || lower == "set-cookie2" { continue }
    headers[lower] = valStr
  }
  return .success(headers)
}

/// The checks every hop of a script `http.fetch` must pass, the request the script issued and each
/// 3xx target alike, so an allowlisted endpoint cannot bounce the request to a host the route may
/// not reach or step it down to plain http.
struct ScriptFetchPolicy: Sendable {
  let trust: RouteTrust
  /// Scheme of the request (or `"https"` once any hop used HTTPS); no later hop may downgrade.
  var initialScheme: String
  /// Whether this fetch runs inside a native `.pb` MCP App guest (`connectDomains` applies, no redirects).
  var isMcpGuest: Bool = false
  /// The guest `StateStore` carrying `connectDomains`, when `isMcpGuest` is true.
  var stateStore: StateStore? = nil
  /// Optional explicit loopback override (in addition to `trust.allowLoopbackHttp` and
  /// `RuntimeEnv.shared.appPolicy.allowLoopbackHttp`). Only effective on trusted, non-guest,
  /// non-session routes for strict loopback hosts (`127.0.0.1`, `localhost`, `::1`).
  var allowLoopbackHttp: Bool = false

  /// The `SecurityError` message for a hop to `url`, or `nil` when the hop is allowed.
  func denialReason(for url: URL) -> String? {
    guard let scheme = url.scheme?.lowercased(), NormalizedRoute.webSchemes.contains(scheme) else {
      return "SecurityError: Only http(s) URLs may be fetched"
    }
    if initialScheme == "https" && scheme != "https" {
      return "SecurityError: Redirect from https to http is not allowed"
    }
    if scheme != "https" {
      let loopbackOptIn =
        allowLoopbackHttp || trust.allowLoopbackHttp || RuntimeEnv.shared.appPolicy.allowLoopbackHttp
      let allowLoopback =
        trust.isTrusted && !isMcpGuest && trust.sessionOrigin == nil && loopbackOptIn
        && isStrictLoopbackHost(url.host ?? "")
      if !RuntimeEnv.shared.isDevMode && !allowLoopback {
        return "SecurityError: Only https URLs may be fetched"
      }
    }
    if isMcpGuest {
      guard let store = stateStore, store.mcpAppIsConnectAllowed(url: url.absoluteString) else {
        return "SecurityError: Network request is blocked by MCP App connectDomains"
      }
      return nil
    }
    if !trust.isTrusted && !isRpcAllowed(url: url, allowedRpc: trust.allowedRpc) {
      return "SecurityError: Network request is blocked by the RPC allowlist"
    }
    return nil
  }
}

/// Redirect guard for script `http.fetch` tasks. URLSession follows 3xx responses on its own, so
/// every task carries one of these as its task-specific delegate and each redirect target is
/// checked against the same policy as the first hop; a denied hop is answered with `nil`, which
/// stops the redirect and delivers the 3xx response itself to the script. The instance installed
/// as `scriptFetchSession`'s own delegate has no policy and follows no redirect at all, so a task
/// that was started without its own guard fails closed.
final class ScriptFetchRedirectGuard: NSObject, URLSessionTaskDelegate, @unchecked Sendable {
  private let lock = NSLock()
  /// `nil` only on the session-level fallback.
  private var currentPolicy: ScriptFetchPolicy?
  private var secretHeaderAllowedHosts: [String: Set<String>]
  private let allowLoopbackForSecrets: Bool
  private var hasBlobBody: Bool
  private var rejectedRedirectError: String?

  var policy: ScriptFetchPolicy? {
    lock.lock()
    defer { lock.unlock() }
    return currentPolicy
  }

  var rejectedError: String? {
    lock.lock()
    defer { lock.unlock() }
    return rejectedRedirectError
  }

  init(
    policy: ScriptFetchPolicy?,
    secretHeaderAllowedHosts: [String: Set<String>] = [:],
    allowLoopbackForSecrets: Bool = false,
    hasBlobBody: Bool = false
  ) {
    self.currentPolicy = policy
    self.secretHeaderAllowedHosts = secretHeaderAllowedHosts
    self.allowLoopbackForSecrets = allowLoopbackForSecrets
    self.hasBlobBody = hasBlobBody
    super.init()
  }

  func urlSession(
    _ session: URLSession,
    task: URLSessionTask,
    willPerformHTTPRedirection response: HTTPURLResponse,
    newRequest request: URLRequest,
    completionHandler: @escaping (URLRequest?) -> Void
  ) {
    lock.lock()
    if response.url?.scheme?.lowercased() == "https" {
      currentPolicy?.initialScheme = "https"
    }
    let activePolicy = currentPolicy
    lock.unlock()

    guard let policy = activePolicy, let target = request.url else {
      RuntimeEnv.shared.logger.error(
        "[Security] Redirect blocked: fetch task carries no policy")
      completionHandler(nil)
      return
    }
    if policy.isMcpGuest {
      RuntimeEnv.shared.logger.error(
        "[Security] Redirect blocked: MCP App guest fetch does not follow HTTP redirects")
      completionHandler(nil)
      return
    }
    if let reason = policy.denialReason(for: target) {
      RuntimeEnv.shared.logger.error(
        "[Security] Redirect blocked: \(reason, privacy: .public)")
      completionHandler(nil)
      return
    }
    if target.scheme?.lowercased() == "https" {
      lock.lock()
      currentPolicy?.initialScheme = "https"
      lock.unlock()
    }
    lock.lock()
    let activeSecrets = secretHeaderAllowedHosts
    let currentHasBlobBody = hasBlobBody
    lock.unlock()
    let sourceURL = response.url ?? task.currentRequest?.url ?? task.originalRequest?.url
    let isCrossOrigin = sourceURL.map { !sameHttpOrigin($0, target) } ?? true
    if currentHasBlobBody && (response.statusCode == 307 || response.statusCode == 308)
      && isCrossOrigin
    {
      let msg = "SecurityError: cross-origin redirect with blob body is not allowed"
      lock.lock()
      rejectedRedirectError = msg
      lock.unlock()
      RuntimeEnv.shared.logger.error("[Security] Redirect blocked: \(msg, privacy: .public)")
      completionHandler(nil)
      return
    }
    var mutableRequest = request
    if isCrossOrigin,
      let fields = mutableRequest.allHTTPHeaderFields
    {
      for key in fields.keys {
        let lower = key.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if crossOriginStrippedHeaders.contains(lower) && activeSecrets[lower] == nil {
          mutableRequest.setValue(nil, forHTTPHeaderField: key)
        }
      }
    }
    if !activeSecrets.isEmpty {
      let nextScheme = target.scheme?.lowercased() ?? ""
      let nextHost = target.host ?? ""
      let normNext = SecureStorageRegistry.normalizeHost(nextHost)
      let nextSchemeOk =
        nextScheme == "https"
        || (nextScheme == "http" && allowLoopbackForSecrets && isStrictLoopbackHost(nextHost))
      var toStrip: Set<String> = []
      for (lower, allowedSet) in activeSecrets {
        if !nextSchemeOk || normNext == nil || !allowedSet.contains(normNext!) {
          toStrip.insert(lower)
        }
      }
      if !toStrip.isEmpty {
        if let fields = mutableRequest.allHTTPHeaderFields {
          for key in fields.keys
          where toStrip.contains(key.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()) {
            mutableRequest.setValue(nil, forHTTPHeaderField: key)
          }
        }
        lock.lock()
        for lower in toStrip {
          // Keep an empty-set tombstone so a header stripped on an earlier hop stays stripped
          // permanently even if URLSession replays it on a subsequent redirect hop.
          secretHeaderAllowedHosts[lower] = []
        }
        lock.unlock()
      }
    }
    if [301, 302, 303].contains(response.statusCode) {
      let switchedToGet =
        mutableRequest.httpMethod?.uppercased() == "GET" || mutableRequest.httpBody == nil
      if currentHasBlobBody || switchedToGet {
        if currentHasBlobBody {
          lock.lock()
          hasBlobBody = false
          lock.unlock()
          let methodUpper = mutableRequest.httpMethod?.uppercased() ?? ""
          if methodUpper != "GET" && methodUpper != "HEAD" {
            mutableRequest.httpMethod = "GET"
          }
        }
        mutableRequest.httpBody = nil
        mutableRequest.httpBodyStream = nil
        if let fields = mutableRequest.allHTTPHeaderFields {
          for key in fields.keys {
            let lower = key.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
            if redirectGetStrippedBodyHeaders.contains(lower) || lower == "content-length"
              || lower == "transfer-encoding"
            {
              mutableRequest.setValue(nil, forHTTPHeaderField: key)
            }
          }
        }
      }
    }
    completionHandler(mutableRequest)
  }
}

/// Per-task delegate combining `ScriptFetchRedirectGuard` with streaming `maxBytes` enforcement,
/// wall-clock timeout handling, and sanitized response header extraction.
internal final class ScriptFetchTaskDelegate: NSObject, URLSessionDataDelegate, @unchecked Sendable {
  struct Outcome: Sendable {
    let status: Int
    let body: String
    let headers: [String: String]
  }

  struct BlobResponseTarget: Sendable {
    let store: StateStore
    let owner: BlobOwner
  }

  private let redirectGuard: ScriptFetchRedirectGuard
  private let maxBytes: Int64
  private let responseBlobTarget: BlobResponseTarget?
  private let onComplete: @Sendable (Int, Result<Outcome, Error>, Bool) -> Void
  private let lock = NSLock()
  private var httpResponse: HTTPURLResponse?
  private var buffer = Data()
  private var receivedBytes: Int64 = 0
  private var tempFileURL: URL?
  private var tempFileHandle: FileHandle?
  private var overflowError: String?
  private var timedOut = false
  private var timeoutWorkItem: DispatchWorkItem?
  private var finished = false

  init(
    policy: ScriptFetchPolicy,
    maxBytes: Int64,
    secretHeaderAllowedHosts: [String: Set<String>] = [:],
    allowLoopbackForSecrets: Bool = false,
    hasBlobBody: Bool = false,
    responseBlobTarget: BlobResponseTarget? = nil,
    onComplete: @escaping @Sendable (Int, Result<Outcome, Error>, Bool) -> Void
  ) {
    self.redirectGuard = ScriptFetchRedirectGuard(
      policy: policy,
      secretHeaderAllowedHosts: secretHeaderAllowedHosts,
      allowLoopbackForSecrets: allowLoopbackForSecrets,
      hasBlobBody: hasBlobBody)
    self.maxBytes = maxBytes
    self.responseBlobTarget = responseBlobTarget
    self.onComplete = onComplete
    super.init()
  }

  deinit {
    try? tempFileHandle?.close()
    if let url = tempFileURL {
      try? FileManager.default.removeItem(at: url)
    }
  }

  func startTimeout(milliseconds: UInt32, task: URLSessionTask) {
    guard milliseconds > 0 else { return }
    let work = DispatchWorkItem { [weak self, weak task] in
      guard let self else { return }
      if self.markTimedOut() {
        task?.cancel()
      }
    }
    lock.lock()
    if finished {
      lock.unlock()
      return
    }
    timeoutWorkItem?.cancel()
    timeoutWorkItem = work
    lock.unlock()
    DispatchQueue.global(qos: .utility).asyncAfter(
      deadline: .now() + .milliseconds(Int(milliseconds)), execute: work)
  }

  @discardableResult
  func markTimedOut() -> Bool {
    lock.lock()
    defer { lock.unlock() }
    if finished { return false }
    timedOut = true
    return true
  }

  func urlSession(
    _ session: URLSession,
    task: URLSessionTask,
    willPerformHTTPRedirection response: HTTPURLResponse,
    newRequest request: URLRequest,
    completionHandler: @escaping (URLRequest?) -> Void
  ) {
    redirectGuard.urlSession(
      session, task: task, willPerformHTTPRedirection: response, newRequest: request,
      completionHandler: completionHandler)
  }

  func urlSession(
    _ session: URLSession,
    dataTask: URLSessionDataTask,
    didReceive response: URLResponse,
    completionHandler: @escaping (URLSession.ResponseDisposition) -> Void
  ) {
    let maxBytes = self.maxBytes
    let httpResp = response as? HTTPURLResponse
    let headerCheck = sanitizeScriptFetchResponseHeaders(httpResp?.allHeaderFields)
    lock.lock()
    httpResponse = httpResp
    if case .failure(let err) = headerCheck {
      overflowError = err.message
      lock.unlock()
      completionHandler(.cancel)
      return
    }
    if let rejected = redirectGuard.rejectedError {
      overflowError = rejected
      lock.unlock()
      completionHandler(.cancel)
      return
    }
    if response.expectedContentLength > maxBytes {
      overflowError = "Response exceeds maxBytes (\(maxBytes) bytes)"
      lock.unlock()
      completionHandler(.cancel)
      return
    }
    lock.unlock()
    completionHandler(.allow)
  }

  func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
    let maxBytes = self.maxBytes
    let spillToDisk = self.responseBlobTarget != nil
    lock.lock()
    if overflowError != nil || finished {
      lock.unlock()
      return
    }
    let nextBytes = receivedBytes + Int64(data.count)
    if nextBytes > maxBytes {
      overflowError = "Response exceeds maxBytes (\(maxBytes) bytes)"
      buffer.removeAll(keepingCapacity: false)
      let fh = tempFileHandle
      let url = tempFileURL
      tempFileHandle = nil
      tempFileURL = nil
      lock.unlock()
      try? fh?.close()
      if let url { try? FileManager.default.removeItem(at: url) }
      dataTask.cancel()
      return
    }
    if spillToDisk {
      if let fh = tempFileHandle {
        do {
          try fh.write(contentsOf: data)
          receivedBytes = nextBytes
          lock.unlock()
        } catch {
          overflowError = "Failed to write response blob"
          let url = tempFileURL
          tempFileHandle = nil
          tempFileURL = nil
          lock.unlock()
          try? fh.close()
          if let url { try? FileManager.default.removeItem(at: url) }
          dataTask.cancel()
        }
        return
      }
      if nextBytes > Int64(AetherBlobRegistry.tempFileThresholdBytes) {
        var createdURL: URL? = nil
        var createdFH: FileHandle? = nil
        do {
          let dst = try AetherBlobRegistry.createTempFileURL(subdirectory: "aether_blobs")
          createdURL = dst
          FileManager.default.createFile(atPath: dst.path, contents: nil)
          let fh = try FileHandle(forWritingTo: dst)
          createdFH = fh
          if !buffer.isEmpty {
            try fh.write(contentsOf: buffer)
          }
          try fh.write(contentsOf: data)
          buffer.removeAll(keepingCapacity: false)
          tempFileURL = dst
          tempFileHandle = fh
          receivedBytes = nextBytes
          lock.unlock()
        } catch {
          overflowError = "Failed to write response blob"
          buffer.removeAll(keepingCapacity: false)
          tempFileHandle = nil
          tempFileURL = nil
          lock.unlock()
          try? createdFH?.close()
          if let url = createdURL { try? FileManager.default.removeItem(at: url) }
          dataTask.cancel()
        }
        return
      }
    }
    buffer.append(data)
    receivedBytes = nextBytes
    lock.unlock()
  }

  func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
    lock.lock()
    if finished {
      lock.unlock()
      return
    }
    finished = true
    let overflow = overflowError ?? redirectGuard.rejectedError
    let wasTimedOut = timedOut
    let work = timeoutWorkItem
    timeoutWorkItem = nil
    let resp = httpResponse
    let bytes = buffer
    let totalBytes = receivedBytes
    let fh = tempFileHandle
    let tmpURL = tempFileURL
    buffer.removeAll(keepingCapacity: false)
    tempFileHandle = nil
    tempFileURL = nil
    lock.unlock()
    work?.cancel()
    try? fh?.close()

    let cleanupTemp: () -> Void = {
      if let tmpURL { try? FileManager.default.removeItem(at: tmpURL) }
    }

    let taskID = task.taskIdentifier
    if let overflow {
      cleanupTemp()
      onComplete(taskID, .failure(ScriptFetchError(message: overflow)), false)
      return
    }
    if wasTimedOut {
      cleanupTemp()
      onComplete(
        taskID,
        .failure(ScriptFetchError(message: "TimeoutError: The operation timed out.")),
        false)
      return
    }
    if let error {
      cleanupTemp()
      let nsErr = error as NSError
      let isCancelled = nsErr.domain == NSURLErrorDomain && nsErr.code == NSURLErrorCancelled
      if nsErr.domain == NSURLErrorDomain && nsErr.code == NSURLErrorTimedOut {
        onComplete(
          taskID,
          .failure(ScriptFetchError(message: "TimeoutError: \(error.localizedDescription)")),
          false)
      } else {
        onComplete(taskID, .failure(error), isCancelled)
      }
      return
    }
    let headers: [String: String]
    switch sanitizeScriptFetchResponseHeaders(resp?.allHeaderFields) {
    case .success(let sanitized):
      headers = sanitized
    case .failure(let err):
      cleanupTemp()
      onComplete(taskID, .failure(err), false)
      return
    }
    if let blobTarget = responseBlobTarget {
      let contentType = headers["content-type"] ?? "application/octet-stream"
      do {
        let handle: BlobHandle
        if let tmpURL {
          handle = try AetherBlobRegistry.shared.registerOwnedTempFile(
            store: blobTarget.store,
            tempURL: tmpURL,
            byteLength: totalBytes,
            mimeType: contentType,
            owner: blobTarget.owner)
        } else {
          handle = try AetherBlobRegistry.shared.register(
            store: blobTarget.store,
            data: bytes,
            mimeType: contentType,
            owner: blobTarget.owner)
        }
        onComplete(
          taskID,
          .success(
            Outcome(
              status: resp?.statusCode ?? 200,
              body: AetherBlobRegistry.handleToJson(handle),
              headers: headers)),
          false)
      } catch {
        onComplete(
          taskID,
          .failure(ScriptFetchError(message: error.localizedDescription)),
          false)
      }
      return
    }
    let body = String(data: bytes, encoding: .utf8) ?? ""
    onComplete(taskID, .success(Outcome(status: resp?.statusCode ?? 200, body: body, headers: headers)), false)
  }
}

/// The one session every script `http.fetch` goes through: ephemeral with `urlCache = nil`, so
/// nothing a script fetches shares cookies, credentials, or cached responses across routes or with
/// the host app's own traffic. Each task installs its own `ScriptFetchTaskDelegate`; the
/// session-level one only ever sees a task that did not.
let scriptFetchSession: URLSession = {
  let config = URLSessionConfiguration.ephemeral
  config.httpShouldSetCookies = false
  config.httpCookieAcceptPolicy = .never
  config.urlCache = nil
  return URLSession(
    configuration: config, delegate: ScriptFetchRedirectGuard(policy: nil), delegateQueue: nil)
}()

/// Runs the device biometric prompt for the `biometrics.authenticate` plugin call.
///
/// Fails closed with `Unsupported plugin` when LocalAuthentication is not linkable on this
/// platform; there is deliberately no simulated success path.
private func performBiometricAuthentication(
  reason: String, completion: @escaping @Sendable (_ success: Bool, _ error: String?) -> Void
) {
  #if canImport(LocalAuthentication)
    let context = LAContext()
    var availabilityError: NSError?
    guard
      context.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: &availabilityError)
    else {
      completion(false, availabilityError?.localizedDescription ?? "Biometrics unavailable")
      return
    }
    context.evaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, localizedReason: reason) {
      success, error in
      completion(success, success ? nil : (error?.localizedDescription ?? "Authentication failed"))
    }
  #else
    completion(false, "Unsupported plugin biometrics")
  #endif
}

// MARK: - Plugin callback resolution

/// Everything a plugin call needs to be dispatched -- and, when its callback's continuation
/// queues further plugin calls, everything *those* need to be dispatched under the same trust and
/// canvas context. Built once per `dispatchNativePluginCall` and carried through the callback.
public struct PluginCallContext: @unchecked Sendable {
  public let engine: AotEngine
  public let trust: RouteTrust
  public let stateStore: StateStore
  public let navigationListener: NavigationListener?
  public let layoutCache: LayoutCache?
  public let namespace: String
  public let scheduler: ActionScheduler?
  /// Number of callback → plugin-call hops that led to this call; see `maxPluginChainDepth`.
  public var chainDepth: Int

  public init(
    engine: AotEngine,
    trust: RouteTrust,
    stateStore: StateStore,
    navigationListener: NavigationListener? = nil,
    layoutCache: LayoutCache? = nil,
    namespace: String = "global",
    scheduler: ActionScheduler? = nil,
    chainDepth: Int = 0
  ) {
    self.engine = engine
    self.trust = trust
    self.stateStore = stateStore
    self.navigationListener = navigationListener
    self.layoutCache = layoutCache
    self.namespace = namespace
    self.scheduler = scheduler
    self.chainDepth = chainDepth
  }
}

/// The one executor every plugin callback is resolved on -- the counterpart of Android's
/// single-thread `jsDispatcher` (AetherHost.kt `resolveCallbackOnJsThread`).
///
/// `AotEngine.resolvePluginCallback*` is itself thread-safe: it posts a job to the Boa script
/// thread and blocks until the realm has run the continuation (boa_runtime.rs `post` / `wait`),
/// and the engine's pending-call queue is a `Mutex`. Funnelling through one serial queue buys two
/// things on top of that: resolutions keep the order they were requested in regardless of which
/// thread produced them (main, a `URLSession` delegate queue, LocalAuthentication's queue, a
/// timer), and no caller -- in particular the main thread -- ever waits on the script thread.
let pluginCallbackQueue = DispatchQueue(
  label: "com.google.aetherux.plugin_callbacks", qos: .userInitiated)

/// Longest chain of *synchronous* callback → plugin call → callback hops: hops whose plugin
/// resolves its callback before `dispatchNativePluginCall` returns (`haptic.trigger`,
/// `clipboard.writeText`, a parameter rejection). A continuation that always queues another such
/// call would otherwise keep `pluginCallbackQueue` busy forever; beyond this depth the calls are
/// dropped with one error log. A plugin that resolves later -- a timer firing, a network response,
/// a picker result -- starts a fresh chain, exactly as a JS `setTimeout` callback starts a fresh
/// stack, so a countdown built from chained timers is not cut off. Sixteen is far above anything
/// a real flow needs (a fetch that chains a timer that chains a toast is three).
let maxPluginChainDepth = SecurityConstants.maxRecursionDepthTrusted

/// Open while `dispatchNativePluginCall` is running the plugin, closed when it returns. A plugin
/// that resolves while the window is open made a synchronous hop (counted against
/// `maxPluginChainDepth`); one that resolves after it closed did not. Read from whichever thread
/// the plugin resolves on, hence the lock.
private final class PluginDispatchWindow: @unchecked Sendable {
  private let lock = NSLock()
  private var open = true

  var isOpen: Bool {
    lock.lock()
    defer { lock.unlock() }
    return open
  }

  func close() {
    lock.lock()
    open = false
    lock.unlock()
  }
}

/// Resolves `callbackId` in the script runtime and dispatches every plugin call the continuation
/// queued, under `context`. Every plugin callback in the SDK goes through here; nothing else may
/// call `engine.resolvePluginCallback` directly.
///
/// The flush matters: a continuation typically chains into another plugin call (`await fetch`
/// then `setTimeout`, a picker result then `share.send`). `resolvePluginCallback` alone leaves
/// those in the engine's pending queue until the next unrelated script response drains it, which
/// could be never. `resolvePluginCallbackAndFlush` returns them immediately. The queue is
/// engine-wide, so a call queued by a concurrent script may be flushed here too -- exactly as it
/// would be by whichever script response happened to drain it, which is the pre-existing model.
public func resolvePluginResult(
  _ context: PluginCallContext, _ result: ClientPluginResult
) {
  guard !result.callbackID.isEmpty else { return }
  pluginCallbackQueue.async {
    let resultBytes = result.serializedData()
    guard !resultBytes.isEmpty else { return }
    let bytes = context.engine.resolvePluginResultAndFlush(resultBytes: resultBytes)
    // The continuation may have navigated (router queue) or written state; same wake-up as after
    // a script action.
    wakeCanvasDrain()
    McpAppGuestRegistry.shared.notifyOutbox(for: context.stateStore)
    guard let response = try? ClientScriptExecutionResponse(serializedBytes: bytes),
      !response.pluginCalls.isEmpty
    else { return }
    guard context.chainDepth < maxPluginChainDepth else {
      RuntimeEnv.shared.logger.error(
        "[NativePlugin] Dropping \(response.pluginCalls.count) chained plugin call(s): callback chain exceeded depth \(maxPluginChainDepth)"
      )
      return
    }
    var next = context
    next.chainDepth += 1
    for call in response.pluginCalls {
      dispatchNativePluginCall(call: call, context: next)
    }
  }
}

public func resolvePluginCallback(
  _ context: PluginCallContext, callbackId: String, success: Bool, resultJson: String
) {
  guard !callbackId.isEmpty else { return }
  var res = ClientPluginResult()
  res.callbackID = callbackId
  if !success {
    if let data = resultJson.data(using: .utf8),
      let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
      let err = obj["error"] as? String
    {
      res.payload = .error(err)
    } else {
      res.payload = .error(resultJson)
    }
  } else {
    res.payload = .ack(.pluginAckStatusSuccess)
  }
  resolvePluginResult(context, res)
}

public func dispatchNativePluginCall(
  call: ClientPluginCall,
  engine: AotEngine,
  trust: RouteTrust,
  stateStore: StateStore,
  navigationListener: NavigationListener? = nil,
  layoutCache: LayoutCache? = nil,
  namespace: String = "global",
  scheduler: ActionScheduler? = nil
) {
  dispatchNativePluginCall(
    call: call,
    context: PluginCallContext(
      engine: engine, trust: trust, stateStore: stateStore,
      navigationListener: navigationListener, layoutCache: layoutCache,
      namespace: namespace, scheduler: scheduler))
}

/// Decodes a serialized `ClientScriptExecutionResponse` and dispatches any queued plugin calls.
public func dispatchScriptExecutionPluginCalls(
  responseBytes: Data,
  engine: AotEngine,
  trust: RouteTrust,
  stateStore: StateStore,
  navigationListener: NavigationListener? = nil,
  layoutCache: LayoutCache? = nil,
  namespace: String = "global",
  scheduler: ActionScheduler? = nil
) {
  guard !responseBytes.isEmpty,
    let response = try? ClientScriptExecutionResponse(serializedBytes: responseBytes),
    !response.pluginCalls.isEmpty
  else { return }
  let context = PluginCallContext(
    engine: engine, trust: trust, stateStore: stateStore,
    navigationListener: navigationListener, layoutCache: layoutCache,
    namespace: namespace, scheduler: scheduler)
  for call in response.pluginCalls {
    dispatchNativePluginCall(call: call, context: context)
  }
}

/// Typed counterpart of `untrustedRouteDenial(plugin:method:)`: the same methods, the same
/// messages, decided from the typed request so no parameter has to be read first.
func untrustedRouteDenial(
  _ request: ClientPluginCall.OneOf_Request, hasUserActivation: Bool = false
) -> String? {
  switch request {
  case .clipboard(let req):
    return untrustedRouteDenial(
      plugin: "clipboard", method: req.action == .read ? "readText" : "writeText",
      hasUserActivation: hasUserActivation, textLength: req.text.utf16.count)
  case .share:
    return untrustedRouteDenial(
      plugin: "share", method: "send", hasUserActivation: hasUserActivation)
  case .blobStat:
    return untrustedRouteDenial(plugin: "blobs", method: "stat")
  case .blobRelease:
    return untrustedRouteDenial(plugin: "blobs", method: "release")
  case .blobUrl:
    return untrustedRouteDenial(plugin: "blobs", method: "url")
  default:
    return nil
  }
}

/// `plugin.method` spelling of a typed request, for logs. These are the script API's names
/// (`aether.clipboard.readText` and so on), so a log line reads the same as the call that made it.
func pluginCallName(_ request: ClientPluginCall.OneOf_Request) -> String {
  switch request {
  case .routerPush: return "router.push"
  case .routerReplace: return "router.replace"
  case .routerPop: return "router.pop"
  case .routerReload: return "router.reload"
  case .routerUpdateLocation: return "router.updateLocation"
  case .routerLocationSubscribe: return "router.locationSubscribe"
  case .routerLocationUnsubscribe: return "router.locationUnsubscribe"
  case .systemRefresh: return "system.refresh"
  case .openURL: return "open_url.open"
  case .camera: return "camera"
  case .location: return "location.getCurrentLocation"
  case .biometricAuth: return "biometrics.authenticate"
  case .timerSet: return "timer.setTimeout"
  case .timerClear: return "timer.clearTimeout"
  case .httpFetch: return "http.fetch"
  case .clipboard(let req):
    return req.action == .read ? "clipboard.readText" : "clipboard.writeText"
  case .dialog: return "dialog.show"
  case .haptic: return "haptic.trigger"
  case .share: return "share.send"
  case .focus: return "focus.request"
  case .filePicker: return "device.showFilePicker"
  case .nodeMethod: return "node"
  case .setLocale: return "i18n.setLocale"
  case .sseSubscribe: return "sse.subscribe"
  case .sseUnsubscribe: return "sse.unsubscribe"
  case .hostInvoke: return "host.invoke"
  case .httpAbort: return "http.abort"
  case .secureStorageSet: return "secureStorage.set"
  case .secureStorageHas: return "secureStorage.has"
  case .secureStorageRemove: return "secureStorage.remove"
  case .blobStat: return "blobs.stat"
  case .blobRelease: return "blobs.release"
  case .blobUrl: return "blobs.url"
  }
}

/// Dispatches a typed `PluginCall` -- the one implementation every script plugin call goes
/// through. The request's own fields are read directly, as on Android (`NativePlugins.kt`); there
/// is no JSON step in between, so nothing the proto carries (a haptic pattern, a dialog type, a
/// screen transition, a set_locale expression) is lost on the way to the command it becomes.
public func dispatchNativePluginCall(
  call: ClientPluginCall,
  context: PluginCallContext
) {
  let callbackId = call.callbackID
  let trust = context.trust
  let store = context.stateStore
  let scheduler = context.scheduler
  let logger = RuntimeEnv.shared.logger

  // See `maxPluginChainDepth`: closed as soon as this dispatch returns.
  let dispatchWindow = PluginDispatchWindow()
  defer { dispatchWindow.close() }

  /// Resolves the callback (when one exists) with a ready-made JSON literal. A resolution after
  /// the dispatch returned (timer, network, UI) starts a fresh chain; one during it extends the
  /// current chain.
  @Sendable func resolveJson(success: Bool, _ resultJson: String) {
    var next = context
    if !dispatchWindow.isOpen { next.chainDepth = 0 }
    resolvePluginCallback(next, callbackId: callbackId, success: success, resultJson: resultJson)
  }
  /// Resolves with a payload built through `jsonObjectLiteral`.
  @Sendable func resolve(success: Bool, _ payload: [String: Any]) {
    resolveJson(success: success, jsonObjectLiteral(payload))
  }
  @Sendable func reject(_ message: String) {
    resolve(success: false, ["error": message])
  }
  /// Routes a typed command through the proto dispatcher under this call's trust.
  func route(_ cmd: ClientCommand) {
    handleProtoCommand(
      cmd,
      stateStore: store,
      navigationListener: context.navigationListener,
      layoutCache: context.layoutCache,
      namespace: context.namespace,
      trust: trust,
      scheduler: scheduler
    )
  }

  guard let request = call.request else {
    // Nothing to dispatch; the caller is still answered rather than left waiting.
    reject("Unsupported plugin call")
    return
  }
  let name = pluginCallName(request)
  logger.debug("[NativePlugin] Invoked \(name, privacy: .public)")

  if !trust.isTrusted || McpAppGuestRegistry.shared.isGuest(store),
    let denial = untrustedRouteDenial(
      request, hasUserActivation: UserActivation.shared.isActive(for: store))
  {
    logger.error("[Security] \(name, privacy: .public) is blocked on untrusted route")
    reject(denial)
    return
  }

  switch request {
  case .openURL(let req):
    guard let url = URL(string: req.url) else {
      reject("Invalid url parameters")
      return
    }
    if let guestHandle = McpAppGuestRegistry.shared.handle(for: store) {
      guard let scheme = url.scheme?.lowercased(), scheme == "http" || scheme == "https" else {
        reject("SecurityError: Only http(s) links are allowed in MCP App guests")
        return
      }
      DispatchQueue.main.async {
        guestHandle.onOpenLink(url.absoluteString)
        resolve(success: true, ["status": "success"])
      }
      return
    }
    if !trust.allowsScheme(of: req.url) {
      logger.error("[Security] URL scheme not in allowlist for open_url")
      reject("SecurityError: URL scheme is not allowed")
      return
    }
    DispatchQueue.main.async {
      PlatformShim.openURL(url) { success in
        resolve(success: success, ["status": success ? "success" : "failed"])
      }
    }

  case .clipboard(let req):
    if req.action == .read {
      let targetStateKey = req.targetStateKey
      let targetBinding = req.targetBinding
      // A session's app asks the user first (`withCapabilityConsent`).
      withCapabilityConsent(
        Capability.clipboardRead, trust: trust,
        denied: { reject("NotAllowedError: the user did not allow this app to read the clipboard") }
      ) {
        // One pasteboard read serves the state writes and the callback alike; UIPasteboard
        // access shows the paste banner, so it must not happen twice per call.
        onMainActor {
          let clipText = commandPasteboard().string ?? ""
          if !targetStateKey.isEmpty {
            store.setState(key: targetStateKey, value: clipText)
          }
          if !targetBinding.isEmpty {
            store.setState(key: targetBinding, value: clipText)
          }
          resolve(success: true, ["text": clipText])
        }
      }
    } else {
      var cmd = ClientCommand()
      cmd.type = .clipboard
      cmd.clipboardParams = req
      route(cmd)
      resolve(success: true, ["status": "success"])
    }

  case .dialog(let req):
    // Passed through as sent: the DIALOG command applies the same defaults Android's plugin does
    // (no type + a target node is CUSTOM, otherwise ALERT; an empty title is "Alert"/"Confirm").
    var cmd = ClientCommand()
    cmd.type = .dialog
    cmd.dialogParams = req
    route(cmd)
    resolve(success: true, ["status": "ok"])

  case .haptic(let req):
    // The pattern is the script's own (`aether.haptics(type)`); only the numbers are clamped, so
    // an out-of-range value reaches `Float`/`Int32` without trapping.
    var hp = req
    hp.intensity = hp.intensity.isFinite ? min(max(hp.intensity, 0), 1) : 0
    hp.durationMs = Int32(clamping: clampedMilliseconds(Double(req.durationMs)))
    var cmd = ClientCommand()
    cmd.type = .haptic
    cmd.hapticParams = hp
    route(cmd)
    resolve(success: true, ["status": "ok"])

  case .share(let req):
    if !req.blobID.isEmpty {
      if !trust.isTrusted || McpAppGuestRegistry.shared.isGuest(store) {
        reject("SecurityError: sharing blobs is only available on trusted routes")
        return
      }
      guard AetherBlobRegistry.isValidBlobId(req.blobID) else {
        reject("share: blobId is invalid")
        return
      }
    }
    var cmd = ClientCommand()
    cmd.type = .share
    cmd.shareParams = req
    route(cmd)
    resolve(success: true, ["status": "ok"])

  case .focus(let req):
    // Same as Android: a focus request without a target is an error, not a no-op success.
    guard !req.targetNodeID.isEmpty else {
      reject("targetId empty")
      return
    }
    var cmd = ClientCommand()
    cmd.type = .focusNode
    cmd.focusNodeParams = req
    route(cmd)
    resolve(success: true, ["status": "ok"])

  case .routerPush(let req):
    if !trust.allowsScheme(of: req.path) {
      logger.error("[Security] Navigation scheme not in allowlist for router.push")
      reject("SecurityError: Unsafe navigation scheme")
      return
    }
    var np = ClientNavigateParams()
    np.screenID = req.path
    // The proto's transition enum, carried as is (the JSON shim used to keep only `fade`).
    np.transition = req.transition
    var cmd = ClientCommand()
    cmd.type = .navigate
    cmd.navigateParams = np
    route(cmd)
    resolve(success: true, ["status": "ok"])

  case .routerReplace(let req):
    if !trust.allowsScheme(of: req.path) {
      logger.error("[Security] Navigation scheme not in allowlist for router.replace")
      reject("SecurityError: Unsafe navigation scheme")
      return
    }
    var np = ClientNavigateParams()
    np.screenID = req.path
    np.replace = true
    np.transition = req.transition
    var cmd = ClientCommand()
    cmd.type = .navigate
    cmd.navigateParams = np
    route(cmd)
    resolve(success: true, ["status": "ok"])

  case .routerPop:
    if RouterLocationRegistry.shared.pop(for: store) {
      resolve(success: true, ["status": "ok"])
      return
    }
    var np = ClientNavigateParams()
    np.historyDelta = -1
    var cmd = ClientCommand()
    cmd.type = .navigate
    cmd.navigateParams = np
    route(cmd)
    resolve(success: true, ["status": "ok"])

  case .routerUpdateLocation(let req):
    let seedRoute: String
    if let seeded = store.getState(key: "_aether_loc_route"), !seeded.isEmpty {
      seedRoute = seeded
    } else if !trust.currentRoute.isEmpty {
      seedRoute = trust.currentRoute
    } else {
      seedRoute = store.getState(key: "sys.active_route") ?? ""
    }
    let rawTitle = ViewportRegistry.shared.viewportState(for: store)?.getTitle() ?? ""
    let initialTitle: String? = rawTitle.isEmpty ? nil : rawTitle
    let allowTitle = trust.isTrusted && !McpAppGuestRegistry.shared.isGuest(store)
    let titleCallback: (@Sendable (String) -> Void)?
    if allowTitle, let navListener = context.navigationListener {
      titleCallback = { [weak navListener] nextTitle in
        DispatchQueue.main.async {
          navListener?.onTitleChanged(title: nextTitle)
        }
      }
    } else {
      titleCallback = nil
    }
    let isTitleAllowedNow: (@Sendable () -> Bool)? = allowTitle
      ? { @Sendable [weak store] in
        guard let store else { return false }
        return RouteTrustRegistry.shared.trust(for: store).isTrusted
          && !McpAppGuestRegistry.shared.isGuest(store)
      }
      : nil
    _ = RouterLocationRegistry.shared.update(
      for: store,
      seedRoute: seedRoute,
      initialTitle: initialTitle,
      search: req.search,
      hash: req.hash,
      stateJson: req.stateJson,
      hasTitle: req.hasTitle,
      title: req.title,
      replace: req.replace,
      allowTitle: allowTitle,
      isTitleAllowedNow: isTitleAllowedNow,
      onTitleChanged: titleCallback)

  case .routerLocationSubscribe(let req):
    let subId = req.subscriptionID
    guard !subId.isEmpty, !callbackId.isEmpty else { return }
    let ns = context.namespace
    RouterLocationRegistry.shared.subscribe(for: store, subscriptionId: subId) {
      [weak store, weak engine = context.engine, weak nav = context.navigationListener,
       weak cache = context.layoutCache, weak sched = context.scheduler] envelope in
      guard let store, let engine else { return }
      let liveTrust = RouteTrustRegistry.shared.trust(for: store)
      let next = PluginCallContext(
        engine: engine,
        trust: liveTrust,
        stateStore: store,
        navigationListener: nav,
        layoutCache: cache,
        namespace: ns,
        scheduler: sched,
        chainDepth: 0)
      let res = ClientPluginResult(
        callbackID: callbackId, payload: .http(status: 200, body: envelope, headers: [:]))
      resolvePluginResult(next, res)
    }

  case .routerLocationUnsubscribe(let req):
    if !req.subscriptionID.isEmpty {
      RouterLocationRegistry.shared.unsubscribe(for: store, subscriptionId: req.subscriptionID)
    }

  case .routerReload:
    // Parity with Android (AetherHost.kt): reload the current route on the
    // shared engine's router and wake the drain, which turns the `ReloadScreen` into the
    // canvas' `onRefreshRequired`. The Rust `reload()` throws when its back stack is empty
    // (static mode, nothing bootstrapped or pushed); the NAVIGATE-replace of the host's
    // current route is then the only way to re-fetch it.
    do {
      try getOrCreateAotEngine(for: store).getRouter().reload()
      wakeCanvasDrain()
      resolve(success: true, ["status": "ok"])
    } catch {
      if McpAppGuestRegistry.shared.isGuest(store) {
        resolve(success: true, ["status": "ok"])
        return
      }
      logger.debug(
        "[NativePlugin] router.reload has no current route on the shared router; falling back to a NAVIGATE-replace"
      )
      reloadCurrentRouteViaNavigate(context: context, callbackId: callbackId)
    }

  case .systemRefresh:
    // Parity with Android (AetherHost.kt): queue `RefreshViewport` on the
    // shared engine's router and wake the drain, which calls the canvas' `onRefreshRequired`
    // for the screen on show. Looked up by state store rather than taken from `engine` because
    // that is the engine the canvas for this store drains; any other router goes unread.
    getOrCreateAotEngine(for: store).refreshViewport()
    wakeCanvasDrain()
    resolve(success: true, ["status": "ok"])

  case .setLocale(let req):
    // The whole params message, `locale_expr` included, as Android routes it.
    var cmd = ClientCommand()
    cmd.type = .setLocale
    cmd.setLocaleParams = req
    route(cmd)
    resolve(success: true, ["status": "ok"])

  case .sseSubscribe(let req):
    let subId = req.subscriptionID.isEmpty ? callbackId : req.subscriptionID
    let channels = req.channels
      .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
      .filter { !$0.isEmpty }
    let rawEndpoint = req.endpoint.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !subId.isEmpty, (!channels.isEmpty || !rawEndpoint.isEmpty) else { return }
    if McpAppGuestRegistry.shared.isGuest(store) {
      logger.error("[Security] SSE subscribe is blocked for MCP App guests")
      reject("SecurityError: SSE subscription is blocked for MCP App guests")
      return
    }
    let endpoint = rawEndpoint.isEmpty ? "/_aether/api/v1/subscribe" : rawEndpoint
    guard let url = RuntimeEnv.shared.resolve(endpoint),
      let scheme = url.scheme?.lowercased(),
      NormalizedRoute.webSchemes.contains(scheme)
    else {
      reject("Invalid SSE endpoint URL")
      return
    }
    let policy = ScriptFetchPolicy(
      trust: trust, initialScheme: scheme, isMcpGuest: false, stateStore: store)
    if let reason = policy.denialReason(for: url) {
      logger.error("[Security] SSE subscribe blocked: \(reason, privacy: .public)")
      reject(reason)
      return
    }
    guard let comps = URLComponents(url: url, resolvingAgainstBaseURL: true),
      let host = comps.host
    else {
      reject("Invalid SSE endpoint URL")
      return
    }
    var originComps = URLComponents()
    originComps.scheme = scheme
    originComps.host = host
    originComps.port = comps.port
    guard let baseUrl = originComps.url else {
      reject("Invalid SSE endpoint URL")
      return
    }
    let pathPart = comps.percentEncodedPath.isEmpty ? "/" : comps.percentEncodedPath
    let subscribePath: String
    if let q = comps.percentEncodedQuery, !q.isEmpty {
      subscribePath = "\(pathPart)?\(q)"
    } else {
      subscribePath = pathPart
    }
    let isVerbatim = channels.isEmpty && !rawEndpoint.isEmpty
    let observableStore = ObservableStateStore(coreStore: store)
    let client = SseClient(
      baseUrl: baseUrl,
      stateStore: observableStore,
      sessionConfiguration: SseSubscriptionRegistry.shared.sessionConfiguration,
      subscribePath: subscribePath)
    client.allowsPlainHTTP = (scheme == "http")
    client.verbatimEndpoint = isVerbatim
    client.autoReconnect = !req.noReconnect
    client.redirectPolicy = policy
    @Sendable func resolveSse(_ envelope: String) {
      guard !callbackId.isEmpty else { return }
      var next = context
      next.chainDepth = 0
      let res = ClientPluginResult(
        callbackID: callbackId, payload: .http(status: 200, body: envelope, headers: [:]))
      resolvePluginResult(next, res)
    }
    client.onRawEvent = { name, rawData in
      resolveSse(jsonObjectLiteral(["kind": "event", "event": name, "data": rawData]))
    }
    client.onError = { message in
      resolveSse(jsonObjectLiteral(["kind": "error", "error": message]))
    }
    client.onClose = { [weak store, weak client] in
      if let store, let client {
        SseSubscriptionRegistry.shared.removeIfSame(
          store: store, subscriptionId: subId, client: client)
      }
      resolveSse("{\"kind\":\"closed\"}")
    }
    SseSubscriptionRegistry.shared.register(store: store, subscriptionId: subId, client: client)
    if channels.isEmpty {
      client.connect(channel: nil)
    } else {
      client.subscribe(channels: channels)
    }

  case .sseUnsubscribe(let req):
    if !req.subscriptionID.isEmpty {
      SseSubscriptionRegistry.shared.remove(store: store, subscriptionId: req.subscriptionID)
    }

  case .secureStorageSet(let req):
    if !trust.isTrusted || McpAppGuestRegistry.shared.isGuest(store) {
      reject("SecurityError: Aether.secureStorage is only available on trusted routes")
      return
    }
    let key = req.key
    let value = req.value
    guard SecureStorageRegistry.isValidKey(key) else {
      reject("Aether.secureStorage.set: key must match ^[A-Za-z0-9._-]{1,64}$")
      return
    }
    let valueBytes = value.utf8.count
    guard valueBytes > 0 && valueBytes <= SecureStorageRegistry.maxValueBytes else {
      reject("Aether.secureStorage.set: value must be 1 to \(SecureStorageRegistry.maxValueBytes) bytes")
      return
    }
    guard SecureStorageRegistry.isPrintableAscii(value) else {
      reject(
        "Aether.secureStorage.set: value must contain only printable ASCII characters (0x20-0x7E)")
      return
    }
    guard !req.allowedHosts.isEmpty && req.allowedHosts.count <= SecureStorageRegistry.maxAllowedHosts else {
      reject("Aether.secureStorage.set: allowedHosts must contain 1 to \(SecureStorageRegistry.maxAllowedHosts) exact hostnames")
      return
    }
    var seenHosts: Set<String> = []
    var normHosts: [String] = []
    for rawHost in req.allowedHosts {
      guard let norm = SecureStorageRegistry.normalizeHost(rawHost) else {
        reject("Aether.secureStorage.set: allowedHosts entry must be an exact hostname without wildcards, schemes, paths, or ports")
        return
      }
      if seenHosts.insert(norm).inserted {
        normHosts.append(norm)
      }
    }
    let ns = SecureStorageRegistry.namespace(sessionOrigin: trust.sessionOrigin)
    let entry = SecureStorageEntry(value: value, allowedHosts: normHosts)
    let cb = callbackId
    let ctx = context
    SecureStorageRegistry.queue.async {
      var next = ctx
      next.chainDepth = 0
      do {
        try SecureStorageRegistry.shared.backend.set(namespace: ns, key: key, entry: entry)
        guard !cb.isEmpty else { return }
        resolvePluginResult(
          next, ClientPluginResult(callbackID: cb, payload: .http(status: 200, body: "", headers: [:])))
      } catch {
        guard !cb.isEmpty else { return }
        resolvePluginResult(
          next,
          ClientPluginResult(
            callbackID: cb, payload: .error("Aether.secureStorage.set failed for key '\(key)'")))
      }
    }

  case .secureStorageHas(let req):
    if !trust.isTrusted || McpAppGuestRegistry.shared.isGuest(store) {
      reject("SecurityError: Aether.secureStorage is only available on trusted routes")
      return
    }
    let key = req.key
    guard SecureStorageRegistry.isValidKey(key) else {
      reject("Aether.secureStorage.has: key must match ^[A-Za-z0-9._-]{1,64}$")
      return
    }
    let ns = SecureStorageRegistry.namespace(sessionOrigin: trust.sessionOrigin)
    let cb = callbackId
    let ctx = context
    SecureStorageRegistry.queue.async {
      guard !cb.isEmpty else { return }
      var next = ctx
      next.chainDepth = 0
      do {
        let present = try SecureStorageRegistry.shared.backend.has(namespace: ns, key: key)
        resolvePluginResult(
          next,
          ClientPluginResult(
            callbackID: cb,
            payload: .http(status: 200, body: present ? "true" : "false", headers: [:])))
      } catch {
        resolvePluginResult(
          next,
          ClientPluginResult(
            callbackID: cb, payload: .error("Aether.secureStorage.has failed for key '\(key)'")))
      }
    }

  case .secureStorageRemove(let req):
    if !trust.isTrusted || McpAppGuestRegistry.shared.isGuest(store) {
      reject("SecurityError: Aether.secureStorage is only available on trusted routes")
      return
    }
    let key = req.key
    guard SecureStorageRegistry.isValidKey(key) else {
      reject("Aether.secureStorage.remove: key must match ^[A-Za-z0-9._-]{1,64}$")
      return
    }
    let ns = SecureStorageRegistry.namespace(sessionOrigin: trust.sessionOrigin)
    let cb = callbackId
    let ctx = context
    SecureStorageRegistry.queue.async {
      var next = ctx
      next.chainDepth = 0
      do {
        try SecureStorageRegistry.shared.backend.remove(namespace: ns, key: key)
        guard !cb.isEmpty else { return }
        resolvePluginResult(
          next, ClientPluginResult(callbackID: cb, payload: .http(status: 200, body: "", headers: [:])))
      } catch {
        guard !cb.isEmpty else { return }
        resolvePluginResult(
          next,
          ClientPluginResult(
            callbackID: cb,
            payload: .error("Aether.secureStorage.remove failed for key '\(key)'")))
      }
    }

  case .blobStat(let req):
    if !trust.isTrusted || McpAppGuestRegistry.shared.isGuest(store) {
      reject("SecurityError: Aether.blobs is only available on trusted routes")
      return
    }
    guard AetherBlobRegistry.isValidBlobId(req.blobID) else {
      reject("Aether.blobs.stat: blobId is invalid")
      return
    }
    guard !callbackId.isEmpty else { return }
    let owner = BlobOwner(isTrusted: true, isMcpGuest: false, sessionOrigin: trust.sessionOrigin)
    let body =
      AetherBlobRegistry.shared.stat(store: store, blobId: req.blobID, owner: owner)
      .map(AetherBlobRegistry.handleToJson) ?? "null"
    var next = context
    if !dispatchWindow.isOpen { next.chainDepth = 0 }
    resolvePluginResult(
      next, ClientPluginResult(callbackID: callbackId, payload: .http(status: 200, body: body, headers: [:])))

  case .blobRelease(let req):
    if !trust.isTrusted || McpAppGuestRegistry.shared.isGuest(store) {
      reject("SecurityError: Aether.blobs is only available on trusted routes")
      return
    }
    guard AetherBlobRegistry.isValidBlobId(req.blobID) else {
      reject("Aether.blobs.release: blobId is invalid")
      return
    }
    let owner = BlobOwner(isTrusted: true, isMcpGuest: false, sessionOrigin: trust.sessionOrigin)
    AetherBlobRegistry.shared.release(store: store, blobId: req.blobID, owner: owner)
    guard !callbackId.isEmpty else { return }
    var next = context
    if !dispatchWindow.isOpen { next.chainDepth = 0 }
    resolvePluginResult(
      next, ClientPluginResult(callbackID: callbackId, payload: .http(status: 200, body: "", headers: [:])))

  case .blobUrl(let req):
    if !trust.isTrusted || McpAppGuestRegistry.shared.isGuest(store) {
      reject("SecurityError: Aether.blobs is only available on trusted routes")
      return
    }
    guard AetherBlobRegistry.isValidBlobId(req.blobID) else {
      reject("Aether.blobs.url: blobId is invalid")
      return
    }
    guard !callbackId.isEmpty else { return }
    let owner = BlobOwner(isTrusted: true, isMcpGuest: false, sessionOrigin: trust.sessionOrigin)
    let body =
      AetherBlobRegistry.shared.stat(store: store, blobId: req.blobID, owner: owner) != nil
      ? "\(AetherBlobRegistry.urlPrefix)\(req.blobID)" : ""
    var next = context
    if !dispatchWindow.isOpen { next.chainDepth = 0 }
    resolvePluginResult(
      next, ClientPluginResult(callbackID: callbackId, payload: .http(status: 200, body: body, headers: [:])))

  case .hostInvoke(let req):
    let functionID = req.functionID
    let argsJson = req.argsJson
    @Sendable func resolveHost(_ result: ClientPluginResult) {
      guard !callbackId.isEmpty else { return }
      var next = context
      if !dispatchWindow.isOpen { next.chainDepth = 0 }
      resolvePluginResult(next, result)
    }
    if McpAppGuestRegistry.shared.isGuest(store) {
      logger.error("[Security] host.invoke is blocked inside MCP App guests")
      reject("SecurityError: Aether.host is blocked inside MCP App guests")
      return
    }
    if trust.sessionOrigin != nil {
      logger.error("[Security] host.invoke is blocked from a session")
      reject("SecurityError: Host functions are not callable from a session")
      return
    }
    guard !functionID.isEmpty else {
      reject("Aether.host: functionId must not be empty")
      return
    }
    guard functionID.utf8.count <= maxHostFunctionIDBytes else {
      reject("Aether.host: functionId exceeds maximum length of \(maxHostFunctionIDBytes) bytes")
      return
    }
    if !trust.isTrusted && functionID.hasPrefix("aether.") {
      logger.error(
        "[Security] reserved host function '\(functionID, privacy: .public)' blocked on untrusted route"
      )
      reject("SecurityError: reserved host function '\(functionID)' is blocked on untrusted routes")
      return
    }
    guard argsJson.utf8.count <= maxHostInvokeValueBytes else {
      reject("Aether.host: args exceed maximum size of \(maxHostInvokeValueBytes) bytes")
      return
    }
    guard let args = decodeHostInvokeArgs(argsJson) else {
      reject("Aether.host: args must be a JSON object")
      return
    }
    @Sendable func finishReply(_ reply: HostFunctionReply) {
      let json = reply.resultJson ?? ""
      if json.utf8.count > maxHostInvokeValueBytes {
        reject("Aether.host: result exceeds maximum size of \(maxHostInvokeValueBytes) bytes")
        return
      }
      if let delta = reply.stateDelta, !delta.isEmpty {
        _ = store.applyStateDelta(bytes: delta)
        wakeCanvasDrain()
      }
      resolveHost(
        ClientPluginResult(
          callbackID: callbackId, payload: .hostInvoke(resultJson: json, handled: true)))
    }
    let hostCall = HostFunctionCall(
      functionID: functionID,
      instanceID: "",
      args: args,
      payload: Data(),
      payloadType: "",
      event: Data(),
      storeID: ObjectIdentifier(store),
      stateStore: store,
      rawArgsJson: argsJson)
    switch HostFunctionRegistry.shared.resolve(functionID, isTrusted: trust.isTrusted) {
    case .unregistered:
      logger.warning(
        "INVOKE_HOST_FUNCTION: no host function registered for '\(functionID, privacy: .public)'")
      resolveHost(
        ClientPluginResult(
          callbackID: callbackId, payload: .hostInvoke(resultJson: "", handled: false)))
    case .denied:
      logger.warning(
        "INVOKE_HOST_FUNCTION: '\(functionID, privacy: .public)' is not callable from an untrusted route"
      )
      reject("SecurityError: Host function '\(functionID)' is not callable from an untrusted route")
    case .sync(let fn):
      let delta = fn(hostCall)
      finishReply(HostFunctionReply(resultJson: nil, stateDelta: delta))
    case .async(let fn):
      Task {
        do {
          let reply = try await fn(hostCall)
          finishReply(reply)
        } catch {
          let message = error.localizedDescription
          reject(message.isEmpty ? "Host function '\(functionID)' failed" : message)
        }
      }
    }

  case .filePicker(let req):
    if !trust.isTrusted || McpAppGuestRegistry.shared.isGuest(store) {
      logger.error("[Security] File picker is blocked on untrusted route or MCP App guest")
      reject("SecurityError: File picker is blocked on untrusted routes")
      return
    }
    // Options come straight from `aether.device.showFilePicker(opts)`; see `FilePickerOptions`
    // in `aether.d.ts`.
    let pickerOptions = FilePickerOptions(mimeTypes: req.mimeTypes, multiple: req.multiple)

    // `sys.device.file_picker` is written on *completion*, not on invocation. It used to be
    // stamped "picked" the instant the plugin was called, which meant it reported success for
    // a picker that had not been shown yet -- and could never report a cancellation.
    DeviceHardware.shared.showFilePicker(options: pickerOptions) { files in
      guard let files = files else {
        // No adapter installed, or the picker could not be presented. This is distinct from a
        // cancellation, and is surfaced as a rejected promise so a script can tell the
        // difference between "the user declined" and "this platform cannot do it".
        store.setState(key: "sys.device.file_picker", value: "unavailable")
        reject(
          "No file picker is available. Install a FilePickerAdapter via DeviceHardware.shared.filePickerAdapter."
        )
        return
      }

      // Cancellation resolves rather than rejects: the user declining is an ordinary outcome,
      // and forcing every caller to write a `.catch` for it invites swallowing real errors.
      store.setState(
        key: "sys.device.file_picker", value: files.isEmpty ? "cancelled" : "picked")
      if let first = files.first {
        store.setState(key: "sys.device.file_picker.uri", value: first.uri)
        store.setState(key: "sys.device.file_picker.name", value: first.name)
      }
      if req.returnHandles {
        guard !callbackId.isEmpty else { return }
        if files.isEmpty {
          var next = context
          if !dispatchWindow.isOpen { next.chainDepth = 0 }
          resolvePluginResult(
            next,
            ClientPluginResult(
              callbackID: callbackId, payload: .http(status: 200, body: "[]", headers: [:])))
          return
        }
        let owner = BlobOwner(
          isTrusted: true, isMcpGuest: false, sessionOrigin: trust.sessionOrigin)
        let cb = callbackId
        let ctx = context
        DispatchQueue.global(qos: .userInitiated).async {
          var created: [BlobHandle] = []
          created.reserveCapacity(files.count)
          do {
            for f in files {
              guard let fileURL = URL(string: f.uri), fileURL.isFileURL else {
                throw BlobRegistryError.invalidArgument("Unsupported picked file URI scheme")
              }
              let scoped = fileURL.startAccessingSecurityScopedResource()
              defer {
                if scoped { fileURL.stopAccessingSecurityScopedResource() }
              }
              let handle = try AetherBlobRegistry.shared.registerFile(
                store: store,
                url: fileURL,
                mimeType: AetherBlobRegistry.guessMimeFromName(f.name),
                name: f.name,
                owner: owner)
              created.append(handle)
            }
            var next = ctx
            next.chainDepth = 0
            resolvePluginResult(
              next,
              ClientPluginResult(
                callbackID: cb,
                payload: .http(
                  status: 200, body: AetherBlobRegistry.handlesToJson(created), headers: [:])))
          } catch {
            for h in created {
              AetherBlobRegistry.shared.release(store: store, blobId: h.blobId, owner: owner)
            }
            var next = ctx
            next.chainDepth = 0
            resolvePluginResult(
              next, ClientPluginResult(callbackID: cb, payload: .error(error.localizedDescription)))
          }
        }
        return
      }
      resolveJson(success: true, aetherFilePickerResultJson(files))
    }

  case .camera(let req):
    if !trust.isTrusted || McpAppGuestRegistry.shared.isGuest(store) {
      logger.error("[Security] Camera access is blocked on untrusted route or MCP App guest")
      reject("SecurityError: Camera access is blocked on untrusted routes")
      return
    }
    // Routed to the host's `CameraAdapter`; when none is installed the call is rejected rather
    // than answered with placeholder data.
    let deliver: (String?) -> Void = { result in
      if let uri = result, !uri.isEmpty {
        resolve(success: true, ["uri": uri])
      } else {
        reject(
          "No camera adapter is available. Install a CameraAdapter via DeviceHardware.shared.cameraAdapter."
        )
      }
    }
    switch req.action {
    case .capturePhoto, .pickImage, .scanQr:
      // A session's app asks the user first (`withCapabilityConsent`).
      let action = req.action
      withCapabilityConsent(
        Capability.camera, trust: trust,
        denied: { reject("NotAllowedError: the user did not allow this app to use the camera") }
      ) {
        switch action {
        case .capturePhoto:
          DeviceHardware.shared.capturePhoto(completion: deliver)
        case .pickImage:
          DeviceHardware.shared.pickImage(completion: deliver)
        default:
          DeviceHardware.shared.scanQrCode(completion: deliver)
        }
      }
    case .requestPermission:
      // Not a capture: answering it by opening the camera would do something the script did not
      // ask for. (The JSON shim used to turn it into `takePhoto`.)
      reject("Unsupported camera action requestPermission")
    }

  case .location:
    if !trust.isTrusted || McpAppGuestRegistry.shared.isGuest(store) {
      logger.error("[Security] Location access is blocked on untrusted route or MCP App guest")
      reject("SecurityError: Location access is blocked on untrusted routes")
      return
    }
    // No location adapter exists on this platform yet; report that honestly instead of a
    // fixed coordinate. A session's app still asks first, so an adapter added later inherits
    // the gate.
    withCapabilityConsent(
      Capability.location, trust: trust,
      denied: { reject("NotAllowedError: the user did not allow this app to use your location") }
    ) {
      reject("Location is not available on this platform")
    }

  case .biometricAuth(let req):
    if !trust.isTrusted || McpAppGuestRegistry.shared.isGuest(store) {
      logger.error(
        "[Security] Biometric authentication is blocked on untrusted route or MCP App guest")
      reject("SecurityError: Biometric authentication is blocked on untrusted routes")
      return
    }
    let reason = req.reason.isEmpty ? "Authenticate to continue" : req.reason
    performBiometricAuthentication(reason: reason) { success, error in
      if success {
        resolve(success: true, ["status": "success"])
      } else {
        resolve(success: false, ["status": "error", "error": error ?? "Authentication failed"])
      }
    }

  case .timerSet(let req):
    let owner = scheduler ?? ActionScheduler.shared
    let floorMs = trust.isTrusted ? 0.0 : Double(SecurityConstants.minDelayMsUntrusted)
    let safeDelayMs = clampedMilliseconds(Double(req.delayMs), min: floorMs)
    // The callback id doubles as the timer id (`clearTimeout` is called with it); a call without
    // one gets a fresh id so it cannot cancel another id-less timer.
    let timerId = callbackId.isEmpty ? owner.nextTimerId() : callbackId
    // A timer always resolves on a fresh turn, even if a zero-delay Task runs on the main actor
    // before `dispatchNativePluginCall` returns on a preempted background thread.
    dispatchWindow.close()
    owner.setTimeout(id: timerId, delayMs: safeDelayMs) {
      resolve(success: true, [:])
    }

  case .timerClear(let req):
    let owner = scheduler ?? ActionScheduler.shared
    let cancelled = owner.clearTimeout(id: req.timerID)
    resolve(success: true, ["cancelled": cancelled])

  case .httpAbort(let req):
    if !req.requestID.isEmpty {
      ActiveFetchRegistry.shared.cancel(store: store, requestID: req.requestID)
    }

  case .httpFetch(let req):
    guard let url = URL(string: req.url),
      let scheme = url.scheme?.lowercased(),
      NormalizedRoute.webSchemes.contains(scheme)
    else {
      reject("Invalid url parameters")
      return
    }
    // One policy for the first hop and every redirect after it, checked against the parsed URL
    // the request is built from rather than the script's string.
    let policy = ScriptFetchPolicy(
      trust: trust, initialScheme: scheme,
      isMcpGuest: McpAppGuestRegistry.shared.isGuest(store), stateStore: store)
    if let reason = policy.denialReason(for: url) {
      logger.error("[Security] Fetch blocked: \(reason, privacy: .public)")
      reject(reason)
      return
    }
    let responseType = req.responseType.trimmingCharacters(in: .whitespacesAndNewlines)
      .lowercased()
    guard responseType.isEmpty || responseType == "text" || responseType == "blob" else {
      reject("fetch: responseType must be 'text' or 'blob'")
      return
    }
    let wantsBlobResponse = responseType == "blob"
    let hasBodyBlob = !req.bodyBlobID.isEmpty
    let hasBodyMultipart = !req.bodyMultipart.isEmpty
    let hasBodySubs = !req.bodyBlobSubstitutions.isEmpty
    let hasAnyBlobBody = hasBodyBlob || hasBodyMultipart || hasBodySubs
    if wantsBlobResponse || hasAnyBlobBody {
      if !trust.isTrusted || policy.isMcpGuest {
        reject("SecurityError: blob fetch options are only available on trusted routes")
        return
      }
    }
    let bodyModeCount = (hasBodyBlob ? 1 : 0) + (hasBodyMultipart ? 1 : 0) + (hasBodySubs ? 1 : 0)
    if bodyModeCount > 1 {
      reject("fetch: bodyBlobId, bodyMultipart, and bodyBlobSubstitutions are mutually exclusive")
      return
    }
    if (hasBodyBlob || hasBodyMultipart) && !req.body.isEmpty {
      reject("fetch: body cannot be combined with bodyBlobId or bodyMultipart")
      return
    }
    if hasBodySubs && req.body.isEmpty {
      reject("fetch: bodyBlobSubstitutions requires a non-empty body template string")
      return
    }
    let methodUpper = (req.method.isEmpty ? "GET" : req.method).uppercased()
    if hasAnyBlobBody && (methodUpper == "GET" || methodUpper == "HEAD") {
      reject("fetch: request with GET/HEAD method cannot have a body")
      return
    }
    var urlRequest = URLRequest(url: url)
    urlRequest.httpMethod = req.method.isEmpty ? "GET" : req.method
    let effectiveTimeoutMs =
      req.timeoutMs > 0
      ? Swift.min(req.timeoutMs, maxScriptFetchTimeoutMs)
      : defaultScriptFetchTimeoutMs
    urlRequest.timeoutInterval = TimeInterval(effectiveTimeoutMs) / 1000.0
    let cacheMode = req.cacheMode.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    switch cacheMode {
    case "no-store", "no-cache":
      urlRequest.cachePolicy = .reloadIgnoringLocalCacheData
    case "default":
      urlRequest.cachePolicy = .useProtocolCachePolicy
    default:
      break
    }
    var hasCacheControl = false
    for (key, val) in req.headers where !isForbiddenScriptRequestHeader(key) {
      if key.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() == "cache-control" {
        hasCacheControl = true
      }
      urlRequest.setValue(val, forHTTPHeaderField: key)
    }
    if (cacheMode == "no-store" || cacheMode == "no-cache") && !hasCacheControl {
      urlRequest.setValue(cacheMode, forHTTPHeaderField: "Cache-Control")
    }
    if !req.body.isEmpty && !hasBodySubs {
      urlRequest.httpBody = Data(req.body.utf8)
    }
    let allowLoopbackForSecrets =
      trust.isTrusted && !policy.isMcpGuest && trust.sessionOrigin == nil
      && (trust.allowLoopbackHttp || RuntimeEnv.shared.appPolicy.allowLoopbackHttp)
    let blobOwner = BlobOwner(
      isTrusted: true, isMcpGuest: false, sessionOrigin: trust.sessionOrigin)
    let responseBlobTarget: ScriptFetchTaskDelegate.BlobResponseTarget? =
      wantsBlobResponse
      ? ScriptFetchTaskDelegate.BlobResponseTarget(store: store, owner: blobOwner) : nil
    let effectiveMaxBytes: Int64
    if wantsBlobResponse {
      let rem = AetherBlobRegistry.shared.remainingBytes(for: store)
      let requested =
        req.maxBytes > 0 ? Int64(req.maxBytes) : AetherBlobRegistry.defaultFetchMaxBytes
      effectiveMaxBytes = Swift.min(requested, Swift.min(rem, AetherBlobRegistry.defaultMaxStoreBytes))
    } else {
      effectiveMaxBytes =
        req.maxBytes > 0
        ? Int64(Swift.min(req.maxBytes, UInt32(defaultScriptFetchMaxBytes)))
        : Int64(defaultScriptFetchMaxBytes)
    }
    let reqID = req.requestID.isEmpty ? callbackId : req.requestID
    let baseRequest = urlRequest

    @Sendable func launchTask(
      _ request: URLRequest,
      injectedSecretHeaders: [String: Set<String>],
      injectedSecretValues: [String],
      pendingToken: UInt64?,
      timeoutMs: UInt32,
      requestBody: AetherBlobRegistry.MaterializedBody? = nil,
      overrideContentType: Bool = false
    ) {
      var finalRequest = request
      finalRequest.timeoutInterval = TimeInterval(timeoutMs) / 1000.0
      var uploadFileURL: URL? = nil
      if let body = requestBody {
        let ct: String?
        switch body {
        case .data(let d, let mime):
          finalRequest.httpBody = d
          ct = mime
        case .file(let fURL, let len, let mime):
          finalRequest.httpBody = nil
          finalRequest.setValue(String(len), forHTTPHeaderField: "Content-Length")
          uploadFileURL = fURL
          ct = mime
        }
        if let ct, !ct.isEmpty {
          let existingKeys = (finalRequest.allHTTPHeaderFields ?? [:]).keys.filter {
            $0.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() == "content-type"
          }
          if overrideContentType {
            for k in existingKeys { finalRequest.setValue(nil, forHTTPHeaderField: k) }
            finalRequest.setValue(ct, forHTTPHeaderField: "Content-Type")
          } else if existingKeys.isEmpty {
            finalRequest.setValue(ct, forHTTPHeaderField: "Content-Type")
          }
        }
      }
      let delegate = ScriptFetchTaskDelegate(
        policy: policy,
        maxBytes: effectiveMaxBytes,
        secretHeaderAllowedHosts: injectedSecretHeaders,
        allowLoopbackForSecrets: allowLoopbackForSecrets,
        hasBlobBody: hasAnyBlobBody,
        responseBlobTarget: responseBlobTarget) {
        taskID, outcome, isCancelled in
        requestBody?.cleanup()
        let wasTracked =
          reqID.isEmpty
          ? false
          : ActiveFetchRegistry.shared.removeIfSame(store: store, requestID: reqID, taskID: taskID)
        if isCancelled && !wasTracked {
          return
        }
        switch outcome {
        case .success(let res):
          guard !callbackId.isEmpty else { return }
          var next = context
          if !dispatchWindow.isOpen { next.chainDepth = 0 }
          resolvePluginResult(
            next,
            ClientPluginResult(
              callbackID: callbackId,
              payload: .http(status: Int32(res.status), body: res.body, headers: res.headers)))
        case .failure(let error):
          reject(
            SecureStorageRegistry.redactSecrets(
              error.localizedDescription, secrets: injectedSecretValues))
        }
      }
      let session = ActiveFetchRegistry.shared.sessionOverride ?? scriptFetchSession
      let task: URLSessionTask =
        if let fURL = uploadFileURL {
          session.uploadTask(with: finalRequest, fromFile: fURL)
        } else {
          session.dataTask(with: finalRequest)
        }
      // Attach the task-specific delegate before registering/promoting so a concurrent cancel()
      // never observes the task without its delegate attached. The task keeps it alive until it
      // completes (cleared below if a pending token was already cancelled before resume).
      task.delegate = delegate
      if let tok = pendingToken, !reqID.isEmpty {
        guard
          ActiveFetchRegistry.shared.promotePending(
            store: store, requestID: reqID, token: tok, task: task)
        else {
          task.delegate = nil
          requestBody?.cleanup()
          return
        }
      } else if !reqID.isEmpty {
        ActiveFetchRegistry.shared.register(store: store, requestID: reqID, task: task)
      }
      delegate.startTimeout(milliseconds: timeoutMs, task: task)
      task.resume()
    }

    if req.secretHeaders.isEmpty && !hasAnyBlobBody {
      launchTask(
        baseRequest,
        injectedSecretHeaders: [:],
        injectedSecretValues: [],
        pendingToken: nil,
        timeoutMs: effectiveTimeoutMs)
    } else {
      var validatedRefs: [ValidatedSecretHeaderRef] = []
      let initialHost = url.host ?? ""
      var hostMatchOpt: String? = nil
      if !req.secretHeaders.isEmpty {
        if !trust.isTrusted || policy.isMcpGuest {
          reject("SecurityError: secretHeaders are only allowed on trusted routes")
          return
        }
        guard req.secretHeaders.count <= SecureStorageRegistry.maxSecretHeaders else {
          reject(
            "fetch: secretHeaders exceeds maximum of \(SecureStorageRegistry.maxSecretHeaders) entries"
          )
          return
        }
        let normInitialHost = SecureStorageRegistry.normalizeHost(initialHost)
        let initialSchemeOk =
          scheme == "https"
          || (scheme == "http" && allowLoopbackForSecrets && isStrictLoopbackHost(initialHost))
        guard initialSchemeOk, let hostMatch = normInitialHost else {
          reject("SecurityError: secretHeaders require https (or allowlisted loopback http)")
          return
        }
        hostMatchOpt = hostMatch
        var seenNames: Set<String> = []
        validatedRefs.reserveCapacity(req.secretHeaders.count)
        for ref in req.secretHeaders {
          guard SecureStorageRegistry.isValidHeaderToken(ref.headerName) else {
            reject("fetch: secretHeaders headerName is not a valid HTTP header token")
            return
          }
          let lower = ref.headerName.lowercased()
          if SecureStorageRegistry.isForbiddenSecretHeader(lower) {
            reject("SecurityError: header '\(ref.headerName)' may not be set via secretHeaders")
            return
          }
          if !seenNames.insert(lower).inserted {
            reject("fetch: duplicate secretHeaders entry '\(ref.headerName)'")
            return
          }
          guard SecureStorageRegistry.isValidKey(ref.secretKey) else {
            reject("fetch: secretHeaders secretKey is invalid")
            return
          }
          guard
            ref.prefix.utf8.count <= SecureStorageRegistry.maxPrefixBytes
              && SecureStorageRegistry.isPrintableAscii(ref.prefix)
          else {
            reject(
              "fetch: secretHeaders prefix must contain only printable ASCII characters (0x20-0x7E)")
            return
          }
          validatedRefs.append(
            ValidatedSecretHeaderRef(
              headerName: ref.headerName, lower: lower, secretKey: ref.secretKey, prefix: ref.prefix))
        }
      }
      let ns = SecureStorageRegistry.namespace(sessionOrigin: trust.sessionOrigin)
      let pendingToken: UInt64? =
        reqID.isEmpty ? nil : ActiveFetchRegistry.shared.beginPending(store: store, requestID: reqID)
      let startUptime = DispatchTime.now().uptimeNanoseconds
      let budgetNs = UInt64(effectiveTimeoutMs) * 1_000_000
      let refsSnapshot = validatedRefs
      let hostMatchSnapshot = hostMatchOpt
      let bodyBlobID = req.bodyBlobID
      let bodyMultipart = req.bodyMultipart
      let bodySubs = req.bodyBlobSubstitutions
      let bodyTemplate = req.body
      @Sendable func isStillActive() -> Bool {
        guard let tok = pendingToken else { return true }
        return ActiveFetchRegistry.shared.isPending(store: store, requestID: reqID, token: tok)
      }
      @Sendable func rejectIfActive(_ message: String) {
        if let tok = pendingToken {
          let tracked = ActiveFetchRegistry.shared.finishPending(
            store: store, requestID: reqID, token: tok)
          if !tracked { return }
        }
        reject(message)
      }
      @Sendable func remainingTimeoutMs() -> UInt32? {
        let nowNs = DispatchTime.now().uptimeNanoseconds
        let elapsedNs = nowNs > startUptime ? (nowNs - startUptime) : 0
        if elapsedNs >= budgetNs { return nil }
        return UInt32(Swift.max(1, (budgetNs - elapsedNs) / 1_000_000))
      }
      @Sendable func proceedWithRequest(
        _ preparedRequest: URLRequest,
        injectedSecretHeaders: [String: Set<String>],
        injectedSecretValues: [String]
      ) {
        guard isStillActive() else { return }
        guard let remMs = remainingTimeoutMs() else {
          rejectIfActive("TimeoutError: The operation timed out.")
          return
        }
        if !hasAnyBlobBody {
          launchTask(
            preparedRequest,
            injectedSecretHeaders: injectedSecretHeaders,
            injectedSecretValues: injectedSecretValues,
            pendingToken: pendingToken,
            timeoutMs: remMs)
          return
        }
        // Materialize blob bodies on a concurrent queue so large file copies or base64 encoding
        // never block concurrent `Aether.secureStorage.*` calls on `SecureStorageRegistry.queue`.
        DispatchQueue.global(qos: .userInitiated).async {
          guard isStillActive() else { return }
          if remainingTimeoutMs() == nil {
            rejectIfActive("TimeoutError: The operation timed out.")
            return
          }
          var requestBody: AetherBlobRegistry.MaterializedBody? = nil
          var overrideContentType = false
          do {
            if hasBodyBlob {
              requestBody = try AetherBlobRegistry.shared.materializeRawBlob(
                store: store, blobId: bodyBlobID, owner: blobOwner)
            } else if hasBodyMultipart {
              requestBody = try AetherBlobRegistry.shared.materializeMultipart(
                store: store, parts: bodyMultipart, owner: blobOwner)
              overrideContentType = true
            } else if hasBodySubs {
              requestBody = try AetherBlobRegistry.shared.materializeSubstitutions(
                store: store, template: bodyTemplate, subs: bodySubs, owner: blobOwner)
            }
          } catch {
            rejectIfActive(
              SecureStorageRegistry.redactSecrets(
                error.localizedDescription, secrets: injectedSecretValues))
            return
          }
          guard isStillActive() else {
            requestBody?.cleanup()
            return
          }
          guard let finalRemMs = remainingTimeoutMs() else {
            requestBody?.cleanup()
            rejectIfActive("TimeoutError: The operation timed out.")
            return
          }
          launchTask(
            preparedRequest,
            injectedSecretHeaders: injectedSecretHeaders,
            injectedSecretValues: injectedSecretValues,
            pendingToken: pendingToken,
            timeoutMs: finalRemMs,
            requestBody: requestBody,
            overrideContentType: overrideContentType)
        }
      }

      if !refsSnapshot.isEmpty, let hostMatch = hostMatchSnapshot {
        SecureStorageRegistry.queue.async {
          guard isStillActive() else { return }
          if remainingTimeoutMs() == nil {
            rejectIfActive("TimeoutError: The operation timed out.")
            return
          }
          var mutableRequest = baseRequest
          var injectedSecretHeaders: [String: Set<String>] = [:]
          var injectedSecretValues: [String] = []
          let backend = SecureStorageRegistry.shared.backend
          for ref in refsSnapshot {
            guard isStillActive() else { return }
            if remainingTimeoutMs() == nil {
              rejectIfActive("TimeoutError: The operation timed out.")
              return
            }
            let entryOpt: SecureStorageEntry?
            do {
              entryOpt = try backend.get(namespace: ns, key: ref.secretKey)
            } catch {
              rejectIfActive("Failed to read secret '\(ref.secretKey)'")
              return
            }
            guard isStillActive() else { return }
            guard let entry = entryOpt else {
              rejectIfActive("Secret '\(ref.secretKey)' was not found in secure storage")
              return
            }
            let allowedSet = Set(
              entry.allowedHosts.compactMap { SecureStorageRegistry.normalizeHost($0) })
            guard allowedSet.contains(hostMatch) else {
              rejectIfActive(
                "SecurityError: secret '\(ref.secretKey)' is not allowed for host '\(initialHost)'")
              return
            }
            guard SecureStorageRegistry.isPrintableAscii(entry.value) else {
              rejectIfActive("Secret '\(ref.secretKey)' contains invalid characters")
              return
            }
            if let existingFields = mutableRequest.allHTTPHeaderFields {
              for existingKey in existingFields.keys
              where existingKey.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
                == ref.lower
              {
                mutableRequest.setValue(nil, forHTTPHeaderField: existingKey)
              }
            }
            let combined = ref.prefix + entry.value
            injectedSecretValues.append(combined)
            if entry.value != combined {
              injectedSecretValues.append(entry.value)
            }
            mutableRequest.setValue(combined, forHTTPHeaderField: ref.headerName)
            injectedSecretHeaders[ref.lower] = allowedSet
          }
          proceedWithRequest(
            mutableRequest,
            injectedSecretHeaders: injectedSecretHeaders,
            injectedSecretValues: injectedSecretValues)
        }
      } else {
        proceedWithRequest(baseRequest, injectedSecretHeaders: [:], injectedSecretValues: [])
      }
    }

  case .nodeMethod(let req):
    // `Aether.ref(id).blur()` / `.scrollIntoView()` / `.click()`, as on Android and web.
    let targetID = req.targetNodeID
    guard !targetID.isEmpty else {
      reject("targetId empty")
      return
    }
    switch req.method {
    case .nodeMethodBlur:
      var params = ClientBlurNodeParams()
      params.targetNodeID = targetID
      var cmd = ClientCommand()
      cmd.type = .blurNode
      cmd.blurNodeParams = params
      route(cmd)
    case .nodeMethodScrollIntoView:
      var params = req.scrollIntoView
      params.targetNodeID = targetID
      var cmd = ClientCommand()
      cmd.type = .scrollIntoView
      cmd.scrollIntoViewParams = params
      route(cmd)
    case .nodeMethodClick:
      // Runs the node's tap action, as `element.click()` runs its click handler. It is not a user
      // gesture (`userInitiated: false`), so it grants no `UserActivation`: a script cannot click
      // its way to the clipboard or the share sheet.
      let navigationListener = context.navigationListener
      let layoutCache = context.layoutCache
      let namespace = context.namespace
      onMainActor {
        guard let viewport = ViewportRegistry.shared.viewportState(for: store),
          let node = viewport.findNodeById(targetID)
        else { return }
        let vp = viewport.getRawPointerOrZero()
        let action = ["onTap", "onPress", "onClick"].lazy
          .compactMap { node.protoAction(forTrigger: $0, vp: vp) }
          .first
        guard let action else { return }
        handleProtoAction(
          action,
          stateStore: store,
          navigationListener: navigationListener,
          layoutCache: layoutCache,
          namespace: namespace,
          trust: trust,
          actionKey: "\(targetID):onTap",
          scheduler: scheduler,
          userInitiated: false)
      }
    case .UNRECOGNIZED:
      reject("Unsupported node method")
      return
    }
    resolve(success: true, ["status": "ok"])
  }
}

public func dispatchNativePluginCall(
  plugin: String,
  method: String,
  callbackId: String,
  params: String,
  engine: AotEngine,
  trust: RouteTrust,
  stateStore: StateStore,
  navigationListener: NavigationListener? = nil,
  layoutCache: LayoutCache? = nil,
  namespace: String = "global",
  scheduler: ActionScheduler? = nil
) {
  dispatchNativePluginCall(
    plugin: plugin, method: method, callbackId: callbackId, params: params,
    context: PluginCallContext(
      engine: engine, trust: trust, stateStore: stateStore,
      navigationListener: navigationListener, layoutCache: layoutCache,
      namespace: namespace, scheduler: scheduler))
}

/// A legacy `(plugin, method, params JSON)` call, translated into the typed request -- or the
/// error the caller gets back when it does not name one.
private enum LegacyPluginRequest {
  case request(ClientPluginCall.OneOf_Request)
  case invalid(String)
}

/// Maps the script API's `plugin.method(params)` spelling onto `ClientPluginCall.OneOf_Request`.
/// Pure translation: every policy decision is the typed dispatcher's.
private func legacyPluginRequest(
  plugin: String, method: String, params: [String: Any]
) -> LegacyPluginRequest {
  let unsupportedMethod = LegacyPluginRequest.invalid("Unsupported method \(method)")
  switch plugin {
  case "open_url":
    guard method == "open" else { return unsupportedMethod }
    guard let url = params["url"] as? String else { return .invalid("Invalid url parameters") }
    var req = ClientPluginCall.OpenUrlRequest()
    req.url = url
    return .request(.openURL(req))

  case "clipboard":
    var req = ClientClipboardParams()
    switch method {
    case "readText":
      req.action = .read
      req.targetStateKey = params["targetStateKey"] as? String ?? ""
      req.targetBinding = params["targetBinding"] as? String ?? ""
    case "writeText":
      guard let text = params["text"] as? String else { return .invalid("Invalid text parameter") }
      req.action = .write
      req.text = text
    default:
      return unsupportedMethod
    }
    return .request(.clipboard(req))

  case "dialog":
    guard method == "show" else { return unsupportedMethod }
    var req = ClientDialogParams()
    if let title = params["title"] as? String { req.title = title }
    if let message = params["message"] as? String { req.message = message }
    if let targetNodeId = params["targetNodeId"] as? String { req.targetNodeID = targetNodeId }
    if let open = params["open"] as? Bool { req.open = open }
    if let modal = params["modal"] as? Bool { req.modal = modal }
    return .request(.dialog(req))

  case "haptic":
    guard method == "trigger" else { return unsupportedMethod }
    var req = ClientHapticParams()
    // The Boa prelude sends `type: type || 'impact'` (`boa_runtime.rs:604`), so "impact" -- not
    // "light" -- is the token that arrives when a script calls `haptics()` with no argument.
    switch (params["type"] as? String ?? "impact").lowercased() {
    case "selection": req.pattern = .selection
    case "light": req.pattern = .impactLight
    case "medium", "impact": req.pattern = .impactMedium
    case "heavy": req.pattern = .impactHeavy
    case "success": req.pattern = .notificationSuccess
    case "warning": req.pattern = .notificationWarning
    case "error": req.pattern = .notificationError
    case "custom": req.pattern = .custom
    default: req.pattern = .impactMedium
    }
    if let intensity = params["intensity"] as? Double, intensity.isFinite {
      req.intensity = Float(min(max(intensity, 0), 1))
    }
    if let durationMs = params["durationMs"] as? Double {
      req.durationMs = Int32(clamping: clampedMilliseconds(durationMs))
    }
    return .request(.haptic(req))

  case "share":
    guard method == "send" else { return unsupportedMethod }
    var req = ClientShareParams()
    if let title = params["title"] as? String { req.title = title }
    if let text = params["text"] as? String { req.text = text }
    if let url = params["url"] as? String { req.url = url }
    if let dialogTitle = params["dialogTitle"] as? String { req.dialogTitle = dialogTitle }
    if let blobId = params["blobId"] as? String { req.blobID = blobId }
    if let rawFiles = params["files"] as? [[String: Any]] {
      var totalBytes = 0
      for entry in rawFiles.prefix(shareMaxFilesTrusted) {
        let remaining = shareMaxBytesTrusted - totalBytes
        if remaining <= 0 { break }
        var sf = ClientShareFile()
        if let name = entry["filename"] as? String, !name.isEmpty {
          sf.filename = name
        } else if let name = entry["name"] as? String {
          sf.filename = name
        }
        if let mime = entry["mimeType"] as? String, !mime.isEmpty {
          sf.mimeType = mime
        } else if let mime = entry["mime_type"] as? String, !mime.isEmpty {
          sf.mimeType = mime
        } else if let mime = entry["type"] as? String {
          sf.mimeType = mime
        }
        if let fileUrl = entry["url"] as? String {
          sf.url = fileUrl
        }
        var hadInlineData = false
        if let dataStr = entry["data"] as? String, !dataStr.isEmpty {
          hadInlineData = true
          if let (decoded, inferredMime) = decodeShareDataString(dataStr, maxBytes: remaining) {
            sf.data = decoded
            totalBytes += decoded.count
            if sf.mimeType.isEmpty, let inferred = inferredMime {
              sf.mimeType = inferred
            }
          }
        } else if let nums = entry["data"] as? [NSNumber] {
          hadInlineData = true
          if nums.count <= remaining {
            let bytes = Data(nums.map { UInt8(truncating: $0) })
            sf.data = bytes
            totalBytes += bytes.count
          }
        }
        if hadInlineData && sf.data.isEmpty && sf.url.isEmpty { continue }
        req.files.append(sf)
      }
    }
    return .request(.share(req))

  case "focus":
    guard method == "request" else { return unsupportedMethod }
    var req = ClientFocusNodeParams()
    if let targetId = params["targetId"] as? String { req.targetNodeID = targetId }
    if let selectAll = params["selectAll"] as? Bool { req.selectAll = selectAll }
    return .request(.focus(req))

  case "router":
    switch method {
    case "push":
      var req = ClientPluginCall.RouterPushRequest()
      req.path = params["path"] as? String ?? ""
      // Same token vocabulary as Android; an unknown token is `.unspecified`.
      if let token = params["transition"] as? String, !token.isEmpty {
        req.transition = screenTransitionFromToken(token)
      }
      return .request(.routerPush(req))
    case "replace":
      var req = ClientPluginCall.RouterReplaceRequest()
      req.path = params["path"] as? String ?? ""
      if let token = params["transition"] as? String, !token.isEmpty {
        req.transition = screenTransitionFromToken(token)
      }
      return .request(.routerReplace(req))
    case "updateLocation":
      if params["pathname"] != nil { return unsupportedMethod }
      var req = ClientPluginCall.RouterUpdateLocationRequest()
      req.search = params["search"] as? String ?? ""
      req.hash = params["hash"] as? String ?? ""
      req.stateJson = params["stateJson"] as? String ?? "null"
      req.hasTitle = (params["hasTitle"] as? Bool) == true
      req.title = params["title"] as? String ?? ""
      req.replace = (params["replace"] as? Bool) == true
      return .request(.routerUpdateLocation(req))
    case "locationSubscribe":
      var req = ClientPluginCall.RouterLocationSubscribeRequest()
      req.subscriptionID = params["subscriptionId"] as? String ?? ""
      return .request(.routerLocationSubscribe(req))
    case "locationUnsubscribe":
      var req = ClientPluginCall.RouterLocationUnsubscribeRequest()
      req.subscriptionID = params["subscriptionId"] as? String ?? ""
      return .request(.routerLocationUnsubscribe(req))
    case "pop":
      return .request(.routerPop)
    case "reload":
      return .request(.routerReload)
    default:
      return unsupportedMethod
    }

  case "system":
    guard method == "refresh" else { return unsupportedMethod }
    return .request(.systemRefresh)

  case "i18n":
    guard method == "setLocale" || method == "changeLanguage" else { return unsupportedMethod }
    var req = ClientSetLocaleParams()
    req.locale = params["locale"] as? String ?? ""
    return .request(.setLocale(req))

  case "device":
    guard method == "showFilePicker" else { return unsupportedMethod }
    var req = ClientPluginCall.FilePickerRequest()
    req.mimeTypes = (params["mimeTypes"] as? [Any])?.compactMap { $0 as? String } ?? []
    req.multiple = params["multiple"] as? Bool ?? false
    req.returnHandles = (params["returnHandles"] as? Bool) == true
    return .request(.filePicker(req))

  case "camera":
    var req = ClientCameraParams()
    switch method {
    case "takePhoto": req.action = .capturePhoto
    case "pickImage": req.action = .pickImage
    case "scanQrCode": req.action = .scanQr
    default: return unsupportedMethod
    }
    return .request(.camera(req))

  case "location":
    guard method == "getCurrentLocation" else { return unsupportedMethod }
    return .request(.location)

  case "biometrics":
    guard method == "authenticate" else { return unsupportedMethod }
    var req = ClientPluginCall.BiometricAuthRequest()
    req.reason = params["reason"] as? String ?? ""
    return .request(.biometricAuth(req))

  case "timer":
    switch method {
    case "setTimeout":
      guard let delayMs = params["delayMs"] as? Double else {
        return .invalid("Invalid delay parameter")
      }
      // Clamped here only to fit `Int64` without trapping; the trust floor is the dispatcher's.
      var req = ClientPluginCall.TimerSetRequest()
      req.delayMs = Int64(clampedMilliseconds(delayMs))
      return .request(.timerSet(req))
    case "clearTimeout":
      guard let timerId = params["timerId"] as? String else {
        return .invalid("Invalid timerId parameter")
      }
      var req = ClientPluginCall.TimerClearRequest()
      req.timerID = timerId
      return .request(.timerClear(req))
    default:
      return unsupportedMethod
    }

  case "http":
    switch method {
    case "fetch":
      guard let url = params["url"] as? String else { return .invalid("Invalid url parameters") }
      let options = params["options"] as? [String: Any] ?? [:]
      var req = ClientPluginCall.HttpFetchRequest()
      req.url = url
      req.method = options["method"] as? String ?? ""
      req.headers = options["headers"] as? [String: String] ?? [:]
      req.body = options["body"] as? String ?? ""
      if let t = options["timeoutMs"] as? NSNumber, t.doubleValue.isFinite, t.doubleValue > 0 {
        req.timeoutMs = UInt32(Swift.min(Swift.max(1.0, t.doubleValue.rounded(.down)), Double(maxScriptFetchTimeoutMs)))
      }
      if let rawRt = options["responseType"], !(rawRt is NSNull) {
        guard let rt = rawRt as? String else {
          return .invalid("fetch: responseType must be 'text' or 'blob'")
        }
        req.responseType = rt
      }
      let rtNorm = req.responseType.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
      if let m = options["maxBytes"] as? NSNumber, m.doubleValue.isFinite, m.doubleValue > 0 {
        let cap =
          rtNorm == "blob"
          ? Double(AetherBlobRegistry.defaultMaxStoreBytes) : Double(defaultScriptFetchMaxBytes)
        req.maxBytes = UInt32(Swift.min(Swift.max(1.0, m.doubleValue.rounded(.down)), cap))
      }
      req.requestID = options["requestId"] as? String ?? ""
      req.cacheMode = options["cache"] as? String ?? ""
      if let rawBlob = options["bodyBlobId"], !(rawBlob is NSNull) {
        guard let bid = rawBlob as? String else {
          return .invalid("fetch: bodyBlobId must be a string")
        }
        req.bodyBlobID = bid
      }
      if let rawMp = options["bodyMultipart"], !(rawMp is NSNull) {
        guard let arr = rawMp as? [Any] else {
          return .invalid("fetch: bodyMultipart must be an array")
        }
        guard arr.count <= AetherBlobRegistry.maxMultipartParts else {
          return .invalid(
            "fetch: bodyMultipart exceeds maximum of \(AetherBlobRegistry.maxMultipartParts) parts")
        }
        for rawItem in arr {
          guard let item = rawItem as? [String: Any], let name = item["name"] as? String else {
            return .invalid("fetch: bodyMultipart entries must be objects with a string name")
          }
          var mp = ClientPluginCall.MultipartPart()
          mp.name = name
          if let v = item["value"], !(v is NSNull) {
            guard let vs = v as? String else {
              return .invalid("fetch: bodyMultipart value must be a string")
            }
            mp.value = vs
          }
          if let b = item["blobId"], !(b is NSNull) {
            guard let bs = b as? String else {
              return .invalid("fetch: bodyMultipart blobId must be a string")
            }
            mp.blobID = bs
          }
          if let fn = item["filename"], !(fn is NSNull) {
            guard let fns = fn as? String else {
              return .invalid("fetch: bodyMultipart filename must be a string")
            }
            mp.filename = fns
          }
          req.bodyMultipart.append(mp)
        }
      }
      if let rawSubs = options["bodyBlobSubstitutions"], !(rawSubs is NSNull) {
        guard let dict = rawSubs as? [String: Any] else {
          return .invalid("fetch: bodyBlobSubstitutions must be an object")
        }
        guard dict.count <= AetherBlobRegistry.maxSubstitutions else {
          return .invalid(
            "fetch: bodyBlobSubstitutions exceeds maximum of \(AetherBlobRegistry.maxSubstitutions) entries"
          )
        }
        for (placeholder, rawSpec) in dict {
          guard let spec = rawSpec as? [String: Any],
            let bid = spec["blobId"] as? String,
            let enc = spec["encoding"] as? String
          else {
            return .invalid(
              "fetch: bodyBlobSubstitutions entries must have string blobId and encoding")
          }
          var bs = ClientPluginCall.BlobSubstitution()
          bs.placeholder = placeholder
          bs.blobID = bid
          bs.encoding = enc
          req.bodyBlobSubstitutions.append(bs)
        }
      }
      if let rawSecrets = options["secretHeaders"], !(rawSecrets is NSNull) {
        guard let rawArr = rawSecrets as? [Any] else {
          return .invalid("fetch: secretHeaders must be an array of objects")
        }
        guard rawArr.count <= SecureStorageRegistry.maxSecretHeaders else {
          return .invalid(
            "fetch: secretHeaders exceeds maximum of \(SecureStorageRegistry.maxSecretHeaders) entries"
          )
        }
        for rawItem in rawArr {
          guard let item = rawItem as? [String: Any] else {
            return .invalid("fetch: each secretHeaders entry must be an object")
          }
          guard let headerName = item["headerName"] as? String else {
            return .invalid("fetch: secretHeaders headerName is not a valid HTTP header token")
          }
          guard let secretKey = item["secretKey"] as? String else {
            return .invalid("fetch: secretHeaders secretKey is invalid")
          }
          let prefix: String
          if let rawPrefix = item["prefix"], !(rawPrefix is NSNull) {
            guard let p = rawPrefix as? String else {
              return .invalid("fetch: secretHeaders prefix must be a string")
            }
            prefix = p
          } else {
            prefix = ""
          }
          var sh = ClientPluginCall.SecretHeaderRef()
          sh.headerName = headerName
          sh.secretKey = secretKey
          sh.prefix = prefix
          req.secretHeaders.append(sh)
        }
      }
      return .request(.httpFetch(req))
    case "abort":
      var req = ClientPluginCall.HttpAbortRequest()
      req.requestID = params["requestId"] as? String ?? ""
      return .request(.httpAbort(req))
    default:
      return unsupportedMethod
    }

  case "sse":
    switch method {
    case "subscribe":
      var req = ClientPluginCall.SseSubscribeRequest()
      req.subscriptionID = params["subscriptionId"] as? String ?? ""
      req.channels = (params["channels"] as? [Any])?.compactMap { $0 as? String } ?? []
      req.endpoint = params["endpoint"] as? String ?? ""
      req.noReconnect = (params["reconnect"] as? Bool) == false
      return .request(.sseSubscribe(req))
    case "unsubscribe":
      var req = ClientPluginCall.SseUnsubscribeRequest()
      req.subscriptionID = params["subscriptionId"] as? String ?? ""
      return .request(.sseUnsubscribe(req))
    default:
      return unsupportedMethod
    }

  case "host":
    switch method {
    case "invoke":
      var req = ClientPluginCall.HostInvokeRequest()
      req.functionID = params["functionId"] as? String ?? ""
      if let argsObj = params["args"] as? [String: Any],
        JSONSerialization.isValidJSONObject(argsObj),
        let data = try? JSONSerialization.data(withJSONObject: argsObj),
        let json = String(data: data, encoding: .utf8)
      {
        req.argsJson = json
      } else {
        req.argsJson = "{}"
      }
      return .request(.hostInvoke(req))
    default:
      return unsupportedMethod
    }

  case "secureStorage":
    switch method {
    case "set":
      guard let key = params["key"] as? String else {
        return .invalid("Aether.secureStorage.set: key must match ^[A-Za-z0-9._-]{1,64}$")
      }
      guard let value = params["value"] as? String else {
        return .invalid("Aether.secureStorage.set: value must be a non-empty string")
      }
      let options = params["options"] as? [String: Any]
      let rawHostsAny = options?["allowedHosts"] ?? params["allowedHosts"]
      guard let rawHosts = rawHostsAny as? [Any] else {
        return .invalid("Aether.secureStorage.set: options.allowedHosts must be a non-empty array")
      }
      guard rawHosts.count <= SecureStorageRegistry.maxAllowedHosts else {
        return .invalid(
          "Aether.secureStorage.set: allowedHosts must contain 1 to \(SecureStorageRegistry.maxAllowedHosts) exact hostnames"
        )
      }
      var hosts: [String] = []
      hosts.reserveCapacity(rawHosts.count)
      for rawHost in rawHosts {
        guard let h = rawHost as? String else {
          return .invalid("Aether.secureStorage.set: allowedHosts entries must be strings")
        }
        hosts.append(h)
      }
      var req = ClientPluginCall.SecureStorageSetRequest()
      req.key = key
      req.value = value
      req.allowedHosts = hosts
      return .request(.secureStorageSet(req))
    case "has":
      guard let key = params["key"] as? String else {
        return .invalid("Aether.secureStorage.has: key must match ^[A-Za-z0-9._-]{1,64}$")
      }
      var req = ClientPluginCall.SecureStorageHasRequest()
      req.key = key
      return .request(.secureStorageHas(req))
    case "remove":
      guard let key = params["key"] as? String else {
        return .invalid("Aether.secureStorage.remove: key must match ^[A-Za-z0-9._-]{1,64}$")
      }
      var req = ClientPluginCall.SecureStorageRemoveRequest()
      req.key = key
      return .request(.secureStorageRemove(req))
    default:
      return unsupportedMethod
    }

  case "blobs":
    guard let blobId = params["blobId"] as? String else {
      return .invalid("Aether.blobs.\(method): blobId is invalid")
    }
    switch method {
    case "stat":
      var req = ClientPluginCall.BlobStatRequest()
      req.blobID = blobId
      return .request(.blobStat(req))
    case "release":
      var req = ClientPluginCall.BlobReleaseRequest()
      req.blobID = blobId
      return .request(.blobRelease(req))
    case "url":
      var req = ClientPluginCall.BlobUrlRequest()
      req.blobID = blobId
      return .request(.blobUrl(req))
    default:
      return unsupportedMethod
    }

  default:
    return .invalid("Unsupported plugin \(plugin)")
  }
}

private let maxHostFunctionIDBytes = 256
private let maxHostInvokeValueBytes = 256 * 1024

private func decodeHostInvokeArgs(_ argsJson: String) -> [String: String]? {
  if argsJson.isEmpty { return [:] }
  guard let data = argsJson.data(using: .utf8),
    let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
  else {
    return nil
  }
  var out: [String: String] = [:]
  out.reserveCapacity(obj.count)
  for (key, value) in obj {
    if value is NSNull {
      out[key] = "null"
    } else if let str = value as? String {
      out[key] = str
    } else if let num = value as? NSNumber {
      if CFGetTypeID(num) == CFBooleanGetTypeID() {
        out[key] = num.boolValue ? "true" : "false"
      } else {
        out[key] = num.stringValue
      }
    } else if JSONSerialization.isValidJSONObject(value),
      let subData = try? JSONSerialization.data(withJSONObject: value),
      let subStr = String(data: subData, encoding: .utf8)
    {
      out[key] = subStr
    } else {
      out[key] = String(describing: value)
    }
  }
  return out
}

/// The script API's string spelling of a plugin call (`plugin: "clipboard", method: "readText"`,
/// params as JSON). A thin adapter: the call is translated into a `ClientPluginCall` and
/// dispatched by the typed function above, so both spellings share one implementation.
public func dispatchNativePluginCall(
  plugin: String,
  method: String,
  callbackId: String,
  params: String,
  context: PluginCallContext
) {
  // Denied before a parameter is read, so a malformed denied call still reads as denied.
  if !context.trust.isTrusted,
    let denial = untrustedRouteDenial(
      plugin: plugin, method: method,
      hasUserActivation: UserActivation.shared.isActive(for: context.stateStore))
  {
    RuntimeEnv.shared.logger.error(
      "[Security] \(plugin, privacy: .public).\(method, privacy: .public) is blocked on untrusted route"
    )
    resolvePluginCallback(
      context, callbackId: callbackId, success: false, resultJson: jsonErrorPayload(denial))
    return
  }
  let parsedJson: [String: Any] = {
    guard let data = params.data(using: .utf8),
      let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
    else { return [:] }
    return obj
  }()
  switch legacyPluginRequest(plugin: plugin, method: method, params: parsedJson) {
  case .request(let request):
    var call = ClientPluginCall()
    call.callbackID = callbackId
    call.request = request
    dispatchNativePluginCall(call: call, context: context)
  case .invalid(let message):
    resolvePluginCallback(
      context, callbackId: callbackId, success: false, resultJson: jsonErrorPayload(message))
  }
}

/// Tracks in-flight script `http.fetch` tasks keyed by owning `StateStore`.
/// Cancelled automatically when `RouteTrustRegistry.shared.unregister(_:)` runs for a store.
public final class ActiveFetchRegistry: @unchecked Sendable {
  public static let shared = ActiveFetchRegistry()
  private let lock = NSLock()
  private let entries = NSMapTable<StateStore, TaskBox>.weakToStrongObjects()
  private var nextToken: UInt64 = 1
  private var _sessionOverride: URLSession?

  internal var sessionOverride: URLSession? {
    get {
      lock.lock()
      defer { lock.unlock() }
      return _sessionOverride
    }
    set {
      lock.lock()
      _sessionOverride = newValue
      lock.unlock()
    }
  }

  private final class TaskBox {
    var tasks: [String: URLSessionTask] = [:]
    var pending: [String: UInt64] = [:]
    var isEmpty: Bool { tasks.isEmpty && pending.isEmpty }
  }

  func beginPending(store: StateStore, requestID: String) -> UInt64 {
    lock.lock()
    let token = nextToken
    nextToken &+= 1
    if nextToken == 0 { nextToken = 1 }
    let box = entries.object(forKey: store) ?? TaskBox()
    let previous = box.tasks.removeValue(forKey: requestID)
    box.pending[requestID] = token
    entries.setObject(box, forKey: store)
    lock.unlock()
    previous?.cancel()
    return token
  }

  func isPending(store: StateStore, requestID: String, token: UInt64) -> Bool {
    lock.lock()
    defer { lock.unlock() }
    return entries.object(forKey: store)?.pending[requestID] == token
  }

  @discardableResult
  func promotePending(
    store: StateStore, requestID: String, token: UInt64, task: URLSessionTask
  ) -> Bool {
    lock.lock()
    defer { lock.unlock() }
    guard let box = entries.object(forKey: store),
      box.pending[requestID] == token
    else { return false }
    box.pending.removeValue(forKey: requestID)
    box.tasks[requestID] = task
    return true
  }

  @discardableResult
  func finishPending(store: StateStore, requestID: String, token: UInt64) -> Bool {
    lock.lock()
    defer { lock.unlock() }
    guard let box = entries.object(forKey: store),
      box.pending[requestID] == token
    else { return false }
    box.pending.removeValue(forKey: requestID)
    if box.isEmpty { entries.removeObject(forKey: store) }
    return true
  }

  func register(store: StateStore, requestID: String, task: URLSessionTask) {
    lock.lock()
    let box = entries.object(forKey: store) ?? TaskBox()
    box.pending.removeValue(forKey: requestID)
    let previous = box.tasks.updateValue(task, forKey: requestID)
    entries.setObject(box, forKey: store)
    lock.unlock()
    previous?.cancel()
  }

  /// Removes `requestID` if it still points to `taskID`. Returns true if removed (meaning it had
  /// not already been cancelled via `cancel` or `cancelAll`).
  @discardableResult
  func removeIfSame(store: StateStore, requestID: String, taskID: Int) -> Bool {
    lock.lock()
    defer { lock.unlock() }
    guard let box = entries.object(forKey: store),
      let current = box.tasks[requestID],
      current.taskIdentifier == taskID
    else { return false }
    box.tasks.removeValue(forKey: requestID)
    if box.isEmpty { entries.removeObject(forKey: store) }
    return true
  }

  @discardableResult
  public func cancel(store: StateStore, requestID: String) -> Bool {
    lock.lock()
    guard let box = entries.object(forKey: store) else {
      lock.unlock()
      return false
    }
    let removed = box.tasks.removeValue(forKey: requestID)
    let removedPending = box.pending.removeValue(forKey: requestID)
    if box.isEmpty { entries.removeObject(forKey: store) }
    lock.unlock()
    if let removed {
      removed.cancel()
      return true
    }
    return removedPending != nil
  }

  public func cancelAll(for store: StateStore) {
    lock.lock()
    let tasks = entries.object(forKey: store).map { Array($0.tasks.values) } ?? []
    entries.removeObject(forKey: store)
    lock.unlock()
    for task in tasks {
      task.cancel()
    }
  }

  public func activeCount(for store: StateStore) -> Int {
    lock.lock()
    defer { lock.unlock() }
    return entries.object(forKey: store).map { $0.tasks.count + $0.pending.count } ?? 0
  }
}

/// Tracks script-owned `Aether.subscribe()` `SseClient` instances keyed by owning `StateStore`.
/// Cleared automatically when `RouteTrustRegistry.shared.unregister(_:)` runs for a store.
public final class SseSubscriptionRegistry: @unchecked Sendable {
  public static let shared = SseSubscriptionRegistry()
  private let lock = NSLock()
  private let entries = NSMapTable<StateStore, SubscriptionBox>.weakToStrongObjects()
  private var _sessionConfiguration: URLSessionConfiguration = {
    let config = URLSessionConfiguration.ephemeral
    config.httpShouldSetCookies = false
    config.httpCookieAcceptPolicy = .never
    config.urlCache = nil
    return config
  }()

  private final class SubscriptionBox {
    var clients: [String: SseClient] = [:]
  }

  internal var sessionConfiguration: URLSessionConfiguration {
    get {
      lock.lock()
      defer { lock.unlock() }
      return _sessionConfiguration
    }
    set {
      lock.lock()
      defer { lock.unlock() }
      _sessionConfiguration = newValue
    }
  }

  private func closeClient(_ client: SseClient) {
    client.onEvent = nil
    client.onRawEvent = nil
    client.onError = nil
    client.onClose = nil
    client.close()
  }

  func register(store: StateStore, subscriptionId: String, client: SseClient) {
    lock.lock()
    let box = entries.object(forKey: store) ?? SubscriptionBox()
    let previous = box.clients.updateValue(client, forKey: subscriptionId)
    entries.setObject(box, forKey: store)
    lock.unlock()
    if let previous { closeClient(previous) }
  }

  @discardableResult
  public func remove(store: StateStore, subscriptionId: String) -> Bool {
    lock.lock()
    guard let box = entries.object(forKey: store) else {
      lock.unlock()
      return false
    }
    let removed = box.clients.removeValue(forKey: subscriptionId)
    if box.clients.isEmpty {
      entries.removeObject(forKey: store)
    }
    lock.unlock()
    if let removed {
      closeClient(removed)
      return true
    }
    return false
  }

  @discardableResult
  public func removeIfSame(store: StateStore, subscriptionId: String, client: SseClient) -> Bool {
    lock.lock()
    guard let box = entries.object(forKey: store), box.clients[subscriptionId] === client else {
      lock.unlock()
      return false
    }
    box.clients.removeValue(forKey: subscriptionId)
    if box.clients.isEmpty {
      entries.removeObject(forKey: store)
    }
    lock.unlock()
    closeClient(client)
    return true
  }

  public func closeAll(for store: StateStore) {
    lock.lock()
    let clients = entries.object(forKey: store).map { Array($0.clients.values) } ?? []
    entries.removeObject(forKey: store)
    lock.unlock()
    for client in clients {
      closeClient(client)
    }
  }

  public func activeCount(for store: StateStore) -> Int {
    lock.lock()
    defer { lock.unlock() }
    return entries.object(forKey: store)?.clients.count ?? 0
  }
}

public struct RouterLocationEntry: Hashable, Sendable {
  public let pathname: String
  public let search: String
  public let hash: String
  public let stateJson: String
  public let hasTitle: Bool
  public let title: String
  public let allowTitle: Bool
}

/// Per-route in-memory same-route `Aether.router` location stack and pop listeners, keyed by
/// owning `StateStore`. Cleared on route swap and `RouteTrustRegistry.unregister`.
public final class RouterLocationRegistry: @unchecked Sendable {
  public static let shared = RouterLocationRegistry()
  public static let didChangeNotification = Notification.Name("AetherRouterLocationDidChange")

  private static let maxStackDepth = 200
  private static let maxSubscribers = 64
  private static let maxPathnameBytes = 16 * 1024
  private static let maxSearchBytes = 64 * 1024
  private static let maxHashBytes = 64 * 1024
  private static let maxStateBytes = 256 * 1024
  private static let maxTitleBytes = 4 * 1024

  private final class StoreBox {
    var stack: [RouterLocationEntry] = []
    var subscribers: [String: @Sendable (String) -> Void] = [:]
    var onTitleChanged: (@Sendable (String) -> Void)?
    var isTitleAllowedNow: @Sendable () -> Bool = { false }
  }

  private let lock = NSLock()
  private let entries = NSMapTable<StateStore, StoreBox>.weakToStrongObjects()
  private var epochCounter: UInt64 = 0

  private static func truncateUtf8(_ value: String, maxBytes: Int) -> String {
    let bytes = Array(value.utf8)
    guard bytes.count > maxBytes else { return value }
    var end = maxBytes
    while end > 0 && (bytes[end] & 0xC0) == 0x80 { end -= 1 }
    return String(decoding: bytes[..<end], as: UTF8.self)
  }

  private static func parseRoute(_ raw: String) -> (String, String, String) {
    let beforeHash: Substring
    let hash: String
    if let hIdx = raw.firstIndex(of: "#") {
      beforeHash = raw[..<hIdx]
      let next = raw.index(after: hIdx)
      hash = next < raw.endIndex ? truncateUtf8(String(raw[hIdx...]), maxBytes: maxHashBytes) : ""
    } else {
      beforeHash = raw[...]
      hash = ""
    }
    if let qIdx = beforeHash.firstIndex(of: "?") {
      let pathname = truncateUtf8(String(beforeHash[..<qIdx]), maxBytes: maxPathnameBytes)
      let next = beforeHash.index(after: qIdx)
      let search =
        next < beforeHash.endIndex
        ? truncateUtf8(String(beforeHash[qIdx...]), maxBytes: maxSearchBytes)
        : ""
      return (pathname, search, hash)
    }
    return (truncateUtf8(String(beforeHash), maxBytes: maxPathnameBytes), "", hash)
  }

  public func seedRoute(_ route: String, for store: StateStore) {
    guard !route.isEmpty else { return }
    store.setState(key: "_aether_loc_route", value: route)
  }

  private static func postDidChange() {
    DispatchQueue.main.async {
      NotificationCenter.default.post(name: didChangeNotification, object: nil)
    }
  }

  @discardableResult
  public func update(
    for store: StateStore,
    seedRoute: String,
    initialTitle: String? = nil,
    search: String,
    hash: String,
    stateJson: String,
    hasTitle: Bool,
    title: String,
    replace: Bool,
    allowTitle: Bool = false,
    isTitleAllowedNow: (@Sendable () -> Bool)? = nil,
    onTitleChanged: (@Sendable (String) -> Void)? = nil
  ) -> Bool {
    let normSearch = search == "?" ? "" : search
    let normHash = hash == "#" ? "" : hash
    let normState = stateJson.isEmpty ? "null" : stateJson
    let effHasTitle = allowTitle && hasTitle
    let effTitle = effHasTitle ? title : ""
    guard
      (normSearch.isEmpty || normSearch.hasPrefix("?")),
      (normHash.isEmpty || normHash.hasPrefix("#")),
      normSearch.utf8.count <= Self.maxSearchBytes,
      normHash.utf8.count <= Self.maxHashBytes,
      normState.utf8.count <= Self.maxStateBytes,
      (!effHasTitle || effTitle.utf8.count <= Self.maxTitleBytes)
    else {
      return false
    }
    var canPopChanged = false
    var titleToApply: String? = nil
    lock.lock()
    let box: StoreBox
    if let existing = entries.object(forKey: store) {
      box = existing
    } else {
      let created = StoreBox()
      entries.setObject(created, forKey: store)
      box = created
    }
    if allowTitle {
      if let cb = onTitleChanged { box.onTitleChanged = cb }
      if let check = isTitleAllowedNow { box.isTitleAllowedNow = check }
    }
    if box.stack.isEmpty {
      let (p, s, h) = Self.parseRoute(seedRoute)
      let initHasTitle = allowTitle && initialTitle != nil
      box.stack.append(
        RouterLocationEntry(
          pathname: p,
          search: s,
          hash: h,
          stateJson: "null",
          hasTitle: initHasTitle,
          title: initHasTitle ? (initialTitle ?? "") : "",
          allowTitle: initHasTitle))
    }
    let wasCanPop = box.stack.count > 1
    let top = box.stack[box.stack.count - 1]
    if !replace && top.search == normSearch && top.hash == normHash && top.stateJson == normState {
      lock.unlock()
      return true
    }
    let inheritTitle = allowTitle && !effHasTitle && top.allowTitle && top.hasTitle
    let entry = RouterLocationEntry(
      pathname: top.pathname,
      search: normSearch,
      hash: normHash,
      stateJson: normState,
      hasTitle: effHasTitle || inheritTitle,
      title: effHasTitle ? effTitle : (inheritTitle ? top.title : ""),
      allowTitle: effHasTitle || inheritTitle)
    if replace {
      box.stack[box.stack.count - 1] = entry
    } else {
      if box.stack.count >= Self.maxStackDepth {
        box.stack.removeFirst()
      }
      box.stack.append(entry)
    }
    canPopChanged = (box.stack.count > 1) != wasCanPop
    if effHasTitle && onTitleChanged != nil && (!top.hasTitle || top.title != effTitle) {
      titleToApply = effTitle
    }
    lock.unlock()
    if let t = titleToApply { onTitleChanged?(t) }
    if canPopChanged { Self.postDidChange() }
    return true
  }

  @discardableResult
  public func pop(for store: StateStore) -> Bool {
    lock.lock()
    guard let box = entries.object(forKey: store), box.stack.count > 1 else {
      lock.unlock()
      return false
    }
    let popped = box.stack.removeLast()
    let prev = box.stack[box.stack.count - 1]
    let depth = box.stack.count
    let canPopChanged = depth <= 1
    let subs = Array(box.subscribers.values)
    let titleCb = box.onTitleChanged
    let checkAllowed = box.isTitleAllowedNow
    let restoredTitle: String? =
      (prev.allowTitle && prev.hasTitle && (!popped.hasTitle || prev.title != popped.title))
      ? prev.title : nil
    lock.unlock()
    if let t = restoredTitle, checkAllowed() { titleCb?(t) }
    if canPopChanged { Self.postDidChange() }
    let envelope = jsonObjectLiteral([
      "kind": "pop",
      "pathname": prev.pathname,
      "search": prev.search,
      "hash": prev.hash,
      "stateJson": prev.stateJson,
      "hasTitle": prev.hasTitle && prev.allowTitle,
      "title": prev.allowTitle ? prev.title : "",
      "source": "pop",
      "depth": depth,
    ])
    for sub in subs {
      sub(envelope)
    }
    return true
  }

  public func canPop(for store: StateStore) -> Bool {
    lock.lock()
    defer { lock.unlock() }
    return (entries.object(forKey: store)?.stack.count ?? 0) > 1
  }

  public func depth(for store: StateStore) -> Int {
    lock.lock()
    defer { lock.unlock() }
    return entries.object(forKey: store)?.stack.count ?? 0
  }

  public func current(for store: StateStore) -> RouterLocationEntry? {
    lock.lock()
    defer { lock.unlock() }
    return entries.object(forKey: store)?.stack.last
  }

  public func subscribe(
    for store: StateStore, subscriptionId: String, callback: @escaping @Sendable (String) -> Void
  ) {
    lock.lock()
    let box: StoreBox
    if let existing = entries.object(forKey: store) {
      box = existing
    } else {
      let created = StoreBox()
      entries.setObject(created, forKey: store)
      box = created
    }
    // Bound script-reachable subscribers: locationSubscribe is allowed on untrusted
    // routes, so without a cap a script can grow this map (and every pop's fan-out)
    // without limit. Re-subscribing an existing id still replaces its callback.
    if box.subscribers[subscriptionId] != nil || box.subscribers.count < Self.maxSubscribers {
      box.subscribers[subscriptionId] = callback
    }
    lock.unlock()
  }

  public func unsubscribe(for store: StateStore, subscriptionId: String) {
    lock.lock()
    if let box = entries.object(forKey: store) {
      box.subscribers.removeValue(forKey: subscriptionId)
      if box.stack.count <= 1 && box.subscribers.isEmpty {
        entries.removeObject(forKey: store)
      }
    }
    lock.unlock()
  }

  public func clear(for store: StateStore) {
    lock.lock()
    let hadCanPop = (entries.object(forKey: store)?.stack.count ?? 0) > 1
    entries.removeObject(forKey: store)
    epochCounter &+= 1
    let ep = epochCounter
    lock.unlock()
    store.setState(key: "_aether_loc_epoch", value: String(ep))
    if hadCanPop { Self.postDidChange() }
  }
}
