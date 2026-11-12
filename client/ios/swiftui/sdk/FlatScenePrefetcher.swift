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

/// Builds the flat scenes of the items just beyond a flat canvas list's visible range on one
/// dedicated serial queue (`FlatCanvasHost.swift`), so binding them on the main thread is a cache
/// hit.
///
/// Matches Android's `FlatScenePrefetcher.kt`:
/// - `request(_:)` calls `c_upb_prefetch_flat_scenes` in chunks of `CHUNK` on a dedicated serial
///   queue (`AetherFlatPrefetch`), populating the viewport's native scene cache without copying
///   arrays to Swift until bind.
/// - Retains a strong `UpbTreeRef` for `vp` for the duration of each chunk so concurrent viewport
///   teardown is memory-safe.
/// - Also provides a Swift-side scene memo (`get`, `put`, `schedule`, `buildSynchronouslyForTest`)
///   for callers that pre-materialize `FlatScene` objects and prewarm `asset://` images.
internal final class FlatScenePrefetcher: @unchecked Sendable {
  struct SceneKey: Hashable {
    let itemHandle: Int64
    let treeRevision: Int64
    let widthPx: Int32
    let densityBits: UInt32
    let fontScaleBits: UInt32
    let flags: Int32

    init(itemHandle: Int64, treeRevision: Int64, params: FlatSceneParams) {
      self.itemHandle = itemHandle
      self.treeRevision = treeRevision
      self.widthPx = params.widthPx
      self.densityBits = params.density.bitPattern
      self.fontScaleBits = params.fontScale.bitPattern
      self.flags = (params.isRtl ? 1 : 0) | (params.dark ? 2 : 0)
    }
  }

  /// Items prefetched beyond the visible range, in scroll direction.
  static let AHEAD: Int = 12
  /// Items prefetched beyond the visible range before the list's first scroll.
  static let INITIAL_AHEAD: Int = 2
  /// Items per native call; a newer `request` takes over between calls.
  static let CHUNK: Int = 4
  static let defaultPrefetchWindow: Int = 8
  private static let maxCacheEntries: Int = 256

  /// Whether flat lists prefetch scenes off the UI thread.
  nonisolated(unsafe) static var enabled: Bool = {
    let env = ProcessInfo.processInfo.environment["AETHER_FLAT_SCENE_PREFETCH"]
    return env != "false" && env != "0"
  }()

  /// Shared single-thread worker across flat lists and cold-boot pre-builds so `FastText`'s
  /// thread-local shaping cache stays warm on one thread.
  private static let sharedQueue = DispatchQueue(
    label: "AetherFlatPrefetch",
    qos: .userInteractive
  )

  private let lock = NSLock()
  private var cache: [SceneKey: FlatScene.BuildResult] = [:]
  private var generation: Int32 = 0
  private var released: Bool = false
  private var activeWorkItem: DispatchWorkItem?

  /// Scenes the native side reported built. Read for tests and diagnostics.
  private(set) var builds: Int = 0
  /// Native prefetch calls made. Read for tests and diagnostics.
  private(set) var calls: Int = 0

  /// Replaces any pending work with building `items` (in order) into the viewport's native scene
  /// cache via `c_upb_prefetch_flat_scenes`.
  func request(_ items: [FlatSceneParams]) {
    guard Self.enabled, !items.isEmpty else { return }
    lock.lock()
    if released {
      lock.unlock()
      return
    }
    generation &+= 1
    let gen = generation
    let prev = activeWorkItem
    let env = items[0]
    let handles = items.map { $0.item }
    let treeRef = upbTreeRef(forVp: env.vp)
    var workItem: DispatchWorkItem!
    workItem = DispatchWorkItem { [weak self] in
      guard let self else { return }
      // Hold `treeRef` alive for the duration of the native prefetch calls.
      let _ = treeRef
      FastTextFontRegistry.ensureInitialized()
      var from = 0
      while from < handles.count {
        if workItem.isCancelled { return }
        self.lock.lock()
        let stop = self.released || self.generation != gen
        self.lock.unlock()
        if stop { return }
        let to = min(from + Self.CHUNK, handles.count)
        let built = handles.withUnsafeBufferPointer { buf -> Int32 in
          c_upb_prefetch_flat_scenes(
            env.vp,
            buf.baseAddress?.advanced(by: from),
            Int32(to - from),
            env.widthPx,
            env.density,
            env.fontScale,
            env.isRtl ? 1 : 0,
            env.dark ? 1 : 0,
            PerfFlags.androidNativeTextParity ? 1 : 0
          )
        }
        self.lock.lock()
        self.calls += 1
        if built > 0 {
          self.builds += Int(built)
        }
        self.lock.unlock()
        from = to
      }
    }
    activeWorkItem = workItem
    lock.unlock()
    prev?.cancel()
    Self.sharedQueue.async(execute: workItem)
  }

  /// Runs `block` on the prefetch thread after the work queued so far, for tests.
  func postForTest(_ block: @escaping @Sendable () -> Void) {
    Self.sharedQueue.async(execute: block)
  }

  /// Posts `block` to the shared `"AetherFlatPrefetch"` background queue.
  static func postColdBoot(_ block: @escaping @Sendable () -> Void) {
    sharedQueue.async(execute: block)
  }

  /// Stops pending work when the list leaves composition.
  func release() {
    lock.lock()
    if released {
      lock.unlock()
      return
    }
    released = true
    generation &+= 1
    let prev = activeWorkItem
    activeWorkItem = nil
    cache.removeAll(keepingCapacity: true)
    lock.unlock()
    prev?.cancel()
  }

  /// Looks up a previously built (or prefetched) scene result for `itemHandle` at `treeRevision`.
  func get(
    itemHandle: Int64,
    treeRevision: Int64,
    params: FlatSceneParams
  ) -> FlatScene.BuildResult? {
    let key = SceneKey(itemHandle: itemHandle, treeRevision: treeRevision, params: params)
    lock.lock()
    defer { lock.unlock() }
    return cache[key]
  }

  /// Stores a synchronous build result in the cache so subsequent rebinds reuse it.
  func put(
    itemHandle: Int64,
    treeRevision: Int64,
    params: FlatSceneParams,
    result: FlatScene.BuildResult
  ) {
    // A stale handle, or an icon whose symbol frame the SwiftUI fallback is about to register
    // (`flat_icon.rs`), must be built again on the next bind.
    if (result.fallbackReasons
      & (FlatScene.SCENE_FALLBACK_STALE | FlatScene.SCENE_FALLBACK_ICON_METRICS)) != 0
    {
      return
    }
    let key = SceneKey(itemHandle: itemHandle, treeRevision: treeRevision, params: params)
    lock.lock()
    if cache.count >= Self.maxCacheEntries {
      cache.removeAll(keepingCapacity: true)
    }
    cache[key] = result
    lock.unlock()
  }

  /// Drops all cached scenes and cancels any in-flight prefetch batch.
  func clear() {
    lock.lock()
    generation &+= 1
    let item = activeWorkItem
    activeWorkItem = nil
    cache.removeAll(keepingCapacity: true)
    lock.unlock()
    item?.cancel()
  }

  /// Evicts cached scenes for the given item handles or their ancestors (targeted item update).
  func invalidate(handles: [Int64], vp: Int64 = 0) {
    guard !handles.isEmpty else { return }
    var set = Set(handles)
    if vp != 0 {
      for h in handles {
        var cur = c_upb_tree_parent(vp, h)
        var depth = 0
        while cur != -1 && cur != 0 && depth < 64 {
          set.insert(cur)
          cur = c_upb_tree_parent(vp, cur)
          depth += 1
        }
      }
    }
    lock.lock()
    cache = cache.filter { !set.contains($0.key.itemHandle) }
    lock.unlock()
  }

  /// Schedules background scene builds for `handles` in `[startIndex, startIndex + count)` that are
  /// not already cached for `(treeRevision, params)`.
  func schedule(
    handles: [Int64],
    treeRevision: Int64,
    params: FlatSceneParams,
    startIndex: Int,
    count: Int = FlatScenePrefetcher.defaultPrefetchWindow,
    layoutCache: LayoutCache? = nil
  ) {
    guard Self.enabled, params.vp != 0, params.widthPx > 0, !handles.isEmpty else { return }
    let from = max(0, startIndex)
    let to = min(handles.count, from + count)
    guard from < to else { return }

    let batch = (from..<to).compactMap { idx -> FlatSceneParams? in
      let h = handles[idx]
      guard h != -1 else { return nil }
      return FlatSceneParams(
        vp: params.vp,
        item: h,
        widthPx: params.widthPx,
        density: params.density,
        fontScale: params.fontScale,
        isRtl: params.isRtl,
        dark: params.dark
      )
    }
    request(batch)
  }

  /// Runs a prefetch batch synchronously on the calling thread. Exposed for deterministic unit
  /// tests.
  func buildSynchronouslyForTest(
    handles: [Int64],
    treeRevision: Int64,
    params: FlatSceneParams,
    startIndex: Int,
    count: Int = FlatScenePrefetcher.defaultPrefetchWindow,
    layoutCache: LayoutCache? = nil
  ) -> Int {
    guard params.vp != 0, params.widthPx > 0 else { return 0 }
    let from = max(0, startIndex)
    let to = min(handles.count, from + count)
    var builtCount = 0
    for idx in from..<to {
      let handle = handles[idx]
      if handle == -1 { continue }
      let key = SceneKey(itemHandle: handle, treeRevision: treeRevision, params: params)
      lock.lock()
      let exists = cache[key] != nil
      lock.unlock()
      if exists { continue }
      let itemParams = FlatSceneParams(
        vp: params.vp,
        item: handle,
        widthPx: params.widthPx,
        density: params.density,
        fontScale: params.fontScale,
        isRtl: params.isRtl,
        dark: params.dark
      )
      let built = itemParams.build()
      if (built.fallbackReasons & FlatScene.SCENE_FALLBACK_STALE) != 0 { break }
      if (built.fallbackReasons & FlatScene.SCENE_FALLBACK_ICON_METRICS) == 0 {
        lock.lock()
        cache[key] = built
        lock.unlock()
      }
      #if canImport(UIKit)
        if let scene = built.scene {
          _ = FlatImageLoader.prewarmSceneImages(scene: scene, layoutCache: layoutCache)
        }
      #endif
      builtCount += 1
    }
    return builtCount
  }

  var cachedCount: Int {
    lock.lock()
    defer { lock.unlock() }
    return cache.count
  }

  func shutdown() {
    release()
  }
}
