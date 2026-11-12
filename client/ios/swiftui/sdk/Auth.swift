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

// The credential provider: which requests carry the user's credentials, and a 401 refresh.

import CryptoKit
import Foundation
import aether_client_core_shared

/// Non-secret metadata for an account exposed under `sys.auth.account` and `sys.auth.accounts`.
public struct AuthAccountInfo: Equatable, Sendable {
  public let id: String
  public let displayName: String
  public let email: String?
  public let avatarUrl: String?

  public init(
    id: String,
    displayName: String,
    email: String? = nil,
    avatarUrl: String? = nil
  ) {
    self.id = id
    self.displayName = displayName
    self.email = email
    self.avatarUrl = avatarUrl
  }

  internal func toJsonObject() -> [String: Any] {
    var obj: [String: Any] = [
      "id": id,
      "displayName": displayName,
    ]
    obj["email"] = email ?? NSNull()
    obj["avatarUrl"] = avatarUrl ?? NSNull()
    return obj
  }
}

/// Snapshot of non-secret auth state (`sys.auth.{status, account, accounts}`).
public struct AuthSnapshot: Equatable, Sendable {
  public let status: String
  public let account: AuthAccountInfo?
  public let accounts: [AuthAccountInfo]

  public init(
    status: String,
    account: AuthAccountInfo? = nil,
    accounts: [AuthAccountInfo] = []
  ) {
    self.status = status
    self.account = account
    self.accounts = accounts
  }

  public func toJson() -> String {
    var obj: [String: Any] = [
      "status": status,
      "accounts": accounts.map { $0.toJsonObject() },
    ]
    obj["account"] = account?.toJsonObject() ?? NSNull()
    guard let data = try? JSONSerialization.data(withJSONObject: obj, options: []),
      let str = String(data: data, encoding: .utf8)
    else {
      return "{\"status\":\"unknown\",\"account\":null,\"accounts\":[]}"
    }
    return str
  }
}

/// Outcome of an interactive or programmatic auth operation (`signIn`, `signOut`, `switchAccount`).
public enum AuthResult: Equatable, Sendable {
  case success(AuthAccountInfo? = nil)
  case cancelled
  case failed(String = "failed")
  case unavailable
}

/// The kind of credentials a request carries (`EndpointAuth` in `layout.proto`, `auth` in
/// `aether_app_config.json`).
public enum CredentialKind: Int32, Sendable {
  /// The platform cookie jar, or a `Cookie` header the provider returns.
  case cookie = 1
  /// `Authorization: Bearer <token>` (`Credential.bearer`).
  case bearer = 2
  /// A header map the provider defines.
  case session = 3
}

/// What a `CredentialProvider` is asked for: credentials of `kind` for a request to `origin`.
public struct CredentialRequest: Hashable, Sendable {
  public let origin: String
  public let kind: CredentialKind

  public init(origin: String, kind: CredentialKind) {
    self.origin = origin
    self.kind = kind
  }
}

/// Request headers that authenticate the user, valid until `expiresAt` (nil: until the server
/// rejects them). Never logged: `description` names the headers, not their values.
public final class Credential: CustomStringConvertible, @unchecked Sendable {
  public let headers: [String: String]
  public let expiresAt: Date?

  public init(headers: [String: String], expiresAt: Date? = nil) {
    self.headers = headers
    self.expiresAt = expiresAt
  }

  /// `Authorization: Bearer <token>`.
  public static func bearer(_ token: String, expiresAt: Date? = nil) -> Credential {
    Credential(headers: ["Authorization": "Bearer \(token)"], expiresAt: expiresAt)
  }

  public var description: String {
    "Credential(\(headers.keys.sorted()), expiresAt: \(String(describing: expiresAt)))"
  }
}

/// The app's source of user credentials (STATE_SEMANTICS.md §22). Aether asks it only for requests
/// the attachment rule allows -- Aether requests from trusted routes to the app's own origin or an
/// `auth_origins` entry -- and never hands its tokens to state, scripts, logs or `$event`.
public protocol CredentialProvider: AnyObject, Sendable {
  /// The credentials for `request`, or nil to send it without any.
  func credential(for request: CredentialRequest) async -> Credential?

  /// Called once after the server answered 401 to a request that carried `rejected`: fresh
  /// credentials for a single retry, or nil to give up (the request then fails with its 401).
  func refresh(_ request: CredentialRequest, rejected: Credential) async -> Credential?

  /// Starts an interactive sign-in flow (`COMMAND_TYPE_AUTH` with `AUTH_OP_SIGN_IN`).
  func signIn(hint: String?) async -> AuthResult

  /// Signs out the active account (`COMMAND_TYPE_AUTH` with `AUTH_OP_SIGN_OUT`).
  func signOut() async -> AuthResult

  /// Switches the active account (`COMMAND_TYPE_AUTH` with `AUTH_OP_SWITCH_ACCOUNT`).
  func switchAccount(accountId: String?) async -> AuthResult

  /// Known non-secret account profiles on this device.
  func accounts() -> [AuthAccountInfo]

  /// Currently active signed-in account profile, or `nil` when signed out.
  func currentAccount() -> AuthAccountInfo?

  /// Registers a listener invoked whenever the auth state snapshot changes. Returns an unsubscribe
  /// closure.
  func observe(_ listener: @escaping @Sendable (AuthSnapshot) -> Void) -> (@Sendable () -> Void)
}

extension CredentialProvider {
  public func refresh(_ request: CredentialRequest, rejected: Credential) async -> Credential? {
    nil
  }

  public func signIn(hint: String?) async -> AuthResult {
    .unavailable
  }

  public func signOut() async -> AuthResult {
    .unavailable
  }

  public func switchAccount(accountId: String?) async -> AuthResult {
    .unavailable
  }

  public func accounts() -> [AuthAccountInfo] {
    if let current = currentAccount() { return [current] }
    return []
  }

  public func currentAccount() -> AuthAccountInfo? {
    nil
  }

  public func observe(_ listener: @escaping @Sendable (AuthSnapshot) -> Void) -> (
    @Sendable () -> Void
  ) {
    {}
  }
}

/// Built-in cookie credential provider backed by `HTTPCookieStorage.shared`, scoped to allowed
/// origins (`STATE_SEMANTICS.md` §22 Rule 2).
public final class CookieCredentialProvider: CredentialProvider, @unchecked Sendable {
  private let lock = NSLock()
  private var activeAccount: AuthAccountInfo?
  private var listeners: [UUID: @Sendable (AuthSnapshot) -> Void] = [:]

  public init(initialAccount: AuthAccountInfo? = nil) {
    self.activeAccount = initialAccount
  }

  public func setActiveAccount(_ account: AuthAccountInfo?) {
    let cbs: [@Sendable (AuthSnapshot) -> Void] = {
      lock.lock()
      defer { lock.unlock() }
      activeAccount = account
      return Array(listeners.values)
    }()
    let snap = snapshot()
    for cb in cbs { cb(snap) }
  }

  public func credential(for request: CredentialRequest) async -> Credential? {
    guard request.kind == .cookie, let url = URL(string: request.origin) else { return nil }
    guard let cookies = HTTPCookieStorage.shared.cookies(for: url), !cookies.isEmpty else {
      return nil
    }
    let headers = HTTPCookie.requestHeaderFields(with: cookies)
    guard !headers.isEmpty else { return nil }
    return Credential(headers: headers)
  }

  public func signOut() async -> AuthResult {
    setActiveAccount(nil)
    return .success(nil)
  }

  public func currentAccount() -> AuthAccountInfo? {
    lock.lock()
    defer { lock.unlock() }
    return activeAccount
  }

  public func observe(_ listener: @escaping @Sendable (AuthSnapshot) -> Void) -> (
    @Sendable () -> Void
  ) {
    let id = UUID()
    let snap: AuthSnapshot = {
      lock.lock()
      defer { lock.unlock() }
      listeners[id] = listener
      let acct = activeAccount
      return AuthSnapshot(
        status: acct != nil ? "signed_in" : "signed_out",
        account: acct,
        accounts: acct.map { [$0] } ?? []
      )
    }()
    listener(snap)
    return { [weak self] in
      guard let self else { return }
      self.lock.lock()
      self.listeners.removeValue(forKey: id)
      self.lock.unlock()
    }
  }

  private func snapshot() -> AuthSnapshot {
    lock.lock()
    let acct = activeAccount
    lock.unlock()
    return AuthSnapshot(
      status: acct != nil ? "signed_in" : "signed_out",
      account: acct,
      accounts: acct.map { [$0] } ?? []
    )
  }
}

/// Built-in OIDC + PKCE (`S256`) credential provider (`STATE_SEMANTICS.md` §22).
public final class OidcCredentialProvider: CredentialProvider, @unchecked Sendable {
  public let issuer: String
  public let clientId: String
  public let scopes: [String]
  public let redirectUri: String
  private let tokenSupplier: @Sendable () -> (token: String, expiresAt: Date?)?
  private let tokenRefresher: (@Sendable (Credential) async -> (token: String, expiresAt: Date?)?)?
  private let signInLauncher: (@Sendable (String?) async -> AuthResult)?
  private let lock = NSLock()
  private var activeAccount: AuthAccountInfo?
  private var knownAccounts: [AuthAccountInfo]
  private var listeners: [UUID: @Sendable (AuthSnapshot) -> Void] = [:]

  public init(
    issuer: String,
    clientId: String,
    scopes: [String] = ["openid", "profile", "email"],
    redirectUri: String = "",
    initialAccount: AuthAccountInfo? = nil,
    initialAccounts: [AuthAccountInfo] = [],
    tokenSupplier: @escaping @Sendable () -> (token: String, expiresAt: Date?)? = { nil },
    tokenRefresher: (@Sendable (Credential) async -> (token: String, expiresAt: Date?)?)? = nil,
    signInLauncher: (@Sendable (String?) async -> AuthResult)? = nil
  ) {
    self.issuer = issuer
    self.clientId = clientId
    self.scopes = scopes
    self.redirectUri = redirectUri
    self.activeAccount = initialAccount
    self.knownAccounts =
      !initialAccounts.isEmpty ? initialAccounts : (initialAccount.map { [$0] } ?? [])
    self.tokenSupplier = tokenSupplier
    self.tokenRefresher = tokenRefresher
    self.signInLauncher = signInLauncher
  }

  public func credential(for request: CredentialRequest) async -> Credential? {
    guard request.kind == .bearer, let pair = tokenSupplier(), !pair.token.isEmpty else {
      return nil
    }
    return Credential.bearer(pair.token, expiresAt: pair.expiresAt)
  }

  public func refresh(_ request: CredentialRequest, rejected: Credential) async -> Credential? {
    guard request.kind == .bearer, let refresher = tokenRefresher,
      let pair = await refresher(rejected), !pair.token.isEmpty
    else { return nil }
    return Credential.bearer(pair.token, expiresAt: pair.expiresAt)
  }

  public func signIn(hint: String?) async -> AuthResult {
    guard let launcher = signInLauncher else { return .unavailable }
    let res = await launcher(hint)
    if case .success(let acct) = res, let acct {
      updateAccount(acct)
    }
    return res
  }

  public func signOut() async -> AuthResult {
    updateAccount(nil)
    return .success(nil)
  }

  public func switchAccount(accountId: String?) async -> AuthResult {
    guard let id = accountId, !id.isEmpty else {
      return await signIn(hint: nil)
    }
    let found: AuthAccountInfo? = {
      lock.lock()
      defer { lock.unlock() }
      return knownAccounts.first { $0.id == id }
    }()
    if let found {
      updateAccount(found)
      return .success(found)
    }
    return await signIn(hint: id)
  }

  public func currentAccount() -> AuthAccountInfo? {
    lock.lock()
    defer { lock.unlock() }
    return activeAccount
  }

  public func accounts() -> [AuthAccountInfo] {
    lock.lock()
    defer { lock.unlock() }
    return knownAccounts
  }

  public func updateAccount(_ account: AuthAccountInfo?) {
    let (snap, cbs): (AuthSnapshot, [@Sendable (AuthSnapshot) -> Void]) = {
      lock.lock()
      defer { lock.unlock() }
      activeAccount = account
      if let account, !knownAccounts.contains(where: { $0.id == account.id }) {
        knownAccounts.append(account)
      }
      let snap = AuthSnapshot(
        status: account != nil ? "signed_in" : "signed_out",
        account: account,
        accounts: knownAccounts
      )
      return (snap, Array(listeners.values))
    }()
    for cb in cbs { cb(snap) }
  }

  public func observe(_ listener: @escaping @Sendable (AuthSnapshot) -> Void) -> (
    @Sendable () -> Void
  ) {
    let id = UUID()
    let snap: AuthSnapshot = {
      lock.lock()
      defer { lock.unlock() }
      listeners[id] = listener
      return AuthSnapshot(
        status: activeAccount != nil ? "signed_in" : "signed_out",
        account: activeAccount,
        accounts: knownAccounts
      )
    }()
    listener(snap)
    return { [weak self] in
      guard let self else { return }
      self.lock.lock()
      self.listeners.removeValue(forKey: id)
      self.lock.unlock()
    }
  }

  /// Builds the OIDC authorization URL with PKCE (`S256`) parameters.
  public func buildAuthorizationUrl(
    codeVerifier: String, state: String, loginHint: String? = nil
  ) -> String {
    let challenge = Self.pkceCodeChallengeS256(codeVerifier)
    let base = issuer.trimmingCharacters(in: CharacterSet(charactersIn: "/")) + "/authorize"
    let scopeStr = scopes.isEmpty ? "openid profile email" : scopes.joined(separator: " ")
    func enc(_ s: String) -> String {
      var allowed = CharacterSet.alphanumerics
      allowed.insert(charactersIn: "-._~")
      return s.addingPercentEncoding(withAllowedCharacters: allowed) ?? s
    }
    var url =
      "\(base)?response_type=code&client_id=\(enc(clientId))&redirect_uri=\(enc(redirectUri))&scope=\(enc(scopeStr))&code_challenge=\(enc(challenge))&code_challenge_method=S256&state=\(enc(state))"
    if let hint = loginHint, !hint.isEmpty {
      url += "&login_hint=\(enc(hint))"
    }
    return url
  }

  /// RFC 7636 §4.2 `S256` code challenge (`BASE64URL-ENCODE(SHA256(ASCII(code_verifier)))`).
  public static func pkceCodeChallengeS256(_ codeVerifier: String) -> String {
    let digest = SHA256.hash(data: Data(codeVerifier.utf8))
    return Data(digest).base64EncodedString()
      .replacingOccurrences(of: "+", with: "-")
      .replacingOccurrences(of: "/", with: "_")
      .replacingOccurrences(of: "=", with: "")
  }
}

/// Attaches the user's credentials to Aether's own requests (STATE_SEMANTICS.md §22).
///
/// The host sets `policy` from the bundle it ships (`aetheruxClientAuthPolicy(bundleBytes:)`) and
/// registers a `provider`. Aether's request sites send through `data(for:kind:...)`, which asks the
/// core whether the request may carry credentials (`aetheruxClientAuthAttachment`), adds the
/// provider's headers when it may, and on a 401 asks the provider to refresh once and retries once.
/// Script `http.fetch`, images and media never come through here, so they never carry credentials.
/// Hosts that fetch routes themselves send those requests through it too.
public final class Auth: @unchecked Sendable {
  public static let shared = Auth()

  private let lock = NSLock()
  private var _policy = ClientAuthPolicy(enabled: false, mode: .none, origins: [])
  private var _provider: CredentialProvider?
  private var _errorRoutes: [String: String] = [:]
  private weak var _boundStateStore: StateStore?
  private weak var _boundLayoutCache: LayoutCache?
  private var _onAccountChanged: (@Sendable () -> Void)?
  private var _observerUnsubscribe: (@Sendable () -> Void)?
  private var cached: [CredentialRequest: Credential] = [:]

  private func locked<T>(_ body: () -> T) -> T {
    lock.lock()
    defer { lock.unlock() }
    return body()
  }

  /// The app's credential policy, from the bundle it ships. Closed until the host sets it.
  public var policy: ClientAuthPolicy {
    get { locked { _policy } }
    set { locked { _policy = newValue } }
  }

  /// Optional route map (`["401": "/signin", "default": "/error"]`) from `aether_app_config.json`.
  /// The app's sign-in screen (`auth.login_route`; by convention `/login`, from `src/login.tsx`).
  public static let defaultLoginRoute = "/login"
  private var _loginRoute: String = Auth.defaultLoginRoute
  public var loginRoute: String {
    get { locked { _loginRoute } }
    set { locked { _loginRoute = newValue } }
  }

  /// The routes a 401 route request tries, in order (`STATE_SEMANTICS.md` §22 rule 3):
  /// `errors.401`, the login route, `errors.default`, then `/error`.
  public var unauthenticatedRouteCandidates: [String] {
    let routes = errorRoutes
    var out: [String] = []
    for candidate in [routes["401"], loginRoute, routes["default"], "/error"] {
      if let c = candidate, !c.isEmpty, !out.contains(c) { out.append(c) }
    }
    return out
  }

  public var errorRoutes: [String: String] {
    get { locked { _errorRoutes } }
    set { locked { _errorRoutes = newValue } }
  }

  /// The app's credential source; without one, requests go out without credentials.
  public var provider: CredentialProvider? {
    get { locked { _provider } }
    set {
      let oldUnsub = locked { () -> (@Sendable () -> Void)? in
        let prev = _observerUnsubscribe
        _observerUnsubscribe = nil
        _provider = newValue
        cached.removeAll()
        return prev
      }
      oldUnsub?()
      if let newValue {
        let unsub = newValue.observe { [weak self] snapshot in
          _ = self?.syncToStateStore(snapshot)
        }
        locked { _observerUnsubscribe = unsub }
      }
    }
  }

  /// Whether a credential provider is currently registered.
  public var hasProvider: Bool {
    locked { _provider != nil }
  }

  /// Binds `stateStore` and `layoutCache` so credential-provider state transitions and 401
  /// post-refresh sign-outs update `sys.auth.*` and reset user-scoped caches on account changes.
  public func bindStateStore(
    _ stateStore: StateStore?,
    layoutCache: LayoutCache? = nil,
    onAccountChanged: (@Sendable () -> Void)? = nil
  ) {
    let p = locked { () -> CredentialProvider? in
      _boundStateStore = stateStore
      _boundLayoutCache = layoutCache
      _onAccountChanged = onAccountChanged
      return _provider
    }
    guard let p else { return }
    let current = p.currentAccount()
    let accounts = p.accounts()
    _ = syncToStateStore(
      AuthSnapshot(
        status: current != nil ? "signed_in" : "signed_out",
        account: current,
        accounts: accounts
      ),
      stateStore: stateStore,
      layoutCache: layoutCache
    )
  }

  /// Applies `snapshot` to `stateStore` (`STATE_SEMANTICS.md` §22 Rule 4). Returns `true` when the
  /// signed-in `account.id` changed and user-scoped caches were reset.
  @discardableResult
  public func syncToStateStore(
    _ snapshot: AuthSnapshot,
    stateStore: StateStore? = nil,
    layoutCache: LayoutCache? = nil
  ) -> Bool {
    let (store, cache, onChanged) = locked {
      (
        stateStore ?? _boundStateStore, layoutCache ?? _boundLayoutCache,
        _onAccountChanged
      )
    }
    guard let store else { return false }
    Notifications.shared.onBeforeAuthSnapshot(snapshot, store: store)
    clearCachedCredentials()
    let changed = store.applyAuthSnapshotJson(
      snapshotJson: snapshot.toJson(), layoutCache: cache)
    // A queued request is never sent under another account (STATE_SEMANTICS.md §6a).
    OfflineQueue.shared.onAuthSnapshot(
      status: snapshot.status, accountId: snapshot.account?.id)
    if changed {
      ResourceCacheManager.shared.clear()
      onChanged?()
    }
    Notifications.shared.onAfterAuthSnapshot(snapshot, store: store, changed: changed)
    return changed
  }

  internal func markBoundStoreSignedOut() {
    let store = locked { _boundStateStore }
    store?.markAuthSignedOut()
    Notifications.shared.onForcedSignOut(store: store)
  }

  /// Synchronously returns any unexpired cached credential for `url` under `requestKind`, or `nil`.
  internal func cachedCredential(
    for requestKind: ClientAuthRequestKind, url: URL, trust: RouteTrust
  ) -> Credential? {
    guard let kind = kind(for: requestKind, url: url, trust: trust) else { return nil }
    let request = CredentialRequest(origin: Self.origin(of: url), kind: kind)
    guard let hit = locked({ cached[request] }),
      hit.expiresAt.map({ $0 > Date() }) ?? true
    else { return nil }
    return hit
  }

  /// Forgets every cached credential, e.g. after the signed-in account changes.
  public func clearCachedCredentials() {
    locked { cached.removeAll() }
  }

  /// The credentials a request to `url` carries, or nil: the core's attachment rule over `policy`.
  /// `endpointAuth` is the `ServerActionParams.auth` number (server actions only). A route in a
  /// foreign origin's session (`trust.sessionOrigin`) never carries the host's credentials.
  public func kind(
    for requestKind: ClientAuthRequestKind, url: URL, trust: RouteTrust, endpointAuth: Int32 = 0
  ) -> CredentialKind? {
    let (policy, provider) = locked { (_policy, _provider) }
    guard policy.enabled, provider != nil, trust.sessionOrigin == nil else { return nil }
    let attached = aetheruxClientAuthAttachment(
      policy: policy, kind: requestKind, url: url.absoluteString,
      appOrigin: RuntimeEnv.shared.baseURL.absoluteString, endpointAuth: endpointAuth,
      trusted: trust.isTrusted)
    switch attached {
    case .cookie: return .cookie
    case .bearer: return .bearer
    case .session: return .session
    default: return nil
    }
  }

  /// The credentials a request was sent with, for a later `refresh(_:)`.
  struct Attached {
    let request: CredentialRequest
    let credential: Credential
  }

  /// The credentials `kind(for:...)` allows for `url`, from the provider (cached until they
  /// expire), or nil.
  func attach(
    _ requestKind: ClientAuthRequestKind, url: URL, trust: RouteTrust, endpointAuth: Int32 = 0
  ) async -> Attached? {
    guard let kind = kind(for: requestKind, url: url, trust: trust, endpointAuth: endpointAuth)
    else { return nil }
    let request = CredentialRequest(origin: Self.origin(of: url), kind: kind)
    if let hit = locked({ cached[request] }),
      hit.expiresAt.map({ $0 > Date() }) ?? true
    {
      return Attached(request: request, credential: hit)
    }
    guard let provider = self.provider, let fresh = await provider.credential(for: request) else {
      locked { _ = cached.removeValue(forKey: request) }
      return nil
    }
    locked { cached[request] = fresh }
    return Attached(request: request, credential: fresh)
  }

  /// Fresh credentials after `attached` was rejected (401 / `UNAUTHENTICATED`), or nil. A
  /// credential another request already refreshed is reused rather than refreshed again.
  func refresh(_ attached: Attached) async -> Credential? {
    if let current = locked({ cached[attached.request] }),
      current !== attached.credential
    {
      return current
    }
    let fresh = await provider?.refresh(attached.request, rejected: attached.credential)
    locked {
      if let fresh { cached[attached.request] = fresh } else { cached[attached.request] = nil }
    }
    return fresh
  }

  /// Sends `request` through `send` with the credentials the attachment rule allows, and on a 401
  /// to a request that carried them, refreshes once and sends once more.
  public func data(
    for request: URLRequest,
    kind requestKind: ClientAuthRequestKind,
    trust: RouteTrust,
    endpointAuth: Int32 = 0,
    send: (URLRequest) async throws -> (Data, URLResponse)
  ) async throws -> (Data, URLResponse) {
    guard let url = request.url,
      let attached = await attach(requestKind, url: url, trust: trust, endpointAuth: endpointAuth)
    else {
      return try await send(request)
    }
    let first = try await send(Self.authorized(request, attached.credential))
    guard (first.1 as? HTTPURLResponse)?.statusCode == 401 else { return first }
    guard let fresh = await refresh(attached) else {
      markBoundStoreSignedOut()
      return first
    }
    let retried = try await send(Self.authorized(request, fresh))
    if (retried.1 as? HTTPURLResponse)?.statusCode == 401 {
      markBoundStoreSignedOut()
    }
    return retried
  }

  /// Executes a `COMMAND_TYPE_AUTH` operation against `provider`, syncs the resulting snapshot to
  /// `stateStore`, and returns `nil` on success or a stable error code (`"cancelled"`,
  /// `"unavailable"`, `"failed"`) on failure (`STATE_SEMANTICS.md` §22 Rule 5).
  func executeAuthCommand(
    op: ClientAuthParams.Op,
    accountId: String,
    loginHint: String,
    stateStore: StateStore?,
    layoutCache: LayoutCache?
  ) async -> String? {
    guard let p = self.provider else { return "unavailable" }
    let result: AuthResult
    switch op {
    case .signIn:
      result = await p.signIn(hint: loginHint.isEmpty ? nil : loginHint)
    case .signOut:
      await Notifications.shared.captureOutgoingCredentialIfNeeded()
      result = await p.signOut()
    case .switchAccount:
      await Notifications.shared.captureOutgoingCredentialIfNeeded()
      result = await p.switchAccount(accountId: accountId.isEmpty ? nil : accountId)
    case .refresh:
      clearCachedCredentials()
      result = .success(p.currentAccount())
    }
    clearCachedCredentials()
    switch result {
    case .success(let acct):
      let current = acct ?? p.currentAccount()
      // A sign-in or switch that ends with no account (the user dismissed the
      // chooser) changes nothing and reports `cancelled`, on every platform.
      if current == nil, op == .signIn || op == .switchAccount {
        return "cancelled"
      }
      let accounts = p.accounts()
      _ = syncToStateStore(
        AuthSnapshot(
          status: current != nil ? "signed_in" : "signed_out",
          account: current,
          accounts: accounts
        ),
        stateStore: stateStore,
        layoutCache: layoutCache
      )
      return nil
    case .cancelled:
      return "cancelled"
    case .unavailable:
      return "unavailable"
    case .failed:
      return "failed"
    }
  }

  static func authorized(_ request: URLRequest, _ credential: Credential) -> URLRequest {
    var copy = request
    for (name, value) in credential.headers { copy.setValue(value, forHTTPHeaderField: name) }
    return copy
  }

  /// `scheme://host[:port]` of `url`, lowercase.
  static func origin(of url: URL) -> String {
    let scheme = (url.scheme ?? "").lowercased()
    let host = (url.host ?? "").lowercased()
    return url.port.map { "\(scheme)://\(host):\($0)" } ?? "\(scheme)://\(host)"
  }
}
