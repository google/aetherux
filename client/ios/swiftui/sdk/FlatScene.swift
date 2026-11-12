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

/// Array kind constants and string-slice helper for `c_upb_flat_scene_*` (`core/src/c_node_tree.rs`).
internal enum FlatSceneBridge {
  static let ARRAY_PAINT_OPS: Int32 = 0
  static let ARRAY_GLYPH_RUNS: Int32 = 1
  static let ARRAY_GLYPH_IDS: Int32 = 2
  static let ARRAY_GLYPH_POSITIONS: Int32 = 3
  static let ARRAY_HIT_REGIONS: Int32 = 4
  static let ARRAY_A11Y_NODES: Int32 = 5
  static let ARRAY_HYBRID_MOUNTS: Int32 = 6
  static let ARRAY_STRINGS: Int32 = 7
  static let ARRAY_LOGGED_NODES: Int32 = 8
  /// Every laid-out node's border box, `INTS_PER_NODE_BOUNDS` ints each. Read only by
  /// `LayoutBoundsProbe` (the layout-bounds conformance tests), never on the render path.
  static let ARRAY_NODE_BOUNDS: Int32 = 9
  /// Nodes with lifecycle or visibility triggers (`FLAT_VISIBILITY_*`),
  /// `INTS_PER_VISIBILITY_NODE` ints each.
  static let ARRAY_VISIBILITY_NODES: Int32 = 10

  static let INTS_PER_HIT_REGION: Int = 7
  static let INTS_PER_A11Y_NODE: Int = 12
  static let INTS_PER_HYBRID_MOUNT: Int = 6
  static let INTS_PER_LOGGED_NODE: Int = 6
  /// `handleLo`, `handleHi`, `l, t, r, b` (float bits, item pixels).
  static let INTS_PER_NODE_BOUNDS: Int = 6
  /// `handleLo`, `handleHi`, `l, t, r, b` (float bits, item pixels), `id` (string index or -1),
  /// `mask` (`FLAT_VISIBILITY_*`).
  static let INTS_PER_VISIBILITY_NODE: Int = 8

  @inline(__always)
  static func flatSceneString(_ ptr: Int64, _ index: Int32) -> String? {
    var len: Int = 0
    guard let raw = c_upb_flat_scene_string_slice(ptr, index, &len) else { return nil }
    if len <= 0 { return "" }
    return String(decoding: UnsafeBufferPointer(start: raw, count: len), as: UTF8.self)
  }
}

/// A Swift copy of one Rust `FlatSceneSnapshot` (`core/src/flat_scene.rs`): the packed display list
/// of one flat list item or screen plus its glyphs, hit regions, accessibility nodes and hybrid
/// mounts.
///
/// ``build(vp:itemHandle:widthPx:density:fontScale:isRtl:dark:activeHandle:)`` copies every array
/// out of the native snapshot and releases it, so a ``FlatScene`` is a plain value that may be read
/// from any thread. Geometry is in item pixels (points when `density == 1.0`), with the origin at
/// the item's top-left corner.
///
/// Packed records (see ``FlatSceneBridge``):
/// - hit region: `l, t, r, b` (float bits), `handleLo`, `handleHi`, `flags` (`HIT_FLAG_*`).
/// - a11y node: `l, t, r, b` (float bits), `handleLo`, `handleHi`, `role` (`A11Y_ROLE_*`), `label`
///   (string index or -1), `testTag` (string index or -1), `heading`, `flags` (`A11Y_FLAG_*`),
///   `description` (string index or -1; set only for TEXT / BUTTON nodes with both shown text and an
///   `a11y_label`, which `label` then does not replace). Nodes are in pre-order, which is the
///   traversal order.
/// - hybrid mount: `handleLo`, `handleHi`, `x, y, w, h` (float bits).
internal final class FlatScene: @unchecked Sendable {
  var widthPx: Int32
  var heightPx: Int32

  var paintOps: [Int32]
  var paintOpsSize: Int

  var glyphRuns: [Int32]
  var glyphRunsSize: Int

  var glyphIds: [Int32]
  var glyphIdsSize: Int

  var glyphPositions: [Float]
  var glyphPositionsSize: Int

  var strings: [String?]
  var stringsSize: Int

  var hitRegions: [Int32]
  var hitRegionsSize: Int

  var a11yNodes: [Int32]
  var a11yNodesSize: Int
  private var a11yLoaded: Bool = true

  var hybridMounts: [Int32]
  var hybridMountsSize: Int

  var loggedNodes: [Int32]
  var loggedNodesSize: Int

  var visibilityNodes: [Int32]
  var visibilityNodesSize: Int

  /// Incremented whenever ``paintOps`` changes in place so ``FlatSceneReplayer`` invalidates cached
  /// paths and gradients.
  internal var revision: Int64 = 0

  /// Bitmask (`FLAT_DIFF_*`) from the latest ``updateFromNative`` / ``updateFromPreDiffedNative``,
  /// or ``FLAT_DIFF_ALL`` for a fresh scene.
  internal var lastDiffMask: Int32 = FlatScene.FLAT_DIFF_ALL

  /// Live native snapshot pointer when retained by ``FlatScreenView`` or ``FlatCanvasHost`` for
  /// lazy string materialization and diff-only updates.
  internal var nativePtr: Int64 = 0

  private var recentStringHashes: [Int64]?
  private var recentStrings: [String?]?
  private var recentStringCursor: Int = 0

  internal var diffMetaScratch = [Int64](repeating: 0, count: 4)
  private var loggedMetadataTable: [[String: String]] = []

  init(
    widthPx: Int32,
    heightPx: Int32,
    paintOps: [Int32],
    glyphRuns: [Int32],
    glyphIds: [Int32],
    glyphPositions: [Float],
    strings: [String?],
    hitRegions: [Int32],
    a11yNodes: [Int32],
    hybridMounts: [Int32],
    loggedNodes: [Int32] = [],
    visibilityNodes: [Int32] = []
  ) {
    self.widthPx = widthPx
    self.heightPx = heightPx
    self.paintOps = paintOps
    self.paintOpsSize = paintOps.count
    self.glyphRuns = glyphRuns
    self.glyphRunsSize = glyphRuns.count
    self.glyphIds = glyphIds
    self.glyphIdsSize = glyphIds.count
    self.glyphPositions = glyphPositions
    self.glyphPositionsSize = glyphPositions.count
    self.strings = strings
    self.stringsSize = strings.count
    self.hitRegions = hitRegions
    self.hitRegionsSize = hitRegions.count
    self.a11yNodes = a11yNodes
    self.a11yNodesSize = a11yNodes.count
    self.hybridMounts = hybridMounts
    self.hybridMountsSize = hybridMounts.count
    self.loggedNodes = loggedNodes
    self.loggedNodesSize = loggedNodes.count
    self.visibilityNodes = visibilityNodes
    self.visibilityNodesSize = visibilityNodes.count
    self.loggedMetadataTable = buildLoggedMetadataTable()
  }

  deinit {
    releaseNative()
  }

  var hitRegionCount: Int {
    hitRegionsSize / FlatSceneBridge.INTS_PER_HIT_REGION
  }

  var a11yNodeCount: Int {
    a11yNodesSize / FlatSceneBridge.INTS_PER_A11Y_NODE
  }

  var hybridMountCount: Int {
    hybridMountsSize / FlatSceneBridge.INTS_PER_HYBRID_MOUNT
  }

  var loggedNodeCount: Int {
    loggedNodesSize / FlatSceneBridge.INTS_PER_LOGGED_NODE
  }

  var visibilityNodeCount: Int {
    visibilityNodesSize / FlatSceneBridge.INTS_PER_VISIBILITY_NODE
  }

  private func buildLoggedMetadataTable() -> [[String: String]] {
    let count = loggedNodeCount
    guard count > 0 else { return [] }
    var out: [[String: String]] = []
    out.reserveCapacity(count)
    for i in 0..<count {
      let base = i * FlatSceneBridge.INTS_PER_LOGGED_NODE
      let ve = string(loggedNodes[base + 3])
      let type = string(loggedNodes[base + 4])
      let desc = string(loggedNodes[base + 5])
      if ve == nil && type == nil && desc == nil {
        out.append([:])
      } else {
        var dict: [String: String] = [:]
        if let ve { dict["ve"] = ve }
        if let type { dict["trackingType"] = type }
        if let desc { dict["trackingDescription"] = desc }
        out.append(dict)
      }
    }
    return out
  }

  func string(_ index: Int32) -> String? {
    let idx = Int(index)
    guard idx >= 0 && idx < stringsSize else { return nil }
    if idx < strings.count, let existing = strings[idx] {
      return existing
    }
    let ptr = nativePtr
    guard ptr != 0 else { return nil }
    if strings.count < stringsSize {
      strings.append(contentsOf: repeatElement(nil, count: stringsSize - strings.count))
    }
    let hash = c_upb_flat_scene_string_hash(ptr, index)
    if hash != 0,
      let hashes = recentStringHashes,
      let values = recentStrings
    {
      for k in 0..<hashes.count where hashes[k] == hash {
        if let cached = values[k] {
          strings[idx] = cached
          return cached
        }
      }
    }
    guard let loaded = FlatSceneBridge.flatSceneString(ptr, index) else { return nil }
    strings[idx] = loaded
    if hash != 0 {
      if recentStringHashes == nil {
        recentStringHashes = [Int64](repeating: 0, count: Self.RECENT_STRING_CACHE_SIZE)
      }
      if recentStrings == nil {
        recentStrings = [String?](repeating: nil, count: Self.RECENT_STRING_CACHE_SIZE)
      }
      let slot = recentStringCursor & (Self.RECENT_STRING_CACHE_SIZE - 1)
      recentStringHashes![slot] = hash
      recentStrings![slot] = loaded
      recentStringCursor = (slot + 1) & (Self.RECENT_STRING_CACHE_SIZE - 1)
    }
    return loaded
  }

  @discardableResult
  internal func ensureA11yNodes() -> [Int32] {
    if a11yLoaded { return a11yNodes }
    let ptr = nativePtr
    let n = a11yNodesSize
    if ptr != 0 && n > 0 {
      Self.copyIntsInPlace(
        ptr: ptr, kind: FlatSceneBridge.ARRAY_A11Y_NODES, target: &a11yNodes, count: n)
    }
    a11yLoaded = true
    return a11yNodes
  }

  /// Updates this scene in place from `newPtr`, copying only the arrays that changed relative to
  /// `nativePtr` and reusing existing buffers whenever their capacity suffices. Takes ownership of
  /// `newPtr` and releases the previous `nativePtr`.
  @discardableResult
  internal func updateFromNative(_ newPtr: Int64) -> Int32 {
    diffMetaScratch.withUnsafeMutableBufferPointer { buf in
      _ = c_upb_diff_and_swap_flat_scene(nativePtr, newPtr, buf.baseAddress)
    }
    return updateFromPreDiffedNative(newPtr, meta: diffMetaScratch)
  }

  /// Updates this scene in place from a `newPtr` whose diff metadata (`meta`) was already computed
  /// and whose previous `nativePtr` was already released by `c_upb_build_and_diff_flat_scene` or
  /// `c_upb_diff_and_swap_flat_scene`.
  @discardableResult
  internal func updateFromPreDiffedNative(_ newPtr: Int64, meta: [Int64]) -> Int32 {
    let packedSize = meta[0]
    widthPx = Int32(truncatingIfNeeded: packedSize >> 32)
    heightPx = Int32(truncatingIfNeeded: packedSize)
    let meta1 = meta[1]
    let diffMask = Int32(truncatingIfNeeded: meta1)
    let newStringCount = max(0, Int(Int32(truncatingIfNeeded: UInt64(bitPattern: meta1) >> 32)))
    let changedMask = meta[2]
    let a11yCount = max(0, Int(Int32(truncatingIfNeeded: meta[3])))
    nativePtr = newPtr
    if diffMask == 0 {
      lastDiffMask = 0
      return 0
    }
    if (diffMask & Self.FLAT_DIFF_PAINT_OPS) != 0 {
      paintOpsSize = Self.copyOrGrowInts(
        ptr: newPtr, kind: FlatSceneBridge.ARRAY_PAINT_OPS, target: &paintOps)
      revision &+= 1
    }
    if (diffMask & Self.FLAT_DIFF_GLYPH_RUNS) != 0 {
      glyphRunsSize = Self.copyOrGrowInts(
        ptr: newPtr, kind: FlatSceneBridge.ARRAY_GLYPH_RUNS, target: &glyphRuns)
    }
    if (diffMask & Self.FLAT_DIFF_GLYPH_IDS) != 0 {
      glyphIdsSize = Self.copyOrGrowInts(
        ptr: newPtr, kind: FlatSceneBridge.ARRAY_GLYPH_IDS, target: &glyphIds)
    }
    if (diffMask & Self.FLAT_DIFF_GLYPH_POSITIONS) != 0 {
      glyphPositionsSize = Self.copyOrGrowFloats(ptr: newPtr, target: &glyphPositions)
    }
    if (diffMask & Self.FLAT_DIFF_HIT_REGIONS) != 0 {
      hitRegionsSize = Self.copyOrGrowInts(
        ptr: newPtr, kind: FlatSceneBridge.ARRAY_HIT_REGIONS, target: &hitRegions)
    }
    if (diffMask & Self.FLAT_DIFF_A11Y_NODES) != 0 {
      if a11yLoaded {
        Self.copyIntsInPlace(
          ptr: newPtr, kind: FlatSceneBridge.ARRAY_A11Y_NODES, target: &a11yNodes, count: a11yCount)
      }
      a11yNodesSize = a11yCount
    }
    if (diffMask & Self.FLAT_DIFF_HYBRID_MOUNTS) != 0 {
      hybridMountsSize = Self.copyOrGrowInts(
        ptr: newPtr, kind: FlatSceneBridge.ARRAY_HYBRID_MOUNTS, target: &hybridMounts)
    }
    if (diffMask & Self.FLAT_DIFF_STRINGS) != 0 {
      if !strings.isEmpty {
        let changedBits = UInt64(bitPattern: changedMask)
        if strings.count < newStringCount {
          var grown = [String?](repeating: nil, count: max(newStringCount, strings.count * 2))
          let copyLen = min(stringsSize, newStringCount)
          for i in 0..<copyLen {
            if changedMask != -1 && i < 64 && (changedBits & (1 << UInt64(i))) == 0 {
              grown[i] = strings[i]
            }
          }
          strings = grown
        } else {
          for i in 0..<newStringCount {
            if i >= stringsSize
              || changedMask == -1
              || i >= 64
              || (changedBits & (1 << UInt64(i))) != 0
            {
              strings[i] = nil
            }
          }
        }
      }
      stringsSize = newStringCount
    }
    if (diffMask & Self.FLAT_DIFF_LOGGED_NODES) != 0 {
      loggedNodesSize = Self.copyOrGrowInts(
        ptr: newPtr, kind: FlatSceneBridge.ARRAY_LOGGED_NODES, target: &loggedNodes)
    }
    if (diffMask & Self.FLAT_DIFF_VISIBILITY_NODES) != 0 {
      visibilityNodesSize = Self.copyOrGrowInts(
        ptr: newPtr, kind: FlatSceneBridge.ARRAY_VISIBILITY_NODES, target: &visibilityNodes)
    }
    if (diffMask & (Self.FLAT_DIFF_LOGGED_NODES | Self.FLAT_DIFF_STRINGS)) != 0
      && loggedNodeCount > 0
    {
      loggedMetadataTable = buildLoggedMetadataTable()
    } else if loggedNodeCount == 0 && !loggedMetadataTable.isEmpty {
      loggedMetadataTable = []
    }
    lastDiffMask = diffMask
    return diffMask
  }

  /// Releases ``nativePtr`` if this scene retains one, dispatching the native free onto
  /// ``NativeReaper`` so UI teardown never blocks on native scene deallocation.
  internal func releaseNative() {
    let ptr = nativePtr
    if ptr != 0 {
      nativePtr = 0
      NativeReaper.releaseFlatScene(ptr)
    }
  }

  // MARK: - Hit regions

  func hitLeft(_ i: Int) -> Float {
    Self.f(hitRegions, i * FlatSceneBridge.INTS_PER_HIT_REGION)
  }

  func hitTop(_ i: Int) -> Float {
    Self.f(hitRegions, i * FlatSceneBridge.INTS_PER_HIT_REGION + 1)
  }

  func hitRight(_ i: Int) -> Float {
    Self.f(hitRegions, i * FlatSceneBridge.INTS_PER_HIT_REGION + 2)
  }

  func hitBottom(_ i: Int) -> Float {
    Self.f(hitRegions, i * FlatSceneBridge.INTS_PER_HIT_REGION + 3)
  }

  func hitHandle(_ i: Int) -> Int64 {
    Self.handle(hitRegions, i * FlatSceneBridge.INTS_PER_HIT_REGION + 4)
  }

  func hitFlags(_ i: Int) -> Int32 {
    hitRegions[i * FlatSceneBridge.INTS_PER_HIT_REGION + 6]
  }

  /// The topmost hit region containing `(x, y)` below region `below` (all regions by default), or
  /// -1. Later regions paint above earlier ones.
  func hitTest(x: Float, y: Float, below: Int? = nil) -> Int {
    let limit = min(below ?? hitRegionCount, hitRegionCount)
    guard limit > 0 else { return -1 }
    for i in stride(from: limit - 1, through: 0, by: -1) {
      if x >= hitLeft(i) && x < hitRight(i) && y >= hitTop(i) && y < hitBottom(i) {
        return i
      }
    }
    return -1
  }

  // MARK: - Accessibility nodes

  func a11yLeft(_ i: Int) -> Float {
    Self.f(ensureA11yNodes(), i * FlatSceneBridge.INTS_PER_A11Y_NODE)
  }

  func a11yTop(_ i: Int) -> Float {
    Self.f(ensureA11yNodes(), i * FlatSceneBridge.INTS_PER_A11Y_NODE + 1)
  }

  func a11yRight(_ i: Int) -> Float {
    Self.f(ensureA11yNodes(), i * FlatSceneBridge.INTS_PER_A11Y_NODE + 2)
  }

  func a11yBottom(_ i: Int) -> Float {
    Self.f(ensureA11yNodes(), i * FlatSceneBridge.INTS_PER_A11Y_NODE + 3)
  }

  func a11yHandle(_ i: Int) -> Int64 {
    Self.handle(ensureA11yNodes(), i * FlatSceneBridge.INTS_PER_A11Y_NODE + 4)
  }

  func a11yRole(_ i: Int) -> Int32 {
    ensureA11yNodes()[i * FlatSceneBridge.INTS_PER_A11Y_NODE + 6]
  }

  func a11yLabel(_ i: Int) -> String? {
    string(ensureA11yNodes()[i * FlatSceneBridge.INTS_PER_A11Y_NODE + 7])
  }

  func a11yTestTag(_ i: Int) -> String? {
    string(ensureA11yNodes()[i * FlatSceneBridge.INTS_PER_A11Y_NODE + 8])
  }

  func a11yHeadingLevel(_ i: Int) -> Int32 {
    ensureA11yNodes()[i * FlatSceneBridge.INTS_PER_A11Y_NODE + 9]
  }

  func a11yFlags(_ i: Int) -> Int32 {
    ensureA11yNodes()[i * FlatSceneBridge.INTS_PER_A11Y_NODE + 10]
  }

  func a11yDescription(_ i: Int) -> String? {
    string(ensureA11yNodes()[i * FlatSceneBridge.INTS_PER_A11Y_NODE + 11])
  }

  // MARK: - Hybrid mounts

  func mountHandle(_ i: Int) -> Int64 {
    Self.handle(hybridMounts, i * FlatSceneBridge.INTS_PER_HYBRID_MOUNT)
  }

  func mountX(_ i: Int) -> Float {
    Self.f(hybridMounts, i * FlatSceneBridge.INTS_PER_HYBRID_MOUNT + 2)
  }

  func mountY(_ i: Int) -> Float {
    Self.f(hybridMounts, i * FlatSceneBridge.INTS_PER_HYBRID_MOUNT + 3)
  }

  func mountWidth(_ i: Int) -> Float {
    Self.f(hybridMounts, i * FlatSceneBridge.INTS_PER_HYBRID_MOUNT + 4)
  }

  func mountHeight(_ i: Int) -> Float {
    Self.f(hybridMounts, i * FlatSceneBridge.INTS_PER_HYBRID_MOUNT + 5)
  }

  // MARK: - Logged nodes (`RENDER_FLAG_HAS_LOGGING`)

  func loggedHandle(_ i: Int) -> Int64 {
    Self.handle(loggedNodes, i * FlatSceneBridge.INTS_PER_LOGGED_NODE)
  }

  func loggedId(_ i: Int) -> String {
    string(loggedNodes[i * FlatSceneBridge.INTS_PER_LOGGED_NODE + 2]) ?? ""
  }

  func loggedMetadata(_ i: Int, vp: Int64 = 0) -> [String: String] {
    let base = i < loggedMetadataTable.count ? loggedMetadataTable[i] : [:]
    guard vp != 0 else { return base }
    let node = UpbNode(handle: loggedHandle(i))
    guard node.isValid else { return base }
    var merged = node.telemetryMetadata(vp: vp)
    for (k, v) in base {
      merged[k] = v
    }
    return merged
  }

  func loggedPayload(_ i: Int, vp: Int64 = 0) -> Data? {
    guard vp != 0 else { return nil }
    let node = UpbNode(handle: loggedHandle(i))
    return node.isValid ? node.loggingPayload(vp: vp) : nil
  }

  // MARK: - Visibility nodes (lifecycle and visibility triggers)

  func visibilityHandle(_ i: Int) -> Int64 {
    Self.handle(visibilityNodes, i * FlatSceneBridge.INTS_PER_VISIBILITY_NODE)
  }

  func visibilityLeft(_ i: Int) -> Float {
    Self.f(visibilityNodes, i * FlatSceneBridge.INTS_PER_VISIBILITY_NODE + 2)
  }

  func visibilityTop(_ i: Int) -> Float {
    Self.f(visibilityNodes, i * FlatSceneBridge.INTS_PER_VISIBILITY_NODE + 3)
  }

  func visibilityRight(_ i: Int) -> Float {
    Self.f(visibilityNodes, i * FlatSceneBridge.INTS_PER_VISIBILITY_NODE + 4)
  }

  func visibilityBottom(_ i: Int) -> Float {
    Self.f(visibilityNodes, i * FlatSceneBridge.INTS_PER_VISIBILITY_NODE + 5)
  }

  func visibilityId(_ i: Int) -> String {
    string(visibilityNodes[i * FlatSceneBridge.INTS_PER_VISIBILITY_NODE + 6]) ?? ""
  }

  func visibilityMask(_ i: Int) -> Int32 {
    visibilityNodes[i * FlatSceneBridge.INTS_PER_VISIBILITY_NODE + 7]
  }

  /// Result of ``build``: a scene, or the fallback reason bits when the item renders via SwiftUI.
  internal struct BuildResult {
    let scene: FlatScene?
    let fallbackReasons: Int32
  }

  // MARK: - Constants

  static let FLAT_DIFF_PAINT_OPS: Int32 = 1 << FlatSceneBridge.ARRAY_PAINT_OPS
  static let FLAT_DIFF_GLYPH_RUNS: Int32 = 1 << FlatSceneBridge.ARRAY_GLYPH_RUNS
  static let FLAT_DIFF_GLYPH_IDS: Int32 = 1 << FlatSceneBridge.ARRAY_GLYPH_IDS
  static let FLAT_DIFF_GLYPH_POSITIONS: Int32 = 1 << FlatSceneBridge.ARRAY_GLYPH_POSITIONS
  static let FLAT_DIFF_HIT_REGIONS: Int32 = 1 << FlatSceneBridge.ARRAY_HIT_REGIONS
  static let FLAT_DIFF_A11Y_NODES: Int32 = 1 << FlatSceneBridge.ARRAY_A11Y_NODES
  static let FLAT_DIFF_HYBRID_MOUNTS: Int32 = 1 << FlatSceneBridge.ARRAY_HYBRID_MOUNTS
  static let FLAT_DIFF_STRINGS: Int32 = 1 << FlatSceneBridge.ARRAY_STRINGS
  static let FLAT_DIFF_LOGGED_NODES: Int32 = 1 << FlatSceneBridge.ARRAY_LOGGED_NODES
  static let FLAT_DIFF_VISIBILITY_NODES: Int32 = 1 << FlatSceneBridge.ARRAY_VISIBILITY_NODES
  /// Every diffed array (`ARRAY_NODE_BOUNDS` is never diffed).
  static let FLAT_DIFF_ALL: Int32 = ((1 << 9) - 1) | FLAT_DIFF_VISIBILITY_NODES

  private static let RECENT_STRING_CACHE_SIZE = 8

  // `HIT_FLAG_*` (flat_scene.rs).
  static let HIT_FLAG_TAP_OR_NAV: Int32 = 1 << 0
  static let HIT_FLAG_ACTIONS: Int32 = 1 << 1
  static let HIT_FLAG_HOVER_OR_ACTIVE: Int32 = 1 << 2
  static let HIT_FLAG_LONG_PRESS: Int32 = 1 << 3
  static let HIT_FLAG_RUN_ACTIONS: Int32 = 1 << 4
  /// `HIT_FLAG_DOUBLE_TAP` (flat_scene.rs): the node has an `onDoubleTap` action.
  static let HIT_FLAG_DOUBLE_TAP: Int32 = 1 << 5

  // `A11Y_ROLE_*`.
  static let A11Y_ROLE_NONE: Int32 = 0
  static let A11Y_ROLE_TEXT: Int32 = 1
  static let A11Y_ROLE_BUTTON: Int32 = 2
  static let A11Y_ROLE_IMAGE: Int32 = 3
  static let A11Y_ROLE_HEADING: Int32 = 4
  static let A11Y_ROLE_LINK: Int32 = 5
  static let A11Y_ROLE_PROGRESS: Int32 = 6
  static let A11Y_ROLE_TAB: Int32 = 7
  static let A11Y_ROLE_CHECKBOX: Int32 = 8
  static let A11Y_ROLE_SWITCH: Int32 = 9
  static let A11Y_ROLE_SLIDER: Int32 = 10
  static let A11Y_ROLE_RADIO: Int32 = 11
  static let A11Y_ROLE_COMBOBOX: Int32 = 12

  // `A11Y_FLAG_*`.
  static let A11Y_FLAG_CLICKABLE: Int32 = 1 << 0
  static let A11Y_FLAG_DISABLED: Int32 = 1 << 1
  static let A11Y_FLAG_SELECTED: Int32 = 1 << 2
  static let A11Y_FLAG_CHECKED: Int32 = 1 << 3
  static let A11Y_FLAG_EXPANDED: Int32 = 1 << 4
  static let A11Y_FLAG_COLLAPSED: Int32 = 1 << 5
  static let A11Y_FLAG_LIVE_POLITE: Int32 = 1 << 6
  static let A11Y_FLAG_LIVE_ASSERTIVE: Int32 = 1 << 7

  // `SCENE_FALLBACK_*`, OR-ed with the classifier's `FLAT_REASON_*` bits.
  static let SCENE_FALLBACK_NOT_FLAT: Int32 = 1 << 16
  static let SCENE_FALLBACK_LAYOUT: Int32 = 1 << 17
  static let SCENE_FALLBACK_PAINT: Int32 = 1 << 18
  static let SCENE_FALLBACK_STALE: Int32 = 1 << 19
  /// An icon's SF Symbol frame is not registered yet (`flat_icon.rs`); never a downgrade.
  static let SCENE_FALLBACK_ICON_METRICS: Int32 = 1 << 20

  @inline(__always)
  private static func f(_ a: [Int32], _ i: Int) -> Float {
    Float(bitPattern: UInt32(bitPattern: a[i]))
  }

  @inline(__always)
  private static func handle(_ a: [Int32], _ i: Int) -> Int64 {
    let lo = Int64(UInt32(bitPattern: a[i]))
    let hi = Int64(a[i + 1]) << 32
    return hi | lo
  }

  /// Builds (or fetches from the viewport's scene cache) the scene of `itemHandle` and copies it
  /// out. Call on the UI thread or on the viewport's single prefetch thread: FastText's shaping
  /// caches are thread-local.
  static func build(
    vp: Int64,
    itemHandle: Int64,
    widthPx: Int32,
    density: Float,
    fontScale: Float,
    isRtl: Bool,
    dark: Bool,
    activeHandle: Int64 = 0
  ) -> BuildResult {
    let ptr = c_upb_build_flat_scene(
      vp,
      itemHandle,
      widthPx,
      density,
      fontScale,
      isRtl ? 1 : 0,
      dark ? 1 : 0,
      PerfFlags.androidNativeTextParity ? 1 : 0,
      activeHandle
    )
    if ptr == 0 {
      return BuildResult(scene: nil, fallbackReasons: c_upb_flat_scene_last_fallback())
    }
    defer { c_upb_release_flat_scene(ptr) }
    return BuildResult(scene: copy(ptr: ptr, retainNativePtr: false), fallbackReasons: 0)
  }

  /// Creates a ``FlatScene`` that retains ownership of `ptr` for lazy string materialization and
  /// subsequent in-place diff updates via ``updateFromNative``.
  internal static func createRetained(ptr: Int64) -> FlatScene {
    copy(ptr: ptr, retainNativePtr: true)
  }

  internal static func createRetainedFromMeta(ptr: Int64, meta: [Int64]) -> FlatScene {
    let packedSize = meta[0]
    let widthPx = Int32(truncatingIfNeeded: packedSize >> 32)
    let heightPx = Int32(truncatingIfNeeded: packedSize)
    let stringCount = max(0, Int(Int32(truncatingIfNeeded: UInt64(bitPattern: meta[1]) >> 32)))
    let a11yCount = max(0, Int(Int32(truncatingIfNeeded: meta[3])))
    let positionCount = Int(
      c_upb_flat_scene_array_length(ptr, FlatSceneBridge.ARRAY_GLYPH_POSITIONS))
    var positions: [Float] = []
    if positionCount > 0 {
      positions = [Float](repeating: 0, count: positionCount)
      positions.withUnsafeMutableBufferPointer { buf in
        _ = c_upb_flat_scene_copy_floats(ptr, buf.baseAddress, Int32(positionCount))
      }
    }
    let scene = FlatScene(
      widthPx: widthPx,
      heightPx: heightPx,
      paintOps: ints(ptr: ptr, kind: FlatSceneBridge.ARRAY_PAINT_OPS),
      glyphRuns: ints(ptr: ptr, kind: FlatSceneBridge.ARRAY_GLYPH_RUNS),
      glyphIds: ints(ptr: ptr, kind: FlatSceneBridge.ARRAY_GLYPH_IDS),
      glyphPositions: positions,
      strings: [],
      hitRegions: ints(ptr: ptr, kind: FlatSceneBridge.ARRAY_HIT_REGIONS),
      a11yNodes: [],
      hybridMounts: ints(ptr: ptr, kind: FlatSceneBridge.ARRAY_HYBRID_MOUNTS),
      loggedNodes: ints(ptr: ptr, kind: FlatSceneBridge.ARRAY_LOGGED_NODES),
      visibilityNodes: ints(ptr: ptr, kind: FlatSceneBridge.ARRAY_VISIBILITY_NODES)
    )
    scene.nativePtr = ptr
    scene.stringsSize = stringCount
    scene.a11yNodesSize = a11yCount
    scene.a11yLoaded = a11yCount == 0
    if scene.loggedNodeCount > 0 {
      scene.loggedMetadataTable = scene.buildLoggedMetadataTable()
    }
    return scene
  }

  private static func copy(ptr: Int64, retainNativePtr: Bool) -> FlatScene {
    let stringCount = max(
      0, Int(c_upb_flat_scene_array_length(ptr, FlatSceneBridge.ARRAY_STRINGS)))
    let strings: [String?] =
      (stringCount == 0 || retainNativePtr)
      ? []
      : (0..<stringCount).map { FlatSceneBridge.flatSceneString(ptr, Int32($0)) }
    let positionCount = Int(
      c_upb_flat_scene_array_length(ptr, FlatSceneBridge.ARRAY_GLYPH_POSITIONS))
    var positions: [Float] = []
    if positionCount > 0 {
      positions = [Float](repeating: 0, count: positionCount)
      positions.withUnsafeMutableBufferPointer { buf in
        _ = c_upb_flat_scene_copy_floats(ptr, buf.baseAddress, Int32(positionCount))
      }
    }
    let a11yCount = max(
      0, Int(c_upb_flat_scene_array_length(ptr, FlatSceneBridge.ARRAY_A11Y_NODES)))
    var a11yNodes: [Int32] = []
    if !retainNativePtr && a11yCount > 0 {
      a11yNodes = [Int32](repeating: 0, count: a11yCount)
      a11yNodes.withUnsafeMutableBufferPointer { buf in
        _ = c_upb_flat_scene_copy_ints(
          ptr, FlatSceneBridge.ARRAY_A11Y_NODES, buf.baseAddress, Int32(a11yCount))
      }
    }
    let scene = FlatScene(
      widthPx: c_upb_flat_scene_width_px(ptr),
      heightPx: c_upb_flat_scene_height_px(ptr),
      paintOps: ints(ptr: ptr, kind: FlatSceneBridge.ARRAY_PAINT_OPS),
      glyphRuns: ints(ptr: ptr, kind: FlatSceneBridge.ARRAY_GLYPH_RUNS),
      glyphIds: ints(ptr: ptr, kind: FlatSceneBridge.ARRAY_GLYPH_IDS),
      glyphPositions: positions,
      strings: strings,
      hitRegions: ints(ptr: ptr, kind: FlatSceneBridge.ARRAY_HIT_REGIONS),
      a11yNodes: a11yNodes,
      hybridMounts: ints(ptr: ptr, kind: FlatSceneBridge.ARRAY_HYBRID_MOUNTS),
      loggedNodes: ints(ptr: ptr, kind: FlatSceneBridge.ARRAY_LOGGED_NODES),
      visibilityNodes: ints(ptr: ptr, kind: FlatSceneBridge.ARRAY_VISIBILITY_NODES)
    )
    if retainNativePtr {
      scene.nativePtr = ptr
      scene.stringsSize = stringCount
      scene.a11yNodesSize = a11yCount
      scene.a11yLoaded = a11yCount == 0
      if scene.loggedNodeCount > 0 {
        scene.loggedMetadataTable = scene.buildLoggedMetadataTable()
      }
    }
    return scene
  }

  private static func ints(ptr: Int64, kind: Int32) -> [Int32] {
    let n = Int(c_upb_flat_scene_array_length(ptr, kind))
    guard n > 0 else { return [] }
    var out = [Int32](repeating: 0, count: n)
    out.withUnsafeMutableBufferPointer { buf in
      _ = c_upb_flat_scene_copy_ints(ptr, kind, buf.baseAddress, Int32(n))
    }
    return out
  }

  private static func copyOrGrowInts(
    ptr: Int64,
    kind: Int32,
    target: inout [Int32]
  ) -> Int {
    let existingCap = Int32(target.count)
    if existingCap > 0 {
      let copied = target.withUnsafeMutableBufferPointer { buf in
        c_upb_flat_scene_copy_ints(ptr, kind, buf.baseAddress, existingCap)
      }
      if copied >= 0 {
        return Int(copied)
      }
    }
    let n = max(0, Int(c_upb_flat_scene_array_length(ptr, kind)))
    copyIntsInPlace(ptr: ptr, kind: kind, target: &target, count: n)
    return n
  }

  private static func copyIntsInPlace(
    ptr: Int64,
    kind: Int32,
    target: inout [Int32],
    count: Int
  ) {
    guard count > 0 else { return }
    if target.count < count {
      let newCap = max(count, target.count + (target.count >> 1) + 16)
      target = [Int32](repeating: 0, count: newCap)
    }
    let cap = Int32(target.count)
    target.withUnsafeMutableBufferPointer { buf in
      _ = c_upb_flat_scene_copy_ints(ptr, kind, buf.baseAddress, cap)
    }
  }

  private static func copyOrGrowFloats(ptr: Int64, target: inout [Float]) -> Int {
    let existingCap = Int32(target.count)
    if existingCap > 0 {
      let copied = target.withUnsafeMutableBufferPointer { buf in
        c_upb_flat_scene_copy_floats(ptr, buf.baseAddress, existingCap)
      }
      if copied >= 0 {
        return Int(copied)
      }
    }
    let n = max(0, Int(c_upb_flat_scene_array_length(ptr, FlatSceneBridge.ARRAY_GLYPH_POSITIONS)))
    guard n > 0 else { return 0 }
    if target.count < n {
      let newCap = max(n, target.count + (target.count >> 1) + 32)
      target = [Float](repeating: 0, count: newCap)
    }
    let cap = Int32(target.count)
    target.withUnsafeMutableBufferPointer { buf in
      _ = c_upb_flat_scene_copy_floats(ptr, buf.baseAddress, cap)
    }
    return n
  }
}
