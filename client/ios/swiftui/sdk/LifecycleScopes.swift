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
import os
import aether_client_core_shared

/// Lifecycle scopes (`UIScreen.lifecycle_scopes`, STATE_SEMANTICS.md §11.1) on iOS.
///
/// The core owns the bookkeeping (`core/src/lifecycle.rs`): the screen's scope table, which scopes
/// are live, guard evaluation and the order of a pass. This side runs what a pass returns: each
/// transition's actions synchronously and in order, then derivation, then another pass, until a
/// pass returns nothing (at most `maxPasses`). A surface does this once the screen's state is
/// applied and derived, and after every drained state batch and its derivation, before the batch
/// is rendered. The Android twin is `LifecycleScopes.kt`.
public enum LifecycleScopes {
  /// Passes one transaction may take (`lifecycle::MAX_PASSES`, the web's bound too).
  public static let maxPasses = 8

  /// `lifecycle::LifecycleKind` numbers.
  public static let kindUnmount: Int32 = 0
  public static let kindMount: Int32 = 1

  /// One scope a pass mounted or unmounted, and the actions that run for it, in order.
  public struct Transition: Hashable, Sendable {
    public var scopeId: String
    public var kind: Int32
    public var actions: [ClientAction]

    public var isMount: Bool { kind == LifecycleScopes.kindMount }
  }

  /// Decodes a buffer of `AetherHostState.lifecyclePass(store:)` / `lifecycleLeave()`. A malformed
  /// buffer decodes to the transitions read before the fault.
  public static func decode(_ data: Data) -> [Transition] {
    guard !data.isEmpty else { return [] }
    var c = UpbBinaryCursor(data)
    let count = c.count()
    var out: [Transition] = []
    out.reserveCapacity(count)
    for _ in 0..<count {
      let id = c.str()
      let kind = c.i32()
      let actions = c.list { ClientAction(cursor: &$0) }
      if c.isMalformed { break }
      out.append(Transition(scopeId: id, kind: kind, actions: actions))
    }
    return out
  }

  /// Runs passes until the scopes settle: each pass's actions through `dispatch` (with the action
  /// key it should use), synchronously and in order, then `derive`. Returns whether any scope was
  /// mounted or unmounted. Logs when `maxPasses` passes did not settle.
  @discardableResult
  public static func settle(
    viewportState: AetherHostState,
    stateStore: StateStore,
    dispatch: (ClientAction, String) -> Void,
    derive: () -> Void
  ) -> Bool {
    guard viewportState.lifecycleHasScopes() else { return false }
    var moved = false
    for _ in 0..<maxPasses {
      let transitions = decode(viewportState.lifecyclePass(store: stateStore))
      if transitions.isEmpty { return moved }
      moved = true
      run(transitions, dispatch: dispatch)
      derive()
    }
    RuntimeEnv.shared.logger.error(
      "[Aether Lifecycle] Lifecycle scopes did not settle after \(maxPasses, privacy: .public) passes: their mount and unmount actions keep changing what their guards read."
    )
    return moved
  }

  /// The screen is leaving: runs the live scopes' teardowns (deepest first) through `dispatch`.
  /// Call before the store is reset for the next screen.
  public static func leave(
    viewportState: AetherHostState,
    dispatch: (ClientAction, String) -> Void
  ) {
    guard viewportState.lifecycleHasScopes() else { return }
    run(decode(viewportState.lifecycleLeave()), dispatch: dispatch)
  }

  private static func run(_ transitions: [Transition], dispatch: (ClientAction, String) -> Void) {
    for t in transitions {
      // Kinds 2 and 3 are a watcher's cleanup and run (`core/src/lifecycle.rs`).
      let phase: String
      switch t.kind {
      case LifecycleScopes.kindMount: phase = "mount"
      case 2: phase = "watch-cleanup"
      case 3: phase = "watch"
      default: phase = "unmount"
      }
      for (i, action) in t.actions.enumerated() {
        dispatch(action, "scope:\(t.scopeId):\(phase):\(i)")
      }
    }
  }

  /// The dispatch every surface uses: the action runs as a gesture's would under `trust`, but
  /// synchronously (`inlineScript`) and with `userInitiated: false`.
  static func dispatchAction(
    _ action: ClientAction,
    key: String,
    stateStore: StateStore,
    navigationListener: NavigationListener?,
    layoutCache: LayoutCache?,
    namespace: String,
    trust: RouteTrust,
    scheduler: ActionScheduler?
  ) {
    handleProtoAction(
      action,
      stateStore: stateStore,
      navigationListener: navigationListener,
      layoutCache: layoutCache,
      namespace: namespace,
      trust: trust,
      actionKey: key,
      scheduler: scheduler,
      userInitiated: false,
      inlineScript: true
    )
  }

  /// `settle` with the shared engine for `stateStore` deriving, when the screen has a module.
  @discardableResult
  public static func settle(
    viewportState: AetherHostState,
    stateStore: StateStore,
    navigationListener: NavigationListener?,
    layoutCache: LayoutCache?,
    namespace: String,
    trust: RouteTrust,
    scheduler: ActionScheduler? = nil
  ) -> Bool {
    settle(
      viewportState: viewportState,
      stateStore: stateStore,
      dispatch: { action, key in
        dispatchAction(
          action, key: key, stateStore: stateStore, navigationListener: navigationListener,
          layoutCache: layoutCache, namespace: namespace, trust: trust, scheduler: scheduler)
      },
      derive: {
        if viewportState.hasStateDerivation {
          let engine = getOrCreateAotEngine(for: stateStore, layoutCache: layoutCache)
          let ns =
            !namespace.isEmpty
            ? namespace
            : (!trust.currentRoute.isEmpty ? trust.currentRoute : "default_static")
          let derivBytes = engine.runStateDerivationAndFlushInNamespace(
            viewportState: viewportState, namespaceId: ns)
          dispatchScriptExecutionPluginCalls(
            responseBytes: derivBytes,
            engine: engine,
            trust: trust,
            stateStore: stateStore,
            navigationListener: navigationListener,
            layoutCache: layoutCache,
            namespace: ns,
            scheduler: scheduler)
        }
      }
    )
  }

  /// `leave` with the same dispatch as `settle(viewportState:stateStore:navigationListener:...)`.
  public static func leave(
    viewportState: AetherHostState,
    stateStore: StateStore,
    navigationListener: NavigationListener?,
    layoutCache: LayoutCache?,
    namespace: String,
    trust: RouteTrust,
    scheduler: ActionScheduler? = nil
  ) {
    leave(viewportState: viewportState) { action, key in
      dispatchAction(
        action, key: key, stateStore: stateStore, navigationListener: navigationListener,
        layoutCache: layoutCache, namespace: namespace, trust: trust, scheduler: scheduler)
    }
    // The screen's timers end with it (STATE_SEMANTICS.md §11.2).
    (scheduler ?? ActionScheduler.shared).cancelCommandTimers()
  }
}
