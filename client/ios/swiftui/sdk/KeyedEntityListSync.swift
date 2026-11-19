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

/// Keeps an entity set in a `StateStore` in step with an app-owned list, sending only what changed.
///
/// The app hands over its whole list on every update -- the way it would pass a list to a keyed
/// `LazyVStack` -- and `diff(_:)` works out the serialized `StateDelta`:
/// - **Entities.** A key the store has not seen is written with all of its properties. A key it has
///   seen is skipped when the item is equal (`==`); otherwise only the properties whose values
///   changed are written.
/// - **Membership and order.** No set op when the key sequence is unchanged; `.add` for a pure tail
///   append; `.remove` for a pure removal when listing the removed keys is no larger than listing
///   the survivors; otherwise one `.replace` with the new key sequence, which the repeater
///   reconciles by key (moved items keep their nodes).
/// - **Eviction.** Entities whose keys left the list are deleted from the store and forgotten here,
///   so nothing is retained for keys that may never return, and a key that does return is written
///   in full.
///
/// Property values are `String`, `Bool`, or numeric (`Int`, `Int64`, `Double`, `Float`, `NSNumber`,
/// sent as a double), the scalar `LiteralValue` kinds. The delta is encoded here directly (the SDK
/// carries no protobuf runtime).
///
/// Not thread-safe: call from the thread that applies the deltas.
public final class KeyedEntityListSync<T: Equatable>: @unchecked Sendable {

  /// The kind of set op a `diff(_:)` emitted, for callers and tests.
  public enum SetChange: Equatable, Sendable {
    case none
    case add
    case remove
    case replace
  }

  /// What the last `diff(_:)` produced.
  public final class Stats: @unchecked Sendable {
    public internal(set) var setChange: SetChange = .none
    public internal(set) var entitiesWritten: Int = 0
    public internal(set) var entitiesDeleted: Int = 0
    /// Property names written per entity in the last diff, keyed by bare entity id.
    public internal(set) var writtenProperties: [String: Set<String>] = [:]
    /// The set op's record keys (`type:id`), in order.
    public internal(set) var setKeys: [String] = []

    public init() {}
  }

  /// Zero-allocation writer for encoding entity properties directly into the `StateDelta` buffer
  /// without allocating an intermediate `[String: Any]` dictionary per row.
  public final class PropertyWriter {
    fileprivate var propsWritten: Int = 0
    fileprivate var recordNames: Bool = false
    fileprivate var scratchNames: Set<String> = []
    fileprivate unowned let owner: KeyedEntityListSync<T>

    fileprivate init(owner: KeyedEntityListSync<T>) {
      self.owner = owner
      self.scratchNames.reserveCapacity(8)
    }

    fileprivate func reset(recordStats: Bool) {
      propsWritten = 0
      recordNames = recordStats
      if recordStats {
        scratchNames.removeAll(keepingCapacity: true)
      }
    }

    public func putString(_ name: String, _ value: String) {
      let entryLenPos = owner.deltaBuf.beginSubmessage(KeyedEntityWire.tagOpEntityProperties)
      owner.deltaBuf.writeStringField(KeyedEntityWire.tagMapKey, name)
      let valLenPos = owner.deltaBuf.beginSubmessage(KeyedEntityWire.tagMapValue)
      owner.deltaBuf.writeStringField(KeyedEntityWire.tagLiteralString, value)
      owner.deltaBuf.endSubmessage(valLenPos)
      owner.deltaBuf.endSubmessage(entryLenPos)
      propsWritten += 1
      if recordNames { scratchNames.insert(name) }
    }

    public func putInt(_ name: String, _ value: Int) {
      putDouble(name, Double(value))
    }

    public func putLong(_ name: String, _ value: Int64) {
      putDouble(name, Double(value))
    }

    public func putDouble(_ name: String, _ value: Double) {
      let entryLenPos = owner.deltaBuf.beginSubmessage(KeyedEntityWire.tagOpEntityProperties)
      owner.deltaBuf.writeStringField(KeyedEntityWire.tagMapKey, name)
      owner.deltaBuf.writeMapDoubleValue(value.bitPattern)
      owner.deltaBuf.endSubmessage(entryLenPos)
      propsWritten += 1
      if recordNames { scratchNames.insert(name) }
    }

    public func putBoolean(_ name: String, _ value: Bool) {
      let entryLenPos = owner.deltaBuf.beginSubmessage(KeyedEntityWire.tagOpEntityProperties)
      owner.deltaBuf.writeStringField(KeyedEntityWire.tagMapKey, name)
      owner.deltaBuf.writeMapBoolValue(value)
      owner.deltaBuf.endSubmessage(entryLenPos)
      propsWritten += 1
      if recordNames { scratchNames.insert(name) }
    }
  }

  private let setId: String
  private let entityType: String
  private let keyOf: (T) -> String
  private let propertiesOf: ((T) -> [String: Any])?
  private let encodeDiff: ((PropertyWriter, T, T?) -> Void)?
  private let recordStatsByDefault: Bool

  private var prevKeys: [String] = []
  private var prevItems: [T] = []
  private var prevByKey: [String: T] = [:]
  private var scratchByKey: [String: T] = [:]
  private let setIdFieldBytes: [UInt8]
  private let entityTypeFieldBytes: [UInt8]
  private let entityPrefixBytes: [UInt8]
  fileprivate let deltaBuf = KeyedEntityProtoBuf(initialCapacity: 16384)
  private lazy var propWriter = PropertyWriter(owner: self)
  private var cachedPropKeys: Set<String>?

  /// Details of the last `diff(_:)`.
  public let lastStats = Stats()

  /// The number of items currently tracked (the last list passed to `diff(_:)` or `reset(_:)`).
  public var size: Int { prevKeys.count }

  private init(
    setId: String,
    entityType: String,
    keyOf: @escaping (T) -> String,
    propertiesOf: ((T) -> [String: Any])?,
    encodeDiff: ((PropertyWriter, T, T?) -> Void)?,
    recordStatsByDefault: Bool
  ) {
    self.setId = setId
    self.entityType = entityType
    self.keyOf = keyOf
    self.propertiesOf = propertiesOf
    self.encodeDiff = encodeDiff
    self.recordStatsByDefault = recordStatsByDefault
    self.setIdFieldBytes = KeyedEntityWire.encodeLenFieldBytes(
      field: KeyedEntityWire.opSetId, payload: Array(setId.utf8))
    self.entityTypeFieldBytes = KeyedEntityWire.encodeLenFieldBytes(
      field: KeyedEntityWire.opEntityType, payload: Array(entityType.utf8))
    self.entityPrefixBytes = Array("\(entityType):".utf8)
  }

  /// Creates a `KeyedEntityListSync` that extracts entity properties via `propertiesOf`.
  public convenience init(
    setId: String,
    entityType: String,
    keyOf: @escaping (T) -> String,
    propertiesOf: @escaping (T) -> [String: Any]
  ) {
    self.init(
      setId: setId,
      entityType: entityType,
      keyOf: keyOf,
      propertiesOf: propertiesOf,
      encodeDiff: nil,
      recordStatsByDefault: true
    )
  }

  /// Creates a zero-allocation `KeyedEntityListSync` that writes new or changed properties
  /// directly into the `StateDelta` buffer via `PropertyWriter` without allocating a dictionary
  /// per row.
  public convenience init(
    setId: String,
    entityType: String,
    keyOf: @escaping (T) -> String,
    recordStats: Bool = false,
    encodeDiff: @escaping (PropertyWriter, T, T?) -> Void
  ) {
    self.init(
      setId: setId,
      entityType: entityType,
      keyOf: keyOf,
      propertiesOf: nil,
      encodeDiff: encodeDiff,
      recordStatsByDefault: recordStats
    )
  }

  /// Records `items` as already present in the store (for example after a mount that wrote them
  /// with the layout), without producing a delta.
  public func reset(_ items: [T]) {
    prevByKey.removeAll(keepingCapacity: true)
    let n = items.count
    var keys: [String] = []
    keys.reserveCapacity(n)
    var snapshot: [T] = []
    snapshot.reserveCapacity(n)
    for item in items {
      let key = keyOf(item)
      keys.append(key)
      snapshot.append(item)
      prevByKey[key] = item
    }
    prevKeys = keys
    prevItems = snapshot
  }

  /// Forgets everything; the next `diff(_:)` writes every item in full.
  public func clear() {
    prevByKey.removeAll()
    scratchByKey.removeAll()
    prevKeys.removeAll()
    prevItems.removeAll()
  }

  /// Applies the delta for `items` to `store`; returns whether anything changed (the caller then
  /// notifies the viewport of `setId`, e.g. via `AetherHostState.applyChangedKeysFast`).
  @discardableResult
  public func sync(store: StateStore, items: [T]) -> Bool {
    guard let bytes = diffInternal(items, recordStats: false) else { return false }
    _ = store.applyStateDelta(bytes: bytes)
    return true
  }

  /// Convenience overload applying the delta to an `ObservableStateStore`.
  @discardableResult
  public func sync(store: ObservableStateStore, items: [T]) -> Bool {
    guard let bytes = diffInternal(items, recordStats: false) else { return false }
    _ = store.applyStateDelta(deltaBytes: bytes)
    return true
  }

  /// The serialized `StateDelta` that turns the store's copy of the previous list into `items`, or
  /// `nil` when nothing changed. Updates the tracked list as if the delta were applied.
  public func diff(_ items: [T]) -> Data? {
    diffInternal(items, recordStats: recordStatsByDefault)
  }

  private func diffInternal(_ items: [T], recordStats: Bool) -> Data? {
    let stats = lastStats
    stats.setChange = .none
    stats.entitiesWritten = 0
    stats.entitiesDeleted = 0
    if !stats.writtenProperties.isEmpty {
      stats.writtenProperties.removeAll(keepingCapacity: true)
    }
    if !stats.setKeys.isEmpty {
      stats.setKeys.removeAll(keepingCapacity: true)
    }

    deltaBuf.reset()
    let n = items.count
    let oldKeys = prevKeys
    let oldItems = prevItems

    // Fast path for in-place list updates (same length and identical key sequence, e.g. updating
    // every 10th row or an unchanged list): avoids allocating/populating a new Dictionary and
    // skips keyOf(item) on equal items.
    if n > 0 && n == oldKeys.count && n == oldItems.count {
      var mismatchIdx = -1
      var anyChanged = false
      for i in 0..<n {
        let item = items[i]
        let prev = oldItems[i]
        if prev == item { continue }
        let key = keyOf(item)
        if key != oldKeys[i] {
          mismatchIdx = i
          break
        }
        anyChanged = true
        encodeEntityDiff(
          delta: deltaBuf, key: key, item: item, prev: prev, recordStats: recordStats)
        prevByKey[key] = item
      }
      if mismatchIdx == -1 {
        if anyChanged {
          prevItems = items
        }
        return deltaBuf.len == 0 ? nil : deltaBuf.toData()
      }
      // Key sequence diverged at mismatchIdx: reset delta and fall through to general path.
      deltaBuf.reset()
      stats.entitiesWritten = 0
      if !stats.writtenProperties.isEmpty {
        stats.writtenProperties.removeAll(keepingCapacity: true)
      }
      for i in 0..<mismatchIdx {
        prevByKey[oldKeys[i]] = oldItems[i]
      }
    }

    var nextKeys: [String] = []
    nextKeys.reserveCapacity(n)
    var nextItems: [T] = []
    nextItems.reserveCapacity(n)
    scratchByKey.removeAll(keepingCapacity: true)
    if scratchByKey.capacity < n {
      scratchByKey.reserveCapacity(n)
    }

    for i in 0..<n {
      let item = items[i]
      nextItems.append(item)
      if i < oldItems.count && oldItems[i] == item {
        let key = oldKeys[i]
        nextKeys.append(key)
        scratchByKey[key] = item
        continue
      }
      let key = keyOf(item)
      nextKeys.append(key)
      scratchByKey[key] = item
      if let prev = prevByKey[key] {
        if prev != item {
          encodeEntityDiff(
            delta: deltaBuf, key: key, item: item, prev: prev, recordStats: recordStats)
        }
      } else {
        encodeEntityDiff(delta: deltaBuf, key: key, item: item, prev: nil, recordStats: recordStats)
      }
    }

    var removed: [String] = []
    if !oldKeys.isEmpty {
      for key in oldKeys where scratchByKey[key] == nil {
        removed.append(key)
      }
    }
    writeSetOp(
      delta: deltaBuf, prev: oldKeys, next: nextKeys, removed: removed, recordStats: recordStats)
    // Delete after the membership op so the set never names a record that is gone.
    for key in removed {
      let opLenPos = deltaBuf.beginSubmessage(KeyedEntityWire.tagDeltaOperations)
      deltaBuf.writeVarintField(KeyedEntityWire.tagOpField, UInt64(KeyedEntityWire.patchOpRemove))
      deltaBuf.writeStringField(KeyedEntityWire.tagOpEntityId, key)
      deltaBuf.write(entityTypeFieldBytes)
      deltaBuf.endSubmessage(opLenPos)
      stats.entitiesDeleted += 1
    }

    prevKeys = nextKeys
    prevItems = nextItems
    swap(&prevByKey, &scratchByKey)
    return deltaBuf.len == 0 ? nil : deltaBuf.toData()
  }

  private func encodeEntityDiff(
    delta: KeyedEntityProtoBuf,
    key: String,
    item: T,
    prev: T?,
    recordStats: Bool
  ) {
    if let customEncoder = encodeDiff {
      let opStart = delta.len
      let opLenPos = delta.beginSubmessage(KeyedEntityWire.tagDeltaOperations)
      delta.writeVarintField(KeyedEntityWire.tagOpField, UInt64(KeyedEntityWire.patchOpReplace))
      delta.writeStringField(KeyedEntityWire.tagOpEntityId, key)
      let writer = propWriter
      writer.reset(recordStats: recordStats)
      customEncoder(writer, item, prev)
      if writer.propsWritten == 0 {
        delta.len = opStart
        return
      }
      delta.write(entityTypeFieldBytes)
      delta.endSubmessage(opLenPos)
      lastStats.entitiesWritten += 1
      if recordStats {
        let names = writer.scratchNames
        let keySet: Set<String>
        if let cached = cachedPropKeys, cached == names {
          keySet = cached
        } else {
          cachedPropKeys = names
          keySet = names
        }
        lastStats.writtenProperties[key] = keySet
      }
      return
    }

    guard let propsFn = propertiesOf else { return }
    if let prev {
      let before = propsFn(prev)
      let after = propsFn(item)
      var changed: [String: Any] = [:]
      for (name, value) in after {
        if !KeyedEntityWire.literalValuesEqual(before[name], value) {
          changed[name] = value
        }
      }
      if !changed.isEmpty {
        writeEntityOp(delta: delta, key: key, props: changed, recordStats: recordStats)
      }
    } else {
      writeEntityOp(delta: delta, key: key, props: propsFn(item), recordStats: recordStats)
    }
  }

  private func writeEntityOp(
    delta: KeyedEntityProtoBuf,
    key: String,
    props: [String: Any],
    recordStats: Bool
  ) {
    let opLenPos = delta.beginSubmessage(KeyedEntityWire.tagDeltaOperations)
    delta.writeVarintField(KeyedEntityWire.tagOpField, UInt64(KeyedEntityWire.patchOpReplace))
    delta.writeStringField(KeyedEntityWire.tagOpEntityId, key)
    let sortedKeys = props.keys.sorted()
    for name in sortedKeys {
      guard let value = props[name] else { continue }
      let entryLenPos = delta.beginSubmessage(KeyedEntityWire.tagOpEntityProperties)
      delta.writeStringField(KeyedEntityWire.tagMapKey, name)
      KeyedEntityWire.encodeLiteralField(out: delta, value: value)
      delta.endSubmessage(entryLenPos)
    }
    delta.write(entityTypeFieldBytes)
    delta.endSubmessage(opLenPos)
    lastStats.entitiesWritten += 1
    if recordStats {
      let propKeys = Set(sortedKeys)
      let keySet: Set<String>
      if let cached = cachedPropKeys, cached == propKeys {
        keySet = cached
      } else {
        cachedPropKeys = propKeys
        keySet = propKeys
      }
      lastStats.writtenProperties[key] = keySet
    }
  }

  private func writeSetOp(
    delta: KeyedEntityProtoBuf,
    prev: [String],
    next: [String],
    removed: [String],
    recordStats: Bool
  ) {
    if prev == next { return }
    let kind: SetChange
    let keys: ArraySlice<String>
    if !prev.isEmpty && removed.isEmpty && next.count > prev.count
      && next[0..<prev.count].elementsEqual(prev)
    {
      // Pure tail append: every previous key is still first, in order.
      kind = .add
      keys = next[prev.count..<next.count]
    } else if !removed.isEmpty && (prev.count - removed.count == next.count)
      && removed.count <= next.count && KeyedEntityWire.isOrderedSubsequence(prev: prev, next: next)
    {
      // Pure removal: the survivors keep their order and nothing was inserted.
      kind = .remove
      keys = removed[...]
    } else {
      kind = .replace
      keys = next[...]
    }

    let opLenPos = delta.beginSubmessage(KeyedEntityWire.tagDeltaOperations)
    let opType: Int
    switch kind {
    case .add: opType = KeyedEntityWire.patchOpAdd
    case .remove: opType = KeyedEntityWire.patchOpRemove
    case .replace, .none: opType = KeyedEntityWire.patchOpReplace
    }
    delta.writeVarintField(KeyedEntityWire.tagOpField, UInt64(opType))
    delta.write(setIdFieldBytes)
    for key in keys {
      delta.writePrefixedStringField(
        KeyedEntityWire.tagOpEntityIds, prefix: entityPrefixBytes, key)
      if recordStats {
        lastStats.setKeys.append("\(entityType):\(key)")
      }
    }
    delta.endSubmessage(opLenPos)
    lastStats.setChange = kind
  }
}

private enum KeyedEntityWire {
  static let deltaOperations = 3
  static let opField = 1
  static let opEntityId = 8
  static let opSetId = 9
  static let opEntityProperties = 11
  static let opEntityIds = 12
  static let opEntityType = 16
  static let mapKey = 1
  static let mapValue = 2
  static let literalString = 1
  static let literalDouble = 2
  static let literalBool = 3

  static let patchOpReplace = 0
  static let patchOpAdd = 1
  static let patchOpRemove = 2

  static let wireVarint = 0
  static let wireFixed64 = 1
  static let wireLen = 2

  static let tagDeltaOperations = UInt8((deltaOperations << 3) | wireLen)
  static let tagOpField = UInt8((opField << 3) | wireVarint)
  static let tagOpEntityId = UInt8((opEntityId << 3) | wireLen)
  static let tagOpEntityProperties = UInt8((opEntityProperties << 3) | wireLen)
  static let tagOpEntityIds = UInt8((opEntityIds << 3) | wireLen)
  static let tagMapKey = UInt8((mapKey << 3) | wireLen)
  static let tagMapValue = UInt8((mapValue << 3) | wireLen)
  static let tagLiteralString = UInt8((literalString << 3) | wireLen)
  static let tagLiteralDouble = UInt8((literalDouble << 3) | wireFixed64)
  static let tagLiteralBool = UInt8((literalBool << 3) | wireVarint)

  static func isOrderedSubsequence(prev: [String], next: [String]) -> Bool {
    var j = 0
    for key in prev {
      if j < next.count && next[j] == key {
        j += 1
      }
    }
    return j == next.count
  }

  static func literalValuesEqual(_ a: Any?, _ b: Any) -> Bool {
    guard let a else { return false }
    if let sa = a as? String, let sb = b as? String {
      return sa == sb
    }
    if let ba = a as? Bool, let bb = b as? Bool {
      return ba == bb
    }
    if let da = asDouble(a), let db = asDouble(b) {
      return da.bitPattern == db.bitPattern
    }
    return false
  }

  static func asDouble(_ value: Any) -> Double? {
    if value is Bool { return nil }
    switch value {
    case let d as Double: return d
    case let i as Int: return Double(i)
    case let i64 as Int64: return Double(i64)
    case let i32 as Int32: return Double(i32)
    case let f as Float: return Double(f)
    case let u as UInt: return Double(u)
    case let n as NSNumber: return n.doubleValue
    default: return nil
    }
  }

  static func encodeLiteralField(out: KeyedEntityProtoBuf, value: Any) {
    if let s = value as? String {
      let valLenPos = out.beginSubmessage(tagMapValue)
      out.writeStringField(tagLiteralString, s)
      out.endSubmessage(valLenPos)
    } else if let b = value as? Bool {
      out.writeMapBoolValue(b)
    } else if let d = asDouble(value) {
      out.writeMapDoubleValue(d.bitPattern)
    } else {
      preconditionFailure(
        "Unsupported entity property value \(type(of: value)); use String, Bool, or Number"
      )
    }
  }

  static func encodeLenFieldBytes(field: Int, payload: [UInt8]) -> [UInt8] {
    let out = KeyedEntityProtoBuf(initialCapacity: payload.count + 8)
    writeVarint(out: out, v: UInt64((field << 3) | wireLen))
    writeVarint(out: out, v: UInt64(payload.count))
    out.write(payload)
    return Array(out.buf[0..<out.len])
  }

  static func writeVarint(out: KeyedEntityProtoBuf, v: UInt64) {
    var x = v
    while (x & ~0x7F) != 0 {
      out.writeByte(UInt8((x & 0x7F) | 0x80))
      x >>= 7
    }
    out.writeByte(UInt8(x))
  }
}

private final class KeyedEntityProtoBuf {
  var buf: [UInt8]
  var len: Int = 0

  init(initialCapacity: Int) {
    self.buf = [UInt8](repeating: 0, count: max(initialCapacity, 64))
  }

  func reset() {
    len = 0
  }

  @inline(__always)
  func ensureCapacity(_ minCapacity: Int) {
    if minCapacity <= buf.count { return }
    var cap = buf.count
    while cap < minCapacity { cap <<= 1 }
    buf.reserveCapacity(cap)
    buf.append(contentsOf: repeatElement(0, count: cap - buf.count))
  }

  @inline(__always)
  func writeByte(_ b: UInt8) {
    ensureCapacity(len + 1)
    buf[len] = b
    len += 1
  }

  @inline(__always)
  func write(_ src: [UInt8]) {
    let count = src.count
    if count == 0 { return }
    ensureCapacity(len + count)
    for i in 0..<count {
      buf[len + i] = src[i]
    }
    len += count
  }

  /// Writes `tagByte` and reserves 1 byte for the submessage payload length (covering the common
  /// `< 128` byte case with zero copies). Call `endSubmessage(_:)` with the returned position.
  @inline(__always)
  func beginSubmessage(_ tagByte: UInt8) -> Int {
    ensureCapacity(len + 2)
    buf[len] = tagByte
    len += 1
    let lenPos = len
    len += 1
    return lenPos
  }

  /// Completes a submessage started by `beginSubmessage(_:)`. If the payload reached 128+ bytes,
  /// shifts the payload in place by 1–4 bytes to fit the multi-byte varint length.
  @inline(__always)
  func endSubmessage(_ lenPos: Int) {
    let payloadLen = len - (lenPos + 1)
    if payloadLen < 0x80 {
      buf[lenPos] = UInt8(payloadLen)
    } else {
      patchMultiByteLen(lenPos: lenPos, payloadLen: payloadLen)
    }
  }

  private func patchMultiByteLen(lenPos: Int, payloadLen: Int) {
    let varintBytes: Int
    if payloadLen < (1 << 14) {
      varintBytes = 2
    } else if payloadLen < (1 << 21) {
      varintBytes = 3
    } else if payloadLen < (1 << 28) {
      varintBytes = 4
    } else {
      varintBytes = 5
    }
    let extra = varintBytes - 1
    ensureCapacity(len + extra)
    buf.withUnsafeMutableBufferPointer { ptr in
      guard let base = ptr.baseAddress else { return }
      _ = memmove(
        base.advanced(by: lenPos + varintBytes),
        base.advanced(by: lenPos + 1),
        payloadLen
      )
    }
    len += extra
    var x = payloadLen
    var p = lenPos
    while (x & ~0x7F) != 0 {
      buf[p] = UInt8((x & 0x7F) | 0x80)
      p += 1
      x >>= 7
    }
    buf[p] = UInt8(x)
  }

  @inline(__always)
  func writeVarintField(_ tagByte: UInt8, _ v: UInt64) {
    ensureCapacity(len + 11)
    var p = len
    buf[p] = tagByte
    p += 1
    var x = v
    while (x & ~0x7F) != 0 {
      buf[p] = UInt8((x & 0x7F) | 0x80)
      p += 1
      x >>= 7
    }
    buf[p] = UInt8(x)
    p += 1
    len = p
  }

  @inline(__always)
  func writeStringField(_ tagByte: UInt8, _ s: String) {
    let lenPos = beginSubmessage(tagByte)
    writeUtf8(s)
    endSubmessage(lenPos)
  }

  @inline(__always)
  func writePrefixedStringField(_ tagByte: UInt8, prefix: [UInt8], _ s: String) {
    let lenPos = beginSubmessage(tagByte)
    write(prefix)
    writeUtf8(s)
    endSubmessage(lenPos)
  }

  @inline(__always)
  func writeMapDoubleValue(_ bits: UInt64) {
    ensureCapacity(len + 11)
    var p = len
    buf[p] = KeyedEntityWire.tagMapValue
    buf[p + 1] = 9
    buf[p + 2] = KeyedEntityWire.tagLiteralDouble
    buf[p + 3] = UInt8(truncatingIfNeeded: bits)
    buf[p + 4] = UInt8(truncatingIfNeeded: bits >> 8)
    buf[p + 5] = UInt8(truncatingIfNeeded: bits >> 16)
    buf[p + 6] = UInt8(truncatingIfNeeded: bits >> 24)
    buf[p + 7] = UInt8(truncatingIfNeeded: bits >> 32)
    buf[p + 8] = UInt8(truncatingIfNeeded: bits >> 40)
    buf[p + 9] = UInt8(truncatingIfNeeded: bits >> 48)
    buf[p + 10] = UInt8(truncatingIfNeeded: bits >> 56)
    p += 11
    len = p
  }

  @inline(__always)
  func writeMapBoolValue(_ v: Bool) {
    ensureCapacity(len + 4)
    let p = len
    buf[p] = KeyedEntityWire.tagMapValue
    buf[p + 1] = 2
    buf[p + 2] = KeyedEntityWire.tagLiteralBool
    buf[p + 3] = v ? 1 : 0
    len = p + 4
  }

  @inline(__always)
  func writeUtf8(_ s: String) {
    var str = s
    str.withUTF8 { utf8 in
      let count = utf8.count
      if count == 0 { return }
      ensureCapacity(len + count)
      buf.withUnsafeMutableBufferPointer { dst in
        guard let dstBase = dst.baseAddress, let srcBase = utf8.baseAddress else { return }
        dstBase.advanced(by: len).update(from: srcBase, count: count)
      }
      len += count
    }
  }

  func toData() -> Data {
    buf.withUnsafeBufferPointer { ptr in
      guard let base = ptr.baseAddress else { return Data() }
      return Data(bytes: base, count: len)
    }
  }
}
