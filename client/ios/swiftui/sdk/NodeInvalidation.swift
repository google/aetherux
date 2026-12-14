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

// Granular per-node reactive invalidation, hoisted render environment, and binding evaluation.

import Combine
import CryptoKit
import Foundation
import MapKit
import SwiftUI
import WebKit
import aether_client_core_shared

#if canImport(UIKit)
  import UIKit
#endif

/// Bundles the per-tree environment dependencies resolved once at the root of an Aether surface
/// so individual `RenderSwiftUINode` instances do not register separate `@Environment`
/// `AttributeGraph` dependencies per node.
public final class RenderEnv: Equatable, @unchecked Sendable {
  let viewportState: AetherHostState
  let vp: Int64
  let redrawTrigger: UUID
  let nodeInvalidation: NodeInvalidationTracker
  let activeNamespace: String
  let layoutCache: LayoutCache?
  let sharedElementNamespace: Namespace.ID?
  let routeTrust: RouteTrust
  let actionScheduler: ActionScheduler?
  let layoutDirection: LayoutDirection
  let isAutoLayoutDirection: Bool
  /// Changes when an ancestor redraws its whole subtree (`NodeInvalidationTracker
  /// .requestSubtreeRedraw`): a patched node with no subscription of its own is re-rendered by its
  /// nearest mounted ancestor, and the new epoch carries that past `RenderSwiftUINode.==` for every
  /// descendant. `0` at a surface root. The canvas-wide `redrawTrigger` does the same for the
  /// whole canvas.
  let subtreeEpoch: UInt64

  init(
    viewportState: AetherHostState,
    vp: Int64,
    redrawTrigger: UUID,
    nodeInvalidation: NodeInvalidationTracker,
    activeNamespace: String,
    layoutCache: LayoutCache?,
    sharedElementNamespace: Namespace.ID?,
    routeTrust: RouteTrust,
    actionScheduler: ActionScheduler?,
    layoutDirection: LayoutDirection = .leftToRight,
    isAutoLayoutDirection: Bool = false,
    subtreeEpoch: UInt64 = 0
  ) {
    self.viewportState = viewportState
    self.vp = vp
    self.redrawTrigger = redrawTrigger
    self.nodeInvalidation = nodeInvalidation
    self.activeNamespace = activeNamespace
    self.layoutCache = layoutCache
    self.sharedElementNamespace = sharedElementNamespace
    self.routeTrust = routeTrust
    self.actionScheduler = actionScheduler
    self.layoutDirection = layoutDirection
    self.isAutoLayoutDirection = isAutoLayoutDirection
    self.subtreeEpoch = subtreeEpoch
  }

  func with(layoutDirection: LayoutDirection, isAutoLayoutDirection: Bool = false)
    -> RenderEnv
  {
    if self.layoutDirection == layoutDirection
      && self.isAutoLayoutDirection == isAutoLayoutDirection
    {
      return self
    }
    return RenderEnv(
      viewportState: viewportState,
      vp: vp,
      redrawTrigger: redrawTrigger,
      nodeInvalidation: nodeInvalidation,
      activeNamespace: activeNamespace,
      layoutCache: layoutCache,
      sharedElementNamespace: sharedElementNamespace,
      routeTrust: routeTrust,
      actionScheduler: actionScheduler,
      layoutDirection: layoutDirection,
      isAutoLayoutDirection: isAutoLayoutDirection,
      subtreeEpoch: subtreeEpoch
    )
  }

  /// This environment for the children of a node that has redrawn its subtree `generation` times
  /// (`NodeInvalidationTracker.subtreeRedrawGeneration`). Mixed with the inherited epoch, so an
  /// ancestor's subtree redraw still reaches every descendant. `self` for generation 0.
  func withSubtreeRedraw(generation: UInt64) -> RenderEnv {
    guard generation != 0 else { return self }
    return RenderEnv(
      viewportState: viewportState,
      vp: vp,
      redrawTrigger: redrawTrigger,
      nodeInvalidation: nodeInvalidation,
      activeNamespace: activeNamespace,
      layoutCache: layoutCache,
      sharedElementNamespace: sharedElementNamespace,
      routeTrust: routeTrust,
      actionScheduler: actionScheduler,
      layoutDirection: layoutDirection,
      isAutoLayoutDirection: isAutoLayoutDirection,
      subtreeEpoch: (subtreeEpoch &* 0x9E37_79B9_7F4A_7C15) ^ generation
    )
  }

  public nonisolated static func == (lhs: RenderEnv, rhs: RenderEnv) -> Bool {
    if lhs === rhs { return true }
    return lhs.viewportState === rhs.viewportState
      && lhs.vp == rhs.vp
      && lhs.redrawTrigger == rhs.redrawTrigger
      && lhs.nodeInvalidation === rhs.nodeInvalidation
      && lhs.activeNamespace == rhs.activeNamespace
      && lhs.layoutCache === rhs.layoutCache
      && lhs.sharedElementNamespace == rhs.sharedElementNamespace
      && lhs.routeTrust == rhs.routeTrust
      && lhs.actionScheduler === rhs.actionScheduler
      && lhs.layoutDirection == rhs.layoutDirection
      && lhs.isAutoLayoutDirection == rhs.isAutoLayoutDirection
      && lhs.subtreeEpoch == rhs.subtreeEpoch
  }
}

/// Per-node invalidation driven by state-key dependencies and the nodes the engine changed.
///
/// Each mounted `RenderSwiftUINode` subscribes to the channel for its own id. Dependencies come
/// from two sources: the keys a node *declares* through its typed `state_bindings` (registered on
/// appear, including every identifier a CEL expression references), and the keys its body
/// *observes* through `StateStore.observedState(key:)` while `StateDependencyRecorder` is open.
/// Declared-only tracking was unsound: a checkbox's `input_state_key`, a dialog's
/// `dialog.<id>.open`, a repeater's filter keys and a router's `sys.active_route` are all read
/// during body without ever appearing in `state_bindings`, so once *some* node subscribed to a
/// key, every other reader of it went stale.
///
/// A key without any live dependent does not redraw the canvas: engine-side bindings reach the
/// renderer as the changed node handles the reconcile returns (`invalidate(stateKeys:nodeIds:)`,
/// the same contract Android invalidates from), and a node that depended on the key while it was
/// mounted re-renders once on its next appear. A changed node without a live subscription
/// re-renders through its nearest mounted ancestor, which redraws its whole subtree
/// (`invalidationTargets`, `requestRedraws`); the canvas-wide `redrawTrigger` is reserved for a
/// change no mounted ancestor can reach.
///
/// Every mutable field below is read and written under `lock` (`invalidate` may be called off the
/// main thread by tests and benchmarks), which is what `@unchecked Sendable` asserts; subjects are
/// only ever *sent* on the main thread by the canvas.
final class NodeInvalidationTracker: ObservableObject, @unchecked Sendable {
  private let lock = NSLock()
  private var subjects: [String: PassthroughSubject<Void, Never>] = [:]
  private var retainedSubjects: [String: PassthroughSubject<Void, Never>] = [:]
  private var publishers: [String: AnyPublisher<Void, Never>] = [:]
  /// Live instances per id. SwiftUI can `onAppear` the replacement instance of a node before the
  /// old one's `onDisappear` (transitions, `.id()` swaps), so a plain remove would tear down the
  /// new instance's subscription and dependencies.
  private var mountCounts: [String: Int] = [:]
  /// Live instances per id mounted inside a `FlatScrollView`'s `FlatHostView` cell.
  private var flatMountCounts: [String: Int] = [:]
  private var flatInvalidationHandlers: [UUID: () -> Void] = [:]
  private var stateKeyToNodeIds: [String: Set<String>] = [:]
  /// Reverse index of `stateKeyToNodeIds`, so releasing a node costs its own dependencies rather
  /// than a scan of every key in the canvas.
  private var nodeIdToStateKeys: [String: Set<String>] = [:]
  private var declaredKeys: [String: Set<String>] = [:]
  private var observedKeys: [String: Set<String>] = [:]
  private var retainedObservedKeys: [String: Set<String>] = [:]
  /// Nodes whose bindings evaluate expressions the renderer cannot attribute to specific keys.
  /// They re-render on every state change instead of on none.
  private var wildcardNodeIds: Set<String> = []
  /// Every key some node has depended on since this tracker was created.
  private var everDependedKeys: Set<String> = []
  /// Ids whose last live instance was released under the current tree generation
  /// (`noteTreeGeneration`). Such a view either no longer exists or is an
  /// `InvalidatableSwiftUINode` that re-renders once on its next appear, so a patch to it needs no
  /// work now.
  private var releasedNodeIds: Set<String> = []
  private var releasedTreeGeneration: Int32 = -1
  /// Per id, how many times it was asked to redraw its whole subtree; see
  /// `RenderEnv.withSubtreeRedraw`. Monotonic, so every instance of the id reads it.
  private var subtreeRedrawGenerations: [String: UInt64] = [:]
  /// Item handles of each unwrapped lazy scroll view's current plan, keyed by the scroll's
  /// invalidation scope id (`LazyScrollContent`), and the scopes that list each handle.
  private var lazyItemsByScope: [String: [Int64]] = [:]
  private var lazyItemScopes: [Int64: Set<String>] = [:]
  /// Lazy items that have appeared at least once. `LazyVStack` keeps a realised item's views after
  /// it scrolls away, so only an item that never appeared is guaranteed to render fresh.
  private var realizedLazyItems: Set<Int64> = []
  /// Per lazy item, how many times it was asked to redraw its subtree (`lazyItemRedrawGeneration`).
  /// Keyed by generation-tagged handles, so cleared with the tree generation.
  private var lazyItemRedrawGenerations: [Int64: UInt64] = [:]

  /// The key under which wildcard dependents are registered.
  static let wildcardKey = UpbNode.wildcardStateDependency

  func publisher(for nodeId: String) -> AnyPublisher<Void, Never> {
    lock.lock()
    defer { lock.unlock() }
    if let existing = subjects[nodeId] ?? retainedSubjects[nodeId] {
      subjects[nodeId] = existing
      retainedSubjects[nodeId] = existing
      if PerfFlags.optimizedUpdates, let cached = publishers[nodeId] {
        return cached
      }
      let erased = existing.eraseToAnyPublisher()
      publishers[nodeId] = erased
      return erased
    }
    let subject = PassthroughSubject<Void, Never>()
    let erased = subject.eraseToAnyPublisher()
    subjects[nodeId] = subject
    retainedSubjects[nodeId] = subject
    publishers[nodeId] = erased
    return erased
  }

  /// Records one live instance of `nodeId`; paired with `release(nodeId:)`.
  func mount(nodeId: String) {
    guard !nodeId.isEmpty else { return }
    lock.lock()
    mountCounts[nodeId, default: 0] += 1
    if subjects[nodeId] == nil, let retained = retainedSubjects[nodeId] {
      subjects[nodeId] = retained
    }
    if observedKeys[nodeId] == nil, let retainedObs = retainedObservedKeys[nodeId] {
      observedKeys[nodeId] = retainedObs
      refreshDependenciesLocked(for: nodeId)
    }
    releasedNodeIds.remove(nodeId)
    lock.unlock()
  }

  /// Records one live flat-mounted instance of `nodeId` (inside a `FlatScrollView`'s
  /// `FlatHostView` cell); paired with `releaseFlat(nodeId:)`.
  func mountFlat(nodeId: String) {
    guard !nodeId.isEmpty else { return }
    lock.lock()
    mountCounts[nodeId, default: 0] += 1
    flatMountCounts[nodeId, default: 0] += 1
    releasedNodeIds.remove(nodeId)
    lock.unlock()
  }

  /// Drops one live flat-mounted instance of `nodeId`.
  func releaseFlat(nodeId: String) {
    guard !nodeId.isEmpty else { return }
    lock.lock()
    let flatRemaining = (flatMountCounts[nodeId] ?? 1) - 1
    if flatRemaining > 0 {
      flatMountCounts[nodeId] = flatRemaining
    } else {
      flatMountCounts.removeValue(forKey: nodeId)
    }
    lock.unlock()
    release(nodeId: nodeId, selfHealing: false)
  }

  @discardableResult
  func addFlatInvalidationHandler(_ handler: @escaping () -> Void) -> UUID {
    let id = UUID()
    lock.lock()
    flatInvalidationHandlers[id] = handler
    lock.unlock()
    return id
  }

  func removeFlatInvalidationHandler(_ id: UUID) {
    lock.lock()
    flatInvalidationHandlers.removeValue(forKey: id)
    lock.unlock()
  }

  /// Adds `keys` to the node's declared dependencies (its typed bindings). Pass
  /// `NodeInvalidationTracker.wildcardKey` for a node whose bindings cannot be attributed.
  func registerStateKeys(_ keys: Set<String>, for nodeId: String) {
    guard !keys.isEmpty, !nodeId.isEmpty else { return }
    lock.lock()
    var declared = declaredKeys[nodeId] ?? []
    declared.formUnion(keys.filter { !$0.isEmpty })
    declaredKeys[nodeId] = declared
    refreshDependenciesLocked(for: nodeId)
    lock.unlock()
  }

  /// Replaces the node's declared dependencies with `keys` when an existing SwiftUI view slot is
  /// reused in-place for a new node handle across routes.
  func setDeclaredStateKeys(_ keys: Set<String>, for nodeId: String) {
    guard !nodeId.isEmpty else { return }
    lock.lock()
    let filtered = keys.filter { !$0.isEmpty }
    if filtered.isEmpty {
      declaredKeys.removeValue(forKey: nodeId)
    } else {
      declaredKeys[nodeId] = filtered
    }
    refreshDependenciesLocked(for: nodeId)
    lock.unlock()
  }

  /// Replaces the node's observed dependencies with the keys its latest body evaluation read.
  func setObservedKeys(_ keys: Set<String>, for nodeId: String) {
    guard !nodeId.isEmpty else { return }
    lock.lock()
    if PerfFlags.optimizedUpdates {
      if keys.isEmpty {
        guard observedKeys.removeValue(forKey: nodeId) != nil else {
          lock.unlock()
          return
        }
      } else {
        if observedKeys[nodeId] == keys {
          lock.unlock()
          return
        }
        observedKeys[nodeId] = keys
      }
    } else {
      if keys.isEmpty {
        observedKeys.removeValue(forKey: nodeId)
      } else {
        observedKeys[nodeId] = keys
      }
    }
    refreshDependenciesLocked(for: nodeId)
    lock.unlock()
  }

  /// Must be called with `lock` held. Rebuilds the node's union of declared and observed keys
  /// and moves the reverse index accordingly.
  private func refreshDependenciesLocked(for nodeId: String) {
    var union = declaredKeys[nodeId] ?? []
    if let observed = observedKeys[nodeId] { union.formUnion(observed) }
    let previous = nodeIdToStateKeys[nodeId] ?? []
    for key in previous.subtracting(union) {
      stateKeyToNodeIds[key]?.remove(nodeId)
      if stateKeyToNodeIds[key]?.isEmpty == true { stateKeyToNodeIds.removeValue(forKey: key) }
    }
    for key in union.subtracting(previous) {
      stateKeyToNodeIds[key, default: []].insert(nodeId)
    }
    everDependedKeys.formUnion(union)
    if union.contains(Self.wildcardKey) {
      wildcardNodeIds.insert(nodeId)
    } else {
      wildcardNodeIds.remove(nodeId)
    }
    if union.isEmpty {
      nodeIdToStateKeys.removeValue(forKey: nodeId)
    } else {
      nodeIdToStateKeys[nodeId] = union
    }
  }

  /// Drops one live instance of `nodeId`; the subscription and dependencies go with the last one.
  ///
  /// `selfHealing` is set by `InvalidatableSwiftUINode`, which re-renders once when it appears
  /// again: until then (or until the tree generation changes) a patch to the id needs no work.
  func release(nodeId: String, selfHealing: Bool = false) {
    lock.lock()
    defer { lock.unlock() }
    let remaining = (mountCounts[nodeId] ?? 1) - 1
    if remaining > 0 {
      mountCounts[nodeId] = remaining
      return
    }
    mountCounts.removeValue(forKey: nodeId)
    if let existing = subjects.removeValue(forKey: nodeId) {
      retainedSubjects[nodeId] = existing
    }
    declaredKeys.removeValue(forKey: nodeId)
    if let obs = observedKeys.removeValue(forKey: nodeId) {
      retainedObservedKeys[nodeId] = obs
    }
    wildcardNodeIds.remove(nodeId)
    for key in nodeIdToStateKeys[nodeId] ?? [] {
      stateKeyToNodeIds[key]?.remove(nodeId)
      if stateKeyToNodeIds[key]?.isEmpty == true { stateKeyToNodeIds.removeValue(forKey: key) }
    }
    nodeIdToStateKeys.removeValue(forKey: nodeId)
    if selfHealing && !nodeId.isEmpty {
      releasedNodeIds.insert(nodeId)
    } else {
      releasedNodeIds.remove(nodeId)
    }
  }

  /// Forgets the self-healing releases when the tree generation changes: a new tree is drawn
  /// canvas-wide, and its handles say nothing about views released under the old one. Also drops
  /// the subtree redraw counts (the new tree's canvas redraw re-renders everything, and the new
  /// `redrawTrigger` keeps a reset count from matching an old environment) and the lazy items
  /// whose generation-tagged handles belong to an older tree, so neither grows without bound.
  func noteTreeGeneration(_ generation: Int32) {
    lock.lock()
    noteTreeGenerationLocked(generation)
    lock.unlock()
  }

  private func noteTreeGenerationLocked(_ generation: Int32) {
    guard releasedTreeGeneration != generation else { return }
    releasedTreeGeneration = generation
    releasedNodeIds.removeAll(keepingCapacity: true)
    lazyItemRedrawGenerations.removeAll(keepingCapacity: true)
    subtreeRedrawGenerations.removeAll(keepingCapacity: true)
    let current = UInt32(bitPattern: generation)
    func isCurrent(_ handle: Int64) -> Bool {
      UInt32(truncatingIfNeeded: UInt64(bitPattern: handle) >> 32) == current
    }
    for (scope, handles) in lazyItemsByScope {
      let live = handles.filter(isCurrent)
      if live.isEmpty {
        lazyItemsByScope.removeValue(forKey: scope)
      } else if live.count != handles.count {
        lazyItemsByScope[scope] = live
      }
    }
    lazyItemScopes = lazyItemScopes.filter { isCurrent($0.key) }
    realizedLazyItems = realizedLazyItems.filter(isCurrent)
  }

  /// Asks every live instance of each id to redraw its whole subtree on its next re-render; pair
  /// with `invalidate(stateKeys:nodeIds:)` naming the same ids.
  func requestSubtreeRedraw(_ nodeIds: Set<String>) {
    guard !nodeIds.isEmpty else { return }
    lock.lock()
    for id in nodeIds where !id.isEmpty {
      subtreeRedrawGenerations[id, default: 0] &+= 1
    }
    lock.unlock()
  }

  /// Records the subtree and lazy-item redraws `targets` asks for, before `invalidate` re-renders
  /// the views that read them.
  func requestRedraws(_ targets: InvalidationTargets) {
    guard !targets.subtreeIds.isEmpty || !targets.lazyItemHandles.isEmpty else { return }
    lock.lock()
    for id in targets.subtreeIds where !id.isEmpty {
      subtreeRedrawGenerations[id, default: 0] &+= 1
    }
    for handle in targets.lazyItemHandles {
      lazyItemRedrawGenerations[handle, default: 0] &+= 1
    }
    lock.unlock()
  }

  /// How many subtree redraws `nodeId` was asked for; `0` if none. Read while rendering the id,
  /// and handed to its children through `RenderEnv.withSubtreeRedraw(generation:)`.
  func subtreeRedrawGeneration(for nodeId: String) -> UInt64 {
    lock.lock()
    defer { lock.unlock() }
    if subtreeRedrawGenerations.isEmpty { return 0 }
    return subtreeRedrawGenerations[nodeId] ?? 0
  }

  /// `subtreeRedrawGeneration(for:)` of several ids, folded into one value (`0` if none was asked
  /// for), for a view that renders the children of nodes it only watches (`LazyScrollContent`).
  func subtreeRedrawGeneration(for nodeIds: [String]) -> UInt64 {
    lock.lock()
    defer { lock.unlock() }
    if subtreeRedrawGenerations.isEmpty { return 0 }
    var folded: UInt64 = 0
    for id in nodeIds {
      if let generation = subtreeRedrawGenerations[id] {
        folded = (folded &* 31) &+ generation
      }
    }
    return folded
  }

  /// How many redraws the lazy item `handle` was asked for; handed to the item through
  /// `RenderEnv.withSubtreeRedraw(generation:)` by the scroll view that lists it.
  func lazyItemRedrawGeneration(for handle: Int64) -> UInt64 {
    lock.lock()
    defer { lock.unlock() }
    if lazyItemRedrawGenerations.isEmpty { return 0 }
    return lazyItemRedrawGenerations[handle] ?? 0
  }

  /// Replaces the item handles of the unwrapped lazy scroll whose invalidation scope is `scope`
  /// (empty when it stops being unwrapped or disappears). Invalidating `scope` re-plans the scroll
  /// view, which hands each item its `lazyItemRedrawGeneration`.
  func setLazyItems(_ handles: [Int64], scope: String) {
    guard !scope.isEmpty else { return }
    lock.lock()
    defer { lock.unlock() }
    let previous = lazyItemsByScope[scope] ?? []
    if previous == handles { return }
    // Add before removing, so a handle the new plan keeps keeps its realised state.
    for h in handles { lazyItemScopes[h, default: []].insert(scope) }
    if !previous.isEmpty {
      let next = Set(handles)
      for h in previous where !next.contains(h) {
        lazyItemScopes[h]?.remove(scope)
        if lazyItemScopes[h]?.isEmpty ?? true {
          lazyItemScopes.removeValue(forKey: h)
          realizedLazyItems.remove(h)
        }
      }
    }
    if handles.isEmpty {
      lazyItemsByScope.removeValue(forKey: scope)
    } else {
      lazyItemsByScope[scope] = handles
    }
  }

  /// Records that the lazy item `handle` appeared, so its views exist from now on.
  func markLazyItemRealized(_ handle: Int64) {
    lock.lock()
    if lazyItemScopes[handle] != nil { realizedLazyItems.insert(handle) }
    lock.unlock()
  }

  /// Whether `handle` is an item of an unwrapped lazy scroll that has never appeared: nothing of
  /// it has been rendered, so it reads the tree fresh when it is realised.
  func isUnrealizedLazyItem(_ handle: Int64) -> Bool {
    lock.lock()
    defer { lock.unlock() }
    return lazyItemScopes[handle] != nil && !realizedLazyItems.contains(handle)
  }

  /// What one update has to re-render for the handles the core reported changed.
  struct InvalidationTargets: Equatable {
    /// Ids to invalidate: mounted patched nodes, the ancestors in `subtreeIds` that are mounted,
    /// and the scopes of the scroll views listing `lazyItemHandles`.
    var nodeIds: Set<String> = []
    /// Ancestors that redraw their whole subtree, because a patched node below them has no
    /// subscription of its own (it rendered on the lean path, or is a new node). A mounted one
    /// is also in `nodeIds`; one released by a view that re-renders on appear does it then.
    var subtreeIds: Set<String> = []
    /// Realised lazy-scroll items that redraw their whole subtree, for the same reason.
    var lazyItemHandles: Set<Int64> = []
    /// A patched node that no mounted ancestor can re-render: the canvas must redraw.
    var needsCanvasRedraw = false
  }

  /// Resolves changed handles to the narrowest re-render that keeps the screen correct. For the
  /// nearest identified node of each handle (`AetherHostState.nodeIds(forHandles:)`):
  /// - mounted: re-render it;
  /// - in a hidden subtree, or released by a view that re-renders on appear: nothing to do now;
  /// - otherwise walk up from it to the first of: a lazy item that never appeared (nothing to
  ///   do), a mounted ancestor or a realised lazy item (redraw its subtree), an ancestor released
  ///   by a view that re-renders on appear (redraw its subtree then); with none, the canvas.
  ///
  /// Android does the same with per-handle version states and edit stamps (`AetherHostState.kt`
  /// `invalidateNodes`): an unmounted handle recomposes nothing.
  ///
  /// `phases` (parallel to `handles`, from `takeDirtyPhases`) narrows the re-render: a mounted
  /// node whose change is paint-only re-renders alone, without the subtree redraw its list items'
  /// markers would otherwise need (a marker depends on list text style, never on paint). Empty or
  /// short means every phase.
  func invalidationTargets(
    forHandles handles: [Int64], phases: [StylePhase] = [], viewportState: AetherHostState
  ) -> InvalidationTargets {
    var result = InvalidationTargets()
    guard !handles.isEmpty else { return result }
    let vp = viewportState.getRawPointerOrZero()
    guard vp != 0 else { return result }
    let treeGeneration = c_upb_tree_generation(vp)
    lock.lock()
    defer { lock.unlock() }
    noteTreeGenerationLocked(treeGeneration)
    var seen = Set<Int64>()
    for (index, handle) in handles.enumerated() {
      guard seen.insert(handle).inserted else { continue }
      let paintOnly = index < phases.count && phases[index].isPaintOnly
      var node = UpbNode(handle: handle)
      var id = ""
      while node.isValid {
        id = node.id(vp: vp)
        if !id.isEmpty { break }
        node = node.parent(vp: vp)
      }
      guard node.isValid else { continue }
      // The patched node has no id of its own, so it has no view to re-render: the identified
      // node above it must redraw its subtree, or its unchanged inputs keep the child as it was.
      let walked = node.handle != handle
      if subjects[id] != nil {
        result.nodeIds.insert(id)
        // A list whose items render their marker number (`<ol start>`, style, reversal) from the
        // list: re-rendering the list alone leaves the items' markers as they were.
        if walked || (!paintOnly && childrenRenderSiblingIndex(node, vp: vp)) {
          result.subtreeIds.insert(id)
        }
        continue
      }
      if flatMountCounts[id] != nil {
        // Already rebound in place by `FlatScrollView.onNodesChanged`.
        continue
      }
      if releasedNodeIds.contains(id) {
        // It re-renders itself on its next appear; a descendant needs its subtree redrawn then.
        if walked { result.subtreeIds.insert(id) }
        continue
      }
      // Only a hidden ancestor makes a change invisible: a node that has just become hidden
      // itself must still be removed by its parent.
      if AetherHostState.isInHiddenSubtree(node.parent(vp: vp), vp: vp)
        || (walked && node.hiddenVal(vp: vp))
      {
        continue
      }
      var ancestor = node
      var resolved = false
      while ancestor.isValid {
        if ancestor.handle != node.handle {
          let ancestorId = ancestor.id(vp: vp)
          if !ancestorId.isEmpty {
            if subjects[ancestorId] != nil {
              result.nodeIds.insert(ancestorId)
              result.subtreeIds.insert(ancestorId)
              resolved = true
              break
            }
            if flatMountCounts[ancestorId] != nil {
              resolved = true
              break
            }
            if releasedNodeIds.contains(ancestorId) {
              result.subtreeIds.insert(ancestorId)
              resolved = true
              break
            }
          }
        }
        if let scopes = lazyItemScopes[ancestor.handle] {
          if realizedLazyItems.contains(ancestor.handle) {
            result.lazyItemHandles.insert(ancestor.handle)
            result.nodeIds.formUnion(scopes)
          }
          resolved = true
          break
        }
        ancestor = ancestor.parent(vp: vp)
      }
      if !resolved { result.needsCanvasRedraw = true }
    }
    return result
  }

  /// Returns false when some id has no mounted subscriber, in which case the caller must fall
  /// back to a full redraw.
  func invalidate(nodeIds: Set<String>) -> Bool {
    guard !nodeIds.isEmpty else { return false }
    return invalidate(stateKeys: [], nodeIds: nodeIds)
  }

  /// Re-renders every mounted dependent of `stateKeys` (plus wildcard dependents). Returns false
  /// only when a dependent is registered but has no live subscription, which means the tree
  /// changed underneath the tracker and the caller should redraw structurally.
  func invalidate(stateKeys: Set<String>) -> Bool {
    guard !stateKeys.isEmpty else { return true }
    return invalidate(stateKeys: stateKeys, nodeIds: [])
  }

  /// One update's invalidation: re-renders every mounted dependent of `stateKeys` (plus wildcard
  /// dependents) and every node in `nodeIds` -- the ids of the handles the core's reconcile
  /// reported as changed -- sending each subject at most once, synchronously.
  ///
  /// Returns false when the caller must fall back to a full redraw: a key dependent is registered
  /// without a live subscription (the tree changed underneath the tracker), or a patched node has
  /// no mounted subscriber (a structural change, or a lazy item that is not realized yet).
  func invalidate(stateKeys: Set<String>, nodeIds: Set<String>) -> Bool {
    guard !stateKeys.isEmpty || !nodeIds.isEmpty else { return true }
    lock.lock()
    let targetNodeIds: Set<String>
    if nodeIds.isEmpty, wildcardNodeIds.isEmpty, stateKeys.count == 1,
      let onlyKey = stateKeys.first
    {
      // The common single-key write with nothing patched: its readers, no union to build.
      targetNodeIds = stateKeyToNodeIds[onlyKey] ?? []
    } else {
      var union = nodeIds
      if !stateKeys.isEmpty {
        union.formUnion(wildcardNodeIds)
        for key in stateKeys {
          if let ids = stateKeyToNodeIds[key] { union.formUnion(ids) }
        }
      }
      targetNodeIds = union
    }
    var targets: [PassthroughSubject<Void, Never>] = []
    targets.reserveCapacity(targetNodeIds.count)
    var flatMatched = 0
    var unmountedKeyDependents = 0
    for id in targetNodeIds {
      if let subject = subjects[id] {
        targets.append(subject)
      } else if flatMountCounts[id] != nil {
        flatMatched += 1
      } else if !nodeIds.contains(id) && mountCounts[id] == nil {
        // An unmounted view (for example, an outgoing screen evaluated during transition removal
        // after `onDisappear`, or a view evaluated before `onAppear`) recorded a key dependency.
        // Prune its stale key registration rather than forcing a full-canvas `redrawTrigger` on
        // the live screen's first state update.
        unmountedKeyDependents += 1
        if let oldKeys = nodeIdToStateKeys.removeValue(forKey: id) {
          for key in oldKeys {
            stateKeyToNodeIds[key]?.remove(id)
            if stateKeyToNodeIds[key]?.isEmpty == true {
              stateKeyToNodeIds.removeValue(forKey: key)
            }
          }
        }
        wildcardNodeIds.remove(id)
      }
    }
    let flatHandlers: [() -> Void] =
      (flatMatched > 0 && stateKeys.isEmpty) ? Array(flatInvalidationHandlers.values) : []
    lock.unlock()
    let allSubscribed =
      (targets.count + flatMatched + unmountedKeyDependents) == targetNodeIds.count
    targets.forEach { $0.send() }
    flatHandlers.forEach { $0() }
    return allSubscribed
  }

  /// Whether any node has ever depended on `key` in this canvas. Diagnostic only.
  func hasEverDepended(on key: String) -> Bool {
    lock.lock()
    defer { lock.unlock() }
    return everDependedKeys.contains(key)
  }

  /// Ids with at least one live (appeared, not yet disappeared) instance. Diagnostic only: render
  /// benchmarks use it to invalidate exactly the mounted nodes and to count what was mounted.
  var mountedNodeIds: Set<String> {
    lock.lock()
    defer { lock.unlock() }
    return Set(mountCounts.keys)
  }

  /// Whether `nodeId` has a live instance, i.e. whether `invalidate` can reach it.
  func isMounted(_ nodeId: String) -> Bool {
    lock.lock()
    defer { lock.unlock() }
    return subjects[nodeId] != nil || flatMountCounts[nodeId] != nil
  }
}

/// Records the state keys a view body reads so `NodeInvalidationTracker` re-renders exactly the
/// readers of a key.
///
/// SwiftUI evaluates bodies on the main thread one at a time, so a frame stack is enough: the
/// scope currently evaluating is the top frame, and a read from any other thread (an action
/// handler, a URLSession callback) is simply not recorded.
enum StateDependencyRecorder {
  private struct Frame {
    let scopeId: String
    let tracker: NodeInvalidationTracker
    var keys: Set<String> = []
  }

  nonisolated(unsafe) private static var stack: [Frame] = []

  static func begin(scopeId: String, tracker: NodeInvalidationTracker) {
    guard Thread.isMainThread else { return }
    stack.append(Frame(scopeId: scopeId, tracker: tracker))
  }

  /// Closes the frame opened by the matching `begin` and hands its keys to the tracker.
  static func end() {
    guard Thread.isMainThread, let frame = stack.popLast() else { return }
    frame.tracker.setObservedKeys(frame.keys, for: frame.scopeId)
  }

  @inline(__always)
  static func record(_ key: String) {
    guard Thread.isMainThread, !stack.isEmpty, !key.isEmpty else { return }
    stack[stack.count - 1].keys.insert(key)
  }
}

extension StateStore {
  /// `getState` that also records `key` as a render dependency of the scope whose body is
  /// currently evaluating. Every read that feeds a view goes through here; reads inside action
  /// handlers may keep using `getState`, since nothing records outside a body.
  @inline(__always)
  public func observedState(key: String) -> String? {
    StateDependencyRecorder.record(key)
    return getState(key: key)
  }
}

/// Evaluates `content` inside a `StateDependencyRecorder` frame for `scopeId`, so every
/// `observedState` read it performs becomes a dependency of that scope.
///
/// `RenderSwiftUINodeInternal` records dependencies inline for a node's own id; sub-views with a
/// body of their own (`RepeaterView`, `RouterInPlaceView`) register under a derived scope id
/// and pass `observesInvalidation: true` so this wrapper also re-evaluates them when one of their
/// keys changes.
struct NodeDependencyScope<Content: View>: View {
  @Environment(\.nodeInvalidation) private var tracker
  @State private var tick: UInt = 0
  @State private var mountedScopeId: String = ""
  let scopeId: String
  var observesInvalidation: Bool = false
  @ViewBuilder let content: () -> Content

  var body: some View {
    StateDependencyRecorder.begin(scopeId: scopeId, tracker: tracker)
    defer { StateDependencyRecorder.end() }
    let _ = tick
    return Group {
      if observesInvalidation {
        content()
          .onReceive(tracker.publisher(for: scopeId)) { _ in tick &+= 1 }
          .onAppear {
            mountedScopeId = scopeId
            tracker.mount(nodeId: scopeId)
          }
          .onValueChange(of: scopeId) { newScopeId in
            if !mountedScopeId.isEmpty && mountedScopeId != newScopeId {
              tracker.release(nodeId: mountedScopeId)
            }
            if mountedScopeId != newScopeId {
              mountedScopeId = newScopeId
              tracker.mount(nodeId: newScopeId)
            }
          }
          .onDisappear {
            let idToRelease = mountedScopeId.isEmpty ? scopeId : mountedScopeId
            mountedScopeId = ""
            tracker.release(nodeId: idToRelease)
          }
      } else {
        content()
      }
    }
  }
}

private struct NodeInvalidationKey: EnvironmentKey {
  static let defaultValue = NodeInvalidationTracker()
}

extension EnvironmentValues {
  var nodeInvalidation: NodeInvalidationTracker {
    get { self[NodeInvalidationKey.self] }
    set { self[NodeInvalidationKey.self] = newValue }
  }
}

/// Test hook, the iOS counterpart of Android's `LocalRecompositionProbe`: called with every node
/// whose renderer body evaluates, so a test can count exactly what an update re-rendered. Nil
/// outside tests; a render then pays one load and branch.
enum RenderProbe {
  nonisolated(unsafe) static var onRender: ((UpbNode, Int64) -> Void)?

  @inline(__always)
  static func record(_ node: UpbNode, vp: Int64) {
    if let onRender { onRender(node, vp) }
  }
}

/// The rendered string value of the typed state binding `bindingKey` on `node`, or nil when the
/// binding is absent or resolves to an empty string.
///
/// The iOS counterpart of Android's `evaluateProtoAst(ast, stateStore, localMap, loopVars)`
/// (AetherHost.kt), for the render path. Bare store reads and string constants are served
/// from the node's ``UpbBindingPlan`` without the engine. An expression is
/// evaluated by the AOT engine at most once per distinct set of inputs: its attributable store
/// reads are fetched through `observedState` -- which both fingerprints them and registers them
/// as dependencies of the body being evaluated -- and the engine only runs again when one of
/// those values differs from the last evaluation for this node and binding. Expressions the plan
/// cannot attribute (an undecodable AST, `now()`) are evaluated on every call, exactly as before.
func renderedBindingValue(
  _ bindingKey: String,
  of node: UpbNode,
  stateStore: StateStore
) -> String? {
  guard let plan = node.bindingPlans[bindingKey] else { return nil }
  return renderedBindingValue(
    plan: plan, key: bindingKey, of: node, stateStore: stateStore, coreValueFallback: false)
}

/// `renderedBindingValue(_:of:stateStore:)` for the first of `bindingKeys` that the
/// node binds, in order. Builders accept both a canonical and a legacy key for the same slot.
///
/// `coreValueFallback` is for slots whose value the core already applied to the node (text,
/// background): an expression that reads a name the store doesn't hold returns nil, so the caller
/// renders the core's value. That name is usually a repeater's loop variable (`thread` in
/// `thread.a ? thread.a : thread.b`), which only the core can resolve: the client evaluates
/// without the row's variables. A bare read of such a name already returns nil the same way.
func renderedBindingValue(
  firstOf bindingKeys: [String],
  of node: UpbNode,
  stateStore: StateStore,
  coreValueFallback: Bool = false
) -> String? {
  let plans = node.bindingPlans
  guard !plans.isEmpty else { return nil }
  for key in bindingKeys {
    if let plan = plans[key] {
      return renderedBindingValue(
        plan: plan, key: key, of: node, stateStore: stateStore,
        coreValueFallback: coreValueFallback)
    }
  }
  return nil
}

private func renderedBindingValue(
  plan: UpbBindingPlan,
  key bindingKey: String,
  of node: UpbNode,
  stateStore: StateStore,
  coreValueFallback: Bool
) -> String? {
  // A binding over a row's loop variable: the client has no row scope, and the core applied the
  // value to the node (even when the variable shares a name with a store key).
  if coreValueFallback, plan.readsRowScope { return nil }
  let result: String?
  switch plan.kind {
  case .stateKey(let key):
    result = stateStore.observedState(key: key)
  case .constant(let value):
    // An authored empty constant is a deliberate empty string, not "unbound" (Android's
    // `evaluateProtoAst` keeps it for `hasConstExpr()` too).
    return value
  case .expression:
    result = evaluateExpressionBinding(
      plan, key: bindingKey, of: node, stateStore: stateStore,
      coreValueFallback: coreValueFallback)
  }
  guard let result = result, !result.isEmpty else { return nil }
  return result
}

/// Whether `dependencies` (with their observed `inputs`) name a root the store holds nothing
/// under: neither the root key itself nor any `root.`-prefixed key. A flat dotted key
/// (`form.email` set, `form` not) counts as held, and `sys` is always store-backed.
private func readsUnheldRoot(_ dependencies: [String], _ inputs: [String?]) -> Bool {
  var held: Set<Substring> = ["sys"]
  for (key, value) in zip(dependencies, inputs) where value != nil {
    held.insert(key.split(separator: ".", maxSplits: 1).first ?? Substring(key))
  }
  return dependencies.contains { !$0.contains(".") && !held.contains(Substring($0)) }
}

private func evaluateExpressionBinding(
  _ plan: UpbBindingPlan,
  key bindingKey: String,
  of node: UpbNode,
  stateStore: StateStore,
  coreValueFallback: Bool
) -> String {
  guard let dependencies = plan.dependencies else {
    // Unattributable reads: no fingerprint can prove the cached result current.
    return getOrCreateAotEngine(for: stateStore)
      .evaluateAst(astBytes: plan.astBytes, rowScope: Data())
  }
  // Every read is recorded first, so the body still re-renders once a missing key is written.
  let inputs = dependencies.map { stateStore.observedState(key: $0) }
  if coreValueFallback, readsUnheldRoot(dependencies, inputs) {
    // A root name the store doesn't hold, such as a loop variable: the core's value stands.
    return ""
  }
  let handle = node.handle
  // A node rewritten in place (same handle, new edit stamp) may bind a different expression.
  let stamp = node.editStamp
  let storeId = ObjectIdentifier(stateStore)
  var perNode = UpbBindingResultsCache.value(handle: handle, stamp: stamp) ?? [:]
  if let cached = perNode[bindingKey], cached.storeId == storeId, cached.inputs == inputs {
    return cached.result
  }
  let result = getOrCreateAotEngine(for: stateStore)
    .evaluateAst(astBytes: plan.astBytes, rowScope: Data())
  perNode[bindingKey] = UpbBindingEvaluation(
    storeId: storeId, inputs: inputs, result: result)
  UpbBindingResultsCache.setValue(perNode, handle: handle, stamp: stamp)
  return result
}
