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

import AetherProtocol
import CoreGraphics
import Foundation
import SwiftProtobuf
import SwiftUI
import aether_client_core_shared

@testable import AetherUXSdk

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

/// Bridges the generated protos the tests build fixtures with to the SDK's protobuf-free API.
///
/// The SDK library links no protobuf runtime (`ClientProtocol.swift`); tests still do, because
/// authoring a `UINode` / `Command` fixture through the generated types is far clearer than
/// hand-writing wire bytes. Every bridge goes through the same path production bytes take --
/// serialize, then decode in the Rust core and read the cursor -- so a test exercising the SDK
/// through one of these also exercises the decoder. This mirrors Android, where tests call
/// `ClientCommand.parseFrom(cmd.toByteArray())`.

private func bridged<T>(
  _ message: SwiftProtobuf.Message, _ decode: (Data) throws -> T,
  file: StaticString = #file, line: UInt = #line
) -> T {
  do {
    return try decode(message.serializedData())
  } catch {
    fatalError("Proto fixture did not bridge to the SDK type: \(error)", file: file, line: line)
  }
}

extension ClientAction {
  init(_ proto: Aetherux_Protocol_Action) {
    self = bridged(proto) { try ClientAction(serializedBytes: $0) }
  }
}

extension ClientCommand {
  init(_ proto: Aetherux_Protocol_Command) {
    self = bridged(proto) { try ClientCommand(serializedBytes: $0) }
  }
}

extension ClientLiteralValue {
  init(_ proto: Aetherux_Protocol_LiteralValue) {
    self = bridged(proto) { try ClientLiteralValue(serializedBytes: $0) }
  }
}

extension ClientExpr {
  init(_ proto: Google_Api_Expr_V1alpha1_Expr) {
    self = bridged(proto) { try ClientExpr(serializedBytes: $0) }
  }
}

extension ClientPluginCall {
  init(_ proto: Aetherux_Protocol_PluginCall) {
    self = bridged(proto) { try ClientPluginCall(serializedBytes: $0) }
  }
}

extension ClientScriptExecutionResponse {
  init(_ proto: Aetherux_Protocol_ScriptExecutionResponse) {
    self = bridged(proto) { try ClientScriptExecutionResponse(serializedBytes: $0) }
  }
}

extension ClientPluginResult {
  /// The SDK builds results rather than reading them, so this maps field by field.
  init(_ proto: Aetherux_Protocol_PluginResult) {
    self.init()
    callbackID = proto.callbackID
    switch proto.payload {
    case .error(let message)?: payload = .error(message)
    case .ack(let ack)?:
      payload = .ack(AckStatus(rawValue: Int32(ack.status.rawValue)) ?? .pluginAckStatusSuccess)
    case .http(let http)?:
      payload = .http(status: http.status, body: http.body, headers: http.headers)
    case .clipboardText(let clip)?: payload = .clipboardText(clip.text)
    case .media(let media)?: payload = .media(uri: media.uri)
    case .position(let pos)?:
      payload = .position(
        latitude: pos.latitude, longitude: pos.longitude, accuracy: pos.accuracy)
    case .biometric(let bio)?: payload = .biometric(status: bio.status, method: bio.method)
    case .files(let files)?:
      payload = .files(files.files.map { PickedFile(uri: $0.uri, name: $0.name) })
    case .timerFired?: payload = .timerFired
    case .hostInvoke(let hi)?:
      payload = .hostInvoke(resultJson: hi.resultJson, handled: hi.handled)
    case nil: payload = nil
    }
  }
}

extension ClientSvgElement {
  /// The static renderer's view of `proto`, decoded through a node that carries it.
  init(_ proto: Aetherux_Protocol_SvgElement) {
    var node = Aetherux_Protocol_UINode()
    node.svgElement = proto
    let scene: ClientSvgScene = bridged(node) { try ClientSvgScene(nodeBytes: $0) }
    self = scene.svgElement ?? ClientSvgElement()
  }
}

// MARK: - SDK entry points taking generated fixtures

func handleProtoAction(
  _ action: Aetherux_Protocol_Action,
  stateStore: StateStore,
  navigationListener: NavigationListener?,
  layoutCache: LayoutCache? = nil,
  namespace: String = "global",
  trust: RouteTrust,
  actionKey: String? = nil,
  scheduler: ActionScheduler? = nil
) {
  AetherUXSdk.handleProtoAction(
    ClientAction(action), stateStore: stateStore, navigationListener: navigationListener,
    layoutCache: layoutCache, namespace: namespace, trust: trust,
    actionKey: actionKey, scheduler: scheduler)
}

func handleProtoAction(
  _ action: Aetherux_Protocol_Action,
  stateStore: StateStore,
  navigationListener: NavigationListener?,
  layoutCache: LayoutCache? = nil,
  namespace: String = "global",
  actionKey: String? = nil
) {
  AetherUXSdk.handleProtoAction(
    ClientAction(action), stateStore: stateStore, navigationListener: navigationListener,
    layoutCache: layoutCache, namespace: namespace, actionKey: actionKey)
}

func handleProtoCommand(
  _ cmd: Aetherux_Protocol_Command,
  stateStore: StateStore,
  navigationListener: NavigationListener?,
  layoutCache: LayoutCache? = nil,
  namespace: String = "global",
  trust: RouteTrust,
  depth: Int = 0,
  scheduler: ActionScheduler? = nil
) {
  AetherUXSdk.handleProtoCommand(
    ClientCommand(cmd), stateStore: stateStore, navigationListener: navigationListener,
    layoutCache: layoutCache, namespace: namespace, trust: trust,
    depth: depth, scheduler: scheduler)
}

func handleProtoCommand(
  _ cmd: Aetherux_Protocol_Command,
  stateStore: StateStore,
  navigationListener: NavigationListener?,
  layoutCache: LayoutCache? = nil,
  namespace: String = "global",
  depth: Int = 0
) {
  AetherUXSdk.handleProtoCommand(
    ClientCommand(cmd), stateStore: stateStore, navigationListener: navigationListener,
    layoutCache: layoutCache, namespace: namespace, depth: depth)
}

func typedNavigateTarget(of action: Aetherux_Protocol_Action) -> String? {
  return AetherUXSdk.typedNavigateTarget(of: ClientAction(action))
}

func literalValueToStateString(_ value: Aetherux_Protocol_LiteralValue) -> String {
  return AetherUXSdk.literalValueToStateString(ClientLiteralValue(value))
}

@discardableResult
func reportIfDualEncoded(_ action: Aetherux_Protocol_Action) -> Bool {
  return AetherUXSdk.reportIfDualEncoded(ClientAction(action))
}

func svgElementNeedsAe2d(_ el: Aetherux_Protocol_SvgElement, isAnimated: Bool) -> Bool {
  return AetherUXSdk.svgElementNeedsAe2d(ClientSvgElement(el), isAnimated: isAnimated)
}

func dispatchNativePluginCall(
  call: Aetherux_Protocol_PluginCall,
  engine: AotEngine,
  trust: RouteTrust,
  stateStore: StateStore,
  navigationListener: NavigationListener? = nil,
  layoutCache: LayoutCache? = nil,
  namespace: String = "global",
  scheduler: ActionScheduler? = nil
) {
  AetherUXSdk.dispatchNativePluginCall(
    call: ClientPluginCall(call), engine: engine, trust: trust, stateStore: stateStore,
    navigationListener: navigationListener, layoutCache: layoutCache,
    namespace: namespace, scheduler: scheduler)
}

func dispatchNativePluginCall(call: Aetherux_Protocol_PluginCall, context: PluginCallContext) {
  AetherUXSdk.dispatchNativePluginCall(call: ClientPluginCall(call), context: context)
}

func resolvePluginResult(_ context: PluginCallContext, _ result: Aetherux_Protocol_PluginResult) {
  AetherUXSdk.resolvePluginResult(context, ClientPluginResult(result))
}

extension TokenResolver {
  func loadBundle(_ bundle: Aetherux_Protocol_DesignTokens) {
    // swift-format-ignore: NeverForceUnwrap
    loadBundle(try! bundle.serializedData())
  }

  func resolveColor(_ colorValue: Aetherux_Protocol_ColorValue) -> Color {
    return resolveColor(argb: colorValue.argb, tokenKey: colorValue.tokenKey)
  }

  func resolveDimension(_ dimValue: Aetherux_Protocol_DimensionValue) -> CGFloat {
    return resolveDimension(dp: dimValue.dp, tokenKey: dimValue.tokenKey)
  }
}

extension StyleTables {
  @discardableResult
  static func load(_ table: Aetherux_Protocol_StyleTable) -> Bool {
    // swift-format-ignore: NeverForceUnwrap
    return load(try! table.serializedData())
  }
}

class MockURLProtocol: URLProtocol {
  nonisolated(unsafe) static var requestHandler: ((URLRequest) throws -> (HTTPURLResponse, Data))?

  override class func canInit(with request: URLRequest) -> Bool {
    return true
  }

  override class func canonicalRequest(for request: URLRequest) -> URLRequest {
    return request
  }

  override func startLoading() {
    guard let handler = MockURLProtocol.requestHandler else {
      // A request that arrives after `tearDown` cleared the handler belongs to a previous test's
      // in-flight server action. Failing it as cancelled lets that stale task unwind quietly
      // instead of attributing an XCTFail to whichever test happens to be running now.
      client?.urlProtocol(self, didFailWithError: URLError(.cancelled))
      return
    }

    do {
      let (response, data) = try handler(request)
      client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
      client?.urlProtocol(self, didLoad: data)
      client?.urlProtocolDidFinishLoading(self)
    } catch {
      client?.urlProtocol(self, didFailWithError: error)
    }
  }

  override func stopLoading() {}
}

extension Data {
  init(reading inputStream: InputStream) {
    self.init()
    inputStream.open()
    let bufferSize = 1024
    let buffer = UnsafeMutablePointer<UInt8>.allocate(capacity: bufferSize)
    while inputStream.hasBytesAvailable {
      let read = inputStream.read(buffer, maxLength: bufferSize)
      if read < 0 {
        break
      } else if read == 0 {
        break
      }
      self.append(buffer, count: read)
    }
    buffer.deallocate()
    inputStream.close()
  }
}

struct TestNode {
  var id: String
  var nodeType: ClientNodeType
  var attributes: [String: String] = [:]
  var children: [TestNode] = []
  var actions: [String: String] = [:]
  var stateBindings: [String: String] = [:]
}

extension ClientNodeType {
  var ordinal: Int32 {
    switch self {
    case .box: return 0
    case .stack: return 1
    case .text: return 2
    case .button: return 3
    case .image: return 4
    case .input: return 5
    case .scrollView: return 6
    case .each: return 7
    case .screen: return 8
    case .router: return 9
    case .route: return 10
    case .dialog: return 11
    case .drawer: return 12
    case .custom: return 13
    case .subLayoutRef: return 14
    case .lazyView: return 15
    case .suspense: return 16
    case .errorBoundary: return 17
    case .fallback: return 18
    case .video: return 19
    case .svg: return 20
    case .html: return 21
    case .nativeView: return 22
    case .checkbox: return 23
    case .radioButton: return 24
    case .slider: return 25
    case .switch: return 26
    case .picker: return 27
    case .datePicker: return 28
    case .progress: return 30
    case .cameraView: return 31
    case .canvas: return 32
    case .audio: return 33
    case .icon: return 34
    case .segmentedControl: return 35
    case .appBar: return 36
    case .dialogActions: return 37
    }
  }
}

/// Mounts `node` under `parentId` (the root when empty) the way a server patch arrives: lowered
/// from its attribute map (`TestLinker.fixtureNode`), linked, and inserted by a typed `TreePatch`.
func insertTestNodeIntoRustCore(
  viewportState: AetherHostState,
  parentId: String,
  node: TestNode
) {
  var insert = Aetherux_Protocol_InsertNode()
  insert.parentID = parentId
  insert.index = -1
  insert.node = TestLinker.linkedNode(
    TestLinker.fixtureNode(
      id: node.id, nodeType: node.nodeType.ordinal, attributes: node.attributes,
      actions: node.actions, stateBindings: node.stateBindings))
  var patch = Aetherux_Protocol_TreePatch()
  patch.insert = insert
  var patches = Aetherux_Protocol_TreePatches()
  patches.patches = [patch]
  do {
    _ = try viewportState.applyTreePatches(patches: try patches.serializedData())
  } catch {
    fatalError("insertTestNodeIntoRustCore(\(node.id)): \(error)")
  }
  for child in node.children {
    insertTestNodeIntoRustCore(viewportState: viewportState, parentId: node.id, node: child)
  }
}

extension RenderingContext {
  func renderUpbNode(node: TestNode) -> AnyView {
    let subVp = AetherHostState()
    insertTestNodeIntoRustCore(viewportState: subVp, parentId: "", node: node)
    guard let upbRootNode = subVp.findNodeById(node.id) else {
      return AnyView(EmptyView())
    }
    return AnyView(
      RenderSwiftUINode(
        node: upbRootNode,
        viewportState: subVp,
        stateStore: stateStore,
        navigationListener: navigationListener
      )
    )
  }
}

/// Collects the paths a canvas hands to `onRefreshRequired`, so a test can assert that a drained
/// `.refreshViewport` / `.reloadScreen` actually reached the host.
final class RefreshRecorder {
  var paths: [String] = []
}

/// Cross-platform window + hosting view harness for tests that mount a SwiftUI `View` into a live
/// window hierarchy so `@State`, `onAppear`, `onReceive`, and layout passes execute.
@MainActor
final class TestWindowHost<Content: View> {
  #if canImport(UIKit)
    let window: UIWindow
    let controller: UIHostingController<Content>

    init(
      frame: CGRect = CGRect(x: 0, y: 0, width: 320, height: 480),
      rootView: Content
    ) {
      window = UIWindow(frame: frame)
      controller = UIHostingController(rootView: rootView)
      window.rootViewController = controller
      window.makeKeyAndVisible()
      controller.view.frame = window.bounds
      controller.view.setNeedsLayout()
      controller.view.layoutIfNeeded()
    }

    var rootPlatformView: UIView { controller.view }

    func update(rootView: Content) {
      controller.rootView = rootView
      controller.view.setNeedsLayout()
      controller.view.layoutIfNeeded()
    }

    func layoutIfNeeded() {
      controller.view.setNeedsLayout()
      controller.view.layoutIfNeeded()
    }

    func teardown() {
      window.isHidden = true
      window.rootViewController = nil
    }
  #elseif canImport(AppKit)
    let window: NSWindow
    let hostingView: NSHostingView<Content>

    init(
      frame: CGRect = CGRect(x: 0, y: 0, width: 320, height: 480),
      rootView: Content
    ) {
      window = NSWindow(
        contentRect: frame,
        styleMask: [.borderless],
        backing: .buffered,
        defer: false
      )
      hostingView = NSHostingView(rootView: rootView)
      hostingView.frame = CGRect(origin: .zero, size: frame.size)
      window.contentView = hostingView
      window.orderFront(nil)
      hostingView.needsLayout = true
      hostingView.layoutSubtreeIfNeeded()
      hostingView.displayIfNeeded()
    }

    var rootPlatformView: NSView { hostingView }

    func update(rootView: Content) {
      hostingView.rootView = rootView
      hostingView.needsLayout = true
      hostingView.layoutSubtreeIfNeeded()
      hostingView.displayIfNeeded()
    }

    func layoutIfNeeded() {
      hostingView.needsLayout = true
      hostingView.layoutSubtreeIfNeeded()
      hostingView.displayIfNeeded()
    }

    func teardown() {
      window.contentView = nil
      window.orderOut(nil)
    }
  #endif
}

/// Renders into an offscreen RGBA bitmap with a top-left origin (`+y` pointing downward, matching
/// UIKit and `FastTextNSView.isFlipped == true`) and returns the raw pixel bytes.
func drawInTestBitmapContext(
  width: Int,
  height: Int,
  scale: CGFloat = 1.0,
  _ draw: (CGContext) -> Void
) -> [UInt8] {
  let pixelWidth = max(1, Int((CGFloat(width) * scale).rounded()))
  let pixelHeight = max(1, Int((CGFloat(height) * scale).rounded()))
  var bytes = [UInt8](repeating: 0, count: pixelWidth * pixelHeight * 4)
  let colorSpace = CGColorSpaceCreateDeviceRGB()
  let bitmapInfo = CGImageAlphaInfo.premultipliedLast.rawValue
  bytes.withUnsafeMutableBytes { rawBuffer in
    guard
      let baseAddress = rawBuffer.baseAddress,
      let ctx = CGContext(
        data: baseAddress,
        width: pixelWidth,
        height: pixelHeight,
        bitsPerComponent: 8,
        bytesPerRow: pixelWidth * 4,
        space: colorSpace,
        bitmapInfo: bitmapInfo
      )
    else { return }
    ctx.translateBy(x: 0, y: CGFloat(pixelHeight))
    ctx.scaleBy(x: scale, y: -scale)
    draw(ctx)
  }
  return bytes
}

/// Builds a solid-color `PlatformImage` (`UIImage` on iOS, `NSImage` on macOS) for tests.
func makeSolidTestImage(
  width: Int,
  height: Int,
  r: UInt8 = 255,
  g: UInt8 = 0,
  b: UInt8 = 0,
  a: UInt8 = 255
) -> PlatformImage {
  let w = max(1, width)
  let h = max(1, height)
  var bytes = [UInt8](repeating: 0, count: w * h * 4)
  for i in 0..<(w * h) {
    bytes[i * 4] = r
    bytes[i * 4 + 1] = g
    bytes[i * 4 + 2] = b
    bytes[i * 4 + 3] = a
  }
  let colorSpace = CGColorSpaceCreateDeviceRGB()
  let bitmapInfo = CGImageAlphaInfo.premultipliedLast.rawValue
  let cgImage: CGImage = bytes.withUnsafeMutableBytes { rawBuffer in
    let ctx = CGContext(
      data: rawBuffer.baseAddress,
      width: w,
      height: h,
      bitsPerComponent: 8,
      bytesPerRow: w * 4,
      space: colorSpace,
      bitmapInfo: bitmapInfo
    )!
    return ctx.makeImage()!
  }
  #if canImport(UIKit)
    return UIImage(cgImage: cgImage)
  #elseif canImport(AppKit)
    return NSImage(cgImage: cgImage, size: NSSize(width: w, height: h))
  #endif
}

/// Builds valid PNG bytes for a solid-color image of `(width, height)`.
func makeSolidTestPngData(
  width: Int,
  height: Int,
  r: UInt8 = 255,
  g: UInt8 = 0,
  b: UInt8 = 0,
  a: UInt8 = 255
) -> Data {
  let image = makeSolidTestImage(width: width, height: height, r: r, g: g, b: b, a: a)
  #if canImport(UIKit)
    return image.pngData() ?? Data()
  #elseif canImport(AppKit)
    guard
      let tiff = image.tiffRepresentation,
      let rep = NSBitmapImageRep(data: tiff),
      let png = rep.representation(using: .png, properties: [:])
    else {
      return Data()
    }
    return png
  #endif
}

/// Deterministic, thread-safe `ImageMemoryCache` for tests. Unlike `NSCache`, it never evicts
/// entries under OS memory pressure on a shared runner.
final class DeterministicImageMemoryCache: ImageMemoryCache, @unchecked Sendable {
  private let lock = NSLock()
  private var storage: [String: PlatformImage] = [:]

  func object(forKey key: NSString) -> PlatformImage? {
    lock.lock()
    defer { lock.unlock() }
    return storage[key as String]
  }

  func setObject(_ obj: PlatformImage, forKey key: NSString, cost g: Int) {
    lock.lock()
    defer { lock.unlock() }
    storage[key as String] = obj
  }

  func removeObject(forKey key: NSString) {
    lock.lock()
    defer { lock.unlock() }
    storage.removeValue(forKey: key as String)
  }

  func removeAllObjects() {
    lock.lock()
    defer { lock.unlock() }
    storage.removeAll()
  }
}
