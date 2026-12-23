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

// Server action execution, response filtering and the state-write trust gate.

import Foundation
import SwiftUI
import aether_client_core_shared
import os

#if canImport(UIKit)
  import UIKit
#endif

/// Test seam: the suite swaps in a `URLSession` backed by `MockURLProtocol` before exercising the
/// code under test and restores `.shared` afterwards. Production never writes it, and `URLSession`
/// is thread-safe, so the unsynchronised global is acceptable -- but it is a test seam only.
nonisolated(unsafe) internal var urlSessionForServerActions: URLSession = URLSession.shared

/// The one ephemeral session every untrusted-route request goes through: no cookies, no
/// credential store, no cache shared with host traffic. A single instance rather than one per call
/// so connection reuse still works and so tests can reason about it.
let untrustedRouteSession: URLSession = {
  let config = URLSessionConfiguration.ephemeral
  config.httpShouldSetCookies = false
  config.httpCookieAcceptPolicy = .never
  return URLSession(configuration: config)
}()

/// Cookieless, redirect-blocking session for native `.pb` MCP App guest network requests so
/// `connectDomains` cannot be bypassed by an HTTP 3xx redirect.
let mcpGuestUrlSession: URLSession = {
  let config = URLSessionConfiguration.ephemeral
  config.httpShouldSetCookies = false
  config.httpCookieAcceptPolicy = .never
  return URLSession(
    configuration: config, delegate: ScriptFetchRedirectGuard(policy: nil), delegateQueue: nil)
}()

/// Picks the session for a server-action request under `trust`.
///
/// A test-installed `urlSessionForServerActions` override wins for both trust levels (it is how the
/// suite intercepts requests); otherwise untrusted routes use `untrustedRouteSession`. A trusted
/// route of an app a developer host opened in a session of its own uses that session's network
/// identity (`RuntimeEnv.sessionURLSession`), never the host's shared cookies; without one
/// it gets the cookieless untrusted session.
func serverActionSession(trust: RouteTrust, isMcpGuest: Bool = false) -> URLSession {
  if urlSessionForServerActions !== URLSession.shared {
    return urlSessionForServerActions
  }
  if isMcpGuest { return mcpGuestUrlSession }
  guard trust.isTrusted else { return untrustedRouteSession }
  if trust.sessionOrigin != nil {
    return RuntimeEnv.shared.sessionURLSession ?? untrustedRouteSession
  }
  return urlSessionForServerActions
}

// MARK: - State-write trust gate

/// Where a state key that is about to be written came from. Defined in the shared Rust core
/// (`aether_client_core_shared.StateWriteSource`) and re-exported here so callers importing
/// `AetherUXSdk` can reference it directly.
public typealias StateWriteSource = aether_client_core_shared.StateWriteSource

/// The key a route under `trust` may actually write for `key`, or `nil` when the write must be
/// dropped. Delegated to the shared Rust core (`aetherGatedStateKey`) so iOS and Android enforce
/// the exact same state-write trust boundary.
public func gatedStateKey(_ key: String, source: StateWriteSource, trust: RouteTrust) -> String? {
  aetherGatedStateKey(rawKey: key, isTrusted: trust.isTrusted, source: source)
}

/// Writes `value` under the gated form of `key`, recording sandbox keys on `stateStore` for the
/// purge on navigation. Returns the key actually written, or `nil` when the gate dropped the write.
@discardableResult
public func writeGatedState(
  key: String,
  value: String,
  source: StateWriteSource,
  stateStore: StateStore,
  trust: RouteTrust
) -> String? {
  guard
    let effective = stateStore.writeGatedState(
      key: key, value: value, source: source, isTrusted: trust.isTrusted)
  else {
    RuntimeEnv.shared.logger.warning(
      "[Aether Security] Dropped \(String(describing: source), privacy: .public) write to reserved or out-of-sandbox key \(key, privacy: .private)"
    )
    return nil
  }
  return effective
}

/// `writeGatedState` for a raw `fetch` body whose type is known: with `asJson` the JSON text lands
/// as the value it encodes, without it as the exact text (`await res.text()`), never re-read from
/// its spelling (`StateStore::write_gated_typed_state`).
@discardableResult
func writeGatedTypedState(
  key: String,
  value: String,
  asJson: Bool,
  source: StateWriteSource,
  stateStore: StateStore,
  trust: RouteTrust
) -> String? {
  guard
    let effective = stateStore.writeGatedTypedState(
      key: key, value: value, asJson: asJson, source: source, isTrusted: trust.isTrusted)
  else {
    RuntimeEnv.shared.logger.warning(
      "[Aether Security] Dropped \(String(describing: source), privacy: .public) write to reserved or out-of-sandbox key \(key, privacy: .private)"
    )
    return nil
  }
  return effective
}

/// `url` with `params` appended as an `application/x-www-form-urlencoded` query string (after any
/// query it already has), keys sorted for a stable URL; `url` itself when there are none.
func appendingQueryParams(_ url: URL, _ params: [String: String]) -> URL {
  guard !params.isEmpty, var comps = URLComponents(url: url, resolvingAgainstBaseURL: true) else {
    return url
  }
  var allowed = CharacterSet.alphanumerics
  allowed.insert(charactersIn: "-._*")
  func encode(_ s: String) -> String {
    (s.addingPercentEncoding(withAllowedCharacters: allowed) ?? s).replacingOccurrences(
      of: "%20", with: "+")
  }
  let added = params.keys.sorted().map { "\(encode($0))=\(encode(params[$0] ?? ""))" }
    .joined(separator: "&")
  if let existing = comps.percentEncodedQuery, !existing.isEmpty {
    comps.percentEncodedQuery = existing + "&" + added
  } else {
    comps.percentEncodedQuery = added
  }
  return comps.url ?? url
}

/// Whether a server-action response may write `key` into the state store. Kept as the boolean
/// view of `gatedStateKey` for callers that only need the decision.
func isServerResponseKeyWritable(_ key: String, trust: RouteTrust) -> Bool {
  gatedStateKey(key, source: .serverResponse, trust: trust) != nil
}

// MARK: - Request / response types

/// `Accept` for `FETCH_RESOURCE`: protobuf (`LayoutResponse` / `StateDelta`) preferred, JSON
/// welcome. Server actions take their `Accept` from `aetherPrepareServerActionRequest` instead
/// (`application/json` over HTTP).
let resourceAccept = "application/x-protobuf, application/json;q=0.9"

/// Whether a response `Content-Type` names a protobuf body. Mirrors the Rust core's
/// `is_protobuf_content_type`: the media type alone, parameters such as `; charset=binary` ignored.
func isProtobufContentType(_ contentType: String?) -> Bool {
  guard let contentType else { return false }
  let mediaType =
    contentType.split(separator: ";", maxSplits: 1, omittingEmptySubsequences: false)
    .first.map { $0.trimmingCharacters(in: .whitespaces).lowercased() } ?? ""
  return mediaType == "application/x-protobuf" || mediaType == "application/protobuf"
    || mediaType == "application/octet-stream"
}

/// A server action's successful HTTP exchange: any 2xx status. `data` is the raw body (empty for
/// `204`) and `contentType` its `Content-Type` header. `body` is the body as text: the strict UTF-8
/// decode of a text response, or a lossy one of a protobuf resource response.
public struct ServerActionResponse: Equatable, Sendable {
  public let statusCode: Int
  public let body: String
  public let data: Data
  public let contentType: String?

  public init(statusCode: Int, body: String, data: Data? = nil, contentType: String? = nil) {
    self.statusCode = statusCode
    self.body = body
    self.data = data ?? Data(body.utf8)
    self.contentType = contentType
  }

  /// Whether the server answered in protobuf. Only resources accept that; the core refuses a
  /// protobuf server-action response over HTTP.
  public var isProtobuf: Bool { isProtobufContentType(contentType) }
}

/// Why a server action produced no usable response. `message` is what lands in
/// `error_state_key` / `resource.<id>.error`; it never contains the URL or the body.
public struct ServerActionError: Error, Equatable, Sendable, CustomStringConvertible {
  public enum Kind: Equatable, Sendable {
    /// `RuntimeEnv.resolve` refused the URL (bad syntax, disallowed scheme, or a relative
    /// URL with no configured host).
    case invalidUrl
    /// An untrusted route asked for plain `http` outside dev mode.
    case insecureUrl
    /// `URLSession` failed before a response arrived (offline, timeout, TLS, cancelled).
    case transport
    /// The response was not an HTTP response.
    case invalidResponse
    /// The server answered outside `200..<300`.
    case httpStatus(Int)
    /// A 2xx body that is not UTF-8 text; the layout cannot consume it.
    case undecodableBody
    /// A gRPC call ended with this non-OK status code (`<error_state_key>_code`).
    case grpcStatus(Int32)
  }
  public let kind: Kind
  public let message: String
  public var description: String { message }

  /// The HTTP status written to `<error_state_key>_status`: the response code for
  /// `.httpStatus`, else `0` (no HTTP response).
  public var httpStatus: Int {
    if case .httpStatus(let code) = kind { return code }
    return 0
  }
}

// Canonical error-key messages (STATE_SEMANTICS §5); the same text as
// `aether_common::http_errors` and every other runtime.
let invalidRequestMessage = "Invalid request"
let invalidResponseMessage = "Invalid response"
let undecodableBodyMessage = "Undecodable response body"

/// `Network error: <kind>` for a failure before any HTTP response. The raw error goes to the
/// dev log at the call site; the state key only ever gets one of the fixed kinds.
func networkErrorMessage(for error: Error) -> String {
  aetherNetworkErrorMessage(kind: networkErrorKind(for: error))
}

/// Maps a `URLSession` error onto the fixed `NetworkErrorKind` token set.
func networkErrorKind(for error: Error) -> String {
  if error is CancellationError { return "aborted" }
  guard let urlError = error as? URLError else { return "unknown" }
  switch urlError.code {
  case .timedOut:
    return "timeout"
  case .cannotFindHost, .dnsLookupFailed:
    return "dns"
  case .secureConnectionFailed, .serverCertificateHasBadDate, .serverCertificateUntrusted,
    .serverCertificateHasUnknownRoot, .serverCertificateNotYetValid,
    .clientCertificateRejected, .clientCertificateRequired,
    .appTransportSecurityRequiresSecureConnection:
    return "tls"
  case .notConnectedToInternet, .networkConnectionLost, .cannotConnectToHost,
    .internationalRoamingOff, .dataNotAllowed, .callIsActive:
    return "offline"
  case .cancelled:
    return "aborted"
  default:
    return "unknown"
  }
}

/// The request `performServerRequest` sent and, when no response arrived, the `NetworkErrorKind`
/// of the failure: what the offline action queue keeps (STATE_SEMANTICS.md §6a).
final class SentServerRequest: @unchecked Sendable {
  /// The request as built, before credentials; `nil` once a response arrived.
  var request: URLRequest?
  /// `networkErrorKind(for:)` of the error that ended the exchange without a response.
  var failureKind: String?
}

/// What a request through `performServerRequest` is, which decides its method and headers.
enum ServerRequestKind: Equatable, Sendable {
  /// A `SERVER_ACTION`: a POST whose body and headers are prepared by the shared Rust core
  /// (`aetherPrepareServerActionRequest`, HTTP+JSON).
  case serverAction
  /// A `FETCH_RESOURCE`: a GET with `Accept: application/x-protobuf, application/json;q=0.9`
  /// (`resourceAccept`) and no layout-request headers, matching Android's
  /// `executeFetchResource`.
  case resourceFetch

  var httpMethod: String {
    switch self {
    case .serverAction: return "POST"
    case .resourceFetch: return "GET"
    }
  }
}

/// `ActionTransport.ACTION_TRANSPORT_HTTP_JSON` (`layout.proto`).
let actionTransportHttpJson: Int32 = 1

/// `ActionTransport.ACTION_TRANSPORT_GRPC` (`layout.proto`).
let actionTransportGrpc: Int32 = 2

/// Performs the HTTP exchange of a server action or resource fetch and nothing else: URL
/// resolution, the untrusted-route `https` gate, session selection, the request itself and the
/// status/encoding checks. No state is written here, which is what lets `FETCH_RESOURCE` reuse it
/// without a response body being interpreted as a JSON state map.
func performServerRequest(
  urlStr: String,
  kind: ServerRequestKind,
  params: [String: String],
  trust: RouteTrust,
  rollbackId: String? = nil,
  methodOverride: String? = nil,
  headers: [String: String] = [:],
  rawBody: String? = nil,
  responseMode: Int32 = 0,
  httpErrorsSucceed: Bool = false,
  endpointAuth: Int32 = 0,
  /// `FormEncType` number of a server action's HTTP body
  /// (`aetherPrepareServerActionRequestWithEncoding`): 0 / 1 JSON, 3 urlencoded, 4 multipart,
  /// 5 text.
  encType: Int32 = 0,
  /// Receives the request as sent, for the offline queue (§6a).
  sent: SentServerRequest? = nil,
  /// Optional store so MCP App guest requests enforce `connectDomains` and redirect blocking.
  stateStore: StateStore? = nil
) async -> Result<ServerActionResponse, ServerActionError> {
  let logger = RuntimeEnv.shared.logger
  let isMcpGuest = stateStore.map { McpAppGuestRegistry.shared.isGuest($0) } ?? false

  // Relative URLs resolve against the guest's origin (when URL-fetched) or the configured host;
  // other schemes are refused by `resolve`.
  guard
    let url = isMcpGuest
      ? McpAppGuestRegistry.shared.resolveUrl(urlStr, for: stateStore)
      : RuntimeEnv.shared.resolve(urlStr)
  else {
    logger.error("[ServerAction] Invalid URL \(urlStr, privacy: .private)")
    return .failure(ServerActionError(kind: .invalidUrl, message: "Invalid URL"))
  }
  if isMcpGuest, let store = stateStore, !store.mcpAppIsConnectAllowed(url: url.absoluteString) {
    logger.error("[ServerAction] MCP App guest blocked by connectDomains")
    return .failure(
      ServerActionError(kind: .insecureUrl, message: "Blocked by MCP App connectDomains"))
  }
  if !trust.isTrusted, url.scheme?.lowercased() != "https", !RuntimeEnv.shared.isDevMode {
    logger.error("[ServerAction] Untrusted route blocked from plain-http request")
    return .failure(ServerActionError(kind: .insecureUrl, message: "Insecure URL"))
  }

  let effectiveMethod = methodOverride ?? kind.httpMethod
  // A GET or HEAD server action has no body: its parameters ride on the query string, as on
  // Android and web, except for static `.json` asset endpoints which do not accept query params.
  let bodyless = effectiveMethod == "GET" || effectiveMethod == "HEAD"
  let isStaticJson =
    !urlStr.hasPrefix("/_aether/api/")
    && (urlStr.split(separator: "?", maxSplits: 1, omittingEmptySubsequences: false).first?
      .hasSuffix(".json") ?? false)
  let requestURL =
    (kind == .serverAction && bodyless && rawBody == nil && !isStaticJson)
    ? appendingQueryParams(url, params) : url
  var request = URLRequest(url: requestURL)
  request.httpMethod = effectiveMethod
  if kind == .serverAction {
    if responseMode == 2 || effectiveMethod != "POST" || rawBody != nil {
      // The client headers every request carries (platform, locale, ...), then JSON as the
      // preferred answer in place of the layouts' protobuf-only `Accept`.
      LfhCache.shared.applyHeaders(to: &request)
      request.setValue("application/json", forHTTPHeaderField: "Accept")
      if !bodyless {
        if let rawBody = rawBody {
          // A string body is `text/plain` unless a header says otherwise, as `fetch` sends it.
          request.setValue("text/plain;charset=UTF-8", forHTTPHeaderField: "Content-Type")
          request.httpBody = Data(rawBody.utf8)
        } else if !params.isEmpty {
          let paramPairs = params.map { StateChange(key: $0.key, value: $0.value) }
          if let prepared = try? aetherPrepareServerActionRequestWithEncoding(
            transport: actionTransportHttpJson, encType: encType, action: urlStr,
            rollbackId: rollbackId ?? "", params: paramPairs)
          {
            request.setValue(prepared.contentType, forHTTPHeaderField: "Content-Type")
            request.httpBody = prepared.body
          }
        }
      }
    } else {
      // `applyHeaders` stamps the layout requests' protobuf-only `Accept`; the server-action
      // headers and body from the shared Rust core (`aetherPrepareServerActionRequest`) replace it.
      LfhCache.shared.applyHeaders(to: &request)
      let paramPairs = params.map { StateChange(key: $0.key, value: $0.value) }
      guard
        let prepared = try? aetherPrepareServerActionRequestWithEncoding(
          transport: actionTransportHttpJson, encType: encType, action: urlStr,
          rollbackId: rollbackId ?? "", params: paramPairs)
      else {
        logger.error("[ServerAction] Failed to encode server action request body")
        return .failure(
          ServerActionError(
            kind: .transport, message: invalidRequestMessage))
      }
      request.setValue(prepared.accept, forHTTPHeaderField: "Accept")
      request.setValue(prepared.contentType, forHTTPHeaderField: "Content-Type")
      request.httpBody = prepared.body
    }
    // Forbidden headers never leave a typed action (STATE_SEMANTICS.md §6): the script list
    // (`isForbiddenScriptRequestHeader`) plus the rollback id the client stamps itself, as on
    // Android and web.
    for (k, v) in headers
    where !isForbiddenScriptRequestHeader(k)
      && k.trimmingCharacters(in: .whitespaces).lowercased() != "x-aether-rollback-id"
    {
      request.setValue(v, forHTTPHeaderField: k)
    }
  } else if kind == .resourceFetch {
    // Resources negotiate: a protobuf `LayoutResponse` / `StateDelta` is preferred, JSON still
    // accepted. Matches Android `executeFetchResource`.
    request.setValue(resourceAccept, forHTTPHeaderField: "Accept")
    request.setValue(resolveAcceptLanguageHeader(), forHTTPHeaderField: "Accept-Language")
  }

  let data: Data
  let response: URLResponse
  sent?.request = request
  do {
    if isMcpGuest && !trust.isTrusted {
      (data, response) = try await serverActionSession(trust: trust, isMcpGuest: true).data(
        for: request)
    } else {
      // The user's credentials, where the attachment rule allows them (STATE_SEMANTICS.md §22),
      // with one refresh and retry on a 401.
      (data, response) = try await Auth.shared.data(
        for: request, kind: kind == .serverAction ? .serverAction : .resource, trust: trust,
        endpointAuth: endpointAuth
      ) { try await serverActionSession(trust: trust, isMcpGuest: isMcpGuest).data(for: $0) }
    }
  } catch {
    logger.error(
      "[ServerAction] Error executing server action: \(String(describing: error), privacy: .public)"
    )
    sent?.failureKind = networkErrorKind(for: error)
    return .failure(ServerActionError(kind: .transport, message: networkErrorMessage(for: error)))
  }
  // A response arrived: the server answered, so the action is never queued.
  sent?.request = nil

  guard let httpResponse = response as? HTTPURLResponse else {
    logger.error("[ServerAction] Invalid response type")
    return .failure(ServerActionError(kind: .invalidResponse, message: invalidResponseMessage))
  }
  let code = httpResponse.statusCode
  guard (200..<300).contains(code) || httpErrorsSucceed else {
    logger.error(
      "[ServerAction] \(effectiveMethod, privacy: .public) \(urlStr, privacy: .private) failed with HTTP \(code)"
    )
    return .failure(
      ServerActionError(
        kind: .httpStatus(code), message: aetherHttpErrorMessage(status: Int32(clamping: code))))
  }
  let contentType = httpResponse.value(forHTTPHeaderField: "Content-Type")
  let body: String
  if isProtobufContentType(contentType) {
    // Protobuf is decoded from `data` by the Rust core; the text form is only what a layout that
    // targets a key would store, and Android stores the same lossy text.
    body = String(decoding: data, as: UTF8.self)
  } else if let text = String(data: data, encoding: .utf8) {
    body = text
  } else {
    // This used to be silently ignored: no writes, no `on_success`, no `on_error`. A body the
    // layout cannot read is a failure of the action, so the error plumbing runs.
    logger.error("[ServerAction] Response body is not UTF-8 text")
    return .failure(
      ServerActionError(kind: .undecodableBody, message: undecodableBodyMessage))
  }
  logger.debug("[ServerAction] Response \(body, privacy: .private)")
  return .success(
    ServerActionResponse(statusCode: code, body: body, data: data, contentType: contentType))
}

// MARK: - gRPC transport

/// A host-provided channel for server actions whose endpoint is configured as `"mobile": "grpc"`
/// in `aether_app_config.json`. Register one on `RuntimeEnv.shared.grpcTransport` when the
/// app already has a gRPC stack (grpc-swift, an authenticated channel, ...) that should carry these
/// calls; without one the SDK sends them itself as gRPC-Web over `URLSession`.
public protocol GrpcTransport: Sendable {
  /// Makes one unary call to `grpcPath` (`/package.Service/Method`) with the serialized, unframed
  /// `FormData` request and lowercase metadata (`x-aether-platform`, `x-aether-rollback-id`,
  /// `grpc-timeout` when the endpoint sets `timeout_ms`), returning the serialized, unframed
  /// `ActionResponse`. Throw `GrpcError` for a non-OK status; any other error counts as
  /// `UNAVAILABLE`.
  func unaryCall(grpcPath: String, requestProto: Data, headers: [String: String]) async throws
    -> Data
}

/// A failed gRPC call: `code` is the gRPC status code, `message` becomes `error_state_key`.
public struct GrpcError: Error, Equatable, Sendable {
  public let code: Int32
  public let message: String
  public init(code: Int32, message: String) {
    self.code = code
    self.message = message
  }
}

/// The method an endpoint configured as gRPC calls when it names none.
let defaultGrpcPath = "/aetherux.protocol.AetherActionService/SubmitAction"

/// What the built-in transport sends and accepts.
let grpcWebContentType = "application/grpc-web+proto"

private let grpcStatusOk: Int32 = 0
private let grpcStatusDeadlineExceeded: Int32 = 4
private let grpcStatusInternal: Int32 = 13
private let grpcStatusUnavailable: Int32 = 14

/// A gRPC length-prefixed message starts with a flags byte and a 4-byte big-endian length.
private let grpcFrameHeaderBytes = 5

/// Where a gRPC exchange got to before its response is applied on the main actor.
enum GrpcExchange: Sendable {
  /// An unframed `ActionResponse` from the host transport.
  case hostMessage(Data)
  /// A gRPC-Web response body, with its `Content-Type` and any `grpc-status` / `grpc-message`
  /// headers.
  case webResponse(contentType: String, body: Data, grpcStatus: String?, grpcMessage: String?)
  /// The call failed before a response could be applied.
  case failed(code: Int32, message: String)
}

/// The gRPC status for an HTTP error with no `grpc-status`, per the gRPC HTTP/2 spec's table.
private func grpcStatus(forHttpStatus status: Int) -> Int32 {
  switch status {
  case 400: return grpcStatusInternal
  case 401: return 16  // UNAUTHENTICATED
  case 403: return 7  // PERMISSION_DENIED
  case 404: return 12  // UNIMPLEMENTED
  case 429, 502, 503, 504: return grpcStatusUnavailable
  default: return 2  // UNKNOWN
  }
}

/// Makes one gRPC server-action call, through the host's `GrpcTransport` when one is
/// registered, else as a gRPC-Web POST (`application/grpc-web+proto`) over `URLSession` to
/// `endpointOrigin` + `grpcPath` (or `grpcPath` resolved against `baseURL`). gRPC-Web because
/// `URLSession` cannot read HTTP/2 trailers: the status arrives as `grpc-status` headers (a
/// trailers-only response) or in the body's trailer frame, both of which the core reads.
///
/// The user's credentials ride as metadata where the attachment rule allows them
/// (STATE_SEMANTICS.md §22, `endpointAuth` is `ServerActionParams.auth`); an `UNAUTHENTICATED`
/// answer refreshes them once and retries once.
func performGrpcServerAction(
  urlStr: String,
  params: [String: String],
  trust: RouteTrust,
  rollbackId: String?,
  grpcPath: String,
  endpointOrigin: String,
  timeoutMs: Int32,
  endpointAuth: Int32 = 0,
  stateStore: StateStore? = nil
) async -> GrpcExchange {
  let isMcpGuest = stateStore.map { McpAppGuestRegistry.shared.isGuest($0) } ?? false
  let paramPairs = params.map { StateChange(key: $0.key, value: $0.value) }
  guard
    let prepared = try? aetherPrepareServerActionRequest(
      transport: actionTransportGrpc, action: urlStr, rollbackId: rollbackId ?? "",
      params: paramPairs)
  else {
    return .failed(code: grpcStatusInternal, message: "Failed to encode server action request")
  }
  var headers = ["x-aether-platform": "ios"]
  if let rollbackId, !rollbackId.isEmpty { headers["x-aether-rollback-id"] = rollbackId }
  if timeoutMs > 0 { headers["grpc-timeout"] = "\(timeoutMs)m" }
  var origin = endpointOrigin
  while origin.hasSuffix("/") { origin.removeLast() }
  let targetURL =
    origin.isEmpty
    ? (isMcpGuest
      ? McpAppGuestRegistry.shared.resolveUrl(grpcPath, for: stateStore)
      : RuntimeEnv.shared.resolve(grpcPath))
    : URL(string: origin + grpcPath)
  if isMcpGuest {
    guard let targetURL, let store = stateStore,
      store.mcpAppIsConnectAllowed(url: targetURL.absoluteString)
    else {
      return .failed(code: 7, message: "Blocked by MCP App connectDomains")
    }
  }
  var attached: Auth.Attached?
  if let targetURL, !(isMcpGuest && !trust.isTrusted) {
    attached = await Auth.shared.attach(
      .serverAction, url: targetURL, trust: trust, endpointAuth: endpointAuth)
  }
  func metadata(_ credential: Credential?) -> [String: String] {
    guard let credential else { return headers }
    return headers.merging(
      credential.headers.map { ($0.key.lowercased(), $0.value) }, uniquingKeysWith: { $1 })
  }
  let first = await performGrpcAttempt(
    prepared: prepared, trust: trust, grpcPath: grpcPath, endpointOrigin: endpointOrigin,
    timeoutMs: timeoutMs, metadata: metadata(attached?.credential), isMcpGuest: isMcpGuest,
    stateStore: stateStore)
  guard first.isUnauthenticated, let attached,
    let fresh = await Auth.shared.refresh(attached)
  else { return first }
  return await performGrpcAttempt(
    prepared: prepared, trust: trust, grpcPath: grpcPath, endpointOrigin: endpointOrigin,
    timeoutMs: timeoutMs, metadata: metadata(fresh), isMcpGuest: isMcpGuest,
    stateStore: stateStore)
}

extension GrpcExchange {
  /// Whether the call was refused as `UNAUTHENTICATED` (16), as a failure or a gRPC-Web status.
  var isUnauthenticated: Bool {
    switch self {
    case .failed(let code, _): return code == 16
    case .webResponse(_, _, let status, _):
      return status?.trimmingCharacters(in: .whitespaces) == "16"
    case .hostMessage: return false
    }
  }
}

/// One gRPC call of `performGrpcServerAction`, with `metadata` as given.
private func performGrpcAttempt(
  prepared: PreparedServerActionRequest,
  trust: RouteTrust,
  grpcPath: String,
  endpointOrigin: String,
  timeoutMs: Int32,
  metadata: [String: String],
  isMcpGuest: Bool = false,
  stateStore: StateStore? = nil
) async -> GrpcExchange {
  let logger = RuntimeEnv.shared.logger

  // The host's channel carries the host's credentials; an app opened in a session of its own
  // (or an MCP App guest) never goes through it, even with a gRPC endpoint configured, and uses
  // gRPC-Web instead.
  if !isMcpGuest, trust.sessionOrigin == nil, let host = RuntimeEnv.shared.grpcTransport {
    // The host channel frames messages itself: hand it the bare `FormData`.
    let request = Data(prepared.body.dropFirst(grpcFrameHeaderBytes))
    do {
      let response: Data
      if timeoutMs > 0 {
        response = try await withThrowingTaskGroup(of: Data.self) { group in
          group.addTask {
            try await host.unaryCall(grpcPath: grpcPath, requestProto: request, headers: metadata)
          }
          group.addTask {
            try await Task.sleep(nanoseconds: UInt64(timeoutMs) * 1_000_000)
            throw GrpcError(code: grpcStatusDeadlineExceeded, message: "Deadline exceeded")
          }
          defer { group.cancelAll() }
          guard let first = try await group.next() else {
            throw GrpcError(code: grpcStatusInternal, message: "gRPC call produced nothing")
          }
          return first
        }
      } else {
        response = try await host.unaryCall(
          grpcPath: grpcPath, requestProto: request, headers: metadata)
      }
      return .hostMessage(response)
    } catch let error as GrpcError {
      return .failed(code: error.code, message: error.message)
    } catch {
      logger.error(
        "[ServerAction] gRPC host transport failed: \(String(describing: error), privacy: .public)")
      return .failed(code: grpcStatusUnavailable, message: networkErrorMessage(for: error))
    }
  }

  var origin = endpointOrigin
  while origin.hasSuffix("/") { origin.removeLast() }
  let resolved =
    origin.isEmpty
    ? (isMcpGuest
      ? McpAppGuestRegistry.shared.resolveUrl(grpcPath, for: stateStore)
      : RuntimeEnv.shared.resolve(grpcPath))
    : URL(string: origin + grpcPath)
  guard let url = resolved else {
    logger.error("[ServerAction] Invalid gRPC URL for \(grpcPath, privacy: .private)")
    return .failed(code: grpcStatusInternal, message: "Invalid URL")
  }
  if !trust.isTrusted, url.scheme?.lowercased() != "https", !RuntimeEnv.shared.isDevMode {
    logger.error("[ServerAction] Untrusted route blocked from plain-http request")
    return .failed(code: grpcStatusUnavailable, message: "Insecure URL")
  }
  var request = URLRequest(url: url)
  request.httpMethod = "POST"
  request.setValue(grpcWebContentType, forHTTPHeaderField: "Content-Type")
  request.setValue(grpcWebContentType, forHTTPHeaderField: "Accept")
  request.setValue("1", forHTTPHeaderField: "x-grpc-web")
  for (k, v) in metadata { request.setValue(v, forHTTPHeaderField: k) }
  if timeoutMs > 0 { request.timeoutInterval = TimeInterval(timeoutMs) / 1000 }
  request.httpBody = prepared.body

  let data: Data
  let response: URLResponse
  do {
    (data, response) = try await serverActionSession(trust: trust, isMcpGuest: isMcpGuest).data(
      for: request)
  } catch let error as URLError where error.code == .timedOut {
    return .failed(code: grpcStatusDeadlineExceeded, message: "Deadline exceeded")
  } catch {
    logger.error(
      "[ServerAction] gRPC request failed: \(String(describing: error), privacy: .public)")
    return .failed(code: grpcStatusUnavailable, message: networkErrorMessage(for: error))
  }
  guard let http = response as? HTTPURLResponse else {
    return .failed(code: grpcStatusInternal, message: invalidResponseMessage)
  }
  let headerStatus = http.value(forHTTPHeaderField: "grpc-status")
  if http.statusCode != 200, headerStatus?.isEmpty ?? true {
    return .failed(
      code: grpcStatus(forHttpStatus: http.statusCode),
      message: aetherHttpErrorMessage(status: Int32(clamping: http.statusCode)))
  }
  let contentType = http.value(forHTTPHeaderField: "Content-Type").flatMap {
    $0.isEmpty ? nil : $0
  }
  return .webResponse(
    contentType: contentType ?? grpcWebContentType, body: data, grpcStatus: headerStatus,
    grpcMessage: http.value(forHTTPHeaderField: "grpc-message"))
}

/// Applies a gRPC exchange to `stateStore` through the shared Rust core. A non-OK status has
/// applied nothing.
func applyGrpcExchange(
  _ exchange: GrpcExchange,
  targetKey: String?,
  targetBinding: String?,
  stateStore: StateStore,
  trust: RouteTrust
) -> ActionResponseOutcome {
  let failed = { (code: Int32, message: String) in
    ActionResponseOutcome(
      grpcStatus: code, grpcMessage: message, appliedKeys: 0, resultText: "",
      effectiveTargetBinding: nil)
  }
  do {
    switch exchange {
    case .failed(let code, let message):
      return failed(code, message)
    case .hostMessage(let message):
      return try stateStore.applyActionResponse(
        message: message, targetKey: targetKey, targetBinding: targetBinding,
        isTrusted: trust.isTrusted)
    case .webResponse(let contentType, let body, let status, let message):
      return try stateStore.applyGrpcActionResponse(
        contentType: contentType, body: body, grpcStatus: status, grpcMessage: message,
        targetKey: targetKey, targetBinding: targetBinding, isTrusted: trust.isTrusted)
    }
  } catch {
    return failed(grpcStatusInternal, String(describing: error))
  }
}

/// Runs a `SERVER_ACTION`: sends `params` over the endpoint's transport (`transport`, the
/// `ServerActionParams.mobile_transport` number) -- JSON over HTTP by default, gRPC
/// (`performGrpcServerAction`) when configured -- then applies the response under the caller's
/// trust via the shared Rust core. On failure `errorStateKey` gets the canonical message
/// (STATE_SEMANTICS §5), `<errorStateKey>_status` the HTTP status (0 without a response) and, for
/// gRPC, `<errorStateKey>_code` the status code, the snapshot is rolled back and `onError` runs.
@discardableResult
func executeServerAction(
  urlStr: String,
  params: [String: String],
  targetKey: String?,
  targetBinding: String? = nil,
  errorStateKey: String? = nil,
  stateStore: StateStore,
  snapshot: [String: String]? = nil,
  rollbackOnError: Bool = false,
  trust: RouteTrust,
  onSuccess: [ClientCommand]? = nil,
  onError: [ClientCommand]? = nil,
  rollbackId: String? = nil,
  transport: Int32 = actionTransportHttpJson,
  encType: Int32 = 0,
  grpcPath: String = "",
  endpointOrigin: String = "",
  timeoutMs: Int32 = 0,
  method: Int32 = 0,
  headers: [String: String] = [:],
  rawBody: String? = nil,
  responseMode: Int32 = 0,
  responseBinding: String? = nil,
  httpErrorsSucceed: Bool = false,
  responseAsText: Bool = false,
  endpointAuth: Int32 = 0,
  onProtoCommandsCallback: (@Sendable ([ClientCommand]) -> Void)? = nil
) async -> Result<ServerActionResponse, ServerActionError> {
  let logger = RuntimeEnv.shared.logger
  let dispatchHandler: @Sendable ([ClientCommand]?) -> Void = { handler in
    guard let cmds = handler, !cmds.isEmpty, let protoCb = onProtoCommandsCallback else { return }
    protoCb(cmds)
  }
  // `<r>` as one `{ok, status}` object, as on Android and web (`status` is `0` when no response
  // arrived).
  let writeResponseMeta: @Sendable (String?, Bool, Int) -> Void = { binding, ok, status in
    guard let binding, !binding.isEmpty else { return }
    writeGatedTypedState(
      key: binding, value: "{\"ok\":\(ok),\"status\":\(status)}", asJson: true,
      source: .serverAction, stateStore: stateStore, trust: trust)
  }
  let write: @Sendable (String, String, StateWriteSource) -> String? = { key, value, source in
    writeGatedState(key: key, value: value, source: source, stateStore: stateStore, trust: trust)
  }
  let runFailure: @Sendable (ServerActionError) -> Void = { error in
    // One batch per outcome: subscribers see the error key, the rollback and the flag together
    // instead of rendering an intermediate state.
    stateStore.beginBatch()
    defer { stateStore.commitBatch() }
    writeResponseMeta(responseBinding, false, Int(error.httpStatus))
    if let errKey = errorStateKey, !errKey.isEmpty {
      _ = write(errKey, error.message, .serverAction)
      _ = write(errKey + "_status", String(error.httpStatus), .serverAction)
      if case .grpcStatus(let code) = error.kind {
        _ = write(errKey + "_code", String(code), .serverAction)
      }
    }
    if rollbackOnError, let snap = snapshot {
      for (k, v) in snap {
        _ = write(k, v, .serverAction)
      }
    }
    if let rId = rollbackId, !rId.isEmpty {
      // Either restore or discard the frame; a leaked frame would pin a stale snapshot.
      if rollbackOnError {
        _ = stateStore.rollbackEntityMutation(rollbackId: rId)
      } else {
        _ = stateStore.commitEntityMutation(rollbackId: rId)
      }
    }
    if let rId = rollbackId, !rId.isEmpty {
      _ = write(rId, "true", .serverAction)
    }
    dispatchHandler(onError)
  }

  let isMcpGuest = McpAppGuestRegistry.shared.isGuest(stateStore)
  if transport == actionTransportGrpc && responseMode != 2 {
    let exchange = await performGrpcServerAction(
      urlStr: urlStr, params: params, trust: trust, rollbackId: rollbackId,
      grpcPath: grpcPath.isEmpty ? defaultGrpcPath : grpcPath, endpointOrigin: endpointOrigin,
      timeoutMs: timeoutMs, endpointAuth: endpointAuth, stateStore: stateStore)
    return await MainActor.run { () -> Result<ServerActionResponse, ServerActionError> in
      let outcome = applyGrpcExchange(
        exchange, targetKey: targetKey, targetBinding: targetBinding, stateStore: stateStore,
        trust: trust)
      guard outcome.grpcStatus == grpcStatusOk else {
        logger.error("[ServerAction] gRPC server action failed with status \(outcome.grpcStatus)")
        let isAuthAction =
          !isMcpGuest
          && (endpointAuth > 1
            || (Auth.shared.policy.enabled && endpointAuth != 1 && trust.sessionOrigin == nil))
        let message: String
        if outcome.grpcStatus == 16 && isAuthAction {
          // §22 rule 6: without a provider `sys.auth.status` stays "unknown".
          if Auth.shared.hasProvider { stateStore.markAuthSignedOut() }
          message = "unauthenticated"
        } else {
          message =
            outcome.grpcMessage.isEmpty
            ? "gRPC error \(outcome.grpcStatus)" : outcome.grpcMessage
        }
        let error = ServerActionError(
          kind: .grpcStatus(outcome.grpcStatus),
          message: message)
        runFailure(error)
        return .failure(error)
      }
      if let rId = rollbackId, !rId.isEmpty {
        _ = stateStore.commitEntityMutation(rollbackId: rId)
      }
      dispatchHandler(onSuccess)
      return .success(
        ServerActionResponse(
          statusCode: 200, body: outcome.resultText, contentType: grpcWebContentType))
    }
  }

  let isStaticJson =
    !urlStr.hasPrefix("/_aether/api/")
    && (urlStr.split(separator: "?", maxSplits: 1, omittingEmptySubsequences: false).first?
      .hasSuffix(".json") ?? false)
  let methodOverride: String? = {
    switch method {
    case 1: return "GET"
    case 2: return "POST"
    case 3: return "PUT"
    case 4: return "PATCH"
    case 5: return "DELETE"
    case 6: return "HEAD"
    default: return (responseMode == 2 || isStaticJson) ? "GET" : nil
    }
  }()

  let sent = SentServerRequest()
  let result = await performServerRequest(
    urlStr: urlStr, kind: .serverAction, params: params, trust: trust, rollbackId: rollbackId,
    methodOverride: methodOverride, headers: headers, rawBody: rawBody,
    responseMode: responseMode, httpErrorsSucceed: httpErrorsSucceed, endpointAuth: endpointAuth,
    encType: encType, sent: sent, stateStore: stateStore)

  return await MainActor.run { () -> Result<ServerActionResponse, ServerActionError> in
    switch result {
    case .failure(let error):
      // No response arrived for an action the app queues while offline: keep the exact request
      // for replay, with its optimistic edits applied, instead of failing it (§6a).
      if !isMcpGuest, case .transport = error.kind, let request = sent.request,
        let url = request.url,
        sent.failureKind != nil, sent.failureKind != "aborted",
        OfflineQueue.shared.isQueueable(
          url: url, method: request.httpMethod ?? "POST", isGrpc: false, trust: trust),
        OfflineQueue.shared.enqueue(
          request: request, trust: trust, endpointAuth: endpointAuth, rollbackId: rollbackId,
          stateStore: stateStore)
      {
        return result
      }
      let isAuthAction =
        !isMcpGuest
        && (endpointAuth > 1
          || (Auth.shared.policy.enabled && endpointAuth != 1 && trust.sessionOrigin == nil))
      if case .httpStatus(401) = error.kind, isAuthAction {
        if Auth.shared.hasProvider { stateStore.markAuthSignedOut() }
        let authErr = ServerActionError(kind: .httpStatus(401), message: "unauthenticated")
        runFailure(authErr)
        return .failure(authErr)
      }
      runFailure(error)
      return result

    case .success(let response):
      writeResponseMeta(
        responseBinding, (200..<300).contains(response.statusCode), Int(response.statusCode))
      if responseMode == 2 {
        // `res.json()` lands as the value the body encodes, `res.text()` as the exact text;
        // neither is re-read from its spelling.
        var written = Set<String>()
        for key in [targetKey, targetBinding].compactMap({ $0 }) where !key.isEmpty {
          guard written.insert(key).inserted else { continue }
          writeGatedTypedState(
            key: key, value: response.body, asJson: !responseAsText, source: .serverAction,
            stateStore: stateStore, trust: trust)
        }
      } else {
        do {
          _ = try stateStore.applyServerActionResponse(
            contentType: response.contentType,
            body: response.data,
            targetKey: targetKey,
            targetBinding: targetBinding,
            isTrusted: trust.isTrusted
          )
        } catch {
          // The core refuses a body that is not UTF-8 JSON, including any protobuf or gRPC body (those
          // come only from endpoints configured as gRPC). Like Android, that fails the action.
          logger.error(
            "[ServerAction] Failed to apply server action response: \(String(describing: error), privacy: .public)"
          )
          let error = ServerActionError(
            kind: .undecodableBody, message: undecodableBodyMessage)
          runFailure(error)
          return .failure(error)
        }
      }
      if let rId = rollbackId, !rId.isEmpty {
        _ = stateStore.commitEntityMutation(rollbackId: rId)
      }
      dispatchHandler(onSuccess)
      return result
    }
  }
}

// MARK: - Resource fetches

/// Fetches `urlStr` for `resourceId` with a GET and drives `resource.<id>.{data,status,error}` to
/// a terminal state. Only a 2xx body is cached and written to `data`; a failure leaves the
/// previous `data` untouched, records the message under `resource.<id>.error` and sets
/// `status = "error"`, so the next `FETCH_RESOURCE` retries instead of hitting a cache entry
/// poisoned with an empty or stale body. Mirrors Android `executeFetchResource`
/// (AetherHost.kt).
///
/// `resolvedURL` is `urlStr` resolved when the fetch was issued; the cache entry records it so a
/// later request on another server (an origin session's) never replays this body.
func fetchResource(
  resourceId: String,
  urlStr: String,
  stateStore: StateStore,
  trust: RouteTrust,
  resolvedURL: String? = nil
) async {
  let isMcpGuest = McpAppGuestRegistry.shared.isGuest(stateStore)
  let isIsolatedSession = isMcpGuest || trust.sessionOrigin != nil
  if isMcpGuest {
    let checkUrl =
      McpAppGuestRegistry.shared.resolveUrl(urlStr, for: stateStore)?.absoluteString ?? urlStr
    if !stateStore.mcpAppIsConnectAllowed(url: checkUrl) {
      await MainActor.run {
        stateStore.setResourceError(
          resourceId: resourceId, errorMessage: "Blocked by MCP App connectDomains")
      }
      return
    }
  } else if !trust.isTrusted && !isRpcAllowed(endpoint: urlStr, allowedRpc: trust.allowedRpc) {
    await MainActor.run {
      stateStore.setResourceError(resourceId: resourceId, errorMessage: "Blocked by allowedRpc")
    }
    return
  }
  let result = await performServerRequest(
    urlStr: urlStr, kind: .resourceFetch, params: [:], trust: trust, stateStore: stateStore)
  await MainActor.run {
    stateStore.beginBatch()
    defer { stateStore.commitBatch() }
    switch result {
    case .success(let response):
      do {
        let cacheable = try stateStore.applyResourceResponse(
          resourceId: resourceId,
          contentType: response.contentType,
          body: response.data,
          isTrusted: trust.isTrusted
        )
        // The core never marks a paginated (append) resource cacheable, whose replay would
        // duplicate a page, nor a protobuf response with no `resourceId` value. The raw response
        // is cached and a hit replays it through the same decoder.
        if cacheable && !isIsolatedSession {
          ResourceCacheManager.shared.set(
            resourceId: resourceId, url: urlStr, resolvedURL: resolvedURL,
            contentType: response.contentType, body: response.data)
        }
      } catch {
        stateStore.setResourceError(resourceId: resourceId, errorMessage: undecodableBodyMessage)
      }
    case .failure(let error):
      stateStore.setResourceError(resourceId: resourceId, errorMessage: error.message)
    }
  }
}

/// Fetches each declarative screen resource in `resourceIds` whose effective URL resolves to a
/// non-empty string, enforcing untrusted RPC allowlists just like `COMMAND_TYPE_FETCH_RESOURCE`.
func fetchDeclarativeResources(
  resourceIds: [String],
  stateStore: StateStore,
  trust: RouteTrust,
  forceRefetch: Bool = false
) {
  guard !resourceIds.isEmpty else { return }
  let isMcpGuest = McpAppGuestRegistry.shared.isGuest(stateStore)
  let isIsolatedSession = isMcpGuest || trust.sessionOrigin != nil
  for resId in resourceIds {
    guard let urlStr = stateStore.resolveRegisteredResourceUrl(resourceId: resId), !urlStr.isEmpty
    else { continue }
    if isMcpGuest {
      let checkUrl =
        McpAppGuestRegistry.shared.resolveUrl(urlStr, for: stateStore)?.absoluteString ?? urlStr
      if !stateStore.mcpAppIsConnectAllowed(url: checkUrl) {
        RuntimeEnv.shared.logger.warning(
          "[Aether Security] MCP App guest blocked from fetching declarative resource outside connectDomains: \(urlStr, privacy: .private)"
        )
        continue
      }
    } else if !trust.isTrusted && !isRpcAllowed(endpoint: urlStr, allowedRpc: trust.allowedRpc) {
      RuntimeEnv.shared.logger.warning(
        "[Aether Security] Untrusted route blocked from fetching unallowed declarative resource URL: \(urlStr, privacy: .private)"
      )
      continue
    }
    let prefix = "resource.\(resId)."
    // The same request already in flight (mount plus a layout apply in one turn) lands for both.
    if !forceRefetch && stateStore.getState(key: prefix + "status") == "loading"
      && stateStore.getState(key: prefix + "url") == urlStr
    {
      continue
    }
    // An entity set the global arena already holds (hydrated or edited on another screen) paints
    // from the arena, as on web (`rpc.ts`) and Android: replaying the cached response body would
    // revert edits made since it was fetched. Within `staleTimeMs` of that fetch nothing more is
    // done; after it, the server is asked again, never the cache.
    var force = forceRefetch
    if !isMcpGuest && !forceRefetch && stateStore.hydrateEntitySetFromArena(resourceId: resId) {
      let staleTimeMs = stateStore.resourceStaleTimeMs(resourceId: resId)
      if !isIsolatedSession, let cached = ResourceCacheManager.shared.get(resourceId: resId),
        cached.answers(url: urlStr), staleTimeMs > 0,
        (Date().timeIntervalSince1970 - cached.timestamp) * 1000 < Double(staleTimeMs)
      {
        continue
      }
      force = true
    }
    stateStore.beginBatch()
    stateStore.setState(key: prefix + "url", value: urlStr)
    stateStore.setState(key: prefix + "forceRefetch", value: String(force))
    let resolvedURL = cacheResolvedURL(urlStr)
    if !isIsolatedSession, !force, let cached = ResourceCacheManager.shared.get(resourceId: resId),
      cached.answers(url: urlStr)
    {
      if (try? stateStore.applyResourceResponse(
        resourceId: resId, contentType: cached.contentType, body: cached.body,
        isTrusted: trust.isTrusted)) != nil
      {
        stateStore.commitBatch()
        continue
      }
      ResourceCacheManager.shared.evict(resourceId: resId)
    }
    stateStore.setResourceLoading(resourceId: resId, isLoading: true)
    stateStore.commitBatch()
    Task {
      await fetchResource(
        resourceId: resId, urlStr: urlStr, stateStore: stateStore, trust: trust,
        resolvedURL: resolvedURL)
    }
  }
}
