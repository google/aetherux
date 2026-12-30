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
import aether_client_core_shared
import os

#if canImport(UIKit)
  import UIKit
#endif

let shareMaxFilesTrusted = 16
let shareMaxFilesUntrusted = 4
let shareMaxBytesTrusted = 50 * 1024 * 1024
let shareMaxBytesUntrusted = 4 * 1024 * 1024
private let shareCacheMaxAgeSeconds: TimeInterval = 3600
private let shareCacheMaxBytes = 50 * 1024 * 1024

private struct ShareFileTooLargeError: Error {}

private func fetchBytesCapped(
  session: URLSession,
  request: URLRequest,
  maxBytes: Int
) async throws -> (Data, URLResponse) {
  let (bytes, response) = try await session.bytes(for: request)
  if let http = response as? HTTPURLResponse {
    if !(200..<300).contains(http.statusCode) {
      bytes.task.cancel()
      return (Data(), response)
    }
    if http.expectedContentLength > Int64(maxBytes) {
      bytes.task.cancel()
      throw ShareFileTooLargeError()
    }
  }
  var out = Data()
  if let http = response as? HTTPURLResponse,
    http.expectedContentLength > 0,
    http.expectedContentLength <= Int64(min(maxBytes, 4 * 1024 * 1024))
  {
    out.reserveCapacity(Int(http.expectedContentLength))
  }
  for try await byte in bytes {
    if out.count >= maxBytes {
      bytes.task.cancel()
      throw ShareFileTooLargeError()
    }
    out.append(byte)
  }
  return (out, response)
}

private let shareMimeExtensions: [String: String] = [
  "image/png": ".png",
  "image/jpeg": ".jpg",
  "image/jpg": ".jpg",
  "image/gif": ".gif",
  "image/webp": ".webp",
  "image/avif": ".avif",
  "image/svg+xml": ".svg",
  "image/heic": ".heic",
  "application/pdf": ".pdf",
  "text/csv": ".csv",
  "text/plain": ".txt",
  "application/json": ".json",
  "text/html": ".html",
  "audio/mpeg": ".mp3",
  "video/mp4": ".mp4",
  "application/zip": ".zip",
]

struct ResolvedShareFileSpec: Sendable {
  let filename: String
  let mimeType: String
  let dataBytes: Data
  let dataString: String
  let url: String
  let blobID: String

  init(
    filename: String,
    mimeType: String,
    dataBytes: Data,
    dataString: String,
    url: String,
    blobID: String = ""
  ) {
    self.filename = filename
    self.mimeType = mimeType
    self.dataBytes = dataBytes
    self.dataString = dataString
    self.url = url
    self.blobID = blobID
  }
}

/// Sanitizes an author-provided filename to a safe basename without path traversal or unsafe
/// characters, inferring an extension from `mimeType` when missing and deduplicating within `used`.
func sanitizeShareFilename(
  _ raw: String, mimeType: String, used: inout Set<String>
) -> String {
  let segments = raw.split(whereSeparator: { $0 == "/" || $0 == "\\" }).filter { !$0.isEmpty }
  var base = segments.last.map(String.init) ?? ""
  let disallowed = CharacterSet(charactersIn: ":*?\"<>|")
  base = String(
    base.unicodeScalars.filter { scalar in
      scalar.value >= 0x20 && scalar.value != 0x7F && !disallowed.contains(scalar)
    })
  let trimChars = CharacterSet.whitespacesAndNewlines.union(CharacterSet(charactersIn: "."))
  base = base.trimmingCharacters(in: trimChars)

  let normMime = mimeType.split(separator: ";", maxSplits: 1).first
    .map { $0.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() } ?? ""
  let ext = shareMimeExtensions[normMime] ?? ""
  if base.isEmpty {
    base = "file\(ext)"
  } else if !base.contains("."), !ext.isEmpty {
    base += ext
  }
  if base.count > 120 {
    if let dot = base.lastIndex(of: "."), base.distance(from: dot, to: base.endIndex) <= 12 {
      let suffix = String(base[dot...])
      base = String(base.prefix(120 - suffix.count)) + suffix
    } else {
      base = String(base.prefix(120))
    }
  }
  var candidate = base
  var n = 2
  while !used.insert(candidate.lowercased()).inserted {
    if let dot = base.lastIndex(of: ".") {
      candidate = "\(base[..<dot])_\(n)\(base[dot...])"
    } else {
      candidate = "\(base)_\(n)"
    }
    n += 1
  }
  return candidate
}

private func decodeBase64Flexible(_ raw: String) -> Data? {
  var cleaned = ""
  cleaned.reserveCapacity(raw.count)
  for ch in raw {
    if ch.isWhitespace { continue }
    switch ch {
    case "-": cleaned.append("+")
    case "_": cleaned.append("/")
    default: cleaned.append(ch)
    }
  }
  if cleaned.isEmpty { return Data() }
  if cleaned.count % 4 == 1 { return nil }
  let rem = cleaned.count % 4
  if rem == 2 { cleaned += "==" } else if rem == 3 { cleaned += "=" }
  return Data(base64Encoded: cleaned)
}

/// Decodes a `data:` URL or standard/URL-safe base64 string into `(bytes, inferredMime)`.
func decodeShareDataString(_ raw: String, maxBytes: Int) -> (Data, String?)? {
  let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
  guard !trimmed.isEmpty else { return nil }
  if trimmed.utf8.count > maxBytes * 2 + 256 { return nil }

  let decoded: Data
  var inferredMime: String? = nil
  if trimmed.count >= 5, trimmed.prefix(5).lowercased() == "data:" {
    guard let comma = trimmed.firstIndex(of: ",") else { return nil }
    let metaStart = trimmed.index(trimmed.startIndex, offsetBy: 5)
    let meta = trimmed[metaStart..<comma]
    let payload = String(trimmed[trimmed.index(after: comma)...])
    var isBase64 = false
    for (idx, part) in meta.split(separator: ";").enumerated() {
      let p = part.trimmingCharacters(in: .whitespaces)
      if idx == 0, p.contains("/") {
        inferredMime = p
      } else if p.lowercased() == "base64" {
        isBase64 = true
      }
    }
    if isBase64 {
      guard let bytes = decodeBase64Flexible(payload) else { return nil }
      decoded = bytes
    } else {
      let unescaped = payload.removingPercentEncoding ?? payload
      decoded = Data(unescaped.utf8)
    }
  } else {
    guard let bytes = decodeBase64Flexible(trimmed) else { return nil }
    decoded = bytes
  }
  guard decoded.count <= maxBytes else { return nil }
  return (decoded, inferredMime)
}

private func hasDisallowedShareScheme(_ rawUrl: String) -> Bool {
  let trimmed = rawUrl.trimmingCharacters(in: .whitespacesAndNewlines)
  guard let colon = trimmed.firstIndex(of: ":"), colon > trimmed.startIndex else {
    return false
  }
  let scheme = String(trimmed[..<colon])
  guard let first = scheme.first, first.isLetter else { return false }
  let validScheme = scheme.allSatisfy { $0.isLetter || $0.isNumber || "+.-".contains($0) }
  guard validScheme else { return false }
  let lower = scheme.lowercased()
  return lower != "http" && lower != "https"
}

func validatedShareWebURL(_ rawUrl: String) -> URL? {
  let trimmed = rawUrl.trimmingCharacters(in: .whitespacesAndNewlines)
  guard !trimmed.isEmpty else { return nil }
  if hasDisallowedShareScheme(trimmed) {
    RuntimeEnv.shared.logger.warning(
      "[Aether Security] Blocked share URL with disallowed scheme")
    return nil
  }
  guard let url = URL(string: trimmed),
    let scheme = url.scheme?.lowercased()
  else {
    return nil
  }
  guard scheme == "http" || scheme == "https" else {
    RuntimeEnv.shared.logger.warning(
      "[Aether Security] Blocked share URL with disallowed scheme")
    return nil
  }
  return url
}

private func fetchShareFileBytes(
  rawUrl: String,
  maxBytes: Int,
  trust: RouteTrust,
  stateStore: StateStore
) async -> (Data, String?)? {
  let trimmed = rawUrl.trimmingCharacters(in: .whitespacesAndNewlines)
  guard !trimmed.isEmpty else { return nil }
  if trimmed.count >= 5, trimmed.prefix(5).lowercased() == "data:" {
    return decodeShareDataString(trimmed, maxBytes: maxBytes)
  }
  if hasDisallowedShareScheme(trimmed) {
    RuntimeEnv.shared.logger.warning("[Aether Security] Blocked share file URL with disallowed scheme")
    return nil
  }

  let isMcpGuest = McpAppGuestRegistry.shared.isGuest(stateStore)
  guard
    let url = isMcpGuest
      ? McpAppGuestRegistry.shared.resolveUrl(trimmed, for: stateStore)
      : RuntimeEnv.shared.resolve(trimmed)
  else {
    return nil
  }

  if isMcpGuest {
    guard stateStore.mcpAppIsConnectAllowed(url: url.absoluteString) else {
      RuntimeEnv.shared.logger.warning(
        "[Aether Security] MCP App guest blocked from sharing file outside connectDomains")
      return nil
    }
  } else if !trust.isTrusted && !isRpcAllowed(endpoint: trimmed, allowedRpc: trust.allowedRpc) {
    RuntimeEnv.shared.logger.warning(
      "[Aether Security] Untrusted route blocked from fetching share file URL")
    return nil
  }

  if (!trust.isTrusted || isMcpGuest), url.scheme?.lowercased() != "https",
    !RuntimeEnv.shared.isDevMode
  {
    RuntimeEnv.shared.logger.warning(
      "[Aether Security] Untrusted route blocked from plain-http share file fetch")
    return nil
  }

  var request = URLRequest(url: url)
  request.httpMethod = "GET"
  request.timeoutInterval = 10
  request.setValue("*/*", forHTTPHeaderField: "Accept")
  if !trust.isTrusted || isMcpGuest || trust.sessionOrigin != nil {
    request.cachePolicy = .reloadIgnoringLocalCacheData
  }

  do {
    let data: Data
    let response: URLResponse
    if isMcpGuest || !trust.isTrusted {
      // Cookieless + redirect-blocking (`ScriptFetchRedirectGuard`) so neither MCP App guests nor
      // untrusted routes can bypass connectDomains/allowedRpc via HTTP 3xx redirects or attach
      // host credentials/cookies. Respect the test seam when installed.
      let session =
        urlSessionForServerActions !== URLSession.shared
        ? urlSessionForServerActions
        : mcpGuestUrlSession
      (data, response) = try await fetchBytesCapped(
        session: session, request: request, maxBytes: maxBytes)
    } else {
      let session = serverActionSession(trust: trust, isMcpGuest: false)
      (data, response) = try await Auth.shared.data(
        for: request, kind: .resource, trust: trust
      ) { try await fetchBytesCapped(session: session, request: $0, maxBytes: maxBytes) }
    }
    guard let http = response as? HTTPURLResponse, (200..<300).contains(http.statusCode) else {
      return nil
    }
    guard data.count <= maxBytes else { return nil }
    let mime = http.value(forHTTPHeaderField: "Content-Type")?
      .split(separator: ";", maxSplits: 1).first?
      .trimmingCharacters(in: .whitespacesAndNewlines)
    return (data, mime?.isEmpty == true ? nil : mime)
  } catch {
    RuntimeEnv.shared.logger.warning(
      "[Aether Share] Failed to fetch file URL: \(String(describing: error), privacy: .public)")
    return nil
  }
}

private func directorySizeBytes(_ dir: URL) -> Int {
  let fm = FileManager.default
  guard
    let enumerator = fm.enumerator(
      at: dir, includingPropertiesForKeys: [.isRegularFileKey, .fileSizeKey],
      options: [.skipsHiddenFiles])
  else {
    return (try? dir.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0
  }
  var total = 0
  for case let fileURL as URL in enumerator {
    if let vals = try? fileURL.resourceValues(forKeys: [.isRegularFileKey, .fileSizeKey]),
      vals.isRegularFile == true
    {
      total += vals.fileSize ?? 0
    }
  }
  return total
}

private func cleanupShareTempDirectory(_ root: URL) {
  let fm = FileManager.default
  guard
    let entries = try? fm.contentsOfDirectory(
      at: root, includingPropertiesForKeys: [.contentModificationDateKey],
      options: [.skipsHiddenFiles])
  else { return }
  let cutoff = Date().addingTimeInterval(-shareCacheMaxAgeSeconds)
  var surviving: [(url: URL, modified: Date, size: Int)] = []
  var totalBytes = 0
  for entry in entries {
    let vals = try? entry.resourceValues(forKeys: [.contentModificationDateKey])
    let modified = vals?.contentModificationDate ?? Date.distantPast
    if modified < cutoff {
      try? fm.removeItem(at: entry)
    } else {
      let size = directorySizeBytes(entry)
      surviving.append((entry, modified, size))
      totalBytes += size
    }
  }
  if totalBytes > shareCacheMaxBytes {
    surviving.sort { $0.modified < $1.modified }
    for item in surviving {
      if totalBytes <= shareCacheMaxBytes { break }
      try? fm.removeItem(at: item.url)
      totalBytes -= item.size
    }
  }
}

func dispatchShareFiles(
  title: String,
  text: String,
  urlStr: String,
  dialogTitle: String,
  specs: [ResolvedShareFileSpec],
  trust: RouteTrust,
  stateStore: StateStore
) {
  let isMcpGuest = McpAppGuestRegistry.shared.isGuest(stateStore)
  let maxFiles = (trust.isTrusted && !isMcpGuest) ? shareMaxFilesTrusted : shareMaxFilesUntrusted
  let maxTotalBytes =
    (trust.isTrusted && !isMcpGuest) ? shareMaxBytesTrusted : shareMaxBytesUntrusted

  Task.detached(priority: .userInitiated) {
    let fm = FileManager.default
    let cacheRoot = fm.temporaryDirectory.appendingPathComponent("aether_share", isDirectory: true)
    try? fm.createDirectory(at: cacheRoot, withIntermediateDirectories: true)
    cleanupShareTempDirectory(cacheRoot)

    let runDir = cacheRoot.appendingPathComponent(UUID().uuidString, isDirectory: true)
    var usedNames = Set<String>()
    var totalBytes = 0
    var items: [Any] = []
    var createdDir = false

    for spec in specs.prefix(maxFiles) {
      let remaining = maxTotalBytes - totalBytes
      if remaining <= 0 { break }

      let payload: (Data, String?)?
      if !spec.blobID.isEmpty {
        guard trust.isTrusted && !isMcpGuest else { continue }
        let owner = BlobOwner(
          isTrusted: trust.isTrusted, isMcpGuest: isMcpGuest, sessionOrigin: trust.sessionOrigin)
        guard
          let handle = AetherBlobRegistry.shared.stat(
            store: stateStore, blobId: spec.blobID, owner: owner),
          handle.byteLength <= Int64(remaining)
        else { continue }
        let mimeType =
          spec.mimeType.isEmpty
          ? (handle.mimeType.isEmpty ? "application/octet-stream" : handle.mimeType)
          : spec.mimeType
        let safeName = sanitizeShareFilename(
          spec.filename.isEmpty ? handle.name : spec.filename, mimeType: mimeType, used: &usedNames)
        if !createdDir {
          try? fm.createDirectory(at: runDir, withIntermediateDirectories: true)
          createdDir = true
        }
        let outURL = runDir.appendingPathComponent(safeName)
        do {
          if let srcURL = AetherBlobRegistry.shared.backingFileURL(
            store: stateStore, blobId: spec.blobID, owner: owner)
          {
            try fm.copyItem(at: srcURL, to: outURL)
          } else if let data = AetherBlobRegistry.shared.read(
            store: stateStore, blobId: spec.blobID, owner: owner),
            data.count <= remaining
          {
            try data.write(to: outURL, options: .atomic)
          } else {
            continue
          }
          totalBytes += Int(handle.byteLength)
          items.append(outURL)
        } catch {
          try? fm.removeItem(at: outURL)
        }
        continue
      }
      if !spec.dataBytes.isEmpty {
        payload = spec.dataBytes.count <= remaining ? (spec.dataBytes, nil) : nil
      } else if !spec.dataString.isEmpty {
        payload = decodeShareDataString(spec.dataString, maxBytes: remaining)
      } else if !spec.url.isEmpty {
        payload = await fetchShareFileBytes(
          rawUrl: spec.url, maxBytes: remaining, trust: trust, stateStore: stateStore)
      } else {
        payload = nil
      }
      guard let (bytes, inferredMime) = payload else { continue }
      let mimeType = spec.mimeType.isEmpty ? (inferredMime ?? "application/octet-stream") : spec.mimeType
      let safeName = sanitizeShareFilename(spec.filename, mimeType: mimeType, used: &usedNames)
      if !createdDir {
        try? fm.createDirectory(at: runDir, withIntermediateDirectories: true)
        createdDir = true
      }
      let fileURL = runDir.appendingPathComponent(safeName)
      do {
        try bytes.write(to: fileURL, options: .atomic)
        totalBytes += bytes.count
        let normMime = mimeType.split(separator: ";", maxSplits: 1).first?
          .trimmingCharacters(in: .whitespacesAndNewlines).lowercased() ?? ""
        #if canImport(UIKit)
          if normMime.hasPrefix("image/"), normMime != "image/svg+xml",
            let image = UIImage(data: bytes)
          {
            items.append(ShareImageItemSource(image: image, fileURL: fileURL, filename: safeName))
          } else {
            items.append(fileURL)
          }
        #else
          items.append(fileURL)
        #endif
      } catch {
        RuntimeEnv.shared.logger.warning(
          "[Aether Share] Failed to write temp file: \(String(describing: error), privacy: .public)")
      }
    }

    if !text.isEmpty { items.append(text) }
    if let url = validatedShareWebURL(urlStr) { items.append(url) }
    if items.isEmpty {
      if createdDir { try? fm.removeItem(at: runDir) }
      return
    }
    CanvasPresenter.presentShareSheet(
      items: items,
      subject: title,
      dialogTitle: dialogTitle,
      cleanupDirectory: createdDir ? runDir : nil
    )
  }
}
