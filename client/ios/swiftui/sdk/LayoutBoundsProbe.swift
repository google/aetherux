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

/// Test-only hook that lets the layout-bounds conformance tests (`FlexLayoutBoundsTest`) measure
/// every node while the production fast paths (`leanComposeNode`, `flattenBoxStack`,
/// `lazyScrollByDefault`, `flatCanvasLists`) stay on. Mirrors Android's `LayoutBoundsProbe`.
///
/// `PerfFlags.captureLayoutBounds` records bounds by turning the fast paths off, so every
/// node gets a view. While `enabled`, the probe records the same bounds without changing which
/// path a node takes:
/// - every node that keeps a SwiftUI view records its border box in `LayoutBoundsRegistry`
///   (`isRecording`);
/// - every flat canvas host (`FlatHostView`) is tracked, so `collectFlatNodeBounds(in:)` can report
///   the border box of each node its scene lays out (`FLAT_ARRAY_NODE_BOUNDS`), though those nodes
///   have no view of their own.
public enum LayoutBoundsProbe {
  private static let flag = OSAllocatedUnfairLock(initialState: false)

  /// Whether the probe records. Off by default.
  public static var enabled: Bool {
    get { flag.withLock { $0 } }
    set { flag.withLock { $0 = newValue } }
  }

  /// Whether rendered nodes record their bounds: the probe, or `captureLayoutBounds`.
  public static var isRecording: Bool {
    PerfFlags.captureLayoutBounds || enabled
  }

  /// Forgets every tracked flat host.
  @MainActor public static func clear() {
    #if canImport(UIKit)
      hosts.removeAllObjects()
    #endif
  }

  /// Number of on-screen flat hosts showing a scene of viewport `vp`, for asserting that a flat
  /// path engaged.
  @MainActor public static func attachedFlatHostCount(vp: Int64) -> Int {
    #if canImport(UIKit)
      return hosts.allObjects.filter { isOnScreen($0) && $0.params?.vp == vp }.count
    #else
      return 0
    #endif
  }

  #if canImport(UIKit)
    @MainActor private static let hosts = NSHashTable<FlatHostView>.weakObjects()

    /// Called by `FlatHostView` when it binds a scene while `enabled`.
    @MainActor static func track(_ host: FlatHostView) {
      hosts.add(host)
    }

    /// Whether `host` shows its bound scene now: in a window, laid out, visible and inside its
    /// window's bounds. A reused cell keeps its view in the hierarchy but hidden or off screen; its
    /// bounds would be stale.
    @MainActor private static func isOnScreen(_ host: FlatHostView) -> Bool {
      guard host.params != nil, let window = host.window, !host.isHidden, host.alpha > 0,
        host.bounds.width > 0
      else { return false }
      var v: UIView? = host.superview
      while let s = v {
        if s.isHidden || s.alpha == 0 { return false }
        v = s.superview
      }
      return host.convert(host.bounds, to: window).intersects(window.bounds)
    }

    /// The border box, in `view`'s coordinates (points), of every node drawn by an on-screen flat
    /// canvas host of viewport `vp` (`UiViewportState.getRawPointerOrZero`; cells reused from an
    /// earlier screen are skipped). Rebuilds each host's scene (a cache hit for an unchanged tree).
    @MainActor public static func collectFlatNodeBounds(in view: UIView, vp: Int64) -> [(
      String, CGRect
    )] {
      var out: [(String, CGRect)] = []
      for host in hosts.allObjects {
        guard isOnScreen(host), let p = host.params, p.vp == vp else { continue }
        FastTextFontRegistry.ensureInitialized()
        let ptr = c_upb_build_flat_scene(
          p.vp, p.item, p.widthPx, p.density, p.fontScale, p.isRtl ? 1 : 0, p.dark ? 1 : 0,
          PerfFlags.androidNativeTextParity ? 1 : 0, 0)
        guard ptr != 0 else { continue }
        defer { c_upb_release_flat_scene(ptr) }
        let n = Int(c_upb_flat_scene_array_length(ptr, FlatSceneBridge.ARRAY_NODE_BOUNDS))
        guard n > 0 else { continue }
        var words = [Int32](repeating: 0, count: n)
        words.withUnsafeMutableBufferPointer { buf in
          _ = c_upb_flat_scene_copy_ints(
            ptr, FlatSceneBridge.ARRAY_NODE_BOUNDS, buf.baseAddress, Int32(n))
        }
        let scale = CGFloat(p.density > 0 ? p.density : 1)
        let stride = FlatSceneBridge.INTS_PER_NODE_BOUNDS
        var i = 0
        while i + stride <= n {
          let handle = (Int64(words[i + 1]) << 32) | Int64(UInt32(bitPattern: words[i]))
          func f(_ k: Int) -> CGFloat {
            CGFloat(Float(bitPattern: UInt32(bitPattern: words[i + k])))
          }
          let local = CGRect(
            x: f(2) / scale, y: f(3) / scale, width: (f(4) - f(2)) / scale,
            height: (f(5) - f(3)) / scale)
          let id = UpbNode(handle: handle).id(vp: p.vp)
          if !id.isEmpty {
            out.append((id, host.convert(local, to: view)))
          }
          i += stride
        }
      }
      return out
    }
  #endif
}
