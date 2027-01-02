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

/// Package script modules: JavaScript a native-view package ships (for example the Three-Live
/// compiler bundle) and runs in the Aether core's Boa, each module in its own realm with its own
/// limits, on a dedicated worker thread. See `core/src/script_modules.rs`.
///
/// The byte formats match `core/src/script_module_wire.rs` and the Kotlin `ScriptModules`.
public enum ScriptModules {
  public enum Arg: Sendable {
    case undefined
    case bool(Bool)
    case number(Double)
    case string(String)
    /// Becomes a `Uint8Array`.
    case bytes(Data)
    /// Parsed with `JSON.parse` in the module's realm.
    case json(String)
  }

  public enum Value: Equatable {
    case undefined
    case bool(Bool)
    case number(Double)
    case string(String)
    case bytes(Data)
    /// Any other value, as `JSON.stringify` writes it.
    case json(String)
  }

  public struct ScriptModuleError: Error, CustomStringConvertible {
    public let description: String
  }

  /// Registers (or replaces) module `name`. `sources` are evaluated in order on first use;
  /// `limitsJSON` is Aether's limits object or Three-Live's `engine-requirements.json` (empty for
  /// defaults); `kernelExtensions` are names registered with `registerKernelTable`.
  public static func register(
    name: String, sources: [String], limitsJSON: String = "", kernelExtensions: [String] = []
  ) throws {
    let nameBytes = Array(name.utf8)
    let sourceBytes = encodeStrings(sources)
    let limitBytes = Array(limitsJSON.utf8)
    let extensionBytes = encodeStrings(kernelExtensions)
    var err = [UInt8](repeating: 0, count: 1024)
    let rc = err.withUnsafeMutableBufferPointer { errBuf in
      c_aether_script_module_register(
        nameBytes, nameBytes.count, sourceBytes, sourceBytes.count, limitBytes, limitBytes.count,
        extensionBytes, extensionBytes.count, errBuf.baseAddress, errBuf.count)
    }
    if rc != 0 { throw ScriptModuleError(description: errorText(err)) }
  }

  public static func unregister(name: String) {
    let nameBytes = Array(name.utf8)
    c_aether_script_module_unregister(nameBytes, nameBytes.count)
  }

  /// Calls `functionPath(...args)` in module `name`. Blocks until the call finishes; don't call
  /// it on the main thread.
  public static func call(name: String, functionPath: String, args: [Arg] = []) throws -> Value {
    let nameBytes = Array(name.utf8)
    let pathBytes = Array(functionPath.utf8)
    let argBytes = encodeArgs(args)
    var out = [UInt8](repeating: 0, count: 64 * 1024)
    let len = out.withUnsafeMutableBufferPointer { outBuf in
      c_aether_script_module_call(
        nameBytes, nameBytes.count, pathBytes, pathBytes.count, argBytes, argBytes.count,
        outBuf.baseAddress, outBuf.count)
    }
    if len == 0 { throw ScriptModuleError(description: "script module call failed") }
    if len > out.count {
      out = [UInt8](repeating: 0, count: len)
      let read = out.withUnsafeMutableBufferPointer {
        c_aether_read_result_bytes($0.baseAddress, $0.count)
      }
      guard read == len else { throw ScriptModuleError(description: "lost script result") }
    } else {
      out.removeSubrange(len...)
    }
    return try decodeResult(out)
  }

  /// Registers a native kernel table (for example Three-Live's `three_live_kernels_table`) under
  /// `extension`. `table` and `free` must stay valid for the life of the process.
  @discardableResult
  public static func registerKernelTable(
    extension name: String, table: UnsafeRawPointer, count: Int, abiVersion: UInt32,
    free: UnsafeRawPointer
  ) throws -> Int {
    let nameBytes = Array(name.utf8)
    var err = [UInt8](repeating: 0, count: 1024)
    let rc = err.withUnsafeMutableBufferPointer { errBuf in
      c_aether_script_register_kernel_table(
        nameBytes, nameBytes.count, table, count, abiVersion, free, errBuf.baseAddress,
        errBuf.count)
    }
    if rc < 0 { throw ScriptModuleError(description: errorText(err)) }
    return Int(rc)
  }

  /// Registers the script modules the native-view resolver staged into the bundle's resources
  /// (`aether_script_modules.json`). Returns false when the app has none.
  @discardableResult
  public static func registerBundled(bundle: Bundle = .main) throws -> Bool {
    guard let base = bundle.resourceURL,
      let indexData = try? Data(contentsOf: base.appendingPathComponent(bundledIndex))
    else { return false }
    let index = [UInt8](indexData)
    var out = [UInt8](repeating: 0, count: 16 * 1024)
    var len = out.withUnsafeMutableBufferPointer {
      c_aether_script_index_source_paths(index, index.count, $0.baseAddress, $0.count)
    }
    if len == 0 { throw ScriptModuleError(description: "malformed \(bundledIndex)") }
    if len > out.count {
      out = [UInt8](repeating: 0, count: len)
      len = out.withUnsafeMutableBufferPointer {
        c_aether_read_result_bytes($0.baseAddress, $0.count)
      }
    }
    let paths = try decodeStrings(Array(out[..<len]))
    let contents = try paths.map { path -> String in
      let data = try Data(contentsOf: base.appendingPathComponent(path))
      return String(decoding: data, as: UTF8.self)
    }
    let contentBytes = encodeStrings(contents)
    var err = [UInt8](repeating: 0, count: 1024)
    let rc = err.withUnsafeMutableBufferPointer { errBuf in
      c_aether_script_register_index(
        index, index.count, contentBytes, contentBytes.count, errBuf.baseAddress, errBuf.count)
    }
    if rc < 0 { throw ScriptModuleError(description: errorText(err)) }
    return true
  }

  /// Registers modules from an explicit `aether_script_modules.json` index payload and matching
  /// file contents (in `sources` + sorted `chunks` order).
  public static func registerIndex(indexJSON: String, contents: [String]) throws {
    let index = Array(indexJSON.utf8)
    let contentBytes = encodeStrings(contents)
    var err = [UInt8](repeating: 0, count: 1024)
    let rc = err.withUnsafeMutableBufferPointer { errBuf in
      c_aether_script_register_index(
        index, index.count, contentBytes, contentBytes.count, errBuf.baseAddress, errBuf.count)
    }
    if rc < 0 { throw ScriptModuleError(description: errorText(err)) }
  }

  private static let bundledIndex = "aether_script_modules.json"

  // MARK: - Wire format

  static func decodeStrings(_ bytes: [UInt8]) throws -> [String] {
    var at = 0
    func u32() throws -> Int {
      guard at + 4 <= bytes.count else {
        throw ScriptModuleError(description: "malformed string list")
      }
      defer { at += 4 }
      return Int(bytes[at]) | Int(bytes[at + 1]) << 8 | Int(bytes[at + 2]) << 16
        | Int(bytes[at + 3]) << 24
    }
    let count = try u32()
    var out: [String] = []
    for _ in 0..<count {
      let n = try u32()
      guard at + n <= bytes.count else {
        throw ScriptModuleError(description: "malformed string list")
      }
      out.append(String(decoding: bytes[at..<(at + n)], as: UTF8.self))
      at += n
    }
    return out
  }

  /// The error a failed call wrote to `bytes`, or parked when it didn't fit.
  private static func errorText(_ bytes: [UInt8]) -> String {
    let end = bytes.firstIndex(of: 0) ?? bytes.endIndex
    var text = String(decoding: bytes[..<end], as: UTF8.self)
    if text.isEmpty {
      let parked = c_aether_read_result_bytes(nil, 0)
      if parked > 0 {
        var buf = [UInt8](repeating: 0, count: parked)
        let n = buf.withUnsafeMutableBufferPointer {
          c_aether_read_result_bytes($0.baseAddress, $0.count)
        }
        text = String(decoding: buf[..<min(n, parked)], as: UTF8.self)
      }
    }
    return text.isEmpty ? "script module error" : text
  }

  private static func putU32(_ out: inout [UInt8], _ v: Int) {
    let u = UInt32(truncatingIfNeeded: v)
    out.append(contentsOf: [
      UInt8(u & 0xFF), UInt8((u >> 8) & 0xFF), UInt8((u >> 16) & 0xFF), UInt8(u >> 24),
    ])
  }

  private static func putBlob(_ out: inout [UInt8], _ bytes: [UInt8]) {
    putU32(&out, bytes.count)
    out.append(contentsOf: bytes)
  }

  static func encodeStrings(_ items: [String]) -> [UInt8] {
    var out: [UInt8] = []
    putU32(&out, items.count)
    for s in items { putBlob(&out, Array(s.utf8)) }
    return out
  }

  static func encodeArgs(_ args: [Arg]) -> [UInt8] {
    var out: [UInt8] = []
    putU32(&out, args.count)
    for arg in args {
      switch arg {
      case .undefined: out.append(0)
      case .bool(let b): out.append(contentsOf: [1, b ? 1 : 0])
      case .number(let n):
        out.append(2)
        withUnsafeBytes(of: n.bitPattern.littleEndian) { out.append(contentsOf: $0) }
      case .string(let s):
        out.append(3)
        putBlob(&out, Array(s.utf8))
      case .bytes(let d):
        out.append(4)
        putBlob(&out, [UInt8](d))
      case .json(let s):
        out.append(5)
        putBlob(&out, Array(s.utf8))
      }
    }
    return out
  }

  static func decodeResult(_ bytes: [UInt8]) throws -> Value {
    var at = 0
    func take(_ n: Int) throws -> ArraySlice<UInt8> {
      guard n >= 0, at + n <= bytes.count else {
        throw ScriptModuleError(description: "malformed script result")
      }
      defer { at += n }
      return bytes[at..<(at + n)]
    }
    func u32() throws -> Int {
      let b = try take(4)
      let i = b.startIndex
      return Int(b[i]) | Int(b[i + 1]) << 8 | Int(b[i + 2]) << 16 | Int(b[i + 3]) << 24
    }
    func blob() throws -> [UInt8] { Array(try take(try u32())) }
    let tag = try take(1).first ?? 0
    switch tag {
    case 0: return .undefined
    case 1: return .bool((try take(1).first ?? 0) != 0)
    case 2:
      var bits: UInt64 = 0
      for (i, b) in try take(8).enumerated() { bits |= UInt64(b) << (8 * UInt64(i)) }
      return .number(Double(bitPattern: bits))
    case 3: return .string(String(decoding: try blob(), as: UTF8.self))
    case 4: return .bytes(Data(try blob()))
    case 5: return .json(String(decoding: try blob(), as: UTF8.self))
    case 0xFF: throw ScriptModuleError(description: String(decoding: try blob(), as: UTF8.self))
    default: throw ScriptModuleError(description: "unknown script result tag \(tag)")
    }
  }
}

// MARK: - C ABI (`core/src/c_script_modules.rs`)

@_silgen_name("c_aether_script_module_register")
private func c_aether_script_module_register(
  _ namePtr: UnsafePointer<UInt8>?, _ nameLen: Int,
  _ sourcesPtr: UnsafePointer<UInt8>?, _ sourcesLen: Int,
  _ limitsPtr: UnsafePointer<UInt8>?, _ limitsLen: Int,
  _ extensionsPtr: UnsafePointer<UInt8>?, _ extensionsLen: Int,
  _ errOut: UnsafeMutablePointer<UInt8>?, _ errCap: Int
) -> Int32

@_silgen_name("c_aether_script_module_unregister")
private func c_aether_script_module_unregister(_ namePtr: UnsafePointer<UInt8>?, _ nameLen: Int)

@_silgen_name("c_aether_script_module_call")
private func c_aether_script_module_call(
  _ namePtr: UnsafePointer<UInt8>?, _ nameLen: Int,
  _ pathPtr: UnsafePointer<UInt8>?, _ pathLen: Int,
  _ argsPtr: UnsafePointer<UInt8>?, _ argsLen: Int,
  _ outBuf: UnsafeMutablePointer<UInt8>?, _ bufCap: Int
) -> Int

@_silgen_name("c_aether_script_register_kernel_table")
private func c_aether_script_register_kernel_table(
  _ extensionPtr: UnsafePointer<UInt8>?, _ extensionLen: Int,
  _ table: UnsafeRawPointer?, _ count: Int, _ abiVersion: UInt32,
  _ freeFn: UnsafeRawPointer?,
  _ errOut: UnsafeMutablePointer<UInt8>?, _ errCap: Int
) -> Int32

@_silgen_name("c_aether_script_index_source_paths")
private func c_aether_script_index_source_paths(
  _ indexPtr: UnsafePointer<UInt8>?, _ indexLen: Int,
  _ outBuf: UnsafeMutablePointer<UInt8>?, _ bufCap: Int
) -> Int

@_silgen_name("c_aether_script_register_index")
private func c_aether_script_register_index(
  _ indexPtr: UnsafePointer<UInt8>?, _ indexLen: Int,
  _ contentsPtr: UnsafePointer<UInt8>?, _ contentsLen: Int,
  _ errOut: UnsafeMutablePointer<UInt8>?, _ errCap: Int
) -> Int32

@_silgen_name("c_aether_read_result_bytes")
private func c_aether_read_result_bytes(_ outBuf: UnsafeMutablePointer<UInt8>?, _ bufCap: Int)
  -> Int
