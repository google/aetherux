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

/// The payload of the event that fired an action: `$event` in the action's expressions
/// (STATE_SEMANTICS.md §10). Captured when the gesture happens and bound only while that action's
/// commands are evaluated; it never enters state. Mirrors Android's `InteractionEvent`.
///
/// The engine sees it as the local `$event`: `withEvent` appends a serialized `LiteralStruct
/// {"$event": {...}}` to the action's `row_scope` bytes, and protobuf merges the two maps.
public struct InteractionEvent: Sendable, Hashable {
  /// A field value: a string, a number, a boolean, or a nested string-keyed map.
  public enum Value: Sendable, Hashable {
    case string(String)
    case number(Double)
    case bool(Bool)
    case object([(String, Value)])

    public static func == (lhs: Value, rhs: Value) -> Bool {
      switch (lhs, rhs) {
      case (.string(let a), .string(let b)):
        return a == b
      case (.number(let a), .number(let b)):
        return a == b
      case (.bool(let a), .bool(let b)):
        return a == b
      case (.object(let a), .object(let b)):
        return a.count == b.count && zip(a, b).allSatisfy { $0.0 == $1.0 && $0.1 == $1.1 }
      default:
        return false
      }
    }

    public func hash(into hasher: inout Hasher) {
      switch self {
      case .string(let s):
        hasher.combine(0)
        hasher.combine(s)
      case .number(let d):
        hasher.combine(1)
        hasher.combine(d)
      case .bool(let b):
        hasher.combine(2)
        hasher.combine(b)
      case .object(let entries):
        hasher.combine(3)
        for (k, v) in entries {
          hasher.combine(k)
          hasher.combine(v)
        }
      }
    }
  }

  /// The local the engine binds the payload to.
  public static let eventLocal = "$event"

  /// Fields in insertion order.
  public private(set) var fields: [(String, Value)] = []

  public init(_ fields: [(String, Value)] = []) { self.fields = fields }

  public static func == (lhs: InteractionEvent, rhs: InteractionEvent) -> Bool {
    lhs.fields.count == rhs.fields.count
      && zip(lhs.fields, rhs.fields).allSatisfy { $0.0 == $1.0 && $0.1 == $1.1 }
  }

  public func hash(into hasher: inout Hasher) {
    for (k, v) in fields {
      hasher.combine(k)
      hasher.combine(v)
    }
  }

  /// The serialized `LiteralStruct` of `fields` (what a host function receives as its event).
  public func encodeFields() -> Data {
    var out = Data()
    for (name, value) in fields {
      Self.writeMapEntry(&out, key: name, value: Self.encodeValue(value))
    }
    return out
  }

  /// The serialized `LiteralStruct {"$event": <fields>}` merged into a row scope.
  public func encodeScope() -> Data {
    var value = Data()
    Self.writeTag(&value, field: Self.literalStructValue, wire: Self.wireLen)
    Self.writeBytes(&value, encodeFields())
    var out = Data()
    Self.writeMapEntry(&out, key: Self.eventLocal, value: value)
    return out
  }

  /// `rowScope` with this event bound as `$event`.
  public func merged(into rowScope: Data) -> Data { rowScope + encodeScope() }

  /// The `$event` fields struct inside a merged scope (the last `$event` entry wins, as protobuf
  /// map merging does), or nil when the scope carries none.
  public static func extractFields(fromScope scope: Data) -> Data? {
    var found: Data?
    forEachField([UInt8](scope)) { field, wire, payload in
      guard field == 1, wire == wireLen, let entry = payload else { return }
      var key: String?
      var value: [UInt8]?
      forEachField(entry) { f, w, p in
        guard w == wireLen, let p else { return }
        if f == 1 { key = String(decoding: p, as: UTF8.self) } else if f == 2 { value = p }
      }
      guard key == eventLocal, let value else { return }
      forEachField(value) { f, w, p in
        if f == literalStructValue, w == wireLen, let p { found = Data(p) }
      }
    }
    return found
  }

  // LiteralValue field numbers (layout.proto).
  private static let literalString = 1
  private static let literalDouble = 2
  private static let literalBool = 3
  private static let literalStructValue = 6
  private static let wireVarint = 0
  private static let wireFixed64 = 1
  private static let wireLen = 2
  private static let wireFixed32 = 5

  private static func encodeValue(_ value: Value) -> Data {
    var out = Data()
    switch value {
    case .string(let s):
      writeTag(&out, field: literalString, wire: wireLen)
      writeBytes(&out, Data(s.utf8))
    case .bool(let b):
      writeTag(&out, field: literalBool, wire: wireVarint)
      writeVarint(&out, b ? 1 : 0)
    case .number(let d):
      writeTag(&out, field: literalDouble, wire: wireFixed64)
      var bits = d.bitPattern.littleEndian
      withUnsafeBytes(of: &bits) { out.append(contentsOf: $0) }
    case .object(let entries):
      var nested = Data()
      for (name, nestedVal) in entries {
        writeMapEntry(&nested, key: name, value: encodeValue(nestedVal))
      }
      writeTag(&out, field: literalStructValue, wire: wireLen)
      writeBytes(&out, nested)
    }
    return out
  }

  private static func writeMapEntry(_ out: inout Data, key: String, value: Data) {
    var entry = Data()
    writeTag(&entry, field: 1, wire: wireLen)
    writeBytes(&entry, Data(key.utf8))
    writeTag(&entry, field: 2, wire: wireLen)
    writeBytes(&entry, value)
    writeTag(&out, field: 1, wire: wireLen)
    writeBytes(&out, entry)
  }

  private static func writeTag(_ out: inout Data, field: Int, wire: Int) {
    writeVarint(&out, UInt64((field << 3) | wire))
  }

  private static func writeBytes(_ out: inout Data, _ bytes: Data) {
    writeVarint(&out, UInt64(bytes.count))
    out.append(bytes)
  }

  private static func writeVarint(_ out: inout Data, _ v: UInt64) {
    var x = v
    while x >= 0x80 {
      out.append(UInt8(x & 0x7F) | 0x80)
      x >>= 7
    }
    out.append(UInt8(x))
  }

  private static func readVarint(_ bytes: [UInt8], _ i: inout Int) -> UInt64? {
    var result: UInt64 = 0
    var shift: UInt64 = 0
    while i < bytes.count, shift < 64 {
      let b = bytes[i]
      i += 1
      result |= UInt64(b & 0x7F) << shift
      if b & 0x80 == 0 { return result }
      shift += 7
    }
    return nil
  }

  /// Calls `visit` for each top-level field; `payload` is set for length-delimited ones.
  private static func forEachField(
    _ bytes: [UInt8], _ visit: (Int, Int, [UInt8]?) -> Void
  ) {
    var i = 0
    while i < bytes.count {
      guard let tag = readVarint(bytes, &i) else { return }
      let field = Int(tag >> 3)
      switch Int(tag & 7) {
      case wireVarint:
        guard readVarint(bytes, &i) != nil else { return }
        visit(field, wireVarint, nil)
      case wireFixed64:
        i += 8
        visit(field, wireFixed64, nil)
      case wireFixed32:
        i += 4
        visit(field, wireFixed32, nil)
      case wireLen:
        guard let len = readVarint(bytes, &i), len <= UInt64(bytes.count - i) else { return }
        let end = i + Int(len)
        visit(field, wireLen, Array(bytes[i..<end]))
        i = end
      default:
        return
      }
    }
  }
}
