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

// Process-wide registries: forms, focus, caches, router, prefetch, presenter.

import Foundation
import SwiftUI
import aether_client_core_shared
import os

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

/// Field values a form serialises (`COMMAND_TYPE_SERIALIZE_FORM`), keyed by form id and field name.
///
/// A field registers either a static value or a *provider* that is consulted each time the form
/// is serialised. Text inputs register a provider once on appear and remove it on disappear, so
/// the registry never holds a copy of what was typed: a password field's text lives only in the
/// field itself and is produced on demand for as long as that field is mounted. Static values are
/// refused outright for password fields (`registerField(formId:fieldName:value:isPassword:)`).
public final class FormRegistry: @unchecked Sendable {
  public static let shared = FormRegistry()

  private enum Entry {
    case value(Any)
    case provider(() -> Any?)
  }

  private struct FieldSlot: Hashable {
    let formId: String
    let fieldName: String
  }

  private var forms: [String: [String: Entry]] = [:]
  /// Slots each node registered, so a view can drop all of them with one `unregister(nodeId:)`.
  private var slotsByNode: [String: [FieldSlot]] = [:]
  private let lock = NSLock()

  /// Records a static value for the field; it is retained until unregistered or cleared.
  public func registerField(formId: String, fieldName: String, value: Any) {
    lock.lock()
    defer { lock.unlock() }
    forms[formId, default: [:]][fieldName] = .value(value)
  }

  /// Records a static value unless `isPassword`, in which case nothing is retained and `false` is
  /// returned: a secret only ever reaches the registry through a provider.
  @discardableResult
  public func registerField(formId: String, fieldName: String, value: Any, isPassword: Bool) -> Bool
  {
    guard !isPassword else { return false }
    registerField(formId: formId, fieldName: fieldName, value: value)
    return true
  }

  /// Records `provider`, evaluated on every `getFormData`, so the field's current text is read at
  /// serialisation time instead of being copied here on every keystroke. A non-empty `nodeId` lets
  /// the owning view drop every slot it registered with one `unregister(nodeId:)`.
  public func registerField(
    formId: String,
    fieldName: String,
    nodeId: String = "",
    provider: @escaping () -> Any?
  ) {
    lock.lock()
    defer { lock.unlock() }
    forms[formId, default: [:]][fieldName] = .provider(provider)
    if !nodeId.isEmpty {
      let slot = FieldSlot(formId: formId, fieldName: fieldName)
      if slotsByNode[nodeId]?.contains(slot) != true {
        slotsByNode[nodeId, default: []].append(slot)
      }
    }
  }

  /// Drops one field, whichever way it was registered.
  public func unregisterField(formId: String, fieldName: String) {
    lock.lock()
    defer { lock.unlock() }
    removeLocked(FieldSlot(formId: formId, fieldName: fieldName))
  }

  /// Drops every field `nodeId` registered through the provider overload.
  public func unregister(nodeId: String) {
    lock.lock()
    defer { lock.unlock() }
    for slot in slotsByNode.removeValue(forKey: nodeId) ?? [] {
      removeLocked(slot)
    }
  }

  /// Must be called with `lock` held.
  private func removeLocked(_ slot: FieldSlot) {
    forms[slot.formId]?.removeValue(forKey: slot.fieldName)
    if forms[slot.formId]?.isEmpty == true {
      forms.removeValue(forKey: slot.formId)
    }
  }

  /// The form's current field values. A provider that returns nil contributes no entry.
  public func getFormData(formId: String) -> [String: Any] {
    lock.lock()
    let entries = forms[formId] ?? [:]
    lock.unlock()
    // Providers run outside the lock: they read view state and must be free to touch the registry.
    var data: [String: Any] = [:]
    for (fieldName, entry) in entries {
      switch entry {
      case .value(let value):
        data[fieldName] = value
      case .provider(let provider):
        if let value = provider() {
          data[fieldName] = value
        }
      }
    }
    return data
  }

  /// Whether `formId` currently has a field registered under `fieldName`.
  public func hasField(formId: String, fieldName: String) -> Bool {
    lock.lock()
    defer { lock.unlock() }
    return forms[formId]?[fieldName] != nil
  }

  /// Drops every field registered under `formId`, whichever way it was registered: a form reset
  /// discards the form's drafts, as Android's `formContext[formId]?.clear()` does. A mounted text
  /// field registers its provider again on its next edit, so later drafts are still collected.
  public func clearForm(formId: String) {
    lock.lock()
    defer { lock.unlock() }
    forms.removeValue(forKey: formId)
    for (nodeId, slots) in slotsByNode {
      let kept = slots.filter { $0.formId != formId }
      if kept.count != slots.count {
        slotsByNode[nodeId] = kept.isEmpty ? nil : kept
      }
    }
  }

  public func clear() {
    lock.lock()
    defer { lock.unlock() }
    forms.removeAll()
    slotsByNode.removeAll()
  }
}

/// Maps a `StateStore` to the viewport whose canvas is currently rendering it.
///
/// A typed command reaches `handleProtoCommand` with a store but no viewport, and
/// `COMMAND_TYPE_SERIALIZE_FORM` needs the arena tree to collect the fields that never register
/// with `FormRegistry` (toggles, sliders, pickers, out-of-tree `form_id` members). The canvas
/// publishes its viewport here on appear, the way it publishes its trust in `RouteTrustRegistry`.
/// Both sides are held weakly: a lookup for a store no canvas renders finds nothing, and callers
/// fall back to the registered fields alone.
public final class ViewportRegistry: @unchecked Sendable {
  public static let shared = ViewportRegistry()
  private let lock = NSLock()
  private let entries = NSMapTable<StateStore, AetherHostState>.weakToWeakObjects()

  public func register(_ viewportState: AetherHostState, for stateStore: StateStore) {
    lock.lock()
    entries.setObject(viewportState, forKey: stateStore)
    lock.unlock()
  }

  /// Removes the mapping only while it still points at `viewportState`, so a nested canvas that
  /// shares its host's store cannot drop the host's registration on the way out.
  public func unregister(_ viewportState: AetherHostState, for stateStore: StateStore) {
    lock.lock()
    if entries.object(forKey: stateStore) === viewportState {
      entries.removeObject(forKey: stateStore)
    }
    lock.unlock()
  }

  public func viewportState(for stateStore: StateStore) -> AetherHostState? {
    lock.lock()
    defer { lock.unlock() }
    return entries.object(forKey: stateStore)
  }
}

// MARK: - Form membership and collection
//
// The form model shared with Android (`collectFormData` / `owningFormId` in `ActionDispatcher.kt`)
// and web. A node belongs to exactly one form, its *owner*: the form it names (`form_id`, else the
// `form` component prop), else the nearest ancestor `<form>` with a non-empty id, else the
// implicit `"default"` form. An id-less `<form>` is transparent: it cannot be addressed, so its
// fields keep resolving outward. Collection, reset and text-field draft registration all use
// this one rule, so a submit or reset outside any form never reaches a named form's fields.

/// The implicit form a field belongs to when it names none and no named `<form>` encloses it.
internal let defaultFormId = "default"

/// The form `node` names, if any (`form_id`). Empty names count as none.
internal func explicitFormId(of node: UpbNode, vp: Int64) -> String? {
  if let id = node.formIdStr(vp: vp), !id.isEmpty { return id }
  return nil
}

/// Whether `node` is a `<form>` that can own fields: tagged `SEMANTIC_TAG_FORM` with an id.
private func namedFormId(of node: UpbNode, vp: Int64) -> String? {
  guard SemanticTag(rawValue: Int32(node.semanticTag(vp: vp))) == .form else {
    return nil
  }
  let id = node.id(vp: vp)
  return id.isEmpty ? nil : id
}

/// The nearest ancestor of `node` tagged `<form>`, or nil when there is none: web's
/// `closest('form')`, so a control inside a row inside the form still finds it. Android's
/// `enclosingFormNode` walks the same way.
internal func enclosingFormNode(of node: UpbNode, vp: Int64) -> UpbNode? {
  guard vp != 0, node.isValid else { return nil }
  var current = node.parent(vp: vp)
  while current.isValid {
    if SemanticTag(rawValue: Int32(current.semanticTag(vp: vp))) == .form {
      return current
    }
    current = current.parent(vp: vp)
  }
  return nil
}

/// The form `node` belongs to: its explicit form id, else the id of the nearest ancestor `<form>`
/// whose id is non-empty (id-less forms are skipped), else `defaultFormId`. Android's
/// `owningFormId` resolves the same way.
internal func owningFormId(of node: UpbNode, vp: Int64) -> String {
  if let explicit = explicitFormId(of: node, vp: vp) { return explicit }
  guard vp != 0, node.isValid else { return defaultFormId }
  var current = node.parent(vp: vp)
  while current.isValid {
    if let id = namedFormId(of: current, vp: vp) { return id }
    current = current.parent(vp: vp)
  }
  return defaultFormId
}

/// The name a form field serialises under (`form_field_name`).
/// Nil when the node names none (or names the empty string).
internal func formFieldName(of node: UpbNode, vp: Int64) -> String? {
  if let name = node.formFieldNameStr(vp: vp), !name.isEmpty { return name }
  return nil
}

/// The state key a form field's value lives under, or nil when the field binds no state.
///
/// Typed `value` / `checked` bindings first, then `input_state_key`, which is how every toggle,
/// slider, radio and picker binds on both mobile platforms (Android's `formFieldStateKey`).
internal func formFieldStateKey(of node: UpbNode, vp: Int64) -> String? {
  if let key = node.stateBinding(key: "value", vp: vp), !key.isEmpty { return key }
  if let key = node.stateBinding(key: "selected", vp: vp), !key.isEmpty { return key }
  if let key = node.stateBinding(key: "checked", vp: vp), !key.isEmpty { return key }
  if let key = node.inputStateKeyStr(vp: vp), !key.isEmpty { return key }
  return nil
}

/// Visits, in document order, every node of the tree under `vp` whose owner
/// (`owningFormId(of:vp:)`) is `formId`. One pass: the nearest named `<form>` is carried down.
internal func forEachFormMember(formId: String, vp: Int64, _ body: (UpbNode) -> Void) {
  guard vp != 0 else { return }
  let root = upbRoot(vp: vp)
  guard root.isValid else { return }
  func walk(_ node: UpbNode, ancestorFormId: String) {
    guard node.isValid else { return }
    let childAncestor =
      namedFormId(of: node, vp: vp)
      ?? (formId != defaultFormId && node.id(vp: vp) == formId ? formId : nil)
      ?? ancestorFormId
    if (explicitFormId(of: node, vp: vp) ?? childAncestor) == formId {
      body(node)
    }
    node.forEachChild(vp: vp) { walk($0, ancestorFormId: childAncestor) }
  }
  walk(root, ancestorFormId: defaultFormId)
}

/// The field values of `formNodeId` (empty = the implicit `"default"` form), keyed by field name.
///
/// Registered fields win: a mounted text field's provider hands over its live draft, which the
/// store only sees on focus loss. The arena walk then adds every other member that names a field
/// (`formFieldName(of:vp:)`) -- toggles, sliders and pickers never register, and neither does a
/// field associated out-of-tree through `form_id`. A member's value is read from its state key,
/// else from the state under its own field name, else it is the authored `text_value`. State is
/// read through `controlReadKey` under `trust`, the key the member's own control writes, so an
/// untrusted route's `storage.` field submits its sandboxed value. The same walk as Android's
/// `collectFormData`; a `vp` of 0 (no viewport renders the store) collects the registered fields
/// alone.
public func collectFormData(
  formNodeId: String, vp: Int64, stateStore: StateStore, trust: RouteTrust
) -> [String: Any] {
  let formId = formNodeId.isEmpty ? defaultFormId : formNodeId
  var data = FormRegistry.shared.getFormData(formId: formId)
  forEachFormMember(formId: formId, vp: vp) { member in
    guard let fieldName = formFieldName(of: member, vp: vp), data[fieldName] == nil else { return }
    let stateKey = formFieldStateKey(of: member, vp: vp) ?? fieldName
    data[fieldName] =
      stateStore.getState(key: controlReadKey(stateKey, trust: trust))
      ?? member.textValueStr(vp: vp) ?? ""
  }
  return data
}

/// A form value as the string Android's `Map<String, String>` form model would hold for it, or
/// nil when it has no such form. Strings pass through, booleans are `true` / `false`, integers
/// their decimal form and floating-point values Kotlin's names for the non-finite ones.
private func formFieldString(_ value: Any) -> String? {
  if let string = value as? String { return string }
  if type(of: value) == Bool.self, let flag = value as? Bool { return flag ? "true" : "false" }
  if let integer = value as? any BinaryInteger { return String(describing: integer) }
  if let float = value as? Float {
    return float.isFinite ? String(float) : kotlinName(Double(float))
  }
  if let double = value as? Double {
    return double.isFinite ? String(double) : kotlinName(double)
  }
  return nil
}

/// Kotlin's `toString()` of a non-finite double.
private func kotlinName(_ value: Double) -> String {
  value.isNaN ? "NaN" : (value > 0 ? "Infinity" : "-Infinity")
}

/// `data` as the JSON object `SERIALIZE_FORM` and a submit button store: byte-for-byte Android's
/// `formDataJson` (`ActionDispatcher.kt`), encoded by the shared Rust core (`aetherFormDataJson`).
/// Every value is converted to its string form (`formFieldString`); a field whose value has no
/// string form is dropped on its own, with a warning, rather than taking the whole payload down.
public func formDataJson(_ data: [String: Any]) -> String {
  var fields: [StateChange] = []
  fields.reserveCapacity(data.count)
  for (key, value) in data {
    if let string = formFieldString(value) {
      fields.append(StateChange(key: key, value: string))
    }
  }
  if fields.count != data.count {
    RuntimeEnv.shared.logger.warning(
      "[Aether Forms] Dropped \(data.count - fields.count, privacy: .public) form field(s) whose value has no string form"
    )
  }
  return aetherFormDataJson(fields: fields)
}

public final class Weak<T: AnyObject> {
  public weak var value: T?
  public init(_ value: T?) {
    self.value = value
  }
}

public final class FocusRegistry: @unchecked Sendable {
  public static let shared = FocusRegistry()
  #if canImport(UIKit)
    private var textFields: [String: Weak<UITextField>] = [:]
  #elseif canImport(AppKit)
    private var textFields: [String: Weak<NSTextField>] = [:]
  #endif
  private let lock = NSLock()

  #if canImport(UIKit)
    public func register(nodeId: String, textField: UITextField) {
      guard !nodeId.isEmpty else { return }
      lock.lock()
      defer { lock.unlock() }
      textFields[nodeId] = Weak(textField)
    }

    public func textField(for nodeId: String) -> UITextField? {
      lock.lock()
      defer { lock.unlock() }
      return textFields[nodeId]?.value
    }
  #elseif canImport(AppKit)
    public func register(nodeId: String, textField: NSTextField) {
      guard !nodeId.isEmpty else { return }
      lock.lock()
      defer { lock.unlock() }
      textFields[nodeId] = Weak(textField)
    }

    public func textField(for nodeId: String) -> NSTextField? {
      lock.lock()
      defer { lock.unlock() }
      return textFields[nodeId]?.value
    }
  #endif

  public func unregister(nodeId: String) {
    #if canImport(UIKit) || canImport(AppKit)
      lock.lock()
      defer { lock.unlock() }
      textFields.removeValue(forKey: nodeId)
    #endif
  }

  public func focus(targetNodeID: String, selectAll: Bool = false) {
    guard !targetNodeID.isEmpty else { return }
    #if canImport(UIKit)
      if let tf = textField(for: targetNodeID) {
        onMainActor {
          _ = tf.becomeFirstResponder()
          if selectAll {
            tf.selectAll(nil)
          }
        }
      }
    #elseif canImport(AppKit)
      if let tf = textField(for: targetNodeID) {
        onMainActor {
          if let window = tf.window {
            _ = window.makeFirstResponder(tf)
          } else {
            _ = tf.becomeFirstResponder()
          }
          if selectAll {
            tf.selectText(nil)
          }
        }
      }
    #endif
    // SwiftUI `@FocusState` fields observe `sys.focus_target_id`; wake the canvas so they react.
    wakeCanvasDrain()
  }

  public func blur(targetNodeID: String) {
    guard !targetNodeID.isEmpty else { return }
    #if canImport(UIKit)
      if let tf = textField(for: targetNodeID) {
        onMainActor {
          _ = tf.resignFirstResponder()
        }
      }
    #elseif canImport(AppKit)
      if let tf = textField(for: targetNodeID) {
        onMainActor {
          if let window = tf.window,
            window.firstResponder === tf || window.firstResponder === tf.currentEditor()
          {
            _ = window.makeFirstResponder(nil)
          } else {
            _ = tf.resignFirstResponder()
          }
        }
      }
    #endif
    wakeCanvasDrain()
  }

  public func clear() {
    #if canImport(UIKit) || canImport(AppKit)
      lock.lock()
      defer { lock.unlock() }
      textFields.removeAll()
    #endif
  }
}

public final class LfhCache: @unchecked Sendable {
  public static let shared = LfhCache()
  private var recentLfhs = [String]()
  private var _activeRouteLfh: String = ""
  private var _clientBundleId: String = ""
  /// The core's native asset generation the Swift-side style and token memos were built against.
  private var _nativeAssetsGeneration: UInt64 = 0
  private let lock = NSLock()

  /// Advances whenever the core activates a different `StyleSheet` or `DesignTokens` (the bundled
  /// seed at init, a newer copy delivered on a `LayoutResponse`). Read on the draw path, so it is
  /// a stored value refreshed by `syncNativeAssets()` rather than an FFI call per lookup.
  public var nativeAssetsGeneration: UInt64 {
    lock.lock()
    defer { lock.unlock() }
    return _nativeAssetsGeneration
  }

  /// Re-reads the core's native asset generation; call after anything that may have ingested
  /// styles or tokens (seed load, `applySerializedLayout`). The resolvers drop their memos on
  /// their next lookup when it moved.
  public func syncNativeAssets() {
    let generation = aetherNativeAssetsGeneration()
    lock.lock()
    _nativeAssetsGeneration = generation
    lock.unlock()
  }

  public var activeRouteLfh: String {
    get {
      lock.lock()
      defer { lock.unlock() }
      return _activeRouteLfh
    }
    set {
      lock.lock()
      defer { lock.unlock() }
      _activeRouteLfh = newValue
    }
  }

  public var clientBundleId: String {
    get {
      lock.lock()
      defer { lock.unlock() }
      return _clientBundleId
    }
    set {
      lock.lock()
      defer { lock.unlock() }
      _clientBundleId = newValue
    }
  }

  public func addLfh(_ lfh: String) {
    guard !lfh.isEmpty else { return }
    lock.lock()
    defer { lock.unlock() }
    if !recentLfhs.contains(lfh) {
      recentLfhs.append(lfh)
      if recentLfhs.count > 32 {
        recentLfhs.removeFirst()
      }
    }
  }

  public func getLfhHeaderValue() -> String {
    lock.lock()
    defer { lock.unlock() }
    return recentLfhs.joined(separator: ",")
  }

  public func applyHeaders(to request: inout URLRequest) {
    lock.lock()
    defer { lock.unlock() }
    request.setValue(
      "application/x-protobuf, application/octet-stream", forHTTPHeaderField: "Accept")
    request.setValue(resolveAcceptLanguageHeader(), forHTTPHeaderField: "Accept-Language")
    request.setValue("native", forHTTPHeaderField: "X-Aether-Client")
    let lfhHeader = recentLfhs.joined(separator: ",")
    if !lfhHeader.isEmpty {
      request.setValue(lfhHeader, forHTTPHeaderField: "X-Aether-LFHs")
    }
    if !_activeRouteLfh.isEmpty {
      request.setValue(_activeRouteLfh, forHTTPHeaderField: "X-Aether-Layout-Hash")
    }
    // Styles/tokens hashes and platform, produced by the core so the server attaches those
    // assets only when this client's copies are stale.
    for (name, value) in aetherNativeAssetHeaders() {
      request.setValue(value, forHTTPHeaderField: name)
    }
    if !_clientBundleId.isEmpty {
      request.setValue(_clientBundleId, forHTTPHeaderField: "X-Aether-Client-Bundle-Id")
    }
  }
}

/// Fetches the `StyleSheet` / `DesignTokens` a layout names but does not carry (a static
/// `<route>.pb` from the bundler only carries their hashes) from the bundler's deterministic
/// paths, so the layout mounts with the styles it was built against rather than restyling later.
public enum NativeAssetFetcher {
  static let timeout: TimeInterval = 5

  /// Fetches and ingests every asset `layoutBytes` needs that the core does not already hold.
  /// Call before mounting; returns false when any asset could not be fetched (the caller mounts
  /// anyway, with the assets it has).
  ///
  /// `scope` is the native asset scope of the viewport the layout is for: 0 (the host, or
  /// whatever scope is active), or a session's id from `NativeAssetSessions.begin()`. A session's
  /// assets that arrive after it closed are refused rather than landing in the host's styles.
  @discardableResult
  public static func fetchMissing(
    for layoutBytes: Data,
    scope: UInt64 = 0,
    load: @Sendable (URLRequest) async throws -> (Data, URLResponse) = {
      try await RuntimeEnv.shared.defaultURLSession.data(for: $0)
    }
  ) async -> Bool {
    let needed = aetherNativeAssetsToFetch(layoutBytes: layoutBytes)
    guard !needed.isEmpty else { return true }
    let logger = RuntimeEnv.shared.logger
    var ok = true
    for asset in needed {
      guard let url = RuntimeEnv.shared.resolve(asset.path) else {
        ok = false
        continue
      }
      var request = URLRequest(url: url, timeoutInterval: timeout)
      request.httpMethod = "GET"
      do {
        let (data, response) = try await load(request)
        guard let http = response as? HTTPURLResponse, (200...299).contains(http.statusCode),
          aetherIngestFetchedNativeAssetInScope(
            scope: scope, kind: asset.kind, hash: asset.hash, bytes: data)
        else {
          logger.warning("Native asset fetch failed for \(asset.path, privacy: .public)")
          ok = false
          continue
        }
      } catch {
        logger.warning(
          "Native asset fetch failed for \(asset.path, privacy: .public): \(error.localizedDescription, privacy: .public)"
        )
        ok = false
      }
    }
    LfhCache.shared.syncNativeAssets()
    return ok
  }
}

/// Native asset scopes for a developer host's origin sessions. While a session is open the core
/// holds the host's styles and tokens aside and gives the session a fresh, unpersisted scope, so
/// another app can neither restyle the host nor read its assets.
public enum NativeAssetSessions {
  private static let lock = NSLock()
  /// Guarded by `lock`.
  nonisolated(unsafe) private static var _activeScope: UInt64 = 0
  /// The host's base URL while a session is open. Guarded by `lock`.
  nonisolated(unsafe) private static var _hostBaseURL: URL?

  /// The open session's scope id, or 0 when none is open. Fetches the SDK starts on its own
  /// (prefetch) capture it when they start, so a session's late response is refused once the
  /// session has closed.
  public static var activeScope: UInt64 { lock.withLock { _activeScope } }

  /// `activeScope`, with the base URL the host had when it opened that session (nil when none is
  /// open).
  static var active: (scope: UInt64, hostBaseURL: URL?) {
    lock.withLock { (_activeScope, _hostBaseURL) }
  }

  /// Begins a session's scope and returns its id, to tag the session's viewports with
  /// (`AetherHostState.setNativeAssetScope(scope:)`) and pass to `NativeAssetFetcher`. 0 means it
  /// failed and the session must not open. Call it before pointing `RuntimeEnv.baseURL` at the
  /// session's server, and point that back before `end()`, so no image of one app is cached as the
  /// other's.
  public static func begin() -> UInt64 {
    let base = RuntimeEnv.shared.baseURL
    let scope = aetherNativeAssetsBeginSession()
    lock.withLock {
      // A second call replaces the open session; the host's base URL stays the first one's.
      if _activeScope == 0 || scope == 0 { _hostBaseURL = scope == 0 ? nil : base }
      _activeScope = scope
    }
    LfhCache.shared.syncNativeAssets()
    return scope
  }

  /// Ends the open session's scope and restores the host's. Returns false when none was open.
  @discardableResult
  public static func end() -> Bool {
    lock.withLock {
      _activeScope = 0
      _hostBaseURL = nil
    }
    let ended = aetherNativeAssetsEndSession()
    LfhCache.shared.syncNativeAssets()
    return ended
  }
}

/// Optional override for `Locale.preferredLanguages` used by unit tests to simulate different
/// device language lists deterministically.
nonisolated(unsafe) public var preferredLanguagesOverrideForTesting: [String]? = nil

/// Canonicalizes an Apple/POSIX locale identifier (`en_US`, `ar_EG`) into a BCP 47 language tag
/// (`en-US`, `ar-EG`).
public func canonicalBcp47LanguageTag(_ raw: String) -> String {
  let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
  guard !trimmed.isEmpty else { return "" }
  let canonical = Locale.canonicalLanguageIdentifier(from: trimmed)
    .replacingOccurrences(of: "_", with: "-")
  return canonical.isEmpty ? trimmed.replacingOccurrences(of: "_", with: "-") : canonical
}

/// UserDefaults key where `COMMAND_TYPE_SET_LOCALE` persists the user's chosen in-app locale tag.
public let kAetherSavedLocaleDefaultsKey = "aether.saved_locale"

/// Validates that `raw` is a well-formed BCP 47 language tag (`^[A-Za-z]{2,8}(-[A-Za-z0-9]{1,8})*$`,
/// excluding `und`).
public func isValidBcp47LanguageTag(_ raw: String) -> Bool {
  let normalized = raw.trimmingCharacters(in: .whitespacesAndNewlines)
    .replacingOccurrences(of: "_", with: "-")
  guard !normalized.isEmpty else { return false }
  let parts = normalized.split(separator: "-", omittingEmptySubsequences: false)
  guard let first = parts.first, (2...8).contains(first.count),
    first.allSatisfy({ $0.isASCII && $0.isLetter })
  else { return false }
  for subtag in parts.dropFirst() {
    guard (1...8).contains(subtag.count),
      subtag.allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber) })
    else { return false }
  }
  return first.lowercased() != "und"
}

/// Returns the user's saved in-app locale tag from `UserDefaults`, canonicalized to BCP 47, or
/// `nil` when no override is set.
public func savedAppLocale(userDefaults: UserDefaults = .standard) -> String? {
  guard let raw = userDefaults.string(forKey: kAetherSavedLocaleDefaultsKey) else { return nil }
  let tag = canonicalBcp47LanguageTag(raw)
  return isValidBcp47LanguageTag(tag) ? tag : nil
}

/// Persists or clears (when empty/`nil`) the user's in-app locale override in `UserDefaults`.
/// Well-formedness is checked before writing so malformed strings cannot poison `Accept-Language`.
public func setSavedAppLocale(_ raw: String?, userDefaults: UserDefaults = .standard) {
  let trimmed = raw?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
  if trimmed.isEmpty {
    userDefaults.removeObject(forKey: kAetherSavedLocaleDefaultsKey)
    return
  }
  guard isValidBcp47LanguageTag(trimmed) else { return }
  let canonical = canonicalBcp47LanguageTag(trimmed)
  guard isValidBcp47LanguageTag(canonical) else { return }
  userDefaults.set(canonical, forKey: kAetherSavedLocaleDefaultsKey)
}

/// Returns the device's primary preferred language in canonical BCP 47 (`en-US`, `ar-EG`), never
/// POSIX (`en_US`).
public func resolveDeviceLocaleTag(
  preferredLanguages: [String]? = nil
) -> String {
  let langs =
    preferredLanguages ?? preferredLanguagesOverrideForTesting ?? Locale.preferredLanguages
  if let first = langs.first {
    let tag = canonicalBcp47LanguageTag(first)
    if !tag.isEmpty { return tag }
  }
  let fallback = canonicalBcp47LanguageTag(Locale.current.identifier)
  return fallback.isEmpty ? "en" : fallback
}

/// Builds the HTTP `Accept-Language` header value from `Locale.preferredLanguages` (or the
/// supplied list), canonicalized to BCP 47, with any saved in-app locale override placed first.
public func resolveAcceptLanguageHeader(
  preferredLanguages: [String]? = nil
) -> String {
  let langs =
    preferredLanguages ?? preferredLanguagesOverrideForTesting ?? Locale.preferredLanguages
  var tags = langs.map { canonicalBcp47LanguageTag($0) }.filter { !$0.isEmpty }
  if let saved = savedAppLocale(), !saved.isEmpty {
    tags.removeAll { $0.caseInsensitiveCompare(saved) == .orderedSame }
    tags.insert(saved, at: 0)
  }
  if !tags.isEmpty {
    return tags.joined(separator: ",")
  }
  return resolveDeviceLocaleTag(preferredLanguages: preferredLanguages)
}

/// Host-backed `AetherLocaleFormatter` implementation on iOS using Foundation `NumberFormatter`
/// and `Double.FormatStyle`.
public final class FoundationLocaleFormatter: AetherLocaleFormatter, @unchecked Sendable {
  public static let shared = FoundationLocaleFormatter()

  private let lock = NSLock()
  private var cache: [String: NumberFormatter] = [:]
  private var cacheOrder: [String] = []
  private static let maxCacheEntries = 64

  public init() {}

  public func currentLocale() -> String {
    resolveDeviceLocaleTag()
  }

  public func formatNumber(value: Double, options: NumberFormatOptions) -> String {
    if value.isNaN { return "NaN" }
    if value.isInfinite { return value < 0 ? "-∞" : "∞" }

    let rawLocale = options.locale?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
    let effectiveTag =
      rawLocale.isEmpty ? resolveDeviceLocaleTag() : canonicalBcp47LanguageTag(rawLocale)
    let locale = Locale(identifier: effectiveTag.isEmpty ? "en-US" : effectiveTag)

    let style = (options.style ?? "decimal").trimmingCharacters(in: .whitespacesAndNewlines)
      .lowercased()
    let notation = (options.notation ?? "standard").trimmingCharacters(in: .whitespacesAndNewlines)
      .lowercased()
    let signDisplay = (options.signDisplay ?? "auto").trimmingCharacters(
      in: .whitespacesAndNewlines
    ).lowercased()

    let cleanVal: Double = {
      if signDisplay == "never" { return abs(value) }
      if value == 0.0
        && (signDisplay == "auto" || signDisplay == "always" || signDisplay == "exceptzero")
      {
        return 0.0
      }
      return value
    }()

    if notation == "compact" && style != "currency" && style != "percent" {
      var formatStyle = FloatingPointFormatStyle<Double>.number
        .notation(.compactName)
        .locale(locale)
        .rounded(rule: .toNearestOrAwayFromZero)
      if let minFrac = options.minimumFractionDigits, let maxFrac = options.maximumFractionDigits {
        let low = max(0, Int(minFrac))
        let high = max(low, Int(maxFrac))
        formatStyle = formatStyle.precision(.fractionLength(low...high))
      } else if let maxFrac = options.maximumFractionDigits {
        let high = max(0, Int(maxFrac))
        formatStyle = formatStyle.precision(.fractionLength(0...high))
      } else if let minFrac = options.minimumFractionDigits {
        let low = max(0, Int(minFrac))
        formatStyle = formatStyle.precision(.fractionLength(low...max(low, 2)))
      }
      if options.useGrouping == false {
        formatStyle = formatStyle.grouping(.never)
      }
      if signDisplay == "always" {
        formatStyle = formatStyle.sign(strategy: .always(includingZero: false))
      }
      return cleanVal.formatted(formatStyle)
    }

    var cacheKey = "\(effectiveTag)|\(style)"
    cacheKey += "|\(options.currency ?? "")|\(options.currencyDisplay ?? "")"
    cacheKey += "|\(options.unit ?? "")|\(options.unitDisplay ?? "")"
    cacheKey += "|\(notation)|\(signDisplay)"
    if let ug = options.useGrouping {
      cacheKey += ug ? "|1" : "|0"
    } else {
      cacheKey += "|"
    }
    cacheKey += "|\(options.minimumIntegerDigits ?? -1)"
    cacheKey += "|\(options.minimumFractionDigits ?? -1)"
    cacheKey += "|\(options.maximumFractionDigits ?? -1)"
    cacheKey += "|\(options.minimumSignificantDigits ?? -1)"
    cacheKey += "|\(options.maximumSignificantDigits ?? -1)"

    let formatter: NumberFormatter = {
      lock.lock()
      defer { lock.unlock() }
      if let cached = cache[cacheKey] {
        return cached
      }
      let nf = NumberFormatter()
      nf.locale = locale
      nf.roundingMode = .halfUp

      if notation == "scientific" || notation == "engineering" {
        nf.numberStyle = .scientific
      } else {
        switch style {
        case "currency":
          let display = (options.currencyDisplay ?? "symbol").lowercased()
          nf.numberStyle =
            display == "code"
            ? .currencyISOCode
            : (display == "name" ? .currencyPlural : .currency)
          let rawCode =
            options.currency?.trimmingCharacters(in: .whitespacesAndNewlines).uppercased() ?? ""
          nf.currencyCode = rawCode.isEmpty ? "USD" : rawCode
        case "percent":
          nf.numberStyle = .percent
          let minF = max(0, Int(options.minimumFractionDigits ?? 0))
          let maxF = max(minF, Int(options.maximumFractionDigits ?? 0))
          nf.minimumFractionDigits = minF
          nf.maximumFractionDigits = maxF
        default:
          nf.numberStyle = .decimal
        }
      }

      if let useGrouping = options.useGrouping {
        nf.usesGroupingSeparator = useGrouping
      }
      if let minInt = options.minimumIntegerDigits {
        nf.minimumIntegerDigits = max(1, Int(minInt))
      }
      if style != "percent" {
        if let minFrac = options.minimumFractionDigits {
          nf.minimumFractionDigits = max(0, Int(minFrac))
        }
        if let maxFrac = options.maximumFractionDigits {
          nf.maximumFractionDigits = max(nf.minimumFractionDigits, Int(maxFrac))
        } else if options.minimumFractionDigits != nil
          && nf.maximumFractionDigits < nf.minimumFractionDigits
        {
          nf.maximumFractionDigits = nf.minimumFractionDigits
        }
      }
      if options.minimumSignificantDigits != nil || options.maximumSignificantDigits != nil {
        nf.usesSignificantDigits = true
        if let minSig = options.minimumSignificantDigits {
          nf.minimumSignificantDigits = max(1, Int(minSig))
        }
        if let maxSig = options.maximumSignificantDigits {
          nf.maximumSignificantDigits = max(nf.minimumSignificantDigits, Int(maxSig))
        }
      }

      if cache.count >= Self.maxCacheEntries, let oldest = cacheOrder.first {
        cacheOrder.removeFirst()
        cache.removeValue(forKey: oldest)
      }
      cache[cacheKey] = nf
      cacheOrder.append(cacheKey)
      return nf
    }()

    lock.lock()
    let formatted = formatter.string(from: NSNumber(value: cleanVal)) ?? String(cleanVal)
    lock.unlock()

    var result = formatted
    if signDisplay == "always" && cleanVal > 0 && !result.hasPrefix("+") {
      result = "+" + result
    }

    if style == "unit",
      let rawUnit = options.unit?.trimmingCharacters(in: .whitespacesAndNewlines),
      !rawUnit.isEmpty
    {
      let unitDisplay = (options.unitDisplay ?? "short").lowercased()
      let unitSuffix = Self.resolveUnitSuffix(
        unit: rawUnit.lowercased(), unitDisplay: unitDisplay, value: cleanVal)
      if unitDisplay == "narrow" || unitSuffix == "%" {
        result += unitSuffix
      } else {
        result += " " + unitSuffix
      }
    }

    return result
  }

  public func formatDateTime(epochMs: Double, options: DateTimeFormatOptions) -> String {
    guard epochMs.isFinite else { return "" }
    let rawLocale = options.locale?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
    let effectiveTag =
      rawLocale.isEmpty ? resolveDeviceLocaleTag() : canonicalBcp47LanguageTag(rawLocale)
    let locale = Locale(identifier: effectiveTag.isEmpty ? "en-US" : effectiveTag)
    let preset = options.preset?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""

    let date = Date(timeIntervalSince1970: epochMs / 1000.0)

    if preset.caseInsensitiveCompare("iso") == .orderedSame {
      let df = DateFormatter()
      df.locale = Locale(identifier: "en_US_POSIX")
      df.timeZone = TimeZone(secondsFromGMT: 0)
      df.dateFormat = "yyyy-MM-dd'T'HH:mm:ss.SSS'Z'"
      return df.string(from: date)
    }

    if preset.caseInsensitiveCompare("relative") == .orderedSame
      || preset.caseInsensitiveCompare("relative_time") == .orderedSame
      || preset.caseInsensitiveCompare("relativeTime") == .orderedSame
    {
      let now = Date()
      let diffSec = (epochMs / 1000.0) - now.timeIntervalSince1970
      if abs(diffSec) < 45 {
        let rtf = RelativeDateTimeFormatter()
        rtf.locale = locale
        rtf.unitsStyle = .full
        rtf.dateTimeStyle = .named
        return rtf.localizedString(fromTimeInterval: 0)
      }
      let rtf = RelativeDateTimeFormatter()
      rtf.locale = locale
      rtf.unitsStyle = .full
      rtf.dateTimeStyle = .numeric
      return rtf.localizedString(for: date, relativeTo: now)
    }

    var dateStyle = options.dateStyle?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
    var timeStyle = options.timeStyle?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
    let hasExplicitComponents =
      !(options.year ?? "").isEmpty
      || !(options.month ?? "").isEmpty
      || !(options.day ?? "").isEmpty
      || !(options.weekday ?? "").isEmpty
      || !(options.hour ?? "").isEmpty
      || !(options.minute ?? "").isEmpty
      || !(options.second ?? "").isEmpty

    if dateStyle.isEmpty && timeStyle.isEmpty && !hasExplicitComponents {
      switch preset.lowercased() {
      case "short", "short_date", "shortdate":
        dateStyle = "short"
      case "medium", "date":
        dateStyle = "medium"
      case "long", "long_date", "longdate":
        dateStyle = "long"
      case "full":
        dateStyle = "full"
      case "time", "short_time", "shorttime":
        timeStyle = "short"
      case "long_time", "longtime":
        timeStyle = "medium"
      case "datetime", "short_datetime", "shortdatetime":
        dateStyle = "medium"
        timeStyle = "short"
      case "long_datetime", "longdatetime":
        dateStyle = "long"
        timeStyle = "short"
      default:
        dateStyle = "medium"
      }
    }

    let rawTz = options.timeZone?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
    let timeZone =
      (rawTz.isEmpty ? nil : TimeZone(identifier: rawTz))
      ?? .current

    let df = DateFormatter()
    df.locale = locale
    df.timeZone = timeZone

    if !dateStyle.isEmpty || !timeStyle.isEmpty {
      df.dateStyle = Self.mapDateFormatterStyle(dateStyle)
      df.timeStyle = Self.mapDateFormatterStyle(timeStyle)
    } else {
      let skeleton = Self.buildDateSkeleton(options)
      df.setLocalizedDateFormatFromTemplate(skeleton.isEmpty ? "yMMMd" : skeleton)
    }

    return df.string(from: date)
  }

  public func formatRelativeTime(
    value: Double, unit: String, options: RelativeTimeFormatOptions
  ) -> String {
    // RelativeDateTimeFormatter takes whole DateComponents and has no quarter unit; anything
    // else returns "" so core uses its en-US fallback.
    guard value.isFinite, value == value.rounded(), abs(value) < 1e9 else { return "" }
    let amount = Int(value)
    var components = DateComponents()
    switch unit {
    case "year": components.year = amount
    case "month": components.month = amount
    case "week": components.weekOfMonth = amount
    case "day": components.day = amount
    case "hour": components.hour = amount
    case "minute": components.minute = amount
    case "second": components.second = amount
    default: return ""
    }
    let rawLocale = options.locale?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
    let tag = rawLocale.isEmpty ? resolveDeviceLocaleTag() : canonicalBcp47LanguageTag(rawLocale)
    let formatter = RelativeDateTimeFormatter()
    formatter.locale = Locale(identifier: tag.isEmpty ? "en-US" : tag)
    formatter.dateTimeStyle = options.numeric == "auto" ? .named : .numeric
    switch options.style {
    case "short": formatter.unitsStyle = .short
    case "narrow": formatter.unitsStyle = .abbreviated
    default: formatter.unitsStyle = .full
    }
    return formatter.localizedString(from: components)
  }

  public func formatList(items: [String], options: ListFormatOptions) -> String {
    if items.isEmpty { return "" }
    let rawLocale = options.locale?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
    let tag = rawLocale.isEmpty ? resolveDeviceLocaleTag() : canonicalBcp47LanguageTag(rawLocale)
    let locale = Locale(identifier: tag.isEmpty ? "en-US" : tag)
    if options.listType == "unit" {
      // Foundation has no unit list type; core's fallback handles it.
      return ""
    }
    let isOr = options.listType == "disjunction"
    switch options.style {
    case "short":
      return isOr
        ? items.formatted(.list(type: .or, width: .short).locale(locale))
        : items.formatted(.list(type: .and, width: .short).locale(locale))
    case "narrow":
      return isOr
        ? items.formatted(.list(type: .or, width: .narrow).locale(locale))
        : items.formatted(.list(type: .and, width: .narrow).locale(locale))
    default:
      return isOr
        ? items.formatted(.list(type: .or, width: .standard).locale(locale))
        : items.formatted(.list(type: .and, width: .standard).locale(locale))
    }
  }

  private static func mapDateFormatterStyle(_ style: String) -> DateFormatter.Style {
    switch style.lowercased() {
    case "full": return .full
    case "long": return .long
    case "medium": return .medium
    case "short": return .short
    default: return .none
    }
  }

  private static func buildDateSkeleton(_ options: DateTimeFormatOptions) -> String {
    var skeleton = ""
    switch (options.weekday ?? "").lowercased() {
    case "long": skeleton += "EEEE"
    case "narrow": skeleton += "EEEEE"
    case "short": skeleton += "EEE"
    default: break
    }
    switch (options.year ?? "").lowercased() {
    case "2-digit": skeleton += "yy"
    case "numeric": skeleton += "y"
    default: break
    }
    switch (options.month ?? "").lowercased() {
    case "2-digit": skeleton += "MM"
    case "numeric": skeleton += "M"
    case "narrow": skeleton += "MMMMM"
    case "short": skeleton += "MMM"
    case "long": skeleton += "MMMM"
    default: break
    }
    switch (options.day ?? "").lowercased() {
    case "2-digit": skeleton += "dd"
    case "numeric": skeleton += "d"
    default: break
    }
    let hourOpt = (options.hour ?? "").lowercased()
    if hourOpt == "2-digit" || hourOpt == "numeric" {
      let twoDigit = hourOpt == "2-digit"
      switch options.hour12 {
      case true: skeleton += twoDigit ? "hh" : "h"
      case false: skeleton += twoDigit ? "HH" : "H"
      default: skeleton += twoDigit ? "jj" : "j"
      }
    }
    switch (options.minute ?? "").lowercased() {
    case "2-digit": skeleton += "mm"
    case "numeric": skeleton += "m"
    default: break
    }
    switch (options.second ?? "").lowercased() {
    case "2-digit": skeleton += "ss"
    case "numeric": skeleton += "s"
    default: break
    }
    return skeleton
  }

  private static func resolveUnitSuffix(unit: String, unitDisplay: String, value: Double) -> String
  {
    let isPlural = abs(value) != 1.0
    if unitDisplay == "long" {
      switch unit {
      case "kilometer": return isPlural ? "kilometers" : "kilometer"
      case "meter": return isPlural ? "meters" : "meter"
      case "centimeter": return isPlural ? "centimeters" : "centimeter"
      case "millimeter": return isPlural ? "millimeters" : "millimeter"
      case "mile": return isPlural ? "miles" : "mile"
      case "second": return isPlural ? "seconds" : "second"
      case "millisecond": return isPlural ? "milliseconds" : "millisecond"
      case "minute": return isPlural ? "minutes" : "minute"
      case "hour": return isPlural ? "hours" : "hour"
      case "day": return isPlural ? "days" : "day"
      case "kilogram": return isPlural ? "kilograms" : "kilogram"
      case "gram": return isPlural ? "grams" : "gram"
      case "pound": return isPlural ? "pounds" : "pound"
      case "celsius": return "degrees Celsius"
      case "fahrenheit": return "degrees Fahrenheit"
      case "percent": return "percent"
      case "byte": return isPlural ? "bytes" : "byte"
      case "kilobyte": return isPlural ? "kilobytes" : "kilobyte"
      case "megabyte": return isPlural ? "megabytes" : "megabyte"
      case "gigabyte": return isPlural ? "gigabytes" : "gigabyte"
      default: return unit
      }
    }
    switch unit {
    case "kilometer": return "km"
    case "meter": return "m"
    case "centimeter": return "cm"
    case "millimeter": return "mm"
    case "mile": return "mi"
    case "second": return "s"
    case "millisecond": return "ms"
    case "minute": return "min"
    case "hour": return unitDisplay == "narrow" ? "h" : "hr"
    case "day": return unitDisplay == "narrow" ? "d" : (isPlural ? "days" : "day")
    case "kilogram": return "kg"
    case "gram": return "g"
    case "pound": return "lb"
    case "celsius": return "°C"
    case "fahrenheit": return "°F"
    case "percent": return "%"
    case "byte": return unitDisplay == "narrow" ? "B" : "byte"
    case "kilobyte": return "KB"
    case "megabyte": return "MB"
    case "gigabyte": return "GB"
    default: return unit
    }
  }
}

/// Installs `FoundationLocaleFormatter.shared` on `stateStore` if no formatter is registered yet.
public func ensureFoundationLocaleFormatter(in stateStore: StateStore) {
  if !stateStore.hasLocaleFormatter() {
    stateStore.setLocaleFormatter(formatter: FoundationLocaleFormatter.shared)
  }
}

/// Ensures `sys.deviceLocale` reflects the device's primary BCP 47 language tag and seeds
/// `sys.locale` only as a fallback when the server response did not populate it.
public func ensureDeviceAndFallbackLocale(in stateStore: StateStore) {
  ensureFoundationLocaleFormatter(in: stateStore)
  let deviceLocale = resolveDeviceLocaleTag()
  if stateStore.getState(key: "sys.deviceLocale") != deviceLocale {
    stateStore.setState(key: "sys.deviceLocale", value: deviceLocale)
  }
  if (stateStore.getState(key: "sys.locale") ?? "").isEmpty {
    stateStore.setState(key: "sys.locale", value: deviceLocale)
  }
}

/// A cached 2xx resource response exactly as received: `contentType` and raw `body` bytes. A hit
/// is replayed through `StateStore.applyResourceResponse`, the same decoder the network path uses,
/// so a protobuf response is never re-encoded as JSON.
public struct CachedResource: Equatable, Sendable {
  public let url: String
  /// `url` resolved against the base URL when it was fetched: the server it came from. A
  /// relative `url` names a different server in a developer host's origin session (the base URL
  /// follows the session), so only a request resolving to the same absolute URL may replay it.
  public let resolvedURL: String?
  public let contentType: String?
  public let body: Data
  public let timestamp: TimeInterval

  public init(
    url: String, resolvedURL: String? = nil, contentType: String?, body: Data,
    timestamp: TimeInterval = Date().timeIntervalSince1970
  ) {
    self.url = url
    self.resolvedURL = resolvedURL
    self.contentType = contentType
    self.body = body
    self.timestamp = timestamp
  }

  /// Whether this entry answers a request for `requested` now: the same URL as written, resolving
  /// to the same server it was fetched from.
  public func answers(url requested: String) -> Bool {
    url == requested && resolvedURL == cacheResolvedURL(requested)
  }
}

/// `url` resolved against the current base URL, as the caches record and compare it.
func cacheResolvedURL(_ url: String) -> String? {
  RuntimeEnv.shared.resolve(url)?.absoluteString
}

/// Whether `resolvedURL` (an absolute URL a cache recorded) is on `origin` (`scheme://host:port`).
func isOnOrigin(_ resolvedURL: String?, _ origin: String) -> Bool {
  guard let resolvedURL, let url = URL(string: resolvedURL) else { return false }
  return aetherOrigin(of: url) == origin
}

/// Server response bodies keyed by resource id, for `fetchResource` re-use and tag-based
/// invalidation.
///
/// Bounded: at most `maxEntries` entries and `maxTotalBytes` of raw body bytes, evicting the
/// least recently *used* entry first -- a `get` counts as a use. A single body larger than the
/// byte budget is never cached (and evicts any stale entry under the same id). Previously an
/// unbounded dictionary that grew with every distinct resource the app ever fetched.
public final class ResourceCacheManager: @unchecked Sendable {
  public static let shared = ResourceCacheManager()

  static let maxEntries = 64
  static let maxTotalBytes = 8 * 1024 * 1024

  private struct Entry {
    var resource: CachedResource
    var bytes: Int
    /// Logical clock of the last `set`/`get`; the smallest value is the eviction victim.
    var lastUsed: UInt64
  }

  private var cache: [String: Entry] = [:]
  private var totalBytes = 0
  private var clock: UInt64 = 0
  private let lock = NSLock()

  /// Internal so tests can use an isolated instance; hosts share `shared`.
  internal init() {}

  public func get(resourceId: String) -> CachedResource? {
    lock.lock()
    defer { lock.unlock() }
    guard var entry = cache[resourceId] else { return nil }
    clock += 1
    entry.lastUsed = clock
    cache[resourceId] = entry
    return entry.resource
  }

  /// `resolvedURL` is the absolute URL the body was fetched from; nil resolves `url` now.
  public func set(
    resourceId: String,
    url: String,
    resolvedURL: String? = nil,
    contentType: String?,
    body: Data,
    timestamp: TimeInterval = Date().timeIntervalSince1970
  ) {
    guard !resourceId.isEmpty else { return }
    let resolvedURL = resolvedURL ?? cacheResolvedURL(url)
    let bytes = body.count
    lock.lock()
    defer { lock.unlock() }
    if let old = cache.removeValue(forKey: resourceId) {
      totalBytes -= old.bytes
    }
    guard bytes <= Self.maxTotalBytes else { return }
    clock += 1
    cache[resourceId] = Entry(
      resource: CachedResource(
        url: url, resolvedURL: resolvedURL, contentType: contentType, body: body,
        timestamp: timestamp),
      bytes: bytes,
      lastUsed: clock)
    totalBytes += bytes
    evictLocked()
  }

  /// Evicts least recently used entries until both bounds hold. The scan is linear in the
  /// number of entries, which is capped at `maxEntries`.
  private func evictLocked() {
    while cache.count > Self.maxEntries || totalBytes > Self.maxTotalBytes {
      guard let victim = cache.min(by: { $0.value.lastUsed < $1.value.lastUsed }) else { return }
      cache.removeValue(forKey: victim.key)
      totalBytes -= victim.value.bytes
    }
  }

  /// Removes every entry whose id matches `tagPattern` and returns what was removed. Glob only:
  /// `*` is the sole wildcard, anchored at both ends; server-supplied patterns are never compiled
  /// as raw regular expressions. `COMMAND_TYPE_INVALIDATE_RESOURCES` uses
  /// `invalidate(where:)` with the core's matcher, which also matches the resource's tags.
  public func invalidate(tagPattern: String) -> [(resourceId: String, url: String)] {
    guard !tagPattern.isEmpty else { return [] }
    let glob = GlobRegexCache.shared
    return invalidate(where: { glob.matches(glob: tagPattern, $0) })
  }

  /// Removes every entry whose resource id `matches` accepts and returns what was removed.
  public func invalidate(where matches: (String) -> Bool) -> [(resourceId: String, url: String)] {
    lock.lock()
    defer { lock.unlock() }
    var evicted: [(resourceId: String, url: String)] = []
    for (resId, entry) in cache where matches(resId) {
      evicted.append((resourceId: resId, url: entry.resource.url))
    }
    for item in evicted {
      if let removed = cache.removeValue(forKey: item.resourceId) {
        totalBytes -= removed.bytes
      }
    }
    return evicted
  }

  /// Drops every entry fetched from `origin` (`scheme://host:port`). A developer host calls this
  /// when it closes that origin's session, so nothing the session fetched outlives it.
  public func evict(origin: String) {
    lock.lock()
    defer { lock.unlock() }
    for (resId, entry) in cache where isOnOrigin(entry.resource.resolvedURL, origin) {
      cache.removeValue(forKey: resId)
      totalBytes -= entry.bytes
    }
  }

  /// Removes the entry for exactly `resourceId`, if any.
  public func evict(resourceId: String) {
    lock.lock()
    defer { lock.unlock() }
    if let removed = cache.removeValue(forKey: resourceId) {
      totalBytes -= removed.bytes
    }
  }

  public func clear() {
    lock.lock()
    defer { lock.unlock() }
    cache.removeAll()
    totalBytes = 0
  }

  /// Current number of entries. Internal for tests.
  internal var count: Int {
    lock.lock()
    defer { lock.unlock() }
    return cache.count
  }

  /// Current total body bytes. Internal for tests.
  internal var totalBodyBytes: Int {
    lock.lock()
    defer { lock.unlock() }
    return totalBytes
  }
}

public class Router: @unchecked Sendable {
  public static let shared = Router()
  private let lock = NSLock()
  private var _history: [String] = []
  private var _forwardStack: [String] = []

  public var history: [String] {
    get {
      lock.lock()
      defer { lock.unlock() }
      return _history
    }
    set {
      lock.lock()
      defer { lock.unlock() }
      _history = newValue
    }
  }

  public var forwardStack: [String] {
    get {
      lock.lock()
      defer { lock.unlock() }
      return _forwardStack
    }
    set {
      lock.lock()
      defer { lock.unlock() }
      _forwardStack = newValue
    }
  }

  public var currentRoute: String? {
    lock.lock()
    defer { lock.unlock() }
    return _history.last
  }

  public init(initialHistory: [String] = []) {
    self._history = initialHistory
  }

  public func push(_ route: String) {
    lock.lock()
    defer { lock.unlock() }
    _history.append(route)
    _forwardStack.removeAll()
  }

  @discardableResult
  public func pop() -> String? {
    lock.lock()
    defer { lock.unlock() }
    guard !_history.isEmpty else { return nil }
    let popped = _history.removeLast()
    _forwardStack.append(popped)
    return popped
  }

  @discardableResult
  public func forward() -> Bool {
    lock.lock()
    defer { lock.unlock() }
    guard let next = _forwardStack.popLast() else { return false }
    _history.append(next)
    return true
  }

  /// Atomically makes `route` the current route: replaces `history.last` when there is one, and
  /// pushes otherwise. Replacing leaves the forward stack alone; the push clears it, as `push`
  /// does. This is the single-lock form of the NAVIGATE `replace` branch.
  public func replaceLast(with route: String) {
    lock.lock()
    defer { lock.unlock() }
    if _history.isEmpty {
      _history.append(route)
      _forwardStack.removeAll()
    } else {
      _history[_history.count - 1] = route
    }
  }

  /// Atomically replaces `history.last` with `route`. Returns `false`, changing nothing, when the
  /// history is empty.
  @discardableResult
  public func replaceLastIfPresent(with route: String) -> Bool {
    lock.lock()
    defer { lock.unlock() }
    guard !_history.isEmpty else { return false }
    _history[_history.count - 1] = route
    return true
  }

  public func clear() {
    lock.lock()
    defer { lock.unlock() }
    _history.removeAll()
    _forwardStack.removeAll()
  }
}

/// Which `Router` keeps the host-driven history for a canvas, looked up by its `StateStore`.
///
/// NAVIGATE runs in free functions that only see the canvas's state store, so the store is the
/// key, as for `RouteTrustRegistry`. A canvas registers the router it was given; a store nobody
/// registered uses `Router.shared`, so a host with one canvas behaves as before. A developer
/// host gives each origin session a router of its own, so the session's screens never land in
/// the host's history.
public final class RouterRegistry: @unchecked Sendable {
  public static let shared = RouterRegistry()
  private let lock = NSLock()
  // Weak keys: an entry goes away with its store.
  private let entries = NSMapTable<StateStore, Router>.weakToStrongObjects()

  /// Makes `router` the history for actions dispatched against `stateStore`.
  public func register(_ router: Router, for stateStore: StateStore) {
    lock.lock()
    defer { lock.unlock() }
    entries.setObject(router, forKey: stateStore)
  }

  public func unregister(_ stateStore: StateStore) {
    lock.lock()
    defer { lock.unlock() }
    entries.removeObject(forKey: stateStore)
  }

  /// The router registered for `stateStore`, or `Router.shared`.
  public func router(for stateStore: StateStore) -> Router {
    lock.lock()
    defer { lock.unlock() }
    return entries.object(forKey: stateStore) ?? .shared
  }
}

/// Presents platform dialogs and share sheets from the active window.
@MainActor
enum CanvasPresenter {
  #if canImport(UIKit)
    static func keyRootViewController() -> UIViewController? {
      let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
      let scene = scenes.first(where: { $0.activationState == .foregroundActive }) ?? scenes.first
      guard let scene = scene else { return nil }
      let window = scene.windows.first(where: { $0.isKeyWindow }) ?? scene.windows.first
      return window?.rootViewController
    }

    static func topViewController() -> UIViewController? {
      guard var top = keyRootViewController() else { return nil }
      while let presented = top.presentedViewController {
        top = presented
      }
      return top
    }

    /// Presents `controller` on the main actor from the top-most view controller.
    nonisolated static func present(_ controller: UIViewController) {
      onMainActor {
        topViewController()?.present(controller, animated: true)
      }
    }
  #endif

  /// Test seam: intercepts `presentShareSheet` in headless unit tests so tests can inspect
  /// materialized items, filenames, and bytes without requiring a live `UIWindowScene`.
  nonisolated(unsafe) internal static var shareSheetTestHandler:
    ((_ items: [Any], _ subject: String, _ dialogTitle: String) -> Void)? = nil

  /// Builds and presents a share sheet.
  nonisolated static func presentShareSheet(
    items: [Any], subject: String, dialogTitle: String, cleanupDirectory: URL? = nil
  ) {
    nonisolated(unsafe) let transferredItems = items
    onMainActor {
      if let handler = shareSheetTestHandler {
        handler(transferredItems, subject, dialogTitle)
        return
      }
      #if canImport(UIKit)
        guard let presenter = topViewController() else {
          if let dir = cleanupDirectory {
            try? FileManager.default.removeItem(at: dir)
          }
          return
        }
        var activityItems = transferredItems
        if !subject.isEmpty {
          activityItems.append(ShareSubjectItemSource(subject: subject))
        }
        let activityVC = UIActivityViewController(
          activityItems: activityItems, applicationActivities: nil)
        if !dialogTitle.isEmpty {
          activityVC.title = dialogTitle
        }
        if let popover = activityVC.popoverPresentationController {
          popover.sourceView = presenter.view
          popover.sourceRect = CGRect(
            x: presenter.view.bounds.midX,
            y: presenter.view.bounds.midY,
            width: 0,
            height: 0
          )
          popover.permittedArrowDirections = []
        }
        if let dir = cleanupDirectory {
          activityVC.completionWithItemsHandler = { _, _, _, _ in
            try? FileManager.default.removeItem(at: dir)
          }
        }
        presenter.present(activityVC, animated: true)
      #elseif canImport(AppKit)
        guard
          let window = NSApplication.shared.keyWindow ?? NSApplication.shared.windows.first,
          let contentView = window.contentView
        else {
          if let dir = cleanupDirectory {
            try? FileManager.default.removeItem(at: dir)
          }
          return
        }
        let picker = NSSharingServicePicker(items: transferredItems)
        picker.show(relativeTo: contentView.bounds, of: contentView, preferredEdge: .minY)
      #endif
    }
  }
}

#if canImport(UIKit)
  /// Wraps a raster image file for `UIActivityViewController`: advertising `UIImage` as the
  /// placeholder guarantees the system "Save Image" action appears, while AirDrop / Mail / Files
  /// receive the materialized file `URL` to preserve filename and lossless bytes.
  final class ShareImageItemSource: NSObject, UIActivityItemSource, @unchecked Sendable {
    let image: UIImage
    let fileURL: URL
    let filename: String

    init(image: UIImage, fileURL: URL, filename: String) {
      self.image = image
      self.fileURL = fileURL
      self.filename = filename
    }

    func activityViewControllerPlaceholderItem(_ activityViewController: UIActivityViewController)
      -> Any
    {
      image
    }

    func activityViewController(
      _ activityViewController: UIActivityViewController,
      itemForActivityType activityType: UIActivity.ActivityType?
    ) -> Any? {
      if activityType == .saveToCameraRoll {
        return image
      }
      return fileURL
    }

    func activityViewController(
      _ activityViewController: UIActivityViewController,
      subjectForActivityType activityType: UIActivity.ActivityType?
    ) -> String {
      filename
    }
  }

  /// Supplies the share sheet subject line without contributing a visible item.
  final class ShareSubjectItemSource: NSObject, UIActivityItemSource {
    private let subject: String

    init(subject: String) {
      self.subject = subject
    }

    func activityViewControllerPlaceholderItem(_ activityViewController: UIActivityViewController)
      -> Any
    {
      ""
    }

    func activityViewController(
      _ activityViewController: UIActivityViewController,
      itemForActivityType activityType: UIActivity.ActivityType?
    ) -> Any? {
      nil
    }

    func activityViewController(
      _ activityViewController: UIActivityViewController,
      subjectForActivityType activityType: UIActivity.ActivityType?
    ) -> String {
      subject
    }
  }
#endif

func applyWindowMetadataTitle(_ title: String) {
  onMainActor {
    #if canImport(UIKit)
      guard let rootVC = CanvasPresenter.keyRootViewController() else { return }
      rootVC.title = title
      CanvasPresenter.topViewController()?.title = title
    #elseif canImport(AppKit)
      if let window = NSApplication.shared.keyWindow ?? NSApplication.shared.windows.first {
        window.title = title
      }
    #endif
  }
}

/// One `COMMAND_TYPE_INVOKE_HOST_FUNCTION` call, with its `args` already evaluated to strings (the
/// store's representation; structured values are JSON text).
public struct HostFunctionCall: @unchecked Sendable {
  public let functionID: String
  public let instanceID: String
  public let args: [String: String]
  /// Opaque message bytes of type `payloadType`, e.g. a serialized app command.
  public let payload: Data
  public let payloadType: String
  /// With `InvokeHostFunctionParams.pass_event`: the dispatch-time `$event` payload as a
  /// serialized `LiteralStruct` (STATE_SEMANTICS.md §10); empty otherwise.
  public var event: Data = Data()
  /// `ObjectIdentifier` of the store of the surface that dispatched the call, or nil when the call
  /// didn't come from a surface. The registry is process-wide, so a host with several surfaces uses
  /// it to tell which one called.
  public var storeID: ObjectIdentifier? = nil
  /// The store of the surface that dispatched the call, or nil when the call didn't come from a
  /// surface. Mirrors Android's `HostFunctionCall.stateStore` so async host functions can read and
  /// update the calling surface's state directly.
  public var stateStore: StateStore? = nil
  /// Original JSON object payload passed to script `Aether.host(id, args)`, or empty when invoked
  /// declaratively without JSON arguments. Lets handlers distinguish `null` from `"null"` and
  /// non-string values from stringified entries in `args`.
  public var rawArgsJson: String = ""

  public init(
    functionID: String,
    instanceID: String,
    args: [String: String],
    payload: Data,
    payloadType: String,
    event: Data = Data(),
    storeID: ObjectIdentifier? = nil,
    stateStore: StateStore? = nil,
    rawArgsJson: String = ""
  ) {
    self.functionID = functionID
    self.instanceID = instanceID
    self.args = args
    self.payload = payload
    self.payloadType = payloadType
    self.event = event
    self.storeID = storeID
    self.stateStore = stateStore
    self.rawArgsJson = rawArgsJson
  }
}

/// A function the host app exposes to layouts. Called on the dispatching thread; a handler that
/// needs the main actor or I/O hops itself. It may return a serialized `StateDelta`, which the
/// client applies like a server delta, or nil.
public typealias HostFunction = @Sendable (HostFunctionCall) -> Data?

/// Result of an `AsyncHostFunction`: optional JSON text resolved by `await Aether.host(...)` in
/// scripts (capped at 256 KiB UTF-8) and optional serialized `StateDelta` bytes applied before the
/// script Promise resolves.
public struct HostFunctionReply: Hashable, Sendable {
  public var resultJson: String?
  public var stateDelta: Data?

  public init(resultJson: String? = nil, stateDelta: Data? = nil) {
    self.resultJson = resultJson
    self.stateDelta = stateDelta
  }
}

/// An asynchronous function the host app exposes to scripts and layouts.
public typealias AsyncHostFunction =
  @Sendable (HostFunctionCall) async throws -> HostFunctionReply

/// The host functions `INVOKE_HOST_FUNCTION` commands and script `Aether.host(...)` calls can
/// reach, keyed by `function_id` (for example `app.feed.open`, or `<controller module>#<function>`).
/// Mirrors Android's `HostFunctionRegistry`.
///
/// A call to an id with no registration is logged and skipped (resolving `undefined` in scripts),
/// never an error, so a layout that names a function an older app does not have degrades to a no-op.
/// A function is callable from an untrusted route only when registered with `allowUntrusted: true`:
/// a host function runs app code with app privileges, so a layout the client cannot vouch for does
/// not reach it by default.
public final class HostFunctionRegistry: @unchecked Sendable {
  public static let shared = HostFunctionRegistry()

  private enum Handler: Sendable {
    case sync(HostFunction)
    case async(AsyncHostFunction)
  }

  private struct Entry: Sendable {
    let handler: Handler
    let allowUntrusted: Bool
  }

  enum ResolvedHandler: Sendable {
    case unregistered
    case denied
    case sync(HostFunction)
    case async(AsyncHostFunction)
  }

  private var entries: [String: Entry] = [:]
  private let lock = NSLock()

  public func register(
    _ functionID: String, allowUntrusted: Bool = false, _ function: @escaping HostFunction
  ) {
    guard !functionID.isEmpty else { return }
    lock.lock()
    defer { lock.unlock() }
    entries[functionID] = Entry(handler: .sync(function), allowUntrusted: allowUntrusted)
  }

  /// Registers an asynchronous handler under `functionID`, replacing any existing sync or async
  /// registration for that id. `allowUntrusted` defaults to `false`.
  public func registerAsync(
    _ functionID: String, allowUntrusted: Bool = false, _ function: @escaping AsyncHostFunction
  ) {
    guard !functionID.isEmpty else { return }
    lock.lock()
    defer { lock.unlock() }
    entries[functionID] = Entry(handler: .async(function), allowUntrusted: allowUntrusted)
  }

  public func unregister(_ functionID: String) {
    lock.lock()
    defer { lock.unlock() }
    entries.removeValue(forKey: functionID)
  }

  public func isRegistered(_ functionID: String) -> Bool {
    lock.lock()
    defer { lock.unlock() }
    return entries[functionID] != nil
  }

  /// Whether a function is registered under `functionID` and may run for a route of `isTrusted`:
  /// what `invoke(_:isTrusted:)` would run. The MCP App host asks before it calls
  /// `mcp.readResource`, and resolves through the server when it may not.
  func isCallable(_ functionID: String, isTrusted: Bool) -> Bool {
    lock.lock()
    defer { lock.unlock() }
    guard let entry = entries[functionID] else { return false }
    return isTrusted || entry.allowUntrusted
  }

  /// Test hook: drops every registration.
  public func clear() {
    lock.lock()
    defer { lock.unlock() }
    entries.removeAll()
  }

  /// Resolves the registered handler under `functionID` and checks `isTrusted` outside execution.
  func resolve(_ functionID: String, isTrusted: Bool) -> ResolvedHandler {
    lock.lock()
    let entry = entries[functionID]
    lock.unlock()
    guard let entry else { return .unregistered }
    guard isTrusted || entry.allowUntrusted else { return .denied }
    switch entry.handler {
    case .sync(let fn): return .sync(fn)
    case .async(let fn): return .async(fn)
    }
  }

  /// Runs `call` if a synchronous function is registered under its id and may run for a route of
  /// `isTrusted`. Returns the handler's `StateDelta` bytes, or nil when nothing ran or it returned
  /// none. The handler runs outside the lock, so it may register or unregister functions.
  func invoke(_ call: HostFunctionCall, isTrusted: Bool) -> Data? {
    switch resolve(call.functionID, isTrusted: isTrusted) {
    case .unregistered:
      RuntimeEnv.shared.logger.warning(
        "INVOKE_HOST_FUNCTION: no host function registered for '\(call.functionID, privacy: .public)'"
      )
      return nil
    case .denied:
      RuntimeEnv.shared.logger.warning(
        "INVOKE_HOST_FUNCTION: '\(call.functionID, privacy: .public)' is not callable from an untrusted route"
      )
      return nil
    case .async:
      RuntimeEnv.shared.logger.warning(
        "INVOKE_HOST_FUNCTION: '\(call.functionID, privacy: .public)' is registered async and requires async dispatch"
      )
      return nil
    case .sync(let fn):
      return fn(call)
    }
  }
}
