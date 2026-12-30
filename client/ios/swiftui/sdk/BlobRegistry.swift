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

/// Lightweight metadata returned to Boa scripts for a host-owned binary blob.
public struct BlobHandle: Equatable, Hashable, Sendable {
  public let blobId: String
  public let mimeType: String
  public let byteLength: Int64
  public let name: String

  public init(blobId: String, mimeType: String, byteLength: Int64, name: String = "") {
    self.blobId = blobId
    self.mimeType = mimeType
    self.byteLength = byteLength
    self.name = name
  }
}

/// Ownership attributes scoping a blob inside a `StateStore`.
public struct BlobOwner: Equatable, Hashable, Sendable {
  public let isTrusted: Bool
  public let isMcpGuest: Bool
  public let sessionOrigin: String?

  public init(isTrusted: Bool = true, isMcpGuest: Bool = false, sessionOrigin: String? = nil) {
    self.isTrusted = isTrusted
    self.isMcpGuest = isMcpGuest
    self.sessionOrigin = sessionOrigin
  }
}

/// Errors thrown by `AetherBlobRegistry` and blob request-body preparation.
public enum BlobRegistryError: LocalizedError, Sendable {
  case budgetExceeded(String)
  case invalidArgument(String)
  case ioFailed(String)

  public var errorDescription: String? {
    switch self {
    case .budgetExceeded(let msg): return msg
    case .invalidArgument(let msg): return msg
    case .ioFailed(let msg): return msg
    }
  }
}

/// Session-scoped registry of opaque binary blobs keyed weakly by owning `StateStore`.
///
/// Small blobs (`<= 512 KiB`) stay in memory; larger blobs spill to private temp files under
/// `temporaryDirectory/aether_blobs/`. All entries and temp files are removed on `release`,
/// `releaseAll(for:)` (called from `RouteTrustRegistry.shared.unregister(_:)`), and on bucket
/// deallocation.
public final class AetherBlobRegistry: @unchecked Sendable {
  public static let shared = AetherBlobRegistry()

  public static let defaultMaxStoreBytes: Int64 = 128 * 1024 * 1024
  public static let maxBlobCount: Int = 512
  public static let defaultFetchMaxBytes: Int64 = 32 * 1024 * 1024
  public static let tempFileThresholdBytes: Int = 512 * 1024
  public static let maxMimeBytes: Int = 256
  public static let maxNameBytes: Int = 255
  public static let maxMultipartParts: Int = 64
  public static let maxMultipartNameBytes: Int = 256
  public static let maxSubstitutions: Int = 16
  public static let maxSubKeyBytes: Int = 128
  public static let maxSubOccurrences: Int = 64
  public static let maxExpandedBodyBytes: Int64 = 128 * 1024 * 1024
  public static let urlPrefix: String = "aether-blob://"

  private static let base64ChunkBytes: Int = 48 * 1024  // divisible by 3
  private static let safeImageMimes: Set<String> = [
    "image/png", "image/jpeg", "image/jpg", "image/gif", "image/webp", "image/avif",
  ]

  private let lock = NSLock()
  private let buckets = NSMapTable<StateStore, StoreBucket>.weakToStrongObjects()

  private struct BlobEntry: Sendable {
    let handle: BlobHandle
    let owner: BlobOwner
    let data: Data?
    let fileURL: URL?
  }

  private final class StoreBucket {
    var maxBytes: Int64 = AetherBlobRegistry.defaultMaxStoreBytes
    var totalBytes: Int64 = 0
    var entries: [String: BlobEntry] = [:]

    deinit {
      for entry in entries.values {
        if let url = entry.fileURL {
          try? FileManager.default.removeItem(at: url)
        }
      }
    }
  }

  private init() {}

  /// Configures the maximum total bytes retained for `store` (default 128 MiB).
  public func setMaxStoreBytes(for store: StateStore, maxBytes: Int64) {
    let clamped = Swift.max(0, maxBytes)
    lock.lock()
    let box = buckets.object(forKey: store) ?? StoreBucket()
    box.maxBytes = clamped
    buckets.setObject(box, forKey: store)
    lock.unlock()
  }

  /// Returns the remaining byte budget for `store`.
  public func remainingBytes(for store: StateStore) -> Int64 {
    lock.lock()
    defer { lock.unlock() }
    guard let box = buckets.object(forKey: store) else { return Self.defaultMaxStoreBytes }
    return Swift.max(0, box.maxBytes - box.totalBytes)
  }

  /// Validates canonical `blob_<lowercase-uuid>` syntax before lookup.
  public static func isValidBlobId(_ id: String) -> Bool {
    let bytes = Array(id.utf8)
    guard bytes.count == 41 else { return false }
    let prefix: [UInt8] = [0x62, 0x6C, 0x6F, 0x62, 0x5F]  // "blob_"
    for i in 0..<5 {
      if bytes[i] != prefix[i] { return false }
    }
    for i in 0..<36 {
      let b = bytes[i + 5]
      if i == 8 || i == 13 || i == 18 || i == 23 {
        if b != 0x2D { return false }
      } else {
        let isHex = (b >= 0x30 && b <= 0x39) || (b >= 0x61 && b <= 0x66)
        if !isHex { return false }
      }
    }
    return true
  }

  internal static func extractBlobIdFromUrl(_ url: String) -> String? {
    guard url.hasPrefix(urlPrefix) else { return nil }
    let id = String(url.dropFirst(urlPrefix.count))
    return isValidBlobId(id) ? id : nil
  }

  internal static func isSafeImageMime(_ mimeType: String) -> Bool {
    safeImageMimes.contains(mimeType.trimmingCharacters(in: .whitespacesAndNewlines).lowercased())
  }

  internal static func sanitizeMimeType(_ raw: String?) -> String {
    guard let raw, !raw.isEmpty else { return "application/octet-stream" }
    let base =
      raw.split(separator: ";", maxSplits: 1).first
      .map { $0.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() } ?? ""
    guard !base.isEmpty, base.utf8.count <= maxMimeBytes else {
      return "application/octet-stream"
    }
    let parts = base.split(separator: "/", omittingEmptySubsequences: false)
    guard parts.count == 2, !parts[0].isEmpty, !parts[1].isEmpty else {
      return "application/octet-stream"
    }
    for b in base.utf8 {
      let ok =
        (b >= 0x61 && b <= 0x7A)
        || (b >= 0x30 && b <= 0x39)
        || b == 0x2F || b == 0x2D || b == 0x2E || b == 0x2B || b == 0x5F
      if !ok { return "application/octet-stream" }
    }
    return base
  }

  internal static func sanitizeName(_ raw: String?) -> String {
    guard let raw, !raw.isEmpty else { return "" }
    var out = ""
    var utf8Len = 0
    var lastDot = false
    for scalar in raw.unicodeScalars {
      let v = scalar.value
      if v <= 0x1F || v == 0x7F || v == 0x2F || v == 0x5C || v == 0x22 {
        lastDot = false
        continue
      }
      if v == 0x2E && lastDot { continue }
      let sLen = scalar.utf8.count
      if utf8Len + sLen > maxNameBytes { break }
      out.unicodeScalars.append(scalar)
      utf8Len += sLen
      lastDot = (v == 0x2E)
    }
    return out.trimmingCharacters(in: CharacterSet(charactersIn: "."))
      .trimmingCharacters(in: .whitespacesAndNewlines)
  }

  internal static func isValidMultipartName(_ raw: String) -> Bool {
    let bytes = raw.utf8
    guard !bytes.isEmpty, bytes.count <= maxMultipartNameBytes else { return false }
    return bytes.allSatisfy { $0 >= 0x20 && $0 <= 0x7E && $0 != 0x22 && $0 != 0x5C }
  }

  internal static func generateMultipartBoundary() -> String {
    var rng = SystemRandomNumberGenerator()
    var out = "----AetherBlob"
    let hex: [Character] = Array("0123456789abcdef")
    for _ in 0..<4 {
      var val = rng.next() as UInt32
      for _ in 0..<8 {
        out.append(hex[Int(val & 0xF)])
        val >>= 4
      }
    }
    return out
  }

  internal static func guessMimeFromName(_ name: String) -> String {
    let ext = (name as NSString).pathExtension.lowercased()
    switch ext {
    case "png": return "image/png"
    case "jpg", "jpeg": return "image/jpeg"
    case "gif": return "image/gif"
    case "webp": return "image/webp"
    case "avif": return "image/avif"
    case "svg": return "image/svg+xml"
    case "pdf": return "application/pdf"
    case "json": return "application/json"
    case "txt", "md", "csv": return "text/plain"
    case "glb": return "model/gltf-binary"
    case "gltf": return "model/gltf+json"
    case "mp3": return "audio/mpeg"
    case "wav": return "audio/wav"
    case "mp4": return "video/mp4"
    default: return "application/octet-stream"
    }
  }

  internal static func createTempFileURL(subdirectory: String = "aether_blobs", name: String? = nil)
    throws -> URL
  {
    let fm = FileManager.default
    let dir = fm.temporaryDirectory.appendingPathComponent(subdirectory, isDirectory: true)
    if !fm.fileExists(atPath: dir.path) {
      try fm.createDirectory(at: dir, withIntermediateDirectories: true)
    }
    let fileName = name ?? "\(UUID().uuidString.lowercased()).bin"
    return dir.appendingPathComponent(fileName)
  }

  /// Registers raw `Data` for `store` and returns its opaque `BlobHandle`.
  @discardableResult
  public func register(
    store: StateStore,
    data: Data,
    mimeType: String = "application/octet-stream",
    name: String = "",
    owner: BlobOwner = BlobOwner()
  ) throws -> BlobHandle {
    let blobId = "blob_\(UUID().uuidString.lowercased())"
    let cleanMime = Self.sanitizeMimeType(mimeType)
    let cleanName = Self.sanitizeName(name)
    let size = Int64(data.count)
    try preflightBudget(store: store, additionalBytes: size)

    var fileURL: URL? = nil
    var memData: Data? = nil
    if data.count > Self.tempFileThresholdBytes {
      let url = try Self.createTempFileURL(name: "\(blobId).bin")
      do {
        try data.write(to: url, options: .atomic)
      } catch {
        try? FileManager.default.removeItem(at: url)
        throw BlobRegistryError.ioFailed("Failed to write blob temp file")
      }
      fileURL = url
    } else {
      memData = data
    }
    let handle = BlobHandle(blobId: blobId, mimeType: cleanMime, byteLength: size, name: cleanName)
    return try commit(
      store: store, entry: BlobEntry(handle: handle, owner: owner, data: memData, fileURL: fileURL))
  }

  /// Copies `url` (must be a readable `file://` URL) into `store`'s blob registry within budget.
  @discardableResult
  public func registerFile(
    store: StateStore,
    url: URL,
    mimeType: String = "application/octet-stream",
    name: String? = nil,
    owner: BlobOwner = BlobOwner()
  ) throws -> BlobHandle {
    guard url.isFileURL else {
      throw BlobRegistryError.invalidArgument("Unsupported picked file URI scheme")
    }
    let effectiveName = name ?? url.lastPathComponent
    let resolvedMime =
      (mimeType.isEmpty || mimeType == "application/octet-stream")
      ? Self.guessMimeFromName(effectiveName) : mimeType
    let maxAllowed = remainingBytes(for: store)
    let blobId = "blob_\(UUID().uuidString.lowercased())"
    let fh: FileHandle
    do {
      fh = try FileHandle(forReadingFrom: url)
    } catch {
      throw BlobRegistryError.ioFailed("Unable to open file")
    }
    defer { try? fh.close() }

    var mem = Data()
    var usingFile = false
    var tempURL: URL? = nil
    var outHandle: FileHandle? = nil
    var total: Int64 = 0
    do {
      while let chunk = try fh.read(upToCount: 32 * 1024), !chunk.isEmpty {
        total += Int64(chunk.count)
        if total > maxAllowed {
          throw BlobRegistryError.budgetExceeded("Blob exceeds session budget")
        }
        if !usingFile {
          if mem.count + chunk.count > Self.tempFileThresholdBytes {
            let dst = try Self.createTempFileURL(name: "\(blobId).bin")
            FileManager.default.createFile(atPath: dst.path, contents: nil)
            let oh = try FileHandle(forWritingTo: dst)
            try oh.write(contentsOf: mem)
            try oh.write(contentsOf: chunk)
            mem.removeAll(keepingCapacity: false)
            tempURL = dst
            outHandle = oh
            usingFile = true
          } else {
            mem.append(chunk)
          }
        } else {
          try outHandle?.write(contentsOf: chunk)
        }
      }
      try outHandle?.close()
      outHandle = nil
    } catch {
      try? outHandle?.close()
      if let dst = tempURL { try? FileManager.default.removeItem(at: dst) }
      if let be = error as? BlobRegistryError { throw be }
      throw BlobRegistryError.ioFailed("Failed to read file")
    }
    let handle = BlobHandle(
      blobId: blobId,
      mimeType: Self.sanitizeMimeType(resolvedMime),
      byteLength: total,
      name: Self.sanitizeName(effectiveName))
    return try commit(
      store: store,
      entry: BlobEntry(
        handle: handle, owner: owner, data: usingFile ? nil : mem, fileURL: tempURL))
  }

  internal func registerOwnedTempFile(
    store: StateStore,
    tempURL: URL,
    byteLength: Int64,
    mimeType: String,
    name: String = "",
    owner: BlobOwner
  ) throws -> BlobHandle {
    let blobId = "blob_\(UUID().uuidString.lowercased())"
    let handle = BlobHandle(
      blobId: blobId,
      mimeType: Self.sanitizeMimeType(mimeType),
      byteLength: byteLength,
      name: Self.sanitizeName(name))
    return try commit(
      store: store,
      entry: BlobEntry(handle: handle, owner: owner, data: nil, fileURL: tempURL))
  }

  private func preflightBudget(store: StateStore, additionalBytes: Int64) throws {
    lock.lock()
    let box = buckets.object(forKey: store)
    let maxB = box?.maxBytes ?? Self.defaultMaxStoreBytes
    let used = box?.totalBytes ?? 0
    let count = box?.entries.count ?? 0
    lock.unlock()
    if count >= Self.maxBlobCount {
      throw BlobRegistryError.budgetExceeded("Blob count exceeds limit (\(Self.maxBlobCount))")
    }
    if additionalBytes < 0 || used > maxB - additionalBytes {
      throw BlobRegistryError.budgetExceeded("Blob exceeds session budget (\(maxB) bytes)")
    }
  }

  private func commit(store: StateStore, entry: BlobEntry) throws -> BlobHandle {
    let size = entry.handle.byteLength
    lock.lock()
    let box = buckets.object(forKey: store) ?? StoreBucket()
    let err: String?
    if box.entries.count >= Self.maxBlobCount {
      err = "Blob count exceeds limit (\(Self.maxBlobCount))"
    } else if size < 0 || box.totalBytes > box.maxBytes - size {
      err = "Blob exceeds session budget (\(box.maxBytes) bytes)"
    } else {
      box.entries[entry.handle.blobId] = entry
      box.totalBytes += size
      buckets.setObject(box, forKey: store)
      err = nil
    }
    lock.unlock()
    if let err {
      if let url = entry.fileURL { try? FileManager.default.removeItem(at: url) }
      throw BlobRegistryError.budgetExceeded(err)
    }
    return entry.handle
  }

  /// Returns metadata for `blobId` if valid and owned by `(store, owner)`, else `nil`.
  public func stat(store: StateStore, blobId: String, owner: BlobOwner = BlobOwner()) -> BlobHandle?
  {
    guard Self.isValidBlobId(blobId) else { return nil }
    lock.lock()
    defer { lock.unlock() }
    guard let entry = buckets.object(forKey: store)?.entries[blobId], entry.owner == owner else {
      return nil
    }
    return entry.handle
  }

  /// Reads the full bytes of `blobId` if valid and owned by `(store, owner)`, else `nil`.
  public func read(store: StateStore, blobId: String, owner: BlobOwner = BlobOwner()) -> Data? {
    guard Self.isValidBlobId(blobId) else { return nil }
    lock.lock()
    let entry = buckets.object(forKey: store)?.entries[blobId]
    lock.unlock()
    guard let entry, entry.owner == owner else { return nil }
    if let data = entry.data { return data }
    if let url = entry.fileURL { return try? Data(contentsOf: url) }
    return nil
  }

  internal func backingFileURL(store: StateStore, blobId: String, owner: BlobOwner = BlobOwner())
    -> URL?
  {
    guard Self.isValidBlobId(blobId) else { return nil }
    lock.lock()
    defer { lock.unlock() }
    guard let entry = buckets.object(forKey: store)?.entries[blobId], entry.owner == owner else {
      return nil
    }
    return entry.fileURL
  }

  private func writeBlob(
    store: StateStore, blobId: String, owner: BlobOwner, base64: Bool, to sink: (Data) throws -> Void
  ) throws {
    lock.lock()
    let entry = buckets.object(forKey: store)?.entries[blobId]
    lock.unlock()
    guard let entry, entry.owner == owner else {
      throw BlobRegistryError.invalidArgument("fetch: blob '\(blobId)' was not found")
    }
    if let data = entry.data {
      if base64 {
        var offset = 0
        while offset < data.count {
          let end = Swift.min(offset + Self.base64ChunkBytes, data.count)
          let slice = data.subdata(in: offset..<end)
          try sink(slice.base64EncodedData())
          offset = end
        }
      } else {
        try sink(data)
      }
      return
    }
    guard let url = entry.fileURL else {
      throw BlobRegistryError.invalidArgument("fetch: blob '\(blobId)' was not found")
    }
    let fh = try FileHandle(forReadingFrom: url)
    defer { try? fh.close() }
    if base64 {
      var pending = Data()
      while let chunk = try fh.read(upToCount: Self.base64ChunkBytes), !chunk.isEmpty {
        pending.append(chunk)
        let full = (pending.count / Self.base64ChunkBytes) * Self.base64ChunkBytes
        if full > 0 {
          let head = pending.subdata(in: 0..<full)
          try sink(head.base64EncodedData())
          pending.removeSubrange(0..<full)
        }
      }
      if !pending.isEmpty {
        try sink(pending.base64EncodedData())
      }
    } else {
      while let chunk = try fh.read(upToCount: 32 * 1024), !chunk.isEmpty {
        try sink(chunk)
      }
    }
  }

  /// Releases `blobId` if owned by `(store, owner)` and deletes any backing temp file.
  @discardableResult
  public func release(store: StateStore, blobId: String, owner: BlobOwner = BlobOwner()) -> Bool {
    guard Self.isValidBlobId(blobId) else { return false }
    lock.lock()
    guard let box = buckets.object(forKey: store),
      let existing = box.entries[blobId],
      existing.owner == owner
    else {
      lock.unlock()
      return false
    }
    box.entries.removeValue(forKey: blobId)
    box.totalBytes = Swift.max(0, box.totalBytes - existing.handle.byteLength)
    if box.entries.isEmpty && box.maxBytes == Self.defaultMaxStoreBytes {
      buckets.removeObject(forKey: store)
    }
    lock.unlock()
    if let url = existing.fileURL {
      try? FileManager.default.removeItem(at: url)
    }
    return true
  }

  /// Releases all blobs owned by `store` and deletes all backing temp files.
  public func releaseAll(for store: StateStore) {
    lock.lock()
    let box = buckets.object(forKey: store)
    let urls = box.map { $0.entries.values.compactMap(\.fileURL) } ?? []
    box?.entries.removeAll()
    box?.totalBytes = 0
    buckets.removeObject(forKey: store)
    lock.unlock()
    for url in urls {
      try? FileManager.default.removeItem(at: url)
    }
  }

  internal static func handleToJson(_ h: BlobHandle) -> String {
    var dict: [String: Any] = [
      "blobId": h.blobId,
      "mimeType": h.mimeType,
      "byteLength": h.byteLength,
    ]
    if !h.name.isEmpty {
      dict["name"] = h.name
    }
    guard let data = try? JSONSerialization.data(withJSONObject: dict),
      let str = String(data: data, encoding: .utf8)
    else {
      return "{}"
    }
    return str
  }

  internal static func handlesToJson(_ handles: [BlobHandle]) -> String {
    let arr: [[String: Any]] = handles.map { h in
      var d: [String: Any] = [
        "blobId": h.blobId,
        "mimeType": h.mimeType,
        "byteLength": h.byteLength,
      ]
      if !h.name.isEmpty { d["name"] = h.name }
      return d
    }
    guard let data = try? JSONSerialization.data(withJSONObject: arr),
      let str = String(data: data, encoding: .utf8)
    else {
      return "[]"
    }
    return str
  }

  internal enum MaterializedBody: Sendable {
    case data(Data, contentType: String?)
    case file(URL, byteLength: Int64, contentType: String?)

    func cleanup() {
      if case .file(let url, _, _) = self {
        try? FileManager.default.removeItem(at: url)
      }
    }
  }

  private func writeMaterialized(
    totalBytes: Int64, contentType: String?, writer: ((Data) throws -> Void) throws -> Void
  ) throws -> MaterializedBody {
    if totalBytes <= Int64(Self.tempFileThresholdBytes) {
      var buf = Data()
      buf.reserveCapacity(Int(Swift.max(0, totalBytes)))
      try writer { buf.append($0) }
      return .data(buf, contentType: contentType)
    }
    let tmp = try Self.createTempFileURL(subdirectory: "aether_blob_req")
    FileManager.default.createFile(atPath: tmp.path, contents: nil)
    let fh: FileHandle
    do {
      fh = try FileHandle(forWritingTo: tmp)
    } catch {
      try? FileManager.default.removeItem(at: tmp)
      throw BlobRegistryError.ioFailed("Failed to open temp request body file")
    }
    do {
      try writer { try fh.write(contentsOf: $0) }
      try fh.close()
      return .file(tmp, byteLength: totalBytes, contentType: contentType)
    } catch {
      try? fh.close()
      try? FileManager.default.removeItem(at: tmp)
      throw error
    }
  }

  internal func materializeRawBlob(
    store: StateStore, blobId: String, owner: BlobOwner
  ) throws -> MaterializedBody {
    guard Self.isValidBlobId(blobId) else {
      throw BlobRegistryError.invalidArgument("fetch: bodyBlobId is invalid")
    }
    guard let handle = stat(store: store, blobId: blobId, owner: owner) else {
      throw BlobRegistryError.invalidArgument("fetch: blob '\(blobId)' was not found")
    }
    return try writeMaterialized(totalBytes: handle.byteLength, contentType: handle.mimeType) {
      sink in
      try writeBlob(store: store, blobId: blobId, owner: owner, base64: false, to: sink)
    }
  }

  internal func materializeMultipart(
    store: StateStore, parts: [ClientPluginCall.MultipartPart], owner: BlobOwner
  ) throws -> MaterializedBody {
    guard parts.count <= Self.maxMultipartParts else {
      throw BlobRegistryError.invalidArgument(
        "fetch: bodyMultipart exceeds maximum of \(Self.maxMultipartParts) parts")
    }
    let boundary = Self.generateMultipartBoundary()
    let crlf = Data("\r\n".utf8)
    let closing = Data("--\(boundary)--\r\n".utf8)
    enum PartPayload {
      case inline(Data)
      case blob(String)
    }
    var compiled: [(Data, PartPayload)] = []
    compiled.reserveCapacity(parts.count)
    var total: Int64 = 0
    for part in parts {
      guard Self.isValidMultipartName(part.name) else {
        throw BlobRegistryError.invalidArgument("fetch: bodyMultipart part name is invalid")
      }
      if !part.blobID.isEmpty && !part.value.isEmpty {
        throw BlobRegistryError.invalidArgument(
          "fetch: bodyMultipart part cannot specify both value and blobId")
      }
      if !part.blobID.isEmpty {
        guard let h = stat(store: store, blobId: part.blobID, owner: owner) else {
          throw BlobRegistryError.invalidArgument("fetch: blob '\(part.blobID)' was not found")
        }
        let cleanFn = Self.sanitizeName(part.filename.isEmpty ? h.name : part.filename)
        let fn = cleanFn.isEmpty ? "blob" : cleanFn
        let hdr = Data(
          "--\(boundary)\r\nContent-Disposition: form-data; name=\"\(part.name)\"; filename=\"\(fn)\"\r\nContent-Type: \(h.mimeType)\r\n\r\n"
            .utf8)
        let add = Int64(hdr.count) + h.byteLength + Int64(crlf.count)
        if total > Self.maxExpandedBodyBytes - add {
          throw BlobRegistryError.budgetExceeded(
            "fetch: multipart body exceeds maximum of \(Self.maxExpandedBodyBytes) bytes")
        }
        total += add
        compiled.append((hdr, .blob(part.blobID)))
      } else {
        let hdr = Data(
          "--\(boundary)\r\nContent-Disposition: form-data; name=\"\(part.name)\"\r\n\r\n".utf8)
        let val = Data(part.value.utf8)
        let add = Int64(hdr.count) + Int64(val.count) + Int64(crlf.count)
        if total > Self.maxExpandedBodyBytes - add {
          throw BlobRegistryError.budgetExceeded(
            "fetch: multipart body exceeds maximum of \(Self.maxExpandedBodyBytes) bytes")
        }
        total += add
        compiled.append((hdr, .inline(val)))
      }
    }
    if total > Self.maxExpandedBodyBytes - Int64(closing.count) {
      throw BlobRegistryError.budgetExceeded(
        "fetch: multipart body exceeds maximum of \(Self.maxExpandedBodyBytes) bytes")
    }
    total += Int64(closing.count)
    return try writeMaterialized(
      totalBytes: total, contentType: "multipart/form-data; boundary=\(boundary)"
    ) { sink in
      for (hdr, payload) in compiled {
        try sink(hdr)
        switch payload {
        case .inline(let d): try sink(d)
        case .blob(let bid):
          try writeBlob(store: store, blobId: bid, owner: owner, base64: false, to: sink)
        }
        try sink(crlf)
      }
      try sink(closing)
    }
  }

  internal func materializeSubstitutions(
    store: StateStore, template: String, subs: [ClientPluginCall.BlobSubstitution], owner: BlobOwner
  ) throws -> MaterializedBody {
    guard subs.count <= Self.maxSubstitutions else {
      throw BlobRegistryError.invalidArgument(
        "fetch: bodyBlobSubstitutions exceeds maximum of \(Self.maxSubstitutions) entries")
    }
    struct ResolvedKey {
      let bytes: [UInt8]
      let blobId: String
      let base64: Bool
      let expandedLen: Int64
    }
    var resolved: [ResolvedKey] = []
    var seen: Set<String> = []
    for sub in subs {
      let k = sub.placeholder
      guard !k.isEmpty, k.utf8.count <= Self.maxSubKeyBytes,
        SecureStorageRegistry.isPrintableAscii(k)
      else {
        throw BlobRegistryError.invalidArgument(
          "fetch: bodyBlobSubstitutions placeholder key must be 1..128 printable ASCII characters")
      }
      guard seen.insert(k).inserted else {
        throw BlobRegistryError.invalidArgument("fetch: duplicate bodyBlobSubstitutions key '\(k)'")
      }
      guard Self.isValidBlobId(sub.blobID) else {
        throw BlobRegistryError.invalidArgument("fetch: bodyBlobSubstitutions blobId is invalid")
      }
      let base64: Bool
      switch sub.encoding {
      case "base64": base64 = true
      case "utf8": base64 = false
      default:
        throw BlobRegistryError.invalidArgument(
          "fetch: bodyBlobSubstitutions encoding must be 'base64' or 'utf8'")
      }
      guard let handle = stat(store: store, blobId: sub.blobID, owner: owner) else {
        throw BlobRegistryError.invalidArgument("fetch: blob '\(sub.blobID)' was not found")
      }
      let expLen = base64 ? ((handle.byteLength + 2) / 3) * 4 : handle.byteLength
      resolved.append(
        ResolvedKey(bytes: Array(k.utf8), blobId: sub.blobID, base64: base64, expandedLen: expLen))
    }
    resolved.sort { $0.bytes.count > $1.bytes.count }

    let tplBytes = Array(template.utf8)
    enum Segment {
      case literal(Int, Int)
      case blob(String, Bool)
    }
    var segments: [Segment] = []
    var pos = 0
    var litStart = 0
    var occurrences = 0
    var total: Int64 = 0
    while pos < tplBytes.count {
      var matched: ResolvedKey? = nil
      for rk in resolved {
        if pos + rk.bytes.count <= tplBytes.count {
          var eq = true
          for j in 0..<rk.bytes.count {
            if tplBytes[pos + j] != rk.bytes[j] {
              eq = false
              break
            }
          }
          if eq {
            matched = rk
            break
          }
        }
      }
      if let m = matched {
        occurrences += 1
        if occurrences > Self.maxSubOccurrences {
          throw BlobRegistryError.invalidArgument(
            "fetch: bodyBlobSubstitutions exceeds maximum of \(Self.maxSubOccurrences) occurrences")
        }
        if pos > litStart {
          let len = Int64(pos - litStart)
          if total > Self.maxExpandedBodyBytes - len {
            throw BlobRegistryError.budgetExceeded(
              "fetch: expanded body exceeds maximum of \(Self.maxExpandedBodyBytes) bytes")
          }
          total += len
          segments.append(.literal(litStart, pos))
        }
        if total > Self.maxExpandedBodyBytes - m.expandedLen {
          throw BlobRegistryError.budgetExceeded(
            "fetch: expanded body exceeds maximum of \(Self.maxExpandedBodyBytes) bytes")
        }
        total += m.expandedLen
        segments.append(.blob(m.blobId, m.base64))
        pos += m.bytes.count
        litStart = pos
      } else {
        pos += 1
      }
    }
    if litStart < tplBytes.count {
      let len = Int64(tplBytes.count - litStart)
      if total > Self.maxExpandedBodyBytes - len {
        throw BlobRegistryError.budgetExceeded(
          "fetch: expanded body exceeds maximum of \(Self.maxExpandedBodyBytes) bytes")
      }
      total += len
      segments.append(.literal(litStart, tplBytes.count))
    }
    return try writeMaterialized(totalBytes: total, contentType: nil) { sink in
      for seg in segments {
        switch seg {
        case .literal(let s, let e):
          try sink(Data(tplBytes[s..<e]))
        case .blob(let bid, let b64):
          try writeBlob(store: store, blobId: bid, owner: owner, base64: b64, to: sink)
        }
      }
    }
  }
}
