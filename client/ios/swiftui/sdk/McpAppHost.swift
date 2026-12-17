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
import SwiftUI
import WebKit
import aether_client_core_shared
import os

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

/// MCP App embeds (`<McpApp>`, `UIScreen.mcp_app_embeds`) on iOS: contracts C3 / C4 of the MCP
/// Apps plan.
///
/// The core owns everything that does not need the platform (`core/src/mcp_apps.rs`): the screen's
/// embed table, CEL evaluation of each embed's URI / input / result expressions, the check of a
/// resolver's answer, and the host side of the SEP-1865 JSON-RPC bridge with its per-document
/// session. This side keeps what needs iOS, mirroring the web's `McpAppHost`
/// (`client/web/runtime/src/plugins/iframe.ts`) and Android's `McpAppHost.kt`:
///
///  1. **Resolution.** A slot node (`NODE_TYPE_HTML` whose `mcp_app_slot.role` is SOLE or
///     HTML_CONTENT) resolves its embed's current `ui://` URI through the app's `mcp.readResource`
///     host function when one is registered and callable (its answer is never trusted), or else
///     the Aether server's `GET /_aether/api/v1/mcp_apps/resolve` relative to the URL the screen
///     was loaded from. A resolution whose URI changed meanwhile is dropped; the URI is
///     re-evaluated after
///     every state change and re-resolved only when it changed.
///  2. **Slot state.** `mcp_apps.<id>.status` (`loading` -> `ready` | `error`), `.format`
///     (`html`), `.error` and `.kind` (cleared unless failed).
///  3. **Lifecycle actions.** `onLoad` (`$event = {format}`) or `onError` (`$event = {error,
///     kind}`), through the normal action dispatcher; a failure then shows the nearest
///     `ERROR_BOUNDARY`'s `FALLBACK` (`sys.error_boundaries`), as a failed `LAZY_VIEW` does. That
///     unmounts the slot, and the boundary's reset mounts it again, which resolves afresh. Without
///     a boundary the embed keeps its empty reserved box and the failure is logged.
///  4. **The web view.** A `WKWebView` of its own per slot: JavaScript on, a non-persistent website
///     data store (no cookies or storage shared with the app or other embeds), no popups, inline
///     HTML loaded with no base URL (an opaque `about:blank` document), main-frame navigation
///     limited to the resolved URL's origin (other http(s) links open in the system browser), and
///     camera / microphone granted only to a trusted embed whose `allow` list names them. Its
///     height starts at `placeholderHeight` and follows `ui/notifications/size-changed`.
///  5. **The postMessage shim.** A document-start script in the main frame routes the app's
///     JSON-RPC `window.parent.postMessage(msg, '*')` (a top-level document is its own parent) to
///     a `WKScriptMessageHandler`, tagged with a token that changes with every document, and host
///     messages arrive as `message` events on `window` whose `source` is `window.parent`. Host
///     messages are passed as re-serialized JSON data, never as code.
///  6. **The bridge.** Every accepted message goes to the core; its reply is posted back, its
///     actions dispatched in order, a `tools/call` answered once they ran, the height applied, an
///     `open_url` opened in the system browser, and the pending notifications posted once the app
///     is ready and after every state change. No `ui/initialize` within `handshakeTimeout` of the
///     page loading fails the embed (`handshake`), and a terminated web content process fails it
///     (`crashed`). `ui/resource-teardown` goes to a ready document before it is replaced or the
///     slot goes away.
///
/// A node whose role is AETHER_CONTENT renders nothing (this client renders only `html`), and a
/// HOST node is an ordinary box.
public enum McpAppHost {
  /// The reserved, client-owned state prefix of the slot state (`mcp_apps::MCP_APPS_STATE_PREFIX`).
  public static let statePrefix = "mcp_apps."
  /// How long a loaded app has to send `ui/initialize` (`MCP_APP_HANDSHAKE_TIMEOUT_MS`).
  public static let handshakeTimeout: TimeInterval = 10
  /// The height of an embed before its app reports one, in points (the web's 150px frame).
  public static let placeholderHeight: CGFloat = 150
  /// The tallest frame an app may ask for, in points (`MCP_APP_MAX_HEIGHT`).
  public static let maxHeight: CGFloat = 20_000
  /// Upper bound on URL-fetched `.pb` payloads (4 MiB).
  public static let maxPbPayloadBytes: Int = 4 * 1024 * 1024
  /// The host function an embedding app registers to resolve embeds itself. It receives the
  /// string args `server`, `uri`, `accept` (e.g. `["aether","html"]`) and `embedId`, and returns
  /// the C2 resolve JSON (UTF-8) as its `Data`, or nil.
  public static let readResourceFunctionID = "mcp.readResource"
  /// The version `ui/initialize` reports in `hostInfo`.
  public static let clientVersion = SseClient.defaultClientVersion

  /// `McpAppSlotRole` numbers.
  public static let roleSole: Int32 = 1
  public static let roleHost: Int32 = 2
  public static let roleHtmlContent: Int32 = 3
  public static let roleAetherContent: Int32 = 4

  /// The name of the script message handler the shim posts to.
  static let messageHandlerName = "aetherMcpApp"

  /// Whether `id` is a valid embed id (`[A-Za-z0-9_-]+`, `mcp_apps::is_valid_embed_id`).
  public static func isValidEmbedId(_ id: String) -> Bool {
    !id.isEmpty
      && id.utf8.allSatisfy {
        ($0 >= 0x30 && $0 <= 0x39) || ($0 >= 0x41 && $0 <= 0x5A)
          || ($0 >= 0x61 && $0 <= 0x7A) || $0 == 0x5F || $0 == 0x2D
      }
  }

  /// What a node does for an embed.
  public enum Slot: Equatable, Sendable {
    /// Not an embed's content node (no slot, or a HOST box): rendered as usual.
    case none
    /// The node resolves and renders embed `embedId`.
    case content(embedId: String)
    /// The inactive format branch of a `HOST` container (or a malformed slot): renders nothing.
    case hidden
  }

  /// The slot of an `HTML` node with `mcp_app_slot` `embedId` / `role`.
  public static func slot(embedId: String, role: Int32) -> Slot {
    guard !embedId.isEmpty else { return .none }
    switch role {
    case roleSole, roleHtmlContent: return .content(embedId: embedId)
    case roleAetherContent: return .hidden
    default: return .none
    }
  }

  /// The slot of `node` (`HTML`), read through its generated `mcp_app_slot` accessors.
  public static func slot(of node: UpbNode, vp: Int64) -> Slot {
    guard node.hasMcpAppSlot(vp: vp) else { return .none }
    return slot(embedId: node.mcpAppSlotEmbedId(vp: vp), role: node.mcpAppSlotRole(vp: vp))
  }

  /// The slot of a `LAZY_VIEW` node with `mcp_app_slot` `embedId` / `role` (native `.pb` embeds).
  public static func lazySlot(embedId: String, role: Int32) -> Slot {
    switch role {
    case roleHtmlContent:
      return .hidden
    case roleSole, roleAetherContent:
      return isValidEmbedId(embedId) ? .content(embedId: embedId) : .hidden
    default:
      return .none
    }
  }

  /// The native `.pb` slot of `node` (`LAZY_VIEW`), read through its generated `mcp_app_slot` accessors.
  public static func lazySlot(of node: UpbNode, vp: Int64) -> Slot {
    guard node.isValid, node.hasMcpAppSlot(vp: vp) else { return .none }
    return lazySlot(embedId: node.mcpAppSlotEmbedId(vp: vp), role: node.mcpAppSlotRole(vp: vp))
  }

  // MARK: - Core buffers (cursor format of `core/src/mcp_apps.rs`)

  /// One embed of the screen (`AetherHostState.mcpAppEmbeds()`).
  public struct Embed: Hashable, Sendable {
    public var id: String
    public var server: String
    /// `"inline"`, `"pip"` or `"fullscreen"`.
    public var displayMode: String

    public init(id: String, server: String = "", displayMode: String = "inline") {
      self.id = id
      self.server = server
      self.displayMode = displayMode
    }
  }

  /// One queued `Aether.mcpApp.*` JSON-RPC request/notification drained from a guest `StateStore`.
  public struct GuestRequest: Hashable, Sendable {
    public var callbackId: String
    public var message: String

    public init(callbackId: String, message: String) {
      self.callbackId = callbackId
      self.message = message
    }
  }

  /// A checked resolution (`mcpAppValidateResolution*`): what the slot mounts, or why not.
  public struct Resolution: Hashable, Sendable {
    public var ok: Bool
    public var format: String = "html"
    public var url: String = ""
    public var html: String = ""
    public var pbBytes: Data = Data()
    /// `; `-separated Permissions-Policy names; empty unless trusted.
    public var allow: String = ""
    public var trusted: Bool = false
    public var prefersBorder: Bool = false
    public var connectDomains: [String] = []
    public var error: String = ""
    public var kind: String = ""
  }

  /// What to do with one message from an app (`mcpAppHandleMessageEncoded`).
  public struct BridgeOutcome: Hashable, Sendable {
    /// The JSON-RPC message to post back; empty for none.
    public var reply: String = ""
    /// The actions to dispatch, in order, each with `$event` bound in its `rowScope`.
    public var actions: [ClientAction] = []
    /// For `tools/call`: the request id (JSON) to complete once `actions` ran; empty otherwise.
    public var toolCallId: String = ""
    /// The `$event` of `actions` (JSON), for `mcpAppCompleteToolCall`.
    public var event: String = ""
    /// The height the app asked for, in points; nil for none.
    public var height: Double? = nil
    /// An http(s) URL to open in the system browser; empty for none.
    public var openUrl: String = ""
    /// The app just finished its handshake: post the pending notifications.
    public var becameReady: Bool = false
  }

  /// Decodes `mcpAppEmbeds()`. A malformed buffer decodes to the embeds read before the fault.
  public static func decodeEmbeds(_ data: Data) -> [Embed] {
    guard !data.isEmpty else { return [] }
    var c = UpbBinaryCursor(data)
    let count = c.count()
    var out: [Embed] = []
    out.reserveCapacity(count)
    for _ in 0..<count {
      let id = c.str()
      let server = c.str()
      let displayMode = c.str()
      if c.isMalformed { break }
      out.append(Embed(id: id, server: server, displayMode: displayMode))
    }
    return out
  }

  /// Decodes `mcpAppActions(id:trigger:eventJson:)`. A malformed buffer decodes to the actions
  /// read before the fault.
  public static func decodeActions(_ data: Data) -> [ClientAction] {
    guard !data.isEmpty else { return [] }
    var c = UpbBinaryCursor(data)
    return readActions(&c)
  }

  private static func readActions(_ c: inout UpbBinaryCursor) -> [ClientAction] {
    let count = c.count()
    var out: [ClientAction] = []
    out.reserveCapacity(count)
    for _ in 0..<count {
      let action = ClientAction(cursor: &c)
      if c.isMalformed { break }
      out.append(action)
    }
    return out
  }

  /// Decodes `mcpAppValidateResolution(...)`; a malformed buffer is a `resolve` failure.
  public static func decodeResolution(_ data: Data) -> Resolution {
    var c = UpbBinaryCursor(data)
    let r = Resolution(
      ok: c.bool(), url: c.str(), html: c.str(), allow: c.str(), error: c.str(), kind: c.str())
    if c.isMalformed {
      return Resolution(ok: false, error: "The resolution could not be read.", kind: "resolve")
    }
    return r
  }

  /// Decodes `mcpAppValidateResolutionWithAccept(...)`; a malformed buffer is a `resolve` failure.
  public static func decodeResolutionWithAccept(_ data: Data) -> Resolution {
    var c = UpbBinaryCursor(data)
    let r = Resolution(
      ok: c.bool(), format: c.str(), url: c.str(), html: c.str(), pbBytes: c.data(),
      allow: c.str(), trusted: c.bool(), prefersBorder: c.bool(),
      connectDomains: c.list { $0.str() }, error: c.str(), kind: c.str())
    if c.isMalformed {
      return Resolution(ok: false, error: "The resolution could not be read.", kind: "resolve")
    }
    return r
  }

  /// Decodes `StateStore.mcpAppDrainGuestRequests()`.
  public static func decodeGuestRequests(_ data: Data) -> [GuestRequest] {
    guard !data.isEmpty else { return [] }
    var c = UpbBinaryCursor(data)
    let count = c.count()
    var out: [GuestRequest] = []
    out.reserveCapacity(count)
    for _ in 0..<count {
      let callbackId = c.str()
      let message = c.str()
      if c.isMalformed { break }
      out.append(GuestRequest(callbackId: callbackId, message: message))
    }
    return out
  }

  /// Turns an `mcpAppAccept` token (`"aether,html"`, `"aether"`, `"html"`) into a JSON string array.
  static func acceptJsonArray(_ accept: String) -> String {
    let items = accept.split(separator: ",").map {
      $0.trimmingCharacters(in: .whitespacesAndNewlines)
    }.filter { !$0.isEmpty }
    let effective = items.isEmpty ? ["html"] : items
    guard let data = try? JSONSerialization.data(withJSONObject: effective),
      let text = String(data: data, encoding: .utf8)
    else { return "[\"html\"]" }
    return text
  }

  /// Decodes `mcpAppHandleMessageEncoded(...)`; a malformed buffer does nothing.
  public static func decodeBridgeOutcome(_ data: Data) -> BridgeOutcome {
    guard !data.isEmpty else { return BridgeOutcome() }
    var c = UpbBinaryCursor(data)
    var out = BridgeOutcome()
    out.reply = c.str()
    out.actions = readActions(&c)
    out.toolCallId = c.str()
    out.event = c.str()
    let height = c.f64()
    out.height = height.isFinite && height >= 0 ? height : nil
    out.openUrl = c.str()
    out.becameReady = c.bool()
    return c.isMalformed ? BridgeOutcome() : out
  }

  /// Decodes `mcpAppPendingNotifications(...)`: the messages to post, in order.
  public static func decodeMessages(_ data: Data) -> [String] {
    guard !data.isEmpty else { return [] }
    var c = UpbBinaryCursor(data)
    let count = c.count()
    var out: [String] = []
    out.reserveCapacity(count)
    for _ in 0..<count {
      let message = c.str()
      if c.isMalformed { break }
      out.append(message)
    }
    return out
  }

  // MARK: - Scripts

  /// `json` re-serialized as a JavaScript literal: parsed and written again (so nothing but data
  /// reaches the page), with U+2028 / U+2029 escaped (older engines end a line there). Nil when it
  /// is not JSON.
  static func jsonLiteral(_ json: String) -> String? {
    guard let data = json.data(using: .utf8),
      let value = try? JSONSerialization.jsonObject(with: data, options: [.fragmentsAllowed])
    else { return nil }
    return jsonLiteral(value: value)
  }

  private static func jsonLiteral(value: Any) -> String? {
    guard JSONSerialization.isValidJSONObject([value]),
      let out = try? JSONSerialization.data(withJSONObject: value, options: [.fragmentsAllowed]),
      let text = String(data: out, encoding: .utf8)
    else { return nil }
    return text.replacingOccurrences(of: "\u{2028}", with: "\\u2028")
      .replacingOccurrences(of: "\u{2029}", with: "\\u2029")
  }

  /// The script that hands host `message` (a JSON-RPC message, JSON) to the app: a `message` event
  /// on `window` whose `data` is the parsed value and whose `source` is `window.parent` (the window
  /// itself, in a top-level document). Nil when `message` is not JSON.
  public static func deliverScript(_ message: String) -> String? {
    guard let literal = jsonLiteral(message) else { return nil }
    return
      "window.dispatchEvent(new MessageEvent('message',{data:\(literal),source:window.parent}));"
  }

  /// The document-start shim of one document: routes the app's JSON-RPC
  /// `window.parent.postMessage(msg, '*')` (a top-level document is its own parent, so this is
  /// `window.postMessage`) to the script message handler as `{t: token, m: <JSON text>}`; any
  /// other message keeps the native behaviour, so the page's own `postMessage` traffic still works.
  /// Without `allowsGeolocation` the page sees no `navigator.geolocation` (WebKit has no per-page
  /// geolocation decision to make instead).
  public static func shimScript(token: String, allowsGeolocation: Bool) -> String {
    let handler = jsonLiteral(value: messageHandlerName) ?? "\"\""
    let tokenLiteral = jsonLiteral(value: token) ?? "\"\""
    let geolocation =
      allowsGeolocation
      ? ""
      : """
      try{Object.defineProperty(Navigator.prototype,'geolocation',{get:function(){return undefined;},configurable:false});}catch(e){}
      """
    return """
      (function(){'use strict';
      var w=window,m=w.webkit&&w.webkit.messageHandlers,h=m&&m[\(handler)];
      if(!h)return;
      try{Object.defineProperty(w,'__AE_MCP_NATIVE_HOST__',{value:true,writable:false,configurable:false});}catch(e){w.__AE_MCP_NATIVE_HOST__=true;}
      var t=\(tokenLiteral),n=w.postMessage.bind(w);
      var p=function(message,targetOrigin,transfer){
      if(message&&typeof message==='object'&&message.jsonrpc==='2.0'){
      var s;try{s=JSON.stringify(message);}catch(e){return;}
      if(typeof s==='string')h.postMessage({t:t,m:s});return;}
      return transfer===undefined?n(message,targetOrigin):n(message,targetOrigin,transfer);};
      try{Object.defineProperty(w,'postMessage',{value:p,writable:false,configurable:false});}catch(e){w.postMessage=p;}
      \(geolocation)
      })();
      """
  }

  /// The JSON-RPC `method` of `message`, or nil.
  static func method(of message: String) -> String? {
    guard let data = message.data(using: .utf8),
      let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
    else { return nil }
    return object["method"] as? String
  }

  /// `fields` as a JSON object string (a lifecycle action's `$event`).
  static func eventJson(_ fields: [String: String]) -> String {
    guard let data = try? JSONSerialization.data(withJSONObject: fields, options: [.sortedKeys]),
      let text = String(data: data, encoding: .utf8)
    else { return "{}" }
    return text
  }

  // MARK: - Environment

  /// `"dark"` or `"light"`: the core's active color scheme, as `ui/initialize` reports it.
  static func currentTheme() -> String {
    upbColorSchemeIsDark() ? "dark" : "light"
  }

  /// The URL the screen of `stateStore` was loaded from: its active route resolved like a route
  /// fetch, or the app's base URL. The resolver URL and a relative resolved `url` are relative to
  /// it.
  static func baseUrl(stateStore: StateStore) -> String {
    let trustRoute = RouteTrustRegistry.shared.trust(for: stateStore).currentRoute
    let route =
      (!trustRoute.isEmpty ? trustRoute : nil)
      ?? [
        "_aether_active_route", "sys.active_route", "sys.initial_route",
      ].lazy.compactMap { stateStore.getState(key: $0) }.first { !$0.isEmpty }
    if let route, let url = RuntimeEnv.shared.resolveRoute(route) {
      return url.absoluteString
    }
    return RuntimeEnv.shared.baseURL.absoluteString
  }

  /// Sends a resolver request. `McpAppSession` takes one so tests can replace the network.
  public typealias Fetch = @Sendable (URLRequest) async throws -> (Data, URLResponse)

  /// The network, through the session the app's own requests use.
  static func networkFetch(_ request: URLRequest) async throws -> (Data, URLResponse) {
    try await RuntimeEnv.shared.defaultURLSession.data(for: request)
  }

  /// Session used to fetch guest `.pb` payloads and assets when no custom test `fetch` is injected:
  /// trusted payloads share the host session, while untrusted payloads use the cookieless
  /// `untrustedRouteSession` so ambient `URLSession.shared` cookies never leak.
  static func pbFetchSession(trusted: Bool) -> URLSession {
    trusted ? RuntimeEnv.shared.defaultURLSession : untrustedRouteSession
  }

  /// Whether `url` is an http(s) URL this client loads: `https:`, and `http:` in dev mode, as
  /// `WebViewCoordinator.isNavigationAllowed` decides for other web views.
  static func isLoadableHttpUrl(_ url: URL) -> Bool {
    switch url.scheme?.lowercased() {
    case "https": return true
    case "http": return RuntimeEnv.shared.isDevMode
    default: return false
    }
  }

  /// Whether a subframe of an embed may navigate to `url`: a loadable http(s) URL, `about:blank`
  /// or `about:srcdoc`.
  static func isSubframeNavigationAllowed(_ url: URL) -> Bool {
    let s = url.absoluteString
    return s == "about:blank" || s == "about:srcdoc" || isLoadableHttpUrl(url)
  }

  /// `scheme://host[:port]` of an http(s) `url`, lowercased; nil otherwise.
  static func origin(of url: URL) -> String? {
    guard let scheme = url.scheme?.lowercased(), scheme == "https" || scheme == "http",
      let host = url.host?.lowercased(), !host.isEmpty
    else { return nil }
    let defaultPort = scheme == "https" ? 443 : 80
    let port = url.port ?? defaultPort
    return port == defaultPort ? "\(scheme)://\(host)" : "\(scheme)://\(host):\(port)"
  }

  /// The permission decision for a page's camera / microphone request: granted only from the main
  /// frame and only for what the (trusted) embed's `allow` list names.
  static func mediaCaptureDecision(
    type: WKMediaCaptureType, allow: Set<String>, isMainFrame: Bool
  ) -> WKPermissionDecision {
    guard isMainFrame else { return .deny }
    switch type {
    case .camera: return allow.contains("camera") ? .grant : .deny
    case .microphone: return allow.contains("microphone") ? .grant : .deny
    case .cameraAndMicrophone:
      return allow.contains("camera") && allow.contains("microphone") ? .grant : .deny
    @unknown default: return .deny
    }
  }

  /// The `allow` value of a resolution as a set of Permissions-Policy names.
  static func allowSet(_ allow: String) -> Set<String> {
    Set(
      allow.split(separator: ";").map { $0.trimmingCharacters(in: .whitespaces) }.filter {
        !$0.isEmpty
      })
  }

  // MARK: - Views

  /// Whether `node` carries an authored border of its own (so `prefersBorder` does not double-stroke).
  static func hasExplicitBorder(
    node: UpbNode, vp: Int64, viewportState: AetherHostState?
  ) -> Bool {
    guard node.isValid else { return false }
    if node.borderVal(vp: vp, viewportState: viewportState) != nil { return true }
    if node.borderSidesVal(vp: vp, viewportState: viewportState) != nil { return true }
    return node.borderWidthCgFloat(vp: vp, viewportState: viewportState) > 0
  }

  /// The view of an `HTML` `node` when it takes part in an embed, or nil for every other node.
  static func view(for node: UpbNode, context: SwiftUIComponentContext) -> AnyView? {
    let vp = context.vp
    switch slot(of: node, vp: vp) {
    case .none:
      return nil
    case .hidden:
      return AnyView(EmptyView())
    case .content(let embedId):
      let viewport = context.viewportState
      guard viewport.mcpAppHasEmbeds(),
        let embed = decodeEmbeds(viewport.mcpAppEmbeds()).first(where: { $0.id == embedId })
      else {
        RuntimeEnv.shared.logger.warning(
          "[Aether McpApp] The screen has no embed \(embedId, privacy: .public); its slot stays empty."
        )
        return AnyView(Color.clear.frame(height: placeholderHeight))
      }
      return AnyView(
        McpAppSlotView(
          embed: embed,
          hasExplicitBorder: hasExplicitBorder(node: node, vp: vp, viewportState: viewport),
          boundaryId: nearestErrorBoundaryId(vp: vp, node: node),
          suspenseId: nearestSuspenseId(vp: vp, node: node), context: context
        )
        .id(embedId))
    }
  }

  /// The view of a `LAZY_VIEW` `node` when it takes part in a native `.pb` embed, or nil otherwise.
  static func lazyView(for node: UpbNode, context: SwiftUIComponentContext) -> AnyView? {
    let vp = context.vp
    switch lazySlot(of: node, vp: vp) {
    case .none:
      return nil
    case .hidden:
      return AnyView(EmptyView())
    case .content(let embedId):
      let viewport = context.viewportState
      guard viewport.mcpAppHasEmbeds(),
        let embed = decodeEmbeds(viewport.mcpAppEmbeds()).first(where: { $0.id == embedId })
      else {
        RuntimeEnv.shared.logger.warning(
          "[Aether McpApp] The screen has no embed \(embedId, privacy: .public); its native slot stays empty."
        )
        return AnyView(Color.clear.frame(height: placeholderHeight))
      }
      return AnyView(
        McpAppAetherSlotView(
          embed: embed,
          hasExplicitBorder: hasExplicitBorder(node: node, vp: vp, viewportState: viewport),
          nodeHandle: node.handle,
          boundaryId: nearestErrorBoundaryId(vp: vp, node: node),
          suspenseId: nearestSuspenseId(vp: vp, node: node), context: context
        )
        .id(embedId))
    }
  }

  /// A web view for an embed, configured as the type docs describe, with `coordinator` as its
  /// navigation and UI delegate and the target of its shim's messages.
  @MainActor
  static func makeWebView(coordinator: McpAppWebCoordinator) -> WKWebView {
    let config = WKWebViewConfiguration()
    // Nothing shared with the app's web content or another embed, and nothing left behind.
    config.websiteDataStore = .nonPersistent()
    config.defaultWebpagePreferences.allowsContentJavaScript = true
    config.preferences.javaScriptCanOpenWindowsAutomatically = false
    #if canImport(UIKit)
      config.dataDetectorTypes = []
    #endif
    config.userContentController.add(
      McpAppMessageProxy(target: coordinator), name: messageHandlerName)
    let webView = WKWebView(frame: .zero, configuration: config)
    MediaPrewarm.shared.webViewCreated()
    webView.navigationDelegate = coordinator
    webView.uiDelegate = coordinator
    #if canImport(UIKit)
      webView.allowsLinkPreview = false
    #endif
    return webView
  }
}

// MARK: - Session

/// What the session drives: the embed's web view (`McpAppWebCoordinator`), or a test fake.
@MainActor
protocol McpAppFrame: AnyObject {
  /// Loads `url` as a new document; false when the client refuses to.
  func load(url: URL, allow: String) -> Bool
  /// Loads inline `html` as a new document with an opaque origin; false when it cannot.
  func load(html: String, allow: String) -> Bool
  /// Runs `script` in the current document.
  func evaluate(_ script: String)
  /// Replaces the document with an empty one and stops accepting its messages.
  func unload()
}

/// One embed's resolution, slot state, lifecycle actions and bridge (steps 1-3 and 6 of
/// `McpAppHost`), for one mounted slot. The web view reports to it; it never touches WebKit.
@MainActor
public final class McpAppSession: ObservableObject {
  public enum Status: Sendable {
    case idle
    case loading
    case ready
    case error
  }

  /// A failure with its contract kind (`resolve`, `format`, `policy`, `handshake`, `crashed`,
  /// `render`).
  struct Failure: Error, Equatable {
    let message: String
    let kind: String
  }

  private enum Answer {
    case body(String, status: Int32, fromHostFunction: Bool)
    case failed(Failure)
  }

  public let embed: McpAppHost.Embed
  /// The height of the web view, in points.
  @Published public private(set) var height: CGFloat = McpAppHost.placeholderHeight
  /// Whether the resolved resource requested a default 1pt frame border.
  @Published public private(set) var prefersBorder: Bool = false
  public private(set) var status: Status = .idle

  weak var frame: (any McpAppFrame)?

  private let viewportState: AetherHostState
  private let stateStore: StateStore
  private let trust: RouteTrust
  private let boundaryId: String?
  /// The nearest `SUSPENSE` the embed's first resolution holds pending (README §7 rule 4d).
  private let suspenseId: String?
  private let dispatch: @MainActor (ClientAction, String) -> Void
  private let fetch: McpAppHost.Fetch
  private let openURL: @MainActor (URL) -> Void
  private let handshakeTimeout: TimeInterval

  /// The URI of the current (or last) resolution.
  private var uri: String?
  /// Bumped by every resolution, failure and teardown; stale answers are dropped.
  private var generation = 0
  /// The document the frame shows (or is about to) belongs to this generation; nil for none.
  private var loadedGeneration: Int?
  /// The checked resolution of `loadedGeneration`.
  private var resolution: McpAppHost.Resolution?
  /// The resolution is waiting for a frame to load into.
  private var pendingLoad = false
  private var initialized = false
  private var ready = false
  private var attached = false
  private var resolveTask: Task<Void, Never>?
  private var handshakeTask: Task<Void, Never>?
  /// A resolution finished (or failed) once: later ones suspend nothing.
  private var settledOnce = false

  /// - Parameters:
  ///   - dispatch: runs one of the embed's actions under its action key, synchronously.
  ///   - fetch: sends the resolver request (after `Auth` attached what the app's requests carry).
  ///   - openURL: opens an http(s) URL in the system browser.
  nonisolated init(
    embed: McpAppHost.Embed,
    viewportState: AetherHostState,
    stateStore: StateStore,
    trust: RouteTrust,
    boundaryId: String?,
    suspenseId: String? = nil,
    dispatch: @escaping @MainActor (ClientAction, String) -> Void,
    fetch: @escaping McpAppHost.Fetch = { try await McpAppHost.networkFetch($0) },
    openURL: @escaping @MainActor (URL) -> Void = { PlatformShim.openURL($0) },
    handshakeTimeout: TimeInterval = McpAppHost.handshakeTimeout
  ) {
    self.embed = embed
    self.viewportState = viewportState
    self.stateStore = stateStore
    self.trust = trust
    self.boundaryId = boundaryId
    self.suspenseId = suspenseId
    self.dispatch = dispatch
    self.fetch = fetch
    self.openURL = openURL
    self.handshakeTimeout = handshakeTimeout
  }

  // MARK: Slot lifecycle

  /// The slot mounted: resolves from scratch.
  public func attach() {
    guard !attached else { return }
    attached = true
    status = .idle
    uri = nil
    sync()
  }

  /// The slot unmounted: tears the document down and drops anything in flight.
  public func dispose() {
    guard attached else { return }
    unload(teardown: true)
    generation += 1
    attached = false
    markSuspense(pending: false)
  }

  /// Re-resolves from scratch.
  public func retry() {
    guard attached else { return }
    status = .idle
    uri = nil
    sync()
  }

  /// Brings the embed up to date after a state change (or a theme change): re-resolves when its
  /// URI changed, else posts the notifications a ready app has not seen.
  public func sync() {
    guard attached else { return }
    let current = viewportState.mcpAppUri(id: embed.id, store: stateStore)
    // `idle` resolves even an absent URI, so a missing one is reported once; afterwards only a
    // change re-resolves.
    if status == .idle || current != uri {
      resolve(current)
      return
    }
    if ready { postPendingNotifications() }
  }

  // MARK: Frame callbacks

  /// A frame to load into appeared.
  func frameAttached(_ frame: any McpAppFrame) {
    self.frame = frame
    performPendingLoad()
  }

  /// The frame went away.
  func frameDetached(_ frame: any McpAppFrame) {
    if self.frame === frame { self.frame = nil }
  }

  /// The frame's current document finished loading (or failed to): starts the handshake clock.
  func documentDidFinish() {
    guard isLive, !initialized, handshakeTask == nil else { return }
    let gen = generation
    let nanoseconds = UInt64(max(0, handshakeTimeout) * 1_000_000_000)
    handshakeTask = Task { [weak self] in
      try? await Task.sleep(nanoseconds: nanoseconds)
      guard let self, !Task.isCancelled, gen == self.generation else { return }
      self.handshakeTask = nil
      guard !self.initialized else { return }
      self.fail(
        Failure(
          message: "The app did not send ui/initialize within \(Int(self.handshakeTimeout)) s.",
          kind: "handshake"),
        generation: gen)
    }
  }

  /// The page itself starts a new document (a same-origin navigation): the old one is torn down
  /// and the new one has to shake hands again.
  func pageWillNavigate() {
    guard isLive else { return }
    post(viewportState.mcpAppResetSession(id: embed.id))
    initialized = false
    ready = false
    handshakeTask?.cancel()
    handshakeTask = nil
  }

  /// The web content process went away.
  func processTerminated() {
    guard isLive else { return }
    fail(
      Failure(message: "The embed's web content process ended.", kind: "crashed"),
      generation: generation)
  }

  /// One message (JSON text) from the main frame of the frame's current document.
  func receive(_ message: String) {
    guard isLive else { return }
    let gen = generation
    let isInitialize = McpAppHost.method(of: message) == "ui/initialize"
    let outcome = McpAppHost.decodeBridgeOutcome(
      viewportState.mcpAppHandleMessageEncoded(
        id: embed.id, message: message, theme: McpAppHost.currentTheme(),
        clientVersion: McpAppHost.clientVersion))
    if isInitialize && !outcome.reply.isEmpty {
      initialized = true
      handshakeTask?.cancel()
      handshakeTask = nil
    }
    post(outcome.reply)
    for (i, action) in outcome.actions.enumerated() {
      dispatch(action, "mcp:\(embed.id):\(action.trigger):\(i)")
      // An action may have moved the embed on (a new URI, a teardown).
      guard gen == generation else { return }
    }
    if !outcome.toolCallId.isEmpty {
      post(
        viewportState.mcpAppCompleteToolCall(
          id: embed.id, store: stateStore, toolCallId: outcome.toolCallId,
          eventJson: outcome.event))
    }
    if let h = outcome.height {
      height = min(max(CGFloat(h), 0), McpAppHost.maxHeight)
    }
    if !outcome.openUrl.isEmpty, let url = URL(string: outcome.openUrl),
      let scheme = url.scheme?.lowercased(), scheme == "https" || scheme == "http"
    {
      openURL(url)
    }
    if outcome.becameReady {
      ready = true
      postPendingNotifications()
    }
  }

  // MARK: Resolution

  /// Whether the frame's document is the one this session loaded and still speaks for the embed.
  private var isLive: Bool {
    attached && status == .ready && loadedGeneration == generation && !pendingLoad
  }

  private func resolve(_ uri: String) {
    unload(teardown: true)
    generation += 1
    let gen = generation
    self.uri = uri
    status = .loading
    writeSlotState("loading", format: "html", error: nil, kind: nil)
    if !settledOnce { markSuspense(pending: true) }
    guard uri.hasPrefix("ui://") else {
      fail(
        Failure(
          message: uri.isEmpty
            ? "The embed has no resource URI." : "Not a ui:// resource URI: \(uri)",
          kind: "resolve"),
        generation: gen)
      return
    }
    let rawAccept = viewportState.mcpAppAccept(id: embed.id)
    let accept = rawAccept.isEmpty ? "html" : rawAccept
    let handoff = McpAppHandoffCache.shared.consume(
      viewport: viewportState, embedId: embed.id, uri: uri)
    let baseUrl = McpAppHost.baseUrl(stateStore: stateStore)
    resolveTask = Task { [weak self] in
      guard let self else { return }
      if let handoff, handoff.ok, handoff.format == "html" {
        guard !Task.isCancelled, gen == self.generation else { return }
        self.resolveTask = nil
        self.load(handoff, generation: gen)
        return
      }
      let answer = await self.fetchResolution(uri: uri, baseUrl: baseUrl, accept: accept)
      guard !Task.isCancelled, gen == self.generation else { return }
      self.resolveTask = nil
      switch answer {
      case .failed(let failure):
        self.fail(failure, generation: gen)
      case .body(let body, let status, let fromHostFunction):
        let checked = McpAppHost.decodeResolutionWithAccept(
          mcpAppValidateResolutionWithAccept(
            body: body, status: status, baseUrl: baseUrl, fromHostFunction: fromHostFunction,
            accept: accept))
        if checked.ok {
          if checked.format == "aether" {
            // `auto` negotiated native `.pb`: hand the validated resolution to sibling
            // `McpAppAetherSlotView` so it mounts immediately without re-fetching.
            McpAppHandoffCache.shared.put(
              viewport: self.viewportState, embedId: self.embed.id, uri: uri, resolution: checked)
            self.markSuspense(pending: false)
            self.writeSlotState("loading", format: "aether", error: nil, kind: nil)
            return
          }
          self.load(checked, generation: gen)
        } else {
          self.fail(Failure(message: checked.error, kind: checked.kind), generation: gen)
        }
      }
    }
  }

  private func fetchResolution(uri: String, baseUrl: String, accept: String) async -> Answer {
    let registry = HostFunctionRegistry.shared
    let isTrusted = trust.isTrusted
    // A session app (another origin, opened in a developer host) never reaches the host's
    // functions, as `INVOKE_HOST_FUNCTION` never does.
    if trust.sessionOrigin == nil,
      registry.isCallable(McpAppHost.readResourceFunctionID, isTrusted: isTrusted)
    {
      let call = HostFunctionCall(
        functionID: McpAppHost.readResourceFunctionID, instanceID: embed.id,
        args: [
          "server": embed.server, "uri": uri, "accept": McpAppHost.acceptJsonArray(accept),
          "embedId": embed.id,
        ],
        payload: Data(), payloadType: "")
      // The handler may block on I/O: off the main actor.
      let data = await Task.detached { registry.invoke(call, isTrusted: isTrusted) }.value
      return .body(
        String(decoding: data ?? Data(), as: UTF8.self), status: 200, fromHostFunction: true)
    }
    let requestUrl = mcpAppResolveRequestUrlWithAccept(
      baseUrl: baseUrl, uri: uri, server: embed.server, accept: accept)
    guard !requestUrl.isEmpty, let url = URL(string: requestUrl) else {
      return .failed(
        Failure(message: "No resolver is available for this screen.", kind: "resolve"))
    }
    var request = URLRequest(url: url, timeoutInterval: 10)
    request.httpMethod = "GET"
    request.setValue("application/json", forHTTPHeaderField: "Accept")
    request.setValue(resolveAcceptLanguageHeader(), forHTTPHeaderField: "Accept-Language")
    let fetch = self.fetch
    do {
      // What the app's own route requests carry, and nothing more.
      let (data, response) = try await Self.send(request, trust: trust, fetch: fetch)
      let status = (response as? HTTPURLResponse)?.statusCode ?? 0
      return .body(
        String(decoding: data, as: UTF8.self), status: Int32(clamping: status),
        fromHostFunction: false)
    } catch {
      // The URL layer puts the whole URL in its message, so the detail stays private.
      RuntimeEnv.shared.logger.debug(
        "[Aether McpApp] resolver request failed: \(error.localizedDescription, privacy: .private)")
      return .failed(Failure(message: "The resolver could not be reached.", kind: "resolve"))
    }
  }

  /// `request` through `Auth` (off the main actor), sent with `fetch`.
  private nonisolated static func send(
    _ request: URLRequest, trust: RouteTrust, fetch: @escaping McpAppHost.Fetch
  ) async throws -> (Data, URLResponse) {
    try await Auth.shared.data(
      for: request, kind: .route, trust: trust, send: { try await fetch($0) })
  }

  private func load(_ checked: McpAppHost.Resolution, generation gen: Int) {
    resolution = checked
    loadedGeneration = gen
    prefersBorder = checked.prefersBorder
    pendingLoad = true
    status = .ready
    performPendingLoad()
    // The frame refused the document.
    guard gen == generation else { return }
    writeSlotState("ready", format: "html", error: nil, kind: nil)
    settledOnce = true
    markSuspense(pending: false)
    runLifecycleActions(trigger: "onLoad", event: ["format": "html"])
  }

  private func performPendingLoad() {
    guard pendingLoad, let frame, let r = resolution, loadedGeneration == generation else {
      return
    }
    pendingLoad = false
    initialized = false
    ready = false
    let loaded: Bool
    if !r.url.isEmpty {
      loaded = URL(string: r.url).map { frame.load(url: $0, allow: r.allow) } ?? false
    } else {
      loaded = frame.load(html: r.html, allow: r.allow)
    }
    if !loaded {
      fail(
        Failure(message: "This client does not load the embed URL.", kind: "policy"),
        generation: generation)
    }
  }

  private func fail(_ failure: Failure, generation gen: Int) {
    guard gen == generation, attached else { return }
    unload(teardown: true)
    generation += 1
    status = .error
    writeSlotState("error", format: "html", error: failure.message, kind: failure.kind)
    settledOnce = true
    markSuspense(pending: false)
    runLifecycleActions(
      trigger: "onError", event: ["error": failure.message, "kind": failure.kind])
    // The failed app's document goes: the embed keeps its reserved box.
    frame?.unload()
    if let boundaryId {
      markErrorBoundary(stateStore, id: boundaryId, errored: true)
    } else {
      RuntimeEnv.shared.logger.warning(
        "[Aether McpApp] Embed \(self.embed.id, privacy: .public) failed (\(failure.kind, privacy: .public)): \(failure.message, privacy: .private). Wrap it in an <ErrorBoundary> to show a fallback."
      )
    }
  }

  /// Stops talking to the current document, first posting it `ui/resource-teardown` when it was
  /// ready (and `teardown`), and drops anything in flight.
  private func unload(teardown: Bool) {
    let request = viewportState.mcpAppResetSession(id: embed.id)
    if teardown { post(request) }
    handshakeTask?.cancel()
    handshakeTask = nil
    resolveTask?.cancel()
    resolveTask = nil
    loadedGeneration = nil
    resolution = nil
    prefersBorder = false
    pendingLoad = false
    initialized = false
    ready = false
  }

  // MARK: Output

  /// Holds (`pending`) or settles this embed's hold on its `SUSPENSE`.
  private func markSuspense(pending: Bool) {
    guard let suspenseId else { return }
    let source = "mcp:\(viewportState.getRawPointerOrZero()):\(embed.id)"
    if pending {
      suspendSuspense(stateStore, suspenseId: suspenseId, sourceId: source)
    } else {
      settleSuspense(stateStore, sourceId: source)
    }
  }

  private func runLifecycleActions(trigger: String, event: [String: String]) {
    let actions = McpAppHost.decodeActions(
      viewportState.mcpAppActions(
        id: embed.id, trigger: trigger, eventJson: McpAppHost.eventJson(event)))
    for (i, action) in actions.enumerated() {
      dispatch(action, "mcp:\(embed.id):\(trigger):\(i)")
    }
  }

  private func postPendingNotifications() {
    let messages = McpAppHost.decodeMessages(
      viewportState.mcpAppPendingNotifications(
        id: embed.id, store: stateStore, theme: McpAppHost.currentTheme()))
    for message in messages { post(message) }
  }

  private func post(_ message: String) {
    guard !message.isEmpty, let frame, let script = McpAppHost.deliverScript(message) else {
      return
    }
    frame.evaluate(script)
  }

  /// Writes the slot state in one batch; a nil `error` / `kind` clears the key.
  private func writeSlotState(_ status: String, format: String, error: String?, kind: String?) {
    let prefix = McpAppHost.statePrefix + embed.id + "."
    stateStore.beginBatch()
    stateStore.setState(key: prefix + "status", value: status)
    stateStore.setState(key: prefix + "format", value: format)
    for (key, value) in [("error", error), ("kind", kind)] {
      if let value {
        stateStore.setState(key: prefix + key, value: value)
      } else {
        stateStore.removeState(key: prefix + key)
      }
    }
    stateStore.commitBatch()
  }
}

// MARK: - Web view

/// Forwards the shim's messages without the user content controller retaining the coordinator.
@MainActor
final class McpAppMessageProxy: NSObject, WKScriptMessageHandler {
  weak var target: McpAppWebCoordinator?

  init(target: McpAppWebCoordinator) {
    self.target = target
    super.init()
  }

  func userContentController(
    _ userContentController: WKUserContentController, didReceive message: WKScriptMessage
  ) {
    target?.didReceive(message)
  }
}

/// An embed's `WKWebView` side (steps 4-5 of `McpAppHost`): loads what the session resolved,
/// keeps navigation on the resolved origin, decides permissions, and passes the session the
/// messages of the current document only.
@MainActor
final class McpAppWebCoordinator: NSObject, WKNavigationDelegate, WKUIDelegate,
  McpAppFrame
{
  let session: McpAppSession
  private(set) weak var webView: WKWebView?
  /// The current document's shim token; empty while no document may speak.
  private(set) var token = ""
  /// The trusted embed's permissions.
  private(set) var allow: Set<String> = []
  /// The origin of the loaded URL; nil for inline HTML (an opaque document).
  private(set) var origin: String?
  /// A load this coordinator started is in flight (until it commits): its redirects are allowed.
  private var hostLoadInFlight = false

  nonisolated init(session: McpAppSession) {
    self.session = session
    super.init()
  }

  func attach(_ webView: WKWebView) {
    self.webView = webView
    session.frameAttached(self)
  }

  func detach() {
    token = ""
    if let webView {
      webView.stopLoading()
      webView.configuration.userContentController.removeAllUserScripts()
      webView.configuration.userContentController.removeScriptMessageHandler(
        forName: McpAppHost.messageHandlerName)
    }
    session.frameDetached(self)
  }

  // MARK: McpAppFrame

  func load(url: URL, allow: String) -> Bool {
    guard let webView, McpAppHost.isLoadableHttpUrl(url) else { return false }
    newDocument(allow: allow)
    origin = McpAppHost.origin(of: url)
    hostLoadInFlight = true
    webView.load(URLRequest(url: url))
    return true
  }

  func load(html: String, allow: String) -> Bool {
    guard let webView else { return false }
    newDocument(allow: allow)
    origin = nil
    hostLoadInFlight = true
    // No base URL: an opaque `about:blank` document, like a sandboxed `srcdoc`.
    webView.loadHTMLString(html, baseURL: nil)
    return true
  }

  func evaluate(_ script: String) {
    webView?.evaluateJavaScript(script, completionHandler: nil)
  }

  func unload() {
    token = ""
    allow = []
    origin = nil
    guard let webView else { return }
    webView.configuration.userContentController.removeAllUserScripts()
    hostLoadInFlight = true
    webView.loadHTMLString("", baseURL: nil)
  }

  /// A new document is about to load: a new token, and the shim that carries it.
  private func newDocument(allow: String) {
    self.allow = McpAppHost.allowSet(allow)
    rotateToken()
  }

  private func rotateToken() {
    token = UUID().uuidString
    guard let controller = webView?.configuration.userContentController else { return }
    controller.removeAllUserScripts()
    controller.addUserScript(
      WKUserScript(
        source: McpAppHost.shimScript(
          token: token, allowsGeolocation: allow.contains("geolocation")),
        injectionTime: .atDocumentStart, forMainFrameOnly: true))
  }

  /// A shim message: accepted only from the main frame of this web view's current document.
  func didReceive(_ message: WKScriptMessage) {
    guard message.frameInfo.isMainFrame, message.webView === webView else { return }
    accept(body: message.body)
  }

  /// The token check of `didReceive(_:)`.
  func accept(body: Any) {
    guard !token.isEmpty, let body = body as? [String: Any], body["t"] as? String == token,
      let text = body["m"] as? String
    else { return }
    session.receive(text)
  }

  // MARK: Navigation

  /// The policy of a navigation of `isMainFrame` (nil `isMainFrame`: a new window) to `url`.
  func policy(url: URL?, isMainFrame: Bool?, linkActivated: Bool) -> WKNavigationActionPolicy {
    guard let url, let isMainFrame else {
      // `window.open` / `target=_blank`: no popups, as a frame without `allow-popups`.
      return .cancel
    }
    if !isMainFrame {
      return McpAppHost.isSubframeNavigationAllowed(url) ? .allow : .cancel
    }
    if hostLoadInFlight {
      // This coordinator's own load, or one of its redirects.
      if url.absoluteString == "about:blank" { return .allow }
      guard McpAppHost.isLoadableHttpUrl(url), origin != nil else { return .cancel }
      origin = McpAppHost.origin(of: url)
      return .allow
    }
    if let current = webView?.url, url.fragment != nil,
      Self.withoutFragment(url) == Self.withoutFragment(current)
    {
      // Same document.
      return .allow
    }
    if let origin, McpAppHost.isLoadableHttpUrl(url),
      McpAppHost.origin(of: url) == origin
    {
      // A new document of the app's own origin.
      session.pageWillNavigate()
      rotateToken()
      return .allow
    }
    if linkActivated, McpAppHost.isLoadableHttpUrl(url) {
      PlatformShim.openURL(url)
    }
    return .cancel
  }

  private static func withoutFragment(_ url: URL) -> String {
    let s = url.absoluteString
    return s.firstIndex(of: "#").map { String(s[..<$0]) } ?? s
  }

  func webView(
    _ webView: WKWebView, decidePolicyFor navigationAction: WKNavigationAction,
    decisionHandler: @escaping @MainActor @Sendable (WKNavigationActionPolicy) -> Void
  ) {
    decisionHandler(
      policy(
        url: navigationAction.request.url, isMainFrame: navigationAction.targetFrame?.isMainFrame,
        linkActivated: navigationAction.navigationType == .linkActivated))
  }

  func webView(_ webView: WKWebView, didCommit navigation: WKNavigation!) {
    hostLoadInFlight = false
  }

  func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
    hostLoadInFlight = false
    session.documentDidFinish()
  }

  func webView(
    _ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!,
    withError error: Error
  ) {
    if (error as NSError).code == NSURLErrorCancelled { return }
    hostLoadInFlight = false
    // Like a frame's `load` event on an error page: the handshake clock decides.
    session.documentDidFinish()
  }

  func webView(
    _ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error
  ) {
    if (error as NSError).code == NSURLErrorCancelled { return }
    session.documentDidFinish()
  }

  func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
    token = ""
    session.processTerminated()
  }

  // MARK: UI

  func webView(
    _ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration,
    for navigationAction: WKNavigationAction, windowFeatures: WKWindowFeatures
  ) -> WKWebView? {
    nil
  }

  func webView(
    _ webView: WKWebView, requestMediaCapturePermissionFor origin: WKSecurityOrigin,
    initiatedByFrame frame: WKFrameInfo, type: WKMediaCaptureType,
    decisionHandler: @escaping @MainActor @Sendable (WKPermissionDecision) -> Void
  ) {
    decisionHandler(
      McpAppHost.mediaCaptureDecision(
        type: type, allow: allow, isMainFrame: frame.isMainFrame))
  }
}

#if canImport(UIKit)
  /// The `WKWebView` of one embed slot.
  struct McpAppWebView: UIViewRepresentable {
    let session: McpAppSession

    func makeCoordinator() -> McpAppWebCoordinator {
      McpAppWebCoordinator(session: session)
    }

    func makeUIView(context: Context) -> WKWebView {
      let webView = McpAppHost.makeWebView(coordinator: context.coordinator)
      context.coordinator.attach(webView)
      return webView
    }

    func updateUIView(_ uiView: WKWebView, context: Context) {}

    static func dismantleUIView(_ uiView: WKWebView, coordinator: McpAppWebCoordinator) {
      coordinator.detach()
    }
  }
#elseif canImport(AppKit)
  /// The `WKWebView` of one embed slot.
  struct McpAppWebView: NSViewRepresentable {
    let session: McpAppSession

    func makeCoordinator() -> McpAppWebCoordinator {
      McpAppWebCoordinator(session: session)
    }

    func makeNSView(context: Context) -> WKWebView {
      let webView = McpAppHost.makeWebView(coordinator: context.coordinator)
      context.coordinator.attach(webView)
      return webView
    }

    func updateNSView(_ nsView: WKWebView, context: Context) {}

    static func dismantleNSView(_ nsView: WKWebView, coordinator: McpAppWebCoordinator) {
      coordinator.detach()
    }
  }
#endif

/// One mounted embed slot: its session for as long as it is mounted, and its web view at the
/// height the app asked for. Every drained state batch, and a theme change, syncs the session.
struct McpAppSlotView: View {
  @StateObject private var session: McpAppSession
  @Environment(\.colorScheme) private var colorScheme
  private let stateStore: StateStore
  private let hasExplicitBorder: Bool

  nonisolated init(
    embed: McpAppHost.Embed, hasExplicitBorder: Bool = false, boundaryId: String?,
    suspenseId: String? = nil, context: SwiftUIComponentContext
  ) {
    stateStore = context.stateStore
    self.hasExplicitBorder = hasExplicitBorder
    _session = StateObject(
      wrappedValue: McpAppSession(
        embed: embed, viewportState: context.viewportState, stateStore: context.stateStore,
        trust: context.resolvedTrust, boundaryId: boundaryId, suspenseId: suspenseId,
        dispatch: { action, key in
          LifecycleScopes.dispatchAction(
            action, key: key, stateStore: context.stateStore,
            navigationListener: context.navigationListener, layoutCache: context.layoutCache,
            namespace: context.activeNamespace, trust: context.resolvedTrust,
            scheduler: context.scheduler)
        }))
  }

  var body: some View {
    McpAppWebView(session: session)
      .frame(maxWidth: .infinity)
      .frame(height: session.height)
      .overlay {
        if session.prefersBorder && !hasExplicitBorder {
          RoundedRectangle(cornerRadius: 8)
            .stroke(Color.secondary.opacity(0.25), lineWidth: 1)
        }
      }
      .onAppear { session.attach() }
      .onDisappear { session.dispose() }
      .onReceive(StateChangeDrain.drain(for: stateStore).events) { _ in session.sync() }
      .task(id: colorScheme == .dark) { session.sync() }
  }
}

// MARK: - Bidirectional `auto` handoff & guest registry

/// One-shot resolution handoff between sibling `HTML_CONTENT` and `AETHER_CONTENT` slots of an
/// `auto` `<McpApp>` container so switching `mcp_apps.<id>.format` never double-fetches.
final class McpAppHandoffCache: @unchecked Sendable {
  static let shared = McpAppHandoffCache()

  private struct Key: Hashable {
    let viewportId: ObjectIdentifier
    let embedId: String
  }

  private struct Entry {
    let uri: String
    let resolution: McpAppHost.Resolution
  }

  private let lock = NSLock()
  private var entries: [Key: Entry] = [:]

  func put(
    viewport: AetherHostState, embedId: String, uri: String, resolution: McpAppHost.Resolution
  ) {
    lock.lock()
    defer { lock.unlock() }
    entries[Key(viewportId: ObjectIdentifier(viewport), embedId: embedId)] = Entry(
      uri: uri, resolution: resolution)
  }

  func consume(viewport: AetherHostState, embedId: String, uri: String) -> McpAppHost.Resolution? {
    lock.lock()
    defer { lock.unlock() }
    let key = Key(viewportId: ObjectIdentifier(viewport), embedId: embedId)
    guard let entry = entries.removeValue(forKey: key), entry.uri == uri else { return nil }
    return entry.resolution
  }
}

/// Metadata & callbacks registered for each live native `.pb` MCP App guest `StateStore`.
final class McpAppGuestHandle: @unchecked Sendable {
  let embedId: String
  let trusted: Bool
  let serverOrigin: String?
  let notifyOutbox: @Sendable () -> Void
  let onToolCall: @Sendable (String, String) -> Void
  let onOpenLink: @Sendable (String) -> Void

  init(
    embedId: String,
    trusted: Bool,
    serverOrigin: String?,
    notifyOutbox: @escaping @Sendable () -> Void,
    onToolCall: @escaping @Sendable (String, String) -> Void,
    onOpenLink: @escaping @Sendable (String) -> Void
  ) {
    self.embedId = embedId
    self.trusted = trusted
    self.serverOrigin = serverOrigin
    self.notifyOutbox = notifyOutbox
    self.onToolCall = onToolCall
    self.onOpenLink = onOpenLink
  }
}

/// Maps active native `.pb` MCP App guest `StateStore` instances to their host bridge handles.
final class McpAppGuestRegistry: @unchecked Sendable {
  static let shared = McpAppGuestRegistry()

  private let lock = NSLock()
  private let entries = NSMapTable<StateStore, McpAppGuestHandle>.weakToStrongObjects()

  func register(_ handle: McpAppGuestHandle, for store: StateStore) {
    lock.lock()
    defer { lock.unlock() }
    entries.setObject(handle, forKey: store)
  }

  func unregister(_ store: StateStore) {
    lock.lock()
    defer { lock.unlock() }
    entries.removeObject(forKey: store)
  }

  func handle(for store: StateStore) -> McpAppGuestHandle? {
    lock.lock()
    defer { lock.unlock() }
    return entries.object(forKey: store)
  }

  func isGuest(_ store: StateStore) -> Bool {
    handle(for: store) != nil
  }

  func notifyOutbox(for store: StateStore) {
    handle(for: store)?.notifyOutbox()
  }

  func resolveUrl(_ urlStr: String, for store: StateStore?) -> URL? {
    let trimmed = urlStr.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !trimmed.isEmpty else { return nil }
    if let direct = URL(string: trimmed), let scheme = direct.scheme?.lowercased() {
      guard scheme == "http" || scheme == "https" else { return nil }
      return direct
    }
    if let store, let origin = handle(for: store)?.serverOrigin, let base = URL(string: origin) {
      return URL(string: trimmed, relativeTo: base)?.absoluteURL
    }
    return RuntimeEnv.shared.resolve(trimmed)
  }
}

// MARK: - Native `.pb` MCP App session & slot view

/// Host session for a native `.pb` (`application/vnd.aether.ui+protobuf`) MCP App embed: resolves
/// inline `blob` or bounded URL `.pb` payloads, mounts the guest screen inside an isolated
/// `(StateStore, AetherHostState, AotEngine)` sandbox, bridges `mcp.*` state & `Aether.mcpApp.*` /
/// `InvokeHostFunction("callTool")` in-process without a `WKWebView`, enforces `connectDomains`,
/// and never attaches guest `UIScreen.agent_tools` to host `Intents`.
@MainActor
public final class McpAppAetherSession: ObservableObject {
  private nonisolated(unsafe) static var guestSeqCounter: UInt64 = 0
  private nonisolated static let seqLock = NSLock()

  private nonisolated static func nextGuestSeq() -> UInt64 {
    seqLock.lock()
    defer { seqLock.unlock() }
    guestSeqCounter &+= 1
    return guestSeqCounter
  }

  public let embed: McpAppHost.Embed
  @Published public private(set) var status: McpAppSession.Status = .idle
  @Published public private(set) var prefersBorder: Bool = false
  @Published public private(set) var explicitHeight: CGFloat? = nil
  @Published public private(set) var guestRevision: UInt64 = 0
  @Published public private(set) var guestRedrawTrigger: UUID = UUID()

  public private(set) var guestStore: StateStore?
  public private(set) var guestViewport: AetherHostState?
  public private(set) var guestEngine: AotEngine?
  public private(set) var guestTrust: RouteTrust = .untrusted(route: "", allowedRpc: [])
  public private(set) var guestNamespace: String = ""
  public private(set) var guestScheduler: ActionScheduler?
  private(set) var guestNodeInvalidation: NodeInvalidationTracker?
  public private(set) var guestLayoutCache: LayoutCache?

  private let viewportState: AetherHostState
  private let stateStore: StateStore
  private let trust: RouteTrust
  private let parentLayoutCache: LayoutCache?
  private let nodeHandle: Int64
  private let boundaryId: String?
  private let suspenseId: String?
  private let dispatch: @MainActor (ClientAction, String) -> Void
  private let fetchOverride: McpAppHost.Fetch?
  private let openURL: @MainActor (URL) -> Void

  private var uri: String?
  private var generation = 0
  private var loadedGeneration: Int?
  private var attached = false
  private var settledOnce = false
  private var resolveTask: Task<Void, Never>?
  private var guestDrainCancellable: AnyCancellable?
  private var outboxDrainScheduled = false

  /// - Parameters:
  ///   - fetch: optional test override; nil uses `McpAppHost.networkFetch` for trusted resolver/host
  ///     calls and `McpAppHost.pbFetchSession(trusted: false)` for untrusted `.pb`/asset fetches.
  nonisolated init(
    embed: McpAppHost.Embed,
    viewportState: AetherHostState,
    stateStore: StateStore,
    trust: RouteTrust,
    layoutCache: LayoutCache? = nil,
    nodeHandle: Int64 = 0,
    boundaryId: String?,
    suspenseId: String? = nil,
    dispatch: @escaping @MainActor (ClientAction, String) -> Void,
    fetch: McpAppHost.Fetch? = nil,
    openURL: @escaping @MainActor (URL) -> Void = { PlatformShim.openURL($0) }
  ) {
    self.embed = embed
    self.viewportState = viewportState
    self.stateStore = stateStore
    self.trust = trust
    self.parentLayoutCache = layoutCache
    self.nodeHandle = nodeHandle
    self.boundaryId = boundaryId
    self.suspenseId = suspenseId
    self.dispatch = dispatch
    self.fetchOverride = fetch
    self.openURL = openURL
  }

  nonisolated static func effectiveFetch(
    trusted: Bool, override: McpAppHost.Fetch?
  ) -> McpAppHost.Fetch {
    if let override { return override }
    return { try await McpAppHost.pbFetchSession(trusted: trusted).data(for: $0) }
  }

  public func attach() {
    guard !attached else { return }
    attached = true
    status = .idle
    uri = nil
    sync()
  }

  public func dispose() {
    guard attached else { return }
    unloadGuest(teardown: true)
    generation += 1
    attached = false
    markSuspense(pending: false)
  }

  public func retry() {
    guard attached else { return }
    status = .idle
    uri = nil
    sync()
  }

  public func sync() {
    guard attached else { return }
    let current = viewportState.mcpAppUri(id: embed.id, store: stateStore)
    if status == .idle || current != uri {
      resolve(current)
      return
    }
    if status == .ready, let gStore = guestStore {
      let themeNow = McpAppHost.currentTheme()
      let changed = viewportState.mcpAppSyncGuestStore(
        id: embed.id, parentStore: stateStore, guestStore: gStore,
        theme: themeNow)
      var themeUpdated = false
      if gStore.getState(key: "sys.theme") != themeNow {
        gStore.beginBatch()
        gStore.setState(key: "sys.theme", value: themeNow)
        gStore.setState(key: "sys.is_dark", value: themeNow == "dark" ? "true" : "false")
        gStore.commitBatch()
        themeUpdated = true
      }
      if changed || themeUpdated {
        StateChangeDrain.drain(for: gStore).drainNow()
      }
    }
  }

  private func resolve(_ uri: String) {
    unloadGuest(teardown: true)
    generation += 1
    let gen = generation
    self.uri = uri
    status = .loading
    writeSlotState("loading", format: "aether", error: nil, kind: nil)
    if !settledOnce { markSuspense(pending: true) }
    guard uri.hasPrefix("ui://") else {
      fail(
        McpAppSession.Failure(
          message: uri.isEmpty
            ? "The embed has no resource URI." : "Not a ui:// resource URI: \(uri)",
          kind: "resolve"),
        generation: gen)
      return
    }
    let rawAccept = viewportState.mcpAppAccept(id: embed.id)
    let accept = rawAccept.isEmpty ? "aether,html" : rawAccept
    let handoff = McpAppHandoffCache.shared.consume(
      viewport: viewportState, embedId: embed.id, uri: uri)
    let baseUrl = McpAppHost.baseUrl(stateStore: stateStore)
    resolveTask = Task { [weak self] in
      guard let self else { return }
      let checked: McpAppHost.Resolution
      if let handoff {
        checked = handoff
      } else {
        let answer = await self.fetchResolution(uri: uri, baseUrl: baseUrl, accept: accept)
        guard !Task.isCancelled, gen == self.generation else { return }
        switch answer {
        case .failed(let failure):
          self.resolveTask = nil
          self.fail(failure, generation: gen)
          return
        case .body(let body, let code, let fromHost):
          checked = McpAppHost.decodeResolutionWithAccept(
            mcpAppValidateResolutionWithAccept(
              body: body, status: code, baseUrl: baseUrl, fromHostFunction: fromHost,
              accept: accept))
        }
      }
      guard !Task.isCancelled, gen == self.generation else { return }
      if !checked.ok {
        self.resolveTask = nil
        self.fail(
          McpAppSession.Failure(
            message: checked.error.isEmpty ? "The embed could not be resolved." : checked.error,
            kind: checked.kind.isEmpty ? "resolve" : checked.kind),
          generation: gen)
        return
      }
      if checked.format == "html" {
        self.resolveTask = nil
        McpAppHandoffCache.shared.put(
          viewport: self.viewportState, embedId: self.embed.id, uri: uri, resolution: checked)
        self.markSuspense(pending: false)
        self.writeSlotState("loading", format: "html", error: nil, kind: nil)
        return
      }
      await self.mountAetherGuest(checked, baseUrl: baseUrl, generation: gen)
    }
  }

  private enum ResolveAnswer {
    case body(String, status: Int32, fromHostFunction: Bool)
    case failed(McpAppSession.Failure)
  }

  private func fetchResolution(uri: String, baseUrl: String, accept: String) async -> ResolveAnswer
  {
    let registry = HostFunctionRegistry.shared
    let isTrusted = trust.isTrusted
    if trust.sessionOrigin == nil,
      registry.isCallable(McpAppHost.readResourceFunctionID, isTrusted: isTrusted)
    {
      let call = HostFunctionCall(
        functionID: McpAppHost.readResourceFunctionID, instanceID: embed.id,
        args: [
          "server": embed.server, "uri": uri, "accept": McpAppHost.acceptJsonArray(accept),
          "embedId": embed.id,
        ],
        payload: Data(), payloadType: "")
      let data = await Task.detached { registry.invoke(call, isTrusted: isTrusted) }.value
      return .body(
        String(decoding: data ?? Data(), as: UTF8.self), status: 200, fromHostFunction: true)
    }
    let requestUrl = mcpAppResolveRequestUrlWithAccept(
      baseUrl: baseUrl, uri: uri, server: embed.server, accept: accept)
    guard !requestUrl.isEmpty, let url = URL(string: requestUrl) else {
      return .failed(
        McpAppSession.Failure(
          message: "No resolver is available for this screen.", kind: "resolve"))
    }
    var request = URLRequest(url: url, timeoutInterval: 10)
    request.httpMethod = "GET"
    request.setValue("application/json", forHTTPHeaderField: "Accept")
    request.setValue(resolveAcceptLanguageHeader(), forHTTPHeaderField: "Accept-Language")
    let fetch = self.fetchOverride ?? { try await McpAppHost.networkFetch($0) }
    do {
      let (data, response) = try await Self.send(
        request, kind: .route, trust: trust, fetch: fetch)
      let code = (response as? HTTPURLResponse)?.statusCode ?? 0
      return .body(
        String(decoding: data, as: UTF8.self), status: Int32(clamping: code),
        fromHostFunction: false)
    } catch {
      RuntimeEnv.shared.logger.debug(
        "[Aether McpApp] resolver request failed: \(error.localizedDescription, privacy: .private)")
      return .failed(
        McpAppSession.Failure(message: "The resolver could not be reached.", kind: "resolve"))
    }
  }

  private nonisolated static func send(
    _ request: URLRequest, kind: ClientAuthRequestKind, trust: RouteTrust,
    fetch: @escaping McpAppHost.Fetch
  ) async throws -> (Data, URLResponse) {
    try await Auth.shared.data(
      for: request, kind: kind, trust: trust, send: { try await fetch($0) })
  }

  private func fetchPbBytes(url urlStr: String, baseUrl: String, trusted: Bool) async throws -> Data
  {
    let resolved: URL? = {
      if let direct = URL(string: urlStr), direct.scheme != nil { return direct }
      if let base = URL(string: baseUrl) {
        return URL(string: urlStr, relativeTo: base)?.absoluteURL
      }
      return RuntimeEnv.shared.resolve(urlStr)
    }()
    guard let url = resolved, McpAppHost.isLoadableHttpUrl(url) else {
      throw McpAppSession.Failure(
        message: "This client does not load the embed URL.", kind: "policy")
    }
    var request = URLRequest(url: url, timeoutInterval: 10)
    request.httpMethod = "GET"
    request.setValue(
      "application/vnd.aether.ui+protobuf, application/x-protobuf, application/octet-stream",
      forHTTPHeaderField: "Accept")
    request.setValue(resolveAcceptLanguageHeader(), forHTTPHeaderField: "Accept-Language")
    request.setValue("native", forHTTPHeaderField: "X-Aether-Client")
    for (name, value) in aetherNativeAssetHeaders() {
      request.setValue(value, forHTTPHeaderField: name)
    }
    let fetchFn = Self.effectiveFetch(trusted: trusted, override: self.fetchOverride)
    let (data, response): (Data, URLResponse)
    if trusted {
      (data, response) = try await Self.send(
        request, kind: .lazyView, trust: trust, fetch: fetchFn)
    } else {
      (data, response) = try await fetchFn(request)
    }
    let code = (response as? HTTPURLResponse)?.statusCode ?? 0
    guard (200..<300).contains(code), !data.isEmpty else {
      throw McpAppSession.Failure(
        message: "The embed .pb payload could not be loaded (HTTP \(code)).", kind: "resolve")
    }
    guard data.count <= McpAppHost.maxPbPayloadBytes else {
      throw McpAppSession.Failure(
        message: "The embed .pb payload exceeds \(McpAppHost.maxPbPayloadBytes) bytes.",
        kind: "resolve")
    }
    return data
  }

  private func mountAetherGuest(
    _ checked: McpAppHost.Resolution, baseUrl: String, generation gen: Int
  ) async {
    let assetScope = NativeAssetSessions.activeScope
    let pbBytes: Data
    do {
      let raw: Data
      if !checked.pbBytes.isEmpty {
        guard checked.pbBytes.count <= McpAppHost.maxPbPayloadBytes else {
          throw McpAppSession.Failure(
            message: "The embed .pb payload exceeds \(McpAppHost.maxPbPayloadBytes) bytes.",
            kind: "resolve")
        }
        raw = checked.pbBytes
      } else {
        raw = try await fetchPbBytes(url: checked.url, baseUrl: baseUrl, trusted: checked.trusted)
      }
      guard !Task.isCancelled, gen == self.generation else { return }
      let completed: Data
      if checked.trusted, let cache = parentLayoutCache {
        completed =
          aetheruxClientCompleteLayoutResponse(responseBytes: raw, layoutCache: cache)
          ?? raw
      } else {
        completed = raw
      }
      let fetchFn = Self.effectiveFetch(trusted: checked.trusted, override: self.fetchOverride)
      await NativeAssetFetcher.fetchMissing(for: completed, scope: assetScope) {
        try await fetchFn($0)
      }
      guard !Task.isCancelled, gen == self.generation else { return }
      pbBytes = completed
    } catch let failure as McpAppSession.Failure {
      guard !Task.isCancelled, gen == self.generation else { return }
      resolveTask = nil
      fail(failure, generation: gen)
      return
    } catch {
      guard !Task.isCancelled, gen == self.generation else { return }
      resolveTask = nil
      fail(
        McpAppSession.Failure(
          message: "The embed .pb payload could not be loaded.", kind: "resolve"),
        generation: gen)
      return
    }

    resolveTask = nil
    let guestNs = "mcp_app:\(embed.id):\(Self.nextGuestSeq())"
    let gStore = StateStore()
    let gViewport = AetherHostState()
    gViewport.setNativeAssetScope(scope: assetScope)
    gViewport.syncRepeaterWindow()
    if nodeHandle != 0 {
      _ = gViewport.inheritTextFrom(parent: viewportState, nodeHandle: nodeHandle)
    }
    let gTrust: RouteTrust =
      checked.trusted ? RouteTrust(isTrusted: true) : .untrusted(route: "", allowedRpc: [])
    let gLayoutCache: LayoutCache? = checked.trusted ? parentLayoutCache : nil
    let gRouter = Router()
    let gScheduler = ActionScheduler()
    let gInvalidation = NodeInvalidationTracker()
    let serverOrigin: String? = URL(string: checked.url).flatMap { McpAppHost.origin(of: $0) }

    RouteTrustRegistry.shared.register(gTrust, for: gStore)
    ViewportRegistry.shared.register(gViewport, for: gStore)
    RouterRegistry.shared.register(gRouter, for: gStore)
    let gEngine = getOrCreateAotEngine(for: gStore, layoutCache: gLayoutCache)

    let themeNow = McpAppHost.currentTheme()
    gStore.beginBatch()
    gStore.setState(key: "sys.platform", value: "ios")
    gStore.setState(key: "sys.theme", value: themeNow)
    gStore.setState(key: "sys.is_dark", value: themeNow == "dark" ? "true" : "false")
    for inheritedKey in ["sys.locale", "sys.deviceLocale", "sys.dir"] {
      if let val = stateStore.getState(key: inheritedKey), !val.isEmpty {
        gStore.setState(key: inheritedKey, value: val)
      }
    }
    gStore.commitBatch()

    viewportState.mcpAppInitGuestStore(
      id: embed.id, parentStore: stateStore, guestStore: gStore, guestNamespace: guestNs,
      theme: themeNow, trusted: checked.trusted, connectDomains: checked.connectDomains)

    let handle = McpAppGuestHandle(
      embedId: embed.id,
      trusted: checked.trusted,
      serverOrigin: serverOrigin,
      notifyOutbox: { [weak self] in
        Task { @MainActor [weak self] in
          self?.scheduleOutboxDrain()
        }
      },
      onToolCall: { [weak self] toolName, argumentsRaw in
        Task { @MainActor [weak self] in
          guard let self, self.loadedGeneration == gen else { return }
          self.forwardHostToolCall(name: toolName, argumentsRaw: argumentsRaw, generation: gen)
        }
      },
      onOpenLink: { [weak self] linkUrl in
        Task { @MainActor [weak self] in
          guard let self, self.loadedGeneration == gen else { return }
          self.forwardOpenLink(url: linkUrl, generation: gen)
        }
      }
    )
    McpAppGuestRegistry.shared.register(handle, for: gStore)

    do {
      try applyAetherLayout(bytes: pbBytes, viewportState: gViewport, stateStore: gStore)
      let subVp = gViewport.getRawPointerOrZero()
      guard subVp != 0, upbRoot(vp: subVp).isValid else {
        throw McpAppSession.Failure(message: "Invalid MCP App .pb screen.", kind: "render")
      }
    } catch {
      McpAppGuestRegistry.shared.unregister(gStore)
      RouteTrustRegistry.shared.unregister(gStore)
      ViewportRegistry.shared.unregister(gViewport, for: gStore)
      RouterRegistry.shared.unregister(gStore)
      removeAotEngine(for: gStore)
      let failure =
        (error as? McpAppSession.Failure)
        ?? McpAppSession.Failure(
          message: "Failed to apply MCP App .pb layout.", kind: "render")
      fail(failure, generation: gen)
      return
    }

    LfhCache.shared.syncNativeAssets()
    guestStore = gStore
    guestViewport = gViewport
    guestEngine = gEngine
    guestTrust = gTrust
    guestNamespace = guestNs
    guestScheduler = gScheduler
    guestNodeInvalidation = gInvalidation
    guestLayoutCache = gLayoutCache
    prefersBorder = checked.prefersBorder
    explicitHeight = nil
    loadedGeneration = gen
    status = .ready

    let derivBytes = gEngine.runStateDerivationAndFlush(viewportState: gViewport)
    dispatchGuestPluginCalls(
      derivBytes, engine: gEngine, store: gStore, trust: gTrust, layoutCache: gLayoutCache,
      namespace: guestNs, scheduler: gScheduler)
    _ = LifecycleScopes.settle(
      viewportState: gViewport, stateStore: gStore, navigationListener: nil,
      layoutCache: gLayoutCache, namespace: guestNs, trust: gTrust, scheduler: gScheduler)
    guard gen == generation else { return }

    let initialChanges = gStore.pollStateChanges()
    if !initialChanges.isEmpty {
      _ = gViewport.applyChangedKeysFast(initialChanges.map(\.key))
    }
    guestRevision = UInt64(bitPattern: c_upb_tree_revision(gViewport.getRawPointerOrZero()))

    guestDrainCancellable = StateChangeDrain.drain(for: gStore).events.sink { [weak self] event in
      self?.handleGuestDrainedChanges(event, generation: gen)
    }

    let mountResources = gStore.registeredResourceIdsToFetchOnMount()
    if !mountResources.isEmpty {
      fetchDeclarativeResources(resourceIds: mountResources, stateStore: gStore, trust: gTrust)
    }

    if let boundaryId {
      markErrorBoundary(stateStore, id: boundaryId, errored: false)
    }
    writeSlotState("ready", format: "aether", error: nil, kind: nil)
    settledOnce = true
    markSuspense(pending: false)
    runLifecycleActions(trigger: "onLoad", event: ["format": "aether"])
    guard gen == generation else { return }
    drainGuestOutboxNow(store: gStore, generation: gen)
  }

  private func handleGuestDrainedChanges(_ event: StateChangeDrain.Event, generation gen: Int) {
    guard gen == loadedGeneration, let gStore = guestStore, let gViewport = guestViewport,
      let gEngine = guestEngine, !event.changes.isEmpty
    else { return }
    var seen = Set<String>()
    var orderedKeys: [String] = []
    for change in event.changes where seen.insert(change.key).inserted {
      orderedKeys.append(change.key)
    }
    var changedHandles = gViewport.applyChangedKeysFast(orderedKeys)

    var ranDerivation = false
    if !event.isDerived && (!PerfFlags.optimizedUpdates || gViewport.hasStateDerivation) {
      let derivBytes = gEngine.runStateDerivationAndFlush(viewportState: gViewport)
      dispatchGuestPluginCalls(
        derivBytes, engine: gEngine, store: gStore, trust: guestTrust,
        layoutCache: guestLayoutCache, namespace: guestNamespace, scheduler: guestScheduler)
      ranDerivation = true
    }
    let scopesMoved = LifecycleScopes.settle(
      viewportState: gViewport, stateStore: gStore, navigationListener: nil,
      layoutCache: guestLayoutCache, namespace: guestNamespace, trust: guestTrust,
      scheduler: guestScheduler)
    if ranDerivation || scopesMoved {
      let derived = gStore.pollStateChanges()
      if !derived.isEmpty {
        if scopesMoved {
          var scopeKeys: [String] = []
          for change in derived where seen.insert(change.key).inserted {
            scopeKeys.append(change.key)
          }
          changedHandles += gViewport.applyChangedKeysFast(scopeKeys)
        }
        let drain = StateChangeDrain.drain(for: gStore)
        DispatchQueue.main.async { drain.publishDerived(derived) }
      }
    }
    if let tracker = guestNodeInvalidation {
      let vp = gViewport.getRawPointerOrZero()
      let targets = tracker.invalidationTargets(
        forHandles: changedHandles,
        phases: takeDirtyPhases(vp: vp, handles: changedHandles),
        viewportState: gViewport)
      tracker.requestRedraws(targets)
      if targets.needsCanvasRedraw
        || !tracker.invalidate(stateKeys: Set(orderedKeys), nodeIds: targets.nodeIds)
      {
        guestRedrawTrigger = UUID()
      }
    } else {
      guestRedrawTrigger = UUID()
    }
    guestRevision = UInt64(bitPattern: c_upb_tree_revision(gViewport.getRawPointerOrZero()))
    scheduleOutboxDrain()
  }

  private func dispatchGuestPluginCalls(
    _ serializedBytes: Data, engine: AotEngine, store: StateStore, trust: RouteTrust,
    layoutCache: LayoutCache?, namespace: String, scheduler: ActionScheduler?
  ) {
    guard !serializedBytes.isEmpty,
      let response = try? ClientScriptExecutionResponse(serializedBytes: serializedBytes)
    else { return }
    for call in response.pluginCalls {
      dispatchNativePluginCall(
        call: call, engine: engine, trust: trust, stateStore: store, navigationListener: nil,
        layoutCache: layoutCache, namespace: namespace, scheduler: scheduler)
    }
  }

  private func forwardHostToolCall(name: String, argumentsRaw: String, generation gen: Int) {
    let parsedArgs: Any = {
      if let data = argumentsRaw.data(using: .utf8),
        let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
      {
        return obj
      }
      return [String: Any]()
    }()
    let payload: [String: Any] = [
      "jsonrpc": "2.0",
      "id": "host_fn_\(Self.nextGuestSeq())",
      "method": "tools/call",
      "params": ["name": name, "arguments": parsedArgs],
    ]
    guard let data = try? JSONSerialization.data(withJSONObject: payload),
      let json = String(data: data, encoding: .utf8)
    else { return }
    processGuestMessage(callbackId: "", message: json, generation: gen, depth: 0)
  }

  private func forwardOpenLink(url: String, generation gen: Int) {
    let payload: [String: Any] = [
      "jsonrpc": "2.0",
      "id": "open_link_\(Self.nextGuestSeq())",
      "method": "ui/open-link",
      "params": ["url": url],
    ]
    guard let data = try? JSONSerialization.data(withJSONObject: payload),
      let json = String(data: data, encoding: .utf8)
    else { return }
    processGuestMessage(callbackId: "", message: json, generation: gen, depth: 0)
  }

  private func scheduleOutboxDrain() {
    guard !outboxDrainScheduled else { return }
    outboxDrainScheduled = true
    DispatchQueue.main.async { [weak self] in
      guard let self else { return }
      self.outboxDrainScheduled = false
      guard let gStore = self.guestStore, let gen = self.loadedGeneration else { return }
      self.drainGuestOutboxNow(store: gStore, generation: gen)
    }
  }

  public func drainGuestOutboxNow(store: StateStore, generation gen: Int?, depth: Int = 0) {
    guard depth < 16 else { return }
    let requests = McpAppHost.decodeGuestRequests(store.mcpAppDrainGuestRequests())
    guard !requests.isEmpty else { return }
    for req in requests {
      processGuestMessage(
        callbackId: req.callbackId, message: req.message, generation: gen, depth: depth)
      if let gen, gen != self.generation { return }
    }
  }

  private func processGuestMessage(
    callbackId: String, message: String, generation gen: Int?, depth: Int
  ) {
    let outcome = McpAppHost.decodeBridgeOutcome(
      viewportState.mcpAppHandleMessageEncoded(
        id: embed.id, message: message, theme: McpAppHost.currentTheme(),
        clientVersion: McpAppHost.clientVersion))
    for (i, action) in outcome.actions.enumerated() {
      dispatch(action, "mcp:\(embed.id):\(action.trigger):\(i)")
      if let gen, gen != self.generation { return }
    }
    let finalReply: String
    if !outcome.toolCallId.isEmpty {
      finalReply = viewportState.mcpAppCompleteToolCall(
        id: embed.id, store: stateStore, toolCallId: outcome.toolCallId, eventJson: outcome.event)
    } else {
      finalReply = outcome.reply
    }
    if let h = outcome.height {
      explicitHeight = min(max(CGFloat(h), 0), McpAppHost.maxHeight)
    }
    if !outcome.openUrl.isEmpty, let url = URL(string: outcome.openUrl),
      let scheme = url.scheme?.lowercased(), scheme == "https" || scheme == "http"
    {
      openURL(url)
    }
    guard let gen, gen == self.loadedGeneration, !callbackId.isEmpty, !finalReply.isEmpty,
      let gEngine = guestEngine, let gStore = guestStore
    else { return }
    let bytes = gEngine.mcpAppResolveGuestReply(callbackId: callbackId, replyJson: finalReply)
    dispatchGuestPluginCalls(
      bytes, engine: gEngine, store: gStore, trust: guestTrust, layoutCache: guestLayoutCache,
      namespace: guestNamespace, scheduler: guestScheduler)
    StateChangeDrain.drain(for: gStore).drainNow()
    drainGuestOutboxNow(store: gStore, generation: gen, depth: depth + 1)
  }

  private func fail(_ failure: McpAppSession.Failure, generation gen: Int) {
    guard gen == generation, attached else { return }
    unloadGuest(teardown: true)
    generation += 1
    status = .error
    writeSlotState("error", format: "aether", error: failure.message, kind: failure.kind)
    settledOnce = true
    markSuspense(pending: false)
    runLifecycleActions(
      trigger: "onError", event: ["error": failure.message, "kind": failure.kind])
    if let boundaryId {
      markErrorBoundary(stateStore, id: boundaryId, errored: true)
    } else {
      RuntimeEnv.shared.logger.warning(
        "[Aether McpApp] Native embed \(self.embed.id, privacy: .public) failed (\(failure.kind, privacy: .public)): \(failure.message, privacy: .private). Wrap it in an <ErrorBoundary> to show a fallback."
      )
    }
  }

  private func unloadGuest(teardown: Bool) {
    resolveTask?.cancel()
    resolveTask = nil
    guestDrainCancellable?.cancel()
    guestDrainCancellable = nil

    if let gViewport = guestViewport, let gStore = guestStore {
      LifecycleScopes.leave(
        viewportState: gViewport, stateStore: gStore, navigationListener: nil,
        layoutCache: guestLayoutCache, namespace: guestNamespace, trust: guestTrust,
        scheduler: guestScheduler)
    }

    if teardown, let gEngine = guestEngine, let gStore = guestStore {
      gEngine.mcpAppInvokeGuestTeardown()
      drainGuestOutboxNow(store: gStore, generation: nil)
      _ = viewportState.mcpAppResetSession(id: embed.id)
    } else {
      _ = viewportState.mcpAppResetSession(id: embed.id)
    }

    if let gViewport = guestViewport, let gStore = guestStore {
      ViewportRegistry.shared.unregister(gViewport, for: gStore)
      McpAppGuestRegistry.shared.unregister(gStore)
      RouteTrustRegistry.shared.unregister(gStore)
      RouterRegistry.shared.unregister(gStore)
      ScrollRegistry.shared.clear(viewportId: String(describing: ObjectIdentifier(gStore)))
      VisibilityGroups.shared.removeCanvas(gStore)
      removeAotEngine(for: gStore)
    }
    guestScheduler?.cancelAll()
    guestStore = nil
    guestViewport = nil
    guestEngine = nil
    guestScheduler = nil
    guestNodeInvalidation = nil
    guestLayoutCache = nil
    prefersBorder = false
    explicitHeight = nil
    loadedGeneration = nil
  }

  private func markSuspense(pending: Bool) {
    guard let suspenseId else { return }
    let source = "mcp_pb:\(viewportState.getRawPointerOrZero()):\(embed.id)"
    if pending {
      suspendSuspense(stateStore, suspenseId: suspenseId, sourceId: source)
    } else {
      settleSuspense(stateStore, sourceId: source)
    }
  }

  private func runLifecycleActions(trigger: String, event: [String: String]) {
    let actions = McpAppHost.decodeActions(
      viewportState.mcpAppActions(
        id: embed.id, trigger: trigger, eventJson: McpAppHost.eventJson(event)))
    for (i, action) in actions.enumerated() {
      dispatch(action, "mcp:\(embed.id):\(trigger):\(i)")
    }
  }

  private func writeSlotState(_ status: String, format: String, error: String?, kind: String?) {
    let prefix = McpAppHost.statePrefix + embed.id + "."
    stateStore.beginBatch()
    stateStore.setState(key: prefix + "status", value: status)
    stateStore.setState(key: prefix + "format", value: format)
    for (key, value) in [("error", error), ("kind", kind)] {
      if let value {
        stateStore.setState(key: prefix + key, value: value)
      } else {
        stateStore.removeState(key: prefix + key)
      }
    }
    stateStore.commitBatch()
  }
}

/// Renders a mounted native `.pb` MCP App slot (`LAZY_VIEW` with `SOLE` or `AETHER_CONTENT` role)
/// with full SwiftUI `@Environment` isolation and zero `Intents` (`agent_tools`) leakage.
struct McpAppAetherSlotView: View {
  @StateObject private var session: McpAppAetherSession
  @Environment(\.colorScheme) private var colorScheme
  private let stateStore: StateStore
  private let hasExplicitBorder: Bool

  nonisolated init(
    embed: McpAppHost.Embed, hasExplicitBorder: Bool = false, nodeHandle: Int64 = 0,
    boundaryId: String?, suspenseId: String? = nil, context: SwiftUIComponentContext
  ) {
    stateStore = context.stateStore
    self.hasExplicitBorder = hasExplicitBorder
    _session = StateObject(
      wrappedValue: McpAppAetherSession(
        embed: embed, viewportState: context.viewportState, stateStore: context.stateStore,
        trust: context.resolvedTrust, layoutCache: context.layoutCache, nodeHandle: nodeHandle,
        boundaryId: boundaryId, suspenseId: suspenseId,
        dispatch: { action, key in
          LifecycleScopes.dispatchAction(
            action, key: key, stateStore: context.stateStore,
            navigationListener: context.navigationListener, layoutCache: context.layoutCache,
            namespace: context.activeNamespace, trust: context.resolvedTrust,
            scheduler: context.scheduler)
        }))
  }

  var body: some View {
    Group {
      if session.status == .ready,
        let gViewport = session.guestViewport,
        let gStore = session.guestStore,
        let gScheduler = session.guestScheduler,
        let gInvalidation = session.guestNodeInvalidation
      {
        let subVp = gViewport.getRawPointerOrZero()
        let root = subVp != 0 ? upbRoot(vp: subVp) : UpbNode(handle: -1)
        if root.isValid {
          let dir: LayoutDirection =
            gStore.getState(key: "sys.dir") == "rtl" ? .rightToLeft : .leftToRight
          RenderSwiftUINode(
            node: root,
            viewportState: gViewport,
            stateStore: gStore,
            navigationListener: nil,
            renderEnv: nil,
            inheritedSubtreeEpoch: session.guestRevision
          )
          .aetherBoundsRoot()
          .environment(\.layoutDirection, dir)
          .environment(\.activeNamespace, session.guestNamespace)
          .environment(\.layoutCache, session.guestLayoutCache)
          .environment(\.redrawTrigger, session.guestRedrawTrigger)
          .environment(\.routeTrust, session.guestTrust)
          .environment(\.actionScheduler, gScheduler)
          .environment(\.nodeInvalidation, gInvalidation)
        } else {
          Color.clear.frame(height: McpAppHost.placeholderHeight)
        }
      } else {
        Color.clear.frame(height: McpAppHost.placeholderHeight)
      }
    }
    .frame(maxWidth: .infinity, alignment: .topLeading)
    .frame(height: session.explicitHeight)
    .overlay {
      if session.prefersBorder && !hasExplicitBorder {
        RoundedRectangle(cornerRadius: 8)
          .stroke(Color.secondary.opacity(0.25), lineWidth: 1)
      }
    }
    .onAppear { session.attach() }
    .onDisappear { session.dispose() }
    .onReceive(StateChangeDrain.drain(for: stateStore).events) { _ in session.sync() }
    .task(id: colorScheme == .dark) { session.sync() }
  }
}
