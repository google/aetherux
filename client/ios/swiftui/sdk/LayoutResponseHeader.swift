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

/// The few `LayoutResponse` fields the client reads before handing the envelope to the core.
///
/// `applyLayoutAndDerive` used to decode the whole `LayoutResponse` on the main thread for
/// `styles_hash`, `tokens_hash` and the inline `tokens` -- copying `visual_tree`, `styles` and
/// `initial_entities` and allocating every `state_delta` operation along the way, immediately
/// before the core parsed the same bytes for real. This reader scans the top-level wire records,
/// keeps the three fields it wants and steps over every other field by its length without copying
/// it, so the read does not scale with the screen.
///
/// It is a deliberately tiny protobuf wire scanner rather than a call into the core: the SDK links
/// no protobuf runtime, and handing the whole envelope across UniFFI would copy it once more on
/// the main thread just to read three short fields. The field numbers are those of
/// `LayoutResponse` in `protocol/layout.proto`; `InputAndThemeTests` pins them against the
/// generated type.
public struct LayoutResponseHeader: Equatable {
  /// `LayoutResponse.lfh` (field 1), the layout's hash; empty when absent. A bare `UIScreen`'s
  /// field 1 is its `screen_id`, which reads as an `lfh` here, as it does on Android.
  public var lfh = ""
  /// `LayoutResponse.styles_hash` (field 5).
  public var stylesHash = ""
  /// `LayoutResponse.tokens` (field 6): the inlined `DesignTokens` bundle, `nil` when the server
  /// left it out.
  public var tokens: Data? = nil
  /// `LayoutResponse.tokens_hash` (field 7).
  public var tokensHash = ""
  /// `LayoutResponse.is_trusted` (field 18), honored when `lfh` begins with `"lfh"` so a bare
  /// `UIScreen` payload (where field 18 is `prefetch_default`) is never treated as a trusted
  /// `LayoutResponse` envelope.
  public var isTrusted = false

  public init() {}

  /// Reads the header of a serialized `LayoutResponse`; `nil` when `bytes` is not valid protobuf
  /// wire data (a truncated or corrupt buffer, or one of the three fields with the wrong wire type
  /// or invalid UTF-8). A bare `UIScreen` payload without fields 5-7 decodes with empty header
  /// fields, so the caller treats it as having no envelope hashes or inline tokens.
  public init?(layoutBytes bytes: Data) {
    var scanner = WireScanner(bytes)
    var rawIsTrusted = false
    while !scanner.isAtEnd {
      guard let key = scanner.varint() else { return nil }
      let fieldNumber = key >> 3
      let wireType = Int(key & 0x7)
      switch fieldNumber {
      case 1 where wireType == 2:
        guard let value = scanner.lengthDelimited() else { return nil }
        lfh = String(bytes: value, encoding: .utf8) ?? ""
      case 5, 6, 7:
        guard wireType == 2, let value = scanner.lengthDelimited() else { return nil }
        if fieldNumber == 6 {
          tokens = Data(value)
        } else {
          guard let text = String(bytes: value, encoding: .utf8) else { return nil }
          if fieldNumber == 5 { stylesHash = text } else { tokensHash = text }
        }
      case 18 where wireType == 0:
        guard let value = scanner.varint() else { return nil }
        rawIsTrusted = (value != 0)
      default:
        guard fieldNumber != 0, scanner.skip(wireType: wireType, fieldNumber: fieldNumber) else {
          return nil
        }
      }
    }
    isTrusted = rawIsTrusted && lfh.hasPrefix("lfh")
  }
}

/// Steps through protobuf wire records without decoding the values it skips.
private struct WireScanner {
  private let bytes: Data
  private var pos: Data.Index

  init(_ bytes: Data) {
    self.bytes = bytes
    self.pos = bytes.startIndex
  }

  var isAtEnd: Bool { pos >= bytes.endIndex }

  mutating func varint() -> UInt64? {
    var result: UInt64 = 0
    var shift: UInt64 = 0
    while pos < bytes.endIndex, shift < 64 {
      let byte = bytes[pos]
      pos += 1
      result |= UInt64(byte & 0x7F) << shift
      if byte & 0x80 == 0 { return result }
      shift += 7
    }
    return nil
  }

  mutating func lengthDelimited() -> Data? {
    guard let length = varint(), length <= UInt64(bytes.endIndex - pos) else { return nil }
    let end = pos + Int(length)
    defer { pos = end }
    return bytes[pos..<end]
  }

  private mutating func advance(_ count: Int) -> Bool {
    guard bytes.endIndex - pos >= count else { return false }
    pos += count
    return true
  }

  /// Skips one value of `wireType`; a group is skipped through its matching end-group record.
  mutating func skip(wireType: Int, fieldNumber: UInt64) -> Bool {
    switch wireType {
    case 0: return varint() != nil
    case 1: return advance(8)
    case 2: return lengthDelimited() != nil
    case 3:
      while !isAtEnd {
        guard let key = varint() else { return false }
        let nestedType = Int(key & 0x7)
        if nestedType == 4 { return key >> 3 == fieldNumber }
        guard skip(wireType: nestedType, fieldNumber: key >> 3) else { return false }
      }
      return false
    case 5: return advance(4)
    default: return false
    }
  }
}
