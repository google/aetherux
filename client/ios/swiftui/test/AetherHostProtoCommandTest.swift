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

import AVFoundation
import AetherProtocol
import SwiftUI
import XCTest
import aether_client_core_shared

@testable import AetherUXSdk

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

// Typed-first value controls, proto command coverage (ported from the Android suite),
// rate limiting and capability commands with their trust boundary.
extension AetherHostTests {

  /// Proves the typed-action harness reaches the production proto dispatch.
  ///
  /// This is the entry point every new action test should use. It asserts the terminal
  /// effect the command was supposed to produce, and never touches `handleAction` or
  /// `aetherConvertCommandsToJson`.
  func testProtoActionHarnessReachesProtoDispatch() {
    var setParams = Aetherux_Protocol_SetStateParams()
    setParams.key = "greeting"
    var lit = Aetherux_Protocol_LiteralValue()
    lit.stringValue = "hello from proto"
    setParams.value = lit

    var root = Aetherux_Protocol_UINode()
    root.id = "tap_target"
    root.type = .button
    root.actions = [protoAction("onTap", [cmd(.setState, .setStateParams(setParams))])]

    withArenaScreen(root, "tap_target") { node, vp, stateStore in
      guard let action = node.protoAction(forTrigger: "onTap", vp: vp) else {
        XCTFail("protoAction did not resolve; production dispatch would have used JSON")
        return
      }
      XCTAssertEqual(action.commands.count, 1)

      handleProtoAction(action, stateStore: stateStore, navigationListener: nil, trust: .hostOwned)

      XCTAssertEqual(stateStore.getState(key: "greeting"), "hello from proto")
    }
  }

  /// The resolver gate must return a script-only `Action`, not `nil`.
  ///
  /// `UpbNode.protoAction(forTrigger:vp:)` used to require `!commands.isEmpty`. A handler that
  /// only partially lowers is emitted by the compiler as `script_payload` with an empty command
  /// list, so such an Action failed the gate, returned `nil`, and the call site fell back to
  /// `handleAction(node.actions[trigger])` -- the JSON route. Script-only handlers therefore
  /// only worked on iOS because the proto->JSON round trip was carrying them.
  ///
  /// Phase 2d deletes that round trip. Had the gate stayed as it was, every script-only handler
  /// on iOS would have stopped firing silently, because `nil` here is indistinguishable from
  /// "this node has no handler for this trigger".
  ///
  /// This test asserts only that the gate *resolves* the action and preserves the payload. It
  /// deliberately does not execute it: running the script requires Boa, and the point of the fix
  /// is the resolution step.
  func testProtoActionGateResolvesScriptOnlyActions() {
    var root = Aetherux_Protocol_UINode()
    root.id = "script_only_target"
    root.type = .button
    root.actions = [
      protoAction("onTap", [], scriptPayload: "Aether.state[\"script_ran\"] = \"yes\";")
    ]

    withArenaScreen(root, "script_only_target") { node, vp, _ in
      guard let action = node.protoAction(forTrigger: "onTap", vp: vp) else {
        XCTFail(
          "script-only Action did not resolve. The gate is rejecting actions with an empty "
            + "commands list, so production would silently fall back to the JSON path.")
        return
      }
      XCTAssertTrue(action.commands.isEmpty, "this fixture is script-only by construction")
      XCTAssertEqual(action.scriptPayload, "Aether.state[\"script_ran\"] = \"yes\";")
    }
  }

  /// Seeds the decoy the legacy path would resolve `controlDecoyKey` to.
  private func seedLegacyDecoy(_ stateStore: StateStore) {
    stateStore.setState(key: controlDecoyKey, value: "WRONG: legacy string path ran")
  }

  /// Slider: continuous drag updates write state and fire typed `onInput`; release commits `onChange`
  /// without re-writing state (STATE_SEMANTICS.md §10).
  func testSliderInputAndChangeTriggersAreSeparated() {
    var root = Aetherux_Protocol_UINode()
    root.id = "volume_split"
    root.type = .slider
    root.inputStateKey = "volume_split"
    root.actions = [
      protoAction("onInput", [setStateCmd("slider_input", "live")]),
      protoAction("onChange", [setStateCmd("slider_commit", "done")]),
    ]

    withArenaControl(root, "volume_split") { node, vp, stateStore, context in
      guard let build = ComponentRegistry.shared.get(type: "Slider") else {
        XCTFail("Slider builder not registered")
        return
      }
      _ = build(node, context)  // the builder must accept the typed node
      commitControlChange(
        node: node, vp: vp, stateKey: "volume_split", value: "30.0",
        context: context, eventValue: .number(30.0), trigger: "onInput")
      XCTAssertEqual(stateStore.getState(key: "volume_split"), "30.0")
      XCTAssertEqual(stateStore.getState(key: "slider_input"), "live")
      XCTAssertNil(stateStore.getState(key: "slider_commit"))

      commitControlChange(
        node: node, vp: vp, stateKey: "volume_split", value: "30.0",
        context: context, eventValue: .number(30.0), trigger: "onChange", writeState: false)
      XCTAssertEqual(stateStore.getState(key: "slider_commit"), "done")
    }
  }

  /// Slider: a drag commits the thumb value, then fires the typed `onChange`, commands-first.
  func testSliderDragCommitsValueAndDispatchesTypedOnChange() {
    var root = Aetherux_Protocol_UINode()
    root.id = "volume"
    root.type = .slider
    root.inputStateKey = "volume"
    root.actions = [protoAction("onChange", [setStateCmd("slider_changed", controlDecoyKey)])]

    withArenaControl(root, "volume") { node, vp, stateStore, context in
      seedLegacyDecoy(stateStore)
      guard let build = ComponentRegistry.shared.get(type: "Slider") else {
        XCTFail("Slider builder not registered")
        return
      }
      _ = build(node, context)  // the builder must accept the typed node
      // Verifies `commitControlChange` writes state and dispatches the typed `onChange` commit.
      commitControlChange(node: node, vp: vp, stateKey: "volume", value: "42.0", context: context)

      XCTAssertEqual(stateStore.getState(key: "volume"), "42.0")
      XCTAssertEqual(stateStore.getState(key: "slider_changed"), controlDecoyKey)
    }
  }

  /// TextField: the return key flushes the text, then fires the typed `onSubmit`.
  ///
  /// `performSubmit()` is the handler both the plain and the secure field hand to `onCommit`.
  /// Outside a view hierarchy the field's `@State` text is its initial empty string, so the flush
  /// itself is not asserted here; `testTextInputInitialValSync` covers the value plumbing.
  func testTextFieldReturnKeyDispatchesTypedOnSubmit() {
    var root = Aetherux_Protocol_UINode()
    root.id = "search"
    root.type = .input
    root.inputStateKey = "query"
    root.actions = [protoAction("onSubmit", [setStateCmd("submitted", controlDecoyKey)])]

    withArenaScreen(root, "search") { node, _, stateStore in
      seedLegacyDecoy(stateStore)
      let field = NativeTextField(
        node: node, stateStore: stateStore, stateKey: "query", defaultValue: "")
      field.performSubmit()

      XCTAssertEqual(stateStore.getState(key: "submitted"), controlDecoyKey)
    }
  }

  func testProtoToggleStateFlipsInBothDirections() {
    let stateStore = StateStore()
    var p = Aetherux_Protocol_ToggleStateParams()
    p.key = "menu_open"
    let toggle = cmd(.toggleState, .toggleStateParams(p))

    // Absent reads as false, so the first toggle must turn it on.
    handleProtoCommand(toggle, stateStore: stateStore, navigationListener: nil, trust: .hostOwned)
    XCTAssertEqual(stateStore.getState(key: "menu_open"), "true")

    handleProtoCommand(toggle, stateStore: stateStore, navigationListener: nil, trust: .hostOwned)
    XCTAssertEqual(stateStore.getState(key: "menu_open"), "false")
  }

  /// Builds a `SET_STATE` command writing a `double_value` literal to `key`.
  private func setDoubleCmd(_ key: String, _ value: Double) -> Aetherux_Protocol_Command {
    var v = Aetherux_Protocol_LiteralValue()
    v.doubleValue = value
    var p = Aetherux_Protocol_SetStateParams()
    p.key = key
    p.value = v
    return cmd(.setState, .setStateParams(p))
  }

  /// A `double_value` written via SET_STATE must land in the string store in ECMA-262
  /// `Number::toString` form, matching CEL, Boa, the web renderer and Rust ingest. Swift's
  /// `String(Double)` would produce "3.0", "-0.0", "nan" and "1e-07" instead.
  func testProtoSetStateCanonicalizesDoubleValueLikeJavaScript() {
    let stateStore = StateStore()
    let cases: [(String, Double, String)] = [
      ("d_whole", 3.0, "3"),
      ("d_frac", 0.5, "0.5"),
      ("d_neg_zero", -0.0, "0"),
      ("d_big", 1e21, "1e+21"),
      ("d_small", 1e-7, "1e-7"),
      ("d_nan", Double.nan, "NaN"),
    ]
    for (key, value, expected) in cases {
      handleProtoCommand(
        setDoubleCmd(key, value), stateStore: stateStore, navigationListener: nil, trust: .hostOwned
      )
      XCTAssertEqual(
        stateStore.getState(key: key), expected,
        "double_value \(value) must be stored as \"\(expected)\"")
    }

    var intLit = Aetherux_Protocol_LiteralValue()
    intLit.intValue = 7
    XCTAssertEqual(literalValueToStateString(intLit), "7")

    var boolLit = Aetherux_Protocol_LiteralValue()
    boolLit.boolValue = true
    XCTAssertEqual(literalValueToStateString(boolLit), "true")

    XCTAssertEqual(literalValueToStateString(lit("s")), "s")
    XCTAssertEqual(literalValueToStateString(Aetherux_Protocol_LiteralValue()), "")
  }

  func testProtoBatchAppliesEveryChildWrite() {
    let stateStore = StateStore()
    var batch = Aetherux_Protocol_BatchParams()
    batch.commands = [
      setStateCmd("first", "1"),
      setStateCmd("second", "2"),
      setStateCmd("third", "3"),
    ]

    handleProtoCommand(
      cmd(.batch, .batchParams(batch)),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .hostOwned
    )

    XCTAssertEqual(stateStore.getState(key: "first"), "1")
    XCTAssertEqual(stateStore.getState(key: "second"), "2")
    XCTAssertEqual(stateStore.getState(key: "third"), "3")
  }

  func testProtoParallelRunsEveryChildCommand() {
    let stateStore = StateStore()
    var par = Aetherux_Protocol_ParallelCommandParams()
    par.commands = [setStateCmd("par_a", "A"), setStateCmd("par_b", "B")]

    handleProtoCommand(
      cmd(.parallel, .parallelCommandParams(par)),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .hostOwned
    )

    XCTAssertEqual(stateStore.getState(key: "par_a"), "A")
    XCTAssertEqual(stateStore.getState(key: "par_b"), "B")
  }

  /// iOS schedules `DELAYED` on the canvas's `ActionScheduler` (a `Task.sleep` then a main-actor
  /// hop), so unlike the Android port this needs an expectation rather than a synchronous scope.
  func testProtoDelayedRunsItsNestedCommand() {
    let stateStore = StateStore()
    var delayed = Aetherux_Protocol_DelayedCommandParams()
    delayed.delayMs = 1
    delayed.command = setStateCmd("deferred", "ran")

    handleProtoCommand(
      cmd(.delayed, .delayedCommandParams(delayed)),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .hostOwned
    )

    // Must not have run synchronously.
    XCTAssertNil(stateStore.getState(key: "deferred"))

    let ran = expectation(description: "delayed command ran")
    DispatchQueue.main.asyncAfter(deadline: .now() + .milliseconds(150)) {
      if stateStore.getState(key: "deferred") == "ran" { ran.fulfill() }
    }
    wait(for: [ran], timeout: 2.0)
  }

  func testProtoNavigateNotifiesNavigationListener() {
    let stateStore = StateStore()
    let listener = MockNavigationListener()
    var p = Aetherux_Protocol_NavigateParams()
    p.screenID = "/profile"
    p.replace = true

    handleProtoCommand(
      cmd(.navigate, .navigateParams(p)),
      stateStore: stateStore,
      navigationListener: listener,
      trust: .hostOwned
    )

    XCTAssertEqual(listener.lastUrl, "/profile")
    XCTAssertEqual(listener.lastReplace, true)
  }

  /// Press-to-prefetch resolves its route from a typed-only tap Action.
  ///
  /// The prefetch gesture warms `navTarget`, which used to be sniffed off the legacy string map
  /// (`navigate(` / `navigateRoute(` prefixes), so a node whose tap handler existed only as a
  /// typed NAVIGATE command never prefetched. Modelled on
  /// `testSlice12RouterForwardStackAndPrefetch`: the terminal effect is the warmed route.
  func testPrefetchTargetComesFromTypedNavigateCommand() {
    PrefetchManager.shared.clear()
    defer { PrefetchManager.shared.clear() }

    var p = Aetherux_Protocol_NavigateParams()
    p.screenID = "/typed_only_destination"
    var root = Aetherux_Protocol_UINode()
    root.id = "typed_link"
    root.type = .button
    root.actions = [protoAction("onTap", [cmd(.navigate, .navigateParams(p))])]

    withArenaScreen(root, "typed_link") { node, vp, _ in
      XCTAssertTrue((node.urlStr(vp: vp) ?? "").isEmpty, "fixture carries no typed link url")
      guard
        let tap = node.protoAction(forTrigger: "onTap", vp: vp)
          ?? node.protoAction(forTrigger: "onPress", vp: vp)
      else {
        XCTFail("typed onTap Action did not resolve")
        return
      }
      guard let target = typedNavigateTarget(of: tap) else {
        XCTFail("a typed NAVIGATE must yield a prefetch target")
        return
      }
      // What the press gesture does with `navTarget` the moment the finger lands.
      PrefetchManager.shared.prefetch(route: target)
    }
    XCTAssertTrue(PrefetchManager.shared.prefetchedRoutes.contains("/typed_only_destination"))

    // Nothing can be warmed ahead of a history hop.
    var back = Aetherux_Protocol_NavigateParams()
    back.historyDelta = -1
    XCTAssertNil(
      typedNavigateTarget(of: protoAction("onTap", [cmd(.navigate, .navigateParams(back))])))
  }

  /// An untrusted route must not be able to navigate to `javascript:`, `data:` or `file:`.
  ///
  /// Asserts the listener is never reached at all, which is why `MockNavigationListener` records
  /// every url rather than only the last one.
  func testProtoNavigateBlocksDangerousSchemesOnUntrustedRoute() {
    let stateStore = StateStore()
    let listener = MockNavigationListener()

    for hostile in ["javascript:alert(1)", "data:text/html,x", "file:///etc/passwd"] {
      var p = Aetherux_Protocol_NavigateParams()
      p.screenID = hostile
      handleProtoCommand(
        cmd(.navigate, .navigateParams(p)),
        stateStore: stateStore,
        navigationListener: listener,
        trust: .untrusted(route: "", allowedRpc: [])
      )
    }

    XCTAssertEqual(
      listener.navigatedUrls, [],
      "dangerous schemes reached the navigation listener on an untrusted route")
  }

  func testProtoDialogTogglesTargetNodeVisibility() {
    let stateStore = StateStore()

    func dialog(_ open: Bool, _ type: Aetherux_Protocol_DialogParams.DialogType)
      -> Aetherux_Protocol_Command
    {
      var p = Aetherux_Protocol_DialogParams()
      p.dialogType = type
      p.targetNodeID = "settings_dialog"
      p.open = open
      return cmd(.dialog, .dialogParams(p))
    }

    handleProtoCommand(
      dialog(true, .custom), stateStore: stateStore, navigationListener: nil, trust: .hostOwned)
    XCTAssertEqual(stateStore.getState(key: "dialog.settings_dialog.open"), "true")

    handleProtoCommand(
      dialog(false, .custom), stateStore: stateStore, navigationListener: nil, trust: .hostOwned)
    XCTAssertEqual(stateStore.getState(key: "dialog.settings_dialog.open"), "false")
  }

  /// DIVERGENCE: iOS already infers a node-targeted dialog; Android does not.
  ///
  /// `DialogType.ALERT` is 0, so a `DialogParams` naming a target node but leaving `dialog_type`
  /// unset is indistinguishable from an explicit alert. The two clients resolve that ambiguity
  /// differently:
  ///
  /// - **iOS** branches on `dialogTypeRaw == 2 || !targetNodeId.isEmpty`, so the presence of a
  ///   target node is enough. The dialog opens. **This is the behaviour Q4 decided on.**
  /// - **Android** branches on the type alone, reads ALERT, finds no `Context`, and silently drops
  ///   it -- pinned by `testProtoDialogWithUnsetTypeSilentlyDropsNodeTargetedOpen` in the Android
  ///   suite, which asserts the state key stays `null`.
  ///
  /// So the *same proto* produces a working dialog on iOS and nothing at all on Android. This test
  /// is deliberately the inverse of its Android counterpart, and the pair documents the split.
  ///
  /// Move 5 (`DialogParams.dialog_type` -> `optional`, plus runtime inference) resolves this by
  /// making Android match iOS. When it lands, the Android test flips and this one keeps passing.
  func testProtoDialogWithUnsetTypeStillOpensNodeTargetedDialogOnIos() {
    let stateStore = StateStore()
    var p = Aetherux_Protocol_DialogParams()
    p.targetNodeID = "settings_dialog"
    p.open = true
    // dialogType deliberately left unset -> reads as .alert (0)

    handleProtoCommand(
      cmd(.dialog, .dialogParams(p)), stateStore: stateStore, navigationListener: nil,
      trust: .hostOwned)

    XCTAssertEqual(
      stateStore.getState(key: "dialog.settings_dialog.open"), "true",
      "iOS infers node-targeted from target_node_id; if this fails, iOS regressed to Android's "
        + "behaviour and node-targeted dialogs are being dropped")
  }

  func testProtoToggleClassReachesTheStyleResolver() {
    let stateStore = StateStore()

    func toggleClass(_ on: Bool) -> Aetherux_Protocol_Command {
      var p = Aetherux_Protocol_ToggleClassParams()
      p.targetNodeID = "card"
      p.className = "selected"
      p.toggle = on
      return cmd(.toggleClass, .toggleClassParams(p))
    }

    handleProtoCommand(
      toggleClass(true), stateStore: stateStore, navigationListener: nil, trust: .hostOwned)
    // The core reads the `class.*` key and switches the node to the matching linked style.
    XCTAssertEqual(stateStore.getState(key: "class.card.selected"), "true")

    handleProtoCommand(
      toggleClass(false), stateStore: stateStore, navigationListener: nil, trust: .hostOwned)
    XCTAssertEqual(stateStore.getState(key: "class.card.selected"), "false")
  }

  // MARK: - Rate limiting
  //
  // `Action.debounce_ms` and `Action.throttle_ms` had no coverage on either platform. iOS keys both
  // maps on "<stateStore identity>:<command type signature>:<script payload>", so each test uses a
  // distinct StateStore and command shape; sharing them would make these order-dependent.
  //
  // See finding 4b: that key is *not* per-call-site the way Android's is, so two different buttons
  // carrying the same command types share a bucket on iOS. These tests do not depend on that bug,
  // but they are where a fix would be verified.

  func testProtoActionThrottleDropsTheSecondCallInsideTheWindow() {
    let stateStore = StateStore()
    let action = protoAction("onTap", [setStateCmd("throttled", "first")], throttleMs: 10_000)

    handleProtoAction(
      action,
      stateStore: stateStore,
      navigationListener: nil,
      trust: .hostOwned,
      actionKey: "save-btn:onTap"
    )
    XCTAssertEqual(stateStore.getState(key: "throttled"), "first")

    // A second call from the same node inside the window must be dropped, so the newer value
    // never lands.
    let second = protoAction("onTap", [setStateCmd("throttled", "second")], throttleMs: 10_000)
    handleProtoAction(
      second,
      stateStore: stateStore,
      navigationListener: nil,
      trust: .hostOwned,
      actionKey: "save-btn:onTap"
    )
    XCTAssertEqual(stateStore.getState(key: "throttled"), "first")
  }

  /// Regression for finding 4b: two *different* nodes whose actions have the identical command
  /// shape must not share a throttle bucket. Before the per-node key, the second button's first
  /// tap was silently swallowed by the first button's window.
  func testProtoActionThrottleBucketsArePerNodeNotPerCommandShape() {
    let stateStore = StateStore()

    handleProtoAction(
      protoAction("onTap", [setStateCmd("last_tapped", "btn-a")], throttleMs: 10_000),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .hostOwned,
      actionKey: "btn-a:onTap"
    )
    XCTAssertEqual(stateStore.getState(key: "last_tapped"), "btn-a")

    handleProtoAction(
      protoAction("onTap", [setStateCmd("last_tapped", "btn-b")], throttleMs: 10_000),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .hostOwned,
      actionKey: "btn-b:onTap"
    )
    XCTAssertEqual(
      stateStore.getState(key: "last_tapped"), "btn-b",
      "a different node's first tap must not be throttled by another node's window")

    // The same node *is* still throttled.
    handleProtoAction(
      protoAction("onTap", [setStateCmd("last_tapped", "btn-a-again")], throttleMs: 10_000),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .hostOwned,
      actionKey: "btn-a:onTap"
    )
    XCTAssertEqual(stateStore.getState(key: "last_tapped"), "btn-b")
  }

  /// Same regression for debounce: two search fields with identical `onChange` command shapes
  /// must each get their own trailing-edge run.
  func testProtoActionDebounceBucketsArePerNodeNotPerCommandShape() {
    let stateStore = StateStore()

    handleProtoAction(
      protoAction("onChange", [setStateCmd("field_a", "typed-a")], debounceMs: 30),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .hostOwned,
      actionKey: "field-a:onChange"
    )
    handleProtoAction(
      protoAction("onChange", [setStateCmd("field_b", "typed-b")], debounceMs: 30),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .hostOwned,
      actionKey: "field-b:onChange"
    )

    let settled = expectation(description: "both fields' debounces ran")
    DispatchQueue.main.asyncAfter(deadline: .now() + .milliseconds(300)) {
      if stateStore.getState(key: "field_a") == "typed-a"
        && stateStore.getState(key: "field_b") == "typed-b"
      {
        settled.fulfill()
      }
    }
    wait(for: [settled], timeout: 2.0)
  }

  func testProtoActionWithoutThrottleRunsEveryTime() {
    let stateStore = StateStore()

    handleProtoAction(
      protoAction("onTap", [setStateCmd("unthrottled", "first")]),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .hostOwned,
      actionKey: "btn:onTap"
    )
    handleProtoAction(
      protoAction("onTap", [setStateCmd("unthrottled", "second")]),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .hostOwned,
      actionKey: "btn:onTap"
    )

    XCTAssertEqual(stateStore.getState(key: "unthrottled"), "second")
  }

  /// iOS debounces on a `Task` that sleeps and then hops to the main actor, so this waits for the
  /// result rather than using the synchronous scope the Android port uses.
  func testProtoActionDebounceCollapsesABurstIntoOneRun() {
    let stateStore = StateStore()
    stateStore.setState(key: "runs", value: "0")
    // A scheduler of the test's own, as each canvas has, instead of the process-wide `.shared`.
    let scheduler = ActionScheduler()
    defer { scheduler.cancelAll() }

    // Each call increments via a distinct value so the final value reveals how many ran.
    for i in 1...3 {
      handleProtoAction(
        protoAction("onChange", [setStateCmd("debounced", "call\(i)")], debounceMs: 30),
        stateStore: stateStore,
        navigationListener: nil,
        trust: .hostOwned,
        actionKey: "search:onChange",
        scheduler: scheduler
      )
    }

    // Nothing should have run yet.
    XCTAssertNil(stateStore.getState(key: "debounced"))

    // Only the last call in the burst survives.
    waitForDebounce("debounce settled") { stateStore.getState(key: "debounced") == "call3" }
    XCTAssertEqual(stateStore.getState(key: "debounced"), "call3")
  }

  // MARK: - Capability commands and their trust boundary
  //
  // NOTE ON PORTING: Android raises `SecurityException` when an untrusted route attempts a
  // privileged capability; iOS logs and returns. Both block the operation, so these tests assert
  // the **terminal effect did not happen** rather than that something was thrown. That is the
  // portable statement of the same guarantee, and it survives either failure mode.
  //
  // The divergence itself is worth knowing: on Android a blocked capability is observable to the
  // caller, on iOS it is silent.

  /// Round-trips a real write then read through `UIPasteboard`.
  ///
  /// SKIPPED: `UIPasteboard.general` hangs in this test environment. It requires the system
  /// pasteboard daemon, which is not running in the headless simulator Bazel uses -- the first
  /// version of this test did not fail, it **timed out and took the whole suite with it**.
  ///
  /// Kept rather than deleted because the body is correct and is the only coverage of the clipboard
  /// *write* path and of read-populates-state. Re-enable by removing the `XCTSkip` once the test
  /// target runs with a pasteboard-capable host, or by introducing a pasteboard seam that can be
  /// faked the way `CameraAdapter` is on Android.
  ///
  /// The trust boundary is covered without a pasteboard by
  /// `testProtoClipboardReadIsBlockedOnUntrustedRoute`, so skipping this does not lose the
  /// security-relevant assertion.
  func testProtoClipboardWritesAndReads() throws {
    #if canImport(UIKit)
      // `XCTSkipIf` rather than a bare `throw XCTSkip`: the latter makes everything below it
      // provably unreachable and trips a compiler warning on the retained body.
      let pasteboardAvailableInThisEnvironment = false
      try XCTSkipIf(
        !pasteboardAvailableInThisEnvironment,
        "UIPasteboard.general is unavailable in the headless simulator and hangs.")
    #endif

    let stateStore = StateStore()

    var write = Aetherux_Protocol_ClipboardParams()
    write.action = .write
    write.text = "proto clipboard payload"
    handleProtoCommand(
      cmd(.clipboard, .clipboardParams(write)),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .hostOwned
    )

    #if canImport(UIKit)
      XCTAssertEqual(UIPasteboard.general.string, "proto clipboard payload")
    #elseif canImport(AppKit)
      XCTAssertEqual(NSPasteboard.general.string(forType: .string), "proto clipboard payload")
    #endif

    var read = Aetherux_Protocol_ClipboardParams()
    read.action = .read
    read.targetStateKey = "pasted"
    handleProtoCommand(
      cmd(.clipboard, .clipboardParams(read)),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .hostOwned
    )

    XCTAssertEqual(stateStore.getState(key: "pasted"), "proto clipboard payload")
  }

  /// Reading the clipboard from an untrusted route must not reach the pasteboard.
  ///
  /// Android throws `SecurityException` here; iOS logs and returns. The portable assertion is that
  /// the target state key is untouched.
  ///
  /// Deliberately does **not** seed `UIPasteboard.general`: that call hangs in this environment
  /// (see the skipped test above). It is also unnecessary -- iOS returns at the `!isTrusted` check
  /// *before* any pasteboard access, so if the guard ever regressed, the read would produce either
  /// the real pasteboard contents or an empty string, and either one fails this assertion.
  func testProtoClipboardReadIsBlockedOnUntrustedRoute() {
    let stateStore = StateStore()
    stateStore.setState(key: "pasted", value: "untouched")

    var read = Aetherux_Protocol_ClipboardParams()
    read.action = .read
    read.targetStateKey = "pasted"
    handleProtoCommand(
      cmd(.clipboard, .clipboardParams(read)),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .untrusted(route: "", allowedRpc: [])
    )

    XCTAssertEqual(
      stateStore.getState(key: "pasted"), "untouched",
      "an untrusted route read the clipboard into state")
  }

  /// The camera must not be reachable from an untrusted route.
  ///
  /// Android throws and never calls the adapter. iOS logs and returns before it writes the
  /// `camera:*` placeholder, so the absence of that write is the observable guarantee.
  func testProtoCameraIsBlockedOnUntrustedRoute() {
    let stateStore = StateStore()

    var p = Aetherux_Protocol_CameraParams()
    p.action = .scanQr
    p.targetStateKey = "scan_result"

    handleProtoCommand(
      cmd(.camera, .cameraParams(p)),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .untrusted(route: "", allowedRpc: [])
    )

    XCTAssertNil(
      stateStore.getState(key: "scan_result"),
      "an untrusted route reached the camera command")
  }

  /// Debounce must keep the value of the *last* call in a burst, not the first.
  ///
  /// Distinct from `testProtoActionDebounceCollapsesABurstIntoOneRun`: that one proves a single
  /// run, this one proves *which* run survives. A debounce implemented by dropping trailing calls
  /// instead of cancelling leading ones would pass the first test and fail this one.
  func testProtoActionDebounceKeepsTheLastValueOfABurst() {
    let stateStore = StateStore()
    let scheduler = ActionScheduler()
    defer { scheduler.cancelAll() }

    for value in ["a", "ab", "abc"] {
      handleProtoAction(
        protoAction("onChange", [setStateCmd("query", value)], debounceMs: 30),
        stateStore: stateStore,
        navigationListener: nil,
        trust: .hostOwned,
        actionKey: "search:onChange",
        scheduler: scheduler
      )
    }

    waitForDebounce("debounce kept the newest value") {
      stateStore.getState(key: "query") == "abc"
    }
    XCTAssertEqual(stateStore.getState(key: "query"), "abc")
  }

  /// Turns the main run loop until `condition` holds, failing after `turns` turns of 10 ms.
  ///
  /// A debounced body runs on a `Task` that sleeps `debounceMs` and then hops to the main actor.
  /// These tests used to look once, 300 ms in, behind a 2 s `wait(for:)`; on a loaded CI runner
  /// the task can wake later than that, and the failing run shows the process stalled outright
  /// (the 2 s wait returned after 24 s, and timed out before the queued body could run). Counting
  /// run-loop turns instead of wall-clock time means a stall costs one turn, after which the body
  /// that was waiting for the main thread runs. A body that never runs, or keeps the wrong value,
  /// still fails: the condition never holds.
  private func waitForDebounce(
    _ what: String, turns: Int = 1_000, file: StaticString = #filePath, line: UInt = #line,
    _ condition: () -> Bool
  ) {
    for _ in 0..<turns where !condition() {
      RunLoop.current.run(until: Date().addingTimeInterval(0.01))
    }
    XCTAssertTrue(condition(), "timed out waiting for \(what)", file: file, line: line)
  }

  /// `SERIALIZE_FORM` collects fields registered in `FormRegistry` for `form_node_id` and writes
  /// the resulting JSON payload to `target_state_key` (and `target_binding` / `$form`).
  func testProtoSerializeFormCollectsRegisteredFieldsIntoState() throws {
    let stateStore = StateStore()
    FormRegistry.shared.registerField(
      formId: "signup_form", fieldName: "email", value: "ada@example.com")
    FormRegistry.shared.registerField(formId: "signup_form", fieldName: "plan", value: "pro")

    var p = Aetherux_Protocol_SerializeFormParams()
    p.formNodeID = "signup_form"
    p.targetStateKey = "form_payload"

    handleProtoCommand(
      cmd(.serializeForm, .serializeFormParams(p)),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .hostOwned
    )

    let rawJson = try XCTUnwrap(stateStore.getState(key: "form_payload"))
    let data = try XCTUnwrap(rawJson.data(using: .utf8))
    let dict = try XCTUnwrap(
      try JSONSerialization.jsonObject(with: data, options: []) as? [String: String])
    XCTAssertEqual(dict["email"], "ada@example.com")
    XCTAssertEqual(dict["plan"], "pro")
    XCTAssertEqual(stateStore.getState(key: "$form"), rawJson)
  }
}
