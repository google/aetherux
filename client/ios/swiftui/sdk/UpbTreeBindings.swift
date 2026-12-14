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
import SwiftUI
import aether_client_core_shared

extension UpbNode {
  // MARK: - Direct Zero-Alloc Node Properties (Self-Sufficient UpbNode)

  @inline(__always)
  public func upb(vp: Int64) -> UpbNode {
    return self
  }

  public func protoData(vp: Int64) -> Data {
    guard isValid, vp != 0 else { return Data() }
    if PerfFlags.precomputedTreeAndAbi {
      return readArenaBytes(vp: vp) { buf, cap in
        c_upb_tree_node_proto_bytes(vp, handle, buf, cap)
      } ?? Data()
    }
    let needed = c_upb_tree_node_proto_bytes(vp, handle, nil, 0)
    guard needed > 0 else { return Data() }
    var data = Data(count: needed)
    let written = data.withUnsafeMutableBytes { rawBuf -> Int in
      guard let ptr = rawBuf.baseAddress?.assumingMemoryBound(to: UInt8.self) else { return 0 }
      return c_upb_tree_node_proto_bytes(vp, handle, ptr, needed)
    }
    // The tree can be swapped between the size query and the copy. A size
    // mismatch means the buffer holds either nothing or a different node's
    // bytes, and neither must be decoded.
    guard written == needed else { return Data() }
    return data
  }

  /// Runs `body` with the viewport pointer this handle was minted from, holding
  /// the viewport's retained owner for the duration so it cannot be released
  /// mid-read. `body` is skipped when the viewport is gone.
  @inline(__always)
  private func withResolvedViewport<T>(_ fallback: T, _ body: (Int64) -> T) -> T {
    if let ref = resolveTreeRef(handle: handle) {
      return withExtendedLifetime(ref) { body(ref.vp) }
    }
    let vp = resolveViewportPtr(handle: handle)
    return vp != 0 ? body(vp) : fallback
  }

  /// Stamp of the copy-on-write overlay arena behind this node (`c_upb_tree_node_edit_stamp`):
  /// changes whenever an update rewrites the node in place under the same handle, `0` while it
  /// still lives in the layout's own arena. Memos keyed by handle key by this too.
  @inline(__always)
  public func editStamp(vp: Int64) -> UInt64 {
    return vp != 0 ? c_upb_tree_node_edit_stamp(vp, handle) : 0
  }

  /// `editStamp(vp:)` for callers without the viewport pointer.
  public var editStamp: UInt64 {
    return withResolvedViewport(0) { editStamp(vp: $0) }
  }

  public var protoBytes: Data {
    return withResolvedViewport(Data()) { protoData(vp: $0) }
  }

  public var id: String {
    return withResolvedViewport("") { id(vp: $0) }
  }

  public var nodeType: ClientNodeType {
    return withResolvedViewport(.box) { nodeType(vp: $0) }
  }

  /// `nodeType`, for callers that already hold the viewport pointer.
  @inline(__always)
  public func nodeType(vp: Int64) -> ClientNodeType {
    return ClientNodeType.fromProtoType(type(vp: vp))
  }

  public var children: [UpbNode] {
    return withResolvedViewport([]) { vp in children(vp: vp) }
  }

  /// Trigger -\> `script_payload`, for every action authored on this node.
  ///
  /// Served entirely from the typed arena accessors: two string reads per
  /// action and no proto parse. Structured `commands`, `debounce_ms` and
  /// `throttle_ms` are not represented here at all; they are dispatched typed
  /// through ``protoAction(forTrigger:vp:)`` / `handleProtoAction`, which every
  /// call site consults first. This map is only the legacy script fallback for
  /// a trigger that has no typed `Action`, so an action that carries commands
  /// contributes just its (usually empty) `script_payload`.
  ///
  /// This used to fall back to parsing the whole `UINode` and JSON-encoding the
  /// commands for the script interpreter; that interpreter is gone, so the JSON
  /// route with it.
  ///
  /// Render paths that want one trigger use ``actionScriptPayload(forTrigger:vp:)``,
  /// which does not build this dictionary.
  public var actions: [String: String] {
    return withResolvedViewport([:]) { vp in protoActions(vp: vp) }
  }

  /// `actions`, for callers that already hold the viewport pointer.
  public func protoActions(vp: Int64) -> [String: String] {
    guard isValid, vp != 0, (renderFlags(vp: vp) & RENDER_FLAG_HAS_ACTIONS) != 0 else {
      return [:]
    }
    return UpbProtoActionsCache.getOrCompute(handle: handle, stamp: editStamp(vp: vp)) {
      let count = actionsCount(vp: vp)
      guard count > 0 else { return [:] }
      var map: [String: String] = [:]
      map.reserveCapacity(Int(count))
      for i in 0..<count {
        map[actionsTrigger(vp: vp, i)] = actionsScriptPayload(vp: vp, i)
      }
      return map
    }
  }

  /// Whether any action authored on this node names a trigger in `triggers`.
  ///
  /// Inspects only the C-ABI `actionsTrigger` string slices without serializing or decoding
  /// `Action` protobufs, so render passes can gate tap handlers without paying protobuf
  /// deserialization on mount.
  public func hasAction(forTriggers triggers: [String], vp: Int64) -> Bool {
    guard vp != 0, (renderFlags(vp: vp) & RENDER_FLAG_HAS_ACTIONS) != 0 else { return false }
    let count = actionsCount(vp: vp)
    guard count > 0 else { return false }
    for i in 0..<count {
      if triggers.contains(actionsTrigger(vp: vp, i)) {
        return true
      }
    }
    return false
  }

  /// The legacy `script_payload` of the action authored for `trigger`, or nil when
  /// no action on this node names that trigger. The last action wins when several
  /// do, as it does in `protoActions`.
  ///
  /// `actions[trigger]` without the dictionary: a node with no actions costs one
  /// count read, and one with actions costs one trigger read per action and a
  /// single payload read. `renderUpbNodeContent` used to build the whole map
  /// twice per node for `onTap` and `onPress` and throw both away.
  public func actionScriptPayload(forTrigger trigger: String, vp: Int64) -> String? {
    guard vp != 0, (renderFlags(vp: vp) & RENDER_FLAG_HAS_ACTIONS) != 0 else { return nil }
    let count = actionsCount(vp: vp)
    guard count > 0 else { return nil }
    var i = count - 1
    while i >= 0 {
      if actionsTrigger(vp: vp, i) == trigger { return actionsScriptPayload(vp: vp, i) }
      i -= 1
    }
    return nil
  }

  /// This node's `svg_element` and each child's, as the static SVG renderer reads them.
  ///
  /// A fresh decode on every call, not a cache: the tree behind a handle can be swapped at any
  /// time. The node's bytes are parsed in the core (`ProtoCursorKind.svgScene`), so the SDK links
  /// no protobuf runtime. Nil when the node has no proto bytes or they do not parse.
  public func svgScene(vp: Int64) -> ClientSvgScene? {
    let bytes = protoData(vp: vp)
    guard !bytes.isEmpty else { return nil }
    return try? ClientSvgScene(nodeBytes: bytes)
  }

  /// Finds the typed `ClientAction` for a trigger (e.g. "onTap", "onAppear").
  ///
  /// Matches on the trigger alone, like Android's `UpbNode.findProtoAction`. It deliberately does
  /// **not** require `!commands.isEmpty`: a handler that only partially lowers is emitted by the
  /// compiler as `script_payload` with an empty command list, and such an Action must still be
  /// dispatched through the proto path.
  ///
  /// While this gate required commands, a script-only Action returned `nil` here and the call site
  /// silently fell back to the JSON route (`UpbNode.actions`). Script-only handlers therefore only
  /// appeared to work on iOS because the proto->JSON round trip was carrying them. Phase 2d removes
  /// that round trip, so keeping the old gate would have made every script-only handler on iOS stop
  /// firing with no diagnostic -- `nil` is indistinguishable from "no handler for this trigger".
  public func protoAction(forTrigger trigger: String, vp: Int64) -> ClientAction? {
    return typedActions(vp: vp).first(where: { $0.trigger == trigger })
  }

  /// Every typed `Action` authored on this node, in declaration order.
  ///
  /// Each action is decoded on its own from ``actionBytes(vp:index:)`` and the list is memoised
  /// by generation-tagged handle and edit stamp (``UpbHandleMemo``), so a node rewritten in place
  /// re-reads its actions, and a body that asks for `onTap`, `onPress` and `onAppear` pays one
  /// dictionary hit instead of one whole-`UINode` serialization and parse per trigger.
  public func typedActions(vp: Int64) -> [ClientAction] {
    guard isValid, vp != 0, (renderFlags(vp: vp) & RENDER_FLAG_HAS_ACTIONS) != 0 else { return [] }
    return UpbActionsCache.getOrCompute(handle: handle, stamp: editStamp(vp: vp)) {
      let count = actionsCount(vp: vp)
      guard count > 0 else { return [] }
      var list: [ClientAction] = []
      list.reserveCapacity(Int(count))
      for i in 0..<count {
        guard let bytes = actionBytes(vp: vp, index: i),
          let action = try? ClientAction(serializedBytes: bytes)
        else { continue }
        list.append(action)
      }
      return list
    }
  }

  /// The typed actions of one styled run (`runRef` as in ``AetherPackedTextSpan``).
  public func runActions(vp: Int64, runRef: UInt32) -> [ClientAction] {
    guard isValid, vp != 0 else { return [] }
    var list: [ClientAction] = []
    var i: Int32 = 0
    while i < 64,
      let bytes = readArenaBytes(
        vp: vp,
        { buf, cap in
          c_upb_tree_run_action_bytes(vp, handle, runRef, i, buf, cap)
        }),
      let action = try? ClientAction(serializedBytes: bytes)
    {
      list.append(action)
      i += 1
    }
    return list
  }

  /// Serialized `actions[index]`, straight out of arena memory.
  public func actionBytes(vp: Int64, index: Int32) -> Data? {
    return readArenaBytes(vp: vp) { buf, cap in
      c_upb_tree_action_bytes(vp, handle, index, buf, cap)
    }
  }

  /// Stands in for a binding whose expression cannot be attributed to specific state keys; a node
  /// declaring it re-renders on every state change.
  public static let wildcardStateDependency = "*"

  /// State keys this node's typed `state_bindings` read, memoised by generation-tagged handle.
  ///
  /// A bare read contributes its key; an expression contributes every identifier it references
  /// and every dotted select path rooted in one (the store keeps `user.name` as a single flat
  /// key, and the evaluator may resolve either spelling). Over-approximating costs a spare
  /// re-render; under-approximating would leave a bound view stale, so an AST that fails to decode
  /// contributes ``wildcardStateDependency``.
  public var declaredStateDependencies: Set<String> {
    guard isValid else { return [] }
    return withResolvedViewport([]) { vp in declaredStateDependencies(vp: vp) }
  }

  /// `declaredStateDependencies`, for callers that already hold the viewport pointer.
  public func declaredStateDependencies(vp: Int64) -> Set<String> {
    guard isValid, vp != 0, (renderFlags(vp: vp) & RENDER_FLAG_HAS_REACTIVE_BINDINGS) != 0 else {
      return []
    }
    return UpbDependenciesCache.getOrCompute(handle: handle, stamp: editStamp(vp: vp)) {
      computeDeclaredStateDependencies(vp: vp)
    }
  }

  private func computeDeclaredStateDependencies(vp: Int64) -> Set<String> {
    let count = stateBindingsCount(vp: vp)
    var keys: Set<String> = []
    for i in 0..<count {
      guard let bytes = stateBindingAstBytes(vp: vp, index: i) else { continue }
      guard let reads = aetherExprReads(bytes: bytes) else {
        keys.insert(Self.wildcardStateDependency)
        continue
      }
      reads.collectStateKeys(into: &keys)
    }
    if (typoHi(vp: vp) & TYPO_FLAG_HAS_SPANS_OR_COALESCED_TEXT) != 0 {
      forEachChild(vp: vp) { kid in
        keys.formUnion(kid.declaredStateDependencies(vp: vp))
      }
    }
    return keys
  }

  /// Binding key -\> the bound state key, for bindings that are a bare state read.
  ///
  /// Built from the typed `state_bindings` accessors plus
  /// ``stateBindingAst(vp:index:)``, so nothing here parses a whole `UINode`. A read of a list
  /// row's variable (`checked={item.done}`, `StateBinding.reads_row_scope`) names no state key:
  /// it's left out, and the control renders the value the core applied to the node.
  public var stateBindings: [String: String] {
    return withResolvedViewport([:]) { vp in
      guard (renderFlags(vp: vp) & RENDER_FLAG_HAS_REACTIVE_BINDINGS) != 0 else { return [:] }
      var dict: [String: String] = [:]
      forEachStateBinding(vp: vp, skippingRowScoped: true) { key, expr in
        if expr.hasStateKey() {
          dict[key] = expr.stateKey
        }
      }
      return dict
    }
  }

  /// The bound state key for `key`, or nil when the binding is not a bare
  /// state read, or reads a list row's variable (see ``stateBindings``). For callers that already
  /// hold the viewport pointer.
  public func stateBinding(key: String, vp: Int64) -> String? {
    guard vp != 0, (renderFlags(vp: vp) & RENDER_FLAG_HAS_REACTIVE_BINDINGS) != 0 else {
      return nil
    }
    let count = stateBindingsCount(vp: vp)
    guard count > 0 else { return nil }
    for i in 0..<count where effectiveStateBindingKey(vp: vp, index: i) == key {
      guard !stateBindingsReadsRowScope(vp: vp, i),
        let expr = stateBindingAst(vp: vp, index: i), expr.hasStateKey()
      else { return nil }
      return expr.stateKey
    }
    return nil
  }

  /// Binding key -\> its compiled CEL expression, memoised by generation-tagged node handle.
  public var typedStateBindings: [String: ClientExpr] {
    guard isValid else { return [:] }
    return withResolvedViewport([:]) { vp in
      guard (renderFlags(vp: vp) & RENDER_FLAG_HAS_REACTIVE_BINDINGS) != 0 else { return [:] }
      return UpbStateBindingsCache.getOrCompute(handle: handle, stamp: editStamp(vp: vp)) {
        guard stateBindingsCount(vp: vp) > 0 else { return [:] }
        var dict: [String: ClientExpr] = [:]
        // Row-scoped bindings carry the core's value, as on Android.
        forEachStateBinding(vp: vp, skippingRowScoped: true) { key, expr in
          dict[key] = expr
        }
        return dict
      }
    }
  }

  /// Binding key -\> how the renderer resolves it, memoised by generation-tagged node handle.
  ///
  /// Classifying a binding once per node -- rather than re-serialising its AST and re-encoding
  /// the card's local variables on every body -- is what lets `renderedBindingValue` in
  /// `AetherHost.swift` skip the AOT engine entirely when none of an expression's inputs
  /// changed. The AST bytes are read straight out of the arena, in the exact shape
  /// `AotEngine.evaluateAst(astBytes:)` takes.
  public var bindingPlans: [String: UpbBindingPlan] {
    guard isValid else { return [:] }
    return withResolvedViewport([:]) { vp in bindingPlans(vp: vp) }
  }

  /// `bindingPlans` read with the caller's already-resolved viewport pointer, sharing its memo.
  public func bindingPlans(vp: Int64) -> [String: UpbBindingPlan] {
    guard isValid, vp != 0 else { return [:] }
    let stamp = editStamp(vp: vp)
    if let cached = UpbBindingPlansCache.value(handle: handle, stamp: stamp) {
      return cached
    }
    guard (renderFlags(vp: vp) & RENDER_FLAG_HAS_REACTIVE_BINDINGS) != 0 else {
      return [:]
    }
    return UpbBindingPlansCache.getOrCompute(handle: handle, stamp: stamp) {
      let count = stateBindingsCount(vp: vp)
      guard count > 0 else { return [:] }
      var plans: [String: UpbBindingPlan] = [:]
      plans.reserveCapacity(Int(count))
      for i in 0..<count {
        let key = effectiveStateBindingKey(vp: vp, index: i)
        guard !key.isEmpty, let bytes = stateBindingAstBytes(vp: vp, index: i) else { continue }
        plans[key] = UpbBindingPlan(
          astBytes: bytes, readsRowScope: stateBindingsReadsRowScope(vp: vp, i))
      }
      return plans
    }
  }

  /// Serialized `state_bindings[index].ast`, straight out of arena memory.
  ///
  /// `Expr` is recursive, so the generated accessors cannot flatten it into
  /// scalar getters; `c_upb_tree_state_binding_ast_bytes` hands the subtree
  /// over as bytes instead. This is also the exact shape
  /// `AotEngine.evaluateAst(astBytes:)` wants, so callers that only need to
  /// evaluate can skip decoding entirely.
  public func stateBindingAstBytes(vp: Int64, index: Int32) -> Data? {
    return readArenaBytes(vp: vp) { buf, cap in
      c_upb_tree_state_binding_ast_bytes(vp, handle, index, buf, cap)
    }
  }

  /// Reads a variable-length field through a size-or-copy C accessor.
  ///
  /// One call serves most payloads from a stack buffer; only a larger payload
  /// pays for a second, exact-size read. Returns nil for an absent field and
  /// for a size mismatch, which means the tree was swapped between the two
  /// calls and the buffer must not be decoded.
  @inline(__always)
  private func readArenaBytes(
    vp: Int64, _ read: (UnsafeMutablePointer<UInt8>?, Int) -> Int
  ) -> Data? {
    guard vp != 0 else { return nil }
    let stackCap = 512
    var neededSize = 0
    let fromStack: Data? = withUnsafeTemporaryAllocation(of: UInt8.self, capacity: stackCap) {
      stack -> Data? in
      guard let base = stack.baseAddress else { return nil }
      let size = read(base, stackCap)
      neededSize = size
      guard size > 0 else { return Data() }
      guard size <= stackCap else { return nil }
      return Data(bytes: base, count: size)
    }
    if let fromStack = fromStack { return fromStack.isEmpty ? nil : fromStack }
    let size = neededSize > 0 ? neededSize : read(nil, 0)
    guard size > 0 else { return nil }
    var buffer = Data(count: size)
    let written = buffer.withUnsafeMutableBytes { raw -> Int in
      guard let base = raw.baseAddress?.assumingMemoryBound(to: UInt8.self) else { return 0 }
      return read(base, size)
    }
    guard written == size else { return nil }
    return buffer
  }

  /// Decoded `state_bindings[index].ast`.
  public func stateBindingAst(vp: Int64, index: Int32) -> ClientExpr? {
    guard let bytes = stateBindingAstBytes(vp: vp, index: index) else { return nil }
    return try? ClientExpr(serializedBytes: bytes)
  }

  /// Visits every `(key, ast)` pair, skipping entries missing either half, and with
  /// `skippingRowScoped` the bindings that read a list row's variables.
  private func forEachStateBinding(
    vp: Int64, skippingRowScoped: Bool = false, _ body: (String, ClientExpr) -> Void
  ) {
    let count = stateBindingsCount(vp: vp)
    guard count > 0 else { return }
    for i in 0..<count {
      if skippingRowScoped, stateBindingsReadsRowScope(vp: vp, i) { continue }
      let key = effectiveStateBindingKey(vp: vp, index: i)
      guard !key.isEmpty, let expr = stateBindingAst(vp: vp, index: i) else { continue }
      body(key, expr)
    }
  }

  @inline(__always)
  private func effectiveStateBindingKey(vp: Int64, index: Int32) -> String {
    let f = stateBindingsField(vp: vp, index)
    if f != 0, let canonical = Self.canonicalBindingKey(forField: f) {
      return canonical
    }
    return stateBindingsKey(vp: vp, index)
  }

  private static let canonicalBindingKeysByField: [String] = [
    "",
    // Content & value (1-8)
    "value",
    "__ae_rich_runs",
    "__ae_attributed",
    "__ae_truncation_text",
    "custom_type",
    "url",
    "html_source",
    "title",
    // Form & input controls (9-31)
    "placeholder",
    "stateKey",
    "syncDebounceMs",
    "type",
    "multiline",
    "checked",
    "disabled",
    "readonly",
    "autofocus",
    "min",
    "max",
    "step",
    "progress",
    "name",
    "form",
    "for",
    "minlength",
    "maxlength",
    "inputMode",
    "enterKeyHint",
    "autoCorrect",
    "selected",
    "list",
    // Component variant & size (32-33)
    "variant",
    "size",
    // Media & image (34-43)
    "alt",
    "aspectScale",
    "srcset",
    "sizes",
    "imageErrorPlaceholder",
    "poster",
    "cameraFacing",
    "imageFadeTransition",
    "imagePlaybackPlaying",
    "scaleToFit",
    // Visibility, structure & i18n (44-60)
    "conditional_render",
    "hidden",
    "inert",
    "open",
    "visibleKey",
    "drawerDirection",
    "dir",
    "lang",
    "className",
    "tabIndex",
    "contentEditable",
    "draggable",
    "popover",
    "popovertarget",
    "popovertargetaction",
    "start",
    "reversed",
    // Scroll, gesture, animation, slider & link (61-80)
    "scrollIsLoadingKey",
    "scrollVirtualized",
    "scrollEndReachedThreshold",
    "disableNestedScroll",
    "scrollOverscrollMode",
    "safeAreaScrollInsets",
    "initialScrollX",
    "initialScrollY",
    "gestureDragXKey",
    "gestureDragYKey",
    "animationCurve",
    "animationDurationMs",
    "animationTriggerStateKey",
    "sliderShowValueLabel",
    "sliderThumbHollowAtStart",
    "sliderTickVisibility",
    "sliderHapticFeedback",
    "linkActiveColor",
    "highlightPaddingHorizontal",
    "highlightPaddingVertical",
    // Accessibility (81-106)
    "a11yLabel",
    "a11yHint",
    "a11yRole",
    "a11yHeadingLevel",
    "a11yExpanded",
    "a11yHidden",
    "a11yIsContainer",
    "a11yChecked",
    "a11ySelected",
    "a11yDisabled",
    "a11yReadonly",
    "a11yRequired",
    "a11yInvalid",
    "a11yPressed",
    "a11yBusy",
    "a11yModal",
    "a11yValueMin",
    "a11yValueMax",
    "a11yValueNow",
    "a11yValueText",
    "a11yControls",
    "a11yLabelledBy",
    "a11yCurrent",
    "a11yActivationPointX",
    "a11yActivationPointY",
    "a11yLive",
    // Tracking / VE logging (107-110)
    "trackingId",
    "trackingType",
    "trackingDescription",
    "loggingPayload",
  ]

  @inline(__always)
  private static func canonicalBindingKey(forField field: Int32) -> String? {
    let idx = Int(field)
    guard idx > 0, idx < canonicalBindingKeysByField.count else { return nil }
    return canonicalBindingKeysByField[idx]
  }

  public var semanticTag: SemanticTag {
    return withResolvedViewport(.unspecified) { vp in semanticTagValue(vp: vp) }
  }

  /// `semanticTag`, for callers that already hold the viewport pointer.
  @inline(__always)
  public func semanticTagValue(vp: Int64) -> SemanticTag {
    return SemanticTag(rawValue: Int32(semanticTag(vp: vp))) ?? .unspecified
  }

  public var classSelectors: [String] {
    return withResolvedViewport([]) { vp in classSelectorsList(vp: vp) }
  }

  /// `classSelectors`, for callers that already hold the viewport pointer.
  public func classSelectorsList(vp: Int64) -> [String] {
    let count = classSelectorsCount(vp: vp)
    guard count > 0 else { return [] }
    return (0..<count).map { classSelectors(vp: vp, $0) }
  }

  public var testId: String {
    return withResolvedViewport("") { testId(vp: $0) }
  }

  /// Queries `(isAnimated, targetFps)` for this `<svg>` node.
  public func svgAnimationInfo(vp: Int64) -> (isAnimated: Bool, targetFps: Int32) {
    guard isValid, vp != 0 else { return (false, 0) }
    var anim: UInt8 = 0
    var fps: Int32 = 0
    c_upb_svg_animation_info(vp, handle, &anim, &fps)
    return (anim != 0, fps)
  }

  /// Evaluates this `<svg>` node into a binary `AE2D` display list.
  public func evalSvgDisplayList(
    vp: Int64,
    targetWidth: Float,
    targetHeight: Float,
    tSec: Double = 0.0,
    dtSec: Double = 0.0,
    pointerX: Double = -1.0,
    pointerY: Double = -1.0,
    pointerDown: Bool = false,
    isTrusted: Bool = true
  ) -> Data? {
    guard isValid, vp != 0 else { return nil }
    let flags: UInt8 = (pointerDown ? 1 : 0) | (isTrusted ? 0 : 2)
    return readDisplayList(vp: vp) { buf, cap in
      c_upb_eval_svg_display_list(
        vp, handle, targetWidth, targetHeight, tSec, dtSec, pointerX, pointerY,
        flags, buf, cap)
    }
  }

  /// Queries `(width, height, animate, targetFps)` for this `<canvas>` node.
  public func canvas2DInfo(vp: Int64) -> (
    width: Float, height: Float, animate: Bool, targetFps: Int32
  ) {
    guard isValid, vp != 0 else { return (300.0, 150.0, false, 0) }
    var w: Float = 300.0
    var h: Float = 150.0
    var anim: UInt8 = 0
    var fps: Int32 = 0
    c_upb_canvas_2d_info(vp, handle, &w, &h, &anim, &fps)
    return (w, h, anim != 0, fps)
  }

  /// Evaluates this `<canvas>` node into a binary `AE2D` display list.
  public func evalCanvasDisplayList(
    vp: Int64,
    width: Double,
    height: Double,
    dpr: Double = 1.0,
    tSec: Double = 0.0,
    dtSec: Double = 0.0,
    pointerX: Double = -1.0,
    pointerY: Double = -1.0,
    pointerDown: Bool = false,
    isTrusted: Bool = false
  ) -> Data? {
    guard isValid, vp != 0 else { return nil }
    return readDisplayList(vp: vp) { buf, cap in
      c_upb_eval_canvas_display_list(
        vp, handle, width, height, dpr, tSec, dtSec, pointerX, pointerY,
        pointerDown ? 1 : 0, isTrusted ? 1 : 0, buf, cap)
    }
  }

  @inline(__always)
  private func readDisplayList(
    vp: Int64, _ eval: (UnsafeMutablePointer<UInt8>?, Int) -> Int
  ) -> Data? {
    let stackCap = 2048
    var neededSize = 0
    let fromStack: Data? = withUnsafeTemporaryAllocation(of: UInt8.self, capacity: stackCap) {
      stack -> Data? in
      guard let base = stack.baseAddress else { return nil }
      let size = eval(base, stackCap)
      neededSize = size
      guard size > 0 else { return Data() }
      guard size <= stackCap else { return nil }
      return Data(bytes: base, count: size)
    }
    if let fromStack = fromStack { return fromStack.isEmpty ? nil : fromStack }
    guard neededSize > 0 else { return nil }
    var buffer = Data(count: neededSize)
    let written = buffer.withUnsafeMutableBytes { raw -> Int in
      guard let base = raw.baseAddress?.assumingMemoryBound(to: UInt8.self) else { return 0 }
      return c_upb_take_stashed_display_list(base, neededSize)
    }
    guard written == neededSize else { return nil }
    return buffer
  }
}

extension ClientExpr {
  public func hasStateKey() -> Bool {
    switch self.exprKind {
    case .identExpr, .selectExpr:
      return true
    default:
      return false
    }
  }

  public var stateKey: String? {
    switch self.exprKind {
    case .identExpr(let ident):
      return ident.name
    case .selectExpr(let select):
      var fields: [String] = []
      if let rootName = extractSelectPath(select, fields: &fields) {
        fields.reverse()
        if fields.isEmpty {
          return rootName
        } else {
          return "\(rootName).\(fields.joined(separator: "."))"
        }
      }
      return nil
    default:
      return nil
    }
  }

  /// Adds every state key this expression may read to `keys`.
  ///
  /// Identifiers contribute their spelling and the key the evaluator actually reads for it
  /// (`aetherEvaluatorStateKeys(forIdentifier:)`); a select chain rooted in an identifier
  /// contributes its root and the flat dotted path, because the store may hold either. Calls,
  /// lists, structs and comprehensions are walked recursively. Comprehension loop variables are
  /// not filtered out, which at worst registers one spurious key. An AST the core cannot walk
  /// contributes ``UpbNode/wildcardStateDependency``.
  func collectStateKeys(into keys: inout Set<String>) {
    guard let reads = aetherExprReads(bytes: rawBytes) else {
      keys.insert(UpbNode.wildcardStateDependency)
      return
    }
    reads.collectStateKeys(into: &keys)
  }
}

extension ExprReads {
  /// `ClientExpr.collectStateKeys(into:)` over reads already walked.
  func collectStateKeys(into keys: inout Set<String>) {
    visit(
      ident: { name in
        keys.insert(name)
        if let evaluatorKeys = aetherEvaluatorStateKeys(forIdentifier: name) {
          keys.formUnion(evaluatorKeys)
        } else {
          keys.insert(UpbNode.wildcardStateDependency)
        }
      },
      selectPath: { root, path in
        keys.insert(root)
        keys.insert(path)
        if let evaluatorKeys = aetherEvaluatorStateKeys(forIdentifier: root) {
          keys.formUnion(evaluatorKeys)
        } else {
          keys.insert(UpbNode.wildcardStateDependency)
        }
        if let pathKeys = aetherEvaluatorStateKeys(forIdentifier: path) {
          keys.formUnion(pathKeys)
        }
      },
      call: { _ in })
  }
}

extension ClientExpr {
  /// Visits every read this expression performs, in evaluation shape.
  ///
  /// `ident` receives a bare identifier; `selectPath` receives a select chain rooted in an
  /// identifier as `(root, "root.f1.f2")`; `call` receives each function name. The walk itself
  /// runs in the core (`aetherExprReads`, proto_cursor.rs) and mirrors `ast_evaluator.rs`: a
  /// select chain evaluates its root identifier and walks fields on the resulting object, so
  /// `root` is the store read and the flat path only matters to callers that also match on the
  /// authored spelling. Each kind of read is visited in source order; the kinds are not
  /// interleaved, which no caller depends on.
  func walkReads(
    ident: (String) -> Void,
    selectPath: (_ root: String, _ path: String) -> Void,
    call: (String) -> Void
  ) {
    guard let reads = aetherExprReads(bytes: rawBytes) else { return }
    reads.visit(ident: ident, selectPath: selectPath, call: call)
  }
}

extension ExprReads {
  /// Replays these reads into the `walkReads` visitor shape.
  func visit(
    ident: (String) -> Void,
    selectPath: (_ root: String, _ path: String) -> Void,
    call: (String) -> Void
  ) {
    idents.forEach(ident)
    for (root, path) in zip(selectRoots, selectPaths) { selectPath(root, path) }
    calls.forEach(call)
  }
}

/// The store keys the AOT evaluator reads for an identifier spelled `name`, or nil when they
/// cannot be known statically.
///
/// Mirrors `eval_identifier` in `ast_evaluator.rs`: `Aether.sys.x` reads `sys.x`;
/// `Aether.state.x` and `state.x` read `x`; anything else reads its own spelling.
/// When the resulting key is dotted and absent as a flat key, the evaluator falls back to the
/// root key and walks the rest as an object, so the root is a read too. (Every identifier is a
/// plain name -- there is no script form -- so this currently always returns keys.)
func aetherEvaluatorStateKeys(forIdentifier name: String) -> [String]? {
  let key: String
  if name.hasPrefix("Aether.sys.") {
    key = "sys." + name.dropFirst("Aether.sys.".count)
  } else if name.hasPrefix("Aether.state.") {
    key = String(name.dropFirst("Aether.state.".count))
  } else if name.hasPrefix("state.") {
    key = String(name.dropFirst("state.".count))
  } else {
    key = name
  }
  guard !key.isEmpty else { return [] }
  if let dot = key.firstIndex(of: "."), dot != key.startIndex {
    return [key, String(key[..<dot])]
  }
  return [key]
}

/// How the renderer resolves one typed `state_binding`, derived once from its CEL AST.
///
/// The two cheap shapes -- a bare store read and a string constant -- never touch the AOT
/// engine. Everything else is `.expression`, evaluated through
/// `renderedBindingValue` (AetherHost.swift), which memoises the result against the values
/// of `dependencies` so a body that re-runs for an unrelated reason does not re-evaluate.
public struct UpbBindingPlan {
  public enum Kind {
    /// A bare read of one store key, resolved without the engine.
    case stateKey(String)
    /// A string constant.
    case constant(String)
    /// Anything else: evaluated by the AOT engine.
    case expression
  }

  public let kind: Kind
  /// The serialized `Expr`, exactly as `AotEngine.evaluateAst(astBytes:)` takes it.
  public let astBytes: Data
  /// Store keys an `.expression` may read, sorted and de-duplicated. Nil when the evaluation
  /// cannot be attributed to store keys -- an undecodable AST or a volatile
  /// call such as `now()` -- in which case the binding is evaluated on every render.
  public let dependencies: [String]?
  /// The core marked the binding as reading a repeater row's loop variable
  /// (`StateBinding.reads_row_scope`): only the core can evaluate it, and the node carries the
  /// value it applied.
  public let readsRowScope: Bool

  /// Functions whose result can change between two evaluations with identical inputs.
  static let volatileFunctions: Set<String> = ["now"]

  init(astBytes: Data, readsRowScope: Bool = false) {
    self.astBytes = astBytes
    self.readsRowScope = readsRowScope
    guard let exprReads = aetherExprReads(bytes: astBytes) else {
      self.kind = .expression
      self.dependencies = nil
      return
    }
    if let key = exprReads.stateKey {
      self.kind = .stateKey(key)
      self.dependencies = []
      return
    }
    if let value = exprReads.stringConstant {
      self.kind = .constant(value)
      self.dependencies = []
      return
    }
    self.kind = .expression
    var reads: Set<String> = []
    var attributable = true
    exprReads.visit(
      ident: { name in
        if let keys = aetherEvaluatorStateKeys(forIdentifier: name) {
          reads.formUnion(keys)
        } else {
          attributable = false
        }
      },
      selectPath: { root, _ in
        if let keys = aetherEvaluatorStateKeys(forIdentifier: root) {
          reads.formUnion(keys)
        } else {
          attributable = false
        }
      },
      call: { function in
        if Self.volatileFunctions.contains(function) { attributable = false }
      })
    self.dependencies = attributable ? reads.sorted() : nil
  }
}

private func extractSelectPath(
  _ select: ClientExpr.Select,
  fields: inout [String]
) -> String? {
  fields.append(select.field)
  guard select.hasOperand else { return nil }

  switch select.operand.exprKind {
  case .identExpr(let ident):
    return ident.name
  case .selectExpr(let nextSelect):
    return extractSelectPath(nextSelect, fields: &fields)
  default:
    return nil
  }
}

/// Memoises a value derived from one arena node, keyed by the generation-tagged handle
/// `(generation << 32) | index` and the node's copy-on-write edit stamp.
///
/// A new layout re-stamps the generation, so its handles never meet an older layout's entries.
/// Within one generation, an update keeps the handles of nodes it rewrites in place (a server
/// `UpdateNode`, a class or style re-merge) and installs the new bytes in a fresh overlay arena
/// instead; `UpbNode.editStamp(vp:)` (`c_upb_tree_node_edit_stamp`) names that arena. Each entry
/// records the stamp it was computed under and is only served while the node still has it, so a
/// rewritten node's bindings and actions are re-read rather than served stale. The memo keeps the entries of the most recent `retainedGenerations` generations so that two
/// live viewports (a screen and a sheet, say) do not evict each other on every alternate render,
/// and evicts the oldest generation wholesale when a newer one arrives.
///
/// Entries are bucketed per generation, so evicting a generation is one dictionary removal
/// rather than a filter over every entry; the evicted buckets are released after the lock is
/// dropped so that freeing their values does not extend the critical section either.
internal final class UpbHandleMemo<Value>: @unchecked Sendable {
  private typealias Bucket = [Int64: (stamp: UInt64, value: Value)]

  private let lock = NSLock()
  /// Entries of each retained generation, keyed by handle.
  private var buckets: [UInt32: Bucket] = [:]
  /// Generations with a bucket, oldest first.
  private var generations: [UInt32] = []
  /// Total entries across `buckets`.
  private var count = 0
  private let retainedGenerations: Int
  private let maxEntries: Int

  /// Both limits are clamped to at least 1: with no retained generation the bucket being
  /// written would be evicted as it is created, and nothing would ever bound the memo.
  init(retainedGenerations: Int = 4, maxEntries: Int = 4096) {
    self.retainedGenerations = max(1, retainedGenerations)
    self.maxEntries = max(1, maxEntries)
  }

  @inline(__always)
  private static func generation(of handle: Int64) -> UInt32 {
    UInt32(truncatingIfNeeded: UInt64(bitPattern: handle) >> 32)
  }

  /// The value memoised for `handle` under `stamp`, computing and storing it on a miss. `stamp`
  /// is the node's `editStamp(vp:)`; an entry stored under another stamp is replaced.
  func getOrCompute(handle: Int64, stamp: UInt64 = 0, compute: () -> Value) -> Value {
    let gen = Self.generation(of: handle)
    lock.lock()
    if let existing = buckets[gen]?[handle], existing.stamp == stamp {
      lock.unlock()
      return existing.value
    }
    lock.unlock()

    let computed = compute()

    lock.lock()
    let evicted = storeLocked(computed, handle: handle, stamp: stamp, generation: gen)
    withExtendedLifetime(evicted) { lock.unlock() }
    return computed
  }

  /// The value memoised for `handle` under `stamp`, if any.
  func value(handle: Int64, stamp: UInt64 = 0) -> Value? {
    lock.lock()
    defer { lock.unlock() }
    guard let entry = buckets[Self.generation(of: handle)]?[handle], entry.stamp == stamp else {
      return nil
    }
    return entry.value
  }

  /// Replaces the memoised value for `handle`, for memos whose entries evolve (a result keyed
  /// by inputs that change over the node's lifetime) rather than being computed once.
  func setValue(_ value: Value, handle: Int64, stamp: UInt64 = 0) {
    lock.lock()
    let evicted = storeLocked(
      value, handle: handle, stamp: stamp, generation: Self.generation(of: handle))
    withExtendedLifetime(evicted) { lock.unlock() }
  }

  /// Must be called with `lock` held. Inserts `value` and applies generation / size eviction.
  /// Returns the evicted buckets so the caller can let them go after releasing `lock`.
  private func storeLocked(
    _ value: Value, handle: Int64, stamp: UInt64, generation gen: UInt32
  ) -> [Bucket] {
    var evicted: [Bucket] = []
    if buckets[gen] == nil {
      buckets[gen] = [:]
      generations.append(gen)
      while generations.count > retainedGenerations {
        if let bucket = buckets.removeValue(forKey: generations.removeFirst()) {
          count -= bucket.count
          evicted.append(bucket)
        }
      }
    }
    if count >= maxEntries, buckets[gen]?[handle] == nil {
      evicted.append(contentsOf: buckets.values)
      buckets.removeAll(keepingCapacity: true)
      buckets[gen] = [:]
      generations = [gen]
      count = 0
    }
    if buckets[gen, default: [:]].updateValue((stamp, value), forKey: handle) == nil {
      count += 1
    }
    return evicted
  }
}

/// Binding key -> decoded CEL expression, per node.
internal let UpbStateBindingsCache = UpbHandleMemo<[String: ClientExpr]>()
/// Decoded typed `Action`s, per node.
internal let UpbActionsCache = UpbHandleMemo<[ClientAction]>()
/// Trigger -> legacy `script_payload` map, per node.
internal let UpbProtoActionsCache = UpbHandleMemo<[String: String]>()
/// State keys a node's bindings declare, per node.
internal let UpbDependenciesCache = UpbHandleMemo<Set<String>>()
/// Binding key -> render plan (AST bytes, attributable reads), per node.
internal let UpbBindingPlansCache = UpbHandleMemo<[String: UpbBindingPlan]>()

/// The inputs one `.expression` binding was last evaluated against, and what it produced.
internal struct UpbBindingEvaluation {
  /// The `StateStore` the evaluation read from.
  let storeId: ObjectIdentifier
  /// Values of `UpbBindingPlan.dependencies`, in that order, at evaluation time.
  let inputs: [String?]
  let result: String
}

/// Binding key -> last evaluation, per node. Read and replaced by `renderedBindingValue`.
internal let UpbBindingResultsCache = UpbHandleMemo<[String: UpbBindingEvaluation]>()
