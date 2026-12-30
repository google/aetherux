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

import CoreHaptics
import Foundation
import aether_client_core_shared
import os

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

private final class HapticEngineController: @unchecked Sendable {
  static let shared = HapticEngineController()
  private let lock = NSLock()
  private var engine: CHHapticEngine?

  func playContinuous(durationSec: Double, intensity: Float) -> Bool {
    guard CHHapticEngine.capabilitiesForHardware().supportsHaptics else { return false }
    lock.lock()
    defer { lock.unlock() }
    do {
      if engine == nil {
        let newEngine = try CHHapticEngine()
        newEngine.resetHandler = { [weak self] in
          try? self?.engine?.start()
        }
        newEngine.isAutoShutdownEnabled = true
        engine = newEngine
      }
      guard let activeEngine = engine else { return false }
      try activeEngine.start()
      let intensityParam = CHHapticEventParameter(
        parameterID: .hapticIntensity, value: intensity)
      let sharpnessParam = CHHapticEventParameter(parameterID: .hapticSharpness, value: 0.5)
      let event = CHHapticEvent(
        eventType: .hapticContinuous,
        parameters: [intensityParam, sharpnessParam],
        relativeTime: 0,
        duration: durationSec
      )
      let pattern = try CHHapticPattern(events: [event], parameters: [])
      let player = try activeEngine.makePlayer(with: pattern)
      try player.start(atTime: CHHapticTimeImmediate)
      return true
    } catch {
      engine = nil
      return false
    }
  }
}

private func triggerContinuousHaptic(durationMs: Int, intensity: Double) {
  let clampedIntensity = Float(max(0.0, min(1.0, intensity)))
  let durationSec = Double(durationMs) / 1000.0
  if durationMs > 0
    && HapticEngineController.shared.playContinuous(
      durationSec: durationSec, intensity: clampedIntensity)
  {
    return
  }
  onMainActor {
    #if canImport(UIKit)
      let generator = UIImpactFeedbackGenerator(style: .medium)
      generator.prepare()
      generator.impactOccurred(intensity: CGFloat(clampedIntensity))
    #elseif canImport(AppKit)
      NSHapticFeedbackManager.defaultPerformer.perform(.generic, performanceTime: .default)
    #endif
  }
}

/// The system pasteboard as the CLIPBOARD command (and the `clipboard` plugin) reads and writes
/// it.
protocol Pasteboard: AnyObject {
  var string: String? { get set }
}

#if canImport(UIKit)
  extension UIPasteboard: Pasteboard {}
#elseif canImport(AppKit)
  private final class AppKitPasteboardAdapter: Pasteboard, @unchecked Sendable {
    static let shared = AppKitPasteboardAdapter()
    var string: String? {
      get { NSPasteboard.general.string(forType: .string) }
      set {
        NSPasteboard.general.clearContents()
        if let value = newValue {
          NSPasteboard.general.setString(value, forType: .string)
        }
      }
    }
  }
#endif

/// Test seam: an in-memory pasteboard for suites that run where `UIPasteboard.general` is
/// unavailable (the headless simulator has no pasteboard daemon, and touching it hangs). Production
/// never sets it.
nonisolated(unsafe) var pasteboardOverrideForTesting: Pasteboard?

/// The pasteboard CLIPBOARD commands use: `UIPasteboard.general` unless a test installed one.
func commandPasteboard() -> Pasteboard {
  #if canImport(UIKit)
    return pasteboardOverrideForTesting ?? UIPasteboard.general
  #elseif canImport(AppKit)
    return pasteboardOverrideForTesting ?? AppKitPasteboardAdapter.shared
  #endif
}

/// The `sys.haptic.last_type` spelling of a `HapticPattern` raw value (STATE_SEMANTICS.md §24).
func hapticTypeName(_ patternRaw: Int) -> String {
  switch patternRaw {
  case 0: return "selection"
  case 1: return "light"
  case 2: return "medium"
  case 3: return "heavy"
  case 4: return "success"
  case 5: return "warning"
  case 6: return "error"
  default: return "custom"
  }
}

/// Guards `reportedDualEncodings`.
private let dualEncodingLock = NSLock()
/// Action signatures already reported, so a handler on a hot path (or repeated across every row of
/// a list) warns once rather than once per render.
private nonisolated(unsafe) var reportedDualEncodings = Set<String>()

/// Test hook invoked with the action signature whenever a dual-encoded action is first seen.
///
/// `print` output is not practically assertable, and a warning nothing verifies is a warning that
/// quietly stops firing.
public nonisolated(unsafe) var dualEncodingListener: ((String) -> Void)?

/// Clears the dedupe set. Tests only -- the set is process-global and would leak between cases.
public func resetDualEncodingReports() {
  dualEncodingLock.lock()
  reportedDualEncodings.removeAll()
  dualEncodingLock.unlock()
}

/// Reports an `Action` carrying *both* a typed command list and a `script_payload`.
///
/// These are two complete encodings of the same handler. The compiler lowers a handler to typed
/// commands all-or-nothing and should only fall back to a script when some statement cannot be
/// lowered, so both being present means a redundant fallback was emitted -- and the two are then
/// free to drift apart with nothing comparing them.
///
/// Every renderer resolves this in favour of commands: a bounded, typed vocabulary rather than
/// arbitrary JavaScript. The warning exists because the defect is upstream in the compiler and
/// completely invisible from here.
public func reportDualEncoding(_ signature: String) {
  dualEncodingLock.lock()
  let isNew = reportedDualEncodings.insert(signature).inserted
  dualEncodingLock.unlock()
  guard isNew else { return }
  RuntimeEnv.shared.logger.warning(
    "[Aether Compiler] Action \(signature, privacy: .private) carries both typed commands and a script_payload. These are redundant encodings of one handler and may disagree. Running the typed commands and ignoring the script."
  )
  dualEncodingListener?(signature)
}

/// Reports `action` if it carries both encodings, and returns whether it did.
@discardableResult
public func reportIfDualEncoded(_ action: ClientAction) -> Bool {
  guard !action.commands.isEmpty || action.hasCommandsRef,
    !action.scriptPayload.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
  else { return false }
  let cmdSig =
    action.commands.map { "\($0.type.rawValue)" }.joined(separator: ",")
    + (action.hasCommandsRef ? ",ref" : "")
  reportDualEncoding("\(action.trigger):[\(cmdSig)]")
  return true
}

// Guarded by `aotEngineLock` in `getOrCreateAotEngine(for:layoutCache:)`.
private nonisolated(unsafe) let aotEngineMap = NSMapTable<StateStore, AotEngine>
  .weakToStrongObjects()
private let aotEngineLock = NSLock()

/// The one `AotEngine` for `stateStore`, shared by the canvas, the ROUTER bootstrap, typed
/// command evaluation and the Boa script fallback. Android holds a single engine per canvas
/// (`AetherHost.kt`); this cache is the iOS equivalent.
///
/// Which router is the source of truth for what:
/// - `engine.getRouter()` (the Rust `Router` owned by this engine) owns ROUTER-component
///   navigation: `registerRoutesAndBootstrap` registers the routes on it; script `navigate()`,
///   the typed NAVIGATE command (for screens the host fetches - an in-page ROUTE only moves
///   `sys.active_route`, see `isKnownInPageRoute`), the native swipe-back pop, `router.reload`
///   and `system.refresh` queue commands on it, and `AetherHost.drainRouterCommands()`
///   applies those to the SwiftUI `NavigationStack`.
///   Before this cache every call site built its own engine, so routes were registered on one
///   router, scripts navigated on another and the canvas drained a third that was always empty.
/// - The Swift `Router` (above) owns the host-driven history that the typed NAVIGATE
///   command (`handleProtoCommand` case 2, `history_delta`) and `NavigationListener.onNavigate`
///   exercise: `Router.shared`, or the router the canvas was given (`RouterRegistry`). It is
///   untouched by this pass.
///
/// `layoutCache` only takes effect for the caller that creates the engine (first wins): the
/// UniFFI surface of `AotEngine` has no `setLayoutCache` (the Rust method of that name is on
/// `AetherHostState`), so a later caller passing a different cache keeps the first one. The cache
/// is only consulted by Boa script execution and `loadJsPackageFromCache`, and every canvas call
/// site passes the same `layoutCache` the ROUTER bootstrap sees through the environment, so in
/// practice only callers that pass `nil` (typed command evaluation, tests) can lose.
public func getOrCreateAotEngine(
  for stateStore: StateStore, layoutCache: LayoutCache? = nil
) -> AotEngine {
  ensureFoundationLocaleFormatter(in: stateStore)
  aotEngineLock.lock()
  defer { aotEngineLock.unlock() }
  if let cached = aotEngineMap.object(forKey: stateStore) {
    return cached
  }
  let engine = AotEngine(stateStore: stateStore, layoutCache: layoutCache)
  aotEngineMap.setObject(engine, forKey: stateStore)
  return engine
}

/// Drops any cached `AotEngine` for `stateStore` (e.g. when a native `.pb` MCP App guest unmounts).
public func removeAotEngine(for stateStore: StateStore) {
  aotEngineLock.lock()
  defer { aotEngineLock.unlock() }
  aotEngineMap.removeObject(forKey: stateStore)
}

/// Wakes every canvas draining a shared engine, the iOS counterpart of Android's
/// `onStateChanged?.invoke()` after a script run or `system.refresh` (AetherHost.kt,
/// 5350). A router command queued by a script `navigate()` or by `refreshViewport()` moves no
/// state, so without this nothing would poll the queue until some unrelated state change.
func wakeCanvasDrain() {
  DispatchQueue.main.async {
    NotificationCenter.default.post(name: RuntimeEnv.stateStorePatchTrigger, object: nil)
  }
}

/// Runs an `Action.script_payload` that carries no typed `commands`.
///
/// The payload is JavaScript for the Boa sandbox, run on the shared engine for `stateStore` under
/// the caller's `trust` and `namespace`. Plugin calls the script queues are dispatched through
/// `dispatchNativePluginCall` under the same trust.
///
/// `rowScope` is the dispatching action's `Action.row_scope`, with `$event` merged in: its
/// variables (a list row's item and index) are in scope for the script.
///
/// The legacy JSON action form -- a `[`- or `{`-prefixed command list that the deleted string
/// interpreter used to walk -- is no longer supported on iOS. Such a payload is dropped with one
/// error log and never reaches the engine. Every typed command arrives as `Action.commands` and is
/// handled by `handleProtoAction` / `handleProtoCommand`; the few compiler outputs that still lower
/// to JSON (list / object mutation) are intentionally unsupported until they get a typed
/// `Command`.
///
/// `actionKey` is `"<nodeId>:<trigger>"`, the same key the proto path uses for debounce /
/// throttle bookkeeping; here it only identifies the handler in the log. Debounce and throttle
/// live on the `Action` proto and are applied by `handleProtoAction` before this runs.
func runScriptPayload(
  _ payload: String,
  actionKey: String,
  stateStore: StateStore,
  navigationListener: NavigationListener? = nil,
  layoutCache: LayoutCache? = nil,
  namespace: String = "default",
  trust: RouteTrust,
  scheduler: ActionScheduler? = nil,
  rowScope: Data = Data(),
  onComplete: (@MainActor @Sendable () -> Void)? = nil
) {
  let trimmed = payload.trimmingCharacters(in: .whitespacesAndNewlines)
  guard !trimmed.isEmpty else {
    if let onComplete { Task { @MainActor in onComplete() } }
    return
  }
  if trimmed.hasPrefix("[") || trimmed.hasPrefix("{") {
    RuntimeEnv.shared.logger.error(
      "[Aether Action] Legacy JSON action form is no longer supported on iOS; dropping handler \(actionKey, privacy: .public): \(payload, privacy: .private)"
    )
    if let onComplete { Task { @MainActor in onComplete() } }
    return
  }
  let scheduler = scheduler ?? .shared
  // Offloaded to the background thread pool, as the old script fallback was.
  Task(priority: .userInitiated) {
    // The shared engine, so a script's `navigate()` lands on the router the canvas drains (and
    // the one the ROUTER bootstrap registered its routes on) instead of a throwaway.
    let engine = getOrCreateAotEngine(for: stateStore, layoutCache: layoutCache)
    RuntimeEnv.shared.logger.debug(
      "[Aether Interaction] Executing script action: \(payload, privacy: .private)")
    let resData = engine.evaluateScriptSandboxedInRowScope(
      script: payload,
      namespaceId: namespace,
      isTrusted: trust.isTrusted,
      allowedRpc: trust.allowedRpc,
      rowScope: rowScope)
    // Android wakes its drain right after the script returns (AetherHost.kt).
    wakeCanvasDrain()
    McpAppGuestRegistry.shared.notifyOutbox(for: stateStore)

    do {
      let response = try ClientScriptExecutionResponse(serializedBytes: resData)
      // Plugin calls arrive as typed protobuf messages.
      for call in response.pluginCalls {
        dispatchNativePluginCall(
          call: call,
          engine: engine,
          trust: trust,
          stateStore: stateStore,
          navigationListener: navigationListener,
          layoutCache: layoutCache,
          namespace: namespace,
          scheduler: scheduler
        )
      }
    } catch {
      RuntimeEnv.shared.logger.error(
        "[Aether Action] Failed to execute action: \(String(describing: error), privacy: .public)")
    }
    await MainActor.run {
      StateChangeDrain.drainAfterUserInteraction(on: stateStore)
      onComplete?()
    }
  }
}

/// `runScriptPayload` on the calling thread: evaluates `payload` and dispatches the plugin calls
/// it queued before returning, instead of offloading it to a task. Lifecycle scopes
/// (STATE_SEMANTICS.md §11.1) run their scripts this way, inside the transaction that mounted them;
/// the caller polls the state the script wrote.
func runScriptPayloadInline(
  _ payload: String,
  actionKey: String,
  stateStore: StateStore,
  navigationListener: NavigationListener? = nil,
  layoutCache: LayoutCache? = nil,
  namespace: String = "default",
  trust: RouteTrust,
  scheduler: ActionScheduler? = nil,
  rowScope: Data = Data()
) {
  let trimmed = payload.trimmingCharacters(in: .whitespacesAndNewlines)
  guard !trimmed.isEmpty else { return }
  if trimmed.hasPrefix("[") || trimmed.hasPrefix("{") {
    RuntimeEnv.shared.logger.error(
      "[Aether Action] Legacy JSON action form is no longer supported on iOS; dropping handler \(actionKey, privacy: .public)"
    )
    return
  }
  let scheduler = scheduler ?? .shared
  let engine = getOrCreateAotEngine(for: stateStore, layoutCache: layoutCache)
  let resData = engine.evaluateScriptSandboxedInRowScope(
    script: payload,
    namespaceId: namespace,
    isTrusted: trust.isTrusted,
    allowedRpc: trust.allowedRpc,
    rowScope: rowScope)
  // A router command the script queued (`navigate()`) moves no state: wake the canvas so it is
  // drained.
  wakeCanvasDrain()
  McpAppGuestRegistry.shared.notifyOutbox(for: stateStore)
  do {
    let response = try ClientScriptExecutionResponse(serializedBytes: resData)
    for call in response.pluginCalls {
      dispatchNativePluginCall(
        call: call,
        engine: engine,
        trust: trust,
        stateStore: stateStore,
        navigationListener: navigationListener,
        layoutCache: layoutCache,
        namespace: namespace,
        scheduler: scheduler
      )
    }
  } catch {
    RuntimeEnv.shared.logger.error(
      "[Aether Action] Failed to execute action: \(String(describing: error), privacy: .public)")
  }
}

/// The route a typed tap `Action` will navigate to, for warming it before the tap lands.
///
/// Reads `screen_id` off the Action's first NAVIGATE command. Nil when the Action has no static
/// destination: no NAVIGATE at all, a `screen_id_expr` still to be evaluated, or a history-delta
/// (back/forward) hop -- none of which can be prefetched ahead of time. The typed counterpart of
/// the legacy `navigate(` prefix sniff over `node.actions`.
internal func typedNavigateTarget(of action: ClientAction) -> String? {
  for cmd in action.commands where cmd.type == .navigate {
    guard case .navigateParams(let params)? = cmd.payload else { continue }
    if params.historyDelta == 0, !params.hasScreenIDExpr, !params.screenID.isEmpty {
      return params.screenID
    }
    return nil
  }
  return nil
}

/// Directly executes a typed `ClientAction` without intermediate JSON serialization.
///
/// `actionKey` scopes debounce/throttle bookkeeping. Callers should pass `"<nodeId>:<trigger>"`
/// (as the Android proto path does) so two nodes that happen to carry the same command shape
/// never collapse into one bucket.
public func handleProtoAction(
  _ action: ClientAction,
  stateStore: StateStore,
  navigationListener: NavigationListener?,
  layoutCache: LayoutCache? = nil,
  namespace: String = "global",
  trust: RouteTrust,
  actionKey: String? = nil,
  scheduler: ActionScheduler? = nil,
  userInitiated: Bool = true,
  event: InteractionEvent? = nil,
  telemetry: TelemetryEvent? = nil,
  inlineScript: Bool = false,
  formEncType: Int32 = 0,
  onScriptComplete: (@MainActor @Sendable () -> Void)? = nil
) {
  let scheduler = scheduler ?? .shared
  // `$event` (STATE_SEMANTICS.md §10) rides on the row scope, captured now (at gesture time): the
  // engine merges the two `LiteralStruct`s, so every expression the action evaluates sees both.
  let evalScope = event?.merged(into: action.rowScope) ?? action.rowScope
  // A gesture opens the canvas's transient activation window (`UserActivation`); a synthetic
  // dispatch (`userInitiated: false`, e.g. a script's `node.click()`) does not.
  if userInitiated, UserActivation.gestureTriggers.contains(action.trigger) {
    UserActivation.shared.notifyGesture(for: stateStore)
  }
  // Reported before the throttle/debounce early-returns below: carrying both encodings is a
  // property of the compiled action, so a handler throttled out on its very first dispatch would
  // otherwise never surface it. Deduped internally.
  reportIfDualEncoded(action)

  // `Action.once` (STATE_SEMANTICS.md §12): checked before the rate limits, used up only when the
  // action actually runs.
  let onceKey: String? = {
    guard action.once else { return nil }
    if let keyExpr = action.onceKey, !keyExpr.rawBytes.isEmpty {
      let evaluated = getOrCreateAotEngine(for: stateStore)
        .evaluateAst(astBytes: keyExpr.rawBytes, rowScope: evalScope)
      if !evaluated.isEmpty, evaluated != "null" { return "key:\(evaluated)" }
    }
    let instance = actionKey ?? "proto:\(action.trigger):\(action.hashValue)"
    return "node:\(ObjectIdentifier(stateStore)):\(instance)"
  }()
  if let onceKey, OnceRegistry.shared.hasFired(onceKey) {
    if let onScriptComplete { Task { @MainActor in onScriptComplete() } }
    return
  }

  let executeBody: @Sendable () -> Void = {
    if let onceKey, !OnceRegistry.shared.markFired(onceKey) {
      if let onScriptComplete { Task { @MainActor in onScriptComplete() } }
      return
    }
    // `commands_ref` names command-table entries that run after `commands`; the core evaluates it
    // (in the list row's scope, `row_scope`) and looks the keys up, so the data-bound commands
    // arrive typed.
    var all = action.commands
    if let ref = action.commandsRef, !ref.rawBytes.isEmpty {
      all += resolveCommandsRef(ref, rowScope: evalScope, stateStore: stateStore)
    }
    if !all.isEmpty {
      let maxBatch =
        trust.isTrusted
        ? SecurityConstants.maxActionBatchTrusted : SecurityConstants.maxActionBatchUntrusted
      for cmd in all.prefix(maxBatch) {
        handleProtoCommand(
          cmd,
          stateStore: stateStore,
          navigationListener: navigationListener,
          layoutCache: layoutCache,
          namespace: namespace,
          trust: trust,
          depth: 0,
          scheduler: scheduler,
          rowScope: evalScope,
          telemetry: telemetry,
          formEncType: formEncType
        )
      }
      if let onScriptComplete { Task { @MainActor in onScriptComplete() } }
    } else if !action.hasCommandsRef, !action.scriptPayload.isEmpty, inlineScript {
      // Lifecycle scopes: the script runs now, inside the transaction (STATE_SEMANTICS.md §11.1).
      runScriptPayloadInline(
        action.scriptPayload,
        actionKey: actionKey ?? "proto:\(action.trigger)",
        stateStore: stateStore,
        navigationListener: navigationListener,
        layoutCache: layoutCache,
        namespace: namespace,
        trust: trust,
        scheduler: scheduler,
        rowScope: evalScope
      )
      if let onScriptComplete { Task { @MainActor in onScriptComplete() } }
    } else if !action.hasCommandsRef, !action.scriptPayload.isEmpty {
      runScriptPayload(
        action.scriptPayload,
        actionKey: actionKey ?? "proto:\(action.trigger)",
        stateStore: stateStore,
        navigationListener: navigationListener,
        layoutCache: layoutCache,
        namespace: namespace,
        trust: trust,
        scheduler: scheduler,
        rowScope: evalScope,
        onComplete: onScriptComplete
      )
    } else if let onScriptComplete {
      Task { @MainActor in onScriptComplete() }
    }
  }

  if action.throttleMs > 0 || action.debounceMs > 0 {
    // Without a caller-supplied key, fall back to the whole action's identity (not just the
    // command types) so distinct actions do not share timing state by accident.
    let fallbackKey = "proto:\(action.trigger):\(action.hashValue)"
    let bucketKey = "\(ObjectIdentifier(stateStore)):\(actionKey ?? fallbackKey)"

    if action.throttleMs > 0,
      !scheduler.shouldFire(throttleKey: bucketKey, windowMs: Int(action.throttleMs))
    {
      if let onScriptComplete { Task { @MainActor in onScriptComplete() } }
      return
    }

    if action.debounceMs > 0 {
      scheduler.debounce(key: bucketKey, delayMs: Int(action.debounceMs)) { executeBody() }
      return
    }
  }

  executeBody()
}

/// The `Action.once` bookkeeping (STATE_SEMANTICS.md §12): node-instance keys (`node:...`) and
/// session keys from `once_key` (`key:...`), process-wide, oldest first out past `cap`. Mirrors
/// Android's `OnceRegistry`.
public final class OnceRegistry: @unchecked Sendable {
  public static let shared = OnceRegistry()
  private let cap = 10_000
  private let lock = NSLock()
  private var fired: Set<String> = []
  private var order: [String] = []

  public func hasFired(_ key: String) -> Bool {
    lock.lock()
    defer { lock.unlock() }
    return fired.contains(key)
  }

  /// Marks `key` fired; false when it already was.
  public func markFired(_ key: String) -> Bool {
    lock.lock()
    defer { lock.unlock() }
    guard fired.insert(key).inserted else { return false }
    order.append(key)
    if order.count > cap {
      fired.remove(order.removeFirst())
    }
    return true
  }

  public func clear() {
    lock.lock()
    defer { lock.unlock() }
    fired.removeAll()
    order.removeAll()
  }
}

/// Compatibility entry point for callers that do not yet carry a `RouteTrust`. Resolves the trust
/// registered by the canvas rendering `stateStore` and fails closed to untrusted otherwise.
public func handleProtoAction(
  _ action: ClientAction,
  stateStore: StateStore,
  navigationListener: NavigationListener?,
  layoutCache: LayoutCache? = nil,
  namespace: String = "global",
  actionKey: String? = nil
) {
  handleProtoAction(
    action,
    stateStore: stateStore,
    navigationListener: navigationListener,
    layoutCache: layoutCache,
    namespace: namespace,
    trust: RouteTrustRegistry.shared.trust(for: stateStore),
    actionKey: actionKey,
    scheduler: nil)
}

/// Converts a `LiteralValue` into the string form stored in the String-keyed state store.
///
/// Doubles are formatted with ECMA-262 `Number::toString` via the Rust core
/// (`aetherJsNumberToString`) rather than Swift's `String(Double)`, so that a `double_value`
/// written from iOS is byte-identical to what CEL `value_expr`, Boa scripts, the web renderer
/// and Rust ingest produce (`3.0` becomes `"3"`, `-0.0` becomes `"0"`, `1e-7` stays `"1e-7"`,
/// `NaN` becomes `"NaN"`). Any divergence here breaks string equality in conditions and
/// `<items>.length` parsing in repeaters. Unset values map to the empty string.
public func literalValueToStateString(_ v: ClientLiteralValue) -> String {
  if v.hasListValue || v.hasStructValue {
    return literalValueToJsonElement(v)
  } else if v.hasBoolValue {
    return v.boolValue ? "true" : "false"
  } else if v.hasIntValue {
    return String(v.intValue)
  } else if v.hasDoubleValue {
    return aetherJsNumberToString(n: v.doubleValue)
  } else if v.hasStringValue {
    return v.stringValue
  }
  return ""
}

private func literalValueToJsonElement(_ v: ClientLiteralValue) -> String {
  if v.hasListValue {
    let items = v.listValue.items.map { literalValueToJsonElement($0) }.joined(separator: ",")
    return "[\(items)]"
  } else if v.hasStructValue {
    let fields = v.structValue.fields
      .sorted { $0.key < $1.key }
      .map { "\(escapeJsonString($0.key)):\(literalValueToJsonElement($0.value))" }
      .joined(separator: ",")
    return "{\(fields)}"
  } else if v.hasBoolValue {
    return v.boolValue ? "true" : "false"
  } else if v.hasIntValue {
    return String(v.intValue)
  } else if v.hasDoubleValue {
    let s = aetherJsNumberToString(n: v.doubleValue)
    return (s == "NaN" || s == "Infinity" || s == "-Infinity") ? "null" : s
  } else if v.hasStringValue {
    return escapeJsonString(v.stringValue)
  }
  return "null"
}

private func escapeJsonString(_ s: String) -> String {
  var out = "\""
  for scalar in s.unicodeScalars {
    switch scalar.value {
    case 0x22: out.append("\\\"")
    case 0x5C: out.append("\\\\")
    case 0x08: out.append("\\b")
    case 0x0C: out.append("\\f")
    case 0x0A: out.append("\\n")
    case 0x0D: out.append("\\r")
    case 0x09: out.append("\\t")
    case 0x00..<0x20:
      out.append(String(format: "\\u%04x", scalar.value))
    default:
      out.unicodeScalars.append(scalar)
    }
  }
  out.append("\"")
  return out
}

/// Updates `sys.active_route` for an in-page `<Router>` transition. When switching between two
/// distinct non-empty routes, re-seeds `_aether_loc_route` and clears `RouterLocationRegistry`
/// (bumping `_aether_loc_epoch`) before publishing `sys.active_route` so stale same-route entries
/// and subscribers from the previous sub-route are dropped before the new sub-route observes it.
/// Initial `"" -> initialRoute` mounts preserve any host deep-link `_aether_loc_route` and stack.
private func setInPageActiveRoute(_ newRoute: String, in stateStore: StateStore) {
  let oldActive = stateStore.getState(key: "sys.active_route") ?? ""
  if !oldActive.isEmpty && !newRoute.isEmpty && oldActive != newRoute {
    RouterLocationRegistry.shared.seedRoute(newRoute, for: stateStore)
    RouterLocationRegistry.shared.clear(for: stateStore)
  }
  stateStore.setState(key: "sys.active_route", value: newRoute)
}

/// Resolves the target route for an in-page `router.back()` (`historyDelta < 0`) when the active
/// route was declared by a `NODE_TYPE_ROUTER` on the current screen. Mirrors Android
/// `inPageBackTarget` (`ActionDispatcher.kt`).
private func inPageBackTarget(
  stateStore: StateStore,
  router: Router,
  steps: Int,
  currentActive: String
) -> String? {
  var popped: String?
  for _ in 0..<steps {
    if let p = router.pop() {
      popped = p
    }
  }
  if let candidate = router.currentRoute ?? popped,
    isKnownInPageRoute(stateStore: stateStore, candidate)
  {
    return candidate
  }
  let initial = stateStore.getState(key: "sys.initial_route") ?? ""
  if !initial.isEmpty && !currentActive.isEmpty && currentActive != initial
    && isKnownInPageRoute(stateStore: stateStore, currentActive)
    && isKnownInPageRoute(stateStore: stateStore, initial)
  {
    return initial
  }
  return nil
}

/// Compatibility entry point for callers that do not yet carry a `RouteTrust`. See
/// `handleProtoAction(_:stateStore:navigationListener:layoutCache:namespace:actionKey:)`.
public func handleProtoCommand(
  _ cmd: ClientCommand,
  stateStore: StateStore,
  navigationListener: NavigationListener?,
  layoutCache: LayoutCache? = nil,
  namespace: String = "global",
  depth: Int = 0
) {
  handleProtoCommand(
    cmd,
    stateStore: stateStore,
    navigationListener: navigationListener,
    layoutCache: layoutCache,
    namespace: namespace,
    trust: RouteTrustRegistry.shared.trust(for: stateStore),
    depth: depth,
    scheduler: nil)
}

/// Directly executes a single `ClientCommand` without intermediate JSON serialization.
///
/// `rowScope` is the dispatching action's `Action.row_scope`: `INVOKE_HOST_FUNCTION` args are
/// evaluated with it, and nested command lists inherit it.
public func handleProtoCommand(
  _ cmd: ClientCommand,
  stateStore: StateStore,
  navigationListener: NavigationListener?,
  layoutCache: LayoutCache? = nil,
  namespace: String = "global",
  trust: RouteTrust,
  depth: Int = 0,
  scheduler: ActionScheduler? = nil,
  rowScope: Data = Data(),
  telemetry: TelemetryEvent? = nil,
  /// `FormEncType` number of the form submission this command runs for (the submitting button's
  /// `form_enc_type`, else its form's), which a `SERVER_ACTION` without its own `enc_type` encodes
  /// its HTTP body with; 0 outside a submission. Mirrors Android `handleProtoCommand`.
  formEncType: Int32 = 0
) {
  let scheduler = scheduler ?? .shared
  if depth > SecurityConstants.maxRecursionDepthTrusted
    || (!trust.isTrusted && depth >= SecurityConstants.maxRecursionDepthUntrusted)
  {
    RuntimeEnv.shared.logger.error(
      "[SecurityError] Max recursion depth reached for proto command dispatch")
    return
  }
  if cmd.once {
    let onceKey: String = {
      if let keyExpr = cmd.onceKey, !keyExpr.rawBytes.isEmpty {
        let evaluated = getOrCreateAotEngine(for: stateStore)
          .evaluateAst(astBytes: keyExpr.rawBytes, rowScope: rowScope)
        if !evaluated.isEmpty, evaluated != "null" { return "key:\(evaluated)" }
      }
      return "cmd:\(ObjectIdentifier(stateStore)):\(cmd.hashValue)"
    }()
    if !OnceRegistry.shared.markFired(onceKey) { return }
  }
  let evalExpr: (ClientExpr?, String) -> String = { expr, fallback in
    if let expr = expr, !expr.rawBytes.isEmpty {
      return getOrCreateAotEngine(for: stateStore)
        .evaluateAst(astBytes: expr.rawBytes, rowScope: rowScope)
    }
    return fallback
  }
  let evalTargetId: (ClientExpr?, String) -> String = { expr, fallback in
    let raw = evalExpr(expr, fallback)
    return raw.hasPrefix("#") ? String(raw.dropFirst()) : raw
  }
  switch cmd.type.rawValue {
  case 0:  // COMMAND_TYPE_SET_STATE
    if case .setStateParams(let params)? = cmd.payload {
      let resolvedKey: String = {
        if let keyExpr = params.keyExpr, !keyExpr.rawBytes.isEmpty {
          let k = evalExpr(keyExpr, "")
          return (k.hasPrefix("storage.") || k.hasPrefix("session.")) ? k : ""
        }
        return params.key
      }()
      guard !resolvedKey.isEmpty else { return }
      let valStr: String
      if params.hasValueExpr {
        if let exprData = try? params.valueExpr.serializedData() {
          // Typed in the core: a list or object result is stored as JSON text, as the store
          // holds them, not as JavaScript's `toString` (`a,b` / `[object Object]`). List-row
          // variables are in scope, as on Android.
          let engine = getOrCreateAotEngine(for: stateStore)
          valStr = engine.evaluateStateWrites(astBytes: exprData, rowScope: rowScope).value
        } else {
          valStr = ""
        }
      } else {
        valStr = literalValueToStateString(params.value)
      }
      // One gate for every layout-authored write: an untrusted route cannot touch renderer
      // bookkeeping (`sys.`, `_aether`) and has `storage.` / `session.` redirected into the
      // sandbox; a host-owned layout writes what it names. See `gatedStateKey`.
      writeGatedState(
        key: resolvedKey, value: valStr, source: .layoutCommand, stateStore: stateStore,
        trust: trust)
    }

  case 1:  // COMMAND_TYPE_TOGGLE_STATE
    if case .toggleStateParams(let params)? = cmd.payload {
      guard let effectiveKey = gatedStateKey(params.key, source: .layoutCommand, trust: trust)
      else {
        RuntimeEnv.shared.logger.warning(
          "[Aether Security] Dropped TOGGLE_STATE on reserved key \(params.key, privacy: .private)")
        return
      }
      let curr = stateStore.getState(key: effectiveKey) ?? "false"
      writeGatedState(
        key: effectiveKey, value: (curr == "true" || curr == "1") ? "false" : "true",
        source: .layoutCommand, stateStore: stateStore, trust: trust)
    }

  case 2:  // COMMAND_TYPE_NAVIGATE
    if case .navigateParams(let params)? = cmd.payload {
      // Native `.pb` MCP App guests are isolated from host navigation: only `#anchor` scroll and
      // in-page `ROUTER` sub-routes run inside the guest, external `http(s)` links route through
      // the MCP App `ui/open-link` bridge, and all host route stack mutations are dropped.
      if let guestHandle = McpAppGuestRegistry.shared.handle(for: stateStore) {
        let router = RouterRegistry.shared.router(for: stateStore)
        if params.historyDelta < 0 {
          var remaining = abs(Int(params.historyDelta))
          while remaining > 0 && RouterLocationRegistry.shared.pop(for: stateStore) {
            remaining -= 1
          }
          if remaining == 0 {
            return
          }
          let steps = remaining
          let currentActive = stateStore.getState(key: "sys.active_route") ?? ""
          if let inPageTarget = inPageBackTarget(
            stateStore: stateStore, router: router, steps: steps, currentActive: currentActive)
          {
            setInPageActiveRoute(inPageTarget, in: stateStore)
          }
          return
        }
        if params.historyDelta > 0 {
          for _ in 0..<Int(params.historyDelta) {
            if router.forward(), let restored = router.currentRoute,
              isKnownInPageRoute(stateStore: stateStore, restored)
            {
              setInPageActiveRoute(restored, in: stateStore)
            }
          }
          return
        }
        var targetScreen = params.screenID
        if params.hasScreenIDExpr, let exprData = try? params.screenIDExpr.serializedData() {
          let evaled = getOrCreateAotEngine(for: stateStore).evaluateAst(
            astBytes: exprData, rowScope: rowScope)
          if !evaled.isEmpty { targetScreen = evaled }
        }
        if targetScreen.hasPrefix("#") {
          let targetId = String(targetScreen.dropFirst())
          let viewportId = String(describing: ObjectIdentifier(stateStore))
          ScrollRegistry.shared.scrollToAnchor(viewportId: viewportId, anchorId: targetId)
          return
        }
        if isKnownInPageRoute(stateStore: stateStore, targetScreen) {
          if params.replace {
            router.replaceLast(with: targetScreen)
          } else {
            router.push(targetScreen)
          }
          setInPageActiveRoute(targetScreen, in: stateStore)
          return
        }
        if let url = URL(string: targetScreen), let scheme = url.scheme?.lowercased(),
          scheme == "http" || scheme == "https"
        {
          guestHandle.onOpenLink(targetScreen)
          return
        }
        RuntimeEnv.shared.logger.warning(
          "[Aether Security] Blocked MCP App guest navigation to host route: \(targetScreen, privacy: .private)"
        )
        return
      }
      // The canvas's own history: `Router.shared` unless the host gave the canvas a router (a
      // developer host's origin session does).
      let router = RouterRegistry.shared.router(for: stateStore)
      if params.historyDelta < 0 {
        var remaining = abs(Int(params.historyDelta))
        while remaining > 0 && RouterLocationRegistry.shared.pop(for: stateStore) {
          remaining -= 1
        }
        if remaining == 0 {
          return
        }
        let steps = remaining
        let currentActive = stateStore.getState(key: "sys.active_route") ?? ""
        if let inPageTarget = inPageBackTarget(
          stateStore: stateStore,
          router: router,
          steps: steps,
          currentActive: currentActive
        ) {
          setInPageActiveRoute(inPageTarget, in: stateStore)
          return
        }
        for _ in 0..<steps {
          navigationListener?.onPop()
        }
        return
      }
      if params.historyDelta > 0 {
        for _ in 0..<Int(params.historyDelta) {
          if router.forward(), let restored = router.currentRoute {
            if isKnownInPageRoute(stateStore: stateStore, restored) {
              setInPageActiveRoute(restored, in: stateStore)
            } else {
              navigationListener?.onNavigate(
                url: restored, replace: false, transition: nil, telemetry: telemetry)
            }
          }
        }
        return
      }
      var targetScreen = params.screenID
      if params.hasScreenIDExpr, let exprData = try? params.screenIDExpr.serializedData() {
        let engine = getOrCreateAotEngine(for: stateStore)
        let evaled = engine.evaluateAst(
          astBytes: exprData, rowScope: rowScope)
        if !evaled.isEmpty {
          targetScreen = evaled
        }
      }
      // Security: navigation targets are checked against the scheme allowlist for every route
      // (untrusted: http/https only; trusted: also mailto/tel/sms and host extras), and untrusted
      // routes may not reach privileged host routes. Both checks run before any side effect
      // (prefetch, sandbox purge, history) below.
      if !trust.allowsScheme(of: targetScreen) {
        RuntimeEnv.shared.logger.warning(
          "[Aether Security] Blocked navigation to disallowed scheme: \(targetScreen, privacy: .private)"
        )
        return
      }
      // An absolute URL from another origin: the app's policy decides whether it opens in-app at
      // all, before it can touch history, the sandbox or a prefetch. See `foreignOriginRoute`.
      if routeForeignOrigin(targetScreen, trust: trust, navigationListener: navigationListener) {
        return
      }
      if !trust.isTrusted && !targetScreen.hasPrefix("#")
        && !isDestinationAllowed(target: targetScreen, isTrusted: trust.isTrusted)
      {
        RuntimeEnv.shared.logger.warning(
          "[Aether Security] Blocked untrusted navigation to privileged host route: \(targetScreen, privacy: .private)"
        )
        return
      }
      // `#anchor` targets scroll within the current screen and never touch history; every other
      // target purges the untrusted-route sandbox before leaving. Both mirror Android's typed path
      // (AetherHost.kt). This is the only navigation path on iOS: typed links
      // (`performTypedNavigation`) come through here too, and the JSON `navigate` interpreter that
      // used to duplicate these checks is gone.
      if targetScreen.hasPrefix("#") {
        let targetId = String(targetScreen.dropFirst())
        let viewportId = String(describing: ObjectIdentifier(stateStore))
        ScrollRegistry.shared.scrollToAnchor(viewportId: viewportId, anchorId: targetId)
        return
      }
      let inPageRoute = isKnownInPageRoute(stateStore: stateStore, targetScreen)
      let activeRoute: String? =
        [
          trust.currentRoute,
          stateStore.getState(key: "_aether_active_route") ?? "",
          stateStore.getState(key: "sys.active_route") ?? "",
          stateStore.getState(key: "sys.initial_route") ?? "",
        ]
        .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
        .first { !$0.isEmpty }
      let resolvedTarget: String = {
        guard !inPageRoute, let activeRoute else { return targetScreen }
        return resolveRelativeRouteUrl(
          targetScreen, activeScreenPath: activeRoute, preserveQueryAndFragment: true)
      }()
      if !inPageRoute && resolvedTarget != targetScreen {
        if !trust.allowsScheme(of: resolvedTarget) {
          RuntimeEnv.shared.logger.warning(
            "[Aether Security] Blocked navigation to disallowed scheme: \(resolvedTarget, privacy: .private)"
          )
          return
        }
        let activeOrigin = activeRoute.flatMap { URL(string: $0) }.flatMap { aetherOrigin(of: $0) }
        let resolvedOrigin = URL(string: resolvedTarget).flatMap { aetherOrigin(of: $0) }
        if resolvedOrigin != activeOrigin,
          routeForeignOrigin(resolvedTarget, trust: trust, navigationListener: navigationListener)
        {
          return
        }
        if !trust.isTrusted && !resolvedTarget.hasPrefix("#")
          && !isDestinationAllowed(target: resolvedTarget, isTrusted: trust.isTrusted)
        {
          RuntimeEnv.shared.logger.warning(
            "[Aether Security] Blocked untrusted navigation to privileged host route: \(resolvedTarget, privacy: .private)"
          )
          return
        }
      }
      let navigationTarget = inPageRoute ? targetScreen : resolvedTarget
      purgeSandboxState(stateStore: stateStore)
      if params.prefetchStrategy != .none {
        stateStore.setState(key: "prefetch.route.\(navigationTarget)", value: "true")
        PrefetchManager.shared.prefetch(
          route: navigationTarget, trust: trust,
          stateStore: stateStore)
      }
      // Host-driven history is recorded for both branches below, as Android records its
      // NavigationHistoryStack push/replace before deciding which kind of route this is
      // (AetherHost.kt).
      if params.replace {
        router.replaceLast(with: navigationTarget)
      } else {
        router.push(navigationTarget)
      }
      // An in-page route - one a ROUTER on the current layout declared - only moves
      // `sys.active_route`; the ROUTER re-renders that route in place (`RouterInPlaceView`) and
      // the host is never asked to fetch anything (Android AetherHost.kt). The write
      // itself reaches the canvas through `StateChangeDrain`, which invalidates the ROUTER scope.
      if inPageRoute {
        setInPageActiveRoute(targetScreen, in: stateStore)
        return
      }
      let transitionToken: String? = {
        switch params.transition.rawValue {
        case 1: return "fade"
        case 2: return "slide-left"
        case 3: return "slide-right"
        case 4: return "zoom"
        case 5: return "none"
        default: return nil
        }
      }()
      ScreenTransitionRegistry.shared.setActiveTransition(transitionToken, for: stateStore)
      // Anything else is a screen the host fetches. Best-effort push/replace on the shared Rust
      // router first, exactly as Android does (AetherHost.kt): when the host has
      // already registered this route (the `router.push` plugin's fetch -> `registerRoute`), the
      // canvas drain mounts it; when it has not, the router throws "Route path not found" and the
      // listener call below is the whole navigation.
      let sharedRouter = getOrCreateAotEngine(for: stateStore).getRouter()
      let transitionNumber = Int32(params.transition.rawValue)
      if params.replace {
        try? sharedRouter.replace(path: resolvedTarget, params: [], transition: transitionNumber)
      } else {
        try? sharedRouter.push(path: resolvedTarget, params: [], transition: transitionNumber)
      }
      wakeCanvasDrain()
      navigationListener?.onNavigate(
        url: resolvedTarget,
        replace: params.replace,
        transition: transitionToken,
        telemetry: telemetry
      )
    }

  case 3:  // COMMAND_TYPE_DELAYED
    if case .delayedCommandParams(let params)? = cmd.payload, params.hasCommand {
      let inner = params.command
      let rawDelay: Int = {
        if let expr = params.delayMsExpr, !expr.rawBytes.isEmpty {
          let s = evalExpr(expr, "0")
          return Double(s).flatMap { $0.isFinite ? Int($0) : nil } ?? 0
        }
        return Int(params.delayMs)
      }()
      let minDelay = trust.isTrusted ? 0 : SecurityConstants.minDelayMsUntrusted
      let maxDelay =
        trust.isTrusted
        ? SecurityConstants.maxSleepMsTrusted : SecurityConstants.maxSleepMsUntrusted
      let delayMs = min(max(rawDelay, minDelay), maxDelay)
      // Through the canvas's scheduler, not `DispatchQueue.main.asyncAfter`, so a canvas that
      // disappears (`cancelAll()`) takes its pending delayed commands with it.
      scheduler.setTimeout(id: scheduler.nextTimerId(), delayMs: delayMs) {
        handleProtoCommand(
          inner,
          stateStore: stateStore,
          navigationListener: navigationListener,
          layoutCache: layoutCache,
          namespace: namespace,
          trust: trust,
          depth: depth + 1,
          scheduler: scheduler,
          rowScope: rowScope,
          telemetry: telemetry
        )
      }
    }

  case 4:  // COMMAND_TYPE_PARALLEL
    if case .parallelCommandParams(let params)? = cmd.payload {
      let maxBatch =
        trust.isTrusted
        ? SecurityConstants.maxActionBatchTrusted : SecurityConstants.maxActionBatchUntrusted
      for sub in params.commands.prefix(maxBatch) {
        handleProtoCommand(
          sub,
          stateStore: stateStore,
          navigationListener: navigationListener,
          layoutCache: layoutCache,
          namespace: namespace,
          trust: trust,
          depth: depth + 1,
          scheduler: scheduler,
          rowScope: rowScope,
          telemetry: telemetry
        )
      }
      for sub in params.onSuccess {
        handleProtoCommand(
          sub,
          stateStore: stateStore,
          navigationListener: navigationListener,
          layoutCache: layoutCache,
          namespace: namespace,
          trust: trust,
          depth: depth + 1,
          scheduler: scheduler,
          rowScope: rowScope,
          telemetry: telemetry
        )
      }
    }

  case 5:  // COMMAND_TYPE_SERVER_ACTION
    if case .serverActionParams(let params)? = cmd.payload {
      let urlStr = evalExpr(params.urlExpr, params.url)
      let targetStateKey: String? = !params.targetStateKey.isEmpty ? params.targetStateKey : nil
      let targetBinding: String? = !params.targetBinding.isEmpty ? params.targetBinding : nil
      let targetKey: String? = targetStateKey ?? targetBinding
      let errorStateKey: String? = !params.errorStateKey.isEmpty ? params.errorStateKey : nil
      let rollbackOnError = params.rollbackOnError
      let rollbackId: String? = !params.rollbackID.isEmpty ? params.rollbackID : nil

      // Params are literals or dynamic CEL map entries (`params_expr`), merged in order.
      var resolvedParams: [String: String] = [:]
      for (k, v) in params.params {
        resolvedParams[k] = literalValueToStateString(v)
      }
      if let pExpr = params.paramsExpr, !pExpr.rawBytes.isEmpty {
        let engine = getOrCreateAotEngine(for: stateStore)
        let writes = engine.evaluateStateWrites(astBytes: pExpr.rawBytes, rowScope: rowScope)
        if writes.isObject {
          for entry in writes.entries {
            resolvedParams[entry.key] = entry.value
          }
        }
      }
      var resolvedHeaders: [String: String] = [:]
      if let hExpr = params.headersExpr, !hExpr.rawBytes.isEmpty {
        let engine = getOrCreateAotEngine(for: stateStore)
        let writes = engine.evaluateStateWrites(astBytes: hExpr.rawBytes, rowScope: rowScope)
        if writes.isObject {
          for entry in writes.entries {
            resolvedHeaders[entry.key] = entry.value
          }
        }
      }
      let resolvedBody: String? = {
        guard let bExpr = params.bodyExpr, !bExpr.rawBytes.isEmpty else { return nil }
        return evalExpr(bExpr, "")
      }()

      // The allowlist is checked before any optimistic write so a blocked action has nothing to
      // roll back and never briefly shows the optimistic value. A gRPC action must have its method
      // on the list as well as its URL, so configuring an endpoint as gRPC cannot widen what an
      // untrusted route can reach.
      let isGrpc = params.mobileTransport == actionTransportGrpc
      let grpcPath = isGrpc ? (params.grpcPath.isEmpty ? defaultGrpcPath : params.grpcPath) : ""
      if McpAppGuestRegistry.shared.isGuest(stateStore) {
        let checkUrl: String
        if isGrpc {
          var origin = params.endpointOrigin
          while origin.hasSuffix("/") { origin.removeLast() }
          checkUrl =
            origin.isEmpty
            ? (McpAppGuestRegistry.shared.resolveUrl(grpcPath, for: stateStore)?.absoluteString
              ?? grpcPath)
            : (origin + grpcPath)
        } else {
          checkUrl =
            McpAppGuestRegistry.shared.resolveUrl(urlStr, for: stateStore)?.absoluteString ?? urlStr
        }
        if !stateStore.mcpAppIsConnectAllowed(url: checkUrl) {
          RuntimeEnv.shared.logger.warning(
            "[Aether Security] MCP App guest blocked from serverAction outside connectDomains: \(urlStr, privacy: .private)"
          )
          return
        }
      } else if !trust.isTrusted,
        !isRpcAllowed(endpoint: urlStr, allowedRpc: trust.allowedRpc)
          || (isGrpc && !isRpcAllowed(endpoint: grpcPath, allowedRpc: trust.allowedRpc))
      {
        RuntimeEnv.shared.logger.warning(
          "[Aether Security] Untrusted route blocked from dispatching unallowed serverAction: \(urlStr, privacy: .private)"
        )
        return
      }

      // Optimistic writes and their snapshot use the *effective* (gated) keys, so the rollback
      // in `executeServerAction` restores exactly what was written and a reserved key is
      // neither written nor "restored" into existence.
      let gate = { (key: String) -> String? in
        gatedStateKey(key, source: .serverAction, trust: trust)
      }
      var snapshot: [String: String]? = nil
      if params.hasOptimisticState || rollbackOnError {
        snapshot = [:]
        if let tk = targetKey, let effective = gate(tk) {
          snapshot?[effective] = stateStore.getState(key: effective) ?? ""
        }
      }
      if params.hasOptimisticState, let exprData = try? params.optimisticState.serializedData() {
        // The core returns the result typed: an object is spread key by key (each field already
        // formatted for the store), anything else is the target key's optimistic value.
        let engine = getOrCreateAotEngine(for: stateStore)
        let writes = engine.evaluateStateWrites(astBytes: exprData, rowScope: rowScope)
        if writes.isObject {
          stateStore.beginBatch()
          for change in writes.entries {
            guard let effective = gate(change.key) else {
              RuntimeEnv.shared.logger.warning(
                "[Aether Security] Dropped optimistic write to reserved key \(change.key, privacy: .private)"
              )
              continue
            }
            if snapshot?[effective] == nil {
              snapshot?[effective] = stateStore.getState(key: effective) ?? ""
            }
            writeGatedState(
              key: effective, value: change.value,
              source: .serverAction, stateStore: stateStore, trust: trust)
          }
          stateStore.commitBatch()
        } else if !writes.value.isEmpty, let tk = targetKey, let effective = gate(tk) {
          if snapshot?[effective] == nil {
            snapshot?[effective] = stateStore.getState(key: effective) ?? ""
          }
          writeGatedState(
            key: effective, value: writes.value, source: .serverAction, stateStore: stateStore,
            trust: trust)
        }
      }

      Task {
        await executeServerAction(
          urlStr: urlStr,
          params: resolvedParams,
          targetKey: targetStateKey,
          targetBinding: targetBinding,
          errorStateKey: errorStateKey,
          stateStore: stateStore,
          snapshot: snapshot,
          rollbackOnError: rollbackOnError,
          trust: trust,
          onSuccess: params.onSuccess.isEmpty ? nil : params.onSuccess,
          onError: params.onError.isEmpty ? nil : params.onError,
          rollbackId: rollbackId,
          transport: params.mobileTransport,
          // The action's own encoding, else the submitting form's / button's `form_enc_type`.
          encType: params.encType != .unspecified ? params.encType.rawValue : formEncType,
          grpcPath: grpcPath,
          endpointOrigin: params.endpointOrigin,
          timeoutMs: params.timeoutMs,
          method: params.method,
          headers: resolvedHeaders,
          rawBody: resolvedBody,
          responseMode: params.responseMode,
          responseBinding: params.responseBinding.isEmpty ? nil : params.responseBinding,
          httpErrorsSucceed: params.httpErrorsSucceed,
          responseAsText: params.responseAsText,
          endpointAuth: params.auth,
          onProtoCommandsCallback: { subCmds in
            for sub in subCmds {
              handleProtoCommand(
                sub,
                stateStore: stateStore,
                navigationListener: navigationListener,
                layoutCache: layoutCache,
                namespace: namespace,
                trust: trust,
                depth: depth + 1,
                scheduler: scheduler,
                rowScope: rowScope
              )
            }
          }
        )
      }
    }

  case 6:  // COMMAND_TYPE_FETCH_RESOURCE
    if case .fetchResourceParams(let params)? = cmd.payload {
      let resId = params.resourceID
      let rawUrlStr = evalExpr(params.urlExpr, params.url)
      let urlStr: String = {
        if rawUrlStr.isEmpty && !resId.isEmpty {
          return stateStore.resolveRegisteredResourceUrl(resourceId: resId)
            ?? stateStore.getState(key: "resource.\(resId).url")
            ?? ""
        }
        return rawUrlStr
      }()
      let isMcpGuest = McpAppGuestRegistry.shared.isGuest(stateStore)
      let isIsolatedSession = isMcpGuest || trust.sessionOrigin != nil
      if isMcpGuest {
        let checkUrl =
          McpAppGuestRegistry.shared.resolveUrl(urlStr, for: stateStore)?.absoluteString ?? urlStr
        if urlStr.isEmpty || !stateStore.mcpAppIsConnectAllowed(url: checkUrl) {
          RuntimeEnv.shared.logger.warning(
            "[Aether Security] MCP App guest blocked from fetching resource outside connectDomains: \(urlStr, privacy: .private)"
          )
          return
        }
      } else {
        if !trust.isTrusted && urlStr.isEmpty {
          RuntimeEnv.shared.logger.warning(
            "[Aether Security] FETCH_RESOURCE with no url ignored on an untrusted route."
          )
          return
        }
        if !trust.isTrusted && !urlStr.isEmpty
          && !isRpcAllowed(endpoint: urlStr, allowedRpc: trust.allowedRpc)
        {
          RuntimeEnv.shared.logger.warning(
            "[Aether Security] Untrusted route blocked from fetching unallowed resource URL: \(urlStr, privacy: .private)"
          )
          return
        }
      }
      // A fetch without a resource id has nowhere to land (Android `executeFetchResource`).
      guard !resId.isEmpty else { return }
      let prefix = "resource.\(resId)."
      stateStore.beginBatch()
      stateStore.setState(key: prefix + "url", value: urlStr)
      stateStore.setState(key: prefix + "forceRefetch", value: String(params.forceRefetch))
      // Only an entry fetched from this exact URL is replayed, through the same core decoder as a
      // network response, so it lands identically (`<id>`, `resource.<id>.data`, status). Exact
      // means the same server too: in a developer host's origin session a relative URL resolves
      // to the session's server, and the host's body must not answer it (nor the reverse).
      let runList: @Sendable ([ClientCommand]) -> Void = { cmds in
        for sub in cmds {
          handleProtoCommand(
            sub,
            stateStore: stateStore,
            navigationListener: navigationListener,
            layoutCache: layoutCache,
            namespace: namespace,
            trust: trust,
            depth: depth + 1,
            scheduler: scheduler,
            rowScope: rowScope,
            telemetry: telemetry
          )
        }
      }
      let finishSuccess: @Sendable () -> Void = {
        if !params.targetBinding.isEmpty {
          let v =
            stateStore.getState(key: resId)
            ?? stateStore.getState(key: prefix + "data")
            ?? ""
          writeGatedState(
            key: params.targetBinding, value: v, source: .layoutCommand, stateStore: stateStore,
            trust: trust)
        }
        runList(params.onSuccess)
      }
      let finishError: @Sendable () -> Void = {
        if !params.errorStateKey.isEmpty {
          let msg = stateStore.getState(key: prefix + "error") ?? ""
          writeGatedState(
            key: params.errorStateKey, value: msg, source: .layoutCommand, stateStore: stateStore,
            trust: trust)
        }
        runList(params.onError)
      }
      let resolvedURL = cacheResolvedURL(urlStr)
      if !isIsolatedSession, !params.forceRefetch,
        let cached = ResourceCacheManager.shared.get(resourceId: resId),
        cached.answers(url: urlStr)
      {
        if (try? stateStore.applyResourceResponse(
          resourceId: resId, contentType: cached.contentType, body: cached.body,
          isTrusted: trust.isTrusted)) != nil
        {
          stateStore.commitBatch()
          finishSuccess()
          return
        }
        // Unreachable for entries `fetchResource` stored; drop the entry and refetch.
        ResourceCacheManager.shared.evict(resourceId: resId)
      }
      if urlStr.isEmpty {
        stateStore.setResourceLoading(resourceId: resId, isLoading: false)
        stateStore.setState(key: prefix + "status", value: "loaded")
        stateStore.commitBatch()
        finishSuccess()
        return
      }
      stateStore.setResourceLoading(resourceId: resId, isLoading: true)
      stateStore.commitBatch()
      // `fetchResource` moves `status` to `loaded` or `error` and caches only a 2xx body.
      Task {
        await fetchResource(
          resourceId: resId, urlStr: urlStr, stateStore: stateStore, trust: trust,
          resolvedURL: resolvedURL)
        await MainActor.run {
          if stateStore.getState(key: prefix + "status") == "loaded" {
            finishSuccess()
          } else {
            finishError()
          }
        }
      }
    }

  case 7:  // COMMAND_TYPE_INVALIDATE_RESOURCES
    if case .invalidateResourcesParams(let params)? = cmd.payload {
      // An empty pattern invalidates nothing, as on Android and web.
      let pattern = evalExpr(params.tagPatternExpr, params.tagPattern)
      guard !pattern.isEmpty else { return }
      let isMcpGuest = McpAppGuestRegistry.shared.isGuest(stateStore)
      let isIsolatedSession = isMcpGuest || trust.sessionOrigin != nil
      if !isMcpGuest,
        !trust.isTrusted
          && !isUntrustedInvalidationAllowed(tagPattern: pattern, currentRoute: trust.currentRoute)
      {
        RuntimeEnv.shared.logger.warning(
          "[Aether Security] Blocked cache invalidation outside the untrusted route's own tags: \(pattern, privacy: .private)"
        )
        return
      }
      let timestamp = String(Int64(Date().timeIntervalSince1970 * 1000))
      // The core's matcher, shared with Android and mirrored by web: an anchored glob over the
      // resource id and the tags the resource declares. Include both cached resources and
      // registered screen resource specs that are not yet cached (e.g. failed initial fetch).
      // MCP App guests and origin sessions never evict or inspect the host's shared
      // `ResourceCacheManager`.
      let evicted =
        isIsolatedSession
        ? []
        : ResourceCacheManager.shared.invalidate(where: {
          stateStore.invalidationMatchesResource(pattern: pattern, resourceId: $0)
        })
      var urlById: [String: String] = [:]
      var orderedIds: [String] = []
      for item in evicted {
        orderedIds.append(item.resourceId)
        if !item.url.isEmpty {
          urlById[item.resourceId] = item.url
        }
      }
      for resId in stateStore.matchedRegisteredResourceIds(pattern: pattern) {
        if urlById[resId] == nil && !orderedIds.contains(resId) {
          orderedIds.append(resId)
        }
        if (urlById[resId] ?? "").isEmpty {
          let fallbackUrl =
            stateStore.getState(key: "resource.\(resId).url")
            ?? stateStore.resolveRegisteredResourceUrl(resourceId: resId)
            ?? ""
          if !fallbackUrl.isEmpty {
            urlById[resId] = fallbackUrl
          }
        }
      }
      let refetched: [(resourceId: String, url: String)] = orderedIds.compactMap { resId in
        guard let url = urlById[resId], !url.isEmpty else { return nil }
        if isMcpGuest {
          let checkUrl =
            McpAppGuestRegistry.shared.resolveUrl(url, for: stateStore)?.absoluteString ?? url
          guard stateStore.mcpAppIsConnectAllowed(url: checkUrl) else {
            RuntimeEnv.shared.logger.warning(
              "[Aether Security] MCP App guest blocked from invalidating/refetching resource outside connectDomains: \(url, privacy: .private)"
            )
            return nil
          }
        } else if !trust.isTrusted && !isRpcAllowed(endpoint: url, allowedRpc: trust.allowedRpc) {
          RuntimeEnv.shared.logger.warning(
            "[Aether Security] Untrusted route blocked from invalidating/refetching unallowed resource URL: \(url, privacy: .private)"
          )
          return nil
        }
        return (resourceId: resId, url: url)
      }
      stateStore.beginBatch()
      stateStore.setState(key: "sys.resources.invalidated", value: pattern)
      stateStore.setState(key: "resource.invalidated.\(pattern)", value: timestamp)
      for item in refetched {
        stateStore.setResourceLoading(resourceId: item.resourceId, isLoading: true)
      }
      stateStore.commitBatch()
      for item in refetched {
        Task {
          await fetchResource(
            resourceId: item.resourceId, urlStr: item.url, stateStore: stateStore, trust: trust)
        }
      }
    }

  case 8:  // COMMAND_TYPE_FOCUS_NODE
    if case .focusNodeParams(let params)? = cmd.payload {
      let targetNodeID = evalTargetId(params.targetNodeIdExpr, params.targetNodeID)
      let selectAll = params.selectAll
      if !targetNodeID.isEmpty {
        // Canonical focus contract, shared with Rust core (`lib.rs:1043-1045`)
        // and Android (`AetherHost.kt`).
        //
        // iOS previously wrote `sys.focus.node_id` / `sys.blur.node_id`, which
        // nothing in the tree reads -- while this platform's own TextField
        // renderer waits on `sys.focus_target_id` . The declarative
        // focus channel was therefore dead on iOS: only the imperative
        // `FocusRegistry` call below ever did anything, so a template binding
        // focus state observed nothing.
        //
        // `select_all` is written unconditionally. Writing it only when true
        // let one `selectAll: true` focus latch the key for every later focus
        // on the same store.
        stateStore.setState(key: "sys.focus_target_id", value: targetNodeID)
        stateStore.setState(key: "sys.focused_node_id", value: targetNodeID)
        stateStore.setState(key: "sys.blur_target_id", value: "")
        stateStore.setState(key: "sys.focus.select_all", value: selectAll ? "true" : "false")
        FocusRegistry.shared.focus(targetNodeID: targetNodeID, selectAll: selectAll)
      }
    }

  case 9:  // COMMAND_TYPE_BLUR_NODE
    if case .blurNodeParams(let params)? = cmd.payload {
      let targetNodeID = evalTargetId(params.targetNodeIdExpr, params.targetNodeID)
      if !targetNodeID.isEmpty {
        // Mirrors Android (`AetherHost.kt`): clear the focus
        // keys only when they still name the node being blurred, so a blur of a
        // stale target cannot clobber a focus that has already moved on.
        stateStore.setState(key: "sys.blur_target_id", value: targetNodeID)
        if stateStore.getState(key: "sys.focus_target_id") == targetNodeID {
          stateStore.setState(key: "sys.focus_target_id", value: "")
        }
        if stateStore.getState(key: "sys.focused_node_id") == targetNodeID {
          stateStore.setState(key: "sys.focused_node_id", value: "")
        }
        FocusRegistry.shared.blur(targetNodeID: targetNodeID)
      }
    }

  case 10:  // COMMAND_TYPE_SCROLL_INTO_VIEW
    if case .scrollIntoViewParams(let params)? = cmd.payload {
      let targetNodeID = evalTargetId(params.targetNodeIdExpr, params.targetNodeID)
      let animated = params.animated
      let alignBlock = params.alignBlock
      if !targetNodeID.isEmpty {
        stateStore.setState(
          key: "scroll.\(targetNodeID).align_block",
          value: alignBlock.isEmpty ? "start" : alignBlock
        )
        ScrollProxyRegistry.shared.scrollTo(
          targetNodeID: targetNodeID,
          alignBlock: alignBlock,
          animated: animated
        )
        let viewportId = String(describing: ObjectIdentifier(stateStore))
        ScrollRegistry.shared.scrollToAnchor(viewportId: viewportId, anchorId: targetNodeID)
      }
    }

  case 11:  // COMMAND_TYPE_SCROLL_NODE
    if case .scrollNodeParams(let params)? = cmd.payload {
      let targetNodeID = evalTargetId(params.targetNodeIdExpr, params.targetNodeID)
      if params.targetsItem {
        // Index scroll (STATE_SEMANTICS.md §13): `item_index_expr` wins, with `$event` in scope.
        let index: Int64?
        if let expr = params.itemIndexExpr, !expr.rawBytes.isEmpty {
          let raw = getOrCreateAotEngine(for: stateStore)
            .evaluateAst(astBytes: expr.rawBytes, rowScope: rowScope)
          index = Double(raw).flatMap { $0.isFinite ? Int64($0) : nil }
        } else {
          index = params.itemIndex.map { Int64($0) }
        }
        guard let index else { return }
        onMainActor {
          ScrollItemControllers.shared.scrollToItem(
            stateStore: stateStore, target: targetNodeID, index: index, align: params.align,
            animated: params.animated, intervalMs: params.autoAdvanceIntervalMs,
            loop: params.autoAdvanceLoop,
            cancelOnInteraction: params.autoAdvanceCancelOnInteraction)
        }
        return
      }
      let animated = params.animated
      let evalX: Double? = {
        guard let expr = params.xExpr, !expr.rawBytes.isEmpty else { return nil }
        return Double(evalExpr(expr, "0")).flatMap { $0.isFinite ? $0 : 0.0 } ?? 0.0
      }()
      let evalY: Double? = {
        guard let expr = params.yExpr, !expr.rawBytes.isEmpty else { return nil }
        return Double(evalExpr(expr, "0")).flatMap { $0.isFinite ? $0 : 0.0 } ?? 0.0
      }()
      let relative = params.relative
      let scrollX = (!relative && evalX != nil) ? evalX! : Double(params.x)
      let scrollY = (!relative && evalY != nil) ? evalY! : Double(params.y)
      let deltaX = (relative && evalX != nil) ? evalX! : Double(params.deltaX)
      let deltaY = (relative && evalY != nil) ? evalY! : Double(params.deltaY)
      if !targetNodeID.isEmpty {
        stateStore.setState(
          key: "scroll.\(targetNodeID).x", value: String(relative ? deltaX : scrollX))
        stateStore.setState(
          key: "scroll.\(targetNodeID).y", value: String(relative ? deltaY : scrollY))
        ScrollProxyRegistry.shared.scrollNode(
          targetNodeID: targetNodeID,
          x: scrollX,
          y: scrollY,
          deltaX: deltaX,
          deltaY: deltaY,
          relative: relative,
          animated: animated,
          durationMs: params.durationMs
        )
      }
    }

  case 12:  // COMMAND_TYPE_MEDIA_CONTROL
    if case .mediaControlParams(let params)? = cmd.payload {
      let targetNodeID = evalTargetId(params.targetNodeIdExpr, params.targetNodeID)
      if !targetNodeID.isEmpty {
        let seekTimeSeconds: Double = {
          if let expr = params.seekTimeSecondsExpr, !expr.rawBytes.isEmpty {
            if let v = Double(evalExpr(expr, "")), v.isFinite { return v }
            return Double(params.seekTimeSeconds)
          }
          return Double(params.seekTimeSeconds)
        }()
        let muted: Bool = {
          if let expr = params.mutedExpr, !expr.rawBytes.isEmpty {
            let raw = evalExpr(expr, "").trimmingCharacters(in: .whitespacesAndNewlines)
              .lowercased()
            return raw == "true" || raw == "1"
          }
          return params.muted
        }()
        let volume: Double = {
          if let expr = params.volumeExpr, !expr.rawBytes.isEmpty {
            if let v = Double(evalExpr(expr, "")), v.isFinite { return v }
            return Double(params.volume)
          }
          return Double(params.volume)
        }()
        let playbackRate: Double = {
          if let expr = params.playbackRateExpr, !expr.rawBytes.isEmpty {
            if let v = Double(evalExpr(expr, "")), v.isFinite, v > 0 { return v }
            return Double(params.playbackRate)
          }
          return Double(params.playbackRate)
        }()
        let mediaCmdStr: String
        switch params.command.rawValue {
        case 0: mediaCmdStr = "play"
        case 1: mediaCmdStr = "pause"
        case 2: mediaCmdStr = "stop"
        case 3: mediaCmdStr = "seek"
        case 4: mediaCmdStr = "setMuted"
        case 5: mediaCmdStr = "setVolume"
        case 6: mediaCmdStr = "setPlaybackRate"
        case 7: mediaCmdStr = "togglePlay"
        case 8: mediaCmdStr = "toggleMute"
        case 9: mediaCmdStr = "seekRelative"
        case 10: mediaCmdStr = "enterFullscreen"
        case 11: mediaCmdStr = "exitFullscreen"
        case 12: mediaCmdStr = "toggleFullscreen"
        case 13: mediaCmdStr = "enterPip"
        case 14: mediaCmdStr = "exitPip"
        case 15: mediaCmdStr = "requestRemotePlayback"
        default: mediaCmdStr = "play"
        }
        stateStore.setState(key: "media.\(targetNodeID).command", value: mediaCmdStr)
        switch params.command.rawValue {
        case 0:
          stateStore.setState(key: "media.\(targetNodeID).playing", value: "true")
        case 1:
          stateStore.setState(key: "media.\(targetNodeID).playing", value: "false")
        case 2:
          stateStore.setState(key: "media.\(targetNodeID).playing", value: "false")
          stateStore.setState(key: "media.\(targetNodeID).time", value: "0.0")
          stateStore.setState(key: "media.\(targetNodeID).currentTime", value: "0.0")
        case 3:
          let timeStr = String(Float(seekTimeSeconds))
          stateStore.setState(key: "media.\(targetNodeID).seekTimeSeconds", value: timeStr)
          stateStore.setState(key: "media.\(targetNodeID).time", value: timeStr)
        case 4:
          stateStore.setState(
            key: "media.\(targetNodeID).muted", value: muted ? "true" : "false")
        case 5:
          stateStore.setState(key: "media.\(targetNodeID).volume", value: String(Float(volume)))
        case 6:
          let clampedRate = max(0.25, min(4.0, playbackRate))
          stateStore.setState(
            key: "media.\(targetNodeID).playbackRate", value: String(Float(clampedRate)))
        case 7:
          let curPlaying = stateStore.getState(key: "media.\(targetNodeID).playing") == "true"
          stateStore.setState(
            key: "media.\(targetNodeID).playing", value: (!curPlaying) ? "true" : "false")
        case 8:
          let curMuted = stateStore.getState(key: "media.\(targetNodeID).muted") == "true"
          stateStore.setState(
            key: "media.\(targetNodeID).muted", value: (!curMuted) ? "true" : "false")
        case 9:
          let curTime =
            Double(stateStore.getState(key: "media.\(targetNodeID).currentTime") ?? "")
            ?? Double(stateStore.getState(key: "media.\(targetNodeID).time") ?? "")
            ?? 0.0
          let nextTime = max(0.0, curTime + seekTimeSeconds)
          let timeStr = String(Float(nextTime))
          stateStore.setState(key: "media.\(targetNodeID).time", value: timeStr)
          stateStore.setState(key: "media.\(targetNodeID).currentTime", value: timeStr)
        case 10:
          stateStore.setState(key: "media.\(targetNodeID).fullscreen", value: "true")
        case 11:
          stateStore.setState(key: "media.\(targetNodeID).fullscreen", value: "false")
        case 12:
          let curFs = stateStore.getState(key: "media.\(targetNodeID).fullscreen") == "true"
          stateStore.setState(
            key: "media.\(targetNodeID).fullscreen", value: (!curFs) ? "true" : "false")
        default:
          break
        }
        MediaRegistry.shared.dispatch(
          targetId: targetNodeID,
          command: mediaCmdStr,
          seekTimeSeconds: seekTimeSeconds,
          muted: muted,
          volume: volume,
          playbackRate: playbackRate
        )
      }
    }

  case 13:  // COMMAND_TYPE_DIALOG
    if case .dialogParams(let params)? = cmd.payload {
      let targetNodeId = params.targetNodeID
      let isOpen = params.open
      let isModal = params.modal
      let targetStateKey = params.targetStateKey
      let targetBinding = params.targetBinding
      let dialogTypeRaw = params.dialogType.rawValue
      let resolvedMessage = evalExpr(params.messageExpr, params.message)
      let resolvedTitle = evalExpr(params.titleExpr, params.title)
      if targetNodeId.isEmpty && !isOpen {
        if params.presentation != 0 {
          OpenDialogStack.shared.closeTopMost(
            stateStore: stateStore,
            presentation: params.presentation,
            trust: trust
          )
          return
        }
        if !params.hasDialogType && resolvedMessage.isEmpty && resolvedTitle.isEmpty {
          return
        }
      }
      if dialogTypeRaw == 2 || (!params.hasDialogType && !targetNodeId.isEmpty) {
        if !targetNodeId.isEmpty {
          if isOpen {
            OpenDialogStack.shared.onOpen(
              nodeId: targetNodeId,
              presentation: params.presentation,
              stateKey: targetStateKey,
              bindingKey: targetBinding
            )
          } else {
            OpenDialogStack.shared.dismiss(nodeId: targetNodeId)
          }
          let openStr = isOpen ? "true" : "false"
          let modalStr = isModal ? "true" : "false"
          stateStore.setState(key: "modal.\(targetNodeId).open", value: openStr)
          stateStore.setState(key: "dialog.\(targetNodeId).open", value: openStr)
          writeGatedState(
            key: "\(targetNodeId)_visible",
            value: openStr,
            source: .layoutCommand,
            stateStore: stateStore,
            trust: trust
          )
          stateStore.setState(key: "dialog.\(targetNodeId).modal", value: modalStr)
        }
        if !targetStateKey.isEmpty {
          writeGatedState(
            key: targetStateKey,
            value: isOpen ? "true" : "false",
            source: .layoutCommand,
            stateStore: stateStore,
            trust: trust
          )
        }
        if !targetBinding.isEmpty {
          writeGatedState(
            key: targetBinding,
            value: isOpen ? "true" : "false",
            source: .layoutCommand,
            stateStore: stateStore,
            trust: trust
          )
        }
        return
      }
      if targetNodeId.isEmpty && !params.hasDialogType && resolvedMessage.isEmpty
        && resolvedTitle.isEmpty
      {
        return
      }
      let isConfirm = (dialogTypeRaw == 1)
      let title = resolvedTitle.isEmpty ? (isConfirm ? "Confirm" : "Alert") : resolvedTitle
      let message = resolvedMessage
      if !trust.isTrusted {
        // In-canvas notice, never a system modal; `targetStateKey` / `targetBinding` are
        // deliberately left untouched (an untrusted confirm cannot answer "OK").
        presentUntrustedDialogNotice(title: title, message: message, isConfirm: isConfirm)
        return
      }
      // The result key is written first, then the button's command list runs one level deeper,
      // so the list sees the answer and counts toward the depth cap like any nested list.
      let answer = { (confirmed: Bool) in
        if isConfirm {
          let value = confirmed ? "true" : "false"
          if !targetStateKey.isEmpty {
            writeGatedState(
              key: targetStateKey,
              value: value,
              source: .layoutCommand,
              stateStore: stateStore,
              trust: trust
            )
          }
          if !targetBinding.isEmpty {
            writeGatedState(
              key: targetBinding,
              value: value,
              source: .layoutCommand,
              stateStore: stateStore,
              trust: trust
            )
          }
        }
        for sub in confirmed ? params.onConfirm : params.onCancel {
          handleProtoCommand(
            sub,
            stateStore: stateStore,
            navigationListener: navigationListener,
            layoutCache: layoutCache,
            namespace: namespace,
            trust: trust,
            depth: depth + 1,
            scheduler: scheduler,
            rowScope: rowScope
          )
        }
      }
      let confirmLabel = params.confirmLabel.isEmpty ? "OK" : params.confirmLabel
      let cancelLabel = params.cancelLabel.isEmpty ? "Cancel" : params.cancelLabel
      DispatchQueue.main.async {
        #if canImport(UIKit)
          let alertController = UIAlertController(
            title: title, message: message, preferredStyle: .alert)
          if isConfirm {
            alertController.addAction(
              UIAlertAction(title: cancelLabel, style: .cancel) { _ in answer(false) })
          }
          alertController.addAction(
            UIAlertAction(title: confirmLabel, style: .default) { _ in answer(true) })
          CanvasPresenter.present(alertController)
        #elseif canImport(AppKit)
          let alert = NSAlert()
          alert.messageText = title
          alert.informativeText = message
          alert.addButton(withTitle: confirmLabel)
          if isConfirm {
            alert.addButton(withTitle: cancelLabel)
          }
          if let window = NSApplication.shared.keyWindow ?? NSApplication.shared.windows.first {
            alert.beginSheetModal(for: window) { response in
              answer(response == .alertFirstButtonReturn)
            }
          } else {
            let response = alert.runModal()
            answer(response == .alertFirstButtonReturn)
          }
        #endif
      }
    }

  case 14:  // COMMAND_TYPE_TOGGLE_CLASS
    if case .toggleClassParams(let params)? = cmd.payload {
      let targetNodeID = evalTargetId(params.targetNodeIdExpr, params.targetNodeID)
      let className = evalExpr(params.classNameExpr, params.className)
      if !targetNodeID.isEmpty && !className.isEmpty {
        let key = "class.\(targetNodeID).\(className)"
        let next: Bool
        if params.hasToggle {
          next = params.toggle
        } else {
          let current = stateStore.getState(key: key) == "true"
          next = !current
        }
        // The core observes `class.<id>.<cls>` and switches the node to the linker-resolved
        // style for its new class list.
        stateStore.setState(key: key, value: next ? "true" : "false")
      }
    }

  case 15:  // COMMAND_TYPE_SET_METADATA
    if case .setMetadataParams(let params)? = cmd.payload {
      let title = evalExpr(params.titleExpr, params.title)
      stateStore.setState(key: "sys.screen_title", value: title)
      // The host's window title belongs to the host: an embedded MCP App guest never sets it (on
      // the web its iframe cannot), nor does an untrusted route of the host app. An origin
      // session's app owns its own screen.
      let ownsHostTitle =
        !McpAppGuestRegistry.shared.isGuest(stateStore)
        && (trust.isTrusted || trust.sessionOrigin != nil)
      if ownsHostTitle {
        navigationListener?.onTitleChanged(title: title)
        applyWindowMetadataTitle(title)
      }
    }

  case 16:  // COMMAND_TYPE_HAPTIC
    if case .hapticParams(let params)? = cmd.payload {
      let patternRaw = params.pattern.rawValue
      let intensity = params.intensity
      let durationMs = Int(params.durationMs)
      // The pattern played, whether or not the device has a haptic engine: the same
      // `sys.haptic.last_type` spellings as Android and web (STATE_SEMANTICS.md §24).
      stateStore.setState(key: "sys.haptic.last_type", value: hapticTypeName(Int(patternRaw)))
      DispatchQueue.main.async {
        if durationMs > 0 {
          triggerContinuousHaptic(durationMs: durationMs, intensity: Double(intensity))
          return
        }
        #if canImport(UIKit)
          switch patternRaw {
          case 0:  // HAPTIC_PATTERN_SELECTION
            let generator = UISelectionFeedbackGenerator()
            generator.prepare()
            generator.selectionChanged()
          case 1:  // HAPTIC_PATTERN_IMPACT_LIGHT
            let generator = UIImpactFeedbackGenerator(style: .light)
            generator.prepare()
            generator.impactOccurred()
          case 2:  // HAPTIC_PATTERN_IMPACT_MEDIUM
            let generator = UIImpactFeedbackGenerator(style: .medium)
            generator.prepare()
            generator.impactOccurred()
          case 3:  // HAPTIC_PATTERN_IMPACT_HEAVY
            let generator = UIImpactFeedbackGenerator(style: .heavy)
            generator.prepare()
            generator.impactOccurred()
          case 4:  // HAPTIC_PATTERN_NOTIFICATION_SUCCESS
            let generator = UINotificationFeedbackGenerator()
            generator.prepare()
            generator.notificationOccurred(.success)
          case 5:  // HAPTIC_PATTERN_NOTIFICATION_WARNING
            let generator = UINotificationFeedbackGenerator()
            generator.prepare()
            generator.notificationOccurred(.warning)
          case 6:  // HAPTIC_PATTERN_NOTIFICATION_ERROR
            let generator = UINotificationFeedbackGenerator()
            generator.prepare()
            generator.notificationOccurred(.error)
          case 7:  // HAPTIC_PATTERN_CUSTOM
            triggerContinuousHaptic(durationMs: durationMs, intensity: Double(intensity))
          default:
            let generator = UIImpactFeedbackGenerator(style: .medium)
            generator.prepare()
            generator.impactOccurred()
          }
        #elseif canImport(AppKit)
          switch patternRaw {
          case 0:  // HAPTIC_PATTERN_SELECTION
            NSHapticFeedbackManager.defaultPerformer.perform(.alignment, performanceTime: .default)
          case 7:  // HAPTIC_PATTERN_CUSTOM
            triggerContinuousHaptic(durationMs: durationMs, intensity: Double(intensity))
          default:
            NSHapticFeedbackManager.defaultPerformer.perform(.generic, performanceTime: .default)
          }
        #endif
      }
    }

  case 17:  // COMMAND_TYPE_CLIPBOARD
    // Same policy as the `clipboard` script plugin (`untrustedRouteDenial`) and Android: an
    // untrusted route may never read the pasteboard (it would see what other apps copied) and may
    // write it only right after a user gesture (`UserActivation`), as browsers require.
    if case .clipboardParams(let params)? = cmd.payload {
      let runList: @Sendable ([ClientCommand]) -> Void = { cmds in
        for sub in cmds {
          handleProtoCommand(
            sub,
            stateStore: stateStore,
            navigationListener: navigationListener,
            layoutCache: layoutCache,
            namespace: namespace,
            trust: trust,
            depth: depth + 1,
            scheduler: scheduler,
            rowScope: rowScope,
            telemetry: telemetry
          )
        }
      }
      let isRead = (params.action.rawValue == 0)
      // The text a write puts on the pasteboard, evaluated once, before the policy check: an
      // untrusted route may write at most `maxClipboardSize` UTF-16 code units (JS
      // `string.length`), and a longer write is refused whole, never truncated
      // (STATE_SEMANTICS.md §6).
      let textToCopy = isRead ? "" : evalExpr(params.textExpr, params.text)
      let refusal: String? = {
        if trust.isTrusted && !McpAppGuestRegistry.shared.isGuest(stateStore) { return nil }
        if isRead { return "clipboard.readText is blocked on untrusted route" }
        if !UserActivation.shared.isActive(for: stateStore) {
          return "clipboard.writeText on an untrusted route needs a user gesture"
        }
        if textToCopy.utf16.count > SecurityConstants.maxClipboardSize {
          return "clipboard.writeText on an untrusted route is limited to 10000 characters"
        }
        return nil
      }()
      if let message = refusal {
        RuntimeEnv.shared.logger.warning(
          "[SecurityError] \(message, privacy: .public)")
        // The refusal is the promise's rejection: an awaited call's `catch` runs (`on_error`), as
        // on Android and web.
        onMainActor {
          if !params.errorStateKey.isEmpty {
            writeGatedState(
              key: params.errorStateKey, value: message, source: .layoutCommand,
              stateStore: stateStore, trust: trust)
          }
          runList(params.onError)
        }
      } else if isRead {
        // A session's app asks the user first (`withCapabilityConsent`).
        withCapabilityConsent(
          Capability.clipboardRead, trust: trust,
          denied: {
            onMainActor {
              if !params.errorStateKey.isEmpty {
                stateStore.setState(key: params.errorStateKey, value: "PermissionDenied")
              }
              runList(params.onError)
            }
          }
        ) {
          onMainActor {
            let pasteText = commandPasteboard().string ?? ""
            if !params.targetStateKey.isEmpty {
              stateStore.setState(key: params.targetStateKey, value: pasteText)
            }
            if !params.targetBinding.isEmpty {
              stateStore.setState(key: params.targetBinding, value: pasteText)
            }
            runList(params.onSuccess)
          }
        }
      } else {
        onMainActor {
          commandPasteboard().string = textToCopy
          RuntimeEnv.shared.logger.notice(
            "Copied to clipboard: \(textToCopy, privacy: .public)")
          runList(params.onSuccess)
        }
      }
    }

  case 18:  // COMMAND_TYPE_SHARE
    // The share sheet hands content to arbitrary apps: an untrusted route or MCP App guest may open
    // it only for a user gesture, and opening it uses the gesture up (`UserActivation`).
    if case .shareParams(let params)? = cmd.payload {
      if (!trust.isTrusted || McpAppGuestRegistry.shared.isGuest(stateStore))
        && !UserActivation.shared.consume(for: stateStore)
      {
        RuntimeEnv.shared.logger.warning(
          "[SecurityError] share on an untrusted route needs a user gesture")
      } else {
        let title = evalExpr(params.titleExpr, params.title)
        let text = evalExpr(params.textExpr, params.text)
        let urlStr = evalExpr(params.urlExpr, params.url)
        let dialogTitle = evalExpr(params.dialogTitleExpr, params.dialogTitle)
        if !params.files.isEmpty || !params.blobID.isEmpty {
          var specs = params.files.map { f in
            ResolvedShareFileSpec(
              filename: evalExpr(f.filenameExpr, f.filename),
              mimeType: evalExpr(f.mimeTypeExpr, f.mimeType),
              dataBytes: f.data,
              dataString: f.dataExpr != nil ? evalExpr(f.dataExpr, "") : "",
              url: evalExpr(f.urlExpr, f.url)
            )
          }
          if !params.blobID.isEmpty {
            specs.append(
              ResolvedShareFileSpec(
                filename: "", mimeType: "", dataBytes: Data(), dataString: "", url: "",
                blobID: params.blobID))
          }
          dispatchShareFiles(
            title: title,
            text: text,
            urlStr: urlStr,
            dialogTitle: dialogTitle,
            specs: specs,
            trust: trust,
            stateStore: stateStore
          )
        } else {
          var items: [Any] = []
          if !title.isEmpty && text.isEmpty { items.append(title) }
          if !text.isEmpty { items.append(text) }
          if let url = validatedShareWebURL(urlStr) { items.append(url) }
          if !items.isEmpty {
            CanvasPresenter.presentShareSheet(
              items: items, subject: title, dialogTitle: dialogTitle)
          }
        }
      }
    }

  case 19:  // COMMAND_TYPE_CAMERA
    if case .cameraParams(let params)? = cmd.payload {
      if !trust.isTrusted || McpAppGuestRegistry.shared.isGuest(stateStore) {
        RuntimeEnv.shared.logger.warning(
          "[SecurityError] camera action is blocked on untrusted route")
      } else {
        let actionStr: String
        switch params.action.rawValue {
        case 0: actionStr = "scan_qr"
        case 1: actionStr = "capture_photo"
        case 2: actionStr = "pick_image"
        case 3: actionStr = "request_permission"
        default: actionStr = "scan_qr"
        }
        let facingStr: String
        switch params.facing.rawValue {
        case 1: facingStr = "back"
        case 2: facingStr = "front"
        default: facingStr = "default"
        }
        // The same `sys.camera.*` keys on every platform.
        stateStore.setState(key: "sys.camera.action", value: actionStr)
        stateStore.setState(key: "sys.camera.facing", value: facingStr)
        stateStore.setState(key: "sys.camera.quality", value: String(params.quality))
        stateStore.setState(
          key: "sys.camera.allow_editing", value: params.allowEditing ? "true" : "false")
        let cameraOpts = CameraOptions(
          facing: facingStr, quality: params.quality, allowEditing: params.allowEditing)
        // The continuation lists run after the result or the error is written, one level deeper
        // (STATE_SEMANTICS.md §19).
        let runList: @Sendable ([ClientCommand]) -> Void = { cmds in
          for sub in cmds {
            handleProtoCommand(
              sub,
              stateStore: stateStore,
              navigationListener: navigationListener,
              layoutCache: layoutCache,
              namespace: namespace,
              trust: trust,
              depth: depth + 1,
              scheduler: scheduler,
              rowScope: rowScope
            )
          }
        }
        // Exactly one outcome per command, even from an adapter that calls back twice.
        let settled = CameraSettledFlag()
        let onResult: (CameraResult) -> Void = { result in
          guard settled.claim() else { return }
          switch result {
          case .success(let val):
            if !params.targetStateKey.isEmpty {
              stateStore.setState(key: params.targetStateKey, value: val)
            }
            if !params.targetBinding.isEmpty {
              stateStore.setState(key: params.targetBinding, value: val)
            }
            runList(params.onSuccess)
          case .failure(let message):
            if !params.errorStateKey.isEmpty {
              stateStore.setState(key: params.errorStateKey, value: message)
            }
            runList(params.onError)
          }
        }
        // A session's app asks the user first (`withCapabilityConsent`); a refusal is the same
        // outcome as the system's.
        withCapabilityConsent(
          Capability.camera, trust: trust,
          denied: { onResult(.failure(CameraResult.permissionDenied)) }
        ) {
          if actionStr == "request_permission" {
            DeviceHardware.shared.requestPermission { granted in
              onResult(granted ? .success("granted") : .failure(CameraResult.permissionDenied))
            }
          } else {
            DeviceHardware.shared.cameraRequest(
              action: actionStr, options: cameraOpts, completion: onResult)
          }
        }
      }
    }

  case 20:  // COMMAND_TYPE_SERIALIZE_FORM
    if case .serializeFormParams(let params)? = cmd.payload {
      // The command carries no viewport. The canvas rendering `stateStore` published its
      // viewport in `ViewportRegistry`; without one (a store no canvas renders) only the
      // registered fields are collected.
      let viewportState = ViewportRegistry.shared.viewportState(for: stateStore)
      let vp = viewportState?.getRawPointerOrZero() ?? 0
      let jsonStr = formDataJson(
        collectFormData(
          formNodeId: params.formNodeID, vp: vp, stateStore: stateStore, trust: trust))
      withExtendedLifetime(viewportState) {}
      // `target_binding` defaults to `$form` (layout.proto), as on web and Android;
      // `target_state_key` is an additional copy. Both are layout-authored keys and are gated as
      // such.
      let bindingKey = params.targetBinding.isEmpty ? "$form" : params.targetBinding
      writeGatedState(
        key: bindingKey, value: jsonStr, source: .layoutCommand, stateStore: stateStore,
        trust: trust)
      if !params.targetStateKey.isEmpty {
        writeGatedState(
          key: params.targetStateKey, value: jsonStr, source: .layoutCommand,
          stateStore: stateStore, trust: trust)
      }
    }

  case 21:  // COMMAND_TYPE_BATCH
    if case .batchParams(let params)? = cmd.payload {
      stateStore.beginBatch()
      defer { stateStore.commitBatch() }
      let maxBatch =
        trust.isTrusted
        ? SecurityConstants.maxActionBatchTrusted : SecurityConstants.maxActionBatchUntrusted
      for sub in params.commands.prefix(maxBatch) {
        handleProtoCommand(
          sub,
          stateStore: stateStore,
          navigationListener: navigationListener,
          layoutCache: layoutCache,
          namespace: namespace,
          trust: trust,
          depth: depth + 1,
          scheduler: scheduler,
          rowScope: rowScope,
          telemetry: telemetry
        )
      }
    }

  case 26:  // COMMAND_TYPE_SET_TIMER
    if case .setTimerParams(let params)? = cmd.payload {
      let id = params.hasTimerIDExpr ? evalExpr(params.timerIDExpr, "") : params.timerID
      let rawInterval: Int = {
        if params.hasIntervalMsExpr {
          let s = evalExpr(params.intervalMsExpr, "0")
          return Double(s).flatMap { $0.isFinite ? Int($0) : nil } ?? 0
        }
        return Int(params.intervalMs)
      }()
      let minDelay = trust.isTrusted ? 0 : SecurityConstants.minDelayMsUntrusted
      let maxDelay =
        trust.isTrusted
        ? SecurityConstants.maxSleepMsTrusted : SecurityConstants.maxSleepMsUntrusted
      // A repeating timer waits at least 4 ms, as browsers clamp `setInterval(fn, 0)`.
      let interval = max(min(max(rawInterval, minDelay), maxDelay), params.repeat ? 4 : 0)
      let maxBatch =
        trust.isTrusted
        ? SecurityConstants.maxActionBatchTrusted : SecurityConstants.maxActionBatchUntrusted
      let runs = Array(params.commands.prefix(maxBatch))
      scheduler.startCommandTimer(id: id, intervalMs: interval, repeats: params.repeat) {
        for sub in runs {
          handleProtoCommand(
            sub,
            stateStore: stateStore,
            navigationListener: navigationListener,
            layoutCache: layoutCache,
            namespace: namespace,
            trust: trust,
            depth: depth + 1,
            scheduler: scheduler,
            rowScope: rowScope,
            telemetry: telemetry
          )
        }
      }
    }

  case 27:  // COMMAND_TYPE_CANCEL_TIMER
    if case .cancelTimerParams(let params)? = cmd.payload {
      let id = params.hasTimerIDExpr ? evalExpr(params.timerIDExpr, "") : params.timerID
      scheduler.cancelCommandTimer(id: id)
    }

  case 29:  // COMMAND_TYPE_LET
    if case .letParams(let params)? = cmd.payload {
      // STATE_SEMANTICS.md §18.1: each binding sees the ones before it; a value that does not
      // evaluate binds null.
      let engine = getOrCreateAotEngine(for: stateStore)
      var scoped = rowScope
      for b in params.bindings {
        let ast = b.hasValueExpr ? ((try? b.valueExpr.serializedData()) ?? Data()) : Data()
        scoped = engine.rowScopeWith(rowScope: scoped, name: b.name, astBytes: ast)
      }
      for sub in params.commands {
        handleProtoCommand(
          sub,
          stateStore: stateStore,
          navigationListener: navigationListener,
          layoutCache: layoutCache,
          namespace: namespace,
          trust: trust,
          depth: depth + 1,
          scheduler: scheduler,
          rowScope: scoped,
          telemetry: telemetry
        )
      }
    }

  case 28:  // COMMAND_TYPE_FOR_EACH
    if case .forEachParams(let params)? = cmd.payload, params.hasListExpr,
      let listAst = try? params.listExpr.serializedData()
    {
      // STATE_SEMANTICS.md §18.1: at most 256 elements, in one batch.
      let engine = getOrCreateAotEngine(for: stateStore)
      let rows = engine.forEachRowScopes(
        rowScope: rowScope, listAst: listAst, itemBinding: params.itemBinding,
        indexBinding: params.indexBinding)
      stateStore.beginBatch()
      defer { stateStore.commitBatch() }
      for row in rows {
        for sub in params.commands {
          handleProtoCommand(
            sub,
            stateStore: stateStore,
            navigationListener: navigationListener,
            layoutCache: layoutCache,
            namespace: namespace,
            trust: trust,
            depth: depth + 1,
            scheduler: scheduler,
            rowScope: row,
            telemetry: telemetry
          )
        }
      }
    }

  case 25:  // COMMAND_TYPE_CONDITIONAL
    if case .conditionalParams(let params)? = cmd.payload {
      // STATE_SEMANTICS.md §18: the condition is evaluated exactly once; only boolean `true`
      // (rendered "true") selects the then branch. A missing condition or an evaluation
      // failure falls through to the else branch (fail closed).
      var takeThen = false
      if params.hasCondition, let exprData = try? params.condition.serializedData() {
        let engine = getOrCreateAotEngine(for: stateStore)
        takeThen = engine.evaluateAst(astBytes: exprData, rowScope: rowScope) == "true"
      }
      let branch = takeThen ? params.thenCommands : params.elseCommands
      let maxBatch =
        trust.isTrusted
        ? SecurityConstants.maxActionBatchTrusted : SecurityConstants.maxActionBatchUntrusted
      for sub in branch.prefix(maxBatch) {
        handleProtoCommand(
          sub,
          stateStore: stateStore,
          navigationListener: navigationListener,
          layoutCache: layoutCache,
          namespace: namespace,
          trust: trust,
          depth: depth + 1,
          scheduler: scheduler,
          rowScope: rowScope,
          telemetry: telemetry
        )
      }
    }

  case 22:  // COMMAND_TYPE_SET_LOCALE
    if case .setLocaleParams(let params)? = cmd.payload {
      var rawTag = params.locale
      if params.hasLocaleExpr, let exprData = try? params.localeExpr.serializedData() {
        let engine = getOrCreateAotEngine(for: stateStore)
        let evaluated = engine.evaluateAst(astBytes: exprData, rowScope: rowScope)
        // As on Android: an expression that resolves to nothing (empty, or an absent value,
        // which coerces to "null") is not a request to reset to the system locale or to switch
        // to a language named "null"; a reset is the literal `locale: ""`.
        let evaluatedTrimmed = evaluated.trimmingCharacters(in: .whitespacesAndNewlines)
        if evaluatedTrimmed.isEmpty || evaluatedTrimmed == "null" { return }
        rawTag = evaluated
      }
      let trimmed = rawTag.trimmingCharacters(in: .whitespacesAndNewlines)
      if !trimmed.isEmpty && !isValidBcp47LanguageTag(trimmed) {
        return
      }
      let isMcpGuest = McpAppGuestRegistry.shared.isGuest(stateStore)
      if !isMcpGuest {
        setSavedAppLocale(trimmed)
      }
      // Published right away, as Android does, so bindings on `sys.locale` / `sys.dir` switch
      // before the route reloads: the saved tag, or the device's locale after a reset.
      let effectiveTag: String = {
        if !trimmed.isEmpty { return canonicalBcp47LanguageTag(trimmed) }
        let device = stateStore.getState(key: "sys.deviceLocale") ?? ""
        return device.isEmpty ? resolveDeviceLocaleTag() : device
      }()
      if !effectiveTag.isEmpty {
        let isRtl = Locale(identifier: effectiveTag).language.characterDirection == .rightToLeft
        stateStore.beginBatch()
        stateStore.setState(key: "sys.locale", value: effectiveTag)
        stateStore.setState(key: "sys.dir", value: isRtl ? "rtl" : "ltr")
        stateStore.commitBatch()
      }
      if isMcpGuest { return }
      if trust.sessionOrigin == nil {
        ResourceCacheManager.shared.clear()
      }
      getOrCreateAotEngine(for: stateStore).refreshViewport()
      wakeCanvasDrain()
      let currentRoute =
        [
          trust.currentRoute,
          RouterRegistry.shared.router(for: stateStore).currentRoute ?? "",
          stateStore.getState(key: "sys.current_route") ?? "",
          stateStore.getState(key: "sys.route") ?? "",
        ]
        .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
        .first { !$0.isEmpty } ?? ""
      if !currentRoute.isEmpty {
        navigationListener?.onNavigate(url: currentRoute, replace: true)
      }
    }

  case 23:  // COMMAND_TYPE_PATCH_ENTITIES
    if case .patchEntitiesParams(let params)? = cmd.payload, !params.rawBytes.isEmpty {
      _ = stateStore.applyEntityPatches(paramsBytes: params.rawBytes, isTrusted: trust.isTrusted)
      wakeCanvasDrain()
    }

  case 24:  // COMMAND_TYPE_INVOKE_HOST_FUNCTION
    if case .invokeHostFunctionParams(let params)? = cmd.payload, !params.functionID.isEmpty {
      if let guestHandle = McpAppGuestRegistry.shared.handle(for: stateStore) {
        guard params.functionID == "callTool" else {
          RuntimeEnv.shared.logger.warning(
            "INVOKE_HOST_FUNCTION: refused inside MCP App guest (\(params.functionID, privacy: .public))"
          )
          break
        }
        let engine = getOrCreateAotEngine(for: stateStore)
        var args: [String: String] = [:]
        for (key, expr) in params.args {
          args[key] =
            expr.rawBytes.isEmpty
            ? "" : engine.evaluateAst(astBytes: expr.rawBytes, rowScope: rowScope)
        }
        let toolName = args["name"]?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        let argumentsRaw = args["arguments"] ?? "{}"
        if !toolName.isEmpty {
          guestHandle.onToolCall(toolName, argumentsRaw)
        }
        break
      }
      // A session screen belongs to an app from another origin, opened in a developer host.
      // The host's functions run with the host's privileges, and `allowUntrusted` only covers
      // this app's own untrusted routes, so a session never reaches them.
      guard trust.sessionOrigin == nil else {
        RuntimeEnv.shared.logger.warning(
          "INVOKE_HOST_FUNCTION: refused, host functions are not callable from a session")
        break
      }
      let engine = getOrCreateAotEngine(for: stateStore)
      var args: [String: String] = [:]
      for (key, expr) in params.args {
        args[key] =
          expr.rawBytes.isEmpty
          ? "" : engine.evaluateAst(astBytes: expr.rawBytes, rowScope: rowScope)
      }
      // A typed payload gets the args that name its fields written in, so the handler reads one
      // final message; it still receives every arg.
      var payload = params.payload
      if !params.payloadType.isEmpty, !args.isEmpty,
        let patched = aetherPatchHostPayload(
          payloadType: params.payloadType, payload: params.payload,
          args: args.map { StateChange(key: $0.key, value: $0.value) })
      {
        payload = patched
      }
      guard trust.isTrusted || !params.functionID.hasPrefix("aether.") else {
        RuntimeEnv.shared.logger.warning(
          "INVOKE_HOST_FUNCTION: reserved host function '\(params.functionID, privacy: .public)' is blocked on untrusted routes"
        )
        break
      }
      let call = HostFunctionCall(
        functionID: params.functionID, instanceID: params.instanceID, args: args,
        payload: payload, payloadType: params.payloadType,
        event: params.passEvent
          ? (InteractionEvent.extractFields(fromScope: rowScope) ?? Data()) : Data(),
        storeID: ObjectIdentifier(stateStore),
        stateStore: stateStore)
      switch HostFunctionRegistry.shared.resolve(params.functionID, isTrusted: trust.isTrusted) {
      case .unregistered:
        RuntimeEnv.shared.logger.warning(
          "INVOKE_HOST_FUNCTION: no host function registered for '\(params.functionID, privacy: .public)'"
        )
      case .denied:
        RuntimeEnv.shared.logger.warning(
          "INVOKE_HOST_FUNCTION: '\(params.functionID, privacy: .public)' is not callable from an untrusted route"
        )
      case .sync(let fn):
        if let delta = fn(call), !delta.isEmpty {
          _ = stateStore.applyStateDelta(bytes: delta)
          wakeCanvasDrain()
        }
      case .async(let fn):
        let functionID = params.functionID
        Task {
          do {
            let reply = try await fn(call)
            if let delta = reply.stateDelta, !delta.isEmpty {
              _ = stateStore.applyStateDelta(bytes: delta)
              wakeCanvasDrain()
            }
          } catch {
            RuntimeEnv.shared.logger.warning(
              "INVOKE_HOST_FUNCTION: '\(functionID, privacy: .public)' threw: \(error.localizedDescription, privacy: .public)"
            )
          }
        }
      }
    }

  case 30:  // COMMAND_TYPE_AUTH
    if case .authParams(let authParams)? = cmd.payload {
      guard trust.isTrusted, trust.sessionOrigin == nil,
        !McpAppGuestRegistry.shared.isGuest(stateStore)
      else {
        RuntimeEnv.shared.logger.warning("AUTH: refused on untrusted route or MCP App guest")
        break
      }
      let op = authParams.op
      let needsGesture = (op == .signIn || op == .switchAccount)
      let resolvedAccountID =
        authParams.hasAccountIdExpr
        ? evalExpr(authParams.accountIdExpr, authParams.accountID) : authParams.accountID
      let hint = authParams.loginHint
      func runAuthList(_ cmds: [ClientCommand], errorCode: String?) {
        let nextScope =
          if let errorCode {
            InteractionEvent([("error", .string(errorCode))]).merged(into: rowScope)
          } else {
            rowScope
          }
        for sub in cmds {
          handleProtoCommand(
            sub,
            stateStore: stateStore,
            navigationListener: navigationListener,
            layoutCache: layoutCache,
            namespace: namespace,
            trust: trust,
            depth: depth + 1,
            scheduler: scheduler,
            rowScope: nextScope,
            telemetry: telemetry
          )
        }
      }
      if needsGesture && !UserActivation.shared.consume(for: stateStore) {
        RuntimeEnv.shared.logger.warning(
          "AUTH: \(String(describing: op)) requires a user gesture")
        runAuthList(authParams.onError, errorCode: "user_activation_required")
        break
      }
      if !Auth.shared.hasProvider {
        RuntimeEnv.shared.logger.debug(
          "AUTH (\(String(describing: op))): no CredentialProvider registered"
        )
        runAuthList(authParams.onError, errorCode: "unavailable")
        break
      }
      Task { @MainActor in
        let authError = await Auth.shared.executeAuthCommand(
          op: op,
          accountId: resolvedAccountID,
          loginHint: hint,
          stateStore: stateStore,
          layoutCache: layoutCache
        )
        if let authError {
          runAuthList(authParams.onError, errorCode: authError)
        } else {
          runAuthList(authParams.onSuccess, errorCode: nil)
        }
        wakeCanvasDrain()
      }
    }

  case 31:  // COMMAND_TYPE_NOTIFICATIONS
    if case .notificationsParams(let notifParams)? = cmd.payload {
      guard trust.isTrusted, trust.sessionOrigin == nil,
        !McpAppGuestRegistry.shared.isGuest(stateStore)
      else {
        RuntimeEnv.shared.logger.warning(
          "NOTIFICATIONS: refused on untrusted route or MCP App guest")
        break
      }
      let op = notifParams.op
      func runNotificationsList(_ cmds: [ClientCommand], errorCode: String?) {
        let nextScope =
          if let errorCode {
            InteractionEvent([("error", .string(errorCode))]).merged(into: rowScope)
          } else {
            rowScope
          }
        for sub in cmds {
          handleProtoCommand(
            sub,
            stateStore: stateStore,
            navigationListener: navigationListener,
            layoutCache: layoutCache,
            namespace: namespace,
            trust: trust,
            depth: depth + 1,
            scheduler: scheduler,
            rowScope: nextScope,
            telemetry: telemetry
          )
        }
      }
      if op == .requestPermission && !UserActivation.shared.consume(for: stateStore) {
        RuntimeEnv.shared.logger.warning(
          "NOTIFICATIONS: requestPermission requires a user gesture")
        runNotificationsList(notifParams.onError, errorCode: "user_activation_required")
        break
      }
      guard let handler = NotificationsCommandBridge.handler, handler.isAvailable() else {
        RuntimeEnv.shared.logger.debug(
          "NOTIFICATIONS (\(String(describing: op))): notifications runtime unavailable"
        )
        runNotificationsList(notifParams.onError, errorCode: "unavailable")
        break
      }
      Task { @MainActor in
        let notifError = await handler.execute(
          op,
          stateStore,
          layoutCache
        )
        if let notifError {
          runNotificationsList(notifParams.onError, errorCode: notifError)
        } else {
          runNotificationsList(notifParams.onSuccess, errorCode: nil)
        }
        wakeCanvasDrain()
      }
    }

  default:
    break
  }
}

/// Dispatch seam populated by `Notifications` when push notifications are configured.
public enum NotificationsCommandBridge {
  public struct Handler: Sendable {
    public let isAvailable: @Sendable () -> Bool
    public let execute:
      @Sendable @MainActor (
        ClientNotificationsParams.Op, StateStore, LayoutCache?
      ) async -> String?

    public init(
      isAvailable: @escaping @Sendable () -> Bool,
      execute:
        @escaping @Sendable @MainActor (
          ClientNotificationsParams.Op, StateStore, LayoutCache?
        ) async -> String?
    ) {
      self.isAvailable = isAvailable
      self.execute = execute
    }
  }

  private static let lock = NSLock()
  nonisolated(unsafe) private static var _handler: Handler? = Notifications.bridgeHandler

  public static var handler: Handler? {
    get {
      lock.lock()
      defer { lock.unlock() }
      return _handler
    }
    set {
      lock.lock()
      defer { lock.unlock() }
      _handler = newValue
    }
  }
}

/// The commands an `Action.commands_ref` names, resolved by the core against the screen's command
/// table (`UIScreen.command_table`, as amended by state deltas). A null, empty or unknown key names
/// nothing. `rowScope` is the action's `Action.row_scope`, so a ref inside a list row can read the
/// row's item.
func resolveCommandsRef(
  _ ref: ClientExpr, rowScope: Data, stateStore: StateStore
) -> [ClientCommand] {
  let engine = getOrCreateAotEngine(for: stateStore)
  let bytes = engine.resolveCommandsRef(astBytes: ref.rawBytes, rowScope: rowScope)
  guard !bytes.isEmpty else { return [] }
  var c = UpbBinaryCursor(bytes)
  let commands = c.list { ClientCommand(cursor: &$0) }
  return c.isMalformed ? [] : commands
}

public protocol NavigationListener: AnyObject, Sendable {
  func onNavigate(url: String, replace: Bool)
  func onNavigate(url: String, replace: Bool, transition: String?)
  /// Invoked when navigation is triggered, carrying the originating `telemetry` event (including VE
  /// ID, `trackingDescription` / `ved`, `parentElementId`, `siblingIndex`, and binary `payload`)
  /// when initiated by a UI element interaction.
  func onNavigate(url: String, replace: Bool, transition: String?, telemetry: TelemetryEvent?)
  func onPop()
  func onTitleChanged(title: String)
  /// Asked to open `url`, an absolute URL from another origin, in a session of its own. Only a
  /// developer host's policy (`"app_kind": "dev_host"`, `external_routes.trust: "per_origin"`)
  /// asks. Return `true` when the host takes it (it may still ask the user, or cancel); `false`
  /// sends it to the system browser. May be called off the main thread.
  func onOpenOrigin(url: String) -> Bool
}

extension NavigationListener {
  public func onNavigate(url: String, replace: Bool, transition: String?) {
    onNavigate(url: url, replace: replace)
  }

  public func onNavigate(
    url: String,
    replace: Bool,
    transition: String?,
    telemetry: TelemetryEvent?
  ) {
    onNavigate(url: url, replace: replace, transition: transition)
  }

  public func onPop() {
    onNavigate(url: "back", replace: false)
  }

  /// No sessions by default: the URL opens in the system browser.
  public func onOpenOrigin(url: String) -> Bool { false }
}

/// A one-shot flag for a camera command's completion: the first `claim()` wins.
private final class CameraSettledFlag: @unchecked Sendable {
  private let lock = NSLock()
  private var settled = false

  func claim() -> Bool {
    lock.lock()
    defer { lock.unlock() }
    if settled { return false }
    settled = true
    return true
  }
}
