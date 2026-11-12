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
import SwiftUI
import UIKit
import XCTest
import aether_client_core_shared

@testable import aether_client_ios_sdk

/// Intercepts `URLSession` requests during `LessonInteractionTest` so declarative resources
/// (`/resources/initial_feed.json`) and server actions (`/resources/mutation_ack.json`) are
/// served from `apps/aetherux/src/resources/*` in `TEST_SRCDIR`, returning HTTP 404 for unknown
/// endpoints (such as the simulated 404 endpoint in Lesson 16).
private final class LessonURLProtocol: URLProtocol {
  nonisolated(unsafe) static var resourcesByPath: [String: Data] = [:]
  nonisolated(unsafe) static var requestedPaths: [String] = []
  private static let lock = NSLock()

  static func recordPath(_ path: String) {
    lock.lock()
    requestedPaths.append(path)
    lock.unlock()
  }

  static func resetPaths() {
    lock.lock()
    requestedPaths.removeAll()
    lock.unlock()
  }

  static func snapshotPaths() -> [String] {
    lock.lock()
    defer { lock.unlock() }
    return requestedPaths
  }

  override class func canInit(with request: URLRequest) -> Bool {
    return true
  }

  override class func canonicalRequest(for request: URLRequest) -> URLRequest {
    return request
  }

  override func startLoading() {
    guard let url = request.url else {
      client?.urlProtocol(self, didFailWithError: URLError(.badURL))
      return
    }
    let path = url.path
    Self.recordPath(path)
    if let body = Self.resourcesByPath[path] {
      let response = HTTPURLResponse(
        url: url,
        statusCode: 200,
        httpVersion: "HTTP/1.1",
        headerFields: ["Content-Type": "application/json"]
      )!
      client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
      client?.urlProtocol(self, didLoad: body)
      client?.urlProtocolDidFinishLoading(self)
    } else {
      let response = HTTPURLResponse(
        url: url,
        statusCode: 404,
        httpVersion: "HTTP/1.1",
        headerFields: ["Content-Type": "text/plain"]
      )!
      client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
      client?.urlProtocol(self, didLoad: Data("HTTP 404 Not Found".utf8))
      client?.urlProtocolDidFinishLoading(self)
    }
  }

  override func stopLoading() {}
}

/// End-to-end tap-level lesson interaction tests for the AetherUX Showcase routes on iOS.
///
/// Mirrors the Flutter (`route_interaction_test.dart`) and Android (`LessonInteractionTest.kt`)
/// lesson interaction suites: mounts each compiled `.pb` golden route inside a hosted
/// `UiViewportCanvas`, drives user interactions through the SDK's real control and click handlers
/// (`FlatNodeActions.click`, `commitControlChange`, `NativeTextField.performSubmit`), verifies the
/// resulting arena tree and state mutations, and writes mid-flow PNG screenshots to
/// `TEST_UNDECLARED_OUTPUTS_DIR`.
@MainActor
final class LessonInteractionTest: XCTestCase {

  private static let viewportBounds = CGRect(x: 0, y: 0, width: 390, height: 844)

  private final class TestNavListener: NavigationListener, @unchecked Sendable {
    var onRouteRequested: ((String, Bool) -> Void)?
    private(set) var history: [(url: String, replace: Bool)] = []
    private(set) var transitions: [String?] = []

    func onNavigate(url: String, replace: Bool) {
      history.append((url: url, replace: replace))
      transitions.append(nil)
      onRouteRequested?(url, replace)
    }

    func onNavigate(url: String, replace: Bool, transition: String?) {
      history.append((url: url, replace: replace))
      transitions.append(transition)
      onRouteRequested?(url, replace)
    }

    func onTitleChanged(title: String) {}

    func onOpenOrigin(url: String) -> Bool {
      return false
    }
  }

  private var routeBytes: [String: Data] = [:]
  private var mockJsonByRoute: [String: Data] = [:]
  private var window: UIWindow!
  private var hostingController: UIHostingController<AnyView>!
  private var viewportState: UiViewportState!
  private var stateStore: StateStore!
  private var layoutCache: LayoutCache!
  private var navListener: TestNavListener!
  private var savedBaseURL: URL!
  private var savedDevMode: Bool = true
  private(set) var currentRoute: String = ""
  private var inputFieldsByNodeId: [String: NativeTextField] = [:]

  override func setUp() async throws {
    try await super.setUp()
    UIView.setAnimationsEnabled(false)
    FastTextFontRegistry.ensureInitialized()
    ResourceCacheManager.shared.clear()
    FastTextRenderProbe.reset()
    inputFieldsByNodeId = [:]

    savedBaseURL = RuntimeEnv.shared.baseURL
    savedDevMode = RuntimeEnv.shared.isDevMode
    RuntimeEnv.shared.baseURL = URL(string: "https://aether.local")!
    RuntimeEnv.shared.isDevMode = true

    routeBytes = [:]
    for suffix in GoldenRoutes.suffixes {
      let (name, data) = try GoldenRoutes.load(suffix: suffix)
      routeBytes[name] = data
    }
    loadCorpusResourcesAndMocks()

    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [LessonURLProtocol.self]
    urlSessionForServerActions = URLSession(configuration: config)
    LessonURLProtocol.resetPaths()

    viewportState = UiViewportState()
    stateStore = StateStore()
    layoutCache = LayoutCache()
    navListener = TestNavListener()
    RouteTrustRegistry.shared.register(.hostOwned, for: stateStore)

    window = UIWindow(frame: Self.viewportBounds)
    window.overrideUserInterfaceStyle = .light
    hostingController = UIHostingController(rootView: AnyView(EmptyView()))
    hostingController.view.frame = Self.viewportBounds
    window.rootViewController = hostingController
    window.makeKeyAndVisible()

    navListener.onRouteRequested = { [weak self] url, _ in
      guard let self else { return }
      var clean = url.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
      if clean.hasPrefix("jsx/") {
        clean = String(clean.dropFirst("jsx/".count))
      }
      if clean.hasSuffix(".pb") {
        clean = String(clean.dropLast(".pb".count))
      }
      guard self.routeBytes[clean] != nil else { return }
      _ = self.stateStore.resetRouteState()
      try? self.mountRoute(clean)
    }
  }

  override func tearDown() async throws {
    FastTextRenderProbe.reset()
    inputFieldsByNodeId = [:]
    urlSessionForServerActions = URLSession.shared
    RuntimeEnv.shared.baseURL = savedBaseURL
    RuntimeEnv.shared.isDevMode = savedDevMode
    UIView.setAnimationsEnabled(true)
    if let stateStore {
      RouteTrustRegistry.shared.unregister(stateStore)
    }
    hostingController?.rootView = AnyView(EmptyView())
    window?.isHidden = true
    window = nil
    hostingController = nil
    viewportState = nil
    stateStore = nil
    layoutCache = nil
    navListener = nil
    try await super.tearDown()
  }

  private func loadCorpusResourcesAndMocks() {
    mockJsonByRoute = [:]
    var resources: [String: Data] = [:]
    guard let srcDir = ProcessInfo.processInfo.environment["TEST_SRCDIR"],
      let enumerator = FileManager.default.enumerator(atPath: srcDir)
    else { return }
    let srcMarker = "/apps/aetherux/src/"
    while let element = enumerator.nextObject() as? String {
      let fullPath = "\(srcDir)/\(element)"
      if let range = element.range(of: "\(srcMarker)resources/") {
        let rel = "/resources/" + String(element[range.upperBound...])
        if let data = try? Data(contentsOf: URL(fileURLWithPath: fullPath)) {
          resources[rel] = data
        }
      } else if element.contains("\(srcMarker)jsx/") && element.hasSuffix(".mock.json") {
        let fileName = (element as NSString).lastPathComponent
        let routeName = String(fileName.dropLast(".mock.json".count))
        if let data = try? Data(contentsOf: URL(fileURLWithPath: fullPath)) {
          mockJsonByRoute[routeName] = data
        }
      }
    }
    LessonURLProtocol.resourcesByPath = resources
  }

  // MARK: - Route Lifecycle & Rendering

  private func mountRoute(_ name: String) throws {
    guard let data = routeBytes[name] else {
      XCTFail("Missing golden route bytes for \(name)")
      return
    }
    currentRoute = name
    inputFieldsByNodeId = [:]
    FastTextRenderProbe.reset()
    RouteTrustRegistry.shared.register(.hostOwned, for: stateStore)
    viewportState.syncRepeaterWindow()
    try applySerializedLayout(
      bytes: data, viewportState: viewportState, stateStore: stateStore)
    if let mockData = mockJsonByRoute[name] {
      _ = try? stateStore.applyServerActionResponse(
        contentType: "application/json",
        body: mockData,
        targetKey: nil,
        targetBinding: nil,
        isTrusted: true
      )
    }
    LfhCache.shared.syncNativeAssets()
    ensureDeviceAndFallbackLocale(in: stateStore)
    let engine = getOrCreateAotEngine(for: stateStore, layoutCache: layoutCache)
    engine.runStateDerivation(viewportState: viewportState)
    let derived = stateStore.pollStateChanges()
    if !derived.isEmpty {
      _ = try? viewportState.applyChangedKeysHandles(keys: derived.map { $0.key })
    }
    registerViewportGeneration(vp: viewportState.getRawPointerOrZero())
    ViewportRegistry.shared.register(viewportState, for: stateStore)
    let mountResourceIds = stateStore.registeredResourceIdsToFetchOnMount()
    if !mountResourceIds.isEmpty {
      fetchDeclarativeResources(
        resourceIds: mountResourceIds, stateStore: stateStore, trust: .hostOwned)
    }

    hostingController.rootView = AnyView(
      UiViewportCanvas(
        viewportState: viewportState,
        stateStore: stateStore,
        trust: .hostOwned,
        navigationListener: navListener,
        layoutCache: layoutCache
      )
      .id(name)
      .environment(\.aetherReduceMotion, true)
      .frame(width: Self.viewportBounds.width, height: Self.viewportBounds.height)
      .ignoresSafeArea()
    )
    settle(0.15)
  }

  private func materializeAllRepeaters() {
    let vp = viewportState.getRawPointerOrZero()
    guard vp != 0 else { return }
    let root = upbRoot(vp: vp)
    guard root.resolves(vp: vp) else { return }
    var repeaterHandles: [Int64] = []
    GoldenRoutes.forEachArenaNode(vp: vp, from: root) { node in
      if viewportState.repeaterPending(node.handle) > 0 {
        repeaterHandles.append(node.handle)
      }
    }
    for handle in repeaterHandles {
      _ = viewportState.materializeRepeater(handle, more: -1)
    }
  }

  private func settle(_ seconds: TimeInterval = 0.10) {
    for _ in 0..<4 {
      StateChangeDrain.drainAfterUserInteraction(on: stateStore)
      materializeAllRepeaters()
      renderUntilStable(minPasses: 2, maxPasses: 4)
      RunLoop.current.run(until: Date().addingTimeInterval(seconds / 4.0))
    }
    StateChangeDrain.drainAfterUserInteraction(on: stateStore)
    materializeAllRepeaters()
    renderUntilStable(minPasses: 2, maxPasses: 6)
  }

  private func renderUntilStable(minPasses: Int = 2, maxPasses: Int = 6) {
    guard let view = hostingController?.view else { return }
    var passes = 0
    repeat {
      view.setNeedsLayout()
      view.layoutIfNeeded()
      CATransaction.flush()
      passes += 1
      _ = CFRunLoopRunInMode(CFRunLoopMode.defaultMode, 0, true)
    } while passes < minPasses || (view.layer.needsLayout() && passes < maxPasses)
  }

  private func makeActionEnv() -> FlatActionEnv {
    FlatActionEnv(
      viewportState: viewportState,
      stateStore: stateStore,
      layoutCache: layoutCache,
      navigationListener: navListener,
      activeNamespace: "default",
      routeTrust: .hostOwned
    )
  }

  private func makeComponentContext(vp: Int64, parent: UpbNode? = nil) -> SwiftUIComponentContext {
    makeActionEnv().makeComponentContext(vp: vp, parent: parent)
  }

  // MARK: - Visible Arena Tree Inspection

  private func isSubtreeVisible(_ node: UpbNode, vp: Int64, context: SwiftUIComponentContext)
    -> Bool
  {
    guard node.resolves(vp: vp) else { return false }
    if node.hiddenVal(vp: vp) == true { return false }
    if node.inertVal(vp: vp) == true { return false }
    let nodeType = ClientNodeType.fromProtoType(node.type(vp: vp))
    if nodeType == .dialog {
      let nodeId = node.id(vp: vp)
      let vis = resolveVisibilityBinding(node: node, context: context, vp: vp) {
        stateStore.getState(key: "dialog.\(nodeId).open")
          ?? stateStore.getState(key: "modal.\(nodeId).open")
          ?? node.componentProp("visible", vp: vp)
      }
      return vis.isOpen
    }
    if nodeType == .drawer {
      let vis = resolveVisibilityBinding(node: node, context: context, vp: vp) { nil }
      return vis.isOpen
    }
    return true
  }

  private func collectVisibleNodes() -> [UpbNode] {
    materializeAllRepeaters()
    let vp = viewportState.getRawPointerOrZero()
    guard vp != 0 else { return [] }
    let root = upbRoot(vp: vp)
    guard root.resolves(vp: vp) else { return [] }
    let context = makeComponentContext(vp: vp)
    var out: [UpbNode] = []

    func walk(_ node: UpbNode) {
      guard isSubtreeVisible(node, vp: vp, context: context) else { return }
      out.append(node)
      let nodeType = ClientNodeType.fromProtoType(node.type(vp: vp))
      if nodeType == .router {
        if let active = resolveInPlaceRouteNode(router: node, vp: vp, stateStore: stateStore) {
          walk(active)
        }
        return
      }
      node.forEachChild(vp: vp) { child in
        walk(child)
      }
    }

    walk(root)
    return out
  }

  private func directText(of node: UpbNode, vp: Int64) -> String {
    if let coalesced = node.coalescedText(vp: vp), !coalesced.isEmpty {
      return coalesced
    }
    let text = node.textValue(vp: vp)
    if !text.isEmpty {
      return text
    }
    if let label = node.labelStr(vp: vp), !label.isEmpty {
      return label
    }
    if let a11y = node.a11yLabelStr(vp: vp), !a11y.isEmpty {
      return a11y
    }
    return ""
  }

  private func subtreeText(of node: UpbNode, vp: Int64, context: SwiftUIComponentContext) -> String
  {
    guard isSubtreeVisible(node, vp: vp, context: context) else { return "" }
    var parts: [String] = []
    let own = directText(of: node, vp: vp)
    if !own.isEmpty {
      parts.append(own)
    }
    node.forEachChild(vp: vp) { child in
      let childText = subtreeText(of: child, vp: vp, context: context)
      if !childText.isEmpty && childText != own {
        parts.append(childText)
      }
    }
    return parts.joined(separator: " ")
  }

  private func visibleTexts() -> [String] {
    let vp = viewportState.getRawPointerOrZero()
    guard vp != 0 else { return [] }
    var texts: [String] = []
    for node in collectVisibleNodes() {
      let nodeType = ClientNodeType.fromProtoType(node.type(vp: vp))
      switch nodeType {
      case .text, .button:
        let t = node.coalescedText(vp: vp) ?? node.textValue(vp: vp)
        if !t.isEmpty { texts.append(t) }
      case .checkbox, .switch, .radioButton, .slider:
        if let label = node.labelStr(vp: vp), !label.isEmpty { texts.append(label) }
        if let a11y = node.a11yLabelStr(vp: vp), !a11y.isEmpty { texts.append(a11y) }
      case .segmentedControl, .picker:
        for opt in node.selectOptionsList(vp: vp) where !opt.label.isEmpty {
          texts.append(opt.label)
        }
      default:
        break
      }
      if let a11y = node.a11yLabelStr(vp: vp), !a11y.isEmpty {
        texts.append(a11y)
      }
    }
    return texts
  }

  private func hasVisibleText(_ text: String, substring: Bool = false) -> Bool {
    let all = visibleTexts()
    if substring {
      return all.contains { $0.contains(text) }
    }
    return all.contains { $0 == text || $0.contains(text) }
  }

  private func countVisibleText(_ text: String) -> Int {
    let vp = viewportState.getRawPointerOrZero()
    guard vp != 0 else { return 0 }
    var count = 0
    for node in collectVisibleNodes() {
      let nodeType = ClientNodeType.fromProtoType(node.type(vp: vp))
      if nodeType == .text || nodeType == .button {
        let t = node.coalescedText(vp: vp) ?? node.textValue(vp: vp)
        if t == text {
          count += 1
        }
      }
    }
    return count
  }

  private func textOf(_ nodeId: String) -> String {
    let vp = viewportState.getRawPointerOrZero()
    guard vp != 0, let node = viewportState.findNodeById(nodeId) else {
      XCTFail("Node #\(nodeId) not found")
      return ""
    }
    let arenaText = node.coalescedText(vp: vp) ?? node.textValue(vp: vp)
    if let renderedText = FastTextRenderProbe.renderedText(for: nodeId) {
      XCTAssertEqual(
        renderedText,
        arenaText,
        "SwiftUI RenderFastTextNode output for #\(nodeId) did not update to match UPB arena text"
      )
    }
    return arenaText
  }

  // MARK: - User Interaction Helpers

  private func isInteractiveNode(_ node: UpbNode, vp: Int64) -> Bool {
    let nodeType = ClientNodeType.fromProtoType(node.type(vp: vp))
    switch nodeType {
    case .button, .checkbox, .switch, .radioButton, .segmentedControl, .picker, .slider:
      return true
    default:
      break
    }
    if node.hasAction(forTriggers: ["onTap", "onClick"], vp: vp)
      || node.protoAction(forTrigger: "onTap", vp: vp) != nil
      || node.protoAction(forTrigger: "onClick", vp: vp) != nil
    {
      return true
    }
    if let url = node.urlStr(vp: vp), !url.isEmpty {
      return true
    }
    if let href = node.componentProp("href", vp: vp), !href.isEmpty {
      return true
    }
    return false
  }

  private func tapText(_ text: String, substring: Bool = false, index: Int = 0) {
    let vp = viewportState.getRawPointerOrZero()
    XCTAssertNotEqual(vp, 0, "Viewport pointer must be non-zero")
    let context = makeComponentContext(vp: vp)
    let visible = collectVisibleNodes()

    // 1. Check segmented control options first when `text` matches an option label.
    for node in visible {
      let nodeType = ClientNodeType.fromProtoType(node.type(vp: vp))
      if nodeType == .segmentedControl {
        let options = node.selectOptionsList(vp: vp)
        if let matchedOpt = options.first(where: {
          substring ? $0.label.contains(text) : $0.label == text
        }) {
          let stateKey =
            node.inputStateKeyStr(vp: vp)
            ?? node.stateBinding(key: "value", vp: vp)
            ?? ""
          commitControlChange(
            node: node, vp: vp, stateKey: stateKey, value: matchedOpt.value, context: context)
          settle()
          return
        }
      }
    }

    // 2. Collect interactive nodes whose own or descendant text matches `text`.
    var candidates: [UpbNode] = []
    for node in visible where isInteractiveNode(node, vp: vp) {
      let own = directText(of: node, vp: vp)
      let full = subtreeText(of: node, vp: vp, context: context)
      let matches =
        substring
        ? (own.contains(text) || full.contains(text))
        : (own == text || full == text || own.contains(text))
      if matches {
        candidates.append(node)
      }
    }

    // 3. Fallback: any visible node whose own text matches `text`.
    if candidates.count <= index {
      for node in visible {
        let own = directText(of: node, vp: vp)
        let matches = substring ? own.contains(text) : (own == text || own.contains(text))
        if matches && !candidates.contains(where: { $0.handle == node.handle }) {
          candidates.append(node)
        }
      }
    }

    guard index < candidates.count else {
      XCTFail(
        "Could not find tap target #\(index) for '\(text)'. Visible texts: \(visibleTexts())")
      return
    }

    let target = candidates[index]
    let targetType = ClientNodeType.fromProtoType(target.type(vp: vp))
    if targetType == .checkbox || targetType == .switch {
      toggleControlNode(target, vp: vp, context: context)
      return
    }

    let env = makeActionEnv()
    _ = FlatNodeActions.click(env: env, vp: vp, handle: target.handle)
    settle()
  }

  private func tapNode(_ nodeId: String) {
    let vp = viewportState.getRawPointerOrZero()
    let visible = collectVisibleNodes()
    guard
      let target = visible.first(where: { node in
        let id = node.id(vp: vp)
        return id == nodeId || id.hasSuffix(":\(nodeId)")
      })
    else {
      XCTFail("Could not find visible node #\(nodeId)")
      return
    }
    let env = makeActionEnv()
    _ = FlatNodeActions.click(env: env, vp: vp, handle: target.handle)
    settle()
  }

  private func controlBoolValue(_ node: UpbNode, vp: Int64) -> Bool {
    let stateKey =
      node.stateBinding(key: "checked", vp: vp)
      ?? node.stateBinding(key: "value", vp: vp)
      ?? node.inputStateKeyStr(vp: vp)
      ?? ""
    if !stateKey.isEmpty, let s = stateStore.getState(key: stateKey) {
      return s == "true" || s == "1"
    }
    if let rendered = renderedBindingValue(
      firstOf: ["checked", "value"], of: node, stateStore: stateStore)
    {
      return rendered == "true" || rendered == "1"
    }
    return node.textValue(vp: vp) == "true"
  }

  private func toggleControlNode(
    _ node: UpbNode, vp: Int64, context: SwiftUIComponentContext
  ) {
    let stateKey =
      node.stateBinding(key: "checked", vp: vp)
      ?? node.stateBinding(key: "value", vp: vp)
      ?? node.inputStateKeyStr(vp: vp)
      ?? ""
    let currentBool = controlBoolValue(node, vp: vp)
    let nextValue = currentBool ? "false" : "true"
    commitControlChange(
      node: node, vp: vp, stateKey: stateKey, value: nextValue, context: context)
    settle()
  }

  private func switchValue(_ index: Int) -> Bool {
    let vp = viewportState.getRawPointerOrZero()
    let switches = collectVisibleNodes().filter {
      ClientNodeType.fromProtoType($0.type(vp: vp)) == .switch
    }
    guard index < switches.count else {
      XCTFail("Switch #\(index) out of range (found \(switches.count))")
      return false
    }
    return controlBoolValue(switches[index], vp: vp)
  }

  private func tapSwitch(_ index: Int) {
    let vp = viewportState.getRawPointerOrZero()
    let context = makeComponentContext(vp: vp)
    let switches = collectVisibleNodes().filter {
      ClientNodeType.fromProtoType($0.type(vp: vp)) == .switch
    }
    guard index < switches.count else {
      XCTFail("Switch #\(index) out of range (found \(switches.count))")
      return
    }
    toggleControlNode(switches[index], vp: vp, context: context)
  }

  private func checkboxValue(_ index: Int) -> Bool {
    let vp = viewportState.getRawPointerOrZero()
    let checkboxes = collectVisibleNodes().filter {
      ClientNodeType.fromProtoType($0.type(vp: vp)) == .checkbox
    }
    guard index < checkboxes.count else {
      XCTFail("Checkbox #\(index) out of range (found \(checkboxes.count))")
      return false
    }
    return controlBoolValue(checkboxes[index], vp: vp)
  }

  private func tapCheckbox(_ index: Int) {
    let vp = viewportState.getRawPointerOrZero()
    let context = makeComponentContext(vp: vp)
    let checkboxes = collectVisibleNodes().filter {
      ClientNodeType.fromProtoType($0.type(vp: vp)) == .checkbox
    }
    guard index < checkboxes.count else {
      XCTFail("Checkbox #\(index) out of range (found \(checkboxes.count))")
      return
    }
    toggleControlNode(checkboxes[index], vp: vp, context: context)
  }

  private func setSlider(index: Int = 0, value: String) {
    let vp = viewportState.getRawPointerOrZero()
    let context = makeComponentContext(vp: vp)
    let sliders = collectVisibleNodes().filter { node in
      ClientNodeType.fromProtoType(node.type(vp: vp)) == .slider
    }
    guard index < sliders.count else {
      XCTFail("Slider #\(index) out of range (found \(sliders.count))")
      return
    }
    let slider = sliders[index]
    let stateKey =
      slider.stateBinding(key: "value", vp: vp)
      ?? slider.inputStateKeyStr(vp: vp)
      ?? ""
    commitControlChange(
      node: slider, vp: vp, stateKey: stateKey, value: value, context: context)
    settle()
  }

  private func typeInto(
    index: Int, text: String, submit: Bool = false, blur: Bool = false
  ) {
    let vp = viewportState.getRawPointerOrZero()
    let inputs = collectVisibleNodes().filter { node in
      ClientNodeType.fromProtoType(node.type(vp: vp)) == .input
    }
    guard index < inputs.count else {
      XCTFail("Input #\(index) out of range (found \(inputs.count))")
      return
    }
    let node = inputs[index]
    let nodeId = node.id(vp: vp)
    let stateKey =
      node.stateBinding(key: "value", vp: vp)
      ?? node.inputStateKeyStr(vp: vp)
      ?? ""
    let defaultVal = node.textValue(vp: vp)

    let field: NativeTextField = {
      if let existing = inputFieldsByNodeId[nodeId] {
        return existing
      }
      let created = NativeTextField(
        node: node,
        stateStore: stateStore,
        stateKey: stateKey,
        defaultValue: defaultVal,
        navigationListener: navListener,
        layoutCache: layoutCache,
        namespace: "default",
        viewportState: viewportState
      )
      inputFieldsByNodeId[nodeId] = created
      return created
    }()

    field.simulateInput(text)
    if submit {
      field.performSubmit()
    } else if blur {
      field.simulateBlur()
    }
    settle()
  }

  private func findPlaceholderLabelFrames() -> [String: CGRect] {
    guard let rootView = hostingController?.view else { return [:] }
    var result: [String: CGRect] = [:]
    func walk(_ view: UIView) {
      if let label = view as? UILabel, let text = label.text, !text.isEmpty {
        result[text] = label.convert(label.bounds, to: rootView)
      }
      if let tf = view as? UITextField, let ph = tf.placeholder, !ph.isEmpty, result[ph] == nil {
        let phRect = tf.placeholderRect(forBounds: tf.bounds)
        result[ph] = tf.convert(phRect, to: rootView)
      }
      for sub in view.subviews {
        walk(sub)
      }
    }
    walk(rootView)
    return result
  }

  private func maxVerticalScrollOffset() -> CGFloat {
    guard let rootView = hostingController?.view else { return 0 }
    var bestOffset: CGFloat = 0
    func walk(_ view: UIView) {
      if let scroll = view as? UIScrollView {
        let offset = scroll.contentOffset.y + scroll.adjustedContentInset.top
        if offset > bestOffset {
          bestOffset = offset
        }
      }
      for sub in view.subviews {
        walk(sub)
      }
    }
    walk(rootView)
    return bestOffset
  }

  private func saveScreenshot(_ fileName: String) {
    settle(0.05)
    guard let view = hostingController?.view else { return }
    let format = UIGraphicsImageRendererFormat()
    format.scale = 2.0
    format.opaque = true
    let renderer = UIGraphicsImageRenderer(size: Self.viewportBounds.size, format: format)
    let image = renderer.image { context in
      UIColor.white.setFill()
      context.fill(Self.viewportBounds)
      view.layer.render(in: context.cgContext)
    }
    guard let pngData = image.pngData() else {
      XCTFail("Failed to encode PNG for \(fileName)")
      return
    }
    if let outDir = ProcessInfo.processInfo.environment["TEST_UNDECLARED_OUTPUTS_DIR"] {
      let url = URL(fileURLWithPath: outDir).appendingPathComponent(fileName)
      try? pngData.write(to: url)
    }
  }

  // MARK: - Lesson Interaction Tests

  func testLesson02_counterInputsAndDerivedValidation() throws {
    try mountRoute("02_interactive_states")
    // Simulate ContentView.navigate mounting the bundled layout first and performFetch replacing
    // viewportState milliseconds later on the same route (which exercises NodeInvalidationTracker's
    // reference-counted subjects/observedKeys when old.onDisappear runs after new.body).
    viewportState = UiViewportState()
    _ = stateStore.resetRouteState()
    try mountRoute("02_interactive_states")

    XCTAssertEqual(textOf("badge_counter_text"), "0")
    XCTAssertEqual(FastTextRenderProbe.renderedText(for: "badge_counter_text"), "0")
    XCTAssertEqual(FastTextRenderProbe.renderedText(for: "n_4eE1ax"), "Stranger")

    // Verify `<textarea placeholder="Type your bio">` placeholder aligns horizontally (`minX`) and
    // is vertically centered (`midY` relative to the 44pt `.ae-input` box) like the `<input>`
    // placeholders above it.
    let phFrames = findPlaceholderLabelFrames()
    if let namePh = phFrames["Type your name"],
      let zipPh = phFrames["Enter five-digit ZIP code"],
      let bioPh = phFrames["Type your bio"]
    {
      XCTAssertEqual(
        bioPh.minX, namePh.minX, accuracy: 1.0,
        "Bio textarea placeholder minX (\(bioPh.minX)) must align with Name input placeholder minX (\(namePh.minX))"
      )
      XCTAssertEqual(
        bioPh.minX, zipPh.minX, accuracy: 1.0,
        "Bio textarea placeholder minX (\(bioPh.minX)) must align with ZIP input placeholder minX (\(zipPh.minX))"
      )
      XCTAssertEqual(
        bioPh.height, namePh.height, accuracy: 2.0,
        "Bio textarea placeholder height (\(bioPh.height)) must match Name input placeholder height (\(namePh.height))"
      )
      XCTAssertEqual(
        bioPh.midY - zipPh.midY, zipPh.midY - namePh.midY, accuracy: 1.5,
        "Bio textarea placeholder vertical center stride (\(bioPh.midY - zipPh.midY)) must match Name-to-ZIP vertical center stride (\(zipPh.midY - namePh.midY))"
      )
    } else {
      XCTFail("Expected placeholder labels in view hierarchy, found: \(phFrames.keys.sorted())")
    }

    tapText("Increment")
    XCTAssertEqual(FastTextRenderProbe.renderedText(for: "badge_counter_text"), "1")
    tapText("Increment")
    XCTAssertEqual(FastTextRenderProbe.renderedText(for: "badge_counter_text"), "2")
    tapText("Decrement")
    XCTAssertEqual(textOf("badge_counter_text"), "1")
    XCTAssertEqual(FastTextRenderProbe.renderedText(for: "badge_counter_text"), "1")

    typeInto(index: 0, text: "Ada")
    XCTAssertTrue(hasVisibleText("Ada!", substring: true))
    XCTAssertFalse(hasVisibleText("Stranger", substring: true))
    XCTAssertEqual(FastTextRenderProbe.renderedText(for: "n_4eE1ax"), "Ada!")

    // First keystroke while untouched must NOT prematurely trigger inline ZIP validation.
    typeInto(index: 1, text: "1", blur: false)
    XCTAssertFalse(
      hasVisibleText("Enter a five-digit ZIP code", substring: true),
      "First keystroke in untouched ZIP field must wait until blur or Enter before showing error"
    )

    // Typing a valid 5-digit ZIP and then deleting 1 character while still focused (before Enter
    // or blur) must NOT show the error message ("Punish Late" waits for Enter or blur).
    typeInto(index: 1, text: "94043", blur: false)
    XCTAssertFalse(
      hasVisibleText("Enter a five-digit ZIP code", substring: true),
      "Valid five-digit ZIP code must not show validation error"
    )
    typeInto(index: 1, text: "9404", blur: false)
    XCTAssertFalse(
      hasVisibleText("Enter a five-digit ZIP code", substring: true),
      "Deleting a character before Enter or blur must NOT immediately show validation error"
    )

    // Blurring (or pressing Enter) with an incomplete ZIP surfaces the validation error.
    typeInto(index: 1, text: "9404", blur: true)
    XCTAssertTrue(
      hasVisibleText("Enter a five-digit ZIP code", substring: true),
      "Invalid ZIP code after blur should surface derived validation error"
    )
    XCTAssertEqual(
      FastTextRenderProbe.renderedText(for: "n_hp8jwS"),
      "Enter a five-digit ZIP code"
    )
    saveScreenshot("aetherux_flow_02_counter_validation_ios.png")

    // Entering a valid 5-digit ZIP immediately clears the validation error ("Reward Early").
    typeInto(index: 1, text: "94043", blur: false)
    XCTAssertFalse(
      hasVisibleText("Enter a five-digit ZIP code", substring: true),
      "Valid five-digit ZIP code should clear derived validation error immediately"
    )
    // Deleting a character again while still focused must NOT show the error until Enter or blur.
    typeInto(index: 1, text: "9404", blur: false)
    XCTAssertFalse(
      hasVisibleText("Enter a five-digit ZIP code", substring: true),
      "Deleting a character after clearing an error must wait until Enter or blur before showing error again"
    )
    FastTextRenderProbe.reset()

    // Pressing Enter (or blurring) on the 4-digit ZIP re-mounts the inline error message.
    typeInto(index: 1, text: "9404", submit: true)
    XCTAssertTrue(
      hasVisibleText("Enter a five-digit ZIP code", substring: true),
      "Submitting an incomplete 4-digit ZIP code must surface the validation error"
    )
    XCTAssertEqual(
      FastTextRenderProbe.renderedText(for: "n_hp8jwS"),
      "Enter a five-digit ZIP code",
      "Conditional validation node n_hp8jwS must re-mount and render in SwiftUI when hidden flips back to false"
    )

    // Restore valid ZIP.
    typeInto(index: 1, text: "94043", blur: false)
    XCTAssertFalse(hasVisibleText("Enter a five-digit ZIP code", substring: true))

    // Verify the `<textarea placeholder="Type your bio">` node carries its placeholder and
    // `:focus` border + box-shadow focus ring, and that focusing an `<input>` drives
    // `InteractiveSwiftUINode`'s `:focus` shadow canvas without dropping focus.
    let vp = viewportState.getRawPointerOrZero()
    let inputs = collectVisibleNodes().filter {
      ClientNodeType.fromProtoType($0.type(vp: vp)) == .input
    }
    XCTAssertGreaterThanOrEqual(inputs.count, 3)
    let bioNode = inputs[2]
    XCTAssertTrue(bioNode.multilineVal(vp: vp) || bioNode.semanticTagValue(vp: vp) == .textarea)
    XCTAssertEqual(bioNode.placeholderStr(vp: vp), "Type your bio")

    let firstInput = inputs[0]
    let firstInputId = firstInput.id(vp: vp)
    let focusUpb = firstInput.upb(vp: vp).stateStyle(vp: vp, active: [.focus, .focusVisible])
    XCTAssertTrue(focusUpb.isValid, "Input node must resolve a valid :focus style variant")
    XCTAssertFalse(
      focusUpb.boxShadowsList(vp: vp, viewportState: viewportState).isEmpty,
      "Input :focus style must include the 1px focus-ring box-shadow"
    )
    stateStore.setState(key: "sys.focus_target_id", value: firstInputId)
    settle(0.15)
    XCTAssertTrue(
      hasRenderedFocusShadowCanvas(),
      "Focusing an <input> on Lesson 02 must render its :focus box-shadow ring on screen"
    )

    typeInto(index: 2, text: "Ships SDUI on iOS.")
    XCTAssertTrue(hasVisibleText("Ships SDUI on iOS.", substring: true))
    XCTAssertFalse(hasVisibleText("No bio provided", substring: true))

    // Verify Lesson 02's mount `useEffect` scope is already settled on initial mount, so a
    // subsequent keyboard geometry change does not mount the scope for the first time.
    let settledAgainOnKeyboard = LifecycleScopes.settle(
      viewportState: viewportState,
      stateStore: stateStore,
      navigationListener: navListener,
      layoutCache: layoutCache,
      namespace: "default_static",
      trust: .hostOwned,
      scheduler: ActionScheduler()
    )
    XCTAssertFalse(
      settledAgainOnKeyboard,
      "Lesson 02 mount lifecycle scope must already be settled on initial mount, not on first keyboard geometry tick"
    )
  }

  func testLesson01_layoutStabilityAndSlideTransitions() throws {
    try mountRoute("00_overview_hub")

    // Navigate to Lesson 01 and verify the intro paragraph width is immediately 326pt on the first
    // layout pass and does not shift after settling.
    guard let data01 = routeBytes["01_layout_fundamentals"] else {
      XCTFail("Missing 01_layout_fundamentals golden route")
      return
    }
    FastTextRenderProbe.reset()
    let nextVp = UiViewportState()
    _ = stateStore.resetRouteState()
    try applySerializedLayout(bytes: data01, viewportState: nextVp, stateStore: stateStore)
    LfhCache.shared.syncNativeAssets()
    let engine = getOrCreateAotEngine(for: stateStore, layoutCache: layoutCache)
    engine.runStateDerivation(viewportState: nextVp)
    _ = LifecycleScopes.settle(
      viewportState: nextVp,
      stateStore: stateStore,
      navigationListener: navListener,
      layoutCache: layoutCache,
      namespace: "default_static",
      trust: .hostOwned.withRoute("/jsx/01_layout_fundamentals"),
      scheduler: ActionScheduler()
    )
    viewportState = nextVp
    hostingController.rootView = AnyView(
      UiViewportCanvas(
        viewportState: viewportState,
        stateStore: stateStore,
        trust: .hostOwned.withRoute("/jsx/01_layout_fundamentals"),
        navigationListener: navListener,
        layoutCache: layoutCache
      )
      .environment(\.aetherReduceMotion, true)
      .frame(width: Self.viewportBounds.width, height: Self.viewportBounds.height)
      .ignoresSafeArea()
    )
    hostingController.view.setNeedsLayout()
    hostingController.view.layoutIfNeeded()
    let firstFrameWidth = FastTextRenderProbe.placedWidth(for: "n_GAPTzt")
    settle(0.15)
    let settledWidth = FastTextRenderProbe.placedWidth(for: "n_GAPTzt")
    XCTAssertEqual(
      firstFrameWidth, settledWidth,
      "Lesson 01 intro paragraph placed width must not shift between Frame 1 (\(String(describing: firstFrameWidth))) and settled layout (\(String(describing: settledWidth)))"
    )
    XCTAssertEqual(settledWidth, 324)

    // Verify Next ▶ dispatches "slide-left" and ◀ Previous dispatches "slide-right".
    tapNode("n_SaQq7d")
    XCTAssertEqual(navListener.transitions.last ?? nil, "slide-left")
    ScreenTransitionRegistry.shared.setActiveTransition(
      navListener.transitions.last ?? nil, for: stateStore)
    XCTAssertEqual(
      ScreenTransitionRegistry.shared.activeTransitionToken(for: stateStore), "slide-left")

    try mountRoute("01_layout_fundamentals")
    tapNode("n_ivP0PT")
    XCTAssertEqual(navListener.transitions.last ?? nil, "slide-right")
    ScreenTransitionRegistry.shared.setActiveTransition(
      navListener.transitions.last ?? nil, for: stateStore)
    XCTAssertEqual(
      ScreenTransitionRegistry.shared.activeTransitionToken(for: stateStore), "slide-right")
  }

  func testLesson00_clickingHeaderLogoNavigatesToRootIndex() throws {
    try mountRoute("00_overview_hub")
    let vp = viewportState.getRawPointerOrZero()
    let visible = collectVisibleNodes()
    let logoImg = try XCTUnwrap(
      visible.first(where: { node in
        ClientNodeType.fromProtoType(node.type(vp: vp)) == .image
          && (node.urlStr(vp: vp)?.contains("aetherux_logo") == true)
      }),
      "Expected to find AetherUX logo image in 00_overview_hub"
    )
    XCTAssertNotEqual(
      logoImg.upb(vp: vp).componentProp("zoomable", vp: vp),
      "true",
      "Header logo must not be zoomable so taps bubble to its parent HStack onClick"
    )
    let logoContainer = logoImg.parent(vp: vp)
    XCTAssertTrue(logoContainer.isValid)
    let env = makeActionEnv()
    let handled = FlatNodeActions.click(env: env, vp: vp, handle: logoContainer.handle)
    XCTAssertTrue(handled, "Clicking the header logo container must dispatch its onClick action")
    settle()
    XCTAssertEqual(
      navListener.history.last?.url,
      "/",
      "Clicking the header logo in 00_overview_hub must navigate to '/'"
    )
  }

  private func hasRenderedFocusShadowCanvas() -> Bool {
    guard let rootView = hostingController?.view else { return false }
    var found = false
    func walk(_ view: UIView) {
      if let shadowView = view as? ShadowCanvasView,
        !shadowView.shadows.isEmpty,
        shadowView.bounds.width > 0,
        shadowView.bounds.height > 0
      {
        found = true
      }
      for sub in view.subviews {
        walk(sub)
      }
    }
    walk(rootView)
    return found
  }

  private func findLiveTextField(placeholder: String) -> UITextField? {
    guard let rootView = hostingController?.view else { return nil }
    var matched: UITextField?
    func walk(_ view: UIView) {
      if matched != nil { return }
      if let tf = view as? UITextField {
        if tf.placeholder == placeholder {
          matched = tf
          return
        }
        var phMatched = false
        func walkSublabels(_ sub: UIView) {
          if let label = sub as? UILabel, label.text == placeholder {
            phMatched = true
          }
          for child in sub.subviews {
            walkSublabels(child)
          }
        }
        walkSublabels(tf)
        if phMatched {
          matched = tf
          return
        }
      }
      for sub in view.subviews {
        walk(sub)
      }
    }
    walk(rootView)
    return matched
  }

  private func swapRouteInPlace(_ name: String) throws {
    guard let data = routeBytes[name] else {
      XCTFail("Missing golden route bytes for \(name)")
      return
    }
    currentRoute = name
    inputFieldsByNodeId = [:]
    FastTextRenderProbe.reset()
    let newViewportState = UiViewportState()
    newViewportState.setLayoutCache(cache: layoutCache)
    _ = stateStore.resetRouteState()
    RouteTrustRegistry.shared.register(.hostOwned, for: stateStore)
    try applySerializedLayout(
      bytes: data, viewportState: newViewportState, stateStore: stateStore)
    registerViewportGeneration(vp: newViewportState.getRawPointerOrZero())
    LfhCache.shared.syncNativeAssets()
    let engine = getOrCreateAotEngine(for: stateStore, layoutCache: layoutCache)
    engine.runStateDerivation(viewportState: newViewportState)
    let initialChanges = stateStore.pollStateChanges()
    if !initialChanges.isEmpty {
      _ = try? newViewportState.applyChangedKeysHandles(keys: initialChanges.map { $0.key })
    }
    viewportState = newViewportState
    hostingController.rootView = AnyView(
      UiViewportCanvas(
        viewportState: viewportState,
        stateStore: stateStore,
        trust: .hostOwned,
        navigationListener: navListener,
        layoutCache: layoutCache
      )
      .environment(\.aetherReduceMotion, true)
      .frame(width: Self.viewportBounds.width, height: Self.viewportBounds.height)
      .ignoresSafeArea()
    )
    settle(0.15)
  }

  func testLesson02_liveTextFieldFocusPreservedAcrossKeyboardResizeAndZipValidation() throws {
    // Reproduce the real app flow: launch on 00_overview_hub -> 01_layout_fundamentals ->
    // 02_interactive_states with an in-place UiViewportCanvas swap.
    try swapRouteInPlace("00_overview_hub")
    try swapRouteInPlace("01_layout_fundamentals")
    try swapRouteInPlace("02_interactive_states")

    let vp = viewportState.getRawPointerOrZero()
    let inputs = collectVisibleNodes().filter {
      ClientNodeType.fromProtoType($0.type(vp: vp)) == .input
    }
    XCTAssertGreaterThanOrEqual(inputs.count, 3)
    let zipNode = inputs[1]
    let zipNodeId = zipNode.id(vp: vp)

    // 1. Focus the ZIP input on first tap and simulate the software keyboard geometry resize
    // (`onGeometryChange` -> `stateStore.commitBatch()`). Both the live `UITextField` instance and
    // its `:focus` shadow ring must stay mounted in place without recreation!
    let liveZipBefore = try XCTUnwrap(
      findLiveTextField(placeholder: "Enter five-digit ZIP code"),
      "Expected to find live mounted UITextField for ZIP code before focus"
    )
    stateStore.setState(key: "sys.focus_target_id", value: zipNodeId)
    settle(0.10)
    XCTAssertTrue(
      hasRenderedFocusShadowCanvas(),
      "First tap on ZIP input must render the :focus shadow ring"
    )
    let liveZipDuringFocus = try XCTUnwrap(
      findLiveTextField(placeholder: "Enter five-digit ZIP code"),
      "Expected to find live mounted UITextField for ZIP code after focus"
    )
    XCTAssertEqual(
      ObjectIdentifier(liveZipBefore),
      ObjectIdentifier(liveZipDuringFocus),
      "Gaining :focus and activating the focus shadow ring must preserve the exact UITextField instance"
    )
    // Simulate a real GeometryReader keyboard resize on the UIHostingController view right when
    // the software keyboard pops up on first tap, as well as the stateStore metric batch.
    hostingController?.view.frame = CGRect(x: 0, y: 0, width: 390, height: 540)
    hostingController?.view.setNeedsLayout()
    hostingController?.view.layoutIfNeeded()
    stateStore.beginBatch()
    stateStore.setState(key: "sys.viewport_height", value: "540")
    stateStore.setState(key: "sys.safe_area.bottom", value: "304")
    stateStore.commitBatch()
    settle(0.15)
    XCTAssertTrue(
      hasRenderedFocusShadowCanvas(),
      "Keyboard geometry resize after first tap must NOT clear focus or drop the :focus shadow ring"
    )
    let liveZipAfterKeyboard = try XCTUnwrap(
      findLiveTextField(placeholder: "Enter five-digit ZIP code"),
      "Expected to find live mounted UITextField for ZIP code after keyboard geometry resize"
    )
    XCTAssertEqual(
      ObjectIdentifier(liveZipBefore),
      ObjectIdentifier(liveZipAfterKeyboard),
      "Keyboard geometry resize after first tap must preserve the exact UITextField instance"
    )

    // 2. Even if an empty ZIP field is focused and then blurred before any character is typed,
    // `onFocusLost()` must NOT mark the empty field as `isTouched = true`, so subsequent keystrokes
    // still obey "Punish Late" (no error on keystrokes before blur/Enter).
    let zipStateKey =
      zipNode.stateBinding(key: "value", vp: vp)
      ?? zipNode.inputStateKeyStr(vp: vp)
      ?? ""
    let zipDefaultVal = zipNode.textValue(vp: vp)
    let zipField = NativeTextField(
      node: zipNode,
      stateStore: stateStore,
      stateKey: zipStateKey,
      defaultValue: zipDefaultVal,
      navigationListener: navListener,
      layoutCache: layoutCache,
      namespace: "default",
      viewportState: viewportState
    )
    inputFieldsByNodeId[zipNodeId] = zipField
    zipField.simulateFocus()
    zipField.simulateBlur()

    typeInto(index: 1, text: "1", blur: false)
    XCTAssertFalse(
      hasVisibleText("Enter a five-digit ZIP code", substring: true),
      "Typing '1' after an empty focus/blur must NOT trigger ZIP code validation before blur/Enter"
    )

    typeInto(index: 1, text: "12", blur: false)
    XCTAssertFalse(
      hasVisibleText("Enter a five-digit ZIP code", substring: true),
      "Typing '12' after an empty focus/blur must NOT trigger ZIP code validation before blur/Enter"
    )

    // 3. Blurring the incomplete ZIP code surfaces the validation error.
    typeInto(index: 1, text: "12", blur: true)
    XCTAssertTrue(
      hasVisibleText("Enter a five-digit ZIP code", substring: true),
      "Blurring with incomplete ZIP '12' must surface validation error"
    )

    // 4. Typing a valid 5-digit ZIP immediately clears the error ("Reward Early").
    typeInto(index: 1, text: "94043", blur: false)
    XCTAssertFalse(
      hasVisibleText("Enter a five-digit ZIP code", substring: true),
      "Entering valid 5-digit ZIP '94043' must immediately clear validation error"
    )

    // 5. Deleting a character back to '9404' while still focused does NOT show an error until blur/Enter.
    typeInto(index: 1, text: "9404", blur: false)
    XCTAssertFalse(
      hasVisibleText("Enter a five-digit ZIP code", substring: true),
      "Deleting a character from valid ZIP to '9404' while still focused must NOT show validation error before blur/Enter"
    )
    typeInto(index: 1, text: "9404", blur: true)
    XCTAssertTrue(
      hasVisibleText("Enter a five-digit ZIP code", substring: true),
      "Blurring after deleting a character to '9404' must surface validation error"
    )
  }

  func testLesson04_inPageRouterPushBackAndReplaceMutateActiveRouteInPlace() throws {
    try mountRoute("04_navigation_routing")

    XCTAssertEqual(stateStore.getState(key: "sys.active_route"), "/home")
    XCTAssertTrue(hasVisibleText("Sub-route screen: /home", substring: true))

    // 1. Push /details -> Back button returns to /home in-place without popping the lesson screen.
    tapText("Go to details screen")
    XCTAssertEqual(stateStore.getState(key: "sys.active_route"), "/details")
    XCTAssertTrue(hasVisibleText("Sub-route screen: /details", substring: true))
    XCTAssertEqual(currentRoute, "04_navigation_routing")

    tapText("Back")
    XCTAssertEqual(stateStore.getState(key: "sys.active_route"), "/home")
    XCTAssertTrue(hasVisibleText("Sub-route screen: /home", substring: true))
    XCTAssertEqual(currentRoute, "04_navigation_routing")

    // 2. Push /details -> "Back to home" button in the /details card also returns to /home.
    tapText("Go to details screen")
    XCTAssertEqual(stateStore.getState(key: "sys.active_route"), "/details")
    XCTAssertTrue(hasVisibleText("Sub-route screen: /details", substring: true))

    tapText("Back to home")
    XCTAssertEqual(stateStore.getState(key: "sys.active_route"), "/home")
    XCTAssertTrue(hasVisibleText("Sub-route screen: /home", substring: true))
    XCTAssertEqual(currentRoute, "04_navigation_routing")

    // 3. Push /details -> "Replace with /home" replaces the active route with /home.
    tapText("Go to details screen")
    XCTAssertEqual(stateStore.getState(key: "sys.active_route"), "/details")

    tapText("Replace with /home")
    XCTAssertEqual(stateStore.getState(key: "sys.active_route"), "/home")
    XCTAssertTrue(hasVisibleText("Sub-route screen: /home", substring: true))
  }

  func testLesson02_headerNextAndPreviousNavigateBetweenLessons() throws {
    try mountRoute("02_interactive_states")

    tapText("Next ▶")
    XCTAssertEqual(currentRoute, "03_design_tokens_theming")
    XCTAssertTrue(hasVisibleText("Lesson 3", substring: true))
    XCTAssertFalse(navListener.history.isEmpty)
    saveScreenshot("aetherux_flow_02_navigated_to_03_ios.png")

    tapText("◀ Previous")
    XCTAssertEqual(currentRoute, "02_interactive_states")
    XCTAssertTrue(hasVisibleText("Lesson 2: State and user inputs", substring: true))
  }

  func testLesson05_searchInputFiltersRepeaterFeedInRealTime() throws {
    try mountRoute("05_scroll_repeating_feeds")

    let google = "Google Announces Aether UX: A New Approach to SDUI"
    let kotlin = "Understanding Dynamic Layout Loops in UI Frameworks"
    XCTAssertEqual(countVisibleText(google), 2)
    XCTAssertEqual(countVisibleText(kotlin), 2)

    typeInto(index: 0, text: "kotlin")
    XCTAssertEqual(countVisibleText(kotlin), 2, "Matching story stays in both static and repeater")
    XCTAssertEqual(countVisibleText(google), 1, "Non-matching story remains only in static feed")
    saveScreenshot("aetherux_flow_05_feed_filtered_ios.png")

    typeInto(index: 0, text: "")
    XCTAssertEqual(countVisibleText(google), 2, "Clearing filter restores repeater story")
  }

  func testLesson09_todoMvcAddToggleFilterClearAndDelete() throws {
    try mountRoute("09_todomvc")

    XCTAssertEqual(textOf("lbl_items_left"), "2 items left")

    // Type a new todo and submit with Enter via NativeTextField.performSubmit.
    typeInto(index: 0, text: "Write interaction tests", submit: true)
    XCTAssertEqual(
      stateStore.getState(key: "new_todo_text") ?? "",
      "",
      "Submitting the TodoMVC input with Enter must clear new_todo_text via onKeyDown"
    )
    XCTAssertTrue(hasVisibleText("Write interaction tests", substring: true))
    XCTAssertEqual(textOf("lbl_items_left"), "3 items left")

    // Complete the first active todo.
    tapCheckbox(0)
    XCTAssertEqual(textOf("lbl_items_left"), "2 items left")

    tapText("Active")
    XCTAssertFalse(hasVisibleText("Learn Aether fundamentals", substring: true))
    XCTAssertTrue(hasVisibleText("Write interaction tests", substring: true))
    saveScreenshot("aetherux_flow_09_todomvc_active_ios.png")

    tapText("Completed")
    XCTAssertTrue(hasVisibleText("Learn Aether fundamentals", substring: true))
    XCTAssertFalse(hasVisibleText("Write interaction tests", substring: true))

    tapText("All")
    tapText("Clear completed")
    XCTAssertFalse(hasVisibleText("Learn Aether fundamentals", substring: true))
    XCTAssertFalse(hasVisibleText("Deploy dev server on Cloudtop", substring: true))

    // Delete the remaining first row with its trash button.
    let before = countVisibleText("Verify hot reload sync")
    tapNode("btn_delete_todo")
    XCTAssertEqual(countVisibleText("Verify hot reload sync"), before - 1)
    XCTAssertEqual(textOf("lbl_items_left"), "1 item left")
  }

  func testLesson10_copyTextStatusAndInPageModalOpensAndClosesInSwiftUI() throws {
    try mountRoute("10_device_integrations")

    // 1. Copy Text buttons write to pasteboard and surface the temporary live status line.
    XCTAssertFalse(hasVisibleText("Copied \"Aether Web Standard Code\"", substring: true))
    tapText("Copy Text (Web)")
    XCTAssertEqual(
      stateStore.getState(key: "clipboardStatus"),
      "✅ Copied \"Aether Web Standard Code\" to clipboard!"
    )
    XCTAssertTrue(
      hasVisibleText("Copied \"Aether Web Standard Code\" to clipboard!", substring: true))

    tapText("Copy Text (Expo)")
    XCTAssertEqual(
      stateStore.getState(key: "clipboardStatus"),
      "✅ Copied \"Expo Clipboard Text\" to clipboard!"
    )
    XCTAssertTrue(hasVisibleText("Copied \"Expo Clipboard Text\" to clipboard!", substring: true))

    // 2. In-page modal starts closed and must not be rendered in SwiftUI before tapping 'Open in-page modal'.
    let modalHeadingText = "In-page modal component"
    let modalBodyText =
      "This is a custom declarative modal dialog rendered directly inside the Aether component tree."
    XCTAssertFalse(hasVisibleText(modalBodyText, substring: true))
    XCTAssertFalse(
      FastTextRenderProbe.allRenderedTexts().contains(where: {
        $0.contains(modalBodyText)
      }),
      "In-page modal body must not be rendered before 'Open in-page modal' is tapped"
    )

    // 3. Tapping 'Open in-page modal' immediately renders the modal overlay in SwiftUI without
    // needing 'Show live camera' or any list structural mutation.
    FastTextRenderProbe.reset()
    tapText("Open in-page modal")
    XCTAssertEqual(stateStore.getState(key: "showInpageModal"), "true")
    XCTAssertTrue(hasVisibleText(modalBodyText, substring: true))
    let renderedOnOpen = FastTextRenderProbe.allRenderedTexts()
    XCTAssertTrue(
      renderedOnOpen.contains(where: { $0.contains(modalHeadingText) }),
      "Tapping 'Open in-page modal' must immediately render '\(modalHeadingText)' in SwiftUI; rendered=\(renderedOnOpen)"
    )
    XCTAssertTrue(
      renderedOnOpen.contains(where: {
        $0.contains(modalBodyText)
      }),
      "Tapping 'Open in-page modal' must render the modal body text in SwiftUI"
    )

    // 4. Tapping 'Close modal' inside the modal closes it immediately.
    tapText("Close modal")
    XCTAssertEqual(stateStore.getState(key: "showInpageModal"), "false")
    XCTAssertFalse(hasVisibleText(modalBodyText, substring: true))
  }

  func testLesson11_anchorLinksScrollToTheirSection() throws {
    try mountRoute("11_inpage_navigation")

    let beforeOffset = maxVerticalScrollOffset()
    tapText("FAQ")
    let afterOffset = maxVerticalScrollOffset()
    XCTAssertGreaterThan(
      afterOffset, beforeOffset,
      "Tapping FAQ anchor link should scroll the viewport downward to #faq"
    )
    XCTAssertTrue(navListener.history.isEmpty, "In-page anchor links must not push route history")
    saveScreenshot("aetherux_flow_11_anchor_faq_ios.png")
  }

  func testLesson13_controlsMutateStateAndDrawerOpensAndCloses() throws {
    try mountRoute("13_component_gallery")

    let switchBefore = switchValue(0)
    tapSwitch(0)
    XCTAssertEqual(switchValue(0), !switchBefore)

    let syncBefore = checkboxValue(0)
    tapCheckbox(0)
    XCTAssertEqual(checkboxValue(0), !syncBefore)

    let metricsBefore = checkboxValue(1)
    tapText("Share anonymous performance metrics")
    XCTAssertEqual(checkboxValue(1), !metricsBefore)

    XCTAssertEqual(countVisibleText("75%"), 2)
    setSlider(index: 0, value: "85")
    XCTAssertEqual(countVisibleText("85%"), 2)

    tapText("Monthly")
    XCTAssertEqual(stateStore.getState(key: "selectedFrequency"), "Monthly")

    // Open the contextual inspector drawer and verify its contents become visible in both the
    // arena and actual SwiftUI rendering.
    XCTAssertFalse(hasVisibleText("Cluster inspector", substring: true))
    FastTextRenderProbe.reset()
    tapText("Open inspector sheet")
    XCTAssertTrue(hasVisibleText("Cluster inspector", substring: true))
    let renderedDrawerTexts = FastTextRenderProbe.allRenderedTexts()
    XCTAssertTrue(
      renderedDrawerTexts.contains(where: { $0.contains("Cluster inspector") }),
      "Tapping 'Open inspector sheet' must actually render 'Cluster inspector' in SwiftUI; rendered=\(renderedDrawerTexts)"
    )
    XCTAssertTrue(
      renderedDrawerTexts.contains(where: {
        $0.contains("Trailing-edge side sheet for contextual diagnostics")
      }),
      "Tapping 'Open inspector sheet' must actually render drawer body text in SwiftUI"
    )
    saveScreenshot("aetherux_flow_13_controls_drawer_ios.png")

    // Close the inspector drawer and verify its contents are hidden again.
    tapText("Close inspector")
    XCTAssertFalse(hasVisibleText("Cluster inspector", substring: true))
  }

  func testLesson15_initialResourceFetchAndDeltaMutations() throws {
    try mountRoute("15_async_resources")

    XCTAssertTrue(LessonURLProtocol.snapshotPaths().contains("/resources/initial_feed.json"))
    XCTAssertTrue(hasVisibleText("Coffee Maker Pro", substring: true))
    XCTAssertTrue(hasVisibleText("Wireless Noise-Canceling Earbuds", substring: true))

    tapText("Add")
    XCTAssertTrue(hasVisibleText("Smart Watch Series 5", substring: true))
    XCTAssertTrue(hasVisibleText("Appended Smart Watch Series 5", substring: true))

    tapText("Update")
    XCTAssertTrue(hasVisibleText("Coffee Maker Pro (20% OFF Sale!)", substring: true))
    XCTAssertTrue(hasVisibleText("$63.99", substring: true))

    tapText("Delete")
    XCTAssertFalse(hasVisibleText("Wireless Noise-Canceling Earbuds", substring: true))
    saveScreenshot("aetherux_flow_15_resources_mutated_ios.png")

    tapText("Reload from server")
    XCTAssertTrue(hasVisibleText("Wireless Noise-Canceling Earbuds", substring: true))
    XCTAssertTrue(hasVisibleText("Coffee Maker Pro", substring: true))
  }

  func testLesson16_optimisticEntitySaveRollbackAndCrossScreenSync() throws {
    try mountRoute("16_entities")

    tapText("Coffee Maker")
    XCTAssertTrue(hasVisibleText("Saved: $79.99 · In Stock", substring: true))

    tapText("+ $10")
    XCTAssertTrue(hasVisibleText("$89.99", substring: true))
    tapText("Low Stock")

    tapText("Save changes")
    XCTAssertTrue(hasVisibleText("✓ Saved on every screen.", substring: true))
    XCTAssertTrue(hasVisibleText("Saved: $89.99 · Low Stock", substring: true))
    XCTAssertTrue(LessonURLProtocol.snapshotPaths().contains("/resources/mutation_ack.json"))

    // Enable the 404 switch and trigger a failing save -> optimistic edit rolls back.
    tapSwitch(0)
    tapText("+ $10")
    tapText("Save changes")
    XCTAssertTrue(hasVisibleText("HTTP 404 Not Found", substring: true))
    XCTAssertTrue(hasVisibleText("rolled back on every screen", substring: true))
    XCTAssertTrue(hasVisibleText("Saved: $89.99 · Low Stock", substring: true))
    saveScreenshot("aetherux_flow_16_entities_rollback_ios.png")

    // Navigate to Lesson 15 and verify the saved entity state syncs across screens.
    tapText("Open Lesson 15 →")
    XCTAssertEqual(currentRoute, "15_async_resources")
    XCTAssertTrue(hasVisibleText("Lesson 15: Async resources and state deltas", substring: true))
    XCTAssertTrue(hasVisibleText("$89.99", substring: true))
    XCTAssertTrue(hasVisibleText("Low Stock", substring: true))
  }
}
