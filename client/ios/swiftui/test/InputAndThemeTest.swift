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

// Unit coverage for the text input, form registry, router, prefetch cache and theme/token code.

import AetherProtocol
import Foundation
import SwiftUI
import XCTest
import aether_client_core_shared

@testable import aether_client_ios_sdk

/// Everything here drives the process-wide singletons (`FormRegistry`, `PrefetchManager`,
/// `Router`, `TokenResolver`) directly, so each test restores whatever global it touched.
/// Behaviour that needs a live SwiftUI host (focus movement, `onAppear` registration) is
/// exercised by the canvas suite instead.
class InputAndThemeTests: XCTestCase {

  override func setUp() {
    super.setUp()
    RuntimeEnv.shared.isDevMode = true
    MockURLProtocol.requestHandler = nil
    FormRegistry.shared.clear()
    PrefetchManager.shared.clear()
    PrefetchManager.shared.fetch = PrefetchManager.defaultFetch
  }

  override func tearDown() {
    MockURLProtocol.requestHandler = nil
    let injected = urlSessionForServerActions
    urlSessionForServerActions = URLSession.shared
    if injected !== URLSession.shared {
      injected.invalidateAndCancel()
    }
    FormRegistry.shared.clear()
    PrefetchManager.shared.clear()
    PrefetchManager.shared.fetch = PrefetchManager.defaultFetch
    super.tearDown()
  }

  // MARK: - FormRegistry

  /// A provider is read when the form is serialised, so the registry never holds a copy of the
  /// text, and `unregister(nodeId:)` drops every slot the node registered.
  func testFormRegistryProviderReflectsLiveValueAndUnregistersByNode() {
    let registry = FormRegistry.shared
    let draft = NativeTextFieldDraft()
    draft.text = "first"
    registry.registerField(
      formId: "login", fieldName: "user", nodeId: "node_user", provider: { draft.text })
    registry.registerField(formId: "login", fieldName: "absent", provider: { nil })

    XCTAssertTrue(registry.hasField(formId: "login", fieldName: "user"))
    XCTAssertEqual(registry.getFormData(formId: "login")["user"] as? String, "first")
    XCTAssertNil(
      registry.getFormData(formId: "login")["absent"], "a nil provider contributes no entry")

    draft.text = "second"
    XCTAssertEqual(
      registry.getFormData(formId: "login")["user"] as? String, "second",
      "the provider is evaluated at serialisation time, not copied at registration")

    registry.unregister(nodeId: "node_user")
    XCTAssertFalse(registry.hasField(formId: "login", fieldName: "user"))
    XCTAssertNil(registry.getFormData(formId: "login")["user"])
    XCTAssertTrue(
      registry.hasField(formId: "login", fieldName: "absent"),
      "unregistering one node leaves other fields of the form alone")
  }

  /// A static value is refused for a password field; the label-free overload existing callers use
  /// keeps its meaning, and `unregisterField` drops a value entry.
  func testFormRegistryRefusesStaticPasswordValues() {
    let registry = FormRegistry.shared

    XCTAssertFalse(
      registry.registerField(
        formId: "login", fieldName: "password", value: "hunter2", isPassword: true))
    XCTAssertFalse(registry.hasField(formId: "login", fieldName: "password"))
    XCTAssertNil(registry.getFormData(formId: "login")["password"])

    XCTAssertTrue(
      registry.registerField(formId: "login", fieldName: "user", value: "ada", isPassword: false))
    XCTAssertEqual(registry.getFormData(formId: "login")["user"] as? String, "ada")

    registry.registerField(formId: "login", fieldName: "remember", value: true)
    XCTAssertEqual(registry.getFormData(formId: "login")["remember"] as? Bool, true)

    registry.unregisterField(formId: "login", fieldName: "remember")
    XCTAssertFalse(registry.hasField(formId: "login", fieldName: "remember"))
    XCTAssertEqual(registry.getFormData(formId: "login").count, 1)
  }

  // MARK: - NativeTextField

  /// The INPUT props are read from the arena when the view is built. Building the view must not
  /// touch the registry: registration happens on appear and is undone on disappear.
  func testNativeTextFieldSnapshotsInputPropsFromNode() {
    let stateStore = StateStore()
    let viewportState = UiViewportState()
    insertTestNodeIntoRustCore(
      viewportState: viewportState,
      parentId: "",
      node: TestNode(
        id: "pw_input",
        nodeType: .input,
        attributes: [
          "type": "password",
          "name": "password",
          "form": "login",
          "stateKey": "login.pw",
          "placeholder": "Password",
          "maxlength": "8",
          "syncDebounceMs": "150",
        ]))
    guard let node = viewportState.findNodeById("pw_input") else {
      XCTFail("pw_input node not found")
      return
    }

    let field = NativeTextField(
      node: node, stateStore: stateStore, stateKey: "login.pw", defaultValue: "")

    XCTAssertTrue(field.props.isPassword)
    XCTAssertEqual(
      field.props.formBinding,
      NativeTextFieldProps.FormBinding(formId: "login", fieldName: "password"))
    XCTAssertEqual(field.props.placeholder, "Password")
    XCTAssertEqual(field.props.maxLength, 8)
    XCTAssertEqual(field.props.syncDebounceMs, 150)
    XCTAssertTrue(field.props.syncAlways)
    XCTAssertFalse(
      FormRegistry.shared.hasField(formId: "login", fieldName: "password"),
      "nothing is registered before the field appears")
  }

  /// A node without `name`/`form` binds under its id in the implicit default form, and a plain
  /// text input is not a password field.
  func testNativeTextFieldDefaultsFormBindingToNodeId() {
    let viewportState = UiViewportState()
    insertTestNodeIntoRustCore(
      viewportState: viewportState,
      parentId: "",
      node: TestNode(id: "plain_input", nodeType: .input, attributes: ["stateKey": "plain"]))
    guard let node = viewportState.findNodeById("plain_input") else {
      XCTFail("plain_input node not found")
      return
    }

    let field = NativeTextField(
      node: node, stateStore: StateStore(), stateKey: "plain", defaultValue: "")

    XCTAssertFalse(field.props.isPassword)
    XCTAssertEqual(
      field.props.formBinding,
      NativeTextFieldProps.FormBinding(formId: "default", fieldName: "plain_input"))
    XCTAssertEqual(field.props.maxLength, 0)
  }

  // MARK: - PrefetchManager

  func testPrefetchManagerEvictsLeastRecentlyUsedBeyondEntryBound() {
    let manager = PrefetchManager.shared
    let limit = PrefetchManager.maxEntries
    let extra = 8

    for i in 0..<(limit + extra) {
      manager.store(route: "/iat/lru/\(i)", data: Data([UInt8(i & 0xFF)]))
    }

    XCTAssertEqual(manager.cachedRoutes.count, limit)
    for i in 0..<extra {
      XCTAssertNil(manager.prefetched(route: "/iat/lru/\(i)"), "oldest routes are evicted first")
    }
    XCTAssertEqual(
      manager.prefetched(route: "/iat/lru/\(limit + extra - 1)"),
      Data([UInt8((limit + extra - 1) & 0xFF)]))
  }

  /// Reading a route through `prefetched(route:)` makes it recently used, so the next eviction
  /// takes the route that has gone longest without a read.
  func testPrefetchedReadProtectsRouteFromEviction() {
    let manager = PrefetchManager.shared
    let limit = PrefetchManager.maxEntries

    for i in 0..<limit {
      manager.store(route: "/iat/touch/\(i)", data: Data([1]))
    }
    XCTAssertNotNil(manager.prefetched(route: "/iat/touch/0"))
    manager.store(route: "/iat/touch/\(limit)", data: Data([1]))

    XCTAssertNotNil(
      manager.prefetched(route: "/iat/touch/0"), "a just-read route is not the victim")
    XCTAssertNil(manager.prefetched(route: "/iat/touch/1"))
    XCTAssertEqual(manager.cachedRoutes.count, limit)
  }

  func testPrefetchManagerHonoursByteBudget() {
    let manager = PrefetchManager.shared
    let overHalf = Data(count: PrefetchManager.maxTotalBytes / 2 + 1)

    manager.store(route: "/iat/bytes/a", data: overHalf)
    manager.store(route: "/iat/bytes/b", data: overHalf)
    XCTAssertNil(
      manager.prefetched(route: "/iat/bytes/a"),
      "two entries over half the budget cannot coexist; the older one goes")
    XCTAssertNotNil(manager.prefetched(route: "/iat/bytes/b"))

    manager.store(route: "/iat/bytes/huge", data: Data(count: PrefetchManager.maxTotalBytes + 1))
    XCTAssertNil(
      manager.prefetched(route: "/iat/bytes/huge"),
      "a response larger than the whole budget is never cached")
    XCTAssertNotNil(
      manager.prefetched(route: "/iat/bytes/b"), "an oversized response evicts nothing")
  }

  func testPrefetchedPeeksAndConsumeRemoves() {
    let manager = PrefetchManager.shared
    let payload = Data("layout-bytes".utf8)

    manager.store(route: " /iat/consume ", data: payload)

    XCTAssertEqual(manager.prefetched(route: "/iat/consume"), payload, "routes are trimmed")
    XCTAssertEqual(manager.prefetched(route: "/iat/consume"), payload, "peeking keeps the entry")
    XCTAssertEqual(manager.consume(route: "/iat/consume"), payload)
    XCTAssertNil(manager.prefetched(route: "/iat/consume"))
    XCTAssertNil(manager.consume(route: "/iat/consume"))
    XCTAssertNil(manager.prefetched(route: ""))
    XCTAssertFalse(manager.cachedRoutes.contains("/iat/consume"))
  }

  /// Counts the fetches `PrefetchManager` starts and holds each one in flight until `release()`:
  /// the de-duplication guarantee is about what happens while a fetch is outstanding, so the test
  /// has to decide when it ends.
  private final class GatedFetcher: @unchecked Sendable {
    let started = XCTestExpectation(description: "fetch started")
    private let lock = NSLock()
    private var calls = 0
    private var released = false

    init() {
      started.assertForOverFulfill = false
    }

    var callCount: Int {
      lock.lock()
      defer { lock.unlock() }
      return calls
    }

    private var isReleased: Bool {
      lock.lock()
      defer { lock.unlock() }
      return released
    }

    func release() {
      lock.lock()
      released = true
      lock.unlock()
    }

    /// Counts one fetch and fulfils `started`; returns the 1-based call number.
    @discardableResult
    func recordCall() -> Int {
      lock.lock()
      calls += 1
      let call = calls
      lock.unlock()
      started.fulfill()
      return call
    }

    func fetch(_ request: URLRequest, body: Data) async throws -> (Data, URLResponse) {
      recordCall()
      while !isReleased {
        try await Task.sleep(nanoseconds: 5_000_000)
      }
      let response = HTTPURLResponse(
        url: request.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
      return (body, response)
    }
  }

  /// Spins the main run loop until `condition` holds or `timeout` elapses.
  private func spinUntil(timeout: TimeInterval, _ condition: () -> Bool) {
    let deadline = Date().addingTimeInterval(timeout)
    while !condition() && Date() < deadline {
      RunLoop.current.run(until: Date().addingTimeInterval(0.02))
    }
  }

  /// The press gesture calls `prefetch(route:)` on every touch-down. Repeated calls for a route
  /// that is in flight, and later for one that is cached and fresh, start no second fetch.
  func testPrefetchDeduplicatesInFlightRequestsAndCachesBytes() {
    let manager = PrefetchManager.shared
    let route = "/iat/prefetch/dedup"
    let body = Data("prefetched-layout".utf8)
    let gate = GatedFetcher()
    manager.fetch = { request in try await gate.fetch(request, body: body) }

    manager.prefetch(route: "   ")
    for _ in 0..<5 {
      manager.prefetch(route: route)
    }
    XCTAssertTrue(manager.prefetchedRoutes.contains(route))
    XCTAssertFalse(manager.prefetchedRoutes.contains(""))

    wait(for: [gate.started], timeout: 10)
    // Give any duplicate task the chance to reach the fetcher before counting.
    RunLoop.current.run(until: Date().addingTimeInterval(0.2))
    XCTAssertEqual(gate.callCount, 1, "calls made while a fetch is in flight are coalesced")
    XCTAssertNil(manager.prefetched(route: route), "nothing is cached until the fetch completes")
    XCTAssertFalse(manager.cachedRoutes.contains(route))

    gate.release()
    spinUntil(timeout: 10) { manager.prefetched(route: route) != nil }
    XCTAssertEqual(manager.prefetched(route: route), body)
    XCTAssertTrue(manager.cachedRoutes.contains(route))

    // Fresh in the cache: further warm-ups are free.
    for _ in 0..<3 {
      manager.prefetch(route: route)
    }
    RunLoop.current.run(until: Date().addingTimeInterval(0.2))
    XCTAssertEqual(gate.callCount, 1, "a fresh cache entry is not fetched again")
    XCTAssertEqual(manager.consume(route: route), body)
  }

  /// A fetch that fails caches nothing, and the route can be warmed again afterwards.
  func testFailedPrefetchCachesNothingAndCanBeRetried() {
    let manager = PrefetchManager.shared
    let route = "/iat/prefetch/failing"
    let attempts = GatedFetcher()
    attempts.release()
    manager.fetch = { request in
      let attempt = attempts.recordCall()
      let status = attempt == 1 ? 500 : 200
      let response = HTTPURLResponse(
        url: request.url!, statusCode: status, httpVersion: nil, headerFields: nil)!
      return (Data("attempt-\(attempt)".utf8), response)
    }

    manager.prefetch(route: route)
    wait(for: [attempts.started], timeout: 10)
    XCTAssertEqual(attempts.callCount, 1)
    XCTAssertNil(manager.prefetched(route: route), "a non-2xx response is not cached")
    XCTAssertTrue(manager.prefetchedRoutes.contains(route), "the route still counts as requested")

    // The failed task leaves the in-flight set once it unwinds; until then a new request is
    // coalesced, so keep asking until the manager starts the second fetch.
    spinUntil(timeout: 10) {
      manager.prefetch(route: route)
      return attempts.callCount >= 2
    }
    XCTAssertEqual(attempts.callCount, 2)
    spinUntil(timeout: 10) { manager.prefetched(route: route) != nil }
    XCTAssertEqual(manager.prefetched(route: route), Data("attempt-2".utf8))
  }

  // MARK: - Router

  func testRouterReplaceLastReplacesTopWithoutTouchingForwardStack() {
    let router = Router.shared
    let savedHistory = router.history
    let savedForward = router.forwardStack
    defer {
      router.history = savedHistory
      router.forwardStack = savedForward
    }

    router.clear()
    router.push("/a")
    router.push("/b")
    router.pop()
    XCTAssertEqual(router.forwardStack, ["/b"])

    router.replaceLast(with: "/c")
    XCTAssertEqual(router.history, ["/c"])
    XCTAssertEqual(router.currentRoute, "/c")
    XCTAssertEqual(
      router.forwardStack, ["/b"], "replacing the current route is not a new navigation")

    router.clear()
    router.forwardStack = ["/stale"]
    router.replaceLast(with: "/first")
    XCTAssertEqual(router.history, ["/first"], "with nothing to replace, the route is pushed")
    XCTAssertTrue(router.forwardStack.isEmpty, "and the push clears the forward stack as push does")
  }

  func testRouterReplaceLastIfPresentIsANoOpOnEmptyHistory() {
    let router = Router.shared
    let savedHistory = router.history
    let savedForward = router.forwardStack
    defer {
      router.history = savedHistory
      router.forwardStack = savedForward
    }

    router.clear()
    XCTAssertFalse(router.replaceLastIfPresent(with: "/x"))
    XCTAssertTrue(router.history.isEmpty)
    XCTAssertNil(router.currentRoute)

    router.push("/a")
    router.push("/b")
    XCTAssertTrue(router.replaceLastIfPresent(with: "/c"))
    XCTAssertEqual(router.history, ["/a", "/c"])
  }

  // MARK: - Theme

  func testColorSchemeAndShapesAreEquatable() {
    XCTAssertEqual(AetherColorScheme(), AetherColorScheme())
    XCTAssertNotEqual(AetherColorScheme(), AetherColorScheme(primary: .red))
    XCTAssertEqual(Shapes(), Shapes())
    XCTAssertNotEqual(Shapes(), Shapes(medium: 20))
  }

  /// Two modifiers built against the same token generation compare equal, so SwiftUI can skip
  /// the re-application; a bundle (re)load makes a new modifier unequal to an old one.
  func testThemeModifierEqualityTracksTokenGeneration() {
    let before = ThemeModifier()
    XCTAssertEqual(before, ThemeModifier())

    TokenResolver.shared.invalidateCache()

    let after = ThemeModifier()
    XCTAssertNotEqual(before, after)
    XCTAssertEqual(after, ThemeModifier())
  }

  // MARK: - TokenResolver

  /// Loads a bundle whose keys are namespaced to this suite: the core's token maps are
  /// process-global and additive, so keys must not collide with other tests.
  private func loadBundle(
    hash: String, colors: [String: String] = [:], dimensions: [String: Float] = [:]
  ) {
    var bundle = Aetherux_Protocol_DesignTokens()
    bundle.tokenHash = hash
    for (key, hex) in colors {
      var token = Aetherux_Protocol_DesignToken()
      token.key = key
      token.type = "color"
      token.stringVal = hex
      bundle.tokens.append(token)
    }
    for (key, dp) in dimensions {
      var token = Aetherux_Protocol_DesignToken()
      token.key = key
      token.type = "dimension"
      token.floatVal = dp
      bundle.tokens.append(token)
    }
    TokenResolver.shared.loadBundle(bundle)
  }

  func testResolveShapesReadsCornerRadiusTokens() {
    loadBundle(
      hash: "iat-shapes-\(UUID().uuidString)",
      dimensions: [
        "shape-small": 6,
        "shape-medium": 14,
      ])

    let shapes = TokenResolver.shared.resolveShapes()

    XCTAssertEqual(shapes.small, 6)
    XCTAssertEqual(shapes.medium, 14, "the shape-<size> slot is honoured")
    XCTAssertEqual(shapes.large, Shapes().large, "undefined slots keep the default radius")
    XCTAssertEqual(shapes.none, Shapes().none)
    XCTAssertNotEqual(shapes, Shapes())
    XCTAssertEqual(TokenResolver.shared.resolveShapes(), shapes, "memoised per token generation")
  }

  /// `ColorValue` is a oneof: a message carries a literal `argb` or a token key, never both. A
  /// literal renders as-is; a key the bundle does not know resolves to transparent, which is what
  /// the Rust core yields for the same message; and a bare key lookup returns its fallback.
  func testUnknownColorKeyFallsBackToTransparentAndBareKeyToFallback() {
    let missingKey = "test.iat.color.missing.\(UUID().uuidString)"
    let resolver = TokenResolver.shared

    var literal = Aetherux_Protocol_ColorValue()
    literal.argb = 0xFF33_6699
    XCTAssertEqual(resolver.resolveColor(literal), Color(argb: 0xFF33_6699))

    var unknown = Aetherux_Protocol_ColorValue()
    unknown.tokenKey = missingKey
    XCTAssertEqual(unknown.argb, 0, "setting the key clears the literal: the fields are a oneof")
    XCTAssertEqual(resolver.resolveColor(unknown), .clear)

    XCTAssertEqual(resolver.resolveColor(key: missingKey, fallback: .orange), .orange)
    XCTAssertEqual(resolver.resolveColor(key: missingKey, isDark: true, fallback: .orange), .orange)
  }

  /// The colour memo is keyed by appearance: a `<key>.dark` variant wins in dark appearance and a
  /// light lookup made afterwards still returns the light value.
  func testColorResolutionIsAppearanceAware() {
    loadBundle(
      hash: "iat-colors-\(UUID().uuidString)",
      colors: [
        "test.iat.color.brand": "#3B82F6",
        "test.iat.color.brand.dark": "#1E3A8A",
        "test.iat.color.plain": "#112233",
      ])
    let resolver = TokenResolver.shared

    XCTAssertEqual(resolver.resolveColor(key: "test.iat.color.brand"), Color(argb: 0xFF3B_82F6))
    XCTAssertEqual(
      resolver.resolveColor(key: "test.iat.color.brand", isDark: true), Color(argb: 0xFF1E_3A8A))
    XCTAssertEqual(
      resolver.resolveColor(key: "test.iat.color.brand", isDark: false), Color(argb: 0xFF3B_82F6),
      "the dark lookup must not poison the light entry")
    XCTAssertEqual(
      resolver.resolveColor(key: "test.iat.color.plain", isDark: true), Color(argb: 0xFF11_2233),
      "without a dark variant both appearances share the one value")

    var typed = Aetherux_Protocol_ColorValue()
    typed.tokenKey = "test.iat.color.plain"
    XCTAssertEqual(
      resolver.resolveColor(typed), Color(argb: 0xFF11_2233),
      "a typed value with a known key resolves to the token")
  }

  /// `loadBundle` drops the memo and bumps the generation, so a colour that changes between
  /// bundles is re-read rather than served from the previous bundle's cache.
  func testLoadBundleInvalidatesColorMemo() {
    let key = "test.iat.color.rebundled.\(UUID().uuidString.prefix(8))"
    let resolver = TokenResolver.shared

    loadBundle(hash: "iat-rebundle-1-\(key)", colors: [key: "#010203"])
    let generation = resolver.cacheGeneration
    XCTAssertEqual(resolver.resolveColor(key: key), Color(argb: 0xFF01_0203))

    loadBundle(hash: "iat-rebundle-2-\(key)", colors: [key: "#0A0B0C"])
    XCTAssertGreaterThan(resolver.cacheGeneration, generation)
    XCTAssertEqual(resolver.resolveColor(key: key), Color(argb: 0xFF0A_0B0C))
  }

  func testParseColorAndResolveThemeColorSupportCssVarsAndFallbacks() {
    let key = "color-mermaid-test-\(UUID().uuidString.prefix(8))"
    let cssVar = "--\(key)"
    loadBundle(
      hash: "iat-css-vars-\(key)",
      colors: [
        key: "#2563EB",
        "\(key).dark": "#60A5FA",
      ])

    // Known CSS variable resolves via canonical token key in light and dark modes.
    XCTAssertEqual(
      resolveThemeColor("var(\(cssVar))", isDark: false),
      Color(argb: 0xFF25_63EB))
    XCTAssertEqual(
      resolveThemeColor("var(\(cssVar))", isDark: true),
      Color(argb: 0xFF60_A5FA))
    XCTAssertEqual(
      parseColor(hex: "var(\(cssVar), #FF0000)"),
      Color(argb: 0xFF25_63EB),
      "a resolved CSS variable takes precedence over its fallback")

    // Unknown CSS variable reads and applies the fallback after the comma.
    XCTAssertEqual(
      parseColor(hex: "var(--unknown-token-\(key), #FF0000)"),
      parseColor(hex: "#FF0000"))
    XCTAssertEqual(
      resolveThemeColor("var(--unknown-token-\(key), #00FF00)"),
      parseColor(hex: "#00FF00"))
    XCTAssertEqual(
      resolveThemeColor("var(--unknown-outer-\(key), var(--unknown-inner-\(key), #00f))"),
      parseColor(hex: "#0000FF"))
  }

  // MARK: - LayoutResponseHeader

  /// The pre-core header read names only the fields it wants. It is pinned against the generated
  /// `LayoutResponse` in both directions, so a renumbered field cannot silently detach it.
  func testLayoutResponseHeaderReadsHashesAndInlineTokensWithoutTheRestOfTheEnvelope() throws {
    var bundle = Aetherux_Protocol_DesignTokens()
    bundle.tokenHash = "iat-header-tok"
    var token = Aetherux_Protocol_DesignToken()
    token.key = "test-iat-header-color"
    token.type = "color"
    token.stringVal = "#ABCDEF"
    bundle.tokens.append(token)
    let tokenBytes = try bundle.serializedData()

    // A screen large enough that copying it would be the dominant cost of the old full decode.
    var root = Aetherux_Protocol_UINode()
    root.id = "root"
    root.type = .box
    root.children = (0..<2000).map { i in
      var n = Aetherux_Protocol_UINode()
      n.id = "n\(i)"
      n.type = .text
      n.textValue = String(repeating: "x", count: 96)
      return n
    }
    var screen = Aetherux_Protocol_UIScreen()
    screen.root = root

    var op = Aetherux_Protocol_StatePatchOperation()
    op.statePath = "/user/name"
    op.value.stringValue = "Ada"
    var response = Aetherux_Protocol_LayoutResponse()
    response.lfh = "lfh-1"
    response.visualTree = TestLinker.link(screen)
    response.dynamicState = Data(repeating: 0x7B, count: 4096)
    response.styles = String(repeating: ".card{color:red}", count: 512)
    response.stylesHash = "iat-header-sty"
    response.tokens = tokenBytes
    response.tokensHash = "iat-header-tok"
    response.stateDelta.operations = Array(repeating: op, count: 200)
    response.stateVersion = "7"
    response.initialEntities = Data(repeating: 0x01, count: 2048)
    let envelope = try response.serializedData()
    XCTAssertGreaterThan(envelope.count, 100_000, "the fixture is a real-sized envelope")

    let header = try XCTUnwrap(LayoutResponseHeader(layoutBytes: envelope))
    XCTAssertEqual(header.stylesHash, "iat-header-sty")
    XCTAssertEqual(header.tokensHash, "iat-header-tok")
    XCTAssertEqual(header.tokens, tokenBytes)
    XCTAssertEqual(
      try Aetherux_Protocol_DesignTokens(serializedBytes: XCTUnwrap(header.tokens)).tokenHash,
      "iat-header-tok", "the inline bundle comes back byte for byte")
    // A truncated envelope is rejected rather than read as a partial header.
    XCTAssertNil(LayoutResponseHeader(layoutBytes: envelope.prefix(envelope.count - 1)))
    // Field 5 with the wrong wire type (varint instead of length-delimited) is corrupt.
    XCTAssertNil(LayoutResponseHeader(layoutBytes: Data([0x28, 0x01])))
    // A string field carrying invalid UTF-8 is corrupt.
    XCTAssertNil(LayoutResponseHeader(layoutBytes: Data([0x2A, 0x01, 0xFF])))
    // Field number 0 is never valid.
    XCTAssertNil(LayoutResponseHeader(layoutBytes: Data([0x00, 0x00])))
    // An unknown group (field 99, nested group 3 inside) is stepped over to its end record, and
    // the header field after it still reads.
    var grouped = Data([0x9B, 0x06, 0x1B, 0x08, 0x01, 0x1C, 0x9C, 0x06])
    grouped.append(contentsOf: [0x2A, 0x02, 0x68, 0x69])
    XCTAssertEqual(LayoutResponseHeader(layoutBytes: grouped)?.stylesHash, "hi")
    // A group whose end record names a different field is corrupt.
    XCTAssertNil(LayoutResponseHeader(layoutBytes: Data([0x9B, 0x06, 0xA4, 0x06])))
    // An empty buffer is a bare payload with no envelope fields.
    XCTAssertEqual(LayoutResponseHeader(layoutBytes: Data()), LayoutResponseHeader())

    // Absent fields read as absent: no tokens means `nil`, not an empty bundle to load.
    var bare = Aetherux_Protocol_LayoutResponse()
    bare.visualTree = response.visualTree
    let bareHeader = try XCTUnwrap(LayoutResponseHeader(layoutBytes: bare.serializedData()))
    XCTAssertNil(bareHeader.tokens)
    XCTAssertEqual(bareHeader.stylesHash, "")
    XCTAssertEqual(bareHeader.tokensHash, "")

    // A bare `UIScreen` is what `applySerializedLayout` also accepts; one that sets no field the
    // envelope shares a number with decodes as an empty header rather than failing, and a
    // truncated buffer is rejected.
    var screenWithField18 = screen
    screenWithField18.screenID = "screen-main"
    screenWithField18.prefetchDefault = .none
    let screenHeader = try XCTUnwrap(
      LayoutResponseHeader(layoutBytes: screenWithField18.serializedData()))
    XCTAssertNil(screenHeader.tokens)
    XCTAssertEqual(screenHeader.stylesHash, "")
    XCTAssertFalse(
      screenHeader.isTrusted,
      "bare UIScreen with field 18 (prefetch_default) must not decode as a trusted LayoutResponse")
    XCTAssertNil(LayoutResponseHeader(layoutBytes: Data([0x2A, 0x10, 0x01])))

    var trustedResp = response
    trustedResp.isTrusted = true
    let trustedHeader = try XCTUnwrap(
      LayoutResponseHeader(layoutBytes: trustedResp.serializedData()))
    XCTAssertTrue(trustedHeader.isTrusted)
  }
}
