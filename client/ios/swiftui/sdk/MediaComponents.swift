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

@preconcurrency import AVFoundation
import os
import AVKit
import SwiftUI
import WebKit
import aether_client_core_shared

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

/// Resolves Aether icon names to the SF Symbol iOS draws, through the shared icon table
/// (`core/styles/icons.json`) in core: `sys.icon.*` token overrides first, then the table's semantic
/// names, aliases and glyph values, then its SF column. There is no iOS copy of the table.
public enum SemanticIcons {
  /// A name resolved through core: the SF Symbol it draws with (empty for a `material:` name) and
  /// the table's `aether_common::icons` flags.
  public struct ResolvedIcon: Equatable {
    public let symbol: String
    public let flags: Int32

    public init(symbol: String, flags: Int32) {
      self.symbol = symbol
      self.flags = flags
    }

    /// `FLAG_IMPLIES_OUTLINE`: an outline alias (`favorite_border`), so an UNSPECIFIED fill draws
    /// the outline.
    public var impliesOutline: Bool { flags & SemanticIcons.flagImpliesOutline != 0 }
  }

  /// `aether_common::icons::FLAG_MIRROR_RTL`. iOS does not act on it: see `IconSpec`.
  public static let flagMirrorRtl: Int32 = 1
  /// `aether_common::icons::FLAG_IMPLIES_OUTLINE`.
  public static let flagImpliesOutline: Int32 = 2

  /// The lookups for one token generation, keyed by the trimmed raw name; guarded by `lock`.
  private final class Cache: @unchecked Sendable {
    let lock = NSLock()
    var entries: [String: ResolvedIcon] = [:]
    var tokensGeneration: UInt64 = .max
  }
  private static let cache = Cache()
  /// Bound for the cache: icon names are a small set, but a bound name can be any string.
  private static let maxCachedIcons = 512

  /// `name` (a semantic name, alias, glyph name, `sf:<symbol>`, `material:<name>`, or a
  /// `sys.icon.*` token reference) resolved through core. Memoised per token generation
  /// (`TokenResolver.shared.cacheGeneration`, which moves whenever the core's tokens do), so a
  /// SwiftUI body evaluation costs no uniffi round-trip for a name it has seen.
  public static func resolve(_ name: String) -> ResolvedIcon {
    let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !trimmed.isEmpty else { return ResolvedIcon(symbol: "", flags: 0) }
    let generation = TokenResolver.shared.cacheGeneration
    cache.lock.lock()
    if generation != cache.tokensGeneration {
      cache.entries.removeAll(keepingCapacity: true)
      cache.tokensGeneration = generation
    }
    if let cached = cache.entries[trimmed] {
      cache.lock.unlock()
      return cached
    }
    cache.lock.unlock()
    let resolved = ResolvedIcon(
      symbol: aetherResolveSfSymbol(name: trimmed), flags: aetherIconFlags(name: trimmed))
    cache.lock.lock()
    if cache.tokensGeneration == generation, cache.entries.count < maxCachedIcons {
      cache.entries[trimmed] = resolved
    }
    cache.lock.unlock()
    return resolved
  }

  /// The SF Symbol `name` draws with (`resolve(name).symbol`); empty for a `material:` name, which
  /// has no SF Symbol. An unknown name comes back as written.
  public static func resolveSFSymbol(_ name: String) -> String { resolve(name).symbol }

  /// One parsed vector path in a `BundleGlyph`.
  public struct BundlePath: Sendable {
    public let d: String
    public let path: Path
    public let evenOdd: Bool
    public let argb: UInt32
    public let opacity: CGFloat
  }

  /// Pre-parsed multi-path vector glyph resolved from `IconBundle`.
  public struct BundleGlyph: Sendable {
    public let viewBoxMinX: CGFloat
    public let viewBoxMinY: CGFloat
    public let viewBoxW: CGFloat
    public let viewBoxH: CGFloat
    public let mirrorRtl: Bool
    public let paths: [BundlePath]
  }

  private final class BundleCache: @unchecked Sendable {
    let lock = NSLock()
    var entries: [String: BundleGlyph?] = [:]
    var generationKey: UInt64 = .max
  }
  private static let bundleCache = BundleCache()

  /// Loads serialized `IconBundle` bytes into the core icon bundle resolver.
  @discardableResult
  public static func loadIconBundleBytes(_ bytes: Data) -> Bool {
    guard !bytes.isEmpty else { return false }
    let ok = aetherLoadIconBundleBytes(bytes: bytes)
    bundleCache.lock.lock()
    bundleCache.entries.removeAll(keepingCapacity: true)
    bundleCache.generationKey = .max
    bundleCache.lock.unlock()
    return ok
  }

  /// Clears any loaded `IconBundle` in the core icon bundle resolver (for tests).
  public static func clearIconBundle() {
    aetherClearIconBundle()
    bundleCache.lock.lock()
    bundleCache.entries.removeAll(keepingCapacity: true)
    bundleCache.generationKey = .max
    bundleCache.lock.unlock()
  }

  private static func parseViewBox(_ raw: String) -> (CGFloat, CGFloat, CGFloat, CGFloat) {
    let parts = raw.split(whereSeparator: { $0.isWhitespace || $0 == "," })
    guard parts.count == 4,
      let minX = Double(parts[0]),
      let minY = Double(parts[1]),
      let w = Double(parts[2]), w > 0,
      let h = Double(parts[3]), h > 0
    else {
      return (0, 0, 24, 24)
    }
    return (CGFloat(minX), CGFloat(minY), CGFloat(w), CGFloat(h))
  }

  /// Resolves `name` from the active `IconBundle` (`material:<name>`, custom SVGs, or catalog
  /// overrides whose `platforms` explicitly includes iOS/macOS), returning `nil` when the icon
  /// should draw with native SF Symbols (`resolveSFSymbol`).
  public static func resolveBundleGlyph(
    _ name: String, fill: IconFill, cssWeight: Int32
  ) -> BundleGlyph? {
    let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !trimmed.isEmpty, !trimmed.hasPrefix("sf:") else { return nil }
    let fillRaw: Int32 =
      switch fill {
      case .unspecified: 0
      case .outline: 1
      case .filled: 2
      }
    #if os(macOS)
      let platformRaw: Int32 = 4  // PLATFORM_MACOS
    #else
      let platformRaw: Int32 = 1  // PLATFORM_IOS
    #endif
    let gen = (TokenResolver.shared.cacheGeneration &* 31) ^ aetherIconBundleGeneration()
    let cacheKey = "\(trimmed)|\(fillRaw)|\(cssWeight)"
    bundleCache.lock.lock()
    if gen != bundleCache.generationKey {
      bundleCache.entries.removeAll(keepingCapacity: true)
      bundleCache.generationKey = gen
    }
    if let hit = bundleCache.entries[cacheKey] {
      bundleCache.lock.unlock()
      return hit
    }
    bundleCache.lock.unlock()

    let resolved: BundleGlyph?
    if let rg = aetherResolveIconGlyph(
      name: trimmed, fill: fillRaw, weight: cssWeight, platform: platformRaw),
      !rg.paths.isEmpty
    {
      let (vx, vy, vw, vh) = parseViewBox(rg.viewBox)
      let parsedPaths: [BundlePath] = rg.paths.compactMap { p in
        guard !p.d.isEmpty else { return nil }
        let path = SvgPathCache.path(for: p.d, parse: SvgVectorView.parseSvgPath)
        let op = p.opacity > 0 ? CGFloat(min(1, max(0, p.opacity))) : 1.0
        return BundlePath(
          d: p.d, path: path, evenOdd: p.evenOdd, argb: p.argb, opacity: op)
      }
      resolved =
        parsedPaths.isEmpty
        ? nil
        : BundleGlyph(
          viewBoxMinX: vx, viewBoxMinY: vy, viewBoxW: vw, viewBoxH: vh,
          mirrorRtl: rg.mirrorRtl, paths: parsedPaths)
    } else {
      resolved = nil
    }

    bundleCache.lock.lock()
    if bundleCache.generationKey == gen, bundleCache.entries.count < maxCachedIcons {
      bundleCache.entries[cacheKey] = resolved
    }
    bundleCache.lock.unlock()
    return resolved
  }
}

/// What an ICON node draws, decided by pure functions so it can be unit-tested: SF Symbol glyphs do
/// not show in a `layer.render(in:)` raster.
///
/// - Fill (`icon_fill`): FILLED is `.symbolVariant(.fill)` (`heart.fill` where the symbol has one),
///   OUTLINE is `.symbolVariant(.none)` (so a container that fills symbols, like a tab bar, does
///   not), UNSPECIFIED leaves the variant alone, unless the name is an outline alias
///   (`favorite_border`), which implies OUTLINE.
/// - Weight: the node's CSS font weight as the symbol's weight, all nine steps.
/// - Family (`icon-style.family`: outlined/rounded/sharp) is a Material corner style. SF Symbols
///   have one design, with no rounded or sharp family, so iOS does not read the token.
/// - RTL: the table's `mirror_rtl` (`flagMirrorRtl`) is for Material glyphs. The SF Symbols it
///   names that point (`chevron.backward`, `arrow.uturn.forward`, ...) localize themselves, so iOS
///   ignores the flag, and also ignores the node's `mirror_in_rtl` for those symbols (flipping one
///   would undo its own localization). Any other symbol flips when the node says `mirror_in_rtl`.
public enum IconSpec {
  /// The symbol variant `fill` asks for; nil leaves the variant to the environment.
  public static func symbolVariant(for fill: IconFill, impliesOutline: Bool = false)
    -> SymbolVariants?
  {
    switch fill {
    case .unspecified where impliesOutline: return SymbolVariants.none
    case .filled: return .fill
    case .outline: return SymbolVariants.none
    case .unspecified: return nil
    }
  }

  /// The SF Symbol weight for a CSS font weight (100...900, nearest step); nil when unset.
  public static func symbolWeight(cssWeight: Int32) -> Font.Weight? {
    guard cssWeight > 0 else { return nil }
    switch cssWeight {
    case ..<150: return .ultraLight
    case 150..<250: return .thin
    case 250..<350: return .light
    case 350..<450: return .regular
    case 450..<550: return .medium
    case 550..<650: return .semibold
    case 650..<750: return .bold
    case 750..<850: return .heavy
    default: return .black
    }
  }

  /// The icon's point size: an explicit width, then the typed size (XS...XL = 14/16/20/24/32), then
  /// the font size, then 20 -- Android's order.
  public static func pointSize(
    width: CGFloat?, componentSize: ComponentSize, fontSize: CGFloat?
  ) -> CGFloat {
    if let w = width, w > 0 { return w }
    switch componentSize {
    case .xs: return 14
    case .sm: return 16
    case .md: return 20
    case .lg: return 24
    case .xl: return 32
    case .unspecified: break
    }
    if let fs = fontSize, fs > 0 { return fs }
    return 20
  }

  /// Whether the glyph is flipped in right-to-left layouts: on the node's `mirror_in_rtl`, except
  /// for a symbol the table marks `mirror_rtl` (`flags`), which is one that localizes itself
  /// (`chevron.backward`), so flipping it would point it the wrong way. The table's flag alone
  /// never flips an SF Symbol.
  public static func flipsInRtl(mirrorInRtl: Bool, flags: Int32) -> Bool {
    mirrorInRtl && flags & SemanticIcons.flagMirrorRtl == 0
  }

  /// The label an icon is announced by, or nil when it is decorative (no label) or hidden: an icon
  /// is never announced by its symbol name.
  public static func accessibilityLabel(label: String?, hidden: Bool) -> String? {
    guard !hidden, let label = label, !label.isEmpty else { return nil }
    return label
  }

  /// The icon view: `symbol` at `size`/`weight`, in `variant`, tinted, flipped and labelled as given.
  /// An empty `symbol` (a `material:` name) draws nothing in a box of the icon's size.
  static func view(
    symbol: String, size: CGFloat, weight: Font.Weight?, variant: SymbolVariants?, tint: Color?,
    flipsInRtl: Bool, a11yLabel: String?
  ) -> AnyView {
    guard !symbol.isEmpty else {
      return AnyView(Color.clear.frame(width: size, height: size).accessibilityHidden(true))
    }
    var image = AnyView(
      Image(systemName: symbol)
        .font(weight.map { .system(size: size, weight: $0) } ?? .system(size: size))
    )
    if let variant = variant {
      image = AnyView(image.symbolVariant(variant))
    }
    if let tint = tint {
      image = AnyView(image.foregroundStyle(tint))
    }
    let flipped = image.flipsForRightToLeftLayoutDirection(flipsInRtl)
    if let label = a11yLabel {
      return AnyView(flipped.accessibilityElement(children: .ignore).accessibilityLabel(label))
    }
    return AnyView(flipped.accessibilityHidden(true))
  }

  #if canImport(UIKit)
    /// The `UIImage.SymbolWeight` of a SwiftUI symbol weight (nil: regular), for drawing a
    /// symbol outside SwiftUI (the flat canvas, `FlatSceneReplayer`).
    static func uiSymbolWeight(_ weight: Font.Weight?) -> UIImage.SymbolWeight {
      switch weight {
      case .some(.ultraLight): return .ultraLight
      case .some(.thin): return .thin
      case .some(.light): return .light
      case .some(.medium): return .medium
      case .some(.semibold): return .semibold
      case .some(.bold): return .bold
      case .some(.heavy): return .heavy
      case .some(.black): return .black
      default: return .regular
      }
    }
  #endif
}

/// Registers the frame of each icon's SF Symbol with the core (`register_icon_symbol_metrics` in
/// `core/src/flat_icon.rs`), so the flat canvas lays an icon out at the frame SwiftUI gives it.
/// The core lays icons out at registered frames on Apple platforms
/// (`c_aether_set_icon_symbol_metrics_mode`, from `FastTextFontRegistry`); a scene with an icon
/// whose frame is not known yet renders through SwiftUI, whose icon view registers it here.
internal enum FlatIconSymbolMetrics {
  private static let lock = NSLock()
  nonisolated(unsafe) private static var registered = Set<String>()

  /// Registers `symbol` (`SemanticIcons.resolve(rawName).symbol`) for `rawName` at CSS
  /// weight `cssWeight` (0: unset), once per pair.
  static func register(rawName: String, symbol: String, cssWeight: Int32) {
    #if canImport(UIKit)
      let name = rawName.trimmingCharacters(in: .whitespacesAndNewlines)
      guard !name.isEmpty else { return }
      let key = "\(name)\u{1}\(cssWeight)"
      lock.lock()
      let fresh = registered.insert(key).inserted
      lock.unlock()
      guard fresh else { return }
      var widthPerPt: CGFloat = 1
      var heightPerPt: CGFloat = 1
      if !symbol.isEmpty {
        let reference: CGFloat = 100
        let config = UIImage.SymbolConfiguration(
          pointSize: reference,
          weight: IconSpec.uiSymbolWeight(IconSpec.symbolWeight(cssWeight: cssWeight)))
        guard let image = UIImage(systemName: symbol, withConfiguration: config) else {
          // An unknown symbol draws nothing in SwiftUI's empty image frame: keep the fallback.
          lock.lock()
          registered.remove(key)
          lock.unlock()
          return
        }
        widthPerPt = image.size.width / reference
        heightPerPt = image.size.height / reference
      }
      // A name with no SF Symbol (`material:`) keeps a square box of the icon's size.
      var bytes = Array(name.utf8)
      bytes.withUnsafeMutableBufferPointer { buf in
        c_aether_register_icon_symbol_metrics(
          buf.baseAddress, buf.count, cssWeight, Float(widthPerPt), Float(heightPerPt))
      }
    #endif
  }
}

/// Embedded web content for HTML / IFRAME nodes.
///
/// Mirrors Android's WebView setup (ComponentRegistry.kt:2468-2473): JavaScript is enabled only
/// when the node has no `sandbox` attribute or its sandbox explicitly grants `allow-scripts`.
/// Navigation is restricted to `https:` (plus `http:` in dev mode) and `about:blank`; every other
/// scheme (`javascript:`, `file:`, custom URL schemes) is cancelled by the navigation delegate.
#if canImport(UIKit)
  public struct SwiftUIWebView: UIViewRepresentable {
    public var html: String = ""
    public var url: String = ""
    public var allowsScripts: Bool = true
    /// `embed_params`: a JSON value handed to the embedded document (`embedParamsScript`).
    public var params: String = ""
    /// Called on `@MainActor` when the user long-presses an `<img>` element inside the web view.
    public var onImageLongPress: (@MainActor @Sendable (String, String) -> Void)? = nil

    public init(
      html: String = "",
      url: String = "",
      allowsScripts: Bool = true,
      params: String = "",
      onImageLongPress: (@MainActor @Sendable (String, String) -> Void)? = nil
    ) {
      self.html = html
      self.url = url
      self.allowsScripts = allowsScripts
      self.params = params
      self.onImageLongPress = onImageLongPress
    }

    /// Creates the view with the sandbox semantics of an HTML `sandbox` attribute: `nil` (no
    /// attribute) permits scripts, any other value permits them only if it lists `allow-scripts`.
    public init(
      html: String = "",
      url: String = "",
      sandbox: String?,
      params: String = "",
      onImageLongPress: (@MainActor @Sendable (String, String) -> Void)? = nil
    ) {
      self.init(
        html: html, url: url,
        allowsScripts: sandbox == nil || sandbox!.contains("allow-scripts"),
        params: params,
        onImageLongPress: onImageLongPress)
    }

    public typealias Coordinator = WebViewCoordinator

    public func makeCoordinator() -> Coordinator {
      Coordinator()
    }

    public func makeUIView(context: Context) -> WKWebView {
      makeAetherWKWebView(
        allowsScripts: allowsScripts, coordinator: context.coordinator, view: self)
    }

    public func updateUIView(_ uiView: WKWebView, context: Context) {
      updateAetherWKWebView(uiView, coordinator: context.coordinator, view: self)
    }
  }
#elseif canImport(AppKit)
  public struct SwiftUIWebView: NSViewRepresentable {
    public var html: String = ""
    public var url: String = ""
    public var allowsScripts: Bool = true
    /// `embed_params`: a JSON value handed to the embedded document (`embedParamsScript`).
    public var params: String = ""
    /// Called on `@MainActor` when the user long-presses an `<img>` element inside the web view.
    public var onImageLongPress: (@MainActor @Sendable (String, String) -> Void)? = nil

    public init(
      html: String = "",
      url: String = "",
      allowsScripts: Bool = true,
      params: String = "",
      onImageLongPress: (@MainActor @Sendable (String, String) -> Void)? = nil
    ) {
      self.html = html
      self.url = url
      self.allowsScripts = allowsScripts
      self.params = params
      self.onImageLongPress = onImageLongPress
    }

    /// Creates the view with the sandbox semantics of an HTML `sandbox` attribute: `nil` (no
    /// attribute) permits scripts, any other value permits them only if it lists `allow-scripts`.
    public init(
      html: String = "",
      url: String = "",
      sandbox: String?,
      params: String = "",
      onImageLongPress: (@MainActor @Sendable (String, String) -> Void)? = nil
    ) {
      self.init(
        html: html, url: url,
        allowsScripts: sandbox == nil || sandbox!.contains("allow-scripts"),
        params: params,
        onImageLongPress: onImageLongPress)
    }

    public typealias Coordinator = WebViewCoordinator

    public func makeCoordinator() -> Coordinator {
      Coordinator()
    }

    public func makeNSView(context: Context) -> WKWebView {
      makeAetherWKWebView(
        allowsScripts: allowsScripts, coordinator: context.coordinator, view: self)
    }

    public func updateNSView(_ nsView: WKWebView, context: Context) {
      updateAetherWKWebView(nsView, coordinator: context.coordinator, view: self)
    }
  }
#endif

public final class WebViewCoordinator: NSObject, WKNavigationDelegate {
  public var lastLoadedUrl: String = ""
  public var lastLoadedHtml: String = ""
  var lastAllowsScripts: Bool? = nil
  /// The current `embed_params` script, delivered each time a page finishes loading and again
  /// when it changes while one is shown. Mirrors Android `EmbedParamsDelivery`.
  var paramsScript: String? = nil
  var onImageLongPress: (@MainActor @Sendable (String, String) -> Void)? = nil
  #if canImport(UIKit)
    weak var imageLongPressRecognizer: UILongPressGestureRecognizer? = nil
    fileprivate var imageLongPressGate: WebViewImageLongPressGate? = nil
  #elseif canImport(AppKit)
    weak var imageLongPressRecognizer: NSPressGestureRecognizer? = nil
  #endif
  private var awaitingInitialLoad = false
  private var onInitialPage = false
  private var deliveredScript: String? = nil

  /// JavaScript snippet run in `WKContentWorld.defaultClient` (isolated from page scripts and
  /// active even when `allowsContentJavaScript == false`) to inspect whether `(x, y)` hits an
  /// `<img>` element and return its `src` and `alt`.
  static func imageHitTestScript(x: Double, y: Double) -> String {
    """
    (function(){
      var el = document.elementFromPoint(\(x), \(y));
      while (el && el.nodeType === 1 && String(el.tagName || '').toUpperCase() !== 'IMG') { el = el.parentElement; }
      if (!el || String(el.tagName || '').toUpperCase() !== 'IMG') return null;
      var src = el.getAttribute('src') || el.currentSrc || el.src || '';
      var alt = el.getAttribute('alt') || '';
      return { src: String(src), alt: String(alt) };
    })()
    """
  }

  /// Validates that a long-pressed image `src` uses a safe web, data-image, blob, or relative URL
  /// (blocking `javascript:`, `vbscript:`, `file:`, and control characters).
  static func isAllowedImageLongPressSource(_ raw: String) -> Bool {
    let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !trimmed.isEmpty else { return false }
    if trimmed.unicodeScalars.contains(where: { $0.value < 0x20 || $0.value == 0x7f }) {
      return false
    }
    if trimmed.hasPrefix("//") || trimmed.hasPrefix("/") || trimmed.hasPrefix("./")
      || trimmed.hasPrefix("../")
    {
      return true
    }
    guard let colon = trimmed.firstIndex(of: ":") else { return true }
    let schemePart = String(trimmed[..<colon])
    let isScheme =
      schemePart.first?.isLetter == true
      && schemePart.allSatisfy { $0.isLetter || $0.isNumber || $0 == "+" || $0 == "-" || $0 == "." }
    guard isScheme else { return true }
    switch schemePart.lowercased() {
    case "http", "https", "blob":
      return true
    case "data":
      return trimmed.lowercased().hasPrefix("data:image/")
    default:
      return false
    }
  }

  /// Extracts a validated `(src, alt)` pair from `imageHitTestScript` output.
  static func parseImageHitResult(_ raw: Any?) -> (src: String, alt: String)? {
    guard let dict = raw as? [String: Any] else { return nil }
    let src = (dict["src"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
    guard isAllowedImageLongPressSource(src) else { return nil }
    let alt = (dict["alt"] as? String) ?? ""
    return (src: src, alt: alt)
  }

  #if canImport(UIKit)
    @MainActor @objc func handleImageLongPress(_ recognizer: UILongPressGestureRecognizer) {
      guard recognizer.state == .began,
        let callback = onImageLongPress,
        let webView = recognizer.view as? WKWebView
      else { return }
      let point = recognizer.location(in: webView)
      let script = Self.imageHitTestScript(x: Double(point.x), y: Double(point.y))
      Task { @MainActor [weak webView] in
        guard let webView else { return }
        guard
          let raw = try? await webView.evaluateJavaScript(
            script, in: nil, contentWorld: .defaultClient),
          let hit = Self.parseImageHitResult(raw)
        else { return }
        callback(hit.src, hit.alt)
      }
    }
  #elseif canImport(AppKit)
    @MainActor @objc func handleImageLongPress(_ recognizer: NSPressGestureRecognizer) {
      guard recognizer.state == .began,
        let callback = onImageLongPress,
        let webView = recognizer.view as? WKWebView
      else { return }
      let point = recognizer.location(in: webView)
      let cssY = webView.isFlipped ? Double(point.y) : Double(webView.bounds.height - point.y)
      let script = Self.imageHitTestScript(x: Double(point.x), y: cssY)
      Task { @MainActor [weak webView] in
        guard let webView else { return }
        guard
          let raw = try? await webView.evaluateJavaScript(
            script, in: nil, contentWorld: .defaultClient),
          let hit = Self.parseImageHitResult(raw)
        else { return }
        callback(hit.src, hit.alt)
      }
    }
  #endif

  /// Marks the start of a host-initiated document load (`load` / `loadHTMLString`).
  func beginLoad() {
    awaitingInitialLoad = true
    onInitialPage = false
    deliveredScript = nil
  }

  public func webView(
    _ webView: WKWebView, didStartProvisionalNavigation navigation: WKNavigation!
  ) {
    if !awaitingInitialLoad {
      // A subsequent in-page navigation left the initial document; stop delivering params.
      onInitialPage = false
    }
  }

  public func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
    if awaitingInitialLoad {
      awaitingInitialLoad = false
      onInitialPage = true
    }
    deliverParams(to: webView)
  }

  /// Posts `paramsScript` into `webView`'s initial page if it has loaded and has not received it.
  func deliverParams(to webView: WKWebView) {
    guard let script = paramsScript, onInitialPage, script != deliveredScript else { return }
    deliveredScript = script
    webView.evaluateJavaScript(script, completionHandler: nil)
  }

  public func webView(
    _ webView: WKWebView, decidePolicyFor navigationAction: WKNavigationAction,
    decisionHandler: @escaping (WKNavigationActionPolicy) -> Void
  ) {
    decisionHandler(Self.isNavigationAllowed(navigationAction.request.url) ? .allow : .cancel)
  }

  static func isNavigationAllowed(_ url: URL?) -> Bool {
    guard let url = url else { return false }
    switch url.scheme?.lowercased() {
    case "https":
      return true
    case "http":
      return RuntimeEnv.shared.isDevMode
    case "about":
      return url.absoluteString == "about:blank"
    default:
      return false
    }
  }
}

#if canImport(UIKit)
  @MainActor
  fileprivate final class WebViewImageLongPressGate: NSObject, UIGestureRecognizerDelegate {
    func gestureRecognizer(
      _ gestureRecognizer: UIGestureRecognizer,
      shouldRecognizeSimultaneouslyWith otherGestureRecognizer: UIGestureRecognizer
    ) -> Bool {
      true
    }
  }
#endif

@MainActor
internal func dispatchHtmlImageLongPress(
  node: UpbNode,
  nodeId: String,
  context: SwiftUIComponentContext,
  src: String,
  alt: String
) {
  guard WebViewCoordinator.isAllowedImageLongPressSource(src) else { return }
  let liveVp = context.viewportState.getRawPointerOrZero()
  let vp = liveVp != 0 ? liveVp : context.vp
  let resolvedId = !nodeId.isEmpty ? nodeId : node.id(vp: vp)
  let liveNode: UpbNode
  if !resolvedId.isEmpty, let found = context.viewportState.findNodeById(resolvedId) {
    liveNode = found
  } else {
    liveNode = node
  }
  let event = InteractionEvent([
    ("src", .string(src)),
    ("alt", .string(alt)),
  ])
  if let protoAct = liveNode.firstProtoAction(forTriggers: ["onImageLongPress"], vp: vp) {
    handleProtoAction(
      protoAct,
      stateStore: context.stateStore,
      navigationListener: context.navigationListener,
      layoutCache: context.layoutCache,
      namespace: context.activeNamespace,
      trust: context.resolvedTrust,
      actionKey: "\(resolvedId):onImageLongPress",
      scheduler: context.scheduler,
      userInitiated: true,
      event: event
    )
    StateChangeDrain.drainAfterUserInteraction(on: context.stateStore)
  } else if let script = liveNode.actionScriptPayload(forTrigger: "onImageLongPress", vp: vp),
    !script.isEmpty
  {
    UserActivation.shared.notifyGesture(for: context.stateStore)
    runScriptPayload(
      script,
      actionKey: "\(resolvedId):onImageLongPress",
      stateStore: context.stateStore,
      navigationListener: context.navigationListener,
      layoutCache: context.layoutCache,
      namespace: context.activeNamespace,
      trust: context.resolvedTrust,
      scheduler: context.scheduler,
      rowScope: event.merged(into: Data())
    )
    StateChangeDrain.drainAfterUserInteraction(on: context.stateStore)
  }
}

@MainActor
private func makeAetherWKWebView(
  allowsScripts: Bool, coordinator: WebViewCoordinator, view: SwiftUIWebView
) -> WKWebView {
  let config = WKWebViewConfiguration()
  config.defaultWebpagePreferences.allowsContentJavaScript = allowsScripts
  // An app a developer host opened in a session of its own never sees the host's web cookies
  // or storage, and leaves none behind.
  if RuntimeEnv.shared.sessionURLSession != nil {
    config.websiteDataStore = .nonPersistent()
  }
  let webView = WKWebView(frame: .zero, configuration: config)
  MediaPrewarm.shared.webViewCreated()
  webView.navigationDelegate = coordinator
  coordinator.lastAllowsScripts = allowsScripts
  #if canImport(UIKit)
    let gate = WebViewImageLongPressGate()
    let longPress = UILongPressGestureRecognizer(
      target: coordinator, action: #selector(WebViewCoordinator.handleImageLongPress(_:)))
    longPress.delegate = gate
    longPress.cancelsTouchesInView = false
    longPress.delaysTouchesBegan = false
    longPress.isEnabled = view.onImageLongPress != nil
    webView.addGestureRecognizer(longPress)
    coordinator.imageLongPressGate = gate
    coordinator.imageLongPressRecognizer = longPress
  #elseif canImport(AppKit)
    let longPress = NSPressGestureRecognizer(
      target: coordinator, action: #selector(WebViewCoordinator.handleImageLongPress(_:)))
    longPress.isEnabled = view.onImageLongPress != nil
    webView.addGestureRecognizer(longPress)
    coordinator.imageLongPressRecognizer = longPress
  #endif
  updateAetherWKWebView(webView, coordinator: coordinator, view: view)
  return webView
}

@MainActor
private func updateAetherWKWebView(
  _ webView: WKWebView, coordinator: WebViewCoordinator, view: SwiftUIWebView
) {
  coordinator.onImageLongPress = view.onImageLongPress
  coordinator.imageLongPressRecognizer?.isEnabled = view.onImageLongPress != nil
  coordinator.paramsScript = embedParamsScript(view.params)
  coordinator.deliverParams(to: webView)
  if coordinator.lastAllowsScripts != view.allowsScripts {
    // The configuration is fixed at creation; keep the preferences in sync for the next load.
    webView.configuration.defaultWebpagePreferences.allowsContentJavaScript = view.allowsScripts
    coordinator.lastAllowsScripts = view.allowsScripts
    coordinator.lastLoadedUrl = ""
    coordinator.lastLoadedHtml = ""
  }
  if !view.url.isEmpty {
    guard view.url != coordinator.lastLoadedUrl else { return }
    guard let targetUrl = URL(string: view.url),
      WebViewCoordinator.isNavigationAllowed(targetUrl)
    else {
      RuntimeEnv.shared.logger.error(
        "WebView refused to load url with disallowed scheme: \(view.url, privacy: .private)")
      return
    }
    coordinator.lastLoadedUrl = view.url
    coordinator.lastLoadedHtml = ""
    coordinator.beginLoad()
    webView.load(URLRequest(url: targetUrl))
  } else if !view.html.isEmpty {
    guard view.html != coordinator.lastLoadedHtml else { return }
    coordinator.lastLoadedHtml = view.html
    coordinator.lastLoadedUrl = ""
    coordinator.beginLoad()
    webView.loadHTMLString(view.html, baseURL: RuntimeEnv.shared.baseURL)
  }
}

/// The script that hands an embedded document its `embed_params` (a JSON value), as the web
/// runtime's iframe plugin does: it posts `{type: "aether:params", params}` to the document's
/// window, where the guest's `message` listener receives it. Nil when `params` is empty or not
/// valid JSON (the web runtime then posts nothing either). The value is re-serialized from the
/// parsed JSON, so nothing but data reaches the page. Mirrors Android `embedParamsScript`.
func embedParamsScript(_ params: String) -> String? {
  let trimmed = params.trimmingCharacters(in: .whitespacesAndNewlines)
  guard !trimmed.isEmpty, let data = trimmed.data(using: .utf8),
    let value = try? JSONSerialization.jsonObject(with: data, options: [.fragmentsAllowed]),
    let json = try? JSONSerialization.data(withJSONObject: value, options: [.fragmentsAllowed]),
    let text = String(data: json, encoding: .utf8)
  else { return nil }
  // JSON allows U+2028 / U+2029 inside strings; older JavaScript engines end a line there.
  let safe = text.replacingOccurrences(of: "\u{2028}", with: "\\u2028")
    .replacingOccurrences(of: "\u{2029}", with: "\\u2029")
  return "window.postMessage({type:'aether:params',params:\(safe)},'*');"
}

public final class MediaRegistry: @unchecked Sendable {
  public static let shared = MediaRegistry()
  private var players: [String: AVPlayer] = [:]
  private var deferredPlayHandlers: [String: () -> Void] = [:]
  private var fullscreenHandlers: [String: (Bool?) -> Void] = [:]
  /// Picture-in-picture and remote playback (STATE_SEMANTICS.md §23), per node.
  private var sessionHandlers: [String: @MainActor (String) -> Void] = [:]
  private let lock = NSLock()

  private init() {}

  public func register(nodeId: String, player: AVPlayer) {
    guard !nodeId.isEmpty else { return }
    lock.lock()
    defer { lock.unlock() }
    players[nodeId] = player
    deferredPlayHandlers.removeValue(forKey: nodeId)
  }

  public func registerDeferredPlayHandler(nodeId: String, handler: @escaping () -> Void) {
    guard !nodeId.isEmpty else { return }
    lock.lock()
    defer { lock.unlock() }
    deferredPlayHandlers[nodeId] = handler
  }

  public func registerFullscreenHandler(nodeId: String, handler: @escaping (Bool?) -> Void) {
    guard !nodeId.isEmpty else { return }
    lock.lock()
    defer { lock.unlock() }
    fullscreenHandlers[nodeId] = handler
  }

  /// Receives `enterPip`, `exitPip` and `requestRemotePlayback` for `nodeId`.
  public func registerSessionHandler(
    nodeId: String, handler: @escaping @MainActor (String) -> Void
  ) {
    guard !nodeId.isEmpty else { return }
    lock.lock()
    defer { lock.unlock() }
    sessionHandlers[nodeId] = handler
  }

  public func unregister(nodeId: String) {
    lock.lock()
    defer { lock.unlock() }
    players.removeValue(forKey: nodeId)
    deferredPlayHandlers.removeValue(forKey: nodeId)
    fullscreenHandlers.removeValue(forKey: nodeId)
    sessionHandlers.removeValue(forKey: nodeId)
  }

  public func player(for nodeId: String) -> AVPlayer? {
    lock.lock()
    defer { lock.unlock() }
    return players[nodeId]
  }

  public func dispatch(
    targetId: String,
    command: String,
    seekTimeSeconds: Double = 0,
    muted: Bool = false,
    volume: Double = 1.0,
    playbackRate: Double = 1.0
  ) {
    guard !targetId.isEmpty else { return }
    lock.lock()
    let player = players[targetId]
    let deferredHandler = deferredPlayHandlers[targetId]
    let fsHandler = fullscreenHandlers[targetId]
    let sessionHandler = sessionHandlers[targetId]
    lock.unlock()

    switch command {
    case "enter_pip", "enterPip", "13", "MEDIA_COMMAND_ENTER_PIP":
      if let h = sessionHandler { onMainActor { h("enterPip") } }
      return
    case "exit_pip", "exitPip", "14", "MEDIA_COMMAND_EXIT_PIP":
      if let h = sessionHandler { onMainActor { h("exitPip") } }
      return
    case "request_remote_playback", "requestRemotePlayback", "15",
      "MEDIA_COMMAND_REQUEST_REMOTE_PLAYBACK":
      if let h = sessionHandler { onMainActor { h("requestRemotePlayback") } }
      return
    case "enter_fullscreen", "enterFullscreen", "10", "MEDIA_COMMAND_ENTER_FULLSCREEN":
      if let fsHandler = fsHandler {
        onMainActor { fsHandler(true) }
      }
      return
    case "exit_fullscreen", "exitFullscreen", "11", "MEDIA_COMMAND_EXIT_FULLSCREEN":
      if let fsHandler = fsHandler {
        onMainActor { fsHandler(false) }
      }
      return
    case "toggle_fullscreen", "toggleFullscreen", "12", "MEDIA_COMMAND_TOGGLE_FULLSCREEN":
      if let fsHandler = fsHandler {
        onMainActor { fsHandler(nil) }
      }
      return
    default:
      break
    }

    if player == nil, let deferredHandler = deferredHandler {
      switch command {
      case "play", "0", "MEDIA_COMMAND_PLAY",
        "toggle_play", "togglePlay", "7", "MEDIA_COMMAND_TOGGLE_PLAY":
        onMainActor { deferredHandler() }
      default:
        break
      }
      return
    }

    guard let player = player else { return }

    let executeCommand = {
      switch command {
      case "play", "0", "MEDIA_COMMAND_PLAY":
        if player.defaultRate != 1.0 && player.defaultRate > 0 {
          player.playImmediately(atRate: player.defaultRate)
        } else {
          player.play()
        }
      case "pause", "1", "MEDIA_COMMAND_PAUSE":
        player.pause()
      case "stop", "2", "MEDIA_COMMAND_STOP":
        player.pause()
        player.seek(to: .zero)
      case "seek", "3", "MEDIA_COMMAND_SEEK":
        player.seek(to: CMTime(seconds: max(0.0, seekTimeSeconds), preferredTimescale: 600))
      case "set_muted", "setMuted", "4", "MEDIA_COMMAND_SET_MUTED":
        player.isMuted = muted
      case "set_volume", "setVolume", "5", "MEDIA_COMMAND_SET_VOLUME":
        player.volume = Float(max(0.0, min(1.0, volume)))
      case "set_playback_rate", "setPlaybackRate", "6", "MEDIA_COMMAND_SET_PLAYBACK_RATE":
        let clamped = Float(max(0.25, min(4.0, playbackRate)))
        player.defaultRate = clamped
        if player.rate > 0 || player.timeControlStatus == .playing {
          player.rate = clamped
        }
      case "toggle_play", "togglePlay", "7", "MEDIA_COMMAND_TOGGLE_PLAY":
        if player.rate > 0 || player.timeControlStatus == .playing {
          player.pause()
        } else if player.defaultRate != 1.0 && player.defaultRate > 0 {
          player.playImmediately(atRate: player.defaultRate)
        } else {
          player.play()
        }
      case "toggle_mute", "toggleMute", "8", "MEDIA_COMMAND_TOGGLE_MUTE":
        player.isMuted.toggle()
      case "seek_relative", "seekRelative", "seekBy", "9", "MEDIA_COMMAND_SEEK_RELATIVE":
        let cur = player.currentTime().seconds
        let curValid = cur.isFinite ? cur : 0.0
        var next = max(0.0, curValid + seekTimeSeconds)
        if let dur = player.currentItem?.duration.seconds, dur.isFinite, dur > 0 {
          next = min(next, dur)
        }
        player.seek(to: CMTime(seconds: next, preferredTimescale: 600))
      default:
        break
      }
    }

    onMainActor { executeCommand() }
  }

  public func clear() {
    lock.lock()
    defer { lock.unlock() }
    players.removeAll()
    deferredPlayHandlers.removeAll()
    fullscreenHandlers.removeAll()
    sessionHandlers.removeAll()
  }
}

public struct SwiftUIAudioPlayer: View {
  public let nodeId: String
  public let urlString: String
  public let autoPlay: Bool
  public let loop: Bool
  public let isMuted: Bool
  let stateStore: StateStore?
  let onTrigger: ((String, [(String, InteractionEvent.Value)]) -> Void)?
  let sessionCaps: MediaSessionArbiter.Caps
  let sessionInfo: MediaSessionInfo
  let sharedTag: String
  let allowsRemote: Bool
  let hasNextTrack: Bool
  let hasPreviousTrack: Bool

  @State private var player: AVPlayer? = nil
  @State private var participant: AVPlayerSessionParticipant? = nil
  @State private var isPlaying: Bool = false
  @State private var currentSec: Double = 0
  @State private var durationSec: Double = 0
  @State private var timeObserverToken: Any? = nil
  @State private var endObserverToken: NSObjectProtocol? = nil
  @State private var statusObservation: NSKeyValueObservation? = nil
  @State private var timeControlObservation: NSKeyValueObservation? = nil

  public init(
    nodeId: String = "",
    urlString: String,
    autoPlay: Bool = false,
    loop: Bool = false,
    isMuted: Bool = false,
    stateStore: StateStore? = nil,
    onTrigger: ((String, [(String, InteractionEvent.Value)]) -> Void)? = nil,
    sessionCaps: MediaSessionArbiter.Caps = MediaSessionArbiter.Caps(),
    sessionInfo: MediaSessionInfo = MediaSessionInfo(),
    sharedTag: String = "",
    allowsRemote: Bool = false,
    hasNextTrack: Bool = false,
    hasPreviousTrack: Bool = false
  ) {
    self.nodeId = nodeId
    self.urlString = urlString
    self.autoPlay = autoPlay
    self.loop = loop
    self.isMuted = isMuted
    self.stateStore = stateStore
    self.onTrigger = onTrigger
    self.sessionCaps = sessionCaps
    self.sessionInfo = sessionInfo
    self.sharedTag = sharedTag
    self.allowsRemote = allowsRemote
    self.hasNextTrack = hasNextTrack
    self.hasPreviousTrack = hasPreviousTrack
  }

  private func emitTelemetryAndTrigger(_ p: AVPlayer, trigger: String? = nil) {
    let rawCur = p.currentTime().seconds
    let curSec = rawCur.isFinite && rawCur >= 0 ? rawCur : 0.0
    let rawDur = p.currentItem?.duration.seconds ?? 0.0
    let durSec = rawDur.isFinite && rawDur > 0 ? rawDur : 0.0
    let effectiveRate = Double(p.rate > 0 ? p.rate : p.defaultRate)
    let playing = p.rate > 0 || p.timeControlStatus == .playing
    if !nodeId.isEmpty, let store = stateStore {
      store.setState(key: "media.\(nodeId).currentTime", value: String(curSec))
      store.setState(key: "media.\(nodeId).time", value: String(curSec))
      store.setState(key: "media.\(nodeId).duration", value: String(durSec))
      store.setState(key: "media.\(nodeId).playbackRate", value: String(effectiveRate))
      store.setState(key: "media.\(nodeId).muted", value: p.isMuted ? "true" : "false")
      store.setState(key: "media.\(nodeId).playing", value: playing ? "true" : "false")
    }
    if let trigger = trigger, let onTrigger = onTrigger {
      onTrigger(
        trigger,
        [
          ("currentTime", .number(curSec)),
          ("duration", .number(durSec)),
          ("playbackRate", .number(effectiveRate)),
          ("muted", .bool(p.isMuted)),
          ("playing", .bool(playing)),
        ]
      )
    }
  }

  public var body: some View {
    // The player's chrome in the theme's colors, as on Android: a `surface-container` panel, the
    // play button in primary / onPrimary, the native position bar tinted primary, and the time in
    // `on-surface-variant`.
    let colors = aetherThemeColors()
    HStack(spacing: 8) {
      Button(action: {
        guard let p = player else { return }
        if isPlaying {
          p.pause()
          isPlaying = false
        } else {
          p.play()
          isPlaying = true
        }
      }) {
        Text(isPlaying ? "⏸" : "▶")
          .font(.system(size: 14, weight: .bold))
          .foregroundColor(colors.onPrimary)
          .padding(.horizontal, 12)
          .padding(.vertical, 6)
          .background(colors.primary)
          .cornerRadius(6)
      }

      let (progress, formattedTime) = aetherFormatAudioProgressAndTime(
        currentSec: currentSec, durationSec: durationSec)
      ProgressView(value: progress)
        .progressViewStyle(.linear)
        .tint(colors.primary)
        .frame(maxWidth: .infinity)

      Text(formattedTime)
        .font(.system(size: 11, design: .monospaced))
        .foregroundColor(colors.onSurfaceVariant)
    }
    .frame(minHeight: 48)
    .padding(8)
    .background(colors.surfaceContainer)
    .cornerRadius(8)
    .task {
      // Built off the main thread (`makePlayerOffMain`), so the transport renders at once and
      // AVFoundation's set-up stays out of the frame that mounts it. A view that goes away
      // first cancels this task, and the player is dropped unused.
      guard player == nil, let url = URL(string: urlString) else { return }
      let p = await makePlayerOffMain(url: url)
      guard !Task.isCancelled, player == nil else { return }
      p.isMuted = isMuted
      self.player = p
      MediaRegistry.shared.register(nodeId: nodeId, player: p)
      let sessionPlayer = AVPlayerSessionParticipant(
        nodeId: nodeId, stateStore: stateStore, hasNextTrack: hasNextTrack,
        hasPreviousTrack: hasPreviousTrack, onTrigger: onTrigger)
      sessionPlayer.attach(player: p, allowsRemote: allowsRemote)
      self.participant = sessionPlayer
      MediaSessions.shared.mount(
        nodeId: nodeId, caps: sessionCaps, info: sessionInfo, sharedTag: sharedTag,
        player: sessionPlayer)
      let allowsRemote = self.allowsRemote
      MediaRegistry.shared.registerSessionHandler(nodeId: nodeId) { op in
        if op == "requestRemotePlayback" {
          MediaSessions.shared.requestRemotePlayback(nodeId, allowed: allowsRemote)
        }
      }
      timeControlObservation = aetherObservePlayerTimeControlStatus(p) { observed, status in
        switch status {
        case .playing:
          isPlaying = true
          MediaSessions.shared.onPlay(nodeId, muted: observed.isMuted)
          emitTelemetryAndTrigger(observed, trigger: "onPlay")
          emitTelemetryAndTrigger(observed, trigger: "onPlaying")
        case .paused:
          isPlaying = false
          MediaSessions.shared.onPause(nodeId)
          emitTelemetryAndTrigger(observed, trigger: "onPause")
        default:
          break
        }
      }
      if let item = p.currentItem {
        statusObservation = aetherObservePlayerItemStatus(item) { status in
          switch status {
          case .readyToPlay:
            if let dur = p.currentItem?.duration.seconds, dur.isFinite, dur > 0 {
              durationSec = dur
            }
            emitTelemetryAndTrigger(p, trigger: "onLoadedMetadata")
          case .failed:
            isPlaying = false
            MediaSessions.shared.onPause(nodeId)
          default:
            break
          }
        }
      }
      let interval = CMTime(seconds: 0.25, preferredTimescale: CMTimeScale(NSEC_PER_SEC))
      timeObserverToken = p.addPeriodicTimeObserver(forInterval: interval, queue: .main) { time in
        MainActor.assumeIsolated {
          let sec = time.seconds
          if sec.isFinite && sec >= 0 {
            currentSec = sec
          }
          if let currentItem = p.currentItem {
            let dur = currentItem.duration.seconds
            if dur.isFinite && dur > 0 {
              durationSec = dur
            }
          }
          MediaSessions.shared.onProgress(nodeId)
          if p.rate > 0 || p.timeControlStatus == .playing {
            emitTelemetryAndTrigger(p, trigger: "onTimeUpdate")
          }
        }
      }
      // iB21: `media_loop` was read into a local and dropped on the floor, so `<audio loop>`
      // played once. AVPlayer has no `isLooping`, so Android's `MediaPlayer.isLooping`
      // (ComponentRegistry.kt:3278) is an end-of-item observer that rewinds and replays.
      // The non-looping arm mirrors Android's `setOnCompletionListener` (ComponentRegistry.kt:3287)
      // so the transport falls back to its paused state instead of showing a stuck ▶/⏸.
      endObserverToken = NotificationCenter.default.addObserver(
        forName: .AVPlayerItemDidPlayToEndTime,
        object: p.currentItem,
        queue: .main
      ) { _ in
        MainActor.assumeIsolated {
          emitTelemetryAndTrigger(p, trigger: "onEnded")
          if loop {
            p.seek(to: .zero)
            p.play()
            isPlaying = true
          } else {
            isPlaying = false
            MediaSessions.shared.onPause(nodeId)
          }
        }
      }
      if autoPlay {
        p.play()
        isPlaying = true
      }
    }
    .onChange(of: isMuted) { _, newMuted in
      player?.isMuted = newMuted
      MediaSessions.shared.onMuted(nodeId, muted: newMuted)
    }
    .onChange(of: sessionCaps) { _, caps in
      if let sessionPlayer = participant {
        MediaSessions.shared.mount(
          nodeId: nodeId, caps: caps, info: sessionInfo, sharedTag: sharedTag,
          player: sessionPlayer)
      }
    }
    .onChange(of: sessionInfo) { _, info in
      if let sessionPlayer = participant {
        MediaSessions.shared.mount(
          nodeId: nodeId, caps: sessionCaps, info: info, sharedTag: sharedTag,
          player: sessionPlayer)
      }
    }
    .onDisappear {
      MediaRegistry.shared.unregister(nodeId: nodeId)
      MediaSessions.shared.unmount(nodeId)
      participant = nil
      statusObservation?.invalidate()
      statusObservation = nil
      timeControlObservation?.invalidate()
      timeControlObservation = nil
      if let token = timeObserverToken, let p = player {
        p.removeTimeObserver(token)
        timeObserverToken = nil
      }
      if let endToken = endObserverToken {
        NotificationCenter.default.removeObserver(endToken)
        endObserverToken = nil
      }
      player?.pause()
      player = nil
    }
  }
}

/// Formats audio transport progress (`0...1`) and `MM:SS / MM:SS` label without trapping when
/// `CMTimeGetSeconds` returns `NaN` (`kCMTimeInvalid`) or `±Infinity` (`kCMTimeIndefinite`).
internal func aetherFormatAudioProgressAndTime(
  currentSec: Double, durationSec: Double
) -> (progress: Double, formatted: String) {
  let safeCur = currentSec.isFinite && currentSec >= 0 ? currentSec : 0.0
  let safeDur = durationSec.isFinite && durationSec > 0 ? durationSec : 0.0
  let rawProgress: Double = safeDur > 0 ? (safeCur / safeDur) : 0.0
  let progress = rawProgress.isFinite ? min(max(rawProgress, 0.0), 1.0) : 0.0
  let curTotal = Int(min(safeCur, Double(Int.max / 2)))
  let durTotal = Int(min(safeDur, Double(Int.max / 2)))
  let curMin = curTotal / 60
  let curRemSec = curTotal % 60
  let durMin = durTotal / 60
  let durRemSec = durTotal % 60
  let formatted = String(format: "%02d:%02d / %02d:%02d", curMin, curRemSec, durMin, durRemSec)
  return (progress, formatted)
}

/// Registers KVO on `AVPlayer.timeControlStatus` from a `nonisolated` context so Swift 6 does not
/// inject a `@MainActor` precondition into the KVO callback when `FigFilePlayer` mutates player
/// state on its background CoreMedia queue.
func aetherObservePlayerTimeControlStatus(
  _ player: AVPlayer,
  onMain: @escaping @MainActor (AVPlayer, AVPlayer.TimeControlStatus) -> Void
) -> NSKeyValueObservation {
  let playerBox = UncheckedSendableBox(value: player)
  let callbackBox = UncheckedSendableBox(value: onMain)
  return player.observe(\.timeControlStatus, options: [.old, .new]) { _, change in
    guard change.oldValue != change.newValue else { return }
    let status = change.newValue ?? playerBox.value.timeControlStatus
    DispatchQueue.main.async {
      MainActor.assumeIsolated {
        callbackBox.value(playerBox.value, status)
      }
    }
  }
}

/// Registers KVO on `AVPlayerItem.status` from a `nonisolated` context so background CoreMedia
/// status transitions (`FigFilePlayer`) never trip a `@MainActor` closure check before hopping to
/// the main queue.
func aetherObservePlayerItemStatus(
  _ item: AVPlayerItem,
  onMain: @escaping @MainActor (AVPlayerItem.Status) -> Void
) -> NSKeyValueObservation {
  let itemBox = UncheckedSendableBox(value: item)
  let callbackBox = UncheckedSendableBox(value: onMain)
  return item.observe(\.status, options: [.new]) { _, change in
    let status = change.newValue ?? itemBox.value.status
    DispatchQueue.main.async {
      MainActor.assumeIsolated {
        callbackBox.value(status)
      }
    }
  }
}

/// Carries a value that is not `Sendable` across one hand-off whose two ends never use it at
/// the same time.
struct UncheckedSendableBox<T>: @unchecked Sendable {
  let value: T
}

/// Creates an `AVPlayer` for `url` on a background thread.
///
/// AVFoundation is safe to set up off the main thread, and the first player of a process pays
/// for loading the framework. The player is handed back to the caller, which is its only user.
func makePlayerOffMain(url: URL) async -> AVPlayer {
  return await Task.detached(priority: .userInitiated) {
    UncheckedSendableBox(value: AVPlayer(url: url))
  }.value.value
}

/// Resumes on the next display refresh, i.e. after the current frame has been committed.
///
/// `DispatchQueue.main.async` and `Task.yield()` can both run before Core Animation commits the
/// frame in progress, so work deferred with them may still land in that frame. Main thread
/// only: the display link is scheduled on, and fires on, the main run loop.
final class NextFrame: NSObject, @unchecked Sendable {
  #if canImport(UIKit)
    private var link: CADisplayLink?
    private var continuation: CheckedContinuation<Void, Never>?
  #endif

  @MainActor
  static func wait() async {
    #if canImport(UIKit)
      let waiter = NextFrame()
      await withCheckedContinuation { continuation in
        waiter.continuation = continuation
        // The display link retains `waiter` until `tick` invalidates it.
        let link = CADisplayLink(target: waiter, selector: #selector(tick))
        waiter.link = link
        link.add(to: .main, forMode: .common)
      }
    #else
      await withCheckedContinuation { continuation in
        DispatchQueue.main.async {
          continuation.resume()
        }
      }
    #endif
  }

  #if canImport(UIKit)
    @objc private func tick() {
      link?.invalidate()
      link = nil
      continuation?.resume()
      continuation = nil
    }
  #endif
}

/// Shows `placeholder` for the first frame and `content` from the next one on.
///
/// For platform views (web views, video surfaces) whose creation is expensive main-thread
/// work: the frame that mounts a screen stays free of it, and the view appears one refresh
/// later. The placeholder should take the same space as the content.
struct DeferredMount<Content: View, Placeholder: View>: View {
  @ViewBuilder let content: () -> Content
  @ViewBuilder let placeholder: () -> Placeholder
  @State private var isReady = false

  var body: some View {
    if isReady {
      content()
    } else {
      placeholder()
        .task {
          await NextFrame.wait()
          guard !Task.isCancelled else { return }
          isReady = true
        }
    }
  }
}

/// `AVPlayerViewController` / `AVPlayerView` in SwiftUI clothing.
///
/// SwiftUI's `VideoPlayer` always draws the transport controls and always letterboxes, so
/// neither `media_controls_visible` (html.rs:5471-5475) nor `media_object_fit`
/// (html.rs:5486-5487) could be expressed through it. `AVPlayerViewController` / `AVPlayerView`
/// carries both as first-class properties.
#if canImport(UIKit)
  struct VideoSurface: UIViewControllerRepresentable {
    let player: AVPlayer?
    let showsControls: Bool
    let videoGravity: AVLayerVideoGravity
    var playsInline: Bool = true
    /// `media_pip`, clamped (STATE_SEMANTICS.md §23).
    var pipMode: MediaSessionArbiter.PipMode = .never
    /// The node's media-session participant, which starts and reports picture-in-picture.
    var participant: AVPlayerSessionParticipant? = nil

    func makeCoordinator() -> Coordinator { Coordinator() }

    func makeUIViewController(context: Context) -> AVPlayerViewController {
      let controller = AVPlayerViewController()
      controller.player = player
      controller.showsPlaybackControls = showsControls
      controller.videoGravity = videoGravity
      controller.entersFullScreenWhenPlaybackBegins = !playsInline
      controller.delegate = context.coordinator
      applyPip(controller, context.coordinator)
      return controller
    }

    func updateUIViewController(_ controller: AVPlayerViewController, context: Context) {
      if controller.player !== player {
        controller.player = player
      }
      controller.showsPlaybackControls = showsControls
      controller.videoGravity = videoGravity
      controller.entersFullScreenWhenPlaybackBegins = !playsInline
      applyPip(controller, context.coordinator)
    }

    /// The built-in picture-in-picture button and auto-start follow the clamped `media_pip`; a
    /// player layer behind the controller's own lets `MEDIA_COMMAND_ENTER_PIP` start it, which
    /// `AVPlayerViewController` has no API for.
    private func applyPip(_ controller: AVPlayerViewController, _ coordinator: Coordinator) {
      controller.allowsPictureInPicturePlayback = pipMode != .never
      controller.canStartPictureInPictureAutomaticallyFromInline = pipMode == .auto
      coordinator.nodeId = participant?.nodeId
      guard pipMode != .never, let player = player, let participant = participant else { return }
      if coordinator.layerView == nil {
        let view = PlayerLayerView(frame: controller.view.bounds)
        view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.isUserInteractionEnabled = false
        controller.view.insertSubview(view, at: 0)
        coordinator.layerView = view
      }
      if coordinator.layerView?.playerLayer.player !== player {
        coordinator.layerView?.playerLayer.player = player
      }
      if let layer = coordinator.layerView?.playerLayer {
        participant.attachPip(layer: layer, auto: false)
      }
    }

    final class Coordinator: NSObject, AVPlayerViewControllerDelegate {
      var nodeId: String?
      var layerView: PlayerLayerView?

      func playerViewControllerDidStartPictureInPicture(_ controller: AVPlayerViewController) {
        report(true)
      }

      func playerViewControllerDidStopPictureInPicture(_ controller: AVPlayerViewController) {
        report(false)
      }

      private func report(_ active: Bool) {
        guard let id = nodeId else { return }
        DispatchQueue.main.async {
          MainActor.assumeIsolated { MediaSessions.shared.onPipChanged(id, active: active) }
        }
      }
    }
  }

  /// A view whose layer is an `AVPlayerLayer`, for `AVPictureInPictureController`.
  final class PlayerLayerView: UIView {
    override class var layerClass: AnyClass { AVPlayerLayer.self }
    var playerLayer: AVPlayerLayer { layer as! AVPlayerLayer }
  }
#elseif canImport(AppKit)
  struct VideoSurface: NSViewRepresentable {
    let player: AVPlayer?
    let showsControls: Bool
    let videoGravity: AVLayerVideoGravity
    var playsInline: Bool = true
    var pipMode: MediaSessionArbiter.PipMode = .never
    var participant: AVPlayerSessionParticipant? = nil

    func makeNSView(context: Context) -> AVPlayerView {
      let view = AVPlayerView(frame: .zero)
      view.player = player
      view.controlsStyle = showsControls ? .inline : .none
      view.videoGravity = videoGravity
      view.allowsPictureInPicturePlayback = pipMode != .never
      return view
    }

    func updateNSView(_ nsView: AVPlayerView, context: Context) {
      if nsView.player !== player {
        nsView.player = player
      }
      nsView.controlsStyle = showsControls ? .inline : .none
      nsView.videoGravity = videoGravity
      nsView.allowsPictureInPicturePlayback = pipMode != .never
    }
  }
#endif

public struct SwiftUIVideoPlayer: View {
  public let nodeId: String
  public let urlString: String
  public let poster: String
  public let controls: Bool
  public let autoPlay: Bool
  public let loop: Bool
  public let isMuted: Bool
  public let playbackRate: Float
  public let aspectRatio: CGFloat?
  /// `media_object_fit`. `cover` fills and crops, `fill` stretches, everything else letterboxes.
  public let objectFit: String?
  /// `media_plays_inline`. When false, `AVPlayerViewController` enters full screen on playback.
  public let playsInline: Bool
  /// `media_preload: none` with no autoplay: fetch nothing until the surface is tapped.
  public let deferPrepare: Bool
  /// Whether the poster (or plain black) stands in until playback is requested; see
  /// `showsPosterUntilPlay`.
  let waitsForPlay: Bool
  let stateStore: StateStore?
  let onTrigger: ((String, [(String, InteractionEvent.Value)]) -> Void)?
  /// The media session (STATE_SEMANTICS.md §23): clamped capabilities, metadata, shared tag.
  let sessionCaps: MediaSessionArbiter.Caps
  let sessionInfo: MediaSessionInfo
  let sharedTag: String
  let allowsRemote: Bool
  let hasNextTrack: Bool
  let hasPreviousTrack: Bool

  @State private var player: AVPlayer? = nil
  @State private var participant: AVPlayerSessionParticipant? = nil
  @State private var timeObserverToken: Any? = nil
  @State private var endObserverToken: NSObjectProtocol? = nil
  @State private var statusObservation: NSKeyValueObservation? = nil
  @State private var timeControlObservation: NSKeyValueObservation? = nil
  @State private var playRequested: Bool
  @State private var isFullscreen: Bool = false

  public init(
    nodeId: String = "",
    urlString: String,
    poster: String = "",
    controls: Bool = true,
    autoPlay: Bool = false,
    loop: Bool = false,
    isMuted: Bool = false,
    playbackRate: Float = 1.0,
    aspectRatio: CGFloat? = nil,
    objectFit: String? = nil,
    playsInline: Bool = true,
    deferPrepare: Bool = false,
    stateStore: StateStore? = nil,
    onTrigger: ((String, [(String, InteractionEvent.Value)]) -> Void)? = nil,
    sessionCaps: MediaSessionArbiter.Caps = MediaSessionArbiter.Caps(),
    sessionInfo: MediaSessionInfo = MediaSessionInfo(),
    sharedTag: String = "",
    allowsRemote: Bool = false,
    hasNextTrack: Bool = false,
    hasPreviousTrack: Bool = false
  ) {
    self.sessionCaps = sessionCaps
    self.sessionInfo = sessionInfo
    self.sharedTag = sharedTag
    self.allowsRemote = allowsRemote
    self.hasNextTrack = hasNextTrack
    self.hasPreviousTrack = hasPreviousTrack
    self.nodeId = nodeId
    self.urlString = urlString
    self.poster = poster
    self.controls = controls
    self.autoPlay = autoPlay
    self.loop = loop
    self.isMuted = isMuted
    self.playbackRate = max(0.25, min(4.0, playbackRate))
    self.aspectRatio = aspectRatio
    self.objectFit = objectFit
    self.playsInline = playsInline
    self.deferPrepare = deferPrepare
    self.stateStore = stateStore
    self.onTrigger = onTrigger
    let waitsForPlay = Self.showsPosterUntilPlay(
      poster: poster, autoPlay: autoPlay, preloadNone: deferPrepare)
    self.waitsForPlay = waitsForPlay
    _playRequested = State(initialValue: !waitsForPlay)
  }

  /// Whether a video shows its poster facade, and creates no player, until playback is
  /// requested (a tap, or a `play` command through `MediaRegistry`).
  ///
  /// Autoplay always mounts the player. Otherwise a poster is shown until play, like the web's
  /// `<video poster>`, and `preload=none` defers the player even without one (plain black). A
  /// video with neither mounts its player straight away. Android uses the same rule
  /// (`videoShowsPosterUntilPlay`).
  static func showsPosterUntilPlay(poster: String, autoPlay: Bool, preloadNone: Bool) -> Bool {
    return !autoPlay && (preloadNone || !poster.isEmpty)
  }

  /// CSS `object-fit` -> `AVLayerVideoGravity`. Android can only approximate `cover` by
  /// clipping a letterboxed `VideoView` (ComponentRegistry.kt:3177-3180); AVFoundation
  /// expresses both arms exactly, so iOS renders them properly rather than mirroring the
  /// approximation.
  static func videoGravity(for objectFit: String?) -> AVLayerVideoGravity {
    switch objectFit?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
    case "cover": return .resizeAspectFill
    case "fill": return .resize
    default: return .resizeAspect
    }
  }

  private func emitTelemetryAndTrigger(
    _ p: AVPlayer,
    trigger: String? = nil,
    extra: [(String, InteractionEvent.Value)] = []
  ) {
    let rawCur = p.currentTime().seconds
    let curSec = rawCur.isFinite && rawCur >= 0 ? rawCur : 0.0
    let rawDur = p.currentItem?.duration.seconds ?? 0.0
    let durSec = rawDur.isFinite && rawDur > 0 ? rawDur : 0.0
    var bufSec = 0.0
    if let rangeVal = p.currentItem?.loadedTimeRanges.last?.timeRangeValue {
      let end = CMTimeGetSeconds(CMTimeAdd(rangeVal.start, rangeVal.duration))
      if end.isFinite && end > 0 { bufSec = end }
    }
    let effectiveRate = Double(p.rate > 0 ? p.rate : p.defaultRate)
    let playing = p.rate > 0 || p.timeControlStatus == .playing
    if !nodeId.isEmpty, let store = stateStore {
      store.setState(key: "media.\(nodeId).currentTime", value: String(curSec))
      store.setState(key: "media.\(nodeId).time", value: String(curSec))
      store.setState(key: "media.\(nodeId).duration", value: String(durSec))
      store.setState(key: "media.\(nodeId).buffered", value: String(bufSec))
      store.setState(key: "media.\(nodeId).playbackRate", value: String(effectiveRate))
      store.setState(key: "media.\(nodeId).muted", value: p.isMuted ? "true" : "false")
      store.setState(key: "media.\(nodeId).playing", value: playing ? "true" : "false")
      store.setState(key: "media.\(nodeId).fullscreen", value: isFullscreen ? "true" : "false")
    }
    if let trigger = trigger, let onTrigger = onTrigger {
      var fields: [(String, InteractionEvent.Value)] = [
        ("currentTime", .number(curSec)),
        ("duration", .number(durSec)),
        ("buffered", .number(bufSec)),
        ("playbackRate", .number(effectiveRate)),
        ("muted", .bool(p.isMuted)),
        ("playing", .bool(playing)),
        ("fullscreen", .bool(isFullscreen)),
      ]
      fields.append(contentsOf: extra)
      onTrigger(trigger, fields)
    }
  }

  /// (Re)attaches the observers bound to `p.currentItem`: `onLoadedMetadata` on
  /// `.readyToPlay`, and `onEnded` (plus looping) at its end. Called again whenever the
  /// item is replaced, since both watch one item.
  private func attachItemObservers(_ p: AVPlayer) {
    statusObservation?.invalidate()
    statusObservation = nil
    if let item = p.currentItem {
      statusObservation = aetherObservePlayerItemStatus(item) { status in
        if status == .readyToPlay {
          emitTelemetryAndTrigger(p, trigger: "onLoadedMetadata")
        }
      }
    }
    if let endToken = endObserverToken {
      NotificationCenter.default.removeObserver(endToken)
    }
    // iB21: `media_loop` was read into a local and never applied, so `<video loop>`
    // stopped at the last frame. AVPlayer has no looping flag, so this is the
    // equivalent of Android's `mp.isLooping = true` (ComponentRegistry.kt:3199).
    endObserverToken = NotificationCenter.default.addObserver(
      forName: .AVPlayerItemDidPlayToEndTime,
      object: p.currentItem,
      queue: .main
    ) { _ in
      MainActor.assumeIsolated {
        emitTelemetryAndTrigger(p, trigger: "onEnded")
        if loop {
          p.seek(to: .zero)
          if p.defaultRate != 1.0 && p.defaultRate > 0 {
            p.playImmediately(atRate: p.defaultRate)
          } else {
            p.play()
          }
        }
      }
    }
  }

  public var body: some View {
    ZStack {
      Color.black

      if !urlString.isEmpty, let url = URL(string: urlString) {
        if playRequested {
          // The `AVPlayerViewController` is mounted a frame later and the player is built off
          // the main thread meanwhile, so neither lands in the frame that first shows the node.
          DeferredMount {
            VideoSurface(
              player: player,
              showsControls: controls,
              videoGravity: Self.videoGravity(for: objectFit),
              playsInline: playsInline,
              pipMode: sessionCaps.pip,
              participant: participant
            )
          } placeholder: {
            Color.clear
          }
          .aspectRatio(aspectRatio ?? 16 / 9, contentMode: .fit)
          .task {
            guard player == nil else { return }
            let p = await makePlayerOffMain(url: url)
            guard !Task.isCancelled, player == nil else { return }
            p.isMuted = isMuted
            p.defaultRate = playbackRate
            self.player = p
            MediaRegistry.shared.register(nodeId: nodeId, player: p)
            let sessionPlayer = AVPlayerSessionParticipant(
              nodeId: nodeId, stateStore: stateStore, hasNextTrack: hasNextTrack,
              hasPreviousTrack: hasPreviousTrack, onTrigger: onTrigger)
            sessionPlayer.attach(player: p, allowsRemote: allowsRemote)
            self.participant = sessionPlayer
            MediaSessions.shared.mount(
              nodeId: nodeId, caps: sessionCaps, info: sessionInfo, sharedTag: sharedTag,
              player: sessionPlayer)
            let allowsRemote = self.allowsRemote
            MediaRegistry.shared.registerSessionHandler(nodeId: nodeId) { op in
              switch op {
              case "enterPip": MediaSessions.shared.requestEnterPip(nodeId)
              case "exitPip": MediaSessions.shared.requestExitPip(nodeId)
              default:
                MediaSessions.shared.requestRemotePlayback(nodeId, allowed: allowsRemote)
              }
            }
            MediaRegistry.shared.registerFullscreenHandler(nodeId: nodeId) { mode in
              if let mode = mode {
                isFullscreen = mode
              } else {
                isFullscreen.toggle()
              }
              emitTelemetryAndTrigger(
                p, trigger: "onFullscreenChange", extra: [("fullscreen", .bool(isFullscreen))])
            }
            let interval = CMTime(seconds: 0.25, preferredTimescale: CMTimeScale(NSEC_PER_SEC))
            timeObserverToken = p.addPeriodicTimeObserver(forInterval: interval, queue: .main) {
              _ in
              MainActor.assumeIsolated {
                if p.rate > 0 || p.timeControlStatus == .playing {
                  MediaSessions.shared.onProgress(nodeId)
                  emitTelemetryAndTrigger(p, trigger: "onTimeUpdate")
                }
              }
            }
            timeControlObservation = aetherObservePlayerTimeControlStatus(p) { observed, status in
              switch status {
              case .playing:
                MediaSessions.shared.onPlay(nodeId, muted: observed.isMuted)
                emitTelemetryAndTrigger(observed, trigger: "onPlay")
                emitTelemetryAndTrigger(observed, trigger: "onPlaying")
              case .paused:
                MediaSessions.shared.onPause(nodeId)
                emitTelemetryAndTrigger(observed, trigger: "onPause")
              case .waitingToPlayAtSpecifiedRate:
                emitTelemetryAndTrigger(observed, trigger: "onWaiting")
              @unknown default:
                break
              }
            }
            attachItemObservers(p)
            // A surface that waited behind its poster was mounted because playback was
            // requested, so it starts playing; otherwise only `autoplay` starts playback. Same
            // rule as Android.
            if autoPlay || waitsForPlay {
              if playbackRate != 1.0 {
                p.playImmediately(atRate: playbackRate)
              } else {
                p.play()
              }
            }
          }
          .onChange(of: isMuted) { _, newMuted in
            player?.isMuted = newMuted
            MediaSessions.shared.onMuted(nodeId, muted: newMuted)
          }
          .onChange(of: sessionCaps) { _, caps in
            if let sessionPlayer = participant {
              MediaSessions.shared.mount(
                nodeId: nodeId, caps: caps, info: sessionInfo, sharedTag: sharedTag,
                player: sessionPlayer)
            }
          }
          .onChange(of: sessionInfo) { _, info in
            if let sessionPlayer = participant {
              MediaSessions.shared.mount(
                nodeId: nodeId, caps: sessionCaps, info: info, sharedTag: sharedTag,
                player: sessionPlayer)
            }
          }
          .onChange(of: playbackRate) { _, newRate in
            let clamped = max(0.25, min(4.0, newRate))
            player?.defaultRate = clamped
            if let p = player, p.rate > 0 || p.timeControlStatus == .playing {
              p.rate = clamped
            }
          }
          .onChange(of: urlString) { _, newUrlStr in
            guard let p = player, let newUrl = URL(string: newUrlStr) else { return }
            let wasPlaying = p.rate > 0 || p.timeControlStatus == .playing
            p.replaceCurrentItem(with: AVPlayerItem(url: newUrl))
            // The status and end-of-item observers watch one item; follow the new one.
            attachItemObservers(p)
            if wasPlaying || autoPlay {
              if p.defaultRate != 1.0 && p.defaultRate > 0 {
                p.playImmediately(atRate: p.defaultRate)
              } else {
                p.play()
              }
            }
          }
          .onDisappear {
            MediaRegistry.shared.unregister(nodeId: nodeId)
            MediaSessions.shared.unmount(nodeId)
            participant = nil
            if let token = timeObserverToken, let p = player {
              p.removeTimeObserver(token)
              timeObserverToken = nil
            }
            statusObservation?.invalidate()
            statusObservation = nil
            timeControlObservation?.invalidate()
            timeControlObservation = nil
            if let endToken = endObserverToken {
              NotificationCenter.default.removeObserver(endToken)
              endObserverToken = nil
            }
            player?.pause()
            player = nil
          }
        } else {
          // The poster (or plain black, for `preload=none`) stands in, and nothing is fetched
          // until the surface is tapped.
          Group {
            if !poster.isEmpty {
              CachedImage(
                urlString: poster,
                contentMode: .fit,
                altText: nil,
                aspectRatio: aspectRatio,
                zoomable: false,
                fullResUrl: nil,
                gallery: nil
              )
            } else {
              Color.black
            }
          }
          .overlay {
            if controls {
              Image(systemName: "play.circle.fill")
                .font(.system(size: 56))
                .foregroundStyle(Color.white.opacity(0.9))
                .shadow(radius: 4)
                .accessibilityLabel(Text("Play"))
            }
          }
          .contentShape(Rectangle())
          .onTapGesture { playRequested = true }
        }
      } else if !poster.isEmpty {
        CachedImage(
          urlString: poster,
          contentMode: .fit,
          altText: nil,
          aspectRatio: aspectRatio,
          zoomable: false,
          fullResUrl: nil,
          gallery: nil
        )
      }
    }
    .modifier(
      VideoFullscreenModifier(
        isFullscreen: $isFullscreen,
        player: player,
        controls: controls,
        videoGravity: Self.videoGravity(for: objectFit),
        onDismiss: {
          if let p = player {
            emitTelemetryAndTrigger(
              p, trigger: "onFullscreenChange", extra: [("fullscreen", .bool(false))])
          }
        }
      )
    )
    .onAppear {
      if waitsForPlay && !playRequested {
        MediaRegistry.shared.registerDeferredPlayHandler(nodeId: nodeId) {
          playRequested = true
        }
      }
    }
    .onDisappear {
      if waitsForPlay && !playRequested {
        MediaRegistry.shared.unregister(nodeId: nodeId)
      }
    }
  }
}

private struct VideoFullscreenModifier: ViewModifier {
  @Binding var isFullscreen: Bool
  let player: AVPlayer?
  let controls: Bool
  let videoGravity: AVLayerVideoGravity
  let onDismiss: () -> Void

  func body(content: Content) -> some View {
    #if os(iOS)
      content.fullScreenCover(isPresented: $isFullscreen, onDismiss: onDismiss) {
        ZStack(alignment: .topTrailing) {
          Color.black.ignoresSafeArea()
          VideoSurface(
            player: player,
            showsControls: controls,
            videoGravity: videoGravity
          )
          .ignoresSafeArea()
        }
      }
    #else
      content.sheet(isPresented: $isFullscreen, onDismiss: onDismiss) {
        ZStack(alignment: .topTrailing) {
          Color.black
          VideoSurface(
            player: player,
            showsControls: controls,
            videoGravity: videoGravity
          )
        }
        .frame(minWidth: 800, minHeight: 450)
      }
    #endif
  }
}

/// A live camera viewfinder for `NodeType.CAMERA_VIEW`.
///
/// `facingCode` is the typed `CameraFacing` wire number: 0 unspecified,
/// 1 back, 2 front. When no matching capture device exists (simulators, or a
/// device with the requested lens missing) the layer simply stays black, which
/// is what web shows before the user grants camera permission.
#if canImport(UIKit)
  public struct CameraViewfinder: UIViewRepresentable {
    public let facingCode: Int32
    /// Called on the main thread with `(payload, type)` for each code the preview recognizes;
    /// the same payload is reported again only after `BarcodeRelay.repeatInterval`.
    public let onBarcode: ((String, String) -> Void)?

    public init(facingCode: Int32, onBarcode: ((String, String) -> Void)? = nil) {
      self.facingCode = facingCode
      self.onBarcode = onBarcode
    }

    /// The `AVCaptureMetadataOutput` delegate: turns recognized codes into `onBarcode` calls.
    public final class BarcodeRelay: NSObject, AVCaptureMetadataOutputObjectsDelegate,
      @unchecked Sendable
    {
      static let repeatInterval: TimeInterval = 1.5
      var onBarcode: ((String, String) -> Void)?
      private var last: (payload: String, at: Date)?

      public func metadataOutput(
        _ output: AVCaptureMetadataOutput, didOutput metadataObjects: [AVMetadataObject],
        from connection: AVCaptureConnection
      ) {
        guard let onBarcode else { return }
        for case let code as AVMetadataMachineReadableCodeObject in metadataObjects {
          guard let payload = code.stringValue, !payload.isEmpty else { continue }
          let now = Date()
          if let last, last.payload == payload, now.timeIntervalSince(last.at) < Self.repeatInterval {
            return
          }
          last = (payload, now)
          onBarcode(payload, Self.typeName(code.type))
          return
        }
      }

      /// The web runtime's (`BarcodeDetector`) names for the formats the preview recognizes.
      static func typeName(_ type: AVMetadataObject.ObjectType) -> String {
        switch type {
        case .qr: return "qr_code"
        case .ean13: return "ean_13"
        case .ean8: return "ean_8"
        case .code128: return "code_128"
        case .code39: return "code_39"
        case .upce: return "upc_e"
        case .pdf417: return "pdf417"
        case .aztec: return "aztec"
        case .dataMatrix: return "data_matrix"
        default: return type.rawValue
        }
      }
    }

    public func makeCoordinator() -> BarcodeRelay {
      BarcodeRelay()
    }

    /// A `UIView` whose backing layer *is* the preview layer, so the preview
    /// tracks the view's bounds without any manual frame bookkeeping.
    public final class PreviewView: UIView {
      public override class var layerClass: AnyClass { AVCaptureVideoPreviewLayer.self }
      var previewLayer: AVCaptureVideoPreviewLayer {
        // Safe by construction: `layerClass` above pins the backing layer type.
        guard let layer = layer as? AVCaptureVideoPreviewLayer else {
          preconditionFailure("PreviewView.layerClass must be AVCaptureVideoPreviewLayer")
        }
        return layer
      }
      var session: AVCaptureSession?
      var photoOutput: AVCapturePhotoOutput?
      var metadataOutput: AVCaptureMetadataOutput?
      var facingCode: Int32 = 0
    }

    public func makeUIView(context: Context) -> PreviewView {
      let view = PreviewView()
      view.backgroundColor = .black
      view.previewLayer.videoGravity = .resizeAspectFill
      context.coordinator.onBarcode = onBarcode
      configure(view, relay: context.coordinator)
      return view
    }

    public func updateUIView(_ uiView: PreviewView, context: Context) {
      context.coordinator.onBarcode = onBarcode
      guard uiView.facingCode != facingCode else { return }
      configure(uiView, relay: context.coordinator)
    }

    public static func dismantleUIView(_ uiView: PreviewView, coordinator: BarcodeRelay) {
      coordinator.onBarcode = nil
      uiView.session?.stopRunning()
      uiView.session = nil
      uiView.photoOutput = nil
      uiView.metadataOutput = nil
    }

    private func configure(_ view: PreviewView, relay: BarcodeRelay) {
      view.session?.stopRunning()
      view.session = nil
      view.photoOutput = nil
      view.metadataOutput = nil
      view.facingCode = facingCode

      // CameraFacing: 2 == FRONT, everything else uses the default (back) lens.
      let position: AVCaptureDevice.Position =
        CameraFacing(rawValue: Int32(facingCode)) == .front ? .front : .back
      guard
        let device = AVCaptureDevice.default(
          .builtInWideAngleCamera, for: .video, position: position),
        let input = try? AVCaptureDeviceInput(device: device)
      else {
        return
      }

      let session = AVCaptureSession()
      session.sessionPreset = .high
      guard session.canAddInput(input) else { return }
      session.addInput(input)

      let photoOutput = AVCapturePhotoOutput()
      if session.canAddOutput(photoOutput) {
        session.addOutput(photoOutput)
        view.photoOutput = photoOutput
      }

      let metadataOutput = AVCaptureMetadataOutput()
      if session.canAddOutput(metadataOutput) {
        session.addOutput(metadataOutput)
        let supportedTypes = metadataOutput.availableMetadataObjectTypes
        let desiredTypes: [AVMetadataObject.ObjectType] = [
          .qr, .ean13, .ean8, .code128, .code39, .upce, .pdf417, .aztec, .dataMatrix,
        ]
        metadataOutput.metadataObjectTypes = desiredTypes.filter { supportedTypes.contains($0) }
        metadataOutput.setMetadataObjectsDelegate(relay, queue: .main)
        view.metadataOutput = metadataOutput
      }

      view.session = session
      view.previewLayer.session = session
      // `startRunning` blocks; keep it off the main thread like AVFoundation asks.
      DispatchQueue.global(qos: .userInitiated).async {
        session.startRunning()
      }
    }
  }
#elseif canImport(AppKit)
  public struct CameraViewfinder: NSViewRepresentable {
    public let facingCode: Int32

    public init(facingCode: Int32) {
      self.facingCode = facingCode
    }

    public final class PreviewView: NSView {
      let previewLayer = AVCaptureVideoPreviewLayer()
      var session: AVCaptureSession?
      var facingCode: Int32 = 0

      override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer = previewLayer
        previewLayer.backgroundColor = CGColor(red: 0, green: 0, blue: 0, alpha: 1)
        previewLayer.videoGravity = .resizeAspectFill
      }

      @available(*, unavailable)
      required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
      }
    }

    public func makeNSView(context: Context) -> PreviewView {
      let view = PreviewView(frame: .zero)
      configure(view)
      return view
    }

    public func updateNSView(_ nsView: PreviewView, context: Context) {
      guard nsView.facingCode != facingCode else { return }
      configure(nsView)
    }

    public static func dismantleNSView(_ nsView: PreviewView, coordinator: ()) {
      nsView.session?.stopRunning()
      nsView.session = nil
    }

    private func configure(_ view: PreviewView) {
      view.session?.stopRunning()
      view.session = nil
      view.facingCode = facingCode

      guard let device = AVCaptureDevice.default(for: .video),
        let input = try? AVCaptureDeviceInput(device: device)
      else {
        return
      }

      let session = AVCaptureSession()
      session.sessionPreset = .high
      guard session.canAddInput(input) else { return }
      session.addInput(input)
      view.session = session
      view.previewLayer.session = session
      DispatchQueue.global(qos: .userInitiated).async {
        session.startRunning()
      }
    }
  }
#endif

extension ComponentRegistry {
  internal func registerMediaComponents() {
    let imageBuilder: SwiftUIComponentBuilder = { node, context in
      let vp = context.vp
      let rawUrl = node.urlStr(vp: vp) ?? ""
      let srcset = node.imageSrcsetStr(vp: vp)
      let sizes = node.imageSizesStr(vp: vp)
      let loadsLazily = node.imageLoadsLazilyVal(vp: vp)
      let scale = PlatformShim.displayScale

      let contentModeStr = node.imageAspectScaleStr(vp: vp)
      let contentMode = resolveContentMode(contentModeStr)
      let altText = node.imageAltStr(vp: vp) ?? node.a11yLabelStr(vp: vp)

      let widthVal = node.widthCgFloat(vp: vp, viewportState: context.viewportState)
      let heightVal = node.heightCgFloat(vp: vp, viewportState: context.viewportState)
      let viewportWidthDp = max(PlatformShim.mainScreenBounds.width, 320.0)
      let slotCssPx = resolveSizesToCssPx(
        sizes: sizes, measuredWidthDp: widthVal ?? viewportWidthDp, viewportWidthDp: viewportWidthDp
      )
      let urlString =
        pickSrcsetCandidateForWidth(srcset: srcset, slotCssPx: slotCssPx, density: scale)
        ?? resolveDensityVariant(rawUrl: rawUrl, srcset: srcset, scale: scale)
      let aspectRatio: CGFloat? =
        (widthVal != nil && heightVal != nil && widthVal! > 0 && heightVal! > 0)
        ? (widthVal! / heightVal!)
        : nil

      let upbNode = node.upb(vp: vp)
      let fullResUrl =
        (upbNode.isValid && !upbNode.imageFullResUrl(vp: vp).isEmpty)
        ? upbNode.imageFullResUrl(vp: vp) : nil
      let gallery =
        (upbNode.isValid && !upbNode.imageGallery(vp: vp).isEmpty)
        ? upbNode.imageGallery(vp: vp) : nil
      let isZoomable =
        (upbNode.isValid && upbNode.imageZoomable(vp: vp)) || gallery != nil || fullResUrl != nil

      let imagePlaceholder = node.imagePlaceholderVal(vp: vp)
      let errorPlaceholder = node.imageErrorPlaceholderVal(vp: vp)
      let blurDataUrl = imagePlaceholder?.hasPrefix("data:image") == true ? imagePlaceholder : nil
      let placeholderKind: String? = {
        guard let placeholder = imagePlaceholder, !placeholder.isEmpty else { return nil }
        return blurDataUrl == nil ? "skeleton" : nil
      }()

      let tintColor = node.imageTintVal(vp: vp, viewportState: context.viewportState)
      let postProcessProps: [String: String] =
        PlatformAdapters.shared.imagePostProcessor != nil
        ? node.customComponentProps(vp: vp) : [:]

      if let customLoader = PlatformAdapters.shared.imageLoader {
        let rendered = customLoader.renderImage(
          url: urlString,
          contentDescription: altText,
          contentMode: contentMode
        )
        if let tint = tintColor {
          return AnyView(rendered.foregroundColor(tint))
        }
        return rendered
      } else {
        return AnyView(
          CachedImage(
            urlString: urlString,
            contentMode: contentMode,
            altText: altText,
            aspectRatio: aspectRatio,
            zoomable: isZoomable,
            fullResUrl: fullResUrl,
            gallery: gallery,
            placeholder: placeholderKind,
            blurDataUrl: blurDataUrl,
            errorPlaceholder: errorPlaceholder,
            tintColor: tintColor,
            postProcessProps: postProcessProps,
            loadsLazily: loadsLazily,
            fetchOptions: ImageFetchOptions(
              fetchPriority: upbNode.fetchPriority(vp: vp),
              crossOriginMode: upbNode.crossOriginMode(vp: vp),
              referrerPolicy: upbNode.referrerPolicy(vp: vp),
              trust: context.resolvedTrust
            ),
            stateStore: context.stateStore,
            blobOwner: BlobOwner(
              isTrusted: context.resolvedTrust.isTrusted,
              isMcpGuest: McpAppGuestRegistry.shared.isGuest(context.stateStore),
              sessionOrigin: context.resolvedTrust.sessionOrigin)
          )
        )
      }
    }
    register(nodeType: .image, builder: imageBuilder)

    let htmlBuilder: SwiftUIComponentBuilder = {
      (node: UpbNode, context: SwiftUIComponentContext) -> AnyView in
      // A node of an MCP App embed (`mcp_app_slot`) is the embed host's (`McpAppHost`).
      if let mcpApp = McpAppHost.view(for: node, context: context) { return mcpApp }
      let vp = context.vp
      let html = node.htmlSourceStr(vp: vp) ?? ""
      let src = node.urlStr(vp: vp) ?? ""
      // Same rule as Android (ComponentRegistry.kt:2473): no `sandbox` attribute keeps scripts
      // on; a sandbox attribute turns them off unless it lists `allow-scripts`.
      let sandbox = node.sandboxStr(vp: vp)
      // `embed_params`, handed to the embedded document once it loads (`embedParamsScript`).
      let params = node.upb(vp: vp).embedParams(vp: vp)
      let nodeId = node.id(vp: vp)
      let hasImageLongPress = node.hasAction(forTriggers: ["onImageLongPress"], vp: vp)
      var onImageLongPress: (@MainActor @Sendable (String, String) -> Void)? = nil
      if hasImageLongPress {
        let handler: @MainActor @Sendable (String, String) -> Void = { imgSrc, imgAlt in
          dispatchHtmlImageLongPress(
            node: node, nodeId: nodeId, context: context, src: imgSrc, alt: imgAlt)
        }
        onImageLongPress = handler
      }
      // Mounted a frame later: creating a `WKWebView` is main-thread work that would otherwise
      // land in the frame that first shows the screen.
      if !src.isEmpty {
        return AnyView(
          DeferredMount {
            SwiftUIWebView(
              url: src, sandbox: sandbox, params: params, onImageLongPress: onImageLongPress)
          } placeholder: {
            Color.clear
          }
          .frame(minHeight: 150)
        )
      } else {
        return AnyView(
          DeferredMount {
            SwiftUIWebView(
              html: html, sandbox: sandbox, params: params, onImageLongPress: onImageLongPress)
          } placeholder: {
            Color.clear
          }
          .frame(minHeight: 150)
        )
      }
    }
    register(nodeType: .html, builder: htmlBuilder)

    let videoBuilder: SwiftUIComponentBuilder = { node, context in
      let vp = context.vp
      let kids = node.children(vp: vp)
      let videoSrc = node.videoSourceStr(vp: vp) ?? ""
      let rawPoster = node.mediaPosterStr(vp: vp) ?? ""
      let playsInline = node.mediaPlaysInlineVal(vp: vp)
      let widthVal = node.widthCgFloat(vp: vp, viewportState: context.viewportState)
      let heightVal = node.heightCgFloat(vp: vp, viewportState: context.viewportState)
      let aspectRatio: CGFloat? =
        (widthVal != nil && heightVal != nil && widthVal! > 0 && heightVal! > 0)
        ? (widthVal! / heightVal!)
        : nil
      let controls =
        (node.isValid && node.hasMediaControlsVisible(vp: vp))
        ? node.mediaControlsVisible(vp: vp)
        : true
      let autoPlay = node.mediaAutoPlayVal(vp: vp)
      let loop = node.mediaLoopVal(vp: vp)
      let isMuted = node.isValid && node.mediaMuted(vp: vp)
      let playbackRate = node.mediaPlaybackRateVal(vp: vp) ?? 1.0
      let objectFit = node.mediaObjectFitStr(vp: vp)
      let deferPrepare = node.isValid && node.mediaPreload(vp: vp) == 1 && !autoPlay
      let nodeId = node.id(vp: vp)
      let (sessionCaps, clampedCaps) = node.mediaSessionCaps(
        vp: vp, trusted: context.resolvedTrust.isTrusted, video: true)
      let sessionInfo = node.mediaSessionInfo(vp: vp) ?? MediaSessionInfo()
      let sharedTag = node.sharedElementTagStr(vp: vp) ?? ""

      return AnyView(
        ZStack {
          Color.black

          if !videoSrc.isEmpty {
            let stateStore = context.stateStore
            let navigationListener = context.navigationListener
            let layoutCache = context.layoutCache
            let activeNamespace = context.activeNamespace
            let resolvedTrust = context.resolvedTrust
            let scheduler = context.scheduler
            SwiftUIVideoPlayer(
              nodeId: nodeId,
              urlString: videoSrc,
              poster: rawPoster,
              controls: controls,
              autoPlay: autoPlay,
              loop: loop,
              isMuted: isMuted,
              playbackRate: playbackRate,
              aspectRatio: aspectRatio,
              objectFit: objectFit,
              playsInline: playsInline,
              deferPrepare: deferPrepare,
              stateStore: stateStore,
              onTrigger: { trigger, eventFields in
                let liveVp = resolveViewportPtr(handle: node.handle)
                guard liveVp != 0, let action = node.protoAction(forTrigger: trigger, vp: liveVp)
                else { return }
                let payload = InteractionEvent(eventFields)
                handleProtoAction(
                  action,
                  stateStore: stateStore,
                  navigationListener: navigationListener,
                  layoutCache: layoutCache,
                  namespace: activeNamespace,
                  trust: resolvedTrust,
                  actionKey: "\(nodeId):\(trigger)",
                  scheduler: scheduler,
                  userInitiated: false,
                  event: payload
                )
                StateChangeDrain.drainAfterUserInteraction(on: stateStore)
              },
              sessionCaps: sessionCaps,
              sessionInfo: sessionInfo,
              sharedTag: sharedTag,
              allowsRemote: clampedCaps.remotePlayback,
              hasNextTrack: node.protoAction(forTrigger: "onNextTrack", vp: vp) != nil,
              hasPreviousTrack: node.protoAction(forTrigger: "onPreviousTrack", vp: vp) != nil
            )
          } else if !rawPoster.isEmpty {
            CachedImage(
              urlString: rawPoster,
              contentMode: .fit,
              altText: nil,
              aspectRatio: aspectRatio,
              zoomable: false,
              fullResUrl: nil,
              gallery: nil
            )
          }

          if !kids.isEmpty {
            ForEach(identifiedSiblings(kids, vp: vp)) { sibling in
              RenderSwiftUINode(
                node: sibling.node,
                viewportState: context.viewportState,
                stateStore: context.stateStore,
                navigationListener: context.navigationListener,
                parentType: .box,
                parentDirection: STACK_DIRECTION_UNSPECIFIED,
                parent: node,
                renderEnv: context.renderEnv
              )
            }
          }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
      )
    }
    register(nodeType: .video, builder: videoBuilder)

    let audioBuilder: SwiftUIComponentBuilder = { node, context in
      let vp = context.vp
      let audioSrc = node.urlStr(vp: vp) ?? ""
      let autoPlay = node.mediaAutoPlayVal(vp: vp)
      let loop = node.mediaLoopVal(vp: vp)
      let isMuted = node.isValid && node.mediaMuted(vp: vp)
      let nodeId = node.id(vp: vp)
      let (sessionCaps, clampedCaps) = node.mediaSessionCaps(
        vp: vp, trusted: context.resolvedTrust.isTrusted, video: false)
      let sessionInfo = node.mediaSessionInfo(vp: vp) ?? MediaSessionInfo()
      let sharedTag = node.sharedElementTagStr(vp: vp) ?? ""

      let stateStore = context.stateStore
      let navigationListener = context.navigationListener
      let layoutCache = context.layoutCache
      let activeNamespace = context.activeNamespace
      let resolvedTrust = context.resolvedTrust
      let scheduler = context.scheduler

      return AnyView(
        SwiftUIAudioPlayer(
          nodeId: nodeId,
          urlString: audioSrc,
          autoPlay: autoPlay,
          loop: loop,
          isMuted: isMuted,
          stateStore: stateStore,
          onTrigger: { trigger, eventFields in
            let liveVp = resolveViewportPtr(handle: node.handle)
            guard liveVp != 0, let action = node.protoAction(forTrigger: trigger, vp: liveVp)
            else { return }
            let payload = InteractionEvent(eventFields)
            handleProtoAction(
              action,
              stateStore: stateStore,
              navigationListener: navigationListener,
              layoutCache: layoutCache,
              namespace: activeNamespace,
              trust: resolvedTrust,
              actionKey: "\(nodeId):\(trigger)",
              scheduler: scheduler,
              userInitiated: false,
              event: payload
            )
            StateChangeDrain.drainAfterUserInteraction(on: stateStore)
          },
          sessionCaps: sessionCaps,
          sessionInfo: sessionInfo,
          sharedTag: sharedTag,
          allowsRemote: clampedCaps.remotePlayback,
          hasNextTrack: node.protoAction(forTrigger: "onNextTrack", vp: vp) != nil,
          hasPreviousTrack: node.protoAction(forTrigger: "onPreviousTrack", vp: vp) != nil
        )
      )
    }
    register(nodeType: .audio, builder: audioBuilder)

    let iconBuilder: SwiftUIComponentBuilder = { node, context in
      let vp = context.vp
      let rawName: String = {
        if let boundName = node.stateBinding(key: "value", vp: vp)
          ?? node.stateBinding(key: "name", vp: vp)
          ?? node.stateBinding(key: "text", vp: vp),
          let val = context.observedControlState(boundName)
            ?? context.stateStore.getState(key: boundName),
          !val.isEmpty
        {
          return val
        }
        if let tv = node.textValueStr(vp: vp), !tv.isEmpty { return tv }
        let fn = node.formFieldName(vp: vp)
        if !fn.isEmpty { return fn }
        return node.componentProp("name", vp: vp) ?? ""
      }()
      return AnyView(
        IconNodeView(
          node: node,
          vp: vp,
          rawName: rawName,
          viewportState: context.viewportState
        )
      )
    }
    register(nodeType: .icon, builder: iconBuilder)

    // NodeType.CAMERA_VIEW: a live viewfinder. The lens comes from the typed
    // `camera_facing` field, never from `component_props`. Children are overlay UI (a shutter, a
    // hint, a reticle): a column laid over the viewfinder, as web's `.ae-camera-content`. They
    // used to be dropped, so they never showed and a binding in them had no view to invalidate.
    register(nodeType: .cameraView) { node, context in
      let vp = context.vp
      let overlay = node.children(vp: vp)
      #if canImport(UIKit)
        let onBarcode: ((String, String) -> Void)?
        if node.protoAction(forTrigger: "onBarcodeScanned", vp: vp) != nil {
          let nodeId = node.id(vp: vp)
          let stateStore = context.stateStore
          let navigationListener = context.navigationListener
          let layoutCache = context.layoutCache
          let activeNamespace = context.activeNamespace
          let resolvedTrust = context.resolvedTrust
          let scheduler = context.scheduler
          onBarcode = { payload, type in
            let liveVp = resolveViewportPtr(handle: node.handle)
            guard liveVp != 0,
              let action = node.protoAction(forTrigger: "onBarcodeScanned", vp: liveVp)
            else { return }
            handleProtoAction(
              action,
              stateStore: stateStore,
              navigationListener: navigationListener,
              layoutCache: layoutCache,
              namespace: activeNamespace,
              trust: resolvedTrust,
              actionKey: "\(nodeId):onBarcodeScanned",
              scheduler: scheduler,
              userInitiated: false,
              event: InteractionEvent([("data", .string(payload)), ("type", .string(type))])
            )
            StateChangeDrain.drainAfterUserInteraction(on: stateStore)
          }
        } else {
          onBarcode = nil
        }
        let viewfinder = CameraViewfinder(facingCode: node.cameraFacing(vp: vp), onBarcode: onBarcode)
      #else
        let viewfinder = CameraViewfinder(facingCode: node.cameraFacing(vp: vp))
      #endif
      return AnyView(
        viewfinder
          .accessibilityLabel("Camera viewfinder")
          .overlay(alignment: .topLeading) {
            if !overlay.isEmpty {
              renderChildren(of: node, context: context, children: overlay)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            }
          }
      )
    }

    let svgBuilder: SwiftUIComponentBuilder = { node, context in
      let vp = context.vp
      let animInfo = node.svgAnimationInfo(vp: vp)
      let hasHitRegions = node.svgElementHitRegionsCount(vp: vp) > 0
      if animInfo.isAnimated && !hasHitRegions {
        return AnyView(AnimatedSvgView(node: node, context: context))
      }
      if let scene = node.svgScene(vp: vp), let svgElement = scene.svgElement {
        let useAe2d = animInfo.isAnimated || svgElementNeedsAe2d(svgElement, isAnimated: false)
        let children = scene.children.compactMap { $0 }
        if !svgElement.hitRegions.isEmpty {
          return AnyView(
            SvgHitRegionsContainer(
              node: node,
              svgElement: svgElement,
              children: children,
              useAe2d: useAe2d,
              context: context
            )
          )
        }
        if useAe2d {
          return AnyView(AnimatedSvgView(node: node, context: context))
        }
        return AnyView(
          SvgVectorView(
            node: node,
            vp: vp,
            svgElement: svgElement,
            children: children,
            viewportState: context.viewportState
          )
        )
      }
      if animInfo.isAnimated {
        return AnyView(AnimatedSvgView(node: node, context: context))
      }
      return AnyView(
        ZStack {
          ForEach(identifiedSiblings(node.children(vp: vp), vp: vp)) { sibling in
            RenderSwiftUINode(
              node: sibling.node,
              viewportState: context.viewportState,
              stateStore: context.stateStore,
              navigationListener: context.navigationListener,
              parentType: .box,
              parentDirection: STACK_DIRECTION_UNSPECIFIED,
              parent: node,
              renderEnv: context.renderEnv
            )
          }
        }
      )
    }
    register(nodeType: .svg, builder: svgBuilder)

    let canvasBuilder: SwiftUIComponentBuilder = { node, context in
      let vp = context.vp
      let canvasCommandsJson = node.componentProp("canvas_commands", vp: vp) ?? ""
      if canvasCommandsJson.isEmpty {
        return AnyView(Canvas2DView(node: node, context: context))
      }
      let parsedCommands: [[String: Any]] = {
        guard !canvasCommandsJson.isEmpty,
          let data = canvasCommandsJson.data(using: .utf8),
          let jsonArray = (try? JSONSerialization.jsonObject(with: data)) as? [[String: Any]]
        else {
          return []
        }
        return jsonArray
      }()
      return AnyView(
        Canvas { ctx, size in
          guard !parsedCommands.isEmpty else { return }
          var currentPath = Path()
          var strokeColor = Color.black
          var strokeWidth: CGFloat = 1.0
          var fillColor = Color.clear

          for obj in parsedCommands {
            let type = obj["type"] as? String ?? ""
            switch type {
            case "StrokeStyle":
              if let hex = obj["color"] as? String {
                strokeColor = resolveThemeColor(hex, viewportState: context.viewportState)
              }
              strokeWidth = CGFloat(obj["width"] as? Double ?? 1.0)
            case "FillStyle":
              if let hex = obj["color"] as? String {
                fillColor = resolveThemeColor(hex, viewportState: context.viewportState)
              }
            case "BeginPath":
              currentPath = Path()
            case "MoveTo":
              let x = CGFloat(obj["x"] as? Double ?? 0.0)
              let y = CGFloat(obj["y"] as? Double ?? 0.0)
              currentPath.move(to: CGPoint(x: x, y: y))
            case "LineTo":
              let x = CGFloat(obj["x"] as? Double ?? 0.0)
              let y = CGFloat(obj["y"] as? Double ?? 0.0)
              currentPath.addLine(to: CGPoint(x: x, y: y))
            case "DrawRect":
              let x = CGFloat(obj["x"] as? Double ?? 0.0)
              let y = CGFloat(obj["y"] as? Double ?? 0.0)
              let w = CGFloat(obj["w"] as? Double ?? 0.0)
              let h = CGFloat(obj["h"] as? Double ?? 0.0)
              let rect = CGRect(x: x, y: y, width: w, height: h)
              ctx.fill(Path(rect), with: .color(fillColor))
            case "CubicTo":
              let cp1x = CGFloat(obj["cp1x"] as? Double ?? 0.0)
              let cp1y = CGFloat(obj["cp1y"] as? Double ?? 0.0)
              let cp2x = CGFloat(obj["cp2x"] as? Double ?? 0.0)
              let cp2y = CGFloat(obj["cp2y"] as? Double ?? 0.0)
              let x = CGFloat(obj["x"] as? Double ?? 0.0)
              let y = CGFloat(obj["y"] as? Double ?? 0.0)
              currentPath.addCurve(
                to: CGPoint(x: x, y: y), control1: CGPoint(x: cp1x, y: cp1y),
                control2: CGPoint(x: cp2x, y: cp2y))
            case "Stroke":
              ctx.stroke(currentPath, with: .color(strokeColor), lineWidth: strokeWidth)
            case "Fill":
              ctx.fill(currentPath, with: .color(fillColor))
            default:
              break
            }
          }
        }
        .frame(height: 180)
      )
    }
    register(nodeType: .canvas, builder: canvasBuilder)
  }
}

/// Parsed SVG `<path d>` strings, shared by every viewport for the life of the process, so an icon
/// in a feed row is parsed once rather than on every `Canvas` draw. Direct-mapped: a `d` that
/// hashes to an occupied slot replaces it. Mirrors Android's `getOrParseSvgPath`.
enum SvgPathCache {
  /// Slot count; a power of two.
  static let slots = 256
  private static let lock = NSLock()
  nonisolated(unsafe) private static var entries = [(d: String, path: Path)?](
    repeating: nil, count: slots)

  /// The cached path for `d`, calling `parse` only on a miss. An empty `d` is never cached.
  static func path(for d: String, parse: (String) -> Path) -> Path {
    guard !d.isEmpty else { return parse(d) }
    let slot = d.hashValue & (slots - 1)
    lock.lock()
    if let entry = entries[slot], entry.d == d {
      lock.unlock()
      return entry.path
    }
    lock.unlock()
    let parsed = parse(d)
    lock.lock()
    entries[slot] = (d, parsed)
    lock.unlock()
    return parsed
  }

  /// Convenience wrapper used by ``FlatSceneReplayer`` (`OP_DRAW_SVG_PATH`).
  static func getOrParseSvgPath(_ d: String) -> Path {
    path(for: d, parse: SvgVectorView.parseSvgPath)
  }

  /// Drops every entry. For tests.
  static func removeAll() {
    lock.lock()
    entries = [(d: String, path: Path)?](repeating: nil, count: slots)
    lock.unlock()
  }
}

/// Resolves SVG `currentColor` for `node`: an active hover/pressed color that reaches `node` via
/// CSS inheritance, else `node`'s own or inherited text color, else `Color.primary`.
internal func resolveSvgCurrentColor(
  interaction: InteractionText?,
  node: UpbNode,
  vp: Int64,
  viewportState: AetherHostState?
) -> Color {
  aetherInteractionTextColor(interaction, node: node, vp: vp)
    ?? node.textColorVal(vp: vp, viewportState: viewportState)
    ?? Color.primary
}

private struct BundleIconGlyphView: View {
  let glyph: SemanticIcons.BundleGlyph
  let size: CGFloat
  let currentColor: Color
  let mirrorInRtl: Bool
  let a11yLabel: String?
  @Environment(\.layoutDirection) private var layoutDirection

  private static func colorFromArgb(_ argb: UInt32) -> Color {
    let a = Double((argb >> 24) & 0xFF) / 255.0
    let r = Double((argb >> 16) & 0xFF) / 255.0
    let g = Double((argb >> 8) & 0xFF) / 255.0
    let b = Double(argb & 0xFF) / 255.0
    return Color(.sRGB, red: r, green: g, blue: b, opacity: a)
  }

  var body: some View {
    let shouldMirror = layoutDirection == .rightToLeft && (mirrorInRtl || glyph.mirrorRtl)
    let canvas = Canvas { ctx, canvasSize in
      var drawCtx = ctx
      if shouldMirror {
        drawCtx.translateBy(x: canvasSize.width, y: 0)
        drawCtx.scaleBy(
          x: -canvasSize.width / glyph.viewBoxW, y: canvasSize.height / glyph.viewBoxH)
      } else {
        drawCtx.scaleBy(
          x: canvasSize.width / glyph.viewBoxW, y: canvasSize.height / glyph.viewBoxH)
      }
      if glyph.viewBoxMinX != 0 || glyph.viewBoxMinY != 0 {
        drawCtx.translateBy(x: -glyph.viewBoxMinX, y: -glyph.viewBoxMinY)
      }
      for bp in glyph.paths {
        let base = bp.argb != 0 ? Self.colorFromArgb(bp.argb) : currentColor
        let paintColor = bp.opacity < 1.0 ? base.opacity(Double(bp.opacity)) : base
        drawCtx.fill(bp.path, with: .color(paintColor), style: FillStyle(eoFill: bp.evenOdd))
      }
    }
    // Prevent SwiftUI from applying a second automatic RTL flip on top of `shouldMirror`.
    .environment(\.layoutDirection, .leftToRight)
    .frame(width: size, height: size)
    if let label = a11yLabel {
      canvas.accessibilityElement(children: .ignore).accessibilityLabel(label)
    } else {
      canvas.accessibilityHidden(true)
    }
  }
}

private struct IconNodeView: View {
  let node: UpbNode
  let vp: Int64
  let rawName: String
  let viewportState: AetherHostState?
  @Environment(\.aetherInteractionText) private var interaction

  var body: some View {
    let resolved = resolvedAetherInteractionText(
      interaction, for: node, vp: vp, viewportState: viewportState)
    let fontSize =
      resolved?.fontSize?.resolved(fontSize: 17.0)
      ?? node.fontSizeCgFloat(vp: vp, viewportState: viewportState)
    let cssWeight = resolved?.fontWeightCss ?? node.layoutStyleTextStyleFontWeight(vp: vp)
    let ptSize = IconSpec.pointSize(
      width: node.widthCgFloat(vp: vp, viewportState: contextViewportState),
      componentSize: node.sizeVal(vp: vp),
      fontSize: fontSize
    )
    let a11yLabel = IconSpec.accessibilityLabel(
      label: node.a11yLabelStr(vp: vp), hidden: node.a11yHiddenVal(vp: vp) == true)
    let iconFill = node.iconFillVal(vp: vp)
    if let bundleGlyph = SemanticIcons.resolveBundleGlyph(
      rawName, fill: iconFill, cssWeight: cssWeight)
    {
      let currentColor = resolveSvgCurrentColor(
        interaction: interaction, node: node, vp: vp, viewportState: viewportState)
      return AnyView(
        BundleIconGlyphView(
          glyph: bundleGlyph,
          size: ptSize,
          currentColor: currentColor,
          mirrorInRtl: node.mirrorInRtlVal(vp: vp),
          a11yLabel: a11yLabel
        ))
    }
    let resolvedIcon = SemanticIcons.resolve(rawName)
    // The flat canvas lays this icon out at its symbol's frame, keyed by the node's own weight.
    FlatIconSymbolMetrics.register(
      rawName: rawName, symbol: resolvedIcon.symbol,
      cssWeight: node.layoutStyleTextStyleFontWeight(vp: vp))
    let icon = IconSpec.view(
      symbol: resolvedIcon.symbol,
      size: ptSize,
      weight: IconSpec.symbolWeight(cssWeight: cssWeight),
      variant: IconSpec.symbolVariant(
        for: iconFill, impliesOutline: resolvedIcon.impliesOutline),
      tint: nil,
      flipsInRtl: IconSpec.flipsInRtl(
        mirrorInRtl: node.mirrorInRtlVal(vp: vp), flags: resolvedIcon.flags),
      a11yLabel: a11yLabel
    )
    // The tint is the node's color, or a hovered / pressed ancestor's it takes in its place.
    return AnyView(
      icon.modifier(
        InteractionForegroundModifier(
          node: node, vp: vp,
          base: node.textColorVal(vp: vp, viewportState: viewportState))))
  }

  private var contextViewportState: AetherHostState? { viewportState }
}

private struct SvgVectorView: View {
  let node: UpbNode
  let vp: Int64
  let svgElement: ClientSvgElement
  /// The `svg_element` of each child node that has one, in child order.
  let children: [ClientSvgElement]
  var viewportState: AetherHostState? = nil
  @Environment(\.colorScheme) private var colorScheme
  @Environment(\.aetherInteractionText) private var interaction

  private static func exprString(_ expr: ClientExpr?) -> String {
    guard let kind = expr?.exprKind else { return "" }
    switch kind {
    case .constExpr(let constant):
      guard let constantKind = constant.constantKind else { return "" }
      switch constantKind {
      case .stringValue(let v): return v
      case .int64Value(let v): return String(v)
      case .doubleValue(let v): return aetherJsNumberToString(n: v)
      case .boolValue(let v): return String(v)
      default: return ""
      }
    default:
      return ""
    }
  }

  private static func exprFloat(
    _ expr: ClientExpr?, default fallback: CGFloat = 0
  ) -> CGFloat {
    guard let kind = expr?.exprKind else { return fallback }
    switch kind {
    case .constExpr(let constant):
      guard let constantKind = constant.constantKind else { return fallback }
      switch constantKind {
      case .doubleValue(let v): return CGFloat(v)
      case .int64Value(let v): return CGFloat(v)
      case .stringValue(let s):
        let cleaned = s.replacingOccurrences(of: "px", with: "").trimmingCharacters(
          in: .whitespaces)
        return Double(cleaned).map { CGFloat($0) } ?? fallback
      default: return fallback
      }
    default:
      return fallback
    }
  }

  private static func parsePoints(_ str: String) -> [CGPoint] {
    let nums =
      str
      .components(separatedBy: CharacterSet(charactersIn: " ,\t\n\r"))
      .compactMap { Double($0) }
    var pts: [CGPoint] = []
    var i = 0
    while i + 1 < nums.count {
      pts.append(CGPoint(x: nums[i], y: nums[i + 1]))
      i += 2
    }
    return pts
  }

  private struct SvgPathScanner {
    let bytes: [UInt8]
    var pos: Int = 0

    init(_ s: String) {
      self.bytes = Array(s.utf8)
    }

    mutating func skipSeparators() {
      while pos < bytes.count {
        let b = bytes[pos]
        if b == UInt8(ascii: " ") || b == UInt8(ascii: ",") || b == UInt8(ascii: "\t")
          || b == UInt8(ascii: "\n") || b == UInt8(ascii: "\r")
        {
          pos += 1
        } else {
          break
        }
      }
    }

    mutating func nextCommand(implicit: UInt8) -> UInt8? {
      skipSeparators()
      guard pos < bytes.count else { return nil }
      let b = bytes[pos]
      if (b >= UInt8(ascii: "A") && b <= UInt8(ascii: "Z"))
        || (b >= UInt8(ascii: "a") && b <= UInt8(ascii: "z"))
      {
        pos += 1
        return b
      }
      return implicit != UInt8(ascii: " ") ? implicit : nil
    }

    mutating func nextFlag() -> Bool? {
      skipSeparators()
      guard pos < bytes.count else { return nil }
      switch bytes[pos] {
      case UInt8(ascii: "0"):
        pos += 1
        return false
      case UInt8(ascii: "1"):
        pos += 1
        return true
      default:
        return nextNumber().map { $0 != 0.0 }
      }
    }

    mutating func nextNumber() -> CGFloat? {
      skipSeparators()
      let start = pos
      if pos < bytes.count && (bytes[pos] == UInt8(ascii: "+") || bytes[pos] == UInt8(ascii: "-")) {
        pos += 1
      }
      var sawDigit = false
      while pos < bytes.count && bytes[pos] >= UInt8(ascii: "0") && bytes[pos] <= UInt8(ascii: "9")
      {
        sawDigit = true
        pos += 1
      }
      if pos < bytes.count && bytes[pos] == UInt8(ascii: ".") {
        pos += 1
        while pos < bytes.count && bytes[pos] >= UInt8(ascii: "0")
          && bytes[pos] <= UInt8(ascii: "9")
        {
          sawDigit = true
          pos += 1
        }
      }
      guard sawDigit else {
        pos = start
        return nil
      }
      if pos < bytes.count
        && (bytes[pos] == UInt8(ascii: "e") || bytes[pos] == UInt8(ascii: "E"))
      {
        let expStart = pos
        pos += 1
        if pos < bytes.count
          && (bytes[pos] == UInt8(ascii: "+") || bytes[pos] == UInt8(ascii: "-"))
        {
          pos += 1
        }
        var sawExpDigit = false
        while pos < bytes.count && bytes[pos] >= UInt8(ascii: "0")
          && bytes[pos] <= UInt8(ascii: "9")
        {
          sawExpDigit = true
          pos += 1
        }
        if !sawExpDigit {
          pos = expStart
        }
      }
      guard let str = String(bytes: bytes[start..<pos], encoding: .utf8),
        let val = Double(str)
      else {
        return nil
      }
      return CGFloat(val)
    }
  }

  private nonisolated static func addSvgArcToCubics(
    path: inout Path,
    x1: CGFloat,
    y1: CGFloat,
    rx rawRx: CGFloat,
    ry rawRy: CGFloat,
    phiDeg: CGFloat,
    largeArc: Bool,
    sweep: Bool,
    x2: CGFloat,
    y2: CGFloat
  ) {
    if abs(x1 - x2) < 1e-5 && abs(y1 - y2) < 1e-5 {
      return
    }
    var rx = abs(rawRx)
    var ry = abs(rawRy)
    if rx <= 1e-5 || ry <= 1e-5 {
      path.addLine(to: CGPoint(x: x2, y: y2))
      return
    }
    let phi = phiDeg * .pi / 180.0
    let sinPhi = sin(phi)
    let cosPhi = cos(phi)
    let dx2 = (x1 - x2) * 0.5
    let dy2 = (y1 - y2) * 0.5
    let x1p = cosPhi * dx2 + sinPhi * dy2
    let y1p = -sinPhi * dx2 + cosPhi * dy2

    let lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry)
    if lambda > 1.0 {
      let s = sqrt(lambda)
      rx *= s
      ry *= s
    }
    let rx2 = rx * rx
    let ry2 = ry * ry
    let x1p2 = x1p * x1p
    let y1p2 = y1p * y1p
    let denom = rx2 * y1p2 + ry2 * x1p2
    let num = max(0.0, rx2 * ry2 - denom)
    let sign: CGFloat = (largeArc == sweep) ? -1.0 : 1.0
    let coef = sign * sqrt(num / max(denom, 1e-7))
    let cxp = coef * (rx * y1p) / ry
    let cyp = coef * -(ry * x1p) / rx

    let centerX = cosPhi * cxp - sinPhi * cyp + (x1 + x2) * 0.5
    let centerY = sinPhi * cxp + cosPhi * cyp + (y1 + y2) * 0.5

    func vecAngle(_ ux: CGFloat, _ uy: CGFloat, _ vx: CGFloat, _ vy: CGFloat) -> CGFloat {
      let dot = ux * vx + uy * vy
      let len = max(sqrt((ux * ux + uy * uy) * (vx * vx + vy * vy)), 1e-7)
      let clamped = min(1.0, max(-1.0, dot / len))
      let a = acos(clamped)
      return (ux * vy - uy * vx < 0.0) ? -a : a
    }

    let theta1 = vecAngle(1.0, 0.0, (x1p - cxp) / rx, (y1p - cyp) / ry)
    var dtheta = vecAngle(
      (x1p - cxp) / rx, (y1p - cyp) / ry, (-x1p - cxp) / rx, (-y1p - cyp) / ry)
    let tau: CGFloat = .pi * 2.0
    if !sweep && dtheta > 0.0 {
      dtheta -= tau
    } else if sweep && dtheta < 0.0 {
      dtheta += tau
    }

    let segments = min(8, max(1, Int(ceil(abs(dtheta) / (.pi * 0.5)))))
    let delta = dtheta / CGFloat(segments)
    let alpha = (4.0 / 3.0) * tan(delta * 0.25)

    func arcPoint(_ ang: CGFloat) -> (px: CGFloat, py: CGFloat, dx: CGFloat, dy: CGFloat) {
      let s = sin(ang)
      let c = cos(ang)
      let px = centerX + cosPhi * rx * c - sinPhi * ry * s
      let py = centerY + sinPhi * rx * c + cosPhi * ry * s
      let dx = -cosPhi * rx * s - sinPhi * ry * c
      let dy = -sinPhi * rx * s + cosPhi * ry * c
      return (px, py, dx, dy)
    }

    var t = theta1
    var (px1, py1, dx1, dy1) = arcPoint(t)
    for _ in 0..<segments {
      t += delta
      let (px2, py2, dx2, dy2) = arcPoint(t)
      let c1 = CGPoint(x: px1 + alpha * dx1, y: py1 + alpha * dy1)
      let c2 = CGPoint(x: px2 - alpha * dx2, y: py2 - alpha * dy2)
      let end = CGPoint(x: px2, y: py2)
      path.addCurve(to: end, control1: c1, control2: c2)
      px1 = px2
      py1 = py2
      dx1 = dx2
      dy1 = dy2
    }
  }

  internal nonisolated static func parseSvgPath(_ d: String) -> Path {
    var path = Path()
    var scanner = SvgPathScanner(d)
    var cx: CGFloat = 0.0
    var cy: CGFloat = 0.0
    var startX: CGFloat = 0.0
    var startY: CGFloat = 0.0
    var lastCtrlX: CGFloat = 0.0
    var lastCtrlY: CGFloat = 0.0
    var lastCmd: UInt8 = UInt8(ascii: " ")

    while let cmd = scanner.nextCommand(implicit: lastCmd) {
      let rel = cmd >= UInt8(ascii: "a") && cmd <= UInt8(ascii: "z")
      let upper = rel ? (cmd - 32) : cmd
      switch upper {
      case UInt8(ascii: "M"):
        guard var x = scanner.nextNumber(), var y = scanner.nextNumber() else { return path }
        if rel {
          x += cx
          y += cy
        }
        path.move(to: CGPoint(x: x, y: y))
        cx = x
        cy = y
        startX = x
        startY = y
        lastCtrlX = x
        lastCtrlY = y
        lastCmd = rel ? UInt8(ascii: "l") : UInt8(ascii: "L")
        continue
      case UInt8(ascii: "L"):
        guard var x = scanner.nextNumber(), var y = scanner.nextNumber() else { return path }
        if rel {
          x += cx
          y += cy
        }
        path.addLine(to: CGPoint(x: x, y: y))
        cx = x
        cy = y
        lastCtrlX = x
        lastCtrlY = y
      case UInt8(ascii: "H"):
        guard var x = scanner.nextNumber() else { return path }
        if rel {
          x += cx
        }
        path.addLine(to: CGPoint(x: x, y: cy))
        cx = x
        lastCtrlX = x
        lastCtrlY = cy
      case UInt8(ascii: "V"):
        guard var y = scanner.nextNumber() else { return path }
        if rel {
          y += cy
        }
        path.addLine(to: CGPoint(x: cx, y: y))
        cy = y
        lastCtrlX = cx
        lastCtrlY = y
      case UInt8(ascii: "C"):
        guard var x1 = scanner.nextNumber(), var y1 = scanner.nextNumber(),
          var x2 = scanner.nextNumber(), var y2 = scanner.nextNumber(),
          var x = scanner.nextNumber(), var y = scanner.nextNumber()
        else { return path }
        if rel {
          x1 += cx
          y1 += cy
          x2 += cx
          y2 += cy
          x += cx
          y += cy
        }
        path.addCurve(
          to: CGPoint(x: x, y: y),
          control1: CGPoint(x: x1, y: y1),
          control2: CGPoint(x: x2, y: y2))
        lastCtrlX = x2
        lastCtrlY = y2
        cx = x
        cy = y
      case UInt8(ascii: "S"):
        guard var x2 = scanner.nextNumber(), var y2 = scanner.nextNumber(),
          var x = scanner.nextNumber(), var y = scanner.nextNumber()
        else { return path }
        if rel {
          x2 += cx
          y2 += cy
          x += cx
          y += cy
        }
        let prevUpper =
          (lastCmd >= UInt8(ascii: "a") && lastCmd <= UInt8(ascii: "z"))
          ? (lastCmd - 32) : lastCmd
        let x1: CGFloat
        let y1: CGFloat
        if prevUpper == UInt8(ascii: "C") || prevUpper == UInt8(ascii: "S") {
          x1 = 2.0 * cx - lastCtrlX
          y1 = 2.0 * cy - lastCtrlY
        } else {
          x1 = cx
          y1 = cy
        }
        path.addCurve(
          to: CGPoint(x: x, y: y),
          control1: CGPoint(x: x1, y: y1),
          control2: CGPoint(x: x2, y: y2))
        lastCtrlX = x2
        lastCtrlY = y2
        cx = x
        cy = y
      case UInt8(ascii: "Q"):
        guard var x1 = scanner.nextNumber(), var y1 = scanner.nextNumber(),
          var x = scanner.nextNumber(), var y = scanner.nextNumber()
        else { return path }
        if rel {
          x1 += cx
          y1 += cy
          x += cx
          y += cy
        }
        path.addQuadCurve(to: CGPoint(x: x, y: y), control: CGPoint(x: x1, y: y1))
        lastCtrlX = x1
        lastCtrlY = y1
        cx = x
        cy = y
      case UInt8(ascii: "T"):
        guard var x = scanner.nextNumber(), var y = scanner.nextNumber() else { return path }
        if rel {
          x += cx
          y += cy
        }
        let prevUpper =
          (lastCmd >= UInt8(ascii: "a") && lastCmd <= UInt8(ascii: "z"))
          ? (lastCmd - 32) : lastCmd
        let x1: CGFloat
        let y1: CGFloat
        if prevUpper == UInt8(ascii: "Q") || prevUpper == UInt8(ascii: "T") {
          x1 = 2.0 * cx - lastCtrlX
          y1 = 2.0 * cy - lastCtrlY
        } else {
          x1 = cx
          y1 = cy
        }
        path.addQuadCurve(to: CGPoint(x: x, y: y), control: CGPoint(x: x1, y: y1))
        lastCtrlX = x1
        lastCtrlY = y1
        cx = x
        cy = y
      case UInt8(ascii: "A"):
        guard let rx = scanner.nextNumber(), let ry = scanner.nextNumber(),
          let xAxisRot = scanner.nextNumber(),
          let largeArc = scanner.nextFlag(), let sweep = scanner.nextFlag(),
          var x = scanner.nextNumber(), var y = scanner.nextNumber()
        else { return path }
        if rel {
          x += cx
          y += cy
        }
        addSvgArcToCubics(
          path: &path,
          x1: cx,
          y1: cy,
          rx: rx,
          ry: ry,
          phiDeg: xAxisRot,
          largeArc: largeArc,
          sweep: sweep,
          x2: x,
          y2: y)
        cx = x
        cy = y
        lastCtrlX = x
        lastCtrlY = y
      case UInt8(ascii: "Z"):
        path.closeSubpath()
        cx = startX
        cy = startY
        lastCtrlX = cx
        lastCtrlY = cy
        lastCmd = UInt8(ascii: " ")
        continue
      default:
        return path
      }
      lastCmd = cmd
    }
    return path
  }

  /// The `fill`, `stroke` and `stroke-width` an element inherits, as on the web: what the root
  /// `<svg>` sets reaches the shapes in it. (Anything with a `<g>` or another inherited attribute
  /// is drawn through AE2D, which inherits the rest; see `svgElementNeedsAe2d`.)
  struct InheritedPaint {
    var fill = ""
    var stroke = ""
    var strokeWidth: CGFloat = 1.0
  }

  private static func ownOrInherited(_ own: String, _ inherited: String) -> String {
    let trimmed = own.trimmingCharacters(in: .whitespacesAndNewlines)
    return trimmed.isEmpty || trimmed.lowercased() == "inherit" ? inherited : trimmed
  }

  private static func drawElement(
    _ el: ClientSvgElement,
    in ctx: inout GraphicsContext,
    viewportState: AetherHostState?,
    isDark: Bool,
    currentColor: Color,
    inherited: InheritedPaint = InheritedPaint()
  ) {
    let paint = InheritedPaint(
      fill: ownOrInherited(exprString(el.fill), inherited.fill),
      stroke: ownOrInherited(exprString(el.stroke), inherited.stroke),
      strokeWidth: exprFloat(el.strokeWidth, default: inherited.strokeWidth))
    var path = Path()
    switch el.type {
    case .rect:
      let x = exprFloat(el.x)
      let y = exprFloat(el.y)
      let w = exprFloat(el.width)
      let h = exprFloat(el.height)
      let rx = exprFloat(el.rx)
      let ry = exprFloat(el.ry, default: rx)
      if rx > 0 || ry > 0 {
        path.addRoundedRect(
          in: CGRect(x: x, y: y, width: w, height: h), cornerSize: CGSize(width: rx, height: ry))
      } else {
        path.addRect(CGRect(x: x, y: y, width: w, height: h))
      }
    case .circle:
      let cx = exprFloat(el.cx)
      let cy = exprFloat(el.cy)
      let r = exprFloat(el.r)
      path.addEllipse(in: CGRect(x: cx - r, y: cy - r, width: r * 2, height: r * 2))
    case .ellipse:
      let cx = exprFloat(el.cx)
      let cy = exprFloat(el.cy)
      let rx = exprFloat(el.rx)
      let ry = exprFloat(el.ry)
      path.addEllipse(in: CGRect(x: cx - rx, y: cy - ry, width: rx * 2, height: ry * 2))
    case .line:
      let x1 = exprFloat(el.x1)
      let y1 = exprFloat(el.y1)
      let x2 = exprFloat(el.x2)
      let y2 = exprFloat(el.y2)
      path.move(to: CGPoint(x: x1, y: y1))
      path.addLine(to: CGPoint(x: x2, y: y2))
    case .polyline, .polygon:
      let pts = parsePoints(exprString(el.points))
      if let first = pts.first {
        path.move(to: first)
        for pt in pts.dropFirst() {
          path.addLine(to: pt)
        }
        if el.type == .polygon {
          path.closeSubpath()
        }
      }
    case .path:
      path = SvgPathCache.path(for: exprString(el.d), parse: parseSvgPath)
    default:
      break
    }

    if !path.isEmpty {
      let fillStr = paint.fill
      if fillStr.lowercased() != "none" {
        let fillColor: Color? =
          !fillStr.isEmpty
          ? (fillStr.caseInsensitiveCompare("currentColor") == .orderedSame
            ? currentColor
            : resolveThemeColor(fillStr, viewportState: viewportState, isDark: isDark))
          : (el.type == .line || el.type == .polyline ? nil : Color.primary)
        if let fc = fillColor {
          ctx.fill(path, with: .color(fc))
        }
      }
      let strokeStr = paint.stroke
      if !strokeStr.isEmpty && strokeStr.lowercased() != "none" {
        let sc =
          strokeStr.caseInsensitiveCompare("currentColor") == .orderedSame
          ? currentColor
          : resolveThemeColor(strokeStr, viewportState: viewportState, isDark: isDark)
        let sw = paint.strokeWidth
        ctx.stroke(path, with: .color(sc), lineWidth: sw)
      }
    }

    for child in el.children {
      drawElement(
        child, in: &ctx, viewportState: viewportState, isDark: isDark, currentColor: currentColor,
        inherited: paint)
    }
  }

  var body: some View {
    let isDark = colorScheme == .dark
    let currentColor = resolveSvgCurrentColor(
      interaction: interaction, node: node, vp: vp, viewportState: viewportState)
    Canvas { ctx, size in
      guard size.width.isFinite, size.height.isFinite, size.width > 0, size.height > 0 else {
        return
      }
      var drawCtx = ctx
      if !svgElement.viewBox.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
        let xf = SvgViewBoxTransform.fromViewBox(
          svgElement.viewBox, preserveAspectRatio: svgElement.preserveAspectRatio, viewSize: size)
        drawCtx.clip(to: Path(CGRect(origin: .zero, size: size)))
        drawCtx.translateBy(x: xf.translateX, y: xf.translateY)
        drawCtx.scaleBy(x: xf.scaleX, y: xf.scaleY)
      }
      Self.drawElement(
        svgElement, in: &drawCtx, viewportState: viewportState, isDark: isDark,
        currentColor: currentColor)
      // Shapes attached to child nodes sit inside the root `<svg>` and inherit from it.
      let rootPaint = InheritedPaint(
        fill: Self.ownOrInherited(Self.exprString(svgElement.fill), ""),
        stroke: Self.ownOrInherited(Self.exprString(svgElement.stroke), ""),
        strokeWidth: Self.exprFloat(svgElement.strokeWidth, default: 1.0))
      for childElement in children {
        Self.drawElement(
          childElement, in: &drawCtx, viewportState: viewportState, isDark: isDark,
          currentColor: currentColor, inherited: rootPaint)
      }
    }
  }
}

func resolveDensityVariant(rawUrl: String, srcset: String?, scale: CGFloat) -> String {
  guard let srcset = srcset, !srcset.isEmpty else { return rawUrl }
  let entries = srcset.split(separator: ",").map {
    $0.trimmingCharacters(in: .whitespacesAndNewlines)
  }
  var bestUrl = rawUrl
  var bestDiff: CGFloat = .greatestFiniteMagnitude
  for entry in entries {
    let parts = entry.split(separator: " ")
    if parts.count == 2 {
      let candidateUrl = String(parts[0])
      let descriptor = String(parts[1])
      if descriptor.hasSuffix("x") {
        let densityStr = descriptor.dropLast()
        if let candidateDensity = Double(densityStr) {
          let diff = abs(CGFloat(candidateDensity) - scale)
          if diff < bestDiff {
            bestDiff = diff
            bestUrl = candidateUrl
          }
        }
      }
    }
  }
  return bestUrl
}

// MARK: - SVG Hit Regions (`STATE_SEMANTICS.md` §16.1)

internal struct SvgViewBoxTransform: Equatable, Sendable {
  let scaleX: CGFloat
  let scaleY: CGFloat
  let translateX: CGFloat
  let translateY: CGFloat

  static func fromViewBox(
    _ viewBox: String,
    preserveAspectRatio: String,
    viewSize: CGSize
  ) -> SvgViewBoxTransform {
    guard viewSize.width.isFinite, viewSize.height.isFinite,
      viewSize.width > 0, viewSize.height > 0
    else {
      return SvgViewBoxTransform(scaleX: 1, scaleY: 1, translateX: 0, translateY: 0)
    }
    let parts =
      viewBox
      .trimmingCharacters(in: .whitespacesAndNewlines)
      .components(separatedBy: CharacterSet(charactersIn: " ,\t\n\r"))
      .filter { !$0.isEmpty }
      .compactMap { Double($0) }
    guard parts.count >= 4,
      parts[0].isFinite, parts[1].isFinite, parts[2].isFinite, parts[3].isFinite,
      parts[2] > 0, parts[3] > 0
    else {
      return SvgViewBoxTransform(scaleX: 1, scaleY: 1, translateX: 0, translateY: 0)
    }
    let vbX = CGFloat(parts[0])
    let vbY = CGFloat(parts[1])
    let vbW = CGFloat(parts[2])
    let vbH = CGFloat(parts[3])
    let sx = viewSize.width / vbW
    let sy = viewSize.height / vbH
    let words =
      preserveAspectRatio
      .trimmingCharacters(in: .whitespacesAndNewlines)
      .lowercased()
      .split(whereSeparator: { $0.isWhitespace })
      .map(String.init)
      .filter { $0 != "defer" }
    let align = words.first ?? "xmidymid"
    let isSlice = words.count > 1 && words[1] == "slice"
    if align == "none" {
      return SvgViewBoxTransform(
        scaleX: sx, scaleY: sy, translateX: -vbX * sx, translateY: -vbY * sy)
    }
    let ax: CGFloat = align.contains("xmin") ? 0 : (align.contains("xmax") ? 1 : 0.5)
    let ay: CGFloat = align.contains("ymin") ? 0 : (align.contains("ymax") ? 1 : 0.5)
    let scale = isSlice ? max(sx, sy) : min(sx, sy)
    return SvgViewBoxTransform(
      scaleX: scale,
      scaleY: scale,
      translateX: (viewSize.width - vbW * scale) * ax - vbX * scale,
      translateY: (viewSize.height - vbH * scale) * ay - vbY * scale
    )
  }

  func toSvgPoint(_ pt: CGPoint) -> CGPoint? {
    guard scaleX > 0, scaleY > 0 else { return nil }
    return CGPoint(x: (pt.x - translateX) / scaleX, y: (pt.y - translateY) / scaleY)
  }

  func toViewRect(x: Float, y: Float, width: Float, height: Float) -> CGRect {
    CGRect(
      x: translateX + CGFloat(x) * scaleX,
      y: translateY + CGFloat(y) * scaleY,
      width: CGFloat(width) * scaleX,
      height: CGFloat(height) * scaleY
    )
  }
}

/// The area of `region` when `(sx, sy)` hits it, or nil (`STATE_SEMANTICS.md` §16.1): inside the
/// positive-area bounds, then inside the closed polygon (even-odd) or within `strokeSlop` of the
/// open polyline when it has an outline. The area is the outline's, else `width * height`.
internal func svgHitRegionArea(_ region: ClientSvgHitRegion, _ sx: Float, _ sy: Float) -> Float? {
  let rw = region.width
  let rh = region.height
  guard rw > 0, rh > 0, sx >= region.x, sx <= region.x + rw, sy >= region.y, sy <= region.y + rh
  else { return nil }
  let v = region.polygon
  let n = v.count
  let slop = region.strokeSlop
  var area: Float = 0
  if slop > 0 && n >= 4 && n % 2 == 0 {
    var near = false
    for i in stride(from: 0, to: n - 3, by: 2) {
      let dx = v[i + 2] - v[i]
      let dy = v[i + 3] - v[i + 1]
      let len2 = dx * dx + dy * dy
      area += len2.squareRoot() * 2 * slop
      let t = len2 > 0 ? min(max(((sx - v[i]) * dx + (sy - v[i + 1]) * dy) / len2, 0), 1) : 0
      let qx = v[i] + t * dx - sx
      let qy = v[i + 1] + t * dy - sy
      if qx * qx + qy * qy <= slop * slop { near = true }
    }
    if !near { return nil }
  } else if !(slop > 0) && n >= 6 && n % 2 == 0 {
    var inside = false
    var twice: Float = 0
    var j = n - 2
    for i in stride(from: 0, to: n, by: 2) {
      let (xi, yi, xj, yj) = (v[i], v[i + 1], v[j], v[j + 1])
      if (yi > sy) != (yj > sy) && sx < (xj - xi) * (sy - yi) / (yj - yi) + xi { inside.toggle() }
      twice += xj * yi - xi * yj
      j = i
    }
    if !inside { return nil }
    area = abs(twice / 2)
  }
  return area > 0 ? area : rw * rh
}

/// A hit region's tap rank (§16.1): nodes and the like 0, `edge` 1, `subgraph` 2; lower wins.
internal func svgHitRegionRank(_ kind: String) -> Int {
  switch kind.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
  case "edge": return 1
  case "subgraph": return 2
  default: return 0
  }
}

internal func hitTestSvgRegions(
  _ regions: [ClientSvgHitRegion],
  viewBox: String,
  preserveAspectRatio: String,
  viewSize: CGSize,
  point: CGPoint
) -> ClientSvgHitRegion? {
  guard !regions.isEmpty else { return nil }
  let xf = SvgViewBoxTransform.fromViewBox(
    viewBox, preserveAspectRatio: preserveAspectRatio, viewSize: viewSize)
  guard let svgPt = xf.toSvgPoint(point) else { return nil }
  let sx = Float(svgPt.x)
  let sy = Float(svgPt.y)
  var best: ClientSvgHitRegion?
  var bestRank = Int.max
  var bestArea = Float.infinity
  for region in regions {
    guard let area = svgHitRegionArea(region, sx, sy) else { continue }
    let rank = svgHitRegionRank(region.kind)
    if best == nil || rank < bestRank || (rank == bestRank && area <= bestArea) {
      best = region
      bestRank = rank
      bestArea = area
    }
  }
  return best
}

private struct SvgHitRegionsContainer: View {
  let node: UpbNode
  let svgElement: ClientSvgElement
  let children: [ClientSvgElement]
  let useAe2d: Bool
  let context: SwiftUIComponentContext

  private func dispatchRegion(_ hit: ClientSvgHitRegion, at location: CGPoint) {
    let vp = context.vp
    let flags = node.renderFlags(vp: vp)
    let hasActions = (flags & RENDER_FLAG_HAS_ACTIONS) != 0
    let hasTapAction =
      hasActions && node.hasAction(forTriggers: ["onTap", "onPress", "onClick"], vp: vp)
    let linkNav = (flags & RENDER_FLAG_HAS_TAP_OR_NAV) != 0 ? node.linkNavigationVal(vp: vp) : nil
    guard hasTapAction || linkNav != nil else { return }

    let nodeId = node.id(vp: vp)
    let clickTelemetry = Telemetry.shared.logClick(
      elementId: nodeId,
      metadata: node.telemetryMetadata(vp: vp),
      payload: node.loggingPayload(vp: vp)
    )
    let event = InteractionEvent([
      ("id", .string(hit.id)),
      ("kind", .string(hit.kind)),
      ("label", .string(hit.label)),
      ("callback", .string(hit.callback)),
      ("tooltip", .string(hit.tooltip)),
      ("from", .string(hit.fromId)),
      ("to", .string(hit.toId)),
      ("x", .number(Double(location.x))),
      ("y", .number(Double(location.y))),
    ])

    if hasTapAction,
      let protoAct = node.firstProtoAction(
        forTriggers: ["onTap", "onPress", "onClick"], vp: vp)
    {
      handleProtoAction(
        protoAct,
        stateStore: context.stateStore,
        navigationListener: context.navigationListener,
        layoutCache: context.layoutCache,
        namespace: context.activeNamespace,
        trust: context.resolvedTrust,
        actionKey: "\(nodeId):onTap",
        scheduler: context.scheduler,
        event: event,
        telemetry: clickTelemetry
      )
    } else if hasTapAction,
      let onTapScript = node.actionScriptPayload(forTrigger: "onTap", vp: vp)
        ?? node.actionScriptPayload(forTrigger: "onPress", vp: vp)
        ?? node.actionScriptPayload(forTrigger: "onClick", vp: vp),
      !onTapScript.isEmpty
    {
      runScriptPayload(
        onTapScript,
        actionKey: "\(nodeId):onTap",
        stateStore: context.stateStore,
        navigationListener: context.navigationListener,
        layoutCache: context.layoutCache,
        namespace: context.activeNamespace,
        trust: context.resolvedTrust,
        scheduler: context.scheduler
      )
    } else if let linkNav {
      performTypedNavigation(
        nav: linkNav,
        stateStore: context.stateStore,
        navigationListener: context.navigationListener,
        layoutCache: context.layoutCache,
        namespace: context.activeNamespace,
        trust: context.resolvedTrust,
        scheduler: context.scheduler,
        telemetry: clickTelemetry
      )
    }
    StateChangeDrain.drainAfterUserInteraction(on: context.stateStore)
  }

  @ViewBuilder
  private var baseContent: some View {
    if useAe2d {
      AnimatedSvgView(node: node, context: context)
    } else {
      SvgVectorView(
        node: node,
        vp: context.vp,
        svgElement: svgElement,
        children: children,
        viewportState: context.viewportState
      )
    }
  }

  var body: some View {
    baseContent.overlay {
      GeometryReader { geo in
        let viewSize = geo.size
        let xf = SvgViewBoxTransform.fromViewBox(
          svgElement.viewBox,
          preserveAspectRatio: svgElement.preserveAspectRatio,
          viewSize: viewSize
        )
        let handleTap: (CGPoint) -> Void = { location in
          if let hit = hitTestSvgRegions(
            svgElement.hitRegions,
            viewBox: svgElement.viewBox,
            preserveAspectRatio: svgElement.preserveAspectRatio,
            viewSize: viewSize,
            point: location
          ) {
            dispatchRegion(hit, at: location)
          }
        }
        let gestureOverlay = Color.clear.contentShape(Rectangle())
        #if os(iOS)
          let interactiveOverlay = gestureOverlay.onTapGesture(coordinateSpace: .local) {
            handleTap($0)
          }
        #else
          let interactiveOverlay = gestureOverlay.gesture(
            SpatialTapGesture(coordinateSpace: .local).onEnded { handleTap($0.location) }
          )
        #endif
        interactiveOverlay.accessibilityChildren {
          ForEach(Array(svgElement.hitRegions.enumerated()), id: \.offset) { _, hit in
            if hit.width > 0 && hit.height > 0 {
              let rect = xf.toViewRect(
                x: hit.x, y: hit.y, width: hit.width, height: hit.height)
              let vw = max(rect.width, 1)
              let vh = max(rect.height, 1)
              let a11yName = hit.a11yName
              let baseA11y =
                Color.clear
                .frame(width: vw, height: vh)
                .position(x: rect.minX + vw * 0.5, y: rect.minY + vh * 0.5)
                .accessibilityElement()
                .accessibilityLabel(a11yName)
                .accessibilityAddTraits(.isButton)
                .accessibilityAction {
                  dispatchRegion(
                    hit,
                    at: CGPoint(x: rect.minX + vw * 0.5, y: rect.minY + vh * 0.5)
                  )
                }
              if !hit.tooltip.isEmpty {
                baseA11y.accessibilityHint(hit.tooltip)
              } else {
                baseA11y
              }
            }
          }
        }
      }
      .environment(\.layoutDirection, .leftToRight)
    }
  }
}
