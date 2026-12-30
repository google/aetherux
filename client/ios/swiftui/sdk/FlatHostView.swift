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

import CoreGraphics
import Foundation
import SwiftUI
import aether_client_core_shared

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

/// Parameters a ``FlatScene`` is built from. Two binds with equal parameters and an unchanged
/// tree revision get the same cached scene (`FlatSceneKey` in `flat_scene.rs`, minus the active
/// handle).
internal struct FlatSceneParams: Equatable {
  let vp: Int64
  let item: Int64
  let widthPx: Int32
  let density: Float
  let fontScale: Float
  let isRtl: Bool
  let dark: Bool

  init(
    vp: Int64,
    item: Int64,
    widthPx: Int32,
    density: Float = 1.0,
    fontScale: Float = 1.0,
    isRtl: Bool = false,
    dark: Bool = false
  ) {
    self.vp = vp
    self.item = item
    self.widthPx = widthPx
    self.density = density
    self.fontScale = fontScale
    self.isRtl = isRtl
    self.dark = dark
  }

  /// Builds the scene, ensuring the FastText font registry is initialized first so text nodes
  /// shape through `rustybuzz` rather than falling back (`FLAT_REASON_CLIENT_TEXT`).
  func build(activeHandle: Int64 = 0) -> FlatScene.BuildResult {
    FastTextFontRegistry.ensureInitialized()
    return FlatScene.build(
      vp: vp,
      itemHandle: item,
      widthPx: widthPx,
      density: density,
      fontScale: fontScale,
      isRtl: isRtl,
      dark: dark,
      activeHandle: activeHandle
    )
  }
}

/// Renders the node of a hybrid mount through the SwiftUI renderer: node `handle`, whose parent is
/// `parentHandle`, in tree `vp`.
internal typealias FlatHybridContent = (
  _ handle: Int64,
  _ parentHandle: Int64,
  _ vp: Int64
) -> AnyView

/// Decodes a local `asset://` image into ``ImageCache/memoryCache`` on the calling thread so a
/// subsequent `FlatImageLoader.bind` on the main thread is a synchronous cache hit.
internal func prewarmLocalAssetImage(_ url: String, layoutCache: LayoutCache? = nil) -> Bool {
  guard url.hasPrefix("asset://") else { return false }
  let key = url as NSString
  if ImageCache.memoryCache.object(forKey: key) != nil {
    return true
  }
  let assetName = String(url.dropFirst("asset://".count)).trimmingCharacters(
    in: .whitespacesAndNewlines)
  guard let image = ImageCache.loadAsset(named: assetName) else { return false }
  ImageCache.memoryCache.setObject(image, forKey: key, cost: ImageCache.pixelCost(for: image))
  return true
}

#if canImport(UIKit)
  /// Loads the images of a scene's `OP_DRAW_IMAGE_SLOT` commands through ``ImageCache`` /
  /// ``CachedImage`` and triggers `setNeedsDisplay()` on `host` as each image lands.
  internal final class FlatImageLoader: FlatImageSource, @unchecked Sendable {
    private weak var host: UIView?
    weak var stateStore: StateStore?
    var layoutCache: LayoutCache?
    private var loaded: [String: FlatLoadedImage] = [:]
    private var tasks: [String: Task<Void, Never>] = [:]
    /// The app this view shows (`ImageCache.source(for:scope:)`), since its images started loading.
    private var imageScope = NativeAssetSessions.activeScope

    init(host: UIView) {
      self.host = host
    }

    /// Starts loading every image slot of `scene` not already loaded or loading.
    func bind(scene: FlatScene) {
      guard scene.stringsSize > 0 else { return }
      let ops = scene.paintOps
      let opsSize = scene.paintOpsSize
      var i = 0
      while i < opsSize {
        let header = ops[i]
        let words = Int(FlatOps.wordCount(header))
        if words <= 0 { break }
        if FlatOps.opcode(header) == FlatOps.OP_DRAW_IMAGE_SLOT && i + 9 < opsSize {
          if let url = scene.string(ops[i + 9]), !url.isEmpty {
            start(url)
          }
        }
        i += words
      }
    }

    private func start(_ url: String) {
      if loaded[url] != nil || tasks[url] != nil { return }
      let isBlob = url.hasPrefix(AetherBlobRegistry.urlPrefix)
      if !isBlob,
        let cached = ImageCache.memoryCache.object(
          forKey: ImageCache.cacheKey(for: url, scope: imageScope) as NSString)
      {
        loaded[url] = FlatLoadedImage(uiImage: cached)
        return
      }
      let scope = imageScope
      let store = stateStore
      tasks[url] = Task { @MainActor [weak self] in
        let image = await Self.resolveImage(url: url, scope: scope, stateStore: store)
        guard !Task.isCancelled, let self else { return }
        self.tasks.removeValue(forKey: url)
        if let image {
          self.loaded[url] = FlatLoadedImage(uiImage: image)
          self.host?.setNeedsDisplay()
        }
      }
    }

    private static func resolveImage(url: String, scope: UInt64, stateStore: StateStore? = nil)
      async -> UIImage?
    {
      if url.hasPrefix(AetherBlobRegistry.urlPrefix) {
        guard let store = stateStore,
          let blobId = AetherBlobRegistry.extractBlobIdFromUrl(url)
        else { return nil }
        let trust = RouteTrustRegistry.shared.trust(for: store)
        let isGuest = McpAppGuestRegistry.shared.isGuest(store)
        guard trust.isTrusted && !isGuest else { return nil }
        let owner = BlobOwner(
          isTrusted: true, isMcpGuest: false, sessionOrigin: trust.sessionOrigin)
        guard
          let handle = AetherBlobRegistry.shared.stat(store: store, blobId: blobId, owner: owner),
          AetherBlobRegistry.isSafeImageMime(handle.mimeType)
        else { return nil }
        return await Task.detached(priority: .userInitiated) { () -> UIImage? in
          guard
            let data = AetherBlobRegistry.shared.read(store: store, blobId: blobId, owner: owner)
          else { return nil }
          return ImageCache.decodeStrictRasterImage(from: data)
        }.value
      }
      let (key, resolved) = ImageCache.source(for: url, scope: scope)
      if ImageCache.isHostSource(url) {
        if let img = await ImageCache.loadHostSource(url, scope: scope) {
          return img
        }
        if !url.hasPrefix("http://"), !url.hasPrefix("https://"), !url.hasPrefix("/") {
          return nil
        }
      }
      if url.hasPrefix("asset://") {
        let assetName = String(url.dropFirst("asset://".count)).trimmingCharacters(
          in: .whitespacesAndNewlines)
        let img = await Task.detached(priority: .userInitiated) {
          ImageCache.loadAsset(named: assetName)
        }.value
        if let img {
          ImageCache.memoryCache.setObject(
            img, forKey: key as NSString, cost: ImageCache.pixelCost(for: img))
        }
        return img
      }
      if url.hasPrefix("data:") {
        let img = await Task.detached(priority: .userInitiated) { () -> UIImage? in
          let clean = url.components(separatedBy: ",").last ?? url
          guard let data = Data(base64Encoded: clean) else { return nil }
          return ImageCache.decodeImage(from: data)
        }.value
        if let img {
          ImageCache.memoryCache.setObject(
            img, forKey: key as NSString, cost: ImageCache.pixelCost(for: img))
        }
        return img
      }
      if url.hasPrefix("/"), ImageCache.isHostKey(key) {
        let bundled = await Task.detached(priority: .userInitiated) {
          ImageCache.loadBundledRelativeImage(url: url)
        }.value
        if let bundled {
          ImageCache.memoryCache.setObject(
            bundled, forKey: key as NSString, cost: ImageCache.pixelCost(for: bundled))
          return bundled
        }
      }
      let diskImage = await Task.detached(priority: .userInitiated) {
        ImageCache.loadFromDisk(url: key)
      }.value
      if let diskImage {
        ImageCache.memoryCache.setObject(
          diskImage, forKey: key as NSString, cost: ImageCache.pixelCost(for: diskImage))
        return diskImage
      }
      guard let resolved else { return nil }
      return await CachedImage.fetchImage(url: resolved, persistAs: key)
    }

    func image(url: String) -> FlatLoadedImage? {
      if let hit = loaded[url] { return hit }
      if !url.hasPrefix(AetherBlobRegistry.urlPrefix),
        let cached = ImageCache.memoryCache.object(
          forKey: ImageCache.cacheKey(for: url, scope: imageScope) as NSString)
      {
        let wrapped = FlatLoadedImage(uiImage: cached)
        loaded[url] = wrapped
        return wrapped
      }
      return nil
    }

    /// Cancels pending loads and forgets loaded images when the host view is recycled.
    func cancel() {
      for task in tasks.values {
        task.cancel()
      }
      tasks.removeAll()
      loaded.removeAll()
    }

    var pendingCount: Int {
      tasks.count
    }

    /// Prewarms local `asset://` image slots of `scene` into `ImageCache.memoryCache` on the calling
    /// thread. Returns how many slots are now cached.
    static func prewarmSceneImages(scene: FlatScene, layoutCache: LayoutCache? = nil) -> Int {
      guard scene.stringsSize > 0 else { return 0 }
      let ops = scene.paintOps
      let opsSize = scene.paintOpsSize
      var cached = 0
      var i = 0
      while i < opsSize {
        let header = ops[i]
        let words = Int(FlatOps.wordCount(header))
        if words <= 0 { break }
        if FlatOps.opcode(header) == FlatOps.OP_DRAW_IMAGE_SLOT && i + 9 < opsSize {
          if let url = scene.string(ops[i + 9]),
            !url.isEmpty,
            prewarmLocalAssetImage(url, layoutCache: layoutCache)
          {
            cached += 1
          }
        }
        i += words
      }
      return cached
    }

    /// Appends distinct, non-empty `OP_DRAW_IMAGE_SLOT` URLs from `scene` into `out` in paint
    /// order, stopping once `out` reaches `limit` entries.
    static func collectSceneImageUrls(
      scene: FlatScene,
      into out: inout [String],
      limit: Int = Int.max
    ) {
      guard out.count < limit, scene.stringsSize > 0 else { return }
      let ops = scene.paintOps
      let opsSize = scene.paintOpsSize
      var i = 0
      while i < opsSize && out.count < limit {
        let header = ops[i]
        let words = Int(FlatOps.wordCount(header))
        if words <= 0 || i + words > opsSize { break }
        if FlatOps.opcode(header) == FlatOps.OP_DRAW_IMAGE_SLOT && words > 9 && i + 9 < opsSize {
          if let url = scene.string(ops[i + 9]), !url.isEmpty, !out.contains(url) {
            out.append(url)
          }
        }
        i += words
      }
    }
  }

  /// Observable binding model driving a pooled `UIHostingController` hybrid mount without recreating
  /// the controller across cell rebinds.
  internal final class FlatHybridBindingModel: ObservableObject {
    static let defaultTracker = NodeInvalidationTracker()

    struct Binding: Equatable {
      let handle: Int64
      let parentHandle: Int64
      let vp: Int64
    }

    @Published var binding: Binding? = nil
    var actionEnv: FlatActionEnv? = nil
    weak var tracker: NodeInvalidationTracker? = nil
    var contentProvider: (() -> FlatHybridContent?)? = nil
    var useDirectNodeRender: Bool = false
  }

  internal struct FlatHybridHostRootView: View {
    @ObservedObject var model: FlatHybridBindingModel

    @ViewBuilder
    var body: some View {
      if let b = model.binding {
        if !model.useDirectNodeRender, let content = model.contentProvider?() {
          content(b.handle, b.parentHandle, b.vp)
        } else if let env = model.actionEnv {
          RenderSwiftUINode(
            node: UpbNode(handle: b.handle),
            viewportState: env.viewportState,
            stateStore: env.stateStore,
            navigationListener: env.navigationListener,
            parent: b.parentHandle != 0 && b.parentHandle != -1
              ? UpbNode(handle: b.parentHandle) : nil,
            renderEnv: env.renderEnv
          )
          .environment(
            \.nodeInvalidation,
            model.tracker ?? env.renderEnv?.nodeInvalidation
              ?? FlatHybridBindingModel.defaultTracker
          )
          .environment(\.routeTrust, env.resolvedTrust)
        } else if let content = model.contentProvider?() {
          content(b.handle, b.parentHandle, b.vp)
        } else {
          Color.clear
        }
      } else {
        Color.clear
      }
    }
  }

  /// List-scoped pool of child `UIHostingController` hybrid mounts shared across ``FlatHostView``
  /// cells in a flat scroll view.
  @MainActor
  internal final class FlatHybridViewPool {
    @MainActor
    internal final class Entry {
      let controller: UIHostingController<FlatHybridHostRootView>
      let model: FlatHybridBindingModel
      var view: UIView { controller.view }

      init(
        controller: UIHostingController<FlatHybridHostRootView>,
        model: FlatHybridBindingModel
      ) {
        self.controller = controller
        self.model = model
      }
    }

    private let maxPoolSize: Int
    private var entries: [Entry] = []
    private(set) var createdCount: Int = 0

    var pooledCount: Int { entries.count }

    init(maxPoolSize: Int = 16) {
      self.maxPoolSize = maxPoolSize
    }

    func acquire(
      env: FlatActionEnv? = nil,
      tracker: NodeInvalidationTracker? = nil,
      useDirectNodeRender: Bool = false,
      contentProvider: @escaping () -> FlatHybridContent?
    ) -> Entry {
      if let existing = entries.popLast() {
        existing.model.actionEnv = env
        existing.model.tracker = tracker
        existing.model.useDirectNodeRender = useDirectNodeRender
        existing.model.contentProvider = contentProvider
        return existing
      }
      createdCount += 1
      let model = FlatHybridBindingModel()
      model.actionEnv = env
      model.tracker = tracker
      model.useDirectNodeRender = useDirectNodeRender
      model.contentProvider = contentProvider
      let controller = UIHostingController(rootView: FlatHybridHostRootView(model: model))
      controller.safeAreaRegions = []
      controller.view.backgroundColor = .clear
      controller.view.isOpaque = false
      return Entry(controller: controller, model: model)
    }

    func release(_ entry: Entry) {
      entry.model.contentProvider = nil
      entry.view.removeFromSuperview()
      if entries.count < maxPoolSize {
        entries.append(entry)
      } else {
        entry.model.binding = nil
        entry.model.actionEnv = nil
        entry.model.tracker = nil
      }
    }

    func releaseAll() {
      for entry in entries {
        entry.model.binding = nil
        entry.model.actionEnv = nil
        entry.model.tracker = nil
        entry.model.contentProvider = nil
        entry.view.removeFromSuperview()
      }
      entries.removeAll()
    }
  }

  /// Native `UIView` factory for ``FlatHostView`` hybrid mounts in place of pooled SwiftUI hosting
  /// views. ``FlatScreenView`` uses it to mount a sized vertical `SCROLL_VIEW` as a
  /// ``FlatScrollView``.
  @MainActor
  internal protocol FlatNativeMounts: AnyObject {
    /// Returns a native `UIView` that renders hybrid leaf `handle` of tree `vp` directly, or `nil`
    /// to mount the leaf via ``FlatHybridViewPool``.
    func create(handle: Int64, vp: Int64) -> UIView?

    /// Called when `view`, created by `create(handle:vp:)`, leaves the host.
    func release(_ view: UIView)
  }

  private final class Mount {
    let entry: FlatHybridViewPool.Entry?
    let view: UIView
    var handle: Int64
    var vp: Int64
    var xPx: Int = -1
    var yPx: Int = -1
    var wPx: Int = -1
    var hPx: Int = -1
    var a11yElements: [FlatAccessibilityElement] = []

    init(entry: FlatHybridViewPool.Entry?, view: UIView, handle: Int64, vp: Int64) {
      self.entry = entry
      self.view = view
      self.handle = handle
      self.vp = vp
    }
  }

  extension FlatScene {
    /// Maximum outset in pixels beyond `[0, 0, widthPx, heightPx]` needed by `OP_DRAW_BOX_SHADOW`,
    /// `OP_DRAW_BORDER` (outlines), or 2D transforms (`OP_PUSH_TRANSFORM_2D`, `OP_PUSH_TRANSLATE`).
    /// Returns `0` when all drawing stays within the scene bounds.
    var paintBleedPx: CGFloat {
      let ops = paintOps
      let opsSize = min(paintOpsSize, ops.count)
      let w = CGFloat(widthPx)
      let h = CGFloat(heightPx)
      var bleed: CGFloat = 0
      var transformStack: [CGAffineTransform] = []
      var currentTransform = CGAffineTransform.identity

      func cg(_ idx: Int) -> CGFloat {
        CGFloat(Float(bitPattern: UInt32(bitPattern: ops[idx])))
      }
      func readRect(_ p: Int) -> CGRect {
        let l = cg(p)
        let t = cg(p + 1)
        let r = cg(p + 2)
        let b = cg(p + 3)
        return CGRect(x: l, y: t, width: max(0, r - l), height: max(0, b - t))
      }
      func recordRect(_ rect: CGRect, outset: CGFloat = 0) {
        let r = outset > 0 ? rect.insetBy(dx: -outset, dy: -outset) : rect
        let tr = currentTransform.isIdentity ? r : r.applying(currentTransform)
        let out = max(max(-tr.minX, -tr.minY), max(tr.maxX - w, tr.maxY - h))
        if out > bleed { bleed = out }
      }

      var i = 0
      while i < opsSize {
        let header = ops[i]
        let words = FlatOps.wordCount(header)
        if words <= 0 || i + words > opsSize { break }
        let p = i + 1
        switch FlatOps.opcode(header) {
        case FlatOps.OP_PUSH_TRANSLATE:
          transformStack.append(currentTransform)
          currentTransform = currentTransform.translatedBy(x: cg(p), y: cg(p + 1))
        case FlatOps.OP_POP_TRANSLATE:
          if let prev = transformStack.popLast() { currentTransform = prev }
        case FlatOps.OP_PUSH_TRANSFORM_2D:
          transformStack.append(currentTransform)
          let m = CGAffineTransform(
            a: cg(p), b: cg(p + 1), c: cg(p + 2), d: cg(p + 3), tx: cg(p + 4), ty: cg(p + 5))
          currentTransform = m.concatenating(currentTransform)
        case FlatOps.OP_POP_TRANSFORM_2D:
          if let prev = transformStack.popLast() { currentTransform = prev }
        case FlatOps.OP_DRAW_RECT, FlatOps.OP_DRAW_RRECT, FlatOps.OP_DRAW_GRADIENT:
          if !currentTransform.isIdentity {
            recordRect(readRect(p))
          }
        case FlatOps.OP_DRAW_BORDER:
          recordRect(readRect(p), outset: cg(p + 8))
        case FlatOps.OP_DRAW_BOX_SHADOW:
          let dx = abs(cg(p + 8))
          let dy = abs(cg(p + 9))
          let blur = max(0, cg(p + 10))
          let reach = blur * 3 + dx + dy + 2
          recordRect(readRect(p), outset: reach)
        default:
          break
        }
        i += words
      }
      return ceil(bleed)
    }
  }

  private final class BleedCanvasView: UIView {
    weak var host: FlatHostView?
    var bleed: CGFloat = 0

    override init(frame: CGRect) {
      super.init(frame: frame)
      isOpaque = false
      backgroundColor = .clear
      contentMode = .redraw
      isUserInteractionEnabled = false
      contentScaleFactor = 1.0
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
      fatalError("init(coder:) is not supported")
    }

    override func didMoveToWindow() {
      super.didMoveToWindow()
      let scale = CGFloat(max(1.0, host?.params?.density ?? 1.0))
      if contentScaleFactor != scale {
        contentScaleFactor = scale
      }
    }

    override func draw(_ rect: CGRect) {
      guard let cgContext = UIGraphicsGetCurrentContext(),
        let host = host,
        let s = host.scene
      else { return }
      cgContext.saveGState()
      cgContext.translateBy(x: bleed, y: bleed)
      host.drawSceneContent(in: cgContext, scene: s)
      cgContext.restoreGState()
    }
  }

  /// `UIView` that draws one flat canvas item or screen (`PerfFlags.flatCanvasLists`): a
  /// ``FlatScene`` replayed onto its `CGContext`, with touch hit-testing, pressed highlight,
  /// active-style scene swap, image slots, hybrid mounts, impression deduplication, and VoiceOver
  /// accessibility elements.
  internal final class FlatHostView: UIView {
    private static let HIT_FLAG_LONG_PRESS: Int32 = 1 << 3

    /// The scene currently drawn (the active-style variant while a region is pressed).
    private(set) var scene: FlatScene?

    /// Parameters `scene` was built from, or `nil` when unbound.
    private(set) var params: FlatSceneParams?

    let env: FlatActionEnv
    private var hybridPool: FlatHybridViewPool?
    private let hybridContent: () -> FlatHybridContent?
    var useDirectHybridRender: Bool
    weak var tracker: NodeInvalidationTracker?

    private let replayer = FlatSceneReplayer()
    private var _images: FlatImageLoader?
    var images: FlatImageLoader {
      if let existing = _images {
        if existing.stateStore !== env.stateStore {
          existing.cancel()
          existing.stateStore = env.stateStore
        }
        return existing
      }
      let loader = FlatImageLoader(host: self)
      loader.stateStore = env.stateStore
      _images = loader
      return loader
    }

    private var a11y: FlatA11yHelper?
    private let touchSlop: CGFloat = 8.0
    private let longPressTimeout: TimeInterval = 0.5

    private var pressedIndex: Int = -1
    private var pressedHandle: Int64 = 0
    private var pressedRunRef: Int32 = -1

    /// A single tap on a `HIT_FLAG_DOUBLE_TAP` region waiting for a possible second tap
    /// (SwiftUI's `onTapGesture(count: 2)` alongside a single-tap gesture waits the same way).
    private var pendingSingleTap: DispatchWorkItem?
    private var pendingSingleTapHandle: Int64 = 0
    static let doubleTapInterval: TimeInterval = 0.3
    private var activeHandle: Int64 = 0
    private var longPressFired: Bool = false
    private var pressPrefetchRoute: String?
    private var hitRect: CGRect = .zero
    private var longPressWorkItem: DispatchWorkItem?

    private var mounts: [Mount] = []
    private(set) var mountCount: Int = 0
    private var boundWidthPx: Int32 = -1
    private var boundHeightPx: Int32 = -1
    private var bleedView: BleedCanvasView?
    private var activeBleedPx: CGFloat = 0

    var nativeMounts: FlatNativeMounts?
    var nativeMountsSupplier: (() -> FlatNativeMounts)?

    private var boundItemHandle: Int64 = -1
    private var loggedHandles = Set<Int64>()

    /// Lifecycle and visibility triggers of the scene's nodes (`FlatSceneVisibility`), and the
    /// scroll views whose offsets re-measure them.
    private var visibility: FlatSceneVisibility?
    private var scrollObservations: [NSKeyValueObservation] = []

    /// Observes clicks dispatched by this view, for unit tests and diagnostics.
    var clickObserver: ((Int64) -> Void)?

    var activeNode: Int64 { activeHandle }

    /// `true` when at least one currently attached hybrid mount uses a SwiftUI
    /// `FlatHybridViewPool.Entry` (as opposed to a native `FlatScrollView` mount).
    var hasSwiftUIHybridMounts: Bool {
      for i in 0..<mountCount where i < mounts.count {
        if mounts[i].entry != nil { return true }
      }
      return false
    }

    init(
      env: FlatActionEnv,
      hybridPool: FlatHybridViewPool? = nil,
      useDirectHybridRender: Bool = false,
      hybridContent: @escaping () -> FlatHybridContent? = { nil }
    ) {
      self.env = env
      self.hybridPool = hybridPool
      self.useDirectHybridRender = useDirectHybridRender
      self.hybridContent = hybridContent
      super.init(frame: .zero)
      isOpaque = false
      backgroundColor = .clear
      contentMode = .redraw
      clipsToBounds = false
      isAccessibilityElement = false
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
      fatalError("init(coder:) is not supported")
    }

    func obtainA11y() -> FlatA11yHelper {
      if let existing = a11y { return existing }
      let helper = FlatA11yHelper(host: self, env: env)
      helper.scene = scene
      helper.vp = params?.vp ?? 0
      a11y = helper
      return helper
    }

    /// Shows `scene` (built from `params`), starts image slot loads, and updates hybrid mounts.
    func bind(scene: FlatScene, params: FlatSceneParams, layoutCache: LayoutCache? = nil) {
      let prevScene = self.scene
      clearPress()
      if self.params?.item != params.item {
        _images?.cancel()
      }
      if boundItemHandle != params.item {
        loggedHandles.removeAll(keepingCapacity: true)
        // Another item: the previous item's nodes leave (`onDisappear`).
        visibility?.unbind()
        boundItemHandle = params.item
      }
      if layoutCache != nil || _images != nil {
        images.layoutCache = layoutCache
      }
      self.params = params
      setScene(scene)
      if scene.loggedNodeCount > 0 {
        dispatchImpressions(scene)
      }
      bindVisibility(scene, params: params)
      if let helper = a11y {
        helper.vp = params.vp
        if prevScene !== scene
          || (scene.lastDiffMask & (FlatScene.FLAT_DIFF_A11Y_NODES | FlatScene.FLAT_DIFF_STRINGS))
            != 0
        {
          helper.invalidateRoot()
        }
      }
    }

    private func dispatchImpressions(_ scene: FlatScene) {
      let count = scene.loggedNodeCount
      let vp = params?.vp ?? 0
      for i in 0..<count {
        let handle = scene.loggedHandle(i)
        if loggedHandles.insert(handle).inserted {
          Telemetry.shared.logImpression(
            elementId: scene.loggedId(i),
            metadata: scene.loggedMetadata(i, vp: vp),
            payload: scene.loggedPayload(i, vp: vp)
          )
        }
      }
    }

    /// Resets per-item state when the cell is recycled by a `FlatScrollView`, while keeping
    /// attached hybrid `mounts` and measured dimensions intact so the next `bind` can rebind child
    /// `UIHostingController` views in place without detaching, re-attaching, or re-laying them out.
    func onRecycled() {
      clearPress()
      _images?.cancel()
      cancelPendingSingleTap()
      unbindVisibility()
      loggedHandles.removeAll(keepingCapacity: true)
      boundItemHandle = -1
      scene = nil
      params = nil
      for i in 0..<mountCount where i < mounts.count {
        mounts[i].a11yElements.removeAll()
      }
      activeBleedPx = 0
      bleedView?.isHidden = true
      if let helper = a11y {
        helper.scene = nil
        helper.vp = 0
      }
    }

    /// Releases everything held by the bound scene (including detaching hybrid mounts to
    /// `hybridPool`).
    func unbind() {
      clearPress()
      _images?.cancel()
      cancelPendingSingleTap()
      unbindVisibility()
      while let m = mounts.popLast() {
        releaseMount(m)
      }
      mountCount = 0
      boundWidthPx = -1
      boundHeightPx = -1
      loggedHandles.removeAll(keepingCapacity: true)
      boundItemHandle = -1
      scene = nil
      params = nil
      activeBleedPx = 0
      bleedView?.isHidden = true
      if let helper = a11y {
        helper.scene = nil
        helper.vp = 0
      }
    }

    /// Binds the scene's lifecycle and visibility nodes, and observes the enclosing scroll views
    /// while any node tracks its visible ratio.
    private func bindVisibility(_ scene: FlatScene, params: FlatSceneParams) {
      guard scene.visibilityNodeCount > 0 || visibility?.isEmpty == false else { return }
      // A host outside a window (a prefetched cell) binds when it moves into one.
      guard window != nil else { return }
      let v = visibility ?? FlatSceneVisibility()
      visibility = v
      v.bind(env: env, vp: params.vp, scene: scene, pixelsPerPoint: CGFloat(params.density))
      refreshScrollObservations()
      v.update(in: self)
    }

    private func unbindVisibility() {
      visibility?.unbind()
      scrollObservations.removeAll()
    }

    /// Re-measures every tracked node's visible ratio (a scroll, a layout, a window change).
    private func updateVisibility() {
      guard let v = visibility, v.tracksRatio else { return }
      v.update(in: self)
    }

    private func refreshScrollObservations() {
      scrollObservations.removeAll()
      guard let v = visibility, v.tracksRatio, window != nil else { return }
      var ancestor = superview
      while let a = ancestor {
        if let scrollView = a as? UIScrollView {
          scrollObservations.append(
            scrollView.observe(\.contentOffset, options: [.new]) { [weak self] _, _ in
              MainActor.assumeIsolated { self?.updateVisibility() }
            })
        }
        ancestor = a.superview
      }
    }

    override func didMoveToWindow() {
      super.didMoveToWindow()
      if window == nil {
        cancelPendingSingleTap()
        // Leaving the window is leaving the hierarchy: the nodes fire `onDisappear`, as
        // SwiftUI's `onDisappear` does.
        unbindVisibility()
        return
      }
      if let scene, let params, visibility?.isEmpty != false {
        bindVisibility(scene, params: params)
      }
      refreshScrollObservations()
      updateVisibility()
    }

    func releaseHybridPool() {
      hybridPool?.releaseAll()
      hybridPool = nil
    }

    private func setScene(_ newScene: FlatScene) {
      let old = scene
      scene = newScene
      if LayoutBoundsProbe.enabled {
        LayoutBoundsProbe.track(self)
      }
      a11y?.scene = newScene
      let diffMask = newScene.lastDiffMask
      if (old !== newScene
        || (diffMask & (FlatScene.FLAT_DIFF_PAINT_OPS | FlatScene.FLAT_DIFF_STRINGS)) != 0)
        && newScene.stringsSize > 0
      {
        images.bind(scene: newScene)
      }
      var needsMountLayout = false
      if (old !== newScene || (diffMask & FlatScene.FLAT_DIFF_HYBRID_MOUNTS) != 0)
        && (mountCount > 0 || newScene.hybridMountCount > 0)
      {
        needsMountLayout = updateMounts(newScene)
      }
      let bleed = newScene.paintBleedPx
      activeBleedPx = bleed
      if bleed > 0 {
        let bv =
          bleedView
          ?? {
            let created = BleedCanvasView(frame: .zero)
            created.host = self
            insertSubview(created, at: 0)
            bleedView = created
            return created
          }()
        let scale = CGFloat(max(1.0, params?.density ?? 1.0))
        if bv.contentScaleFactor != scale {
          bv.contentScaleFactor = scale
        }
        bv.bleed = bleed
        bv.isHidden = false
        bv.frame = bounds.insetBy(dx: -bleed, dy: -bleed)
        bv.setNeedsDisplay()
      } else if let bv = bleedView, !bv.isHidden {
        bv.isHidden = true
      }
      if boundWidthPx != newScene.widthPx || boundHeightPx != newScene.heightPx || needsMountLayout
      {
        boundWidthPx = newScene.widthPx
        boundHeightPx = newScene.heightPx
        invalidateIntrinsicContentSize()
        setNeedsLayout()
      }
      setNeedsDisplay()
    }

    @discardableResult
    private func updateMounts(_ s: FlatScene) -> Bool {
      guard let p = params else { return false }
      let n = s.hybridMountCount
      if n == 0 && mountCount == 0 { return false }
      var needsLayout = mountCount != n
      while mounts.count > n {
        releaseMount(mounts.removeLast())
        needsLayout = true
      }
      let native: FlatNativeMounts? = {
        if let nm = nativeMounts { return nm }
        if let supplied = nativeMountsSupplier?() {
          nativeMounts = supplied
          return supplied
        }
        return nil
      }()

      for i in 0..<n {
        let handle = s.mountHandle(i)
        var m: Mount? = i < mounts.count ? mounts[i] : nil
        let stale = m != nil && (m!.handle != handle || m!.vp != p.vp)
        if let existing = m, stale, existing.entry == nil || native != nil {
          releaseMount(existing)
          m = nil
          needsLayout = true
        }
        if m == nil {
          let created = newMount(handle: handle, vp: p.vp, native: native)
          if i < mounts.count {
            mounts[i] = created
          } else {
            mounts.append(created)
          }
          m = created
          needsLayout = true
        }
        guard let mount = m else { continue }
        mount.handle = handle
        mount.vp = p.vp
        if let entry = mount.entry {
          entry.model.actionEnv = env
          entry.model.tracker = tracker
          entry.model.useDirectNodeRender = useDirectHybridRender
          let parent = c_upb_tree_parent(p.vp, handle)
          let nextBinding = FlatHybridBindingModel.Binding(
            handle: handle,
            parentHandle: parent,
            vp: p.vp
          )
          if entry.model.binding != nextBinding {
            entry.model.binding = nextBinding
          }
        }
        mount.view.isHidden = false
        let x = Int(s.mountX(i).rounded())
        let y = Int(s.mountY(i).rounded())
        let w = max(0, Int(s.mountWidth(i).rounded()))
        let h = max(0, Int(s.mountHeight(i).rounded()))
        if mount.wPx != w
          || mount.hPx != h
          || Int(mount.view.bounds.width.rounded()) != w
          || Int(mount.view.bounds.height.rounded()) != h
        {
          needsLayout = true
        } else if mount.xPx != x || mount.yPx != y {
          if !needsLayout {
            mount.xPx = x
            mount.yPx = y
            mount.view.frame = CGRect(
              x: CGFloat(x),
              y: CGFloat(y),
              width: CGFloat(w),
              height: CGFloat(h)
            )
          } else {
            needsLayout = true
          }
        }
      }
      mountCount = n
      return needsLayout
    }

    private func newMount(handle: Int64, vp: Int64, native: FlatNativeMounts?) -> Mount {
      if let view = native?.create(handle: handle, vp: vp) {
        addSubview(view)
        return Mount(entry: nil, view: view, handle: handle, vp: vp)
      }
      let pool =
        hybridPool
        ?? {
          let created = FlatHybridViewPool()
          hybridPool = created
          return created
        }()
      let entry = pool.acquire(
        env: env,
        tracker: tracker,
        useDirectNodeRender: useDirectHybridRender,
        contentProvider: hybridContent
      )
      addSubview(entry.view)
      return Mount(entry: entry, view: entry.view, handle: handle, vp: vp)
    }

    private func releaseMount(_ m: Mount) {
      m.a11yElements.removeAll()
      if let entry = m.entry {
        hybridPool?.release(entry)
      } else {
        m.view.removeFromSuperview()
        let native = nativeMounts ?? nativeMountsSupplier?()
        native?.release(m.view)
      }
    }

    /// The child `UIView` of hybrid mount `i`, for tests.
    func mountView(_ i: Int) -> UIView? {
      guard i >= 0, i < mountCount, i < mounts.count else { return nil }
      return mounts[i].view
    }

    override var intrinsicContentSize: CGSize {
      guard let s = scene else { return .zero }
      return CGSize(width: CGFloat(s.widthPx), height: CGFloat(s.heightPx))
    }

    override func sizeThatFits(_ size: CGSize) -> CGSize {
      guard let s = scene else { return .zero }
      return CGSize(width: CGFloat(s.widthPx), height: CGFloat(s.heightPx))
    }

    override func layoutSubviews() {
      super.layoutSubviews()
      updateVisibility()
      guard let s = scene else { return }
      if activeBleedPx > 0, let bv = bleedView {
        let targetFrame = bounds.insetBy(dx: -activeBleedPx, dy: -activeBleedPx)
        if bv.frame != targetFrame {
          bv.frame = targetFrame
          bv.setNeedsDisplay()
        }
      }
      for i in 0..<mountCount {
        guard i < s.hybridMountCount, i < mounts.count else { break }
        let mount = mounts[i]
        let x = Int(s.mountX(i).rounded())
        let y = Int(s.mountY(i).rounded())
        let w = max(0, Int(s.mountWidth(i).rounded()))
        let h = max(0, Int(s.mountHeight(i).rounded()))
        let sizeChanged =
          mount.wPx != w
          || mount.hPx != h
          || Int(mount.view.bounds.width.rounded()) != w
          || Int(mount.view.bounds.height.rounded()) != h
        mount.xPx = x
        mount.yPx = y
        mount.wPx = w
        mount.hPx = h
        mount.view.frame = CGRect(
          x: CGFloat(x),
          y: CGFloat(y),
          width: CGFloat(w),
          height: CGFloat(h)
        )
        if sizeChanged {
          mount.view.layoutIfNeeded()
        }
      }
    }

    fileprivate func drawSceneContent(in cgContext: CGContext, scene s: FlatScene) {
      replayer.draw(in: cgContext, scene: s, images: _images)
      if pressedIndex >= 0 && pressedRunRef == -1 && !hitRect.isEmpty {
        cgContext.saveGState()
        let overlayArgb: Int32 = (params?.dark == true) ? 0x1AFF_FFFF : 0x1A00_0000
        cgContext.setFillColor(cgColorFromArgb(overlayArgb))
        cgContext.fill(hitRect)
        cgContext.restoreGState()
      }
    }

    override func setNeedsDisplay() {
      super.setNeedsDisplay()
      if activeBleedPx > 0 {
        bleedView?.setNeedsDisplay()
      }
    }

    override func draw(_ rect: CGRect) {
      guard activeBleedPx <= 0,
        let cgContext = UIGraphicsGetCurrentContext(),
        let s = scene
      else { return }
      drawSceneContent(in: cgContext, scene: s)
    }

    // MARK: - Touch Handling

    @discardableResult
    func dispatchTouchDown(x: Float, y: Float) -> Bool {
      guard let s = scene, let p = params else { return false }
      var i = s.hitTest(x: x, y: y)
      var runRef: Int32 = -1
      while i >= 0 && (s.hitFlags(i) & FlatScene.HIT_FLAG_RUN_ACTIONS) != 0 {
        runRef = FlatNodeActions.runRefAt(
          vp: p.vp,
          handle: s.hitHandle(i),
          x: x - s.hitLeft(i),
          y: y - s.hitTop(i)
        )
        if runRef != -1 { break }
        i = s.hitTest(x: x, y: y, below: i)
      }
      guard i >= 0 else { return false }
      pressedIndex = i
      pressedHandle = s.hitHandle(i)
      pressedRunRef = runRef
      longPressFired = false
      let l = CGFloat(floor(s.hitLeft(i)))
      let t = CGFloat(floor(s.hitTop(i)))
      let r = CGFloat(ceil(s.hitRight(i)))
      let b = CGFloat(ceil(s.hitBottom(i)))
      hitRect = CGRect(x: l, y: t, width: max(0, r - l), height: max(0, b - t))

      if runRef != -1 {
        scheduleLongPress()
        return true
      }

      let flags = s.hitFlags(i)
      if (flags & FlatScene.HIT_FLAG_HOVER_OR_ACTIVE) != 0 {
        setActive(pressedHandle)
      }
      pressPrefetchRoute = FlatNodeActions.pressStart(env: env, vp: p.vp, handle: pressedHandle)
      let longPressable =
        (flags & Self.HIT_FLAG_LONG_PRESS) != 0
        || FlatNodeActions.hasLongClick(vp: p.vp, handle: pressedHandle)
      if longPressable {
        scheduleLongPress()
      }
      setNeedsDisplay()
      return true
    }

    @discardableResult
    func dispatchTouchMove(x: Float, y: Float) -> Bool {
      guard pressedIndex >= 0 else { return false }
      let pt = CGPoint(x: CGFloat(x), y: CGFloat(y))
      if !hitRect.insetBy(dx: -touchSlop, dy: -touchSlop).contains(pt) {
        cancelPress()
      }
      return true
    }

    @discardableResult
    func dispatchTouchUp(x: Float, y: Float) -> Bool {
      guard pressedIndex >= 0, let p = params else { return false }
      let handle = pressedHandle
      let runRef = pressedRunRef
      let shouldClick = !longPressFired
      longPressWorkItem?.cancel()
      longPressWorkItem = nil
      if shouldClick && runRef != -1 {
        FlatNodeActions.runAction(
          env: env,
          vp: p.vp,
          handle: handle,
          runRef: runRef,
          triggers: FAST_TEXT_RUN_TAP_TRIGGERS
        )
      } else if shouldClick, let s = scene,
        (s.hitFlags(pressedIndex) & FlatScene.HIT_FLAG_DOUBLE_TAP) != 0
      {
        pressPrefetchRoute = nil
        let localPt = CGPoint(x: CGFloat(x) - hitRect.minX, y: CGFloat(y) - hitRect.minY)
        releaseOnDoubleTapRegion(handle: handle, vp: p.vp, location: localPt)
      } else if shouldClick {
        pressPrefetchRoute = nil
        let localPt = CGPoint(x: CGFloat(x) - hitRect.minX, y: CGFloat(y) - hitRect.minY)
        FlatNodeActions.click(env: env, vp: p.vp, handle: handle, location: localPt)
        clickObserver?(handle)
      }
      clearPress()
      return true
    }

    /// A release on a `HIT_FLAG_DOUBLE_TAP` region: the second one on the same node within
    /// ``doubleTapInterval`` runs `onDoubleTap`; otherwise the single tap waits that long.
    private func releaseOnDoubleTapRegion(handle: Int64, vp: Int64, location: CGPoint) {
      if let pending = pendingSingleTap, pendingSingleTapHandle == handle {
        pending.cancel()
        pendingSingleTap = nil
        FlatNodeActions.runTrigger(
          env: env, vp: vp, handle: handle, trigger: "onDoubleTap",
          actionKey: "\(UpbNode(handle: handle).id(vp: vp)):onDoubleTap")
        return
      }
      // A tap waiting on another node completes now.
      if let pending = pendingSingleTap {
        pendingSingleTap = nil
        pending.perform()
        pending.cancel()
      }
      let env = self.env
      let item = DispatchWorkItem { [weak self] in
        MainActor.assumeIsolated {
          self?.pendingSingleTap = nil
          FlatNodeActions.click(env: env, vp: vp, handle: handle, location: location)
          self?.clickObserver?(handle)
        }
      }
      pendingSingleTap = item
      pendingSingleTapHandle = handle
      DispatchQueue.main.asyncAfter(deadline: .now() + Self.doubleTapInterval, execute: item)
    }

    private func cancelPendingSingleTap() {
      pendingSingleTap?.cancel()
      pendingSingleTap = nil
    }

    @discardableResult
    func dispatchTouchCancel() -> Bool {
      let wasPressed = pressedIndex >= 0
      cancelPress()
      return wasPressed
    }

    /// Convenience helper for tests to simulate a complete tap at `(x, y)`.
    @discardableResult
    func performTap(x: Float, y: Float) -> Bool {
      guard dispatchTouchDown(x: x, y: y) else { return false }
      return dispatchTouchUp(x: x, y: y)
    }

    private func scheduleLongPress() {
      longPressWorkItem?.cancel()
      let item = DispatchWorkItem { [weak self] in
        self?.fireLongPress()
      }
      longPressWorkItem = item
      DispatchQueue.main.asyncAfter(deadline: .now() + longPressTimeout, execute: item)
    }

    private func fireLongPress() {
      guard pressedIndex >= 0 else { return }
      let vp = params?.vp ?? 0
      if pressedRunRef != -1 {
        if FlatNodeActions.runAction(
          env: env,
          vp: vp,
          handle: pressedHandle,
          runRef: pressedRunRef,
          triggers: FAST_TEXT_RUN_LONG_PRESS_TRIGGERS
        ) {
          longPressFired = true
        }
        return
      }
      longPressFired = true
      FlatNodeActions.longClick(env: env, vp: vp, handle: pressedHandle)
      if let route = pressPrefetchRoute {
        PrefetchManager.shared.cancelPrefetch(route: route)
        pressPrefetchRoute = nil
      }
    }

    private func cancelPress() {
      if let route = pressPrefetchRoute {
        PrefetchManager.shared.cancelPrefetch(route: route)
        pressPrefetchRoute = nil
      }
      clearPress()
    }

    private func clearPress() {
      longPressWorkItem?.cancel()
      longPressWorkItem = nil
      if let route = pressPrefetchRoute {
        PrefetchManager.shared.cancelPrefetch(route: route)
        pressPrefetchRoute = nil
      }
      let wasPressed = pressedIndex >= 0
      pressedIndex = -1
      pressedHandle = 0
      pressedRunRef = -1
      if activeHandle != 0 {
        setActive(0)
      } else if wasPressed {
        setNeedsDisplay()
      }
    }

    private func setActive(_ handle: Int64) {
      guard activeHandle != handle else { return }
      activeHandle = handle
      guard let p = params, let next = p.build(activeHandle: handle).scene else {
        setNeedsDisplay()
        return
      }
      setScene(next)
    }

    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
      guard let touch = touches.first else {
        super.touchesBegan(touches, with: event)
        return
      }
      let pt = touch.location(in: self)
      if !dispatchTouchDown(x: Float(pt.x), y: Float(pt.y)) {
        super.touchesBegan(touches, with: event)
      }
    }

    override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
      guard let touch = touches.first else {
        super.touchesMoved(touches, with: event)
        return
      }
      let pt = touch.location(in: self)
      if !dispatchTouchMove(x: Float(pt.x), y: Float(pt.y)) {
        super.touchesMoved(touches, with: event)
      }
    }

    override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
      guard let touch = touches.first else {
        super.touchesEnded(touches, with: event)
        return
      }
      let pt = touch.location(in: self)
      if !dispatchTouchUp(x: Float(pt.x), y: Float(pt.y)) {
        super.touchesEnded(touches, with: event)
      }
    }

    override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
      if !dispatchTouchCancel() {
        super.touchesCancelled(touches, with: event)
      }
    }

    override func willMove(toWindow newWindow: UIWindow?) {
      super.willMove(toWindow: newWindow)
      if newWindow == nil {
        clearPress()
      }
    }

    // MARK: - Accessibility

    override var accessibilityElements: [Any]? {
      get {
        var list: [Any] = obtainA11y().elements()
        if mountCount > 0 {
          for i in 0..<mountCount where i < mounts.count {
            let m = mounts[i]
            if m.entry != nil {
              m.a11yElements = FlatNodeActions.subtreeAccessibilityElements(
                vp: m.vp,
                rootHandle: m.handle,
                env: env,
                hostView: m.view
              )
              list.append(contentsOf: m.a11yElements)
            }
            list.append(m.view)
          }
        }
        return list
      }
      set {}
    }
  }
#endif
