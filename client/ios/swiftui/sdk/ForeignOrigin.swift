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

// How a navigation to a URL from another origin is handled: in place, in the system browser,
// or -- in a developer host only -- handed to the host to open in a session of its own. The
// decision is the SDK's, so every iOS host applies the app's policy the same way (Android:
// ActionDispatcher.kt, NAVIGATE).

import Foundation
import os
import aether_client_core_shared

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

/// `scheme://host:port` of an http(s) `url`, with the default port made explicit, or `nil`. A URL
/// carrying user info has no origin here: `user@host` is a classic way to disguise the host.
public func aetherOrigin(of url: URL) -> String? {
  guard let scheme = url.scheme?.lowercased(), scheme == "http" || scheme == "https",
    let host = url.host?.lowercased(), !host.isEmpty, url.user == nil
  else {
    return nil
  }
  let port = url.port ?? (scheme == "https" ? 443 : 80)
  // IPv6 literals keep their brackets, so the port stays unambiguous.
  let hostPart = host.contains(":") && !host.hasPrefix("[") ? "[\(host)]" : host
  return "\(scheme)://\(hostPart):\(port)"
}

/// Where a NAVIGATE target goes, as far as origins are concerned.
enum ForeignOriginRoute: Equatable {
  /// Navigate as usual: a relative or non-web target, the app's own origin, the session's own
  /// origin, or a foreign origin the policy shows in place (the host keeps it untrusted, since
  /// only its own server's trust is believed).
  case inPlace
  /// Leave the app.
  case systemBrowser
  /// Ask the host (`NavigationListener.onOpenOrigin`) to open it in a session of its own.
  case openOrigin
}

/// Decides how `target` opens from a route with `trust`, for an app with `policy` whose own
/// server is `appOrigin` (`scheme://host:port`). Every unclear case leaves the app.
///
/// - A session (`trust.sessionOrigin`) navigates its own origin in place and opens no other
///   origin in-app: it may not reach the host's server or another developer's app.
/// - An untrusted route's absolute URL leaves the app rather than loading as one of the host's
///   screens.
/// - Otherwise the app's own origin is in place, and the policy decides for any other.
func foreignOriginRoute(
  for target: String, trust: RouteTrust, policy: ClientAppPolicy, appOrigin: String?
) -> ForeignOriginRoute {
  let trimmed = target.trimmingCharacters(in: RouteTrust.urlEdgeTrimSet)
  guard let scheme = RouteTrust.scheme(of: trimmed), scheme == "http" || scheme == "https" else {
    return .inPlace
  }
  // An absolute web URL whose origin cannot be named (no host, user info) is not opened in-app.
  guard let url = URL(string: trimmed), let origin = aetherOrigin(of: url) else {
    return .systemBrowser
  }
  if let sessionOrigin = trust.sessionOrigin {
    return origin == sessionOrigin ? .inPlace : .systemBrowser
  }
  guard trust.isTrusted else { return .systemBrowser }
  if let appOrigin, origin == appOrigin { return .inPlace }
  switch aetheruxClientExternalAccess(policy: policy, url: trimmed) {
  case .refuse: return .systemBrowser
  case .untrusted: return .inPlace
  case .perOrigin: return .openOrigin
  }
}

/// Applies `foreignOriginRoute` with the process-wide policy and base URL. Returns `true` when
/// the target was handled here (sent to the system browser or opened by the host), so the caller
/// must not navigate. A per-origin URL the host does not open goes to the system browser: with
/// no session to put it in, showing it in place would run another app's routes as this app's.
func routeForeignOrigin(
  _ target: String, trust: RouteTrust, navigationListener: NavigationListener?
) -> Bool {
  let environment = RuntimeEnv.shared
  let route = foreignOriginRoute(
    for: target, trust: trust, policy: environment.appPolicy,
    appOrigin: aetherOrigin(of: environment.baseURL))
  let trimmed = target.trimmingCharacters(in: RouteTrust.urlEdgeTrimSet)
  switch route {
  case .inPlace:
    return false
  case .systemBrowser:
    SystemBrowser.open(trimmed)
    return true
  case .openOrigin:
    if navigationListener?.onOpenOrigin(url: trimmed) == true { return true }
    NoOriginHandlerWarning.once()
    SystemBrowser.open(trimmed)
    return true
  }
}

/// A `per_origin` app whose host opens no origin in a session is almost certainly set up wrong:
/// every such link then leaves the app. Said once, so the log isn't flooded (as on Android).
private enum NoOriginHandlerWarning {
  private static let lock = NSLock()
  /// Guarded by `lock`.
  nonisolated(unsafe) private static var warned = false

  static func once() {
    let first = lock.withLock {
      defer { warned = true }
      return !warned
    }
    guard first else { return }
    RuntimeEnv.shared.logger.warning(
      "per_origin policy but the host opened no session (NavigationListener.onOpenOrigin): opening other origins in the system browser"
    )
  }
}

/// Opens URLs outside the app. The opener is swappable so tests can see what left the app.
enum SystemBrowser {
  typealias Opener = @Sendable (URL) -> Void

  static let defaultOpener: Opener = { url in
    DispatchQueue.main.async {
      PlatformShim.openURL(url, completion: nil)
    }
  }

  private static let lock = NSLock()
  /// Guarded by `lock`.
  nonisolated(unsafe) private static var _opener: Opener = defaultOpener

  static var opener: Opener {
    get { lock.withLock { _opener } }
    set { lock.withLock { _opener = newValue } }
  }

  static func open(_ target: String) {
    guard let url = URL(string: target) else { return }
    RuntimeEnv.shared.logger.info("Opening a URL outside the app")
    opener(url)
  }
}
