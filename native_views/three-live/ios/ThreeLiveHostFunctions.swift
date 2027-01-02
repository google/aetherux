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

import AetherUXSdk
import Foundation

#if canImport(aether_client_core_shared)
  import aether_client_core_shared
#endif
#if canImport(Compression)
  import Compression
#endif
#if canImport(ThreeLiveRuntime)
  import ThreeLiveRuntime
#endif

private let maxSceneLinkEncodeBytes = 128 * 1024
private let maxSceneLinkDecodeBytes = 256 * 1024

internal enum ThreeLiveHostError: LocalizedError, Sendable {
  case message(String)

  var errorDescription: String? {
    switch self {
    case .message(let msg): return msg
    }
  }
}

internal func encodeHostJSON(_ obj: Any) throws -> String {
  guard JSONSerialization.isValidJSONObject(obj) else {
    throw ThreeLiveHostError.message("threeLive: failed to serialize JSON result")
  }
  let data = try JSONSerialization.data(withJSONObject: obj, options: [.sortedKeys])
  guard let str = String(data: data, encoding: .utf8) else {
    throw ThreeLiveHostError.message("threeLive: failed to encode UTF-8 JSON result")
  }
  return str
}

internal enum ThreeLiveSceneLinkCodec {
  private static func isValidBase64URL(_ s: String) -> Bool {
    guard !s.isEmpty, s.utf8.count % 4 != 1 else { return false }
    for b in s.utf8 {
      let ok =
        (b >= 65 && b <= 90)
        || (b >= 97 && b <= 122)
        || (b >= 48 && b <= 57)
        || b == 45
        || b == 95
      if !ok { return false }
    }
    return true
  }

  private static func runRawDeflate(
    _ input: Data,
    operation: compression_stream_operation,
    maxBytes: Int,
    label: String
  ) throws -> Data {
    #if canImport(Compression)
      let chunk = 16 * 1024
      let dst = UnsafeMutablePointer<UInt8>.allocate(capacity: chunk)
      defer { dst.deallocate() }
      let stream = UnsafeMutablePointer<compression_stream>.allocate(capacity: 1)
      defer { stream.deallocate() }
      guard compression_stream_init(stream, operation, COMPRESSION_ZLIB) == COMPRESSION_STATUS_OK
      else {
        throw ThreeLiveHostError.message("\(label): compression init failed")
      }
      defer { compression_stream_destroy(stream) }

      func drain(srcPtr: UnsafePointer<UInt8>, srcSize: Int) throws -> Data {
        stream.pointee.src_ptr = srcPtr
        stream.pointee.src_size = srcSize
        stream.pointee.dst_ptr = dst
        stream.pointee.dst_size = chunk

        var out = Data()
        let flags = Int32(COMPRESSION_STREAM_FINALIZE.rawValue)
        while true {
          let prevSrcSize = stream.pointee.src_size
          let status = compression_stream_process(stream, flags)
          if status == COMPRESSION_STATUS_ERROR {
            throw ThreeLiveHostError.message("\(label): invalid DEFLATE stream")
          }
          let produced = chunk - stream.pointee.dst_size
          if produced > 0 {
            if out.count + produced > maxBytes {
              throw ThreeLiveHostError.message(
                "\(label) exceeds maximum size of \(maxBytes) bytes")
            }
            out.append(dst, count: produced)
          }
          if status == COMPRESSION_STATUS_END {
            return out
          }
          if produced == 0 && stream.pointee.src_size >= prevSrcSize {
            throw ThreeLiveHostError.message("\(label): truncated DEFLATE stream")
          }
          stream.pointee.dst_ptr = dst
          stream.pointee.dst_size = chunk
        }
      }

      return try input.withUnsafeBytes { rawBuf in
        if let base = rawBuf.baseAddress, rawBuf.count > 0 {
          return try drain(srcPtr: base.assumingMemoryBound(to: UInt8.self), srcSize: rawBuf.count)
        }
        var dummy: UInt8 = 0
        return try withUnsafePointer(to: &dummy) { ptr in
          try drain(srcPtr: ptr, srcSize: 0)
        }
      }
    #else
      throw ThreeLiveHostError.message("\(label): Compression framework is unavailable")
    #endif
  }

  static func encode(_ code: String) throws -> String {
    let input = Data(code.utf8)
    if input.count > maxSceneLinkEncodeBytes {
      throw ThreeLiveHostError.message(
        "Script is \(input.count) bytes; a scene link carries at most \(maxSceneLinkEncodeBytes) bytes"
      )
    }
    let compressed = try runRawDeflate(
      input,
      operation: COMPRESSION_STREAM_ENCODE,
      maxBytes: maxSceneLinkDecodeBytes,
      label: "Encoded scene link")
    let b64 = compressed.base64EncodedString()
      .replacingOccurrences(of: "+", with: "-")
      .replacingOccurrences(of: "/", with: "_")
      .replacingOccurrences(of: "=", with: "")
    let payload = "z:\(b64)"
    let param = "s=\(payload)"
    return try encodeHostJSON([
      "param": param,
      "hash": "#\(param)",
      "payload": payload,
      "byteLength": input.count,
      "encodedLength": param.utf8.count,
    ])
  }

  static func decode(_ rawPayload: String) throws -> String {
    if rawPayload.utf8.count > maxSceneLinkDecodeBytes {
      throw ThreeLiveHostError.message(
        "Scene link payload exceeds maximum size of \(maxSceneLinkDecodeBytes) bytes")
    }
    var trimmed = rawPayload.trimmingCharacters(in: .whitespacesAndNewlines)
    if trimmed.hasPrefix("#") { trimmed.removeFirst() }
    if trimmed.hasPrefix("s=") {
      trimmed.removeFirst(2)
      if let amp = trimmed.firstIndex(of: "&") {
        trimmed = String(trimmed[..<amp])
      }
    }
    guard trimmed.hasPrefix("z:") else {
      throw ThreeLiveHostError.message("Unsupported scene link format (expected s=z: or z:)")
    }
    let b64 = String(trimmed.dropFirst(2))
    guard isValidBase64URL(b64) else {
      throw ThreeLiveHostError.message("Invalid base64url scene link payload")
    }
    let padLen = (4 - (b64.utf8.count % 4)) % 4
    let std =
      b64
      .replacingOccurrences(of: "-", with: "+")
      .replacingOccurrences(of: "_", with: "/") + String(repeating: "=", count: padLen)
    guard let compressed = Data(base64Encoded: std), !compressed.isEmpty else {
      throw ThreeLiveHostError.message("Invalid base64url scene link payload")
    }
    let inflated = try runRawDeflate(
      compressed,
      operation: COMPRESSION_STREAM_DECODE,
      maxBytes: maxSceneLinkDecodeBytes,
      label: "Decoded scene link")
    guard let code = String(data: inflated, encoding: .utf8) else {
      throw ThreeLiveHostError.message("Decoded scene link is not valid UTF-8")
    }
    return try encodeHostJSON([
      "code": code,
      "byteLength": inflated.count,
    ])
  }
}

private func parseRawArgs(_ call: HostFunctionCall) -> [String: Any]? {
  guard !call.rawArgsJson.isEmpty,
    let data = call.rawArgsJson.data(using: .utf8),
    let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
  else { return nil }
  return obj
}

private func requiredStringArg(
  _ call: HostFunctionCall, key: String, fnName: String
) throws -> String {
  if let raw = parseRawArgs(call) {
    guard let s = raw[key] as? String else {
      throw ThreeLiveHostError.message("TypeError: threeLive.\(fnName): \(key) must be a string")
    }
    return s
  }
  guard let s = call.args[key] else {
    throw ThreeLiveHostError.message("TypeError: threeLive.\(fnName): \(key) must be a string")
  }
  return s
}

private func registerAsyncDefault(_ id: String, _ handler: @escaping AsyncHostFunction) {
  guard !HostFunctionRegistry.shared.isRegistered(id) else { return }
  HostFunctionRegistry.shared.registerAsync(id, allowUntrusted: false, handler)
}

#if canImport(UIKit) && canImport(RealityKit) && canImport(ThreeLiveRuntime)
  private func optionalStringArg(
    _ call: HostFunctionCall, key: String, fnName: String
  ) throws -> String? {
    if let raw = parseRawArgs(call) {
      guard let val = raw[key], !(val is NSNull) else { return nil }
      guard let s = val as? String else {
        throw ThreeLiveHostError.message("TypeError: threeLive.\(fnName): \(key) must be a string")
      }
      return s
    }
    return call.args[key]
  }

  private func optionalOptionsJsonArg(_ call: HostFunctionCall) throws -> String {
    if let raw = parseRawArgs(call) {
      guard let val = raw["options"], !(val is NSNull) else { return "" }
      guard val is [String: Any] else {
        throw ThreeLiveHostError.message(
          "TypeError: threeLive.capturePhoto: options must be an object")
      }
      return try encodeHostJSON(val)
    }
    return call.args["options"] ?? ""
  }

  @MainActor
  internal protocol ThreeLiveViewHandle: AnyObject, Sendable {
    func readCameraJSON() throws -> String
    func getBoundsJSON(meshes: Set<String>?) throws -> String
    func capturePhotoJSON(optionsJson: String, store: StateStore) async throws -> String
    func activateARJSON() throws -> String
    func currentGlbData() -> Data?
    func roboticsOpJSON(
      rawArgsJson: String, fallbackArgs: [String: String], store: StateStore
    ) async throws -> String
    func animationOpJSON(
      rawArgsJson: String, fallbackArgs: [String: String]
    ) throws -> String
  }

  private final class WeakThreeLiveHandle {
    weak var value: (any ThreeLiveViewHandle)?
    var viewId: String

    init(_ value: any ThreeLiveViewHandle, viewId: String) {
      self.value = value
      self.viewId = viewId
    }
  }

  private final class ThreeLiveStoreBucket {
    var entries: [WeakThreeLiveHandle] = []
  }

  /// Weak, per-`StateStore` registry of mounted `<ThreeLive>` views.
  internal final class ThreeLiveViewRegistry: @unchecked Sendable {
    static let shared = ThreeLiveViewRegistry()
    private let lock = NSLock()
    private let stores = NSMapTable<StateStore, ThreeLiveStoreBucket>.weakToStrongObjects()

    func register(_ handle: any ThreeLiveViewHandle, viewId: String, for store: StateStore) {
      lock.lock()
      defer { lock.unlock() }
      let bucket: ThreeLiveStoreBucket
      if let existing = stores.object(forKey: store) {
        bucket = existing
      } else {
        bucket = ThreeLiveStoreBucket()
        stores.setObject(bucket, forKey: store)
      }
      bucket.entries.removeAll { $0.value == nil || $0.value === handle }
      bucket.entries.append(WeakThreeLiveHandle(handle, viewId: viewId))
    }

    func unregister(_ handle: any ThreeLiveViewHandle, for store: StateStore) {
      lock.lock()
      defer { lock.unlock() }
      guard let bucket = stores.object(forKey: store) else { return }
      bucket.entries.removeAll { $0.value == nil || $0.value === handle }
      if bucket.entries.isEmpty {
        stores.removeObject(forKey: store)
      }
    }

    func resolve(for store: StateStore?, viewId: String?) throws -> any ThreeLiveViewHandle {
      guard let store else {
        throw ThreeLiveHostError.message(
          "threeLive: no active StateStore for host function call")
      }
      lock.lock()
      defer { lock.unlock() }
      let live: [(any ThreeLiveViewHandle, String)]
      if let bucket = stores.object(forKey: store) {
        bucket.entries.removeAll { $0.value == nil }
        live = bucket.entries.compactMap { box in
          guard let v = box.value else { return nil }
          return (v, box.viewId)
        }
        if bucket.entries.isEmpty {
          stores.removeObject(forKey: store)
        }
      } else {
        live = []
      }
      if let viewId, !viewId.isEmpty {
        let matches = live.filter { $0.1 == viewId }
        if matches.isEmpty {
          throw ThreeLiveHostError.message("No mounted <ThreeLive> view with id '\(viewId)'")
        }
        if matches.count > 1 {
          throw ThreeLiveHostError.message(
            "Multiple mounted <ThreeLive> views match id '\(viewId)'")
        }
        return matches[0].0
      }
      if live.isEmpty {
        throw ThreeLiveHostError.message("No mounted <ThreeLive> view")
      }
      if live.count > 1 {
        throw ThreeLiveHostError.message(
          "Multiple <ThreeLive> views are mounted (\(live.count)); pass viewId")
      }
      return live[0].0
    }
  }

  private func parseMeshesArg(_ raw: String?) throws -> Set<String>? {
    guard let raw else { return nil }
    let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
    if trimmed.isEmpty { return nil }
    guard trimmed.hasPrefix("["),
      let data = trimmed.data(using: .utf8),
      let parsed = try? JSONSerialization.jsonObject(with: data) as? [Any]
    else {
      throw ThreeLiveHostError.message("threeLive.getBounds: meshes must be a JSON string array")
    }
    if parsed.isEmpty { return nil }
    var out = Set<String>()
    for item in parsed {
      guard let s = item as? String else {
        throw ThreeLiveHostError.message(
          "threeLive.getBounds: meshes entries must be strings")
      }
      out.insert(s)
    }
    return out
  }
  private func optionalMeshesArg(_ call: HostFunctionCall) throws -> Set<String>? {
    if let raw = parseRawArgs(call) {
      guard let val = raw["meshes"], !(val is NSNull) else { return nil }
      guard let parsed = val as? [Any] else {
        throw ThreeLiveHostError.message(
          "TypeError: threeLive.getBounds: meshes must be a string[]")
      }
      if parsed.isEmpty { return nil }
      var out = Set<String>()
      for item in parsed {
        guard let s = item as? String else {
          throw ThreeLiveHostError.message(
            "TypeError: threeLive.getBounds: meshes entries must be strings")
        }
        out.insert(s)
      }
      return out
    }
    return try parseMeshesArg(call.args["meshes"])
  }
#endif

/// Registers `@aether/three-live`'s standard async host functions with `HostFunctionRegistry`
/// (`allowUntrusted: false` for every entry). Idempotent and preserves any handler already
/// registered by the host app.
public func registerThreeLiveHostFunctions() {
  #if canImport(UIKit) && canImport(RealityKit) && canImport(ThreeLiveRuntime)
    registerAsyncDefault("threeLive.readCamera") { call in
      let viewId = try optionalStringArg(call, key: "viewId", fnName: "readCamera")
      let handle = try ThreeLiveViewRegistry.shared.resolve(
        for: call.stateStore, viewId: viewId)
      let json = try await MainActor.run { try handle.readCameraJSON() }
      return HostFunctionReply(resultJson: json)
    }

    registerAsyncDefault("threeLive.getBounds") { call in
      let viewId = try optionalStringArg(call, key: "viewId", fnName: "getBounds")
      let filter = try optionalMeshesArg(call)
      let handle = try ThreeLiveViewRegistry.shared.resolve(
        for: call.stateStore, viewId: viewId)
      let json = try await MainActor.run { try handle.getBoundsJSON(meshes: filter) }
      return HostFunctionReply(resultJson: json)
    }

    registerAsyncDefault("threeLive.capturePhoto") { call in
      let viewId = try optionalStringArg(call, key: "viewId", fnName: "capturePhoto")
      let optionsJson = try optionalOptionsJsonArg(call)
      guard let store = call.stateStore else {
        throw ThreeLiveHostError.message("threeLive: no active StateStore for host call")
      }
      let handle = try ThreeLiveViewRegistry.shared.resolve(
        for: store, viewId: viewId)
      let json = try await handle.capturePhotoJSON(optionsJson: optionsJson, store: store)
      return HostFunctionReply(resultJson: json)
    }

    registerAsyncDefault("threeLive.activateAR") { call in
      let viewId = try optionalStringArg(call, key: "viewId", fnName: "activateAR")
      let handle = try ThreeLiveViewRegistry.shared.resolve(
        for: call.stateStore, viewId: viewId)
      let json = try await MainActor.run { try handle.activateARJSON() }
      return HostFunctionReply(resultJson: json)
    }

    registerAsyncDefault("threeLive.exportModel") { call in
      let format = try optionalStringArg(call, key: "format", fnName: "exportModel")
      let viewId = try optionalStringArg(call, key: "viewId", fnName: "exportModel")
      guard format == "glb" || format == "usdz" else {
        throw ThreeLiveHostError.message("threeLive.exportModel: format must be 'glb' or 'usdz'")
      }
      guard let store = call.stateStore else {
        throw ThreeLiveHostError.message("threeLive: no active StateStore for host call")
      }
      let handle = try ThreeLiveViewRegistry.shared.resolve(
        for: store, viewId: viewId)
      guard let glb = await MainActor.run(body: { handle.currentGlbData() }), !glb.isEmpty else {
        throw ThreeLiveHostError.message("No loaded 3D scene to export")
      }
      let outData: Data
      let mime: String
      let name: String
      if format == "glb" {
        outData = glb
        mime = "model/gltf-binary"
        name = "scene.glb"
      } else {
        do {
          // Offloads to `CompilerWorkerThread.shared`'s 8 MiB stack (avoids 512 KiB pool stack).
          outData = try await ThreeCompiler.glbToUSDZ(glb)
        } catch {
          throw ThreeLiveHostError.message(
            "Unsupported export format: usdz (\(error.localizedDescription))")
        }
        mime = "model/vnd.usdz+zip"
        name = "scene.usdz"
      }
      let blob = try AetherBlobRegistry.shared.register(
        store: store,
        data: outData,
        mimeType: mime,
        name: name,
        owner: BlobOwner(isTrusted: true, isMcpGuest: false, sessionOrigin: nil))
      var dict: [String: Any] = [
        "blobId": blob.blobId,
        "mimeType": blob.mimeType,
        "byteLength": blob.byteLength,
      ]
      if !blob.name.isEmpty { dict["name"] = blob.name }
      return HostFunctionReply(resultJson: try encodeHostJSON(dict))
    }

    registerAsyncDefault("threeLive.robotics") { call in
      let viewId = try optionalStringArg(call, key: "viewId", fnName: "robotics")
      guard let store = call.stateStore else {
        throw ThreeLiveHostError.message("threeLive.robotics: no active StateStore for host call")
      }
      let handle = try ThreeLiveViewRegistry.shared.resolve(for: store, viewId: viewId)
      let rawArgsJson = call.rawArgsJson
      let fallbackArgs = call.args
      let json = try await handle.roboticsOpJSON(
        rawArgsJson: rawArgsJson, fallbackArgs: fallbackArgs, store: store)
      return HostFunctionReply(resultJson: json)
    }

    registerAsyncDefault("threeLive.animation") { call in
      let viewId = try optionalStringArg(call, key: "viewId", fnName: "animation")
      guard let store = call.stateStore else {
        throw ThreeLiveHostError.message("threeLive.animation: no active StateStore for host call")
      }
      let handle = try ThreeLiveViewRegistry.shared.resolve(for: store, viewId: viewId)
      let rawArgsJson = call.rawArgsJson
      let fallbackArgs = call.args
      let json = try await MainActor.run {
        try handle.animationOpJSON(rawArgsJson: rawArgsJson, fallbackArgs: fallbackArgs)
      }
      return HostFunctionReply(resultJson: json)
    }
  #endif

  registerAsyncDefault("threeLive.encodeSceneLink") { call in
    let code = try requiredStringArg(call, key: "code", fnName: "encodeSceneLink")
    return HostFunctionReply(resultJson: try ThreeLiveSceneLinkCodec.encode(code))
  }

  registerAsyncDefault("threeLive.decodeSceneLink") { call in
    let payload = try requiredStringArg(call, key: "payload", fnName: "decodeSceneLink")
    return HostFunctionReply(resultJson: try ThreeLiveSceneLinkCodec.decode(payload))
  }
}
