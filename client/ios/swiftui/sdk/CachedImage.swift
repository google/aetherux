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

// Image loading with a bounded SHA-256 keyed disk cache.

import CryptoKit
import Foundation
import ImageIO
import SwiftUI
import aether_client_core_shared
import os

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  @preconcurrency import AppKit
#endif

/// The in-memory decoded-image store backing `ImageCache.memoryCache`. Production uses `NSCache`
/// so the OS can evict entries under real memory pressure; tests can install a deterministic
/// dictionary-backed store (`ImageCache.memoryCacheOverride`) so OS memory pressure on a shared
/// runner does not evict freshly cached images out from under an assertion.
protocol ImageMemoryCache: AnyObject, Sendable {
  func object(forKey key: NSString) -> PlatformImage?
  func setObject(_ obj: PlatformImage, forKey key: NSString, cost g: Int)
  func removeObject(forKey key: NSString)
  func removeAllObjects()
}

extension ImageMemoryCache {
  func setObject(_ obj: PlatformImage, forKey key: NSString) {
    setObject(obj, forKey: key, cost: 0)
  }
}

/// Production `ImageMemoryCache` backed by `NSCache` (thread-safe by contract, which is what
/// `@unchecked Sendable` asserts here).
private final class SystemImageMemoryCache: ImageMemoryCache, @unchecked Sendable {
  private let cache: NSCache<NSString, PlatformImage>

  init() {
    let cache = NSCache<NSString, PlatformImage>()
    cache.totalCostLimit = 64 * 1024 * 1024  // 64MB decoded pixel budget
    cache.countLimit = 256
    self.cache = cache
  }

  func object(forKey key: NSString) -> PlatformImage? {
    cache.object(forKey: key)
  }

  func setObject(_ obj: PlatformImage, forKey key: NSString, cost g: Int) {
    cache.setObject(obj, forKey: key, cost: g)
  }

  func removeObject(forKey key: NSString) {
    cache.removeObject(forKey: key)
  }

  func removeAllObjects() {
    cache.removeAllObjects()
  }
}

public class ImageCache {
  /// Guards the configuration knobs and test overrides below; they are written at most a handful
  /// of times (host start-up, tests) and read on cache operations.
  private static let configLock = NSLock()
  nonisolated(unsafe) private static var _cacheExpirationDays: Int = 30
  nonisolated(unsafe) private static var _maxDiskCacheSizeBytes: Int = 100 * 1024 * 1024  // 100MB
  nonisolated(unsafe) private static var _cacheFolderOverride: URL? = nil
  nonisolated(unsafe) private static var _otaAssetsFolderOverride: URL? = nil
  nonisolated(unsafe) private static var _memoryCacheOverride: (any ImageMemoryCache)? = nil

  public static var cacheExpirationDays: Int {
    get { configLock.withLock { _cacheExpirationDays } }
    set { configLock.withLock { _cacheExpirationDays = newValue } }
  }

  public static var maxDiskCacheSizeBytes: Int {
    get { configLock.withLock { _maxDiskCacheSizeBytes } }
    set { configLock.withLock { _maxDiskCacheSizeBytes = newValue } }
  }

  /// Clears the recent-failure backoff table so images that failed while offline are retried.
  public static func clearFailedLoads() {
    failedLoads.removeAll()
  }

  private static let defaultMemoryCache: any ImageMemoryCache = SystemImageMemoryCache()

  /// The in-memory decoded-image cache: `defaultMemoryCache` (`NSCache`) unless
  /// `memoryCacheOverride` is set.
  static var memoryCache: any ImageMemoryCache {
    configLock.withLock { _memoryCacheOverride } ?? defaultMemoryCache
  }

  /// When set, replaces `defaultMemoryCache`. Tests use a deterministic in-memory store so OS
  /// memory pressure on a shared runner cannot evict cached images mid-test.
  static var memoryCacheOverride: (any ImageMemoryCache)? {
    get { configLock.withLock { _memoryCacheOverride } }
    set { configLock.withLock { _memoryCacheOverride = newValue } }
  }
  /// Decoded `blur_data_url` placeholders keyed by their base64 payload. Placeholders are tiny,
  /// but a list re-mounts the same rows repeatedly and each decode would otherwise repeat.
  nonisolated(unsafe) static let blurPlaceholderCache: NSCache<NSString, PlatformImage> = {
    let cache = NSCache<NSString, PlatformImage>()
    cache.countLimit = 128
    return cache
  }()
  static let logger = RuntimeEnv.shared.logger
  private static let sweepLock = NSLock()
  /// Guarded by `sweepLock`.
  nonisolated(unsafe) private static var lastSweepTimestamp: TimeInterval = 0
  /// Guarded by `sweepLock`.
  nonisolated(unsafe) private static var bytesWrittenSinceSweep: Int = 0
  private static let minSweepIntervalSeconds: TimeInterval = 30.0
  private static let minSweepWriteBytes: Int = 5 * 1024 * 1024

  static func pixelCost(for image: PlatformImage) -> Int {
    if let cg = image.cgImage {
      return cg.bytesPerRow * cg.height
    }
    let scale = max(image.scale, 1.0)
    return Int(image.size.width * scale * image.size.height * scale * 4.0)
  }

  /// Downsamples image data via ImageIO to prevent multi-megapixel bitmap inflation in memory,
  /// and prepares the bitmap buffer for display off the main thread.
  static func decodeImage(from data: Data, maxPixelSize: CGFloat = 2048) -> PlatformImage? {
    let options: [CFString: Any] = [
      kCGImageSourceShouldCache: false
    ]
    if let source = CGImageSourceCreateWithData(data as CFData, options as CFDictionary) {
      let thumbOptions: [CFString: Any] = [
        kCGImageSourceCreateThumbnailFromImageAlways: true,
        kCGImageSourceShouldCacheImmediately: true,
        kCGImageSourceCreateThumbnailWithTransform: true,
        kCGImageSourceThumbnailMaxPixelSize: maxPixelSize,
      ]
      if let cgThumb = CGImageSourceCreateThumbnailAtIndex(source, 0, thumbOptions as CFDictionary)
      {
        let image = PlatformImage(cgImage: cgThumb)
        return image.preparingForDisplay() ?? image
      }
    }
    if let fallback = PlatformImage(data: data) {
      return fallback.preparingForDisplay() ?? fallback
    }
    return renderSimpleSvgImage(from: data, maxPixelSize: maxPixelSize)
  }

  private static let strictRasterUTIs: Set<String> = [
    "public.png",
    "public.jpeg",
    "com.compuserve.gif",
    "org.webmproject.webp",
    "public.heic",
    "public.heif",
    "public.tiff",
    "com.microsoft.bmp",
    "com.microsoft.ico",
    "public.avif",
  ]

  /// Strictly decodes raster image bytes via `CGImageSource` with an explicit UTI allowlist,
  /// never falling back to `PlatformImage(data:)` or SVG/PDF rendering (used for `aether-blob://`).
  static func decodeStrictRasterImage(from data: Data) -> PlatformImage? {
    let options: [CFString: Any] = [kCGImageSourceShouldCache: false]
    guard let source = CGImageSourceCreateWithData(data as CFData, options as CFDictionary),
      let uti = CGImageSourceGetType(source) as String?,
      strictRasterUTIs.contains(uti.lowercased()),
      let cgImage = CGImageSourceCreateImageAtIndex(source, 0, nil)
    else {
      return nil
    }
    let image = PlatformImage(cgImage: cgImage)
    return image.preparingForDisplay() ?? image
  }

  private static let svgViewBoxRegex = try? NSRegularExpression(
    pattern: #"viewBox=["']\s*(-?[0-9.]+)[\s,]+(-?[0-9.]+)[\s,]+([0-9.]+)[\s,]+([0-9.]+)\s*["']"#
  )
  private static let svgRootTagRegex = try? NSRegularExpression(pattern: #"<svg[^>]*>"#)
  private static let svgWidthAttrRegex = try? NSRegularExpression(
    pattern: #"\bwidth=["']\s*([0-9.]+)(?:px)?\s*["']"#
  )
  private static let svgHeightAttrRegex = try? NSRegularExpression(
    pattern: #"\bheight=["']\s*([0-9.]+)(?:px)?\s*["']"#
  )
  private static let svgStyleFillRegex = try? NSRegularExpression(
    pattern: #"\.([a-zA-Z0-9_-]+)\s*\{[^}]*?\bfill:\s*([^;}\s]+)"#
  )
  private static let svgPathTagRegex = try? NSRegularExpression(pattern: #"<path\b[^>]*>"#)
  private static let svgPathDAttrRegex = try? NSRegularExpression(
    pattern: #"\bd=["']([^"']+)["']"#
  )
  private static let svgClassAttrRegex = try? NSRegularExpression(
    pattern: #"\bclass=["']([^"']+)["']"#
  )
  private static let svgFillAttrRegex = try? NSRegularExpression(
    pattern: #"\bfill=["']([^"']+)["']"#
  )

  /// Rasterizes simple `<svg>` vector documents (such as `aetherux_logo_black.svg` /
  /// `aetherux_logo_white.svg`) into an `PlatformImage` when `ImageIO` cannot decode raw
  /// SVG XML bytes directly.
  private static func renderSimpleSvgImage(
    from data: Data, maxPixelSize: CGFloat
  ) -> PlatformImage? {
    guard data.count <= 512 * 1024,
      let svgString = String(data: data, encoding: .utf8),
      svgString.contains("<svg")
    else {
      return nil
    }
    let fullRange = NSRange(svgString.startIndex..<svgString.endIndex, in: svgString)
    guard let rootMatch = svgRootTagRegex?.firstMatch(in: svgString, range: fullRange),
      let rootRange = Range(rootMatch.range, in: svgString)
    else {
      return nil
    }
    let rootTag = String(svgString[rootRange])
    let rootNSRange = NSRange(rootTag.startIndex..<rootTag.endIndex, in: rootTag)

    var viewBoxMinX: CGFloat = 0
    var viewBoxMinY: CGFloat = 0
    var viewBoxW: CGFloat = 100
    var viewBoxH: CGFloat = 100
    if let vbMatch = svgViewBoxRegex?.firstMatch(in: rootTag, range: rootNSRange),
      let r1 = Range(vbMatch.range(at: 1), in: rootTag),
      let r2 = Range(vbMatch.range(at: 2), in: rootTag),
      let r3 = Range(vbMatch.range(at: 3), in: rootTag),
      let r4 = Range(vbMatch.range(at: 4), in: rootTag)
    {
      viewBoxMinX = CGFloat(Double(rootTag[r1]) ?? 0)
      viewBoxMinY = CGFloat(Double(rootTag[r2]) ?? 0)
      viewBoxW = CGFloat(Double(rootTag[r3]) ?? 100)
      viewBoxH = CGFloat(Double(rootTag[r4]) ?? 100)
    } else {
      if let wMatch = svgWidthAttrRegex?.firstMatch(in: rootTag, range: rootNSRange),
        let r = Range(wMatch.range(at: 1), in: rootTag),
        let w = Double(rootTag[r]), w > 0
      {
        viewBoxW = CGFloat(w)
      }
      if let hMatch = svgHeightAttrRegex?.firstMatch(in: rootTag, range: rootNSRange),
        let r = Range(hMatch.range(at: 1), in: rootTag),
        let h = Double(rootTag[r]), h > 0
      {
        viewBoxH = CGFloat(h)
      }
    }
    guard viewBoxW > 0, viewBoxH > 0 else { return nil }

    var defaultColor: Color = .black
    if let fillMatch = svgFillAttrRegex?.firstMatch(in: rootTag, range: rootNSRange),
      let r = Range(fillMatch.range(at: 1), in: rootTag)
    {
      let fillStr = String(rootTag[r]).trimmingCharacters(in: .whitespacesAndNewlines)
      if fillStr.lowercased() != "none" {
        let c = resolveThemeColor(fillStr)
        if c != .clear {
          defaultColor = c
        }
      }
    }

    var styleFills: [String: Color] = [:]
    if let matches = svgStyleFillRegex?.matches(in: svgString, range: fullRange) {
      for m in matches {
        guard let clsRange = Range(m.range(at: 1), in: svgString),
          let colorRange = Range(m.range(at: 2), in: svgString)
        else { continue }
        let cls = String(svgString[clsRange])
        let colorStr = String(svgString[colorRange]).trimmingCharacters(
          in: .whitespacesAndNewlines)
        let parsed = resolveThemeColor(colorStr)
        if parsed != .clear {
          styleFills[cls] = parsed
        }
      }
    }

    var pathEntries: [(path: Path, color: Color)] = []
    if let pathMatches = svgPathTagRegex?.matches(in: svgString, range: fullRange) {
      for m in pathMatches {
        guard let tagRange = Range(m.range, in: svgString) else { continue }
        let tag = String(svgString[tagRange])
        let tagNSRange = NSRange(tag.startIndex..<tag.endIndex, in: tag)
        guard let dMatch = svgPathDAttrRegex?.firstMatch(in: tag, range: tagNSRange),
          let dRange = Range(dMatch.range(at: 1), in: tag)
        else { continue }
        let dData = String(tag[dRange])
        var pathColor = defaultColor
        if let clsMatch = svgClassAttrRegex?.firstMatch(in: tag, range: tagNSRange),
          let clsRange = Range(clsMatch.range(at: 1), in: tag)
        {
          let classes = tag[clsRange].split(whereSeparator: \.isWhitespace)
          for c in classes {
            if let mapped = styleFills[String(c)] {
              pathColor = mapped
            }
          }
        }
        if let fillMatch = svgFillAttrRegex?.firstMatch(in: tag, range: tagNSRange),
          let fillRange = Range(fillMatch.range(at: 1), in: tag)
        {
          let fillStr = String(tag[fillRange]).trimmingCharacters(in: .whitespacesAndNewlines)
          if fillStr.lowercased() == "none" { continue }
          let parsed = resolveThemeColor(fillStr)
          if parsed != .clear {
            pathColor = parsed
          }
        }
        let parsedPath = SvgPathCache.getOrParseSvgPath(dData)
        pathEntries.append((parsedPath, pathColor))
      }
    }
    guard !pathEntries.isEmpty else { return nil }

    let maxDim = max(viewBoxW, viewBoxH)
    let renderScale = min(3.0, max(1.0, maxPixelSize / maxDim))
    let targetSize = CGSize(width: viewBoxW, height: viewBoxH)
    #if canImport(UIKit)
      let format = UIGraphicsImageRendererFormat.default()
      format.scale = renderScale
      format.opaque = false
      let renderer = UIGraphicsImageRenderer(size: targetSize, format: format)
      return renderer.image { rendererCtx in
        let cg = rendererCtx.cgContext
        cg.translateBy(x: -viewBoxMinX, y: -viewBoxMinY)
        for entry in pathEntries {
          cg.saveGState()
          cg.setFillColor(UIColor(entry.color).cgColor)
          cg.addPath(entry.path.cgPath)
          cg.fillPath()
          cg.restoreGState()
        }
      }
    #elseif canImport(AppKit)
      let image = NSImage(size: targetSize, flipped: true) { _ in
        guard let cg = NSGraphicsContext.current?.cgContext else { return false }
        cg.translateBy(x: -viewBoxMinX, y: -viewBoxMinY)
        for entry in pathEntries {
          cg.saveGState()
          cg.setFillColor(NSColor(entry.color).cgColor)
          cg.addPath(entry.path.cgPath)
          cg.fillPath()
          cg.restoreGState()
        }
        return true
      }
      return image
    #endif
  }

  /// Dedicated session so image fetches never share cookies or credentials with host traffic.
  private static let defaultSession: URLSession = {
    let config = URLSessionConfiguration.ephemeral
    config.httpShouldSetCookies = false
    config.httpCookieAcceptPolicy = .never
    return URLSession(configuration: config)
  }()
  nonisolated(unsafe) private static var _sessionOverride: URLSession? = nil

  /// The session image downloads use: `defaultSession` unless `sessionOverride` is set.
  static var session: URLSession {
    configLock.withLock { _sessionOverride } ?? defaultSession
  }

  /// When set, replaces `defaultSession`. Tests use it to serve images from a mock protocol.
  static var sessionOverride: URLSession? {
    get { configLock.withLock { _sessionOverride } }
    set { configLock.withLock { _sessionOverride = newValue } }
  }

  private static let sessionKeyPrefix = "aether-session:"

  /// What `url` is cached under and where it is fetched from, for the app whose native asset scope
  /// is `scope`: 0 for the host, a session's id for a developer host's origin session, or nil for
  /// the app showing now.
  ///
  /// `/images/logo.png` names the session's file in a session and the host's elsewhere, so a
  /// session's network URLs are keyed by its scope and the URL they resolve to; a later session on
  /// the same port may be another app. The host's URLs, and sources that name no server, are their
  /// own keys. The host's views stay mounted under a session, so a view passes the scope it was
  /// created in, and a host URL resolves against the host's server even while a session is open.
  static func source(for url: String, scope: UInt64? = nil) -> (key: String, resolved: URL?) {
    while true {
      let active = NativeAssetSessions.active
      let base = active.hostBaseURL ?? RuntimeEnv.shared.baseURL
      let owner = scope ?? active.scope
      let resolved = RuntimeEnv.resolve(
        url, against: owner == 0 ? base : RuntimeEnv.shared.baseURL)
      // The base URL follows the scope, so a session that opened meanwhile may have moved it.
      guard NativeAssetSessions.activeScope == active.scope else { continue }
      guard owner != 0, let target = resolved else { return (url, resolved) }
      return ("\(sessionKeyPrefix)\(owner):\(target.absoluteString)", target)
    }
  }

  /// The key half of `source(for:scope:)`.
  static func cacheKey(for url: String, scope: UInt64? = nil) -> String {
    source(for: url, scope: scope).key
  }

  /// Whether `key` (from `cacheKey(for:scope:)`) is the host's: only its images go to the disk
  /// cache, so nothing a session fetched outlives it, and only it has files in the app bundle.
  static func isHostKey(_ key: String) -> Bool { !key.hasPrefix(sessionKeyPrefix) }

  /// Stable, collision-resistant on-disk name for `url`. `String.hashValue` is randomly seeded per
  /// process, so the previous key never survived a relaunch and the cache silently refilled.
  static func hashUrl(_ url: String) -> String {
    let digest = SHA256.hash(data: Data(url.utf8))
    return digest.map { String(format: "%02x", $0) }.joined()
  }

  /// When set, replaces the default `Caches/aether_image_cache` folder. Tests use it to point the
  /// cache at a temporary directory (or at an unwritable path to exercise the failure branch).
  public static var cacheFolderOverride: URL? {
    get { configLock.withLock { _cacheFolderOverride } }
    set { configLock.withLock { _cacheFolderOverride = newValue } }
  }

  static var cacheFolderURL: URL? {
    if let override = cacheFolderOverride { return override }
    return FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first?
      .appendingPathComponent("aether_image_cache", isDirectory: true)
  }

  /// When set, replaces the default `Documents/aether_ota_assets` folder. Tests use it to keep OTA
  /// asset files in a temporary directory.
  static var otaAssetsFolderOverride: URL? {
    get { configLock.withLock { _otaAssetsFolderOverride } }
    set { configLock.withLock { _otaAssetsFolderOverride = newValue } }
  }

  /// The folder OTA asset files (`asset://name`) are read from.
  static var otaAssetsFolderURL: URL? {
    if let override = otaAssetsFolderOverride { return override }
    return FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first?
      .appendingPathComponent("aether_ota_assets", isDirectory: true)
  }

  /// Reads a fresh cached image for `url` off disk, evicting it when its metadata says expired.
  /// Runs on the caller's thread; callers keep it off main.
  static func loadFromDisk(url: String) -> PlatformImage? {
    let fileManager = FileManager.default
    guard isHostKey(url), let folder = cacheFolderURL else { return nil }
    let hashed = hashUrl(url)
    let fileURL = folder.appendingPathComponent(hashed)
    let metaURL = folder.appendingPathComponent("\(hashed).meta")
    guard fileManager.fileExists(atPath: fileURL.path), fileManager.fileExists(atPath: metaURL.path)
    else { return nil }
    do {
      let metaContent = try String(contentsOf: metaURL, encoding: .utf8)
      guard let expiresAt = Double(metaContent.trimmingCharacters(in: .whitespacesAndNewlines))
      else {
        logger.error("ImageCache evicting entry with unparseable metadata")
        evict(fileURL: fileURL, metaURL: metaURL)
        return nil
      }
      guard Date().timeIntervalSince1970 * 1000.0 < expiresAt else {
        logger.debug("ImageCache evicting expired entry")
        evict(fileURL: fileURL, metaURL: metaURL)
        return nil
      }
      let data = try Data(contentsOf: fileURL)
      guard let image = decodeImage(from: data) else {
        logger.error("ImageCache evicting entry that no longer decodes (\(data.count) bytes)")
        evict(fileURL: fileURL, metaURL: metaURL)
        return nil
      }
      // Touch the file so the LRU sweep treats it as recently used. Failing to touch only makes
      // the entry a slightly earlier eviction candidate, so it is not worth surfacing.
      try? fileManager.setAttributes([.modificationDate: Date()], ofItemAtPath: fileURL.path)
      return image
    } catch {
      logger.error(
        "ImageCache read failed, evicting entry: \(error.localizedDescription, privacy: .public)")
      evict(fileURL: fileURL, metaURL: metaURL)
      return nil
    }
  }

  private static func evict(fileURL: URL, metaURL: URL) {
    let fileManager = FileManager.default
    for url in [fileURL, metaURL] where fileManager.fileExists(atPath: url.path) {
      do {
        try fileManager.removeItem(at: url)
      } catch {
        logger.error(
          "ImageCache failed to remove cache entry: \(error.localizedDescription, privacy: .public)"
        )
      }
    }
  }

  /// Persists `data` for `url`, then trims the folder back under `maxDiskCacheSizeBytes`, oldest
  /// modification date first. Returns `false` (after logging) when the entry could not be
  /// written; the in-memory cache and the caller's image are unaffected either way. `folder` and
  /// `expirationDays` default to the current configuration.
  @discardableResult
  static func storeToDisk(
    url: String, data: Data, folder: URL? = ImageCache.cacheFolderURL,
    expirationDays: Int = ImageCache.cacheExpirationDays
  ) -> Bool {
    let fileManager = FileManager.default
    guard let folder = folder else {
      logger.error("ImageCache has no cache directory; skipping disk write")
      return false
    }
    if !fileManager.fileExists(atPath: folder.path) {
      do {
        try fileManager.createDirectory(
          at: folder, withIntermediateDirectories: true, attributes: nil)
      } catch {
        logger.error(
          "ImageCache could not create cache directory: \(error.localizedDescription, privacy: .public)"
        )
        return false
      }
    }
    let hashed = hashUrl(url)
    let fileURL = folder.appendingPathComponent(hashed)
    let metaURL = folder.appendingPathComponent("\(hashed).meta")
    let expiresAt =
      (Date().timeIntervalSince1970 * 1000.0)
      + (Double(expirationDays) * 24.0 * 60.0 * 60.0 * 1000.0)
    do {
      try data.write(to: fileURL, options: .atomic)
      try String(expiresAt).write(to: metaURL, atomically: true, encoding: .utf8)
    } catch {
      logger.error(
        "ImageCache write failed (\(data.count) bytes): \(error.localizedDescription, privacy: .public)"
      )
      // Never leave a half-written pair behind: an image without metadata is unreadable anyway.
      evict(fileURL: fileURL, metaURL: metaURL)
      return false
    }
    sweepLock.lock()
    bytesWrittenSinceSweep += data.count
    let now = Date().timeIntervalSince1970
    let shouldSweep =
      (now - lastSweepTimestamp) >= minSweepIntervalSeconds
      || bytesWrittenSinceSweep >= minSweepWriteBytes
    if shouldSweep {
      lastSweepTimestamp = now
      bytesWrittenSinceSweep = 0
    }
    sweepLock.unlock()
    if shouldSweep {
      sweepDiskCache(folder: folder)
    }
    return true
  }

  /// LRU sweep: deletes the least recently modified entries until the folder fits the budget.
  static func sweepDiskCache(folder: URL) {
    let fileManager = FileManager.default
    let entries: [URL]
    do {
      entries = try fileManager.contentsOfDirectory(
        at: folder, includingPropertiesForKeys: [.fileSizeKey, .contentModificationDateKey],
        options: [.skipsHiddenFiles])
    } catch {
      logger.error(
        "ImageCache sweep could not list cache directory: \(error.localizedDescription, privacy: .public)"
      )
      return
    }
    var total = 0
    var images: [(url: URL, size: Int, modified: Date)] = []
    for entry in entries {
      let values = try? entry.resourceValues(forKeys: [.fileSizeKey, .contentModificationDateKey])
      let size = values?.fileSize ?? 0
      total += size
      if entry.pathExtension != "meta" {
        images.append(
          (url: entry, size: size, modified: values?.contentModificationDate ?? .distantPast))
      }
    }
    guard total > maxDiskCacheSizeBytes else { return }
    var evicted = 0
    for entry in images.sorted(by: { $0.modified < $1.modified }) {
      evict(fileURL: entry.url, metaURL: entry.url.appendingPathExtension("meta"))
      evicted += 1
      total -= entry.size
      if total <= maxDiskCacheSizeBytes { break }
    }
    logger.debug("ImageCache sweep evicted \(evicted) entries; \(total) bytes remain")
  }

  /// Extracts `<scheme>://<name>` when `url` is a CDN or relative `/_aether/assets/<scheme>/<name>`
  /// path (stripping `.svg` or `.png`), else returns `nil`.
  private static func parseHostAssetPath(_ url: String) -> String? {
    let marker = "/_aether/assets/"
    guard let range = url.range(of: marker) else { return nil }
    if range.lowerBound > url.startIndex,
      !url.hasPrefix("http://"), !url.hasPrefix("https://")
    {
      return nil
    }
    let afterMarker = url[range.upperBound...]
    let clean =
      afterMarker.split(separator: "?", maxSplits: 1, omittingEmptySubsequences: false).first
      .flatMap { $0.split(separator: "#", maxSplits: 1, omittingEmptySubsequences: false).first }
      .map(String.init) ?? String(afterMarker)
    guard let slash = clean.firstIndex(of: "/"),
      slash > clean.startIndex,
      clean.index(after: slash) < clean.endIndex
    else { return nil }
    let scheme = clean[clean.startIndex..<slash].lowercased()
    guard
      !scheme.isEmpty,
      scheme.allSatisfy({ $0.isLetter || $0.isNumber || $0 == "_" || $0 == "-" })
    else {
      return nil
    }
    var name = String(clean[clean.index(after: slash)...]).trimmingCharacters(
      in: .whitespacesAndNewlines)
    if name.lowercased().hasSuffix(".svg") || name.lowercased().hasSuffix(".png") {
      name.removeLast(4)
    }
    guard !name.isEmpty, !name.contains("..") else { return nil }
    return "\(scheme)://\(name)"
  }

  /// Whether `url` names an image source the host resolves (a custom `<scheme>://<name>` URI or a
  /// `/_aether/assets/<scheme>/<name>` path) rather than a plain network, asset, file or inline
  /// (`data:`) image.
  static func isHostSource(_ url: String) -> Bool {
    if parseHostAssetPath(url) != nil { return true }
    guard let range = url.range(of: "://"), range.lowerBound > url.startIndex else { return false }
    switch url[url.startIndex..<range.lowerBound].lowercased() {
    case "http", "https", "asset", "file": return false
    default: return true
    }
  }

  /// Loads a host image source (`isHostSource`): the host's `ImageSourceResolver` first, then, for
  /// any custom `<scheme>://[<bundle>/]<name>` URI, the asset of that name. Memory-caches the
  /// result under `url`.
  static func loadHostSource(_ url: String, scope: UInt64? = nil) async -> PlatformImage? {
    let key = cacheKey(for: url, scope: scope)
    if let cached = memoryCache.object(forKey: key as NSString) { return cached }
    let canonical = parseHostAssetPath(url) ?? url
    var image: PlatformImage? = nil
    if let resolver = PlatformAdapters.shared.imageSourceResolver {
      image = await resolver.image(for: canonical)
      if image == nil, canonical != url {
        image = await resolver.image(for: url)
      }
    }
    if image == nil, let range = canonical.range(of: "://"), range.lowerBound > canonical.startIndex
    {
      let scheme = canonical[canonical.startIndex..<range.lowerBound].lowercased()
      if !["http", "https", "asset", "file"].contains(scheme) {
        let path = String(canonical[range.upperBound...])
        let name = path.split(separator: "/").last.map(String.init) ?? path
        if !name.isEmpty {
          image = await runDetachedImageLoad {
            ImageCache.loadAsset(named: name) ?? ImageCache.loadAsset(named: name.lowercased())
          }
        }
      }
    }
    if let image {
      memoryCache.setObject(image, forKey: key as NSString, cost: pixelCost(for: image))
    }
    return image
  }

  /// Resolves an `asset://name` reference to an OTA asset file, rejecting anything that could
  /// escape the assets directory (`..`, path separators) and verifying the standardized path is
  /// still inside it.
  static func otaAssetURL(named assetName: String) -> URL? {
    guard !assetName.isEmpty, !assetName.contains(".."), !assetName.contains("/"),
      !assetName.contains("\\"),
      let assetsDir = otaAssetsFolderURL?.standardizedFileURL
    else { return nil }
    let candidate = assetsDir.appendingPathComponent(assetName).standardizedFileURL
    guard candidate.path.hasPrefix(assetsDir.path + "/") else { return nil }
    return candidate
  }

  /// Loads an `asset://` image -- the OTA file when one exists, else the bundle asset -- with
  /// its bitmap prepared for display. `UIImage(contentsOfFile:)` and `UIImage(named:)` decode
  /// lazily, on the main thread at the first draw; the network and disk paths hand back a
  /// prepared bitmap (`decodeImage`), and this puts the asset path on the same footing. Runs on
  /// the caller's thread; callers keep it off main.
  ///
  /// A name that could walk out of either lookup root (`..`, `\`, a leading `/`) misses outright
  /// rather than reaching the bundle fallback; an inner `/` stays legal there because namespaced
  /// asset-catalog names use it.
  static func loadAsset(named assetName: String) -> PlatformImage? {
    guard !assetName.isEmpty, !assetName.contains(".."), !assetName.contains("\\"),
      !assetName.hasPrefix("/")
    else { return nil }
    let image: PlatformImage?
    if let otaURL = otaAssetURL(named: assetName),
      FileManager.default.fileExists(atPath: otaURL.path),
      let ota = PlatformImage(contentsOfFile: otaURL.path)
    {
      image = ota
    } else {
      image = PlatformImage(named: assetName)
    }
    return image?.preparingForDisplay() ?? image
  }

  /// Resolves a relative path (`/images/hero.png`, `/images/aetherux_logo_black.svg`) staged into
  /// the app bundle (`Bundle.main.resourceURL`) when running in the host app outside a foreign
  /// origin session.
  static func loadBundledRelativeImage(url: String) -> PlatformImage? {
    guard url.hasPrefix("/"), RuntimeEnv.shared.sessionURLSession == nil else {
      return nil
    }
    let rel = String(url.dropFirst()).trimmingCharacters(in: .whitespacesAndNewlines)
    guard !rel.isEmpty, !rel.contains(".."), !rel.contains("\\"),
      let resourceRoot = Bundle.main.resourceURL
    else {
      return nil
    }
    let candidateURL = resourceRoot.appendingPathComponent(rel)
    guard FileManager.default.fileExists(atPath: candidateURL.path),
      let data = try? Data(contentsOf: candidateURL)
    else {
      return nil
    }
    return decodeImage(from: data)
  }

  /// `storeToDisk` on its own utility-priority task, for a caller that already holds the decoded
  /// image and should not wait for the write, or for the LRU sweep the write may trigger, before
  /// showing it. The folder and expiry are resolved now, so the entry lands where the
  /// configuration pointed when the image was fetched.
  static func persistInBackground(url: String, data: Data) {
    guard isHostKey(url) else { return }
    let folder = cacheFolderURL
    let expirationDays = cacheExpirationDays
    Task.detached(priority: .utility) {
      storeToDisk(url: url, data: data, folder: folder, expirationDays: expirationDays)
    }
  }

  // MARK: Prefetch

  private static let prefetchLock = NSLock()
  /// In-flight prefetches by cache key, each with the serial that started it. Guarded by
  /// `prefetchLock`.
  nonisolated(unsafe) private static var prefetchTasks:
    [String: (serial: UInt64, task: Task<Void, Never>)] = [:]
  nonisolated(unsafe) private static var prefetchSerial: UInt64 = 0
  /// Most prefetches in flight at once; a URL past it is skipped, and a later call (the next item
  /// that appears) asks again.
  static let maxConcurrentPrefetches = 16

  /// Loads `urls` into the memory cache ahead of display -- from the disk cache, else the network
  /// through the same coalesced download `CachedImage` uses (`fetchImage`), so a view that shows
  /// the URL meanwhile joins it -- and returns how many prefetches it started. Skips empty,
  /// `asset://` and `data:` URLs, memory-cache hits, URLs already being prefetched, and URLs whose
  /// download failed recently (`failedLoads`).
  ///
  /// The download runs at utility priority, below the views on screen; a view that shows the URL
  /// meanwhile awaits the same task, which raises it to the view's priority.
  ///
  /// The counterpart of Android's `prefetchScreenImages`; a host may call it for a screen's
  /// preload URLs, and lazy lists call it for the items ahead of the viewport
  /// (`PerfFlags.weightedPrefetch`, `LazyPrefetch`). Relative URLs resolve against
  /// `RuntimeEnv` as `CachedImage` resolves them.
  @discardableResult
  public static func prefetch(urls: [String]) -> Int {
    var started = 0
    for url in urls {
      guard !url.isEmpty, !url.hasPrefix("asset://"), !url.hasPrefix("data:") else { continue }
      // Now: the session showing may be another by the time the task runs.
      let (key, resolved) = source(for: url)
      guard memoryCache.object(forKey: key as NSString) == nil, !failedLoads.failedRecently(key)
      else { continue }
      prefetchLock.lock()
      if prefetchTasks[key] != nil || prefetchTasks.count >= maxConcurrentPrefetches {
        prefetchLock.unlock()
        continue
      }
      // Registered under the lock, so the task's own `finishPrefetch` cannot run first.
      prefetchSerial &+= 1
      let serial = prefetchSerial
      let task = Task.detached(priority: .utility) {
        defer { finishPrefetch(key, serial: serial) }
        guard !Task.isCancelled else { return }
        if isHostKey(key), let bundled = loadBundledRelativeImage(url: url) {
          memoryCache.setObject(bundled, forKey: key as NSString, cost: pixelCost(for: bundled))
          return
        }
        if let image = loadFromDisk(url: key) {
          memoryCache.setObject(image, forKey: key as NSString, cost: pixelCost(for: image))
          return
        }
        guard !Task.isCancelled, let resolved else { return }
        _ = await CachedImage.fetchImage(url: resolved, persistAs: key, priority: .utility)
      }
      prefetchTasks[key] = (serial, task)
      prefetchLock.unlock()
      started += 1
    }
    return started
  }

  /// Cancels every prefetch that has not started its download yet, and returns how many were in
  /// flight. A download already started finishes: it is shared with any view showing the URL.
  @discardableResult
  public static func cancelPrefetch() -> Int {
    prefetchLock.lock()
    let tasks = prefetchTasks
    prefetchTasks.removeAll()
    prefetchLock.unlock()
    for entry in tasks.values { entry.task.cancel() }
    return tasks.count
  }

  /// Prefetches in flight, for tests.
  static var prefetchesInFlight: Int {
    prefetchLock.lock()
    defer { prefetchLock.unlock() }
    return prefetchTasks.count
  }

  /// Drops `key`'s entry, unless `cancelPrefetch` already did and a newer prefetch took its place.
  private static func finishPrefetch(_ key: String, serial: UInt64) {
    prefetchLock.lock()
    if prefetchTasks[key]?.serial == serial { prefetchTasks.removeValue(forKey: key) }
    prefetchLock.unlock()
  }

  // MARK: Failed loads

  /// URLs whose download or decode failed recently, so prefetching does not request a broken URL
  /// again for every item that appears. A view showing the URL still tries again (the failure
  /// may have been the network); its success clears the entry.
  static let failedLoads = FailedImageLoads(ttl: 60, capacity: 512)
}

/// A bounded, expiring set of image URLs that failed to load. Thread-safe.
final class FailedImageLoads: @unchecked Sendable {
  private let lock = NSLock()
  private var failedAt: [String: Date] = [:]
  private let ttl: TimeInterval
  private let capacity: Int
  /// The clock, replaceable in tests.
  var now: () -> Date = Date.init

  init(ttl: TimeInterval, capacity: Int) {
    self.ttl = ttl
    self.capacity = max(capacity, 1)
  }

  /// Whether `url` failed less than `ttl` ago. An expired entry is dropped.
  func failedRecently(_ url: String) -> Bool {
    lock.lock()
    defer { lock.unlock() }
    guard let at = failedAt[url] else { return false }
    if now().timeIntervalSince(at) < ttl { return true }
    failedAt.removeValue(forKey: url)
    return false
  }

  /// Records that `url` failed now. At capacity, expired entries go first, then the oldest.
  func record(_ url: String) {
    lock.lock()
    defer { lock.unlock() }
    let time = now()
    if failedAt[url] == nil, failedAt.count >= capacity {
      failedAt = failedAt.filter { time.timeIntervalSince($0.value) < ttl }
      if failedAt.count >= capacity, let oldest = failedAt.min(by: { $0.value < $1.value }) {
        failedAt.removeValue(forKey: oldest.key)
      }
    }
    failedAt[url] = time
  }

  /// Forgets `url`, after it loaded.
  func clear(_ url: String) {
    lock.lock()
    failedAt.removeValue(forKey: url)
    lock.unlock()
  }

  /// Forgets every failure.
  func removeAll() {
    lock.lock()
    failedAt.removeAll()
    lock.unlock()
  }

  var count: Int {
    lock.lock()
    defer { lock.unlock() }
    return failedAt.count
  }
}

// MARK: - Fetch options

/// `FetchPriority` (layout.proto).
enum FetchPriorityCode {
  static let high: Int32 = 1
  static let low: Int32 = 2
}

/// `CrossOriginMode` (layout.proto).
enum CrossOriginModeCode {
  static let anonymous: Int32 = 1
  static let useCredentials: Int32 = 2
}

/// `ReferrerPolicy` (layout.proto); values correspond 1:1 to the web Referrer-Policy tokens.
enum ReferrerPolicyCode {
  static let unspecified: Int32 = 0
  static let noReferrer: Int32 = 1
  static let noReferrerWhenDowngrade: Int32 = 2
  static let origin: Int32 = 3
  static let originWhenCrossOrigin: Int32 = 4
  static let sameOrigin: Int32 = 5
  static let strictOrigin: Int32 = 6
  static let strictOriginWhenCrossOrigin: Int32 = 7
  static let unsafeUrl: Int32 = 8
}

/// How the network request for one image is made, from the node that shows it: `fetch_priority`,
/// `cross_origin_mode` and `referrer_policy` (layout.proto), plus the route the image is shown on
/// (the referring document) and its trust. Mirrors Android `ImageFetchOptions` (ImageCache.kt).
struct ImageFetchOptions: Equatable, Sendable {
  /// `FetchPriority`: the download task's priority (`ImageFetchPriority`).
  var fetchPriority: Int32 = 0
  /// `CrossOriginMode`: which credentials the request may carry (`ImageFetchPolicy`).
  var crossOriginMode: Int32 = 0
  /// `ReferrerPolicy`: the `Referer` the request sends (`ReferrerPolicies`).
  var referrerPolicy: Int32 = ReferrerPolicyCode.unspecified
  /// The route the image is shown on, and whether it is trusted; `.hostOwned`'s empty route
  /// refers nowhere.
  var trust: RouteTrust = RouteTrust(isTrusted: false)

  static let `default` = ImageFetchOptions()
}

/// The `Referer` a request sends under a `ReferrerPolicy`, per the W3C Referrer Policy spec
/// ("Determine request's Referrer", §8.3). Mirrors Android `ReferrerPolicies` (ImageCache.kt).
enum ReferrerPolicies {
  /// Longest referrer sent in full; a longer one is cut to its origin (spec step 7).
  private static let maxReferrerLength = 4096

  private struct ParsedURL {
    let scheme: String
    let host: String
    let port: Int
    let full: String

    var origin: String {
      port == ReferrerPolicies.defaultPort(scheme)
        ? "\(scheme)://\(host)/" : "\(scheme)://\(host):\(port)/"
    }
  }

  private static func defaultPort(_ scheme: String) -> Int { scheme == "https" ? 443 : 80 }

  /// `url` if it is an absolute http(s) URL, serialized as a URL parser would: no fragment, no
  /// user info, no default port, `/` for an empty path.
  private static func parse(_ url: String) -> ParsedURL? {
    guard let c = URLComponents(string: url.trimmingCharacters(in: .whitespacesAndNewlines)),
      let scheme = c.scheme?.lowercased(), scheme == "http" || scheme == "https",
      let rawHost = c.percentEncodedHost?.lowercased(), !rawHost.isEmpty
    else { return nil }
    let host = rawHost.contains(":") && !rawHost.hasPrefix("[") ? "[\(rawHost)]" : rawHost
    let port = c.port ?? defaultPort(scheme)
    let portPart = port == defaultPort(scheme) ? "" : ":\(port)"
    let path = c.percentEncodedPath.isEmpty ? "/" : c.percentEncodedPath
    let query = c.percentEncodedQuery.map { "?\($0)" } ?? ""
    return ParsedURL(
      scheme: scheme, host: host, port: port, full: "\(scheme)://\(host)\(portPart)\(path)\(query)")
  }

  private static func isLocalhost(_ host: String) -> Bool {
    host == "localhost" || host == "127.0.0.1" || host == "[::1]" || host.hasSuffix(".localhost")
  }

  /// The `Referer` header value for a request from document `source` to `target` under `policy`
  /// (`ReferrerPolicy`; unspecified is the spec default, strict-origin-when-cross-origin), or nil
  /// to send none. Only http(s) documents refer.
  static func referrer(policy: Int32, source: String?, target: String) -> String? {
    guard policy != ReferrerPolicyCode.noReferrer, let source, !source.isEmpty,
      let from = parse(source), let to = parse(target)
    else { return nil }
    let full = from.full.count > maxReferrerLength ? from.origin : from.full
    let origin = from.origin
    let sameOrigin = from.scheme == to.scheme && from.host == to.host && from.port == to.port
    // A TLS-protected document asking a non-trustworthy URL: https -> plain http.
    let downgrade = from.scheme == "https" && to.scheme == "http" && !isLocalhost(to.host)
    switch policy {
    case ReferrerPolicyCode.unsafeUrl: return full
    case ReferrerPolicyCode.origin: return origin
    case ReferrerPolicyCode.strictOrigin: return downgrade ? nil : origin
    case ReferrerPolicyCode.noReferrerWhenDowngrade: return downgrade ? nil : full
    case ReferrerPolicyCode.sameOrigin: return sameOrigin ? full : nil
    case ReferrerPolicyCode.originWhenCrossOrigin: return sameOrigin ? full : origin
    default: return sameOrigin ? full : (downgrade ? nil : origin)
    }
  }

  /// Whether `a` and `b` are absolute http(s) URLs of the same origin.
  static func sameOrigin(_ a: String, _ b: String) -> Bool {
    guard let x = parse(a), let y = parse(b) else { return false }
    return x.scheme == y.scheme && x.host == y.host && x.port == y.port
  }
}

/// Which credentials an image request may carry. Mirrors Android `ImageFetchPolicy`.
enum ImageFetchPolicy {
  /// Whether an image request to `target` asks for the user's credentials under
  /// `crossOriginMode`, given the app's server `appBaseUrl`. `USE_CREDENTIALS` asks for any
  /// origin, `ANONYMOUS` only for the app's own origin (a browser's `crossorigin="anonymous"`:
  /// same-origin credentials only), and an unset mode never: images otherwise go out without
  /// credentials. Asking is not receiving: `Auth`'s attachment rule (trusted routes, the
  /// app's origin and `auth_origins` only) still decides.
  static func requestsCredentials(crossOriginMode: Int32, target: String, appBaseUrl: String?)
    -> Bool
  {
    switch crossOriginMode {
    case CrossOriginModeCode.useCredentials:
      return true
    case CrossOriginModeCode.anonymous:
      guard let appBaseUrl else { return false }
      return ReferrerPolicies.sameOrigin(target, appBaseUrl)
    default:
      return false
    }
  }
}

/// The download priority of an image by `fetch_priority`. Mirrors Android `ImageFetchPriority`,
/// where HIGH loads also hold LOW ones back; here the priorities steer `URLSession`'s own queueing
/// and HTTP/2 stream weights.
enum ImageFetchPriority {
  /// The `URLSessionTask.priority` of the download.
  static func taskPriority(_ fetchPriority: Int32) -> Float {
    switch fetchPriority {
    case FetchPriorityCode.high: return URLSessionTask.highPriority
    case FetchPriorityCode.low: return URLSessionTask.lowPriority
    default: return URLSessionTask.defaultPriority
    }
  }

  /// The priority of the task that downloads and decodes the image; `lazy` (an image that loads
  /// lazily) is the default for an unset or AUTO priority.
  static func downloadPriority(_ fetchPriority: Int32, lazy: Bool) -> TaskPriority {
    switch fetchPriority {
    case FetchPriorityCode.high: return .high
    case FetchPriorityCode.low: return .utility
    default: return lazy ? .utility : .userInitiated
    }
  }
}

/// The per-download `URLSession` delegate: sets the task's priority when it is created, and drops
/// the credential headers from a redirect so credentials never follow the image elsewhere.
private final class ImageDownloadDelegate: NSObject, URLSessionTaskDelegate, @unchecked Sendable {
  let priority: Float
  let credentialHeaders: [String]

  init(priority: Float, credentialHeaders: [String]) {
    self.priority = priority
    self.credentialHeaders = credentialHeaders
  }

  func urlSession(_ session: URLSession, didCreateTask task: URLSessionTask) {
    task.priority = priority
  }

  func urlSession(
    _ session: URLSession, task: URLSessionTask,
    willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest,
    completionHandler: @escaping (URLRequest?) -> Void
  ) {
    var redirected = request
    for name in credentialHeaders { redirected.setValue(nil, forHTTPHeaderField: name) }
    completionHandler(redirected)
  }
}

struct CachedImage: View {
  let urlString: String
  let contentMode: ContentMode
  var altText: String? = nil
  var aspectRatio: CGFloat? = nil
  var zoomable: Bool = false
  var fullResUrl: String? = nil
  /// Gallery identifier forwarded by the IMAGE builder. Not consumed by the SwiftUI renderer
  /// today; kept so the builder call sites keep compiling until ComponentRegistry drops it.
  var gallery: String? = nil
  var placeholder: String? = nil
  var blurDataUrl: String? = nil
  var errorPlaceholder: String? = nil
  var tintColor: Color? = nil
  var postProcessProps: [String: String] = [:]
  var loadsLazily: Bool = false
  /// How a network download is made: priority, credentials and referrer (`fetchImage`).
  var fetchOptions: ImageFetchOptions = .default
  /// Owning `StateStore` and `BlobOwner` for resolving `aether-blob://` URIs (never cached globally).
  var stateStore: StateStore? = nil
  var blobOwner: BlobOwner? = nil

  @State private var uiImage: PlatformImage? = nil
  /// The `urlString` that `uiImage` was loaded for, so a URL change drops the previous bitmap
  /// instead of showing it under the new URL until the new load lands.
  @State private var loadedUrl: String? = nil
  /// The app this view belongs to (`ImageCache.source(for:scope:)`), for as long as it lives.
  @State private var imageScope = NativeAssetSessions.activeScope
  @State private var fullResImage: PlatformImage? = nil
  @State private var loadFailed = false
  @State private var isZoomed = false
  /// `blurDataUrl` decoded off the main actor by the load task; body only reads it.
  @State private var blurImage: PlatformImage? = nil
  @State private var blurSource: String? = nil

  /// The bitmap this body pass shows: `loaded` when it was loaded for `url`, otherwise a decoded
  /// memory-cache hit for `url`. Reading the cache here lets a cached image paint on the first pass
  /// instead of after a placeholder frame while `.task` hops (the same synchronous memory-hit fast
  /// path as Android's IMAGE renderer). A bitmap loaded for a different URL is never returned.
  static func synchronousImage(
    for url: String,
    loaded: PlatformImage?,
    loadedUrl: String?,
    hasPostProcess: Bool = false,
    scope: UInt64? = nil
  ) -> PlatformImage? {
    if let loaded, loadedUrl == url { return loaded }
    if hasPostProcess { return nil }
    guard !url.isEmpty, !url.hasPrefix("asset://"), !url.hasPrefix(AetherBlobRegistry.urlPrefix)
    else { return nil }
    return ImageCache.memoryCache.object(
      forKey: ImageCache.cacheKey(for: url, scope: scope) as NSString)
  }

  var body: some View {
    let hasPostProcess =
      PlatformAdapters.shared.imagePostProcessor != nil && !postProcessProps.isEmpty
    let displayImage = Self.synchronousImage(
      for: urlString, loaded: uiImage, loadedUrl: loadedUrl, hasPostProcess: hasPostProcess,
      scope: imageScope)
    Group {
      if let uiImage = displayImage {
        let baseImg = Image(aetherPlatformImage: uiImage)
          .renderingMode(tintColor != nil ? .template : .original)
          .resizable()
        let tintedImg = Group {
          if let tint = tintColor {
            baseImg.foregroundColor(tint)
          } else {
            baseImg
          }
        }
        let fittedImg = Group {
          if contentMode == .fill {
            ImageObjectFitLayout(
              intrinsicSize: uiImage.size,
              aspectRatio: aspectRatio
            ) {
              tintedImg
            }
            .clipped()
          } else {
            tintedImg
              .aspectRatio(aspectRatio, contentMode: contentMode)
          }
        }
        if zoomable {
          fittedImg.onTapGesture {
            isZoomed = true
          }
        } else {
          fittedImg
        }
      } else if loadFailed {
        Text("Image Not Found")
          .foregroundColor(.gray)
          .frame(maxWidth: .infinity, maxHeight: .infinity)
          .background(Color.gray.opacity(0.1))
          .aspectRatio(aspectRatio ?? 1.0, contentMode: .fit)
      } else if let blurImg = blurImage {
        Image(aetherPlatformImage: blurImg)
          .resizable()
          .aspectRatio(aspectRatio, contentMode: contentMode)
          .blur(radius: 8)
      } else if placeholder == "skeleton" {
        Rectangle()
          .fill(Color.gray.opacity(0.15))
          .aspectRatio(aspectRatio ?? 1.0, contentMode: .fit)
      } else {
        ProgressView()
          .frame(maxWidth: .infinity, maxHeight: .infinity)
          .aspectRatio(aspectRatio ?? 1.0, contentMode: .fit)
      }
    }
    // Every state carries the alt text, as a browser reads `alt` for an image it could not show
    // (still loading, failed, or a stand-in); without alt text the image is decorative.
    .modifier(ImageAltModifier(altText: altText))
    // `.task(id:)` re-runs on URL change and is cancelled when the view leaves, and everything
    // below `await` (disk IO, network, `PlatformImage(data:)`) runs off the main actor.
    .task(
      id: urlString,
      priority: ImageFetchPriority.downloadPriority(fetchOptions.fetchPriority, lazy: loadsLazily)
    ) {
      await loadImage()
    }
    .sheet(isPresented: $isZoomed) {
      ZStack {
        Color.black.opacity(0.9).ignoresSafeArea()
        if let displayImg = fullResImage ?? displayImage {
          Image(aetherPlatformImage: displayImg)
            .resizable()
            .aspectRatio(aspectRatio, contentMode: .fit)
            .padding()
        }
      }
      .task {
        guard fullResImage == nil, let fullUrl = fullResUrl, !fullUrl.isEmpty else { return }
        if fullUrl.hasPrefix(AetherBlobRegistry.urlPrefix) {
          if let image = await loadSingleSource(fullUrl, decodePlaceholderOnSlowPath: false) {
            fullResImage = image
          }
          return
        }
        guard let url = ImageCache.source(for: fullUrl, scope: imageScope).resolved else { return }
        if let image = await Self.fetchImage(url: url) {
          fullResImage = image
        }
      }
      .onTapGesture {
        isZoomed = false
      }
    }
  }

  private func loadImage() async {
    InFlightImageLoads.shared.beginViewLoad()
    defer { InFlightImageLoads.shared.endViewLoad() }
    let requested = urlString
    // A new URL must not keep showing the previous URL's bitmap (or its failure) while it loads.
    if loadedUrl != requested {
      uiImage = nil
      fullResImage = nil
      loadFailed = false
    }

    if let primary = await loadSingleSource(requested, decodePlaceholderOnSlowPath: true) {
      if Task.isCancelled { return }
      let processed = await applyPostProcessor(primary)
      if Task.isCancelled { return }
      show(processed, for: requested)
      return
    }
    if Task.isCancelled { return }

    if let fallback = errorPlaceholder, !fallback.isEmpty, fallback != requested {
      if let fallbackImg = await loadSingleSource(fallback, decodePlaceholderOnSlowPath: false) {
        if Task.isCancelled { return }
        let processed = await applyPostProcessor(fallbackImg)
        if Task.isCancelled { return }
        show(processed, for: requested)
        return
      }
      if Task.isCancelled { return }
    }

    loadFailed = true
  }

  private func applyPostProcessor(_ image: PlatformImage) async -> PlatformImage {
    guard let rawProcessor = PlatformAdapters.shared.imagePostProcessor,
      !postProcessProps.isEmpty
    else {
      return image
    }
    nonisolated(unsafe) let processor = rawProcessor
    let props = postProcessProps
    let boxedInput = SendableImageBox(image: image)
    return await runDetachedImageLoad {
      guard let img = boxedInput.image else { return nil }
      return await processor.process(img, props: props)
    } ?? image
  }

  private func loadSingleSource(
    _ requested: String,
    decodePlaceholderOnSlowPath: Bool
  ) async -> PlatformImage? {
    if requested.isEmpty {
      return nil
    }

    if requested.hasPrefix(AetherBlobRegistry.urlPrefix) {
      guard let blobId = AetherBlobRegistry.extractBlobIdFromUrl(requested),
        let store = stateStore,
        let owner = blobOwner,
        owner.isTrusted && !owner.isMcpGuest
      else {
        return nil
      }
      return await runDetachedImageLoad {
        guard let handle = AetherBlobRegistry.shared.stat(store: store, blobId: blobId, owner: owner),
          AetherBlobRegistry.isSafeImageMime(handle.mimeType),
          let data = AetherBlobRegistry.shared.read(store: store, blobId: blobId, owner: owner)
        else {
          return nil
        }
        return ImageCache.decodeStrictRasterImage(from: data)
      }
    }

    if requested.hasPrefix("data:image") {
      return await runDetachedImageLoad {
        Self.decodeBlurBase64(requested)
      }
    }

    if ImageCache.isHostSource(requested) {
      let resolved = await ImageCache.loadHostSource(requested, scope: imageScope)
      if Task.isCancelled { return nil }
      if let image = resolved {
        return image
      }
      if !requested.hasPrefix("http://"), !requested.hasPrefix("https://"),
        !requested.hasPrefix("/")
      {
        return nil
      }
    }

    if requested.hasPrefix("asset://") {
      let assetName = String(requested.dropFirst("asset://".count)).trimmingCharacters(
        in: .whitespacesAndNewlines)
      let resolved = await runDetachedImageLoad {
        ImageCache.loadAsset(named: assetName)
      }
      if Task.isCancelled { return nil }
      return resolved
    }

    let (key, resolvedURL) = ImageCache.source(for: requested, scope: imageScope)
    let cacheKey = key as NSString
    if let cachedImage = ImageCache.memoryCache.object(forKey: cacheKey) {
      return cachedImage
    }

    // Relative paths (`/images/hero.png`, `/images/aetherux_logo_black.svg`) staged into the app
    // bundle resolve locally first when running in the host app, falling back to disk cache and the
    // remote server if the asset is not bundled.
    if requested.hasPrefix("/"), ImageCache.isHostKey(key) {
      let bundled = await runDetachedImageLoad {
        ImageCache.loadBundledRelativeImage(url: requested)
      }
      if Task.isCancelled { return nil }
      if let image = bundled {
        ImageCache.memoryCache.setObject(
          image, forKey: cacheKey, cost: ImageCache.pixelCost(for: image))
        return image
      }
    }

    if decodePlaceholderOnSlowPath {
      // Only the slow path (disk, then network) shows a placeholder, so decode it here rather than
      // in `body`, where the base64 decode would repeat on every evaluation.
      await preparePlaceholder()
      if Task.isCancelled { return nil }
    }

    let diskImage = await runDetachedImageLoad {
      ImageCache.loadFromDisk(url: key)
    }
    if Task.isCancelled { return nil }
    if let image = diskImage {
      ImageCache.memoryCache.setObject(
        image, forKey: cacheKey, cost: ImageCache.pixelCost(for: image))
      return image
    }

    guard let resolvedURL else {
      return nil
    }
    return await Self.fetchImage(
      url: resolvedURL, persistAs: key,
      priority: ImageFetchPriority.downloadPriority(fetchOptions.fetchPriority, lazy: loadsLazily),
      options: fetchOptions)
  }

  private func show(_ image: PlatformImage, for url: String) {
    uiImage = image
    loadedUrl = url
    loadFailed = false
  }

  /// Decodes `blurDataUrl` into `blurImage` unless it is already decoded for the same payload.
  /// Cache hits stay on the main actor; a miss decodes off it.
  private func preparePlaceholder() async {
    guard let blur = blurDataUrl, !blur.isEmpty else {
      blurImage = nil
      blurSource = nil
      return
    }
    if blurSource == blur, blurImage != nil { return }
    if let cached = ImageCache.blurPlaceholderCache.object(forKey: blur as NSString) {
      blurImage = cached
      blurSource = blur
      return
    }
    let decoded = await runDetachedImageLoad {
      Self.decodeBlurBase64(blur)
    }
    if Task.isCancelled { return }
    if let decoded = decoded {
      ImageCache.blurPlaceholderCache.setObject(decoded, forKey: blur as NSString)
    }
    blurImage = decoded
    blurSource = blur
  }

  /// Downloads and decodes `url` off the main actor, coalescing concurrent in-flight requests
  /// for the same URL. With `persistAs`, the decoded image is published to the memory cache
  /// under that key and the bytes are written to the disk cache in the background.
  ///
  /// Persisting and non-persisting fetches never share a task: a caller that asked for
  /// `persistAs` must not join a download that will skip the publish. A persisting task starts
  /// by re-checking the memory cache, because the caller's own memory miss happened before its
  /// disk read, and a download for the same key may have published and finished in between.
  ///
  /// `priority` applies to a download this call starts; a caller joining one in flight raises
  /// it to its own priority by awaiting it. A failed download or decode is recorded in
  /// `ImageCache.failedLoads` (under `persistAs`, else the URL) so prefetching skips the URL for
  /// a while; a success clears it.
  ///
  /// `options` shape the request (`imageRequest`): its `Referer`, its credentials and its
  /// `URLSessionTask.priority`. A download that asks for credentials never shares a task with one
  /// that does not.
  static func fetchImage(
    url: URL, persistAs cacheURL: String? = nil, priority: TaskPriority = .userInitiated,
    options: ImageFetchOptions = .default
  ) async -> PlatformImage? {
    let appBase = RuntimeEnv.shared.baseURL.absoluteString
    let wantsCredentials = ImageFetchPolicy.requestsCredentials(
      crossOriginMode: options.crossOriginMode, target: url.absoluteString, appBaseUrl: appBase)
    let scope = wantsCredentials ? "cred:" : ""
    let key = cacheURL.map { "\(scope)persist:\($0)" } ?? "\(scope)fetch:\(url.absoluteString)"
    let failureKey = cacheURL ?? url.absoluteString
    let task = InFlightImageLoads.shared.task(for: key) {
      Task.detached(priority: priority) { () -> SendableImageBox in
        defer { InFlightImageLoads.shared.finish(key) }
        if let cacheURL = cacheURL,
          let published = ImageCache.memoryCache.object(forKey: cacheURL as NSString)
        {
          return SendableImageBox(image: published)
        }
        let data: Data
        let response: URLResponse
        do {
          let (request, credentialHeaders) = await CachedImage.imageRequest(
            url: url, options: options, wantsCredentials: wantsCredentials)
          let delegate = ImageDownloadDelegate(
            priority: ImageFetchPriority.taskPriority(options.fetchPriority),
            credentialHeaders: credentialHeaders)
          (data, response) = try await ImageCache.session.data(for: request, delegate: delegate)
        } catch {
          let cancelled =
            error is CancellationError || (error as? URLError)?.code == .cancelled
          if !cancelled { ImageCache.failedLoads.record(failureKey) }
          ImageCache.logger.error(
            "CachedImage fetch failed for host \(url.host ?? "<none>", privacy: .private): \(error.localizedDescription, privacy: .public)"
          )
          return SendableImageBox(image: nil)
        }
        guard let image = ImageCache.decodeImage(from: data) else {
          ImageCache.failedLoads.record(failureKey)
          let status = (response as? HTTPURLResponse)?.statusCode ?? 0
          ImageCache.logger.error(
            "CachedImage could not decode image from host \(url.host ?? "<none>", privacy: .private) (HTTP \(status, privacy: .public), \(data.count) bytes)"
          )
          return SendableImageBox(image: nil)
        }
        ImageCache.failedLoads.clear(failureKey)
        if let cacheURL = cacheURL {
          // Publish to the memory cache before `finish` runs, so a loader for the same URL that
          // arrives after the in-flight entry is gone hits memory instead of the network. The
          // disk write (and the LRU sweep it may trigger) must not delay showing the image.
          ImageCache.memoryCache.setObject(
            image, forKey: cacheURL as NSString, cost: ImageCache.pixelCost(for: image))
          ImageCache.persistInBackground(url: cacheURL, data: data)
        }
        return SendableImageBox(image: image)
      }
    }
    return await task.value.image
  }

  /// The request that downloads the image at `url` as `options` ask: the `Referer` its referrer
  /// policy allows for the route it is shown on, and, when `wantsCredentials`, the credentials
  /// `Auth`'s attachment rule allows (with their header names, so a redirect can drop them).
  nonisolated static func imageRequest(
    url: URL, options: ImageFetchOptions, wantsCredentials: Bool
  ) async -> (URLRequest, [String]) {
    var request = URLRequest(url: url)
    let route = options.trust.currentRoute
    let source =
      route.isEmpty ? nil : RuntimeEnv.shared.resolveRoute(route)?.absoluteString
    if let referrer = ReferrerPolicies.referrer(
      policy: options.referrerPolicy, source: source, target: url.absoluteString)
    {
      request.setValue(referrer, forHTTPHeaderField: "Referer")
    }
    guard wantsCredentials,
      let attached = await Auth.shared.attach(.resource, url: url, trust: options.trust)
    else { return (request, []) }
    return (
      Auth.authorized(request, attached.credential), Array(attached.credential.headers.keys)
    )
  }

  /// Decodes a `data:` URL or bare base64 payload. Runs off the main actor; see `preparePlaceholder`.
  nonisolated private static func decodeBlurBase64(_ base64Str: String) -> PlatformImage? {
    let clean = base64Str.components(separatedBy: ",").last ?? base64Str
    guard let data = Data(base64Encoded: clean) else { return nil }
    return PlatformImage(data: data)
  }
}

/// Unconditionally `Sendable` wrapper around `PlatformImage?` so `Task.detached` image
/// decodes compile without availability warnings on macOS < 14 (where `NSImage: Sendable` was first
/// annotated in the SDK).
internal struct SendableImageBox: @unchecked Sendable {
  let image: PlatformImage?
}

private func runDetachedImageLoad(
  priority: TaskPriority = .userInitiated,
  _ operation: @Sendable @escaping () async -> PlatformImage?
) async -> PlatformImage? {
  await Task.detached(priority: priority) {
    SendableImageBox(image: await operation())
  }.value.image
}

/// In-flight image downloads keyed by cache key, so several `CachedImage`s showing one URL
/// share a single request. Lives at file scope rather than as `static` members of the view:
/// `View` is main-actor-isolated, so its statics are too, and the detached download task could
/// not legally touch them. The lock is the synchronisation; there is no actor involved.
internal final class InFlightImageLoads: @unchecked Sendable {
  static let shared = InFlightImageLoads()

  private let lock = NSLock()
  private var tasks: [String: Task<SendableImageBox, Never>] = [:]
  private var activeViewLoads: Int = 0

  var hasActiveLoads: Bool {
    lock.lock()
    defer { lock.unlock() }
    return !tasks.isEmpty || activeViewLoads > 0
  }

  func beginViewLoad() {
    lock.lock()
    activeViewLoads += 1
    lock.unlock()
  }

  func endViewLoad() {
    lock.lock()
    activeViewLoads = max(0, activeViewLoads - 1)
    lock.unlock()
  }

  /// Returns the task already loading `key`, or registers the task `start` creates and returns
  /// it. `start` runs under the lock, so the new task is registered before it can `finish`.
  func task(
    for key: String, orStart start: () -> Task<SendableImageBox, Never>
  ) -> Task<SendableImageBox, Never> {
    lock.lock()
    defer { lock.unlock() }
    if let existing = tasks[key] { return existing }
    let task = start()
    tasks[key] = task
    return task
  }

  func finish(_ key: String) {
    lock.lock()
    tasks.removeValue(forKey: key)
    lock.unlock()
  }
}

/// The image's accessibility: one element named by its alt text, or hidden when it has none.
struct ImageAltModifier: ViewModifier {
  let altText: String?

  @ViewBuilder
  func body(content: Content) -> some View {
    if let alt = altText, !alt.isEmpty {
      content
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(alt)
        .accessibilityAddTraits(.isImage)
    } else {
      content.accessibilityHidden(true)
    }
  }
}

/// Sizes an `object-fit: cover` (`ContentMode.fill`) image box to the proposed container bounds and
/// places the aspect-filled image centered inside those bounds (so `.clipped()` trims overflow
/// without expanding the outer layout box).
struct ImageObjectFitLayout: Layout {
  let intrinsicSize: CGSize
  let aspectRatio: CGFloat?

  private var resolvedRatio: CGFloat {
    if let ar = aspectRatio, ar > 0, ar.isFinite {
      return ar
    }
    if intrinsicSize.width > 0 && intrinsicSize.height > 0 {
      return intrinsicSize.width / intrinsicSize.height
    }
    return 1.0
  }

  func sizeThatFits(
    proposal: ProposedViewSize,
    subviews: Subviews,
    cache: inout ()
  ) -> CGSize {
    let ratio = resolvedRatio
    let pw = proposal.width.flatMap { $0.isFinite && $0 > 0 ? $0 : nil }
    let ph = proposal.height.flatMap { $0.isFinite && $0 > 0 ? $0 : nil }
    if let pw, let ph {
      return CGSize(width: pw, height: ph)
    }
    if let pw {
      return CGSize(width: pw, height: pw / ratio)
    }
    if let ph {
      return CGSize(width: ph * ratio, height: ph)
    }
    return intrinsicSize.width > 0 && intrinsicSize.height > 0
      ? intrinsicSize : (subviews.first?.sizeThatFits(proposal) ?? .zero)
  }

  func placeSubviews(
    in bounds: CGRect,
    proposal: ProposedViewSize,
    subviews: Subviews,
    cache: inout ()
  ) {
    guard let child = subviews.first else { return }
    let targetW =
      (proposal.width.flatMap { $0.isFinite && $0 > bounds.width ? $0 : nil }) ?? bounds.width
    let targetH =
      (proposal.height.flatMap { $0.isFinite && $0 > bounds.height ? $0 : nil }) ?? bounds.height
    let ratio = resolvedRatio
    guard targetW > 0, targetH > 0, ratio > 0 else {
      child.place(
        at: bounds.origin,
        anchor: .topLeading,
        proposal: ProposedViewSize(width: targetW, height: targetH)
      )
      return
    }
    let fillW = max(targetW, targetH * ratio)
    let fillH = max(targetH, targetW / ratio)
    let center = CGPoint(x: bounds.minX + targetW * 0.5, y: bounds.minY + targetH * 0.5)
    child.place(
      at: center,
      anchor: .center,
      proposal: ProposedViewSize(width: fillW, height: fillH)
    )
  }
}
