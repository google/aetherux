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

// Per-node SwiftUI entry points, lifecycle hooks, and component dispatch.

import Combine
import CryptoKit
import Foundation
import MapKit
import SwiftUI
import WebKit
import aether_client_core_shared

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

/// Recursive SwiftUI layout builder node.
///
/// `Equatable` on purpose: SwiftUI compares a non-POD `Equatable` view with `==` before
/// re-evaluating its body, so a container that re-renders for its own bound property (a
/// background colour, a class toggle, or a child-list update) no longer re-runs the body of every
/// child whose inputs did not change. `==` covers the stored inputs the body reads; everything
/// else arrives through `@Environment` (`redrawTrigger`, `nodeInvalidation`, the local store) or
/// `@State` (`localGeneration`), which SwiftUI tracks independently of this comparison, so a full
/// redraw or a targeted invalidation still reaches every node it always did.
struct RenderSwiftUINode: View, Equatable {
  var node: UpbNode
  var viewportState: AetherHostState
  var stateStore: StateStore
  weak var navigationListener: NavigationListener?
  var parentType: ClientNodeType? = nil
  var parentDirection: Int32 = STACK_DIRECTION_UNSPECIFIED
  var parent: UpbNode? = nil
  var parentWidth: CGFloat? = nil
  var parentHeight: CGFloat? = nil
  /// Position within `parent.children` when the caller iterates children with an index.
  var siblingIndex: Int? = nil
  /// Inherited environment bundle from the parent node; `nil` at the surface root.
  var renderEnv: RenderEnv? = nil
  /// Additional subtree epoch mixed into `EnvBootstrapNode` when crossing a sub-viewport
  /// boundary (such as a `LAZY_VIEW` whose inherited root text context updated).
  var inheritedSubtreeEpoch: UInt64 = 0

  /// Two values render identically when they name the same arena node under the same viewport
  /// and store, in the same slot of the same parent. A patch that edits a node in place (a data
  /// update's class re-merge, a TreePatches update) keeps its handle, so it is
  /// not this comparison that re-renders it: the canvas invalidates the id of every changed handle
  /// the reconcile returns (`localGeneration`), while unchanged siblings and children are skipped
  /// by `==`.
  /// `nonisolated` because `View` is `@MainActor` while `Equatable.==` is not; every input
  /// compared here is `Sendable`, which is what makes that legal for a value type.
  nonisolated static func == (lhs: RenderSwiftUINode, rhs: RenderSwiftUINode) -> Bool {
    return lhs.node.handle == rhs.node.handle
      && lhs.viewportState === rhs.viewportState
      && lhs.stateStore === rhs.stateStore
      && lhs.navigationListener === rhs.navigationListener
      && lhs.parentType == rhs.parentType
      && lhs.parentDirection == rhs.parentDirection
      && lhs.parent?.handle == rhs.parent?.handle
      && lhs.parentWidth == rhs.parentWidth
      && lhs.parentHeight == rhs.parentHeight
      && lhs.siblingIndex == rhs.siblingIndex
      && lhs.renderEnv == rhs.renderEnv
      && lhs.inheritedSubtreeEpoch == rhs.inheritedSubtreeEpoch
  }

  @ViewBuilder
  var body: some View {
    if PerfFlags.leanComposeNode, let env = renderEnv, env.viewportState === viewportState {
      let vp = env.vp
      let initialFlags = node.renderFlags(vp: vp)
      let isLive = initialFlags != 0 || node.resolves(vp: vp)
      let precomputed = PerfFlags.precomputedTreeAndAbi
      let needsInvalidation =
        !precomputed || !isLive || parent == nil
        || (initialFlags & RENDER_FLAG_MAY_BE_INVALIDATED) != 0
      if needsInvalidation {
        InvalidatableSwiftUINode(
          node: node,
          initialFlags: initialFlags,
          isLive: isLive,
          isInvalidatable: true,
          env: env,
          stateStore: stateStore,
          navigationListener: navigationListener,
          parentType: parentType,
          parentDirection: parentDirection,
          parent: parent,
          parentWidth: parentWidth,
          parentHeight: parentHeight,
          siblingIndex: siblingIndex
        )
      } else {
        let needsNodeId =
          LayoutBoundsProbe.isRecording
          || (initialFlags
            & (RENDER_FLAG_NEEDS_DEPENDENCY_SCOPE | RENDER_FLAG_HAS_ACTIONS
              | RENDER_FLAG_HAS_TAP_OR_NAV | RENDER_FLAG_HAS_GESTURES_OR_DRAG
              | RENDER_FLAG_HAS_LOGGING | RENDER_FLAG_HAS_INTERNAL_LIFECYCLE))
            != 0
        let nodeId = needsNodeId ? node.id(vp: vp) : ""
        NodeRenderer(
          node: node,
          nodeId: nodeId,
          flags: initialFlags,
          env: env,
          stateStore: stateStore,
          navigationListener: navigationListener,
          parentType: parentType,
          parentDirection: parentDirection,
          parent: parent,
          parentWidth: parentWidth,
          parentHeight: parentHeight,
          siblingIndex: siblingIndex,
          localGeneration: 0
        ).render()
      }
    } else {
      EnvBootstrapNode(
        node: node,
        viewportState: viewportState,
        stateStore: stateStore,
        navigationListener: navigationListener,
        parentType: parentType,
        parentDirection: parentDirection,
        parent: parent,
        parentWidth: parentWidth,
        parentHeight: parentHeight,
        siblingIndex: siblingIndex,
        inheritedSubtreeEpoch: (renderEnv?.subtreeEpoch ?? 0) ^ inheritedSubtreeEpoch
      )
      .modifier(OptionalSeedSettler(settler: viewportRootSettler))
    }
  }

  /// On the root of a viewport (a surface, or a lazy view's sub-viewport), what drops that
  /// viewport's unclaimed suspense seeds; nil on every other node.
  private var viewportRootSettler: SuspenseSeedSettler? {
    if let env = renderEnv, env.viewportState === viewportState { return nil }
    let vp = viewportState.getRawPointerOrZero()
    guard vp != 0, node.handle == upbRoot(vp: vp).handle else { return nil }
    return SuspenseSeedSettler(
      viewportState: viewportState, stateStore: stateStore,
      revision: UInt64(bitPattern: c_upb_tree_revision(vp)))
  }
}

/// `SuspenseSeedSettler` when given, else nothing, so the call site keeps one view type.
private struct OptionalSeedSettler: ViewModifier {
  let settler: SuspenseSeedSettler?

  @ViewBuilder
  func body(content: Content) -> some View {
    if let settler {
      content.modifier(settler)
    } else {
      content
    }
  }
}

/// Reads the `@Environment` keys once at the root of a surface (or for every node when
/// `PerfFlags.leanComposeNode` is disabled) and packages them into an `RenderEnv`.
private struct EnvBootstrapNode: View {
  @Environment(\.redrawTrigger) var redrawTrigger
  @Environment(\.nodeInvalidation) var nodeInvalidation
  @Environment(\.activeNamespace) var activeNamespace
  @Environment(\.layoutCache) var layoutCache
  @Environment(\.sharedElementNamespace) var sharedElementNamespace
  @Environment(\.routeTrust) var routeTrust
  @Environment(\.actionScheduler) var actionScheduler
  @Environment(\.layoutDirection) var layoutDirection

  var node: UpbNode
  var viewportState: AetherHostState
  var stateStore: StateStore
  weak var navigationListener: NavigationListener?
  var parentType: ClientNodeType?
  var parentDirection: Int32 = STACK_DIRECTION_UNSPECIFIED
  var parent: UpbNode?
  var parentWidth: CGFloat?
  var parentHeight: CGFloat?
  var siblingIndex: Int?
  /// The parent's `RenderEnv.subtreeEpoch`, so a subtree redraw asked of an ancestor still
  /// reaches this node's lean descendants when the environment is re-read here.
  var inheritedSubtreeEpoch: UInt64 = 0

  @ViewBuilder
  var body: some View {
    let vp = viewportState.getRawPointerOrZero()
    let env = RenderEnv(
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
      subtreeEpoch: inheritedSubtreeEpoch
    )
    let initialFlags = node.renderFlags(vp: vp)
    let isLive = initialFlags != 0 || node.resolves(vp: vp)
    let precomputed = PerfFlags.precomputedTreeAndAbi
    let isInvalidatable =
      !precomputed || !isLive || parent == nil
      || (initialFlags & RENDER_FLAG_MAY_BE_INVALIDATED) != 0
    if !PerfFlags.leanComposeNode || isInvalidatable {
      InvalidatableSwiftUINode(
        node: node,
        initialFlags: initialFlags,
        isLive: isLive,
        isInvalidatable: isInvalidatable,
        env: env,
        stateStore: stateStore,
        navigationListener: navigationListener,
        parentType: parentType,
        parentDirection: parentDirection,
        parent: parent,
        parentWidth: parentWidth,
        parentHeight: parentHeight,
        siblingIndex: siblingIndex
      )
    } else {
      let needsNodeId =
        LayoutBoundsProbe.isRecording
        || (initialFlags
          & (RENDER_FLAG_NEEDS_DEPENDENCY_SCOPE | RENDER_FLAG_HAS_ACTIONS
            | RENDER_FLAG_HAS_TAP_OR_NAV | RENDER_FLAG_HAS_GESTURES_OR_DRAG
            | RENDER_FLAG_HAS_LOGGING | RENDER_FLAG_HAS_INTERNAL_LIFECYCLE))
          != 0
      let nodeId = needsNodeId ? node.id(vp: vp) : ""
      NodeRenderer(
        node: node,
        nodeId: nodeId,
        flags: initialFlags,
        env: env,
        stateStore: stateStore,
        navigationListener: navigationListener,
        parentType: parentType,
        parentDirection: parentDirection,
        parent: parent,
        parentWidth: parentWidth,
        parentHeight: parentHeight,
        siblingIndex: siblingIndex,
        localGeneration: 0
      ).render()
    }
  }
}

private struct TrackedNodeSlot: Equatable {
  let vp: Int64
  let handle: Int64
}

/// Mounted only for nodes that may be invalidated (`RENDER_FLAG_MAY_BE_INVALIDATED` or root),
/// isolating the 3 `@State` storage boxes and 5 Combine/lifecycle modifiers from static nodes.
private struct InvalidatableSwiftUINode: View {
  @State private var localGeneration = 0
  /// Set when this instance's dependencies were released on disappear and not yet re-recorded.
  @State private var wasReleased = false
  /// The handle this view showed when it was released: back with a different one, its inputs
  /// changed meanwhile, so it has already re-rendered and re-recorded its dependencies.
  @State private var releasedHandle: Int64 = -1
  /// The node id currently mounted with `nodeInvalidation` by this view slot, so an in-place
  /// route swap that reuses this structural slot releases the previous node's subscription and
  /// mounts the incoming node's subscription without tearing down the SwiftUI view.
  @State private var mountedNodeId: String = ""

  var node: UpbNode
  var initialFlags: UInt64
  var isLive: Bool
  var isInvalidatable: Bool
  var env: RenderEnv
  var stateStore: StateStore
  weak var navigationListener: NavigationListener?
  var parentType: ClientNodeType?
  var parentDirection: Int32 = STACK_DIRECTION_UNSPECIFIED
  var parent: UpbNode?
  var parentWidth: CGFloat?
  var parentHeight: CGFloat?
  var siblingIndex: Int?

  private static let emptyPublisher = Empty<Void, Never>().eraseToAnyPublisher()

  var body: some View {
    let vp = env.vp
    let viewportState = env.viewportState
    let nodeInvalidation = env.nodeInvalidation
    let needsNodeId =
      isInvalidatable
      || LayoutBoundsProbe.isRecording
      || (initialFlags
        & (RENDER_FLAG_NEEDS_DEPENDENCY_SCOPE | RENDER_FLAG_HAS_ACTIONS
          | RENDER_FLAG_HAS_TAP_OR_NAV | RENDER_FLAG_HAS_GESTURES_OR_DRAG
          | RENDER_FLAG_HAS_LOGGING | RENDER_FLAG_HAS_INTERNAL_LIFECYCLE))
        != 0
    let nodeId = needsNodeId ? node.id(vp: vp) : ""
    let resolvedNode =
      isLive
      ? node
      : (viewportState.findNodeById(nodeId) ?? node)
    let flags = (isLive && localGeneration == 0) ? initialFlags : resolvedNode.renderFlags(vp: vp)
    let trackedNodeId = isInvalidatable ? nodeId : ""
    let trackedHandle: Int64 = isInvalidatable ? resolvedNode.handle : -1
    let trackedSlot = TrackedNodeSlot(vp: vp, handle: trackedHandle)
    // A subtree redraw (`NodeInvalidationTracker.requestSubtreeRedraw`) reaches the lean children,
    // which have no subscription of their own, through a changed `renderEnv`.
    let subtreeRedraw =
      isInvalidatable ? nodeInvalidation.subtreeRedrawGeneration(for: trackedNodeId) : 0
    NodeRenderer(
      node: resolvedNode,
      nodeId: nodeId,
      flags: flags,
      env: env.withSubtreeRedraw(generation: subtreeRedraw),
      stateStore: stateStore,
      navigationListener: navigationListener,
      parentType: parentType,
      parentDirection: parentDirection,
      parent: parent,
      parentWidth: parentWidth,
      parentHeight: parentHeight,
      siblingIndex: siblingIndex,
      localGeneration: localGeneration
    ).render()
      .onReceive(
        isInvalidatable ? nodeInvalidation.publisher(for: trackedNodeId) : Self.emptyPublisher
      ) { _ in
        localGeneration &+= 1
      }
      .onDisappear {
        guard isInvalidatable else { return }
        wasReleased = true
        releasedHandle = trackedHandle
        let idToRelease = mountedNodeId.isEmpty ? trackedNodeId : mountedNodeId
        mountedNodeId = ""
        // Self-healing: `wasReleased` re-renders this view once when it appears again.
        // Only mark as `selfHealing` when the node is still visible in the arena (e.g. scrolled
        // off-screen in a lazy container). When `hiddenVal` is true, `InvalidatableSwiftUINode`
        // stays mounted as `EmptyView()` and must not be added to `releasedNodeIds`, otherwise
        // `invalidationTargets` skips walking up to the mounted ancestor when `hiddenVal` flips
        // back to false.
        nodeInvalidation.release(
          nodeId: idToRelease, selfHealing: !resolvedNode.hiddenVal(vp: vp))
      }
      .onAppear {
        guard isInvalidatable else { return }
        mountedNodeId = trackedNodeId
        nodeInvalidation.mount(nodeId: trackedNodeId)
        if (flags & RENDER_FLAG_HAS_REACTIVE_BINDINGS) != 0 {
          nodeInvalidation.registerStateKeys(
            resolvedNode.declaredStateDependencies(vp: vp), for: trackedNodeId)
        }
        // `release` dropped this node's observed dependencies along with its subscription, and
        // state that moved meanwhile was not delivered to it. One body evaluation on the way back
        // in re-records the dependencies and picks up whatever changed -- unless the view comes
        // back for another handle (a keyed row re-inserted), whose body has just run for it.
        if wasReleased {
          wasReleased = false
          if trackedHandle == releasedHandle {
            localGeneration &+= 1
          }
          releasedHandle = -1
        }
        // Root nodes (no parent) close the render timing window opened when the layout was applied.
        if parent == nil {
          RenderTelemetry.shared.complete(surfaceId: trackedNodeId)
        }
      }
      .onValueChange(of: trackedSlot) { _ in
        guard isInvalidatable else {
          if !mountedNodeId.isEmpty {
            nodeInvalidation.release(nodeId: mountedNodeId)
            mountedNodeId = ""
          }
          return
        }
        if mountedNodeId != trackedNodeId {
          if !mountedNodeId.isEmpty {
            nodeInvalidation.release(nodeId: mountedNodeId)
          }
          mountedNodeId = trackedNodeId
          nodeInvalidation.mount(nodeId: trackedNodeId)
        }
        let declared =
          (flags & RENDER_FLAG_HAS_REACTIVE_BINDINGS) != 0
          ? resolvedNode.declaredStateDependencies(vp: vp) : []
        nodeInvalidation.setDeclaredStateKeys(declared, for: trackedNodeId)
        if parent == nil {
          RenderTelemetry.shared.complete(surfaceId: trackedNodeId)
        }
      }
  }
}

private final class UnmountRetentionBox {
  var wasVisible = false

  /// Records that the node rendered visible (so a later `hidden` keeps it composed while its exit
  /// batch runs) and returns whether it is exiting. Mutates outside the `ViewBuilder` statements.
  func noteRender(isHidden: Bool, canUnmount: Bool) -> Bool {
    if !isHidden && canUnmount { wasVisible = true }
    return isHidden && canUnmount && wasVisible
  }
}

/// Mounted only for nodes that carry interaction-state styles or keyframe animations, isolating
/// the `@State` storage boxes (`isHovered`, `isPressed`, `isFocused`, `continuousAnimPhase`,
/// `unmountBox`, `unmountGeneration`) from all other nodes.
private struct InteractiveSwiftUINode: View {
  let renderer: NodeRenderer
  @State private var isHovered = false
  @State private var isPressed = false
  @State private var isFocused = false
  @State private var continuousAnimPhase = false
  @State private var unmountBox = UnmountRetentionBox()
  @State private var unmountGeneration = 0

  var body: some View {
    let _ = unmountGeneration
    let vp = renderer.vp
    let mayBeHidden = (renderer.flags & RENDER_FLAG_HAS_LOCAL_SCOPE_OR_VISIBILITY) != 0
    let isHidden = mayBeHidden && renderer.node.hiddenVal(vp: vp)
    let canUnmount =
      (renderer.flags & RENDER_FLAG_HAS_ANIMATION) != 0
      && renderer.node.hasUnmountTransition(vp: vp)
    let isExiting = unmountBox.noteRender(isHidden: isHidden, canUnmount: canUnmount)
    renderer.withInteractiveState(
      isHovered: isHovered,
      isPressed: isPressed,
      isFocused: isFocused,
      continuousAnimPhase: continuousAnimPhase,
      isExiting: isExiting,
      isHoveredBinding: $isHovered,
      isPressedBinding: $isPressed,
      isFocusedBinding: $isFocused,
      setContinuousAnimPhase: { continuousAnimPhase = $0 },
      onUnmountFinished: {
        unmountBox.wasVisible = false
        unmountGeneration &+= 1
      }
    ).renderCore()
  }
}

/// Stack-allocated helper (not a `View` struct) that lowers an Aether `UpbNode` into concrete
/// SwiftUI primitives without introducing an extra `AttributeGraph` view boundary per node.
@MainActor
struct NodeRenderer {
  var node: UpbNode
  var nodeId: String
  var flags: UInt64
  var env: RenderEnv
  var stateStore: StateStore
  weak var navigationListener: NavigationListener?
  var parentType: ClientNodeType? = nil
  var parentDirection: Int32 = STACK_DIRECTION_UNSPECIFIED
  var parent: UpbNode? = nil
  var parentWidth: CGFloat? = nil
  var parentHeight: CGFloat? = nil
  var siblingIndex: Int? = nil
  /// Bumped by `NodeInvalidationTracker` when the engine patches this node.
  var localGeneration: Int = 0

  var isHovered: Bool = false
  var isPressed: Bool = false
  var isFocused: Bool = false
  var continuousAnimPhase: Bool = false
  var isExiting: Bool = false
  var isHoveredBinding: Binding<Bool> = .constant(false)
  var isPressedBinding: Binding<Bool> = .constant(false)
  var isFocusedBinding: Binding<Bool> = .constant(false)
  var setContinuousAnimPhase: ((Bool) -> Void)? = nil
  var onUnmountFinished: (() -> Void)? = nil

  var viewportState: AetherHostState { env.viewportState }
  var vp: Int64 { env.vp }
  var nodeInvalidation: NodeInvalidationTracker { env.nodeInvalidation }
  var activeNamespace: String { env.activeNamespace }
  var layoutCache: LayoutCache? { env.layoutCache }
  var sharedElementNamespace: Namespace.ID? { env.sharedElementNamespace }
  var routeTrust: RouteTrust { env.routeTrust }
  var actionScheduler: ActionScheduler? { env.actionScheduler }
  var redrawTrigger: UUID { env.redrawTrigger }
  var layoutDirection: LayoutDirection { env.layoutDirection }
  var isAutoLayoutDirection: Bool { env.isAutoLayoutDirection }

  func withInteractiveState(
    isHovered: Bool,
    isPressed: Bool,
    isFocused: Bool,
    continuousAnimPhase: Bool,
    isExiting: Bool = false,
    isHoveredBinding: Binding<Bool>,
    isPressedBinding: Binding<Bool>,
    isFocusedBinding: Binding<Bool>,
    setContinuousAnimPhase: @escaping (Bool) -> Void,
    onUnmountFinished: (() -> Void)? = nil
  ) -> NodeRenderer {
    var copy = self
    copy.isHovered = isHovered
    copy.isPressed = isPressed
    copy.isFocused = isFocused
    copy.continuousAnimPhase = continuousAnimPhase
    copy.isExiting = isExiting
    copy.isHoveredBinding = isHoveredBinding
    copy.isPressedBinding = isPressedBinding
    copy.isFocusedBinding = isFocusedBinding
    copy.setContinuousAnimPhase = setContinuousAnimPhase
    copy.onUnmountFinished = onUnmountFinished
    return copy
  }

  func withLayoutDirection(_ newDirection: LayoutDirection, isAuto: Bool = false)
    -> NodeRenderer
  {
    var copy = self
    copy.env = env.with(layoutDirection: newDirection, isAutoLayoutDirection: isAuto)
    return copy
  }

  @ViewBuilder
  func render() -> some View {
    if !PerfFlags.leanComposeNode
      || (flags & (RENDER_FLAG_HAS_HOVER_OR_ACTIVE_STYLE | RENDER_FLAG_HAS_ANIMATION)) != 0
    {
      InteractiveSwiftUINode(renderer: self)
    } else {
      renderCore()
    }
  }

  @ViewBuilder
  func renderCore() -> some View {
    let _ = RenderProbe.record(node, vp: vp)
    let hasLifecycle = (flags & RENDER_FLAG_HAS_INTERNAL_LIFECYCLE) != 0
    // Keep the root slot (`parent == nil`) on the same `_ConditionalContent` branch whether or
    // not the active route carries a root `onAppear` mount action, so swapping between static
    // and interactive screens never tears down the root view hierarchy.
    if hasLifecycle || parent == nil {
      scopedContent
        .modifier(visibilityModifier(hasLifecycle: hasLifecycle))
        .onAppear(perform: handleInternalAppear)
        .onValueChange(of: TrackedNodeSlot(vp: vp, handle: hasLifecycle ? node.handle : -1)) {
          newSlot in
          guard newSlot.handle >= 0 else { return }
          setContinuousAnimPhase?(false)
          handleInternalAppear()
        }
        .onDisappear(perform: handleInternalDisappear)
    } else {
      scopedContent
    }
  }

  @ViewBuilder
  private var scopedContent: some View {
    let mayBeHidden = (flags & RENDER_FLAG_HAS_LOCAL_SCOPE_OR_VISIBILITY) != 0
    let needsDepScope = (flags & RENDER_FLAG_NEEDS_DEPENDENCY_SCOPE) != 0
    renderRecordedInternal(mayBeHidden: mayBeHidden, needsDepScope: needsDepScope)
  }

  private func renderRecordedInternal(
    mayBeHidden: Bool, needsDepScope: Bool
  ) -> some View {
    if needsDepScope {
      StateDependencyRecorder.begin(scopeId: nodeId, tracker: nodeInvalidation)
    }
    defer {
      if needsDepScope {
        StateDependencyRecorder.end()
      }
    }
    return renderInternal(mayBeHidden: mayBeHidden)
  }

  /// Visibility triggers (STATE_SEMANTICS.md §11): the node measures its own visible ratio. An
  /// empty modifier when the node has none.
  private func visibilityModifier(hasLifecycle: Bool) -> OptionalVisibilityModifier {
    guard hasLifecycle, (flags & RENDER_FLAG_HAS_ACTIONS) != 0 else {
      return OptionalVisibilityModifier(inner: nil)
    }
    let actions = node.typedActions(vp: vp).filter {
      Visibility.allTriggers.contains($0.trigger)
    }
    guard !actions.isEmpty else { return OptionalVisibilityModifier(inner: nil) }
    let stateStore = stateStore
    let navigationListener = navigationListener
    let layoutCache = layoutCache
    let namespace = activeNamespace
    let trust = routeTrust
    let scheduler = actionScheduler
    let nodeId = nodeId
    return OptionalVisibilityModifier(
      inner: VisibilityModifier(
        actions: actions, key: "\(ObjectIdentifier(stateStore)):\(nodeId)"
      ) { action, event in
        handleProtoAction(
          action,
          stateStore: stateStore,
          navigationListener: navigationListener,
          layoutCache: layoutCache,
          namespace: namespace,
          trust: trust,
          actionKey: "\(nodeId):\(action.trigger):\(action.intersectionRatio)",
          scheduler: scheduler,
          userInitiated: false,
          event: event
        )
      })
  }

  private func handleInternalAppear() {
    guard (flags & RENDER_FLAG_HAS_INTERNAL_LIFECYCLE) != 0 else { return }
    if (flags & RENDER_FLAG_HAS_ANIMATION) != 0,
      node.animationTriggerStateKeyStr(vp: vp) == nil,
      !node.animationTracksList(vp: vp).isEmpty
    {
      let delaySec = Double(node.animationDelayMsVal(vp: vp) ?? 0) / 1000.0
      if delaySec > 0 {
        DispatchQueue.main.asyncAfter(deadline: .now() + delaySec) {
          setContinuousAnimPhase?(true)
        }
      } else {
        setContinuousAnimPhase?(true)
      }
    }
    if (flags & RENDER_FLAG_HAS_TAP_OR_NAV) != 0,
      let linkNav = node.linkNavigationVal(vp: vp),
      node.effectivePrefetchStrategyVal(vp: vp) == .viewport,
      !linkNav.url.isEmpty
    {
      PrefetchManager.shared.prefetch(
        route: linkNav.url, trust: routeTrust,
        stateStore: stateStore)
    }
    if (flags & RENDER_FLAG_HAS_ACTIONS) != 0 {
      if let protoAct = node.protoAction(forTrigger: "onAppear", vp: vp) {
        handleProtoAction(
          protoAct,
          stateStore: stateStore,
          navigationListener: navigationListener,
          layoutCache: layoutCache,
          namespace: activeNamespace,
          trust: routeTrust,
          actionKey: "\(nodeId):onAppear",
          scheduler: actionScheduler
        )
      } else if let onAppearAction = node.actionScriptPayload(forTrigger: "onAppear", vp: vp),
        !onAppearAction.isEmpty
      {
        runScriptPayload(
          onAppearAction,
          actionKey: "\(nodeId):onAppear",
          stateStore: stateStore,
          navigationListener: navigationListener,
          layoutCache: layoutCache,
          namespace: activeNamespace,
          trust: routeTrust,
          scheduler: actionScheduler
        )
      }
    }
  }

  private func handleInternalDisappear() {
    guard (flags & RENDER_FLAG_HAS_INTERNAL_LIFECYCLE) != 0,
      (flags & RENDER_FLAG_HAS_ACTIONS) != 0
    else { return }
    if let protoAct = node.protoAction(forTrigger: "onDisappear", vp: vp) {
      handleProtoAction(
        protoAct,
        stateStore: stateStore,
        navigationListener: navigationListener,
        layoutCache: layoutCache,
        namespace: activeNamespace,
        trust: routeTrust,
        actionKey: "\(nodeId):onDisappear",
        scheduler: actionScheduler
      )
    } else if let onDisappearAction = node.actionScriptPayload(
      forTrigger: "onDisappear", vp: vp), !onDisappearAction.isEmpty
    {
      runScriptPayload(
        onDisappearAction,
        actionKey: "\(nodeId):onDisappear",
        stateStore: stateStore,
        navigationListener: navigationListener,
        layoutCache: layoutCache,
        namespace: activeNamespace,
        trust: routeTrust,
        scheduler: actionScheduler
      )
    }
  }

  @ViewBuilder
  private func renderInternal(mayBeHidden: Bool) -> some View {
    // Typed `hidden` (HTML `hidden`: not rendered at all). Distinct from
    // `a11y_hidden`, which renders but leaves the a11y tree. `RENDER_FLAG_HAS_LOCAL_SCOPE_OR_VISIBILITY`
    // is set for `hidden` and for `display: none`, and `hidden(vp:)` answers both.
    if isNodeHidden(mayBeHidden: mayBeHidden) {
      EmptyView()
    } else if let popover = targetablePopoverMode {
      // HTML `popover`: hidden until a `popovertarget` opens it, then drawn above the page
      // (`PopoverContainer`, NavigationComponents.swift; Android `RenderPopoverNode`).
      PopoverContainer(
        node: node, vp: vp, mode: popover,
        hasBackground: (flags & RENDER_FLAG_HAS_BACKGROUND_COLOR) != 0, stateStore: stateStore
      ) {
        renderUpbNodeContent()
      }
    } else {
      renderUpbNodeContent()
    }
  }

  /// The node's `popover_mode`, or nil when it is not a popover. Only an authored id can be a
  /// `popovertarget`, and an authored id sets `RENDER_FLAG_MAY_BE_INVALIDATED`, so every other node
  /// skips the read.
  private var targetablePopoverMode: PopoverMode? {
    guard (flags & RENDER_FLAG_MAY_BE_INVALIDATED) != 0 else { return nil }
    return popoverMode(of: node.popoverMode(vp: vp))
  }

  private func isNodeHidden(mayBeHidden: Bool) -> Bool {
    guard mayBeHidden, !isExiting else { return false }
    return node.hiddenVal(vp: vp)
  }

  @ViewBuilder
  private func renderUpbNodeContent() -> some View {
    let rawNodeType =
      PerfFlags.precomputedTreeAndAbi
      ? renderFlagsNodeType(flags, node: node, vp: vp)
      : ClientNodeType.fromProtoType(node.type(vp: vp))
    let isUndecoratedOrInlineTextHeading =
      (flags & RENDER_FLAG_ANY_DECORATION_MASK) == 0
      || (PerfFlags.precomputedTreeAndAbi
        && (flags & ~RENDER_FLAG_HAS_A11Y_PROPS & RENDER_FLAG_ANY_DECORATION_MASK) == 0
        && renderFlagsNodeType(flags) == .text
        && !ComponentRegistry.shared.hasHostOverride(for: .text)
        && (node.typoHi(vp: vp) & TYPO_FLAG_A11Y_HEADING_ONLY) != 0)
    if (rawNodeType == .dialog || rawNodeType == .drawer)
      && !ComponentRegistry.shared.hasHostOverride(for: rawNodeType)
      && !LayoutBoundsProbe.isRecording
      && ViewportOverlayRegistry.shared.isHosted(
        viewportState: viewportState, stateStore: stateStore)
    {
      EmptyView()
    } else if isUndecoratedOrInlineTextHeading {
      let nodeTypeVal =
        PerfFlags.precomputedTreeAndAbi
        ? renderFlagsNodeType(flags, node: node, vp: vp)
        : ClientNodeType.fromProtoType(node.type(vp: vp))
      let isFillableContainer =
        (flags & RENDER_FLAG_IS_PLAIN_STATIC_TEXT) == 0
        && (nodeTypeVal.isStackLayout || nodeTypeVal == .box || nodeTypeVal == .router
          || nodeTypeVal == .route)
      let fillW =
        isFillableContainer && stackShouldFillWidth(isAbsNode: false, nodeTypeVal: nodeTypeVal)
      let fillH =
        isFillableContainer && stackShouldFillHeight(isAbsNode: false, nodeTypeVal: nodeTypeVal)
      if fillW || fillH {
        renderBody(flags: flags)
          .frame(
            maxWidth: fillW ? .infinity : nil,
            maxHeight: fillH ? .infinity : nil,
            alignment: .topLeading
          )
          .gated(
            LayoutBoundsProbe.isRecording,
            BoundsCaptureModifier(
              isEnabled: true, nodeId: nodeId, margin: EdgeInsets(), offsetStart: 0.0,
              offsetTop: 0.0
            )
          )
      } else {
        renderBody(flags: flags)
          .gated(
            LayoutBoundsProbe.isRecording,
            BoundsCaptureModifier(
              isEnabled: true, nodeId: nodeId, margin: EdgeInsets(), offsetStart: 0.0,
              offsetTop: 0.0
            )
          )
      }
    } else {
      renderStyledNodeContent(flags: flags)
    }
  }

  private func makeComponentContext() -> SwiftUIComponentContext {
    SwiftUIComponentContext(
      stateStore: stateStore,
      navigationListener: navigationListener,
      layoutCache: layoutCache,
      activeNamespace: activeNamespace,
      viewportState: viewportState,
      vp: vp,
      parent: parent,
      parentType: parentType,
      parentDirection: parentDirection,
      siblingIndex: siblingIndex,
      trust: routeTrust,
      scheduler: actionScheduler,
      renderEnv: PerfFlags.leanComposeNode ? env : nil,
      isFocusedBinding: isFocusedBinding,
      localGeneration: localGeneration
    )
  }

  /// Whether an `hr` node is painted -- a background, a border or a border side -- and so drawn by
  /// its box rather than as the UA's native rule. Android uses the same test
  /// (`AetherHost.kt`'s `paintedRule`). Size alone paints nothing, so a sized but unpainted
  /// rule keeps the native line, inside its box.
  private var hrIsPainted: Bool {
    node.backgroundColorVal(vp: vp, viewportState: viewportState) != nil
      || node.borderVal(vp: vp, viewportState: viewportState) != nil
      || node.borderSidesVal(vp: vp, viewportState: viewportState) != nil
  }

  @ViewBuilder
  func renderBody(flags: UInt64) -> some View {
    let semanticTag =
      (flags & RENDER_FLAG_IS_VOID_ELEMENT) != 0 ? node.semanticTagValue(vp: vp) : .unspecified
    // `semantic_tag` HR / BR are void elements on web (`html.rs` L95-96 emit
    // `<hr>` / `<br>`): they never render children or text, whatever the node
    // type, so they short-circuit the registry. iOS used to route them through
    // the normal builder, so an `<hr>` came out as an empty zero-height box and
    // a `<br>` as nothing at all.
    if semanticTag == .hr && hrIsPainted {
      // A painted rule (the `hr` / `.ae-divider` rules fill a 1px box with
      // `--color-border`; `.ae-divider-vertical` makes it 1px wide and stretched) is
      // that box: the box-model and paint modifiers around this body size, fill and
      // stroke it, so a native line here would double it, force it horizontal and
      // ignore its colour. The clear body fills whatever box they give it.
      Color.clear
    } else if semanticTag == .hr {
      // Unpainted (no stylesheet, or only a size): the UA default, a 1pt rule along
      // the top of the box, which spans the container unless a width is set.
      let rule = Color(PlatformColor.aetherSeparator)
        .frame(height: 1)
        .frame(maxWidth: .infinity)
      if node.heightCgFloat(vp: vp, viewportState: viewportState) != nil {
        // The box model gives the box its height; the rule stays at its top.
        rule.frame(maxHeight: .infinity, alignment: .top)
      } else {
        rule
      }
    } else if semanticTag == .br {
      // A line break: an empty, full-width spacer one line tall. TEXT's default
      // line-height is 1.4em, and 14pt is the inherited body size the TEXT
      // builder falls back to.
      let lineHeight =
        (node.resolvedFontSizeVal(vp: vp, viewportState: viewportState)?
          .resolved(fontSize: 14) ?? 14) * 1.4
      Color.clear
        .frame(maxWidth: .infinity)
        .frame(height: lineHeight)
    } else {
      let nodeType: ClientNodeType =
        (flags & RENDER_FLAG_IS_PLAIN_STATIC_TEXT) != 0
        ? .text
        : (PerfFlags.precomputedTreeAndAbi
          ? renderFlagsNodeType(flags, node: node, vp: vp)
          : ClientNodeType.fromProtoType(node.type(vp: vp)))
      if nodeType == .lazyView && !ComponentRegistry.shared.hasHostOverride(for: .lazyView) {
        let ctx = makeComponentContext()
        if let mcpView = McpAppHost.lazyView(for: node, context: ctx) {
          mcpView
        } else {
          // Loads its layout.
          LazyView(node: node, context: ctx)
        }
      } else if nodeType == .text && !ComponentRegistry.shared.hasHostOverride(for: .text)
        && (flags & RENDER_FLAG_IS_PLAIN_STATIC_TEXT) == 0
        && isRichText(
          node: node,
          vp: vp,
          onFastText: PerfFlags.fastText && PerfFlags.precomputedTreeAndAbi
        )
      {
        // Milestone 2 rich text (RichText.swift).
        RichText(
          node: node, vp: vp, context: makeComponentContext(), layoutDirection: layoutDirection)
      } else if nodeType == .text && !ComponentRegistry.shared.hasHostOverride(for: .text) {
        renderAetherTextNode(
          node: node,
          vp: vp,
          flags: flags,
          viewportState: viewportState,
          stateStore: stateStore,
          layoutDirection: layoutDirection,
          parent: parent,
          makeContext: makeComponentContext
        )
      } else if nodeType == .stack && !ComponentRegistry.shared.hasHostOverride(for: .stack) {
        renderAetherStackNode(
          node: node, vp: vp, flags: flags, context: makeComponentContext())
      } else if nodeType == .box,
        let semanticKey = semanticBoxBuilderKey(node: node, vp: vp, flags: flags),
        let semanticBuilder = ComponentRegistry.shared.get(type: semanticKey)
      {
        // `<meter>` / `<details>`: a BOX whose element has a native rendering.
        semanticBuilder(node, makeComponentContext())
      } else if nodeType == .box && !ComponentRegistry.shared.hasHostOverride(for: .box) {
        renderAetherBoxNode(
          node: node, vp: vp, flags: flags, context: makeComponentContext())
      } else if nodeType == .button && !ComponentRegistry.shared.hasHostOverride(for: .button) {
        renderAetherButtonNode(node: node, vp: vp, context: makeComponentContext())
      } else if nodeType == .input && !ComponentRegistry.shared.hasHostOverride(for: .input) {
        renderAetherInputNode(node: node, vp: vp, context: makeComponentContext())
      } else if nodeType == .scrollView
        && !ComponentRegistry.shared.hasHostOverride(for: .scrollView)
      {
        renderAetherScrollViewNode(node: node, vp: vp, context: makeComponentContext())
      } else if nodeType == .each && !ComponentRegistry.shared.hasHostOverride(for: .each) {
        RepeaterView(node: node, context: makeComponentContext())
      } else {
        renderRegistryBody(nodeType: nodeType)
      }
    }
  }

  /// Built-ins dispatch by `ClientNodeType` alone: the registry entry is the type's
  /// `registryKey`, never the node's `custom_type`. A `CUSTOM` node goes to the "custom" builder,
  /// which looks its `custom_type` up among the host's registrations only.
  @ViewBuilder
  private func renderRegistryBody(nodeType: ClientNodeType) -> some View {
    let typeKey = nodeType.registryKey
    if let builder = ComponentRegistry.shared.get(type: typeKey) {
      builder(node, makeComponentContext())
    } else {
      VStack {
        Text("Unresolved Component: \(typeKey) [#\(node.id(vp: vp))]")
          .font(.system(size: 11))
      }
      .frame(width: 100, height: 100)
      .background(Color.gray.opacity(0.3))
      .cornerRadius(8)
    }
  }
}

// MARK: - SwiftUI Custom Components Registry

public typealias SwiftUIComponentRenderer = (
  _ attributes: [String: String],
  _ children: [UpbNode],
  _ context: RenderingContext
) -> AnyView

/// Host-registered custom renderers keyed by `custom_type`. Registration happens from host code
/// (any thread, usually app start) while lookups run on the render path, so both go through one
/// lock, as `ComponentRegistry` does.
public final class LegacyComponentRegistry {
  private static let lock = NSLock()
  // Guarded by `lock` in `register(type:renderer:)` and `get(type:)`.
  private nonisolated(unsafe) static var registry: [String: SwiftUIComponentRenderer] = {
    var reg: [String: SwiftUIComponentRenderer] = [:]
    reg["RichMap"] = { attributes, children, context in
      let lat = Double(attributes["latitude"] ?? "") ?? 37.7749
      let lng = Double(attributes["longitude"] ?? "") ?? -122.4194
      let zoom = Double(attributes["zoom"] ?? "") ?? 12.0
      return AnyView(
        RenderMapView(
          latitude: lat,
          longitude: lng,
          zoom: zoom,
          children: children,
          context: context
        )
      )
    }
    return reg
  }()

  public static func register(type: String, renderer: @escaping SwiftUIComponentRenderer) {
    lock.lock()
    defer { lock.unlock() }
    registry[type] = renderer
  }

  public static func get(type: String) -> SwiftUIComponentRenderer? {
    lock.lock()
    defer { lock.unlock() }
    return registry[type]
  }
}

public struct RenderingContext: @unchecked Sendable {
  public let viewportState: AetherHostState
  public let stateStore: StateStore
  public weak var navigationListener: NavigationListener?

  public init(
    viewportState: AetherHostState,
    stateStore: StateStore,
    navigationListener: NavigationListener? = nil
  ) {
    self.viewportState = viewportState
    self.stateStore = stateStore
    self.navigationListener = navigationListener
  }

  public func renderUpbNode(node: UpbNode) -> AnyView {
    return AnyView(
      RenderSwiftUINode(
        node: node,
        viewportState: viewportState,
        stateStore: stateStore,
        navigationListener: navigationListener
      )
    )
  }
}

public struct RenderMapView: View {
  let latitude: Double
  let longitude: Double
  let zoom: Double
  let children: [UpbNode]
  let context: RenderingContext

  @State private var region: MKCoordinateRegion

  nonisolated public init(
    latitude: Double, longitude: Double, zoom: Double, children: [UpbNode],
    context: RenderingContext
  ) {
    self.latitude = latitude
    self.longitude = longitude
    self.zoom = zoom
    self.children = children
    self.context = context

    let spanVal = 360.0 / pow(2.0, zoom)
    let span = MKCoordinateSpan(latitudeDelta: spanVal, longitudeDelta: spanVal)

    _region = State(
      initialValue: MKCoordinateRegion(
        center: CLLocationCoordinate2D(latitude: latitude, longitude: longitude),
        span: span
      ))
  }

  public var body: some View {
    Map(coordinateRegion: $region)
      .frame(maxWidth: .infinity, maxHeight: .infinity)
  }
}
