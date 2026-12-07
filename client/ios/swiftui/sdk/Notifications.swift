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
import os
import UserNotifications
import aether_client_core_shared

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

/// Android notification channel metadata carried in `NotificationsPolicy` for cross-platform
/// bundle inspection parity.
public struct NotificationsChannelConfig: Equatable, Sendable {
  public let id: String
  public let name: String
  public let importance: String
  public let description: String

  public init(
    id: String,
    name: String,
    importance: String = "default",
    description: String = ""
  ) {
    self.id = id
    self.name = name
    self.importance = importance
    self.description = description
  }
}

/// Push notifications policy (`AppPolicy.notifications` in `repository_bundle.proto`), read only
/// from the compiled bundle the app ships (`fromBundle(bundleBytes:)`) (`STATE_SEMANTICS.md` §25).
public struct NotificationsPolicy: Equatable, Sendable {
  public static let defaultRegisterEndpoint = "/_aether/api/v1/push/register"
  public static let defaultUnregisterEndpoint = "/_aether/api/v1/push/unregister"

  /// Push notifications disabled (default until configured from the shipped bundle).
  public static let closed = NotificationsPolicy(enabled: false)

  public let enabled: Bool
  public let registerEndpoint: String
  public let unregisterEndpoint: String
  public let foreground: String
  public let androidTransport: String
  public let webVapidPublicKey: String
  public let channels: [NotificationsChannelConfig]
  public let appRoutes: [String]

  public init(
    enabled: Bool,
    registerEndpoint: String = NotificationsPolicy.defaultRegisterEndpoint,
    unregisterEndpoint: String = NotificationsPolicy.defaultUnregisterEndpoint,
    foreground: String = "banner",
    androidTransport: String = "fcm",
    webVapidPublicKey: String = "",
    channels: [NotificationsChannelConfig] = [],
    appRoutes: [String] = []
  ) {
    self.enabled = enabled
    self.registerEndpoint = registerEndpoint
    self.unregisterEndpoint = unregisterEndpoint
    self.foreground = foreground
    self.androidTransport = androidTransport
    self.webVapidPublicKey = webVapidPublicKey
    self.channels = channels
    self.appRoutes = appRoutes
  }

  /// Decodes the `NotificationsPolicy` stamped into `bundleBytes`, or `.closed` without one.
  public static func fromBundle(bundleBytes: Data) -> NotificationsPolicy {
    let raw = aetheruxClientNotificationsPolicy(bundleBytes: bundleBytes)
    guard raw.enabled else { return .closed }
    let reg =
      raw.registerEndpoint.isEmpty
      ? defaultRegisterEndpoint : raw.registerEndpoint
    let unreg =
      raw.unregisterEndpoint.isEmpty
      ? defaultUnregisterEndpoint : raw.unregisterEndpoint
    let fg = raw.foreground.isEmpty ? "banner" : raw.foreground
    let transport = raw.androidTransport.isEmpty ? "fcm" : raw.androidTransport
    let channels = raw.androidChannels.compactMap { ch -> NotificationsChannelConfig? in
      guard !ch.id.isEmpty, !ch.name.isEmpty else { return nil }
      return NotificationsChannelConfig(
        id: ch.id,
        name: ch.name,
        importance: ch.importance.isEmpty ? "default" : ch.importance,
        description: ch.description
      )
    }
    let routes = raw.appRoutes.filter { !$0.isEmpty }
    return NotificationsPolicy(
      enabled: true,
      registerEndpoint: reg,
      unregisterEndpoint: unreg,
      foreground: fg,
      androidTransport: transport,
      webVapidPublicKey: raw.webVapidPublicKey,
      channels: channels,
      appRoutes: routes
    )
  }
}

/// Seam wrapping `UNUserNotificationCenter` authorization queries and prompts so unit tests run
/// deterministically without system dialogs.
public protocol NotificationCenterAdapter: AnyObject, Sendable {
  /// Returns the canonical permission string: `"default"`, `"granted"`, `"provisional"`, or
  /// `"denied"`.
  func authorizationStatus() async -> String

  /// Requests user authorization (`[.alert, .badge, .sound]`).
  func requestAuthorization() async throws -> Bool
}

/// Default `NotificationCenterAdapter` backed by `UNUserNotificationCenter.current()`.
public final class SystemNotificationCenterAdapter: NotificationCenterAdapter, @unchecked Sendable {
  public init() {}

  internal static var hasSystemNotificationCenter: Bool {
    Bundle.main.bundleIdentifier != nil && Bundle.main.bundlePath.hasSuffix(".app")
  }

  public func authorizationStatus() async -> String {
    guard Self.hasSystemNotificationCenter else { return "default" }
    let settings = await UNUserNotificationCenter.current().notificationSettings()
    return Self.mapStatus(settings.authorizationStatus)
  }

  public func requestAuthorization() async throws -> Bool {
    guard Self.hasSystemNotificationCenter else { return false }
    return try await UNUserNotificationCenter.current().requestAuthorization(
      options: [.alert, .badge, .sound])
  }

  public static func mapStatus(_ status: UNAuthorizationStatus) -> String {
    switch status {
    case .authorized, .ephemeral:
      return "granted"
    case .provisional:
      return "provisional"
    case .denied:
      return "denied"
    case .notDetermined:
      return "default"
    @unknown default:
      return "default"
    }
  }
}

/// iOS push notifications runtime (`STATE_SEMANTICS.md` §25):
/// - Authorization check & request via `UNUserNotificationCenter` (`NotificationCenterAdapter`)
/// - Authenticated `POST <register_endpoint>` / `<unregister_endpoint>` via `Auth`
/// - Automatic push token rotation re-registration via `PushTransport.observeTokenRefresh`
/// - Account-switch unregistration (under outgoing account's credentials) and re-registration
/// - Foreground `"action"` dispatch (`onNotification` `$event = {id, route, params, title, body}`)
///   and `UNNotificationPresentationOptions` selection
/// - Cold-start initial route resolution and warm notification tap routing with duplicate suppression
public final class Notifications: @unchecked Sendable {
  public static let shared = Notifications()

  /// Default command-dispatcher bridge wired into `NotificationsCommandBridge.handler`.
  public static let bridgeHandler = NotificationsCommandBridge.Handler(
    isAvailable: { Notifications.shared.policy.enabled },
    execute: { op, stateStore, layoutCache in
      await Notifications.shared.execute(
        op: op, stateStore: stateStore, layoutCache: layoutCache)
    }
  )

  internal final class ActiveRegistration: @unchecked Sendable {
    let pushToken: PushToken
    let accountId: String?
    let appVersion: String
    let locale: String
    let appBaseURL: URL
    private let credLock = NSLock()
    private var _unregisterCredential: Credential?
    private weak var _store: StateStore?

    var unregisterCredential: Credential? {
      get {
        credLock.lock()
        defer { credLock.unlock() }
        return _unregisterCredential
      }
      set {
        credLock.lock()
        defer { credLock.unlock() }
        _unregisterCredential = newValue
      }
    }

    var store: StateStore? {
      get {
        credLock.lock()
        defer { credLock.unlock() }
        return _store
      }
      set {
        credLock.lock()
        defer { credLock.unlock() }
        _store = newValue
      }
    }

    init(
      pushToken: PushToken,
      accountId: String?,
      appVersion: String,
      locale: String,
      appBaseURL: URL,
      unregisterCredential: Credential?,
      store: StateStore?
    ) {
      self.pushToken = pushToken
      self.accountId = accountId
      self.appVersion = appVersion
      self.locale = locale
      self.appBaseURL = appBaseURL
      self._unregisterCredential = unregisterCredential
      self._store = store
    }
  }

  private static let httpTimeoutSeconds: TimeInterval = 10

  private let lock = NSLock()
  private var _policy: NotificationsPolicy = .closed
  private var _notificationCenter: any NotificationCenterAdapter = SystemNotificationCenterAdapter()
  private var _sendRequest: @Sendable (URLRequest) async throws -> (Data, URLResponse) = { req in
    try await RuntimeEnv.shared.defaultURLSession.data(for: req)
  }

  private weak var _boundStateStore: StateStore?
  private weak var _boundLayoutCache: LayoutCache?
  private weak var _boundViewportState: AetherHostState?
  private weak var _boundNavigationListener: (any NavigationListener)?
  private var _configuredAppVersion: String = ""
  private var _lastKnownPermission: String = "default"
  private var _permissionGeneration: UInt64 = 0

  private var _activeRegistration: ActiveRegistration?
  private var _registrationDesired: Bool = false
  private var _transportUnsubscribe: (@Sendable () -> Void)?
  private var _observedTransportId: ObjectIdentifier?
  private var _pendingColdStartPayloadJson: String?

  private var _lastLifecycleTask: Task<Void, Never>?
  private var _lastLifecycleTaskId: UUID?

  private func locked<T>(_ body: () -> T) -> T {
    lock.lock()
    defer { lock.unlock() }
    return body()
  }

  private init() {
    PlatformAdapters.shared.onPushTransportChanged = { [weak self] transport in
      self?.rebindPushTransport(transport)
    }
    rebindPushTransport(PlatformAdapters.shared.pushTransport)
  }

  /// Bundled push policy; `.closed` until configured from the shipped bundle.
  public var policy: NotificationsPolicy {
    get { locked { _policy } }
    set { locked { _policy = newValue } }
  }

  /// Authorization adapter (`SystemNotificationCenterAdapter` in production).
  public var notificationCenter: any NotificationCenterAdapter {
    get { locked { _notificationCenter } }
    set { locked { _notificationCenter = newValue } }
  }

  /// Network transport seam for registration/unregistration `URLRequest`s.
  internal var sendRequest: @Sendable (URLRequest) async throws -> (Data, URLResponse) {
    get { locked { _sendRequest } }
    set { locked { _sendRequest = newValue } }
  }

  internal var activeRegistration: ActiveRegistration? {
    locked { _activeRegistration }
  }

  /// Configures push notifications for the host app from `policy`, binds the active `stateStore` /
  /// `viewportState` / `navigationListener`, and publishes the initial `sys.notifications.*`
  /// snapshot.
  public func configure(
    policy: NotificationsPolicy,
    stateStore: StateStore? = nil,
    layoutCache: LayoutCache? = nil,
    viewportState: AetherHostState? = nil,
    navigationListener: (any NavigationListener)? = nil,
    appVersion: String = ""
  ) {
    let (store, permGen): (StateStore?, UInt64) = locked {
      _policy = policy
      if let stateStore { _boundStateStore = stateStore }
      if let layoutCache { _boundLayoutCache = layoutCache }
      if let viewportState { _boundViewportState = viewportState }
      if let navigationListener { _boundNavigationListener = navigationListener }
      let trimmedVer = appVersion.trimmingCharacters(in: .whitespacesAndNewlines)
      if !trimmedVer.isEmpty { _configuredAppVersion = trimmedVer }
      _permissionGeneration &+= 1
      return (stateStore ?? _boundStateStore, _permissionGeneration)
    }

    rebindPushTransport(PlatformAdapters.shared.pushTransport)

    guard let store else { return }
    guard policy.enabled else {
      store.publishNotificationsStateValues(permission: "default", registered: false)
      return
    }
    let existing = locked { _activeRegistration }
    if let existing, existing.store == nil, existing.accountId == currentSignedInAccountId(store) {
      existing.store = store
    }
    let initialPerm = currentPermissionSync(store: store)
    let initialReg = locked { _activeRegistration?.store === store }
    store.publishNotificationsStateValues(permission: initialPerm, registered: initialReg)

    let center = self.notificationCenter
    Task { [weak self, weak store] in
      let livePerm = await center.authorizationStatus()
      guard let self, let store else { return }
      let isReg: Bool? = self.locked {
        guard self._permissionGeneration == permGen, self._policy.enabled else { return nil }
        self._lastKnownPermission = livePerm
        return self._activeRegistration?.store === store
      }
      guard var published = isReg else { return }
      // This runs concurrently with the caller, which typically binds Auth right after
      // `configure` returns; that can re-attach the registration to `store` and publish
      // `registered = true` between the read above and the publish below, and the stale `false`
      // would then win. Every change to the registration publishes after making it, so re-read
      // after publishing and publish again until the value written is the current one.
      while true {
        store.publishNotificationsStateValues(permission: livePerm, registered: published)
        let current = self.isRegistered(for: store)
        if current == published { break }
        published = current
      }
      wakeCanvasDrain()
    }
  }

  /// Updates the bound `AetherHostState` when the host swaps layouts across route navigations.
  public func updateViewportState(_ viewportState: AetherHostState?) {
    locked { _boundViewportState = viewportState }
  }

  /// Detaches `stateStore` when a host view hierarchy tears down while preserving active token
  /// registration metadata for same-account re-binds.
  public func unbind(stateStore: StateStore?) {
    guard let stateStore else { return }
    locked {
      if _boundStateStore === stateStore {
        _boundStateStore = nil
        _boundLayoutCache = nil
        _boundViewportState = nil
        _boundNavigationListener = nil
      }
      if let existing = _activeRegistration, existing.store === stateStore {
        existing.store = nil
      }
    }
  }

  /// Executes a `COMMAND_TYPE_NOTIFICATIONS` operation (`REQUEST_PERMISSION`, `REGISTER`,
  /// `UNREGISTER`) and returns `nil` on success or a stable error code on failure.
  public func execute(
    op: ClientNotificationsParams.Op,
    stateStore: StateStore,
    layoutCache: LayoutCache?
  ) async -> String? {
    let activePolicy = locked { () -> NotificationsPolicy in
      _boundStateStore = stateStore
      if let layoutCache { _boundLayoutCache = layoutCache }
      return _policy
    }
    guard activePolicy.enabled else { return "unavailable" }
    let center = self.notificationCenter

    switch op {
    case .requestPermission:
      let granted: Bool
      do {
        granted = try await center.requestAuthorization()
      } catch {
        RuntimeEnv.shared.logger.warning(
          "NOTIFICATIONS: authorization request failed: \(String(describing: type(of: error)), privacy: .public)"
        )
        let current = await refreshPermission(for: stateStore, center: center)
        stateStore.publishNotificationsStateValues(
          permission: current, registered: isRegistered(for: stateStore))
        return "failed"
      }
      let postStatus = await center.authorizationStatus()
      let resolved: String
      if postStatus == "provisional" || postStatus == "granted" || postStatus == "denied" {
        resolved = postStatus
      } else {
        resolved = granted ? "granted" : "denied"
      }
      locked {
        _permissionGeneration &+= 1
        _lastKnownPermission = resolved
      }
      stateStore.publishNotificationsStateValues(
        permission: resolved, registered: isRegistered(for: stateStore))
      return (resolved == "granted" || resolved == "provisional") ? nil : "denied"

    case .register:
      let perm = await refreshPermission(for: stateStore, center: center)
      stateStore.publishNotificationsStateValues(
        permission: perm, registered: isRegistered(for: stateStore))
      guard perm == "granted" || perm == "provisional" else {
        return "denied"
      }
      guard let transport = PlatformAdapters.shared.pushTransport else {
        return "unavailable"
      }
      guard let pushToken = await transport.fetchToken() else {
        return "unavailable"
      }
      let trimmedToken = pushToken.token.trimmingCharacters(in: .whitespacesAndNewlines)
      guard !trimmedToken.isEmpty else {
        return "unavailable"
      }
      let normalizedToken = PushToken(
        token: trimmedToken,
        platform: pushToken.platform.isEmpty ? PlatformShim.currentName : pushToken.platform,
        transport: pushToken.transport.isEmpty ? "apns" : pushToken.transport
      )
      let error = await performRegister(
        pushToken: normalizedToken,
        stateStore: stateStore,
        activePolicy: activePolicy
      )
      if error == nil {
        locked { _registrationDesired = true }
        stateStore.publishNotificationsStateValues(permission: perm, registered: true)
      }
      return error

    case .unregister:
      let existing = locked { () -> ActiveRegistration? in
        _registrationDesired = false
        return _activeRegistration?.store === stateStore ? _activeRegistration : nil
      }
      let fallbackToken: PushToken? =
        if let existing {
          existing.pushToken
        } else {
          await PlatformAdapters.shared.pushTransport?.fetchToken()
        }
      let perm = await refreshPermission(for: stateStore, center: center)
      guard let tokenToUnregister = fallbackToken,
        !tokenToUnregister.token.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
      else {
        locked { _activeRegistration = nil }
        stateStore.publishNotificationsStateValues(permission: perm, registered: false)
        return nil
      }
      let appVersion = existing?.appVersion ?? resolveAppVersion()
      let locale = existing?.locale ?? resolveRegistrationLocale()
      let appBaseURL = existing?.appBaseURL ?? RuntimeEnv.shared.baseURL
      let error = await performUnregister(
        pushToken: tokenToUnregister,
        appVersion: appVersion,
        locale: locale,
        appBaseURL: appBaseURL,
        explicitCredential: nil,
        activePolicy: activePolicy
      )
      if error == nil {
        locked { _activeRegistration = nil }
        stateStore.publishNotificationsStateValues(permission: perm, registered: false)
      }
      return error
    }
  }

  /// Handles an arriving push payload while the app is in the foreground (`STATE_SEMANTICS.md` §25
  /// rule 4).
  ///
  /// When `policy.foreground == "action"`, validates the payload against `policy.appRoutes`
  /// (clearing foreign routes so they never reach app handlers), dispatches the root screen's
  /// `onNotification` action with `$event = {id, route, params, title, body}`, and returns `true`
  /// so the caller suppresses the OS notification banner. Returns `false` when `"banner"` is
  /// configured or notifications are disabled.
  @discardableResult
  public func onForegroundPush(
    payloadJson: String,
    stateStore: StateStore? = nil,
    viewportState: AetherHostState? = nil,
    layoutCache: LayoutCache? = nil,
    navigationListener: (any NavigationListener)? = nil
  ) -> Bool {
    let (activePolicy, boundStore, boundVs, boundCache, boundNav) = locked {
      (
        _policy, _boundStateStore, _boundViewportState, _boundLayoutCache,
        _boundNavigationListener
      )
    }
    guard activePolicy.enabled, activePolicy.foreground == "action" else { return false }
    let parsed = aetheruxParseNotificationPayloadJson(
      payloadJson: payloadJson, allowedRoutes: activePolicy.appRoutes)
    guard parsed.decision != "invalid_payload" else { return false }
    guard let store = stateStore ?? boundStore else { return false }
    guard
      let vs = viewportState ?? boundVs ?? ViewportRegistry.shared.viewportState(for: store),
      vs.getRawPointerOrZero() != 0
    else { return false }

    let paramsEntries = Self.parseFlatJsonEntries(parsed.paramsJson)
    let event = InteractionEvent([
      ("id", .string(parsed.id)),
      ("route", .string(parsed.route)),
      ("params", .object(paramsEntries)),
      ("title", .string(parsed.title)),
      ("body", .string(parsed.body)),
    ])
    let cache = layoutCache ?? boundCache
    let nav = navigationListener ?? boundNav

    let dispatchBlock: @Sendable @MainActor () -> Void = {
      let vp = vs.getRawPointerOrZero()
      guard vp != 0 else { return }
      let root = upbRoot(vp: vp)
      guard root.isValid, let action = root.protoAction(forTrigger: "onNotification", vp: vp) else {
        return
      }
      let trust = RouteTrustRegistry.shared.trust(for: store)
      handleProtoAction(
        action,
        stateStore: store,
        navigationListener: nav,
        layoutCache: cache,
        trust: trust,
        actionKey: "\(root.id(vp: vp)):onNotification",
        userInitiated: false,
        event: event
      )
      wakeCanvasDrain()
    }

    if Thread.isMainThread {
      MainActor.assumeIsolated { dispatchBlock() }
    } else {
      Task { @MainActor in dispatchBlock() }
    }
    return true
  }

  /// Determines `UNNotificationPresentationOptions` for a foreground notification dictionary.
  /// Returns `[]` when `foreground == "action"` handled the Aether notification via
  /// `onNotification`, or `[.banner, .list, .sound]` otherwise.
  public func willPresent(
    userInfo: [AnyHashable: Any],
    fallbackTitle: String = "",
    fallbackBody: String = ""
  ) -> UNNotificationPresentationOptions {
    guard
      let payloadJson = Self.extractPayloadJson(
        fromUserInfo: userInfo, fallbackTitle: fallbackTitle, fallbackBody: fallbackBody)
    else {
      return [.banner, .list, .sound]
    }
    return willPresentPayload(payloadJson: payloadJson)
  }

  internal func willPresentPayload(payloadJson: String?) -> UNNotificationPresentationOptions {
    guard let payloadJson else { return [.banner, .list, .sound] }
    if onForegroundPush(payloadJson: payloadJson) {
      return []
    }
    return [.banner, .list, .sound]
  }

  /// Records a cold-start remote notification dictionary (e.g. from
  /// `UIApplication.LaunchOptionsKey.remoteNotification`) to be consumed once the bundle policy and
  /// `StateStore` are ready.
  public func recordLaunchNotification(
    userInfo: [AnyHashable: Any],
    fallbackTitle: String = "",
    fallbackBody: String = ""
  ) {
    guard
      let payloadJson = Self.extractPayloadJson(
        fromUserInfo: userInfo, fallbackTitle: fallbackTitle, fallbackBody: fallbackBody)
    else { return }
    recordColdStartPayload(payloadJson: payloadJson)
  }

  /// Records a raw cold-start notification payload JSON string.
  public func recordColdStartPayload(payloadJson: String) {
    guard !payloadJson.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return }
    locked { _pendingColdStartPayloadJson = payloadJson }
  }

  /// Evaluates and clears any pending cold-start notification payload against `policy.appRoutes`
  /// and `stateStore`'s tap deduplicator (`STATE_SEMANTICS.md` §25 rule 3), returning the initial
  /// route (e.g. `"/watch?v=abc123"`) or `nil`.
  public func consumeInitialRoute(
    stateStore: StateStore? = nil,
    policy overridePolicy: NotificationsPolicy? = nil
  ) -> String? {
    let (activePolicy, store, pending) = locked {
      () -> (NotificationsPolicy, StateStore?, String?) in
      let pol = overridePolicy ?? _policy
      let st = stateStore ?? _boundStateStore
      guard let raw = _pendingColdStartPayloadJson else {
        return (pol, st, nil)
      }
      if !pol.enabled {
        _pendingColdStartPayloadJson = nil
        return (pol, st, nil)
      }
      guard st != nil else {
        return (pol, nil, nil)
      }
      _pendingColdStartPayloadJson = nil
      return (pol, st, raw)
    }
    guard activePolicy.enabled, let store, let pending else { return nil }
    let outcome = store.evaluateNotificationTap(
      payloadJson: pending,
      allowedRoutes: activePolicy.appRoutes,
      coldStart: true
    )
    if outcome.decision == "cold_start", !outcome.fullRoute.isEmpty {
      return outcome.fullRoute
    }
    return nil
  }

  /// Handles a user tap on an APNs `userInfo` dictionary (`didReceive`). If `Notifications`
  /// has not yet been configured from the app bundle (cold-start race before `loadOfflineBundle`),
  /// defers the payload for `consumeInitialRoute`.
  @discardableResult
  public func handleNotificationTap(
    userInfo: [AnyHashable: Any],
    fallbackTitle: String = "",
    fallbackBody: String = "",
    stateStore: StateStore? = nil,
    navigationListener: (any NavigationListener)? = nil,
    layoutCache: LayoutCache? = nil
  ) -> NotificationTapOutcome? {
    guard
      let payloadJson = Self.extractPayloadJson(
        fromUserInfo: userInfo, fallbackTitle: fallbackTitle, fallbackBody: fallbackBody)
    else { return nil }
    return handleTapPayload(
      payloadJson: payloadJson,
      stateStore: stateStore,
      navigationListener: navigationListener,
      layoutCache: layoutCache
    )
  }

  /// Evaluates a notification tap payload JSON string (`coldStart: false` when configured) and
  /// triggers `NAVIGATE` on `"warm_navigate"`.
  @discardableResult
  public func handleTapPayload(
    payloadJson: String,
    stateStore: StateStore? = nil,
    navigationListener: (any NavigationListener)? = nil,
    layoutCache: LayoutCache? = nil
  ) -> NotificationTapOutcome {
    let (activePolicy, boundStore, boundNav, boundCache) = locked {
      (_policy, _boundStateStore, _boundNavigationListener, _boundLayoutCache)
    }
    let effectiveStore = stateStore ?? boundStore
    if !activePolicy.enabled, effectiveStore == nil {
      // Cold-start `UNUserNotificationCenterDelegate.didReceive` arrived before the host loaded its
      // shipped bundle and bound a `StateStore`. Hold it for `consumeInitialRoute`.
      locked { _pendingColdStartPayloadJson = payloadJson }
      return NotificationTapOutcome(
        decision: "cold_start_deferred",
        id: "",
        route: "",
        fullRoute: "",
        paramsJson: "{}",
        channel: "",
        title: "",
        body: ""
      )
    }
    guard activePolicy.enabled, let store = effectiveStore else {
      return NotificationTapOutcome(
        decision: "ignored_route",
        id: "",
        route: "",
        fullRoute: "",
        paramsJson: "{}",
        channel: "",
        title: "",
        body: ""
      )
    }
    let outcome = store.evaluateNotificationTap(
      payloadJson: payloadJson,
      allowedRoutes: activePolicy.appRoutes,
      coldStart: false
    )
    if outcome.decision == "warm_navigate", !outcome.fullRoute.isEmpty {
      let nav = navigationListener ?? boundNav
      let cache = layoutCache ?? boundCache
      let target = outcome.fullRoute
      let navigateOnMain: @Sendable @MainActor () -> Void = {
        var navCmd = ClientCommand()
        navCmd.type = .navigate
        var params = ClientNavigateParams()
        params.screenID = target
        params.replace = false
        navCmd.payload = .navigateParams(params)
        handleProtoCommand(
          navCmd,
          stateStore: store,
          navigationListener: nav,
          layoutCache: cache,
          trust: .hostOwned
        )
      }
      if Thread.isMainThread {
        MainActor.assumeIsolated { navigateOnMain() }
      } else {
        Task { @MainActor in navigateOnMain() }
      }
    }
    return outcome
  }

  // MARK: - Auth Lifecycle Integration (`STATE_SEMANTICS.md` §25 Rule 5)

  /// Captures the outgoing account's freshest unregister `Credential` right before
  /// `CredentialProvider.signOut()` or `switchAccount()` mutates the provider.
  internal func captureOutgoingCredentialIfNeeded() async {
    let (active, activePolicy) = locked { (_activeRegistration, _policy) }
    guard let active, activePolicy.enabled else { return }
    let endpoint =
      activePolicy.unregisterEndpoint.isEmpty
      ? NotificationsPolicy.defaultUnregisterEndpoint : activePolicy.unregisterEndpoint
    guard let resolvedUrl = Self.resolveEndpoint(endpoint, baseURL: active.appBaseURL) else {
      return
    }
    if let attached = await Auth.shared.attach(
      .notifications, url: resolvedUrl, trust: .hostOwned)
    {
      active.unregisterCredential = attached.credential
    }
  }

  /// Invoked by `Auth.syncToStateStore` BEFORE clearing cached credentials or resetting
  /// account-scoped state (`STATE_SEMANTICS.md` §25 rule 5).
  internal func onBeforeAuthSnapshot(_ snapshot: AuthSnapshot, store: StateStore) {
    guard snapshot.status != "unknown" else { return }
    let (active, activePolicy) = locked { (_activeRegistration, _policy) }
    guard let active else { return }
    if let regStore = active.store, regStore !== store { return }
    let incomingAccountId: String? =
      snapshot.status == "signed_in"
      ? snapshot.account.flatMap { $0.id.isEmpty ? nil : $0.id } : nil
    guard active.accountId != incomingAccountId else { return }

    let endpoint =
      activePolicy.unregisterEndpoint.isEmpty
      ? NotificationsPolicy.defaultUnregisterEndpoint : activePolicy.unregisterEndpoint
    let resolvedUrl = Self.resolveEndpoint(endpoint, baseURL: active.appBaseURL)
    let credential =
      active.unregisterCredential
      ?? resolvedUrl.flatMap {
        Auth.shared.cachedCredential(for: .notifications, url: $0, trust: .hostOwned)
      }

    locked { _activeRegistration = nil }
    let perm = currentPermissionSync(store: store)
    store.publishNotificationsStateValues(permission: perm, registered: false)

    if activePolicy.enabled {
      enqueueLifecycleTask { [weak self] in
        guard let self else { return }
        _ = await self.performUnregister(
          pushToken: active.pushToken,
          appVersion: active.appVersion,
          locale: active.locale,
          appBaseURL: active.appBaseURL,
          explicitCredential: credential,
          activePolicy: activePolicy
        )
      }
    }
  }

  /// Invoked by `Auth.syncToStateStore` AFTER `applyAuthSnapshotJson` completes. When
  /// transitioning to a new signed-in account with push permission granted and registration active,
  /// automatically registers the push token for the new account (`STATE_SEMANTICS.md` §25 rule 5).
  internal func onAfterAuthSnapshot(_ snapshot: AuthSnapshot, store: StateStore, changed: Bool) {
    guard changed, snapshot.status == "signed_in", let account = snapshot.account else { return }
    let (activePolicy, desired, existing) = locked {
      (_policy, _registrationDesired, _activeRegistration)
    }
    guard activePolicy.enabled, desired else { return }
    let incomingId: String? = account.id.isEmpty ? nil : account.id
    if let existing, existing.accountId == incomingId {
      if existing.store == nil || existing.store === store {
        existing.store = store
        let perm = currentPermissionSync(store: store)
        store.publishNotificationsStateValues(permission: perm, registered: true)
      }
      return
    }
    let center = self.notificationCenter
    enqueueLifecycleTask { [weak self, weak store] in
      guard let self, let store else { return }
      let perm = await self.refreshPermission(for: store, center: center)
      guard perm == "granted" || perm == "provisional" else { return }
      guard let transport = PlatformAdapters.shared.pushTransport,
        let rawToken = await transport.fetchToken()
      else { return }
      let trimmed = rawToken.token.trimmingCharacters(in: .whitespacesAndNewlines)
      guard !trimmed.isEmpty else { return }
      let normalized = PushToken(
        token: trimmed,
        platform: rawToken.platform.isEmpty ? "ios" : rawToken.platform,
        transport: rawToken.transport.isEmpty ? "apns" : rawToken.transport
      )
      let err = await self.performRegister(
        pushToken: normalized,
        stateStore: store,
        activePolicy: activePolicy
      )
      if err == nil {
        store.publishNotificationsStateValues(permission: perm, registered: true)
        wakeCanvasDrain()
      }
    }
  }

  /// Invoked when a 401 refresh failure forces sign-out (`Auth.data`).
  internal func onForcedSignOut(store: StateStore?) {
    let (active, boundStore, activePolicy) = locked {
      (_activeRegistration, _boundStateStore, _policy)
    }
    guard let active else { return }
    let targetStore = store ?? boundStore
    if let targetStore, let regStore = active.store, regStore !== targetStore { return }
    locked { _activeRegistration = nil }
    if let targetStore {
      let perm = currentPermissionSync(store: targetStore)
      targetStore.publishNotificationsStateValues(permission: perm, registered: false)
    }
    if activePolicy.enabled {
      let cred = active.unregisterCredential
      enqueueLifecycleTask { [weak self] in
        guard let self else { return }
        _ = await self.performUnregister(
          pushToken: active.pushToken,
          appVersion: active.appVersion,
          locale: active.locale,
          appBaseURL: active.appBaseURL,
          explicitCredential: cred,
          activePolicy: activePolicy
        )
      }
    }
  }

  // MARK: - Internal Helpers & Testing Hooks

  internal func flushLifecycleTasksForTesting() async {
    let task = locked { _lastLifecycleTask }
    await task?.value
  }

  internal func resetForTesting() {
    let unsub = locked { () -> (@Sendable () -> Void)? in
      _policy = .closed
      _notificationCenter = SystemNotificationCenterAdapter()
      _sendRequest = { req in
        try await RuntimeEnv.shared.defaultURLSession.data(for: req)
      }
      _boundStateStore = nil
      _boundLayoutCache = nil
      _boundViewportState = nil
      _boundNavigationListener = nil
      _configuredAppVersion = ""
      _lastKnownPermission = "default"
      _permissionGeneration &+= 1
      _activeRegistration = nil
      _registrationDesired = false
      _pendingColdStartPayloadJson = nil
      _lastLifecycleTask = nil
      _lastLifecycleTaskId = nil
      let prevUnsub = _transportUnsubscribe
      _transportUnsubscribe = nil
      _observedTransportId = nil
      return prevUnsub
    }
    unsub?()
    rebindPushTransport(PlatformAdapters.shared.pushTransport)
  }

  private func enqueueLifecycleTask(_ operation: @escaping @Sendable () async -> Void) {
    let taskId = UUID()
    let previous = locked { _lastLifecycleTask }
    let next = Task { [weak self] in
      _ = await previous?.value
      await operation()
      self?.locked {
        if self?._lastLifecycleTaskId == taskId {
          self?._lastLifecycleTask = nil
          self?._lastLifecycleTaskId = nil
        }
      }
    }
    locked {
      _lastLifecycleTask = next
      _lastLifecycleTaskId = taskId
    }
  }

  private func rebindPushTransport(_ transport: (any PushTransport)?) {
    let newId = transport.map { ObjectIdentifier($0 as AnyObject) }
    let oldUnsub: (@Sendable () -> Void)? = locked {
      if _observedTransportId == newId, _transportUnsubscribe != nil || transport == nil {
        return nil
      }
      let prev = _transportUnsubscribe
      _transportUnsubscribe = nil
      _observedTransportId = newId
      return prev
    }
    oldUnsub?()
    guard let transport else { return }
    let shouldSubscribe = locked { _observedTransportId == newId && _transportUnsubscribe == nil }
    guard shouldSubscribe else { return }
    let unsub = transport.observeTokenRefresh { [weak self] newToken in
      self?.onTokenRefreshed(newToken)
    }
    let staleUnsub: (@Sendable () -> Void)? = locked {
      guard _observedTransportId == newId else { return unsub }
      _transportUnsubscribe = unsub
      return nil
    }
    staleUnsub?()
  }

  private func onTokenRefreshed(_ newToken: PushToken) {
    let trimmed = newToken.token.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !trimmed.isEmpty else { return }
    let (activePolicy, current, desired, boundStore) = locked {
      (_policy, _activeRegistration, _registrationDesired, _boundStateStore)
    }
    guard activePolicy.enabled else { return }
    guard current != nil || desired else { return }
    guard let store = current?.store ?? boundStore else { return }
    let center = self.notificationCenter
    let normalized = PushToken(
      token: trimmed,
      platform: newToken.platform.isEmpty ? "ios" : newToken.platform,
      transport: newToken.transport.isEmpty ? "apns" : newToken.transport
    )
    enqueueLifecycleTask { [weak self, weak store] in
      guard let self, let store else { return }
      let perm = await self.refreshPermission(for: store, center: center)
      guard perm == "granted" || perm == "provisional" else { return }
      let err = await self.performRegister(
        pushToken: normalized,
        stateStore: store,
        activePolicy: activePolicy
      )
      if err == nil {
        store.publishNotificationsStateValues(permission: perm, registered: true)
        wakeCanvasDrain()
      }
    }
  }

  private func performRegister(
    pushToken: PushToken,
    stateStore: StateStore,
    activePolicy: NotificationsPolicy
  ) async -> String? {
    let endpoint =
      activePolicy.registerEndpoint.isEmpty
      ? NotificationsPolicy.defaultRegisterEndpoint : activePolicy.registerEndpoint
    let appBaseURL = RuntimeEnv.shared.baseURL
    guard let resolvedUrl = Self.resolveEndpoint(endpoint, baseURL: appBaseURL) else {
      return "failed"
    }

    let authPolicy = Auth.shared.policy
    if authPolicy.enabled {
      let needed = aetheruxClientAuthAttachment(
        policy: authPolicy,
        kind: .notifications,
        url: resolvedUrl.absoluteString,
        appOrigin: appBaseURL.absoluteString,
        endpointAuth: 0,
        trusted: true
      )
      if needed != .none {
        let authStatus = stateStore.getState(key: "sys.auth.status") ?? ""
        if authStatus != "signed_in" || !Auth.shared.hasProvider {
          return "unauthenticated"
        }
      }
    }

    let appVersion = resolveAppVersion()
    let locale = resolveRegistrationLocale()
    let bodyBytes = Self.encodeRegistrationBody(
      token: pushToken.token,
      platform: pushToken.platform.isEmpty ? "ios" : pushToken.platform,
      transport: pushToken.transport.isEmpty ? "apns" : pushToken.transport,
      appVersion: appVersion,
      locale: locale
    )
    let request = Self.buildJsonPostRequest(url: resolvedUrl, body: bodyBytes)
    let sender = self.sendRequest

    let statusCode: Int
    do {
      let (_, response) = try await Auth.shared.data(
        for: request,
        kind: .notifications,
        trust: .hostOwned,
        send: sender
      )
      guard let http = response as? HTTPURLResponse else { return "failed" }
      statusCode = http.statusCode
    } catch {
      RuntimeEnv.shared.logger.warning(
        "NOTIFICATIONS: register POST failed: \(String(describing: type(of: error)), privacy: .public)"
      )
      return "failed"
    }

    if statusCode == 401, authPolicy.enabled {
      return "unauthenticated"
    }
    guard (200...299).contains(statusCode) else {
      return "failed"
    }

    let unregisterEndpoint =
      activePolicy.unregisterEndpoint.isEmpty
      ? NotificationsPolicy.defaultUnregisterEndpoint : activePolicy.unregisterEndpoint
    let unregisterUrl = Self.resolveEndpoint(unregisterEndpoint, baseURL: appBaseURL)
    let capturedUnregisterCred: Credential? =
      if let unregisterUrl {
        await Auth.shared.attach(.notifications, url: unregisterUrl, trust: .hostOwned)?
          .credential
      } else {
        nil
      }
    let accountId = currentSignedInAccountId(stateStore)
    let reg = ActiveRegistration(
      pushToken: pushToken,
      accountId: accountId,
      appVersion: appVersion,
      locale: locale,
      appBaseURL: appBaseURL,
      unregisterCredential: capturedUnregisterCred,
      store: stateStore
    )
    locked { _activeRegistration = reg }
    return nil
  }

  private func performUnregister(
    pushToken: PushToken,
    appVersion: String,
    locale: String,
    appBaseURL: URL,
    explicitCredential: Credential?,
    activePolicy: NotificationsPolicy
  ) async -> String? {
    let endpoint =
      activePolicy.unregisterEndpoint.isEmpty
      ? NotificationsPolicy.defaultUnregisterEndpoint : activePolicy.unregisterEndpoint
    guard let resolvedUrl = Self.resolveEndpoint(endpoint, baseURL: appBaseURL) else {
      return "failed"
    }
    let bodyBytes = Self.encodeRegistrationBody(
      token: pushToken.token,
      platform: pushToken.platform.isEmpty ? "ios" : pushToken.platform,
      transport: pushToken.transport.isEmpty ? "apns" : pushToken.transport,
      appVersion: appVersion,
      locale: locale
    )
    let baseRequest = Self.buildJsonPostRequest(url: resolvedUrl, body: bodyBytes)
    let sender = self.sendRequest

    let statusCode: Int
    do {
      let response: URLResponse
      if let explicitCredential {
        (_, response) = try await sender(Auth.authorized(baseRequest, explicitCredential))
      } else {
        (_, response) = try await Auth.shared.data(
          for: baseRequest,
          kind: .notifications,
          trust: .hostOwned,
          send: sender
        )
      }
      guard let http = response as? HTTPURLResponse else { return "failed" }
      statusCode = http.statusCode
    } catch {
      RuntimeEnv.shared.logger.warning(
        "NOTIFICATIONS: unregister POST failed: \(String(describing: type(of: error)), privacy: .public)"
      )
      return "failed"
    }

    if statusCode == 401, Auth.shared.policy.enabled {
      return "unauthenticated"
    }
    return ((200...299).contains(statusCode) || statusCode == 404) ? nil : "failed"
  }

  private func refreshPermission(
    for store: StateStore, center: any NotificationCenterAdapter
  ) async -> String {
    let live = await center.authorizationStatus()
    locked {
      _permissionGeneration &+= 1
      _lastKnownPermission = live
    }
    return live
  }

  private func currentPermissionSync(store: StateStore) -> String {
    let existing = store.getState(key: "sys.notifications.permission") ?? ""
    if existing == "granted" || existing == "provisional" || existing == "denied" {
      return existing
    }
    return locked { _lastKnownPermission }
  }

  private func isRegistered(for store: StateStore) -> Bool {
    locked { _activeRegistration?.store === store }
  }

  private func currentSignedInAccountId(_ store: StateStore) -> String? {
    guard store.getState(key: "sys.auth.status") == "signed_in" else { return nil }
    let id = store.getState(key: "sys.auth.account.id") ?? ""
    if !id.isEmpty, id != "null" { return id }
    guard let fallbackId = Auth.shared.provider?.currentAccount()?.id, !fallbackId.isEmpty
    else {
      return nil
    }
    return fallbackId
  }

  private func resolveAppVersion() -> String {
    let configured = locked { _configuredAppVersion }
    if !configured.isEmpty { return configured }
    if let bundleVer = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String {
      let trimmed = bundleVer.trimmingCharacters(in: .whitespacesAndNewlines)
      if !trimmed.isEmpty { return trimmed }
    }
    return ""
  }

  private func resolveRegistrationLocale() -> String {
    if let saved = savedAppLocale(), !saved.isEmpty {
      return saved
    }
    return resolveDeviceLocaleTag()
  }

  internal static func resolveEndpoint(_ endpoint: String, baseURL: URL) -> URL? {
    let trimmed = endpoint.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !trimmed.isEmpty else { return nil }
    let lower = trimmed.lowercased()
    if lower.hasPrefix("http://") || lower.hasPrefix("https://") {
      return URL(string: trimmed)
    }
    guard case .relative = RouteTrust.classifyScheme(of: trimmed) else { return nil }
    var path = trimmed
    while path.hasPrefix("/") { path.removeFirst() }
    if path.isEmpty { return baseURL }
    guard let qIndex = path.firstIndex(of: "?") else {
      return baseURL.appendingPathComponent(path)
    }
    let pathPart = String(path[path.startIndex..<qIndex])
    let query = String(path[path.index(after: qIndex)...])
    let pathURL = pathPart.isEmpty ? baseURL : baseURL.appendingPathComponent(pathPart)
    return URL(string: pathURL.absoluteString + "?" + RuntimeEnv.percentEncodedQuery(query))
  }

  private static func buildJsonPostRequest(url: URL, body: Data) -> URLRequest {
    var req = URLRequest(url: url)
    req.httpMethod = "POST"
    req.timeoutInterval = httpTimeoutSeconds
    req.setValue("application/json; charset=utf-8", forHTTPHeaderField: "Content-Type")
    req.setValue("application/json", forHTTPHeaderField: "Accept")
    req.httpBody = body
    return req
  }

  internal static func encodeRegistrationBody(
    token: String,
    platform: String,
    transport: String,
    appVersion: String,
    locale: String
  ) -> Data {
    let obj: [String: String] = [
      "appVersion": appVersion,
      "locale": locale,
      "platform": platform,
      "token": token,
      "transport": transport,
    ]
    if let data = try? JSONSerialization.data(withJSONObject: obj, options: [.sortedKeys]) {
      return data
    }
    return Data("{}".utf8)
  }

  /// Extracts a JSON string suitable for `aetheruxParseNotificationPayloadJson` /
  /// `evaluateNotificationTap` from an APNs `userInfo` dictionary. Returns `nil` when `userInfo`
  /// carries no `"aether"` key so non-Aether local or third-party notifications are left untouched.
  public static func extractPayloadJson(
    fromUserInfo userInfo: [AnyHashable: Any],
    fallbackTitle: String = "",
    fallbackBody: String = ""
  ) -> String? {
    guard let rawAether = userInfo["aether"] else { return nil }
    var envelope: [String: Any] = [:]
    if let sanitizedAether = sanitizeJsonValue(rawAether) {
      envelope["aether"] = sanitizedAether
    } else {
      return nil
    }
    if let rawAps = userInfo["aps"], let sanitizedAps = sanitizeJsonValue(rawAps) {
      envelope["aps"] = sanitizedAps
    }
    if let title = userInfo["title"] as? String, !title.isEmpty {
      envelope["title"] = title
    } else if !fallbackTitle.isEmpty {
      envelope["title"] = fallbackTitle
    }
    if let body = userInfo["body"] as? String, !body.isEmpty {
      envelope["body"] = body
    } else if !fallbackBody.isEmpty {
      envelope["body"] = fallbackBody
    }
    guard JSONSerialization.isValidJSONObject(envelope),
      let data = try? JSONSerialization.data(withJSONObject: envelope, options: []),
      let str = String(data: data, encoding: .utf8)
    else { return nil }
    return str
  }

  private static func sanitizeJsonValue(_ value: Any) -> Any? {
    if value is NSNull { return NSNull() }
    if let s = value as? String { return s }
    if let n = value as? NSNumber {
      let d = n.doubleValue
      if !d.isFinite { return nil }
      return n
    }
    if let dict = value as? [AnyHashable: Any] {
      var out: [String: Any] = [:]
      for (k, v) in dict {
        guard let key = k as? String, let sv = sanitizeJsonValue(v) else { continue }
        out[key] = sv
      }
      return out
    }
    if let arr = value as? [Any] {
      return arr.compactMap { sanitizeJsonValue($0) }
    }
    return nil
  }

  internal static func parseFlatJsonEntries(_ rawJson: String) -> [(String, InteractionEvent.Value)]
  {
    guard !rawJson.isEmpty,
      let data = rawJson.data(using: .utf8),
      let obj = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
    else { return [] }
    return obj.keys.sorted().compactMap { key in
      guard let val = obj[key], !(val is NSNull) else { return nil }
      if let s = val as? String {
        return (key, .string(s))
      }
      if let n = val as? NSNumber {
        return (key, .string(n.stringValue))
      }
      return (key, .string(String(describing: val)))
    }
  }
}

#if canImport(UIKit)
  /// Standard `UIApplicationDelegate` + `UNUserNotificationCenterDelegate` integration for Aether
  /// iOS apps (`STATE_SEMANTICS.md` §25).
  ///
  /// SwiftUI apps can attach it directly with
  /// `@UIApplicationDelegateAdaptor(AetherAppDelegate.self)`; apps with an existing delegate can
  /// forward callbacks to its static helper methods (`didRegister(deviceToken:)`,
  /// `didFailToRegister(error:)`, `recordLaunchOptions(_:)`, `willPresent(notification:)`,
  /// `didReceive(response:)`).
  @MainActor
  open class AetherAppDelegate: NSObject, UIApplicationDelegate, UNUserNotificationCenterDelegate {
    public nonisolated override init() {
      super.init()
    }

    open func application(
      _ application: UIApplication,
      didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]? = nil
    ) -> Bool {
      if SystemNotificationCenterAdapter.hasSystemNotificationCenter {
        let center = UNUserNotificationCenter.current()
        if center.delegate == nil {
          center.delegate = self
        }
      }
      Self.recordLaunchOptions(launchOptions)
      return true
    }

    open func application(
      _ application: UIApplication,
      didRegisterForRemoteNotificationsWithDeviceToken deviceToken: Data
    ) {
      Self.didRegister(deviceToken: deviceToken)
    }

    open func application(
      _ application: UIApplication,
      didFailToRegisterForRemoteNotificationsWithError error: any Error
    ) {
      Self.didFailToRegister(error: error)
    }

    @objc
    public nonisolated func userNotificationCenter(
      _ center: UNUserNotificationCenter,
      willPresent notification: UNNotification,
      withCompletionHandler completionHandler:
        @escaping (UNNotificationPresentationOptions) -> Void
    ) {
      let options = Self.willPresent(notification: notification)
      completionHandler(options)
    }

    @objc
    public nonisolated func userNotificationCenter(
      _ center: UNUserNotificationCenter,
      didReceive response: UNNotificationResponse,
      withCompletionHandler completionHandler: @escaping () -> Void
    ) {
      Self.didReceive(response: response)
      completionHandler()
    }

    // MARK: - Static Helpers for Custom App Delegates

    /// Forwards the APNs device token `Data` to `ApnsPushTransport.shared`.
    public nonisolated static func didRegister(deviceToken: Data) {
      ApnsPushTransport.shared.didRegister(deviceToken: deviceToken)
    }

    /// Forwards an APNs token registration error to `ApnsPushTransport.shared`.
    public nonisolated static func didFailToRegister(error: any Error) {
      ApnsPushTransport.shared.didFailToRegister(error: error)
    }

    /// Captures any remote notification payload from `launchOptions` so `consumeInitialRoute` can
    /// turn a cold-start tap into the app's initial route.
    public static func recordLaunchOptions(
      _ launchOptions: [UIApplication.LaunchOptionsKey: Any]?
    ) {
      guard let userInfo = launchOptions?[.remoteNotification] as? [AnyHashable: Any] else {
        return
      }
      Notifications.shared.recordLaunchNotification(userInfo: userInfo)
    }

    /// Evaluates a `launchOptions` dictionary directly against `stateStore` and `policy`, returning
    /// the resolved initial route on a valid cold-start notification tap or `nil`.
    public static func initialRoute(
      fromLaunchOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?,
      stateStore: StateStore,
      policy: NotificationsPolicy
    ) -> String? {
      guard let userInfo = launchOptions?[.remoteNotification] as? [AnyHashable: Any] else {
        return nil
      }
      Notifications.shared.recordLaunchNotification(userInfo: userInfo)
      return Notifications.shared.consumeInitialRoute(stateStore: stateStore, policy: policy)
    }

    /// Evaluates foreground presentation options for `notification`.
    public nonisolated static func willPresent(
      notification: UNNotification
    ) -> UNNotificationPresentationOptions {
      let content = notification.request.content
      return Notifications.shared.willPresent(
        userInfo: content.userInfo,
        fallbackTitle: content.title,
        fallbackBody: content.body
      )
    }

    /// Handles a notification tap (`UNNotificationDefaultActionIdentifier`) from `response`.
    public nonisolated static func didReceive(response: UNNotificationResponse) {
      guard response.actionIdentifier == UNNotificationDefaultActionIdentifier else { return }
      let content = response.notification.request.content
      _ = Notifications.shared.handleNotificationTap(
        userInfo: content.userInfo,
        fallbackTitle: content.title,
        fallbackBody: content.body
      )
    }
  }
#elseif canImport(AppKit)
  /// Standard `NSApplicationDelegate` + `UNUserNotificationCenterDelegate` integration for Aether
  /// macOS apps (`STATE_SEMANTICS.md` §25).
  ///
  /// SwiftUI apps can attach it directly with
  /// `@NSApplicationDelegateAdaptor(AetherAppDelegate.self)`; apps with an existing delegate can
  /// forward callbacks to its static helper methods (`didRegister(deviceToken:)`,
  /// `didFailToRegister(error:)`, `recordLaunchNotification(userInfo:)`,
  /// `initialRoute(fromLaunchUserInfo:stateStore:policy:)`, `willPresent(notification:)`,
  /// `didReceive(response:)`).
  @MainActor
  open class AetherAppDelegate: NSObject, NSApplicationDelegate, UNUserNotificationCenterDelegate {
    public nonisolated override init() {
      super.init()
    }

    open func applicationDidFinishLaunching(_ notification: Notification) {
      if SystemNotificationCenterAdapter.hasSystemNotificationCenter {
        let center = UNUserNotificationCenter.current()
        if center.delegate == nil {
          center.delegate = self
        }
      }
      if let userInfo = notification.userInfo {
        Self.recordLaunchNotification(userInfo: userInfo)
      }
    }

    open func application(
      _ application: NSApplication,
      didRegisterForRemoteNotificationsWithDeviceToken deviceToken: Data
    ) {
      Self.didRegister(deviceToken: deviceToken)
    }

    open func application(
      _ application: NSApplication,
      didFailToRegisterForRemoteNotificationsWithError error: any Error
    ) {
      Self.didFailToRegister(error: error)
    }

    @objc
    public nonisolated func userNotificationCenter(
      _ center: UNUserNotificationCenter,
      willPresent notification: UNNotification,
      withCompletionHandler completionHandler:
        @escaping (UNNotificationPresentationOptions) -> Void
    ) {
      let options = Self.willPresent(notification: notification)
      completionHandler(options)
    }

    @objc
    public nonisolated func userNotificationCenter(
      _ center: UNUserNotificationCenter,
      didReceive response: UNNotificationResponse,
      withCompletionHandler completionHandler: @escaping () -> Void
    ) {
      Self.didReceive(response: response)
      completionHandler()
    }

    // MARK: - Static Helpers for Custom App Delegates

    /// Forwards the APNs device token `Data` to `ApnsPushTransport.shared`.
    public nonisolated static func didRegister(deviceToken: Data) {
      ApnsPushTransport.shared.didRegister(deviceToken: deviceToken)
    }

    /// Forwards an APNs token registration error to `ApnsPushTransport.shared`.
    public nonisolated static func didFailToRegister(error: any Error) {
      ApnsPushTransport.shared.didFailToRegister(error: error)
    }

    /// Captures any remote notification payload from a launch `userInfo` dictionary so
    /// `consumeInitialRoute` can turn a cold-start tap into the app's initial route.
    public static func recordLaunchNotification(
      userInfo: [AnyHashable: Any]?
    ) {
      guard let userInfo else { return }
      if let nested = userInfo[NSApplication.launchUserNotificationUserInfoKey]
        as? [AnyHashable: Any]
      {
        Notifications.shared.recordLaunchNotification(userInfo: nested)
      } else {
        Notifications.shared.recordLaunchNotification(userInfo: userInfo)
      }
    }

    /// Evaluates a launch `userInfo` dictionary directly against `stateStore` and `policy`,
    /// returning the resolved initial route on a valid cold-start notification tap or `nil`.
    public static func initialRoute(
      fromLaunchUserInfo userInfo: [AnyHashable: Any]?,
      stateStore: StateStore,
      policy: NotificationsPolicy
    ) -> String? {
      guard let userInfo else { return nil }
      recordLaunchNotification(userInfo: userInfo)
      return Notifications.shared.consumeInitialRoute(stateStore: stateStore, policy: policy)
    }

    /// Evaluates foreground presentation options for `notification`.
    public nonisolated static func willPresent(
      notification: UNNotification
    ) -> UNNotificationPresentationOptions {
      let content = notification.request.content
      return Notifications.shared.willPresent(
        userInfo: content.userInfo,
        fallbackTitle: content.title,
        fallbackBody: content.body
      )
    }

    /// Handles a notification tap (`UNNotificationDefaultActionIdentifier`) from `response`.
    public nonisolated static func didReceive(response: UNNotificationResponse) {
      guard response.actionIdentifier == UNNotificationDefaultActionIdentifier else { return }
      let content = response.notification.request.content
      _ = Notifications.shared.handleNotificationTap(
        userInfo: content.userInfo,
        fallbackTitle: content.title,
        fallbackBody: content.body
      )
    }
  }
#endif
