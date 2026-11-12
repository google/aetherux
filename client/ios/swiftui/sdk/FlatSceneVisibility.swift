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

import CoreGraphics
import Foundation

#if canImport(UIKit)
  import UIKit
#endif

/// `FLAT_VISIBILITY_*` (flat_scene.rs): which lifecycle and visibility triggers a node has.
internal enum FlatVisibility {
  static let appear: Int32 = 1 << 0
  static let disappear: Int32 = 1 << 1
  static let ratio: Int32 = 1 << 2
}

/// Runs the lifecycle and visibility triggers (STATE_SEMANTICS.md §11) of the nodes a flat scene
/// draws, which have no SwiftUI view of their own, as `RenderSwiftUINode` runs them
/// (NodeRenderer.swift):
/// - `onAppear` when a node first shows in the host's scenes (`handleInternalAppear`);
///   `onDisappear` when it leaves them, the host is reused for another item, or unbound
///   (`handleInternalDisappear`).
/// - Visibility triggers through one ``VisibilityTracker`` per node, fed the node's visible
///   ratio in the window, clipped by the enclosing scroll views, on every bind, layout and scroll
///   (`VisibilityModifier`), and disposed without firing when the node leaves.
///
/// Nodes are keyed by id, so rebinding the same item (an edit, a press re-snapshot) neither fires
/// `onAppear` again nor resets a tracker's entered state.
@MainActor
internal final class FlatSceneVisibility {
  private final class Node {
    var handle: Int64
    let key: String
    var mask: Int32
    var rect: CGRect = .zero
    var tracker: VisibilityTracker?
    var seen = false
    init(handle: Int64, key: String, mask: Int32) {
      self.handle = handle
      self.key = key
      self.mask = mask
    }
  }

  private var nodes: [String: Node] = [:]
  private var order: [String] = []
  private var env: FlatActionEnv?
  private var vp: Int64 = 0
  /// Scene pixels per view point (the host draws the scene scaled by `1 / scale`).
  private var scale: CGFloat = 1

  var isEmpty: Bool { nodes.isEmpty }
  var tracksRatio: Bool { nodes.values.contains { $0.tracker != nil } }

  /// Binds `scene`'s visibility nodes: nodes that left fire `onDisappear` and drop their
  /// trackers; nodes that arrived fire `onAppear` and start tracking; the others keep their state.
  func bind(env: FlatActionEnv, vp: Int64, scene: FlatScene, pixelsPerPoint: CGFloat) {
    self.env = env
    self.vp = vp
    scale = pixelsPerPoint > 0 ? pixelsPerPoint : 1
    for n in nodes.values { n.seen = false }
    var arrived: [Node] = []
    for i in 0..<scene.visibilityNodeCount {
      let handle = scene.visibilityHandle(i)
      let id = scene.visibilityId(i)
      let key = id.isEmpty ? "#\(handle)" : id
      let mask = scene.visibilityMask(i)
      let n: Node
      if let existing = nodes[key] {
        n = existing
      } else {
        n = Node(handle: handle, key: key, mask: mask)
        nodes[key] = n
        order.append(key)
        arrived.append(n)
      }
      n.handle = handle
      n.mask = mask
      n.rect = CGRect(
        x: CGFloat(scene.visibilityLeft(i)) / scale,
        y: CGFloat(scene.visibilityTop(i)) / scale,
        width: CGFloat(scene.visibilityRight(i) - scene.visibilityLeft(i)) / scale,
        height: CGFloat(scene.visibilityBottom(i) - scene.visibilityTop(i)) / scale)
      n.seen = true
      if (mask & FlatVisibility.ratio) != 0 {
        if n.tracker == nil { n.tracker = makeTracker(env: env, vp: vp, node: n) }
      } else {
        n.tracker?.dispose()
        n.tracker = nil
      }
    }
    let gone = order.filter { nodes[$0]?.seen == false }
    for key in gone {
      if let n = nodes.removeValue(forKey: key) { leave(n) }
    }
    if !gone.isEmpty { order.removeAll { nodes[$0] == nil } }
    for n in arrived where (n.mask & FlatVisibility.appear) != 0 {
      fire(n, trigger: "onAppear")
    }
  }

  #if canImport(UIKit)
    /// Feeds every tracker its node's visible ratio: the node's frame in the window intersected
    /// with the window and every enclosing scroll view (`aetherScrollViewport`'s clip).
    func update(in host: UIView) {
      guard tracksRatio else { return }
      guard let window = host.window, !host.isHidden, host.alpha > 0 else { return }
      var viewport = window.bounds
      var ancestor = host.superview
      while let a = ancestor {
        if a is UIScrollView || a.clipsToBounds {
          viewport = viewport.intersection(a.convert(a.bounds, to: nil))
        }
        ancestor = a.superview
      }
      if viewport.isNull { viewport = .zero }
      for key in order {
        guard let n = nodes[key], let tracker = n.tracker else { continue }
        let frame = host.convert(n.rect, to: nil)
        tracker.update(ratio: Visibility.visibleRatio(frame: frame, viewport: viewport))
        let visible = frame.intersection(viewport)
        tracker.updateGroup(
          visible: visible.isNull
            ? CGRect(x: frame.minX, y: frame.minY, width: 0, height: 0) : visible,
          area: frame.width * frame.height)
      }
    }
  #endif

  /// Every bound node leaves (`onDisappear`, trackers disposed).
  func unbind() {
    guard !nodes.isEmpty else { return }
    let gone = order.compactMap { nodes[$0] }
    nodes.removeAll()
    order.removeAll()
    for n in gone { leave(n) }
  }

  private func leave(_ n: Node) {
    n.tracker?.dispose()
    n.tracker = nil
    if (n.mask & FlatVisibility.disappear) != 0 { fire(n, trigger: "onDisappear") }
  }

  private func fire(_ n: Node, trigger: String) {
    guard let env else { return }
    FlatNodeActions.runTrigger(
      env: env, vp: vp, handle: n.handle, trigger: trigger, actionKey: "\(n.key):\(trigger)")
  }

  private func makeTracker(env: FlatActionEnv, vp: Int64, node n: Node) -> VisibilityTracker?
  {
    let upb = UpbNode(handle: n.handle)
    guard vp != 0, upb.isValid else { return nil }
    let actions = upb.typedActions(vp: vp).filter {
      Visibility.allTriggers.contains($0.trigger)
    }
    guard !actions.isEmpty else { return nil }
    let handle = n.handle
    let key = n.key
    let tracker = VisibilityTracker(
      actions: actions, key: "\(ObjectIdentifier(env.stateStore)):\(key)"
    ) { action, event in
      FlatNodeActions.runNodeAction(
        env: env, vp: vp, handle: handle, action: action,
        actionKey: "\(key):\(action.trigger):\(action.intersectionRatio)", event: event)
    }
    return tracker.isEmpty ? nil : tracker
  }
}
