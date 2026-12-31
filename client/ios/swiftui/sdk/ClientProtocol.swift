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

/// The protocol messages the iOS SDK reads, decoded without a protobuf runtime.
///
/// The iOS counterpart of Android's `ClientProtocol.kt`, and the reason the SDK library does not
/// link SwiftProtobuf. Every parse happens in the Rust core, in UPB: `aetherProtoToCursor`
/// (`core/src/proto_cursor.rs`) decodes a serialized message and re-encodes it in the compact
/// little-endian cursor format of `core/src/cursor_codec.rs`, and `UpbBinaryCursor` below reads
/// that cursor into plain Swift value types. Android reads the very same bytes over JNI, so the
/// two SDKs share one wire contract and one set of writers; a reader here must track its writer
/// in `cursor_codec.rs` field for field.
///
/// Member names follow SwiftProtobuf's spelling of the proto fields (`screenID`, `targetNodeID`,
/// `hasValueExpr`, oneof `payload` / `request` enums with the same case names), so code that used
/// the generated types reads the same against these.
///
/// The few messages the SDK *writes* are assembled in Rust as well: `ClientPluginResult` is
/// written as a cursor and encoded by `aetherPluginResultFromCursor`, and the route layout and
/// log batch envelopes come from `aetherRouteLayoutBytes` / `aetherClientLogBatch`.

/// Thrown by `init(serializedBytes:)` when the bytes do not parse as the message.
public struct ClientProtocolDecodingError: Error, Equatable {
  public let message: String
}

// MARK: - Cursor reader

/// Reads the cursor format of `core/src/cursor_codec.rs`: little-endian fixed-width numbers,
/// `bool` as one byte, strings and byte strings as an `i32` length followed by the bytes.
///
/// A truncated or otherwise malformed cursor never traps: every read past the end yields a zero
/// value and latches `isMalformed`, so a decode that went wrong is detected once at the end rather
/// than checked at every field.
struct UpbBinaryCursor {
  private let bytes: [UInt8]
  private var pos = 0
  private(set) var isMalformed = false

  init(_ data: Data) {
    self.bytes = [UInt8](data)
  }

  private mutating func take(_ count: Int) -> ArraySlice<UInt8>? {
    guard count >= 0, pos + count <= bytes.count else {
      isMalformed = true
      pos = bytes.count
      return nil
    }
    defer { pos += count }
    return bytes[pos..<(pos + count)]
  }

  private mutating func fixed<T: FixedWidthInteger>(_: T.Type) -> T {
    guard let slice = take(MemoryLayout<T>.size) else { return 0 }
    var value: T = 0
    for (shift, byte) in slice.enumerated() {
      value |= T(truncatingIfNeeded: byte) << (shift * 8)
    }
    return value
  }

  mutating func byte() -> UInt8 { take(1)?.first ?? 0 }
  mutating func bool() -> Bool { byte() != 0 }
  mutating func i32() -> Int32 { fixed(Int32.self) }
  mutating func i64() -> Int64 { fixed(Int64.self) }
  mutating func f32() -> Float { Float(bitPattern: fixed(UInt32.self)) }
  mutating func f64() -> Double { Double(bitPattern: fixed(UInt64.self)) }

  /// A count prefix, clamped so a corrupt count cannot drive a huge loop.
  mutating func count() -> Int {
    let n = Int(i32())
    guard n >= 0, n <= bytes.count - pos else {
      if n != 0 { isMalformed = true }
      return 0
    }
    return n
  }

  mutating func data() -> Data {
    let n = Int(i32())
    guard n > 0 else { return Data() }
    guard let slice = take(n) else { return Data() }
    return Data(slice)
  }

  mutating func str() -> String {
    let n = Int(i32())
    guard n > 0 else { return "" }
    guard let slice = take(n) else { return "" }
    return String(decoding: slice, as: UTF8.self)
  }

  /// `bool has` followed by the value when present.
  mutating func optional<T>(_ read: (inout UpbBinaryCursor) -> T) -> T? {
    return bool() ? read(&self) : nil
  }

  mutating func list<T>(_ read: (inout UpbBinaryCursor) -> T) -> [T] {
    let n = count()
    var out: [T] = []
    out.reserveCapacity(n)
    for _ in 0..<n {
      out.append(read(&self))
      if isMalformed { break }
    }
    return out
  }
}

/// Runs `read` over the cursor Rust produced for `bytes`, failing when the bytes do not parse as
/// `kind` or the cursor is malformed.
func decodeClientMessage<T>(
  _ kind: ProtoCursorKind, _ bytes: Data, _ read: (inout UpbBinaryCursor) -> T
) throws -> T {
  guard let cursorBytes = aetherProtoToCursor(kind: kind, bytes: bytes) else {
    throw ClientProtocolDecodingError(message: "not a serialized \(kind)")
  }
  var cursor = UpbBinaryCursor(cursorBytes)
  let value = read(&cursor)
  if cursor.isMalformed {
    throw ClientProtocolDecodingError(message: "malformed \(kind) cursor")
  }
  return value
}

/// `Int32` wire number -> mirrored enum, falling back to the zero case like SwiftProtobuf's
/// default for an unset field.
@inline(__always)
func clientEnum<E: RawRepresentable>(_ raw: Int32, _ fallback: E) -> E where E.RawValue == Int32 {
  return E(rawValue: raw) ?? fallback
}

// MARK: - CEL expressions

/// A `google.api.expr.v1alpha1.Expr`.
///
/// `rawBytes` is the serialized message, exactly what `AotEngine.evaluateAst(astBytes:)` takes,
/// and is also what identity is defined over. `exprKind` decodes the shapes the renderer inspects
/// directly -- constants, identifiers, selects and calls; lists, structs and comprehensions are
/// `.other` (their reads are walked in Rust, see `aetherExprReads`).
public struct ClientExpr: Hashable, Sendable {
  public indirect enum OneOf_ExprKind: Hashable, Sendable {
    case constExpr(ClientConstant)
    case identExpr(Ident)
    case selectExpr(Select)
    case callExpr(Call)
    /// A list, struct or comprehension.
    case other
  }

  public struct Ident: Hashable, Sendable {
    public var name: String = ""
    public init(name: String = "") { self.name = name }
  }

  public struct Select: Hashable, Sendable {
    public var operand: ClientExpr { _operand ?? ClientExpr() }
    public var hasOperand: Bool { _operand != nil }
    public var field: String = ""
    public var testOnly: Bool = false
    var _operand: ClientExpr?
  }

  public struct Call: Hashable, Sendable {
    public var target: ClientExpr { _target ?? ClientExpr() }
    public var hasTarget: Bool { _target != nil }
    public var function: String = ""
    public var args: [ClientExpr] = []
    var _target: ClientExpr?
  }

  public var rawBytes: Data = Data()
  public var exprKind: OneOf_ExprKind? = nil

  public init() {}

  public init(serializedBytes bytes: Data) throws {
    self = try decodeClientMessage(.expr, bytes) { ClientExpr(cursor: &$0) }
  }

  /// The serialized `Expr`; named after the SwiftProtobuf method it replaces.
  public func serializedData() throws -> Data { rawBytes }

  init(cursor c: inout UpbBinaryCursor) {
    rawBytes = c.data()
    switch c.byte() {
    case 1: exprKind = .constExpr(ClientConstant(cursor: &c))
    case 2: exprKind = .identExpr(Ident(name: c.str()))
    case 3:
      var select = Select()
      select._operand = c.optional { ClientExpr(cursor: &$0) }
      select.field = c.str()
      select.testOnly = c.bool()
      exprKind = .selectExpr(select)
    case 4:
      var call = Call()
      call._target = c.optional { ClientExpr(cursor: &$0) }
      call.function = c.str()
      call.args = c.list { ClientExpr(cursor: &$0) }
      exprKind = .callExpr(call)
    default:
      exprKind = rawBytes.isEmpty ? nil : .other
    }
  }

  public static func == (lhs: ClientExpr, rhs: ClientExpr) -> Bool {
    return lhs.rawBytes == rhs.rawBytes
  }

  public func hash(into hasher: inout Hasher) {
    hasher.combine(rawBytes)
  }
}

/// A CEL `Constant`.
public struct ClientConstant: Hashable, Sendable {
  public enum OneOf_ConstantKind: Hashable, Sendable {
    case nullValue
    case boolValue(Bool)
    case int64Value(Int64)
    case uint64Value(UInt64)
    case doubleValue(Double)
    case stringValue(String)
  }

  public var constantKind: OneOf_ConstantKind? = nil

  public init(constantKind: OneOf_ConstantKind? = nil) { self.constantKind = constantKind }

  init(cursor c: inout UpbBinaryCursor) {
    switch c.byte() {
    case 1: constantKind = .nullValue
    case 2: constantKind = .boolValue(c.bool())
    case 3: constantKind = .int64Value(c.i64())
    case 4: constantKind = .uint64Value(UInt64(bitPattern: c.i64()))
    case 5: constantKind = .doubleValue(c.f64())
    case 6: constantKind = .stringValue(c.str())
    default: constantKind = nil
    }
  }
}

// MARK: - Literal values

/// A `LiteralValue`: at most one of the typed members is set.
public struct ClientLiteralValue: Hashable, Sendable {
  public struct List: Hashable, Sendable {
    public var items: [ClientLiteralValue] = []
    public init(items: [ClientLiteralValue] = []) { self.items = items }
  }

  public struct Struct: Hashable, Sendable {
    public var fields: [String: ClientLiteralValue] = [:]
    public init(fields: [String: ClientLiteralValue] = [:]) { self.fields = fields }
  }

  var _stringValue: String?
  var _doubleValue: Double?
  var _boolValue: Bool?
  var _intValue: Int64?
  var _listValue: List?
  var _structValue: Struct?

  public init() {}

  public init(serializedBytes bytes: Data) throws {
    self = try decodeClientMessage(.literalValue, bytes) { ClientLiteralValue(cursor: &$0) }
  }

  public var hasStringValue: Bool { _stringValue != nil }
  public var stringValue: String {
    get { _stringValue ?? "" }
    set { _stringValue = newValue }
  }
  public var hasDoubleValue: Bool { _doubleValue != nil }
  public var doubleValue: Double {
    get { _doubleValue ?? 0 }
    set { _doubleValue = newValue }
  }
  public var hasBoolValue: Bool { _boolValue != nil }
  public var boolValue: Bool {
    get { _boolValue ?? false }
    set { _boolValue = newValue }
  }
  public var hasIntValue: Bool { _intValue != nil }
  public var intValue: Int64 {
    get { _intValue ?? 0 }
    set { _intValue = newValue }
  }
  public var hasListValue: Bool { _listValue != nil }
  public var listValue: List {
    get { _listValue ?? List() }
    set { _listValue = newValue }
  }
  public var hasStructValue: Bool { _structValue != nil }
  public var structValue: Struct {
    get { _structValue ?? Struct() }
    set { _structValue = newValue }
  }

  init(cursor c: inout UpbBinaryCursor) {
    _stringValue = c.optional { $0.str() }
    _doubleValue = c.optional { $0.f64() }
    _boolValue = c.optional { $0.bool() }
    _intValue = c.optional { $0.i64() }
    _listValue = c.optional { List(items: $0.list { ClientLiteralValue(cursor: &$0) }) }
    _structValue = c.optional { Struct(fields: readLiteralMap(&$0)) }
  }
}

private func readLiteralMap(_ c: inout UpbBinaryCursor) -> [String: ClientLiteralValue] {
  var out: [String: ClientLiteralValue] = [:]
  for _ in 0..<c.count() {
    let key = c.str()
    out[key] = ClientLiteralValue(cursor: &c)
    if c.isMalformed { break }
  }
  return out
}

private func readStringMap(_ c: inout UpbBinaryCursor) -> [String: String] {
  var out: [String: String] = [:]
  for _ in 0..<c.count() {
    let key = c.str()
    out[key] = c.str()
    if c.isMalformed { break }
  }
  return out
}

// MARK: - Command parameters

public struct ClientSetStateParams: Hashable, Sendable {
  public var key: String = ""
  var _value: ClientLiteralValue?
  var _valueExpr: ClientExpr?
  public var keyExpr: ClientExpr? = nil
  public init() {}
  public var hasValue: Bool { _value != nil }
  public var value: ClientLiteralValue {
    get { _value ?? ClientLiteralValue() }
    set { _value = newValue }
  }
  public var hasValueExpr: Bool { _valueExpr != nil }
  public var valueExpr: ClientExpr {
    get { _valueExpr ?? ClientExpr() }
    set { _valueExpr = newValue }
  }
}

public struct ClientToggleStateParams: Hashable, Sendable {
  public var key: String = ""
  public init() {}
}

public struct ClientNavigateParams: Hashable, Sendable {
  public var screenID: String = ""
  var _screenIDExpr: ClientExpr?
  public var replace: Bool = false
  public var historyDelta: Int32 = 0
  public var prefetchStrategy: PrefetchStrategy = .unspecified
  public var transition: ScreenTransition = .unspecified
  public init() {}
  public var hasScreenIDExpr: Bool { _screenIDExpr != nil }
  public var screenIDExpr: ClientExpr {
    get { _screenIDExpr ?? ClientExpr() }
    set { _screenIDExpr = newValue }
  }
}

public struct ClientDelayedCommandParams: Hashable, Sendable {
  public var delayMs: Int32 = 0
  var _command: ClientCommand?
  public var delayMsExpr: ClientExpr? = nil
  public init() {}
  public var hasCommand: Bool { _command != nil }
  public var command: ClientCommand {
    get { _command ?? ClientCommand() }
    set { _command = newValue }
  }
}

public struct ClientParallelCommandParams: Hashable, Sendable {
  public var commands: [ClientCommand] = []
  public var onSuccess: [ClientCommand] = []
  public var onError: [ClientCommand] = []
  public var errorStateKey: String = ""
  public init() {}
}

public struct ClientServerActionParams: Hashable, Sendable {
  public var url: String = ""
  public var params: [String: ClientLiteralValue] = [:]
  public var targetStateKey: String = ""
  public var onSuccess: [ClientCommand] = []
  public var onError: [ClientCommand] = []
  public var errorStateKey: String = ""
  var _optimisticState: ClientExpr?
  public var rollbackOnError: Bool = false
  public var rollbackID: String = ""
  public var targetBinding: String = ""
  public var encType: FormEncType = .unspecified
  /// `ActionTransport` number (`layout.proto`); 0 / 1 = HTTP+JSON, 2 = gRPC.
  public var mobileTransport: Int32 = 0
  /// `/package.Service/Method` when `mobileTransport` is gRPC.
  public var grpcPath: String = ""
  /// Origin the gRPC call goes to; empty means the configured server base URL.
  public var endpointOrigin: String = ""
  /// Per-call deadline in milliseconds; 0 means none.
  public var timeoutMs: Int32 = 0
  public var responseMode: Int32 = 0
  public var method: Int32 = 0
  public var urlExpr: ClientExpr? = nil
  public var paramsExpr: ClientExpr? = nil
  public var headersExpr: ClientExpr? = nil
  public var bodyExpr: ClientExpr? = nil
  public var responseBinding: String = ""
  public var httpErrorsSucceed: Bool = false
  public var responseAsText: Bool = false
  /// `EndpointAuth` number (`layout.proto`): 0 = none, 1 = cookie, 2 = bearer, 3 = session. The
  /// request still carries credentials only where `aetherux_client_auth_attachment` allows.
  public var auth: Int32 = 0
  public init() {}
  public var hasOptimisticState: Bool { _optimisticState != nil }
  public var optimisticState: ClientExpr {
    get { _optimisticState ?? ClientExpr() }
    set { _optimisticState = newValue }
  }
}

public struct ClientFetchResourceParams: Hashable, Sendable {
  public var resourceID: String = ""
  public var url: String = ""
  public var forceRefetch: Bool = false
  public var urlExpr: ClientExpr? = nil
  public var targetBinding: String = ""
  public var onSuccess: [ClientCommand] = []
  public var onError: [ClientCommand] = []
  public var errorStateKey: String = ""
  public init() {}
}

public struct ClientInvalidateResourcesParams: Hashable, Sendable {
  public var tagPattern: String = ""
  public var tagPatternExpr: ClientExpr? = nil
  public init() {}
}

public struct ClientFocusNodeParams: Hashable, Sendable {
  public var targetNodeID: String = ""
  public var selectAll: Bool = false
  public var targetNodeIdExpr: ClientExpr? = nil
  public init() {}
}

public struct ClientBlurNodeParams: Hashable, Sendable {
  public var targetNodeID: String = ""
  public var targetNodeIdExpr: ClientExpr? = nil
  public init() {}
}

public struct ClientScrollIntoViewParams: Hashable, Sendable {
  public var targetNodeID: String = ""
  public var animated: Bool = false
  public var alignBlock: String = ""
  public var targetNodeIdExpr: ClientExpr? = nil
  public init() {}
}

public struct ClientScrollNodeParams: Hashable, Sendable {
  public var targetNodeID: String = ""
  public var x: Float = 0
  public var y: Float = 0
  public var deltaX: Float = 0
  public var deltaY: Float = 0
  public var relative: Bool = false
  public var animated: Bool = false
  /// `item_index`: a logical item to scroll to; nil when unset.
  public var itemIndex: Int32? = nil
  /// `item_index_expr`: wins over `itemIndex`.
  public var itemIndexExpr: ClientExpr? = nil
  /// "start" | "center" | "end" | "nearest"; empty is the snap alignment, else start.
  public var align: String = ""
  public var autoAdvanceIntervalMs: Int32 = 0
  public var autoAdvanceLoop: Bool = false
  public var autoAdvanceCancelOnInteraction: Bool = true
  public var durationMs: Int32? = nil
  public var targetNodeIdExpr: ClientExpr? = nil
  public var xExpr: ClientExpr? = nil
  public var yExpr: ClientExpr? = nil
  public init() {}
  /// Whether this scrolls to a logical item rather than an offset.
  public var targetsItem: Bool {
    itemIndex != nil || !(itemIndexExpr?.rawBytes.isEmpty ?? true)
  }
}

public struct ClientMediaControlParams: Hashable, Sendable {
  public var targetNodeID: String = ""
  public var command: MediaCommand = .play
  public var seekTimeSeconds: Float = 0
  public var muted: Bool = false
  public var volume: Float = 0
  public var playbackRate: Float = 1
  public var targetNodeIdExpr: ClientExpr? = nil
  public var seekTimeSecondsExpr: ClientExpr? = nil
  public var mutedExpr: ClientExpr? = nil
  public var volumeExpr: ClientExpr? = nil
  public var playbackRateExpr: ClientExpr? = nil
  public init() {}
}

public struct ClientDialogParams: Hashable, Sendable {
  /// `DialogParams.DialogType`.
  public enum DialogType: Int32, Sendable {
    case alert = 0
    case confirm = 1
    case custom = 2
  }

  var _dialogType: DialogType?
  public var targetNodeID: String = ""
  public var open: Bool = false
  public var modal: Bool = false
  public var message: String = ""
  public var title: String = ""
  public var targetStateKey: String = ""
  public var targetBinding: String = ""
  /// Empty is the platform's "OK".
  public var confirmLabel: String = ""
  /// Empty is the platform's "Cancel".
  public var cancelLabel: String = ""
  /// Run after the result key is written, on confirm (ALERT: OK).
  public var onConfirm: [ClientCommand] = []
  /// Run after the result key is written, on cancel or dismissal.
  public var onCancel: [ClientCommand] = []
  /// `DialogParams.presentation` as its enum number (close-top-most with an empty target).
  public var presentation: Int32 = 0
  public var messageExpr: ClientExpr? = nil
  public var titleExpr: ClientExpr? = nil
  public init() {}
  public var hasDialogType: Bool { _dialogType != nil }
  public var dialogType: DialogType {
    get { _dialogType ?? .alert }
    set { _dialogType = newValue }
  }
}

public struct ClientToggleClassParams: Hashable, Sendable {
  public var targetNodeID: String = ""
  public var className: String = ""
  var _toggle: Bool?
  public var targetNodeIdExpr: ClientExpr? = nil
  public var classNameExpr: ClientExpr? = nil
  public init() {}
  public var hasToggle: Bool { _toggle != nil }
  public var toggle: Bool {
    get { _toggle ?? false }
    set { _toggle = newValue }
  }
}

public struct ClientSetMetadataParams: Hashable, Sendable {
  public var title: String = ""
  public var titleExpr: ClientExpr? = nil
  public init() {}
}

public struct ClientHapticParams: Hashable, Sendable {
  public var pattern: HapticPattern = .selection
  public var durationMs: Int32 = 0
  public var intensity: Float = 0
  public init() {}
}

public struct ClientClipboardParams: Hashable, Sendable {
  /// `ClipboardParams.Action`.
  public enum Action: Int32, Sendable {
    case read = 0
    case write = 1
  }

  public var action: Action = .read
  public var text: String = ""
  public var targetStateKey: String = ""
  public var targetBinding: String = ""
  public var textExpr: ClientExpr? = nil
  public var onSuccess: [ClientCommand] = []
  public var onError: [ClientCommand] = []
  public var errorStateKey: String = ""
  public init() {}
}

public struct ClientShareFile: Hashable, Sendable {
  public var filename: String = ""
  public var mimeType: String = ""
  public var data: Data = Data()
  public var url: String = ""
  public var filenameExpr: ClientExpr? = nil
  public var mimeTypeExpr: ClientExpr? = nil
  public var dataExpr: ClientExpr? = nil
  public var urlExpr: ClientExpr? = nil
  public init() {}
}

public struct ClientShareParams: Hashable, Sendable {
  public var title: String = ""
  public var text: String = ""
  public var url: String = ""
  public var dialogTitle: String = ""
  public var titleExpr: ClientExpr? = nil
  public var textExpr: ClientExpr? = nil
  public var urlExpr: ClientExpr? = nil
  public var dialogTitleExpr: ClientExpr? = nil
  public var files: [ClientShareFile] = []
  public var blobID: String = ""
  public init() {}
}

public struct ClientCameraParams: Hashable, Sendable {
  /// `CameraParams.Action`.
  public enum Action: Int32, Sendable {
    case scanQr = 0
    case capturePhoto = 1
    case pickImage = 2
    case requestPermission = 3
  }

  /// `CameraParams.Facing`.
  public enum Facing: Int32, Sendable {
    case `default` = 0
    case back = 1
    case front = 2
  }

  public var action: Action = .scanQr
  public var targetStateKey: String = ""
  public var facing: Facing = .default
  public var quality: Float = 0
  public var allowEditing: Bool = false
  public var targetBinding: String = ""
  /// Runs after the result is written (STATE_SEMANTICS.md §19).
  public var onSuccess: [ClientCommand] = []
  /// Runs after the error message is written to `errorStateKey`; "Cancelled" on dismissal.
  public var onError: [ClientCommand] = []
  public var errorStateKey: String = ""
  public init() {}
}

public struct ClientSerializeFormParams: Hashable, Sendable {
  public var formNodeID: String = ""
  public var targetBinding: String = ""
  public var targetStateKey: String = ""
  public init() {}
}

public struct ClientBatchParams: Hashable, Sendable {
  public var commands: [ClientCommand] = []
  public init() {}
}

/// `ConditionalParams`: `condition` is evaluated once at dispatch; `thenCommands` run iff it is
/// `true`, `elseCommands` otherwise (an evaluation error included). STATE_SEMANTICS.md §18.
/// `SetTimerParams` (STATE_SEMANTICS.md §11.2): runs `commands` after the interval and, with
/// `repeat`, every interval until cancelled. A non-empty id replaces the active timer with it.
public struct ClientSetTimerParams: Hashable, Sendable {
  public var timerID: String = ""
  var _timerIDExpr: ClientExpr?
  public var intervalMs: Int32 = 0
  var _intervalMsExpr: ClientExpr?
  public var `repeat`: Bool = false
  public var commands: [ClientCommand] = []
  public init() {}
  public var hasTimerIDExpr: Bool { _timerIDExpr != nil }
  public var timerIDExpr: ClientExpr {
    get { _timerIDExpr ?? ClientExpr() }
    set { _timerIDExpr = newValue }
  }
  public var hasIntervalMsExpr: Bool { _intervalMsExpr != nil }
  public var intervalMsExpr: ClientExpr {
    get { _intervalMsExpr ?? ClientExpr() }
    set { _intervalMsExpr = newValue }
  }
}

/// `CancelTimerParams`: cancels the active timer with the evaluated id.
public struct ClientCancelTimerParams: Hashable, Sendable {
  public var timerID: String = ""
  var _timerIDExpr: ClientExpr?
  public init() {}
  public var hasTimerIDExpr: Bool { _timerIDExpr != nil }
  public var timerIDExpr: ClientExpr {
    get { _timerIDExpr ?? ClientExpr() }
    set { _timerIDExpr = newValue }
  }
}

/// `ForEachParams`: runs `commands` once per element of `listExpr`'s list (at most 256), with
/// `itemBinding` (and `indexBinding`, when set) added to the row scope.
public struct ClientForEachParams: Hashable, Sendable {
  var _listExpr: ClientExpr?
  public var itemBinding: String = ""
  public var indexBinding: String = ""
  public var commands: [ClientCommand] = []
  public init() {}
  public var hasListExpr: Bool { _listExpr != nil }
  public var listExpr: ClientExpr {
    get { _listExpr ?? ClientExpr() }
    set { _listExpr = newValue }
  }
}

/// One `LetBinding`: `name` bound to `valueExpr`'s value.
public struct ClientLetBinding: Hashable, Sendable {
  public var name: String = ""
  var _valueExpr: ClientExpr?
  public init() {}
  public var hasValueExpr: Bool { _valueExpr != nil }
  public var valueExpr: ClientExpr {
    get { _valueExpr ?? ClientExpr() }
    set { _valueExpr = newValue }
  }
}

/// `LetParams`: runs `commands` with `bindings` added to the row scope, in order.
public struct ClientLetParams: Hashable, Sendable {
  public var bindings: [ClientLetBinding] = []
  public var commands: [ClientCommand] = []
  public init() {}
}

/// `AuthParams`: authentication lifecycle command (`STATE_SEMANTICS.md` §22).
public struct ClientAuthParams: Hashable, Sendable {
  public enum Op: Int32, Hashable, Sendable {
    case signIn = 0
    case signOut = 1
    case switchAccount = 2
    case refresh = 3
  }
  public var op: Op = .signIn
  public var accountID: String = ""
  var _accountIdExpr: ClientExpr?
  public var loginHint: String = ""
  public var onSuccess: [ClientCommand] = []
  public var onError: [ClientCommand] = []
  public init() {}
  public var hasAccountIdExpr: Bool { _accountIdExpr != nil }
  public var accountIdExpr: ClientExpr {
    get { _accountIdExpr ?? ClientExpr() }
    set { _accountIdExpr = newValue }
  }
}

/// `NotificationsParams`: push notification permission & registration command (`STATE_SEMANTICS.md` §25).
public struct ClientNotificationsParams: Hashable, Sendable {
  public enum Op: Int32, Hashable, Sendable {
    case requestPermission = 0
    case register = 1
    case unregister = 2
  }
  public var op: Op = .requestPermission
  public var onSuccess: [ClientCommand] = []
  public var onError: [ClientCommand] = []
  public init() {}
}

public struct ClientConditionalParams: Hashable, Sendable {
  var _condition: ClientExpr?
  public var thenCommands: [ClientCommand] = []
  public var elseCommands: [ClientCommand] = []
  public init() {}
  public var hasCondition: Bool { _condition != nil }
  public var condition: ClientExpr {
    get { _condition ?? ClientExpr() }
    set { _condition = newValue }
  }
}

public struct ClientSetLocaleParams: Hashable, Sendable {
  public var locale: String = ""
  var _localeExpr: ClientExpr?
  public init() {}
  public var hasLocaleExpr: Bool { _localeExpr != nil }
  public var localeExpr: ClientExpr {
    get { _localeExpr ?? ClientExpr() }
    set { _localeExpr = newValue }
  }
}

public struct ClientPatchEntitiesParams: Hashable, Sendable {
  public var rawBytes: Data = Data()
  public init(rawBytes: Data = Data()) {
    self.rawBytes = rawBytes
  }
}

/// `InvokeHostFunctionParams`: a call to a function the host app registered by id
/// (`HostFunctionRegistry`). `args` are CEL expressions evaluated at dispatch; `payload` is an
/// opaque message of type `payloadType`.
public struct ClientInvokeHostFunctionParams: Hashable, Sendable {
  public var functionID: String = ""
  public var instanceID: String = ""
  public var args: [String: ClientExpr] = [:]
  public var payload: Data = Data()
  public var payloadType: String = ""
  /// `pass_event`: hand the dispatch-time `$event` to the host as the arg "$event".
  public var passEvent: Bool = false
  public init() {}

  /// `cursor_codec::write_invoke_host_function_params`.
  init(cursor c: inout UpbBinaryCursor) {
    functionID = c.str()
    instanceID = c.str()
    let count = Int(c.i32())
    for _ in 0..<max(count, 0) {
      let key = c.str()
      args[key] = ClientExpr(cursor: &c)
    }
    payload = c.data()
    payloadType = c.str()
    passEvent = c.bool()
  }
}

extension ClientSetStateParams {
  init(cursor c: inout UpbBinaryCursor) {
    key = c.str()
    _value = c.optional { ClientLiteralValue(cursor: &$0) }
    _valueExpr = c.optional { ClientExpr(cursor: &$0) }
    keyExpr = c.optional { ClientExpr(cursor: &$0) }
  }
}

extension ClientNavigateParams {
  init(cursor c: inout UpbBinaryCursor) {
    screenID = c.str()
    _screenIDExpr = c.optional { ClientExpr(cursor: &$0) }
    replace = c.bool()
    historyDelta = c.i32()
    prefetchStrategy = clientEnum(c.i32(), .unspecified)
    transition = clientEnum(c.i32(), .unspecified)
  }
}

extension ClientServerActionParams {
  init(cursor c: inout UpbBinaryCursor) {
    url = c.str()
    params = readLiteralMap(&c)
    targetStateKey = c.str()
    onSuccess = c.list { ClientCommand(cursor: &$0) }
    onError = c.list { ClientCommand(cursor: &$0) }
    errorStateKey = c.str()
    _optimisticState = c.optional { ClientExpr(cursor: &$0) }
    rollbackOnError = c.bool()
    rollbackID = c.str()
    targetBinding = c.str()
    encType = clientEnum(c.i32(), .unspecified)
    mobileTransport = c.i32()
    grpcPath = c.str()
    endpointOrigin = c.str()
    timeoutMs = c.i32()
    responseMode = c.i32()
    method = c.i32()
    urlExpr = c.optional { ClientExpr(cursor: &$0) }
    paramsExpr = c.optional { ClientExpr(cursor: &$0) }
    headersExpr = c.optional { ClientExpr(cursor: &$0) }
    bodyExpr = c.optional { ClientExpr(cursor: &$0) }
    responseBinding = c.str()
    httpErrorsSucceed = c.bool()
    responseAsText = c.bool()
    auth = c.i32()
  }
}

extension ClientFocusNodeParams {
  init(cursor c: inout UpbBinaryCursor) {
    targetNodeID = c.str()
    selectAll = c.bool()
    targetNodeIdExpr = c.optional { ClientExpr(cursor: &$0) }
  }
}

extension ClientScrollIntoViewParams {
  init(cursor c: inout UpbBinaryCursor) {
    targetNodeID = c.str()
    animated = c.bool()
    alignBlock = c.str()
    targetNodeIdExpr = c.optional { ClientExpr(cursor: &$0) }
  }
}

extension ClientScrollNodeParams {
  init(cursor c: inout UpbBinaryCursor) {
    targetNodeID = c.str()
    x = c.f32()
    y = c.f32()
    deltaX = c.f32()
    deltaY = c.f32()
    relative = c.bool()
    animated = c.bool()
    itemIndex = c.optional { $0.i32() }
    itemIndexExpr = c.optional { ClientExpr(cursor: &$0) }
    align = c.str()
    autoAdvanceIntervalMs = c.i32()
    autoAdvanceLoop = c.bool()
    autoAdvanceCancelOnInteraction = c.bool()
    durationMs = c.optional { $0.i32() }
    targetNodeIdExpr = c.optional { ClientExpr(cursor: &$0) }
    xExpr = c.optional { ClientExpr(cursor: &$0) }
    yExpr = c.optional { ClientExpr(cursor: &$0) }
  }
}

extension ClientMediaControlParams {
  init(cursor c: inout UpbBinaryCursor) {
    targetNodeID = c.str()
    command = clientEnum(c.i32(), .play)
    seekTimeSeconds = c.f32()
    muted = c.bool()
    volume = c.f32()
    playbackRate = c.f32()
    targetNodeIdExpr = c.optional { ClientExpr(cursor: &$0) }
    seekTimeSecondsExpr = c.optional { ClientExpr(cursor: &$0) }
    mutedExpr = c.optional { ClientExpr(cursor: &$0) }
    volumeExpr = c.optional { ClientExpr(cursor: &$0) }
    playbackRateExpr = c.optional { ClientExpr(cursor: &$0) }
  }
}

extension ClientDialogParams {
  init(cursor c: inout UpbBinaryCursor) {
    _dialogType = c.optional { clientEnum($0.i32(), DialogType.alert) }
    targetNodeID = c.str()
    open = c.bool()
    modal = c.bool()
    message = c.str()
    title = c.str()
    targetStateKey = c.str()
    targetBinding = c.str()
    confirmLabel = c.str()
    cancelLabel = c.str()
    onConfirm = c.list { ClientCommand(cursor: &$0) }
    onCancel = c.list { ClientCommand(cursor: &$0) }
    presentation = c.i32()
    messageExpr = c.optional { ClientExpr(cursor: &$0) }
    titleExpr = c.optional { ClientExpr(cursor: &$0) }
  }
}

extension ClientToggleClassParams {
  init(cursor c: inout UpbBinaryCursor) {
    targetNodeID = c.str()
    className = c.str()
    _toggle = c.optional { $0.bool() }
    targetNodeIdExpr = c.optional { ClientExpr(cursor: &$0) }
    classNameExpr = c.optional { ClientExpr(cursor: &$0) }
  }
}

extension ClientHapticParams {
  init(cursor c: inout UpbBinaryCursor) {
    pattern = clientEnum(c.i32(), .selection)
    durationMs = c.i32()
    intensity = c.f32()
  }
}

extension ClientClipboardParams {
  init(cursor c: inout UpbBinaryCursor) {
    action = clientEnum(c.i32(), .read)
    text = c.str()
    targetStateKey = c.str()
    targetBinding = c.str()
    textExpr = c.optional { ClientExpr(cursor: &$0) }
    onSuccess = c.list { ClientCommand(cursor: &$0) }
    onError = c.list { ClientCommand(cursor: &$0) }
    errorStateKey = c.str()
  }
}

extension ClientShareFile {
  init(cursor c: inout UpbBinaryCursor) {
    filename = c.str()
    mimeType = c.str()
    data = c.data()
    url = c.str()
    filenameExpr = c.optional { ClientExpr(cursor: &$0) }
    mimeTypeExpr = c.optional { ClientExpr(cursor: &$0) }
    dataExpr = c.optional { ClientExpr(cursor: &$0) }
    urlExpr = c.optional { ClientExpr(cursor: &$0) }
  }
}

extension ClientShareParams {
  init(cursor c: inout UpbBinaryCursor) {
    title = c.str()
    text = c.str()
    url = c.str()
    dialogTitle = c.str()
    titleExpr = c.optional { ClientExpr(cursor: &$0) }
    textExpr = c.optional { ClientExpr(cursor: &$0) }
    urlExpr = c.optional { ClientExpr(cursor: &$0) }
    dialogTitleExpr = c.optional { ClientExpr(cursor: &$0) }
    files = c.list { ClientShareFile(cursor: &$0) }
    blobID = c.str()
  }
}

extension ClientCameraParams {
  init(cursor c: inout UpbBinaryCursor) {
    action = clientEnum(c.i32(), .scanQr)
    targetStateKey = c.str()
    facing = clientEnum(c.i32(), .default)
    quality = c.f32()
    allowEditing = c.bool()
    targetBinding = c.str()
    onSuccess = c.list { ClientCommand(cursor: &$0) }
    onError = c.list { ClientCommand(cursor: &$0) }
    errorStateKey = c.str()
  }
}

extension ClientSetLocaleParams {
  init(cursor c: inout UpbBinaryCursor) {
    locale = c.str()
    _localeExpr = c.optional { ClientExpr(cursor: &$0) }
  }
}

// MARK: - Commands and actions

/// A typed `Command`.
public struct ClientCommand: Hashable, Sendable {
  public indirect enum OneOf_Payload: Hashable, Sendable {
    case setStateParams(ClientSetStateParams)
    case toggleStateParams(ClientToggleStateParams)
    case navigateParams(ClientNavigateParams)
    case delayedCommandParams(ClientDelayedCommandParams)
    case parallelCommandParams(ClientParallelCommandParams)
    case serverActionParams(ClientServerActionParams)
    case fetchResourceParams(ClientFetchResourceParams)
    case invalidateResourcesParams(ClientInvalidateResourcesParams)
    case focusNodeParams(ClientFocusNodeParams)
    case blurNodeParams(ClientBlurNodeParams)
    case scrollIntoViewParams(ClientScrollIntoViewParams)
    case scrollNodeParams(ClientScrollNodeParams)
    case mediaControlParams(ClientMediaControlParams)
    case dialogParams(ClientDialogParams)
    case toggleClassParams(ClientToggleClassParams)
    case setMetadataParams(ClientSetMetadataParams)
    case hapticParams(ClientHapticParams)
    case clipboardParams(ClientClipboardParams)
    case shareParams(ClientShareParams)
    case cameraParams(ClientCameraParams)
    case serializeFormParams(ClientSerializeFormParams)
    case batchParams(ClientBatchParams)
    case setLocaleParams(ClientSetLocaleParams)
    case patchEntitiesParams(ClientPatchEntitiesParams)
    case invokeHostFunctionParams(ClientInvokeHostFunctionParams)
    case conditionalParams(ClientConditionalParams)
    case setTimerParams(ClientSetTimerParams)
    case cancelTimerParams(ClientCancelTimerParams)
    case forEachParams(ClientForEachParams)
    case letParams(ClientLetParams)
    case authParams(ClientAuthParams)
    case notificationsParams(ClientNotificationsParams)
  }

  public var type: CommandType = .setState
  public var payload: OneOf_Payload? = nil
  public var once: Bool = false
  public var onceKey: ClientExpr? = nil

  public var hasOnceKey: Bool { !(onceKey?.rawBytes.isEmpty ?? true) }

  public init() {}

  public init(serializedBytes bytes: Data) throws {
    self = try decodeClientMessage(.command, bytes) { ClientCommand(cursor: &$0) }
  }

  init(cursor c: inout UpbBinaryCursor) {
    type = clientEnum(c.i32(), .setState)
    switch c.byte() {
    case 1: payload = .setStateParams(ClientSetStateParams(cursor: &c))
    case 2:
      var p = ClientToggleStateParams()
      p.key = c.str()
      payload = .toggleStateParams(p)
    case 3: payload = .navigateParams(ClientNavigateParams(cursor: &c))
    case 4:
      var p = ClientDelayedCommandParams()
      p.delayMs = c.i32()
      p._command = c.optional { ClientCommand(cursor: &$0) }
      p.delayMsExpr = c.optional { ClientExpr(cursor: &$0) }
      payload = .delayedCommandParams(p)
    case 5:
      var p = ClientParallelCommandParams()
      p.commands = c.list { ClientCommand(cursor: &$0) }
      p.onSuccess = c.list { ClientCommand(cursor: &$0) }
      p.onError = c.list { ClientCommand(cursor: &$0) }
      p.errorStateKey = c.str()
      payload = .parallelCommandParams(p)
    case 6: payload = .serverActionParams(ClientServerActionParams(cursor: &c))
    case 7:
      var p = ClientFetchResourceParams()
      p.resourceID = c.str()
      p.url = c.str()
      p.forceRefetch = c.bool()
      p.urlExpr = c.optional { ClientExpr(cursor: &$0) }
      p.targetBinding = c.str()
      p.onSuccess = c.list { ClientCommand(cursor: &$0) }
      p.onError = c.list { ClientCommand(cursor: &$0) }
      p.errorStateKey = c.str()
      payload = .fetchResourceParams(p)
    case 8:
      var p = ClientInvalidateResourcesParams()
      p.tagPattern = c.str()
      p.tagPatternExpr = c.optional { ClientExpr(cursor: &$0) }
      payload = .invalidateResourcesParams(p)
    case 9: payload = .focusNodeParams(ClientFocusNodeParams(cursor: &c))
    case 10:
      var p = ClientBlurNodeParams()
      p.targetNodeID = c.str()
      p.targetNodeIdExpr = c.optional { ClientExpr(cursor: &$0) }
      payload = .blurNodeParams(p)
    case 11: payload = .scrollIntoViewParams(ClientScrollIntoViewParams(cursor: &c))
    case 12: payload = .scrollNodeParams(ClientScrollNodeParams(cursor: &c))
    case 13: payload = .mediaControlParams(ClientMediaControlParams(cursor: &c))
    case 14: payload = .dialogParams(ClientDialogParams(cursor: &c))
    case 15: payload = .toggleClassParams(ClientToggleClassParams(cursor: &c))
    case 16:
      var p = ClientSetMetadataParams()
      p.title = c.str()
      p.titleExpr = c.optional { ClientExpr(cursor: &$0) }
      payload = .setMetadataParams(p)
    case 17: payload = .hapticParams(ClientHapticParams(cursor: &c))
    case 18: payload = .clipboardParams(ClientClipboardParams(cursor: &c))
    case 19: payload = .shareParams(ClientShareParams(cursor: &c))
    case 20: payload = .cameraParams(ClientCameraParams(cursor: &c))
    case 21:
      var p = ClientSerializeFormParams()
      p.formNodeID = c.str()
      p.targetBinding = c.str()
      p.targetStateKey = c.str()
      payload = .serializeFormParams(p)
    case 22:
      var p = ClientBatchParams()
      p.commands = c.list { ClientCommand(cursor: &$0) }
      payload = .batchParams(p)
    case 23: payload = .setLocaleParams(ClientSetLocaleParams(cursor: &c))
    case 24: payload = .patchEntitiesParams(ClientPatchEntitiesParams(rawBytes: c.data()))
    case 25: payload = .invokeHostFunctionParams(ClientInvokeHostFunctionParams(cursor: &c))
    case 26:
      // `cursor_codec::write_command`: nullable condition, then both lists.
      var p = ClientConditionalParams()
      p._condition = c.optional { ClientExpr(cursor: &$0) }
      p.thenCommands = c.list { ClientCommand(cursor: &$0) }
      p.elseCommands = c.list { ClientCommand(cursor: &$0) }
      payload = .conditionalParams(p)
    case 27:
      // `cursor_codec::write_command`: id, nullable id expr, interval, nullable interval expr,
      // repeat, commands.
      var p = ClientSetTimerParams()
      p.timerID = c.str()
      p._timerIDExpr = c.optional { ClientExpr(cursor: &$0) }
      p.intervalMs = c.i32()
      p._intervalMsExpr = c.optional { ClientExpr(cursor: &$0) }
      p.repeat = c.bool()
      p.commands = c.list { ClientCommand(cursor: &$0) }
      payload = .setTimerParams(p)
    case 28:
      var p = ClientCancelTimerParams()
      p.timerID = c.str()
      p._timerIDExpr = c.optional { ClientExpr(cursor: &$0) }
      payload = .cancelTimerParams(p)
    case 29:
      // `cursor_codec::write_command`: nullable list expr, item, index, commands.
      var p = ClientForEachParams()
      p._listExpr = c.optional { ClientExpr(cursor: &$0) }
      p.itemBinding = c.str()
      p.indexBinding = c.str()
      p.commands = c.list { ClientCommand(cursor: &$0) }
      payload = .forEachParams(p)
    case 30:
      // `cursor_codec::write_command`: i32 count, per binding name and nullable expr, then
      // commands.
      var p = ClientLetParams()
      p.bindings = c.list { cur in
        var b = ClientLetBinding()
        b.name = cur.str()
        b._valueExpr = cur.optional { ClientExpr(cursor: &$0) }
        return b
      }
      p.commands = c.list { ClientCommand(cursor: &$0) }
      payload = .letParams(p)
    case 31:
      // `cursor_codec::write_command`: i32 op, str account_id, nullable account_id_expr,
      // str login_hint, on_success commands, on_error commands.
      var p = ClientAuthParams()
      p.op = ClientAuthParams.Op(rawValue: c.i32()) ?? .signIn
      p.accountID = c.str()
      p._accountIdExpr = c.optional { ClientExpr(cursor: &$0) }
      p.loginHint = c.str()
      p.onSuccess = c.list { ClientCommand(cursor: &$0) }
      p.onError = c.list { ClientCommand(cursor: &$0) }
      payload = .authParams(p)
    case 32:
      // `cursor_codec::write_command`: i32 op, on_success commands, on_error commands.
      var p = ClientNotificationsParams()
      p.op = ClientNotificationsParams.Op(rawValue: c.i32()) ?? .requestPermission
      p.onSuccess = c.list { ClientCommand(cursor: &$0) }
      p.onError = c.list { ClientCommand(cursor: &$0) }
      payload = .notificationsParams(p)
    default: payload = nil
    }
    once = c.bool()
    onceKey = c.optional { ClientExpr(cursor: &$0) }
  }

  // Oneof accessors in SwiftProtobuf's shape: reading an unset case yields its default, writing
  // one selects it.

  public var setStateParams: ClientSetStateParams {
    get {
      if case .setStateParams(let v)? = payload { return v }
      return .init()
    }
    set { payload = .setStateParams(newValue) }
  }
  public var toggleStateParams: ClientToggleStateParams {
    get {
      if case .toggleStateParams(let v)? = payload { return v }
      return .init()
    }
    set { payload = .toggleStateParams(newValue) }
  }
  public var navigateParams: ClientNavigateParams {
    get {
      if case .navigateParams(let v)? = payload { return v }
      return .init()
    }
    set { payload = .navigateParams(newValue) }
  }
  public var delayedCommandParams: ClientDelayedCommandParams {
    get {
      if case .delayedCommandParams(let v)? = payload { return v }
      return .init()
    }
    set { payload = .delayedCommandParams(newValue) }
  }
  public var parallelCommandParams: ClientParallelCommandParams {
    get {
      if case .parallelCommandParams(let v)? = payload { return v }
      return .init()
    }
    set { payload = .parallelCommandParams(newValue) }
  }
  public var serverActionParams: ClientServerActionParams {
    get {
      if case .serverActionParams(let v)? = payload { return v }
      return .init()
    }
    set { payload = .serverActionParams(newValue) }
  }
  public var fetchResourceParams: ClientFetchResourceParams {
    get {
      if case .fetchResourceParams(let v)? = payload { return v }
      return .init()
    }
    set { payload = .fetchResourceParams(newValue) }
  }
  public var invalidateResourcesParams: ClientInvalidateResourcesParams {
    get {
      if case .invalidateResourcesParams(let v)? = payload { return v }
      return .init()
    }
    set { payload = .invalidateResourcesParams(newValue) }
  }
  public var focusNodeParams: ClientFocusNodeParams {
    get {
      if case .focusNodeParams(let v)? = payload { return v }
      return .init()
    }
    set { payload = .focusNodeParams(newValue) }
  }
  public var blurNodeParams: ClientBlurNodeParams {
    get {
      if case .blurNodeParams(let v)? = payload { return v }
      return .init()
    }
    set { payload = .blurNodeParams(newValue) }
  }
  public var scrollIntoViewParams: ClientScrollIntoViewParams {
    get {
      if case .scrollIntoViewParams(let v)? = payload { return v }
      return .init()
    }
    set { payload = .scrollIntoViewParams(newValue) }
  }
  public var scrollNodeParams: ClientScrollNodeParams {
    get {
      if case .scrollNodeParams(let v)? = payload { return v }
      return .init()
    }
    set { payload = .scrollNodeParams(newValue) }
  }
  public var mediaControlParams: ClientMediaControlParams {
    get {
      if case .mediaControlParams(let v)? = payload { return v }
      return .init()
    }
    set { payload = .mediaControlParams(newValue) }
  }
  public var dialogParams: ClientDialogParams {
    get {
      if case .dialogParams(let v)? = payload { return v }
      return .init()
    }
    set { payload = .dialogParams(newValue) }
  }
  public var toggleClassParams: ClientToggleClassParams {
    get {
      if case .toggleClassParams(let v)? = payload { return v }
      return .init()
    }
    set { payload = .toggleClassParams(newValue) }
  }
  public var setMetadataParams: ClientSetMetadataParams {
    get {
      if case .setMetadataParams(let v)? = payload { return v }
      return .init()
    }
    set { payload = .setMetadataParams(newValue) }
  }
  public var hapticParams: ClientHapticParams {
    get {
      if case .hapticParams(let v)? = payload { return v }
      return .init()
    }
    set { payload = .hapticParams(newValue) }
  }
  public var clipboardParams: ClientClipboardParams {
    get {
      if case .clipboardParams(let v)? = payload { return v }
      return .init()
    }
    set { payload = .clipboardParams(newValue) }
  }
  public var shareParams: ClientShareParams {
    get {
      if case .shareParams(let v)? = payload { return v }
      return .init()
    }
    set { payload = .shareParams(newValue) }
  }
  public var cameraParams: ClientCameraParams {
    get {
      if case .cameraParams(let v)? = payload { return v }
      return .init()
    }
    set { payload = .cameraParams(newValue) }
  }
  public var serializeFormParams: ClientSerializeFormParams {
    get {
      if case .serializeFormParams(let v)? = payload { return v }
      return .init()
    }
    set { payload = .serializeFormParams(newValue) }
  }
  public var batchParams: ClientBatchParams {
    get {
      if case .batchParams(let v)? = payload { return v }
      return .init()
    }
    set { payload = .batchParams(newValue) }
  }
  public var setLocaleParams: ClientSetLocaleParams {
    get {
      if case .setLocaleParams(let v)? = payload { return v }
      return .init()
    }
    set { payload = .setLocaleParams(newValue) }
  }
  public var patchEntitiesParams: ClientPatchEntitiesParams {
    get {
      if case .patchEntitiesParams(let v)? = payload { return v }
      return .init()
    }
    set { payload = .patchEntitiesParams(newValue) }
  }
  public var invokeHostFunctionParams: ClientInvokeHostFunctionParams {
    get {
      if case .invokeHostFunctionParams(let v)? = payload { return v }
      return .init()
    }
    set { payload = .invokeHostFunctionParams(newValue) }
  }
  public var conditionalParams: ClientConditionalParams {
    get {
      if case .conditionalParams(let v)? = payload { return v }
      return .init()
    }
    set { payload = .conditionalParams(newValue) }
  }
  public var setTimerParams: ClientSetTimerParams {
    get {
      if case .setTimerParams(let v)? = payload { return v }
      return .init()
    }
    set { payload = .setTimerParams(newValue) }
  }
  public var cancelTimerParams: ClientCancelTimerParams {
    get {
      if case .cancelTimerParams(let v)? = payload { return v }
      return .init()
    }
    set { payload = .cancelTimerParams(newValue) }
  }
  public var forEachParams: ClientForEachParams {
    get {
      if case .forEachParams(let v)? = payload { return v }
      return .init()
    }
    set { payload = .forEachParams(newValue) }
  }
  public var letParams: ClientLetParams {
    get {
      if case .letParams(let v)? = payload { return v }
      return .init()
    }
    set { payload = .letParams(newValue) }
  }
  public var authParams: ClientAuthParams {
    get {
      if case .authParams(let v)? = payload { return v }
      return .init()
    }
    set { payload = .authParams(newValue) }
  }
  public var notificationsParams: ClientNotificationsParams {
    get {
      if case .notificationsParams(let v)? = payload { return v }
      return .init()
    }
    set { payload = .notificationsParams(newValue) }
  }
}

/// A typed `Action`: a trigger and the commands (or legacy script) it runs.
public struct ClientAction: Hashable, Sendable {
  public var trigger: String = ""
  public var scriptPayload: String = ""
  public var commands: [ClientCommand] = []
  public var debounceMs: UInt32 = 0
  public var throttleMs: UInt32 = 0
  /// `Action.commands_ref`: evaluated at dispatch to command-table keys whose commands run after
  /// `commands` (`AotEngine.resolveCommandsRef`).
  public var commandsRef: ClientExpr? = nil
  /// `Action.row_scope`: a serialized `LiteralStruct` of the list-row loop variables the core
  /// stamped on the action when it mounted it inside a repeater; empty when none. Opaque here:
  /// handed back to the engine for `commands_ref` and `INVOKE_HOST_FUNCTION` args.
  public var rowScope: Data = Data()
  /// `Action.once`: fire at most once per node instance, or per `onceKey` for the session.
  public var once: Bool = false
  /// `Action.intersection_ratio`: visibility threshold in [0, 1].
  public var intersectionRatio: Float = 0
  /// `Action.intersection_direction` as its enum number (0 = the trigger's default).
  public var intersectionDirection: Int32 = 0
  /// `Action.dwell_ms`.
  public var dwellMs: UInt32 = 0
  /// `Action.intersection_exit_ratio`; nil when unset (use `intersectionRatio`).
  public var intersectionExitRatio: Float? = nil
  /// `Action.once_key`: evaluated at dispatch to the session dedupe key.
  public var onceKey: ClientExpr? = nil
  /// `Action.visibility_group` for onActive / onInactive.
  public var visibilityGroup: String = ""

  /// Whether the action carries a non-empty `commands_ref` (a typed handler even when it resolves
  /// to nothing at dispatch).
  public var hasCommandsRef: Bool { !(commandsRef?.rawBytes.isEmpty ?? true) }

  public var hasOnceKey: Bool { !(onceKey?.rawBytes.isEmpty ?? true) }

  public init() {}

  public init(serializedBytes bytes: Data) throws {
    self = try decodeClientMessage(.action, bytes) { ClientAction(cursor: &$0) }
  }

  init(cursor c: inout UpbBinaryCursor) {
    trigger = c.str()
    scriptPayload = c.str()
    commands = c.list { ClientCommand(cursor: &$0) }
    debounceMs = UInt32(bitPattern: c.i32())
    throttleMs = UInt32(bitPattern: c.i32())
    commandsRef = c.optional { ClientExpr(cursor: &$0) }
    rowScope = c.data()
    once = c.bool()
    intersectionRatio = c.f32()
    intersectionDirection = c.i32()
    dwellMs = UInt32(bitPattern: c.i32())
    let exitRatio = c.f32()
    intersectionExitRatio = exitRatio < 0 ? nil : exitRatio
    onceKey = c.optional { ClientExpr(cursor: &$0) }
    visibilityGroup = c.str()
  }
}

// MARK: - Plugin calls

/// A typed `PluginCall` queued by a script.
public struct ClientPluginCall: Hashable, Sendable {
  public struct RouterPushRequest: Hashable, Sendable {
    public var path: String = ""
    public var transition: ScreenTransition = .unspecified
    public init() {}
  }
  public struct RouterReplaceRequest: Hashable, Sendable {
    public var path: String = ""
    public var transition: ScreenTransition = .unspecified
    public init() {}
  }
  public struct RouterUpdateLocationRequest: Hashable, Sendable {
    public var search: String = ""
    public var hash: String = ""
    public var stateJson: String = "null"
    public var hasTitle: Bool = false
    public var title: String = ""
    public var replace: Bool = false
    public init() {}
  }
  public struct RouterLocationSubscribeRequest: Hashable, Sendable {
    public var subscriptionID: String = ""
    public init() {}
  }
  public struct RouterLocationUnsubscribeRequest: Hashable, Sendable {
    public var subscriptionID: String = ""
    public init() {}
  }
  public struct OpenUrlRequest: Hashable, Sendable {
    public var url: String = ""
    public init() {}
  }
  public struct BiometricAuthRequest: Hashable, Sendable {
    public var reason: String = ""
    public init() {}
  }
  public struct TimerSetRequest: Hashable, Sendable {
    public var delayMs: Int64 = 0
    public init() {}
  }
  public struct TimerClearRequest: Hashable, Sendable {
    public var timerID: String = ""
    public init() {}
  }
  public struct SecretHeaderRef: Hashable, Sendable {
    public var headerName: String = ""
    public var secretKey: String = ""
    public var prefix: String = ""
    public init() {}
  }
  public struct MultipartPart: Hashable, Sendable {
    public var name: String = ""
    public var value: String = ""
    public var blobID: String = ""
    public var filename: String = ""
    public init() {}
  }
  public struct BlobSubstitution: Hashable, Sendable {
    public var placeholder: String = ""
    public var blobID: String = ""
    public var encoding: String = ""
    public init() {}
  }
  public struct HttpFetchRequest: Hashable, Sendable {
    public var url: String = ""
    public var method: String = ""
    public var headers: [String: String] = [:]
    public var body: String = ""
    public var timeoutMs: UInt32 = 0
    public var maxBytes: UInt32 = 0
    public var requestID: String = ""
    public var cacheMode: String = ""
    public var secretHeaders: [SecretHeaderRef] = []
    public var responseType: String = ""
    public var bodyBlobID: String = ""
    public var bodyMultipart: [MultipartPart] = []
    public var bodyBlobSubstitutions: [BlobSubstitution] = []
    public init() {}
  }
  public struct SecureStorageSetRequest: Hashable, Sendable, CustomStringConvertible,
    CustomDebugStringConvertible
  {
    public var key: String = ""
    public var value: String = ""
    public var allowedHosts: [String] = []
    public init() {}
    public var description: String {
      "SecureStorageSetRequest(key: \(key), value: <redacted>, allowedHosts: \(allowedHosts))"
    }
    public var debugDescription: String { description }
  }
  public struct SecureStorageHasRequest: Hashable, Sendable {
    public var key: String = ""
    public init() {}
  }
  public struct SecureStorageRemoveRequest: Hashable, Sendable {
    public var key: String = ""
    public init() {}
  }
  public struct BlobStatRequest: Hashable, Sendable {
    public var blobID: String = ""
    public init() {}
  }
  public struct BlobReleaseRequest: Hashable, Sendable {
    public var blobID: String = ""
    public init() {}
  }
  public struct BlobUrlRequest: Hashable, Sendable {
    public var blobID: String = ""
    public init() {}
  }
  public struct HttpAbortRequest: Hashable, Sendable {
    public var requestID: String = ""
    public init() {}
  }
  public struct FilePickerRequest: Hashable, Sendable {
    public var mimeTypes: [String] = []
    public var multiple: Bool = false
    public var returnHandles: Bool = false
    public init() {}
  }
  public struct SseSubscribeRequest: Hashable, Sendable {
    public var subscriptionID: String = ""
    public var channels: [String] = []
    public var endpoint: String = ""
    public var noReconnect: Bool = false
    public init() {}
  }
  public struct SseUnsubscribeRequest: Hashable, Sendable {
    public var subscriptionID: String = ""
    public init() {}
  }
  public struct HostInvokeRequest: Hashable, Sendable {
    public var functionID: String = ""
    public var argsJson: String = ""
    public init() {}
  }
  public struct NodeMethodRequest: Hashable, Sendable {
    /// `NodeMethodRequest.Method`; an unknown wire number is kept rather than guessed into a
    /// real method.
    public enum Method: Hashable, Sendable {
      case nodeMethodBlur
      case nodeMethodClick
      case nodeMethodScrollIntoView
      case UNRECOGNIZED(Int32)

      init(rawValue: Int32) {
        switch rawValue {
        case 0: self = .nodeMethodBlur
        case 1: self = .nodeMethodClick
        case 2: self = .nodeMethodScrollIntoView
        default: self = .UNRECOGNIZED(rawValue)
        }
      }
    }

    public var targetNodeID: String = ""
    public var method: Method = .nodeMethodBlur
    var _scrollIntoView: ClientScrollIntoViewParams?
    public init() {}
    public var hasScrollIntoView: Bool { _scrollIntoView != nil }
    public var scrollIntoView: ClientScrollIntoViewParams {
      get { _scrollIntoView ?? ClientScrollIntoViewParams() }
      set { _scrollIntoView = newValue }
    }
  }

  public enum OneOf_Request: Hashable, Sendable {
    case routerPush(RouterPushRequest)
    case routerReplace(RouterReplaceRequest)
    case routerPop
    case routerReload
    case routerUpdateLocation(RouterUpdateLocationRequest)
    case routerLocationSubscribe(RouterLocationSubscribeRequest)
    case routerLocationUnsubscribe(RouterLocationUnsubscribeRequest)
    case systemRefresh
    case openURL(OpenUrlRequest)
    case camera(ClientCameraParams)
    case location
    case biometricAuth(BiometricAuthRequest)
    case timerSet(TimerSetRequest)
    case timerClear(TimerClearRequest)
    case httpFetch(HttpFetchRequest)
    case clipboard(ClientClipboardParams)
    case dialog(ClientDialogParams)
    case haptic(ClientHapticParams)
    case share(ClientShareParams)
    case focus(ClientFocusNodeParams)
    case filePicker(FilePickerRequest)
    case nodeMethod(NodeMethodRequest)
    case setLocale(ClientSetLocaleParams)
    case sseSubscribe(SseSubscribeRequest)
    case sseUnsubscribe(SseUnsubscribeRequest)
    case hostInvoke(HostInvokeRequest)
    case httpAbort(HttpAbortRequest)
    case secureStorageSet(SecureStorageSetRequest)
    case secureStorageHas(SecureStorageHasRequest)
    case secureStorageRemove(SecureStorageRemoveRequest)
    case blobStat(BlobStatRequest)
    case blobRelease(BlobReleaseRequest)
    case blobUrl(BlobUrlRequest)
    case hostEventsSubscribe
  }

  public var callbackID: String = ""
  public var request: OneOf_Request? = nil

  public init() {}

  public init(serializedBytes bytes: Data) throws {
    self = try decodeClientMessage(.pluginCall, bytes) { ClientPluginCall(cursor: &$0) }
  }

  init(cursor c: inout UpbBinaryCursor) {
    callbackID = c.str()
    switch c.byte() {
    case 2:
      var r = RouterPushRequest()
      r.path = c.str()
      r.transition = clientEnum(c.i32(), .unspecified)
      request = .routerPush(r)
    case 3: request = .routerPop
    case 4: request = .routerReload
    case 5: request = .systemRefresh
    case 6:
      var r = OpenUrlRequest()
      r.url = c.str()
      request = .openURL(r)
    case 7: request = .camera(ClientCameraParams(cursor: &c))
    case 8: request = .location
    case 9:
      var r = BiometricAuthRequest()
      r.reason = c.str()
      request = .biometricAuth(r)
    case 10:
      var r = TimerSetRequest()
      r.delayMs = c.i64()
      request = .timerSet(r)
    case 11:
      var r = TimerClearRequest()
      r.timerID = c.str()
      request = .timerClear(r)
    case 12:
      var r = HttpFetchRequest()
      r.url = c.str()
      r.method = c.str()
      r.headers = readStringMap(&c)
      r.body = c.str()
      r.timeoutMs = UInt32(bitPattern: c.i32())
      r.maxBytes = UInt32(bitPattern: c.i32())
      r.requestID = c.str()
      r.cacheMode = c.str()
      r.secretHeaders = c.list {
        var sh = SecretHeaderRef()
        sh.headerName = $0.str()
        sh.secretKey = $0.str()
        sh.prefix = $0.str()
        return sh
      }
      r.responseType = c.str()
      r.bodyBlobID = c.str()
      r.bodyMultipart = c.list {
        var mp = MultipartPart()
        mp.name = $0.str()
        mp.value = $0.str()
        mp.blobID = $0.str()
        mp.filename = $0.str()
        return mp
      }
      r.bodyBlobSubstitutions = c.list {
        var bs = BlobSubstitution()
        bs.placeholder = $0.str()
        bs.blobID = $0.str()
        bs.encoding = $0.str()
        return bs
      }
      request = .httpFetch(r)
    case 13: request = .clipboard(ClientClipboardParams(cursor: &c))
    case 14: request = .dialog(ClientDialogParams(cursor: &c))
    case 15: request = .haptic(ClientHapticParams(cursor: &c))
    case 16: request = .share(ClientShareParams(cursor: &c))
    case 17: request = .focus(ClientFocusNodeParams(cursor: &c))
    case 18:
      var r = FilePickerRequest()
      r.mimeTypes = c.list { $0.str() }
      r.multiple = c.bool()
      r.returnHandles = c.bool()
      request = .filePicker(r)
    case 19:
      var r = NodeMethodRequest()
      r.targetNodeID = c.str()
      r.method = NodeMethodRequest.Method(rawValue: c.i32())
      r._scrollIntoView = c.optional { ClientScrollIntoViewParams(cursor: &$0) }
      request = .nodeMethod(r)
    case 20: request = .setLocale(ClientSetLocaleParams(cursor: &c))
    case 21:
      var r = SseSubscribeRequest()
      r.subscriptionID = c.str()
      r.channels = c.list { $0.str() }
      r.endpoint = c.str()
      r.noReconnect = c.bool()
      request = .sseSubscribe(r)
    case 22:
      var r = SseUnsubscribeRequest()
      r.subscriptionID = c.str()
      request = .sseUnsubscribe(r)
    case 23:
      var r = HostInvokeRequest()
      r.functionID = c.str()
      r.argsJson = c.str()
      request = .hostInvoke(r)
    case 24:
      var r = HttpAbortRequest()
      r.requestID = c.str()
      request = .httpAbort(r)
    case 25:
      var r = RouterReplaceRequest()
      r.path = c.str()
      r.transition = clientEnum(c.i32(), .unspecified)
      request = .routerReplace(r)
    case 26:
      var r = RouterUpdateLocationRequest()
      r.search = c.str()
      r.hash = c.str()
      r.stateJson = c.str()
      r.hasTitle = c.bool()
      r.title = c.str()
      r.replace = c.bool()
      request = .routerUpdateLocation(r)
    case 27:
      var r = RouterLocationSubscribeRequest()
      r.subscriptionID = c.str()
      request = .routerLocationSubscribe(r)
    case 28:
      var r = RouterLocationUnsubscribeRequest()
      r.subscriptionID = c.str()
      request = .routerLocationUnsubscribe(r)
    case 29:
      var r = SecureStorageSetRequest()
      r.key = c.str()
      r.value = c.str()
      r.allowedHosts = c.list { $0.str() }
      request = .secureStorageSet(r)
    case 30:
      var r = SecureStorageHasRequest()
      r.key = c.str()
      request = .secureStorageHas(r)
    case 31:
      var r = SecureStorageRemoveRequest()
      r.key = c.str()
      request = .secureStorageRemove(r)
    case 32:
      var r = BlobStatRequest()
      r.blobID = c.str()
      request = .blobStat(r)
    case 33:
      var r = BlobReleaseRequest()
      r.blobID = c.str()
      request = .blobRelease(r)
    case 34:
      var r = BlobUrlRequest()
      r.blobID = c.str()
      request = .blobUrl(r)
    case 35:
      request = .hostEventsSubscribe
    default: request = nil
    }
  }
}

/// A `ScriptExecutionResponse`: a script's result and the plugin calls it queued.
public struct ClientScriptExecutionResponse: Hashable, Sendable {
  public var result: String = ""
  public var error: String = ""
  public var pluginCalls: [ClientPluginCall] = []

  public init() {}

  public init(serializedBytes bytes: Data) throws {
    self = try decodeClientMessage(.scriptExecutionResponse, bytes) {
      ClientScriptExecutionResponse(cursor: &$0)
    }
  }

  init(cursor c: inout UpbBinaryCursor) {
    result = c.str()
    error = c.str()
    pluginCalls = c.list { ClientPluginCall(cursor: &$0) }
  }
}

/// The `PluginResult` a native plugin hands back to the script runtime.
///
/// Built in Swift, encoded in Rust: `serializedData()` writes the cursor
/// `encode_plugin_result_from_cursor` (`core/src/cursor_codec.rs`) reads -- the same layout
/// Kotlin's `nativeEncodePluginResult` takes -- and lets the core produce the protobuf.
public struct ClientPluginResult: Hashable, Sendable {
  /// `PluginAck.Status`.
  public enum AckStatus: Int32, Sendable {
    case pluginAckStatusSuccess = 0
    case pluginAckStatusDowngraded = 1
  }

  public struct PickedFile: Hashable, Sendable {
    public var uri: String
    public var name: String
    public init(uri: String, name: String) {
      self.uri = uri
      self.name = name
    }
  }

  public enum OneOf_Payload: Hashable, Sendable {
    case error(String)
    case ack(AckStatus)
    case http(status: Int32, body: String, headers: [String: String])
    case clipboardText(String)
    case media(uri: String)
    case position(latitude: Double, longitude: Double, accuracy: Double)
    case biometric(status: String, method: String)
    case files([PickedFile])
    case timerFired
    case hostInvoke(resultJson: String, handled: Bool)
  }

  public var callbackID: String = ""
  public var payload: OneOf_Payload? = nil

  public init() {}

  public init(callbackID: String, payload: OneOf_Payload?) {
    self.callbackID = callbackID
    self.payload = payload
  }

  /// The serialized `PluginResult`, or empty when the core rejected the cursor.
  public func serializedData() -> Data {
    return aetherPluginResultFromCursor(cursor: cursorBytes())
  }

  func cursorBytes() -> Data {
    var w = CursorWriter()
    w.str(callbackID)
    switch payload {
    case .error(let message)?:
      w.byte(2)
      w.str(message)
    case .ack(let status)?:
      w.byte(3)
      w.i32(status.rawValue)
      w.str("")
    case .http(let status, let body, let headers)?:
      w.byte(4)
      w.i32(status)
      w.str(body)
      w.i32(Int32(clamping: headers.count))
      for key in headers.keys.sorted() {
        w.str(key)
        w.str(headers[key] ?? "")
      }
    case .clipboardText(let text)?:
      w.byte(5)
      w.str(text)
    case .media(let uri)?:
      w.byte(6)
      w.str(uri)
    case .position(let latitude, let longitude, let accuracy)?:
      w.byte(7)
      w.f64(latitude)
      w.f64(longitude)
      w.f64(accuracy)
    case .biometric(let status, let method)?:
      w.byte(8)
      w.str(status)
      w.str(method)
    case .files(let files)?:
      w.byte(9)
      w.i32(Int32(clamping: files.count))
      for file in files {
        w.str(file.uri)
        w.str(file.name)
      }
    case .timerFired?:
      w.byte(10)
    case .hostInvoke(let resultJson, let handled)?:
      w.byte(11)
      w.str(resultJson)
      w.byte(handled ? 1 : 0)
    case nil:
      w.byte(0)
    }
    return w.data
  }
}

/// Writes the cursor format `UpbBinaryCursor` reads.
struct CursorWriter {
  private(set) var data = Data()

  mutating func byte(_ v: UInt8) { data.append(v) }
  mutating func i32(_ v: Int32) {
    withUnsafeBytes(of: v.littleEndian) { data.append(contentsOf: $0) }
  }
  mutating func f64(_ v: Double) {
    withUnsafeBytes(of: v.bitPattern.littleEndian) { data.append(contentsOf: $0) }
  }
  mutating func str(_ s: String) {
    let utf8 = Array(s.utf8)
    i32(Int32(clamping: utf8.count))
    data.append(contentsOf: utf8)
  }
}

// MARK: - SVG

/// One interactive region of `SvgElement.hit_regions` (`STATE_SEMANTICS.md` §16.1): bounds, plus an
/// optional exact outline.
public struct ClientSvgHitRegion: Hashable, Sendable {
  public var id: String = ""
  public var kind: String = ""
  public var label: String = ""
  public var x: Float = 0
  public var y: Float = 0
  public var width: Float = 0
  public var height: Float = 0
  public var callback: String = ""
  public var tooltip: String = ""
  /// Optional exact outline `[x0, y0, x1, y1, ...]` inside the bounds.
  public var polygon: [Float] = []
  /// When positive, `polygon` is an open polyline hit within this distance.
  public var strokeSlop: Float = 0
  /// An edge's source id (`kind == "edge"`); empty otherwise.
  public var fromId: String = ""
  /// An edge's target id.
  public var toId: String = ""

  /// The accessible name (§16.1): the label, else `from → to` for an edge, else the id.
  public var a11yName: String {
    if !label.isEmpty { return label }
    if kind == "edge" && !fromId.isEmpty && !toId.isEmpty { return "\(fromId) → \(toId)" }
    return id
  }

  public init() {}

  init(cursor c: inout UpbBinaryCursor) {
    id = c.str()
    kind = c.str()
    label = c.str()
    x = c.f32()
    y = c.f32()
    width = c.f32()
    height = c.f32()
    callback = c.str()
    tooltip = c.str()
    strokeSlop = c.f32()
    polygon = c.list { $0.f32() }
    fromId = c.str()
    toId = c.str()
  }
}

/// The static SVG renderer's view of one `SvgElement` (`write_static_svg_element` in
/// `core/src/proto_cursor.rs`). Presentation attributes the static renderer cannot draw are folded
/// into `needsAe2dAttributes`; such an element is handed to AE2D instead.
public struct ClientSvgElement: Hashable, Sendable {
  public var type: SvgElementType = .unspecified
  public var viewBox: String = ""
  public var preserveAspectRatio: String = ""
  public var animate: Bool = false
  /// A transform, an opacity, a dash, a clip path or a non-default line cap / join is set.
  public var needsAe2dAttributes: Bool = false
  public var x: ClientExpr?
  public var y: ClientExpr?
  public var width: ClientExpr?
  public var height: ClientExpr?
  public var rx: ClientExpr?
  public var ry: ClientExpr?
  public var cx: ClientExpr?
  public var cy: ClientExpr?
  public var r: ClientExpr?
  public var x1: ClientExpr?
  public var y1: ClientExpr?
  public var x2: ClientExpr?
  public var y2: ClientExpr?
  public var d: ClientExpr?
  public var points: ClientExpr?
  public var fill: ClientExpr?
  public var stroke: ClientExpr?
  public var strokeWidth: ClientExpr?
  public var hitRegions: [ClientSvgHitRegion] = []
  public var children: [ClientSvgElement] = []

  public init() {}

  /// Every geometry and paint expression, present or not, in cursor order.
  public var expressions: [ClientExpr?] {
    return [
      x, y, width, height, rx, ry, cx, cy, r, x1, y1, x2, y2, d, points, fill, stroke, strokeWidth,
    ]
  }

  init(cursor c: inout UpbBinaryCursor) {
    type = clientEnum(c.i32(), .unspecified)
    viewBox = c.str()
    preserveAspectRatio = c.str()
    animate = c.bool()
    needsAe2dAttributes = c.bool()
    func expr(_ c: inout UpbBinaryCursor) -> ClientExpr? {
      return c.optional { ClientExpr(cursor: &$0) }
    }
    x = expr(&c)
    y = expr(&c)
    width = expr(&c)
    height = expr(&c)
    rx = expr(&c)
    ry = expr(&c)
    cx = expr(&c)
    cy = expr(&c)
    r = expr(&c)
    x1 = expr(&c)
    y1 = expr(&c)
    x2 = expr(&c)
    y2 = expr(&c)
    d = expr(&c)
    points = expr(&c)
    fill = expr(&c)
    stroke = expr(&c)
    strokeWidth = expr(&c)
    hitRegions = c.list { ClientSvgHitRegion(cursor: &$0) }
    children = c.list { ClientSvgElement(cursor: &$0) }
  }
}

/// A node's own `svg_element` and each child's, decoded from the node's serialized `UINode`.
public struct ClientSvgScene: Hashable, Sendable {
  public var svgElement: ClientSvgElement?
  /// One entry per child node, `nil` for a child without an `svg_element`.
  public var children: [ClientSvgElement?] = []

  public init() {}

  /// Decodes from a serialized `UINode` (`UpbNode.protoData(vp:)`).
  public init(nodeBytes: Data) throws {
    self = try decodeClientMessage(.svgScene, nodeBytes) { c in
      var scene = ClientSvgScene()
      scene.svgElement = c.optional { ClientSvgElement(cursor: &$0) }
      scene.children = c.list { $0.optional { ClientSvgElement(cursor: &$0) } }
      return scene
    }
  }
}
