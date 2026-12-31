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

import os
import AVFoundation
import AVKit
import SwiftUI
import WebKit
import aether_client_core_shared

/// `url`, then the `path` / `route_path` / `pathAttr` component_props.
///
/// schema gap: only `url` is typed, so Android reads the same three props
/// (ComponentRegistry.kt:3519-3524) and iOS now matches. iOS previously accepted `path` only.
/// File-scope rather than a `RouterBootstrapView` method so registration
/// (`registerRoutesAndBootstrap`) and in-place matching (`resolveInPlaceRouteNode`) cannot
/// disagree about what a route is called.
internal func routePath(of candidate: UpbNode, vp: Int64) -> String {
  let raw =
    candidate.urlStr(vp: vp)
    ?? candidate.componentProp("path", vp: vp)
    ?? candidate.componentProp("route_path", vp: vp)
    ?? candidate.componentProp("pathAttr", vp: vp)
    ?? ""
  return raw.trimmingCharacters(in: .whitespacesAndNewlines)
}

/// Collects ROUTE nodes anywhere beneath `root`, not just its direct children.
///
/// Android recurses (`findRouteNodes`, ComponentRegistry.kt:3483-3510) so a ROUTER that wraps
/// its routes in a layout container still registers them; iOS only scanned direct children,
/// so those routes silently never existed. The recursion stops at a matched route so a route's
/// own subtree is not rescanned, exactly as Android does.
internal func collectRouteNodes(_ root: UpbNode, vp: Int64, into results: inout [UpbNode]) {
  let path = routePath(of: root, vp: vp)
  let isRouteNode = root.nodeType == .route || !path.isEmpty

  if isRouteNode && !path.isEmpty {
    results.append(root)
    return
  }
  for child in root.children {
    collectRouteNodes(child, vp: vp, into: &results)
  }
}

/// The ROUTER's landing route.
///
/// schema gap: no typed field for the router's landing route, so Android reads all three
/// spellings (ComponentRegistry.kt:4212-4216) and iOS now matches. iOS used to consult
/// `urlStr` first, which Android never does - on a ROUTER `url` is not the initial route.
internal func routerInitialRoute(of node: UpbNode, vp: Int64) -> String {
  return node.componentProp("initialRoute", vp: vp)
    ?? node.componentProp("initialPath", vp: vp)
    ?? node.componentProp("initial-path", vp: vp)
    ?? "/home"
}

/// The ROUTE child a ROUTER shows for `activeRoute`, resolved exactly as Android does
/// (ComponentRegistry.kt:4383-4387): the route whose path equals `activeRoute` with the leading
/// slash ignored on both sides, else the first route, else `nil` when the ROUTER declares no
/// routes at all - the caller then renders every child. Pure, so it can be tested directly.
internal func selectActiveRouteNode(
  routerNode node: UpbNode, vp: Int64, activeRoute: String?
) -> UpbNode? {
  var routeNodes: [UpbNode] = []
  for child in node.children {
    collectRouteNodes(child, vp: vp, into: &routeNodes)
  }
  guard let activeRoute else { return routeNodes.first }
  let cleanActivePath = activeRoute.hasPrefix("/") ? String(activeRoute.dropFirst()) : activeRoute
  let matching = routeNodes.first { candidate in
    let path = routePath(of: candidate, vp: vp)
    return (path.hasPrefix("/") ? String(path.dropFirst()) : path) == cleanActivePath
  }
  return matching ?? routeNodes.first
}

/// `selectActiveRouteNode` for the live `sys.active_route`. Until the bootstrap has published
/// that key the landing route stands in for it (Android's `activeRouteState`,
/// ComponentRegistry.kt:4218/4347), so the first frame is not blank. The read goes through
/// `observedState` so a `RouterInPlaceView` body records it as a dependency.
internal func resolveInPlaceRouteNode(
  router node: UpbNode, vp: Int64, stateStore: StateStore
) -> UpbNode? {
  let activePath =
    stateStore.observedState(key: "sys.active_route") ?? routerInitialRoute(of: node, vp: vp)
  return selectActiveRouteNode(routerNode: node, vp: vp, activeRoute: activePath)
}

/// Renders a ROUTER node in place: the ROUTE child matching `sys.active_route`, with the
/// bootstrap mounted (0x0, invisible) beside it. Android's ROUTER builder
/// (ComponentRegistry.kt:4347-4413).
///
/// iOS used to render only the bootstrap, so a ROUTER's routes never appeared at all:
/// `<Router initialPath="/home">` in apps/aetherux/src/jsx/04_navigation_routing.tsx was blank.
/// The Rust router and the canvas drain are the model for *fetched* full screens (`router.push`
/// plugin -> fetch -> `registerRoute` -> NAVIGATE -> Rust push -> drain), not for ROUTE children:
/// an in-page route only moves `sys.active_route` (`isKnownInPageRoute`) and this view follows.
///
/// Re-rendering: the route selection runs inside a `NodeDependencyScope` of its own, so the
/// `sys.active_route` read is a recorded dependency and the canvas' invalidation tracker
/// re-evaluates exactly this view when that key moves -- not on every keystroke or geometry tick
/// elsewhere in the tree.
struct RouterInPlaceView: View {
  let node: UpbNode
  let context: SwiftUIComponentContext

  var body: some View {
    NodeDependencyScope(scopeId: "\(node.id):router", observesInvalidation: true) {
      routerContent
    }
    // Android's `Box(modifier = layoutModifier.fillMaxSize())`.
    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
  }

  /// Evaluated inside the scope's recorder frame, so the state read here is attributed to it.
  @ViewBuilder
  private var routerContent: some View {
    let vp = context.vp
    let matching = resolveInPlaceRouteNode(router: node, vp: vp, stateStore: context.stateStore)
    ZStack(alignment: .topLeading) {
      RouterBootstrapView(node: node, context: context)
      if let matching {
        // `.id` gives each route its own view identity, so switching routes does not carry one
        // route's `@State` (text-field drafts, pressed flags) over into the other.
        RenderSwiftUINode(
          node: matching,
          viewportState: context.viewportState,
          stateStore: context.stateStore,
          navigationListener: context.navigationListener,
          parent: node,
          renderEnv: context.renderEnv
        )
        .id(matching.id)
      } else {
        renderChildren(of: node, context: context)
      }
    }
  }
}

/// Re-queues commands that were taken off the shared router before a bootstrap, through the
/// router API so each is validated against the post-bootstrap stacks and re-queued with the
/// route's registered bytes. Every `ShellNavigationCommand` payload carries what its replay
/// needs: `pushScreen` / `replaceScreen` only need `path` and `transition` (the route is still
/// registered, so `layoutBytes` is looked up again); `popScreen` / `reloadScreen` carry a `path`
/// the router derives itself; `refreshViewport` carries nothing. A replay the router rejects
/// (a `pop` with nothing beneath it) is dropped with a log line, not retried.
private func replayRouterCommands(_ commands: [ShellNavigationCommand], on engine: AotEngine) {
  guard !commands.isEmpty else { return }
  let router = engine.getRouter()
  for cmd in commands {
    do {
      switch cmd {
      case .pushScreen(let path, _, let transition):
        try router.push(path: path, params: [], transition: transition)
      case .replaceScreen(let path, _, let transition):
        try router.replace(path: path, params: [], transition: transition)
      case .popScreen:
        try router.pop()
      case .reloadScreen:
        try router.reload()
      case .refreshViewport:
        engine.refreshViewport()
      }
    } catch {
      RuntimeEnv.shared.logger.error(
        "Router dropped a command queued before bootstrap; replay failed: \(error.localizedDescription, privacy: .public)"
      )
    }
  }
  wakeCanvasDrain()
}

/// Registers a ROUTER node's ROUTE descendants and bootstraps navigation, exactly once.
///
/// This used to run in the ROUTER builder's body, which meant every ROUTE child's subtree was
/// pulled out of the arena, parsed into a `UINode`, wrapped in a `UIScreen` and re-serialised
/// into a `LayoutResponse` on *every render pass*. Android does the same round-trip - it is the
/// sanctioned way to feed `Router.registerRoute`, which takes serialised bytes
/// (ComponentRegistry.kt:3527-3552) - but it does it inside `LaunchedEffect(node.id)`
/// (ComponentRegistry.kt:3487), i.e. once. `onAppear` plus the `hasBootstrapped` latch is the
/// SwiftUI equivalent.
struct RouterBootstrapView: View {
  let node: UpbNode
  let context: SwiftUIComponentContext

  @State private var hasBootstrapped = false

  var body: some View {
    Color.clear
      .frame(width: 0, height: 0)
      .onAppear {
        guard !hasBootstrapped else { return }
        hasBootstrapped = true
        registerRoutesAndBootstrap()
      }
  }

  /// Internal rather than private so a test can drive the bootstrap without hosting the view,
  /// as `AetherHost.drainRouterCommands()` is.
  internal func registerRoutesAndBootstrap() {
    let vp = context.vp
    let initialRoute = routerInitialRoute(of: node, vp: vp)

    // The shared engine: routes have to land on the router the canvas drains and scripts
    // navigate on. They used to be registered on a throwaway engine, so a script `navigate()`
    // never found them and the canvas never saw the resulting command.
    let engine = getOrCreateAotEngine(for: context.stateStore, layoutCache: context.layoutCache)
    let router = engine.getRouter()

    var routeNodes: [UpbNode] = []
    for child in node.children {
      collectRouteNodes(child, vp: vp, into: &routeNodes)
    }

    for child in routeNodes {
      let path = routePath(of: child, vp: vp)
      guard !path.isEmpty else { continue }
      let title = child.nodeTitleStr(vp: vp) ?? ""

      // `Router.registerRoute` takes a serialised `LayoutResponse`, so the route's subtree has
      // to be materialised out of the arena and re-wrapped. `protoBytes` is the sanctioned
      // accessor for that (Android's `getNodeProto`, ComponentRegistry.kt:3527); the core wraps
      // it in the `route_<path>` screen and envelope.
      let envelopeBytes = aetherRouteLayoutBytes(
        path: path, title: title, nodeBytes: child.protoBytes)
      guard !envelopeBytes.isEmpty else { continue }

      // Both spellings, because navigation targets are authored either way
      // (ComponentRegistry.kt:3553-3557). iOS registered only the path as written, so a
      // `navigate("/about")` against a `<Route path="about">` found nothing.
      let cleanPath = path.hasPrefix("/") ? String(path.dropFirst()) : path
      router.registerRoute(path: cleanPath, layoutBytes: envelopeBytes)
      router.registerRoute(path: "/\(cleanPath)", layoutBytes: envelopeBytes)
      // A screen the canvas later shows from this template runs at most as trusted as the screen
      // that declared it (`AetherHost.drainRouterCommands`).
      let declaredTrusted = context.resolvedTrust.isTrusted
      for spelling in [cleanPath, "/\(cleanPath)"] {
        RouteTrustRegistry.shared.registerTemplate(
          path: spelling, trusted: declaredTrusted, for: context.stateStore)
      }
      context.stateStore.setState(key: "_aether_known_routes.\(cleanPath)", value: "true")
      context.stateStore.setState(key: "_aether_known_routes./\(cleanPath)", value: "true")

      if !title.isEmpty {
        context.stateStore.setState(key: "_aether_route_titles.\(path)", value: title)
      }
    }

    // Seed `sys.initial_route` and `sys.active_route` synchronously when not yet populated so an
    // immediate in-page `router.push(...)` followed by `router.back()` can resolve the initial
    // route even before the async bootstrap task runs.
    if (context.stateStore.getState(key: "sys.initial_route") ?? "").isEmpty {
      context.stateStore.setState(key: "sys.initial_route", value: initialRoute)
    }
    if (context.stateStore.getState(key: "sys.active_route") ?? "").isEmpty {
      context.stateStore.setState(key: "sys.active_route", value: initialRoute)
    }

    DispatchQueue.main.async {
      // Whatever a script queued on the shared router before this bootstrap ran (a `navigate()`
      // from an `onAppear`, say) must survive it. `bootstrapNavigation` resets the Rust stacks
      // but not the command queue, so take what is already queued first and put it back through
      // the router API afterwards, once the stacks exist for it to act on.
      var survivors = router.pollNavigationCommands()

      // Android retries with the opposite leading-slash spelling when the first bootstrap
      // throws (ComponentRegistry.kt:3571-3590), and publishes the resolved route so the rest
      // of the tree can bind to it.
      func publish(_ route: String) {
        // Discard the bootstrap's own `ReplaceScreen`, as Android does
        // (ComponentRegistry.kt:4313-4331), and only that one. Now that this is the router the
        // canvas drains, letting it through would replace the whole viewport (this ROUTER node
        // and everything around it) with the initial route's subtree. The initial route is
        // published as state below instead, which is what the ROUTER renders in place from
        // (`RouterInPlaceView`; Android ComponentRegistry.kt:4347).
        var droppedBootstrapReplace = false
        for cmd in router.pollNavigationCommands() {
          if !droppedBootstrapReplace, case .replaceScreen(let path, _, _) = cmd, path == route {
            droppedBootstrapReplace = true
            continue
          }
          survivors.append(cmd)
        }
        context.stateStore.setState(key: "sys.initial_route", value: route)
        let currentActive = context.stateStore.getState(key: "sys.active_route") ?? ""
        if currentActive.isEmpty || currentActive == initialRoute {
          context.stateStore.setState(key: "sys.active_route", value: route)
        }
      }
      do {
        try router.bootstrapNavigation(initialRoute: initialRoute)
        publish(initialRoute)
      } catch {
        let altRoute =
          initialRoute.hasPrefix("/") ? String(initialRoute.dropFirst()) : "/\(initialRoute)"
        if (try? router.bootstrapNavigation(initialRoute: altRoute)) != nil {
          publish(altRoute)
        } else {
          RuntimeEnv.shared.logger.error(
            "Router failed to bootstrap navigation to \(initialRoute, privacy: .private) or \(altRoute, privacy: .private)"
          )
        }
      }
      replayRouterCommands(survivors, on: engine)
    }
  }
}

extension ComponentRegistry {
  internal func registerNavigationComponents() {
    register(nodeType: .screen) { node, context in
      let childrenView = renderChildren(of: node, context: context)
      if hasPrimaryActionSlot(node: node, vp: context.vp) {
        return AnyView(
          ZStack(alignment: .topTrailing) {
            childrenView
            renderIOSPrimaryActionPill(node: node, context: context)
              .padding(.top, 8)
              .padding(.trailing, 16)
          }
        )
      }
      return childrenView
    }

    // APP_BAR lays out as a STACK (direction, gap and alignment from the node) and, like web's
    // `emit_primary_action_slot_if_any`, appends the primary-action affordance as its last item
    // when the node declares one.
    register(nodeType: .appBar) { node, context in
      let vp = context.vp
      let trailing: AnyView? =
        hasPrimaryActionSlot(node: node, vp: vp)
        ? AnyView(renderIOSPrimaryActionPill(node: node, context: context)) : nil
      return AnyView(
        renderAetherStackNode(
          node: node, vp: vp, flags: node.renderFlags(vp: vp), context: context,
          trailing: trailing))
    }

    // DIALOG_ACTIONS lays out as the node's STACK, with a `[primary, secondary]` pair shown
    // primary-last, as web orders it.
    register(nodeType: .dialogActions) { node, context in
      let vp = context.vp
      return AnyView(
        renderAetherStackNode(
          node: node, vp: vp, flags: node.renderFlags(vp: vp), context: context,
          childrenOverride: dialogActionsOrder(node.children(vp: vp), vp: vp)))
    }

    register(nodeType: .route) { node, context in
      AnyView(
        renderChildren(of: node, context: context)
          .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
      )
    }

    // Renders the active ROUTE child in place and mounts the bootstrap beside it, as Android's
    // ROUTER builder does (ComponentRegistry.kt:4206-4413). Rendering only the bootstrap - a 0x0
    // view - is what left every ROUTER blank on iOS.
    register(nodeType: .router) { node, context in
      AnyView(RouterInPlaceView(node: node, context: context))
    }

    let dialogBuilder: SwiftUIComponentBuilder = { node, context in
      if ViewportOverlayRegistry.shared.isHosted(
        viewportState: context.viewportState, stateStore: context.stateStore)
      {
        return AnyView(EmptyView())
      }
      return AnyView(DialogView(node: node, context: context))
    }
    register(nodeType: .dialog, builder: dialogBuilder)

    register(nodeType: .drawer) { node, context in
      if ViewportOverlayRegistry.shared.isHosted(
        viewportState: context.viewportState, stateStore: context.stateStore)
      {
        return AnyView(EmptyView())
      }
      return AnyView(DrawerView(node: node, context: context))
    }
  }
}

/// How a DIALOG / DRAWER decides whether it is open, and which key its dismiss gesture writes.
/// A core-evaluated visibility string: anything but empty, `"false"`, `"0"` or `"null"` is open.
func isTruthyVisibility(_ value: String?) -> Bool {
  guard let value, !value.isEmpty else { return false }
  return !["false", "0", "null"].contains(value.lowercased())
}

struct VisibilityBinding {
  /// The key a dismiss writes `"false"` to: the bound state key or the typed `visible_key`. Nil
  /// when visibility is expression-driven or unbound.
  let stateKey: String?
  let isOpen: Bool
  /// The value of a literal or expression `open` (no state key to write on dismiss); nil when a
  /// state key drives visibility.
  var valueOpen: Bool? = nil
  /// Whether a targeted open command (`dialog.<id>.open`) opened a value-driven overlay.
  var commandOpen: Bool = false

  /// Whether the overlay shows. A dismissed value-driven overlay stays closed until its value
  /// turns false and then true again, as a browser's `<dialog>` does.
  func effectiveOpen(dismissed: Bool) -> Bool {
    guard let valueOpen else { return isOpen }
    return (valueOpen && !dismissed) || commandOpen
  }
}

/// Resolves a DIALOG / DRAWER's visibility.
///
/// Precedence matches the previous inline logic on both builders: a bare binding on
/// `visibleKey` / `visible`, then the typed `visible_key`, then an expression binding (memoised
/// by `renderedBindingValue`), then `fallback` (the dialog's legacy `dialog.<id>.open` /
/// `modal.<id>.open` / `visible` prop; nil for the drawer). Store reads are observed, so a
/// toggle re-renders exactly this node.
func resolveVisibilityBinding(
  node: UpbNode,
  context: SwiftUIComponentContext,
  vp: Int64,
  fallback: () -> String?
) -> VisibilityBinding {
  let plans = node.bindingPlans(vp: vp)
  let plan = plans["visibleKey"] ?? plans["visible"]
  if plan?.readsRowScope == true {
    // The core evaluated the row's expression into the node's visible key (its string form).
    let value = isTruthyVisibility(node.visibleKeyStr(vp: vp))
    return VisibilityBinding(stateKey: nil, isOpen: value, valueOpen: value)
  }
  let boundKey: String? = {
    if case .stateKey(let key)? = plan?.kind { return key }
    return nil
  }()
  let typedKey = node.visibleKeyStr(vp: vp)
  if boundKey == nil, typedKey == "true" || typedKey == "false" {
    // A literal `open` or one the core evaluated from an expression (`open={a && b}`): the
    // key holds the value, not a state key's name. A targeted open command still opens it.
    let value = typedKey == "true"
    let command = fallback() == "true"
    return VisibilityBinding(
      stateKey: nil, isOpen: value || command, valueOpen: value, commandOpen: command)
  }
  let stateKey = boundKey ?? typedKey

  let visible: String?
  if let key = stateKey, !key.isEmpty {
    // Read where the gated dismiss (and a typed `SET_STATE`) writes the same key.
    visible = context.observedControlState(key)
  } else if plan != nil {
    visible = renderedBindingValue(
      firstOf: ["visibleKey", "visible"], of: node, stateStore: context.stateStore)
    return VisibilityBinding(
      stateKey: nil, isOpen: visible == "true", valueOpen: visible == "true")
  } else {
    visible = fallback()
  }
  return VisibilityBinding(stateKey: stateKey, isOpen: visible == "true")
}

/// Executes the navigation described by a node's typed link fields (see `TypedLinkNavigation`).
///
/// Order matches the browser's own precedence for an anchor: `download` wins over `target`, and
/// both win over the SPA router (`client/web/runtime/src/plugins/spa.ts` skips interception for
/// download links and for `target="_blank"`). The in-app branch is dispatched as the same typed
/// NAVIGATE command that authored actions use (`url` -> `NavigateParams.screen_id`,
/// `replaces_history_entry` -> `NavigateParams.replace`), so `replaces_history_entry`, route
/// resolution, security checks and `NavigationListener.onNavigate` all behave identically.
///
/// The iOS mirror of Android's `performTypedNavigation` (ComponentRegistry.kt:4730-4813),
/// including its rule that a relative URL has no external meaning on a mobile client and falls
/// through to the in-app router.
func performTypedNavigation(
  nav: TypedLinkNavigation,
  stateStore: StateStore,
  navigationListener: NavigationListener?,
  layoutCache: LayoutCache?,
  namespace: String,
  trust: RouteTrust? = nil,
  scheduler: ActionScheduler? = nil,
  telemetry: TelemetryEvent? = nil
) {
  let hasScheme = nav.url.contains("://")

  if nav.isDownload {
    // `download[=filename]`: fetch the bytes into the app's Documents directory. Relative URLs
    // resolve against the host's configured `RuntimeEnv.baseURL`, matching Android's
    // dev-host special case without baking a hostname into the SDK. `resolve` also rejects
    // non-http(s) schemes, so a `javascript:` or `file:` download never reaches URLSession.
    let logger = RuntimeEnv.shared.logger
    let absoluteUrl: String? =
      hasScheme ? nav.url : (nav.url.hasPrefix("/") ? nav.url : nil)
    guard let absolute = absoluteUrl, let url = RuntimeEnv.shared.resolve(absolute) else {
      logger.error(
        "Typed nav cannot download relative or unsupported URL \(nav.url, privacy: .private)")
      return
    }
    let requested = nav.downloadFilename.flatMap { $0.isEmpty ? nil : $0 }
    let derived =
      requested
      ?? {
        let last = url.absoluteString.split(separator: "/").last.map(String.init) ?? ""
        let stripped = last.split(separator: "?").first.map(String.init) ?? ""
        return stripped.isEmpty ? "download" : stripped
      }()
    let allowed = CharacterSet.alphanumerics.union(CharacterSet(charactersIn: "._-"))
    let fileName = String(
      derived.unicodeScalars.map { allowed.contains($0) ? Character($0) : "_" })

    let navUrl = nav.url
    RuntimeEnv.shared.defaultURLSession.dataTask(with: url) { data, _, error in
      if let error = error {
        logger.error(
          "Typed nav download of \(navUrl, privacy: .private) failed: \(error.localizedDescription, privacy: .public)"
        )
        return
      }
      guard let data = data,
        let dir = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first
      else {
        return
      }
      let target = dir.appendingPathComponent(fileName)
      do {
        try data.write(to: target)
        logger.info(
          "Typed nav downloaded \(navUrl, privacy: .private) (\(data.count) bytes) to \(target.path, privacy: .private)"
        )
      } catch {
        logger.error(
          "Typed nav writing \(fileName, privacy: .private) failed: \(error.localizedDescription, privacy: .public)"
        )
      }
    }.resume()
    return
  }

  if nav.opensExternally && hasScheme {
    // `target="_blank"`: leave the app.
    guard let url = URL(string: nav.url) else { return }
    DispatchQueue.main.async {
      PlatformShim.openURL(url)
    }
    return
  }

  // Same typed command the compiler emits for an authored navigate action, so a typed link gets
  // exactly the enforcement a declarative action gets (scheme blocklist, sandbox purge, anchor
  // scrolling, history-stack bookkeeping) from a single implementation and without a JSON
  // round-trip. `prefetch_strategy` is left unset on purpose, as on Android: the link's own
  // declarative strategy already drives the press-to-prefetch gesture, and an unset strategy
  // keeps the same warm-on-navigate default the JSON path had.
  var params = ClientNavigateParams()
  params.screenID = nav.url
  params.replace = nav.replacesHistoryEntry
  var command = ClientCommand()
  command.type = .navigate
  command.payload = .navigateParams(params)
  handleProtoCommand(
    command,
    stateStore: stateStore,
    navigationListener: navigationListener,
    layoutCache: layoutCache,
    namespace: namespace,
    trust: trust ?? RouteTrustRegistry.shared.trust(for: stateStore),
    scheduler: scheduler,
    telemetry: telemetry
  )
}

/// Tracks open `NODE_TYPE_DIALOG` overlays in open order so an empty-target
/// `DIALOG { open = false, presentation }` command (`STATE_SEMANTICS.md` §16) closes the top-most
/// open dialog of that presentation without ever falling through to `UIAlertController`.
internal final class OpenDialogStack: @unchecked Sendable {
  struct Entry {
    let nodeId: String
    let presentation: Int32
    let stateKey: String?
    let bindingKey: String?
    let onDismiss: (@MainActor @Sendable () -> Void)?
  }

  static let shared = OpenDialogStack()

  private let lock = NSLock()
  private var entries: [Entry] = []
  private var loggedScrimOpacityUnsupported = false

  func onOpen(
    nodeId: String,
    presentation: Int32,
    stateKey: String?,
    bindingKey: String? = nil,
    onDismiss: (@MainActor @Sendable () -> Void)? = nil
  ) {
    guard !nodeId.isEmpty else { return }
    lock.lock()
    defer { lock.unlock() }
    var existingPres: Int32 = 1
    var existingKey: String? = nil
    var existingBinding: String? = nil
    var existingDismiss: (@MainActor @Sendable () -> Void)? = nil
    if let idx = entries.firstIndex(where: { $0.nodeId == nodeId }) {
      existingPres = entries[idx].presentation
      existingKey = entries[idx].stateKey
      existingBinding = entries[idx].bindingKey
      existingDismiss = entries[idx].onDismiss
      entries.remove(at: idx)
    }
    let resolvedPres = presentation != 0 ? presentation : existingPres
    let resolvedKey = (stateKey?.isEmpty == false) ? stateKey : existingKey
    let resolvedBinding = (bindingKey?.isEmpty == false) ? bindingKey : existingBinding
    let resolvedDismiss = onDismiss ?? existingDismiss
    entries.append(
      Entry(
        nodeId: nodeId,
        presentation: resolvedPres,
        stateKey: resolvedKey,
        bindingKey: resolvedBinding,
        onDismiss: resolvedDismiss
      ))
  }

  func onClose(nodeId: String) {
    guard !nodeId.isEmpty else { return }
    lock.lock()
    defer { lock.unlock() }
    entries.removeAll(where: { $0.nodeId == nodeId })
  }

  /// Removes `nodeId` from the open stack and runs its dismiss hook (for value-driven dialogs
  /// closed by a targeted `DIALOG { open: false }` command).
  func dismiss(nodeId: String) {
    guard !nodeId.isEmpty else { return }
    lock.lock()
    var hooks: [@MainActor @Sendable () -> Void] = []
    entries.removeAll { entry in
      if entry.nodeId == nodeId {
        if let hook = entry.onDismiss { hooks.append(hook) }
        return true
      }
      return false
    }
    lock.unlock()
    for hook in hooks {
      if Thread.isMainThread {
        MainActor.assumeIsolated { hook() }
      } else {
        DispatchQueue.main.async { hook() }
      }
    }
  }

  @discardableResult
  func closeTopMost(
    stateStore: StateStore,
    presentation: Int32,
    trust: RouteTrust? = nil
  ) -> Bool {
    guard presentation != 0 else { return false }
    lock.lock()
    guard let idx = entries.lastIndex(where: { $0.presentation == presentation }) else {
      lock.unlock()
      return false
    }
    let target = entries.remove(at: idx)
    lock.unlock()
    let effectiveTrust = trust ?? RouteTrustRegistry.shared.trust(for: stateStore)
    if let key = target.stateKey, !key.isEmpty {
      writeGatedState(
        key: key,
        value: "false",
        source: .layoutCommand,
        stateStore: stateStore,
        trust: effectiveTrust
      )
    }
    if let bindKey = target.bindingKey, !bindKey.isEmpty {
      writeGatedState(
        key: bindKey,
        value: "false",
        source: .layoutCommand,
        stateStore: stateStore,
        trust: effectiveTrust
      )
    }
    stateStore.setState(key: "modal.\(target.nodeId).open", value: "false")
    stateStore.setState(key: "dialog.\(target.nodeId).open", value: "false")
    writeGatedState(
      key: "\(target.nodeId)_visible",
      value: "false",
      source: .layoutCommand,
      stateStore: stateStore,
      trust: effectiveTrust
    )
    if let hook = target.onDismiss {
      if Thread.isMainThread {
        MainActor.assumeIsolated { hook() }
      } else {
        DispatchQueue.main.async { hook() }
      }
    }
    return true
  }

  func clear() {
    lock.lock()
    defer { lock.unlock() }
    entries.removeAll()
  }

  func logScrimOpacityUnsupportedOnce() {
    lock.lock()
    let shouldLog = !loggedScrimOpacityUnsupported
    loggedScrimOpacityUnsupported = true
    lock.unlock()
    if shouldLog {
      NSLog("[Aether] dialog_scrim_opacity is best-effort on system sheets")
    }
  }
}

/// Tracks which `AetherHostState` is actively hosted by a `AetherHost` for a `StateStore`
/// so `<Dialog>` and `<Drawer>` nodes are rendered at the root of `AetherHost` (above scroll
/// views and cards, matching Android's window-level `Dialog` and `Popup`) while leaving a 0x0
/// placeholder inside the inline layout tree. Standalone `RenderSwiftUINode` unit tests that do not
/// mount `AetherHost` fall back to inline rendering.
public final class ViewportOverlayRegistry: @unchecked Sendable {
  public static let shared = ViewportOverlayRegistry()
  private let lock = NSLock()
  private let entries = NSMapTable<StateStore, AetherHostState>.weakToWeakObjects()

  public func register(_ viewportState: AetherHostState, for stateStore: StateStore) {
    lock.lock()
    entries.setObject(viewportState, forKey: stateStore)
    lock.unlock()
  }

  public func unregister(_ viewportState: AetherHostState, for stateStore: StateStore) {
    lock.lock()
    if entries.object(forKey: stateStore) === viewportState {
      entries.removeObject(forKey: stateStore)
    }
    lock.unlock()
  }

  public func isHosted(viewportState: AetherHostState, stateStore: StateStore) -> Bool {
    lock.lock()
    defer { lock.unlock() }
    return entries.object(forKey: stateStore) === viewportState
  }
}

internal struct ViewportOverlayItem: Identifiable {
  let id: String
  let node: UpbNode
  let isDrawer: Bool
}

internal func collectViewportOverlayItems(
  from root: UpbNode,
  vp: Int64,
  stateStore: StateStore,
  into out: inout [ViewportOverlayItem]
) {
  guard root.isValid && root.resolves(vp: vp) else { return }
  let nodeType = ClientNodeType.fromProtoType(root.type(vp: vp))
  if nodeType == .dialog {
    let nodeId = root.id(vp: vp)
    let base = nodeId.isEmpty ? "dialog_\(root.handle)" : "dialog_\(nodeId)"
    let key = out.contains(where: { $0.id == base }) ? "\(base)_\(root.handle)" : base
    out.append(ViewportOverlayItem(id: key, node: root, isDrawer: false))
    return
  }
  if nodeType == .drawer {
    let nodeId = root.id(vp: vp)
    let base = nodeId.isEmpty ? "drawer_\(root.handle)" : "drawer_\(nodeId)"
    let key = out.contains(where: { $0.id == base }) ? "\(base)_\(root.handle)" : base
    out.append(ViewportOverlayItem(id: key, node: root, isDrawer: true))
    return
  }
  if nodeType == .router {
    if let active = resolveInPlaceRouteNode(router: root, vp: vp, stateStore: stateStore) {
      collectViewportOverlayItems(from: active, vp: vp, stateStore: stateStore, into: &out)
    }
    return
  }
  root.forEachChild(vp: vp) { child in
    collectViewportOverlayItems(from: child, vp: vp, stateStore: stateStore, into: &out)
  }
}

internal struct ViewportOverlayHost: View {
  let viewportState: AetherHostState
  let rootNodeId: String?
  let stateStore: StateStore
  let navigationListener: NavigationListener?
  let layoutCache: LayoutCache?
  let activeNamespace: String
  let trust: RouteTrust
  let scheduler: ActionScheduler
  @Environment(\.nodeInvalidation) private var nodeInvalidation
  @Environment(\.layoutDirection) private var layoutDirection
  @Environment(\.redrawTrigger) private var redrawTrigger

  var body: some View {
    let _ = redrawTrigger
    NodeDependencyScope(
      scopeId: "aether_viewport_overlays_\(activeNamespace)", observesInvalidation: true
    ) {
      overlayContent
    }
  }

  @ViewBuilder
  private var overlayContent: some View {
    let vp = viewportState.getRawPointerOrZero()
    if vp != 0 {
      let resolvedRoot: UpbNode? = {
        if let rootId = rootNodeId, let byId = viewportState.findNodeById(rootId) {
          return byId
        }
        if let rootId = viewportState.getRootNodeId(),
          let byId = viewportState.findNodeById(rootId)
        {
          return byId
        }
        let treeRoot = upbRoot(vp: vp)
        return treeRoot.isValid && treeRoot.resolves(vp: vp) ? treeRoot : nil
      }()
      if let rootNode = resolvedRoot {
        let items: [ViewportOverlayItem] = {
          var collected: [ViewportOverlayItem] = []
          collectViewportOverlayItems(
            from: rootNode, vp: vp, stateStore: stateStore, into: &collected)
          return collected
        }()
        if !items.isEmpty {
          let renderEnv = RenderEnv(
            viewportState: viewportState,
            vp: vp,
            redrawTrigger: redrawTrigger,
            nodeInvalidation: nodeInvalidation,
            activeNamespace: activeNamespace,
            layoutCache: layoutCache,
            sharedElementNamespace: nil,
            routeTrust: trust,
            actionScheduler: scheduler,
            layoutDirection: layoutDirection,
            subtreeEpoch: 0
          )
          let ctx = SwiftUIComponentContext(
            stateStore: stateStore,
            navigationListener: navigationListener,
            layoutCache: layoutCache,
            activeNamespace: activeNamespace,
            viewportState: viewportState,
            vp: vp,
            parent: nil,
            trust: trust,
            scheduler: scheduler,
            renderEnv: PerfFlags.leanComposeNode ? renderEnv : nil
          )
          ForEach(items) { item in
            if item.isDrawer {
              DrawerView(node: item.node, context: ctx)
            } else {
              DialogView(node: item.node, context: ctx)
            }
          }
        }
      }
    }
  }
}

/// Returns true when `node`'s authored `background_color` represents a modal backdrop scrim
/// (e.g. `.ae-dialog-overlay` / `.ae-drawer` `var(--color-surface-overlay)` or a translucent
/// black scrim) rather than an opaque panel or card surface.
private func isOverlayBackdropScrimColor(node: UpbNode, vp: Int64) -> Bool {
  if node.hasLayoutStyleBackgroundColorTokenKey(vp: vp) {
    let key = node.layoutStyleBackgroundColorTokenKey(vp: vp).lowercased()
    if key.contains("surface-overlay") || key.contains("scrim") || key.contains("backdrop") {
      return true
    }
  }
  if node.hasLayoutStyleBackgroundColorArgb(vp: vp) {
    let argb = UInt32(bitPattern: node.layoutStyleBackgroundColorArgb(vp: vp))
    let alpha = (argb >> 24) & 0xFF
    let rgb = argb & 0x00FF_FFFF
    if alpha < 0xFF && rgb == 0 {
      return true
    }
  }
  return false
}

internal struct DialogView: View {
  let node: UpbNode
  let context: SwiftUIComponentContext

  @Environment(\.nodeInvalidation) private var nodeInvalidation
  @State private var nodeTick: UInt = 0
  @State private var expanded: Bool = false
  @State private var dragOffset: CGFloat = 0
  @State private var localDetentIndex: Int = 0
  @State private var measuredContentHeight: CGFloat = 0
  @MainActor
  private final class BoolBox {
    var value: Bool = false
  }

  /// A value-driven dialog the user dismissed; cleared when its value turns false.
  @State private var dismissedValueOpen = false
  /// Latest `visibility.valueOpen == true` for `OpenDialogStack`'s programmatic dismiss hook.
  @State private var valueOpenBox = BoolBox()

  var body: some View {
    let vp = context.vp
    let nodeId = node.id(vp: vp)
    let _ = nodeTick
    let _ = context.localGeneration
    let scopeId = nodeId.isEmpty ? "dialog:\(node.handle)" : "\(nodeId):dialog"
    let scope = NodeDependencyScope(scopeId: scopeId, observesInvalidation: true) {
      dialogContent(vp: vp, nodeId: nodeId)
    }
    if nodeId.isEmpty {
      scope
    } else {
      scope
        .onReceive(nodeInvalidation.publisher(for: nodeId)) { _ in
          nodeTick &+= 1
        }
        .onAppear {
          nodeInvalidation.mount(nodeId: nodeId)
        }
        .onDisappear {
          nodeInvalidation.release(nodeId: nodeId)
        }
    }
  }

  private func dialogContent(vp: Int64, nodeId: String) -> some View {
    let visibility = resolveVisibilityBinding(node: node, context: context, vp: vp) {
      context.stateStore.observedState(key: "dialog.\(nodeId).open")
        ?? context.stateStore.observedState(key: "modal.\(nodeId).open")
        ?? node.componentProp("visible", vp: vp)
    }
    let stateKey = visibility.stateKey
    let isOpen =
      !AetherHostState.isInHiddenSubtree(node, vp: vp)
      && visibility.effectiveOpen(dismissed: dismissedValueOpen)
    let modalOverride = context.stateStore.observedState(key: "dialog.\(nodeId).modal")
    let isModal: Bool = {
      if modalOverride == "true" { return true }
      if modalOverride == "false" { return false }
      return node.dialogModalVal(vp: vp)
    }()
    let isDismissible = node.dialogDismissibleVal(vp: vp)
    let backdropBlur = node.dialogBackdropBlurVal(vp: vp)
    let presentation = node.dialogPresentationVal(vp: vp)
    let autoDismissMs = node.dialogAutoDismissMsVal(vp: vp)
    let scrimOpacity = node.dialogScrimOpacityVal(vp: vp)
    let peekFraction = node.dialogSheetPeekFractionVal(vp: vp)
    let sheetDetents = node.dialogSheetDetentsVal(vp: vp)
    let sheetDetentKey = node.dialogSheetDetentKeyVal(vp: vp)
    let sheetDragIndicator = node.dialogSheetDragIndicatorVal(vp: vp)
    let sheetBgUpTo = node.dialogSheetBackgroundInteractionUpToVal(vp: vp)
    let isBottomSheet = (presentation == 2)
    let effectiveDetentSpecs: [SheetDetentSpec] = {
      if !sheetDetents.isEmpty { return sheetDetents }
      if let pf = peekFraction, pf > 0, pf < 1 { return [.fraction(Double(pf)), .fraction(1.0)] }
      return [.fraction(1.0)]
    }()
    let activeDetentIndex: Int = {
      if let key = sheetDetentKey, let raw = context.stateStore.observedState(key: key),
        let idx = Int(raw)
      {
        return SheetDetentMath.clampDetentIndex(idx, count: effectiveDetentSpecs.count)
      }
      return SheetDetentMath.clampDetentIndex(localDetentIndex, count: effectiveDetentSpecs.count)
    }()
    let selectDetent: (Int) -> Void = { idx in
      let clamped = SheetDetentMath.clampDetentIndex(idx, count: effectiveDetentSpecs.count)
      localDetentIndex = clamped
      if let key = sheetDetentKey {
        writeControlState(key: key, value: String(clamped), context: context)
        StateChangeDrain.drainAfterUserInteraction(on: context.stateStore)
      }
    }
    let showDragIndicator = SheetDetentMath.showDragIndicator(
      explicit: sheetDragIndicator, detentCount: effectiveDetentSpecs.count, apple: true)

    let hasDismissHandlers = hasOverlayDismissActions(node: node, vp: vp)
    let isControlledValueDialog =
      hasDismissHandlers && (stateKey?.isEmpty ?? true) && visibility.valueOpen == true
    let requestClose: () -> Void = {
      if !isControlledValueDialog {
        if !nodeId.isEmpty {
          OpenDialogStack.shared.onClose(nodeId: nodeId)
        }
        if visibility.valueOpen == true {
          dismissedValueOpen = true
        }
        // Write default close state before handlers run so a handler's own state write wins.
        if let key = stateKey, !key.isEmpty {
          writeControlState(key: key, value: "false", context: context)
        } else if !nodeId.isEmpty {
          context.stateStore.setState(key: "modal.\(nodeId).open", value: "false")
          context.stateStore.setState(key: "dialog.\(nodeId).open", value: "false")
          writeControlState(key: "\(nodeId)_visible", value: "false", context: context)
        }
      }
      if hasDismissHandlers {
        dispatchOverlayDismissActions(node: node, vp: vp, context: context)
      }
      StateChangeDrain.drainAfterUserInteraction(on: context.stateStore)
    }

    let confirmBoundKey =
      node.stateBinding(key: "confirmText", vp: vp)
      ?? node.stateBinding(key: "confirmLabel", vp: vp)
    let confirmBoundVal =
      (confirmBoundKey != nil && !confirmBoundKey!.isEmpty)
      ? (context.observedControlState(confirmBoundKey!) ?? "") : ""
    let confirmText =
      !confirmBoundVal.isEmpty
      ? confirmBoundVal
      : (node.componentProp("confirmText", vp: vp)
        ?? node.componentProp("confirmLabel", vp: vp)
        ?? "")
    let dismissBoundKey =
      node.stateBinding(key: "dismissText", vp: vp)
      ?? node.stateBinding(key: "cancelText", vp: vp)
      ?? node.stateBinding(key: "cancelLabel", vp: vp)
    let dismissBoundVal =
      (dismissBoundKey != nil && !dismissBoundKey!.isEmpty)
      ? (context.observedControlState(dismissBoundKey!) ?? "") : ""
    let dismissText =
      !dismissBoundVal.isEmpty
      ? dismissBoundVal
      : (node.componentProp("dismissText", vp: vp)
        ?? node.componentProp("cancelText", vp: vp)
        ?? node.componentProp("cancelLabel", vp: vp)
        ?? "")
    let hasSemanticActions = !confirmText.isEmpty || !dismissText.isEmpty
    let siblings = identifiedSiblings(node.children(vp: vp), vp: vp)
    let vpWidth = aetherViewportBounds().width
    let dialogParentWidth: CGFloat? = vpWidth > 0 ? vpWidth : nil
    let childRenderEnv = context.renderEnv?.withSubtreeRedraw(
      generation: UInt64(nodeTick) &+ UInt64(bitPattern: Int64(context.localGeneration)))
    let childProvidesOwnCardSurface: Bool = {
      guard !hasSemanticActions, siblings.count == 1 else { return false }
      let dialogHasCardBg =
        node.backgroundColorVal(vp: vp, viewportState: context.viewportState) != nil
        && !(isModal && isOverlayBackdropScrimColor(node: node, vp: vp))
      if dialogHasCardBg { return false }
      let onlyChild = siblings[0].node
      return onlyChild.backgroundColorVal(vp: vp, viewportState: context.viewportState) != nil
    }()

    let childrenContent = AnyView(
      VStack(spacing: 0) {
        VStack {
          ForEach(siblings) { sibling in
            RenderSwiftUINode(
              node: sibling.node,
              viewportState: context.viewportState,
              stateStore: context.stateStore,
              navigationListener: context.navigationListener,
              parentType: .box,
              parentDirection: STACK_DIRECTION_UNSPECIFIED,
              parent: node,
              parentWidth: dialogParentWidth,
              renderEnv: childRenderEnv
            )
          }
        }
        if hasSemanticActions {
          Divider()
            .padding(.top, 12)
          // iOS HIG 2-button alert ordering: Cancel/Dismiss on leading (left),
          // Confirm/Primary (.semibold) on trailing (right), separated by a hairline divider.
          HStack(spacing: 0) {
            if !dismissText.isEmpty {
              Button(action: {
                dispatchNamedTriggers(
                  node: node, triggers: ["onCancel", "onDismiss"], context: context)
                requestClose()
              }) {
                Text(dismissText)
                  .font(.system(size: 17, weight: .regular))
                  .foregroundColor(aetherThemeColors().primary)
                  .frame(maxWidth: .infinity, minHeight: 44)
              }
            }
            if !dismissText.isEmpty && !confirmText.isEmpty {
              Divider()
                .frame(height: 44)
            }
            if !confirmText.isEmpty {
              Button(action: {
                dispatchNamedTriggers(node: node, triggers: ["onConfirm"], context: context)
                requestClose()
              }) {
                Text(confirmText)
                  .font(.system(size: 17, weight: .semibold))
                  .foregroundColor(aetherThemeColors().primary)
                  .frame(maxWidth: .infinity, minHeight: 44)
              }
            }
          }
        }
      }
    )

    let baseView: AnyView = {
      if isBottomSheet && isModal {
        if scrimOpacity != nil {
          OpenDialogStack.shared.logScrimOpacityUnsupportedOnce()
        }
        let sheetBinding = Binding<Bool>(
          get: { isOpen },
          set: { nextOpen in
            if !nextOpen {
              requestClose()
              if isControlledValueDialog {
                // Re-sync presentation if the controlled handler declined to close.
                DispatchQueue.main.async { nodeTick &+= 1 }
              }
            }
          }
        )
        return AnyView(
          Color.clear
            .frame(width: 0, height: 0)
            .sheet(isPresented: sheetBinding) {
              let presentationDetents = effectiveDetentSpecs.map {
                SheetDetentMath.presentationDetent(for: $0, contentHeight: measuredContentHeight)
              }
              let selectionBinding = Binding<PresentationDetent>(
                get: {
                  let idx = SheetDetentMath.clampDetentIndex(
                    activeDetentIndex, count: presentationDetents.count)
                  return presentationDetents[idx]
                },
                set: { next in
                  if let idx = presentationDetents.firstIndex(of: next) {
                    selectDetent(idx)
                  }
                }
              )
              childrenContent
                .background(
                  GeometryReader { g in
                    Color.clear.onAppear { measuredContentHeight = g.size.height }
                      .onChange(of: g.size.height) { _, newHeight in
                        measuredContentHeight = newHeight
                      }
                  }
                )
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
                .background(Color(PlatformColor.aetherSystemBackground))
                .modifier(
                  AetherSheetDetentModifier(
                    detents: presentationDetents,
                    selection: selectionBinding,
                    showIndicator: showDragIndicator,
                    bgInteractionUpTo: sheetBgUpTo
                  )
                )
                .interactiveDismissDisabled(!isDismissible)
            }
        )
      } else if isOpen && isBottomSheet {
        let overlay = GeometryReader { geo in
          let vpH = Double(max(geo.size.height, 1))
          let heights = SheetDetentMath.resolveDetents(
            sheetDetents, peekFraction: peekFraction.map(Double.init), viewportHeight: vpH,
            contentHeight: measuredContentHeight > 0 ? Double(measuredContentHeight) : vpH * 0.5)
          let targetH = heights[SheetDetentMath.clampDetentIndex(activeDetentIndex, count: heights.count)]
          let sheetMaxHeight: CGFloat? = {
            if !sheetDetents.isEmpty {
              return CGFloat(max(0, min(vpH, targetH - Double(dragOffset))))
            }
            if !expanded, let pf = peekFraction, pf > 0, pf < 1 {
              return geo.size.height * CGFloat(pf)
            }
            return nil
          }()
          ZStack(alignment: .bottom) {
            Color.clear
            VStack(spacing: 0) {
              if showDragIndicator {
                Capsule()
                  .fill(Color.secondary.opacity(0.4))
                  .frame(width: 36, height: 4)
                  .padding(.vertical, 8)
              }
              childrenContent
            }
            .frame(maxWidth: .infinity)
            .frame(maxHeight: sheetMaxHeight)
            .background(
              RoundedRectangle(cornerRadius: 16, style: .continuous)
                .fill(Color(PlatformColor.aetherSystemBackground))
                .shadow(color: Color.black.opacity(0.16), radius: 10, x: 0, y: 4)
            )
            .offset(y: sheetDetents.isEmpty ? max(0, dragOffset) : 0)
            .gesture(
              DragGesture()
                .onChanged { val in
                  dragOffset = val.translation.height
                }
                .onEnded { val in
                  if !sheetDetents.isEmpty {
                    let curH = max(0, min(vpH, targetH - Double(val.translation.height)))
                    let velY = Double(val.predictedEndTranslation.height - val.translation.height) * 4.0
                    let settled = SheetDetentMath.nearestDetent(
                      heights: heights, currentHeight: curH, velocityY: velY, apple: true,
                      dismissible: isDismissible)
                    dragOffset = 0
                    if let idx = settled {
                      selectDetent(idx)
                    } else if isDismissible {
                      requestClose()
                    }
                  } else {
                    if val.translation.height < -48 {
                      expanded = true
                    } else if val.translation.height > 72 && isDismissible {
                      requestClose()
                    }
                    dragOffset = 0
                  }
                }
            )
          }
          .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottom)
        }
        return AnyView(overlay.edgesIgnoringSafeArea(.all))
      } else if isOpen {
        let content: AnyView = {
          if childProvidesOwnCardSurface {
            let childHasAuthoredShadow =
              (siblings[0].node.renderFlags(vp: vp) & STYLE_MASK_BOX_SHADOWS) != 0
            if childHasAuthoredShadow {
              return childrenContent
            }
            return AnyView(
              childrenContent
                .compositingGroup()
                .shadow(color: Color.black.opacity(0.16), radius: 10, x: 0, y: 4)
            )
          }
          return AnyView(
            childrenContent
              .background(
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                  .fill(Color(PlatformColor.aetherSystemBackground))
                  .shadow(color: Color.black.opacity(0.16), radius: 10, x: 0, y: 4)
              )
              .padding(24)
          )
        }()
        let scrimAlpha = Double(scrimOpacity ?? 0.4)
        let overlay = ZStack {
          if isModal {
            Color.black.opacity(scrimAlpha)
              .blur(radius: backdropBlur ?? 0.0)
              .edgesIgnoringSafeArea(.all)
              .onTapGesture {
                if isDismissible {
                  requestClose()
                }
              }
          }
          content
        }
        return AnyView(
          overlay
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .edgesIgnoringSafeArea(.all)
        )
      } else if ViewportOverlayRegistry.shared.isHosted(
        viewportState: context.viewportState, stateStore: context.stateStore)
      {
        return AnyView(Color.clear.frame(width: 0, height: 0))
      } else {
        return AnyView(EmptyView())
      }
    }()

    return
      baseView
      .onAppear {
        valueOpenBox.value = (visibility.valueOpen == true)
        if isOpen {
          let box = valueOpenBox
          OpenDialogStack.shared.onOpen(
            nodeId: nodeId,
            presentation: presentation != 0 ? presentation : 1,
            stateKey: stateKey,
            onDismiss: { @MainActor in if box.value { dismissedValueOpen = true } }
          )
        } else {
          OpenDialogStack.shared.onClose(nodeId: nodeId)
        }
      }
      .onChange(of: visibility.valueOpen ?? false) { _, valueOpen in
        valueOpenBox.value = valueOpen
        if !valueOpen { dismissedValueOpen = false }
      }
      .onChange(of: isOpen) { _, nextOpen in
        valueOpenBox.value = (visibility.valueOpen == true)
        if nextOpen {
          expanded = false
          let box = valueOpenBox
          OpenDialogStack.shared.onOpen(
            nodeId: nodeId,
            presentation: presentation != 0 ? presentation : 1,
            stateKey: stateKey,
            onDismiss: { @MainActor in if box.value { dismissedValueOpen = true } }
          )
        } else {
          OpenDialogStack.shared.onClose(nodeId: nodeId)
        }
      }
      .task(id: "\(isOpen)-\(autoDismissMs)") {
        guard isOpen, autoDismissMs > 0 else { return }
        try? await Task.sleep(nanoseconds: UInt64(autoDismissMs) * 1_000_000)
        if !Task.isCancelled {
          await MainActor.run {
            requestClose()
          }
        }
      }
  }
}

internal struct DrawerView: View {
  static let animationDuration: Double = 0.25

  let node: UpbNode
  let context: SwiftUIComponentContext
  @Environment(\.nodeInvalidation) private var nodeInvalidation
  @Environment(\.accessibilityReduceMotion) private var systemReduceMotion
  @Environment(\.aetherReduceMotion) private var reduceMotionOverride
  @State private var nodeTick: UInt = 0
  @State private var isAnimatingOut = false
  /// A value-driven drawer the user dismissed; cleared when its value turns false.
  @State private var dismissedValueOpen = false

  private var reduceMotion: Bool {
    reduceMotionOverride ?? systemReduceMotion
  }

  var body: some View {
    let vp = context.vp
    let nodeId = node.id(vp: vp)
    let _ = nodeTick
    let _ = context.localGeneration
    let scopeId = nodeId.isEmpty ? "drawer:\(node.handle)" : "\(nodeId):drawer"
    let scope = NodeDependencyScope(scopeId: scopeId, observesInvalidation: true) {
      drawerContent(vp: vp)
    }
    if nodeId.isEmpty {
      scope
    } else {
      scope
        .onReceive(nodeInvalidation.publisher(for: nodeId)) { _ in
          nodeTick &+= 1
        }
        .onAppear {
          nodeInvalidation.mount(nodeId: nodeId)
        }
        .onDisappear {
          nodeInvalidation.release(nodeId: nodeId)
        }
    }
  }

  private func drawerContent(vp: Int64) -> some View {
    let visibility = resolveVisibilityBinding(node: node, context: context, vp: vp) { nil }
    let stateKey = visibility.stateKey
    let isOpen =
      !AetherHostState.isInHiddenSubtree(node, vp: vp)
      && visibility.effectiveOpen(dismissed: dismissedValueOpen)
    let direction =
      node.drawerDirectionStr(vp: vp)?
      .trimmingCharacters(in: .whitespacesAndNewlines)
      .lowercased() ?? "start"
    let isModal = node.drawerModalVal(vp: vp)
    let isRtl = (context.renderEnv?.layoutDirection ?? .leftToRight) == .rightToLeft
    let isVerticalDrawer = direction == "top" || direction == "bottom"

    let alignment: Alignment = {
      switch direction {
      case "end", "trailing":
        return .trailing
      case "right":
        return isRtl ? .leading : .trailing
      case "left":
        return isRtl ? .trailing : .leading
      case "top":
        return .top
      case "bottom":
        return .bottom
      default:
        return .leading
      }
    }()

    let transition: AnyTransition = {
      switch direction {
      case "end", "trailing":
        return .move(edge: .trailing)
      case "right":
        return .move(edge: isRtl ? .leading : .trailing)
      case "left":
        return .move(edge: isRtl ? .trailing : .leading)
      case "top":
        return .move(edge: .top)
      case "bottom":
        return .move(edge: .bottom)
      default:
        return .move(edge: .leading)
      }
    }()

    let vpWidth = aetherViewportBounds().width
    let firstChild: UpbNode? = node.childCount(vp: vp) > 0 ? node.child(vp: vp, index: 0) : nil
    let drawerMaxWidth =
      node.maxWidthCgFloat(vp: vp, viewportState: context.viewportState)
      ?? firstChild?.maxWidthCgFloat(vp: vp, viewportState: context.viewportState)
    let rawDrawerWidth: CGFloat? = {
      if let w = node.widthCgFloat(vp: vp, viewportState: context.viewportState), w > 0 {
        return w
      }
      if let wf = node.widthFraction(vp: vp), wf > 0, vpWidth > 0 {
        return vpWidth * wf
      }
      if !isVerticalDrawer, let child = firstChild {
        if let cw = child.widthCgFloat(vp: vp, viewportState: context.viewportState), cw > 0 {
          return cw
        }
        if let cwf = child.widthFraction(vp: vp), cwf > 0, vpWidth > 0 {
          return vpWidth * cwf
        }
      }
      if !isVerticalDrawer {
        return vpWidth > 0 ? min(vpWidth * 0.85, 300.0) : 280.0
      }
      return nil
    }()
    let resolvedPanelWidth: CGFloat? = {
      if let w = rawDrawerWidth {
        return drawerMaxWidth.map { min(w, $0) } ?? w
      }
      return drawerMaxWidth
    }()
    let drawerPadding = resolveNodeInsets(
      node: node,
      vp: vp,
      viewportState: context.viewportState,
      parentSize: vpWidth > 0 ? vpWidth : nil,
      isMargin: false,
      layoutDirection: context.renderEnv?.layoutDirection ?? .leftToRight
    )
    let panelInnerWidth: CGFloat? = resolvedPanelWidth.map {
      max(0, $0 - drawerPadding.leading - drawerPadding.trailing)
    }
    let ownDrawerBg: Color? =
      (isModal && isOverlayBackdropScrimColor(node: node, vp: vp))
      ? nil
      : node.backgroundColorVal(vp: vp, viewportState: context.viewportState)
    let drawerBg: Color =
      ownDrawerBg
      ?? firstChild?.backgroundColorVal(vp: vp, viewportState: context.viewportState)
      ?? aetherThemeColors().surface
    let childRenderEnv = context.renderEnv?.withSubtreeRedraw(
      generation: UInt64(nodeTick) &+ UInt64(bitPattern: Int64(context.localGeneration)))

    return ZStack(alignment: alignment) {
      if isOpen {
        if isModal {
          Color.black.opacity(0.4)
            .edgesIgnoringSafeArea(.all)
            .transition(.opacity)
            .onTapGesture {
              let hasHandlers = hasOverlayDismissActions(node: node, vp: vp)
              if let key = stateKey, !key.isEmpty {
                // The binding is layout-authored: gated like a typed `SET_STATE`.
                writeControlState(key: key, value: "false", context: context)
              } else if !hasHandlers && visibility.valueOpen == true {
                dismissedValueOpen = true
              }
              if hasHandlers {
                dispatchOverlayDismissActions(node: node, vp: vp, context: context)
              }
              if hasHandlers || (stateKey?.isEmpty == false) {
                StateChangeDrain.drainAfterUserInteraction(on: context.stateStore)
              }
            }
        }
        VStack(alignment: .leading, spacing: 0) {
          ForEach(identifiedSiblings(node.children(vp: vp), vp: vp)) { sibling in
            RenderSwiftUINode(
              node: sibling.node,
              viewportState: context.viewportState,
              stateStore: context.stateStore,
              navigationListener: context.navigationListener,
              parentType: .box,
              parentDirection: STACK_DIRECTION_UNSPECIFIED,
              parent: node,
              parentWidth: panelInnerWidth,
              renderEnv: childRenderEnv
            )
          }
        }
        .padding(drawerPadding)
        .frame(width: isVerticalDrawer ? nil : resolvedPanelWidth, alignment: .topLeading)
        .frame(
          maxWidth: isVerticalDrawer ? .infinity : nil,
          maxHeight: isVerticalDrawer ? nil : .infinity,
          alignment: .topLeading
        )
        .background(
          drawerBg
            .edgesIgnoringSafeArea(.all)
            .shadow(color: Color.black.opacity(0.16), radius: 8, x: 0, y: 4)
        )
        .contentShape(Rectangle())
        .transition(reduceMotion ? .identity : transition)
      }
    }
    .frame(
      maxWidth: (isOpen || isAnimatingOut) ? .infinity : 0,
      maxHeight: (isOpen || isAnimatingOut) ? .infinity : 0,
      alignment: alignment
    )
    .animation(reduceMotion ? nil : .easeOut(duration: DrawerView.animationDuration), value: isOpen)
    // Keep the overlay full-size until the panel has slid out; collapsing it the moment `isOpen`
    // turns false would cut the exit transition short.
    .onChange(of: visibility.valueOpen ?? false) { _, valueOpen in
      if !valueOpen { dismissedValueOpen = false }
    }
    .onChange(of: isOpen) { _, open in
      if open || reduceMotion {
        isAnimatingOut = false
      } else {
        isAnimatingOut = true
        DispatchQueue.main.asyncAfter(deadline: .now() + DrawerView.animationDuration) {
          isAnimatingOut = false
        }
      }
    }
  }
}

private func hasPrimaryActionSlot(node: UpbNode, vp: Int64) -> Bool {
  if let icon = node.componentProp("primaryActionIcon", vp: vp), !icon.isEmpty {
    return true
  }
  if let label = node.componentProp("primaryActionLabel", vp: vp), !label.isEmpty {
    return true
  }
  if node.stateBinding(key: "primaryActionIcon", vp: vp) != nil
    || node.stateBinding(key: "primaryActionLabel", vp: vp) != nil
  {
    return true
  }
  return node.firstProtoAction(forTriggers: ["onPrimaryAction"], vp: vp) != nil
    || node.actionScriptPayload(forTrigger: "onPrimaryAction", vp: vp) != nil
}

/// A dialog's action buttons in display order: a `[primary, secondary]` pair is swapped so the
/// primary button comes last, as web's DIALOG_ACTIONS orders it.
private func dialogActionsOrder(_ kids: [UpbNode], vp: Int64) -> [UpbNode] {
  if kids.count == 2, isPrimaryDialogButton(kids[0], vp: vp),
    !isPrimaryDialogButton(kids[1], vp: vp)
  {
    return [kids[1], kids[0]]
  }
  return kids
}

private func isPrimaryDialogButton(_ node: UpbNode, vp: Int64) -> Bool {
  let variant = node.variantVal(vp: vp)
  if variant == .primary || variant == .destructive {
    return true
  }
  return node.classSelectorsList(vp: vp).contains {
    $0.contains("primary") || $0.contains("confirm")
  }
}

/// Whether `node` declares an `onOpenChange` or `onClose` dismiss handler.
func hasOverlayDismissActions(node: UpbNode, vp: Int64) -> Bool {
  for trig in ["onOpenChange", "onClose"] {
    if node.protoAction(forTrigger: trig, vp: vp) != nil
      || node.actionScriptPayload(forTrigger: trig, vp: vp) != nil
    {
      return true
    }
  }
  return false
}

/// Dispatches a dialog or drawer's `onOpenChange` and `onClose` handlers with `$event = { value: false, open: false }`.
/// Returns `true` when at least one dismiss handler is declared on `node`.
@discardableResult
func dispatchOverlayDismissActions(
  node: UpbNode,
  vp: Int64,
  context: SwiftUIComponentContext
) -> Bool {
  let nodeId = node.id(vp: vp)
  let event = InteractionEvent([("value", .bool(false)), ("open", .bool(false))])
  var fired = false
  for trig in ["onOpenChange", "onClose"] {
    if let protoAct = node.protoAction(forTrigger: trig, vp: vp) {
      fired = true
      handleProtoAction(
        protoAct,
        stateStore: context.stateStore,
        navigationListener: context.navigationListener,
        layoutCache: context.layoutCache,
        namespace: context.activeNamespace,
        trust: context.resolvedTrust,
        actionKey: "\(nodeId):\(trig)",
        scheduler: context.scheduler,
        event: event
      )
    } else if let payload = node.actionScriptPayload(forTrigger: trig, vp: vp) {
      fired = true
      runScriptPayload(
        payload,
        actionKey: "\(nodeId):\(trig)",
        stateStore: context.stateStore,
        navigationListener: context.navigationListener,
        layoutCache: context.layoutCache,
        namespace: context.activeNamespace,
        trust: context.resolvedTrust,
        scheduler: context.scheduler,
        rowScope: event.encodeScope()
      )
    }
  }
  return fired
}

private func dispatchNamedTriggers(
  node: UpbNode,
  triggers: [String],
  context: SwiftUIComponentContext
) {
  let vp = context.vp
  let nodeId = node.id(vp: vp)
  let primaryTrigger = triggers.first ?? "action"
  if let protoAct = node.firstProtoAction(forTriggers: triggers, vp: vp) {
    handleProtoAction(
      protoAct,
      stateStore: context.stateStore,
      navigationListener: context.navigationListener,
      layoutCache: context.layoutCache,
      namespace: context.activeNamespace,
      trust: context.resolvedTrust,
      actionKey: "\(nodeId):\(primaryTrigger)",
      scheduler: context.scheduler
    )
  } else {
    for trig in triggers {
      if let payload = node.actionScriptPayload(forTrigger: trig, vp: vp) {
        runScriptPayload(
          payload,
          actionKey: "\(nodeId):\(trig)",
          stateStore: context.stateStore,
          navigationListener: context.navigationListener,
          layoutCache: context.layoutCache,
          namespace: context.activeNamespace,
          trust: context.resolvedTrust,
          scheduler: context.scheduler
        )
        break
      }
    }
  }
  StateChangeDrain.drainAfterUserInteraction(on: context.stateStore)
}

@ViewBuilder
private func renderIOSPrimaryActionPill(
  node: UpbNode,
  context: SwiftUIComponentContext
) -> some View {
  let vp = context.vp
  let rawIcon: String = {
    if let boundKey = node.stateBinding(key: "primaryActionIcon", vp: vp), !boundKey.isEmpty {
      if let evaluated = context.observedControlState(boundKey)
        ?? context.stateStore.getState(key: boundKey),
        !evaluated.isEmpty
      {
        return evaluated
      }
      return boundKey
    }
    return node.componentProp("primaryActionIcon", vp: vp) ?? ""
  }()
  let label: String = {
    if let boundKey = node.stateBinding(key: "primaryActionLabel", vp: vp), !boundKey.isEmpty {
      if let evaluated = context.observedControlState(boundKey)
        ?? context.stateStore.getState(key: boundKey),
        !evaluated.isEmpty
      {
        return evaluated
      }
      return boundKey
    }
    return node.componentProp("primaryActionLabel", vp: vp) ?? ""
  }()
  let resolvedIcon: String = {
    guard !rawIcon.isEmpty else { return "" }
    if let tokenVal = context.viewportState.getThemeVariable(key: rawIcon), !tokenVal.isEmpty {
      return SemanticIcons.resolveSFSymbol(tokenVal)
    }
    return SemanticIcons.resolveSFSymbol(rawIcon)
  }()

  let pillContent = HStack(spacing: 6) {
    if !resolvedIcon.isEmpty {
      Image(systemName: resolvedIcon)
        .font(.system(size: 15, weight: .semibold))
    }
    if !label.isEmpty {
      Text(label)
        .font(.system(size: 15, weight: .semibold))
    }
  }
  .foregroundColor(aetherThemeColors().primary)
  .padding(.horizontal, 12)
  .padding(.vertical, 7)

  Button(action: {
    dispatchNamedTriggers(node: node, triggers: ["onPrimaryAction"], context: context)
  }) {
    if #available(iOS 26.0, macOS 26.0, *) {
      pillContent.glassEffect(.regular.interactive(), in: Capsule())
    } else {
      pillContent.background(.ultraThinMaterial, in: Capsule())
    }
  }
  .buttonStyle(.plain)
  .accessibilityLabel(label.isEmpty ? resolvedIcon : label)
}

// MARK: - Popover API

/// `popover_mode`: how a popover opens and closes (HTML `popover`). Mirrors Android `PopoverMode`.
internal enum PopoverMode: Equatable {
  /// Light-dismissed by a tap outside.
  case auto
  /// Closed only by a target action.
  case manual
  /// Like `auto` (tooltip-style hints).
  case hint
}

/// The popover mode a `popover_mode` value names, or nil for none. The core already maps a bare
/// `popover` to "auto"; any other non-empty value is "manual", the HTML invalid-value default.
/// Mirrors Android `popoverModeOf`.
internal func popoverMode(of raw: String) -> PopoverMode? {
  guard !raw.isEmpty else { return nil }
  switch raw.trimmingCharacters(in: .whitespaces).lowercased() {
  case "": return nil
  case "auto": return .auto
  case "hint": return .hint
  default: return .manual
  }
}

/// The StateStore key holding whether popover `id` is open ("true" / "false"). Mirrors Android.
internal func popoverOpenStateKey(_ id: String) -> String {
  "popover.\(id).open"
}

/// Whether a popover is open after an invoker's `popover_target_action` runs on it: "show" opens,
/// "hide" closes, anything else ("toggle", the default) flips `isOpen`. Mirrors Android
/// `nextPopoverOpenState`.
internal func nextPopoverOpenState(action: String, isOpen: Bool) -> Bool {
  switch action.trimmingCharacters(in: .whitespaces).lowercased() {
  case "show": return true
  case "hide": return false
  default: return !isOpen
  }
}

/// How long after a light dismiss a toggle of the same popover is taken as the tap that dismissed
/// it (Android `POPOVER_LIGHT_DISMISS_GRACE_MS`): browsers exclude the invoker from light dismiss.
internal let popoverLightDismissGraceSeconds: TimeInterval = 0.3

/// Light-dismiss times of popovers, by id. Mirrors Android `PopoverLightDismiss`.
internal final class PopoverLightDismiss: @unchecked Sendable {
  static let shared = PopoverLightDismiss()
  private let lock = NSLock()
  private var dismissedAt: [String: TimeInterval] = [:]

  func markDismissed(_ id: String, now: TimeInterval = ProcessInfo.processInfo.systemUptime) {
    lock.lock()
    defer { lock.unlock() }
    dismissedAt[id] = now
  }

  /// Whether a toggle of `id` at `now` follows its light dismiss within the grace window.
  func justDismissed(_ id: String, now: TimeInterval = ProcessInfo.processInfo.systemUptime)
    -> Bool
  {
    lock.lock()
    defer { lock.unlock() }
    guard let at = dismissedAt.removeValue(forKey: id) else { return false }
    let elapsed = now - at
    return elapsed >= 0 && elapsed <= popoverLightDismissGraceSeconds
  }
}

/// Runs an invoker's `popover_target_id` / `popover_target_action` (HTML `popovertarget`): shows,
/// hides or toggles the popover the id names by writing `popoverOpenStateKey`. Returns false when
/// the node targets nothing, or the target is not a popover. Mirrors Android
/// `performPopoverTargetAction`.
@discardableResult
internal func performPopoverTargetAction(node: UpbNode, vp: Int64, stateStore: StateStore) -> Bool {
  guard node.isValid, vp != 0 else { return false }
  let targetId = node.popoverTargetId(vp: vp)
  guard !targetId.isEmpty else { return false }
  let target = upbFindById(vp: vp, id: targetId)
  guard target.isValid, popoverMode(of: target.popoverMode(vp: vp)) != nil else { return false }
  let key = popoverOpenStateKey(targetId)
  let isOpen = stateStore.getState(key: key) == "true"
  let action = node.popoverTargetAction(vp: vp)
  let isToggle =
    action.isEmpty || action.trimmingCharacters(in: .whitespaces).lowercased() == "toggle"
  if isToggle && !isOpen && PopoverLightDismiss.shared.justDismissed(targetId) {
    return true
  }
  let next = nextPopoverOpenState(action: action, isOpen: isOpen)
  if next != isOpen {
    stateStore.setState(key: key, value: next ? "true" : "false")
  }
  return true
}

/// A node with `popover_mode`: nothing while closed; while `popoverOpenStateKey` is "true",
/// `content` (the node itself) centered above the page, the UA popover style (`inset: 0; margin:
/// auto`), in a transparent full-screen cover. An `auto` / `hint` popover is light-dismissed by a
/// tap outside it; a `manual` one only closes through a target action (the cover keeps the page
/// below from taking taps while it is open, where Android's lets them through). A popover without a
/// background gets the UA's surface fill. Mirrors Android `RenderPopoverNode`.
internal struct PopoverContainer<Content: View>: View {
  let node: UpbNode
  let vp: Int64
  let mode: PopoverMode
  let hasBackground: Bool
  let stateStore: StateStore
  @ViewBuilder let content: () -> Content

  var body: some View {
    let id = node.id(vp: vp)
    NodeDependencyScope(scopeId: "\(id):popover", observesInvalidation: true) {
      presenter(id: id, isOpen: stateStore.observedState(key: popoverOpenStateKey(id)) == "true")
    }
  }

  private func presenter(id: String, isOpen: Bool) -> some View {
    let key = popoverOpenStateKey(id)
    let stateStore = stateStore
    let lightDismiss = mode != .manual
    let close: () -> Void = {
      stateStore.setState(key: key, value: "false")
      StateChangeDrain.drainAfterUserInteraction(on: stateStore)
    }
    let binding = Binding<Bool>(
      get: { isOpen },
      set: { open in
        if !open && lightDismiss { close() }
      })
    #if os(iOS)
      return Color.clear
        .frame(width: 0, height: 0)
        .fullScreenCover(isPresented: binding) {
          ZStack {
            if lightDismiss {
              Color.black.opacity(0.001)
                .ignoresSafeArea()
                .onTapGesture {
                  PopoverLightDismiss.shared.markDismissed(id)
                  close()
                }
            }
            popoverBody
          }
          .modifier(ClearCoverBackground())
        }
        // Popovers appear in place, without the cover's slide-up.
        .transaction { $0.disablesAnimations = true }
    #else
      return Color.clear
        .frame(width: 0, height: 0)
        .popover(isPresented: binding) {
          popoverBody
        }
    #endif
  }

  @ViewBuilder
  private var popoverBody: some View {
    if hasBackground {
      content()
    } else {
      content().background(aetherThemeColors().surface)
    }
  }
}

#if os(iOS)
  /// A transparent backdrop for the popover's full-screen cover.
  private struct ClearCoverBackground: ViewModifier {
    func body(content: Content) -> some View {
      content.presentationBackground(.clear)
    }
  }
#endif
