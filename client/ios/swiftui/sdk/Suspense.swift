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

import SwiftUI
import aether_client_core_shared

/// State-store key listing the ids of the `SUSPENSE`s whose content is pending, separated by
/// whitespace (`conformance/STATE_SEMANTICS.md` "Suspense pending state", README §7 rule 4d). A
/// pending `SUSPENSE` shows its `FALLBACK`; its content stays mounted, hidden, so the suspension
/// sources under it keep loading. Android's `SUSPENSE_PENDING_KEY`.
let aetherSuspensePendingKey = "sys.suspense_pending"

/// State-store key holding the registered suspension sources, as whitespace-separated
/// `<suspenseId>|<sourceId>` tokens. `aetherSuspensePendingKey` is derived from it.
let aetherSuspenseSourcesKey = "sys.suspense_sources"

/// State-store key naming the kinds of suspension source this client loads, written before each
/// layout apply (`applyAetherLayout`). The core seeds a `<suspenseId>|seed` token for every
/// `SUSPENSE` whose content holds one, so it is pending from the layout's first frame
/// (STATE_SEMANTICS.md §27 rule 5). Android's `SUSPENSE_LOADERS_KEY`.
let aetherSuspenseLoadersKey = "sys.suspense_loaders"

/// The kinds of suspension source the SwiftUI client loads: lazy views and MCP App embeds.
let aetherSuspenseLoaders = "lazy_view mcp_app"

/// The source id of a core-seeded token (`<suspenseId>|seed:<owner>`).
let aetherSuspenseSeedSource = "seed"

/// State-store key naming the viewport a layout is about to be applied to: the core tags that
/// apply's seeds `seed:<owner>`, so each viewport drops only its own (a lazy view's sub-viewport
/// shares its owner's store). Android's `SUSPENSE_SEED_OWNER_KEY`.
let aetherSuspenseSeedOwnerKey = "sys.suspense_seed_owner"

/// Serializes "name the owner, apply the layout": lazy views and prebuilt screens apply off the
/// main actor, into a shared store.
private let aetherSuspenseSeedApplyLock = NSLock()

/// The seed owner id of `viewportState`: its raw pointer, as in its suspension-source ids.
func aetherSuspenseSeedOwner(_ viewportState: AetherHostState) -> String {
  String(viewportState.getRawPointerOrZero())
}

/// Applies a serialized layout (the core's `applySerializedLayout`) with the suspenses whose
/// sources this client loads seeded pending, tagged with this viewport. Every SDK layout apply
/// goes through here. The viewport drops its unclaimed seeds once its root has rendered two
/// frames (`SuspenseSeedSettler`).
func applyAetherLayout(
  bytes: Data, viewportState: AetherHostState, stateStore: StateStore
) throws {
  aetherSuspenseSeedApplyLock.lock()
  defer { aetherSuspenseSeedApplyLock.unlock() }
  if stateStore.getState(key: aetherSuspenseLoadersKey) != aetherSuspenseLoaders {
    stateStore.setState(key: aetherSuspenseLoadersKey, value: aetherSuspenseLoaders)
  }
  let owner = aetherSuspenseSeedOwner(viewportState)
  stateStore.setState(key: aetherSuspenseSeedOwnerKey, value: owner)
  try applySerializedLayout(bytes: bytes, viewportState: viewportState, stateStore: stateStore)
  // The shell of a streamed layout: the rest of its response follows into this viewport
  // (STATE_SEMANTICS.md §27 rule 6).
  if let rest = LayoutStreams.shared.claim(bytes) {
    LayoutStreams.shared.drain(rest, into: viewportState)
  }
  // A viewport no SwiftUI root renders (the flat canvas draws its own) has no settler: its seeds
  // are dropped after a few frames instead.
  Task { @MainActor in
    await aetherAwaitFrames(4)
    if !SuspenseSeedSettler.rootedOwners.contains(owner) {
      settleSuspenseSeeds(stateStore, owner: owner)
    }
  }
}

#if canImport(UIKit)
  /// Counts display frames (`CADisplayLink`) for `aetherAwaitFrames`.
  @MainActor
  private final class FrameWaiter: NSObject {
    private var remaining: Int
    private var continuation: CheckedContinuation<Void, Never>?
    private var link: CADisplayLink?

    init(frames: Int) {
      remaining = max(1, frames)
      super.init()
    }

    func wait() async {
      await withCheckedContinuation { (cont: CheckedContinuation<Void, Never>) in
        continuation = cont
        let link = CADisplayLink(target: self, selector: #selector(tick))
        link.add(to: .main, forMode: .common)
        self.link = link
      }
    }

    @objc private func tick() {
      remaining -= 1
      guard remaining <= 0 else { return }
      link?.invalidate()
      link = nil
      continuation?.resume()
      continuation = nil
    }
  }
#endif

/// Suspends until `frames` display frames have passed.
@MainActor
func aetherAwaitFrames(_ frames: Int) async {
  #if canImport(UIKit)
    let waiter = FrameWaiter(frames: frames)
    await waiter.wait()
  #else
    try? await Task.sleep(nanoseconds: UInt64(max(1, frames)) * 16_666_667)
  #endif
}

/// On a viewport's root: once its tree (`revision`) has rendered two frames, in which its
/// sources mount and register, drops the viewport's seeds no source claimed
/// (STATE_SEMANTICS.md §27 rule 5). Android's settle in `RenderComposeNode`.
struct SuspenseSeedSettler: ViewModifier {
  let viewportState: AetherHostState
  let stateStore: StateStore
  let revision: UInt64

  /// The owners whose viewport root is on screen with a settler (`applyAetherLayout` leaves their
  /// seeds to it).
  @MainActor static var rootedOwners = Set<String>()

  func body(content: Content) -> some View {
    let owner = aetherSuspenseSeedOwner(viewportState)
    return
      content
      .onAppear { Self.rootedOwners.insert(owner) }
      .onDisappear { Self.rootedOwners.remove(owner) }
      .task(id: revision) {
        Self.rootedOwners.insert(owner)
        await aetherAwaitFrames(2)
        if Task.isCancelled { return }
        settleSuspenseSeeds(stateStore, owner: owner)
      }
  }
}

/// Whether the `aetherSuspensePendingKey` value `pending` lists suspense `id`.
func isPendingSuspense(_ pending: String?, id: String?) -> Bool {
  guard let pending, let id, !id.isEmpty else { return false }
  return pending.split(whereSeparator: { $0.isWhitespace }).contains { $0 == id }
}

/// The id of the `SUSPENSE` a suspension source at `node` suspends: the nearest `SUSPENSE`
/// ancestor that has a `FALLBACK` child, skipping one whose `FALLBACK` holds `node` (a
/// fallback's own loads never hold its suspense back). Nil when there is none, or it has no id.
func nearestSuspenseId(vp: Int64, node: UpbNode) -> String? {
  var prev = node
  var parent = node.parent(vp: vp)
  var depth = 0
  while parent.isValid && depth < 256 {
    depth += 1
    if parent.nodeType(vp: vp) == .suspense {
      let viaFallback = prev.nodeType(vp: vp) == .fallback
      let hasFallback = parent.children(vp: vp).contains { $0.nodeType(vp: vp) == .fallback }
      if !viaFallback && hasFallback {
        let id = parent.id(vp: vp)
        return id.isEmpty ? nil : id
      }
    }
    prev = parent
    parent = parent.parent(vp: vp)
  }
  return nil
}

/// The source tokens after `sourceId` suspends `suspenseId`, or settles everywhere when
/// `suspenseId` is nil, from the current `aetherSuspenseSourcesKey` value. Pure, for tests.
func nextSuspenseSources(_ current: String?, suspenseId: String?, sourceId: String) -> [String] {
  let tokens = (current ?? "").split(whereSeparator: { $0.isWhitespace }).map(String.init)
  guard let suspenseId else {
    return tokens.filter { token in
      guard let bar = token.firstIndex(of: "|") else { return true }
      return token[token.index(after: bar)...] != Substring(sourceId)
    }
  }
  // The first real source of a suspense replaces its seed (whichever viewport seeded it).
  let token = "\(suspenseId)|\(sourceId)"
  let kept = tokens.filter { t in
    guard let bar = t.firstIndex(of: "|") else { return true }
    return t[..<bar] != Substring(suspenseId) || !isSeedSource(String(t[t.index(after: bar)...]))
  }
  return kept.contains(token) ? kept : kept + [token]
}

/// Whether source id `source` is a core seed, of `owner` when given.
private func isSeedSource(_ source: String, owner: String? = nil) -> Bool {
  if let owner {
    return source == aetherSuspenseSeedSource || source == "\(aetherSuspenseSeedSource):\(owner)"
  }
  return source == aetherSuspenseSeedSource || source.hasPrefix("\(aetherSuspenseSeedSource):")
}

/// The source tokens of `current` without `owner`'s seeds. Pure, for tests.
func unseededSuspenseSources(_ current: String?, owner: String) -> [String] {
  (current ?? "").split(whereSeparator: { $0.isWhitespace }).map(String.init).filter { token in
    guard let bar = token.firstIndex(of: "|") else { return true }
    return !isSeedSource(String(token[token.index(after: bar)...]), owner: owner)
  }
}

/// The `aetherSuspensePendingKey` value derived from source `tokens`: their suspense ids, once
/// each, in first-registration order.
func pendingSuspenseIds(_ tokens: [String]) -> String {
  var seen: [String] = []
  for token in tokens {
    let id = String(token.split(separator: "|", maxSplits: 1).first ?? "")
    if !id.isEmpty && !seen.contains(id) { seen.append(id) }
  }
  return seen.joined(separator: " ")
}

private func isSuspenseToken(_ s: String) -> Bool {
  !s.isEmpty && !s.contains { $0.isWhitespace || $0 == "|" }
}

@MainActor
private func writeSuspenseSources(_ stateStore: StateStore, _ tokens: [String]) {
  let sources = tokens.joined(separator: " ")
  if sources != (stateStore.getState(key: aetherSuspenseSourcesKey) ?? "") {
    stateStore.setState(key: aetherSuspenseSourcesKey, value: sources)
  }
  let pending = pendingSuspenseIds(tokens)
  if pending != (stateStore.getState(key: aetherSuspensePendingKey) ?? "") {
    stateStore.setState(key: aetherSuspensePendingKey, value: pending)
  }
}

/// Registers `sourceId` as pending under suspense `suspenseId`: a source (a lazy view's first
/// load, an MCP App's first resolution) started loading.
@MainActor
func suspendSuspense(_ stateStore: StateStore, suspenseId: String, sourceId: String) {
  guard isSuspenseToken(suspenseId), isSuspenseToken(sourceId) else { return }
  writeSuspenseSources(
    stateStore,
    nextSuspenseSources(
      stateStore.getState(key: aetherSuspenseSourcesKey), suspenseId: suspenseId,
      sourceId: sourceId))
}

/// Drops viewport `owner`'s seeds no source claimed (STATE_SEMANTICS.md §27 rule 5): a `SUSPENSE`
/// whose content held a source that did not mount reveals. Another viewport's seeds are left.
@MainActor
func settleSuspenseSeeds(_ stateStore: StateStore, owner: String) {
  guard let current = stateStore.getState(key: aetherSuspenseSourcesKey),
    current.contains("|\(aetherSuspenseSeedSource)")
  else { return }
  writeSuspenseSources(stateStore, unseededSuspenseSources(current, owner: owner))
}

/// Settles `sourceId` (loaded, failed, or gone).
@MainActor
func settleSuspense(_ stateStore: StateStore, sourceId: String) {
  guard let current = stateStore.getState(key: aetherSuspenseSourcesKey), !current.isEmpty else {
    return
  }
  writeSuspenseSources(
    stateStore, nextSuspenseSources(current, suspenseId: nil, sourceId: sourceId))
}

/// A `SUSPENSE` under a non-stack parent: its primary children, or, while `sys.suspense_pending`
/// lists it, its `FALLBACK` with the primary children mounted but hidden (zero-sized, invisible),
/// so their loads continue. A view of its own so the key read is a dependency of this scope.
/// Android's `suspenseBuilder`.
struct SuspenseView: View {
  let node: UpbNode
  let context: SwiftUIComponentContext

  var body: some View {
    NodeDependencyScope(scopeId: "\(node.id):suspense", observesInvalidation: true) {
      suspenseContent
    }
  }

  /// Evaluated inside the scope's recorder frame, so the state read here is attributed to it.
  private var suspenseContent: AnyView {
    let vp = context.vp
    let pending = isPendingSuspense(
      context.stateStore.observedState(key: aetherSuspensePendingKey), id: node.id(vp: vp))
    let siblings = identifiedSiblings(
      node.children(vp: vp).filter { pending || $0.nodeType(vp: vp) != .fallback }, vp: vp)
    return AnyView(
      VStack(spacing: 0) {
        ForEach(siblings) { sibling in
          let hidden = pending && sibling.node.nodeType(vp: vp) != .fallback
          RenderSwiftUINode(
            node: sibling.node,
            viewportState: context.viewportState,
            stateStore: context.stateStore,
            navigationListener: context.navigationListener,
            parent: node,
            renderEnv: context.renderEnv
          )
          .frame(width: hidden ? 0 : nil, height: hidden ? 0 : nil, alignment: .topLeading)
          .opacity(hidden ? 0 : 1)
          .accessibilityHidden(hidden)
          .allowsHitTesting(!hidden)
        }
      }
    )
  }
}

/// Whether a stack child is a pending `SUSPENSE`'s hidden content (README §7 rule 4d):
/// `FlexStackLayout` neither sizes it nor gives it a box, so it stays mounted (its loads
/// continue) without taking space or showing.
@available(iOS 16.0, macOS 13.0, *)
struct SuspenseHiddenLayoutKey: LayoutValueKey {
  static let defaultValue = false
}

extension View {
  /// Marks a pending `SUSPENSE`'s content `hidden` (see `SuspenseHiddenLayoutKey`):
  /// invisible, out of the accessibility tree, not hit-testable, and given no box by its stack.
  /// Applied to every child of a stack that flattens a `SUSPENSE`, so revealing it only flips
  /// `hidden` and keeps its identity and state.
  @available(iOS 16.0, macOS 13.0, *)
  func aetherSuspenseContent(hidden: Bool) -> some View {
    self
      .opacity(hidden ? 0 : 1)
      .accessibilityHidden(hidden)
      .allowsHitTesting(!hidden)
      .layoutValue(key: SuspenseHiddenLayoutKey.self, value: hidden)
  }
}

/// `aetherSuspenseContent(hidden:)` on the children of a stack that flattens a `SUSPENSE`
/// (`isEnabled`); nothing on any other stack's children.
@available(iOS 16.0, macOS 13.0, *)
struct SuspenseContentModifier: ViewModifier {
  let isEnabled: Bool
  let hidden: Bool

  @ViewBuilder
  func body(content: Content) -> some View {
    if isEnabled {
      content.aetherSuspenseContent(hidden: hidden)
    } else {
      content
    }
  }
}
